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

//! A choice says one thing, and says it the same way every time it is drawn.
//!
//! The choices of the Applications page (the categories, the profiles) used to say "this one is
//! current" by changing their label and their size. What is held here is the replacement:
//! every category chip has the width and the height of the others, whatever its name; choosing
//! another choice moves and resizes no label; the mark follows the choice the person made and
//! not the ticks, so two profiles with the same content are never both marked; the mark goes
//! when the ticks stop matching the profile and comes back when they match again; and the
//! question that asks whether to delete a profile has a way out under the focus.
//!
//! The bounds of a button are observed through the focus wrapper every button of the window
//! has: its bounds are those of the button it wraps. What a button is drawn with (its fill, its
//! colour family) is not something a view test can see, and the last test says so where it
//! stops.
//!
//! The language is process-wide and `App::update` resets it, so every drawing here says it
//! wants English first.

mod support;

use std::sync::Arc;
use std::sync::{Mutex, PoisonError};

use iced::Rectangle;
use iced_test::selector::{self, Candidate};
use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::ids::{AppId, Category, ProfileName};
use winforge_core::profile::{Profile, ProfileSetting};
use winforge_core::setting::SettingId;
use winforge_engine::profile_store::{ProfileStore, flat_profile};
use winforge_gui::app::{App, EditMode, Message, PROFILE_CANCEL_BUTTON, Work};
use winforge_gui::i18n::use_language;
use winforge_gui::widgets::NAV_WIDTH;

use support::{
    Drawn, FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed,
    marked, shows, texts,
};

/// How far two measures of the same thing may differ before they are called different: layout
/// is arithmetic on `f32`, and a sub-pixel is not a move.
const LAYOUT_TOLERANCE: f32 = 0.5;

/// The height of a chip whose label is on one line: a line of 16 pixel text at 1.3, and 8 pixels
/// of padding above and below.
const ONE_LINE_CHIP: f32 = 16.0 * 1.3 + 2.0 * 8.0;

/// The id of the category whose name cannot fit on two lines of a chip.
const LONG_CATEGORY: &str = "extraordinarily-long-category-name-needs-more-than-two-lines";

/// The categories of [`catalog`], as the window labels them, in the order of the catalog's
/// own list: the chip for all of them, then one per category with the number of applications.
/// Each is paired with the category it chooses.
const CATEGORY_CHOICES: [(Option<&str>, &str); 4] = [
    (None, "All (4)"),
    (Some("browser"), "Browsers (1)"),
    (
        Some(LONG_CATEGORY),
        "Extraordinarily long category name needs more than two lines (1)",
    ),
    (Some("utility"), "Utilities (2)"),
];

/// The shipped profile of [`catalog`]: it ticks the same two applications as the profiles the
/// tests save.
const SHIPPED: &str = "everything";
/// What the chooser says for the shipped profile.
const SHIPPED_LABEL: &str = "everything";
/// What the chooser says for "tick nothing".
const NOTHING_LABEL: &str = "None (untick all)";
/// The saved profile the tests start from, and its label in the chooser.
const ORIGINAL: &str = "original";
const ORIGINAL_LABEL: &str = "original (saved by you)";
/// A second saved profile with the same content, and its label in the chooser.
const TWIN: &str = "twin";
const TWIN_LABEL: &str = "twin (saved by you)";
/// Every choice of the profile chooser.
const PROFILE_LABELS: [&str; 4] = [NOTHING_LABEL, SHIPPED_LABEL, ORIGINAL_LABEL, TWIN_LABEL];
/// The applications every profile of the tests ticks.
const TICKED: [&str; 2] = ["alpha", "beta"];
/// An application that is not ticked by any profile of the tests.
const OTHER: &str = "gamma";

fn catalog() -> Catalog {
    let mut catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 10),
        application("beta", "Beta", "utility", 20),
        application(OTHER, "Gamma", "browser", 30),
        application("delta", "Delta", LONG_CATEGORY, 40),
    ]);
    let ticked: Vec<AppId> = TICKED.iter().map(|id| app_id(id)).collect();
    catalog.insert_profile(flat_profile(
        ProfileName::new(SHIPPED).unwrap(),
        "Ticks two".to_owned(),
        &ticked,
    ));
    catalog
}

/// Saves a profile named `name` that ticks [`TICKED`], straight into the store.
fn save_user(dir: &TempDir, name: &str) {
    let ticked: Vec<AppId> = TICKED.iter().map(|id| app_id(id)).collect();
    let profile = flat_profile(ProfileName::new(name).unwrap(), "Mine".to_owned(), &ticked);
    ProfileStore::new(dir.path().join("profiles"))
        .create(&profile, &|_| None)
        .unwrap();
}

fn window(dir: &TempDir) -> App {
    app_with(config(
        Arc::new(FakeMachine::new()),
        catalog(),
        dir.path(),
        None,
        Work::Inline,
    ))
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

/// Every focusable widget of the drawn window, as the rectangle it takes. A button is one of
/// them, and takes exactly the rectangle of the button it wraps.
fn focusables(ui: &mut Drawn<'_>) -> Vec<Rectangle> {
    let seen: Arc<Mutex<Vec<Rectangle>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    // A selector that never selects walks the whole tree, and keeps what it passes on the way.
    let _ = ui.find(move |candidate: Candidate<'_>| -> Option<()> {
        if let Candidate::Focusable { bounds, .. } = candidate {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(bounds);
        }
        None
    });
    seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Where the text `label` is drawn, whole and exactly as given.
fn words_of(ui: &mut Drawn<'_>, label: &str) -> Rectangle {
    texts(ui)
        .into_iter()
        .find(|(content, _)| content == label)
        .unwrap_or_else(|| panic!("{label:?} is drawn exactly as it was given"))
        .1
}

/// The button around the text `label`: the smallest focusable widget that holds the middle of
/// the text.
fn chip_of(ui: &mut Drawn<'_>, label: &str) -> Rectangle {
    let middle = words_of(ui, label).center();
    focusables(ui)
        .into_iter()
        .filter(|bounds| bounds.contains(middle))
        .min_by(|first, second| {
            (first.width * first.height).total_cmp(&(second.width * second.height))
        })
        .unwrap_or_else(|| panic!("{label:?} sits in a button"))
}

/// Each of `labels` with where its text is drawn and where its button is.
fn geometry(app: &App, labels: &[&str]) -> Vec<(String, Rectangle, Rectangle)> {
    use_language("en");
    let mut ui = draw(app, WINDOW);
    labels
        .iter()
        .map(|label| {
            (
                (*label).to_owned(),
                words_of(&mut ui, label),
                chip_of(&mut ui, label),
            )
        })
        .collect()
}

fn near(first: f32, second: f32) -> bool {
    (first - second).abs() <= LAYOUT_TOLERANCE
}

fn same_place(first: &Rectangle, second: &Rectangle) -> bool {
    near(first.x, second.x)
        && near(first.y, second.y)
        && near(first.width, second.width)
        && near(first.height, second.height)
}

/// Fails, naming the label, when any text or button of `after` is not where it was in `before`.
fn assert_nothing_moved(
    before: &[(String, Rectangle, Rectangle)],
    after: &[(String, Rectangle, Rectangle)],
    when: &str,
) {
    assert_eq!(before.len(), after.len());
    for ((label, words, chip), (label_after, words_after, chip_after)) in before.iter().zip(after) {
        assert_eq!(label, label_after);
        assert!(
            same_place(words, words_after),
            "{when}: the text {label:?} moved or changed size, from {words:?} to {words_after:?}"
        );
        assert!(
            same_place(chip, chip_after),
            "{when}: the button of {label:?} moved or changed size, from {chip:?} to {chip_after:?}"
        );
    }
}

/// Which of `labels` the window marks as the current choice.
fn marked_among(app: &App, labels: &[&str]) -> Vec<String> {
    use_language("en");
    let mut ui = draw(app, WINDOW);
    marked(&mut ui)
        .into_iter()
        .filter(|label| labels.contains(&label.as_str()))
        .collect()
}

fn category_labels() -> Vec<&'static str> {
    CATEGORY_CHOICES.iter().map(|(_, label)| *label).collect()
}

/// The chips of the categories are one even stack: the same width and the same height, the
/// same left edge, whether the name is a word or does not fit on two lines.
///
/// Protects the column from going ragged again. A chip that takes the width of its label (a
/// `Shrink` width) or the height of its label (a height that is not fixed) makes the column
/// jump around the current choice, which is what the redesign removed. The comparison of the
/// sizes of the chips is what catches a width or a height taken from the label. The long name
/// is the case that would make a height taken from the label differ from the others, and the
/// vertical check that its text stays inside its chip catches a name that wraps onto more lines
/// than the fixed height holds, which spills out of the chip. The horizontal check is the
/// weaker one: the text fills the width of its chip, so it holds as long as the chip is in
/// place, and it only guards against the text being laid out beside the chip.
///
/// What is observed is the bounds of each button, through its focus wrapper. How many lines
/// the long name wraps onto is not observable, only that its text is inside a chip of the same
/// size as the others.
#[test]
fn every_category_chip_has_the_same_width_and_height_even_for_a_very_long_name() {
    let dir = TempDir::new().unwrap();
    let app = window(&dir);
    use_language("en");
    let mut ui = draw(&app, WINDOW);

    let chips: Vec<(&str, Rectangle)> = CATEGORY_CHOICES
        .iter()
        .map(|(_, label)| (*label, chip_of(&mut ui, label)))
        .collect();
    let (first_label, first) = chips[0];
    for (label, chip) in &chips {
        assert!(
            near(chip.width, first.width),
            "{label:?} is {} wide and {first_label:?} is {}",
            chip.width,
            first.width
        );
        assert!(
            near(chip.height, first.height),
            "{label:?} is {} tall and {first_label:?} is {}",
            chip.height,
            first.height
        );
        assert!(
            near(chip.x, first.x),
            "{label:?} starts at {} and {first_label:?} at {}",
            chip.x,
            first.x
        );
    }

    let (long_label, long_chip) = chips[2];
    let long_words = words_of(&mut ui, long_label);
    assert!(
        long_words.x >= long_chip.x - LAYOUT_TOLERANCE
            && long_words.x + long_words.width <= long_chip.x + long_chip.width + LAYOUT_TOLERANCE,
        "the long name is drawn inside its chip: text {long_words:?}, chip {long_chip:?}"
    );
    assert!(
        long_words.y >= long_chip.y - LAYOUT_TOLERANCE
            && long_words.y + long_words.height
                <= long_chip.y + long_chip.height + LAYOUT_TOLERANCE,
        "the long name does not spill out of its chip vertically: text {long_words:?}, chip {long_chip:?}"
    );
    assert!(
        long_chip.x >= NAV_WIDTH,
        "the chips are in the page, not in the list of places"
    );
}

/// Choosing a category moves and resizes nothing: not the text of any category, not its button.
/// The current one is told by its mark alone, and there is exactly one.
///
/// Protects the promise of the redesign, that a choice never changes the room it takes. A mark
/// slot that is kept only for the current choice, a label that gains a prefix or a bold weight
/// that is wider, or a size that follows the state would all move something here. A label that
/// is changed at all is not found by its exact words and fails the lookup.
#[test]
fn choosing_a_category_moves_and_resizes_no_label() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    let labels = category_labels();
    let baseline = geometry(&app, &labels);

    for (id, label) in CATEGORY_CHOICES {
        feed(
            &mut app,
            [Message::CategoryChosen(
                id.map(|name| Category::new(name).unwrap()),
            )],
        );
        assert_eq!(app.category().map(Category::as_str), id);
        assert_nothing_moved(&baseline, &geometry(&app, &labels), label);
        assert_eq!(
            marked_among(&app, &labels),
            vec![label.to_owned()],
            "only the chosen category is marked, when {label:?} is chosen"
        );
    }
}

/// Choosing a profile moves and resizes nothing in the chooser, and marks the one chosen.
///
/// Protects the same promise as the categories, for the row of profiles. The chooser is a row
/// that wraps, so a choice that grew when it became current would push the ones after it along,
/// and a label that changed would not be found by its words.
#[test]
fn choosing_a_profile_moves_and_resizes_no_label() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    save_user(&dir, TWIN);
    let mut app = window(&dir);
    let baseline = geometry(&app, &PROFILE_LABELS);
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        vec![NOTHING_LABEL.to_owned()],
        "with nothing ticked, the choice that ticks nothing is the current one"
    );

    for (name, label) in [
        (SHIPPED, SHIPPED_LABEL),
        (ORIGINAL, ORIGINAL_LABEL),
        (TWIN, TWIN_LABEL),
    ] {
        choose(&mut app, name);
        assert_nothing_moved(&baseline, &geometry(&app, &PROFILE_LABELS), label);
        assert_eq!(
            marked_among(&app, &PROFILE_LABELS),
            vec![label.to_owned()],
            "only {label:?} is marked once it is chosen"
        );
    }
}

/// Every chip of the chooser is exactly one line tall where its label has the room for it, the
/// chosen one included.
///
/// Protects the row from a height that no longer comes out as before now that it is taken from
/// the label: a chip that fills what it is given, or a mark taller than a line of text, would
/// make the chips of the ordinary window taller than one line.
#[test]
fn every_profile_chip_is_one_line_tall_in_the_ordinary_window() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    save_user(&dir, TWIN);
    let mut app = window(&dir);
    for name in [SHIPPED, ORIGINAL] {
        choose(&mut app, name);
        for (label, _, chip) in geometry(&app, &PROFILE_LABELS) {
            assert!(
                near(chip.height, ONE_LINE_CHIP),
                "{label:?} is {} tall when {name:?} is chosen",
                chip.height
            );
        }
    }
}

/// The name of a profile that ticks a Windows setting and no application, and its label.
const SETTINGS_ONLY: &str = "settings-only";
const SETTINGS_ONLY_LABEL: &str = "settings-only";
/// The setting that profile ticks.
const SETTINGS_ONLY_SETTING: &str = "show-file-extensions";

/// A profile that ticks only Windows settings is marked once it is chosen, and the choice that
/// ticks nothing is not: the window has no ticked application to show for it, but it is the
/// choice the person made.
///
/// Protects the mark from following the ticks alone. A mark that is withheld whenever no
/// application is ticked hands it to "None (untick all)" for a profile that is usable and
/// offered in the chooser, and so says the person chose something they did not.
#[test]
fn a_profile_that_ticks_only_settings_is_marked_when_chosen() {
    let dir = TempDir::new().unwrap();
    let mut catalog = catalog();
    catalog.insert_profile(Profile {
        format: None,
        name: ProfileName::new(SETTINGS_ONLY).unwrap(),
        description: "Ticks a setting".to_owned(),
        inherits: Vec::new(),
        applications: Vec::new(),
        settings: vec![ProfileSetting {
            setting_id: SettingId::new(SETTINGS_ONLY_SETTING).unwrap(),
            selected: true,
        }],
    });
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        catalog,
        dir.path(),
        None,
        Work::Inline,
    ));
    let labels = [NOTHING_LABEL, SHIPPED_LABEL, SETTINGS_ONLY_LABEL];

    choose(&mut app, SETTINGS_ONLY);
    assert!(
        app.selection().is_empty(),
        "the profile ticks no application"
    );
    assert_eq!(
        marked_among(&app, &labels),
        vec![SETTINGS_ONLY_LABEL.to_owned()],
        "the profile is marked, and the choice that ticks nothing is not"
    );

    feed(&mut app, [Message::ProfileChosen(None)]);
    assert_eq!(
        marked_among(&app, &labels),
        vec![NOTHING_LABEL.to_owned()],
        "once nothing is chosen, only the choice that ticks nothing is marked"
    );
}

/// A profile whose ticks were all removed by hand is still the chosen one, the one Rename and
/// Delete act on, so nothing in the chooser is marked: not the profile, whose ticks are gone,
/// and not the choice that ticks nothing, which would say no profile is chosen.
#[test]
fn unticking_everything_a_chosen_profile_ticks_marks_nothing_in_the_chooser() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    save_user(&dir, TWIN);
    let mut app = window(&dir);
    choose(&mut app, ORIGINAL);

    feed(
        &mut app,
        TICKED.map(|id| Message::Toggled(app_id(id), false)),
    );

    assert!(app.selection().is_empty());
    assert!(
        app.chosen_profile().is_some(),
        "the profile is still chosen"
    );
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        Vec::<String>::new(),
        "nothing in the chooser is marked"
    );
}

/// Two profiles with the same content are never both marked: the mark is on the one the person
/// chose, and on no other, however many others tick the same applications.
///
/// Protects the mark from following the ticks. A copy made with Save As ticks what its
/// original ticks, and the shipped profile of this catalog ticks the same two applications too:
/// a mark that compared only the sets of ticks would mark all three.
#[test]
fn two_profiles_with_the_same_content_are_not_both_marked() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    let mut app = window(&dir);
    choose(&mut app, ORIGINAL);
    let index = index_of(&app, ORIGINAL);
    feed(
        &mut app,
        [
            Message::ProfileEditOpen {
                index,
                mode: EditMode::SaveAs,
            },
            Message::ProfileEditInput(TWIN.to_owned()),
            Message::ProfileEditSubmit,
        ],
    );
    assert_eq!(
        app.chosen_profile().map(|profile| profile.name.as_str()),
        Some(TWIN),
        "the copy is the profile chosen after a Save As"
    );
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        vec![TWIN_LABEL.to_owned()],
        "the copy is marked, and the original it was copied from is not"
    );

    choose(&mut app, ORIGINAL);
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        vec![ORIGINAL_LABEL.to_owned()],
        "the original is marked once it is chosen, and the copy is not"
    );

    choose(&mut app, SHIPPED);
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        vec![SHIPPED_LABEL.to_owned()],
        "the shipped profile has the same content again, and is the only one marked"
    );

    choose(&mut app, TWIN);
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        vec![TWIN_LABEL.to_owned()],
        "and the copy once more"
    );
}

/// The mark is gone as soon as the ticks stop being the profile's, whether one more is ticked
/// or one is taken away, and it is back when the ticks match again.
///
/// Protects the mark from claiming a choice the person no longer stands on: a profile that has
/// been changed by hand is not the profile that was chosen, and the page says so by no longer
/// marking it, which is also what makes its Update button worth pressing.
#[test]
fn the_mark_goes_when_a_tick_diverges_and_comes_back_when_it_is_restored() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    let mut app = window(&dir);
    choose(&mut app, ORIGINAL);
    let on = vec![ORIGINAL_LABEL.to_owned()];
    let off: Vec<String> = Vec::new();
    assert_eq!(marked_among(&app, &PROFILE_LABELS), on, "chosen");

    feed(&mut app, [Message::Toggled(app_id(OTHER), true)]);
    assert!(app.profile_changed());
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        off,
        "one more tick: no profile is the current one, and the choice that ticks nothing is not"
    );

    feed(&mut app, [Message::Toggled(app_id(OTHER), false)]);
    assert!(!app.profile_changed());
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        on,
        "the extra tick is taken back"
    );

    feed(&mut app, [Message::Toggled(app_id(TICKED[0]), false)]);
    assert_eq!(marked_among(&app, &PROFILE_LABELS), off, "one tick fewer");

    feed(&mut app, [Message::Toggled(app_id(TICKED[0]), true)]);
    assert_eq!(
        marked_among(&app, &PROFILE_LABELS),
        on,
        "the missing tick is put back"
    );
}

/// The question that asks whether to delete a profile offers Delete and Cancel and nothing
/// that confirms a save, and the focus is asked for Cancel, which is the button that carries
/// the id the window focuses.
///
/// Protects the one dialog that exists because something cannot be undone: it must not put the
/// destruction under the first key press. What is proved is the part a view test can see: the
/// window asks for the focus of the id of Cancel, the drawn page has a button of that id, that
/// button holds the text "Cancel" and not "Delete", and pressing each sends the message it
/// names.
///
/// What is NOT proved here, because it cannot be observed: that no button of the question is
/// drawn as the primary one. A selector sees the bounds, the id and the text of a widget, and
/// never its style; the pixels of a frame are private to the snapshot and can only be compared
/// with a stored image, which this file does not hold. The style of each emphasis is held by
/// `tests/colour.rs` through the functions that draw it, and which emphasis the question
/// passes is a line of `edit_form` that no test of the window reads.
#[test]
fn the_delete_question_has_its_focus_on_cancel() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, ORIGINAL);
    let mut app = window(&dir);
    choose(&mut app, ORIGINAL);
    let index = index_of(&app, ORIGINAL);
    feed(
        &mut app,
        [Message::ProfileEditOpen {
            index,
            mode: EditMode::ConfirmDelete,
        }],
    );
    let edit = app.profile_edit().expect("the question is open");
    assert_eq!(edit.mode, EditMode::ConfirmDelete);
    assert_eq!(
        app.last_focus_request(),
        Some(PROFILE_CANCEL_BUTTON),
        "the window asks for the focus of Cancel"
    );

    use_language("en");
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Cancel"));
        assert!(shows(&mut ui, "Delete"));
        assert!(
            !shows(&mut ui, "Confirm"),
            "the button that confirms a name is not part of this question"
        );
        let named = ui
            .find(selector::id(PROFILE_CANCEL_BUTTON))
            .expect("the page has a button of the id the window focuses");
        let cancel_words = words_of(&mut ui, "Cancel").center();
        let delete_words = words_of(&mut ui, "Delete").center();
        assert!(
            named.bounds().contains(cancel_words),
            "the button of that id holds the text Cancel"
        );
        assert!(
            !named.bounds().contains(delete_words),
            "and not the text Delete"
        );
    }

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Cancel").expect("Cancel is drawn");
    let sent = ui.into_messages();
    assert!(
        matches!(sent.as_slice(), [Message::ProfileEditCancel]),
        "{sent:?}"
    );

    use_language("en");
    let mut ui = draw(&app, WINDOW);
    ui.click("Delete").expect("Delete is drawn");
    let sent = ui.into_messages();
    assert!(
        matches!(sent.as_slice(), [Message::ProfileDeleteConfirmed]),
        "{sent:?}"
    );
}
