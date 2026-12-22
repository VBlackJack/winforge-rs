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

//! The colours of the window, held to the WCAG contrast thresholds in every theme it can show.
//!
//! The focus ring is drawn by hand (see `winforge_gui::focus`), so nothing in the toolkit
//! guarantees that it can be seen. These tests are what makes a change of theme safe: add a
//! theme to [`themes_the_window_can_show`] and every check below runs for it.
//!
//! The fills a ring can be drawn over are read from the toolkit's own style functions, the
//! ones the window draws its buttons and boxes with, and not copied here.

mod support;

use std::sync::Arc;

use iced::theme::Base;
use iced::theme::palette::mix;
use iced::widget::{button, container};
use iced::{Background, Color, Rectangle, Theme};
use support::contrast::{NON_TEXT_MINIMUM, TEXT_MINIMUM, contrast_ratio, rgb};
use support::{FakeMachine, app_with, catalog_of, config};
use tempfile::TempDir;
use winforge_core::preferences::WindowTheme;
use winforge_gui::app::{Work, theme_of};
use winforge_gui::focus::{CONTROL_RADIUS, Surface, ring_color, ring_geometry};
use winforge_gui::view;
use winforge_gui::widgets::{Emphasis, Tone};

/// Every theme the window can be drawn in, by name. A person chooses among them on the
/// preferences page, and a test below holds this list to those choices.
fn themes_the_window_can_show() -> Vec<(&'static str, Theme)> {
    vec![("Light", Theme::Light), ("Dracula", Theme::Dracula)]
}

#[test]
fn the_themes_measured_here_are_exactly_the_ones_that_can_be_chosen() {
    let measured: Vec<Theme> = themes_the_window_can_show()
        .into_iter()
        .map(|(_, theme)| theme)
        .collect();
    let chosen: Vec<Theme> = WindowTheme::ALL.into_iter().map(theme_of).collect();
    for theme in &chosen {
        assert!(measured.contains(theme), "{theme:?} is not measured");
    }
    for theme in &measured {
        assert!(chosen.contains(theme), "{theme:?} cannot be chosen");
    }
}

/// Every emphasis a button has.
const EMPHASES: [Emphasis; 5] = [
    Emphasis::Primary,
    Emphasis::Secondary,
    Emphasis::Plain,
    Emphasis::Current,
    Emphasis::Danger,
];

/// Where `emphasis` stands in [`EMPHASES`].
///
/// The match has no wildcard arm on purpose: a sixth emphasis does not compile until it is named
/// here. That is all the compiler guarantees. Whoever names it must also add it to [`EMPHASES`]
/// and raise [`EMPHASES_NAMED`], and `every_emphasis_is_measured` checks that the list and the
/// count agree with each other and with this match for the emphases they hold.
const fn emphasis_position(emphasis: Emphasis) -> usize {
    match emphasis {
        Emphasis::Primary => 0,
        Emphasis::Secondary => 1,
        Emphasis::Plain => 2,
        Emphasis::Current => 3,
        Emphasis::Danger => 4,
    }
}

/// How many emphases [`emphasis_position`] names: one more than its highest position. Written by
/// hand, to be raised together with the match when an emphasis is added.
const EMPHASES_NAMED: usize = 5;

/// Every surface a focus ring can be drawn over.
const SURFACES: [Surface; 5] = [
    Surface::Page,
    Surface::Primary,
    Surface::Secondary,
    Surface::Current,
    Surface::Danger,
];

/// Where `surface` stands in [`SURFACES`], with no wildcard arm for the reason given for
/// [`emphasis_position`].
const fn surface_position(surface: Surface) -> usize {
    match surface {
        Surface::Page => 0,
        Surface::Primary => 1,
        Surface::Secondary => 2,
        Surface::Current => 3,
        Surface::Danger => 4,
    }
}

/// How many surfaces [`surface_position`] names: one more than its highest position. Written by
/// hand, to be raised together with the match, and with [`SURFACES`], when a surface is added.
const SURFACES_NAMED: usize = 5;

/// The contrast the label of a disabled button is brought to, which is the target of
/// `disabled_label` in the toolkit module: a disabled button is exempt from WCAG, but its label
/// is still held at this, under the 4.5 of an enabled one.
const DISABLED_LABEL_MINIMUM: f64 = 3.2;

/// The least contrast between the fill of a button at rest and its fill under the pointer. No
/// WCAG criterion sets one: it is the project's own floor for a hover that can be seen.
const HOVER_MINIMUM: f64 = 1.20;

/// The least difference, as a share of the channel range and over the sRGB channel that differs
/// the most, between two fills that must not be taken for one another.
const VISIBLE_DIFFERENCE: f32 = 0.10;

/// Every tone a box has.
const TONES: [Tone; 4] = [Tone::Neutral, Tone::Success, Tone::Attention, Tone::Danger];

/// The states a button that can hold focus is drawn in. A disabled one is among them: the Stop
/// button once it was pressed and the Install button while the tools are checked go inert and
/// keep the focus they held.
const STATES: [button::Status; 4] = [
    button::Status::Active,
    button::Status::Hovered,
    button::Status::Pressed,
    button::Status::Disabled,
];

/// The states a button answers to: every one but the disabled one.
fn enabled_states() -> impl Iterator<Item = button::Status> {
    STATES
        .into_iter()
        .filter(|state| *state != button::Status::Disabled)
}

/// Every emphasis that has a fill: all but the plain one, whose lack of fill is pinned by
/// `a_plain_button_draws_neither_a_fill_nor_a_border`.
fn filled_emphases() -> impl Iterator<Item = Emphasis> {
    EMPHASES
        .into_iter()
        .filter(|emphasis| *emphasis != Emphasis::Plain)
}

/// The fill of a button of `emphasis` in `state`.
fn fill_of(emphasis: Emphasis, theme: &Theme, state: button::Status) -> Color {
    plain(
        emphasis.style()(theme, state).background,
        "the fill of a button",
    )
}

/// The difference of two opaque colours in the sRGB channel where they differ the most.
fn channel_difference(first: Color, second: Color) -> f32 {
    [first.r - second.r, first.g - second.g, first.b - second.b]
        .into_iter()
        .map(f32::abs)
        .fold(0.0, f32::max)
}

/// The colour of a fill, which must be a plain colour for its contrast to mean anything.
fn plain(background: Option<Background>, what: &str) -> Color {
    match background {
        Some(Background::Color(color)) => color,
        other => panic!("{what} is not a plain colour: {other:?}"),
    }
}

/// What `fill` looks like laid over `under`, which is opaque.
fn laid_over(fill: Color, under: Color) -> Color {
    Color {
        r: fill.r * fill.a + under.r * (1.0 - fill.a),
        g: fill.g * fill.a + under.g * (1.0 - fill.a),
        b: fill.b * fill.a + under.b * (1.0 - fill.a),
        a: 1.0,
    }
}

/// What lies under a control that has no fill of its own: the window, or a box on the window.
fn page_fills(theme: &Theme) -> [Color; 2] {
    [
        theme.base().background_color,
        plain(
            container::bordered_box(theme).background,
            "the fill of a box",
        ),
    ]
}

/// The two places a button is laid, by name, with what is under it in each.
fn places(theme: &Theme) -> [(&'static str, Color); 2] {
    let [window, boxed] = page_fills(theme);
    [("window", window), ("box", boxed)]
}

/// Every colour a button of `emphasis` is seen over in `state` in `theme`, by description: what
/// its ring is drawn over and what its label is read on.
fn fills_in(emphasis: Emphasis, theme: &Theme, state: button::Status) -> Vec<(String, Color)> {
    let style = emphasis.style();
    let mut fills = Vec::new();
    match style(theme, state).background {
        // A fill that lets what is under it show through, as a disabled button's does, is
        // read as it looks: laid over the window and over a box.
        // The two renderers of the toolkit blend differently, so both composites are measured:
        // the software one (tiny-skia) in sRGB, the graphics one (wgpu) in linear light.
        Some(Background::Color(fill)) if fill.a < 1.0 => {
            for (place, under) in places(theme) {
                fills.push((
                    format!("{emphasis:?} button over the {place}, {state:?}, blended in sRGB"),
                    laid_over(fill, under),
                ));
                fills.push((
                    format!("{emphasis:?} button over the {place}, {state:?}, blended in linear"),
                    mix(under, Color { a: 1.0, ..fill }, fill.a),
                ));
            }
        }
        Some(background) => fills.push((
            format!("{emphasis:?} button, {state:?}"),
            plain(Some(background), "the fill of a button"),
        )),
        None => {
            for (place, fill) in places(theme) {
                fills.push((
                    format!("{emphasis:?} button on the {place}, {state:?}"),
                    fill,
                ));
            }
        }
    }
    fills
}

/// Every colour the ring of a button of `emphasis` can be drawn over in `theme`.
fn fills_under(emphasis: Emphasis, theme: &Theme) -> Vec<(String, button::Status, Color)> {
    STATES
        .into_iter()
        .flat_map(|state| {
            fills_in(emphasis, theme, state)
                .into_iter()
                .map(move |(place, fill)| (place, state, fill))
        })
        .collect()
}

#[test]
fn the_contrast_formula_gives_twenty_one_to_one_for_black_on_white() {
    assert!((contrast_ratio(Color::BLACK, Color::WHITE) - 21.0).abs() < 1e-9);
    assert!((contrast_ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 1e-9);
}

#[test]
fn the_contrast_formula_gives_one_to_one_for_a_colour_against_itself() {
    assert!((contrast_ratio(rgb(0x00BD_93F9), rgb(0x00BD_93F9)) - 1.0).abs() < 1e-9);
}

#[test]
fn the_contrast_formula_reproduces_the_ratios_measured_by_hand() {
    // Black on the blurple of the first colour theme: 4.56 to one, the ring that worked.
    let blurple = contrast_ratio(Color::BLACK, rgb(0x0058_65F2));
    assert!((blurple - 4.56).abs() < 0.005, "measured {blurple}");
    // The base text of Dracula on its purple: 2.26 to one, the ring that would have vanished.
    let purple = contrast_ratio(rgb(0x00F8_F8F2), rgb(0x00BD_93F9));
    assert!((purple - 2.26).abs() < 0.005, "measured {purple}");
}

#[test]
fn the_contrast_formula_does_not_depend_on_which_colour_is_lighter() {
    let (first, second) = (rgb(0x0028_2A36), rgb(0x00F8_F8F2));
    assert!((contrast_ratio(first, second) - contrast_ratio(second, first)).abs() < 1e-12);
}

#[test]
fn every_emphasis_is_measured() {
    // The list is held to the exhaustive match above: each emphasis stands where the match says,
    // and the match names as many as the list holds.
    for (index, emphasis) in EMPHASES.into_iter().enumerate() {
        assert_eq!(
            emphasis_position(emphasis),
            index,
            "{emphasis:?} is not where EMPHASES lists it"
        );
    }
    assert_eq!(
        EMPHASES.len(),
        EMPHASES_NAMED,
        "EMPHASES does not hold every emphasis emphasis_position names"
    );
}

#[test]
fn every_focus_ring_surface_is_measured_and_is_the_surface_of_an_emphasis() {
    for (index, surface) in SURFACES.into_iter().enumerate() {
        assert_eq!(
            surface_position(surface),
            index,
            "{surface:?} is not where SURFACES lists it"
        );
        assert!(
            EMPHASES
                .into_iter()
                .any(|emphasis| emphasis.surface() == surface),
            "no emphasis is drawn over {surface:?}, so no test measures a ring on it"
        );
    }
    assert_eq!(
        SURFACES.len(),
        SURFACES_NAMED,
        "SURFACES does not hold every surface surface_position names"
    );
    for emphasis in EMPHASES {
        assert!(
            SURFACES.contains(&emphasis.surface()),
            "{emphasis:?} is drawn over a surface SURFACES does not list"
        );
    }
}

#[test]
fn the_current_and_danger_buttons_have_a_ring_surface_of_their_own() {
    assert_eq!(Emphasis::Current.surface(), Surface::Current);
    assert_eq!(Emphasis::Danger.surface(), Surface::Danger);
}

#[test]
fn the_focus_ring_stays_visible_on_every_button_fill_of_every_theme() {
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in EMPHASES {
            for (place, state, fill) in fills_under(emphasis, &theme) {
                // A button that is drawn disabled takes the ring made for that: the window wraps
                // an inert button it keeps with the ring of the page (see `reachable`).
                let surface = if state == button::Status::Disabled {
                    Surface::Page
                } else {
                    emphasis.surface()
                };
                let ring = ring_color(&theme, surface);
                let ratio = contrast_ratio(ring, fill);
                if ratio < NON_TEXT_MINIMUM {
                    violations.push(format!(
                        "{name}: the ring on the {place} is {ratio:.2} to one, under {NON_TEXT_MINIMUM}"
                    ));
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn the_focus_ring_stays_visible_around_a_tick_on_the_window_and_on_a_box_in_every_theme() {
    for (name, theme) in themes_the_window_can_show() {
        let ring = ring_color(&theme, Surface::Page);
        for fill in page_fills(&theme) {
            let ratio = contrast_ratio(ring, fill);
            assert!(
                ratio >= NON_TEXT_MINIMUM,
                "{name}: the ring on {fill:?} is {ratio:.2} to one, under {NON_TEXT_MINIMUM}"
            );
        }
    }
}

// The colour of the ring against the fill of the current choice, at rest and hovered, is held by
// `the_focus_ring_stays_visible_on_every_button_fill_of_every_theme`: what is left to hold is that
// the fill, and not the edge, is what the ring is drawn over.
#[test]
fn the_ring_of_the_current_choice_stands_on_its_fill_and_leaves_its_violet_edge_in_sight() {
    let bounds = Rectangle {
        x: 10.0,
        y: 20.0,
        width: 120.0,
        height: 36.0,
    };
    let (ring, radius) = ring_geometry(bounds, Surface::Current);
    for (name, theme) in themes_the_window_can_show() {
        for state in [button::Status::Active, button::Status::Hovered] {
            let edge = Emphasis::Current.style()(&theme, state).border;
            assert!(edge.width > 0.0, "{name}: the current choice has an edge");
            assert!(
                ring.x >= bounds.x + edge.width
                    && ring.y >= bounds.y + edge.width
                    && ring.x + ring.width <= bounds.x + bounds.width - edge.width
                    && ring.y + ring.height <= bounds.y + bounds.height - edge.width,
                "{name}, {state:?}: the ring {ring:?} overlaps the edge of {bounds:?}"
            );
            // Against the edge, with no sliver of fill between the two, and round with it.
            assert_eq!(ring, bounds.shrink(edge.width), "{name}, {state:?}");
            assert_eq!(
                radius.to_bits(),
                (CONTROL_RADIUS - edge.width).max(0.0).to_bits(),
                "{name}, {state:?}: the corners are concentric with those of the button"
            );
        }
    }
}

#[test]
fn the_ring_of_every_other_surface_is_drawn_on_the_bounds_of_the_control() {
    let bounds = Rectangle {
        x: 10.0,
        y: 20.0,
        width: 120.0,
        height: 36.0,
    };
    for surface in SURFACES
        .into_iter()
        .filter(|surface| *surface != Surface::Current)
    {
        assert_eq!(
            ring_geometry(bounds, surface),
            (bounds, CONTROL_RADIUS),
            "{surface:?}"
        );
    }
}

#[test]
fn the_focus_ring_follows_the_surface_it_is_drawn_on() {
    // The ring of a primary button is the readable text of the primary fill, whatever the
    // base text of the theme is: that is the difference the first measurement showed.
    let theme = Theme::Dracula;
    let primary = ring_color(&theme, Surface::Primary);
    assert_eq!(primary, theme.extended_palette().primary.base.text);
    assert_ne!(primary, theme.palette().text);
}

#[test]
fn the_label_of_every_enabled_button_is_readable_on_its_fill_in_every_theme() {
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in EMPHASES {
            for state in enabled_states() {
                let label = emphasis.style()(&theme, state).text_color;
                for (place, fill) in fills_in(emphasis, &theme, state) {
                    // A label that is not opaque, as the hovered one of a plain button is, is
                    // read as it looks over its ground.
                    let ratio = contrast_ratio(laid_over(label, fill), fill);
                    if ratio < TEXT_MINIMUM {
                        violations.push(format!(
                            "{name}: the label of the {place} is {ratio:.2} to one, under {TEXT_MINIMUM}"
                        ));
                    }
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn the_label_of_a_disabled_button_keeps_the_contrast_it_is_brought_to_in_every_theme() {
    // A disabled button is exempt from WCAG 1.4.3, so the bar is the one the toolkit module
    // sets itself, over the window and over a box, the two places a button is laid.
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in EMPHASES {
            let label = emphasis.style()(&theme, button::Status::Disabled).text_color;
            for (place, fill) in fills_in(emphasis, &theme, button::Status::Disabled) {
                let ratio = contrast_ratio(laid_over(label, fill), fill);
                if ratio < DISABLED_LABEL_MINIMUM {
                    violations.push(format!(
                        "{name}: the disabled label of the {place} is {ratio:.2} to one, under {DISABLED_LABEL_MINIMUM}"
                    ));
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn the_boundary_of_every_button_that_draws_one_is_visible_on_the_page_in_every_theme() {
    // WCAG 1.4.11: what identifies a control must reach 3 to one against what is next to it.
    // That is the border when the button draws one, and its fill when it does not. Measured in
    // every state a button answers to; a disabled one is exempt from the criterion.
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in EMPHASES {
            if emphasis == Emphasis::Plain {
                // A plain button is its label and nothing else: no fill and no border, so it has
                // no boundary to measure. `a_plain_button_draws_neither_a_fill_nor_a_border`
                // pins that, so the exemption ends the day it is given a fill.
                continue;
            }
            for state in enabled_states() {
                let style = emphasis.style()(&theme, state);
                let boundary = if style.border.width > 0.0 {
                    style.border.color
                } else {
                    plain(style.background, "the fill of a button")
                };
                for (place, under) in places(&theme) {
                    let ratio = contrast_ratio(laid_over(boundary, under), under);
                    if ratio < NON_TEXT_MINIMUM {
                        violations.push(format!(
                            "{name}: the boundary of a {emphasis:?} button over the {place}, {state:?}, is {ratio:.2} to one, under {NON_TEXT_MINIMUM}"
                        ));
                    }
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn a_plain_button_draws_neither_a_fill_nor_a_border() {
    for (name, theme) in themes_the_window_can_show() {
        for state in STATES {
            let style = Emphasis::Plain.style()(&theme, state);
            assert!(
                style.background.is_none(),
                "{name}: a plain button has a fill in {state:?}: measure its boundary"
            );
            assert!(
                style.border.width <= 0.0,
                "{name}: a plain button has a border in {state:?}: measure its boundary"
            );
        }
    }
}

#[test]
fn the_current_choice_is_not_drawn_as_the_page_it_stands_on() {
    for (name, theme) in themes_the_window_can_show() {
        for state in enabled_states() {
            let fill = plain(
                Emphasis::Current.style()(&theme, state).background,
                "the fill of the current choice",
            );
            for (place, under) in places(&theme) {
                assert_ne!(
                    fill, under,
                    "{name}: the current choice has the fill of the {place}, {state:?}"
                );
            }
        }
    }
}

#[test]
fn the_current_choice_is_not_taken_for_a_primary_button() {
    for (name, theme) in themes_the_window_can_show() {
        for state in enabled_states() {
            let current = Emphasis::Current.style()(&theme, state);
            let primary = Emphasis::Primary.style()(&theme, state);
            assert_ne!(
                current.background, primary.background,
                "{name}: the current choice has the fill of a primary button, {state:?}"
            );
        }
        // Its edge is in the primary colour and thicker than the edge of any other button, so
        // that it is marked by a shape as well as by a tint.
        let current = Emphasis::Current.style()(&theme, button::Status::Active);
        assert_eq!(
            current.border.color,
            theme.extended_palette().primary.base.color,
            "{name}: the edge of the current choice"
        );
        for other in EMPHASES {
            if other == Emphasis::Current {
                continue;
            }
            let edge = other.style()(&theme, button::Status::Active).border.width;
            assert!(
                current.border.width > edge,
                "{name}: the edge of the current choice is not thicker than that of {other:?}"
            );
        }
    }
}

#[test]
fn every_button_that_has_a_fill_has_one_of_its_own_in_every_theme() {
    // A fill shared with another emphasis, or with the page, would say nothing the other does
    // not: the danger button must not collapse into the primary one, nor the current choice into
    // the page.
    for (name, theme) in themes_the_window_can_show() {
        let fills: Vec<(Emphasis, Color)> = EMPHASES
            .into_iter()
            .filter(|emphasis| *emphasis != Emphasis::Plain)
            .map(|emphasis| {
                let style = emphasis.style()(&theme, button::Status::Active);
                (emphasis, plain(style.background, "the fill of a button"))
            })
            .collect();
        for (index, (first, first_fill)) in fills.iter().enumerate() {
            for (_, under) in places(&theme) {
                assert_ne!(
                    *first_fill, under,
                    "{name}: a {first:?} button is drawn with the fill of the page"
                );
            }
            for (second, second_fill) in &fills[index + 1..] {
                assert_ne!(
                    first_fill, second_fill,
                    "{name}: {first:?} and {second:?} buttons are drawn with the same fill"
                );
            }
        }
    }
}

#[test]
fn a_fill_that_already_reads_is_drawn_as_the_toolkit_draws_it() {
    // The adjustment of the fill touches only a fill whose label does not read on it. The
    // secondary button reads at the target in both themes by the numbers of the toolkit, so its
    // fill and its label must come out exactly as `button::secondary` gives them, at rest, under
    // the pointer and pressed.
    for (name, theme) in themes_the_window_can_show() {
        for state in enabled_states() {
            let drawn = Emphasis::Secondary.style()(&theme, state);
            let toolkit = button::secondary(&theme, state);
            assert_eq!(
                drawn.background, toolkit.background,
                "{name}: a fill that already reads was changed, {state:?}"
            );
            assert_eq!(
                drawn.text_color, toolkit.text_color,
                "{name}: the label of a fill that already reads was changed, {state:?}"
            );
        }
    }
}

#[test]
fn hovering_a_filled_button_changes_its_fill_enough_to_be_seen_in_every_theme() {
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in filled_emphases() {
            let ratio = contrast_ratio(
                fill_of(emphasis, &theme, button::Status::Active),
                fill_of(emphasis, &theme, button::Status::Hovered),
            );
            println!("{name} {emphasis:?} rest/hover {ratio:.3}");
            if ratio < HOVER_MINIMUM {
                violations.push(format!(
                    "{name}: the hovered fill of a {emphasis:?} button is {ratio:.3} to one from its fill at rest, under {HOVER_MINIMUM}"
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn hovering_moves_the_fill_away_from_the_label_in_every_theme() {
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        // A secondary button is left as the toolkit draws it, and in the light theme its hovered
        // fill is nearer to the label than the one at rest. Its label is still held to the
        // minimum for text in every enabled state.
        for emphasis in filled_emphases().filter(|emphasis| *emphasis != Emphasis::Secondary) {
            let [rest, hovered] = [button::Status::Active, button::Status::Hovered].map(|state| {
                let label = emphasis.style()(&theme, state).text_color;
                let fill = fill_of(emphasis, &theme, state);
                contrast_ratio(laid_over(label, fill), fill)
            });
            if hovered < rest {
                violations.push(format!(
                    "{name}: the label of a {emphasis:?} button reads {hovered:.3} to one under the pointer, under the {rest:.3} at rest"
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn a_hovered_fill_is_not_taken_for_the_page_or_for_another_button() {
    let mut violations = Vec::new();
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in filled_emphases() {
            let hovered = fill_of(emphasis, &theme, button::Status::Hovered);
            let mut others: Vec<(String, Color)> = places(&theme)
                .into_iter()
                .map(|(place, under)| (format!("the {place}"), under))
                .collect();
            for other in filled_emphases().filter(|other| *other != emphasis) {
                for state in [button::Status::Active, button::Status::Hovered] {
                    others.push((
                        format!("a {other:?} button, {state:?}"),
                        fill_of(other, &theme, state),
                    ));
                }
            }
            for (what, color) in others {
                let difference = channel_difference(hovered, color);
                if difference < VISIBLE_DIFFERENCE {
                    violations.push(format!(
                        "{name}: a hovered {emphasis:?} button differs from {what} by {difference:.3}, under {VISIBLE_DIFFERENCE}"
                    ));
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn hovering_the_current_choice_changes_its_fill() {
    for (name, theme) in themes_the_window_can_show() {
        let active = Emphasis::Current.style()(&theme, button::Status::Active).background;
        let hovered = Emphasis::Current.style()(&theme, button::Status::Hovered).background;
        assert_ne!(
            hovered, active,
            "{name}: the current choice does not answer to the pointer"
        );
    }
}

#[test]
fn body_text_is_readable_on_the_window_background_in_every_theme() {
    for (name, theme) in themes_the_window_can_show() {
        let base = theme.base();
        let ratio = contrast_ratio(base.text_color, base.background_color);
        assert!(
            ratio >= TEXT_MINIMUM,
            "{name}: body text on the window is {ratio:.2} to one, under {TEXT_MINIMUM}"
        );
    }
}

#[test]
fn body_text_is_readable_in_a_box_in_every_theme() {
    for (name, theme) in themes_the_window_can_show() {
        let style = container::bordered_box(&theme);
        let text = style.text_color.expect("a box sets its own text colour");
        let fill = plain(style.background, "the fill of a box");
        let ratio = contrast_ratio(text, fill);
        assert!(
            ratio >= TEXT_MINIMUM,
            "{name}: body text in a box is {ratio:.2} to one, under {TEXT_MINIMUM}"
        );
    }
}

#[test]
fn the_text_of_every_tone_is_readable_on_its_own_box_in_every_theme() {
    for (name, theme) in themes_the_window_can_show() {
        for tone in TONES {
            let style = tone.style()(&theme);
            let text = style
                .text_color
                .expect("a toned box sets its own text colour");
            let fill = plain(style.background, "the fill of a toned box");
            let ratio = contrast_ratio(text, fill);
            assert!(
                ratio >= TEXT_MINIMUM,
                "{name}: text in a {tone:?} box is {ratio:.2} to one, under {TEXT_MINIMUM}"
            );
        }
    }
}

#[test]
fn the_neutral_tone_is_the_plain_box_the_window_always_had() {
    for (name, theme) in themes_the_window_can_show() {
        let neutral = Tone::Neutral.style()(&theme);
        let plain_box = container::bordered_box(&theme);
        assert_eq!(neutral.background, plain_box.background, "{name}: fill");
        assert_eq!(neutral.text_color, plain_box.text_color, "{name}: text");
        assert_eq!(neutral.border, plain_box.border, "{name}: border");
    }
}

#[test]
fn every_tone_has_a_fill_of_its_own_in_every_theme() {
    // A tone that drew the same fill as another would say nothing the other does not: the
    // attention tone in particular must not collapse into the danger tone, because "not
    // verified" is deliberately kept out of the failures.
    for (name, theme) in themes_the_window_can_show() {
        let fills: Vec<(Tone, Color)> = TONES
            .into_iter()
            .map(|tone| {
                let style = tone.style()(&theme);
                (tone, plain(style.background, "the fill of a toned box"))
            })
            .collect();
        for (index, (first, first_fill)) in fills.iter().enumerate() {
            for (second, second_fill) in &fills[index + 1..] {
                assert_ne!(
                    first_fill, second_fill,
                    "{name}: {first:?} and {second:?} are drawn with the same fill"
                );
            }
        }
    }
}

#[test]
fn the_window_opens_in_a_theme_the_contrast_tests_cover() {
    let root = TempDir::new().expect("a folder to work in");
    let machine = Arc::new(FakeMachine::new());
    let app = app_with(config(
        machine,
        catalog_of(Vec::new()),
        root.path(),
        None,
        Work::Inline,
    ));
    let shown = view::theme(&app);
    assert!(
        themes_the_window_can_show()
            .iter()
            .any(|(_, covered)| *covered == shown),
        "the window opens in {shown}, which no contrast test covers"
    );
}
