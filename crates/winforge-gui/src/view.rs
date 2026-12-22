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

//! The window: the list of places on the left, and the place on show.

use std::path::Path;

use iced::widget::{column, container, row, rule, scrollable, text};
use iced::{Element, Length, Theme};
use winforge_core::plan::OperationKind;
use winforge_core::source::SourceKind;
use winforge_engine::{EngineCause, MissingTool, tool_name};

use crate::app::{App, Message, NAVIGATION_LIST, Notice, Place, theme_of};
use crate::i18n::fl;
use crate::launch::{Banner, ElevationFailure};
use crate::machine::ShellFailure;
use crate::model::ProfileProblem;
use crate::texts;
use crate::widgets::{
    Emphasis, Fit, NAV_WIDTH, PAGE_PADDING, SPACING, Tone, action, boxed, choice, heading, note,
    toned,
};
use crate::{
    view_afterwards, view_applications, view_plan, view_preferences, view_progress, view_updates,
};

impl App {
    /// The window's content.
    #[must_use]
    pub fn view(&self) -> Element<'_, Message> {
        let page = match self.place {
            Place::Applications => view_applications::page(self),
            Place::Updates => view_updates::page(self),
            Place::Plan => view_plan::page(self),
            Place::Progress => view_progress::page(self),
            Place::Afterwards => view_afterwards::page(self),
            Place::Preferences => view_preferences::page(self),
        };
        let mut content = column![].spacing(SPACING).width(Length::Fill);
        // The progress page says it beside the stopping control, once. Every other page would
        // say nothing, so the window that is about to close by itself says so above them.
        if self.is_closing()
            && self.place != Place::Progress
            && let Some(run) = self.run()
        {
            content = content.push(closing_banner(run.kind()));
        }
        if let Some(notice) = &self.notice {
            content = content.push(banner_view(notice, self.shown_kind()));
        }
        content = content.push(page);
        row![
            navigation(self),
            rule::vertical(1),
            container(content)
                .padding(PAGE_PADDING)
                .width(Length::Fill)
                .height(Length::Fill)
        ]
        .into()
    }
}

/// The places of the list on the left.
const NAVIGATION_PLACES: [Place; 6] = [
    Place::Applications,
    Place::Updates,
    Place::Plan,
    Place::Progress,
    Place::Afterwards,
    Place::Preferences,
];

/// The list of the places, in the order the work goes, the preferences last. It scrolls, for
/// the zooms at which it is taller than the window, and is a scrollable at every size: the
/// toolkit keeps focus by position in the tree. The padding is inside it, where the bar floats.
fn navigation(app: &App) -> Element<'_, Message> {
    let entry = |place: Place, label: String| {
        choice(
            label,
            app.place == place,
            app.can_open(place).then_some(Message::Navigate(place)),
            None,
            Fit::Column { lines: 1 },
        )
    };
    let mut places = column![
        heading(fl!("nav-title")),
        entry(Place::Applications, fl!("nav-applications")),
        entry(Place::Updates, fl!("nav-updates")),
        entry(Place::Plan, fl!("nav-plan")),
        entry(Place::Progress, fl!("nav-progress")),
        entry(Place::Afterwards, fl!("nav-afterwards")),
        entry(Place::Preferences, fl!("nav-preferences")),
    ]
    .spacing(SPACING)
    .width(Length::Fill);
    // A disabled entry is drawn dim and is not in the tab order, so nothing on it can say why
    // it is dim: the list says it once, and only while some entry is.
    if NAVIGATION_PLACES.iter().any(|place| !app.can_open(*place)) {
        places = places.push(note(fl!("nav-disabled-note")));
    }
    scrollable(container(places).padding(PAGE_PADDING).width(Length::Fill))
        .id(NAVIGATION_LIST)
        .width(NAV_WIDTH)
        .height(Length::Fill)
        .into()
}

/// The sentence that says the window closes by itself once the step in progress ends, and how
/// to quit at once. It is the one the progress page shows beside the stopping control.
fn closing_banner<'a>(kind: OperationKind) -> Element<'a, Message> {
    let sentence = match kind {
        OperationKind::Install => fl!("state-closing-note"),
        OperationKind::Update => fl!("state-closing-note-update"),
    };
    toned(Tone::Attention, text(sentence))
}

/// The button that shows the folder the saved states are kept in.
fn show_folder<'a>(folder: &Path) -> Element<'a, Message> {
    action(
        fl!("banner-show-folder"),
        Some(Message::OpenPath(folder.to_path_buf())),
        Emphasis::Secondary,
    )
}

/// The offer to pick up an interrupted run, with the two buttons, and the count of saved states
/// beside it that could not be read when there are any, with the way to the folder that holds
/// them.
fn resume_offer<'a>(
    count: usize,
    damaged: usize,
    folder: &Path,
) -> (String, Option<Element<'a, Message>>) {
    let mut buttons = row![
        action(
            fl!("banner-resume-open"),
            Some(Message::OpenResume),
            Emphasis::Primary,
        ),
        action(
            fl!("banner-resume-dismiss"),
            Some(Message::DismissNotice),
            Emphasis::Secondary,
        ),
    ]
    .spacing(SPACING);
    if damaged > 0 {
        buttons = buttons.push(show_folder(folder));
    }
    let buttons = buttons.wrap();
    let sentence = with_damaged(fl!("banner-resume-interrupted", count = count), damaged);
    (sentence, Some(buttons.into()))
}

/// The sentence, followed by the count of saved states that could not be read when there are
/// any. One clause serves every banner that offers or names a saved run.
fn with_damaged(sentence: String, damaged: usize) -> String {
    if damaged == 0 {
        sentence
    } else {
        format!(
            "{sentence} {}",
            fl!("banner-resume-also-damaged", damaged = damaged)
        )
    }
}

/// The banner for saved states that could not be read when none could be, with the way to the
/// folder that holds them.
fn resume_damaged<'a>(
    folder: &Path,
    count: usize,
    cause: &EngineCause,
) -> (String, Option<Element<'a, Message>>) {
    (
        fl!(
            "banner-resume-damaged",
            count = count,
            detail = texts::engine_cause(cause)
        ),
        Some(show_folder(folder)),
    )
}

/// The sentence, followed by why the last attempt to open something from the banner failed
/// when it did. One clause serves every banner.
fn with_open_failure(sentence: String, failure: Option<&ShellFailure>) -> String {
    match failure {
        None => sentence,
        Some(failure) => format!(
            "{sentence} {}",
            fl!("banner-open-failed", detail = texts::shell_failure(failure))
        ),
    }
}

/// The sentences for a relay copy that could not use the selection it was handed: what did
/// not happen to the approved plan, and what to do about it.
fn handoff_refused(path: &Path, problem: &ProfileProblem) -> String {
    let file = path.display().to_string();
    match problem {
        ProfileProblem::Unreadable(cause) | ProfileProblem::Unresolvable(cause) => fl!(
            "banner-handoff-unreadable",
            path = file,
            detail = texts::core_cause(cause)
        ),
        ProfileProblem::Empty => fl!("banner-handoff-empty", path = file),
    }
}

/// A message above the page, with the failure of the last attempt to open something from it.
///
/// `kind` is the kind of plan on the page below, which the sentences that say what did not
/// happen are worded in: nothing was installed, or nothing was updated.
fn banner_view(notice: &Notice, kind: OperationKind) -> Element<'_, Message> {
    let (sentence, follow_up): (String, Option<Element<'_, Message>>) = match notice.banner() {
        Banner::ProfileRejected { path, problem } => {
            let file = path.display().to_string();
            let sentence = match problem {
                ProfileProblem::Unreadable(cause) | ProfileProblem::Unresolvable(cause) => {
                    fl!(
                        "banner-profile-unreadable",
                        path = file,
                        detail = texts::core_cause(cause)
                    )
                }
                ProfileProblem::Empty => fl!("banner-profile-empty", path = file),
            };
            (sentence, None)
        }
        Banner::HandoffRefused { path, problem } => (handoff_refused(path, problem), None),
        Banner::ResumeAvailable {
            count,
            damaged,
            folder,
            ..
        } => resume_offer(*count, *damaged, folder),
        Banner::ResumeDamaged {
            folder,
            count,
            cause,
        } => resume_damaged(folder, *count, cause),
        Banner::UpdateResumeUnsupported {
            ids,
            count,
            damaged,
            folder,
            ..
        } => {
            let mut buttons = row![action(
                fl!("banner-resume-dismiss"),
                Some(Message::DismissNotice),
                Emphasis::Secondary,
            )]
            .spacing(SPACING);
            if *damaged > 0 {
                buttons = buttons.push(show_folder(folder));
            }
            let buttons = buttons.wrap();
            (
                with_damaged(
                    fl!(
                        "banner-resume-update-unsupported",
                        count = (*count),
                        ids = ids.as_str()
                    ),
                    *damaged,
                ),
                Some(buttons.into()),
            )
        }
        Banner::ProfileSaved(path) => {
            let show = path.parent().map(show_folder);
            (
                fl!("banner-profile-saved", path = path.display().to_string()),
                show,
            )
        }
        Banner::ProfileSaveFailed(failure) => (
            fl!("banner-save-failed", detail = texts::save_failure(failure)),
            None,
        ),
        Banner::ProfileUpdated(_)
        | Banner::ProfileRenamed { .. }
        | Banner::ProfileDeleted(_)
        | Banner::ProfileStoreFailed(_) => (profile_edit_sentence(notice.banner()), None),
        Banner::OpenFailed(failure) => (
            fl!("banner-open-failed", detail = texts::shell_failure(failure)),
            None,
        ),
        Banner::PlanChangedSinceApproval => (
            match kind {
                OperationKind::Install => fl!("banner-plan-changed-since-approval"),
                OperationKind::Update => fl!("banner-plan-changed-since-approval-update"),
            },
            None,
        ),
        Banner::ToolsMissing { missing, ids } => tools_missing_banner(missing, ids, kind),
        Banner::ElevationFailed(failure) => (elevation_failed(failure, kind), None),
    };
    let sentence = with_open_failure(sentence, notice.open_failure());
    let mut body = column![text(sentence)].spacing(SPACING);
    if let Some(follow_up) = follow_up {
        body = body.push(follow_up);
    }
    boxed(body)
}

/// The sentence for something done to a saved profile from the applications page.
fn profile_edit_sentence(banner: &Banner) -> String {
    match banner {
        Banner::ProfileUpdated(name) => fl!("banner-profile-updated", name = name.as_str()),
        Banner::ProfileRenamed { from, to } => fl!(
            "banner-profile-renamed",
            from = from.as_str(),
            to = to.as_str()
        ),
        Banner::ProfileDeleted(name) => fl!("banner-profile-deleted", name = name.as_str()),
        Banner::ProfileStoreFailed(failure) => fl!(
            "banner-profile-store-failed",
            detail = texts::store_failure(failure)
        ),
        _ => String::new(),
    }
}

/// The sentences for the tools that are missing and, when winget is one of them, the button
/// that opens its page.
fn tools_missing_banner<'a>(
    missing: &[MissingTool],
    ids: &str,
    kind: OperationKind,
) -> (String, Option<Element<'a, Message>>) {
    let page = missing
        .iter()
        .any(|entry| Some(entry.tool) == tool_name(SourceKind::Winget))
        .then(|| {
            action(
                fl!("banner-tool-missing-winget-page"),
                Some(Message::OpenWingetPage),
                Emphasis::Secondary,
            )
        });
    (tools_missing(missing, ids, kind), page)
}

/// The sentence for an elevation that did not happen.
fn elevation_failed(failure: &ElevationFailure, kind: OperationKind) -> String {
    let detail = texts::elevation_failure(failure);
    // Only the shell ever raises the prompt: when the selection could not be written the
    // prompt was never asked for, and the banner must not say it was refused.
    match (failure, kind) {
        (ElevationFailure::Shell(_), OperationKind::Install) => {
            fl!("banner-elevation-failed", detail = detail)
        }
        (ElevationFailure::Shell(_), OperationKind::Update) => {
            fl!("banner-elevation-failed-update", detail = detail)
        }
        (ElevationFailure::NotWritten(_), OperationKind::Install) => {
            fl!("banner-elevation-not-prepared", detail = detail)
        }
        (ElevationFailure::NotWritten(_), OperationKind::Update) => {
            fl!("banner-elevation-not-prepared-update", detail = detail)
        }
    }
}

/// The theme the window is drawn in. It is the window's own state, held by [`App`] and read
/// again every frame, so changing it changes the next frame and nothing else.
///
/// No theme is wired to the focus ring by hand: the ring takes the readable text colour of the
/// surface it is drawn on, and the contrast tests (`tests/colour.rs`) pin that it stays at
/// least 3:1 over every button fill, and the body text 4.5:1 over the window, in every theme
/// the window can show.
#[must_use]
pub fn theme(app: &App) -> Theme {
    theme_of(app.choices.theme)
}

/// The sentences for the tools a plan needs and this computer lacks: which tool, which
/// applications need it, and what to do about it.
///
/// Only the tool the command line can install gets that remedy, and the command is built from
/// the plan's own applications, because `winforge install` with nothing to install does
/// nothing. It is passed as an argument so that it is written once.
fn tools_missing(missing: &[MissingTool], ids: &str, kind: OperationKind) -> String {
    let bootstrapped = tool_name(SourceKind::Winget);
    missing
        .iter()
        .map(|entry| {
            let applications = entry.applications.join(", ");
            let intro = match kind {
                OperationKind::Install => fl!(
                    "banner-tool-missing",
                    tool = entry.tool,
                    applications = applications
                ),
                OperationKind::Update => fl!(
                    "banner-tool-missing-update",
                    tool = entry.tool,
                    applications = applications
                ),
            };
            let remedy = if Some(entry.tool) != bootstrapped {
                fl!("banner-tool-missing-other", tool = entry.tool)
            } else if kind == OperationKind::Update {
                // The command line adds winget with an installation, which says nothing about
                // updating: the page that shows how to add it is the remedy here.
                fl!("banner-tool-missing-winget-update")
            } else {
                let command = format!("winforge install --install-winget {ids}");
                fl!("banner-tool-missing-winget", command = command)
            };
            format!("{intro} {remedy}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}
