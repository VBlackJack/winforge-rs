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

//! The executor, driven by a fake driver and a fake inventory: no installer is run.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tempfile::TempDir;
use winforge_core::app::Application;
use winforge_core::catalog::Catalog;
use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionOutcome, UninstallMethod,
};
use winforge_core::install::{ExitClass, InstallerFamily};
use winforge_core::plan::{
    AcquisitionRefusal, FailureCause, IoFailureKind, OperationOutcome, Plan, PostRunDetection,
    ResumeReason, StartRefusal, WhatRan,
};
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_core::version::Version;
use winforge_engine::download::{DownloadSet, DownloadedArtifact};
use winforge_engine::drivers::DriverSet;
use winforge_engine::error::{EngineError, RequiredTool};
use winforge_engine::executor::{Executor, ExecutorOptions, ProgressEvent, RunReport};
use winforge_engine::receipts::{read_receipt, read_resume};
use winforge_engine::stop::{RunsToTheEnd, StopSignal};
use winforge_engine::verify::{ContentKind, InstallerRefusal, StreamHasher};

use support::{
    FailingInventory, FakeDriver, FakeInventory, app_id, application, boxed, direct_source,
    operation, plan_of, present, registered, report, with_family,
};

fn options() -> ExecutorOptions {
    ExecutorOptions {
        elevated: true,
        install_timeout: Duration::from_secs(1),
        detection_timeout: Duration::from_millis(500),
        detection_interval: Duration::from_millis(1),
        update_settle_timeout: Duration::from_millis(200),
        already_running_retries: 2,
        already_running_delay: Duration::ZERO,
    }
}

fn catalog_of(applications: Vec<Application>) -> Catalog {
    let mut catalog = Catalog::new("test");
    for application in applications {
        catalog.insert_application(application).unwrap();
    }
    catalog
}

/// The bytes every test installer holds, so the digest is the same from one call to the next.
const INSTALLER_BYTES: &[u8] = b"MZ test installer";

/// The digest the download stage would have recorded for [`INSTALLER_BYTES`].
fn installer_digest() -> Sha256Digest {
    let mut hasher = StreamHasher::new();
    hasher.update(INSTALLER_BYTES);
    hasher.finish()
}

/// A saved installer that exists in `folder` with the digest recorded for it, as the download
/// stage hands it over. The caller keeps `folder` alive: the executor reads the file right
/// before the spawn.
fn artifact(folder: &TempDir, verified: bool) -> DownloadedArtifact {
    let path = folder.path().join("setup.exe");
    std::fs::write(&path, INSTALLER_BYTES).unwrap();
    DownloadedArtifact {
        path,
        sha256: installer_digest(),
        bytes: INSTALLER_BYTES.len() as u64,
        digest_verified: verified,
        final_url: "https://example.com/setup.exe".to_owned(),
        kind: ContentKind::PortableExecutable,
        from_archive: false,
    }
}

struct Run {
    report: RunReport,
    events: Vec<ProgressEvent>,
    receipts: TempDir,
}

fn execute(
    catalog: &Catalog,
    plan: &Plan,
    inventory: &FakeInventory,
    driver: FakeDriver,
    downloads: DownloadSet,
    options: ExecutorOptions,
) -> Run {
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(catalog, inventory, &drivers, receipts.path(), options);
    let mut events = Vec::new();
    let report = executor
        .run(plan, downloads, &RunsToTheEnd, &mut |event| {
            events.push(event.clone());
        })
        .unwrap();
    Run {
        report,
        events,
        receipts,
    }
}

fn outcome_of<'a>(run: &'a Run, id: &str) -> &'a OperationOutcome {
    &run.report.receipt.entry(&app_id(id)).unwrap().outcome
}

fn winget_driver() -> (FakeDriver, std::rc::Rc<support::DriverLog>) {
    FakeDriver::new(&[SourceKind::Winget, SourceKind::Chocolatey])
}

#[test]
fn success_confirmed_by_detection_is_installed_with_the_version_found() {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![operation(&firefox, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![DetectionOutcome::Absent, present("130.0")]);
    let (driver, log) = winget_driver();

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(
        outcome_of(&run, "firefox"),
        &OperationOutcome::Installed {
            version: Some(winforge_core::version::Version::parse("130.0"))
        }
    );
    assert_eq!(log.installs.borrow().as_slice(), ["firefox"]);
    assert!(run.report.resume.is_none());
    assert!(run.report.warnings.is_empty());
    let on_disk = read_receipt(&run.report.receipt_path).unwrap();
    assert_eq!(on_disk, run.report.receipt);
    assert!(on_disk.finished_at.is_some());
}

#[test]
fn success_reported_while_detection_stays_absent_is_a_failure_to_report() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    let (driver, _) = winget_driver();

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(
        outcome_of(&run, "tool"),
        &OperationOutcome::ReportedButNotDetected { exit_code: 0 }
    );
    assert_eq!(run.report.receipt.failed(), 1);
}

#[test]
fn an_installer_that_crashes_having_finished_is_still_installed() {
    let recuva = application("recuva", 50);
    let catalog = catalog_of(vec![recuva.clone()]);
    let plan = plan_of(vec![operation(&recuva, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("recuva", vec![DetectionOutcome::Absent, present("1.54")]);
    let (driver, _) = winget_driver();
    driver.reply(
        "recuva",
        vec![Ok(report(-1_073_740_791, ExitClass::Failed))],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert!(matches!(
        outcome_of(&run, "recuva"),
        OperationOutcome::Installed { .. }
    ));
    let entry = run.report.receipt.entry(&app_id("recuva")).unwrap();
    assert_eq!(entry.exit_code, Some(-1_073_740_791));
}

#[test]
fn an_installer_that_fails_and_leaves_nothing_is_a_failure_with_its_class() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let (driver, _) = winget_driver();
    driver.reply("tool", vec![Ok(report(1603, ExitClass::Failed))]);

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        driver,
        DownloadSet::empty(),
        options(),
    );

    match outcome_of(&run, "tool") {
        OperationOutcome::Failed {
            class,
            exit_code,
            detail,
            cause,
        } => {
            assert_eq!(*class, ExitClass::Failed);
            assert_eq!(*exit_code, Some(1603));
            assert!(detail.contains("not found afterwards"), "{detail}");
            assert_eq!(
                cause,
                &FailureCause::ProgramFailed {
                    what_ran: WhatRan::DownloadedInstaller,
                    after: PostRunDetection::NotFoundAfterwards,
                }
            );
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

#[test]
fn a_pending_restart_is_recorded_and_the_plan_carries_on() {
    let first = application("first", 10);
    let second = application("second", 20);
    let catalog = catalog_of(vec![first.clone(), second.clone()]);
    let plan = plan_of(vec![
        operation(&first, SourceKind::Winget),
        operation(&second, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("first", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("second", vec![DetectionOutcome::Absent, present("2.0")]);
    let (driver, log) = winget_driver();
    driver.reply("first", vec![Ok(report(3010, ExitClass::RebootRequired))]);

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert!(matches!(
        outcome_of(&run, "first"),
        OperationOutcome::InstalledPendingRestart { .. }
    ));
    assert!(matches!(
        outcome_of(&run, "second"),
        OperationOutcome::Installed { .. }
    ));
    assert!(run.report.receipt.restart_pending());
    assert!(run.report.resume.is_none());
    assert_eq!(log.installs.borrow().len(), 2);
}

#[test]
fn a_started_restart_stops_the_plan_and_writes_what_is_left() {
    let a = application("a-first", 10);
    let b = application("b-restarts", 20);
    let c = application("c-last", 30);
    let catalog = catalog_of(vec![a.clone(), b.clone(), c.clone()]);
    let plan = plan_of(vec![
        operation(&a, SourceKind::Winget),
        operation(&b, SourceKind::Winget),
        operation(&c, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("a-first", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("b-restarts", vec![DetectionOutcome::Absent, present("2.0")]);
    let (driver, log) = winget_driver();
    driver.reply(
        "b-restarts",
        vec![Ok(report(1641, ExitClass::RebootInitiated))],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(run.report.receipt.entries.len(), 2);
    assert_eq!(log.installs.borrow().as_slice(), ["a-first", "b-restarts"]);
    assert!(matches!(
        outcome_of(&run, "b-restarts"),
        OperationOutcome::InstalledPendingRestart { .. }
    ));

    let state = run.report.resume.as_ref().unwrap();
    assert_eq!(state.plan_id, plan.id);
    assert_eq!(state.completed, [app_id("a-first"), app_id("b-restarts")]);
    assert_eq!(state.remaining, [app_id("c-last")]);
    assert_eq!(
        state.reason,
        ResumeReason::RestartStarted {
            app_id: app_id("b-restarts")
        }
    );
    assert!(state.has_work());

    let path = run.report.resume_path.as_ref().unwrap();
    assert_eq!(&read_resume(path).unwrap(), state);
    assert!(
        run.events
            .iter()
            .any(|event| matches!(event, ProgressEvent::Stopped { .. }))
    );
}

#[test]
fn a_run_stopped_by_a_started_restart_leaves_finished_at_absent() {
    let a = application("a-first", 10);
    let b = application("b-restarts", 20);
    let c = application("c-last", 30);
    let catalog = catalog_of(vec![a.clone(), b.clone(), c.clone()]);
    let plan = plan_of(vec![
        operation(&a, SourceKind::Winget),
        operation(&b, SourceKind::Winget),
        operation(&c, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("a-first", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("b-restarts", vec![DetectionOutcome::Absent, present("2.0")]);
    let (driver, _log) = winget_driver();
    driver.reply(
        "b-restarts",
        vec![Ok(report(1641, ExitClass::RebootInitiated))],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert!(run.report.resume.is_some());
    assert!(run.report.receipt.finished_at.is_none());
    let on_disk = read_receipt(&run.report.receipt_path).unwrap();
    assert!(on_disk.finished_at.is_none());
}

#[test]
fn a_restart_started_by_the_last_operation_is_a_run_that_finished() {
    let a = application("a-first", 10);
    let b = application("b-restarts", 20);
    let catalog = catalog_of(vec![a.clone(), b.clone()]);
    let plan = plan_of(vec![
        operation(&a, SourceKind::Winget),
        operation(&b, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("a-first", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("b-restarts", vec![DetectionOutcome::Absent, present("2.0")]);
    let (driver, _log) = winget_driver();
    driver.reply(
        "b-restarts",
        vec![Ok(report(1641, ExitClass::RebootInitiated))],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    let state = run.report.resume.as_ref().unwrap();
    assert!(state.remaining.is_empty());
    assert!(run.report.receipt.finished_at.is_some());
    let on_disk = read_receipt(&run.report.receipt_path).unwrap();
    assert!(on_disk.finished_at.is_some());
}

#[test]
fn an_unconfirmed_restarting_installer_goes_back_to_what_is_left() {
    let a = application("a-restarts", 10);
    let b = application("b-after", 20);
    let catalog = catalog_of(vec![a.clone(), b.clone()]);
    let plan = plan_of(vec![
        operation(&a, SourceKind::Winget),
        operation(&b, SourceKind::Winget),
    ]);
    let (driver, _) = winget_driver();
    driver.reply(
        "a-restarts",
        vec![Ok(report(1641, ExitClass::RebootInitiated))],
    );

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        driver,
        DownloadSet::empty(),
        options(),
    );

    let state = run.report.resume.as_ref().unwrap();
    assert!(state.completed.is_empty());
    assert_eq!(state.remaining, [app_id("a-restarts"), app_id("b-after")]);
}

#[test]
fn an_installer_that_met_another_transaction_is_retried_serially() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("tool", vec![DetectionOutcome::Absent, present("1.0")]);
    let (driver, log) = winget_driver();
    driver.reply(
        "tool",
        vec![
            Ok(report(1618, ExitClass::AlreadyRunning)),
            Ok(report(1618, ExitClass::AlreadyRunning)),
            Ok(report(0, ExitClass::Reported)),
        ],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(log.installs.borrow().len(), 3);
    assert!(matches!(
        outcome_of(&run, "tool"),
        OperationOutcome::Installed { .. }
    ));
    let retries = run
        .events
        .iter()
        .filter(|event| matches!(event, ProgressEvent::Retrying { .. }))
        .count();
    assert_eq!(retries, 2);
}

#[test]
fn the_retries_are_bounded() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let (driver, log) = winget_driver();
    driver.reply("tool", vec![Ok(report(1618, ExitClass::AlreadyRunning))]);

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        driver,
        DownloadSet::empty(),
        options(),
    );

    // The first attempt and two retries.
    assert_eq!(log.installs.borrow().len(), 3);
    assert!(matches!(
        outcome_of(&run, "tool"),
        OperationOutcome::Failed {
            class: ExitClass::AlreadyRunning,
            exit_code: Some(1618),
            ..
        }
    ));
}

fn detaching_application() -> Application {
    let mut squirrel = with_family(application("squirrel-app", 50), InstallerFamily::Nsis);
    squirrel.sources = vec![direct_source("https://example.com/setup.exe")];
    squirrel
}

fn direct_downloads(folder: &TempDir, verified: bool) -> DownloadSet {
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(artifact(folder, verified)));
    downloads
}

#[test]
fn a_detaching_family_is_found_on_the_second_poll() {
    let folder = TempDir::new().unwrap();
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    // Before, right after the installer returned, first poll, second poll.
    inventory.script(
        "squirrel-app",
        vec![
            DetectionOutcome::Absent,
            DetectionOutcome::Absent,
            DetectionOutcome::Absent,
            present("2.0"),
        ],
    );
    let (driver, _) = FakeDriver::new(&[SourceKind::Direct]);

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        direct_downloads(&folder, true),
        options(),
    );

    assert!(matches!(
        outcome_of(&run, "squirrel-app"),
        OperationOutcome::Installed { .. }
    ));
    assert_eq!(inventory.evaluations_of("squirrel-app"), 4);
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    assert!(entry.digest_verified);
    assert!(entry.artifact_sha256.is_some());
    let polls = run
        .events
        .iter()
        .filter(|event| matches!(event, ProgressEvent::WaitingForDetection { .. }))
        .count();
    assert_eq!(polls, 2);
}

#[test]
fn a_detaching_family_that_never_appears_is_reported_after_the_bounded_wait() {
    let folder = TempDir::new().unwrap();
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let (driver, _) = FakeDriver::new(&[SourceKind::Direct]);
    let mut quick = options();
    quick.detection_timeout = Duration::from_millis(30);

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        driver,
        direct_downloads(&folder, true),
        quick,
    );

    assert_eq!(
        outcome_of(&run, "squirrel-app"),
        &OperationOutcome::ReportedButNotDetected { exit_code: 0 }
    );
}

#[test]
fn a_family_that_does_not_detach_is_not_waited_for() {
    let folder = TempDir::new().unwrap();
    let mut msi = with_family(application("msi-app", 50), InstallerFamily::Msi);
    msi.sources = vec![direct_source("https://example.com/setup.msi")];
    let catalog = catalog_of(vec![msi.clone()]);
    let plan = plan_of(vec![operation(&msi, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    let (driver, _) = FakeDriver::new(&[SourceKind::Direct]);
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("msi-app"), Ok(artifact(&folder, true)));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());

    assert!(matches!(
        outcome_of(&run, "msi-app"),
        OperationOutcome::ReportedButNotDetected { .. }
    ));
    // Before and right after, and no poll.
    assert_eq!(inventory.evaluations_of("msi-app"), 2);
}

#[test]
fn an_installer_with_no_pinned_digest_is_flagged_as_unverified() {
    let folder = TempDir::new().unwrap();
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "squirrel-app",
        vec![DetectionOutcome::Absent, present("1.0")],
    );
    let (driver, _) = FakeDriver::new(&[SourceKind::Direct]);

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        direct_downloads(&folder, false),
        options(),
    );

    assert!(run.events.iter().any(|event| matches!(
        event,
        ProgressEvent::Notice { message, .. } if message.contains("unverified")
    )));
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    assert_eq!(entry.artifact_sha256, Some(installer_digest().to_string()));
    assert!(!entry.digest_verified);
    let log = run.receipts.path().join(entry.log.as_ref().unwrap());
    assert!(std::fs::read_to_string(log).unwrap().contains("unverified"));
}

#[test]
fn an_operation_that_needs_elevation_is_refused_when_the_process_is_not_elevated() {
    let admin = application("admin-tool", 10);
    let user = application("user-tool", 20);
    let catalog = catalog_of(vec![admin.clone(), user.clone()]);
    let mut needs = operation(&admin, SourceKind::Winget);
    needs.requires_elevation = true;
    let mut per_user = operation(&user, SourceKind::Winget);
    per_user.per_user = true;
    let plan = plan_of(vec![needs, per_user]);
    let inventory = FakeInventory::new();
    inventory.script("user-tool", vec![DetectionOutcome::Absent, present("1.0")]);
    let (driver, log) = winget_driver();
    let mut standard = options();
    standard.elevated = false;

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        standard,
    );

    match outcome_of(&run, "admin-tool") {
        OperationOutcome::Failed {
            detail, exit_code, ..
        } => {
            assert!(detail.contains("elevated"), "{detail}");
            assert!(exit_code.is_none());
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert!(matches!(
        outcome_of(&run, "user-tool"),
        OperationOutcome::Installed { .. }
    ));
    assert_eq!(log.installs.borrow().as_slice(), ["user-tool"]);
}

#[test]
fn an_application_that_appeared_since_the_plan_was_built_is_not_installed_again() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("tool", vec![present("3.0")]);
    let (driver, log) = winget_driver();

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert!(matches!(
        outcome_of(&run, "tool"),
        OperationOutcome::AlreadyPresent { .. }
    ));
    assert!(log.installs.borrow().is_empty());
}

#[test]
fn a_missing_package_manager_fails_the_operation_with_a_message_saying_so() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let (driver, _) = winget_driver();
    driver.reply(
        "tool",
        vec![Err(EngineError::ToolMissing {
            tool: RequiredTool::Winget,
        })],
    );

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        driver,
        DownloadSet::empty(),
        options(),
    );

    match outcome_of(&run, "tool") {
        OperationOutcome::Failed { detail, .. } => {
            assert_eq!(detail, "winget is not installed or not on the PATH");
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

#[test]
fn a_failed_download_fails_only_its_own_operation() {
    let squirrel = detaching_application();
    let other = application("other", 60);
    let catalog = catalog_of(vec![squirrel.clone(), other.clone()]);
    let plan = plan_of(vec![
        operation(&squirrel, SourceKind::Direct),
        operation(&other, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("other", vec![DetectionOutcome::Absent, present("1.0")]);
    let mut downloads = DownloadSet::empty();
    downloads.insert(
        app_id("squirrel-app"),
        Err(EngineError::NotAnInstaller {
            url: "https://example.com/setup.exe".to_owned(),
            refusal: InstallerRefusal::WrongKind {
                found: ContentKind::Html,
                expected: vec![ContentKind::Archive],
                media: None,
            },
        }),
    );
    let mut drivers = DriverSet::new();
    let (direct, _) = FakeDriver::new(&[SourceKind::Direct]);
    let (winget, _) = winget_driver();
    drivers.push(boxed(direct));
    drivers.push(boxed(winget));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let report = executor
        .run(&plan, downloads, &RunsToTheEnd, &mut |_| {})
        .unwrap();

    match &report
        .receipt
        .entry(&app_id("squirrel-app"))
        .unwrap()
        .outcome
    {
        OperationOutcome::Failed { detail, .. } => assert!(detail.contains("web page"), "{detail}"),
        other => panic!("unexpected outcome {other:?}"),
    }
    assert!(
        report
            .receipt
            .entry(&app_id("other"))
            .unwrap()
            .outcome
            .is_success()
    );
}

#[test]
fn a_package_manager_install_records_how_to_hand_the_removal_back() {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![operation(&firefox, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![DetectionOutcome::Absent, present("130.0")]);
    let (driver, _) = winget_driver();

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    let record = run
        .report
        .receipt
        .entry(&app_id("firefox"))
        .unwrap()
        .uninstall
        .as_ref()
        .unwrap();
    assert_eq!(
        record.method,
        UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Example.firefox".to_owned(),
        }
    );
    assert_eq!(run.report.receipt.removable().count(), 1);
}

#[test]
fn the_registration_made_by_the_installer_becomes_the_uninstall_record() {
    let folder = TempDir::new().unwrap();
    let mut vendor = with_family(application("vendor-app", 50), InstallerFamily::Msi);
    vendor.name = "Vendor Application".to_owned();
    vendor.sources = vec![direct_source("https://example.com/setup.msi")];
    let catalog = catalog_of(vec![vendor.clone()]);
    let plan = plan_of(vec![operation(&vendor, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.register(registered("old", "Something Old", None));
    inventory.script("vendor-app", vec![DetectionOutcome::Absent, present("4.2")]);
    let (mut driver, _) = FakeDriver::new(&[SourceKind::Direct]);
    let during_install = inventory.clone();
    driver.react(move |_| {
        during_install.register(registered(
            "{11111111-2222-3333-4444-555555555555}",
            "Vendor Application 4.2",
            Some("{11111111-2222-3333-4444-555555555555}"),
        ));
    });
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("vendor-app"), Ok(artifact(&folder, true)));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());

    let record = run
        .report
        .receipt
        .entry(&app_id("vendor-app"))
        .unwrap()
        .uninstall
        .as_ref()
        .unwrap();
    assert_eq!(
        record.method,
        UninstallMethod::WindowsInstaller {
            product_code: "{11111111-2222-3333-4444-555555555555}".to_owned()
        }
    );
    assert_eq!(
        record.registered_as.as_deref(),
        Some("Vendor Application 4.2")
    );
}

/// Asks to stop once `after` operations have finished, counted from the progress events.
struct StopAfter<'a> {
    finished: &'a AtomicUsize,
    after: usize,
}

impl StopSignal for StopAfter<'_> {
    fn stop_requested(&self) -> bool {
        self.finished.load(Ordering::SeqCst) >= self.after
    }
}

/// Three applications, each absent then present, installed through one winget driver.
fn three_applications() -> (Catalog, Plan, FakeInventory) {
    let a = application("a-first", 10);
    let b = application("b-second", 20);
    let c = application("c-third", 30);
    let catalog = catalog_of(vec![a.clone(), b.clone(), c.clone()]);
    let plan = plan_of(vec![
        operation(&a, SourceKind::Winget),
        operation(&b, SourceKind::Winget),
        operation(&c, SourceKind::Winget),
    ]);
    let inventory = FakeInventory::new();
    inventory.script("a-first", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("b-second", vec![DetectionOutcome::Absent, present("2.0")]);
    inventory.script("c-third", vec![DetectionOutcome::Absent, present("3.0")]);
    (catalog, plan, inventory)
}

/// Runs `plan` with a signal that asks to stop once `after` operations have finished.
fn run_stopping_after(
    catalog: &Catalog,
    plan: &Plan,
    inventory: &FakeInventory,
    driver: FakeDriver,
    after: usize,
) -> Run {
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(catalog, inventory, &drivers, receipts.path(), options());
    let finished = AtomicUsize::new(0);
    let signal = StopAfter {
        finished: &finished,
        after,
    };
    let mut events = Vec::new();
    let report = executor
        .run(plan, DownloadSet::empty(), &signal, &mut |event| {
            if matches!(event, ProgressEvent::OperationFinished { .. }) {
                finished.fetch_add(1, Ordering::SeqCst);
            }
            events.push(event.clone());
        })
        .unwrap();
    Run {
        report,
        events,
        receipts,
    }
}

#[test]
fn a_stop_asked_for_ends_the_run_between_two_operations_and_saves_what_is_left() {
    let (catalog, plan, inventory) = three_applications();
    let (driver, log) = winget_driver();

    let run = run_stopping_after(&catalog, &plan, &inventory, driver, 1);

    assert_eq!(log.installs.borrow().as_slice(), ["a-first"]);
    assert_eq!(run.report.receipt.entries.len(), 1);
    assert!(run.report.receipt.entry(&app_id("a-first")).is_some());
    assert!(run.report.receipt.entry(&app_id("b-second")).is_none());
    assert!(run.report.receipt.finished_at.is_none());

    let state = run.report.resume.as_ref().unwrap();
    assert_eq!(state.plan_id, plan.id);
    assert_eq!(state.reason, ResumeReason::Interrupted);
    assert_eq!(state.completed, [app_id("a-first")]);
    assert_eq!(state.remaining, [app_id("b-second"), app_id("c-third")]);
    let path = run.report.resume_path.as_ref().unwrap();
    assert_eq!(&read_resume(path).unwrap(), state);

    let stops: Vec<_> = run
        .events
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::Stopped { reason, .. } => Some(reason.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(stops, [ResumeReason::Interrupted]);
    assert!(matches!(
        run.events.last(),
        Some(ProgressEvent::Finished { .. })
    ));
    let on_disk = read_receipt(&run.report.receipt_path).unwrap();
    assert_eq!(on_disk, run.report.receipt);
    assert!(on_disk.finished_at.is_none());
}

#[test]
fn a_signal_that_never_asks_changes_nothing() {
    let (catalog, plan, inventory) = three_applications();
    let (driver, log) = winget_driver();

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(
        log.installs.borrow().as_slice(),
        ["a-first", "b-second", "c-third"]
    );
    assert_eq!(run.report.receipt.entries.len(), 3);
    assert!(run.report.resume.is_none());
    assert!(run.report.resume_path.is_none());
    assert!(
        !run.events
            .iter()
            .any(|event| matches!(event, ProgressEvent::Stopped { .. }))
    );
}

#[test]
fn a_stop_asked_for_after_the_last_operation_is_a_completed_run() {
    let (catalog, plan, inventory) = three_applications();
    let (driver, log) = winget_driver();

    let run = run_stopping_after(&catalog, &plan, &inventory, driver, 3);

    assert_eq!(log.installs.borrow().len(), 3);
    assert_eq!(run.report.receipt.entries.len(), 3);
    assert!(run.report.resume.is_none());
    assert!(run.report.resume_path.is_none());
    assert!(run.report.receipt.finished_at.is_some());
    assert!(
        !run.events
            .iter()
            .any(|event| matches!(event, ProgressEvent::Stopped { .. }))
    );
}

#[test]
fn a_plan_of_mixed_kinds_is_refused_by_plan_kind_and_runs_nothing() {
    use winforge_core::plan::{OfferedUpdate, OperationKind};

    let firefox = application("firefox", 50);
    let vlc = application("vlc", 50);
    let catalog = catalog_of(vec![firefox.clone(), vlc.clone()]);
    let mut update = operation(&firefox, SourceKind::Winget);
    update.kind = OperationKind::Update;
    update.offered = Some(OfferedUpdate {
        installed: winforge_core::version::Version::parse("1.0"),
        available: winforge_core::version::Version::parse("2.0"),
    });
    // A mixed plan: the install is listed first and must not half-run.
    let plan = plan_of(vec![operation(&vlc, SourceKind::Winget), update]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("1.0")]);
    let (driver, log) = winget_driver();
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());
    let mut events = Vec::new();

    let result = executor.run(&plan, DownloadSet::empty(), &RunsToTheEnd, &mut |event| {
        events.push(event.clone());
    });

    assert!(matches!(
        result,
        Err(EngineError::MixedOperationKinds { app_id }) if app_id == self::app_id("firefox")
    ));
    assert!(log.installs.borrow().is_empty());
    assert!(events.is_empty());
    assert_eq!(inventory.evaluations_of("vlc"), 0);
    assert_eq!(inventory.evaluations_of("firefox"), 0);
}

/// An update operation for `application`, as `build_update_plan` would make it.
fn update_operation(application: &Application) -> winforge_core::plan::Operation {
    use winforge_core::plan::{OfferedUpdate, OperationKind};

    let mut update = operation(application, SourceKind::Winget);
    update.kind = OperationKind::Update;
    update.offered = Some(OfferedUpdate {
        installed: Version::parse("1.0"),
        available: Version::parse("2.0"),
    });
    update
}

fn no_version() -> DetectionOutcome {
    DetectionOutcome::Present { version: None }
}

/// Runs one update of `firefox`, detection answering `script` in turn, the driver answering
/// with `class` and `exit_code`.
fn run_update(script: Vec<DetectionOutcome>, class: ExitClass, exit_code: i32) -> UpdateRun {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![update_operation(&firefox)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", script);
    let (driver, log) = winget_driver();
    driver.reply("firefox", vec![Ok(report(exit_code, class))]);
    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );
    UpdateRun {
        run,
        log,
        inventory,
    }
}

struct UpdateRun {
    run: Run,
    log: std::rc::Rc<support::DriverLog>,
    inventory: FakeInventory,
}

impl UpdateRun {
    fn outcome(&self) -> &OperationOutcome {
        outcome_of(&self.run, "firefox")
    }

    fn polls(&self) -> usize {
        self.run
            .events
            .iter()
            .filter(|event| matches!(event, ProgressEvent::WaitingForDetection { .. }))
            .count()
    }
}

fn v(text: &str) -> Version {
    Version::parse(text)
}

#[test]
fn an_update_whose_reread_version_moved_is_updated_with_the_pair() {
    let update = run_update(vec![present("1.0"), present("2.0")], ExitClass::Reported, 0);

    assert_eq!(
        update.outcome(),
        &OperationOutcome::Updated {
            from: v("1.0"),
            to: v("2.0")
        }
    );
    assert_eq!(update.log.upgrades.borrow().as_slice(), ["firefox"]);
    assert!(update.log.installs.borrow().is_empty());
    let entry = update.run.report.receipt.entry(&app_id("firefox")).unwrap();
    assert_eq!(entry.kind, winforge_core::plan::OperationKind::Update);
    assert_eq!(entry.version_before, Some(v("1.0")));
    assert_eq!(entry.version_after, Some(v("2.0")));
    assert_eq!(entry.exit_code, Some(0));
    assert!(entry.uninstall.is_none(), "an update claims no ownership");
    assert_eq!(
        update.polls(),
        0,
        "it had already moved at the first re-read"
    );
}

#[test]
fn an_update_whose_driver_failed_is_failed_when_the_reread_does_not_show_it_moved() {
    let update = run_update(vec![present("1.0"), present("1.0")], ExitClass::Failed, -1);

    assert!(matches!(
        update.outcome(),
        OperationOutcome::Failed {
            class: ExitClass::Failed,
            exit_code: Some(-1),
            ..
        }
    ));
    assert_eq!(update.polls(), 0, "a failed driver is not waited for");
    assert_eq!(update.inventory.evaluations_of("firefox"), 2);
}

#[test]
fn a_driver_failure_with_a_newer_reread_is_still_updated() {
    // Detection is the authority: the user has the newer version, and the installer merely
    // returned badly.
    for class in [
        ExitClass::Failed,
        ExitClass::AlreadyRunning,
        ExitClass::UserCancelled,
        ExitClass::AnotherVersionPresent,
    ] {
        let update = run_update(vec![present("1.0"), present("2.0")], class, -1);
        assert_eq!(
            update.outcome(),
            &OperationOutcome::Updated {
                from: v("1.0"),
                to: v("2.0")
            },
            "{class:?}"
        );
        let entry = update.run.report.receipt.entry(&app_id("firefox")).unwrap();
        assert_eq!(
            entry.exit_code,
            Some(-1),
            "the driver's code stays on the receipt"
        );
    }
}

#[test]
fn an_update_with_a_pending_restart_takes_precedence_over_the_comparison() {
    let equal = run_update(
        vec![present("1.0"), present("1.0")],
        ExitClass::RebootRequired,
        1_641,
    );
    assert_eq!(
        equal.outcome(),
        &OperationOutcome::UpdatedPendingRestart {
            before: Some(v("1.0")),
            after: Some(v("1.0"))
        }
    );
    assert_eq!(
        equal.polls(),
        0,
        "the new version cannot appear before the restart"
    );
    assert!(equal.run.report.receipt.restart_pending());

    let unreadable = run_update(
        vec![no_version(), no_version()],
        ExitClass::RebootRequired,
        3_010,
    );
    assert_eq!(
        unreadable.outcome(),
        &OperationOutcome::UpdatedPendingRestart {
            before: None,
            after: None
        }
    );

    let missing_after = run_update(
        vec![present("1.0"), no_version()],
        ExitClass::RebootRequired,
        3_010,
    );
    assert_eq!(
        missing_after.outcome(),
        &OperationOutcome::UpdatedPendingRestart {
            before: Some(v("1.0")),
            after: None
        }
    );
}

#[test]
fn an_update_that_started_a_restart_stops_the_run_and_counts_as_done() {
    let update = run_update(
        vec![present("1.0"), present("1.0")],
        ExitClass::RebootInitiated,
        1_641,
    );

    assert!(update.outcome().is_success());
    let resume = update.run.report.resume.as_ref().expect("a resume state");
    assert!(resume.remaining.is_empty());
    assert_eq!(resume.kind, winforge_core::plan::OperationKind::Update);
}

#[test]
fn an_update_whose_version_went_backwards_is_reported_as_such() {
    let update = run_update(
        vec![present("2.0"), present("1.0")],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    assert_eq!(
        update.outcome(),
        &OperationOutcome::UpdateMovedBackwards {
            from: v("2.0"),
            to: v("1.0")
        }
    );
}

#[test]
fn an_update_whose_version_did_not_move_is_reported_as_such_and_waited_for_once() {
    let update = run_update(vec![present("1.0"), present("1.0")], ExitClass::Reported, 0);
    assert_eq!(
        update.outcome(),
        &OperationOutcome::UpdateDidNotMove {
            before: v("1.0"),
            after: v("1.0")
        }
    );
    assert!(update.outcome().is_failure());
    assert!(
        update.polls() > 0,
        "a success that did not move is given the window"
    );
}

#[test]
fn an_update_with_readings_that_cannot_be_compared_has_no_verdict() {
    let both = run_update(
        vec![present("1.0"), present("beta")],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    assert_eq!(
        both.outcome(),
        &OperationOutcome::UpdateUnverified {
            before: Some(v("1.0")),
            after: Some(v("beta")),
            blocker: None
        }
    );

    let unreadable_before = run_update(vec![no_version(), present("2.0")], ExitClass::Reported, 0);
    assert_eq!(
        unreadable_before.outcome(),
        &OperationOutcome::UpdateUnverified {
            before: None,
            after: Some(v("2.0")),
            blocker: None
        }
    );
    assert_eq!(
        unreadable_before.polls(),
        0,
        "nothing can be newer than a reading that cannot be ranked"
    );

    let none = run_update(
        vec![no_version(), no_version()],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    assert_eq!(
        none.outcome(),
        &OperationOutcome::UpdateUnverified {
            before: None,
            after: None,
            blocker: None
        }
    );
    assert!(!none.outcome().is_success() && !none.outcome().is_failure());
}

#[test]
fn an_update_whose_readings_are_numerically_equal_keeps_both_as_written() {
    // 3.0.20 and 3.0.20.0 rank equal, so this is a did-not-move, and a sentence that named
    // only the second reading would claim a reading the program did not make.
    let update = run_update(
        vec![present("3.0.20"), present("3.0.20.0")],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    assert_eq!(
        update.outcome(),
        &OperationOutcome::UpdateDidNotMove {
            before: v("3.0.20"),
            after: v("3.0.20.0")
        }
    );
}

#[test]
fn an_update_after_which_the_application_is_gone_is_a_failure_of_its_own() {
    for (class, code) in [
        (ExitClass::NoApplicableUpgrade, 0),
        (ExitClass::Reported, 0),
    ] {
        let update = run_update(vec![present("1.0"), DetectionOutcome::Absent], class, code);
        assert_eq!(
            update.outcome(),
            &OperationOutcome::UpdatedButNotDetected {
                before: Some(v("1.0"))
            },
            "{class:?}"
        );
        assert!(update.outcome().is_failure());
        assert!(!update.outcome().is_success());
        assert_eq!(update.run.report.receipt.failed(), 1);
    }

    let unreadable_before = run_update(
        vec![no_version(), DetectionOutcome::Absent],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    assert_eq!(
        unreadable_before.outcome(),
        &OperationOutcome::UpdatedButNotDetected { before: None }
    );
}

#[test]
fn a_reported_update_that_leaves_the_application_absent_is_polled_before_it_is_called_a_failure() {
    // The window exists because the new registration can lag winget's return, and an
    // application that is briefly absent is that lag as much as a version that is stale.
    let update = run_update(
        vec![present("1.0"), DetectionOutcome::Absent, present("2.0")],
        ExitClass::Reported,
        0,
    );
    assert_eq!(
        update.outcome(),
        &OperationOutcome::Updated {
            from: v("1.0"),
            to: v("2.0")
        }
    );
    assert_eq!(update.polls(), 1);
}

#[test]
fn an_update_afterwards_which_detection_could_not_look_at_names_the_blocker() {
    use winforge_core::detection::DetectionObstacle;

    let unsupported = run_update(
        vec![
            present("1.0"),
            DetectionOutcome::Unsupported {
                reason: DetectionObstacle::WindowsFeature,
            },
        ],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    let expected = DetectionOutcome::Unsupported {
        reason: DetectionObstacle::WindowsFeature,
    }
    .blocker()
    .unwrap();
    assert_eq!(
        unsupported.outcome(),
        &OperationOutcome::UpdateUnverified {
            before: Some(v("1.0")),
            after: None,
            blocker: Some(expected)
        }
    );
    assert!(!unsupported.outcome().is_success() && !unsupported.outcome().is_failure());

    let failed = run_update(
        vec![
            present("1.0"),
            DetectionOutcome::Failed {
                reason: DetectionFailure::Other {
                    detail: "access denied".to_owned(),
                },
            },
        ],
        ExitClass::NoApplicableUpgrade,
        0,
    );
    match failed.outcome() {
        OperationOutcome::UpdateUnverified {
            before,
            after: None,
            blocker: Some(blocker),
        } => {
            assert_eq!(before, &Some(v("1.0")));
            assert_eq!(
                blocker,
                &DetectionBlocker::Failed {
                    failure: DetectionFailure::Other {
                        detail: "access denied".to_owned(),
                    },
                }
            );
        }
        other => panic!("expected an unverified update naming the blocker, got {other:?}"),
    }
}

#[test]
fn a_driver_failure_still_wins_over_an_absent_reread() {
    // Step 3 of the verdict is untouched: a failed driver is Failed, not a missing application.
    let update = run_update(
        vec![present("1.0"), DetectionOutcome::Absent],
        ExitClass::Failed,
        -1,
    );
    assert!(matches!(
        update.outcome(),
        OperationOutcome::Failed {
            class: ExitClass::Failed,
            ..
        }
    ));
}

#[test]
fn a_pending_restart_still_wins_over_an_absent_reread() {
    let update = run_update(
        vec![present("1.0"), DetectionOutcome::Absent],
        ExitClass::RebootRequired,
        3_010,
    );
    assert_eq!(
        update.outcome(),
        &OperationOutcome::UpdatedPendingRestart {
            before: Some(v("1.0")),
            after: None
        }
    );
}

#[test]
fn winget_finding_nothing_applicable_never_overrules_a_newer_reread() {
    use winforge_core::install::{WINGET_NO_APPLICABLE_UPGRADE, WINGET_NO_INSTALLED_PACKAGE};

    for (class, code) in [
        (ExitClass::NoApplicableUpgrade, WINGET_NO_APPLICABLE_UPGRADE),
        (ExitClass::NoInstalledPackage, WINGET_NO_INSTALLED_PACKAGE),
    ] {
        let update = run_update(vec![present("1.0"), present("2.0")], class, code);
        assert_eq!(
            update.outcome(),
            &OperationOutcome::Updated {
                from: v("1.0"),
                to: v("2.0")
            }
        );
        let entry = update.run.report.receipt.entry(&app_id("firefox")).unwrap();
        assert_eq!(
            entry.exit_code,
            Some(code),
            "winget's code stays on the receipt"
        );
    }
}

#[test]
fn winget_finding_nothing_applicable_is_explained_when_the_version_did_not_move() {
    use winforge_core::install::WINGET_NO_APPLICABLE_UPGRADE;

    let update = run_update(
        vec![present("1.0"), present("1.0")],
        ExitClass::NoApplicableUpgrade,
        WINGET_NO_APPLICABLE_UPGRADE,
    );

    assert_eq!(
        update.outcome(),
        &OperationOutcome::UpdateDidNotMove {
            before: v("1.0"),
            after: v("1.0")
        }
    );
    let entry = update.run.report.receipt.entry(&app_id("firefox")).unwrap();
    assert_eq!(entry.exit_code, Some(WINGET_NO_APPLICABLE_UPGRADE));
    assert_eq!(update.polls(), 0, "only a reported success is waited for");
    assert!(update.run.events.iter().any(|event| matches!(
        event,
        ProgressEvent::Notice { message, .. } if message.contains("nothing applicable")
    )));
    let log = entry.log.as_ref().expect("the note is in the run log");
    let text = std::fs::read_to_string(update.run.receipts.path().join(log)).unwrap();
    assert!(text.contains("nothing applicable"), "{text}");
}

#[test]
fn an_update_of_an_application_that_is_absent_at_execution_time_is_refused() {
    let update = run_update(vec![DetectionOutcome::Absent], ExitClass::Reported, 0);

    match update.outcome() {
        OperationOutcome::Failed { detail, .. } => {
            assert!(detail.contains("is not detected as installed"), "{detail}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(update.log.upgrades.borrow().is_empty());
    assert!(update.log.installs.borrow().is_empty());
    assert_eq!(update.inventory.evaluations_of("firefox"), 1);
    let entry = update.run.report.receipt.entry(&app_id("firefox")).unwrap();
    assert_eq!(entry.exit_code, None);
}

#[test]
fn the_second_rail_does_not_call_a_refusal_to_look_an_absence() {
    use winforge_core::detection::DetectionObstacle;

    // `is_present` is false for this too, but detection did not say the application is not
    // there: it said it could not tell.
    let blocked = DetectionOutcome::Unsupported {
        reason: DetectionObstacle::WindowsFeature,
    };
    let named = blocked.blocker().unwrap().to_string();
    let update = run_update(vec![blocked], ExitClass::Reported, 0);

    match update.outcome() {
        OperationOutcome::Failed { detail, .. } => {
            assert!(
                detail.contains("could not determine whether"),
                "the sentence must say detection could not look: {detail}"
            );
            assert!(detail.contains(&named), "the blocker is named: {detail}");
            assert!(
                !detail.contains("is not detected as installed"),
                "a refusal to look is not an absence: {detail}"
            );
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(update.log.upgrades.borrow().is_empty());
    assert!(update.log.installs.borrow().is_empty());
}

#[test]
fn the_settle_window_polls_a_stale_reread_until_the_version_is_newer() {
    let update = run_update(
        vec![
            present("1.0"),
            present("1.0"),
            present("1.0"),
            present("2.0"),
        ],
        ExitClass::Reported,
        0,
    );

    assert_eq!(
        update.outcome(),
        &OperationOutcome::Updated {
            from: v("1.0"),
            to: v("2.0")
        }
    );
    assert_eq!(update.polls(), 2);
    assert_eq!(update.inventory.evaluations_of("firefox"), 4);
}

#[test]
fn an_update_the_driver_could_not_start_is_failed_and_not_waited_for() {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![update_operation(&firefox)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("1.0")]);
    let (driver, _log) = winget_driver();
    driver.reply(
        "firefox",
        vec![Err(EngineError::ToolMissing {
            tool: RequiredTool::Winget,
        })],
    );

    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert!(matches!(
        outcome_of(&run, "firefox"),
        OperationOutcome::Failed { .. }
    ));
    assert_eq!(inventory.evaluations_of("firefox"), 1);
}

#[test]
fn a_driver_that_cannot_update_refuses_instead_of_installing() {
    // Chocolatey stands for any driver that does not override `upgrade`: here a plain
    // trait object with only the required methods.
    struct InstallOnly;
    impl winforge_engine::drivers::InstallDriver for InstallOnly {
        fn handles(&self, source: SourceKind) -> bool {
            source == SourceKind::Winget
        }
        fn install(
            &self,
            _: &winforge_engine::drivers::InstallRequest<'_>,
        ) -> winforge_engine::error::Result<winforge_engine::drivers::DriverReport> {
            panic!("an update must never reach install");
        }
        fn uninstall(
            &self,
            _: &winforge_engine::drivers::UninstallRequest<'_>,
        ) -> winforge_engine::error::Result<winforge_engine::drivers::DriverReport> {
            unreachable!()
        }
    }

    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![update_operation(&firefox)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("1.0")]);
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(InstallOnly));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let report = executor
        .run(&plan, DownloadSet::empty(), &RunsToTheEnd, &mut |_| {})
        .unwrap();

    let entry = report.receipt.entry(&app_id("firefox")).unwrap();
    assert!(
        matches!(&entry.outcome, OperationOutcome::Failed { detail, .. } if detail.contains("cannot carry out an update"))
    );
}

#[test]
fn a_plan_of_updates_through_a_direct_source_is_refused_by_plan_kind() {
    use winforge_core::plan::{OfferedUpdate, OperationKind};

    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let mut update = operation(&firefox, SourceKind::Direct);
    update.kind = OperationKind::Update;
    update.offered = Some(OfferedUpdate {
        installed: winforge_core::version::Version::parse("1.0"),
        available: winforge_core::version::Version::parse("2.0"),
    });
    let plan = plan_of(vec![update]);
    let inventory = FakeInventory::new();
    let drivers = DriverSet::new();
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let result = executor.run(&plan, DownloadSet::empty(), &RunsToTheEnd, &mut |_| {});

    assert!(matches!(
        result,
        Err(EngineError::UpdateSourceNotWinget { app_id }) if app_id == self::app_id("firefox")
    ));
}

#[test]
fn a_failed_lookup_during_a_run_is_typed_by_the_inventory_that_reported_it() {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![update_operation(&firefox)]);
    let (driver, log) = winget_driver();
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(
        &catalog,
        &FailingInventory,
        &drivers,
        receipts.path(),
        options(),
    );

    let report = executor
        .run(&plan, DownloadSet::empty(), &RunsToTheEnd, &mut |_| {})
        .unwrap();

    let OperationOutcome::Failed { detail, .. } =
        &report.receipt.entry(&app_id("firefox")).unwrap().outcome
    else {
        panic!("expected the update to be refused");
    };
    assert!(
        detail.contains("the environment variable ProgramData is not set"),
        "the typed failure was lost: {detail}"
    );
    assert!(!detail.contains("the lookup broke"));
    assert!(log.installs.borrow().is_empty());
}

/// The typed cause of a failed outcome, failing the test when the outcome is anything else.
fn cause_of(outcome: &OperationOutcome) -> &FailureCause {
    match outcome {
        OperationOutcome::Failed { cause, .. } => cause,
        other => panic!("expected a failure with a typed cause, got {other:?}"),
    }
}

/// Runs one install of `tool` through winget, detection answering `script`, the driver
/// answering `reply`.
fn run_install(
    script: Vec<DetectionOutcome>,
    reply: winforge_engine::error::Result<winforge_engine::drivers::DriverReport>,
    options: ExecutorOptions,
) -> Run {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);
    let plan = plan_of(vec![operation(&tool, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("tool", script);
    let (driver, _) = winget_driver();
    driver.reply("tool", vec![reply]);
    execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options,
    )
}

#[test]
fn an_operation_for_an_application_the_catalog_lacks_fails_as_not_in_the_catalog() {
    let ghost = application("ghost", 50);
    let plan = plan_of(vec![operation(&ghost, SourceKind::Winget)]);
    let (driver, _) = winget_driver();

    let run = execute(
        &catalog_of(Vec::new()),
        &plan,
        &FakeInventory::new(),
        driver,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(
        cause_of(outcome_of(&run, "ghost")),
        &FailureCause::NotInCatalog
    );
}

#[test]
fn an_install_needing_elevation_fails_with_the_elevation_cause() {
    let mut standard = options();
    standard.elevated = false;
    let tool = application("tool", 10);
    let catalog = catalog_of(vec![tool.clone()]);
    let mut install = operation(&tool, SourceKind::Winget);
    install.requires_elevation = true;
    let inventory = FakeInventory::new();
    inventory.script("tool", vec![DetectionOutcome::Absent]);
    let (driver, log) = winget_driver();

    let run = execute(
        &catalog,
        &plan_of(vec![install]),
        &inventory,
        driver,
        DownloadSet::empty(),
        standard,
    );

    assert_eq!(
        cause_of(outcome_of(&run, "tool")),
        &FailureCause::ElevationRequired
    );
    assert!(log.installs.borrow().is_empty());
}

#[test]
fn an_update_of_an_application_that_needs_elevation_fails_with_the_elevation_cause() {
    let mut standard = options();
    standard.elevated = false;
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let mut update = update_operation(&firefox);
    update.requires_elevation = true;
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("1.0")]);
    let (driver, log) = winget_driver();

    let run = execute(
        &catalog,
        &plan_of(vec![update]),
        &inventory,
        driver,
        DownloadSet::empty(),
        standard,
    );

    assert_eq!(
        cause_of(outcome_of(&run, "firefox")),
        &FailureCause::ElevationRequired
    );
    assert!(log.upgrades.borrow().is_empty());
}

#[test]
fn a_source_with_no_driver_names_that_source_on_both_paths() {
    let tool = application("tool", 50);
    let catalog = catalog_of(vec![tool.clone()]);

    let inventory = FakeInventory::new();
    inventory.script("tool", vec![DetectionOutcome::Absent]);
    let (winget_only, _) = FakeDriver::new(&[SourceKind::Winget]);
    let install = execute(
        &catalog,
        &plan_of(vec![operation(&tool, SourceKind::Chocolatey)]),
        &inventory,
        winget_only,
        DownloadSet::empty(),
        options(),
    );
    assert_eq!(
        cause_of(outcome_of(&install, "tool")),
        &FailureCause::SourceNotSupported {
            source: SourceKind::Chocolatey
        }
    );

    let inventory = FakeInventory::new();
    inventory.script("tool", vec![present("1.0")]);
    let (chocolatey_only, _) = FakeDriver::new(&[SourceKind::Chocolatey]);
    let update = execute(
        &catalog,
        &plan_of(vec![update_operation(&tool)]),
        &inventory,
        chocolatey_only,
        DownloadSet::empty(),
        options(),
    );
    assert_eq!(
        cause_of(outcome_of(&update, "tool")),
        &FailureCause::SourceNotSupported {
            source: SourceKind::Winget
        }
    );
}

#[test]
fn a_refused_download_is_a_failure_to_obtain_the_installer_with_the_verdict() {
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let mut downloads = DownloadSet::empty();
    downloads.insert(
        app_id("squirrel-app"),
        Err(EngineError::DigestMismatch {
            url: "https://example.com/setup.exe".to_owned(),
            expected: Sha256Digest::from_bytes([1; 32]),
            actual: Sha256Digest::from_bytes([2; 32]),
        }),
    );
    let (direct, _) = FakeDriver::new(&[SourceKind::Direct]);

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        direct,
        downloads,
        options(),
    );

    assert_eq!(
        cause_of(outcome_of(&run, "squirrel-app")),
        &FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::DigestMismatch
        }
    );
}

#[test]
fn a_direct_operation_with_no_download_at_all_is_not_downloaded() {
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let (direct, _) = FakeDriver::new(&[SourceKind::Direct]);

    let run = execute(
        &catalog,
        &plan,
        &FakeInventory::new(),
        direct,
        DownloadSet::empty(),
        options(),
    );

    assert_eq!(
        cause_of(outcome_of(&run, "squirrel-app")),
        &FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::NotDownloaded
        }
    );
}

#[test]
fn a_driver_that_could_not_start_its_program_carries_what_the_system_said() {
    let missing = run_install(
        vec![DetectionOutcome::Absent],
        Err(EngineError::ToolMissing {
            tool: RequiredTool::Winget,
        }),
        options(),
    );
    assert_eq!(
        cause_of(outcome_of(&missing, "tool")),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::CouldNotStart {
                failure: IoFailureKind::NotFound
            }
        }
    );

    let words = "the system's own words";
    let other = run_install(
        vec![DetectionOutcome::Absent],
        Err(EngineError::Spawn {
            program: "winget".to_owned(),
            source: std::io::Error::other(words),
        }),
        options(),
    );
    assert_eq!(
        cause_of(outcome_of(&other, "tool")),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::CouldNotStart {
                failure: IoFailureKind::Other {
                    detail: words.to_owned()
                }
            }
        }
    );
}

#[test]
fn a_program_stopped_for_running_too_long_carries_the_limit() {
    let run = run_install(
        vec![DetectionOutcome::Absent],
        Err(EngineError::Timeout {
            program: "winget".to_owned(),
            seconds: 1800,
        }),
        options(),
    );

    assert_eq!(
        cause_of(outcome_of(&run, "tool")),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::TimedOut { seconds: 1800 }
        }
    );
}

#[test]
fn a_driver_that_cannot_update_is_a_start_refusal_that_says_so() {
    struct InstallOnly;
    impl winforge_engine::drivers::InstallDriver for InstallOnly {
        fn handles(&self, source: SourceKind) -> bool {
            source == SourceKind::Winget
        }
        fn install(
            &self,
            _: &winforge_engine::drivers::InstallRequest<'_>,
        ) -> winforge_engine::error::Result<winforge_engine::drivers::DriverReport> {
            panic!("an update must never reach install");
        }
        fn uninstall(
            &self,
            _: &winforge_engine::drivers::UninstallRequest<'_>,
        ) -> winforge_engine::error::Result<winforge_engine::drivers::DriverReport> {
            unreachable!()
        }
    }
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("1.0")]);
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(InstallOnly));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let report = executor
        .run(
            &plan_of(vec![update_operation(&firefox)]),
            DownloadSet::empty(),
            &RunsToTheEnd,
            &mut |_| {},
        )
        .unwrap();

    assert_eq!(
        cause_of(&report.receipt.entry(&app_id("firefox")).unwrap().outcome),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::UpdateNotSupported
        }
    );
}

#[test]
fn a_failed_install_that_detection_could_not_check_carries_the_blocker_not_an_absence() {
    use winforge_core::detection::DetectionObstacle;

    let unsupported = DetectionOutcome::Unsupported {
        reason: DetectionObstacle::WindowsFeature,
    };
    let blocker = unsupported.blocker().unwrap();
    let run = run_install(
        vec![DetectionOutcome::Absent, unsupported],
        Ok(report(1603, ExitClass::Failed)),
        options(),
    );

    assert_eq!(
        cause_of(outcome_of(&run, "tool")),
        &FailureCause::ProgramFailed {
            what_ran: WhatRan::DownloadedInstaller,
            after: PostRunDetection::Inconclusive { blocker },
        }
    );
}

#[test]
fn a_failed_update_keeps_both_readings_in_its_cause_even_when_one_is_missing() {
    let both = run_update(vec![present("1.0"), present("1.0")], ExitClass::Failed, -1);
    assert_eq!(
        cause_of(both.outcome()),
        &FailureCause::ProgramFailed {
            what_ran: WhatRan::DownloadedInstaller,
            after: PostRunDetection::VersionsRead {
                before: Some(v("1.0")),
                after: Some(v("1.0")),
            },
        }
    );

    let gone = run_update(
        vec![present("1.0"), DetectionOutcome::Absent],
        ExitClass::Failed,
        -1,
    );
    assert_eq!(
        cause_of(gone.outcome()),
        &FailureCause::ProgramFailed {
            what_ran: WhatRan::DownloadedInstaller,
            after: PostRunDetection::VersionsRead {
                before: Some(v("1.0")),
                after: None,
            },
        }
    );
}

#[test]
fn an_update_refused_for_want_of_a_conclusive_absence_says_which_of_the_two_it_was() {
    use winforge_core::detection::DetectionObstacle;

    let absent = run_update(vec![DetectionOutcome::Absent], ExitClass::Reported, 0);
    assert_eq!(cause_of(absent.outcome()), &FailureCause::NotInstalled);

    let unsupported = DetectionOutcome::Unsupported {
        reason: DetectionObstacle::WindowsFeature,
    };
    let blocker = unsupported.blocker().unwrap();
    let undecided = run_update(vec![unsupported], ExitClass::Reported, 0);
    assert_eq!(
        cause_of(undecided.outcome()),
        &FailureCause::DetectionInconclusive { blocker }
    );
}

#[test]
fn the_typed_cause_survives_the_receipt_on_disk() {
    let run = run_install(
        vec![DetectionOutcome::Absent],
        Err(EngineError::Timeout {
            program: "winget".to_owned(),
            seconds: 5,
        }),
        options(),
    );

    let written = read_receipt(&run.report.receipt_path).unwrap();

    assert_eq!(
        cause_of(&written.entry(&app_id("tool")).unwrap().outcome),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::TimedOut { seconds: 5 }
        }
    );
}

/// Runs one install of `firefox`, detection answering `script` in turn.
fn run_install_detecting(script: Vec<DetectionOutcome>) -> UpdateRun {
    let firefox = application("firefox", 50);
    let catalog = catalog_of(vec![firefox.clone()]);
    let plan = plan_of(vec![operation(&firefox, SourceKind::Winget)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", script);
    let (driver, log) = winget_driver();
    let run = execute(
        &catalog,
        &plan,
        &inventory,
        driver,
        DownloadSet::empty(),
        options(),
    );
    UpdateRun {
        run,
        log,
        inventory,
    }
}

fn assert_install_refused_as_inconclusive(install: &UpdateRun, expected: &DetectionBlocker) {
    match install.outcome() {
        OperationOutcome::Failed { detail, cause, .. } => {
            assert_eq!(
                cause,
                &FailureCause::DetectionInconclusive {
                    blocker: expected.clone()
                }
            );
            assert!(detail.contains("could not determine whether"), "{detail}");
            assert!(!detail.contains("  "), "no run of spaces: {detail}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(install.log.installs.borrow().is_empty());
    assert!(install.log.upgrades.borrow().is_empty());
    assert_eq!(install.inventory.evaluations_of("firefox"), 1);
}

#[test]
fn an_install_whose_detection_cannot_read_a_path_is_refused_and_runs_nothing() {
    let blocked = DetectionOutcome::Failed {
        reason: DetectionFailure::PathUnreadable {
            path: r"C:\Program Files\Firefox".to_owned(),
            detail: "access is denied".to_owned(),
        },
    };
    let named = blocked.blocker().unwrap();
    let install = run_install_detecting(vec![blocked]);

    assert_install_refused_as_inconclusive(&install, &named);
}

#[test]
fn an_install_whose_detection_is_unsupported_is_refused_and_runs_nothing() {
    use winforge_core::detection::DetectionObstacle;

    let blocked = DetectionOutcome::Unsupported {
        reason: DetectionObstacle::WindowsFeature,
    };
    let named = blocked.blocker().unwrap();
    let install = run_install_detecting(vec![blocked]);

    assert_install_refused_as_inconclusive(&install, &named);
}

#[test]
fn an_installer_modified_after_it_was_downloaded_is_refused_and_not_spawned() {
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "squirrel-app",
        vec![DetectionOutcome::Absent, present("1.0")],
    );
    let (driver, log) = FakeDriver::new(&[SourceKind::Direct]);
    let folder = TempDir::new().unwrap();
    let saved = artifact(&folder, true);
    std::fs::write(&saved.path, b"MZ swapped after the check").unwrap();
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(saved));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());

    match outcome_of(&run, "squirrel-app") {
        OperationOutcome::Failed { cause, detail, .. } => {
            assert_eq!(
                cause,
                &FailureCause::InstallerNotObtained {
                    refusal: AcquisitionRefusal::DigestMismatch
                }
            );
            assert!(detail.contains("changed after it was saved"), "{detail}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(log.installs.borrow().is_empty());
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    assert_eq!(entry.artifact_sha256, None);
    let text =
        std::fs::read_to_string(run.receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    assert!(text.contains("changed after it was saved"), "{text}");
    assert!(!text.contains("matches the catalog"), "{text}");
}

#[test]
fn an_installer_deleted_after_it_was_downloaded_is_refused_and_not_spawned() {
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "squirrel-app",
        vec![DetectionOutcome::Absent, present("1.0")],
    );
    let (driver, log) = FakeDriver::new(&[SourceKind::Direct]);
    let folder = TempDir::new().unwrap();
    let saved = artifact(&folder, true);
    std::fs::remove_file(&saved.path).unwrap();
    let unreadable = format!("cannot read {}", saved.path.display());
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(saved));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());

    match outcome_of(&run, "squirrel-app") {
        OperationOutcome::Failed { cause, .. } => assert_eq!(
            cause,
            &FailureCause::DriverCouldNotStart {
                refusal: StartRefusal::CouldNotStart {
                    failure: IoFailureKind::NotFound
                }
            }
        ),
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(log.installs.borrow().is_empty());
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    let text =
        std::fs::read_to_string(run.receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    assert!(text.contains(&unreadable), "{text}");
    assert!(!text.contains("matches the catalog"), "{text}");
    assert_eq!(entry.artifact_sha256, None);
}

#[cfg(windows)]
#[test]
fn an_installer_held_without_sharing_when_its_turn_comes_is_not_spawned() {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;

    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "squirrel-app",
        vec![DetectionOutcome::Absent, present("1.0")],
    );
    let (driver, log) = FakeDriver::new(&[SourceKind::Direct]);
    let folder = TempDir::new().unwrap();
    let mut saved = artifact(&folder, true);
    saved.path = folder.path().join("held.exe");
    // Created by the holder itself: a scanner may still hold a file that was written, closed
    // and opened again.
    let mut holder = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&saved.path)
        .unwrap();
    holder.write_all(INSTALLER_BYTES).unwrap();
    let unreadable = format!("cannot read {}", saved.path.display());
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(saved));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());

    // The class only: a sharing violation has no kind of its own, and its words are those of
    // the system, in its language.
    let cause = cause_of(outcome_of(&run, "squirrel-app"));
    assert!(
        matches!(
            cause,
            FailureCause::DriverCouldNotStart {
                refusal: StartRefusal::CouldNotStart { .. }
            }
        ),
        "{cause:?}"
    );
    assert!(log.installs.borrow().is_empty());
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    let text =
        std::fs::read_to_string(run.receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    assert!(text.contains(&unreadable), "{text}");
}

/// What happens to the saved installer while the first attempt runs.
#[derive(Clone, Copy)]
enum Swap {
    Keep,
    Overwrite,
    Delete,
}

/// A direct installer whose first answer is "another transaction is in progress", then
/// success, with `swap` run by the driver on its first call only. Also returns how many times
/// the installer was run and where it was saved.
fn retried_direct_run(swap: Swap) -> (Run, usize, PathBuf) {
    let folder = TempDir::new().unwrap();
    let mut vendor = with_family(application("vendor-app", 50), InstallerFamily::Msi);
    vendor.sources = vec![direct_source("https://example.com/setup.msi")];
    let catalog = catalog_of(vec![vendor.clone()]);
    let plan = plan_of(vec![operation(&vendor, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    inventory.script("vendor-app", vec![DetectionOutcome::Absent, present("1.0")]);
    let (mut driver, log) = FakeDriver::new(&[SourceKind::Direct]);
    driver.reply(
        "vendor-app",
        vec![
            Ok(report(1618, ExitClass::AlreadyRunning)),
            Ok(report(0, ExitClass::Reported)),
        ],
    );
    let calls = std::cell::Cell::new(0_usize);
    driver.react(move |request| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            match swap {
                Swap::Overwrite => {
                    std::fs::write(request.artifact.unwrap(), b"MZ another installer").unwrap();
                }
                Swap::Delete => std::fs::remove_file(request.artifact.unwrap()).unwrap(),
                Swap::Keep => {}
            }
        }
    });
    let saved = artifact(&folder, true);
    let path = saved.path.clone();
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("vendor-app"), Ok(saved));

    let run = execute(&catalog, &plan, &inventory, driver, downloads, options());
    let installs = log.installs.borrow().len();
    (run, installs, path)
}

#[test]
fn an_installer_changed_between_two_attempts_is_not_run_again() {
    let (run, installs, _) = retried_direct_run(Swap::Overwrite);

    assert_eq!(installs, 1);
    let retries = run
        .events
        .iter()
        .filter(|event| matches!(event, ProgressEvent::Retrying { .. }))
        .count();
    assert_eq!(retries, 1);
    assert_eq!(
        cause_of(outcome_of(&run, "vendor-app")),
        &FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::DigestMismatch
        }
    );
    let entry = run.report.receipt.entry(&app_id("vendor-app")).unwrap();
    let log =
        std::fs::read_to_string(run.receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    assert!(log.contains("changed after it was saved"), "{log}");
    assert_eq!(
        entry.artifact_sha256.as_deref(),
        Some(installer_digest().to_string().as_str()),
        "the first attempt ran that file"
    );
}

#[test]
fn an_installer_deleted_between_two_attempts_is_a_program_that_could_not_start() {
    let (run, installs, path) = retried_direct_run(Swap::Delete);

    assert_eq!(installs, 1);
    assert_eq!(
        cause_of(outcome_of(&run, "vendor-app")),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::CouldNotStart {
                failure: IoFailureKind::NotFound
            }
        }
    );
    let entry = run.report.receipt.entry(&app_id("vendor-app")).unwrap();
    let log =
        std::fs::read_to_string(run.receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    let unreadable = format!("cannot read {}", path.display());
    assert!(log.contains(&unreadable), "{log}");
    assert_eq!(
        entry.artifact_sha256.as_deref(),
        Some(installer_digest().to_string().as_str()),
        "the first attempt ran that file"
    );
}

#[test]
fn an_installer_that_cannot_be_read_when_its_turn_comes_is_a_program_that_could_not_start() {
    use winforge_engine::drivers::{
        ArtifactDriver, DriverReport, InstallDriver, InstallRequest, UninstallRequest,
    };

    /// The real artifact driver, its installer gone between the last digest check and its
    /// own look at the file.
    struct VanishingInstaller;
    impl InstallDriver for VanishingInstaller {
        fn handles(&self, source: SourceKind) -> bool {
            ArtifactDriver.handles(source)
        }
        fn install(
            &self,
            request: &InstallRequest<'_>,
        ) -> winforge_engine::error::Result<DriverReport> {
            std::fs::remove_file(request.artifact.unwrap()).unwrap();
            ArtifactDriver.install(request)
        }
        fn uninstall(
            &self,
            _: &UninstallRequest<'_>,
        ) -> winforge_engine::error::Result<DriverReport> {
            unreachable!()
        }
    }
    let squirrel = detaching_application();
    let catalog = catalog_of(vec![squirrel.clone()]);
    let plan = plan_of(vec![operation(&squirrel, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    let folder = TempDir::new().unwrap();
    let saved = artifact(&folder, true);
    let unreadable = format!("# cannot read {}", saved.path.display());
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(saved));
    let mut drivers = DriverSet::new();
    drivers.push(Box::new(VanishingInstaller));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let report = executor
        .run(&plan, downloads, &RunsToTheEnd, &mut |_| {})
        .unwrap();

    let entry = report.receipt.entry(&app_id("squirrel-app")).unwrap();
    assert_eq!(
        cause_of(&entry.outcome),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::CouldNotStart {
                failure: IoFailureKind::NotFound
            }
        }
    );
    let log = std::fs::read_to_string(receipts.path().join(entry.log.as_ref().unwrap())).unwrap();
    let matched = log
        .find("matches the catalog")
        .expect("the download is noted");
    let refused = log.find(&unreadable).expect("the refusal is noted");
    assert!(matched < refused, "{log}");
}

#[test]
fn an_unchanged_installer_is_retried_after_1618() {
    let (run, installs, _) = retried_direct_run(Swap::Keep);

    assert_eq!(installs, 2);
    assert!(matches!(
        outcome_of(&run, "vendor-app"),
        OperationOutcome::Installed { .. }
    ));
}

#[test]
fn run_onto_keeps_the_entries_it_was_given_in_every_write() {
    let a = application("a", 10);
    let b = application("b", 20);
    let c = application("c", 30);
    let catalog = catalog_of(vec![a.clone(), b.clone(), c.clone()]);
    let inventory = FakeInventory::new();
    inventory.script("a", vec![DetectionOutcome::Absent, present("1.0")]);
    inventory.script("b", vec![DetectionOutcome::Absent, present("2.0")]);
    inventory.script("c", vec![DetectionOutcome::Absent, present("3.0")]);
    let (driver, _) = winget_driver();
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let receipts = TempDir::new().unwrap();
    let executor = Executor::new(&catalog, &inventory, &drivers, receipts.path(), options());

    let first = executor
        .run(
            &plan_of(vec![operation(&a, SourceKind::Winget)]),
            DownloadSet::empty(),
            &RunsToTheEnd,
            &mut |_| {},
        )
        .unwrap();
    let so_far = first.receipt;
    let started_at = so_far.started_at;
    let second_plan = plan_of(vec![
        operation(&b, SourceKind::Winget),
        operation(&c, SourceKind::Winget),
    ]);
    let path = winforge_engine::receipts::receipt_path(receipts.path(), &second_plan.id).unwrap();
    let seen = std::cell::RefCell::new(Vec::new());

    let report = executor
        .run_onto(
            &second_plan,
            so_far,
            DownloadSet::empty(),
            &RunsToTheEnd,
            &mut |event| match event {
                ProgressEvent::OperationStarted { index: 1, .. }
                | ProgressEvent::Finished { .. } => {
                    seen.borrow_mut().push(read_receipt(&path).unwrap());
                }
                _ => {}
            },
        )
        .unwrap();

    let seen = seen.into_inner();
    assert_eq!(seen.len(), 2);
    let ids = |receipt: &winforge_core::receipt::Receipt| -> Vec<String> {
        receipt
            .entries
            .iter()
            .map(|entry| entry.app_id.to_string())
            .collect()
    };
    assert_eq!(ids(&seen[0]), ["a", "b"], "between the two operations");
    assert_eq!(ids(&seen[1]), ["a", "b", "c"], "at the end");
    for on_disk in &seen {
        assert_eq!(on_disk.started_at, started_at);
        assert_eq!(on_disk.plan_id, second_plan.id);
    }
    assert_eq!(report.receipt.entries.len(), 3);
    assert_eq!(report.receipt.started_at, started_at);
}
