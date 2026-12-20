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

//! The small pieces every page is built from, each already reachable from the keyboard.

use iced::widget::{button, container, text};
use iced::{Element, Length, Theme};

use crate::app::Message;
use crate::focus::{Surface, focusable};

/// Space between the parts of a page, in logical pixels.
pub const SPACING: f32 = 10.0;
/// Space around a page.
pub const PAGE_PADDING: f32 = 16.0;
/// The width of the list of places.
pub const NAV_WIDTH: f32 = 210.0;
/// The width of the list of categories.
pub const CATEGORY_WIDTH: f32 = 230.0;
/// The width of the column that names a state, in the run and in the plan.
pub const STATE_WIDTH: f32 = 230.0;
/// The size of secondary text.
pub const SMALL_TEXT: f32 = 14.0;
/// The size of a page's heading.
pub const HEADING_TEXT: f32 = 24.0;
/// The size of the text in the log.
pub const LOG_TEXT: f32 = 13.0;

/// How a button stands out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// The one thing the page is for.
    Primary,
    /// Anything else.
    Secondary,
    /// A choice among several, not the page's purpose.
    Plain,
}

impl Emphasis {
    /// The style `iced` draws a button of this emphasis with.
    #[must_use]
    pub const fn style(self) -> fn(&Theme, button::Status) -> button::Style {
        match self {
            Self::Primary => button::primary,
            Self::Secondary => button::secondary,
            Self::Plain => button::text,
        }
    }

    /// What a button of this emphasis is drawn over, which decides the colour of its focus ring.
    #[must_use]
    pub const fn surface(self) -> Surface {
        match self {
            Self::Primary => Surface::Primary,
            Self::Secondary => Surface::Secondary,
            Self::Plain => Surface::Page,
        }
    }
}

/// A button the keyboard reaches. With no `message` it is drawn disabled and is left out of the
/// order Tab walks in: there is nothing it could do.
#[must_use]
pub fn action<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
) -> Element<'a, Message> {
    named_action(label, message, emphasis, None)
}

/// A button the keyboard reaches, which the window can also focus by `id`.
#[must_use]
pub fn action_with_id<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
    id: &'static str,
) -> Element<'a, Message> {
    named_action(label, message, emphasis, Some(id))
}

fn named_action<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
    id: Option<&'static str>,
) -> Element<'a, Message> {
    let enabled = message.is_some();
    let pressable = button(text(label))
        .padding([8, 16])
        .style(emphasis.style())
        .on_press_maybe(message.clone());
    if enabled {
        let mut wrapped = focusable(pressable)
            .surface(emphasis.surface())
            .on_activate_maybe(message);
        if let Some(id) = id {
            wrapped = wrapped.id(id);
        }
        wrapped.into()
    } else {
        pressable.into()
    }
}

/// A line of text that is a heading.
#[must_use]
pub fn heading<'a>(label: String) -> Element<'a, Message> {
    text(label).size(HEADING_TEXT).into()
}

/// A line of secondary text.
#[must_use]
pub fn note<'a>(label: String) -> Element<'a, Message> {
    text(label).size(SMALL_TEXT).into()
}

/// Content in a bordered box, which sets a message or a row apart without a colour alone.
#[must_use]
pub fn boxed<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(SPACING)
        .width(Length::Fill)
        .style(|theme: &Theme| container::bordered_box(theme))
        .into()
}
