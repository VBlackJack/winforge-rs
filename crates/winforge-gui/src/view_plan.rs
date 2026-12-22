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

use iced::widget::{Column, column, container, row, scrollable, text};
use iced::{Element, Length};
use winforge_core::ids::AppId;
use winforge_core::plan::{
    Operation, OperationKind, OperationReason, Plan, SkipReason, SkippedOperation,
};
use winforge_engine::UpdateCheckError;

use crate::app::{App, Message, PLAN_BACK, PLAN_LIST, PLAN_START, Place, PlanState};
use crate::i18n::fl;
use crate::machine::UpdateCheck;
use crate::texts::{self, skip_reason, source_label};
use crate::view::PrimaryButton;
use crate::widgets::{
    Emphasis, SMALL_TEXT, SPACING, STATE_WIDTH, action, action_with_id, boxed, group_title,
    heading, kept_action_with_id, note,
};

/// The button that leaves the plan: back to choosing applications for an installation, back to
/// the updates place for a plan of updates.
fn back_button<'a>(kind: OperationKind) -> Element<'a, Message> {
    match kind {
        OperationKind::Install => action_with_id(
            fl!("plan-back"),
            Some(Message::Navigate(Place::Applications)),
            Emphasis::Secondary,
            PLAN_BACK,
        ),
        OperationKind::Update => action_with_id(
            fl!("plan-back-update"),
            Some(Message::Navigate(Place::Updates)),
            Emphasis::Secondary,
            PLAN_BACK,
        ),
    }
}

/// The heading of the place, in the words of the kind of plan it shows: the plan page serves
/// an installation and a run of updates alike, and the person must be able to read which.
fn plan_heading(kind: OperationKind) -> String {
    match kind {
        OperationKind::Install => fl!("plan-heading"),
        OperationKind::Update => fl!("plan-heading-update"),
    }
}

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let kind = app.shown_kind();
    let back = back_button(kind);
    match app.plan() {
        PlanState::None | PlanState::Building => {
            let building = match (kind, app.rebuilds_approved_plan()) {
                (OperationKind::Install, false) => fl!("plan-building"),
                (OperationKind::Update, false) => fl!("plan-building-update"),
                (OperationKind::Install, true) => fl!("plan-building-elevated"),
                (OperationKind::Update, true) => fl!("plan-building-elevated-update"),
            };
            let mut waiting = column![heading(plan_heading(kind)), text(building)].spacing(SPACING);
            // The question to winget runs for as long as it takes, with nothing measured to
            // show, so it is said in words that this is work and that it can be long.
            if kind == OperationKind::Update {
                waiting = waiting.push(note(fl!("plan-building-update-wait")));
            }
            waiting.push(back).into()
        }
        PlanState::Failed(cause) => column![
            heading(plan_heading(kind)),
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
    let kind = app.shown_kind();
    let (shown, folded) = split_skipped(kind, plan);

    let mut list: Column<'a, Message> = Column::new().spacing(SPACING).width(Length::Fill);
    for (index, operation) in plan.operations.iter().enumerate() {
        list = list.push(operation_row(app, kind, index, operation));
    }
    // What the plan leaves out is a group of its own, headed with its count the way the result
    // page heads its groups: past the numbered operations the person would otherwise scroll
    // into unnumbered rows with nothing but a narrow word to say they are another thing. The
    // count is the one the summary gives, the rows folded into the line below included.
    if !plan.skipped.is_empty() {
        let mut group: Column<'a, Message> =
            column![group_title(skipped_group_title(kind, plan.skipped.len()))].spacing(SPACING);
        for skipped in shown {
            group = group.push(skipped_row(app, kind, skipped));
        }
        if folded > 0 {
            group = group.push(note(fl!("plan-skipped-folded-update", count = folded)));
        }
        list = list.push(boxed(group));
    }

    // Everything above the buttons scrolls, the heading and the sentences and the boxes with
    // the list: the page's own text is not bounded (one line is named for each application left
    // out of an unelevated run), and what is not scrolled takes room from the list and, in a
    // short window, from the buttons. The buttons are the one thing that keeps its place, and
    // the only fixed thing the column has to make room for, so a window too short for all of it
    // gives up the list's room and never theirs.
    let mut body = column![
        heading(plan_heading(kind)),
        text(summary(kind, plan)),
        admin_line(app, plan)
    ]
    .spacing(SPACING)
    .width(Length::Fill);
    if app.is_checking_tools() {
        body = body.push(note(fl!("plan-checking-tools")));
    }
    let mut buttons = row![back].spacing(SPACING).align_y(iced::Alignment::Center);
    if plan.operations.is_empty() {
        body = body.push(boxed(text(nothing_sentence(app, kind))));
        if winget_missing_for_update_check(app, kind) {
            body = body.push(note(fl!("plan-update-winget-missing-next")));
            // With the buttons, not in the text that scrolls: a remedy has to be in reach
            // when the text is read from the top.
            buttons = buttons.push(action(
                fl!("plan-update-winget-page"),
                Some(Message::OpenWingetPage),
                Emphasis::Secondary,
            ));
        }
    } else if kind == OperationKind::Update {
        body = body.push(boxed(text(fl!("plan-update-note"))));
    }
    // An update plan answers for the whole catalog: what is ticked on the applications page is
    // not in it, and the plan is kept when the plan place is opened again. Said once, so that a
    // plan that is not the one of the ticks is never taken for it. A copy that was handed a
    // usable selection, the approved updates, has them ticked without the person having done it,
    // and says nothing here.
    if kind == OperationKind::Update
        && !app.selection().is_empty()
        && !app.selection_was_handed_over()
    {
        body = body.push(note(fl!("plan-update-ticks-note")));
    }
    let left_out = app.left_for_unelevated();
    if !left_out.is_empty() {
        body = body.push(left_out_box(app, kind, &left_out));
    }
    let runnable = app.runnable_operations();

    let label = match kind {
        OperationKind::Install => fl!("plan-install", count = runnable),
        OperationKind::Update => fl!("plan-start-update", count = runnable),
    };
    // While the tools are checked the button stays where Tab stops, drawn disabled: the check
    // ends in a moment, and a button that left the tree would take the focus with it.
    let message = (runnable > 0 && !app.is_checking_tools()).then_some(Message::StartRun);
    let emphasis = app.emphasis_of(PrimaryButton::Page);
    let start = if app.has_nothing_to_run() {
        action(label, None, emphasis)
    } else {
        kept_action_with_id(label, message, emphasis, PLAN_START)
    };
    body = body.push(list);
    // Wrapped: in a narrow page the buttons go on a second line and are never cut off.
    let buttons = buttons.push(start).wrap();
    column![
        scrollable(container(body).padding([0, 12]))
            .id(PLAN_LIST)
            .height(Length::Fill),
        buttons,
    ]
    .spacing(SPACING)
    .into()
}

/// The title of the group of what the plan leaves out, in the vocabulary of the kind of plan.
fn skipped_group_title(kind: OperationKind, count: usize) -> String {
    match kind {
        OperationKind::Install => fl!("plan-group-skipped", count = count),
        OperationKind::Update => fl!("plan-group-skipped-update", count = count),
    }
}

/// The sentence that counts what the plan holds, in the vocabulary of what it does.
fn summary(kind: OperationKind, plan: &Plan) -> String {
    match kind {
        OperationKind::Install => fl!(
            "plan-summary",
            install = plan.operations.len(),
            skip = plan.skipped.len()
        ),
        OperationKind::Update => fl!(
            "plan-summary-update",
            update = plan.operations.len(),
            skip = plan.skipped.len()
        ),
    }
}

/// What to say when the plan holds no operation.
///
/// For an update plan this depends on what the check came to: a plan with nothing in it reads
/// the same when nothing is outdated, when nothing could be asked and when the question
/// failed, and only the first may be said as "nothing to update". A check that failed says
/// "not checked" and nothing else.
fn nothing_sentence(app: &App, kind: OperationKind) -> String {
    match kind {
        OperationKind::Install => fl!("plan-nothing"),
        OperationKind::Update => match app.update_check() {
            Some(UpdateCheck::Failed(error)) => fl!(
                "plan-update-not-checked",
                detail = texts::update_check_failure(error)
            ),
            Some(UpdateCheck::NothingToAsk) => fl!("plan-update-not-asked"),
            Some(UpdateCheck::Answered) | None => fl!("plan-nothing-update"),
        },
    }
}

/// The applications of the plan that get a row of their own, and how many were folded into
/// the one count line.
///
/// Only an update plan folds, and only the two reasons that say nothing about an application
/// that is there: it was not found on this computer, or it is not meant for this kind of
/// computer. The catalog holds hundreds of applications and an update plan asks about all of
/// them, so one line per absent one would bury the rest. A disagreement, a detection that
/// could not conclude and every other reason keep their row: they say something.
fn split_skipped(kind: OperationKind, plan: &Plan) -> (Vec<&SkippedOperation>, usize) {
    if kind == OperationKind::Install {
        return (plan.skipped.iter().collect(), 0);
    }
    let (folded, shown): (Vec<_>, Vec<_>) = plan.skipped.iter().partition(|skipped| {
        matches!(
            skipped.reason,
            SkipReason::NotInstalled | SkipReason::ExcludedInEnvironment { .. }
        )
    });
    (shown, folded.len())
}

/// Whether the update check failed because winget is missing, so the page can offer the way
/// to add it.
fn winget_missing_for_update_check(app: &App, kind: OperationKind) -> bool {
    kind == OperationKind::Update
        && matches!(
            app.update_check(),
            Some(UpdateCheck::Failed(UpdateCheckError::WingetMissing))
        )
}

/// The sentence naming what is left for an unelevated run, then one name per line.
///
/// Worded as what will happen in the window that is about to ask for elevation, and as what
/// is happening in the elevated copy.
fn left_out_box<'a>(app: &App, kind: OperationKind, names: &[String]) -> Element<'a, Message> {
    let count = names.len();
    let sentence = match (app.machine.is_elevated(), kind) {
        (true, OperationKind::Install) => fl!("plan-left-for-unelevated", count = count),
        (true, OperationKind::Update) => fl!("plan-left-for-unelevated-update", count = count),
        (false, OperationKind::Install) => fl!("plan-will-leave-for-unelevated", count = count),
        (false, OperationKind::Update) => {
            fl!("plan-will-leave-for-unelevated-update", count = count)
        }
    };
    let mut lines: Column<'a, Message> = column![text(sentence)].spacing(2);
    for name in names {
        lines = lines.push(note(name.clone()));
    }
    boxed(lines)
}

/// Whether the run will ask for administrator permission, said once, before it starts.
fn admin_line<'a>(app: &App, plan: &Plan) -> Element<'a, Message> {
    // A run that needs nothing special says so in a plain note: an event that did not happen
    // is not set apart in a box, which is kept for what the person has to read.
    if !plan.needs_elevation() {
        return note(fl!("plan-admin-not-needed"));
    }
    let sentence = if app.machine.is_elevated() {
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

fn operation_row<'a>(
    app: &App,
    kind: OperationKind,
    index: usize,
    operation: &Operation,
) -> Element<'a, Message> {
    let title = fl!(
        "plan-op-title",
        index = (index + 1),
        name = operation.app_name.as_str(),
        source = source_label(operation.source)
    );
    let mut lines: Column<'a, Message> = column![text(title)].spacing(2);
    if let Some(offered) = &operation.offered {
        lines = lines.push(note(fl!(
            "plan-op-offered-update",
            from = texts::version_text(&offered.installed),
            to = texts::version_text(&offered.available)
        )));
    }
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
        lines = lines.push(note(match kind {
            OperationKind::Install => fl!("plan-op-per-user"),
            OperationKind::Update => fl!("plan-op-per-user-update"),
        }));
    } else if operation.requires_elevation {
        lines = lines.push(note(fl!("plan-op-needs-admin")));
    }
    let word = match kind {
        OperationKind::Install => fl!("plan-word-install"),
        OperationKind::Update => fl!("plan-word-update"),
    };
    row![
        container(text(word).size(SMALL_TEXT)).width(STATE_WIDTH / 2.0),
        lines
    ]
    .spacing(SPACING)
    .into()
}

fn skipped_row<'a>(
    app: &App,
    kind: OperationKind,
    skipped: &SkippedOperation,
) -> Element<'a, Message> {
    let lines = column![
        text(name_of(app, &skipped.app_id)),
        note(skip_reason(&skipped.reason)),
    ]
    .spacing(2);
    let word = match kind {
        OperationKind::Install => fl!("plan-word-skip"),
        OperationKind::Update => fl!("plan-word-skip-update"),
    };
    row![
        container(text(word).size(SMALL_TEXT)).width(STATE_WIDTH / 2.0),
        lines
    ]
    .spacing(SPACING)
    .into()
}
