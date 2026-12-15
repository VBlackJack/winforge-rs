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

//! Installation through Chocolatey.
//!
//! Chocolatey reports its own success and failure through the exit code, with the same
//! Windows Installer values passed through when a package wraps an `.msi`. They are
//! classified with the winget table, which holds those shared values and nothing winget
//! specific that Chocolatey could return.

use std::time::Duration;

use winforge_core::install::classify_winget_exit_code;
use winforge_core::plan::WhatRan;
use winforge_core::source::SourceKind;

use super::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use crate::error::{EngineError, RequiredTool, Result};
use crate::runner::{ProcessSpec, run_tool};

const PROGRAM: &str = "choco.exe";
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

/// Whether `choco.exe` is certainly not on this computer.
///
/// It fails closed, exactly as `is_winget_absent` does: only a clean "program not found" from
/// the spawn counts as absent. A timeout, a non-zero exit, or any other error means the
/// program is there, so it answers `false` and a flaky Chocolatey keeps its loud
/// per-operation failure with its true cause.
#[must_use]
pub fn is_choco_absent() -> bool {
    let spec = ProcessSpec::new(PROGRAM, vec!["--version".to_owned()], PROBE_TIMEOUT);
    matches!(
        run_tool(RequiredTool::Choco, &spec),
        Err(EngineError::ToolMissing { .. })
    )
}

/// Runs `choco.exe`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChocolateyDriver;

impl ChocolateyDriver {
    /// A Chocolatey driver.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The arguments of `choco install` for one package.
    #[must_use]
    pub fn install_arguments(package: &str) -> Vec<String> {
        ["install", package, "-y", "--no-progress"]
            .map(str::to_owned)
            .to_vec()
    }

    /// The arguments of `choco uninstall` for one package.
    #[must_use]
    pub fn uninstall_arguments(package: &str) -> Vec<String> {
        ["uninstall", package, "-y", "--no-progress"]
            .map(str::to_owned)
            .to_vec()
    }
}

impl InstallDriver for ChocolateyDriver {
    fn handles(&self, source: SourceKind) -> bool {
        source == SourceKind::Chocolatey
    }

    fn install(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        let arguments = Self::install_arguments(&request.operation.source_identifier);
        let mut spec = ProcessSpec::new(PROGRAM, arguments, request.timeout);
        spec.log_path = request.log_path.map(std::path::Path::to_path_buf);
        let result = run_tool(RequiredTool::Choco, &spec)?;
        Ok(report(result.exit_code))
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> Result<DriverReport> {
        let mut spec = ProcessSpec::new(
            PROGRAM,
            Self::uninstall_arguments(request.identifier),
            request.timeout,
        );
        spec.log_path = request.log_path.map(std::path::Path::to_path_buf);
        let result = run_tool(RequiredTool::Choco, &spec)?;
        Ok(report(result.exit_code))
    }
}

fn report(exit_code: i32) -> DriverReport {
    DriverReport::from_exit(
        WhatRan::Chocolatey,
        exit_code,
        classify_winget_exit_code(exit_code),
    )
}

#[cfg(test)]
mod tests {
    use super::ChocolateyDriver;

    #[test]
    fn a_package_is_installed_without_prompts_or_progress_bars() {
        assert_eq!(
            ChocolateyDriver::install_arguments("googlechrome"),
            ["install", "googlechrome", "-y", "--no-progress"]
        );
    }
}
