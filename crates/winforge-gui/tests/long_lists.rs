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

//! Long lists say where the person is in them, and screens that are dim say why.
//!
//! The run page follows what is happening, the plan names the group of what it leaves out, the
//! list of places says once why an entry is dim, and an application's description can be
//! translated by a locale that has one.
//!
//! The simulator cannot execute a widget operation, so what is pinned is the chain up to it:
//! the state change asks the toolkit for a scroll, by the name of the scrollable. What the
//! toolkit does with the name is the toolkit's.
//!
//! The language is process-wide and `App::update` resets it, so every test that draws says the
//! language it reads after its last message and before it draws.

mod support;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tempfile::TempDir;
use winforge_core::app::Application;
use winforge_core::catalog::Catalog;
use winforge_core::plan::{OperationKind, OperationOutcome};
use winforge_engine::executor::ProgressEvent;
use winforge_gui::app::{
    App, Message, PROGRESS_LOG, PROGRESS_ROWS, Place, PlanState, RowState, Work,
};
use winforge_gui::i18n::use_language;
use winforge_gui::scroll::{ScrollKey, Seen};
use winforge_gui::texts::application_about;
use winforge_gui::worker::RunEvent;

use support::{
    FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed, shows,
};

/// The language is process-wide state: tests that read or switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A catalog of `count` applications named `app000`, `app001`...
fn many(count: usize) -> Catalog {
    catalog_of(
        (0..count)
            .map(|index| {
                application(
                    &format!("app{index:03}"),
                    &format!("App {index:03}"),
                    "utility",
                    50,
                )
            })
            .collect(),
    )
}

fn find(catalog: &Catalog, id: &str) -> Application {
    catalog.application(&app_id(id)).unwrap().clone()
}

/// A window on a run of `count` applications that has started and not ended, whose events the
/// test feeds itself.
fn on_a_run_of(count: usize, dir: &TempDir) -> App {
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many(count),
        dir.path(),
        None,
        Work::Manual,
    ));
    let mut messages: Vec<Message> = (0..count)
        .map(|index| Message::Toggled(app_id(&format!("app{index:03}")), true))
        .collect();
    messages.extend([Message::ReviewPlan, Message::StartRun]);
    feed(&mut app, messages);
    assert_eq!(app.place(), Place::Progress);
    feed(&mut app, [Message::Run(RunEvent::Started { total: count })]);
    app
}

fn started(index: usize, total: usize) -> Message {
    Message::Run(RunEvent::Install(ProgressEvent::OperationStarted {
        index,
        total,
        app_id: app_id(&format!("app{index:03}")),
        app_name: format!("App {index:03}"),
    }))
}

fn finished(index: usize, total: usize) -> Message {
    Message::Run(RunEvent::Install(ProgressEvent::OperationFinished {
        index,
        total,
        app_id: app_id(&format!("app{index:03}")),
        outcome: OperationOutcome::Installed { version: None },
    }))
}

/// What the log pane reports when it shows the last of 2 000 pixels.
const LOG_AT_END: Seen = Seen {
    offset: 1_820.0,
    view: 180.0,
    content: 2_000.0,
};

/// What it reports when somebody has scrolled it back to the middle.
const LOG_AWAY: Seen = Seen {
    offset: 600.0,
    view: 180.0,
    content: 2_000.0,
};

// ---- The log follows its newest line --------------------------------------------------

#[test]
fn the_open_log_asks_to_be_scrolled_to_its_end_when_a_line_arrives() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(3, &dir);
    assert_eq!(
        app.last_scroll_request(),
        None,
        "a closed log asks for nothing"
    );

    feed(&mut app, [started(0, 3)]);
    assert_eq!(
        app.last_scroll_request(),
        None,
        "a line written into a log nobody opened moves nothing"
    );

    feed(&mut app, [Message::LogToggled]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::End)),
        "a log that was just opened shows what it said last"
    );

    // Mark the request, so that the next one can only come from the line that arrives.
    feed(&mut app, [Message::ScrollLog(ScrollKey::Start)]);
    feed(&mut app, [finished(0, 3)]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::End)),
        "the newest line is brought into view"
    );
    assert!(app.log_follows());
}

#[test]
fn a_log_that_was_scrolled_away_from_its_end_is_not_dragged_back_until_it_returns() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(3, &dir);
    feed(&mut app, [Message::LogToggled, LOG_AT_END_REPORT]);
    assert!(app.log_follows());

    // The person scrolls up to read an earlier line.
    feed(
        &mut app,
        [
            Message::LogScrolled(LOG_AWAY),
            Message::ScrollLog(ScrollKey::Start),
        ],
    );
    assert!(!app.log_follows());
    feed(&mut app, [started(0, 3)]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::Start)),
        "a line that arrives while somebody reads further up asks for nothing"
    );

    // Back at the end, by hand: the log follows again.
    feed(&mut app, [Message::LogScrolled(LOG_AT_END)]);
    assert!(app.log_follows());
    feed(&mut app, [finished(0, 3)]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::End))
    );
}

const LOG_AT_END_REPORT: Message = Message::LogScrolled(LOG_AT_END);

#[test]
fn a_log_that_grows_under_a_view_at_its_end_is_not_taken_for_a_person_leaving() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(3, &dir);
    feed(&mut app, [Message::LogToggled, LOG_AT_END_REPORT]);
    // One more line: the content is taller, the view has not moved yet.
    feed(
        &mut app,
        [Message::LogScrolled(Seen {
            content: LOG_AT_END.content + 20.0,
            ..LOG_AT_END
        })],
    );
    assert!(app.log_follows());
}

#[test]
fn reopening_the_run_page_follows_again_because_a_page_drawn_anew_starts_at_its_top() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(3, &dir);
    feed(
        &mut app,
        [
            Message::LogToggled,
            LOG_AT_END_REPORT,
            Message::LogScrolled(LOG_AWAY),
        ],
    );
    assert!(!app.log_follows());

    feed(&mut app, [Message::Navigate(Place::Applications)]);
    feed(&mut app, [Message::ScrollLog(ScrollKey::Start)]);
    feed(&mut app, [Message::Navigate(Place::Progress)]);
    assert!(app.log_follows());
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::End))
    );
}

#[test]
fn the_page_of_a_run_draws_the_scrollables_the_requests_are_made_to() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(3, &dir);
    feed(&mut app, [started(0, 3), Message::LogToggled]);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    for name in [PROGRESS_ROWS, PROGRESS_LOG] {
        assert!(
            matches!(
                ui.find(iced_test::selector::id(name)),
                Ok(iced_test::selector::Target::Scrollable { .. })
            ),
            "a scrollable called {name:?} is drawn"
        );
    }
}

// ---- The row being worked on is brought into view -----------------------------------

#[test]
fn the_row_being_installed_is_brought_into_view_when_it_changes() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run_of(4, &dir);
    assert_eq!(app.last_row_request(), None);

    feed(&mut app, [started(0, 4)]);
    assert_eq!(app.last_row_request(), Some(0));

    feed(&mut app, [finished(0, 4)]);
    assert_eq!(
        app.last_row_request(),
        Some(0),
        "a row that ended is not a row being worked on: nothing new is asked"
    );

    feed(&mut app, [started(2, 4)]);
    assert_eq!(app.last_row_request(), Some(2));
    let run = app.run().expect("the run is on screen");
    assert_eq!(run.working_row(), Some(2));
    assert_eq!(run.rows[2].state, RowState::Installing);

    feed(&mut app, [finished(2, 4), started(3, 4)]);
    assert_eq!(app.last_row_request(), Some(3));
}

// ---- The plan names what it leaves out -----------------------------------------------

/// Five applications of which two are already installed, and a window on the plan that ticks
/// them all.
fn plan_with_two_skipped(dir: &TempDir) -> App {
    let catalog = many(5);
    let machine = Arc::new(FakeMachine::new());
    machine.install(&find(&catalog, "app001"), "1.0");
    machine.install(&find(&catalog, "app003"), "1.0");
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Inline));
    let mut messages: Vec<Message> = (0..5)
        .map(|index| Message::Toggled(app_id(&format!("app{index:03}")), true))
        .collect();
    messages.push(Message::ReviewPlan);
    feed(&mut app, messages);
    app
}

#[test]
fn the_plan_heads_the_applications_it_skips_with_their_count_in_both_languages() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = plan_with_two_skipped(&dir);
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan is built: {:?}", app.plan());
    };
    assert_eq!((plan.operations.len(), plan.skipped.len()), (3, 2));
    for (language, heading, other) in [
        ("en", "Skipped (2)", "Left out (2)"),
        ("fr", "Ignorées (2)", "Laissées de côté (2)"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, heading), "{language}: {heading}");
        assert!(!shows(&mut ui, other), "{language}: an installation skips");
    }
    use_language("en");
}

#[test]
fn a_plan_that_skips_nothing_has_no_group_for_it() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many(2),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(
        &mut app,
        [
            Message::Toggled(app_id("app000"), true),
            Message::ReviewPlan,
        ],
    );
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(!shows(&mut ui, "Skipped (0)"));
}

#[test]
fn a_plan_of_updates_heads_what_it_leaves_out_in_the_words_of_an_update() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    // Winget lists Delta as installed with a newer version and detection does not find it, so
    // the update plan keeps a row for it; Alpha is not installed and folds into the count.
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("delta", "Delta", "utility", 40),
    ]);
    let machine = Arc::new(FakeMachine::new());
    machine.offer(&find(&catalog, "delta"), "1.0", "2.0");
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Inline));
    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert_eq!(app.shown_kind(), OperationKind::Update);
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan is built: {:?}", app.plan());
    };
    let skipped = plan.skipped.len();
    assert!(skipped >= 1, "something is left out");
    for (language, heading, other) in [
        (
            "en",
            format!("Left out ({skipped})"),
            format!("Skipped ({skipped})"),
        ),
        (
            "fr",
            format!("Laissées de côté ({skipped})"),
            format!("Ignorées ({skipped})"),
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, &heading), "{language}: {heading}");
        assert!(!shows(&mut ui, &other), "{language}: an update leaves out");
    }
    use_language("en");
}

// ---- A dim place says why, once -------------------------------------------------------

const DIM_NOTE_EN: &str =
    "A dimmed entry has nothing to show yet, or cannot be opened while a run is in progress.";
const DIM_NOTE_FR: &str =
    "Une entrée grisée n'a encore rien à montrer, ou ne peut pas s'ouvrir pendant une exécution.";

#[test]
fn the_list_of_places_says_once_why_an_entry_is_dim_and_only_while_one_is() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many(2),
        dir.path(),
        None,
        Work::Inline,
    ));
    assert!(!app.can_open(Place::Plan), "nothing is ticked yet");
    for (language, note) in [("en", DIM_NOTE_EN), ("fr", DIM_NOTE_FR)] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, note), "{language}: the note is shown");
    }

    // Tick one, plan it and run it: every place can be opened, and the note has no reason left.
    feed(
        &mut app,
        [
            Message::Toggled(app_id("app000"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    for place in [
        Place::Applications,
        Place::Updates,
        Place::Plan,
        Place::Progress,
        Place::Afterwards,
        Place::Preferences,
    ] {
        assert!(app.can_open(place), "{place:?} opens after a run");
    }
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(!shows(&mut ui, DIM_NOTE_EN));
}

// ---- A description can be translated by a locale that has one ------------------------

#[test]
fn an_application_description_is_the_catalog_text_when_no_locale_translates_it() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = app_with(config(
        Arc::new(FakeMachine::new()),
        many(2),
        dir.path(),
        None,
        Work::Inline,
    ));
    let description = "The App 000 application";
    for language in ["en", "fr"] {
        use_language(language);
        assert_eq!(
            application_about(&app_id("app000"), description),
            description,
            "{language}: no translation, so the catalog's own text"
        );
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, description), "{language}: the row shows it");
    }
    use_language("en");
}
