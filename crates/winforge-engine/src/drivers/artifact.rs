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

//! Installation from a downloaded vendor installer.
//!
//! The file is run with the arguments the catalog gives, or the ones its installer family
//! takes. When the family cannot be silent the driver refuses before running anything:
//! the product being replaced tried five switches in turn, and an installer that does not
//! know a switch opens its window up to five times.

use std::io::Read;
use std::path::Path;

use winforge_core::install::{InstallSpec, UnattendedObstacle, classify_exit_code};
use winforge_core::plan::WhatRan;
use winforge_core::source::SourceKind;

use super::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use crate::error::{EngineError, Result};
use crate::runner::{ProcessSpec, run_process};

const MSIEXEC: &str = "msiexec.exe";
const MSI_EXTENSION: &str = "msi";
/// The property that asks Windows Installer for a machine-wide installation.
const ALL_USERS_PROPERTY: &str = "ALLUSERS=1";
/// The property name with its equals sign, to recognize a catalog argument that sets it.
const ALL_USERS_NAME: &str = "ALLUSERS=";
const OLE_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Runs a downloaded installer.
#[derive(Debug, Clone, Copy, Default)]
pub struct ArtifactDriver;

impl ArtifactDriver {
    /// An artifact driver.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The program and arguments that install `artifact`.
    ///
    /// An `.msi` is never executed: it is handed to `msiexec /i`, with the catalog
    /// arguments when it gives any and `/qn /norestart` otherwise. `ALLUSERS=1` is
    /// appended last for a machine-wide application, unless the arguments already set
    /// that property: catalog arguments replace the defaults, so only the driver can
    /// guarantee it. A per-user application never gets it: `ALLUSERS=1` needs elevation,
    /// and a per-user operation runs unelevated by design. A package may still reset it
    /// (custom action, launch condition) or keep per-user folders that resolve to the
    /// elevating account's profile, so detection after the
    /// run stays the judge.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::CannotRunUnattended`] when the installer cannot be run
    /// without a window.
    pub fn command_for(
        request: &InstallRequest<'_>,
        artifact: &Path,
    ) -> Result<(String, Vec<String>)> {
        let spec = &request.application.install;
        if !spec.can_run_unattended() {
            return Err(EngineError::CannotRunUnattended {
                app_id: request.application.id.clone(),
                obstacle: spec
                    .unattended_obstacle()
                    .unwrap_or(UnattendedObstacle::NeedsWindow),
            });
        }
        if is_windows_installer_package(artifact) {
            let mut arguments = vec!["/i".to_owned(), artifact.display().to_string()];
            if spec.arguments.is_empty() {
                arguments.extend(["/qn".to_owned(), "/norestart".to_owned()]);
            } else {
                arguments.extend(spec.arguments.iter().cloned());
            }
            if !spec.per_user && !arguments.iter().any(|argument| names_all_users(argument)) {
                arguments.push(ALL_USERS_PROPERTY.to_owned());
            }
            return Ok((MSIEXEC.to_owned(), arguments));
        }
        Ok((artifact.display().to_string(), spec.effective_arguments()))
    }
}

/// Whether `argument` is an `ALLUSERS=` property assignment, whatever its case.
fn names_all_users(argument: &str) -> bool {
    let argument = argument.trim_start();
    argument
        .get(..ALL_USERS_NAME.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(ALL_USERS_NAME))
}

/// Whether `path` is a Windows Installer package: by its extension, or by the OLE
/// signature a download without an extension still has.
fn is_windows_installer_package(path: &Path) -> bool {
    let by_extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(MSI_EXTENSION));
    if by_extension {
        return true;
    }
    let mut head = [0_u8; OLE_SIGNATURE.len()];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok_and(|()| head == OLE_SIGNATURE)
}

impl InstallDriver for ArtifactDriver {
    fn handles(&self, source: SourceKind) -> bool {
        source == SourceKind::Direct
    }

    fn install(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        let artifact = request
            .artifact
            .ok_or_else(|| EngineError::MissingArtifact(request.operation.app_id.clone()))?;
        let (program, arguments) = Self::command_for(request, artifact)?;
        let mut spec = ProcessSpec::new(program.clone(), arguments, request.timeout);
        spec.log_path = request.log_path.map(Path::to_path_buf);
        let result = run_process(&spec)?;
        let install: &InstallSpec = &request.application.install;
        let class = classify_exit_code(result.exit_code, install);
        let what_ran = if program == MSIEXEC {
            WhatRan::Msiexec
        } else {
            WhatRan::DownloadedInstaller
        };
        Ok(DriverReport::from_exit(what_ran, result.exit_code, class))
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> Result<DriverReport> {
        // A downloaded installer has no package manager to hand a removal back to. The
        // removal of such an application goes through its registered uninstall method.
        Err(EngineError::NoDriver {
            source_kind: SourceKind::Direct,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use winforge_core::app::Application;
    use winforge_core::detection::{DetectionRule, FileCandidate, PathRoot};
    use winforge_core::ids::{AppId, Category, Priority};
    use winforge_core::install::{InstallSpec, InstallerFamily};
    use winforge_core::plan::{Operation, OperationReason};
    use winforge_core::source::SourceKind;

    use super::ArtifactDriver;
    use crate::drivers::InstallRequest;
    use crate::error::EngineError;

    fn application(family: InstallerFamily, arguments: &[&str]) -> Application {
        Application {
            format: None,
            id: AppId::new("tool").unwrap(),
            name: "Tool".to_owned(),
            category: Category::new("utility").unwrap(),
            description: "A tool.".to_owned(),
            homepage: None,
            sources: Vec::new(),
            detection: DetectionRule::File {
                candidates: vec![FileCandidate {
                    root: PathRoot::ProgramFiles,
                    path: "Tool\\tool.exe".to_owned(),
                    read_version: false,
                }],
            },
            install: InstallSpec {
                family,
                arguments: arguments.iter().map(|value| (*value).to_owned()).collect(),
                ..InstallSpec::default()
            },
            priority: Priority::new(50).unwrap(),
            default_required: false,
            tags: Vec::new(),
            dependencies: Vec::new(),
            environment_restrictions: Vec::new(),
            known_issues: Vec::new(),
            maintainer_notes: Vec::new(),
            preferred_update_source: None,
            last_verified: None,
            verified: false,
        }
    }

    fn operation() -> Operation {
        Operation {
            app_id: AppId::new("tool").unwrap(),
            app_name: "Tool".to_owned(),
            kind: winforge_core::plan::OperationKind::Install,
            offered: None,
            source: SourceKind::Direct,
            source_identifier: "https://example.com/tool.exe".to_owned(),
            priority: Priority::new(50).unwrap(),
            requires_elevation: true,
            per_user: false,
            reason: OperationReason::Requested,
        }
    }

    fn command(
        application: &Application,
        artifact: &str,
    ) -> Result<(String, Vec<String>), EngineError> {
        let operation = operation();
        let request = InstallRequest {
            operation: &operation,
            application,
            artifact: Some(Path::new(artifact)),
            log_path: None,
            timeout: Duration::from_secs(1),
        };
        ArtifactDriver::command_for(&request, Path::new(artifact))
    }

    #[test]
    fn an_msi_goes_through_msiexec_and_never_runs_directly() {
        let (program, arguments) = command(
            &application(InstallerFamily::Msi, &[]),
            "C:\\work\\tool.msi",
        )
        .unwrap();
        assert_eq!(program, "msiexec.exe");
        assert_eq!(
            arguments,
            [
                "/i",
                "C:\\work\\tool.msi",
                "/qn",
                "/norestart",
                "ALLUSERS=1"
            ]
        );
    }

    #[test]
    fn an_msi_with_catalog_arguments_is_still_asked_for_all_users() {
        let (_, arguments) = command(
            &application(InstallerFamily::Msi, &["/quiet", "INSTALLDIR=C:\\Tool"]),
            "C:\\work\\tool.msi",
        )
        .unwrap();
        assert_eq!(
            arguments,
            [
                "/i",
                "C:\\work\\tool.msi",
                "/quiet",
                "INSTALLDIR=C:\\Tool",
                "ALLUSERS=1"
            ]
        );
    }

    #[test]
    fn a_per_user_msi_with_no_arguments_does_not_get_allusers() {
        let mut app = application(InstallerFamily::Msi, &[]);
        app.install.per_user = true;
        let (_, arguments) = command(&app, r"C:\work\tool.msi").unwrap();
        assert_eq!(arguments, ["/i", r"C:\work\tool.msi", "/qn", "/norestart"]);
    }

    #[test]
    fn a_per_user_msi_keeps_its_catalog_arguments_untouched() {
        let mut app = application(InstallerFamily::Msi, &["/quiet", r"INSTALLDIR=C:\Tool"]);
        app.install.per_user = true;
        let (_, arguments) = command(&app, r"C:\work\tool.msi").unwrap();
        assert_eq!(
            arguments,
            ["/i", r"C:\work\tool.msi", "/quiet", r"INSTALLDIR=C:\Tool"]
        );
    }

    #[test]
    fn an_msi_that_already_sets_allusers_does_not_get_a_second_one() {
        let (_, arguments) = command(
            &application(InstallerFamily::Msi, &["/qn", "allusers=2"]),
            "C:\\work\\tool.msi",
        )
        .unwrap();
        assert_eq!(arguments, ["/i", "C:\\work\\tool.msi", "/qn", "allusers=2"]);
    }

    #[test]
    fn an_msi_with_an_empty_allusers_does_not_get_a_second_one() {
        let (_, arguments) = command(
            &application(InstallerFamily::Msi, &["/qn", "ALLUSERS=\"\""]),
            "tool.msi",
        )
        .unwrap();
        assert_eq!(arguments, ["/i", "tool.msi", "/qn", "ALLUSERS=\"\""]);
    }

    #[test]
    fn an_msi_with_a_quoted_allusers_does_not_get_a_second_one() {
        let (_, arguments) = command(
            &application(InstallerFamily::Msi, &["/qn", "ALLUSERS=\"1\""]),
            "tool.msi",
        )
        .unwrap();
        assert_eq!(arguments, ["/i", "tool.msi", "/qn", "ALLUSERS=\"1\""]);
    }

    #[test]
    fn an_executable_never_gets_allusers() {
        let (_, arguments) = command(
            &application(InstallerFamily::Nsis, &["/S"]),
            "C:\\work\\setup.exe",
        )
        .unwrap();
        assert!(
            !arguments
                .iter()
                .any(|argument| super::names_all_users(argument))
        );
        let (_, defaults) = command(
            &application(InstallerFamily::InnoSetup, &[]),
            "C:\\work\\setup.exe",
        )
        .unwrap();
        assert!(
            !defaults
                .iter()
                .any(|argument| super::names_all_users(argument))
        );
    }

    #[test]
    fn an_executable_takes_the_arguments_of_its_family() {
        let (program, arguments) = command(
            &application(InstallerFamily::InnoSetup, &[]),
            "C:\\work\\setup.exe",
        )
        .unwrap();
        assert_eq!(program, "C:\\work\\setup.exe");
        assert_eq!(
            arguments,
            ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
        );
    }

    #[test]
    fn catalog_arguments_replace_the_family_ones() {
        let (_, arguments) = command(
            &application(InstallerFamily::Nsis, &["/S", "/D=C:\\Tool"]),
            "setup.exe",
        )
        .unwrap();
        assert_eq!(arguments, ["/S", "/D=C:\\Tool"]);
    }

    #[test]
    fn an_installer_that_needs_a_window_is_refused_before_anything_runs() {
        let error = command(
            &application(InstallerFamily::InstallShield, &[]),
            "setup.exe",
        )
        .unwrap_err();
        assert!(matches!(error, EngineError::CannotRunUnattended { .. }));
        assert!(error.to_string().contains("InstallShield"));
    }
}
