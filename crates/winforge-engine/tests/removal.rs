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

//! What may still be removed, judged against what the computer lists now.
//!
//! No test here starts a process: whatever reaches `remove_entry` or `remove_approved` is
//! refused, by the assessment or because its product code is not one.

mod support;

use std::time::Duration;

use winforge_core::detection::{
    InstallScope, InstalledPackage, RegistryView, RemovalBlocker, UninstallMethod,
};
use winforge_core::plan::{OperationKind, OperationOutcome};
use winforge_core::receipt::{ReceiptEntry, RegistrationSeen, UninstallRecord};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;
use winforge_engine::drivers::DriverSet;
use winforge_engine::receipts::{RemovalOutcome, remove_approved, remove_entry};
use winforge_engine::removal::{RemovalAssessment, RemovalRun, assess_removal};

use support::{FailingInventory, FakeDriver, FakeInventory, app_id, boxed, registered};

const PRODUCT_CODE: &str = "{12345678-1234-1234-1234-123456789ABC}";
const QUIET_COMMAND: &str = r#""C:\Tool\unins000.exe" /VERYSILENT"#;

const UNATTENDED: RemovalRun = RemovalRun {
    elevated: false,
    confirmed: false,
};
const CONFIRMED: RemovalRun = RemovalRun {
    elevated: false,
    confirmed: true,
};
const ELEVATED: RemovalRun = RemovalRun {
    elevated: true,
    confirmed: false,
};

fn msi() -> UninstallMethod {
    UninstallMethod::WindowsInstaller {
        product_code: PRODUCT_CODE.to_owned(),
    }
}

fn quiet(command: &str) -> UninstallMethod {
    UninstallMethod::QuietCommand {
        command: command.to_owned(),
    }
}

fn winget(identifier: &str) -> UninstallMethod {
    UninstallMethod::PackageManager {
        manager: "winget".to_owned(),
        identifier: identifier.to_owned(),
    }
}

/// An installed entry for the computer, whose registration was seen to appear.
fn recorded(method: UninstallMethod) -> ReceiptEntry {
    ReceiptEntry {
        kind: OperationKind::Install,
        app_id: app_id("tool"),
        app_name: "tool".to_owned(),
        source: SourceKind::Direct,
        source_identifier: "https://example.com/setup.exe".to_owned(),
        started_at: "2026-12-02T21:00:00Z".parse().unwrap(),
        duration_ms: 1500,
        version_before: None,
        version_after: None,
        exit_code: Some(0),
        outcome: OperationOutcome::Installed { version: None },
        uninstall: Some(UninstallRecord {
            method,
            registered_as: Some("Tool".to_owned()),
            uninstall_string: Some("recorded.exe".to_owned()),
            scope: Some(InstallScope::Machine),
            install_location: None,
            registry_key: Some("Tool".to_owned()),
            registry_view: Some(RegistryView::Bits64),
            registration: RegistrationSeen::Appeared,
            upgrade_code: None,
        }),
        log: None,
        artifact_sha256: None,
        digest_verified: false,
        removed_at: None,
    }
}

fn record_of(entry: &mut ReceiptEntry) -> &mut UninstallRecord {
    entry.uninstall.as_mut().unwrap()
}

/// The registration that publishes `method`, under the key `recorded` names.
fn live(method: &UninstallMethod) -> InstalledPackage {
    let mut package = registered("Tool", "Tool", None);
    match method {
        UninstallMethod::WindowsInstaller { product_code } => {
            package.msi_product_code = Some(product_code.clone());
        }
        UninstallMethod::QuietCommand { command } => {
            package.quiet_uninstall_string = Some(command.clone());
        }
        other => panic!("no registration publishes {other:?}"),
    }
    package
}

fn listing(package: InstalledPackage) -> FakeInventory {
    let inventory = FakeInventory::new();
    inventory.register(package);
    inventory
}

fn allowed(weak_evidence: bool) -> RemovalAssessment {
    RemovalAssessment::Allowed {
        listed_as: Some("Tool".to_owned()),
        weak_evidence,
    }
}

fn refused(blocker: RemovalBlocker) -> RemovalAssessment {
    RemovalAssessment::HandedBack {
        command: None,
        blocker,
    }
}

#[test]
fn a_removal_already_recorded_is_said_to_be_done() {
    let mut entry = recorded(msi());
    let removed_at = "2026-12-03T10:00:00Z".parse().unwrap();
    entry.removed_at = Some(removed_at);

    assert_eq!(
        assess_removal(&entry, &FakeInventory::new(), ELEVATED),
        RemovalAssessment::AlreadyRemoved { removed_at }
    );
}

#[test]
fn a_registration_that_is_gone_is_reported_as_not_found() {
    assert_eq!(
        assess_removal(&recorded(msi()), &FakeInventory::new(), CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn another_method_at_the_recorded_key_is_reported_as_changed() {
    let inventory = listing(live(&quiet(QUIET_COMMAND)));

    assert_eq!(
        assess_removal(&recorded(msi()), &inventory, CONFIRMED),
        refused(RemovalBlocker::RegistrationChanged)
    );
}

#[test]
fn the_same_command_under_another_key_is_not_accepted() {
    let mut package = live(&quiet(QUIET_COMMAND));
    package.key = "Other".to_owned();
    let entry = recorded(quiet(QUIET_COMMAND));

    assert_eq!(
        assess_removal(&entry, &listing(package), CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn the_same_command_in_the_other_view_is_not_accepted() {
    let mut package = live(&quiet(QUIET_COMMAND));
    package.view = RegistryView::Bits32;
    let entry = recorded(quiet(QUIET_COMMAND));

    assert_eq!(
        assess_removal(&entry, &listing(package), CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_registry_key_is_matched_whatever_its_case() {
    let mut package = live(&msi());
    package.key = "TOOL".to_owned();

    assert_eq!(
        assess_removal(&recorded(msi()), &listing(package), ELEVATED),
        allowed(false)
    );
}

/// A record as it was written before the key and the view were kept.
fn recorded_without_a_key() -> ReceiptEntry {
    let mut entry = recorded(msi());
    let record = record_of(&mut entry);
    record.registry_key = None;
    record.registry_view = None;
    record.registration = RegistrationSeen::NotKnown;
    entry
}

#[test]
fn a_receipt_with_no_key_is_matched_by_what_is_published() {
    let mut package = live(&msi());
    package.key = PRODUCT_CODE.to_owned();
    let run = RemovalRun {
        elevated: true,
        confirmed: true,
    };

    assert_eq!(
        assess_removal(&recorded_without_a_key(), &listing(package), run),
        allowed(true)
    );
}

#[test]
fn a_receipt_with_no_key_is_not_removed_unconfirmed() {
    let inventory = listing(live(&msi()));

    assert_eq!(
        assess_removal(&recorded_without_a_key(), &inventory, ELEVATED),
        refused(RemovalBlocker::WeakEvidence)
    );
}

#[test]
fn a_registry_that_cannot_be_read_is_not_reported_as_a_missing_registration() {
    assert_eq!(
        assess_removal(&recorded(msi()), &FailingInventory, CONFIRMED),
        refused(RemovalBlocker::RegistryNotRead)
    );
}

#[test]
fn an_elevated_run_ignores_a_per_user_registration_whatever_the_receipt_says() {
    for scope in [None, Some(InstallScope::Machine)] {
        let mut entry = recorded(msi());
        record_of(&mut entry).scope = scope;
        let mut package = live(&msi());
        package.scope = InstallScope::User;

        assert_eq!(
            assess_removal(&entry, &listing(package), ELEVATED),
            refused(RemovalBlocker::RegistrationNotFound),
            "recorded scope {scope:?}"
        );
    }
}

#[test]
fn an_elevated_run_refuses_a_quiet_command_registered_for_one_account() {
    let mut entry = recorded(quiet(QUIET_COMMAND));
    record_of(&mut entry).scope = Some(InstallScope::User);
    let mut package = live(&quiet(QUIET_COMMAND));
    package.scope = InstallScope::User;

    assert_eq!(
        assess_removal(&entry, &listing(package), ELEVATED),
        refused(RemovalBlocker::RegisteredForOneAccount)
    );
}

#[test]
fn an_elevated_run_refuses_a_package_registered_for_one_account() {
    let mut entry = recorded(winget("Example.Tool"));
    record_of(&mut entry).scope = Some(InstallScope::User);

    assert_eq!(
        assess_removal(&entry, &FakeInventory::new(), ELEVATED),
        refused(RemovalBlocker::RegisteredForOneAccount)
    );
}

/// The assessment of a per-user product code whose registration was seen as `seen`.
fn seen_as(seen: RegistrationSeen, run: RemovalRun) -> RemovalAssessment {
    let mut entry = recorded(msi());
    let record = record_of(&mut entry);
    record.scope = Some(InstallScope::User);
    record.registration = seen;
    let mut package = live(&msi());
    package.scope = InstallScope::User;
    assess_removal(&entry, &listing(package), run)
}

#[test]
fn a_registration_seen_to_appear_needs_no_confirmation() {
    let assessment = seen_as(RegistrationSeen::Appeared, UNATTENDED);

    assert_eq!(assessment, allowed(false));
}

#[test]
fn a_confirmed_removal_of_one_seen_to_appear_is_not_called_weak() {
    let assessment = seen_as(RegistrationSeen::Appeared, CONFIRMED);

    assert_eq!(assessment, allowed(false));
}

#[test]
fn a_registration_already_there_is_not_removed_unconfirmed() {
    let assessment = seen_as(RegistrationSeen::AlreadyThere, UNATTENDED);

    assert_eq!(assessment, refused(RemovalBlocker::WeakEvidence));
}

#[test]
fn a_registration_already_there_is_removed_once_confirmed_and_called_weak() {
    let assessment = seen_as(RegistrationSeen::AlreadyThere, CONFIRMED);

    assert_eq!(assessment, allowed(true));
}

#[test]
fn a_registration_of_unknown_origin_is_not_removed_unconfirmed() {
    let assessment = seen_as(RegistrationSeen::NotKnown, UNATTENDED);

    assert_eq!(assessment, refused(RemovalBlocker::WeakEvidence));
}

#[test]
fn a_registration_of_unknown_origin_is_removed_once_confirmed_and_called_weak() {
    let assessment = seen_as(RegistrationSeen::NotKnown, CONFIRMED);

    assert_eq!(assessment, allowed(true));
}

#[test]
fn a_package_manager_is_not_asked_for_evidence() {
    let mut entry = recorded(winget("Example.Tool"));
    record_of(&mut entry).registration = RegistrationSeen::NotKnown;

    assert_eq!(
        assess_removal(&entry, &FakeInventory::new(), ELEVATED),
        RemovalAssessment::Allowed {
            listed_as: None,
            weak_evidence: false
        }
    );
}

#[test]
fn a_refusal_for_lack_of_elevation_shows_the_live_command_and_not_the_recorded_one() {
    let inventory = listing(live(&msi()));

    assert_eq!(
        assess_removal(&recorded(msi()), &inventory, UNATTENDED),
        RemovalAssessment::HandedBack {
            command: Some("unins000.exe".to_owned()),
            blocker: RemovalBlocker::NeedsElevation
        }
    );
}

#[test]
fn a_record_with_no_scope_needs_elevation_when_the_live_registration_is_for_the_computer() {
    let mut entry = recorded(msi());
    record_of(&mut entry).scope = None;

    assert_eq!(
        assess_removal(&entry, &listing(live(&msi())), UNATTENDED),
        RemovalAssessment::HandedBack {
            command: Some("unins000.exe".to_owned()),
            blocker: RemovalBlocker::NeedsElevation
        }
    );
}

#[test]
fn a_package_manager_lacking_elevation_shows_no_command() {
    let entry = recorded(winget("Example.Tool"));

    assert_eq!(
        assess_removal(&entry, &FakeInventory::new(), UNATTENDED),
        refused(RemovalBlocker::NeedsElevation)
    );
}

#[test]
fn a_gone_registration_is_reported_before_weak_evidence() {
    let mut entry = recorded(msi());
    record_of(&mut entry).registration = RegistrationSeen::NotKnown;

    assert_eq!(
        assess_removal(&entry, &FakeInventory::new(), UNATTENDED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn weak_evidence_is_reported_before_lack_of_elevation() {
    let mut entry = recorded(msi());
    record_of(&mut entry).registration = RegistrationSeen::NotKnown;

    assert_eq!(
        assess_removal(&entry, &listing(live(&msi())), UNATTENDED),
        refused(RemovalBlocker::WeakEvidence)
    );
}

#[cfg(windows)]
#[test]
fn an_elevated_quiet_command_in_a_temporary_folder_is_refused() {
    let program = std::env::temp_dir().join("unins000.exe");
    let method = quiet(&format!("\"{}\" /S", program.display()));
    let inventory = listing(live(&method));

    assert_eq!(
        assess_removal(&recorded(method), &inventory, ELEVATED),
        refused(RemovalBlocker::ProgramOutsideProtectedFolders)
    );
}

/// Assessed only and never run. The program does not exist, so the path as written decides.
#[cfg(windows)]
#[test]
fn an_elevated_quiet_command_under_program_files_is_allowed() {
    let program_files = std::env::var("ProgramFiles").unwrap();
    let method = quiet(&format!(
        "\"{program_files}\\winforge-no-such-folder\\unins000.exe\" /S"
    ));
    let inventory = listing(live(&method));

    assert_eq!(
        assess_removal(&recorded(method), &inventory, ELEVATED),
        allowed(false)
    );
}

#[test]
fn a_changed_display_name_is_accepted_and_the_live_name_is_reported() {
    let mut package = live(&msi());
    package.display_name = "Tool 2.0".to_owned();

    assert_eq!(
        assess_removal(&recorded(msi()), &listing(package), ELEVATED),
        RemovalAssessment::Allowed {
            listed_as: Some("Tool 2.0".to_owned()),
            weak_evidence: false
        }
    );
}

#[test]
fn a_manager_this_version_cannot_drive_is_named() {
    let method = UninstallMethod::PackageManager {
        manager: "scoop".to_owned(),
        identifier: "tool".to_owned(),
    };

    assert_eq!(
        assess_removal(&recorded(method), &FakeInventory::new(), ELEVATED),
        refused(RemovalBlocker::ManagerNotSupported {
            manager: "scoop".to_owned()
        })
    );
}

#[test]
fn removing_runs_nothing_for_a_registration_that_is_gone() {
    // Not a product code, so a removal that got this far by mistake would start nothing.
    let entry = recorded(UninstallMethod::WindowsInstaller {
        product_code: "/q & calc".to_owned(),
    });

    let outcome = remove_entry(
        &entry,
        &FakeInventory::new(),
        &DriverSet::new(),
        Duration::from_secs(1),
        ELEVATED,
    );

    assert_eq!(
        outcome,
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::RegistrationNotFound
        }
    );
}

#[test]
fn an_identifier_that_reads_as_an_option_never_reaches_the_manager() {
    let (driver, log) = FakeDriver::new(&[SourceKind::Winget]);
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));

    let outcome = remove_entry(
        &recorded(winget("--all")),
        &FakeInventory::new(),
        &drivers,
        Duration::from_secs(1),
        ELEVATED,
    );

    assert_eq!(
        outcome,
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::IdentifierNotPlain
        }
    );
    assert!(log.uninstalls.borrow().is_empty());
}

#[test]
fn the_word_for_every_package_never_reaches_the_manager() {
    let (driver, log) = FakeDriver::new(&[SourceKind::Chocolatey]);
    let mut drivers = DriverSet::new();
    drivers.push(boxed(driver));
    let entry = recorded(UninstallMethod::PackageManager {
        manager: "chocolatey".to_owned(),
        identifier: "all".to_owned(),
    });

    let outcome = remove_entry(
        &entry,
        &FakeInventory::new(),
        &drivers,
        Duration::from_secs(1),
        ELEVATED,
    );

    assert_eq!(
        outcome,
        RemovalOutcome::ShowToUser {
            command: None,
            blocker: RemovalBlocker::IdentifierNotPlain
        }
    );
    assert!(log.uninstalls.borrow().is_empty());
}

const UPGRADE_CODE: &str = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";
const OTHER_UPGRADE_CODE: &str = "{9F8E7D6C-5B4A-3210-FEDC-BA9876543210}";
const MEMBER_CODE: &str = "{ABCDEF12-4321-4321-4321-CBA987654321}";
const PRODUCT_CODE_OF_A_THIRD: &str = "{FEDCBA98-1111-2222-3333-444455556666}";
/// Refused by the removal itself, so that a test reaching it starts nothing and learns from
/// the refusal which code would have run.
const UNRUNNABLE_RECORDED: &str = "not-a-product-code";
const UNRUNNABLE_MEMBER: &str = "not-another-product-code";

const ELEVATED_CONFIRMED: RemovalRun = RemovalRun {
    elevated: true,
    confirmed: true,
};

fn product(code: &str) -> UninstallMethod {
    UninstallMethod::WindowsInstaller {
        product_code: code.to_owned(),
    }
}

/// [`recorded`], with the family the product was alone in.
fn recorded_in_family(method: UninstallMethod) -> ReceiptEntry {
    let mut entry = recorded(method);
    record_of(&mut entry).upgrade_code = Some(UPGRADE_CODE.to_owned());
    entry
}

/// Another product of the family, under its own key as a major update leaves it.
fn member(code: &str) -> InstalledPackage {
    let mut package = registered(code, "Tool 2", Some(code));
    package.display_version = Some(Version::parse("2.0"));
    package.upgrade_code = Some(UPGRADE_CODE.to_owned());
    package
}

/// The offer of [`member`].
fn offered(code: &str) -> RemovalAssessment {
    RemovalAssessment::AllowedFamilyMember {
        product_code: code.to_owned(),
        listed_as: "Tool 2".to_owned(),
        version: Some(Version::parse("2.0")),
    }
}

/// The assessment of the recorded product, gone, against what is listed.
fn assess_family_of(listed: Vec<InstalledPackage>, run: RemovalRun) -> RemovalAssessment {
    let inventory = FakeInventory::new();
    for package in listed {
        inventory.register(package);
    }
    assess_removal(&recorded_in_family(msi()), &inventory, run)
}

#[test]
fn the_only_other_product_of_the_family_is_offered_with_its_own_code_name_and_version() {
    assert_eq!(
        assess_family_of(vec![member(MEMBER_CODE)], ELEVATED_CONFIRMED),
        offered(MEMBER_CODE)
    );
}

#[test]
fn a_family_member_is_not_offered_unconfirmed_though_the_recorded_one_was_seen_to_appear() {
    assert_eq!(
        assess_family_of(vec![member(MEMBER_CODE)], ELEVATED),
        refused(RemovalBlocker::OnlyTheFamilyMatches)
    );
}

#[test]
fn a_family_member_for_the_computer_needs_elevation_and_shows_no_command() {
    assert_eq!(
        assess_family_of(vec![member(MEMBER_CODE)], CONFIRMED),
        refused(RemovalBlocker::NeedsElevation)
    );
}

#[test]
fn an_unconfirmed_family_member_is_reported_before_the_lack_of_elevation() {
    assert_eq!(
        assess_family_of(vec![member(MEMBER_CODE)], UNATTENDED),
        refused(RemovalBlocker::OnlyTheFamilyMatches)
    );
}

#[test]
fn an_upgrade_code_is_compared_whatever_its_case() {
    let mut package = member(MEMBER_CODE);
    package.upgrade_code = Some(UPGRADE_CODE.to_ascii_lowercase());

    assert_eq!(
        assess_family_of(vec![package], ELEVATED_CONFIRMED),
        offered(MEMBER_CODE)
    );
}

#[test]
fn a_receipt_with_no_upgrade_code_is_offered_nothing_under_the_same_name() {
    let mut package = member(MEMBER_CODE);
    package.display_name = "Tool".to_owned();

    assert_eq!(
        assess_removal(&recorded(msi()), &listing(package), ELEVATED_CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_listed_entry_of_another_family_or_of_none_is_not_offered() {
    for family in [Some(OTHER_UPGRADE_CODE), None] {
        let mut package = member(MEMBER_CODE);
        package.upgrade_code = family.map(str::to_owned);

        assert_eq!(
            assess_family_of(vec![package], ELEVATED_CONFIRMED),
            refused(RemovalBlocker::RegistrationNotFound),
            "family {family:?}"
        );
    }
}

#[test]
fn two_listed_products_of_the_family_are_offered_nothing() {
    let listed = vec![member(MEMBER_CODE), member(PRODUCT_CODE_OF_A_THIRD)];

    assert_eq!(
        assess_family_of(listed, ELEVATED_CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn an_elevated_run_is_not_offered_a_member_registered_for_one_account() {
    for scope in [None, Some(InstallScope::Machine)] {
        let mut entry = recorded_in_family(msi());
        record_of(&mut entry).scope = scope;
        let mut package = member(MEMBER_CODE);
        package.scope = InstallScope::User;

        assert_eq!(
            assess_removal(&entry, &listing(package), ELEVATED_CONFIRMED),
            refused(RemovalBlocker::RegistrationNotFound),
            "recorded scope {scope:?}"
        );
    }
}

#[test]
fn a_removal_for_one_account_is_not_offered_a_member_registered_for_the_computer() {
    let mut entry = recorded_in_family(msi());
    record_of(&mut entry).scope = Some(InstallScope::User);

    assert_eq!(
        assess_removal(&entry, &listing(member(MEMBER_CODE)), CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_recorded_quiet_command_is_offered_no_family_member() {
    let entry = recorded_in_family(quiet(QUIET_COMMAND));

    assert_eq!(
        assess_removal(&entry, &listing(member(MEMBER_CODE)), ELEVATED_CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_member_with_no_product_code_is_not_offered() {
    let mut package = member(MEMBER_CODE);
    package.msi_product_code = None;

    assert_eq!(
        assess_family_of(vec![package], ELEVATED_CONFIRMED),
        refused(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_recorded_registration_still_there_is_allowed_though_another_entry_has_the_code() {
    let listed = vec![live(&msi()), member(MEMBER_CODE)];

    assert_eq!(assess_family_of(listed, ELEVATED_CONFIRMED), allowed(false));
}

#[test]
fn a_recorded_key_publishing_something_else_stays_changed_though_another_entry_has_the_code() {
    let listed = vec![live(&quiet(QUIET_COMMAND)), member(MEMBER_CODE)];

    assert_eq!(
        assess_family_of(listed, ELEVATED_CONFIRMED),
        refused(RemovalBlocker::RegistrationChanged)
    );
}

/// What `remove_approved` does with an entry of the unrunnable recorded product, when
/// `approved` was shown and `listed` is there now.
fn remove_shown(approved: &RemovalAssessment, listed: Vec<InstalledPackage>) -> RemovalOutcome {
    let inventory = FakeInventory::new();
    for package in listed {
        inventory.register(package);
    }
    remove_approved(
        &recorded_in_family(product(UNRUNNABLE_RECORDED)),
        approved,
        &inventory,
        &DriverSet::new(),
        Duration::from_secs(1),
        ELEVATED_CONFIRMED,
    )
}

/// What the removal answers when it is asked to run `code`, which is not a product code.
fn refused_to_run(code: &str) -> RemovalOutcome {
    RemovalOutcome::Failed {
        exit_code: None,
        message: format!("{code:?} is not a Windows Installer product code"),
    }
}

fn shown_and_handed_back(blocker: RemovalBlocker) -> RemovalOutcome {
    RemovalOutcome::ShowToUser {
        command: None,
        blocker,
    }
}

#[test]
fn removing_runs_nothing_for_a_family_member_nobody_was_shown() {
    let outcome = remove_entry(
        &recorded_in_family(product(UNRUNNABLE_RECORDED)),
        &listing(member(UNRUNNABLE_MEMBER)),
        &DriverSet::new(),
        Duration::from_secs(1),
        ELEVATED_CONFIRMED,
    );

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::OnlyTheFamilyMatches)
    );
}

#[test]
fn an_approved_family_member_is_removed_by_its_live_code() {
    let outcome = remove_shown(&offered(UNRUNNABLE_MEMBER), vec![member(UNRUNNABLE_MEMBER)]);

    assert_eq!(outcome, refused_to_run(UNRUNNABLE_MEMBER));
}

#[test]
fn a_member_in_place_of_the_recorded_product_that_was_shown_is_a_changed_listing() {
    let outcome = remove_shown(&allowed(false), vec![member(UNRUNNABLE_MEMBER)]);

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::ListingChanged)
    );
}

#[test]
fn the_recorded_product_back_in_place_of_a_member_that_was_shown_is_a_changed_listing() {
    let outcome = remove_shown(
        &offered(UNRUNNABLE_MEMBER),
        vec![live(&product(UNRUNNABLE_RECORDED))],
    );

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::ListingChanged)
    );
}

#[test]
fn another_member_than_the_one_shown_is_a_changed_listing() {
    let outcome = remove_shown(
        &offered(UNRUNNABLE_MEMBER),
        vec![member("not-a-third-product-code")],
    );

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::ListingChanged)
    );
}

#[test]
fn a_member_that_is_gone_once_shown_is_reported_as_not_found() {
    let outcome = remove_shown(&offered(UNRUNNABLE_MEMBER), Vec::new());

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::RegistrationNotFound)
    );
}

#[test]
fn a_removal_already_recorded_is_said_to_be_done_whatever_was_approved() {
    let mut entry = recorded_in_family(product(UNRUNNABLE_RECORDED));
    let removed_at = "2026-12-03T10:00:00Z".parse().unwrap();
    entry.removed_at = Some(removed_at);

    for approved in [offered(UNRUNNABLE_MEMBER), allowed(false)] {
        let outcome = remove_approved(
            &entry,
            &approved,
            &listing(member(UNRUNNABLE_MEMBER)),
            &DriverSet::new(),
            Duration::from_secs(1),
            ELEVATED_CONFIRMED,
        );

        assert_eq!(outcome, RemovalOutcome::AlreadyRemoved { removed_at });
    }
}

#[test]
fn an_approved_recorded_product_still_there_is_removed_by_its_recorded_code() {
    let listed = vec![live(&product(UNRUNNABLE_RECORDED))];

    let outcome = remove_shown(&allowed(false), listed);

    assert_eq!(outcome, refused_to_run(UNRUNNABLE_RECORDED));
}

#[test]
fn a_new_name_on_the_recorded_product_that_was_shown_is_a_changed_listing() {
    let mut package = live(&product(UNRUNNABLE_RECORDED));
    package.display_name = "Tool 1.1".to_owned();

    let outcome = remove_shown(&allowed(false), vec![package]);

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::ListingChanged)
    );
}

#[test]
fn a_new_version_of_the_member_that_was_shown_is_a_changed_listing() {
    let mut package = member(UNRUNNABLE_MEMBER);
    package.display_version = Some(Version::parse("2.1"));

    let outcome = remove_shown(&offered(UNRUNNABLE_MEMBER), vec![package]);

    assert_eq!(
        outcome,
        shown_and_handed_back(RemovalBlocker::ListingChanged)
    );
}

#[test]
fn a_member_registered_for_one_account_is_offered_without_elevation() {
    let mut entry = recorded_in_family(msi());
    record_of(&mut entry).scope = Some(InstallScope::User);
    let mut package = member(MEMBER_CODE);
    package.scope = InstallScope::User;

    assert_eq!(
        assess_removal(&entry, &listing(package), CONFIRMED),
        offered(MEMBER_CODE)
    );
}
