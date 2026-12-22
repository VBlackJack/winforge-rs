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

//! A wrapper that makes any control reachable from the keyboard, with a visible focus ring.
//!
//! In `iced` 0.14 only the text input and the text editor take part in keyboard focus: a
//! button, a checkbox and a pick list are not reachable with Tab and show no focus. The
//! specification asks for every control to be operable from the keyboard with a visible focus
//! ring, so [`Focusable`] supplies what the toolkit does not.
//!
//! It wraps a control and adds three things. It registers with the toolkit's focus operations,
//! so Tab and Shift+Tab (sent as [`iced::widget::operation::focus_next`] by the window) pass
//! through it in tree order. While it holds focus it draws a two pixel ring around the control,
//! just inside its edge where that edge is a thick one of its own (see [`ring_geometry`]), a
//! shape and not only a colour. And while it holds focus Space and Enter publish its
//! activation message, and the arrow keys publish its navigation messages, so a long list can
//! be walked with the arrows instead of with a hundred presses of Tab.
//!
//! A key held down does not press the control again and again: the repeats of Space and Enter
//! are not activations, so that the press that opened a page cannot go on pressing the button
//! focus lands on.
//!
//! The wrapped control keeps handling the mouse as it always did: a click still reaches it, and
//! also gives the wrapper focus.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::operation::Focusable as FocusableState;
use iced::advanced::widget::{self, Operation, Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, overlay};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::{
    Background, Border, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector,
    mouse,
};

use crate::widgets::CURRENT_EDGE_WIDTH;

/// How thick the focus ring is, in logical pixels.
pub const RING_WIDTH: f32 = 2.0;

/// How round the corners of a control are, and so of the ring drawn inside it.
///
/// The ring is drawn inside the bounds of the control it surrounds, so its outer edge is the
/// edge of the control, except on the current choice (see [`ring_geometry`]): when the two
/// radii differ, the ring cuts a corner the control does not have, or leaves a sliver of the
/// control outside it. A button, a box and the ring share this one value, which the ring of the
/// current choice reduces by its inset, and it is the one the toolkit's own bordered box
/// already draws.
pub const CONTROL_RADIUS: f32 = 5.0;

/// What a [`Focusable`] is drawn over, which decides the colour of its ring.
///
/// The ring is a border inside the control's own bounds (see [`ring_geometry`]), so it sits on
/// whatever fills those bounds. [`Focusable`] cannot read that fill from inside the toolkit: the
/// wrapped control draws itself, and the wrapper is only told the theme. The caller says which of
/// the theme's surfaces the control uses, and the ring takes the text colour `iced` computed to be
/// readable on that surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Surface {
    /// The window or a box on it: a checkbox, a button with no fill of its own, and a button
    /// drawn disabled, whose fill is half transparent: what lies under its ring is a blend of
    /// the button's colour and the page, and the page's own text is readable on both.
    #[default]
    Page,
    /// The fill of a primary button, at rest and under the pointer.
    Primary,
    /// The fill of a secondary button, at rest and under the pointer.
    Secondary,
    /// The tinted fill of the button that marks the current choice, at rest and under the
    /// pointer.
    Current,
    /// The fill of a button that destroys something, at rest and under the pointer.
    Danger,
}

/// Wraps `content` so that it takes part in keyboard focus. See the module documentation.
pub fn focusable<'a, Message>(content: impl Into<Element<'a, Message>>) -> Focusable<'a, Message> {
    Focusable {
        content: content.into(),
        id: None,
        surface: Surface::Page,
        on_activate: None,
        on_next: None,
        on_previous: None,
        on_key: None,
    }
}

/// A control that can hold keyboard focus. Built with [`focusable`].
pub struct Focusable<'a, Message> {
    content: Element<'a, Message>,
    id: Option<widget::Id>,
    surface: Surface,
    on_activate: Option<Message>,
    on_next: Option<Message>,
    on_previous: Option<Message>,
    on_key: Option<fn(Named) -> Option<Message>>,
}

impl<Message> Focusable<'_, Message> {
    /// What the control is drawn over, so that the ring is readable on it. The page when this
    /// is not called.
    #[must_use]
    pub const fn surface(mut self, surface: Surface) -> Self {
        self.surface = surface;
        self
    }

    /// The message published when Space or Enter is pressed while this holds focus.
    #[must_use]
    pub fn on_activate(mut self, message: Message) -> Self {
        self.on_activate = Some(message);
        self
    }

    /// The message published when Space or Enter is pressed, when there is one.
    #[must_use]
    pub fn on_activate_maybe(mut self, message: Option<Message>) -> Self {
        self.on_activate = message;
        self
    }

    /// The messages published by the Down and the Up arrow while this holds focus.
    #[must_use]
    pub fn arrows(mut self, next: Message, previous: Message) -> Self {
        self.on_next = Some(next);
        self.on_previous = Some(previous);
        self
    }

    /// What any other named key does while this holds focus, when it does something: the
    /// message to publish, or `None` to leave the key to the rest of the window. For a region
    /// that is read with Page Up, Page Down, Home and End and has no control in it to stop on.
    #[must_use]
    pub const fn keys(mut self, map: fn(Named) -> Option<Message>) -> Self {
        self.on_key = Some(map);
        self
    }

    /// Names this control, so the window can focus it by name.
    #[must_use]
    pub fn id(mut self, id: impl Into<widget::Id>) -> Self {
        self.id = Some(id.into());
        self
    }
}

/// Whether the control holds focus. Kept in the widget tree.
#[derive(Debug, Default)]
struct State {
    focused: bool,
}

impl FocusableState for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Focusable<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(self.id.as_ref(), layout.bounds(), state);
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            let now = cursor.is_over(layout.bounds());
            if now != state.focused {
                state.focused = now;
                shell.request_redraw();
            }
        }

        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        let state = tree.state.downcast_ref::<State>();
        if !state.focused || shell.is_event_captured() {
            return;
        }
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            repeat,
            ..
        }) = event
        else {
            return;
        };
        if modifiers.control() || modifiers.alt() || modifiers.logo() {
            return;
        }
        let message = match key {
            // A key held down repeats, and must not press a button again and again: the press
            // that moved focus here, on a page that has just opened, would otherwise go on
            // pressing the button it landed on.
            Key::Named(Named::Space | Named::Enter) if *repeat => None,
            Key::Named(Named::Space | Named::Enter) => self.on_activate.clone(),
            Key::Named(Named::ArrowDown) if self.on_next.is_some() => self.on_next.clone(),
            Key::Named(Named::ArrowUp) if self.on_previous.is_some() => self.on_previous.clone(),
            Key::Named(named) => self.on_key.and_then(|map| map(*named)),
            _ => None,
        };
        if let Some(message) = message {
            shell.publish(message);
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if tree.state.downcast_ref::<State>().focused {
            use iced::advanced::Renderer as _;
            let (bounds, radius) = ring_geometry(layout.bounds(), self.surface);
            renderer.fill_quad(
                Quad {
                    bounds,
                    border: Border {
                        color: ring_color(theme, self.surface),
                        width: RING_WIDTH,
                        radius: radius.into(),
                    },
                    ..Quad::default()
                },
                Background::Color(Color::TRANSPARENT),
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Focusable<'a, Message>> for Element<'a, Message> {
    fn from(focusable: Focusable<'a, Message>) -> Self {
        Element::new(focusable)
    }
}

/// Where the ring of a control with these `bounds` is drawn, and how round its corners are.
///
/// On its bounds, except on [`Surface::Current`], where it is drawn inside the violet edge of
/// the button, with corners that stay concentric with it. Over that edge the ring would read
/// 2.26 to one against what it replaces in the Dracula theme; inside it, the ring stands on the
/// fill, at 5.50 to one, and both the edge and the ring stay visible.
#[must_use]
pub fn ring_geometry(bounds: Rectangle, surface: Surface) -> (Rectangle, f32) {
    let inset = match surface {
        Surface::Current => CURRENT_EDGE_WIDTH,
        Surface::Page | Surface::Primary | Surface::Secondary | Surface::Danger => 0.0,
    };
    (bounds.shrink(inset), (CONTROL_RADIUS - inset).max(0.0))
}

/// The colour of the ring around a control drawn over `surface`.
///
/// It is the readable text colour of that surface in the theme's extended palette, not the
/// palette's base text: the base text is chosen for the window background and can vanish on a
/// coloured button fill. Of the pairs a surface shows, the one at rest is used; the hovered
/// fill of a button is a shade of it, and the contrast tests of the window pin that the ring
/// reaches 3:1 (WCAG 1.4.11) over every fill, hovered ones included.
#[must_use]
pub fn ring_color(theme: &Theme, surface: Surface) -> Color {
    let palette = theme.extended_palette();
    match surface {
        Surface::Page => palette.background.base.text,
        Surface::Primary => palette.primary.base.text,
        Surface::Secondary => palette.secondary.base.text,
        Surface::Current => crate::widgets::current_fill(theme).text,
        Surface::Danger => palette.danger.base.text,
    }
}
