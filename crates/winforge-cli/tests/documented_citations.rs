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

//! The source citations the project documentation states.
//!
//! `docs/roadmap.md` and `docs/decisions.md` cite source lines in prose, as a backticked
//! `path:line` token. A citation that was true when it was written goes stale the day a line
//! is inserted above it. This test ties each in-scope citation to the text it points at and
//! refuses the document when the number no longer names that text.
//!
//! A marker is an HTML comment at the end of the document line that carries the citation:
//! `cite: path = anchor`. The path is relative to the repository root, as written in the
//! citation. The anchor is a literal substring of the cited line, possibly with leading
//! spaces, and it runs to the closing ` -->`, so it may contain quotation marks. An anchor
//! never contains two consecutive hyphens.
//!
//! The marker carries no line number, on purpose. A marker holding `path:line` would contain a
//! complete citation of its own, a scan of the raw line would find that citation inside the
//! marker, and every marker would vouch for itself whatever the prose said. Without a number
//! the marker cannot vouch for anything: the guard computes the line the anchor is on and
//! compares it with the number the prose states on the same document line.
//!
//! Everything rests on the anchor occurring exactly once in the whole raw text of the cited
//! file. With two occurrences the computed line is arbitrary, so the first test refuses an
//! anchor that is absent or repeated before the other tests rely on it. When no unique
//! substring exists on the cited line, the citation is reported and left unmarked; the
//! declaration above is never used instead, because it survives any rewrite of the body.
//!
//! What this guard does NOT do: it pins the line, not the claim. `docs/roadmap.md` cites
//! `crates/winforge-engine/src/durable.rs:53`, which is the line
//! `let temporary = path.with_extension("json.tmp");`, while the sentence's claim is about
//! the rename, which is on line 60. Deleting the rename leaves line 53 identical and every
//! test here stays green while the document states a property the code no longer has. Nothing
//! in this file can catch a claim that became false. (This very paragraph once rotted in that
//! blind spot: it described a function that has since been removed, at a line it never had.)
//!
//! Out of scope, and ignored by the scan: a path without the `crates/` or `xtask/` prefix, a
//! bare file name, a crate-local partial such as `src/i18n.rs:124`, a vendored path, a line
//! range such as `:93-94`, and a bare offset of a colon and digits with no path. Resolving
//! them needs a rule about how these documents are written, for example reading the nearest
//! full path above. That rule is an open question for the owner and this guard does not
//! settle it.
//!
//! The walk of unlisted documents covers every Markdown file of the repository, `README.md`
//! and `docs/fr/` included, except the folders `MARKDOWN_SKIPPED` names with a reason. A cite
//! marker in a document that `DOCUMENTS` does not list is reported, not ignored.
//!
//! The marker syntax cannot be quoted inside either document: the parser treats any literal
//! occurrence of it as a marker. Nothing here uses a regular expression; every scan is done
//! with `str` methods.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// The documents that carry cite markers, relative to the repository root.
const DOCUMENTS: [&str; 2] = [ROADMAP, DECISIONS];
const ROADMAP: &str = "docs/roadmap.md";
const DECISIONS: &str = "docs/decisions.md";

/// The folders at the repository root that the Markdown walk does not enter, each with the
/// reason. Nothing else is skipped: the walk covers the repository root and every folder
/// under it, so a marker in `docs/fr/` or in a README is found and refused instead of being
/// ignored.
const MARKDOWN_SKIPPED: [(&str, &str); 4] = [
    (".git", "version control internals, not documentation"),
    ("target", "build output, regenerated and never versioned"),
    (
        ".claude",
        "agent worktrees and settings: copies of the documents, never versioned",
    ),
    (
        "local",
        "private working notes, ignored by git and never published",
    ),
];

/// Documents the walk must reach: one nested under `docs/` and one at the repository root.
const REACHED_DOCUMENTS: [&str; 3] = [DECISIONS, "docs/fr/interface.md", "README.md"];

/// The marker that opens a citation anchor.
const MARKER: &str = "<!-- cite: ";
/// What closes a marker.
const MARKER_END: &str = " -->";
/// What separates the path from the anchor inside a marker.
const MARKER_SEPARATOR: &str = " = ";

/// The opening and closing of an HTML comment, used to blank comments out of a line.
const COMMENT_OPEN: &str = "<!--";
const COMMENT_CLOSE: &str = "-->";

/// The prefixes a path must start with for its citation to be in scope.
const IN_SCOPE_PREFIXES: [&str; 2] = ["crates/", "xtask/"];

/// How many markers each document carries. A marker that was deleted, renamed, added or moved
/// from one document to the other changes a number and fails the guard, so a citation cannot
/// silently leave it. Raise a number on purpose when a citation is newly marked.
const EXPECTED_ROADMAP_MARKERS: usize = 72;
const EXPECTED_DECISIONS_MARKERS: usize = 3;

/// The repository root: from `crates/winforge-cli`, two levels up.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two levels under the repository root")
        .to_owned()
}

fn read_text(relative: &str) -> String {
    let path = repository_root().join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is unreadable: {error}", path.display()))
}

/// The text of a cited file, or the reason it cannot be read, so a missing file is reported
/// by the test instead of aborting it.
fn try_read_text(relative: &str) -> Result<String, String> {
    let path = repository_root().join(relative);
    fs::read_to_string(&path).map_err(|error| format!("{} is unreadable: {error}", path.display()))
}

/// One marker found in a document.
struct Marker {
    file: String,
    line: usize,
    /// The whole document line the marker sits on.
    text: String,
    path: String,
    anchor: String,
}

/// Every marker of one document, in file order.
fn markers_in(file: &str) -> Vec<Marker> {
    let mut found = Vec::new();
    for (index, text) in read_text(file).lines().enumerate() {
        let line = index + 1;
        let mut rest = text;
        while let Some(start) = rest.find(MARKER) {
            let after = &rest[start + MARKER.len()..];
            let end = after
                .find(MARKER_END)
                .unwrap_or_else(|| panic!("{file}:{line}: a marker is not closed"));
            let (path, anchor) = after[..end]
                .split_once(MARKER_SEPARATOR)
                .unwrap_or_else(|| panic!("{file}:{line}: a marker is not `path = anchor`"));
            found.push(Marker {
                file: file.to_owned(),
                line,
                text: text.to_owned(),
                path: path.to_owned(),
                anchor: anchor.to_owned(),
            });
            rest = &after[end..];
        }
    }
    found
}

/// Every marker of every listed document.
fn all_markers() -> Vec<Marker> {
    DOCUMENTS.into_iter().flat_map(markers_in).collect()
}

/// The line with every HTML comment span removed, so the text of a marker can never be read
/// as a citation. A comment that is never closed drops the rest of the line.
fn without_comments(line: &str) -> String {
    let mut kept = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(COMMENT_OPEN) {
        kept.push_str(&rest[..start]);
        let after = &rest[start + COMMENT_OPEN.len()..];
        match after.find(COMMENT_CLOSE) {
            Some(end) => rest = &after[end + COMMENT_CLOSE.len()..],
            None => return kept,
        }
    }
    kept.push_str(rest);
    kept
}

/// The in-scope citation a backticked token states, as its path and line number. The token is
/// split at its last colon: the suffix must be non-empty digits, and the path must start with
/// an in-scope prefix and contain a dot. Anything else, a range or a bare offset included, is
/// out of scope.
fn parse_citation(token: &str) -> Option<(String, usize)> {
    let (path, number) = token.rsplit_once(':')?;
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let in_scope = IN_SCOPE_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
        && path.contains('.');
    if !in_scope {
        return None;
    }
    Some((path.to_owned(), number.parse().ok()?))
}

/// Every in-scope prose citation on one document line, comments removed, tokens delimited by
/// a closed pair of backticks only.
fn citations_on(line: &str) -> Vec<(String, usize)> {
    let stripped = without_comments(line);
    let segments: Vec<&str> = stripped.split('`').collect();
    segments
        .iter()
        .enumerate()
        .filter(|(index, _)| index % 2 == 1 && index + 1 < segments.len())
        .filter_map(|(_, token)| parse_citation(token))
        .collect()
}

/// The 1-based line of every non-overlapping occurrence of the anchor in the raw text.
fn anchor_lines(text: &str, anchor: &str) -> Vec<usize> {
    text.match_indices(anchor)
        .map(|(offset, _)| text[..offset].matches('\n').count() + 1)
        .collect()
}

/// Every `.md` file of the repository outside `MARKDOWN_SKIPPED`, recursively, as a path
/// relative to the repository root with `/` separators, sorted. The same walk as the one in
/// `documented_figures.rs`, written out again here so the two guards stay independent.
fn document_files() -> Vec<String> {
    fn walk(directory: &Path, root: &Path, found: &mut Vec<String>) {
        let entries = fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()));
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .expect("a walked path is under the repository root")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if !MARKDOWN_SKIPPED.iter().any(|(name, _)| *name == relative) {
                    walk(&path, root, found);
                }
            } else if path.extension().is_some_and(|extension| extension == "md") {
                found.push(relative);
            }
        }
    }
    let root = repository_root();
    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    found.sort();
    found
}

#[test]
fn every_anchor_occurs_exactly_once_in_its_cited_file() {
    let mut report = String::new();
    for marker in &all_markers() {
        let place = format!("{}:{}", marker.file, marker.line);
        let text = match try_read_text(&marker.path) {
            Ok(text) => text,
            Err(reason) => {
                let _ = writeln!(report, "{place} cites a file that cannot be read: {reason}");
                continue;
            }
        };
        let lines = anchor_lines(&text, &marker.anchor);
        if lines.len() != 1 {
            let _ = writeln!(
                report,
                "{place}: the anchor `{}` occurs {} times in {} (lines {lines:?}), it must \
                 occur exactly once",
                marker.anchor,
                lines.len(),
                marker.path
            );
        }
    }
    assert!(
        report.is_empty(),
        "citation anchors that are absent or ambiguous:\n{report}"
    );
}

#[test]
fn every_citation_names_the_line_its_anchor_is_on() {
    let mut report = String::new();
    for marker in &all_markers() {
        // A missing file or a non-unique anchor is reported by the first test, which this
        // one relies on: with no single line there is nothing to compare.
        let Ok(text) = try_read_text(&marker.path) else {
            continue;
        };
        let [actual] = anchor_lines(&text, &marker.anchor)[..] else {
            continue;
        };
        let stated: Vec<usize> = citations_on(&marker.text)
            .into_iter()
            .filter(|(path, _)| *path == marker.path)
            .map(|(_, number)| number)
            .collect();
        if !stated.is_empty() && !stated.contains(&actual) {
            let _ = writeln!(
                report,
                "{}:{} cites {} at line {stated:?}, but its anchor is on line {actual}",
                marker.file, marker.line, marker.path
            );
        }
    }
    assert!(
        report.is_empty(),
        "documented citations went stale, fix the number in the sentence:\n{report}"
    );
}

#[test]
fn every_marker_finds_its_citation_and_every_citation_its_marker() {
    let mut report = String::new();
    let mut by_line: BTreeMap<(&str, usize), Vec<&str>> = BTreeMap::new();
    let markers = all_markers();
    for marker in &markers {
        by_line
            .entry((marker.file.as_str(), marker.line))
            .or_default()
            .push(marker.path.as_str());
        let cited = citations_on(&marker.text);
        if !cited.iter().any(|(path, _)| *path == marker.path) {
            let _ = writeln!(
                report,
                "{}:{} has a marker for {} but no prose citation of that path on the line",
                marker.file, marker.line, marker.path
            );
        }
    }
    for file in DOCUMENTS {
        for (index, text) in read_text(file).lines().enumerate() {
            let line = index + 1;
            let marked = by_line.get(&(file, line));
            for (path, number) in citations_on(text) {
                if !marked.is_some_and(|paths| paths.contains(&path.as_str())) {
                    let _ = writeln!(
                        report,
                        "{file}:{line} cites {path}:{number} with no marker for {path} on the line"
                    );
                }
            }
        }
    }
    assert!(
        report.is_empty(),
        "markers and prose citations do not match, add or fix the marker:\n{report}"
    );
}

#[test]
fn the_documents_carry_the_expected_number_of_markers() {
    for (file, expected) in [
        (ROADMAP, EXPECTED_ROADMAP_MARKERS),
        (DECISIONS, EXPECTED_DECISIONS_MARKERS),
    ] {
        assert_eq!(
            markers_in(file).len(),
            expected,
            "{file}: a marker was renamed, deleted, added or moved"
        );
    }
}

#[test]
fn no_document_outside_the_list_carries_a_marker() {
    let files = document_files();
    // The walk is recursive and starts at the repository root: a document two folders down and
    // one at the root must be among those read, or a guard that stopped early would pass
    // while reading almost nothing.
    for expected in REACHED_DOCUMENTS {
        assert!(
            files.iter().any(|file| file == expected),
            "the Markdown walk did not reach {expected}"
        );
    }
    for (name, _) in MARKDOWN_SKIPPED {
        assert!(
            !files
                .iter()
                .any(|file| file.starts_with(&format!("{name}/"))),
            "the Markdown walk entered the skipped folder {name}"
        );
    }
    let unlisted: Vec<String> = files
        .iter()
        .filter(|file| !DOCUMENTS.contains(&file.as_str()))
        .filter(|file| read_text(file).contains(MARKER))
        .cloned()
        .collect();
    assert!(
        unlisted.is_empty(),
        "cite markers in a document that DOCUMENTS does not list, add it with its count: \
         {unlisted:#?}"
    );
}
