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

//! Carrying a plan out, one installation at a time.
//!
//! Three rules shape this module, and each is a decision recorded in `docs/decisions.md`.
//!
//! **Detection is the authority.** After every installation the application's detection
//! rule is evaluated again, and the outcome comes from that, not from the exit code. An
//! installer that dies with `STATUS_STACK_BUFFER_OVERRUN` having installed everything is
//! `Installed`; one that returns 0 having installed nothing is `ReportedButNotDetected`.
//! A family that re-launches itself and lets the process that was started finish at once
//! is given a bounded time for detection to turn positive, because waiting on a process
//! tree would need a job object and so `unsafe`.
//!
//! **Installations are serial.** A second concurrent Windows Installer transaction fails
//! with 1618, so the concurrency setting lives in [`crate::download`] only, and 1618 is
//! retried here a bounded number of times.
//!
//! **A restart stops the plan.** An installer that has already started a restart (1641)
//! takes the session with it. The run stops, writes a [`ResumeState`] and returns, rather
//! than losing the rest of the plan.
//!
//! **A stop is asked for, never forced.** A caller passes a [`StopSignal`]; it is looked at
//! between two operations and never in the middle of one, so an installer is not cut off.
//! The run then stops the way a restart stops it, with [`ResumeReason::Interrupted`].

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winforge_core::app::Application;
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionOutcome, Inventory};
use winforge_core::ids::AppId;
use winforge_core::install::ExitClass;
use winforge_core::plan::{
    AcquisitionRefusal, FailureCause, IoFailureKind, Operation, OperationKind, OperationOutcome,
    Plan, PlanId, PostRunDetection, RESUME_FORMAT, ResumeReason, ResumeState, StartRefusal,
};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt, ReceiptEntry, UninstallRecord};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;

use crate::download::{DownloadSet, DownloadedArtifact};
use crate::drivers::{DEFAULT_INSTALL_TIMEOUT, DriverReport, DriverSet, InstallRequest};
use crate::elevation::is_elevated;
use crate::error::{EngineError, IoAction, Result};
use crate::planner::plan_kind;
use crate::receipts::{
    capture_uninstall, log_relative_path, snapshot, write_receipt, write_resume,
};
use crate::stop::StopSignal;

/// How long detection is polled for after a family that detaches.
pub const DEFAULT_DETECTION_TIMEOUT: Duration = Duration::from_secs(30);

/// How far apart the detection polls are.
pub const DEFAULT_DETECTION_INTERVAL: Duration = Duration::from_secs(1);

/// How long detection is polled for after an update that winget reported as done, waiting
/// for the re-read version to become newer than the one before.
///
/// This value is insurance and not a measurement. Nothing in this repository says how long
/// after `winget upgrade` returns the registry or the file version settles; the 21.5 seconds
/// recorded for the update listing is the listing and unrelated. It is to be set from the
/// first real update run. It is shorter than [`DEFAULT_DETECTION_TIMEOUT`] because it is
/// spent at most once per update that reported success and did not move, and the stop signal
/// is only read between operations, so nothing shortens it.
pub const DEFAULT_UPDATE_SETTLE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many times an installation that met 1618 is run again.
pub const DEFAULT_ALREADY_RUNNING_RETRIES: u32 = 3;

/// How long to wait before running an installation again after 1618.
pub const DEFAULT_ALREADY_RUNNING_DELAY: Duration = Duration::from_secs(30);

/// How a run behaves.
#[derive(Debug, Clone)]
pub struct ExecutorOptions {
    /// Whether this process is elevated. The default asks the process token; a caller can
    /// state it, which is also how a test runs without administrator rights.
    pub elevated: bool,
    /// How long one installation may run.
    pub install_timeout: Duration,
    /// How long detection is polled for after a family that detaches.
    pub detection_timeout: Duration,
    /// How far apart those polls are. An update settle window uses them too.
    pub detection_interval: Duration,
    /// How long detection is polled for after an update that winget reported as done, until
    /// the version read is newer than the one before. Insurance and not a measurement: see
    /// [`DEFAULT_UPDATE_SETTLE_TIMEOUT`]; to be set from the first real update run.
    pub update_settle_timeout: Duration,
    /// How many times 1618 is retried, serially.
    pub already_running_retries: u32,
    /// How long to wait between such retries.
    pub already_running_delay: Duration,
}

impl Default for ExecutorOptions {
    fn default() -> Self {
        Self {
            elevated: is_elevated(),
            install_timeout: DEFAULT_INSTALL_TIMEOUT,
            detection_timeout: DEFAULT_DETECTION_TIMEOUT,
            detection_interval: DEFAULT_DETECTION_INTERVAL,
            update_settle_timeout: DEFAULT_UPDATE_SETTLE_TIMEOUT,
            already_running_retries: DEFAULT_ALREADY_RUNNING_RETRIES,
            already_running_delay: DEFAULT_ALREADY_RUNNING_DELAY,
        }
    }
}

/// What a run reports while it works, so that a command line or an interface can follow
/// it without the executor knowing about either.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressEvent {
    /// The run began.
    RunStarted {
        /// The plan.
        plan_id: PlanId,
        /// How many operations it holds.
        total: usize,
    },
    /// One operation began.
    OperationStarted {
        /// Its place in the plan, from 0.
        index: usize,
        /// How many operations the plan holds.
        total: usize,
        /// The application.
        app_id: AppId,
        /// Its name.
        app_name: String,
    },
    /// An installation met another transaction and is being run again.
    Retrying {
        /// The application.
        app_id: AppId,
        /// Which retry this is, from 1.
        attempt: u32,
        /// How many retries are allowed.
        of: u32,
    },
    /// Detection is being polled because the installer detaches.
    WaitingForDetection {
        /// The application.
        app_id: AppId,
        /// Which poll this is, from 1.
        attempt: u32,
    },
    /// Something worth a line that is not a failure.
    Notice {
        /// The application it concerns.
        app_id: AppId,
        /// What, in English.
        message: String,
    },
    /// One operation ended.
    OperationFinished {
        /// Its place in the plan, from 0.
        index: usize,
        /// How many operations the plan holds.
        total: usize,
        /// The application.
        app_id: AppId,
        /// What became of it.
        outcome: OperationOutcome,
    },
    /// The run stopped before the end of the plan.
    Stopped {
        /// The plan.
        plan_id: PlanId,
        /// Why.
        reason: ResumeReason,
    },
    /// The run ended, completely or not.
    Finished {
        /// The plan.
        plan_id: PlanId,
        /// How many operations ended with the user having the application.
        succeeded: usize,
        /// How many ended as a problem.
        failed: usize,
    },
}

/// What a run produced.
#[derive(Debug)]
pub struct RunReport {
    /// What was done, one entry per operation attempted.
    pub receipt: Receipt,
    /// Where the receipt was written.
    pub receipt_path: PathBuf,
    /// What to pick up after a restart, when the run stopped early.
    pub resume: Option<ResumeState>,
    /// Where the resume state was written.
    pub resume_path: Option<PathBuf>,
    /// Problems writing receipts or resume states after the run had begun. They do not
    /// undo what was installed, so they are reported rather than returned as an error.
    pub warnings: Vec<String>,
}

/// Runs plans.
pub struct Executor<'a, I: Inventory> {
    catalog: &'a Catalog,
    inventory: &'a I,
    drivers: &'a DriverSet,
    receipts_dir: PathBuf,
    options: ExecutorOptions,
}

/// How a driver call and its retries ended.
enum Ran {
    /// The last attempt ran and this is what it answered.
    Report(Result<DriverReport>),
    /// The saved installer did not pass the check before a retry, which therefore did not run.
    RecheckFailed(EngineError),
}

/// What one operation left behind.
struct Executed {
    entry: ReceiptEntry,
    /// The installer reported that it started a restart.
    restart_started: bool,
}

/// What settling one operation decided.
struct Settled {
    outcome: OperationOutcome,
    exit_code: Option<i32>,
    version_after: Option<Version>,
    uninstall: Option<UninstallRecord>,
    restart_started: bool,
    /// The SHA256 of the downloaded installer and whether the catalog pinned it.
    digest: Option<(String, bool)>,
}

impl Settled {
    /// A failure with no exit code to report: the catalog, the elevation check, detection, the
    /// download or the driver stopped it before a program ran to the end. That includes a
    /// driver that did start its program and then killed it for running too long, or lost it
    /// while waiting (see `start_refusal`). Carries the English detail and the typed cause.
    fn failed(detail: impl Into<String>, cause: FailureCause) -> Self {
        Self::of(OperationOutcome::Failed {
            class: ExitClass::Failed,
            exit_code: None,
            detail: detail.into(),
            cause,
        })
    }

    fn of(outcome: OperationOutcome) -> Self {
        Self {
            outcome,
            exit_code: None,
            version_after: None,
            uninstall: None,
            restart_started: false,
            digest: None,
        }
    }
}

impl<'a, I: Inventory> Executor<'a, I> {
    /// An executor that writes its receipts under `receipts_dir`.
    #[must_use]
    pub fn new(
        catalog: &'a Catalog,
        inventory: &'a I,
        drivers: &'a DriverSet,
        receipts_dir: impl Into<PathBuf>,
        options: ExecutorOptions,
    ) -> Self {
        Self {
            catalog,
            inventory,
            drivers,
            receipts_dir: receipts_dir.into(),
            options,
        }
    }

    /// Carries `plan` out and writes its receipt.
    ///
    /// `stop` is looked at before every operation except the first, that is between two
    /// operations and never during one. When it answers yes and operations remain, a
    /// [`ResumeState`] with [`ResumeReason::Interrupted`] is written, exactly as for a
    /// restart, and the run ends. A plan whose last operation has just finished is
    /// complete, not stopped. The first operation always runs: a caller that wants to stop
    /// before anything starts does not call `run`, and a caller that runs one-operation
    /// plans one after the other, as the window does, keeps the decision between them.
    ///
    /// `downloads` is what [`crate::download::download_plan`] fetched; a plan with no
    /// direct operation can pass [`DownloadSet::empty`]. `observer` is called for every
    /// step.
    ///
    /// A failing operation does not stop the run: it is recorded and the next one runs.
    /// Only an installer that has started a restart does, and then a [`ResumeState`] is
    /// written. A receipt is written after every operation, so a crash leaves the work done
    /// so far on record.
    ///
    /// A plan of mixed kinds, or an update plan with a source other than winget, is refused
    /// whole by [`plan_kind`] before anything runs, so that it cannot half-run. An update plan
    /// takes its own route through every stage: an updated application is present by
    /// definition, so the install path's "already present" check would answer for it and
    /// report a success for work that was never done. [`Self::execute`] dispatches on the
    /// operation's kind for that reason.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`plan_kind`] for a plan of mixed kinds or an update plan that
    /// is not all winget. Returns another error only when the receipts folder cannot be
    /// created, which is checked before anything is installed.
    pub fn run(
        &self,
        plan: &Plan,
        downloads: DownloadSet,
        stop: &dyn StopSignal,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Result<RunReport> {
        let fresh = Receipt {
            format: RECEIPT_FORMAT,
            plan_id: plan.id.clone(),
            started_at: jiff::Timestamp::now(),
            finished_at: None,
            entries: Vec::new(),
        };
        self.run_onto(plan, fresh, downloads, stop, observer)
    }

    /// [`Self::run`] on top of a receipt that already holds entries, which is how a caller
    /// that runs one plan in several calls keeps every write of the receipt whole.
    ///
    /// `so_far` keeps its entries and its `started_at`; its plan identifier and format are
    /// set to the plan's and the current ones. Every receipt written during the call, and the
    /// one in the report, holds `so_far`'s entries followed by the new ones. `finished_at`
    /// follows the rule of [`Self::run`]: it is written on the final write of a run that is
    /// not waiting for a restart, so a caller that runs one operation at a time resets it
    /// after each call.
    ///
    /// # Errors
    ///
    /// The errors of [`Self::run`].
    pub fn run_onto(
        &self,
        plan: &Plan,
        so_far: Receipt,
        mut downloads: DownloadSet,
        stop: &dyn StopSignal,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Result<RunReport> {
        // The shape check only: the kind itself is dispatched per operation in `execute`.
        plan_kind(plan)?;
        std::fs::create_dir_all(&self.receipts_dir)
            .map_err(|error| EngineError::io(IoAction::Create, &self.receipts_dir, error))?;

        let total = plan.operations.len();
        let mut receipt = Receipt {
            format: RECEIPT_FORMAT,
            plan_id: plan.id.clone(),
            finished_at: None,
            ..so_far
        };
        let mut warnings = Vec::new();
        let mut resume = None;
        let mut resume_file = None;
        observer(&ProgressEvent::RunStarted {
            plan_id: plan.id.clone(),
            total,
        });

        for (index, operation) in plan.operations.iter().enumerate() {
            if index > 0 && stop.stop_requested() {
                let state = resume_state(plan, index - 1, false, ResumeReason::Interrupted);
                self.stop_run(plan, &state, observer, &mut warnings, &mut resume_file);
                resume = Some(state);
                break;
            }
            observer(&ProgressEvent::OperationStarted {
                index,
                total,
                app_id: operation.app_id.clone(),
                app_name: operation.app_name.clone(),
            });
            let executed = self.execute(plan, operation, &mut downloads, observer);
            observer(&ProgressEvent::OperationFinished {
                index,
                total,
                app_id: operation.app_id.clone(),
                outcome: executed.entry.outcome.clone(),
            });
            let unconfirmed = !executed.entry.outcome.is_success();
            receipt.entries.push(executed.entry);
            self.save_receipt(&receipt, &mut warnings);

            if executed.restart_started {
                let reason = ResumeReason::RestartStarted {
                    app_id: operation.app_id.clone(),
                };
                let state = resume_state(plan, index, unconfirmed, reason);
                self.stop_run(plan, &state, observer, &mut warnings, &mut resume_file);
                resume = Some(state);
                break;
            }
        }

        if !resume.as_ref().is_some_and(ResumeState::has_work) {
            receipt.finished_at = Some(jiff::Timestamp::now());
        }
        let receipt_path = match write_receipt(&self.receipts_dir, &receipt) {
            Ok(path) => path,
            Err(error) => {
                warnings.push(format!("cannot write the receipt: {error}"));
                self.receipts_dir.clone()
            }
        };
        observer(&ProgressEvent::Finished {
            plan_id: plan.id.clone(),
            succeeded: receipt.succeeded(),
            failed: receipt.failed(),
        });
        Ok(RunReport {
            receipt,
            receipt_path,
            resume,
            resume_path: resume_file,
            warnings,
        })
    }

    /// Saves `state`, tells the observer the run stopped and why. A restart and a stop that
    /// was asked for both end here, so the resume state, the event and the report agree.
    fn stop_run(
        &self,
        plan: &Plan,
        state: &ResumeState,
        observer: &mut dyn FnMut(&ProgressEvent),
        warnings: &mut Vec<String>,
        resume_file: &mut Option<PathBuf>,
    ) {
        match write_resume(&self.receipts_dir, state) {
            Ok(path) => *resume_file = Some(path),
            Err(error) => warnings.push(format!("cannot write the resume state: {error}")),
        }
        observer(&ProgressEvent::Stopped {
            plan_id: plan.id.clone(),
            reason: state.reason.clone(),
        });
    }

    fn save_receipt(&self, receipt: &Receipt, warnings: &mut Vec<String>) {
        if let Err(error) = write_receipt(&self.receipts_dir, receipt) {
            log::warn!("cannot write the receipt: {error}");
            warnings.push(format!("cannot write the receipt: {error}"));
        }
    }

    fn execute(
        &self,
        plan: &Plan,
        operation: &Operation,
        downloads: &mut DownloadSet,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Executed {
        let started_at = jiff::Timestamp::now();
        let clock = Instant::now();
        let log_relative = log_relative_path(&plan.id, operation.app_id.as_str());
        let log_path = self.receipts_dir.join(&log_relative);

        let mut version_before = None;
        let settled = match self.catalog.application(&operation.app_id) {
            None => Settled::failed(
                format!("{} is not in the catalog", operation.app_id),
                FailureCause::NotInCatalog,
            ),
            Some(application) => {
                let before = self.detect(application);
                version_before = before.version().cloned();
                match operation.kind {
                    OperationKind::Install => {
                        if before.is_present() {
                            Settled::of(OperationOutcome::AlreadyPresent {
                                version: version_before.clone(),
                            })
                        } else if let Some(blocker) = before.blocker() {
                            // `is_present` is false for an absence and for a refusal to look
                            // alike. Only a conclusive `Absent` allows an installation: an
                            // application detection could not look at may already be there.
                            Settled::failed(
                                format!(
                                    "detection could not determine whether {} is installed \
                                     ({blocker}), so it is not installed",
                                    operation.app_name
                                ),
                                FailureCause::DetectionInconclusive { blocker },
                            )
                        } else {
                            self.install(operation, application, downloads, &log_path, observer)
                        }
                    }
                    // The guard inverts for an update: presence is the precondition, not the
                    // reason to do nothing.
                    OperationKind::Update => {
                        if before.is_present() {
                            self.update(
                                operation,
                                application,
                                version_before.as_ref(),
                                &log_path,
                                observer,
                            )
                        } else {
                            // Updating something absent is the reinstall this project fears
                            // most. The planner already refuses it; this is the second rail.
                            //
                            // `is_present` is false for an absence and for a refusal to look
                            // alike, and those are different answers: only a conclusive
                            // `Absent` may be called an absence.
                            match before.blocker() {
                                Some(blocker) => Settled::failed(
                                    format!(
                                        "detection could not determine whether {} is installed \
                                         ({blocker}), so it is not updated",
                                        operation.app_name
                                    ),
                                    FailureCause::DetectionInconclusive { blocker },
                                ),
                                None => Settled::failed(
                                    format!(
                                        "{} is not detected as installed, so it is not \
                                         updated: updating something absent would be a \
                                         reinstall",
                                        operation.app_name
                                    ),
                                    FailureCause::NotInstalled,
                                ),
                            }
                        }
                    }
                }
            }
        };

        let log_written = log_path.is_file();
        let entry = ReceiptEntry {
            kind: operation.kind,
            app_id: operation.app_id.clone(),
            app_name: operation.app_name.clone(),
            source: operation.source,
            source_identifier: operation.source_identifier.clone(),
            started_at,
            duration_ms: u64::try_from(clock.elapsed().as_millis()).unwrap_or(u64::MAX),
            version_before,
            version_after: settled.version_after,
            exit_code: settled.exit_code,
            outcome: settled.outcome,
            uninstall: settled.uninstall,
            log: log_written.then_some(log_relative),
            artifact_sha256: settled.digest.as_ref().map(|(sha, _)| sha.clone()),
            digest_verified: settled
                .digest
                .as_ref()
                .is_some_and(|(_, verified)| *verified),
            removed_at: None,
        };
        Executed {
            entry,
            restart_started: settled.restart_started,
        }
    }

    /// Everything between "detection says it is absent" and "here is what became of it".
    fn install(
        &self,
        operation: &Operation,
        application: &Application,
        downloads: &mut DownloadSet,
        log_path: &Path,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Settled {
        let mut digest = None;
        let mut settled = self.install_inner(
            operation,
            application,
            downloads,
            log_path,
            observer,
            &mut digest,
        );
        settled.digest = digest;
        settled
    }

    fn install_inner(
        &self,
        operation: &Operation,
        application: &Application,
        downloads: &mut DownloadSet,
        log_path: &Path,
        observer: &mut dyn FnMut(&ProgressEvent),
        digest: &mut Option<(String, bool)>,
    ) -> Settled {
        if let Some(refused) = self.refuse_without_elevation(operation) {
            return refused;
        }
        let Some(driver) = self.drivers.for_source(operation.source) else {
            return Settled::failed(
                EngineError::NoDriver {
                    source_kind: operation.source,
                }
                .to_string(),
                FailureCause::SourceNotSupported {
                    source: operation.source,
                },
            );
        };

        let artifact = match Self::take_artifact(operation, downloads, log_path, observer) {
            Ok(artifact) => artifact,
            Err(error) => return Settled::failed(error.to_string(), installer_failure(&error)),
        };
        *digest = artifact
            .as_ref()
            .map(|found| (found.sha256.to_string(), found.digest_verified));

        let before_packages = snapshot(self.inventory);
        let request = InstallRequest {
            operation,
            application,
            artifact: artifact.as_ref().map(|found| found.path.as_path()),
            log_path: Some(log_path),
            timeout: self.options.install_timeout,
        };
        // The first attempt ran what `take_artifact` just checked; every later one is
        // checked again, because the wait before a retry is the window for a swap.
        let recheck = || {
            artifact
                .as_ref()
                .map_or(Ok(()), DownloadedArtifact::verify_unchanged)
        };
        let ran = self.run_with_retries(operation, observer, || driver.install(&request), &recheck);
        let report = match ran {
            Ran::Report(Ok(report)) => report,
            Ran::Report(Err(error)) => {
                // The log says where the installer came from: end it on what went wrong.
                // Without an artifact there may be no log, and a note would create one.
                if artifact.is_some() {
                    append_note(log_path, &error.to_string());
                }
                return Settled::failed(
                    error.to_string(),
                    FailureCause::DriverCouldNotStart {
                        refusal: start_refusal(&error),
                    },
                );
            }
            Ran::RecheckFailed(error) => return Self::recheck_failed(&error, log_path),
        };

        let after = self.confirm(operation, application, &report, None, observer);
        self.settle(operation, application, &report, &after, &before_packages)
    }

    /// The failure for a saved installer that did not pass the check between two attempts: its
    /// bytes changed, or it can no longer be read.
    fn recheck_failed(error: &EngineError, log_path: &Path) -> Settled {
        append_note(log_path, &error.to_string());
        Settled::failed(error.to_string(), installer_failure(error))
    }

    /// The refusal for an operation that needs an elevated process when this one is not.
    fn refuse_without_elevation(&self, operation: &Operation) -> Option<Settled> {
        (operation.requires_elevation && !self.options.elevated).then(|| {
            Settled::failed(
                format!(
                    "{} needs an elevated process and this one is not; start WinForge as an \
                     administrator and run the plan again",
                    operation.app_name
                ),
                FailureCause::ElevationRequired,
            )
        })
    }

    /// Runs `call`, again while the driver says another transaction is in progress and the
    /// bounded number of retries is not used up.
    ///
    /// `recheck` runs after the wait and right before each retry, never before the first
    /// attempt: an installer that changed on disk since it was saved, or can no longer be
    /// read, is not run again.
    ///
    /// The [`ProgressEvent::Retrying`] event is emitted before the wait and the recheck, so a
    /// file that changed or can no longer be read can announce a retry that then does not happen.
    fn run_with_retries(
        &self,
        operation: &Operation,
        observer: &mut dyn FnMut(&ProgressEvent),
        call: impl Fn() -> Result<DriverReport>,
        recheck: &dyn Fn() -> Result<()>,
    ) -> Ran {
        let mut attempt = 0;
        loop {
            match call() {
                Ok(report)
                    if report.class.is_retryable()
                        && attempt < self.options.already_running_retries =>
                {
                    attempt += 1;
                    observer(&ProgressEvent::Retrying {
                        app_id: operation.app_id.clone(),
                        attempt,
                        of: self.options.already_running_retries,
                    });
                    std::thread::sleep(self.options.already_running_delay);
                    if let Err(error) = recheck() {
                        break Ran::RecheckFailed(error);
                    }
                }
                other => break Ran::Report(other),
            }
        }
    }

    /// Everything between "detection says it is present" and "here is what became of the
    /// update". `before` is the version detection read just before.
    fn update(
        &self,
        operation: &Operation,
        application: &Application,
        before: Option<&Version>,
        log_path: &Path,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Settled {
        if let Some(refused) = self.refuse_without_elevation(operation) {
            return refused;
        }
        let Some(driver) = self.drivers.for_source(operation.source) else {
            return Settled::failed(
                EngineError::NoDriver {
                    source_kind: operation.source,
                }
                .to_string(),
                FailureCause::SourceNotSupported {
                    source: operation.source,
                },
            );
        };
        let request = InstallRequest {
            operation,
            application,
            artifact: None,
            log_path: Some(log_path),
            timeout: self.options.install_timeout,
        };
        let ran =
            self.run_with_retries(operation, observer, || driver.upgrade(&request), &|| Ok(()));
        let report = match ran {
            Ran::Report(Ok(report)) => report,
            // An update checks nothing, so this arm only keeps the match total.
            Ran::RecheckFailed(error) => return Self::recheck_failed(&error, log_path),
            Ran::Report(Err(error)) => {
                return Settled::failed(
                    error.to_string(),
                    FailureCause::DriverCouldNotStart {
                        refusal: start_refusal(&error),
                    },
                );
            }
        };

        let after = self.confirm(operation, application, &report, before, observer);
        let settled = Self::settle_update(&report, before, &after);
        Self::note_advisory_exit(operation, &report, &settled, log_path, observer);
        settled
    }

    /// Records winget's "nothing applicable" and "no installed package" where a person
    /// reading the run will find them.
    ///
    /// They are never a verdict of their own, and the update outcomes carry no free text about
    /// them. The receipt keeps only the exit code, so the sentence goes into the run log, and
    /// into a live notice when the verdict is not a success, which is where it explains
    /// something. The receipt itself does not carry it.
    fn note_advisory_exit(
        operation: &Operation,
        report: &DriverReport,
        settled: &Settled,
        log_path: &Path,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) {
        let sentence = match report.class {
            ExitClass::NoApplicableUpgrade => "winget found nothing applicable to update",
            ExitClass::NoInstalledPackage => {
                "winget does not see this package as installed, so it is not the package this \
                 program believes is installed"
            }
            // Named rather than a wildcard, so that a new class has to be decided here, which is
            // what `classify_removal` does deliberately and for the same reason.
            ExitClass::Reported
            | ExitClass::RebootRequired
            | ExitClass::RebootInitiated
            | ExitClass::AlreadyRunning
            | ExitClass::UserCancelled
            | ExitClass::AnotherVersionPresent
            | ExitClass::Failed
            | ExitClass::Unknown => return,
        };
        let message = format!("{sentence} (exit code {})", report.exit_code);
        append_note(log_path, &message);
        if !settled.outcome.is_success() {
            observer(&ProgressEvent::Notice {
                app_id: operation.app_id.clone(),
                message,
            });
        }
    }

    /// The downloaded installer for a direct operation, and nothing for the others.
    fn take_artifact(
        operation: &Operation,
        downloads: &mut DownloadSet,
        log_path: &Path,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Result<Option<DownloadedArtifact>> {
        if operation.source != SourceKind::Direct {
            return Ok(None);
        }
        let artifact = downloads
            .take(&operation.app_id)
            .ok_or_else(|| EngineError::MissingArtifact(operation.app_id.clone()))??;
        let origin = if artifact.from_archive {
            format!("read from the archive (packed from {})", artifact.final_url)
        } else {
            format!("downloaded from {}", artifact.final_url)
        };
        // The last look before the installer is spawned, and before the log claims anything
        // about it: what is on disk must still be what was hashed when it was saved.
        if let Err(error) = artifact.verify_unchanged() {
            append_note(log_path, &format!("{origin}: {error}"));
            return Err(error);
        }
        let line = if artifact.digest_verified {
            format!("{origin}, SHA256 {} matches the catalog", artifact.sha256)
        } else {
            let message = format!(
                "the catalog pins no SHA256 for this installer, so it is unverified (SHA256 {})",
                artifact.sha256
            );
            observer(&ProgressEvent::Notice {
                app_id: operation.app_id.clone(),
                message: message.clone(),
            });
            format!("{origin}, {message}")
        };
        append_note(log_path, &line);
        Ok(Some(artifact))
    }

    /// Evaluates detection after the installer ran, polling when the family detaches.
    ///
    /// For an update, `before` is the version read before it ran and the window is a
    /// different one: see [`Self::confirm_update`].
    fn confirm(
        &self,
        operation: &Operation,
        application: &Application,
        report: &DriverReport,
        before: Option<&Version>,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> DetectionOutcome {
        if operation.kind == OperationKind::Update {
            return self.confirm_update(operation, application, report, before, observer);
        }
        let mut after = self.detect(application);
        let reported_success = matches!(
            report.class,
            ExitClass::Reported | ExitClass::RebootRequired
        );
        let detaches = operation.source == SourceKind::Direct
            && application.install.family.detaches()
            && reported_success;
        if after.is_present() || !detaches {
            return after;
        }

        let deadline = Instant::now() + self.options.detection_timeout;
        let mut attempt = 0;
        while !after.is_present() && Instant::now() < deadline {
            attempt += 1;
            observer(&ProgressEvent::WaitingForDetection {
                app_id: operation.app_id.clone(),
                attempt,
            });
            std::thread::sleep(self.options.detection_interval);
            after = self.detect(application);
        }
        after
    }

    /// The settle window of an update: polls until the version read is newer than `before`.
    ///
    /// Gated on winget having reported plain success, and on `before` being comparable. Without
    /// the first, the window would arm for every update that did not move, which is up to the
    /// timeout times every operation of the run, with nothing to shorten it. A pending
    /// restart is not success here: the new version cannot be registered before the restart,
    /// so waiting for it is pointless. Without the second, no reading could ever be newer.
    fn confirm_update(
        &self,
        operation: &Operation,
        application: &Application,
        report: &DriverReport,
        before: Option<&Version>,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> DetectionOutcome {
        let mut after = self.detect(application);
        let moved = |outcome: &DetectionOutcome| match (before, outcome.version()) {
            (Some(before), Some(after)) => after.is_newer_than(before),
            _ => false,
        };
        let waits =
            report.class == ExitClass::Reported && before.is_some_and(Version::is_comparable);
        if !waits || moved(&after) {
            return after;
        }

        let deadline = Instant::now() + self.options.update_settle_timeout;
        let mut attempt = 0;
        while !moved(&after) && Instant::now() < deadline {
            attempt += 1;
            observer(&ProgressEvent::WaitingForDetection {
                app_id: operation.app_id.clone(),
                attempt,
            });
            std::thread::sleep(self.options.detection_interval);
            after = self.detect(application);
        }
        after
    }

    /// The verdict of an update, from comparing what detection read before and after.
    ///
    /// The order is the specification, and the re-read decides first. Detection is the
    /// authority and the exit code is advisory: a version that moved up means the user has the
    /// newer version, whatever the driver's exit class said, exactly as an install whose
    /// installer crashed with the application present counts as installed. The class is
    /// consulted only when the re-read gives no verdict in favour of the update:
    ///
    /// 1. A pending restart (reboot required or initiated) is
    ///    [`OperationOutcome::UpdatedPendingRestart`], whatever the re-read shows: the new
    ///    version cannot be registered until the restart.
    /// 2. Both readings comparable and the re-read newer: [`OperationOutcome::Updated`].
    /// 3. The driver failed outright: [`OperationOutcome::Failed`].
    /// 4. Otherwise the comparison: backwards or did not move. When the two readings cannot be
    ///    compared, the re-read says which of three things happened: the application is gone
    ///    ([`OperationOutcome::UpdatedButNotDetected`], a failure), detection could not look
    ///    ([`OperationOutcome::UpdateUnverified`] naming the blocker), or it is there with a
    ///    version that cannot be ranked ([`OperationOutcome::UpdateUnverified`] without one).
    ///
    /// Winget's "nothing applicable" and "no installed package" are never a verdict of their
    /// own, so they fall through to step 4 like any class that is not a failure.
    ///
    /// The exposure, which is the price of the rule: a version that moved up is not proof that
    /// *this* run moved it. Another process can have done it, winget's own background
    /// maintenance or the application's internal updater, and then this program takes the
    /// credit. The same exposure already exists on the install path for the same reason, so
    /// accepting it here is parity and not a new risk. The attribution is not certain.
    ///
    /// The asymmetry with an install is deliberate. For an install the question is presence,
    /// and the exit code is a hint. For an update the question is a comparison, and
    /// [`Version::is_comparable`] decides whether there is a verdict at all. That is why the
    /// last step is [`OperationOutcome::UpdateUnverified`] and not a default of "did not
    /// move": a refusal to rank is not an absence of change. And an application that detection
    /// no longer finds is not a refusal to rank either: it is a measurement, and the worst one.
    fn settle_update(
        report: &DriverReport,
        before: Option<&Version>,
        after: &DetectionOutcome,
    ) -> Settled {
        let after_version = after.version();
        let mut settled = Self::update_verdict(report, before, after);
        settled.exit_code = Some(report.exit_code);
        settled.version_after = after_version.cloned();
        settled.restart_started = report.class == ExitClass::RebootInitiated;
        settled
    }

    fn update_verdict(
        report: &DriverReport,
        before: Option<&Version>,
        after: &DetectionOutcome,
    ) -> Settled {
        let after_version = after.version();
        // 1. A restart is pending: the new version cannot be registered until it happens,
        // so this takes precedence over the comparison.
        if matches!(
            report.class,
            ExitClass::RebootRequired | ExitClass::RebootInitiated
        ) {
            return Settled::of(OperationOutcome::UpdatedPendingRestart {
                before: before.cloned(),
                after: after_version.cloned(),
            });
        }
        // 2. The re-read is newer: the user has the newer version, whatever the exit class.
        if let (Some(before), Some(after)) = (before, after_version)
            && after.is_newer_than(before)
        {
            return Settled::of(OperationOutcome::Updated {
                from: before.clone(),
                to: after.clone(),
            });
        }
        // 3. The driver failed outright and the re-read does not say otherwise.
        if matches!(
            report.class,
            ExitClass::Failed
                | ExitClass::AlreadyRunning
                | ExitClass::UserCancelled
                | ExitClass::AnotherVersionPresent
                | ExitClass::Unknown
        ) {
            return Settled::of(OperationOutcome::Failed {
                class: report.class,
                exit_code: Some(report.exit_code),
                detail: update_failure_detail(report, before, after),
                cause: FailureCause::ProgramFailed {
                    what_ran: report.what_ran,
                    after: update_post_run(before, after),
                },
            });
        }
        // 4. The comparison, or no verdict.
        if let (Some(before), Some(after)) = (before, after_version)
            && before.is_comparable()
            && after.is_comparable()
        {
            // No newer-than arm: step 2 has the same predicate and already returned.
            return Settled::of(if before.is_newer_than(after) {
                OperationOutcome::UpdateMovedBackwards {
                    from: before.clone(),
                    to: after.clone(),
                }
            } else {
                // Numerically equal, which is not the same as written equal: both readings
                // are kept so that the sentence does not claim a reading it did not make.
                OperationOutcome::UpdateDidNotMove {
                    before: before.clone(),
                    after: after.clone(),
                }
            });
        }
        // No comparison is possible. Three different measurements reach this point and they
        // must not collapse into one sentence:
        // - detection looked and the application is gone: a failure of its own, not a hole;
        // - detection could not look at all: no verdict, and the obstacle is named;
        // - detection found it but at least one version is unreadable or not comparable.
        if matches!(after, DetectionOutcome::Absent) {
            return Settled::of(OperationOutcome::UpdatedButNotDetected {
                before: before.cloned(),
            });
        }
        if let Some(blocker) = after.blocker() {
            return Settled::of(OperationOutcome::UpdateUnverified {
                before: before.cloned(),
                after: None,
                blocker: Some(blocker),
            });
        }
        Settled::of(OperationOutcome::UpdateUnverified {
            before: before.cloned(),
            after: after_version.cloned(),
            blocker: None,
        })
    }

    /// Decides the outcome from detection, not from the exit code.
    fn settle(
        &self,
        operation: &Operation,
        application: &Application,
        report: &DriverReport,
        after: &DetectionOutcome,
        before_packages: &[winforge_core::detection::InstalledPackage],
    ) -> Settled {
        let restart_started = report.class == ExitClass::RebootInitiated;
        let reported_success = matches!(
            report.class,
            ExitClass::Reported | ExitClass::RebootRequired | ExitClass::RebootInitiated
        );
        let pending_restart = matches!(
            report.class,
            ExitClass::RebootRequired | ExitClass::RebootInitiated
        );
        let mut settled = if after.is_present() {
            let version = after.version().cloned();
            let outcome = if pending_restart {
                OperationOutcome::InstalledPendingRestart {
                    version: version.clone(),
                }
            } else {
                OperationOutcome::Installed {
                    version: version.clone(),
                }
            };
            let mut settled = Settled::of(outcome);
            settled.version_after = version;
            let after_packages = snapshot(self.inventory);
            settled.uninstall = capture_uninstall(
                operation.kind,
                application,
                settled.version_after.as_ref(),
                operation.source,
                &operation.source_identifier,
                before_packages,
                &after_packages,
            );
            settled
        } else if reported_success {
            // The installer says it did its work and detection does not find it.
            Settled::of(OperationOutcome::ReportedButNotDetected {
                exit_code: report.exit_code,
            })
        } else {
            Settled::of(OperationOutcome::Failed {
                class: report.class,
                exit_code: Some(report.exit_code),
                detail: failure_detail(report, after),
                cause: FailureCause::ProgramFailed {
                    what_ran: report.what_ran,
                    after: install_post_run(after),
                },
            })
        };
        settled.exit_code = Some(report.exit_code);
        settled.restart_started = restart_started;
        settled
    }

    fn detect(&self, application: &Application) -> DetectionOutcome {
        match self.inventory.evaluate(&application.detection) {
            Ok(outcome) => outcome,
            Err(error) => DetectionOutcome::Failed {
                reason: I::failure(&error),
            },
        }
    }
}

/// What detection said after an install failed: it could not look, or it looked and the
/// application was not there.
fn install_post_run(after: &DetectionOutcome) -> PostRunDetection {
    after
        .blocker()
        .map_or(PostRunDetection::NotFoundAfterwards, |blocker| {
            PostRunDetection::Inconclusive { blocker }
        })
}

/// What detection said after an update failed: it could not look, or what it read before and
/// afterwards.
fn update_post_run(before: Option<&Version>, after: &DetectionOutcome) -> PostRunDetection {
    after.blocker().map_or_else(
        || PostRunDetection::VersionsRead {
            before: before.cloned(),
            after: after.version().cloned(),
        },
        |blocker| PostRunDetection::Inconclusive { blocker },
    )
}

/// Why an operation fails when its installer cannot be handed to the driver.
///
/// It rests on a convention: a download fails while creating, saving or writing its file and
/// never reports [`IoAction::Read`]. Only the later look at a saved file reads it, so that
/// error means the file was saved and the program could not be started. Everything else is an
/// installer that was not obtained, changed bytes included.
fn installer_failure(error: &EngineError) -> FailureCause {
    if let EngineError::Io {
        action: IoAction::Read,
        ..
    } = error
    {
        FailureCause::DriverCouldNotStart {
            refusal: start_refusal(error),
        }
    } else {
        FailureCause::InstallerNotObtained {
            refusal: acquisition_refusal(error),
        }
    }
}

/// The verdict of a failed download, in the vocabulary of the core.
///
/// Exhaustive on purpose: a new engine error has to be placed here. The variants that a
/// download cannot produce read as [`AcquisitionRefusal::Unknown`], which says nothing, rather
/// than as an invented reason.
fn acquisition_refusal(error: &EngineError) -> AcquisitionRefusal {
    match error {
        EngineError::InvalidUrl { .. }
        | EngineError::HostNotAllowed { .. }
        | EngineError::InsecureUrl { .. }
        | EngineError::TooManyRedirects { .. } => AcquisitionRefusal::AddressRefused,
        EngineError::Network { .. } => AcquisitionRefusal::Unreachable,
        EngineError::HttpStatus { .. } => AcquisitionRefusal::ServerRefused,
        EngineError::NotAnInstaller { .. } => AcquisitionRefusal::NotAnInstaller,
        EngineError::TooLarge { .. } => AcquisitionRefusal::TooLarge,
        EngineError::DigestMismatch { .. } | EngineError::ArtifactChanged(_) => {
            AcquisitionRefusal::DigestMismatch
        }
        EngineError::Io { source, .. } => AcquisitionRefusal::NotSaved {
            failure: IoFailureKind::from(source),
        },
        EngineError::MissingArtifact(_) => AcquisitionRefusal::NotDownloaded,
        EngineError::Core(_)
        | EngineError::Json { .. }
        | EngineError::ToolMissing { .. }
        | EngineError::Spawn { .. }
        | EngineError::Timeout { .. }
        | EngineError::CannotRunUnattended { .. }
        | EngineError::ReceiptFormat { .. }
        | EngineError::ResumeFormat { .. }
        | EngineError::NoDriver { .. }
        | EngineError::UpgradeNotSupported { .. }
        | EngineError::MixedOperationKinds { .. }
        | EngineError::UpdateSourceNotWinget { .. }
        | EngineError::Inventory(_) => AcquisitionRefusal::Unknown,
    }
}

/// The verdict of a driver that could not run its program to the end, in the vocabulary of
/// the core.
///
/// Exhaustive on purpose, like [`acquisition_refusal`]. One known imprecision: the runner
/// reports a failed wait on a program that did start as the same error as a failed start, so
/// that case reads as [`StartRefusal::CouldNotStart`].
///
/// The action of an [`EngineError::Io`] tells what failed. [`IoAction::Read`] is an installer
/// that could not be read before it was run, by the driver or by the check of the saved file,
/// so the program could not be started. Every other action reads as
/// [`StartRefusal::LogUnavailable`]: preparing the log in the runner only reports
/// [`IoAction::Create`], [`IoAction::Open`] and [`IoAction::Share`].
fn start_refusal(error: &EngineError) -> StartRefusal {
    match error {
        EngineError::ToolMissing { .. } => StartRefusal::CouldNotStart {
            failure: IoFailureKind::NotFound,
        },
        EngineError::Spawn { source, .. }
        | EngineError::Io {
            action: IoAction::Read,
            source,
            ..
        } => StartRefusal::CouldNotStart {
            failure: IoFailureKind::from(source),
        },
        EngineError::Timeout { seconds, .. } => StartRefusal::TimedOut { seconds: *seconds },
        EngineError::CannotRunUnattended { obstacle, .. } => StartRefusal::NeedsWindow {
            obstacle: *obstacle,
        },
        EngineError::Io { source, .. } => StartRefusal::LogUnavailable {
            failure: IoFailureKind::from(source),
        },
        EngineError::MissingArtifact(_) => StartRefusal::NoInstallerFile,
        EngineError::UpgradeNotSupported { .. } => StartRefusal::UpdateNotSupported,
        EngineError::Core(_)
        | EngineError::Json { .. }
        | EngineError::InvalidUrl { .. }
        | EngineError::HostNotAllowed { .. }
        | EngineError::InsecureUrl { .. }
        | EngineError::TooManyRedirects { .. }
        | EngineError::HttpStatus { .. }
        | EngineError::Network { .. }
        | EngineError::NotAnInstaller { .. }
        | EngineError::TooLarge { .. }
        | EngineError::DigestMismatch { .. }
        | EngineError::ArtifactChanged(_)
        | EngineError::ReceiptFormat { .. }
        | EngineError::ResumeFormat { .. }
        | EngineError::NoDriver { .. }
        | EngineError::MixedOperationKinds { .. }
        | EngineError::UpdateSourceNotWinget { .. }
        | EngineError::Inventory(_) => StartRefusal::Unknown,
    }
}

fn update_failure_detail(
    report: &DriverReport,
    before: Option<&Version>,
    after: &DetectionOutcome,
) -> String {
    let reading = |version: Option<&Version>| {
        version.map_or_else(|| "no version".to_owned(), ToString::to_string)
    };
    match after.blocker() {
        Some(blocker) => format!(
            "{}; and detection could not confirm anything: {blocker}",
            report.exit_sentence()
        ),
        None => format!(
            "{}; detection read {} before and {} afterwards",
            report.exit_sentence(),
            reading(before),
            reading(after.version())
        ),
    }
}

fn failure_detail(report: &DriverReport, after: &DetectionOutcome) -> String {
    // The typed blocker travels as a value in the cause (see `install_post_run`, which reads
    // the same `blocker()`); `detail` is still a `String`, so it also gets the blocker in its
    // English wording, for the logs.
    match after.blocker() {
        Some(blocker) => {
            format!(
                "{}; and detection could not confirm anything: {blocker}",
                report.exit_sentence()
            )
        }
        None => format!(
            "{}, and the application was not found afterwards",
            report.exit_sentence()
        ),
    }
}

/// What to pick up after the operation at `stopped_at` started a restart.
///
/// `completed` holds every operation that reached an outcome, successful or not: a failed
/// one is on the receipt and is not silently run again. The operation whose installer
/// started the restart goes back to `remaining` when detection did not find it, because it
/// has not been confirmed yet and the next plan will detect it again.
fn resume_state(
    plan: &Plan,
    stopped_at: usize,
    unconfirmed: bool,
    reason: ResumeReason,
) -> ResumeState {
    let finished_through = if unconfirmed {
        stopped_at
    } else {
        stopped_at + 1
    };
    let ids = |operations: &[Operation]| -> Vec<AppId> {
        operations
            .iter()
            .map(|operation| operation.app_id.clone())
            .collect()
    };
    let (done, left) = plan
        .operations
        .split_at(finished_through.min(plan.operations.len()));
    ResumeState {
        format: RESUME_FORMAT,
        plan_id: plan.id.clone(),
        stopped_at: jiff::Timestamp::now(),
        reason,
        completed: ids(done),
        remaining: ids(left),
        // Derived from the plan so that it cannot disagree with it. A plan that cannot give a
        // kind never gets this far, and one that somehow does reads as the default.
        kind: plan_kind(plan).unwrap_or_default(),
    }
}

fn append_note(path: &Path, line: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "# {line}");
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use winforge_core::plan::{AcquisitionRefusal, FailureCause, IoFailureKind, StartRefusal};
    use winforge_core::source::{Sha256Digest, SourceKind};

    use super::{acquisition_refusal, installer_failure, start_refusal};
    use crate::error::{ArtifactChange, EngineError, IoAction, RequiredTool, UrlRefusal};
    use crate::verify::{ContentKind, InstallerRefusal};

    fn url() -> String {
        "https://example.com/setup.exe".to_owned()
    }

    #[test]
    fn every_refusal_a_download_can_produce_is_placed_on_its_own_verdict() {
        let io = |kind| EngineError::io(IoAction::Save, PathBuf::from("x"), kind);
        let cases = [
            (
                EngineError::InvalidUrl {
                    url: url(),
                    reason: UrlRefusal::NoHost,
                },
                AcquisitionRefusal::AddressRefused,
            ),
            (
                EngineError::HostNotAllowed {
                    host: "example.com".to_owned(),
                    url: url(),
                    redirect: None,
                },
                AcquisitionRefusal::AddressRefused,
            ),
            (
                EngineError::InsecureUrl {
                    url: url(),
                    redirect: None,
                },
                AcquisitionRefusal::AddressRefused,
            ),
            (
                EngineError::TooManyRedirects {
                    url: url(),
                    limit: 5,
                },
                AcquisitionRefusal::AddressRefused,
            ),
            (
                EngineError::Network {
                    url: url(),
                    message: "dns".to_owned(),
                },
                AcquisitionRefusal::Unreachable,
            ),
            (
                EngineError::HttpStatus {
                    url: url(),
                    status: 404,
                },
                AcquisitionRefusal::ServerRefused,
            ),
            (
                EngineError::NotAnInstaller {
                    url: url(),
                    refusal: InstallerRefusal::WrongKind {
                        found: ContentKind::Html,
                        expected: Vec::new(),
                        media: None,
                    },
                },
                AcquisitionRefusal::NotAnInstaller,
            ),
            (
                EngineError::TooLarge {
                    url: url(),
                    limit: 1,
                },
                AcquisitionRefusal::TooLarge,
            ),
            (
                EngineError::io(
                    IoAction::Write,
                    PathBuf::from("x"),
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ),
                AcquisitionRefusal::NotSaved {
                    failure: IoFailureKind::PermissionDenied,
                },
            ),
            (
                io(std::io::Error::other("disk full")),
                AcquisitionRefusal::NotSaved {
                    failure: IoFailureKind::Other {
                        detail: "disk full".to_owned(),
                    },
                },
            ),
            (
                EngineError::MissingArtifact(app()),
                AcquisitionRefusal::NotDownloaded,
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(acquisition_refusal(&error), expected, "{error}");
        }
    }

    #[test]
    fn an_error_a_download_cannot_produce_reads_as_unknown_and_not_as_a_reason() {
        let error = EngineError::NoDriver {
            source_kind: SourceKind::Direct,
        };
        assert_eq!(acquisition_refusal(&error), AcquisitionRefusal::Unknown);
    }

    #[test]
    fn every_error_a_driver_can_produce_is_placed_on_its_own_verdict() {
        let cases = [
            (
                EngineError::ToolMissing {
                    tool: RequiredTool::Choco,
                },
                StartRefusal::CouldNotStart {
                    failure: IoFailureKind::NotFound,
                },
            ),
            (
                EngineError::Spawn {
                    program: "msiexec".to_owned(),
                    source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                },
                StartRefusal::CouldNotStart {
                    failure: IoFailureKind::PermissionDenied,
                },
            ),
            (
                EngineError::Timeout {
                    program: "msiexec".to_owned(),
                    seconds: 90,
                },
                StartRefusal::TimedOut { seconds: 90 },
            ),
            (
                EngineError::io(
                    IoAction::Share,
                    PathBuf::from("log"),
                    std::io::Error::other("locked"),
                ),
                StartRefusal::LogUnavailable {
                    failure: IoFailureKind::Other {
                        detail: "locked".to_owned(),
                    },
                },
            ),
            (
                EngineError::io(
                    IoAction::Open,
                    PathBuf::from("log"),
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ),
                StartRefusal::LogUnavailable {
                    failure: IoFailureKind::PermissionDenied,
                },
            ),
            (
                EngineError::io(
                    IoAction::Create,
                    PathBuf::from("logs"),
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ),
                StartRefusal::LogUnavailable {
                    failure: IoFailureKind::PermissionDenied,
                },
            ),
            (
                EngineError::io(
                    IoAction::Read,
                    PathBuf::from("setup.exe"),
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                ),
                StartRefusal::CouldNotStart {
                    failure: IoFailureKind::PermissionDenied,
                },
            ),
            (
                EngineError::MissingArtifact(app()),
                StartRefusal::NoInstallerFile,
            ),
            (
                EngineError::UpgradeNotSupported {
                    source_kind: SourceKind::Chocolatey,
                },
                StartRefusal::UpdateNotSupported,
            ),
            // Defence in depth: the planner skips an application whose installer cannot run
            // unattended (`SkipReason::CannotRunUnattended`), so no plan it builds reaches
            // this arm in production. It is covered so that a plan built by other means is
            // still placed on its own verdict.
            (
                EngineError::CannotRunUnattended {
                    app_id: app(),
                    obstacle: winforge_core::install::UnattendedObstacle::ResponseFileRequired,
                },
                StartRefusal::NeedsWindow {
                    obstacle: winforge_core::install::UnattendedObstacle::ResponseFileRequired,
                },
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(start_refusal(&error), expected, "{error}");
        }
    }

    #[test]
    fn an_error_a_driver_cannot_produce_reads_as_unknown_and_not_as_a_reason() {
        let error = EngineError::HttpStatus {
            url: url(),
            status: 500,
        };
        assert_eq!(start_refusal(&error), StartRefusal::Unknown);
    }

    #[test]
    fn only_an_unreadable_saved_installer_is_a_program_that_could_not_start() {
        let denied = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let io = |action| EngineError::io(action, PathBuf::from("setup.exe"), denied());
        let not_obtained = |refusal| FailureCause::InstallerNotObtained { refusal };
        let not_saved = || {
            not_obtained(AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::PermissionDenied,
            })
        };
        let cases = [
            (
                io(IoAction::Read),
                FailureCause::DriverCouldNotStart {
                    refusal: StartRefusal::CouldNotStart {
                        failure: IoFailureKind::PermissionDenied,
                    },
                },
            ),
            (io(IoAction::Write), not_saved()),
            (io(IoAction::Save), not_saved()),
            (io(IoAction::Create), not_saved()),
            (
                EngineError::ArtifactChanged(Box::new(ArtifactChange {
                    path: PathBuf::from("setup.exe"),
                    recorded: Sha256Digest::from_bytes([0; 32]),
                    actual: Sha256Digest::from_bytes([1; 32]),
                })),
                not_obtained(AcquisitionRefusal::DigestMismatch),
            ),
            (
                EngineError::MissingArtifact(app()),
                not_obtained(AcquisitionRefusal::NotDownloaded),
            ),
            (
                EngineError::Network {
                    url: url(),
                    message: "dns".to_owned(),
                },
                not_obtained(AcquisitionRefusal::Unreachable),
            ),
            (
                EngineError::HttpStatus {
                    url: url(),
                    status: 404,
                },
                not_obtained(AcquisitionRefusal::ServerRefused),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(installer_failure(&error), expected, "{error}");
        }
    }

    fn app() -> winforge_core::ids::AppId {
        winforge_core::ids::AppId::new("tool").unwrap()
    }
}
