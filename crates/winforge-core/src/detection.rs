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
//! the catalog describes it. The shipped catalog detects 143 of its applications by a
//! file, 21 by a registry key, 16 by running a command, 13 as a Store package and 2 as a
//! Windows optional feature. The last three need a subsystem of their own, so they parse
//! and report [`DetectionOutcome::Unsupported`] rather than silently answering "absent",
//! which would make the engine install something that is already there.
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

use std::fmt;

use serde::{Deserialize, Serialize};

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
    /// The hive the key is in.
    pub hive: Hive,
    /// The key path inside the hive, with backslashes and no hive prefix.
    pub path: String,
    /// Which view to look through.
    #[serde(default)]
    pub view: RegistryView,
}

impl fmt::Display for RegistryPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hive = match self.hive {
            Hive::LocalMachine => "HKLM",
            Hive::CurrentUser => "HKCU",
            Hive::ClassesRoot => "HKCR",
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
    /// A command runs and its output names the version. Parsed but not evaluated yet:
    /// running a command is a side effect that the inventory trait cannot mock away, so
    /// it needs a design of its own.
    Command {
        /// The program to run.
        program: String,
        /// The arguments it is given.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<String>,
    },
    /// An MSIX or `AppX` package is registered for this user. Parsed but not evaluated yet:
    /// it needs the package manager API.
    StoreApp {
        /// The package family name.
        family_name: String,
    },
    /// A Windows optional feature is enabled. Parsed but not evaluated yet: it needs
    /// DISM.
    WindowsFeature {
        /// The feature name.
        feature: String,
    },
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
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        matches!(self, Self::Registry { .. } | Self::File { .. })
    }

    /// Why this rule cannot be evaluated today, in English, for a report.
    #[must_use]
    pub const fn obstacle(&self) -> Option<&'static str> {
        match self {
            Self::Registry { .. } | Self::File { .. } => None,
            Self::Command { .. } => Some(
                "detection by running a command is not implemented; it needs a design that \
                      keeps process execution out of the inventory trait",
            ),
            Self::StoreApp { .. } => Some(
                "detection of a Store package is not implemented; it needs the package \
                      manager API",
            ),
            Self::WindowsFeature { .. } => {
                Some("detection of a Windows optional feature is not implemented; it needs DISM")
            }
        }
    }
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
        /// What is missing, in English.
        reason: String,
    },
    /// Looking failed, for example because a key could not be read.
    Failed {
        /// What went wrong, in English.
        reason: String,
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
        matches!(
            self,
            Self::WindowsInstaller { .. } | Self::QuietCommand { .. } | Self::PackageManager { .. }
        )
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
}

#[cfg(test)]
mod tests {
    use super::{
        DetectionOutcome, DetectionRule, Hive, InstallScope, InstalledPackage, RegistryPath,
        RegistryView, UninstallMethod,
    };
    use crate::version::Version;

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
        let rule = DetectionRule::StoreApp {
            family_name: "Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_owned(),
        };
        assert!(!rule.is_supported());
        assert!(rule.obstacle().is_some());

        let outcome = DetectionOutcome::Unsupported {
            reason: rule.obstacle().unwrap_or_default().to_owned(),
        };
        assert!(!outcome.is_present());
        assert!(!outcome.is_conclusive());
    }

    #[test]
    fn a_registry_rule_is_supported_and_prints_with_its_hive() {
        let rule = DetectionRule::Registry {
            path: RegistryPath {
                hive: Hive::LocalMachine,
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
}
