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

use iced::font::Weight;
use iced::theme::palette::{Pair, mix};
use iced::widget::{button, container, text};
use iced::{Border, Color, Element, Font, Length, Theme};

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
/// The size of the title of a group inside a page, between the body text and a page's heading.
pub const GROUP_TITLE_TEXT: f32 = 18.0;
/// The size of a page's heading.
pub const HEADING_TEXT: f32 = 24.0;
/// The size of the text in the log.
pub const LOG_TEXT: f32 = 13.0;

/// How much of the page background is mixed into the colour of a family to make the fill of a
/// toned box, which is where its fill starts: `iced` mixes 0.4 for the weak shade of a family,
/// which is a block of colour too heavy for a list, so a tint is made of far less colour.
const TINT_SHARE: f32 = 0.65;
/// How many steps lead from the tint to the page background itself.
const TONE_STEPS: u8 = 12;
/// The contrast the text of a toned box is held to: above the 4.5 to one of WCAG AA, so that
/// rounding in the arithmetic can never bring a theme under it.
const TONE_TEXT_CONTRAST: f32 = 5.0;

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
    named_action(label, message, emphasis, None, false)
}

/// A button the keyboard reaches, which the window can also focus by `id`.
#[must_use]
pub fn action_with_id<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
    id: &'static str,
) -> Element<'a, Message> {
    named_action(label, message, emphasis, Some(id), false)
}

/// A button the keyboard reaches by `id`, which stays where Tab stops when it has no
/// `message`: drawn disabled, and doing nothing when it is pressed.
///
/// For a control that goes inert while the person has focus on it, the Stop button once it
/// was pressed or the Install button while the tools are checked. A plain disabled button
/// leaves the tree, and the focus it held goes with it: the next Tab would start again from
/// the first entry of the list on the left. Here the control keeps its place, the focus ring
/// stays on it, and it is still not something that can be pressed.
#[must_use]
pub fn kept_action_with_id<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
    id: &'static str,
) -> Element<'a, Message> {
    named_action(label, message, emphasis, Some(id), true)
}

fn named_action<'a>(
    label: String,
    message: Option<Message>,
    emphasis: Emphasis,
    id: Option<&'static str>,
    keep_when_inert: bool,
) -> Element<'a, Message> {
    let enabled = message.is_some();
    let pressable = button(text(label))
        .padding([8, 16])
        .style(emphasis.style())
        .on_press_maybe(message.clone());
    if enabled || keep_when_inert {
        // A control that went inert is drawn disabled, a fill half transparent over the page:
        // the ring of the page is the one readable on it.
        let surface = if enabled {
            emphasis.surface()
        } else {
            Surface::Page
        };
        let mut wrapped = focusable(pressable)
            .surface(surface)
            .on_activate_maybe(message);
        if let Some(id) = id {
            wrapped = wrapped.id(id);
        }
        wrapped.into()
    } else {
        pressable.into()
    }
}

/// The weight of a heading, a group title and a word that has to stand out in a line.
pub const BOLD: Font = Font {
    weight: Weight::Bold,
    ..Font::DEFAULT
};

/// A line of text that is a heading.
#[must_use]
pub fn heading<'a>(label: String) -> Element<'a, Message> {
    text(label).size(HEADING_TEXT).font(BOLD).into()
}

/// A line of text that titles a group inside a page.
#[must_use]
pub fn group_title<'a>(label: String) -> Element<'a, Message> {
    text(label).size(GROUP_TITLE_TEXT).font(BOLD).into()
}

/// A line of secondary text.
#[must_use]
pub fn note<'a>(label: String) -> Element<'a, Message> {
    text(label).size(SMALL_TEXT).into()
}

/// What a box says about its content, in a colour that is always an addition to its words.
///
/// Every colour comes from the extended palette of the theme, so a tone follows the theme
/// instead of fighting it, and the text of a tone is the one `iced` made readable on its fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Nothing to flag: the plain box.
    Neutral,
    /// Something went as wanted.
    Success,
    /// Something the person should look at, which is not a failure.
    Attention,
    /// Something went wrong.
    Danger,
}

impl Tone {
    /// The style a box of this tone is drawn with.
    #[must_use]
    pub const fn style(self) -> fn(&Theme) -> container::Style {
        match self {
            Self::Neutral => neutral_box,
            Self::Success => success_box,
            Self::Attention => attention_box,
            Self::Danger => danger_box,
        }
    }
}

fn neutral_box(theme: &Theme) -> container::Style {
    container::bordered_box(theme)
}

fn success_box(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    toned_box(
        palette.success.base.color,
        palette.success.strong,
        palette.background.base,
    )
}

fn attention_box(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    toned_box(
        palette.warning.base.color,
        palette.warning.strong,
        palette.background.base,
    )
}

fn danger_box(theme: &Theme) -> container::Style {
    let palette = theme.extended_palette();
    toned_box(
        palette.danger.base.color,
        palette.danger.strong,
        palette.background.base,
    )
}

/// A box tinted with `tone`, edged with its strong shade.
///
/// The fill is the colour of the tone mixed into the page background, as a tint. When the text
/// of the theme, the one every other box is read in, is not readable enough on it, more of the
/// page background is mixed in until it is: the tone gets paler, never the text less readable.
fn toned_box(tone: Color, edge: Pair, page: Pair) -> container::Style {
    let fill = (0..=TONE_STEPS)
        .map(|step| {
            let share = TINT_SHARE + (1.0 - TINT_SHARE) * f32::from(step) / f32::from(TONE_STEPS);
            Pair {
                color: mix(tone, page.color, share),
                text: page.text,
            }
        })
        .find(|pair| pair.text.relative_contrast(pair.color) >= TONE_TEXT_CONTRAST)
        .unwrap_or(page);
    container::Style {
        background: Some(fill.color.into()),
        text_color: Some(fill.text),
        border: Border {
            width: 1.0,
            radius: 5.0.into(),
            color: edge.color,
        },
        ..container::Style::default()
    }
}

/// Content in a bordered box, which sets a message or a row apart without a colour alone.
#[must_use]
pub fn boxed<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    toned(Tone::Neutral, content)
}

/// Content in a bordered box tinted by `tone`. The tint adds to the words in the box and never
/// replaces them: whoever cannot tell the colours apart reads the same thing.
#[must_use]
pub fn toned<'a>(tone: Tone, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .padding(SPACING)
        .width(Length::Fill)
        .style(tone.style())
        .into()
}
