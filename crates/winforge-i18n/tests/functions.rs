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

use winforge_i18n::{ASSETS_DIR, find_function_references};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A throwaway `i18n` directory, removed when dropped.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir()
            .join(format!(
                "winforge-i18n-functions-{}-{id}",
                std::process::id()
            ))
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
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(parent) = self.root.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

fn functions_in(text: &str) -> Vec<(String, String)> {
    let fixture = Fixture::new().with("en", "app", text);
    find_function_references(&fixture.root)
        .expect("the fixture parses")
        .references
        .into_iter()
        .map(|reference| (reference.key, reference.function))
        .collect()
}

#[test]
fn a_function_call_is_refused_whatever_its_name() {
    assert_eq!(
        functions_in(
            "size = { NUMBER($value, maximumFractionDigits: 1) } B
"
        ),
        [("size".to_owned(), "NUMBER".to_owned())]
    );
    assert_eq!(
        functions_in(
            "when = { DATETIME($moment) }
"
        ),
        [("when".to_owned(), "DATETIME".to_owned())]
    );
}

#[test]
fn a_blank_before_the_parenthesis_does_not_hide_a_call() {
    assert_eq!(
        functions_in(
            "size = { NUMBER ($value) } B
"
        ),
        [("size".to_owned(), "NUMBER".to_owned())]
    );
}

#[test]
fn a_call_inside_a_selector_a_variant_an_attribute_or_a_term_is_found() {
    let source = [
        "count = { NUMBER($n) ->",
        "    [one] one",
        "   *[other] { NUMBER($n) } others",
        "}",
        "tip = Tip",
        "    .hint = { NUMBER($n) }",
        "-brand = { DATETIME($n) }",
        "",
    ]
    .join(
        "
",
    );
    let found = functions_in(&source);
    let keys: Vec<&str> = found.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["-brand", "count", "tip"]);
}

#[test]
fn ordinary_text_that_looks_like_a_call_is_not_one() {
    assert!(
        functions_in(
            "note = The NUMBER( of items and DATETIME( are text
"
        )
        .is_empty()
    );
    assert!(
        functions_in(
            "size = { $whole }.{ $fraction } MiB
"
        )
        .is_empty()
    );
}

#[test]
fn a_clean_directory_lists_the_files_it_read() {
    let fixture = Fixture::new()
        .with(
            "en",
            "app",
            "hello = Hello
",
        )
        .with(
            "fr",
            "app",
            "hello = Bonjour
",
        );
    let scan = find_function_references(&fixture.root).expect("the fixture parses");
    assert!(scan.is_clean(), "{scan}");
    assert_eq!(scan.scanned.len(), 2);
}

/// Every `crates/*/i18n` directory of the workspace, found from the workspace root so that a
/// crate added later is covered without anyone remembering to opt it in.
fn workspace_i18n_dirs() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("this crate is inside the crates directory")
        .to_owned();
    let mut dirs: Vec<PathBuf> = fs::read_dir(&crates)
        .expect("the crates directory is readable")
        .map(|entry| entry.expect("an entry is readable").path().join(ASSETS_DIR))
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// Every `.ftl` file two levels under `dir`, found without the code under test.
fn ftl_files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for language in fs::read_dir(dir).expect("the directory is readable") {
        let language = language.expect("an entry is readable").path();
        if !language.is_dir() {
            continue;
        }
        for file in fs::read_dir(&language).expect("the directory is readable") {
            let file = file.expect("an entry is readable").path();
            if file.extension().is_some_and(|extension| extension == "ftl") {
                files.push(file);
            }
        }
    }
    files.sort();
    files
}

#[test]
fn no_crate_of_the_workspace_calls_a_fluent_function() {
    let dirs = workspace_i18n_dirs();
    assert!(
        dirs.len() >= 2,
        "expected the CLI and GUI i18n directories, found {dirs:?}"
    );
    for dir in dirs {
        let expected = ftl_files_under(&dir);
        assert!(
            !expected.is_empty(),
            "{} holds no Fluent file",
            dir.display()
        );
        let scan = find_function_references(&dir).expect("the files parse");
        let mut scanned = scan.scanned.clone();
        scanned.sort();
        assert_eq!(
            scanned,
            expected,
            "the scan of {} did not reach every Fluent file",
            dir.display()
        );
        assert!(scan.is_clean(), "{scan}");
    }
}
