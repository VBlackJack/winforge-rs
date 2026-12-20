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
use iced::widget::{button, container};
use iced::{Background, Color, Theme};
use support::contrast::{NON_TEXT_MINIMUM, TEXT_MINIMUM, contrast_ratio, rgb};
use support::{FakeMachine, app_with, catalog_of, config};
use tempfile::TempDir;
use winforge_gui::app::Work;
use winforge_gui::focus::{Surface, ring_color};
use winforge_gui::view;
use winforge_gui::widgets::Emphasis;

/// Every theme the window can be drawn in, by name. The window opens in one of them and has no
/// way to change it yet: when it gains one, its choices belong here.
fn themes_the_window_can_show() -> Vec<(&'static str, Theme)> {
    vec![("Light", Theme::Light), ("Dracula", Theme::Dracula)]
}

/// Every emphasis a button has.
const EMPHASES: [Emphasis; 3] = [Emphasis::Primary, Emphasis::Secondary, Emphasis::Plain];

/// The states a button that can hold focus is drawn in: a disabled one cannot hold it.
const STATES: [button::Status; 3] = [
    button::Status::Active,
    button::Status::Hovered,
    button::Status::Pressed,
];

/// The colour of a fill, which must be a plain colour for its contrast to mean anything.
fn plain(background: Option<Background>, what: &str) -> Color {
    match background {
        Some(Background::Color(color)) => color,
        other => panic!("{what} is not a plain colour: {other:?}"),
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

/// Every colour the ring of a button of `emphasis` can be drawn over in `theme`.
fn fills_under(emphasis: Emphasis, theme: &Theme) -> Vec<(String, Color)> {
    let style = emphasis.style();
    let mut fills = Vec::new();
    for state in STATES {
        match style(theme, state).background {
            Some(background) => fills.push((
                format!("{emphasis:?} button, {state:?}"),
                plain(Some(background), "the fill of a button"),
            )),
            None => {
                for (place, fill) in ["window", "box"].into_iter().zip(page_fills(theme)) {
                    fills.push((
                        format!("{emphasis:?} button on the {place}, {state:?}"),
                        fill,
                    ));
                }
            }
        }
    }
    fills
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
fn the_focus_ring_stays_visible_on_every_button_fill_of_every_theme() {
    for (name, theme) in themes_the_window_can_show() {
        for emphasis in EMPHASES {
            let ring = ring_color(&theme, emphasis.surface());
            for (place, fill) in fills_under(emphasis, &theme) {
                let ratio = contrast_ratio(ring, fill);
                assert!(
                    ratio >= NON_TEXT_MINIMUM,
                    "{name}: the ring on the {place} is {ratio:.2} to one, under {NON_TEXT_MINIMUM}"
                );
            }
        }
    }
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
