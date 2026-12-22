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
//! language, and so does the typed cause of an operation that failed: its free-text `detail`
//! is for the logs and is not shown. What still arrives as free text is carried into the
//! sentence as it is, in a field of its own, rather than translated by guesswork: the detail
//! of [`DetectionFailure::Other`] or of an operating system error inside a typed failure,
//! which are genuinely someone else's words.

use std::collections::BTreeMap;
use std::path::Path;

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::CatalogGaps;
use winforge_core::catalog::toml_io::OLDEST_FILE_FORMAT;
use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome, RemovalBlocker,
    UninstallMethod,
};
use winforge_core::error::{CoreCause, CoreError, ProfileList};
use winforge_core::ids::{AppId, IdentifierKind, IdentifierRefusal};
use winforge_core::install::UnattendedObstacle;
use winforge_core::plan::{
    AcquisitionRefusal, FailureCause, IoFailureKind, MIN_RESUME_FORMAT, Operation, OperationKind,
    OperationOutcome, OperationReason, Plan, PostRunDetection, ResumeReason, ResumeState,
    SkipReason, StartRefusal, UpdateGap, WhatRan,
};
use winforge_core::receipt::{MIN_RECEIPT_FORMAT, Receipt, ReceiptEntry};
use winforge_core::setting::{KeyPath, RegistryValue, SettingHive, ValueName};
use winforge_core::setting_record::{
    MIN_SETTINGS_RECORD_FORMAT, PreviousValue, SettingOutcome, SettingsRecord,
};
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_core::version::Version;
use winforge_engine::SettingsError;
use winforge_engine::archive::MIN_MANIFEST_FORMAT;
use winforge_engine::profile_store::{StoreError, Taken};
use winforge_engine::receipts::TAKEN_UP_SUFFIX;
use winforge_engine::verify::ContentKind;
use winforge_engine::{
    ArchiveError, ArtifactChange, DownloadEvent, EngineCause, InstallerRefusal, IoAction,
    ProgressEvent, RedirectOrigin, Refusal, RefusalReason, RequiredTool, RunReport,
    UpdateCheckError, UpdateOutcome, UrlRefusal,
};

use crate::error::{CliError, chain};

const KIB: u64 = 1024;
const MIB: u64 = KIB * 1024;
const GIB: u64 = MIB * 1024;
/// A size of 1024.0 units, in tenths: from there the next unit is used.
const ROLLOVER_TENTHS: u64 = 10_240;
/// Milliseconds in a second: below it a duration is shown in whole milliseconds.
const MILLIS_PER_SECOND: u64 = 1000;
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

/// Tenths of `unit` in `amount`, rounded half up. Whole numbers all the way, so a boundary
/// is decided by integer arithmetic and not by the last bits of a float.
fn rounded_tenths(amount: u64, unit: u64) -> u64 {
    let tenths = (u128::from(amount) * 10 + u128::from(unit) / 2) / u128::from(unit);
    u64::try_from(tenths).unwrap_or(u64::MAX)
}

/// A size in bytes as a short phrase, in the unit that keeps it readable.
///
/// The unit is chosen after rounding to one decimal, so a size that would round up to
/// 1024.0 of a unit is shown as 1.0 of the next one. Each language owns the whole pattern,
/// decimal separator included: this passes the whole part and the fraction digit as two
/// numbers and never formats a decimal itself. Fluent's `NUMBER()` is not used: i18n-embed
/// 0.16.0 does not register it, and fluent-bundle 0.16.0 does not apply its fraction digits
/// or the locale separator.
#[must_use]
pub fn size_text(loader: &FluentLanguageLoader, bytes: u64) -> String {
    if bytes < KIB {
        return fl!(loader, "size-bytes", value = bytes);
    }
    let (mut unit, mut key) = if bytes >= GIB {
        (GIB, SizeUnit::Gib)
    } else if bytes >= MIB {
        (MIB, SizeUnit::Mib)
    } else {
        (KIB, SizeUnit::Kib)
    };
    let mut tenths = rounded_tenths(bytes, unit);
    if tenths >= ROLLOVER_TENTHS
        && let Some((next_unit, next_key)) = key.next()
    {
        unit = next_unit;
        key = next_key;
        tenths = rounded_tenths(bytes, unit);
    }
    let (whole, fraction) = (tenths / 10, tenths % 10);
    match key {
        SizeUnit::Kib => fl!(loader, "size-kib", whole = whole, fraction = fraction),
        SizeUnit::Mib => fl!(loader, "size-mib", whole = whole, fraction = fraction),
        SizeUnit::Gib => fl!(loader, "size-gib", whole = whole, fraction = fraction),
    }
}

/// The binary units a size is shown in, smallest first.
#[derive(Debug, Clone, Copy)]
enum SizeUnit {
    Kib,
    Mib,
    Gib,
}

impl SizeUnit {
    /// The next larger unit and its size in bytes, if there is one.
    fn next(self) -> Option<(u64, Self)> {
        match self {
            Self::Kib => Some((MIB, Self::Mib)),
            Self::Mib => Some((GIB, Self::Gib)),
            Self::Gib => None,
        }
    }
}

/// The detail line of a receipt entry: where it came from and how long it took. Under one
/// second the duration is whole milliseconds, because one decimal of seconds would show a
/// step of 40 ms as no time at all.
#[must_use]
pub fn duration_line(loader: &FluentLanguageLoader, entry: &ReceiptEntry) -> String {
    let source = receipt_source_text(loader, entry.source);
    let identifier = entry.source_identifier.clone();
    if entry.duration_ms < MILLIS_PER_SECOND {
        return fl!(
            loader,
            "receipt-entry-source-millis",
            source = source,
            identifier = identifier,
            millis = entry.duration_ms
        );
    }
    let tenths = rounded_tenths(entry.duration_ms, MILLIS_PER_SECOND);
    let (whole, fraction) = (tenths / 10, tenths % 10);
    fl!(
        loader,
        "receipt-entry-source",
        source = source,
        identifier = identifier,
        whole = whole,
        fraction = fraction
    )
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
        SkipReason::Unknown => fl!(loader, "plan-skipped-unknown"),
    }
}

/// What stopped an offline archive from being written or installed from, in sentences. A
/// refusal of the whole archive names every application that stopped it, one per line.
#[must_use]
pub fn archive_error_text(loader: &FluentLanguageLoader, error: &ArchiveError) -> String {
    match error {
        ArchiveError::Refused(refusals) => {
            let mut lines = vec![fl!(loader, "archive-refused", count = refusals.len())];
            lines.extend(refusals.iter().map(|refusal| refusal_line(loader, refusal)));
            lines.push(fl!(loader, "archive-refused-nothing-done"));
            lines.join("\n")
        }
        ArchiveError::Download { app_id, source } => fl!(
            loader,
            "archive-download-failed",
            app = app_id.to_string(),
            detail = engine_cause_text(loader, &source.cause())
        ),
        ArchiveError::DestinationNotEmpty(path) => fl!(
            loader,
            "archive-destination-not-empty",
            path = path.display().to_string()
        ),
        ArchiveError::ManifestMissing(path) => fl!(
            loader,
            "archive-manifest-missing",
            path = path.display().to_string()
        ),
        ArchiveError::ManifestFormat { found, supported } => fl!(
            loader,
            "archive-manifest-format",
            found = found.to_string(),
            min = MIN_MANIFEST_FORMAT.to_string(),
            expected = supported.to_string()
        ),
        ArchiveError::Engine(source) => engine_cause_text(loader, &source.cause()),
    }
}

/// One line of a refusal: the application and why, indented.
fn refusal_line(loader: &FluentLanguageLoader, refusal: &Refusal) -> String {
    fl!(
        loader,
        "archive-refusal",
        app = refusal.app_id.to_string(),
        reason = refusal_reason_text(loader, &refusal.reason)
    )
}

/// Why one application stops an archive, as a clause that follows its name.
fn refusal_reason_text(loader: &FluentLanguageLoader, reason: &RefusalReason) -> String {
    match reason {
        RefusalReason::Skipped(SkipReason::NoSupportedSource) => {
            fl!(loader, "archive-reason-no-vendor-url")
        }
        RefusalReason::Skipped(skipped) => skip_text(loader, skipped),
        RefusalReason::NotPacked => fl!(loader, "archive-reason-not-packed"),
        RefusalReason::UrlChanged { packed, current } => fl!(
            loader,
            "archive-reason-url-changed",
            packed = packed.clone(),
            current = current.clone()
        ),
        RefusalReason::UnsafeFileName { file } => {
            fl!(
                loader,
                "archive-reason-unsafe-file-name",
                file = file.clone()
            )
        }
        RefusalReason::FileMissing { file } => {
            fl!(loader, "archive-reason-file-missing", file = file.clone())
        }
        RefusalReason::Unreadable { detail } => {
            fl!(loader, "archive-reason-unreadable", detail = detail.clone())
        }
        RefusalReason::ReparsePoint { file } => {
            fl!(loader, "archive-reason-reparse-point", file = file.clone())
        }
        RefusalReason::Changed { expected, actual } => fl!(
            loader,
            "archive-reason-changed",
            expected = expected.to_string(),
            actual = actual.to_string()
        ),
        RefusalReason::PinMismatch { expected, actual } => fl!(
            loader,
            "archive-reason-pin-mismatch",
            expected = expected.to_string(),
            actual = actual.to_string()
        ),
        RefusalReason::NotAnInstaller { found } => fl!(
            loader,
            "archive-reason-bad-signature",
            found = content_kind_text(loader, *found)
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

/// Why a removal was handed back to the person, as a clause.
#[must_use]
pub fn removal_blocker_text(loader: &FluentLanguageLoader, blocker: &RemovalBlocker) -> String {
    match blocker {
        RemovalBlocker::NotInstalledByThisRun => {
            fl!(loader, "removal-blocker-not-installed-by-this-run")
        }
        RemovalBlocker::MethodNotRecorded => fl!(loader, "removal-blocker-method-not-recorded"),
        RemovalBlocker::PublishesNoQuietCommand => {
            fl!(loader, "removal-blocker-publishes-no-quiet-command")
        }
        RemovalBlocker::PublishesNoMethod => fl!(loader, "removal-blocker-publishes-no-method"),
        RemovalBlocker::ManagerNotSupported { manager } => fl!(
            loader,
            "removal-blocker-manager-not-supported",
            manager = manager.clone()
        ),
        RemovalBlocker::NeedsElevation => fl!(loader, "removal-blocker-needs-elevation"),
        RemovalBlocker::RegistryNotRead => fl!(loader, "removal-blocker-registry-not-read"),
        RemovalBlocker::RegistrationNotFound => {
            fl!(loader, "removal-blocker-registration-not-found")
        }
        RemovalBlocker::RegistrationChanged => fl!(loader, "removal-blocker-registration-changed"),
        RemovalBlocker::WeakEvidence => fl!(loader, "removal-blocker-weak-evidence"),
        RemovalBlocker::RegisteredForOneAccount => {
            fl!(loader, "removal-blocker-registered-for-one-account")
        }
        RemovalBlocker::ProgramNotAFullPath => {
            fl!(loader, "removal-blocker-program-not-a-full-path")
        }
        RemovalBlocker::ProgramOutsideProtectedFolders => {
            fl!(loader, "removal-blocker-program-outside-protected-folders")
        }
        RemovalBlocker::IdentifierNotPlain => fl!(loader, "removal-blocker-identifier-not-plain"),
        RemovalBlocker::RecordChanged => fl!(loader, "removal-blocker-record-changed"),
        RemovalBlocker::OnlyTheFamilyMatches => {
            fl!(loader, "removal-blocker-only-the-family-matches")
        }
        RemovalBlocker::ListingChanged => fl!(loader, "removal-blocker-listing-changed"),
        RemovalBlocker::NotRemovedForTheComputer => {
            fl!(loader, "removal-blocker-not-removed-for-the-computer")
        }
        RemovalBlocker::NotFoundByWinget => fl!(loader, "removal-blocker-not-found-by-winget"),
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
        DetectionObstacle::Unknown => fl!(loader, "detection-obstacle-unknown"),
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
        DetectionFailure::UnsupportedPlatform => {
            fl!(loader, "detection-failure-unsupported-platform")
        }
        DetectionFailure::Other { detail } => {
            fl!(loader, "detection-failure-other", detail = detail.clone())
        }
        DetectionFailure::Unknown => fl!(loader, "detection-failure-unknown"),
    }
}

/// Why detection could not decide, as a clause.
#[must_use]
pub fn detection_blocker_text(loader: &FluentLanguageLoader, blocker: &DetectionBlocker) -> String {
    match blocker {
        DetectionBlocker::Unsupported { obstacle } => detection_obstacle_text(loader, *obstacle),
        DetectionBlocker::Failed { failure } => detection_failure_text(loader, failure),
        DetectionBlocker::Unknown => fl!(loader, "detection-blocker-unknown"),
    }
}

/// Why an operation failed, as a clause that follows "failed:".
///
/// It words the typed cause. The free-text `detail` the engine also writes is for the logs
/// and is not shown here.
#[must_use]
pub fn failure_cause_text(loader: &FluentLanguageLoader, cause: &FailureCause) -> String {
    match cause {
        FailureCause::NotInCatalog => fl!(loader, "failure-cause-not-in-catalog"),
        FailureCause::NotInstalled => fl!(loader, "failure-cause-not-detected"),
        FailureCause::DetectionInconclusive { blocker } => fl!(
            loader,
            "failure-cause-detection-inconclusive",
            blocker = detection_blocker_text(loader, blocker)
        ),
        FailureCause::ElevationRequired => fl!(loader, "failure-cause-elevation-required"),
        FailureCause::SourceNotSupported { source } => fl!(
            loader,
            "failure-cause-source-not-supported",
            source = source_kind_text(loader, *source)
        ),
        FailureCause::InstallerNotObtained { refusal } => fl!(
            loader,
            "failure-cause-not-obtained",
            refusal = acquisition_refusal_text(loader, refusal)
        ),
        FailureCause::DriverCouldNotStart { refusal } => fl!(
            loader,
            "failure-cause-could-not-start",
            refusal = start_refusal_text(loader, refusal)
        ),
        FailureCause::ProgramFailed { what_ran, after } => fl!(
            loader,
            "failure-cause-program-failed",
            program = what_ran_text(loader, *what_ran),
            after = post_run_detection_text(loader, after)
        ),
        FailureCause::Unknown => fl!(loader, "failure-cause-unknown"),
    }
}

/// Why an installer could not be obtained, as a clause.
#[must_use]
pub fn acquisition_refusal_text(
    loader: &FluentLanguageLoader,
    refusal: &AcquisitionRefusal,
) -> String {
    match refusal {
        AcquisitionRefusal::AddressRefused => fl!(loader, "acquisition-refusal-address-refused"),
        AcquisitionRefusal::Unreachable => fl!(loader, "acquisition-refusal-unreachable"),
        AcquisitionRefusal::ServerRefused => fl!(loader, "acquisition-refusal-server-refused"),
        AcquisitionRefusal::NotAnInstaller => fl!(loader, "acquisition-refusal-not-runnable"),
        AcquisitionRefusal::TooLarge => fl!(loader, "acquisition-refusal-too-large"),
        AcquisitionRefusal::DigestMismatch => fl!(loader, "acquisition-refusal-digest-mismatch"),
        AcquisitionRefusal::NotSaved { failure } => fl!(
            loader,
            "acquisition-refusal-not-saved",
            failure = io_failure_kind_text(loader, failure)
        ),
        AcquisitionRefusal::NotDownloaded => fl!(loader, "acquisition-refusal-not-downloaded"),
        AcquisitionRefusal::Unknown => fl!(loader, "acquisition-refusal-unknown"),
    }
}

/// Why a program could not be started or finished, as a clause.
#[must_use]
pub fn start_refusal_text(loader: &FluentLanguageLoader, refusal: &StartRefusal) -> String {
    match refusal {
        StartRefusal::CouldNotStart { failure } => fl!(
            loader,
            "start-refusal-could-not-start",
            failure = io_failure_kind_text(loader, failure)
        ),
        StartRefusal::TimedOut { seconds } => timed_out_text(loader, *seconds),
        StartRefusal::NeedsWindow { obstacle } => fl!(
            loader,
            "start-refusal-needs-window",
            obstacle = unattended_obstacle_text(loader, *obstacle)
        ),
        StartRefusal::LogUnavailable { failure } => fl!(
            loader,
            "start-refusal-log-unavailable",
            failure = io_failure_kind_text(loader, failure)
        ),
        StartRefusal::NoInstallerFile => fl!(loader, "start-refusal-no-file"),
        StartRefusal::UpdateNotSupported => fl!(loader, "start-refusal-update-not-supported"),
        StartRefusal::Unknown => fl!(loader, "start-refusal-unknown"),
    }
}

/// A program stopped for running longer than the limit, as a clause.
fn timed_out_text(loader: &FluentLanguageLoader, seconds: u64) -> String {
    fl!(loader, "start-refusal-timed-out", seconds = seconds)
}

/// What the operating system said about a file or a program, as a clause. The system's own
/// words are shown as they came.
#[must_use]
pub fn io_failure_kind_text(loader: &FluentLanguageLoader, failure: &IoFailureKind) -> String {
    match failure {
        IoFailureKind::NotFound => fl!(loader, "io-failure-not-found"),
        IoFailureKind::PermissionDenied => fl!(loader, "io-failure-denied"),
        IoFailureKind::Other { detail } => {
            fl!(loader, "io-failure-other", detail = detail.clone())
        }
        IoFailureKind::Unknown => fl!(loader, "io-failure-unknown"),
    }
}

/// What detection said after a program ran and failed, as a clause.
#[must_use]
pub fn post_run_detection_text(loader: &FluentLanguageLoader, after: &PostRunDetection) -> String {
    match after {
        PostRunDetection::Inconclusive { blocker } => fl!(
            loader,
            "post-run-inconclusive",
            blocker = detection_blocker_text(loader, blocker)
        ),
        PostRunDetection::NotFoundAfterwards => fl!(loader, "post-run-not-found"),
        PostRunDetection::VersionsRead { before, after } => {
            let reading = |version: &Option<Version>| {
                version
                    .as_ref()
                    .map_or_else(|| fl!(loader, "post-run-no-version"), ToString::to_string)
            };
            fl!(
                loader,
                "post-run-versions",
                before = reading(before),
                after = reading(after)
            )
        }
        PostRunDetection::Unknown => fl!(loader, "post-run-unknown"),
    }
}

/// Which program ran, as a noun phrase.
#[must_use]
pub fn what_ran_text(loader: &FluentLanguageLoader, what_ran: WhatRan) -> String {
    match what_ran {
        WhatRan::Winget => fl!(loader, "what-ran-winget"),
        WhatRan::Chocolatey => fl!(loader, "what-ran-chocolatey"),
        WhatRan::Msiexec => fl!(loader, "what-ran-msiexec"),
        WhatRan::DownloadedInstaller => fl!(loader, "what-ran-downloaded-file"),
        WhatRan::Unknown => fl!(loader, "what-ran-unknown"),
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
            source = source_kind_text(loader, *source)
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
        source = receipt_source_text(loader, operation.source),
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
/// application left out with its reason, then the summary.
///
/// It shares the `plan-skipped-*` vocabulary with [`plan_report`] and nothing else: the
/// `install-*` and `plan-operations-*` messages say "to install", which would be false
/// here. `check` says what became of the question to winget: when it gave no answer, the
/// report says first that what follows is not an answer about whether anything is up to
/// date; when it was never asked, a sentence says so. Neither claims that nothing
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
        // `detail` is the engine's English for the logs: the sentence comes from `cause`.
        OperationOutcome::Failed {
            exit_code: Some(code),
            cause,
            ..
        } => fl!(
            loader,
            "outcome-failed-code",
            code = (*code),
            detail = failure_cause_text(loader, cause)
        ),
        OperationOutcome::Failed {
            exit_code: None,
            cause,
            ..
        } => fl!(
            loader,
            "outcome-failed",
            detail = failure_cause_text(loader, cause)
        ),
        OperationOutcome::Skipped { reason } => {
            fl!(
                loader,
                "outcome-skipped",
                reason = skip_text(loader, reason)
            )
        }
        OperationOutcome::Updated { from, to } => fl!(
            loader,
            "outcome-updated",
            from = from.to_string(),
            to = to.to_string()
        ),
        OperationOutcome::UpdatedPendingRestart { before, after } => {
            pending_restart_text(loader, before.as_ref(), after.as_ref())
        }
        OperationOutcome::UpdateDidNotMove { before, after } => fl!(
            loader,
            "outcome-update-did-not-move",
            before = before.to_string(),
            after = after.to_string()
        ),
        OperationOutcome::UpdateMovedBackwards { from, to } => fl!(
            loader,
            "outcome-update-moved-backwards",
            from = from.to_string(),
            to = to.to_string()
        ),
        OperationOutcome::UpdatedButNotDetected { before } => match before {
            Some(before) => fl!(
                loader,
                "outcome-update-not-detected-before",
                before = before.to_string()
            ),
            None => fl!(loader, "outcome-update-not-detected"),
        },
        OperationOutcome::UpdateUnverified {
            before,
            after,
            blocker,
        } => unverified_text(loader, before.as_ref(), after.as_ref(), blocker.as_ref()),
    }
}

/// The clause for an update that winget reported and that waits for a restart.
///
/// The wording follows which readings exist. It never claims a move the program did not read,
/// and it never denies a reading it did: when both readings exist and the second is newer, the
/// restart is said to finish the job and the move is named, instead of saying that the new
/// version cannot be read.
fn pending_restart_text(
    loader: &FluentLanguageLoader,
    before: Option<&Version>,
    after: Option<&Version>,
) -> String {
    match (before, after) {
        (None, None) => fl!(loader, "outcome-updated-pending-restart-none"),
        (Some(before), None) => fl!(
            loader,
            "outcome-updated-pending-restart-before",
            before = before.to_string()
        ),
        (None, Some(after)) => fl!(
            loader,
            "outcome-updated-pending-restart-after",
            after = after.to_string()
        ),
        (Some(before), Some(after)) if after.is_newer_than(before) => fl!(
            loader,
            "outcome-updated-pending-restart-moved",
            before = before.to_string(),
            after = after.to_string()
        ),
        (Some(before), Some(after)) => fl!(
            loader,
            "outcome-updated-pending-restart-both",
            before = before.to_string(),
            after = after.to_string()
        ),
    }
}

/// The clause for an update that could not be judged.
///
/// The wording follows which readings exist; the verdict itself is never decided here.
///
/// A named `blocker` wins over the readings: the executor only sets it when detection could
/// not look afterwards, so there is no second reading to describe, and the obstacle is the
/// thing the person needs to see.
fn unverified_text(
    loader: &FluentLanguageLoader,
    before: Option<&Version>,
    after: Option<&Version>,
    blocker: Option<&DetectionBlocker>,
) -> String {
    if let Some(blocker) = blocker {
        return match before {
            Some(before) => fl!(
                loader,
                "outcome-update-unverified-blocker-before",
                before = before.to_string(),
                blocker = detection_blocker_text(loader, blocker)
            ),
            None => fl!(
                loader,
                "outcome-update-unverified-blocker",
                blocker = detection_blocker_text(loader, blocker)
            ),
        };
    }
    match (before, after) {
        (None, None) => fl!(loader, "outcome-update-unverified-none"),
        (Some(before), None) => fl!(
            loader,
            "outcome-update-unverified-before",
            before = before.to_string()
        ),
        (None, Some(after)) => fl!(
            loader,
            "outcome-update-unverified-after",
            after = after.to_string()
        ),
        (Some(before), Some(after)) => fl!(
            loader,
            "outcome-update-unverified-both",
            before = before.to_string(),
            after = after.to_string()
        ),
    }
}

/// The line for one event of a run, or nothing for an event that is not worth a line.
///
/// `kind` is the kind of the plan being carried out: the messages that name the verb exist
/// once for an installation and once for an update, and an update run must never print the
/// installation ones. The messages that name no verb are shared.
#[must_use]
pub fn progress_text(
    loader: &FluentLanguageLoader,
    kind: OperationKind,
    event: &ProgressEvent,
    names: &BTreeMap<AppId, String>,
) -> Option<String> {
    let update = kind == OperationKind::Update;
    let name = |id: &AppId| names.get(id).cloned().unwrap_or_else(|| id.to_string());
    match event {
        ProgressEvent::OperationStarted {
            index,
            total,
            app_name,
            ..
        } => Some(if update {
            fl!(
                loader,
                "update-progress-started",
                index = (index + 1),
                total = (*total),
                name = app_name.clone()
            )
        } else {
            fl!(
                loader,
                "install-progress-started",
                index = (index + 1),
                total = (*total),
                name = app_name.clone()
            )
        }),
        ProgressEvent::Retrying {
            app_id,
            attempt,
            of,
        } => Some(if update {
            fl!(
                loader,
                "update-progress-retrying",
                name = name(app_id),
                attempt = (*attempt),
                of = (*of)
            )
        } else {
            fl!(
                loader,
                "install-progress-retrying",
                name = name(app_id),
                attempt = (*attempt),
                of = (*of)
            )
        }),
        ProgressEvent::WaitingForDetection { app_id, attempt } => Some(if update {
            fl!(
                loader,
                "update-progress-waiting",
                name = name(app_id),
                attempt = (*attempt)
            )
        } else {
            fl!(
                loader,
                "install-progress-waiting",
                name = name(app_id),
                attempt = (*attempt)
            )
        }),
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
            ResumeReason::RestartStarted { app_id } if update => {
                fl!(loader, "update-stopped-restart", name = name(app_id))
            }
            ResumeReason::RestartStarted { app_id } => {
                fl!(loader, "install-stopped-restart", name = name(app_id))
            }
            ResumeReason::Interrupted => fl!(loader, "install-stopped-interrupted"),
            // No production path reaches this arm: the reason of a `Stopped` event always
            // comes from the state the executor built in memory a moment earlier, and the
            // executor constructs only `Interrupted` and `RestartStarted`. `Unknown` exists
            // for a reason read back from a file, which never travels through this event.
            ResumeReason::Unknown => fl!(loader, "install-stopped-unknown"),
        }),
        ProgressEvent::RunStarted { .. } | ProgressEvent::Finished { .. } => None,
    }
}

/// What a run says about the plan it did not finish: what is left, when a stop was asked
/// for, and where the resume state was saved. A restart says only where; a stop asked for
/// by the user also names what was not installed (or not updated, for an update run) and how
/// to pick it up. Nothing for a run that finished.
#[must_use]
pub fn stop_lines(
    loader: &FluentLanguageLoader,
    kind: OperationKind,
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
        lines.push(if kind == OperationKind::Update {
            fl!(
                loader,
                "update-stopped-left",
                count = left.len(),
                apps = left.join(", "),
                ids = update_command_ids(&state.remaining)
            )
        } else {
            fl!(
                loader,
                "install-stopped-left",
                count = left.len(),
                apps = left.join(", ")
            )
        });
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

/// The identifiers to put after `winforge update`, space separated.
#[must_use]
pub fn update_command_ids(remaining: &[AppId]) -> String {
    remaining
        .iter()
        .map(AppId::as_str)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The summary line of an update run: how many were updated, how many could not be verified
/// and how many failed.
///
/// An outcome that is neither a success nor a failure is counted as not verified, so that a
/// run holding only such outcomes does not read as "0 updated, 0 failed".
#[must_use]
pub fn update_summary(loader: &FluentLanguageLoader, receipt: &Receipt) -> String {
    fl!(
        loader,
        "update-summary",
        updated = receipt.succeeded(),
        unverified = not_verified(receipt),
        failed = receipt.failed()
    )
}

/// How many entries ended as neither a success nor a failure.
#[must_use]
pub fn not_verified(receipt: &Receipt) -> usize {
    receipt
        .entries
        .iter()
        .filter(|entry| !entry.outcome.is_success() && !entry.outcome.is_failure())
        .count()
}

/// The sentence that says a saved update run is waiting and that `winforge resume` will not
/// continue it, naming the command that updates what is left.
#[must_use]
pub fn resume_update_refused(
    loader: &FluentLanguageLoader,
    state: &ResumeState,
    catalog: &Catalog,
) -> String {
    let apps: Vec<String> = state
        .remaining
        .iter()
        .map(|id| display_name(catalog, id))
        .collect();
    fl!(
        loader,
        "resume-update-refused",
        id = state.plan_id.to_string(),
        stopped = moment_text(loader, &state.stopped_at),
        reason = resume_reason_text(loader, &state.reason, catalog),
        count = state.remaining.len(),
        apps = apps.join(", "),
        ids = update_command_ids(&state.remaining)
    )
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
        DownloadEvent::Failed { app_id, cause } => Some(fl!(
            loader,
            "download-failed",
            name = name(app_id),
            message = engine_cause_text(loader, cause)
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
            fl!(
                loader,
                "update-prefers-source",
                source = receipt_source_text(loader, *kind)
            )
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
        // Whatever the registration published is shown, so that a method which cannot be run
        // is still listed with its command. A new method must be decided here.
        UninstallMethod::WindowsInstaller { .. }
        | UninstallMethod::QuietCommand { .. }
        | UninstallMethod::PackageManager { .. }
        | UninstallMethod::None => record.uninstall_string.clone(),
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
    } else {
        lines.push(fl!(loader, "receipt-unfinished"));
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
        lines.push(format!("{DETAIL_INDENT}{}", duration_line(loader, entry)));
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
    lines.push(receipt_summary(loader, receipt));
    // Decided from the outcomes themselves, so that an update never says "installing" and a
    // receipt that holds both kinds says both sentences. `Receipt::restart_pending` is the
    // union of the two conditions below.
    if receipt.entries.iter().any(|entry| {
        matches!(
            entry.outcome,
            OperationOutcome::InstalledPendingRestart { .. }
        )
    }) {
        lines.push(fl!(loader, "receipt-restart-pending"));
    }
    if receipt.entries.iter().any(|entry| {
        matches!(
            entry.outcome,
            OperationOutcome::UpdatedPendingRestart { .. }
        )
    }) {
        lines.push(fl!(loader, "update-restart-pending"));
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

/// Whether a receipt is made of updates and of nothing else.
///
/// Relies on one assumption, which `plan_kind` enforces upstream: a plan holds one kind of
/// operation, so a receipt does too. The test is still written to hold when that stops being
/// true: a receipt with no entries has no kind to speak of, and a future receipt that mixes
/// kinds is neither, so both are not an update receipt and fall back to the neutral wording
/// instead of panicking or picking a kind by guess.
fn is_update_receipt(receipt: &Receipt) -> bool {
    !receipt.entries.is_empty()
        && receipt
            .entries
            .iter()
            .all(|entry| entry.kind == OperationKind::Update)
}

/// The counts a receipt shows, in the vocabulary of what the receipt holds.
///
/// Every receipt shows its not-verified count when it has one: a receipt whose entries all
/// ended unverified must not read "0 succeeded, 0 failed". An update receipt speaks of
/// updates; any other receipt with nothing unverified keeps the plain succeeded and failed
/// count, and only a receipt that mixes kinds can hold an unverified entry without being an
/// update receipt.
fn receipt_counts(loader: &FluentLanguageLoader, receipt: &Receipt, row: bool) -> String {
    if is_update_receipt(receipt) {
        return if row {
            fl!(
                loader,
                "receipts-row-counts-update",
                updated = receipt.succeeded(),
                unverified = not_verified(receipt),
                failed = receipt.failed()
            )
        } else {
            update_summary(loader, receipt)
        };
    }
    let unverified = not_verified(receipt);
    match (unverified > 0, row) {
        (false, true) => fl!(
            loader,
            "receipts-row-counts",
            succeeded = receipt.succeeded(),
            failed = receipt.failed()
        ),
        (false, false) => fl!(
            loader,
            "receipt-summary",
            succeeded = receipt.succeeded(),
            failed = receipt.failed()
        ),
        (true, true) => fl!(
            loader,
            "receipts-row-counts-unverified",
            succeeded = receipt.succeeded(),
            unverified = unverified,
            failed = receipt.failed()
        ),
        (true, false) => fl!(
            loader,
            "receipt-summary-unverified",
            succeeded = receipt.succeeded(),
            unverified = unverified,
            failed = receipt.failed()
        ),
    }
}

/// The summary line at the foot of `receipts show`.
fn receipt_summary(loader: &FluentLanguageLoader, receipt: &Receipt) -> String {
    receipt_counts(loader, receipt, false)
}

/// One row per receipt, for `receipts list`.
#[must_use]
pub fn receipt_row(loader: &FluentLanguageLoader, receipt: &Receipt) -> Vec<String> {
    vec![
        receipt.plan_id.to_string(),
        moment_text(loader, &receipt.started_at),
        receipt_counts(loader, receipt, true),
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
        ResumeReason::Unknown => fl!(loader, "resume-reason-unknown"),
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

/// The sentence of `resume --forget`: which saved run is set aside, and the name its file is
/// kept under. The applications are named by identifier, as no catalog has been read.
#[must_use]
pub fn resume_forgotten(loader: &FluentLanguageLoader, state: &ResumeState) -> String {
    let apps: Vec<&str> = state.remaining.iter().map(AppId::as_str).collect();
    fl!(
        loader,
        "resume-forgotten",
        id = state.plan_id.to_string(),
        stopped = moment_text(loader, &state.stopped_at),
        count = state.remaining.len(),
        apps = apps.join(", "),
        file = format!("{}{TAKEN_UP_SUFFIX}", state.plan_id)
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
        profiles = catalog.profiles().count(),
        settings = catalog.settings().count()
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

/// What the catalog was being asked to name, as a noun phrase.
fn identifier_kind_text(loader: &FluentLanguageLoader, kind: IdentifierKind) -> String {
    match kind {
        IdentifierKind::Application => fl!(loader, "identifier-kind-application"),
        IdentifierKind::Category => fl!(loader, "identifier-kind-category"),
        IdentifierKind::Profile => fl!(loader, "identifier-kind-profile"),
    }
}

/// A name a profile holds twice in one of its lists, with what to do about it.
fn named_twice_text(
    loader: &FluentLanguageLoader,
    path: &Path,
    list: ProfileList,
    name: &str,
) -> String {
    let path = path.display().to_string();
    let name = name.to_owned();
    match list {
        ProfileList::Application => fl!(
            loader,
            "core-error-named-twice-application",
            path = path,
            name = name
        ),
        ProfileList::Setting => fl!(
            loader,
            "core-error-named-twice-setting",
            path = path,
            name = name
        ),
        ProfileList::Parent => fl!(
            loader,
            "core-error-named-twice-parent",
            path = path,
            name = name
        ),
    }
}

/// An application file that asks for a minimum version of a dependency.
fn min_version_text(loader: &FluentLanguageLoader, path: &Path, app_id: &AppId) -> String {
    fl!(
        loader,
        "core-error-min-version",
        path = path.display().to_string(),
        app_id = app_id.to_string()
    )
}

/// A catalog or profile file whose format number this build does not read. A kind of file that
/// has a single format is not told about a range.
fn file_format_text(loader: &FluentLanguageLoader, path: &Path, found: u32, newest: u32) -> String {
    let path = path.display().to_string();
    if newest == OLDEST_FILE_FORMAT {
        fl!(
            loader,
            "core-error-format-one",
            path = path,
            found = u64::from(found),
            expected = u64::from(newest)
        )
    } else {
        fl!(
            loader,
            "core-error-format-range",
            path = path,
            found = u64::from(found),
            min = u64::from(OLDEST_FILE_FORMAT),
            expected = u64::from(newest)
        )
    }
}

/// Why an identifier was refused, as a clause about the text that was refused.
fn identifier_refusal_text(loader: &FluentLanguageLoader, reason: IdentifierRefusal) -> String {
    match reason {
        IdentifierRefusal::Empty => fl!(loader, "identifier-refusal-empty"),
        IdentifierRefusal::TooLong => fl!(loader, "identifier-refusal-too-long"),
        IdentifierRefusal::ForbiddenCharacter => {
            fl!(loader, "identifier-refusal-forbidden-character")
        }
        IdentifierRefusal::EdgeSeparator => fl!(loader, "identifier-refusal-edge-separator"),
    }
}

/// The profile names of a closed cycle, without the repeated last one, and the name the
/// cycle comes back to. A chain that is not closed is shown whole.
fn profile_cycle_parts(chain: &[String]) -> (String, String) {
    let names = match chain {
        [first, .., last] if first == last => &chain[..chain.len() - 1],
        _ => chain,
    };
    (names.join(", "), names.first().cloned().unwrap_or_default())
}

/// What went wrong in the catalog, as a sentence that stands on its own.
///
/// The frames `error-profile`, `receipts-unreadable` and `resume-unreadable` no longer name
/// the file, so a cause that can reach them must name it in its own sentence.
///
/// The detail of a read or a parse failure is the file system's or the parser's own
/// message and is inserted as it came. The names of an unorderable set are listed as the
/// core reports them and are never described as a cycle: the core does not say they form
/// one.
#[must_use]
pub fn core_cause_text(loader: &FluentLanguageLoader, cause: &CoreCause) -> String {
    match cause {
        CoreCause::InvalidIdentifier {
            kind,
            value,
            reason,
        } => fl!(
            loader,
            "core-error-invalid-identifier",
            value = value.clone(),
            kind = identifier_kind_text(loader, *kind),
            reason = identifier_refusal_text(loader, *reason)
        ),
        CoreCause::PriorityOutOfRange { value } => {
            fl!(
                loader,
                "core-error-priority-out-of-range",
                value = u64::from(*value)
            )
        }
        CoreCause::Read { path, kind, detail } => {
            let path = path.display().to_string();
            match kind {
                std::io::ErrorKind::NotFound => {
                    fl!(loader, "core-error-read-not-found", path = path)
                }
                std::io::ErrorKind::PermissionDenied => {
                    fl!(loader, "core-error-read-denied", path = path)
                }
                _ => fl!(
                    loader,
                    "core-error-read",
                    path = path,
                    detail = detail.clone()
                ),
            }
        }
        CoreCause::Parse { path, detail } => fl!(
            loader,
            "core-error-parse",
            path = path.display().to_string(),
            detail = detail.clone()
        ),
        CoreCause::NamedTwice { path, list, name } => named_twice_text(loader, path, *list, name),
        CoreCause::MinVersionNotSupported { path, app_id } => {
            min_version_text(loader, path, app_id)
        }
        CoreCause::Format {
            path,
            found,
            newest,
        } => file_format_text(loader, path, *found, *newest),
        CoreCause::DuplicateApplication { app_id } => fl!(
            loader,
            "core-error-duplicate-application",
            app_id = app_id.to_string()
        ),
        CoreCause::UnknownApplication { app_id } => fl!(
            loader,
            "core-error-unknown-application",
            app_id = app_id.to_string()
        ),
        CoreCause::UnknownProfile { name } => {
            fl!(loader, "core-error-unknown-profile", name = name.clone())
        }
        CoreCause::ProfileCycle { chain } => {
            let (profiles, first) = profile_cycle_parts(chain);
            fl!(
                loader,
                "core-error-profile-cycle",
                profiles = profiles,
                first = first
            )
        }
        CoreCause::DependencyOrderImpossible { unorderable } => fl!(
            loader,
            "core-error-dependency-order-impossible",
            unorderable = unorderable.join(", ")
        ),
        CoreCause::MissingEmbeddedFile { name } => {
            fl!(
                loader,
                "core-error-missing-embedded-file",
                name = name.clone()
            )
        }
        CoreCause::EmbeddedCatalogEmpty { directory } => fl!(
            loader,
            "core-error-embedded-catalog-empty",
            directory = directory.clone()
        ),
    }
}

/// The detail of a failure inside a sentence that already names the value and the kind of
/// identifier: for a refused identifier only the reason, so that the value is not said
/// twice, and for any other cause the whole sentence.
fn core_detail_text(loader: &FluentLanguageLoader, error: &CoreError) -> String {
    match error.cause() {
        CoreCause::InvalidIdentifier { reason, .. } => identifier_refusal_text(loader, reason),
        cause => core_cause_text(loader, &cause),
    }
}

/// What the engine was doing to a path, as the start of a sentence about its failure.
fn io_action_text(loader: &FluentLanguageLoader, action: IoAction, path: &Path) -> String {
    let path = path.display().to_string();
    match action {
        IoAction::Create => fl!(loader, "io-action-create", path = path),
        IoAction::Save => fl!(loader, "io-action-save", path = path),
        IoAction::Write => fl!(loader, "io-action-write", path = path),
        IoAction::List => fl!(loader, "io-action-list", path = path),
        IoAction::MarkDone => fl!(loader, "io-action-mark-done", path = path),
        IoAction::Read => fl!(loader, "io-action-read", path = path),
        IoAction::Share => fl!(loader, "io-action-share", path = path),
        IoAction::Open => fl!(loader, "io-action-open", path = path),
    }
}

/// Why a download address was refused before any request was made, as a clause.
fn url_refusal_text(loader: &FluentLanguageLoader, reason: UrlRefusal) -> String {
    match reason {
        UrlRefusal::NoScheme => fl!(loader, "url-refusal-no-scheme"),
        UrlRefusal::UnsupportedScheme => fl!(loader, "url-refusal-unsupported-scheme"),
        UrlRefusal::UserInfo => fl!(loader, "url-refusal-user-info"),
        UrlRefusal::Ipv6Host => fl!(loader, "url-refusal-ipv6-host"),
        UrlRefusal::InvalidPort => fl!(loader, "url-refusal-invalid-port"),
        UrlRefusal::NoHost => fl!(loader, "url-refusal-no-host"),
    }
}

/// Where an application can be installed from, as a noun phrase.
fn source_kind_text(loader: &FluentLanguageLoader, kind: SourceKind) -> String {
    match kind {
        SourceKind::Winget => fl!(loader, "source-kind-winget"),
        SourceKind::Chocolatey => fl!(loader, "source-kind-chocolatey"),
        SourceKind::Store => fl!(loader, "source-kind-store"),
        SourceKind::Direct => fl!(loader, "source-kind-direct"),
        SourceKind::WindowsFeature => fl!(loader, "source-kind-windows-feature"),
    }
}

/// Where an application came from, in the compact line of a receipt: a short name, because
/// the line also holds an identifier and a duration. A sentence about an error uses
/// [`source_kind_text`], which reads better on its own.
fn receipt_source_text(loader: &FluentLanguageLoader, kind: SourceKind) -> String {
    match kind {
        SourceKind::Winget => fl!(loader, "receipt-source-winget"),
        SourceKind::Chocolatey => fl!(loader, "receipt-source-chocolatey"),
        SourceKind::Store => fl!(loader, "receipt-source-store"),
        SourceKind::Direct => fl!(loader, "receipt-source-direct"),
        SourceKind::WindowsFeature => fl!(loader, "receipt-source-windows-feature"),
    }
}

/// What the first bytes of a download say it is, as a noun phrase.
fn content_kind_text(loader: &FluentLanguageLoader, kind: ContentKind) -> String {
    match kind {
        ContentKind::PortableExecutable => fl!(loader, "content-kind-portable-executable"),
        ContentKind::WindowsInstallerPackage => {
            fl!(loader, "content-kind-windows-installer-package")
        }
        ContentKind::Html => fl!(loader, "content-kind-html"),
        ContentKind::Archive => fl!(loader, "content-kind-archive"),
        ContentKind::Unrecognised => fl!(loader, "content-kind-unrecognised"),
    }
}

/// Why bytes were refused, as a clause.
///
/// A kind that is found and was not expected is said as that and nothing more: the found
/// kind can itself be an installer, so the clause never says the file looks like one or
/// does not.
fn installer_refusal_text(loader: &FluentLanguageLoader, refusal: &InstallerRefusal) -> String {
    match refusal {
        InstallerRefusal::DeclaredWebPage { media } => fl!(
            loader,
            "installer-refusal-declared-web-page",
            media = media.clone()
        ),
        InstallerRefusal::DeclaredText { media } => fl!(
            loader,
            "installer-refusal-declared-text",
            media = media.clone()
        ),
        InstallerRefusal::WrongKind {
            found,
            expected,
            media,
        } => {
            let expected_kinds: Vec<String> = expected
                .iter()
                .map(|kind| content_kind_text(loader, *kind))
                .collect();
            let reason = fl!(
                loader,
                "installer-refusal-wrong-kind",
                count = expected_kinds.len(),
                found = content_kind_text(loader, *found),
                expected = expected_kinds.join(", ")
            );
            match media {
                Some(media) => fl!(
                    loader,
                    "installer-refusal-wrong-kind-declared",
                    reason = reason,
                    media = media.clone()
                ),
                None => reason,
            }
        }
    }
}

/// A failure on a path, in a sentence of its own for the two kinds a person can act on.
fn io_failure_text(
    loader: &FluentLanguageLoader,
    action: IoAction,
    path: &Path,
    kind: std::io::ErrorKind,
    detail: &str,
) -> String {
    let action = io_action_text(loader, action, path);
    match kind {
        std::io::ErrorKind::NotFound => fl!(loader, "engine-error-io-not-found", action = action),
        std::io::ErrorKind::PermissionDenied => {
            fl!(loader, "engine-error-io-denied", action = action)
        }
        _ => fl!(
            loader,
            "engine-error-io",
            action = action,
            detail = detail.to_owned()
        ),
    }
}

/// A JSON failure, naming the line and the column only when the failure is about the text:
/// both are 0 when it is not.
fn json_failure_text(
    loader: &FluentLanguageLoader,
    path: &Path,
    line: usize,
    column: usize,
    detail: &str,
) -> String {
    let path = path.display().to_string();
    let detail = detail.to_owned();
    if line == 0 || column == 0 {
        return fl!(loader, "engine-error-json", path = path, detail = detail);
    }
    fl!(
        loader,
        "engine-error-json-at",
        path = path,
        line = u64::try_from(line).unwrap_or(u64::MAX),
        column = u64::try_from(column).unwrap_or(u64::MAX),
        detail = detail
    )
}

/// A program that could not be started, in a sentence of its own for the two kinds a
/// person can act on.
fn spawn_failure_text(
    loader: &FluentLanguageLoader,
    program: &str,
    kind: std::io::ErrorKind,
    detail: &str,
) -> String {
    let program = program.to_owned();
    match kind {
        std::io::ErrorKind::NotFound => {
            fl!(loader, "engine-error-spawn-not-found", program = program)
        }
        std::io::ErrorKind::PermissionDenied => {
            fl!(loader, "engine-error-spawn-denied", program = program)
        }
        _ => fl!(
            loader,
            "engine-error-spawn",
            program = program,
            detail = detail.to_owned()
        ),
    }
}

/// A program that was stopped for running too long.
fn timeout_text(loader: &FluentLanguageLoader, program: &str, seconds: u64) -> String {
    fl!(
        loader,
        "engine-error-timeout",
        program = program.to_owned(),
        seconds = seconds
    )
}

/// A download whose bytes do not have the pinned digest.
fn digest_mismatch_text(
    loader: &FluentLanguageLoader,
    url: &str,
    expected: &Sha256Digest,
    actual: &Sha256Digest,
) -> String {
    fl!(
        loader,
        "engine-error-digest-mismatch",
        url = url.to_owned(),
        expected = expected.to_string(),
        actual = actual.to_string()
    )
}

/// A download refused because its address names a host outside the allowlist.
fn invalid_url_text(loader: &FluentLanguageLoader, url: &str, reason: UrlRefusal) -> String {
    fl!(
        loader,
        "engine-error-invalid-url",
        url = url.to_owned(),
        reason = url_refusal_text(loader, reason)
    )
}

fn host_not_allowed_text(
    loader: &FluentLanguageLoader,
    host: &str,
    url: &str,
    redirect: Option<&RedirectOrigin>,
) -> String {
    match redirect {
        None => fl!(
            loader,
            "engine-error-host-not-allowed",
            host = host.to_owned(),
            url = url.to_owned()
        ),
        Some(RedirectOrigin {
            declared,
            via: None,
        }) => fl!(
            loader,
            "engine-error-host-not-allowed-redirect",
            host = host.to_owned(),
            url = url.to_owned(),
            original = declared.to_owned()
        ),
        Some(RedirectOrigin {
            declared,
            via: Some(via),
        }) => fl!(
            loader,
            "engine-error-host-not-allowed-redirect-chain",
            host = host.to_owned(),
            url = url.to_owned(),
            original = declared.to_owned(),
            via = via.to_owned()
        ),
    }
}

fn insecure_url_text(
    loader: &FluentLanguageLoader,
    url: &str,
    redirect: Option<&RedirectOrigin>,
) -> String {
    match redirect {
        None => fl!(loader, "engine-error-insecure-url", url = url.to_owned()),
        Some(RedirectOrigin {
            declared,
            via: None,
        }) => fl!(
            loader,
            "engine-error-insecure-url-redirect",
            url = url.to_owned(),
            original = declared.to_owned()
        ),
        Some(RedirectOrigin {
            declared,
            via: Some(via),
        }) => fl!(
            loader,
            "engine-error-insecure-url-redirect-chain",
            url = url.to_owned(),
            original = declared.to_owned(),
            via = via.to_owned()
        ),
    }
}

/// A download refused because it redirected too often.
fn too_many_redirects_text(loader: &FluentLanguageLoader, url: &str, limit: u32) -> String {
    fl!(
        loader,
        "engine-error-too-many-redirects",
        url = url.to_owned(),
        limit = u64::from(limit)
    )
}

/// A download the server answered with a status that is not a success.
fn http_status_text(loader: &FluentLanguageLoader, url: &str, status: u16) -> String {
    fl!(
        loader,
        "engine-error-http-status",
        url = url.to_owned(),
        status = u64::from(status)
    )
}

/// A request that failed in the transport.
fn network_text(loader: &FluentLanguageLoader, url: &str, detail: &str) -> String {
    fl!(
        loader,
        "engine-error-network",
        url = url.to_owned(),
        detail = detail.to_owned()
    )
}

/// A receipt written in a format this build does not read.
///
/// The error carries only the newest number this build reads (`expected`); the oldest comes
/// from [`MIN_RECEIPT_FORMAT`], so the message names the whole range without widening the
/// error type.
fn receipt_format_text(
    loader: &FluentLanguageLoader,
    path: &Path,
    found: u32,
    expected: u32,
) -> String {
    fl!(
        loader,
        "engine-error-receipt-format",
        path = path.display().to_string(),
        found = u64::from(found),
        min = u64::from(MIN_RECEIPT_FORMAT),
        expected = u64::from(expected)
    )
}

/// The sentence for a tool the engine needs and cannot find.
fn tool_missing_text(loader: &FluentLanguageLoader, tool: RequiredTool) -> String {
    match tool {
        RequiredTool::Winget => fl!(loader, "engine-error-tool-missing-winget"),
        RequiredTool::Choco => fl!(loader, "engine-error-tool-missing-choco"),
        RequiredTool::Uninstaller => fl!(loader, "engine-error-tool-missing-uninstaller"),
    }
}

/// An installer that no longer has the bytes it had when it was saved.
fn artifact_changed_text(loader: &FluentLanguageLoader, change: &ArtifactChange) -> String {
    fl!(
        loader,
        "engine-error-artifact-changed",
        path = change.path.display().to_string(),
        recorded = change.recorded.to_string(),
        actual = change.actual.to_string()
    )
}

/// A saved state written in a format this build does not read.
///
/// The error carries only the newest number this build reads (`expected`); the oldest comes
/// from [`MIN_RESUME_FORMAT`], so the message names the whole range without widening the
/// error type.
fn resume_format_text(
    loader: &FluentLanguageLoader,
    path: &Path,
    found: u32,
    expected: u32,
) -> String {
    fl!(
        loader,
        "engine-error-resume-format",
        path = path.display().to_string(),
        found = u64::from(found),
        min = u64::from(MIN_RESUME_FORMAT),
        expected = u64::from(expected)
    )
}

/// What went wrong in the engine, as a sentence that stands on its own.
///
/// The frames `error-profile`, `receipts-unreadable` and `resume-unreadable` no longer name
/// the file, so a cause that can reach them must name it in its own sentence.
///
/// The detail of an operating system, transport or parser failure is that program's own
/// message and is inserted as it came. Only a not-found and a permission failure get a
/// sentence of their own: they are the two a person can act on. A byte count goes through
/// [`size_text`]. Every arm calls a function of its own so that the match stays readable
/// and has no catch-all: a new variant must be given a sentence here.
#[must_use]
pub fn engine_cause_text(loader: &FluentLanguageLoader, cause: &EngineCause) -> String {
    match cause {
        EngineCause::Core { cause } => core_cause_text(loader, cause),
        EngineCause::Io {
            action,
            path,
            kind,
            detail,
        } => io_failure_text(loader, *action, path, *kind, detail),
        EngineCause::Json {
            path,
            line,
            column,
            detail,
        } => json_failure_text(loader, path, *line, *column, detail),
        EngineCause::InvalidUrl { url, reason } => invalid_url_text(loader, url, *reason),
        EngineCause::HostNotAllowed {
            host,
            url,
            redirect,
        } => host_not_allowed_text(loader, host, url, redirect.as_ref()),
        EngineCause::InsecureUrl { url, redirect } => {
            insecure_url_text(loader, url, redirect.as_ref())
        }
        EngineCause::TooManyRedirects { url, limit } => {
            too_many_redirects_text(loader, url, *limit)
        }
        EngineCause::HttpStatus { url, status } => http_status_text(loader, url, *status),
        EngineCause::Network { url, detail } => network_text(loader, url, detail),
        EngineCause::NotAnInstaller { url, refusal } => fl!(
            loader,
            "engine-error-not-an-installer",
            url = url.clone(),
            reason = installer_refusal_text(loader, refusal)
        ),
        EngineCause::TooLarge { url, limit } => fl!(
            loader,
            "engine-error-too-large",
            url = url.clone(),
            limit = size_text(loader, *limit)
        ),
        EngineCause::DigestMismatch {
            url,
            expected,
            actual,
        } => digest_mismatch_text(loader, url, expected, actual),
        EngineCause::ToolMissing { tool } => tool_missing_text(loader, *tool),
        EngineCause::Spawn {
            program,
            kind,
            detail,
        } => spawn_failure_text(loader, program, *kind, detail),
        EngineCause::Timeout { program, seconds } => timeout_text(loader, program, *seconds),
        EngineCause::CannotRunUnattended { app_id, obstacle } => fl!(
            loader,
            "engine-error-cannot-run-unattended",
            app_id = app_id.to_string(),
            obstacle = unattended_obstacle_text(loader, *obstacle)
        ),
        EngineCause::ReceiptFormat {
            path,
            found,
            expected,
        } => receipt_format_text(loader, path, *found, *expected),
        EngineCause::ResumeFormat {
            path,
            found,
            expected,
        } => resume_format_text(loader, path, *found, *expected),
        EngineCause::ArtifactChanged(change) => artifact_changed_text(loader, change),
        EngineCause::NoDriver { source_kind } => fl!(
            loader,
            "engine-error-no-driver",
            source_kind = source_kind_text(loader, *source_kind)
        ),
        EngineCause::MissingArtifact { app_id } => fl!(
            loader,
            "engine-error-missing-artifact",
            app_id = app_id.to_string()
        ),
        EngineCause::UpgradeNotSupported { source_kind } => fl!(
            loader,
            "engine-error-upgrade-not-supported",
            source_kind = source_kind_text(loader, *source_kind)
        ),
        EngineCause::MixedOperationKinds { app_id } => fl!(
            loader,
            "engine-error-mixed-operation-kinds",
            app_id = app_id.to_string()
        ),
        EngineCause::UpdateSourceNotWinget { app_id } => fl!(
            loader,
            "engine-error-update-source-not-winget",
            app_id = app_id.to_string()
        ),
        EngineCause::Inventory { detail } => {
            fl!(loader, "engine-error-inventory", detail = detail.clone())
        }
    }
}

/// What a user is told when the store of saved profiles refuses or fails.
fn store_error_text(loader: &FluentLanguageLoader, error: &StoreError, renaming: bool) -> String {
    match error {
        StoreError::ReservedName(name) => {
            fl!(loader, "error-store-reserved", name = name.clone())
        }
        StoreError::NameTaken { name, by } => match by {
            Taken::Shipped => fl!(loader, "error-store-taken-shipped", name = name.to_string()),
            Taken::Overlay => fl!(loader, "error-store-taken-overlay", name = name.to_string()),
            Taken::User(path) if renaming => fl!(
                loader,
                "error-store-taken-user-rename",
                name = name.to_string(),
                path = path.display().to_string()
            ),
            Taken::User(path) => fl!(
                loader,
                "error-store-taken-user",
                name = name.to_string(),
                path = path.display().to_string()
            ),
        },
        StoreError::FolderExists(path) => fl!(
            loader,
            "error-store-folder-exists",
            path = path.display().to_string()
        ),
        StoreError::NotFound(name) => {
            fl!(loader, "error-store-not-found", name = name.to_string())
        }
        StoreError::Ambiguous { name, files } => fl!(
            loader,
            "error-store-ambiguous",
            name = name.to_string(),
            files = files
                .iter()
                .map(|file| file.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        StoreError::Changed(path) => fl!(
            loader,
            "error-store-changed",
            path = path.display().to_string()
        ),
        StoreError::Empty => fl!(loader, "error-store-empty"),
        StoreError::Io { path, detail, .. } => fl!(
            loader,
            "error-store-io",
            path = path.display().to_string(),
            detail = detail.clone()
        ),
        StoreError::Serialize { detail } => {
            fl!(loader, "error-store-serialize", detail = detail.clone())
        }
    }
}

/// The sentence for a refusal about the settings a command was asked for: a name that was
/// typed, or a name or an absence in a profile, which is a different sentence because a file is
/// what is broken.
fn setting_error_text(loader: &FluentLanguageLoader, error: &CliError) -> String {
    match error {
        CliError::UnknownSetting { value, known } => fl!(
            loader,
            "error-setting-unknown",
            value = value.clone(),
            known = known.join(", ")
        ),
        CliError::ProfileSettingUnknown {
            profile,
            value,
            known,
        } => fl!(
            loader,
            "error-profile-setting-unknown",
            profile = profile.clone(),
            value = value.clone(),
            known = known.join(", ")
        ),
        CliError::ProfileTicksNoSetting { profile } => {
            fl!(
                loader,
                "error-profile-ticks-no-setting",
                profile = profile.clone()
            )
        }
        other => other.to_string(),
    }
}

/// The refusal to remove an application no receipt records. With a receipt file that could not
/// be read it speaks only of what winforge could read, and without one it suggests no damage.
fn no_receipt_text(loader: &FluentLanguageLoader, id: &str, unreadable: bool) -> String {
    if unreadable {
        fl!(loader, "error-no-readable-receipt-for", id = id)
    } else {
        fl!(loader, "error-no-receipt-for", id = id)
    }
}

/// What a user is told when a command fails.
#[must_use]
pub fn error_text(loader: &FluentLanguageLoader, error: &CliError) -> String {
    match error {
        CliError::Catalog(source) => core_cause_text(loader, &source.cause()),
        CliError::Archive(source) => archive_error_text(loader, source),
        CliError::CurrentExecutable(source) => {
            fl!(loader, "error-current-executable", detail = chain(source))
        }
        CliError::Engine(source) => engine_cause_text(loader, &source.cause()),
        CliError::Profile { source, .. } => fl!(
            loader,
            "error-profile",
            detail = core_cause_text(loader, &source.cause())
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
        CliError::Store(source) => store_error_text(loader, source, false),
        CliError::StoreRename(source) => store_error_text(loader, source, true),
        CliError::ProfileNameInBoth { name, path } => fl!(
            loader,
            "error-profile-in-both",
            name = name.clone(),
            path = path.display().to_string()
        ),
        CliError::ProfileNameInvalid { value, source } => fl!(
            loader,
            "error-profile-name-invalid",
            value = value.clone(),
            detail = core_detail_text(loader, source)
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
            detail = core_detail_text(loader, source)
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
            detail = core_detail_text(loader, source)
        ),
        CliError::ReceiptNotFound(id) => fl!(loader, "error-receipt-not-found", id = id.clone()),
        CliError::NoReceiptFor { id, unreadable } => no_receipt_text(loader, id, *unreadable),
        CliError::Settings(source) => settings_error_text(loader, source),
        CliError::UnknownSetting { .. }
        | CliError::ProfileSettingUnknown { .. }
        | CliError::ProfileTicksNoSetting { .. } => setting_error_text(loader, error),
        CliError::NoSettingsRecord(id) => fl!(loader, "error-no-settings-record", id = id.clone()),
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
        CliError::RunInProgress => fl!(loader, "error-run-busy"),
        CliError::ResumeTakenUp => fl!(loader, "resume-taken-up"),
    }
}

/// The sentence for a settings record that could not be read or written. A record in a format
/// this build does not read names both numbers, as an archive manifest does.
fn settings_error_text(loader: &FluentLanguageLoader, error: &SettingsError) -> String {
    match error {
        SettingsError::Engine(source) => engine_cause_text(loader, &source.cause()),
        SettingsError::Format {
            path,
            found,
            expected,
        } => fl!(
            loader,
            "error-settings-record-format",
            path = path.display().to_string(),
            found = found.to_string(),
            min = MIN_SETTINGS_RECORD_FORMAT.to_string(),
            expected = expected.to_string()
        ),
    }
}

/// A registry value as a person reads it: a number and a text are not the same sentence.
#[must_use]
pub fn registry_value_text(loader: &FluentLanguageLoader, value: &RegistryValue) -> String {
    match value {
        RegistryValue::Dword { value } => {
            fl!(loader, "settings-value-dword", value = value.to_string())
        }
        RegistryValue::Sz { value } => fl!(loader, "settings-value-sz", value = value.clone()),
    }
}

/// What was in place before a run, as a person reads it.
#[must_use]
pub fn previous_value_text(loader: &FluentLanguageLoader, previous: &PreviousValue) -> String {
    match previous {
        PreviousValue::Absent => fl!(loader, "settings-value-absent"),
        PreviousValue::Present { value } => registry_value_text(loader, value),
        PreviousValue::Other { registry_type, .. } => {
            fl!(loader, "settings-value-other", kind = registry_type.clone())
        }
        PreviousValue::Unknown => fl!(loader, "settings-value-unknown"),
    }
}

/// Where a setting lives: the hive, the key and the value name.
#[must_use]
pub fn setting_location_text(
    loader: &FluentLanguageLoader,
    hive: SettingHive,
    key: &KeyPath,
    value_name: &ValueName,
) -> String {
    fl!(
        loader,
        "settings-location",
        hive = hive.to_string(),
        key = key.as_str().to_owned(),
        value = value_name.as_str().to_owned()
    )
}

/// What a settings run did, one line per setting, and the counts.
#[must_use]
pub fn settings_record_report(loader: &FluentLanguageLoader, record: &SettingsRecord) -> String {
    let mut lines = vec![fl!(
        loader,
        "settings-record-title",
        id = record.plan_id.to_string(),
        started = moment_text(loader, &record.started_at)
    )];
    if let Some(finished) = &record.finished_at {
        lines.push(fl!(
            loader,
            "settings-record-finished",
            finished = moment_text(loader, finished)
        ));
    } else {
        lines.push(fl!(loader, "settings-record-unfinished"));
    }
    lines.push(String::new());
    let mut already = 0_usize;
    for line in &record.lines {
        let id = line.setting_id.to_string();
        let name = line.name.clone();
        let wanted = registry_value_text(loader, &line.written);
        let previous = previous_value_text(loader, &line.previous);
        lines.push(match &line.outcome {
            SettingOutcome::Written => fl!(
                loader,
                "settings-line-written",
                name = name,
                id = id,
                wanted = wanted,
                previous = previous
            ),
            SettingOutcome::AlreadyCorrect => {
                already += 1;
                fl!(
                    loader,
                    "settings-line-already",
                    name = name,
                    id = id,
                    wanted = wanted
                )
            }
            SettingOutcome::OutcomeNotRecorded => fl!(
                loader,
                "settings-line-unrecorded",
                name = name,
                id = id,
                previous = previous
            ),
            SettingOutcome::Failed { detail } => fl!(
                loader,
                "settings-line-failed",
                name = name,
                id = id,
                detail = detail.clone()
            ),
        });
    }
    lines.push(String::new());
    lines.push(fl!(
        loader,
        "settings-record-summary",
        written = record.written().to_string(),
        already = already.to_string(),
        failed = record.failed().to_string()
    ));
    lines.push(fl!(
        loader,
        "settings-record-kept",
        id = record.plan_id.to_string()
    ));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use i18n_embed::fluent::FluentLanguageLoader;
    use winforge_core::Version;
    use winforge_core::detection::{
        DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome, RemovalBlocker,
    };
    use winforge_core::install::UnattendedObstacle;
    use winforge_core::plan::SkipReason;
    use winforge_core::source::SourceKind;
    use winforge_engine::{UpdateCheckError, UpdateOutcome};

    use super::{
        detection_blocker_text, detection_failure_text, detection_obstacle_text, detection_text,
        outcome_text, removal_blocker_text, resume_intro, skip_text, stop_lines, table,
        unattended_obstacle_text, update_check_error_text, update_gap_text,
        update_not_checked_text, update_text,
    };
    use crate::locale::{Language, build_loader};
    use winforge_core::plan::{OperationKind, UpdateGap};

    /// A report of a run that was told to stop, with `remaining` left in the saved state.
    fn stopped_report(
        reason: winforge_core::plan::ResumeReason,
        remaining: &[&str],
    ) -> winforge_engine::RunReport {
        use winforge_core::ids::AppId;
        use winforge_core::plan::{PlanId, RESUME_FORMAT, ResumeState};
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
                format: RESUME_FORMAT,
                kind: winforge_core::plan::OperationKind::Install,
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

    /// A reason written by a newer build must read differently from a plain interruption, and
    /// must say the program does not know it, in both languages.
    #[test]
    fn an_unknown_resume_reason_says_so_and_differs_from_an_interruption() {
        use winforge_core::catalog::Catalog;
        use winforge_core::plan::ResumeReason;

        let catalog = Catalog::new("test");
        let cases = [(Language::En, "does not know"), (Language::Fr, "ne conna")];
        for (language, fragment) in cases {
            let loader = build_loader(Some(language));
            let intro_of = |reason: ResumeReason| {
                let report = stopped_report(reason, &["vlc"]);
                let state = report
                    .resume
                    .expect("a stopped report carries a resume state");
                resume_intro(&loader, &state, &catalog)
            };
            let unknown = intro_of(ResumeReason::Unknown);
            let interrupted = intro_of(ResumeReason::Interrupted);
            assert_ne!(unknown, interrupted, "{language:?}");
            assert!(unknown.contains(fragment), "{language:?}: {unknown}");
            assert!(
                !interrupted.contains(fragment),
                "{language:?}: {interrupted}"
            );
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
            let lines = stop_lines(&loader, OperationKind::Install, &report, &names);
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(lines[0].contains("VLC media player"), "{}", lines[0]);
            assert!(lines[0].contains("7-Zip"), "{}", lines[0]);
            assert!(lines[0].contains("winforge resume"), "{}", lines[0]);
            assert!(lines[1].contains("saved-state.json"), "{}", lines[1]);
        }
        let one = stopped_report(ResumeReason::Interrupted, &["vlc"]);
        let english = stop_lines(
            &build_loader(Some(Language::En)),
            OperationKind::Install,
            &one,
            &names,
        );
        assert!(
            english[0].starts_with("1 application was"),
            "{}",
            english[0]
        );
        let french = stop_lines(
            &build_loader(Some(Language::Fr)),
            OperationKind::Install,
            &one,
            &names,
        );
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
        let lines = stop_lines(
            &build_loader(Some(Language::En)),
            OperationKind::Install,
            &report,
            &BTreeMap::new(),
        );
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

    /// One failure per variant. The match gives each variant an index and has no wildcard, so a
    /// variant added to the enum stops this file compiling until the match has an arm for it. That
    /// is all the compiler forces: it does not force an entry in the list, and a variant with an
    /// arm but no entry is silently never exercised. The count is a hand-written literal, so
    /// keeping the guard whole takes two steps and the compiler holds only the first.
    fn every_failure() -> Vec<DetectionFailure> {
        const VARIANTS: usize = 9;
        fn index(failure: &DetectionFailure) -> usize {
            match failure {
                DetectionFailure::NoCandidate => 0,
                DetectionFailure::TooManyWildcards { .. } => 1,
                DetectionFailure::LeavesKnownFolder { .. } => 2,
                DetectionFailure::MissingEnvironment { .. } => 3,
                DetectionFailure::PathUnreadable { .. } => 4,
                DetectionFailure::RegistryUnreadable { .. } => 5,
                DetectionFailure::UnsupportedPlatform => 6,
                DetectionFailure::Other { .. } => 7,
                DetectionFailure::Unknown => 8,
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
            DetectionFailure::UnsupportedPlatform,
            DetectionFailure::Other {
                detail: "the detail as it came".to_owned(),
            },
            DetectionFailure::Unknown,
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

    fn version(text: &str) -> Version {
        Version::parse(text)
    }

    /// A receipt holding one entry of `kind` that ended as `outcome`.
    fn receipt_of(
        entries: &[(OperationKind, winforge_core::plan::OperationOutcome)],
    ) -> winforge_core::receipt::Receipt {
        use winforge_core::ids::AppId;
        use winforge_core::plan::PlanId;
        use winforge_core::receipt::{RECEIPT_FORMAT, Receipt, ReceiptEntry};

        let moment = jiff::Timestamp::now();
        Receipt {
            format: RECEIPT_FORMAT,
            plan_id: PlanId::from_text("20261204T101500Z"),
            started_at: moment,
            finished_at: Some(moment),
            entries: entries
                .iter()
                .map(|(kind, outcome)| ReceiptEntry {
                    kind: *kind,
                    app_id: AppId::new("7-zip").unwrap(),
                    app_name: "7-Zip".to_owned(),
                    source: SourceKind::Winget,
                    source_identifier: "7zip.7zip".to_owned(),
                    started_at: moment,
                    duration_ms: 1000,
                    version_before: None,
                    version_after: None,
                    exit_code: Some(0),
                    outcome: outcome.clone(),
                    uninstall: None,
                    log: None,
                    artifact_sha256: None,
                    digest_verified: false,
                    removed_at: None,
                })
                .collect(),
        }
    }

    #[test]
    fn a_receipt_counts_its_unverified_whatever_it_holds_and_never_panics() {
        use super::{receipt_report, receipt_row};
        use winforge_core::plan::OperationOutcome;

        let (en, _) = loaders();
        let unverified = OperationOutcome::UpdateUnverified {
            before: None,
            after: None,
            blocker: None,
        };
        let installed = OperationOutcome::Installed { version: None };

        let updates = receipt_of(&[(OperationKind::Update, unverified.clone())]);
        assert_eq!(
            receipt_row(&en, &updates)[2],
            "0 updated, 1 not verified, 0 failed"
        );
        assert!(
            receipt_report(&en, &updates).contains("0 updated, 1 not verified, 0 failed."),
            "{}",
            receipt_report(&en, &updates)
        );

        // No entries: no kind to speak of, so the plain wording, and no panic.
        let empty = receipt_of(&[]);
        assert_eq!(receipt_row(&en, &empty)[2], "0 succeeded, 0 failed");
        assert!(receipt_report(&en, &empty).contains("0 succeeded, 0 failed."));

        // A receipt that mixes kinds is not an update receipt, and still does not hide the
        // entry that has no verdict.
        let mixed = receipt_of(&[
            (OperationKind::Install, installed.clone()),
            (OperationKind::Update, unverified),
        ]);
        assert_eq!(
            receipt_row(&en, &mixed)[2],
            "1 succeeded, 1 not verified, 0 failed"
        );
        assert!(receipt_report(&en, &mixed).contains("1 succeeded, 1 not verified, 0 failed."));

        // An install receipt keeps the wording it always had.
        let installs = receipt_of(&[(OperationKind::Install, installed)]);
        assert_eq!(receipt_row(&en, &installs)[2], "1 succeeded, 0 failed");
    }

    #[test]
    fn a_mixed_receipt_says_both_restart_sentences() {
        use super::receipt_report;
        use winforge_core::plan::OperationOutcome;

        let (en, _) = loaders();
        let receipt = receipt_of(&[
            (
                OperationKind::Install,
                OperationOutcome::InstalledPendingRestart { version: None },
            ),
            (
                OperationKind::Update,
                OperationOutcome::UpdatedPendingRestart {
                    before: None,
                    after: None,
                },
            ),
        ]);
        let report = receipt_report(&en, &receipt);
        assert!(report.contains("Restart the computer to finish installing."));
        assert!(report.contains("Restart the computer to finish updating."));
    }

    /// Checks each outcome against its English sentence and that both languages render it.
    fn assert_outcome_sentences(cases: &[(winforge_core::plan::OperationOutcome, &str)]) {
        let (en, fr) = loaders();
        for (outcome, expected) in cases {
            let english = outcome_text(&en, outcome);
            let french = outcome_text(&fr, outcome);
            assert_eq!(&english, expected);
            assert_rendered(&english, &french, &format!("{outcome:?}"));
        }
    }

    #[test]
    fn every_update_outcome_with_a_verdict_is_a_sentence_that_names_its_versions() {
        use winforge_core::plan::OperationOutcome;

        let cases = [
            (
                OperationOutcome::Updated {
                    from: version("1.0"),
                    to: version("2.0"),
                },
                "updated from version 1.0 to version 2.0",
            ),
            (
                OperationOutcome::UpdatedPendingRestart {
                    before: Some(version("1.0")),
                    after: Some(version("1.0")),
                },
                "winget reported the update, restart the computer to finish (version 1.0 was \
                 read before and 1.0 afterwards, and the new version cannot be read until the \
                 restart)",
            ),
            (
                OperationOutcome::UpdatedPendingRestart {
                    before: Some(version("1.0")),
                    after: Some(version("2.0")),
                },
                "winget reported the update and version 1.0 became 2.0, restart the computer \
                 to finish",
            ),
            (
                OperationOutcome::UpdateDidNotMove {
                    before: version("3.0.20"),
                    after: version("3.0.20.0"),
                },
                "the update ran but the version did not move: 3.0.20 before, 3.0.20.0 \
                 afterwards, which is not a newer release, so it counts as failed",
            ),
            (
                OperationOutcome::UpdatedButNotDetected { before: None },
                "the update ran but the application was not found afterwards, so it counts as \
                 failed",
            ),
            (
                OperationOutcome::UpdatedButNotDetected {
                    before: Some(version("1.0")),
                },
                "the update ran, version 1.0 was read before, but the application was not found \
                 afterwards, so it counts as failed",
            ),
            (
                OperationOutcome::UpdateMovedBackwards {
                    from: version("2.0"),
                    to: version("1.0"),
                },
                "the version read went from 2.0 to the older 1.0 after the update, so it counts \
                 as failed",
            ),
        ];
        assert_outcome_sentences(&cases);
    }

    #[test]
    fn every_update_outcome_without_a_verdict_names_what_it_read_and_what_stopped_it() {
        use winforge_core::plan::OperationOutcome;

        let cases = [
            (
                OperationOutcome::UpdateUnverified {
                    before: None,
                    after: None,
                    blocker: None,
                },
                "the update ran but no version could be read before or afterwards, so it is not \
                 known whether it worked",
            ),
            (
                OperationOutcome::UpdateUnverified {
                    before: Some(version("1.0")),
                    after: None,
                    blocker: None,
                },
                "the update ran, version 1.0 was read before and none afterwards, so it is not \
                 known whether it worked",
            ),
            (
                OperationOutcome::UpdateUnverified {
                    before: None,
                    after: Some(version("beta")),
                    blocker: None,
                },
                "the update ran, no version was read before and beta afterwards, so it is not \
                 known whether it worked",
            ),
            (
                OperationOutcome::UpdateUnverified {
                    before: None,
                    after: None,
                    blocker: Some(DetectionBlocker::Failed {
                        failure: DetectionFailure::Other {
                            detail: "the registry could not be read".to_owned(),
                        },
                    }),
                },
                "the update ran but detection could not look afterwards (the registry could not \
                 be read), so it is not known whether it worked",
            ),
            (
                OperationOutcome::UpdateUnverified {
                    before: Some(version("1.0")),
                    after: None,
                    blocker: Some(DetectionBlocker::Failed {
                        failure: DetectionFailure::Other {
                            detail: "the registry could not be read".to_owned(),
                        },
                    }),
                },
                "the update ran, version 1.0 was read before, but detection could not look \
                 afterwards (the registry could not be read), so it is not known whether it \
                 worked",
            ),
            (
                OperationOutcome::UpdateUnverified {
                    before: Some(version("alpha")),
                    after: Some(version("beta")),
                    blocker: None,
                },
                "the update ran, but the versions read, alpha before and beta afterwards, cannot \
                 be compared, so it is not known whether it worked",
            ),
        ];
        assert_outcome_sentences(&cases);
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
        // The fallback is not a rule kind, so it is not in ALL and is checked on its own.
        assert_rendered(
            &detection_obstacle_text(&en, DetectionObstacle::Unknown),
            &detection_obstacle_text(&fr, DetectionObstacle::Unknown),
            "DetectionObstacle::Unknown",
        );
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
        let (en, fr) = loaders();
        assert_rendered(
            &detection_blocker_text(&en, &DetectionBlocker::Unknown),
            &detection_blocker_text(&fr, &DetectionBlocker::Unknown),
            "DetectionBlocker::Unknown",
        );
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
    fn a_check_that_gave_no_answer_never_says_that_winget_could_not_be_run_or_asked() {
        // The same error covers a timeout after winget started and an output that could not
        // be read, so a sentence about starting it would be false for those.
        let (en, fr) = loaders();
        let error = UpdateCheckError::Run {
            detail: "a detail".to_owned(),
        };
        for (loader, said, claims) in [
            (
                &en,
                "no answer that could be read",
                ["could not be run", "be started", "be asked"],
            ),
            (
                &fr,
                "aucune réponse lisible",
                ["pu être exécuté", "pu être démarré", "pu être interrogé"],
            ),
        ] {
            let text = update_check_error_text(loader, &error);
            assert!(text.contains(said) && text.contains("a detail"), "{text}");
            for claim in claims {
                assert!(!text.contains(claim), "{claim:?} in {text:?}");
            }
        }
    }

    /// Every update text the update sweep walks, rendered with `loader`, with a label each.
    fn update_sweep_cases(loader: &FluentLanguageLoader) -> Vec<(String, String)> {
        let mut cases: Vec<(String, String)> = every_update_outcome()
            .iter()
            .map(|outcome| (format!("{outcome:?}"), update_text(loader, outcome)))
            .collect();
        cases.push((
            "update not checked".to_owned(),
            update_not_checked_text(loader),
        ));
        cases.push((
            "update check error: winget missing".to_owned(),
            update_check_error_text(loader, &UpdateCheckError::WingetMissing),
        ));
        cases.push((
            "update check error: source failed".to_owned(),
            update_check_error_text(loader, &UpdateCheckError::SourceFailed { exit_code: 20 }),
        ));
        cases
    }

    #[test]
    fn a_french_update_text_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        for (_, text) in &update_sweep_cases(&fr) {
            for word in ENGLISH_WORDS {
                assert!(!text.contains(word), "{word:?} left in {text:?}");
            }
        }
    }

    /// English phrases swept, with a bare case-sensitive `contains`, over every rendered
    /// French text the sweeps walk, to catch English prose left in a French sentence.
    ///
    /// An entry must occur in the English message text (certified by
    /// `every_english_word_occurs_in_the_english_messages`) and must not occur in any
    /// rendered French text. Every case a sweep walks must contain at least one entry in its
    /// English rendering (certified by `every_swept_english_case_holds_a_listed_phrase`),
    /// otherwise the sweep could not see English left in that case. Entries are never removed
    /// even when a later, shorter phrase implies them. A bare `[variant]` selector name such as
    /// `one` or `other` must never be an entry: see `definition_value`.
    const ENGLISH_WORDS: [&str; 32] = [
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
        "does not",
        "the path",
        "no way of",
        "already installed",
        "not checked",
        "is not",
        "was not",
        "no place",
        "only works on",
        "not compared",
        "no source",
        "not installed on",
        "offers",
        "another way of",
        "registered for",
        "on screen",
        "nothing shows",
        "since the question",
    ];

    /// Twin of `crates/winforge-gui/tests/ftl_text/mod.rs`: fix a parsing bug in both.
    ///
    /// The message text of a Fluent file and nothing else: comment lines are dropped, a line
    /// that defines a message or an attribute keeps only what follows its first `=`, and
    /// continuation and `[variant]` selector lines are kept whole. A word that occurs only in
    /// a key name or a comment is therefore not in the result.
    pub(crate) fn message_text(ftl: &str) -> String {
        let mut text = String::new();
        for line in ftl.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            text.push_str(definition_value(trimmed).unwrap_or(line));
            text.push('\n');
        }
        text
    }

    /// Twin of `crates/winforge-gui/tests/ftl_text/mod.rs`: fix a parsing bug in both.
    ///
    /// What follows the first `=` when the line has the shape `token = value`, where the token
    /// may start with `.` (an attribute) or `-` (a term) and is otherwise ASCII alphanumerics,
    /// `-` and `_`; `None` otherwise. It cannot tell a definition from a continuation line
    /// inside a multiline pattern: a continuation reading `Ratio=1` would lose `Ratio`. Nothing
    /// in this repository has such a line today, so that case is latent. Neither attribute
    /// lines nor term lines occur in the `.ftl` files here yet, so that handling is untested,
    /// kept because Fluent allows both. `[variant]` selector lines are kept whole, so bare
    /// names such as `one` and `other` enter the text: no list entry may equal one.
    fn definition_value(trimmed: &str) -> Option<&str> {
        let name = trimmed.strip_prefix(['.', '-']).unwrap_or(trimmed);
        let end = name
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(name.len());
        if end == 0 {
            return None;
        }
        name[end..].trim_start().strip_prefix('=')
    }

    #[test]
    fn every_english_word_occurs_in_the_english_messages() {
        // Not lowercased: every sweep over ENGLISH_WORDS does a bare, case-sensitive
        // `contains`, so a lowercasing guard would certify an entry they can never match.
        // Only the value side of the messages is searched (see `message_text`), so a word
        // that occurs only in a key name or a comment is not certified. This still does not
        // prove that a sweep reaches the message that holds the word: a word can be live
        // here and never rendered by the sweep that lists it.
        let english = message_text(include_str!("../i18n/en/winforge-cli.ftl"));
        let vacuous: Vec<&&str> = ENGLISH_WORDS
            .iter()
            .filter(|word| !english.contains(**word))
            .collect();
        assert!(
            vacuous.is_empty(),
            "entries that match nothing in the message text: {vacuous:?}"
        );
    }

    /// The skip reasons the first skip-reason sweep walks.
    fn skip_sweep_reasons() -> Vec<SkipReason> {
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
        reasons
    }

    #[test]
    fn a_french_skip_reason_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        let reasons = skip_sweep_reasons();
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

    /// Walks `SkipReason::all()`, so a new reason is checked in both languages without
    /// anyone remembering to list it here.
    ///
    /// Limitation: this does not close all 11 keys. Four of them interpolate a clause that
    /// is itself translated (`plan-skipped-cannot-run-unattended`,
    /// `plan-skipped-detection-unsupported`, `plan-skipped-excluded` and
    /// `plan-skipped-no-update-offered`). For those, English prose left in the wrapper still
    /// renders differently from the English text, because the inner clause is French, so the
    /// differential assertion of `assert_rendered` cannot see it and only the word list can.
    /// The other seven are standalone sentences, where the differential assertion is fully
    /// effective.
    #[test]
    fn every_skip_reason_reads_in_french() {
        let (en, fr) = loaders();
        for reason in SkipReason::all() {
            let debug = format!("{reason:?}");
            let name = debug
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            let french = skip_text(&fr, &reason);
            assert_rendered(&skip_text(&en, &reason), &french, &name);
            for word in ENGLISH_WORDS {
                // "installer" is also the French infinitive, which this sentence ends with, so
                // that one phrase cannot tell the two languages apart here. The others still
                // can, and the differential assertion above is fully effective for this
                // standalone sentence.
                if word == "installer" && matches!(reason, SkipReason::NoSupportedSource) {
                    continue;
                }
                assert!(
                    !french.contains(word),
                    "{word:?} left in {french:?} for {reason:?}"
                );
            }
        }
    }

    #[test]
    fn a_french_removal_blocker_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        for blocker in RemovalBlocker::all() {
            let text = removal_blocker_text(&fr, &blocker);
            for word in ENGLISH_WORDS {
                assert!(
                    !text.contains(word),
                    "{word:?} left in {text:?} for {blocker:?}"
                );
            }
        }
    }

    #[test]
    fn every_removal_blocker_reads_in_french() {
        let fr = build_loader(Some(Language::Fr));
        // Exact text, because the English-word sweep cannot see a missing French key for
        // clauses that share no phrase with it, and a dropped argument would render the
        // literal placeholder.
        let expected: [(RemovalBlocker, &str); 19] = [
            (
                RemovalBlocker::NotInstalledByThisRun,
                "elle n'a pas été installée par cette exécution",
            ),
            (
                RemovalBlocker::MethodNotRecorded,
                "aucun moyen de la retirer n'a été enregistré",
            ),
            (
                RemovalBlocker::PublishesNoQuietCommand,
                "elle ne publie aucune commande qui la retire sans fenêtre",
            ),
            (
                RemovalBlocker::PublishesNoMethod,
                "l'application ne publie aucun moyen de la retirer",
            ),
            (
                RemovalBlocker::ManagerNotSupported {
                    manager: "sample".to_owned(),
                },
                "le gestionnaire de paquets sample n'est pas un de ceux que cette \
                 version sait piloter",
            ),
            (
                RemovalBlocker::NeedsElevation,
                "elle demande l'autorisation administrateur et cette exécution ne l'a pas",
            ),
            (
                RemovalBlocker::RegistryNotRead,
                "la liste des applications installées n'a pas pu être lue",
            ),
            (
                RemovalBlocker::RegistrationNotFound,
                "son entrée Windows est introuvable : elle a pu être mise à jour ou retirée depuis",
            ),
            (
                RemovalBlocker::RegistrationChanged,
                "son entrée Windows publie maintenant un autre moyen de la retirer que celui qui \
                 a été enregistré",
            ),
            (
                RemovalBlocker::WeakEvidence,
                "rien ne montre que son entrée Windows est apparue pendant l'installation, elle \
                 appartient donc peut-être à une autre application",
            ),
            (
                RemovalBlocker::RegisteredForOneAccount,
                "elle est enregistrée pour un seul compte, et cette exécution a l'autorisation \
                 administrateur",
            ),
            (
                RemovalBlocker::ProgramNotAFullPath,
                "sa commande de désinstallation ne commence pas par le chemin complet d'un .exe \
                 sur un disque de cet ordinateur",
            ),
            (
                RemovalBlocker::ProgramOutsideProtectedFolders,
                "son programme de désinstallation n'est pas désigné par un chemin sous Program \
                 Files, il n'est donc pas lancé avec l'autorisation administrateur",
            ),
            (
                RemovalBlocker::IdentifierNotPlain,
                "l'identifiant enregistré pour le gestionnaire de paquets n'est pas valide",
            ),
            (
                RemovalBlocker::RecordChanged,
                "ce qui est enregistré à son sujet a changé pendant que la question était affichée",
            ),
            (
                RemovalBlocker::OnlyTheFamilyMatches,
                "son entrée Windows est introuvable, et rien ne montre que l'autre entrée de la \
                 même famille de produits l'a remplacée",
            ),
            (
                RemovalBlocker::ListingChanged,
                "ce que Windows liste pour elle a changé depuis que la question a été posée",
            ),
            (
                RemovalBlocker::NotRemovedForTheComputer,
                "cette exécution a l'autorisation administrateur, winget n'a donc été chargé de \
                 la retirer que pour tout l'ordinateur, et il n'a pas pu",
            ),
            (
                RemovalBlocker::NotFoundByWinget,
                "winget ne la trouve pas : elle a pu être retirée depuis",
            ),
        ];
        for (blocker, text) in &expected {
            assert_eq!(&removal_blocker_text(&fr, blocker), text, "{blocker:?}");
        }
    }

    /// The unverified-update outcomes the blocker sweep walks, with a label each.
    fn unverified_sweep_outcomes() -> Vec<(String, winforge_core::plan::OperationOutcome)> {
        let mut blockers: Vec<DetectionBlocker> = DetectionObstacle::ALL
            .into_iter()
            .map(|obstacle| DetectionBlocker::Unsupported { obstacle })
            .collect();
        // `DetectionObstacle::Unknown` is deliberately not in `ALL`, yet this blocker is a
        // reachable rendering, so it is listed on its own.
        blockers.push(DetectionBlocker::Unsupported {
            obstacle: DetectionObstacle::Unknown,
        });
        // Every typed failure but the free-text one, whose detail is not ours to translate.
        blockers.extend(
            every_failure()
                .into_iter()
                .filter(|failure| !matches!(failure, DetectionFailure::Other { .. }))
                .map(|failure| DetectionBlocker::Failed { failure }),
        );
        blockers.push(DetectionBlocker::Unknown);
        let mut outcomes = Vec::new();
        for blocker in &blockers {
            for before in [None, Some(Version::parse("1.0"))] {
                outcomes.push((
                    format!("{blocker:?}"),
                    winforge_core::plan::OperationOutcome::UpdateUnverified {
                        before,
                        after: None,
                        blocker: Some(blocker.clone()),
                    },
                ));
            }
        }
        // The one variant that reaches `outcome-update-did-not-move`, which holds "newer": the
        // loop above never renders it. The sweep was widened by this one variant for this one
        // listed word; it is not a complete sweep of `OperationOutcome`. The second pair reads the same on both sides.
        for (before, after) in [("3.0.20", "3.0.20.0"), ("1.0", "1.0")] {
            outcomes.push((
                format!("did-not-move update {before} -> {after}"),
                winforge_core::plan::OperationOutcome::UpdateDidNotMove {
                    before: Version::parse(before),
                    after: Version::parse(after),
                },
            ));
        }
        outcomes
    }

    #[test]
    fn a_french_unverified_update_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        for (label, outcome) in &unverified_sweep_outcomes() {
            let text = outcome_text(&fr, outcome);
            for word in ENGLISH_WORDS {
                assert!(
                    !text.contains(word),
                    "{word:?} left in {text:?} for {label}"
                );
            }
        }
    }

    /// The converse of `every_english_word_occurs_in_the_english_messages`: every case the
    /// five French sweeps walk, rendered in English, must hold at least one listed phrase,
    /// otherwise a sweep could not see English left in that case.
    #[test]
    fn every_swept_english_case_holds_a_listed_phrase() {
        let en = build_loader(Some(Language::En));
        let mut cases: Vec<(String, String)> = update_sweep_cases(&en);
        cases.extend(skip_sweep_reasons().iter().map(|reason| {
            (
                format!("skip reason (unattended or detection) {reason:?}"),
                skip_text(&en, reason),
            )
        }));
        cases.extend(SkipReason::all().iter().map(|reason| {
            (
                format!("skip reason (all) {reason:?}"),
                skip_text(&en, reason),
            )
        }));
        cases.extend(RemovalBlocker::all().iter().map(|blocker| {
            (
                format!("removal blocker {blocker:?}"),
                removal_blocker_text(&en, blocker),
            )
        }));
        cases.extend(
            unverified_sweep_outcomes().iter().map(|(label, outcome)| {
                (format!("unverified {label}"), outcome_text(&en, outcome))
            }),
        );
        let uncovered: Vec<String> = cases
            .iter()
            .filter(|(_, text)| !ENGLISH_WORDS.iter().any(|word| text.contains(word)))
            .map(|(label, text)| format!("{label} => {text:?}"))
            .collect();
        assert!(
            uncovered.is_empty(),
            "{} of {} swept cases hold no listed phrase:\n{}",
            uncovered.len(),
            cases.len(),
            uncovered.join("\n")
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
            let variant = format!("{gap:?}");
            let name = variant
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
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
            assert!(update_gap_text(loader, &source).contains("Chocolatey"));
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
            SkipReason::Unknown,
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

#[cfg(test)]
mod cause_tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use i18n_embed::fluent::FluentLanguageLoader;
    use winforge_core::error::{CoreCause, CoreError, ProfileList};
    use winforge_core::ids::{AppId, IdentifierKind, IdentifierRefusal};
    use winforge_core::install::UnattendedObstacle;
    use winforge_core::source::{Sha256Digest, SourceKind};
    use winforge_engine::verify::ContentKind;
    use winforge_engine::{
        ArtifactChange, EngineCause, InstallerRefusal, IoAction, RedirectOrigin, RequiredTool,
        UrlRefusal,
    };

    use super::{core_cause_text, engine_cause_text};
    use crate::locale::{Language, build_loader};

    /// Words of the English cause sentences that must not survive into a French one, in
    /// lower case: the comparison lowers the text as well, so a sentence that begins with
    /// one of them is caught like any other.
    const ENGLISH_CAUSE_WORDS: &[&str] = &[
        "cannot",
        "was refused",
        "download",
        "the server",
        "is not",
        "does not",
        "no installation order",
        "could not be placed",
        "not a cycle",
        "declare",
        "inherit",
        "larger than",
        "is in format",
        "the catalog",
        "no downloaded",
        "is outside",
        "is too long",
        "is empty",
        "was not found",
        "access is denied",
        "was stopped",
        "the most that",
        "which needs",
        "the plan",
        "could not be loaded",
        "has no application",
        "has no profile",
        "is missing the file",
        "answered http",
        "the request to",
        "cannot run without",
        "cannot install from",
        "cannot update",
        "only winget can update",
    ];

    /// The first English word found in `text`, whatever its case.
    fn english_left_in(text: &str) -> Option<&'static str> {
        let lowered = text.to_lowercase();
        ENGLISH_CAUSE_WORDS
            .iter()
            .copied()
            .find(|word| lowered.contains(word))
    }

    /// A placeholder for the words of a foreign program, which stay as they came.
    const FOREIGN: &str = "message-du-systeme";

    fn app(text: &str) -> AppId {
        AppId::new(text).unwrap()
    }

    fn path() -> PathBuf {
        PathBuf::from("C:\\data\\receipts\\x.json")
    }

    #[test]
    fn a_refusal_after_two_redirects_names_the_hop_that_redirected_in_each_language() {
        let (en, fr) = loaders();
        let origin = Some(RedirectOrigin {
            declared: "https://a.example/x".to_owned(),
            via: Some("https://b.example/y".to_owned()),
        });
        let host = EngineCause::HostNotAllowed {
            host: "c.example".to_owned(),
            url: "https://c.example/z".to_owned(),
            redirect: origin.clone(),
        };
        let insecure = EngineCause::InsecureUrl {
            url: "http://c.example/z".to_owned(),
            redirect: origin,
        };
        assert_eq!(
            engine_cause_text(&en, &host),
            concat!(
                "The download was refused: the host c.example is not on the list of allowed ",
                "hosts. https://a.example/x was redirected, and https://b.example/y redirected ",
                "to https://c.example/z."
            )
        );
        assert_eq!(
            engine_cause_text(&fr, &host),
            concat!(
                "Téléchargement refusé : l'hôte c.example ne figure pas dans la liste des hôtes ",
                "autorisés. https://a.example/x subit une redirection, et https://b.example/y redirige ",
                "vers https://c.example/z."
            )
        );
        assert_eq!(
            engine_cause_text(&en, &insecure),
            concat!(
                "The download was refused: https://a.example/x was redirected, and ",
                "https://b.example/y redirected to http://c.example/z, which is not an HTTPS ",
                "address."
            )
        );
        assert_eq!(
            engine_cause_text(&fr, &insecure),
            concat!(
                "Téléchargement refusé : https://a.example/x subit une redirection, et ",
                "https://b.example/y redirige vers http://c.example/z, qui n'est pas une adresse ",
                "HTTPS."
            )
        );
    }

    #[test]
    fn an_insecure_refusal_after_one_redirect_does_not_say_the_catalog_declared_the_address() {
        let (en, fr) = loaders();
        let cause = EngineCause::InsecureUrl {
            url: "http://b.example/y".to_owned(),
            redirect: Some(RedirectOrigin {
                declared: "https://a.example/x".to_owned(),
                via: None,
            }),
        };
        assert_eq!(
            engine_cause_text(&en, &cause),
            "The download was refused: https://a.example/x redirected to http://b.example/y, which is not an HTTPS address."
        );
        assert_eq!(
            engine_cause_text(&fr, &cause),
            "Téléchargement refusé : https://a.example/x redirige vers http://b.example/y, qui n'est pas une adresse HTTPS."
        );
        let direct = EngineCause::InsecureUrl {
            url: "http://b.example/y".to_owned(),
            redirect: None,
        };
        assert_eq!(
            engine_cause_text(&en, &direct),
            "The download was refused: http://b.example/y is not an HTTPS address."
        );
    }

    #[test]
    fn a_failed_download_is_worded_from_its_cause_in_each_language() {
        use std::collections::BTreeMap;
        use winforge_engine::DownloadEvent;

        use super::download_text;
        let (en, fr) = loaders();
        let event = DownloadEvent::Failed {
            app_id: AppId::new("app-one").unwrap(),
            cause: EngineCause::HostNotAllowed {
                host: "evil.example".to_owned(),
                url: "https://evil.example".to_owned(),
                redirect: Some(RedirectOrigin {
                    declared: url(),
                    via: None,
                }),
            },
        };
        let names = BTreeMap::new();
        let english = download_text(&en, &event, &names).unwrap();
        let french = download_text(&fr, &event, &names).unwrap();
        assert_eq!(
            english,
            concat!(
                "app-one: the download failed. The download was refused: the host evil.example ",
                "is not on the list of allowed hosts. https://example.com/setup.exe redirected to ",
                "https://evil.example."
            )
        );
        assert_eq!(
            french,
            concat!(
                "app-one : le téléchargement a échoué. Téléchargement refusé : l'hôte evil.example ",
                "ne figure pas dans la liste des hôtes autorisés. https://example.com/setup.exe ",
                "redirige vers https://evil.example."
            )
        );
        assert!(!french.contains("through a redirect"));
    }

    fn url() -> String {
        "https://example.com/setup.exe".to_owned()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    /// One cause per variant, with the foreign detail as [`FOREIGN`].
    ///
    /// The match gives each variant an index and has no wildcard, so a variant added to the enum
    /// stops this file compiling until the match has an arm for it. That is all the compiler
    /// forces: it does not force an entry in the list, and a variant with an arm but no entry is
    /// silently never exercised. The count is a hand-written literal, so keeping the guard whole
    /// takes two steps and the compiler holds only the first.
    fn every_engine_cause() -> Vec<EngineCause> {
        const VARIANTS: usize = 25;
        fn index(cause: &EngineCause) -> usize {
            match cause {
                EngineCause::Core { .. } => 0,
                EngineCause::Io { .. } => 1,
                EngineCause::Json { .. } => 2,
                EngineCause::InvalidUrl { .. } => 3,
                EngineCause::HostNotAllowed { .. } => 4,
                EngineCause::InsecureUrl { .. } => 5,
                EngineCause::TooManyRedirects { .. } => 6,
                EngineCause::HttpStatus { .. } => 7,
                EngineCause::Network { .. } => 8,
                EngineCause::NotAnInstaller { .. } => 9,
                EngineCause::TooLarge { .. } => 10,
                EngineCause::DigestMismatch { .. } => 11,
                EngineCause::ToolMissing { .. } => 12,
                EngineCause::Spawn { .. } => 13,
                EngineCause::Timeout { .. } => 14,
                EngineCause::CannotRunUnattended { .. } => 15,
                EngineCause::ReceiptFormat { .. } => 16,
                EngineCause::NoDriver { .. } => 17,
                EngineCause::MissingArtifact { .. } => 18,
                EngineCause::UpgradeNotSupported { .. } => 19,
                EngineCause::MixedOperationKinds { .. } => 20,
                EngineCause::UpdateSourceNotWinget { .. } => 21,
                EngineCause::Inventory { .. } => 22,
                EngineCause::ResumeFormat { .. } => 23,
                EngineCause::ArtifactChanged(_) => 24,
            }
        }
        let causes = vec![
            EngineCause::Core {
                cause: CoreCause::UnknownApplication { app_id: app("x") },
            },
            EngineCause::Io {
                action: IoAction::Create,
                path: path(),
                kind: std::io::ErrorKind::Other,
                detail: FOREIGN.to_owned(),
            },
            EngineCause::Json {
                path: path(),
                line: 3,
                column: 14,
                detail: FOREIGN.to_owned(),
            },
            EngineCause::ToolMissing {
                tool: RequiredTool::Winget,
            },
            EngineCause::Spawn {
                program: "winget".to_owned(),
                kind: std::io::ErrorKind::Other,
                detail: FOREIGN.to_owned(),
            },
            EngineCause::Timeout {
                program: "setup.exe".to_owned(),
                seconds: 1800,
            },
            EngineCause::CannotRunUnattended {
                app_id: app("x"),
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            EngineCause::ReceiptFormat {
                path: path(),
                found: 9,
                expected: 1,
            },
            EngineCause::NoDriver {
                source_kind: SourceKind::Direct,
            },
            EngineCause::MissingArtifact { app_id: app("x") },
            EngineCause::UpgradeNotSupported {
                source_kind: SourceKind::Direct,
            },
            EngineCause::MixedOperationKinds { app_id: app("x") },
            EngineCause::UpdateSourceNotWinget { app_id: app("x") },
            EngineCause::Inventory {
                detail: FOREIGN.to_owned(),
            },
            EngineCause::ResumeFormat {
                path: path(),
                found: 9,
                expected: 1,
            },
            EngineCause::ArtifactChanged(Box::new(ArtifactChange {
                path: path(),
                recorded: Sha256Digest::from_bytes([0xab; 32]),
                actual: Sha256Digest::from_bytes([0xcd; 32]),
            })),
        ];
        let mut causes = causes;
        causes.extend(transfer_causes());
        let covered: BTreeSet<usize> = causes.iter().map(index).collect();
        assert_eq!(covered.len(), VARIANTS);
        assert_eq!(causes.len(), VARIANTS);
        causes
    }

    /// One cause per variant of the engine that is about an address or a download.
    fn transfer_causes() -> Vec<EngineCause> {
        vec![
            EngineCause::InvalidUrl {
                url: "example".to_owned(),
                reason: UrlRefusal::NoScheme,
            },
            EngineCause::HostNotAllowed {
                host: "evil.example".to_owned(),
                url: url(),
                redirect: None,
            },
            EngineCause::InsecureUrl {
                url: url(),
                redirect: None,
            },
            EngineCause::TooManyRedirects {
                url: url(),
                limit: 5,
            },
            EngineCause::HttpStatus {
                url: url(),
                status: 404,
            },
            EngineCause::Network {
                url: url(),
                detail: FOREIGN.to_owned(),
            },
            EngineCause::NotAnInstaller {
                url: url(),
                refusal: InstallerRefusal::DeclaredWebPage {
                    media: "text/html".to_owned(),
                },
            },
            EngineCause::TooLarge {
                url: url(),
                limit: 2 * 1024 * 1024 * 1024,
            },
            EngineCause::DigestMismatch {
                url: url(),
                expected: Sha256Digest::from_bytes([0xab; 32]),
                actual: Sha256Digest::from_bytes([0xcd; 32]),
            },
        ]
    }

    /// One cause per variant of the catalog, with the foreign detail as [`FOREIGN`].
    fn every_core_cause() -> Vec<CoreCause> {
        const VARIANTS: usize = 14;
        fn index(cause: &CoreCause) -> usize {
            match cause {
                CoreCause::InvalidIdentifier { .. } => 0,
                CoreCause::PriorityOutOfRange { .. } => 1,
                CoreCause::Read { .. } => 2,
                CoreCause::Parse { .. } => 3,
                CoreCause::DuplicateApplication { .. } => 4,
                CoreCause::UnknownApplication { .. } => 5,
                CoreCause::UnknownProfile { .. } => 6,
                CoreCause::ProfileCycle { .. } => 7,
                CoreCause::DependencyOrderImpossible { .. } => 8,
                CoreCause::MissingEmbeddedFile { .. } => 9,
                CoreCause::EmbeddedCatalogEmpty { .. } => 10,
                CoreCause::NamedTwice { .. } => 11,
                CoreCause::MinVersionNotSupported { .. } => 12,
                CoreCause::Format { .. } => 13,
            }
        }
        let causes = vec![
            CoreCause::InvalidIdentifier {
                kind: IdentifierKind::Application,
                value: "Bad Name".to_owned(),
                reason: IdentifierRefusal::ForbiddenCharacter,
            },
            CoreCause::PriorityOutOfRange { value: 2000 },
            CoreCause::Read {
                path: path(),
                kind: std::io::ErrorKind::Other,
                detail: FOREIGN.to_owned(),
            },
            CoreCause::Parse {
                path: path(),
                detail: FOREIGN.to_owned(),
            },
            CoreCause::DuplicateApplication { app_id: app("x") },
            CoreCause::UnknownApplication { app_id: app("x") },
            CoreCause::UnknownProfile {
                name: "ghost".to_owned(),
            },
            CoreCause::ProfileCycle {
                chain: names(&["a", "b", "a"]),
            },
            CoreCause::DependencyOrderImpossible {
                unorderable: names(&["a", "b", "c"]),
            },
            CoreCause::MissingEmbeddedFile {
                name: "apps.toml".to_owned(),
            },
            CoreCause::EmbeddedCatalogEmpty {
                directory: "apps".to_owned(),
            },
            CoreCause::NamedTwice {
                path: path(),
                list: ProfileList::Application,
                name: "x".to_owned(),
            },
            CoreCause::MinVersionNotSupported {
                path: path(),
                app_id: app("x"),
            },
            CoreCause::Format {
                path: path(),
                found: 3,
                newest: 2,
            },
        ];
        let covered: BTreeSet<usize> = causes.iter().map(index).collect();
        assert_eq!(covered.len(), VARIANTS);
        assert_eq!(causes.len(), VARIANTS);
        causes
    }

    /// The branches inside a variant: every nested closed enum, every I/O kind with a
    /// sentence of its own, and a JSON failure with and without a position.
    fn engine_branches() -> Vec<EngineCause> {
        let mut causes = Vec::new();
        for action in [
            IoAction::Create,
            IoAction::Save,
            IoAction::Write,
            IoAction::List,
            IoAction::MarkDone,
            IoAction::Read,
            IoAction::Share,
            IoAction::Open,
        ] {
            for kind in [
                std::io::ErrorKind::NotFound,
                std::io::ErrorKind::PermissionDenied,
                std::io::ErrorKind::Other,
            ] {
                causes.push(EngineCause::Io {
                    action,
                    path: path(),
                    kind,
                    detail: FOREIGN.to_owned(),
                });
            }
        }
        for kind in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::Other,
        ] {
            causes.push(EngineCause::Spawn {
                program: "winget".to_owned(),
                kind,
                detail: FOREIGN.to_owned(),
            });
        }
        for via in [None, Some("https://middle.example/hop".to_owned())] {
            let redirect = Some(RedirectOrigin {
                declared: url(),
                via,
            });
            causes.push(EngineCause::HostNotAllowed {
                host: "evil.example".to_owned(),
                url: "https://evil.example/x".to_owned(),
                redirect: redirect.clone(),
            });
            causes.push(EngineCause::InsecureUrl {
                url: "http://evil.example/x".to_owned(),
                redirect,
            });
        }
        causes.push(EngineCause::Json {
            path: path(),
            line: 0,
            column: 0,
            detail: FOREIGN.to_owned(),
        });
        for reason in [
            UrlRefusal::NoScheme,
            UrlRefusal::UnsupportedScheme,
            UrlRefusal::UserInfo,
            UrlRefusal::Ipv6Host,
            UrlRefusal::InvalidPort,
            UrlRefusal::NoHost,
        ] {
            causes.push(EngineCause::InvalidUrl { url: url(), reason });
        }
        for tool in [
            RequiredTool::Winget,
            RequiredTool::Choco,
            RequiredTool::Uninstaller,
        ] {
            causes.push(EngineCause::ToolMissing { tool });
        }
        for obstacle in UnattendedObstacle::ALL {
            causes.push(EngineCause::CannotRunUnattended {
                app_id: app("x"),
                obstacle,
            });
        }
        for refusal in installer_refusals() {
            causes.push(EngineCause::NotAnInstaller {
                url: url(),
                refusal,
            });
        }
        causes.push(EngineCause::Timeout {
            program: "setup.exe".to_owned(),
            seconds: 1,
        });
        causes.push(EngineCause::TooManyRedirects {
            url: url(),
            limit: 1,
        });
        causes
    }

    /// Every way bytes can be refused, with and without a declared media type.
    fn installer_refusals() -> Vec<InstallerRefusal> {
        let kinds = [
            ContentKind::PortableExecutable,
            ContentKind::WindowsInstallerPackage,
            ContentKind::Html,
            ContentKind::Archive,
            ContentKind::Unrecognised,
        ];
        let mut refusals = vec![
            InstallerRefusal::DeclaredText {
                media: "text/plain".to_owned(),
            },
            InstallerRefusal::WrongKind {
                found: ContentKind::Html,
                expected: Vec::new(),
                media: None,
            },
        ];
        for found in kinds {
            refusals.push(InstallerRefusal::WrongKind {
                found,
                expected: vec![ContentKind::Archive, ContentKind::PortableExecutable],
                media: None,
            });
            refusals.push(InstallerRefusal::WrongKind {
                found,
                expected: vec![ContentKind::Archive],
                media: Some("application/octet-stream".to_owned()),
            });
        }
        refusals
    }

    fn core_branches() -> Vec<CoreCause> {
        let mut causes = Vec::new();
        for kind in [
            IdentifierKind::Application,
            IdentifierKind::Category,
            IdentifierKind::Profile,
        ] {
            for reason in [
                IdentifierRefusal::Empty,
                IdentifierRefusal::TooLong,
                IdentifierRefusal::ForbiddenCharacter,
                IdentifierRefusal::EdgeSeparator,
            ] {
                causes.push(CoreCause::InvalidIdentifier {
                    kind,
                    value: "Bad Name".to_owned(),
                    reason,
                });
            }
        }
        for kind in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
        ] {
            causes.push(CoreCause::Read {
                path: path(),
                kind,
                detail: FOREIGN.to_owned(),
            });
        }
        causes.push(CoreCause::ProfileCycle {
            chain: names(&["a", "a"]),
        });
        causes.push(CoreCause::DependencyOrderImpossible {
            unorderable: names(&["a"]),
        });
        for list in [ProfileList::Setting, ProfileList::Parent] {
            causes.push(CoreCause::NamedTwice {
                path: path(),
                list,
                name: "x".to_owned(),
            });
        }
        causes.push(CoreCause::Format {
            path: path(),
            found: 2,
            newest: 1,
        });
        causes
    }

    fn loaders() -> (FluentLanguageLoader, FluentLanguageLoader) {
        (
            build_loader(Some(Language::En)),
            build_loader(Some(Language::Fr)),
        )
    }

    fn assert_sentence(text: &str, cause: &dyn std::fmt::Debug) {
        assert!(!text.trim().is_empty(), "{cause:?} renders as nothing");
        assert!(
            !text.contains('{') && !text.contains('$') && !text.contains("No localization"),
            "{cause:?} renders as {text:?}"
        );
    }

    #[test]
    fn a_missing_uninstaller_claims_neither_the_path_nor_an_installation() {
        let (en, fr) = loaders();
        let uninstaller = EngineCause::ToolMissing {
            tool: RequiredTool::Uninstaller,
        };
        let winget = EngineCause::ToolMissing {
            tool: RequiredTool::Winget,
        };
        for loader in [&en, &fr] {
            let text = engine_cause_text(loader, &uninstaller);
            let lowered = text.to_lowercase();
            assert!(!text.contains("PATH"), "{text:?}");
            assert!(!lowered.contains("installed"), "{text:?}");
            assert!(!lowered.contains("installé"), "{text:?}");
            let looked_up = engine_cause_text(loader, &winget);
            assert!(looked_up.contains("PATH"), "{looked_up:?}");
        }
        assert_eq!(
            engine_cause_text(&en, &uninstaller),
            "The uninstall program recorded in the receipt could not be found."
        );
        assert_eq!(
            engine_cause_text(&fr, &uninstaller),
            "Le programme de désinstallation enregistré dans le reçu est introuvable."
        );
    }

    #[test]
    fn every_engine_cause_is_a_sentence_in_both_languages() {
        let (en, fr) = loaders();
        let mut all = every_engine_cause();
        all.extend(engine_branches());
        for cause in &all {
            let english = engine_cause_text(&en, cause);
            let french = engine_cause_text(&fr, cause);
            assert_sentence(&english, cause);
            assert_sentence(&french, cause);
            assert_ne!(english, french, "{cause:?} is not translated");
        }
    }

    #[test]
    fn every_core_cause_is_a_sentence_in_both_languages() {
        let (en, fr) = loaders();
        let mut all = every_core_cause();
        all.extend(core_branches());
        for cause in &all {
            let english = core_cause_text(&en, cause);
            let french = core_cause_text(&fr, cause);
            assert_sentence(&english, cause);
            assert_sentence(&french, cause);
            assert_ne!(english, french, "{cause:?} is not translated");
        }
    }

    /// Lowercased on both sides, like the sweep through `english_left_in`. Only the value side
    /// of the messages is searched (see `message_text`), so a word that occurs only in a key
    /// name or a comment is not certified. A pass still does not prove that a sweep renders
    /// the message that holds the word.
    #[test]
    fn every_english_cause_word_occurs_in_the_english_messages() {
        let english =
            super::tests::message_text(include_str!("../i18n/en/winforge-cli.ftl")).to_lowercase();
        let vacuous: Vec<&&str> = ENGLISH_CAUSE_WORDS
            .iter()
            .filter(|word| !english.contains(**word))
            .collect();
        assert!(
            vacuous.is_empty(),
            "entries that match nothing in the message text: {vacuous:?}"
        );
        assert_eq!(english_left_in("The Plan mixes kinds"), Some("the plan"));
    }

    #[test]
    fn a_french_engine_cause_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        let mut all = every_engine_cause();
        all.extend(engine_branches());
        for cause in &all {
            let text = engine_cause_text(&fr, cause);
            assert_eq!(
                english_left_in(&text),
                None,
                "English left in {text:?} for {cause:?}"
            );
        }
    }

    #[test]
    fn a_french_core_cause_has_no_english_left_in_it() {
        let fr = build_loader(Some(Language::Fr));
        let mut all = every_core_cause();
        all.extend(core_branches());
        for cause in &all {
            let text = core_cause_text(&fr, cause);
            assert_eq!(
                english_left_in(&text),
                None,
                "English left in {text:?} for {cause:?}"
            );
        }
    }

    /// The refusals are produced by the readers, so that a reader that stopped typing one, or that
    /// named the wrong number or file, changes a sentence below.
    #[test]
    fn a_format_number_this_version_does_not_read_is_refused_in_both_languages() {
        use std::path::Path;

        use winforge_core::app::APPLICATION_FORMAT;
        use winforge_core::catalog::toml_io::{parse_application, parse_profile, parse_setting};
        use winforge_core::profile::PROFILE_FORMAT;
        use winforge_core::setting::SETTING_FORMAT;

        let (en, fr) = loaders();
        let file = Path::new("x.toml");
        let number = |found: u32| format!("format = {found}\n");
        let application = |found| parse_application(&number(found), file).unwrap_err();
        let setting = |found| parse_setting(&number(found), file).unwrap_err();
        let profile = |found| parse_profile(&number(found), file).unwrap_err();
        let one = |found: u32| {
            (
                format!(
                    "The file x.toml is in format {found}, and this version reads format 1 \
                     only."
                ),
                format!(
                    "Le fichier x.toml est au format {found}, et cette version ne lit que le \
                     format 1."
                ),
            )
        };
        let range = |found: u32| {
            (
                format!(
                    "The file x.toml is in format {found}, and this version reads formats 1 \
                     to 2."
                ),
                format!(
                    "Le fichier x.toml est au format {found}, et cette version lit les formats \
                     1 à 2."
                ),
            )
        };
        let mut cases = Vec::new();
        for found in [0, APPLICATION_FORMAT + 1] {
            cases.push((application(found), one(found)));
        }
        for found in [0, SETTING_FORMAT + 1] {
            cases.push((setting(found), one(found)));
        }
        for found in [0, PROFILE_FORMAT + 1] {
            cases.push((profile(found), range(found)));
        }
        for (error, (english, french)) in cases {
            assert_eq!(core_cause_text(&en, &error.cause()), english);
            assert_eq!(core_cause_text(&fr, &error.cause()), french);
        }
    }

    /// Each refusal names the file, what is wrong in it and what to remove.
    #[test]
    fn a_repeated_name_and_a_minimum_version_are_refused_in_both_languages() {
        use std::path::Path;

        use winforge_core::catalog::toml_io::parse_profile;

        let (en, fr) = loaders();
        let file = Path::new("x.toml");
        let twice = |text: &str| parse_profile(text, file).unwrap_err();
        let entry = "[[applications]]\napp_id = \"vlc\"\n";
        let applications = twice(&format!("name = \"x\"\n{entry}{entry}"));
        let entry = "[[settings]]\nsetting_id = \"dark\"\n";
        let settings = twice(&format!("name = \"x\"\n{entry}{entry}"));
        let parents = twice("name = \"x\"\ninherits = [\"base\", \"base\"]\n");
        let version = CoreError::MinVersionNotSupported {
            path: file.to_path_buf(),
            app_id: app("git"),
        };
        let cases = [
            (
                applications,
                (
                    "The profile x.toml names the application vlc twice. Keep one of the two \
                     lines.",
                    "Le profil x.toml nomme deux fois l'application vlc. Ne gardez qu'une des \
                     deux lignes.",
                ),
            ),
            (
                settings,
                (
                    "The profile x.toml names the setting dark twice. Keep one of the two lines.",
                    "Le profil x.toml nomme deux fois le réglage dark. Ne gardez qu'une des deux \
                     lignes.",
                ),
            ),
            (
                parents,
                (
                    "The profile x.toml names the parent profile base twice. Keep one of the two.",
                    "Le profil x.toml nomme deux fois le profil parent base. N'en gardez qu'un.",
                ),
            ),
            (
                version,
                (
                    "The file x.toml asks for a minimum version of git, which this version \
                     cannot check. Remove its min_version line.",
                    "Le fichier x.toml demande une version minimale de git, que cette version ne \
                     sait pas vérifier. Retirez sa ligne min_version.",
                ),
            ),
        ];
        for (error, (english, french)) in cases {
            assert_eq!(core_cause_text(&en, &error.cause()), english);
            assert_eq!(core_cause_text(&fr, &error.cause()), french);
        }
    }

    #[test]
    fn an_engine_cause_that_holds_a_catalog_cause_says_it_as_the_catalog_does() {
        let (en, fr) = loaders();
        let core = CoreCause::UnknownProfile {
            name: "ghost".to_owned(),
        };
        let wrapped = EngineCause::Core {
            cause: core.clone(),
        };
        assert_eq!(
            engine_cause_text(&en, &wrapped),
            core_cause_text(&en, &core)
        );
        assert_eq!(
            engine_cause_text(&fr, &wrapped),
            core_cause_text(&fr, &core)
        );
    }

    #[test]
    fn a_limit_in_bytes_and_a_limit_in_seconds_are_pinned_in_both_languages() {
        let (en, fr) = loaders();
        let too_large = EngineCause::TooLarge {
            url: url(),
            limit: 5 * 1024 * 1024 * 1024 + 512 * 1024 * 1024,
        };
        assert_eq!(
            engine_cause_text(&en, &too_large),
            "The download from https://example.com/setup.exe was refused: it is larger than \
             5.5 GiB, the most that is allowed."
        );
        assert_eq!(
            engine_cause_text(&fr, &too_large),
            "Le téléchargement depuis https://example.com/setup.exe a été refusé : il dépasse \
             5,5 Gio, le maximum autorisé."
        );
        let small = EngineCause::TooLarge {
            url: url(),
            limit: 900,
        };
        assert!(engine_cause_text(&en, &small).contains("larger than 900 B,"));
        assert!(engine_cause_text(&fr, &small).contains("dépasse 900 o,"));

        let timeout = |seconds| EngineCause::Timeout {
            program: "setup.exe".to_owned(),
            seconds,
        };
        assert_eq!(
            engine_cause_text(&en, &timeout(1800)),
            "setup.exe was stopped after running for more than 1800 seconds."
        );
        assert_eq!(
            engine_cause_text(&fr, &timeout(1800)),
            "setup.exe a été arrêté après plus de 1800 secondes d'exécution."
        );
        assert_eq!(
            engine_cause_text(&en, &timeout(1)),
            "setup.exe was stopped after running for more than 1 second."
        );
        assert_eq!(
            engine_cause_text(&fr, &timeout(1)),
            "setup.exe a été arrêté après plus de 1 seconde d'exécution."
        );
    }

    #[test]
    fn an_unorderable_set_is_never_called_a_cycle() {
        let (en, fr) = loaders();
        let several = CoreCause::DependencyOrderImpossible {
            unorderable: names(&["alpha", "beta", "gamma"]),
        };
        assert_eq!(
            core_cause_text(&en, &several),
            "No installation order was found for the selected applications and their \
             dependencies. Applications that could not be placed, in alphabetical order: \
             alpha, beta, gamma. This list is not a cycle: it holds every application still \
             waiting when none could be placed, which can include applications that are on \
             no cycle."
        );
        assert_eq!(
            core_cause_text(&fr, &several),
            "Aucun ordre d'installation n'a été trouvé pour les applications choisies et \
             leurs dépendances. Applications qui n'ont pas pu être placées, par ordre \
             alphabétique : alpha, beta, gamma. Cette liste n'est pas un cycle : elle réunit \
             toutes les applications encore en attente quand plus aucune ne pouvait être \
             placée, et peut inclure des applications qui ne sont sur aucun cycle."
        );
        // One name is an application that depends on itself: still no claim about a cycle
        // beyond the sentence above.
        let single = CoreCause::DependencyOrderImpossible {
            unorderable: names(&["alone"]),
        };
        for text in [core_cause_text(&en, &single), core_cause_text(&fr, &single)] {
            assert!(text.contains("alone"), "{text}");
            assert!(!text.contains("forms a cycle"), "{text}");
            assert!(!text.contains("forme un cycle"), "{text}");
        }
    }

    #[test]
    fn a_closed_profile_cycle_names_each_profile_once() {
        let (en, fr) = loaders();
        let cycle = CoreCause::ProfileCycle {
            chain: names(&["base", "dev", "base"]),
        };
        assert_eq!(
            core_cause_text(&en, &cycle),
            "Profile inheritance forms a cycle: base, dev, then back to base."
        );
        assert_eq!(
            core_cause_text(&fr, &cycle),
            "L'héritage entre profils forme un cycle : base, dev, puis retour à base."
        );
    }

    #[test]
    fn a_found_kind_that_is_an_installer_is_not_said_to_be_one_or_not() {
        let (en, fr) = loaders();
        let refusal = |found| EngineCause::NotAnInstaller {
            url: url(),
            refusal: InstallerRefusal::WrongKind {
                found,
                expected: vec![ContentKind::Archive],
                media: Some("application/x-msdownload".to_owned()),
            },
        };
        assert_eq!(
            engine_cause_text(&en, &refusal(ContentKind::PortableExecutable)),
            "The download from https://example.com/setup.exe was refused: the file is a \
             Windows executable, which is not what was expected (a ZIP archive); the \
             server's Content-Type was application/x-msdownload."
        );
        assert_eq!(
            engine_cause_text(&fr, &refusal(ContentKind::PortableExecutable)),
            "Le téléchargement depuis https://example.com/setup.exe a été refusé : le \
             fichier est un exécutable Windows, ce qui n'est pas ce qui était attendu (une \
             archive ZIP) ; le Content-Type du serveur \
             était application/x-msdownload."
        );
        for found in [
            ContentKind::PortableExecutable,
            ContentKind::WindowsInstallerPackage,
        ] {
            for text in [
                engine_cause_text(&en, &refusal(found)),
                engine_cause_text(&fr, &refusal(found)),
            ] {
                for claim in ["looks like", "not an installer", "pas un installeur"] {
                    assert!(!text.contains(claim), "{claim:?} in {text:?}");
                }
            }
        }
    }

    #[test]
    fn a_source_is_a_phrase_in_each_language_and_never_a_slug() {
        let (en, fr) = loaders();
        let no_driver = |source_kind| EngineCause::NoDriver { source_kind };
        let upgrade = |source_kind| EngineCause::UpgradeNotSupported { source_kind };
        assert_eq!(
            engine_cause_text(&en, &no_driver(SourceKind::Direct)),
            "This program cannot install from a direct download from the vendor."
        );
        assert_eq!(
            engine_cause_text(&fr, &no_driver(SourceKind::Direct)),
            "Ce programme ne sait pas installer depuis un téléchargement direct chez l'éditeur."
        );
        assert_eq!(
            engine_cause_text(&fr, &upgrade(SourceKind::WindowsFeature)),
            "Ce programme ne sait pas mettre à jour une application par les fonctionnalités facultatives de Windows."
        );
        for kind in [SourceKind::Store, SourceKind::WindowsFeature] {
            for cause in [no_driver(kind), upgrade(kind)] {
                for text in [
                    engine_cause_text(&en, &cause),
                    engine_cause_text(&fr, &cause),
                ] {
                    assert!(!text.contains(&kind.to_string()), "{text}");
                }
            }
        }
    }

    #[test]
    fn no_cause_sentence_nests_a_parenthesis_inside_another() {
        let (en, fr) = loaders();
        let mut engine = every_engine_cause();
        engine.extend(engine_branches());
        let mut core = every_core_cause();
        core.extend(core_branches());
        let texts = engine
            .iter()
            .flat_map(|cause| [engine_cause_text(&en, cause), engine_cause_text(&fr, cause)])
            .chain(
                core.iter()
                    .flat_map(|cause| [core_cause_text(&en, cause), core_cause_text(&fr, cause)]),
            );
        for text in texts {
            let mut depth = 0_u32;
            for character in text.chars() {
                match character {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                assert!(depth <= 1, "nested parentheses in {text:?}");
            }
        }
    }

    #[test]
    fn a_json_failure_names_a_position_only_when_it_has_one() {
        let (en, fr) = loaders();
        let json = |line, column| EngineCause::Json {
            path: path(),
            line,
            column,
            detail: FOREIGN.to_owned(),
        };
        let located = engine_cause_text(&en, &json(3, 14));
        assert!(located.contains("at line 3, column 14"), "{located}");
        assert!(engine_cause_text(&fr, &json(3, 14)).contains("ligne 3, colonne 14"));
        for text in [
            engine_cause_text(&en, &json(0, 0)),
            engine_cause_text(&fr, &json(0, 0)),
        ] {
            assert!(!text.contains("line") && !text.contains("ligne"), "{text}");
            assert!(text.contains(FOREIGN), "{text}");
        }
    }

    #[test]
    fn only_a_missing_path_and_a_refused_access_get_a_sentence_of_their_own() {
        let (en, fr) = loaders();
        let io = |kind| EngineCause::Io {
            action: IoAction::Open,
            path: path(),
            kind,
            detail: FOREIGN.to_owned(),
        };
        let missing = engine_cause_text(&en, &io(std::io::ErrorKind::NotFound));
        let denied = engine_cause_text(&fr, &io(std::io::ErrorKind::PermissionDenied));
        let other = engine_cause_text(&en, &io(std::io::ErrorKind::TimedOut));
        assert!(missing.ends_with("the path was not found."), "{missing}");
        assert!(denied.ends_with("l'accès est refusé."), "{denied}");
        assert!(other.ends_with(FOREIGN), "{other}");
        assert!(!missing.contains(FOREIGN) && !denied.contains(FOREIGN));
    }

    /// The keys a `.ftl` file defines: every line that starts with an identifier and `=`.
    fn defined_keys(source: &str) -> BTreeSet<String> {
        source
            .lines()
            .filter_map(|line| {
                let (key, _) = line.split_once('=')?;
                let key = key.trim_end();
                let valid = !key.is_empty()
                    && key.starts_with(|c: char| c.is_ascii_lowercase())
                    && key
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                valid.then(|| key.to_owned())
            })
            .collect()
    }

    /// Everything in `src/` that is not test code: each file up to its test module.
    fn production_source() -> String {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut text = String::new();
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if !path.is_file() {
                continue;
            }
            let source = std::fs::read_to_string(path).unwrap();
            let production = source.split("#[cfg(test)]").next().unwrap_or_default();
            text.push_str(production);
        }
        text
    }

    #[test]
    fn the_generic_error_frames_are_gone_and_every_key_has_a_caller() {
        let production = production_source();
        for (language, source) in [
            ("en", include_str!("../i18n/en/winforge-cli.ftl")),
            ("fr", include_str!("../i18n/fr/winforge-cli.ftl")),
        ] {
            let keys = defined_keys(source);
            for gone in ["error-catalog", "error-engine"] {
                assert!(!keys.contains(gone), "{language} still defines {gone}");
                assert!(
                    !production.contains(&format!("\"{gone}\"")),
                    "{gone} still has a caller"
                );
            }
            let orphans: Vec<&String> = keys
                .iter()
                .filter(|key| !production.contains(&format!("\"{key}\"")))
                .collect();
            assert!(
                orphans.is_empty(),
                "{language} keys with no caller: {orphans:?}"
            );
        }
    }
}

/// The typed causes of a failed operation, worded in both languages.
#[cfg(test)]
mod failure_cause_tests {
    use std::collections::BTreeSet;

    use i18n_embed::fluent::FluentLanguageLoader;
    use winforge_core::Version;
    use winforge_core::detection::{DetectionBlocker, DetectionFailure};
    use winforge_core::install::{ExitClass, UnattendedObstacle};
    use winforge_core::plan::{
        AcquisitionRefusal, FailureCause, IoFailureKind, OperationOutcome, PostRunDetection,
        StartRefusal, WhatRan,
    };
    use winforge_core::source::SourceKind;

    use super::{
        acquisition_refusal_text, detection_blocker_text, failure_cause_text, io_failure_kind_text,
        outcome_text, post_run_detection_text, start_refusal_text, what_ran_text,
    };
    use crate::locale::{Language, build_loader};

    /// What the system said, as it came: neither language translates it.
    const SYSTEM_WORDS: &str = "the words of the system";
    /// What the engine wrote for the logs: it must never be shown.
    const LOG_ENGLISH: &str = "a sentence written for the logs";

    fn loaders() -> (FluentLanguageLoader, FluentLanguageLoader) {
        (
            build_loader(Some(Language::En)),
            build_loader(Some(Language::Fr)),
        )
    }

    fn blocker() -> DetectionBlocker {
        DetectionBlocker::Failed {
            failure: DetectionFailure::NoCandidate,
        }
    }

    /// Every variant of each type, with a count the compiler holds through an exhaustive
    /// match: a new variant has to be placed here, and then rendered.
    fn every_io_failure() -> Vec<IoFailureKind> {
        let all = vec![
            IoFailureKind::NotFound,
            IoFailureKind::PermissionDenied,
            IoFailureKind::Other {
                detail: SYSTEM_WORDS.to_owned(),
            },
            IoFailureKind::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                IoFailureKind::NotFound => 0,
                IoFailureKind::PermissionDenied => 1,
                IoFailureKind::Other { .. } => 2,
                IoFailureKind::Unknown => 3,
            })
            .collect();
        assert_eq!(covered.len(), 4);
        all
    }

    fn every_acquisition_refusal() -> Vec<AcquisitionRefusal> {
        let all = vec![
            AcquisitionRefusal::AddressRefused,
            AcquisitionRefusal::Unreachable,
            AcquisitionRefusal::ServerRefused,
            AcquisitionRefusal::NotAnInstaller,
            AcquisitionRefusal::TooLarge,
            AcquisitionRefusal::DigestMismatch,
            AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::NotFound,
            },
            AcquisitionRefusal::NotDownloaded,
            AcquisitionRefusal::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                AcquisitionRefusal::AddressRefused => 0,
                AcquisitionRefusal::Unreachable => 1,
                AcquisitionRefusal::ServerRefused => 2,
                AcquisitionRefusal::NotAnInstaller => 3,
                AcquisitionRefusal::TooLarge => 4,
                AcquisitionRefusal::DigestMismatch => 5,
                AcquisitionRefusal::NotSaved { .. } => 6,
                AcquisitionRefusal::NotDownloaded => 7,
                AcquisitionRefusal::Unknown => 8,
            })
            .collect();
        assert_eq!(covered.len(), 9);
        all
    }

    fn every_start_refusal() -> Vec<StartRefusal> {
        let all = vec![
            StartRefusal::CouldNotStart {
                failure: IoFailureKind::PermissionDenied,
            },
            StartRefusal::TimedOut { seconds: 1800 },
            StartRefusal::NeedsWindow {
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            StartRefusal::LogUnavailable {
                failure: IoFailureKind::NotFound,
            },
            StartRefusal::NoInstallerFile,
            StartRefusal::UpdateNotSupported,
            StartRefusal::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                StartRefusal::CouldNotStart { .. } => 0,
                StartRefusal::TimedOut { .. } => 1,
                StartRefusal::NeedsWindow { .. } => 2,
                StartRefusal::LogUnavailable { .. } => 3,
                StartRefusal::NoInstallerFile => 4,
                StartRefusal::UpdateNotSupported => 5,
                StartRefusal::Unknown => 6,
            })
            .collect();
        assert_eq!(covered.len(), 7);
        all
    }

    fn every_post_run_detection() -> Vec<PostRunDetection> {
        let all = vec![
            PostRunDetection::Inconclusive { blocker: blocker() },
            PostRunDetection::NotFoundAfterwards,
            PostRunDetection::VersionsRead {
                before: Some(Version::parse("1.2.3")),
                after: Some(Version::parse("4.5.6")),
            },
            PostRunDetection::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                PostRunDetection::Inconclusive { .. } => 0,
                PostRunDetection::NotFoundAfterwards => 1,
                PostRunDetection::VersionsRead { .. } => 2,
                PostRunDetection::Unknown => 3,
            })
            .collect();
        assert_eq!(covered.len(), 4);
        all
    }

    fn every_what_ran() -> Vec<WhatRan> {
        let all = vec![
            WhatRan::Winget,
            WhatRan::Chocolatey,
            WhatRan::Msiexec,
            WhatRan::DownloadedInstaller,
            WhatRan::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                WhatRan::Winget => 0,
                WhatRan::Chocolatey => 1,
                WhatRan::Msiexec => 2,
                WhatRan::DownloadedInstaller => 3,
                WhatRan::Unknown => 4,
            })
            .collect();
        assert_eq!(covered.len(), 5);
        all
    }

    fn every_failure_cause() -> Vec<FailureCause> {
        let all = vec![
            FailureCause::NotInCatalog,
            FailureCause::NotInstalled,
            FailureCause::DetectionInconclusive { blocker: blocker() },
            FailureCause::ElevationRequired,
            FailureCause::SourceNotSupported {
                source: SourceKind::Store,
            },
            FailureCause::InstallerNotObtained {
                refusal: AcquisitionRefusal::DigestMismatch,
            },
            FailureCause::DriverCouldNotStart {
                refusal: StartRefusal::NoInstallerFile,
            },
            FailureCause::ProgramFailed {
                what_ran: WhatRan::Msiexec,
                after: PostRunDetection::NotFoundAfterwards,
            },
            FailureCause::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                FailureCause::NotInCatalog => 0,
                FailureCause::NotInstalled => 1,
                FailureCause::DetectionInconclusive { .. } => 2,
                FailureCause::ElevationRequired => 3,
                FailureCause::SourceNotSupported { .. } => 4,
                FailureCause::InstallerNotObtained { .. } => 5,
                FailureCause::DriverCouldNotStart { .. } => 6,
                FailureCause::ProgramFailed { .. } => 7,
                FailureCause::Unknown => 8,
            })
            .collect();
        assert_eq!(covered.len(), 9);
        all
    }

    /// Words of the English messages that must not survive into a French clause.
    ///
    /// This list is NOT a duplicate of the window's `ENGLISH_WORDS` in
    /// `crates/winforge-gui/tests/engine_causes.rs` and must stay separate: the command line
    /// renders clauses and its message is lowercase (`failure-cause-not-in-catalog`), while
    /// the window renders sentences and its message is capitalised
    /// (`cause-failure-not-in-catalog`). Under a case-sensitive `contains` the two spellings
    /// are disjoint, so merging the lists would make one of the two entries inert.
    const ENGLISH_WORDS: [&str; 10] = [
        "cannot",
        "could not",
        "needs",
        "the catalog",
        "installer",
        "without a window",
        "was not found",
        "afterwards",
        "This program",
        "not a success",
    ];

    #[test]
    fn every_english_word_occurs_in_the_english_messages() {
        // Case-sensitive, like the sweep through `assert_every_variant_is_worded`. Only the
        // value side of the messages is searched, so a word that occurs only in a key name or
        // a comment is not certified. This does not prove that a sweep reaches the message
        // that holds the word.
        let english = super::tests::message_text(include_str!("../i18n/en/winforge-cli.ftl"));
        let vacuous: Vec<&&str> = ENGLISH_WORDS
            .iter()
            .filter(|word| !english.contains(**word))
            .collect();
        assert!(
            vacuous.is_empty(),
            "entries that match nothing in the message text: {vacuous:?}"
        );
    }

    /// Each variant of a type renders to a clause of its own in each language, and the French
    /// carries no English. The system's own words are the one value both languages show as it came.
    fn assert_every_variant_is_worded<T: std::fmt::Debug>(
        values: &[T],
        render: &dyn Fn(&FluentLanguageLoader, &T) -> String,
    ) {
        let (en, fr) = loaders();
        let mut english_seen = BTreeSet::new();
        let mut french_seen = BTreeSet::new();
        for value in values {
            let english = render(&en, value);
            let french = render(&fr, value);
            let name = format!("{value:?}");
            for text in [&english, &french] {
                assert!(!text.trim().is_empty(), "{name} renders as nothing");
                assert!(
                    !text.contains('{') && !text.contains('$') && !text.contains("No localization"),
                    "{name} renders as {text:?}"
                );
            }
            if english.contains(SYSTEM_WORDS) {
                assert!(french.contains(SYSTEM_WORDS), "{name}: {french:?}");
            } else {
                assert_ne!(english, french, "{name} is not translated");
                for word in ENGLISH_WORDS {
                    assert!(!french.contains(word), "{word:?} left in {french:?}");
                }
            }
            english_seen.insert(english);
            french_seen.insert(french);
        }
        assert_eq!(english_seen.len(), values.len(), "two variants read alike");
        assert_eq!(french_seen.len(), values.len(), "two variants read alike");
    }

    #[test]
    fn every_failure_cause_has_a_clause_in_both_languages() {
        assert_every_variant_is_worded(&every_failure_cause(), &failure_cause_text);
    }

    #[test]
    fn every_acquisition_refusal_has_a_clause_in_both_languages() {
        assert_every_variant_is_worded(&every_acquisition_refusal(), &acquisition_refusal_text);
    }

    #[test]
    fn every_start_refusal_has_a_clause_in_both_languages() {
        assert_every_variant_is_worded(&every_start_refusal(), &start_refusal_text);
    }

    #[test]
    fn every_io_failure_has_a_clause_in_both_languages() {
        assert_every_variant_is_worded(&every_io_failure(), &io_failure_kind_text);
    }

    #[test]
    fn every_post_run_detection_has_a_clause_in_both_languages() {
        assert_every_variant_is_worded(&every_post_run_detection(), &post_run_detection_text);
    }

    #[test]
    fn every_program_that_ran_has_a_name_in_both_languages() {
        let (en, fr) = loaders();
        let names: BTreeSet<String> = every_what_ran()
            .into_iter()
            .map(|what_ran| {
                let english = what_ran_text(&en, what_ran);
                let french = what_ran_text(&fr, what_ran);
                assert!(!english.is_empty() && !french.is_empty(), "{what_ran:?}");
                assert!(
                    !english.contains('{') && !french.contains('{'),
                    "{what_ran:?}"
                );
                english
            })
            .collect();
        assert_eq!(names.len(), 5, "two programs read alike");
        // The fallback is the one name that is a phrase: it invents no program.
        assert_ne!(
            what_ran_text(&en, WhatRan::Unknown),
            what_ran_text(&fr, WhatRan::Unknown)
        );
    }

    #[test]
    fn a_fallback_concludes_nothing_and_says_so_in_the_same_words_everywhere() {
        let (en, fr) = loaders();
        for loader in [&en, &fr] {
            let doctrine = detection_blocker_text(loader, &DetectionBlocker::Unknown);
            for text in [
                failure_cause_text(loader, &FailureCause::Unknown),
                acquisition_refusal_text(loader, &AcquisitionRefusal::Unknown),
                start_refusal_text(loader, &StartRefusal::Unknown),
                io_failure_kind_text(loader, &IoFailureKind::Unknown),
                post_run_detection_text(loader, &PostRunDetection::Unknown),
            ] {
                assert_eq!(text, doctrine);
            }
        }
    }

    #[test]
    fn what_a_cause_holds_reaches_the_sentence() {
        let (en, _) = loaders();
        assert_eq!(
            failure_cause_text(
                &en,
                &FailureCause::DetectionInconclusive { blocker: blocker() }
            ),
            format!(
                "detection could not determine whether this application is installed ({}), so \
                 it is not updated",
                detection_blocker_text(&en, &blocker())
            )
        );
        assert!(
            start_refusal_text(&en, &StartRefusal::TimedOut { seconds: 1800 }).contains("1800")
        );
        assert!(
            start_refusal_text(&en, &StartRefusal::TimedOut { seconds: 1 }).contains("1 second ")
        );
        assert!(
            acquisition_refusal_text(
                &en,
                &AcquisitionRefusal::NotSaved {
                    failure: IoFailureKind::Other {
                        detail: SYSTEM_WORDS.to_owned()
                    }
                }
            )
            .contains(SYSTEM_WORDS)
        );
        let versions = post_run_detection_text(
            &en,
            &PostRunDetection::VersionsRead {
                before: None,
                after: Some(Version::parse("4.5.6")),
            },
        );
        assert_eq!(
            versions,
            "detection read no version before and 4.5.6 afterwards"
        );
        let program = failure_cause_text(
            &en,
            &FailureCause::ProgramFailed {
                what_ran: WhatRan::Chocolatey,
                after: PostRunDetection::NotFoundAfterwards,
            },
        );
        assert!(program.contains("Chocolatey"), "{program}");
        assert!(program.contains("not found afterwards"), "{program}");
    }

    #[test]
    fn a_failed_outcome_is_worded_from_its_cause_and_never_from_its_detail() {
        let (en, fr) = loaders();
        for exit_code in [Some(7), None] {
            let outcome = OperationOutcome::Failed {
                class: ExitClass::Failed,
                exit_code,
                detail: LOG_ENGLISH.to_owned(),
                cause: FailureCause::NotInCatalog,
            };
            for loader in [&en, &fr] {
                let text = outcome_text(loader, &outcome);
                assert!(!text.contains(LOG_ENGLISH), "{text}");
                assert!(
                    text.contains(&failure_cause_text(loader, &FailureCause::NotInCatalog)),
                    "{text}"
                );
                assert_eq!(text.contains('7'), exit_code.is_some(), "{text}");
            }
        }
    }

    /// A record line of the setting `id`, whose previous value and outcome are given.
    fn record_line(
        id: &str,
        previous: winforge_core::setting_record::PreviousValue,
        written: winforge_core::setting::RegistryValue,
        outcome: winforge_core::setting_record::SettingOutcome,
    ) -> winforge_core::setting_record::SettingRecordLine {
        use winforge_core::setting::{KeyPath, SettingHive, SettingId, ValueName};

        winforge_core::setting_record::SettingRecordLine {
            setting_id: SettingId::new(id).unwrap(),
            name: format!("Name of {id}"),
            hive: SettingHive::CurrentUser,
            key_path: KeyPath::new(r"Software\Example").unwrap(),
            value_name: ValueName::new("Value").unwrap(),
            previous,
            written,
            outcome,
        }
    }

    /// An unfinished record holding every outcome and every previous value.
    fn mixed_record() -> winforge_core::setting_record::SettingsRecord {
        use winforge_core::plan::PlanId;
        use winforge_core::setting::RegistryValue::{Dword, Sz};
        use winforge_core::setting_record::{
            PreviousValue, SETTINGS_RECORD_FORMAT, SettingOutcome, SettingsRecord,
        };

        let present = |value| PreviousValue::Present { value };
        let moment: jiff::Timestamp = "2026-12-03T11:00:00Z".parse().unwrap();
        SettingsRecord {
            format: SETTINGS_RECORD_FORMAT,
            plan_id: PlanId::from_text("20261203T110000Z"),
            started_at: moment,
            finished_at: None,
            lines: vec![
                record_line(
                    "written-number",
                    present(Dword { value: 1 }),
                    Dword { value: 0 },
                    SettingOutcome::Written,
                ),
                record_line(
                    "written-over-other",
                    PreviousValue::Other {
                        registry_type: "REG_BINARY".to_owned(),
                        data_hex: "0a".to_owned(),
                    },
                    Sz {
                        value: "Consolas".to_owned(),
                    },
                    SettingOutcome::Written,
                ),
                record_line(
                    "already",
                    present(Sz {
                        value: "Consolas".to_owned(),
                    }),
                    Sz {
                        value: "Consolas".to_owned(),
                    },
                    SettingOutcome::AlreadyCorrect,
                ),
                record_line(
                    "unrecorded-absent",
                    PreviousValue::Absent,
                    Dword { value: 1 },
                    SettingOutcome::OutcomeNotRecorded,
                ),
                record_line(
                    "unrecorded-unknown",
                    PreviousValue::Unknown,
                    Dword { value: 1 },
                    SettingOutcome::OutcomeNotRecorded,
                ),
                record_line(
                    "failed",
                    PreviousValue::Absent,
                    Dword { value: 1 },
                    SettingOutcome::Failed {
                        detail: "cannot write the value: access denied".to_owned(),
                    },
                ),
            ],
        }
    }

    #[test]
    fn a_settings_record_is_worded_for_every_outcome_in_both_languages() {
        use super::settings_record_report;
        use winforge_core::setting_record::SettingsRecord;

        let record = mixed_record();
        let moment = record.started_at;
        let (en, fr) = loaders();

        let english = settings_record_report(&en, &record);
        for expected in [
            "Settings run 20261203T110000Z, started 2026-12-03 11:00:00 UTC",
            "This run did not finish.",
            "Name of written-number (written-number): set to the number 0. It was the number 1.",
            "set to the text \"Consolas\". It was a value of kind REG_BINARY that this program does not write.",
            "Name of already (already): already the text \"Consolas\", nothing written.",
            "whether it was written was not recorded. It was no value.",
            "whether it was written was not recorded. It was not known.",
            "Name of failed (failed): not changed. cannot write the value: access denied",
            "Written: 2. Already correct: 1. Failed: 1.",
            "winforge settings show 20261203T110000Z",
        ] {
            assert!(english.contains(expected), "{expected}\n{english}");
        }

        let french = settings_record_report(&fr, &record);
        for expected in [
            "Exécution de réglages 20261203T110000Z, démarrée 2026-12-03 11:00:00 UTC",
            "Cette exécution n'est pas allée à son terme.",
            "réglé sur le nombre 0. C'était le nombre 1.",
            "C'était une valeur de type REG_BINARY que ce programme n'écrit pas.",
            "déjà le texte \"Consolas\", rien d'écrit.",
            "l'écriture n'a pas été consignée. C'était aucune valeur.",
            "l'écriture n'a pas été consignée. C'était inconnue.",
            "non modifié. cannot write the value: access denied",
            "Écrits : 2. Déjà conformes : 1. En échec : 1.",
        ] {
            assert!(french.contains(expected), "{expected}\n{french}");
        }

        // A finished record says when, in both languages.
        let finished = SettingsRecord {
            finished_at: Some(moment),
            ..record
        };
        assert!(settings_record_report(&en, &finished).contains("Finished 2026-12-03"));
        assert!(settings_record_report(&fr, &finished).contains("Terminée 2026-12-03"));
    }

    #[test]
    fn each_previous_value_has_its_own_words_in_both_languages() {
        use super::previous_value_text;
        use winforge_core::setting::RegistryValue::{Dword, Sz};
        use winforge_core::setting_record::PreviousValue;

        let present = |value| PreviousValue::Present { value };
        let (en, fr) = loaders();
        let all = [
            PreviousValue::Absent,
            present(Dword { value: 0 }),
            present(Sz {
                value: String::new(),
            }),
            PreviousValue::Other {
                registry_type: "REG_BINARY".to_owned(),
                data_hex: String::new(),
            },
            PreviousValue::Unknown,
        ];
        for loader in [&en, &fr] {
            let texts: std::collections::BTreeSet<String> = all
                .iter()
                .map(|previous| previous_value_text(loader, previous))
                .collect();
            assert_eq!(texts.len(), all.len(), "{texts:?}");
        }
    }
}
