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

//! The fifth place: asking what has a newer version.
//!
//! One question and one button. The answer is a plan, shown in the plan place, so that what is
//! about to be updated is read before anything is: this place only says what the question is
//! and what the answer can honestly be.

use iced::widget::{column, container, scrollable, text};
use iced::{Element, Length};

use crate::app::{App, Message, UPDATES_CHECK, UPDATES_PAGE};
use crate::i18n::fl;
use crate::widgets::{Emphasis, SPACING, boxed, heading, kept_action_with_id, note};

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    // Pressing it while a run is going would build a plan the run cannot take: the place
    // cannot be opened then, and the button is as inert as the list entry. Pressing it while a
    // check is going would ask winget a second time while the first answer is still awaited.
    let check = kept_action_with_id(
        fl!("updates-check"),
        app.can_check_for_updates()
            .then_some(Message::CheckForUpdates),
        Emphasis::Primary,
        UPDATES_CHECK,
    );
    // The explanation scrolls and the button does not: in a short window, or zoomed in, the
    // four paragraphs are longer than the page, and a button below them would be off screen
    // for the mouse as much as for the keyboard.
    let mut explanation = column![
        heading(fl!("updates-heading")),
        text(fl!("updates-intro")),
        boxed(text(fl!("updates-outcomes-note"))),
        note(fl!("updates-scope-note")),
    ]
    .spacing(SPACING)
    .width(Length::Fill);
    // No bar: nothing is measured while winget answers. The work is said to be going on, and
    // to be able to last, in words.
    if app.is_checking_for_updates() {
        explanation = explanation.push(boxed(text(fl!("updates-checking"))));
    }
    column![
        scrollable(container(explanation).padding([0, 12]))
            .id(UPDATES_PAGE)
            .height(Length::Fill),
        check,
    ]
    .spacing(SPACING)
    .into()
}
