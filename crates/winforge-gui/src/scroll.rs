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

//! Reading a long page from the keyboard, and keeping the focused control in view.
//!
//! The toolkit scrolls a scrollable with the wheel and the bar only. A plan of two hundred
//! operations, or a run of two hundred rows, has no control to walk through in most of what it
//! holds, and would be read as far as the first screenful and no further by whoever has no
//! mouse. This module names the keys that read on ([`ScrollKey`]) and builds the operation that
//! carries one of them out on a scrollable named by its id.
//!
//! The toolkit brings nothing into view when focus moves either, so a key can put focus on a
//! control that is scrolled away. [`reveal_focused`] is the operation that follows a move of
//! focus, and [`reveal_focused_nearby`] the one that follows a zoom, or [`reveal_or_focus`]
//! where a zoom can take the focused control away. [`start_at`] shows a named part of a list.

use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, RelativeOffset};
use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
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

/// How far outside the view a control may reach and still count as whole in it, and how small
/// a move is not worth making, in logical pixels: a scrollable rounds where it starts to a
/// whole pixel.
pub const REVEAL_SLACK: f32 = 0.5;

/// A control inside what a scrollable holds, and what surrounds it there.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    /// Where the control starts, from the start of the content.
    top: f32,
    /// How tall the control is.
    height: f32,
    /// Where the control that follows it in the scrollable starts, when one does.
    next: Option<f32>,
    /// Whether no control of the scrollable comes before it.
    first: bool,
}

impl Held {
    /// Where what is shown with the control ends in a scrollable showing `seen`: the top of the
    /// next control, or the end of the content when none follows.
    fn under(self, seen: Seen) -> f32 {
        self.next
            .unwrap_or(seen.content)
            .max(self.top + self.height)
    }

    /// Whether the view of `seen`, started at `offset`, holds all from the top of the control
    /// to `end`.
    fn whole_at(self, seen: Seen, offset: f32, end: f32) -> bool {
        self.top >= offset - REVEAL_SLACK && end <= offset + seen.view + REVEAL_SLACK
    }

    /// Whether the control and what is under it can be seen whole at once.
    fn fits(self, seen: Seen) -> bool {
        self.under(seen) - self.top <= seen.view + REVEAL_SLACK
    }

    /// Whether they are whole in view as `seen` stands.
    fn is_shown(self, seen: Seen) -> bool {
        self.fits(seen) && self.whole_at(seen, seen.offset, self.under(seen))
    }
}

/// Where a scrollable showing `seen` is to start so that `control` is in view, or `None` when
/// it is to stay where it is.
///
/// What is shown is the control and what is written under it, down to the top of the control
/// that follows it, or to the end of the content for the last one. The move is the smallest one
/// that shows all of that, and none is made when it is in view already. When it is taller than
/// the view, the view starts at the top of the control, which shows as much as there is room
/// for.
///
/// The one exception is the first control of the scrollable: it takes it to its very start when
/// the control itself is whole there, even if it was already in view, since what is written
/// above it has no control to stop on and would otherwise stay out of view.
fn revealing_offset(seen: Seen, control: Held) -> Option<f32> {
    let furthest = (seen.content - seen.view).max(0.0);
    let bottom = control.top + control.height;
    let to_start = control.first && control.whole_at(seen, 0.0, bottom);
    if !to_start && control.is_shown(seen) {
        return None;
    }
    // Whole pixels, rounded away from the control, so that the rounding of the toolkit does not
    // cut a sliver of it off.
    let at_top = control.top.floor();
    let target = if to_start {
        0.0
    } else if !control.fits(seen) || control.top < seen.offset {
        at_top
    } else {
        // Never past the top of the control, or the next look would move back to it.
        (control.under(seen) - seen.view).ceil().min(at_top)
    };
    let target = target.clamp(0.0, furthest);
    ((target - seen.offset).abs() > REVEAL_SLACK).then_some(target)
}

/// The move a reveal of that `reach` makes, if it makes one. A reveal that is not the answer to
/// a move of focus leaves alone a control that is in view, the first one included.
fn reveal_move(reach: Reach, seen: Seen, control: Held) -> Option<f32> {
    if matches!(reach, Reach::OneView) && control.is_shown(seen) {
        return None;
    }
    revealing_offset(seen, control).filter(|offset| reach.allows(offset - seen.offset, seen.view))
}

/// How far a reveal may move a scrollable.
#[derive(Debug, Clone, Copy, Default)]
enum Reach {
    /// As far as it takes.
    #[default]
    Any,
    /// No further than the height of its view.
    OneView,
}

impl Reach {
    fn allows(self, distance: f32, view: f32) -> bool {
        match self {
            Self::Any => true,
            Self::OneView => distance.abs() <= view,
        }
    }
}

/// The operation that brings the focused control into view in the nearest scrollable that
/// holds it, moving it vertically and as little as [`revealing_offset`] says. It does nothing
/// when nothing holds focus, or when the control that does is in no scrollable.
///
/// It walks the window twice. A scrollable hands out its state before what it holds is
/// visited, so the first walk finds the focused control and the scrollable around it, and the
/// second one scrolls.
#[must_use]
pub fn reveal_focused<T: Send + 'static>() -> impl Operation<T> {
    Find::default()
}

/// [`reveal_focused`] for a change of what fits and not of focus: it brings the focused control
/// back only when that takes a move of one view height at most. A click gives focus, so a
/// control left far behind with the wheel is not where the person is reading any more.
#[must_use]
pub fn reveal_focused_nearby<T: Send + 'static>() -> impl Operation<T> {
    Find {
        reach: Reach::OneView,
        ..Find::default()
    }
}

/// [`reveal_focused_nearby`] for a change that may have taken the focused control away: when
/// no control of the window holds focus any more, `target` is given it and brought into view
/// as [`reveal_focused`] does.
#[must_use]
pub fn reveal_or_focus<T: Send + 'static>(target: &'static str) -> impl Operation<T> {
    Find {
        reach: Reach::OneView,
        fallback: Some(target),
        ..Find::default()
    }
}

/// Focuses the control called `target` alone, then brings it into view.
struct FocusNamed {
    target: &'static str,
}

impl<T: Send + 'static> Operation<T> for FocusNamed {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
        if id == Some(&Id::from(self.target)) {
            state.focus();
        } else {
            state.unfocus();
        }
    }

    fn finish(&self) -> Outcome<T> {
        Outcome::Chain(Box::new(Find::default()))
    }
}

/// The operation that scrolls the scrollable called `list` so that the container called `part`
/// inside it starts at the top of its view. When either is not drawn, or `part` is not inside
/// `list`, nothing moves.
///
/// It walks the window twice, as [`reveal_focused`] does: a scrollable hands out its state
/// before what it holds is visited.
#[must_use]
pub fn start_at<T: Send + 'static>(list: &'static str, part: &'static str) -> impl Operation<T> {
    Locate {
        list,
        part,
        opened: None,
        origin: None,
        top: None,
    }
}

/// The first walk of [`start_at`].
struct Locate {
    list: &'static str,
    part: &'static str,
    /// Where the content of the list starts, once the list was just met, for the traversal
    /// that goes into it.
    opened: Option<f32>,
    /// The same, while what is visited is inside the list.
    origin: Option<f32>,
    /// Where the part starts, from the start of that content.
    top: Option<f32>,
}

impl<T: Send + 'static> Operation<T> for Locate {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let outer = self.origin;
        self.origin = self.opened.take().or(outer);
        operate(self);
        self.origin = outer;
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if let Some(origin) = self.origin
            && id == Some(&Id::from(self.part))
        {
            self.top = Some(bounds.y - origin);
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.opened = (id == Some(&Id::from(self.list))).then_some(content_bounds.y);
    }

    fn finish(&self) -> Outcome<T> {
        match self.top {
            Some(offset) => Outcome::Chain(Box::new(StartAt {
                list: self.list,
                offset,
            })),
            None => Outcome::None,
        }
    }
}

/// The second walk of [`start_at`].
struct StartAt {
    list: &'static str,
    offset: f32,
}

impl<T> Operation<T> for StartAt {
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
        if id == Some(&Id::from(self.list)) {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.offset),
            });
        }
    }
}

/// What the first walk records about one scrollable.
struct Holder {
    /// What it shows.
    seen: Seen,
    /// Where its content starts, in the coordinates its controls are reported in, which do not
    /// move when it is scrolled.
    origin: f32,
    /// How many controls it holds, itself and not through a scrollable inside it.
    controls: usize,
}

/// The focused control, as the first walk met it.
struct Found {
    /// Which scrollable holds it, by the order of the walk.
    holder: usize,
    /// Its rank among the controls of that scrollable.
    rank: usize,
    /// Where it starts, from the start of the content.
    top: f32,
    /// How tall it is.
    height: f32,
    /// Where the next control of the same scrollable starts, when one does.
    next: Option<f32>,
}

/// The first walk. Scrollables are told apart by the order the walk meets them in, since not
/// all of them have a name and the order is the same in the second walk.
#[derive(Default)]
struct Find {
    holders: Vec<Holder>,
    /// The scrollables around what is being visited, the nearest last.
    around: Vec<usize>,
    /// A scrollable just met, whose content the next traversal visits.
    opened: Option<usize>,
    focused: Option<Found>,
    /// Whether any control holds focus, in a scrollable or not.
    holding: bool,
    /// The control to focus when none does.
    fallback: Option<&'static str>,
    reach: Reach,
}

impl<T: Send + 'static> Operation<T> for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        // A scrollable asks for the traversal of its content right after it reported itself,
        // so a scrollable just met is the one this traversal goes into.
        let opened = self.opened.take();
        if let Some(holder) = opened {
            self.around.push(holder);
        }
        operate(self);
        if opened.is_some() {
            self.around.pop();
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.opened = Some(self.holders.len());
        self.holders.push(Holder {
            seen: Seen {
                offset: translation.y,
                view: bounds.height,
                content: content_bounds.height,
            },
            origin: content_bounds.y,
            controls: 0,
        });
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        self.holding |= state.is_focused();
        let Some(&holder) = self.around.last() else {
            return;
        };
        let Some(around) = self.holders.get_mut(holder) else {
            return;
        };
        let top = bounds.y - around.origin;
        if let Some(found) = &mut self.focused
            && found.holder == holder
            && found.rank + 1 == around.controls
        {
            found.next = Some(top);
        }
        if state.is_focused() {
            self.focused = Some(Found {
                holder,
                rank: around.controls,
                top,
                height: bounds.height,
                next: None,
            });
        }
        around.controls += 1;
    }

    fn finish(&self) -> Outcome<T> {
        if !self.holding
            && let Some(target) = self.fallback
        {
            return Outcome::Chain(Box::new(FocusNamed { target }));
        }
        let Some(found) = &self.focused else {
            return Outcome::None;
        };
        let Some(around) = self.holders.get(found.holder) else {
            return Outcome::None;
        };
        let control = Held {
            top: found.top,
            height: found.height,
            next: found.next,
            first: found.rank == 0,
        };
        match reveal_move(self.reach, around.seen, control) {
            Some(offset) => Outcome::Chain(Box::new(MoveNth {
                holder: found.holder,
                offset,
                met: 0,
            })),
            None => Outcome::None,
        }
    }
}

/// The second walk: moves the scrollable met at `holder` in the order of the walk.
struct MoveNth {
    holder: usize,
    offset: f32,
    met: usize,
}

impl<T> Operation<T> for MoveNth {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if self.met == self.holder {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(self.offset),
            });
        }
        self.met += 1;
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

    /// A scrollable showing 300 of 1 000 pixels from `offset`.
    fn showing(offset: f32) -> Seen {
        Seen {
            offset,
            view: 300.0,
            content: 1_000.0,
        }
    }

    /// A control with others of the same scrollable before and after it, the next one right
    /// under it.
    fn between(top: f32, height: f32) -> Held {
        Held {
            top,
            height,
            next: Some(top + height),
            first: false,
        }
    }

    /// Whether the move is to `expected`.
    fn moves_to(seen: Seen, control: Held, expected: f32) -> bool {
        revealing_offset(seen, control)
            .is_some_and(|offset| (offset - expected).abs() < f32::EPSILON)
    }

    #[test]
    fn a_control_already_whole_in_view_is_not_moved_to() {
        let inside = between(250.0, 40.0);
        let filling = between(200.0, 300.0);
        assert_eq!(revealing_offset(showing(200.0), inside), None);
        assert_eq!(revealing_offset(showing(200.0), filling), None);
    }

    #[test]
    fn a_control_out_of_view_is_shown_by_the_smallest_move() {
        assert!(moves_to(showing(200.0), between(150.0, 40.0), 150.0));
        assert!(moves_to(showing(200.0), between(480.0, 40.0), 220.0));
        // Fractions are rounded so that the control stays whole once the offset is rounded.
        assert!(moves_to(showing(200.0), between(150.7, 40.0), 150.0));
        assert!(moves_to(showing(200.0), between(480.2, 40.0), 221.0));
    }

    #[test]
    fn a_control_taller_than_the_view_shows_its_top() {
        assert!(moves_to(showing(0.0), between(400.0, 350.0), 400.0));
        let taller = between(400.0, 350.0);
        assert_eq!(revealing_offset(showing(400.0), taller), None);
    }

    #[test]
    fn the_first_and_the_last_control_take_the_scrollable_to_its_ends_when_they_fit_there() {
        let first = Held {
            first: true,
            ..between(60.0, 40.0)
        };
        let last = Held {
            next: None,
            ..between(900.0, 40.0)
        };
        // The control is whole in view already, and still taken to the end: what is past it
        // has nothing to stop on.
        assert!(moves_to(showing(50.0), first, 0.0));
        assert!(moves_to(showing(650.0), last, 700.0));
        // Where the control would not be whole at the end, the smallest move is made instead.
        let far_first = Held {
            first: true,
            ..between(500.0, 40.0)
        };
        assert!(moves_to(showing(0.0), far_first, 240.0));
        let early_last = Held {
            next: None,
            ..between(300.0, 40.0)
        };
        assert!(moves_to(showing(600.0), early_last, 300.0));
    }

    /// A control between two others, with the next one starting at `next`.
    fn followed_by(next: f32, top: f32, height: f32) -> Held {
        Held {
            next: Some(next),
            ..between(top, height)
        }
    }

    #[test]
    fn what_is_written_under_a_control_is_shown_with_it() {
        let row = followed_by(340.0, 270.0, 20.0);
        assert!(moves_to(showing(0.0), row, 40.0));
        assert_eq!(revealing_offset(showing(40.0), row), None);
        // Coming from below, the control is at the top and what is under it follows.
        assert!(moves_to(showing(500.0), row, 270.0));
    }

    #[test]
    fn a_neighbour_on_the_same_line_adds_nothing_to_what_is_shown() {
        let chip = followed_by(280.0, 280.0, 20.0);
        assert_eq!(revealing_offset(showing(0.0), chip), None);
    }

    #[test]
    fn more_under_a_control_than_fits_shows_the_control_at_the_top() {
        let row = followed_by(600.0, 100.0, 20.0);
        assert!(moves_to(showing(0.0), row, 100.0));
        assert_eq!(revealing_offset(showing(100.0), row), None);
    }

    #[test]
    fn a_lone_control_in_content_taller_than_the_view_is_read_as_the_first() {
        let lone = |top: f32| Held {
            first: true,
            next: None,
            ..between(top, 40.0)
        };
        assert!(moves_to(showing(400.0), lone(60.0), 0.0));
        // Not whole at the start: what is under it is shown, down to the end of the content.
        assert!(moves_to(showing(0.0), lone(900.0), 700.0));
    }

    #[test]
    fn the_last_control_is_put_at_the_top_when_what_is_under_it_is_taller_than_the_view() {
        let seen = |offset: f32| Seen {
            offset,
            view: 150.0,
            content: 1_000.0,
        };
        let last = Held {
            next: None,
            ..between(800.0, 21.0)
        };
        assert!(moves_to(seen(0.0), last, 800.0));
        assert_eq!(revealing_offset(seen(800.0), last), None);
    }

    #[test]
    fn a_zoom_leaves_a_first_control_in_view_where_it_is() {
        let first = Held {
            first: true,
            ..between(84.0, 21.0)
        };
        assert_eq!(reveal_move(Reach::OneView, showing(60.0), first), None);
        let by_focus = reveal_move(Reach::Any, showing(60.0), first);
        assert!(by_focus.is_some_and(|offset| offset.abs() < f32::EPSILON));
    }

    /// A control stand-in that holds focus or does not.
    struct Control(bool);

    impl Focusable for Control {
        fn is_focused(&self) -> bool {
            self.0
        }

        fn focus(&mut self) {
            self.0 = true;
        }

        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    /// Reports a scrollable 300 tall holding 1 000 to the walk.
    fn meet_scrollable(walk: &mut dyn Operation<()>) {
        let mut state = Fake {
            offset: 0.0,
            view: 300.0,
            content: 1_000.0,
        };
        let view = Rectangle::new(Point::ORIGIN, Size::new(500.0, 300.0));
        let all = Rectangle::new(Point::ORIGIN, Size::new(500.0, 1_000.0));
        walk.scrollable(None, view, all, Vector::ZERO, &mut state);
    }

    /// Reports a control at `top` to the walk.
    fn meet_control(walk: &mut dyn Operation<()>, top: f32, focused: bool) {
        let bounds = Rectangle::new(Point::new(0.0, top), Size::new(100.0, 20.0));
        walk.focusable(None, bounds, &mut Control(focused));
    }

    #[test]
    fn the_walk_gives_a_control_to_the_nearest_scrollable_around_it() {
        let mut find = Find::default();
        meet_scrollable(&mut find);
        Operation::<()>::traverse(&mut find, &mut |outer| {
            meet_control(outer, 10.0, false);
            meet_scrollable(outer);
            outer.traverse(&mut |inner| meet_control(inner, 50.0, true));
            meet_control(outer, 90.0, false);
        });
        let found = find.focused.expect("a focused control");
        assert_eq!(found.holder, 1);
        assert_eq!(found.rank, 0);
        assert!(
            found.next.is_none(),
            "the next one is in another scrollable"
        );
    }

    #[test]
    fn the_walk_gives_a_control_after_a_scrollable_to_none() {
        let mut find = Find::default();
        Operation::<()>::traverse(&mut find, &mut |root| {
            meet_scrollable(root);
            root.traverse(&mut |inside| meet_control(inside, 10.0, false));
            meet_control(root, 400.0, true);
        });
        assert!(find.focused.is_none());
    }

    #[test]
    fn content_that_fits_is_never_moved() {
        let fits = Seen {
            offset: 0.0,
            view: 300.0,
            content: 200.0,
        };
        for control in [
            between(10.0, 40.0),
            Held {
                first: true,
                ..between(0.0, 40.0)
            },
            Held {
                next: None,
                ..between(160.0, 40.0)
            },
        ] {
            assert_eq!(revealing_offset(fits, control), None, "{control:?}");
        }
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

    /// Where the content of the list of [`start_in`] starts on screen.
    const CONTENT_TOP: f32 = 100.0;

    /// Walks a list holding a part at `inside`, then a part at `outside` it, as far as each
    /// is given, and returns where [`start_at`] leaves a list that was at 400.
    fn start_in(list: &'static str, inside: Option<f32>, outside: Option<f32>) -> f32 {
        let mut state = Fake {
            offset: 400.0,
            view: 300.0,
            content: 1_000.0,
        };
        let view = Rectangle::new(Point::new(0.0, CONTENT_TOP), Size::new(500.0, 300.0));
        let all = Rectangle::new(Point::new(0.0, CONTENT_TOP), Size::new(500.0, 1_000.0));
        let part = |top: f32| Rectangle::new(Point::new(0.0, top), Size::new(500.0, 50.0));
        let id = Id::from(list);
        let mut locate = start_at::<()>("list", "part");
        locate.scrollable(Some(&id), view, all, Vector::ZERO, &mut state);
        locate.traverse(&mut |content| {
            if let Some(top) = inside {
                content.container(Some(&Id::from("part")), part(top));
            }
        });
        if let Some(top) = outside {
            locate.container(Some(&Id::from("part")), part(top));
        }
        if let Outcome::Chain(mut next) = locate.finish() {
            next.scrollable(Some(&id), view, all, Vector::ZERO, &mut state);
        }
        state.offset
    }

    #[test]
    fn a_part_of_a_list_is_put_at_the_top_of_its_view() {
        assert!((start_in("list", Some(CONTENT_TOP + 250.0), None) - 250.0).abs() < f32::EPSILON);
        assert!(start_in("list", Some(CONTENT_TOP), None).abs() < f32::EPSILON);
    }

    #[test]
    fn nothing_moves_without_the_list_and_the_part_inside_it() {
        let top = Some(CONTENT_TOP + 250.0);
        for offset in [
            start_in("list", None, None),
            start_in("list", None, top),
            start_in("other", top, None),
        ] {
            assert!((offset - 400.0).abs() < f32::EPSILON, "moved to {offset}");
        }
    }

    #[test]
    fn with_no_focus_the_named_control_is_given_it_and_then_looked_for() {
        let bounds = Rectangle::new(Point::ORIGIN, Size::new(100.0, 20.0));
        let mut find = reveal_or_focus::<()>("search");
        find.focusable(Some(&Id::from("search")), bounds, &mut Control(false));
        let Outcome::Chain(mut focus) = find.finish() else {
            panic!("nothing holds focus, so something is to be done");
        };
        let mut search = Control(false);
        focus.focusable(Some(&Id::from("search")), bounds, &mut search);
        assert!(search.0);
        let mut other = Control(true);
        focus.focusable(None, bounds, &mut other);
        assert!(!other.0);
        assert!(matches!(focus.finish(), Outcome::Chain(_)));
    }

    #[test]
    fn a_control_that_holds_focus_keeps_it_in_a_scrollable_or_not() {
        let mut outside = Find {
            fallback: Some("search"),
            ..Find::default()
        };
        meet_control(&mut outside, 10.0, true);
        assert!(matches!(Operation::<()>::finish(&outside), Outcome::None));

        let mut inside = reveal_or_focus::<()>("search");
        let mut state = Fake {
            offset: 0.0,
            view: 300.0,
            content: 1_000.0,
        };
        let view = Rectangle::new(Point::ORIGIN, Size::new(500.0, 300.0));
        let all = Rectangle::new(Point::ORIGIN, Size::new(500.0, 1_000.0));
        inside.scrollable(None, view, all, Vector::ZERO, &mut state);
        inside.traverse(&mut |content| meet_control(content, 290.0, true));
        let Outcome::Chain(mut reveal) = inside.finish() else {
            panic!("the control is under the view");
        };
        reveal.scrollable(None, view, all, Vector::ZERO, &mut state);
        assert!(state.offset > 0.0);
    }
}
