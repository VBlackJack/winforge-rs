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

//! The third place: watching it happen.
//!
//! Downloads and installations are different stages and look different. Several rows download
//! at once; exactly one installs at a time. A bar moves only on something measured: bytes
//! received, or applications finished. An installer gives no measure, so while one runs the row
//! says in words that it is running.

use iced::widget::{Column, column, container, progress_bar, row, scrollable, space, text};
use iced::{Element, Length};

use crate::app::{App, Message, Place, Row, RowState, RunState};
use crate::i18n::fl;
use crate::texts::{
    download_progress, engine_cause, log_line, outcome_detail, source_label, state_word,
};
use crate::widgets::{
    Emphasis, LOG_TEXT, SMALL_TEXT, SPACING, STATE_WIDTH, action, boxed, heading, note,
};

/// How tall the log pane is when it is open.
const LOG_HEIGHT: f32 = 180.0;

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let Some(run) = app.run() else {
        return column![
            heading(fl!("progress-heading")),
            text(fl!("progress-no-run"))
        ]
        .spacing(SPACING)
        .into();
    };
    column![
        header(run),
        scrollable(
            Column::with_children(run.rows.iter().map(row_view))
                .spacing(SPACING)
                .width(Length::Fill)
                .padding([0, 12])
        )
        .height(Length::Fill),
        log_pane(run),
    ]
    .spacing(SPACING)
    .into()
}

/// The sentence and the bar that say how far the run is, and the one way to stop it.
fn header(run: &RunState) -> Element<'_, Message> {
    let total = run.rows.len();
    let failed = run.failed();
    let sentence = if failed == 0 {
        fl!("progress-summary", done = run.finished, total = total)
    } else {
        fl!(
            "progress-summary-failed",
            done = run.finished,
            total = total,
            failed = failed
        )
    };
    let unverified = run.unverified();
    let sentence = if unverified == 0 {
        sentence
    } else {
        fl!(
            "progress-summary-unverified",
            summary = sentence,
            count = unverified
        )
    };
    #[allow(
        clippy::cast_precision_loss,
        reason = "a count of applications is far inside f32's exact integers"
    )]
    let bar = progress_bar(0.0..=(total.max(1) as f32), run.finished as f32);

    let control: Element<'_, Message> = if !run.is_running() {
        action(
            fl!("progress-see-afterwards"),
            Some(Message::Navigate(Place::Afterwards)),
            Emphasis::Primary,
        )
    } else if run.cancel_requested {
        let left = run
            .rows
            .iter()
            .filter(|row| {
                matches!(
                    row.state,
                    RowState::Waiting | RowState::Downloading { .. } | RowState::Downloaded
                )
            })
            .count();
        column![
            action(fl!("progress-stopping"), None, Emphasis::Secondary),
            note(fl!("progress-stopping-left", count = left)),
        ]
        .spacing(SPACING)
        .into()
    } else {
        action(
            fl!("progress-cancel"),
            Some(Message::Cancel),
            Emphasis::Secondary,
        )
    };

    column![
        heading(fl!("progress-heading")),
        text(sentence),
        bar,
        note(fl!("progress-stages-note")),
        control,
    ]
    .spacing(SPACING)
    .into()
}

/// One application: how it is called, what it is doing, and what can be measured of it.
fn row_view(row: &Row) -> Element<'_, Message> {
    let title = fl!(
        "progress-row-title",
        name = row.name.as_str(),
        source = source_label(row.source)
    );
    let mut lines: Column<'_, Message> = column![text(title)].spacing(2);
    match &row.state {
        RowState::Downloading { done, total } => {
            if let Some(total) = total.filter(|total| *total > 0) {
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "the bar needs a fraction, not an exact byte count"
                )]
                let bar = progress_bar(0.0..=(total as f32), (*done).min(total) as f32);
                lines = lines.push(bar);
            }
            lines = lines.push(note(download_progress(*done, *total)));
        }
        RowState::Installing => {
            lines = lines.push(note(fl!("state-installing-note")));
        }
        RowState::Checking { attempt } => {
            lines = lines.push(note(fl!("state-checking-note", attempt = (*attempt))));
        }
        RowState::Finished(outcome) => {
            if let Some(detail) = outcome_detail(outcome) {
                lines = lines.push(note(detail));
            }
        }
        RowState::DownloadFailed(cause) => {
            lines = lines.push(note(engine_cause(cause)));
        }
        RowState::Waiting
        | RowState::Downloaded
        | RowState::Retrying { .. }
        | RowState::NotAttempted => {}
    }
    let content = row![
        container(text(state_word(&row.state)).size(SMALL_TEXT)).width(STATE_WIDTH),
        lines
    ]
    .spacing(SPACING);
    // The installation that is running is boxed: of all the rows it is the only one that is.
    if matches!(
        row.state,
        RowState::Installing | RowState::Checking { .. } | RowState::Retrying { .. }
    ) {
        boxed(content)
    } else {
        content.into()
    }
}

/// The log, collapsed until it is opened, and opening it stops nothing.
fn log_pane(run: &RunState) -> Element<'_, Message> {
    let label = if run.log_open {
        fl!("progress-log-hide")
    } else {
        fl!("progress-log-show")
    };
    let toggle = action(label, Some(Message::LogToggled), Emphasis::Plain);
    if !run.log_open {
        return toggle;
    }
    let lines = Column::with_children(
        run.log
            .iter()
            .map(|line| text(log_line(line)).size(LOG_TEXT).into()),
    )
    .spacing(2);
    column![
        row![toggle, space::horizontal()],
        boxed(scrollable(lines).height(LOG_HEIGHT).width(Length::Fill)),
    ]
    .spacing(SPACING)
    .into()
}
