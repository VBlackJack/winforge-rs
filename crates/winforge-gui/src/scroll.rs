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

//! Reading a long page from the keyboard.
//!
//! The toolkit scrolls a scrollable with the wheel and the bar only, and a scrollable holds
//! no control Tab could stop on. A plan of two hundred operations, or a run of two hundred
//! rows, would be read as far as the first screenful and no further by whoever has no mouse.
//! This module names the keys that read on ([`ScrollKey`]) and builds the operation that
//! carries one of them out on a scrollable named by its id, the way the list of applications
//! is scrolled to keep its focused row in view.

use iced::advanced::widget::operation::Scrollable;
use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset};
use iced::advanced::widget::{Id, Operation};
use iced::keyboard::key::Named;
use iced::{Rectangle, Vector};

/// How far a line step moves the content, in logical pixels: about a row of a list.
pub const LINE_STEP: f32 = 48.0;

/// How much of what is in view a page step moves the content by. Less than the whole view, so
/// that the last line read stays on screen as the first of the next page.
pub const PAGE_SHARE: f32 = 0.9;

/// A key that reads on in a long page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollKey {
    /// The Up arrow: back by one line.
    LineUp,
    /// The Down arrow: on by one line.
    LineDown,
    /// Page Up: back by a page.
    PageUp,
    /// Page Down: on by a page.
    PageDown,
    /// Home: the beginning.
    Start,
    /// End: the end.
    End,
}

impl ScrollKey {
    /// The scroll a named key stands for, if it stands for one.
    #[must_use]
    pub const fn of(key: Named) -> Option<Self> {
        match key {
            Named::ArrowUp => Some(Self::LineUp),
            Named::ArrowDown => Some(Self::LineDown),
            Named::PageUp => Some(Self::PageUp),
            Named::PageDown => Some(Self::PageDown),
            Named::Home => Some(Self::Start),
            Named::End => Some(Self::End),
            _ => None,
        }
    }

    /// Whether this is one of the keys that move by a page or to an end, which no control
    /// of the window uses for anything else. The arrows are the other keys: a row that holds
    /// focus takes them to move to its neighbour.
    #[must_use]
    pub const fn is_large(self) -> bool {
        !matches!(self, Self::LineUp | Self::LineDown)
    }
}

/// How near the end of the content still counts as being at the end, in logical pixels. A
/// scrollable reports fractional offsets, and a line that arrives while the pane is being
/// drawn must not read as the person having moved away.
pub const END_TOLERANCE: f32 = 2.0;

/// What a scrollable showed the last time it said so: where its view starts, how tall the view
/// is, and how tall everything it holds is, all in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    /// Where the view starts in the content.
    pub offset: f32,
    /// How tall the view is.
    pub view: f32,
    /// How tall the content is.
    pub content: f32,
}

impl Seen {
    /// Whether the view reaches the end of the content.
    #[must_use]
    pub fn is_at_end(self) -> bool {
        self.offset + self.view >= self.content - END_TOLERANCE
    }
}

/// Whether a pane that must show its newest line should keep doing so, given what it showed
/// `before` (if it ever said) and what it shows `now`.
///
/// The toolkit tells a scrollable's owner where the view is each time it changes, and not
/// why: a wheel turn, a drag of the bar, a key, the content growing under a view that did not
/// move and a scroll this program asked for all arrive as the same report. So the reason is
/// read from the geometry. A view at the end is following. A view that is not at the end is
/// still following when the previous report was at the end, the content has grown since and
/// the view has not moved: that is a line arriving before the pane caught up, not a person
/// leaving. Anything else is a view somebody moved away from the end, and it is left where it
/// is until it is brought back to the end.
///
/// The limit of this reading: a person who moves the view by less than [`END_TOLERANCE`]
/// pixels, or whose move and a new line land in one report with the view ending at the end
/// again, is read as still following. Neither can be told apart from the toolkit.
#[must_use]
pub fn follows(before: Option<Seen>, now: Seen) -> bool {
    if now.is_at_end() {
        return true;
    }
    before.is_some_and(|before| {
        before.is_at_end()
            && now.content > before.content
            && (now.offset - before.offset).abs() <= END_TOLERANCE
    })
}

/// Where in a scrollable the item at `index` of `count` sits, as the fraction a proportional
/// scroll takes. Items about as tall as one another sit in the content as they sit in the list,
/// and a proportional offset always leaves the item in view.
///
/// Both numbers are held to 65 535, the most a `u16` carries, which converts to `f32` exactly.
/// Above that the clamp makes every index from 65 535 on collapse to the end, so a row in the
/// middle of such a list would be scrolled past instead of into view. That is accepted because
/// no list in this program comes near that length: the catalog holds a few hundred
/// applications and a plan a few hundred operations.
#[must_use]
pub fn fraction_of(index: usize, count: usize) -> f32 {
    let index = u16::try_from(index).unwrap_or(u16::MAX);
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    if count < 2 {
        return 0.0;
    }
    f32::from(index.min(count - 1)) / f32::from(count - 1)
}

/// The operation that moves the scrollable called `target` to `fraction` of its way, from its
/// start (0.0) to its end (1.0). It does nothing when no scrollable of that name is on screen.
#[must_use]
pub fn snap_to<T>(target: &'static str, fraction: f32) -> impl Operation<T> {
    SnapTo { target, fraction }
}

struct SnapTo {
    target: &'static str,
    fraction: f32,
}

impl<T> Operation<T> for SnapTo {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::from(self.target)) {
            state.snap_to(RelativeOffset {
                x: None,
                y: Some(self.fraction.clamp(0.0, 1.0)),
            });
        }
    }
}

/// The operation that carries `key` out on the scrollable called `target`. It does nothing
/// when no scrollable of that name is on screen.
#[must_use]
pub fn operation<T>(target: &'static str, key: ScrollKey) -> impl Operation<T> {
    Scroll { target, key }
}

struct Scroll {
    target: &'static str,
    key: ScrollKey,
}

impl Scroll {
    /// Moves the scrollable that shows `view` of `all` as the key says.
    fn apply(&self, state: &mut dyn Scrollable, view: Rectangle, all: Rectangle) {
        let page = view.height * PAGE_SHARE;
        let by = |y: f32, state: &mut dyn Scrollable| {
            state.scroll_by(AbsoluteOffset { x: 0.0, y }, view, all);
        };
        match self.key {
            ScrollKey::LineUp => by(-LINE_STEP, state),
            ScrollKey::LineDown => by(LINE_STEP, state),
            ScrollKey::PageUp => by(-page, state),
            ScrollKey::PageDown => by(page, state),
            ScrollKey::Start => state.snap_to(RelativeOffset {
                x: None,
                y: Some(0.0),
            }),
            ScrollKey::End => state.snap_to(RelativeOffset {
                x: None,
                y: Some(1.0),
            }),
        }
    }
}

impl<T> Operation<T> for Scroll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::from(self.target)) {
            self.apply(state, bounds, content_bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Point, Size};

    /// A scrollable stand-in that clamps as the toolkit's does.
    struct Fake {
        offset: f32,
        view: f32,
        content: f32,
    }

    impl Fake {
        fn furthest(&self) -> f32 {
            (self.content - self.view).max(0.0)
        }
    }

    impl Scrollable for Fake {
        fn snap_to(&mut self, offset: RelativeOffset<Option<f32>>) {
            if let Some(y) = offset.y {
                self.offset = self.furthest() * y.clamp(0.0, 1.0);
            }
        }

        fn scroll_to(&mut self, offset: AbsoluteOffset<Option<f32>>) {
            if let Some(y) = offset.y {
                self.offset = y.clamp(0.0, self.furthest());
            }
        }

        fn scroll_by(&mut self, offset: AbsoluteOffset, _view: Rectangle, _all: Rectangle) {
            self.offset = (self.offset + offset.y).clamp(0.0, self.furthest());
        }
    }

    /// Runs `key` on a scrollable named `named` showing 300 of 10 000 pixels, starting at
    /// `from`, as the window would, and returns where it ended.
    fn run(target: &'static str, named: &'static str, key: ScrollKey, from: f32) -> f32 {
        let mut state = Fake {
            offset: from,
            view: 300.0,
            content: 10_000.0,
        };
        let view = Rectangle::new(Point::ORIGIN, Size::new(500.0, 300.0));
        let all = Rectangle::new(Point::ORIGIN, Size::new(500.0, 10_000.0));
        let mut operation = Scroll { target, key };
        Operation::<()>::scrollable(
            &mut operation,
            Some(&Id::from(named)),
            view,
            all,
            Vector::new(0.0, from),
            &mut state,
        );
        state.offset
    }

    #[test]
    fn end_goes_to_the_last_pixel_and_home_back_to_the_first() {
        assert!((run("list", "list", ScrollKey::End, 0.0) - 9_700.0).abs() < f32::EPSILON);
        assert!(run("list", "list", ScrollKey::Start, 4_000.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_page_is_a_little_less_than_what_is_in_view_and_a_line_is_one_step() {
        let page = run("list", "list", ScrollKey::PageDown, 1_000.0) - 1_000.0;
        assert!(page > 0.0 && page < 300.0, "moved by {page}");
        let back = 1_000.0 - run("list", "list", ScrollKey::PageUp, 1_000.0);
        assert!((page - back).abs() < f32::EPSILON);
        let line = run("list", "list", ScrollKey::LineDown, 1_000.0) - 1_000.0;
        assert!((line - LINE_STEP).abs() < f32::EPSILON);
    }

    #[test]
    fn no_key_moves_past_either_end() {
        assert!(run("list", "list", ScrollKey::PageUp, 10.0).abs() < f32::EPSILON);
        assert!(run("list", "list", ScrollKey::LineUp, 0.0).abs() < f32::EPSILON);
        let last = run("list", "list", ScrollKey::End, 0.0);
        assert!((run("list", "list", ScrollKey::PageDown, last) - last).abs() < f32::EPSILON);
    }

    #[test]
    fn a_scrollable_of_another_name_is_left_where_it_was() {
        assert!((run("list", "other", ScrollKey::End, 123.0) - 123.0).abs() < f32::EPSILON);
    }

    #[test]
    fn the_arrows_are_the_only_small_keys() {
        for key in [Named::PageUp, Named::PageDown, Named::Home, Named::End] {
            assert!(ScrollKey::of(key).is_some_and(ScrollKey::is_large));
        }
        for key in [Named::ArrowUp, Named::ArrowDown] {
            assert!(ScrollKey::of(key).is_some_and(|key| !key.is_large()));
        }
        assert!(ScrollKey::of(Named::Enter).is_none());
    }

    #[test]
    fn a_view_at_the_end_follows_and_a_view_moved_away_from_it_does_not() {
        let at_end = Seen {
            offset: 700.0,
            view: 300.0,
            content: 1_000.0,
        };
        let away = Seen {
            offset: 100.0,
            ..at_end
        };
        assert!(follows(None, at_end));
        assert!(!follows(Some(at_end), away));
        assert!(!follows(Some(away), away));
        assert!(
            follows(Some(away), at_end),
            "back at the end it follows again"
        );
    }

    #[test]
    fn content_growing_under_a_view_that_did_not_move_is_not_a_person_leaving() {
        let before = Seen {
            offset: 700.0,
            view: 300.0,
            content: 1_000.0,
        };
        let grown = Seen {
            content: 1_048.0,
            ..before
        };
        assert!(follows(Some(before), grown));
        // The same growth after the person had already left is not a reason to come back.
        let away = Seen {
            offset: 100.0,
            ..before
        };
        let away_grown = Seen {
            offset: 100.0,
            content: 1_048.0,
            ..before
        };
        assert!(!follows(Some(away), away_grown));
    }

    #[test]
    fn an_item_sits_in_the_scroll_where_it_sits_in_the_list() {
        assert!(fraction_of(0, 1).abs() < f32::EPSILON);
        assert!(fraction_of(0, 5).abs() < f32::EPSILON);
        assert!((fraction_of(4, 5) - 1.0).abs() < f32::EPSILON);
        assert!((fraction_of(2, 5) - 0.5).abs() < f32::EPSILON);
        assert!(
            (fraction_of(9, 5) - 1.0).abs() < f32::EPSILON,
            "past the end stops at it"
        );
        assert!(
            (fraction_of(100_000, 200_000) - 1.0).abs() < f32::EPSILON,
            "past the clamp every index collapses to the end, even the middle of the list"
        );
    }

    #[test]
    fn snapping_goes_to_a_fraction_of_the_way_on_the_named_scrollable_only() {
        let at = |target: &'static str, named: &'static str, fraction: f32| {
            let mut state = Fake {
                offset: 0.0,
                view: 300.0,
                content: 10_000.0,
            };
            let view = Rectangle::new(Point::ORIGIN, Size::new(500.0, 300.0));
            let all = Rectangle::new(Point::ORIGIN, Size::new(500.0, 10_000.0));
            let mut operation = SnapTo { target, fraction };
            Operation::<()>::scrollable(
                &mut operation,
                Some(&Id::from(named)),
                view,
                all,
                Vector::new(0.0, 0.0),
                &mut state,
            );
            state.offset
        };
        assert!((at("rows", "rows", 0.5) - 4_850.0).abs() < 0.01);
        assert!((at("rows", "rows", 7.0) - 9_700.0).abs() < 0.01);
        assert!(at("rows", "log", 0.5).abs() < f32::EPSILON);
    }
}
