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

//! The preferences: what the window opens with, what choosing does, what a relay copy refuses,
//! and what the command line and the preferences file are allowed to say.
//!
//! Every file is a real one in a temporary folder. The language is process-wide state, so every
//! test that opens a window or selects a language takes its turn, and says the language it
//! reads before it draws.

mod support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

use i18n_embed::unic_langid::LanguageIdentifier;
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::{Rectangle, Size, Theme};
use iced_test::selector::{self, Candidate};
use tempfile::TempDir;
use winforge_core::plan::OperationKind;
use winforge_core::preferences::{WindowLanguage, WindowTheme};
use winforge_gui::app::{App, Message, PREFERENCES_THEME, PROGRESS_CONTROL, Paths, Place, Work};
use winforge_gui::i18n::{current_language, select_from, use_language};
use winforge_gui::launch::update_requested;
use winforge_gui::preferences::Opening;
use winforge_gui::room::Room;
use winforge_gui::system::{Look, relaunch_parameters};
use winforge_gui::view;
use winforge_gui::{
    configure, language_argument, profile_argument, start_argument, theme_argument,
};

use support::{
    Drawn, FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed,
    is_marked, text_containing_any, texts,
};

/// A window narrow enough for the label of a choice not to fit on one line.
const NARROW: Size = Size::new(320.0, 260.0);

/// The height of one line of the label of a choice: 16 pixel text at 1.3.
const LABEL_LINE: f32 = 16.0 * 1.3;
/// What a choice adds above and below its label, both sides together.
const CHIP_PADDING: f32 = 2.0 * 8.0;
/// How far two measures of the same thing may differ before they are called different.
const LAYOUT_TOLERANCE: f32 = 0.5;

/// Every choice of the page, in English and in French.
const CHOICES: [(&str, [&str; 5]); 2] = [
    (
        "en",
        [
            "Dracula (dark)",
            "Light",
            "Windows language",
            "English",
            "Français",
        ],
    ),
    (
        "fr",
        [
            "Dracula (sombre)",
            "Clair",
            "Langue de Windows",
            "English",
            "Français",
        ],
    ),
];

const DARK: &str = "Dracula (dark)";
const LIGHT: &str = "Light";
const WINDOWS: &str = "Windows language";
const FRENCH: &str = "Français";

const UNREADABLE_EN: &str =
    "Your saved preferences could not be read. WinForge left the file as it is.";
const UNREADABLE_FR: &str =
    "Vos préférences enregistrées n'ont pas pu être lues. WinForge a laissé le fichier tel quel.";
const LATER_EN: &str = "Your preferences were saved by a newer version of WinForge (format 2, this version reads format 1). WinForge left the file as it is:";
const LATER_FR: &str = "Vos préférences ont été enregistrées par une version plus récente de WinForge (format 2, cette version lit le format 1). WinForge a laissé le fichier tel quel :";
const THEME_NOT_SAVED_EN: &str = "This theme stays until WinForge closes, but it was not saved.";
const THEME_NOT_SAVED_FR: &str =
    "Ce thème reste en place jusqu'à la fermeture de WinForge, mais il n'a pas été enregistré.";
const LANGUAGE_NOTE_EN: &str = "The language changes the next time WinForge opens.";
const LANGUAGE_NOTE_FR: &str = "La langue change à la prochaine ouverture de WinForge.";
const LANGUAGE_NOT_SAVED_EN: &str =
    "Your choice of language was not saved, so it will not apply the next time WinForge opens.";
const LANGUAGE_NOT_SAVED_FR: &str = "Votre choix de langue n'a pas été enregistré : il ne s'appliquera pas à la prochaine ouverture de WinForge.";
const UNUSABLE_FILE_EN: &str = "WinForge never saves over a preferences file it cannot use.";
const UNUSABLE_FILE_FR: &str =
    "WinForge n'enregistre jamais par-dessus un fichier de préférences qu'il ne peut pas utiliser.";
const NO_FOLDER_EN: &str = "Windows gave WinForge no folder for its preferences.";
const NO_FOLDER_FR: &str = "Windows n'a donné à WinForge aucun dossier pour ses préférences.";
const RELAY_EN: &str = "WinForge opened this window itself to carry out a plan you approved. Choose the theme and the language in the window you open yourself.";
const RELAY_FR: &str = "WinForge a ouvert cette fenêtre lui-même pour exécuter un plan que vous avez approuvé. Le thème et la langue se choisissent dans la fenêtre que vous ouvrez vous-même.";

/// The language is process-wide state: tests that read or switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What has been logged since it was last forgotten.
static RECORDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Recorder;

impl log::Log for Recorder {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        records().push(record.args().to_string());
    }

    fn flush(&self) {}
}

fn records() -> MutexGuard<'static, Vec<String>> {
    RECORDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Installs the recorder, once in this binary.
fn record_the_log() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        log::set_logger(&Recorder).expect("no other logger in this binary");
        log::set_max_level(log::LevelFilter::Warn);
    });
}

fn forget_the_log() {
    records().clear();
}

fn logged(word: &str) -> bool {
    records().iter().any(|record| record.contains(word))
}

fn line(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

fn preferences_file(root: &Path) -> PathBuf {
    Paths::under(root)
        .preferences
        .expect("a test keeps its preferences under its own folder")
}

fn write_preferences(root: &Path, bytes: &[u8]) {
    let file = preferences_file(root);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, bytes).unwrap();
}

fn saved_text(root: &Path) -> String {
    std::fs::read_to_string(preferences_file(root)).unwrap()
}

/// Everything under `root`, folders included.
fn listing(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path.clone());
            }
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The window the program would open for `arguments`, over the folders under `root`.
fn open(root: &Path, machine: Arc<FakeMachine>, arguments: &[OsString], work: Work) -> App {
    let catalog = catalog_of(vec![
        application("alpha", "Alpha", "utility", 50),
        application("beta", "Beta", "utility", 50),
    ]);
    app_with(configure(
        arguments,
        Paths::under(root),
        machine,
        Arc::new(catalog),
        None,
        work,
    ))
}

/// The window opened with no argument, on the preferences.
fn on_preferences(root: &Path) -> App {
    let mut app = open(root, Arc::new(FakeMachine::new()), &[], Work::Inline);
    feed(&mut app, [Message::Navigate(Place::Preferences)]);
    assert_eq!(app.place(), Place::Preferences);
    app
}

fn choose_both(app: &mut App) {
    feed(
        app,
        [
            Message::ThemeChosen(WindowTheme::Light),
            Message::LanguageChosen(Some(WindowLanguage::French)),
        ],
    );
}

/// Whether the page holds `sentence` when it is read in `language`.
fn says(app: &App, language: &str, sentence: &str) -> bool {
    use_language(language);
    let mut ui = draw(app, WINDOW);
    text_containing_any(&mut ui, &[sentence]).is_some()
}

fn says_nothing_is_wrong(app: &App) -> bool {
    [
        ("en", UNREADABLE_EN),
        ("en", LATER_EN),
        ("en", THEME_NOT_SAVED_EN),
        ("en", LANGUAGE_NOT_SAVED_EN),
        ("fr", UNREADABLE_FR),
        ("fr", LATER_FR),
        ("fr", THEME_NOT_SAVED_FR),
        ("fr", LANGUAGE_NOT_SAVED_FR),
    ]
    .into_iter()
    .all(|(language, sentence)| !says(app, language, sentence))
}

fn marks(app: &App, label: &str) -> bool {
    use_language("en");
    let mut ui = draw(app, WINDOW);
    is_marked(&mut ui, label)
}

/// The controls of the page that Tab stops on, in the order it walks them.
fn page_controls(ui: &mut Drawn<'_>) -> Vec<Rectangle> {
    let seen: Arc<Mutex<Vec<Rectangle>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let places = ui.places_width();
    let _ = ui.find(move |candidate: Candidate<'_>| -> Option<()> {
        if let Candidate::Focusable { bounds, .. } = candidate
            && bounds.x >= places
        {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(bounds);
        }
        None
    });
    seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Where the text `label` is drawn on the page, and the choice around it: the smallest control
/// that holds the middle of the text.
fn words_and_chip(ui: &mut Drawn<'_>, label: &str) -> (Rectangle, Rectangle) {
    let places = ui.places_width();
    let words = texts(ui)
        .into_iter()
        .find(|(content, bounds)| content == label && bounds.x >= places)
        .unwrap_or_else(|| panic!("{label:?} is drawn exactly as it was given"))
        .1;
    let chip = page_controls(ui)
        .into_iter()
        .filter(|bounds| bounds.contains(words.center()))
        .min_by(|first, second| {
            (first.width * first.height).total_cmp(&(second.width * second.height))
        })
        .unwrap_or_else(|| panic!("{label:?} sits in a button"));
    (words, chip)
}

/// The label and the chip of each of `labels`, read in `language` in a window of `size`.
fn chips(app: &App, language: &str, labels: &[&str], size: Size) -> Vec<(Rectangle, Rectangle)> {
    use_language(language);
    let mut ui = draw(app, size);
    labels
        .iter()
        .map(|label| words_and_chip(&mut ui, label))
        .collect()
}

// ---- A choice whose label is wider than the page ----------------------------------------

/// The text of a cut label is clamped to its button, so being inside the chip says nothing: what
/// is held is that the chip and its label are taller than one line.
#[test]
fn a_choice_wider_than_the_page_wraps_its_label_and_is_as_tall_as_its_lines() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = on_preferences(dir.path());
    for (language, [dark, _, windows, _, _]) in CHOICES {
        let labels = [dark, windows];
        let drawn = chips(&app, language, &labels, NARROW);
        for (label, (words, chip)) in labels.iter().zip(drawn) {
            assert!(
                words.height >= 2.0 * LABEL_LINE - LAYOUT_TOLERANCE,
                "{label:?} takes more than one line: {words:?}"
            );
            assert!(
                (chip.height - words.height - CHIP_PADDING).abs() <= LAYOUT_TOLERANCE,
                "the chip of {label:?} is as tall as its lines: text {words:?}, chip {chip:?}"
            );
            assert!(
                words.y >= chip.y - LAYOUT_TOLERANCE
                    && words.y + words.height <= chip.y + chip.height + LAYOUT_TOLERANCE,
                "{label:?} is inside its chip: text {words:?}, chip {chip:?}"
            );
            assert!(
                chip.x + chip.width
                    <= NARROW.width - Room::of(NARROW).page_padding() + LAYOUT_TOLERANCE,
                "the chip of {label:?} ends inside the page: {chip:?}"
            );
        }
    }
}

#[test]
fn in_the_ordinary_window_every_choice_is_one_line_tall_and_choosing_moves_none() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_preferences(dir.path());
    for (language, labels) in CHOICES {
        let before = chips(&app, language, &labels, WINDOW);
        for (label, (_, chip)) in labels.iter().zip(&before) {
            assert!(
                (chip.height - LABEL_LINE - CHIP_PADDING).abs() <= LAYOUT_TOLERANCE,
                "{label:?} is one line tall: {chip:?}"
            );
        }
        choose_both(&mut app);
        assert_eq!(chips(&app, language, &labels, WINDOW), before);
        feed(
            &mut app,
            [
                Message::ThemeChosen(WindowTheme::Dracula),
                Message::LanguageChosen(None),
            ],
        );
        assert_eq!(chips(&app, language, &labels, WINDOW), before);
    }
}

// ---- What the window opens with ---------------------------------------------------------

#[test]
fn with_no_file_the_window_opens_on_the_defaults_says_nothing_and_creates_nothing() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let file = preferences_file(dir.path());
    assert_eq!(Opening::read(&[], Some(&file)), Opening::default());

    let app = on_preferences(dir.path());
    assert_eq!(view::theme(&app), Theme::Dracula);
    assert!(marks(&app, DARK));
    assert!(marks(&app, WINDOWS));
    assert!(says_nothing_is_wrong(&app));
    assert_eq!(listing(dir.path()), Vec::<PathBuf>::new());
}

#[test]
fn a_damaged_file_is_said_and_left_as_it_is_whatever_is_chosen() {
    let _turn = turn();
    let damaged: [&[u8]; 2] = [b"theme = ", &[0xff, 0xfe, 0x00, 0x41]];
    for bytes in damaged {
        let dir = TempDir::new().unwrap();
        write_preferences(dir.path(), bytes);
        let mut app = on_preferences(dir.path());
        assert_eq!(view::theme(&app), Theme::Dracula);
        assert!(says(&app, "en", UNREADABLE_EN), "{bytes:?}");
        assert!(says(&app, "fr", UNREADABLE_FR), "{bytes:?}");
        assert!(says(&app, "en", "preferences.toml"), "the file is named");
        let file = preferences_file(dir.path());
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "after opening");

        choose_both(&mut app);
        assert_eq!(std::fs::read(&file).unwrap(), bytes, "after both choices");
        assert_eq!(view::theme(&app), Theme::Light);
        assert!(marks(&app, WINDOWS), "the language mark does not move");
        assert!(says(&app, "en", UNREADABLE_EN));
        assert!(says(&app, "en", THEME_NOT_SAVED_EN));
        assert!(says(&app, "en", LANGUAGE_NOT_SAVED_EN));
        assert!(says(&app, "en", UNUSABLE_FILE_EN));
        assert!(says(&app, "fr", THEME_NOT_SAVED_FR));
        assert!(says(&app, "fr", LANGUAGE_NOT_SAVED_FR));
        assert!(says(&app, "fr", UNUSABLE_FILE_FR));
        use_language("en");
    }
}

#[test]
fn a_file_of_a_later_format_is_said_with_both_numbers_and_left_as_it_is() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let bytes: &[u8] = b"format = 2\ntheme = \"light\"\n";
    write_preferences(dir.path(), bytes);
    let mut app = on_preferences(dir.path());
    assert_eq!(view::theme(&app), Theme::Dracula, "the file is refused");
    assert!(says(&app, "en", LATER_EN));
    assert!(says(&app, "fr", LATER_FR));

    choose_both(&mut app);
    assert_eq!(std::fs::read(preferences_file(dir.path())).unwrap(), bytes);
    assert!(says(&app, "en", LATER_EN));
    assert!(says(&app, "en", UNUSABLE_FILE_EN));
    use_language("en");
}

#[test]
fn a_key_this_version_does_not_know_is_still_there_after_a_choice() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    write_preferences(dir.path(), b"future = \"kept\"\n");
    let mut app = on_preferences(dir.path());
    feed(&mut app, [Message::ThemeChosen(WindowTheme::Light)]);
    let text = saved_text(dir.path());
    assert!(text.contains("future = \"kept\""), "{text}");
    assert!(text.contains("light"), "{text}");
}

#[test]
fn an_unknown_value_gives_the_default_is_kept_by_the_other_choice_and_replaced_by_its_own() {
    let _turn = turn();
    let theme_choice = Message::ThemeChosen(WindowTheme::Light);
    let language_choice = Message::LanguageChosen(Some(WindowLanguage::French));
    for (bytes, unknown, other, own) in [
        (
            "theme = \"solarized\"\n",
            "solarized",
            language_choice.clone(),
            theme_choice.clone(),
        ),
        ("language = \"tlh\"\n", "tlh", theme_choice, language_choice),
    ] {
        let dir = TempDir::new().unwrap();
        write_preferences(dir.path(), bytes.as_bytes());
        let mut app = on_preferences(dir.path());
        assert_eq!(view::theme(&app), Theme::Dracula);
        assert!(marks(&app, WINDOWS));
        assert!(says_nothing_is_wrong(&app));

        feed(&mut app, [other]);
        assert!(
            saved_text(dir.path()).contains(unknown),
            "{unknown} is kept"
        );
        feed(&mut app, [own]);
        assert!(
            !saved_text(dir.path()).contains(unknown),
            "{unknown} is replaced"
        );
        use_language("en");
    }
}

// ---- What choosing does -----------------------------------------------------------------

#[test]
fn the_page_says_that_the_language_changes_at_the_next_opening() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = on_preferences(dir.path());
    assert!(says(&app, "en", LANGUAGE_NOTE_EN));
    assert!(says(&app, "fr", LANGUAGE_NOTE_FR));
    use_language("en");
}

#[test]
fn a_choice_that_cannot_be_written_is_said_and_only_the_theme_applies() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    // A file sits where the folder of the preferences should be.
    let in_the_way = dir.path().join("config");
    std::fs::write(&in_the_way, "in the way").unwrap();
    let mut app = on_preferences(dir.path());
    choose_both(&mut app);

    assert_eq!(view::theme(&app), Theme::Light, "for this session");
    assert!(marks(&app, WINDOWS), "the language mark does not move");
    assert!(!marks(&app, FRENCH));
    assert!(says(&app, "en", THEME_NOT_SAVED_EN));
    assert!(says(&app, "en", LANGUAGE_NOT_SAVED_EN));
    assert!(says(&app, "fr", THEME_NOT_SAVED_FR));
    assert!(says(&app, "fr", LANGUAGE_NOT_SAVED_FR));
    assert!(says(&app, "en", "Cannot create"), "the real cause is named");
    assert!(!says(&app, "en", UNUSABLE_FILE_EN));
    assert_eq!(std::fs::read_to_string(&in_the_way).unwrap(), "in the way");
    use_language("en");
}

#[test]
fn a_window_with_no_folder_for_its_preferences_says_why_nothing_is_saved() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut settings = config(
        Arc::new(FakeMachine::new()),
        catalog_of(vec![application("alpha", "Alpha", "utility", 50)]),
        dir.path(),
        None,
        Work::Inline,
    );
    settings.paths.preferences = None;
    let mut app = app_with(settings);
    feed(&mut app, [Message::Navigate(Place::Preferences)]);
    choose_both(&mut app);

    assert_eq!(view::theme(&app), Theme::Light);
    assert!(marks(&app, WINDOWS));
    assert!(says(&app, "en", THEME_NOT_SAVED_EN));
    assert!(says(&app, "en", LANGUAGE_NOT_SAVED_EN));
    assert!(says(&app, "en", NO_FOLDER_EN));
    assert!(says(&app, "fr", NO_FOLDER_FR));
    assert_eq!(listing(dir.path()), Vec::<PathBuf>::new());
    use_language("en");
}

#[test]
fn what_was_chosen_is_there_at_the_next_opening_and_the_language_on_screen_does_not_change() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_preferences(dir.path());
    choose_both(&mut app);
    assert_eq!(current_language(), "en", "the running window keeps its own");
    assert!(marks(&app, LIGHT));
    assert!(marks(&app, FRENCH));
    assert!(says_nothing_is_wrong(&app));

    let file = preferences_file(dir.path());
    let again = Opening::read(&[], Some(&file));
    assert_eq!(again.theme, WindowTheme::Light);
    assert_eq!(again.language, Some(WindowLanguage::French));
    assert_eq!(again.saved_language, Some(WindowLanguage::French));
    assert_eq!(again.trouble, None);
    use_language("en");
}

#[test]
fn choosing_the_language_of_windows_removes_the_saved_one() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_preferences(dir.path());
    feed(
        &mut app,
        [
            Message::LanguageChosen(Some(WindowLanguage::French)),
            Message::LanguageChosen(None),
        ],
    );
    assert!(marks(&app, WINDOWS));
    let file = preferences_file(dir.path());
    assert_eq!(Opening::read(&[], Some(&file)).saved_language, None);
    assert!(!saved_text(dir.path()).contains("language"));
}

#[test]
fn a_file_repaired_or_removed_while_the_window_is_open_is_saved_at_the_next_choice() {
    let _turn = turn();
    for repaired in [true, false] {
        let dir = TempDir::new().unwrap();
        write_preferences(dir.path(), b"theme = ");
        let mut app = on_preferences(dir.path());
        choose_both(&mut app);
        assert!(says(&app, "en", UNREADABLE_EN));

        if repaired {
            write_preferences(dir.path(), b"theme = \"dracula\"\n");
        } else {
            std::fs::remove_file(preferences_file(dir.path())).unwrap();
        }
        choose_both(&mut app);
        assert!(says_nothing_is_wrong(&app), "repaired: {repaired}");
        let file = preferences_file(dir.path());
        let again = Opening::read(&[], Some(&file));
        assert_eq!(again.theme, WindowTheme::Light);
        assert_eq!(again.language, Some(WindowLanguage::French));
        use_language("en");
    }
}

#[test]
fn a_file_that_breaks_while_the_window_is_open_is_said_and_left_as_it_is() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    write_preferences(dir.path(), b"theme = \"light\"\n");
    let mut app = on_preferences(dir.path());
    assert!(says_nothing_is_wrong(&app));

    write_preferences(dir.path(), b"theme = ");
    feed(&mut app, [Message::ThemeChosen(WindowTheme::Dracula)]);
    assert!(says(&app, "en", UNREADABLE_EN));
    assert_eq!(saved_text(dir.path()), "theme = ");
    use_language("en");
}

#[test]
fn a_file_that_can_be_read_again_is_no_longer_called_unreadable() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    write_preferences(dir.path(), b"theme = ");
    let mut app = on_preferences(dir.path());
    assert!(says(&app, "en", UNREADABLE_EN));

    let repaired = "theme = \"dracula\"\n";
    write_preferences(dir.path(), repaired.as_bytes());
    let file = preferences_file(dir.path());
    let original = std::fs::metadata(&file).unwrap().permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&file, locked).unwrap();
    feed(&mut app, [Message::ThemeChosen(WindowTheme::Light)]);
    // Restored before anything is asserted, so that the folder can be removed.
    std::fs::set_permissions(&file, original).unwrap();

    assert!(!says(&app, "en", UNREADABLE_EN));
    assert!(says(&app, "en", THEME_NOT_SAVED_EN));
    assert_eq!(saved_text(dir.path()), repaired);
    use_language("en");
}

#[test]
fn a_message_about_a_choice_goes_when_the_file_holds_that_choice() {
    let _turn = turn();
    // One save of the other key: the file, fixed by another window, holds the refused one.
    for next in [
        Message::ThemeChosen(WindowTheme::Dracula),
        Message::LanguageChosen(None),
    ] {
        let dir = TempDir::new().unwrap();
        write_preferences(dir.path(), b"theme = ");
        let mut app = on_preferences(dir.path());
        choose_both(&mut app);
        assert!(says(&app, "en", THEME_NOT_SAVED_EN));
        assert!(says(&app, "en", LANGUAGE_NOT_SAVED_EN));

        write_preferences(dir.path(), b"theme = \"light\"\nlanguage = \"fr\"\n");
        feed(&mut app, [next.clone()]);
        assert!(!says(&app, "en", THEME_NOT_SAVED_EN), "{next:?}");
        assert!(!says(&app, "en", LANGUAGE_NOT_SAVED_EN), "{next:?}");
        if matches!(next, Message::ThemeChosen(_)) {
            assert!(marks(&app, FRENCH));
        }
        use_language("en");
    }
}

#[test]
fn a_damaged_file_and_an_unknown_value_are_said_in_the_log() {
    let _turn = turn();
    record_the_log();
    let dir = TempDir::new().unwrap();
    let file = preferences_file(dir.path());
    // Words of this test alone: tests that take no turn log other unknown values.
    for (text, expected) in [
        ("theme = ", "preferences.toml"),
        ("format = 2\n", "preferences.toml"),
        (
            "theme = \"parchment-of-the-log-test\"\n",
            "parchment-of-the-log-test",
        ),
    ] {
        write_preferences(dir.path(), text.as_bytes());
        forget_the_log();
        let _opening = Opening::read(&[], Some(&file));
        assert!(logged(expected), "{text:?}");
    }

    forget_the_log();
    let _opening = Opening::read(&line(&["--theme", "sepia-of-the-log-test"]), None);
    assert!(logged("sepia-of-the-log-test"));
}

#[test]
fn a_chosen_theme_is_drawn_at_once() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_preferences(dir.path());
    for (theme, drawn) in [
        (WindowTheme::Light, Theme::Light),
        (WindowTheme::Dracula, Theme::Dracula),
    ] {
        feed(&mut app, [Message::ThemeChosen(theme)]);
        assert_eq!(view::theme(&app), drawn);
    }
}

#[test]
fn every_choice_of_the_page_sends_its_own_message() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let app = on_preferences(dir.path());
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    for label in [DARK, LIGHT, WINDOWS, "English", FRENCH] {
        ui.click(label).expect("the choice is drawn");
    }
    let messages = ui.into_messages();
    assert!(
        matches!(
            messages.as_slice(),
            [
                Message::ThemeChosen(WindowTheme::Dracula),
                Message::ThemeChosen(WindowTheme::Light),
                Message::LanguageChosen(None),
                Message::LanguageChosen(Some(WindowLanguage::English)),
                Message::LanguageChosen(Some(WindowLanguage::French)),
            ]
        ),
        "{messages:?}"
    );
}

#[test]
fn the_theme_in_force_is_the_control_the_page_opens_on() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = on_preferences(dir.path());
    feed(
        &mut app,
        [
            Message::ThemeChosen(WindowTheme::Light),
            Message::Navigate(Place::Applications),
            Message::Navigate(Place::Preferences),
        ],
    );
    assert_eq!(app.last_focus_request(), Some(PREFERENCES_THEME));
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    let control = ui
        .find(selector::id(PREFERENCES_THEME))
        .expect("a control of that name is drawn")
        .bounds();
    let label = ui.find(LIGHT).expect("the theme is drawn").bounds();
    assert!(control.contains(label.center()), "{control:?} {label:?}");
}

#[test]
fn preferences_open_during_a_run_and_the_way_back_to_the_run_still_works() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let mut app = open(dir.path(), Arc::new(FakeMachine::new()), &[], Work::Manual);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("alpha"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::Navigate(Place::Preferences),
        ],
    );
    assert!(app.run().expect("a run").is_running());
    assert_eq!(app.place(), Place::Preferences);
    feed(
        &mut app,
        [
            Message::ThemeChosen(WindowTheme::Light),
            Message::Navigate(Place::Progress),
        ],
    );
    assert_eq!(app.place(), Place::Progress);
    assert_eq!(app.last_focus_request(), Some(PROGRESS_CONTROL));
    assert!(app.run().expect("a run").is_running());
}

/// The toolkit keeps focus by position in the tree, and the simulator builds a new tree for
/// every drawing, so it cannot follow focus from one drawing to the next. What is pinned
/// instead is what focus depends on: the box that appears adds no control and takes none away,
/// and every choice stays the control it was in the order Tab walks.
#[test]
fn the_box_that_says_a_theme_was_not_saved_moves_no_choice_in_the_order_of_tab() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join("config"), "in the way").unwrap();
    let mut app = on_preferences(dir.path());
    use_language("en");
    let mut ui = draw(&app, WINDOW);
    let before = page_controls(&mut ui);
    ui.click(LIGHT).expect("the theme is drawn");
    let _ = ui.tap_key(Key::Named(Named::Enter));
    let messages = ui.into_messages();
    assert_eq!(messages.len(), 2, "the click, then Enter: {messages:?}");

    feed(&mut app, messages);
    assert!(says(&app, "en", THEME_NOT_SAVED_EN));
    use_language("en");
    let after = page_controls(&mut draw(&app, WINDOW));
    assert_eq!(before.len(), 5, "two themes and three languages");
    assert_eq!(after.len(), before.len());
    assert_eq!(after[..2], before[..2], "the themes are where they were");
    for (was, is) in before[2..].iter().zip(&after[2..]) {
        assert!((was.x - is.x).abs() < 0.5 && (was.width - is.width).abs() < 0.5);
        assert!(is.y > was.y, "the languages make room for the box");
    }
}

// ---- The relay copy ---------------------------------------------------------------------

/// The command line of a relay copy, whose profile is written under `root` when `usable`.
fn relay_line(root: &Path, usable: bool) -> Vec<OsString> {
    let profile = root.join("handed.toml");
    if usable {
        std::fs::write(
            &profile,
            "name = \"selection-test\"\ndescription = \"handed over\"\n\n\
             [[applications]]\napp_id = \"alpha\"\nselected = true\n",
        )
        .unwrap();
    }
    vec![
        "--profile".into(),
        profile.into_os_string(),
        "--start".into(),
        "abc".into(),
    ]
}

#[test]
fn a_relay_copy_does_not_read_the_preferences() {
    let dir = TempDir::new().unwrap();
    let file = preferences_file(dir.path());
    let relay = relay_line(dir.path(), true);
    for bytes in [&b"theme = \"light\"\nlanguage = \"fr\"\n"[..], b"theme = "] {
        write_preferences(dir.path(), bytes);
        assert_eq!(Opening::read(&relay, Some(&file)), Opening::default());
    }

    let mut told = relay;
    told.extend(line(&["--language", "fr", "--theme", "light"]));
    let opening = Opening::read(&told, Some(&file));
    assert_eq!(opening.theme, WindowTheme::Light);
    assert_eq!(opening.language, Some(WindowLanguage::French));
    assert_eq!(opening.saved_language, Some(WindowLanguage::French));
    assert_eq!(opening.trouble, None);
}

#[test]
fn a_relay_copy_writes_nothing_whatever_it_is_told() {
    let _turn = turn();
    for (elevated, usable) in [(true, true), (false, true), (true, false)] {
        for present in [true, false] {
            let case = format!("elevated {elevated}, usable {usable}, present {present}");
            let dir = TempDir::new().unwrap();
            let bytes: &[u8] = b"theme = \"dracula\"\n";
            if present {
                write_preferences(dir.path(), bytes);
            }
            let mut machine = FakeMachine::new();
            machine.elevated = elevated;
            let relay = relay_line(dir.path(), usable);
            let mut app = open(dir.path(), Arc::new(machine), &relay, Work::Inline);
            let before = listing(dir.path());

            choose_both(&mut app);
            feed(&mut app, [Message::LanguageChosen(None)]);
            assert_eq!(listing(dir.path()), before, "{case}");
            assert_eq!(view::theme(&app), Theme::Dracula, "{case}");
            if present {
                assert_eq!(
                    std::fs::read(preferences_file(dir.path())).unwrap(),
                    bytes,
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn the_preferences_of_a_relay_copy_open_say_why_and_offer_no_choice_to_the_keyboard() {
    let _turn = turn();
    for (elevated, usable) in [(true, true), (false, true), (true, false)] {
        let case = format!("elevated {elevated}, usable {usable}");
        let dir = TempDir::new().unwrap();
        write_preferences(dir.path(), b"theme = ");
        let mut machine = FakeMachine::new();
        machine.elevated = elevated;
        let relay = relay_line(dir.path(), usable);
        let mut app = open(dir.path(), Arc::new(machine), &relay, Work::Inline);
        assert!(app.can_open(Place::Preferences), "{case}");
        feed(&mut app, [Message::Navigate(Place::Preferences)]);
        assert_eq!(app.place(), Place::Preferences, "{case}");
        assert_ne!(app.last_focus_request(), Some(PREFERENCES_THEME), "{case}");
        assert!(says(&app, "en", RELAY_EN), "{case}");
        assert!(says(&app, "fr", RELAY_FR), "{case}");
        assert!(!says(&app, "en", UNREADABLE_EN), "{case}");
        assert!(!says(&app, "en", LANGUAGE_NOTE_EN), "{case}");

        use_language("en");
        let mut ui = draw(&app, WINDOW);
        assert!(page_controls(&mut ui).is_empty(), "{case}");
        for label in [DARK, LIGHT, WINDOWS, "English", FRENCH] {
            ui.click(label).expect("the choice is drawn");
        }
        let messages = ui.into_messages();
        assert!(messages.is_empty(), "{case}: {messages:?}");
    }
}

/// The look the relay is given by a window that shows `theme` and `language` while its file
/// holds the other ones.
fn relayed_look(theme: WindowTheme, language: WindowLanguage, extra: &[&str]) -> Vec<Look> {
    let other_theme = match theme {
        WindowTheme::Dracula => WindowTheme::Light,
        WindowTheme::Light => WindowTheme::Dracula,
    };
    let other_language = match language {
        WindowLanguage::English => WindowLanguage::French,
        WindowLanguage::French => WindowLanguage::English,
    };
    let dir = TempDir::new().unwrap();
    write_preferences(
        dir.path(),
        format!(
            "theme = \"{}\"\nlanguage = \"{}\"\n",
            other_theme.as_str(),
            other_language.as_str()
        )
        .as_bytes(),
    );
    let mut machine = FakeMachine::new();
    machine.elevated = false;
    let machine = Arc::new(machine);
    let mut arguments = line(&["--theme", theme.as_str()]);
    arguments.extend(line(extra));
    let mut app = open(dir.path(), Arc::clone(&machine), &arguments, Work::Inline);
    use_language(language.as_str());
    feed(
        &mut app,
        [
            Message::Toggled(app_id("alpha"), true),
            Message::ReviewPlan,
            Message::StartRun,
        ],
    );
    use_language("en");
    machine.relaunched_looks.lock().unwrap().clone()
}

#[test]
fn the_relay_is_given_the_language_and_the_theme_on_screen_and_not_the_saved_ones() {
    let _turn = turn();
    for theme in WindowTheme::ALL {
        for language in WindowLanguage::ALL {
            assert_eq!(
                relayed_look(theme, language, &[]),
                [Look {
                    language: Some(language),
                    theme,
                }]
            );
        }
    }
}

#[test]
fn an_unknown_value_of_the_command_line_never_reaches_the_relay() {
    let _turn = turn();
    let looks = relayed_look(
        WindowTheme::Light,
        WindowLanguage::English,
        &["--language", "tlh\" --start other"],
    );
    assert_eq!(
        looks,
        [Look {
            language: Some(WindowLanguage::English),
            theme: WindowTheme::Light,
        }]
    );
    let parameters = relaunch_parameters(
        Path::new("selection.toml"),
        "abc",
        OperationKind::Install,
        looks[0],
    );
    assert!(!parameters.contains("tlh"), "{parameters}");
    assert!(!parameters.contains("other"), "{parameters}");
}

// ---- The command line -------------------------------------------------------------------

/// What every reader finds on one command line.
#[derive(Debug, PartialEq)]
struct Read {
    profile: Option<PathBuf>,
    digest: Option<String>,
    language: Option<WindowLanguage>,
    theme: Option<WindowTheme>,
    update: bool,
}

fn read_all(arguments: &[OsString]) -> Read {
    let arguments = || arguments.iter().cloned();
    Read {
        profile: profile_argument(arguments()),
        digest: start_argument(arguments()),
        language: language_argument(arguments()),
        theme: theme_argument(arguments()),
        update: update_requested(arguments()),
    }
}

const OPTIONS: [&[&str]; 5] = [
    &["--profile", "a.toml"],
    &["--start", "abc"],
    &["--language", "fr"],
    &["--theme", "light"],
    &["--update"],
];

/// Every order the given options can be written in.
fn orders(options: &[&'static [&'static str]]) -> Vec<Vec<&'static str>> {
    if options.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (index, first) in options.iter().enumerate() {
        let mut others = options.to_vec();
        others.remove(index);
        for rest in orders(&others) {
            all.push(first.iter().copied().chain(rest).collect());
        }
    }
    all
}

#[test]
fn every_reader_finds_its_own_option_in_every_order() {
    let all = orders(&OPTIONS);
    assert_eq!(all.len(), 120);
    for order in all {
        assert_eq!(
            read_all(&line(&order)),
            Read {
                profile: Some(PathBuf::from("a.toml")),
                digest: Some("abc".to_owned()),
                language: Some(WindowLanguage::French),
                theme: Some(WindowTheme::Light),
                update: true,
            },
            "{order:?}"
        );
    }
}

#[test]
fn no_reader_takes_the_value_of_another_option_for_its_own_option() {
    for valued in &OPTIONS[..4] {
        for other in OPTIONS.iter().filter(|other| other[0] != valued[0]) {
            let mut arguments = vec![valued[0]];
            arguments.extend_from_slice(other);
            let found = read_all(&line(&arguments));
            let taken = match other[0] {
                "--profile" => found.profile.is_some(),
                "--start" => found.digest.is_some(),
                "--language" => found.language.is_some(),
                "--theme" => found.theme.is_some(),
                _ => found.update,
            };
            assert!(!taken, "{arguments:?}: {found:?}");
        }
    }
}

#[test]
fn a_value_outside_the_closed_set_is_ignored() {
    for value in ["", "tlh", "FR", "Light", "solarized", "light --update"] {
        let arguments = line(&["--language", value, "--theme", value]);
        assert_eq!(language_argument(arguments.clone()), None, "{value:?}");
        assert_eq!(theme_argument(arguments), None, "{value:?}");
    }
}

#[cfg(windows)]
#[test]
fn a_value_that_is_not_unicode_is_ignored() {
    use std::os::windows::ffi::OsStringExt;

    let broken = OsString::from_wide(&[0xd800]);
    let arguments = vec![
        OsString::from("--language"),
        broken.clone(),
        OsString::from("--theme"),
        broken,
    ];
    assert_eq!(language_argument(arguments.clone()), None);
    assert_eq!(theme_argument(arguments), None);
}

/// The arguments Windows would make of `parameters`, for the quoting the relay uses.
fn split(parameters: &str) -> Vec<OsString> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in parameters.chars() {
        match character {
            '"' => quoted = !quoted,
            ' ' if !quoted => arguments.push(OsString::from(std::mem::take(&mut current))),
            other => current.push(other),
        }
    }
    arguments.push(OsString::from(current));
    arguments
}

#[test]
fn every_reader_reads_back_what_the_relay_writes() {
    let profile = Path::new("C:\\Users\\Jane Doe\\--theme light.toml");
    for kind in [OperationKind::Install, OperationKind::Update] {
        for language in [
            None,
            Some(WindowLanguage::English),
            Some(WindowLanguage::French),
        ] {
            for theme in WindowTheme::ALL {
                let look = Look { language, theme };
                let parameters = relaunch_parameters(profile, "abc", kind, look);
                assert_eq!(
                    read_all(&split(&parameters)),
                    Read {
                        profile: Some(profile.to_path_buf()),
                        digest: Some("abc".to_owned()),
                        language,
                        theme: Some(theme),
                        update: kind == OperationKind::Update,
                    },
                    "{parameters}"
                );
            }
        }
    }
}

// ---- The language -----------------------------------------------------------------------

#[test]
fn the_command_line_wins_over_the_file_the_file_over_windows_and_windows_over_english() {
    let _turn = turn();
    let dir = TempDir::new().unwrap();
    let file = preferences_file(dir.path());
    let desktop = |tag: &str| vec![tag.parse::<LanguageIdentifier>().unwrap()];
    let shown = |arguments: &[&str], windows: &str| {
        let opening = Opening::read(&line(arguments), Some(&file));
        select_from(opening.language, desktop(windows));
        current_language()
    };

    assert_eq!(shown(&[], "fr"), "fr", "Windows, with nothing else");
    assert_eq!(
        shown(&[], "de"),
        "en",
        "English, when Windows asks for another"
    );

    write_preferences(dir.path(), b"language = \"fr\"\n");
    assert_eq!(shown(&[], "en"), "fr", "the file over Windows");
    assert_eq!(
        shown(&["--language", "en"], "fr"),
        "en",
        "the command line over the file"
    );
    let told = Opening::read(&line(&["--language", "en"]), Some(&file));
    assert_eq!(
        told.saved_language,
        Some(WindowLanguage::French),
        "the page still marks what is saved"
    );
    use_language("en");
}

#[test]
fn the_languages_that_can_be_chosen_are_the_languages_the_product_ships() {
    let tags: Vec<&str> = WindowLanguage::ALL
        .into_iter()
        .map(WindowLanguage::as_str)
        .collect();
    assert_eq!(tags, winforge_i18n::SUPPORTED_LANGUAGES);
}
