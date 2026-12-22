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

//! Whole runs of the command line: arguments in, exit code and text out.
//!
//! Every run gets a fake computer. The inventory answers from a list, the driver set is
//! empty so that nothing can be installed even by mistake, the registry is never opened,
//! and the per-user folders are inside a temporary directory. Nothing here reaches the
//! network.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, Cursor};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use clap::ValueEnum;
use tempfile::TempDir;
use winforge_cli::bootstrap::WingetBootstrap;
use winforge_cli::data::Locations;
use winforge_cli::error::CliError;
use winforge_cli::exit::Exit;
use winforge_cli::install::{FileProbe, ProfileSource, plan_for, resolve_profile_source, select};
use winforge_cli::interrupt::StopSource;
use winforge_cli::locale::{Language, build_loader};
use winforge_cli::profiles::{ProfileListEntry, ProfileOrigin};
use winforge_cli::query::StatusEntry;
use winforge_cli::render::{duration_line, size_text};
use winforge_cli::save::SavedProfile;
use winforge_cli::session::Services;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::detection::UninstallMethod;
use winforge_core::detection::{
    DetectionFailure, DetectionObstacle, DetectionOutcome, DetectionRule, InstallScope,
    InstalledPackage, Inventory, RegistryView,
};
use winforge_core::ids::{AppId, Priority, ProfileName};
use winforge_core::install::{ExitClass, classify_winget_exit_code};
use winforge_core::plan::{
    OfferedUpdate, OperationKind, OperationOutcome, Plan, PlanId, RESUME_FORMAT, ResumeReason,
    ResumeState, SkipReason, UpdateGap, WhatRan,
};
use winforge_core::profile::PROFILE_FORMAT;
use winforge_core::receipt::{
    RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord,
};
use winforge_core::setting::{KeyPath, RegistryValue, SettingHive, ValueName};
use winforge_core::setting_record::PreviousValue;
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_core::version::Version;
use winforge_engine::drivers::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use winforge_engine::error::Result as EngineResult;
use winforge_engine::receipts::{
    mark_resume_taken_up, read_receipt, receipt_path, write_receipt, write_resume,
};
use winforge_engine::{
    BootstrapArtifact, BootstrapCause, BootstrapFailure, BootstrapFiles, CheckCause, DeployCause,
    DeployFailure, DownloadedArtifact, DriverSet, NoUpdateSource, Offer, Offers, RegistryAccess,
    RunsToTheEnd, StopSignal, ToolProbe, UpdateCheckError, UpdateOutcome, UpdateSource,
};
use winforge_i18n::SUPPORTED_LANGUAGES;

/// The command a person would have to run to remove the application of the receipt the
/// tests write by hand.
const MANUAL_COMMAND: &str = r#""C:\Program Files\Example\unins000.exe""#;

/// A computer that reports registry and file detections as absent unless listed, and every
/// other kind as not evaluable, as the real inventory does.
/// What a present application reads as once an update ran.
#[derive(Clone, Copy)]
enum AfterUpdate {
    /// What it read before.
    Unchanged,
    /// This, which is no version at all for `None`.
    Reads(Option<&'static str>),
    /// Not found at all: the application is gone once the update ran.
    Vanishes,
}

struct FakeInventory {
    present: BTreeSet<&'static str>,
    /// The version a present registry application reads as before any update ran, if any.
    before: Option<&'static str>,
    /// What it reads as once the fake winget has run an update.
    after: AfterUpdate,
    /// Set by the fake winget when it runs an update.
    upgraded: Arc<AtomicBool>,
    /// The applications that are absent until the recording winget has installed something.
    appears: BTreeSet<&'static str>,
    /// Set by the recording winget when it installs.
    installed: Arc<AtomicBool>,
    /// The packages the uninstall registry lists.
    registered: Vec<InstalledPackage>,
    /// When set, the registry lists nothing until the flag is raised.
    listed_once: Option<Arc<AtomicBool>>,
    /// When set, the registry lists these instead once the flag is raised.
    listed_after: Option<(Arc<AtomicBool>, Vec<InstalledPackage>)>,
}

impl Default for FakeInventory {
    fn default() -> Self {
        Self {
            present: BTreeSet::new(),
            before: Some("24.8"),
            after: AfterUpdate::Unchanged,
            upgraded: Arc::new(AtomicBool::new(false)),
            appears: BTreeSet::new(),
            installed: Arc::new(AtomicBool::new(false)),
            registered: Vec::new(),
            listed_once: None,
            listed_after: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the fake inventory never fails")]
struct Never;

impl FakeInventory {
    /// The answer for a rule that looks at the given paths: present when any of them contains
    /// one of the needles, with the version the fake is set to read at this moment.
    fn answer(&self, paths: &[&str]) -> DetectionOutcome {
        let upgraded = self.upgraded.load(Ordering::SeqCst);
        let installed = self.installed.load(Ordering::SeqCst);
        let hit = self
            .present
            .iter()
            .chain(self.appears.iter().filter(|_| installed))
            .any(|needle| paths.iter().any(|path| path.contains(needle)));
        if !hit || (matches!(self.after, AfterUpdate::Vanishes) && upgraded) {
            return DetectionOutcome::Absent;
        }
        let version = match self.after {
            AfterUpdate::Reads(after) if upgraded => after,
            _ => self.before,
        };
        DetectionOutcome::Present {
            version: version.map(Version::parse),
        }
    }
}

impl Inventory for FakeInventory {
    type Error = Never;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Never> {
        Ok(match rule {
            DetectionRule::Registry { path, .. } => self.answer(&[path.path.as_str()]),
            DetectionRule::File { candidates } => {
                let paths: Vec<&str> = candidates
                    .iter()
                    .map(|candidate| candidate.path.as_str())
                    .collect();
                self.answer(&paths)
            }
            // The remaining kinds are listed one by one rather than delegated to
            // `DetectionRule::obstacle`, so that a new rule kind fails to compile here until
            // someone decides what this double answers for it.
            DetectionRule::Command { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::Command,
            },
            DetectionRule::StoreApp { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::StoreApp,
            },
            DetectionRule::WindowsFeature { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::WindowsFeature,
            },
            DetectionRule::Unknown => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::Unknown,
            },
        })
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Never> {
        if let Some((raised, packages)) = &self.listed_after
            && raised.load(Ordering::SeqCst)
        {
            return Ok(packages.clone());
        }
        let hidden = self
            .listed_once
            .as_ref()
            .is_some_and(|raised| !raised.load(Ordering::SeqCst));
        Ok(if hidden {
            Vec::new()
        } else {
            self.registered.clone()
        })
    }
}

struct Outcome {
    exit: Exit,
    out: String,
    err: String,
}

/// An update source that answers what it was given, whatever is asked.
#[derive(Clone)]
struct FakeUpdates(Result<Offers, UpdateCheckError>);

impl UpdateSource for FakeUpdates {
    fn offers(&self, _wanted: &BTreeSet<String>) -> Result<Offers, UpdateCheckError> {
        self.0.clone()
    }
}

/// A winget that runs nothing: an update marks the fake computer as upgraded and answers
/// success, and anything else is a test failure, because no test here may install or remove.
#[derive(Clone)]
struct FakeWinget {
    upgraded: Arc<AtomicBool>,
    upgrades: Arc<Mutex<Vec<String>>>,
    class: ExitClass,
}

impl InstallDriver for FakeWinget {
    fn handles(&self, source: SourceKind) -> bool {
        source == SourceKind::Winget
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        panic!(
            "an install reached the driver: {}",
            request.operation.app_id
        );
    }

    fn upgrade(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        self.upgrades
            .lock()
            .unwrap()
            .push(request.operation.app_id.to_string());
        self.upgraded.store(true, Ordering::SeqCst);
        Ok(DriverReport::from_exit(WhatRan::Winget, 0, self.class))
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        panic!("an uninstall reached the driver: {}", request.identifier);
    }
}

/// A computer where the tool of every source is there, except those listed as absent.
#[derive(Clone, Default)]
struct FakeTools {
    absent: Vec<SourceKind>,
    asked: Arc<Mutex<Vec<SourceKind>>>,
}

impl ToolProbe for FakeTools {
    fn is_present(&self, kind: SourceKind) -> bool {
        self.asked.lock().unwrap().push(kind);
        !self.absent.contains(&kind)
    }
}

/// A winget that records installs and succeeds, for the runs that must reach the driver.
#[derive(Clone, Default)]
struct RecordingWinget {
    installs: Arc<Mutex<Vec<String>>>,
    /// Set once an install ran, for an inventory that finds what was installed.
    installed: Arc<AtomicBool>,
}

impl InstallDriver for RecordingWinget {
    fn handles(&self, source: SourceKind) -> bool {
        matches!(source, SourceKind::Winget | SourceKind::Store)
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        self.installs
            .lock()
            .unwrap()
            .push(request.operation.app_id.to_string());
        self.installed.store(true, Ordering::SeqCst);
        Ok(DriverReport::from_exit(
            WhatRan::Winget,
            0,
            ExitClass::Reported,
        ))
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        panic!("an uninstall reached the driver: {}", request.identifier);
    }
}

/// A winget that removes whatever it is asked to and succeeds, recording the identifiers, for
/// the runs where a removal has to come back as removed.
#[derive(Clone, Default)]
struct RemovingWinget {
    removals: Arc<Mutex<Vec<String>>>,
    /// Whether the removal ends as a failure instead of a success.
    failing: bool,
    /// The exit code the removal ends with, classified as winget's, instead of either.
    exit_code: Option<i32>,
}

impl InstallDriver for RemovingWinget {
    fn handles(&self, source: SourceKind) -> bool {
        source == SourceKind::Winget
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        panic!(
            "an install reached the driver: {}",
            request.operation.app_id
        );
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        self.removals
            .lock()
            .unwrap()
            .push(request.identifier.to_owned());
        let (code, class) = match self.exit_code {
            Some(code) => (code, classify_winget_exit_code(code)),
            None if self.failing => (1, ExitClass::Failed),
            None => (0, ExitClass::Reported),
        };
        Ok(DriverReport::from_exit(WhatRan::Winget, code, class))
    }
}

/// Where a fake bootstrap fails.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BootstrapFailsAt {
    Download,
    Deploy,
    Check,
}

/// A bootstrap that downloads nothing and deploys nothing: it records what it was asked and
/// fails where it was told to.
#[derive(Clone)]
struct FakeBootstrap {
    /// "download", "deploy" and "verify:<identifier>", in the order they happened.
    calls: Arc<Mutex<Vec<String>>>,
    /// The working folder the run asked for, which the fake creates the way the real one does.
    directory: Arc<Mutex<Option<PathBuf>>>,
    /// The folder working folders are made in: inside the test's own temporary directory.
    work_root: PathBuf,
    fails_at: Option<BootstrapFailsAt>,
    /// The account the system names, or `None` when it names none.
    account: Option<String>,
}

impl FakeBootstrap {
    fn new(work_root: PathBuf) -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            directory: Arc::new(Mutex::new(None)),
            work_root,
            fails_at: None,
            account: Some(r"LAB\operator".to_owned()),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn directory(&self) -> Option<PathBuf> {
        self.directory.lock().unwrap().clone()
    }
}

fn saved_artifact(artifact: BootstrapArtifact, directory: &Path) -> DownloadedArtifact {
    DownloadedArtifact {
        path: directory.join(artifact.file_name()),
        sha256: Sha256Digest::from_bytes([0; 32]),
        bytes: 1,
        digest_verified: false,
        final_url: artifact.url().to_owned(),
        kind: artifact.content_kind(),
        from_archive: false,
    }
}

impl WingetBootstrap for FakeBootstrap {
    fn work_root(&self) -> PathBuf {
        self.work_root.clone()
    }

    fn account(&self) -> Option<String> {
        self.account.clone()
    }

    fn download(
        &self,
        directory: &Path,
        _on_progress: &mut dyn FnMut(BootstrapArtifact, u64, Option<u64>),
    ) -> Result<BootstrapFiles, BootstrapFailure> {
        self.calls.lock().unwrap().push("download".to_owned());
        *self.directory.lock().unwrap() = Some(directory.to_path_buf());
        fs::create_dir_all(directory).unwrap();
        if self.fails_at == Some(BootstrapFailsAt::Download) {
            return Err(BootstrapFailure {
                artifact: BootstrapArtifact::Index,
                cause: BootstrapCause::HttpStatus { status: 404 },
            });
        }
        Ok(BootstrapFiles {
            framework: saved_artifact(BootstrapArtifact::Framework, directory),
            index: saved_artifact(BootstrapArtifact::Index, directory),
            app_installer: saved_artifact(BootstrapArtifact::AppInstaller, directory),
        })
    }

    fn deploy(&self, _files: &BootstrapFiles, _log_directory: &Path) -> Result<(), DeployFailure> {
        self.calls.lock().unwrap().push("deploy".to_owned());
        if self.fails_at == Some(BootstrapFailsAt::Deploy) {
            return Err(DeployFailure {
                step: BootstrapArtifact::AppInstaller,
                cause: DeployCause::Hresult {
                    hresult: -2_147_009_255,
                },
            });
        }
        Ok(())
    }

    fn verify(&self, identifier: &str, _log_directory: &Path) -> Result<(), CheckCause> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("verify:{identifier}"));
        if self.fails_at == Some(BootstrapFailsAt::Check) {
            return Err(CheckCause::ExitCode { code: 7 });
        }
        Ok(())
    }
}

/// A stop source whose signal asks for a stop once it has been read `after` times, and which
/// counts how often it was armed and how often it was read. The process-wide flag cannot do
/// this: it is private, and arming it resets it.
#[derive(Clone)]
struct FakeStop {
    after: Option<usize>,
    armed: Arc<AtomicUsize>,
    reads: Arc<AtomicUsize>,
    /// The sentence each arming was given, which is what a first Ctrl+C prints.
    notices: Arc<Mutex<Vec<String>>>,
}

impl FakeStop {
    fn never() -> Self {
        Self {
            after: None,
            armed: Arc::new(AtomicUsize::new(0)),
            reads: Arc::new(AtomicUsize::new(0)),
            notices: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn after_reads(reads: usize) -> Self {
        Self {
            after: Some(reads),
            ..Self::never()
        }
    }
}

struct FakeSignal {
    after: Option<usize>,
    reads: Arc<AtomicUsize>,
}

impl StopSignal for FakeSignal {
    fn stop_requested(&self) -> bool {
        let before = self.reads.fetch_add(1, Ordering::SeqCst);
        self.after.is_some_and(|after| before >= after)
    }
}

impl StopSource for FakeStop {
    fn arm(&self, notice: String) -> Box<dyn StopSignal> {
        self.armed.fetch_add(1, Ordering::SeqCst);
        self.notices.lock().unwrap().push(notice);
        match self.after {
            Some(_) => Box::new(FakeSignal {
                after: self.after,
                reads: Arc::clone(&self.reads),
            }),
            None => Box::new(RunsToTheEnd),
        }
    }
}

/// What the fake registry holds and what was done to it.
#[derive(Default)]
struct RegistryState {
    /// What is in place, by hive, key and value name together, so that a setting declared at
    /// the wrong location reads another cell than the one a test seeded.
    values: HashMap<String, PreviousValue>,
    /// Value names whose read fails.
    unreadable: BTreeSet<String>,
    /// Value names whose write fails.
    unwritable: BTreeSet<String>,
    /// How many reads were asked.
    reads: usize,
    /// The value names written, in order.
    writes: Vec<String>,
}

/// A registry kept in memory, shared between the harness and the run it feeds, so that a test
/// seeds it before a run and reads back what the run wrote. It is the only registry any test
/// here reaches.
#[derive(Clone, Default)]
struct FakeRegistry {
    state: Arc<Mutex<RegistryState>>,
}

impl FakeRegistry {
    fn seed(&self, name: &str, value: RegistryValue) {
        self.state
            .lock()
            .unwrap()
            .values
            .insert(expected_cell(name), PreviousValue::Present { value });
    }

    fn make_unreadable(&self, name: &str) {
        self.state
            .lock()
            .unwrap()
            .unreadable
            .insert(name.to_owned());
    }

    fn make_unwritable(&self, name: &str) {
        self.state
            .lock()
            .unwrap()
            .unwritable
            .insert(name.to_owned());
    }

    fn value(&self, name: &str) -> PreviousValue {
        self.state
            .lock()
            .unwrap()
            .values
            .get(&expected_cell(name))
            .cloned()
            .unwrap_or(PreviousValue::Absent)
    }

    fn reads(&self) -> usize {
        self.state.lock().unwrap().reads
    }

    fn writes(&self) -> Vec<String> {
        self.state.lock().unwrap().writes.clone()
    }
}

impl RegistryAccess for FakeRegistry {
    fn read(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
    ) -> Result<PreviousValue, String> {
        let mut state = self.state.lock().unwrap();
        state.reads += 1;
        if state.unreadable.contains(name.as_str()) {
            return Err("access denied".to_owned());
        }
        Ok(state
            .values
            .get(&registry_cell(
                &hive.to_string(),
                key.as_str(),
                name.as_str(),
            ))
            .cloned()
            .unwrap_or(PreviousValue::Absent))
    }

    fn write(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
        value: &RegistryValue,
    ) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        if state.unwritable.contains(name.as_str()) {
            return Err("access denied".to_owned());
        }
        state.values.insert(
            registry_cell(&hive.to_string(), key.as_str(), name.as_str()),
            PreviousValue::Present {
                value: value.clone(),
            },
        );
        state.writes.push(name.as_str().to_owned());
        Ok(())
    }
}

struct Harness {
    root: TempDir,
    executable_dir: Option<PathBuf>,
    elevated: bool,
    present: BTreeSet<&'static str>,
    updates: Option<FakeUpdates>,
    /// The tools this computer lacks, and the kinds the pre-flight asked about.
    tools: FakeTools,
    /// A winget that records installs, when the run is allowed to reach the driver.
    installer: Option<RecordingWinget>,
    /// The applications the inventory finds once the recording winget installed something.
    appears_after_install: BTreeSet<&'static str>,
    /// What `install --install-winget` does to the computer, which here is nothing.
    bootstrap: FakeBootstrap,
    /// The fake winget, when the run is allowed to carry out an update.
    winget: Option<FakeWinget>,
    before: Option<&'static str>,
    after: AfterUpdate,
    /// What a removal reads to know it was asked to stop.
    stop: FakeStop,
    /// A winget that succeeds at removing, when the run has to really remove.
    remover: Option<RemovingWinget>,
    /// The registry the settings commands read and write. In memory: no test reaches a real
    /// registry.
    registry: FakeRegistry,
    /// The packages Windows lists, which a removal looks its entry up in.
    registered: Vec<InstalledPackage>,
    /// When set, those packages are only listed once the flag is raised.
    listed_once: Option<Arc<AtomicBool>>,
    /// When set, other packages are listed once the flag is raised.
    listed_after: Option<(Arc<AtomicBool>, Vec<InstalledPackage>)>,
}

impl Harness {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let work_root = root.path().join("bootstrap-work");
        Self {
            root,
            executable_dir: None,
            elevated: true,
            present: BTreeSet::new(),
            updates: None,
            tools: FakeTools::default(),
            installer: None,
            appears_after_install: BTreeSet::new(),
            bootstrap: FakeBootstrap::new(work_root),
            winget: None,
            before: Some("24.8"),
            after: AfterUpdate::Unchanged,
            stop: FakeStop::never(),
            remover: None,
            registry: FakeRegistry::default(),
            registered: Vec::new(),
            listed_once: None,
            listed_after: None,
        }
    }

    /// Lets updates run through a fake winget that moves the application to `after`.
    fn with_winget(&mut self, after: Option<&'static str>) -> FakeWinget {
        self.with_winget_class(after, ExitClass::Reported)
    }

    /// Same, with winget ending in `class`.
    fn with_winget_class(&mut self, after: Option<&'static str>, class: ExitClass) -> FakeWinget {
        let winget = FakeWinget {
            upgraded: Arc::new(AtomicBool::new(false)),
            upgrades: Arc::new(Mutex::new(Vec::new())),
            class,
        };
        self.winget = Some(winget.clone());
        self.after = AfterUpdate::Reads(after);
        winget
    }

    /// Same, with the application gone once winget ran, as winget saying it worked and
    /// detection no longer finding the application.
    fn with_winget_vanishing(&mut self) -> FakeWinget {
        let winget = self.with_winget(None);
        self.after = AfterUpdate::Vanishes;
        winget
    }

    fn locations(&self) -> Locations {
        Locations::under(&self.root.path().join("state"))
    }

    fn run(&self, arguments: &[&str], input: &str) -> Outcome {
        self.run_in("en", arguments, input)
    }

    fn run_as(&self, language: &str, arguments: &[&str], input: &str, tty: bool) -> Outcome {
        let mut stdin = Cursor::new(input.as_bytes().to_vec());
        self.run_reading(language, arguments, tty, &mut stdin)
    }

    /// A run that reads its answers from `stdin`, which a test may use to act at the moment a
    /// question is asked.
    fn run_reading(
        &self,
        language: &str,
        arguments: &[&str],
        tty: bool,
        stdin: &mut dyn BufRead,
    ) -> Outcome {
        let mut args: Vec<OsString> = vec!["winforge".into(), "--language".into(), language.into()];
        args.extend(arguments.iter().map(OsString::from));
        let mut drivers = DriverSet::new();
        let upgraded = self.winget.as_ref().map_or_else(
            || Arc::new(AtomicBool::new(false)),
            |winget| Arc::clone(&winget.upgraded),
        );
        if let Some(winget) = &self.winget {
            drivers.push(Box::new(winget.clone()));
        }
        // Both answer for the winget source and the driver set takes the first match, so a run
        // given both would leave the recording one silently empty.
        assert!(
            self.winget.is_none() || self.installer.is_none(),
            "a harness takes either the fake winget or the recording winget, not both"
        );
        if let Some(installer) = &self.installer {
            drivers.push(Box::new(installer.clone()));
        }
        assert!(
            self.remover.is_none() || (self.winget.is_none() && self.installer.is_none()),
            "a harness takes the removing winget alone: the first driver for a source answers"
        );
        if let Some(remover) = &self.remover {
            drivers.push(Box::new(remover.clone()));
        }
        let services = Services {
            inventory: FakeInventory {
                present: self.present.clone(),
                before: self.before,
                after: self.after,
                upgraded,
                appears: self.appears_after_install.clone(),
                installed: self
                    .installer
                    .as_ref()
                    .map_or_else(Default::default, |installer| {
                        Arc::clone(&installer.installed)
                    }),
                registered: self.registered.clone(),
                listed_once: self.listed_once.clone(),
                listed_after: self.listed_after.clone(),
            },
            drivers,
            updates: match &self.updates {
                Some(fake) => Box::new(fake.clone()),
                None => Box::new(NoUpdateSource),
            },
            tools: Box::new(self.tools.clone()),
            bootstrap: Box::new(self.bootstrap.clone()),
            registry: Box::new(self.registry.clone()),
            elevated: self.elevated,
            executable_dir: self.executable_dir.clone(),
            locations: self.locations(),
            stop: Box::new(self.stop.clone()),
            interactive: tty,
        };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let exit = winforge_cli::run(&args, services, &mut out, &mut err, stdin);
        Outcome {
            exit,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn receipts_dir(&self) -> PathBuf {
        self.locations().receipts
    }

    /// The folder the harness roots its [`Locations`] at, which a test may fill with files
    /// before a run.
    fn data_root(&self) -> PathBuf {
        self.root.path().join("state")
    }
}

/// A profile whose declared name is not its file name, with an application the catalog
/// installs, one nothing can install, one it does not have, one that is not ticked, and one
/// moved to the front.
const PROFILE: &str = r#"
name = "weekend-box"
description = "The declared name differs from the file name on purpose"

[[applications]]
app_id = "7-zip"

[[applications]]
app_id = "windows-sandbox"

[[applications]]
app_id = "not-in-the-catalog"

[[applications]]
app_id = "vlc"
selected = false

[[applications]]
app_id = "mozilla-firefox"
priority = 1
"#;

fn write_profile(directory: &Path) -> PathBuf {
    let path = directory.join("profile.toml");
    fs::write(&path, PROFILE).unwrap();
    path
}

fn id(text: &str) -> AppId {
    AppId::new(text).unwrap()
}

/// Parses one `--json` output, checks that it is an object of exactly two keys, that it
/// declares the format of its payload shape as a number, and returns the payload found under
/// `key`.
fn envelope_payload(out: &str, key: &str) -> serde_json::Value {
    envelope_with_entries(out, key, &[])
}

/// What `envelope_payload` does for an envelope that carries the entries named in `extra` as
/// well, and returns the payload found under `key`. The object has exactly `2 + extra.len()`
/// keys and each name of `extra` is one of them, so the count of keys stays an exact assertion
/// in every case: a document that gains or loses an entry fails here.
fn envelope_with_entries(out: &str, key: &str, extra: &[&str]) -> serde_json::Value {
    let envelope: serde_json::Value = serde_json::from_str(out).unwrap();
    let object = envelope.as_object().unwrap();
    assert_eq!(object.len(), 2 + extra.len(), "{out}");
    for name in extra {
        assert!(object.contains_key(*name), "no `{name}` in {out}");
    }
    // Every shape is at format 1 but `removals`, whose payload became an object.
    let expected = if key == "removals" { 2 } else { 1 };
    assert_eq!(
        object.get("format").and_then(serde_json::Value::as_u64),
        Some(expected),
        "{out}"
    );
    object
        .get(key)
        .unwrap_or_else(|| panic!("no `{key}` in {out}"))
        .clone()
}

/// A receipt as an earlier run would have left it, for an application that can only be
/// removed by running a command that opens a window.
fn manual_receipt() -> Receipt {
    let moment = jiff::Timestamp::now();
    Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_text("20261203T101500Z"),
        started_at: moment,
        finished_at: Some(moment),
        entries: vec![ReceiptEntry {
            kind: winforge_core::plan::OperationKind::Install,
            app_id: id("7-zip"),
            app_name: "7-Zip".to_owned(),
            source: SourceKind::Direct,
            source_identifier: "https://example.test/7z.exe".to_owned(),
            started_at: moment,
            duration_ms: 1500,
            version_before: None,
            version_after: Some(Version::parse("24.8")),
            exit_code: Some(0),
            outcome: OperationOutcome::Installed {
                version: Some(Version::parse("24.8")),
            },
            uninstall: Some(UninstallRecord {
                method: UninstallMethod::Manual {
                    command: MANUAL_COMMAND.to_owned(),
                },
                registered_as: Some("7-Zip 24.8".to_owned()),
                uninstall_string: Some(MANUAL_COMMAND.to_owned()),
                scope: None,
                install_location: None,
                registry_key: None,
                registry_view: None,
                registration: RegistrationSeen::NotKnown,
                upgrade_code: None,
            }),
            log: None,
            artifact_sha256: None,
            digest_verified: false,
            removed_at: None,
        }],
    }
}

// ---------------------------------------------------------------------------------------
// The --json envelope
// ---------------------------------------------------------------------------------------

/// Twelve of the fifteen payload shapes, each through a command the harness reaches without a
/// fixture of its own. The `import` shape of `catalog import` has no test here, the `run`
/// shape is covered by the install and update tests that read it, and the `manifest` shape of
/// `pack` by the archive tests.
#[test]
fn twelve_of_the_fifteen_json_shapes_declare_their_format_first_and_name_their_payload() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T090000Z", "2026-12-03T09:05:00Z", &["vlc"]),
    )
    .unwrap();
    let saved = harness.root.path().join("envelope.toml");
    let saved = arg(&saved);
    let cases: [(&[&str], &str); 11] = [
        (&["settings"], "settings"),
        (&["plan", "openai-codex"], "plan"),
        (&["catalog", "validate"], "validation"),
        (&["profiles"], "profiles"),
        (&["list"], "applications"),
        (&["search", "zip"], "applications"),
        (&["status", "7-zip"], "status"),
        (&["receipts"], "receipts"),
        (&["receipts", "show", "20261203T101500Z"], "receipt"),
        (&["resume", "--list"], "states"),
        (&["save-profile", saved, "--profile", "base"], "profile"),
    ];
    for (arguments, key) in cases {
        let mut full = vec!["--json"];
        full.extend_from_slice(arguments);
        let outcome = harness.run(&full, "");
        assert_eq!(outcome.exit, Exit::Success, "{full:?}: {}", outcome.err);
        let first = outcome.out.trim_start().strip_prefix('{').unwrap_or("");
        assert!(
            first.trim_start().starts_with("\"format\""),
            "{full:?}: {}",
            outcome.out
        );
        envelope_payload(&outcome.out, key);
    }
    // The settings run writes a record, in the fake registry's name, so it runs late too.
    let outcome = harness.run(
        &[
            "--json",
            "settings",
            "apply",
            "show-file-extensions",
            "--yes",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.out.trim_start().starts_with("{\n  \"format\": 1,"),
        "{}",
        outcome.out
    );
    assert!(
        envelope_payload(&outcome.out, "settings_run")["lines"].is_array(),
        "{}",
        outcome.out
    );
    // The removal changes the receipts, so it runs last.
    let outcome = harness.run(&["--json", "uninstall", "7-zip", "--yes"], "");
    assert!(
        outcome.out.trim_start().starts_with("{\n  \"format\": 2,"),
        "{}",
        outcome.out
    );
    assert!(
        envelope_payload(&outcome.out, "removals")["reports"].is_array(),
        "{}",
        outcome.out
    );
}

// ---------------------------------------------------------------------------------------
// Portable mode
// ---------------------------------------------------------------------------------------

#[test]
fn the_profile_beside_the_executable_is_read_although_its_name_differs_from_its_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_profile(directory.path());
    let catalog = shipped_catalog().unwrap();

    let selection = select(&catalog, Some(&path), &[]).unwrap();
    let ids: Vec<&str> = selection.ids.iter().map(AppId::as_str).collect();
    assert!(ids.contains(&"7-zip") && ids.contains(&"mozilla-firefox"));
    assert!(
        !ids.contains(&"vlc"),
        "an entry that is not ticked is left out"
    );

    let plan = plan_for(&selection, &FakeInventory::default()).unwrap();
    let order: Vec<&str> = plan
        .operations
        .iter()
        .map(|operation| operation.app_id.as_str())
        .collect();
    assert_eq!(
        order.first().copied(),
        Some("mozilla-firefox"),
        "the profile moved it to the front: {order:?}"
    );
    assert!(order.contains(&"7-zip"));
    let skipped: Vec<(&str, &SkipReason)> = plan
        .skipped
        .iter()
        .map(|entry| (entry.app_id.as_str(), &entry.reason))
        .collect();
    assert!(
        skipped
            .iter()
            .any(|(id, reason)| *id == "not-in-the-catalog"
                && matches!(reason, SkipReason::NotInCatalog))
    );
    assert!(skipped.iter().any(|(id, _)| *id == "windows-sandbox"));
}

#[test]
fn a_double_click_offers_the_profile_beside_the_executable_and_asks_first() {
    let mut harness = Harness::new();
    let folder = tempfile::tempdir().unwrap();
    write_profile(folder.path());
    harness.executable_dir = Some(folder.path().to_path_buf());

    let outcome = harness.run(&[], "n\n\n");

    assert_eq!(outcome.exit, Exit::Declined);
    assert!(outcome.out.contains("Found"), "{}", outcome.out);
    assert!(outcome.out.contains("7-Zip"), "{}", outcome.out);
    assert!(
        outcome.out.contains("Install 2 applications now?"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("Nothing was installed"),
        "{}",
        outcome.out
    );
    assert!(
        !harness.receipts_dir().exists(),
        "declining must install nothing"
    );
}

#[test]
fn without_a_command_and_without_a_profile_the_help_is_shown() {
    let mut harness = Harness::new();
    let empty = tempfile::tempdir().unwrap();
    harness.executable_dir = Some(empty.path().to_path_buf());

    let outcome = harness.run(&[], "");

    assert_eq!(outcome.exit, Exit::Usage);
    assert!(outcome.err.contains("profile.toml"), "{}", outcome.err);
    assert!(outcome.out.contains("Usage:"), "{}", outcome.out);
}

/// The headings of a rendered help screen: the lines that start in the first column and end
/// with a colon, with or without a space before it. The usage line is not among them, it
/// carries its command after the colon.
fn help_headings(help: &str) -> Vec<&str> {
    help.lines()
        .filter(|line| line.ends_with(':') && !line.starts_with(' '))
        .collect()
}

/// Renders the help of `arguments` in `language`, through the same whole run as every other test.
fn rendered_help(language: &str, arguments: &[&str]) -> String {
    let outcome = Harness::new().run_as(language, arguments, "", false);
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    outcome.out
}

#[test]
fn the_french_root_help_puts_a_space_before_the_colon_of_every_heading() {
    let help = rendered_help("fr", &["--help"]);

    assert!(help.contains("\nUtilisation : winforge "), "{help}");
    assert_eq!(
        help_headings(&help),
        ["Commandes :", "Options :", "Codes de sortie :"],
        "{help}"
    );
}

#[test]
fn the_english_root_help_keeps_the_colon_against_every_heading() {
    let help = rendered_help("en", &["--help"]);

    assert!(help.contains("\nUsage: winforge "), "{help}");
    assert_eq!(
        help_headings(&help),
        ["Commands:", "Options:", "Exit codes:"],
        "{help}"
    );
}

#[test]
fn the_french_help_of_a_subcommand_spaces_the_arguments_and_options_headings() {
    let help = rendered_help("fr", &["profiles", "save", "--help"]);

    assert!(
        help.contains("\nUtilisation : winforge profiles save "),
        "{help}"
    );
    assert_eq!(help_headings(&help), ["Arguments :", "Options :"], "{help}");
}

#[test]
fn the_french_help_of_a_command_with_subcommands_spaces_their_heading() {
    let help = rendered_help("fr", &["profiles", "--help"]);

    assert!(help_headings(&help).contains(&"Commandes :"), "{help}");
    assert!(
        help_headings(&help).iter().all(|line| line.ends_with(" :")),
        "{help}"
    );
}

#[test]
fn the_english_help_of_a_subcommand_keeps_the_colon_against_its_headings() {
    let help = rendered_help("en", &["profiles", "save", "--help"]);

    assert!(help.contains("\nUsage: winforge profiles save "), "{help}");
    assert_eq!(help_headings(&help), ["Arguments:", "Options:"], "{help}");
}

// ---------------------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------------------

#[test]
fn the_plan_lists_what_it_will_not_do_with_the_reason_beside_what_it_will() {
    let harness = Harness::new();
    let folder = tempfile::tempdir().unwrap();
    let profile = write_profile(folder.path());

    let outcome = harness.run(&["plan", "--profile", profile.to_str().unwrap()], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let text = &outcome.out;
    assert!(text.contains("To install, in this order"), "{text}");
    assert!(text.contains("1. Mozilla Firefox"), "{text}");
    assert!(text.contains("winget"), "{text}");
    assert!(text.contains("Left out"), "{text}");
    // Since 2026-12-04 windows-sandbox is detected by a file rule, so the reason beside it
    // is its lack of an installable source, no longer that its detection is unsupported.
    assert!(
        text.contains("Windows Sandbox (windows-sandbox): no source this program can install from"),
        "{text}"
    );
    assert!(
        text.contains("not-in-the-catalog (not-in-the-catalog): not in the catalog"),
        "{text}"
    );
    assert!(text.contains("needs administrator permission"), "{text}");
}

#[test]
fn an_application_already_there_is_left_out_with_its_version() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    let outcome = harness.run(&["plan", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome
            .out
            .contains("7-Zip (7-zip): already installed (version 24.8)"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("Nothing to install."),
        "{}",
        outcome.out
    );
}

#[test]
fn the_json_plan_parses_back_into_the_plan_type() {
    let harness = Harness::new();
    let folder = tempfile::tempdir().unwrap();
    let profile = write_profile(folder.path());

    let outcome = harness.run(
        &["--json", "plan", "--profile", profile.to_str().unwrap()],
        "",
    );

    assert_eq!(outcome.exit, Exit::Success);
    let plan: Plan = serde_json::from_value(envelope_payload(&outcome.out, "plan")).unwrap();
    assert!(
        plan.operations
            .iter()
            .any(|op| op.app_id.as_str() == "7-zip")
    );
    assert!(
        plan.skipped
            .iter()
            .any(|entry| matches!(entry.reason, SkipReason::NotInCatalog))
    );
}

#[test]
fn a_plan_with_nothing_selected_says_so() {
    let harness = Harness::new();
    let outcome = harness.run(&["plan"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(
        outcome.err.contains("Nothing is selected"),
        "{}",
        outcome.err
    );
}

#[test]
fn the_plan_speaks_french_when_asked() {
    let harness = Harness::new();
    let args: Vec<OsString> = ["winforge", "--language", "fr", "plan", "7-zip"]
        .iter()
        .map(OsString::from)
        .collect();
    let services = Services {
        inventory: FakeInventory::default(),
        drivers: DriverSet::new(),
        updates: Box::new(NoUpdateSource),
        tools: Box::new(FakeTools::default()),
        bootstrap: Box::new(FakeBootstrap::new(
            harness.root.path().join("bootstrap-work"),
        )),
        registry: Box::new(FakeRegistry::default()),
        elevated: true,
        executable_dir: None,
        locations: harness.locations(),
        stop: Box::new(FakeStop::never()),
        interactive: false,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut input = Cursor::new(Vec::new());
    let exit = winforge_cli::run(&args, services, &mut out, &mut err, &mut input);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(exit, Exit::Success);
    assert!(text.contains("À installer, dans cet ordre"), "{text}");
    assert!(
        text.contains("demande l'autorisation administrateur"),
        "{text}"
    );
}

#[test]
fn a_french_plan_leaves_no_english_sentence_in_what_the_program_says_itself() {
    let harness = Harness::new();
    // openai-codex: the one entry still detected by command, which cannot be evaluated; the
    // fake reports the same for every rule it does not know.
    let outcome = harness.run_in("fr", &["plan", "openai-codex"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let text = &outcome.out;
    assert!(
        text.contains(
            "impossible de savoir si elle est installée, donc elle est laissée telle quelle : \
             la détection par exécution d'une commande n'est pas encore implémentée"
        ),
        "{text}"
    );
    for english in ["not implemented", "cannot tell", "cannot run", "needs a"] {
        assert!(!text.contains(english), "{english:?} in {text}");
    }

    let english = harness.run(&["plan", "openai-codex"], "");
    assert!(
        english
            .out
            .contains("detection by running a command is not implemented yet"),
        "{}",
        english.out
    );
}

#[test]
fn status_in_french_translates_why_it_cannot_tell() {
    let harness = Harness::new();
    let outcome = harness.run_in("fr", &["status", "openai-codex"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("impossible de le savoir (la détection par exécution"),
        "{}",
        outcome.out
    );
}

#[test]
fn the_json_of_a_skip_reason_names_the_cause_and_not_a_sentence() {
    let harness = Harness::new();
    let outcome = harness.run(&["--json", "plan", "openai-codex"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let value = envelope_payload(&outcome.out, "plan");
    let skipped = value["skipped"].as_array().unwrap();
    let entry = skipped
        .iter()
        .find(|entry| entry["app_id"] == "openai-codex")
        .unwrap();
    assert_eq!(entry["reason"]["kind"], "detection_unsupported");
    assert_eq!(entry["reason"]["reason"]["kind"], "unsupported");
    assert_eq!(entry["reason"]["reason"]["obstacle"]["kind"], "command");
}

// ---------------------------------------------------------------------------------------
// Resuming after a restart
// ---------------------------------------------------------------------------------------

/// A resume state as a run stopped by the restart of 7-Zip's installer leaves it.
fn resume_state(plan: &str, stopped: &str, remaining: &[&str]) -> ResumeState {
    ResumeState {
        format: RESUME_FORMAT,
        kind: winforge_core::plan::OperationKind::Install,
        plan_id: PlanId::from_text(plan),
        stopped_at: stopped.parse().unwrap(),
        reason: ResumeReason::RestartStarted {
            app_id: id("7-zip"),
        },
        completed: Vec::new(),
        remaining: remaining.iter().map(|text| id(text)).collect(),
    }
}

#[test]
fn resume_with_nothing_to_resume_says_so_in_one_sentence_and_succeeds() {
    let harness = Harness::new();
    for arguments in [
        &["resume"][..],
        &["resume", "--dry-run"],
        &["resume", "--list"],
    ] {
        let outcome = harness.run(arguments, "");
        assert_eq!(
            outcome.exit,
            Exit::Success,
            "{arguments:?}: {}",
            outcome.err
        );
        assert_eq!(
            outcome.out.trim(),
            "Nothing to pick up: no run stopped before the end of its plan.",
            "{arguments:?}"
        );
        assert!(outcome.err.is_empty(), "{}", outcome.err);
    }
}

#[test]
fn resume_list_shows_each_state_with_its_plan_when_it_stopped_why_and_how_many_are_left() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T090000Z", "2026-12-03T09:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["vlc", "mozilla-firefox"],
        ),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--list"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let lines: Vec<&str> = outcome.out.lines().collect();
    assert_eq!(lines.len(), 3, "{}", outcome.out);
    assert!(
        lines[0].contains("Plan") && lines[0].contains("Left"),
        "{}",
        lines[0]
    );
    assert!(
        lines[1].contains("20261203T100000Z")
            && lines[1].contains("2026-12-03 10:05:00 UTC")
            && lines[1].contains("the installer of 7-Zip restarted the computer")
            && lines[1].contains("2 applications"),
        "newest first: {}",
        lines[1]
    );
    assert!(
        lines[2].contains("20261203T090000Z") && lines[2].contains("1 application"),
        "{}",
        lines[2]
    );
}

#[test]
fn resume_dry_run_prints_the_plan_and_skips_what_the_restart_finished() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["7-zip", "mozilla-firefox"],
        ),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let text = &outcome.out;
    assert!(text.contains("Picking up plan 20261203T100000Z"), "{text}");
    assert!(text.contains("1. Mozilla Firefox"), "{text}");
    assert!(
        text.contains("7-Zip (7-zip): already installed (version 24.8)"),
        "the application that restarted the computer was installed after all: {text}"
    );
    assert!(
        !harness
            .receipts_dir()
            .join("20261203T100000Z.resume.json.done")
            .exists(),
        "a dry run takes nothing up"
    );
    assert!(
        harness
            .receipts_dir()
            .join("20261203T100000Z.resume.json")
            .exists()
    );
}

#[test]
fn resume_asks_first_and_declining_leaves_the_state_waiting() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["mozilla-firefox"],
        ),
    )
    .unwrap();

    let outcome = harness.run(&["resume"], "n\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("Install 1 application now?"),
        "{}",
        outcome.out
    );
    assert!(
        harness
            .receipts_dir()
            .join("20261203T100000Z.resume.json")
            .exists()
    );
}

#[test]
fn resume_with_everything_already_installed_takes_the_state_up_and_does_not_offer_it_again() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();

    let first = harness.run(&["resume"], "");
    assert_eq!(first.exit, Exit::Success, "{}", first.err);
    assert!(
        first
            .out
            .contains("is already on the computer, so there is nothing to do"),
        "{}",
        first.out
    );

    let second = harness.run(&["resume"], "");
    assert_eq!(second.exit, Exit::Success);
    assert!(second.out.contains("Nothing to pick up"), "{}", second.out);
}

#[test]
fn resume_in_french_speaks_french() {
    let harness = Harness::new();
    let args: Vec<OsString> = ["winforge", "--language", "fr", "resume"]
        .iter()
        .map(OsString::from)
        .collect();
    let services = Services {
        inventory: FakeInventory::default(),
        drivers: DriverSet::new(),
        updates: Box::new(NoUpdateSource),
        tools: Box::new(FakeTools::default()),
        bootstrap: Box::new(FakeBootstrap::new(
            harness.root.path().join("bootstrap-work"),
        )),
        registry: Box::new(FakeRegistry::default()),
        elevated: true,
        executable_dir: None,
        locations: harness.locations(),
        stop: Box::new(FakeStop::never()),
        interactive: false,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut input = Cursor::new(Vec::new());
    let exit = winforge_cli::run(&args, services, &mut out, &mut err, &mut input);
    let text = String::from_utf8(out).unwrap();
    assert_eq!(exit, Exit::Success);
    assert!(text.contains("Rien à reprendre"), "{text}");
}

#[test]
fn install_names_a_waiting_resume_state_and_the_command_before_building_a_new_plan() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["vlc", "mozilla-firefox"],
        ),
    )
    .unwrap();

    let outcome = harness.run(&["install", "7-zip", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let warning = outcome
        .out
        .find("winforge resume")
        .expect("the command is named");
    let plan = outcome.out.find("Plan ").expect("the plan is shown");
    assert!(
        warning < plan,
        "the warning comes before the plan: {}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("2 applications are left (plan 20261203T100000Z)"),
        "{}",
        outcome.out
    );
    assert!(
        harness
            .receipts_dir()
            .join("20261203T100000Z.resume.json")
            .exists(),
        "install does not act on it"
    );

    let without = Harness::new().run(&["install", "7-zip", "--dry-run"], "");
    assert!(!without.out.contains("winforge resume"), "{}", without.out);
}

/// Leaves a resume state that cannot be read in the receipts folder of `harness`.
fn write_damaged_resume(harness: &Harness, plan: &str) {
    std::fs::create_dir_all(harness.receipts_dir()).unwrap();
    std::fs::write(
        harness.receipts_dir().join(format!("{plan}.resume.json")),
        "nope",
    )
    .unwrap();
}

#[test]
fn install_says_aloud_that_a_saved_state_could_not_be_read_and_is_not_counted() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["install", "7-zip", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .err
            .contains("This saved state could not be read, so it is not counted"),
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains("20261203T080000Z.resume.json"),
        "the cause names the file: {}",
        outcome.err
    );
    assert!(
        !outcome.out.contains("winforge resume"),
        "a damaged state is not counted as waiting: {}",
        outcome.out
    );
}

#[test]
fn update_says_aloud_that_a_saved_state_could_not_be_read_and_still_names_the_good_one() {
    let mut harness = harness_offering_7zip();
    harness.with_winget(Some("26.06"));
    write_damaged_resume(&harness, "20261203T080000Z");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .err
            .contains("This saved state could not be read, so it is not counted"),
        "{}",
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("A run that a restart interrupted is waiting"),
        "{}",
        outcome.out
    );
}

#[test]
fn install_in_french_says_a_saved_state_could_not_be_read_in_french() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");
    let args: Vec<OsString> = [
        "winforge",
        "--language",
        "fr",
        "install",
        "7-zip",
        "--dry-run",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    let services = Services {
        inventory: FakeInventory::default(),
        drivers: DriverSet::new(),
        updates: Box::new(NoUpdateSource),
        tools: Box::new(FakeTools::default()),
        bootstrap: Box::new(FakeBootstrap::new(
            harness.root.path().join("bootstrap-work"),
        )),
        registry: Box::new(FakeRegistry::default()),
        elevated: true,
        executable_dir: None,
        locations: harness.locations(),
        stop: Box::new(FakeStop::never()),
        interactive: false,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut input = Cursor::new(Vec::new());
    let exit = winforge_cli::run(&args, services, &mut out, &mut err, &mut input);
    let text = String::from_utf8(err).unwrap();
    assert_eq!(exit, Exit::Success, "{text}");
    assert!(
        text.contains("Cet état enregistré n'a pas pu être lu, donc il n'est pas compté"),
        "{text}"
    );
}

#[test]
fn install_says_each_of_several_saved_states_that_could_not_be_read_with_its_own_cause() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_damaged_resume(&harness, "20261203T080000Z");
    write_damaged_resume(&harness, "20261203T090000Z");

    let outcome = harness.run(&["install", "7-zip", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let sentence = "This saved state could not be read, so it is not counted";
    assert_eq!(
        outcome.err.matches(sentence).count(),
        2,
        "one sentence per damaged state: {}",
        outcome.err
    );
    for file in [
        "20261203T080000Z.resume.json",
        "20261203T090000Z.resume.json",
    ] {
        assert!(
            outcome.err.contains(file),
            "each cause names its own file ({file}): {}",
            outcome.err
        );
    }
}

#[test]
fn a_second_uninstall_of_an_application_already_recorded_as_removed_says_so() {
    let harness = Harness::new();
    let mut receipt = manual_receipt();
    receipt.entries[0].removed_at = Some("2026-12-03T11:00:00Z".parse().unwrap());
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("7-Zip was already removed (2026-12-03 11:00:00 UTC)"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains(MANUAL_COMMAND), "{}", outcome.out);
}

/// A receipt whose removal method is a Windows Installer product code that is not one, so
/// that even a run which confirms never starts a process: the engine refuses it first.
fn registered_receipt() -> Receipt {
    let mut receipt = manual_receipt();
    receipt.entries[0].uninstall = Some(UninstallRecord {
        method: UninstallMethod::WindowsInstaller {
            product_code: "not-a-product-code".to_owned(),
        },
        registered_as: Some("7-Zip 24.8 (x64 edition)".to_owned()),
        uninstall_string: None,
        scope: Some(InstallScope::Machine),
        install_location: None,
        registry_key: Some("not-a-product-code".to_owned()),
        registry_view: Some(RegistryView::Bits64),
        registration: RegistrationSeen::Appeared,
        upgrade_code: None,
    });
    receipt
}

/// What Windows lists for the application of `registered_receipt` while it is still there.
fn registered_package() -> InstalledPackage {
    InstalledPackage {
        key: "not-a-product-code".to_owned(),
        display_name: "7-Zip 24.8 (x64 edition)".to_owned(),
        display_version: Some(Version::parse("24.8")),
        publisher: None,
        uninstall_string: None,
        quiet_uninstall_string: None,
        msi_product_code: Some("not-a-product-code".to_owned()),
        upgrade_code: None,
        install_location: None,
        scope: InstallScope::Machine,
        view: RegistryView::Bits64,
    }
}

#[test]
fn uninstalling_names_the_windows_entry_it_will_remove_before_asking() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let listing = outcome
        .out
        .find("Asked to remove:")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    let line = outcome
        .out
        .find("7-Zip, by removing the Windows entry named")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    let question = outcome
        .out
        .find("Remove 1 application?")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    assert!(
        listing < line && line < question,
        "the list comes before the question: {}",
        outcome.out
    );
    assert!(
        outcome.out.contains("7-Zip 24.8 (x64 edition)"),
        "{}",
        outcome.out
    );
}

/// A later receipt whose only entry for 7-Zip says it was already there, and which holds no
/// removal method of its own.
fn already_present_receipt(registered: bool) -> Receipt {
    let mut receipt = if registered {
        registered_receipt()
    } else {
        manual_receipt()
    };
    receipt.plan_id = PlanId::from_text("20261204T101500Z");
    receipt.entries[0].outcome = OperationOutcome::AlreadyPresent {
        version: Some(Version::parse("24.8")),
    };
    if !registered {
        receipt.entries[0].uninstall = None;
    }
    receipt
}

#[test]
fn an_already_present_entry_does_not_hide_an_older_installation_from_removal() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();
    write_receipt(&harness.receipts_dir(), &already_present_receipt(false)).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("7-Zip 24.8 (x64 edition)"),
        "the older installation's method was chosen: {}",
        outcome.out
    );
}

#[test]
fn an_application_only_ever_found_present_resolves_as_before() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &already_present_receipt(true)).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("7-Zip 24.8 (x64 edition)"),
        "{}",
        outcome.out
    );
}

#[test]
fn an_install_already_removed_is_skipped_for_the_source_but_not_for_the_fallback() {
    let harness = Harness::new();
    let mut removed = registered_receipt();
    removed.entries[0].removed_at = Some(jiff::Timestamp::now());
    write_receipt(&harness.receipts_dir(), &removed).unwrap();
    write_receipt(&harness.receipts_dir(), &already_present_receipt(true)).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    // The newer entry is the only one never removed, so it is the one chosen: the answer is
    // today's, not "already removed".
    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.out.contains("already removed"), "{}", outcome.out);
    assert!(outcome.out.contains("Asked to remove:"), "{}", outcome.out);
}

#[test]
fn uninstalling_an_entry_with_no_recorded_registration_names_what_windows_lists() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    let mut receipt = registered_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.registered_as = None;
    }
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.out.contains("Asked to remove:"), "{}", outcome.out);
    assert!(
        outcome
            .out
            .contains("by removing the Windows entry named 7-Zip 24.8 (x64 edition)"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome
            .out
            .contains("by running the method this run recorded"),
        "{}",
        outcome.out
    );
}

#[test]
fn uninstalling_through_a_package_manager_names_no_windows_entry() {
    let harness = Harness::new();
    let mut receipt = registered_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.method = UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "7zip.7zip".to_owned(),
        };
    }
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.out.contains("Asked to remove:"), "{}", outcome.out);
    assert!(
        outcome
            .out
            .contains("7-Zip, by running the method this run recorded"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Windows entry"),
        "the manager removes by its own identifier: {}",
        outcome.out
    );
}

#[test]
fn an_entry_already_recorded_as_removed_is_listed_as_already_removed() {
    let harness = Harness::new();
    let mut receipt = registered_receipt();
    receipt.entries[0].removed_at = Some("2026-12-03T11:00:00Z".parse().unwrap());
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert!(
        outcome.out.contains("Asked to remove:"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("7-Zip, already removed, so nothing will be done"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Windows entry"),
        "nothing will be removed, so no entry may be named: {}",
        outcome.out
    );
}

#[test]
fn an_entry_whose_method_cannot_run_unattended_is_listed_as_one_this_program_will_not_remove() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert!(
        outcome.out.contains("Asked to remove:"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains(
            "7-Zip, which this program will not remove on its own: it shows you the command instead"
        ),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Windows entry"),
        "a method that is not run names no entry: {}",
        outcome.out
    );
}

#[test]
fn an_entry_whose_recorded_method_is_none_is_listed_as_having_no_command_to_show() {
    let harness = Harness::new();
    let mut receipt = manual_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.method = UninstallMethod::None;
    }
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert!(
        outcome.out.contains("Asked to remove:"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains(
            "7-Zip, which this program will not remove on its own, and no command to run was recorded for it"
        ),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("it shows you the command instead"),
        "no command exists to show, so none may be promised: {}",
        outcome.out
    );
}

#[test]
fn a_receipt_with_a_tampered_plan_id_never_reaches_an_uninstaller() {
    let harness = Harness::new();
    let mut value = serde_json::to_value(registered_receipt()).unwrap();
    value["plan_id"] = serde_json::Value::from("..\\x");
    let directory = harness.receipts_dir();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("tampered.json"),
        serde_json::to_string_pretty(&value).unwrap(),
    )
    .unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_ne!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        !outcome.out.contains("Asked to remove:"),
        "a tampered receipt must not be acted on: {}",
        outcome.out
    );
}

#[test]
fn an_entry_with_no_uninstall_record_is_listed_as_having_no_command_to_show() {
    let harness = Harness::new();
    let mut receipt = manual_receipt();
    receipt.entries[0].uninstall = None;
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(
        &["uninstall", "7-zip"],
        "n
",
    );

    assert!(
        outcome.out.contains(
            "7-Zip, which this program will not remove on its own, and no command to run was recorded for it"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        !outcome.out.contains("it shows you the command instead"),
        "no command exists to show, so none may be promised: {}",
        outcome.out
    );
}

#[test]
fn the_list_of_what_will_be_removed_is_shown_on_a_yes_run_too() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert!(
        outcome.out.contains("Asked to remove:"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("7-Zip, by removing the Windows entry named"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Remove 1 application?"),
        "--yes skips the question: {}",
        outcome.out
    );
}

#[test]
fn the_list_is_said_in_french_with_the_registration_named() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();

    let outcome = harness.run_in("fr", &["uninstall", "7-zip", "--yes"], "");

    assert!(
        outcome.out.contains("Il a été demandé de retirer :"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("en retirant l'entrée Windows nommée"),
        "{}",
        outcome.out
    );
}

/// `registered_receipt`, with what the two sweeps saw of its registration set to `seen`.
fn registered_receipt_seen(seen: RegistrationSeen) -> Receipt {
    let mut receipt = registered_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.registration = seen;
    }
    receipt
}

/// A computer that still lists the application, with a receipt whose evidence is weak.
fn harness_with_weak_evidence(seen: RegistrationSeen) -> Harness {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt_seen(seen)).unwrap();
    harness
}

#[test]
fn a_yes_run_refuses_an_entry_not_seen_to_appear_and_says_how_to_confirm_it() {
    for seen in [RegistrationSeen::AlreadyThere, RegistrationSeen::NotKnown] {
        let harness = harness_with_weak_evidence(seen);

        let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

        assert_eq!(outcome.exit, Exit::ManualStep, "{seen:?}: {}", outcome.err);
        assert!(
            outcome.out.contains(
                "7-Zip was not removed: nothing shows that its Windows entry appeared during the \
                 installation, so it may belong to another application"
            ),
            "{seen:?}: {}",
            outcome.out
        );
        assert!(
            outcome
                .out
                .contains(r#"To remove it, run "winforge uninstall 7-zip" without --yes"#),
            "{seen:?}: {}",
            outcome.out
        );
        assert!(
            !outcome.err.contains("Could not remove"),
            "{seen:?}: nothing may be attempted: {}",
            outcome.err
        );
    }
}

#[test]
fn a_weak_entry_confirmed_at_the_question_reaches_the_removal() {
    let harness = harness_with_weak_evidence(RegistrationSeen::NotKnown);

    let outcome = harness.run(&["uninstall", "7-zip"], "y\n");

    // The engine refuses the product code that is not one: the proof a removal was attempted.
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(
        outcome.err.contains("Could not remove 7-Zip"),
        "{}{}",
        outcome.out,
        outcome.err
    );
}

#[test]
fn the_list_before_the_question_marks_an_entry_not_seen_to_appear() {
    let harness = harness_with_weak_evidence(RegistrationSeen::AlreadyThere);

    let outcome = harness.run(&["uninstall", "7-zip"], "n\n");

    assert!(
        outcome.out.contains(
            "7-Zip, by removing the Windows entry named 7-Zip 24.8 (x64 edition), though \
             nothing shows that it appeared when WinForge installed the application: check that \
             it is the right one"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
}

/// The upgrade code the recorded product and its family member share.
const FAMILY_CODE: &str = "{11111111-2222-3333-4444-555555555555}";

/// The product code of the family member. It is not one either, so that the engine refuses it
/// and no test can start a process.
const FAMILY_MEMBER_CODE: &str = "not-another-product-code";

/// `registered_receipt`, with the upgrade code of the product recorded.
fn family_receipt() -> Receipt {
    let mut receipt = registered_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.upgrade_code = Some(FAMILY_CODE.to_owned());
    }
    receipt
}

/// The recorded product, as Windows lists it with its family.
fn recorded_family_package() -> InstalledPackage {
    InstalledPackage {
        upgrade_code: Some(FAMILY_CODE.to_owned()),
        ..registered_package()
    }
}

/// Another product of the same family, under its own product code and key.
fn family_member_package() -> InstalledPackage {
    InstalledPackage {
        key: FAMILY_MEMBER_CODE.to_owned(),
        display_name: "7-Zip 25.0 (x64 edition)".to_owned(),
        display_version: Some(Version::parse("25.0")),
        msi_product_code: Some(FAMILY_MEMBER_CODE.to_owned()),
        ..recorded_family_package()
    }
}

/// A computer where only `listed` is left of the family of the recorded product.
fn harness_with_family_member(listed: InstalledPackage) -> Harness {
    let mut harness = Harness::new();
    harness.registered.push(listed);
    write_receipt(&harness.receipts_dir(), &family_receipt()).unwrap();
    harness
}

#[test]
fn the_list_before_the_question_names_the_other_product_of_the_family() {
    let harness = harness_with_family_member(family_member_package());

    let outcome = harness.run(&["uninstall", "7-zip"], "n\n");

    let line = outcome
        .out
        .find(
            "7-Zip, by removing the Windows entry named 7-Zip 25.0 (x64 edition), version 25.0: \
             the entry recorded for it was not found, this one is of the same product family, and \
             nothing shows that it replaced the other: check that it is the right one",
        )
        .unwrap_or_else(|| panic!("{}{}", outcome.out, outcome.err));
    let question = outcome
        .out
        .find("Remove 1 application?")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    assert!(line < question, "{}", outcome.out);
    assert_eq!(outcome.exit, Exit::Declined, "{}", outcome.err);
}

#[test]
fn the_list_names_a_family_member_that_publishes_no_version() {
    let harness = harness_with_family_member(InstalledPackage {
        display_version: None,
        ..family_member_package()
    });

    let outcome = harness.run(&["uninstall", "7-zip"], "n\n");

    assert!(
        outcome.out.contains(
            "7-Zip, by removing the Windows entry named 7-Zip 25.0 (x64 edition): the entry \
             recorded for it was not found"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
}

#[test]
fn a_family_member_confirmed_at_the_question_is_the_one_removed() {
    let harness = harness_with_family_member(family_member_package());

    let outcome = harness.run(&["uninstall", "7-zip"], "y\n");

    // The engine refuses the product code that is not one, and names the one it was given.
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(
        outcome.err.contains(FAMILY_MEMBER_CODE),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        !outcome.err.contains("not-a-product-code"),
        "the recorded product is gone: {}",
        outcome.err
    );
}

#[test]
fn a_yes_run_never_removes_a_family_member_and_says_how_to_confirm_it() {
    // The receipt says the recorded registration appeared, which says nothing of this one.
    let harness = harness_with_family_member(family_member_package());

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    assert!(
        outcome.out.contains(
            "7-Zip was not removed: its Windows entry was not found, and nothing shows that the \
             other one of the same product family replaced it"
        ),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains(r#"To remove it, run "winforge uninstall 7-zip" without --yes"#),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.err.contains("Could not remove"),
        "nothing may be attempted: {}",
        outcome.err
    );
}

/// Runs a confirmed removal while what Windows lists goes from `before` to `after` during the
/// question, and expects nothing to be attempted.
fn assert_a_changed_listing_runs_nothing(before: InstalledPackage, after: InstalledPackage) {
    let mut harness = harness_with_family_member(before);
    let answered = Arc::new(AtomicBool::new(false));
    harness.listed_after = Some((Arc::clone(&answered), vec![after]));
    let mut input = ActsWhenAsked::new("y\n", move || answered.store(true, Ordering::SeqCst));

    let outcome = harness.run_reading("en", &["uninstall", "7-zip"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::ManualStep,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains(
            "7-Zip was not removed: what Windows lists for it has changed since the question was \
             asked"
        ),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains(
            r#"run "winforge uninstall 7-zip" again and check what it says will be removed."#
        ),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.err.contains("Could not remove"),
        "nothing may be attempted: {}",
        outcome.err
    );
}

#[test]
fn a_recorded_entry_replaced_by_its_family_member_during_the_question_stays() {
    assert_a_changed_listing_runs_nothing(recorded_family_package(), family_member_package());
}

#[test]
fn a_family_member_replaced_by_the_recorded_entry_during_the_question_stays() {
    assert_a_changed_listing_runs_nothing(family_member_package(), recorded_family_package());
}

#[test]
fn a_family_member_refusal_in_json_is_by_hand_in_english_with_no_command() {
    let harness = harness_with_family_member(family_member_package());

    let outcome = harness.run_in("fr", &["--json", "uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "removals");
    let report = &payload["reports"][0];
    assert_eq!(report["status"], "by_hand", "{}", outcome.out);
    assert_eq!(
        report["message"],
        "its Windows entry was not found, and nothing shows that the other one of the same \
         product family replaced it",
        "{}",
        outcome.out
    );
    assert!(report.get("command").is_none(), "{}", outcome.out);
}

#[test]
fn the_list_is_said_in_french_with_the_family_member_named() {
    let harness = harness_with_family_member(family_member_package());

    let outcome = harness.run_in("fr", &["uninstall", "7-zip"], "n\n");

    assert!(
        outcome.out.contains(
            "7-Zip, en retirant l'entrée Windows nommée 7-Zip 25.0 (x64 edition), version 25.0 : \
             l'entrée enregistrée pour elle est introuvable, celle-ci est de la même famille de \
             produits, et rien ne montre qu'elle a remplacé l'autre : vérifiez que c'est la bonne"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
}

#[test]
fn the_list_of_a_yes_run_says_a_weak_entry_will_not_be_removed() {
    let harness = harness_with_weak_evidence(RegistrationSeen::NotKnown);

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert!(
        outcome.out.contains(
            "7-Zip, which will not be removed: nothing shows that its Windows entry appeared"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
}

#[test]
fn the_list_names_the_entry_as_windows_shows_it_now_and_not_as_the_receipt_does() {
    let mut harness = Harness::new();
    harness.registered.push(InstalledPackage {
        display_name: "Another Product 25.0".to_owned(),
        ..registered_package()
    });
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip"], "n\n");

    assert!(
        outcome
            .out
            .contains("by removing the Windows entry named Another Product 25.0"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.out.contains("(x64 edition)"), "{}", outcome.out);
}

#[test]
fn an_entry_gone_from_windows_is_listed_as_not_found_and_left_to_windows_settings() {
    let mut harness = Harness::new();
    // Something else is still listed, so the registry was read and simply lacks this entry.
    harness.registered.push(InstalledPackage {
        key: "Unrelated".to_owned(),
        display_name: "Unrelated".to_owned(),
        msi_product_code: None,
        ..registered_package()
    });
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip"], "y\n");

    let line = outcome
        .out
        .find("7-Zip, which will not be removed: its Windows entry was not found")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    let question = outcome
        .out
        .find("Remove 1 application?")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    assert!(line < question, "{}", outcome.out);
    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("To remove it, use Windows Settings, Installed apps."),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("publishes no command"),
        "{}",
        outcome.out
    );
}

#[test]
fn a_receipt_replaced_while_the_question_is_asked_runs_nothing() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget::default());
    let directory = harness.receipts_dir();
    write_receipt(&directory, &winget_receipt_of(&[("7-zip", "7-Zip")])).unwrap();
    let mut input = ActsWhenAsked::new("y\n", {
        let directory = directory.clone();
        move || {
            let mut other = winget_receipt_of(&[("7-zip", "7-Zip")]);
            if let Some(record) = other.entries[0].uninstall.as_mut() {
                record.method = UninstallMethod::PackageManager {
                    manager: "winget".to_owned(),
                    identifier: "Another.Package".to_owned(),
                };
            }
            write_receipt(&directory, &other).unwrap();
        }
    });

    let outcome = harness.run_reading("en", &["uninstall", "7-zip"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::ManualStep,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains(
            "7-Zip was not removed: what was recorded about it changed while the question was \
             on screen"
        ),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains(
            r#"run "winforge uninstall 7-zip" again and check what it says will be removed."#
        ),
        "{}",
        outcome.out
    );
    assert!(
        harness
            .remover
            .as_ref()
            .unwrap()
            .removals
            .lock()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn what_was_listed_as_staying_stays_when_windows_lists_it_again_before_the_answer() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    let listed = Arc::new(AtomicBool::new(false));
    harness.listed_once = Some(Arc::clone(&listed));
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();
    let mut input = ActsWhenAsked::new("y\n", move || listed.store(true, Ordering::SeqCst));

    let outcome = harness.run_reading("en", &["uninstall", "7-zip"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::ManualStep,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("7-Zip was not removed: its Windows entry was not found"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.err.contains("Could not remove"),
        "nothing may be attempted: {}",
        outcome.err
    );
}

#[test]
fn a_weak_evidence_refusal_in_json_is_by_hand_in_english_with_no_command() {
    let harness = harness_with_weak_evidence(RegistrationSeen::NotKnown);

    let outcome = harness.run_in("fr", &["--json", "uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "removals");
    let report = &payload["reports"][0];
    assert_eq!(report["status"], "by_hand", "{}", outcome.out);
    assert_eq!(
        report["message"],
        "nothing shows that its Windows entry appeared during the installation, so it may \
         belong to another application",
        "{}",
        outcome.out
    );
    assert!(report.get("command").is_none(), "{}", outcome.out);
}

#[test]
fn a_refused_removal_and_its_advice_are_said_in_french() {
    let harness = harness_with_weak_evidence(RegistrationSeen::NotKnown);

    let outcome = harness.run_in("fr", &["uninstall", "7-zip", "--yes"], "");

    assert!(
        outcome.out.contains(
            "7-Zip n'a pas été retirée : rien ne montre que son entrée Windows est apparue \
             pendant l'installation, elle appartient donc peut-être à une autre application"
        ),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains(r#"Pour la retirer, lancez "winforge uninstall 7-zip" sans --yes"#),
        "{}",
        outcome.out
    );
}

#[test]
fn an_elevated_run_leaves_a_per_account_entry_to_a_terminal_without_the_permission() {
    let mut harness = Harness::new();
    harness.registered.push(InstalledPackage {
        scope: InstallScope::User,
        ..registered_package()
    });
    let mut receipt = registered_receipt();
    if let Some(record) = receipt.entries[0].uninstall.as_mut() {
        record.scope = Some(InstallScope::User);
    }
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("it is registered for one account only"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("from a terminal opened without administrator permission"),
        "{}",
        outcome.out
    );
}

#[test]
fn a_yes_run_still_removes_through_winget_whatever_the_sweeps_saw() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget::default());
    write_receipt(
        &harness.receipts_dir(),
        &winget_receipt_of(&[("7-zip", "7-Zip")]),
    )
    .unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let removals = harness.remover.as_ref().unwrap().removals.lock().unwrap();
    assert_eq!(removals.as_slice(), ["Test.7-zip"]);
}

/// A removal of 7-Zip through a winget that finds no installed package.
fn harness_with_winget_finding_nothing() -> Harness {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget {
        exit_code: Some(-1_978_335_212),
        ..RemovingWinget::default()
    });
    write_receipt(
        &harness.receipts_dir(),
        &winget_receipt_of(&[("7-zip", "7-Zip")]),
    )
    .unwrap();
    harness
}

#[test]
fn an_elevated_removal_winget_cannot_find_is_left_to_a_person_and_not_recorded() {
    let harness = harness_with_winget_finding_nothing();

    let spoken = harness.run(&["uninstall", "7-zip", "--yes"], "");
    let outcome = harness.run(&["--json", "uninstall", "7-zip", "--yes"], "");

    assert_eq!(spoken.exit.code(), 4, "{}{}", spoken.out, spoken.err);
    assert!(
        spoken.out.contains(
            "7-Zip was not removed: this run has administrator permission, so winget was only \
             asked to remove it for the whole computer, and it could not"
        ),
        "{}",
        spoken.out
    );
    assert!(
        spoken
            .out
            .contains("from a terminal opened without administrator permission"),
        "{}",
        spoken.out
    );
    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "removals");
    assert_eq!(
        payload["reports"][0]["status"], "by_hand",
        "{}",
        outcome.out
    );
    let plan_id = PlanId::from_text("20261203T101500Z");
    let stored = read_receipt(&receipt_path(&harness.receipts_dir(), &plan_id).unwrap()).unwrap();
    assert!(stored.entry(&id("7-zip")).unwrap().removed_at.is_none());
}

#[test]
fn an_unelevated_removal_winget_cannot_find_ends_on_windows_settings() {
    let mut harness = harness_with_winget_finding_nothing();
    harness.elevated = false;

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    assert!(
        outcome.out.contains(
            "7-Zip was not removed: winget does not find it: it may have been removed since"
        ),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("To remove it, use Windows Settings, Installed apps."),
        "{}",
        outcome.out
    );
}

// ---------------------------------------------------------------------------------------
// Installing, without installing anything
// ---------------------------------------------------------------------------------------

#[test]
fn a_plan_that_needs_administrator_rights_stops_before_installing_and_says_why() {
    let mut harness = Harness::new();
    harness.elevated = false;

    let outcome = harness.run(&["install", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::NeedsElevation);
    assert!(
        outcome
            .err
            .contains("Nothing was installed: 7-Zip needs administrator permission"),
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains("Run as administrator"),
        "{}",
        outcome.err
    );
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn a_plan_that_needs_winget_is_refused_before_anything_is_downloaded_when_winget_is_absent() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(outcome.exit.code(), 6);
    assert!(
        outcome.err.contains("Nothing was downloaded"),
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains("winget is not installed"),
        "{}",
        outcome.err
    );
    assert!(outcome.err.contains("7-Zip"), "{}", outcome.err);
    assert!(installer.installs.lock().unwrap().is_empty());
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn the_missing_tool_message_speaks_french_when_asked() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let outcome = harness.run_in("fr", &["install", "7-zip", "--yes"], "");
    assert_eq!(outcome.exit, Exit::MissingTool);
    assert!(
        outcome
            .err
            .contains("Rien n'a été téléchargé : winget n'est pas installé"),
        "{}",
        outcome.err
    );
}

#[test]
fn a_plan_that_needs_winget_runs_as_before_when_winget_is_present() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--yes"], "");

    assert_ne!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        !outcome.err.contains("Nothing was downloaded"),
        "{}",
        outcome.err
    );
    assert_eq!(*installer.installs.lock().unwrap(), ["7-zip"]);
    assert_eq!(*harness.tools.asked.lock().unwrap(), [SourceKind::Winget]);
}

#[test]
fn an_install_asked_to_stop_after_the_first_entry_is_unfinished_and_names_what_is_left() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    harness.appears_after_install.extend(["7-Zip", "VLC"]);
    // The executor reads the signal once between two operations, so the first read asks.
    harness.stop = FakeStop::after_reads(0);

    let outcome = harness.run(&["--json", "install", "7-zip", "vlc", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Unfinished,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(*installer.installs.lock().unwrap(), ["vlc"]);
    let run = envelope_payload(&outcome.out, "run");
    let resume = &run["resume"];
    assert_eq!(
        resume["remaining"],
        serde_json::json!(["7-zip"]),
        "{}",
        outcome.out
    );
    assert!(run["receipt"]["finished_at"].is_null(), "{}", outcome.out);
    let notices = harness.stop.notices.lock().unwrap();
    assert_eq!(notices.len(), 1);
}

#[test]
fn a_plan_of_direct_downloads_is_not_refused_when_winget_is_absent() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget, SourceKind::Store];
    let overlay = harness.root.path().join("overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    fs::write(
        overlay.join("apps").join("direct-only-tool.toml"),
        r#"
id = "direct-only-tool"
name = "Direct Only Tool"
category = "utilities"
description = "An application that is only downloaded from its vendor"
priority = 50

[[sources]]
kind = "direct"
url = "https://example.com/direct-only-tool.exe"
expected_publisher = "Example Corporation"

[sources.resolver]
kind = "static"

[detection]
kind = "registry"
version_key = "DisplayVersion"

[detection.path]
hive = "machine_and_user"
path = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\DirectOnlyTool'
view = "both"

[install]
family = "msi"
requires_elevation = true
per_user = false
"#,
    )
    .unwrap();

    // No answer is a refusal, which stops the run before any download: the point is that
    // the run got as far as the question.
    let outcome = harness.run(
        &[
            "--catalog",
            overlay.to_str().unwrap(),
            "install",
            "direct-only-tool",
        ],
        "",
    );

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(harness.tools.asked.lock().unwrap().is_empty());
}

// ---------------------------------------------------------------------------------------
// Installing winget first
// ---------------------------------------------------------------------------------------

/// The winget identifier of the first operation of the plan for `7-zip`, which is what the
/// bootstrap check is asked about.
fn seven_zip_winget_identifier() -> String {
    let selection = select(&shipped_catalog().unwrap(), None, &["7-zip".to_owned()]).unwrap();
    let plan = plan_for(&selection, &FakeInventory::default()).unwrap();
    plan.operations
        .iter()
        .find(|operation| operation.source == SourceKind::Winget)
        .unwrap()
        .source_identifier
        .clone()
}

/// An overlay catalog with one application that winget installs and that needs no
/// administrator rights, which the shipped catalog has none of.
fn write_unprivileged_winget_overlay(root: &Path) -> PathBuf {
    let overlay = root.join("overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    fs::write(
        overlay.join("apps").join("user-winget-tool.toml"),
        r#"
id = "user-winget-tool"
name = "User Winget Tool"
category = "utilities"
description = "An application winget installs for the current user only"
priority = 50

[[sources]]
kind = "winget"
id = "Example.UserWingetTool"

[detection]
kind = "registry"
version_key = "DisplayVersion"

[detection.path]
hive = "machine_and_user"
path = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UserWingetTool'
view = "both"

[install]
family = "package_managed"
requires_elevation = false
per_user = true
"#,
    )
    .unwrap();
    overlay
}

/// An overlay catalog with one application that only the Microsoft Store provides.
fn write_store_only_overlay(root: &Path) -> PathBuf {
    let overlay = root.join("store-overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    fs::write(
        overlay.join("apps").join("user-store-tool.toml"),
        r#"
id = "user-store-tool"
name = "User Store Tool"
category = "utilities"
description = "An application only the Store provides"
priority = 50

[[sources]]
kind = "store"
product_id = "9NBLGGH4NNS1"

[detection]
kind = "registry"
version_key = "DisplayVersion"

[detection.path]
hive = "machine_and_user"
path = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UserStoreTool'
view = "both"

[install]
family = "package_managed"
requires_elevation = false
per_user = true
"#,
    )
    .unwrap();
    overlay
}

#[test]
fn the_flag_and_an_absent_winget_install_winget_then_carry_on_with_the_plan() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    // No input at all: with `--yes` the flag is the agreement, so nothing may be asked.
    let outcome = harness.run(&["install", "7-zip", "--yes", "--install-winget"], "");

    // The fake inventory never reports the application as installed afterwards, so a run
    // that got all the way through the driver ends as a failure: the exit that proves the
    // run went past the bootstrap and was carried out.
    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("the installer reported success"),
        "{}",
        outcome.out
    );
    assert_eq!(
        harness.bootstrap.calls(),
        [
            "download".to_owned(),
            "deploy".to_owned(),
            format!("verify:{}", seven_zip_winget_identifier())
        ]
    );
    assert_eq!(*installer.installs.lock().unwrap(), ["7-zip"]);
    assert!(!outcome.out.contains("now?"), "{}", outcome.out);
    assert!(
        outcome.out.contains("winget is installed and answers"),
        "{}",
        outcome.out
    );
    let directory = harness.bootstrap.directory().unwrap();
    assert!(
        !directory.exists(),
        "the artifacts of a chain that succeeded must be deleted"
    );

    // The folder is named after the plan, never the plan's own directory: deleting it on
    // success must not be able to take a resumed run's artifacts with it.
    let plan_id = fs::read_dir(harness.receipts_dir())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| !name.ends_with(".resume.json"))
        .find_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .expect("the run saved a receipt named after its plan");
    let folder = directory
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(folder.starts_with("winget-bootstrap-"), "{folder}");
    assert!(
        folder.contains(&plan_id),
        "{folder} does not hold {plan_id}"
    );
    assert_eq!(directory.parent().unwrap(), harness.bootstrap.work_root);
}

#[test]
fn a_store_only_plan_hands_the_store_identifier_to_the_check() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Store];
    let overlay = write_store_only_overlay(harness.root.path());
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(
        &[
            "--catalog",
            overlay.to_str().unwrap(),
            "install",
            "user-store-tool",
            "--yes",
            "--install-winget",
        ],
        "",
    );

    // The fake inventory never reports the application as installed afterwards, so a run
    // that got all the way through the driver ends as a failure: the exit that proves the
    // run went past the bootstrap and was carried out.
    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("the installer reported success"),
        "{}",
        outcome.out
    );
    assert_eq!(
        harness.bootstrap.calls(),
        [
            "download".to_owned(),
            "deploy".to_owned(),
            "verify:9NBLGGH4NNS1".to_owned()
        ]
    );
    assert_eq!(*installer.installs.lock().unwrap(), ["user-store-tool"]);
}

#[test]
fn without_a_known_account_the_offer_says_so() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    harness.bootstrap.account = None;

    let outcome = harness.run(&["install", "7-zip", "--install-winget"], "y\nn\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("for an account WinForge could not read"),
        "{}",
        outcome.out
    );
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn when_the_plan_and_the_bootstrap_both_need_elevation_the_remedy_is_said_once() {
    let mut harness = Harness::new();
    harness.elevated = false;
    harness.tools.absent = vec![SourceKind::Winget];

    let outcome = harness.run(&["install", "7-zip", "--install-winget"], "");

    assert_eq!(
        outcome.exit,
        Exit::NeedsElevation,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .err
            .contains("Nothing was downloaded: installing winget needs administrator permission"),
        "{}",
        outcome.err
    );
    assert_eq!(
        outcome.err.matches("Run as administrator").count(),
        1,
        "{}",
        outcome.err
    );
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn the_flag_changes_nothing_when_winget_is_present() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--yes", "--install-winget"], "");

    assert_ne!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(harness.bootstrap.calls().is_empty());
    assert_eq!(*installer.installs.lock().unwrap(), ["7-zip"]);
    assert!(
        !outcome.out.contains("winget is installed"),
        "{}",
        outcome.out
    );
}

#[test]
fn the_flag_with_winget_present_does_not_ask_for_administrator_rights_it_does_not_need() {
    let mut harness = Harness::new();
    harness.elevated = false;
    let overlay = write_unprivileged_winget_overlay(harness.root.path());
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(
        &[
            "--catalog",
            overlay.to_str().unwrap(),
            "install",
            "user-winget-tool",
            "--yes",
            "--install-winget",
        ],
        "",
    );

    assert_ne!(
        outcome.exit,
        Exit::NeedsElevation,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn without_the_flag_the_refusal_names_it_and_exits_six() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];

    let outcome = harness.run(&["install", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::MissingTool);
    assert_eq!(outcome.exit.code(), 6);
    assert!(outcome.err.contains("--install-winget"), "{}", outcome.err);
    assert!(
        outcome.err.contains("Nothing was downloaded"),
        "{}",
        outcome.err
    );
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn the_refusal_that_names_the_flag_speaks_french_when_asked() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];

    let outcome = harness.run_in("fr", &["install", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::MissingTool);
    assert!(outcome.err.contains("--install-winget"), "{}", outcome.err);
    assert!(
        outcome.err.contains("WinForge l'installera d'abord"),
        "{}",
        outcome.err
    );
}

#[test]
fn a_command_without_the_flag_never_names_it_when_winget_is_absent() {
    // `resume` reaches the same refusal and has no such flag: its wording must not point at one.
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T101500Z", "2026-12-03T10:15:00Z", &["7-zip"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.err.contains("--install-winget"), "{}", outcome.err);
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn without_yes_the_offer_is_a_second_question_that_names_size_hosts_and_account() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--install-winget"], "y\ny\n");

    assert_ne!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("Install 1 application now?"),
        "{}",
        outcome.out
    );
    assert!(outcome.out.contains("about 328 MB"), "{}", outcome.out);
    assert!(outcome.out.contains("aka.ms"), "{}", outcome.out);
    assert!(outcome.out.contains(r"LAB\operator"), "{}", outcome.out);
    assert_eq!(harness.bootstrap.calls().len(), 3);
    assert_eq!(*installer.installs.lock().unwrap(), ["7-zip"]);
}

#[test]
fn a_declined_offer_stops_the_run_like_a_declined_plan() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--install-winget"], "y\nn\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(outcome.exit.code(), 5);
    assert!(
        outcome.out.contains("winget was not installed"),
        "{}",
        outcome.out
    );
    assert!(harness.bootstrap.calls().is_empty());
    assert!(installer.installs.lock().unwrap().is_empty());
    // The run lock is taken before the bootstrap, so the folder exists, holding the lock file
    // and nothing else: no receipt and no resume state.
    let left: Vec<_> = fs::read_dir(harness.receipts_dir())
        .map(|entries| entries.map(|entry| entry.unwrap().file_name()).collect())
        .unwrap_or_default();
    assert!(
        left.iter().all(|name| name == "run.lock"),
        "declining must write nothing but the lock: {left:?}"
    );
}

#[test]
fn no_answer_to_the_offer_is_a_refusal() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];

    // The plan question gets its yes and the offer reads end of file.
    let outcome = harness.run(&["install", "7-zip", "--install-winget"], "y\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn the_offer_speaks_french_when_asked() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];

    let outcome = harness.run_in("fr", &["install", "7-zip", "--install-winget"], "o\nn\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("WinForge peut télécharger environ 328 Mo"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains(r"pour le compte LAB\operator"),
        "{}",
        outcome.out
    );
}

#[test]
fn with_the_flag_the_elevation_the_bootstrap_needs_is_announced_before_any_question() {
    let mut harness = Harness::new();
    harness.elevated = false;
    harness.tools.absent = vec![SourceKind::Winget];
    let overlay = write_unprivileged_winget_overlay(harness.root.path());
    let catalog = overlay.to_str().unwrap();

    // The plan itself needs no administrator rights: only the bootstrap does.
    let flagged = harness.run(
        &[
            "--catalog",
            catalog,
            "install",
            "user-winget-tool",
            "--install-winget",
        ],
        "",
    );
    assert_eq!(
        flagged.exit,
        Exit::NeedsElevation,
        "{}{}",
        flagged.out,
        flagged.err
    );
    assert!(
        flagged
            .err
            .contains("installing winget needs administrator permission"),
        "{}",
        flagged.err
    );
    assert!(!flagged.out.contains("now?"), "{}", flagged.out);
    assert!(harness.bootstrap.calls().is_empty());

    // Without the flag nothing changed: the same plan on the same computer is still refused
    // for the missing tool, because it needs no elevation of its own.
    let plain = harness.run(
        &["--catalog", catalog, "install", "user-winget-tool", "--yes"],
        "",
    );
    assert_eq!(plain.exit, Exit::MissingTool, "{}{}", plain.out, plain.err);
}

#[test]
fn a_failed_download_ends_as_a_missing_tool_and_keeps_the_folder() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    harness.bootstrap.fails_at = Some(BootstrapFailsAt::Download);
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--yes", "--install-winget"], "");

    assert_eq!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .err
            .contains("downloading source2.msix failed (the server answered HTTP 404)"),
        "{}",
        outcome.err
    );
    assert_eq!(harness.bootstrap.calls(), ["download".to_owned()]);
    assert!(installer.installs.lock().unwrap().is_empty());
    let directory = harness.bootstrap.directory().unwrap();
    assert!(directory.exists(), "the folder of a failed chain is kept");
    assert!(
        outcome.err.contains(&directory.display().to_string()),
        "{}",
        outcome.err
    );
}

#[test]
fn a_failed_deployment_names_the_step_and_its_code() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    harness.bootstrap.fails_at = Some(BootstrapFailsAt::Deploy);

    let outcome = harness.run(&["install", "7-zip", "--yes", "--install-winget"], "");

    assert_eq!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.err.contains(
            "installing Microsoft.DesktopAppInstaller.msixbundle failed (error 0x80073D19)"
        ),
        "{}",
        outcome.err
    );
    assert_eq!(
        harness.bootstrap.calls(),
        ["download".to_owned(), "deploy".to_owned()]
    );
}

#[test]
fn a_winget_that_does_not_answer_after_the_deployment_is_a_failure() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    harness.bootstrap.fails_at = Some(BootstrapFailsAt::Check);
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());

    let outcome = harness.run(&["install", "7-zip", "--yes", "--install-winget"], "");

    assert_eq!(
        outcome.exit,
        Exit::MissingTool,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .err
            .contains("winget was installed but does not answer (exit code 7)"),
        "{}",
        outcome.err
    );
    assert!(installer.installs.lock().unwrap().is_empty());
}

#[test]
fn a_dry_run_with_the_flag_bootstraps_nothing() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];

    let outcome = harness.run(&["install", "7-zip", "--install-winget", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success);
    assert!(harness.bootstrap.calls().is_empty());
}

#[test]
fn a_dry_run_shows_the_plan_and_stops_without_asking() {
    let mut harness = Harness::new();
    harness.elevated = false;
    let outcome = harness.run(&["install", "7-zip", "--dry-run"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(outcome.out.contains("7-Zip"), "{}", outcome.out);
    assert!(!outcome.out.contains("now?"), "{}", outcome.out);
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn no_answer_is_a_refusal() {
    let harness = Harness::new();
    let outcome = harness.run(&["install", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Declined);
    assert!(!harness.receipts_dir().exists());
}

// ---------------------------------------------------------------------------------------
// Receipts and removal
// ---------------------------------------------------------------------------------------

#[test]
fn a_receipt_shows_the_command_for_what_cannot_be_removed_silently_and_never_runs_it() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();

    let list = harness.run(&["receipts"], "");
    assert_eq!(list.exit, Exit::Success);
    assert!(list.out.contains("20261203T101500Z"), "{}", list.out);

    let show = harness.run(&["receipts", "show", "20261203T101500Z"], "");
    assert_eq!(show.exit, Exit::Success, "{}", show.err);
    assert!(
        show.out.contains("7-Zip (7-zip): installed (version 24.8)"),
        "{}",
        show.out
    );
    assert!(
        show.out.contains("run this command yourself"),
        "{}",
        show.out
    );
    assert!(show.out.contains(MANUAL_COMMAND), "{}", show.out);

    let json = harness.run(&["--json", "receipts", "show", "20261203T101500Z"], "");
    let receipt: Receipt = serde_json::from_value(envelope_payload(&json.out, "receipt")).unwrap();
    assert_eq!(receipt, manual_receipt_with_times(&receipt));
}

/// The receipt the test wrote, with the moments the file holds, so that the comparison is
/// about everything else.
fn manual_receipt_with_times(read: &Receipt) -> Receipt {
    let mut expected = manual_receipt();
    expected.started_at = read.started_at;
    expected.finished_at = read.finished_at;
    for (entry, read_entry) in expected.entries.iter_mut().zip(&read.entries) {
        entry.started_at = read_entry.started_at;
    }
    expected
}

#[test]
fn an_unknown_receipt_is_an_error_and_a_path_is_not_an_identifier() {
    let harness = Harness::new();
    let missing = harness.run(&["receipts", "show", "20990101T000000Z"], "");
    assert_eq!(missing.exit, Exit::Failure);
    assert!(
        missing.err.contains("There is no receipt"),
        "{}",
        missing.err
    );
    let escaping = harness.run(&["receipts", "show", "..\\..\\secret"], "");
    assert_eq!(escaping.exit, Exit::Failure);
}

#[test]
fn uninstalling_what_needs_a_window_prints_the_command_and_runs_nothing() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::ManualStep,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.out.contains("was not removed"), "{}", outcome.out);
    assert!(outcome.out.contains(MANUAL_COMMAND), "{}", outcome.out);
}

/// A receipt of installs that can only be removed by hand, one entry per application, so that
/// a removal reaches `remove_entry` for each without any driver running.
fn manual_receipt_of(applications: &[(&str, &str)]) -> Receipt {
    let mut receipt = manual_receipt();
    let template = receipt.entries[0].clone();
    receipt.entries = applications
        .iter()
        .map(|(app_id, app_name)| ReceiptEntry {
            app_id: id(app_id),
            app_name: (*app_name).to_owned(),
            ..template.clone()
        })
        .collect();
    receipt
}

const THREE_APPLICATIONS: [(&str, &str); 3] = [("7-zip", "7-Zip"), ("vlc", "VLC"), ("git", "Git")];

#[test]
fn a_removal_asked_to_stop_after_the_first_entry_attempts_one_and_names_the_rest() {
    let mut harness = Harness::new();
    harness.stop = FakeStop::after_reads(1);
    write_receipt(
        &harness.receipts_dir(),
        &manual_receipt_of(&THREE_APPLICATIONS),
    )
    .unwrap();

    let outcome = harness.run(&["--json", "uninstall", "7-zip", "vlc", "git", "--yes"], "");

    // The narration goes to the error stream under `--json`.
    assert!(
        outcome.err.contains("[1/3] Removing 7-Zip..."),
        "{}",
        outcome.err
    );
    assert!(!outcome.err.contains("Removing VLC"), "{}", outcome.err);
    assert!(!outcome.err.contains("Removing Git"), "{}", outcome.err);
    assert!(
        outcome
            .err
            .contains("2 applications were not attempted: VLC, Git."),
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains(r#"run "winforge uninstall vlc git""#),
        "{}",
        outcome.err
    );
    let payload = envelope_payload(&outcome.out, "removals");
    let reports = payload["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 1, "{}", outcome.out);
    assert_eq!(reports[0]["app_id"], "7-zip");
    assert_eq!(
        payload["not_attempted"],
        serde_json::json!(["vlc", "git"]),
        "{}",
        outcome.out
    );
    assert_eq!(outcome.exit, Exit::Unfinished);
    assert_eq!(harness.stop.reads.load(Ordering::SeqCst), 2);
    // The sentence a first Ctrl+C prints is the removal's own, not the installation's.
    let notices = harness.stop.notices.lock().unwrap();
    assert_eq!(notices.len(), 1);
    assert!(
        notices[0].starts_with("Stop requested. The removal in progress will finish"),
        "{}",
        notices[0]
    );
}

#[test]
fn a_failed_removal_is_not_masked_by_the_entries_a_stop_left_unattempted() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget {
        failing: true,
        ..RemovingWinget::default()
    });
    harness.stop = FakeStop::after_reads(1);
    write_receipt(
        &harness.receipts_dir(),
        &winget_receipt_of(&[("7-zip", "7-Zip"), ("vlc", "VLC")]),
    )
    .unwrap();

    let outcome = harness.run(&["--json", "uninstall", "7-zip", "vlc", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let payload = envelope_payload(&outcome.out, "removals");
    assert_eq!(payload["reports"][0]["status"], "failed", "{}", outcome.out);
    assert_eq!(
        payload["not_attempted"],
        serde_json::json!(["vlc"]),
        "{}",
        outcome.out
    );
}

/// A receipt of installs removed through winget, one entry per application, so that a removal
/// really succeeds through the removing driver and the receipt has to be stamped.
fn winget_receipt_of(applications: &[(&str, &str)]) -> Receipt {
    let mut receipt = manual_receipt_of(applications);
    for entry in &mut receipt.entries {
        entry.uninstall = Some(UninstallRecord {
            method: UninstallMethod::PackageManager {
                manager: "winget".to_owned(),
                identifier: format!("Test.{}", entry.app_id),
            },
            registered_as: None,
            uninstall_string: None,
            scope: None,
            install_location: None,
            registry_key: None,
            registry_view: None,
            registration: RegistrationSeen::NotKnown,
            upgrade_code: None,
        });
    }
    receipt
}

#[test]
fn a_stop_after_a_real_removal_leaves_that_entry_stamped_and_the_skipped_one_unstamped() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget::default());
    harness.stop = FakeStop::after_reads(1);
    let plan_id = PlanId::from_text("20261203T101500Z");
    write_receipt(
        &harness.receipts_dir(),
        &winget_receipt_of(&[("7-zip", "7-Zip"), ("vlc", "VLC")]),
    )
    .unwrap();

    let outcome = harness.run(&["--json", "uninstall", "7-zip", "vlc", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Unfinished,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(
        envelope_payload(&outcome.out, "removals")["not_attempted"],
        serde_json::json!(["vlc"]),
        "{}",
        outcome.out
    );
    let removals = harness.remover.as_ref().unwrap().removals.lock().unwrap();
    assert_eq!(removals.as_slice(), ["Test.7-zip"]);
    // The stop was read before the first entry and again before the second, which it refused.
    assert_eq!(harness.stop.reads.load(Ordering::SeqCst), 2);
    let stored = read_receipt(&receipt_path(&harness.receipts_dir(), &plan_id).unwrap()).unwrap();
    assert!(
        stored.entry(&id("7-zip")).unwrap().removed_at.is_some(),
        "the removed application must be written down"
    );
    assert!(
        stored.entry(&id("vlc")).unwrap().removed_at.is_none(),
        "the skipped application must not be"
    );
}

#[test]
fn a_removal_whose_signal_never_asks_removes_every_entry() {
    let harness = Harness::new();
    write_receipt(
        &harness.receipts_dir(),
        &manual_receipt_of(&THREE_APPLICATIONS),
    )
    .unwrap();

    let outcome = harness.run(&["--json", "uninstall", "7-zip", "vlc", "git", "--yes"], "");

    for line in [
        "[1/3] Removing 7-Zip...",
        "[2/3] Removing VLC...",
        "[3/3] Removing Git...",
    ] {
        assert!(outcome.err.contains(line), "{line}: {}", outcome.err);
    }
    assert!(!outcome.err.contains("not attempted"), "{}", outcome.err);
    let reports = envelope_payload(&outcome.out, "removals");
    assert_eq!(
        reports["reports"].as_array().unwrap().len(),
        3,
        "{}",
        outcome.out
    );
    assert!(reports.get("not_attempted").is_none(), "{}", outcome.out);
    assert_eq!(outcome.exit, Exit::ManualStep);
}

#[test]
fn a_stop_already_asked_before_the_first_entry_attempts_none_and_names_them_all() {
    let mut harness = Harness::new();
    harness.stop = FakeStop::after_reads(0);
    write_receipt(
        &harness.receipts_dir(),
        &manual_receipt_of(&THREE_APPLICATIONS),
    )
    .unwrap();

    let outcome = harness.run(&["--json", "uninstall", "7-zip", "vlc", "git", "--yes"], "");

    assert!(!outcome.err.contains("Removing"), "{}", outcome.err);
    assert!(
        outcome
            .err
            .contains("3 applications were not attempted: 7-Zip, VLC, Git."),
        "{}",
        outcome.err
    );
    let reports = envelope_payload(&outcome.out, "removals");
    assert!(
        reports["reports"].as_array().unwrap().is_empty(),
        "{}",
        outcome.out
    );
    assert_eq!(
        reports["not_attempted"],
        serde_json::json!(["7-zip", "vlc", "git"]),
        "{}",
        outcome.out
    );
    assert_eq!(outcome.exit, Exit::Unfinished);
}

#[test]
fn the_stop_signal_is_armed_after_the_question_so_a_declined_removal_never_arms_it() {
    let mut harness = Harness::new();
    harness.stop = FakeStop::after_reads(0);
    write_receipt(
        &harness.receipts_dir(),
        &manual_receipt_of(&THREE_APPLICATIONS),
    )
    .unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "vlc", "git"], "n\n");

    assert_eq!(outcome.exit, Exit::Declined);
    assert_eq!(harness.stop.armed.load(Ordering::SeqCst), 0);
    assert_eq!(harness.stop.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn uninstalling_what_was_never_installed_here_is_refused_by_name() {
    let harness = Harness::new();
    let outcome = harness.run(&["uninstall", "vlc", "--yes"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.err.contains("vlc"), "{}", outcome.err);
}

#[test]
fn a_failed_entry_is_not_something_to_remove() {
    let harness = Harness::new();
    let mut receipt = manual_receipt();
    receipt.entries[0].outcome = OperationOutcome::Failed {
        class: ExitClass::Failed,
        exit_code: Some(1),
        detail: "boom".to_owned(),
        cause: winforge_core::plan::FailureCause::NotInCatalog,
    };
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();
    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");
    assert_eq!(outcome.exit, Exit::Failure);
}

// ---------------------------------------------------------------------------------------
// Queries
// ---------------------------------------------------------------------------------------

#[test]
fn status_in_json_parses_back_and_names_an_unknown_application() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    let outcome = harness.run(&["--json", "status", "7-zip", "vlc", "nothing-like-it"], "");
    assert_eq!(outcome.exit, Exit::Success);
    let entries: Vec<StatusEntry> =
        serde_json::from_value(envelope_payload(&outcome.out, "status")).unwrap();
    assert_eq!(entries.len(), 3);
    assert!(
        entries[0]
            .detection
            .as_ref()
            .is_some_and(DetectionOutcome::is_present)
    );
    assert_eq!(entries[1].detection, Some(DetectionOutcome::Absent));
    assert_eq!(entries[2].detection, None);
    assert_eq!(entries[2].name, None);
}

/// An inventory whose every lookup fails, and which types that failure itself.
struct FailingInventory;

impl Inventory for FailingInventory {
    type Error = std::io::Error;

    fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn failure(_error: &Self::Error) -> DetectionFailure {
        DetectionFailure::MissingEnvironment {
            variable: "ProgramData".to_owned(),
        }
    }
}

#[test]
fn a_failed_lookup_in_status_is_typed_by_the_inventory_that_reported_it() {
    let harness = Harness::new();
    let args: Vec<OsString> = ["winforge", "--json", "status", "7-zip"]
        .iter()
        .map(OsString::from)
        .collect();
    let services = Services {
        inventory: FailingInventory,
        drivers: DriverSet::new(),
        updates: Box::new(NoUpdateSource),
        tools: Box::new(FakeTools::default()),
        bootstrap: Box::new(FakeBootstrap::new(
            harness.root.path().join("bootstrap-work"),
        )),
        registry: Box::new(FakeRegistry::default()),
        elevated: true,
        executable_dir: None,
        locations: harness.locations(),
        stop: Box::new(FakeStop::never()),
        interactive: false,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut input = Cursor::new(Vec::new());

    let exit = winforge_cli::run(&args, services, &mut out, &mut err, &mut input);

    assert_eq!(exit, Exit::Success, "{}", String::from_utf8_lossy(&err));
    let entries: Vec<StatusEntry> =
        serde_json::from_value(envelope_payload(&String::from_utf8_lossy(&out), "status")).unwrap();
    let [entry] = entries.as_slice() else {
        panic!("expected one entry");
    };
    assert_eq!(
        entry.detection,
        Some(DetectionOutcome::Failed {
            reason: DetectionFailure::MissingEnvironment {
                variable: "ProgramData".to_owned()
            }
        })
    );
}

fn winget_offer(installed: &str, available: &str) -> Offer {
    Offer {
        installed: Version::parse(installed),
        available: Version::parse(available),
        from_winget_source: true,
    }
}

fn harness_offering_7zip() -> Harness {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    harness.updates = Some(FakeUpdates(Ok(
        Offers::default().with_offer("7zip.7zip", winget_offer("26.01", "26.06"))
    )));
    harness
}

#[test]
fn status_without_the_flag_prints_no_update_field_and_asks_nobody() {
    let harness = harness_offering_7zip();
    let json = harness.run(&["--json", "status", "7-zip"], "");
    assert!(!json.out.contains("winget"), "{}", json.out);
    assert!(!json.out.contains("update"), "{}", json.out);
    assert!(json.err.is_empty(), "{}", json.err);
    let text = harness.run(&["status", "7-zip"], "");
    assert!(!text.out.contains("winget"), "{}", text.out);
}

#[test]
fn status_updates_in_json_carries_winget_versions_and_the_outcome() {
    let harness = harness_offering_7zip();
    let outcome = harness.run(&["--json", "status", "--updates", "7-zip", "vlc"], "");
    assert_eq!(outcome.exit, Exit::Success);
    let entries: Vec<StatusEntry> =
        serde_json::from_value(envelope_payload(&outcome.out, "status")).unwrap();
    assert_eq!(entries[0].winget_installed.as_deref(), Some("26.01"));
    assert_eq!(entries[0].winget_available.as_deref(), Some("26.06"));
    assert!(matches!(
        entries[0].update,
        Some(UpdateOutcome::WingetOffersNewer { .. })
    ));
    assert_eq!(entries[1].update, Some(UpdateOutcome::NotListed));
    assert_eq!(entries[1].winget_installed, None);
    // The narration goes to the error stream in this mode, so the object stands alone.
    assert!(outcome.err.contains("twenty seconds"), "{}", outcome.err);
}

#[test]
fn status_updates_attributes_the_offer_and_keeps_our_version_out_of_it() {
    let harness = harness_offering_7zip();
    let outcome = harness.run(&["status", "--updates", "7-zip", "vlc"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome.out.contains("winget offers 26.06"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("not listed by winget"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("winget offers a newer version for 1 application."),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("1 application could not be checked against winget."),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("->"), "{}", outcome.out);
    assert!(!outcome.out.contains("up to date"), "{}", outcome.out);
    let quiet = harness.run(&["--quiet", "status", "--updates", "7-zip"], "");
    assert!(!quiet.out.contains("twenty seconds"), "{}", quiet.out);
}

#[test]
fn status_updates_speaks_french_when_asked() {
    let harness = harness_offering_7zip();
    let outcome = harness.run_in("fr", &["status", "--updates", "7-zip"], "");
    assert!(
        outcome.out.contains("winget propose 26.06"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("environ vingt secondes"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("à jour"), "{}", outcome.out);
}

#[test]
fn a_catalog_entry_that_prefers_another_source_is_not_answered_from_winget() {
    let mut harness = harness_offering_7zip();
    harness.updates = Some(FakeUpdates(Ok(
        Offers::default().with_offer("Chocolatey.Chocolatey", winget_offer("2.6.0.0", "2.7.5.0"))
    )));
    let outcome = harness.run(&["status", "--updates", "chocolatey"], "");
    assert!(
        outcome
            .out
            .contains("updated through Chocolatey, not checked"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("2.7.5.0"), "{}", outcome.out);
}

#[test]
fn a_check_that_cannot_run_is_explained_once_and_every_row_says_not_checked() {
    let mut harness = Harness::new();
    harness.updates = Some(FakeUpdates(Err(UpdateCheckError::WingetMissing)));
    let outcome = harness.run(&["status", "--updates", "7-zip", "vlc"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert_eq!(
        outcome.err.matches("winget is not installed").count(),
        1,
        "{}",
        outcome.err
    );
    assert_eq!(
        outcome.out.matches("not checked").count(),
        2,
        "{}",
        outcome.out
    );
    let json = harness.run(&["--json", "status", "--updates", "7-zip"], "");
    let entries: Vec<StatusEntry> =
        serde_json::from_value(envelope_payload(&json.out, "status")).unwrap();
    assert_eq!(entries[0].update_check_failed, Some(true));
    assert_eq!(entries[0].update, None);
}

// ---------------------------------------------------------------------------------------
// update
// ---------------------------------------------------------------------------------------

#[test]
fn update_dry_run_names_both_of_winget_versions_and_runs_nothing() {
    let harness = harness_offering_7zip();
    let outcome = harness.run(&["update", "--dry-run", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome
            .out
            .contains("winget sees 26.01 installed and offers 26.06"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("winget offers a newer version for 1 application"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("not implemented"), "{}", outcome.out);
    // Nothing of the install vocabulary: this plan installs nothing.
    assert!(!outcome.out.contains("to install"), "{}", outcome.out);
    assert!(!outcome.out.contains("To install"), "{}", outcome.out);
    assert!(!outcome.out.contains("not an answer"), "{}", outcome.out);
    // The exact assertion behind "update cannot install": there was something to do, and
    // nothing was started, so the receipts folder was never even created.
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn update_with_nothing_offered_says_so_and_succeeds() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    harness.updates = Some(FakeUpdates(Ok(Offers::default())));
    let outcome = harness.run(&["update", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome
            .out
            .contains("winget offers no newer version for any selected application."),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("winget did not list it"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("not an answer"), "{}", outcome.out);
}

#[test]
fn update_with_a_failed_check_fails_and_says_it_is_not_an_answer() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    harness.updates = Some(FakeUpdates(Err(UpdateCheckError::WingetMissing)));
    let outcome = harness.run(&["update", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(
        outcome.out.contains(
            "The update check gave no answer, so what follows is not an answer about whether \
             anything is up to date."
        ),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("no newer version"), "{}", outcome.out);
    assert!(
        outcome
            .out
            .contains("the update check gave no answer, so nothing is known about it"),
        "{}",
        outcome.out
    );
    assert_eq!(
        outcome.err.matches("winget is not installed").count(),
        1,
        "{}",
        outcome.err
    );

    let json = harness.run(&["--json", "update", "7-zip"], "");
    assert_eq!(json.exit, Exit::Failure);
    let plan: Plan = serde_json::from_value(envelope_payload(&json.out, "plan")).unwrap();
    assert!(plan.operations.is_empty());
    assert_eq!(plan.skipped.len(), 1);
    assert_eq!(
        plan.skipped[0].reason,
        SkipReason::NoUpdateOffered {
            reason: UpdateGap::CheckFailed
        }
    );
}

#[test]
fn update_never_turns_an_absent_application_into_an_install() {
    // Detection answers absent and winget lists nothing for it: skipped as not installed.
    let mut harness = Harness::new();
    harness.updates = Some(FakeUpdates(Ok(Offers::default())));
    let outcome = harness.run(&["update", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome
            .out
            .contains("not installed, so there is nothing to update"),
        "{}",
        outcome.out
    );
    let json = harness.run(&["--json", "update", "7-zip"], "");
    let plan: Plan = serde_json::from_value(envelope_payload(&json.out, "plan")).unwrap();
    assert!(plan.operations.is_empty(), "{}", json.out);
    assert_eq!(plan.skipped[0].reason, SkipReason::NotInstalled);
}

#[test]
fn update_reports_a_disagreement_about_presence_instead_of_settling_it() {
    // Winget sees 7-Zip installed with a newer version on offer while this program's
    // detection answers absent. No install, and not a bare "not installed" either.
    let mut harness = Harness::new();
    harness.updates = Some(FakeUpdates(Ok(
        Offers::default().with_offer("7zip.7zip", winget_offer("26.01", "26.06"))
    )));
    let outcome = harness.run(&["update", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome.out.contains(
            "this program does not find it, but winget sees 26.01 installed and offers 26.06. \
             The two disagree: that is reported here and not settled, and nothing is planned \
             for it"
        ),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("nothing to update"),
        "{}",
        outcome.out
    );
    // winget did offer a newer version, so "no newer version" would deny the line above.
    assert!(!outcome.out.contains("no newer version"), "{}", outcome.out);
    assert!(!harness.receipts_dir().exists());
    let json = harness.run(&["--json", "update", "7-zip"], "");
    let plan: Plan = serde_json::from_value(envelope_payload(&json.out, "plan")).unwrap();
    assert!(plan.operations.is_empty(), "{}", json.out);
    assert_eq!(
        plan.skipped[0].reason,
        SkipReason::PresenceDisputed {
            offered: OfferedUpdate {
                installed: Version::parse("26.01"),
                available: Version::parse("26.06"),
            }
        }
    );
}

#[test]
fn update_says_when_an_application_has_no_winget_source() {
    let mut harness = Harness::new();
    harness.present.insert("NoWingetTool");
    harness.updates = Some(FakeUpdates(Ok(Offers::default())));
    let overlay = harness.root.path().join("overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    fs::write(
        overlay.join("apps").join("no-winget-tool.toml"),
        r#"
id = "no-winget-tool"
name = "No Winget Tool"
category = "utilities"
description = "An application that declares no winget source"
priority = 50

[[sources]]
kind = "chocolatey"
package = "nowingettool"

[detection]
kind = "registry"
version_key = "DisplayVersion"

[detection.path]
hive = "machine_and_user"
path = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\NoWingetTool'
view = "both"

[install]
family = "package_managed"
requires_elevation = true
per_user = false
"#,
    )
    .unwrap();
    let outcome = harness.run(
        &[
            "--catalog",
            overlay.to_str().unwrap(),
            "update",
            "no-winget-tool",
        ],
        "",
    );
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("it declares no winget source"),
        "{}",
        outcome.out
    );
    // winget was never asked, so the report must not claim anything about what it offers.
    assert!(
        outcome.out.contains("winget was not asked"),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("no newer version"), "{}", outcome.out);
}

#[test]
fn update_in_json_is_the_plan_with_its_kind_and_winget_pair() {
    let harness = harness_offering_7zip();
    let outcome = harness.run(&["--json", "update", "--dry-run", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome.out.contains("\"kind\": \"update\""),
        "{}",
        outcome.out
    );
    let plan: Plan = serde_json::from_value(envelope_payload(&outcome.out, "plan")).unwrap();
    let [operation] = plan.operations.as_slice() else {
        panic!("expected one operation: {}", outcome.out);
    };
    assert_eq!(operation.kind, OperationKind::Update);
    assert_eq!(operation.source, SourceKind::Winget);
    assert_eq!(
        operation.offered,
        Some(OfferedUpdate {
            installed: Version::parse("26.01"),
            available: Version::parse("26.06"),
        })
    );
    // The text report is not printed in this mode.
    assert!(!outcome.out.contains("not implemented"), "{}", outcome.out);
}

/// The decision these replace was that `update` takes neither flag, because carrying out an
/// update was not implemented. The new decision: `--dry-run` shows the plan and runs nothing,
/// and the receipts folder, which a run creates, is never even made.
#[test]
fn update_dry_run_runs_nothing_even_when_a_winget_is_there_to_run_it() {
    let mut harness = harness_offering_7zip();
    let winget = harness.with_winget(Some("26.06"));

    let outcome = harness.run(&["update", "--dry-run", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(outcome.out.contains("1 update planned"), "{}", outcome.out);
    assert!(winget.upgrades.lock().unwrap().is_empty());
    assert!(!harness.receipts_dir().exists());
}

/// What an update run must never say, whichever way it ends: the installation vocabulary.
const INSTALL_WORDS: [&str; 4] = [
    "Installing",
    "was installed",
    "to install",
    "finish installing",
];
const INSTALL_WORDS_FR: [&str; 3] = ["Installation de", "n'a pas été installé", "l'installation"];

fn assert_no_install_vocabulary(outcome: &Outcome, words: &[&str], what: &str) {
    for word in words {
        assert!(
            !outcome.out.contains(word) && !outcome.err.contains(word),
            "{what}: the update run said {word:?}:\n{}\n{}",
            outcome.out,
            outcome.err
        );
    }
}

#[test]
fn an_update_run_never_prints_the_install_vocabulary_whichever_way_it_ends() {
    let mut harness = harness_offering_7zip();
    let winget = harness.with_winget(Some("26.06"));

    let finished = harness.run(&["update", "--yes", "7-zip"], "");
    assert_eq!(finished.exit, Exit::Success, "{}", finished.err);
    assert_eq!(winget.upgrades.lock().unwrap().as_slice(), ["7-zip"]);
    assert!(
        finished.out.contains("Updating 7-Zip..."),
        "{}",
        finished.out
    );
    assert_no_install_vocabulary(&finished, &INSTALL_WORDS, "finished");

    let declined = harness.run(&["update", "7-zip"], "n\n");
    assert_eq!(declined.exit, Exit::Declined);
    assert_no_install_vocabulary(&declined, &INSTALL_WORDS, "declined");

    let mut restarting = harness_offering_7zip();
    restarting.with_winget_class(Some("26.06"), ExitClass::RebootRequired);
    let pending = restarting.run(&["update", "--yes", "7-zip"], "");
    assert!(
        pending
            .out
            .contains("Restart the computer to finish updating."),
        "{}",
        pending.out
    );
    assert_no_install_vocabulary(&pending, &INSTALL_WORDS, "restart pending");

    let in_french = harness.run_in("fr", &["update", "--yes", "7-zip"], "");
    assert!(
        in_french.out.contains("Mise à jour de 7-Zip..."),
        "{}",
        in_french.out
    );
    assert_no_install_vocabulary(&in_french, &INSTALL_WORDS_FR, "french");
}

/// The identifier of the one receipt a harness holds, read from the file name.
fn only_receipt_id(harness: &Harness) -> String {
    let names: Vec<String> = fs::read_dir(harness.receipts_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
                && !name.contains(".resume.")
        })
        .collect();
    let [name] = names.as_slice() else {
        panic!("expected exactly one receipt, found {names:?}");
    };
    name.trim_end_matches(".json").to_owned()
}

/// The receipt printer is part of the same guard as the live run: it reads a receipt from an
/// update run, and used to say "finish installing" and to count only succeeded and failed.
/// This reuses `INSTALL_WORDS`, so a word added there is covered here too.
#[test]
fn the_receipts_of_an_update_run_never_print_the_install_vocabulary_and_count_the_unverified() {
    struct Ending {
        name: &'static str,
        prepare: fn(&mut Harness),
        counts: &'static str,
        counts_fr: &'static str,
    }
    let endings = [
        Ending {
            name: "updated",
            prepare: |harness| {
                harness.with_winget(Some("26.06"));
            },
            counts: "1 updated, 0 not verified, 0 failed",
            counts_fr: "1 mise à jour effectuée, 0 non vérifiées, 0 en échec",
        },
        Ending {
            name: "unverified",
            prepare: |harness| {
                harness.before = None;
                harness.with_winget(None);
            },
            counts: "0 updated, 1 not verified, 0 failed",
            counts_fr: "0 mises à jour effectuées, 1 non vérifiée, 0 en échec",
        },
        Ending {
            name: "pending restart",
            prepare: |harness| {
                harness.with_winget_class(Some("24.8"), ExitClass::RebootRequired);
            },
            counts: "1 updated, 0 not verified, 0 failed",
            counts_fr: "1 mise à jour effectuée, 0 non vérifiées, 0 en échec",
        },
        Ending {
            name: "failed",
            prepare: |harness| {
                harness.with_winget_class(Some("24.8"), ExitClass::Failed);
            },
            counts: "0 updated, 0 not verified, 1 failed",
            counts_fr: "0 mises à jour effectuées, 0 non vérifiées, 1 en échec",
        },
        Ending {
            name: "vanished",
            prepare: |harness| {
                harness.with_winget_vanishing();
            },
            counts: "0 updated, 0 not verified, 1 failed",
            counts_fr: "0 mises à jour effectuées, 0 non vérifiées, 1 en échec",
        },
    ];

    for ending in endings {
        let mut harness = harness_offering_7zip();
        (ending.prepare)(&mut harness);
        let run = harness.run(&["update", "--yes", "7-zip"], "");
        let id = only_receipt_id(&harness);
        assert!(
            !run.out.is_empty(),
            "{}: the run printed nothing",
            ending.name
        );

        for (language, words, counts) in [
            ("en", &INSTALL_WORDS[..], ending.counts),
            ("fr", &INSTALL_WORDS_FR[..], ending.counts_fr),
        ] {
            let list = harness.run_in(language, &["receipts"], "");
            assert_eq!(list.exit, Exit::Success, "{}: {}", ending.name, list.err);
            assert_no_install_vocabulary(&list, words, &format!("{} list {language}", ending.name));
            assert!(
                list.out.contains(counts),
                "{} list {language} must count it as {counts:?}:
{}",
                ending.name,
                list.out
            );

            let show = harness.run_in(language, &["receipts", "show", &id], "");
            assert_eq!(show.exit, Exit::Success, "{}: {}", ending.name, show.err);
            assert_no_install_vocabulary(&show, words, &format!("{} show {language}", ending.name));
            assert!(
                show.out.contains(&format!("{counts}.")),
                "{} show {language} must count it as {counts:?}:
{}",
                ending.name,
                show.out
            );
        }
    }
}

#[test]
fn the_receipt_of_an_update_that_waits_for_a_restart_says_finish_updating() {
    let mut restarting = harness_offering_7zip();
    restarting.with_winget_class(Some("24.8"), ExitClass::RebootRequired);
    restarting.run(&["update", "--yes", "7-zip"], "");
    let id = only_receipt_id(&restarting);
    let show = restarting.run(&["receipts", "show", &id], "");
    assert!(
        show.out
            .contains("Restart the computer to finish updating."),
        "{}",
        show.out
    );
    let in_french = restarting.run_in("fr", &["receipts", "show", &id], "");
    assert!(
        in_french
            .out
            .contains("Redémarrez l'ordinateur pour terminer la mise à jour."),
        "{}",
        in_french.out
    );
}

#[test]
fn an_install_receipt_keeps_its_install_wording() {
    let harness = Harness::new();
    let mut receipt = manual_receipt();
    receipt.entries[0].outcome = OperationOutcome::InstalledPendingRestart {
        version: Some(Version::parse("24.8")),
    };
    write_receipt(&harness.receipts_dir(), &receipt).unwrap();

    let show = harness.run(&["receipts", "show", "20261203T101500Z"], "");

    assert!(show.out.contains("1 succeeded, 0 failed."), "{}", show.out);
    assert!(
        show.out
            .contains("Restart the computer to finish installing."),
        "{}",
        show.out
    );
    assert!(
        !show.out.contains("finishing updating") && !show.out.contains("finish updating"),
        "{}",
        show.out
    );
}

#[test]
fn the_update_confirmation_says_this_program_cannot_put_the_previous_version_back() {
    let mut harness = harness_offering_7zip();
    let winget = harness.with_winget(Some("26.06"));

    let english = harness.run(&["update", "7-zip"], "n\n");
    assert_eq!(english.exit, Exit::Declined, "{}", english.err);
    assert!(
        english.out.contains(
            "Update 1 application now? This program cannot put the previous version back. [y/N]"
        ),
        "{}",
        english.out
    );
    assert!(
        english.out.contains("Cancelled. Nothing was updated."),
        "{}",
        english.out
    );
    let french = harness.run_in("fr", &["update", "7-zip"], "n\n");
    assert!(
        french.out.contains(
            "Mettre à jour 1 application maintenant ? Ce programme ne peut pas remettre la version précédente. [o/N]"
        ) || french.out.contains(
            "Mettre à jour 1 application maintenant ? Ce programme ne peut pas remettre la version précédente."
        ),
        "{}",
        french.out
    );
    assert!(
        winget.upgrades.lock().unwrap().is_empty(),
        "declining ran nothing"
    );
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn an_update_run_counts_what_it_knows_and_saves_the_receipt() {
    let mut harness = harness_offering_7zip();
    harness.with_winget(Some("26.06"));

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.out.contains("1 updated, 0 not verified, 0 failed."),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("updated from version 24.8 to version 26.06"),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("The receipt was saved in"),
        "{}",
        outcome.out
    );
}

#[test]
fn an_update_that_cannot_be_verified_ends_as_a_step_left_by_hand_and_is_counted() {
    let mut harness = harness_offering_7zip();
    harness.before = None;
    harness.with_winget(None);

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::ManualStep, "{}", outcome.err);
    assert!(
        outcome.out.contains("0 updated, 1 not verified, 0 failed."),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("it is not known whether it worked"),
        "{}",
        outcome.out
    );
}

#[test]
fn an_update_after_which_the_application_is_gone_ends_as_a_failure_and_says_so() {
    let mut harness = harness_offering_7zip();
    harness.with_winget_vanishing();

    let outcome = harness.run(&["update", "--yes", "--quiet", "7-zip"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("0 updated, 0 not verified, 1 failed."),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("the application was not found afterwards"),
        "a failure is printed even when quiet: {}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("is not known whether"),
        "an absence is not a hole in knowledge: {}",
        outcome.out
    );
}

#[test]
fn an_update_that_failed_ends_as_a_failure() {
    let mut harness = harness_offering_7zip();
    harness.with_winget_class(Some("24.8"), ExitClass::Failed);

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome.out.contains("0 updated, 0 not verified, 1 failed."),
        "{}",
        outcome.out
    );
}

#[test]
fn a_real_update_in_json_carries_its_receipt_under_the_run() {
    let mut harness = harness_offering_7zip();
    harness.with_winget(Some("26.06"));

    let outcome = harness.run(&["--json", "update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let run = envelope_payload(&outcome.out, "run");
    assert!(run.get("resume").is_none(), "{}", outcome.out);
    let receipt: Receipt = serde_json::from_value(run["receipt"].clone()).unwrap();
    let [entry] = receipt.entries.as_slice() else {
        panic!("expected one entry: {}", outcome.out);
    };
    assert_eq!(entry.kind, OperationKind::Update);
    assert_eq!(
        entry.outcome,
        OperationOutcome::Updated {
            from: Version::parse("24.8"),
            to: Version::parse("26.06"),
        }
    );
}

#[test]
fn update_with_yes_warns_about_a_waiting_run_before_planning() {
    let mut harness = harness_offering_7zip();
    harness.with_winget(Some("26.06"));
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("A run that a restart interrupted is waiting"),
        "{}",
        outcome.out
    );
    let warned = outcome.out.find("is waiting").unwrap();
    let planned = outcome.out.find("winget sees").unwrap();
    assert!(warned < planned, "the warning comes before the plan");
}

#[test]
fn a_waiting_update_run_is_named_with_the_command_that_finishes_it() {
    let harness = harness_offering_7zip();
    let mut state = resume_state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        &["vlc", "7-zip"],
    );
    state.kind = OperationKind::Update;
    write_resume(&harness.receipts_dir(), &state).unwrap();

    let outcome = harness.run(&["update", "--dry-run", "7-zip"], "");

    assert!(
        outcome
            .out
            .contains("An update run that stopped is waiting")
            && outcome.out.contains("winforge update vlc 7-zip"),
        "{}",
        outcome.out
    );
}

// ---------------------------------------------------------------------------------------
// Setting a saved run aside
// ---------------------------------------------------------------------------------------

const OLDER_STATE: &str = "20261203T100000Z";
const NEWER_STATE: &str = "20261204T100000Z";

/// Saves an older install state and a newer state of `kind`.
fn write_two_states(harness: &Harness, kind: OperationKind) {
    write_resume(
        &harness.receipts_dir(),
        &resume_state(OLDER_STATE, "2026-12-03T10:05:00Z", &["git"]),
    )
    .unwrap();
    let mut newer = resume_state(NEWER_STATE, "2026-12-04T10:05:00Z", &["7-zip", "vlc"]);
    newer.kind = kind;
    write_resume(&harness.receipts_dir(), &newer).unwrap();
}

fn state_file(harness: &Harness, plan: &str, suffix: &str) -> PathBuf {
    harness.receipts_dir().join(format!("{plan}{suffix}"))
}

#[test]
fn resume_forget_sets_the_newest_run_aside_names_it_and_leaves_the_older_one() {
    for kind in [OperationKind::Install, OperationKind::Update] {
        let harness = Harness::new();
        write_two_states(&harness, kind);

        let outcome = harness.run(&["resume", "--forget"], "");

        assert_eq!(outcome.exit, Exit::Success, "{kind:?}: {}", outcome.err);
        for part in [
            "The saved run of plan 20261204T100000Z",
            "2 applications were left: 7-zip, vlc.",
            "Its file is kept as 20261204T100000Z.resume.json.done.",
        ] {
            assert!(outcome.out.contains(part), "{kind:?}: {}", outcome.out);
        }
        assert!(!state_file(&harness, NEWER_STATE, ".resume.json").exists());
        assert!(state_file(&harness, NEWER_STATE, ".resume.json.done").is_file());
        assert!(state_file(&harness, OLDER_STATE, ".resume.json").is_file());
    }
}

#[test]
fn resume_forget_with_nothing_waiting_says_so_and_succeeds() {
    let harness = Harness::new();

    let outcome = harness.run(&["resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert_eq!(
        outcome.out.trim(),
        "Nothing to pick up: no run stopped before the end of its plan."
    );
}

#[test]
fn resume_forget_in_json_prints_one_document_holding_what_still_waits() {
    let harness = Harness::new();
    write_two_states(&harness, OperationKind::Install);

    let outcome = harness.run(&["--json", "resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let waiting: Vec<ResumeState> =
        serde_json::from_value(envelope_payload(&outcome.out, "states")).unwrap();
    let plans: Vec<&str> = waiting.iter().map(|state| state.plan_id.as_str()).collect();
    assert_eq!(plans, [OLDER_STATE]);
}

#[test]
fn resume_forget_changes_nothing_while_another_run_holds_the_lock() {
    let harness = Harness::new();
    write_two_states(&harness, OperationKind::Install);
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(state_file(&harness, NEWER_STATE, ".resume.json").is_file());
    assert!(!state_file(&harness, NEWER_STATE, ".resume.json.done").exists());
}

#[test]
fn resume_forget_that_cannot_rename_the_file_fails_and_claims_nothing() {
    let harness = Harness::new();
    write_two_states(&harness, OperationKind::Install);
    // A folder where the kept file would go: the rename cannot replace it.
    fs::create_dir_all(state_file(&harness, NEWER_STATE, ".resume.json.done")).unwrap();

    let outcome = harness.run(&["resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert!(!outcome.err.is_empty());
    assert!(!outcome.out.contains("is set aside"), "{}", outcome.out);
    assert!(state_file(&harness, NEWER_STATE, ".resume.json").is_file());
}

#[test]
fn resume_forget_leaves_a_damaged_newer_file_and_says_the_answer_is_incomplete() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(OLDER_STATE, "2026-12-03T10:05:00Z", &["git"]),
    )
    .unwrap();
    write_damaged_resume(&harness, NEWER_STATE);

    let outcome = harness.run(&["resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.out);
    assert_eq!(outcome.exit.code(), 1);
    assert!(
        outcome.err.contains("20261204T100000Z.resume.json"),
        "{}",
        outcome.err
    );
    assert!(state_file(&harness, NEWER_STATE, ".resume.json").is_file());
    assert!(state_file(&harness, OLDER_STATE, ".resume.json.done").is_file());
}

#[test]
fn resume_forget_is_not_blocked_by_a_catalog_that_does_not_load() {
    let harness = Harness::new();
    write_two_states(&harness, OperationKind::Install);
    let missing = harness.root.path().join("nowhere");

    let outcome = harness.run(&["--catalog", arg(&missing), "resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(state_file(&harness, NEWER_STATE, ".resume.json.done").is_file());
}

#[test]
fn resume_forget_discards_the_downloads_of_that_plan() {
    let harness = Harness::new();
    let plan = "20261201T000000998Z";
    let leftover = winforge_engine::DownloadOptions::default()
        .work_root
        .join(plan);
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("left-over.exe"), b"MZ").unwrap();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(plan, "2026-12-01T00:05:00Z", &["7-zip"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--forget"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        !leftover.exists(),
        "the forgotten run's folder must be gone"
    );
}

#[test]
fn install_no_longer_names_a_waiting_run_once_it_is_forgotten() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state(OLDER_STATE, "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    assert_eq!(harness.run(&["resume", "--forget"], "").exit, Exit::Success);

    let outcome = harness.run(&["install", "7-zip", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(!outcome.out.contains("winforge resume"), "{}", outcome.out);
}

// ---------------------------------------------------------------------------------------
// A saved update run is refused by resume
// ---------------------------------------------------------------------------------------

#[test]
fn resume_refuses_a_saved_update_run_and_leaves_it_where_it_is() {
    let mut harness = harness_offering_7zip();
    harness.present.insert("7-Zip");
    let winget = harness.with_winget(Some("26.06"));
    let mut state = resume_state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        &["7-zip", "vlc"],
    );
    state.kind = OperationKind::Update;
    write_resume(&harness.receipts_dir(), &state).unwrap();
    let saved = harness.receipts_dir().join("20261203T100000Z.resume.json");

    for arguments in [
        &["resume"][..],
        &["resume", "--yes"],
        &["resume", "--dry-run"],
    ] {
        let outcome = harness.run(arguments, "y\n");

        assert_eq!(
            outcome.exit,
            Exit::Unfinished,
            "{arguments:?}: {}",
            outcome.err
        );
        assert!(
            outcome.out.contains(
                "2 applications are left: 7-Zip, VLC Media Player. \"winforge resume\" cannot \
                 continue an update run, so the saved state was left as it is. To update what is \
                 left, run \"winforge update 7-zip vlc\". WinForge does not notice that it was \
                 done, so this message comes back until \"winforge resume --forget\"."
            ),
            "{arguments:?}: {}",
            outcome.out
        );
        // Nothing was planned: no plan title, no "nothing left" claim.
        assert!(!outcome.out.contains("in this order"), "{}", outcome.out);
        assert!(!outcome.out.contains("nothing to do"), "{}", outcome.out);
        assert!(saved.is_file(), "{arguments:?}: the state must survive");
        assert!(!saved.with_extension("json.done").exists());
    }
    assert!(winget.upgrades.lock().unwrap().is_empty());

    let again = harness.run(&["resume", "--list"], "");
    assert!(again.out.contains("20261203T100000Z"), "{}", again.out);

    let in_french = harness.run_in("fr", &["resume"], "");
    assert_eq!(in_french.exit, Exit::Unfinished);
    assert!(
        in_french
            .out
            .contains("ne peut pas reprendre une exécution de mises à jour")
            && in_french.out.contains("winforge update 7-zip vlc"),
        "{}",
        in_french.out
    );
}

#[test]
fn update_with_nothing_selected_is_an_empty_selection_and_not_an_empty_offer() {
    let harness = harness_offering_7zip();
    let outcome = harness.run(&["update"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.out.is_empty(), "{}", outcome.out);
}

#[test]
fn update_speaks_french_when_asked() {
    let harness = harness_offering_7zip();
    let outcome = harness.run_in("fr", &["update", "--dry-run", "7-zip"], "");
    assert_eq!(outcome.exit, Exit::Success);
    assert!(
        outcome
            .out
            .contains("Une mise à jour prévue, aucune laissée de côté."),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("winget voit 26.01 installée et propose 26.06"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("pas encore implémenté"),
        "{}",
        outcome.out
    );
}

#[test]
fn list_filters_by_category_and_by_whether_it_is_installed() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");

    let all = harness.run(&["list"], "");
    assert!(all.out.contains("209 applications."), "{}", all.out);

    let installed = harness.run(&["list", "--installed"], "");
    assert!(installed.out.contains("7-zip"), "{}", installed.out);
    assert!(
        installed.out.contains("1 application."),
        "{}",
        installed.out
    );

    let available = harness.run(&["list", "--available"], "");
    assert!(!available.out.contains("\n7-zip "), "{}", available.out);

    let none = harness.run(&["list", "--category", "no-such-category"], "");
    assert_eq!(none.exit, Exit::Failure);
    assert!(none.err.contains("Categories:"), "{}", none.err);
}

#[test]
fn search_finds_by_name_and_says_when_nothing_matches() {
    let harness = Harness::new();
    let found = harness.run(&["search", "VLC"], "");
    assert!(found.out.contains("vlc"), "{}", found.out);
    let none = harness.run(&["search", "zzzzqqqq"], "");
    assert_eq!(none.exit, Exit::Success);
    assert!(none.out.contains("No application matches"), "{}", none.out);
}

// ---------------------------------------------------------------------------------------
// The catalog
// ---------------------------------------------------------------------------------------

#[test]
fn validate_reports_the_gaps_by_name_and_does_not_fail_because_of_them() {
    let harness = Harness::new();
    let outcome = harness.run(&["catalog", "validate"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let text = &outcome.out;
    assert!(text.contains("209 applications"), "{text}");
    assert!(
        text.contains("No source this program can install from (3)"),
        "{text}"
    );
    for name in ["battle-net", "fluent-cleaner", "windows-sandbox"] {
        assert!(text.contains(name), "{name} missing: {text}");
    }
    // 32 and 45 rather than 31 and 44 since 2026-12-03: microsoft-teams moved from a file
    // rule pointing at classic Teams, which answered "absent" with confidence and wrongly,
    // to a store_app rule, which answers that it cannot tell. That is one more declared gap
    // and one fewer wrong answer. Counts, not ceilings: they follow the catalog.
    //
    // 17 and 31 rather than 32 and 45 since 2026-12-04: 15 command rules became file and
    // registry rules. 14 fewer applications have a gap rather than 15 because git is still
    // listed for its installer family.
    //
    // 15 and 30 rather than 17 and 31 since 2026-12-04: wsl2 and windows-sandbox moved from
    // the windows_feature rule to file rules (read from `catalog validate`). Only wsl2 left
    // the affected set; windows-sandbox still has no supported source.
    //
    // 12 and 28 rather than 14 and 30 since 2026-12-04: parsec and git left the gap because
    // their installer family was measured on a clean virtual machine (nsis and inno_setup),
    // which supersedes the 2026-12-04 remark above that git was still listed for its family.
    //
    // 1 and 15 rather than 15 and 28 since 2026-12-08: store_app became an evaluated rule, so
    // the 17 entries that use it left the static gap (14 were in it, 3 switched to it). They
    // can still answer "cannot tell" at run time, when the provisioned package list is not
    // readable, but that is a property of a run and not of the catalog. Only openai-codex
    // keeps a rule that cannot be evaluated at all.
    assert!(text.contains("cannot be checked (1)"), "{text}");
    assert!(text.contains("cannot run without a window (12)"), "{text}");
    assert!(text.contains("15 of 209 applications"), "{text}");
}

#[test]
fn validate_in_json_carries_the_same_numbers() {
    let harness = Harness::new();
    let outcome = harness.run(&["--json", "catalog", "validate"], "");
    assert_eq!(outcome.exit, Exit::Success);
    let value = envelope_payload(&outcome.out, "validation");
    assert_eq!(value["applications"], 209);
    assert_eq!(value["gaps"]["affected_applications"], 15);
    assert_eq!(
        value["gaps"]["no_supported_source"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(value["problems"].as_array().unwrap().len(), 0);
}

#[test]
fn a_catalog_that_does_not_load_is_the_failure() {
    let harness = Harness::new();
    let overlay = harness.root.path().join("overlay");
    fs::create_dir_all(overlay.join("apps")).unwrap();
    fs::write(
        overlay.join("apps").join("broken.toml"),
        "this is = not [valid",
    )
    .unwrap();

    let outcome = harness.run(
        &[
            "--catalog",
            overlay.to_str().unwrap(),
            "catalog",
            "validate",
        ],
        "",
    );

    assert_eq!(outcome.exit, Exit::Failure);
    assert!(
        outcome.err.contains("could not be loaded"),
        "{}",
        outcome.err
    );
    assert!(outcome.err.contains("broken.toml"), "{}", outcome.err);
}

#[test]
fn a_catalog_folder_that_is_not_there_is_named() {
    let harness = Harness::new();
    let missing = harness.root.path().join("nowhere");
    let outcome = harness.run(&["--catalog", missing.to_str().unwrap(), "list"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.err.contains("does not exist"), "{}", outcome.err);
}

// ---------------------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------
// Choosing a shipped profile by name
// ---------------------------------------------------------------------------------------

const SHIPPED_PROFILES: [&str; 5] = ["base", "enterprise", "gaming", "office", "personnel"];

/// The applications a shipped profile ticks, as the catalog itself resolves it.
fn ticked_by(profile: &str) -> Vec<String> {
    let catalog = shipped_catalog().unwrap();
    let name = ProfileName::new(profile).unwrap();
    catalog
        .resolve_profile(&name)
        .unwrap()
        .selected()
        .map(|entry| entry.app_id.to_string())
        .collect()
}

fn selected_ids(value: &str) -> Vec<String> {
    let catalog = shipped_catalog().unwrap();
    select(&catalog, Some(Path::new(value)), &[])
        .unwrap()
        .ids
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// A file system where exactly the named paths are there.
///
/// The alternative is writing a file named `gaming` into the working directory the whole
/// test binary shares, which leaves it behind when a run is interrupted and would then
/// decide another test's answer. The seam exists so this does not happen.
struct FakeFiles(&'static [&'static str]);

impl FileProbe for FakeFiles {
    fn exists(&self, path: &Path) -> bool {
        self.0.iter().any(|name| Path::new(name) == path)
    }
}

/// Nothing is on the disk.
const NO_FILES: FakeFiles = FakeFiles(&[]);

#[test]
fn a_bare_word_selects_the_shipped_profile_of_that_name() {
    let ids = selected_ids("office");
    assert!(!ids.is_empty());
    assert_eq!(ids, ticked_by("office"));
}

#[test]
fn a_shipped_profile_name_is_matched_without_regard_to_case() {
    assert_eq!(selected_ids("OFFICE"), ticked_by("office"));
    assert_eq!(selected_ids("Office"), ticked_by("office"));
}

#[test]
fn a_value_ending_in_toml_is_a_path_even_when_a_profile_has_that_name() {
    let harness = Harness::new();
    for value in ["office.toml", "OFFICE.TOML"] {
        let outcome = harness.run(&["plan", "--profile", value], "");
        assert_eq!(outcome.exit, Exit::Failure, "{value}");
        assert!(
            outcome.err.contains("does not exist"),
            "{value}: {}",
            outcome.err
        );
        assert!(!outcome.err.contains("Profiles:"), "{}", outcome.err);
    }
}

#[test]
fn a_value_with_a_separator_is_a_path_even_when_a_profile_has_that_name() {
    let harness = Harness::new();
    for value in ["./office", ".\\office", "nowhere/office"] {
        let outcome = harness.run(&["plan", "--profile", value], "");
        assert_eq!(outcome.exit, Exit::Failure, "{value}");
        assert!(
            outcome.err.contains("does not exist"),
            "{value}: {}",
            outcome.err
        );
    }
}

#[test]
fn a_path_to_a_profile_file_with_any_case_of_extension_is_read() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mine.TOML");
    fs::write(&path, PROFILE).unwrap();
    let catalog = shipped_catalog().unwrap();
    let selection = select(&catalog, Some(&path), &[]).unwrap();
    assert!(selection.ids.contains(&id("7-zip")));
}

#[test]
fn an_existing_file_without_an_extension_is_a_path_and_not_a_name() {
    let catalog = shipped_catalog().unwrap();
    let value = Path::new("winforge-profile-without-extension");
    let files = FakeFiles(&["winforge-profile-without-extension"]);
    let source = resolve_profile_source(&catalog, value, &files).unwrap();
    assert_eq!(source, ProfileSource::File(value.to_path_buf()));
}

#[test]
fn an_existing_file_wins_over_a_shipped_profile_of_the_same_name() {
    let catalog = shipped_catalog().unwrap();
    let value = Path::new("gaming");
    let files = FakeFiles(&["gaming"]);
    assert_eq!(
        resolve_profile_source(&catalog, value, &files).unwrap(),
        ProfileSource::File(value.to_path_buf()),
        "a file of that name is there, so it is the file"
    );
    assert_eq!(
        resolve_profile_source(&catalog, value, &NO_FILES).unwrap(),
        ProfileSource::Shipped(ProfileName::new("gaming").unwrap()),
        "no such file, so the same word is the shipped profile"
    );
}

#[test]
fn a_bare_word_that_is_neither_a_profile_nor_a_file_names_both_readings_and_the_profiles() {
    let catalog = shipped_catalog().unwrap();
    let error = select(&catalog, Some(Path::new("nosuchprofile")), &[]).unwrap_err();
    assert!(
        matches!(&error, CliError::UnknownProfile { known, .. }
            if SHIPPED_PROFILES.iter().all(|name| known.iter().any(|k| k == name))),
        "{error:?}"
    );

    let harness = Harness::new();
    let outcome = harness.run(&["plan", "--profile", "nosuchprofile"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.err.contains("neither"), "{}", outcome.err);
    assert!(outcome.err.contains("nosuchprofile"), "{}", outcome.err);
    for name in SHIPPED_PROFILES {
        assert!(outcome.err.contains(name), "{name}: {}", outcome.err);
    }

    let french = harness.run_in("fr", &["plan", "--profile", "nosuchprofile"], "");
    assert!(french.err.contains("n'est ni"), "{}", french.err);
    for name in SHIPPED_PROFILES {
        assert!(french.err.contains(name), "{name}: {}", french.err);
    }
}

#[test]
fn install_dry_run_accepts_a_profile_name_too() {
    let harness = Harness::new();
    let outcome = harness.run(&["install", "--dry-run", "--profile", "base"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(outcome.out.contains("To install"), "{}", outcome.out);
}

#[test]
fn profiles_lists_the_five_shipped_profiles_with_their_counts() {
    let harness = Harness::new();
    let outcome = harness.run(&["profiles"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    for name in SHIPPED_PROFILES {
        assert!(
            outcome.out.lines().any(|line| line.starts_with(name)),
            "{name}: {}",
            outcome.out
        );
    }
    assert!(outcome.out.contains("5 profiles."), "{}", outcome.out);

    let french = harness.run_in("fr", &["profiles"], "");
    assert!(french.out.contains("5 profils."), "{}", french.out);
}

#[test]
fn profiles_shows_the_translated_description_of_a_shipped_profile() {
    let harness = Harness::new();
    let french = harness.run_in("fr", &["profiles"], "");
    assert_eq!(french.exit, Exit::Success, "{}", french.err);
    assert!(
        french.out.contains(
            "Le minimum pour tout PC : les runtimes Visual C++ et .NET, Java, un navigateur"
        ),
        "{}",
        french.out
    );
    let english = harness.run(&["profiles"], "");
    assert!(
        english.out.contains(
            "The minimum for every PC: the Visual C++ and .NET runtimes, Java, a browser"
        ),
        "{}",
        english.out
    );
}

#[test]
fn profiles_in_json_keeps_the_data_text_in_every_language() {
    let harness = Harness::new();
    let outcome = harness.run_in("fr", &["--json", "profiles"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.out.contains(
            "The minimum for every PC: the Visual C++ and .NET runtimes, Java, a browser"
        ),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("L'essentiel d'un PC"),
        "{}",
        outcome.out
    );
}

#[test]
fn an_overlay_profile_named_like_a_shipped_one_shows_its_own_description() {
    let harness = Harness::new();
    let overlay = harness.root.path().join("profile-overlay");
    fs::create_dir_all(overlay.join("profiles")).unwrap();
    fs::write(
        overlay.join("profiles").join("base.toml"),
        "name = \"base\"
description = \"Our own base\"

[[applications]]
app_id = \"7-zip\"
",
    )
    .unwrap();

    let outcome = harness.run_in(
        "fr",
        &["--catalog", overlay.to_str().unwrap(), "profiles"],
        "",
    );

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.out.contains("Our own base"), "{}", outcome.out);
    assert!(
        !outcome.out.contains("L'essentiel d'un PC"),
        "{}",
        outcome.out
    );
}

#[test]
fn profiles_in_json_parses_back_and_counts_what_each_profile_ticks() {
    let harness = Harness::new();
    let outcome = harness.run(&["--json", "profiles"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let entries: Vec<ProfileListEntry> =
        serde_json::from_value(envelope_payload(&outcome.out, "profiles")).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, SHIPPED_PROFILES);
    for entry in &entries {
        assert!(!entry.description.is_empty());
        assert_eq!(
            entry.applications,
            ticked_by(entry.name.as_str()).len(),
            "{}",
            entry.name
        );
    }
}

/// The text of a path, for passing it on the command line.
fn arg(path: &Path) -> &str {
    path.to_str().unwrap()
}

#[test]
fn a_saved_profile_carries_its_format_number_as_its_first_line() {
    let harness = Harness::new();
    let file = harness.root.path().join("out").join("office.toml");
    let outcome = harness.run(&["save-profile", arg(&file), "--profile", "office"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);

    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        text.lines().next(),
        Some(format!("format = {PROFILE_FORMAT}").as_str()),
        "{text}"
    );
    assert_eq!(read_profile(&file).unwrap().format, Some(PROFILE_FORMAT));
}

#[test]
fn a_profile_saved_from_a_shipped_name_reads_back_with_the_same_applications() {
    let harness = Harness::new();
    let file = harness.root.path().join("out").join("office.toml");
    let outcome = harness.run(&["save-profile", arg(&file), "--profile", "office"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);

    let saved = read_profile(&file).unwrap();
    let wanted = ticked_by("office");
    let held: Vec<String> = saved
        .applications
        .iter()
        .map(|entry| entry.app_id.to_string())
        .collect();
    assert_eq!(held, wanted);
    assert!(saved.applications.iter().all(|entry| entry.selected));
    assert!(saved.inherits.is_empty(), "the file must be flat");
    assert_eq!(saved.name.as_str(), "office", "the shipped name is reused");
    assert!(saved.description.is_empty());
}

#[test]
fn the_saved_file_handed_back_through_select_yields_the_same_selection() {
    let harness = Harness::new();
    let file = harness.root.path().join("copy.toml");
    let outcome = harness.run(
        &["save-profile", arg(&file), "--profile", "gaming", "vlc"],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);

    let catalog = shipped_catalog().unwrap();
    let original = select(&catalog, Some(Path::new("gaming")), &["vlc".to_owned()]).unwrap();
    let again = select(&catalog, Some(&file), &[]).unwrap();
    assert_eq!(again.ids, original.ids);
    for app in &original.ids {
        assert_eq!(
            again.catalog.application(app).map(|a| a.priority),
            original.catalog.application(app).map(|a| a.priority),
            "{app}"
        );
    }
}

#[test]
fn a_priority_the_selection_moved_survives_the_save() {
    let harness = Harness::new();
    let source = write_profile(harness.root.path());
    let file = harness.root.path().join("kept.toml");
    let outcome = harness.run(
        &[
            "save-profile",
            arg(&file),
            "--profile",
            arg(&source),
            "--name",
            "kept",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);

    let saved = read_profile(&file).unwrap();
    let priority_of = |wanted: &str| {
        saved
            .applications
            .iter()
            .find(|entry| entry.app_id.as_str() == wanted)
            .unwrap()
            .priority
            .map(winforge_core::ids::Priority::get)
    };
    assert_eq!(priority_of("mozilla-firefox"), Some(1));
    assert_eq!(priority_of("7-zip"), None);
    assert!(
        saved
            .applications
            .iter()
            .all(|entry| entry.app_id.as_str() != "vlc"),
        "an entry that is not ticked is not carried over"
    );
}

#[test]
fn a_destination_that_is_an_existing_folder_gets_profile_toml_inside() {
    let harness = Harness::new();
    let folder = harness.root.path().join("bundle");
    fs::create_dir(&folder).unwrap();
    let outcome = harness.run(
        &["save-profile", arg(&folder), "--name", "bundle", "vlc"],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let written = folder.join("profile.toml");
    assert!(written.is_file(), "{}", outcome.out);
    assert!(outcome.out.contains(&written.display().to_string()));
    assert_eq!(read_profile(&written).unwrap().name.as_str(), "bundle");
}

#[test]
fn a_destination_ending_in_a_separator_is_a_folder_that_is_created() {
    let harness = Harness::new();
    let folder = harness.root.path().join("not").join("yet");
    let destination = format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR);
    let outcome = harness.run(
        &["save-profile", &destination, "--name", "later", "vlc"],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(folder.join("profile.toml").is_file());
}

#[test]
fn an_existing_file_is_refused_without_force_and_replaced_with_it() {
    let harness = Harness::new();
    let file = harness.root.path().join("profile.toml");
    fs::write(&file, "precious").unwrap();

    let refused = harness.run(&["save-profile", arg(&file), "--name", "fresh", "vlc"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(
        refused.err.contains(&file.display().to_string()),
        "{}",
        refused.err
    );
    assert!(refused.err.contains("--force"), "{}", refused.err);
    assert_eq!(fs::read_to_string(&file).unwrap(), "precious");

    let replaced = harness.run(
        &[
            "save-profile",
            arg(&file),
            "--name",
            "fresh",
            "--force",
            "vlc",
        ],
        "",
    );
    assert_eq!(replaced.exit, Exit::Success, "{}", replaced.err);
    assert_eq!(read_profile(&file).unwrap().name.as_str(), "fresh");
}

#[test]
fn an_application_the_catalog_does_not_have_is_refused_and_nothing_is_written() {
    let harness = Harness::new();
    let file = harness.root.path().join("typo.toml");

    let outcome = harness.run(
        &["save-profile", arg(&file), "--name", "mine", "vlc", "vlcc"],
        "",
    );
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(outcome.err.contains("vlcc"), "{}", outcome.err);
    assert!(!outcome.err.contains("\"vlc\""), "{}", outcome.err);
    assert!(
        outcome.err.contains("not in the catalog"),
        "{}",
        outcome.err
    );
    assert!(
        !file.exists(),
        "a file meant for somebody else is not written with a typo in it"
    );

    let french = harness.run_in(
        "fr",
        &["save-profile", arg(&file), "--name", "mine", "vlcc"],
        "",
    );
    assert_eq!(french.exit, Exit::Failure);
    assert!(french.err.contains("catalogue"), "{}", french.err);
    assert!(!file.exists());
}

#[test]
fn a_missing_name_and_an_invalid_name_are_different_errors() {
    let harness = Harness::new();
    let file = harness.root.path().join("never.toml");

    let missing = harness.run(&["save-profile", arg(&file), "vlc"], "");
    assert_eq!(missing.exit, Exit::Failure);
    assert!(missing.err.contains("--name"), "{}", missing.err);
    assert!(
        !missing.err.contains("not a profile name"),
        "{}",
        missing.err
    );

    let invalid = harness.run(
        &["save-profile", arg(&file), "--name", "Bad Name", "vlc"],
        "",
    );
    assert_eq!(invalid.exit, Exit::Failure);
    assert!(invalid.err.contains("Bad Name"), "{}", invalid.err);
    assert!(
        invalid.err.contains("not a profile name"),
        "{}",
        invalid.err
    );
    assert!(invalid.err.contains("hyphens"), "{}", invalid.err);
    assert!(!file.exists(), "nothing is written on a refusal");

    let french = harness.run_in(
        "fr",
        &["save-profile", arg(&file), "--name", "Bad Name", "vlc"],
        "",
    );
    assert!(
        french.err.contains("n'est pas un nom de profil"),
        "{}",
        french.err
    );
}

#[test]
fn nothing_selected_writes_nothing() {
    let harness = Harness::new();
    let file = harness.root.path().join("empty.toml");
    let outcome = harness.run(&["save-profile", arg(&file), "--name", "empty"], "");
    assert_eq!(outcome.exit, Exit::Failure);
    assert!(!file.exists());
}

#[test]
fn the_success_message_counts_in_both_languages() {
    let harness = Harness::new();
    let one = harness.root.path().join("one.toml");
    let two = harness.root.path().join("two.toml");

    let english = harness.run(&["save-profile", arg(&one), "--name", "solo", "vlc"], "");
    assert_eq!(english.exit, Exit::Success, "{}", english.err);
    assert!(
        english.out.contains("holds 1 application and 0 settings."),
        "{}",
        english.out
    );
    assert!(english.out.contains("next to WinForge"), "{}", english.out);
    assert!(english.out.contains(&one.display().to_string()));

    let several = harness.run(
        &["save-profile", arg(&two), "--name", "pair", "vlc", "7-zip"],
        "",
    );
    assert!(
        several.out.contains("holds 2 applications and 0 settings."),
        "{}",
        several.out
    );

    let french_one = harness.run_in(
        "fr",
        &[
            "save-profile",
            arg(&one),
            "--name",
            "solo",
            "--force",
            "vlc",
        ],
        "",
    );
    assert!(
        french_one
            .out
            .contains("contient 1 application et 0 réglage."),
        "{}",
        french_one.out
    );
    let french_two = harness.run_in(
        "fr",
        &[
            "save-profile",
            arg(&two),
            "--name",
            "pair",
            "--force",
            "vlc",
            "7-zip",
        ],
        "",
    );
    assert!(
        french_two
            .out
            .contains("contient 2 applications et 0 réglage."),
        "{}",
        french_two.out
    );
    assert!(
        french_two.out.contains("à côté de WinForge"),
        "{}",
        french_two.out
    );
}

#[test]
fn save_profile_in_json_names_the_file_the_profile_and_the_count() {
    let harness = Harness::new();
    let file = harness.root.path().join("json.toml");
    let outcome = harness.run(
        &[
            "--json",
            "save-profile",
            arg(&file),
            "--profile",
            "base",
            "--description",
            "For the front desk",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let saved: SavedProfile =
        serde_json::from_value(envelope_payload(&outcome.out, "profile")).unwrap();
    assert_eq!(saved.path, file);
    assert_eq!(saved.name.as_str(), "base");
    assert_eq!(saved.applications, ticked_by("base").len());
    assert_eq!(
        read_profile(&file).unwrap().description,
        "For the front desk"
    );
}

#[test]
fn every_message_exists_in_every_language_with_the_same_variables() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    let report = winforge_i18n::find_gaps(&directory).unwrap();
    assert!(report.defects().is_empty(), "{report}");
    let untranslated: Vec<String> = report
        .untranslated()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        untranslated.is_empty(),
        "messages without a translation: {untranslated:#?}"
    );
}

// ---------------------------------------------------------------------------------------
// Rendered text: sizes, durations, and every message
// ---------------------------------------------------------------------------------------

const KIB: u64 = 1024;
const MIB: u64 = KIB * 1024;
const GIB: u64 = MIB * 1024;

fn loader_for(language: Language) -> i18n_embed::fluent::FluentLanguageLoader {
    build_loader(Some(language))
}

#[test]
fn sizes_render_in_every_band_with_the_separator_of_each_language() {
    let english = loader_for(Language::En);
    let french = loader_for(Language::Fr);
    let cases: [(u64, &str, &str); 4] = [
        (512, "512 B", "512 o"),
        (3 * KIB + KIB / 10 * 4, "3.4 KiB", "3,4 Kio"),
        (4_300_000, "4.1 MiB", "4,1 Mio"),
        (2 * GIB + GIB / 2, "2.5 GiB", "2,5 Gio"),
    ];
    for (bytes, expected_english, expected_french) in cases {
        assert_eq!(size_text(&english, bytes), expected_english, "{bytes}");
        assert_eq!(size_text(&french, bytes), expected_french, "{bytes}");
    }
}

#[test]
fn the_unit_is_chosen_after_rounding() {
    let english = loader_for(Language::En);
    let french = loader_for(Language::Fr);
    let cases: [(u64, &str, &str); 6] = [
        (KIB - 1, "1023 B", "1023 o"),
        (KIB, "1.0 KiB", "1,0 Kio"),
        (MIB - 1, "1.0 MiB", "1,0 Mio"),
        (MIB, "1.0 MiB", "1,0 Mio"),
        (GIB - 1, "1.0 GiB", "1,0 Gio"),
        (GIB, "1.0 GiB", "1,0 Gio"),
    ];
    for (bytes, expected_english, expected_french) in cases {
        assert_eq!(size_text(&english, bytes), expected_english, "{bytes}");
        assert_eq!(size_text(&french, bytes), expected_french, "{bytes}");
    }
}

fn source_line(language: Language, duration_ms: u64) -> String {
    let mut entry = manual_receipt().entries.remove(0);
    entry.duration_ms = duration_ms;
    duration_line(&loader_for(language), &entry)
}

#[test]
fn a_receipt_duration_shows_milliseconds_under_one_second_and_seconds_above() {
    let cases: [(u64, &str, &str); 4] = [
        (
            40,
            "source direct download https://example.test/7z.exe, took 40 ms",
            "source téléchargement direct https://example.test/7z.exe, 40 ms",
        ),
        (
            999,
            "source direct download https://example.test/7z.exe, took 999 ms",
            "source téléchargement direct https://example.test/7z.exe, 999 ms",
        ),
        (
            1000,
            "source direct download https://example.test/7z.exe, took 1.0 s",
            "source téléchargement direct https://example.test/7z.exe, 1,0 s",
        ),
        (
            1500,
            "source direct download https://example.test/7z.exe, took 1.5 s",
            "source téléchargement direct https://example.test/7z.exe, 1,5 s",
        ),
    ];
    for (duration_ms, expected_english, expected_french) in cases {
        assert_eq!(source_line(Language::En, duration_ms), expected_english);
        assert_eq!(source_line(Language::Fr, duration_ms), expected_french);
    }
}

/// Renders every message of every language with a stub for each variable it names, and
/// returns the key and the text. The stubs are numbers in one pass and strings in the
/// other: Fluent matches variants only on a number or a string selector, so a stub of the
/// wrong kind would let a broken plural fall through to its default without a sound.
fn render_every_message(numbers: bool) -> Vec<(String, String, String)> {
    let mut rendered = Vec::new();
    for language in SUPPORTED_LANGUAGES {
        let language_value = Language::from_str(language, true).unwrap();
        let loader = loader_for(language_value);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("i18n")
            .join(language)
            .join("winforge-cli.ftl");
        let source = fs::read_to_string(path).unwrap();
        for (key, variables) in winforge_i18n::message_variables(&source).unwrap() {
            let text = if numbers {
                let args: HashMap<&str, f64> =
                    variables.iter().map(|name| (name.as_str(), 2.0)).collect();
                loader.get_args(&key, args)
            } else {
                let args: HashMap<&str, &str> = variables
                    .iter()
                    .map(|name| (name.as_str(), "stub"))
                    .collect();
                loader.get_args(&key, args)
            };
            rendered.push((language.to_owned(), key, text));
        }
    }
    rendered
}

#[test]
fn no_message_renders_an_unresolved_placeholder_or_a_missing_key() {
    for numbers in [true, false] {
        let rendered = render_every_message(numbers);
        assert!(
            rendered.len() > 2 * 100,
            "the sweep reached only {} messages",
            rendered.len()
        );
        for (language, key, text) in rendered {
            assert!(
                !text.contains('{') && !text.contains('}'),
                "{language}/{key} renders an unresolved placeholder: {text}"
            );
            assert!(
                !text.starts_with("No localization"),
                "{language}/{key} is not found: {text}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// The names the command line reads from disk
// ---------------------------------------------------------------------------------------

/// The committed data root, whose folder names are the only statement of what the command
/// line looks for.
const DATA_ROOT_FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/data-root");

/// Copies `from` into `to` by a blind walk: whatever is there is copied under the same
/// relative name, and nothing in this routine names a folder.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// Every file under `directory` with the given extension, whatever folder it is in.
fn files_with_extension(directory: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files_with_extension(&path, extension, found);
        } else if path
            .extension()
            .is_some_and(|candidate| candidate == extension)
        {
            found.push(path);
        }
    }
}

/// The only file with `extension` under the fixture root that `accepts` reads. Two kinds of
/// file share the extension `json` there, a receipt and a settings record, and each reader
/// refuses the other's file, so the reader tells them apart without a folder name written
/// here.
fn only_fixture_file(extension: &str, accepts: impl Fn(&Path) -> bool) -> PathBuf {
    let mut found = Vec::new();
    files_with_extension(Path::new(DATA_ROOT_FIXTURE), extension, &mut found);
    found.retain(|path| accepts(path));
    assert_eq!(
        found.len(),
        1,
        "expected one readable .{extension} fixture: {found:?}"
    );
    found.remove(0)
}

/// Pins the three top-level folder names of the per-user data the command line reads: the
/// folder of the user's catalog entries, the folder of receipts and the folder of settings
/// records. The names come from the
/// committed tree under `tests/fixtures/data-root` alone, which is copied blind into the
/// folder the harness roots its locations at, so renaming any of the three constants in
/// `data.rs` makes this test fail.
///
/// What it does not pin: the application folder name (`APPLICATION_DIRECTORY` in `data.rs`),
/// because that is only read on the branch that asks the system for the per-user folders and
/// the harness never takes that branch. It does not cover the graphical application either:
/// `crates/winforge-gui/src/app.rs` declares its own copies of the application folder name
/// and of the receipts folder name, and nothing here reads them.
#[test]
fn the_folder_names_the_command_line_reads_come_from_the_committed_tree() {
    let harness = Harness::new();
    copy_tree(Path::new(DATA_ROOT_FIXTURE), &harness.data_root());

    let receipt = read_receipt(&only_fixture_file("json", |path| {
        read_receipt(path).is_ok()
    }))
    .unwrap();
    let record_file = only_fixture_file("json", |path| {
        winforge_engine::read_settings_record(path).is_ok()
    });
    let record = winforge_engine::read_settings_record(&record_file).unwrap();
    let overlay_text = fs::read_to_string(only_fixture_file("toml", |_| true)).unwrap();
    let overlay_id = overlay_text
        .lines()
        .find_map(|line| line.strip_prefix("id = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("the overlay fixture declares an id")
        .to_owned();
    assert!(
        shipped_catalog()
            .unwrap()
            .application(&AppId::new(&overlay_id).unwrap())
            .is_none(),
        "the overlay fixture id must not belong to a shipped application"
    );

    let receipts = harness.run(&["receipts"], "");
    assert_eq!(receipts.exit, Exit::Success, "{}", receipts.err);
    assert!(
        receipts.out.contains(&receipt.plan_id.to_string()),
        "{}",
        receipts.out
    );

    let listing = harness.run(&["list"], "");
    assert_eq!(listing.exit, Exit::Success, "{}", listing.err);
    assert!(
        listing.out.lines().any(|line| line.contains(&overlay_id)),
        "{}",
        listing.out
    );

    // The settings records folder is read back the same way, through `settings show`.
    let shown = harness.run(&["settings", "show", record.plan_id.as_str()], "");
    assert_eq!(shown.exit, Exit::Success, "{}", shown.err);
    assert!(shown.out.contains(record.plan_id.as_str()), "{}", shown.out);
}

/// A stale temporary file and a taken-up resume marker beside a good receipt are not
/// receipts. Both names are derived from the receipt path the way the engine derives them.
#[test]
fn the_receipts_listing_ignores_a_stale_temporary_file_and_a_taken_up_marker() {
    let harness = Harness::new();
    let receipt = manual_receipt();
    let directory = harness.receipts_dir();
    let good = write_receipt(&directory, &receipt).unwrap();

    let stale = good.with_extension("json.tmp");
    fs::write(&stale, "{ \"half\": ").unwrap();

    write_resume(
        &directory,
        &resume_state("20261203T090000Z", "2026-12-03T09:05:00Z", &["vlc"]),
    )
    .unwrap();
    let taken_plan = PlanId::from_text("20261203T090000Z");
    mark_resume_taken_up(&directory, &taken_plan).unwrap();
    let taken_up_marker = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&taken_plan.to_string()))
                && path
                    .extension()
                    .is_some_and(|extension| extension != "json")
        })
        .expect("marking a resume state taken up leaves a marker");
    assert_ne!(
        taken_up_marker,
        receipt_path(&directory, &taken_plan).unwrap()
    );

    let listing = harness.run(&["receipts"], "");
    assert_eq!(listing.exit, Exit::Success, "{}", listing.err);
    assert!(
        listing.out.contains(&receipt.plan_id.to_string()),
        "{}",
        listing.out
    );
    assert!(
        !listing.out.contains(&taken_plan.to_string()),
        "{}",
        listing.out
    );
    assert_eq!(
        listing.out.matches(&receipt.plan_id.to_string()).count(),
        1,
        "{}",
        listing.out
    );
    assert!(!listing.out.contains("tmp"), "{}", listing.out);
    assert!(!listing.out.contains(".done"), "{}", listing.out);
    assert!(!listing.out.contains("half"), "{}", listing.out);
}

// ---------------------------------------------------------------------------------------
// One run at a time, an archive folder launched with no command, the console that waits
// ---------------------------------------------------------------------------------------

impl Harness {
    fn run_in(&self, language: &str, arguments: &[&str], input: &str) -> Outcome {
        self.run_as(language, arguments, input, false)
    }

    /// A run with a person at the console, which is what a double click is.
    fn run_tty(&self, language: &str, arguments: &[&str], input: &str) -> Outcome {
        self.run_as(language, arguments, input, true)
    }
}

const BUSY_EN: &str = "Another WinForge run is in progress for this account. Wait for it to end, then start this one again.";
const BUSY_FR: &str = "Une autre exécution de WinForge est en cours pour ce compte. Attendez qu'elle se termine, puis relancez celle-ci.";

#[test]
fn an_install_is_refused_while_another_run_holds_the_lock_and_goes_through_once_it_is_free() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    harness.appears_after_install.insert("7-Zip");
    let lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["install", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(outcome.exit.code(), 1);
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(installer.installs.lock().unwrap().is_empty());

    drop(lock);
    let again = harness.run(&["install", "7-zip", "--yes"], "");
    assert_eq!(again.exit, Exit::Success, "{}{}", again.out, again.err);
    assert_eq!(*installer.installs.lock().unwrap(), ["7-zip"]);
}

#[test]
fn the_busy_refusal_is_worded_in_french_with_the_french_language() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run_in("fr", &["install", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_FR), "{}", outcome.err);
    assert!(installer.installs.lock().unwrap().is_empty());
}

#[test]
fn the_answer_is_asked_before_the_lock_is_tried() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["install", "7-zip"], "n\n");

    assert_eq!(
        outcome.exit,
        Exit::Declined,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.err.contains(BUSY_EN), "{}", outcome.err);
}

#[test]
fn an_update_is_refused_while_another_run_holds_the_lock() {
    let mut harness = harness_offering_7zip();
    let winget = harness.with_winget(Some("26.06"));
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["update", "--yes", "7-zip"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(winget.upgrades.lock().unwrap().is_empty());
}

#[test]
fn an_uninstall_is_refused_while_another_run_holds_the_lock() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget::default());
    write_receipt(
        &harness.receipts_dir(),
        &winget_receipt_of(&[("7-zip", "7-Zip")]),
    )
    .unwrap();
    let lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(
        harness
            .remover
            .as_ref()
            .unwrap()
            .removals
            .lock()
            .unwrap()
            .is_empty()
    );

    drop(lock);
    let again = harness.run(&["uninstall", "7-zip", "--yes"], "");
    assert_eq!(again.exit, Exit::Success, "{}{}", again.out, again.err);
}

#[test]
fn a_resume_is_refused_while_another_run_holds_the_lock() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["resume", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(installer.installs.lock().unwrap().is_empty());
    // A refused resume leaves the state waiting: it was not taken up.
    let scan = winforge_engine::scan_resumes(&harness.receipts_dir()).unwrap();
    assert_eq!(scan.pending.len(), 1, "the state must still be waiting");
}

/// An input that runs `hook` the first time it is read, which is when a question is asked.
struct ActsWhenAsked {
    answers: Cursor<Vec<u8>>,
    hook: Option<Box<dyn FnOnce()>>,
    /// How many reads pass before the hook runs.
    skip: usize,
}

impl ActsWhenAsked {
    fn new(answers: &str, hook: impl FnOnce() + 'static) -> Self {
        Self {
            answers: Cursor::new(answers.as_bytes().to_vec()),
            hook: Some(Box::new(hook)),
            skip: 0,
        }
    }

    /// The same, acting at the read after `skip` others.
    fn after(skip: usize, answers: &str, hook: impl FnOnce() + 'static) -> Self {
        Self {
            skip,
            ..Self::new(answers, hook)
        }
    }
}

impl std::io::Read for ActsWhenAsked {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        std::io::Read::read(&mut self.answers, buffer)
    }
}

impl BufRead for ActsWhenAsked {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.skip > 0 {
            self.skip -= 1;
        } else if let Some(hook) = self.hook.take() {
            hook();
        }
        self.answers.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.answers.consume(amount);
    }
}

#[test]
fn a_state_taken_up_by_another_run_while_the_question_is_asked_installs_nothing() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    let directory = harness.receipts_dir();
    write_resume(
        &directory,
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    let mut input = ActsWhenAsked::new(
        "y
",
        {
            let directory = directory.clone();
            move || {
                mark_resume_taken_up(&directory, &PlanId::from_text("20261203T100000Z")).unwrap();
            }
        },
    );

    let outcome = harness.run_reading("en", &["resume"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("another WinForge took it up"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Nothing to pick up"),
        "no run is claimed not to have stopped: {}",
        outcome.out
    );
    assert!(installer.installs.lock().unwrap().is_empty());
}

#[test]
fn an_entry_removed_by_another_run_while_the_question_is_asked_runs_nothing() {
    let mut harness = Harness::new();
    harness.remover = Some(RemovingWinget::default());
    let directory = harness.receipts_dir();
    write_receipt(&directory, &winget_receipt_of(&[("7-zip", "7-Zip")])).unwrap();
    let mut input = ActsWhenAsked::new(
        "y
",
        {
            let directory = directory.clone();
            move || {
                winforge_engine::receipts::mark_removed(
                    &directory,
                    &PlanId::from_text("20261203T101500Z"),
                    &id("7-zip"),
                    jiff::Timestamp::now(),
                )
                .unwrap();
            }
        },
    );

    let outcome = harness.run_reading("en", &["uninstall", "7-zip"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("was already removed"),
        "{}",
        outcome.out
    );
    assert!(
        harness
            .remover
            .as_ref()
            .unwrap()
            .removals
            .lock()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_busy_lock_on_a_profile_double_click_is_said_and_the_console_is_held_once() {
    let harness = Harness::new();
    let mut harness = harness;
    harness.installer = Some(RecordingWinget::default());
    let folder = tempfile::tempdir().unwrap();
    write_profile(folder.path());
    harness.executable_dir = Some(folder.path().to_path_buf());
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run_tty(
        "en",
        &[],
        "y

",
    );

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert_eq!(
        outcome.out.matches("Press Enter").count(),
        1,
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("Press Enter to close this window."),
        "{}",
        outcome.out
    );
}

#[test]
fn install_winget_is_refused_while_another_run_holds_the_lock_before_anything_is_fetched() {
    let mut harness = Harness::new();
    harness.tools.absent = vec![SourceKind::Winget];
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    let outcome = harness.run(&["install", "7-zip", "--install-winget", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(outcome.err.contains(BUSY_EN), "{}", outcome.err);
    assert!(harness.bootstrap.calls().is_empty());
    assert!(installer.installs.lock().unwrap().is_empty());
}

#[test]
fn the_commands_that_change_nothing_never_take_the_lock() {
    let mut harness = harness_offering_7zip();
    harness.installer = None;
    let _lock = winforge_engine::acquire_run_lock(&harness.receipts_dir()).unwrap();

    for arguments in [
        vec!["plan", "7-zip"],
        vec!["install", "7-zip", "--dry-run"],
        vec!["update", "7-zip", "--dry-run"],
        vec!["resume", "--dry-run"],
        vec!["resume", "--list"],
        vec!["list"],
        vec!["status", "7-zip"],
        vec!["receipts"],
        vec!["profiles"],
        vec!["catalog", "validate"],
    ] {
        let outcome = harness.run(&arguments, "");
        assert!(
            !outcome.err.contains(BUSY_EN),
            "{arguments:?} took the lock: {}",
            outcome.err
        );
    }
}

/// The folder of an offline archive: a manifest under `artifacts`, a profile and a program.
fn archive_folder() -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    write_profile(folder.path());
    let artifacts = folder.path().join("artifacts");
    fs::create_dir(&artifacts).unwrap();
    fs::write(artifacts.join("manifest.json"), "{}").unwrap();
    folder
}

#[test]
fn a_double_click_in_an_archive_folder_installs_nothing_and_prints_the_command_to_type() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    let folder = archive_folder();
    harness.executable_dir = Some(folder.path().to_path_buf());

    let outcome = harness.run(&[], "y\n\n");

    assert_eq!(outcome.exit, Exit::Usage, "{}{}", outcome.out, outcome.err);
    assert_eq!(outcome.exit.code(), 2);
    assert!(
        outcome.err.contains(
            "This folder is an offline archive, and a double-click does not use it. Open a command prompt and type:"
        ),
        "{}",
        outcome.err
    );
    let program = folder.path().join("winforge.exe");
    let command = format!(
        "\"{}\" install --from \"{}\"",
        program.display(),
        folder.path().display()
    );
    assert!(outcome.err.contains(&command), "{}", outcome.err);
    assert!(!outcome.out.contains("Found"), "{}", outcome.out);
    assert!(
        harness
            .installer
            .as_ref()
            .unwrap()
            .installs
            .lock()
            .unwrap()
            .is_empty()
    );
    assert!(!harness.receipts_dir().exists());
}

#[test]
fn the_archive_refusal_is_worded_in_french_with_the_french_language() {
    let mut harness = Harness::new();
    let folder = archive_folder();
    harness.executable_dir = Some(folder.path().to_path_buf());

    let outcome = harness.run_in("fr", &[], "");

    assert_eq!(outcome.exit, Exit::Usage, "{}{}", outcome.out, outcome.err);
    assert!(
        outcome.err.contains(
            "Ce dossier est une archive hors ligne, et un double-clic ne l'utilise pas. Ouvrez une invite de commandes et tapez :"
        ),
        "{}",
        outcome.err
    );
    assert!(outcome.err.contains(" install --from "), "{}", outcome.err);
    assert!(
        outcome.err.contains("Dans PowerShell : & \""),
        "{}",
        outcome.err
    );
}

#[test]
fn an_archive_folder_is_refused_only_when_no_command_is_given() {
    let mut harness = Harness::new();
    let folder = archive_folder();
    harness.executable_dir = Some(folder.path().to_path_buf());

    let outcome = harness.run(&["list"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!outcome.err.contains("offline archive"), "{}", outcome.err);
}

#[test]
fn a_console_that_a_person_is_at_waits_for_enter_when_no_command_was_given() {
    let mut harness = Harness::new();
    let empty = tempfile::tempdir().unwrap();
    harness.executable_dir = Some(empty.path().to_path_buf());

    let outcome = harness.run_tty("en", &[], "\n");

    assert_eq!(outcome.exit, Exit::Usage, "{}{}", outcome.out, outcome.err);
    assert!(
        outcome.out.contains("Press Enter to close this window."),
        "{}",
        outcome.out
    );

    let french = harness.run_tty("fr", &[], "\n");
    assert_eq!(french.exit, Exit::Usage);
    assert!(
        french
            .out
            .contains("Appuyez sur Entrée pour fermer cette fenêtre."),
        "{}",
        french.out
    );
}

#[test]
fn the_console_waits_after_the_archive_refusal_and_keeps_the_exit_code() {
    let mut harness = Harness::new();
    let folder = archive_folder();
    harness.executable_dir = Some(folder.path().to_path_buf());

    let outcome = harness.run_tty("en", &[], "\n");

    assert_eq!(outcome.exit, Exit::Usage);
    assert!(
        outcome.out.contains("Press Enter to close this window."),
        "{}",
        outcome.out
    );
}

#[test]
fn the_console_never_waits_for_a_script_for_json_or_for_a_command() {
    let mut harness = Harness::new();
    let empty = tempfile::tempdir().unwrap();
    harness.executable_dir = Some(empty.path().to_path_buf());

    let script = harness.run(&[], "");
    assert!(
        !script.out.contains("Press Enter to close this window."),
        "{}",
        script.out
    );

    let json = harness.run_tty("en", &["--json"], "");
    assert!(
        !json.out.contains("Press Enter to close this window."),
        "{}",
        json.out
    );
    let command = harness.run_tty("en", &["list"], "");
    assert!(
        !command.out.contains("Press Enter to close this window."),
        "{}",
        command.out
    );
}

#[test]
fn a_clean_resume_discards_the_download_folder_of_the_run_it_carried_on() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    harness.appears_after_install.insert("7-Zip");
    let stopped = "20261201T000000999Z";
    let leftover = winforge_engine::DownloadOptions::default()
        .work_root
        .join(stopped);
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("left-over.exe"), b"MZ").unwrap();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(stopped, "2026-12-01T00:05:00Z", &["7-zip"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(!leftover.exists(), "the stopped run's folder must be gone");
}

#[test]
fn the_lock_is_free_while_the_console_waits_for_enter_after_a_double_click() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    let folder = tempfile::tempdir().unwrap();
    write_profile(folder.path());
    harness.executable_dir = Some(folder.path().to_path_buf());
    let free = std::rc::Rc::new(std::cell::Cell::new(None));
    // The first read is the question, the second is the wait for Enter.
    let mut input = ActsWhenAsked::after(
        1,
        "y

",
        {
            let directory = harness.receipts_dir();
            let free = std::rc::Rc::clone(&free);
            move || free.set(Some(winforge_engine::acquire_run_lock(&directory).is_ok()))
        },
    );

    let outcome = harness.run_reading("en", &[], false, &mut input);

    assert!(
        outcome.out.contains("Press Enter to close this window."),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(free.get(), Some(true), "the lock was held during the wait");
}

/// The folder of the saved profiles of a harness.
fn saved_folder(harness: &Harness) -> PathBuf {
    harness.locations().saved_profiles
}

/// A saved profile written by hand, as a person who copied a folder in would.
fn write_saved(harness: &Harness, folder: &str, declared: &str, apps: &[&str]) -> PathBuf {
    let directory = saved_folder(harness).join(folder);
    fs::create_dir_all(&directory).unwrap();
    let mut text = format!("format = 1\nname = \"{declared}\"\ndescription = \"by hand\"\n");
    for app in apps {
        text.push_str("\n[[applications]]\napp_id = \"");
        text.push_str(app);
        text.push_str("\"\n");
    }
    let file = directory.join("profile.toml");
    fs::write(&file, text).unwrap();
    file
}

fn profile_entries(harness: &Harness) -> Vec<ProfileListEntry> {
    let outcome = harness.run(&["--json", "profiles"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    serde_json::from_value(envelope_payload(&outcome.out, "profiles")).unwrap()
}

#[test]
fn profiles_lists_the_shipped_ones_first_and_then_the_saved_ones_with_their_origin() {
    let harness = Harness::new();
    let file = write_saved(&harness, "mine", "mine", &["vlc", "7-zip"]);
    let entries = profile_entries(&harness);
    assert!(
        entries
            .iter()
            .take(SHIPPED_PROFILES.len())
            .all(|entry| entry.origin == ProfileOrigin::Shipped
                && entry.path.is_none()
                && entry.problem.is_none())
    );
    let mine = entries.last().unwrap();
    assert_eq!(mine.name.as_str(), "mine");
    assert_eq!(mine.origin, ProfileOrigin::User);
    assert_eq!(mine.path.as_deref(), Some(file.as_path()));
    assert_eq!(mine.applications, 2);
    assert!(mine.problem.is_none());

    let text = harness.run(&["profiles"], "");
    assert_eq!(text.exit, Exit::Success, "{}", text.err);
    assert!(text.out.contains("mine"), "{}", text.out);
    assert!(text.out.contains("saved"), "{}", text.out);
}

#[test]
fn bare_profiles_with_no_saved_profile_lists_only_the_shipped_ones() {
    let harness = Harness::new();
    let entries = profile_entries(&harness);
    assert_eq!(entries.len(), SHIPPED_PROFILES.len());
}

#[test]
fn an_unusable_saved_profile_is_listed_with_its_problem_and_no_application() {
    let harness = Harness::new();
    write_saved(&harness, "ghost", "ghost", &["no-such-application"]);
    write_saved(&harness, "blank", "blank", &[]);
    let directory = saved_folder(&harness).join("broken");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("profile.toml"), "this is = = not toml").unwrap();

    let entries = profile_entries(&harness);
    for name in ["ghost", "blank", "broken"] {
        let entry = entries
            .iter()
            .find(|entry| entry.name.as_str() == name)
            .unwrap_or_else(|| panic!("{name} was dropped"));
        assert_eq!(entry.origin, ProfileOrigin::User, "{name}");
        assert_eq!(entry.applications, 0, "{name}");
        assert!(entry.problem.is_some(), "{name}");
    }
}

#[test]
fn profiles_save_creates_a_profile_in_the_store() {
    let harness = Harness::new();
    let outcome = harness.run(&["profiles", "save", "mine", "--from", "office", "vlc"], "");
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let file = saved_folder(&harness).join("mine").join("profile.toml");
    assert!(outcome.out.contains("mine"), "{}", outcome.out);
    let saved = read_profile(&file).unwrap();
    assert_eq!(saved.name.as_str(), "mine");
    assert!(saved.inherits.is_empty());
    let held: Vec<String> = saved
        .applications
        .iter()
        .map(|entry| entry.app_id.to_string())
        .collect();
    let mut wanted = ticked_by("office");
    if !wanted.contains(&"vlc".to_owned()) {
        wanted.push("vlc".to_owned());
    }
    assert_eq!(held, wanted);
    let office = shipped_catalog()
        .unwrap()
        .profile(&ProfileName::new("office").unwrap())
        .unwrap()
        .description
        .clone();
    assert_eq!(saved.description, office, "the description follows --from");
}

#[test]
fn profiles_save_refuses_a_shipped_name_a_reserved_name_and_an_existing_one() {
    let harness = Harness::new();
    let shipped = harness.run(&["profiles", "save", "office", "vlc"], "");
    assert_eq!(shipped.exit, Exit::Failure);
    assert!(
        shipped.err.contains("ships with the program"),
        "{}",
        shipped.err
    );

    let reserved = harness.run(&["profiles", "save", "con", "vlc"], "");
    assert_eq!(reserved.exit, Exit::Failure);
    assert!(reserved.err.contains("reserves"), "{}", reserved.err);

    assert_eq!(
        harness.run(&["profiles", "save", "mine", "vlc"], "").exit,
        Exit::Success
    );
    let again = harness.run(&["profiles", "save", "mine", "7-zip"], "");
    assert_eq!(again.exit, Exit::Failure);
    assert!(again.err.contains("--update"), "{}", again.err);
    let file = saved_folder(&harness).join("mine").join("profile.toml");
    assert_eq!(read_profile(&file).unwrap().applications.len(), 1);
}

#[test]
fn profiles_save_refuses_an_empty_selection_and_an_unknown_typed_application() {
    let harness = Harness::new();
    let nothing = harness.run(&["profiles", "save", "mine"], "");
    assert_eq!(nothing.exit, Exit::Failure);
    let all_removed = harness.run(&["profiles", "save", "mine", "vlc", "--without", "vlc"], "");
    assert_eq!(all_removed.exit, Exit::Failure);
    let unknown = harness.run(&["profiles", "save", "mine", "no-such-application"], "");
    assert_eq!(unknown.exit, Exit::Failure);
    assert!(
        unknown.err.contains("no-such-application"),
        "{}",
        unknown.err
    );
    assert!(!saved_folder(&harness).join("mine").exists());
}

#[test]
fn profiles_save_without_takes_applications_out() {
    let harness = Harness::new();
    let outcome = harness.run(
        &[
            "profiles",
            "save",
            "mine",
            "vlc",
            "7-zip",
            "--without",
            "vlc",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let file = saved_folder(&harness).join("mine").join("profile.toml");
    let held: Vec<String> = read_profile(&file)
        .unwrap()
        .applications
        .iter()
        .map(|entry| entry.app_id.to_string())
        .collect();
    assert_eq!(held, ["7-zip"]);
}

#[test]
fn profiles_save_update_needs_an_existing_saved_profile_and_rewrites_it() {
    let harness = Harness::new();
    let missing = harness.run(&["profiles", "save", "mine", "vlc", "--update"], "");
    assert_eq!(missing.exit, Exit::Failure);
    assert!(missing.err.contains("No saved profile"), "{}", missing.err);

    let created = harness.run(
        &["profiles", "save", "mine", "vlc", "--description", "first"],
        "",
    );
    assert_eq!(created.exit, Exit::Success, "{}", created.err);
    let updated = harness.run(&["profiles", "save", "mine", "7-zip", "--update"], "");
    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    let file = saved_folder(&harness).join("mine").join("profile.toml");
    let saved = read_profile(&file).unwrap();
    assert_eq!(
        saved.description, "first",
        "an update keeps the description"
    );
    let held: Vec<String> = saved
        .applications
        .iter()
        .map(|entry| entry.app_id.to_string())
        .collect();
    assert_eq!(held, ["vlc", "7-zip"], "an update adds to what was ticked");
}

/// A saved profile that inherits the shipped `office` and declares `own` itself.
fn write_inheriting(harness: &Harness, own: &str) -> PathBuf {
    let directory = saved_folder(harness).join("inh");
    fs::create_dir_all(&directory).unwrap();
    let file = directory.join("profile.toml");
    fs::write(
        &file,
        format!(
            "format = 1\nname = \"inh\"\ndescription = \"by hand\"\ninherits = [\"office\"]\n{own}"
        ),
    )
    .unwrap();
    file
}

#[test]
fn profiles_save_update_keeps_what_the_saved_profile_inherits() {
    let harness = Harness::new();
    let file = write_inheriting(
        &harness,
        "\n[[applications]]\napp_id = \"vlc\"\nselected = true\n",
    );
    let updated = harness.run(&["profiles", "save", "inh", "git", "--update"], "");
    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    let saved = read_profile(&file).unwrap();
    assert_eq!(saved.inherits, vec![ProfileName::new("office").unwrap()]);
    let resolved = shipped_catalog()
        .map(|mut catalog| {
            catalog.insert_profile(saved.clone());
            catalog.resolve_profile(&saved.name).unwrap()
        })
        .unwrap();
    let ticked: BTreeSet<String> = resolved
        .selected()
        .map(|entry| entry.app_id.to_string())
        .collect();
    let mut wanted: BTreeSet<String> = ticked_by("office").into_iter().collect();
    wanted.insert("vlc".to_owned());
    wanted.insert("git".to_owned());
    assert_eq!(ticked, wanted, "the inherited ticks are still there");
}

#[test]
fn profiles_save_update_accepts_a_profile_whose_own_lines_are_all_unticked() {
    let harness = Harness::new();
    let file = write_inheriting(
        &harness,
        "\n[[applications]]\napp_id = \"vlc\"\nselected = true\n",
    );

    let updated = harness.run(
        &["profiles", "save", "inh", "--update", "--without", "vlc"],
        "",
    );

    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    let saved = read_profile(&file).unwrap();
    assert!(!saved.applications.is_empty());
    assert!(saved.applications.iter().all(|entry| !entry.selected));
    assert_eq!(saved.inherits, vec![ProfileName::new("office").unwrap()]);
}

#[test]
fn profiles_save_update_without_everything_it_resolves_to_is_refused() {
    let harness = Harness::new();
    let file = write_inheriting(&harness, "");
    let before = fs::read_to_string(&file).unwrap();
    let inherited = ticked_by("office");
    let mut arguments = vec!["profiles", "save", "inh", "--update"];
    for id in &inherited {
        arguments.extend(["--without", id.as_str()]);
    }

    let refused = harness.run(&arguments, "");

    assert_eq!(refused.exit, Exit::Failure, "{}", refused.out);
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn profiles_save_update_counts_the_settings_a_profile_inherits() {
    let harness = Harness::new();
    let overlay = harness.root.path().join("overlay");
    fs::create_dir_all(overlay.join("profiles")).unwrap();
    fs::write(
        overlay.join("profiles").join("tidy.toml"),
        "format = 2\nname = \"tidy\"\ndescription = \"ticks a setting\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n",
    )
    .unwrap();
    let directory = saved_folder(&harness).join("heir");
    fs::create_dir_all(&directory).unwrap();
    let file = directory.join("profile.toml");
    fs::write(
        &file,
        "format = 2\nname = \"heir\"\ndescription = \"by hand\"\ninherits = [\"tidy\"]\n",
    )
    .unwrap();

    let updated = harness.run(
        &[
            "--catalog",
            arg(&overlay),
            "profiles",
            "save",
            "heir",
            "--update",
            "--description",
            "changed",
        ],
        "",
    );

    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    assert!(
        updated.out.contains("holds 0 applications and 1 setting."),
        "{}",
        updated.out
    );
    assert_eq!(read_profile(&file).unwrap().description, "changed");
}

#[test]
fn profiles_save_update_with_a_description_replaces_the_description() {
    let harness = Harness::new();
    let file = write_inheriting(
        &harness,
        "\n[[applications]]\napp_id = \"vlc\"\nselected = true\n",
    );
    let updated = harness.run(
        &[
            "profiles",
            "save",
            "inh",
            "git",
            "--update",
            "--description",
            "changed",
        ],
        "",
    );
    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    assert_eq!(read_profile(&file).unwrap().description, "changed");
}

#[test]
fn profiles_save_update_keeps_the_priority_of_a_declared_entry() {
    let harness = Harness::new();
    let file = write_inheriting(
        &harness,
        "\n[[applications]]\napp_id = \"vlc\"\nselected = true\npriority = 5\n",
    );
    let updated = harness.run(&["profiles", "save", "inh", "git", "--update"], "");
    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    let saved = read_profile(&file).unwrap();
    let vlc = saved
        .applications
        .iter()
        .find(|entry| entry.app_id.as_str() == "vlc")
        .expect("vlc is still declared");
    assert_eq!(vlc.priority.map(Priority::get), Some(5));
}

#[test]
fn profiles_save_update_starts_from_the_ticks_already_saved() {
    let harness = Harness::new();
    let created = harness.run(
        &["profiles", "save", "family", "--from", "office", "vlc"],
        "",
    );
    assert_eq!(created.exit, Exit::Success, "{}", created.err);
    let file = saved_folder(&harness).join("family").join("profile.toml");
    let ids_of = |file: &Path| -> Vec<String> {
        read_profile(file)
            .unwrap()
            .applications
            .iter()
            .filter(|entry| entry.selected)
            .map(|entry| entry.app_id.to_string())
            .collect()
    };
    let before = ids_of(&file);
    assert!(before.contains(&"vlc".to_owned()));

    let updated = harness.run(&["profiles", "save", "family", "git", "--update"], "");
    assert_eq!(updated.exit, Exit::Success, "{}", updated.err);
    let after = ids_of(&file);
    let mut expected = before.clone();
    if !expected.contains(&"git".to_owned()) {
        expected.push("git".to_owned());
    }
    assert_eq!(
        after, expected,
        "the earlier ticks are kept and git is added"
    );

    let removed = harness.run(
        &["profiles", "save", "family", "--update", "--without", "vlc"],
        "",
    );
    assert_eq!(removed.exit, Exit::Success, "{}", removed.err);
    assert!(!ids_of(&file).contains(&"vlc".to_owned()));
    assert!(ids_of(&file).contains(&"git".to_owned()));

    let replaced = harness.run(
        &["profiles", "save", "family", "--update", "--from", "office"],
        "",
    );
    assert_eq!(replaced.exit, Exit::Success, "{}", replaced.err);
    assert_eq!(
        ids_of(&file),
        ticked_by("office"),
        "--from replaces the selection"
    );
}

#[test]
fn profiles_rename_onto_a_saved_name_does_not_suggest_update() {
    let harness = Harness::new();
    for name in ["one", "two"] {
        assert_eq!(
            harness.run(&["profiles", "save", name, "vlc"], "").exit,
            Exit::Success
        );
    }
    let refused = harness.run(&["profiles", "rename", "one", "two"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(refused.err.contains("already named"), "{}", refused.err);
    assert!(!refused.err.contains("--update"), "{}", refused.err);
}

#[test]
fn profiles_save_says_which_applications_install_for_the_account_only() {
    let harness = Harness::new();
    let outcome = harness.run(&["profiles", "save", "chat", "discord"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("installed only for the account running WinForge"),
        "{}",
        outcome.out
    );
    let plain = harness.run(&["profiles", "save", "plain", "7-zip"], "");
    assert!(!plain.out.contains("only for the account"), "{}", plain.out);
}

#[test]
fn profiles_save_speaks_french_when_asked() {
    let harness = Harness::new();
    let outcome = harness.run_as("fr", &["profiles", "save", "mine", "vlc"], "", false);
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(outcome.out.contains("enregistré"), "{}", outcome.out);
    let refused = harness.run_as("fr", &["profiles", "save", "office", "vlc"], "", false);
    assert_eq!(refused.exit, Exit::Failure);
    assert!(
        refused.err.contains("fourni avec le programme"),
        "{}",
        refused.err
    );
}

#[test]
fn profiles_rename_moves_a_saved_profile_and_refuses_a_shipped_name() {
    let harness = Harness::new();
    assert_eq!(
        harness.run(&["profiles", "save", "mine", "vlc"], "").exit,
        Exit::Success
    );
    let refused = harness.run(&["profiles", "rename", "mine", "office"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(saved_folder(&harness).join("mine").exists());

    let renamed = harness.run(&["profiles", "rename", "mine", "yours"], "");
    assert_eq!(renamed.exit, Exit::Success, "{}", renamed.err);
    assert!(!saved_folder(&harness).join("mine").exists());
    let file = saved_folder(&harness).join("yours").join("profile.toml");
    assert_eq!(read_profile(&file).unwrap().name.as_str(), "yours");

    let unknown = harness.run(&["profiles", "rename", "nobody", "somebody"], "");
    assert_eq!(unknown.exit, Exit::Failure);
}

#[test]
fn profiles_delete_removes_with_yes_and_keeps_the_file_without_an_answer() {
    let harness = Harness::new();
    assert_eq!(
        harness.run(&["profiles", "save", "mine", "vlc"], "").exit,
        Exit::Success
    );
    let folder = saved_folder(&harness).join("mine");

    let declined = harness.run(&["profiles", "delete", "mine"], "");
    assert_eq!(declined.exit, Exit::Declined, "{}", declined.err);
    assert!(folder.join("profile.toml").exists());
    let said_no = harness.run(&["profiles", "delete", "mine"], "n\n");
    assert_eq!(said_no.exit, Exit::Declined);
    assert!(folder.join("profile.toml").exists());

    let removed = harness.run(&["profiles", "delete", "mine", "--yes"], "");
    assert_eq!(removed.exit, Exit::Success, "{}", removed.err);
    assert!(!folder.exists());
    let again = harness.run(&["profiles", "delete", "mine", "--yes"], "");
    assert_eq!(again.exit, Exit::Failure);
}

#[test]
fn profiles_delete_reaches_an_unreadable_profile_by_its_folder_name() {
    let harness = Harness::new();
    let directory = saved_folder(&harness).join("broken");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("profile.toml"), "this is = = not toml").unwrap();
    let removed = harness.run(&["profiles", "delete", "broken", "--yes"], "");
    assert_eq!(removed.exit, Exit::Success, "{}", removed.err);
    assert!(!directory.join("profile.toml").exists());
}

#[test]
fn profiles_delete_reaches_an_unreadable_profile_by_the_name_it_is_listed_under() {
    let harness = Harness::new();
    let directory = saved_folder(&harness).join("Broken Folder");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("profile.toml"), "this is = = not toml").unwrap();
    let listed = harness.run(&["profiles"], "");
    assert!(listed.out.contains("broken-folder"), "{}", listed.out);
    let removed = harness.run(&["profiles", "delete", "broken-folder", "--yes"], "");
    assert_eq!(removed.exit, Exit::Success, "{}", removed.err);
    assert!(!directory.join("profile.toml").exists());
}

/// A saved profile that names an application twice is refused when it is read, so it declares
/// no name and only its folder designates it. Returns its file and its text.
fn write_repeated(harness: &Harness, folder: &str) -> (PathBuf, String) {
    let file = write_saved(harness, folder, folder, &["vlc", "vlc"]);
    let text = fs::read_to_string(&file).unwrap();
    (file, text)
}

/// The whole sentence a refusal of that file is worded with.
fn repeated_refusal(file: &Path) -> String {
    format!(
        "This profile could not be used: The profile {} names the application vlc twice. \
         Keep one of the two lines.",
        file.display()
    )
}

#[test]
fn install_by_the_name_of_a_refused_saved_profile_says_why_instead_of_not_knowing_it() {
    let harness = Harness::new();
    let (file, text) = write_repeated(&harness, "mine");
    let refused = harness.run(&["install", "--profile", "mine", "--dry-run"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(
        refused.err.contains(&repeated_refusal(&file)),
        "{}",
        refused.err
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn profiles_save_update_of_a_refused_saved_profile_says_why_and_leaves_the_file() {
    let harness = Harness::new();
    let (file, text) = write_repeated(&harness, "mine");
    let refused = harness.run(&["profiles", "save", "mine", "7-zip", "--update"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(
        refused.err.contains(&repeated_refusal(&file)),
        "{}",
        refused.err
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn profiles_rename_of_a_refused_saved_profile_says_why_and_leaves_the_file() {
    let harness = Harness::new();
    let (file, text) = write_repeated(&harness, "mine");
    let refused = harness.run(&["profiles", "rename", "mine", "yours"], "");
    assert_eq!(refused.exit, Exit::Failure);
    assert!(
        refused.err.contains(&repeated_refusal(&file)),
        "{}",
        refused.err
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert!(!saved_folder(&harness).join("yours").exists());
}

#[test]
fn a_catalog_profile_wins_over_a_refused_saved_folder_of_the_same_name() {
    let harness = Harness::new();
    write_repeated(&harness, "office");
    let dry = harness.run(&["plan", "--profile", "office"], "");
    assert_eq!(dry.exit, Exit::Success, "{}", dry.err);
}

#[test]
fn a_saved_profile_name_is_accepted_by_plan_and_install() {
    let harness = Harness::new();
    assert_eq!(
        harness.run(&["profiles", "save", "mine", "7-zip"], "").exit,
        Exit::Success
    );
    let plan = harness.run(&["--json", "plan", "--profile", "mine"], "");
    assert_eq!(plan.exit, Exit::Success, "{}", plan.err);
    assert!(plan.out.contains("7-zip"), "{}", plan.out);

    let dry = harness.run(&["install", "--profile", "mine", "--dry-run"], "");
    assert_eq!(dry.exit, Exit::Success, "{}", dry.err);
}

#[test]
fn a_saved_folder_declaring_a_shipped_name_makes_that_name_an_ambiguity() {
    let harness = Harness::new();
    write_saved(&harness, "sneaky", "office", &["vlc"]);
    let plan = harness.run(&["plan", "--profile", "office"], "");
    assert_eq!(plan.exit, Exit::Failure);
    assert!(
        plan.err
            .contains("both a profile of the catalog and a saved profile"),
        "{}",
        plan.err
    );
    // The path of the file is still a way to say which one is meant.
    let file = saved_folder(&harness).join("sneaky").join("profile.toml");
    let by_path = harness.run(&["plan", "--profile", arg(&file)], "");
    assert_eq!(by_path.exit, Exit::Success, "{}", by_path.err);
}

#[test]
fn two_saved_folders_declaring_one_name_are_an_ambiguity_that_lists_the_files() {
    let harness = Harness::new();
    write_saved(&harness, "one", "twin", &["vlc"]);
    write_saved(&harness, "two", "twin", &["7-zip"]);
    let plan = harness.run(&["plan", "--profile", "twin"], "");
    assert_eq!(plan.exit, Exit::Failure);
    assert!(plan.err.contains("Several saved profiles"), "{}", plan.err);
    assert!(plan.err.contains("one"), "{}", plan.err);
}

// ---------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------

/// The key the two Explorer settings are expected under. Written here on purpose and not read
/// from the catalog: a seed that followed the catalog would follow a typo in it.
const EXPLORER_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
/// The key of the console font setting, written here for the same reason.
const CONSOLE_KEY: &str = "Console";

/// The cell of a value in the fake registry.
fn registry_cell(hive: &str, key: &str, name: &str) -> String {
    format!("{hive}\\{key}\\{name}")
}

/// The cell where the shipped setting that owns `name` is expected to write.
fn expected_cell(name: &str) -> String {
    let key = if name == "FaceName" {
        CONSOLE_KEY
    } else {
        EXPLORER_KEY
    };
    registry_cell("HKCU", key, name)
}

const SHIPPED_SETTINGS: [&str; 3] = [
    "compact-explorer-view",
    "console-font-consolas",
    "show-file-extensions",
];

/// Puts all three shipped settings at the value they want.
fn seed_every_setting_as_wanted(registry: &FakeRegistry) {
    registry.seed("UseCompactMode", RegistryValue::Dword { value: 1 });
    registry.seed(
        "FaceName",
        RegistryValue::Sz {
            value: "Consolas".to_owned(),
        },
    );
    registry.seed("HideFileExt", RegistryValue::Dword { value: 0 });
}

/// The entry of `settings_id` in a `settings` payload.
fn setting_entry<'a>(payload: &'a serde_json::Value, settings_id: &str) -> &'a serde_json::Value {
    payload
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["setting_id"] == settings_id)
        .unwrap_or_else(|| panic!("no {settings_id} in {payload}"))
}

#[test]
fn bare_settings_lists_the_three_shipped_settings_and_reads_nothing() {
    let harness = Harness::new();
    for arguments in [&["settings"][..], &["settings", "list"][..]] {
        let outcome = harness.run(arguments, "");
        assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
        for id in SHIPPED_SETTINGS {
            assert!(outcome.out.contains(id), "{id} missing: {}", outcome.out);
        }
    }
    let json = harness.run(&["--json", "settings"], "");
    let payload = envelope_payload(&json.out, "settings");
    assert_eq!(payload.as_array().unwrap().len(), 3, "{}", json.out);
    let entry = setting_entry(&payload, "show-file-extensions");
    assert!(entry.get("in_place").is_none(), "{entry}");
    assert!(entry.get("read_failure").is_none(), "{entry}");
    assert!(entry.get("already_holds").is_none(), "{entry}");
    assert_eq!(harness.registry.reads(), 0);
}

/// Where each shipped setting writes, read from the committed catalog file and from nothing
/// the test declares, as the status of the command line reports it.
#[test]
fn the_location_each_shipped_setting_reports_comes_from_the_committed_catalog_file() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("catalog")
        .join("settings");
    let mut files = Vec::new();
    files_with_extension(&folder, "toml", &mut files);
    assert_eq!(
        files.len(),
        SHIPPED_SETTINGS.len(),
        "the catalog folder and SHIPPED_SETTINGS disagree: {files:?}"
    );
    let harness = Harness::new();
    let json = harness.run(&["--json", "settings", "status"], "");
    let payload = envelope_payload(&json.out, "settings");
    for id in SHIPPED_SETTINGS {
        let declared =
            winforge_core::catalog::toml_io::read_setting(&folder.join(format!("{id}.toml")))
                .unwrap();
        let entry = setting_entry(&payload, id);
        assert_eq!(entry["hive"], declared.hive.to_string(), "{id}: {entry}");
        assert_eq!(
            entry["key_path"],
            declared.key_path.as_str(),
            "{id}: {entry}"
        );
        assert_eq!(
            entry["value_name"],
            declared.value_name.as_str(),
            "{id}: {entry}"
        );
        assert_eq!(
            entry["wanted"],
            serde_json::to_value(&declared.wanted).unwrap(),
            "{id}: {entry}"
        );
    }
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn status_reports_a_value_already_correct_one_that_differs_and_an_absent_one() {
    let harness = Harness::new();
    harness
        .registry
        .seed("HideFileExt", RegistryValue::Dword { value: 0 });
    harness
        .registry
        .seed("UseCompactMode", RegistryValue::Dword { value: 0 });

    let text = harness.run(&["settings", "status"], "");
    assert_eq!(text.exit, Exit::Success, "{}", text.err);
    assert!(
        text.out
            .contains("In place: the number 0. Already as wanted"),
        "{}",
        text.out
    );
    assert!(
        text.out
            .contains("In place: no value. It would be changed."),
        "{}",
        text.out
    );

    let json = harness.run(&["--json", "settings", "status"], "");
    let payload = envelope_payload(&json.out, "settings");
    let holds = setting_entry(&payload, "show-file-extensions");
    assert_eq!(holds["already_holds"], true, "{holds}");
    assert_eq!(holds["in_place"]["kind"], "present", "{holds}");
    let differs = setting_entry(&payload, "compact-explorer-view");
    assert_eq!(differs["already_holds"], false, "{differs}");
    let absent = setting_entry(&payload, "console-font-consolas");
    assert_eq!(absent["already_holds"], false, "{absent}");
    assert_eq!(absent["in_place"]["kind"], "absent", "{absent}");
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn status_says_why_a_value_could_not_be_read() {
    let harness = Harness::new();
    harness.registry.make_unreadable("FaceName");
    let json = harness.run(
        &["--json", "settings", "status", "console-font-consolas"],
        "",
    );
    let payload = envelope_payload(&json.out, "settings");
    let entry = setting_entry(&payload, "console-font-consolas");
    assert_eq!(entry["read_failure"], "access denied", "{entry}");
    assert!(entry.get("in_place").is_none(), "{entry}");
    assert!(entry.get("already_holds").is_none(), "{entry}");
    let text = harness.run(&["settings", "status", "console-font-consolas"], "");
    assert!(
        text.out.contains("Cannot be read: access denied"),
        "{}",
        text.out
    );
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn status_of_one_setting_is_scoped_to_it() {
    let harness = Harness::new();
    let json = harness.run(
        &["--json", "settings", "status", "show-file-extensions"],
        "",
    );
    assert_eq!(json.exit, Exit::Success, "{}", json.err);
    let payload = envelope_payload(&json.out, "settings");
    assert_eq!(payload.as_array().unwrap().len(), 1, "{}", json.out);
    assert_eq!(harness.registry.reads(), 1);
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn an_unknown_setting_names_the_known_ones_and_writes_nothing() {
    let harness = Harness::new();
    for arguments in [
        &[
            "settings",
            "apply",
            "show-file-extensions",
            "no-such-setting",
            "--yes",
        ][..],
        &["settings", "status", "no-such-setting"][..],
    ] {
        let outcome = harness.run(arguments, "");
        assert_eq!(outcome.exit, Exit::Failure);
        assert!(outcome.err.contains("no-such-setting"), "{}", outcome.err);
        for id in SHIPPED_SETTINGS {
            assert!(outcome.err.contains(id), "{id} missing: {}", outcome.err);
        }
    }
    assert!(harness.registry.writes().is_empty());
    assert!(!harness.locations().settings_records.exists());
}

#[test]
fn apply_writes_only_what_differs_and_says_whose_registry_it_changes() {
    let harness = Harness::new();
    harness
        .registry
        .seed("HideFileExt", RegistryValue::Dword { value: 0 });

    let outcome = harness.run(&["settings", "apply", "--yes"], "");
    assert_eq!(outcome.exit, Exit::Usage, "ids are required");

    let outcome = harness.run(
        &[
            "settings",
            "apply",
            "show-file-extensions",
            "compact-explorer-view",
            "console-font-consolas",
            "--yes",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert_eq!(harness.registry.writes(), ["UseCompactMode", "FaceName"]);
    assert_eq!(
        harness.registry.value("UseCompactMode"),
        PreviousValue::Present {
            value: RegistryValue::Dword { value: 1 }
        }
    );
    assert!(
        outcome.out.contains("HKEY_CURRENT_USER of the account"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("No other account of this computer is changed."),
        "{}",
        outcome.out
    );
    assert!(
        outcome.out.contains("This run is elevated."),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("administrator"), "{}", outcome.out);
    assert!(outcome.out.contains("already"), "{}", outcome.out);
    assert!(outcome.out.contains("Written: 2."), "{}", outcome.out);
    let records = fs::read_dir(harness.locations().settings_records)
        .unwrap()
        .count();
    assert_eq!(records, 1);
}

#[test]
fn the_elevation_is_only_a_fact_beside_the_account_name() {
    let mut harness = Harness::new();
    harness.elevated = false;
    let outcome = harness.run(&["settings", "apply", "show-file-extensions", "--yes"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(!outcome.out.contains("elevated"), "{}", outcome.out);
    assert_eq!(harness.registry.writes(), ["HideFileExt"]);
}

#[test]
fn a_refused_question_writes_nothing_and_is_declined_after_the_account_was_said() {
    let harness = Harness::new();
    let outcome = harness.run(&["settings", "apply", "show-file-extensions"], "n\n");
    assert_eq!(outcome.exit, Exit::Declined, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("No other account of this computer is changed."),
        "{}",
        outcome.out
    );
    assert!(outcome.out.contains("Cancelled."), "{}", outcome.out);
    assert!(harness.registry.writes().is_empty());
    assert!(!harness.locations().settings_records.exists());
    // No answer at all is a refusal too.
    let silent = harness.run(&["settings", "apply", "show-file-extensions"], "");
    assert_eq!(silent.exit, Exit::Declined);
}

#[test]
fn a_failing_write_is_a_failure_and_the_record_is_still_printed_in_json() {
    let harness = Harness::new();
    harness.registry.make_unwritable("UseCompactMode");
    let outcome = harness.run(
        &[
            "--json",
            "settings",
            "apply",
            "compact-explorer-view",
            "show-file-extensions",
            "--yes",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "settings_run");
    // The record keeps its own format number inside the envelope's.
    assert_eq!(payload["format"], 1, "{}", outcome.out);
    let lines = payload["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "{}", outcome.out);
    assert_eq!(lines[0]["outcome"]["kind"], "failed", "{}", outcome.out);
    assert_eq!(lines[1]["outcome"]["kind"], "written", "{}", outcome.out);

    // The record on disk, read back, carries the previous value of the setting whose write
    // failed: the careful writer records before it writes.
    let folder = harness.locations().settings_records;
    let mut files = Vec::new();
    files_with_extension(&folder, "json", &mut files);
    assert_eq!(files.len(), 1, "{files:?}");
    let record = winforge_engine::read_settings_record(&files[0]).unwrap();
    assert_eq!(record.lines[0].previous, PreviousValue::Absent);
    assert_eq!(record.lines[0].written, RegistryValue::Dword { value: 1 });
    assert!(matches!(
        record.lines[0].outcome,
        winforge_core::setting_record::SettingOutcome::Failed { .. }
    ));
    assert_eq!(record.lines[1].previous, PreviousValue::Absent);
}

#[test]
fn show_reads_back_the_record_a_preceding_apply_wrote() {
    let harness = Harness::new();
    let applied = harness.run(
        &[
            "--json",
            "settings",
            "apply",
            "show-file-extensions",
            "--yes",
        ],
        "",
    );
    assert_eq!(applied.exit, Exit::Success, "{}", applied.err);
    let written = envelope_payload(&applied.out, "settings_run");
    let plan_id = written["plan_id"].as_str().unwrap().to_owned();

    let shown = harness.run(&["--json", "settings", "show", &plan_id], "");
    assert_eq!(shown.exit, Exit::Success, "{}", shown.err);
    assert_eq!(envelope_payload(&shown.out, "settings_run"), written);

    let text = harness.run(&["settings", "show", &plan_id], "");
    assert_eq!(text.exit, Exit::Success, "{}", text.err);
    assert!(text.out.contains(&plan_id), "{}", text.out);
    assert!(text.out.contains("Show file extensions"), "{}", text.out);
}

#[test]
fn show_refuses_what_is_not_a_plain_file_name_and_what_is_not_there() {
    let harness = Harness::new();
    // A real receipt sits where a traversal would land: beside the settings records, in the
    // receipts folder. A refusal must not read it, and must not print it.
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    for text in [
        "..",
        "../receipts/20261203T101500Z",
        "..\\receipts\\20261203T101500Z",
        "a/b",
        "20261203T101500Z",
    ] {
        let outcome = harness.run(&["settings", "show", text], "");
        assert!(!outcome.out.contains("7-Zip"), "{text}: {}", outcome.out);
        assert_eq!(outcome.exit, Exit::Failure, "{text}");
        assert!(
            outcome.err.contains("no settings record"),
            "{text}: {}",
            outcome.err
        );
    }
}

#[test]
fn the_explorer_line_appears_only_when_something_was_written() {
    let harness = Harness::new();
    seed_every_setting_as_wanted(&harness.registry);
    let already = harness.run(&["settings", "apply", "--yes", "show-file-extensions"], "");
    assert_eq!(already.exit, Exit::Success, "{}", already.err);
    assert!(harness.registry.writes().is_empty());
    assert!(!already.out.contains("is restarted"), "{}", already.out);

    let failing = Harness::new();
    failing.registry.make_unwritable("HideFileExt");
    let failed = failing.run(&["settings", "apply", "--yes", "show-file-extensions"], "");
    assert_eq!(failed.exit, Exit::Failure, "{}", failed.err);
    assert!(!failed.out.contains("is restarted"), "{}", failed.out);

    let writing = Harness::new();
    let written = writing.run(&["settings", "apply", "--yes", "show-file-extensions"], "");
    assert_eq!(written.exit, Exit::Success, "{}", written.err);
    assert!(written.out.contains("is restarted"), "{}", written.out);
}

#[test]
fn the_settings_commands_speak_french_when_asked() {
    let harness = Harness::new();
    let outcome = harness.run_in("fr", &["settings", "status", "show-file-extensions"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(outcome.out.contains("aucune valeur"), "{}", outcome.out);
    let refused = harness.run_in("fr", &["settings", "apply", "nope", "--yes"], "");
    assert!(
        refused
            .err
            .contains("Il n'existe pas de réglage nommé nope"),
        "{}",
        refused.err
    );
}

/// A profile file naming `apps` (all ticked) and `settings` (identifier and tick), written
/// into the harness folder, by hand as a person would.
fn write_settings_profile(
    harness: &Harness,
    file: &str,
    apps: &[&str],
    settings: &[(&str, bool)],
) -> PathBuf {
    let mut text = String::from("format = 2\nname = \"with-settings\"\n");
    for app in apps {
        text.push_str("\n[[applications]]\napp_id = \"");
        text.push_str(app);
        text.push_str("\"\n");
    }
    for (setting, selected) in settings {
        text.push_str("\n[[settings]]\nsetting_id = \"");
        text.push_str(setting);
        text.push_str("\"\nselected = ");
        text.push_str(&selected.to_string());
        text.push('\n');
    }
    let path = harness.root.path().join(file);
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn settings_apply_with_a_profile_writes_exactly_the_settings_it_ticks() {
    let harness = Harness::new();
    // The third one is named but unticked: nothing else can write a file like this.
    let file = write_settings_profile(
        &harness,
        "two-of-three.toml",
        &[],
        &[
            ("show-file-extensions", true),
            ("compact-explorer-view", true),
            ("console-font-consolas", false),
        ],
    );
    let outcome = harness.run(&["settings", "apply", "--profile", arg(&file), "--yes"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let mut written = harness.registry.writes();
    written.sort();
    assert_eq!(written, ["HideFileExt", "UseCompactMode"]);
}

#[test]
fn settings_apply_with_a_profile_that_ticks_no_setting_is_refused_and_writes_nothing() {
    let harness = Harness::new();
    let applications_only = write_settings_profile(&harness, "apps.toml", &["vlc"], &[]);
    let all_unticked = write_settings_profile(
        &harness,
        "unticked.toml",
        &["vlc"],
        &[("show-file-extensions", false)],
    );
    let nothing = write_settings_profile(&harness, "nothing.toml", &[], &[]);
    for file in [&applications_only, &all_unticked, &nothing] {
        let apply = harness.run(&["settings", "apply", "--profile", arg(file), "--yes"], "");
        let said = format!("{}{}", apply.out, apply.err);
        assert_eq!(apply.exit, Exit::Failure, "{said}");
        assert!(said.contains(arg(file)), "{said}");
        assert!(said.contains("ticks no setting"), "{said}");
        let status = harness.run(&["settings", "status", "--profile", arg(file)], "");
        assert_eq!(status.exit, Exit::Failure, "{}", status.err);
        assert!(status.err.contains("ticks no setting"), "{}", status.err);
    }
    assert!(
        harness.registry.writes().is_empty(),
        "no setting of the catalog was written"
    );
    assert!(!harness.locations().settings_records.exists());
}

#[test]
fn settings_with_a_profile_and_positional_identifiers_together_is_a_usage_error() {
    let harness = Harness::new();
    let file = write_settings_profile(&harness, "p.toml", &[], &[("show-file-extensions", true)]);
    for verb in ["apply", "status"] {
        let outcome = harness.run(
            &[
                "settings",
                verb,
                "--profile",
                arg(&file),
                "show-file-extensions",
            ],
            "",
        );
        assert_eq!(outcome.exit, Exit::Usage, "{verb}: {}", outcome.err);
    }
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn settings_status_with_a_profile_reports_only_the_settings_it_ticks() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "p.toml",
        &[],
        &[
            ("console-font-consolas", true),
            ("compact-explorer-view", false),
        ],
    );
    let outcome = harness.run(
        &["--json", "settings", "status", "--profile", arg(&file)],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "settings");
    let shown: Vec<&str> = payload
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["setting_id"].as_str().unwrap())
        .collect();
    assert_eq!(shown, ["console-font-consolas"]);
}

#[test]
fn a_setting_a_profile_names_that_the_catalog_lacks_is_refused_naming_the_profile() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "broken.toml",
        &[],
        &[("show-file-extensions", true), ("no-such-setting", true)],
    );
    let outcome = harness.run(&["settings", "apply", "--profile", arg(&file), "--yes"], "");
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(outcome.err.contains("no-such-setting"), "{}", outcome.err);
    assert!(outcome.err.contains(arg(&file)), "{}", outcome.err);
    assert!(
        !outcome.err.contains("There is no setting named"),
        "the sentence about a typed name is the wrong one: {}",
        outcome.err
    );
    assert!(
        harness.registry.writes().is_empty(),
        "one unknown name stops the run before any write"
    );
}

#[test]
fn save_profile_writes_the_settings_of_the_profile_it_starts_from() {
    let harness = Harness::new();
    let source = write_settings_profile(
        &harness,
        "source.toml",
        &["vlc"],
        &[
            ("show-file-extensions", true),
            ("console-font-consolas", false),
        ],
    );
    let file = harness.root.path().join("copy.toml");
    let outcome = harness.run(
        &[
            "save-profile",
            arg(&file),
            "--profile",
            arg(&source),
            "--name",
            "copy",
        ],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let saved = read_profile(&file).unwrap();
    assert_eq!(saved.format, Some(2));
    let settings: Vec<(&str, bool)> = saved
        .settings
        .iter()
        .map(|setting| (setting.setting_id.as_str(), setting.selected))
        .collect();
    assert_eq!(settings, [("show-file-extensions", true)]);
}

#[test]
fn install_with_a_profile_says_what_it_does_not_apply_and_applies_no_setting() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "mixed.toml",
        &["vlc"],
        &[
            ("show-file-extensions", true),
            ("compact-explorer-view", true),
        ],
    );
    let outcome = harness.run(&["install", "--profile", arg(&file), "--dry-run"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.out.contains("also names 2 settings"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains(&format!("winforge settings apply --profile {}", arg(&file))),
        "{}",
        outcome.out
    );
    assert!(harness.registry.writes().is_empty());

    let none = write_settings_profile(&harness, "plain.toml", &["vlc"], &[]);
    let quiet = harness.run(&["install", "--profile", arg(&none), "--dry-run"], "");
    assert!(!quiet.out.contains("also names"), "{}", quiet.out);
}

#[test]
fn plan_and_update_with_a_profile_say_what_they_do_not_apply_and_still_report() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "mixed.toml",
        &["vlc"],
        &[("show-file-extensions", true)],
    );
    for verb in ["plan", "update"] {
        let arguments: Vec<&str> = if verb == "plan" {
            vec![verb, "--profile", arg(&file)]
        } else {
            vec![verb, "--dry-run", "--profile", arg(&file)]
        };
        let outcome = harness.run(&arguments, "");
        assert!(
            outcome.out.contains("also names 1 setting."),
            "{verb}: {}{}",
            outcome.out,
            outcome.err
        );
        assert!(
            outcome
                .out
                .contains(&format!("winforge settings apply --profile {}", arg(&file))),
            "{verb}: {}",
            outcome.out
        );
        assert!(
            outcome.out.to_lowercase().contains("vlc"),
            "{verb} still reports the plan: {}",
            outcome.out
        );
        assert!(harness.registry.writes().is_empty());
    }
}

#[test]
fn install_with_a_profile_in_json_says_the_settings_line_on_the_error_stream() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "mixed.toml",
        &["vlc"],
        &[("show-file-extensions", true)],
    );
    let outcome = harness.run(
        &["--json", "install", "--profile", arg(&file), "--dry-run"],
        "",
    );
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.err.contains("also names 1 setting."),
        "{}",
        outcome.err
    );
    assert!(!outcome.out.contains("also names"), "{}", outcome.out);
    serde_json::from_str::<serde_json::Value>(&outcome.out)
        .unwrap_or_else(|error| panic!("not one JSON document: {error}: {}", outcome.out));
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn install_with_a_profile_that_names_only_settings_prints_the_line_and_is_not_refused() {
    let harness = Harness::new();
    let file = write_settings_profile(
        &harness,
        "only.toml",
        &[],
        &[("show-file-extensions", true)],
    );
    let outcome = harness.run(&["install", "--profile", arg(&file), "--yes"], "");
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("also names 1 setting."),
        "{}",
        outcome.out
    );
    assert!(harness.registry.writes().is_empty());
}

#[test]
fn a_profile_naming_nothing_at_all_is_still_refused_by_install() {
    let harness = Harness::new();
    let file = write_settings_profile(&harness, "nothing.toml", &[], &[]);
    let outcome = harness.run(&["install", "--profile", arg(&file), "--yes"], "");
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome.err.contains("Nothing is selected"),
        "{}",
        outcome.err
    );
}

/// A saved profile that names settings and no application.
fn write_saved_settings_only(harness: &Harness, folder: &str) -> PathBuf {
    let directory = saved_folder(harness).join(folder);
    fs::create_dir_all(&directory).unwrap();
    let file = directory.join("profile.toml");
    fs::write(
        &file,
        format!(
            "format = 2\nname = \"{folder}\"\ndescription = \"by hand\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n"
        ),
    )
    .unwrap();
    file
}

#[test]
fn a_saved_profile_naming_only_a_setting_is_listed_without_a_problem() {
    let harness = Harness::new();
    write_saved_settings_only(&harness, "explorer");
    let entries = profile_entries(&harness);
    let explorer = entries
        .iter()
        .find(|entry| entry.name.as_str() == "explorer")
        .expect("listed");
    assert_eq!(explorer.problem, None);
}

#[test]
fn profiles_save_keeps_the_settings_of_the_profile_it_starts_from_and_accepts_a_settings_only_one()
{
    let harness = Harness::new();
    write_saved_settings_only(&harness, "explorer");
    let outcome = harness.run(&["profiles", "save", "copy", "--from", "explorer"], "");
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let copy = read_profile(&saved_folder(&harness).join("copy").join("profile.toml")).unwrap();
    assert!(copy.applications.is_empty());
    assert_eq!(copy.settings.len(), 1);
}

#[test]
fn profiles_save_update_accepts_a_stored_profile_whose_only_ticks_are_settings() {
    let harness = Harness::new();
    let file = write_saved_settings_only(&harness, "explorer");

    let outcome = harness.run(&["profiles", "save", "explorer", "--update"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let kept = read_profile(&file).unwrap();
    assert!(kept.applications.is_empty());
    assert_eq!(kept.settings.len(), 1, "the saved setting is kept");
    assert!(
        outcome.out.contains("holds 0 applications and 1 setting."),
        "{}",
        outcome.out
    );
}

#[test]
fn profiles_save_update_reports_the_settings_the_profile_ticks_in_both_languages_and_in_json() {
    let harness = Harness::new();
    write_saved_settings_only(&harness, "explorer");
    // A profile that names a second setting without ticking it: the update keeps the entry,
    // and the count is the ticked ones only.
    let directory = saved_folder(&harness).join("mixed");
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("profile.toml"),
        "format = 2\nname = \"mixed\"\ndescription = \"by hand\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n\n[[settings]]\nsetting_id = \"compact-explorer-view\"\nselected = false\n",
    )
    .unwrap();

    let english = harness.run(&["profiles", "save", "explorer", "--update"], "");
    assert_eq!(
        english.exit,
        Exit::Success,
        "{}{}",
        english.out,
        english.err
    );
    assert!(
        english.out.contains("holds 0 applications and 1 setting."),
        "{}",
        english.out
    );
    let french = harness.run_in("fr", &["profiles", "save", "explorer", "--update"], "");
    assert!(
        french.out.contains("contient 0 application et 1 réglage."),
        "{}",
        french.out
    );
    let json = harness.run(&["--json", "profiles", "save", "mixed", "--update"], "");
    assert_eq!(json.exit, Exit::Success, "{}{}", json.out, json.err);
    let saved: SavedProfile =
        serde_json::from_value(envelope_payload(&json.out, "profile")).unwrap();
    assert_eq!((saved.applications, saved.settings), (0, 1));
}

#[test]
fn profiles_save_with_nothing_to_tick_is_still_refused() {
    let harness = Harness::new();
    let file = write_settings_profile(&harness, "nothing.toml", &[], &[]);
    let outcome = harness.run(&["profiles", "save", "empty", "--from", arg(&file)], "");
    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(!saved_folder(&harness).join("empty").exists());
}

#[test]
fn validate_in_json_counts_the_settings_of_the_catalog_and_stays_at_format_one() {
    let harness = Harness::new();
    let outcome = harness.run(&["--json", "catalog", "validate"], "");
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    // The payload helper also asserts that the shape's format number is still 1.
    let value = envelope_payload(&outcome.out, "validation");
    assert_eq!(value["settings"], 3);

    let text = harness.run(&["catalog", "validate"], "");
    assert!(text.out.contains("3 settings."), "{}", text.out);
}

#[test]
fn profiles_in_json_counts_the_settings_a_profile_inherits() {
    let harness = Harness::new();
    let overlay = harness.root.path().join("overlay");
    fs::create_dir_all(overlay.join("profiles")).unwrap();
    fs::write(
        overlay.join("profiles").join("with-setting.toml"),
        "name = \"with-setting\"\ndescription = \"ticks a setting\"\n\n[[settings]]\nsetting_id = \"show-file-extensions\"\n",
    )
    .unwrap();
    fs::write(
        overlay.join("profiles").join("shipped-child.toml"),
        "name = \"shipped-child\"\ndescription = \"declares nothing\"\ninherits = [\"with-setting\"]\n",
    )
    .unwrap();
    let directory = saved_folder(&harness).join("saved-child");
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("profile.toml"),
        "format = 2\nname = \"saved-child\"\ndescription = \"declares nothing\"\ninherits = [\"with-setting\"]\n\n[[applications]]\napp_id = \"vlc\"\n",
    )
    .unwrap();

    let outcome = harness.run(
        &["--catalog", overlay.to_str().unwrap(), "--json", "profiles"],
        "",
    );
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let entries: Vec<ProfileListEntry> =
        serde_json::from_value(envelope_payload(&outcome.out, "profiles")).unwrap();
    let settings_of = |name: &str| {
        entries
            .iter()
            .find(|entry| entry.name.as_str() == name)
            .unwrap_or_else(|| panic!("{name} is not listed"))
            .settings
    };
    assert_eq!(settings_of("with-setting"), 1);
    assert_eq!(settings_of("shipped-child"), 1, "the inherited tick counts");
    assert_eq!(settings_of("saved-child"), 1, "the inherited tick counts");
}

#[test]
fn profiles_in_json_counts_the_settings_each_profile_ticks_and_stays_at_format_one() {
    let harness = Harness::new();
    write_saved_settings_only(&harness, "explorer");
    write_saved(&harness, "mine", "mine", &["vlc"]);
    let entries = profile_entries(&harness);
    let explorer = entries
        .iter()
        .find(|entry| entry.name.as_str() == "explorer")
        .expect("listed");
    assert_eq!((explorer.applications, explorer.settings), (0, 1));
    let mine = entries
        .iter()
        .find(|entry| entry.name.as_str() == "mine")
        .expect("listed");
    assert_eq!((mine.applications, mine.settings), (1, 0));

    let text = harness.run(&["profiles"], "");
    assert!(text.out.contains("Settings"), "{}", text.out);
    let french = harness.run_in("fr", &["profiles"], "");
    assert!(french.out.contains("Réglages"), "{}", french.out);
}

#[test]
fn save_profile_names_both_counts_in_the_sentence_and_in_the_payload() {
    let harness = Harness::new();
    let settings_source = write_settings_profile(
        &harness,
        "settings-source.toml",
        &[],
        &[("show-file-extensions", true)],
    );
    let apps_source = write_settings_profile(&harness, "apps-source.toml", &["vlc"], &[]);
    let both_source = write_settings_profile(
        &harness,
        "both-source.toml",
        &["vlc", "7-zip"],
        &[
            ("show-file-extensions", true),
            ("compact-explorer-view", true),
        ],
    );
    let target = harness.root.path().join("target.toml");
    let save = |language: &str, json: bool, source: &Path| {
        let mut args = vec![
            "save-profile",
            arg(&target),
            "--force",
            "--name",
            "copy",
            "--profile",
            arg(source),
        ];
        if json {
            args.insert(0, "--json");
        }
        harness.run_in(language, &args, "")
    };

    let outcome = save("en", false, &settings_source);
    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        outcome.out.contains("holds 0 applications and 1 setting."),
        "{}",
        outcome.out
    );
    let outcome = save("en", false, &apps_source);
    assert!(
        outcome.out.contains("holds 1 application and 0 settings."),
        "{}",
        outcome.out
    );
    let outcome = save("en", false, &both_source);
    assert!(
        outcome.out.contains("holds 2 applications and 2 settings."),
        "{}",
        outcome.out
    );

    for (source, applications, settings) in [
        (&settings_source, 0, 1),
        (&apps_source, 1, 0),
        (&both_source, 2, 2),
    ] {
        let json = save("en", true, source);
        let saved: SavedProfile =
            serde_json::from_value(envelope_payload(&json.out, "profile")).unwrap();
        assert_eq!(
            (saved.applications, saved.settings),
            (applications, settings)
        );
    }

    let french = save("fr", false, &settings_source);
    assert!(
        french.out.contains("contient 0 application et 1 réglage."),
        "{}",
        french.out
    );
    let french = save("fr", false, &apps_source);
    assert!(
        french.out.contains("contient 1 application et 0 réglage."),
        "{}",
        french.out
    );
    let french = save("fr", false, &both_source);
    assert!(
        french
            .out
            .contains("contient 2 applications et 2 réglages."),
        "{}",
        french.out
    );
}

#[test]
fn profiles_save_names_both_counts_in_the_sentence_and_in_the_payload() {
    let harness = Harness::new();
    let settings_source = write_settings_profile(
        &harness,
        "settings-source.toml",
        &[],
        &[("show-file-extensions", true)],
    );
    let apps_source = write_settings_profile(&harness, "apps-source.toml", &["vlc"], &[]);
    let both_source = write_settings_profile(
        &harness,
        "both-source.toml",
        &["vlc", "7-zip"],
        &[
            ("show-file-extensions", true),
            ("compact-explorer-view", true),
        ],
    );
    let save = |language: &str, json: bool, name: &str, source: &Path| {
        let mut args = vec!["profiles", "save", name, "--from", arg(source)];
        if json {
            args.insert(0, "--json");
        }
        harness.run_in(language, &args, "")
    };

    let outcome = save("en", false, "en-setting", &settings_source);
    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.out.contains("holds 0 applications and 1 setting."),
        "{}",
        outcome.out
    );
    let outcome = save("en", false, "en-app", &apps_source);
    assert!(
        outcome.out.contains("holds 1 application and 0 settings."),
        "{}",
        outcome.out
    );
    let outcome = save("en", false, "en-both", &both_source);
    assert!(
        outcome.out.contains("holds 2 applications and 2 settings."),
        "{}",
        outcome.out
    );

    for (name, source, applications, settings) in [
        ("json-setting", &settings_source, 0, 1),
        ("json-app", &apps_source, 1, 0),
        ("json-both", &both_source, 2, 2),
    ] {
        let json = save("en", true, name, source);
        let saved: SavedProfile =
            serde_json::from_value(envelope_payload(&json.out, "profile")).unwrap();
        assert_eq!(
            (saved.applications, saved.settings),
            (applications, settings)
        );
    }

    let french = save("fr", false, "fr-setting", &settings_source);
    assert!(
        french.out.contains("contient 0 application et 1 réglage."),
        "{}",
        french.out
    );
    let french = save("fr", false, "fr-app", &apps_source);
    assert!(
        french.out.contains("contient 1 application et 0 réglage."),
        "{}",
        french.out
    );
    let french = save("fr", false, "fr-both", &both_source);
    assert!(
        french
            .out
            .contains("contient 2 applications et 2 réglages."),
        "{}",
        french.out
    );
}

/// Leaves a receipt file that cannot be read in the receipts folder of `harness`.
fn write_corrupt_receipt(harness: &Harness, plan: &str) {
    std::fs::create_dir_all(harness.receipts_dir()).unwrap();
    std::fs::write(harness.receipts_dir().join(format!("{plan}.json")), "nope").unwrap();
}

#[test]
fn uninstall_says_a_receipt_could_not_be_read_and_that_no_receipt_it_could_read_records_the_application()
 {
    let harness = Harness::new();
    write_corrupt_receipt(&harness, "20261203T080000Z");

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert_eq!(
        outcome
            .err
            .matches("This receipt could not be read")
            .count(),
        1,
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains("20261203T080000Z.json"),
        "the cause names the file: {}",
        outcome.err
    );
    assert!(
        outcome
            .err
            .contains("No receipt that WinForge could read shows that it installed"),
        "{}",
        outcome.err
    );
    assert!(
        !outcome
            .err
            .contains("No receipt shows that WinForge installed"),
        "the absence is only of what could be read: {}",
        outcome.err
    );
}

#[test]
fn uninstall_without_any_damaged_receipt_keeps_the_plain_refusal() {
    let harness = Harness::new();

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome
            .err
            .contains("No receipt shows that WinForge installed"),
        "{}",
        outcome.err
    );
    assert!(
        !outcome.err.contains("could not be read"),
        "no damage is suggested: {}",
        outcome.err
    );
}

#[test]
fn uninstall_still_runs_the_removal_a_readable_receipt_records_and_says_the_damaged_one() {
    let mut harness = Harness::new();
    harness.registered.push(registered_package());
    write_receipt(&harness.receipts_dir(), &registered_receipt()).unwrap();
    write_corrupt_receipt(&harness, "20261204T080000Z");

    let outcome = harness.run(&["uninstall", "7-zip", "--yes"], "");

    // The removal went through `remove_entry`, which refuses the product code that is not
    // one: that refusal is the proof that a removal was attempted and not only printed.
    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome.err.contains("Could not remove 7-Zip"),
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(
        outcome
            .err
            .matches("This receipt could not be read")
            .count(),
        1,
        "{}",
        outcome.err
    );
    assert!(
        outcome.err.contains("20261204T080000Z.json"),
        "{}",
        outcome.err
    );
}

#[test]
fn receipts_with_every_file_damaged_says_so_instead_of_claiming_there_is_none() {
    let harness = Harness::new();
    write_corrupt_receipt(&harness, "20261203T080000Z");
    write_corrupt_receipt(&harness, "20261204T080000Z");

    let outcome = harness.run(&["receipts"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert_eq!(
        outcome.out.trim(),
        "None of the 2 receipts could be read, so there is none to list.",
        "the sentence goes to the standard output"
    );
    assert!(
        !outcome.out.contains("No receipt yet"),
        "no contradiction: {}",
        outcome.out
    );
    assert_eq!(
        outcome
            .err
            .matches("This receipt could not be read")
            .count(),
        2,
        "{}",
        outcome.err
    );
}

#[test]
fn receipts_with_one_file_damaged_and_none_readable_reads_in_the_singular() {
    let harness = Harness::new();
    write_corrupt_receipt(&harness, "20261203T080000Z");

    let outcome = harness.run(&["receipts"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert_eq!(
        outcome.out.trim(),
        "The only receipt could not be read, so there is none to list."
    );
}

#[test]
fn receipts_with_some_files_damaged_lists_the_rest_and_counts_the_damaged_ones() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    write_corrupt_receipt(&harness, "20261203T080000Z");
    write_corrupt_receipt(&harness, "20261204T080000Z");

    let outcome = harness.run(&["receipts"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome.out.contains("20261203T101500Z"),
        "the readable receipt is listed: {}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .trim_end()
            .ends_with("2 other receipts could not be read and are not listed here."),
        "the counted line closes the listing: {}",
        outcome.out
    );
    assert!(!outcome.out.contains("No receipt yet"), "{}", outcome.out);
}

#[test]
fn receipts_with_a_single_damaged_file_beside_a_readable_one_counts_it_in_the_singular() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    write_corrupt_receipt(&harness, "20261203T080000Z");

    let outcome = harness.run(&["receipts"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome
            .out
            .trim_end()
            .ends_with("Another receipt could not be read and is not listed here."),
        "{}",
        outcome.out
    );
    assert!(!outcome.out.contains("1 other receipts"), "{}", outcome.out);
}

#[test]
fn receipts_with_no_file_at_all_keeps_the_plain_sentence_and_no_damage_line() {
    let harness = Harness::new();

    let outcome = harness.run(&["receipts"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert_eq!(outcome.out.trim(), "No receipt yet.");
    assert!(
        !outcome.out.contains("could not be read"),
        "{}",
        outcome.out
    );
    assert!(outcome.err.is_empty(), "{}", outcome.err);
}

#[test]
fn receipts_in_json_with_every_file_damaged_prints_exactly_the_empty_array() {
    let harness = Harness::new();
    write_corrupt_receipt(&harness, "20261203T080000Z");

    let outcome = harness.run(&["receipts", "--json"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert_eq!(
        envelope_with_entries(&outcome.out, "receipts", &["unreadable"]),
        serde_json::json!([]),
        "{}",
        outcome.out
    );
}

#[test]
fn resume_with_every_state_damaged_says_so_instead_of_claiming_nothing_is_waiting() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");
    write_damaged_resume(&harness, "20261204T080000Z");

    for arguments in [
        &["resume"][..],
        &["resume", "--dry-run"],
        &["resume", "--list"],
    ] {
        let outcome = harness.run(arguments, "");

        assert_eq!(
            outcome.exit,
            Exit::Failure,
            "{arguments:?}: {}",
            outcome.err
        );
        assert_eq!(
            outcome.out.trim(),
            "None of the 2 saved states could be read, so there is nothing to pick up from them.",
            "{arguments:?}"
        );
        assert!(
            !outcome.out.contains("Nothing to pick up"),
            "{arguments:?}: {}",
            outcome.out
        );
        assert_eq!(
            outcome
                .err
                .matches("This saved state could not be read")
                .count(),
            2,
            "{arguments:?}: {}",
            outcome.err
        );
    }
}

#[test]
fn resume_with_one_state_damaged_and_none_readable_reads_in_the_singular() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");

    for arguments in [&["resume"][..], &["resume", "--list"]] {
        let outcome = harness.run(arguments, "");

        assert_eq!(
            outcome.exit,
            Exit::Failure,
            "{arguments:?}: {}",
            outcome.err
        );
        assert_eq!(
            outcome.out.trim(),
            "The only saved state could not be read, so there is nothing to pick up from it.",
            "{arguments:?}"
        );
    }
}

#[test]
fn resume_list_with_some_states_damaged_lists_the_rest_and_counts_the_damaged_ones() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");
    write_damaged_resume(&harness, "20261204T080000Z");

    let outcome = harness.run(&["resume", "--list"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome.out.contains("20261203T100000Z"),
        "the readable state is listed: {}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .trim_end()
            .ends_with("2 other saved states could not be read and are not counted here."),
        "the counted line closes the list: {}",
        outcome.out
    );
}

#[test]
fn resume_list_with_a_single_damaged_state_beside_a_readable_one_counts_it_in_the_singular() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--list"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome
            .out
            .trim_end()
            .ends_with("Another saved state could not be read and is not counted here."),
        "{}",
        outcome.out
    );
}

#[test]
fn resume_list_without_any_damaged_state_adds_no_damage_line() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--list"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    assert!(
        !outcome.out.contains("could not be read"),
        "{}",
        outcome.out
    );
}

#[test]
fn resume_list_in_json_with_every_state_damaged_prints_exactly_the_empty_array() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--list", "--json"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert_eq!(
        envelope_with_entries(&outcome.out, "states", &["unreadable"]),
        serde_json::json!([]),
        "{}",
        outcome.out
    );
}

#[test]
fn resume_with_one_readable_state_and_one_damaged_says_the_damaged_one_is_not_counted() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    assert!(
        outcome
            .out
            .contains("Another saved state could not be read and is not counted here."),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("also waiting"),
        "no other readable state is waiting: {}",
        outcome.out
    );
    let intro = outcome
        .out
        .find("Picking up plan 20261203T100000Z")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    let counted = outcome
        .out
        .find("not counted here")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    assert!(
        intro < counted,
        "the counted line comes after the intro: {}",
        outcome.out
    );
}

#[test]
fn resume_with_two_readable_states_and_one_damaged_says_both_the_waiting_and_the_damaged() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261204T100000Z", "2026-12-04T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let waiting = outcome
        .out
        .find("1 older interrupted run is also waiting.")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    let damaged = outcome
        .out
        .find("Another saved state could not be read and is not counted here.")
        .unwrap_or_else(|| panic!("{}", outcome.out));
    assert!(
        waiting < damaged,
        "the counted line comes after the waiting line: {}",
        outcome.out
    );
}

#[test]
fn a_state_taken_up_meanwhile_says_so_and_names_the_damaged_one_exactly_once() {
    let harness = Harness::new();
    let directory = harness.receipts_dir();
    write_resume(
        &directory,
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");
    let mut input = ActsWhenAsked::new("y\n", {
        let directory = directory.clone();
        move || {
            mark_resume_taken_up(&directory, &PlanId::from_text("20261203T100000Z")).unwrap();
        }
    });

    let outcome = harness.run_reading("en", &["resume"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("or it was set aside. There is nothing left for this one to do."),
        "{}",
        outcome.out
    );
    assert_eq!(
        outcome
            .out
            .matches("Another saved state could not be read and is not counted here.")
            .count(),
        1,
        "the damaged state is counted exactly once: {}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Nothing to pick up"),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("The only saved state"),
        "the all-unreadable sentence does not belong here: {}",
        outcome.out
    );
    assert!(
        outcome.err.contains("This saved state could not be read"),
        "{}",
        outcome.err
    );
}

#[test]
fn a_state_taken_up_meanwhile_with_nothing_damaged_says_only_that_it_was_taken_up() {
    let harness = Harness::new();
    let directory = harness.receipts_dir();
    write_resume(
        &directory,
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    let mut input = ActsWhenAsked::new("y\n", {
        let directory = directory.clone();
        move || {
            mark_resume_taken_up(&directory, &PlanId::from_text("20261203T100000Z")).unwrap();
        }
    });

    let outcome = harness.run_reading("en", &["resume"], false, &mut input);

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("or it was set aside. There is nothing left for this one to do."),
        "{}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("could not be read"),
        "no damage, no counted line: {}",
        outcome.out
    );
    assert!(
        !outcome.out.contains("Nothing to pick up"),
        "{}",
        outcome.out
    );
}

#[test]
fn receipts_in_json_with_only_readable_files_lists_them_and_succeeds() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();

    let outcome = harness.run(&["receipts", "--json"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let payload = envelope_payload(&outcome.out, "receipts");
    assert_eq!(payload.as_array().map(Vec::len), Some(1), "{}", outcome.out);
}

#[test]
fn receipts_in_json_with_a_damaged_file_beside_a_readable_one_lists_the_readable_and_fails() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    write_corrupt_receipt(&harness, "20261203T080000Z");

    let outcome = harness.run(&["receipts", "--json"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let payload = envelope_with_entries(&outcome.out, "receipts", &["unreadable"]);
    assert_eq!(payload.as_array().map(Vec::len), Some(1), "{}", outcome.out);
    assert!(
        outcome.err.contains("This receipt could not be read"),
        "{}",
        outcome.err
    );
}

#[test]
fn resume_list_in_json_with_a_damaged_state_beside_a_readable_one_lists_the_readable_and_fails() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--list", "--json"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    let payload = envelope_with_entries(&outcome.out, "states", &["unreadable"]);
    assert_eq!(payload.as_array().map(Vec::len), Some(1), "{}", outcome.out);
}

#[test]
fn resume_dry_run_in_json_without_any_damaged_state_prints_the_plan_and_succeeds() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["mozilla-firefox"],
        ),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--dry-run", "--json"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    envelope_payload(&outcome.out, "plan");
}

#[test]
fn resume_dry_run_in_json_with_a_damaged_state_still_prints_the_plan_and_fails() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state(
            "20261203T100000Z",
            "2026-12-03T10:05:00Z",
            &["mozilla-firefox"],
        ),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--dry-run", "--json"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    envelope_with_entries(&outcome.out, "plan", &["unreadable"]);
    assert!(
        outcome.err.contains("This saved state could not be read"),
        "{}",
        outcome.err
    );
}

#[test]
fn resume_with_everything_already_installed_and_a_damaged_state_takes_the_state_up_and_fails() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume"], "");

    assert_eq!(
        outcome.exit,
        Exit::Failure,
        "{}{}",
        outcome.out,
        outcome.err
    );
    assert!(
        outcome
            .out
            .contains("is already on the computer, so there is nothing to do"),
        "{}",
        outcome.out
    );
    assert!(
        outcome
            .out
            .contains("Another saved state could not be read and is not counted here."),
        "{}",
        outcome.out
    );
    let scan = winforge_engine::scan_resumes(&harness.receipts_dir()).unwrap();
    assert!(
        scan.pending.is_empty(),
        "the readable state is still taken up"
    );
}

#[test]
fn resume_that_carries_out_its_run_keeps_reporting_that_run_beside_a_damaged_state() {
    let mut harness = Harness::new();
    let installer = RecordingWinget::default();
    harness.installer = Some(installer.clone());
    harness.appears_after_install.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "the exit reports the run that was carried out: {}{}",
        outcome.out,
        outcome.err
    );
    assert_eq!(
        installer.installs.lock().unwrap().len(),
        1,
        "{}",
        outcome.out
    );
    assert!(
        outcome.err.contains("This saved state could not be read"),
        "the damage is still said: {}",
        outcome.err
    );
}

#[test]
fn resume_refusing_a_saved_update_run_with_a_damaged_state_beside_it_fails_and_leaves_the_state() {
    let harness = Harness::new();
    let mut state = resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]);
    state.kind = OperationKind::Update;
    write_resume(&harness.receipts_dir(), &state).unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    for arguments in [
        &["resume"][..],
        &["resume", "--yes"],
        &["resume", "--dry-run"],
    ] {
        let outcome = harness.run(arguments, "y\n");

        assert_eq!(
            outcome.exit,
            Exit::Failure,
            "{arguments:?}: {}{}",
            outcome.out,
            outcome.err
        );
        assert!(
            outcome
                .out
                .contains("\"winforge resume\" cannot continue an update run"),
            "the refusal is still said: {arguments:?}: {}",
            outcome.out
        );
        assert!(
            outcome.err.contains("This saved state could not be read"),
            "{arguments:?}: {}",
            outcome.err
        );
    }
    let scan = winforge_engine::scan_resumes(&harness.receipts_dir()).unwrap();
    assert_eq!(
        scan.pending.len(),
        1,
        "the update state must still be waiting"
    );
}

// ---------------------------------------------------------------------------------------
// The document says what it could not read
// ---------------------------------------------------------------------------------------

/// Leaves a resume state that declares a format this build does not read.
fn write_resume_of_a_later_build(harness: &Harness, plan: &str) {
    std::fs::create_dir_all(harness.receipts_dir()).unwrap();
    std::fs::write(
        harness.receipts_dir().join(format!("{plan}.resume.json")),
        "{\"format\": 99}",
    )
    .unwrap();
}

/// The text of the path of `name` under the receipts folder, as a document names it.
fn receipts_path_text(harness: &Harness, name: &str) -> String {
    harness
        .receipts_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

#[test]
fn receipts_in_json_names_each_unreadable_file_with_its_path_and_a_typed_cause() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();
    write_corrupt_receipt(&harness, "20261203T080000Z");
    std::fs::write(
        harness.receipts_dir().join("20261204T080000Z.json"),
        "{\"format\": 99}",
    )
    .unwrap();

    let outcome = harness.run(&["receipts", "--json"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let readable = envelope_with_entries(&outcome.out, "receipts", &["unreadable"]);
    assert_eq!(
        readable.as_array().map(Vec::len),
        Some(1),
        "{}",
        outcome.out
    );
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    let entries = document["unreadable"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{}", outcome.out);
    assert_eq!(
        entries[0]["path"],
        receipts_path_text(&harness, "20261203T080000Z.json")
    );
    assert_eq!(entries[0]["cause"]["kind"], "json", "{}", outcome.out);
    assert!(
        entries[0]["cause"]["detail"]
            .as_str()
            .is_some_and(|detail| !detail.is_empty()),
        "{}",
        outcome.out
    );
    assert_eq!(
        entries[1]["path"],
        receipts_path_text(&harness, "20261204T080000Z.json")
    );
    assert_eq!(
        entries[1]["cause"]["kind"], "receipt_format",
        "{}",
        outcome.out
    );
    assert_eq!(entries[1]["cause"]["found"], 99, "{}", outcome.out);
    assert_eq!(
        entries[1]["cause"]["expected"],
        u64::from(RECEIPT_FORMAT),
        "{}",
        outcome.out
    );
}

#[test]
fn the_unreadable_entry_does_not_depend_on_the_language_of_the_run() {
    let harness = Harness::new();
    write_corrupt_receipt(&harness, "20261203T080000Z");
    // Not valid text, so that one entry is a failed read and carries its kind.
    std::fs::write(
        harness.receipts_dir().join("20261204T080000Z.json"),
        [0xFF, 0xFE, 0x00],
    )
    .unwrap();

    let english = harness.run_in("en", &["receipts", "--json"], "");
    let french = harness.run_in("fr", &["receipts", "--json"], "");

    let english: serde_json::Value = serde_json::from_str(&english.out).unwrap();
    let french: serde_json::Value = serde_json::from_str(&french.out).unwrap();
    assert!(english["unreadable"].is_array(), "{english}");
    assert_eq!(
        english["unreadable"][1]["cause"]["io_kind"], "invalid_data",
        "{english}"
    );
    assert_eq!(english["unreadable"], french["unreadable"]);
}

#[test]
fn receipts_in_json_carries_no_unreadable_entry_at_all_when_nothing_is_damaged() {
    let harness = Harness::new();
    write_receipt(&harness.receipts_dir(), &manual_receipt()).unwrap();

    let outcome = harness.run(&["receipts", "--json"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    // Exactly two keys: an empty list under `unreadable` would be a third.
    envelope_payload(&outcome.out, "receipts");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn resume_list_in_json_names_each_unreadable_state_with_its_path_and_a_typed_cause() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");
    write_resume_of_a_later_build(&harness, "20261204T080000Z");

    let outcome = harness.run(&["resume", "--list", "--json"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let states = envelope_with_entries(&outcome.out, "states", &["unreadable"]);
    assert_eq!(states.as_array().map(Vec::len), Some(1), "{}", outcome.out);
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    let entries = document["unreadable"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{}", outcome.out);
    assert_eq!(
        entries[0]["path"],
        receipts_path_text(&harness, "20261203T080000Z.resume.json")
    );
    assert_eq!(entries[0]["cause"]["kind"], "json", "{}", outcome.out);
    assert_eq!(
        entries[1]["path"],
        receipts_path_text(&harness, "20261204T080000Z.resume.json")
    );
    assert_eq!(
        entries[1]["cause"]["kind"], "resume_format",
        "{}",
        outcome.out
    );
    assert_eq!(entries[1]["cause"]["found"], 99, "{}", outcome.out);
}

#[test]
fn resume_list_in_json_carries_no_unreadable_entry_at_all_when_nothing_is_damaged() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["vlc"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--list", "--json"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    envelope_payload(&outcome.out, "states");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn resume_dry_run_in_json_names_each_unreadable_state_beside_the_plan() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["resume", "--dry-run", "--json"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let plan = envelope_with_entries(&outcome.out, "plan", &["unreadable"]);
    assert!(plan["operations"].is_array(), "{}", outcome.out);
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    let entries = document["unreadable"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{}", outcome.out);
    assert_eq!(
        entries[0]["path"],
        receipts_path_text(&harness, "20261203T080000Z.resume.json")
    );
    assert_eq!(entries[0]["cause"]["kind"], "json", "{}", outcome.out);
}

#[test]
fn resume_dry_run_in_json_carries_no_unreadable_entry_at_all_when_nothing_is_damaged() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();

    let outcome = harness.run(&["resume", "--dry-run", "--json"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    envelope_payload(&outcome.out, "plan");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn install_dry_run_in_json_prints_the_same_plan_shape_without_the_unreadable_entry() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["--json", "install", "7-zip", "--dry-run"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    envelope_payload(&outcome.out, "plan");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn install_in_json_with_a_damaged_state_and_receipt_carries_no_unreadable_entry() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    harness.appears_after_install.insert("7-Zip");
    write_damaged_resume(&harness, "20261203T080000Z");
    write_corrupt_receipt(&harness, "20261203T070000Z");

    let outcome = harness.run(&["--json", "install", "7-zip", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    envelope_payload(&outcome.out, "run");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn update_in_json_with_a_damaged_state_carries_no_unreadable_entry() {
    let mut harness = harness_offering_7zip();
    harness.with_winget(Some("26.06"));
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["--json", "update", "--yes", "7-zip"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    envelope_payload(&outcome.out, "run");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

#[test]
fn a_resume_that_runs_in_json_carries_no_unreadable_entry() {
    let mut harness = Harness::new();
    harness.installer = Some(RecordingWinget::default());
    harness.appears_after_install.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["--json", "resume", "--yes"], "");

    assert_eq!(
        outcome.exit,
        Exit::Success,
        "{}{}",
        outcome.out,
        outcome.err
    );
    envelope_payload(&outcome.out, "run");
    assert!(!outcome.out.contains("unreadable"), "{}", outcome.out);
}

// ---------------------------------------------------------------------------------------
// Under --json, a command that ends well prints one document
// ---------------------------------------------------------------------------------------

#[test]
fn resume_in_json_with_nothing_pending_prints_an_empty_list_of_states() {
    let harness = Harness::new();
    for arguments in [
        &["--json", "resume"][..],
        &["--json", "resume", "--dry-run"],
    ] {
        let outcome = harness.run(arguments, "");

        assert_eq!(
            outcome.exit,
            Exit::Success,
            "{arguments:?}: {}",
            outcome.err
        );
        let states = envelope_payload(&outcome.out, "states");
        assert_eq!(states, serde_json::json!([]), "{arguments:?}");
        assert!(
            outcome.err.contains("Nothing to pick up"),
            "{}",
            outcome.err
        );
    }
}

#[test]
fn resume_in_json_with_only_a_damaged_state_names_it_beside_the_empty_list_and_fails() {
    let harness = Harness::new();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["--json", "resume"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let states = envelope_with_entries(&outcome.out, "states", &["unreadable"]);
    assert_eq!(states, serde_json::json!([]), "{}", outcome.out);
    let document: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(
        document["unreadable"][0]["path"],
        receipts_path_text(&harness, "20261203T080000Z.resume.json")
    );
}

#[test]
fn resume_in_json_of_a_saved_update_run_lists_the_pending_runs() {
    let harness = Harness::new();
    let mut state = resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]);
    state.kind = OperationKind::Update;
    write_resume(&harness.receipts_dir(), &state).unwrap();

    let outcome = harness.run(&["--json", "resume"], "");

    assert_eq!(outcome.exit, Exit::Unfinished, "{}", outcome.err);
    let states = envelope_payload(&outcome.out, "states");
    assert_eq!(states.as_array().map(Vec::len), Some(1), "{}", outcome.out);
    assert_eq!(states[0]["plan_id"], "20261203T100000Z", "{}", outcome.out);

    write_damaged_resume(&harness, "20261203T080000Z");
    let beside = harness.run(&["--json", "resume"], "");

    assert_eq!(beside.exit, Exit::Failure, "{}", beside.err);
    let states = envelope_with_entries(&beside.out, "states", &["unreadable"]);
    assert_eq!(states.as_array().map(Vec::len), Some(1), "{}", beside.out);
}

#[test]
fn resume_in_json_with_nothing_left_prints_the_empty_plan_and_takes_the_state_up() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();

    let first = harness.run(&["--json", "resume"], "");

    assert_eq!(first.exit, Exit::Success, "{}", first.err);
    let plan = envelope_payload(&first.out, "plan");
    assert_eq!(plan["operations"], serde_json::json!([]), "{}", first.out);

    let second = harness.run(&["--json", "resume"], "");

    assert_eq!(second.exit, Exit::Success, "{}", second.err);
    let states = envelope_payload(&second.out, "states");
    assert_eq!(states, serde_json::json!([]), "{}", second.out);
}

#[test]
fn resume_in_json_with_nothing_left_and_a_damaged_state_names_it_beside_the_empty_plan() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");

    let outcome = harness.run(&["--json", "resume"], "");

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let plan = envelope_with_entries(&outcome.out, "plan", &["unreadable"]);
    assert_eq!(plan["operations"], serde_json::json!([]), "{}", outcome.out);
}

/// An output whose reader has gone away.
struct ClosedPipe;

impl std::io::Write for ClosedPipe {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_state_with_nothing_left_is_taken_up_even_when_the_document_cannot_be_written() {
    let harness = Harness::new();
    write_resume(
        &harness.receipts_dir(),
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    let args: Vec<OsString> = ["winforge", "--language", "en", "--json", "resume"]
        .iter()
        .map(OsString::from)
        .collect();
    let services = Services {
        inventory: FakeInventory {
            present: BTreeSet::from(["7-Zip"]),
            ..FakeInventory::default()
        },
        drivers: DriverSet::new(),
        updates: Box::new(NoUpdateSource),
        tools: Box::new(FakeTools::default()),
        bootstrap: Box::new(FakeBootstrap::new(
            harness.root.path().join("bootstrap-work"),
        )),
        registry: Box::new(FakeRegistry::default()),
        elevated: true,
        executable_dir: None,
        locations: harness.locations(),
        stop: Box::new(FakeStop::never()),
        interactive: false,
    };
    let mut err = Vec::new();
    let mut input = Cursor::new(Vec::new());

    let exit = winforge_cli::run(&args, services, &mut ClosedPipe, &mut err, &mut input);

    assert_eq!(exit, Exit::Failure);
    assert!(
        harness
            .receipts_dir()
            .join("20261203T100000Z.resume.json.done")
            .exists(),
        "{}",
        String::from_utf8_lossy(&err)
    );
}

#[test]
fn resume_in_json_of_a_state_taken_up_meanwhile_lists_the_others_from_the_first_scan() {
    let harness = Harness::new();
    let directory = harness.receipts_dir();
    write_resume(
        &directory,
        &resume_state("20261203T090000Z", "2026-12-03T09:05:00Z", &["vlc"]),
    )
    .unwrap();
    write_resume(
        &directory,
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    let damaged = directory.join("20261203T080000Z.resume.json");
    let mut input = ActsWhenAsked::new("y\n", {
        let directory = directory.clone();
        move || {
            mark_resume_taken_up(&directory, &PlanId::from_text("20261203T100000Z")).unwrap();
            // Damaged only now: a second scan would report it and the exit code would not.
            std::fs::write(damaged, "nope").unwrap();
        }
    });

    let outcome = harness.run_reading("en", &["--json", "resume"], false, &mut input);

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let states = envelope_payload(&outcome.out, "states");
    assert_eq!(states.as_array().map(Vec::len), Some(1), "{}", outcome.out);
    assert_eq!(states[0]["plan_id"], "20261203T090000Z", "{}", outcome.out);
}

#[test]
fn resume_in_json_of_a_state_taken_up_meanwhile_names_the_damaged_one_beside_the_list() {
    let harness = Harness::new();
    let directory = harness.receipts_dir();
    write_resume(
        &directory,
        &resume_state("20261203T100000Z", "2026-12-03T10:05:00Z", &["7-zip"]),
    )
    .unwrap();
    write_damaged_resume(&harness, "20261203T080000Z");
    let mut input = ActsWhenAsked::new("y\n", {
        let directory = directory.clone();
        move || {
            mark_resume_taken_up(&directory, &PlanId::from_text("20261203T100000Z")).unwrap();
        }
    });

    let outcome = harness.run_reading("en", &["--json", "resume"], false, &mut input);

    assert_eq!(outcome.exit, Exit::Failure, "{}", outcome.err);
    let states = envelope_with_entries(&outcome.out, "states", &["unreadable"]);
    assert_eq!(states, serde_json::json!([]), "{}", outcome.out);
}

#[test]
fn install_in_json_with_nothing_to_install_prints_the_empty_plan() {
    let mut harness = Harness::new();
    harness.present.insert("7-Zip");

    let outcome = harness.run(&["--json", "install", "7-zip", "--yes"], "");

    assert_eq!(outcome.exit, Exit::Success, "{}", outcome.err);
    let plan = envelope_payload(&outcome.out, "plan");
    assert_eq!(plan["operations"], serde_json::json!([]), "{}", outcome.out);
    assert!(
        outcome.err.contains("There is nothing to install."),
        "{}",
        outcome.err
    );
}
