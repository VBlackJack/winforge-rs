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

//! The control that holds focus is in view.
//!
//! The toolkit brings nothing into view when focus moves, so the window asks for it after
//! Tab, Shift+Tab, the arrows of the list, a page that opens and a zoom. The simulator cannot
//! run a widget operation, so the tests here build the interface of the window themselves and
//! keep its state from one build to the next. They build it once for each operation asked,
//! where the toolkit's event loop runs all those of one update on one interface. What they see
//! of the result is read by an operation of their own, which shares nothing with the one under
//! test.
//!
//! Each test takes the turn to render first and holds it to its end: `App::update` resets the
//! language of the process, so no other test of this file may run one meanwhile.

mod support;

use std::sync::{Arc, MutexGuard};

use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation};
use iced::keyboard::key::{Named, NativeCode, Physical};
use iced::keyboard::{self, Key, Location, Modifiers};
use iced::mouse::{self, ScrollDelta};
use iced::{Event, Font, Point, Rectangle, Settings, Size, Task, Vector, event, window};
use iced_test::core::clipboard;
use iced_test::core::renderer::Headless;
use iced_test::futures::futures::StreamExt;
use iced_test::futures::futures::executor::block_on;
use iced_test::runtime::user_interface::{Cache, UserInterface};
use iced_test::runtime::{Action, task};
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::ids::ProfileName;
use winforge_engine::profile_store::{ProfileStore, flat_profile};
use winforge_gui::app::{
    APPLICATIONS_LIST, App, EditMode, Message, NAVIGATION_LIST, PLAN_LIST, PREFERENCES_PAGE,
    PREFERENCES_THEME, PROGRESS_LOG, PROGRESS_ROWS, Place, PlanState, SEARCH_FIELD, Work, shortcut,
};
use winforge_gui::i18n::use_language;
use winforge_gui::widgets::{NAV_WIDTH, PAGE_PADDING};
use winforge_gui::worker::RunEvent;

use support::{
    FakeMachine, app_id, app_with, application, catalog_of, config, feed, rendering_turn,
};

/// The smallest window, 760 by 520 logical pixels, seen at the highest zoom.
const ZOOMED_IN: Size = Size::new(380.0, 260.0);

/// The window as it opens, at a scale of one.
const ORDINARY: Size = Size::new(1000.0, 640.0);

/// A window in which three applications and the list of places all fit.
const ROOMY: Size = Size::new(1100.0, 900.0);

/// More presses of Tab than any window of these tests has controls.
const TOO_MANY_PRESSES: usize = 100;

/// How far off a measure may be, in logical pixels.
const SLACK: f32 = 0.5;

const DIM_NOTE: &str =
    "A dimmed entry has nothing to show yet, or cannot be opened while a run is in progress.";

// ---- What the tests see of the window ---------------------------------------------------

/// The part of the window a widget can be seen in, and how far scrolling has moved it.
#[derive(Debug, Clone, Copy)]
struct Frame {
    view: Rectangle,
    shift: Vector,
}

/// Whether `inner` lies whole inside `outer`.
fn holds(outer: Rectangle, inner: Rectangle) -> bool {
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.width <= outer.x + outer.width + SLACK
        && inner.y + inner.height <= outer.y + outer.height + SLACK
}

#[derive(Debug, Clone)]
struct Focused {
    id: Option<Id>,
    /// Where it is on screen, whether or not it can be seen there.
    on_screen: Rectangle,
    /// Whether all of it can be seen.
    whole: bool,
    /// The name of the scrollable around it, when it is in one that has a name.
    held_by: Option<Id>,
}

#[derive(Debug, Clone)]
struct Scrolled {
    id: Option<Id>,
    on_screen: Rectangle,
    offset: f32,
}

#[derive(Debug, Clone)]
struct Written {
    words: String,
    on_screen: Rectangle,
    whole: bool,
}

/// An operation that changes nothing and notes what it walks past.
struct Look {
    window: Frame,
    around: Vec<(Frame, Option<Id>)>,
    opened: Option<(Frame, Option<Id>)>,
    focused: Option<Focused>,
    controls: Vec<Rectangle>,
    scrolls: Vec<Scrolled>,
    texts: Vec<Written>,
}

impl Look {
    fn new(size: Size) -> Self {
        Self {
            window: Frame {
                view: Rectangle::with_size(size),
                shift: Vector::ZERO,
            },
            around: Vec::new(),
            opened: None,
            focused: None,
            controls: Vec::new(),
            scrolls: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn frame(&self) -> Frame {
        self.around.last().map_or(self.window, |(frame, _)| *frame)
    }

    fn focus(&self) -> &Focused {
        self.focused.as_ref().expect("a control holds focus")
    }

    /// Whether the control holding focus shows the words `label`.
    fn focus_reads(&self, label: &str) -> bool {
        self.focused.as_ref().is_some_and(|focused| {
            self.texts.iter().any(|text| {
                text.words == label && focused.on_screen.contains(text.on_screen.center())
            })
        })
    }

    /// Whether `words` are written whole in view in the list of places.
    fn places_show(&self, words: &str) -> bool {
        self.texts
            .iter()
            .any(|text| text.words == words && text.on_screen.x < NAV_WIDTH && text.whole)
    }

    fn scrollable(&self, name: &'static str) -> &Scrolled {
        self.scrolls
            .iter()
            .find(|scrolled| scrolled.id == Some(Id::from(name)))
            .unwrap_or_else(|| panic!("a scrollable called {name:?} is drawn"))
    }

    fn offset(&self, name: &'static str) -> f32 {
        self.scrollable(name).offset
    }

    fn offsets(&self) -> Vec<f32> {
        self.scrolls
            .iter()
            .map(|scrolled| scrolled.offset)
            .collect()
    }

    /// Whether `words` are written whole in view somewhere in the window.
    fn shows(&self, words: &str) -> bool {
        self.texts
            .iter()
            .any(|text| text.words == words && text.whole)
    }

    fn assert_focus_in_view(&self) {
        let focused = self.focus();
        assert!(
            focused.whole,
            "the focused control is whole in view: {focused:?}, scrollables {:?}",
            self.scrolls
        );
    }
}

impl Operation<()> for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        let opened = self.opened.take();
        let entered = opened.is_some();
        self.around.extend(opened);
        operate(self);
        if entered {
            self.around.pop();
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        let outer = self.frame();
        let on_screen = bounds + outer.shift;
        self.scrolls.push(Scrolled {
            id: id.cloned(),
            on_screen,
            offset: translation.y,
        });
        let inner = Frame {
            view: outer.view.intersection(&on_screen).unwrap_or_default(),
            shift: outer.shift - translation,
        };
        self.opened = Some((inner, id.cloned()));
    }

    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        let frame = self.frame();
        let on_screen = bounds + frame.shift;
        self.controls.push(on_screen);
        if state.is_focused() {
            self.focused = Some(Focused {
                id: id.cloned(),
                on_screen,
                whole: holds(frame.view, on_screen),
                held_by: self.around.last().and_then(|(_, name)| name.clone()),
            });
        }
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, words: &str) {
        let frame = self.frame();
        let on_screen = bounds + frame.shift;
        self.texts.push(Written {
            words: words.to_owned(),
            on_screen,
            whole: holds(frame.view, on_screen),
        });
    }
}

// ---- The window, driven as the toolkit drives it ----------------------------------------

fn key_press(named: Named, modifiers: Modifiers) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

/// The interface of a window of one size, with the state its widgets keep.
struct Screen {
    // Declared before the turn, so that the renderer is dropped before it is given back.
    renderer: iced::Renderer,
    cache: Cache,
    size: Size,
    _turn: MutexGuard<'static, ()>,
}

impl Screen {
    fn new(size: Size) -> Self {
        let turn = rendering_turn();
        let settings = Settings::default();
        let backend = std::env::var("ICED_TEST_BACKEND").ok();
        let renderer = block_on(<iced::Renderer as Headless>::new(
            Font::with_name("Fira Sans"),
            settings.default_text_size,
            backend.as_deref(),
        ))
        .expect("a headless renderer");
        Self {
            renderer,
            cache: Cache::default(),
            size,
            _turn: turn,
        }
    }

    /// Builds the window of `app` and runs `operation` on it, with what it chains.
    fn operate(&mut self, app: &App, operation: &mut dyn Operation<()>) {
        use_language("en");
        let mut ui = UserInterface::build(
            app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        ui.operate(&self.renderer, operation);
        let mut outcome = operation.finish();
        while let Outcome::Chain(mut next) = outcome {
            ui.operate(&self.renderer, next.as_mut());
            outcome = next.finish();
        }
        self.cache = ui.into_cache();
    }

    /// Runs the widget operations of `task`, in the order it gives them.
    fn perform(&mut self, app: &App, task: Task<Message>) {
        let Some(mut stream) = task::into_stream(task) else {
            return;
        };
        while let Some(action) = block_on(stream.next()) {
            let Action::Widget(mut operation) = action else {
                panic!("the window asked for more than a widget operation");
            };
            self.operate(app, operation.as_mut());
        }
    }

    fn look(&mut self, app: &App) -> Look {
        let mut look = Look::new(self.size);
        self.operate(app, &mut look);
        look
    }

    /// Gives `events` to the widgets with the pointer at `cursor`, then hands what they publish
    /// to the window, as the toolkit does.
    fn events(&mut self, app: &mut App, cursor: mouse::Cursor, events: &[Event]) -> Look {
        use_language("en");
        let mut messages = Vec::new();
        let mut ui = UserInterface::build(
            app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let _ = ui.update(
            events,
            cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        self.cache = ui.into_cache();
        for message in messages {
            let task = app.update(message);
            self.perform(app, task);
        }
        self.look(app)
    }

    /// Turns the wheel over `at`, moving the view down by `down` pixels, or up when negative.
    fn wheel(&mut self, app: &mut App, at: Point, down: f32) -> Look {
        let turn = Event::Mouse(mouse::Event::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -down },
        });
        self.events(app, mouse::Cursor::Available(at), &[turn])
    }

    fn send(&mut self, app: &mut App, message: Message) -> Look {
        let task = app.update(message);
        self.perform(app, task);
        self.look(app)
    }

    /// A key press, turned into a message by the window's own shortcut function.
    fn press(&mut self, app: &mut App, named: Named, modifiers: Modifiers) -> Look {
        let press = key_press(named, modifiers);
        let message = shortcut(press, event::Status::Ignored, window::Id::unique())
            .expect("a key of the window");
        self.send(app, message)
    }

    /// Escape as the toolkit delivers it: to the widgets first, where a text field that holds
    /// focus drops it and takes the event, and then to the window, which hears it all the same.
    fn escape(&mut self, app: &mut App) -> Look {
        let press = key_press(Named::Escape, Modifiers::empty());
        let look = self.events(
            app,
            mouse::Cursor::Unavailable,
            std::slice::from_ref(&press),
        );
        assert!(look.focused.is_none(), "the field dropped its focus");
        let message = shortcut(press, event::Status::Captured, window::Id::unique())
            .expect("a key of the window");
        self.send(app, message)
    }

    fn tab(&mut self, app: &mut App) -> Look {
        self.press(app, Named::Tab, Modifiers::empty())
    }

    fn shift_tab(&mut self, app: &mut App) -> Look {
        self.press(app, Named::Tab, Modifiers::SHIFT)
    }

    /// Presses Tab, or Shift+Tab, until `until` says the window is the one looked for.
    fn walk(
        &mut self,
        app: &mut App,
        modifiers: Modifiers,
        mut until: impl FnMut(&Look) -> bool,
    ) -> Look {
        for _ in 0..TOO_MANY_PRESSES {
            let look = self.press(app, Named::Tab, modifiers);
            if until(&look) {
                return look;
            }
        }
        panic!("{TOO_MANY_PRESSES} presses of Tab did not get there");
    }
}

// ---- The windows ------------------------------------------------------------------------

/// A catalog of `count` applications that need nothing from one another.
fn many_applications(count: usize) -> Catalog {
    catalog_of(
        (0..count)
            .map(|index| {
                application(
                    &format!("app{index:03}"),
                    &format!("App {index:03}"),
                    "utility",
                    50,
                )
            })
            .collect(),
    )
}

/// A window on the applications, of which there are `count`, none ticked.
fn on_applications(count: usize, dir: &TempDir, work: Work) -> App {
    app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(count),
        dir.path(),
        None,
        work,
    ))
}

/// A window on the plan of installing `count` applications.
fn on_a_plan_of(count: usize, dir: &TempDir, work: Work) -> App {
    let mut app = on_applications(count, dir, work);
    let mut messages: Vec<Message> = (0..count)
        .map(|index| Message::Toggled(app_id(&format!("app{index:03}")), true))
        .collect();
    messages.push(Message::ReviewPlan);
    feed(&mut app, messages);
    assert_eq!(app.place(), Place::Plan);
    assert!(
        matches!(app.plan(), PlanState::Ready(plan) if plan.operations.len() == count),
        "the plan is built: {:?}",
        app.plan()
    );
    app
}

// ---- The list of places -----------------------------------------------------------------

#[test]
fn tab_reaches_the_preferences_in_the_list_of_places_at_the_largest_zoom_and_shows_them_whole() {
    let mut screen = Screen::new(ZOOMED_IN);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(3, &dir, Work::Inline);

    let look = screen.walk(&mut app, Modifiers::empty(), |look| {
        look.assert_focus_in_view();
        look.focus_reads("Preferences")
    });
    assert!(look.offset(NAVIGATION_LIST) > 0.0, "the list had to move");
    assert!(
        look.places_show(DIM_NOTE),
        "the note under the last entry is in view with it: {:?}",
        look.texts
    );
}

#[test]
fn shift_tab_back_to_the_first_place_shows_the_heading_of_the_list_again() {
    let mut screen = Screen::new(ZOOMED_IN);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(3, &dir, Work::Inline);

    let look = screen.walk(&mut app, Modifiers::empty(), |look| {
        look.focus_reads("Preferences")
    });
    assert!(
        !look.places_show("WinForge"),
        "the heading is scrolled away"
    );

    let look = screen.walk(&mut app, Modifiers::SHIFT, |look| {
        look.assert_focus_in_view();
        look.focus_reads("Applications")
    });
    assert!(look.places_show("WinForge"), "{:?}", look.texts);
    assert!(look.offset(NAVIGATION_LIST).abs() < SLACK);
}

#[test]
fn the_entries_of_the_list_of_places_keep_their_bounds_whether_or_not_it_scrolls() {
    for size in [ROOMY, ZOOMED_IN] {
        let mut screen = Screen::new(size);
        let dir = TempDir::new().unwrap();
        let app = on_applications(3, &dir, Work::Inline);

        let look = screen.look(&app);
        assert!((look.scrollable(NAVIGATION_LIST).on_screen.width - NAV_WIDTH).abs() < SLACK);
        let entries: Vec<&Rectangle> = look
            .controls
            .iter()
            .filter(|control| control.x < NAV_WIDTH)
            .collect();
        assert_eq!(
            entries.len(),
            3,
            "the places that can be opened: {entries:?}"
        );
        for entry in entries {
            assert!((entry.x - PAGE_PADDING).abs() < SLACK, "{entry:?}");
            let width = NAV_WIDTH - 2.0 * PAGE_PADDING;
            assert!((entry.width - width).abs() < SLACK, "{entry:?}");
        }
    }
}

// ---- The pages --------------------------------------------------------------------------

#[test]
fn tab_and_shift_tab_through_many_applications_keep_every_focused_control_whole_in_view() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    let mut furthest: f32 = 0.0;
    screen.walk(&mut app, Modifiers::empty(), |look| {
        furthest = furthest.max(look.offset(APPLICATIONS_LIST));
        if look.focused.is_some() {
            look.assert_focus_in_view();
        }
        look.focused.is_none()
    });
    assert!(furthest > 0.0, "the list really scrolled");

    let look = screen.walk(&mut app, Modifiers::SHIFT, |look| {
        if look.focused.is_some() {
            look.assert_focus_in_view();
        }
        look.focused.is_none()
    });
    assert!(
        look.offset(APPLICATIONS_LIST).abs() < SLACK,
        "back at the top"
    );
}

#[test]
fn tab_onto_the_buttons_of_a_long_plan_does_not_move_its_list() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_a_plan_of(60, &dir, Work::Inline);

    let read = screen.press(&mut app, Named::End, Modifiers::empty());
    let at = read.offset(PLAN_LIST);
    assert!(at > 0.0, "a reading key scrolled the plan");

    let mut reached = Vec::new();
    screen.walk(&mut app, Modifiers::empty(), |look| {
        assert!(
            (look.offset(PLAN_LIST) - at).abs() < SLACK,
            "the list stays at {at}: {:?}",
            look.focused
        );
        for label in ["Back to applications", "Install 60 applications"] {
            if look.focus_reads(label) {
                look.assert_focus_in_view();
                reached.push(label);
            }
        }
        look.focused.is_none()
    });
    assert_eq!(
        reached.len(),
        2,
        "both buttons were walked onto: {reached:?}"
    );
}

#[test]
fn focus_on_the_log_pane_does_not_move_the_rows_of_the_run() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_a_plan_of(40, &dir, Work::Manual);
    feed(&mut app, [Message::StartRun]);
    assert_eq!(app.place(), Place::Progress);
    feed(&mut app, [Message::Run(RunEvent::Started { total: 40 })]);
    screen.send(&mut app, Message::LogToggled);

    let read = screen.press(&mut app, Named::End, Modifiers::empty());
    let at = read.offset(PROGRESS_ROWS);
    assert!(at > 0.0, "a reading key scrolled the rows");

    screen.walk(&mut app, Modifiers::empty(), |look| {
        assert!(
            (look.offset(PROGRESS_ROWS) - at).abs() < SLACK,
            "the rows stay at {at}: {:?}",
            look.focused
        );
        let pane = look.scrollable(PROGRESS_LOG).on_screen.center();
        look.focused
            .as_ref()
            .is_some_and(|focused| focused.on_screen.contains(pane))
    });
}

#[test]
fn tab_past_the_last_control_leaves_nothing_focused_and_moves_nothing() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(12, &dir, Work::Inline);

    // With nothing focused, Shift+Tab goes to the last control: the last row of the list.
    let last = screen.shift_tab(&mut app);
    last.assert_focus_in_view();
    assert!(last.offset(APPLICATIONS_LIST) > 0.0, "the list moved to it");

    let past = screen.tab(&mut app);
    assert!(past.focused.is_none(), "{:?}", past.focused);
    assert_eq!(past.offsets(), last.offsets());
}

#[test]
fn walking_every_control_of_a_window_where_all_fits_moves_no_scrollable() {
    let mut screen = Screen::new(ROOMY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(3, &dir, Work::Inline);

    screen.walk(&mut app, Modifiers::empty(), |look| {
        assert!(look.scrolls.len() >= 3, "places, categories and rows");
        look.focused.is_none()
    });

    // A scrollable whose content fits reports no offset whatever it holds: the window is made
    // small, where an offset left behind by the walk would show.
    screen.size = ZOOMED_IN;
    let look = screen.look(&app);
    assert!(
        look.offsets().iter().all(|offset| offset.abs() < SLACK),
        "{:?}",
        look.scrolls
    );
}

#[test]
fn the_preferences_open_on_the_theme_in_view_and_tab_keeps_each_choice_whole_in_view() {
    let mut screen = Screen::new(ZOOMED_IN);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(3, &dir, Work::Inline);

    screen.send(&mut app, Message::Navigate(Place::Preferences));
    // Read to the end of the page, then ask for the page again: it opens on the theme.
    let read = screen.press(&mut app, Named::End, Modifiers::empty());
    assert!(!read.focus().whole, "the theme is scrolled away");

    let mut look = screen.send(&mut app, Message::Navigate(Place::Preferences));
    assert_eq!(look.focus().id, Some(Id::from(PREFERENCES_THEME)));

    let mut choices = 0;
    let mut furthest: f32 = 0.0;
    while look
        .focused
        .as_ref()
        .is_some_and(|focused| focused.held_by == Some(Id::from(PREFERENCES_PAGE)))
    {
        look.assert_focus_in_view();
        furthest = furthest.max(look.offset(PREFERENCES_PAGE));
        choices += 1;
        assert!(choices < TOO_MANY_PRESSES);
        look = screen.tab(&mut app);
    }
    assert!(choices > 1, "the themes and the languages: {choices}");
    assert!(furthest > 0.0, "the page had to move for the last of them");
}

// ---- The rows of the list ---------------------------------------------------------------

/// The words written under the row of the application at `index`, last.
fn under_row(index: usize) -> String {
    format!("The App {index:03} application")
}

/// The index of the row whose tick box holds focus.
fn focused_row(look: &Look, count: usize) -> Option<usize> {
    (0..count).find(|index| look.focus_reads(&format!("App {index:03}")))
}

#[test]
fn what_is_written_under_the_focused_tick_box_is_in_view_going_down_and_going_up() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    for modifiers in [Modifiers::empty(), Modifiers::SHIFT] {
        let mut rows = 0;
        screen.walk(&mut app, modifiers, |look| {
            if let Some(index) = focused_row(look, 30) {
                rows += 1;
                let words = under_row(index);
                assert!(look.shows(&words), "{words:?} is in view");
            }
            look.focused.is_none()
        });
        assert_eq!(rows, 30);
    }
}

/// The catalog of [`many_applications`] with every third description far longer.
fn uneven_applications(count: usize) -> Catalog {
    catalog_of(
        (0..count)
            .map(|index| {
                let mut entry = application(
                    &format!("app{index:03}"),
                    &format!("App {index:03}"),
                    "utility",
                    50,
                );
                if index % 3 == 2 {
                    entry.description = long_description(index);
                }
                entry
            })
            .collect(),
    )
}

fn long_description(index: usize) -> String {
    format!("{} {index}", "words to read ".repeat(60))
}

/// The arrows are sent to the widgets, since it is the focused row that takes them.
#[test]
fn down_and_up_through_rows_of_uneven_height_keep_the_focused_row_in_view() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        uneven_applications(20),
        dir.path(),
        None,
        Work::Inline,
    ));
    screen.walk(&mut app, Modifiers::empty(), |look| {
        focused_row(look, 20) == Some(0)
    });

    let down = (1..20).map(|index| (Named::ArrowDown, index));
    let up = (0..19).rev().map(|index| (Named::ArrowUp, index));
    for (named, index) in down.chain(up) {
        let press = key_press(named, Modifiers::empty());
        let look = screen.events(&mut app, mouse::Cursor::Unavailable, &[press]);
        assert_eq!(focused_row(&look, 20), Some(index));
        look.assert_focus_in_view();
        let words = if index % 3 == 2 {
            long_description(index)
        } else {
            under_row(index)
        };
        assert!(
            look.shows(&words),
            "row {index} is in view to its last line"
        );
    }
}

#[test]
fn a_click_on_a_tick_box_that_is_partly_in_view_scrolls_nothing() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    let look = screen.look(&app);
    let list = look.scrollable(APPLICATIONS_LIST).on_screen;
    let bottom = list.y + list.height;
    let below = *look
        .controls
        .iter()
        .find(|control| control.x >= list.x && control.y >= bottom)
        .expect("a row under the view");
    // Half of it comes into view.
    let down = below.center_y() - bottom;
    let turned = screen.wheel(&mut app, list.center(), down);
    let half = *turned
        .controls
        .iter()
        .find(|control| control.x >= list.x && control.y + control.height > bottom)
        .expect("a row across the edge of the view");
    assert!(half.y < bottom, "{half:?} is partly in view");

    let at = Point::new(half.x + 5.0, f32::midpoint(half.y, bottom));
    let click = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let clicked = screen.events(&mut app, mouse::Cursor::Available(at), &click);
    assert!(!clicked.focus().whole, "{:?}", clicked.focus());
    assert_eq!(app.selection().len(), 1, "the click ticked it");
    assert_eq!(clicked.offsets(), turned.offsets());
}

// ---- A zoom step ------------------------------------------------------------------------

/// Carries out a zoom step on a window whose real size is that of [`ORDINARY`], and returns
/// the window as laid out at the new scale, before and after what the step asked for.
fn zoom(screen: &mut Screen, app: &mut App, step: Message) -> (Look, Look) {
    let task = app.update(step);
    screen.size = Size::new(ORDINARY.width / app.scale(), ORDINARY.height / app.scale());
    let before = screen.look(app);
    screen.perform(app, task);
    (before, screen.look(app))
}

#[test]
fn a_zoom_step_that_leaves_the_focused_control_out_of_view_brings_it_back() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    // The first row the list has to move for sits at the bottom of the view.
    screen.walk(&mut app, Modifiers::empty(), |look| {
        look.offset(APPLICATIONS_LIST) > 0.0
    });
    for _ in 0..2 {
        let (before, after) = zoom(&mut screen, &mut app, Message::ZoomIn);
        assert!(!before.focus().whole, "zooming in cut the row");
        after.assert_focus_in_view();
    }

    // Back to one from a smaller scale shrinks the view as well.
    zoom(&mut screen, &mut app, Message::ZoomReset);
    zoom(&mut screen, &mut app, Message::ZoomOut);
    let (_, small) = zoom(&mut screen, &mut app, Message::ZoomOut);
    let at = small.offset(APPLICATIONS_LIST);
    screen.walk(&mut app, Modifiers::empty(), |look| {
        look.offset(APPLICATIONS_LIST) > at
    });
    let (before, after) = zoom(&mut screen, &mut app, Message::ZoomReset);
    assert!(!before.focus().whole, "the reset cut the row");
    after.assert_focus_in_view();
}

#[test]
fn a_zoom_does_not_go_back_to_a_row_that_was_left_far_behind() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    screen.walk(&mut app, Modifiers::empty(), |look| {
        focused_row(look, 30) == Some(0)
    });
    let read = screen.press(&mut app, Named::End, Modifiers::empty());
    assert!(!read.focus().whole, "the row was left behind");

    let (before, after) = zoom(&mut screen, &mut app, Message::ZoomIn);
    assert!(!after.focus().whole);
    assert_eq!(after.offsets(), before.offsets());
}

#[test]
fn only_a_zoom_that_changes_the_scale_brings_back_a_row_just_out_of_view() {
    let mut screen = Screen::new(ORDINARY);
    let dir = TempDir::new().unwrap();
    let mut app = on_applications(30, &dir, Work::Inline);

    let look = screen.walk(&mut app, Modifiers::empty(), |look| {
        look.offset(APPLICATIONS_LIST) > 300.0
    });
    let list = look.scrollable(APPLICATIONS_LIST).on_screen;
    let turned = screen.wheel(&mut app, list.center(), -200.0);
    assert!(!turned.focus().whole, "the row is just under the view");

    // The window is at one hundred percent already.
    let same = screen.send(&mut app, Message::ZoomReset);
    assert_eq!(same.offsets(), turned.offsets());

    // Zooming out makes the view taller, and still not tall enough to reach the row.
    let (before, after) = zoom(&mut screen, &mut app, Message::ZoomOut);
    assert!(!before.focus().whole);
    after.assert_focus_in_view();
}

// ---- The end of an edit of a profile ----------------------------------------------------

/// Enter pressed where the focus was asked, once an edit of a profile has ended, clears no tick
/// and opens nothing: a second quick press must not undo the ticks made by hand.
#[test]
fn enter_right_after_an_edit_of_a_profile_ends_keeps_the_ticks_and_opens_nothing() {
    let mut screen = Screen::new(ROOMY);
    let dir = TempDir::new().unwrap();
    let profile = flat_profile(
        ProfileName::new("mine").unwrap(),
        "Mine".to_owned(),
        &[app_id("app000")],
    );
    ProfileStore::new(dir.path().join("profiles"))
        .create(&profile, &|_| None)
        .unwrap();
    let mut app = on_applications(3, &dir, Work::Inline);
    let index = app
        .profiles()
        .iter()
        .position(|profile| profile.name.as_str() == "mine")
        .expect("the saved profile is on offer");
    screen.send(&mut app, Message::ProfileChosen(Some(index)));
    screen.send(&mut app, Message::Toggled(app_id("app001"), true));
    screen.send(&mut app, Message::Toggled(app_id("app002"), true));
    let ticked = app.selection().clone();
    assert_eq!(ticked.len(), 3);

    let mode = EditMode::SaveAs;
    screen.send(&mut app, Message::ProfileEditOpen { index, mode });
    assert!(app.profile_edit().is_some(), "the form is open");
    for press in ["first", "second"] {
        let look = screen.escape(&mut app);
        assert!(app.profile_edit().is_none(), "{press} Escape");
        assert_eq!(
            look.focus().id,
            Some(Id::from(SEARCH_FIELD)),
            "{press} Escape"
        );
        assert_eq!(
            app.selection(),
            &ticked,
            "{press} Escape: the ticks are intact"
        );
    }

    for (mode, end) in [
        (EditMode::SaveAs, Message::ProfileEditCancel),
        (EditMode::ConfirmDelete, Message::ProfileDeleteConfirmed),
    ] {
        screen.send(&mut app, Message::ProfileEditOpen { index, mode });
        assert!(app.profile_edit().is_some(), "{mode:?} is open");
        let look = screen.send(&mut app, end);
        assert!(app.profile_edit().is_none(), "{mode:?} has ended");
        assert_eq!(look.focus().id, Some(Id::from(SEARCH_FIELD)), "{mode:?}");

        let enter = key_press(Named::Enter, Modifiers::empty());
        let look = screen.events(&mut app, mouse::Cursor::Unavailable, &[enter]);
        assert_eq!(app.selection(), &ticked, "{mode:?}: the ticks are intact");
        assert!(app.profile_edit().is_none(), "{mode:?}: nothing opened");
        assert_eq!(app.place(), Place::Applications, "{mode:?}");
        assert_eq!(look.focus().id, Some(Id::from(SEARCH_FIELD)), "{mode:?}");
    }
    assert!(app.chosen_profile().is_none(), "the profile was deleted");
}
