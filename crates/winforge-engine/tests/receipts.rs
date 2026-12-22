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

//! Receipts on disk, and removal that runs only what is provably silent.

mod support;

use std::time::Duration;

use winforge_core::detection::{
    InstallScope, InstalledPackage, RegistryView, RemovalBlocker, UninstallMethod,
};
use winforge_core::install::{ExitClass, classify_winget_exit_code};
use winforge_core::plan::{OperationOutcome, PlanId, WhatRan};
use winforge_core::receipt::{
    RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord,
};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;
use winforge_engine::drivers::{DriverReport, DriverSet};
use winforge_engine::receipts::{
    RemovalOutcome, mark_removed, read_receipt, receipt_path, remove_approved, remove_entry,
    write_receipt,
};
use winforge_engine::removal::{RemovalRun, assess_removal};

use support::{FakeDriver, FakeInventory, app_id, boxed};

const TIMEOUT: Duration = Duration::from_secs(1);

fn ts(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

fn entry(id: &str, outcome: OperationOutcome, method: Option<UninstallMethod>) -> ReceiptEntry {
    ReceiptEntry {
        kind: winforge_core::plan::OperationKind::Install,
        app_id: app_id(id),
        app_name: id.to_owned(),
        source: SourceKind::Direct,
        source_identifier: "https://example.com/setup.exe".to_owned(),
        started_at: ts("2026-12-02T21:00:00Z"),
        duration_ms: 1500,
        version_before: None,
        version_after: Some(Version::parse("1.2.3")),
        exit_code: Some(0),
        outcome,
        uninstall: method.map(|method| UninstallRecord {
            method,
            registered_as: Some(id.to_owned()),
            uninstall_string: Some("unins000.exe".to_owned()),
            scope: None,
            install_location: None,
            registry_key: None,
            registry_view: None,
            registration: RegistrationSeen::NotKnown,
            upgrade_code: None,
        }),
        log: Some(format!("logs/20261202T210000Z/{id}.log")),
        artifact_sha256: None,
        digest_verified: false,
        removed_at: None,
    }
}

/// A run whose question was answered, elevated or not.
fn run(elevated: bool) -> RemovalRun {
    RemovalRun {
        elevated,
        confirmed: true,
    }
}

/// An inventory that lists one registration publishing what `entry` records, in the scope
/// the record names, or in `scope` when it names none.
fn listing(entry: &ReceiptEntry, scope: InstallScope) -> FakeInventory {
    let record = entry.uninstall.as_ref().unwrap();
    let mut package = support::registered("tool", "tool", None);
    package.scope = record.scope.unwrap_or(scope);
    match &record.method {
        UninstallMethod::WindowsInstaller { product_code } => {
            package.key.clone_from(product_code);
            package.msi_product_code = Some(product_code.clone());
        }
        UninstallMethod::QuietCommand { command } => {
            package.quiet_uninstall_string = Some(command.clone());
        }
        other => panic!("no registration publishes {other:?}"),
    }
    let inventory = FakeInventory::new();
    inventory.register(package);
    inventory
}

fn installed() -> OperationOutcome {
    OperationOutcome::Installed { version: None }
}

fn receipt_of(entries: Vec<ReceiptEntry>) -> Receipt {
    Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_text("20261202T210000Z"),
        started_at: ts("2026-12-02T21:00:00Z"),
        finished_at: Some(ts("2026-12-02T21:05:00Z")),
        entries,
    }
}

#[test]
fn a_receipt_survives_a_round_trip_through_json_on_disk() {
    let receipt = receipt_of(vec![
        entry(
            "firefox",
            installed(),
            Some(UninstallMethod::WindowsInstaller {
                product_code: "{AAAAAAAA-0000-0000-0000-000000000001}".to_owned(),
            }),
        ),
        entry(
            "vlc",
            OperationOutcome::ReportedButNotDetected { exit_code: 0 },
            None,
        ),
    ]);
    let folder = tempfile::tempdir().unwrap();

    let path = write_receipt(&folder.path().join("receipts"), &receipt).unwrap();

    assert_eq!(
        path,
        receipt_path(&folder.path().join("receipts"), &receipt.plan_id).unwrap()
    );
    assert_eq!(path.file_name().unwrap(), "20261202T210000Z.json");
    assert_eq!(read_receipt(&path).unwrap(), receipt);
}

#[test]
fn writing_a_receipt_again_replaces_it_and_leaves_no_temporary_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut receipt = receipt_of(vec![entry("firefox", installed(), None)]);
    write_receipt(folder.path(), &receipt).unwrap();
    receipt.entries.push(entry("vlc", installed(), None));

    let path = write_receipt(folder.path(), &receipt).unwrap();

    assert_eq!(read_receipt(&path).unwrap().entries.len(), 2);
    let files: Vec<_> = std::fs::read_dir(folder.path()).unwrap().collect();
    assert_eq!(files.len(), 1);
}

#[test]
fn a_file_that_is_not_a_receipt_is_an_error_not_a_panic() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bad.json");
    std::fs::write(&path, "{ not json").unwrap();

    assert!(read_receipt(&path).is_err());
}

#[test]
fn only_entries_with_an_unattended_method_come_back_as_removable() {
    let quiet = entry(
        "quiet",
        installed(),
        Some(UninstallMethod::QuietCommand {
            command: "unins000.exe /VERYSILENT".to_owned(),
        }),
    );
    let windowed = entry(
        "windowed",
        installed(),
        Some(UninstallMethod::Manual {
            command: "unins000.exe".to_owned(),
        }),
    );
    let nothing = entry("nothing", installed(), Some(UninstallMethod::None));
    let manager = entry(
        "manager",
        installed(),
        Some(UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Example.manager".to_owned(),
        }),
    );
    let folder = tempfile::tempdir().unwrap();
    let written = write_receipt(
        folder.path(),
        &receipt_of(vec![quiet, windowed, nothing, manager]),
    )
    .unwrap();

    let receipt = read_receipt(&written).unwrap();

    let removable: Vec<&str> = receipt.removable().map(|e| e.app_id.as_str()).collect();
    assert_eq!(removable, ["quiet", "manager"]);
    let by_hand: Vec<&str> = receipt
        .removable_by_hand()
        .map(|e| e.app_id.as_str())
        .collect();
    assert_eq!(by_hand, ["windowed", "nothing"]);
}

#[test]
fn a_windowed_uninstaller_is_handed_to_the_user_and_never_run() {
    let windowed = entry(
        "windowed",
        installed(),
        Some(UninstallMethod::Manual {
            command: "\"C:\\Tool\\unins000.exe\"".to_owned(),
        }),
    );

    let outcome = remove_entry(
        &windowed,
        &FakeInventory::new(),
        &DriverSet::new(),
        TIMEOUT,
        run(true),
    );

    match outcome {
        RemovalOutcome::ShowToUser { command, blocker } => {
            assert_eq!(command.as_deref(), Some("\"C:\\Tool\\unins000.exe\""));
            assert_eq!(blocker, RemovalBlocker::PublishesNoQuietCommand);
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

#[test]
fn an_application_with_no_recorded_method_is_not_removed() {
    let none = entry("none", installed(), Some(UninstallMethod::None));
    let unknown = entry("unknown", installed(), None);

    assert!(matches!(
        remove_entry(
            &none,
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::PublishesNoMethod
        }
    ));
    assert!(matches!(
        remove_entry(
            &unknown,
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::MethodNotRecorded
        }
    ));
}

#[test]
fn an_update_entry_is_never_removed_even_with_a_method_on_it() {
    let mut update = entry(
        "updated",
        OperationOutcome::Updated {
            from: winforge_core::version::Version::parse("1.0"),
            to: winforge_core::version::Version::parse("2.0"),
        },
        Some(UninstallMethod::QuietCommand {
            command: "unins000.exe /SILENT".to_owned(),
        }),
    );
    update.kind = winforge_core::plan::OperationKind::Update;

    assert!(matches!(
        remove_entry(
            &update,
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::NotInstalledByThisRun
        }
    ));
}

#[test]
fn an_entry_that_was_not_installed_is_never_removed() {
    let failed = entry(
        "failed",
        OperationOutcome::Failed {
            class: ExitClass::Failed,
            exit_code: Some(1),
            detail: "no".to_owned(),
            cause: winforge_core::plan::FailureCause::NotInCatalog,
        },
        Some(UninstallMethod::QuietCommand {
            command: "unins000.exe /VERYSILENT".to_owned(),
        }),
    );

    assert!(matches!(
        remove_entry(
            &failed,
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::ShowToUser {
            blocker: RemovalBlocker::NotInstalledByThisRun,
            ..
        }
    ));
}

#[test]
fn a_package_manager_removal_goes_back_to_the_manager_that_installed_it() {
    let manager = entry(
        "firefox",
        installed(),
        Some(UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Mozilla.Firefox".to_owned(),
        }),
    );
    let (driver, log) = FakeDriver::new(&[SourceKind::Winget]);
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));

    let outcome = remove_entry(
        &manager,
        &FakeInventory::new(),
        &drivers,
        TIMEOUT,
        run(true),
    );

    assert_eq!(
        outcome,
        RemovalOutcome::Removed {
            exit_code: 0,
            restart_pending: false
        }
    );
    assert_eq!(log.uninstalls.borrow().as_slice(), ["Mozilla.Firefox"]);
}

/// An installation a package manager removes, with the scope the receipt records.
fn managed(manager: &str, scope: Option<InstallScope>) -> ReceiptEntry {
    let mut record = entry(
        "firefox",
        installed(),
        Some(UninstallMethod::PackageManager {
            manager: manager.to_owned(),
            identifier: "Mozilla.Firefox".to_owned(),
        }),
    );
    record.uninstall.as_mut().unwrap().scope = scope;
    record
}

#[test]
fn the_manager_is_told_whether_the_run_is_elevated() {
    let cases = [
        (true, Some(InstallScope::Machine)),
        (true, None),
        (false, None),
    ];
    for (elevated, scope) in cases {
        let entry = managed("winget", scope);
        let inventory = FakeInventory::new();
        let (driver, log) = FakeDriver::new(&[SourceKind::Winget]);
        let mut drivers = DriverSet::new();
        drivers.push(boxed(driver));
        let shown = assess_removal(&entry, &inventory, run(elevated));

        let direct = remove_entry(&entry, &inventory, &drivers, TIMEOUT, run(elevated));
        let approved =
            remove_approved(&entry, &shown, &inventory, &drivers, TIMEOUT, run(elevated));

        let removed = RemovalOutcome::Removed {
            exit_code: 0,
            restart_pending: false,
        };
        assert_eq!(direct, removed, "{elevated} {scope:?}");
        assert_eq!(approved, removed, "{elevated} {scope:?}");
        assert_eq!(
            log.uninstalls_elevated.borrow().as_slice(),
            [elevated, elevated],
            "{elevated} {scope:?}"
        );
    }
}

/// What removing `entry` answers when the manager ends with `exit_code`.
fn removal_ending_with(entry: &ReceiptEntry, elevated: bool, exit_code: i32) -> RemovalOutcome {
    let (mut driver, _) = FakeDriver::new(&[SourceKind::Winget, SourceKind::Chocolatey]);
    driver.reply_to_uninstall(DriverReport::from_exit(
        WhatRan::Winget,
        exit_code,
        classify_winget_exit_code(exit_code),
    ));
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    remove_entry(
        entry,
        &FakeInventory::new(),
        &drivers,
        TIMEOUT,
        run(elevated),
    )
}

fn failed_with(exit_code: i32) -> RemovalOutcome {
    RemovalOutcome::Failed {
        exit_code: Some(exit_code),
        message: format!("winget exited with {exit_code}"),
    }
}

fn handed_back(blocker: RemovalBlocker) -> RemovalOutcome {
    RemovalOutcome::ShowToUser {
        command: None,
        blocker,
    }
}

#[test]
fn an_exit_code_of_winget_is_handed_back_or_failed_by_the_run_and_the_recorded_scope() {
    const NOT_FOUND: i32 = -1_978_335_212;
    const NOT_SUPPORTED: i32 = -1_978_334_957;
    const DENIED: i32 = -2_147_024_891;
    const OTHER: i32 = -1_978_335_184;

    // Elevated, and the receipt does not say the application is for the computer.
    let machine_only = [(true, None)];
    // Every other run that reaches the manager.
    let others = [
        (true, Some(InstallScope::Machine)),
        (false, None),
        (false, Some(InstallScope::User)),
    ];
    let elsewhere = handed_back(RemovalBlocker::NotRemovedForTheComputer);
    let table = [
        (
            NOT_FOUND,
            elsewhere.clone(),
            handed_back(RemovalBlocker::NotFoundByWinget),
        ),
        (NOT_SUPPORTED, elsewhere.clone(), failed_with(NOT_SUPPORTED)),
        (DENIED, elsewhere, failed_with(DENIED)),
        (OTHER, failed_with(OTHER), failed_with(OTHER)),
    ];

    for (exit_code, in_machine_only, in_others) in table {
        for (runs, expected) in [
            (&machine_only[..], &in_machine_only),
            (&others[..], &in_others),
        ] {
            for &(elevated, scope) in runs {
                assert_eq!(
                    &removal_ending_with(&managed("winget", scope), elevated, exit_code),
                    expected,
                    "{exit_code} {elevated} {scope:?}"
                );
            }
        }
    }
}

#[test]
fn the_same_exit_code_from_chocolatey_stays_a_failure() {
    let exit_code = -1_978_335_212;

    let outcome = removal_ending_with(&managed("chocolatey", None), true, exit_code);

    assert_eq!(outcome, failed_with(exit_code));
}

#[test]
fn a_product_code_that_is_not_one_is_refused_before_msiexec_is_started() {
    let bogus = entry(
        "bogus",
        installed(),
        Some(UninstallMethod::WindowsInstaller {
            product_code: "/q & calc".to_owned(),
        }),
    );

    assert!(matches!(
        remove_entry(
            &bogus,
            &listing(&bogus, InstallScope::Machine),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::Failed {
            exit_code: None,
            ..
        }
    ));
}

/// An entry whose recorded registration has the given scope. The product code is not one, so
/// a removal that gets past the elevation check fails before any process is started.
fn registered_for(scope: InstallScope) -> ReceiptEntry {
    let mut machine = entry(
        "scoped",
        installed(),
        Some(UninstallMethod::WindowsInstaller {
            product_code: "/q & calc".to_owned(),
        }),
    );
    machine.uninstall.as_mut().unwrap().scope = Some(scope);
    machine
}

#[test]
fn a_machine_wide_removal_is_refused_when_this_process_is_not_elevated() {
    let machine = registered_for(InstallScope::Machine);

    assert_eq!(
        remove_entry(
            &machine,
            &listing(&machine, InstallScope::Machine),
            &DriverSet::new(),
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::ShowToUser {
            command: Some("unins000.exe".to_owned()),
            blocker: RemovalBlocker::NeedsElevation
        }
    );
}

#[test]
fn a_machine_wide_removal_is_not_refused_when_this_process_is_elevated() {
    let machine = registered_for(InstallScope::Machine);

    assert!(matches!(
        remove_entry(
            &machine,
            &listing(&machine, InstallScope::Machine),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::Failed {
            exit_code: None,
            ..
        }
    ));
}

#[test]
fn a_per_user_removal_does_not_need_elevation() {
    let user = registered_for(InstallScope::User);

    assert!(matches!(
        remove_entry(
            &user,
            &listing(&user, InstallScope::User),
            &DriverSet::new(),
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::Failed {
            exit_code: None,
            ..
        }
    ));
}

#[test]
fn a_machine_wide_published_command_removal_is_refused_when_this_process_is_not_elevated() {
    let mut machine = entry(
        "scoped-command",
        installed(),
        Some(UninstallMethod::QuietCommand {
            command: "unins000.exe /SILENT".to_owned(),
        }),
    );
    machine.uninstall.as_mut().unwrap().scope = Some(InstallScope::Machine);

    assert_eq!(
        remove_entry(
            &machine,
            &listing(&machine, InstallScope::Machine),
            &DriverSet::new(),
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::ShowToUser {
            command: Some("unins000.exe".to_owned()),
            blocker: RemovalBlocker::NeedsElevation
        }
    );
}

#[test]
fn a_removal_with_no_recorded_scope_of_a_per_user_registration_does_not_need_elevation() {
    let mut unscoped = registered_for(InstallScope::User);
    unscoped.uninstall.as_mut().unwrap().scope = None;

    assert!(matches!(
        remove_entry(
            &unscoped,
            &listing(&unscoped, InstallScope::User),
            &DriverSet::new(),
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::Failed {
            exit_code: None,
            ..
        }
    ));
}

#[test]
fn a_package_manager_removal_with_no_recorded_scope_is_left_to_the_manager() {
    let manager = entry(
        "firefox",
        installed(),
        Some(UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Mozilla.Firefox".to_owned(),
        }),
    );
    let (driver, log) = FakeDriver::new(&[SourceKind::Winget]);
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));

    assert_eq!(
        remove_entry(
            &manager,
            &FakeInventory::new(),
            &drivers,
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::Removed {
            exit_code: 0,
            restart_pending: false
        }
    );
    assert_eq!(log.uninstalls.borrow().as_slice(), ["Mozilla.Firefox"]);
}

#[test]
fn a_removal_the_manager_runs_is_refused_before_the_manager_is_asked() {
    let mut manager = entry(
        "firefox",
        installed(),
        Some(UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Mozilla.Firefox".to_owned(),
        }),
    );
    manager.uninstall.as_mut().unwrap().scope = Some(InstallScope::Machine);
    let (driver, log) = FakeDriver::new(&[SourceKind::Winget]);
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));

    assert!(matches!(
        remove_entry(
            &manager,
            &FakeInventory::new(),
            &drivers,
            TIMEOUT,
            run(false)
        ),
        RemovalOutcome::ShowToUser {
            blocker: RemovalBlocker::NeedsElevation,
            ..
        }
    ));
    assert!(log.uninstalls.borrow().is_empty());
}

#[test]
fn a_receipt_entry_without_an_artifact_digest_reads_as_having_none() {
    let receipt = receipt_of(vec![entry("firefox", installed(), None)]);
    let mut json = serde_json::to_value(&receipt).unwrap();
    let object = json["entries"][0].as_object_mut().unwrap();
    object.remove("artifact_sha256");

    let read: Receipt = serde_json::from_value(json).unwrap();

    assert_eq!(read.entries[0].artifact_sha256, None);
}

#[test]
fn a_receipt_entry_without_digest_verified_is_refused_naming_the_field() {
    let receipt = receipt_of(vec![entry("firefox", installed(), None)]);
    let mut json = serde_json::to_value(&receipt).unwrap();
    let object = json["entries"][0].as_object_mut().unwrap();
    assert!(object.contains_key("digest_verified"));
    object.remove("digest_verified");

    let error = serde_json::from_value::<Receipt>(json)
        .expect_err("an entry without digest_verified must be refused");

    assert!(
        error.to_string().contains("digest_verified"),
        "the refusal must name the missing field: {error}"
    );
}

#[test]
fn an_entry_recorded_as_removed_is_refused_and_says_so() {
    let mut removed = entry(
        "tool",
        installed(),
        Some(UninstallMethod::WindowsInstaller {
            product_code: "{12345678-1234-1234-1234-123456789ABC}".to_owned(),
        }),
    );
    removed.removed_at = Some(ts("2026-12-03T10:00:00Z"));

    assert_eq!(
        remove_entry(
            &removed,
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::AlreadyRemoved {
            removed_at: ts("2026-12-03T10:00:00Z")
        }
    );
    assert!(!removed.is_removable());
}

#[test]
fn recording_a_removal_marks_the_entry_on_disk() {
    let directory = tempfile::tempdir().unwrap();
    let receipt = receipt_of(vec![entry(
        "tool",
        installed(),
        Some(UninstallMethod::QuietCommand {
            command: "unins000.exe /silent".to_owned(),
        }),
    )]);
    write_receipt(directory.path(), &receipt).unwrap();

    let marked = mark_removed(
        directory.path(),
        &receipt.plan_id,
        &app_id("tool"),
        ts("2026-12-03T10:00:00Z"),
    )
    .unwrap();
    assert!(marked);
    let read = read_receipt(&receipt_path(directory.path(), &receipt.plan_id).unwrap()).unwrap();
    assert_eq!(read.entries[0].removed_at, Some(ts("2026-12-03T10:00:00Z")));
    assert_eq!(read.removable().count(), 0);
    assert!(matches!(
        remove_entry(
            &read.entries[0],
            &FakeInventory::new(),
            &DriverSet::new(),
            TIMEOUT,
            run(true)
        ),
        RemovalOutcome::AlreadyRemoved { .. }
    ));
    assert!(
        !mark_removed(
            directory.path(),
            &receipt.plan_id,
            &app_id("other"),
            ts("2026-12-03T10:00:00Z")
        )
        .unwrap()
    );
}

#[test]
fn a_receipt_from_another_format_is_named_rather_than_called_corrupt() {
    // Format 1 is below `MIN_RECEIPT_FORMAT`, so it is the lower bound of the accepted range
    // that refuses this file, not an equality with `RECEIPT_FORMAT`.
    // The format number exists for this and nothing else. Before it was checked, a
    // receipt written by a build whose types had moved on read as "not a receipt", which
    // tells somebody their history is broken when it is only older.
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("20261203T100000Z.json");
    let older = format!(
        r#"{{"format":{},"plan_id":"20261203T100000Z","started_at":"2026-12-03T10:00:00Z","entries":[]}}"#,
        RECEIPT_FORMAT - 1
    );
    std::fs::write(&path, older).unwrap();

    let error = read_receipt(&path).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("receipt format"),
        "the error must say the format is the problem, got: {message}"
    );
    assert!(
        message.contains(&(RECEIPT_FORMAT - 1).to_string())
            && message.contains(&RECEIPT_FORMAT.to_string()),
        "the error must name both formats, got: {message}"
    );
}

#[test]
fn a_receipt_this_build_wrote_reads_back() {
    let directory = tempfile::tempdir().unwrap();
    let receipt = Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_text("20261203T110000Z"),
        started_at: ts("2026-12-03T11:00:00Z"),
        finished_at: None,
        entries: Vec::new(),
    };
    let path = write_receipt(directory.path(), &receipt).unwrap();
    assert_eq!(read_receipt(&path).unwrap(), receipt);
}

#[test]
fn capture_uninstall_claims_ownership_for_an_install_and_never_for_an_update() {
    use winforge_core::plan::OperationKind;
    use winforge_engine::receipts::capture_uninstall;

    let widget = support::application("widget", 50);
    let before = vec![support::registered("a", "Something Else", None)];
    let after = vec![
        support::registered("a", "Something Else", None),
        support::registered("b", "widget", None),
    ];
    let capture = |kind, source| {
        capture_uninstall(
            kind,
            &widget,
            None,
            source,
            "Example.widget",
            &before,
            &after,
        )
    };

    // The same inputs for every source, so that only the source explains the difference.
    for source in [
        SourceKind::Winget,
        SourceKind::Chocolatey,
        SourceKind::Store,
        SourceKind::Direct,
        SourceKind::WindowsFeature,
    ] {
        let recorded = capture(OperationKind::Install, source);
        match source {
            SourceKind::Winget | SourceKind::Store => {
                let record = recorded.expect("a winget install is recorded");
                assert_eq!(
                    record.method,
                    UninstallMethod::PackageManager {
                        manager: "winget".to_owned(),
                        identifier: "Example.widget".to_owned(),
                    },
                    "{source:?} must be removed through winget"
                );
            }
            SourceKind::Chocolatey => {
                let record = recorded.expect("a chocolatey install is recorded");
                assert_eq!(
                    record.method,
                    UninstallMethod::PackageManager {
                        manager: "chocolatey".to_owned(),
                        identifier: "Example.widget".to_owned(),
                    },
                    "{source:?} must be removed through chocolatey"
                );
            }
            SourceKind::Direct => {
                let record = recorded.expect("a direct install is recorded");
                assert!(
                    !matches!(record.method, UninstallMethod::PackageManager { .. }),
                    "a direct install has no package manager, got {:?}",
                    record.method
                );
            }
            SourceKind::WindowsFeature => assert!(
                recorded.is_none(),
                "a feature is never recorded for removal, even on install"
            ),
        }
    }

    // Run for Winget and Direct only: they cover the manager branch and the registration
    // branch, which is all the early guard on the kind can differ between. The other sources
    // reach the same guard, and what they record is pinned above.
    for source in [SourceKind::Winget, SourceKind::Direct] {
        assert!(capture(OperationKind::Update, source).is_none());
    }
}

/// What a direct or winget install of `widget` records from these two sweeps.
fn captured(
    source: SourceKind,
    before: &[InstalledPackage],
    after: &[InstalledPackage],
) -> UninstallRecord {
    winforge_engine::receipts::capture_uninstall(
        winforge_core::plan::OperationKind::Install,
        &support::application("widget", 50),
        None,
        source,
        "Example.widget",
        before,
        after,
    )
    .expect("an install is recorded")
}

fn in_view(key: &str, name: &str, view: RegistryView) -> InstalledPackage {
    let mut package = support::registered(key, name, None);
    package.view = view;
    package
}

#[test]
fn a_registration_the_sweep_before_did_not_list_is_recorded_as_appeared() {
    let other = support::registered("a", "Something Else", None);
    let before = vec![other.clone()];
    let after = vec![other, support::registered("b", "widget", None)];

    for source in [SourceKind::Direct, SourceKind::Winget] {
        let record = captured(source, &before, &after);
        assert_eq!(
            record.registration,
            RegistrationSeen::Appeared,
            "{source:?}"
        );
    }
}

#[test]
fn a_registration_listed_before_the_installation_is_recorded_as_already_there() {
    let sweep = vec![
        support::registered("a", "Something Else", None),
        support::registered("b", "widget", None),
    ];

    for source in [SourceKind::Direct, SourceKind::Winget] {
        let record = captured(source, &sweep, &sweep);
        assert_eq!(
            record.registration,
            RegistrationSeen::AlreadyThere,
            "{source:?}"
        );
    }
}

#[test]
fn a_sweep_before_that_missed_a_root_is_never_read_as_an_appearance() {
    let other = support::registered("a", "Something Else", None);
    let before = vec![other.clone()];
    // Named exactly, and then named otherwise, which only the lone-registration branch of the
    // matcher accepts.
    for name in ["widget", "ACME Suite Pro"] {
        let after = vec![other.clone(), in_view("b", name, RegistryView::Bits32)];
        for source in [SourceKind::Direct, SourceKind::Winget] {
            let record = captured(source, &before, &after);
            assert_eq!(record.registry_key.as_deref(), Some("b"), "{name}");
            assert_eq!(record.registration, RegistrationSeen::NotKnown, "{name}");
        }
    }
}

#[test]
fn a_removal_method_matched_to_no_registration_records_no_key_no_view_and_not_known() {
    let record = captured(SourceKind::Winget, &[], &[]);

    assert_eq!(record.registry_key, None);
    assert_eq!(record.registry_view, None);
    assert_eq!(record.registration, RegistrationSeen::NotKnown);
    // Written even so: a new receipt always holds the key.
    let json = serde_json::to_value(&record).unwrap();
    assert_eq!(json["registration"], "not_known");
    let object = json.as_object().unwrap();
    assert!(!object.contains_key("registry_key"));
    assert!(!object.contains_key("registry_view"));
}

#[test]
fn the_key_and_view_are_those_of_the_matched_registration_and_not_of_a_namesake() {
    // The same key name in both views, as a product installed in both bitnesses leaves it.
    let namesake = support::registered("widget_is1", "widget", None);
    let neighbour = in_view("c", "Something Else", RegistryView::Bits32);
    let before = vec![namesake.clone(), neighbour.clone()];
    let after = vec![
        namesake,
        neighbour,
        in_view("widget_is1", "widget", RegistryView::Bits32),
    ];

    for source in [SourceKind::Direct, SourceKind::Winget] {
        let record = captured(source, &before, &after);
        assert_eq!(
            record.registry_key.as_deref(),
            Some("widget_is1"),
            "{source:?}"
        );
        assert_eq!(
            record.registry_view,
            Some(RegistryView::Bits32),
            "{source:?}"
        );
        assert_eq!(
            record.registration,
            RegistrationSeen::Appeared,
            "{source:?}"
        );
    }
}

#[test]
fn a_record_without_the_registry_keys_reads_as_not_known() {
    let other = support::registered("a", "Something Else", None);
    let after = vec![other.clone(), support::registered("b", "widget", None)];
    let record = captured(SourceKind::Direct, &[other], &after);
    let mut json = serde_json::to_value(&record).unwrap();
    let object = json.as_object_mut().unwrap();
    for key in ["registry_key", "registry_view", "registration"] {
        assert!(object.remove(key).is_some(), "{key}");
    }

    let read: UninstallRecord = serde_json::from_value(json).unwrap();

    assert_eq!(read.registry_key, None);
    assert_eq!(read.registry_view, None);
    assert_eq!(read.registration, RegistrationSeen::NotKnown);
}

#[test]
fn a_sighting_this_build_does_not_know_reads_as_not_known() {
    let mut json = serde_json::to_value(captured(SourceKind::Winget, &[], &[])).unwrap();
    json["registration"] = serde_json::Value::from("a_future_sighting");

    let read: UninstallRecord = serde_json::from_value(json).unwrap();

    assert_eq!(read.registration, RegistrationSeen::NotKnown);
}

const UPGRADE_CODE: &str = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";

/// What installing `widget` from `source` records when its new registration is `package`, which
/// is given an upgrade code.
fn captured_with_family(source: SourceKind, mut package: InstalledPackage) -> UninstallRecord {
    package.upgrade_code = Some(UPGRADE_CODE.to_owned());
    let other = support::registered("a", "Something Else", None);
    captured(
        source,
        std::slice::from_ref(&other),
        &[other.clone(), package],
    )
}

/// A registration of `widget` that publishes a product code.
fn product_of_widget() -> InstalledPackage {
    support::registered(
        "b",
        "widget",
        Some("{AAAAAAAA-0000-0000-0000-000000000001}"),
    )
}

#[test]
fn the_upgrade_code_is_recorded_next_to_a_product_code() {
    let record = captured_with_family(SourceKind::Direct, product_of_widget());

    assert_eq!(record.upgrade_code.as_deref(), Some(UPGRADE_CODE));
}

#[test]
fn a_package_manager_records_no_upgrade_code() {
    for source in [SourceKind::Winget, SourceKind::Chocolatey] {
        let record = captured_with_family(source, product_of_widget());

        assert_eq!(record.upgrade_code, None, "{source:?}");
    }
}

#[test]
fn a_quiet_command_records_no_upgrade_code() {
    let mut package = support::registered("b", "widget", None);
    package.quiet_uninstall_string = Some("unins000.exe /S".to_owned());

    let record = captured_with_family(SourceKind::Direct, package);

    assert!(matches!(
        record.method,
        UninstallMethod::QuietCommand { .. }
    ));
    assert_eq!(record.upgrade_code, None);
}

#[test]
fn a_registration_with_no_upgrade_code_records_none() {
    let other = support::registered("a", "Something Else", None);
    let after = vec![other.clone(), product_of_widget()];

    let record = captured(SourceKind::Direct, &[other], &after);

    assert_eq!(record.upgrade_code, None);
}

const REMOVED_AT: &str = "2026-12-03T11:00:00Z";

/// A receipt of this build whose second entry has a record that carries all it can.
fn recorded_receipt() -> Receipt {
    let mut tool = entry("tool", installed(), Some(UninstallMethod::None));
    let record = tool.uninstall.as_mut().unwrap();
    record.registry_key = Some("tool_is1".to_owned());
    record.registry_view = Some(RegistryView::Bits64);
    record.registration = RegistrationSeen::Appeared;
    receipt_of(vec![entry("other", installed(), None), tool])
}

fn mark(directory: &std::path::Path, plan_id: &PlanId, id: &str) {
    assert!(mark_removed(directory, plan_id, &app_id(id), ts(REMOVED_AT)).unwrap());
}

fn read_tree(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The bytes this build writes for `receipt`.
fn written_bytes(receipt: &Receipt) -> Vec<u8> {
    let folder = tempfile::tempdir().unwrap();
    std::fs::read(write_receipt(folder.path(), receipt).unwrap()).unwrap()
}

#[test]
fn a_removal_on_a_later_builds_receipt_changes_removed_at_and_nothing_else() {
    // The fixture holds an unknown key at the top, one in its first entry, and unknown values
    // of enums that have a fallback, one of them in the entry that is marked.
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/receipt-from-a-later-build.json");
    let folder = tempfile::tempdir().unwrap();
    let plan_id = PlanId::from_text("20261203T100000Z");
    let path = receipt_path(folder.path(), &plan_id).unwrap();
    std::fs::copy(&fixture, &path).unwrap();

    mark(folder.path(), &plan_id, "cause");

    let mut expected = read_tree(&fixture);
    assert_eq!(expected["entries"][4]["app_id"], "cause");
    expected["entries"][4]["removed_at"] = serde_json::Value::from(REMOVED_AT);
    assert_eq!(read_tree(&path), expected);
}

#[test]
fn a_removal_on_a_receipt_of_this_build_keeps_its_exact_form() {
    let mut receipt = recorded_receipt();
    let folder = tempfile::tempdir().unwrap();
    let path = write_receipt(folder.path(), &receipt).unwrap();

    mark(folder.path(), &receipt.plan_id, "tool");

    receipt.entries[1].removed_at = Some(ts(REMOVED_AT));
    assert_eq!(std::fs::read(path).unwrap(), written_bytes(&receipt));
}

#[test]
fn a_removal_on_a_receipt_without_the_sighting_key_still_writes_the_usual_form() {
    // What the published pre-release wrote: a record with none of the three keys.
    let tool = entry("tool", installed(), Some(UninstallMethod::None));
    let mut receipt = receipt_of(vec![tool]);
    let mut older = serde_json::to_value(&receipt).unwrap();
    let record = older["entries"][0]["uninstall"].as_object_mut().unwrap();
    assert!(record.remove("registration").is_some());
    let folder = tempfile::tempdir().unwrap();
    let path = receipt_path(folder.path(), &receipt.plan_id).unwrap();
    std::fs::write(&path, older.to_string()).unwrap();

    mark(folder.path(), &receipt.plan_id, "tool");

    receipt.entries[0].removed_at = Some(ts(REMOVED_AT));
    assert_eq!(std::fs::read(path).unwrap(), written_bytes(&receipt));
}

#[test]
fn a_removal_is_written_down_even_when_an_unknown_value_is_too_deep_for_a_tree() {
    // Deeper than the 128 levels the parser builds. The typed reader skips it all the same.
    let depth = 200;
    let mut receipt = receipt_of(vec![entry("tool", installed(), None)]);
    let plain = serde_json::to_string(&receipt).unwrap();
    let text = format!(
        "{{\"written_by_later\":{}{},{}",
        "[".repeat(depth),
        "]".repeat(depth),
        plain.strip_prefix('{').unwrap()
    );
    assert!(serde_json::from_str::<serde_json::Value>(&text).is_err());
    let folder = tempfile::tempdir().unwrap();
    let path = receipt_path(folder.path(), &receipt.plan_id).unwrap();
    std::fs::write(&path, text).unwrap();

    mark(folder.path(), &receipt.plan_id, "tool");

    receipt.entries[0].removed_at = Some(ts(REMOVED_AT));
    assert_eq!(std::fs::read(path).unwrap(), written_bytes(&receipt));
}

#[test]
fn a_removal_marks_the_first_of_two_entries_naming_the_same_application() {
    let receipt = receipt_of(vec![
        entry("other", installed(), None),
        entry("tool", installed(), None),
        entry("tool", installed(), None),
    ]);
    let mut later = serde_json::to_value(&receipt).unwrap();
    later["written_by"] = serde_json::Value::from("a later build");
    let folder = tempfile::tempdir().unwrap();
    let path = receipt_path(folder.path(), &receipt.plan_id).unwrap();
    std::fs::write(&path, later.to_string()).unwrap();

    mark(folder.path(), &receipt.plan_id, "tool");

    later["entries"][1]["removed_at"] = serde_json::Value::from(REMOVED_AT);
    assert_eq!(read_tree(&path), later);
}
