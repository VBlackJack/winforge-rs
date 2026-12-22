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

//! "Update everything" in the window: the fifth place, the plan of updates it builds, the
//! relaunch that carries that plan to an elevated copy, and what each of them says.
//!
//! The language is process-wide and one test here switches it, so every test takes a turn on a
//! private mutex: a test that did not would read French where it expects English.

mod support;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tempfile::TempDir;
use winforge_core::app::{Application, Environment, EnvironmentRestriction};
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::plan::{
    OperationKind, OperationOutcome, PlanId, RESUME_FORMAT, ResumeReason, ResumeState,
};
use winforge_core::source::SourceSpec;
use winforge_engine::plan_digest;
use winforge_engine::receipts::{scan_resumes, write_resume};
use winforge_gui::app::{App, Message, Place, PlanState, RowState, Work};
use winforge_gui::i18n::use_language;
use winforge_gui::launch::Banner;
use winforge_gui::machine::{Machine, UpdateCheck};
use winforge_gui::model::ProfileProblem;

use support::{
    FakeMachine, UPDATE_PAGE_FORBIDDEN, WINDOW, app_id, app_with, application, catalog_of, config,
    draw, feed, is_marked, shows, text_containing_any,
};

/// The language is process-wide state: tests that read or switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The catalog the tests update: a few applications of every kind of answer winget can give.
fn catalog() -> Catalog {
    catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
        application("gamma", "Gamma", "utility", 30),
        application("delta", "Delta", "utility", 40),
    ])
}

fn find(catalog: &Catalog, id: &str) -> Application {
    catalog.application(&app_id(id)).unwrap().clone()
}

/// A computer where Alpha is installed at 1.0 and winget offers 2.0, Beta is installed with
/// nothing on offer, and Gamma and Delta are not installed.
fn computer() -> Arc<FakeMachine> {
    let catalog = catalog();
    let machine = Arc::new(FakeMachine::new());
    machine.install(&find(&catalog, "alpha"), "1.0");
    machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
    machine.install(&find(&catalog, "beta"), "3.0");
    machine
}

fn window(machine: &Arc<FakeMachine>, dir: &TempDir) -> App {
    app_with(config(
        Arc::clone(machine),
        catalog(),
        dir.path(),
        None,
        Work::Inline,
    ))
}

/// Presses the button of the updates place.
fn check_for_updates(app: &mut App) {
    feed(app, [Message::Navigate(Place::Updates)]);
    feed(app, [Message::CheckForUpdates]);
}

fn ready_operations(app: &App) -> Vec<String> {
    let PlanState::Ready(plan) = app.plan() else {
        panic!("a plan is ready: {:?}", app.plan());
    };
    plan.operations
        .iter()
        .map(|operation| operation.app_id.to_string())
        .collect()
}

#[test]
fn check_for_updates_opens_an_update_plan_whose_button_says_update() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir);

    feed(&mut app, [Message::Navigate(Place::Updates)]);
    assert_eq!(app.place(), Place::Updates);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Check for updates"), "the one button");
        ui.click("Check for updates").expect("the button is drawn");
        let messages = ui.into_messages();
        assert!(
            matches!(messages.as_slice(), [Message::CheckForUpdates]),
            "{messages:?}"
        );
    }

    feed(&mut app, [Message::CheckForUpdates]);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Update);
    assert_eq!(app.update_check(), Some(&UpdateCheck::Answered));
    assert_eq!(ready_operations(&app), ["alpha"]);
    assert_eq!(
        *machine.update_asks.lock().unwrap(),
        1,
        "winget was asked once, for the whole catalog"
    );

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Update 1 application"), "the button");
    assert!(shows(&mut ui, "Back to updates"));
    assert!(
        shows(&mut ui, "1 to update, 3 left out"),
        "the summary counts updates"
    );
    assert!(
        text_containing_any(&mut ui, &["From version 1.0 to version 2.0"]).is_some(),
        "the row names the move winget offers"
    );
    assert!(
        text_containing_any(&mut ui, &["when it runs"]).is_some(),
        "the version is the one winget offers when the run starts"
    );
    assert!(
        text_containing_any(&mut ui, &["cannot put the previous version back"]).is_some(),
        "the plan says the old version cannot be restored"
    );
    assert!(
        text_containing_any(&mut ui, &["Not verified and not Updated"]).is_some(),
        "the plan names the honest outcome"
    );
    if let Some(text) = text_containing_any(&mut ui, &UPDATE_PAGE_FORBIDDEN) {
        panic!("the update plan said {text:?}");
    }
}

#[test]
fn a_failed_check_says_not_checked_never_up_to_date() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    machine.fail_check();
    let mut app = window(&machine, &dir);
    check_for_updates(&mut app);

    assert!(matches!(app.update_check(), Some(UpdateCheck::Failed(_))));
    assert!(ready_operations(&app).is_empty());

    for (language, not_checked, banned) in [
        (
            "en",
            "Not checked: winget is not installed or cannot be started.",
            &["up to date", "Nothing to update"][..],
        ),
        (
            "fr",
            "Non vérifié : winget n'est pas installé ou ne peut pas être lancé.",
            &[
                "est à jour",
                "sont à jour",
                "Rien à mettre à jour",
                "dernière version.",
            ][..],
        ),
    ] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        let mut ui = draw(&app, WINDOW);
        assert!(
            text_containing_any(&mut ui, &[not_checked]).is_some(),
            "{language}: the page says the check was not made"
        );
        let (next, page_button) = if language == "en" {
            (
                "Add winget with the button below, then press \"Check for updates\" again.",
                "Open the winget page",
            )
        } else {
            (
                "Ajoutez winget avec le bouton ci-dessous, puis appuyez de nouveau sur \"Chercher les mises à jour\".",
                "Ouvrir la page de winget",
            )
        };
        assert!(
            text_containing_any(&mut ui, &[next]).is_some(),
            "{language}: the page says what to do next"
        );
        ui.click(page_button)
            .expect("the button that opens the winget page is drawn");
        assert!(
            ui.into_messages()
                .iter()
                .any(|message| matches!(message, Message::OpenWingetPage)),
            "{language}: the button asks to open the winget page"
        );
        let mut ui = draw(&app, WINDOW);
        if let Some(text) = text_containing_any(&mut ui, banned) {
            panic!("the {language} page of a failed check said {text:?}");
        }
        ui.click(if language == "en" {
            "Update 0 applications"
        } else {
            "Mettre à jour 0 application"
        })
        .expect("the button is drawn, disabled");
        let messages = ui.into_messages();
        assert!(
            !messages
                .iter()
                .any(|message| matches!(message, Message::StartRun)),
            "{language}: nothing can be started"
        );
    }
    use_language("en");
}

#[test]
fn a_failed_check_for_another_reason_offers_no_winget_button() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    machine.fail_check_with_exit(1);
    let mut app = window(&machine, &dir);
    check_for_updates(&mut app);
    assert!(matches!(app.update_check(), Some(UpdateCheck::Failed(_))));
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["Not checked: winget ended with exit code 1."]).is_some(),
        "the page says the check was not made"
    );
    assert!(
        ui.click("Open the winget page").is_err(),
        "the winget button is absent"
    );
}

#[test]
fn nothing_to_ask_shows_a_plan_with_no_start_button() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut chocolatey = application("choco", "Choco", "utility", 10);
    chocolatey.sources = vec![SourceSpec::Chocolatey {
        package: "choco".to_owned(),
    }];
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with(config(
        Arc::clone(&machine),
        catalog_of(vec![chocolatey]),
        dir.path(),
        None,
        Work::Inline,
    ));
    check_for_updates(&mut app);

    assert_eq!(app.update_check(), Some(&UpdateCheck::NothingToAsk));
    assert!(ready_operations(&app).is_empty());
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["winget was not asked"]).is_some(),
        "the page says nothing was asked"
    );
    assert!(shows(&mut ui, "Update 0 applications"));
    ui.click("Update 0 applications")
        .expect("the button is drawn");
    let messages = ui.into_messages();
    assert!(
        !messages
            .iter()
            .any(|message| matches!(message, Message::StartRun)),
        "the button starts nothing: {messages:?}"
    );
}

#[test]
fn not_installed_and_excluded_rows_fold_into_one_count_line_disputed_rows_stay() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut excluded = application("excluded", "Excluded", "utility", 50);
    excluded.environment_restrictions = vec![EnvironmentRestriction::ExcludedIn {
        environment: Environment::PhysicalMachine,
    }];
    let disputed = application("disputed", "Disputed", "utility", 60);
    let mut applications = vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
        application("gamma", "Gamma", "utility", 30),
        application("delta", "Delta", "utility", 40),
        excluded,
        disputed.clone(),
    ];
    let catalog = catalog_of(std::mem::take(&mut applications));
    let machine = Arc::new(FakeMachine::new());
    machine.install(&find(&catalog, "alpha"), "1.0");
    machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
    machine.install(&find(&catalog, "beta"), "3.0");
    // winget says it is installed and has a newer version; detection does not find it.
    machine.offer(&disputed, "1.0", "2.0");
    let mut app = app_with(config(
        Arc::clone(&machine),
        catalog,
        dir.path(),
        None,
        Work::Inline,
    ));
    check_for_updates(&mut app);

    let mut ui = draw(&app, WINDOW);
    assert!(
        shows(
            &mut ui,
            "3 applications were not found on this computer, or are not meant for this kind of computer: there is nothing to update."
        ),
        "Gamma, Delta and Excluded are one line"
    );
    for folded in ["Gamma", "Delta", "Excluded"] {
        assert!(!shows(&mut ui, folded), "{folded} has no row of its own");
    }
    assert!(
        shows(&mut ui, "Disputed"),
        "a disputed application keeps its row"
    );
    assert!(
        text_containing_any(&mut ui, &["The disagreement is reported, not settled."]).is_some()
    );
    assert!(shows(&mut ui, "Beta"), "so does one with nothing on offer");
    assert!(shows(&mut ui, "No update is offered for it."));
}

#[test]
fn navigating_to_plan_keeps_the_update_plan() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir);
    check_for_updates(&mut app);
    assert_eq!(ready_operations(&app), ["alpha"]);

    // Nothing is ticked, and the plan place is still open: there is a plan to read.
    feed(&mut app, [Message::Navigate(Place::Applications)]);
    assert!(app.selection().is_empty());
    assert!(app.can_open(Place::Plan));
    feed(&mut app, [Message::Navigate(Place::Plan)]);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Update);
    assert_eq!(ready_operations(&app), ["alpha"], "the update plan stayed");

    // Ticking something and opening the plan place again still does not replace it.
    feed(
        &mut app,
        [
            Message::Navigate(Place::Applications),
            Message::Toggled(app_id("gamma"), true),
            Message::Navigate(Place::Plan),
        ],
    );
    assert_eq!(ready_operations(&app), ["alpha"]);
    assert_eq!(
        *machine.update_asks.lock().unwrap(),
        1,
        "and winget was not asked again"
    );

    // The button of the applications asks for what is ticked, which is an installation.
    feed(
        &mut app,
        [Message::Navigate(Place::Applications), Message::ReviewPlan],
    );
    assert_eq!(app.plan_kind(), OperationKind::Install);
    assert_eq!(ready_operations(&app), ["gamma"]);
}

#[test]
fn an_unelevated_update_relaunches_with_update_and_only_the_operation_ids() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let catalog = catalog();
    machine.install(&find(&catalog, "alpha"), "1.0");
    machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
    machine.install(&find(&catalog, "beta"), "3.0");
    let mut app = window(&machine, &dir);
    // Something is ticked, to show the copy is not handed the selection.
    feed(&mut app, [Message::Toggled(app_id("delta"), true)]);
    check_for_updates(&mut app);
    feed(&mut app, [Message::StartRun]);

    assert!(app.run().is_none(), "nothing ran before the prompt");
    let handed = machine.relaunched.lock().unwrap().clone();
    assert_eq!(handed.len(), 1, "one prompt");
    assert_eq!(
        *machine.relaunched_kinds.lock().unwrap(),
        [OperationKind::Update]
    );
    let profile = read_profile(&handed[0].0).unwrap();
    let handed_ids: Vec<&str> = profile
        .applications
        .iter()
        .map(|entry| entry.app_id.as_str())
        .collect();
    assert_eq!(
        handed_ids,
        ["alpha"],
        "the operation ids, not the selection"
    );
    let PlanState::Ready(shown) = app.plan() else {
        panic!("the plan stayed on screen");
    };
    assert_eq!(handed[0].1, plan_digest(shown));
}

/// Writes the profile an update copy is handed and returns its path.
fn handed_profile(state: &TempDir, ids: &[&str]) -> PathBuf {
    let folder = state.path().join("handed");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("profile.toml");
    let mut text = String::from("name = \"selection-test\"\ndescription = \"handed over\"\n");
    for id in ids {
        write!(
            text,
            "
[[applications]]
app_id = \"{id}\"
selected = true
"
        )
        .unwrap();
    }
    std::fs::write(&file, text).unwrap();
    file
}

/// The digest of the plan of updates for `ids` on `machine`.
fn update_digest(machine: &FakeMachine, ids: &[&str]) -> String {
    let wanted: Vec<_> = ids.iter().map(|id| app_id(id)).collect();
    let planned = machine.plan_updates(&catalog(), &wanted).unwrap();
    assert!(!planned.plan.operations.is_empty());
    plan_digest(&planned.plan)
}

/// The window an elevated copy opens: `ids` handed over, `digest` approved.
fn elevated_copy(
    machine: &Arc<FakeMachine>,
    state: &TempDir,
    ids: &[&str],
    digest: &str,
    update: bool,
) -> App {
    let mut config = config(
        Arc::clone(machine),
        catalog(),
        state.path(),
        None,
        Work::Inline,
    );
    config.profile_argument = Some(handed_profile(state, ids));
    config.approved_digest = Some(digest.to_owned());
    config.update = update;
    app_with(config)
}

#[test]
fn an_elevated_update_copy_starts_on_the_matching_digest() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let digest = update_digest(&machine, &["alpha"]);
    let app = elevated_copy(&machine, &state, &["alpha"], &digest, true);

    assert_eq!(app.place(), Place::Afterwards, "the run started by itself");
    let run = app.run().expect("a run");
    assert_eq!(run.kind(), OperationKind::Update);
    assert!(matches!(
        &run.rows[0].state,
        RowState::Finished(OperationOutcome::Updated { .. })
    ));
    assert!(machine.relaunched.lock().unwrap().is_empty());
    assert!(app.notice().is_none());
}

#[test]
fn a_copy_without_update_builds_an_install_plan_and_does_not_start() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let digest = update_digest(&machine, &["alpha"]);
    // The flag was lost on the way: the copy builds the installation plan of what it was
    // handed, whose digest is another one.
    let app = elevated_copy(&machine, &state, &["alpha"], &digest, false);

    assert_eq!(app.place(), Place::Plan);
    assert!(app.run().is_none(), "nothing was started");
    assert_eq!(app.notice(), Some(&Banner::PlanChangedSinceApproval));
    assert_eq!(app.plan_kind(), OperationKind::Install);
}

#[test]
fn an_elevated_update_copy_with_a_wrong_digest_does_not_start() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let right = update_digest(&machine, &["alpha"]);
    let wrong = format!("{right}0");
    assert_ne!(wrong, right);
    let app = elevated_copy(&machine, &state, &["alpha"], &wrong, true);

    assert_eq!(app.place(), Place::Plan);
    assert!(app.run().is_none(), "nothing was started");
    assert_eq!(app.notice(), Some(&Banner::PlanChangedSinceApproval));
    assert_eq!(app.plan_kind(), OperationKind::Update);
    assert!(machine.relaunched.lock().unwrap().is_empty());
}

#[test]
fn the_elevated_update_copy_leaves_per_user_updates_out_and_says_so() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let catalog = catalog();
    machine.install(&find(&catalog, "gamma"), "1.0");
    machine.offer(&find(&catalog, "gamma"), "1.0", "2.0");
    machine.user_only("gamma");
    // The digest is that of the whole plan the person approved, per-user update included.
    let digest = update_digest(&machine, &["alpha", "gamma"]);
    let app = elevated_copy(&machine, &state, &["alpha", "gamma"], &digest, true);

    assert_eq!(app.place(), Place::Afterwards);
    let run = app.run().expect("a run");
    assert_eq!(run.rows.len(), 1, "only what needs elevation was run");
    assert_eq!(run.rows[0].app_id, app_id("alpha"));
    assert_eq!(app.left_by_last_run(), ["Gamma"]);
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Gamma"), "the name is on its own line");
    assert!(
        text_containing_any(&mut ui, &["The application belongs to one account only"]).is_some()
    );
    assert_eq!(
        text_containing_any(&mut ui, &UPDATE_PAGE_FORBIDDEN),
        None,
        "the update words never say install"
    );
}

#[test]
fn the_update_plan_page_names_what_it_leaves_out_in_update_words() {
    let _turn = turn();
    for (elevated, start) in [
        (
            true,
            "Left for a run without administrator permission: this WinForge window",
        ),
        (
            false,
            "Will be left for a run without administrator permission: WinForge restarts",
        ),
    ] {
        let state = TempDir::new().unwrap();
        let mut machine = FakeMachine::new();
        machine.elevated = elevated;
        let machine = Arc::new(machine);
        let catalog = catalog();
        machine.install(&find(&catalog, "alpha"), "1.0");
        machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
        machine.install(&find(&catalog, "gamma"), "1.0");
        machine.offer(&find(&catalog, "gamma"), "1.0", "2.0");
        machine.user_only("gamma");
        let app = if elevated {
            elevated_copy(&machine, &state, &["alpha", "gamma"], &"0".repeat(64), true)
        } else {
            let mut app = window(&machine, &state);
            check_for_updates(&mut app);
            app
        };
        assert_eq!(app.place(), Place::Plan, "elevated: {elevated}");
        let mut ui = draw(&app, WINDOW);
        let sentence = text_containing_any(&mut ui, &[start])
            .unwrap_or_else(|| panic!("elevated {elevated}: the sentence is on the page"));
        assert!(sentence.starts_with(start), "{sentence}");
        assert!(
            sentence.contains("Check for updates"),
            "elevated {elevated}: {sentence}"
        );
        assert_eq!(
            text_containing_any(&mut ui, &UPDATE_PAGE_FORBIDDEN),
            None,
            "elevated {elevated}: the update words never say install"
        );
    }
}

#[test]
fn a_missing_winget_stops_an_update_before_the_prompt() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let catalog = catalog();
    machine.install(&find(&catalog, "alpha"), "1.0");
    machine.offer(&find(&catalog, "alpha"), "1.0", "2.0");
    machine.lack_tool("winget");
    let mut app = window(&machine, &dir);
    check_for_updates(&mut app);
    feed(&mut app, [Message::StartRun]);

    assert!(app.run().is_none(), "nothing was started");
    assert!(
        machine.relaunched.lock().unwrap().is_empty(),
        "no administrator prompt was asked for"
    );
    assert_eq!(app.place(), Place::Plan);
    let Some(Banner::ToolsMissing { missing, ids }) = app.notice() else {
        panic!("a banner names the tool: {:?}", app.notice());
    };
    assert_eq!(missing[0].tool, "winget");
    assert_eq!(ids, "alpha");
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["Nothing was updated."]).is_some(),
        "the banner says what did not happen in the words of an update"
    );
    assert!(
        text_containing_any(&mut ui, &["winforge install"]).is_none(),
        "and does not send an update to an installation command"
    );
}

#[test]
fn an_update_run_beside_a_saved_update_state_leaves_it_saved() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: OperationKind::Update,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::Interrupted,
        completed: Vec::new(),
        remaining: vec![app_id("alpha")],
    };
    let receipts = dir.path().join("receipts");
    write_resume(&receipts, &state).unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir);
    assert!(matches!(
        app.notice(),
        Some(Banner::UpdateResumeUnsupported { count: 1, .. })
    ));

    check_for_updates(&mut app);
    feed(&mut app, [Message::StartRun]);

    assert_eq!(app.place(), Place::Afterwards, "the update run ended");
    let scan = scan_resumes(&receipts).unwrap();
    let pending = scan
        .newest_pending()
        .expect("the saved state is still there");
    assert_eq!(pending.plan_id, PlanId::from_text("20261203T100000Z"));
    assert_eq!(pending.remaining, [app_id("alpha")], "and untouched");
}

#[test]
fn an_update_run_after_taking_up_a_saved_install_state_leaves_that_state_pending() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: OperationKind::Install,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::RestartStarted {
            app_id: app_id("gamma"),
        },
        completed: Vec::new(),
        remaining: vec![app_id("gamma")],
    };
    let receipts = dir.path().join("receipts");
    write_resume(&receipts, &state).unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir);
    assert!(
        matches!(app.notice(), Some(Banner::ResumeAvailable { count: 1, .. })),
        "the install state is offered: {:?}",
        app.notice()
    );
    // The window takes the saved install state up: its plan is marked as the continuation.
    feed(&mut app, [Message::OpenResume]);
    assert_eq!(app.place(), Place::Plan);

    // Then the person asks for updates instead and runs them.
    check_for_updates(&mut app);
    feed(&mut app, [Message::StartRun]);

    assert_eq!(app.place(), Place::Afterwards, "the update run ended");
    assert_eq!(app.run().expect("a run").kind(), OperationKind::Update);
    let scan = scan_resumes(&receipts).unwrap();
    let pending = scan
        .newest_pending()
        .expect("the saved install state is still pending");
    assert_eq!(pending.plan_id, PlanId::from_text("20261203T100000Z"));
    assert_eq!(pending.remaining, [app_id("gamma")], "and untouched");
}

#[test]
fn escape_on_the_plan_goes_back_to_where_the_plan_came_from() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let machine = computer();
    let mut app = window(&machine, &dir);
    check_for_updates(&mut app);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Update);
    feed(&mut app, [Message::Escape]);
    assert_eq!(
        app.place(),
        Place::Updates,
        "an update plan goes back to updates"
    );

    feed(
        &mut app,
        [
            Message::Navigate(Place::Applications),
            Message::Toggled(app_id("gamma"), true),
            Message::ReviewPlan,
        ],
    );
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Install);
    feed(&mut app, [Message::Escape]);
    assert_eq!(app.place(), Place::Applications);
}

#[test]
fn the_elevated_copy_says_it_is_rebuilding_the_approved_plan() {
    let _turn = turn();
    let machine = computer();
    for (update, language, expected, forbidden) in [
        (
            false,
            "en",
            "WinForge, started as administrator, is rebuilding the plan you approved. The installation will start by itself.",
            false,
        ),
        (
            true,
            "en",
            "WinForge, started as administrator, is rebuilding the plan you approved. The updates will start by themselves.",
            true,
        ),
        (
            false,
            "fr",
            "WinForge, lancé en administrateur, reconstruit le plan que vous avez approuvé. L'installation démarrera d'elle-même.",
            false,
        ),
        (
            true,
            "fr",
            "WinForge, lancé en administrateur, reconstruit le plan que vous avez approuvé. Les mises à jour démarreront d'elles-mêmes.",
            false,
        ),
    ] {
        let state = TempDir::new().unwrap();
        let mut config = config(
            Arc::clone(&machine),
            catalog(),
            state.path(),
            None,
            Work::Background,
        );
        config.profile_argument = Some(handed_profile(&state, &["alpha"]));
        config.approved_digest = Some("approved".to_owned());
        config.update = update;
        let app = app_with(config);
        // Building the window sets the language, so the choice is made after it.
        use_language(language);
        assert!(app.is_elevated_copy());
        assert!(matches!(app.plan(), PlanState::Building), "{language}");
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, expected), "{language} update={update}");
        if forbidden {
            assert_eq!(text_containing_any(&mut ui, &UPDATE_PAGE_FORBIDDEN), None);
        }
    }
    use_language("en");
    let dir = TempDir::new().unwrap();
    assert!(!window(&machine, &dir).is_elevated_copy());
}

/// The window of a copy handed `alpha`, with a plan that is never delivered.
fn background_copy(machine: &Arc<FakeMachine>, state: &TempDir, digest: Option<&str>) -> App {
    let mut config = config(
        Arc::clone(machine),
        catalog(),
        state.path(),
        None,
        Work::Background,
    );
    config.profile_argument = Some(handed_profile(state, &["alpha"]));
    config.approved_digest = digest.map(str::to_owned);
    app_with(config)
}

#[test]
fn a_later_plan_in_the_elevated_copy_is_not_called_the_approved_one() {
    let _turn = turn();
    use_language("en");
    let state = TempDir::new().unwrap();
    let machine = computer();
    let mut app = background_copy(&machine, &state, Some("approved"));
    assert!(app.is_elevated_copy());
    assert!(app.rebuilds_approved_plan());

    feed(
        &mut app,
        [Message::Navigate(Place::Applications), Message::ReviewPlan],
    );
    assert!(matches!(app.plan(), PlanState::Building));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "Checking what is installed and building the plan..."
    ));
    assert_eq!(
        text_containing_any(&mut ui, &["rebuilding the plan you approved"]),
        None
    );
}

#[test]
fn the_handed_profile_is_labelled_as_the_approved_selection_only_in_the_elevated_copy() {
    let _turn = turn();
    let machine = computer();
    for (language, handoff, folder) in [
        (
            "en",
            "selection-test (the selection you approved)",
            "selection-test (from this folder)",
        ),
        (
            "fr",
            "selection-test (la sélection que vous avez approuvée)",
            "selection-test (de ce dossier)",
        ),
    ] {
        let state = TempDir::new().unwrap();
        let mut copy = background_copy(&machine, &state, Some("approved"));
        feed(&mut copy, [Message::Navigate(Place::Applications)]);
        use_language(language);
        let mut ui = draw(&copy, WINDOW);
        assert!(
            is_marked(&mut ui, handoff),
            "{language}: the handed profile is the current one"
        );
        assert!(!shows(&mut ui, folder), "{language}");
        drop(ui);

        let other = TempDir::new().unwrap();
        let mut plain = background_copy(&machine, &other, None);
        feed(&mut plain, [Message::Navigate(Place::Applications)]);
        use_language(language);
        let mut ui = draw(&plain, WINDOW);
        assert!(
            is_marked(&mut ui, folder),
            "{language}: without a digest the profile is a folder given"
        );
        assert!(!shows(&mut ui, handoff), "{language}");
    }
    use_language("en");
}

/// The window of a relay copy handed a selection that ticks nothing, which it cannot use.
fn refused_copy(machine: &Arc<FakeMachine>, state: &TempDir) -> App {
    elevated_copy(machine, state, &[], "approved", false)
}

#[test]
fn a_refused_relay_copy_is_elevated_opens_on_the_applications_and_starts_nothing() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let pending = ResumeState {
        format: RESUME_FORMAT,
        kind: OperationKind::Install,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::Interrupted,
        completed: Vec::new(),
        remaining: vec![app_id("gamma")],
    };
    write_resume(&state.path().join("receipts"), &pending).unwrap();
    let machine = computer();
    assert!(
        matches!(
            window(&machine, &state).notice(),
            Some(Banner::ResumeAvailable { count: 1, .. })
        ),
        "an ordinary window offers the pending state"
    );

    let app = refused_copy(&machine, &state);

    assert!(app.is_elevated_copy());
    assert_eq!(app.place(), Place::Applications);
    assert!(
        matches!(
            app.notice(),
            Some(Banner::HandoffRefused {
                problem: ProfileProblem::Empty,
                ..
            })
        ),
        "no resume is offered: {:?}",
        app.notice()
    );
    assert!(matches!(app.plan(), PlanState::None));
    assert!(app.run().is_none(), "nothing was started");
    assert!(machine.relaunched.lock().unwrap().is_empty());
}

#[test]
fn a_refused_relay_of_updates_builds_no_plan_and_asks_winget_nothing() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();

    let app = elevated_copy(&machine, &state, &[], "approved", true);

    assert!(app.is_elevated_copy());
    assert_eq!(app.place(), Place::Applications);
    assert!(matches!(app.notice(), Some(Banner::HandoffRefused { .. })));
    assert!(matches!(app.plan(), PlanState::None));
    assert!(app.run().is_none(), "nothing was started");
    assert_eq!(*machine.update_asks.lock().unwrap(), 0);
    assert!(machine.relaunched.lock().unwrap().is_empty());
}

#[test]
fn a_refused_relay_copy_leaves_a_per_user_application_out_of_its_run() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    machine.user_only("gamma");
    let mut app = refused_copy(&machine, &state);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("gamma"), true),
            Message::Toggled(app_id("delta"), true),
            Message::ReviewPlan,
        ],
    );
    assert_eq!(app.left_for_unelevated(), ["Gamma"]);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(
            text_containing_any(
                &mut ui,
                &["Left for a run without administrator permission: this WinForge window"]
            )
            .is_some()
        );
    }

    feed(&mut app, [Message::StartRun]);

    let run = app.run().expect("a run");
    assert_eq!(run.rows.len(), 1, "only what needs elevation was run");
    assert_eq!(run.rows[0].app_id, app_id("delta"));
    assert_eq!(app.left_by_last_run(), ["Gamma"]);
    assert!(machine.relaunched.lock().unwrap().is_empty());
}

#[test]
fn an_update_plan_in_a_refused_relay_copy_says_the_ticks_are_not_in_it() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let mut app = refused_copy(&machine, &state);
    feed(&mut app, [Message::Toggled(app_id("gamma"), true)]);
    check_for_updates(&mut app);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Update);
    assert!(!app.selection_was_handed_over());

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(text_containing_any(&mut ui, &["ticked on the applications page"]).is_some());
}

#[test]
fn an_update_plan_of_the_handed_selection_says_nothing_about_ticks() {
    let _turn = turn();
    let state = TempDir::new().unwrap();
    let machine = computer();
    let app = elevated_copy(&machine, &state, &["alpha"], &"0".repeat(64), true);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.plan_kind(), OperationKind::Update);
    assert!(!app.selection().is_empty());
    assert!(app.selection_was_handed_over());

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Update plan"));
    assert_eq!(
        text_containing_any(&mut ui, &["ticked on the applications page"]),
        None
    );
}

#[test]
fn the_banner_of_a_refused_relay_says_the_approved_plan_was_not_carried_out_in_both_languages() {
    let _turn = turn();
    let machine = computer();
    for (handed, unreadable) in [
        ("name = \"quiet\"\n", false),
        ("this is not toml = = =", true),
        (
            "name = \"selection-test\"\ndescription = \"handed over\"\n\n\
             [[applications]]\napp_id = \"nobody\"\nselected = true\n",
            true,
        ),
    ] {
        for (language, intro, separator, reason, outro, ordinary) in [
            (
                "en",
                "WinForge started again with the plan you approved, but this window could not use the selection it was handed",
                ": ",
                "it ticks neither an application nor a setting.",
                "Nothing was installed or updated. Close this window and start WinForge again.",
                "Choose applications below instead.",
            ),
            (
                "fr",
                "WinForge s'est relancé avec le plan que vous avez approuvé, mais cette fenêtre n'a pas pu utiliser la sélection qui lui a été transmise",
                " : ",
                "elle ne coche ni application ni réglage.",
                "Rien n'a été installé ni mis à jour. Fermez cette fenêtre et relancez WinForge.",
                "Choisissez plutôt des applications ci-dessous.",
            ),
        ] {
            let state = TempDir::new().unwrap();
            let folder = state.path().join("handed");
            std::fs::create_dir_all(&folder).unwrap();
            let file = folder.join("profile.toml");
            std::fs::write(&file, handed).unwrap();
            let mut config = config(
                Arc::clone(&machine),
                catalog(),
                state.path(),
                None,
                Work::Inline,
            );
            config.profile_argument = Some(file.clone());
            config.approved_digest = Some("approved".to_owned());
            let app = app_with(config);
            // Building the window sets the language, so the choice is made after it.
            use_language(language);
            let mut ui = draw(&app, WINDOW);

            let start = format!("{intro} ({})", file.display());
            let sentence = text_containing_any(&mut ui, &[start.as_str()])
                .unwrap_or_else(|| panic!("{language}: the banner is drawn for {handed:?}"));
            if unreadable {
                assert!(
                    sentence.starts_with(&format!("{start}{separator}")),
                    "{sentence}"
                );
                assert!(sentence.ends_with(&format!(" {outro}")), "{sentence}");
                assert!(!sentence.contains(reason), "{sentence}");
            } else {
                assert_eq!(sentence, format!("{start}{separator}{reason} {outro}"));
            }
            assert_eq!(
                text_containing_any(&mut ui, &[ordinary]),
                None,
                "{language}: not the sentence of a file the person chose"
            );
        }
    }
    use_language("en");
}
