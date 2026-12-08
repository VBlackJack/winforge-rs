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

//! Reading a resume state back: finding it, building a fresh plan from it, and marking it
//! taken up.

mod support;

use std::fs;

use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::plan::{PlanId, RESUME_FORMAT, ResumeReason, ResumeState, SkipReason};
use winforge_engine::planner::PlanOptions;
use winforge_engine::receipts::{
    find_resume, mark_resume_taken_up, resume_path, resume_plan, scan_resumes, write_resume,
};

use support::{FakeInventory, app_id, application, present, requires};

fn ts(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

fn state(plan: &str, stopped: &str, restarted: &str, remaining: &[&str]) -> ResumeState {
    ResumeState {
        format: RESUME_FORMAT,
        kind: winforge_core::plan::OperationKind::Install,
        plan_id: PlanId::from_text(plan),
        stopped_at: ts(stopped),
        reason: ResumeReason::RestartStarted {
            app_id: app_id(restarted),
        },
        completed: vec![app_id("done")],
        remaining: remaining.iter().map(|id| app_id(id)).collect(),
    }
}

/// The state the scan offers, which is the newest one still waiting.
fn offered(directory: &std::path::Path) -> Option<ResumeState> {
    scan_resumes(directory).unwrap().newest_pending().cloned()
}

fn catalog() -> Catalog {
    let mut catalog = Catalog::new("test");
    for (id, priority) in [("alpha", 10), ("beta", 20), ("gamma", 30), ("done", 5)] {
        catalog
            .insert_application(application(id, priority))
            .unwrap();
    }
    catalog
}

#[test]
fn a_resume_state_written_is_read_back_by_its_plan_identifier() {
    let directory = tempfile::tempdir().unwrap();
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["alpha", "beta"],
    );
    write_resume(directory.path(), &saved).unwrap();

    let found = find_resume(directory.path(), &saved.plan_id).unwrap();
    assert_eq!(found, Some(saved.clone()));
    assert_eq!(
        find_resume(directory.path(), &PlanId::from_text("20200101T000000Z")).unwrap(),
        None
    );
    assert_eq!(offered(directory.path()), Some(saved));
}

#[test]
fn the_newest_of_several_resume_states_is_the_one_offered() {
    let directory = tempfile::tempdir().unwrap();
    let older = state(
        "20261203T090000Z",
        "2026-12-03T09:05:00Z",
        "alpha",
        &["beta"],
    );
    let newer = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["gamma"],
    );
    write_resume(directory.path(), &newer).unwrap();
    write_resume(directory.path(), &older).unwrap();

    let scan = scan_resumes(directory.path()).unwrap();
    assert_eq!(scan.pending, vec![older, newer.clone()], "oldest first");
    assert_eq!(
        offered(directory.path()).as_ref(),
        Some(&newer),
        "the newest is the one offered, read from the folder afresh"
    );
}

#[test]
fn a_folder_with_no_resume_state_gives_nothing_and_not_an_error() {
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(offered(directory.path()), None);
    assert_eq!(offered(&directory.path().join("never-created")), None);
    assert!(scan_resumes(directory.path()).unwrap().pending.is_empty());
}

#[test]
fn a_damaged_resume_state_is_reported_and_does_not_hide_the_good_one() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("20261203T080000Z.resume.json"),
        "nope",
    )
    .unwrap();
    let good = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["beta"],
    );
    write_resume(directory.path(), &good).unwrap();

    let scan = scan_resumes(directory.path()).unwrap();
    assert_eq!(scan.pending, vec![good]);
    assert_eq!(scan.unreadable.len(), 1);
}

#[test]
fn the_scan_that_offers_a_state_still_holds_the_damaged_file_beside_it() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("20261203T080000Z.resume.json"),
        "nope",
    )
    .unwrap();
    let good = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["beta"],
    );
    write_resume(directory.path(), &good).unwrap();

    let scan = scan_resumes(directory.path()).unwrap();

    assert_eq!(scan.newest_pending(), Some(&good));
    assert_eq!(
        scan.unreadable.len(),
        1,
        "whoever asks what is offered is holding the damage too"
    );
}

#[test]
fn a_damaged_state_alone_offers_nothing_and_is_not_mistaken_for_nothing_to_resume() {
    let directory = tempfile::tempdir().unwrap();
    let damaged = directory.path().join("20261203T080000Z.resume.json");
    fs::write(&damaged, "nope").unwrap();

    let scan = scan_resumes(directory.path()).unwrap();

    assert_eq!(scan.newest_pending(), None);
    assert_eq!(scan.unreadable.len(), 1);
    assert_eq!(scan.unreadable[0].path, damaged);
}

#[test]
fn a_state_with_nothing_left_is_not_waiting() {
    let directory = tempfile::tempdir().unwrap();
    write_resume(
        directory.path(),
        &state("20261203T100000Z", "2026-12-03T10:05:00Z", "alpha", &[]),
    )
    .unwrap();
    assert_eq!(offered(directory.path()), None);
}

#[test]
fn the_application_that_restarted_the_computer_is_skipped_when_it_is_now_there() {
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["alpha", "beta", "gamma"],
    );
    let inventory = FakeInventory::new();
    inventory.script("alpha", vec![present("1.0")]);

    let plan = resume_plan(
        &catalog(),
        &saved,
        &inventory,
        Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();

    let order: Vec<&str> = plan.operations.iter().map(|o| o.app_id.as_str()).collect();
    assert_eq!(order, ["beta", "gamma"], "alpha is not installed twice");
    assert!(plan.skipped.iter().any(|skipped| {
        skipped.app_id == app_id("alpha")
            && matches!(skipped.reason, SkipReason::AlreadyPresent { .. })
    }));
    assert_ne!(plan.id, saved.plan_id, "it is a new plan, not the old one");
}

#[test]
fn the_saved_order_decides_the_new_order_even_against_the_catalog_priorities() {
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "gamma",
        &["gamma", "alpha", "beta"],
    );
    let plan = resume_plan(
        &catalog(),
        &saved,
        &FakeInventory::new(),
        Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let order: Vec<&str> = plan.operations.iter().map(|o| o.app_id.as_str()).collect();
    assert_eq!(order, ["gamma", "alpha", "beta"]);
}

#[test]
fn a_dependency_that_is_not_in_the_list_comes_first_and_is_skipped_when_present() {
    let mut catalog = catalog();
    let mut needy = application("needy", 15);
    requires(&mut needy, "done");
    catalog.insert_application(needy).unwrap();
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "needy",
        &["needy"],
    );
    let inventory = FakeInventory::new();
    inventory.script("done", vec![present("1.0")]);

    let plan = resume_plan(
        &catalog,
        &saved,
        &inventory,
        Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();
    let order: Vec<&str> = plan.operations.iter().map(|o| o.app_id.as_str()).collect();
    assert_eq!(order, ["needy"]);
    assert!(plan.skipped.iter().any(|s| s.app_id == app_id("done")));
}

#[test]
fn a_state_taken_up_is_not_offered_again_and_marking_twice_is_harmless() {
    let directory = tempfile::tempdir().unwrap();
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["beta"],
    );
    write_resume(directory.path(), &saved).unwrap();

    mark_resume_taken_up(directory.path(), &saved.plan_id).unwrap();
    assert_eq!(offered(directory.path()), None);
    assert_eq!(find_resume(directory.path(), &saved.plan_id).unwrap(), None);
    assert!(
        !resume_path(directory.path(), &saved.plan_id)
            .unwrap()
            .exists()
    );
    mark_resume_taken_up(directory.path(), &saved.plan_id).unwrap();

    let kept: Vec<String> = std::fs::read_dir(directory.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        kept,
        ["20261203T100000Z.resume.json.done"],
        "the list is kept"
    );
}

#[test]
fn a_state_that_is_not_marked_stays_whole_for_the_next_attempt() {
    let directory = tempfile::tempdir().unwrap();
    let saved = state(
        "20261203T100000Z",
        "2026-12-03T10:05:00Z",
        "alpha",
        &["beta", "gamma"],
    );
    write_resume(directory.path(), &saved).unwrap();
    // A resume that crashed before it ended never calls the marker: the list is intact.
    assert_eq!(offered(directory.path()), Some(saved));
}
