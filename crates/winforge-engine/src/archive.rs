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

//! The offline archive: the installers of a selection fetched once, kept in a folder, and
//! installed later on a computer with no network.
//!
//! The folder holds `profile.toml`, a copy of the executable, and
//! `artifacts/<app-id>/<file>` for every application, next to `artifacts/manifest.json`,
//! which says what each file is. Writing it is [`pack`]; reading it back before anything is
//! installed is [`open_archive`].
//!
//! Three rules shape this module, and each is a decision recorded in `docs/decisions.md`.
//!
//! **The archive is all or nothing.** Every application of the selection, and every required
//! dependency, must be one this program can fetch from a vendor URL and run unattended.
//! One that cannot refuses the whole archive, with each such application and its typed
//! reason, and nothing is written. There is no partial archive: an archive that installs
//! only some of a profile on a machine with no network is a trap.
//!
//! **The manifest records the declared URL, never the one a redirect led to.** A redirect to
//! a signed download carries a signature and a token in its query, and the manifest is a file
//! somebody is handed. The URL is also what the installing side compares with its own
//! catalog: an archive packed against another catalog is refused.
//!
//! **Installing re-checks every file before it runs the first one.** The bytes are hashed
//! again and sniffed again, and any file that is missing, changed or not an installer refuses
//! the whole run. A hash proves the file is unchanged since it was packed. It proves more, that
//! the file is the one the vendor published, only when the catalog pins a digest, and the
//! manifest says per file whether it did ([`ManifestEntry::catalog_pinned`]).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionOutcome, DetectionRule, InstalledPackage, Inventory};
use winforge_core::ids::AppId;
use winforge_core::plan::{Plan, SkipReason};
use winforge_core::source::{DirectSource, Sha256Digest, SourceKind};

use crate::download::{
    DownloadEvent, DownloadOptions, DownloadSet, DownloadedArtifact, direct_jobs, download_jobs,
};
use crate::error::{EngineError, IoAction};
use crate::planner::{PlanOptions, build_plan};
use crate::verify::{ContentKind, SNIFF_LENGTH, StreamHasher, sniff};

/// The format number of the manifest this build writes, and the newest one it reads.
pub const MANIFEST_FORMAT: u32 = 1;

/// The oldest manifest format this build still reads.
///
/// It is 1 because format 1 is what the published pre-release `v0.1.0-pre.1` writes, and the
/// archives that build produced must keep being readable. Raising [`MANIFEST_FORMAT`] past 1
/// therefore leaves this at 1 unless dropping those archives is decided and written down. A
/// format number lower than this, or higher than [`MANIFEST_FORMAT`], is refused.
pub const MIN_MANIFEST_FORMAT: u32 = 1;

/// The folder of an archive that holds the artifacts and the manifest.
pub const ARTIFACTS_DIRECTORY: &str = "artifacts";

/// The name of the manifest, inside [`ARTIFACTS_DIRECTORY`].
pub const MANIFEST_FILE_NAME: &str = "manifest.json";

/// The name of the profile at the root of an archive.
pub const PROFILE_FILE_NAME: &str = "profile.toml";

/// The name the copy of the executable is given at the root of an archive.
pub const EXECUTABLE_FILE_NAME: &str = "winforge.exe";

/// The attribute Windows sets on a symbolic link or a junction.
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Numbers the folder of each copy a verification makes.
static COPY_SERIAL: AtomicU64 = AtomicU64::new(0);

/// How many bytes are read from a file at a time while it is hashed.
const READ_BUFFER: usize = 64 * 1024;

/// What an archive says about itself: which file holds which application's installer, and
/// what its bytes were when it was packed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The format number of this file.
    pub format: u32,
    /// When the archive was written.
    pub created_at: jiff::Timestamp,
    /// The version of the program that wrote it.
    pub winforge_version: String,
    /// One entry per installer, in installation order.
    pub entries: Vec<ManifestEntry>,
}

/// One installer of an archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// The application.
    pub app_id: AppId,
    /// The URL the catalog declared, as written there. Never the address a redirect led to.
    pub url: String,
    /// The name of the file, inside `artifacts/<app-id>/`. A bare name: it never holds a
    /// separator.
    pub file: String,
    /// How many bytes the file had when it was packed.
    pub bytes: u64,
    /// The SHA256 the file had when it was packed.
    pub sha256: Sha256Digest,
    /// Whether the catalog pinned a digest and the file matched it at that moment. `false`
    /// means the hash above proves only that the file is unchanged since it was packed.
    pub catalog_pinned: bool,
}

impl Manifest {
    /// A manifest of this build, stamped now, for `entries`.
    #[must_use]
    pub fn new(entries: Vec<ManifestEntry>) -> Self {
        Self {
            format: MANIFEST_FORMAT,
            created_at: jiff::Timestamp::now(),
            winforge_version: env!("CARGO_PKG_VERSION").to_owned(),
            entries,
        }
    }

    /// The entry of `app_id`, if the archive has one.
    #[must_use]
    pub fn entry(&self, app_id: &AppId) -> Option<&ManifestEntry> {
        self.entries.iter().find(|entry| entry.app_id == *app_id)
    }
}

/// Why one application keeps an archive from being packed or installed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    /// The planner left it out for a reason that cannot be served from an archive: no
    /// vendor URL this program can follow, an installer that needs a window, or an
    /// application the catalog does not have.
    Skipped(SkipReason),
    /// The manifest has no entry for it.
    NotPacked,
    /// The catalog declares another URL than the one the archive was packed from.
    UrlChanged {
        /// The URL in the manifest.
        packed: String,
        /// The URL the catalog declares now.
        current: String,
    },
    /// The file name in the manifest is not a bare name, so it could lead out of the archive.
    UnsafeFileName {
        /// The name as the manifest has it.
        file: String,
    },
    /// The file is not where the manifest says.
    FileMissing {
        /// The name as the manifest has it.
        file: String,
    },
    /// The folder or the file is a symbolic link or a junction, which could lead out of the
    /// archive.
    ReparsePoint {
        /// The name as the manifest has it.
        file: String,
    },
    /// The file could not be read.
    Unreadable {
        /// What the system said.
        detail: String,
    },
    /// The file is not the one that was packed.
    Changed {
        /// The hash the manifest records.
        expected: Sha256Digest,
        /// The hash the file has now.
        actual: Sha256Digest,
    },
    /// The file is not the one the catalog pins now.
    PinMismatch {
        /// The digest the catalog pins.
        expected: Sha256Digest,
        /// The hash the file has.
        actual: Sha256Digest,
    },
    /// The first bytes of the file are not those of an installer.
    NotAnInstaller {
        /// What they say it is.
        found: ContentKind,
    },
}

/// One application named in a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The application.
    pub app_id: AppId,
    /// Why.
    pub reason: RefusalReason,
}

/// What stops an archive from being written or installed from.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// The whole archive is refused, for each of these applications.
    #[error("the archive is refused for {} application(s)", .0.len())]
    Refused(Vec<Refusal>),
    /// An installer could not be fetched or did not pass its checks while packing.
    #[error("cannot fetch the installer of {app_id}")]
    Download {
        /// The application.
        app_id: AppId,
        /// What went wrong.
        #[source]
        source: EngineError,
    },
    /// The folder to pack into already holds something.
    #[error("{0:?} is not empty")]
    DestinationNotEmpty(PathBuf),
    /// The folder has no manifest.
    #[error("no manifest at {0:?}")]
    ManifestMissing(PathBuf),
    /// The manifest is in a format this build does not read.
    ///
    /// The variant keeps a single `supported` number, the newest one this build reads, and the
    /// message names the whole accepted range in words using [`MIN_MANIFEST_FORMAT`]: that is
    /// the smaller change, and the message states both bounds, so it is no half-truth.
    #[error(
        "manifest format {found}, this build reads formats {min} to {supported}",
        min = MIN_MANIFEST_FORMAT
    )]
    ManifestFormat {
        /// The number the file declares.
        found: u32,
        /// The newest number this build reads.
        supported: u32,
    },
    /// A file could not be read or written, or the manifest is not valid JSON.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

/// An inventory that finds nothing, so that the plan of an archive leaves out nothing for
/// being installed already: what is on this computer is no reason to leave it off the one
/// that is handed to another.
struct NothingInstalled;

impl Inventory for NothingInstalled {
    type Error = std::convert::Infallible;

    fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
        Ok(DetectionOutcome::Absent)
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
        Ok(Vec::new())
    }
}

/// The plan options of everything that works from an archive: vendor installers only. A
/// package manager is never reached, so it is never probed and never needed.
#[must_use]
pub fn archive_plan_options() -> PlanOptions {
    PlanOptions {
        source_order: vec![SourceKind::Direct],
    }
}

/// What the planner left out of `plan` that an archive cannot do without.
///
/// An application already present and one whose presence cannot be told are left out of an
/// installation on purpose and stay left out: neither is a reason to refuse. Every other
/// reason, including one this build does not know, is.
#[must_use]
pub fn plan_refusals(plan: &Plan) -> Vec<Refusal> {
    plan.skipped
        .iter()
        .filter(|skipped| {
            !matches!(
                skipped.reason,
                SkipReason::AlreadyPresent { .. } | SkipReason::DetectionUnsupported { .. }
            )
        })
        .map(|skipped| Refusal {
            app_id: skipped.app_id.clone(),
            reason: RefusalReason::Skipped(skipped.reason.clone()),
        })
        .collect()
}

/// What an archive of a selection would hold.
#[derive(Debug)]
pub struct PackPlan {
    plan: Plan,
    jobs: Vec<(AppId, DirectSource)>,
}

impl PackPlan {
    /// The plan: every application of the archive, required dependencies included, in
    /// installation order.
    #[must_use]
    pub const fn plan(&self) -> &Plan {
        &self.plan
    }
}

/// Decides what an archive of `ids` would hold, before anything is fetched or written.
///
/// Detection is not asked: an application this computer has is packed like any other.
///
/// # Errors
///
/// [`ArchiveError::Refused`] naming every application that cannot be served from an archive,
/// with the reason. [`ArchiveError::Engine`] when a required dependency is unknown or the
/// dependencies loop.
pub fn plan_pack(
    catalog: &Catalog,
    ids: &[AppId],
    environment: Environment,
) -> Result<PackPlan, ArchiveError> {
    let plan = build_plan(
        catalog,
        ids,
        &NothingInstalled,
        environment,
        &archive_plan_options(),
    )?;
    let refusals = plan_refusals(&plan);
    if !refusals.is_empty() {
        return Err(ArchiveError::Refused(refusals));
    }
    let jobs = direct_jobs(&plan, catalog);
    // An operation with no job would be left out of the archive without a word, so it
    // refuses the archive instead.
    let missing: Vec<Refusal> = plan
        .operations
        .iter()
        .filter(|operation| !jobs.iter().any(|(id, _)| *id == operation.app_id))
        .map(|operation| Refusal {
            app_id: operation.app_id.clone(),
            reason: RefusalReason::Skipped(SkipReason::NoSupportedSource),
        })
        .collect();
    if !missing.is_empty() {
        return Err(ArchiveError::Refused(missing));
    }
    Ok(PackPlan { plan, jobs })
}

/// What goes into the archive besides the installers.
#[derive(Debug, Clone, Copy)]
pub struct PackContents<'a> {
    /// The text of `profile.toml`.
    pub profile: &'a str,
    /// The program to copy next to it, when one is to be copied.
    pub executable: Option<&'a Path>,
}

/// Fetches the installers of `to_pack` into `destination` and writes the archive around them.
///
/// `destination` must not exist, or be an empty folder. The manifest is written last, so a
/// run that is cut short leaves a folder with no manifest, which nothing installs from. When
/// anything fails, what this call created is removed again: no installer, no `.part` file and
/// no folder it made stays behind.
///
/// `options` decides the hosts, the timeouts and the scheme as it does for a download; the
/// hosts of the catalog's own URLs are added here, as [`crate::download::download_plan`]
/// does.
///
/// # Errors
///
/// [`ArchiveError::DestinationNotEmpty`] before anything is written,
/// [`ArchiveError::Download`] for the first installer that cannot be fetched or fails a
/// check, including a digest that differs from the one the catalog pins, and
/// [`ArchiveError::Engine`] when a file cannot be written.
pub fn pack(
    catalog: &Catalog,
    to_pack: &PackPlan,
    destination: &Path,
    contents: &PackContents<'_>,
    options: &DownloadOptions,
    observer: &(dyn Fn(&DownloadEvent) + Sync),
) -> Result<Manifest, ArchiveError> {
    ensure_empty(destination)?;
    // The topmost folder that does not exist yet is the one a failure removes, so that a
    // destination several levels deep leaves no empty parents behind.
    let created = topmost_missing(destination);
    let result = write_archive(catalog, to_pack, destination, contents, options, observer);
    if result.is_err() {
        discard(destination, created.as_deref());
    }
    result
}

/// Refuses a destination that holds anything.
fn ensure_empty(destination: &Path) -> Result<(), ArchiveError> {
    if !destination.exists() {
        return Ok(());
    }
    let mut entries = fs::read_dir(destination).map_err(|_| {
        // A file, or a folder that cannot be listed, is not somewhere to pack into.
        ArchiveError::DestinationNotEmpty(destination.to_path_buf())
    })?;
    if entries.next().is_some() {
        return Err(ArchiveError::DestinationNotEmpty(destination.to_path_buf()));
    }
    Ok(())
}

/// The topmost ancestor of `path`, `path` included, that does not exist.
fn topmost_missing(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .take_while(|ancestor| !ancestor.as_os_str().is_empty() && !ancestor.exists())
        .last()
        .map(Path::to_path_buf)
}

/// Removes what [`pack`] may have created: the whole tree it made, or, in a folder that
/// existed, the three things it writes there.
fn discard(destination: &Path, created: Option<&Path>) {
    if let Some(root) = created {
        let _ = fs::remove_dir_all(root);
        return;
    }
    let _ = fs::remove_dir_all(destination.join(ARTIFACTS_DIRECTORY));
    let _ = fs::remove_file(destination.join(PROFILE_FILE_NAME));
    let _ = fs::remove_file(destination.join(EXECUTABLE_FILE_NAME));
}

fn write_archive(
    catalog: &Catalog,
    to_pack: &PackPlan,
    destination: &Path,
    contents: &PackContents<'_>,
    options: &DownloadOptions,
    observer: &(dyn Fn(&DownloadEvent) + Sync),
) -> Result<Manifest, ArchiveError> {
    let artifacts = destination.join(ARTIFACTS_DIRECTORY);
    fs::create_dir_all(&artifacts)
        .map_err(|error| EngineError::io(IoAction::Create, &artifacts, error))?;

    let mut options = options.clone();
    options.allow_catalog_hosts(catalog);
    let mut downloads = download_jobs(&to_pack.jobs, &artifacts, &options, observer);

    let mut entries = Vec::with_capacity(to_pack.jobs.len());
    for (app_id, direct) in &to_pack.jobs {
        let result = downloads
            .take(app_id)
            .unwrap_or_else(|| Err(EngineError::MissingArtifact(app_id.clone())));
        let artifact = result.map_err(|source| ArchiveError::Download {
            app_id: app_id.clone(),
            source,
        })?;
        entries.push(entry_of(app_id, direct, &artifact));
    }

    write_text(&destination.join(PROFILE_FILE_NAME), contents.profile)?;
    if let Some(executable) = contents.executable {
        let target = destination.join(EXECUTABLE_FILE_NAME);
        fs::copy(executable, &target)
            .map_err(|error| EngineError::io(IoAction::Write, &target, error))?;
    }
    let manifest = Manifest::new(entries);
    write_manifest(destination, &manifest)?;
    Ok(manifest)
}

/// The manifest entry of a file that was just fetched and checked.
fn entry_of(app_id: &AppId, direct: &DirectSource, artifact: &DownloadedArtifact) -> ManifestEntry {
    let file = artifact
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    ManifestEntry {
        app_id: app_id.clone(),
        // The address the catalog declares, which is not the one a redirect led to.
        url: direct.url.clone(),
        file,
        bytes: artifact.bytes,
        sha256: artifact.sha256,
        catalog_pinned: artifact.digest_verified,
    }
}

fn write_text(path: &Path, text: &str) -> Result<(), ArchiveError> {
    fs::write(path, text)
        .map_err(|error| EngineError::io(IoAction::Write, path, error))
        .map_err(ArchiveError::from)
}

/// Where the manifest of the archive in `root` is.
#[must_use]
pub fn manifest_path(root: &Path) -> PathBuf {
    root.join(ARTIFACTS_DIRECTORY).join(MANIFEST_FILE_NAME)
}

/// Where the installer of `app_id` is, given the name the manifest records for it.
#[must_use]
pub fn artifact_path(root: &Path, app_id: &AppId, file: &str) -> PathBuf {
    root.join(ARTIFACTS_DIRECTORY)
        .join(app_id.as_str())
        .join(file)
}

/// Writes the manifest of the archive in `root`, through a temporary file so that a crash
/// leaves no half-written manifest.
///
/// # Errors
///
/// [`ArchiveError::Engine`] when the file cannot be written.
pub fn write_manifest(root: &Path, manifest: &Manifest) -> Result<(), ArchiveError> {
    let path = manifest_path(root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| EngineError::io(IoAction::Create, parent, error))?;
    }
    let mut text = serde_json::to_string_pretty(manifest).map_err(|source| EngineError::Json {
        path: path.clone(),
        source,
    })?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text)
        .map_err(|error| EngineError::io(IoAction::Write, &temporary, error))?;
    fs::rename(&temporary, &path).map_err(|error| EngineError::io(IoAction::Save, &path, error))?;
    Ok(())
}

/// The part of a manifest that is read before the rest, so that a file written by a later
/// build is refused as a format and not as a parse error.
#[derive(Deserialize)]
struct FormatOnly {
    format: u32,
}

/// Reads the manifest of the archive in `root`.
///
/// # Errors
///
/// [`ArchiveError::ManifestMissing`] when there is none, [`ArchiveError::ManifestFormat`]
/// when its number is outside the range this build reads, and [`ArchiveError::Engine`] when it
/// cannot be read or parsed.
pub fn read_manifest(root: &Path) -> Result<Manifest, ArchiveError> {
    let path = manifest_path(root);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ArchiveError::ManifestMissing(path));
        }
        Err(error) => return Err(EngineError::io(IoAction::Read, &path, error).into()),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let parse_error = |source| {
        ArchiveError::from(EngineError::Json {
            path: path.clone(),
            source,
        })
    };
    let declared: FormatOnly = serde_json::from_str(text).map_err(parse_error)?;
    if !(MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT).contains(&declared.format) {
        return Err(ArchiveError::ManifestFormat {
            found: declared.format,
            supported: MANIFEST_FORMAT,
        });
    }
    serde_json::from_str(text).map_err(parse_error)
}

/// Checks everything an installation from the archive in `root` depends on, and hands back
/// the installers for the executor, before anything is run.
///
/// Each file is copied into `work_directory` (one subfolder per application) while it is
/// hashed, and what the executor is handed is the copy, never the file in the archive: the
/// bytes that are run are the bytes that were hashed, so replacing a file of the archive
/// after this call changes nothing. Copies of a refused run are removed again.
///
/// `plan` is the plan built with [`archive_plan_options`]. Two things refuse the whole run:
/// an application the plan could not serve, and any installer that is not in the archive, is
/// not at a safe name, is not the URL the catalog declares now, is not the file that was
/// packed, is not the digest the catalog pins now, or does not start like an installer. Every
/// application that fails is named, not only the first.
///
/// An installer counts as checked against the catalog (`digest_verified`) only when the
/// manifest says the catalog pinned its digest when it was packed and the catalog still pins
/// the same one. Anything else is a file that is unchanged since it was packed and nothing
/// more, and is reported so.
///
/// # Errors
///
/// [`ArchiveError::Refused`] naming each application that fails and why.
pub fn open_archive(
    root: &Path,
    work_directory: &Path,
    manifest: &Manifest,
    plan: &Plan,
    catalog: &Catalog,
) -> Result<DownloadSet, ArchiveError> {
    let mut refusals = plan_refusals(plan);
    let mut set = DownloadSet::empty();
    let mut staged: Vec<PathBuf> = Vec::new();
    let jobs = direct_jobs(plan, catalog);
    for operation in &plan.operations {
        let Some((app_id, direct)) = jobs.iter().find(|(id, _)| *id == operation.app_id) else {
            refusals.push(Refusal {
                app_id: operation.app_id.clone(),
                reason: RefusalReason::Skipped(SkipReason::NoSupportedSource),
            });
            continue;
        };
        match check_entry(root, work_directory, manifest, app_id, direct) {
            Ok(artifact) => {
                staged.push(artifact.path.clone());
                set.insert(app_id.clone(), Ok(artifact));
            }
            Err(reason) => refusals.push(Refusal {
                app_id: app_id.clone(),
                reason,
            }),
        }
    }
    if refusals.is_empty() {
        Ok(set)
    } else {
        for path in &staged {
            let _ = fs::remove_file(path);
        }
        Err(ArchiveError::Refused(refusals))
    }
}

/// Whether `path` is a symbolic link or a junction, without following it.
pub(crate) fn is_reparse_point(path: &Path) -> std::io::Result<bool> {
    let metadata = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let reparse = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    };
    #[cfg(not(windows))]
    let reparse = false;
    Ok(reparse || metadata.file_type().is_symlink())
}

/// Refuses an archive folder or file that is a reparse point, or a file that is not there.
fn check_not_linked(path: &Path, file: &str) -> Result<(), RefusalReason> {
    let missing = || RefusalReason::FileMissing {
        file: file.to_owned(),
    };
    let folder = path.parent().ok_or_else(missing)?;
    for target in [folder, path] {
        match is_reparse_point(target) {
            Ok(false) => {}
            Ok(true) => {
                return Err(RefusalReason::ReparsePoint {
                    file: file.to_owned(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(missing()),
            Err(error) => {
                return Err(RefusalReason::Unreadable {
                    detail: error.to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Everything one installer has to pass.
fn check_entry(
    root: &Path,
    work_directory: &Path,
    manifest: &Manifest,
    app_id: &AppId,
    direct: &DirectSource,
) -> Result<DownloadedArtifact, RefusalReason> {
    let entry = manifest.entry(app_id).ok_or(RefusalReason::NotPacked)?;
    if entry.url != direct.url {
        return Err(RefusalReason::UrlChanged {
            packed: entry.url.clone(),
            current: direct.url.clone(),
        });
    }
    if !is_bare_file_name(&entry.file) {
        return Err(RefusalReason::UnsafeFileName {
            file: entry.file.clone(),
        });
    }
    let source = artifact_path(root, app_id, &entry.file);
    check_not_linked(&source, &entry.file)?;
    if !source.is_file() {
        return Err(RefusalReason::FileMissing {
            file: entry.file.clone(),
        });
    }
    // One folder per call, so that two runs of the same second, or of the same program, never
    // write over the copy the other is about to run.
    let serial = COPY_SERIAL.fetch_add(1, Ordering::Relaxed);
    let directory = work_directory
        .join(app_id.as_str())
        .join(format!("archive-{}-{serial}", std::process::id()));
    let path = directory.join(&entry.file);
    let staged = stage_copy(&source, &directory, &path);
    let (actual, bytes, head) = staged.map_err(|error| RefusalReason::Unreadable {
        detail: error.to_string(),
    })?;
    let verdict = judge_copy(entry, direct, actual, bytes, &head, &path);
    if verdict.is_err() {
        let _ = fs::remove_file(&path);
    }
    verdict
}

/// Copies `source` to `target` in `directory`, hashing the bytes that are written, and reads
/// the first bytes of the copy back so that the sniff is of the copy and not of the source.
fn stage_copy(
    source: &Path,
    directory: &Path,
    target: &Path,
) -> std::io::Result<(Sha256Digest, u64, Vec<u8>)> {
    fs::create_dir_all(directory)?;
    let (digest, total) = copy_and_hash(source, target)?;
    let mut head = Vec::with_capacity(SNIFF_LENGTH);
    File::open(target)?
        .take(SNIFF_LENGTH as u64)
        .read_to_end(&mut head)?;
    Ok((digest, total, head))
}

/// The checks of one copied installer, against the manifest and the catalog.
fn judge_copy(
    entry: &ManifestEntry,
    direct: &DirectSource,
    actual: Sha256Digest,
    bytes: u64,
    head: &[u8],
    path: &Path,
) -> Result<DownloadedArtifact, RefusalReason> {
    if actual != entry.sha256 {
        return Err(RefusalReason::Changed {
            expected: entry.sha256,
            actual,
        });
    }
    if let Some(pinned) = direct.sha256
        && pinned != actual
    {
        return Err(RefusalReason::PinMismatch {
            expected: pinned,
            actual,
        });
    }
    let kind = sniff(head);
    if !kind.is_installer() {
        return Err(RefusalReason::NotAnInstaller { found: kind });
    }
    Ok(DownloadedArtifact {
        path: path.to_path_buf(),
        sha256: actual,
        bytes,
        // Only what the catalog pinned at packing time and still pins, which the check above
        // has just compared with the file. A hash the catalog never vouched for proves the
        // file is unchanged since it was packed, and no more.
        digest_verified: entry.catalog_pinned && direct.sha256 == Some(actual),
        final_url: entry.url.clone(),
        kind,
        from_archive: true,
    })
}

/// Whether `name` is one plain file name: no separator, no drive, no `.` or `..`.
fn is_bare_file_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let single = matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    );
    single && !name.contains(['/', '\\', ':']) && !name.chars().any(char::is_control)
}

/// Copies `source` to `target` and returns the hash and the length of the bytes written:
/// what is hashed is what is written, in one pass.
fn copy_and_hash(source: &Path, target: &Path) -> std::io::Result<(Sha256Digest, u64)> {
    let mut input = File::open(source)?;
    let mut output = File::create(target)?;
    let mut hasher = StreamHasher::new();
    let mut total = 0_u64;
    let mut buffer = vec![0_u8; READ_BUFFER];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
        hasher.update(&buffer[..count]);
        total += count as u64;
    }
    output.sync_all()?;
    Ok((hasher.finish(), total))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_bare_file_name, topmost_missing};

    #[test]
    fn only_a_bare_name_is_a_safe_file_name() {
        assert!(is_bare_file_name("setup.exe"));
        assert!(is_bare_file_name("Git-2.43.0-64-bit.exe"));
        for unsafe_name in [
            "",
            ".",
            "..",
            "../setup.exe",
            "..\\setup.exe",
            "a/b.exe",
            "a\\b.exe",
            "C:setup.exe",
            "/setup.exe",
            "setup\n.exe",
        ] {
            assert!(!is_bare_file_name(unsafe_name), "{unsafe_name:?}");
        }
    }

    #[test]
    fn the_topmost_missing_folder_is_the_first_one_a_pack_would_create() {
        let root = tempfile::tempdir().unwrap();
        let deep = root.path().join("one").join("two").join("three");
        assert_eq!(
            topmost_missing(&deep).as_deref(),
            Some(root.path().join("one").as_path())
        );
        assert_eq!(topmost_missing(root.path()), None);
        assert_eq!(topmost_missing(Path::new("")), None);
    }
}
