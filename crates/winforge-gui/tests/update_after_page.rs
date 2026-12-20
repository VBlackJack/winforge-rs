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

//! The pages the window shows for an update run, in both languages: the plan, the progress and
//! what it left afterwards.
//!
//! The run is fed to the window by hand: a plan of updates, the events of a run half way, then
//! the end of a run that holds every kind of update outcome. The language is process-wide, so
//! each test here takes a turn on a private mutex, and a test added here that switches the
//! language or expects English must take the same turn.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use jiff::Timestamp;
use tempfile::TempDir;
use winforge_core::ids::Priority;
use winforge_core::plan::{
    OfferedUpdate, Operation, OperationKind, OperationOutcome, OperationReason, Plan, PlanId,
    SkipReason, SkippedOperation,
};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt, ReceiptEntry};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;
use winforge_engine::executor::ProgressEvent;
use winforge_gui::app::{App, Message, Place, PlanState, Work};
use winforge_gui::i18n::use_language;
use winforge_gui::worker::{AbortCause, EndKind, RunEnd, RunEvent};

use support::{
    FakeMachine, INSTALL_WORDS, INSTALL_WORDS_FR, UPDATE_PAGE_FORBIDDEN, WINDOW, app_id, app_with,
    application, catalog_of, config, draw, feed, shows, text_containing_any,
    text_containing_any_except,
};

/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const NAMES: [(&str, &str); 6] = [
    ("alpha", "Alpha"),
    ("beta", "Beta"),
    ("gamma", "Gamma"),
    ("delta", "Delta"),
    ("epsilon", "Epsilon"),
    ("zeta", "Zeta"),
];

fn v(text: &str) -> Version {
    Version::parse(text)
}

fn update_plan(moment: Timestamp) -> Plan {
    Plan {
        id: PlanId::from_time(moment),
        created_at: moment,
        environment: winforge_core::app::Environment::PhysicalMachine,
        operations: NAMES
            .iter()
            .map(|(id, name)| Operation {
                app_id: app_id(id),
                app_name: (*name).to_owned(),
                kind: OperationKind::Update,
                offered: Some(OfferedUpdate {
                    installed: v("1.0"),
                    available: v("2.0"),
                }),
                source: SourceKind::Winget,
                source_identifier: format!("Example.{id}"),
                priority: Priority::new(50).unwrap(),
                requires_elevation: false,
                per_user: false,
                reason: OperationReason::Requested,
            })
            .collect(),
        skipped: vec![SkippedOperation {
            app_id: app_id("eta"),
            reason: SkipReason::NotInstalled,
        }],
    }
}

fn entry(id: &str, name: &str, outcome: OperationOutcome, moment: Timestamp) -> ReceiptEntry {
    ReceiptEntry {
        kind: OperationKind::Update,
        app_id: app_id(id),
        app_name: name.to_owned(),
        source: SourceKind::Winget,
        source_identifier: format!("Example.{id}"),
        started_at: moment,
        duration_ms: 1000,
        version_before: None,
        version_after: None,
        exit_code: Some(0),
        outcome,
        uninstall: None,
        log: None,
        artifact_sha256: None,
        digest_verified: false,
        removed_at: None,
    }
}

/// A window holding a plan of updates, not started: the plan page reads it.
fn app_on_an_update_plan(dir: &TempDir, moment: Timestamp) -> App {
    let catalog = catalog_of(
        NAMES
            .iter()
            .map(|(id, name)| application(id, name, "utility", 50))
            .collect(),
    );
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Manual));
    feed(
        &mut app,
        [Message::Toggled(app_id("alpha"), true), Message::ReviewPlan],
    );
    // The first plan the window asks for is generation 1: replace what the install planner
    // built with a plan of updates.
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Ok(update_plan(moment)),
        }],
    );
    assert!(
        matches!(app.plan(), PlanState::Ready(plan) if plan.operations[0].kind == OperationKind::Update),
        "the window holds a plan of updates"
    );
    app
}

/// An app whose run, a run of updates, has ended with one application of every outcome and one
/// application not attempted.
fn app_after_an_update_run(dir: &TempDir) -> App {
    let moment: Timestamp = "2026-12-04T10:00:00Z".parse().unwrap();
    let mut app = app_on_an_update_plan(dir, moment);
    feed(&mut app, [Message::StartRun]);

    let outcomes = [
        OperationOutcome::Updated {
            from: v("1.0"),
            to: v("2.0"),
        },
        OperationOutcome::UpdatedPendingRestart {
            before: Some(v("1.0")),
            after: Some(v("2.0")),
        },
        OperationOutcome::UpdateDidNotMove {
            before: v("1.0"),
            after: v("1.0"),
        },
        OperationOutcome::UpdatedButNotDetected {
            before: Some(v("1.0")),
        },
        OperationOutcome::UpdateUnverified {
            before: Some(v("1.0")),
            after: None,
            blocker: Some(winforge_core::detection::DetectionBlocker::Failed {
                failure: winforge_core::detection::DetectionFailure::Other {
                    detail: "the registry could not be read".to_owned(),
                },
            }),
        },
    ];
    let receipt = Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_time(moment),
        started_at: moment,
        finished_at: Some(moment),
        entries: NAMES
            .iter()
            .zip(outcomes)
            .map(|((id, name), outcome)| entry(id, name, outcome, moment))
            .collect(),
    };
    let end = RunEnd {
        kind: EndKind::Completed,
        receipt,
        receipt_path: Some(PathBuf::from("receipt.json")),
        remaining: vec![app_id("zeta")],
        warnings: Vec::new(),
    };
    feed(&mut app, [Message::Run(RunEvent::Ended(Box::new(end)))]);
    assert_eq!(app.place(), Place::Afterwards);
    app
}

/// What the pages of an update must never say, in a language: the installation vocabulary of
/// the afterwards page and the stem every installation word starts with.
fn forbidden(words: &[&'static str]) -> Vec<&'static str> {
    words.iter().copied().chain(UPDATE_PAGE_FORBIDDEN).collect()
}

/// The one sentence an update page may show that holds the stem: it says an application is
/// absent, which is a state and not an installation, in each language.
const ABSENT_SENTENCES: [&str; 2] = [
    "It is not installed, so there is nothing to update.",
    "Elle n'est pas installée, il n'y a donc rien à mettre à jour.",
];

/// The text a page of `app` shows that holds one of `words`, if there is one.
fn says_any(app: &App, words: &[&str]) -> Option<String> {
    let mut ui = draw(app, WINDOW);
    text_containing_any_except(&mut ui, words, &ABSENT_SENTENCES)
}

/// Feeds a run half way and reads the progress page, running and then stopping, in both
/// languages.
fn check_progress_pages(app: &mut App) {
    // Half way through the run: one is running, one waits to be tried again, one is being read
    // again, and the log is open so that its lines are drawn too.
    use_language("en");
    feed(app, [Message::StartRun]);
    assert_eq!(app.place(), Place::Progress);
    let started = |id: &str, name: &str| ProgressEvent::OperationStarted {
        index: 0,
        total: 6,
        app_id: app_id(id),
        app_name: name.to_owned(),
    };
    feed(
        app,
        [
            Message::Run(RunEvent::Started { total: 6 }),
            Message::Run(RunEvent::Install(started("alpha", "Alpha"))),
            Message::Run(RunEvent::Install(ProgressEvent::Retrying {
                app_id: app_id("beta"),
                attempt: 1,
                of: 3,
            })),
            Message::Run(RunEvent::Install(ProgressEvent::WaitingForDetection {
                app_id: app_id("gamma"),
                attempt: 2,
            })),
            Message::LogToggled,
        ],
    );
    for stage in ["running", "stopping"] {
        if stage == "stopping" {
            feed(app, [Message::Cancel]);
        }
        for (language, words, expected) in [
            (
                "en",
                &INSTALL_WORDS[..],
                &[
                    "Updating",
                    "winget is running the update. It gives no progress, so there is no bar.",
                    "Waiting to retry (1 of 3)",
                    "Windows was busy, so this update is tried again.",
                    "Reading the new version",
                    "Reading the version again, check 2.",
                    "Alpha: updating.",
                    "Gamma: reading its version again, check 2.",
                ][..],
            ),
            (
                "fr",
                &INSTALL_WORDS_FR[..],
                &[
                    "Mise à jour",
                    "winget exécute la mise à jour. Il n'indique aucune progression, il n'y a donc pas de barre.",
                    "Nouvel essai à venir (1 sur 3)",
                    "Windows était occupé : la mise à jour sera tentée de nouveau.",
                    "Lecture de la nouvelle version",
                    "Nouvelle lecture de la version, vérification 2.",
                    "Alpha : mise à jour en cours.",
                    "Gamma : nouvelle lecture de sa version, vérification 2.",
                ][..],
            ),
        ] {
            use_language(language);
            if let Some(text) = says_any(app, &forbidden(words)) {
                panic!("the {language} progress page of an update ({stage}) said {text:?}");
            }
            let mut ui = draw(app, WINDOW);
            for sentence in expected {
                assert!(
                    text_containing_any(&mut ui, &[sentence]).is_some(),
                    "{language} ({stage}): the progress page says {sentence:?}"
                );
            }
        }
    }
    use_language("en");
}

#[test]
fn the_plan_and_progress_pages_of_an_update_never_say_installation_in_either_language() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let moment: Timestamp = "2026-12-04T10:00:00Z".parse().unwrap();
    let mut app = app_on_an_update_plan(&dir, moment);

    let planned = [
        (
            "en",
            "Update 6 applications",
            "6 to update, 1 left out",
            "Back to updates",
        ),
        (
            "fr",
            "Mettre à jour 6 applications",
            "6 à mettre à jour, 1 laissée de côté",
            "Retour aux mises à jour",
        ),
    ];
    for (language, button, summary, back) in planned {
        use_language(language);
        let words = if language == "en" {
            &INSTALL_WORDS[..]
        } else {
            &INSTALL_WORDS_FR[..]
        };
        if let Some(text) = says_any(&app, &forbidden(words)) {
            panic!("the {language} plan page of an update said {text:?}");
        }
        let mut ui = draw(&app, WINDOW);
        for expected in [button, summary, back] {
            assert!(
                shows(&mut ui, expected),
                "{language}: the plan page shows {expected:?}"
            );
        }
    }

    check_progress_pages(&mut app);
    use_language("en");
}

#[test]
fn the_after_page_of_an_update_that_did_not_get_through_never_says_installation() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let moment: Timestamp = "2026-12-04T10:00:00Z".parse().unwrap();
    for kind in [
        EndKind::Cancelled,
        EndKind::RestartStarted {
            app_id: app_id("alpha"),
        },
        EndKind::Aborted(AbortCause::EndedWithoutReport),
        EndKind::Aborted(AbortCause::AnotherRun),
    ] {
        let mut app = app_on_an_update_plan(&dir, moment);
        feed(&mut app, [Message::StartRun]);
        let end = RunEnd {
            kind: kind.clone(),
            receipt: Receipt {
                format: RECEIPT_FORMAT,
                plan_id: PlanId::from_time(moment),
                started_at: moment,
                finished_at: None,
                entries: Vec::new(),
            },
            receipt_path: Some(PathBuf::from("receipt.json")),
            remaining: vec![app_id("alpha"), app_id("beta")],
            warnings: Vec::new(),
        };
        feed(&mut app, [Message::Run(RunEvent::Ended(Box::new(end)))]);
        assert_eq!(app.place(), Place::Afterwards);
        for (language, words) in [("en", &INSTALL_WORDS[..]), ("fr", &INSTALL_WORDS_FR[..])] {
            use_language(language);
            if let Some(text) = says_any(&app, &forbidden(words)) {
                panic!("the {language} after page of an update that ended {kind:?} said {text:?}");
            }
        }
    }
    use_language("en");
}

#[test]
fn the_after_page_of_an_update_run_never_says_installation_in_either_language() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = app_after_an_update_run(&dir);
    // The kind is the plan's: the counts here are 2 updated, 1 not verified, 2 failed.

    for (language, words, summary, left_out, restart) in [
        (
            "en",
            &INSTALL_WORDS[..],
            "2 updated, 1 not verified, 2 failed",
            "Left out of the run (2)",
            "some updates need it",
        ),
        (
            "fr",
            &INSTALL_WORDS_FR[..],
            "2 mises à jour, 1 non vérifiée, 2 en échec",
            "Laissées de côté par l'exécution (2)",
            "certaines mises à jour l'exigent",
        ),
    ] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        let mut ui = draw(&app, WINDOW);
        if let Some(text) = text_containing_any(&mut ui, words) {
            panic!("the {language} after page of an update run said {text:?}");
        }
        assert!(
            shows(&mut ui, summary),
            "{language}: the summary counts updates"
        );
        assert!(
            shows(&mut ui, left_out),
            "{language}: the group says what it means for an update"
        );
        assert!(
            text_containing_any(&mut ui, &[restart]).is_some(),
            "{language}: the restart banner speaks of updates"
        );
    }
    use_language("en");
}
