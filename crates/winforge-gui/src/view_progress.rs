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
use winforge_core::plan::OperationKind;

use crate::app::{
    App, Message, PROGRESS_CONTROL, PROGRESS_LOG, PROGRESS_ROWS, Place, Row, RowState, RunState,
};
use crate::focus::focusable;
use crate::i18n::fl;
use crate::scroll::{ScrollKey, Seen};
use crate::texts::{
    checking_note, download_progress, engine_cause, log_line_for, outcome_detail, retry_note,
    running_note, source_label, state_word_for,
};
use crate::widgets::{
    Emphasis, LOG_TEXT, SMALL_TEXT, SPACING, STATE_WIDTH, action, action_with_id, boxed, heading,
    kept_action_with_id, note,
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
    let kind = run.kind();
    column![
        header(run, kind, app.is_closing()),
        scrollable(
            Column::with_children(run.rows.iter().map(|row| row_view(row, kind)))
                .spacing(SPACING)
                .width(Length::Fill)
                .padding([0, 12])
        )
        .id(PROGRESS_ROWS)
        .height(Length::Fill),
        log_pane(run, kind),
    ]
    .spacing(SPACING)
    .into()
}

/// What replaces the Stop button once it was pressed: that it is stopping, how many are left,
/// and when the window is closing, that it closes by itself and how to quit at once.
fn stopping_control(run: &RunState, kind: OperationKind, closing: bool) -> Element<'_, Message> {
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
    let (stopping, remaining, closing_note) = match kind {
        OperationKind::Install => (
            fl!("progress-stopping"),
            fl!("progress-stopping-left", count = left),
            fl!("state-closing-note"),
        ),
        OperationKind::Update => (
            fl!("progress-stopping-update"),
            fl!("progress-stopping-left-update", count = left),
            fl!("state-closing-note-update"),
        ),
    };
    // Inert and still where Tab stops, under the name the Stop button had: the person who
    // pressed Stop is looking at it, and a control that left the tree would take the focus
    // with it.
    let mut control = column![
        kept_action_with_id(stopping, None, Emphasis::Secondary, PROGRESS_CONTROL),
        note(remaining)
    ]
    .spacing(SPACING);
    if closing {
        control = control.push(note(closing_note));
    }
    control.into()
}

/// The sentence and the bar that say how far the run is, and the one way to stop it.
fn header(run: &RunState, kind: OperationKind, closing: bool) -> Element<'_, Message> {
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

    // Each of the three is a column whose first child is the one button, under one name, so
    // that the focus it holds passes from Stop to the stopping state to the way to the result.
    let control: Element<'_, Message> = if !run.is_running() {
        column![action_with_id(
            fl!("progress-see-afterwards"),
            Some(Message::Navigate(Place::Afterwards)),
            Emphasis::Primary,
            PROGRESS_CONTROL,
        )]
        .spacing(SPACING)
        .into()
    } else if run.cancel_requested {
        stopping_control(run, kind, closing)
    } else {
        let cancel = match kind {
            OperationKind::Install => fl!("progress-cancel"),
            OperationKind::Update => fl!("progress-cancel-update"),
        };
        column![action_with_id(
            cancel,
            Some(Message::Cancel),
            Emphasis::Secondary,
            PROGRESS_CONTROL
        )]
        .spacing(SPACING)
        .into()
    };

    let (title, stages) = match kind {
        OperationKind::Install => (fl!("progress-heading"), fl!("progress-stages-note")),
        OperationKind::Update => (
            fl!("progress-heading-update"),
            fl!("progress-stages-note-update"),
        ),
    };
    column![heading(title), text(sentence), bar, note(stages), control]
        .spacing(SPACING)
        .into()
}

/// One application: how it is called, what it is doing, and what can be measured of it.
fn row_view(row: &Row, kind: OperationKind) -> Element<'_, Message> {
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
            lines = lines.push(note(running_note(kind)));
        }
        RowState::Checking { attempt } => {
            lines = lines.push(note(checking_note(kind, *attempt)));
        }
        RowState::Finished(outcome) => {
            if let Some(detail) = outcome_detail(outcome) {
                lines = lines.push(note(detail));
            }
        }
        RowState::DownloadFailed(cause) => {
            lines = lines.push(note(engine_cause(cause)));
        }
        RowState::Retrying { .. } => {
            // The state word is the short column: why the wait, when it needs saying, is said
            // here.
            if let Some(why) = retry_note(kind) {
                lines = lines.push(note(why));
            }
        }
        RowState::Waiting | RowState::Downloaded | RowState::NotAttempted => {}
    }
    let content = row![
        container(text(state_word_for(kind, &row.state)).size(SMALL_TEXT)).width(STATE_WIDTH),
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
fn log_pane(run: &RunState, kind: OperationKind) -> Element<'_, Message> {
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
            .map(|line| text(log_line_for(kind, line)).size(LOG_TEXT).into()),
    )
    .spacing(2);
    // The log holds no control to stop on, so the pane itself takes focus: while it does, the
    // keys that read on scroll it and not the rows above.
    let pane = focusable(
        scrollable(lines)
            .id(PROGRESS_LOG)
            .height(LOG_HEIGHT)
            .width(Length::Fill)
            .on_scroll(|viewport| {
                Message::LogScrolled(Seen {
                    offset: viewport.absolute_offset().y,
                    view: viewport.bounds().height,
                    content: viewport.content_bounds().height,
                })
            }),
    )
    .keys(log_key);
    column![row![toggle, space::horizontal()], boxed(pane)]
        .spacing(SPACING)
        .into()
}

/// What a key does while the log pane holds focus: the arrows, the page keys, Home and End
/// read it.
fn log_key(key: iced::keyboard::key::Named) -> Option<Message> {
    ScrollKey::of(key).map(Message::ScrollLog)
}
