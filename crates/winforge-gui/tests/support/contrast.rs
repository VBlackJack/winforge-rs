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

//! The contrast of two colours, as the WCAG defines it.
//!
//! The formula is WCAG 2.1 "relative luminance" and "contrast ratio":
//!
//! ```text
//! channel   = c / 12.92                      when c <= 0.03928
//!           = ((c + 0.055) / 1.055) ^ 2.4    otherwise          (c is an sRGB channel, 0..=1)
//! L         = 0.2126 R + 0.7152 G + 0.0722 B                    (R, G, B linearised as above)
//! contrast  = (L_lighter + 0.05) / (L_darker + 0.05)            (from 1:1 to 21:1)
//! ```
//!
//! The thresholds the window is held to are the AA ones: [`TEXT_MINIMUM`] for text (SC 1.4.3)
//! and [`NON_TEXT_MINIMUM`] for the parts of a control that identify it, such as a focus ring
//! (SC 1.4.11).
//!
//! It is written here, from the specification, rather than taken from the toolkit: the toolkit
//! computes the colours the window draws with, and a test that borrowed its arithmetic could
//! agree with it about a mistake.

use iced::Color;

/// The least contrast WCAG 1.4.3 (AA) accepts for body text.
pub const TEXT_MINIMUM: f64 = 4.5;

/// The least contrast WCAG 1.4.11 accepts for a user interface component and its focus ring.
pub const NON_TEXT_MINIMUM: f64 = 3.0;

/// One sRGB channel in `0..=1`, brought to linear light.
fn linear(channel: f32) -> f64 {
    let channel = f64::from(channel);
    if channel <= 0.03928 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

/// The relative luminance of an opaque colour, from 0 for black to 1 for white.
pub fn relative_luminance(color: Color) -> f64 {
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

/// The contrast ratio of two opaque colours, from 1 to 21, whichever is the lighter.
///
/// A colour that is not opaque has no contrast of its own, it depends on what is under it, so
/// one is refused rather than measured as if it were opaque.
pub fn contrast_ratio(first: Color, second: Color) -> f64 {
    assert!(
        first.a >= 1.0 && second.a >= 1.0,
        "contrast is measured between opaque colours, got {first:?} and {second:?}"
    );
    let (first, second) = (relative_luminance(first), relative_luminance(second));
    let (lighter, darker) = if first >= second {
        (first, second)
    } else {
        (second, first)
    };
    (lighter + 0.05) / (darker + 0.05)
}

/// An opaque colour from its `#RRGGBB` bytes.
pub fn rgb(hex: u32) -> Color {
    let [_, red, green, blue] = hex.to_be_bytes();
    Color::from_rgb8(red, green, blue)
}
