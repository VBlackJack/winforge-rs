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

//! `plan` and `install`: from a selection to a plan, and from a plan to a receipt.
//!
//! The order of an installation is fixed and each step stops the ones after it:
//! the plan is built and shown, then elevation is checked, then the user is asked, then
//! installers are downloaded, then they run one at a time.
//!
//! `install --install-winget` adds one step, between the question and the downloads: on a
//! computer with no winget, winget is installed first. The tool probe then runs before the
//! elevation check, because the bootstrap needs administrator rights whatever the plan needs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use serde::Serialize;
use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::hosts::DownloadHost;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::detection::Inventory;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::plan::{OperationKind, Plan, ResumeState};
use winforge_core::receipt::Receipt;
use winforge_core::setting::SettingId;
use winforge_core::source::SourceKind;
use winforge_engine::profile_store::{ProfileStore, StoreError};
use winforge_engine::{
    BOOTSTRAP_HOSTS, BootstrapArtifact, BootstrapFailure, BootstrapFiles, DownloadEvent,
    DownloadOptions, DownloadSet, Executor, ExecutorOptions, PlanOptions, RunReport, build_plan,
    download_plan, plan_kind, scan_resumes, tool_name,
};

use crate::bootstrap::{
    BOOTSTRAPPED_TOOL, EXPECTED_DOWNLOAD_MEGABYTES, INSTALL_WINGET_FLAG, check_failure_text,
    deploy_failure_text, download_failure_text,
};
use crate::cli::{InstallArgs, PlanArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::profile_edit::unreadable_profile;
use crate::progress::{ProgressTracker, Report};
use crate::query::parse_app_id;
use crate::render::{
    download_text, elevation_names, engine_cause_text, not_verified, plan_report, progress_text,
    size_text, stop_lines, update_command_ids, update_summary,
};
use crate::session::{JsonShape, Session};

/// The start of the folder the bootstrap artifacts are kept in, followed by the plan
/// identifier, so that it is unique to the plan, as the plan folders are.
const BOOTSTRAP_DIRECTORY_PREFIX: &str = "winget-bootstrap-";

/// The computer the plan is built for. Nothing in the workspace detects a virtual machine
/// or a sandbox yet, so every run assumes a physical one, which restricts nothing.
pub(crate) const ASSUMED_ENVIRONMENT: Environment = Environment::PhysicalMachine;

/// Whether a plan was carried out, or stopped before anything was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Started {
    /// The plan was carried out and ended like this.
    Yes(Exit),
    /// Nothing was installed: the plan needs rights it has not got, or the user declined.
    No(Exit),
}

impl Started {
    /// How the command ends.
    pub(crate) const fn exit(self) -> Exit {
        match self {
            Self::Yes(exit) | Self::No(exit) => exit,
        }
    }
}

/// What a command that reaches [`Session::confirm_and_run`] can do about a missing winget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BootstrapOffer {
    /// The command has no flag for it (`update`, `resume`): a missing winget is a refusal,
    /// and the refusal does not name a flag the command does not have.
    NotOffered,
    /// `install` without the flag: a missing winget is a refusal that names the flag.
    Offered,
    /// `install --install-winget`: a missing winget is installed first.
    Requested,
}

/// What `--json` prints for a run: its receipt and, when the run stopped early, the state that
/// names the work left. An install run is picked up with `winforge resume`; an update run is
/// not, and is carried on with `winforge update`, which `winforge resume` says when it is asked.
/// The absence of `resume` means nothing was left. The path of the state is not part of it, so
/// that no file name is promised to a script.
#[derive(Debug, Serialize)]
struct RunPayload<'a> {
    receipt: &'a Receipt,
    #[serde(skip_serializing_if = "Option::is_none")]
    resume: Option<&'a ResumeState>,
}

/// How a run ends, from what its report holds.
///
/// A failure ends it as [`Exit::Failure`], and is never masked. A run that left work behind,
/// which is a resume state with something remaining, ends as [`Exit::Unfinished`], which says
/// more than a manual step: carrying on presents that manual step again. A state with nothing
/// remaining is a run whose last operation started a restart, and every operation ran. Otherwise
/// an outcome that is neither a success nor a failure leaves something for the person to settle
/// by hand, which is [`Exit::ManualStep`]: an update that ran and could not be verified is
/// exactly that. Only a receipt whose every entry is a success ends as [`Exit::Success`]. The
/// rule is one for installations and updates alike. It changes what an installation exits with
/// when its installer starts a restart in the middle of the plan: that run is unfinished.
pub(crate) fn run_exit(report: &RunReport) -> Exit {
    let receipt = &report.receipt;
    if receipt.failed() > 0 {
        Exit::Failure
    } else if report.resume.as_ref().is_some_and(ResumeState::has_work) {
        Exit::Unfinished
    } else if not_verified(receipt) > 0 {
        Exit::ManualStep
    } else {
        Exit::Success
    }
}

/// What was asked to be installed, and the catalog to install it from.
#[derive(Debug)]
pub struct Selection {
    /// The catalog, with the priorities a profile asked for applied to its copy.
    pub catalog: Catalog,
    /// The applications asked for, each once, in the order they were named.
    pub ids: Vec<AppId>,
    /// The settings the profile ticks, sorted by identifier. Installing ignores them: they are
    /// carried so that a profile written from this selection keeps them.
    pub settings: Vec<SettingId>,
}

/// What a `--profile` value points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileSource {
    /// A profile file on disk.
    File(PathBuf),
    /// A profile the catalog has, by name.
    Shipped(ProfileName),
    /// A profile a person saved, by name: the file in the store that declares it.
    User(PathBuf),
}

/// The separators that make a `--profile` value a path.
pub(crate) const PATH_SEPARATORS: [char; 2] = ['/', '\\'];

/// The ending that makes a `--profile` value a path, compared without case.
const PROFILE_FILE_ENDING: &str = ".toml";

/// Whether a `--profile` value names something that is on the disk.
///
/// This is a seam for one reason: a value with no separator and no extension is a path
/// only if a file of that name exists in the working directory, and a test that proves
/// that by creating one writes into the source tree, depends on the working directory
/// every other test in the binary shares, and leaves the file behind if the run is
/// interrupted. With this, the rule is a pure function and the tests state what they mean.
pub trait FileProbe {
    /// Whether `path` is there.
    fn exists(&self, path: &Path) -> bool;
}

/// The real file system, which is what every command uses.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealFiles;

impl FileProbe for RealFiles {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
}

/// Decides whether a `--profile` value is a file or a shipped profile name.
///
/// The rule, in this order:
///
/// 1. A value that contains a path separator (`/` or `\`), ends in `.toml` (any case), or
///    names something that exists on disk, is a **path**. A path that does not exist is
///    [`CliError::ProfileFileMissing`].
/// 2. Any other value is a **shipped profile name**, looked up in `catalog` without regard
///    to case or surrounding spaces, as a person typing it would expect. One the catalog
///    does not have is [`CliError::UnknownProfile`], which carries the profile names so the
///    message can say what to type instead.
///
/// A file that exists therefore wins over a profile of the same name, and a name never
/// reads the disk when no such file is there.
///
/// # Errors
///
/// Returns [`CliError::ProfileFileMissing`] and [`CliError::UnknownProfile`] as above.
pub fn resolve_profile_source(
    catalog: &Catalog,
    value: &Path,
    files: &dyn FileProbe,
) -> Result<ProfileSource, CliError> {
    resolve_profile_source_in(catalog, None, value, files)
}

/// [`resolve_profile_source`] with the store of saved profiles looked into as well.
///
/// A name that is not a path is looked up in the catalog and then in `store`. A name that
/// both have is [`CliError::ProfileNameInBoth`], never a silent pick: the store refuses to
/// create such a name, so it only comes from a folder made by hand.
///
/// # Errors
///
/// As [`resolve_profile_source`], and [`CliError::ProfileNameInBoth`],
/// [`CliError::Store`] when two saved profiles declare the name, and [`CliError::Profile`]
/// when only an unreadable saved profile bears it, by its folder.
pub fn resolve_profile_source_in(
    catalog: &Catalog,
    store: Option<&ProfileStore>,
    value: &Path,
    files: &dyn FileProbe,
) -> Result<ProfileSource, CliError> {
    let on_disk = files.exists(value);
    let reads_as_path = on_disk
        || value.to_str().is_none_or(|text| {
            text.contains(PATH_SEPARATORS)
                || text.to_ascii_lowercase().ends_with(PROFILE_FILE_ENDING)
        });
    if reads_as_path {
        return if on_disk {
            Ok(ProfileSource::File(value.to_path_buf()))
        } else {
            Err(CliError::ProfileFileMissing(value.to_path_buf()))
        };
    }

    let text = value.to_string_lossy();
    let name = ProfileName::new(text.trim().to_ascii_lowercase()).ok();
    let in_catalog = name.clone().filter(|name| catalog.profile(name).is_some());
    let saved = match (store, &name) {
        (Some(store), Some(name)) => match store.find(name) {
            Ok(stored) => Some(stored.file),
            // A name the catalog has goes to the catalog, whatever an unreadable folder of
            // the same name holds.
            Err(StoreError::NotFound(_)) => match unreadable_profile(store, name) {
                Some(error) if in_catalog.is_none() => return Err(error),
                _ => None,
            },
            Err(error) => return Err(CliError::Store(error)),
        },
        _ => None,
    };
    match (in_catalog, saved) {
        (Some(name), Some(file)) => {
            return Err(CliError::ProfileNameInBoth {
                name: name.to_string(),
                path: file,
            });
        }
        (Some(name), None) => return Ok(ProfileSource::Shipped(name)),
        (None, Some(file)) => return Ok(ProfileSource::User(file)),
        (None, None) => {}
    }
    Err(CliError::UnknownProfile {
        value: text.into_owned(),
        known: catalog
            .profiles()
            .map(|profile| profile.name.to_string())
            .chain(
                store
                    .into_iter()
                    .flat_map(ProfileStore::list)
                    .filter_map(|stored| stored.name().map(ToString::to_string)),
            )
            .collect(),
    })
}

/// Turns a profile and application names into a selection.
///
/// The profile is a shipped profile name or a file, as [`resolve_profile_source`] decides.
/// A file is read without requiring its name to match the name it declares: the file beside
/// a portable executable is called `profile.toml` whatever it is named inside.
/// It may inherit from the shipped profiles, so it is added to a copy of the catalog and
/// resolved there. An entry that is not ticked is left out.
///
/// A priority a profile gives an application moves it in the installation order for this
/// run only, by changing it on the copy the plan is built from. The planner takes no
/// priorities of its own, so this is the one way to honor them.
///
/// # Errors
///
/// Returns [`CliError::ProfileFileMissing`] and [`CliError::UnknownProfile`] when the value
/// is neither a file nor a profile, [`CliError::Profile`] when the file cannot be read or
/// parsed, [`CliError::Catalog`] when the profile inherits one that does not exist or loops,
/// [`CliError::InvalidApplication`] for a name that is not an identifier, and
/// [`CliError::NothingSelected`] when there is neither an application nor a setting.
pub fn select(
    base: &Catalog,
    profile: Option<&Path>,
    applications: &[String],
) -> Result<Selection, CliError> {
    select_in(base, None, profile, applications)
}

/// [`select`] with the store of saved profiles looked into as well, as
/// [`resolve_profile_source_in`] does.
///
/// # Errors
///
/// As [`select`], and the errors of [`resolve_profile_source_in`].
pub fn select_in(
    base: &Catalog,
    store: Option<&ProfileStore>,
    profile: Option<&Path>,
    applications: &[String],
) -> Result<Selection, CliError> {
    let mut catalog = base.clone();
    let mut settings: Vec<SettingId> = Vec::new();
    let mut ids: Vec<AppId> = Vec::new();
    let mut push = |id: AppId| {
        if !ids.contains(&id) {
            ids.push(id);
        }
    };

    if let Some(value) = profile {
        let name = match resolve_profile_source_in(&catalog, store, value, &RealFiles)? {
            ProfileSource::File(path) | ProfileSource::User(path) => {
                let declared = read_profile(&path).map_err(|source| CliError::Profile {
                    path: path.clone(),
                    source,
                })?;
                let name = declared.name.clone();
                catalog.insert_profile(declared);
                name
            }
            ProfileSource::Shipped(name) => name,
        };
        let resolved = catalog.resolve_profile(&name)?;
        settings.clone_from(&resolved.settings);
        let ticked: Vec<_> = resolved.selected().cloned().collect();
        for entry in ticked {
            if let Some(priority) = entry.priority
                && let Some(application) = catalog.application(&entry.app_id)
            {
                let mut moved = application.clone();
                moved.priority = priority;
                catalog.overlay_application(moved);
            }
            push(entry.app_id);
        }
    }
    for text in applications {
        push(parse_app_id(text)?);
    }
    if ids.is_empty() && settings.is_empty() {
        return Err(CliError::NothingSelected);
    }
    Ok(Selection {
        catalog,
        ids,
        settings,
    })
}

/// Builds the plan for a selection.
///
/// # Errors
///
/// Returns [`CliError::Engine`] when a required dependency is unknown or the dependencies
/// loop.
pub fn plan_for<I: Inventory>(selection: &Selection, inventory: &I) -> Result<Plan, CliError> {
    Ok(build_plan(
        &selection.catalog,
        &selection.ids,
        inventory,
        ASSUMED_ENVIRONMENT,
        &PlanOptions::default(),
    )?)
}

/// Asks the tool probe about each distinct source the plan uses, once per kind, and returns
/// for every tool that is absent the names of the applications that need it.
///
/// The grouping is the engine's, shared with the window.
fn missing_tools<I: Inventory>(
    session: &Session<'_, I>,
    plan: &Plan,
) -> Vec<(&'static str, Vec<String>)> {
    winforge_engine::missing_tools(session.services.tools.as_ref(), plan)
        .into_iter()
        .map(|entry| (entry.tool, entry.applications))
        .collect()
}

/// The identifier a bootstrap artifact is reported under: its file name in lower case, which
/// is a valid identifier for every artifact the engine names.
fn artifact_id(artifact: BootstrapArtifact) -> Option<AppId> {
    AppId::new(artifact.file_name().to_ascii_lowercase()).ok()
}

/// The identifier the post-deployment check is asked about. A true winget operation is
/// preferred: a Store identifier can only ever answer "no match", which proves that winget
/// started and nothing more.
fn check_identifier(plan: &Plan) -> Option<String> {
    plan.operations
        .iter()
        .find(|operation| operation.source == SourceKind::Winget)
        .or_else(|| {
            plan.operations
                .iter()
                .find(|operation| tool_name(operation.source) == Some(BOOTSTRAPPED_TOOL))
        })
        .map(|operation| operation.source_identifier.clone())
}

/// Where the installers of a plan come from.
pub(crate) enum Artifacts<'a> {
    /// Downloaded now, from the vendors, with these hosts allowed on top of the catalog's own.
    Download {
        /// The hosts vendors redirect to.
        extra_hosts: &'a [DownloadHost],
    },
    /// Read from an offline archive, already checked file by file before the run.
    Archive {
        /// The installers, ready for the executor.
        downloads: DownloadSet,
        /// The folder of the archive, named to the person when a run has to be started again.
        folder: &'a Path,
    },
}

/// Says what the download stage is doing, from the threads that do it.
pub(crate) struct DownloadReporter<'a> {
    loader: &'a FluentLanguageLoader,
    names: &'a BTreeMap<AppId, String>,
    quiet: bool,
    tracker: Mutex<ProgressTracker>,
    sink: Mutex<&'a mut (dyn std::io::Write + Send)>,
}

impl<'a> DownloadReporter<'a> {
    /// A reporter that writes to `sink`, naming applications as `names` does.
    pub(crate) fn new(
        loader: &'a FluentLanguageLoader,
        names: &'a BTreeMap<AppId, String>,
        quiet: bool,
        sink: &'a mut (dyn std::io::Write + Send),
    ) -> Self {
        Self {
            loader,
            names,
            quiet,
            tracker: Mutex::new(ProgressTracker::new()),
            sink: Mutex::new(sink),
        }
    }

    pub(crate) fn report(&self, event: &DownloadEvent) {
        if self.quiet {
            return;
        }
        let text = match event {
            DownloadEvent::Progress {
                app_id,
                done,
                total,
            } => {
                let report = self
                    .tracker
                    .lock()
                    .ok()
                    .and_then(|mut tracker| tracker.observe(app_id, *done, *total));
                report.map(|report| self.progress_line(app_id, report))
            }
            other => download_text(self.loader, other, self.names),
        };
        if let Some(text) = text
            && let Ok(mut sink) = self.sink.lock()
        {
            // A progress line is best effort: a closed pipe must not stop a download.
            let _ = writeln!(sink, "{text}");
        }
    }

    fn progress_line(&self, app_id: &AppId, report: Report) -> String {
        let name = self
            .names
            .get(app_id)
            .cloned()
            .unwrap_or_else(|| app_id.to_string());
        match report {
            Report::Percent {
                done,
                total,
                percent,
            } => fl!(
                self.loader,
                "download-progress-percent",
                name = name,
                percent = percent,
                done = size_text(self.loader, done),
                total = size_text(self.loader, total)
            ),
            Report::Bytes { done } => fl!(
                self.loader,
                "download-progress-bytes",
                name = name,
                done = size_text(self.loader, done)
            ),
        }
    }
}

impl<I: Inventory> Session<'_, I> {
    /// Says how many settings the profile ticks and the command that applies them, because
    /// `install` applies none. Nothing is said for a profile that ticks none. In JSON mode the
    /// line goes to the error stream like every other narration (see `Terminal::narration`),
    /// so the document on the output stream stays whole.
    pub(crate) fn say_profile_settings(
        &mut self,
        selection: &Selection,
        profile: Option<&Path>,
    ) -> Result<(), CliError> {
        let Some(profile) = profile else {
            return Ok(());
        };
        if selection.settings.is_empty() {
            return Ok(());
        }
        let line = fl!(
            self.loader,
            "profile-settings-not-applied-note",
            count = selection.settings.len(),
            profile = profile.display().to_string()
        );
        self.term.say(&line)
    }

    pub(crate) fn plan(&mut self, args: &PlanArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let selection = self.select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let plan = plan_for(&selection, &self.services.inventory)?;
        self.say_profile_settings(&selection, args.profile.as_deref())?;
        if self.options.json {
            self.json(JsonShape::Plan, &plan)?;
        } else {
            let report = plan_report(&self.loader, &plan, &selection.catalog);
            self.term.data(&report)?;
        }
        Ok(Exit::Success)
    }

    pub(crate) fn install(&mut self, args: &InstallArgs) -> Result<Exit, CliError> {
        if let Some(folder) = &args.from {
            return self.install_from(args, folder);
        }
        self.warn_about_waiting_resume()?;
        let loaded = self.load_catalog()?;
        let selection = self.select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let plan = plan_for(&selection, &self.services.inventory)?;
        self.say_profile_settings(&selection, args.profile.as_deref())?;

        if args.dry_run {
            if self.options.json {
                self.json(JsonShape::Plan, &plan)?;
            } else {
                let report = plan_report(&self.loader, &plan, &selection.catalog);
                self.term.data(&report)?;
            }
            return Ok(Exit::Success);
        }

        let report = plan_report(&self.loader, &plan, &selection.catalog);
        self.term.say(&report)?;
        self.term.say("")?;

        if plan.is_empty() {
            let text = fl!(self.loader, "install-nothing-to-do");
            self.term.say(&text)?;
            if self.options.json {
                self.json(JsonShape::Plan, &plan)?;
            }
            return Ok(Exit::Success);
        }

        let bootstrap = if args.install_winget {
            BootstrapOffer::Requested
        } else {
            BootstrapOffer::Offered
        };
        let started = self.confirm_and_run(
            &plan,
            &selection.catalog,
            &loaded.extra_hosts,
            args.yes,
            bootstrap,
        )?;
        Ok(started.exit())
    }

    /// The steps every run of a plan goes through, after the plan has been shown and found
    /// not empty: elevation, the question, then the download and the installation.
    ///
    /// `bootstrap` says whether the command can install winget. Only [`BootstrapOffer::Requested`]
    /// ever does, and only when the probe says winget is absent.
    pub(crate) fn confirm_and_run(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        extra_hosts: &[DownloadHost],
        yes: bool,
        bootstrap: BootstrapOffer,
    ) -> Result<Started, CliError> {
        self.confirm_and_run_with(
            plan,
            catalog,
            Artifacts::Download { extra_hosts },
            yes,
            bootstrap,
        )
    }

    /// [`Self::confirm_and_run`] with the installers coming from `artifacts`.
    pub(crate) fn confirm_and_run_with(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        artifacts: Artifacts<'_>,
        yes: bool,
        bootstrap: BootstrapOffer,
    ) -> Result<Started, CliError> {
        // With the flag, the probe runs first: the elevation the run needs is
        // `plan.needs_elevation() || bootstrap_needed`, and it must be announced before any
        // question rather than discovered after one. Without it the probe stays where it
        // always was, after the elevation check.
        let early = (bootstrap == BootstrapOffer::Requested).then(|| missing_tools(self, plan));
        let bootstrap_needed = early
            .as_ref()
            .is_some_and(|missing| missing.iter().any(|(tool, _)| *tool == BOOTSTRAPPED_TOOL));

        // Elevation is checked before anything is downloaded or installed, so that a plan
        // never stops half way for lack of rights.
        //
        // This program does not relaunch itself elevated. When that is built, it must
        // elevate only the operations that are not `per_user` (`Plan::per_user_operations`
        // names the others) and leave those to the original, unelevated process: a
        // per-user installer run through another account writes into that account's
        // profile, so the person at the keyboard would get nothing and detection would then
        // report a failure.
        if (plan.needs_elevation() || bootstrap_needed) && !self.services.elevated {
            // One message, not two: both end with the same remedy, and the bootstrap one is
            // the one that says nothing was downloaded.
            if bootstrap_needed {
                let text = fl!(
                    self.loader,
                    "bootstrap-needs-elevation",
                    tool = BOOTSTRAPPED_TOOL
                );
                self.term.problem(&text)?;
            } else {
                let names = elevation_names(plan);
                let text = if plan_kind(plan)? == OperationKind::Update {
                    fl!(
                        self.loader,
                        "update-needs-elevation",
                        count = names.len(),
                        apps = names.join(", ")
                    )
                } else {
                    fl!(
                        self.loader,
                        "install-needs-elevation",
                        count = names.len(),
                        apps = names.join(", ")
                    )
                };
                self.term.problem(&text)?;
            }
            return Ok(Started::No(Exit::NeedsElevation));
        }

        // The tools the plan names are checked once, here, after the plan is shown and before
        // anything is downloaded: a tool that is absent would otherwise fail every operation
        // that needs it, after the downloads. The probe fails closed, so a tool that is merely
        // slow or flaky still takes the loud per-operation path. A winget that is going to be
        // installed is not a refusal.
        let mut missing = early.unwrap_or_else(|| missing_tools(self, plan));
        if bootstrap_needed {
            // Only the winget entry is covered by the flag: any other absent tool is still a
            // refusal, before anything is downloaded.
            missing.retain(|(tool, _)| *tool != BOOTSTRAPPED_TOOL);
        }
        if !missing.is_empty() {
            self.report_missing_tools(&missing, bootstrap == BootstrapOffer::Offered)?;
            return Ok(Started::No(Exit::MissingTool));
        }

        let kind = plan_kind(plan)?;
        if !yes && !self.confirm(kind, plan.operations.len())? {
            let text = if kind == OperationKind::Update {
                fl!(self.loader, "update-declined")
            } else {
                fl!(self.loader, "install-declined")
            };
            self.term.say(&text)?;
            return Ok(Started::No(Exit::Declined));
        }

        self.lock_for_run()?;
        if bootstrap_needed && let Some(exit) = self.bootstrap_winget(plan, yes)? {
            return Ok(Started::No(exit));
        }
        self.carry_tidy(plan, catalog, artifacts).map(Started::Yes)
    }

    // There is no `update-tool-missing` key beside `install-tool-missing`, on purpose. An update
    // reaches `confirm_and_run` only after the update check has answered, and on a computer
    // with no winget that check fails first: the run ends at an empty plan with
    // `update-failed-winget-missing`. The install wording is therefore unreachable from an
    // update today. An update variant becomes necessary the day a failed check stops being
    // fatal.
    /// Says so for every tool that is absent. `flag_helps` chooses the wording that names
    /// `--install-winget` as the remedy: only a command that has the flag may say so, and
    /// only for the tool the flag installs.
    fn report_missing_tools(
        &mut self,
        missing: &[(&'static str, Vec<String>)],
        flag_helps: bool,
    ) -> Result<(), CliError> {
        for (tool, apps) in missing {
            let text = if flag_helps && *tool == BOOTSTRAPPED_TOOL {
                fl!(
                    self.loader,
                    "install-tool-missing-flag",
                    tool = (*tool).to_owned(),
                    apps = apps.join(", "),
                    flag = INSTALL_WINGET_FLAG
                )
            } else {
                fl!(
                    self.loader,
                    "install-tool-missing",
                    tool = (*tool).to_owned(),
                    apps = apps.join(", ")
                )
            };
            self.term.problem(&text)?;
        }
        Ok(())
    }

    /// Installs winget on a computer that has none, after the plan was agreed to.
    ///
    /// Returns `None` when the run can go on, and the exit when it must stop. Without `--yes`
    /// it asks a second question that names the size, the hosts and the account the package
    /// will be registered for. With `--yes` the flag was the agreement and nothing is asked.
    ///
    /// The working folder holds about 328 MB of artifacts and the deployment logs. It is
    /// deleted when the chain succeeds and left in place when it fails, so that the files can
    /// be looked at.
    fn bootstrap_winget(&mut self, plan: &Plan, yes: bool) -> Result<Option<Exit>, CliError> {
        // `bootstrap_needed` implies the plan holds an operation of a source winget drives, so
        // there is always an identifier; if that ever changes, the refusal says that winget is
        // missing rather than ending the run in silence.
        let Some(identifier) = check_identifier(plan) else {
            let text = fl!(
                self.loader,
                "install-tool-missing",
                tool = BOOTSTRAPPED_TOOL,
                apps = plan
                    .operations
                    .iter()
                    .map(|operation| operation.app_name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            self.term.problem(&text)?;
            return Ok(Some(Exit::MissingTool));
        };

        let size = EXPECTED_DOWNLOAD_MEGABYTES.to_string();
        if !yes && !self.bootstrap_offer_accepted(&size)? {
            let text = fl!(self.loader, "bootstrap-declined", tool = BOOTSTRAPPED_TOOL);
            self.term.say(&text)?;
            return Ok(Some(Exit::Declined));
        }

        let directory = self
            .services
            .bootstrap
            .work_root()
            .join(format!("{BOOTSTRAP_DIRECTORY_PREFIX}{}", plan.id.as_str()));
        let quiet = self.options.quiet;
        let step = |term: &mut crate::terminal::Terminal<'_>, text: String| {
            if quiet { Ok(()) } else { term.say(&text) }
        };

        let text = fl!(
            self.loader,
            "bootstrap-step-download",
            tool = BOOTSTRAPPED_TOOL,
            size = size
        );
        step(&mut self.term, text)?;
        let downloaded = self.download_bootstrap_files(&directory, quiet);
        let files = match downloaded {
            Ok(files) => files,
            Err(failure) => {
                log::debug!("bootstrap download failed: {failure:?}");
                let text = download_failure_text(&self.loader, &failure);
                return self.bootstrap_failed(&text, &directory);
            }
        };

        let text = fl!(
            self.loader,
            "bootstrap-step-deploy",
            tool = BOOTSTRAPPED_TOOL
        );
        step(&mut self.term, text)?;
        if let Err(failure) = self.services.bootstrap.deploy(&files, &directory) {
            log::debug!("bootstrap deployment failed: {failure:?}");
            let text = deploy_failure_text(&self.loader, &failure);
            return self.bootstrap_failed(&text, &directory);
        }

        let text = fl!(
            self.loader,
            "bootstrap-step-check",
            tool = BOOTSTRAPPED_TOOL
        );
        step(&mut self.term, text)?;
        if let Err(cause) = self.services.bootstrap.verify(&identifier, &directory) {
            log::debug!("bootstrap check failed: {cause:?}");
            let text = check_failure_text(&self.loader, &cause);
            return self.bootstrap_failed(&text, &directory);
        }

        if let Err(error) = std::fs::remove_dir_all(&directory) {
            log::warn!("cannot remove {}: {error}", directory.display());
        }
        let text = fl!(self.loader, "bootstrap-done", tool = BOOTSTRAPPED_TOOL);
        step(&mut self.term, text)?;
        Ok(None)
    }

    /// Asks the second question: size, hosts and the account the package is registered for.
    fn bootstrap_offer_accepted(&mut self, size: &str) -> Result<bool, CliError> {
        let account = self.services.bootstrap.account().map_or_else(
            || fl!(self.loader, "bootstrap-account-unknown"),
            |name| fl!(self.loader, "bootstrap-account-known", account = name),
        );
        let prompt = fl!(
            self.loader,
            "bootstrap-offer",
            tool = BOOTSTRAPPED_TOOL,
            size = size.to_owned(),
            hosts = BOOTSTRAP_HOSTS.join(", "),
            account = account,
            hint = fl!(self.loader, "prompt-hint")
        );
        self.ask_yes(&prompt)
    }

    /// Downloads the three artifacts, reporting through the reporter of the plan's own
    /// downloads, each artifact under an identifier made from its file name.
    fn download_bootstrap_files(
        &mut self,
        directory: &Path,
        quiet: bool,
    ) -> Result<BootstrapFiles, BootstrapFailure> {
        let names: BTreeMap<AppId, String> = BootstrapArtifact::ALL
            .iter()
            .filter_map(|artifact| {
                artifact_id(*artifact).map(|id| (id, artifact.file_name().to_owned()))
            })
            .collect();
        let reporter = DownloadReporter::new(&self.loader, &names, quiet, self.term.narration());
        self.services
            .bootstrap
            .download(directory, &mut |artifact, done, total| {
                if let Some(app_id) = artifact_id(artifact) {
                    reporter.report(&DownloadEvent::Progress {
                        app_id,
                        done,
                        total,
                    });
                }
            })
    }

    /// Says why winget was not installed and where the files were left, then ends the run as
    /// a missing tool: the computer and the cause are what they were before.
    fn bootstrap_failed(
        &mut self,
        reason: &str,
        directory: &Path,
    ) -> Result<Option<Exit>, CliError> {
        self.term.problem(reason)?;
        let kept = fl!(
            self.loader,
            "bootstrap-kept",
            path = directory.display().to_string()
        );
        self.term.problem(&kept)?;
        Ok(Some(Exit::MissingTool))
    }

    /// Says that a run stopped before the end of its plan is waiting, before a new plan is
    /// built, so that starting again does not lose it unseen. It is only named: acting on it is the
    /// user's call, with `winforge resume`, or with `winforge update` for a saved update run,
    /// which `resume` does not continue. Failing to look is not worth stopping for.
    pub(crate) fn warn_about_waiting_resume(&mut self) -> Result<(), CliError> {
        let scan = match scan_resumes(&self.services.locations.receipts) {
            Ok(scan) => scan,
            Err(error) => {
                log::warn!("cannot look for a resume state: {error}");
                return Ok(());
            }
        };
        // A damaged file is said aloud, on the error stream like `winforge resume` does, so
        // that it is not mistaken for nothing waiting. The text says it is not counted below.
        for damaged in &scan.unreadable {
            let text = fl!(
                self.loader,
                "resume-damaged",
                detail = engine_cause_text(&self.loader, &damaged.error.cause())
            );
            self.term.problem(&text)?;
        }
        if let Some(state) = scan.newest_pending() {
            let text = waiting_text(&self.loader, state);
            self.term.say(&text)?;
            self.term.say("")?;
        }
        Ok(())
    }

    /// Installs the selection of the profile at `path`, as `install --profile` does, asking
    /// first. This is what a portable run does.
    pub(crate) fn install_profile(&mut self, path: &Path) -> Result<Exit, CliError> {
        let args = InstallArgs {
            profile: Some(path.to_path_buf()),
            apps: Vec::new(),
            yes: false,
            dry_run: false,
            // The portable run never installs winget: it is a double click, and the program
            // that would be deployed is not something a person agreed to by opening a file.
            install_winget: false,
            from: None,
        };
        self.install(&args)
    }

    /// Asks whether to go ahead. Anything that is not a clear yes, including no input at
    /// all, is a no.
    ///
    /// An update asks its own question, which says that this program cannot put the previous
    /// version back: it is the only place a person is told that before it happens.
    pub(crate) fn confirm(&mut self, kind: OperationKind, count: usize) -> Result<bool, CliError> {
        let hint = fl!(self.loader, "prompt-hint");
        let prompt = if kind == OperationKind::Update {
            fl!(self.loader, "update-confirm", count = count, hint = hint)
        } else {
            fl!(self.loader, "install-confirm", count = count, hint = hint)
        };
        self.ask_yes(&prompt)
    }

    /// Writes `prompt` and reads a yes or a no, in the words of the current language.
    pub(crate) fn ask_yes(&mut self, prompt: &str) -> Result<bool, CliError> {
        let accepted = fl!(self.loader, "prompt-answers-yes");
        let answer = self.term.ask(prompt)?;
        Ok(answer.is_some_and(|answer| {
            accepted
                .split(',')
                .any(|word| word.trim().eq_ignore_ascii_case(answer.trim()))
        }))
    }

    /// Fetches the installers of `plan` from the vendors, or takes the ones an archive
    /// already holds.
    fn acquire(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        names: &BTreeMap<AppId, String>,
        artifacts: Artifacts<'_>,
    ) -> Result<DownloadSet, CliError> {
        let extra_hosts = match artifacts {
            Artifacts::Archive { downloads, .. } => return Ok(downloads),
            Artifacts::Download { extra_hosts } => extra_hosts,
        };
        // The catalog's own URLs are allowed by the download stage itself. The hosts
        // vendors redirect to are named in the shipped data file and added here, or a
        // GitHub release download is refused at its redirect.
        let mut options = DownloadOptions::default();
        options
            .allowed_hosts
            .extend(extra_hosts.iter().map(|host| host.name.clone()));

        let reporter = DownloadReporter::new(
            &self.loader,
            names,
            self.options.quiet,
            self.term.narration(),
        );
        Ok(download_plan(plan, catalog, &options, &|event| {
            reporter.report(event);
        })?)
    }

    pub(crate) fn carry_out(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        artifacts: Artifacts<'_>,
    ) -> Result<(Exit, bool), CliError> {
        let kind = plan_kind(plan)?;
        let names: BTreeMap<AppId, String> = plan
            .operations
            .iter()
            .map(|operation| (operation.app_id.clone(), operation.app_name.clone()))
            .collect();

        let quiet = self.options.quiet;
        let archive_folder = match &artifacts {
            Artifacts::Archive { folder, .. } => Some(folder.to_path_buf()),
            Artifacts::Download { .. } => None,
        };
        let downloads = self.acquire(plan, catalog, &names, artifacts)?;

        let executor_options = ExecutorOptions {
            elevated: self.services.elevated,
            ..ExecutorOptions::default()
        };
        let executor = Executor::new(
            catalog,
            &self.services.inventory,
            &self.services.drivers,
            &self.services.locations.receipts,
            executor_options,
        );
        // Armed as late as possible, so that a Ctrl+C during the plan or the downloads
        // keeps its usual meaning of ending the program.
        let stop = self.services.stop.arm(if kind == OperationKind::Update {
            fl!(self.loader, "update-stop-requested")
        } else {
            fl!(self.loader, "install-stop-requested")
        });
        let loader = &self.loader;
        let term = &mut self.term;
        let report = executor.run(plan, downloads, stop.as_ref(), &mut |event| {
            if let Some(text) = progress_text(loader, kind, event, &names) {
                let important = matches!(event, winforge_engine::ProgressEvent::Stopped { .. })
                    || matches!(
                        event,
                        winforge_engine::ProgressEvent::OperationFinished { outcome, .. }
                            // Anything that is not a success: an update that could not be
                            // verified is neither success nor failure and must not be silent.
                            if !outcome.is_success()
                    );
                if !quiet || important {
                    // Progress is best effort: a closed pipe must not stop an installation.
                    let _ = term.say(&text);
                }
            }
        })?;

        for warning in &report.warnings {
            let text = fl!(self.loader, "install-warning", detail = warning.clone());
            self.term.problem(&text)?;
        }
        self.term.say("")?;
        let summary = if kind == OperationKind::Update {
            update_summary(&self.loader, &report.receipt)
        } else {
            fl!(
                self.loader,
                "install-summary",
                succeeded = report.receipt.succeeded(),
                failed = report.receipt.failed()
            )
        };
        self.term.say(&summary)?;
        let saved = fl!(
            self.loader,
            "install-receipt-saved",
            path = report.receipt_path.display().to_string()
        );
        self.term.say(&saved)?;
        if report.receipt.restart_pending() {
            let text = if kind == OperationKind::Update {
                fl!(self.loader, "update-restart-pending")
            } else {
                fl!(self.loader, "install-restart-pending")
            };
            self.term.say(&text)?;
        }
        for line in stop_lines(&self.loader, kind, &report, &names) {
            self.term.say(&line)?;
        }
        if let Some(folder) = &archive_folder {
            self.say_offline_resume(&report, folder)?;
        }
        if self.options.json {
            let payload = RunPayload {
                receipt: &report.receipt,
                resume: report.resume.as_ref(),
            };
            self.json(JsonShape::Run, &payload)?;
        }
        Ok((run_exit(&report), report.receipt.restart_pending()))
    }
}

/// The warning about a saved run that is waiting, in the words of its kind: an install run is
/// picked up with `winforge resume`, an update run is not, and the sentence says which
/// command updates what is left.
fn waiting_text(loader: &FluentLanguageLoader, state: &ResumeState) -> String {
    if state.kind == OperationKind::Update {
        fl!(
            loader,
            "update-resume-waiting",
            count = state.remaining.len(),
            id = state.plan_id.to_string(),
            ids = update_command_ids(&state.remaining)
        )
    } else {
        fl!(
            loader,
            "install-resume-waiting",
            count = state.remaining.len(),
            id = state.plan_id.to_string()
        )
    }
}

#[cfg(test)]
mod tests {
    use winforge_engine::BootstrapArtifact;

    use super::artifact_id;

    #[test]
    fn every_bootstrap_artifact_file_name_is_a_valid_progress_identifier() {
        for artifact in BootstrapArtifact::ALL {
            assert!(
                artifact_id(artifact).is_some(),
                "{} cannot be reported as an identifier",
                artifact.file_name()
            );
        }
    }
}
