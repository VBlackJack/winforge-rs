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
use winforge_core::detection::{DetectionFailure, DetectionOutcome, Inventory};
use winforge_core::ids::AppId;
use winforge_core::install::ExitClass;
use winforge_core::plan::{Operation, OperationOutcome, Plan, PlanId, ResumeReason, ResumeState};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt, ReceiptEntry, UninstallRecord};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;

use crate::download::{DownloadSet, DownloadedArtifact};
use crate::drivers::{DEFAULT_INSTALL_TIMEOUT, DriverReport, DriverSet, InstallRequest};
use crate::elevation::is_elevated;
use crate::error::{EngineError, Result};
use crate::planner::ensure_only_installs;
use crate::receipts::{
    capture_uninstall, log_relative_path, resume_path, snapshot, write_receipt, write_resume,
};
use crate::stop::StopSignal;

/// How long detection is polled for after a family that detaches.
pub const DEFAULT_DETECTION_TIMEOUT: Duration = Duration::from_secs(30);

/// How far apart the detection polls are.
pub const DEFAULT_DETECTION_INTERVAL: Duration = Duration::from_secs(1);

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
    /// How far apart those polls are.
    pub detection_interval: Duration,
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
    fn failed(detail: impl Into<String>) -> Self {
        Self::of(OperationOutcome::Failed {
            class: ExitClass::Failed,
            exit_code: None,
            detail: detail.into(),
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
    /// A plan holding any operation that is not an install is refused
    /// whole, before anything runs, so that a mixed plan cannot half-run. This is a rail and
    /// not a feature: carrying out an update is not implemented, and this guarantees that a
    /// plan built by `build_update_plan` cannot report success while doing nothing (an
    /// updated application is present by definition, so the check below for "already
    /// present" would otherwise answer for it).
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::OperationNotImplemented`] for a plan holding an update. Returns
    /// another error only when the receipts folder cannot be created, which is checked
    /// before anything is installed.
    pub fn run(
        &self,
        plan: &Plan,
        mut downloads: DownloadSet,
        stop: &dyn StopSignal,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> Result<RunReport> {
        ensure_only_installs(plan)?;
        std::fs::create_dir_all(&self.receipts_dir).map_err(|error| {
            EngineError::io(
                format!("cannot create {}", self.receipts_dir.display()),
                error,
            )
        })?;

        let total = plan.operations.len();
        let mut receipt = Receipt {
            format: RECEIPT_FORMAT,
            plan_id: plan.id.clone(),
            started_at: jiff::Timestamp::now(),
            finished_at: None,
            entries: Vec::new(),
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

        receipt.finished_at = Some(jiff::Timestamp::now());
        let receipt_path = crate::receipts::receipt_path(&self.receipts_dir, &plan.id);
        match write_receipt(&self.receipts_dir, &receipt) {
            Ok(_) => {}
            Err(error) => warnings.push(format!("cannot write the receipt: {error}")),
        }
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
            Ok(_) => *resume_file = Some(resume_path(&self.receipts_dir, &plan.id)),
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
            None => Settled::failed(format!("{} is not in the catalog", operation.app_id)),
            Some(application) => {
                let before = self.detect(application);
                version_before = before.version().cloned();
                if before.is_present() {
                    Settled::of(OperationOutcome::AlreadyPresent {
                        version: version_before.clone(),
                    })
                } else {
                    self.install(operation, application, downloads, &log_path, observer)
                }
            }
        };

        let log_written = log_path.is_file();
        let entry = ReceiptEntry {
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
        if operation.requires_elevation && !self.options.elevated {
            return Settled::failed(format!(
                "{} needs an elevated process and this one is not; start WinForge as an \
                 administrator and run the plan again",
                operation.app_name
            ));
        }
        let Some(driver) = self.drivers.for_source(operation.source) else {
            return Settled::failed(
                EngineError::NoDriver {
                    source_kind: operation.source.to_string(),
                }
                .to_string(),
            );
        };

        let artifact = match Self::take_artifact(operation, downloads, log_path, observer) {
            Ok(artifact) => artifact,
            Err(error) => return Settled::failed(error.to_string()),
        };
        *digest = artifact
            .as_ref()
            .map(|found| (found.sha256.to_string(), found.digest_verified));
        let artifact = artifact.map(|found| found.path);

        let before_packages = snapshot(self.inventory);
        let request = InstallRequest {
            operation,
            application,
            artifact: artifact.as_deref(),
            log_path: Some(log_path),
            timeout: self.options.install_timeout,
        };
        let report = {
            let mut attempt = 0;
            loop {
                match driver.install(&request) {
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
                    }
                    other => break other,
                }
            }
        };
        let report = match report {
            Ok(report) => report,
            Err(error) => return Settled::failed(error.to_string()),
        };

        let after = self.confirm(operation, application, &report, observer);
        self.settle(operation, application, &report, &after, &before_packages)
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
        let line = if artifact.digest_verified {
            format!(
                "downloaded from {}, SHA256 {} matches the catalog",
                artifact.final_url, artifact.sha256
            )
        } else {
            let message = format!(
                "the catalog pins no SHA256 for this installer, so it is unverified (SHA256 {})",
                artifact.sha256
            );
            observer(&ProgressEvent::Notice {
                app_id: operation.app_id.clone(),
                message: message.clone(),
            });
            format!("downloaded from {}, {message}", artifact.final_url)
        };
        append_note(log_path, &line);
        Ok(Some(artifact))
    }

    /// Evaluates detection after the installer ran, polling when the family detaches.
    fn confirm(
        &self,
        operation: &Operation,
        application: &Application,
        report: &DriverReport,
        observer: &mut dyn FnMut(&ProgressEvent),
    ) -> DetectionOutcome {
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
                application,
                operation.source,
                &operation.source_identifier,
                before_packages,
                &after_packages,
            );
            settled
        } else if reported_success {
            // The installer says it did its work and detection does not find it.
            Settled::of(OperationOutcome::ReportedButNotDetected {
                exit_code: report.exit_code.unwrap_or(0),
            })
        } else {
            Settled::of(OperationOutcome::Failed {
                class: report.class,
                exit_code: report.exit_code,
                detail: failure_detail(report, after),
            })
        };
        settled.exit_code = report.exit_code;
        settled.restart_started = restart_started;
        settled
    }

    fn detect(&self, application: &Application) -> DetectionOutcome {
        match self.inventory.evaluate(&application.detection) {
            Ok(outcome) => outcome,
            Err(error) => DetectionOutcome::Failed {
                reason: DetectionFailure::lookup_failed(&error),
            },
        }
    }
}

fn failure_detail(report: &DriverReport, after: &DetectionOutcome) -> String {
    // The detail is free text by design (see `OperationOutcome::Failed`), so the typed
    // cause is put into it in its English wording.
    match after.blocker() {
        Some(blocker) => {
            format!(
                "{}; and detection could not confirm anything: {blocker}",
                report.message
            )
        }
        None => format!(
            "{}, and the application was not found afterwards",
            report.message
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
        plan_id: plan.id.clone(),
        stopped_at: jiff::Timestamp::now(),
        reason,
        completed: ids(done),
        remaining: ids(left),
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
