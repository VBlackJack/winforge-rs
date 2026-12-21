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

//! What the plan page and the check for updates say about which work they are showing: the
//! plan page serves an installation and a run of updates alike, and the check asks winget
//! about the whole catalog, which takes a while.
//!
//! The language is process-wide, so every test takes a turn on a private mutex. Building the
//! window and feeding it messages sets the language again, so each test chooses the language
//! it reads after its last message and before it draws.

mod support;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tempfile::TempDir;
use winforge_core::app::Application;
use winforge_core::catalog::Catalog;
use winforge_core::plan::OperationKind;
use winforge_gui::app::{App, Message, Place, PlanState, Work};
use winforge_gui::i18n::use_language;
use winforge_gui::worker::RunEvent;

use support::{
    FakeMachine, UPDATE_PAGE_FORBIDDEN, WINDOW, app_id, app_with, application, catalog_of, config,
    draw, feed, shows, shows_on_the_page, text_containing_any,
};

/// The language is process-wide state: tests that read or switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn catalog() -> Catalog {
    catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
        application("gamma", "Gamma", "utility", 30),
    ])
}

fn find(catalog: &Catalog, id: &str) -> Application {
    catalog.application(&app_id(id)).unwrap().clone()
}

/// A computer where Alpha is installed at 1.0 with 2.0 on offer, Beta is installed with nothing
/// on offer, and Gamma is not installed.
fn computer() -> Arc<FakeMachine> {
    let catalog = catalog();
    let machine = Arc::new(FakeMachine::new());
    machine.install(&find(&catalog, "alpha"), "1.0");
    machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
    machine.install(&find(&catalog, "beta"), "3.0");
    machine
}

fn window(machine: &Arc<FakeMachine>, dir: &TempDir, work: Work) -> App {
    app_with(config(
        Arc::clone(machine),
        catalog(),
        dir.path(),
        None,
        work,
    ))
}

/// Waits, for a bounded time, until winget has been asked `times` times: with the work on
/// threads of their own, the question starts when the button is pressed and not before the
/// thread is scheduled.
fn wait_for_asks(machine: &FakeMachine, times: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while *machine.update_asks.lock().unwrap() < times && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        *machine.update_asks.lock().unwrap() >= times,
        "winget was asked {times} time(s)"
    );
}

#[test]
fn the_plan_page_heading_names_the_kind_of_plan_it_shows_in_both_languages() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);

    feed(
        &mut app,
        [Message::Toggled(app_id("gamma"), true), Message::ReviewPlan],
    );
    assert_eq!(app.shown_kind(), OperationKind::Install);
    for (language, shown, other) in [
        ("en", "Plan", "Update plan"),
        ("fr", "Plan", "Plan de mise à jour"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        // The list of places also says "Plan": only the page tells which plan it shows.
        assert!(
            shows_on_the_page(&mut ui, shown),
            "{language}: an installation plan"
        );
        assert!(
            !shows_on_the_page(&mut ui, other),
            "{language}: and not the other"
        );
    }

    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert_eq!(app.shown_kind(), OperationKind::Update);
    for (language, shown, other) in [
        ("en", "Update plan", "Plan"),
        ("fr", "Plan de mise à jour", "Plan"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(
            shows_on_the_page(&mut ui, shown),
            "{language}: a plan of updates"
        );
        assert!(
            !shows_on_the_page(&mut ui, other),
            "{language}: and not the other"
        );
    }
    use_language("en");
}

#[test]
fn a_plan_of_updates_that_is_still_being_asked_for_says_what_it_is_and_that_it_can_take_long() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Background);

    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert!(matches!(app.plan(), PlanState::Building));
    for (language, heading, building, wait) in [
        (
            "en",
            "Update plan",
            "Asking winget what has a newer version and building the plan...",
            "This can take a minute or more",
        ),
        (
            "fr",
            "Plan de mise à jour",
            "Demande à winget ce qui a une version plus récente et construction du plan...",
            "Cela peut durer une minute ou plus",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, heading), "{language}: the heading");
        assert!(shows(&mut ui, building), "{language}: the sentence");
        assert!(
            text_containing_any(&mut ui, &[wait]).is_some(),
            "{language}: the wait is said to be able to last"
        );
        assert_eq!(
            text_containing_any(&mut ui, &UPDATE_PAGE_FORBIDDEN),
            None,
            "{language}: no installation word on a page of updates"
        );
    }
    use_language("en");
}

#[test]
fn the_installation_plan_being_built_keeps_its_own_words_and_says_nothing_of_a_long_wait() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Background);
    feed(
        &mut app,
        [Message::Toggled(app_id("gamma"), true), Message::ReviewPlan],
    );
    assert!(matches!(app.plan(), PlanState::Building));
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(shows_on_the_page(&mut ui, "Plan"));
    assert!(!shows(&mut ui, "Update plan"));
    assert!(text_containing_any(&mut ui, &["a minute or more"]).is_none());
}

#[test]
fn the_check_button_refuses_a_second_press_while_a_check_is_in_flight() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Background);

    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert!(app.is_checking_for_updates());
    assert!(!app.can_check_for_updates());
    wait_for_asks(&machine, 1);

    // Back on the updates page, the answer has not been delivered: the button is drawn, inert,
    // and the page says that work is going on.
    feed(&mut app, [Message::Navigate(Place::Updates)]);
    assert_eq!(app.place(), Place::Updates);
    for (language, button, going_on) in [
        (
            "en",
            "Check for updates",
            "A check for updates is already running.",
        ),
        (
            "fr",
            "Chercher les mises à jour",
            "Une recherche de mises à jour est déjà en cours.",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(
            text_containing_any(&mut ui, &[going_on]).is_some(),
            "{language}: the page says a check is running"
        );
        ui.click(button).expect("the button is still drawn");
        assert!(
            !ui.into_messages()
                .iter()
                .any(|message| matches!(message, Message::CheckForUpdates)),
            "{language}: pressing it asks for nothing"
        );
    }

    // The message itself is refused too: nothing moved, and winget was asked once.
    feed(&mut app, [Message::CheckForUpdates]);
    assert_eq!(
        app.place(),
        Place::Updates,
        "the second press changed nothing"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        *machine.update_asks.lock().unwrap(),
        1,
        "winget was asked once"
    );
    use_language("en");
}

#[test]
fn a_check_whose_plan_was_replaced_still_blocks_the_button_until_it_is_answered() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Background);

    feed(
        &mut app,
        [
            Message::Navigate(Place::Updates),
            Message::CheckForUpdates,
            Message::Navigate(Place::Applications),
            Message::Toggled(app_id("gamma"), true),
            Message::ReviewPlan,
            Message::Navigate(Place::Updates),
        ],
    );
    assert_eq!(
        app.plan_kind(),
        OperationKind::Install,
        "the plan was replaced"
    );
    assert!(
        app.is_checking_for_updates(),
        "but winget is still being asked"
    );
    feed(&mut app, [Message::CheckForUpdates]);
    assert_eq!(app.place(), Place::Updates);
    wait_for_asks(&machine, 1);
}

#[test]
fn the_check_button_works_again_once_the_check_is_answered() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);

    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert!(!app.is_checking_for_updates(), "the answer came");
    assert!(app.can_check_for_updates());
    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(*machine.update_asks.lock().unwrap(), 2);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(text_containing_any(&mut ui, &["a minute or more"]).is_none());
}

#[test]
fn a_kept_update_plan_says_that_what_is_ticked_is_not_in_it() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["ticked on the applications page"]).is_none(),
        "nothing is ticked, so there is nothing to say"
    );
    drop(ui);

    feed(
        &mut app,
        [
            Message::Navigate(Place::Applications),
            Message::Toggled(app_id("gamma"), true),
            Message::Navigate(Place::Plan),
        ],
    );
    assert_eq!(app.shown_kind(), OperationKind::Update, "the plan is kept");
    for (language, heading, note) in [
        (
            "en",
            "Update plan",
            "the applications ticked on the applications page are not part of it",
        ),
        (
            "fr",
            "Plan de mise à jour",
            "les applications cochées dans la page des applications n'en font pas partie",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, heading), "{language}: the heading");
        assert!(
            text_containing_any(&mut ui, &[note]).is_some(),
            "{language}: the plan says it is not the plan of the ticks"
        );
    }
    use_language("en");
}

#[test]
fn the_install_button_of_a_plan_with_nothing_to_run_has_a_zero_case_in_both_languages() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);
    // Beta is installed: its plan holds nothing to run.
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    assert_eq!(app.runnable_operations(), 0);
    for (language, label) in [
        ("en", "Install 0 applications"),
        ("fr", "Installer 0 application"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, label), "{language}: the disabled button");
        ui.click(label).expect("the button is drawn, disabled");
        assert!(
            !ui.into_messages()
                .iter()
                .any(|message| matches!(message, Message::StartRun)),
            "{language}: it starts nothing"
        );
    }
    use_language("en");
}

#[test]
fn the_word_beside_an_application_left_out_follows_the_kind_of_plan() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    // Winget says Delta is installed with a newer version, and detection does not find it: the
    // update plan keeps a row for it, and so does the installation plan of Beta, installed.
    let disputed = application("delta", "Delta", "utility", 40);
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
        disputed.clone(),
    ]);
    let machine = Arc::new(FakeMachine::new());
    machine.install(&find(&catalog, "beta"), "3.0");
    machine.offer(&disputed, "1.0", "2.0");
    let mut app = app_with(config(
        Arc::clone(&machine),
        catalog,
        dir.path(),
        None,
        Work::Inline,
    ));

    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    for (language, word, other) in [
        ("en", "Skipped", "Left out"),
        ("fr", "Ignorée", "Laissée de côté"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, word), "{language}: an installation skips");
        assert!(!shows(&mut ui, other), "{language}: it does not leave out");
    }

    feed(
        &mut app,
        [Message::Navigate(Place::Updates), Message::CheckForUpdates],
    );
    for (language, word, other) in [
        ("en", "Left out", "Skipped"),
        ("fr", "Laissée de côté", "Ignorée"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, word), "{language}: an update leaves out");
        assert!(!shows(&mut ui, other), "{language}: it does not skip");
    }
    use_language("en");
}

#[test]
fn after_a_run_of_updates_the_way_on_is_to_check_again_and_leads_to_the_updates_page() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Navigate(Place::Updates),
            Message::CheckForUpdates,
            Message::StartRun,
        ],
    );
    assert_eq!(app.place(), Place::Afterwards, "the update run ended");
    for (language, offered, install_wording) in [
        ("en", "Check for updates again", "Choose more applications"),
        (
            "fr",
            "Chercher de nouveau les mises à jour",
            "Choisir d'autres applications",
        ),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, offered), "{language}: the button");
        assert!(
            !shows(&mut ui, install_wording),
            "{language}: not the installation's"
        );
    }

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Check for updates again")
        .expect("the button is drawn");
    let messages = ui.into_messages();
    assert!(
        matches!(messages.as_slice(), [Message::StartOver]),
        "{messages:?}"
    );
    feed(&mut app, [Message::StartOver]);
    assert_eq!(app.place(), Place::Updates);
    assert!(app.run().is_none());
    assert!(
        app.can_check_for_updates(),
        "and the question can be asked again"
    );
}

#[test]
fn after_a_run_of_installations_the_way_on_is_still_to_choose_applications() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("gamma"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    assert_eq!(app.place(), Place::Afterwards);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Choose more applications"));
    drop(ui);
    feed(&mut app, [Message::StartOver]);
    assert_eq!(app.place(), Place::Applications);
}

#[test]
fn the_progress_summary_names_what_is_counted_in_both_languages() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir, Work::Manual);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("gamma"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::Run(RunEvent::Started { total: 1 }),
        ],
    );
    assert_eq!(app.place(), Place::Progress);
    for (language, summary) in [
        ("en", "0 of 1 done"),
        ("fr", "0 application terminée sur 1"),
    ] {
        use_language(language);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, summary), "{language}: {summary}");
    }
    use_language("en");
}
