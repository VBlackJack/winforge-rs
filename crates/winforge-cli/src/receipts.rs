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

//! `receipts` and `uninstall`: what past installations did, and taking it off again.
//!
//! Removal runs only what the engine can prove silent. For everything else the engine
//! hands back a command, and this module prints it. It never runs it: an uninstaller that
//! opens a window and waits would hang, and running a published command on somebody's
//! behalf is not this program's call.

use std::path::PathBuf;

use i18n_embed_fl::fl;
use serde::{Deserialize, Serialize};
use winforge_core::detection::{Inventory, UninstallMethod};
use winforge_core::ids::AppId;
use winforge_core::plan::OperationOutcome;
use winforge_core::plan::PlanId;
use winforge_core::receipt::ReceiptEntry;
use winforge_engine::drivers::DEFAULT_INSTALL_TIMEOUT;
use winforge_engine::receipts::{is_plain_plan_id, mark_removed, read_receipt, receipt_path};
use winforge_engine::{RemovalOutcome, StopSignal, remove_entry};

use crate::cli::UninstallArgs;
use crate::data::{StoredReceipt, read_receipts};
use crate::error::CliError;
use crate::exit::Exit;
use crate::query::parse_app_id;
use crate::render::{
    engine_cause_text, receipt_report, receipt_row, removal_blocker_text, table, update_command_ids,
};
use crate::session::{JsonShape, Session};
use crate::unreadable::UnreadableFile;

/// How a removal ended, as `--json` prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalStatus {
    /// The removal ran and succeeded.
    Removed,
    /// The removal ran and failed, or could not start.
    Failed,
    /// Nothing was run: the person has to do it.
    ByHand,
    /// Nothing was run: the receipt records it as removed already.
    AlreadyRemoved,
}

/// What `--json` prints for a removal: what happened to each application reached, and the
/// ones a stop left untouched. The absence of `not_attempted` means nothing was left.
#[derive(Debug, Serialize)]
struct RemovalsPayload<'a> {
    reports: &'a [RemovalReport],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_attempted: Vec<&'a AppId>,
}

/// One application's removal, as `--json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovalReport {
    /// The application.
    pub app_id: AppId,
    /// How it ended.
    pub status: RemovalStatus,
    /// The command to run by hand, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// English on purpose, because this struct is printed by `--json`: for a failure, what the
    /// engine said; for a removal left to the person, the `Display` of the `RemovalBlocker`
    /// from `winforge-core`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Whether the computer has to restart for the removal to finish.
    #[serde(default)]
    pub restart_pending: bool,
}

/// The receipt entry that says how to remove `id`: the newest successful install that the
/// product itself carried out, and only when there is none, the newest one that merely found
/// the application present. A later "already present" entry records no method of its own, so
/// it must not hide the installation that holds one.
fn removal_source(stored: &[StoredReceipt], id: &AppId) -> Option<(PlanId, ReceiptEntry)> {
    let newest = |accept: &dyn Fn(&ReceiptEntry) -> bool| {
        stored
            .iter()
            .rev()
            .filter_map(|item| item.receipt.as_ref().ok())
            // A receipt whose plan identifier is not a plain file name was tampered
            // with: it must never decide what an uninstaller runs.
            .filter(|receipt| is_plain_plan_id(receipt.plan_id.as_str()))
            .find_map(|receipt| {
                receipt
                    .entry(id)
                    .filter(|entry| accept(entry))
                    .map(|entry| (receipt.plan_id.clone(), entry.clone()))
            })
    };
    // An update entry is not a claim of ownership: it must never hide the install entry
    // that holds the removal method.
    let installed = |entry: &ReceiptEntry| {
        entry.kind == winforge_core::plan::OperationKind::Install && entry.outcome.is_success()
    };
    // An installation already removed no longer says how to remove anything: the first pass
    // skips it, and the fallback keeps today's rule unchanged.
    newest(&|entry| {
        installed(entry)
            && entry.removed_at.is_none()
            && !matches!(entry.outcome, OperationOutcome::AlreadyPresent { .. })
    })
    .or_else(|| newest(&installed))
}

/// Whether a plan identifier is safe to turn into a file name. Plan identifiers are
/// timestamps, so anything that could climb out of the receipts folder is not one.
fn is_plain_identifier(text: &str) -> bool {
    is_plain_plan_id(text)
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn receipts_list(&mut self) -> Result<Exit, CliError> {
        let stored = read_receipts(&self.services.locations.receipts)?;
        let mut readable = Vec::new();
        let mut unreadable = Vec::new();
        for item in &stored {
            match &item.receipt {
                Ok(receipt) => readable.push(receipt),
                Err(error) => {
                    unreadable.push(UnreadableFile::new(&item.path, error));
                    let text = fl!(
                        self.loader,
                        "receipts-unreadable",
                        detail = engine_cause_text(&self.loader, &error.cause())
                    );
                    self.term.problem(&text)?;
                }
            }
        }
        let damaged = unreadable.len();
        if self.options.json {
            self.json_with_unreadable(JsonShape::Receipts, &readable, &unreadable)?;
            return Ok(Exit::for_answer(damaged));
        }
        if readable.is_empty() {
            // The plain sentence is only true when no file was damaged: after a line per
            // damaged file, "none yet" would contradict the same run.
            let text = if damaged == 0 {
                fl!(self.loader, "receipts-none")
            } else {
                fl!(self.loader, "receipts-all-unreadable", damaged = damaged)
            };
            self.term.say(&text)?;
            return Ok(Exit::for_answer(damaged));
        }
        let mut rows = vec![vec![
            fl!(self.loader, "table-header-plan"),
            fl!(self.loader, "table-header-started"),
            fl!(self.loader, "table-header-result"),
        ]];
        rows.extend(
            readable
                .iter()
                .rev()
                .map(|receipt| receipt_row(&self.loader, receipt)),
        );
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        if damaged > 0 {
            // The table is short and the standard output must say so: the per-file lines
            // go to the other stream.
            let text = fl!(self.loader, "receipts-some-unreadable", damaged = damaged);
            self.term.say(&text)?;
        }
        Ok(Exit::for_answer(damaged))
    }

    pub(crate) fn receipts_show(&mut self, plan_id: &str) -> Result<Exit, CliError> {
        if !is_plain_identifier(plan_id) {
            return Err(CliError::ReceiptNotFound(plan_id.to_owned()));
        }
        let path = receipt_path(
            &self.services.locations.receipts,
            &PlanId::from_text(plan_id),
        )?;
        if !path.is_file() {
            return Err(CliError::ReceiptNotFound(plan_id.to_owned()));
        }
        let receipt = read_receipt(&path)?;
        if self.options.json {
            self.json(JsonShape::Receipt, &receipt)?;
        } else {
            let report = receipt_report(&self.loader, &receipt);
            self.term.data(&report)?;
        }
        Ok(Exit::Success)
    }

    /// Says, on the error stream, each receipt file of `stored` that could not be read and is
    /// not in `said` yet, and records it there, so that a file is named once however many
    /// times this runs. It speaks after every read of the receipts and never counts: one line
    /// per file, each with its own cause, so that no statement can be contradicted by a later
    /// read.
    fn say_unreadable_receipts(
        &mut self,
        stored: &[StoredReceipt],
        said: &mut Vec<PathBuf>,
    ) -> Result<(), CliError> {
        for item in stored {
            if let Err(error) = &item.receipt
                && !said.contains(&item.path)
            {
                let text = fl!(
                    self.loader,
                    "uninstall-receipt-unreadable",
                    detail = engine_cause_text(&self.loader, &error.cause())
                );
                self.term.problem(&text)?;
                said.push(item.path.clone());
            }
        }
        Ok(())
    }

    /// Says what each entry will undergo, before the question and on a `--yes` run too.
    fn say_uninstall_list(&mut self, entries: &[(PlanId, ReceiptEntry)]) -> Result<(), CliError> {
        let heading = fl!(self.loader, "uninstall-list");
        self.term.say(&heading)?;
        for (_, entry) in entries {
            let line = match listed_removal(entry) {
                ListedRemoval::Registered(registered) => fl!(
                    self.loader,
                    "uninstall-entry-registered",
                    name = entry.app_name.clone(),
                    registered = registered.to_owned()
                ),
                ListedRemoval::Unattended => fl!(
                    self.loader,
                    "uninstall-entry-unattended",
                    name = entry.app_name.clone()
                ),
                ListedRemoval::ByHand => fl!(
                    self.loader,
                    "uninstall-entry-by-hand",
                    name = entry.app_name.clone()
                ),
                ListedRemoval::ByHandNoCommand => fl!(
                    self.loader,
                    "uninstall-entry-by-hand-none",
                    name = entry.app_name.clone()
                ),
                ListedRemoval::AlreadyRemoved => fl!(
                    self.loader,
                    "uninstall-entry-already-removed",
                    name = entry.app_name.clone()
                ),
            };
            self.term.say(&line)?;
        }
        Ok(())
    }

    pub(crate) fn uninstall(&mut self, args: &UninstallArgs) -> Result<Exit, CliError> {
        let ids: Vec<AppId> = args
            .apps
            .iter()
            .map(|text| parse_app_id(text))
            .collect::<Result<_, _>>()?;
        let stored = read_receipts(&self.services.locations.receipts)?;
        // Said before anything is decided, whether or not a removal goes ahead, like
        // `resume` does: a file that cannot be read may be the one holding the removal
        // method, or a more recent installation than the one chosen below.
        let mut said: Vec<PathBuf> = Vec::new();
        self.say_unreadable_receipts(&stored, &mut said)?;

        // The most recent receipt that records the application as installed is the one
        // that says how to remove it. Every name is resolved before anything is removed,
        // so one unknown name stops the run instead of half of it.
        let mut entries: Vec<(PlanId, ReceiptEntry)> = Vec::new();
        for id in &ids {
            let found = removal_source(&stored, id);
            match found {
                Some((plan_id, entry)) => entries.push((plan_id, entry.clone())),
                None => {
                    return Err(CliError::NoReceiptFor {
                        id: id.to_string(),
                        unreadable: !said.is_empty(),
                    });
                }
            }
        }

        // Said before the prompt, and also on a `--yes` run, so that the user can see which
        // Windows entry a recorded method will act on and catch a wrong pick.
        self.say_uninstall_list(&entries)?;

        if !args.yes {
            let prompt = fl!(
                self.loader,
                "uninstall-confirm",
                count = entries.len(),
                hint = fl!(self.loader, "prompt-hint")
            );
            if !self.ask_yes(&prompt)? {
                let text = fl!(self.loader, "uninstall-declined");
                self.term.say(&text)?;
                return Ok(Exit::Declined);
            }
        }

        self.lock_for_run()?;
        // Read again under the lock: another run may have removed an entry since the first
        // read, and what it recorded decides what this one does to it.
        let stored = read_receipts(&self.services.locations.receipts)?;
        // The read that decides is the one under the lock: a file that became unreadable since
        // the first read is said now, before the removal starts, so that no removal runs on a
        // picture the deciding read contradicts. Files already said are not repeated.
        // Unlike the first call, the result is discarded: the lock is held and a removal may
        // follow, so a closed pipe must not stop it, as in `remove_entries`. The first call
        // speaks before anything is engaged, where failing to speak is still harmless to stop on.
        let _ = self.say_unreadable_receipts(&stored, &mut said);
        let entries: Vec<(PlanId, ReceiptEntry)> = ids
            .iter()
            .zip(entries)
            .map(|(id, before)| removal_source(&stored, id).unwrap_or(before))
            .collect();

        // Armed only now: a press while the question was on screen ended the program, which is
        // what whoever pressed meant.
        let stop = self
            .services
            .stop
            .arm(fl!(self.loader, "uninstall-stop-requested"));
        let reports = self.remove_entries(&entries, stop.as_ref())?;
        let left = entries.get(reports.len()..).unwrap_or_default();
        if !left.is_empty() {
            let line = self.not_attempted_line(left);
            self.term.say(&line)?;
        }
        if self.options.json {
            let payload = RemovalsPayload {
                reports: &reports,
                not_attempted: left.iter().map(|(_, entry)| &entry.app_id).collect(),
            };
            self.json(JsonShape::Removals, &payload)?;
        }
        // A failure is never masked. A stop leaves entries unattempted, and that says more than
        // a manual step, because removing what is left presents the manual step again.
        let failed = reports
            .iter()
            .any(|report| report.status == RemovalStatus::Failed);
        let by_hand = reports
            .iter()
            .any(|report| report.status == RemovalStatus::ByHand);
        Ok(if failed {
            Exit::Failure
        } else if !left.is_empty() {
            Exit::Unfinished
        } else if by_hand {
            Exit::ManualStep
        } else {
            Exit::Success
        })
    }

    /// Removes each entry in turn and returns what happened to those it reached.
    ///
    /// The signal is read before every entry, the first included, and never in the middle of
    /// one: a removal that has started runs to its end, so the entries after the stop are the
    /// ones never attempted. With a single entry that first read is the only one that can
    /// decide, which is why it is not skipped.
    fn remove_entries(
        &mut self,
        entries: &[(PlanId, ReceiptEntry)],
        stop: &dyn StopSignal,
    ) -> Result<Vec<RemovalReport>, CliError> {
        let mut reports = Vec::with_capacity(entries.len());
        for (index, (plan_id, entry)) in entries.iter().enumerate() {
            if stop.stop_requested() {
                break;
            }
            // Said before the removal, because an uninstaller can run for a long time and
            // whoever asks for a stop needs to know which application it is waiting for.
            // Progress is best effort: a closed pipe must not stop a removal, so the result of
            // this write is discarded. The result lines are not, because they are the answer.
            let text = fl!(
                self.loader,
                "uninstall-progress-started",
                index = (index + 1),
                total = entries.len(),
                name = entry.app_name.clone()
            );
            let _ = self.term.say(&text);
            let outcome = remove_entry(
                entry,
                &self.services.drivers,
                DEFAULT_INSTALL_TIMEOUT,
                self.services.elevated,
            );
            if matches!(outcome, RemovalOutcome::Removed { .. }) {
                // Recorded on the receipt so that a second `uninstall` does not try again.
                // The removal happened, so failing to write it down is a warning.
                let directory = self.services.locations.receipts.clone();
                if let Err(error) =
                    mark_removed(&directory, plan_id, &entry.app_id, jiff::Timestamp::now())
                {
                    let text = fl!(
                        self.loader,
                        "install-warning",
                        detail = engine_cause_text(&self.loader, &error.cause())
                    );
                    self.term.problem(&text)?;
                }
            }
            reports.push(self.describe_removal(entry, outcome)?);
        }
        Ok(reports)
    }

    /// Names the applications a stop left unattempted, with the command that finishes the
    /// job. Running the same command again is safe: the ones already removed come back as
    /// removed and cost nothing, so the names are the whole of the state to carry over.
    fn not_attempted_line(&self, left: &[(PlanId, ReceiptEntry)]) -> String {
        let ids: Vec<AppId> = left.iter().map(|(_, entry)| entry.app_id.clone()).collect();
        let names: Vec<&str> = left
            .iter()
            .map(|(_, entry)| entry.app_name.as_str())
            .collect();
        fl!(
            self.loader,
            "uninstall-stopped-left",
            count = left.len(),
            apps = names.join(", "),
            ids = update_command_ids(&ids)
        )
    }

    /// Says what a removal did. When the engine returns a command instead of running one,
    /// it is printed plainly on a line of its own, ready to copy, and nothing more is done
    /// with it.
    fn describe_removal(
        &mut self,
        entry: &ReceiptEntry,
        outcome: RemovalOutcome,
    ) -> Result<RemovalReport, CliError> {
        let name = entry.app_name.clone();
        match outcome {
            RemovalOutcome::Removed {
                restart_pending, ..
            } => {
                let text = fl!(self.loader, "uninstall-removed", name = name);
                self.term.say(&text)?;
                if restart_pending {
                    let text = fl!(self.loader, "uninstall-restart-pending");
                    self.term.say(&text)?;
                }
                Ok(RemovalReport {
                    app_id: entry.app_id.clone(),
                    status: RemovalStatus::Removed,
                    command: None,
                    message: None,
                    restart_pending,
                })
            }
            RemovalOutcome::AlreadyRemoved { removed_at } => {
                let text = fl!(
                    self.loader,
                    "uninstall-already-removed",
                    name = name,
                    moment = removed_at.strftime("%Y-%m-%d %H:%M:%S").to_string()
                );
                self.term.say(&text)?;
                Ok(RemovalReport {
                    app_id: entry.app_id.clone(),
                    status: RemovalStatus::AlreadyRemoved,
                    command: None,
                    message: None,
                    restart_pending: false,
                })
            }
            RemovalOutcome::Failed { message, .. } => {
                let text = fl!(
                    self.loader,
                    "uninstall-failed",
                    name = name,
                    detail = message.clone()
                );
                self.term.problem(&text)?;
                Ok(RemovalReport {
                    app_id: entry.app_id.clone(),
                    status: RemovalStatus::Failed,
                    command: None,
                    message: Some(message),
                    restart_pending: false,
                })
            }
            RemovalOutcome::ShowToUser { command, blocker } => {
                let text = fl!(
                    self.loader,
                    "uninstall-by-hand",
                    name = name.clone(),
                    reason = removal_blocker_text(&self.loader, &blocker)
                );
                self.term.say(&text)?;
                if let Some(command) = &command {
                    let text = fl!(self.loader, "uninstall-by-hand-command");
                    self.term.say(&text)?;
                    self.term.say(&format!("    {command}"))?;
                } else {
                    let text = fl!(self.loader, "uninstall-by-hand-none", name = name);
                    self.term.say(&text)?;
                }
                Ok(RemovalReport {
                    app_id: entry.app_id.clone(),
                    status: RemovalStatus::ByHand,
                    command,
                    // The report is machine-readable, so it stays English whatever the language.
                    message: Some(blocker.to_string()),
                    restart_pending: false,
                })
            }
        }
    }
}

/// What a listed entry will really undergo when the run goes ahead.
enum ListedRemoval<'a> {
    /// An unattended method acts on the Windows entry this program named and recorded.
    Registered(&'a str),
    /// An unattended method runs, with no Windows entry of ours to name.
    Unattended,
    /// The method is never run unattended: the recorded command is shown, nothing is removed.
    ByHand,
    /// Nothing is run and no command was recorded to show: the method is `None`, or the
    /// entry carries no uninstall record at all.
    ByHandNoCommand,
    /// The receipt already records the removal: nothing will be done.
    AlreadyRemoved,
}

/// Decides which line the listing says about an entry.
///
/// The checks follow `remove_entry` in the same order, but they are not a copy of it:
/// `remove_entry` also screens the operation kind and the outcome, and this function does
/// not. The listing agrees with what then happens only because the caller already keeps
/// exactly the successful install entries before it builds the list.
///
/// Only the Windows Installer product code and the published quiet command act on a
/// registration THIS PROGRAM named and recorded; a package manager removes by its own
/// identifier, so it is listed as an unattended method without a name.
fn listed_removal(entry: &ReceiptEntry) -> ListedRemoval<'_> {
    if entry.removed_at.is_some() {
        return ListedRemoval::AlreadyRemoved;
    }
    let Some(record) = entry.uninstall.as_ref() else {
        return ListedRemoval::ByHandNoCommand;
    };
    // No wildcard: a new method must be classified here, or this does not compile.
    match (&record.method, record.registered_as.as_deref()) {
        (UninstallMethod::None, _) => ListedRemoval::ByHandNoCommand,
        (UninstallMethod::Manual { .. }, _) => ListedRemoval::ByHand,
        (
            UninstallMethod::WindowsInstaller { .. } | UninstallMethod::QuietCommand { .. },
            Some(registered),
        ) => ListedRemoval::Registered(registered),
        (UninstallMethod::WindowsInstaller { .. } | UninstallMethod::QuietCommand { .. }, None)
        | (UninstallMethod::PackageManager { .. }, _) => ListedRemoval::Unattended,
    }
}
