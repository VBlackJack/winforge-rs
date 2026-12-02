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

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use winforge_i18n::{
    ASSETS_DIR, CheckError, FALLBACK_LANGUAGE, GapKind, SUPPORTED_LANGUAGES, find_gaps,
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A throwaway `i18n` directory, removed when dropped.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir()
            .join(format!("winforge-i18n-test-{}-{id}", std::process::id()))
            .join(ASSETS_DIR);
        fs::create_dir_all(&root).expect("the temporary directory is writable");
        Self { root }
    }

    fn with(self, language: &str, name: &str, text: &str) -> Self {
        let dir = self.root.join(language);
        fs::create_dir_all(&dir).expect("the temporary directory is writable");
        fs::write(dir.join(format!("{name}.ftl")), text).expect("the fixture is writable");
        self
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(parent) = self.root.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

#[test]
fn the_constants_agree() {
    assert_eq!(SUPPORTED_LANGUAGES, ["en", "fr"]);
    assert_eq!(SUPPORTED_LANGUAGES[0], FALLBACK_LANGUAGE);
    assert_eq!(ASSETS_DIR, "i18n");
}

#[test]
fn identical_keys_and_variables_are_clean() {
    let fixture = Fixture::new()
        .with("en", "app", "hello = Hello { $name }\nbye = Bye\n")
        .with("fr", "app", "hello = Bonjour { $name }\nbye = Au revoir\n");
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    assert!(report.gaps.is_empty(), "{report}");
    assert!(report.is_clean());
}

#[test]
fn a_key_missing_from_a_translation_is_allowed() {
    let fixture = Fixture::new()
        .with("en", "app", "hello = Hello\nbye = Bye\n")
        .with("fr", "app", "hello = Bonjour\n");
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    assert!(report.is_clean(), "{report}");
    assert!(report.defects().is_empty());
    let untranslated = report.untranslated();
    assert_eq!(untranslated.len(), 1);
    assert_eq!(untranslated[0].key, "bye");
    assert_eq!(untranslated[0].kind, GapKind::Missing);
}

#[test]
fn a_whole_translation_file_missing_is_allowed() {
    let fixture = Fixture::new()
        .with("en", "app", "hello = Hello\n")
        .with("fr", "other", "x = y\n")
        .with("en", "other", "x = y\n");
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    assert!(report.is_clean(), "{report}");
    assert_eq!(report.untranslated().len(), 1);
}

#[test]
fn a_key_missing_from_the_fallback_is_a_defect() {
    let fixture = Fixture::new().with("en", "app", "hello = Hello\n").with(
        "fr",
        "app",
        "hello = Bonjour\norphan = Orpheline\n",
    );
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    let defects = report.defects();
    assert_eq!(defects.len(), 1);
    assert_eq!(defects[0].key, "orphan");
    assert_eq!(defects[0].language, "fr");
    assert_eq!(defects[0].kind, GapKind::Extra);
    assert!(report.to_string().contains("orphan"), "{report}");
}

#[test]
fn a_translation_missing_a_variable_is_a_defect() {
    let fixture = Fixture::new()
        .with("en", "app", "hello = Hello { $name }\n")
        .with("fr", "app", "hello = Bonjour\n");
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    let defects = report.defects();
    assert_eq!(defects.len(), 1);
    assert!(matches!(
        &defects[0].kind,
        GapKind::Variables { expected, found } if expected.contains("name") && found.is_empty()
    ));
    assert!(report.to_string().contains("hello"), "{report}");
}

#[test]
fn a_translation_with_an_extra_variable_is_a_defect() {
    let fixture = Fixture::new().with("en", "app", "hello = Hello\n").with(
        "fr",
        "app",
        "hello = Bonjour { $name }\n",
    );
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    let defects = report.defects();
    assert_eq!(defects.len(), 1);
    assert!(matches!(
        &defects[0].kind,
        GapKind::Variables { expected, found } if expected.is_empty() && found.contains("name")
    ));
}

#[test]
fn variables_inside_selectors_and_attributes_are_compared() {
    let fixture = Fixture::new()
        .with(
            "en",
            "app",
            "count = { $n ->\n    [one] One item\n   *[other] { $n } items\n}\n\
             button = Go\n    .title = Go to { $place }\n",
        )
        .with(
            "fr",
            "app",
            "count = { $n ->\n    [one] Un element\n   *[other] { $n } elements\n}\n\
             button = Aller\n    .title = Aller\n",
        );
    let report = find_gaps(fixture.path()).expect("the fixture parses");
    let defects = report.defects();
    assert_eq!(defects.len(), 1);
    assert_eq!(defects[0].key, "button");
}

#[test]
fn a_syntax_error_is_reported_with_its_file() {
    let fixture = Fixture::new().with("en", "app", "hello = Hello\n").with(
        "fr",
        "app",
        "this is not fluent {\n",
    );
    let error = find_gaps(fixture.path()).expect_err("the file does not parse");
    assert!(matches!(error, CheckError::Parse { .. }), "{error}");
    assert!(error.to_string().contains("app.ftl"), "{error}");
}

#[test]
fn a_directory_without_the_fallback_language_is_refused() {
    let fixture = Fixture::new().with("fr", "app", "hello = Bonjour\n");
    let error = find_gaps(fixture.path()).expect_err("the fallback is absent");
    assert!(
        matches!(error, CheckError::MissingFallback { .. }),
        "{error}"
    );
}
