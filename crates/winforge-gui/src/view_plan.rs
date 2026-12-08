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

//! The second place: what is about to happen, before anything happens.
//!
//! Operations and skipped applications share one list. What will not be done, and why, is as
//! much of the plan as what will, and a footnote would teach people to distrust it.

use iced::widget::{Column, column, container, row, scrollable, space, text};
use iced::{Element, Length};
use winforge_core::ids::AppId;
use winforge_core::plan::{Operation, OperationReason, Plan, SkippedOperation};

use crate::app::{App, Message, Place, PlanState};
use crate::i18n::fl;
use crate::texts::{self, skip_reason, source_label};
use crate::widgets::{Emphasis, SMALL_TEXT, SPACING, STATE_WIDTH, action, boxed, heading, note};

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let back = action(
        fl!("plan-back"),
        Some(Message::Navigate(Place::Applications)),
        Emphasis::Secondary,
    );
    match app.plan() {
        PlanState::None | PlanState::Building => column![
            heading(fl!("plan-heading")),
            text(fl!("plan-building")),
            back
        ]
        .spacing(SPACING)
        .into(),
        PlanState::Failed(cause) => column![
            heading(fl!("plan-heading")),
            boxed(text(fl!(
                "plan-failed",
                detail = texts::engine_cause(cause)
            ))),
            back
        ]
        .spacing(SPACING)
        .into(),
        PlanState::Ready(plan) => ready(app, plan, back),
    }
}

fn ready<'a>(app: &'a App, plan: &'a Plan, back: Element<'a, Message>) -> Element<'a, Message> {
    let summary = fl!(
        "plan-summary",
        install = plan.operations.len(),
        skip = plan.skipped.len()
    );

    let mut list: Column<'a, Message> = Column::new().spacing(SPACING).width(Length::Fill);
    for (index, operation) in plan.operations.iter().enumerate() {
        list = list.push(operation_row(app, index, operation));
    }
    for skipped in &plan.skipped {
        list = list.push(skipped_row(app, skipped));
    }

    let mut header = column![
        heading(fl!("plan-heading")),
        text(summary),
        admin_line(app, plan)
    ]
    .spacing(SPACING);
    if plan.operations.is_empty() {
        header = header.push(boxed(text(fl!("plan-nothing"))));
    }
    let left_out = app.left_for_unelevated();
    if !left_out.is_empty() {
        header = header.push(left_out_box(app, &left_out));
    }
    // Only the elevated copy leaves operations out of its own run: the window that asks for
    // elevation hands the whole plan over.
    let runnable = if app.machine.is_elevated() {
        plan.operations.len() - left_out.len()
    } else {
        plan.operations.len()
    };

    let install = action(
        fl!("plan-install", count = runnable),
        (runnable > 0 && !app.is_checking_tools()).then_some(Message::StartRun),
        Emphasis::Primary,
    );
    column![
        header,
        scrollable(container(list).padding([0, 12])).height(Length::Fill),
        row![back, space::horizontal(), install]
            .spacing(SPACING)
            .align_y(iced::Alignment::Center)
    ]
    .spacing(SPACING)
    .into()
}

/// The sentence naming what is left for an unelevated run, then one name per line.
///
/// Worded as what will happen in the window that is about to ask for elevation, and as what
/// is happening in the elevated copy.
fn left_out_box<'a>(app: &App, names: &[String]) -> Element<'a, Message> {
    let count = names.len();
    let sentence = if app.machine.is_elevated() {
        fl!("plan-left-for-unelevated", count = count)
    } else {
        fl!("plan-will-leave-for-unelevated", count = count)
    };
    let mut lines: Column<'a, Message> = column![text(sentence)].spacing(2);
    for name in names {
        lines = lines.push(note(name.clone()));
    }
    boxed(lines)
}

/// Whether the run will ask for administrator permission, said once, before it starts.
fn admin_line<'a>(app: &App, plan: &Plan) -> Element<'a, Message> {
    let sentence = if !plan.needs_elevation() {
        fl!("plan-admin-not-needed")
    } else if app.machine.is_elevated() {
        fl!("plan-admin-already")
    } else {
        fl!("plan-admin-needed")
    };
    boxed(text(sentence))
}

fn name_of(app: &App, id: &AppId) -> String {
    app.catalog
        .application(id)
        .map_or_else(|| id.to_string(), |application| application.name.clone())
}

fn operation_row<'a>(app: &App, index: usize, operation: &Operation) -> Element<'a, Message> {
    let title = fl!(
        "plan-op-title",
        index = (index + 1),
        name = operation.app_name.as_str(),
        source = source_label(operation.source)
    );
    let mut lines: Column<'a, Message> = column![text(title)].spacing(2);
    if let OperationReason::RequiredBy { app_id, reason } = &operation.reason {
        lines = lines.push(note(fl!(
            "plan-op-required-by",
            by = name_of(app, app_id),
            reason = reason.as_str()
        )));
    }
    if app.plan_leaves_out(operation) {
        lines = lines.push(note(if app.machine.is_elevated() {
            fl!("plan-op-left-out")
        } else {
            fl!("plan-op-will-be-left-out")
        }));
    }
    if operation.per_user {
        lines = lines.push(note(fl!("plan-op-per-user")));
    } else if operation.requires_elevation {
        lines = lines.push(note(fl!("plan-op-needs-admin")));
    }
    row![
        container(text(fl!("plan-word-install")).size(SMALL_TEXT)).width(STATE_WIDTH / 2.0),
        lines
    ]
    .spacing(SPACING)
    .into()
}

fn skipped_row<'a>(app: &App, skipped: &SkippedOperation) -> Element<'a, Message> {
    let lines = column![
        text(name_of(app, &skipped.app_id)),
        note(skip_reason(&skipped.reason)),
    ]
    .spacing(2);
    row![
        container(text(fl!("plan-word-skip")).size(SMALL_TEXT)).width(STATE_WIDTH / 2.0),
        lines
    ]
    .spacing(SPACING)
    .into()
}
