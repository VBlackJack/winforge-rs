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

//! The fourth place: what the run left, read from its receipt.

use iced::widget::{Column, column, row, scrollable, text};
use iced::{Element, Length};
use winforge_core::plan::{OperationKind, OperationOutcome};

use crate::app::{AFTERWARDS_LIST, AFTERWARDS_PRIMARY, App, Message, RunState};
use crate::i18n::fl;
use crate::texts::{self, outcome_detail, skip_reason};
use crate::widgets::{
    Emphasis, SPACING, Tone, action, action_with_id, boxed, group_title, heading, note, toned,
};
use crate::worker::{EndKind, RunEnd};

/// One application in one of the groups.
struct Entry {
    name: String,
    detail: Option<String>,
}

/// What the run left, sorted into the groups the page shows.
#[derive(Default)]
struct Groups {
    installed: Vec<Entry>,
    /// Updates whose newer version was read afterwards, restart pending or not.
    updated: Vec<Entry>,
    /// Updates that ran and could not be judged: neither a success nor a failure, so they
    /// get a group of their own and never land under "installed" or "failed".
    unverified: Vec<Entry>,
    present: Vec<Entry>,
    failed: Vec<Entry>,
    left_out: Vec<Entry>,
}

/// Sorts the receipt, and what the plan skipped before it began, into groups.
fn groups(app: &App, run: &RunState, end: &RunEnd) -> Groups {
    let mut groups = Groups::default();
    for entry in &end.receipt.entries {
        let mut detail = outcome_detail(&entry.outcome);
        if matches!(
            entry.outcome,
            OperationOutcome::InstalledPendingRestart { .. }
        ) {
            // Name the restart on the application's own line, not only in the banner above.
            let restart = fl!("after-entry-restart-needed");
            detail = Some(match detail {
                Some(text) => format!("{text} {restart}"),
                None => restart,
            });
        }
        let item = Entry {
            name: entry.app_name.clone(),
            detail,
        };
        match &entry.outcome {
            OperationOutcome::Installed { .. }
            | OperationOutcome::InstalledPendingRestart { .. } => groups.installed.push(item),
            OperationOutcome::Updated { .. } | OperationOutcome::UpdatedPendingRestart { .. } => {
                groups.updated.push(item);
            }
            OperationOutcome::UpdateUnverified { .. } => groups.unverified.push(item),
            OperationOutcome::AlreadyPresent { .. } => groups.present.push(item),
            OperationOutcome::ReportedButNotDetected { .. }
            | OperationOutcome::Failed { .. }
            | OperationOutcome::UpdateDidNotMove { .. }
            | OperationOutcome::UpdateMovedBackwards { .. }
            // The application is gone: the worst result a run can have, so it is listed with
            // the failures and never with the updates that could not be judged.
            | OperationOutcome::UpdatedButNotDetected { .. } => {
                groups.failed.push(item);
            }
            OperationOutcome::Skipped { .. } => groups.left_out.push(item),
        }
    }
    for skipped in &run.plan.skipped {
        let name = app
            .catalog
            .application(&skipped.app_id)
            .map_or_else(|| skipped.app_id.to_string(), |found| found.name.clone());
        let item = Entry {
            name,
            detail: Some(skip_reason(&skipped.reason)),
        };
        if matches!(
            skipped.reason,
            winforge_core::plan::SkipReason::AlreadyPresent { .. }
        ) {
            groups.present.push(item);
        } else {
            groups.left_out.push(item);
        }
    }
    for name in app.left_by_last_run() {
        groups.left_out.push(Entry {
            name: name.clone(),
            detail: Some(match run.kind() {
                OperationKind::Install => fl!("after-left-for-unelevated-reason"),
                OperationKind::Update => fl!("after-left-for-unelevated-reason-update"),
            }),
        });
    }
    for id in &end.remaining {
        let name = run
            .rows
            .iter()
            .find(|row| row.app_id == *id)
            .map_or_else(|| id.to_string(), |row| row.name.clone());
        groups.left_out.push(Entry {
            name,
            detail: Some(fl!("after-not-attempted")),
        });
    }
    groups
}

/// The sentence that counts what the run did.
///
/// An update run has no installs to count, so it gets the sentence that counts updates. The
/// kind comes from the plan and is passed in: inferring it from which groups happen to be
/// empty would give an update run in which every outcome failed the install sentence.
fn summary_line(kind: OperationKind, groups: &Groups) -> String {
    match kind {
        OperationKind::Install => fl!(
            "after-summary",
            installed = groups.installed.len(),
            present = groups.present.len(),
            failed = groups.failed.len()
        ),
        OperationKind::Update => fl!(
            "after-summary-update",
            updated = groups.updated.len(),
            unverified = groups.unverified.len(),
            failed = groups.failed.len()
        ),
    }
}

/// The heading of the group of applications the run left out, in the vocabulary of what was
/// done: for an update, an application is left out of the run and is not "not installed".
fn left_out_heading(kind: OperationKind, count: usize) -> String {
    match kind {
        OperationKind::Install => fl!("after-group-left-out", count = count),
        OperationKind::Update => fl!("after-group-left-out-update", count = count),
    }
}

/// The banner that asks for a restart, in the vocabulary of what was done.
fn restart_banner(kind: OperationKind) -> String {
    match kind {
        OperationKind::Install => fl!("after-restart-pending"),
        OperationKind::Update => fl!("after-restart-pending-update"),
    }
}

/// The sentence that says a run did not get through its plan, in the vocabulary of what was
/// done. `None` for a run that did.
fn end_sentence(kind: OperationKind, end: &EndKind, left: usize) -> Option<String> {
    Some(match (end, kind) {
        (EndKind::Completed, _) => return None,
        (EndKind::Cancelled, OperationKind::Install) => fl!("after-cancelled", count = left),
        (EndKind::Cancelled, OperationKind::Update) => {
            fl!("after-cancelled-update", count = left)
        }
        (EndKind::RestartStarted { .. }, OperationKind::Install) => {
            fl!("after-restart-started", count = left)
        }
        (EndKind::RestartStarted { .. }, OperationKind::Update) => {
            fl!("after-restart-started-update", count = left)
        }
        (EndKind::Aborted(cause), OperationKind::Install) => fl!(
            "after-aborted",
            detail = texts::abort_cause(cause),
            count = left
        ),
        (EndKind::Aborted(cause), OperationKind::Update) => fl!(
            "after-aborted-update",
            detail = texts::abort_cause(cause),
            count = left
        ),
    })
}

/// The sentence naming what the elevated copy left for an unelevated run, when it left any.
fn left_for_unelevated_banner<'a>(app: &App, banners: Column<'a, Message>) -> Column<'a, Message> {
    let names = app.left_by_last_run();
    if names.is_empty() {
        return banners;
    }
    let mut lines: Column<'a, Message> =
        column![text(fl!("after-left-for-unelevated", count = names.len()))].spacing(2);
    for name in names {
        lines = lines.push(note(name.clone()));
    }
    banners.push(boxed(lines))
}

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let Some((run, end)) = app
        .run()
        .and_then(|run| run.end.as_deref().map(|end| (run, end)))
    else {
        return column![heading(fl!("after-heading")), text(fl!("after-no-run"))]
            .spacing(SPACING)
            .into();
    };
    let groups = groups(app, run, end);
    let kind = run.kind();

    let summary = summary_line(kind, &groups);
    let mut banners: Column<'_, Message> = column![].spacing(SPACING);
    if end.receipt.restart_pending() {
        banners = banners.push(boxed(text(restart_banner(kind))));
    }
    banners = left_for_unelevated_banner(app, banners);
    if let Some(sentence) = end_sentence(kind, &end.kind, end.remaining.len()) {
        banners = banners.push(boxed(text(sentence)));
    }
    for warning in &end.warnings {
        banners = banners.push(boxed(text(fl!(
            "after-warning",
            detail = texts::run_warning(warning)
        ))));
    }

    let mut list: Column<'_, Message> = Column::new().spacing(SPACING).width(Length::Fill);
    list = push_group(
        list,
        Tone::Danger,
        fl!("after-group-failed", count = groups.failed.len()),
        groups.failed,
    );
    list = push_group(
        list,
        Tone::Success,
        fl!("after-group-installed", count = groups.installed.len()),
        groups.installed,
    );
    list = push_group(
        list,
        Tone::Success,
        fl!("after-group-updated", count = groups.updated.len()),
        groups.updated,
    );
    list = push_group(
        list,
        Tone::Attention,
        fl!("after-group-unverified", count = groups.unverified.len()),
        groups.unverified,
    );
    list = push_group(
        list,
        Tone::Neutral,
        fl!("after-group-present", count = groups.present.len()),
        groups.present,
    );
    list = push_group(
        list,
        Tone::Neutral,
        left_out_heading(kind, groups.left_out.len()),
        groups.left_out,
    );

    let buttons = button_row(app, kind, end);

    // The heading and the sentences above the list scroll with it: the banners are not bounded
    // (a restart notice, a line for each application left out of an unelevated run, the end
    // sentence and a box for each warning), and what stays fixed takes room from the list and
    // from the buttons below it. The buttons are the one thing that keeps its place, so a
    // window too short for all of it gives up the list's room and never theirs.
    let body: Column<'_, Message> =
        column![heading(fl!("after-heading")), text(summary), banners, list]
            .spacing(SPACING)
            .width(Length::Fill)
            .padding([0, 12]);
    column![
        scrollable(body).id(AFTERWARDS_LIST).height(Length::Fill),
        buttons,
    ]
    .spacing(SPACING)
    .into()
}

/// The buttons under the list, in the order of the page. The first of them is the one the page
/// opens on, so it carries the name that says so, whichever it turns out to be.
fn button_row<'a>(app: &App, kind: OperationKind, end: &RunEnd) -> Element<'a, Message> {
    let mut buttons: Vec<(String, Message, Emphasis)> = Vec::new();
    // A profile is a selection of applications to install. An update run read none, so there
    // is nothing of it to save.
    // The elevated copy may run as another account, whose documents folder is not the person's,
    // so it saves nothing.
    if kind == OperationKind::Install && app.can_edit_profiles() {
        buttons.push((
            fl!("after-save-profile"),
            Message::SaveProfile,
            Emphasis::Primary,
        ));
    }
    // The button shows the folder the receipt is in, where the logs and the kept file are: the
    // page already tells what happened. No receipt, no button: a run that wrote none has
    // nothing of it in the folder.
    if end.receipt_path.is_some() {
        buttons.push((
            fl!("banner-show-folder"),
            Message::OpenReceipt,
            Emphasis::Secondary,
        ));
    }
    // After a run of updates the way on is to ask again, not to choose applications.
    let start_over = match kind {
        OperationKind::Install => fl!("after-start-over"),
        OperationKind::Update => fl!("after-start-over-update"),
    };
    buttons.push((start_over, Message::StartOver, Emphasis::Secondary));
    let mut row_of_buttons = row![].spacing(SPACING);
    for (index, (label, message, emphasis)) in buttons.into_iter().enumerate() {
        row_of_buttons = row_of_buttons.push(if index == 0 {
            action_with_id(label, Some(message), emphasis, AFTERWARDS_PRIMARY)
        } else {
            action(label, Some(message), emphasis)
        });
    }
    row_of_buttons.wrap().into()
}

/// A group with its heading, left out entirely when it is empty.
///
/// The tone is the verdict of the group, said by its title first: a group that was not verified
/// is never given the danger tone, because it is not a failure.
fn push_group<'a>(
    list: Column<'a, Message>,
    tone: Tone,
    title: String,
    entries: Vec<Entry>,
) -> Column<'a, Message> {
    if entries.is_empty() {
        return list;
    }
    let mut group: Column<'a, Message> = column![group_title(title)].spacing(4);
    for entry in entries {
        let mut lines: Column<'a, Message> = column![text(entry.name)].spacing(2);
        if let Some(detail) = entry.detail {
            lines = lines.push(note(detail));
        }
        group = group.push(lines);
    }
    list.push(toned(tone, group))
}

#[cfg(test)]
mod tests {
    use super::{Entry, Groups, restart_banner, summary_line};
    use winforge_core::plan::OperationKind;

    fn entry(name: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            detail: None,
        }
    }

    #[test]
    fn an_update_run_in_which_everything_failed_still_gets_the_update_sentence() {
        // The kind is the plan's, not a guess from which groups are empty: with nothing
        // updated and nothing unverified, an inference would have printed the install
        // sentence for an update run.
        let groups = Groups {
            failed: vec![entry("7-Zip"), entry("Firefox")],
            ..Groups::default()
        };
        assert_eq!(
            summary_line(OperationKind::Update, &groups),
            "0 updated, 0 not verified, 2 failed"
        );
        assert_eq!(
            summary_line(OperationKind::Install, &groups),
            "0 installed, 0 already present, 2 failed"
        );
    }

    #[test]
    fn the_restart_banner_speaks_of_what_was_done() {
        assert!(restart_banner(OperationKind::Update).contains("updates"));
        assert!(!restart_banner(OperationKind::Update).contains("installations"));
        assert!(restart_banner(OperationKind::Install).contains("installations"));
    }
}
