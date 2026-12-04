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

//! The sentences the window says about data it was given: what a skip reason means, what an
//! outcome says, how an application row reads aloud.
//!
//! Every sentence here is a Fluent message. The data they describe (application names, the
//! catalog's descriptions, the engine's `detail` for a failure) is shown as it came, because it
//! is data and not text of this window. The causes the core reports as typed values (why
//! detection cannot decide, why an installer cannot run without a window) each have a message
//! of their own, and no code path turns one into a sentence by formatting it.

use winforge_core::app::Application;
use winforge_core::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
use winforge_core::ids::Category;
use winforge_core::install::{ExitClass, UnattendedObstacle};
use winforge_core::plan::{OperationOutcome, SkipReason};
use winforge_core::source::SourceKind;
use winforge_core::version::Version;

use crate::app::{LogLine, RowState};
use crate::i18n::{LOADER, fl};
use crate::machine::Presence;
use crate::model::Availability;
use crate::worker::EndKind;

/// How a category is called: the translation when there is one, else its identifier read as
/// words. The set of categories comes from the catalog, never from this code, so a category a
/// translation does not know yet still shows.
#[must_use]
pub fn category_label(category: &Category) -> String {
    let key = format!("category-name-{category}");
    if LOADER.has(&key) {
        return LOADER.get(&key);
    }
    let words = category.as_str().replace(['-', '.'], " ");
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// How a source is called.
#[must_use]
pub fn source_label(source: SourceKind) -> String {
    match source {
        SourceKind::Winget => fl!("source-winget"),
        SourceKind::Chocolatey => fl!("source-chocolatey"),
        SourceKind::Store => fl!("source-store"),
        SourceKind::Direct => fl!("source-direct"),
        SourceKind::WindowsFeature => fl!("source-feature"),
    }
}

/// Why an application cannot be ticked freely, as a sentence. `None` when nothing stands in the
/// way.
#[must_use]
pub fn unavailable_reason(availability: &Availability) -> Option<String> {
    match availability {
        Availability::Available => None,
        Availability::CannotBeDetected(_) => Some(fl!("unavailable-cannot-detect")),
        Availability::ExcludedHere(_) => Some(fl!("unavailable-excluded")),
        Availability::NoSource => Some(fl!("unavailable-no-source")),
        Availability::CannotRunSilently(_) => Some(fl!("unavailable-cannot-run-silently")),
    }
}

/// Why a kind of detection rule cannot be evaluated, as a sentence.
#[must_use]
pub fn detection_obstacle_cause(obstacle: DetectionObstacle) -> String {
    match obstacle {
        DetectionObstacle::Command => fl!("cause-detection-command"),
        DetectionObstacle::StoreApp => fl!("cause-detection-store-app"),
        DetectionObstacle::WindowsFeature => fl!("cause-detection-windows-feature"),
    }
}

/// Why looking for an application failed, as a sentence. The detail of
/// [`DetectionFailure::Other`] and the system messages inside the other variants are shown as
/// they came.
#[must_use]
pub fn detection_failure_cause(failure: &DetectionFailure) -> String {
    match failure {
        DetectionFailure::NoCandidate => fl!("cause-detection-no-candidate"),
        DetectionFailure::TooManyWildcards { path } => {
            fl!("cause-detection-too-many-wildcards", path = path.as_str())
        }
        DetectionFailure::LeavesKnownFolder { path } => {
            fl!("cause-detection-leaves-known-folder", path = path.as_str())
        }
        DetectionFailure::MissingEnvironment { variable } => fl!(
            "cause-detection-missing-environment",
            variable = variable.as_str()
        ),
        DetectionFailure::PathUnreadable { path, detail } => fl!(
            "cause-detection-path-unreadable",
            path = path.as_str(),
            detail = detail.as_str()
        ),
        DetectionFailure::RegistryUnreadable { key, detail } => fl!(
            "cause-detection-registry-unreadable",
            key = key.as_str(),
            detail = detail.as_str()
        ),
        DetectionFailure::Other { detail } => {
            fl!("cause-detection-other", detail = detail.as_str())
        }
    }
}

/// Why detection could not decide, as a sentence.
#[must_use]
pub fn detection_blocker_cause(blocker: &DetectionBlocker) -> String {
    match blocker {
        DetectionBlocker::Unsupported { obstacle } => detection_obstacle_cause(*obstacle),
        DetectionBlocker::Failed { failure } => detection_failure_cause(failure),
    }
}

/// Why an installer cannot run without a window, as a sentence.
#[must_use]
pub fn unattended_obstacle_cause(obstacle: UnattendedObstacle) -> String {
    match obstacle {
        UnattendedObstacle::ResponseFileRequired => {
            fl!("cause-unattended-response-file-required")
        }
        UnattendedObstacle::DeployedByPackageManager => {
            fl!("cause-unattended-deployed-by-package-manager")
        }
        UnattendedObstacle::FamilyNotRecorded => fl!("cause-unattended-family-not-recorded"),
        UnattendedObstacle::NeedsWindow => fl!("cause-unattended-needs-window"),
    }
}

/// What detection found, as a sentence. `None` when there is nothing to say.
#[must_use]
pub fn presence_sentence(presence: &Presence) -> Option<String> {
    match presence {
        Presence::Present(Some(version)) => Some(fl!(
            "status-installed-version",
            version = version_text(version)
        )),
        Presence::Present(None) => Some(fl!("status-installed")),
        Presence::Absent | Presence::Unknown(_) => None,
    }
}

/// A version as shown.
#[must_use]
pub fn version_text(version: &Version) -> String {
    version.as_str().to_owned()
}

/// What a row of the application list says aloud: its name and description, what is known
/// about it on this computer, why it is unavailable if it is, and whether it is ticked.
///
/// `iced` 0.14 has no accessibility tree, so no screen reader reads this today. It is the one
/// place the sentence is written, shown as the row's tooltip, so that the day the toolkit
/// exposes names this is the text it is given.
#[must_use]
pub fn application_name(
    application: &Application,
    presence: Option<&Presence>,
    availability: &Availability,
    ticked: bool,
) -> String {
    let mut parts = vec![
        sentence_end(&application.name),
        sentence_end(&application.description),
    ];
    if let Some(sentence) = presence.and_then(presence_sentence) {
        parts.push(sentence);
    }
    if let Some(reason) = unavailable_reason(availability) {
        parts.push(reason);
    }
    parts.push(if ticked {
        fl!("access-ticked")
    } else {
        fl!("access-not-ticked")
    });
    parts.join(" ")
}

fn sentence_end(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.ends_with(['.', '!', '?']) {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.")
    }
}

/// Why an application was left out of a plan, as a sentence.
#[must_use]
pub fn skip_reason(reason: &SkipReason) -> String {
    match reason {
        SkipReason::AlreadyPresent {
            version: Some(version),
        } => fl!(
            "skip-already-present-version",
            version = version_text(version)
        ),
        SkipReason::AlreadyPresent { version: None } => fl!("skip-already-present"),
        SkipReason::NoSupportedSource => fl!("skip-no-source"),
        SkipReason::CannotRunUnattended { .. } => fl!("skip-cannot-run-silently"),
        SkipReason::DetectionUnsupported { .. } => fl!("skip-cannot-detect"),
        SkipReason::ExcludedInEnvironment { .. } => fl!("skip-excluded"),
        SkipReason::NotInCatalog => fl!("skip-not-in-catalog"),
        SkipReason::NotInstalled => fl!("skip-not-installed"),
        SkipReason::NoUpdateOffered { .. } => fl!("skip-no-update-offered"),
        SkipReason::PresenceDisputed { .. } => fl!("skip-presence-disputed"),
    }
}

/// The one word that says how an outcome ended: never a colour alone.
#[must_use]
pub fn outcome_word(outcome: &OperationOutcome) -> String {
    match outcome {
        OperationOutcome::Installed { .. } => fl!("outcome-installed"),
        OperationOutcome::AlreadyPresent { .. } => fl!("outcome-already-present"),
        OperationOutcome::InstalledPendingRestart { .. } => fl!("outcome-restart-needed"),
        OperationOutcome::ReportedButNotDetected { .. } | OperationOutcome::Failed { .. } => {
            fl!("outcome-failed")
        }
        OperationOutcome::Skipped { .. } => fl!("outcome-skipped"),
        OperationOutcome::Updated { .. } => fl!("outcome-updated"),
        OperationOutcome::UpdatedPendingRestart { .. } => fl!("outcome-updated-restart-needed"),
        OperationOutcome::UpdateDidNotMove { .. } => fl!("outcome-update-did-not-move"),
        OperationOutcome::UpdateMovedBackwards { .. } => fl!("outcome-update-moved-backwards"),
        OperationOutcome::UpdatedButNotDetected { .. } => fl!("outcome-update-not-detected"),
        OperationOutcome::UpdateUnverified { .. } => fl!("outcome-update-unverified"),
    }
}

/// What more there is to say about an outcome: the version found, or why it failed.
#[must_use]
pub fn outcome_detail(outcome: &OperationOutcome) -> Option<String> {
    match outcome {
        OperationOutcome::Installed {
            version: Some(version),
        }
        | OperationOutcome::AlreadyPresent {
            version: Some(version),
        }
        | OperationOutcome::InstalledPendingRestart {
            version: Some(version),
        } => Some(fl!("outcome-version", version = version_text(version))),
        OperationOutcome::Installed { version: None }
        | OperationOutcome::AlreadyPresent { version: None }
        | OperationOutcome::InstalledPendingRestart { version: None } => None,
        OperationOutcome::ReportedButNotDetected { exit_code } => {
            Some(fl!("failure-not-detected", code = (*exit_code)))
        }
        OperationOutcome::Failed {
            class,
            exit_code,
            detail,
        } => {
            let cause = failure_class(*class);
            Some(match exit_code {
                Some(code) => fl!(
                    "failure-with-code",
                    cause = cause,
                    code = (*code),
                    detail = detail.as_str()
                ),
                None => fl!("failure-no-code", cause = cause, detail = detail.as_str()),
            })
        }
        OperationOutcome::Skipped { reason } => Some(skip_reason(reason)),
        OperationOutcome::Updated { .. }
        | OperationOutcome::UpdatedPendingRestart { .. }
        | OperationOutcome::UpdateDidNotMove { .. }
        | OperationOutcome::UpdatedButNotDetected { .. }
        | OperationOutcome::UpdateMovedBackwards { .. }
        | OperationOutcome::UpdateUnverified { .. } => update_detail(outcome),
    }
}

/// What more there is to say about the outcome of an update, named after what was read.
///
/// The install outcomes are not its business and are listed by name, so that a new outcome has
/// to be decided here and in [`outcome_detail`] rather than fall through.
fn update_detail(outcome: &OperationOutcome) -> Option<String> {
    match outcome {
        OperationOutcome::Updated { from, to } => Some(fl!(
            "detail-updated",
            from = version_text(from),
            to = version_text(to)
        )),
        OperationOutcome::UpdatedPendingRestart { before, after } => {
            Some(pending_restart_detail(before.as_ref(), after.as_ref()))
        }
        OperationOutcome::UpdateDidNotMove { before, after } => Some(fl!(
            "failure-update-did-not-move",
            before = version_text(before),
            after = version_text(after)
        )),
        OperationOutcome::UpdatedButNotDetected { before: None } => {
            Some(fl!("failure-update-not-detected"))
        }
        OperationOutcome::UpdatedButNotDetected {
            before: Some(before),
        } => Some(fl!(
            "failure-update-not-detected-before",
            before = version_text(before)
        )),
        OperationOutcome::UpdateMovedBackwards { from, to } => Some(fl!(
            "failure-update-moved-backwards",
            from = version_text(from),
            to = version_text(to)
        )),
        OperationOutcome::UpdateUnverified {
            before,
            after,
            blocker,
        } => Some(unverified_detail(
            before.as_ref(),
            after.as_ref(),
            blocker.as_deref(),
        )),
        OperationOutcome::Installed { .. }
        | OperationOutcome::AlreadyPresent { .. }
        | OperationOutcome::InstalledPendingRestart { .. }
        | OperationOutcome::ReportedButNotDetected { .. }
        | OperationOutcome::Failed { .. }
        | OperationOutcome::Skipped { .. } => None,
    }
}

/// The sentence for an update that winget reported and that waits for a restart.
///
/// The wording follows which readings exist. It never claims a move the program did not read,
/// and never denies a reading it did: a restart that is pending after the new version was
/// already read says so, instead of saying that the new version cannot be read.
fn pending_restart_detail(before: Option<&Version>, after: Option<&Version>) -> String {
    match (before, after) {
        (None, None) => fl!("detail-updated-pending-restart-none"),
        (Some(before), None) => fl!(
            "detail-updated-pending-restart-before",
            before = version_text(before)
        ),
        (None, Some(after)) => fl!(
            "detail-updated-pending-restart-after",
            after = version_text(after)
        ),
        (Some(before), Some(after)) if after.is_newer_than(before) => fl!(
            "detail-updated-pending-restart-moved",
            before = version_text(before),
            after = version_text(after)
        ),
        (Some(before), Some(after)) => fl!(
            "detail-updated-pending-restart-both",
            before = version_text(before),
            after = version_text(after)
        ),
    }
}

/// The sentence for an update that could not be judged.
///
/// A named blocker wins over the readings: it is only set when detection could not look
/// afterwards, so there is no second reading to describe. Otherwise the wording follows which
/// readings exist and the verdict itself is never decided here.
fn unverified_detail(
    before: Option<&Version>,
    after: Option<&Version>,
    blocker: Option<&str>,
) -> String {
    if let Some(blocker) = blocker {
        return match before {
            Some(before) => fl!(
                "detail-update-unverified-blocker-before",
                before = version_text(before),
                blocker = blocker
            ),
            None => fl!("detail-update-unverified-blocker", blocker = blocker),
        };
    }
    match (before, after) {
        (None, None) => fl!("detail-update-unverified-none"),
        (Some(before), None) => fl!(
            "detail-update-unverified-before",
            before = version_text(before)
        ),
        (None, Some(after)) => fl!(
            "detail-update-unverified-after",
            after = version_text(after)
        ),
        (Some(before), Some(after)) => fl!(
            "detail-update-unverified-both",
            before = version_text(before),
            after = version_text(after)
        ),
    }
}

fn failure_class(class: ExitClass) -> String {
    match class {
        ExitClass::RebootInitiated => fl!("failure-class-restart-started"),
        ExitClass::AlreadyRunning => fl!("failure-class-already-running"),
        ExitClass::UserCancelled => fl!("failure-class-closed"),
        ExitClass::AnotherVersionPresent => fl!("failure-class-another-version"),
        ExitClass::NoApplicableUpgrade => fl!("failure-class-no-applicable-upgrade"),
        ExitClass::NoInstalledPackage => fl!("failure-class-no-installed-package"),
        ExitClass::Reported | ExitClass::RebootRequired | ExitClass::Failed => {
            fl!("failure-class-error")
        }
    }
}

/// How the run shows one application's state: a word, never a colour alone.
#[must_use]
pub fn state_word(state: &RowState) -> String {
    match state {
        RowState::Waiting => fl!("state-waiting"),
        RowState::Downloading { .. } => fl!("state-downloading"),
        RowState::Downloaded => fl!("state-downloaded"),
        RowState::Installing => fl!("state-installing"),
        RowState::Retrying { attempt, of } => {
            fl!("state-retrying", attempt = (*attempt), of = (*of))
        }
        RowState::Checking { .. } => fl!("state-checking"),
        RowState::Finished(outcome) => outcome_word(outcome),
        RowState::DownloadFailed(_) => fl!("state-download-failed"),
        RowState::NotAttempted => fl!("state-not-attempted"),
    }
}

/// The size of a download as the person reads it.
///
/// The unit is chosen from the value as it will be shown, so a size one byte below a mebibyte
/// reads `1.0 MiB` and never `1024.0 KiB`. The language owns the whole pattern, decimal
/// separator included: this code only hands over the whole part and the fraction digit.
#[must_use]
pub fn size_text(bytes: u64) -> String {
    const KIBI: f64 = 1024.0;
    // The largest whole part a band may show before the next band takes over.
    const BAND_LIMIT: u32 = 1024;
    if bytes < 1024 {
        return fl!("size-bytes", value = bytes.to_string());
    }
    #[allow(
        clippy::cast_precision_loss,
        reason = "a size shown with one decimal needs no more precision than f64 gives"
    )]
    let value = bytes as f64;
    let (whole, fraction) = split_tenths(value / KIBI);
    if whole.parse::<u32>().is_ok_and(|n| n < BAND_LIMIT) {
        return fl!("size-kilobytes", whole = whole, fraction = fraction);
    }
    let (whole, fraction) = split_tenths(value / (KIBI * KIBI));
    if whole.parse::<u32>().is_ok_and(|n| n < BAND_LIMIT) {
        return fl!("size-megabytes", whole = whole, fraction = fraction);
    }
    let (whole, fraction) = split_tenths(value / (KIBI * KIBI * KIBI));
    fl!("size-gigabytes", whole = whole, fraction = fraction)
}

/// Rounds to one fraction digit and returns the whole part and the digit as two numbers' text.
fn split_tenths(value: f64) -> (String, String) {
    let text = format!("{value:.1}");
    match text.split_once('.') {
        Some((whole, fraction)) => (whole.to_owned(), fraction.to_owned()),
        None => (text, "0".to_owned()),
    }
}

/// What a download says about how far it is, when it is measurable.
#[must_use]
pub fn download_progress(done: u64, total: Option<u64>) -> String {
    match total {
        Some(total) => fl!(
            "download-of",
            done = size_text(done),
            total = size_text(total)
        ),
        None => fl!("download-unknown-size", done = size_text(done)),
    }
}

/// A line of the log, written in the language shown.
#[must_use]
pub fn log_line(line: &LogLine) -> String {
    match line {
        LogLine::Started { total } => fl!("log-started", total = (*total)),
        LogLine::DownloadStarted { name } => fl!("log-download-started", name = name.as_str()),
        LogLine::DownloadFinished { name, bytes } => fl!(
            "log-download-finished",
            name = name.as_str(),
            size = size_text(*bytes)
        ),
        LogLine::DownloadFailed { name, message } => fl!(
            "log-download-failed",
            name = name.as_str(),
            detail = message.as_str()
        ),
        LogLine::Installing { name } => fl!("log-installing", name = name.as_str()),
        LogLine::Retrying { name, attempt, of } => fl!(
            "log-retrying",
            name = name.as_str(),
            attempt = (*attempt),
            of = (*of)
        ),
        LogLine::Checking { name, attempt } => {
            fl!("log-checking", name = name.as_str(), attempt = (*attempt))
        }
        LogLine::Notice { name, message } => {
            fl!(
                "log-notice",
                name = name.as_str(),
                detail = message.as_str()
            )
        }
        LogLine::Finished { name, outcome } => {
            let detail = outcome_detail(outcome).unwrap_or_default();
            fl!(
                "log-finished",
                name = name.as_str(),
                word = outcome_word(outcome),
                detail = detail
            )
        }
        LogLine::Ended(kind) => match kind {
            EndKind::Completed => fl!("log-ended-completed"),
            EndKind::Cancelled => fl!("log-ended-cancelled"),
            EndKind::RestartStarted { .. } => fl!("log-ended-restart"),
            EndKind::Aborted(detail) => fl!("log-ended-aborted", detail = detail.as_str()),
        },
    }
}
