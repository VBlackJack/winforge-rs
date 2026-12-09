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

//! The run lock and the tidy-up of a finished run.
//!
//! The lock lives in the receipts folder. Every command that downloads, installs, updates or
//! removes takes it after the person has agreed and after the elevation check, and holds it to
//! the end of the run, so that two runs of one account never write the same receipts folder or
//! fight over the Windows Installer mutex. `plan`, `--dry-run`, `list`, `receipts`, `pack`,
//! `catalog` and the other read-only commands never take it: they change nothing a second run
//! could trip on.
//!
//! The code sits here and not in `install.rs` on purpose: the documentation cites lines of that
//! file, and a hook of a few lines there keeps them where they are.

use winforge_core::catalog::Catalog;
use winforge_core::detection::Inventory;
use winforge_core::plan::Plan;
use winforge_engine::{
    DownloadOptions, RunLock, RunLockError, acquire_run_lock, discard_plan_downloads,
};

use crate::error::CliError;
use crate::exit::Exit;
use crate::install::Artifacts;
use crate::session::Session;

impl<I: Inventory> Session<'_, I> {
    /// Takes the run lock of this account's receipts folder.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::RunInProgress`] when another run holds it, and the engine's error
    /// when it cannot be tried at all: a run never goes on without the lock.
    pub(crate) fn take_run_lock(&self) -> Result<RunLock, CliError> {
        match acquire_run_lock(&self.services.locations.receipts) {
            Ok(lock) => Ok(lock),
            Err(RunLockError::Busy) => Err(CliError::RunInProgress),
            Err(RunLockError::Engine(error)) => Err(CliError::Engine(error)),
        }
    }

    /// Carries the plan out and, when the run ended with nothing left over, discards the
    /// installers it downloaded.
    ///
    /// "Nothing left over" is [`Exit::Success`]: no failure, no resume state with work in it,
    /// nothing to settle by hand. A stopped run keeps its files, because it is picked up again.
    /// A folder that cannot be removed is a warning, never a failure of the run.
    pub(crate) fn carry_tidy(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        artifacts: Artifacts<'_>,
    ) -> Result<Exit, CliError> {
        let exit = self.carry_out(plan, catalog, artifacts)?;
        if exit == Exit::Success {
            let work_root = DownloadOptions::default().work_root;
            if let Err(error) = discard_plan_downloads(&work_root, &plan.id) {
                log::warn!("cannot discard the downloads of plan {}: {error}", plan.id);
            }
        }
        Ok(exit)
    }
}
