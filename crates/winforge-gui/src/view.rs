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

use iced::widget::{column, container, row, rule, text};
use iced::{Element, Length, Theme};
use winforge_engine::EngineCause;

use crate::app::{App, Message, Notice, Place};
use crate::i18n::fl;
use crate::launch::{Banner, ElevationFailure};
use crate::machine::ShellFailure;
use crate::model::ProfileProblem;
use crate::texts;
use crate::widgets::{Emphasis, NAV_WIDTH, PAGE_PADDING, SPACING, action, boxed, heading};
use crate::{view_afterwards, view_applications, view_plan, view_progress};

impl App {
    /// The window's content.
    #[must_use]
    pub fn view(&self) -> Element<'_, Message> {
        let page = match self.place {
            Place::Applications => view_applications::page(self),
            Place::Plan => view_plan::page(self),
            Place::Progress => view_progress::page(self),
            Place::Afterwards => view_afterwards::page(self),
        };
        let mut content = column![].spacing(SPACING).width(Length::Fill);
        if let Some(notice) = &self.notice {
            content = content.push(banner_view(notice));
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

/// The list of the four places, in the order the work goes.
fn navigation(app: &App) -> Element<'_, Message> {
    let entry = |place: Place, label: String| {
        let label = if app.place == place {
            fl!("nav-current", label = label)
        } else {
            label
        };
        let message = app.can_open(place).then_some(Message::Navigate(place));
        let emphasis = if app.place == place {
            Emphasis::Primary
        } else {
            Emphasis::Secondary
        };
        action(label, message, emphasis)
    };
    container(
        column![
            heading(fl!("nav-title")),
            entry(Place::Applications, fl!("nav-applications")),
            entry(Place::Plan, fl!("nav-plan")),
            entry(Place::Progress, fl!("nav-progress")),
            entry(Place::Afterwards, fl!("nav-afterwards")),
        ]
        .spacing(SPACING),
    )
    .padding(PAGE_PADDING)
    .width(NAV_WIDTH)
    .height(Length::Fill)
    .into()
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

/// A message above the page, with the failure of the last attempt to open something from it.
fn banner_view(notice: &Notice) -> Element<'_, Message> {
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
        Banner::OpenFailed(failure) => (
            fl!("banner-open-failed", detail = texts::shell_failure(failure)),
            None,
        ),
        Banner::ElevationFailed(failure) => {
            let detail = texts::elevation_failure(failure);
            // Only the shell ever raises the prompt: when the selection could not be written
            // the prompt was never asked for, and the banner must not say it was refused.
            let sentence = match failure {
                ElevationFailure::Shell(_) => fl!("banner-elevation-failed", detail = detail),
                ElevationFailure::NotWritten(_) => {
                    fl!("banner-elevation-not-prepared", detail = detail)
                }
            };
            (sentence, None)
        }
    };
    let sentence = with_open_failure(sentence, notice.open_failure());
    let mut body = column![text(sentence)].spacing(SPACING);
    if let Some(follow_up) = follow_up {
        body = body.push(follow_up);
    }
    boxed(body)
}

/// The theme the window is drawn in: light, with the strong contrast the focus ring needs.
#[must_use]
pub const fn theme(_app: &App) -> Theme {
    Theme::Light
}
