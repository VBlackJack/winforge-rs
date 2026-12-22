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

//! The ways an operation is carried out: winget, Chocolatey, or a downloaded installer.
//!
//! A driver runs one installation and reports what the program returned. It never decides
//! whether the application is installed: only detection does, and the executor asks it
//! afterwards. A driver is also never run concurrently with another, because a second
//! Windows Installer transaction fails with 1618.

pub mod artifact;
pub mod chocolatey;
pub mod winget;

use std::path::Path;
use std::time::Duration;

use winforge_core::app::Application;
use winforge_core::install::ExitClass;
use winforge_core::plan::{Operation, WhatRan};
use winforge_core::source::SourceKind;

use crate::error::{EngineError, Result};

pub use artifact::ArtifactDriver;
pub use chocolatey::ChocolateyDriver;
pub use winget::WingetDriver;

/// How long an installation may run before it is stopped, unless the caller says
/// otherwise.
pub const DEFAULT_INSTALL_TIMEOUT: Duration = Duration::from_mins(30);

/// What a driver is given for one installation.
#[derive(Debug)]
pub struct InstallRequest<'a> {
    /// The operation from the plan.
    pub operation: &'a Operation,
    /// The catalog entry, which holds the install specification.
    pub application: &'a Application,
    /// The downloaded installer, for the direct source.
    pub artifact: Option<&'a Path>,
    /// A file the output of the program is appended to.
    pub log_path: Option<&'a Path>,
    /// How long the program may run.
    pub timeout: Duration,
}

/// What a driver is given to take a package off again.
#[derive(Debug)]
pub struct UninstallRequest<'a> {
    /// The identifier the package manager knows the package by.
    pub identifier: &'a str,
    /// Whether this process is elevated. A manager that can must then act only on what is
    /// installed for the whole computer.
    pub elevated: bool,
    /// A file the output of the program is appended to.
    pub log_path: Option<&'a Path>,
    /// How long the program may run.
    pub timeout: Duration,
}

/// What a program returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverReport {
    /// The exit code the run produced, `-1` when the system gave none. A program that could
    /// not be started or did not finish is an error and never a report, so a report always
    /// carries one.
    pub exit_code: i32,
    /// What the exit code says about the run.
    pub class: ExitClass,
    /// Which program ran.
    pub what_ran: WhatRan,
}

impl DriverReport {
    /// A report for a program that ended with `exit_code`.
    #[must_use]
    pub fn from_exit(what_ran: WhatRan, exit_code: i32, class: ExitClass) -> Self {
        Self {
            exit_code,
            class,
            what_ran,
        }
    }

    /// The English sentence the failure texts of the engine start from.
    #[must_use]
    pub fn exit_sentence(&self) -> String {
        format!(
            "{} exited with {}",
            self.what_ran.program_name(),
            self.exit_code
        )
    }
}

/// One way of installing, and of removing what it installed.
pub trait InstallDriver {
    /// Whether this driver carries out operations whose source is `source`.
    fn handles(&self, source: SourceKind) -> bool;

    /// Runs one installation and waits for the program to end.
    ///
    /// # Errors
    ///
    /// Returns an error when nothing could be run: the program is missing, the installer
    /// could not be read or cannot run unattended, the program did not finish in time. A
    /// program that ran and failed is not an error: it is a [`DriverReport`] with the class of
    /// its exit code.
    fn install(&self, request: &InstallRequest<'_>) -> Result<DriverReport>;

    /// Runs one update of a package that is already installed and waits for the program to
    /// end.
    ///
    /// The default is an error, so that a driver which cannot update says so instead of
    /// quietly running an install. Only the winget driver overrides it. The request is the
    /// same one an installation takes; `artifact` is always `None` for an update.
    ///
    /// # Errors
    ///
    /// Same as [`InstallDriver::install`], and always for a driver that does not override
    /// this method.
    fn upgrade(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        Err(EngineError::UpgradeNotSupported {
            source_kind: request.operation.source,
        })
    }

    /// Hands a removal back to the package manager that installed the package.
    ///
    /// # Errors
    ///
    /// Same as [`InstallDriver::install`].
    fn uninstall(&self, request: &UninstallRequest<'_>) -> Result<DriverReport>;
}

/// The drivers a run can use, asked in order.
#[derive(Default)]
pub struct DriverSet {
    drivers: Vec<Box<dyn InstallDriver>>,
}

impl DriverSet {
    /// A set with no driver.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The real drivers: winget (and the Store through it), Chocolatey, and the
    /// downloaded installer.
    #[must_use]
    pub fn system() -> Self {
        let mut set = Self::new();
        set.push(Box::new(WingetDriver::new(SourceKind::Winget)));
        set.push(Box::new(WingetDriver::new(SourceKind::Store)));
        set.push(Box::new(ChocolateyDriver::new()));
        set.push(Box::new(ArtifactDriver::new()));
        set
    }

    /// Adds a driver, asked after the ones already there.
    pub fn push(&mut self, driver: Box<dyn InstallDriver>) {
        self.drivers.push(driver);
    }

    /// The first driver that handles `source`.
    #[must_use]
    pub fn for_source(&self, source: SourceKind) -> Option<&dyn InstallDriver> {
        self.drivers
            .iter()
            .find(|driver| driver.handles(source))
            .map(AsRef::as_ref)
    }
}

impl std::fmt::Debug for DriverSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriverSet")
            .field("drivers", &self.drivers.len())
            .finish()
    }
}
