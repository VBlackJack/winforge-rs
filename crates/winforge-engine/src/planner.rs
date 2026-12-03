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

//! Turning a selection into a plan.
//!
//! The planner decides nothing by guessing. Each application's detection rule is
//! evaluated once, and everything that will not be installed is in the plan with the
//! reason, so the person looking at it can tell a missing application from a refused one.
//!
//! Two answers are never read as "absent". A rule this build cannot evaluate, and a rule
//! whose evaluation failed, both become [`SkipReason::DetectionUnsupported`]: installing
//! something that is already there is the failure this avoids.

use winforge_core::app::{Application, Environment};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionBlocker, DetectionFailure, DetectionOutcome, Inventory};
use winforge_core::ids::AppId;
use winforge_core::install::UnattendedObstacle;
use winforge_core::plan::{Operation, OperationReason, Plan, PlanId, SkipReason, SkippedOperation};
use winforge_core::source::{DEFAULT_SOURCE_ORDER, SourceKind, SourceSpec};

use crate::error::Result;

/// What the planner is told besides the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanOptions {
    /// The order sources are tried in, first preferred.
    pub source_order: Vec<SourceKind>,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            source_order: DEFAULT_SOURCE_ORDER.to_vec(),
        }
    }
}

/// Builds the plan for `selection`.
///
/// Required dependencies are pulled in and ordered by the catalog. Applications the
/// catalog does not have are skipped with [`SkipReason::NotInCatalog`]; a required
/// dependency the catalog does not have is an error, because the plan could not be
/// ordered.
///
/// # Errors
///
/// Returns [`crate::EngineError::Core`] when a required dependency is unknown or the
/// dependencies form a cycle.
pub fn build_plan<I: Inventory>(
    catalog: &Catalog,
    selection: &[AppId],
    inventory: &I,
    environment: Environment,
    options: &PlanOptions,
) -> Result<Plan> {
    let created_at = jiff::Timestamp::now();
    let mut skipped = Vec::new();

    let mut known: Vec<AppId> = Vec::new();
    for id in selection {
        if catalog.application(id).is_some() {
            if !known.contains(id) {
                known.push(id.clone());
            }
        } else if !skipped
            .iter()
            .any(|entry: &SkippedOperation| entry.app_id == *id)
        {
            skipped.push(SkippedOperation {
                app_id: id.clone(),
                reason: SkipReason::NotInCatalog,
            });
        }
    }

    let order = catalog.installation_order(&known)?;
    let mut operations = Vec::new();
    for id in &order {
        let Some(application) = catalog.application(id) else {
            continue;
        };
        let decision = decide(application, inventory, environment, options);
        match decision {
            Decision::Skip(reason) => skipped.push(SkippedOperation {
                app_id: id.clone(),
                reason,
            }),
            Decision::Install(source) => {
                let reason = reason_for(catalog, &order, &known, id);
                operations.push(operation(application, &source, reason));
            }
        }
    }

    Ok(Plan {
        id: PlanId::from_time(created_at),
        created_at,
        environment,
        operations,
        skipped,
    })
}

enum Decision {
    Skip(SkipReason),
    Install(SourceSpec),
}

fn decide<I: Inventory>(
    application: &Application,
    inventory: &I,
    environment: Environment,
    options: &PlanOptions,
) -> Decision {
    match inventory.evaluate(&application.detection) {
        Ok(DetectionOutcome::Present { version }) => {
            return Decision::Skip(SkipReason::AlreadyPresent { version });
        }
        Ok(DetectionOutcome::Absent) => {}
        Ok(DetectionOutcome::Unsupported { reason }) => {
            return Decision::Skip(SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Unsupported { obstacle: reason },
            });
        }
        Ok(DetectionOutcome::Failed { reason }) => {
            return Decision::Skip(SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Failed { failure: reason },
            });
        }
        Err(error) => {
            return Decision::Skip(SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Failed {
                    failure: DetectionFailure::lookup_failed(&error),
                },
            });
        }
    }

    if !application.allowed_in(environment) {
        return Decision::Skip(SkipReason::ExcludedInEnvironment { environment });
    }

    choose_source(application, options)
}

/// Picks the first source in the configured order that can be carried out.
///
/// A direct source whose installer cannot run unattended is passed over in favour of a
/// later source when there is one: the order is a preference, and an application that a
/// package manager could install is better installed than reported as impossible. It is
/// reported only when nothing else is left.
fn choose_source(application: &Application, options: &PlanOptions) -> Decision {
    if !application.is_installable() {
        return Decision::Skip(SkipReason::NoSupportedSource);
    }

    let mut obstacle: Option<UnattendedObstacle> = None;
    for kind in &options.source_order {
        let Some(source) = application
            .sources
            .iter()
            .find(|source| source.kind() == *kind && source.is_supported())
        else {
            continue;
        };
        if *kind == SourceKind::Direct && !application.install.can_run_unattended() {
            obstacle.get_or_insert_with(|| {
                application
                    .install
                    .unattended_obstacle()
                    .unwrap_or(UnattendedObstacle::NeedsWindow)
            });
            continue;
        }
        return Decision::Install(source.clone());
    }

    match obstacle {
        Some(obstacle) => Decision::Skip(SkipReason::CannotRunUnattended { obstacle }),
        // Supported sources exist but none is in the configured order.
        None => Decision::Skip(SkipReason::NoSupportedSource),
    }
}

fn operation(application: &Application, source: &SourceSpec, reason: OperationReason) -> Operation {
    let per_user = application.install.per_user;
    Operation {
        app_id: application.id.clone(),
        app_name: application.name.clone(),
        source: source.kind(),
        source_identifier: source.identifier().to_owned(),
        priority: application.priority,
        // A per-user installer writes into the profile of whoever runs it, so it is never
        // elevated, whatever the catalog says about the rest.
        requires_elevation: application.install.requires_elevation && !per_user,
        per_user,
        reason,
    }
}

/// Why `id` is in the plan: asked for, or pulled in by the first application in the
/// installation order that requires it.
fn reason_for(
    catalog: &Catalog,
    order: &[AppId],
    requested: &[AppId],
    id: &AppId,
) -> OperationReason {
    if requested.contains(id) {
        return OperationReason::Requested;
    }
    for dependent in order {
        let Some(application) = catalog.application(dependent) else {
            continue;
        };
        let required = application
            .dependencies
            .iter()
            .find(|dependency| dependency.kind.is_automatic() && dependency.app_id == *id);
        if let Some(dependency) = required {
            return OperationReason::RequiredBy {
                app_id: dependent.clone(),
                reason: dependency.reason.clone(),
            };
        }
    }
    // Unreachable for an id the catalog pulled in, but a plan is still better than a panic.
    OperationReason::Requested
}
