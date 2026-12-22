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

//! What is about to happen, shown before anything happens.
//!
//! A plan is built, shown and only then carried out. Everything the plan will not do is
//! in it too, with the reason: an application already present, one with no source anybody
//! can follow, one whose installer cannot be run without a window. A plan that silently
//! drops what it cannot do teaches the user to distrust it.
//!
//! Downloads run concurrently and installations run one at a time. That is not a tuning
//! choice: a second Windows Installer transaction fails with 1618 while the first holds
//! the `_MSIExecute` mutex, so the concurrency setting applies to the download stage only.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::app::Environment;
use crate::detection::DetectionBlocker;
use crate::ids::{AppId, Priority};
use crate::install::{ExitClass, UnattendedObstacle};
use crate::source::SourceKind;
use crate::version::Version;

/// The identifier a plan and its receipt share.
///
/// Reading one back from a file refuses anything that is not one plain file name, because the
/// identifier names files inside the receipts folder and anybody can edit what it is read from.
/// A later build that widens this rule must raise the receipt and resume formats, so that this
/// build refuses its files by number rather than as damaged.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct PlanId(String);

/// A plan identifier read from a file that is not one plain file name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the plan identifier is not a single file name")]
pub struct PlanIdError;

impl PlanId {
    /// Builds the identifier of a plan created at `moment`: the date and time to the
    /// millisecond, as `YYYYMMDDTHHMMSSmmmZ`. Two plans built within the same second get
    /// different identifiers, and identifiers still sort in creation order.
    #[must_use]
    pub fn from_time(moment: Timestamp) -> Self {
        Self(format!(
            "{}{:03}Z",
            moment.strftime("%Y%m%dT%H%M%S"),
            moment.subsec_millisecond()
        ))
    }

    /// Keeps an identifier read back from a file.
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Whether `text` is one plain file name: not empty, and only ASCII letters, digits, `-`
    /// and `_`. Anything else could name a file outside the receipts folder.
    #[must_use]
    pub fn is_plain(text: &str) -> bool {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PlanId {
    type Error = PlanIdError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if Self::is_plain(&text) {
            Ok(Self(text))
        } else {
            Err(PlanIdError)
        }
    }
}

impl std::fmt::Display for PlanId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Everything a run will do, and everything it will not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The identifier this plan and its receipt share.
    pub id: PlanId,
    /// When it was built.
    pub created_at: Timestamp,
    /// The computer it was built for.
    pub environment: Environment,
    /// What will be carried out, in order: installations for an install plan, updates for an
    /// update plan.
    pub operations: Vec<Operation>,
    /// What will not be, with the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedOperation>,
}

impl Plan {
    /// Whether anything at all will be done.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Whether any operation needs elevation, and so whether the run needs it once.
    #[must_use]
    pub fn needs_elevation(&self) -> bool {
        self.operations
            .iter()
            .any(|operation| operation.requires_elevation)
    }

    /// The operations that must run in the user session rather than elevated.
    pub fn per_user_operations(&self) -> impl Iterator<Item = &Operation> {
        self.operations
            .iter()
            .filter(|operation| operation.per_user)
    }
}

/// Which verb an operation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    /// Put the application on this computer.
    #[default]
    Install,
    /// Bring an application that is already here to a newer version.
    Update,
}

impl OperationKind {
    /// Every variant, for code that needs to walk them all, such as a test that must cover
    /// each one. It guards nothing by itself: no code maps the kinds exhaustively, and the
    /// exhaustive match in its test forces only its own arm, never an entry here.
    pub const ALL: [Self; 2] = [Self::Install, Self::Update];
}

/// The two versions winget reported for an update.
///
/// Both numbers are winget's own, read from winget's own two columns. They are never to be
/// compared against a version this program read itself: the two sources do not share a
/// versioning scheme, and a comparison across them would be a guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferedUpdate {
    /// The version winget sees installed.
    pub installed: Version,
    /// The version winget offers.
    pub available: Version,
}

/// One application to install or update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    /// The application.
    pub app_id: AppId,
    /// Its name, so a receipt reads without the catalog.
    pub app_name: String,
    /// Which verb this operation is.
    ///
    /// Defaults to an install when absent, so a plan written by an older build still reads.
    #[serde(default)]
    pub kind: OperationKind,
    /// The two versions winget reported. Present exactly when `kind` is
    /// [`OperationKind::Update`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offered: Option<OfferedUpdate>,
    /// The source chosen for it.
    pub source: SourceKind,
    /// What that source knows it by.
    pub source_identifier: String,
    /// Where it comes in the order.
    pub priority: Priority,
    /// Whether it writes outside the user profile.
    pub requires_elevation: bool,
    /// Whether it writes into the profile of whoever runs it, and so must not be
    /// elevated to another account.
    pub per_user: bool,
    /// Why it is in the plan.
    pub reason: OperationReason,
}

/// Why an operation is in a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OperationReason {
    /// The user asked for it.
    Requested,
    /// Another application in the plan needs it.
    RequiredBy {
        /// The application that needs it.
        app_id: AppId,
        /// Why it needs it, from the catalog.
        reason: String,
    },
}

/// One application the plan will not act on (install or update), and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedOperation {
    /// The application.
    pub app_id: AppId,
    /// Why it was left out.
    pub reason: SkipReason,
}

/// Why an application was left out of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkipReason {
    /// It is already on this computer.
    AlreadyPresent {
        /// The version found, when detection could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// No source for it can be carried out today.
    NoSupportedSource,
    /// Its installer cannot be run without a window.
    CannotRunUnattended {
        /// What is in the way.
        obstacle: UnattendedObstacle,
    },
    /// Whether it is present cannot be decided, so installing might duplicate it.
    DetectionUnsupported {
        /// Why detection could not decide.
        reason: DetectionBlocker,
    },
    /// It must not be installed on this kind of computer.
    ExcludedInEnvironment {
        /// The environment that excludes it.
        environment: Environment,
    },
    /// The catalog does not have it.
    NotInCatalog,
    /// It is not on this computer, so there is nothing to update. An update must never
    /// become an install.
    NotInstalled,
    /// winget offers nothing newer, or could not say.
    NoUpdateOffered {
        /// Why nothing is offered.
        reason: UpdateGap,
    },
    /// Detection does not find it while winget reports it installed and offers a newer
    /// version. Nothing is planned, and the disagreement is reported rather than settled.
    ///
    /// Deliberately narrow: only a winget row that offers a newer version, with both of its
    /// versions, produces this. A row whose installed version is unreadable, for an
    /// application detection does not find, stays [`SkipReason::NotInstalled`]: without a
    /// pair of versions there would be nothing to report but the dispute itself.
    PresenceDisputed {
        /// The two versions winget reported.
        offered: OfferedUpdate,
    },
    /// A reason this version of the program does not know. It only occurs when reading
    /// something written by a newer version, and it says nothing about why the application
    /// was left out.
    #[serde(other)]
    Unknown,
}

impl SkipReason {
    /// One reason per distinct sentence a skip can be rendered as, so that a language check
    /// can walk every one of them.
    ///
    /// It holds 11 reasons, and not one per variant (there are 10): the two forms of
    /// [`Self::AlreadyPresent`], with and without a version, are listed separately, because
    /// each is its own sentence in both interfaces. A `match` can be
    /// exhaustive over the variants while the rendered text is not, and this list exists for
    /// the text.
    ///
    /// It is a function and not a constant like `UnattendedObstacle::ALL`, because several
    /// variants carry a payload that a constant array cannot build. The payloads here are
    /// samples (built with the infallible [`Version::parse`]): what matters is which sentence
    /// each reason reaches. It exists for exhaustiveness and language checks and is not used
    /// in production.
    #[must_use]
    pub fn all() -> Vec<Self> {
        vec![
            Self::AlreadyPresent {
                version: Some(Version::parse("1.2.3")),
            },
            Self::AlreadyPresent { version: None },
            Self::NoSupportedSource,
            Self::CannotRunUnattended {
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            Self::DetectionUnsupported {
                reason: DetectionBlocker::Unknown,
            },
            Self::ExcludedInEnvironment {
                environment: Environment::HyperV,
            },
            Self::NotInCatalog,
            Self::NotInstalled,
            Self::NoUpdateOffered {
                reason: UpdateGap::WingetDidNotList,
            },
            Self::PresenceDisputed {
                offered: OfferedUpdate {
                    installed: Version::parse("1.0.0"),
                    available: Version::parse("2.0.0"),
                },
            },
            Self::Unknown,
        ]
    }
}

/// Why an application the user asked to update has no operation.
///
/// It mirrors `UpdateOutcome` (in the engine) minus its one success variant, plus
/// [`UpdateGap::CheckFailed`] for a check with no answer. It duplicates that type rather
/// than reusing it because a [`SkipReason`] able to carry "there IS an update" would be a
/// worse type: every reader of a skip would have to consider a case that cannot occur. The
/// conversion is one exhaustive match, so a new `UpdateOutcome` variant forces a decision
/// there.
///
/// It is adjacently tagged like `UpdateOutcome`: an internal tag cannot carry the
/// [`UpdateGap::PrefersAnotherSource`] newtype, whose payload is a bare string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum UpdateGap {
    /// The update check itself gave no answer, so nothing is known.
    CheckFailed,
    /// winget did not list it. That is NOT proof it is current.
    WingetDidNotList,
    /// winget listed it but could not read the installed version.
    InstalledVersionUnreadable {
        /// The version winget offers.
        available: Version,
    },
    /// Two rows carry this identifier: two installs, not one.
    SeveralInstalls,
    /// The row could not be trusted: truncated, or its own two versions do not compare.
    RowUnreadable,
    /// The row came from the Store source, a third versioning scheme.
    StoreSource,
    /// The entry declares no winget source.
    NoWingetSource,
    /// The entry asks for another source.
    PrefersAnotherSource(SourceKind),
}

/// Which program a driver ran.
///
/// It is written into a receipt (inside [`FailureCause::ProgramFailed`]) by its name, so a
/// version that learns a fifth program writes a string an older reader has never seen. A later
/// build writes a higher format number only in a file that holds a value the older number does
/// not define, and a rewrite never lowers the number. A list that drives an action pays that
/// number. This one only informs, so it has a fallback variant instead, which costs the reader
/// nothing but the word: without it the older reader would have to refuse the whole receipt.
/// The price is that no variant of this type can ever carry a payload, and that the string
/// `"unknown"` is reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhatRan {
    /// The Windows package manager.
    Winget,
    /// The Chocolatey package manager.
    Chocolatey,
    /// `msiexec.exe`, the Windows Installer command-line client, run on a downloaded file
    /// that is a Windows Installer package by its extension or by its file signature.
    Msiexec,
    /// A downloaded installer that `WinForge` ran directly. What is run is the full path of the
    /// file under a temporary folder, which is not a name a reader would recognise. The
    /// folder comes from `std::env::temp_dir`, so a sentence says "the installer" instead.
    DownloadedInstaller,
    /// A program this version does not know. It only occurs when reading something written
    /// by a newer version.
    #[serde(other)]
    Unknown,
}

impl WhatRan {
    /// The words an English sentence uses for the program that ran. For
    /// [`Self::DownloadedInstaller`] these are a noun phrase, not a program name, and for
    /// [`Self::Unknown`] they say that the program is not known rather than invent a name.
    #[must_use]
    pub fn program_name(self) -> &'static str {
        match self {
            Self::Winget => "winget",
            Self::Chocolatey => "choco",
            Self::Msiexec => "msiexec",
            Self::DownloadedInstaller => "the installer",
            Self::Unknown => "a program this version does not know",
        }
    }
}

/// What the operating system said when it refused a file or a program, projected onto the
/// two answers a person can act on.
///
/// `std::io::ErrorKind` is not serialisable and has dozens of members, so a receipt cannot
/// hold it. Both interfaces only ever branch on "not found" and "permission denied" and
/// print the system's own words for everything else, and this type keeps exactly that.
///
/// Internally tagged with a fallback variant, like the other causes a receipt holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IoFailureKind {
    /// The file, the folder or the program is not there.
    NotFound,
    /// The system refused access.
    PermissionDenied,
    /// Any other failure.
    Other {
        /// The operating system's own message, as it wrote it. These are the words of the
        /// system and not of this program: nothing here is translated, and a reader must
        /// not take them for a sentence this program chose. They stay in the receipt for
        /// good.
        detail: String,
    },
    /// A failure this version does not know. It only occurs when reading something written
    /// by a newer version.
    #[serde(other)]
    Unknown,
}

impl From<&std::io::Error> for IoFailureKind {
    fn from(error: &std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            std::io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Other {
                detail: error.to_string(),
            },
        }
    }
}

/// Why an installer could not be obtained, in the vocabulary of the core.
///
/// It says what the verdict was and nothing about the machinery: the HTTP status, the number
/// of redirects allowed, the kind of content found and the partial files stay in the live
/// event, the log and the English `Display` of the engine's error. The engine projects its
/// error onto this type with an exhaustive match, so a new engine error has to be placed.
///
/// Internally tagged with a fallback variant, like the other causes a receipt holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AcquisitionRefusal {
    /// The address was refused before or during the request: it cannot be understood, its
    /// host is not allowed, it is not HTTPS, or it redirects too often.
    AddressRefused,
    /// The machine could not be reached or the transfer broke: name resolution, connection,
    /// TLS, a truncated body.
    Unreachable,
    /// The server answered, with a status that is not a success.
    ServerRefused,
    /// What arrived is not an installer that can be run: a web page, text, an archive.
    NotAnInstaller,
    /// What the address serves is larger than the limit.
    TooLarge,
    /// The bytes do not have the digest the catalog pins.
    DigestMismatch,
    /// The file could not be written or put in place.
    NotSaved {
        /// What the system said.
        failure: IoFailureKind,
    },
    /// No download was made for this operation, so there is nothing to install.
    NotDownloaded,
    /// A refusal this version does not know. It only occurs when reading something written
    /// by a newer version.
    #[serde(other)]
    Unknown,
}

/// Why a program could not be started or finished, in the vocabulary of the core.
///
/// A program that ran and failed is not here: that is [`FailureCause::ProgramFailed`]. The
/// engine projects its error onto this type with an exhaustive match.
///
/// Internally tagged with a fallback variant, like the other causes a receipt holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartRefusal {
    /// The system could not start the program: it is missing, or access was refused. Also
    /// when its installer could not be read just before.
    CouldNotStart {
        /// What the system said.
        failure: IoFailureKind,
    },
    /// The program ran for longer than allowed and was stopped.
    TimedOut {
        /// The limit, in seconds.
        seconds: u64,
    },
    /// The installer cannot be run without a window.
    NeedsWindow {
        /// What is in the way.
        obstacle: UnattendedObstacle,
    },
    /// The log the program writes to could not be prepared.
    LogUnavailable {
        /// What the system said.
        failure: IoFailureKind,
    },
    /// The driver was given no installer file to run.
    NoInstallerFile,
    /// The driver for this source cannot carry out an update.
    UpdateNotSupported,
    /// A refusal this version does not know, or an engine error that no driver can
    /// produce. It says nothing about why the program did not start.
    #[serde(other)]
    Unknown,
}

/// What detection said after a program ran and failed.
///
/// Both readings of a version are kept when there are two, for the reason given on
/// [`OperationOutcome::UpdateDidNotMove`]: naming one of them would put in the program's
/// mouth an interpretation it did not make.
///
/// Internally tagged with a fallback variant, like the other causes a receipt holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PostRunDetection {
    /// Detection could not look afterwards.
    Inconclusive {
        /// Why.
        blocker: DetectionBlocker,
    },
    /// Detection looked after an install and the application was not there.
    NotFoundAfterwards,
    /// Detection answered after an update: what it read before and afterwards, either of
    /// which may be missing.
    VersionsRead {
        /// What detection read before, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Version>,
        /// What detection read afterwards, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Version>,
    },
    /// An answer this version does not know. It only occurs when reading something written
    /// by a newer version.
    #[serde(other)]
    Unknown,
}

/// Why an operation failed, as data and without a sentence.
///
/// It sits beside the free-text `detail` of [`OperationOutcome::Failed`], which is still
/// written, so that a presentation layer can word the failure in its own language.
///
/// Internally tagged with a fallback variant: a cause written by a newer version reads as
/// [`Self::Unknown`] instead of making the whole receipt unreadable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FailureCause {
    /// The catalog does not have the application.
    NotInCatalog,
    /// An update was asked for an application detection does not find.
    NotInstalled,
    /// Detection could not decide whether the application is installed, so an update was
    /// not attempted.
    DetectionInconclusive {
        /// Why detection could not decide.
        blocker: DetectionBlocker,
    },
    /// The operation needs an elevated process and this one is not.
    ElevationRequired,
    /// No driver handles the source the plan chose.
    SourceNotSupported {
        /// The source.
        source: SourceKind,
    },
    /// The installer could not be obtained.
    InstallerNotObtained {
        /// Why.
        refusal: AcquisitionRefusal,
    },
    /// The program could not be started or finished.
    DriverCouldNotStart {
        /// Why.
        refusal: StartRefusal,
    },
    /// The program ran and failed. Its exit code and class are on the outcome.
    ProgramFailed {
        /// Which program.
        what_ran: WhatRan,
        /// What detection said afterwards.
        after: PostRunDetection,
    },
    /// A cause this version does not know. It only occurs when reading something written
    /// by a newer version.
    #[serde(other)]
    Unknown,
}

/// What became of one operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OperationOutcome {
    /// Detection found it afterwards, so it is installed.
    Installed {
        /// The version detection read afterwards, when it could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// Detection found it before anything was run.
    AlreadyPresent {
        /// The version detection read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// Installed, and the computer has to restart for it to finish.
    InstalledPendingRestart {
        /// The version detection read afterwards, when it could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// The installer reported success and detection still does not find it. Reported as
    /// a failure, because the user asked for an application and has not got one.
    ReportedButNotDetected {
        /// What the installer returned.
        exit_code: i32,
    },
    /// The installer failed.
    Failed {
        /// What its exit code says.
        class: ExitClass,
        /// What it returned, when it ran at all.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        /// What went wrong, in English.
        ///
        /// Kept for logs; the typed reason is
        /// `cause`, and that is what a presentation layer words. It holds winforge's own
        /// English: the engine builds it from the driver's report (which program exited with
        /// which code) and the typed blocker that detection returned, or from its own
        /// sentences (not in the catalog, needs elevation). What an installer or a package
        /// manager printed never reaches it, because the engine does not read a child
        /// process's output. The one exception is when the download or the driver could not
        /// run at all: the engine error's display is then used, and it can embed an
        /// operating-system or serde error message. It is the one place where English can
        /// still reach a translated report.
        detail: String,
        /// Why, as data. Always present: a failure the engine cannot place any better is
        /// still written as a cause that says so (for example
        /// `DriverCouldNotStart` with `StartRefusal::Unknown`). `detail` is written beside it.
        cause: FailureCause,
    },
    /// It was not attempted.
    Skipped {
        /// Why.
        reason: SkipReason,
    },
    /// An update ran, and detection read a newer version afterwards than before.
    Updated {
        /// The version detection read before the update ran.
        from: Version,
        /// The version detection read afterwards.
        to: Version,
    },
    /// An update ran, and the computer has to restart for it to finish.
    ///
    /// A reboot pending is winget's own statement that it did something, and the new version
    /// cannot be read until the restart. That is why this carries two readings rather than a
    /// move: they may be equal, unreadable or not comparable, and none of that changes what
    /// winget said. Without its own outcome a fully successful upgrade would read as
    /// [`OperationOutcome::UpdateDidNotMove`] or [`OperationOutcome::UpdateUnverified`].
    UpdatedPendingRestart {
        /// What detection read before, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Version>,
        /// What detection read afterwards, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Version>,
    },
    /// An update ran, and detection reads the same version before and after. Reported as a
    /// failure, because the user asked for a newer version and has not got one.
    ///
    /// Both readings are kept because "the same" means numerically equal: `3.0.20` before and
    /// `3.0.20.0` afterwards is a did-not-move, and a sentence that names only one of them
    /// would put in the program's mouth a reading it did not make.
    UpdateDidNotMove {
        /// The version detection read before the update ran.
        before: Version,
        /// The version detection read afterwards, numerically equal to `before` and sometimes
        /// written differently.
        after: Version,
    },
    /// An update ran, and detection reads an older version afterwards than before. Reported
    /// as a failure, because the user asked for a newer version and got an older one.
    UpdateMovedBackwards {
        /// The version detection read before the update ran.
        from: Version,
        /// The older version detection read afterwards.
        to: Version,
    },
    /// An update ran, and detection no longer sees the application at all. Reported as a
    /// failure, because the user asked for a newer version and has nothing.
    ///
    /// It is the mirror of [`OperationOutcome::ReportedButNotDetected`] on the update path, and
    /// the reasoning of that outcome applies word for word: the tool said it worked, the
    /// afterwards detection answered "absent", and a person who asked for a newer version of
    /// an application and now has none has had the worst result a run can produce.
    ///
    /// It is not folded into [`OperationOutcome::UpdateUnverified`] because an absence is a
    /// measurement and not a hole: detection looked and the application was not there.
    /// Merging the two would report the worst result a run can have as an absence of
    /// knowledge, with a quieter exit code and a place in the "not verified" count.
    UpdatedButNotDetected {
        /// What detection read before, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Version>,
    },
    /// An update ran, and the two readings cannot be compared, so there is no verdict.
    ///
    /// This merges the states that would otherwise be holes: no version readable on either
    /// side, readable before but not after, readable after but not before, readable on
    /// both sides but with neither comparable, and detection unable to look afterwards (see
    /// `blocker`). An application that detection looked for and did not find is not one of
    /// them: that is [`OperationOutcome::UpdatedButNotDetected`], a failure. It is decided by
    /// [`Version::is_comparable`] on both sides and not by `Option`: keying on `Option` would
    /// report a refusal to rank as an absence of change, which is exactly the confusion
    /// [`Version::is_newer_than`] warns about when it says to ask `is_comparable` first.
    ///
    /// Measured, so it is not hypothetical: `epic-games-launcher` and `ultimaker-cura` are
    /// detected present with no version at all despite `read_version = true`, so a perfectly
    /// successful update of either can only ever produce this outcome.
    ///
    /// It is deliberately neither a success nor a failure, and the command line accounts for
    /// that: a run's exit code is `ManualStep` when any outcome is neither a success nor a
    /// failure (and `Failure` when there is a failure), the `--quiet` run still prints such
    /// an outcome, and the update summary counts them as "not verified". Neither the exit
    /// code nor a quiet run hides one.
    UpdateUnverified {
        /// What detection read before, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<Version>,
        /// What detection read afterwards, when it read anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<Version>,
        /// The typed cause that stopped detection from looking afterwards. Present only when
        /// detection was not conclusive; it comes from `DetectionOutcome::blocker`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blocker: Option<DetectionBlocker>,
    },
}

impl OperationOutcome {
    /// Whether the user ended up with the application.
    ///
    /// Exhaustive on purpose, with no catch-all: a new outcome has to be classified here.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        match self {
            Self::Installed { .. }
            | Self::AlreadyPresent { .. }
            | Self::InstalledPendingRestart { .. }
            // The user has the newer version they asked for.
            | Self::Updated { .. }
            // Must count: the executor re-queues anything not a success after a restart,
            // so a miss here would re-run an upgrade that already worked.
            | Self::UpdatedPendingRestart { .. } => true,
            Self::ReportedButNotDetected { .. }
            | Self::Failed { .. }
            | Self::Skipped { .. }
            | Self::UpdateDidNotMove { .. }
            | Self::UpdateMovedBackwards { .. }
            | Self::UpdatedButNotDetected { .. }
            | Self::UpdateUnverified { .. } => false,
        }
    }

    /// Whether this outcome is worth showing as a problem.
    ///
    /// Exhaustive on purpose, with no catch-all: a new outcome has to be classified here.
    #[must_use]
    pub const fn is_failure(&self) -> bool {
        match self {
            Self::Failed { .. }
            | Self::ReportedButNotDetected { .. }
            // The user asked for a newer version and nothing changed.
            | Self::UpdateDidNotMove { .. }
            // The user asked for a newer version and got an older one.
            | Self::UpdateMovedBackwards { .. }
            // The user asked for a newer version and the application is gone.
            | Self::UpdatedButNotDetected { .. } => true,
            Self::Installed { .. }
            | Self::AlreadyPresent { .. }
            | Self::InstalledPendingRestart { .. }
            | Self::Skipped { .. }
            | Self::Updated { .. }
            | Self::UpdatedPendingRestart { .. }
            | Self::UpdateUnverified { .. } => false,
        }
    }
}

/// The format version written into every resume state, so a later reader knows what it has.
pub const RESUME_FORMAT: u32 = 1;

/// The oldest resume state format this build still reads.
///
/// It is 1, the same as [`RESUME_FORMAT`], because the resume state has no history: its number
/// has never been raised, so the current number is also the first one. Nothing older exists to
/// be kept readable. A format number lower than this, or higher than [`RESUME_FORMAT`], is
/// refused, and so is a state that carries no number at all.
pub const MIN_RESUME_FORMAT: u32 = 1;

/// What a run saved so that it can be picked up after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeState {
    /// The format of this file. A file without it is refused at read time.
    pub format: u32,
    /// The plan being carried out.
    pub plan_id: PlanId,
    /// When it stopped.
    pub stopped_at: Timestamp,
    /// Why it stopped.
    pub reason: ResumeReason,
    /// What had already been done, so it is not done twice.
    pub completed: Vec<AppId>,
    /// What is left, in order.
    pub remaining: Vec<AppId>,
    /// Which verb the plan was made of, so the plan is rebuilt with the right planner.
    /// A state without it is refused at read time, naming the field: guessing a verb would
    /// rebuild the plan with the wrong planner and run a different operation than the one
    /// that was stopped.
    pub kind: OperationKind,
}

impl ResumeState {
    /// Whether there is anything to pick up.
    #[must_use]
    pub fn has_work(&self) -> bool {
        !self.remaining.is_empty()
    }
}

/// Why a run stopped before finishing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResumeReason {
    /// An installer started a restart, which takes the session with it.
    RestartStarted {
        /// The application whose installer did it.
        app_id: AppId,
    },
    /// Something stopped the run.
    Interrupted,
    /// A reason written by a newer build that this build does not know.
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::{
        AcquisitionRefusal, FailureCause, IoFailureKind, OfferedUpdate, Operation, OperationKind,
        OperationOutcome, OperationReason, Plan, PlanId, PostRunDetection, RESUME_FORMAT,
        ResumeReason, ResumeState, SkipReason, SkippedOperation, StartRefusal, UpdateGap, WhatRan,
    };
    use crate::app::Environment;
    use crate::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
    use crate::ids::AppId;
    use crate::ids::Priority;
    use crate::install::{ExitClass, UnattendedObstacle};
    use crate::source::SourceKind;
    use crate::version::Version;
    use jiff::Timestamp;

    #[test]
    fn a_plan_id_carries_the_milliseconds() {
        let id = PlanId::from_time("2026-12-09T10:10:10.123456Z".parse().unwrap());
        assert_eq!(id.as_str(), "20261209T101010123Z");
    }

    #[test]
    fn a_whole_second_ends_in_three_zeros() {
        let id = PlanId::from_time("2026-12-09T10:10:10Z".parse().unwrap());
        assert_eq!(id.as_str(), "20261209T101010000Z");
    }

    #[test]
    fn plans_one_millisecond_apart_get_different_ids() {
        let first = PlanId::from_time("2026-12-09T10:10:10.123Z".parse().unwrap());
        let second = PlanId::from_time("2026-12-09T10:10:10.124Z".parse().unwrap());
        assert_ne!(first, second);
    }

    #[test]
    fn plan_ids_sort_in_creation_order_across_a_second_boundary() {
        let late = PlanId::from_time("2026-12-09T10:10:10.999Z".parse().unwrap());
        let next = PlanId::from_time("2026-12-09T10:10:11.000Z".parse().unwrap());
        assert!(late < next);
    }

    #[test]
    fn every_generated_plan_id_is_a_plain_file_name() {
        for text in [
            "2026-12-09T10:10:10Z",
            "2026-12-09T10:10:10.001Z",
            "2026-12-09T23:59:59.999999999Z",
        ] {
            let id = PlanId::from_time(text.parse().unwrap());
            assert!(PlanId::is_plain(id.as_str()), "{id}");
            assert_eq!(id.as_str().len(), 19);
        }
    }

    #[test]
    fn an_unknown_skip_reason_reads_as_the_fallback_variant() {
        let future = r#"{"kind":"a_future_reason","detail":"x","extra":{"nested":[1,2]}}"#;
        assert_eq!(
            serde_json::from_str::<SkipReason>(future).unwrap(),
            SkipReason::Unknown
        );
    }

    #[test]
    fn a_known_skip_reason_still_round_trips_next_to_the_fallback() {
        for reason in [
            SkipReason::NotInstalled,
            SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Unsupported {
                    obstacle: DetectionObstacle::Command,
                },
            },
        ] {
            let json = serde_json::to_string(&reason).unwrap();
            assert_eq!(serde_json::from_str::<SkipReason>(&json).unwrap(), reason);
        }
    }

    #[test]
    fn an_unknown_resume_reason_reads_as_the_fallback_variant() {
        let future = r#"{"kind":"a_future_reason","detail":"x","extra":{"nested":[1,2]}}"#;
        assert_eq!(
            serde_json::from_str::<ResumeReason>(future).unwrap(),
            ResumeReason::Unknown
        );
    }

    #[test]
    fn a_known_resume_reason_still_round_trips_next_to_the_fallback() {
        for reason in [
            ResumeReason::RestartStarted {
                app_id: AppId::new("vlc").unwrap(),
            },
            ResumeReason::Interrupted,
        ] {
            let json = serde_json::to_string(&reason).unwrap();
            assert_eq!(serde_json::from_str::<ResumeReason>(&json).unwrap(), reason);
        }
    }

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn empty_plan() -> Plan {
        Plan {
            id: PlanId::from_time(ts("2026-12-02T21:00:00Z")),
            created_at: ts("2026-12-02T21:00:00Z"),
            environment: Environment::PhysicalMachine,
            operations: Vec::new(),
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_plan_identifier_is_the_moment_it_was_built() {
        let plan = empty_plan();
        assert_eq!(plan.id.as_str(), "20261202T210000000Z");
        assert!(plan.is_empty());
        assert!(!plan.needs_elevation());
    }

    #[test]
    fn success_reported_without_detection_is_a_failure() {
        let outcome = OperationOutcome::ReportedButNotDetected { exit_code: 0 };
        assert!(!outcome.is_success());
        assert!(outcome.is_failure());
    }

    #[test]
    fn a_pending_restart_still_counts_as_installed() {
        let outcome = OperationOutcome::InstalledPendingRestart {
            version: Some(Version::parse("1.2.3")),
        };
        assert!(outcome.is_success());
        assert!(!outcome.is_failure());
    }

    fn v(text: &str) -> Version {
        Version::parse(text)
    }

    fn update_outcomes() -> Vec<OperationOutcome> {
        vec![
            OperationOutcome::Updated {
                from: v("1.0"),
                to: v("2.0"),
            },
            OperationOutcome::UpdatedPendingRestart {
                before: Some(v("1.0")),
                after: Some(v("1.0")),
            },
            OperationOutcome::UpdatedPendingRestart {
                before: None,
                after: None,
            },
            OperationOutcome::UpdateDidNotMove {
                before: v("3.0.20"),
                after: v("3.0.20.0"),
            },
            OperationOutcome::UpdateMovedBackwards {
                from: v("2.0"),
                to: v("1.0"),
            },
            OperationOutcome::UpdatedButNotDetected {
                before: Some(v("1.0")),
            },
            OperationOutcome::UpdatedButNotDetected { before: None },
            OperationOutcome::UpdateUnverified {
                before: None,
                after: None,
                blocker: None,
            },
            OperationOutcome::UpdateUnverified {
                before: Some(v("1.0")),
                after: None,
                blocker: None,
            },
            OperationOutcome::UpdateUnverified {
                before: None,
                after: Some(v("beta")),
                blocker: None,
            },
            OperationOutcome::UpdateUnverified {
                before: Some(v("alpha")),
                after: Some(v("beta")),
                blocker: None,
            },
            OperationOutcome::UpdateUnverified {
                before: Some(v("1.0")),
                after: None,
                blocker: Some(DetectionBlocker::Failed {
                    failure: DetectionFailure::Other {
                        detail: "the registry could not be read".to_owned(),
                    },
                }),
            },
        ]
    }

    #[test]
    fn every_update_outcome_round_trips_through_json() {
        for outcome in update_outcomes() {
            let text = serde_json::to_string(&outcome).unwrap();
            assert_eq!(
                serde_json::from_str::<OperationOutcome>(&text).unwrap(),
                outcome
            );
        }
    }

    #[test]
    fn an_unverified_update_with_nothing_read_writes_no_versions() {
        let value = serde_json::to_value(OperationOutcome::UpdateUnverified {
            before: None,
            after: None,
            blocker: None,
        })
        .unwrap();
        assert_eq!(value["kind"], "update_unverified");
        assert!(value.get("before").is_none());
        assert!(value.get("after").is_none());
        assert!(value.get("blocker").is_none());
    }

    #[test]
    fn an_unverified_update_written_before_the_blocker_existed_still_reads() {
        let read: OperationOutcome =
            serde_json::from_str(r#"{"kind":"update_unverified","before":"1.0"}"#).unwrap();
        assert_eq!(
            read,
            OperationOutcome::UpdateUnverified {
                before: Some(v("1.0")),
                after: None,
                blocker: None,
            }
        );
    }

    #[test]
    fn the_two_successful_updates_are_successes() {
        for outcome in [
            OperationOutcome::Updated {
                from: v("1.0"),
                to: v("2.0"),
            },
            OperationOutcome::UpdatedPendingRestart {
                before: Some(v("1.0")),
                after: None,
            },
        ] {
            assert!(outcome.is_success());
            assert!(!outcome.is_failure());
        }
    }

    #[test]
    fn an_update_that_did_nothing_or_went_backwards_is_a_failure() {
        for outcome in [
            OperationOutcome::UpdateDidNotMove {
                before: v("1.0"),
                after: v("1.0"),
            },
            OperationOutcome::UpdateMovedBackwards {
                from: v("2.0"),
                to: v("1.0"),
            },
            OperationOutcome::UpdatedButNotDetected {
                before: Some(v("1.0")),
            },
        ] {
            assert!(outcome.is_failure());
            assert!(!outcome.is_success());
        }
    }

    #[test]
    fn an_unverified_update_is_neither_a_success_nor_a_failure() {
        let outcome = OperationOutcome::UpdateUnverified {
            before: None,
            after: None,
            blocker: Some(DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::Command,
            }),
        };
        assert!(!outcome.is_success());
        assert!(!outcome.is_failure());
    }

    #[test]
    fn a_resume_state_written_without_a_kind_is_refused_naming_the_field() {
        let state = ResumeState {
            format: RESUME_FORMAT,
            plan_id: PlanId::from_text("20261202T210000Z"),
            stopped_at: ts("2026-12-02T21:05:00Z"),
            reason: ResumeReason::Interrupted,
            completed: Vec::new(),
            remaining: vec![AppId::new("vlc").unwrap()],
            kind: OperationKind::Update,
        };
        let mut value = serde_json::to_value(&state).unwrap();
        assert_eq!(value["kind"], "update");
        value.as_object_mut().unwrap().remove("kind");
        let error = serde_json::from_value::<ResumeState>(value)
            .expect_err("a state with no kind must be refused, not read as an install");
        assert!(
            error.to_string().contains("kind"),
            "the refusal must name the missing field: {error}"
        );
    }

    #[test]
    fn every_skip_reason_is_listed_once_per_rendered_sentence() {
        let reasons = SkipReason::all();
        for reason in &reasons {
            // A variant added to the enum fails this match to compile until it has an arm. That is
            // all the compiler forces: it does not force an entry in all(), and a variant with an
            // arm but no entry is silently never exercised. The count asserted below is a hand-
            // written literal, so keeping all() whole takes a second step the compiler does not
            // hold.
            match reason {
                SkipReason::AlreadyPresent { .. }
                | SkipReason::NoSupportedSource
                | SkipReason::CannotRunUnattended { .. }
                | SkipReason::DetectionUnsupported { .. }
                | SkipReason::ExcludedInEnvironment { .. }
                | SkipReason::NotInCatalog
                | SkipReason::NotInstalled
                | SkipReason::NoUpdateOffered { .. }
                | SkipReason::PresenceDisputed { .. }
                | SkipReason::Unknown => {}
            }
        }
        // The compiler cannot see a dropped Some/None pair: the two are one variant.
        assert_eq!(reasons.len(), 11);
        assert!(
            reasons
                .iter()
                .any(|reason| matches!(reason, SkipReason::AlreadyPresent { version: Some(_) }))
        );
        assert!(
            reasons
                .iter()
                .any(|reason| matches!(reason, SkipReason::AlreadyPresent { version: None }))
        );
    }

    #[test]
    fn every_typed_skip_reason_round_trips_through_json() {
        let mut reasons: Vec<SkipReason> = UnattendedObstacle::ALL
            .into_iter()
            .map(|obstacle| SkipReason::CannotRunUnattended { obstacle })
            .collect();
        reasons.extend(DetectionObstacle::ALL.into_iter().map(|obstacle| {
            SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Unsupported { obstacle },
            }
        }));
        reasons.push(SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Failed {
                failure: DetectionFailure::Other {
                    detail: "access denied".to_owned(),
                },
            },
        });
        for reason in reasons {
            let text = serde_json::to_string(&reason).unwrap();
            assert_eq!(serde_json::from_str::<SkipReason>(&text).unwrap(), reason);
        }
    }

    #[test]
    fn the_json_of_a_skip_reason_keeps_its_field_names() {
        let value = serde_json::to_value(SkipReason::CannotRunUnattended {
            obstacle: UnattendedObstacle::ResponseFileRequired,
        })
        .unwrap();
        assert_eq!(value["kind"], "cannot_run_unattended");
        assert_eq!(value["obstacle"], "response_file_required");
        let value = serde_json::to_value(SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::Command,
            },
        })
        .unwrap();
        assert_eq!(value["kind"], "detection_unsupported");
        assert_eq!(value["reason"]["obstacle"]["kind"], "command");
    }

    #[test]
    fn a_failure_carries_what_the_exit_code_said() {
        let outcome = OperationOutcome::Failed {
            class: ExitClass::UserCancelled,
            exit_code: Some(1602),
            detail: "somebody dismissed the window".to_owned(),
            cause: FailureCause::NotInCatalog,
        };
        assert!(outcome.is_failure());
    }

    #[test]
    fn what_is_skipped_is_part_of_the_plan() {
        let mut plan = empty_plan();
        plan.skipped.push(SkippedOperation {
            app_id: AppId::new("windows-sandbox").unwrap(),
            reason: SkipReason::NoSupportedSource,
        });
        assert!(plan.is_empty());
        assert_eq!(plan.skipped.len(), 1);
    }

    #[test]
    fn a_started_restart_leaves_resumable_work() {
        let state = ResumeState {
            format: RESUME_FORMAT,
            plan_id: PlanId::from_text("20261202T210000Z"),
            stopped_at: ts("2026-12-02T21:05:00Z"),
            reason: ResumeReason::RestartStarted {
                app_id: AppId::new("dotnet-sdk").unwrap(),
            },
            completed: vec![AppId::new("firefox").unwrap()],
            remaining: vec![AppId::new("vlc").unwrap()],
            kind: OperationKind::Install,
        };
        assert!(state.has_work());
    }

    fn update_operation() -> Operation {
        Operation {
            app_id: AppId::new("firefox").unwrap(),
            app_name: "Firefox".to_owned(),
            kind: OperationKind::Update,
            offered: Some(OfferedUpdate {
                installed: Version::parse("1.0.0"),
                available: Version::parse("1.1.0"),
            }),
            source: SourceKind::Winget,
            source_identifier: "Mozilla.Firefox".to_owned(),
            priority: Priority::new(50).unwrap(),
            requires_elevation: false,
            per_user: false,
            reason: OperationReason::Requested,
        }
    }

    #[test]
    fn every_program_that_ran_has_its_own_name() {
        // A variant added to WhatRan fails this exhaustive match to compile until it has an arm.
        // That is all the compiler forces: it does not force an entry in the list below, and the
        // count asserted at the end is a hand-written literal, so a variant with an arm but no
        // entry is silently never exercised.
        let mut names = Vec::new();
        for (what_ran, name) in [
            (WhatRan::Winget, "winget"),
            (WhatRan::Chocolatey, "choco"),
            (WhatRan::Msiexec, "msiexec"),
            (WhatRan::DownloadedInstaller, "the installer"),
            (WhatRan::Unknown, "a program this version does not know"),
        ] {
            match what_ran {
                WhatRan::Winget
                | WhatRan::Chocolatey
                | WhatRan::Msiexec
                | WhatRan::DownloadedInstaller
                | WhatRan::Unknown => {}
            }
            assert_eq!(what_ran.program_name(), name);
            names.push(what_ran.program_name());
        }
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 5);
    }

    #[test]
    fn every_operation_kind_is_listed() {
        // A variant added to OperationKind fails this exhaustive match to compile until it has an
        // arm. That is all the compiler forces: it does not force an entry in ALL, so a variant
        // with an arm but no entry is silently never exercised.
        for kind in OperationKind::ALL {
            match kind {
                OperationKind::Install | OperationKind::Update => {}
            }
        }
        assert_eq!(OperationKind::default(), OperationKind::Install);
    }

    #[test]
    fn every_update_gap_round_trips_and_has_its_own_name() {
        let gaps = [
            UpdateGap::CheckFailed,
            UpdateGap::WingetDidNotList,
            UpdateGap::InstalledVersionUnreadable {
                available: Version::parse("2.0"),
            },
            UpdateGap::SeveralInstalls,
            UpdateGap::RowUnreadable,
            UpdateGap::StoreSource,
            UpdateGap::NoWingetSource,
            UpdateGap::PrefersAnotherSource(SourceKind::Chocolatey),
        ];
        let mut names = Vec::new();
        for gap in gaps {
            // A variant added to UpdateGap fails this exhaustive match to compile until it has an
            // arm. That is all the compiler forces: it does not force an entry in the list above,
            // and the count asserted at the end is a hand-written literal, so a variant with an arm
            // but no entry is silently never exercised.
            match &gap {
                UpdateGap::CheckFailed
                | UpdateGap::WingetDidNotList
                | UpdateGap::InstalledVersionUnreadable { .. }
                | UpdateGap::SeveralInstalls
                | UpdateGap::RowUnreadable
                | UpdateGap::StoreSource
                | UpdateGap::NoWingetSource
                | UpdateGap::PrefersAnotherSource(_) => {}
            }
            let value = serde_json::to_value(&gap).unwrap();
            names.push(value["kind"].as_str().unwrap().to_owned());
            let text = serde_json::to_string(&SkipReason::NoUpdateOffered {
                reason: gap.clone(),
            })
            .unwrap();
            assert_eq!(
                serde_json::from_str::<SkipReason>(&text).unwrap(),
                SkipReason::NoUpdateOffered { reason: gap }
            );
        }
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 8);
    }

    #[test]
    fn an_update_operation_round_trips_through_json() {
        let operation = update_operation();
        let text = serde_json::to_string(&operation).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["kind"], "update");
        assert_eq!(value["offered"]["available"], "1.1.0");
        assert_eq!(serde_json::from_str::<Operation>(&text).unwrap(), operation);
    }

    #[test]
    fn an_operation_written_before_updates_existed_reads_as_an_install() {
        let text = r#"{
            "app_id": "firefox",
            "app_name": "Firefox",
            "source": "winget",
            "source_identifier": "Mozilla.Firefox",
            "priority": 50,
            "requires_elevation": false,
            "per_user": false,
            "reason": { "kind": "requested" }
        }"#;
        let operation: Operation = serde_json::from_str(text).unwrap();
        assert_eq!(operation.kind, OperationKind::Install);
        assert_eq!(operation.offered, None);
    }

    #[test]
    fn a_failure_cause_is_written_with_its_tag_and_its_payload_beside_it() {
        let cause = FailureCause::ProgramFailed {
            what_ran: WhatRan::DownloadedInstaller,
            after: PostRunDetection::VersionsRead {
                before: Some(Version::parse("1.0.0")),
                after: None,
            },
        };
        assert_eq!(
            serde_json::to_value(&cause).unwrap(),
            serde_json::json!({
                "kind": "program_failed",
                "what_ran": "downloaded_installer",
                "after": { "kind": "versions_read", "before": "1.0.0" },
            })
        );
        assert_eq!(
            serde_json::to_value(FailureCause::InstallerNotObtained {
                refusal: AcquisitionRefusal::NotSaved {
                    failure: IoFailureKind::Other {
                        detail: "disk full".to_owned()
                    }
                }
            })
            .unwrap(),
            serde_json::json!({
                "kind": "installer_not_obtained",
                "refusal": {
                    "kind": "not_saved",
                    "failure": { "kind": "other", "detail": "disk full" },
                },
            })
        );
        assert_eq!(
            serde_json::to_value(FailureCause::SourceNotSupported {
                source: SourceKind::Store
            })
            .unwrap(),
            serde_json::json!({ "kind": "source_not_supported", "source": "store" })
        );
    }

    #[test]
    fn every_failure_cause_round_trips() {
        let causes = [
            FailureCause::NotInCatalog,
            FailureCause::NotInstalled,
            FailureCause::DetectionInconclusive {
                blocker: DetectionBlocker::Unknown,
            },
            FailureCause::ElevationRequired,
            FailureCause::SourceNotSupported {
                source: SourceKind::Chocolatey,
            },
            FailureCause::InstallerNotObtained {
                refusal: AcquisitionRefusal::TooLarge,
            },
            FailureCause::DriverCouldNotStart {
                refusal: StartRefusal::NeedsWindow {
                    obstacle: UnattendedObstacle::NeedsWindow,
                },
            },
            FailureCause::ProgramFailed {
                what_ran: WhatRan::Msiexec,
                after: PostRunDetection::Inconclusive {
                    blocker: DetectionBlocker::Unknown,
                },
            },
        ];
        for cause in causes {
            let json = serde_json::to_string(&cause).unwrap();
            assert_eq!(serde_json::from_str::<FailureCause>(&json).unwrap(), cause);
        }
    }

    #[test]
    fn a_future_cause_with_a_payload_reads_as_the_fallback_at_every_level() {
        let future = r#"{"kind":"a_future","detail":{"nested":[1,2]},"more":"x"}"#;
        assert_eq!(
            serde_json::from_str::<FailureCause>(future).unwrap(),
            FailureCause::Unknown
        );
        assert_eq!(
            serde_json::from_str::<AcquisitionRefusal>(future).unwrap(),
            AcquisitionRefusal::Unknown
        );
        assert_eq!(
            serde_json::from_str::<StartRefusal>(future).unwrap(),
            StartRefusal::Unknown
        );
        assert_eq!(
            serde_json::from_str::<PostRunDetection>(future).unwrap(),
            PostRunDetection::Unknown
        );
        assert_eq!(
            serde_json::from_str::<IoFailureKind>(future).unwrap(),
            IoFailureKind::Unknown
        );
    }

    #[test]
    fn a_program_this_version_does_not_know_does_not_make_the_receipt_unreadable() {
        // The reason WhatRan has a fallback: it only informs, so a newer version does not raise
        // the receipt format for it, and writes this string into a file an older reader accepts.
        let written = r#"{
            "kind": "program_failed",
            "what_ran": "a_fifth_program",
            "after": { "kind": "not_found_afterwards" }
        }"#;
        assert_eq!(
            serde_json::from_str::<FailureCause>(written).unwrap(),
            FailureCause::ProgramFailed {
                what_ran: WhatRan::Unknown,
                after: PostRunDetection::NotFoundAfterwards,
            }
        );
    }

    #[test]
    fn a_future_cause_inside_a_failed_outcome_leaves_the_rest_of_the_outcome_intact() {
        let written = r#"{
            "kind": "failed",
            "class": "failed",
            "exit_code": 1603,
            "detail": "winget exited with 1603",
            "cause": { "kind": "a_future", "payload": { "a": 1 } }
        }"#;
        match serde_json::from_str::<OperationOutcome>(written).unwrap() {
            OperationOutcome::Failed {
                class,
                exit_code,
                detail,
                cause,
            } => {
                assert_eq!(class, ExitClass::Failed);
                assert_eq!(exit_code, Some(1603));
                assert_eq!(detail, "winget exited with 1603");
                assert_eq!(cause, FailureCause::Unknown);
            }
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    #[test]
    fn a_failed_outcome_without_a_cause_is_refused_on_read() {
        let written = r#"{"kind":"failed","class":"failed","exit_code":1,"detail":"no"}"#;
        let error = serde_json::from_str::<OperationOutcome>(written).unwrap_err();
        assert!(error.to_string().contains("cause"), "{error}");
    }

    #[test]
    fn a_failed_outcome_is_always_written_with_its_cause() {
        let value = serde_json::to_value(OperationOutcome::Failed {
            class: ExitClass::Failed,
            exit_code: None,
            detail: "x".to_owned(),
            cause: FailureCause::NotInCatalog,
        })
        .unwrap();
        assert_eq!(value["cause"]["kind"], "not_in_catalog", "{value}");
    }

    #[test]
    fn an_operating_system_error_projects_onto_the_two_answers_and_keeps_the_words_of_the_rest() {
        use std::io::{Error, ErrorKind};

        assert_eq!(
            IoFailureKind::from(&Error::from(ErrorKind::NotFound)),
            IoFailureKind::NotFound
        );
        assert_eq!(
            IoFailureKind::from(&Error::from(ErrorKind::PermissionDenied)),
            IoFailureKind::PermissionDenied
        );
        // Any other kind lands on Other, with the system's message and not the kind's name.
        for kind in [
            ErrorKind::TimedOut,
            ErrorKind::AlreadyExists,
            ErrorKind::Other,
        ] {
            let error = Error::new(kind, "the words of the system");
            assert_eq!(
                IoFailureKind::from(&error),
                IoFailureKind::Other {
                    detail: "the words of the system".to_owned()
                },
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_plan_id_read_from_a_file_must_be_one_plain_file_name() {
        let bad_ids = [
            "..\\x",
            "../x",
            "a/b",
            "C:x",
            "..",
            ".",
            "",
            "x.",
            "a\0b",
            "\\\\server\\share\\x",
            "\\\\?\\C:\\x",
        ];
        for bad in bad_ids {
            let read = serde_json::from_value::<PlanId>(serde_json::Value::from(bad));
            assert!(read.is_err(), "{bad:?}");
            assert!(!PlanId::is_plain(bad), "{bad:?}");
        }
        let good: PlanId = serde_json::from_str("\"20261202T210000Z\"").unwrap();
        assert_eq!(good.as_str(), "20261202T210000Z");
    }

    #[test]
    fn a_plan_id_a_later_build_could_write_still_reads() {
        for text in [
            "20261202T210000123Z",
            "20261202T210000Z-2",
            "20261202T210000Z_b",
        ] {
            let read: PlanId = serde_json::from_value(serde_json::Value::from(text)).unwrap();
            assert_eq!(read.as_str(), text);
        }
    }

    #[test]
    fn a_plan_id_serialises_as_before() {
        let id = PlanId::from_text("20261202T210000Z");
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"20261202T210000Z\"");
        let again: PlanId = serde_json::from_str(&serde_json::to_string(&id).unwrap()).unwrap();
        assert_eq!(again, id);
    }
}
