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
use winforge_core::plan::OperationOutcome;

use crate::app::{App, Message, RunState};
use crate::i18n::fl;
use crate::texts::{outcome_detail, skip_reason};
use crate::widgets::{Emphasis, SPACING, action, boxed, heading, note};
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
    present: Vec<Entry>,
    failed: Vec<Entry>,
    left_out: Vec<Entry>,
}

/// Sorts the receipt, and what the plan skipped before it began, into groups.
fn groups(app: &App, run: &RunState, end: &RunEnd) -> Groups {
    let mut groups = Groups::default();
    for entry in &end.receipt.entries {
        let item = Entry {
            name: entry.app_name.clone(),
            detail: outcome_detail(&entry.outcome),
        };
        match &entry.outcome {
            OperationOutcome::Installed { .. }
            | OperationOutcome::InstalledPendingRestart { .. } => groups.installed.push(item),
            OperationOutcome::AlreadyPresent { .. } => groups.present.push(item),
            OperationOutcome::ReportedButNotDetected { .. } | OperationOutcome::Failed { .. } => {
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

    let summary = fl!(
        "after-summary",
        installed = groups.installed.len(),
        present = groups.present.len(),
        failed = groups.failed.len()
    );
    let mut banners: Column<'_, Message> = column![].spacing(SPACING);
    if end.receipt.restart_pending() {
        banners = banners.push(boxed(text(fl!("after-restart-pending"))));
    }
    let left = end.remaining.len();
    match &end.kind {
        EndKind::Completed => {}
        EndKind::Cancelled => {
            banners = banners.push(boxed(text(fl!("after-cancelled", count = left))));
        }
        EndKind::RestartStarted { .. } => {
            banners = banners.push(boxed(text(fl!("after-restart-started", count = left))));
        }
        EndKind::Aborted(detail) => {
            banners = banners.push(boxed(text(fl!(
                "after-aborted",
                detail = detail.as_str(),
                count = left
            ))));
        }
    }
    for warning in &end.warnings {
        banners = banners.push(boxed(text(fl!("after-warning", detail = warning.as_str()))));
    }

    let mut list: Column<'_, Message> = Column::new().spacing(SPACING).width(Length::Fill);
    list = push_group(
        list,
        fl!("after-group-failed", count = groups.failed.len()),
        groups.failed,
    );
    list = push_group(
        list,
        fl!("after-group-installed", count = groups.installed.len()),
        groups.installed,
    );
    list = push_group(
        list,
        fl!("after-group-present", count = groups.present.len()),
        groups.present,
    );
    list = push_group(
        list,
        fl!("after-group-left-out", count = groups.left_out.len()),
        groups.left_out,
    );

    let buttons = row![
        action(
            fl!("after-save-profile"),
            Some(Message::SaveProfile),
            Emphasis::Primary
        ),
        action(
            fl!("after-open-receipt"),
            Some(Message::OpenReceipt),
            Emphasis::Secondary
        ),
        action(
            fl!("after-start-over"),
            Some(Message::StartOver),
            Emphasis::Secondary
        ),
    ]
    .spacing(SPACING)
    .wrap();

    column![
        heading(fl!("after-heading")),
        text(summary),
        banners,
        scrollable(list).height(Length::Fill),
        buttons,
    ]
    .spacing(SPACING)
    .into()
}

/// A group with its heading, left out entirely when it is empty.
fn push_group<'a>(
    list: Column<'a, Message>,
    title: String,
    entries: Vec<Entry>,
) -> Column<'a, Message> {
    if entries.is_empty() {
        return list;
    }
    let mut group: Column<'a, Message> = column![text(title)].spacing(4);
    for entry in entries {
        let mut lines: Column<'a, Message> = column![text(entry.name)].spacing(2);
        if let Some(detail) = entry.detail {
            lines = lines.push(note(detail));
        }
        group = group.push(lines);
    }
    list.push(boxed(group))
}
