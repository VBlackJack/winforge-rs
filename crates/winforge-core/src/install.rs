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

//! How an installer is run unattended, and what its exit code means.
//!
//! Silent installation is a property of the installer family, not of the application: a
//! Windows Installer package takes /qn, an Inno Setup installer takes /VERYSILENT, an
//! `InstallShield` one takes neither and needs a recorded response file. The family
//! therefore belongs in the catalog, and an application whose family is unknown is
//! reported rather than probed. The PowerShell product tried five switches in turn when it
//! had no arguments, which launches an installer that treats an unknown switch as "show
//! the window" up to five times; this crate refuses instead.
//!
//! Three exit codes decide the shape of a run and are not failures:
//!
//! - 1618 means another Windows Installer transaction holds the `_MSIExecute` mutex. It
//!   why installations are serialised and only downloads run concurrently.
//! - 3010 means the work is done and a restart is pending. The plan carries on.
//! - 1641 means the installer has already started a restart. The plan must stop and save
//!   its resume state, or the remaining applications are lost with the session.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Windows Installer: the transaction succeeded.
pub const EXIT_SUCCESS: i32 = 0;
/// Windows Installer: the user cancelled.
pub const EXIT_USER_CANCELLED: i32 = 1602;
/// Windows Installer: a fatal error during installation.
pub const EXIT_FATAL_ERROR: i32 = 1603;
/// Windows Installer: another transaction is in progress.
pub const EXIT_ALREADY_RUNNING: i32 = 1618;
/// Windows Installer: another version of this product is already installed.
pub const EXIT_ANOTHER_VERSION: i32 = 1638;
/// Windows Installer: success, and the installer has started a restart.
pub const EXIT_REBOOT_INITIATED: i32 = 1641;
/// Windows Installer: success, and a restart is required to finish.
pub const EXIT_REBOOT_REQUIRED: i32 = 3010;

/// The family of installer an artifact belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallerFamily {
    /// A Windows Installer package, or a bootstrapper wrapping one.
    Msi,
    /// Inno Setup.
    InnoSetup,
    /// Nullsoft Scriptable Install System.
    Nsis,
    /// `InstallShield`. Needs a recorded response file, so it cannot be run unattended
    /// from the catalog alone.
    InstallShield,
    /// Squirrel, as used by Electron applications.
    Squirrel,
    /// An MSIX or `AppX` package, which is deployed rather than executed.
    Msix,
    /// A self-extracting archive that runs an inner installer.
    SelfExtracting,
    /// Handed to a package manager, which owns the silent arguments.
    PackageManaged,
    /// Either the catalog does not record a family, or a later build wrote a family this
    /// build cannot act on.
    ///
    /// `#[default]` is `Default`'s choice and has no effect on deserialisation;
    /// `#[serde(other)]` is what makes this variant the fallback for a family name this
    /// build does not know. The two cases cannot be told apart after parsing.
    #[default]
    #[serde(other)]
    Unknown,
}

impl InstallerFamily {
    /// The arguments this family takes to install without showing a window.
    ///
    /// Empty when the family has no such arguments, which is not the same as needing
    /// none: check [`InstallerFamily::can_run_unattended`] first.
    #[must_use]
    pub const fn default_silent_arguments(self) -> &'static [&'static str] {
        match self {
            // /qn no interface, /norestart so a package cannot restart the computer in
            // the middle of a plan.
            Self::Msi => &["/qn", "/norestart"],
            Self::InnoSetup => &["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"],
            Self::Nsis | Self::SelfExtracting => &["/S"],
            Self::Squirrel => &["--silent"],
            Self::InstallShield | Self::Msix | Self::PackageManaged | Self::Unknown => &[],
        }
    }

    /// Whether an artifact of this family can be installed without a window.
    #[must_use]
    pub const fn can_run_unattended(self) -> bool {
        match self {
            Self::Msi
            | Self::InnoSetup
            | Self::Nsis
            | Self::Squirrel
            | Self::SelfExtracting
            | Self::PackageManaged => true,
            // InstallShield needs a response file recorded with /r and replayed with
            // /s /f1; MSIX is deployed through the package manager API, not a process.
            Self::InstallShield | Self::Msix | Self::Unknown => false,
        }
    }

    /// Why this family cannot be installed without a window, when it cannot.
    ///
    /// A typed cause and not a sentence: the presentation layer owns the words.
    #[must_use]
    pub const fn unattended_obstacle(self) -> Option<UnattendedObstacle> {
        match self {
            Self::InstallShield => Some(UnattendedObstacle::ResponseFileRequired),
            Self::Msix => Some(UnattendedObstacle::DeployedByPackageManager),
            Self::Unknown => Some(UnattendedObstacle::FamilyNotRecorded),
            Self::Msi
            | Self::InnoSetup
            | Self::Nsis
            | Self::Squirrel
            | Self::SelfExtracting
            | Self::PackageManaged => None,
        }
    }

    /// Whether this family commonly re-launches itself and lets the process that was
    /// started finish immediately, so waiting on it proves nothing.
    #[must_use]
    pub const fn detaches(self) -> bool {
        matches!(self, Self::Squirrel | Self::Nsis | Self::SelfExtracting)
    }
}

/// Why an installer cannot be run without a window.
///
/// One variant per cause. The `Display` text is English, for logs and maintainers; what a
/// person reads is chosen by the presentation crates from the variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Error)]
#[serde(rename_all = "snake_case")]
pub enum UnattendedObstacle {
    /// `InstallShield` needs a response file recorded with `/r` and replayed with `/s /f1`.
    #[error("InstallShield needs a response file recorded with /r and replayed with /s /f1")]
    ResponseFileRequired,
    /// An MSIX package is deployed through the package manager, not run as a process.
    #[error("an MSIX package is deployed through the package manager, not run")]
    DeployedByPackageManager,
    /// There is no installer family this version can act on: the catalog does not record
    /// one, or it records one this version cannot read.
    #[error("there is no installer family this version can act on")]
    FamilyNotRecorded,
    /// The installer needs a window and no more precise cause is known.
    #[error("the installer cannot be run without a window")]
    NeedsWindow,
}

impl UnattendedObstacle {
    /// Every obstacle, so that a test can prove each one has a message.
    pub const ALL: [Self; 4] = [
        Self::ResponseFileRequired,
        Self::DeployedByPackageManager,
        Self::FamilyNotRecorded,
        Self::NeedsWindow,
    ];
}

/// How the catalog says an application is installed from a downloaded artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallSpec {
    /// The installer family, which decides the arguments and whether it can be silent.
    #[serde(default)]
    pub family: InstallerFamily,
    /// Arguments used instead of the family defaults, when the vendor needs its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
    /// Whether the installer writes outside the user profile and so needs elevation.
    #[serde(default = "default_true")]
    pub requires_elevation: bool,
    /// Whether the installer writes into the profile of whoever runs it. Such an
    /// installer must run unelevated, or it lands in the administrator profile instead
    /// of the one the person is using.
    #[serde(default)]
    pub per_user: bool,
    /// Exit codes this application treats as success although they are not 0, for an
    /// installer known to report one. Kept per application because it is a defect of
    /// that installer, not of its family.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_success_exit_codes: Vec<i32>,
}

const fn default_true() -> bool {
    true
}

impl Default for InstallSpec {
    fn default() -> Self {
        Self {
            family: InstallerFamily::Unknown,
            arguments: Vec::new(),
            requires_elevation: true,
            per_user: false,
            extra_success_exit_codes: Vec::new(),
        }
    }
}

impl InstallSpec {
    /// The arguments to run the installer with: the catalog ones when it states any,
    /// otherwise the family defaults.
    #[must_use]
    pub fn effective_arguments(&self) -> Vec<String> {
        if self.arguments.is_empty() {
            self.family
                .default_silent_arguments()
                .iter()
                .map(|argument| (*argument).to_owned())
                .collect()
        } else {
            self.arguments.clone()
        }
    }

    /// Whether this application can be installed without a window.
    #[must_use]
    pub fn can_run_unattended(&self) -> bool {
        // Arguments written in the catalog are the author saying they verified them, so
        // they answer for a family that has no defaults. `Unknown` is such a family, and it
        // also stands for a family a later version knows and has defaults for. A catalog
        // file from a later version that carries both an unknown family and explicit
        // `arguments` is therefore the one input where the fallback leads to action rather
        // than refusal: this is true here, so the artifact runs on arguments this version
        // cannot validate. `detaches()` answers `false` for `Unknown`, so a detaching
        // installer would be reported as not detected afterwards. That is a false negative
        // and never a false "installed", which is why it is acceptable.
        !self.arguments.is_empty() || self.family.can_run_unattended()
    }

    /// Why this installer cannot be run without a window, when it cannot.
    ///
    /// `None` exactly when [`InstallSpec::can_run_unattended`] is true, so a caller never
    /// has to invent a cause of its own.
    #[must_use]
    pub fn unattended_obstacle(&self) -> Option<UnattendedObstacle> {
        if self.can_run_unattended() {
            None
        } else {
            Some(
                self.family
                    .unattended_obstacle()
                    .unwrap_or(UnattendedObstacle::NeedsWindow),
            )
        }
    }
}

/// What an installer exit code says about the run.
///
/// It never says the application is installed: only detection answers that. This
/// classification exists to explain a failure and to decide whether the plan can
/// continue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitClass {
    /// The installer reported that it did its work.
    Reported,
    /// The work is done and a restart is pending. The plan continues.
    RebootRequired,
    /// The installer has started a restart. The plan must stop and save its state.
    RebootInitiated,
    /// Another Windows Installer transaction is in progress. Worth retrying, serially.
    AlreadyRunning,
    /// Somebody dismissed a window, so the run was not silent after all.
    UserCancelled,
    /// A different version of the product is already present.
    AnotherVersionPresent,
    /// winget found nothing applicable to do for an update. Only
    /// [`classify_winget_upgrade_exit_code`] gives this class. It is advisory: an update's
    /// verdict comes from comparing detection before and after.
    NoApplicableUpgrade,
    /// winget was asked to update a package it does not see as installed. Only
    /// [`classify_winget_upgrade_exit_code`] gives this class. The package winget was asked
    /// about is not the one this program believes is installed.
    NoInstalledPackage,
    /// Anything else.
    Failed,
    /// A class this version does not know, which only occurs when reading a file written by a
    /// later version. No classifier of this build gives it, and the string `"unknown"` is
    /// reserved by it.
    ///
    /// This enum may have a fallback when the enums that drive an action are strict, because a
    /// class read from a file explains a failure and never drives an action. Wherever a class is
    /// matched it stands beside [`ExitClass::Failed`]: never a success, never a started restart.
    #[serde(other)]
    Unknown,
}

impl ExitClass {
    /// Whether the plan may carry on to the next application.
    ///
    /// Only a started restart stops it. The two update classes are about one application
    /// and say nothing about the next one, so they let the plan go on.
    ///
    /// Exhaustive on purpose, with no catch-all: a new class has to be classified here.
    #[must_use]
    pub const fn plan_may_continue(self) -> bool {
        match self {
            Self::RebootInitiated => false,
            Self::Reported
            | Self::RebootRequired
            | Self::AlreadyRunning
            | Self::UserCancelled
            | Self::AnotherVersionPresent
            | Self::NoApplicableUpgrade
            | Self::NoInstalledPackage
            | Self::Failed
            | Self::Unknown => true,
        }
    }

    /// Whether running the same operation again could reasonably succeed.
    ///
    /// Only a busy installer is worth a retry. Running an update again does not change
    /// what winget finds applicable, nor what it sees as installed.
    #[must_use]
    pub const fn is_retryable(self) -> bool {
        matches!(self, Self::AlreadyRunning)
    }
}

/// Classifies the exit code of an installer that was run from a downloaded artifact.
#[must_use]
pub fn classify_exit_code(code: i32, spec: &InstallSpec) -> ExitClass {
    if code == EXIT_SUCCESS || spec.extra_success_exit_codes.contains(&code) {
        return ExitClass::Reported;
    }
    match code {
        EXIT_REBOOT_REQUIRED => ExitClass::RebootRequired,
        EXIT_REBOOT_INITIATED => ExitClass::RebootInitiated,
        EXIT_ALREADY_RUNNING => ExitClass::AlreadyRunning,
        EXIT_USER_CANCELLED => ExitClass::UserCancelled,
        EXIT_ANOTHER_VERSION => ExitClass::AnotherVersionPresent,
        _ => ExitClass::Failed,
    }
}

/// winget: the package is already installed and no newer version applies.
pub const WINGET_NO_APPLICABLE_UPGRADE: i32 = -1_978_335_189;
/// winget: `upgrade` was asked about a package that is not installed.
///
/// Measured on the development machine on 2026-12-04, not guessed: running
/// `winget upgrade --id XnSoft.XnViewMP --exact --silent` for a package that `winget list`
/// had just confirmed was not installed returned this value (0x8A150014).
///
/// `winget search --id <id> --exact` answers the same code when nothing matches, which is the
/// ordinary answer for a Store-sourced identifier on the community source (measured on
/// 2026-12-04).
pub const WINGET_NO_INSTALLED_PACKAGE: i32 = -1_978_335_212;
/// winget: not supported on this system (0x8A150113). winget 1.11.510 returned it when asked to
/// remove an MSIX package for the whole computer (measured on 2026-12-22), and 1.30.320 still
/// does before Windows build 26100 (read in its source).
pub const WINGET_SYSTEM_NOT_SUPPORTED: i32 = -1_978_334_957;
/// winget: access denied (0x80070005). winget 1.30.320 returned it when asked to remove an MSIX
/// package for the whole computer (measured on 2026-12-22).
pub const WINGET_ACCESS_DENIED: i32 = -2_147_024_891;
/// winget: no installer applies to this computer.
pub const WINGET_NO_APPLICABLE_INSTALLER: i32 = -1_978_335_215;
/// winget: the installer asked for a restart.
pub const WINGET_REBOOT_REQUIRED_TO_FINISH: i32 = -1_978_334_956;

/// Classifies the exit code of the winget command.
///
/// winget returns HRESULT values, which arrive as negative 32-bit integers. The three
/// named here are the ones a plan has to act on; everything else is a failure whose
/// detail belongs in the receipt.
#[must_use]
pub const fn classify_winget_exit_code(code: i32) -> ExitClass {
    match code {
        // Already at the newest version means nothing was installed and nothing is wrong.
        EXIT_SUCCESS | WINGET_NO_APPLICABLE_UPGRADE => ExitClass::Reported,
        WINGET_REBOOT_REQUIRED_TO_FINISH | EXIT_REBOOT_REQUIRED => ExitClass::RebootRequired,
        EXIT_REBOOT_INITIATED => ExitClass::RebootInitiated,
        EXIT_ALREADY_RUNNING => ExitClass::AlreadyRunning,
        _ => ExitClass::Failed,
    }
}

/// Classifies the exit code of `winget upgrade`.
///
/// This is a second function on purpose, and [`classify_winget_exit_code`] is left exactly as
/// it was: changing it would regress the install path, where a `winget install` of an
/// already-current package is rightly a success.
///
/// For an update, [`WINGET_NO_APPLICABLE_UPGRADE`] is not a success. It is its own class,
/// meaning winget found nothing applicable to do. [`WINGET_NO_INSTALLED_PACKAGE`] is its own
/// class too, because it is a distinct and actionable fact. Reboot and already-running keep
/// the classes they have for an install.
///
/// Neither new class is a verdict: the executor decides an update by comparing detection
/// before and after, and treats the exit code as advisory.
#[must_use]
pub const fn classify_winget_upgrade_exit_code(code: i32) -> ExitClass {
    match code {
        EXIT_SUCCESS => ExitClass::Reported,
        WINGET_NO_APPLICABLE_UPGRADE => ExitClass::NoApplicableUpgrade,
        WINGET_NO_INSTALLED_PACKAGE => ExitClass::NoInstalledPackage,
        WINGET_REBOOT_REQUIRED_TO_FINISH | EXIT_REBOOT_REQUIRED => ExitClass::RebootRequired,
        EXIT_REBOOT_INITIATED => ExitClass::RebootInitiated,
        EXIT_ALREADY_RUNNING => ExitClass::AlreadyRunning,
        _ => ExitClass::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EXIT_ALREADY_RUNNING, EXIT_REBOOT_INITIATED, EXIT_REBOOT_REQUIRED, ExitClass, InstallSpec,
        InstallerFamily, UnattendedObstacle, classify_exit_code, classify_winget_exit_code,
    };

    const KNOWN_FAMILIES: [InstallerFamily; 9] = [
        InstallerFamily::Msi,
        InstallerFamily::InnoSetup,
        InstallerFamily::Nsis,
        InstallerFamily::InstallShield,
        InstallerFamily::Squirrel,
        InstallerFamily::Msix,
        InstallerFamily::SelfExtracting,
        InstallerFamily::PackageManaged,
        InstallerFamily::Unknown,
    ];

    #[test]
    fn an_unknown_installer_family_reads_as_the_fallback_variant() {
        let family: InstallerFamily = serde_json::from_str(r#""a_future_family""#).unwrap();
        assert_eq!(family, InstallerFamily::Unknown);
        assert!(!family.can_run_unattended());
        assert_eq!(
            family.unattended_obstacle(),
            Some(UnattendedObstacle::FamilyNotRecorded)
        );
        assert!(!family.detaches());
    }

    #[test]
    fn a_known_installer_family_still_round_trips_next_to_the_fallback() {
        for family in KNOWN_FAMILIES {
            let json = serde_json::to_string(&family).unwrap();
            assert_eq!(
                serde_json::from_str::<InstallerFamily>(&json).unwrap(),
                family
            );
        }
    }

    /// A family this build wrote as `unknown` and a family a later build wrote are
    /// indistinguishable once parsed: both are `InstallerFamily::Unknown`. Nothing after
    /// parsing can tell "the catalog records no family" from "the catalog records one this
    /// build cannot read", which is why the obstacle names neither.
    #[test]
    fn a_family_written_as_unknown_and_a_later_builds_family_are_indistinguishable() {
        let written_here: InstallerFamily = serde_json::from_str(r#""unknown""#).unwrap();
        let written_later: InstallerFamily = serde_json::from_str(r#""a_future_family""#).unwrap();
        assert_eq!(written_here, written_later);
        assert_eq!(
            written_here.unattended_obstacle(),
            written_later.unattended_obstacle()
        );
    }

    fn spec(family: InstallerFamily) -> InstallSpec {
        InstallSpec {
            family,
            ..InstallSpec::default()
        }
    }

    #[test]
    fn a_started_restart_stops_the_plan_and_a_pending_one_does_not() {
        let spec = spec(InstallerFamily::Msi);
        let initiated = classify_exit_code(EXIT_REBOOT_INITIATED, &spec);
        let required = classify_exit_code(EXIT_REBOOT_REQUIRED, &spec);
        assert_eq!(initiated, ExitClass::RebootInitiated);
        assert!(!initiated.plan_may_continue());
        assert_eq!(required, ExitClass::RebootRequired);
        assert!(required.plan_may_continue());
    }

    #[test]
    fn a_held_installer_mutex_is_retryable() {
        let class = classify_exit_code(EXIT_ALREADY_RUNNING, &spec(InstallerFamily::Msi));
        assert_eq!(class, ExitClass::AlreadyRunning);
        assert!(class.is_retryable());
        assert!(class.plan_may_continue());
    }

    #[test]
    fn an_installer_known_to_lie_can_declare_its_own_success_code() {
        // The shipped catalog records Recuva returning STATUS_STACK_BUFFER_OVERRUN on an
        // installation that completed.
        let recuva = InstallSpec {
            family: InstallerFamily::Nsis,
            extra_success_exit_codes: vec![-1_073_740_791],
            ..InstallSpec::default()
        };
        assert_eq!(
            classify_exit_code(-1_073_740_791, &recuva),
            ExitClass::Reported
        );
        assert_eq!(
            classify_exit_code(-1_073_740_791, &spec(InstallerFamily::Nsis)),
            ExitClass::Failed
        );
    }

    #[test]
    fn winget_being_already_up_to_date_is_not_a_failure() {
        assert_eq!(
            classify_winget_exit_code(-1_978_335_189),
            ExitClass::Reported
        );
        assert_eq!(classify_winget_exit_code(-1), ExitClass::Failed);
    }

    #[test]
    fn an_upgrade_with_nothing_applicable_is_its_own_class_and_not_a_success() {
        use super::{WINGET_NO_APPLICABLE_UPGRADE, classify_winget_upgrade_exit_code};
        assert_eq!(
            classify_winget_upgrade_exit_code(WINGET_NO_APPLICABLE_UPGRADE),
            ExitClass::NoApplicableUpgrade
        );
        // The install classification is untouched.
        assert_eq!(
            classify_winget_exit_code(WINGET_NO_APPLICABLE_UPGRADE),
            ExitClass::Reported
        );
    }

    #[test]
    fn an_upgrade_of_a_package_winget_does_not_see_installed_is_its_own_class() {
        use super::{WINGET_NO_INSTALLED_PACKAGE, classify_winget_upgrade_exit_code};
        assert_eq!(WINGET_NO_INSTALLED_PACKAGE, -1_978_335_212);
        assert_eq!(
            classify_winget_upgrade_exit_code(WINGET_NO_INSTALLED_PACKAGE),
            ExitClass::NoInstalledPackage
        );
        assert_eq!(
            classify_winget_exit_code(WINGET_NO_INSTALLED_PACKAGE),
            ExitClass::Failed
        );
    }

    #[test]
    fn an_upgrade_keeps_the_install_classes_for_success_reboot_and_already_running() {
        use super::{WINGET_REBOOT_REQUIRED_TO_FINISH, classify_winget_upgrade_exit_code};
        assert_eq!(classify_winget_upgrade_exit_code(0), ExitClass::Reported);
        assert_eq!(
            classify_winget_upgrade_exit_code(WINGET_REBOOT_REQUIRED_TO_FINISH),
            ExitClass::RebootRequired
        );
        assert_eq!(
            classify_winget_upgrade_exit_code(EXIT_REBOOT_REQUIRED),
            ExitClass::RebootRequired
        );
        assert_eq!(
            classify_winget_upgrade_exit_code(EXIT_REBOOT_INITIATED),
            ExitClass::RebootInitiated
        );
        assert_eq!(
            classify_winget_upgrade_exit_code(EXIT_ALREADY_RUNNING),
            ExitClass::AlreadyRunning
        );
        assert_eq!(classify_winget_upgrade_exit_code(-1), ExitClass::Failed);
    }

    #[test]
    fn families_without_silent_arguments_are_refused_rather_than_probed() {
        assert!(!spec(InstallerFamily::InstallShield).can_run_unattended());
        assert!(!spec(InstallerFamily::Unknown).can_run_unattended());
        assert_eq!(
            spec(InstallerFamily::InstallShield).unattended_obstacle(),
            Some(UnattendedObstacle::ResponseFileRequired)
        );
        assert_eq!(
            spec(InstallerFamily::Msix).unattended_obstacle(),
            Some(UnattendedObstacle::DeployedByPackageManager)
        );
        assert_eq!(
            spec(InstallerFamily::Unknown).unattended_obstacle(),
            Some(UnattendedObstacle::FamilyNotRecorded)
        );
        assert_eq!(spec(InstallerFamily::Msi).unattended_obstacle(), None);
    }

    #[test]
    fn an_obstacle_exists_exactly_when_the_installer_cannot_run_silently() {
        for family in [
            InstallerFamily::Msi,
            InstallerFamily::InnoSetup,
            InstallerFamily::Nsis,
            InstallerFamily::Squirrel,
            InstallerFamily::SelfExtracting,
            InstallerFamily::InstallShield,
            InstallerFamily::Msix,
            InstallerFamily::PackageManaged,
            InstallerFamily::Unknown,
        ] {
            let spec = spec(family);
            assert_eq!(
                spec.unattended_obstacle().is_none(),
                spec.can_run_unattended(),
                "{family:?}"
            );
            assert_eq!(
                family.unattended_obstacle().is_none(),
                family.can_run_unattended(),
                "{family:?}"
            );
        }
    }

    #[test]
    fn every_unattended_obstacle_round_trips_and_is_listed() {
        for obstacle in UnattendedObstacle::ALL {
            let text = serde_json::to_string(&obstacle).unwrap();
            assert_eq!(
                serde_json::from_str::<UnattendedObstacle>(&text).unwrap(),
                obstacle
            );
            assert!(!obstacle.to_string().is_empty());
            // A variant added to the enum fails this match to compile until it has an arm. That is
            // all the compiler forces: it does not force an entry in ALL, and a variant with an arm
            // but no entry is silently never exercised. Keeping ALL whole is a second step the
            // compiler does not hold.
            match obstacle {
                UnattendedObstacle::ResponseFileRequired
                | UnattendedObstacle::DeployedByPackageManager
                | UnattendedObstacle::FamilyNotRecorded
                | UnattendedObstacle::NeedsWindow => {}
            }
        }
        assert_eq!(
            serde_json::to_value(UnattendedObstacle::ResponseFileRequired).unwrap(),
            "response_file_required"
        );
    }

    #[test]
    fn verified_catalog_arguments_answer_for_an_unknown_family() {
        let spec = InstallSpec {
            family: InstallerFamily::Unknown,
            arguments: vec!["--headless".to_owned()],
            ..InstallSpec::default()
        };
        assert!(spec.can_run_unattended());
        assert_eq!(spec.effective_arguments(), ["--headless"]);
    }

    #[test]
    fn an_msi_never_restarts_the_computer_by_itself() {
        assert!(
            InstallerFamily::Msi
                .default_silent_arguments()
                .contains(&"/norestart")
        );
    }
}
