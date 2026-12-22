/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Receipts on disk, and how to remove what they record.
//!
//! A receipt is written per run, named by the plan identifier. For each application that
//! was installed, the way it could be removed is read from the uninstall registry straight
//! afterwards: that is the one moment the registry is certainly describing what was just
//! installed, because the entries that did not exist before the installation are the ones
//! it made.
//!
//! Removal runs only a method that [`UninstallMethod::is_unattended`] allows, and only
//! when [`assess_removal`] still allows it against what Windows lists now. Anything else is
//! handed back to the caller, with a command to show when showing one is safe: an
//! uninstaller that opens a window and waits would hang until its timeout.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use winforge_core::app::{Application, Environment};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{
    InstallScope, InstalledPackage, Inventory, RemovalBlocker, UninstallMethod,
};
use winforge_core::ids::{AppId, PRIORITY_MAX, Priority};
use winforge_core::install::{
    ExitClass, InstallSpec, WINGET_ACCESS_DENIED, WINGET_NO_INSTALLED_PACKAGE,
    WINGET_SYSTEM_NOT_SUPPORTED, classify_exit_code,
};
use winforge_core::plan::{
    MIN_RESUME_FORMAT, OperationKind, Plan, PlanId, RESUME_FORMAT, ResumeState,
};
use winforge_core::receipt::{
    MIN_RECEIPT_FORMAT, RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord,
};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;

use crate::drivers::{DriverSet, UninstallRequest};
use crate::durable::write_json_durably;
use crate::error::{EngineError, IoAction, RequiredTool, Result};
use crate::planner::{PlanOptions, build_plan};
use crate::removal::{
    CHOCOLATEY_MANAGER, RemovalAssessment, RemovalRun, WINGET_MANAGER, assess_removal,
    manager_source, published_command,
};
use crate::runner::{ProcessSpec, run_tool, split_command_line};

const MSIEXEC: &str = "msiexec.exe";
const MIN_PARTIAL_NAME: usize = 4;
/// What ends the name of a resume state that is waiting to be picked up.
pub const RESUME_SUFFIX: &str = ".resume.json";
/// What ends the name of a resume state that has been picked up. It does not end in
/// `.json`, so neither the receipts listing nor the resume search ever reads it again.
pub const TAKEN_UP_SUFFIX: &str = ".resume.json.done";

/// Whether a plan identifier is one plain file name. Plan identifiers are timestamps, so only
/// ASCII letters, digits, `-` and `_` are allowed; anything else could name a file outside the
/// receipts folder. The engine and the command line share this one rule.
#[must_use]
pub fn is_plain_plan_id(id: &str) -> bool {
    // The rule lives on the type, which refuses the same text when it is read
    // from a file. One definition means the two can never disagree. The command
    // line reaches it through its own `is_plain_identifier` wrapper.
    PlanId::is_plain(id)
}

/// The file name of a plan's file: the identifier and `suffix`, once the identifier is known
/// to be one plain file name.
///
/// An identifier read from a file is refused on read when it is not plain; this check covers
/// one built by hand. Joined to a folder, a parent reference, a relative path or a
/// drive-relative name would name a file outside the receipts folder. The refusal reports the
/// `action` of the caller, so that the message says what was being attempted.
pub(crate) fn plan_file_name(
    action: IoAction,
    directory: &Path,
    plan_id: &PlanId,
    suffix: &str,
) -> Result<String> {
    let id = plan_id.as_str();
    if is_plain_plan_id(id) {
        return Ok(format!("{id}{suffix}"));
    }
    Err(EngineError::io(
        action,
        directory.join(id),
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the plan identifier is not a single file name",
        ),
    ))
}

fn receipt_file(action: IoAction, directory: &Path, plan_id: &PlanId) -> Result<PathBuf> {
    Ok(directory.join(plan_file_name(action, directory, plan_id, ".json")?))
}

fn resume_file(action: IoAction, directory: &Path, plan_id: &PlanId) -> Result<PathBuf> {
    Ok(directory.join(plan_file_name(action, directory, plan_id, RESUME_SUFFIX)?))
}

/// The file a plan's receipt is written to.
///
/// # Errors
///
/// Returns an error when the plan identifier is not a single file name, so that a tampered
/// identifier cannot name a file outside `directory`.
pub fn receipt_path(directory: &Path, plan_id: &PlanId) -> Result<PathBuf> {
    receipt_file(IoAction::Read, directory, plan_id)
}

/// The file a plan's resume state is written to.
///
/// # Errors
///
/// Returns an error when the plan identifier is not a single file name.
pub fn resume_path(directory: &Path, plan_id: &PlanId) -> Result<PathBuf> {
    resume_file(IoAction::Read, directory, plan_id)
}

/// The folder an operation's log is written to, relative to the receipts folder.
#[must_use]
pub fn log_relative_path(plan_id: &PlanId, app_id: &str) -> String {
    format!("logs/{plan_id}/{app_id}.log")
}

/// Writes a receipt under `directory`, replacing one of the same plan.
///
/// # Errors
///
/// Returns an error when the folder or the file cannot be written.
pub fn write_receipt(directory: &Path, receipt: &Receipt) -> Result<PathBuf> {
    let path = receipt_file(IoAction::Write, directory, &receipt.plan_id)?;
    write_json_durably(&path, receipt)?;
    Ok(path)
}

/// Reads a receipt back.
///
/// The format number written into every receipt is checked here, which is the only reason
/// it exists. Without the check, a receipt written by a build whose types have moved on
/// reads as "not a receipt", and somebody is told their history is corrupt when it is
/// merely older. The number went to 2 on 2026-12-03, when the reasons a plan skips an
/// application stopped being English sentences and became named causes.
///
/// The serialized shape of a receipt changed again on 2026-12-05, with the number left at 2:
/// an unverified update's blocker became a typed cause instead of a string. The detection
/// obstacle inside that cause became a tagged map instead of a bare string on the same day.
/// A run does write one into a receipt, inside a failure's `FailureCause::DetectionInconclusive`
/// or `PostRunDetection::Inconclusive`, when detection cannot look at an application the plan
/// had not skipped.
///
/// # Errors
///
/// Returns an error when the file cannot be read, is not a receipt, or was written in a
/// format this build does not read.
pub fn read_receipt(path: &Path) -> Result<Receipt> {
    let text = read_text(path)?;
    parse_receipt(path, &text)
}

/// Parses the text of a receipt, as [`read_text`] gives it, judging its format number first.
fn parse_receipt(path: &Path, text: &str) -> Result<Receipt> {
    // The number is read on its own and checked before the body is parsed, so that a file
    // from a later build whose body this build's types cannot read is still refused as a
    // format refusal naming both numbers, not as a parse error. A file with no `format`
    // field fails here, and the error names the field.
    let probe: FormatProbe = parse_json(path, text)?;
    if !(MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT).contains(&probe.format) {
        return Err(EngineError::ReceiptFormat {
            path: path.to_path_buf(),
            found: probe.format,
            expected: RECEIPT_FORMAT,
        });
    }
    parse_json(path, text)
}

/// The one field of a receipt that is read before the rest.
///
/// The rename keeps the name of this private helper out of the message a person reads: for
/// JSON that is not an object, serde names the struct it expected, and with the rename that
/// name is `Receipt`, as it was before the number was read on its own. Measured on 2026-12-07
/// with a scratch crate: a number or a string gives "expected struct Receipt", while for a JSON
/// array the element count is now the probe's one field, where it used to be the receipt's
/// five. Do not remove the attribute as noise.
#[derive(Deserialize)]
#[serde(rename = "Receipt")]
struct FormatProbe {
    format: u32,
}

/// Writes the state a stopped run is picked up from.
///
/// # Errors
///
/// Returns an error when the folder or the file cannot be written.
pub fn write_resume(directory: &Path, state: &ResumeState) -> Result<PathBuf> {
    let path = resume_file(IoAction::Write, directory, &state.plan_id)?;
    write_json_durably(&path, state)?;
    Ok(path)
}

/// Reads a resume state back.
///
/// The format number is read on its own and checked before the body is parsed, as
/// [`read_receipt`] does, so that a state from a later build whose body this build cannot
/// parse is refused as a format refusal naming both numbers, not as a parse error. This is
/// written out a second time rather than shared: the two differ in the range, the constants
/// and the error variant, and a generic helper over all three would be longer than the ten
/// lines it replaces while touching the receipt's reader, which this change leaves alone.
///
/// # Errors
///
/// Returns an error when the file cannot be read, is not a resume state, carries no format
/// number, or was written in a format this build does not read.
pub fn read_resume(path: &Path) -> Result<ResumeState> {
    let text = read_text(path)?;
    // A file with no `format` field fails here, and the error names the field.
    let probe: ResumeFormatProbe = parse_json(path, &text)?;
    if !(MIN_RESUME_FORMAT..=RESUME_FORMAT).contains(&probe.format) {
        return Err(EngineError::ResumeFormat {
            path: path.to_path_buf(),
            found: probe.format,
            expected: RESUME_FORMAT,
        });
    }
    parse_json(path, &text)
}

/// The one field of a resume state that is read before the rest.
///
/// The rename keeps the name of this private helper out of the message a person reads, for
/// the reason given on [`FormatProbe`]: serde names the struct it expected.
#[derive(Deserialize)]
#[serde(rename = "ResumeState")]
struct ResumeFormatProbe {
    format: u32,
}

/// A resume state file that could not be read.
#[derive(Debug)]
pub struct UnreadableResume {
    /// The file.
    pub path: PathBuf,
    /// Why it could not be read.
    pub error: EngineError,
}

/// Every resume state waiting in a receipts folder.
#[derive(Debug, Default)]
pub struct ResumeScan {
    /// The states that still have work, oldest first.
    pub pending: Vec<ResumeState>,
    /// The files that could not be read. They are reported rather than skipped, so that a
    /// damaged file is not mistaken for nothing to pick up.
    pub unreadable: Vec<UnreadableResume>,
}

impl ResumeScan {
    /// The newest state that is still waiting, which is the one offered, or nothing.
    ///
    /// This is a method on the scan, not a function of a folder, so that nobody can ask what is
    /// waiting without holding [`ResumeScan::unreadable`] in the same hand.
    #[must_use]
    pub fn newest_pending(&self) -> Option<&ResumeState> {
        self.pending.last()
    }
}

/// Finds the resume states waiting under `directory`.
///
/// A state with nothing left in it, and one that was already picked up, are not waiting.
/// A folder that does not exist, or that holds none, is the normal case and gives an empty
/// scan, not an error.
///
/// # Errors
///
/// Returns an error when the folder exists and cannot be listed.
pub fn scan_resumes(directory: &Path) -> Result<ResumeScan> {
    let io_error = |error: std::io::Error| EngineError::io(IoAction::List, directory, error);
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ResumeScan::default());
        }
        Err(error) => return Err(io_error(error)),
    };
    let mut scan = ResumeScan::default();
    for entry in entries {
        let path = entry.map_err(io_error)?.path();
        let waiting = path.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(RESUME_SUFFIX));
        if !waiting {
            continue;
        }
        match read_resume(&path) {
            Ok(state) if state.has_work() => scan.pending.push(state),
            Ok(_) => {}
            Err(error) => scan.unreadable.push(UnreadableResume { path, error }),
        }
    }
    scan.pending.sort_by(|left, right| {
        (left.stopped_at, &left.plan_id).cmp(&(right.stopped_at, &right.plan_id))
    });
    scan.unreadable
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(scan)
}

/// The resume state of one plan, or nothing when it has none or it was already picked up.
///
/// # Errors
///
/// Returns an error when the file exists and cannot be read.
pub fn find_resume(directory: &Path, plan_id: &PlanId) -> Result<Option<ResumeState>> {
    let path = resume_path(directory, plan_id)?;
    if !path.is_file() {
        return Ok(None);
    }
    read_resume(&path).map(Some)
}

/// Builds a new plan from what a stopped run left, against the computer as it is now.
///
/// The old plan is not replayed. Between the restart and now the application whose
/// installer restarted the computer may have finished installing, and anything present is
/// left out of the new plan with the reason, exactly as for any other plan. The saved
/// `remaining` list decides what is considered and in which order; detection decides what
/// is done.
///
/// The order is kept by giving each remaining application its place in the list as its
/// priority on a copy of the catalog. A dependency that is not in the list is pulled in as
/// usual and goes first.
///
/// # Errors
///
/// Returns [`EngineError::Core`] when a required dependency is unknown or the dependencies
/// form a cycle.
pub fn resume_plan<I: Inventory>(
    catalog: &Catalog,
    state: &ResumeState,
    inventory: &I,
    environment: Environment,
    options: &PlanOptions,
) -> Result<Plan> {
    let ordered = catalog_in_saved_order(catalog, state);
    build_plan(&ordered, &state.remaining, inventory, environment, options)
}

/// A copy of `catalog` in which each application of the saved `remaining` list has its place
/// in that list as its priority, so that a plan built from the copy keeps the saved order.
/// A caller that builds the plan itself, through its own planner seam, uses this and
/// [`ResumeState::remaining`]; [`resume_plan`] does both.
#[must_use]
pub fn catalog_in_saved_order(catalog: &Catalog, state: &ResumeState) -> Catalog {
    let mut ordered = catalog.clone();
    for (position, id) in state.remaining.iter().enumerate() {
        let Some(application) = catalog.application(id) else {
            continue;
        };
        let number = u16::try_from(position + 1)
            .unwrap_or(PRIORITY_MAX)
            .min(PRIORITY_MAX);
        if let Ok(priority) = Priority::new(number) {
            let mut moved = application.clone();
            moved.priority = priority;
            ordered.overlay_application(moved);
        }
    }
    ordered
}

/// Records that a resume state has been taken up, so it is not offered again.
///
/// The file is renamed, not deleted. A rename is one atomic step and keeps the saved list
/// for anybody who needs to see what was left; a deletion would erase it. Call this when the
/// person says they no longer want it, or after the resumed run has ended and never before:
/// a resume that is interrupted (a crash, a second restart, a closed window) then loses
/// nothing, and the next attempt plans again and detection skips what was installed.
/// A state that is not there, because it was already taken up, is not an error.
///
/// # Errors
///
/// Returns an error when the file exists and cannot be renamed.
pub fn mark_resume_taken_up(directory: &Path, plan_id: &PlanId) -> Result<()> {
    let path = resume_path(directory, plan_id)?;
    if !path.is_file() {
        return Ok(());
    }
    let done = directory.join(plan_file_name(
        IoAction::MarkDone,
        directory,
        plan_id,
        TAKEN_UP_SUFFIX,
    )?);
    fs::rename(&path, &done).map_err(|error| EngineError::io(IoAction::MarkDone, &path, error))
}

/// Records on a receipt that the application of one entry was removed.
///
/// Returns whether an entry was found and marked. Afterwards [`remove_entry`] refuses the
/// entry.
///
/// The receipt may come from a later build that added keys this build has no field for, and
/// writing it back from the typed value would drop them. So the text is also read as a plain
/// JSON tree. When the typed receipt says all that the tree says, it is written as every
/// receipt is. Otherwise only `removed_at` of the entry is set, in the tree, and the tree is
/// written. Its keys then come out sorted: no reader depends on their order, and keeping it
/// would take a feature of `serde_json` that this workspace does not turn on.
///
/// The typed reader skips an unknown value without building it, so it accepts what no tree can
/// hold: nesting deeper than the parser allows, or a number out of range. The uninstaller has
/// already run by then, so the removal is written down all the same, from the typed receipt,
/// and what is unknown is lost.
///
/// # Errors
///
/// Returns an error when the receipt cannot be read or written.
pub fn mark_removed(
    directory: &Path,
    plan_id: &PlanId,
    app_id: &AppId,
    removed_at: jiff::Timestamp,
) -> Result<bool> {
    let path = receipt_path(directory, plan_id)?;
    let text = read_text(&path)?;
    let mut receipt = parse_receipt(&path, &text)?;
    let Some(index) = receipt
        .entries
        .iter()
        .position(|entry| entry.app_id == *app_id)
    else {
        return Ok(false);
    };
    // A text no tree can hold gives a null one, which has no entry to set.
    let mut tree: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let differs = json_tree(&path, &receipt)? != with_registration_filled(tree.clone());
    receipt.entries[index].removed_at = Some(removed_at);
    let in_tree = tree
        .get_mut("entries")
        .and_then(|entries| entries.get_mut(index))
        .and_then(serde_json::Value::as_object_mut);
    match in_tree {
        Some(entry) if differs => {
            entry.insert("removed_at".to_owned(), json_tree(&path, &removed_at)?);
            let target = receipt_file(IoAction::Write, directory, &receipt.plan_id)?;
            write_json_durably(&target, &tree)?;
        }
        // Also an entry written as a JSON array, which the typed reader accepts and which has
        // no key to set, and the null tree.
        _ => {
            write_receipt(directory, &receipt)?;
        }
    }
    Ok(true)
}

fn json_tree<T: Serialize>(path: &Path, value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// The tree of a receipt with `registration` added to each uninstall record that lacks it,
/// for comparing with the typed receipt and for nothing else.
///
/// The published pre-release wrote no such key and this build always writes one. Without
/// this, each of its receipts would differ from its typed form and be written as a sorted
/// tree, when the key is all the typed form adds, and it says what absence means.
fn with_registration_filled(mut tree: serde_json::Value) -> serde_json::Value {
    let entries = tree
        .get_mut("entries")
        .and_then(serde_json::Value::as_array_mut);
    for entry in entries.into_iter().flatten() {
        let record = entry
            .get_mut("uninstall")
            .and_then(serde_json::Value::as_object_mut);
        if let Some(record) = record {
            record
                .entry("registration")
                .or_insert_with(|| serde_json::Value::from("not_known"));
        }
    }
    tree
}

/// Reads a file as text, accepting and stripping a leading UTF-8 byte order mark, for the
/// receipt and the resume state alike: this build is strict about its own fields, but a mark
/// is about the editor, and Windows Notepad adds one without saying so.
pub(crate) fn read_text(path: &Path) -> Result<String> {
    let text =
        fs::read_to_string(path).map_err(|error| EngineError::io(IoAction::Read, path, error))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

pub(crate) fn parse_json<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads the uninstall registry, or nothing when it cannot be read. A failed scan must
/// not fail an installation that already happened.
pub fn snapshot<I: Inventory>(inventory: &I) -> Vec<InstalledPackage> {
    match inventory.installed_packages() {
        Ok(packages) => packages,
        Err(error) => {
            log::warn!("cannot read the uninstall registry: {error}");
            Vec::new()
        }
    }
}

/// Works out how an application that was just installed could be taken off again.
///
/// `before` and `after` are registry scans either side of the installation. When the
/// source was a package manager the answer is [`UninstallMethod::PackageManager`], and a
/// matching registration only fills in the name it is shown under. Otherwise the answer
/// comes from the registration itself, and there is none when nothing can be matched with
/// certainty.
///
/// `kind` is what the operation was. An update returns `None` before the registry is
/// diffed: an update is not a claim of ownership, and an upgrade normally updates a
/// registration in place rather than creating one, so the diff would fall back to picking
/// a name out of every registration on the machine.
///
/// For a package manager with no registration to read, `scope` and `install_location` are
/// absent: the manager removes by its own identifier, and a scope guessed from the source
/// would be an invention. When a registration was matched they are copied from it as
/// published. Its key, its view and what the two sweeps saw of it are recorded with them. Its
/// upgrade code is recorded only next to a product code.
///
/// `detected` is the version that detection read after the installation, when it read one.
/// It only ever vetoes a loosely named registration whose version belongs to a different
/// release line; see [`versions_disagree`].
#[must_use]
pub fn capture_uninstall(
    kind: OperationKind,
    application: &Application,
    detected: Option<&Version>,
    source: SourceKind,
    source_identifier: &str,
    before: &[InstalledPackage],
    after: &[InstalledPackage],
) -> Option<UninstallRecord> {
    match kind {
        OperationKind::Install => {}
        OperationKind::Update => return None,
    }
    // Windows features are not installable yet, so this is not reached today. The guard keeps
    // the capture from falling through to the registry on the day they become installable:
    // no registration created by enabling a feature carries a method that would disable the
    // feature, which is what a stored uninstall command promises.
    if source == SourceKind::WindowsFeature {
        return None;
    }
    let registration = find_registration(&application.name, detected, before, after);
    let registry_key = registration.map(|package| package.key.clone());
    let registry_view = registration.map(|package| package.view);
    let seen = registration.map_or(RegistrationSeen::NotKnown, |package| {
        registration_seen(package, before, after)
    });
    let manager = match source {
        SourceKind::Winget | SourceKind::Store => Some(WINGET_MANAGER),
        SourceKind::Chocolatey => Some(CHOCOLATEY_MANAGER),
        SourceKind::Direct => None,
        // The guard above means this cannot be reached. Revisit both arms together when
        // features become installable.
        SourceKind::WindowsFeature => return None,
    };
    if let Some(manager) = manager {
        return Some(UninstallRecord {
            method: UninstallMethod::PackageManager {
                manager: manager.to_owned(),
                identifier: source_identifier.to_owned(),
            },
            registered_as: registration.map(|package| package.display_name.clone()),
            uninstall_string: registration.and_then(published_command),
            scope: registration.map(|package| package.scope),
            install_location: registration.and_then(|package| package.install_location.clone()),
            registry_key,
            registry_view,
            registration: seen,
            upgrade_code: None,
        });
    }
    let package = registration?;
    let method = package.uninstall_method();
    // Only a product code can be replaced by another one of its family.
    let upgrade_code = matches!(method, UninstallMethod::WindowsInstaller { .. })
        .then(|| package.upgrade_code.clone())
        .flatten();
    Some(UninstallRecord {
        method,
        registered_as: Some(package.display_name.clone()),
        uninstall_string: published_command(package),
        scope: Some(package.scope),
        install_location: package.install_location.clone(),
        registry_key,
        registry_view,
        registration: seen,
        upgrade_code,
    })
}

/// What the two sweeps saw of a matched registration. Listed before is a sighting and holds
/// whatever else that sweep missed; not listed before says something only when the sweep
/// before read every root the sweep after read.
fn registration_seen(
    package: &InstalledPackage,
    before: &[InstalledPackage],
    after: &[InstalledPackage],
) -> RegistrationSeen {
    if before.iter().any(|old| same_registration(old, package)) {
        RegistrationSeen::AlreadyThere
    } else if before_missed_a_root(before, after) {
        RegistrationSeen::NotKnown
    } else {
        RegistrationSeen::Appeared
    }
}

fn same_registration(left: &InstalledPackage, right: &InstalledPackage) -> bool {
    left.key == right.key && left.scope == right.scope && left.view == right.view
}

fn normalised(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether two versions name different releases, counting the first number only.
///
/// Only the first number is compared because installers and the files they leave behind
/// routinely disagree past it. Measured on the development machine, comparing the first
/// number alone wrongly refused 0 of 24 correct matches, while strict full-version equality
/// wrongly refused 6 (`WinSCP` 6.5.3 against 6.5.3.16364, PowerShell 7.6.10.0 against
/// 7.6.10.500, Zoom 6.4.64378 against 6.4.10.64378). Anything missing or unparseable is not
/// a disagreement: agreement is never required.
fn versions_disagree(registered: Option<&Version>, detected: Option<&Version>) -> bool {
    match (
        registered.and_then(|version| version.parts().first()),
        detected.and_then(|version| version.parts().first()),
    ) {
        (Some(registered), Some(detected)) => registered != detected,
        _ => false,
    }
}

/// Whether the before sweep failed to read a registry root that the after sweep read.
///
/// True when some entry of `after` comes from a root (a `scope` and `view` pair, which is
/// distinct for each uninstall root) that contributed no entry at all to `before`. Such a
/// root was not read during the before sweep, so everything it holds looks newly created by
/// the installation. An empty `before` next to a non-empty `after` counts: that is the
/// total failure of the sweep, which `snapshot` turns into an empty list.
///
/// A root absent from both sweeps is not a loss. A root that does not exist on the machine
/// reads as nothing and contributes nothing either side, so it never triggers this.
///
/// The one false positive is a root that was legitimately empty before the installation and
/// holds the application's own first registration after it. That costs only that an exact
/// name is then required.
fn before_missed_a_root(before: &[InstalledPackage], after: &[InstalledPackage]) -> bool {
    after.iter().any(|late| {
        !before
            .iter()
            .any(|early| early.scope == late.scope && early.view == late.view)
    })
}

/// The registration that belongs to the application, or nothing when it is not certain.
///
/// `detected` vetoes a loosely named match (tier 1 or 2) whose version disagrees, see
/// [`versions_disagree`]. The veto is applied after selection and never narrows the
/// candidates, so it can only turn an acceptance into a refusal.
fn find_registration<'a>(
    application_name: &str,
    detected: Option<&Version>,
    before: &[InstalledPackage],
    after: &'a [InstalledPackage],
) -> Option<&'a InstalledPackage> {
    let created: Vec<&InstalledPackage> = after
        .iter()
        .filter(|package| !before.iter().any(|old| same_registration(old, package)))
        .collect();
    let diffed = !created.is_empty();
    let pool: Vec<&InstalledPackage> = if diffed {
        created
    } else {
        after.iter().collect()
    };

    let wanted = normalised(application_name);
    if wanted.is_empty() {
        return None;
    }
    // The before sweep can lose a whole registry root without saying so, and then every
    // registration that root holds looks created by this installation.
    let before_is_incomplete = before_missed_a_root(before, after);
    // Only an exact name survives a pool the installation did not narrow. Without that
    // narrowing a name that merely contains another is speculation over the whole
    // machine, and what gets chosen here is a method that will later run unattended.
    // The same holds when the before sweep missed a root: the diff then cannot be trusted
    // to have narrowed anything. Both containment tiers are removed together rather than
    // evicting single candidates, because evicting one candidate could promote another at
    // a worse tier, or collapse two candidates the ambiguity guard refuses into a single
    // accepted one. What remains is an exact name or no name match at all.
    let tier = |package: &InstalledPackage| -> Option<u8> {
        let registered = normalised(&package.display_name);
        if registered == wanted {
            Some(0)
        } else if !diffed || before_is_incomplete {
            None
        } else if registered.contains(&wanted) {
            Some(1)
        } else if registered.len() >= MIN_PARTIAL_NAME && wanted.contains(&registered) {
            Some(2)
        } else {
            None
        }
    };

    let best = pool.iter().filter_map(|package| tier(package)).min();
    if let Some(best) = best {
        let mut matching = pool.iter().filter(|package| tier(package) == Some(best));
        let first = matching.next().copied();
        // Several equally good candidates are never told apart. The narrowing by the
        // installation that once allowed taking the first cannot be trusted while a
        // partial sweep can answer as though it were complete.
        if matching.next().is_some() {
            return None;
        }
        // An exact name (tier 0) is exempt: the same name with another major version is
        // almost always a stale registration of the same product from an earlier major,
        // and removing it is correct. A containment match proves much less, so a version
        // that belongs to another release line refuses it.
        if best >= 1
            && first.is_some_and(|package| {
                versions_disagree(package.display_version.as_ref(), detected)
            })
        {
            return None;
        }
        return first;
    }
    // Exactly one registration appeared during the installation: it is this one, even if
    // the vendor names it differently from the catalog.
    // This is a different evidence channel, so the version veto deliberately does not cover it.
    // This rests on the before sweep having seen everything the after sweep saw, which is
    // not guaranteed today.
    if diffed && pool.len() == 1 {
        pool.first().copied()
    } else {
        None
    }
}

/// What a removal did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemovalOutcome {
    /// The removal ran and reported success.
    Removed {
        /// What the program returned.
        exit_code: i32,
        /// Whether the computer has to restart for the removal to finish.
        restart_pending: bool,
    },
    /// The receipt already records this application as removed, so nothing was run.
    AlreadyRemoved {
        /// When it was removed.
        removed_at: jiff::Timestamp,
    },
    /// The removal ran and failed, or could not be started.
    Failed {
        /// What the program returned, when it ran.
        exit_code: Option<i32>,
        /// What went wrong, in English.
        message: String,
    },
    /// Nothing was removed: the way to remove it needs a person.
    ShowToUser {
        /// The command to show, when the registry published one.
        command: Option<String>,
        /// Why it was not removed.
        blocker: RemovalBlocker,
    },
}

/// Takes one application off again, when that can be done without anybody watching.
///
/// [`assess_removal`] is asked first, against `inventory` as it is now, and the recorded
/// method runs only when it answers [`RemovalAssessment::Allowed`]. A Windows Installer
/// product code is then removed with `msiexec /x <code> /qn /norestart`, a quiet command is
/// run as published, and a package manager is asked to remove what it installed. A refusal
/// comes back as [`RemovalOutcome::ShowToUser`], and an entry the receipt already records as
/// removed as [`RemovalOutcome::AlreadyRemoved`]; nothing is run for either. Nothing is run
/// for [`RemovalAssessment::AllowedFamilyMember`] either: see [`remove_approved`]. Some
/// failures of winget are also handed back, after it ran and removed nothing.
///
/// `run` is a parameter and not read here, so that every refusal can be reached from a test.
#[must_use]
pub fn remove_entry<I: Inventory>(
    entry: &ReceiptEntry,
    inventory: &I,
    drivers: &DriverSet,
    timeout: Duration,
    run: RemovalRun,
) -> RemovalOutcome {
    match assess_removal(entry, inventory, run) {
        RemovalAssessment::AlreadyRemoved { removed_at } => {
            RemovalOutcome::AlreadyRemoved { removed_at }
        }
        RemovalAssessment::HandedBack { command, blocker } => {
            RemovalOutcome::ShowToUser { command, blocker }
        }
        RemovalAssessment::Allowed { .. } => run_recorded(entry, drivers, timeout, run),
        // Nobody told this function what a person was shown.
        RemovalAssessment::AllowedFamilyMember { .. } => RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::OnlyTheFamilyMatches,
        },
    }
}

/// Runs the recorded method of an entry that the assessment allowed.
fn run_recorded(
    entry: &ReceiptEntry,
    drivers: &DriverSet,
    timeout: Duration,
    run: RemovalRun,
) -> RemovalOutcome {
    let Some(record) = &entry.uninstall else {
        return RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::MethodNotRecorded,
        };
    };
    match &record.method {
        UninstallMethod::WindowsInstaller { product_code } => {
            remove_with_msiexec(product_code, timeout)
        }
        UninstallMethod::QuietCommand { command } => run_published_command(command, timeout),
        UninstallMethod::PackageManager {
            manager,
            identifier,
        } => remove_with_manager(manager, identifier, record.scope, drivers, timeout, run),
        // The assessment never allows these two. Handing them back keeps the match total.
        UninstallMethod::Manual { command } => RemovalOutcome::ShowToUser {
            command: Some(command.clone()),
            blocker: RemovalBlocker::PublishesNoQuietCommand,
        },
        UninstallMethod::None => RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::PublishesNoMethod,
        },
    }
}

fn remove_with_msiexec(product_code: &str, timeout: Duration) -> RemovalOutcome {
    let looks_like_code = product_code.len() > 2
        && product_code.starts_with('{')
        && product_code.ends_with('}')
        && product_code
            .chars()
            .all(|character| character.is_ascii_hexdigit() || "{}-".contains(character));
    if !looks_like_code {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: format!("{product_code:?} is not a Windows Installer product code"),
        };
    }
    let arguments = ["/x", product_code, "/qn", "/norestart"]
        .map(str::to_owned)
        .to_vec();
    run_removal(&ProcessSpec::new(MSIEXEC, arguments, timeout))
}

fn run_published_command(command: &str, timeout: Duration) -> RemovalOutcome {
    let (program, tail) = split_command_line(command);
    if program.is_empty() {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: "the published uninstall command is empty".to_owned(),
        };
    }
    let mut spec = ProcessSpec::new(program, Vec::new(), timeout);
    spec.raw_tail = tail;
    run_removal(&spec)
}

fn run_removal(spec: &ProcessSpec) -> RemovalOutcome {
    match run_tool(RequiredTool::Uninstaller, spec) {
        Ok(result) => classify_removal(result.exit_code),
        Err(error) => RemovalOutcome::Failed {
            exit_code: None,
            message: error.to_string(),
        },
    }
}

fn classify_removal(exit_code: i32) -> RemovalOutcome {
    match classify_exit_code(exit_code, &InstallSpec::default()) {
        ExitClass::Reported => RemovalOutcome::Removed {
            exit_code,
            restart_pending: false,
        },
        ExitClass::RebootRequired | ExitClass::RebootInitiated => RemovalOutcome::Removed {
            exit_code,
            restart_pending: true,
        },
        ExitClass::AlreadyRunning => RemovalOutcome::Failed {
            exit_code: Some(exit_code),
            message: "another installation is in progress (1618); try again when it ends"
                .to_owned(),
        },
        // The two update classes and `Unknown` cannot come out of `classify_exit_code`; they
        // are named here so that a new class has to be decided for a removal too.
        ExitClass::UserCancelled
        | ExitClass::AnotherVersionPresent
        | ExitClass::NoApplicableUpgrade
        | ExitClass::NoInstalledPackage
        | ExitClass::Failed
        | ExitClass::Unknown => RemovalOutcome::Failed {
            exit_code: Some(exit_code),
            message: format!("the uninstaller returned {exit_code}"),
        },
    }
}

fn remove_with_manager(
    manager: &str,
    identifier: &str,
    scope: Option<InstallScope>,
    drivers: &DriverSet,
    timeout: Duration,
    run: RemovalRun,
) -> RemovalOutcome {
    let Some(kind) = manager_source(manager) else {
        return RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::ManagerNotSupported {
                manager: manager.to_owned(),
            },
        };
    };
    let Some(driver) = drivers.for_source(kind) else {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: format!("no driver is available for {manager}"),
        };
    };
    let request = UninstallRequest {
        identifier,
        elevated: run.elevated,
        log_path: None,
        timeout,
    };
    match driver.uninstall(&request) {
        Ok(report) => match report.class {
            ExitClass::Reported => RemovalOutcome::Removed {
                exit_code: report.exit_code,
                restart_pending: false,
            },
            ExitClass::RebootRequired | ExitClass::RebootInitiated => RemovalOutcome::Removed {
                exit_code: report.exit_code,
                restart_pending: true,
            },
            // The update classes are merged here on purpose: `winget uninstall` is classified by
            // `classify_winget_exit_code`, which never gives them, and a removal that did not
            // succeed is a failure whatever the class, unless winget's code says that a person
            // can finish it. The message is this program's own English and not winget's:
            // `exit_sentence` is built from the name of the program that ran and its exit code,
            // and the run sent stdout and stderr to a null sink.
            _ => match winget_blocker(kind, report.exit_code, scope, run.elevated) {
                Some(blocker) => {
                    // The sentence a person reads does not carry the exit code.
                    log::warn!("{}", report.exit_sentence());
                    RemovalOutcome::ShowToUser {
                        command: None,
                        blocker,
                    }
                }
                None => RemovalOutcome::Failed {
                    exit_code: Some(report.exit_code),
                    message: report.exit_sentence(),
                },
            },
        },
        Err(error) => RemovalOutcome::Failed {
            exit_code: None,
            message: error.to_string(),
        },
    }
}

/// The blocker a failed removal is handed back with, or nothing when it stays a failure.
/// Only the exit codes of winget are read.
fn winget_blocker(
    kind: SourceKind,
    exit_code: i32,
    scope: Option<InstallScope>,
    elevated: bool,
) -> Option<RemovalBlocker> {
    if kind != SourceKind::Winget {
        return None;
    }
    // An elevated run asked for the machine scope only, which may not be where it is.
    let may_be_for_the_account = elevated && scope != Some(InstallScope::Machine);
    match exit_code {
        WINGET_NO_INSTALLED_PACKAGE | WINGET_SYSTEM_NOT_SUPPORTED | WINGET_ACCESS_DENIED
            if may_be_for_the_account =>
        {
            Some(RemovalBlocker::NotRemovedForTheComputer)
        }
        WINGET_NO_INSTALLED_PACKAGE => Some(RemovalBlocker::NotFoundByWinget),
        _ => None,
    }
}

/// Takes one application off again, once a person was shown `approved` and agreed.
///
/// The entry is assessed again. A refusal and an entry already removed answer as in
/// [`remove_entry`]. Otherwise the answer has to be the one that was shown, down to the name:
/// what Windows lists may have changed while the question was on screen. Then the recorded
/// method runs, or `msiexec` with the product code of the family member that was shown.
#[must_use]
pub fn remove_approved<I: Inventory>(
    entry: &ReceiptEntry,
    approved: &RemovalAssessment,
    inventory: &I,
    drivers: &DriverSet,
    timeout: Duration,
    run: RemovalRun,
) -> RemovalOutcome {
    let assessment = assess_removal(entry, inventory, run);
    let allows = matches!(
        assessment,
        RemovalAssessment::Allowed { .. } | RemovalAssessment::AllowedFamilyMember { .. }
    );
    if allows && assessment != *approved {
        return RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::ListingChanged,
        };
    }
    match assessment {
        RemovalAssessment::AlreadyRemoved { removed_at } => {
            RemovalOutcome::AlreadyRemoved { removed_at }
        }
        RemovalAssessment::HandedBack { command, blocker } => {
            RemovalOutcome::ShowToUser { command, blocker }
        }
        RemovalAssessment::Allowed { .. } => run_recorded(entry, drivers, timeout, run),
        RemovalAssessment::AllowedFamilyMember { product_code, .. } => {
            remove_with_msiexec(&product_code, timeout)
        }
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::detection::{InstallScope, InstalledPackage, RegistryView};

    use winforge_core::version::Version;

    use winforge_core::app::Application;
    use winforge_core::detection::{DetectionRule, FileCandidate, PathRoot, UninstallMethod};
    use winforge_core::ids::{AppId, Category, Priority};
    use winforge_core::install::InstallSpec;
    use winforge_core::plan::OperationKind;
    use winforge_core::source::SourceKind;

    use super::{
        before_missed_a_root, capture_uninstall, find_registration, find_resume, mark_removed,
        mark_resume_taken_up, read_receipt, read_resume, receipt_path, resume_path, scan_resumes,
        versions_disagree, write_receipt, write_resume,
    };
    use crate::error::EngineError;
    use winforge_core::plan::{PlanId, ResumeReason, ResumeState};
    use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};

    fn package(key: &str, name: &str) -> InstalledPackage {
        InstalledPackage {
            key: key.to_owned(),
            display_name: name.to_owned(),
            display_version: None,
            publisher: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            msi_product_code: None,
            upgrade_code: None,
            install_location: None,
            scope: InstallScope::Machine,
            view: RegistryView::Bits64,
        }
    }

    #[test]
    fn the_registration_that_appeared_during_the_installation_is_the_one() {
        let old = package("a", "Mozilla Firefox (x64 en-US)");
        let new = package("b", "Mozilla Firefox (x64 fr)");
        let before = vec![old.clone()];
        let after = vec![old, new];
        let found = find_registration("Firefox", None, &before, &after).unwrap();
        assert_eq!(found.key, "b");
    }

    #[test]
    fn a_single_new_registration_is_taken_even_when_named_differently() {
        let before = vec![package("a", "Something Else")];
        let after = vec![
            package("a", "Something Else"),
            package("b", "ACME Suite Pro"),
        ];
        assert_eq!(
            find_registration("Widget", None, &before, &after)
                .unwrap()
                .key,
            "b"
        );
    }

    #[test]
    fn two_equally_good_candidates_in_an_unnarrowed_scan_give_no_answer() {
        // Both registrations carry the identical display name on purpose. An unnarrowed
        // scan only keeps exact name matches, so only identical names tie at the best
        // tier and reach the ambiguity guard. Distinct names such as "Tool (x86)" match
        // nothing here and would turn this test vacuous.
        let after = vec![package("a", "Tool"), package("b", "Tool")];
        assert!(find_registration("Tool", None, &after, &after).is_none());
    }

    #[test]
    fn two_equally_good_candidates_from_a_root_missing_before_give_no_answer() {
        // The before sweep lost a whole root, so everything that root holds looks newly
        // created although nothing narrowed the scan. That case is now refused by the
        // lost-root condition before the ambiguity guard is consulted; the test
        // `two_equally_good_containment_candidates_are_refused_in_a_healthy_sweep` keeps the
        // guard itself covered.
        let present = package("a", "Something Else");
        let mut first = package("b", "Tool (x86)");
        first.view = RegistryView::Bits32;
        let mut second = package("c", "Tool (x64)");
        second.view = RegistryView::Bits32;
        let before = vec![present.clone()];
        let after = vec![present, first, second];
        assert!(find_registration("Tool", None, &before, &after).is_none());
    }

    #[test]
    fn two_equally_good_containment_candidates_are_refused_in_a_healthy_sweep() {
        // Covers the containment-tier ambiguity that the lost-root test above used to cover
        // before the lost-root condition started refusing earlier. Both new entries sit in
        // the same root as the entry already present before, so no root was missed and the
        // refusal can only come from the ambiguity guard, which this keeps under test.
        let present = package("a", "Something Else");
        let before = vec![present.clone()];
        let after = vec![
            present,
            package("b", "Tool (x86)"),
            package("c", "Tool (x64)"),
        ];
        assert!(!before_missed_a_root(&before, &after));
        assert!(find_registration("Tool", None, &before, &after).is_none());
    }

    #[test]
    fn an_unnarrowed_scan_does_not_hand_over_a_loosely_named_stranger() {
        // The sweep found nothing new, so the match runs over the whole machine with no
        // narrowing at all. A name that merely contains the wanted one proves nothing.
        // Git and GitHub Desktop come from different vendors and are different products,
        // yet the second name contains the first, so only the exact-name rule keeps it out.
        let stranger = package("a", "GitHub Desktop");
        let before = vec![stranger.clone()];
        let after = vec![stranger];
        assert!(find_registration("Git", None, &before, &after).is_none());
    }

    #[test]
    fn an_unnarrowed_scan_does_not_hand_over_a_stranger_named_by_a_part_of_the_wanted_name() {
        let stranger = package("a", "Visual Studio");
        let before = vec![stranger.clone()];
        let after = vec![stranger];
        assert!(find_registration("Visual Studio Code", None, &before, &after).is_none());
    }

    #[test]
    fn an_exact_name_match_is_still_accepted_when_nothing_looks_created() {
        let exact = package("a", "Visual Studio Code");
        let other = package("b", "Microsoft Visual Studio Code (User)");
        let before = vec![exact.clone(), other.clone()];
        let after = vec![exact, other];
        assert_eq!(
            find_registration("Visual Studio Code", None, &before, &after)
                .unwrap()
                .key,
            "a"
        );
    }

    fn in_root(key: &str, name: &str, scope: InstallScope, view: RegistryView) -> InstalledPackage {
        let mut registered = package(key, name);
        registered.scope = scope;
        registered.view = view;
        registered
    }

    /// A pair of sweeps where the before scan never read the 32-bit machine root, which the
    /// after scan did, and that root holds the given packages.
    fn missed_root_sweeps(
        in_missed_root: &[(&str, &str)],
    ) -> (Vec<InstalledPackage>, Vec<InstalledPackage>) {
        let present = package("a", "Something Else");
        let mut after = vec![present.clone()];
        for (key, name) in in_missed_root {
            after.push(in_root(
                key,
                name,
                InstallScope::Machine,
                RegistryView::Bits32,
            ));
        }
        (vec![present], after)
    }

    #[test]
    fn a_containment_match_is_refused_when_the_before_sweep_missed_a_root() {
        let (before, after) =
            missed_root_sweeps(&[("b", "Acme Widget Pro"), ("c", "Unrelated Tool")]);
        assert!(find_registration("Widget", None, &before, &after).is_none());
    }

    #[test]
    fn an_exact_name_match_is_still_accepted_when_the_before_sweep_missed_a_root() {
        let (before, after) = missed_root_sweeps(&[("b", "Widget"), ("c", "Unrelated Tool")]);
        let found = find_registration("Widget", None, &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    #[test]
    fn the_single_new_registration_fallback_still_applies_when_the_before_sweep_missed_a_root() {
        // The tiers are removed, the result is not refused outright: the fallback is a
        // separate evidence channel and must still be reached and accepted.
        let (before, after) = missed_root_sweeps(&[("b", "ACME Suite Pro")]);
        let found = find_registration("Widget", None, &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    #[test]
    fn a_containment_match_is_refused_when_the_before_sweep_is_empty() {
        let after = vec![
            package("b", "Acme Widget Pro"),
            package("c", "Unrelated Tool"),
        ];
        assert!(before_missed_a_root(&[], &after));
        assert!(find_registration("Widget", None, &[], &after).is_none());
    }

    #[test]
    fn a_containment_match_is_accepted_when_every_root_in_the_after_sweep_was_read_before() {
        // Guard against the new condition being permanently on: the 32-bit root is read in
        // both sweeps here, and a second new registration keeps the fallback out of play.
        let present = package("a", "Something Else");
        let known = in_root("x", "Known", InstallScope::Machine, RegistryView::Bits32);
        let before = vec![present.clone(), known.clone()];
        let after = vec![
            present,
            known,
            in_root(
                "b",
                "Acme Widget Pro",
                InstallScope::Machine,
                RegistryView::Bits32,
            ),
            in_root(
                "c",
                "Unrelated Tool",
                InstallScope::Machine,
                RegistryView::Bits32,
            ),
        ];
        assert!(!before_missed_a_root(&before, &after));
        let found = find_registration("Widget", None, &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    #[test]
    fn a_root_present_in_neither_sweep_is_not_treated_as_a_loss() {
        // Only the 64-bit machine root exists on this machine, so the other two roots
        // contribute nothing to either sweep.
        let present = package("a", "Something Else");
        let before = vec![present.clone()];
        let after = vec![
            present,
            package("b", "Acme Widget Pro"),
            package("c", "Unrelated Tool"),
        ];
        assert!(!before_missed_a_root(&before, &after));
        let found = find_registration("Widget", None, &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    fn versioned(key: &str, name: &str, version: Option<&str>) -> InstalledPackage {
        let mut registered = package(key, name);
        registered.display_version = version.map(Version::parse);
        registered
    }

    /// A sweep where the before scan lost a registration, so a stranger whose name contains
    /// the wanted one looks newly created.
    fn find_stranger(version: Option<&str>, detected: Option<&str>) -> Option<String> {
        let present = package("a", "Something Else");
        let before = vec![present.clone()];
        let after = vec![present, versioned("b", "Acme Widget Pro", version)];
        let detected = detected.map(Version::parse);
        find_registration("Widget", detected.as_ref(), &before, &after)
            .map(|found| found.key.clone())
    }

    #[test]
    fn a_containment_match_with_another_first_version_number_is_refused() {
        assert_eq!(find_stranger(Some("3.1.0"), Some("7.2.0")), None);
    }

    #[test]
    fn a_containment_match_with_the_same_first_version_number_is_accepted() {
        assert_eq!(
            find_stranger(Some("7.1.0"), Some("7.2.0")).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn a_containment_match_without_a_registered_version_is_accepted() {
        assert_eq!(find_stranger(None, Some("7.2.0")).as_deref(), Some("b"));
    }

    #[test]
    fn a_containment_match_without_a_detected_version_is_accepted() {
        assert_eq!(find_stranger(Some("3.1.0"), None).as_deref(), Some("b"));
    }

    #[test]
    fn an_exact_name_match_is_accepted_even_when_the_first_version_numbers_differ() {
        let present = package("a", "Something Else");
        let before = vec![present.clone()];
        let after = vec![present, versioned("b", "Widget", Some("3.1.0"))];
        let detected = Version::parse("7.2.0");
        let found = find_registration("Widget", Some(&detected), &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    #[test]
    fn versions_that_differ_only_past_the_first_number_do_not_disagree() {
        // Regression guard for the measurement behind the first-number rule: these real
        // pairs would be wrongly refused by strict equality. The first two agree on their
        // first three numbers, so comparing the first three would accept them too. Zoom
        // shifts its third number, so it alone separates comparing the first number from
        // comparing the first three.
        for (registered, detected) in [
            ("6.5.3", "6.5.3.16364"),
            ("7.6.10.0", "7.6.10.500"),
            ("6.4.64378", "6.4.10.64378"),
        ] {
            let registered = Version::parse(registered);
            let detected = Version::parse(detected);
            assert!(!versions_disagree(Some(&registered), Some(&detected)));
            assert_eq!(
                find_stranger(Some(&registered.to_string()), Some(&detected.to_string()))
                    .as_deref(),
                Some("b")
            );
        }
    }

    #[test]
    fn the_single_new_registration_fallback_is_not_vetoed_by_a_version_disagreement() {
        // The fallback is a different evidence channel and is deliberately outside the veto.
        let before = vec![package("a", "Something Else")];
        let after = vec![
            package("a", "Something Else"),
            versioned("b", "ACME Suite Pro", Some("3.1.0")),
        ];
        let detected = Version::parse("7.2.0");
        let found = find_registration("Widget", Some(&detected), &before, &after);
        assert_eq!(found.map(|package| package.key.as_str()), Some("b"));
    }

    fn sandbox_application() -> Application {
        Application {
            format: None,
            id: AppId::new("windows-sandbox").unwrap(),
            name: "Windows Sandbox".to_owned(),
            category: Category::new("utility").unwrap(),
            description: "A disposable desktop.".to_owned(),
            homepage: None,
            sources: Vec::new(),
            detection: DetectionRule::File {
                candidates: vec![FileCandidate {
                    root: PathRoot::System,
                    path: "WindowsSandbox.exe".to_owned(),
                    read_version: false,
                }],
            },
            install: InstallSpec::default(),
            priority: Priority::new(50).unwrap(),
            default_required: false,
            tags: Vec::new(),
            dependencies: Vec::new(),
            environment_restrictions: Vec::new(),
            known_issues: Vec::new(),
            maintainer_notes: Vec::new(),
            preferred_update_source: None,
            last_verified: None,
            verified: false,
        }
    }

    /// Sweeps in which exactly one registration, quietly uninstallable, appeared between
    /// the two scans. The fallback of `find_registration` accepts it on no name evidence.
    fn one_stranger_appears() -> (Vec<InstalledPackage>, Vec<InstalledPackage>) {
        let mut stranger = package("b", "Unrelated Tool");
        stranger.quiet_uninstall_string = Some("unrelated.exe /quiet".to_owned());
        let before = vec![package("a", "Something Else")];
        let after = vec![package("a", "Something Else"), stranger];
        (before, after)
    }

    #[test]
    fn a_windows_feature_source_records_no_uninstall_method() {
        let (before, after) = one_stranger_appears();
        let application = sandbox_application();
        assert!(find_registration(&application.name, None, &before, &after).is_some());
        let record = capture_uninstall(
            OperationKind::Install,
            &application,
            None,
            SourceKind::WindowsFeature,
            "Containers-DisposableClientVM",
            &before,
            &after,
        );
        assert_eq!(record, None);
    }

    #[test]
    fn a_direct_source_adopts_a_lone_new_registration_whatever_its_name() {
        // This pins today's behaviour of a fallback that is recorded as the weakest line in
        // the matcher, not an endorsement of it.
        let (before, after) = one_stranger_appears();
        let record = capture_uninstall(
            OperationKind::Install,
            &sandbox_application(),
            None,
            SourceKind::Direct,
            "",
            &before,
            &after,
        )
        .unwrap();
        assert_eq!(
            record.method,
            UninstallMethod::QuietCommand {
                command: "unrelated.exe /quiet".to_owned()
            }
        );
        assert_eq!(record.registered_as.as_deref(), Some("Unrelated Tool"));
        assert_eq!(
            record.uninstall_string.as_deref(),
            Some("unrelated.exe /quiet")
        );
    }

    #[test]
    fn the_scope_and_location_are_read_off_the_registration() {
        let (before, mut after) = one_stranger_appears();
        let stranger = after.last_mut().unwrap();
        stranger.scope = InstallScope::User;
        stranger.install_location = Some("D:/Tools/Unrelated".to_owned());
        let record = capture_uninstall(
            OperationKind::Install,
            &sandbox_application(),
            None,
            SourceKind::Direct,
            "",
            &before,
            &after,
        )
        .unwrap();
        assert_eq!(record.scope, Some(InstallScope::User));
        assert_eq!(
            record.install_location.as_deref(),
            Some("D:/Tools/Unrelated")
        );
    }

    #[test]
    fn a_package_manager_with_no_registration_records_no_scope() {
        let record = capture_uninstall(
            OperationKind::Install,
            &sandbox_application(),
            None,
            SourceKind::Winget,
            "Example.Example",
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(record.scope, None);
        assert_eq!(record.install_location, None);
    }

    fn plan_id() -> PlanId {
        PlanId::from_time("2026-12-02T21:00:00Z".parse().unwrap())
    }

    fn resume_json(reason: &str, kind: &str) -> String {
        format!(
            r#"{{"format":1,"plan_id":"20261202T210000Z","stopped_at":"2026-12-02T21:00:00Z","reason":{reason},"completed":[],"remaining":["vlc"],"kind":"{kind}"}}"#
        )
    }

    /// A resume state whose reason is unknown to this build is now readable, so it lands in
    /// `ResumeScan.pending` and not in `ResumeScan.unreadable`. That routing change is the
    /// point of the fallback: an older build picks up the resume state a newer build wrote
    /// instead of reporting it as damaged.
    #[test]
    fn a_resume_state_with_an_unknown_reason_is_pending_and_not_unreadable() {
        let folder = tempfile::tempdir().unwrap();
        let json = resume_json(r#"{"kind":"a_future_reason","extra":1}"#, "install");
        std::fs::write(resume_path(folder.path(), &plan_id()).unwrap(), json).unwrap();
        let scan = scan_resumes(folder.path()).unwrap();
        assert!(scan.unreadable.is_empty());
        assert_eq!(scan.pending.len(), 1);
        assert_eq!(scan.pending[0].reason, ResumeReason::Unknown);
    }

    /// What the reason fallback does not fix: a resume state whose `kind` field holds a verb
    /// this build does not know still refuses to parse, because `OperationKind` has no
    /// fallback and is deliberately held back. The resume state is therefore protected on one
    /// of its two enums only.
    #[test]
    fn a_resume_state_with_an_unknown_verb_still_refuses_to_parse() {
        let folder = tempfile::tempdir().unwrap();
        let path = resume_path(folder.path(), &plan_id()).unwrap();
        let json = resume_json(r#"{"kind":"interrupted"}"#, "a_future_verb");
        std::fs::write(&path, json).unwrap();
        assert!(read_resume(&path).is_err());
        let scan = scan_resumes(folder.path()).unwrap();
        assert!(scan.pending.is_empty());
        assert_eq!(scan.unreadable.len(), 1);
    }

    #[test]
    fn the_taken_up_suffix_extends_the_resume_suffix() {
        assert!(super::TAKEN_UP_SUFFIX.starts_with(super::RESUME_SUFFIX));
    }

    fn resume_of(plan_id: &str) -> ResumeState {
        let json = resume_json(r#"{"kind":"interrupted"}"#, "install");
        let mut state: ResumeState = serde_json::from_str(&json).unwrap();
        state.plan_id = PlanId::from_text(plan_id);
        state
    }

    fn receipt_of(plan_id: &str) -> Receipt {
        Receipt {
            format: RECEIPT_FORMAT,
            plan_id: PlanId::from_text(plan_id),
            started_at: "2026-12-02T21:00:00Z".parse().unwrap(),
            finished_at: None,
            entries: Vec::new(),
        }
    }

    /// A receipt whose identifier is a traversal must neither be written nor marked, and
    /// nothing may appear outside the receipts folder.
    #[test]
    fn a_plan_id_that_is_not_one_file_name_is_refused_and_creates_nothing_outside() {
        let root = tempfile::tempdir().unwrap();
        let receipts = root.path().join("receipts");
        std::fs::create_dir_all(&receipts).unwrap();
        let app = AppId::new("vlc").unwrap();
        let removed_at: jiff::Timestamp = "2026-12-03T10:00:00Z".parse().unwrap();
        let bad_ids = [
            "..\\x",
            "../x",
            "a/b",
            "C:x",
            "..",
            ".",
            "",
            "x.",
            "a\0b",
            "\\\\server\\share\\x",
            "\\\\?\\C:\\x",
        ];
        for bad in bad_ids {
            let id = PlanId::from_text(bad);
            let error = receipt_path(&receipts, &id).unwrap_err();
            assert!(
                matches!(&error, EngineError::Io { source, .. }
                    if source.kind() == std::io::ErrorKind::InvalidInput),
                "{bad:?}"
            );
            assert!(resume_path(&receipts, &id).is_err(), "{bad:?}");
            assert!(find_resume(&receipts, &id).is_err(), "{bad:?}");
            assert!(write_resume(&receipts, &resume_of(bad)).is_err(), "{bad:?}");
            assert!(mark_resume_taken_up(&receipts, &id).is_err(), "{bad:?}");
            assert!(
                mark_removed(&receipts, &id, &app, removed_at).is_err(),
                "{bad:?}"
            );
            assert!(
                write_receipt(&receipts, &receipt_of(bad)).is_err(),
                "{bad:?}"
            );
        }
        let outside: Vec<_> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(outside, vec![std::ffi::OsString::from("receipts")]);
        assert_eq!(std::fs::read_dir(&receipts).unwrap().count(), 0);
    }

    #[test]
    fn a_normal_plan_id_still_names_its_files() {
        let folder = tempfile::tempdir().unwrap();
        let id = plan_id();
        assert_eq!(
            receipt_path(folder.path(), &id).unwrap(),
            folder.path().join("20261202T210000000Z.json")
        );
        let written = write_receipt(folder.path(), &receipt_of(id.as_str())).unwrap();
        assert!(written.is_file());
    }

    #[test]
    fn a_resume_state_with_a_tampered_plan_id_is_reported_unreadable_and_not_offered() {
        let folder = tempfile::tempdir().unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&resume_json(r#"{"kind":"interrupted"}"#, "install")).unwrap();
        value["plan_id"] = serde_json::Value::from("..\\x");
        std::fs::write(folder.path().join("x.resume.json"), value.to_string()).unwrap();
        let scan = scan_resumes(folder.path()).unwrap();
        assert!(scan.pending.is_empty());
        assert_eq!(scan.unreadable.len(), 1);
        assert!(matches!(scan.unreadable[0].error, EngineError::Json { .. }));
        assert!(scan.newest_pending().is_none());
    }

    #[test]
    fn a_receipt_with_a_tampered_plan_id_does_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let mut value = serde_json::to_value(receipt_of("20261202T210000Z")).unwrap();
        value["plan_id"] = serde_json::Value::from("../x");
        let path = folder.path().join("20261202T210000Z.json");
        std::fs::write(&path, value.to_string()).unwrap();
        assert!(matches!(read_receipt(&path), Err(EngineError::Json { .. })));
    }

    #[test]
    fn the_engine_and_the_type_share_one_rule() {
        for text in [
            "20261202T210000Z",
            "a-b_c",
            "",
            "..",
            "a/b",
            "a\\b",
            "x.",
            "C:x",
            "a b",
            "\u{e9}",
        ] {
            assert_eq!(
                super::is_plain_plan_id(text),
                PlanId::is_plain(text),
                "{text:?}"
            );
            assert_eq!(
                serde_json::from_value::<PlanId>(serde_json::Value::from(text)).is_ok(),
                super::is_plain_plan_id(text),
                "{text:?}"
            );
        }
    }
}
