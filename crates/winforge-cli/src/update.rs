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

//! `update`: which of the selected applications winget offers a newer version for.
//!
//! The command shows the plan and exits. It **never calls `Executor::run`**: carrying out
//! an update is not implemented, and the executor refuses a plan holding an update
//! operation anyway. For that reason the command has neither `--yes` nor `--dry-run`; both
//! arrive with execution.
//!
//! The order is fixed: the selection, one question to winget, the plan, the report. There
//! is no warning about a run waiting to be resumed, because this command never starts a
//! run: nothing can be lost unseen. An empty selection is an error, as for
//! `install`; a selection winget offers nothing for is a plan with no operation, which is a
//! different fact and not an error.

use winforge_core::Application;
use winforge_core::detection::Inventory;
use winforge_engine::Offers;
use winforge_engine::planner::build_update_plan;

use crate::cli::UpdateArgs;
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{ASSUMED_ENVIRONMENT, select};
use crate::query::UpdateCheck;
use crate::render::{UpdateCheckState, update_plan_report};
use crate::session::Session;

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn update(&mut self, args: &UpdateArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let selection = select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;

        let applications: Vec<&Application> = selection
            .ids
            .iter()
            .filter_map(|id| selection.catalog.application(id))
            .collect();
        let check = self.ask_for_updates(&applications)?;
        let empty = Offers::default();
        let (offers, state) = match &check {
            UpdateCheck::Offers(offers) => (Some(offers), UpdateCheckState::Answered),
            // Nothing was asked, so the planner sees an empty table, which is what skips
            // each application as having no winget source; the report says winget was
            // never asked.
            UpdateCheck::NothingToAsk => (Some(&empty), UpdateCheckState::NothingToAsk),
            // `ask_for_updates` never answers `NotAsked`; if it did, claiming an answer
            // would be the worse mistake.
            UpdateCheck::Failed | UpdateCheck::NotAsked => (None, UpdateCheckState::Failed),
        };
        let check_failed = state == UpdateCheckState::Failed;

        let plan = build_update_plan(
            &selection.catalog,
            &selection.ids,
            &self.services.inventory,
            offers,
            ASSUMED_ENVIRONMENT,
        )?;

        if self.options.json {
            self.json(&plan)?;
        } else {
            let report = update_plan_report(&self.loader, &plan, &selection.catalog, state);
            self.term.data(&report)?;
        }
        // A check that could not run was explained once on the error stream. The exit code
        // says so too, so that a script cannot mistake a plan with nothing in it for
        // "nothing to update".
        Ok(if check_failed {
            Exit::Failure
        } else {
            Exit::Success
        })
    }
}
