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

//! The window driven as the toolkit drives it: its interface built by hand, with the state its
//! widgets keep from one build to the next, and read back by an operation of the tests' own.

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
use winforge_gui::app::{App, Message, Work, shortcut};
use winforge_gui::i18n::use_language;
use winforge_gui::room::Room;
use winforge_gui::widgets::CURRENT_MARK;

use super::{FakeMachine, app_with, application, catalog_of, config, rendering_turn};

/// More presses of Tab than any window of these tests has controls.
pub const TOO_MANY_PRESSES: usize = 100;

/// How far off a measure may be, in logical pixels.
pub const SLACK: f32 = 0.5;

// ---- What the tests see of the window ---------------------------------------------------

/// The part of the window a widget can be seen in, and how far scrolling has moved it.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub view: Rectangle,
    pub shift: Vector,
}

/// Whether `inner` lies whole inside `outer`.
pub fn holds(outer: Rectangle, inner: Rectangle) -> bool {
    inner.x >= outer.x - SLACK
        && inner.y >= outer.y - SLACK
        && inner.x + inner.width <= outer.x + outer.width + SLACK
        && inner.y + inner.height <= outer.y + outer.height + SLACK
}

#[derive(Debug, Clone)]
pub struct Focused {
    pub id: Option<Id>,
    /// Where it is on screen, whether or not it can be seen there.
    pub on_screen: Rectangle,
    /// Whether all of it can be seen.
    pub whole: bool,
    /// The name of the scrollable around it, when it is in one that has a name.
    pub held_by: Option<Id>,
}

#[derive(Debug, Clone)]
pub struct Scrolled {
    pub id: Option<Id>,
    pub on_screen: Rectangle,
    pub offset: f32,
}

#[derive(Debug, Clone)]
pub struct Written {
    pub words: String,
    pub on_screen: Rectangle,
    pub whole: bool,
    /// The name of the scrollable around it, when it is in one that has a name.
    pub held_by: Option<Id>,
}

/// An operation that changes nothing and notes what it walks past.
pub struct Look {
    window: Frame,
    around: Vec<(Frame, Option<Id>)>,
    opened: Option<(Frame, Option<Id>)>,
    pub focused: Option<Focused>,
    pub controls: Vec<Rectangle>,
    pub scrolls: Vec<Scrolled>,
    pub texts: Vec<Written>,
    /// The containers that have a name, with where they are on screen.
    containers: Vec<(Id, Rectangle)>,
    /// The controls that have a name, with where they are on screen.
    named: Vec<(Id, Rectangle)>,
}

impl Look {
    pub fn new(size: Size) -> Self {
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
            containers: Vec::new(),
            named: Vec::new(),
        }
    }

    fn frame(&self) -> Frame {
        self.around.last().map_or(self.window, |(frame, _)| *frame)
    }

    pub fn focus(&self) -> &Focused {
        self.focused.as_ref().expect("a control holds focus")
    }

    /// Whether the control holding focus shows the words `label`.
    pub fn focus_reads(&self, label: &str) -> bool {
        self.focused.as_ref().is_some_and(|focused| {
            self.texts.iter().any(|text| {
                text.words == label && focused.on_screen.contains(text.on_screen.center())
            })
        })
    }

    /// The width of the list of places of the form the window is drawn in.
    pub fn places_width(&self) -> f32 {
        Room::of(self.window.view.size()).places_width()
    }

    /// Where the container called `name` is on screen.
    pub fn container_called(&self, name: &'static str) -> Rectangle {
        self.containers
            .iter()
            .find(|(id, _)| *id == Id::from(name))
            .map_or_else(
                || panic!("a container called {name:?} is drawn"),
                |(_, bounds)| *bounds,
            )
    }

    /// Where the control called `name` is on screen.
    pub fn control_called(&self, name: &str) -> Rectangle {
        let wanted = Id::from(name.to_owned());
        self.named.iter().find(|(id, _)| *id == wanted).map_or_else(
            || panic!("a control called {name:?} is drawn"),
            |(_, bounds)| *bounds,
        )
    }

    /// Where the smallest control that holds the words `label` is.
    pub fn control_around(&self, label: &str) -> Rectangle {
        let words = self.written(label).on_screen.center();
        self.controls
            .iter()
            .filter(|control| control.contains(words))
            .min_by(|first, second| {
                (first.width * first.height).total_cmp(&(second.width * second.height))
            })
            .copied()
            .unwrap_or_else(|| panic!("{label:?} sits in a control"))
    }

    /// The first text that reads exactly `words`, in view or not.
    pub fn written(&self, words: &str) -> &Written {
        self.texts
            .iter()
            .find(|text| text.words == words)
            .unwrap_or_else(|| panic!("{words:?} is drawn, among {:?}", self.texts))
    }

    /// Whether `words` are drawn anywhere, in view or not.
    pub fn draws(&self, words: &str) -> bool {
        self.texts.iter().any(|text| text.words == words)
    }

    /// The words seen in the control that holds focus, without the mark of a current choice.
    /// What is scrolled out of view behind the control is not read.
    pub fn focus_label(&self) -> Option<&str> {
        let focused = self.focused.as_ref()?;
        self.texts
            .iter()
            .find(|text| {
                text.whole
                    && text.words != CURRENT_MARK.to_string()
                    && focused.on_screen.contains(text.on_screen.center())
            })
            .map(|text| text.words.as_str())
    }

    /// Whether the control called `name` holds focus.
    pub fn focus_is(&self, name: &'static str) -> bool {
        self.focused
            .as_ref()
            .is_some_and(|focused| focused.id == Some(Id::from(name)))
    }

    /// Whether `words` are written whole in view in the list of places.
    pub fn places_show(&self, words: &str) -> bool {
        self.texts
            .iter()
            .any(|text| text.words == words && text.on_screen.x < self.places_width() && text.whole)
    }

    pub fn scrollable(&self, name: &'static str) -> &Scrolled {
        self.scrolls
            .iter()
            .find(|scrolled| scrolled.id == Some(Id::from(name)))
            .unwrap_or_else(|| panic!("a scrollable called {name:?} is drawn"))
    }

    pub fn offset(&self, name: &'static str) -> f32 {
        self.scrollable(name).offset
    }

    pub fn offsets(&self) -> Vec<f32> {
        self.scrolls
            .iter()
            .map(|scrolled| scrolled.offset)
            .collect()
    }

    /// Whether `words` are written whole in view somewhere in the window.
    pub fn shows(&self, words: &str) -> bool {
        self.texts
            .iter()
            .any(|text| text.words == words && text.whole)
    }

    pub fn assert_focus_in_view(&self) {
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

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if let Some(id) = id {
            let on_screen = bounds + self.frame().shift;
            self.containers.push((id.clone(), on_screen));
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
        if let Some(id) = id {
            self.named.push((id.clone(), on_screen));
        }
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
            held_by: self.around.last().and_then(|(_, name)| name.clone()),
        });
    }
}

// ---- The window, driven as the toolkit drives it ----------------------------------------

pub fn key_press(named: Named, modifiers: Modifiers) -> Event {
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
pub struct Screen {
    // Declared before the turn, so that the renderer is dropped before it is given back.
    renderer: iced::Renderer,
    cache: Cache,
    pub size: Size,
    /// The language the window is drawn in.
    pub language: &'static str,
    _turn: MutexGuard<'static, ()>,
}

impl Screen {
    pub fn new(size: Size) -> Self {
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
            language: "en",
            _turn: turn,
        }
    }

    /// Builds the window of `app` and runs `operation` on it, with what it chains.
    pub fn operate(&mut self, app: &App, operation: &mut dyn Operation<()>) {
        use_language(self.language);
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
    pub fn perform(&mut self, app: &App, task: Task<Message>) {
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

    pub fn look(&mut self, app: &App) -> Look {
        let mut look = Look::new(self.size);
        self.operate(app, &mut look);
        look
    }

    /// Gives `events` to the widgets with the pointer at `cursor`, then hands what they publish
    /// to the window, as the toolkit does.
    pub fn events(&mut self, app: &mut App, cursor: mouse::Cursor, events: &[Event]) -> Look {
        use_language(self.language);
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
    pub fn wheel(&mut self, app: &mut App, at: Point, down: f32) -> Look {
        let turn = Event::Mouse(mouse::Event::WheelScrolled {
            delta: ScrollDelta::Pixels { x: 0.0, y: -down },
        });
        self.events(app, mouse::Cursor::Available(at), &[turn])
    }

    pub fn send(&mut self, app: &mut App, message: Message) -> Look {
        let task = app.update(message);
        self.perform(app, task);
        self.look(app)
    }

    /// A key press, turned into a message by the window's own shortcut function.
    pub fn press(&mut self, app: &mut App, named: Named, modifiers: Modifiers) -> Look {
        let press = key_press(named, modifiers);
        let message = shortcut(press, event::Status::Ignored, window::Id::unique())
            .expect("a key of the window");
        self.send(app, message)
    }

    /// Escape as the toolkit delivers it: to the widgets first, where a text field that holds
    /// focus drops it and takes the event, and then to the window, which hears it all the same.
    pub fn escape(&mut self, app: &mut App) -> Look {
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

    pub fn tab(&mut self, app: &mut App) -> Look {
        self.press(app, Named::Tab, Modifiers::empty())
    }

    pub fn shift_tab(&mut self, app: &mut App) -> Look {
        self.press(app, Named::Tab, Modifiers::SHIFT)
    }

    /// Presses Tab, or Shift+Tab, until `until` says the window is the one looked for.
    pub fn walk(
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
pub fn many_applications(count: usize) -> Catalog {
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
pub fn on_applications(count: usize, dir: &TempDir, work: Work) -> App {
    app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(count),
        dir.path(),
        None,
        work,
    ))
}

/// Carries out a zoom step on a window whose real size is `real`, and returns the window as
/// laid out at the new scale, before and after what the step asked for.
pub fn zoom(screen: &mut Screen, app: &mut App, real: Size, step: Message) -> (Look, Look) {
    let task = app.update(step);
    screen.size = Size::new(real.width / app.scale(), real.height / app.scale());
    let before = screen.look(app);
    screen.perform(app, task);
    (before, screen.look(app))
}
