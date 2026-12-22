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
//! the end of the run (the session keeps it in its `run_lock` field), so that two runs of one
//! account never write the same receipts folder or fight over the Windows Installer mutex. `settings apply` takes it too, so that a
//! settings run and an install run of one account never overlap. `resume --forget` takes it
//! to set a saved state aside, so that no run is carrying it out. `plan`, `--dry-run`, `list`,
//! `receipts`, `pack`, `catalog`, `settings list`, `settings status`, `settings show` and the
//! other read-only commands never take it: they change nothing a second run could trip on.
//!
//! The code sits here and not in `install.rs` on purpose: the documentation cites lines of that
//! file, and a hook of a few lines there keeps them where they are.

use winforge_core::catalog::Catalog;
use winforge_core::detection::Inventory;
use winforge_core::plan::Plan;
use winforge_engine::{
    DownloadOptions, RunLockError, acquire_run_lock, discard_plan_downloads, scan_resumes,
};

use crate::error::CliError;
use crate::exit::Exit;
use crate::install::Artifacts;
use crate::session::Session;

impl<I: Inventory> Session<'_, I> {
    /// Takes the run lock of this account's receipts folder, unless this run holds it already,
    /// and then checks that a `resume` still has a state to carry out.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::RunInProgress`] when another run holds the lock, the engine's error
    /// when it cannot be tried at all (a run never goes on without the lock), and
    /// [`CliError::ResumeTakenUp`] when the state a `resume` was about to carry out was taken
    /// up by another run between the moment it was read and the moment the lock was won.
    pub(crate) fn lock_for_run(&mut self) -> Result<(), CliError> {
        if self.run_lock.is_none() {
            match acquire_run_lock(&self.services.locations.receipts) {
                Ok(lock) => self.run_lock = Some(lock),
                Err(RunLockError::Busy) => return Err(CliError::RunInProgress),
                Err(RunLockError::Engine(error)) => return Err(CliError::Engine(error)),
            }
        }
        if let Some(wanted) = &self.resuming {
            let scan = scan_resumes(&self.services.locations.receipts)?;
            if !scan.pending.iter().any(|state| &state.plan_id == wanted) {
                return Err(CliError::ResumeTakenUp);
            }
        }
        Ok(())
    }

    /// Carries the plan out and, when the run ended with nothing left over, discards the
    /// installers it downloaded.
    ///
    /// "Nothing left over" is [`Exit::Success`] with no restart pending: no failure, no resume
    /// state with work in it, nothing to settle by hand, and no installer that still has to
    /// finish after a restart. A run that stopped keeps its files for the next one. After a
    /// clean `resume`, the folder of the stopped run it carried on is discarded too: nothing
    /// refers to it any more. A folder that cannot be removed is a warning, never a failure.
    pub(crate) fn carry_tidy(
        &mut self,
        plan: &Plan,
        catalog: &Catalog,
        artifacts: Artifacts<'_>,
    ) -> Result<Exit, CliError> {
        let ran = self.carry_out(plan, catalog, artifacts);
        // Released as soon as the run is over, so that the console held after a double click
        // does not hold the lock. A `resume` keeps it until its state is marked taken up.
        if self.resuming.is_none() {
            self.run_lock = None;
        }
        let (exit, restart_pending) = ran?;
        if exit == Exit::Success && !restart_pending {
            let work_root = DownloadOptions::default().work_root;
            let stopped = self.resuming.iter();
            for id in std::iter::once(&plan.id).chain(stopped) {
                if let Err(error) = discard_plan_downloads(&work_root, id) {
                    log::warn!("cannot discard the downloads of plan {id}: {error}");
                }
            }
        }
        Ok(exit)
    }
}
