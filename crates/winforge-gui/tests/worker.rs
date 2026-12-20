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

//! Running a plan on a worker thread: the cancel that waits for the installation in progress,
//! and the events that reach the window from another thread.

mod support;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::futures::StreamExt;
use tempfile::TempDir;
use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionOutcome, DetectionRule, InstalledPackage,
    Inventory,
};
use winforge_core::install::ExitClass;
use winforge_core::plan::{
    OperationKind, OperationOutcome, PlanId, RESUME_FORMAT, ResumeReason, ResumeState, WhatRan,
};
use winforge_engine::download::DownloadOptions;
use winforge_engine::drivers::{
    DriverReport, DriverSet, InstallDriver, InstallRequest, UninstallRequest,
};
use winforge_engine::error::Result as EngineResult;
use winforge_engine::executor::{ExecutorOptions, ProgressEvent};
use winforge_engine::planner::{PlanOptions, build_plan};
use winforge_gui::machine::{Machine, Presence, RunJob, detect_all};
use winforge_gui::worker::{EndKind, RunEvent, RunWarning, execute, spawn_blocking, spawn_run};

use support::{FakeMachine, app_id, application, catalog_of, key_of};

/// An inventory that says an application is there once its installer has run.
struct Ledger {
    done: Arc<Mutex<HashSet<String>>>,
}

impl Inventory for Ledger {
    type Error = std::io::Error;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
        // Test double only: a rule kind or a hive scope this double does not model, such as
        // `DetectionRule::Unknown`, is answered `Absent` here, while production refuses it. A
        // future test that gives an application such a rule would see the engine plan an install,
        // which is the exact failure the fallback exists to prevent.
        Ok(if self.done.lock().unwrap().contains(&key_of(rule)) {
            DetectionOutcome::Present { version: None }
        } else {
            DetectionOutcome::Absent
        })
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
        Ok(Vec::new())
    }
}

/// An installer that asks for cancellation while it installs one application, as a person
/// pressing the button would, and records what it was asked to install.
struct CancellingDriver {
    done: Arc<Mutex<HashSet<String>>>,
    cancel: Arc<AtomicBool>,
    cancel_during: &'static str,
    installed: Arc<Mutex<Vec<String>>>,
}

impl InstallDriver for CancellingDriver {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        let id = request.operation.app_id.to_string();
        if id == self.cancel_during {
            self.cancel.store(true, Ordering::SeqCst);
        }
        self.installed.lock().unwrap().push(id);
        self.done
            .lock()
            .unwrap()
            .insert(key_of(&request.application.detection));
        Ok(DriverReport {
            exit_code: 0,
            class: ExitClass::Reported,
            what_ran: WhatRan::DownloadedInstaller,
        })
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        Err(winforge_engine::EngineError::Inventory(
            "not used here".to_owned(),
        ))
    }
}

fn options() -> ExecutorOptions {
    ExecutorOptions {
        elevated: true,
        install_timeout: Duration::from_secs(1),
        detection_timeout: Duration::from_millis(20),
        detection_interval: Duration::from_millis(1),
        update_settle_timeout: Duration::from_millis(20),
        already_running_retries: 0,
        already_running_delay: Duration::ZERO,
    }
}

#[test]
fn cancel_stops_after_the_installation_in_progress_and_keeps_the_receipt_whole() {
    let catalog = Arc::new(catalog_of(vec![
        application("one", "One", "utility", 10),
        application("two", "Two", "utility", 20),
        application("three", "Three", "utility", 30),
    ]));
    let done = Arc::new(Mutex::new(HashSet::new()));
    let inventory = Ledger {
        done: Arc::clone(&done),
    };
    let selection = [app_id("one"), app_id("two"), app_id("three")];
    let plan = build_plan(
        &catalog,
        &selection,
        &inventory,
        winforge_core::app::Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    assert_eq!(plan.operations.len(), 3);

    let cancel = Arc::new(AtomicBool::new(false));
    let installed = Arc::new(Mutex::new(Vec::new()));
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(CancellingDriver {
        done: Arc::clone(&done),
        cancel: Arc::clone(&cancel),
        cancel_during: "two",
        installed: Arc::clone(&installed),
    }));
    let receipts = TempDir::new().unwrap();
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };
    let events = Mutex::new(Vec::new());
    let end = execute(&inventory, &drivers, &options(), &job, &cancel, &|event| {
        events.lock().unwrap().push(event);
    });

    assert_eq!(end.kind, EndKind::Cancelled);
    assert_eq!(
        *installed.lock().unwrap(),
        ["one", "two"],
        "the installation in progress finished, and the next never started"
    );
    assert_eq!(end.receipt.entries.len(), 2);
    assert!(
        end.receipt
            .entries
            .iter()
            .all(|entry| matches!(entry.outcome, OperationOutcome::Installed { .. }))
    );
    assert_eq!(end.remaining, vec![app_id("three")]);
    assert!(end.receipt.finished_at.is_none());

    let on_disk =
        winforge_engine::receipts::read_receipt(end.receipt_path.as_ref().unwrap()).unwrap();
    assert_eq!(
        on_disk, end.receipt,
        "the receipt on disk holds both, not the last one only"
    );

    // The events carry the position in the whole plan, not in the one-operation plan the
    // worker ran.
    let events = events.into_inner().unwrap();
    let started: Vec<(usize, usize)> = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Install(ProgressEvent::OperationStarted { index, total, .. }) => {
                Some((*index, *total))
            }
            _ => None,
        })
        .collect();
    assert_eq!(started, [(0, 3), (1, 3)]);
    assert!(
        !events.iter().any(|event| matches!(
            event,
            RunEvent::Install(
                ProgressEvent::RunStarted { .. }
                    | ProgressEvent::Finished { .. }
                    | ProgressEvent::Stopped { .. }
            )
        )),
        "the start and the end of a one-operation run are not the whole run's"
    );
    assert!(matches!(
        events.first(),
        Some(RunEvent::Started { total: 3 })
    ));
}

#[test]
fn a_cancel_asked_before_anything_installs_installs_nothing() {
    let machine = FakeMachine::new();
    let catalog = Arc::new(catalog_of(vec![application("one", "One", "utility", 10)]));
    let plan = machine.build_plan(&catalog, &[app_id("one")]).unwrap();
    let receipts = TempDir::new().unwrap();
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };
    let cancel = AtomicBool::new(true);
    let end = machine.run(&job, &cancel, &|_event| {});
    assert_eq!(end.kind, EndKind::Cancelled);
    assert!(end.receipt.entries.is_empty());
    assert_eq!(end.remaining, vec![app_id("one")]);
}

/// The receipt is the only thing the window offers to open afterwards. When it could not be
/// written, the run must say there is none, not name the folder it would have gone into.
#[test]
fn a_run_whose_receipt_could_not_be_written_names_no_receipt_file() {
    let machine = FakeMachine::new();
    let catalog = Arc::new(catalog_of(vec![application("one", "One", "utility", 10)]));
    let plan = machine.build_plan(&catalog, &[app_id("one")]).unwrap();
    let receipts = TempDir::new().unwrap();
    // A folder stands where the receipt file belongs, so the write cannot replace it.
    std::fs::create_dir_all(
        winforge_engine::receipts::receipt_path(receipts.path(), &plan.id).unwrap(),
    )
    .unwrap();
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };
    let end = machine.run(&job, &AtomicBool::new(true), &|_event| {});

    assert_eq!(end.kind, EndKind::Cancelled);
    assert_eq!(
        end.receipt_path, None,
        "no file was written, so none is named"
    );
    assert!(
        end.warnings
            .iter()
            .any(|warning| matches!(warning, RunWarning::ReceiptNotSaved { .. })),
        "the failure is still reported: {:?}",
        end.warnings
    );
}

#[test]
fn a_run_on_its_own_thread_reports_to_the_window_through_a_stream_and_ends_with_the_end() {
    let machine: Arc<dyn Machine> = Arc::new(FakeMachine::new());
    let catalog = Arc::new(catalog_of(vec![
        application("one", "One", "utility", 10),
        application("two", "Two", "utility", 20),
    ]));
    let plan = machine
        .build_plan(&catalog, &[app_id("one"), app_id("two")])
        .unwrap();
    let receipts = TempDir::new().unwrap();
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };
    let stream = spawn_run(machine, job, Arc::new(AtomicBool::new(false)));
    let events: Vec<RunEvent> = iced::futures::executor::block_on(stream.collect());

    assert!(matches!(
        events.first(),
        Some(RunEvent::Started { total: 2 })
    ));
    let Some(RunEvent::Ended(end)) = events.last() else {
        panic!("the last event is the end: {events:?}");
    };
    assert_eq!(end.kind, EndKind::Completed);
    assert_eq!(end.receipt.succeeded(), 2);
    let finished = events
        .iter()
        .filter(|event| {
            matches!(
                event,
                RunEvent::Install(ProgressEvent::OperationFinished { .. })
            )
        })
        .count();
    assert_eq!(finished, 2);
}

#[test]
fn blocking_work_comes_back_as_a_future_without_blocking_the_caller() {
    let value = iced::futures::executor::block_on(spawn_blocking(|| {
        std::thread::sleep(Duration::from_millis(5));
        41 + 1
    }));
    assert_eq!(value, Some(42));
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
fn a_failed_lookup_in_the_window_is_typed_by_the_inventory_that_reported_it() {
    let catalog = catalog_of(vec![application("firefox", "Firefox", "browsers", 50)]);

    let presences = detect_all(&catalog, &FailingInventory);

    assert_eq!(
        presences.get(&app_id("firefox")),
        Some(&Presence::Unknown(DetectionBlocker::Failed {
            failure: DetectionFailure::MissingEnvironment {
                variable: "ProgramData".to_owned()
            }
        }))
    );
}

/// An installer that, while it installs `watch`, reads the receipt file as it is on disk at
/// that moment and keeps the application identifiers it holds.
struct ReceiptReadingDriver {
    done: Arc<Mutex<HashSet<String>>>,
    watch: &'static str,
    receipt_file: std::path::PathBuf,
    seen: Arc<Mutex<Option<Vec<String>>>>,
}

impl InstallDriver for ReceiptReadingDriver {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        if request.operation.app_id.to_string() == self.watch {
            let on_disk = winforge_engine::receipts::read_receipt(&self.receipt_file).unwrap();
            let ids = on_disk
                .entries
                .iter()
                .map(|entry| entry.app_id.to_string())
                .collect();
            *self.seen.lock().unwrap() = Some(ids);
        }
        self.done
            .lock()
            .unwrap()
            .insert(key_of(&request.application.detection));
        Ok(DriverReport {
            exit_code: 0,
            class: ExitClass::Reported,
            what_ran: WhatRan::DownloadedInstaller,
        })
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        Err(winforge_engine::EngineError::Inventory(
            "not used here".to_owned(),
        ))
    }
}

/// Catches an entry counted twice in the merged receipt, and shows that the receipt on disk
/// holds the finished operation while the next one installs. The moment between the engine's
/// own two writes is covered by the engine test
/// `run_onto_keeps_the_entries_it_was_given_in_every_write`.
#[test]
fn the_window_receipt_holds_each_operation_once_and_is_on_disk_between_two() {
    let catalog = Arc::new(catalog_of(vec![
        application("one", "One", "utility", 10),
        application("two", "Two", "utility", 20),
    ]));
    let done = Arc::new(Mutex::new(HashSet::new()));
    let inventory = Ledger {
        done: Arc::clone(&done),
    };
    let plan = build_plan(
        &catalog,
        &[app_id("one"), app_id("two")],
        &inventory,
        winforge_core::app::Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let receipts = TempDir::new().unwrap();
    let receipt_file = winforge_engine::receipts::receipt_path(receipts.path(), &plan.id).unwrap();
    let seen = Arc::new(Mutex::new(None));
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(ReceiptReadingDriver {
        done,
        watch: "two",
        receipt_file,
        seen: Arc::clone(&seen),
    }));
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };

    let end = execute(
        &inventory,
        &drivers,
        &options(),
        &job,
        &AtomicBool::new(false),
        &|_event| {},
    );

    assert_eq!(end.kind, EndKind::Completed);
    assert_eq!(
        seen.lock().unwrap().as_deref(),
        Some(["one".to_owned()].as_slice()),
        "while the second installed, the first was already on disk"
    );
    assert_eq!(end.receipt.entries.len(), 2);
    assert!(end.receipt.finished_at.is_some());
}

/// An installer that answers per application: `failing` fails and leaves nothing behind,
/// `restarting` installs and starts a restart, any other installs normally.
struct ScriptedDriver {
    done: Arc<Mutex<HashSet<String>>>,
    failing: &'static str,
    restarting: &'static str,
}

impl InstallDriver for ScriptedDriver {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        let id = request.operation.app_id.to_string();
        let class = if id == self.failing {
            return Ok(DriverReport {
                exit_code: 1603,
                class: ExitClass::Failed,
                what_ran: WhatRan::DownloadedInstaller,
            });
        } else if id == self.restarting {
            ExitClass::RebootInitiated
        } else {
            ExitClass::Reported
        };
        self.done
            .lock()
            .unwrap()
            .insert(key_of(&request.application.detection));
        Ok(DriverReport {
            exit_code: if class == ExitClass::RebootInitiated {
                1641
            } else {
                0
            },
            class,
            what_ran: WhatRan::DownloadedInstaller,
        })
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        Err(winforge_engine::EngineError::Inventory(
            "not used here".to_owned(),
        ))
    }
}

#[test]
fn an_earlier_failure_does_not_make_a_restarted_installation_count_as_unfinished() {
    let catalog = Arc::new(catalog_of(vec![
        application("one", "One", "utility", 10),
        application("two", "Two", "utility", 20),
        application("three", "Three", "utility", 30),
    ]));
    let done = Arc::new(Mutex::new(HashSet::new()));
    let inventory = Ledger {
        done: Arc::clone(&done),
    };
    let plan = build_plan(
        &catalog,
        &[app_id("one"), app_id("two"), app_id("three")],
        &inventory,
        winforge_core::app::Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let receipts = TempDir::new().unwrap();
    let resume_file = winforge_engine::receipts::resume_path(receipts.path(), &plan.id).unwrap();
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(ScriptedDriver {
        done,
        failing: "one",
        restarting: "two",
    }));
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };

    let end = execute(
        &inventory,
        &drivers,
        &options(),
        &job,
        &AtomicBool::new(false),
        &|_event| {},
    );

    assert_eq!(
        end.kind,
        EndKind::RestartStarted {
            app_id: app_id("two")
        }
    );
    assert_eq!(end.remaining, vec![app_id("three")]);
    assert_eq!(end.receipt.entries.len(), 2);
    let state = winforge_engine::receipts::read_resume(&resume_file).unwrap();
    assert_eq!(state.completed, vec![app_id("one"), app_id("two")]);
}

/// An installer that exits 1641, the installer's own restart, and leaves nothing detectable
/// behind, as one whose restart was started before it finished does.
struct RestartingBeforeDetectedDriver;

impl InstallDriver for RestartingBeforeDetectedDriver {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, _request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        Ok(DriverReport {
            exit_code: 1641,
            class: ExitClass::RebootInitiated,
            what_ran: WhatRan::DownloadedInstaller,
        })
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        Err(winforge_engine::EngineError::Inventory(
            "not used here".to_owned(),
        ))
    }
}

/// Known limitation, pinned as it is today: the engine settles an exit 1641 with detection
/// still absent as "reported but not detected", the afterwards page groups that outcome with
/// the failures, and the run's restart branch leaves the application in what remains. So the
/// same entry is listed as failed and left for after the restart.
#[test]
fn a_1641_entry_not_yet_detected_is_listed_as_failed_and_left_for_after_the_restart() {
    let catalog = Arc::new(catalog_of(vec![application("one", "One", "utility", 10)]));
    let inventory = Ledger {
        done: Arc::new(Mutex::new(HashSet::new())),
    };
    let plan = build_plan(
        &catalog,
        &[app_id("one")],
        &inventory,
        winforge_core::app::Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(RestartingBeforeDetectedDriver));
    let receipts = TempDir::new().unwrap();
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions::default(),
        resumed: None,
    };

    let end = execute(
        &inventory,
        &drivers,
        &options(),
        &job,
        &AtomicBool::new(false),
        &|_event| {},
    );

    assert_eq!(
        end.kind,
        EndKind::RestartStarted {
            app_id: app_id("one")
        }
    );
    assert!(matches!(
        end.receipt.entries[0].outcome,
        OperationOutcome::ReportedButNotDetected { .. }
    ));
    assert_eq!(end.remaining, vec![app_id("one")]);
}

const STOPPED_RUN: &str = "20261203T100000Z";

/// One application to install through a plain driver, and a resume state saved by an earlier
/// run, which this run takes up.
struct Resumed {
    receipts: TempDir,
    job: RunJob,
    inventory: Ledger,
    drivers: DriverSet,
    resume_done: std::path::PathBuf,
}

fn resumed_run(failing: &'static str) -> Resumed {
    let catalog = Arc::new(catalog_of(vec![application("one", "One", "utility", 10)]));
    let done = Arc::new(Mutex::new(HashSet::new()));
    let inventory = Ledger {
        done: Arc::clone(&done),
    };
    let plan = build_plan(
        &catalog,
        &[app_id("one")],
        &inventory,
        winforge_core::app::Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(ScriptedDriver {
        done,
        failing,
        restarting: "",
    }));
    let receipts = TempDir::new().unwrap();
    let stopped = PlanId::from_text(STOPPED_RUN);
    winforge_engine::receipts::write_resume(
        receipts.path(),
        &ResumeState {
            format: RESUME_FORMAT,
            kind: OperationKind::Install,
            plan_id: stopped.clone(),
            stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
            reason: ResumeReason::Interrupted,
            completed: Vec::new(),
            remaining: vec![app_id("one")],
        },
    )
    .unwrap();
    let resume_done = receipts
        .path()
        .join(format!("{STOPPED_RUN}.resume.json.done"));
    let job = RunJob {
        catalog,
        plan: Arc::new(plan),
        receipts_dir: receipts.path().to_path_buf(),
        download: DownloadOptions {
            work_root: receipts.path().join("downloads"),
            ..DownloadOptions::default()
        },
        resumed: Some(stopped),
    };
    Resumed {
        receipts,
        job,
        inventory,
        drivers,
        resume_done,
    }
}

#[test]
fn a_taken_up_state_is_marked_before_the_run_lock_is_released() {
    let run = resumed_run("");
    let receipts = run.receipts.path().to_path_buf();
    let seen_when_free = Arc::new(Mutex::new(None));
    let watcher = Mutex::new(None);

    let end = execute(
        &run.inventory,
        &run.drivers,
        &options(),
        &run.job,
        &AtomicBool::new(false),
        &|event| {
            // The lock is held from here on: a second run that gets in is a command line
            // `resume`, and it must find the state already taken up.
            if matches!(event, RunEvent::Install(_)) {
                let mut slot = watcher.lock().unwrap();
                if slot.is_none() {
                    let receipts = receipts.clone();
                    let marked = run.resume_done.clone();
                    let seen = Arc::clone(&seen_when_free);
                    *slot = Some(std::thread::spawn(move || {
                        let _free = loop {
                            if let Ok(lock) = winforge_engine::acquire_run_lock(&receipts) {
                                break lock;
                            }
                            std::thread::yield_now();
                        };
                        *seen.lock().unwrap() = Some(marked.is_file());
                    }));
                }
            }
        },
    );

    assert_eq!(end.kind, EndKind::Completed);
    watcher
        .lock()
        .unwrap()
        .take()
        .expect("the run reported an installation")
        .join()
        .unwrap();
    assert_eq!(
        *seen_when_free.lock().unwrap(),
        Some(true),
        "the state was taken up when the lock became free"
    );
}

#[test]
fn a_clean_resumed_run_discards_the_downloads_of_the_run_it_took_up() {
    let run = resumed_run("");
    let stopped = run.receipts.path().join("downloads").join(STOPPED_RUN);
    std::fs::create_dir_all(&stopped).unwrap();
    std::fs::write(stopped.join("setup.exe"), b"x").unwrap();

    let end = execute(
        &run.inventory,
        &run.drivers,
        &options(),
        &run.job,
        &AtomicBool::new(false),
        &|_event| {},
    );

    assert_eq!(end.kind, EndKind::Completed);
    assert!(!stopped.exists(), "the stopped run's downloads are gone");
}

#[test]
fn a_resumed_run_with_a_failure_keeps_the_downloads_of_the_run_it_took_up() {
    let run = resumed_run("one");
    let stopped = run.receipts.path().join("downloads").join(STOPPED_RUN);
    std::fs::create_dir_all(&stopped).unwrap();
    std::fs::write(stopped.join("setup.exe"), b"x").unwrap();

    let end = execute(
        &run.inventory,
        &run.drivers,
        &options(),
        &run.job,
        &AtomicBool::new(false),
        &|_event| {},
    );

    assert!(end.receipt.entries.iter().any(|e| !e.outcome.is_success()));
    assert!(stopped.join("setup.exe").is_file());
}
