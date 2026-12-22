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

//! One run of the command line: the things it depends on, and the dispatch to a command.
//!
//! Everything that touches the computer arrives through [`Services`]: the inventory that
//! reads the registry, the drivers that run installers, whether the process is elevated,
//! the folder the executable sits in, the per-user folders and the source of the signal that
//! asks a removal to stop between two applications. The real values come from
//! [`Services::system`]. A test supplies its own, which is how the commands are exercised
//! without installing anything, without touching the registry and without a network.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use serde::Serialize;
use winforge_core::detection::{DetectionOutcome, Inventory};
use winforge_core::plan::PlanId;
use winforge_detect::WindowsInventory;
use winforge_engine::{
    DriverSet, RegistryAccess, RunLock, SystemRegistry, SystemTools, ToolProbe, UpdateSource,
    WingetUpdateSource, is_elevated,
};

use crate::bootstrap::{SystemBootstrap, WingetBootstrap};
use crate::cli::{CatalogAction, Command, ReceiptsAction, SettingsAction};
use crate::data::{LoadedCatalog, Locations, load_catalog};
use crate::error::CliError;
use crate::exit::Exit;
use crate::interrupt::{ProcessInterrupt, StopSource};
use crate::portable;
use crate::render::error_text;
use crate::terminal::Terminal;
use crate::unreadable::{self, UnreadableFile};

/// What a run depends on that is not the arguments.
pub struct Services<I: Inventory> {
    /// Reads what is installed.
    pub inventory: I,
    /// Runs installers and uninstallers.
    pub drivers: DriverSet,
    /// Says which applications have a newer version. A test supplies
    /// [`winforge_engine::NoUpdateSource`], which knows nothing.
    pub updates: Box<dyn UpdateSource>,
    /// Says whether the program a source needs is on this computer. A test supplies a fake
    /// that reports a tool absent.
    pub tools: Box<dyn ToolProbe>,
    /// Downloads and deploys winget for `install --install-winget`. A test supplies a fake,
    /// so that nothing is downloaded or deployed.
    pub bootstrap: Box<dyn WingetBootstrap>,
    /// Reads and writes the registry values the settings name. A test supplies an in-memory
    /// fake, so that no test writes a real registry value.
    pub registry: Box<dyn RegistryAccess>,
    /// Whether this process holds administrator rights.
    pub elevated: bool,
    /// The folder the executable is in, where a `profile.toml` is looked for.
    pub executable_dir: Option<PathBuf>,
    /// The per-user folders.
    pub locations: Locations,
    /// Where a removal gets the signal that asks it to stop between two applications. A test
    /// supplies a signal of its own.
    pub stop: Box<dyn StopSource>,
    /// Whether a person is at the console: input and output are both terminals. A run with no
    /// command waits for Enter before it ends only then, so that a window opened by a double
    /// click can be read. A test supplies `false`.
    pub interactive: bool,
}

impl Services<WindowsInventory> {
    /// The real services of this computer.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::NoHomeDirectory`] when the per-user folders cannot be found.
    pub fn system() -> Result<Self, CliError> {
        Ok(Self {
            inventory: WindowsInventory::new(),
            drivers: DriverSet::system(),
            updates: Box::new(WingetUpdateSource),
            tools: Box::new(SystemTools::new()),
            bootstrap: Box::new(SystemBootstrap),
            registry: Box::new(SystemRegistry),
            elevated: is_elevated(),
            executable_dir: executable_dir(),
            locations: Locations::system()?,
            stop: Box::new(ProcessInterrupt),
            interactive: std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        })
    }
}

/// The folder the running executable is in, when the system says.
fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

/// The global options that shape every command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// Print results as JSON.
    pub json: bool,
    /// Print less while working.
    pub quiet: bool,
    /// The folder named with `--catalog`.
    pub catalog: Option<PathBuf>,
}

/// One run.
pub struct Session<'a, I: Inventory> {
    pub(crate) options: Options,
    pub(crate) loader: FluentLanguageLoader,
    pub(crate) services: Services<I>,
    pub(crate) term: Terminal<'a>,
    /// The run lock, once this run holds it. It stays here until the run ends so that a
    /// command can take it before it decides what to do, and `confirm_and_run_with` finds it.
    pub(crate) run_lock: Option<RunLock>,
    /// The saved state a `resume` is carrying out, checked again under the lock.
    pub(crate) resuming: Option<PlanId>,
}

impl<'a, I: Inventory> Session<'a, I> {
    /// A run with the given options, language, services and streams.
    pub fn new(
        options: Options,
        loader: FluentLanguageLoader,
        services: Services<I>,
        term: Terminal<'a>,
    ) -> Self {
        Self {
            options,
            loader,
            services,
            term,
            run_lock: None,
            resuming: None,
        }
    }

    /// Runs `command`, and `None` is the run with no command: a `profile.toml` beside the
    /// executable is offered for installation.
    ///
    /// An error is written to the error stream in the user's language and becomes
    /// [`Exit::Failure`].
    pub fn execute(&mut self, command: Option<&Command>) -> Exit {
        match self.dispatch(command) {
            Ok(exit) => exit,
            Err(error) => {
                log::debug!("command failed: {error:?}");
                let text = error_text(&self.loader, &error);
                // Nothing is left to do if even the error stream is gone.
                let _ = self.term.problem(&text);
                Exit::Failure
            }
        }
    }

    fn dispatch(&mut self, command: Option<&Command>) -> Result<Exit, CliError> {
        match command {
            None => self.portable(),
            Some(Command::List(args)) => self.list(args),
            Some(Command::Search(args)) => self.search(args),
            Some(Command::Status(args)) => self.status(args),
            Some(Command::Profiles(args)) => match &args.action {
                None => self.profiles(),
                Some(action) => self.profiles_action(action),
            },
            Some(Command::SaveProfile(args)) => self.save_profile(args),
            Some(Command::Plan(args)) => self.plan(args),
            Some(Command::Install(args)) => self.install(args),
            Some(Command::Pack(args)) => self.pack(args),
            Some(Command::Update(args)) => self.update(args),
            Some(Command::Resume(args)) => self.resume(args),
            Some(Command::Receipts(args)) => match &args.action {
                None | Some(ReceiptsAction::List) => self.receipts_list(),
                Some(ReceiptsAction::Show { plan_id }) => self.receipts_show(plan_id),
            },
            Some(Command::Uninstall(args)) => self.uninstall(args),
            Some(Command::Settings(args)) => match &args.action {
                None | Some(SettingsAction::List) => self.settings_list(),
                Some(SettingsAction::Status { ids, profile }) => {
                    self.settings_status(ids, profile.as_deref())
                }
                Some(SettingsAction::Apply { ids, profile, yes }) => {
                    self.settings_apply(ids, profile.as_deref(), *yes)
                }
                Some(SettingsAction::Show { plan_id }) => self.settings_show(plan_id),
            },
            Some(Command::Catalog(args)) => match &args.action {
                CatalogAction::Validate => self.catalog_validate(),
                CatalogAction::ImportLegacy { root } => self.catalog_import_legacy(root),
            },
        }
    }

    /// With no command: a `profile.toml` beside the executable is the plan to offer.
    fn portable(&mut self) -> Result<Exit, CliError> {
        let Some(profile) = portable::locate(self.services.executable_dir.as_deref()) else {
            let text = fl!(
                self.loader,
                "portable-nothing-found",
                file = portable::PROFILE_FILE_NAME
            );
            self.term.problem(&text)?;
            return Ok(Exit::Usage);
        };
        let text = fl!(
            self.loader,
            "portable-found",
            file = profile.display().to_string()
        );
        self.term.say(&text)?;
        // A failure is said here and not returned: the window a double click opened would
        // close with the program before anybody read it, so the console is held either way.
        let ran = self.install_profile(&profile);
        // Released before the console is held: the lock is for the run, not for the wait.
        self.run_lock = None;
        let exit = match ran {
            Ok(exit) => exit,
            Err(error) => {
                log::debug!("command failed: {error:?}");
                let text = error_text(&self.loader, &error);
                self.term.problem(&text)?;
                Exit::Failure
            }
        };
        if !self.options.json {
            // A window opened by a double click closes with the program, so what it says
            // would be gone before anybody could read it.
            let prompt = fl!(self.loader, "portable-press-enter");
            self.term.ask(&prompt)?;
        }
        Ok(exit)
    }

    /// The catalog this run works on.
    pub(crate) fn load_catalog(&self) -> Result<LoadedCatalog, CliError> {
        let loaded = load_catalog(
            self.options.catalog.as_deref(),
            &self.services.locations.overlay_catalog,
        )?;
        log::debug!(
            "catalog {} loaded: {} applications",
            loaded.catalog.revision(),
            loaded.catalog.len()
        );
        Ok(loaded)
    }

    /// Whether detection finds an application. A lookup that fails is a result like any
    /// other, so that one unreadable key does not end a listing of two hundred.
    pub(crate) fn detect(&self, application: &winforge_core::Application) -> DetectionOutcome {
        match self.services.inventory.evaluate(&application.detection) {
            Ok(outcome) => outcome,
            Err(error) => DetectionOutcome::Failed {
                reason: I::failure(&error),
            },
        }
    }

    /// Writes `value` as JSON to the output, inside the envelope of its `shape`.
    pub(crate) fn json<T: Serialize>(
        &mut self,
        shape: JsonShape,
        value: &T,
    ) -> Result<(), CliError> {
        self.json_with_unreadable(shape, value, &[])
    }

    /// Writes `value` as JSON inside the envelope of its `shape`, with a third entry that names
    /// the files the command could not read, when there are any.
    ///
    /// Only a command whose answer is about the receipts folder calls this: `receipts`, and
    /// `resume` whenever it carries out no run (`--list`, `--dry-run`, `--forget`, nothing
    /// pending, a saved update run, nothing left, a state taken up by another run). Their exit
    /// code already says that part of the source was damaged (`Exit::for_answer`, or a failure
    /// for the saved update run), and this is the same fact inside the document. The commands
    /// that carry out a run (`install`, `update`, a resume that runs) end with the code of that
    /// run, not of the folder, and keep to [`Session::json`]: the shape is not what tells them
    /// apart, since `Plan` is printed by `install --dry-run` and by `resume --dry-run` alike.
    ///
    /// The entry is absent when nothing was damaged, and never an empty list: a document that
    /// always carried it would be a different contract.
    pub(crate) fn json_with_unreadable<T: Serialize>(
        &mut self,
        shape: JsonShape,
        value: &T,
        unreadable: &[UnreadableFile],
    ) -> Result<(), CliError> {
        let text = serde_json::to_string_pretty(&Envelope {
            shape,
            value,
            unreadable,
        })?;
        self.term.data(&text)
    }
}

/// Every payload shape the command line prints under `--json`, each with the key its payload
/// sits under and its own format number.
///
/// A reader checks `format` before it reads the payload, and refuses a number it does not
/// know, as this program refuses a file written by a later build. Each shape starts at 1 and
/// its number is raised here, and only here, when a reader of the previous number would get a
/// wrong answer, a wrong value or silence about something it was asked to act on: a key
/// renamed, retyped or removed, or a changed meaning. A key added to a shape does not raise
/// it, which is why a reader must ignore the keys it does not know. A single receipt and a
/// list of receipts are two shapes even though the inner type is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JsonShape {
    /// A plan of installs, updates or a resumed run.
    Plan,
    /// One stored receipt.
    Receipt,
    /// The outcome of a run: its receipt and, when it stopped early, what is left to pick up.
    Run,
    /// A list of receipts.
    Receipts,
    /// The outcome of validating a catalog.
    Validation,
    /// The outcome of importing a catalog.
    Import,
    /// The list of profiles.
    Profiles,
    /// The applications listed by `list` and found by `search`.
    Applications,
    /// The status of applications.
    Status,
    /// The reports of a removal, one per application.
    Removals,
    /// The runs waiting to be resumed.
    States,
    /// The profile just saved.
    Profile,
    /// The settings listed by `settings list` and checked by `settings status`: one shape for
    /// both, the way [`Self::Applications`] serves `list` and `search`.
    Settings,
    /// The record of a settings run, printed by `settings apply` and `settings show`.
    ///
    /// The payload carries two format numbers: the envelope's own, and the record's, which is
    /// the format of the file the engine writes. That is the intended three-level pattern, and
    /// the record's number must not be stripped or renamed. The key is the first to hold an
    /// underscore, on purpose: `record` was refused because the roadmap still promises a
    /// startup-list record.
    SettingsRun,
    /// The manifest of the archive `pack` wrote.
    ///
    /// Two format numbers here too: the envelope's own, and the manifest's, which is the one of
    /// the file in the archive.
    Manifest,
}

impl JsonShape {
    /// The key the payload sits under.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Receipt => "receipt",
            Self::Run => "run",
            Self::Receipts => "receipts",
            Self::Validation => "validation",
            Self::Import => "import",
            Self::Profiles => "profiles",
            Self::Applications => "applications",
            Self::Status => "status",
            Self::Removals => "removals",
            Self::States => "states",
            Self::Profile => "profile",
            Self::Settings => "settings",
            Self::SettingsRun => "settings_run",
            Self::Manifest => "manifest",
        }
    }

    /// The format number of the shape.
    pub(crate) const fn format(self) -> u32 {
        match self {
            Self::Plan
            | Self::Receipt
            | Self::Run
            | Self::Receipts
            | Self::Validation
            | Self::Import
            | Self::Profiles
            | Self::Applications
            | Self::Status
            | Self::States
            | Self::Profile
            | Self::Settings
            | Self::SettingsRun
            | Self::Manifest => 1,
            // Raised to 2 when its payload went from a list to an object while keeping its
            // key: a reader that checks the number must not read the old shape as the new one.
            Self::Removals => 2,
        }
    }
}

/// The object printed for a payload: `format` first, then the payload under its key, then
/// `unreadable` when files could not be read.
///
/// The third entry is an added key, which does not raise a format number: the rule is stated on
/// [`JsonShape`] and is why a reader must ignore the keys it does not know. `status` took the
/// same road when it added `update_check_failed` to say that part of its source could not be
/// read (`query.rs`), and its shape stayed at format 1.
struct Envelope<'a, T> {
    shape: JsonShape,
    value: &'a T,
    unreadable: &'a [UnreadableFile],
}

impl<T: Serialize> Serialize for Envelope<'_, T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let entries = 2 + usize::from(!self.unreadable.is_empty());
        let mut map = serializer.serialize_map(Some(entries))?;
        map.serialize_entry("format", &self.shape.format())?;
        map.serialize_entry(self.shape.key(), self.value)?;
        if !self.unreadable.is_empty() {
            map.serialize_entry(unreadable::KEY, self.unreadable)?;
        }
        map.end()
    }
}
