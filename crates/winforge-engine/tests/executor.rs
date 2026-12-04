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
use winforge_core::detection::{DetectionOutcome, UninstallMethod};
use winforge_core::install::{ExitClass, InstallerFamily};
use winforge_core::plan::{OperationOutcome, Plan, ResumeReason};
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_engine::download::{DownloadSet, DownloadedArtifact};
use winforge_engine::drivers::DriverSet;
use winforge_engine::error::EngineError;
use winforge_engine::executor::{Executor, ExecutorOptions, ProgressEvent, RunReport};
use winforge_engine::receipts::{read_receipt, read_resume};
use winforge_engine::stop::{RunsToTheEnd, StopSignal};
use winforge_engine::verify::ContentKind;

use support::{
    FakeDriver, FakeInventory, app_id, application, boxed, direct_source, operation, plan_of,
    present, registered, report, with_family,
};

fn options() -> ExecutorOptions {
    ExecutorOptions {
        elevated: true,
        install_timeout: Duration::from_secs(1),
        detection_timeout: Duration::from_millis(500),
        detection_interval: Duration::from_millis(1),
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

fn artifact(verified: bool) -> DownloadedArtifact {
    DownloadedArtifact {
        path: PathBuf::from("setup.exe"),
        sha256: Sha256Digest::from_bytes([7; 32]),
        bytes: 1024,
        digest_verified: verified,
        final_url: "https://example.com/setup.exe".to_owned(),
        kind: ContentKind::PortableExecutable,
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
        } => {
            assert_eq!(*class, ExitClass::Failed);
            assert_eq!(*exit_code, Some(1603));
            assert!(detail.contains("not found afterwards"), "{detail}");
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

fn direct_downloads(verified: bool) -> DownloadSet {
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("squirrel-app"), Ok(artifact(verified)));
    downloads
}

#[test]
fn a_detaching_family_is_found_on_the_second_poll() {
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
        direct_downloads(true),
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
        direct_downloads(true),
        quick,
    );

    assert_eq!(
        outcome_of(&run, "squirrel-app"),
        &OperationOutcome::ReportedButNotDetected { exit_code: 0 }
    );
}

#[test]
fn a_family_that_does_not_detach_is_not_waited_for() {
    let mut msi = with_family(application("msi-app", 50), InstallerFamily::Msi);
    msi.sources = vec![direct_source("https://example.com/setup.msi")];
    let catalog = catalog_of(vec![msi.clone()]);
    let plan = plan_of(vec![operation(&msi, SourceKind::Direct)]);
    let inventory = FakeInventory::new();
    let (driver, _) = FakeDriver::new(&[SourceKind::Direct]);
    let mut downloads = DownloadSet::empty();
    downloads.insert(app_id("msi-app"), Ok(artifact(true)));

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
        direct_downloads(false),
        options(),
    );

    assert!(run.events.iter().any(|event| matches!(
        event,
        ProgressEvent::Notice { message, .. } if message.contains("unverified")
    )));
    let entry = run.report.receipt.entry(&app_id("squirrel-app")).unwrap();
    assert_eq!(
        entry.artifact_sha256,
        Some(artifact(false).sha256.to_string())
    );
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
        vec![Err(EngineError::ToolMissing { tool: "winget" })],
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
            detail: "the URL served a web page instead of an installer".to_owned(),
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
    downloads.insert(app_id("vendor-app"), Ok(artifact(true)));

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
    assert!(run.report.receipt.finished_at.is_some());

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
    assert!(on_disk.finished_at.is_some());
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
fn a_plan_holding_an_update_is_refused_whole_and_runs_nothing() {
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
        Err(EngineError::OperationNotImplemented { app_id }) if app_id == self::app_id("firefox")
    ));
    assert!(log.installs.borrow().is_empty());
    assert!(events.is_empty());
    assert_eq!(inventory.evaluations_of("vlc"), 0);
    assert_eq!(inventory.evaluations_of("firefox"), 0);
}
