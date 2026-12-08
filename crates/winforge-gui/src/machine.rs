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

//! The computer the window drives, behind one seam.
//!
//! Everything the window does to the outside world goes through [`Machine`]: reading what is
//! installed, building a plan, running it, opening a file, asking for administrator
//! permission. [`SystemMachine`] is the real computer. A test supplies its own, with a fake
//! inventory and a fake driver, so that no test installs software, reads `HKLM` or reaches the
//! network.
//!
//! The engine's traits are not `Send`: an [`winforge_core::detection::Inventory`] may hold an
//! `Rc`, as the engine's own test fakes do. So a [`Machine`] is `Send + Sync` and builds its
//! inventory and its drivers *inside* each call, on whichever thread the call runs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionBlocker, DetectionOutcome, Inventory};
use winforge_core::ids::AppId;
use winforge_core::plan::Plan;
use winforge_core::version::Version;
use winforge_detect::WindowsInventory;
use winforge_engine::download::DownloadOptions;
use winforge_engine::drivers::DriverSet;
use winforge_engine::executor::ExecutorOptions;
use winforge_engine::planner::{PlanOptions, build_plan};
use winforge_engine::{EngineCause, MissingTool, SystemTools, missing_tools};

use crate::worker::{self, RunEnd, RunEvent};

/// What detection found for one application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    /// It is installed, with the version detection could read.
    Present(Option<Version>),
    /// It is not installed.
    Absent,
    /// Whether it is installed could not be decided, and why.
    Unknown(DetectionBlocker),
}

impl Presence {
    /// The version installed, when it is installed and one could be read.
    #[must_use]
    pub fn version(&self) -> Option<&Version> {
        match self {
            Self::Present(version) => version.as_ref(),
            _ => None,
        }
    }

    /// Whether the application is installed.
    #[must_use]
    pub const fn is_present(&self) -> bool {
        matches!(self, Self::Present(_))
    }

    /// Reads a detection outcome.
    #[must_use]
    pub fn from_outcome(outcome: DetectionOutcome) -> Self {
        match outcome {
            DetectionOutcome::Present { version } => Self::Present(version),
            DetectionOutcome::Absent => Self::Absent,
            DetectionOutcome::Unsupported { reason } => {
                Self::Unknown(DetectionBlocker::Unsupported { obstacle: reason })
            }
            DetectionOutcome::Failed { reason } => {
                Self::Unknown(DetectionBlocker::Failed { failure: reason })
            }
        }
    }
}

/// Everything a run is given besides the machine.
#[derive(Debug, Clone)]
pub struct RunJob {
    /// The catalog the plan was built from.
    pub catalog: Arc<Catalog>,
    /// The plan to carry out.
    pub plan: Arc<Plan>,
    /// Where receipts, resume states and logs are written.
    pub receipts_dir: PathBuf,
    /// How the download stage behaves.
    pub download: DownloadOptions,
}

/// The computer the window drives. See the module documentation.
pub trait Machine: Send + Sync + 'static {
    /// The kind of computer this is, which the planner takes into account.
    fn environment(&self) -> Environment;

    /// Whether this process holds an elevated token.
    fn is_elevated(&self) -> bool;

    /// Reads what is installed, for every application of `catalog`. Blocking.
    fn detect(&self, catalog: &Catalog) -> BTreeMap<AppId, Presence>;

    /// Builds the plan for `selection`. Blocking.
    ///
    /// # Errors
    ///
    /// Returns the engine's sentence when a required dependency is unknown or the dependencies
    /// loop.
    fn build_plan(&self, catalog: &Catalog, selection: &[AppId]) -> Result<Plan, EngineCause>;

    /// Asks which tools `plan` needs and this computer lacks, for each with the applications
    /// that need it. Blocking: the probe may start winget.
    ///
    /// Empty when the plan needs no tool or every tool is present.
    fn missing_tools(&self, plan: &Plan) -> Vec<MissingTool>;

    /// Carries a plan out, one installation at a time, reporting through `emit`. Blocking.
    fn run(&self, job: &RunJob, cancel: &AtomicBool, emit: &(dyn Fn(RunEvent) + Sync)) -> RunEnd;

    /// Opens a file or a folder with whatever the computer opens it with.
    ///
    /// # Errors
    ///
    /// Returns a sentence when nothing could be started.
    fn open(&self, path: &Path) -> Result<(), ShellFailure>;

    /// Opens a web address in the default browser.
    ///
    /// # Errors
    ///
    /// Returns a sentence when nothing could be started.
    fn open_url(&self, url: &str) -> Result<(), ShellFailure>;

    /// Starts this program again with administrator permission, asking the computer for it
    /// once, and gives it the profile at `profile` as its selection and `digest` as the
    /// digest of the plan the person approved.
    ///
    /// # Errors
    ///
    /// Returns a sentence when the request was refused or could not be made.
    fn relaunch_elevated(&self, profile: &Path, digest: &str) -> Result<(), ShellFailure>;
}

/// The real computer: the registry, winget, Chocolatey, downloaded installers.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemMachine;

impl Machine for SystemMachine {
    fn environment(&self) -> Environment {
        Environment::PhysicalMachine
    }

    fn is_elevated(&self) -> bool {
        winforge_engine::is_elevated()
    }

    fn detect(&self, catalog: &Catalog) -> BTreeMap<AppId, Presence> {
        detect_all(catalog, &WindowsInventory::new())
    }

    fn build_plan(&self, catalog: &Catalog, selection: &[AppId]) -> Result<Plan, EngineCause> {
        plan_with(
            catalog,
            selection,
            &WindowsInventory::new(),
            self.environment(),
        )
    }

    fn missing_tools(&self, plan: &Plan) -> Vec<MissingTool> {
        missing_tools(&SystemTools::new(), plan)
    }

    fn run(&self, job: &RunJob, cancel: &AtomicBool, emit: &(dyn Fn(RunEvent) + Sync)) -> RunEnd {
        worker::execute(
            &WindowsInventory::new(),
            &DriverSet::system(),
            &ExecutorOptions::default(),
            job,
            cancel,
            emit,
        )
    }

    fn open(&self, path: &Path) -> Result<(), ShellFailure> {
        crate::system::open_path(path)
    }

    fn open_url(&self, url: &str) -> Result<(), ShellFailure> {
        crate::system::open_url(url)
    }

    fn relaunch_elevated(&self, profile: &Path, digest: &str) -> Result<(), ShellFailure> {
        crate::system::relaunch_elevated(profile, digest)
    }
}

/// Evaluates the detection rule of every application of `catalog` against `inventory`.
pub fn detect_all<I: Inventory>(catalog: &Catalog, inventory: &I) -> BTreeMap<AppId, Presence> {
    catalog
        .applications()
        .map(|application| {
            let presence = match inventory.evaluate(&application.detection) {
                Ok(outcome) => Presence::from_outcome(outcome),
                Err(error) => Presence::Unknown(DetectionBlocker::Failed {
                    failure: I::failure(&error),
                }),
            };
            (application.id.clone(), presence)
        })
        .collect()
}

/// Why the shell could not open a file or start this program again, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellFailure {
    /// The shell refused, or no program is associated. `detail` is the system's own message,
    /// worded by Windows and shown as it came.
    Refused {
        /// The system's message.
        detail: String,
    },
    /// This program's own executable could not be located, so it cannot start itself again.
    ExecutableUnknown {
        /// The system's message.
        detail: String,
    },
    /// This is not Windows: there is no shell to drive.
    NotWindows,
}

/// Builds a plan through the engine's planner with its default source order.
///
/// # Errors
///
/// Returns the engine's cause when the plan cannot be built.
pub fn plan_with<I: Inventory>(
    catalog: &Catalog,
    selection: &[AppId],
    inventory: &I,
    environment: Environment,
) -> Result<Plan, EngineCause> {
    build_plan(
        catalog,
        selection,
        inventory,
        environment,
        &PlanOptions::default(),
    )
    .map_err(|error| error.cause())
}
