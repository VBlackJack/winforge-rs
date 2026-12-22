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

//! Deciding whether what a receipt records may still be run.
//!
//! A receipt is a file that a process without administrator permission can write, and the
//! computer it describes moves on after it is written. So a recorded method is not run on the
//! receipt's word: a product code or a quiet command has to be what a registration publishes
//! now. When the recorded registration is gone, the one other product of the same family may
//! be offered, with the code its registration publishes now, and runs only once a person was
//! shown it. The decision is one function, so that whoever lists the removals and whoever runs
//! them cannot answer differently.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use winforge_core::detection::{
    InstallScope, InstalledPackage, Inventory, RemovalBlocker, UninstallMethod,
};
use winforge_core::plan::OperationKind;
use winforge_core::receipt::{ReceiptEntry, RegistrationSeen, UninstallRecord};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;

use crate::runner::{is_msiexec, split_command_line};

pub(crate) const WINGET_MANAGER: &str = "winget";
pub(crate) const CHOCOLATEY_MANAGER: &str = "chocolatey";

/// The one extension a program named by a quiet command may have.
const PROGRAM_EXTENSION: &str = "exe";

/// The folder under `ProgramData` where installers keep the copies they uninstall from.
#[cfg(windows)]
const PACKAGE_CACHE: &str = "Package Cache";

/// Characters no identifier handed to a package manager may hold: those the winget package
/// schema forbids, and `;`, which Chocolatey reads as a separator between packages. The
/// backslash matters most to winget: `ARP\User\X64\...` names a registration directly.
const FORBIDDEN_IN_IDENTIFIER: [char; 10] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|', ';'];

/// The word Chocolatey reads, in any case, as every package.
const EVERY_PACKAGE_KEYWORD: &str = "all";

/// How the run that asks for a removal is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemovalRun {
    /// Whether this process is elevated, as the caller already captured it.
    pub elevated: bool,
    /// Whether a person was shown what will be removed and agreed.
    pub confirmed: bool,
}

/// What may be done about one entry, decided against what Windows lists now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemovalAssessment {
    /// The recorded method may run.
    Allowed {
        /// The name Windows shows now for the registration that publishes the recorded method.
        /// Absent for a package manager, which removes by its own identifier.
        listed_as: Option<String>,
        /// Whether the registration was not seen to appear during the installation. True only
        /// when the run is confirmed: otherwise the entry is handed back.
        weak_evidence: bool,
    },
    /// The recorded registration is gone and one other product of its family is listed. It may be
    /// removed, but only after a person was shown this very answer: see
    /// [`remove_approved`](crate::receipts::remove_approved).
    AllowedFamilyMember {
        /// The product code of the live registration.
        product_code: String,
        /// The name Windows shows now for it.
        listed_as: String,
        /// The version Windows shows now for it.
        version: Option<Version>,
    },
    /// The receipt already records the removal.
    AlreadyRemoved {
        /// When it was removed.
        removed_at: jiff::Timestamp,
    },
    /// Nothing may run: the person has to do it.
    HandedBack {
        /// The command to show, when showing one is safe.
        command: Option<String>,
        /// Why it may not run.
        blocker: RemovalBlocker,
    },
}

/// Decides what may be done about `entry`, without running anything.
///
/// The order of the refusals is part of the answer: the first one that holds is the one a
/// person is told. A removal already recorded or never owed comes first, then what the
/// receipt alone rules out, and only then what the computer says.
#[must_use]
pub fn assess_removal<I: Inventory>(
    entry: &ReceiptEntry,
    inventory: &I,
    run: RemovalRun,
) -> RemovalAssessment {
    if let Some(removed_at) = entry.removed_at {
        return RemovalAssessment::AlreadyRemoved { removed_at };
    }
    // An update entry records no installation, whatever its outcome says.
    if entry.kind != OperationKind::Install || !entry.outcome.is_success() {
        return handed_back(None, RemovalBlocker::NotInstalledByThisRun);
    }
    let Some(record) = &entry.uninstall else {
        return handed_back(None, RemovalBlocker::MethodNotRecorded);
    };
    // An elevated process would run what one account publishes with administrator
    // permission, a package manager included. The match has no wildcard: a scope added later
    // must be decided here.
    let for_one_account = match record.scope {
        Some(InstallScope::User) => run.elevated,
        Some(InstallScope::Machine) | None => false,
    };
    match &record.method {
        UninstallMethod::Manual { command } => handed_back(
            Some(command.clone()),
            RemovalBlocker::PublishesNoQuietCommand,
        ),
        UninstallMethod::None => handed_back(None, RemovalBlocker::PublishesNoMethod),
        UninstallMethod::PackageManager { .. }
        | UninstallMethod::WindowsInstaller { .. }
        | UninstallMethod::QuietCommand { .. }
            if for_one_account =>
        {
            handed_back(None, RemovalBlocker::RegisteredForOneAccount)
        }
        UninstallMethod::PackageManager {
            manager,
            identifier,
        } => assess_manager(record.scope, manager, identifier, run),
        UninstallMethod::WindowsInstaller { .. } | UninstallMethod::QuietCommand { .. } => {
            assess_registration(record, inventory, run)
        }
    }
}

/// The source a recorded manager name stands for, or nothing for one this version cannot
/// drive.
pub(crate) fn manager_source(manager: &str) -> Option<SourceKind> {
    match manager {
        WINGET_MANAGER => Some(SourceKind::Winget),
        CHOCOLATEY_MANAGER => Some(SourceKind::Chocolatey),
        _ => None,
    }
}

/// The command a registration publishes for a person to run.
pub(crate) fn published_command(package: &InstalledPackage) -> Option<String> {
    package
        .uninstall_string
        .clone()
        .or_else(|| package.quiet_uninstall_string.clone())
}

fn handed_back(command: Option<String>, blocker: RemovalBlocker) -> RemovalAssessment {
    RemovalAssessment::HandedBack { command, blocker }
}

/// A removal by a package manager rests on the identifier this program gave the manager, not
/// on a registration, so no registration and no evidence is asked for.
fn assess_manager(
    scope: Option<InstallScope>,
    manager: &str,
    identifier: &str,
    run: RemovalRun,
) -> RemovalAssessment {
    if manager_source(manager).is_none() {
        return handed_back(
            None,
            RemovalBlocker::ManagerNotSupported {
                manager: manager.to_owned(),
            },
        );
    }
    if !is_plain_identifier(identifier) {
        return handed_back(None, RemovalBlocker::IdentifierNotPlain);
    }
    // No command: the only one at hand is the receipt's, which is not to be trusted.
    if !run.elevated && needs_elevation(scope) {
        return handed_back(None, RemovalBlocker::NeedsElevation);
    }
    RemovalAssessment::Allowed {
        listed_as: None,
        weak_evidence: false,
    }
}

/// A product code or a quiet command is run only when a registration publishes it now.
///
/// The method is compared and not the name, because a name often holds a version and changes
/// with an update. When no registration is found at all, another product of the recorded family
/// may be offered: see [`family_member`].
fn assess_registration<I: Inventory>(
    record: &UninstallRecord,
    inventory: &I,
    run: RemovalRun,
) -> RemovalAssessment {
    let packages = match inventory.installed_packages() {
        Ok(packages) => packages,
        Err(error) => {
            log::warn!("cannot read the installed applications: {error}");
            return handed_back(None, RemovalBlocker::RegistryNotRead);
        }
    };
    // Elevated, only the registrations of the computer count, whatever the receipt says: the
    // receipt sits in a folder that an unelevated process can write.
    let wanted_scope = if run.elevated {
        Some(InstallScope::Machine)
    } else {
        record.scope
    };
    // A record written before the key and the view existed has neither, and is matched by
    // what is published alone. Registry key names ignore case.
    let at_recorded_place: Vec<&InstalledPackage> = packages
        .iter()
        .filter(|package| wanted_scope.is_none_or(|scope| package.scope == scope))
        .filter(|package| {
            record
                .registry_key
                .as_deref()
                .is_none_or(|key| package.key.eq_ignore_ascii_case(key))
                && record.registry_view.is_none_or(|view| package.view == view)
        })
        .collect();
    let Some(live) = at_recorded_place
        .iter()
        .find(|package| package.uninstall_method() == record.method)
    else {
        if record.registry_key.is_some() && !at_recorded_place.is_empty() {
            return handed_back(None, RemovalBlocker::RegistrationChanged);
        }
        return assess_family(record, &packages, wanted_scope, run);
    };
    let appeared = match record.registration {
        RegistrationSeen::Appeared => true,
        RegistrationSeen::AlreadyThere | RegistrationSeen::NotKnown => false,
    };
    if !appeared && !run.confirmed {
        return handed_back(None, RemovalBlocker::WeakEvidence);
    }
    if !run.elevated && needs_elevation(Some(live.scope)) {
        return handed_back(published_command(live), RemovalBlocker::NeedsElevation);
    }
    if let UninstallMethod::QuietCommand { command } = &record.method
        && let Some(blocker) = program_blocker(command, run.elevated, &protected_folders())
    {
        return handed_back(None, blocker);
    }
    RemovalAssessment::Allowed {
        listed_as: Some(live.display_name.clone()),
        weak_evidence: !appeared,
    }
}

/// The one listed product of the family the record names, with its product code, among the
/// registrations of the admitted scope.
///
/// Only a product code can be replaced by another one of the family. With two candidates,
/// nothing says which one is meant.
fn family_member<'a>(
    record: &UninstallRecord,
    packages: &'a [InstalledPackage],
    wanted_scope: Option<InstallScope>,
) -> Option<(&'a InstalledPackage, &'a str)> {
    if !matches!(record.method, UninstallMethod::WindowsInstaller { .. }) {
        return None;
    }
    let family = record.upgrade_code.as_deref()?;
    let mut members = packages
        .iter()
        .filter(|package| wanted_scope.is_none_or(|scope| package.scope == scope))
        .filter(|package| {
            package
                .upgrade_code
                .as_deref()
                .is_some_and(|code| code.eq_ignore_ascii_case(family))
        })
        .filter_map(|package| Some((package, package.msi_product_code.as_deref()?)));
    let member = members.next()?;
    members.next().is_none().then_some(member)
}

/// What may be done when the recorded registration is not found.
///
/// Nothing shows that the other product of the family replaced the recorded one, so it is never
/// removed unconfirmed, whatever was seen at the installation: that was seen of the
/// registration that is gone.
fn assess_family(
    record: &UninstallRecord,
    packages: &[InstalledPackage],
    wanted_scope: Option<InstallScope>,
    run: RemovalRun,
) -> RemovalAssessment {
    let Some((member, product_code)) = family_member(record, packages, wanted_scope) else {
        return handed_back(None, RemovalBlocker::RegistrationNotFound);
    };
    if !run.confirmed {
        return handed_back(None, RemovalBlocker::OnlyTheFamilyMatches);
    }
    // No command: nobody has checked the name of this entry yet.
    if !run.elevated && needs_elevation(Some(member.scope)) {
        return handed_back(None, RemovalBlocker::NeedsElevation);
    }
    RemovalAssessment::AllowedFamilyMember {
        product_code: product_code.to_owned(),
        listed_as: member.display_name.clone(),
        version: member.display_version.clone(),
    }
}

/// Whether taking off what has this scope needs an elevated process.
///
/// Decided from what a registration published. The scope is the fact this rule uses: an
/// installation registered for the computer lives under `HKEY_LOCAL_MACHINE` and in folders
/// only an administrator can write, so taking it off needs the same rights it was put on
/// with, whichever program does it. One registered for one user touches only that user's own
/// keys and folders and needs none.
///
/// The install location is deliberately not consulted. The case this rule misses is an
/// installer that writes a per-user registration for something it put in a machine-wide
/// folder such as `C:\Program Files`: that removal is not refused here and fails on its own.
///
/// - A Windows Installer product code and a published quiet command are asked about with the
///   scope of the live registration, which always has one.
/// - A package manager is asked about with the scope of the record, which is absent when no
///   registration was read. The manager is then left to refuse by itself rather than this
///   program guessing.
///
/// The scope is matched, not compared with `==`: a variant added later must be decided here
/// rather than defaulting to "no elevation needed", because this answer gates a refusal.
fn needs_elevation(scope: Option<InstallScope>) -> bool {
    match scope {
        Some(InstallScope::Machine) => true,
        Some(InstallScope::User) | None => false,
    }
}

/// Whether `identifier` can only be read by a package manager as the name of one package.
///
/// A leading `-` would be read as an option, and [`EVERY_PACKAGE_KEYWORD`] as all of them.
/// Both managers are held to the same rule.
fn is_plain_identifier(identifier: &str) -> bool {
    !identifier.is_empty()
        && !identifier.starts_with('-')
        && !identifier.eq_ignore_ascii_case(EVERY_PACKAGE_KEYWORD)
        && !identifier.chars().any(|character| {
            character.is_whitespace()
                || character.is_control()
                || FORBIDDEN_IN_IDENTIFIER.contains(&character)
        })
}

/// Why the program a quiet command names may not be run, or nothing when it may.
///
/// `protected` is the folders an elevated process may take a program from. This is a rule
/// about the place and not a proof: some installers make their own folder under Program Files
/// writable by everybody.
fn program_blocker(command: &str, elevated: bool, protected: &[PathBuf]) -> Option<RemovalBlocker> {
    let (program, _) = split_command_line(command);
    // The runner always takes this one from the system directory, however it is written.
    if is_msiexec(&program) {
        return None;
    }
    let program = Path::new(&program);
    if !is_full_program_path(program) {
        return Some(RemovalBlocker::ProgramNotAFullPath);
    }
    if elevated && !is_in_protected_folder(program, protected, resolve_links) {
        return Some(RemovalBlocker::ProgramOutsideProtectedFolders);
    }
    None
}

/// Whether `path` is `X:\...\name.exe` with no `..`. A bare name, a relative path, a network
/// share and a `\\?\` path are none of these.
fn is_full_program_path(path: &Path) -> bool {
    let mut components = path.components();
    let on_a_drive = matches!(
        components.next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    );
    on_a_drive
        && matches!(components.next(), Some(Component::RootDir))
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        && path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(PROGRAM_EXTENSION))
}

/// The path with its links resolved, as the file system reports it.
fn resolve_links(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

/// Whether `program` is under one of the `protected` folders, both as written and once
/// `resolve` has followed its links.
///
/// A program that is not found is judged as written: the runner then says it is missing. Any
/// other failure to resolve it refuses, because where it leads is not known. `resolve` is
/// [`resolve_links`] outside the tests, which cannot count on being allowed to create a link.
fn is_in_protected_folder(
    program: &Path,
    protected: &[PathBuf],
    resolve: impl Fn(&Path) -> io::Result<PathBuf>,
) -> bool {
    if !protected.iter().any(|folder| is_within(program, folder)) {
        return false;
    }
    let resolved = match resolve(program) {
        Ok(resolved) => resolved,
        Err(error) => return error.kind() == io::ErrorKind::NotFound,
    };
    protected
        .iter()
        .any(|folder| resolve(folder).is_ok_and(|folder| is_within(&resolved, &folder)))
}

/// Whether `path` is below `folder`, compared component by component and ignoring case, so
/// that `C:\Program Files Evil` is not taken for `C:\Program Files`.
fn is_within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    folder.components().all(|wanted| {
        parts
            .next()
            .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(wanted.as_os_str()))
    }) && parts.next().is_some()
}

/// The folders only an administrator is meant to write, asked of Windows and never read from
/// the environment, which is inherited from whoever started this process.
///
/// The Windows folder is left out on purpose: it holds `cmd.exe` and `rundll32.exe`.
#[cfg(windows)]
fn protected_folders() -> Vec<PathBuf> {
    use winsafe::co;

    let ask = |id: &co::KNOWNFOLDERID| {
        winsafe::SHGetKnownFolderPath(id, co::KF::DEFAULT, None)
            .map(PathBuf::from)
            .inspect_err(|error| log::warn!("cannot ask Windows for a protected folder: {error}"))
            .ok()
    };
    [
        ask(&co::KNOWNFOLDERID::ProgramFiles),
        ask(&co::KNOWNFOLDERID::ProgramFilesX86),
        ask(&co::KNOWNFOLDERID::ProgramData).map(|folder| folder.join(PACKAGE_CACHE)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(not(windows))]
fn protected_folders() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod identifier_tests {
    use super::is_plain_identifier;

    #[test]
    fn an_identifier_as_a_manager_publishes_it_is_plain() {
        assert!(is_plain_identifier("Mozilla.Firefox"));
        assert!(is_plain_identifier("notepadplusplus.install"));
        assert!(is_plain_identifier("allway-sync"));
        assert!(is_plain_identifier("all.tools"));
        assert!(is_plain_identifier("9NBLGGH4NNS1"));
    }

    #[test]
    fn an_empty_identifier_is_not_plain() {
        assert!(!is_plain_identifier(""));
    }

    #[test]
    fn an_identifier_that_reads_as_an_option_is_not_plain() {
        assert!(!is_plain_identifier("--all"));
    }

    #[test]
    fn an_identifier_with_the_package_separator_is_not_plain() {
        assert!(!is_plain_identifier("a;b"));
    }

    #[test]
    fn the_word_for_every_package_is_not_a_plain_identifier() {
        assert!(!is_plain_identifier("all"));
        assert!(!is_plain_identifier("ALL"));
    }

    #[test]
    fn an_identifier_with_white_space_or_a_control_character_is_not_plain() {
        assert!(!is_plain_identifier("Mozilla Firefox"));
        assert!(!is_plain_identifier("Mozilla\tFirefox"));
        assert!(!is_plain_identifier("Mozilla\u{7}Firefox"));
    }

    #[test]
    fn an_identifier_with_a_character_the_schema_forbids_is_not_plain() {
        for character in ['\\', '/', ':', '*', '?', '"', '<', '>', '|'] {
            assert!(
                !is_plain_identifier(&format!("Mozilla{character}Firefox")),
                "{character:?}"
            );
        }
    }
}

#[cfg(all(test, windows))]
mod program_tests {
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    use winforge_core::detection::RemovalBlocker;

    use super::{is_in_protected_folder, program_blocker};

    fn protected() -> Vec<PathBuf> {
        vec![PathBuf::from(r"C:\Program Files")]
    }

    fn not_full(command: &str) {
        assert_eq!(
            program_blocker(command, false, &protected()),
            Some(RemovalBlocker::ProgramNotAFullPath),
            "{command}"
        );
    }

    #[test]
    fn the_windows_installer_is_accepted_by_its_name_alone() {
        for command in ["msiexec /x {A} /qn", "MsiExec.EXE /x {A} /qn"] {
            assert_eq!(program_blocker(command, true, &[]), None, "{command}");
        }
    }

    #[test]
    fn a_bare_program_name_is_refused() {
        not_full("unins000.exe /S");
    }

    #[test]
    fn a_relative_path_is_refused() {
        not_full(r"tool\unins000.exe /S");
        not_full(r"\tool\unins000.exe /S");
        not_full(r"C:tool\unins000.exe /S");
    }

    #[test]
    fn a_path_with_a_parent_reference_is_refused() {
        not_full(r#""C:\Program Files\..\Tool\unins000.exe" /S"#);
    }

    #[test]
    fn a_network_path_is_refused() {
        not_full(r"\\server\share\unins000.exe /S");
    }

    #[test]
    fn a_verbatim_path_is_refused() {
        not_full(r"\\?\C:\Tool\unins000.exe /S");
    }

    #[test]
    fn a_script_is_refused() {
        not_full(r"C:\Tool\uninstall.bat");
    }

    #[test]
    fn a_full_path_outside_the_protected_folders_is_accepted_without_elevation() {
        assert_eq!(
            program_blocker(r"D:\Tool\unins000.EXE /S", false, &protected()),
            None
        );
    }

    #[test]
    fn an_elevated_run_refuses_a_program_outside_the_protected_folders() {
        assert_eq!(
            program_blocker(r"D:\Tool\unins000.exe /S", true, &protected()),
            Some(RemovalBlocker::ProgramOutsideProtectedFolders)
        );
    }

    #[test]
    fn a_folder_whose_name_only_starts_like_a_protected_one_is_refused() {
        assert_eq!(
            program_blocker(r#""C:\Program Files Evil\x.exe""#, true, &protected()),
            Some(RemovalBlocker::ProgramOutsideProtectedFolders)
        );
    }

    #[test]
    fn a_protected_folder_is_recognised_whatever_its_case() {
        assert_eq!(
            program_blocker(
                r#""c:\PROGRAM FILES\winforge-no-such-folder\x.exe""#,
                true,
                &protected()
            ),
            None
        );
    }

    #[test]
    fn a_program_that_exists_inside_a_protected_folder_is_accepted() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("protected");
        fs::create_dir(&folder).unwrap();
        let program = folder.join("x.exe");
        fs::write(&program, b"").unwrap();

        let command = format!("\"{}\"", program.display());

        assert_eq!(program_blocker(&command, true, &[folder]), None);
    }

    const INSIDE: &str = r"C:\Program Files\App\x.exe";

    /// Whether [`INSIDE`] is accepted when resolving it answers `target`. A folder resolves to
    /// itself.
    fn accepted_when_resolved(target: fn() -> io::Result<PathBuf>) -> bool {
        is_in_protected_folder(Path::new(INSIDE), &protected(), |path| {
            if path == Path::new(INSIDE) {
                target()
            } else {
                Ok(path.to_path_buf())
            }
        })
    }

    #[test]
    fn a_program_that_leads_out_of_a_protected_folder_is_refused() {
        let target = || Ok(PathBuf::from(r"D:\Elsewhere\x.exe"));

        assert!(!accepted_when_resolved(target));
    }

    #[test]
    fn a_program_that_leads_elsewhere_inside_a_protected_folder_is_accepted() {
        let target = || Ok(PathBuf::from(r"C:\Program Files\Other\x.exe"));

        assert!(accepted_when_resolved(target));
    }

    #[test]
    fn a_program_that_is_not_found_is_judged_as_written() {
        let target = || Err(io::ErrorKind::NotFound.into());

        assert!(accepted_when_resolved(target));
    }

    #[test]
    fn a_program_that_cannot_be_resolved_for_another_reason_is_refused() {
        let target = || Err(io::ErrorKind::PermissionDenied.into());

        assert!(!accepted_when_resolved(target));
    }
}
