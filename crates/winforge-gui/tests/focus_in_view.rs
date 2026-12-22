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

use std::sync::Arc;

use iced::advanced::widget::Id;
use iced::keyboard::Modifiers;
use iced::keyboard::key::Named;
use iced::{Event, Point, Rectangle, Size, mouse};
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::ids::ProfileName;
use winforge_engine::profile_store::{ProfileStore, flat_profile};
use winforge_gui::app::{
    APPLICATIONS_LIST, App, EditMode, Message, NAVIGATION_LIST, PLAN_LIST, PREFERENCES_PAGE,
    PREFERENCES_THEME, PROGRESS_LOG, PROGRESS_ROWS, Place, PlanState, SEARCH_FIELD, Work,
};
use winforge_gui::widgets::{NAV_WIDTH, PAGE_PADDING};
use winforge_gui::worker::RunEvent;

use support::screen::{Look, SLACK, Screen, TOO_MANY_PRESSES, key_press, on_applications};
use support::{FakeMachine, app_id, app_with, application, catalog_of, config, feed};

/// The smallest window, 760 by 520 logical pixels, seen at the highest zoom.
const ZOOMED_IN: Size = Size::new(380.0, 260.0);

/// The window as it opens, at a scale of one.
const ORDINARY: Size = Size::new(1000.0, 640.0);

/// A window in which three applications and the list of places all fit.
const ROOMY: Size = Size::new(1100.0, 900.0);

/// Too narrow for the ordinary form, and tall enough for the whole list of places.
const NARROW_AND_TALL: Size = Size::new(690.0, 900.0);

const DIM_NOTE: &str =
    "A dimmed entry has nothing to show yet, or cannot be opened while a run is in progress.";

// ---- The windows ------------------------------------------------------------------------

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
    // The window, the width of the list, its padding left and right, and whether it scrolls.
    for (size, width, left, right, scrolls) in [
        (ROOMY, NAV_WIDTH, PAGE_PADDING, PAGE_PADDING, false),
        (ZOOMED_IN, 166.0, 8.0, 12.0, true),
        (NARROW_AND_TALL, 166.0, 8.0, 12.0, false),
    ] {
        let mut screen = Screen::new(size);
        let dir = TempDir::new().unwrap();
        let app = on_applications(3, &dir, Work::Inline);

        let look = screen.look(&app);
        assert!((look.scrollable(NAVIGATION_LIST).on_screen.width - width).abs() < SLACK);
        let entries: Vec<&Rectangle> = look
            .controls
            .iter()
            .filter(|control| control.x < width)
            .collect();
        assert_eq!(
            entries.len(),
            3,
            "the places that can be opened: {entries:?}"
        );
        assert_eq!(
            entries
                .iter()
                .any(|entry| entry.y + entry.height > size.height),
            scrolls,
            "{size:?}: {entries:?}"
        );
        for entry in entries {
            assert!((entry.x - left).abs() < SLACK, "{size:?}: {entry:?}");
            let expected = width - left - right;
            assert!(
                (entry.width - expected).abs() < SLACK,
                "{size:?}: {entry:?}"
            );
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

/// The catalog of `screen::many_applications` with every third description far longer.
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

/// A zoom step on a window whose real size is that of [`ORDINARY`].
fn zoom(screen: &mut Screen, app: &mut App, step: Message) -> (Look, Look) {
    support::screen::zoom(screen, app, ORDINARY, step)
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
