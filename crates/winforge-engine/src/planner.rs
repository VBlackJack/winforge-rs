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
use winforge_core::detection::{
    DetectionBlocker, DetectionOutcome, Inventory, looks_user_profile_only,
};
use winforge_core::ids::AppId;
use winforge_core::install::UnattendedObstacle;
use winforge_core::plan::{
    OfferedUpdate, Operation, OperationKind, OperationReason, Plan, PlanId, SkipReason,
    SkippedOperation, UpdateGap,
};
use winforge_core::source::{DEFAULT_SOURCE_ORDER, SourceKind, SourceSpec};

use crate::error::{EngineError, Result};
use crate::updates::{Offers, outcome_for, winget_identifier};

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

/// The one kind of operation a plan is made of, and the rail that refuses any other shape.
///
/// This is the single definition of the rule, called first by every stage that would act on
/// a plan: the download stage and the executor, so that a plan is refused whole before
/// anything is fetched or run. An empty plan is an [`OperationKind::Install`] plan, the
/// default kind.
///
/// A plan whose operations are not all one kind is refused whole rather than operation by
/// operation, because a mixed plan must not half-run. For an update plan every operation
/// must also come from [`SourceKind::Winget`]: [`build_update_plan`] asserts it, but the
/// executor accepts a [`Plan`] from any caller and the interface builds its own
/// one-operation plans, and the artifact stage would otherwise download a vendor installer.
///
/// # Errors
///
/// [`EngineError::MixedOperationKinds`] naming the first operation whose kind differs from
/// the first operation's. [`EngineError::UpdateSourceNotWinget`] naming the first update
/// operation whose source is not winget.
pub fn plan_kind(plan: &Plan) -> Result<OperationKind> {
    let Some(first) = plan.operations.first() else {
        return Ok(OperationKind::Install);
    };
    let kind = first.kind;
    if let Some(operation) = plan
        .operations
        .iter()
        .find(|operation| operation.kind != kind)
    {
        return Err(EngineError::MixedOperationKinds {
            app_id: operation.app_id.clone(),
        });
    }
    if kind == OperationKind::Update
        && let Some(operation) = plan
            .operations
            .iter()
            .find(|operation| operation.source != SourceKind::Winget)
    {
        return Err(EngineError::UpdateSourceNotWinget {
            app_id: operation.app_id.clone(),
        });
    }
    Ok(kind)
}

/// Builds the plan that updates `wanted` through winget.
///
/// This is a second entry point and not a flag on [`build_plan`], because the two disagree
/// about what a present application means: `build_plan` skips it as already there, while for
/// an update it is the starting point. The decision order below is a decision, not an
/// accident:
///
/// 1. Not in the catalog: [`SkipReason::NotInCatalog`].
/// 2. Excluded in this environment: [`SkipReason::ExcludedInEnvironment`]. What must not be
///    installed on this kind of computer must not be updated on it either.
/// 3. Detection. Unsupported or failed: [`SkipReason::DetectionUnsupported`]. Absent: nothing
///    is planned, because an update must never become an install, but the offer is read
///    first: a newer version offered by winget for an application detection does not find is
///    [`SkipReason::PresenceDisputed`], so that the disagreement is reported and not settled
///    in detection's favour; anything else is [`SkipReason::NotInstalled`]. Present: carry on.
/// 4. `offers` is `None`, the check gave no answer: [`UpdateGap::CheckFailed`].
/// 5. What winget says for this application, through [`outcome_for`]. A newer version makes
///    an operation, anything else [`SkipReason::NoUpdateOffered`] with the matching gap.
///
/// The plan is exactly the wanted set. There is no dependency resolution: updating one
/// application never adds an absent application to the plan as an install.
///
/// Every operation is [`OperationKind::Update`] through the winget source found on the
/// application itself. This function takes no [`PlanOptions`] for that reason: it asserts
/// `SourceKind::Winget` from the application rather than choosing a source, so a
/// caller-settable source order has nothing to act on, and a parameter that cannot change
/// the result would only mislead the caller. A direct operation would also have its vendor
/// installer downloaded, which an update must never do.
///
/// # Errors
///
/// Never fails today. The executing increment brought no check that belongs here: the
/// refusals it added (a plan of mixed kinds, an update through a source other than winget) are
/// made on a finished plan by `plan_kind`, and this function only builds winget updates. The
/// result type stays so that the signature matches [`build_plan`].
pub fn build_update_plan<I: Inventory>(
    catalog: &Catalog,
    wanted: &[AppId],
    inventory: &I,
    offers: Option<&Offers>,
    environment: Environment,
) -> Result<Plan> {
    let created_at = jiff::Timestamp::now();
    let mut skipped = Vec::new();
    let mut operations = Vec::new();
    let mut seen: Vec<&AppId> = Vec::new();
    for id in wanted {
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        match decide_update(catalog, id, inventory, offers, environment) {
            UpdateDecision::Skip(reason) => skipped.push(SkippedOperation {
                app_id: id.clone(),
                reason,
            }),
            UpdateDecision::Update(operation) => operations.push(*operation),
        }
    }
    operations.sort_by_key(|operation| operation.priority);

    Ok(Plan {
        id: PlanId::from_time(created_at),
        created_at,
        environment,
        operations,
        skipped,
    })
}

enum UpdateDecision {
    Skip(SkipReason),
    Update(Box<Operation>),
}

fn decide_update<I: Inventory>(
    catalog: &Catalog,
    id: &AppId,
    inventory: &I,
    offers: Option<&Offers>,
    environment: Environment,
) -> UpdateDecision {
    let Some(application) = catalog.application(id) else {
        return UpdateDecision::Skip(SkipReason::NotInCatalog);
    };
    if !application.allowed_in(environment) {
        return UpdateDecision::Skip(SkipReason::ExcludedInEnvironment { environment });
    }
    match detection_blocker(inventory, application) {
        Err(reason) => return UpdateDecision::Skip(reason),
        Ok(false) => return UpdateDecision::Skip(absent_reason(application, offers)),
        Ok(true) => {}
    }
    let Some(offers) = offers else {
        return skip_for(UpdateGap::CheckFailed);
    };
    match outcome_for(application, offers).into_offer_or_gap() {
        Ok(offered) => match winget_identifier(application) {
            Some(identifier) => {
                UpdateDecision::Update(Box::new(update_operation(application, identifier, offered)))
            }
            // The verdict was an offer, which `outcome_for` only gives for an application
            // with a winget identifier, but the type does not carry that identifier along.
            // Said as the gap it would have been, never a panic.
            None => skip_for(UpdateGap::NoWingetSource),
        },
        Err(gap) => skip_for(gap),
    }
}

/// Why an application detection does not find has no operation.
///
/// The offer is consulted first, because detection answering absent is not the last word
/// when winget says the application is installed and has a newer version: that is a
/// disagreement, and it is reported. Only that case produces
/// [`SkipReason::PresenceDisputed`]; every other absent application, including a winget
/// row whose installed version is unreadable, is [`SkipReason::NotInstalled`].
fn absent_reason(application: &Application, offers: Option<&Offers>) -> SkipReason {
    let Some(offers) = offers else {
        return SkipReason::NotInstalled;
    };
    match outcome_for(application, offers).into_offer_or_gap() {
        Ok(offered) => SkipReason::PresenceDisputed { offered },
        Err(_) => SkipReason::NotInstalled,
    }
}

fn skip_for(reason: UpdateGap) -> UpdateDecision {
    UpdateDecision::Skip(SkipReason::NoUpdateOffered { reason })
}

/// Whether the application is present, or why that cannot be said.
fn detection_blocker<I: Inventory>(
    inventory: &I,
    application: &Application,
) -> std::result::Result<bool, SkipReason> {
    let blocker = match inventory.evaluate(&application.detection) {
        Ok(DetectionOutcome::Present { .. }) => return Ok(true),
        Ok(DetectionOutcome::Absent) => return Ok(false),
        Ok(DetectionOutcome::Unsupported { reason }) => {
            DetectionBlocker::Unsupported { obstacle: reason }
        }
        Ok(DetectionOutcome::Failed { reason }) => DetectionBlocker::Failed { failure: reason },
        Err(error) => DetectionBlocker::Failed {
            failure: I::failure(&error),
        },
    };
    Err(SkipReason::DetectionUnsupported { reason: blocker })
}

fn update_operation(
    application: &Application,
    identifier: &str,
    offered: OfferedUpdate,
) -> Operation {
    let user_profile_only = looks_user_profile_only(&application.detection);
    // The two fields are derived differently on purpose. Elevation is a statement about this
    // run, and where detection looks is a sound basis for deciding it. `per_user` is a
    // statement about the application ("writes into the profile of whoever runs it") that
    // reaches the plan JSON, and detection looking only under the user profile does not
    // establish it, so it is taken from the catalog's declared fact and never inferred.
    let per_user = application.install.per_user;
    Operation {
        app_id: application.id.clone(),
        app_name: application.name.clone(),
        kind: OperationKind::Update,
        offered: Some(offered),
        source: SourceKind::Winget,
        source_identifier: identifier.to_owned(),
        priority: application.priority,
        // Copied from the catalog, except when detection looks only under the user profile.
        // Whether the install spec is right for an update was an open question: no catalog
        // entry (34 until 2026-12-09, then 2) declares `per_user = false` while its detection
        // looks only under the user profile. Every one of the 209 catalog entries (210 until
        // 2026-12-09, then 208) declares `requires_elevation = true`,
        // so any update operation copied from the catalog declares elevation, which this
        // program never relaunches itself to obtain; on the development machine that was 49
        // would-be update operations, a figure about that machine and not about the catalog. Run
        // elevated, `winget upgrade --id X --exact` resolves the installed package against
        // the elevated account's user hive plus the machine hive, so for a user-only
        // application it finds nothing or installs a second machine-wide copy. Where
        // detection looks is the only machine-readable statement of scope at plan time, so an
        // update derives from it. The asymmetry decides the direction: an unelevated upgrade
        // of something machine-wide fails with a clear winget error, while an elevated
        // upgrade of something user-only can install a second copy.
        // The 0 above (catalog entries declaring `per_user = false` whose detection looks only
        // under the user profile) is locked by `crates/winforge-cli/tests/documented_figures.rs`.
        // The 209 entries that declare elevation are locked the same way. The 49 is a
        // measurement of one machine's winget offers, cannot be computed from the catalog, and
        // is not locked. Edit the sentence and these lines together.
        // figure: per-user-false-with-user-profile-detection = 0
        // figure: elevation-required-entries = 209
        requires_elevation: if user_profile_only {
            false
        } else {
            application.install.requires_elevation && !per_user
        },
        per_user,
        reason: OperationReason::Requested,
    }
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
                    failure: I::failure(&error),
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
        kind: OperationKind::Install,
        offered: None,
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
