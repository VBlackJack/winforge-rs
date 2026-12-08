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

use iced::Element;
use iced::widget::{column, text};

use crate::app::{App, Message, Place};
use crate::i18n::fl;
use crate::widgets::{Emphasis, SPACING, action, boxed, heading, note};

/// The whole place.
pub fn page(app: &App) -> Element<'_, Message> {
    // Pressing it while a run is going would build a plan the run cannot take: the place
    // cannot be opened then, and the button is as inert as the list entry.
    let check = action(
        fl!("updates-check"),
        app.can_open(Place::Updates)
            .then_some(Message::CheckForUpdates),
        Emphasis::Primary,
    );
    column![
        heading(fl!("updates-heading")),
        text(fl!("updates-intro")),
        boxed(text(fl!("updates-outcomes-note"))),
        note(fl!("updates-scope-note")),
        check,
    ]
    .spacing(SPACING)
    .into()
}
