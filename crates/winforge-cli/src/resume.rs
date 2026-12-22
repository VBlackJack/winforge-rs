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

//! `resume`: pick up what a restart interrupted.
//!
//! The engine writes a resume state when an installer starts a restart. This command reads
//! it back, builds a new plan from what was left against the computer as it is now, shows it
//! exactly as `plan` does, asks, and runs it. The old plan is never replayed: the
//! application whose installer restarted the computer may have finished installing, and
//! detection then leaves it out of the new plan, with the reason.
//!
//! The state is marked as taken up only once the run has ended, so a resume that is itself
//! interrupted loses nothing.
//!
//! A saved **update** run is not resumed. Rebuilding its plan with the install planner would
//! find every application present, call the plan empty and mark the state taken up, so the
//! updates left would vanish unseen. The command says what is left, names `winforge update`
//! to update it, leaves the state until `--forget` and ends as a step left by hand.

use i18n_embed_fl::fl;
use serde::Serialize;
use winforge_core::catalog::Catalog;
use winforge_core::detection::Inventory;
use winforge_core::plan::{OperationKind, ResumeState};
use winforge_engine::{
    DownloadOptions, PlanOptions, discard_plan_downloads, mark_resume_taken_up, resume_plan,
    scan_resumes,
};

use crate::cli::ResumeArgs;
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{ASSUMED_ENVIRONMENT, BootstrapOffer, Started};
use crate::render::{
    engine_cause_text, plan_report, resume_forgotten, resume_intro, resume_row,
    resume_update_refused, table,
};
use crate::session::{JsonShape, Session};
use crate::unreadable::UnreadableFile;

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn resume(&mut self, args: &ResumeArgs) -> Result<Exit, CliError> {
        let directory = self.services.locations.receipts.clone();
        let scan = scan_resumes(&directory)?;
        for unreadable in &scan.unreadable {
            let text = fl!(
                self.loader,
                "resume-unreadable",
                detail = engine_cause_text(&self.loader, &unreadable.error.cause())
            );
            self.term.problem(&text)?;
        }
        // Every exit below that reports what was found, and not work this command carried out,
        // is an answer about the saved states: it fails when one of them could not be read, as
        // `winforge status --updates` does (`query.rs`). The rule is stated on `Exit::for_answer`.
        let answer = Exit::for_answer(scan.unreadable.len());
        // What the documents of this command say about the files it could not read.
        let unreadable: Vec<UnreadableFile> = scan
            .unreadable
            .iter()
            .map(|damaged| UnreadableFile::new(&damaged.path, &damaged.error))
            .collect();

        if args.instead.list {
            return self.resume_list(&scan.pending, &unreadable);
        }
        let Some(state) = scan.newest_pending().cloned() else {
            let text = self.nothing_to_pick_up(scan.unreadable.len());
            self.term.say(&text)?;
            self.document_if_json(JsonShape::States, &scan.pending, &unreadable)?;
            return Ok(answer);
        };
        if args.instead.forget {
            return self.resume_forget(&state, &scan.pending, &unreadable);
        }

        let loaded = self.load_catalog()?;
        if state.kind == OperationKind::Update {
            return self.refuse_update_run(&state, &loaded.catalog, &scan.pending, &unreadable);
        }
        let plan = resume_plan(
            &loaded.catalog,
            &state,
            &self.services.inventory,
            ASSUMED_ENVIRONMENT,
            &PlanOptions::default(),
        )?;

        self.say_resume_intro(
            &state,
            &loaded.catalog,
            scan.pending.len(),
            unreadable.len(),
        )?;

        if args.instead.dry_run {
            if self.options.json {
                // The plan of what a resume would do, and a statement about the saved states:
                // the damage goes inside it, unlike `install --dry-run` which prints the same
                // shape and reads no saved state for an answer.
                self.json_with_unreadable(JsonShape::Plan, &plan, &unreadable)?;
            } else {
                let report = plan_report(&self.loader, &plan, &loaded.catalog);
                self.term.data(&report)?;
            }
            return Ok(answer);
        }

        let report = plan_report(&self.loader, &plan, &loaded.catalog);
        self.term.say(&report)?;
        self.term.say("")?;

        if plan.is_empty() {
            // Everything that was left is on the computer already, so there is no work
            // to offer again.
            let text = fl!(self.loader, "resume-nothing-left");
            self.term.say(&text)?;
            self.mark_taken_up(&state)?;
            // Printed after the mark, so that a reader who closed the pipe does not get the
            // same state offered again.
            self.document_if_json(JsonShape::Plan, &plan, &unreadable)?;
            return Ok(answer);
        }

        // Neither command has `--install-winget`: an update on a computer with no winget fails
        // its check before reaching this point, and resume finishes what was already agreed.
        // Checked again under the lock: another run may take this state up while the
        // question is on screen, and then nothing is left to carry out.
        self.resuming = Some(state.plan_id.clone());
        let started = match self.confirm_and_run(
            &plan,
            &loaded.catalog,
            &loaded.extra_hosts,
            args.yes,
            BootstrapOffer::NotOffered,
        ) {
            Err(CliError::ResumeTakenUp) => {
                // A run did stop: another process got to its state first, so "nothing
                // stopped" would be false here. Any damage was counted with the intro,
                // before the question, and is not said a second time.
                let text = fl!(self.loader, "resume-taken-up");
                self.term.say(&text)?;
                // From the scan the exit code comes from, never a second one, so that the
                // two cannot contradict each other. The state known to be gone is left out.
                let waiting: Vec<&ResumeState> = scan
                    .pending
                    .iter()
                    .filter(|other| other.plan_id != state.plan_id)
                    .collect();
                self.document_if_json(JsonShape::States, &waiting, &unreadable)?;
                return Ok(answer);
            }
            other => other?,
        };
        if matches!(started, Started::Yes(_)) {
            self.mark_taken_up(&state)?;
        }
        // Released only after the state is marked: a second run must not see it waiting
        // between the end of this one and the mark.
        self.run_lock = None;
        Ok(started.exit())
    }

    /// `resume --forget`: sets the newest waiting state aside, without a run.
    ///
    /// Carried out before the catalog is read, so that a catalog that does not load cannot
    /// keep a state waiting; the applications are then named by identifier. The run lock is
    /// taken and never waited for, so that no state is set aside under the run that carries
    /// it, and the state is looked for again once the lock is held. A mark that fails is the
    /// failure of the command, not the warning of [`Self::mark_taken_up`]: nothing else was
    /// asked of it.
    fn resume_forget(
        &mut self,
        state: &ResumeState,
        pending: &[ResumeState],
        unreadable: &[UnreadableFile],
    ) -> Result<Exit, CliError> {
        let directory = self.services.locations.receipts.clone();
        self.lock_for_run()?;
        let still_waiting = scan_resumes(&directory)?
            .pending
            .iter()
            .any(|other| other.plan_id == state.plan_id);
        if still_waiting {
            mark_resume_taken_up(&directory, &state.plan_id)?;
            let work_root = DownloadOptions::default().work_root;
            if let Err(error) = discard_plan_downloads(&work_root, &state.plan_id) {
                log::warn!(
                    "cannot discard the downloads of plan {}: {error}",
                    state.plan_id
                );
            }
        }
        self.run_lock = None;
        let text = if still_waiting {
            resume_forgotten(&self.loader, state)
        } else {
            fl!(self.loader, "resume-taken-up")
        };
        self.term.say(&text)?;
        let waiting: Vec<&ResumeState> = pending
            .iter()
            .filter(|other| other.plan_id != state.plan_id)
            .collect();
        self.document_if_json(JsonShape::States, &waiting, unreadable)?;
        Ok(Exit::for_answer(unreadable.len()))
    }

    /// The document of a path that carries out no run, under `--json`. The sentence the
    /// path says is already on the error stream by then.
    fn document_if_json<T: Serialize>(
        &mut self,
        shape: JsonShape,
        value: &T,
        unreadable: &[UnreadableFile],
    ) -> Result<(), CliError> {
        if self.options.json {
            self.json_with_unreadable(shape, value, unreadable)?;
        }
        Ok(())
    }

    /// Says what is left of a saved update run and how to update it. The state stays.
    fn refuse_update_run(
        &mut self,
        state: &ResumeState,
        catalog: &Catalog,
        pending: &[ResumeState],
        unreadable: &[UnreadableFile],
    ) -> Result<Exit, CliError> {
        let text = resume_update_refused(&self.loader, state, catalog);
        self.term.say(&text)?;
        self.document_if_json(JsonShape::States, &pending, unreadable)?;
        // The same stopped update run ends as unfinished when `update` stops it. But the
        // newest state is picked among the readable ones only (`newest_pending`), so a
        // damaged file may have held a newer install state: the refusal is then an
        // incomplete answer, and the published masking rule ("a failure is never masked:
        // when several apply, 1 wins over 7") makes the exit a failure, not unfinished.
        Ok(if unreadable.is_empty() {
            Exit::Unfinished
        } else {
            Exit::Failure
        })
    }

    /// Says which run is picked up, and how many states wait beside it or could not be read.
    fn say_resume_intro(
        &mut self,
        state: &ResumeState,
        catalog: &Catalog,
        waiting: usize,
        damaged: usize,
    ) -> Result<(), CliError> {
        let intro = resume_intro(&self.loader, state, catalog);
        self.term.say(&intro)?;
        if waiting > 1 {
            let text = fl!(self.loader, "resume-others-waiting", count = (waiting - 1));
            self.term.say(&text)?;
        }
        if damaged > 0 {
            // A damaged state never reaches `pending`, so the count above is short by that
            // many: the standard output must say so, whatever the number waiting.
            let text = fl!(self.loader, "resume-some-unreadable", damaged = damaged);
            self.term.say(&text)?;
        }
        self.term.say("")
    }

    /// The sentence for a run with no state to pick up. The plain one is only true when no
    /// saved state was damaged: after a line per damaged state, "nothing" would contradict
    /// the same run.
    fn nothing_to_pick_up(&self, damaged: usize) -> String {
        if damaged == 0 {
            fl!(self.loader, "resume-none")
        } else {
            fl!(self.loader, "resume-all-unreadable", damaged = damaged)
        }
    }

    fn resume_list(
        &mut self,
        pending: &[ResumeState],
        unreadable: &[UnreadableFile],
    ) -> Result<Exit, CliError> {
        let damaged = unreadable.len();
        if self.options.json {
            self.json_with_unreadable(JsonShape::States, &pending, unreadable)?;
            return Ok(Exit::for_answer(damaged));
        }
        if pending.is_empty() {
            let text = self.nothing_to_pick_up(damaged);
            self.term.say(&text)?;
            return Ok(Exit::for_answer(damaged));
        }
        let loaded = self.load_catalog()?;
        let mut rows = vec![vec![
            fl!(self.loader, "table-header-plan"),
            fl!(self.loader, "table-header-stopped"),
            fl!(self.loader, "table-header-reason"),
            fl!(self.loader, "table-header-left"),
        ]];
        rows.extend(
            pending
                .iter()
                .rev()
                .map(|state| resume_row(&self.loader, state, &loaded.catalog)),
        );
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        if damaged > 0 {
            // The list is short and the standard output must say so: the per-state lines
            // go to the other stream.
            let text = fl!(self.loader, "resume-some-unreadable", damaged = damaged);
            self.term.say(&text)?;
        }
        Ok(Exit::for_answer(damaged))
    }

    /// Marks the state as taken up. The run is over by now, so failing to mark it is a
    /// warning and not a failure of the command: the worst outcome is that it is offered
    /// once more, and then every application in it is already installed.
    fn mark_taken_up(&mut self, state: &ResumeState) -> Result<(), CliError> {
        let directory = self.services.locations.receipts.clone();
        if let Err(error) = mark_resume_taken_up(&directory, &state.plan_id) {
            let text = fl!(
                self.loader,
                "install-warning",
                detail = engine_cause_text(&self.loader, &error.cause())
            );
            self.term.problem(&text)?;
        }
        Ok(())
    }
}
