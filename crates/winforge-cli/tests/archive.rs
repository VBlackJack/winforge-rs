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

//! `pack` and `install --from`, run as a person would run them, on a fake computer.
//!
//! The computer has no registry, no network and no package manager: the only driver is one
//! that records the installer it was handed, and the tool probe records every question it is
//! asked. Archives are written by hand, from the shipped catalog's own URLs, so no test here
//! fetches anything. Writing an archive from a server is the engine's test.

use std::ffi::OsString;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use winforge_cli::bootstrap::WingetBootstrap;
use winforge_cli::data::Locations;
use winforge_cli::exit::Exit;
use winforge_cli::interrupt::StopSource;
use winforge_cli::session::Services;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::detection::{
    DetectionObstacle, DetectionOutcome, DetectionRule, InstalledPackage, Inventory,
};
use winforge_core::ids::AppId;
use winforge_core::install::ExitClass;
use winforge_core::plan::WhatRan;
use winforge_core::setting::{KeyPath, RegistryValue, SettingHive, ValueName};
use winforge_core::setting_record::PreviousValue;
use winforge_core::source::{Sha256Digest, SourceKind, SourceSpec, UrlResolver};
use winforge_core::version::Version;
use winforge_engine::archive::{ARTIFACTS_DIRECTORY, PROFILE_FILE_NAME, write_manifest};
use winforge_engine::drivers::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use winforge_engine::error::Result as EngineResult;
use winforge_engine::verify::StreamHasher;
use winforge_engine::{
    BootstrapArtifact, BootstrapFailure, BootstrapFiles, CheckCause, DeployFailure,
    DownloadOptions, DriverSet, Manifest, ManifestEntry, NoUpdateSource, RegistryAccess,
    RunsToTheEnd, StopSignal, ToolProbe,
};

/// The application every archive test installs: a vendor installer that runs unattended and that the
/// catalog pins no digest for (the tests of the unpinned wording need one; `git` was pinned on 2026-12-08).
const APP: &str = "parsec";

/// Held for the length of a run, see [`Computer::run`].
static ONE_RUN_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A computer with nothing installed until the recording driver has run.
struct FakeInventory {
    /// Whether the application is there before anything ran.
    present: bool,
    /// Set by the driver once it installed.
    installed: Arc<AtomicBool>,
}

#[derive(Debug, thiserror::Error)]
#[error("the fake inventory never fails")]
struct Never;

impl Inventory for FakeInventory {
    type Error = Never;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Never> {
        Ok(match rule {
            DetectionRule::Registry { .. } | DetectionRule::File { .. } => {
                if self.present || self.installed.load(Ordering::SeqCst) {
                    DetectionOutcome::Present {
                        version: Some(Version::parse("1.0")),
                    }
                } else {
                    DetectionOutcome::Absent
                }
            }
            _ => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::Unknown,
            },
        })
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Never> {
        Ok(Vec::new())
    }
}

/// One installation the driver ran: the application and the file it was handed.
type Install = (String, Option<PathBuf>);

/// The driver of vendor installers: it records the file it was handed and says it worked.
#[derive(Clone, Default)]
struct RecordingDirect {
    installs: Arc<Mutex<Vec<Install>>>,
    installed: Arc<AtomicBool>,
    /// A file to overwrite when the driver is called, which is after the archive was checked.
    tamper: Arc<Mutex<Option<PathBuf>>>,
    /// The bytes of the file the driver was handed, read when it was called.
    seen: Arc<Mutex<Vec<Vec<u8>>>>,
    /// How the driver says its program ended, and `Reported` when nothing was set.
    class: Arc<Mutex<Option<(i32, ExitClass)>>>,
}

impl InstallDriver for RecordingDirect {
    fn handles(&self, source: SourceKind) -> bool {
        source == SourceKind::Direct
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        if let Some(target) = self.tamper.lock().unwrap().as_ref() {
            fs::write(target, b"MZ replaced after the check").unwrap();
        }
        if let Some(file) = request.artifact {
            self.seen.lock().unwrap().push(fs::read(file).unwrap());
        }
        self.installs.lock().unwrap().push((
            request.operation.app_id.to_string(),
            request.artifact.map(Path::to_path_buf),
        ));
        // A failed installer leaves nothing behind, and detection is what decides.
        self.installed.store(
            !matches!(
                self.class.lock().unwrap().map(|(_, class)| class),
                Some(ExitClass::Failed)
            ),
            Ordering::SeqCst,
        );
        let (code, class) = self
            .class
            .lock()
            .unwrap()
            .unwrap_or((0, ExitClass::Reported));
        Ok(DriverReport::from_exit(
            WhatRan::DownloadedInstaller,
            code,
            class,
        ))
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        panic!("an uninstall reached the driver: {}", request.identifier);
    }
}

/// A probe that records every kind it is asked about and finds every tool.
#[derive(Clone, Default)]
struct RecordingTools {
    asked: Arc<Mutex<Vec<SourceKind>>>,
}

impl ToolProbe for RecordingTools {
    fn is_present(&self, kind: SourceKind) -> bool {
        self.asked.lock().unwrap().push(kind);
        true
    }
}

/// A registry that holds nothing and refuses every write: no archive command reaches a
/// registry, and none of these tests may touch a real one.
struct EmptyRegistry {
    /// How many writes were attempted, which is none for a command that applies nothing.
    attempts: Arc<AtomicUsize>,
}

impl RegistryAccess for EmptyRegistry {
    fn read(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        _name: &ValueName,
    ) -> Result<PreviousValue, String> {
        Ok(PreviousValue::Absent)
    }

    fn write(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        _name: &ValueName,
        _value: &RegistryValue,
    ) -> Result<(), String> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        Err("this test has no registry".to_owned())
    }
}

/// A bootstrap that must never be reached: nothing here installs winget.
struct NoBootstrap;

impl WingetBootstrap for NoBootstrap {
    fn account(&self) -> Option<String> {
        None
    }

    fn download(
        &self,
        _directory: &Path,
        _on_progress: &mut dyn FnMut(BootstrapArtifact, u64, Option<u64>),
    ) -> Result<BootstrapFiles, BootstrapFailure> {
        panic!("winget was downloaded");
    }

    fn deploy(&self, _files: &BootstrapFiles, _log_directory: &Path) -> Result<(), DeployFailure> {
        panic!("winget was deployed");
    }

    fn verify(&self, _identifier: &str, _log_directory: &Path) -> Result<(), CheckCause> {
        panic!("winget was asked");
    }
}

struct NeverStop;

impl StopSource for NeverStop {
    fn arm(&self, _notice: String) -> Box<dyn StopSignal> {
        Box::new(RunsToTheEnd)
    }
}

struct Outcome {
    exit: Exit,
    out: String,
    err: String,
}

/// One fake computer, with a folder for everything a run writes.
struct Computer {
    root: TempDir,
    present: bool,
    driver: RecordingDirect,
    tools: RecordingTools,
    registry_writes: Arc<AtomicUsize>,
}

impl Computer {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            present: false,
            driver: RecordingDirect::default(),
            tools: RecordingTools::default(),
            registry_writes: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn locations(&self) -> Locations {
        Locations::under(&self.root.path().join("state"))
    }

    /// A folder for an archive, inside the computer's own.
    fn folder(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn run(&self, arguments: &[&str]) -> Outcome {
        // Plan identifiers carry milliseconds and the work folder is shared by every test of
        // this binary. Two runs that start in one millisecond would meet at the same folder,
        // and the later one is refused: that is a collision, not behaviour to test. Runs are
        // taken one at a time here so that the tests never collide.
        let _alone = ONE_RUN_AT_A_TIME
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut args: Vec<OsString> = vec!["winforge".into(), "--language".into(), "en".into()];
        args.extend(arguments.iter().map(OsString::from));
        let mut drivers = DriverSet::new();
        drivers.push(Box::new(self.driver.clone()));
        let services = Services {
            inventory: FakeInventory {
                present: self.present,
                installed: Arc::clone(&self.driver.installed),
            },
            drivers,
            updates: Box::new(NoUpdateSource),
            tools: Box::new(self.tools.clone()),
            bootstrap: Box::new(NoBootstrap),
            registry: Box::new(EmptyRegistry {
                attempts: Arc::clone(&self.registry_writes),
            }),
            elevated: true,
            executable_dir: None,
            locations: self.locations(),
            stop: Box::new(NeverStop),
            interactive: false,
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let exit = winforge_cli::run(&args, services, &mut out, &mut err, &mut input);
        Outcome {
            exit,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn installs(&self) -> Vec<Install> {
        self.driver.installs.lock().unwrap().clone()
    }

    fn asked_tools(&self) -> Vec<SourceKind> {
        self.tools.asked.lock().unwrap().clone()
    }

    /// Everything a run left under its state folder, as one text.
    fn receipts_text(&self) -> String {
        fn collect(folder: &Path, text: &mut String) {
            let Ok(entries) = fs::read_dir(folder) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect(&path, text);
                } else if let Ok(content) = fs::read_to_string(&path) {
                    text.push_str(&content);
                }
            }
        }
        let mut text = String::new();
        collect(&self.locations().receipts, &mut text);
        text
    }
}

/// The URL the shipped catalog declares for `id`.
fn declared_url(id: &str) -> String {
    let catalog = shipped_catalog().unwrap();
    let application = catalog.application(&AppId::new(id).unwrap()).unwrap();
    application
        .sources
        .iter()
        .find_map(|source| match source {
            SourceSpec::Direct(direct) => Some(direct.url.clone()),
            _ => None,
        })
        .unwrap()
}

/// The digest the shipped catalog pins for the direct source of `id`, when it pins one.
fn declared_digest(id: &str) -> Option<Sha256Digest> {
    let catalog = shipped_catalog().unwrap();
    let application = catalog.application(&AppId::new(id).unwrap()).unwrap();
    application.sources.iter().find_map(|source| match source {
        SourceSpec::Direct(direct) => direct.sha256,
        _ => None,
    })
}

fn installer_bytes() -> Vec<u8> {
    let mut bytes = b"MZ\x90\x00".to_vec();
    bytes.extend((0..4_000).map(|index| u8::try_from(index % 251).unwrap_or(0)));
    bytes
}

fn digest_of(bytes: &[u8]) -> Sha256Digest {
    let mut hasher = StreamHasher::new();
    hasher.update(bytes);
    hasher.finish()
}

/// The entry of an archive of `APP` that is as `pack` would have written it.
fn entry_for(bytes: &[u8]) -> ManifestEntry {
    ManifestEntry {
        app_id: AppId::new(APP).unwrap(),
        url: declared_url(APP),
        file: format!("{APP}.exe"),
        bytes: bytes.len() as u64,
        sha256: digest_of(bytes),
        catalog_pinned: false,
    }
}

/// Writes an archive of `APP` by hand: the profile, the file and the manifest.
fn write_archive(folder: &Path, entry: &ManifestEntry, content: &[u8]) {
    fs::create_dir_all(folder.join(ARTIFACTS_DIRECTORY).join(APP)).unwrap();
    fs::write(
        folder.join(PROFILE_FILE_NAME),
        format!("name = \"archive\"\n\n[[applications]]\napp_id = \"{APP}\"\n"),
    )
    .unwrap();
    fs::write(
        folder
            .join(ARTIFACTS_DIRECTORY)
            .join(APP)
            .join(format!("{APP}.exe")),
        content,
    )
    .unwrap();
    write_manifest(folder, &Manifest::new(vec![entry.clone()])).unwrap();
}

fn as_text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// An application of the shipped catalog that no archive can serve, and the argument that
/// names it: it has no vendor URL this program can follow.
fn winget_only_application() -> String {
    let catalog = shipped_catalog().unwrap();
    catalog
        .applications()
        .find(|application| {
            !application
                .sources
                .iter()
                .any(|source| matches!(source, SourceSpec::Direct(_)))
        })
        .map(|application| application.id.to_string())
        .unwrap()
}

/// An application with a vendor URL this program follows, whose installer cannot run without
/// a window.
fn obstacle_application() -> String {
    let catalog = shipped_catalog().unwrap();
    catalog
        .applications()
        .find(|application| {
            application.sources.iter().any(|source| {
                matches!(
                    source,
                    SourceSpec::Direct(direct) if direct.resolver == UrlResolver::Static
                )
            }) && !application.install.can_run_unattended()
        })
        .map(|application| application.id.to_string())
        .unwrap()
}

#[test]
fn install_from_rehash_mismatch_refuses_before_any_install() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);
    // The file changed after it was packed, and is still an installer by its first bytes.
    let mut changed = bytes.clone();
    changed.push(0);
    fs::write(
        folder
            .join(ARTIFACTS_DIRECTORY)
            .join(APP)
            .join(format!("{APP}.exe")),
        changed,
    )
    .unwrap();

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(outcome.err.contains(APP), "{}", outcome.err);
    assert!(
        outcome.err.contains("not the one that was packed"),
        "{}",
        outcome.err
    );
    assert!(computer.installs().is_empty());
    assert!(computer.receipts_text().is_empty());
}

#[test]
fn install_from_missing_artifact_refuses_naming_app() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);
    fs::remove_file(
        folder
            .join(ARTIFACTS_DIRECTORY)
            .join(APP)
            .join(format!("{APP}.exe")),
    )
    .unwrap();

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.err.contains(APP), "{}", outcome.err);
    assert!(
        outcome.err.contains("is not in the archive"),
        "{}",
        outcome.err
    );
    assert!(computer.installs().is_empty());
}

#[test]
fn install_from_rejects_file_name_escaping_archive() {
    for escaping in [
        "..\\outside.exe",
        "../outside.exe",
        "..\\..\\outside.exe",
        "sub/inside.exe",
        "C:\\Windows\\outside.exe",
    ] {
        let computer = Computer::new();
        let folder = computer.folder("archive");
        let bytes = installer_bytes();
        let mut entry = entry_for(&bytes);
        write_archive(&folder, &entry, &bytes);
        // A valid installer is placed where the name would lead, so that a check that only
        // looked at the file would pass it.
        fs::write(folder.join(ARTIFACTS_DIRECTORY).join("outside.exe"), &bytes).unwrap();
        fs::write(
            folder
                .join(ARTIFACTS_DIRECTORY)
                .join(APP)
                .join("outside.exe"),
            &bytes,
        )
        .unwrap();
        entry.file = escaping.to_owned();
        write_manifest(&folder, &Manifest::new(vec![entry])).unwrap();

        let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

        assert_eq!(outcome.exit, Exit::Failure, "{escaping}");
        assert!(
            outcome.err.contains("not a plain file name"),
            "{escaping}: {}",
            outcome.err
        );
        assert!(computer.installs().is_empty(), "{escaping}");
    }
}

#[test]
fn install_from_refuses_when_catalog_url_differs_from_manifest() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    let mut entry = entry_for(&bytes);
    entry.url = "https://moved.example/git.exe".to_owned();
    write_archive(&folder, &entry, &bytes);

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(outcome.exit, Exit::Failure);
    assert!(
        outcome.err.contains("https://moved.example/git.exe"),
        "{}",
        outcome.err
    );
    assert!(outcome.err.contains(&declared_url(APP)), "{}", outcome.err);
    assert!(computer.installs().is_empty());
}

#[test]
fn install_from_plans_direct_only_and_never_probes_winget() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let installs = computer.installs();
    assert_eq!(installs.len(), 1, "{installs:?}");
    assert_eq!(installs[0].0, APP);
    // The installer that ran is the verified copy made during the check, never the archive's
    // own file: it sits outside the archive.
    let artifact = installs[0].1.as_ref().unwrap();
    assert!(!artifact.starts_with(&folder), "{}", artifact.display());
    // The copy is read when the driver is called: a clean run discards it afterwards.
    assert_eq!(
        computer.driver.seen.lock().unwrap().as_slice(),
        std::slice::from_ref(&bytes)
    );
    assert!(!artifact.exists(), "a clean run discards its verified copy");
    assert_eq!(computer.asked_tools(), Vec::<SourceKind>::new());
    assert!(outcome.out.contains("was checked"), "{}", outcome.out);
}

#[test]
fn install_from_runs_the_verified_copy_not_the_archive_file() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);
    let archive_file = folder
        .join(ARTIFACTS_DIRECTORY)
        .join(APP)
        .join(format!("{APP}.exe"));
    *computer.driver.tamper.lock().unwrap() = Some(archive_file.clone());

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    // The archive file was rewritten after the check, and the run did not notice.
    assert_ne!(fs::read(&archive_file).unwrap(), bytes);
    let seen = computer.driver.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(digest_of(&seen[0]), digest_of(&bytes));
    let installs = computer.installs();
    let artifact = installs[0].1.as_ref().unwrap();
    assert_ne!(artifact, &archive_file);
}

#[test]
fn install_from_skips_what_is_already_there() {
    let mut computer = Computer::new();
    computer.present = true;
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(computer.installs().is_empty());
    assert!(outcome.out.contains("already installed"), "{}", outcome.out);
}

#[test]
fn install_from_unpinned_hash_is_not_worded_as_catalog_match() {
    // Once as pack writes an unpinned file, and once with a manifest that claims a pin the
    // catalog does not have: neither may be called a match with the catalog.
    // The wording is only about an entry without a pin, so the entry must really have none.
    assert!(
        declared_digest(APP).is_none(),
        "the catalog now pins a digest for {APP}: pick an application that does not"
    );
    for claims_pin in [false, true] {
        let computer = Computer::new();
        let folder = computer.folder("archive");
        let bytes = installer_bytes();
        let mut entry = entry_for(&bytes);
        entry.catalog_pinned = claims_pin;
        write_archive(&folder, &entry, &bytes);

        let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

        assert_eq!(
            outcome.exit,
            Exit::Success,
            "{}{}",
            outcome.out,
            outcome.err
        );
        assert!(
            outcome.out.contains("unchanged since it was packed"),
            "{}",
            outcome.out
        );
        let recorded = computer.receipts_text();
        assert!(!recorded.contains("matches the catalog"), "{recorded}");
        assert!(
            !outcome.out.contains("matches the catalog"),
            "{}",
            outcome.out
        );
        assert!(!outcome.out.contains("published digest"), "{}", outcome.out);
        assert!(
            recorded.contains("\"digest_verified\": false"),
            "{recorded}"
        );
        assert!(
            recorded.contains(&digest_of(&bytes).to_string()),
            "{recorded}"
        );
    }
}

#[test]
fn install_from_pinned_hash_is_worded_as_catalog_match() {
    // An overlay entry for `APP` that is the shipped one plus a digest equal to the digest of
    // the installer bytes: the manifest then says `catalog_pinned` and the catalog agrees.
    let computer = Computer::new();
    let bytes = installer_bytes();
    let overlay = computer.folder("overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    let shipped = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../catalog/apps")
            .join(format!("{APP}.toml")),
    )
    .unwrap();
    let url_line = format!(
        "url = \"{}\"
",
        declared_url(APP)
    );
    assert!(shipped.contains(&url_line), "{shipped}");
    let pinned = shipped.replacen(
        &url_line,
        &format!(
            "{url_line}sha256 = \"{}\"
",
            digest_of(&bytes)
        ),
        1,
    );
    fs::write(overlay.join("apps").join(format!("{APP}.toml")), pinned).unwrap();

    let folder = computer.folder("archive");
    let mut entry = entry_for(&bytes);
    entry.catalog_pinned = true;
    write_archive(&folder, &entry, &bytes);

    let outcome = computer.run(&[
        "--catalog",
        &as_text(&overlay),
        "install",
        "--from",
        &as_text(&folder),
        "--yes",
    ]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let recorded = computer.receipts_text();
    assert!(recorded.contains("matches the catalog"), "{recorded}");
    assert!(!recorded.contains("unverified"), "{recorded}");
    assert!(recorded.contains("\"digest_verified\": true"), "{recorded}");
}

#[test]
fn pack_refuses_whole_when_an_app_is_winget_only_and_writes_nothing() {
    let computer = Computer::new();
    let winget_only = winget_only_application();

    // Beside an application the archive could hold: one that cannot is enough.
    let absent = computer.folder("absent");
    let outcome = computer.run(&["pack", &as_text(&absent), APP, &winget_only]);
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(outcome.err.contains(&winget_only), "{}", outcome.err);
    assert!(outcome.err.contains("no vendor URL"), "{}", outcome.err);
    assert!(outcome.err.contains("Nothing was done"), "{}", outcome.err);
    assert!(!absent.exists(), "the folder was created");

    // A folder that was there, empty, is still empty.
    let empty = computer.folder("empty");
    fs::create_dir(&empty).unwrap();
    let outcome = computer.run(&["pack", &as_text(&empty), &winget_only, APP]);
    assert_eq!(outcome.exit, Exit::Failure);
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    assert_eq!(computer.asked_tools(), Vec::<SourceKind>::new());
}

#[test]
fn pack_refuses_unattended_obstacle_entries_with_their_reason() {
    let computer = Computer::new();
    let blocked = obstacle_application();
    let destination = computer.folder("archive");

    let outcome = computer.run(&["pack", &as_text(&destination), &blocked]);

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(outcome.err.contains(&blocked), "{}", outcome.err);
    assert!(
        outcome.err.contains("cannot run without a window"),
        "{}",
        outcome.err
    );
    assert!(!destination.exists());
}

// ---------------------------------------------------------------------------------------
// The run lock, and what happens to the verified copy of the archive
// ---------------------------------------------------------------------------------------

/// An installer no other test has, so that its copies in the shared work folder can be told apart.
fn unique_installer(tag: &str) -> Vec<u8> {
    let mut bytes = installer_bytes();
    bytes.extend(tag.as_bytes());
    bytes
}

/// How many files in the work folder hold exactly `bytes`.
fn staged_copies(bytes: &[u8]) -> usize {
    fn walk(folder: &Path, bytes: &[u8], found: &mut usize) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, bytes, found);
            } else if fs::read(&path).is_ok_and(|content| content == bytes) {
                *found += 1;
            }
        }
    }
    let mut found = 0;
    walk(&DownloadOptions::default().work_root, bytes, &mut found);
    found
}

fn archive_of(computer: &Computer, tag: &str) -> (PathBuf, Vec<u8>) {
    let folder = computer.folder("archive");
    let bytes = unique_installer(tag);
    write_archive(&folder, &entry_for(&bytes), &bytes);
    (folder, bytes)
}

#[test]
fn install_from_is_refused_while_another_run_holds_the_lock_and_discards_its_copy() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "busy");
    let lock = winforge_engine::acquire_run_lock(&computer.locations().receipts).unwrap();

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.err.contains("Another WinForge run is in progress"),
        "{}",
        outcome.err
    );
    assert!(computer.installs().is_empty());
    assert_eq!(
        staged_copies(&bytes),
        0,
        "a run that never started keeps no copy"
    );
    drop(lock);
}

#[test]
fn install_from_declined_discards_its_copy_and_installs_nothing() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "declined");

    // No input: the question is not answered, so the run is declined.
    let outcome = computer.run(&["install", "--from", &as_text(&folder)]);

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(computer.installs().is_empty());
    assert_eq!(staged_copies(&bytes), 0);
}

#[test]
fn install_from_dry_run_discards_its_copy() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "dry");

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--dry-run"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(computer.installs().is_empty());
    assert_eq!(staged_copies(&bytes), 0);
}

#[test]
fn install_from_keeps_its_copy_when_the_installer_fails() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "failing");
    *computer.driver.class.lock().unwrap() = Some((1, ExitClass::Failed));

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(computer.installs().len(), 1);
    assert_eq!(staged_copies(&bytes), 1, "a failed run keeps its copy");
    // Left for the next test run to find nothing: the copy is removed by hand here.
    for (_, artifact) in computer.installs() {
        if let Some(plan_folder) = artifact.as_ref().and_then(|file| file.ancestors().nth(2)) {
            let _ = fs::remove_dir_all(plan_folder);
        }
    }
}

#[test]
fn install_from_keeps_its_copy_when_a_restart_is_pending() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "restart");
    *computer.driver.class.lock().unwrap() = Some((3010, ExitClass::RebootRequired));

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        computer.installs().len(),
        1,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(staged_copies(&bytes), 1, "a restart pending keeps the copy");
    for (_, artifact) in computer.installs() {
        if let Some(plan_folder) = artifact.as_ref().and_then(|file| file.ancestors().nth(2)) {
            let _ = fs::remove_dir_all(plan_folder);
        }
    }
}

#[test]
fn install_from_discards_its_copy_after_a_clean_run() {
    let computer = Computer::new();
    let (folder, bytes) = archive_of(&computer, "clean");

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(staged_copies(&bytes), 0);
}

/// The profile of an archive that names `APP` and two settings, as `pack` writes it for a
/// selection that ticks settings.
fn write_profile_with_settings(folder: &Path) {
    fs::write(
        folder.join(PROFILE_FILE_NAME),
        format!(
            "format = 2\nname = \"archive\"\n\n[[applications]]\napp_id = \"{APP}\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n\n[[settings]]\nsetting_id = \"compact-explorer-view\"\n"
        ),
    )
    .unwrap();
}

/// An archive of `APP` whose profile also ticks two settings.
fn archive_with_settings(computer: &Computer) -> PathBuf {
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);
    write_profile_with_settings(&folder);
    folder
}

#[test]
fn install_from_an_archive_whose_profile_ticks_settings_says_they_are_not_applied() {
    let computer = Computer::new();
    let folder = archive_with_settings(&computer);

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("also names 2 settings"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains(&format!(
            "winforge settings apply --profile {}",
            folder.join(PROFILE_FILE_NAME).display()
        )),
        "{}",
        outcome.out
    );
    assert_eq!(computer.installs().len(), 1, "the application is installed");
    assert_eq!(computer.registry_writes.load(Ordering::SeqCst), 0);
    assert!(
        !computer.locations().settings_records.exists(),
        "no settings record was written"
    );
}

#[test]
fn install_from_says_nothing_about_settings_for_a_profile_that_ticks_none() {
    let computer = Computer::new();
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);

    let outcome = computer.run(&["install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.out.contains("also names"), "{}", outcome.out);
}

#[test]
fn install_from_in_json_says_the_settings_line_on_the_error_stream_and_keeps_the_document() {
    let computer = Computer::new();
    let folder = archive_with_settings(&computer);

    let outcome = computer.run(&[
        "--json",
        "install",
        "--from",
        &as_text(&folder),
        "--dry-run",
    ]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.err.contains("also names 2 settings"),
        "{}",
        outcome.err
    );
    assert!(!outcome.out.contains("also names"), "{}", outcome.out);
    serde_json::from_str::<serde_json::Value>(&outcome.out).unwrap_or_else(|error| {
        panic!(
            "the output is not one JSON document: {error}: {}",
            outcome.out
        )
    });
    assert_eq!(computer.registry_writes.load(Ordering::SeqCst), 0);
}

#[test]
fn install_from_with_an_explicit_profile_names_that_file_in_the_settings_line() {
    let computer = Computer::new();
    let folder = archive_with_settings(&computer);
    let explicit = computer.folder("other.toml");
    fs::copy(folder.join(PROFILE_FILE_NAME), &explicit).unwrap();

    let outcome = computer.run(&[
        "install",
        "--from",
        &as_text(&folder),
        "--profile",
        &as_text(&explicit),
        "--yes",
    ]);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains(&format!(
            "winforge settings apply --profile {}",
            explicit.display()
        )),
        "{}",
        outcome.out
    );
}

// ---------------------------------------------------------------------------------------
// The --json documents
// ---------------------------------------------------------------------------------------

#[test]
fn install_from_in_json_with_nothing_to_install_prints_the_empty_plan() {
    let mut computer = Computer::new();
    computer.present = true;
    let folder = computer.folder("archive");
    let bytes = installer_bytes();
    write_archive(&folder, &entry_for(&bytes), &bytes);

    let outcome = computer.run(&["--json", "install", "--from", &as_text(&folder), "--yes"]);

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(document["format"], 1, "{}", outcome.out);
    assert_eq!(
        document["plan"]["operations"],
        serde_json::json!([]),
        "{}",
        outcome.out
    );
    assert!(computer.installs().is_empty());
}

#[test]
fn pack_in_json_prints_the_manifest_under_its_key_and_leaves_the_file_as_it_was() {
    let computer = Computer::new();
    // A profile that ticks settings and no application: the one archive that fetches nothing.
    let profile = computer.folder("settings-only.toml");
    fs::write(
        &profile,
        "format = 2\nname = \"settings-only\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n",
    )
    .unwrap();
    let folder = computer.folder("archive");

    let outcome = computer.run(&[
        "--json",
        "pack",
        &as_text(&folder),
        "--profile",
        &as_text(&profile),
    ]);

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(document.as_object().unwrap().len(), 2, "{}", outcome.out);
    assert_eq!(document["format"], 1, "{}", outcome.out);
    let written =
        fs::read_to_string(folder.join(ARTIFACTS_DIRECTORY).join("manifest.json")).unwrap();
    let manifest: Manifest = serde_json::from_str(&written).unwrap();
    assert_eq!(
        written,
        format!("{}\n", serde_json::to_string_pretty(&manifest).unwrap()),
        "the file is the bare manifest"
    );
    assert_eq!(
        document["manifest"],
        serde_json::from_str::<serde_json::Value>(&written).unwrap(),
        "{}",
        outcome.out
    );
}
