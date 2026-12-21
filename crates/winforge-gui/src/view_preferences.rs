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

//! The preferences place: the theme and the language of the window.
//!
//! The toolkit keeps keyboard focus by the position of a widget among its siblings. So every
//! column here always holds the same number of children in the same order, and what comes and
//! goes (a sentence, a box) goes into a slot that is always there.

use iced::widget::{column, container, row, scrollable, text};
use iced::{Element, Length};
use winforge_core::preferences::{WindowLanguage, WindowTheme};

use crate::app::{App, Message, PREFERENCES_PAGE, PREFERENCES_THEME};
use crate::i18n::fl;
use crate::texts;
use crate::widgets::{
    CHOICE_GAP, Fit, SPACING, Tone, boxed, choice, group_title, heading, note, toned,
};

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    let mut status = column![];
    if app.choices.relay_copy {
        status = status.push(boxed(text(fl!("preferences-relay-note"))));
    } else if let Some(cause) = &app.choices.trouble {
        status = status.push(toned(
            Tone::Attention,
            text(texts::preferences_trouble(cause)),
        ));
    }
    let content = column![
        heading(fl!("preferences-heading")),
        status,
        theme_group(app),
        language_group(app),
    ]
    .spacing(SPACING)
    .width(Length::Fill);
    scrollable(container(content).padding([0, 12]))
        .id(PREFERENCES_PAGE)
        .height(Length::Fill)
        .into()
}

fn theme_group(app: &App) -> Element<'_, Message> {
    let choices = WindowTheme::ALL.into_iter().map(|theme| {
        let shown = theme == app.choices.theme;
        choice(
            texts::theme_label(theme),
            shown,
            (!app.choices.relay_copy).then_some(Message::ThemeChosen(theme)),
            shown.then_some(PREFERENCES_THEME),
            Fit::Row,
        )
    });
    let mut message = column![];
    if let Some(reason) = &app.choices.theme_not_saved {
        let detail = texts::preference_not_saved(reason);
        message = message.push(toned(
            Tone::Attention,
            text(fl!("preferences-theme-not-saved", detail = detail)),
        ));
    }
    column![
        group_title(fl!("preferences-theme-title")),
        row(choices).spacing(CHOICE_GAP).wrap(),
        message,
    ]
    .spacing(SPACING)
    .into()
}

fn language_group(app: &App) -> Element<'_, Message> {
    let languages = std::iter::once(None).chain(WindowLanguage::ALL.into_iter().map(Some));
    let choices = languages.map(|language| {
        choice(
            texts::language_label(language),
            language == app.choices.saved_language,
            (!app.choices.relay_copy).then_some(Message::LanguageChosen(language)),
            None,
            Fit::Row,
        )
    });
    let mut next_opening = column![];
    if !app.choices.relay_copy {
        next_opening = next_opening.push(note(fl!("preferences-language-note")));
    }
    let mut message = column![];
    if let Some(refused) = &app.choices.language_not_saved {
        let detail = texts::preference_not_saved(&refused.reason);
        message = message.push(toned(
            Tone::Attention,
            text(fl!("preferences-language-not-saved", detail = detail)),
        ));
    }
    column![
        group_title(fl!("preferences-language-title")),
        row(choices).spacing(CHOICE_GAP).wrap(),
        next_opening,
        message,
    ]
    .spacing(SPACING)
    .into()
}
