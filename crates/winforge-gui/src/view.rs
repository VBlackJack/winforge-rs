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
use winforge_core::source::SourceKind;
use winforge_engine::{EngineCause, MissingTool, tool_name};

use crate::app::{App, Message, Place};
use crate::i18n::fl;
use crate::launch::{Banner, ElevationFailure};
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
        if let Some(banner) = &self.notice {
            content = content.push(banner_view(banner));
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

/// The offer to pick up an interrupted run, with the two buttons, and the count of saved states
/// beside it that could not be read when there are any.
fn resume_offer<'a>(count: usize, damaged: usize) -> (String, Option<Element<'a, Message>>) {
    let buttons = row![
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
    let show = action(
        fl!("banner-show-folder"),
        Some(Message::OpenPath(folder.to_path_buf())),
        Emphasis::Secondary,
    );
    (
        fl!(
            "banner-resume-damaged",
            count = count,
            detail = texts::engine_cause(cause)
        ),
        Some(show),
    )
}

/// A message above the page.
fn banner_view(banner: &Banner) -> Element<'_, Message> {
    let (sentence, follow_up): (String, Option<Element<'_, Message>>) = match banner {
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
        Banner::ResumeAvailable { count, damaged, .. } => resume_offer(*count, *damaged),
        Banner::ResumeDamaged {
            folder,
            count,
            cause,
        } => resume_damaged(folder, *count, cause),
        Banner::UpdateResumeUnsupported {
            ids,
            count,
            damaged,
            ..
        } => {
            let dismiss = action(
                fl!("banner-resume-dismiss"),
                Some(Message::DismissNotice),
                Emphasis::Secondary,
            );
            (
                with_damaged(
                    fl!(
                        "banner-resume-update-unsupported",
                        count = (*count),
                        ids = ids.as_str()
                    ),
                    *damaged,
                ),
                Some(dismiss),
            )
        }
        Banner::ProfileSaved(path) => {
            let folder = path.parent().map(Path::to_path_buf);
            let show = folder.map(|folder| {
                action(
                    fl!("banner-show-folder"),
                    Some(Message::OpenPath(folder)),
                    Emphasis::Secondary,
                )
            });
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
        Banner::PlanChangedSinceApproval => (fl!("banner-plan-changed-since-approval"), None),
        Banner::ToolsMissing { missing, ids } => {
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
            (tools_missing(missing, ids), page)
        }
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

/// The sentences for the tools a plan needs and this computer lacks: which tool, which
/// applications need it, and what to do about it.
///
/// Only the tool the command line can install gets that remedy, and the command is built from
/// the plan's own applications, because `winforge install` with nothing to install does
/// nothing. It is passed as an argument so that it is written once.
fn tools_missing(missing: &[MissingTool], ids: &str) -> String {
    let bootstrapped = tool_name(SourceKind::Winget);
    missing
        .iter()
        .map(|entry| {
            let intro = fl!(
                "banner-tool-missing",
                tool = entry.tool,
                applications = entry.applications.join(", ")
            );
            let remedy = if Some(entry.tool) == bootstrapped {
                let command = format!("winforge install --install-winget {ids}");
                fl!("banner-tool-missing-winget", command = command)
            } else {
                fl!("banner-tool-missing-other", tool = entry.tool)
            };
            format!("{intro} {remedy}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}
