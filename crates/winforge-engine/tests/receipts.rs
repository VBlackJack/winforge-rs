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

use winforge_core::detection::{InstallScope, RemovalBlocker, UninstallMethod};
use winforge_core::install::ExitClass;
use winforge_core::plan::{OperationOutcome, PlanId};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt, ReceiptEntry, UninstallRecord};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;
use winforge_engine::drivers::DriverSet;
use winforge_engine::receipts::{
    RemovalOutcome, mark_removed, read_receipt, receipt_path, remove_entry, write_receipt,
};

use support::{FakeDriver, app_id, boxed};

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
        }),
        log: Some(format!("logs/20261202T210000Z/{id}.log")),
        artifact_sha256: None,
        digest_verified: false,
        removed_at: None,
    }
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

    let outcome = remove_entry(&windowed, &DriverSet::new(), TIMEOUT, true);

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
        remove_entry(&none, &DriverSet::new(), TIMEOUT, true),
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::PublishesNoMethod
        }
    ));
    assert!(matches!(
        remove_entry(&unknown, &DriverSet::new(), TIMEOUT, true),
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
        remove_entry(&update, &DriverSet::new(), TIMEOUT, true),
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
        remove_entry(&failed, &DriverSet::new(), TIMEOUT, true),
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

    let outcome = remove_entry(&manager, &drivers, TIMEOUT, true);

    assert_eq!(
        outcome,
        RemovalOutcome::Removed {
            exit_code: 0,
            restart_pending: false
        }
    );
    assert_eq!(log.uninstalls.borrow().as_slice(), ["Mozilla.Firefox"]);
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
        remove_entry(&bogus, &DriverSet::new(), TIMEOUT, true),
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
        remove_entry(&machine, &DriverSet::new(), TIMEOUT, false),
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
        remove_entry(&machine, &DriverSet::new(), TIMEOUT, true),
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
        remove_entry(&user, &DriverSet::new(), TIMEOUT, false),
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
        remove_entry(&machine, &DriverSet::new(), TIMEOUT, false),
        RemovalOutcome::ShowToUser {
            command: Some("unins000.exe".to_owned()),
            blocker: RemovalBlocker::NeedsElevation
        }
    );
}

#[test]
fn a_removal_with_no_recorded_scope_does_not_need_elevation() {
    let mut unscoped = registered_for(InstallScope::User);
    unscoped.uninstall.as_mut().unwrap().scope = None;

    assert!(matches!(
        remove_entry(&unscoped, &DriverSet::new(), TIMEOUT, false),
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
        remove_entry(&manager, &drivers, TIMEOUT, false),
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
        remove_entry(&manager, &drivers, TIMEOUT, false),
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
        remove_entry(&removed, &DriverSet::new(), TIMEOUT, true),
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
        remove_entry(&read.entries[0], &DriverSet::new(), TIMEOUT, true),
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
