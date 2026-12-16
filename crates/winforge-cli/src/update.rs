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

//! `update`: which of the selected applications winget offers a newer version for, and
//! carrying those updates out.
//!
//! The order is fixed: a warning about a run waiting to be resumed, the selection, one
//! question to winget, the plan, the report. With `--dry-run` the command stops there. Without
//! it, a plan that holds an update is confirmed and carried out by [`Session::confirm_and_run`]
//! and the same run loop `install` uses, with an update's own words.
//!
//! The warning about a waiting run was once left out, on the reasoning that this command
//! never started a run, so nothing could be lost unseen. That reasoning expired with
//! `--yes`: an update run is a run, and starting one beside a saved one is exactly what the
//! warning is for. This reverses that earlier decision. A plan with no operation is shown and
//! ends there, as `--dry-run` does: there is nothing to confirm. An empty selection is an
//! error, as for `install`; a selection winget offers nothing for is a plan with no
//! operation, which is a different fact and not an error.

use winforge_core::Application;
use winforge_core::detection::Inventory;
use winforge_engine::Offers;
use winforge_engine::planner::build_update_plan;

use crate::cli::UpdateArgs;
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{ASSUMED_ENVIRONMENT, BootstrapOffer};
use crate::query::UpdateCheck;
use crate::render::{UpdateCheckState, update_plan_report};
use crate::session::{JsonShape, Session};

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn update(&mut self, args: &UpdateArgs) -> Result<Exit, CliError> {
        self.warn_about_waiting_resume()?;
        let loaded = self.load_catalog()?;
        let selection = self.select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        self.say_profile_settings(&selection, args.profile.as_deref())?;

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

        // A check that could not run was explained once on the error stream. The exit code
        // says so too, so that a script cannot mistake a plan with nothing in it for
        // "nothing to update".
        let shown = if check_failed {
            Exit::Failure
        } else {
            Exit::Success
        };

        if args.dry_run {
            if self.options.json {
                self.json(JsonShape::Plan, &plan)?;
            } else {
                let report = update_plan_report(&self.loader, &plan, &selection.catalog, state);
                self.term.data(&report)?;
            }
            return Ok(shown);
        }

        let report = update_plan_report(&self.loader, &plan, &selection.catalog, state);
        self.term.say(&report)?;
        self.term.say("")?;

        if plan.is_empty() {
            // The report above says why: nothing is offered, or nothing could be asked.
            if self.options.json {
                self.json(JsonShape::Plan, &plan)?;
            }
            return Ok(shown);
        }

        // Neither command has `--install-winget`: an update on a computer with no winget fails
        // its check before reaching this point, and resume finishes what was already agreed.
        let started = self.confirm_and_run(
            &plan,
            &selection.catalog,
            &loaded.extra_hosts,
            args.yes,
            BootstrapOffer::NotOffered,
        )?;
        Ok(started.exit())
    }
}
