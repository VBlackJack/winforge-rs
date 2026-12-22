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

//! Every page can be read and operated from the keyboard, at any size.
//!
//! Three things are held here, one for each way a page used to leave a keyboard user behind:
//! the pages that scroll can be scrolled by keys, a page that opens puts focus on the control
//! it is for and a control that goes inert keeps the focus it held, and no page pushes its own
//! buttons out of the window.
//!
//! The simulator these tests draw with cannot run a widget operation (a scroll, a focus). So
//! what is pinned here is each link a key goes through: the key is turned into a message by the
//! window's own shortcut function, the message asks for a scroll or a focus by a name, and the
//! page drawn carries a widget of that name. The arithmetic of a step is pinned by the unit
//! tests of `scroll`, and `focus_in_view.rs` runs the operations themselves.
//!
//! The language is process-wide and `App::update` resets it, so every test says it wants
//! English after its last message and before it draws.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use iced::advanced::widget::Id;
use iced::keyboard::key::{Code, Named, NativeCode, Physical};
use iced::keyboard::{self, Key, Location, Modifiers};
use iced::{Event, Size, event, window};
use iced_test::selector::{self, Target, is_focused};
use jiff::Timestamp;
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::plan::PlanId;
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};
use winforge_gui::app::{
    AFTERWARDS_LIST, AFTERWARDS_PRIMARY, APPLICATIONS_LIST, App, Message, PLAN_BACK, PLAN_LIST,
    PLAN_START, PREFERENCES_PAGE, PREFERENCES_THEME, PROGRESS_CONTROL, PROGRESS_LOG, PROGRESS_ROWS,
    Place, PlanState, UPDATES_CHECK, UPDATES_PAGE, Work, shortcut,
};
use winforge_gui::i18n::use_language;
use winforge_gui::machine::Machine;
use winforge_gui::scroll::ScrollKey;
use winforge_gui::worker::{EndKind, RunEnd, RunEvent, RunWarning};

use support::{
    Drawn, FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed,
    shows_on_the_page,
};

/// The smallest window, 760 by 520 logical pixels, seen at the highest zoom: the page has
/// half of each, and the list of places and the padding take what is left of the width.
const ZOOMED_IN: Size = Size::new(380.0, 260.0);

/// The six keys that read on, as the window names them.
const READING_KEYS: [(Named, ScrollKey); 6] = [
    (Named::ArrowUp, ScrollKey::LineUp),
    (Named::ArrowDown, ScrollKey::LineDown),
    (Named::PageUp, ScrollKey::PageUp),
    (Named::PageDown, ScrollKey::PageDown),
    (Named::Home, ScrollKey::Start),
    (Named::End, ScrollKey::End),
];

fn key_event(named: Named, modifiers: Modifiers, repeat: bool) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat,
    })
}

/// What the window's own shortcut function makes of a key press that nothing else took.
fn pressed(named: Named) -> Option<Message> {
    shortcut(
        key_event(named, Modifiers::empty(), false),
        event::Status::Ignored,
        window::Id::unique(),
    )
}

/// What the shortcut function makes of a press of the key at `code`, which the keyboard reads
/// as `key` on its own and as `modified_key` once the modifiers apply.
fn chord(key: Key, modified_key: Key, code: Code, modifiers: Modifiers) -> Option<Message> {
    let press = Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key,
        physical_key: Physical::Code(code),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    });
    shortcut(press, event::Status::Ignored, window::Id::unique())
}

/// The key that reads `character`.
fn reads(character: &str) -> Key {
    Key::Character(character.into())
}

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

/// A window on the plan of installing `count` applications, which are all ticked.
fn on_a_plan_of(count: usize, dir: &TempDir, work: Work) -> App {
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(count),
        dir.path(),
        None,
        work,
    ));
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

/// A window on the page of a run that has started and has not ended.
fn on_a_run(dir: &TempDir) -> App {
    let mut app = on_a_plan_of(3, dir, Work::Manual);
    feed(&mut app, [Message::StartRun]);
    assert_eq!(app.place(), Place::Progress);
    app
}

/// A window on the result of a run that ended.
fn on_a_result(dir: &TempDir) -> App {
    let mut app = on_a_plan_of(3, dir, Work::Inline);
    feed(&mut app, [Message::StartRun]);
    assert_eq!(app.place(), Place::Afterwards);
    app
}

/// A run's end holding `warnings`, with nothing done.
fn ended_with(warnings: Vec<RunWarning>) -> RunEnd {
    let moment: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
    RunEnd {
        kind: EndKind::Completed,
        receipt: Receipt {
            format: RECEIPT_FORMAT,
            plan_id: PlanId::from_time(moment),
            started_at: moment,
            finished_at: Some(moment),
            entries: Vec::new(),
        },
        receipt_path: Some(PathBuf::from("receipt.json")),
        remaining: Vec::new(),
        warnings,
    }
}

/// The widget of that name, as the drawn page has it.
fn named(ui: &mut Drawn<'_>, name: &'static str) -> Option<Target> {
    ui.find(selector::id(name)).ok()
}

/// Whether the text `label` is drawn whole inside the window: not clipped by a list, not past
/// the bottom edge.
fn is_in_view(ui: &mut Drawn<'_>, label: &str, window: Size) -> bool {
    let Ok(text) = ui.find(label) else {
        return false;
    };
    let (whole, shown) = (text.bounds(), text.visible_bounds());
    shown.is_some_and(|shown| {
        (shown.height - whole.height).abs() < 0.5
            && shown.y >= 0.0
            && shown.y + shown.height <= window.height + 0.5
            && shown.x >= 0.0
            && shown.x + shown.width <= window.width + 0.5
    })
}

// ---- The zoom is reset from any keyboard, and typing never zooms -------------------------

#[test]
fn ctrl_and_the_zero_of_a_french_top_row_reset_the_zoom_although_it_reads_a_grave() {
    let made = chord(
        reads("\u{e0}"),
        reads("\u{e0}"),
        Code::Digit0,
        Modifiers::COMMAND,
    );
    assert!(matches!(made, Some(Message::ZoomReset)), "{made:?}");
}

#[test]
fn ctrl_shift_and_the_zero_of_a_french_top_row_reset_the_zoom() {
    let made = chord(
        reads("\u{e0}"),
        reads("0"),
        Code::Digit0,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    assert!(matches!(made, Some(Message::ZoomReset)), "{made:?}");
}

#[test]
fn ctrl_and_the_zero_of_the_numeric_pad_reset_the_zoom_although_it_is_named_insert() {
    let made = chord(
        Key::Named(Named::Insert),
        reads("0"),
        Code::Numpad0,
        Modifiers::COMMAND,
    );
    assert!(matches!(made, Some(Message::ZoomReset)), "{made:?}");
}

#[test]
fn ctrl_and_the_pad_zero_without_num_lock_is_ctrl_insert_and_does_nothing() {
    let made = chord(
        Key::Named(Named::Insert),
        Key::Named(Named::Insert),
        Code::Numpad0,
        Modifiers::COMMAND,
    );
    assert!(made.is_none(), "{made:?}");
}

#[test]
fn ctrl_and_the_zero_of_an_american_top_row_still_reset_the_zoom() {
    let made = chord(reads("0"), reads("0"), Code::Digit0, Modifiers::COMMAND);
    assert!(matches!(made, Some(Message::ZoomReset)), "{made:?}");
}

#[test]
fn a_character_that_is_a_shortcut_wins_over_the_place_of_the_key_that_types_it() {
    let made = chord(reads("-"), reads("-"), Code::Digit0, Modifiers::COMMAND);
    assert!(matches!(made, Some(Message::ZoomOut)), "{made:?}");
}

#[test]
fn ctrl_with_alt_types_a_character_and_is_no_shortcut() {
    let typing = Modifiers::COMMAND | Modifiers::ALT;
    for (key, modified_key, code) in [
        ("\u{e0}", "@", Code::Digit0),
        ("0", "0", Code::Digit0),
        ("-", "-", Code::Minus),
        ("=", "=", Code::Equal),
        ("f", "f", Code::KeyF),
    ] {
        let made = chord(reads(key), reads(modified_key), code, typing);
        assert!(made.is_none(), "{key:?}: {made:?}");
    }
}

#[test]
fn the_zero_of_the_top_row_with_no_modifier_is_typing_and_does_nothing() {
    let made = chord(
        reads("\u{e0}"),
        reads("\u{e0}"),
        Code::Digit0,
        Modifiers::empty(),
    );
    assert!(made.is_none(), "{made:?}");
}

// ---- The pages that scroll can be read to their end from the keyboard -------------------

#[test]
fn a_plan_with_far_more_rows_than_fit_is_read_to_its_last_row_with_the_keyboard_alone() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_plan_of(200, &dir, Work::Inline);
    let PlanState::Ready(plan) = app.plan().clone() else {
        panic!("the plan is built");
    };
    let last = plan.operations.last().unwrap();
    let last_row = format!("{}. {} - winget", plan.operations.len(), last.app_name);

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    let Some(Target::Scrollable {
        bounds,
        content_bounds,
        ..
    }) = named(&mut ui, PLAN_LIST)
    else {
        panic!("the plan's list has a name, so that it can be scrolled");
    };
    assert!(
        content_bounds.height > 5.0 * bounds.height,
        "two hundred rows are far more than the window shows: {} in {}",
        content_bounds.height,
        bounds.height
    );
    let row = ui.find(last_row.as_str()).expect("the last row is drawn");
    assert!(
        row.visible_bounds().is_none(),
        "the last row is out of reach before a key is pressed"
    );
    drop(ui);

    // No mouse: the key is turned into a message by the window's own shortcut function, and
    // the message asks for the scroll of the plan's list, by its name.
    let key = pressed(Named::End).expect("End is a key of the window");
    assert!(matches!(key, Message::Scroll(ScrollKey::End)), "{key:?}");
    feed(&mut app, [key]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PLAN_LIST, ScrollKey::End)),
        "End scrolls the list of the plan to its end"
    );

    // The same goes for the page keys, which walk the list a screenful at a time.
    for (named_key, expected) in [
        (Named::PageDown, ScrollKey::PageDown),
        (Named::PageUp, ScrollKey::PageUp),
        (Named::Home, ScrollKey::Start),
    ] {
        feed(&mut app, [pressed(named_key).unwrap()]);
        assert_eq!(app.last_scroll_request(), Some((PLAN_LIST, expected)));
    }
}

#[test]
fn every_page_sends_the_reading_keys_to_its_own_scrollable_and_the_page_draws_one_by_that_name() {
    let dir = TempDir::new().unwrap();

    let mut on_a_plan = on_a_plan_of(3, &dir, Work::Inline);
    let mut on_a_run = on_a_run(&TempDir::new().unwrap());
    let mut on_a_result = on_a_result(&TempDir::new().unwrap());
    let mut on_updates = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(&mut on_updates, [Message::Navigate(Place::Updates)]);
    let mut on_preferences = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(&mut on_preferences, [Message::Navigate(Place::Preferences)]);

    let pages: [(&str, &mut App, &'static str); 5] = [
        ("the plan", &mut on_a_plan, PLAN_LIST),
        ("the run", &mut on_a_run, PROGRESS_ROWS),
        ("the result", &mut on_a_result, AFTERWARDS_LIST),
        ("the updates", &mut on_updates, UPDATES_PAGE),
        ("the preferences", &mut on_preferences, PREFERENCES_PAGE),
    ];
    for (page, app, target) in pages {
        for (named_key, key) in READING_KEYS {
            feed(app, [pressed(named_key).unwrap()]);
            assert_eq!(
                app.last_scroll_request(),
                Some((target, key)),
                "on {page}, {named_key:?}"
            );
        }
        use_language("en");
        let mut ui = draw(app, WINDOW);
        assert!(
            matches!(named(&mut ui, target), Some(Target::Scrollable { .. })),
            "{page} draws a scrollable named {target:?}"
        );
    }
}

#[test]
fn the_list_of_applications_takes_the_page_keys_and_leaves_the_arrows_to_its_rows() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(200),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(&mut app, [pressed(Named::ArrowDown).unwrap()]);
    assert_eq!(
        app.last_scroll_request(),
        None,
        "the arrows move from row to row here, they do not scroll"
    );
    feed(&mut app, [pressed(Named::PageDown).unwrap()]);
    assert_eq!(
        app.last_scroll_request(),
        Some((APPLICATIONS_LIST, ScrollKey::PageDown))
    );
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(matches!(
        named(&mut ui, APPLICATIONS_LIST),
        Some(Target::Scrollable { .. })
    ));
}

#[test]
fn a_plan_that_is_still_being_built_has_no_list_and_asks_for_no_scroll() {
    let dir = TempDir::new().unwrap();
    let mut waiting = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Background,
    ));
    feed(
        &mut waiting,
        [
            Message::Toggled(app_id("app001"), true),
            Message::ReviewPlan,
        ],
    );
    // The planner of a window whose work runs on a thread has not answered yet.
    assert_eq!(waiting.place(), Place::Plan);
    assert!(
        matches!(waiting.plan(), PlanState::Building),
        "{:?}",
        waiting.plan()
    );
    for (named_key, _) in READING_KEYS {
        feed(&mut waiting, [pressed(named_key).unwrap()]);
    }
    assert_eq!(waiting.last_scroll_request(), None);
}

#[test]
fn a_key_that_a_widget_took_or_that_carries_a_modifier_is_not_a_scroll() {
    let id = window::Id::unique();
    let plain = Modifiers::empty();
    assert!(
        shortcut(
            key_event(Named::End, plain, false),
            event::Status::Ignored,
            id
        )
        .is_some(),
        "a free End key reads on"
    );
    assert!(
        shortcut(
            key_event(Named::End, plain, false),
            event::Status::Captured,
            id
        )
        .is_none(),
        "a field that is typed in, or a row that holds focus, keeps the key it took"
    );
    for modifiers in [Modifiers::SHIFT, Modifiers::CTRL, Modifiers::ALT] {
        assert!(
            shortcut(
                key_event(Named::PageDown, modifiers, false),
                event::Status::Ignored,
                id
            )
            .is_none(),
            "{modifiers:?} with a page key is something else"
        );
    }
    assert!(
        pressed(Named::Enter).is_none(),
        "Enter is not a reading key"
    );
}

#[test]
fn the_log_pane_is_reached_with_tab_and_read_with_the_same_keys_while_it_holds_focus() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run(&dir);
    feed(
        &mut app,
        [
            Message::Run(RunEvent::Started { total: 3 }),
            Message::LogToggled,
        ],
    );
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        matches!(
            named(&mut ui, PROGRESS_LOG),
            Some(Target::Scrollable { .. })
        ),
        "the open log is a scrollable with a name"
    );
    assert!(ui.find(is_focused()).is_err());

    // Focus reaches the pane (here by a click on it; Tab reaches it as any control the window
    // wraps in a focus ring), and from then on the keys read the log and nothing else.
    ui.click(selector::id(PROGRESS_LOG))
        .expect("the log is on screen");
    assert!(ui.find(is_focused()).is_ok(), "the log pane holds focus");
    for (named_key, _) in READING_KEYS {
        let _ = ui.tap_key(Key::Named(named_key));
    }
    let messages = ui.into_messages();
    let log_keys: Vec<ScrollKey> = messages
        .iter()
        .filter_map(|message| match message {
            Message::ScrollLog(key) => Some(*key),
            _ => None,
        })
        .collect();
    assert_eq!(
        log_keys,
        READING_KEYS.map(|(_, key)| key),
        "each of the six keys reads the log: {messages:?}"
    );

    // The window asks for the log to be scrolled, and for nothing else.
    feed(&mut app, [Message::ScrollLog(ScrollKey::End)]);
    assert_eq!(
        app.last_scroll_request(),
        Some((PROGRESS_LOG, ScrollKey::End))
    );
}

// ---- Opening a page puts focus where the page is for ------------------------------------

#[test]
fn opening_a_page_focuses_the_control_it_is_for_and_a_control_of_that_name_is_drawn() {
    let dir = TempDir::new().unwrap();

    // Updates: the one button.
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(&mut app, [Message::Navigate(Place::Updates)]);
    assert_eq!(app.last_focus_request(), Some(UPDATES_CHECK));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), UPDATES_CHECK).is_some());

    // Preferences: the theme in force.
    feed(&mut app, [Message::Navigate(Place::Preferences)]);
    assert_eq!(app.last_focus_request(), Some(PREFERENCES_THEME));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), PREFERENCES_THEME).is_some());

    // The plan: the way back, never the button that starts the run.
    let app = on_a_plan_of(3, &TempDir::new().unwrap(), Work::Inline);
    assert_eq!(app.last_focus_request(), Some(PLAN_BACK));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), PLAN_BACK).is_some());

    // The run: the stop button.
    let app = on_a_run(&TempDir::new().unwrap());
    assert_eq!(app.last_focus_request(), Some(PROGRESS_CONTROL));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), PROGRESS_CONTROL).is_some());

    // The result, which a run that ends opens by itself: the first of its buttons.
    let app = on_a_result(&TempDir::new().unwrap());
    assert_eq!(app.last_focus_request(), Some(AFTERWARDS_PRIMARY));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), AFTERWARDS_PRIMARY).is_some());

    // And back to the run from the list of places, once it ended.
    let mut app = app;
    feed(&mut app, [Message::Navigate(Place::Progress)]);
    assert_eq!(app.last_focus_request(), Some(PROGRESS_CONTROL));
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        named(&mut ui, PROGRESS_CONTROL).is_some(),
        "the way to the result is the control of the finished run"
    );
}

#[test]
fn the_plan_page_does_not_put_the_run_under_the_key_that_opened_it() {
    // The person arrives on the plan by pressing Enter on a button, and a second quick press
    // is how a double tap lands. An installation started by it cannot be taken back, while the
    // control that starts it is one Tab away: so the plan opens on the way back, whatever the
    // plan holds, and not on the control it is for. Do not move this to the primary control.
    let dir = TempDir::new().unwrap();
    let app = on_a_plan_of(3, &dir, Work::Inline);
    assert_eq!(app.runnable_operations(), 3, "there is something to start");
    assert_eq!(app.last_focus_request(), Some(PLAN_BACK));
    assert_ne!(app.last_focus_request(), Some(PLAN_START));
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        named(&mut ui, PLAN_START).is_some(),
        "the start button is still on the page, one Tab on"
    );
    ui.click("Back to applications")
        .expect("the way back is drawn");
    let _ = ui.tap_key(Key::Named(Named::Enter));
    let messages = ui.into_messages();
    assert!(
        messages
            .iter()
            .all(|message| matches!(message, Message::Navigate(Place::Applications))),
        "Enter with focus there never starts a run: {messages:?}"
    );
}

#[test]
fn the_reading_keys_still_scroll_the_plan_while_the_way_back_holds_focus() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_plan_of(200, &dir, Work::Inline);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Back to applications")
        .expect("the way back is drawn");
    assert!(ui.find(is_focused()).is_ok(), "the way back holds focus");
    let statuses: Vec<event::Status> = READING_KEYS
        .iter()
        .map(|(named_key, _)| ui.tap_key(Key::Named(*named_key)))
        .collect();
    drop(ui);
    assert!(
        statuses
            .iter()
            .all(|status| *status == event::Status::Ignored),
        "a button does not swallow the reading keys: {statuses:?}"
    );
    // What the window's subscription is then given, and what it makes of it.
    for (named_key, key) in READING_KEYS {
        feed(&mut app, [pressed(named_key).unwrap()]);
        assert_eq!(app.last_scroll_request(), Some((PLAN_LIST, key)));
    }
}

#[test]
fn a_plan_with_nothing_to_start_focuses_the_way_back() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let catalog = many_applications(1);
    // Already installed: the plan holds nothing to do.
    machine.install(catalog.application(&app_id("app000")).unwrap(), "1.0.0");
    let mut app = app_with(config(machine, catalog, dir.path(), None, Work::Inline));
    feed(
        &mut app,
        [
            Message::Toggled(app_id("app000"), true),
            Message::ReviewPlan,
        ],
    );
    assert!(
        matches!(app.plan(), PlanState::Ready(plan) if plan.operations.is_empty()),
        "{:?}",
        app.plan()
    );
    assert_eq!(app.last_focus_request(), Some(PLAN_BACK));
    use_language("en");
    assert!(named(&mut draw(&app, WINDOW), PLAN_BACK).is_some());
}

#[test]
fn the_stop_button_keeps_focus_and_does_nothing_once_the_run_is_stopping() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run(&dir);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Stop after the current installation")
        .expect("the stop button is drawn");
    let _ = ui.tap_key(Key::Named(Named::Enter));
    let pressed_twice = ui.into_messages();
    assert_eq!(
        pressed_twice.len(),
        2,
        "the mouse and then Enter press it: {pressed_twice:?}"
    );
    assert!(
        pressed_twice
            .iter()
            .all(|message| matches!(message, Message::Cancel))
    );

    feed(&mut app, [Message::Cancel]);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        named(&mut ui, PROGRESS_CONTROL).is_some(),
        "the stopping state is still a control of that name, so the tree keeps focus on it"
    );
    ui.click("Stopping after the current installation")
        .expect("the inert control is drawn");
    let focused = ui.find(is_focused()).expect("it can hold focus");
    assert!(
        matches!(&focused, Target::Focusable { id: Some(id), .. } if *id == Id::from(PROGRESS_CONTROL)),
        "{focused:?}"
    );
    for key in [Named::Enter, Named::Space] {
        let _ = ui.tap_key(Key::Named(key));
    }
    assert!(
        ui.into_messages().is_empty(),
        "reachable, and still not something that can be pressed"
    );
}

#[test]
fn the_install_button_keeps_its_place_in_the_tab_order_while_the_tools_are_checked() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Background,
    ));
    feed(
        &mut app,
        [
            Message::Toggled(app_id("app001"), true),
            Message::ReviewPlan,
        ],
    );
    let plan = FakeMachine::new()
        .build_plan(&many_applications(3), &[app_id("app001")])
        .unwrap();
    feed(
        &mut app,
        [Message::PlanBuilt {
            generation: 1,
            result: Ok(plan),
        }],
    );
    // The question runs on a thread of its own: its answer has not been delivered yet.
    let _task = app.update(Message::StartRun);
    assert!(app.is_checking_tools());

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    assert!(
        named(&mut ui, PLAN_START).is_some(),
        "the button is still a control that can hold focus"
    );
    ui.click("Install 1 application")
        .expect("the button is drawn");
    assert!(ui.find(is_focused()).is_ok(), "it holds focus");
    let _ = ui.tap_key(Key::Named(Named::Enter));
    assert!(
        ui.into_messages().is_empty(),
        "and it starts nothing while the tools are checked"
    );
}

#[test]
fn a_key_held_down_does_not_press_the_focused_button_again() {
    let dir = TempDir::new().unwrap();
    let app = on_a_plan_of(3, &dir, Work::Inline);
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Back to applications")
        .expect("the button is drawn");
    let _ = ui.simulate([key_event(Named::Enter, Modifiers::empty(), true)]);
    let _ = ui.simulate([key_event(Named::Enter, Modifiers::empty(), true)]);
    let _ = ui.simulate([key_event(Named::Space, Modifiers::empty(), false)]);
    let messages = ui.into_messages();
    assert_eq!(
        messages.len(),
        2,
        "the click and one real press, and no repeat: {messages:?}"
    );
    assert!(
        messages
            .iter()
            .all(|message| matches!(message, Message::Navigate(Place::Applications)))
    );
}

// ---- No page pushes its own buttons out of the window -----------------------------------

#[test]
fn the_updates_page_keeps_its_only_button_in_view_in_the_smallest_window_zoomed_in() {
    let dir = TempDir::new().unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        many_applications(3),
        dir.path(),
        None,
        Work::Inline,
    ));
    feed(&mut app, [Message::Navigate(Place::Updates)]);
    use_language("en");
    let mut ui = draw(&app, ZOOMED_IN);
    assert!(
        is_in_view(&mut ui, "Check for updates", ZOOMED_IN),
        "the button is on screen, not below four paragraphs"
    );
    let Some(Target::Scrollable {
        bounds,
        content_bounds,
        ..
    }) = named(&mut ui, UPDATES_PAGE)
    else {
        panic!("the explanation scrolls");
    };
    assert!(
        content_bounds.height > bounds.height,
        "the text is longer than the room it has, which is why it scrolls"
    );
}

#[test]
fn a_plan_that_names_thirty_applications_left_out_keeps_both_buttons_in_view() {
    let dir = TempDir::new().unwrap();
    let mut machine = FakeMachine::new();
    // Not elevated: thirty operations that need no administrator permission are named as left
    // for after the elevation prompt, beside one that does.
    machine.elevated = false;
    let catalog = many_applications(31);
    for index in 0..30 {
        machine.user_only(&format!("app{index:03}"));
    }
    let mut app = app_with(config(
        Arc::new(machine),
        catalog,
        dir.path(),
        None,
        Work::Inline,
    ));
    let mut messages: Vec<Message> = (0..31)
        .map(|index| Message::Toggled(app_id(&format!("app{index:03}")), true))
        .collect();
    messages.push(Message::ReviewPlan);
    feed(&mut app, messages);
    assert_eq!(app.left_for_unelevated().len(), 30);

    use_language("en");
    let mut ui = draw(&app, ZOOMED_IN);
    assert!(
        is_in_view(&mut ui, "Install 31 applications", ZOOMED_IN),
        "the primary button is on screen"
    );
    assert!(
        is_in_view(&mut ui, "Back to applications", ZOOMED_IN),
        "and so is the way back"
    );
    assert!(
        shows_on_the_page(&mut ui, "Plan"),
        "the heading is still there to say where this is"
    );
}

#[test]
fn a_result_with_thirty_warnings_keeps_its_buttons_in_view() {
    let dir = TempDir::new().unwrap();
    let mut app = on_a_run(&dir);
    let warnings = (0..30)
        .map(|index| RunWarning::Engine {
            detail: format!("Warning number {index}: the state of this run could not be saved."),
        })
        .collect();
    feed(
        &mut app,
        [Message::Run(RunEvent::Ended(Box::new(ended_with(
            warnings,
        ))))],
    );
    assert_eq!(app.place(), Place::Afterwards);

    use_language("en");
    let mut ui = draw(&app, ZOOMED_IN);
    for label in [
        "Save this selection as a profile",
        "Show the folder",
        "Choose more applications",
    ] {
        assert!(
            is_in_view(&mut ui, label, ZOOMED_IN),
            "{label:?} is on screen under thirty boxes of warnings"
        );
    }
    let Some(Target::Scrollable {
        bounds,
        content_bounds,
        ..
    }) = named(&mut ui, AFTERWARDS_LIST)
    else {
        panic!("the result scrolls");
    };
    assert!(
        content_bounds.height > 5.0 * bounds.height,
        "the warnings are in the list that scrolls, not above it"
    );
}
