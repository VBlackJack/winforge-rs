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

use std::path::Path;

use winforge_i18n::{ASSETS_DIR, SUPPORTED_LANGUAGES, find_gaps};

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
    winforge_gui::i18n::use_language("fr");
    assert_eq!(winforge_gui::i18n::current_language(), "fr");
    let french = winforge_gui::texts::source_label(winforge_core::source::SourceKind::Direct);
    assert_eq!(french, "téléchargement chez l'éditeur");
    winforge_gui::i18n::use_language("en");
    let english = winforge_gui::texts::source_label(winforge_core::source::SourceKind::Direct);
    assert_eq!(english, "download from the vendor");
}
