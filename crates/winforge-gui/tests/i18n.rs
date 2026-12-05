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

//! The window's texts: every language has every key, with the same variables.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use winforge_i18n::{ASSETS_DIR, SUPPORTED_LANGUAGES, find_gaps, message_variables};

/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn i18n_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(ASSETS_DIR)
}

#[test]
fn no_language_lacks_a_key_or_names_other_variables() {
    let report = find_gaps(&i18n_dir()).expect("the Fluent files parse");
    assert!(report.is_clean(), "{report}");
}

#[test]
fn every_key_is_translated_into_every_language() {
    let report = find_gaps(&i18n_dir()).expect("the Fluent files parse");
    let untranslated: Vec<String> = report
        .untranslated()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(untranslated.is_empty(), "{}", untranslated.join("\n"));
}

#[test]
fn each_supported_language_has_a_file_of_its_own() {
    for language in SUPPORTED_LANGUAGES {
        let file = i18n_dir().join(language).join("winforge-gui.ftl");
        assert!(file.is_file(), "{} is missing", file.display());
    }
}

#[test]
fn french_is_shown_when_it_is_asked_for_and_english_comes_back() {
    let _turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    winforge_gui::i18n::use_language("fr");
    assert_eq!(winforge_gui::i18n::current_language(), "fr");
    let french = winforge_gui::texts::source_label(winforge_core::source::SourceKind::Direct);
    assert_eq!(french, "téléchargement chez l'éditeur");
    winforge_gui::i18n::use_language("en");
    let english = winforge_gui::texts::source_label(winforge_core::source::SourceKind::Direct);
    assert_eq!(english, "download from the vendor");
}

const KIBI: u64 = 1024;

#[test]
fn every_size_band_is_rendered_in_both_languages() {
    let _turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let cases: [(u64, &str, &str); 8] = [
        (0, "0 B", "0 o"),
        (1023, "1023 B", "1023 o"),
        (KIBI, "1.0 KiB", "1,0 Kio"),
        (1536, "1.5 KiB", "1,5 Kio"),
        (4_300_000, "4.1 MiB", "4,1 Mio"),
        (KIBI * KIBI * KIBI * 3 / 2, "1.5 GiB", "1,5 Gio"),
        (KIBI * KIBI * KIBI * 1000, "1000.0 GiB", "1000,0 Gio"),
        (KIBI * KIBI * KIBI * 2048, "2048.0 GiB", "2048,0 Gio"),
    ];
    for (language, english) in [("en", true), ("fr", false)] {
        winforge_gui::i18n::use_language(language);
        for (bytes, en, fr) in cases {
            let expected = if english { en } else { fr };
            assert_eq!(
                winforge_gui::texts::size_text(bytes),
                expected,
                "{bytes} in {language}"
            );
        }
    }
    winforge_gui::i18n::use_language("en");
}

#[test]
fn the_unit_is_chosen_from_the_rounded_value() {
    let _turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    winforge_gui::i18n::use_language("en");
    let mebi = KIBI * KIBI;
    assert_eq!(winforge_gui::texts::size_text(KIBI), "1.0 KiB");
    assert_eq!(winforge_gui::texts::size_text(mebi - 1), "1.0 MiB");
    assert_eq!(winforge_gui::texts::size_text(mebi), "1.0 MiB");
    assert_eq!(winforge_gui::texts::size_text(mebi * KIBI - 1), "1.0 GiB");
    assert_eq!(winforge_gui::texts::size_text(mebi * KIBI), "1.0 GiB");
}

#[test]
fn no_key_renders_with_a_brace_left_in_any_language() {
    let _turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for language in SUPPORTED_LANGUAGES {
        let source = std::fs::read_to_string(i18n_dir().join(language).join("winforge-gui.ftl"))
            .expect("the Fluent file reads");
        let keys = message_variables(&source).expect("the Fluent file parses");
        winforge_gui::i18n::use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        for (key, variables) in &keys {
            // Zero, one and many: each plural category of a selector gets rendered.
            for stub in [0_i64, 1, 2] {
                // A number, never a string: Fluent matches variants on numbers only, and a
                // string would fall through to the default variant and hide a broken plural.
                let mut arguments = HashMap::new();
                for name in variables {
                    arguments.insert(name.as_str(), stub.into());
                }
                let rendered = winforge_gui::i18n::LOADER.get_args_concrete(key, arguments);
                assert!(
                    !rendered.contains('{'),
                    "{language}/{key} with {stub} renders {rendered:?}"
                );
            }
        }
    }
    winforge_gui::i18n::use_language("en");
}

/// Renders every message of every language with every variable stubbed, once as a number and
/// once as a string, so that a plural selector is exercised both ways and a variant that only
/// matches numbers cannot hide.
fn render_every_message(numbers: bool) -> Vec<(String, String, String)> {
    let mut rendered = Vec::new();
    for language in SUPPORTED_LANGUAGES {
        let source = std::fs::read_to_string(i18n_dir().join(language).join("winforge-gui.ftl"))
            .expect("the Fluent file reads");
        let keys = message_variables(&source).expect("the Fluent file parses");
        winforge_gui::i18n::use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        for (key, variables) in &keys {
            let mut arguments = HashMap::new();
            for name in variables {
                if numbers {
                    arguments.insert(name.as_str(), 2_i64.into());
                } else {
                    arguments.insert(name.as_str(), "stub".into());
                }
            }
            let text = winforge_gui::i18n::LOADER.get_args_concrete(key, arguments);
            rendered.push((language.to_owned(), key.clone(), text));
        }
    }
    rendered
}

#[test]
fn no_message_renders_an_unresolved_placeholder_or_a_missing_key() {
    let _turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for numbers in [true, false] {
        let rendered = render_every_message(numbers);
        assert!(
            rendered.len() > 2 * 100,
            "the sweep reached only {} messages",
            rendered.len()
        );
        for (language, key, text) in rendered {
            assert!(
                !text.contains('{') && !text.contains('}'),
                "{language}/{key} renders an unresolved placeholder: {text}"
            );
            assert!(
                !text.starts_with("No localization"),
                "{language}/{key} is not found: {text}"
            );
            assert!(
                !text.contains(['\u{2068}', '\u{2069}']),
                "{language}/{key} renders a bidirectional isolation mark: {text:?}"
            );
        }
    }
    winforge_gui::i18n::use_language("en");
}
