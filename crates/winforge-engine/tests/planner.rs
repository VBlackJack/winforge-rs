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

//! The planner: one test per skip reason, the dependency case and the source order.

mod support;

use winforge_core::app::{Application, Environment, EnvironmentRestriction};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome, DetectionRule,
    InstalledPackage, Inventory,
};
use winforge_core::install::{InstallerFamily, UnattendedObstacle};
use winforge_core::plan::{OperationReason, Plan, SkipReason};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_engine::planner::{PlanOptions, build_plan};

use support::{FakeInventory, app_id, application, direct_source, present, requires, with_family};

fn catalog_of(applications: Vec<Application>) -> Catalog {
    let mut catalog = Catalog::new("test");
    for application in applications {
        catalog.insert_application(application).unwrap();
    }
    catalog
}

fn plan_for(catalog: &Catalog, ids: &[&str], inventory: &FakeInventory) -> Plan {
    let selection: Vec<_> = ids.iter().map(|id| app_id(id)).collect();
    build_plan(
        catalog,
        &selection,
        inventory,
        Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap()
}

fn skip_reason<'a>(plan: &'a Plan, id: &str) -> &'a SkipReason {
    &plan
        .skipped
        .iter()
        .find(|entry| entry.app_id == app_id(id))
        .unwrap_or_else(|| panic!("{id} was not skipped"))
        .reason
}

#[test]
fn an_application_that_is_already_there_is_skipped_with_its_version() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let inventory = FakeInventory::new();
    inventory.script("firefox", vec![present("130.0")]);

    let plan = plan_for(&catalog, &["firefox"], &inventory);

    assert!(plan.operations.is_empty());
    match skip_reason(&plan, "firefox") {
        SkipReason::AlreadyPresent { version } => {
            assert_eq!(
                version.as_ref().map(winforge_core::Version::as_str),
                Some("130.0")
            );
        }
        other => panic!("unexpected reason {other:?}"),
    }
}

#[test]
fn a_rule_that_cannot_be_evaluated_is_never_read_as_absent() {
    let catalog = catalog_of(vec![application("sandbox", 50)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "sandbox",
        vec![DetectionOutcome::Unsupported {
            reason: DetectionObstacle::WindowsFeature,
        }],
    );

    let plan = plan_for(&catalog, &["sandbox"], &inventory);

    assert!(plan.operations.is_empty());
    assert!(matches!(
        skip_reason(&plan, "sandbox"),
        SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::WindowsFeature
            }
        }
    ));
}

#[test]
fn a_detection_that_failed_is_treated_like_one_that_is_unsupported() {
    let catalog = catalog_of(vec![application("tool", 50)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "tool",
        vec![DetectionOutcome::Failed {
            reason: DetectionFailure::Other {
                detail: "access denied".to_owned(),
            },
        }],
    );

    let plan = plan_for(&catalog, &["tool"], &inventory);

    assert!(matches!(
        skip_reason(&plan, "tool"),
        SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Failed {
                failure: DetectionFailure::Other { .. }
            }
        }
    ));
}

#[test]
fn an_application_kept_out_of_this_environment_is_skipped() {
    let mut vm_tool = application("vmware-tools", 50);
    vm_tool
        .environment_restrictions
        .push(EnvironmentRestriction::ExcludedIn {
            environment: Environment::PhysicalMachine,
        });
    let catalog = catalog_of(vec![vm_tool]);

    let plan = plan_for(&catalog, &["vmware-tools"], &FakeInventory::new());

    assert!(matches!(
        skip_reason(&plan, "vmware-tools"),
        SkipReason::ExcludedInEnvironment {
            environment: Environment::PhysicalMachine
        }
    ));
}

#[test]
fn an_application_with_no_source_this_build_can_follow_is_skipped() {
    let mut feature = application("windows-sandbox", 50);
    feature.sources = vec![SourceSpec::WindowsFeature {
        feature: "Containers-DisposableClientVM".to_owned(),
    }];
    let catalog = catalog_of(vec![feature]);

    let plan = plan_for(&catalog, &["windows-sandbox"], &FakeInventory::new());

    assert!(matches!(
        skip_reason(&plan, "windows-sandbox"),
        SkipReason::NoSupportedSource
    ));
}

#[test]
fn a_direct_installer_that_needs_a_window_is_skipped_with_the_obstacle() {
    let mut vendor = application("legacy", 50);
    vendor.sources = vec![direct_source("https://example.com/setup.exe")];
    let vendor = with_family(vendor, InstallerFamily::InstallShield);
    let catalog = catalog_of(vec![vendor]);

    let plan = plan_for(&catalog, &["legacy"], &FakeInventory::new());

    assert!(matches!(
        skip_reason(&plan, "legacy"),
        SkipReason::CannotRunUnattended {
            obstacle: UnattendedObstacle::ResponseFileRequired
        }
    ));
}

#[test]
fn each_family_that_cannot_be_silent_is_skipped_with_its_own_obstacle() {
    for (family, expected) in [
        (
            InstallerFamily::Msix,
            UnattendedObstacle::DeployedByPackageManager,
        ),
        (
            InstallerFamily::Unknown,
            UnattendedObstacle::FamilyNotRecorded,
        ),
    ] {
        let mut vendor = application("legacy", 50);
        vendor.sources = vec![direct_source("https://example.com/setup.exe")];
        let vendor = with_family(vendor, family);
        let catalog = catalog_of(vec![vendor]);

        let plan = plan_for(&catalog, &["legacy"], &FakeInventory::new());

        assert_eq!(
            skip_reason(&plan, "legacy"),
            &SkipReason::CannotRunUnattended { obstacle: expected }
        );
    }
}

#[test]
fn a_package_manager_is_preferred_to_a_direct_installer_that_cannot_run_silently() {
    let mut both = application("both", 50);
    both.sources
        .push(direct_source("https://example.com/setup.exe"));
    let both = with_family(both, InstallerFamily::InstallShield);
    let catalog = catalog_of(vec![both]);
    let options = PlanOptions {
        source_order: vec![SourceKind::Direct, SourceKind::Winget],
    };

    let plan = build_plan(
        &catalog,
        &[app_id("both")],
        &FakeInventory::new(),
        Environment::PhysicalMachine,
        &options,
    )
    .unwrap();

    assert_eq!(plan.operations.len(), 1);
    assert_eq!(plan.operations[0].source, SourceKind::Winget);
}

#[test]
fn an_application_missing_from_the_catalog_is_skipped_not_dropped() {
    let catalog = catalog_of(vec![application("firefox", 50)]);

    let plan = plan_for(
        &catalog,
        &["firefox", "nothing-here"],
        &FakeInventory::new(),
    );

    assert_eq!(plan.operations.len(), 1);
    assert!(matches!(
        skip_reason(&plan, "nothing-here"),
        SkipReason::NotInCatalog
    ));
}

#[test]
fn a_required_dependency_is_pulled_in_and_ordered_first() {
    let mut app = application("app", 10);
    requires(&mut app, "runtime");
    let runtime = application("runtime", 90);
    let catalog = catalog_of(vec![app, runtime]);

    let plan = plan_for(&catalog, &["app"], &FakeInventory::new());

    let order: Vec<&str> = plan
        .operations
        .iter()
        .map(|op| op.app_id.as_str())
        .collect();
    assert_eq!(order, ["runtime", "app"]);
    assert!(matches!(
        &plan.operations[0].reason,
        OperationReason::RequiredBy { app_id: by, reason } if by.as_str() == "app" && reason == "runtime is needed"
    ));
    assert_eq!(plan.operations[1].reason, OperationReason::Requested);
}

#[test]
fn the_configured_source_order_decides_the_source() {
    let mut app = application("app", 50);
    app.sources.push(SourceSpec::Chocolatey {
        package: "app".to_owned(),
    });
    let catalog = catalog_of(vec![app]);
    let selection = [app_id("app")];
    let build = |order: Vec<SourceKind>| {
        build_plan(
            &catalog,
            &selection,
            &FakeInventory::new(),
            Environment::PhysicalMachine,
            &PlanOptions {
                source_order: order,
            },
        )
        .unwrap()
    };

    let default = build(PlanOptions::default().source_order);
    let chocolatey_first = build(vec![SourceKind::Chocolatey, SourceKind::Winget]);

    assert_eq!(default.operations[0].source, SourceKind::Winget);
    assert_eq!(default.operations[0].source_identifier, "Example.app");
    assert_eq!(
        chocolatey_first.operations[0].source,
        SourceKind::Chocolatey
    );
    assert_eq!(chocolatey_first.operations[0].source_identifier, "app");
}

#[test]
fn a_per_user_installer_is_never_marked_as_needing_elevation() {
    let mut per_user = application("discord", 50);
    per_user.install.per_user = true;
    per_user.install.requires_elevation = true;
    let catalog = catalog_of(vec![per_user]);

    let plan = plan_for(&catalog, &["discord"], &FakeInventory::new());

    let operation = &plan.operations[0];
    assert!(operation.per_user);
    assert!(!operation.requires_elevation);
    assert!(!plan.needs_elevation());
}

#[test]
fn detection_is_evaluated_once_per_application() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let inventory = FakeInventory::new();

    let _ = plan_for(&catalog, &["firefox"], &inventory);

    assert_eq!(inventory.evaluations_of("firefox"), 1);
}

/// An inventory whose every lookup fails, and which types that failure itself.
struct FailingInventory;

impl Inventory for FailingInventory {
    type Error = std::io::Error;

    fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn failure(_error: &Self::Error) -> DetectionFailure {
        DetectionFailure::MissingEnvironment {
            variable: "ProgramData".to_owned(),
        }
    }
}

#[test]
fn a_failed_lookup_is_typed_by_the_inventory_that_reported_it() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let selection = vec![app_id("firefox")];

    let plan = build_plan(
        &catalog,
        &selection,
        &FailingInventory,
        Environment::PhysicalMachine,
        &PlanOptions::default(),
    )
    .unwrap();

    assert_eq!(
        skip_reason(&plan, "firefox"),
        &SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Failed {
                failure: DetectionFailure::MissingEnvironment {
                    variable: "ProgramData".to_owned()
                }
            }
        }
    );
}
