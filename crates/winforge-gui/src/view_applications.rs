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

//! The first place: choosing applications.

use std::collections::BTreeSet;

use iced::widget::{
    Column, Row, checkbox, column, container, row, scrollable, space, text, text_input, tooltip,
};
use iced::{Element, Length};
use winforge_core::app::Application;
use winforge_core::ids::AppId;

use crate::app::{APPLICATIONS_LIST, App, Message, SEARCH_FIELD};
use crate::focus::focusable;
use crate::i18n::fl;
use crate::model::{Availability, ProfileChoice, ProfileOrigin};
use crate::texts::{
    application_name, category_label, presence_sentence, shipped_profile_about,
    shipped_profile_name, unavailable_reason,
};
use crate::widgets::{CATEGORY_WIDTH, Emphasis, SMALL_TEXT, SPACING, action, boxed, note};

/// The id of the row of one application, which the window focuses when the arrow keys move.
#[must_use]
pub fn row_id(id: &AppId) -> String {
    format!("application-row-{id}")
}

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let search = text_input(&fl!("apps-search-placeholder"), app.search())
        .id(SEARCH_FIELD)
        .on_input(Message::SearchChanged)
        .padding(8);

    let mut top = column![search, profile_chooser(app)].spacing(SPACING);
    if app.is_detecting() {
        top = top.push(note(fl!("apps-detecting")));
    }

    let body = row![categories(app), list(app)]
        .spacing(SPACING)
        .height(Length::Fill);

    column![top, body, footer(app)].spacing(SPACING).into()
}

/// The profiles on offer, and nothing, as a row of buttons: filling the ticks is one press,
/// and the ticks stay free to change afterwards.
fn profile_chooser(app: &App) -> Element<'_, Message> {
    let mut choices: Vec<Element<'_, Message>> = vec![text(fl!("apps-profile-label")).into()];
    let nothing = app.selection().is_empty();
    choices.push(choice_button(
        fl!("apps-profile-nothing"),
        nothing,
        Message::ProfileChosen(None),
    ));
    for (index, profile) in app.profiles().iter().enumerate() {
        let current = !nothing && is_current(app, profile);
        let button = choice_button(
            profile_label(profile),
            current,
            Message::ProfileChosen(Some(index)),
        );
        if profile.description.is_empty() {
            choices.push(button);
        } else {
            let about = if profile.origin == ProfileOrigin::Shipped && profile.shipped_description
            {
                shipped_profile_about(profile.name.as_str(), &profile.description)
            } else {
                profile.description.clone()
            };
            choices.push(
                tooltip(
                    button,
                    container(text(about).size(SMALL_TEXT))
                        .padding(6)
                        .style(container::bordered_box),
                    tooltip::Position::Bottom,
                )
                .into(),
            );
        }
    }
    Row::with_children(choices)
        .spacing(SPACING)
        .align_y(iced::Alignment::Center)
        .wrap()
        .into()
}

fn is_current(app: &App, profile: &ProfileChoice) -> bool {
    let chosen: BTreeSet<&AppId> = profile.selection.iter().collect();
    chosen == app.selection().iter().collect::<BTreeSet<_>>()
}

fn profile_label(profile: &ProfileChoice) -> String {
    let name = profile.name.to_string();
    match profile.origin {
        ProfileOrigin::Shipped => shipped_profile_name(&name),
        ProfileOrigin::User => fl!("profile-origin-user", name = name),
        ProfileOrigin::Portable => fl!("profile-origin-portable", name = name),
        ProfileOrigin::Handoff => fl!("profile-origin-handoff", name = name),
    }
}

/// A choice among several: the current one is marked with a word as well as by its look.
fn choice_button<'a>(label: String, current: bool, message: Message) -> Element<'a, Message> {
    if current {
        action(
            fl!("chooser-current", label = label),
            Some(message),
            Emphasis::Primary,
        )
    } else {
        action(label, Some(message), Emphasis::Secondary)
    }
}

/// The categories of the catalog, with how many applications each holds.
fn categories(app: &App) -> Element<'_, Message> {
    let mut entries = Column::new().spacing(SPACING / 2.0);
    let total = app.catalog.len();
    entries = entries.push(choice_button(
        fl!("apps-category-all", count = total),
        app.category().is_none(),
        Message::CategoryChosen(None),
    ));
    for (category, count) in app.category_counts() {
        let chosen = app.category() == Some(&category);
        let label = fl!(
            "apps-category-entry",
            name = category_label(&category),
            count = count
        );
        entries = entries.push(choice_button(
            label,
            chosen,
            Message::CategoryChosen(Some(category)),
        ));
    }
    scrollable(container(entries).padding([0, 12]))
        .width(CATEGORY_WIDTH)
        .height(Length::Fill)
        .into()
}

/// One row per application that the search and the category let through.
fn list(app: &App) -> Element<'_, Message> {
    let shown = app.visible_applications();
    if shown.is_empty() {
        return container(text(fl!("apps-none-found")))
            .width(Length::Fill)
            .into();
    }
    let rows = shown
        .into_iter()
        .map(|application| application_row(app, application));
    scrollable(
        Column::with_children(rows)
            .spacing(SPACING)
            .padding([0, 12])
            .width(Length::Fill),
    )
    .id(APPLICATIONS_LIST)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// One application: its tick box, what it is, and what is known about it on this computer. An
/// application that is already installed is shown as such, not hidden; one that cannot be
/// installed here is greyed with the reason written under it, where a keyboard user reads it
/// as well as a mouse user.
fn application_row<'a>(app: &'a App, application: &'a Application) -> Element<'a, Message> {
    let id = &application.id;
    let ticked = app.selection.contains(id);
    let availability = app
        .availability_of(id)
        .cloned()
        .unwrap_or(Availability::Available);
    // A ticked application can always be unticked, even when it cannot be installed: a profile
    // may have ticked it, and a tick nobody can remove would lock the selection.
    let can_toggle = availability.is_available() || ticked;
    let toggle = can_toggle.then(|| Message::Toggled(id.clone(), !ticked));

    let box_id = id.clone();
    let tick = checkbox(ticked)
        .label(application.name.as_str())
        .on_toggle_maybe(
            can_toggle.then_some(move |value| Message::Toggled(box_id.clone(), value)),
        );
    let tick = focusable(tick)
        .id(row_id(id))
        .on_activate_maybe(toggle)
        .arrows(
            Message::ListMove {
                from: id.clone(),
                step: 1,
            },
            Message::ListMove {
                from: id.clone(),
                step: -1,
            },
        );

    let mut lines: Column<'a, Message> = column![tick].spacing(2);
    lines = lines
        .push(container(text(application.description.as_str()).size(SMALL_TEXT)).padding([0, 28]));
    let status = app
        .presence_of(id)
        .and_then(presence_sentence)
        .into_iter()
        .chain(unavailable_reason(&availability))
        .collect::<Vec<_>>();
    for sentence in status {
        lines = lines.push(container(text(sentence).size(SMALL_TEXT)).padding([0, 28]));
    }

    let spoken = application_name(application, app.presence_of(id), &availability, ticked);
    tooltip(
        lines,
        container(text(spoken).size(SMALL_TEXT))
            .padding(6)
            .style(container::bordered_box),
        tooltip::Position::Bottom,
    )
    .into()
}

/// The count of what is ticked, always visible, next to the button that leaves for the plan.
fn footer(app: &App) -> Element<'_, Message> {
    let count = app.selection().len();
    boxed(
        row![
            text(fl!("apps-selected-count", count = count)),
            space::horizontal(),
            action(
                fl!("apps-review-plan"),
                (count > 0).then_some(Message::ReviewPlan),
                Emphasis::Primary,
            ),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center),
    )
}
