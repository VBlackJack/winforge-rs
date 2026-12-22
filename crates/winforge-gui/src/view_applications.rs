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

use iced::widget::{
    Column, Row, checkbox, column, container, row, scrollable, space, text, text_input, tooltip,
};
use iced::{Element, Length};
use winforge_core::app::Application;
use winforge_core::ids::AppId;

use crate::app::{
    APPLICATIONS_LIST, App, EditMode, Message, PROFILE_CANCEL_BUTTON, PROFILE_NAME_FIELD,
    ProfileEdit, SEARCH_FIELD,
};
use crate::focus::focusable;
use crate::i18n::fl;
use crate::model::{Availability, ProfileChoice, ProfileOrigin};
use crate::texts::{
    application_about, application_name, category_label, presence_sentence, profile_problem,
    shipped_profile_about, shipped_profile_name, store_failure, unavailable_reason,
};
use crate::view::PrimaryButton;
use crate::widgets::{
    BOLD, CATEGORY_WIDTH, CHOICE_GAP, Emphasis, Fit, SMALL_TEXT, SPACING, action, action_with_id,
    boxed, choice, note,
};

/// The width of the field a profile name is typed in.
const NAME_FIELD_WIDTH: f32 = 280.0;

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
    for entry in profile_controls(app) {
        top = top.push(entry);
    }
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
    let nothing = nothing_is_current(app);
    choices.push(choice(
        fl!("apps-profile-nothing"),
        nothing,
        Some(Message::ProfileChosen(None)),
        None,
        Fit::Row,
    ));
    for (index, profile) in app.profiles().iter().enumerate() {
        if profile.problem.is_some() {
            // Listed, so that it is seen, but never chosen: it is greyed, its reason is
            // written under the chooser and the only thing it offers is to be deleted.
            choices.push(choice(profile_label(profile), false, None, None, Fit::Row));
            continue;
        }
        let button = choice(
            profile_label(profile),
            is_current(app, index),
            Some(Message::ProfileChosen(Some(index))),
            None,
            Fit::Row,
        );
        if profile.description.is_empty() {
            choices.push(button);
        } else {
            let about = if profile.origin == ProfileOrigin::Shipped && profile.shipped_description {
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
        .spacing(CHOICE_GAP)
        .align_y(iced::Alignment::Center)
        .wrap()
        .into()
}

/// The edit of a profile that the page draws, when it draws one. An edit is drawn under the
/// chosen profile or under a saved one that cannot be used, and nowhere in a window that may
/// not edit profiles.
pub(crate) fn drawn_edit(app: &App) -> Option<&ProfileEdit> {
    if !app.can_edit_profiles() {
        return None;
    }
    let edit = app.profile_edit()?;
    let profile = app.profiles().get(edit.index)?;
    let chosen = app.chosen_profile == Some(edit.index) && profile.origin != ProfileOrigin::Handoff;
    let unusable = profile.problem.is_some() && profile.stored.is_some();
    (chosen || unusable).then_some(edit)
}

/// What can be done to the profiles: the chosen one, and each saved one that cannot be used.
/// The reason a saved profile cannot be used is said in every window. Where the saved profiles
/// may not be edited, nothing is offered beside it, and nothing for the chosen one.
fn profile_controls(app: &App) -> Vec<Element<'_, Message>> {
    let mut controls: Vec<Element<'_, Message>> = Vec::new();
    let editable = app.can_edit_profiles();
    let drawn = drawn_edit(app);
    let confirm = app.emphasis_of(PrimaryButton::ProfileConfirm);
    if editable
        && let Some(index) = app.chosen_profile
        && let Some(profile) = app.profiles().get(index)
        && profile.origin != ProfileOrigin::Handoff
    {
        controls.push(match drawn {
            Some(edit) if edit.index == index => edit_form(profile, edit, confirm),
            _ => chosen_actions(app, index, profile),
        });
    }
    for (index, profile) in app.profiles().iter().enumerate() {
        let (Some(problem), Some(stored)) = (&profile.problem, &profile.stored) else {
            continue;
        };
        let reason = text(profile_problem(problem, &stored.file)).size(SMALL_TEXT);
        if !editable {
            controls.push(reason.into());
            continue;
        }
        controls.push(match drawn {
            Some(edit) if edit.index == index => column![reason, edit_form(profile, edit, confirm)]
                .spacing(SPACING / 2.0)
                .into(),
            _ => column![
                reason,
                buttons([action(
                    fl!("apps-profile-delete"),
                    Some(Message::ProfileEditOpen {
                        index,
                        mode: EditMode::ConfirmDelete,
                    }),
                    Emphasis::Secondary,
                )])
            ]
            .spacing(SPACING / 2.0)
            .into(),
        });
    }
    controls
}

/// Buttons in a row that wraps: three or more of them, with French labels, do not fit the
/// window at its minimum size.
fn buttons<'a>(entries: impl IntoIterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    Row::with_children(entries)
        .spacing(SPACING)
        .align_y(iced::Alignment::Center)
        .wrap()
        .into()
}

/// The buttons that apply to the chosen profile, and the sentences that say why one that
/// applies is not offered.
fn chosen_actions<'a>(
    app: &'a App,
    index: usize,
    profile: &'a ProfileChoice,
) -> Element<'a, Message> {
    let ticked = !app.selection().is_empty();
    let open = |mode: EditMode| ticked.then_some(Message::ProfileEditOpen { index, mode });
    let mut entries: Vec<Element<'a, Message>> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    match profile.origin {
        ProfileOrigin::User => {
            let changed = app.profile_changed();
            entries.push(action(
                fl!("apps-profile-update"),
                (changed && ticked).then_some(Message::ProfileUpdate),
                Emphasis::Secondary,
            ));
            entries.push(action(
                fl!("apps-profile-save-as"),
                open(EditMode::SaveAs),
                Emphasis::Secondary,
            ));
            entries.push(action(
                fl!("apps-profile-rename"),
                Some(Message::ProfileEditOpen {
                    index,
                    mode: EditMode::Rename,
                }),
                Emphasis::Secondary,
            ));
            entries.push(action(
                fl!("apps-profile-delete"),
                Some(Message::ProfileEditOpen {
                    index,
                    mode: EditMode::ConfirmDelete,
                }),
                Emphasis::Secondary,
            ));
            if !ticked {
                lines.push(fl!("apps-profile-nothing-ticked"));
            } else if !changed {
                lines.push(fl!("apps-profile-unchanged"));
            }
        }
        ProfileOrigin::Shipped | ProfileOrigin::Portable => {
            entries.push(action(
                fl!("apps-profile-save-as"),
                open(EditMode::SaveAs),
                Emphasis::Secondary,
            ));
            if profile.origin == ProfileOrigin::Shipped {
                lines.push(fl!("apps-profile-shipped-note"));
            }
            if !ticked {
                lines.push(fl!("apps-profile-nothing-ticked"));
            }
        }
        ProfileOrigin::Handoff => {}
    }
    let mut block = column![buttons(entries)].spacing(SPACING / 2.0);
    for line in lines {
        block = block.push(note(line));
    }
    block.into()
}

/// The name field of a save as or a rename, or the question of a delete.
///
/// In the form of a save as or a rename, Confirm is drawn as `confirm`, which makes it the
/// window's one primary button, and Cancel is secondary. In the question of a delete nothing is
/// primary: primary means the page's action, and a dialog that asks whether to destroy something
/// has none. A dialog that exists because an action cannot be undone must not put that action
/// under a reflex click, so the destructive choice is drawn as [`Emphasis::Danger`], Cancel is
/// secondary, and the focus is on Cancel.
fn edit_form<'a>(
    profile: &'a ProfileChoice,
    edit: &'a ProfileEdit,
    confirm: Emphasis,
) -> Element<'a, Message> {
    match edit.mode {
        EditMode::ConfirmDelete => column![
            text(fl!(
                "apps-profile-delete-ask",
                name = profile.name.to_string()
            )),
            buttons([
                action(
                    fl!("apps-profile-delete"),
                    Some(Message::ProfileDeleteConfirmed),
                    Emphasis::Danger,
                ),
                action_with_id(
                    fl!("apps-profile-cancel"),
                    Some(Message::ProfileEditCancel),
                    Emphasis::Secondary,
                    PROFILE_CANCEL_BUTTON,
                ),
            ])
        ]
        .spacing(SPACING / 2.0)
        .into(),
        EditMode::SaveAs | EditMode::Rename => {
            let field = text_input("", &edit.field)
                .id(PROFILE_NAME_FIELD)
                .on_input(Message::ProfileEditInput)
                .on_submit(Message::ProfileEditSubmit)
                .padding(8)
                .width(NAME_FIELD_WIDTH);
            let mut form = column![
                buttons([
                    text(fl!("apps-profile-name-label")).into(),
                    field.into(),
                    action(
                        fl!("apps-profile-confirm"),
                        Some(Message::ProfileEditSubmit),
                        confirm,
                    ),
                    action_with_id(
                        fl!("apps-profile-cancel"),
                        Some(Message::ProfileEditCancel),
                        Emphasis::Secondary,
                        PROFILE_CANCEL_BUTTON,
                    ),
                ]),
                note(fl!("apps-profile-name-rule")),
            ]
            .spacing(SPACING / 2.0);
            if let Some(failure) = &edit.error {
                form = form.push(boxed(text(store_failure(failure))));
            }
            form.into()
        }
    }
}

/// Whether the mark of the chooser belongs on the profile at `index`: it is the profile the
/// person chose, and the ticks still are what it ticks.
///
/// The mark follows the choice and not the ticks, so it is on one profile at most: two profiles
/// that tick the same applications, a copy made with Save As and the profile it was made from,
/// are not both marked. It goes as soon as the ticks stop matching the profile, so it never
/// claims a choice the person did not make.
///
/// A profile is marked whatever it ticks, a profile that ticks only settings included: it
/// shows no ticked application, and is still the choice the person made.
fn is_current(app: &App, index: usize) -> bool {
    app.chosen_profile == Some(index) && !app.profile_changed()
}

/// Whether the mark of the chooser belongs on the choice that ticks nothing: no application is
/// ticked and no profile is chosen. A chosen profile that ticks only settings keeps the mark it
/// is owed, and a profile whose ticks were all removed by hand is still the one that Rename and
/// Delete act on, so "None" must not claim that no profile is chosen.
fn nothing_is_current(app: &App) -> bool {
    app.selection().is_empty() && app.chosen_profile.is_none()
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

/// How many lines the label of a category has room for: the name and its count, which come last
/// and are the part a cut would take away. A name that needs more is cut after the second line.
const CATEGORY_LINES: u8 = 2;

/// The categories of the catalog, with how many applications each holds.
///
/// Every chip is as wide as the column and as tall as two lines of text, whatever its name, so
/// the column is an even stack. A name that does not fit on a line wraps, and a name that fits
/// two lines, which every translated category name does, keeps its count. The names are a
/// catalog's identifiers when there is no translation, so there is no length they can be assumed
/// to stay under: what is left after the second line is cut, and the count with it, because
/// `iced` 0.14 has no ellipsis to mark the cut.
fn categories(app: &App) -> Element<'_, Message> {
    let fit = Fit::Column {
        lines: CATEGORY_LINES,
    };
    let mut entries = Column::new().spacing(CHOICE_GAP).width(Length::Fill);
    let total = app.catalog.len();
    entries = entries.push(choice(
        fl!("apps-category-all", count = total),
        app.category().is_none(),
        Some(Message::CategoryChosen(None)),
        None,
        fit,
    ));
    for (category, count) in app.category_counts() {
        let chosen = app.category() == Some(&category);
        let label = fl!(
            "apps-category-entry",
            name = category_label(&category),
            count = count
        );
        entries = entries.push(choice(
            label,
            chosen,
            Some(Message::CategoryChosen(Some(category))),
            None,
            fit,
        ));
    }
    scrollable(container(entries).padding([0, 12]).width(Length::Fill))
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
    lines = lines.push(
        container(text(application_about(id, &application.description)).size(SMALL_TEXT))
            .padding([0, 28]),
    );
    // The word that says the application is already here is the line to find when scanning the
    // list, so it is set in bold. It stays a sentence: its weight is an addition to its words.
    if let Some(sentence) = app.presence_of(id).and_then(presence_sentence) {
        lines = lines.push(container(text(sentence).size(SMALL_TEXT).font(BOLD)).padding([0, 28]));
    }
    if let Some(reason) = unavailable_reason(&availability) {
        lines = lines.push(container(text(reason).size(SMALL_TEXT)).padding([0, 28]));
    }
    // Said on the row itself, at the moment of ticking, and not only in the plan: it is the
    // one fact about an application that changes who gets it.
    if ticked && application.install.per_user {
        lines =
            lines.push(container(text(fl!("apps-row-per-user")).size(SMALL_TEXT)).padding([0, 28]));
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
    let emphasis = app.emphasis_of(PrimaryButton::Page);
    let count = app.selection().len();
    boxed(
        row![
            text(fl!("apps-selected-count", count = count)),
            space::horizontal(),
            action(
                fl!("apps-review-plan"),
                (count > 0).then_some(Message::ReviewPlan),
                emphasis,
            ),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center),
    )
}
