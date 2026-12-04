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

//! The update planner: what an update plan holds, and why an application is left out of it.

mod support;

use winforge_core::app::{Application, Environment, EnvironmentRestriction};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionBlocker, DetectionObstacle, DetectionOutcome};
use winforge_core::plan::{
    OfferedUpdate, OperationKind, OperationReason, Plan, SkipReason, UpdateGap,
};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_core::version::Version;
use winforge_engine::planner::build_update_plan;
use winforge_engine::{Offer, Offers};

use support::{FakeInventory, app_id, application, direct_source, present, requires};

fn catalog_of(applications: Vec<Application>) -> Catalog {
    let mut catalog = Catalog::new("test");
    for application in applications {
        catalog.insert_application(application).unwrap();
    }
    catalog
}

fn offer(installed: &str, available: &str) -> Offer {
    Offer {
        installed: Version::parse(installed),
        available: Version::parse(available),
        from_winget_source: true,
    }
}

fn plan_for(
    catalog: &Catalog,
    ids: &[&str],
    inventory: &FakeInventory,
    offers: Option<&Offers>,
) -> Plan {
    let wanted: Vec<_> = ids.iter().map(|id| app_id(id)).collect();
    build_update_plan(
        catalog,
        &wanted,
        inventory,
        offers,
        Environment::PhysicalMachine,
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

fn installed_inventory(id: &str) -> FakeInventory {
    let inventory = FakeInventory::new();
    inventory.script(id, vec![present("1.0")]);
    inventory
}

#[test]
fn an_application_the_catalog_does_not_have_is_skipped() {
    let catalog = catalog_of(vec![]);
    let plan = plan_for(
        &catalog,
        &["ghost"],
        &FakeInventory::new(),
        Some(&Offers::default()),
    );
    assert_eq!(skip_reason(&plan, "ghost"), &SkipReason::NotInCatalog);
}

#[test]
fn an_application_excluded_here_is_not_updated_here_either() {
    let mut tool = application("vmware-tools", 50);
    tool.environment_restrictions
        .push(EnvironmentRestriction::ExcludedIn {
            environment: Environment::PhysicalMachine,
        });
    let catalog = catalog_of(vec![tool]);
    let offers = Offers::default().with_offer("Example.vmware-tools", offer("1.0", "2.0"));
    let plan = plan_for(
        &catalog,
        &["vmware-tools"],
        &installed_inventory("vmware-tools"),
        Some(&offers),
    );
    assert!(plan.operations.is_empty());
    assert!(matches!(
        skip_reason(&plan, "vmware-tools"),
        SkipReason::ExcludedInEnvironment { .. }
    ));
}

#[test]
fn detection_that_cannot_decide_is_never_read_as_absent() {
    let catalog = catalog_of(vec![application("sandbox", 50)]);
    let inventory = FakeInventory::new();
    inventory.script(
        "sandbox",
        vec![DetectionOutcome::Unsupported {
            reason: DetectionObstacle::WindowsFeature,
        }],
    );
    let plan = plan_for(&catalog, &["sandbox"], &inventory, Some(&Offers::default()));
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
fn an_absent_application_is_not_installed_by_an_update() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let offers = Offers::default();
    let plan = plan_for(&catalog, &["firefox"], &FakeInventory::new(), Some(&offers));
    assert!(plan.operations.is_empty());
    assert_eq!(skip_reason(&plan, "firefox"), &SkipReason::NotInstalled);
}

#[test]
fn an_absent_application_winget_offers_an_update_for_is_a_reported_dispute() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let offers = Offers::default().with_offer("Example.firefox", offer("1.0", "2.0"));
    let plan = plan_for(&catalog, &["firefox"], &FakeInventory::new(), Some(&offers));
    // Never an install, and never silently settled in detection's favour.
    assert!(plan.operations.is_empty());
    assert_eq!(
        skip_reason(&plan, "firefox"),
        &SkipReason::PresenceDisputed {
            offered: OfferedUpdate {
                installed: Version::parse("1.0"),
                available: Version::parse("2.0"),
            }
        }
    );
}

#[test]
fn an_absent_application_with_an_unreadable_winget_row_stays_not_installed() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    // No readable installed version, so there is no pair to report.
    let offers = Offers::default().with_offer("Example.firefox", offer("Unknown", "2.0"));
    let plan = plan_for(&catalog, &["firefox"], &FakeInventory::new(), Some(&offers));
    assert!(plan.operations.is_empty());
    assert_eq!(skip_reason(&plan, "firefox"), &SkipReason::NotInstalled);
}

#[test]
fn a_check_that_could_not_run_is_said_so() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let plan = plan_for(
        &catalog,
        &["firefox"],
        &installed_inventory("firefox"),
        None,
    );
    assert!(plan.operations.is_empty());
    assert_eq!(
        skip_reason(&plan, "firefox"),
        &SkipReason::NoUpdateOffered {
            reason: UpdateGap::CheckFailed
        }
    );
}

#[test]
fn a_newer_version_makes_an_update_operation_with_winget_s_pair() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let offers = Offers::default().with_offer("Example.firefox", offer("1.0", "2.0"));
    let plan = plan_for(
        &catalog,
        &["firefox"],
        &installed_inventory("firefox"),
        Some(&offers),
    );

    assert!(plan.skipped.is_empty());
    let [operation] = plan.operations.as_slice() else {
        panic!("expected one operation");
    };
    assert_eq!(operation.kind, OperationKind::Update);
    assert_eq!(
        operation.offered,
        Some(OfferedUpdate {
            installed: Version::parse("1.0"),
            available: Version::parse("2.0"),
        })
    );
    assert_eq!(operation.source, SourceKind::Winget);
    assert_eq!(operation.source_identifier, "Example.firefox");
    assert_eq!(operation.reason, OperationReason::Requested);
}

#[test]
fn every_other_verdict_is_a_skip_with_its_gap() {
    let catalog = catalog_of(vec![application("firefox", 50)]);
    let inventory = installed_inventory("firefox");

    let plan = plan_for(&catalog, &["firefox"], &inventory, Some(&Offers::default()));
    assert_eq!(
        skip_reason(&plan, "firefox"),
        &SkipReason::NoUpdateOffered {
            reason: UpdateGap::WingetDidNotList
        }
    );

    let twice = Offers::default()
        .with_offer("Example.firefox", offer("1.0", "2.0"))
        .with_offer("Example.firefox", offer("1.0", "2.0"));
    let plan = plan_for(&catalog, &["firefox"], &inventory, Some(&twice));
    assert_eq!(
        skip_reason(&plan, "firefox"),
        &SkipReason::NoUpdateOffered {
            reason: UpdateGap::SeveralInstalls
        }
    );
}

#[test]
fn an_update_never_uses_a_direct_source_even_when_one_is_listed_first() {
    let mut tool = application("tool", 50);
    tool.sources
        .insert(0, direct_source("https://example.com/setup.exe"));
    let catalog = catalog_of(vec![tool]);
    let offers = Offers::default().with_offer("Example.tool", offer("1.0", "2.0"));
    let plan = build_update_plan(
        &catalog,
        &[app_id("tool")],
        &installed_inventory("tool"),
        Some(&offers),
        Environment::PhysicalMachine,
    )
    .unwrap();
    let [operation] = plan.operations.as_slice() else {
        panic!("expected one operation");
    };
    assert_eq!(operation.source, SourceKind::Winget);
    assert_eq!(operation.source_identifier, "Example.tool");
}

#[test]
fn an_application_with_no_winget_source_is_a_skip() {
    let mut tool = application("tool", 50);
    tool.sources = vec![SourceSpec::Chocolatey {
        package: "tool".to_owned(),
    }];
    let catalog = catalog_of(vec![tool]);
    let plan = plan_for(
        &catalog,
        &["tool"],
        &installed_inventory("tool"),
        Some(&Offers::default()),
    );
    assert_eq!(
        skip_reason(&plan, "tool"),
        &SkipReason::NoUpdateOffered {
            reason: UpdateGap::NoWingetSource
        }
    );
}

#[test]
fn updating_one_application_never_adds_its_absent_dependency() {
    let mut app = application("app", 50);
    requires(&mut app, "runtime");
    let catalog = catalog_of(vec![app, application("runtime", 10)]);
    let offers = Offers::default().with_offer("Example.app", offer("1.0", "2.0"));
    // The runtime is absent; the application is present.
    let plan = plan_for(
        &catalog,
        &["app"],
        &installed_inventory("app"),
        Some(&offers),
    );

    assert_eq!(plan.operations.len(), 1);
    assert_eq!(plan.operations[0].app_id, app_id("app"));
    assert!(plan.skipped.is_empty());
}
