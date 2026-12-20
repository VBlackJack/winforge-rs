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

//! One run at a time, closing the window during a run, and the downloads of a clean run.
//!
//! The worker is driven directly with a fake inventory and a fake installer, and the window
//! with events fed by hand. The language is process-wide, so the tests that read texts take a
//! turn on a private mutex.

mod support;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::window;
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionOutcome, DetectionRule, InstalledPackage, Inventory};
use winforge_core::install::ExitClass;
use winforge_core::plan::{
    OperationOutcome, Plan, PlanId, RESUME_FORMAT, ResumeReason, ResumeState, WhatRan,
};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};
use winforge_engine::download::DownloadOptions;
use winforge_engine::drivers::{
    DriverReport, DriverSet, InstallDriver, InstallRequest, UninstallRequest,
};
use winforge_engine::error::Result as EngineResult;
use winforge_engine::executor::ExecutorOptions;
use winforge_engine::planner::{PlanOptions, build_plan};
use winforge_engine::receipts::{scan_resumes, write_resume};
use winforge_engine::{RUN_LOCK_FILE, acquire_run_lock};
use winforge_gui::app::{App, Message, Place, Work};
use winforge_gui::i18n::use_language;
use winforge_gui::machine::RunJob;
use winforge_gui::worker::{AbortCause, EndKind, Flags, RunEnd, RunEvent, execute, execute_saving};

use support::{
    FakeMachine, INSTALL_WORDS, INSTALL_WORDS_FR, UPDATE_PAGE_FORBIDDEN, WINDOW, app_id, app_with,
    application, catalog_of, config, draw, feed, key_of, shows, text_containing_any,
};

/// The language is process-wide state: tests that read texts take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Ledger {
    done: Arc<Mutex<HashSet<String>>>,
}

impl Inventory for Ledger {
    type Error = std::io::Error;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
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

/// An installer that asks for a stop while it installs one application, as a person pressing
/// the button or closing the window would.
struct Stopper {
    done: Arc<Mutex<HashSet<String>>>,
    cancel: Arc<AtomicBool>,
    stop_during: &'static str,
    /// One application whose installer ends with another class than a plain success.
    odd: Option<(&'static str, ExitClass)>,
    installed: Arc<Mutex<Vec<String>>>,
}

impl InstallDriver for Stopper {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        let id = request.operation.app_id.to_string();
        if id == self.stop_during {
            self.cancel.store(true, Ordering::SeqCst);
        }
        self.installed.lock().unwrap().push(id.clone());
        let class = match self.odd {
            Some((odd, class)) if odd == id => class,
            _ => ExitClass::Reported,
        };
        // A failed installer leaves nothing behind for detection to find.
        if class != ExitClass::Failed {
            self.done
                .lock()
                .unwrap()
                .insert(key_of(&request.application.detection));
        }
        Ok(DriverReport {
            exit_code: i32::from(class == ExitClass::Failed),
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

/// Everything a run of "one", "two" and "three" needs, with the folders under one temporary
/// folder.
struct Rig {
    dir: TempDir,
    catalog: Arc<Catalog>,
    plan: Plan,
    inventory: Ledger,
    drivers: DriverSet,
    cancel: Arc<AtomicBool>,
    installed: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    fn new(stop_during: &'static str) -> Self {
        Self::with_odd(stop_during, None)
    }

    fn with_odd(stop_during: &'static str, odd: Option<(&'static str, ExitClass)>) -> Self {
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
        let cancel = Arc::new(AtomicBool::new(false));
        let installed = Arc::new(Mutex::new(Vec::new()));
        let mut drivers = DriverSet::new();
        drivers.push(Box::new(Stopper {
            done,
            cancel: Arc::clone(&cancel),
            stop_during,
            odd,
            installed: Arc::clone(&installed),
        }));
        Self {
            dir: TempDir::new().unwrap(),
            catalog,
            plan,
            inventory,
            drivers,
            cancel,
            installed,
        }
    }

    fn job(&self) -> RunJob {
        RunJob {
            catalog: Arc::clone(&self.catalog),
            plan: Arc::new(self.plan.clone()),
            receipts_dir: self.dir.path().join("receipts"),
            download: DownloadOptions {
                work_root: self.dir.path().join("downloads"),
                ..DownloadOptions::default()
            },
            resumed: None,
        }
    }

    /// Puts a file where the downloads of this plan would be.
    fn leave_a_download(&self) -> std::path::PathBuf {
        let folder = self
            .dir
            .path()
            .join("downloads")
            .join(self.plan.id.as_str());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("one.exe"), b"MZ").unwrap();
        folder
    }
}

// ---- The run lock -----------------------------------------------------------------------

#[test]
fn a_run_while_another_holds_the_lock_downloads_and_runs_nothing() {
    let rig = Rig::new("none");
    let job = rig.job();
    let _held = acquire_run_lock(&job.receipts_dir).unwrap();
    let events = Mutex::new(Vec::new());
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &rig.cancel,
        &|event| events.lock().unwrap().push(event),
    );

    assert_eq!(end.kind, EndKind::Aborted(AbortCause::AnotherRun));
    assert_eq!(
        end.receipt_path, None,
        "no receipt was written, so no file is named"
    );
    assert_eq!(
        end.remaining,
        vec![app_id("one"), app_id("two"), app_id("three")]
    );
    assert!(end.receipt.entries.is_empty());
    assert!(rig.installed.lock().unwrap().is_empty());
    let written: Vec<_> = std::fs::read_dir(&job.receipts_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(
        written,
        [std::ffi::OsString::from(RUN_LOCK_FILE)],
        "nothing is written into a folder another run holds"
    );
    let events = events.into_inner().unwrap();
    assert!(
        events
            .iter()
            .all(|event| matches!(event, RunEvent::Started { .. })),
        "nothing was downloaded or run: {events:?}"
    );
}

#[test]
fn the_lock_is_given_back_when_the_run_ends() {
    let rig = Rig::new("none");
    let job = rig.job();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Completed);
    assert!(
        acquire_run_lock(&job.receipts_dir).is_ok(),
        "a new run can start"
    );
    assert!(job.receipts_dir.join(RUN_LOCK_FILE).is_file());
}

// ---- Closing the window during a run ----------------------------------------------------

#[test]
fn a_stop_for_closing_saves_what_is_left_as_an_interrupted_run() {
    let rig = Rig::new("two");
    let job = rig.job();
    let save = AtomicBool::new(true);
    let end = execute_saving(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &Flags {
            cancel: &rig.cancel,
            save_remaining: &save,
        },
        &|_| {},
    );

    assert_eq!(end.kind, EndKind::Cancelled);
    assert_eq!(*rig.installed.lock().unwrap(), ["one", "two"]);
    let scan = scan_resumes(&job.receipts_dir).unwrap();
    let state = scan.newest_pending().expect("a resume state was written");
    assert_eq!(state.reason, ResumeReason::Interrupted);
    assert_eq!(state.completed, vec![app_id("one"), app_id("two")]);
    assert_eq!(state.remaining, vec![app_id("three")]);
    assert_eq!(state.plan_id, rig.plan.id);
}

#[test]
fn a_plain_cancel_writes_no_resume_state() {
    let rig = Rig::new("two");
    let job = rig.job();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Cancelled);
    let scan = scan_resumes(&job.receipts_dir).unwrap();
    assert!(scan.newest_pending().is_none());
}

// ---- The downloads of a clean run -------------------------------------------------------

#[test]
fn a_clean_run_discards_its_downloads_and_nothing_else() {
    let rig = Rig::new("none");
    let folder = rig.leave_a_download();
    let other = rig.dir.path().join("downloads").join("20200101T000000000Z");
    std::fs::create_dir_all(&other).unwrap();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &rig.job(),
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Completed);
    assert!(!folder.exists(), "the plan's downloads are gone");
    assert!(other.is_dir(), "another plan's downloads stay");
}

#[test]
fn a_cancelled_run_keeps_its_downloads() {
    let rig = Rig::new("two");
    let folder = rig.leave_a_download();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &rig.job(),
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Cancelled);
    assert!(folder.is_dir());
}

#[test]
fn a_completed_run_with_a_failed_entry_keeps_its_downloads() {
    let rig = Rig::with_odd("none", Some(("two", ExitClass::Failed)));
    let folder = rig.leave_a_download();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &rig.job(),
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Completed);
    assert!(end.receipt.entries.iter().any(|e| !e.outcome.is_success()));
    assert!(folder.is_dir(), "a failure may be tried again from them");
}

#[test]
fn a_run_that_started_a_restart_keeps_its_downloads() {
    let rig = Rig::with_odd("none", Some(("two", ExitClass::RebootInitiated)));
    let folder = rig.leave_a_download();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &rig.job(),
        &rig.cancel,
        &|_| {},
    );
    assert!(
        matches!(end.kind, EndKind::RestartStarted { .. }),
        "{:?}",
        end.kind
    );
    assert!(folder.is_dir());
}

#[test]
fn a_run_with_a_restart_pending_keeps_its_downloads() {
    let rig = Rig::with_odd("none", Some(("two", ExitClass::RebootRequired)));
    let folder = rig.leave_a_download();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &rig.job(),
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Completed);
    assert!(
        end.receipt
            .entries
            .iter()
            .any(|e| matches!(e.outcome, OperationOutcome::InstalledPendingRestart { .. })),
        "{:?}",
        end.receipt.entries
    );
    assert!(folder.is_dir(), "the restart may need them again");
}

#[test]
fn a_refused_run_keeps_the_downloads_too() {
    let rig = Rig::new("none");
    let job = rig.job();
    let folder = rig.leave_a_download();
    let _held = acquire_run_lock(&job.receipts_dir).unwrap();
    let end = execute(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &rig.cancel,
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Aborted(AbortCause::AnotherRun));
    assert!(folder.is_dir());
}

// ---- The window -------------------------------------------------------------------------

fn running_app(dir: &TempDir) -> App {
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
    ]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Manual));
    feed(
        &mut app,
        [
            Message::Toggled(app_id("alpha"), true),
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    assert_eq!(app.place(), Place::Progress);
    app
}

fn ended(app: &App, kind: EndKind) -> Message {
    let run = app.run().unwrap();
    Message::Run(RunEvent::Ended(Box::new(RunEnd {
        kind,
        receipt: Receipt {
            format: RECEIPT_FORMAT,
            plan_id: run.plan.id.clone(),
            started_at: jiff::Timestamp::now(),
            finished_at: None,
            entries: Vec::new(),
        },
        receipt_path: Some("receipt.json".into()),
        remaining: vec![app_id("alpha"), app_id("beta")],
        warnings: Vec::new(),
    })))
}

#[test]
fn closing_during_a_run_acts_as_cancel_and_says_the_window_closes_by_itself() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = running_app(&dir);
    let _ = app.update(Message::CloseRequested(window::Id::unique()));
    let run = app.run().unwrap();
    assert!(run.cancel_requested);
    assert!(run.cancel.load(Ordering::SeqCst));
    assert!(app.is_closing());
    for (language, note) in [
        (
            "en",
            "WinForge closes once the step in progress ends (downloads or the current installation). Closing the window again quits at once, without recording what is left.",
        ),
        (
            "fr",
            "WinForge se fermera quand l'étape en cours sera terminée (téléchargements ou installation). Fermer de nouveau la fenêtre quitte tout de suite, sans noter ce qui reste.",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, note), "{language}: the note is shown");
    }
    use_language("en");
}

/// How many times a text that is exactly `label` is drawn in the window.
fn times_shown(ui: &mut support::Drawn<'_>, label: &str) -> usize {
    use iced_test::selector::Candidate;

    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    let wanted = label.to_owned();
    // The selector never matches: it only counts, and the search then finds nothing.
    let _ = ui.find(move |candidate: Candidate<'_>| -> Option<()> {
        if matches!(candidate, Candidate::Text { content, .. } if content == wanted) {
            seen.fetch_add(1, Ordering::SeqCst);
        }
        None
    });
    count.load(Ordering::SeqCst)
}

/// The first press of the window's X during a run shows nothing by itself, and the person may
/// be on any page: the sentence that explains it must be there wherever they are, and once.
#[test]
fn closing_during_a_run_says_the_window_closes_by_itself_on_every_page_and_only_once() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = running_app(&dir);
    feed(&mut app, [Message::Navigate(Place::Applications)]);
    let fresh = TempDir::new().unwrap();
    let mut asked = app_asked_to_close(&fresh);
    for (language, note) in [
        (
            "en",
            "WinForge closes once the step in progress ends (downloads or the current installation). Closing the window again quits at once, without recording what is left.",
        ),
        (
            "fr",
            "WinForge se fermera quand l'étape en cours sera terminée (téléchargements ou installation). Fermer de nouveau la fenêtre quitte tout de suite, sans noter ce qui reste.",
        ),
    ] {
        // The window applies its own language when it updates, so the language is chosen
        // after the last message and before the drawing.
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert_eq!(
            times_shown(&mut ui, note),
            0,
            "{language}: nothing is said before the window was asked to close"
        );
        drop(ui);
        for place in [Place::Applications, Place::Progress] {
            feed(&mut asked, [Message::Navigate(place)]);
            use_language(language);
            let mut ui = draw(&asked, WINDOW);
            assert_eq!(
                times_shown(&mut ui, note),
                1,
                "{language}: the note is shown once on {place:?}"
            );
        }
    }
    use_language("en");
}

/// A running window that was asked to close, and is looking at the applications page.
fn app_asked_to_close(dir: &TempDir) -> App {
    let mut app = running_app(dir);
    let _ = app.update(Message::CloseRequested(window::Id::unique()));
    feed(&mut app, [Message::Navigate(Place::Applications)]);
    app
}

#[test]
fn closing_an_idle_window_does_not_wait() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let catalog = catalog_of(vec![application("alpha", "Alpha", "utility", 10)]);
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Manual));
    let _ = app.update(Message::CloseRequested(window::Id::unique()));
    assert!(!app.is_closing());
}

#[test]
fn a_second_close_leaves_at_once_and_the_end_of_the_run_releases_the_window_only_once() {
    let dir = TempDir::new().unwrap();
    let mut app = running_app(&dir);
    let id = window::Id::unique();
    let _ = app.update(Message::CloseRequested(id));
    assert!(app.is_closing());
    // The second request does not wait: the window is still pending, as nothing changed, and
    // the run is not asked again (the flag is already up).
    let _ = app.update(Message::CloseRequested(id));
    assert!(
        app.run().unwrap().is_running(),
        "the run did not end by itself"
    );
    // The run ends: the window that waited is handed back, once.
    let end = ended(&app, EndKind::Cancelled);
    let _ = app.update(end);
    assert!(!app.is_closing());
}

const RESUMED: &str = "20261203T100000Z";

fn saved_resume(dir: &TempDir, plan_id: &PlanId, reason: ResumeReason) {
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: winforge_core::plan::OperationKind::Install,
        plan_id: plan_id.clone(),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason,
        completed: Vec::new(),
        remaining: vec![app_id("alpha"), app_id("beta")],
    };
    write_resume(&dir.path().join("receipts"), &state).unwrap();
}

/// A window running the plan of the resume state `X`, closed mid-run.
fn resumed_and_closed(dir: &TempDir) -> App {
    saved_resume(
        dir,
        &PlanId::from_text(RESUMED),
        ResumeReason::RestartStarted {
            app_id: app_id("alpha"),
        },
    );
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
    ]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Manual));
    feed(&mut app, [Message::OpenResume, Message::StartRun]);
    let _ = app.update(Message::CloseRequested(window::Id::unique()));
    app
}

/// The worker runs `rig`'s plan as the take-up of the resume state `RESUMED`, stopped during
/// "two", saving what is left when `save` is set.
fn resumed_run_stopped(rig: &Rig, save: bool) -> std::path::PathBuf {
    let mut job = rig.job();
    job.resumed = Some(PlanId::from_text(RESUMED));
    saved_resume(
        &rig.dir,
        &PlanId::from_text(RESUMED),
        ResumeReason::RestartStarted {
            app_id: app_id("one"),
        },
    );
    let save = AtomicBool::new(save);
    let end = execute_saving(
        &rig.inventory,
        &rig.drivers,
        &options(),
        &job,
        &Flags {
            cancel: &rig.cancel,
            save_remaining: &save,
        },
        &|_| {},
    );
    assert_eq!(end.kind, EndKind::Cancelled);
    job.receipts_dir.join(format!("{RESUMED}.resume.json"))
}

#[test]
fn a_resumed_run_closed_mid_way_replaces_the_old_list_by_its_own() {
    // The worker saves what was left, as it does when the window is closing, and marks the
    // old list as spent before it gives the run lock back.
    let rig = Rig::new("two");
    let old = resumed_run_stopped(&rig, true);
    assert!(!old.is_file(), "the old list is spent");
    assert!(old.with_extension("json.done").is_file());
}

#[test]
fn a_resumed_run_cancelled_without_saving_keeps_the_old_list() {
    let rig = Rig::new("two");
    let old = resumed_run_stopped(&rig, false);
    assert!(old.is_file(), "nothing replaced it, so it stays");
}

#[test]
fn a_resumed_run_closed_mid_way_keeps_the_old_list_when_the_new_one_was_not_saved() {
    let dir = TempDir::new().unwrap();
    let mut app = resumed_and_closed(&dir);
    let end = ended(&app, EndKind::Cancelled);
    feed(&mut app, [end]);
    let old = dir
        .path()
        .join("receipts")
        .join(format!("{RESUMED}.resume.json"));
    assert!(old.is_file(), "nothing replaced it, so it stays");
}

// ---- The words --------------------------------------------------------------------------

#[test]
fn another_run_is_said_in_both_languages_on_the_after_page() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = running_app(&dir);
    let end = ended(&app, EndKind::Aborted(AbortCause::AnotherRun));
    feed(&mut app, [end]);
    assert_eq!(app.place(), Place::Afterwards);
    for (language, sentence) in [
        (
            "en",
            "Another WinForge run is in progress for this account. Wait for it to end, then start again.",
        ),
        (
            "fr",
            "Une autre exécution de WinForge est en cours pour ce compte. Attendez qu'elle se termine, puis recommencez.",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        let wanted = text_containing_any(&mut ui, &[sentence]);
        assert!(wanted.is_some(), "{language}: the after page says it");
    }
    use_language("en");
}

/// The plan page says, before the button is pressed, that the window closes and reopens as
/// administrator: the code exits as soon as the prompt is answered, and a first-time person
/// would otherwise watch the application vanish.
#[test]
fn the_plan_says_the_window_will_close_and_reopen_before_the_button_is_pressed() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let catalog = catalog_of(vec![application("alpha", "Alpha", "utility", 10)]);
    let mut app = app_with(config(
        Arc::new(machine),
        catalog,
        dir.path(),
        None,
        Work::Manual,
    ));
    feed(
        &mut app,
        [Message::Toggled(app_id("alpha"), true), Message::ReviewPlan],
    );
    assert_eq!(app.place(), Place::Plan);
    for (language, sentence) in [
        (
            "en",
            "This run will ask for administrator permission once, before it starts. If this account is not an administrator, Windows asks for the password of an administrator account. When you press the button, WinForge closes and reopens as administrator, so this window disappears for a moment. The plan is rebuilt in the new window, and the run starts on its own if nothing has changed.",
        ),
        (
            "fr",
            "Cette exécution demandera une fois l'autorisation administrateur, avant de commencer. Si ce compte n'est pas administrateur, Windows demandera le mot de passe d'un compte administrateur. Dès que vous appuyez sur le bouton, WinForge se ferme puis se rouvre en administrateur : cette fenêtre disparaît un instant. Le plan est reconstruit dans la nouvelle fenêtre, et l'exécution démarre toute seule si rien n'a changé.",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(
            shows(&mut ui, sentence),
            "{language}: the plan says the window closes, reopens, rebuilds and starts"
        );
    }
    use_language("en");
}

/// The value of `key` in the window's Fluent file of `language`.
fn ftl_value(language: &str, key: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join(language)
        .join("winforge-gui.ftl");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .find_map(|line| line.strip_prefix(&format!("{key} = ")))
        .unwrap_or_else(|| panic!("{language}: no key {key}"))
        .to_owned()
}

#[test]
fn the_words_of_the_run_lock_and_of_closing_hold_no_installation_word_for_an_update() {
    for (language, words) in [("en", &INSTALL_WORDS[..]), ("fr", &INSTALL_WORDS_FR[..])] {
        for key in ["cause-another-run", "state-closing-note-update"] {
            let text = ftl_value(language, key);
            for word in words.iter().chain(UPDATE_PAGE_FORBIDDEN.iter()) {
                assert!(
                    !text.contains(word),
                    "{language}: {key} must not say {word:?}"
                );
            }
        }
    }
}

#[test]
fn the_french_files_of_both_crates_say_winforge_and_installeur() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for (krate, file) in [
        ("winforge-gui", "winforge-gui.ftl"),
        ("winforge-cli", "winforge-cli.ftl"),
    ] {
        let path = crates.join(krate).join("i18n").join("fr").join(file);
        let text = std::fs::read_to_string(path).unwrap().to_lowercase();
        assert!(!text.contains("installateur"), "{krate}: installeur");
    }
    let window = std::fs::read_to_string(
        crates
            .join("winforge-gui")
            .join("i18n")
            .join("fr")
            .join("winforge-gui.ftl"),
    )
    .unwrap()
    .to_lowercase();
    assert!(!window.contains("ce programme"), "the window says WinForge");
}

/// The lock belongs to the process that executes: the window holds none while it prepares a
/// run, so the elevated copy it may relaunch, running as the same account, is never Busy.
#[test]
fn the_window_holds_no_lock_before_the_worker_runs() {
    let dir = TempDir::new().unwrap();
    let app = running_app(&dir);
    assert_eq!(app.place(), Place::Progress);
    let receipts = winforge_gui::app::Paths::under(dir.path()).receipts;
    assert!(
        acquire_run_lock(&receipts).is_ok(),
        "starting a run in the window takes no lock: only the worker does"
    );
}
