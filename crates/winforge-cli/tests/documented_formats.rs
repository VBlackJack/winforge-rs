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

//! The file formats the project documentation names.
//!
//! Every format number the program reads or writes is a `u32` constant whose name ends in
//! `_FORMAT`: `RECEIPT_FORMAT`, `SETTINGS_RECORD_FORMAT` and the others, with their `MIN_`
//! companions. `docs/format.md` describes those formats, and so does its French mirror,
//! `docs/fr/format.md`. A format added in the code and left out of either document is the
//! drift this guard exists to catch: it finds every such constant under `crates/*/src` and
//! refuses the run when one is not named in both documents.
//!
//! A constant whose type is not `u32` is not a file format and is not looked for. The time
//! pattern of a receipt (`MOMENT_FORMAT`) is a `&str` that says how a moment is printed, and
//! the pattern of a log file stamp is another.
//!
//! A name counts as mentioned only as a whole word: `MIN_RECEIPT_FORMAT` on a page does not
//! vouch for `RECEIPT_FORMAT`. Each document gets a report of its own and each report is
//! asserted on its own, so a French page that lacks a constant fails even when the English
//! page has it. Two further tests prove the check can fail: the matcher is run on texts built
//! to miss a name, and the scan must reach constants in more than one crate. A guard that
//! quietly reads one file, or one folder, and passes is the failure mode this project has
//! already measured.
//!
//! Nothing here uses a regular expression; every scan is done with `str` methods.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// The document that describes the formats, relative to the repository root.
const ENGLISH_DOCUMENT: &str = "docs/format.md";
/// Its French mirror.
const FRENCH_DOCUMENT: &str = "docs/fr/format.md";

/// The folder holding the crates, relative to the repository root.
const CRATES_ROOT: &str = "crates";
/// The folder of a crate whose sources are scanned.
const SOURCE_FOLDER: &str = "src";
/// The extension of a Rust source.
const SOURCE_EXTENSION: &str = "rs";

/// What ends the name of a format constant.
const NAME_SUFFIX: &str = "_FORMAT";
/// The type a format constant has.
const FORMAT_TYPE: &str = "u32";

/// Crates that must each hold at least one format constant, so that a walk that stopped at the
/// first crate is noticed.
const CRATES_THAT_DECLARE_FORMATS: [&str; 2] = ["winforge-core", "winforge-engine"];

/// One format constant, where it is declared.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Declaration {
    name: String,
    crate_name: String,
    file: PathBuf,
}

/// The repository root: from `crates/winforge-cli`, two levels up.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two levels under the repository root")
        .to_path_buf()
}

/// Every `.rs` file under `directory`, at any depth.
fn rust_files(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path
            .extension()
            .is_some_and(|extension| extension == SOURCE_EXTENSION)
        {
            found.push(path);
        }
    }
}

/// Removes a leading visibility, whatever its form: `pub`, `pub(crate)`, `pub(super)` or
/// `pub(in some::path)`.
fn without_visibility(line: &str) -> &str {
    let Some(rest) = line.strip_prefix("pub") else {
        return line;
    };
    if let Some(after) = rest.strip_prefix(char::is_whitespace) {
        return after.trim_start();
    }
    if let Some(inside) = rest.strip_prefix('(')
        && let Some((_, after)) = inside.split_once(')')
    {
        return after.trim_start();
    }
    line
}

/// The name of the format constant a line declares, when it declares one.
fn declared_format_name(line: &str) -> Option<&str> {
    let rest = without_visibility(line.trim_start()).strip_prefix("const ")?;
    let (name, after) = rest.split_once(':')?;
    let name = name.trim();
    let declared_type = after.trim_start().split(['=', ' ']).next()?;
    (name.ends_with(NAME_SUFFIX) && declared_type == FORMAT_TYPE).then_some(name)
}

/// Every format constant under `crates/*/src`. Two crates declaring one name are two entries.
fn format_constants(root: &Path) -> Vec<Declaration> {
    let mut found = Vec::new();
    let mut crates: Vec<PathBuf> = fs::read_dir(root.join(CRATES_ROOT))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    crates.sort();
    for crate_dir in crates {
        let sources = crate_dir.join(SOURCE_FOLDER);
        if !sources.is_dir() {
            continue;
        }
        let crate_name = crate_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap()
            .to_owned();
        let mut files = Vec::new();
        rust_files(&sources, &mut files);
        files.sort();
        for file in files {
            let text = fs::read_to_string(&file).unwrap();
            for line in text.lines() {
                if let Some(name) = declared_format_name(line) {
                    found.push(Declaration {
                        name: name.to_owned(),
                        crate_name: crate_name.clone(),
                        file: file.clone(),
                    });
                }
            }
        }
    }
    found
}

/// Whether `character` can be part of a Rust identifier.
fn is_identifier_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether `text` names `name` as a whole word: the characters on either side are not part of
/// an identifier, so `MIN_RECEIPT_FORMAT` does not name `RECEIPT_FORMAT`.
fn mentions(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + name.len()..].chars().next();
        !before.is_some_and(is_identifier_character) && !after.is_some_and(is_identifier_character)
    })
}

/// The report of one document: a line per declaration it does not name. Empty when it names
/// them all.
fn report_for(document: &str, text: &str, declarations: &[Declaration], root: &Path) -> String {
    let mut report = String::new();
    for declaration in declarations {
        if !mentions(text, &declaration.name) {
            let file = declaration
                .file
                .strip_prefix(root)
                .unwrap_or(&declaration.file);
            writeln!(
                report,
                "{} (declared in {}, {}) is not named in {document}",
                declaration.name,
                declaration.crate_name,
                file.display()
            )
            .unwrap();
        }
    }
    report
}

/// Reads a document by its path, failing loudly when it cannot be read.
fn read_document(root: &Path, relative: &str) -> String {
    let path = root.join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

#[test]
fn the_scan_reaches_the_constants_of_several_crates() {
    let constants = format_constants(&repository_root());
    for crate_name in CRATES_THAT_DECLARE_FORMATS {
        assert!(
            constants
                .iter()
                .any(|declaration| declaration.crate_name == crate_name),
            "no format constant found in {crate_name}: {constants:?}"
        );
    }
    assert!(
        constants
            .iter()
            .any(|declaration| declaration.name == "SETTINGS_RECORD_FORMAT"),
        "the scan missed a constant it must find: {constants:?}"
    );
}

#[test]
fn every_format_constant_is_named_in_the_english_document() {
    let root = repository_root();
    let constants = format_constants(&root);
    assert!(!constants.is_empty(), "the scan found no constant");
    let text = read_document(&root, ENGLISH_DOCUMENT);
    assert!(!text.trim().is_empty(), "{ENGLISH_DOCUMENT} is empty");
    let report = report_for(ENGLISH_DOCUMENT, &text, &constants, &root);
    assert!(report.is_empty(), "\n{report}");
}

#[test]
fn every_format_constant_is_named_in_the_french_mirror() {
    let root = repository_root();
    let constants = format_constants(&root);
    assert!(!constants.is_empty(), "the scan found no constant");
    let text = read_document(&root, FRENCH_DOCUMENT);
    assert!(!text.trim().is_empty(), "{FRENCH_DOCUMENT} is empty");
    // A mirror that is a copy of the original is no mirror: the page must be another text.
    assert_ne!(
        text,
        read_document(&root, ENGLISH_DOCUMENT),
        "{FRENCH_DOCUMENT} is a copy of {ENGLISH_DOCUMENT}"
    );
    let report = report_for(FRENCH_DOCUMENT, &text, &constants, &root);
    assert!(report.is_empty(), "\n{report}");
}

#[test]
fn a_document_that_lacks_a_constant_is_reported_for_that_document_alone() {
    let root = repository_root();
    let declarations = [Declaration {
        name: "RECEIPT_FORMAT".to_owned(),
        crate_name: "winforge-core".to_owned(),
        file: root.join("crates/winforge-core/src/receipt.rs"),
    }];
    let complete = "The receipt format is `RECEIPT_FORMAT`.";
    // Only the companion is named: it must not vouch for the constant.
    let companion_only = "The oldest is `MIN_RECEIPT_FORMAT`, and the other is RECEIPT_FORMATS.";
    assert!(report_for("english", complete, &declarations, &root).is_empty());
    let report = report_for("french", companion_only, &declarations, &root);
    assert!(report.contains("RECEIPT_FORMAT"), "{report}");
    assert!(report.contains("not named in french"), "{report}");
    assert!(!report.contains("english"), "{report}");
    assert!(report_for("empty", "", &declarations, &root).contains("RECEIPT_FORMAT"));
}

#[test]
fn a_name_is_mentioned_only_as_a_whole_word() {
    assert!(mentions("`RECEIPT_FORMAT`", "RECEIPT_FORMAT"));
    assert!(mentions("RECEIPT_FORMAT", "RECEIPT_FORMAT"));
    assert!(mentions("a MIN_X_FORMAT and a X_FORMAT.", "X_FORMAT"));
    assert!(!mentions("MIN_RECEIPT_FORMAT", "RECEIPT_FORMAT"));
    assert!(!mentions("RECEIPT_FORMAT_2", "RECEIPT_FORMAT"));
    assert!(!mentions("", "RECEIPT_FORMAT"));
}

#[test]
fn a_line_is_read_as_a_format_constant_only_when_it_is_one() {
    for (line, expected) in [
        ("pub const RECEIPT_FORMAT: u32 = 2;", Some("RECEIPT_FORMAT")),
        (
            "    pub(crate) const MIN_X_FORMAT: u32 = 1;",
            Some("MIN_X_FORMAT"),
        ),
        ("pub(super) const A_FORMAT: u32 = 1;", Some("A_FORMAT")),
        (
            "pub(in crate::archive) const B_FORMAT: u32 = 1;",
            Some("B_FORMAT"),
        ),
        ("const C_FORMAT: u32 = 1;", Some("C_FORMAT")),
        ("const MOMENT_FORMAT: &str = \"%Y\";", None),
        ("// const A_FORMAT: u32 = 1;", None),
        ("pub const LIMIT: u32 = 1;", None),
        ("pub(crate fn D_FORMAT: u32", None),
    ] {
        assert_eq!(declared_format_name(line), expected, "{line}");
    }
}
