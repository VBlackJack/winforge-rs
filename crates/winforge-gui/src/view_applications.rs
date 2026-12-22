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

use iced::widget::text::Wrapping;
use iced::widget::{
    Column, Row, checkbox, column, container, row, scrollable, space, text, text_input, tooltip,
};
use iced::{Element, Length, Padding};
use winforge_core::app::Application;
use winforge_core::ids::{AppId, Category};

use crate::app::{
    APPLICATIONS_CATEGORIES, APPLICATIONS_HEAD, APPLICATIONS_LIST, APPLICATIONS_ROWS, App,
    CATEGORY_BUTTON, EditMode, Message, PROFILE_CANCEL_BUTTON, PROFILE_NAME_FIELD, ProfileEdit,
    SEARCH_FIELD,
};
use crate::focus::focusable;
use crate::i18n::fl;
use crate::model::{Availability, ProfileChoice, ProfileOrigin};
use crate::room::{LIST_INSET, Room};
use crate::texts::{
    application_about, application_name, category_label, presence_sentence, profile_problem,
    shipped_profile_about, shipped_profile_name, store_failure, unavailable_reason,
};
use crate::view::PrimaryButton;
use crate::widgets::{
    BOLD, CATEGORY_WIDTH, CHOICE_GAP, Emphasis, Fit, SMALL_TEXT, SPACING, action, action_with_id,
    boxed, boxed_within, choice, note, slot,
};

/// The width of the field a profile name is typed in.
const NAME_FIELD_WIDTH: f32 = 280.0;
/// How far what is written under an application stands in from each side of its row.
const ROW_INDENT: f32 = 28.0;

/// The id of the row of one application, which the window focuses when the arrow keys move.
#[must_use]
pub fn row_id(id: &AppId) -> String {
    format!("application-row-{id}")
}

/// The whole place. `banners` are what a tight window says above the list and inside what
/// scrolls; an ample one says them above the page, and hands none over.
///
/// The search, the list with its rows and the footer are at the same place in the tree in both
/// forms, so that crossing from one to the other keeps the focus, the text and the offset.
pub fn page<'a>(
    app: &'a App,
    room: Room,
    banners: [Option<Element<'a, Message>>; 2],
) -> Element<'a, Message> {
    let search = text_input(&fl!("apps-search-placeholder"), app.search())
        .id(SEARCH_FIELD)
        .on_input(Message::SearchChanged)
        .padding(8);

    let (top, head, side, between): (
        Element<'a, Message>,
        Element<'a, Message>,
        Element<'a, Message>,
        f32,
    ) = match room {
        Room::Ample => {
            let mut top = column![profile_chooser(app)]
                .spacing(SPACING)
                .width(Length::Fill);
            for entry in profile_controls(app, room) {
                top = top.push(entry);
            }
            if app.is_detecting() {
                top = top.push(note(fl!("apps-detecting")));
            }
            (top.into(), column![].into(), categories(app), SPACING)
        }
        Room::Tight => (
            column![].into(),
            tight_head(app, banners),
            column![].into(),
            0.0,
        ),
    };

    let body = row![side, list(app, room, head)]
        .spacing(between)
        .height(Length::Fill);

    column![search, top, body, footer(app, room)]
        .spacing(room.gap())
        .into()
}

/// What a tight window holds above the rows, inside what scrolls. Each part has a place that
/// is there whether it has something or not, so that one that appears keeps the focus of what
/// follows it.
fn tight_head<'a>(
    app: &'a App,
    banners: [Option<Element<'a, Message>>; 2],
) -> Element<'a, Message> {
    let [closing, banner] = banners;
    let controls = profile_controls(app, Room::Tight);
    let controls =
        (!controls.is_empty()).then(|| Column::with_children(controls).spacing(SPACING).into());
    let detecting = app.is_detecting().then(|| note(fl!("apps-detecting")));
    let parts = column![
        slot(closing, SPACING),
        slot(banner, SPACING),
        slot(Some(profile_chooser(app)), SPACING),
        slot(controls, SPACING),
        slot(detecting, SPACING),
        folded_categories(app),
    ]
    .width(Length::Fill);
    container(parts)
        .id(APPLICATIONS_HEAD)
        .padding(Padding::ZERO.bottom(SPACING))
        .width(Length::Fill)
        .into()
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
fn profile_controls(app: &App, room: Room) -> Vec<Element<'_, Message>> {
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
            Some(edit) if edit.index == index => edit_form(profile, edit, confirm, room),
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
            Some(edit) if edit.index == index => {
                column![reason, edit_form(profile, edit, confirm, room)]
                    .spacing(SPACING / 2.0)
                    .into()
            }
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
///
/// Why a name was refused is said under the form in an ample window, and above the field in a
/// tight one: the field takes the focus back, and what is just above it is in view with it.
fn edit_form<'a>(
    profile: &'a ProfileChoice,
    edit: &'a ProfileEdit,
    confirm: Emphasis,
    room: Room,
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
            let label = text(fl!("apps-profile-name-label"));
            let confirm = action(
                fl!("apps-profile-confirm"),
                Some(Message::ProfileEditSubmit),
                confirm,
            );
            let cancel = action_with_id(
                fl!("apps-profile-cancel"),
                Some(Message::ProfileEditCancel),
                Emphasis::Secondary,
                PROFILE_CANCEL_BUTTON,
            );
            let rule = note(fl!("apps-profile-name-rule"));
            let refused = edit
                .error
                .as_ref()
                .map(|failure| boxed(text(store_failure(failure))));
            match room {
                Room::Ample => {
                    let mut form =
                        column![buttons([label.into(), field.into(), confirm, cancel]), rule,]
                            .spacing(SPACING / 2.0);
                    if let Some(refused) = refused {
                        form = form.push(refused);
                    }
                    form.into()
                }
                // The label has a line of its own, so that nothing but the refusal stands
                // between it and the field. The place of the refusal is there with or without
                // one, so that the field keeps its own when typing clears it.
                Room::Tight => column![
                    label,
                    column![
                        slot(refused, SPACING / 2.0),
                        buttons([field.into(), confirm, cancel]),
                    ],
                    rule,
                ]
                .spacing(SPACING / 2.0)
                .into(),
            }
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

/// Every choice of category, all of them first, each with the label that names it and says how
/// many applications it holds.
fn category_choices(app: &App) -> Vec<(Option<Category>, String)> {
    let total = app.catalog.len();
    let mut choices = vec![(None, fl!("apps-category-all", count = total))];
    for (category, count) in app.category_counts() {
        let label = fl!(
            "apps-category-entry",
            name = category_label(&category),
            count = count
        );
        choices.push((Some(category), label));
    }
    choices
}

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
    for (category, label) in category_choices(app) {
        let chosen = app.category() == category.as_ref();
        entries = entries.push(choice(
            label,
            chosen,
            Some(Message::CategoryChosen(category)),
            None,
            fit,
        ));
    }
    scrollable(
        container(entries)
            .padding([0.0, LIST_INSET])
            .width(Length::Fill),
    )
    .width(CATEGORY_WIDTH)
    .height(Length::Fill)
    .into()
}

/// The categories of a tight window: one button that names the choice in force and opens the
/// chips under it. A column of them has no width to stand in there.
fn folded_categories(app: &App) -> Element<'_, Message> {
    let choices = category_choices(app);
    let current = choices
        .iter()
        .find(|(category, _)| app.category() == category.as_ref())
        .map(|(_, label)| label.clone())
        .unwrap_or_default();
    let button = action_with_id(
        fl!("apps-category-folded", choice = current),
        Some(Message::CategoriesToggled),
        Emphasis::Secondary,
        CATEGORY_BUTTON,
    );
    let chips: Element<'_, Message> = if app.categories_open() {
        let chips = choices.into_iter().map(|(category, label)| {
            let chosen = app.category() == category.as_ref();
            choice(
                label,
                chosen,
                Some(Message::CategoryPicked(category)),
                None,
                Fit::Row,
            )
        });
        Row::with_children(chips).spacing(CHOICE_GAP).wrap().into()
    } else {
        column![].into()
    };
    container(column![button, chips].spacing(CHOICE_GAP))
        .id(APPLICATIONS_CATEGORIES)
        .width(Length::Fill)
        .into()
}

/// What scrolls: `head`, which only a tight window fills, then one row per application that
/// the search and the category let through. It is there even when nothing matches, or the
/// head would go with it.
fn list<'a>(app: &'a App, room: Room, head: Element<'a, Message>) -> Element<'a, Message> {
    let shown = app.visible_applications();
    let nothing = shown.is_empty();
    let rows: Element<'a, Message> = if nothing {
        text(fl!("apps-none-found")).into()
    } else {
        let rows = shown
            .into_iter()
            .map(|application| application_row(app, room, application));
        Column::with_children(rows)
            .spacing(SPACING)
            .width(Length::Fill)
            .into()
    };
    let padding = match room {
        // The sentence that nothing matches stands at the edge of the list.
        Room::Ample if nothing => Padding::ZERO,
        Room::Ample => Padding::ZERO.left(LIST_INSET).right(LIST_INSET),
        Room::Tight => Padding::ZERO.right(LIST_INSET),
    };
    scrollable(
        column![
            head,
            container(rows).id(APPLICATIONS_ROWS).width(Length::Fill)
        ]
        .padding(padding)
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
fn application_row<'a>(
    app: &'a App,
    room: Room,
    application: &'a Application,
) -> Element<'a, Message> {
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
        // A name is never cut: a word wider than the row goes on over the next line.
        .text_wrapping(Wrapping::WordOrGlyph)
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

    // A tight window gives the right side to the words.
    let indent = Padding::ZERO.left(ROW_INDENT).right(match room {
        Room::Ample => ROW_INDENT,
        Room::Tight => 0.0,
    });
    let mut lines: Column<'a, Message> = column![tick].spacing(2);
    lines = lines.push(
        container(text(application_about(id, &application.description)).size(SMALL_TEXT))
            .padding(indent),
    );
    // The word that says the application is already here is the line to find when scanning the
    // list, so it is set in bold. It stays a sentence: its weight is an addition to its words.
    if let Some(sentence) = app.presence_of(id).and_then(presence_sentence) {
        lines = lines.push(container(text(sentence).size(SMALL_TEXT).font(BOLD)).padding(indent));
    }
    if let Some(reason) = unavailable_reason(&availability) {
        lines = lines.push(container(text(reason).size(SMALL_TEXT)).padding(indent));
    }
    // Said on the row itself, at the moment of ticking, and not only in the plan: it is the
    // one fact about an application that changes who gets it.
    if ticked && application.install.per_user {
        lines =
            lines.push(container(text(fl!("apps-row-per-user")).size(SMALL_TEXT)).padding(indent));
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
/// In a tight window the button goes under the count when both do not fit on a line.
fn footer(app: &App, room: Room) -> Element<'_, Message> {
    let emphasis = app.emphasis_of(PrimaryButton::Page);
    let count = app.selection().len();
    let selected = text(fl!("apps-selected-count", count = count));
    let review = action(
        fl!("apps-review-plan"),
        (count > 0).then_some(Message::ReviewPlan),
        emphasis,
    );
    match room {
        Room::Ample => boxed(
            row![selected, space::horizontal(), review]
                .spacing(SPACING)
                .align_y(iced::Alignment::Center),
        ),
        // The space takes no width, and keeps the button at the same place in the tree.
        Room::Tight => boxed_within(
            room.gap(),
            row![selected.size(SMALL_TEXT), space(), review]
                .spacing(SPACING)
                .align_y(iced::Alignment::Center)
                .wrap(),
        ),
    }
}
