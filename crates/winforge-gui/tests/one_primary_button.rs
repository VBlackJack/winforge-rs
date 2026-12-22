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

//! Which button of the window is the primary one, in each case of the rule.
//!
//! A view test sees no style, so what is held here is the answer of the one function the views
//! ask, not the fill they draw with it.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::plan::{OperationKind, PlanId, RESUME_FORMAT, ResumeReason, ResumeState};
use winforge_engine::EngineCause;
use winforge_engine::profile_store::{ProfileStore, flat_profile};
use winforge_engine::receipts::write_resume;
use winforge_gui::app::{App, EditMode, Message, Place, PlanState, Work};
use winforge_gui::launch::Banner;
use winforge_gui::view::PrimaryButton;

use support::{FakeMachine, app_id, app_with, application, catalog_of, config, feed};

/// Saves the state an interrupted run of `kind` leaves, in the folder the window reads.
fn save_resume(dir: &TempDir, kind: OperationKind) {
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::Interrupted,
        completed: Vec::new(),
        remaining: vec![app_id("alpha")],
    };
    write_resume(&dir.path().join("receipts"), &state).unwrap();
}

fn save_user(dir: &TempDir, name: &str, applications: &[&str]) -> PathBuf {
    let ticked: Vec<AppId> = applications.iter().map(|id| app_id(id)).collect();
    let profile = flat_profile(ProfileName::new(name).unwrap(), "Mine".to_owned(), &ticked);
    ProfileStore::new(dir.path().join("profiles"))
        .create(&profile, &|_| None)
        .unwrap()
}

fn window(dir: &TempDir) -> App {
    window_on(FakeMachine::new(), dir, Work::Inline)
}

fn window_on(machine: FakeMachine, dir: &TempDir, work: Work) -> App {
    app_with(config(
        Arc::new(machine),
        catalog_of(vec![
            application("alpha", "Alpha", "utility", 10),
            application("beta", "Beta", "utility", 20),
        ]),
        dir.path(),
        None,
        work,
    ))
}

fn index_of(app: &App, name: &str) -> usize {
    app.profiles()
        .iter()
        .position(|profile| profile.name.as_str() == name)
        .unwrap_or_else(|| panic!("{name} is on offer"))
}

fn open(app: &mut App, name: &str, mode: EditMode) {
    let index = index_of(app, name);
    feed(app, [Message::ProfileEditOpen { index, mode }]);
    assert!(app.profile_edit().is_some(), "{mode:?} is open on {name}");
}

fn choose(app: &mut App, name: &str) {
    let index = index_of(app, name);
    feed(app, [Message::ProfileChosen(Some(index))]);
}

fn offers_resume(app: &App) -> bool {
    matches!(app.notice(), Some(Banner::ResumeAvailable { .. }))
}

#[test]
fn with_nothing_ticked_the_offer_to_resume_is_primary_until_something_is_ticked() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, OperationKind::Install);
    let mut app = window(&dir);
    assert!(offers_resume(&app));
    assert_eq!(app.primary_button(), Some(PrimaryButton::ResumeOpen));

    feed(&mut app, [Message::Toggled(app_id("beta"), true)]);
    assert!(offers_resume(&app), "the banner stays");
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));

    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), false),
            Message::DismissNotice,
        ],
    );
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}

#[test]
fn a_banner_that_offers_no_resume_leaves_the_page_its_primary_button() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, OperationKind::Update);
    let app = window(&dir);
    assert!(matches!(
        app.notice(),
        Some(Banner::UpdateResumeUnsupported { .. })
    ));
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));

    let dir = TempDir::new().unwrap();
    let receipts = dir.path().join("receipts");
    std::fs::create_dir_all(&receipts).unwrap();
    std::fs::write(receipts.join("20261203T100000Z.resume.json"), "not json").unwrap();
    let app = window(&dir);
    assert!(matches!(app.notice(), Some(Banner::ResumeDamaged { .. })));
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}

#[test]
fn an_open_form_takes_the_primary_button_and_an_open_delete_question_leaves_none() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, OperationKind::Install);
    save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");

    for mode in [EditMode::SaveAs, EditMode::Rename] {
        open(&mut app, "mine", mode);
        assert_eq!(
            app.primary_button(),
            Some(PrimaryButton::ProfileConfirm),
            "{mode:?}"
        );
        feed(&mut app, [Message::ProfileEditCancel]);
    }
    open(&mut app, "mine", EditMode::ConfirmDelete);
    assert_eq!(app.primary_button(), None);
    feed(&mut app, [Message::ProfileEditCancel]);

    // With nothing ticked the banner would be primary, and the form and the question still
    // come first.
    feed(&mut app, [Message::Toggled(app_id("alpha"), false)]);
    assert!(offers_resume(&app));
    assert_eq!(app.primary_button(), Some(PrimaryButton::ResumeOpen));
    open(&mut app, "mine", EditMode::Rename);
    assert_eq!(app.primary_button(), Some(PrimaryButton::ProfileConfirm));
    feed(&mut app, [Message::ProfileEditCancel]);
    open(&mut app, "mine", EditMode::ConfirmDelete);
    assert_eq!(app.primary_button(), None);
}

#[test]
fn the_delete_question_of_a_profile_that_cannot_be_used_leaves_no_primary_button() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, "unknown-app", &["no-such-app"]);
    let mut app = window(&dir);
    open(&mut app, "unknown-app", EditMode::ConfirmDelete);
    assert_eq!(app.primary_button(), None);
}

#[test]
fn an_edit_that_the_page_does_not_draw_takes_no_primary_button() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    // Asked for a usable profile that is not the chosen one: nothing of it is drawn.
    open(&mut app, "mine", EditMode::Rename);
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}

#[test]
fn on_every_other_page_the_banner_is_never_primary() {
    let dir = TempDir::new().unwrap();
    save_resume(&dir, OperationKind::Install);
    let mut app = window(&dir);

    for place in [Place::Updates, Place::Preferences] {
        feed(&mut app, [Message::Navigate(place)]);
        assert_eq!(app.place(), place);
        assert!(offers_resume(&app), "the banner is above {place:?} too");
        assert_eq!(app.primary_button(), Some(PrimaryButton::Page), "{place:?}");
    }

    feed(
        &mut app,
        [
            Message::Navigate(Place::Applications),
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
        ],
    );
    assert_eq!(app.place(), Place::Plan);
    assert!(offers_resume(&app));
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));

    feed(&mut app, [Message::StartRun]);
    assert_eq!(app.place(), Place::Afterwards);
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
    feed(&mut app, [Message::Navigate(Place::Progress)]);
    assert_eq!(app.place(), Place::Progress);
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}

/// A window on the plan of installing "beta", with a saved run offered above it.
fn on_a_plan(machine: FakeMachine, dir: &TempDir, work: Work) -> App {
    save_resume(dir, OperationKind::Install);
    let mut app = window_on(machine, dir, work);
    feed(
        &mut app,
        [Message::Toggled(app_id("beta"), true), Message::ReviewPlan],
    );
    assert_eq!(app.place(), Place::Plan);
    assert!(offers_resume(&app));
    app
}

#[test]
fn on_a_plan_with_nothing_to_run_the_offer_to_resume_is_primary() {
    let dir = TempDir::new().unwrap();
    let machine = FakeMachine::new();
    machine.install(&application("beta", "Beta", "utility", 20), "1.0.0");
    let app = on_a_plan(machine, &dir, Work::Inline);
    assert!(
        matches!(app.plan(), PlanState::Ready(_)),
        "{:?}",
        app.plan()
    );
    assert_eq!(app.runnable_operations(), 0);
    assert_eq!(app.primary_button(), Some(PrimaryButton::ResumeOpen));

    let dir = TempDir::new().unwrap();
    let app = on_a_plan(FakeMachine::new(), &dir, Work::Inline);
    assert_eq!(app.runnable_operations(), 1);
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}

#[test]
fn a_plan_being_built_or_refused_does_not_put_the_offer_to_resume_forward() {
    let dir = TempDir::new().unwrap();
    // The work is left in the background and its task is never run: the plan stays unbuilt.
    let mut app = on_a_plan(FakeMachine::new(), &dir, Work::Background);
    assert!(
        matches!(app.plan(), PlanState::Building),
        "{:?}",
        app.plan()
    );
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));

    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Err(EngineCause::Network {
                url: "https://example.invalid".to_owned(),
                detail: "refused".to_owned(),
            }),
        }],
    );
    assert!(
        matches!(app.plan(), PlanState::Failed(_)),
        "{:?}",
        app.plan()
    );
    assert!(offers_resume(&app));
    assert_eq!(app.primary_button(), Some(PrimaryButton::Page));
}
