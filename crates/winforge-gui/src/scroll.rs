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
}
