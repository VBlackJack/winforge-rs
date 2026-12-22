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

//! Which of its two forms the window takes, from the size it is laid out in.
//!
//! The sizes are logical pixels, so a zoom and a smaller window weigh the same.

use iced::{Padding, Size};

use crate::widgets::{CATEGORY_WIDTH, NAV_WIDTH, PAGE_PADDING, SPACING};

/// The width of the line between the list of places and the page.
const RULE_WIDTH: f32 = 1.0;
/// The space left and right of what a list of the applications page holds, where its bar floats.
pub(crate) const LIST_INSET: f32 = 12.0;
/// What the tick box of a row takes in front of the name.
const TICK_BOX_WIDTH: f32 = 24.0;
/// The room for the longest word of a shipped name, which is 167 pixels wide.
const LONGEST_WORD_WIDTH: f32 = 169.0;
/// The height the window needs around the list of applications when a profile is chosen.
const AROUND_LIST_HEIGHT: f32 = 320.0;
/// The height of two rows of that list.
const TWO_ROWS_HEIGHT: f32 = 160.0;

/// The narrowest window that holds the list of categories beside the applications.
pub const AMPLE_WIDTH: f32 = NAV_WIDTH
    + RULE_WIDTH
    + 2.0 * PAGE_PADDING
    + CATEGORY_WIDTH
    + SPACING
    + 2.0 * LIST_INSET
    + TICK_BOX_WIDTH
    + LONGEST_WORD_WIDTH;
/// The lowest window that keeps the list of applications readable under what is above it.
pub const AMPLE_HEIGHT: f32 = AROUND_LIST_HEIGHT + TWO_ROWS_HEIGHT;

/// The width of the list of places in a tight window.
const TIGHT_PLACES_WIDTH: f32 = 166.0;
/// The space around the list of places in a tight window, but for its right side.
const TIGHT_PLACES_PADDING: f32 = 8.0;
/// The space right of the list of places in a tight window, where its bar floats.
const TIGHT_PLACES_PADDING_RIGHT: f32 = 12.0;
/// The space around a page in a tight window.
const TIGHT_PAGE_PADDING: f32 = 8.0;
/// The space between the parts of a page in a tight window.
const TIGHT_GAP: f32 = 5.0;

/// The form of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// Everything has its own place.
    Ample,
    /// Too narrow or too low for that: margins are smaller, and the applications page scrolls
    /// what is above its list together with it.
    Tight,
}

impl Room {
    /// The form for a window of this size.
    #[must_use]
    pub fn of(window: Size) -> Self {
        if window.width >= AMPLE_WIDTH && window.height >= AMPLE_HEIGHT {
            Self::Ample
        } else {
            Self::Tight
        }
    }

    /// The width of the list of places.
    #[must_use]
    pub const fn places_width(self) -> f32 {
        match self {
            Self::Ample => NAV_WIDTH,
            Self::Tight => TIGHT_PLACES_WIDTH,
        }
    }

    /// The space around the entries of the list of places.
    #[must_use]
    pub fn places_padding(self) -> Padding {
        match self {
            Self::Ample => Padding::new(PAGE_PADDING),
            Self::Tight => Padding {
                top: TIGHT_PLACES_PADDING,
                right: TIGHT_PLACES_PADDING_RIGHT,
                bottom: TIGHT_PLACES_PADDING,
                left: TIGHT_PLACES_PADDING,
            },
        }
    }

    /// The space around a page.
    #[must_use]
    pub const fn page_padding(self) -> f32 {
        match self {
            Self::Ample => PAGE_PADDING,
            Self::Tight => TIGHT_PAGE_PADDING,
        }
    }

    /// The space between the parts of a page.
    #[must_use]
    pub const fn gap(self) -> f32 {
        match self {
            Self::Ample => SPACING,
            Self::Tight => TIGHT_GAP,
        }
    }
}
