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

//! The window driven without a window: `iced_test` draws it, a fake computer answers, and no
//! test installs software, reads `HKLM` or reaches the network.

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;

use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced_test::selector::is_focused;
use tempfile::TempDir;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::ids::{AppId, Category, ProfileName};
use winforge_core::plan::{
    OperationOutcome, PlanId, RESUME_FORMAT, ResumeReason, ResumeState, SkipReason,
};
use winforge_core::profile::{Profile, ProfileEntry};
use winforge_engine::acquire_run_lock;
use winforge_engine::download::DownloadEvent;
use winforge_engine::executor::ProgressEvent;
use winforge_engine::receipts::{read_receipt, write_resume};
use winforge_gui::app::{
    Message, PLAN_BACK, Paths, Place, PlanState, RowState, SEARCH_FIELD, UPDATES_CHECK, Work,
};
use winforge_gui::launch::Banner;
use winforge_gui::machine::{Machine, ShellFailure};
use winforge_gui::model::{Availability, ProfileProblem};
use winforge_gui::worker::{EndKind, RunEvent};

use support::{
    FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed, is_marked,
    requires, shows, shows_on_the_page, text_containing_any,
};

fn ids(values: &[&str]) -> BTreeSet<AppId> {
    values.iter().map(|value| app_id(value)).collect()
}

/// A small catalog with every case the plan has to tell apart.
fn small_catalog() -> winforge_core::catalog::Catalog {
    let mut gamma = application("gamma", "Gamma", "utility", 30);
    requires(&mut gamma, "delta", "Gamma needs delta");
    let mut epsilon = application("epsilon", "Epsilon", "utility", 50);
    epsilon.detection = winforge_core::detection::DetectionRule::Command {
        program: "epsilon".to_owned(),
        arguments: Vec::new(),
    };
    let mut catalog = catalog_of(vec![
        application("alpha", "Alpha", "browser", 10),
        application("beta", "Beta", "utility", 20),
        gamma,
        application("delta", "Delta", "utility", 40),
        epsilon,
    ]);
    catalog.insert_profile(Profile {
        format: None,
        name: ProfileName::new("everything").unwrap(),
        description: "A profile that ticks all of it".to_owned(),
        inherits: Vec::new(),
        applications: ["alpha", "beta", "epsilon"]
            .iter()
            .map(|id| ProfileEntry {
                app_id: app_id(id),
                selected: true,
                priority: None,
            })
            .collect(),
        settings: Vec::new(),
    });
    catalog
}

fn small_app(machine: &Arc<FakeMachine>, dir: &TempDir, work: Work) -> winforge_gui::app::App {
    app_with(config(
        Arc::clone(machine),
        small_catalog(),
        dir.path(),
        None,
        work,
    ))
}

// ---- Applications -----------------------------------------------------------------------

#[test]
fn the_list_is_the_catalog_narrowed_by_the_search_and_by_the_category() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with(config(
        machine,
        shipped_catalog().unwrap(),
        dir.path(),
        None,
        Work::Inline,
    ));
    assert_eq!(
        app.visible_applications().len(),
        209,
        "nothing hidden at first"
    );
    assert_eq!(app.place(), Place::Applications);

    feed(&mut app, [Message::SearchChanged("firefox".to_owned())]);
    let found: Vec<&str> = app
        .visible_applications()
        .iter()
        .map(|application| application.id.as_str())
        .collect();
    assert!(found.contains(&"mozilla-firefox"), "{found:?}");
    assert!(found.len() < 20, "the search narrows the list: {found:?}");

    feed(&mut app, [Message::SearchChanged(String::new())]);
    let browser = Category::new("browser").unwrap();
    feed(&mut app, [Message::CategoryChosen(Some(browser.clone()))]);
    let browsers = app.visible_applications();
    assert!(!browsers.is_empty());
    assert!(
        browsers
            .iter()
            .all(|application| application.category == browser)
    );

    // Both together: a media player is not a browser.
    feed(&mut app, [Message::SearchChanged("vlc".to_owned())]);
    assert!(app.visible_applications().is_empty());
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "No application matches."));
}

#[test]
fn the_categories_come_from_the_catalog() {
    let dir = TempDir::new().unwrap();
    let app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    let counts = app.category_counts();
    let names: Vec<&str> = counts
        .iter()
        .map(|(category, _)| category.as_str())
        .collect();
    assert_eq!(names, ["browser", "utility"]);
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Browsers (1)"));
    assert!(shows(&mut ui, "Utilities (4)"));
    assert!(shows(&mut ui, "All (5)"));
    assert!(
        is_marked(&mut ui, "All (5)"),
        "the category chip that is current carries the mark"
    );
    assert!(
        !is_marked(&mut ui, "Browsers (1)") && !is_marked(&mut ui, "Utilities (4)"),
        "and the other chips do not"
    );
}

#[test]
fn ticking_an_application_changes_the_count() {
    let dir = TempDir::new().unwrap();
    let mut app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "0 applications selected"));
    }

    for (label, expected) in [
        ("Alpha", "1 application selected"),
        ("Beta", "2 applications selected"),
    ] {
        let mut ui = draw(&app, WINDOW);
        ui.click(label).expect("the row is drawn");
        let messages = ui.into_messages();
        feed(&mut app, messages);
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, expected), "{expected}");
    }
    assert_eq!(*app.selection(), ids(&["alpha", "beta"]));

    // Unticking goes the other way.
    feed(&mut app, [Message::Toggled(app_id("alpha"), false)]);
    assert_eq!(*app.selection(), ids(&["beta"]));
}

#[test]
fn a_profile_fills_the_tick_boxes_and_does_not_lock_them() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        dir.path(),
        None,
        Work::Inline,
    ));
    let personnel = app
        .profiles()
        .iter()
        .position(|profile| profile.name.as_str() == "personnel")
        .expect("the shipped personnel profile is offered");
    let expected: BTreeSet<AppId> = app.profiles()[personnel]
        .selection
        .iter()
        .cloned()
        .collect();
    assert!(expected.len() > 3);

    feed(&mut app, [Message::ProfileChosen(Some(personnel))]);
    assert_eq!(*app.selection(), expected);

    // Not locked: one box can be unticked, and another ticked.
    let first = expected.iter().next().unwrap().clone();
    feed(&mut app, [Message::Toggled(first.clone(), false)]);
    assert_eq!(app.selection().len(), expected.len() - 1);
    feed(&mut app, [Message::Toggled(first, true)]);
    assert_eq!(*app.selection(), expected);

    // And "nothing" empties them again.
    feed(&mut app, [Message::ProfileChosen(None)]);
    assert!(app.selection().is_empty());
}

#[test]
fn an_application_already_there_is_shown_as_such_not_hidden() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let catalog = shipped_catalog().unwrap();
    let vlc = catalog.application(&app_id("vlc")).unwrap().clone();
    machine.install(&vlc, "3.0.20");
    let app = app_with(config(machine, catalog, dir.path(), None, Work::Inline));
    assert!(!app.is_detecting());

    let shown: Vec<&str> = app
        .visible_applications()
        .iter()
        .map(|application| application.id.as_str())
        .collect();
    assert!(shown.contains(&"vlc"), "it is still in the list");
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Already installed, version 3.0.20."));
}

#[test]
fn an_application_that_cannot_be_installed_says_why_in_its_row_and_in_its_name() {
    let dir = TempDir::new().unwrap();
    let app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    let epsilon = app_id("epsilon");
    assert!(matches!(
        app.availability_of(&epsilon),
        Some(Availability::CannotBeDetected(_))
    ));
    let mut ui = draw(&app, WINDOW);
    let reason = "Not available: WinForge cannot yet check whether it is already installed here.";
    assert!(
        shows(&mut ui, reason),
        "the reason is written under the row"
    );
    // The accessible name carries the same reason, with the name and the tick state.
    let application = app.catalog().application(&epsilon).unwrap();
    let spoken = winforge_gui::texts::application_name(
        application,
        None,
        app.availability_of(&epsilon).unwrap(),
        false,
    );
    assert!(
        spoken.starts_with("Epsilon. The Epsilon application."),
        "{spoken}"
    );
    assert!(spoken.contains(reason), "{spoken}");
    assert!(spoken.ends_with("Not ticked."), "{spoken}");
}

#[test]
fn every_application_of_the_shipped_catalog_can_be_drawn_and_named() {
    let dir = TempDir::new().unwrap();
    let app = app_with(config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        dir.path(),
        None,
        Work::Inline,
    ));
    let mut unavailable = 0;
    for application in app.visible_applications() {
        let availability = app.availability_of(&application.id).unwrap();
        let spoken = winforge_gui::texts::application_name(application, None, availability, false);
        assert!(spoken.contains(&application.name));
        if !availability.is_available() {
            unavailable += 1;
            assert!(spoken.contains("Not available:"), "{spoken}");
        }
    }
    assert!(
        unavailable > 0,
        "the shipped catalog has applications this build cannot install"
    );
    let _ui = draw(&app, WINDOW);
}

#[test]
fn what_a_profile_ticked_but_cannot_be_installed_can_be_unticked_and_not_ticked_again() {
    let dir = TempDir::new().unwrap();
    let mut app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    let index = app
        .profiles()
        .iter()
        .position(|profile| profile.name.as_str() == "everything")
        .unwrap();
    feed(&mut app, [Message::ProfileChosen(Some(index))]);
    assert_eq!(*app.selection(), ids(&["alpha", "beta", "epsilon"]));

    feed(&mut app, [Message::Toggled(app_id("epsilon"), false)]);
    assert_eq!(*app.selection(), ids(&["alpha", "beta"]));
    feed(&mut app, [Message::Toggled(app_id("epsilon"), true)]);
    assert_eq!(
        *app.selection(),
        ids(&["alpha", "beta"]),
        "a person cannot tick it"
    );
}

// ---- Keyboard ---------------------------------------------------------------------------

#[test]
fn a_row_takes_focus_and_the_keyboard_operates_it() {
    let dir = TempDir::new().unwrap();
    let mut app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    let _ = &mut app;
    let mut ui = draw(&app, WINDOW);
    assert!(ui.find(is_focused()).is_err(), "nothing holds focus yet");

    ui.click("Alpha").expect("the row is drawn");
    assert!(ui.find(is_focused()).is_ok(), "the clicked row holds focus");
    let _ = ui.tap_key(Key::Named(Named::Space));
    let _ = ui.tap_key(Key::Named(Named::ArrowDown));
    let messages = ui.into_messages();
    assert!(
        matches!(&messages[0], Message::Toggled(id, true) if id.as_str() == "alpha"),
        "{messages:?}"
    );
    assert!(
        matches!(&messages[1], Message::Toggled(id, true) if id.as_str() == "alpha"),
        "Space operates the focused row: {messages:?}"
    );
    assert!(
        matches!(&messages[2], Message::ListMove { from, step: 1 } if from.as_str() == "alpha"),
        "the arrow moves on: {messages:?}"
    );
}

// ---- Plan -------------------------------------------------------------------------------

#[test]
fn the_plan_lists_what_it_will_do_in_order_and_every_skip_with_its_reason() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.install(
        small_catalog().application(&app_id("alpha")).unwrap(),
        "1.2.3",
    );
    let mut app = small_app(&machine, &dir, Work::Inline);
    let everything = app
        .profiles()
        .iter()
        .position(|profile| profile.name.as_str() == "everything")
        .unwrap();
    feed(&mut app, [Message::ProfileChosen(Some(everything))]);
    feed(&mut app, [Message::Toggled(app_id("gamma"), true)]);
    assert_eq!(
        *app.selection(),
        ids(&["alpha", "beta", "epsilon", "gamma"])
    );

    feed(&mut app, [Message::ReviewPlan]);
    assert_eq!(app.place(), Place::Plan);
    let PlanState::Ready(plan) = app.plan().clone() else {
        panic!("the plan is built: {:?}", app.plan());
    };
    let order: Vec<&str> = plan
        .operations
        .iter()
        .map(|op| op.app_id.as_str())
        .collect();
    assert_eq!(order.len(), 3, "{order:?}");
    let delta = order
        .iter()
        .position(|id| *id == "delta")
        .expect("pulled in");
    let gamma = order.iter().position(|id| *id == "gamma").unwrap();
    assert!(delta < gamma, "a dependency comes first: {order:?}");

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "3 to install, 2 skipped"));
    assert!(shows(
        &mut ui,
        "Added because Gamma needs it: Gamma needs delta"
    ));
    assert!(
        shows(&mut ui, "Already installed, version 1.2.3."),
        "the skip and its reason"
    );
    assert!(
        shows(
            &mut ui,
            "WinForge cannot yet check whether it is already installed here, so it is left alone."
        ),
        "a second skip reason, in the same list"
    );
    assert!(shows(&mut ui, "Skipped"));
    assert!(shows(&mut ui, "Install"));
    assert!(
        shows(&mut ui, "Install 3 applications"),
        "one primary button"
    );
    assert!(shows(&mut ui, "Back to applications"), "one way back");
    let beta = order.iter().position(|id| *id == "beta").unwrap();
    assert!(
        shows(&mut ui, &format!("{}. Beta - winget", beta + 1)),
        "the source chosen for each"
    );
}

#[test]
fn the_plan_says_whether_the_run_will_ask_for_administrator_permission() {
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "This run will ask for administrator permission once, before it starts. If this account is not an administrator, Windows asks for the password of an administrator account. When you press the button, WinForge closes and reopens as administrator, so this window disappears for a moment. The plan is rebuilt in the new window, and the run starts on its own if nothing has changed."
    ));
    drop(ui);

    // Pressing the one button hands the selection to the elevated copy, once, and runs nothing.
    feed(&mut app, [Message::StartRun]);
    let handed = machine.relaunched.lock().unwrap().clone();
    assert_eq!(handed.len(), 1);
    let profile = read_profile(&handed[0].0).unwrap();
    assert_eq!(profile.applications.len(), 1);
    assert_eq!(profile.applications[0].app_id.as_str(), "beta");
    assert!(app.run().is_none(), "nothing ran before the prompt");
    // The digest handed over is the one of the plan the person was looking at.
    let PlanState::Ready(shown) = app.plan() else {
        panic!("the plan stayed on screen");
    };
    assert_eq!(handed[0].1, winforge_engine::plan_digest(shown));
}

#[test]
fn a_refused_administrator_prompt_says_how_to_try_again() {
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    *machine.relaunch_error.lock().unwrap() = Some("The request was refused.".to_owned());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    assert!(app.run().is_none(), "nothing ran");
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["answer \"Yes\""]).is_some(),
        "the banner says what to answer when the prompt comes back"
    );
    assert!(
        text_containing_any(&mut ui, &["Nothing was installed."]).is_some(),
        "and what did not happen"
    );
}

#[test]
fn an_application_that_needs_a_restart_says_so_on_its_own_line() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.restart_needed_on("beta");
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    assert_eq!(app.place(), Place::Afterwards);
    let mut ui = draw(&app, WINDOW);
    assert!(
        shows(&mut ui, "Version 1.0.0. Restart needed to finish."),
        "the application is named as the one that needs the restart"
    );
}

#[test]
fn a_plan_that_needs_no_permission_says_so() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut catalog = small_catalog();
    let mut mine = application("mine", "Mine", "utility", 5);
    mine.install.per_user = true;
    mine.install.requires_elevation = false;
    catalog.overlay_application(mine);
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Inline));
    feed(
        &mut app,
        [Message::Toggled(app_id("mine"), true), Message::ReviewPlan],
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "This run does not need administrator permission."
    ));
    assert!(shows(
        &mut ui,
        "Installed only for the account running WinForge: other users of this computer will not have it."
    ));
}

// ---- Portable mode ----------------------------------------------------------------------

const PORTABLE_PROFILE: &str = r#"
name = "team-setup"
description = "What the whole team gets"

[[applications]]
app_id = "vlc"
selected = true

[[applications]]
app_id = "mozilla-firefox"
selected = true

[[applications]]
app_id = "google-chrome"
selected = false
"#;

#[test]
fn a_profile_beside_the_executable_opens_the_window_on_its_plan() {
    let beside = TempDir::new().unwrap();
    // The file is called profile.toml and declares another name: the core's reader must not
    // insist that they match.
    std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
    let state = TempDir::new().unwrap();
    let app = app_with(config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    ));

    assert_eq!(app.place(), Place::Plan, "the window opens on the plan");
    assert_eq!(*app.selection(), ids(&["vlc", "mozilla-firefox"]));
    assert!(app.notice().is_none());
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    assert_eq!(plan.operations.len(), 2);
    assert_eq!(
        app.profiles()[0].name.as_str(),
        "team-setup",
        "the profile of the folder is offered too"
    );

    let mut ui = draw(&app, WINDOW);
    assert!(
        shows(&mut ui, "Install 2 applications"),
        "one primary button"
    );
    assert!(
        shows_on_the_page(&mut ui, "Plan"),
        "the page is headed Plan, not only the list of places"
    );
    assert!(
        is_marked(&mut ui, "Plan"),
        "and the list of places marks Plan as the current place"
    );
}

#[test]
fn with_no_profile_beside_the_executable_the_window_opens_on_the_applications() {
    let beside = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let app = app_with(config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    ));
    assert_eq!(app.place(), Place::Applications);
    assert!(app.selection().is_empty());
}

#[test]
fn a_profile_that_cannot_be_used_is_said_not_ignored() {
    let state = TempDir::new().unwrap();
    for (text, expect_empty) in [
        ("this is not toml = = =", false),
        ("name = \"quiet\"\n", true),
    ] {
        let beside = TempDir::new().unwrap();
        std::fs::write(beside.path().join("profile.toml"), text).unwrap();
        let app = app_with(config(
            Arc::new(FakeMachine::new()),
            shipped_catalog().unwrap(),
            state.path(),
            Some(beside.path().to_path_buf()),
            Work::Inline,
        ));
        assert_eq!(app.place(), Place::Applications);
        match app.notice() {
            Some(Banner::ProfileRejected { problem, .. }) => {
                assert_eq!(
                    *problem == ProfileProblem::Empty,
                    expect_empty,
                    "{problem:?}"
                );
            }
            other => panic!("the profile is refused out loud: {other:?}"),
        }
    }
}

#[test]
fn a_profile_named_on_the_command_line_takes_the_same_road() {
    let beside = TempDir::new().unwrap();
    let file = beside.path().join("handed-over.toml");
    std::fs::write(&file, PORTABLE_PROFILE).unwrap();
    let state = TempDir::new().unwrap();
    let mut config = config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        state.path(),
        None,
        Work::Inline,
    );
    config.profile_argument = Some(file.clone());
    let app = app_with(config);
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.selection().len(), 2);

    let parsed = winforge_gui::profile_argument(
        ["--profile", file.to_str().unwrap()]
            .iter()
            .map(std::ffi::OsString::from),
    );
    assert_eq!(parsed, Some(file));
    assert_eq!(
        winforge_gui::profile_argument(["other"].iter().map(std::ffi::OsString::from)),
        None
    );
}

#[test]
fn start_argument_reads_the_digest_after_the_option() {
    let read = |arguments: &[&str]| {
        winforge_gui::start_argument(arguments.iter().map(std::ffi::OsString::from))
    };
    assert_eq!(read(&["--start", "abc"]), Some("abc".to_owned()));
    assert_eq!(
        read(&["--profile", "a.toml", "--start", "abc"]),
        Some("abc".to_owned())
    );
    assert_eq!(read(&["--start"]), None);
    assert_eq!(read(&["other"]), None);
    assert_eq!(read(&[]), None);
    // The option given as the file name of the profile is that name, not the option.
    assert_eq!(read(&["--profile", "--start"]), None);
    assert_eq!(read(&["--profile", "--start", "abc"]), None);
}

#[test]
fn profile_argument_skips_the_value_of_the_start_option() {
    let read = |arguments: &[&str]| {
        winforge_gui::profile_argument(arguments.iter().map(std::ffi::OsString::from))
    };
    assert_eq!(read(&["--start", "--profile", "x"]), None);
    assert_eq!(
        read(&["--start", "abc", "--profile", "x"]),
        Some(std::path::PathBuf::from("x"))
    );
    assert_eq!(
        read(&["--profile", "x", "--start", "abc"]),
        Some(std::path::PathBuf::from("x"))
    );
}

// ---- The administrator copy starts what was approved ------------------------------------

/// The digest of the plan the portable profile builds on `machine`.
fn digest_of_portable_plan(machine: &FakeMachine) -> String {
    let catalog = shipped_catalog().unwrap();
    let selection = [app_id("mozilla-firefox"), app_id("vlc")];
    let plan = machine.build_plan(&catalog, &selection).unwrap();
    assert!(!plan.operations.is_empty());
    winforge_engine::plan_digest(&plan)
}

/// The window an administrator copy opens: the portable profile handed over on the command
/// line, with `digest` as what was approved.
fn administrator_copy(
    machine: &Arc<FakeMachine>,
    state: &TempDir,
    profile: bool,
    digest: &str,
) -> winforge_gui::app::App {
    let beside = state.path().join("handed");
    std::fs::create_dir_all(&beside).unwrap();
    let file = beside.join("selection.toml");
    std::fs::write(&file, PORTABLE_PROFILE).unwrap();
    let mut config = config(
        Arc::clone(machine),
        shipped_catalog().unwrap(),
        state.path(),
        None,
        Work::Inline,
    );
    config.profile_argument = profile.then_some(file);
    config.approved_digest = Some(digest.to_owned());
    app_with(config)
}

fn installed_count(app: &winforge_gui::app::App) -> usize {
    app.run().map_or(0, |run| {
        run.rows
            .iter()
            .filter(|row| {
                matches!(
                    row.state,
                    RowState::Finished(winforge_core::plan::OperationOutcome::Installed { .. })
                )
            })
            .count()
    })
}

#[test]
fn the_administrator_copy_starts_the_plan_that_was_approved() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let app = administrator_copy(&machine, &state, true, &digest);
    // The fake runs inline, so the run has already ended by the time the window is built.
    assert_eq!(app.place(), Place::Afterwards);
    assert_eq!(installed_count(&app), 2, "the run happened");
    assert!(machine.relaunched.lock().unwrap().is_empty());
}

#[test]
fn the_relaunched_copy_leaves_out_what_does_not_need_elevation_and_says_so() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.user_only("vlc");
    // The digest is that of the whole plan the person approved, user-only operation included.
    let digest = digest_of_portable_plan(&machine);
    let app = administrator_copy(&machine, &state, true, &digest);
    assert_eq!(app.place(), Place::Afterwards);
    let run = app.run().expect("the run started by itself");
    assert_eq!(run.rows.len(), 1, "only what needs elevation was run");
    assert_eq!(installed_count(&app), 1);
    assert_eq!(run.plan.operations[0].app_id, app_id("mozilla-firefox"));
    assert_eq!(app.left_by_last_run(), ["VLC Media Player"]);
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(
            &mut ui,
            &["Left for a run without administrator permission:"]
        )
        .is_some()
    );
    assert!(
        shows(&mut ui, "VLC Media Player"),
        "the name is on its own line"
    );
    assert!(text_containing_any(&mut ui, &["installs for one account only"]).is_some());
    assert!(
        text_containing_any(&mut ui, &["Check for updates"]).is_none(),
        "an installation never sends the person to the updates"
    );
}

#[test]
fn the_relaunched_copy_names_what_it_will_leave_out_on_the_plan_page() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.user_only("vlc");
    // A digest that does not match keeps the copy on the plan, where the sentence is read.
    let app = administrator_copy(&machine, &state, true, &"0".repeat(64));
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.left_for_unelevated(), ["VLC Media Player"]);
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(
            &mut ui,
            &["Left for a run without administrator permission: this WinForge window"]
        )
        .is_some(),
        "the sentence"
    );
    assert!(
        text_containing_any(
            &mut ui,
            &["Left for a run without administrator permission."]
        )
        .is_some(),
        "the row of the operation says it is left out"
    );
}

#[test]
fn the_window_that_asks_for_elevation_warns_before_relaunching() {
    let state = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    machine.user_only("vlc");
    let machine = Arc::new(machine);
    let app = administrator_copy(&machine, &state, true, &"0".repeat(64));
    assert_eq!(app.place(), Place::Plan);
    assert_eq!(app.left_for_unelevated(), ["VLC Media Player"]);
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(
            &mut ui,
            &["Will be left for a run without administrator permission:"]
        )
        .is_some()
    );
    assert!(
        text_containing_any(
            &mut ui,
            &["Will be left for a run without administrator permission."]
        )
        .is_some()
    );
    drop(ui);
    // Nothing is left out where nothing asks for elevation.
    let mut quiet = FakeMachine::new();
    quiet.elevated = false;
    quiet.user_only("vlc");
    quiet.user_only("mozilla-firefox");
    let quiet = Arc::new(quiet);
    let app = administrator_copy(&quiet, &state, true, &"0".repeat(64));
    assert!(app.left_for_unelevated().is_empty());
}

#[test]
fn an_elevated_window_the_person_started_runs_everything() {
    let beside = TempDir::new().unwrap();
    std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.user_only("vlc");
    assert!(machine.is_elevated());
    let config = config(
        Arc::clone(&machine),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    );
    let mut app = app_with(config);
    assert!(app.left_for_unelevated().is_empty());
    feed(&mut app, [Message::StartRun]);
    assert_eq!(installed_count(&app), 2, "nothing was left out");
    assert!(app.left_by_last_run().is_empty());
}

#[test]
fn the_digest_still_matches_and_the_run_still_starts_with_an_unelevated_operation() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    machine.user_only("vlc");
    // The elevation flag is not part of the digest: the same approval holds.
    assert_eq!(digest, digest_of_portable_plan(&machine));
    let app = administrator_copy(&machine, &state, true, &digest);
    assert!(app.notice().is_none(), "the plan was not seen as changed");
    assert!(app.run().is_some(), "the run started by itself");
    assert_eq!(
        app.left_by_last_run(),
        ["VLC Media Player"],
        "the left-out operation was filtered after the digest check"
    );
}

#[test]
fn a_second_start_after_the_run_is_consistent() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.user_only("vlc");
    let digest = digest_of_portable_plan(&machine);
    let mut app = administrator_copy(&machine, &state, true, &digest);
    assert_eq!(app.left_by_last_run(), ["VLC Media Player"]);
    feed(&mut app, [Message::StartRun]);
    assert_eq!(app.left_by_last_run(), ["VLC Media Player"]);
    assert_eq!(app.run().expect("a run").rows.len(), 1);
}

#[test]
fn the_administrator_copy_stays_on_the_plan_when_it_is_not_the_one_approved() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let app = administrator_copy(&machine, &state, true, &"0".repeat(64));
    assert_eq!(app.place(), Place::Plan);
    assert!(matches!(app.plan(), PlanState::Ready(_)));
    assert_eq!(app.notice(), Some(&Banner::PlanChangedSinceApproval));
    assert!(app.run().is_none(), "nothing was installed");
}

#[test]
fn a_copy_without_administrator_permission_ignores_the_digest() {
    let state = TempDir::new().unwrap();
    let digest = digest_of_portable_plan(&FakeMachine::new());
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let app = administrator_copy(&machine, &state, true, &digest);
    assert_eq!(app.place(), Place::Plan);
    assert!(app.run().is_none());
    assert!(app.notice().is_none());
    assert!(
        machine.relaunched.lock().unwrap().is_empty(),
        "no prompt is asked for again"
    );
}

#[test]
fn a_digest_without_a_profile_argument_starts_nothing() {
    // The launch is Portable from a profile beside the executable, not from the command line:
    // the approval is acted on only when a profile argument was given.
    let beside = TempDir::new().unwrap();
    std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    assert!(machine.is_elevated());
    let digest = digest_of_portable_plan(&machine);
    let mut config = config(
        Arc::clone(&machine),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    );
    config.approved_digest = Some(digest);
    let app = app_with(config);
    assert_eq!(app.place(), Place::Plan);
    assert!(matches!(app.plan(), PlanState::Ready(_)));
    assert!(app.run().is_none(), "nothing was installed");
}

/// An administrator copy whose plans are delivered by hand: the background work is only
/// prepared and never polled, so nothing answers until the test does, and the first plan is
/// generation 1.
fn administrator_copy_by_hand(
    machine: &Arc<FakeMachine>,
    state: &TempDir,
    digest: &str,
) -> winforge_gui::app::App {
    let beside = state.path().join("handed");
    std::fs::create_dir_all(&beside).unwrap();
    let file = beside.join("selection.toml");
    std::fs::write(&file, PORTABLE_PROFILE).unwrap();
    let mut config = config(
        Arc::clone(machine),
        shipped_catalog().unwrap(),
        state.path(),
        None,
        Work::Background,
    );
    config.profile_argument = Some(file);
    config.approved_digest = Some(digest.to_owned());
    app_with(config)
}

fn plan_of_portable_selection(machine: &FakeMachine) -> winforge_core::plan::Plan {
    let catalog = shipped_catalog().unwrap();
    let selection = [app_id("mozilla-firefox"), app_id("vlc")];
    machine.build_plan(&catalog, &selection).unwrap()
}

#[test]
fn a_matching_plan_delivered_by_hand_starts_the_run() {
    // The control of the two tests below: the same delivery starts the run when the approval
    // is still there.
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let mut app = administrator_copy_by_hand(&machine, &state, &digest);
    assert!(app.run().is_none());
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Ok(plan_of_portable_selection(&machine)),
        }],
    );
    // The tools are asked about off the window thread first: its answer is delivered by hand,
    // as the plan is.
    feed(
        &mut app,
        [Message::ToolsChecked {
            generation: 1,
            missing: Vec::new(),
        }],
    );
    assert!(app.run().is_some(), "the run was started");
}

// ---- The tools a plan needs, asked about before anything else ---------------------------

#[test]
fn a_missing_tool_stops_the_run_before_the_administrator_prompt() {
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    machine.lack_tool("winget");
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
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
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].tool, "winget");
    assert_eq!(missing[0].applications, ["Beta"]);
    assert_eq!(ids, "beta");

    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["winget is not installed on this computer"]).is_some(),
        "the banner names the tool"
    );
    assert!(
        text_containing_any(&mut ui, &["winforge install --install-winget beta"]).is_some(),
        "and the way to add it, with what to install"
    );
    assert!(
        text_containing_any(&mut ui, &["opened as administrator"]).is_some(),
        "from a terminal that can deploy it"
    );
    assert!(
        text_containing_any(&mut ui, &["the folder that holds winforge.exe"]).is_some(),
        "and from the folder where the command can be found"
    );
    assert!(
        text_containing_any(&mut ui, &["needed for:"]).is_some_and(|text| text.contains("Beta")),
        "and what needs it"
    );
}

fn app_with_missing_winget_banner(
    machine: &Arc<FakeMachine>,
    dir: &TempDir,
) -> winforge_gui::app::App {
    machine.lack_tool("winget");
    let mut app = small_app(machine, dir, Work::Inline);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    feed(&mut app, [Message::StartRun]);
    app
}

#[test]
fn a_missing_winget_offers_its_installation_page_and_nothing_else() {
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let mut app = app_with_missing_winget_banner(&machine, &dir);
    let mut ui = draw(&app, WINDOW);
    assert!(
        shows(&mut ui, "Open the winget installation page"),
        "the banner offers the button"
    );
    drop(ui);

    feed(&mut app, [Message::OpenWingetPage]);
    assert_eq!(
        *machine.opened_urls.lock().unwrap(),
        [winforge_gui::system::WINGET_INSTALL_PAGE]
    );
    assert!(machine.opened.lock().unwrap().is_empty());
    assert!(app.run().is_none(), "no run was started");
    assert!(
        machine.relaunched.lock().unwrap().is_empty(),
        "no administrator prompt was asked for"
    );
    assert!(
        matches!(app.notice(), Some(Banner::ToolsMissing { .. })),
        "the banner stays: the person comes back and presses install again"
    );
}

#[test]
fn a_missing_tool_that_is_not_winget_offers_no_page() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    let plan = {
        let catalog = small_catalog();
        machine.build_plan(&catalog, &[app_id("beta")]).unwrap()
    };
    feed(
        &mut app,
        [
            Message::PlanBuilt {
                generation: 1,
                result: Ok(plan),
            },
            Message::ToolsChecked {
                generation: 1,
                missing: vec![winforge_engine::MissingTool {
                    tool: "choco",
                    applications: vec!["Beta".to_owned()],
                }],
            },
        ],
    );
    assert!(matches!(app.notice(), Some(Banner::ToolsMissing { .. })));
    let mut ui = draw(&app, WINDOW);
    assert!(text_containing_any(&mut ui, &["choco is not installed"]).is_some());
    assert!(
        !shows(&mut ui, "Open the winget installation page"),
        "no button for a tool this window knows no page for"
    );
}

#[test]
fn a_page_that_cannot_be_opened_is_reported() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = app_with_missing_winget_banner(&machine, &dir);
    *machine.open_error.lock().unwrap() = Some("no browser is associated".to_owned());
    feed(&mut app, [Message::OpenWingetPage]);
    assert!(machine.opened_urls.lock().unwrap().is_empty());
    assert!(
        matches!(app.notice(), Some(Banner::ToolsMissing { .. })),
        "the banner that offered the page is not replaced: {:?}",
        app.notice()
    );
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["Could not open it: no browser is associated"]).is_some(),
        "the failure is said beside the banner"
    );
    assert!(shows(&mut ui, "Open the winget installation page"));
}

#[test]
fn every_tool_present_runs_as_before_and_asks_once() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    feed(&mut app, [Message::StartRun]);
    assert_eq!(installed_count(&app), 1);
    assert!(app.notice().is_none());
    assert_eq!(*machine.tool_asks.lock().unwrap(), 1);
}

#[test]
fn the_button_cannot_start_the_tool_question_twice() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Background);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    let plan = {
        let catalog = small_catalog();
        machine.build_plan(&catalog, &[app_id("beta")]).unwrap()
    };
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Ok(plan),
        }],
    );
    // The question runs on a thread of its own: its answer has not been delivered yet.
    let _task = app.update(Message::StartRun);
    let _task = app.update(Message::StartRun);
    assert!(app.is_checking_tools());
    let mut ui = draw(&app, WINDOW);
    assert!(
        shows(&mut ui, "Install 1 application"),
        "the button is still drawn"
    );
    assert!(
        shows(
            &mut ui,
            "Checking that this computer has the tools this plan needs..."
        ),
        "the page says why the button does nothing yet"
    );
    drop(ui);
    assert!(app.run().is_none());
}

#[test]
fn the_administrator_copy_with_a_missing_tool_shows_the_banner_and_starts_nothing() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    machine.lack_tool("winget");
    let app = administrator_copy(&machine, &state, true, &digest);
    assert_eq!(app.place(), Place::Plan);
    assert!(app.run().is_none(), "nothing was started");
    assert!(
        matches!(app.notice(), Some(Banner::ToolsMissing { missing, .. }) if missing[0].tool == "winget"),
        "{:?}",
        app.notice()
    );
}

#[test]
fn a_failed_plan_spends_the_approval() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let mut app = administrator_copy_by_hand(&machine, &state, &digest);
    feed(
        &mut app,
        [
            Message::PlanBuilt {
                generation: 1,
                result: Err(winforge_engine::error::EngineCause::Io {
                    action: winforge_engine::error::IoAction::Read,
                    path: std::path::PathBuf::from("catalog"),
                    kind: std::io::ErrorKind::NotFound,
                    detail: "gone".to_owned(),
                }),
            },
            Message::PlanBuilt {
                generation: 1,
                result: Ok(plan_of_portable_selection(&machine)),
            },
        ],
    );
    assert!(matches!(app.plan(), PlanState::Ready(_)));
    assert!(app.run().is_none(), "the approval was spent by the failure");
    assert_eq!(app.place(), Place::Plan);
}

#[test]
fn a_rebuild_before_the_first_plan_clears_the_approval() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let mut app = administrator_copy_by_hand(&machine, &state, &digest);
    // Leaving the plan and coming back asks for a new plan: generation 2.
    feed(
        &mut app,
        [Message::Navigate(Place::Applications), Message::ReviewPlan],
    );
    assert_eq!(app.place(), Place::Plan);
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 2,
            result: Ok(plan_of_portable_selection(&machine)),
        }],
    );
    assert!(matches!(app.plan(), PlanState::Ready(_)));
    assert!(
        app.run().is_none(),
        "the approval did not survive the rebuild"
    );
}

#[test]
fn an_empty_plan_after_an_approval_says_the_plan_changed() {
    let state = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let mut app = administrator_copy_by_hand(&machine, &state, &digest);
    let mut empty = plan_of_portable_selection(&machine);
    empty.operations.clear();
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Ok(empty),
        }],
    );
    assert_eq!(app.notice(), Some(&Banner::PlanChangedSinceApproval));
    assert!(app.run().is_none());
}

// ---- Picking up what a restart interrupted ---------------------------------------------

/// Saves the state an interrupted run leaves, in the folder the window reads.
fn save_resume(state_dir: &TempDir, remaining: &[&str]) -> ResumeState {
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: winforge_core::plan::OperationKind::Install,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::RestartStarted {
            app_id: app_id("alpha"),
        },
        completed: Vec::new(),
        remaining: remaining.iter().map(|id| app_id(id)).collect(),
    };
    write_resume(&state_dir.path().join("receipts"), &state).unwrap();
    state
}

fn resume_file(state_dir: &TempDir) -> std::path::PathBuf {
    state_dir
        .path()
        .join("receipts")
        .join("20261203T100000Z.resume.json")
}

#[test]
fn an_interrupted_run_is_offered_above_the_applications_with_one_button_for_its_plan() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    assert_eq!(
        app.place(),
        Place::Applications,
        "it opens on the applications"
    );
    assert_eq!(
        app.notice(),
        Some(&Banner::ResumeAvailable {
            plan_id: PlanId::from_text("20261203T100000Z"),
            count: 2,
            damaged: 0,
            folder: dir.path().join("receipts"),
        })
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "An earlier run stopped before the end of its plan. 2 applications are left to install."
        ));
        assert!(shows(&mut ui, "Open the plan for them"));
        assert!(shows(&mut ui, "Not now"));
    }

    feed(&mut app, [Message::OpenResume]);

    assert_eq!(app.place(), Place::Plan);
    assert_eq!(*app.selection(), ids(&["alpha", "beta"]));
    assert!(app.notice().is_none(), "the banner is gone once it is used");
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    let order: Vec<&str> = plan.operations.iter().map(|o| o.app_id.as_str()).collect();
    assert_eq!(order, ["alpha", "beta"]);
}

/// Saves the state an interrupted update run leaves, in the folder the window reads.
fn save_update_resume(state_dir: &TempDir, remaining: &[&str]) {
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: winforge_core::plan::OperationKind::Update,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::Interrupted,
        completed: Vec::new(),
        remaining: remaining.iter().map(|id| app_id(id)).collect(),
    };
    write_resume(&state_dir.path().join("receipts"), &state).unwrap();
}

#[test]
fn a_saved_update_run_is_refused_with_the_command_that_finishes_it_and_is_not_consumed() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    let expected = Banner::UpdateResumeUnsupported {
        plan_id: PlanId::from_text("20261203T100000Z"),
        ids: "alpha beta".to_owned(),
        count: 2,
        damaged: 0,
        folder: dir.path().join("receipts"),
    };

    assert_eq!(app.notice(), Some(&expected));
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Not now"));
        assert!(
            !shows(&mut ui, "Open the plan for them"),
            "there is no plan to open for an update run"
        );
    }

    // Even if the message arrives, nothing is planned and nothing is taken up.
    feed(&mut app, [Message::OpenResume]);

    assert_eq!(app.place(), Place::Applications);
    assert!(matches!(app.plan(), PlanState::None), "{:?}", app.plan());
    assert_eq!(app.notice(), Some(&expected), "the refusal stays on screen");
    assert!(resume_file(&dir).is_file(), "the saved state survives");
    let again = small_app(&machine, &dir, Work::Inline);
    assert_eq!(
        again.notice(),
        Some(&expected),
        "it is offered again next time"
    );
}

#[test]
fn with_no_interrupted_run_there_is_no_banner() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);
    assert!(app.notice().is_none());
    assert_eq!(app.place(), Place::Applications);
}

/// Leaves a saved state that cannot be read in the folder the window reads.
fn save_damaged_resume(state_dir: &TempDir) {
    let receipts = state_dir.path().join("receipts");
    std::fs::create_dir_all(&receipts).unwrap();
    std::fs::write(receipts.join("20261203T080000Z.resume.json"), "nope").unwrap();
}

#[test]
fn a_damaged_saved_state_beside_a_good_one_is_said_in_the_offer_with_its_two_buttons_and_the_way_to_the_folder()
 {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);

    assert_eq!(
        app.notice(),
        Some(&Banner::ResumeAvailable {
            plan_id: PlanId::from_text("20261203T100000Z"),
            count: 2,
            damaged: 1,
            folder: dir.path().join("receipts"),
        })
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "An earlier run stopped before the end of its plan. 2 applications are left to install. Another saved state could not be read and is not counted here."
    ));
    assert!(shows(&mut ui, "Open the plan for them"));
    assert!(shows(&mut ui, "Not now"));
    assert!(shows(&mut ui, "Show the folder"));
}

#[test]
fn a_damaged_saved_state_beside_a_saved_update_run_is_said_in_the_update_banner() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha", "beta"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);

    assert_eq!(
        app.notice(),
        Some(&Banner::UpdateResumeUnsupported {
            plan_id: PlanId::from_text("20261203T100000Z"),
            ids: "alpha beta".to_owned(),
            count: 2,
            damaged: 1,
            folder: dir.path().join("receipts"),
        })
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "An earlier update run stopped before the end of its plan. 2 applications are left to update. This window cannot continue an update run. To update what is left, open Updates and press \"Check for updates\", or run \"winforge update alpha beta\" in a terminal. WinForge does not notice that it was done: this message comes back until you press \"Do not offer this again\". Another saved state could not be read and is not counted here."
    ));
    assert!(shows(&mut ui, "Not now"));
    assert!(shows(&mut ui, "Show the folder"));
}

#[test]
fn an_offer_with_nothing_unreadable_beside_it_has_no_button_for_the_folder() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Open the plan for them"));
    assert!(!shows(&mut ui, "Show the folder"));
}

#[test]
fn an_update_banner_with_nothing_unreadable_beside_it_has_no_button_for_the_folder() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Not now"));
    assert!(!shows(&mut ui, "Show the folder"));
}

/// The sentence of a banner, followed by what the window adds beside it when the shell
/// refused to open something. The window says both in one piece of text.
fn with_open_failure_sentence(sentence: &str) -> String {
    let failure = ShellFailure::Refused {
        detail: "no shell".to_owned(),
    };
    format!(
        "{sentence} Could not open it: {}",
        winforge_gui::texts::shell_failure(&failure)
    )
}

#[test]
fn a_failed_open_from_the_offer_is_said_beside_it_and_the_offer_still_opens_the_plan() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    *machine.open_error.lock().unwrap() = Some("no shell".to_owned());
    let mut app = small_app(&machine, &dir, Work::Inline);

    feed(&mut app, [Message::OpenPath(dir.path().join("receipts"))]);

    assert!(
        matches!(app.notice(), Some(Banner::ResumeAvailable { .. })),
        "the offer is not replaced: {:?}",
        app.notice()
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            &with_open_failure_sentence(
                "An earlier run stopped before the end of its plan. 2 applications are left to install. Another saved state could not be read and is not counted here."
            )
        ));
        assert!(shows(&mut ui, "Open the plan for them"));
    }

    feed(&mut app, [Message::OpenResume]);

    assert_eq!(app.place(), Place::Plan);
    assert_eq!(*app.selection(), ids(&["alpha", "beta"]));
    assert!(app.notice().is_none(), "the failure goes with the banner");
}

#[test]
fn a_failed_open_from_the_update_banner_keeps_the_command_that_finishes_the_run() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha", "beta"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    *machine.open_error.lock().unwrap() = Some("no shell".to_owned());
    let mut app = small_app(&machine, &dir, Work::Inline);

    feed(&mut app, [Message::OpenPath(dir.path().join("receipts"))]);

    assert!(
        matches!(app.notice(), Some(Banner::UpdateResumeUnsupported { .. })),
        "the notice is not replaced: {:?}",
        app.notice()
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        &with_open_failure_sentence(
            "An earlier update run stopped before the end of its plan. 2 applications are left to update. This window cannot continue an update run. To update what is left, open Updates and press \"Check for updates\", or run \"winforge update alpha beta\" in a terminal. WinForge does not notice that it was done: this message comes back until you press \"Do not offer this again\". Another saved state could not be read and is not counted here."
        )
    ));
    assert!(shows(&mut ui, "Show the folder"));
}

#[test]
fn a_damaged_saved_state_alone_gets_its_own_banner_instead_of_silence() {
    let dir = TempDir::new().unwrap();
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    let app = small_app(&machine, &dir, Work::Inline);

    let Some(Banner::ResumeDamaged { folder, count, .. }) = app.notice() else {
        panic!("a banner was expected: {:?}", app.notice());
    };
    assert_eq!(*folder, dir.path().join("receipts"));
    assert_eq!(*count, 1);
    let mut ui = draw(&app, WINDOW);
    let Some(Banner::ResumeDamaged { cause, .. }) = app.notice() else {
        unreachable!("checked above");
    };
    let sentence = format!(
        "An earlier run left a saved state that could not be read, so there is nothing to pick up from it. {}",
        winforge_gui::texts::engine_cause(cause)
    );
    assert!(shows(&mut ui, &sentence), "{sentence}");
    assert!(shows(&mut ui, "Show the folder"));
    assert!(
        !shows(&mut ui, "Open the plan for them"),
        "there is nothing to open"
    );
}

#[test]
fn the_banner_can_be_dismissed_and_the_saved_run_stays_for_later() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    assert!(app.notice().is_some());

    feed(&mut app, [Message::DismissNotice]);

    assert!(app.notice().is_none());
    assert_eq!(app.place(), Place::Applications);
    assert!(resume_file(&dir).is_file(), "dismissing deletes nothing");
    let again = small_app(&machine, &dir, Work::Inline);
    assert!(again.notice().is_some(), "it is offered again next time");
}

#[test]
fn a_portable_profile_still_comes_first_and_the_run_it_does_not_cover_is_offered_above_it() {
    let beside = TempDir::new().unwrap();
    std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
    let state = TempDir::new().unwrap();
    save_resume(&state, &["alpha", "beta"]);
    let app = app_with(config(
        Arc::new(FakeMachine::new()),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    ));

    assert_eq!(
        app.place(),
        Place::Plan,
        "the handed-over profile is a fresh start"
    );
    assert_eq!(*app.selection(), ids(&["vlc", "mozilla-firefox"]));
    assert!(
        matches!(app.notice(), Some(Banner::ResumeAvailable { count: 2, .. })),
        "the run the profile does not cover is offered: {:?}",
        app.notice()
    );
    assert!(resume_file(&state).is_file(), "the saved run is left alone");
}

#[test]
fn what_the_restart_finished_is_left_out_of_the_plan_not_installed_twice() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    machine.install(
        small_catalog().application(&app_id("alpha")).unwrap(),
        "1.0",
    );
    let mut app = small_app(&machine, &dir, Work::Inline);

    feed(&mut app, [Message::OpenResume]);

    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    let order: Vec<&str> = plan.operations.iter().map(|o| o.app_id.as_str()).collect();
    assert_eq!(order, ["beta"]);
    assert!(plan.skipped.iter().any(|skipped| {
        skipped.app_id == app_id("alpha")
            && matches!(skipped.reason, SkipReason::AlreadyPresent { .. })
    }));
}

#[test]
fn a_resumed_run_that_finishes_takes_the_saved_state_up_so_it_is_not_offered_again() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    feed(&mut app, [Message::OpenResume, Message::StartRun]);

    let end = app.run().unwrap().end.as_ref().unwrap().clone();
    assert_eq!(end.kind, EndKind::Completed);
    assert!(!resume_file(&dir).exists(), "it is not offered again");
    assert!(
        resume_file(&dir).with_extension("json.done").is_file(),
        "the list is kept, marked as done"
    );
    let next = small_app(&machine, &dir, Work::Inline);
    assert!(next.notice().is_none());
}

#[test]
fn a_resumed_run_that_is_cancelled_keeps_the_saved_list() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Manual);
    feed(
        &mut app,
        [Message::OpenResume, Message::StartRun, Message::Cancel],
    );
    feed(
        &mut app,
        [Message::Run(RunEvent::Ended(Box::new(
            winforge_gui::worker::RunEnd {
                kind: EndKind::Cancelled,
                receipt: winforge_core::receipt::Receipt {
                    format: winforge_core::receipt::RECEIPT_FORMAT,
                    plan_id: PlanId::from_text("20261203T110000Z"),
                    started_at: jiff::Timestamp::now(),
                    finished_at: None,
                    entries: Vec::new(),
                },
                receipt_path: Some(dir.path().join("receipts").join("x.json")),
                remaining: vec![app_id("alpha"), app_id("beta")],
                warnings: Vec::new(),
            },
        )))],
    );
    assert!(
        resume_file(&dir).is_file(),
        "nothing was carried out, so the list stays"
    );
}

// ---- Progress ---------------------------------------------------------------------------

/// A window half way through a run of Alpha, Beta and Gamma, with the events fed by hand.
fn half_way(dir: &TempDir) -> winforge_gui::app::App {
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, dir, Work::Manual);
    feed(
        &mut app,
        ["alpha", "beta", "gamma"]
            .iter()
            .map(|id| Message::Toggled(app_id(id), true)),
    );
    feed(&mut app, [Message::ReviewPlan, Message::StartRun]);
    app
}

fn started(id: &str, name: &str, index: usize, total: usize) -> Message {
    Message::Run(RunEvent::Install(ProgressEvent::OperationStarted {
        index,
        total,
        app_id: app_id(id),
        app_name: name.to_owned(),
    }))
}

#[test]
fn a_download_and_an_installation_are_different_states_on_the_progress_screen() {
    let dir = TempDir::new().unwrap();
    let mut app = half_way(&dir);
    assert_eq!(app.place(), Place::Progress);
    let run = app.run().expect("the run is prepared");
    assert_eq!(run.rows.len(), 4, "delta joins the plan: {:?}", run.rows);
    assert!(run.rows.iter().all(|row| row.state == RowState::Waiting));

    feed(
        &mut app,
        [
            Message::Run(RunEvent::Started { total: 4 }),
            Message::Run(RunEvent::Download(DownloadEvent::Started {
                app_id: app_id("alpha"),
                url: "https://example.invalid/alpha.exe".to_owned(),
            })),
            Message::Run(RunEvent::Download(DownloadEvent::Progress {
                app_id: app_id("alpha"),
                done: 1024 * 1024,
                total: Some(4 * 1024 * 1024),
            })),
            Message::Run(RunEvent::Download(DownloadEvent::Started {
                app_id: app_id("beta"),
                url: "https://example.invalid/beta.exe".to_owned(),
            })),
            Message::Run(RunEvent::Download(DownloadEvent::Finished {
                app_id: app_id("beta"),
                bytes: 2048,
                digest_verified: true,
            })),
            started("beta", "Beta", 1, 4),
        ],
    );

    let state_of = |app: &winforge_gui::app::App, id: &str| {
        app.run()
            .unwrap()
            .rows
            .iter()
            .find(|row| row.app_id.as_str() == id)
            .unwrap()
            .state
            .clone()
    };
    assert!(matches!(
        state_of(&app, "alpha"),
        RowState::Downloading {
            done: 1_048_576,
            total: Some(4_194_304)
        }
    ));
    assert_eq!(state_of(&app, "beta"), RowState::Installing);
    assert_eq!(state_of(&app, "gamma"), RowState::Waiting);

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Downloading"));
    assert!(
        shows(&mut ui, "1.0 MiB of 4.0 MiB"),
        "a download shows its bytes"
    );
    assert!(shows(&mut ui, "Installing"));
    assert!(
        shows(
            &mut ui,
            "The installer is running. It gives no progress, so there is no bar."
        ),
        "an installation says in words that it is running"
    );
    assert!(shows(&mut ui, "Waiting"));
    assert!(shows(&mut ui, "0 of 4 done"));
    assert!(shows(&mut ui, "Stop after the current installation"));
    drop(ui);

    // The state of a finished one is a word, and the sentence counts it.
    feed(
        &mut app,
        [Message::Run(RunEvent::Install(
            ProgressEvent::OperationFinished {
                index: 1,
                total: 4,
                app_id: app_id("beta"),
                outcome: OperationOutcome::Failed {
                    class: winforge_core::install::ExitClass::Failed,
                    exit_code: Some(1603),
                    detail: "fatal error during installation".to_owned(),
                    cause: winforge_core::plan::FailureCause::NotInCatalog,
                },
            },
        ))],
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "1 of 4 done, 1 failed"));
    assert!(shows(&mut ui, "Failed"), "a failure is a word");
}

#[test]
fn the_log_is_collapsed_until_it_is_opened() {
    let dir = TempDir::new().unwrap();
    let mut app = half_way(&dir);
    feed(
        &mut app,
        [
            Message::Run(RunEvent::Started { total: 4 }),
            started("beta", "Beta", 1, 4),
        ],
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Show the log"));
        assert!(!shows(&mut ui, "Beta: installing."));
    }
    feed(&mut app, [Message::LogToggled]);
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Hide the log"));
    assert!(shows(&mut ui, "Beta: installing."));
    assert!(shows(&mut ui, "Run started, 4 to do."));
}

#[test]
fn cancel_asks_the_run_to_stop_after_the_current_installation_and_says_so() {
    let dir = TempDir::new().unwrap();
    let mut app = half_way(&dir);
    feed(&mut app, [started("beta", "Beta", 1, 4)]);
    feed(&mut app, [Message::Cancel]);
    let run = app.run().unwrap();
    assert!(run.cancel_requested);
    assert!(run.cancel.load(std::sync::atomic::Ordering::SeqCst));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Stopping after the current installation"));
    assert!(shows(&mut ui, "3 applications will not be installed."));
}

#[test]
fn a_run_whose_thread_vanished_ends_with_a_plain_sentence_not_a_frozen_screen() {
    let dir = TempDir::new().unwrap();
    let mut app = half_way(&dir);
    feed(&mut app, [Message::RunStreamClosed]);
    assert!(!app.run().unwrap().is_running());
    assert_eq!(app.place(), Place::Afterwards);
    let end = app.run().unwrap().end.as_ref().unwrap().clone();
    assert!(matches!(end.kind, EndKind::Aborted(_)));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "The run could not carry on: It ended without saying what it did. 4 applications were not installed."
    ));
}

// ---- A whole run, and afterwards --------------------------------------------------------

#[test]
fn a_whole_run_ends_on_afterwards_with_what_the_receipt_says() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.fail("beta");
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        ["beta", "gamma"]
            .iter()
            .map(|id| Message::Toggled(app_id(id), true)),
    );
    feed(&mut app, [Message::ReviewPlan, Message::StartRun]);

    assert_eq!(
        app.place(),
        Place::Afterwards,
        "the window moves on by itself"
    );
    let run = app.run().unwrap();
    let end = run.end.as_ref().unwrap();
    assert_eq!(end.kind, EndKind::Completed);
    assert_eq!(end.receipt.entries.len(), 3);
    assert_eq!(end.receipt.succeeded(), 2);
    assert_eq!(end.receipt.failed(), 1);
    assert_eq!(run.finished, 3);
    let on_disk = read_receipt(end.receipt_path.as_ref().unwrap()).unwrap();
    assert_eq!(on_disk, end.receipt, "the receipt on disk is the whole one");

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "2 installed, 0 already present, 1 failed"));
    assert!(shows(&mut ui, "Failed (1)"));
    assert!(shows(&mut ui, "Installed (2)"));
    assert!(shows(&mut ui, "Save this selection as a profile"));
    assert!(shows(&mut ui, "Show the folder"));
}

#[test]
fn an_installer_that_starts_a_restart_stops_the_run_and_the_window_says_what_is_left() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    machine.restart_on("delta");
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        ["beta", "gamma"]
            .iter()
            .map(|id| Message::Toggled(app_id(id), true)),
    );
    feed(&mut app, [Message::ReviewPlan, Message::StartRun]);

    let end = app.run().unwrap().end.as_ref().unwrap().clone();
    assert_eq!(
        end.kind,
        EndKind::RestartStarted {
            app_id: app_id("delta")
        }
    );
    assert!(!end.remaining.is_empty());
    let resume_files: Vec<_> = std::fs::read_dir(dir.path().join("receipts"))
        .unwrap()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(".resume.json")
        })
        .collect();
    assert_eq!(resume_files.len(), 1, "what is left was saved");

    let expected = format!(
        "An installer started a restart, so the run stopped. {} Start WinForge again after the restart: it offers what is left, and what is already installed is skipped.",
        if end.remaining.len() == 1 {
            "1 application is left to do.".to_owned()
        } else {
            format!("{} applications are left to do.", end.remaining.len())
        }
    );
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, &expected), "{expected}");
}

#[test]
fn the_selection_can_be_saved_as_a_profile_that_opens_on_its_plan_again() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        ["beta", "delta"]
            .iter()
            .map(|id| Message::Toggled(app_id(id), true)),
    );
    feed(
        &mut app,
        [Message::ReviewPlan, Message::StartRun, Message::SaveProfile],
    );

    let Some(Banner::ProfileSaved(file)) = app.notice().cloned() else {
        panic!("the save is reported: {:?}", app.notice());
    };
    assert_eq!(file.file_name().unwrap(), "profile.toml");
    let saved = read_profile(&file).unwrap();
    let saved_ids: BTreeSet<AppId> = saved
        .applications
        .iter()
        .map(|entry| entry.app_id.clone())
        .collect();
    assert_eq!(saved_ids, ids(&["beta", "delta"]));
    assert!(saved.applications.iter().all(|entry| entry.selected));

    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Show the folder"));
    drop(ui);

    // The folder it was saved in is the artifact: handed on, it opens on the plan.
    let handed_on = file.parent().unwrap().to_path_buf();
    let elsewhere = TempDir::new().unwrap();
    let reopened = app_with(config(
        Arc::new(FakeMachine::new()),
        small_catalog(),
        elsewhere.path(),
        Some(handed_on),
        Work::Inline,
    ));
    assert_eq!(reopened.place(), Place::Plan);
    assert_eq!(*reopened.selection(), ids(&["beta", "delta"]));

    // And the saved profile is offered in the chooser from then on.
    assert!(
        app.profiles()
            .iter()
            .any(|profile| profile.name == saved.name)
    );
}

/// The key under which a profile file carries its name.
const NAME_KEY: &str = "name";
/// The key under which a profile file carries its description.
const DESCRIPTION_KEY: &str = "description";
/// First line of the licence footer the portable fixtures carry at the end of the file.
const FOOTER_START: &str = "# Copyright";

/// The golden, without the licence footer that only the committed copy carries.
fn golden_text(raw: &str) -> String {
    let mut lines: Vec<&str> = raw.lines().collect();
    if let Some(at) = lines.iter().position(|line| line.starts_with(FOOTER_START)) {
        lines.truncate(at);
        while lines.last().is_some_and(|line| line.is_empty()) {
            lines.pop();
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// True when `line` assigns `key`, whatever the spacing around the `=`.
fn assigns(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

/// Pins the bytes the window writes when it saves a selection: no header at the top, the key
/// order, and the shape of the `[[applications]]` tables. Two lines are left out of the
/// comparison, the `name` assignment because it carries a timestamp and the `description`
/// assignment because it comes from a locale; every other line must be equal and in the same
/// order, and both texts must carry exactly one of each of those two lines, found by key and
/// never by line number. The round-trip test above writes and reads in one process, so a change
/// of shape that still parses cannot fail it. The golden is the window's own output, not an
/// independent description of the format: it catches drift, it does not say the format is right.
/// The comparison goes through `str::lines()`, so a missing or extra final newline at the very
/// end of the file is not caught, though a trailing blank line is. The licence footer the
/// committed golden carries at its end is stripped before comparing, because the window's
/// output has none, so the footer's own text is not pinned by this test.
#[test]
fn the_saved_profile_has_the_shape_the_golden_pins() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::Toggled(app_id("delta"), true),
            Message::SaveProfile,
        ],
    );
    let Some(Banner::ProfileSaved(file)) = app.notice().cloned() else {
        panic!("the save is reported: {:?}", app.notice());
    };
    let written = std::fs::read_to_string(&file).unwrap();
    let golden = golden_text(include_str!("fixtures/saved-selection/profile.toml"));

    let written_lines: Vec<&str> = written.lines().collect();
    let golden_lines: Vec<&str> = golden.lines().collect();
    for key in [NAME_KEY, DESCRIPTION_KEY] {
        for (label, lines) in [("written", &written_lines), ("golden", &golden_lines)] {
            let count = lines.iter().filter(|line| assigns(line, key)).count();
            assert_eq!(
                count, 1,
                "the {label} text has one `{key}` line:\n{written}"
            );
        }
    }
    let stable = |lines: &[&str]| -> Vec<String> {
        lines
            .iter()
            .filter(|line| !assigns(line, NAME_KEY) && !assigns(line, DESCRIPTION_KEY))
            .map(|line| (*line).to_owned())
            .collect()
    };
    let (written_stable, golden_stable) = (stable(&written_lines), stable(&golden_lines));
    for (index, expected) in golden_stable.iter().enumerate() {
        assert_eq!(
            written_stable.get(index),
            Some(expected),
            "saved profile differs from the golden at stable line {}:\n{written}",
            index + 1
        );
    }
    assert_eq!(
        written_stable.len(),
        golden_stable.len(),
        "saved profile has a different number of lines:\n{written}"
    );
}

#[test]
fn the_receipt_and_the_saved_folder_open_through_the_machine() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::OpenReceipt,
        ],
    );
    let receipt = app
        .run()
        .unwrap()
        .end
        .as_ref()
        .unwrap()
        .receipt_path
        .clone()
        .expect("the receipt was written");
    // The folder, not the file: a computer with no program for `.json` answers an open of the
    // file with success and shows nothing.
    let folder = receipt.parent().expect("the receipt is in a folder");
    assert!(receipt.is_file(), "the receipt was written");
    assert_eq!(*machine.opened.lock().unwrap(), vec![folder.to_path_buf()]);

    *machine.open_error.lock().unwrap() = Some("no program is associated".to_owned());
    feed(&mut app, [Message::OpenReceipt]);
    assert!(matches!(app.notice(), Some(Banner::OpenFailed(_))));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "Could not open it: no program is associated"
    ));
}

/// The receipt button is on the page, not on the banner: a refusal met from it must not be
/// welded into a banner that is about something else.
#[test]
fn a_failed_open_of_the_receipt_replaces_a_saved_profile_banner_instead_of_joining_it() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::SaveProfile,
        ],
    );
    assert!(matches!(app.notice(), Some(Banner::ProfileSaved(_))));
    *machine.open_error.lock().unwrap() = Some("no program is associated".to_owned());

    feed(&mut app, [Message::OpenReceipt]);

    assert!(matches!(app.notice(), Some(Banner::OpenFailed(_))));
}

/// The run ended and its receipt could not be written: the receipts folder holds nothing of
/// it, so a button that says "open the receipt" would open a folder and report success.
#[test]
fn a_run_whose_receipt_could_not_be_written_does_not_offer_to_open_one() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Manual);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    let plan_id = app.run().unwrap().plan.id.clone();
    feed(
        &mut app,
        [Message::Run(RunEvent::Ended(Box::new(
            winforge_gui::worker::RunEnd {
                kind: EndKind::Completed,
                receipt: winforge_core::receipt::Receipt {
                    format: winforge_core::receipt::RECEIPT_FORMAT,
                    plan_id,
                    started_at: jiff::Timestamp::now(),
                    finished_at: None,
                    entries: Vec::new(),
                },
                receipt_path: None,
                remaining: Vec::new(),
                warnings: vec![winforge_gui::worker::RunWarning::ReceiptNotSaved {
                    cause: winforge_engine::EngineCause::ToolMissing {
                        tool: winforge_engine::RequiredTool::Winget,
                    },
                }],
            },
        )))],
    );
    assert_eq!(app.place(), Place::Afterwards);

    let mut ui = draw(&app, WINDOW);
    assert!(
        !shows(&mut ui, "Show the folder"),
        "there is no receipt, so no folder of it to show"
    );
    assert!(
        shows(&mut ui, "Choose more applications"),
        "the rest of the buttons are still there"
    );
    drop(ui);

    feed(&mut app, [Message::OpenReceipt]);
    assert!(
        machine.opened.lock().unwrap().is_empty(),
        "nothing was handed to the shell"
    );
    assert!(app.notice().is_none(), "and nothing was reported as opened");
}

#[test]
fn the_button_for_the_folder_opens_the_folder_the_banner_carries() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    let mut ui = draw(&app, WINDOW);
    ui.click("Show the folder").expect("the button is drawn");
    let messages = ui.into_messages();
    feed(&mut app, messages);

    assert_eq!(
        *machine.opened.lock().unwrap(),
        vec![dir.path().join("receipts")]
    );
}

/// The first failure is the whole banner, so the second one must replace it: appended beside
/// it, the person would read the same sentence twice.
#[test]
fn two_failed_opens_in_a_row_say_the_failure_once() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    *machine.open_error.lock().unwrap() = Some("no program is associated".to_owned());

    feed(&mut app, [Message::OpenReceipt, Message::OpenReceipt]);

    assert!(matches!(app.notice(), Some(Banner::OpenFailed(_))));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "Could not open it: no program is associated"
    ));
}

#[test]
fn starting_over_keeps_the_selection_and_forgets_the_run() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::StartOver,
        ],
    );
    assert_eq!(app.place(), Place::Applications);
    assert!(app.run().is_none());
    assert_eq!(*app.selection(), ids(&["beta"]));
}

#[test]
fn the_places_that_have_nothing_to_show_cannot_be_opened() {
    let dir = TempDir::new().unwrap();
    let mut app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    assert!(app.can_open(Place::Applications));
    assert!(!app.can_open(Place::Plan), "nothing is ticked");
    assert!(!app.can_open(Place::Progress));
    assert!(!app.can_open(Place::Afterwards));
    assert!(
        app.can_open(Place::Preferences),
        "there is always a theme and a language to choose"
    );
    feed(&mut app, [Message::Navigate(Place::Plan)]);
    assert_eq!(app.place(), Place::Applications);
    feed(&mut app, [Message::Toggled(app_id("beta"), true)]);
    assert!(app.can_open(Place::Plan));
}

#[test]
fn the_window_can_be_zoomed_and_the_zoom_is_bounded() {
    let dir = TempDir::new().unwrap();
    let mut app = small_app(&Arc::new(FakeMachine::new()), &dir, Work::Inline);
    for _ in 0..40 {
        feed(&mut app, [Message::ZoomIn]);
    }
    assert!((app.scale() - winforge_gui::app::ZOOM_MAX).abs() < f32::EPSILON);
    for _ in 0..40 {
        feed(&mut app, [Message::ZoomOut]);
    }
    assert!((app.scale() - winforge_gui::app::ZOOM_MIN).abs() < f32::EPSILON);
    feed(&mut app, [Message::ZoomReset]);
    assert!((app.scale() - 1.0).abs() < f32::EPSILON);
}

// ---- A portable launch beside a saved interrupted run -----------------------------------

/// The window of a portable profile beside the executable, with `state` as the folder it reads.
fn portable_window(machine: &Arc<FakeMachine>, state: &TempDir) -> winforge_gui::app::App {
    let beside = TempDir::new().unwrap();
    std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
    app_with(config(
        Arc::clone(machine),
        shipped_catalog().unwrap(),
        state.path(),
        Some(beside.path().to_path_buf()),
        Work::Inline,
    ))
}

#[test]
fn a_portable_launch_takes_up_a_saved_run_its_profile_covers_when_its_own_run_ends() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["vlc"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = portable_window(&machine, &dir);

    assert!(app.notice().is_none(), "nothing to say, nothing to press");
    assert_eq!(*app.selection(), ids(&["vlc", "mozilla-firefox"]));
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    assert_eq!(plan.operations.len(), 2, "the plan is the profile's");
    assert!(
        resume_file(&dir).is_file(),
        "nothing is taken up before the run"
    );

    feed(&mut app, [Message::StartRun]);

    let end = app.run().unwrap().end.as_ref().unwrap().clone();
    assert_eq!(end.kind, EndKind::Completed);
    assert!(!resume_file(&dir).exists(), "it is not offered again");
    assert!(
        resume_file(&dir).with_extension("json.done").is_file(),
        "the list is kept, marked as done"
    );
}

#[test]
fn a_portable_launch_offers_a_saved_run_its_profile_does_not_cover_and_leaves_it_alone() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["vlc", "alpha"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = portable_window(&machine, &dir);

    assert_eq!(
        app.notice(),
        Some(&Banner::ResumeAvailable {
            plan_id: PlanId::from_text("20261203T100000Z"),
            count: 2,
            damaged: 0,
            folder: dir.path().join("receipts"),
        })
    );
    assert_eq!(app.place(), Place::Plan);
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    assert_eq!(plan.operations.len(), 2, "the plan is the profile's");
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Open the plan for them"));
        assert!(
            shows(&mut ui, "Install 2 applications"),
            "the button still works"
        );
    }

    feed(&mut app, [Message::StartRun]);

    let end = app.run().unwrap().end.as_ref().unwrap().clone();
    assert_eq!(end.kind, EndKind::Completed);
    assert!(resume_file(&dir).is_file(), "the saved run is untouched");
}

#[test]
fn a_portable_launch_beside_a_saved_update_run_says_it_cannot_continue_it() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["vlc"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = portable_window(&machine, &dir);

    assert!(matches!(
        app.notice(),
        Some(Banner::UpdateResumeUnsupported { count: 1, .. })
    ));
    assert_eq!(app.place(), Place::Plan);
    let PlanState::Ready(plan) = app.plan() else {
        panic!("the plan was built: {:?}", app.plan());
    };
    assert_eq!(plan.operations.len(), 2, "the plan is the profile's");

    feed(&mut app, [Message::StartRun]);

    assert!(resume_file(&dir).is_file(), "the saved update run survives");
}

#[test]
fn the_administrator_copy_does_not_look_at_saved_runs() {
    let state = TempDir::new().unwrap();
    save_resume(&state, &["vlc"]);
    let machine = Arc::new(FakeMachine::new());
    let digest = digest_of_portable_plan(&machine);
    let app = administrator_copy(&machine, &state, true, &digest);

    assert_eq!(app.place(), Place::Afterwards);
    assert_eq!(
        installed_count(&app),
        2,
        "it still starts what was approved"
    );
    assert!(
        resume_file(&state).is_file(),
        "the saved run is left as it was, as before"
    );
}

#[test]
fn a_portable_launch_that_takes_up_a_saved_run_still_says_a_damaged_one_beside_it() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["vlc"]);
    save_damaged_resume(&dir);
    let machine = Arc::new(FakeMachine::new());
    let mut app = portable_window(&machine, &dir);

    assert!(
        matches!(app.notice(), Some(Banner::ResumeDamaged { count: 1, .. })),
        "{:?}",
        app.notice()
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Show the folder"));
    }
    feed(&mut app, [Message::StartRun]);

    assert!(!resume_file(&dir).exists(), "the matching run is taken up");
    assert!(resume_file(&dir).with_extension("json.done").is_file());
}

// ---- Not offering a saved run again ----------------------------------------------------

const FORGET: &str = "Do not offer this again";

fn forget(plan: &str) -> Message {
    Message::ForgetResume(PlanId::from_text(plan))
}

/// The message the button on screen sends, fed to the window.
fn press_forget(app: &mut winforge_gui::app::App) {
    let mut ui = draw(app, WINDOW);
    ui.click(FORGET).expect("the button is drawn");
    let messages = ui.into_messages();
    feed(app, messages);
}

#[test]
fn not_offering_the_offer_again_renames_the_state_drops_its_downloads_and_focuses_the_search() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let downloads = Paths::under(dir.path()).downloads.join("20261203T100000Z");
    std::fs::create_dir_all(&downloads).unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    press_forget(&mut app);

    assert!(app.notice().is_none(), "{:?}", app.notice());
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    assert_eq!(app.place(), Place::Applications);
    assert!(!resume_file(&dir).exists());
    assert!(resume_file(&dir).with_extension("json.done").is_file());
    assert!(!downloads.exists(), "what it had downloaded is thrown away");
    let again = small_app(&machine, &dir, Work::Inline);
    assert!(again.notice().is_none(), "it is not offered again");
}

#[test]
fn not_offering_a_saved_update_run_again_renames_its_state_and_clears_the_banner() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    press_forget(&mut app);

    assert!(app.notice().is_none(), "{:?}", app.notice());
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    assert!(!resume_file(&dir).exists());
    assert!(resume_file(&dir).with_extension("json.done").is_file());
}

/// A banner drawn where the button just pressed was would be forgotten by a second press.
#[test]
fn the_older_saved_run_is_not_offered_in_place_of_the_one_set_aside() {
    let dir = TempDir::new().unwrap();
    let mut older = save_resume(&dir, &["alpha"]);
    older.plan_id = PlanId::from_text("20261202T100000Z");
    older.stopped_at = "2026-12-02T10:05:00Z".parse().unwrap();
    write_resume(&dir.path().join("receipts"), &older).unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    press_forget(&mut app);
    // A second press that was already on its way names the run that is gone.
    feed(&mut app, [forget("20261203T100000Z")]);

    assert!(app.notice().is_none(), "{:?}", app.notice());
    assert!(
        dir.path()
            .join("receipts")
            .join("20261202T100000Z.resume.json")
            .is_file(),
        "the older run is still pending"
    );
    let again = small_app(&machine, &dir, Work::Inline);
    assert!(
        again.notice().is_some(),
        "and is offered at the next launch"
    );
}

#[test]
fn while_another_run_holds_the_lock_the_saved_run_and_its_banner_stay_and_the_window_says_why() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, &["alpha", "beta"]);
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);
    let held = acquire_run_lock(&dir.path().join("receipts")).unwrap();

    press_forget(&mut app);

    assert!(resume_file(&dir).is_file(), "the saved run is left alone");
    assert!(
        matches!(app.notice(), Some(Banner::ResumeAvailable { .. })),
        "{:?}",
        app.notice()
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "An earlier run stopped before the end of its plan. 2 applications are left to install. Another run is in progress, so nothing was changed. Try again once it is over."
        ));
        assert!(shows(&mut ui, FORGET));
    }

    drop(held);
    press_forget(&mut app);
    assert!(app.notice().is_none(), "once it is over the button works");
    assert!(!resume_file(&dir).exists());
}

#[test]
fn a_saved_run_that_cannot_be_renamed_keeps_its_banner_and_the_window_says_why() {
    let dir = TempDir::new().unwrap();
    save_update_resume(&dir, &["alpha"]);
    // A folder where the renamed file would go.
    std::fs::create_dir(resume_file(&dir).with_extension("json.done")).unwrap();
    let machine = Arc::new(FakeMachine::new());
    let mut app = small_app(&machine, &dir, Work::Inline);

    press_forget(&mut app);

    assert!(resume_file(&dir).is_file());
    assert!(
        matches!(app.notice(), Some(Banner::UpdateResumeUnsupported { .. })),
        "{:?}",
        app.notice()
    );
    let mut ui = draw(&app, WINDOW);
    assert!(
        text_containing_any(&mut ui, &["The saved run could not be set aside: "]).is_some(),
        "the failure is said beside the banner"
    );
}

/// The banner is drawn above every page and the search field is on one of them only, so the
/// focus goes to what the page on show is for. On the plan that is the way back, never the
/// button that starts the run.
#[test]
fn closing_the_banner_away_from_the_applications_focuses_the_control_of_the_page_on_show() {
    for gesture in [Message::DismissNotice, forget("20261203T100000Z")] {
        let beside = TempDir::new().unwrap();
        std::fs::write(beside.path().join("profile.toml"), PORTABLE_PROFILE).unwrap();
        let state = TempDir::new().unwrap();
        save_resume(&state, &["alpha", "beta"]);
        let open = || {
            app_with(config(
                Arc::new(FakeMachine::new()),
                shipped_catalog().unwrap(),
                state.path(),
                Some(beside.path().to_path_buf()),
                Work::Inline,
            ))
        };

        let mut on_updates = open();
        let mut on_plan = open();
        assert_eq!(on_plan.place(), Place::Plan);
        assert!(
            on_plan.notice().is_some(),
            "the run is offered above the plan"
        );
        feed(&mut on_plan, [gesture.clone()]);
        assert!(on_plan.notice().is_none(), "{gesture:?}");
        assert_eq!(on_plan.last_focus_request(), Some(PLAN_BACK), "{gesture:?}");

        // A saved run set aside above is gone for the window that opens now.
        save_resume(&state, &["alpha", "beta"]);
        feed(
            &mut on_updates,
            [Message::Navigate(Place::Updates), gesture.clone()],
        );
        assert!(on_updates.notice().is_none(), "{gesture:?}");
        assert_eq!(
            on_updates.last_focus_request(),
            Some(UPDATES_CHECK),
            "{gesture:?}"
        );
    }
}
