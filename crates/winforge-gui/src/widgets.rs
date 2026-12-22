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
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Border, Color, Element, Font, Length, Padding, Theme};

use crate::app::Message;
use crate::focus::{CONTROL_RADIUS, Surface, focusable};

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

/// The size of the text of a button.
pub const BODY_TEXT: f32 = 16.0;
/// The height of a line of text of a choice, as a multiple of its size.
const LINE_SCALE: f32 = 1.3;
/// The space between the buttons of a group of choices, in a column and in a row alike.
pub const CHOICE_GAP: f32 = SPACING / 2.0;
/// The space above and below the label of a button.
const BUTTON_PADDING_Y: f32 = 8.0;
/// The space left and right of the label of a button.
const BUTTON_PADDING_X: f32 = 16.0;
/// The glyph that marks the current choice: the one the tick boxes of the window draw, from the
/// font the toolkit draws them in, so that "checked" is one shape in the whole window.
pub const CURRENT_MARK: char = <iced::Renderer as iced::advanced::text::Renderer>::CHECKMARK_ICON;
/// The width kept for the mark in front of the label of a choice, whether the choice is the
/// current one or not: the label never moves when the choice changes.
const MARK_SLOT: f32 = 16.0;
/// The space between the mark and the label.
pub const MARK_GAP: f32 = 6.0;
/// How thick the edge of an ordinary button is.
const EDGE_WIDTH: f32 = 1.0;
/// How thick the edge of the button that marks the current choice is. It is drawn inside the
/// button, so it never changes the size of the button, and the focus ring is drawn inside it.
pub(crate) const CURRENT_EDGE_WIDTH: f32 = 2.0;
/// How much of the page is in the fill of the current choice, which is where its fill starts
/// (`mix(tone, page, share)` gives the page that share, so the rest is the primary colour): the
/// share grows until the text of the window reads on the fill at [`TONE_TEXT_CONTRAST`].
const CURRENT_TINT_SHARE: f32 = 0.30;
/// The contrast a button label is held to on its fill: WCAG's 4.5 to one plus a margin, because
/// the luminance formula of the toolkit and an independent one differ in the last digits, and a
/// fill that lands on the line would read 4.49 to the second.
const BUTTON_TEXT_CONTRAST: f32 = 4.6;
/// The contrast a hovered fill is brought to against the fill at rest, so that the pointer can be
/// seen: a ratio of 1.20 to one with a margin, for the reason given for
/// [`BUTTON_TEXT_CONTRAST`].
const HOVER_CONTRAST: f32 = 1.21;
/// How many steps lead from a fill toward black or white, in the search for the fill a label
/// reads on and for the fill of a hovered button.
const BUTTON_FILL_STEPS: u8 = 20;
/// The fraction of its opacity a disabled fill keeps, which is what the toolkit does.
const DISABLED_FILL_ALPHA: f32 = 0.5;
/// The contrast the label of a disabled button is brought to, against what lies under it: a
/// disabled button is exempt from WCAG, but the person who reads it still has to read it. It is
/// held under the 4.5 to one of an enabled label, so the fill that is missing is not the only
/// thing that says the button is dormant.
const DISABLED_LABEL_CONTRAST: f32 = 3.2;
/// How many steps lead from the text colour to the colour under it, in the search for the label
/// of a disabled button.
const DISABLED_LABEL_STEPS: u8 = 20;

/// How much of the page background is mixed into the colour of a family to make the fill of a
/// toned box, which is where its fill starts: `iced` mixes 0.4 for the weak shade of a family,
/// which is a block of colour too heavy for a list, so a tint is made of far less colour.
const TINT_SHARE: f32 = 0.65;
/// How many steps lead from the tint to the page background itself.
const TONE_STEPS: u8 = 12;
/// The contrast the text of a toned box is held to: above the 4.5 to one of WCAG AA, so that
/// rounding in the arithmetic can never bring a theme under it.
const TONE_TEXT_CONTRAST: f32 = 5.0;

/// How a button stands out. Each emphasis says one thing, and says it with a fill of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// The one thing the page is for, and nothing else.
    Primary,
    /// Anything else.
    Secondary,
    /// A choice among several, not the page's purpose.
    Plain,
    /// The choice that is in force among several: a tint of the primary colour with an edge in
    /// it, quieter than [`Emphasis::Primary`], which it must never be taken for.
    Current,
    /// The choice that destroys something. Never the page's action, so never primary.
    Danger,
}

impl Emphasis {
    /// The style a button of this emphasis is drawn with.
    #[must_use]
    pub const fn style(self) -> fn(&Theme, button::Status) -> button::Style {
        match self {
            Self::Primary => primary_style,
            Self::Secondary => secondary_style,
            Self::Plain => plain_style,
            Self::Current => current_style,
            Self::Danger => danger_style,
        }
    }

    /// What a button of this emphasis is drawn over, which decides the colour of its focus ring.
    #[must_use]
    pub const fn surface(self) -> Surface {
        match self {
            Self::Primary => Surface::Primary,
            Self::Secondary => Surface::Secondary,
            Self::Plain => Surface::Page,
            Self::Current => Surface::Current,
            Self::Danger => Surface::Danger,
        }
    }
}

/// What a button draws around its fill.
enum Edge {
    /// Nothing: the button is only its label.
    Bare,
    /// A line in the colour of its own fill, so that every filled button has the same shape.
    Fill,
    /// A line of this colour and thickness, which is what marks the boundary of a button whose
    /// fill is too close to the page to do it alone.
    Line(Color, f32),
}

/// How the fill of a button answers to the pointer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hover {
    /// With the hovered colour of the toolkit, which the style that is handed over already holds.
    Toolkit,
    /// With a fill derived from the one at rest by [`hovered_fill`]: the style that is handed over
    /// holds the colours at rest, whatever the status is.
    Derived,
}

/// The status to ask the toolkit for when the hovered fill is derived from the one at rest.
fn at_rest(status: button::Status) -> button::Status {
    if status == button::Status::Hovered {
        button::Status::Active
    } else {
        status
    }
}

fn primary_style(theme: &Theme, status: button::Status) -> button::Style {
    let toolkit = button::primary(theme, at_rest(status));
    shaped(theme, toolkit, status, &Edge::Fill, Hover::Derived)
}

fn secondary_style(theme: &Theme, status: button::Status) -> button::Style {
    // The fill of a secondary button is 2.94 to one against the white window of the light
    // theme, under the 3 that WCAG 1.4.11 asks of the boundary of a control. The edge is the
    // strong shade of the family, which reads at 3 to one against the page in both themes (the
    // boundary test holds it), whatever the fill does.
    //
    // The fills are left as the toolkit draws them, hovered one included, which already differs
    // from the one at rest. In the light theme that costs the label some contrast under the
    // pointer (7.14 to 5.12 to one), and it still reads.
    let line = theme.extended_palette().secondary.strong.color;
    shaped(
        theme,
        button::secondary(theme, status),
        status,
        &Edge::Line(line, EDGE_WIDTH),
        Hover::Toolkit,
    )
}

fn plain_style(theme: &Theme, status: button::Status) -> button::Style {
    let toolkit = button::text(theme, status);
    shaped(theme, toolkit, status, &Edge::Bare, Hover::Toolkit)
}

fn danger_style(theme: &Theme, status: button::Status) -> button::Style {
    let toolkit = button::danger(theme, at_rest(status));
    shaped(theme, toolkit, status, &Edge::Fill, Hover::Derived)
}

/// The fill of the button that marks the current choice, and the text that reads on it.
///
/// A tint of the primary colour in the page: the text of the page is readable on it, and it is
/// closer to the page than the fill of a primary button in both themes. The edge of the button,
/// in the primary colour itself, is what draws its boundary.
#[must_use]
pub fn current_fill(theme: &Theme) -> Pair {
    let palette = theme.extended_palette();
    tint(
        palette.primary.base.color,
        palette.background.base,
        CURRENT_TINT_SHARE,
    )
}

fn current_style(theme: &Theme, status: button::Status) -> button::Style {
    let palette = theme.extended_palette();
    let rest = current_fill(theme);
    let fill = if status == button::Status::Disabled {
        rest.color.scale_alpha(DISABLED_FILL_ALPHA)
    } else {
        rest.color
    };
    let base = button::Style {
        background: Some(Background::Color(fill)),
        text_color: rest.text,
        ..button::Style::default()
    };
    shaped(
        theme,
        base,
        status,
        &Edge::Line(palette.primary.base.color, CURRENT_EDGE_WIDTH),
        Hover::Derived,
    )
}

/// Gives a style of the toolkit the shape every button of the window shares: one corner radius,
/// the one of the focus ring (except on the current choice, see
/// [`ring_geometry`](crate::focus::ring_geometry)), an edge when `edge` says so, a fill the label
/// reads on, and a label that can be read when the button is disabled.
///
/// The toolkit does not check its own pairs: the default label of a primary button reads 4.43 to
/// one on its fill in the light theme, under the 4.5 of WCAG, and worse under the pointer. Every
/// opaque fill that does not carry its label at [`BUTTON_TEXT_CONTRAST`] is stepped away from the
/// label by [`readable_fill`], so the fill yields and the text never does. A fill that already
/// reads is left as it is. Under the pointer, a button of [`Hover::Derived`] takes the fill that
/// [`hovered_fill`] derives from the readable one. The edge of [`Edge::Fill`] is taken from the
/// fill after those steps, so that it follows the fill.
///
/// The toolkit halves the opacity of the fill and of the label of a disabled button, which
/// leaves a primary label at 1.41 to one against the window of the light theme. The fill is
/// left as it is half transparent, and the label is brought back to a readable colour.
fn shaped(
    theme: &Theme,
    mut style: button::Style,
    status: button::Status,
    edge: &Edge,
    hover: Hover,
) -> button::Style {
    let disabled = status == button::Status::Disabled;
    if let Some(Background::Color(color)) = style.background
        && !disabled
        && color.a >= 1.0
    {
        let mut fill = readable_fill(color, style.text_color);
        if hover == Hover::Derived && status == button::Status::Hovered {
            fill = hovered_fill(fill, style.text_color);
        }
        style.background = Some(Background::Color(fill));
    }
    let fill = match style.background {
        Some(Background::Color(color)) => Some(color),
        _ => None,
    };
    let (color, width) = match *edge {
        Edge::Bare => (Color::TRANSPARENT, 0.0),
        // The fill of a disabled button is already half transparent, and so is its edge.
        Edge::Fill => (fill.unwrap_or(Color::TRANSPARENT), EDGE_WIDTH),
        Edge::Line(color, width) if disabled => (color.scale_alpha(DISABLED_FILL_ALPHA), width),
        Edge::Line(color, width) => (color, width),
    };
    style.border = Border {
        color,
        width,
        radius: CONTROL_RADIUS.into(),
    };
    if disabled {
        style.text_color = disabled_label(theme, fill);
    }
    style
}

/// Black and white, ordered for a `fill` that carries `label`: first the one that leads away from
/// the label (black when the label is lighter than the fill, white otherwise), then the one that
/// leads toward it.
fn away_and_toward(label: Color, fill: Color) -> (Color, Color) {
    if label.relative_luminance() > fill.relative_luminance() {
        (Color::BLACK, Color::WHITE)
    } else {
        (Color::WHITE, Color::BLACK)
    }
}

/// The fill nearest to `fill` that carries `label` at [`BUTTON_TEXT_CONTRAST`] to one.
///
/// A fill that already reads is returned as it is, bit for bit, with no colour arithmetic. Else
/// `fill` is mixed, one of [`BUTTON_FILL_STEPS`] at a time, toward black when the label is lighter
/// than the fill and toward white otherwise, and the first step that reads is taken. The luminance
/// alone does not say which direction can reach the target (a label that is lighter than a dark
/// fill, but far from white, may reach it only toward white), so when no step of that direction
/// reads, the other direction is searched. When neither reads, the candidate with the highest
/// contrast seen is the best the fill can do.
fn readable_fill(fill: Color, label: Color) -> Color {
    let contrast = |candidate: Color| label.relative_contrast(candidate);
    if contrast(fill) >= BUTTON_TEXT_CONTRAST {
        return fill;
    }
    let (first, second) = away_and_toward(label, fill);
    let mut best = fill;
    for away in [first, second] {
        for step in 1..=BUTTON_FILL_STEPS {
            let share = f32::from(step) / f32::from(BUTTON_FILL_STEPS);
            let candidate = mix(fill, away, share);
            if contrast(candidate) >= BUTTON_TEXT_CONTRAST {
                return candidate;
            }
            if contrast(candidate) > contrast(best) {
                best = candidate;
            }
        }
    }
    best
}

/// The fill of a button under the pointer, whose fill at rest is `rest` and whose label is
/// `label`.
///
/// `rest` is mixed away from the label, one of [`BUTTON_FILL_STEPS`] at a time, and the first step
/// that stands [`HOVER_CONTRAST`] to one from `rest` is taken. Moving away from the label can only
/// raise the contrast of the label and of a ring of its colour. When no step of that direction
/// reaches the target, which is a `rest` already near the end of the scale, the last one, black or
/// white, is returned: the other direction is not searched, because it leads toward the label.
fn hovered_fill(rest: Color, label: Color) -> Color {
    let (away, _) = away_and_toward(label, rest);
    let mut candidate = rest;
    for step in 1..=BUTTON_FILL_STEPS {
        let share = f32::from(step) / f32::from(BUTTON_FILL_STEPS);
        candidate = mix(rest, away, share);
        if candidate.relative_contrast(rest) >= HOVER_CONTRAST {
            break;
        }
    }
    candidate
}

/// What `fill`, which may be half transparent, looks like laid over the opaque `under` when the
/// colours are blended as stored, in sRGB. That is how the software renderer of the toolkit
/// (tiny-skia, used on a computer with no graphics driver) blends.
fn laid_over(fill: Color, under: Color) -> Color {
    Color {
        r: fill.r * fill.a + under.r * (1.0 - fill.a),
        g: fill.g * fill.a + under.g * (1.0 - fill.a),
        b: fill.b * fill.a + under.b * (1.0 - fill.a),
        a: 1.0,
    }
}

/// What `fill`, which may be half transparent, looks like laid over the opaque `under` when the
/// colours are blended in linear light. That is how the graphics renderer of the toolkit (wgpu,
/// with an sRGB surface) blends, and the two renderers give different colours for one fill.
fn laid_over_linear(fill: Color, under: Color) -> Color {
    mix(under, Color { a: 1.0, ..fill }, fill.a)
}

/// The colour of the label of a disabled button whose fill is `fill`, when it has one.
///
/// The text colour of the page, faded toward what lies under the label for as long as it stays
/// at [`DISABLED_LABEL_CONTRAST`] to one against it, both over the window and over a box on it,
/// which are the two places a button is laid, and under both ways of blending a half transparent
/// fill ([`laid_over`] and [`laid_over_linear`]), because which one is drawn depends on the
/// renderer the computer runs. When no step reaches it, the text of the page is kept.
fn disabled_label(theme: &Theme, fill: Option<Color>) -> Color {
    let palette = theme.extended_palette();
    let page = palette.background.base;
    let unders = [page.color, palette.background.weakest.color].map(|under| {
        fill.map_or([under, under], |fill| {
            [laid_over(fill, under), laid_over_linear(fill, under)]
        })
    });
    (0..=DISABLED_LABEL_STEPS)
        .rev()
        .map(|step| f32::from(step) / f32::from(DISABLED_LABEL_STEPS))
        .map(|fade| mix(page.text, page.color, fade))
        .find(|label| {
            unders
                .iter()
                .flatten()
                .all(|under| label.relative_contrast(*under) >= DISABLED_LABEL_CONTRAST)
        })
        .unwrap_or(page.text)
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
    let pressable = button(text(label))
        .padding([BUTTON_PADDING_Y, BUTTON_PADDING_X])
        .style(emphasis.style())
        .on_press_maybe(message.clone());
    reachable(pressable, message, emphasis, id, keep_when_inert)
}

/// Wraps a button so the keyboard reaches it, unless it is disabled and is not to be kept.
fn reachable<'a>(
    pressable: button::Button<'a, Message>,
    message: Option<Message>,
    emphasis: Emphasis,
    id: Option<&'static str>,
    keep_when_inert: bool,
) -> Element<'a, Message> {
    let enabled = message.is_some();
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

/// How a choice takes its room, which is the part of its look that is not its fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// In a column: as wide as the column, and as tall as `lines` lines of its label, whatever
    /// the label. A label that is longer wraps onto the lines it has and is cut after the last
    /// of them.
    Column {
        /// How many lines the label has room for.
        lines: u8,
    },
    /// In a row that wraps: as wide as its label, up to the width of the row. A label wider
    /// than that wraps onto as many lines as it needs, breaking a word only when the word
    /// alone does not fit, and the chip is as tall as its lines. Widths are ragged in such a
    /// row, which is normal for chips; a chip is taller than one line only where its label
    /// could not fit on one.
    Row,
}

impl Fit {
    /// The height a choice of this fit asks for: in a column it does not depend on the label,
    /// in a row it is that of the lines the label takes.
    fn height(self) -> Length {
        match self {
            Self::Column { lines } => Length::Fixed(
                f32::from(lines.max(1)) * BODY_TEXT * LINE_SCALE + 2.0 * BUTTON_PADDING_Y,
            ),
            Self::Row => Length::Shrink,
        }
    }
}

/// A choice among several, which says which one is in force without changing a word of its
/// label: the current one is drawn with [`Emphasis::Current`] and a check glyph of its own, in
/// front of the label, in a slot every choice keeps, so that choosing moves nothing and
/// resizes nothing.
///
/// The label is the whole of its text widget, exactly as it was given. With no `message` the
/// choice is drawn disabled and is left out of the order Tab walks in.
#[must_use]
pub fn choice<'a>(
    label: String,
    current: bool,
    message: Option<Message>,
    id: Option<&'static str>,
    fit: Fit,
) -> Element<'a, Message> {
    // What is inside a chip of a fixed height fills it, so that a short label is centred in
    // it; inside a chip as tall as its label, it takes the height of the label.
    let (width, wrapping, content_height) = match fit {
        Fit::Column { lines } if lines > 1 => (Length::Fill, Wrapping::WordOrGlyph, Length::Fill),
        Fit::Column { .. } => (Length::Fill, Wrapping::None, Length::Fill),
        Fit::Row => (Length::Shrink, Wrapping::WordOrGlyph, Length::Shrink),
    };
    let mark: Element<'a, Message> = if current {
        text(CURRENT_MARK.to_string())
            .font(<iced::Renderer as iced::advanced::text::Renderer>::ICON_FONT)
            .size(BODY_TEXT)
            .width(MARK_SLOT)
            .align_x(Alignment::Center)
            .into()
    } else {
        space::horizontal().width(MARK_SLOT).into()
    };
    let words = text(label)
        .size(BODY_TEXT)
        .line_height(LineHeight::Relative(LINE_SCALE))
        .wrapping(wrapping)
        .width(width);
    let content = row![mark, words]
        .spacing(MARK_GAP)
        .align_y(Alignment::Center)
        .width(width)
        .height(content_height);
    let emphasis = if current {
        Emphasis::Current
    } else {
        Emphasis::Secondary
    };
    let pressable = button(content)
        .padding([BUTTON_PADDING_Y, BUTTON_PADDING_X])
        .width(width)
        .height(fit.height())
        .clip(true)
        .style(emphasis.style())
        .on_press_maybe(message.clone());
    reachable(pressable, message, emphasis, id, false)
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

/// The colour of `tone` mixed into the page as a tint, starting from `start` as the share of the
/// page, with the text of the page, which is the pair that reads.
///
/// When the text of the theme, the one every other box is read in, is not readable enough on
/// the tint, more of the page background is mixed in until it is: the tone gets paler, never the
/// text less readable.
fn tint(tone: Color, page: Pair, start: f32) -> Pair {
    (0..=TONE_STEPS)
        .map(|step| {
            let share = start + (1.0 - start) * f32::from(step) / f32::from(TONE_STEPS);
            Pair {
                color: mix(tone, page.color, share),
                text: page.text,
            }
        })
        .find(|pair| pair.text.relative_contrast(pair.color) >= TONE_TEXT_CONTRAST)
        .unwrap_or(page)
}

/// A box tinted with `tone`, edged with its strong shade, over the page.
fn toned_box(tone: Color, edge: Pair, page: Pair) -> container::Style {
    let fill = tint(tone, page, TINT_SHARE);
    container::Style {
        background: Some(fill.color.into()),
        text_color: Some(fill.text),
        border: Border {
            width: 1.0,
            radius: CONTROL_RADIUS.into(),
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
    padded_box(tone, SPACING, content.into())
}

/// [`boxed`] with `padding` inside it, for a window that has no room to spare.
#[must_use]
pub fn boxed_within<'a>(
    padding: f32,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    padded_box(Tone::Neutral, padding, content.into())
}

fn padded_box(tone: Tone, padding: f32, content: Element<'_, Message>) -> Element<'_, Message> {
    container(content)
        .padding(padding)
        .width(Length::Fill)
        .style(tone.style())
        .into()
}

/// A place in a column for what is not always there, with `below` under it when it is.
///
/// The toolkit keeps focus and scroll offsets by position in the tree, so what comes and goes
/// must not move what follows it: the place stays, empty, when there is nothing in it.
pub(crate) fn slot(content: Option<Element<'_, Message>>, below: f32) -> Element<'_, Message> {
    match content {
        Some(content) => container(content)
            .padding(Padding::ZERO.bottom(below))
            .into(),
        None => column![].into(),
    }
}
