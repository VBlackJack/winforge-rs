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

//! The window in its two forms, and above all the applications page where there is little room:
//! what scrolls, what stays in view, and where focus goes when a zoom changes the form.
//!
//! The language is process-wide, so each test takes its turn and holds it to its end.

mod support;

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use iced::advanced::widget::operation::TextInput;
use iced::advanced::widget::{Id, Operation};
use iced::keyboard::key::{Named, NativeCode, Physical};
use iced::keyboard::{self, Key, Location, Modifiers};
use iced::{Event, Point, Rectangle, Size, mouse, touch, window};
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::ids::{Category, ProfileName};
use winforge_core::plan::{OperationKind, PlanId, RESUME_FORMAT, ResumeReason, ResumeState};
use winforge_engine::MissingTool;
use winforge_engine::profile_store::{ProfileStore, flat_profile};
use winforge_engine::receipts::write_resume;
use winforge_gui::app::{
    APPLICATIONS_CATEGORIES, APPLICATIONS_LIST, APPLICATIONS_ROWS, App, CATEGORY_BUTTON, EditMode,
    Message, NAVIGATION_LIST, PROFILE_CANCEL_BUTTON, PROFILE_NAME_FIELD, Place, SEARCH_FIELD, Work,
};
use winforge_gui::launch::Banner;
use winforge_gui::room::{AMPLE_HEIGHT, AMPLE_WIDTH, Room};
use winforge_gui::view_applications::row_id;
use winforge_gui::{MIN_WINDOW_SIZE, WINDOW_SIZE};

use support::screen::{Look, SLACK, Screen, key_press, many_applications, zoom};
use support::{FakeMachine, app_id, app_with, application, catalog_of, config, feed};

/// The smallest window, 760 by 520 logical pixels, seen at the highest zoom.
const ZOOMED_IN: Size = Size::new(380.0, 260.0);

/// The zoom steps of the window, in tenths.
const STEPS: std::ops::RangeInclusive<u8> = 7..=20;

/// The height of one line of 16 pixel text.
const LINE: f32 = 16.0 * 1.3;

/// The room the tick box of a row takes from the width left for a name.
const TICK_BOX: f32 = 24.0;

/// The language is process-wide state: the tests of this file take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- The windows ------------------------------------------------------------------------

/// `real` seen at a zoom of `tenths` tenths.
fn scaled(real: Size, tenths: u8) -> Size {
    let scale = f32::from(tenths) / 10.0;
    Size::new(real.width / scale, real.height / scale)
}

fn window_of(catalog: Catalog, dir: &TempDir, work: Work) -> App {
    app_with(config(
        Arc::new(FakeMachine::new()),
        catalog,
        dir.path(),
        None,
        work,
    ))
}

/// Adds a shipped profile called `everything` that ticks `id`.
fn with_shipped_profile(mut catalog: Catalog, id: &str) -> Catalog {
    catalog.insert_profile(flat_profile(
        ProfileName::new("everything").unwrap(),
        "Ticks one".to_owned(),
        &[app_id(id)],
    ));
    catalog
}

/// Two categories: Gamma the browser, Alpha and Beta the utilities.
fn two_categories() -> Catalog {
    with_shipped_profile(
        catalog_of(vec![
            application("alpha", "Alpha", "utility", 10),
            application("beta", "Beta", "utility", 20),
            application("gamma", "Gamma", "browser", 30),
        ]),
        "alpha",
    )
}

fn save_user(dir: &TempDir, name: &str, applications: &[&str]) {
    let ticked: Vec<_> = applications.iter().map(|id| app_id(id)).collect();
    let profile = flat_profile(ProfileName::new(name).unwrap(), "Mine".to_owned(), &ticked);
    ProfileStore::new(dir.path().join("profiles"))
        .create(&profile, &|_| None)
        .unwrap();
}

/// Saves what an interrupted installation leaves, which the window offers to resume.
fn save_resume(dir: &TempDir) {
    let state = ResumeState {
        format: RESUME_FORMAT,
        kind: OperationKind::Install,
        plan_id: PlanId::from_text("20261203T100000Z"),
        stopped_at: "2026-12-03T10:05:00Z".parse().unwrap(),
        reason: ResumeReason::Interrupted,
        completed: Vec::new(),
        remaining: vec![app_id("alpha")],
    };
    write_resume(&dir.path().join("receipts"), &state).unwrap();
}

fn index_of(app: &App, name: &str) -> usize {
    app.profiles()
        .iter()
        .position(|profile| profile.name.as_str() == name)
        .unwrap_or_else(|| panic!("{name} is on offer"))
}

fn choose(app: &mut App, name: &str) {
    let index = index_of(app, name);
    feed(app, [Message::ProfileChosen(Some(index))]);
}

// ---- What is done and seen --------------------------------------------------------------

/// Tabs until the control holding focus reads `label`.
fn tab_to(screen: &mut Screen, app: &mut App, label: &str) -> Look {
    screen.walk(app, Modifiers::empty(), |look| {
        look.focus_label() == Some(label)
    })
}

fn enter(screen: &mut Screen, app: &mut App) -> Look {
    let press = key_press(Named::Enter, Modifiers::empty());
    screen.events(app, mouse::Cursor::Unavailable, &[press])
}

/// Types `words` into whatever holds focus, one key at a time.
fn type_text(screen: &mut Screen, app: &mut App, words: &str) -> Look {
    let mut look = screen.look(app);
    for character in words.chars() {
        let written = character.to_string();
        let press = Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Character(written.as_str().into()),
            modified_key: Key::Character(written.as_str().into()),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: Some(written.as_str().into()),
            repeat: false,
        });
        look = screen.events(app, mouse::Cursor::Unavailable, &[press]);
    }
    look
}

/// Where the view of the list of applications is.
fn list(look: &Look) -> Rectangle {
    look.scrollable(APPLICATIONS_LIST).on_screen
}

fn in_the_list(held_by: Option<&Id>) -> bool {
    held_by == Some(&Id::from(APPLICATIONS_LIST))
}

/// Asserts that `words` are written whole in view, inside what the list holds.
fn assert_said_in_the_list(look: &Look, words: &str) {
    let written = look.written(words);
    assert!(written.whole, "{words:?} is whole in view: {written:?}");
    assert!(
        in_the_list(written.held_by.as_ref()),
        "{words:?} scrolls with the list: {written:?}"
    );
}

/// Whether two rectangles are the same within the slack of the tests.
fn near(seen: Rectangle, expected: Rectangle) -> bool {
    (seen.x - expected.x).abs() <= SLACK
        && (seen.y - expected.y).abs() <= SLACK
        && (seen.width - expected.width).abs() <= SLACK
        && (seen.height - expected.height).abs() <= SLACK
}

// ---- Which form -------------------------------------------------------------------------

#[test]
fn the_form_is_ample_from_both_limits_up_and_tight_just_under_either() {
    assert!((AMPLE_WIDTH - 700.0).abs() < f32::EPSILON);
    assert!((AMPLE_HEIGHT - 480.0).abs() < f32::EPSILON);
    for (width, height, room) in [
        (700.0, 480.0, Room::Ample),
        (700.5, 480.5, Room::Ample),
        (699.5, 480.0, Room::Tight),
        (700.0, 479.5, Room::Tight),
        (699.5, 900.0, Room::Tight),
        (1900.0, 479.5, Room::Tight),
    ] {
        assert_eq!(
            Room::of(Size::new(width, height)),
            room,
            "{width} by {height}"
        );
    }
}

#[test]
fn the_smallest_window_turns_tight_from_one_step_up_and_the_opening_window_from_four() {
    for (real, last_ample) in [(MIN_WINDOW_SIZE, 10), (WINDOW_SIZE, 13)] {
        for tenths in STEPS {
            let expected = if tenths <= last_ample {
                Room::Ample
            } else {
                Room::Tight
            };
            assert_eq!(
                Room::of(scaled(real, tenths)),
                expected,
                "{real:?} at {tenths} tenths"
            );
        }
    }
}

// ---- The room left, at every zoom -------------------------------------------------------

/// One line: the zoom in tenths, the window, its form, the width left for a name, then the
/// height of the view of the list with no profile chosen and with a shipped one chosen.
type Line = (u8, Size, Room, f32, f32, f32);

const MIN: Size = MIN_WINDOW_SIZE;
const OPEN: Size = WINDOW_SIZE;

#[rustfmt::skip]
const TABLE: [Line; 28] = [
    (7, MIN, Room::Ample, 554.7, 508.7, 438.7),
    (8, MIN, Room::Ample, 419.0, 415.8, 345.8),
    (9, MIN, Room::Ample, 313.4, 343.6, 255.4),
    (10, MIN, Room::Ample, 229.0, 285.8, 197.6),
    (11, MIN, Room::Tight, 471.9, 358.1, 358.1),
    (12, MIN, Room::Tight, 414.3, 318.7, 318.7),
    (13, MIN, Room::Tight, 365.6, 285.4, 285.4),
    (14, MIN, Room::Tight, 323.9, 256.8, 256.8),
    (15, MIN, Room::Tight, 287.7, 232.1, 232.1),
    (16, MIN, Room::Tight, 256.0, 182.2, 210.4),
    (17, MIN, Room::Tight, 228.1, 163.1, 163.1),
    (18, MIN, Room::Tight, 203.2, 146.1, 146.1),
    (19, MIN, Room::Tight, 181.0, 130.9, 130.9),
    (20, MIN, Room::Tight, 161.0, 117.2, 117.2),
    (7, OPEN, Room::Ample, 897.6, 721.9, 651.9),
    (8, OPEN, Room::Ample, 719.0, 607.6, 537.6),
    (9, OPEN, Room::Ample, 580.1, 476.9, 406.9),
    (10, OPEN, Room::Ample, 469.0, 405.8, 335.8),
    (11, OPEN, Room::Ample, 378.1, 347.6, 259.4),
    (12, OPEN, Room::Ample, 302.3, 299.1, 210.9),
    (13, OPEN, Room::Ample, 238.2, 258.1, 169.9),
    (14, OPEN, Room::Tight, 495.3, 342.5, 342.5),
    (15, OPEN, Room::Tight, 447.7, 312.1, 312.1),
    (16, OPEN, Room::Tight, 406.0, 285.4, 285.4),
    (17, OPEN, Room::Tight, 369.2, 261.9, 261.9),
    (18, OPEN, Room::Tight, 336.6, 241.0, 241.0),
    (19, OPEN, Room::Tight, 307.3, 222.2, 222.2),
    (20, OPEN, Room::Tight, 281.0, 205.4, 205.4),
];

fn shipped_window(dir: &TempDir) -> App {
    window_of(shipped_catalog().unwrap(), dir, Work::Inline)
}

#[test]
fn each_zoom_leaves_a_name_and_the_list_the_room_of_the_table() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let bare = shipped_window(&dir);
    let mut chosen = shipped_window(&dir);
    choose(&mut chosen, "base");
    let mut screen = Screen::new(WINDOW_SIZE);
    screen.language = "fr";

    let mut measured = String::new();
    let mut wrong = 0;
    for (tenths, real, room, name, bare_height, chosen_height) in TABLE {
        screen.size = scaled(real, tenths);
        let look = screen.look(&bare);
        let seen_name = look.container_called(APPLICATIONS_ROWS).width - TICK_BOX;
        let seen_bare = list(&look).height;
        let seen_chosen = list(&screen.look(&chosen)).height;
        let seen_room = Room::of(screen.size);
        if seen_room != room
            || (seen_name - name).abs() > 1.0
            || (seen_bare - bare_height).abs() > 1.0
            || (seen_chosen - chosen_height).abs() > 1.0
        {
            wrong += 1;
        }
        let window = if real == MIN { "MIN" } else { "OPEN" };
        writeln!(
            measured,
            "    ({tenths}, {window}, Room::{seen_room:?}, {seen_name:.1}, {seen_bare:.1}, {seen_chosen:.1}),"
        )
        .unwrap();
    }
    assert_eq!(wrong, 0, "{wrong} lines differ. Measured:\n{measured}");
}

#[test]
fn at_every_zoom_the_search_the_count_and_the_button_are_in_view_and_nearly_every_row_fits() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = shipped_window(&dir);
    let names: Vec<String> = app
        .visible_applications()
        .iter()
        .map(|application| row_id(&application.id))
        .collect();
    let mut screen = Screen::new(WINDOW_SIZE);
    for (language, count, review) in [
        ("en", "0 applications selected", "Review the plan"),
        ("fr", "Aucune application cochée", "Voir le plan"),
    ] {
        screen.language = language;
        for real in [MIN_WINDOW_SIZE, WINDOW_SIZE] {
            for tenths in STEPS {
                screen.size = scaled(real, tenths);
                let look = screen.look(&app);
                let at = format!("{language}, {real:?} at {tenths} tenths");
                let view = list(&look);
                let search = look.control_called(SEARCH_FIELD);
                assert!(
                    search.x >= 0.0
                        && search.y >= 0.0
                        && search.x + search.width <= screen.size.width + SLACK
                        && search.y + search.height <= view.y + SLACK,
                    "{at}: the search is whole, above the list: {search:?}"
                );
                for words in [count, review] {
                    let written = look.written(words);
                    assert!(written.whole, "{at}: {written:?}");
                    assert!(
                        written.on_screen.y >= view.y + view.height - SLACK,
                        "{at}: {words:?} is under the list: {written:?}"
                    );
                }
                assert!(view.y + view.height <= screen.size.height, "{at}: {view:?}");

                let tops: Vec<f32> = names
                    .iter()
                    .map(|name| look.control_called(name).y)
                    .collect();
                // From one tick box to the next, less the space between two rows. The last
                // row has no next one and is left out.
                let rows = tops.len() - 1;
                let fitting = tops
                    .windows(2)
                    .filter(|pair| pair[1] - pair[0] - 10.0 <= view.height + SLACK)
                    .count();
                if tenths <= 15 {
                    assert_eq!(fitting, rows, "{at}: every row fits in {view:?}");
                } else if (language, real, tenths) == ("fr", MIN, 20) {
                    // The figure the documentation gives for the worst case.
                    assert_eq!((fitting, rows), (200, 208), "{at}: {view:?}");
                } else {
                    assert!(
                        fitting * 20 >= rows * 19,
                        "{at}: {fitting} rows of {rows} fit in {view:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_opening_window_keeps_every_part_of_the_page_where_it_was() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("gamma", "Gamma", "browser", 30),
    ]);
    let mut app = window_of(catalog, &dir, Work::Inline);
    // Ticked, so that the button of the footer is a control.
    feed(&mut app, [Message::Toggled(app_id("alpha"), true)]);
    let mut screen = Screen::new(WINDOW_SIZE);
    let look = screen.look(&app);

    let places = look.scrollable(NAVIGATION_LIST).on_screen;
    let categories = look
        .scrolls
        .iter()
        .find(|scrolled| scrolled.id.is_none())
        .expect("the list of categories")
        .on_screen;
    let search = look.control_called(SEARCH_FIELD);
    let view = list(&look);
    for (part, seen, expected) in [
        (
            "places",
            places,
            Rectangle::new(Point::ORIGIN, Size::new(210.0, 640.0)),
        ),
        (
            "search",
            search,
            Rectangle::new(Point::new(227.0, 16.0), Size::new(757.0, 36.8)),
        ),
        (
            "categories",
            categories,
            Rectangle::new(Point::new(227.0, 109.6), Size::new(230.0, 447.6)),
        ),
        (
            "list",
            view,
            Rectangle::new(Point::new(467.0, 109.6), Size::new(517.0, 447.6)),
        ),
    ] {
        assert!(near(seen, expected), "{part}: {seen:?}, not {expected:?}");
    }
    let row = look.control_called(&row_id(&app_id("alpha")));
    assert!(
        (row.x - 479.0).abs() <= SLACK && (row.y - 109.6).abs() <= SLACK,
        "the first row: {row:?}"
    );
    let button = look.control_around("Review the plan");
    assert!(
        (button.x + button.width - 974.0).abs() <= SLACK
            && (button.y - 577.2).abs() <= SLACK
            && (button.height - 36.8).abs() <= SLACK,
        "the button of the footer: {button:?}"
    );
}

#[test]
fn a_name_of_one_long_word_goes_on_over_a_second_line_inside_the_list() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let word = "Pneumonoultramicroscopicsilicovolcanoconiosis";
    let catalog = catalog_of(vec![application("long", word, "utility", 10)]);
    let app = window_of(catalog, &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);
    let look = screen.look(&app);

    let view = list(&look);
    let name = look.written(word).on_screen;
    assert!(name.height >= 2.0 * LINE - SLACK, "two lines: {name:?}");
    assert!(
        name.x >= view.x - SLACK && name.x + name.width <= view.x + view.width - 12.0 + SLACK,
        "the name {name:?} stays clear of the bar of {view:?}"
    );
}

// ---- The order of Tab -------------------------------------------------------------------

/// What Tab walks on the page at `size`, from the first control of the page to the button that
/// leaves for the plan.
fn tab_order(size: Size) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    save_resume(&dir);
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    choose(&mut app, "everything");
    let mut screen = Screen::new(size);
    let mut order = Vec::new();
    screen.walk(&mut app, Modifiers::empty(), |look| {
        let Some(focused) = &look.focused else {
            return false;
        };
        if focused.on_screen.x >= look.places_width() {
            look.assert_focus_in_view();
            order.push(if look.focus_is(SEARCH_FIELD) {
                "search".to_owned()
            } else {
                look.focus_label()
                    .expect("a control of the page reads something")
                    .to_owned()
            });
        }
        look.focus_label() == Some("Review the plan")
    });
    order
}

#[test]
fn tab_walks_the_ample_page_in_the_order_it_is_read() {
    let _turn = turn();
    assert_eq!(
        tab_order(WINDOW_SIZE),
        [
            "Open the plan for them",
            "Not now",
            "Do not offer this again",
            "search",
            "None (untick all)",
            "everything",
            "Save as",
            "All (3)",
            "Browsers (1)",
            "Utilities (2)",
            "Alpha",
            "Beta",
            "Gamma",
            "Review the plan",
        ]
    );
}

#[test]
fn tab_walks_the_tight_page_from_the_search_with_the_categories_behind_one_button() {
    let _turn = turn();
    assert_eq!(
        tab_order(ZOOMED_IN),
        [
            "search",
            "Open the plan for them",
            "Not now",
            "Do not offer this again",
            "None (untick all)",
            "everything",
            "Save as",
            "Category: All (3)",
            "Alpha",
            "Beta",
            "Gamma",
            "Review the plan",
        ]
    );
}

// ---- A zoom step that changes the form ---------------------------------------------------

/// A window with rows to spare, a shipped profile and a saved one.
fn crossing_window(dir: &TempDir) -> App {
    save_user(dir, "mine", &["app000"]);
    let catalog = with_shipped_profile(many_applications(30), "app000");
    window_of(catalog, dir, Work::Inline)
}

/// One step of zoom in the smallest window, which changes its form: what is seen in the new
/// form before the operations of the step have run, and after.
fn step(screen: &mut Screen, app: &mut App, message: Message) -> (Look, Look) {
    let before = Room::of(screen.size);
    let looks = zoom(screen, app, MIN_WINDOW_SIZE, message);
    assert_ne!(Room::of(screen.size), before, "the step changes the form");
    looks
}

/// Zooms in one step and back. After each, `check` is given what is seen before the operations
/// of the step and after them.
fn there_and_back(screen: &mut Screen, app: &mut App, check: impl Fn(&Look, &Look, &App)) {
    for message in [Message::ZoomIn, Message::ZoomReset] {
        let (before, after) = step(screen, app, message);
        after.assert_focus_in_view();
        check(&before, &after, app);
    }
}

/// The text each field of the window draws, by the name of the field. An empty field draws its
/// placeholder.
#[derive(Default)]
struct Fields(Vec<(Option<Id>, String)>);

impl Operation<()> for Fields {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        operate(self);
    }

    fn text_input(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn TextInput) {
        self.0.push((id.cloned(), state.text().to_owned()));
    }
}

#[test]
fn a_zoom_that_changes_the_form_leaves_focus_on_the_search_with_its_text() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = crossing_window(&dir);
    let mut screen = Screen::new(MIN_WINDOW_SIZE);
    screen.send(&mut app, Message::FocusSearch);
    type_text(&mut screen, &mut app, "App");
    for message in [Message::ZoomIn, Message::ZoomReset] {
        let (before, after) = step(&mut screen, &mut app, message);
        // Before the operations: the search is also where focus goes when it was lost, so
        // only here does it say that the field kept it.
        assert!(before.focus_is(SEARCH_FIELD), "{:?}", before.focused);
        assert!(after.focus_is(SEARCH_FIELD), "{:?}", after.focused);
        after.assert_focus_in_view();
        let mut fields = Fields::default();
        screen.operate(&app, &mut fields);
        assert_eq!(
            fields.0,
            [(Some(Id::from(SEARCH_FIELD)), "App".to_owned())],
            "what the field draws"
        );
        assert_eq!(app.search(), "App");
    }
}

#[test]
fn a_zoom_that_changes_the_form_leaves_focus_on_a_place_a_row_or_the_plan_button() {
    let _turn = turn();
    for label in ["Updates", "App 002", "Review the plan"] {
        let dir = TempDir::new().unwrap();
        let mut app = crossing_window(&dir);
        feed(&mut app, [Message::Toggled(app_id("app000"), true)]);
        let mut screen = Screen::new(MIN_WINDOW_SIZE);
        tab_to(&mut screen, &mut app, label);
        there_and_back(&mut screen, &mut app, |before, after, _| {
            // Before the operations the control may be out of view, and still holds focus.
            assert!(before.focus_reads(label), "{:?}", before.focused);
            assert_eq!(after.focus_label(), Some(label), "{:?}", after.focused);
        });
    }
}

#[test]
fn a_category_control_that_the_other_form_has_not_hands_focus_to_the_search() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = crossing_window(&dir);
    let mut screen = Screen::new(MIN_WINDOW_SIZE);

    tab_to(&mut screen, &mut app, "Utilities (30)");
    let (_, look) = step(&mut screen, &mut app, Message::ZoomIn);
    assert!(look.focus_is(SEARCH_FIELD), "the chip: {:?}", look.focused);
    look.assert_focus_in_view();

    screen.walk(&mut app, Modifiers::empty(), |look| {
        look.focus_is(CATEGORY_BUTTON)
    });
    let (_, look) = step(&mut screen, &mut app, Message::ZoomReset);
    assert!(
        look.focus_is(SEARCH_FIELD),
        "the button: {:?}",
        look.focused
    );
    look.assert_focus_in_view();
}

#[test]
fn a_zoom_that_changes_the_form_keeps_the_open_edit_of_a_profile_under_the_keyboard() {
    let _turn = turn();
    for (name, mode, control) in [
        ("everything", EditMode::SaveAs, PROFILE_NAME_FIELD),
        ("mine", EditMode::ConfirmDelete, PROFILE_CANCEL_BUTTON),
    ] {
        let dir = TempDir::new().unwrap();
        let mut app = crossing_window(&dir);
        choose(&mut app, name);
        let index = index_of(&app, name);
        let mut screen = Screen::new(MIN_WINDOW_SIZE);
        screen.send(&mut app, Message::ProfileEditOpen { index, mode });
        if mode == EditMode::SaveAs {
            screen.send(&mut app, Message::ProfileEditInput("my-copy".to_owned()));
        }
        there_and_back(&mut screen, &mut app, |_, look, app| {
            assert!(look.focus_is(control), "{mode:?}: {:?}", look.focused);
            if mode == EditMode::SaveAs {
                let edit = app.profile_edit().expect("the form is still open");
                assert_eq!(edit.field, "my-copy");
            }
        });
    }
}

#[test]
fn a_zoom_with_nothing_focused_focuses_the_search_on_the_applications_and_nothing_elsewhere() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = crossing_window(&dir);
    let mut screen = Screen::new(MIN_WINDOW_SIZE);
    assert!(screen.look(&app).focused.is_none());
    let (_, look) = step(&mut screen, &mut app, Message::ZoomIn);
    assert!(look.focus_is(SEARCH_FIELD), "{:?}", look.focused);
    look.assert_focus_in_view();
    drop(screen);

    let other = TempDir::new().unwrap();
    let mut app = crossing_window(&other);
    feed(&mut app, [Message::Navigate(Place::Preferences)]);
    let mut screen = Screen::new(MIN_WINDOW_SIZE);
    let (_, look) = step(&mut screen, &mut app, Message::ZoomIn);
    assert!(look.focused.is_none(), "{:?}", look.focused);
}

// ---- The search -------------------------------------------------------------------------

#[test]
fn typing_a_search_shows_the_results_from_the_first_one_whatever_was_scrolled_away() {
    let _turn = turn();
    for size in [ZOOMED_IN, WINDOW_SIZE] {
        let dir = TempDir::new().unwrap();
        let mut app = window_of(many_applications(30), &dir, Work::Inline);
        let mut screen = Screen::new(size);
        let read = screen.press(&mut app, Named::End, Modifiers::empty());
        assert!(read.offset(APPLICATIONS_LIST) > 0.0, "{size:?}: scrolled");

        screen.send(&mut app, Message::FocusSearch);
        let look = type_text(&mut screen, &mut app, "01");
        assert_eq!(app.search(), "01", "{size:?}");
        let results = app.visible_applications();
        assert!(results.len() >= 8, "{size:?}: enough to fill the view");
        let first = look.control_called(&row_id(&results[0].id));
        let view = list(&look);
        assert!(
            (first.y - view.y).abs() <= 1.0,
            "{size:?}: the first result {first:?} is at the top of {view:?}"
        );
    }
}

#[test]
fn a_search_that_finds_nothing_says_so_in_view_and_keeps_the_profiles_within_reach() {
    let _turn = turn();
    for size in [ZOOMED_IN, WINDOW_SIZE] {
        let dir = TempDir::new().unwrap();
        let mut app = window_of(many_applications(30), &dir, Work::Inline);
        let mut screen = Screen::new(size);
        screen.send(&mut app, Message::FocusSearch);
        let look = type_text(&mut screen, &mut app, "zzzz");
        assert!(app.visible_applications().is_empty());
        assert!(look.shows("No application matches."), "{size:?}");

        let top = screen.press(&mut app, Named::Home, Modifiers::empty());
        assert!(
            top.shows("None (untick all)"),
            "{size:?}: the profiles are still there: {:?}",
            top.texts
        );
    }
}

// ---- The category button ----------------------------------------------------------------

const ALL: &str = "All (3)";

/// Tabs to the category button and presses Enter.
fn open_categories(screen: &mut Screen, app: &mut App) -> Look {
    screen.walk(app, Modifiers::empty(), |look| {
        look.focus_is(CATEGORY_BUTTON)
    });
    enter(screen, app)
}

#[test]
fn the_category_button_opens_on_the_chips_and_a_choice_closes_it_over_the_first_row() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);

    let closed = screen.look(&app);
    assert!(closed.draws("Category: All (3)"));
    for chip in [ALL, "Browsers (1)", "Utilities (2)"] {
        assert!(!closed.draws(chip), "{chip:?} is not drawn while closed");
    }

    let open = open_categories(&mut screen, &mut app);
    assert!(app.categories_open());
    assert_said_in_the_list(&open, ALL);

    tab_to(&mut screen, &mut app, "Browsers (1)");
    let chosen = enter(&mut screen, &mut app);
    assert_eq!(app.category().map(Category::as_str), Some("browser"));
    assert!(!app.categories_open());
    assert!(!chosen.draws(ALL), "the chips are gone");
    assert!(chosen.focus_is(CATEGORY_BUTTON), "{:?}", chosen.focused);
    chosen.assert_focus_in_view();
    assert_eq!(chosen.focus_label(), Some("Category: Browsers (1)"));
    let button = chosen.container_called(APPLICATIONS_CATEGORIES);
    let view = list(&chosen);
    let row = chosen.control_called(&row_id(&app_id("gamma")));
    assert!(
        row.y >= button.y + button.height - SLACK && row.y + row.height <= view.y + view.height,
        "the first row {row:?} is in view under the button {button:?}"
    );
}

#[test]
fn leaving_for_another_place_closes_the_categories() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);
    open_categories(&mut screen, &mut app);
    assert!(app.categories_open());

    screen.send(&mut app, Message::Navigate(Place::Preferences));
    let back = screen.send(&mut app, Message::Navigate(Place::Applications));
    assert!(!app.categories_open());
    assert!(back.draws("Category: All (3)") && !back.draws(ALL));
}

#[test]
fn opening_the_plan_from_the_banner_closes_the_categories() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    save_resume(&dir);
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);
    open_categories(&mut screen, &mut app);
    assert!(app.categories_open());

    screen.walk(&mut app, Modifiers::SHIFT, |look| {
        look.focus_label() == Some("Open the plan for them")
    });
    enter(&mut screen, &mut app);
    assert_eq!(app.place(), Place::Plan);
    let back = screen.send(&mut app, Message::Navigate(Place::Applications));
    assert!(!app.categories_open());
    assert!(back.draws("Category: All (3)") && !back.draws(ALL));
}

#[test]
fn a_category_chosen_in_the_column_leaves_the_categories_closed_in_the_tight_form() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);
    open_categories(&mut screen, &mut app);
    assert!(app.categories_open());

    screen.size = WINDOW_SIZE;
    tab_to(&mut screen, &mut app, "Browsers (1)");
    enter(&mut screen, &mut app);

    screen.size = ZOOMED_IN;
    let look = screen.look(&app);
    assert!(!app.categories_open());
    assert_eq!(app.category().map(Category::as_str), Some("browser"));
    assert!(look.draws("Category: Browsers (1)") && !look.draws(ALL));
}

// ---- One list to move -------------------------------------------------------------------

#[test]
fn a_tight_window_has_one_list_on_the_page_and_a_finger_on_a_row_moves_it() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(many_applications(30), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);

    let look = screen.look(&app);
    let names: Vec<Option<Id>> = look.scrolls.iter().map(|one| one.id.clone()).collect();
    assert_eq!(
        names,
        [
            Some(Id::from(NAVIGATION_LIST)),
            Some(Id::from(APPLICATIONS_LIST))
        ]
    );

    let center = list(&look).center();
    let read = screen.wheel(&mut app, center, 200.0);
    let at = read.offset(APPLICATIONS_LIST);
    let from = read
        .texts
        .iter()
        .find(|text| {
            text.whole && in_the_list(text.held_by.as_ref()) && text.words.ends_with(" application")
        })
        .expect("the description of a row is in view")
        .on_screen
        .center();
    let to = Point::new(from.x, from.y - 40.0);
    let finger = touch::Finger(0);
    let down = Event::Touch(touch::Event::FingerPressed {
        id: finger,
        position: from,
    });
    screen.events(&mut app, mouse::Cursor::Available(from), &[down]);
    let slide = Event::Touch(touch::Event::FingerMoved {
        id: finger,
        position: to,
    });
    let moved = screen.events(&mut app, mouse::Cursor::Available(to), &[slide]);
    assert!(
        (moved.offset(APPLICATIONS_LIST) - at - 40.0).abs() <= 1.0,
        "the list follows the finger: from {at} to {}",
        moved.offset(APPLICATIONS_LIST)
    );
    assert!(app.selection().is_empty(), "nothing was ticked on the way");
}

// ---- The banners ------------------------------------------------------------------------

const RESUME_SENTENCE: &str =
    "An earlier run stopped before the end of its plan. 1 application is left to install.";

#[test]
fn the_offer_to_resume_scrolls_with_the_list_on_the_applications_and_tops_the_other_pages() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    save_resume(&dir);
    let mut app = window_of(two_categories(), &dir, Work::Inline);
    let mut screen = Screen::new(ZOOMED_IN);

    let look = screen.look(&app);
    let view = list(&look);
    let search = look.control_called(SEARCH_FIELD);
    assert!(search.y >= 0.0 && search.y + search.height <= view.y + SLACK);
    assert!(view.height > 0.0 && view.y + view.height <= ZOOMED_IN.height);
    for words in ["0 applications selected", "Review the plan"] {
        assert!(look.shows(words), "{words:?} is in view");
    }
    let sentence = look.written(RESUME_SENTENCE);
    assert!(in_the_list(sentence.held_by.as_ref()), "{sentence:?}");

    screen.send(&mut app, Message::Toggled(app_id("alpha"), true));
    let plan = screen.send(&mut app, Message::Navigate(Place::Plan));
    assert_eq!(app.place(), Place::Plan);
    let sentence = plan.written(RESUME_SENTENCE);
    assert!(sentence.held_by.is_none(), "{sentence:?}");
    let heading = plan
        .texts
        .iter()
        .find(|text| text.words == "Plan" && text.on_screen.x >= plan.places_width())
        .expect("the heading of the plan");
    assert!(sentence.on_screen.y < heading.on_screen.y);
}

#[test]
fn a_banner_that_comes_by_itself_is_shown_at_the_start_of_the_list_and_takes_no_focus() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(many_applications(30), &dir, Work::Inline);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("app000"), true),
            Message::ReviewPlan,
            Message::Navigate(Place::Applications),
        ],
    );
    let mut screen = Screen::new(scaled(MIN_WINDOW_SIZE, 11));
    screen.send(&mut app, Message::FocusSearch);
    let read = tab_to(&mut screen, &mut app, "App 010");
    assert!(read.offset(APPLICATIONS_LIST) > 0.0, "scrolled down");

    // The answer of the tools, for the first plan this window built.
    let look = screen.send(
        &mut app,
        Message::ToolsChecked {
            generation: 1,
            missing: vec![MissingTool {
                tool: "winget",
                applications: vec!["App 000".to_owned()],
            }],
        },
    );
    assert!(
        matches!(app.notice(), Some(Banner::ToolsMissing { .. })),
        "{:?}",
        app.notice()
    );
    let said = look
        .texts
        .iter()
        .find(|text| text.words.starts_with("winget is not installed"))
        .expect("the banner says what is missing");
    let view = list(&look);
    assert!(said.whole && in_the_list(said.held_by.as_ref()), "{said:?}");
    assert!(
        said.on_screen.y >= view.y - SLACK && said.on_screen.y <= view.y + 10.0 + SLACK,
        "the banner {:?} is at the start of {view:?}",
        said.on_screen
    );
    assert!(look.focus_reads("App 010"), "{:?}", look.focused);
}

/// Asserts that a change to a profile was answered in view, with focus on the search.
fn assert_answered(look: &Look, sentence: &str) {
    assert_said_in_the_list(look, sentence);
    assert!(look.focus_is(SEARCH_FIELD), "{:?}", look.focused);
}

/// A tight window with the saved profile `mine` chosen, beside another one called `two`.
fn profile_window(dir: &TempDir) -> (App, Screen) {
    save_user(dir, "mine", &["alpha"]);
    save_user(dir, "two", &["beta"]);
    let mut app = window_of(two_categories(), dir, Work::Inline);
    choose(&mut app, "mine");
    (app, Screen::new(ZOOMED_IN))
}

/// Tabs from the search to a button of the chosen profile, which the list has to move for.
fn reach_button(screen: &mut Screen, app: &mut App, label: &str) {
    screen.send(app, Message::FocusSearch);
    let look = tab_to(screen, app, label);
    assert!(
        look.offset(APPLICATIONS_LIST) > 0.0,
        "{label:?}: the start of the list is out of view"
    );
}

#[test]
fn a_rename_asked_from_down_the_list_is_answered_in_view() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let (mut app, mut screen) = profile_window(&dir);
    reach_button(&mut screen, &mut app, "Rename");
    enter(&mut screen, &mut app);
    screen.send(&mut app, Message::ProfileEditInput("uno".to_owned()));
    let look = enter(&mut screen, &mut app);
    assert!(app.profile_edit().is_none());
    assert_answered(&look, "The profile mine is now called uno.");
}

#[test]
fn a_delete_asked_from_down_the_list_is_answered_in_view() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let (mut app, mut screen) = profile_window(&dir);
    reach_button(&mut screen, &mut app, "Delete");
    enter(&mut screen, &mut app);
    screen.walk(&mut app, Modifiers::SHIFT, |look| {
        look.focus_label() == Some("Delete")
    });
    let look = enter(&mut screen, &mut app);
    assert!(app.profile_edit().is_none());
    assert_answered(&look, "The profile mine was deleted.");
}

#[test]
fn an_update_asked_from_down_the_list_is_answered_in_view() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let (mut app, mut screen) = profile_window(&dir);
    feed(&mut app, [Message::Toggled(app_id("beta"), true)]);
    reach_button(&mut screen, &mut app, "Update profile");
    let look = enter(&mut screen, &mut app);
    assert_answered(&look, "The profile mine was updated.");
}

#[test]
fn a_refused_name_is_said_above_the_field_which_keeps_focus_while_it_is_corrected() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let (mut app, mut screen) = profile_window(&dir);
    reach_button(&mut screen, &mut app, "Rename");
    enter(&mut screen, &mut app);
    screen.send(&mut app, Message::ProfileEditInput(String::new()));
    let look = enter(&mut screen, &mut app);

    let refusal = "This name cannot be used: it is empty.";
    assert_said_in_the_list(&look, refusal);
    assert!(look.focus_is(PROFILE_NAME_FIELD), "{:?}", look.focused);
    look.assert_focus_in_view();
    assert!(look.written(refusal).on_screen.y < look.focus().on_screen.y);

    let look = type_text(&mut screen, &mut app, "u");
    assert!(!look.draws(refusal), "the refusal goes with the typing");
    assert!(look.focus_is(PROFILE_NAME_FIELD), "{:?}", look.focused);
    look.assert_focus_in_view();
    assert_eq!(app.profile_edit().unwrap().field, "u");

    // In the opening window the refusal stays where it was, under the field.
    screen.size = WINDOW_SIZE;
    screen.send(&mut app, Message::ProfileEditInput(String::new()));
    let look = screen.send(&mut app, Message::ProfileEditSubmit);
    let field = look.control_called(PROFILE_NAME_FIELD);
    let said = look.written(refusal).on_screen;
    assert!(
        said.y >= field.y + field.height - SLACK,
        "{said:?} under {field:?}"
    );
}

#[test]
fn a_long_refusal_leaves_the_field_focused_and_whole_in_view_before_and_after_typing() {
    let _turn = turn();
    let refusal = "This name cannot be used: it may only contain lower case ASCII letters, digits, hyphens and dots.";
    for button in ["Save as", "Rename"] {
        let dir = TempDir::new().unwrap();
        let (mut app, mut screen) = profile_window(&dir);
        reach_button(&mut screen, &mut app, button);
        enter(&mut screen, &mut app);
        screen.send(&mut app, Message::ProfileEditInput("Mon Profil".to_owned()));
        let look = enter(&mut screen, &mut app);
        assert!(look.draws(refusal), "{button}: {:?}", look.texts);
        assert!(look.focus_is(PROFILE_NAME_FIELD), "{:?}", look.focused);
        look.assert_focus_in_view();

        let look = type_text(&mut screen, &mut app, "a");
        assert!(!look.draws(refusal), "{button}: the refusal goes");
        assert!(look.focus_is(PROFILE_NAME_FIELD), "{:?}", look.focused);
        look.assert_focus_in_view();
    }
}

#[test]
fn a_close_asked_with_the_list_at_its_end_shows_the_sentence_that_says_so() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = window_of(two_categories(), &dir, Work::Manual);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("alpha"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    assert_eq!(app.place(), Place::Progress);
    let mut screen = Screen::new(ZOOMED_IN);
    screen.send(&mut app, Message::Navigate(Place::Applications));
    let read = screen.press(&mut app, Named::End, Modifiers::empty());
    assert!(read.offset(APPLICATIONS_LIST) > 0.0, "scrolled to the end");

    let look = screen.send(&mut app, Message::CloseRequested(window::Id::unique()));
    assert!(app.is_closing());
    // Too long to fit the view whole at this size: what is held is that it is read from its
    // first line, at the top of the view.
    let note = look.written(
        "WinForge closes once the step in progress ends (downloads or the current installation). Closing the window again quits at once, without recording what is left.",
    );
    let view = list(&look);
    assert!(in_the_list(note.held_by.as_ref()), "{note:?}");
    assert!(
        note.on_screen.y >= view.y - SLACK && note.on_screen.y <= view.y + 10.0 + SLACK,
        "the sentence {:?} starts at the top of {view:?}",
        note.on_screen
    );
}
