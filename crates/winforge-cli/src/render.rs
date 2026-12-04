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

//! Turning plans, statuses, receipts and errors into text.
//!
//! Every function here is pure: it takes the data and the loader and returns a string, so
//! a test can read what a person would read. Nothing is written from this module.
//!
//! The causes the core reports (why detection cannot be evaluated, why an installer cannot
//! run unattended) arrive as typed values and every variant has a message here, in each
//! language. What still arrives as free text is carried into the sentence as it is, in a
//! field of its own, rather than translated by guesswork: what an installer printed, the
//! detail of an operation that failed, and the detail of
//! [`DetectionFailure::Other`] or of an operating system error inside a typed failure.

use std::collections::BTreeMap;

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::CatalogGaps;
use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome, UninstallMethod,
};
use winforge_core::ids::AppId;
use winforge_core::install::UnattendedObstacle;
use winforge_core::plan::{
    Operation, OperationOutcome, OperationReason, Plan, ResumeReason, ResumeState, SkipReason,
    UpdateGap,
};
use winforge_core::receipt::{Receipt, ReceiptEntry};
use winforge_engine::{DownloadEvent, ProgressEvent, RunReport, UpdateCheckError, UpdateOutcome};

use crate::error::{CliError, chain};

const KIB: u64 = 1024;
const MIB: u64 = KIB * 1024;
const GIB: u64 = MIB * 1024;
/// How far a column is padded past its longest cell.
const COLUMN_GAP: usize = 2;
/// The indent of the detail lines under an operation or a receipt entry.
const DETAIL_INDENT: &str = "     ";
/// The time format of a receipt: the moment, in UTC, to the second.
const MOMENT_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// The name an application is shown under: its catalog name, or its identifier when the
/// catalog does not have it.
#[must_use]
pub fn display_name(catalog: &Catalog, id: &AppId) -> String {
    catalog
        .application(id)
        .map_or_else(|| id.to_string(), |application| application.name.clone())
}

/// A size in bytes as a short phrase, in the unit that keeps it readable.
#[must_use]
pub fn size_text(loader: &FluentLanguageLoader, bytes: u64) -> String {
    #[allow(
        clippy::cast_precision_loss,
        reason = "a size shown to one decimal does not need the last bits"
    )]
    let scaled = |unit: u64| bytes as f64 / unit as f64;
    if bytes >= GIB {
        fl!(loader, "size-gib", value = scaled(GIB))
    } else if bytes >= MIB {
        fl!(loader, "size-mib", value = scaled(MIB))
    } else if bytes >= KIB {
        fl!(loader, "size-kib", value = scaled(KIB))
    } else {
        fl!(loader, "size-bytes", value = bytes)
    }
}

/// Lays rows out in columns, each as wide as its longest cell. The last column is not
/// padded, so a line never ends in spaces.
#[must_use]
pub fn table(rows: &[Vec<String>]) -> Vec<String> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0_usize; columns];
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    rows.iter()
        .map(|row| {
            let mut line = String::new();
            for (index, cell) in row.iter().enumerate() {
                line.push_str(cell);
                if index + 1 < row.len() {
                    let padding = widths[index] - cell.chars().count() + COLUMN_GAP;
                    line.push_str(&" ".repeat(padding));
                }
            }
            line
        })
        .collect()
}

fn environment_text(loader: &FluentLanguageLoader, environment: Environment) -> String {
    match environment {
        Environment::PhysicalMachine => fl!(loader, "environment-physical-machine"),
        Environment::WindowsSandbox => fl!(loader, "environment-windows-sandbox"),
        Environment::HyperV => fl!(loader, "environment-hyper-v"),
        Environment::VMware => fl!(loader, "environment-vmware"),
        Environment::VirtualBox => fl!(loader, "environment-virtualbox"),
    }
}

/// Why an application is left out of a plan, as a clause that follows its name.
#[must_use]
pub fn skip_text(loader: &FluentLanguageLoader, reason: &SkipReason) -> String {
    match reason {
        SkipReason::AlreadyPresent {
            version: Some(version),
        } => fl!(
            loader,
            "plan-skipped-already-present-version",
            version = version.to_string()
        ),
        SkipReason::AlreadyPresent { version: None } => fl!(loader, "plan-skipped-already-present"),
        SkipReason::NoSupportedSource => fl!(loader, "plan-skipped-no-source"),
        SkipReason::CannotRunUnattended { obstacle } => fl!(
            loader,
            "plan-skipped-cannot-run-unattended",
            obstacle = unattended_obstacle_text(loader, *obstacle)
        ),
        SkipReason::DetectionUnsupported { reason } => fl!(
            loader,
            "plan-skipped-detection-unsupported",
            reason = detection_blocker_text(loader, reason)
        ),
        SkipReason::ExcludedInEnvironment { environment } => fl!(
            loader,
            "plan-skipped-excluded",
            environment = environment_text(loader, *environment)
        ),
        SkipReason::NotInCatalog => fl!(loader, "plan-skipped-not-in-catalog"),
        SkipReason::NotInstalled => fl!(loader, "plan-skipped-not-installed"),
        SkipReason::PresenceDisputed { offered } => fl!(
            loader,
            "plan-skipped-presence-disputed",
            installed = offered.installed.to_string(),
            available = offered.available.to_string()
        ),
        SkipReason::NoUpdateOffered { reason } => fl!(
            loader,
            "plan-skipped-no-update-offered",
            reason = update_gap_text(loader, reason)
        ),
    }
}

/// Why an installer cannot run without a window, as a clause.
#[must_use]
pub fn unattended_obstacle_text(
    loader: &FluentLanguageLoader,
    obstacle: UnattendedObstacle,
) -> String {
    match obstacle {
        UnattendedObstacle::ResponseFileRequired => {
            fl!(loader, "unattended-obstacle-response-file-required")
        }
        UnattendedObstacle::DeployedByPackageManager => {
            fl!(loader, "unattended-obstacle-deployed-by-package-manager")
        }
        UnattendedObstacle::FamilyNotRecorded => {
            fl!(loader, "unattended-obstacle-family-not-recorded")
        }
        UnattendedObstacle::NeedsWindow => fl!(loader, "unattended-obstacle-needs-window"),
    }
}

/// Why a kind of detection rule cannot be evaluated, as a clause.
#[must_use]
pub fn detection_obstacle_text(
    loader: &FluentLanguageLoader,
    obstacle: DetectionObstacle,
) -> String {
    match obstacle {
        DetectionObstacle::Command => fl!(loader, "detection-obstacle-command"),
        DetectionObstacle::StoreApp => fl!(loader, "detection-obstacle-store-app"),
        DetectionObstacle::WindowsFeature => fl!(loader, "detection-obstacle-windows-feature"),
    }
}

/// Why looking for an application failed, as a clause.
///
/// The detail of [`DetectionFailure::Other`] and the system messages inside the other
/// variants are inserted as they came.
#[must_use]
pub fn detection_failure_text(loader: &FluentLanguageLoader, failure: &DetectionFailure) -> String {
    match failure {
        DetectionFailure::NoCandidate => fl!(loader, "detection-failure-no-candidate"),
        DetectionFailure::TooManyWildcards { path } => fl!(
            loader,
            "detection-failure-too-many-wildcards",
            path = path.clone()
        ),
        DetectionFailure::LeavesKnownFolder { path } => fl!(
            loader,
            "detection-failure-leaves-known-folder",
            path = path.clone()
        ),
        DetectionFailure::MissingEnvironment { variable } => fl!(
            loader,
            "detection-failure-missing-environment",
            variable = variable.clone()
        ),
        DetectionFailure::PathUnreadable { path, detail } => fl!(
            loader,
            "detection-failure-path-unreadable",
            path = path.clone(),
            detail = detail.clone()
        ),
        DetectionFailure::RegistryUnreadable { key, detail } => fl!(
            loader,
            "detection-failure-registry-unreadable",
            key = key.clone(),
            detail = detail.clone()
        ),
        DetectionFailure::Other { detail } => {
            fl!(loader, "detection-failure-other", detail = detail.clone())
        }
    }
}

/// Why detection could not decide, as a clause.
#[must_use]
pub fn detection_blocker_text(loader: &FluentLanguageLoader, blocker: &DetectionBlocker) -> String {
    match blocker {
        DetectionBlocker::Unsupported { obstacle } => detection_obstacle_text(loader, *obstacle),
        DetectionBlocker::Failed { failure } => detection_failure_text(loader, failure),
    }
}

/// Why an application the user asked to update has no operation, as a clause.
#[must_use]
pub fn update_gap_text(loader: &FluentLanguageLoader, gap: &UpdateGap) -> String {
    match gap {
        UpdateGap::CheckFailed => fl!(loader, "update-gap-check-failed"),
        UpdateGap::WingetDidNotList => fl!(loader, "update-gap-winget-did-not-list"),
        UpdateGap::InstalledVersionUnreadable { available } => fl!(
            loader,
            "update-gap-installed-version-unreadable",
            available = available.to_string()
        ),
        UpdateGap::SeveralInstalls => fl!(loader, "update-gap-several-installs"),
        UpdateGap::RowUnreadable => fl!(loader, "update-gap-row-unreadable"),
        UpdateGap::StoreSource => fl!(loader, "update-gap-store-source"),
        UpdateGap::NoWingetSource => fl!(loader, "update-gap-no-winget-source"),
        UpdateGap::PrefersAnotherSource(source) => fl!(
            loader,
            "update-gap-prefers-another-source",
            source = source.to_string()
        ),
    }
}

/// The names of the operations that need administrator rights, joined for a sentence.
#[must_use]
pub fn elevation_names(plan: &Plan) -> Vec<String> {
    plan.operations
        .iter()
        .filter(|operation| operation.requires_elevation)
        .map(|operation| operation.app_name.clone())
        .collect()
}

fn operation_lines(
    loader: &FluentLanguageLoader,
    catalog: &Catalog,
    index: usize,
    operation: &Operation,
) -> Vec<String> {
    let mut lines = vec![fl!(
        loader,
        "plan-operation",
        index = index,
        name = operation.app_name.clone(),
        id = operation.app_id.to_string(),
        source = operation.source.to_string(),
        identifier = operation.source_identifier.clone()
    )];
    if let OperationReason::RequiredBy { app_id, reason } = &operation.reason {
        lines.push(format!(
            "{DETAIL_INDENT}{}",
            fl!(
                loader,
                "plan-operation-required-by",
                app = display_name(catalog, app_id),
                reason = reason.clone()
            )
        ));
    }
    if operation.requires_elevation {
        lines.push(format!(
            "{DETAIL_INDENT}{}",
            fl!(loader, "plan-operation-elevation")
        ));
    }
    if operation.per_user {
        lines.push(format!(
            "{DETAIL_INDENT}{}",
            fl!(loader, "plan-operation-per-user")
        ));
    }
    lines
}

/// The whole plan as a person reads it: what will happen, in order and with the source
/// chosen, what a dependency pulled in and why, and every application that will not be
/// installed with its reason, in the same report.
#[must_use]
pub fn plan_report(loader: &FluentLanguageLoader, plan: &Plan, catalog: &Catalog) -> String {
    let mut lines = vec![
        fl!(loader, "plan-title", id = plan.id.to_string()),
        String::new(),
    ];

    if plan.operations.is_empty() {
        lines.push(fl!(loader, "plan-operations-none"));
    } else {
        lines.push(fl!(
            loader,
            "plan-operations-heading",
            count = plan.operations.len()
        ));
        for (position, operation) in plan.operations.iter().enumerate() {
            lines.extend(operation_lines(loader, catalog, position + 1, operation));
        }
    }

    lines.push(String::new());
    if plan.skipped.is_empty() {
        lines.push(fl!(loader, "plan-skipped-none"));
    } else {
        lines.push(fl!(
            loader,
            "plan-skipped-heading",
            count = plan.skipped.len()
        ));
        for skipped in &plan.skipped {
            lines.push(fl!(
                loader,
                "plan-skipped",
                name = display_name(catalog, &skipped.app_id),
                id = skipped.app_id.to_string(),
                reason = skip_text(loader, &skipped.reason)
            ));
        }
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "plan-summary",
        install = plan.operations.len(),
        skipped = plan.skipped.len()
    ));
    let elevated = elevation_names(plan);
    if !elevated.is_empty() {
        lines.push(fl!(
            loader,
            "plan-needs-elevation",
            apps = elevated.join(", ")
        ));
    }
    lines.join("\n")
}

/// What became of the question to winget, for the report of `winforge update`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateCheckState {
    /// winget was asked and answered.
    Answered,
    /// No selected application declares a winget source, so winget was never asked and
    /// nothing can be said about what it offers.
    NothingToAsk,
    /// winget was asked and could not answer.
    Failed,
}

/// The plan of `winforge update` as a person reads it: the applications winget offers a
/// newer version for, each with both of winget's versions said to be winget's, then every
/// application left out with its reason, then a closing sentence that says carrying out an
/// update is not implemented.
///
/// It shares the `plan-skipped-*` vocabulary with [`plan_report`] and nothing else: the
/// `install-*` and `plan-operations-*` messages say "to install", which would be false
/// here. `check` says what became of the question to winget: when it could not run, the
/// report says first that what follows is not an answer about whether anything is up to
/// date; when it was never asked, the closing sentence says so. Neither claims that nothing
/// newer is offered.
#[must_use]
pub fn update_plan_report(
    loader: &FluentLanguageLoader,
    plan: &Plan,
    catalog: &Catalog,
    check: UpdateCheckState,
) -> String {
    let check_failed = check == UpdateCheckState::Failed;
    let mut lines = vec![
        fl!(loader, "plan-title", id = plan.id.to_string()),
        String::new(),
    ];
    if check_failed {
        lines.push(fl!(loader, "update-plan-check-failed"));
        lines.push(String::new());
    }

    if plan.operations.is_empty() {
        match check {
            // Not when winget offered a newer version for an application left out as a
            // disputed presence: the skip line below says so, and this sentence would deny it.
            UpdateCheckState::Answered if !holds_a_dispute(plan) => {
                lines.push(fl!(loader, "update-plan-nothing-newer"));
            }
            UpdateCheckState::NothingToAsk => lines.push(fl!(loader, "update-plan-not-asked")),
            UpdateCheckState::Answered | UpdateCheckState::Failed => {}
        }
    } else {
        lines.push(fl!(
            loader,
            "update-plan-heading",
            count = plan.operations.len()
        ));
        for (position, operation) in plan.operations.iter().enumerate() {
            let index = position + 1;
            let name = display_name(catalog, &operation.app_id);
            let line = match &operation.offered {
                Some(offered) => fl!(
                    loader,
                    "update-plan-operation",
                    index = index,
                    name = name,
                    id = operation.app_id.to_string(),
                    installed = offered.installed.to_string(),
                    available = offered.available.to_string()
                ),
                None => fl!(
                    loader,
                    "update-plan-operation-no-versions",
                    index = index,
                    name = name,
                    id = operation.app_id.to_string()
                ),
            };
            lines.push(line);
        }
    }

    // One blank line before the skipped list, also when nothing above ended with one.
    if lines.last().is_none_or(|last| !last.is_empty()) {
        lines.push(String::new());
    }
    if plan.skipped.is_empty() {
        lines.push(fl!(loader, "plan-skipped-none"));
    } else {
        lines.push(fl!(
            loader,
            "plan-skipped-heading",
            count = plan.skipped.len()
        ));
        for skipped in &plan.skipped {
            lines.push(fl!(
                loader,
                "plan-skipped",
                name = display_name(catalog, &skipped.app_id),
                id = skipped.app_id.to_string(),
                reason = skip_text(loader, &skipped.reason)
            ));
        }
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "update-plan-summary",
        offered = plan.operations.len(),
        skipped = plan.skipped.len()
    ));
    lines.push(fl!(loader, "update-plan-not-implemented"));
    lines.join("\n")
}

/// Whether any application was left out because winget and detection disagree about it.
fn holds_a_dispute(plan: &Plan) -> bool {
    plan.skipped
        .iter()
        .any(|skipped| matches!(skipped.reason, SkipReason::PresenceDisputed { .. }))
}

/// What an operation ended as, as a clause that follows the application's name.
#[must_use]
pub fn outcome_text(loader: &FluentLanguageLoader, outcome: &OperationOutcome) -> String {
    match outcome {
        OperationOutcome::Installed {
            version: Some(version),
        } => {
            fl!(
                loader,
                "outcome-installed-version",
                version = version.to_string()
            )
        }
        OperationOutcome::Installed { version: None } => fl!(loader, "outcome-installed"),
        OperationOutcome::AlreadyPresent {
            version: Some(version),
        } => {
            fl!(
                loader,
                "outcome-already-present-version",
                version = version.to_string()
            )
        }
        OperationOutcome::AlreadyPresent { version: None } => {
            fl!(loader, "outcome-already-present")
        }
        OperationOutcome::InstalledPendingRestart { .. } => fl!(loader, "outcome-pending-restart"),
        OperationOutcome::ReportedButNotDetected { exit_code } => {
            fl!(loader, "outcome-not-detected", code = (*exit_code))
        }
        OperationOutcome::Failed {
            exit_code: Some(code),
            detail,
            ..
        } => fl!(
            loader,
            "outcome-failed-code",
            code = (*code),
            detail = detail.clone()
        ),
        OperationOutcome::Failed {
            exit_code: None,
            detail,
            ..
        } => fl!(loader, "outcome-failed", detail = detail.clone()),
        OperationOutcome::Skipped { reason } => {
            fl!(
                loader,
                "outcome-skipped",
                reason = skip_text(loader, reason)
            )
        }
    }
}

/// The line for one event of an installation, or nothing for an event that is not worth a
/// line.
#[must_use]
pub fn progress_text(
    loader: &FluentLanguageLoader,
    event: &ProgressEvent,
    names: &BTreeMap<AppId, String>,
) -> Option<String> {
    let name = |id: &AppId| names.get(id).cloned().unwrap_or_else(|| id.to_string());
    match event {
        ProgressEvent::OperationStarted {
            index,
            total,
            app_name,
            ..
        } => Some(fl!(
            loader,
            "install-progress-started",
            index = (index + 1),
            total = (*total),
            name = app_name.clone()
        )),
        ProgressEvent::Retrying {
            app_id,
            attempt,
            of,
        } => Some(fl!(
            loader,
            "install-progress-retrying",
            name = name(app_id),
            attempt = (*attempt),
            of = (*of)
        )),
        ProgressEvent::WaitingForDetection { app_id, attempt } => Some(fl!(
            loader,
            "install-progress-waiting",
            name = name(app_id),
            attempt = (*attempt)
        )),
        ProgressEvent::Notice { app_id, message } => Some(fl!(
            loader,
            "install-progress-notice",
            name = name(app_id),
            message = message.clone()
        )),
        ProgressEvent::OperationFinished {
            app_id, outcome, ..
        } => Some(fl!(
            loader,
            "install-progress-finished",
            name = name(app_id),
            outcome = outcome_text(loader, outcome)
        )),
        ProgressEvent::Stopped { reason, .. } => Some(match reason {
            ResumeReason::RestartStarted { app_id } => {
                fl!(loader, "install-stopped-restart", name = name(app_id))
            }
            ResumeReason::Interrupted => fl!(loader, "install-stopped-interrupted"),
        }),
        ProgressEvent::RunStarted { .. } | ProgressEvent::Finished { .. } => None,
    }
}

/// What a run says about the plan it did not finish: what is left, when a stop was asked
/// for, and where the resume state was saved. A restart says only where; a stop asked for
/// by the user also names what was not installed and how to pick it up. Nothing for a run
/// that finished.
#[must_use]
pub fn stop_lines(
    loader: &FluentLanguageLoader,
    report: &RunReport,
    names: &BTreeMap<AppId, String>,
) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(state) = &report.resume
        && state.reason == ResumeReason::Interrupted
    {
        let left: Vec<String> = state
            .remaining
            .iter()
            .map(|id| names.get(id).cloned().unwrap_or_else(|| id.to_string()))
            .collect();
        lines.push(fl!(
            loader,
            "install-stopped-left",
            count = left.len(),
            apps = left.join(", ")
        ));
    }
    if let Some(path) = &report.resume_path {
        lines.push(fl!(
            loader,
            "install-resume-saved",
            path = path.display().to_string()
        ));
    }
    lines
}

/// The line for a download that started or ended, or nothing for a step of its progress,
/// which [`crate::progress::DownloadProgress`] decides about.
#[must_use]
pub fn download_text(
    loader: &FluentLanguageLoader,
    event: &DownloadEvent,
    names: &BTreeMap<AppId, String>,
) -> Option<String> {
    let name = |id: &AppId| names.get(id).cloned().unwrap_or_else(|| id.to_string());
    match event {
        DownloadEvent::Started { app_id, .. } => {
            Some(fl!(loader, "download-started", name = name(app_id)))
        }
        DownloadEvent::Finished {
            app_id,
            bytes,
            digest_verified,
        } => {
            let size = size_text(loader, *bytes);
            Some(if *digest_verified {
                fl!(
                    loader,
                    "download-finished-verified",
                    name = name(app_id),
                    size = size
                )
            } else {
                fl!(
                    loader,
                    "download-finished",
                    name = name(app_id),
                    size = size
                )
            })
        }
        DownloadEvent::Failed { app_id, message } => Some(fl!(
            loader,
            "download-failed",
            name = name(app_id),
            message = message.clone()
        )),
        DownloadEvent::Progress { .. } => None,
    }
}

/// How one application stands, as a clause for a table cell.
#[must_use]
pub fn detection_text(loader: &FluentLanguageLoader, outcome: &DetectionOutcome) -> String {
    match outcome {
        DetectionOutcome::Present {
            version: Some(version),
        } => {
            fl!(
                loader,
                "status-installed-version",
                version = version.to_string()
            )
        }
        DetectionOutcome::Present { version: None } => fl!(loader, "status-installed"),
        DetectionOutcome::Absent => fl!(loader, "status-absent"),
        DetectionOutcome::Unsupported { reason } => {
            fl!(
                loader,
                "status-unsupported",
                reason = detection_obstacle_text(loader, *reason)
            )
        }
        DetectionOutcome::Failed { reason } => {
            fl!(
                loader,
                "status-failed",
                reason = detection_failure_text(loader, reason)
            )
        }
    }
}

/// What winget reports about one application, as a clause for a table cell.
///
/// It attributes and never asserts: winget's installed version comes from the registry,
/// where the vendor's installer wrote it, and its available version from a manifest that a
/// community repository wrote. The two are different authorities and diverge for badly
/// maintained packages, which is why some packages come back in `winget upgrade` on every
/// run. So the text says "winget offers", never that an update is available. It never says
/// an application is current either, because for an application detected by file nothing is
/// registered for winget to match, and silence from winget proves nothing.
#[must_use]
pub fn update_text(loader: &FluentLanguageLoader, outcome: &UpdateOutcome) -> String {
    match outcome {
        UpdateOutcome::WingetOffersNewer { available, .. } => {
            fl!(
                loader,
                "update-offers-newer",
                available = available.to_string()
            )
        }
        UpdateOutcome::NotListed => fl!(loader, "update-not-listed"),
        UpdateOutcome::InstalledVersionUnreadable { available } => {
            fl!(
                loader,
                "update-installed-unreadable",
                available = available.to_string()
            )
        }
        UpdateOutcome::SeveralInstalls => fl!(loader, "update-several-installs"),
        UpdateOutcome::RowUnreadable => fl!(loader, "update-row-unreadable"),
        UpdateOutcome::StoreSource => fl!(loader, "update-store-source"),
        UpdateOutcome::NoWingetSource => fl!(loader, "update-no-winget-source"),
        UpdateOutcome::PrefersAnotherSource(kind) => {
            fl!(loader, "update-prefers-source", source = kind.to_string())
        }
    }
}

/// The cell of an application when the whole update check could not run.
#[must_use]
pub fn update_not_checked_text(loader: &FluentLanguageLoader) -> String {
    fl!(loader, "update-not-checked")
}

/// Why the whole update check could not run, said once for the run.
#[must_use]
pub fn update_check_error_text(loader: &FluentLanguageLoader, error: &UpdateCheckError) -> String {
    match error {
        UpdateCheckError::WingetMissing => fl!(loader, "update-failed-winget-missing"),
        UpdateCheckError::SourceFailed { exit_code } => {
            fl!(
                loader,
                "update-failed-source",
                exit_code = exit_code.to_string()
            )
        }
        UpdateCheckError::Run { detail } => {
            fl!(loader, "update-failed-run", detail = detail.as_str())
        }
    }
}

fn moment_text(loader: &FluentLanguageLoader, moment: &jiff::Timestamp) -> String {
    fl!(
        loader,
        "receipt-moment",
        moment = moment.strftime(MOMENT_FORMAT).to_string()
    )
}

/// The command a person can run to remove an entry that could not be removed silently.
#[must_use]
pub fn manual_removal_command(entry: &ReceiptEntry) -> Option<String> {
    let record = entry.uninstall.as_ref()?;
    match &record.method {
        UninstallMethod::Manual { command } => Some(command.clone()),
        _ => record.uninstall_string.clone(),
    }
}

/// What happened per application in one receipt, and, for what cannot be removed silently,
/// the command to run by hand. The command is only ever printed.
#[must_use]
pub fn receipt_report(loader: &FluentLanguageLoader, receipt: &Receipt) -> String {
    let mut lines = vec![fl!(
        loader,
        "receipt-title",
        id = receipt.plan_id.to_string(),
        started = moment_text(loader, &receipt.started_at)
    )];
    if let Some(finished) = &receipt.finished_at {
        lines.push(fl!(
            loader,
            "receipt-finished",
            finished = moment_text(loader, finished)
        ));
    }
    lines.push(String::new());

    for entry in &receipt.entries {
        lines.push(fl!(
            loader,
            "receipt-entry",
            name = entry.app_name.clone(),
            id = entry.app_id.to_string(),
            outcome = outcome_text(loader, &entry.outcome)
        ));
        #[allow(
            clippy::cast_precision_loss,
            reason = "a duration shown to one decimal does not need the last bits"
        )]
        let seconds = entry.duration_ms as f64 / 1000.0;
        lines.push(format!(
            "{DETAIL_INDENT}{}",
            fl!(
                loader,
                "receipt-entry-source",
                source = entry.source.to_string(),
                identifier = entry.source_identifier.clone(),
                seconds = seconds
            )
        ));
        if let Some(log) = &entry.log {
            lines.push(format!(
                "{DETAIL_INDENT}{}",
                fl!(loader, "receipt-entry-log", path = log.clone())
            ));
        }
        if entry.outcome.is_success() && !entry.digest_verified && entry.artifact_sha256.is_some() {
            lines.push(format!(
                "{DETAIL_INDENT}{}",
                fl!(loader, "receipt-entry-unverified")
            ));
        }
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "receipt-summary",
        succeeded = receipt.succeeded(),
        failed = receipt.failed()
    ));
    if receipt.restart_pending() {
        lines.push(fl!(loader, "receipt-restart-pending"));
    }

    let by_hand: Vec<&ReceiptEntry> = receipt.removable_by_hand().collect();
    if !by_hand.is_empty() {
        lines.push(String::new());
        lines.push(fl!(loader, "receipt-by-hand-heading"));
        for entry in by_hand {
            match manual_removal_command(entry) {
                Some(command) => {
                    lines.push(fl!(
                        loader,
                        "receipt-by-hand-command",
                        name = entry.app_name.clone()
                    ));
                    lines.push(format!("{DETAIL_INDENT}{command}"));
                }
                None => lines.push(fl!(
                    loader,
                    "receipt-by-hand-none",
                    name = entry.app_name.clone()
                )),
            }
        }
    }
    lines.join("\n")
}

/// One row per receipt, for `receipts list`.
#[must_use]
pub fn receipt_row(loader: &FluentLanguageLoader, receipt: &Receipt) -> Vec<String> {
    vec![
        receipt.plan_id.to_string(),
        moment_text(loader, &receipt.started_at),
        fl!(
            loader,
            "receipts-row-counts",
            succeeded = receipt.succeeded(),
            failed = receipt.failed()
        ),
    ]
}

/// Why a run stopped, as a clause.
fn resume_reason_text(
    loader: &FluentLanguageLoader,
    reason: &ResumeReason,
    catalog: &Catalog,
) -> String {
    match reason {
        ResumeReason::RestartStarted { app_id } => fl!(
            loader,
            "resume-reason-restart",
            name = display_name(catalog, app_id)
        ),
        ResumeReason::Interrupted => fl!(loader, "resume-reason-interrupted"),
    }
}

/// The sentence that opens `resume`: which run it picks up, when it stopped, why, and how
/// many applications it left.
#[must_use]
pub fn resume_intro(
    loader: &FluentLanguageLoader,
    state: &ResumeState,
    catalog: &Catalog,
) -> String {
    fl!(
        loader,
        "resume-intro",
        id = state.plan_id.to_string(),
        stopped = moment_text(loader, &state.stopped_at),
        reason = resume_reason_text(loader, &state.reason, catalog),
        count = state.remaining.len()
    )
}

/// One row per resume state, for `resume --list`.
#[must_use]
pub fn resume_row(
    loader: &FluentLanguageLoader,
    state: &ResumeState,
    catalog: &Catalog,
) -> Vec<String> {
    vec![
        state.plan_id.to_string(),
        moment_text(loader, &state.stopped_at),
        resume_reason_text(loader, &state.reason, catalog),
        fl!(loader, "resume-row-left", count = state.remaining.len()),
    ]
}

/// The report of `catalog validate`: what this build cannot do with the catalog, listed by
/// name.
#[must_use]
pub fn gaps_report(loader: &FluentLanguageLoader, catalog: &Catalog, gaps: &CatalogGaps) -> String {
    let mut lines = vec![fl!(
        loader,
        "validate-title",
        revision = catalog.revision().to_owned(),
        apps = catalog.len(),
        profiles = catalog.profiles().count()
    )];
    lines.push(String::new());

    lines.push(fl!(
        loader,
        "validate-no-source-heading",
        count = gaps.no_supported_source.len()
    ));
    for id in &gaps.no_supported_source {
        lines.push(format!(
            "  {}",
            fl!(
                loader,
                "validate-entry",
                id = id.to_string(),
                name = display_name(catalog, id)
            )
        ));
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "validate-detection-heading",
        count = gaps.detection_unsupported.len()
    ));
    for (id, reason) in &gaps.detection_unsupported {
        lines.push(format!(
            "  {}",
            fl!(
                loader,
                "validate-entry-reason",
                id = id.to_string(),
                name = display_name(catalog, id),
                reason = detection_obstacle_text(loader, *reason)
            )
        ));
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "validate-unattended-heading",
        count = gaps.cannot_run_unattended.len()
    ));
    for (id, reason) in &gaps.cannot_run_unattended {
        lines.push(format!(
            "  {}",
            fl!(
                loader,
                "validate-entry-reason",
                id = id.to_string(),
                name = display_name(catalog, id),
                reason = unattended_obstacle_text(loader, *reason)
            )
        ));
    }

    lines.push(String::new());
    lines.push(fl!(
        loader,
        "validate-summary",
        affected = gaps.affected_applications(),
        total = catalog.len()
    ));
    lines.join("\n")
}

/// What a user is told when a command fails.
#[must_use]
pub fn error_text(loader: &FluentLanguageLoader, error: &CliError) -> String {
    match error {
        CliError::Catalog(source) => fl!(loader, "error-catalog", detail = chain(source)),
        CliError::Engine(source) => fl!(loader, "error-engine", detail = chain(source)),
        CliError::Profile { path, source } => fl!(
            loader,
            "error-profile",
            path = path.display().to_string(),
            detail = chain(source)
        ),
        CliError::ProfileFileMissing(path) => fl!(
            loader,
            "error-profile-file-missing",
            path = path.display().to_string()
        ),
        CliError::UnknownProfile { value, known } => fl!(
            loader,
            "error-profile-unknown",
            value = value.clone(),
            known = known.join(", ")
        ),
        CliError::ProfileExists(path) => fl!(
            loader,
            "error-profile-exists",
            path = path.display().to_string()
        ),
        CliError::ProfileNameMissing => fl!(loader, "error-profile-name-missing"),
        CliError::ProfileNameInvalid { value, source } => fl!(
            loader,
            "error-profile-name-invalid",
            value = value.clone(),
            detail = chain(source)
        ),
        CliError::ProfileSerialize(source) => {
            fl!(loader, "error-profile-serialize", detail = chain(source))
        }
        CliError::CatalogDirectoryMissing(path) => fl!(
            loader,
            "error-catalog-directory-missing",
            path = path.display().to_string()
        ),
        CliError::InvalidApplication { value, source } => fl!(
            loader,
            "error-invalid-application",
            value = value.clone(),
            detail = chain(source)
        ),
        CliError::ApplicationsNotInCatalog(apps) => fl!(
            loader,
            "error-applications-not-in-catalog",
            count = apps.len(),
            apps = apps.join(", ")
        ),
        CliError::NothingSelected => fl!(loader, "error-nothing-selected"),
        CliError::NoSuchCategory { category, known } => fl!(
            loader,
            "error-no-such-category",
            category = category.clone(),
            known = known.join(", ")
        ),
        CliError::InvalidCategory { value, source } => fl!(
            loader,
            "error-invalid-category",
            value = value.clone(),
            detail = chain(source)
        ),
        CliError::ReceiptNotFound(id) => fl!(loader, "error-receipt-not-found", id = id.clone()),
        CliError::NoReceiptFor(id) => fl!(loader, "error-no-receipt-for", id = id.clone()),
        CliError::Io { path, source } => fl!(
            loader,
            "error-io",
            path = path.display().to_string(),
            detail = chain(source)
        ),
        CliError::Output(source) => fl!(loader, "error-output", detail = chain(source)),
        CliError::Json(source) => fl!(loader, "error-json", detail = chain(source)),
        CliError::NoHomeDirectory => fl!(loader, "error-no-home-directory"),
        CliError::Import(source) => fl!(loader, "error-import", detail = chain(source)),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use i18n_embed::fluent::FluentLanguageLoader;
    use winforge_core::Version;
    use winforge_core::detection::{
        DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome,
    };
    use winforge_core::install::UnattendedObstacle;
    use winforge_core::plan::SkipReason;
    use winforge_core::source::SourceKind;
    use winforge_engine::{UpdateCheckError, UpdateOutcome};

    use super::{
        detection_blocker_text, detection_failure_text, detection_obstacle_text, detection_text,
        skip_text, stop_lines, table, unattended_obstacle_text, update_check_error_text,
        update_gap_text, update_not_checked_text, update_text,
    };
    use crate::locale::{Language, build_loader};
    use winforge_core::plan::UpdateGap;

    /// A report of a run that was told to stop, with `remaining` left in the saved state.
    fn stopped_report(
        reason: winforge_core::plan::ResumeReason,
        remaining: &[&str],
    ) -> winforge_engine::RunReport {
        use winforge_core::ids::AppId;
        use winforge_core::plan::{PlanId, ResumeState};
        use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};

        let plan_id = PlanId::from_text("20261203T101500Z");
        let moment = jiff::Timestamp::now();
        winforge_engine::RunReport {
            receipt: Receipt {
                format: RECEIPT_FORMAT,
                plan_id: plan_id.clone(),
                started_at: moment,
                finished_at: Some(moment),
                entries: Vec::new(),
            },
            receipt_path: std::path::PathBuf::from("receipt.json"),
            resume: Some(ResumeState {
                plan_id,
                stopped_at: moment,
                reason,
                completed: Vec::new(),
                remaining: remaining
                    .iter()
                    .map(|id| AppId::new(*id).unwrap())
                    .collect(),
            }),
            resume_path: Some(std::path::PathBuf::from("saved-state.json")),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn a_stop_asked_for_says_what_is_left_and_where_it_was_saved() {
        use std::collections::BTreeMap;

        use winforge_core::ids::AppId;
        use winforge_core::plan::ResumeReason;

        let names: BTreeMap<AppId, String> = [
            (AppId::new("vlc").unwrap(), "VLC media player".to_owned()),
            (AppId::new("7-zip").unwrap(), "7-Zip".to_owned()),
        ]
        .into();
        let report = stopped_report(ResumeReason::Interrupted, &["vlc", "7-zip"]);
        for language in [Language::En, Language::Fr] {
            let loader = build_loader(Some(language));
            let lines = stop_lines(&loader, &report, &names);
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(lines[0].contains("VLC media player"), "{}", lines[0]);
            assert!(lines[0].contains("7-Zip"), "{}", lines[0]);
            assert!(lines[0].contains("winforge resume"), "{}", lines[0]);
            assert!(lines[1].contains("saved-state.json"), "{}", lines[1]);
        }
        let one = stopped_report(ResumeReason::Interrupted, &["vlc"]);
        let english = stop_lines(&build_loader(Some(Language::En)), &one, &names);
        assert!(
            english[0].starts_with("1 application was"),
            "{}",
            english[0]
        );
        let french = stop_lines(&build_loader(Some(Language::Fr)), &one, &names);
        assert!(french[0].starts_with("1 application n'a"), "{}", french[0]);
    }

    #[test]
    fn a_restart_names_where_the_state_was_saved_and_nothing_more() {
        use std::collections::BTreeMap;

        use winforge_core::ids::AppId;
        use winforge_core::plan::ResumeReason;

        let report = stopped_report(
            ResumeReason::RestartStarted {
                app_id: AppId::new("vlc").unwrap(),
            },
            &["7-zip"],
        );
        let lines = stop_lines(&build_loader(Some(Language::En)), &report, &BTreeMap::new());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("saved-state.json"), "{}", lines[0]);
    }

    #[test]
    fn a_table_pads_every_column_but_the_last() {
        let rows = vec![
            vec!["id".to_owned(), "name".to_owned(), "state".to_owned()],
            vec![
                "vlc".to_owned(),
                "VLC media player".to_owned(),
                "ok".to_owned(),
            ],
        ];
        let lines = table(&rows);
        assert_eq!(lines[0], "id   name              state");
        assert_eq!(lines[1], "vlc  VLC media player  ok");
    }

    #[test]
    fn an_empty_table_is_empty() {
        assert!(table(&[]).is_empty());
    }

    /// One failure per variant. The match gives each variant an index and has no wildcard,
    /// so a variant added to the enum stops this test from compiling until it is listed
    /// here, and the set check proves nothing was left out.
    fn every_failure() -> Vec<DetectionFailure> {
        const VARIANTS: usize = 7;
        fn index(failure: &DetectionFailure) -> usize {
            match failure {
                DetectionFailure::NoCandidate => 0,
                DetectionFailure::TooManyWildcards { .. } => 1,
                DetectionFailure::LeavesKnownFolder { .. } => 2,
                DetectionFailure::MissingEnvironment { .. } => 3,
                DetectionFailure::PathUnreadable { .. } => 4,
                DetectionFailure::RegistryUnreadable { .. } => 5,
                DetectionFailure::Other { .. } => 6,
            }
        }
        let failures = vec![
            DetectionFailure::NoCandidate,
            DetectionFailure::TooManyWildcards {
                path: "Vendor\\*\\*".to_owned(),
            },
            DetectionFailure::LeavesKnownFolder {
                path: "..\\Vendor".to_owned(),
            },
            DetectionFailure::MissingEnvironment {
                variable: "ProgramData".to_owned(),
            },
            DetectionFailure::PathUnreadable {
                path: "C:\\Vendor".to_owned(),
                detail: "access denied".to_owned(),
            },
            DetectionFailure::RegistryUnreadable {
                key: "HKLM\\SOFTWARE\\Vendor".to_owned(),
                detail: "access denied".to_owned(),
            },
            DetectionFailure::Other {
                detail: "the detail as it came".to_owned(),
            },
        ];
        let covered: BTreeSet<usize> = failures.iter().map(index).collect();
        assert_eq!(covered.len(), VARIANTS);
        failures
    }

    fn loaders() -> (FluentLanguageLoader, FluentLanguageLoader) {
        (
            build_loader(Some(Language::En)),
            build_loader(Some(Language::Fr)),
        )
    }

    /// Every text a variant can render to, in both languages, is a real sentence: not
    /// empty, not the name of the variant, not a debug rendering, and the French one is not
    /// the English one.
    fn assert_rendered(english: &str, french: &str, variant: &str) {
        for text in [english, french] {
            assert!(!text.trim().is_empty(), "{variant} renders as nothing");
            assert!(
                !text.contains(variant) && !text.contains('{') && !text.contains('$'),
                "{variant} renders as {text:?}"
            );
        }
        assert_ne!(english, french, "{variant} is not translated");
    }

    #[test]
    fn every_detection_obstacle_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        for obstacle in DetectionObstacle::ALL {
            assert_rendered(
                &detection_obstacle_text(&en, obstacle),
                &detection_obstacle_text(&fr, obstacle),
                &format!("{obstacle:?}"),
            );
        }
    }

    #[test]
    fn every_unattended_obstacle_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        for obstacle in UnattendedObstacle::ALL {
            assert_rendered(
                &unattended_obstacle_text(&en, obstacle),
                &unattended_obstacle_text(&fr, obstacle),
                &format!("{obstacle:?}"),
            );
        }
    }

    #[test]
    fn every_detection_failure_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        for failure in every_failure() {
            let english = detection_failure_text(&en, &failure);
            let french = detection_failure_text(&fr, &failure);
            let variant = format!("{failure:?}");
            let name = variant
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            if matches!(failure, DetectionFailure::Other { .. }) {
                // The one variant that shows an untranslated detail, as it came.
                assert_eq!(english, "the detail as it came");
                assert_eq!(french, "the detail as it came");
            } else {
                assert_rendered(&english, &french, &name);
            }
        }
    }

    #[test]
    fn a_blocker_renders_as_the_cause_it_holds() {
        let (_, fr) = loaders();
        for obstacle in DetectionObstacle::ALL {
            assert_eq!(
                detection_blocker_text(&fr, &DetectionBlocker::Unsupported { obstacle }),
                detection_obstacle_text(&fr, obstacle)
            );
        }
        for failure in every_failure() {
            assert_eq!(
                detection_blocker_text(
                    &fr,
                    &DetectionBlocker::Failed {
                        failure: failure.clone()
                    }
                ),
                detection_failure_text(&fr, &failure)
            );
        }
    }

    #[test]
    fn a_status_clause_never_shows_the_debug_form_of_a_cause() {
        let (en, fr) = loaders();
        for obstacle in DetectionObstacle::ALL {
            for loader in [&en, &fr] {
                let text =
                    detection_text(loader, &DetectionOutcome::Unsupported { reason: obstacle });
                assert!(!text.contains(&format!("{obstacle:?}")), "{text}");
            }
        }
        for failure in every_failure() {
            for loader in [&en, &fr] {
                let text = detection_text(
                    loader,
                    &DetectionOutcome::Failed {
                        reason: failure.clone(),
                    },
                );
                assert!(!text.contains("Failed"), "{text}");
                assert!(!text.contains("PathUnreadable"), "{text}");
            }
        }
    }

    /// One value of every [`UpdateOutcome`] variant.
    fn every_update_outcome() -> Vec<UpdateOutcome> {
        vec![
            UpdateOutcome::WingetOffersNewer {
                installed: Version::parse("1.0"),
                available: Version::parse("1.1"),
            },
            UpdateOutcome::NotListed,
            UpdateOutcome::InstalledVersionUnreadable {
                available: Version::parse("1.1"),
            },
            UpdateOutcome::SeveralInstalls,
            UpdateOutcome::RowUnreadable,
            UpdateOutcome::StoreSource,
            UpdateOutcome::NoWingetSource,
            UpdateOutcome::PrefersAnotherSource(SourceKind::Chocolatey),
        ]
    }

    #[test]
    fn every_update_outcome_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        for outcome in every_update_outcome() {
            let variant = format!("{outcome:?}");
            let name = variant
                .split([' ', '{', '('])
                .next()
                .unwrap_or_default()
                .to_owned();
            assert_rendered(
                &update_text(&en, &outcome),
                &update_text(&fr, &outcome),
                &name,
            );
        }
        assert_rendered(
            &update_not_checked_text(&en),
            &update_not_checked_text(&fr),
            "NotChecked",
        );
    }

    #[test]
    fn an_offer_names_what_winget_offers_and_never_claims_a_state() {
        let (en, fr) = loaders();
        let outcome = UpdateOutcome::WingetOffersNewer {
            installed: Version::parse("1.0"),
            available: Version::parse("26.06"),
        };
        assert_eq!(update_text(&en, &outcome), "winget offers 26.06");
        assert_eq!(update_text(&fr, &outcome), "winget propose 26.06");
        for outcome in every_update_outcome() {
            for loader in [&en, &fr] {
                // "mise à jour" is the French for an update and is fine; "à jour" alone is
                // the claim of being current.
                let text = update_text(loader, &outcome)
                    .to_lowercase()
                    .replace("mise à jour", "");
                assert!(!text.contains("up to date"), "{text}");
                assert!(!text.contains("à jour"), "{text}");
                assert!(!text.contains("update is available"), "{text}");
            }
        }
    }

    #[test]
    fn every_update_check_error_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        let errors = [
            UpdateCheckError::WingetMissing,
            UpdateCheckError::SourceFailed { exit_code: 20 },
            UpdateCheckError::Run {
                detail: "a detail".to_owned(),
            },
        ];
        for error in &errors {
            let variant = format!("{error:?}");
            let name = variant
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            assert_rendered(
                &update_check_error_text(&en, error),
                &update_check_error_text(&fr, error),
                &name,
            );
        }
    }

    #[test]
    fn a_french_update_text_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        let mut texts: Vec<String> = every_update_outcome()
            .iter()
            .map(|outcome| update_text(&fr, outcome))
            .collect();
        texts.push(update_not_checked_text(&fr));
        texts.push(update_check_error_text(
            &fr,
            &UpdateCheckError::WingetMissing,
        ));
        texts.push(update_check_error_text(
            &fr,
            &UpdateCheckError::SourceFailed { exit_code: 20 },
        ));
        for text in &texts {
            for word in ENGLISH_WORDS {
                assert!(!text.contains(word), "{word:?} left in {text:?}");
            }
        }
    }

    /// Words of the English messages that must not survive into a French sentence.
    const ENGLISH_WORDS: [&str; 14] = [
        "not listed",
        "newer",
        "several",
        "no update",
        "cannot",
        "not implemented",
        "needs",
        "the catalog",
        "installer",
        "response file",
        "package manager",
        "without a window",
        "is not set",
        "could not",
    ];

    #[test]
    fn a_french_skip_reason_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        let mut reasons: Vec<SkipReason> = UnattendedObstacle::ALL
            .into_iter()
            .map(|obstacle| SkipReason::CannotRunUnattended { obstacle })
            .collect();
        reasons.extend(DetectionObstacle::ALL.into_iter().map(|obstacle| {
            SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Unsupported { obstacle },
            }
        }));
        // Every typed failure but the free-text one, whose detail is not ours to translate.
        reasons.extend(
            every_failure()
                .into_iter()
                .filter(|failure| !matches!(failure, DetectionFailure::Other { .. }))
                .map(|failure| SkipReason::DetectionUnsupported {
                    reason: DetectionBlocker::Failed { failure },
                }),
        );
        for reason in &reasons {
            let text = skip_text(&fr, reason);
            for word in ENGLISH_WORDS {
                assert!(
                    !text.contains(word),
                    "{word:?} left in {text:?} for {reason:?}"
                );
            }
        }
        assert_eq!(
            skip_text(
                &fr,
                &SkipReason::CannotRunUnattended {
                    obstacle: UnattendedObstacle::ResponseFileRequired
                }
            ),
            "son installeur ne peut pas s'exécuter sans fenêtre : InstallShield exige un \
             fichier de réponses enregistré avec /r et rejoué avec /s /f1"
        );
    }

    fn every_gap() -> Vec<UpdateGap> {
        vec![
            UpdateGap::CheckFailed,
            UpdateGap::WingetDidNotList,
            UpdateGap::InstalledVersionUnreadable {
                available: winforge_core::version::Version::parse("2.5.1"),
            },
            UpdateGap::SeveralInstalls,
            UpdateGap::RowUnreadable,
            UpdateGap::StoreSource,
            UpdateGap::NoWingetSource,
            UpdateGap::PrefersAnotherSource(winforge_core::source::SourceKind::Chocolatey),
        ]
    }

    #[test]
    fn every_update_gap_has_a_message_in_both_languages() {
        let (en, fr) = loaders();
        let mut english = Vec::new();
        for gap in every_gap() {
            let name = format!("{gap:?}");
            let en_text = update_gap_text(&en, &gap);
            assert_rendered(&en_text, &update_gap_text(&fr, &gap), &name);
            english.push(en_text);
        }
        english.sort();
        english.dedup();
        assert_eq!(
            english.len(),
            every_gap().len(),
            "two gaps share a sentence"
        );
    }

    #[test]
    fn a_gap_with_a_value_shows_it() {
        let (en, fr) = loaders();
        let version = UpdateGap::InstalledVersionUnreadable {
            available: winforge_core::version::Version::parse("2.5.1"),
        };
        let source = UpdateGap::PrefersAnotherSource(winforge_core::source::SourceKind::Chocolatey);
        for loader in [&en, &fr] {
            assert!(update_gap_text(loader, &version).contains("2.5.1"));
            assert!(update_gap_text(loader, &source).contains("chocolatey"));
        }
    }

    #[test]
    fn not_listed_by_winget_never_claims_the_application_is_current() {
        let (en, _) = loaders();
        let text = update_gap_text(&en, &UpdateGap::WingetDidNotList);
        assert!(text.contains("does not prove"), "{text}");
    }

    #[test]
    fn the_update_skip_reasons_render_in_both_languages() {
        let (en, fr) = loaders();
        let reasons = [
            SkipReason::NotInstalled,
            SkipReason::NoUpdateOffered {
                reason: UpdateGap::WingetDidNotList,
            },
        ];
        for reason in &reasons {
            assert_rendered(&skip_text(&en, reason), &skip_text(&fr, reason), "skip");
        }
        assert_eq!(
            skip_text(&fr, &SkipReason::NotInstalled),
            "non installée, il n'y a donc rien à mettre à jour"
        );
        assert!(
            skip_text(&en, &reasons[1]).contains("does not prove"),
            "the gap must reach the sentence"
        );
    }
}
