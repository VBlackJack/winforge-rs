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
//! catalog's descriptions) is shown as it came, because it is data and not text of this
//! window. The engine's `detail` for a failure is winforge's own English and is for the logs:
//! it is not shown, the typed cause beside it is. The causes the core reports as typed values
//! (why detection cannot decide, why an installer cannot run without a window, why an
//! operation failed) each have a message of their own, and no code path turns one into a
//! sentence by formatting it.

use std::path::Path;

use winforge_core::app::Application;
use winforge_core::catalog::toml_io::OLDEST_FILE_FORMAT;
use winforge_core::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
use winforge_core::error::{CoreCause, ProfileList};
use winforge_core::ids::{AppId, Category, IdentifierKind, IdentifierRefusal};
use winforge_core::install::{ExitClass, UnattendedObstacle};
use winforge_core::plan::{
    AcquisitionRefusal, FailureCause, IoFailureKind, MIN_RESUME_FORMAT, OperationKind,
    OperationOutcome, PostRunDetection, SkipReason, StartRefusal, WhatRan,
};
use winforge_core::preferences::{PreferencesCause, WindowLanguage, WindowTheme};
use winforge_core::receipt::MIN_RECEIPT_FORMAT;
use winforge_core::source::SourceKind;
use winforge_core::version::Version;
use winforge_engine::profile_store::Taken;
use winforge_engine::verify::ContentKind;
use winforge_engine::{
    ArtifactChange, EngineCause, InstallerRefusal, IoAction, RedirectOrigin, RequiredTool,
    SavePreferenceCause, UpdateCheckError, UrlRefusal,
};

use crate::app::{LogLine, RowState};
use crate::i18n::{LOADER, fl};
use crate::launch::ElevationFailure;
use crate::machine::{Presence, ShellFailure};
use crate::model::{Availability, ProfileProblem, SaveFailure, StoreFailure};
use crate::preferences::NotSaved;
use crate::worker::{AbortCause, EndKind, RunWarning};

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

/// How a shipped profile is called: the translation when there is one, else its own name.
/// Only a profile that came from the shipped data is looked up here: a profile of the same name
/// from anywhere else keeps its own.
#[must_use]
pub fn shipped_profile_name(name: &str) -> String {
    let key = format!("profile-name-{name}");
    if LOADER.has(&key) {
        return LOADER.get(&key);
    }
    name.to_owned()
}

/// What a shipped profile is for: the translation when there is one, else `description`.
#[must_use]
pub fn shipped_profile_about(name: &str, description: &str) -> String {
    let key = format!("profile-about-{name}");
    if LOADER.has(&key) {
        return LOADER.get(&key);
    }
    description.to_owned()
}

/// What an application is, in a sentence: the translation when there is one, else
/// `description`, which is the catalog's own English.
///
/// The catalog is the base language of the product, so a description with no translation is
/// correct as it stands. A translation is a message called `app-about-` followed by the
/// application's id, in the language files. An id that is not a valid message name (one with a
/// dot) can never match, and keeps its description.
#[must_use]
pub fn application_about(id: &AppId, description: &str) -> String {
    let key = format!("app-about-{id}");
    if LOADER.has(&key) {
        return LOADER.get(&key);
    }
    description.to_owned()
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
        Availability::CannotBeDetected(DetectionObstacle::Unknown) => {
            Some(fl!("unavailable-cannot-detect-unknown"))
        }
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
        DetectionObstacle::Unknown => fl!("cause-detection-obstacle-unknown"),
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
        DetectionFailure::UnsupportedPlatform => fl!("cause-detection-unsupported-platform"),
        DetectionFailure::Other { detail } => {
            fl!("cause-detection-other", detail = detail.as_str())
        }
        DetectionFailure::Unknown => fl!("cause-detection-failure-unknown"),
    }
}

/// Why detection could not decide, as a sentence.
#[must_use]
pub fn detection_blocker_cause(blocker: &DetectionBlocker) -> String {
    match blocker {
        DetectionBlocker::Unsupported { obstacle } => detection_obstacle_cause(*obstacle),
        DetectionBlocker::Failed { failure } => detection_failure_cause(failure),
        DetectionBlocker::Unknown => fl!("cause-detection-blocker-unknown"),
    }
}

/// Why an operation failed, as a sentence.
///
/// It words the typed cause. The free-text `detail` the engine also writes is for the logs
/// and is not shown here.
#[must_use]
pub fn failure_cause(cause: &FailureCause) -> String {
    match cause {
        FailureCause::NotInCatalog => fl!("cause-failure-not-in-catalog"),
        FailureCause::NotInstalled => fl!("cause-failure-not-detected"),
        FailureCause::DetectionInconclusive { blocker } => fl!(
            "cause-failure-detection-inconclusive",
            blocker = detection_blocker_cause(blocker)
        ),
        FailureCause::ElevationRequired => fl!("cause-failure-elevation-required"),
        FailureCause::SourceNotSupported { source } => fl!(
            "cause-failure-source-not-supported",
            source = source_label(*source)
        ),
        FailureCause::InstallerNotObtained { refusal } => fl!(
            "cause-failure-not-obtained",
            refusal = acquisition_refusal_cause(refusal)
        ),
        FailureCause::DriverCouldNotStart { refusal } => fl!(
            "cause-failure-could-not-start",
            refusal = start_refusal_cause(refusal)
        ),
        FailureCause::ProgramFailed { what_ran, after } => fl!(
            "cause-failure-program-failed",
            program = what_ran_label(*what_ran),
            after = post_run_detection_cause(after)
        ),
        FailureCause::Unknown => fl!("cause-failure-unknown"),
    }
}

/// Why an installer could not be obtained, as a sentence.
#[must_use]
pub fn acquisition_refusal_cause(refusal: &AcquisitionRefusal) -> String {
    match refusal {
        AcquisitionRefusal::AddressRefused => fl!("cause-acquisition-address-refused"),
        AcquisitionRefusal::Unreachable => fl!("cause-acquisition-unreachable"),
        AcquisitionRefusal::ServerRefused => fl!("cause-acquisition-server-refused"),
        AcquisitionRefusal::NotAnInstaller => fl!("cause-acquisition-not-runnable"),
        AcquisitionRefusal::TooLarge => fl!("cause-acquisition-too-large"),
        AcquisitionRefusal::DigestMismatch => fl!("cause-acquisition-digest-mismatch"),
        AcquisitionRefusal::NotSaved { failure } => fl!(
            "cause-acquisition-not-saved",
            failure = io_failure_kind_cause(failure)
        ),
        AcquisitionRefusal::NotDownloaded => fl!("cause-acquisition-not-downloaded"),
        AcquisitionRefusal::Unknown => fl!("cause-acquisition-unknown"),
    }
}

/// Why a program could not be started or finished, as a sentence.
#[must_use]
pub fn start_refusal_cause(refusal: &StartRefusal) -> String {
    match refusal {
        StartRefusal::CouldNotStart { failure } => fl!(
            "cause-start-could-not-start",
            failure = io_failure_kind_cause(failure)
        ),
        StartRefusal::TimedOut { seconds } => {
            fl!("cause-start-timed-out", duration = duration_text(*seconds))
        }
        StartRefusal::NeedsWindow { obstacle } => fl!(
            "cause-start-needs-window",
            obstacle = unattended_obstacle_cause(*obstacle)
        ),
        StartRefusal::LogUnavailable { failure } => fl!(
            "cause-start-log-unavailable",
            failure = io_failure_kind_cause(failure)
        ),
        StartRefusal::NoInstallerFile => fl!("cause-start-no-file"),
        StartRefusal::UpdateNotSupported => fl!("cause-start-update-not-supported"),
        StartRefusal::Unknown => fl!("cause-start-unknown"),
    }
}

/// What the operating system said about a file or a program, as a clause. The system's own
/// words are shown as they came.
#[must_use]
pub fn io_failure_kind_cause(failure: &IoFailureKind) -> String {
    match failure {
        IoFailureKind::NotFound => fl!("cause-io-failure-not-found"),
        IoFailureKind::PermissionDenied => fl!("cause-io-failure-denied"),
        IoFailureKind::Other { detail } => {
            fl!("cause-io-failure-other", detail = detail.as_str())
        }
        IoFailureKind::Unknown => fl!("cause-io-failure-unknown"),
    }
}

/// What detection said after a program ran and failed, as a sentence.
#[must_use]
pub fn post_run_detection_cause(after: &PostRunDetection) -> String {
    match after {
        PostRunDetection::Inconclusive { blocker } => fl!(
            "cause-post-run-inconclusive",
            blocker = detection_blocker_cause(blocker)
        ),
        PostRunDetection::NotFoundAfterwards => fl!("cause-post-run-not-found"),
        PostRunDetection::VersionsRead { before, after } => {
            let reading = |version: &Option<Version>| {
                version
                    .as_ref()
                    .map_or_else(|| fl!("cause-post-run-no-version"), version_text)
            };
            fl!(
                "cause-post-run-versions",
                before = reading(before),
                after = reading(after)
            )
        }
        PostRunDetection::Unknown => fl!("cause-post-run-unknown"),
    }
}

/// Which program ran, as a noun phrase.
#[must_use]
pub fn what_ran_label(what_ran: WhatRan) -> String {
    match what_ran {
        WhatRan::Winget => fl!("cause-what-ran-winget"),
        WhatRan::Chocolatey => fl!("cause-what-ran-chocolatey"),
        WhatRan::Msiexec => fl!("cause-what-ran-msiexec"),
        WhatRan::DownloadedInstaller => fl!("cause-what-ran-downloaded-file"),
        WhatRan::Unknown => fl!("cause-what-ran-unknown"),
    }
}

/// Why an installer cannot run without a window, as a fragment spliced into a sentence.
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
        sentence_end(&application_about(
            &application.id,
            &application.description,
        )),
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
        SkipReason::Unknown => fl!("skip-unknown"),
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
            // `detail` is the engine's English for the logs: the sentence comes from `cause`.
            detail: _,
            cause,
        } => Some(match exit_code {
            Some(code) => fl!(
                "failure-with-code",
                cause = failure_class(*class),
                code = (*code),
                detail = failure_cause(cause)
            ),
            // With no exit code recorded, `class` carries no verdict this program obtained
            // from a program's exit, so no sentence is derived from it and nothing is said
            // about an installer: the cause stands alone.
            None => failure_cause(cause),
        }),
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
            blocker.as_ref(),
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
    blocker: Option<&DetectionBlocker>,
) -> String {
    if let Some(blocker) = blocker {
        return match before {
            Some(before) => fl!(
                "detail-update-unverified-blocker-before",
                before = version_text(before),
                blocker = detection_blocker_cause(blocker)
            ),
            None => fl!(
                "detail-update-unverified-blocker",
                blocker = detection_blocker_cause(blocker)
            ),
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
        ExitClass::Reported
        | ExitClass::RebootRequired
        | ExitClass::Failed
        | ExitClass::Unknown => {
            fl!("failure-class-error")
        }
    }
}

/// How the run shows one application's state: a word, never a colour alone.
///
/// The words of an installation. A run of updates is worded by [`state_word_for`].
#[must_use]
pub fn state_word(state: &RowState) -> String {
    state_word_for(OperationKind::Install, state)
}

/// How the run shows one application's state, in the vocabulary of what the run does.
///
/// One match per kind, each exhaustive over the states: a state added later has to choose its
/// words for an update as well, and cannot fall back to the installation's by default.
#[must_use]
pub fn state_word_for(kind: OperationKind, state: &RowState) -> String {
    match kind {
        OperationKind::Install => install_state_word(state),
        OperationKind::Update => update_state_word(state),
    }
}

fn install_state_word(state: &RowState) -> String {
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

fn update_state_word(state: &RowState) -> String {
    match state {
        RowState::Waiting => fl!("state-waiting"),
        RowState::Downloading { .. } => fl!("state-downloading"),
        RowState::Downloaded => fl!("state-downloaded-update"),
        RowState::Installing => fl!("state-updating"),
        RowState::Retrying { attempt, of } => {
            fl!("state-retrying-update", attempt = (*attempt), of = (*of))
        }
        RowState::Checking { .. } => fl!("state-checking-update"),
        RowState::Finished(outcome) => outcome_word(outcome),
        RowState::DownloadFailed(_) => fl!("state-download-failed"),
        RowState::NotAttempted => fl!("state-not-attempted-update"),
    }
}

/// The note under the row that is running: what is running, and that it gives no bar.
#[must_use]
pub fn running_note(kind: OperationKind) -> String {
    match kind {
        OperationKind::Install => fl!("state-installing-note"),
        OperationKind::Update => fl!("state-updating-note"),
    }
}

/// The note under the row that waits to try again, when its state word leaves something to say:
/// an update is retried because Windows was busy, and the column of state words is too narrow
/// to say so. An installation says its wait in the word itself.
#[must_use]
pub fn retry_note(kind: OperationKind) -> Option<String> {
    match kind {
        OperationKind::Install => None,
        OperationKind::Update => Some(fl!("state-retrying-note-update")),
    }
}

/// The note under the row whose result is being read again.
#[must_use]
pub fn checking_note(kind: OperationKind, attempt: u32) -> String {
    match kind {
        OperationKind::Install => fl!("state-checking-note", attempt = attempt),
        OperationKind::Update => fl!("state-checking-note-update", attempt = attempt),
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

/// A line of the log, written in the language shown, in the words of an installation.
/// A run of updates is worded by [`log_line_for`].
#[must_use]
pub fn log_line(line: &LogLine) -> String {
    log_line_for(OperationKind::Install, line)
}

/// A line of the log, in the vocabulary of what the run does.
#[must_use]
pub fn log_line_for(kind: OperationKind, line: &LogLine) -> String {
    match line {
        LogLine::Started { total } => fl!("log-started", total = (*total)),
        LogLine::DownloadStarted { name } => fl!("log-download-started", name = name.as_str()),
        LogLine::DownloadFinished { name, bytes } => fl!(
            "log-download-finished",
            name = name.as_str(),
            size = size_text(*bytes)
        ),
        LogLine::DownloadFailed { name, cause } => fl!(
            "log-download-failed",
            name = name.as_str(),
            detail = engine_cause(cause)
        ),
        LogLine::Installing { name } => match kind {
            OperationKind::Install => fl!("log-installing", name = name.as_str()),
            OperationKind::Update => fl!("log-updating", name = name.as_str()),
        },
        LogLine::Retrying { name, attempt, of } => match kind {
            OperationKind::Install => fl!(
                "log-retrying",
                name = name.as_str(),
                attempt = (*attempt),
                of = (*of)
            ),
            OperationKind::Update => fl!(
                "log-retrying-update",
                name = name.as_str(),
                attempt = (*attempt),
                of = (*of)
            ),
        },
        LogLine::Checking { name, attempt } => match kind {
            OperationKind::Install => {
                fl!("log-checking", name = name.as_str(), attempt = (*attempt))
            }
            OperationKind::Update => {
                fl!(
                    "log-checking-update",
                    name = name.as_str(),
                    attempt = (*attempt)
                )
            }
        },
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
        LogLine::Ended(end) => match end {
            EndKind::Completed => fl!("log-ended-completed"),
            EndKind::Cancelled => fl!("log-ended-cancelled"),
            EndKind::RestartStarted { .. } => match kind {
                OperationKind::Install => fl!("log-ended-restart"),
                OperationKind::Update => fl!("log-ended-restart-update"),
            },
            EndKind::Aborted(cause) => fl!("log-ended-aborted", detail = abort_cause(cause)),
        },
    }
}

/// Why a run could not carry on, as a sentence.
#[must_use]
pub fn abort_cause(cause: &AbortCause) -> String {
    match cause {
        AbortCause::Engine(cause) => engine_cause(cause),
        AbortCause::EndedWithoutReport => fl!("cause-run-ended-without-report"),
        AbortCause::AnotherRun => fl!("cause-another-run"),
    }
}

/// What went wrong beside a run that otherwise finished, as a sentence.
#[must_use]
pub fn run_warning(warning: &RunWarning) -> String {
    match warning {
        RunWarning::ReceiptNotSaved { cause } => {
            fl!(
                "cause-warning-receipt-not-saved",
                cause = engine_cause(cause)
            )
        }
        RunWarning::ResumeStateNotSaved { cause } => fl!(
            "cause-warning-resume-state-not-saved",
            cause = engine_cause(cause)
        ),
        // The engine worded this one itself, in English; it is shown as it came.
        RunWarning::Engine { detail } => detail.clone(),
    }
}

/// Why a file or a folder could not be handled, as a sentence. A failure the person can act on
/// (the file is not there, access is denied) has a sentence of its own; any other one shows the
/// system's message as it came.
fn file_failure(head: String, kind: std::io::ErrorKind, detail: &str) -> String {
    match kind {
        std::io::ErrorKind::NotFound => fl!("cause-file-not-found", head = head),
        std::io::ErrorKind::PermissionDenied => fl!("cause-file-permission-denied", head = head),
        _ => fl!("cause-file-other", head = head, detail = detail),
    }
}

fn io_action_head(action: IoAction, path: &str) -> String {
    match action {
        IoAction::Create => fl!("cause-io-create", path = path),
        IoAction::Save => fl!("cause-io-save", path = path),
        IoAction::Write => fl!("cause-io-write", path = path),
        IoAction::List => fl!("cause-io-list", path = path),
        IoAction::MarkDone => fl!("cause-io-mark-done", path = path),
        IoAction::Read => fl!("cause-io-read", path = path),
        IoAction::Share => fl!("cause-io-share", path = path),
        IoAction::Open => fl!("cause-io-open", path = path),
    }
}

/// The sentence for a program the engine needs and cannot find.
fn tool_missing_cause(tool: RequiredTool) -> String {
    match tool {
        RequiredTool::Winget => fl!("cause-tool-missing-winget"),
        RequiredTool::Choco => fl!("cause-tool-missing-choco"),
        RequiredTool::Uninstaller => fl!("cause-tool-missing-uninstaller"),
    }
}

/// Why a download address was refused, as a clause that completes a sentence.
fn url_refusal_cause(reason: UrlRefusal) -> String {
    match reason {
        UrlRefusal::NoScheme => fl!("cause-url-no-scheme"),
        UrlRefusal::UnsupportedScheme => fl!("cause-url-unsupported-scheme"),
        UrlRefusal::UserInfo => fl!("cause-url-user-info"),
        UrlRefusal::Ipv6Host => fl!("cause-url-ipv6-host"),
        UrlRefusal::InvalidPort => fl!("cause-url-invalid-port"),
        UrlRefusal::NoHost => fl!("cause-url-no-host"),
    }
}

/// What the first bytes of a download said it was, as a noun phrase without an article.
fn content_kind_name(kind: ContentKind) -> String {
    match kind {
        ContentKind::PortableExecutable => fl!("content-kind-executable"),
        ContentKind::WindowsInstallerPackage => fl!("content-kind-installer-package"),
        ContentKind::Html => fl!("content-kind-web-page"),
        ContentKind::Archive => fl!("content-kind-archive"),
        ContentKind::Unrecognised => fl!("content-kind-unrecognised"),
    }
}

/// How the last item of a list is joined to the others.
#[derive(Clone, Copy)]
enum Conjunction {
    /// Any one of the items would do: the accepted kinds of a file.
    Or,
    /// All the items at once: the applications that could not be placed.
    And,
}

/// Joins already localized items into one list with "or": the language owns the separators.
fn joined(items: &[String]) -> String {
    joined_with(items, Conjunction::Or)
}

/// Joins already localized items into one list: the language owns the separators.
fn joined_with(items: &[String], conjunction: Conjunction) -> String {
    let mut parts = items.iter();
    let Some(first) = parts.next() else {
        return String::new();
    };
    let mut joined = first.clone();
    let last = items.len().saturating_sub(1);
    for (index, item) in parts.enumerate() {
        joined = if index + 1 == last {
            match conjunction {
                Conjunction::Or => fl!("list-last", head = joined, last = item.as_str()),
                Conjunction::And => fl!("list-last-and", head = joined, last = item.as_str()),
            }
        } else {
            fl!("list-more", head = joined, next = item.as_str())
        };
    }
    joined
}

/// Why bytes were refused as an installer, as a clause that completes a sentence.
///
/// For [`InstallerRefusal::WrongKind`] the kind found can itself be an installer, when the
/// caller accepts only another kind of file, so the clause states what was found and what was
/// accepted and never suggests that what was found resembles an installer.
fn installer_refusal_cause(refusal: &InstallerRefusal) -> String {
    match refusal {
        InstallerRefusal::DeclaredWebPage { media } => {
            fl!("cause-refusal-web-page", media = media.as_str())
        }
        InstallerRefusal::DeclaredText { media } => {
            fl!("cause-refusal-text", media = media.as_str())
        }
        InstallerRefusal::WrongKind {
            found,
            expected,
            media,
        } => {
            let found = content_kind_name(*found);
            let expected: Vec<String> = expected.iter().copied().map(content_kind_name).collect();
            match (expected.is_empty(), media) {
                (true, None) => fl!("cause-refusal-wrong-kind-open", found = found),
                (true, Some(media)) => fl!(
                    "cause-refusal-wrong-kind-open-media",
                    found = found,
                    media = media.as_str()
                ),
                (false, None) => fl!(
                    "cause-refusal-wrong-kind",
                    found = found,
                    expected = joined(&expected)
                ),
                (false, Some(media)) => fl!(
                    "cause-refusal-wrong-kind-media",
                    found = found,
                    expected = joined(&expected),
                    media = media.as_str()
                ),
            }
        }
    }
}

/// A duration in whole seconds, as the person reads it.
#[must_use]
pub fn duration_text(seconds: u64) -> String {
    fl!("duration-seconds", count = seconds)
}

/// The sentence for a receipt or a resume state that could not be processed. `position` is the
/// line and the column, both 0 when the failure is not about the text itself.
fn json_cause(path: &str, position: (usize, usize), detail: &str) -> String {
    match position {
        (0, 0) => fl!("cause-json", path = path, detail = detail),
        (line, column) => fl!(
            "cause-json-at",
            path = path,
            line = (line),
            column = (column),
            detail = detail
        ),
    }
}

fn digest_cause(url: &str, expected: &str, actual: &str) -> String {
    fl!(
        "cause-engine-digest-mismatch",
        url = url,
        expected = expected,
        actual = actual
    )
}

/// The sentence for a receipt written in a format this version does not read. `formats` is the
/// one found and the newest one expected; the oldest comes from [`MIN_RECEIPT_FORMAT`], so the
/// message names the whole range without widening the error type.
fn receipt_format_cause(path: &str, formats: (u32, u32)) -> String {
    fl!(
        "cause-engine-receipt-format",
        path = path,
        found = (formats.0),
        min = (MIN_RECEIPT_FORMAT),
        expected = (formats.1)
    )
}

/// The sentence for a program that could not be started.
fn spawn_cause(program: &str, kind: std::io::ErrorKind, detail: &str) -> String {
    file_failure(fl!("cause-spawn-head", program = program), kind, detail)
}

/// The sentence for an installer that no longer has the bytes it had when it was saved.
fn artifact_changed_cause(change: &ArtifactChange) -> String {
    fl!(
        "cause-engine-artifact-changed",
        path = change.path.display().to_string(),
        recorded = change.recorded.to_string(),
        actual = change.actual.to_string()
    )
}

/// The sentence for a saved state written in a format this version does not read. `formats` is
/// the one found and the newest one expected; the oldest comes from [`MIN_RESUME_FORMAT`], so
/// the message names the whole range without widening the error type.
fn resume_format_cause(path: &str, formats: (u32, u32)) -> String {
    fl!(
        "cause-engine-resume-format",
        path = path,
        found = (formats.0),
        min = (MIN_RESUME_FORMAT),
        expected = (formats.1)
    )
}

fn invalid_url_cause(url: &str, reason: UrlRefusal) -> String {
    fl!(
        "cause-engine-invalid-url",
        url = url,
        reason = url_refusal_cause(reason)
    )
}

fn refused_file_cause(url: &str, refusal: &InstallerRefusal) -> String {
    fl!(
        "cause-engine-not-an-installer",
        url = url,
        reason = installer_refusal_cause(refusal)
    )
}

fn attended_only_cause(app_id: &str, obstacle: UnattendedObstacle) -> String {
    fl!(
        "cause-engine-cannot-run-unattended",
        app_id = app_id,
        obstacle = unattended_obstacle_cause(obstacle)
    )
}

fn host_cause(host: &str, url: &str, redirect: Option<&RedirectOrigin>) -> String {
    match redirect {
        None => fl!("cause-engine-host-not-allowed", host = host, url = url),
        Some(RedirectOrigin {
            declared,
            via: None,
        }) => fl!(
            "cause-engine-host-not-allowed-redirect",
            host = host,
            url = url,
            original = declared.as_str()
        ),
        Some(RedirectOrigin {
            declared,
            via: Some(via),
        }) => fl!(
            "cause-engine-host-not-allowed-redirect-chain",
            host = host,
            url = url,
            original = declared.as_str(),
            via = via.as_str()
        ),
    }
}

fn insecure_cause(url: &str, redirect: Option<&RedirectOrigin>) -> String {
    match redirect {
        None => fl!("cause-engine-insecure-url", url = url),
        Some(RedirectOrigin {
            declared,
            via: None,
        }) => fl!(
            "cause-engine-insecure-url-redirect",
            url = url,
            original = declared.as_str()
        ),
        Some(RedirectOrigin {
            declared,
            via: Some(via),
        }) => fl!(
            "cause-engine-insecure-url-redirect-chain",
            url = url,
            original = declared.as_str(),
            via = via.as_str()
        ),
    }
}

/// Why the engine stopped, as a sentence. The `detail` of a failure that came from the system,
/// the transport or a parser is shown as its author wrote it.
///
/// The sentence always ends with a period, whether or not the foreign message ended with one,
/// so that a banner or a log line can go on with a sentence of its own.
#[must_use]
pub fn engine_cause(cause: &EngineCause) -> String {
    sentence_end(&engine_cause_text(cause))
}

fn engine_cause_text(cause: &EngineCause) -> String {
    match cause {
        EngineCause::Core { cause } => core_cause(cause),
        EngineCause::Io {
            action,
            path,
            kind,
            detail,
        } => file_failure(
            io_action_head(*action, &path.display().to_string()),
            *kind,
            detail,
        ),
        EngineCause::Json {
            path,
            line,
            column,
            detail,
        } => json_cause(&path.display().to_string(), (*line, *column), detail),
        EngineCause::InvalidUrl { url, reason } => invalid_url_cause(url, *reason),
        EngineCause::HostNotAllowed {
            host,
            url,
            redirect,
        } => host_cause(host, url, redirect.as_ref()),
        EngineCause::InsecureUrl { url, redirect } => insecure_cause(url, redirect.as_ref()),
        EngineCause::TooManyRedirects { url, limit } => fl!(
            "cause-engine-too-many-redirects",
            url = url.as_str(),
            limit = (*limit)
        ),
        EngineCause::HttpStatus { url, status } => fl!(
            "cause-engine-http-status",
            url = url.as_str(),
            status = (*status)
        ),
        EngineCause::Network { url, detail } => fl!(
            "cause-engine-network",
            url = url.as_str(),
            detail = detail.as_str()
        ),
        EngineCause::NotAnInstaller { url, refusal } => refused_file_cause(url, refusal),
        EngineCause::TooLarge { url, limit } => fl!(
            "cause-engine-too-large",
            url = url.as_str(),
            limit = size_text(*limit)
        ),
        EngineCause::DigestMismatch {
            url,
            expected,
            actual,
        } => digest_cause(url, &expected.to_string(), &actual.to_string()),
        EngineCause::ToolMissing { tool } => tool_missing_cause(*tool),
        EngineCause::Spawn {
            program,
            kind,
            detail,
        } => spawn_cause(program, *kind, detail),
        EngineCause::Timeout { program, seconds } => fl!(
            "cause-engine-timeout",
            program = program.as_str(),
            duration = duration_text(*seconds)
        ),
        EngineCause::CannotRunUnattended { app_id, obstacle } => {
            attended_only_cause(app_id.as_ref(), *obstacle)
        }
        EngineCause::ReceiptFormat {
            path,
            found,
            expected,
        } => receipt_format_cause(&path.display().to_string(), (*found, *expected)),
        EngineCause::ResumeFormat {
            path,
            found,
            expected,
        } => resume_format_cause(&path.display().to_string(), (*found, *expected)),
        EngineCause::ArtifactChanged(change) => artifact_changed_cause(change),
        EngineCause::NoDriver { source_kind } => fl!(
            "cause-engine-no-driver",
            source = source_label(*source_kind)
        ),
        EngineCause::MissingArtifact { app_id } => {
            fl!("cause-engine-missing-artifact", app_id = app_id.to_string())
        }
        EngineCause::UpgradeNotSupported { source_kind } => fl!(
            "cause-engine-upgrade-not-supported",
            source = source_label(*source_kind)
        ),
        EngineCause::MixedOperationKinds { app_id } => fl!(
            "cause-engine-mixed-operation-kinds",
            app_id = app_id.to_string()
        ),
        EngineCause::UpdateSourceNotWinget { app_id } => fl!(
            "cause-engine-update-source-not-winget",
            app_id = app_id.to_string()
        ),
        EngineCause::Inventory { detail } => {
            fl!("cause-engine-inventory", detail = detail.as_str())
        }
    }
}

/// What an identifier names, with its article, to complete a sentence.
fn identifier_kind_name(kind: IdentifierKind) -> String {
    match kind {
        IdentifierKind::Application => fl!("identifier-kind-application"),
        IdentifierKind::Category => fl!("identifier-kind-category"),
        IdentifierKind::Profile => fl!("identifier-kind-profile"),
    }
}

/// Why an identifier was refused, as a clause that completes a sentence.
fn identifier_refusal_cause(reason: IdentifierRefusal) -> String {
    match reason {
        IdentifierRefusal::Empty => fl!("cause-identifier-empty"),
        IdentifierRefusal::TooLong => fl!("cause-identifier-too-long"),
        IdentifierRefusal::ForbiddenCharacter => fl!("cause-identifier-forbidden-character"),
        IdentifierRefusal::EdgeSeparator => fl!("cause-identifier-edge-separator"),
    }
}

/// The names of a profile loop, in the order inheritance visited them.
///
/// The core closes the chain by repeating the first name last. The sentence says the loop
/// returns to its start, so that name is shown once; a chain that is not closed is shown as it
/// is, because nothing here claims more than the payload holds.
fn profile_chain(chain: &[String]) -> String {
    let closed = chain.len() >= 2 && chain.first() == chain.last();
    let shown = if closed {
        &chain[..chain.len() - 1]
    } else {
        chain
    };
    let mut names = shown.iter();
    let Some(first) = names.next() else {
        return String::new();
    };
    names.fold(first.clone(), |head, next| {
        fl!("cause-core-chain-step", head = head, next = next.as_str())
    })
}

/// Why the catalog refused a request, as a sentence. The `detail` of a failure that came from
/// the file system or the parser is shown as its author wrote it.
///
/// The sentence always ends with a period, as [`engine_cause`] does.
#[must_use]
pub fn core_cause(cause: &CoreCause) -> String {
    sentence_end(&core_cause_text(cause))
}

fn core_cause_text(cause: &CoreCause) -> String {
    match cause {
        CoreCause::InvalidIdentifier {
            kind,
            value,
            reason,
        } => fl!(
            "cause-core-invalid-identifier",
            kind = identifier_kind_name(*kind),
            value = value.as_str(),
            reason = identifier_refusal_cause(*reason)
        ),
        CoreCause::PriorityOutOfRange { value } => {
            fl!("cause-core-priority-out-of-range", value = (*value))
        }
        CoreCause::Read { path, kind, detail } => file_failure(
            fl!("cause-io-read", path = path.display().to_string()),
            *kind,
            detail,
        ),
        CoreCause::Parse { path, detail } => fl!(
            "cause-core-parse",
            path = path.display().to_string(),
            detail = detail.as_str()
        ),
        CoreCause::NamedTwice { path, list, name } => named_twice_cause(path, *list, name),
        CoreCause::MinVersionNotSupported { path, app_id } => fl!(
            "cause-core-min-version",
            path = path.display().to_string(),
            app_id = app_id.to_string()
        ),
        CoreCause::Format {
            path,
            found,
            newest,
        } => file_format_cause(path, *found, *newest),
        CoreCause::DuplicateApplication { app_id } => {
            fl!(
                "cause-core-duplicate-application",
                app_id = app_id.to_string()
            )
        }
        CoreCause::UnknownApplication { app_id } => {
            fl!(
                "cause-core-unknown-application",
                app_id = app_id.to_string()
            )
        }
        CoreCause::UnknownProfile { name } => {
            fl!("cause-core-unknown-profile", name = name.as_str())
        }
        CoreCause::ProfileCycle { chain } => {
            fl!("cause-core-profile-cycle", chain = profile_chain(chain))
        }
        CoreCause::DependencyOrderImpossible { unorderable } => fl!(
            "cause-core-dependency-order-impossible",
            names = joined_with(unorderable, Conjunction::And)
        ),
        CoreCause::MissingEmbeddedFile { name } => {
            fl!("cause-core-missing-embedded-file", name = name.as_str())
        }
        CoreCause::EmbeddedCatalogEmpty { directory } => {
            fl!(
                "cause-core-embedded-catalog-empty",
                directory = directory.as_str()
            )
        }
    }
}

/// A name a profile holds twice in one of its lists, with what to do about it.
fn named_twice_cause(path: &Path, list: ProfileList, name: &str) -> String {
    let path = path.display().to_string();
    match list {
        ProfileList::Application => fl!(
            "cause-core-named-twice-application",
            path = path,
            name = name
        ),
        ProfileList::Setting => fl!("cause-core-named-twice-setting", path = path, name = name),
        ProfileList::Parent => fl!("cause-core-named-twice-parent", path = path, name = name),
    }
}

/// A catalog or profile file whose format number this build does not read. A kind of file that
/// has a single format is not told about a range.
fn file_format_cause(path: &Path, found: u32, newest: u32) -> String {
    let path = path.display().to_string();
    if newest == OLDEST_FILE_FORMAT {
        fl!(
            "cause-core-format-one",
            path = path,
            found = found,
            expected = newest
        )
    } else {
        fl!(
            "cause-core-format-range",
            path = path,
            found = found,
            min = (OLDEST_FILE_FORMAT),
            expected = newest
        )
    }
}

/// How a theme is called.
#[must_use]
pub fn theme_label(theme: WindowTheme) -> String {
    match theme {
        WindowTheme::Dracula => fl!("preferences-theme-dracula"),
        WindowTheme::Light => fl!("preferences-theme-light"),
    }
}

/// How a choice of language is called. `None` is the language of Windows.
#[must_use]
pub fn language_label(language: Option<WindowLanguage>) -> String {
    match language {
        None => fl!("preferences-language-windows"),
        Some(WindowLanguage::English) => fl!("preferences-language-english"),
        Some(WindowLanguage::French) => fl!("preferences-language-french"),
    }
}

/// Why the preferences file cannot be used, as the sentence the page shows.
#[must_use]
pub fn preferences_trouble(cause: &PreferencesCause) -> String {
    match cause {
        PreferencesCause::Unusable(cause) => {
            fl!("preferences-file-unreadable", detail = core_cause(cause))
        }
        PreferencesCause::LaterFormat {
            path,
            found,
            expected,
        } => fl!(
            "preferences-file-later",
            found = (*found),
            expected = (*expected),
            path = path.display().to_string()
        ),
        PreferencesCause::Serialize { detail } => preferences_not_written(detail),
    }
}

/// Why a choice was not saved, as a sentence.
#[must_use]
pub fn preference_not_saved(reason: &NotSaved) -> String {
    match reason {
        NotSaved::NoFolder => fl!("preferences-not-saved-no-folder"),
        NotSaved::Refused(SavePreferenceCause::Write(cause)) => engine_cause(cause),
        NotSaved::Refused(SavePreferenceCause::Preferences(cause)) => match cause {
            // What is wrong with the file is said above the choices.
            PreferencesCause::Unusable(_) | PreferencesCause::LaterFormat { .. } => {
                fl!("preferences-not-saved-file")
            }
            PreferencesCause::Serialize { detail } => preferences_not_written(detail),
        },
    }
}

fn preferences_not_written(detail: &str) -> String {
    sentence_end(&fl!("preferences-not-saved-form", detail = detail))
}

/// Why the shell could not do what was asked, as a clause that completes a sentence. The
/// system's own message is shown as it came.
#[must_use]
pub fn shell_failure(failure: &ShellFailure) -> String {
    match failure {
        ShellFailure::Refused { detail } => fl!("cause-shell-refused", detail = detail.as_str()),
        ShellFailure::ExecutableUnknown { detail } => {
            fl!("cause-shell-executable-unknown", detail = detail.as_str())
        }
        ShellFailure::NotWindows => fl!("cause-shell-not-windows"),
    }
}

/// Why the selection could not be written as a profile file, as a clause that completes a
/// sentence.
#[must_use]
pub fn save_failure(failure: &SaveFailure) -> String {
    match failure {
        SaveFailure::Cause(cause) => engine_cause(cause),
        SaveFailure::Serialize { detail } => {
            sentence_end(&fl!("cause-save-serialize", detail = detail.as_str()))
        }
    }
}

/// Why something done to a saved profile was refused or failed, as a sentence.
#[must_use]
pub fn store_failure(failure: &StoreFailure) -> String {
    match failure {
        StoreFailure::InvalidName(reason) => fl!(
            "store-invalid-name",
            reason = identifier_refusal_cause(*reason)
        ),
        StoreFailure::Reserved(name) => fl!("store-reserved", name = name.as_str()),
        StoreFailure::Taken { name, by } => match by {
            Taken::Shipped => fl!("store-taken-shipped", name = name.as_str()),
            Taken::Overlay => fl!("store-taken-overlay", name = name.as_str()),
            Taken::User(path) => fl!(
                "store-taken-user",
                name = name.as_str(),
                path = path.display().to_string()
            ),
        },
        StoreFailure::FolderExists(path) => {
            fl!("store-folder-exists", path = path.display().to_string())
        }
        StoreFailure::NotFound(name) => fl!("store-not-found", name = name.as_str()),
        StoreFailure::Ambiguous { name, count } => {
            fl!("store-ambiguous", name = name.as_str(), count = (*count))
        }
        StoreFailure::Changed(path) => fl!("store-changed", path = path.display().to_string()),
        StoreFailure::Empty => fl!("store-empty"),
        StoreFailure::Io(cause) => engine_cause(cause),
        StoreFailure::Serialize { detail } => fl!("store-serialize", detail = detail.as_str()),
    }
}

/// Why a saved profile that cannot be used is not on offer, as a sentence that names its file.
#[must_use]
pub fn profile_problem(problem: &ProfileProblem, file: &Path) -> String {
    let path = file.display().to_string();
    match problem {
        ProfileProblem::Unreadable(cause) | ProfileProblem::Unresolvable(cause) => fl!(
            "apps-profile-problem",
            path = path,
            detail = core_cause(cause)
        ),
        ProfileProblem::Empty => fl!("apps-profile-problem-empty", path = path),
    }
}

/// Why this program could not start itself again with administrator permission, as a sentence
/// that ends with a period so that the banner can go on with a sentence of its own.
#[must_use]
pub fn elevation_failure(failure: &ElevationFailure) -> String {
    let clause = match failure {
        ElevationFailure::NotWritten(cause) => {
            fl!("cause-elevation-not-written", cause = save_failure(cause))
        }
        ElevationFailure::Shell(cause) => shell_failure(cause),
    };
    sentence_end(&clause)
}

/// Why the check for updates could not be made, as a sentence.
///
/// The engine's own `detail` of a call that gave no answer is its English for the logs and is
/// not shown: the sentence says only that no answer could be read, true of every origin.
#[must_use]
pub fn update_check_failure(error: &UpdateCheckError) -> String {
    match error {
        UpdateCheckError::WingetMissing => fl!("update-check-failed-winget-missing"),
        UpdateCheckError::SourceFailed { exit_code } => {
            fl!("update-check-failed-exit", code = (*exit_code))
        }
        UpdateCheckError::Run { .. } => fl!("update-check-failed-run"),
    }
}
