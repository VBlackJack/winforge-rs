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

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::detection::Inventory;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::plan::{OperationKind, Plan, ResumeState};
use winforge_core::receipt::Receipt;
use winforge_core::source::SourceKind;
use winforge_engine::{
    DownloadEvent, DownloadOptions, Executor, ExecutorOptions, PlanOptions, build_plan,
    download_plan, latest_resume, plan_kind, tool_name,
};

use crate::cli::{InstallArgs, PlanArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::interrupt;
use crate::progress::{ProgressTracker, Report};
use crate::query::parse_app_id;
use crate::render::{
    download_text, elevation_names, not_verified, plan_report, progress_text, size_text,
    stop_lines, update_command_ids, update_summary,
};
use crate::session::Session;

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

/// How a run ends, from what its receipt holds.
///
/// A failure ends it as [`Exit::Failure`]. Otherwise an outcome that is neither a success nor
/// a failure leaves something for the person to settle by hand, which is [`Exit::ManualStep`]:
/// an update that ran and could not be verified is exactly that. Only a receipt whose every
/// entry is a success ends as [`Exit::Success`]. The rule is one for installations and
/// updates alike; an installation cannot produce an outcome in the middle today, so for it the
/// rule changes nothing, and it stays right if one ever does.
pub(crate) fn run_exit(receipt: &Receipt) -> Exit {
    if receipt.failed() > 0 {
        Exit::Failure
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
}

/// What a `--profile` value points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileSource {
    /// A profile file on disk.
    File(PathBuf),
    /// A profile the catalog has, by name.
    Shipped(ProfileName),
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
    ProfileName::new(text.trim().to_ascii_lowercase())
        .ok()
        .filter(|name| catalog.profile(name).is_some())
        .map(ProfileSource::Shipped)
        .ok_or_else(|| CliError::UnknownProfile {
            value: text.into_owned(),
            known: catalog
                .profiles()
                .map(|profile| profile.name.to_string())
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
/// [`CliError::NothingSelected`] when there is nothing at all.
pub fn select(
    base: &Catalog,
    profile: Option<&Path>,
    applications: &[String],
) -> Result<Selection, CliError> {
    let mut catalog = base.clone();
    let mut ids: Vec<AppId> = Vec::new();
    let mut push = |id: AppId| {
        if !ids.contains(&id) {
            ids.push(id);
        }
    };

    if let Some(value) = profile {
        let name = match resolve_profile_source(&catalog, value, &RealFiles)? {
            ProfileSource::File(path) => {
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
    if ids.is_empty() {
        return Err(CliError::NothingSelected);
    }
    Ok(Selection { catalog, ids })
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

/// Says what the download stage is doing, from the threads that do it.
struct DownloadReporter<'a> {
    loader: &'a FluentLanguageLoader,
    names: &'a BTreeMap<AppId, String>,
    quiet: bool,
    tracker: Mutex<ProgressTracker>,
    sink: Mutex<&'a mut (dyn std::io::Write + Send)>,
}

impl DownloadReporter<'_> {
    fn report(&self, event: &DownloadEvent) {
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
    pub(crate) fn plan(&mut self, args: &PlanArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let selection = select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let plan = plan_for(&selection, &self.services.inventory)?;
        if self.options.json {
            self.json(&plan)?;
        } else {
            let report = plan_report(&self.loader, &plan, &selection.catalog);
            self.term.data(&report)?;
        }
        Ok(Exit::Success)
    }

    pub(crate) fn install(&mut self, args: &InstallArgs) -> Result<Exit, CliError> {
        self.warn_about_waiting_resume()?;
        let loaded = self.load_catalog()?;
        let selection = select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let plan = plan_for(&selection, &self.services.inventory)?;

        if args.dry_run {
            if self.options.json {
                self.json(&plan)?;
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
            return Ok(Exit::Success);
        }

        let started =
            self.confirm_and_run(&plan, &selection.catalog, &loaded.extra_hosts, args.yes)?;
        Ok(started.exit())
    }

    /// The steps every run of a plan goes through, after the plan has been shown and found
    /// not empty: elevation, the question, then the download and the installation.
    pub(crate) fn confirm_and_run(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        extra_hosts: &[winforge_core::catalog::hosts::DownloadHost],
        yes: bool,
    ) -> Result<Started, CliError> {
        // Elevation is checked before anything is downloaded or installed, so that a plan
        // never stops half way for lack of rights.
        //
        // This program does not relaunch itself elevated. When that is built, it must
        // elevate only the operations that are not `per_user` (`Plan::per_user_operations`
        // names the others) and leave those to the original, unelevated process: a
        // per-user installer run through another account writes into that account's
        // profile, so the person at the keyboard would get nothing and detection would then
        // report a failure.
        if plan.needs_elevation() && !self.services.elevated {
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
            return Ok(Started::No(Exit::NeedsElevation));
        }

        // The tools the plan names are checked once, here, after the plan is shown and before
        // anything is downloaded: a tool that is absent would otherwise fail every operation
        // that needs it, after the downloads. The probe fails closed, so a tool that is merely
        // slow or flaky still takes the loud per-operation path.
        if self.report_missing_tools(plan)? {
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

        self.carry_out(plan, catalog, extra_hosts).map(Started::Yes)
    }

    // There is no `update-tool-missing` key beside `install-tool-missing`, on purpose. An update
    // reaches `confirm_and_run` only after the update check has answered, and on a computer
    // with no winget that check fails first: the run ends at an empty plan with
    // `update-failed-winget-missing`. The install wording is therefore unreachable from an
    // update today. An update variant becomes necessary the day a failed check stops being
    // fatal.
    /// Asks the tool probe about each distinct source the plan uses, once per kind, and says
    /// so for every tool that is absent. Returns whether any is.
    fn report_missing_tools(&mut self, plan: &Plan) -> Result<bool, CliError> {
        let mut kinds: Vec<SourceKind> = Vec::new();
        for operation in &plan.operations {
            if !kinds.contains(&operation.source) {
                kinds.push(operation.source);
            }
        }
        // Winget and the Store share one tool: one message per tool, not per kind.
        let mut missing: Vec<(&'static str, Vec<String>)> = Vec::new();
        for kind in kinds {
            let Some(tool) = tool_name(kind) else {
                continue;
            };
            if self.services.tools.is_present(kind) {
                continue;
            }
            let index = missing
                .iter()
                .position(|(name, _)| *name == tool)
                .unwrap_or_else(|| {
                    missing.push((tool, Vec::new()));
                    missing.len() - 1
                });
            let apps = &mut missing[index].1;
            for operation in plan.operations.iter().filter(|op| op.source == kind) {
                if !apps.contains(&operation.app_name) {
                    apps.push(operation.app_name.clone());
                }
            }
        }
        for (tool, apps) in &missing {
            let text = fl!(
                self.loader,
                "install-tool-missing",
                tool = (*tool).to_owned(),
                apps = apps.join(", ")
            );
            self.term.problem(&text)?;
        }
        Ok(!missing.is_empty())
    }

    /// Says that a run stopped before the end of its plan is waiting, before a new plan is
    /// built, so that starting again does not lose it unseen. It is only named: acting on it is the
    /// user's call, with `winforge resume`, or with `winforge update` for a saved update run,
    /// which `resume` does not continue. Failing to look is not worth stopping for.
    pub(crate) fn warn_about_waiting_resume(&mut self) -> Result<(), CliError> {
        let latest = match latest_resume(&self.services.locations.receipts) {
            Ok(latest) => latest,
            Err(error) => {
                log::warn!("cannot look for a resume state: {error}");
                None
            }
        };
        if let Some(state) = latest {
            let text = waiting_text(&self.loader, &state);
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

    pub(crate) fn carry_out(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        extra_hosts: &[winforge_core::catalog::hosts::DownloadHost],
    ) -> Result<Exit, CliError> {
        let kind = plan_kind(plan)?;
        let names: BTreeMap<AppId, String> = plan
            .operations
            .iter()
            .map(|operation| (operation.app_id.clone(), operation.app_name.clone()))
            .collect();

        // The catalog's own URLs are allowed by the download stage itself. The hosts
        // vendors redirect to are named in the shipped data file and added here, or a
        // GitHub release download is refused at its redirect.
        let mut options = DownloadOptions::default();
        options
            .allowed_hosts
            .extend(extra_hosts.iter().map(|host| host.name.clone()));

        let quiet = self.options.quiet;
        let downloads = {
            let reporter = DownloadReporter {
                loader: &self.loader,
                names: &names,
                quiet,
                tracker: Mutex::new(ProgressTracker::new()),
                sink: Mutex::new(self.term.narration()),
            };
            download_plan(plan, catalog, &options, &|event| reporter.report(event))?
        };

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
        let stop = interrupt::arm(if kind == OperationKind::Update {
            fl!(self.loader, "update-stop-requested")
        } else {
            fl!(self.loader, "install-stop-requested")
        });
        let loader = &self.loader;
        let term = &mut self.term;
        let report = executor.run(plan, downloads, stop, &mut |event| {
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
        if self.options.json {
            self.json(&report.receipt)?;
        }
        Ok(run_exit(&report.receipt))
    }
}

/// The warning about a saved run that is waiting, in the words of its kind: an install run is
/// picked up with `winforge resume`, an update run is not, and the sentence says which
/// command finishes it.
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
