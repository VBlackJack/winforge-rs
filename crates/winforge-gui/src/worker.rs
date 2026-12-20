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

//! Running a plan on a worker thread, and turning what it reports into events the window can
//! receive.
//!
//! The engine is blocking and this workspace has no async runtime. A run therefore lives on a
//! `std::thread` of its own and reports through the engine's progress callback. The callback
//! pushes into an unbounded `futures` channel, which is the one mechanism that can be written
//! to from a plain thread without waiting: `iced` turns the receiving end into a
//! [`iced::Task`] with `Task::stream`, and each event reaches `update` as a message. The
//! window thread never blocks and the worker never waits for the window.
//!
//! # The run lock
//!
//! [`execute_saving`] takes the account's run lock itself, on the worker thread, and holds it
//! to the end of the run. The window never takes it, and in particular not around the
//! relaunch of an elevated copy: that copy runs as the same account and would find the lock
//! taken. Only the process that executes holds it.
//!
//! # Cancelling
//!
//! The window promises that Cancel stops *after the current installation*. [`execute`] runs the
//! plan one operation at a time, each as a one-operation plan with the plan's own identifier,
//! looks at the cancel flag between two of them, and keeps the receipt whole by handing the
//! receipt so far to the engine, which writes the merged receipt after each. The flag is also
//! passed to the engine as its stop signal, which the engine never looks at before the first
//! operation of a plan, so with one-operation plans the check here is the one that decides.
//! Downloads are the exception: the engine's download stage is one blocking call, so a
//! cancellation asked during it takes effect when it ends, before the first installation.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::futures::channel::mpsc;
use iced::futures::{Stream, StreamExt};
use winforge_core::detection::Inventory;
use winforge_core::ids::AppId;
use winforge_core::plan::{
    Operation, OperationOutcome, Plan, RESUME_FORMAT, ResumeReason, ResumeState,
};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};
use winforge_engine::EngineCause;
use winforge_engine::download::{DownloadEvent, DownloadSet, download_plan};
use winforge_engine::drivers::DriverSet;
use winforge_engine::executor::{Executor, ExecutorOptions, ProgressEvent};
use winforge_engine::receipts::{find_resume, mark_resume_taken_up, write_receipt, write_resume};
use winforge_engine::{RunLock, RunLockError, acquire_run_lock, discard_plan_downloads};

use crate::machine::{Machine, RunJob};

/// What a run reports while it works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEvent {
    /// The run began. `total` is the number of operations in the plan.
    Started {
        /// How many operations the plan holds.
        total: usize,
    },
    /// The download stage reported.
    Download(DownloadEvent),
    /// The installation stage reported. The indexes and totals are those of the whole plan.
    Install(ProgressEvent),
    /// The run is over, whichever way.
    Ended(Box<RunEnd>),
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndKind {
    /// Every operation was attempted.
    Completed,
    /// The user asked to stop and the run did, after the installation it was in.
    Cancelled,
    /// An installer started a restart, so the run stopped and saved what is left.
    RestartStarted {
        /// The application whose installer did it.
        app_id: AppId,
    },
    /// Something prevented the run from carrying on.
    Aborted(AbortCause),
}

/// Why a run could not carry on, as data: the window words it, in the language it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AbortCause {
    /// The engine refused or failed.
    Engine(EngineCause),
    /// Another run of this program holds the run lock for this account, so nothing was
    /// downloaded or run. Not serialised: it only ever reaches the window.
    AnotherRun,
    /// The run's thread ended without reporting how it ended.
    EndedWithoutReport,
}

/// A problem beside a run that otherwise finished, as data. None of them undoes what was
/// installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunWarning {
    /// A receipt could not be written.
    ReceiptNotSaved {
        /// Why.
        cause: EngineCause,
    },
    /// The state needed to resume a stopped run could not be written.
    ResumeStateNotSaved {
        /// Why.
        cause: EngineCause,
    },
    /// A warning the engine worded itself, in English. The engine's report carries these as
    /// text, so they are shown as they came until it reports them as data.
    Engine {
        /// The engine's sentence.
        detail: String,
    },
}

/// What a run produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEnd {
    /// How it ended.
    pub kind: EndKind,
    /// What was done, one entry per operation attempted.
    pub receipt: Receipt,
    /// Where the receipt was written, or `None` when no receipt was written for this run: the
    /// write failed, or another run held the folder and nothing was written into it.
    pub receipt_path: Option<PathBuf>,
    /// The applications that were not attempted, in plan order.
    pub remaining: Vec<AppId>,
    /// Problems writing receipts or resume states. They do not undo what was installed.
    pub warnings: Vec<RunWarning>,
}

/// Runs `job` against `inventory` and `drivers`, one operation at a time.
///
/// See the module documentation for why it is not one call to the engine's executor. Nothing
/// here panics: a failure of the engine itself ends the run as [`EndKind::Aborted`] with what
/// was done so far. A cancel here is a plain cancel: see [`execute_saving`] for the one that
/// also saves what is left.
pub fn execute<I: Inventory>(
    inventory: &I,
    drivers: &DriverSet,
    options: &ExecutorOptions,
    job: &RunJob,
    cancel: &AtomicBool,
    emit: &(dyn Fn(RunEvent) + Sync),
) -> RunEnd {
    execute_saving(
        inventory,
        drivers,
        options,
        job,
        &Flags {
            cancel,
            save_remaining: &AtomicBool::new(false),
        },
        emit,
    )
}

/// The two flags the window raises during a run.
#[derive(Debug, Clone, Copy)]
pub struct Flags<'a> {
    /// Stop after the installation in progress.
    pub cancel: &'a AtomicBool,
    /// When a stop happens, also write a resume state for what is left: the window is closing
    /// and the person must be able to pick the run up again.
    pub save_remaining: &'a AtomicBool,
}

/// [`execute`], with the flag that says a stop must also save what is left.
///
/// The run lock of the account is taken first, before anything is downloaded, and held to the
/// very end: a second run, from this window or from the command line, would otherwise race the
/// first on the installer mutex and on the receipts.
pub fn execute_saving<I: Inventory>(
    inventory: &I,
    drivers: &DriverSet,
    options: &ExecutorOptions,
    job: &RunJob,
    flags: &Flags<'_>,
    emit: &(dyn Fn(RunEvent) + Sync),
) -> RunEnd {
    let plan = job.plan.as_ref();
    let total = plan.operations.len();
    let mut receipt = Receipt {
        format: RECEIPT_FORMAT,
        plan_id: plan.id.clone(),
        started_at: jiff::Timestamp::now(),
        finished_at: None,
        entries: Vec::new(),
    };
    let mut warnings = Vec::new();
    emit(RunEvent::Started { total });

    let (_lock, mut downloads, mut kind) = begin(plan, job, emit);
    if matches!(kind, EndKind::Aborted(AbortCause::AnotherRun)) {
        return refused(plan, receipt, kind);
    }
    let started = matches!(kind, EndKind::Completed);
    let mut remaining = if started {
        Vec::new()
    } else {
        ids_from(&plan.operations)
    };
    let runnable: &[Operation] = if started { &plan.operations } else { &[] };
    for (index, operation) in runnable.iter().enumerate() {
        if flags.cancel.load(Ordering::SeqCst) {
            kind = EndKind::Cancelled;
            remaining = ids_from(&plan.operations[index..]);
            if flags.save_remaining.load(Ordering::SeqCst) {
                save_interrupted(job, plan, index, &mut warnings);
            }
            break;
        }
        let single = single_operation_plan(plan, operation);
        let mut turn = DownloadSet::empty();
        if let Some(result) = downloads.take(&operation.app_id) {
            turn.insert(operation.app_id.clone(), result);
        }
        let executor = Executor::new(
            &job.catalog,
            inventory,
            drivers,
            &job.receipts_dir,
            options.clone(),
        );
        let outcome =
            executor.run_onto(&single, receipt.clone(), turn, flags.cancel, &mut |event| {
                forward(event, index, total, emit);
            });
        let report = match outcome {
            Ok(report) => report,
            Err(error) => {
                kind = EndKind::Aborted(AbortCause::Engine(error.cause()));
                remaining = ids_from(&plan.operations[index..]);
                break;
            }
        };
        warnings.extend(engine_warnings(report.warnings));
        let restarted = report.resume.is_some();
        // The engine's receipt holds what was there before; only the new entries count.
        let unconfirmed = report
            .receipt
            .entries
            .iter()
            .skip(receipt.entries.len())
            .any(|entry| !entry.outcome.is_success());
        // The engine wrote this merged receipt after the operation; it only finishes a run
        // that got through, which the window decides below.
        receipt = report.receipt;
        receipt.finished_at = None;
        save(&job.receipts_dir, &receipt, &mut warnings);

        if restarted {
            let finished_through = if unconfirmed { index } else { index + 1 };
            let (done, left) = plan
                .operations
                .split_at(finished_through.min(plan.operations.len()));
            let state = restart_state(plan, operation, done, left);
            if let Err(error) = write_resume(&job.receipts_dir, &state) {
                warnings.push(RunWarning::ResumeStateNotSaved {
                    cause: error.cause(),
                });
            }
            kind = EndKind::RestartStarted {
                app_id: operation.app_id.clone(),
            };
            remaining = state.remaining;
            break;
        }
    }

    // A restart started by the last operation leaves nothing to pick up: the plan got through.
    let got_through =
        matches!(kind, EndKind::Completed | EndKind::RestartStarted { .. }) && remaining.is_empty();
    if got_through {
        receipt.finished_at = Some(jiff::Timestamp::now());
    }
    let receipt_path = save(&job.receipts_dir, &receipt, &mut warnings);
    // Still under the run lock: a command line `resume` that gets in after the run must not
    // find the state this run took up.
    mark_taken_up(job, plan, &kind);
    discard_after_clean_run(job, &kind, &receipt);
    RunEnd {
        kind,
        receipt,
        receipt_path,
        remaining,
        warnings,
    }
}

/// The end of a run that another run kept from starting. Another run holds the folder, so
/// nothing is written into it, not even an empty receipt.
fn refused(plan: &Plan, receipt: Receipt, kind: EndKind) -> RunEnd {
    RunEnd {
        kind,
        receipt,
        receipt_path: None,
        remaining: ids_from(&plan.operations),
        warnings: Vec::new(),
    }
}

/// Takes the run lock, then downloads. The lock is returned so that the caller holds it to the
/// end; a run that cannot start comes back as the kind it ends with, and with nothing fetched.
fn begin(
    plan: &Plan,
    job: &RunJob,
    emit: &(dyn Fn(RunEvent) + Sync),
) -> (Option<RunLock>, DownloadSet, EndKind) {
    let lock = match acquire_run_lock(&job.receipts_dir) {
        Ok(lock) => lock,
        Err(RunLockError::Busy) => {
            let kind = EndKind::Aborted(AbortCause::AnotherRun);
            return (None, DownloadSet::empty(), kind);
        }
        // A lock that cannot be taken is a refusal too: never run without it.
        Err(RunLockError::Engine(error)) => {
            let kind = EndKind::Aborted(AbortCause::Engine(error.cause()));
            return (None, DownloadSet::empty(), kind);
        }
    };
    match fetch_downloads(plan, job, emit) {
        Ok(set) => (Some(lock), set, EndKind::Completed),
        // A plan the engine refuses whole is not started: nothing is done.
        Err(error) => (
            Some(lock),
            DownloadSet::empty(),
            EndKind::Aborted(AbortCause::Engine(error.cause())),
        ),
    }
}

/// Writes the state that lets the run be picked up where a stop before operation `index` left
/// it. A failure is a warning: the stop itself is not undone.
fn save_interrupted(job: &RunJob, plan: &Plan, index: usize, warnings: &mut Vec<RunWarning>) {
    let (done, left) = plan.operations.split_at(index.min(plan.operations.len()));
    let state = ResumeState {
        format: RESUME_FORMAT,
        plan_id: plan.id.clone(),
        stopped_at: jiff::Timestamp::now(),
        reason: ResumeReason::Interrupted,
        completed: ids_from(done),
        remaining: ids_from(left),
        // Derived from the plan so that it cannot disagree with it.
        kind: winforge_engine::plan_kind(plan).unwrap_or_default(),
    };
    if let Err(error) = write_resume(&job.receipts_dir, &state) {
        warnings.push(RunWarning::ResumeStateNotSaved {
            cause: error.cause(),
        });
    }
}

/// Removes the downloads of a plan that went through without a single failure and with no
/// restart pending: nothing is left to resume, so they are only taking room. Anything else
/// keeps them. A failure to remove them is logged and nothing more.
fn discard_after_clean_run(job: &RunJob, kind: &EndKind, receipt: &Receipt) {
    let untidy = |outcome: &OperationOutcome| {
        !outcome.is_success()
            || matches!(
                outcome,
                OperationOutcome::InstalledPendingRestart { .. }
                    | OperationOutcome::UpdatedPendingRestart { .. }
            )
    };
    if !matches!(kind, EndKind::Completed)
        || receipt.entries.iter().any(|entry| untidy(&entry.outcome))
    {
        return;
    }
    if let Err(error) = discard_plan_downloads(&job.download.work_root, &receipt.plan_id) {
        log::warn!("cannot remove the downloads of the finished run: {error}");
    }
    // The stopped run this one took up is finished with too: its folder is only taking room.
    if let Some(resumed) = job
        .resumed
        .as_ref()
        .filter(|resumed| **resumed != receipt.plan_id)
        && let Err(error) = discard_plan_downloads(&job.download.work_root, resumed)
    {
        log::warn!("cannot remove the downloads of the stopped run: {error}");
    }
}

/// Marks the resume state this run took up as done, when the run carried it out. An aborted
/// run did not, so the saved list stays. A completed run finished it, and one that restarted
/// again saved what is left under its own identifier. A plain cancel writes no state, but one
/// for a closing window saves what is left under the run's own identifier: that state, once it
/// is on disk, replaces the old list.
fn mark_taken_up(job: &RunJob, plan: &Plan, kind: &EndKind) {
    let Some(resumed) = job.resumed.as_ref() else {
        return;
    };
    let carried_out = matches!(kind, EndKind::Completed | EndKind::RestartStarted { .. })
        || (matches!(kind, EndKind::Cancelled)
            && *resumed != plan.id
            && matches!(
                find_resume(&job.receipts_dir, &plan.id),
                Ok(Some(state)) if state.reason == ResumeReason::Interrupted
            ));
    if carried_out && let Err(error) = mark_resume_taken_up(&job.receipts_dir, resumed) {
        log::warn!("cannot mark the resume state as done: {error}");
    }
}

/// What to pick up after the installer of `restarted` started a restart: `done` is what
/// reached an outcome and `left` is what is still to run.
fn restart_state(
    plan: &Plan,
    restarted: &Operation,
    done: &[Operation],
    left: &[Operation],
) -> ResumeState {
    ResumeState {
        format: RESUME_FORMAT,
        plan_id: plan.id.clone(),
        stopped_at: jiff::Timestamp::now(),
        reason: ResumeReason::RestartStarted {
            app_id: restarted.app_id.clone(),
        },
        completed: ids_from(done),
        remaining: ids_from(left),
        // Derived from the plan so that it cannot disagree with it.
        kind: winforge_engine::plan_kind(plan).unwrap_or_default(),
    }
}

/// The engine's own warnings, which it words in English and reports as text.
fn engine_warnings(texts: Vec<String>) -> impl Iterator<Item = RunWarning> {
    texts
        .into_iter()
        .map(|detail| RunWarning::Engine { detail })
}

fn fetch_downloads(
    plan: &Plan,
    job: &RunJob,
    emit: &(dyn Fn(RunEvent) + Sync),
) -> winforge_engine::Result<DownloadSet> {
    if plan
        .operations
        .iter()
        .any(|operation| operation.source == winforge_core::source::SourceKind::Direct)
    {
        download_plan(plan, &job.catalog, &job.download, &|event| {
            emit(RunEvent::Download(event.clone()));
        })
    } else {
        Ok(DownloadSet::empty())
    }
}

fn ids_from(operations: &[Operation]) -> Vec<AppId> {
    operations
        .iter()
        .map(|operation| operation.app_id.clone())
        .collect()
}

fn single_operation_plan(plan: &Plan, operation: &Operation) -> Plan {
    Plan {
        id: plan.id.clone(),
        created_at: plan.created_at,
        environment: plan.environment,
        operations: vec![operation.clone()],
        skipped: Vec::new(),
    }
}

/// Passes an engine event on with the position it has in the whole plan. The start and the end
/// of a one-operation run are not the start and the end of the whole one, so they are dropped.
fn forward(event: &ProgressEvent, index: usize, total: usize, emit: &(dyn Fn(RunEvent) + Sync)) {
    let mapped = match event {
        ProgressEvent::RunStarted { .. }
        | ProgressEvent::Stopped { .. }
        | ProgressEvent::Finished { .. } => return,
        ProgressEvent::OperationStarted {
            app_id, app_name, ..
        } => ProgressEvent::OperationStarted {
            index,
            total,
            app_id: app_id.clone(),
            app_name: app_name.clone(),
        },
        ProgressEvent::OperationFinished {
            app_id, outcome, ..
        } => ProgressEvent::OperationFinished {
            index,
            total,
            app_id: app_id.clone(),
            outcome: outcome.clone(),
        },
        other => other.clone(),
    };
    emit(RunEvent::Install(mapped));
}

/// Writes the receipt and returns where it went, or `None` when it could not be written, so
/// that nothing downstream offers to open a file that does not exist.
fn save(
    directory: &std::path::Path,
    receipt: &Receipt,
    warnings: &mut Vec<RunWarning>,
) -> Option<PathBuf> {
    match write_receipt(directory, receipt) {
        Ok(path) => Some(path),
        Err(error) => {
            log::warn!("cannot write the receipt: {error}");
            let warning = RunWarning::ReceiptNotSaved {
                cause: error.cause(),
            };
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
            None
        }
    }
}

/// Starts a run on a thread of its own and returns the stream of what it reports.
///
/// The last item is always [`RunEvent::Ended`], unless the thread panicked, in which case the
/// stream simply ends and the window says the run stopped unexpectedly.
pub fn spawn_run(
    machine: std::sync::Arc<dyn Machine>,
    job: RunJob,
    cancel: std::sync::Arc<AtomicBool>,
) -> impl Stream<Item = RunEvent> + Send + 'static {
    spawn_run_saving(
        machine,
        job,
        cancel,
        std::sync::Arc::new(AtomicBool::new(false)),
    )
}

/// [`spawn_run`], with the flag that says a stop must also save what is left.
pub fn spawn_run_saving(
    machine: std::sync::Arc<dyn Machine>,
    job: RunJob,
    cancel: std::sync::Arc<AtomicBool>,
    save_remaining: std::sync::Arc<AtomicBool>,
) -> impl Stream<Item = RunEvent> + Send + 'static {
    let (sender, receiver) = mpsc::unbounded();
    let spawned = std::thread::Builder::new()
        .name("winforge-run".to_owned())
        .spawn(move || {
            let sender = Mutex::new(sender);
            let emit = |event: RunEvent| {
                if let Ok(guard) = sender.lock() {
                    // The window closing drops the receiver; the run goes on regardless, for
                    // an installer is never abandoned mid-write.
                    let _ = guard.unbounded_send(event);
                }
            };
            let end = machine.run_saving(&job, &cancel, &save_remaining, &emit);
            emit(RunEvent::Ended(Box::new(end)));
        });
    if let Err(error) = spawned {
        log::error!("the run thread could not be started: {error}");
    }
    receiver.boxed()
}

/// Runs `work` on a thread of its own and resolves to what it returned, or to `None` when the
/// thread died without returning.
pub fn spawn_blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl std::future::Future<Output = Option<T>> + Send + 'static {
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("winforge-work".to_owned())
        .spawn(move || {
            let _ = sender.send(work());
        });
    if let Err(error) = spawned {
        log::error!("a worker thread could not be started: {error}");
    }
    async move { receiver.await.ok() }
}
