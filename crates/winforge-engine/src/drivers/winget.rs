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

//! Installation through the Windows Package Manager.
//!
//! winget owns the silent arguments of every package it knows, so the catalog gives only
//! an identifier. Bootstrapping winget on a computer that lacks it is a later lot: when it
//! is missing, an operation fails with a message that says so.

use std::time::Duration;

use winforge_core::install::{
    ExitClass, classify_winget_exit_code, classify_winget_upgrade_exit_code,
};
use winforge_core::plan::WhatRan;
use winforge_core::source::SourceKind;

use super::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use crate::error::{EngineError, RequiredTool, Result};
use crate::runner::{ProcessSpec, run_process, run_tool};

const PROGRAM: &str = "winget.exe";
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const STORE_SOURCE: &str = "msstore";

/// Runs `winget.exe`, for the winget source or for the Store source through it.
#[derive(Debug, Clone, Copy)]
pub struct WingetDriver {
    kind: SourceKind,
}

impl WingetDriver {
    /// A driver for [`SourceKind::Winget`] or [`SourceKind::Store`]. Any other kind gives
    /// a driver that handles nothing.
    #[must_use]
    pub const fn new(kind: SourceKind) -> Self {
        Self { kind }
    }

    /// The arguments of `winget install` for one package.
    ///
    /// A per-user package is installed with `--scope user` and the others with
    /// `--scope machine`. The Store source takes no scope, because a Store package is
    /// always per user.
    #[must_use]
    pub fn install_arguments(&self, identifier: &str, per_user: bool) -> Vec<String> {
        let mut arguments = to_strings(&[
            "install",
            "--id",
            identifier,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ]);
        if self.kind == SourceKind::Store {
            arguments.extend(to_strings(&["--source", STORE_SOURCE]));
        } else {
            arguments.extend(to_strings(&[
                "--scope",
                if per_user { "user" } else { "machine" },
            ]));
        }
        arguments
    }

    /// The arguments of `winget upgrade` for one package.
    ///
    /// Each flag that is absent is absent on purpose, and a later reader should not add it
    /// back for symmetry with [`WingetDriver::install_arguments`]:
    ///
    /// - No `--scope`: on `upgrade` it filters which installed package is matched, not which
    ///   installer runs, and no catalog entry (34 until 2026-12-09, then 2) declares a scope
    ///   its detection contradicts.
    ///   A package installed twice is caught earlier as `UpdateGap::SeveralInstalls`.
    /// - No `--include-pinned`: a pin is the user's deliberate act. The flag only overrides a
    ///   non-blocking pin anyway; a blocking one yields only to `winget pin remove`.
    /// - No `--include-unknown`: an unreadable installed version never reaches a plan.
    ///
    /// `--disable-interactivity` is here as it is for an install, or an unattended run can
    /// stall on a prompt.
    // The figure stated in the documentation above (the bullet about `--scope`: the catalog
    // entries that declare `per_user = false` while their detection looks only under the
    // user profile) is locked by `crates/winforge-cli/tests/documented_figures.rs`. It is
    // listed here because a `//` line does not appear in the rendered documentation. Edit
    // the sentence and this line together.
    // figure: per-user-false-with-user-profile-detection = 0
    #[must_use]
    pub fn upgrade_arguments(&self, identifier: &str) -> Vec<String> {
        to_strings(&[
            "upgrade",
            "--id",
            identifier,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
    }

    /// The arguments of `winget uninstall` for one package.
    ///
    /// An elevated run asks for the machine scope. Without it an elevated winget also matches a
    /// registration of `HKEY_CURRENT_USER`, which any process of the account can write, and runs
    /// its command elevated. The option is passed whatever the receipt says, because the receipt
    /// can be written by the same process.
    #[must_use]
    pub fn uninstall_arguments(&self, identifier: &str, elevated: bool) -> Vec<String> {
        let mut arguments = to_strings(&[
            "uninstall",
            "--id",
            identifier,
            "--exact",
            "--silent",
            "--disable-interactivity",
        ]);
        if elevated {
            arguments.extend(to_strings(&["--scope", "machine"]));
        }
        arguments
    }

    /// The whole command of a removal. Whether it names a scope follows the elevation of
    /// the request.
    fn uninstall_spec(self, request: &UninstallRequest<'_>) -> ProcessSpec {
        let mut spec = ProcessSpec::new(
            PROGRAM,
            self.uninstall_arguments(request.identifier, request.elevated),
            request.timeout,
        );
        spec.log_path = request.log_path.map(std::path::Path::to_path_buf);
        spec
    }
}

fn to_strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

/// Whether `winget.exe` can be run on this computer.
///
/// It asks for the version, which is the cheapest call that proves the program starts. A
/// missing command, a broken App Installer, and a timeout all answer `false`.
#[must_use]
pub fn is_winget_available() -> bool {
    let spec = ProcessSpec::new(PROGRAM, vec!["--version".to_owned()], PROBE_TIMEOUT);
    run_process(&spec).is_ok_and(|result| result.exit_code == 0)
}

/// Whether `winget.exe` is certainly not on this computer.
///
/// This is a different question from [`is_winget_available`], and it is answered the other
/// way round on purpose. It fails closed: only a clean "program not found" from the spawn
/// counts as absent. A timeout, a non-zero exit, or any other error means the program is
/// there, so it answers `false`. A winget that is flaky must keep today's loud
/// per-operation failure, with its true cause, instead of silently changing what the whole
/// run does: this repository has measured winget exiting 1 spuriously under concurrency.
#[must_use]
pub fn is_winget_absent() -> bool {
    let spec = ProcessSpec::new(PROGRAM, vec!["--version".to_owned()], PROBE_TIMEOUT);
    matches!(
        run_tool(RequiredTool::Winget, &spec),
        Err(EngineError::ToolMissing { .. })
    )
}

impl InstallDriver for WingetDriver {
    fn handles(&self, source: SourceKind) -> bool {
        source == self.kind
    }

    fn install(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        let arguments = self.install_arguments(
            &request.operation.source_identifier,
            request.operation.per_user,
        );
        let mut spec = ProcessSpec::new(PROGRAM, arguments, request.timeout);
        spec.log_path = request.log_path.map(std::path::Path::to_path_buf);
        let result = run_tool(RequiredTool::Winget, &spec)?;
        Ok(report(result.exit_code))
    }

    fn upgrade(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        let arguments = self.upgrade_arguments(&request.operation.source_identifier);
        let mut spec = ProcessSpec::new(PROGRAM, arguments, request.timeout);
        spec.log_path = request.log_path.map(std::path::Path::to_path_buf);
        let result = run_tool(RequiredTool::Winget, &spec)?;
        Ok(upgrade_report(result.exit_code))
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> Result<DriverReport> {
        let spec = self.uninstall_spec(request);
        let result = run_tool(RequiredTool::Winget, &spec)?;
        Ok(report(result.exit_code))
    }
}

fn report(exit_code: i32) -> DriverReport {
    let class: ExitClass = classify_winget_exit_code(exit_code);
    DriverReport::from_exit(WhatRan::Winget, exit_code, class)
}

fn upgrade_report(exit_code: i32) -> DriverReport {
    let class: ExitClass = classify_winget_upgrade_exit_code(exit_code);
    DriverReport::from_exit(WhatRan::Winget, exit_code, class)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use winforge_core::source::SourceKind;

    use super::{UninstallRequest, WingetDriver};

    #[test]
    fn an_elevated_removal_asks_for_the_machine_scope() {
        let arguments =
            WingetDriver::new(SourceKind::Winget).uninstall_arguments("Mozilla.Firefox", true);
        assert_eq!(
            arguments,
            [
                "uninstall",
                "--id",
                "Mozilla.Firefox",
                "--exact",
                "--silent",
                "--disable-interactivity",
                "--scope",
                "machine",
            ]
        );
    }

    #[test]
    fn an_unelevated_removal_names_no_scope() {
        let arguments =
            WingetDriver::new(SourceKind::Winget).uninstall_arguments("Mozilla.Firefox", false);
        assert_eq!(
            arguments,
            [
                "uninstall",
                "--id",
                "Mozilla.Firefox",
                "--exact",
                "--silent",
                "--disable-interactivity",
            ]
        );
    }

    #[test]
    fn the_command_of_a_removal_follows_the_elevation_of_the_request() {
        let driver = WingetDriver::new(SourceKind::Winget);
        let request = |elevated| UninstallRequest {
            identifier: "Mozilla.Firefox",
            elevated,
            log_path: None,
            timeout: Duration::from_secs(1),
        };

        let elevated = driver.uninstall_spec(&request(true)).args;
        assert_eq!(
            elevated,
            driver.uninstall_arguments("Mozilla.Firefox", true)
        );
        assert!(elevated.ends_with(&["--scope".to_owned(), "machine".to_owned()]));

        let unelevated = driver.uninstall_spec(&request(false)).args;
        assert_eq!(
            unelevated,
            driver.uninstall_arguments("Mozilla.Firefox", false)
        );
        assert!(!unelevated.contains(&"--scope".to_owned()));
    }

    #[test]
    fn a_machine_package_is_installed_silently_and_exactly() {
        let driver = WingetDriver::new(SourceKind::Winget);
        let arguments = driver.install_arguments("Mozilla.Firefox", false);
        assert_eq!(
            arguments,
            [
                "install",
                "--id",
                "Mozilla.Firefox",
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
                "--scope",
                "machine",
            ]
        );
    }

    #[test]
    fn an_upgrade_is_silent_and_exact_and_takes_no_scope_pin_or_unknown_flag() {
        let arguments = WingetDriver::new(SourceKind::Winget).upgrade_arguments("Mozilla.Firefox");
        assert_eq!(
            arguments,
            [
                "upgrade",
                "--id",
                "Mozilla.Firefox",
                "--exact",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
                "--disable-interactivity",
            ]
        );
        for refused in [
            "--scope",
            "--include-pinned",
            "--include-unknown",
            "--source",
        ] {
            assert!(!arguments.iter().any(|argument| argument == refused));
        }
    }

    #[test]
    fn a_per_user_package_asks_for_the_user_scope() {
        let arguments = WingetDriver::new(SourceKind::Winget).install_arguments("A.B", true);
        assert!(arguments.ends_with(&["--scope".to_owned(), "user".to_owned()]));
    }

    #[test]
    fn a_store_package_names_its_source_and_takes_no_scope() {
        let arguments =
            WingetDriver::new(SourceKind::Store).install_arguments("9NBLGGH4NNS1", false);
        assert!(arguments.contains(&"msstore".to_owned()));
        assert!(!arguments.contains(&"--scope".to_owned()));
    }
}
