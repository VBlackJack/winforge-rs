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

//! Telling whether an application is on this computer, and how it could be removed.
//!
//! Two different questions live here and the plan needs both.
//!
//! A [`DetectionRule`] answers "is this one application present", per application, the way
//! the catalog describes it. The shipped catalog detects 173 of its applications by a
//! file, 17 by a registry key, 18 as a Store package and 1 by running a command, and none
//! as a Windows optional feature. A Store package is read from the package API, which
//! needs a dependency and was approved for that on 2026-12-08, pending ratification. It
//! answers [`DetectionOutcome::Unsupported`] only when the lists that would allow "absent"
//! could not be read, which is what an unelevated run gets for the provisioned list. A
//! Windows feature's state needs a CIM client, and this workspace forbids unsafe code, so
//! it means spending a dependency, which has not been decided. It parses and reports
//! [`DetectionOutcome::Unsupported`] rather than silently answering "absent", which would
//! make the engine install something that is already there. The command rule is not a gap
//! of that kind: it is refused by a decision, and [`DetectionRule::Command`] records why.
//!
//! An [`Inventory`] answers "what is installed at all", by reading the uninstall
//! registry. That is what an uninstall receipt is built from, and it is the trait the
//! tests replace, so no test needs a real registry.
//!
//! Removal is reported, never guessed. Of the packages registered on a working computer,
//! around a third publish a `QuietUninstallString`; the rest publish only an
//! `UninstallString` that opens a window and waits. [`UninstallMethod`] keeps those two
//! cases apart so that the engine runs the first and hands the second to the user as a
//! command to run.
// The figures stated in the module documentation above (the sentence that begins "The shipped
// catalog detects") are locked by `crates/winforge-cli/tests/documented_figures.rs`. They
// are listed here, in one block, because a `//` line does not appear in the rendered
// documentation. Edit the sentence and these lines together.
// figure: detection-file-rules = 173
// figure: detection-registry-rules = 17
// figure: detection-store-app-rules = 18
// figure: detection-command-rules = 1
// figure: detection-windows-feature-rules = 0

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::version::Version;

/// Which registry hive a key lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hive {
    /// `HKEY_LOCAL_MACHINE`.
    LocalMachine,
    /// `HKEY_CURRENT_USER`.
    CurrentUser,
    /// `HKEY_CLASSES_ROOT`.
    ClassesRoot,
}

/// Which hives a detection rule searches, which is not the same question as which hive a
/// key lives in.
///
/// A product's install scope varies per product, so a rule must be able to name more than
/// one. [`Hive`] stays the single concrete hive a key is opened in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HiveScope {
    /// `HKEY_LOCAL_MACHINE` only.
    LocalMachine,
    /// `HKEY_CURRENT_USER` only.
    CurrentUser,
    /// `HKEY_CLASSES_ROOT` only. No shipped entry uses it; the legacy importer can produce
    /// it, which is why it exists.
    ClassesRoot,
    /// The local machine first, then the current user. Never classes root, which is not an
    /// install scope. The first hive that holds the key answers, so a product installed in
    /// both scopes at different versions reports the machine one: that is the install every
    /// user of the computer sees.
    MachineAndUser,
    /// A hive scope written by a build newer than this one, which this build cannot search.
    /// Reading it must never be taken for "not installed": the registry evaluator refuses it.
    #[serde(other)]
    Unknown,
}

impl HiveScope {
    /// Every hive scope this build knows, so that a new one cannot be forgotten by the code
    /// that maps them. [`HiveScope::Unknown`] is deliberately absent: it is not a hive scope,
    /// it is the absence of one this build knows.
    pub const ALL: [Self; 4] = [
        Self::LocalMachine,
        Self::CurrentUser,
        Self::ClassesRoot,
        Self::MachineAndUser,
    ];
}

/// Which of the two registry views a 64-bit Windows presents a key through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistryView {
    /// Both views, 64-bit first. What a detection rule wants unless it says otherwise.
    #[default]
    Both,
    /// The 64-bit view only.
    Bits64,
    /// The 32-bit view only, under `WOW6432Node`.
    Bits32,
}

/// A registry key a detection rule reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryPath {
    /// Which hive or hives to look in.
    pub hive: HiveScope,
    /// The key path inside the hive, with backslashes and no hive prefix.
    pub path: String,
    /// Which view to look through.
    #[serde(default)]
    pub view: RegistryView,
}

impl fmt::Display for RegistryPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hive = match self.hive {
            HiveScope::LocalMachine => "HKLM",
            HiveScope::CurrentUser => "HKCU",
            HiveScope::ClassesRoot => "HKCR",
            HiveScope::MachineAndUser => "HKLM+HKCU",
            HiveScope::Unknown => "unknown",
        };
        write!(f, "{hive}\\{}", self.path)
    }
}

/// Where a path in a detection rule starts from, so that no absolute path with a drive
/// letter or an environment variable ends up in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathRoot {
    /// C:\Program Files.
    ProgramFiles,
    /// C:\Program Files (x86).
    ProgramFilesX86,
    /// The common application data folder, usually C:\ProgramData.
    ProgramData,
    /// The roaming application data folder of the user running.
    AppDataRoaming,
    /// The local application data folder of the user running.
    AppDataLocal,
    /// The Windows folder.
    Windows,
    /// The Windows system folder.
    System,
    /// The profile folder of the user running.
    UserProfile,
    /// The root of the drive Windows is installed on, usually C:.
    ///
    /// Only for an application that genuinely installs at the root of a drive, which a
    /// few do. Preferring a known folder is right everywhere else; this exists so that
    /// such a path is detected rather than quietly reported absent.
    SystemDrive,
}

/// How the catalog tells whether one application is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DetectionRule {
    /// A registry key exists, and optionally a value in it holds the version.
    Registry {
        /// The key that must exist.
        path: RegistryPath,
        /// The value holding the version, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_key: Option<String>,
    },
    /// A file exists. Any one of the candidates is enough, because an application can be
    /// installed in more than one place.
    File {
        /// The places to look, each relative to a known folder.
        candidates: Vec<FileCandidate>,
    },
    /// A command runs and its output names the version. Parsed and never evaluated, and
    /// that is a decision (2026-12-04), not a gap: detection reads and does not execute,
    /// and a program resolved from the PATH is not evidence that the application is
    /// installed. Kept because the legacy importer produces it and the catalog format
    /// carries it; it answers [`DetectionOutcome::Unsupported`]. An application that
    /// needs it is written as a file or registry rule instead.
    Command {
        /// The program to run.
        program: String,
        /// The arguments it is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<String>,
    },
    /// An MSIX or `AppX` package is registered, for this user or provisioned for every
    /// profile. Evaluated through the package manager API. It can still answer
    /// [`DetectionOutcome::Unsupported`] with [`DetectionObstacle::StoreApp`] at run time,
    /// when the lists needed to conclude "absent" could not be read, which is the normal
    /// case for the provisioned list when the program is not elevated.
    StoreApp {
        /// The package name, for example `Microsoft.WindowsTerminal`, and not the package family
        /// name, which ends with a publisher hash. The detector must therefore match on the name
        /// part.
        family_name: String,
    },
    /// A Windows optional feature is enabled. Parsed but not evaluated yet: its state is
    /// readable without elevation through the CIM class `Win32_OptionalFeature`, and a CIM
    /// client would be a dependency, which the project has not decided to spend.
    WindowsFeature {
        /// The feature name.
        feature: String,
    },
    /// A rule kind written by a build newer than this one, which this build cannot evaluate.
    /// It parses, with whatever fields it carried ignored, and answers
    /// [`DetectionOutcome::Unsupported`] rather than "absent".
    #[serde(other)]
    Unknown,
}

/// One place a [`DetectionRule::File`] looks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCandidate {
    /// The known folder the path starts from.
    pub root: PathRoot,
    /// The path inside that folder, with backslashes.
    ///
    /// One component may contain one `*`, which matches any run of characters within
    /// that single component: several applications install under a folder whose name
    /// carries their version, as in `Blender*` or `app-*`. Text may sit on either side of
    /// the `*`, and matching is case-insensitive as Windows is. `**`, a second `*` in the
    /// same component, and a `*` standing for more than one component are all refused,
    /// and refused loudly: such a path evaluates to [`DetectionOutcome::Failed`] naming
    /// itself, never to [`DetectionOutcome::Absent`].
    pub path: String,
    /// Whether the version is read from the file metadata when it is found.
    #[serde(default = "default_true")]
    pub read_version: bool,
}

const fn default_true() -> bool {
    true
}

impl DetectionRule {
    /// Whether this crate's companion can evaluate this rule today.
    ///
    /// Exhaustive on purpose, and derived apart from [`DetectionRule::obstacle`]: a new rule
    /// kind has to be classified in both, and a test checks that they agree.
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        match self {
            Self::Registry { .. } | Self::File { .. } | Self::StoreApp { .. } => true,
            Self::Command { .. } | Self::WindowsFeature { .. } | Self::Unknown => false,
        }
    }

    /// Why this rule cannot be evaluated today, when it cannot.
    ///
    /// A typed cause and not a sentence: the presentation layer owns the words, in each
    /// language it speaks. Its `Display` is the English wording kept for logs and for
    /// maintainers.
    #[must_use]
    pub const fn obstacle(&self) -> Option<DetectionObstacle> {
        match self {
            Self::Registry { .. } | Self::File { .. } | Self::StoreApp { .. } => None,
            Self::Command { .. } => Some(DetectionObstacle::Command),
            Self::WindowsFeature { .. } => Some(DetectionObstacle::WindowsFeature),
            Self::Unknown => Some(DetectionObstacle::Unknown),
        }
    }
}

/// Whether a rule looks only under the profile of the user running, and nowhere else.
///
/// True when a [`DetectionRule::File`] has at least one candidate and every candidate starts
/// from a user-profile root ([`PathRoot::AppDataLocal`], [`PathRoot::AppDataRoaming`],
/// [`PathRoot::UserProfile`]), or when a [`DetectionRule::Registry`] searches exactly
/// [`HiveScope::CurrentUser`]. False for [`HiveScope::MachineAndUser`], false when the
/// candidates mix user-profile and other roots, and false for the rule kinds that look at
/// neither a path nor a hive: command, Store package and Windows feature. A rule kind or a
/// hive scope written by a newer build answers true, the conservative side for an update.
///
/// This answers where the detection **looks**, never where the application is installed. A
/// rule can look only under the user profile for an application that is also installed for
/// the machine, and the reverse. An update uses it anyway because where this program found
/// the application is the only machine-readable statement of scope available at plan time:
/// the install spec's scope describes a fresh install, which is a different question.
///
/// A pure function: it reads the rule and touches nothing.
#[must_use]
pub fn looks_user_profile_only(rule: &DetectionRule) -> bool {
    match rule {
        DetectionRule::File { candidates } => {
            !candidates.is_empty()
                && candidates.iter().all(|candidate| {
                    matches!(
                        candidate.root,
                        PathRoot::AppDataLocal | PathRoot::AppDataRoaming | PathRoot::UserProfile
                    )
                })
        }
        // A hive scope written by a newer build is answered like the user profile: see the
        // `Unknown` rule arm below for the asymmetry.
        DetectionRule::Registry { path, .. } => {
            matches!(path.hive, HiveScope::CurrentUser | HiveScope::Unknown)
        }
        DetectionRule::Command { .. }
        | DetectionRule::StoreApp { .. }
        | DetectionRule::WindowsFeature { .. } => false,
        // A rule kind written by a newer build very likely looks at a path or a hive, and this
        // build cannot tell which. The two mistakes are not equal: an unelevated upgrade of
        // something machine-wide fails with a clear winget error, while an elevated upgrade
        // of something user-only can install a second machine-wide copy. `true` sends the
        // update down the unelevated branch, which is the conservative one. It is safe today
        // only because detection refuses an unknown rule kind or hive scope before the planner
        // reaches this function, and this function is `pub` while that gate lives in another
        // crate.
        DetectionRule::Unknown => true,
    }
}

/// Why a kind of detection rule cannot be evaluated today.
///
/// One variant per rule kind that parses and is not implemented. The `Display` text is
/// English, for logs and maintainers; what a person reads is chosen by the presentation
/// crates from the variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DetectionObstacle {
    /// Detection by running a command.
    #[error(
        "detection by running a command is not implemented; it needs a design that keeps \
         process execution out of the inventory trait"
    )]
    Command,
    /// Detection of a Store package could not conclude: the package lists that were needed
    /// to say "absent" could not be read, for example the provisioned list without
    /// elevation.
    #[error(
        "detection of a Store package could not conclude: a list of registered packages \
         could not be read, for example the provisioned list without elevation"
    )]
    StoreApp,
    /// Detection of a Windows optional feature.
    #[error(
        "detection of a Windows optional feature is not implemented; reading its state needs a \
         CIM client, which is a dependency"
    )]
    WindowsFeature,
    /// The obstacle of a rule kind this version of the program does not know, which
    /// [`DetectionRule::Unknown`] holds in memory. It is built in production, by
    /// [`DetectionRule::obstacle`] and by the Windows detector, and it also stands for an
    /// obstacle read from something written by a newer version. It is deliberately absent
    /// from [`DetectionObstacle::ALL`].
    #[serde(other)]
    #[error("this program read a detection obstacle it does not know")]
    Unknown,
}

impl DetectionObstacle {
    /// Every obstacle, so that a test can prove each one has a message.
    pub const ALL: [Self; 3] = [Self::Command, Self::StoreApp, Self::WindowsFeature];
}

/// Why looking for an application failed, as opposed to finding nothing.
///
/// The known causes are typed so that they can be translated. [`DetectionFailure::Other`]
/// is the gap that remains, not a design choice: it carries the `Display` of an error this
/// workspace produced, which is this program's own English, possibly with a system message
/// inside its frame, and it is shown untranslated.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DetectionFailure {
    /// A file rule lists no candidate to look at.
    #[error("the file rule lists no candidate")]
    NoCandidate,
    /// A candidate path holds more than one wildcard, and only one `*` is supported.
    #[error("the candidate path {path} has more than one wildcard, and only one `*` is supported")]
    TooManyWildcards {
        /// The path as the catalog wrote it.
        path: String,
    },
    /// A candidate path climbs out of, or names a drive outside, its known folder.
    #[error("the candidate path {path} leaves its known folder")]
    LeavesKnownFolder {
        /// The path as the catalog wrote it.
        path: String,
    },
    /// An environment variable needed to find a known folder is not set.
    #[error("the environment variable {variable} is not set")]
    MissingEnvironment {
        /// The variable name.
        variable: String,
    },
    /// A file or folder exists in a way that could not be looked at, for example because
    /// access was refused.
    #[error("could not look at {path}: {detail}")]
    PathUnreadable {
        /// The path that could not be examined.
        path: String,
        /// What the system said, untranslated.
        detail: String,
    },
    /// A registry key could not be read for a reason other than being absent.
    #[error("could not read the registry key {key}: {detail}")]
    RegistryUnreadable {
        /// The key, with its hive.
        key: String,
        /// What the system said, untranslated.
        detail: String,
    },
    /// The inventory was used on a host that is not Windows.
    #[error("this inventory reads the Windows registry and only works on Windows")]
    UnsupportedPlatform,
    /// Any other cause: the lookup itself could not be carried out, or the cause is not one
    /// of the known few. The detail is the text of an error this workspace produced, shown
    /// untranslated.
    #[error("{detail}")]
    Other {
        /// What went wrong, as the `Display` of the error this workspace produced.
        detail: String,
    },
    /// A cause this version of the program does not know. It is read from something written
    /// by a newer version, and it is also built in production by the registry detector, which
    /// answers it for a rule that names a hive scope this build cannot search. No reason was
    /// read in that case: the program knows exactly what is wrong, and the type has no more
    /// precise variant.
    #[serde(other)]
    #[error("this program read a detection failure it does not know")]
    Unknown,
}

impl DetectionFailure {
    /// Wraps the error of a lookup that could not be carried out.
    #[must_use]
    pub fn lookup_failed(error: &dyn fmt::Display) -> Self {
        Self::Other {
            detail: error.to_string(),
        }
    }
}

/// Why detection could not decide whether an application is installed.
///
/// What a plan keeps from a [`DetectionOutcome::Unsupported`] or a
/// [`DetectionOutcome::Failed`], so that the report can say which and translate it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Error)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DetectionBlocker {
    /// This kind of rule is not implemented.
    #[error("{obstacle}")]
    Unsupported {
        /// The rule kind that is missing.
        obstacle: DetectionObstacle,
    },
    /// Looking failed.
    #[error("{failure}")]
    Failed {
        /// What went wrong.
        failure: DetectionFailure,
    },
    /// A blocker this version of the program does not know. It only occurs when reading
    /// something written by a newer version, and it says nothing about what happened.
    #[serde(other)]
    #[error("this program read a detection blocker it does not know")]
    Unknown,
}

/// What evaluating a [`DetectionRule`] found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DetectionOutcome {
    /// The application is there.
    Present {
        /// Its version, when the rule could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// The application is not there.
    Absent,
    /// This kind of rule is not implemented, so nothing can be concluded. Never treated
    /// as absent: that would reinstall something already present.
    Unsupported {
        /// What is missing.
        reason: DetectionObstacle,
    },
    /// Looking failed, for example because a key could not be read.
    Failed {
        /// What went wrong.
        reason: DetectionFailure,
    },
}

impl DetectionOutcome {
    /// Whether the application was found.
    #[must_use]
    pub const fn is_present(&self) -> bool {
        matches!(self, Self::Present { .. })
    }

    /// Whether this outcome allows a decision at all.
    #[must_use]
    pub const fn is_conclusive(&self) -> bool {
        matches!(self, Self::Present { .. } | Self::Absent)
    }

    /// Why no decision is possible, when that is the case.
    #[must_use]
    pub fn blocker(&self) -> Option<DetectionBlocker> {
        match self {
            Self::Unsupported { reason } => {
                Some(DetectionBlocker::Unsupported { obstacle: *reason })
            }
            Self::Failed { reason } => Some(DetectionBlocker::Failed {
                failure: reason.clone(),
            }),
            Self::Present { .. } | Self::Absent => None,
        }
    }

    /// The version found, when there is one.
    #[must_use]
    pub const fn version(&self) -> Option<&Version> {
        match self {
            Self::Present { version } => version.as_ref(),
            _ => None,
        }
    }
}

/// Whether a package was registered for the whole computer or for one user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallScope {
    /// Registered under `HKEY_LOCAL_MACHINE`: present for every user.
    Machine,
    /// Registered under `HKEY_CURRENT_USER`: present for the user who installed it.
    User,
}

/// One entry of the uninstall registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPackage {
    /// The registry key name, which is the product code for a Windows Installer package.
    pub key: String,
    /// The name shown in Installed apps.
    pub display_name: String,
    /// The version shown in Installed apps, when it publishes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_version: Option<Version>,
    /// The publisher, when it publishes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// The command Installed apps runs to remove it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall_string: Option<String>,
    /// The command that removes it without a window, when it publishes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_uninstall_string: Option<String>,
    /// The Windows Installer product code, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msi_product_code: Option<String>,
    /// The Windows Installer upgrade code, braces included, which the successive versions of
    /// one product share. Given only to a product that is alone in its family: with two of
    /// them, the code would not say which one is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_code: Option<String>,
    /// The folder the registration publishes as `InstallLocation`, when it publishes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    /// Whether it was registered for the computer or for one user.
    pub scope: InstallScope,
    /// Which registry view it was found through.
    pub view: RegistryView,
}

impl InstalledPackage {
    /// How this package could be removed, if at all, without showing a window.
    #[must_use]
    pub fn uninstall_method(&self) -> UninstallMethod {
        if let Some(code) = &self.msi_product_code {
            return UninstallMethod::WindowsInstaller {
                product_code: code.clone(),
            };
        }
        if let Some(command) = &self.quiet_uninstall_string {
            return UninstallMethod::QuietCommand {
                command: command.clone(),
            };
        }
        match &self.uninstall_string {
            Some(command) => UninstallMethod::Manual {
                command: command.clone(),
            },
            None => UninstallMethod::None,
        }
    }
}

/// How a package can be removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UninstallMethod {
    /// A Windows Installer package, removable with its product code and no window.
    WindowsInstaller {
        /// The product code, braces included.
        product_code: String,
    },
    /// The package publishes a command that removes it without a window.
    QuietCommand {
        /// The command, as published.
        command: String,
    },
    /// Removal is handed back to the package manager that installed it.
    PackageManager {
        /// Which manager, as text for the receipt.
        manager: String,
        /// The identifier it knows the package by.
        identifier: String,
    },
    /// The package publishes only a command that opens a window. Shown to the user, never
    /// run unattended: it would hang until the operation timed out.
    Manual {
        /// The command, as published.
        command: String,
    },
    /// The package publishes no way of removing it.
    None,
}

impl UninstallMethod {
    /// Whether the engine may run this without anybody watching.
    #[must_use]
    pub const fn is_unattended(&self) -> bool {
        match self {
            Self::WindowsInstaller { .. }
            | Self::QuietCommand { .. }
            | Self::PackageManager { .. } => true,
            Self::Manual { .. } | Self::None => false,
        }
    }
}

/// Why a removal was handed back to the person. Nothing was run, except for
/// [`Self::NotRemovedForTheComputer`] and [`Self::NotFoundByWinget`], where winget ran and its
/// exit code says that it did not remove the application.
///
/// One variant per cause. The `Display` text is English, for logs and for the machine-readable
/// report; what a person reads is chosen by the presentation crates from the variant. No
/// variant names the application, because the sentence that carries the cause already does.
///
/// This type is never persisted, so it carries no serde derive and must not gain one. It has
/// no `Unknown` variant for the same reason: nothing reads it back from a newer build. It has
/// no free-text variant either: every cause is typed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Error)]
pub enum RemovalBlocker {
    /// The entry records no installation made by this run, so there is nothing to remove.
    #[error("it was not installed by this run")]
    NotInstalledByThisRun,
    /// The receipt records no way of removing the application.
    #[error("no way of removing it was recorded")]
    MethodNotRecorded,
    /// The application publishes a removal command only in a form that needs a window.
    #[error("it publishes no command that removes it without a window")]
    PublishesNoQuietCommand,
    /// The application publishes no way of removing it.
    #[error("the application publishes no way of removing it")]
    PublishesNoMethod,
    /// The package manager that installed it is not one this version can drive.
    #[error("the package manager {manager} is not one this version can drive")]
    ManagerNotSupported {
        /// The manager, as recorded in the receipt.
        manager: String,
    },
    /// The way found needs an elevated process and this one is not elevated.
    #[error("it needs an elevated process and this one is not elevated")]
    NeedsElevation,
    /// The uninstall registry could not be read, so nothing could be checked.
    #[error("the list of installed applications could not be read")]
    RegistryNotRead,
    /// No registration publishing the recorded method was found.
    #[error("its Windows entry was not found: it may have been updated or removed since")]
    RegistrationNotFound,
    /// The recorded registration is there and publishes another method.
    #[error("its Windows entry now publishes another way of removing it than the one recorded")]
    RegistrationChanged,
    /// The registration was not seen to appear, and nobody confirmed the removal.
    #[error(
        "nothing shows that its Windows entry appeared during the installation, so it may belong to another application"
    )]
    WeakEvidence,
    /// The registration is for one account and this process is elevated.
    #[error("it is registered for one account only, and this run has administrator permission")]
    RegisteredForOneAccount,
    /// The quiet command names its program by something other than a full path.
    #[error(
        "its uninstall command does not start with the full path of an .exe on a drive of this computer"
    )]
    ProgramNotAFullPath,
    /// This process is elevated and the program is outside the protected folders.
    #[error(
        "its uninstall program is not named by a path under Program Files, so it is not run with administrator permission"
    )]
    ProgramOutsideProtectedFolders,
    /// The recorded identifier could be read as something other than one package.
    #[error("the identifier recorded for the package manager is not a valid one")]
    IdentifierNotPlain,
    /// The receipt no longer says what the person was shown when they agreed.
    #[error("what was recorded about it changed while the question was on screen")]
    RecordChanged,
    /// The recorded registration is gone and another product of its family is listed, which
    /// is offered to a person and never assumed to be the same application.
    #[error(
        "its Windows entry was not found, and nothing shows that the other one of the same product family replaced it"
    )]
    OnlyTheFamilyMatches,
    /// What Windows lists for the removal is no longer what the person was shown. The change
    /// may have happened while the question was on screen, or after the answer.
    #[error("what Windows lists for it has changed since the question was asked")]
    ListingChanged,
    /// This process is elevated, so winget was asked for the machine scope only, and removed
    /// nothing although the receipt does not say the application is for the computer.
    #[error(
        "this run has administrator permission, so winget was only asked to remove it for the whole computer, and it could not"
    )]
    NotRemovedForTheComputer,
    /// winget ran and matched no installed package.
    #[error("winget does not find it: it may have been removed since")]
    NotFoundByWinget,
}

impl RemovalBlocker {
    /// Every blocker, so that a test can prove each one has a message.
    ///
    /// This is a function and not a constant like `UnattendedObstacle::ALL`, because
    /// [`Self::ManagerNotSupported`] holds a `String`, which a constant array cannot build.
    /// The manager name here is a sample: the exhaustiveness is over the variants.
    #[must_use]
    pub fn all() -> [Self; 19] {
        [
            Self::NotInstalledByThisRun,
            Self::MethodNotRecorded,
            Self::PublishesNoQuietCommand,
            Self::PublishesNoMethod,
            Self::ManagerNotSupported {
                manager: "sample".to_owned(),
            },
            Self::NeedsElevation,
            Self::RegistryNotRead,
            Self::RegistrationNotFound,
            Self::RegistrationChanged,
            Self::WeakEvidence,
            Self::RegisteredForOneAccount,
            Self::ProgramNotAFullPath,
            Self::ProgramOutsideProtectedFolders,
            Self::IdentifierNotPlain,
            Self::RecordChanged,
            Self::OnlyTheFamilyMatches,
            Self::ListingChanged,
            Self::NotRemovedForTheComputer,
            Self::NotFoundByWinget,
        ]
    }
}

/// Reading what is installed on this computer.
///
/// The Windows implementation is in `winforge-detect`. Tests use their own, which is why
/// nothing above this trait knows about the registry.
pub trait Inventory {
    /// The error this inventory reports.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Decides whether one application is present.
    ///
    /// # Errors
    ///
    /// Returns an error only when the lookup itself could not be carried out. A rule that
    /// simply found nothing returns [`DetectionOutcome::Absent`], and a rule this
    /// implementation cannot evaluate returns [`DetectionOutcome::Unsupported`].
    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error>;

    /// Every package registered in the uninstall registry.
    ///
    /// # Errors
    ///
    /// Returns an error when the registry could not be read at all.
    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error>;

    /// Turns an error this inventory reported into the failure a plan and a report keep.
    ///
    /// Code that consumes an inventory generically only sees [`Self::Error`] as an opaque
    /// type, so it cannot tell one cause from another. An implementation that can type its
    /// own errors should override this and return the matching [`DetectionFailure`]
    /// variant, which both interfaces translate. The default flattens the error to the
    /// untyped [`DetectionFailure::Other`], keeping only its text.
    fn failure(error: &Self::Error) -> DetectionFailure {
        DetectionFailure::lookup_failed(error)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DetectionBlocker, DetectionFailure, DetectionObstacle, DetectionOutcome, DetectionRule,
        HiveScope, InstallScope, InstalledPackage, Inventory, RegistryPath, RegistryView,
        RemovalBlocker, UninstallMethod,
    };
    use crate::version::Version;

    /// An inventory that keeps the default `failure`.
    struct Untyped;

    impl Inventory for Untyped {
        type Error = std::io::Error;

        fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
            Ok(DetectionOutcome::Absent)
        }

        fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
            Ok(Vec::new())
        }
    }

    /// An inventory that types its own error by overriding `failure`.
    struct Typed;

    impl Inventory for Typed {
        type Error = std::io::Error;

        fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
            Ok(DetectionOutcome::Absent)
        }

        fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
            Ok(Vec::new())
        }

        fn failure(_error: &Self::Error) -> DetectionFailure {
            DetectionFailure::UnsupportedPlatform
        }
    }

    /// Reaches `failure` the way the consumers do: through the type parameter only.
    fn failure_through<I: Inventory>(error: &I::Error) -> DetectionFailure {
        I::failure(error)
    }

    #[test]
    fn an_inventory_that_does_not_override_failure_flattens_to_other() {
        let error = std::io::Error::other("the lookup broke");
        assert_eq!(
            failure_through::<Untyped>(&error),
            DetectionFailure::Other {
                detail: "the lookup broke".to_owned()
            }
        );
    }

    #[test]
    fn an_inventory_that_overrides_failure_gets_its_typed_variant_through() {
        let error = std::io::Error::other("the lookup broke");
        assert_eq!(
            failure_through::<Typed>(&error),
            DetectionFailure::UnsupportedPlatform
        );
    }

    #[test]
    fn an_unknown_tag_with_unknown_fields_reads_as_the_fallback_variant() {
        let future = r#"{"kind":"a_future_reason","detail":"x","extra":{"nested":[1,2]}}"#;
        assert_eq!(
            serde_json::from_str::<DetectionFailure>(future).unwrap(),
            DetectionFailure::Unknown
        );
        assert_eq!(
            serde_json::from_str::<DetectionBlocker>(future).unwrap(),
            DetectionBlocker::Unknown
        );
        assert_eq!(
            serde_json::from_str::<DetectionObstacle>(future).unwrap(),
            DetectionObstacle::Unknown
        );
    }

    #[test]
    fn a_known_detection_cause_still_round_trips_next_to_the_fallback() {
        let failure = DetectionFailure::PathUnreadable {
            path: r"C:\Vendor".to_owned(),
            detail: "access denied".to_owned(),
        };
        let json = serde_json::to_string(&failure).unwrap();
        assert_eq!(
            serde_json::from_str::<DetectionFailure>(&json).unwrap(),
            failure
        );

        let blocker = DetectionBlocker::Failed { failure };
        let json = serde_json::to_string(&blocker).unwrap();
        assert_eq!(
            serde_json::from_str::<DetectionBlocker>(&json).unwrap(),
            blocker
        );

        for obstacle in DetectionObstacle::ALL {
            let json = serde_json::to_string(&obstacle).unwrap();
            assert!(json.starts_with(r#"{"kind":""#), "{json}");
            assert_eq!(
                serde_json::from_str::<DetectionObstacle>(&json).unwrap(),
                obstacle
            );
        }
        assert!(!DetectionObstacle::ALL.contains(&DetectionObstacle::Unknown));
    }

    fn package(
        quiet: Option<&str>,
        plain: Option<&str>,
        product_code: Option<&str>,
    ) -> InstalledPackage {
        InstalledPackage {
            key: "Example".to_owned(),
            display_name: "Example".to_owned(),
            display_version: Some(Version::parse("1.2.3")),
            publisher: None,
            uninstall_string: plain.map(str::to_owned),
            quiet_uninstall_string: quiet.map(str::to_owned),
            msi_product_code: product_code.map(str::to_owned),
            upgrade_code: None,
            install_location: None,
            scope: InstallScope::Machine,
            view: RegistryView::Bits64,
        }
    }

    #[test]
    fn a_product_code_is_preferred_then_a_quiet_command() {
        let method = package(None, None, Some("{1234}")).uninstall_method();
        assert_eq!(
            method,
            UninstallMethod::WindowsInstaller {
                product_code: "{1234}".to_owned()
            }
        );
        assert!(method.is_unattended());

        let method =
            package(Some("unins000.exe /SILENT"), Some("unins000.exe"), None).uninstall_method();
        assert!(matches!(method, UninstallMethod::QuietCommand { .. }));
        assert!(method.is_unattended());
    }

    #[test]
    fn a_command_that_opens_a_window_is_handed_back_not_run() {
        let method = package(None, Some("C:\\App\\unins000.exe"), None).uninstall_method();
        assert_eq!(
            method,
            UninstallMethod::Manual {
                command: "C:\\App\\unins000.exe".to_owned()
            }
        );
        assert!(!method.is_unattended());
    }

    #[test]
    fn a_package_with_nothing_published_is_not_removable() {
        let method = package(None, None, None).uninstall_method();
        assert_eq!(method, UninstallMethod::None);
        assert!(!method.is_unattended());
    }

    #[test]
    fn an_unsupported_rule_never_reads_as_absent() {
        let rule = DetectionRule::Command {
            program: "tool".to_owned(),
            arguments: Vec::new(),
        };
        assert!(!rule.is_supported());
        assert_eq!(rule.obstacle(), Some(DetectionObstacle::Command));

        // A Store package rule is evaluated since 2026-12-08, so the rule itself has no
        // obstacle. The outcome keeps the typed reason for a run that could not read the
        // lists it needed, and that outcome still never reads as absent.
        let store = DetectionRule::StoreApp {
            family_name: "Microsoft.WindowsTerminal".to_owned(),
        };
        assert!(store.is_supported());
        assert_eq!(store.obstacle(), None);

        let outcome = DetectionOutcome::Unsupported {
            reason: DetectionObstacle::StoreApp,
        };
        assert!(!outcome.is_present());
        assert!(!outcome.is_conclusive());
        assert_eq!(
            outcome.blocker(),
            Some(DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::StoreApp
            })
        );
    }

    #[test]
    fn every_hive_scope_resolves_and_every_hive_is_reachable() {
        // A variant added to HiveScope fails this exhaustive match to compile until it has an arm.
        // That is all the compiler forces: it does not force an entry in ALL, and the length
        // literal below is hand-written, so a variant with an arm but no entry is silently never
        // exercised.
        for scope in HiveScope::ALL {
            match scope {
                HiveScope::LocalMachine
                | HiveScope::CurrentUser
                | HiveScope::ClassesRoot
                | HiveScope::MachineAndUser
                | HiveScope::Unknown => {}
            }
        }
        assert_eq!(HiveScope::ALL.len(), 4);
    }

    /// Covers the rule kinds that [`DetectionObstacle::ALL`] lists. The fallback rule is
    /// absent on purpose: `DetectionObstacle::ALL` excludes it and it is covered elsewhere.
    #[test]
    fn every_rule_kind_behind_detection_obstacle_all_has_exactly_one_obstacle() {
        let rules = [
            DetectionRule::Command {
                program: "tool".to_owned(),
                arguments: Vec::new(),
            },
            DetectionRule::StoreApp {
                family_name: "Vendor.App_1".to_owned(),
            },
            DetectionRule::WindowsFeature {
                feature: "Feature".to_owned(),
            },
        ];
        let obstacles: Vec<DetectionObstacle> =
            rules.iter().filter_map(DetectionRule::obstacle).collect();
        // The Store package rule has no static obstacle since 2026-12-08: it is evaluated, and
        // its obstacle is only ever the reason of a run that could not conclude.
        assert_eq!(obstacles.len(), rules.len() - 1);
        assert_eq!(rules[1].obstacle(), None);
        // A variant added to the enum fails this exhaustive match to compile until it has an arm.
        // That is all the compiler forces: it does not force an entry in ALL, so a variant with an
        // arm but no entry is silently never exercised. A rule kind missing from the mapping above
        // fails here.
        for obstacle in DetectionObstacle::ALL {
            match obstacle {
                DetectionObstacle::Command | DetectionObstacle::WindowsFeature => {
                    assert!(obstacles.contains(&obstacle));
                }
                DetectionObstacle::StoreApp => {
                    assert!(!obstacles.contains(&obstacle));
                }
                DetectionObstacle::Unknown => {
                    panic!("the fallback is not a rule kind and must not be in ALL")
                }
            }
        }
        assert!(!rules[0].is_supported());
    }

    /// The array covers the fallback too: a rule kind from a newer build is not supported and
    /// has an obstacle.
    #[test]
    fn a_rule_is_supported_exactly_when_it_has_no_obstacle_and_only_registry_file_and_store_are() {
        let rules = [
            DetectionRule::Registry {
                path: RegistryPath {
                    hive: HiveScope::LocalMachine,
                    path: "SOFTWARE\\Vendor\\App".to_owned(),
                    view: RegistryView::Both,
                },
                version_key: None,
            },
            DetectionRule::File {
                candidates: Vec::new(),
            },
            DetectionRule::Command {
                program: "tool".to_owned(),
                arguments: Vec::new(),
            },
            DetectionRule::StoreApp {
                family_name: "Vendor.App_1".to_owned(),
            },
            DetectionRule::WindowsFeature {
                feature: "Feature".to_owned(),
            },
            DetectionRule::Unknown,
        ];
        // A variant added to the enum fails this exhaustive match to compile until it has an arm.
        // That is all the compiler forces: it does not force a value in `rules`, so a variant with
        // an arm but no entry is silently never exercised. The length literal below is
        // hand-written, and a kind missing from the array is caught only by it.
        for rule in &rules {
            let expected_supported = match rule {
                DetectionRule::Registry { .. }
                | DetectionRule::File { .. }
                | DetectionRule::StoreApp { .. } => true,
                DetectionRule::Command { .. }
                | DetectionRule::WindowsFeature { .. }
                | DetectionRule::Unknown => false,
            };
            assert_eq!(rule.is_supported(), expected_supported, "{rule:?}");
            assert_eq!(rule.is_supported(), rule.obstacle().is_none(), "{rule:?}");
        }
        assert_eq!(rules.len(), 6);
    }

    fn failures() -> Vec<DetectionFailure> {
        vec![
            DetectionFailure::NoCandidate,
            DetectionFailure::TooManyWildcards {
                path: "A\\*\\*".to_owned(),
            },
            DetectionFailure::LeavesKnownFolder {
                path: "..\\x".to_owned(),
            },
            DetectionFailure::MissingEnvironment {
                variable: "ProgramFiles(x86)".to_owned(),
            },
            DetectionFailure::PathUnreadable {
                path: "C:\\x".to_owned(),
                detail: "access denied".to_owned(),
            },
            DetectionFailure::RegistryUnreadable {
                key: "HKLM\\SOFTWARE\\X".to_owned(),
                detail: "access denied".to_owned(),
            },
            DetectionFailure::Other {
                detail: "anything".to_owned(),
            },
        ]
    }

    #[test]
    fn the_typed_causes_round_trip_through_json() {
        for obstacle in DetectionObstacle::ALL {
            let outcome = DetectionOutcome::Unsupported { reason: obstacle };
            let text = serde_json::to_string(&outcome).unwrap();
            assert_eq!(
                serde_json::from_str::<DetectionOutcome>(&text).unwrap(),
                outcome
            );
            let blocker = DetectionBlocker::Unsupported { obstacle };
            let text = serde_json::to_string(&blocker).unwrap();
            assert_eq!(
                serde_json::from_str::<DetectionBlocker>(&text).unwrap(),
                blocker
            );
        }
        for failure in failures() {
            let outcome = DetectionOutcome::Failed {
                reason: failure.clone(),
            };
            let text = serde_json::to_string(&outcome).unwrap();
            assert_eq!(
                serde_json::from_str::<DetectionOutcome>(&text).unwrap(),
                outcome
            );
            let blocker = DetectionBlocker::Failed { failure };
            let text = serde_json::to_string(&blocker).unwrap();
            assert_eq!(
                serde_json::from_str::<DetectionBlocker>(&text).unwrap(),
                blocker
            );
        }
    }

    #[test]
    fn the_json_keeps_the_reason_field_and_names_causes_in_snake_case() {
        let outcome = DetectionOutcome::Unsupported {
            reason: DetectionObstacle::WindowsFeature,
        };
        let value = serde_json::to_value(&outcome).unwrap();
        assert_eq!(value["state"], "unsupported");
        assert_eq!(value["reason"]["kind"], "windows_feature");
    }

    #[test]
    fn a_failure_always_names_what_it_is_about_in_english_for_the_log() {
        for failure in failures() {
            let text = failure.to_string();
            assert!(!text.is_empty());
        }
        let text = DetectionFailure::TooManyWildcards {
            path: "A\\*\\*".to_owned(),
        }
        .to_string();
        assert!(text.contains("A\\*\\*"));
    }

    #[test]
    fn only_unsupported_and_failed_outcomes_have_a_blocker() {
        assert!(DetectionOutcome::Absent.blocker().is_none());
        assert!(
            DetectionOutcome::Present { version: None }
                .blocker()
                .is_none()
        );
        assert!(
            DetectionOutcome::Failed {
                reason: DetectionFailure::NoCandidate
            }
            .blocker()
            .is_some()
        );
    }

    #[test]
    fn a_registry_rule_is_supported_and_prints_with_its_hive() {
        let rule = DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::LocalMachine,
                path: "SOFTWARE\\Google\\Chrome\\BLBeacon".to_owned(),
                view: RegistryView::Both,
            },
            version_key: Some("Version".to_owned()),
        };
        assert!(rule.is_supported());
        if let DetectionRule::Registry { path, .. } = &rule {
            assert_eq!(path.to_string(), "HKLM\\SOFTWARE\\Google\\Chrome\\BLBeacon");
        }
    }

    fn file_rule(roots: &[super::PathRoot]) -> DetectionRule {
        DetectionRule::File {
            candidates: roots
                .iter()
                .map(|root| super::FileCandidate {
                    root: *root,
                    path: "Example\\example.exe".to_owned(),
                    read_version: true,
                })
                .collect(),
        }
    }

    fn registry_rule(hive: HiveScope) -> DetectionRule {
        DetectionRule::Registry {
            path: RegistryPath {
                hive,
                path: "Software\\Example".to_owned(),
                view: RegistryView::Both,
            },
            version_key: None,
        }
    }

    #[test]
    fn a_file_rule_under_the_user_profile_only_is_user_profile_only() {
        use super::PathRoot::{AppDataLocal, AppDataRoaming, UserProfile};
        assert!(super::looks_user_profile_only(&file_rule(&[AppDataLocal])));
        assert!(super::looks_user_profile_only(&file_rule(&[
            AppDataLocal,
            AppDataRoaming,
            UserProfile
        ])));
    }

    #[test]
    fn a_file_rule_that_mixes_roots_or_looks_elsewhere_is_not() {
        use super::PathRoot::{AppDataLocal, ProgramFiles, SystemDrive};
        assert!(!super::looks_user_profile_only(&file_rule(&[ProgramFiles])));
        assert!(!super::looks_user_profile_only(&file_rule(&[
            AppDataLocal,
            ProgramFiles
        ])));
        assert!(!super::looks_user_profile_only(&file_rule(&[SystemDrive])));
        assert!(!super::looks_user_profile_only(&file_rule(&[])));
    }

    #[test]
    fn a_registry_rule_is_user_profile_only_for_exactly_the_current_user() {
        assert!(super::looks_user_profile_only(&registry_rule(
            HiveScope::CurrentUser
        )));
        assert!(!super::looks_user_profile_only(&registry_rule(
            HiveScope::MachineAndUser
        )));
        assert!(!super::looks_user_profile_only(&registry_rule(
            HiveScope::LocalMachine
        )));
        assert!(!super::looks_user_profile_only(&registry_rule(
            HiveScope::ClassesRoot
        )));
    }

    #[test]
    fn rules_that_look_at_neither_a_path_nor_a_hive_are_not() {
        assert!(!super::looks_user_profile_only(&DetectionRule::Command {
            program: "example".to_owned(),
            arguments: Vec::new(),
        }));
        assert!(!super::looks_user_profile_only(&DetectionRule::StoreApp {
            family_name: "Example_1".to_owned(),
        }));
        assert!(!super::looks_user_profile_only(
            &DetectionRule::WindowsFeature {
                feature: "Example".to_owned(),
            }
        ));
    }

    /// The fallback rule answers `true`, unlike the kinds above. An unelevated upgrade of
    /// something machine-wide fails with a clear error, while an elevated upgrade of
    /// something user-only can install a second machine-wide copy, so a rule this build
    /// cannot read takes the unelevated side.
    #[test]
    fn the_fallback_rule_looks_user_profile_only_because_that_is_the_conservative_answer() {
        assert!(super::looks_user_profile_only(&DetectionRule::Unknown));
    }

    /// An unreadable hive scope takes the same conservative side as the fallback rule.
    #[test]
    fn a_registry_rule_with_an_unreadable_hive_looks_user_profile_only() {
        assert!(super::looks_user_profile_only(&registry_rule(
            HiveScope::Unknown
        )));
    }

    #[test]
    fn an_unknown_rule_kind_with_unknown_fields_reads_as_the_fallback_rule() {
        let future = r#"{"kind":"a_future_kind","detail":"x","extra":{"nested":[1,2]}}"#;
        let rule = serde_json::from_str::<DetectionRule>(future).unwrap();
        assert_eq!(rule, DetectionRule::Unknown);
        assert_eq!(rule.obstacle(), Some(DetectionObstacle::Unknown));
        assert!(!rule.is_supported());
        assert!(super::looks_user_profile_only(&rule));
    }

    #[test]
    fn a_known_detection_rule_still_round_trips_next_to_the_fallback() {
        let rule = DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::MachineAndUser,
                path: "SOFTWARE\\Vendor\\App".to_owned(),
                view: RegistryView::Both,
            },
            version_key: Some("Version".to_owned()),
        };
        let json = serde_json::to_string(&rule).unwrap();
        assert_eq!(serde_json::from_str::<DetectionRule>(&json).unwrap(), rule);
        let command = DetectionRule::Command {
            program: "tool".to_owned(),
            arguments: vec!["--version".to_owned()],
        };
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(
            serde_json::from_str::<DetectionRule>(&json).unwrap(),
            command
        );
    }

    #[test]
    fn an_unknown_hive_scope_reads_as_the_fallback_and_known_scopes_round_trip() {
        assert_eq!(
            serde_json::from_str::<HiveScope>(r#""a_future_scope""#).unwrap(),
            HiveScope::Unknown
        );
        for scope in HiveScope::ALL {
            let json = serde_json::to_string(&scope).unwrap();
            assert_eq!(serde_json::from_str::<HiveScope>(&json).unwrap(), scope);
        }
        assert!(!HiveScope::ALL.contains(&HiveScope::Unknown));
    }

    #[test]
    fn the_shipped_catalog_answers_true_for_discord_and_false_for_obsidian_and_seven_zip() {
        let catalog = crate::catalog::embedded::shipped_catalog().unwrap();
        let rule = |id: &str| {
            &catalog
                .application(&crate::ids::AppId::new(id).unwrap())
                .unwrap()
                .detection
        };
        // Obsidian answered true until 2026-12-08, when a Program Files candidate was added
        // after a machine-scope install was measured there; Discord, which has no machine
        // installer, takes its place as the shipped example of a user-profile-only rule.
        assert!(super::looks_user_profile_only(rule("discord")));
        assert!(!super::looks_user_profile_only(rule("obsidian")));
        assert!(!super::looks_user_profile_only(rule("7-zip")));
    }

    #[test]
    fn the_shipped_catalog_detects_seven_zip_by_file_and_names_its_executable() {
        // The 7-Zip MSI that winget installs registers under a version-encoded product
        // GUID, not under the key the .exe installer uses, so a registry rule reported
        // "not found" after a successful install (measured 2026-12-04).
        let catalog = crate::catalog::embedded::shipped_catalog().unwrap();
        let app = catalog
            .application(&crate::ids::AppId::new("7-zip").unwrap())
            .unwrap();
        let DetectionRule::File { candidates } = &app.detection else {
            panic!(
                "7-zip must be detected by a file rule, not {:?}",
                app.detection
            );
        };
        for root in [
            super::PathRoot::ProgramFiles,
            super::PathRoot::ProgramFilesX86,
        ] {
            assert!(
                candidates.iter().any(|candidate| {
                    candidate.root == root && candidate.path.eq_ignore_ascii_case(r"7-Zip\7z.exe")
                }),
                "7-zip must name its executable under {root:?}"
            );
        }
    }

    #[test]
    fn every_removal_blocker_has_a_message_and_is_listed() {
        for blocker in RemovalBlocker::all() {
            assert!(!blocker.to_string().is_empty(), "{blocker:?}");
            // A variant added to the enum fails this match to compile until it has an arm. That is
            // all the compiler forces: it does not force an entry in all(), and a variant with an
            // arm but no entry is silently never exercised. Keeping all() whole is a second step
            // the compiler does not hold.
            match blocker {
                RemovalBlocker::NotInstalledByThisRun
                | RemovalBlocker::MethodNotRecorded
                | RemovalBlocker::PublishesNoQuietCommand
                | RemovalBlocker::PublishesNoMethod
                | RemovalBlocker::ManagerNotSupported { .. }
                | RemovalBlocker::NeedsElevation
                | RemovalBlocker::RegistryNotRead
                | RemovalBlocker::RegistrationNotFound
                | RemovalBlocker::RegistrationChanged
                | RemovalBlocker::WeakEvidence
                | RemovalBlocker::RegisteredForOneAccount
                | RemovalBlocker::ProgramNotAFullPath
                | RemovalBlocker::ProgramOutsideProtectedFolders
                | RemovalBlocker::IdentifierNotPlain
                | RemovalBlocker::RecordChanged
                | RemovalBlocker::OnlyTheFamilyMatches
                | RemovalBlocker::ListingChanged
                | RemovalBlocker::NotRemovedForTheComputer
                | RemovalBlocker::NotFoundByWinget => {}
            }
        }
    }
}
