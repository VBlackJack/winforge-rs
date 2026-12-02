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

use xtask::typography::{REFUSED, check_text, scan};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A throwaway directory tree, removed when dropped.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("xtask-typography-{}-{id}", std::process::id()));
        fs::create_dir_all(&root).expect("the temporary directory is writable");
        Self { root }
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("a fixture path has a parent"))
            .expect("the temporary directory is writable");
        fs::write(&path, text).expect("the fixture is writable");
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits inside the workspace")
        .to_owned()
}

#[test]
fn a_planted_violation_is_found_with_its_location() {
    let tree = Tree::new();
    let planted = tree.write("docs/guide.md", "first line\nsecond \u{2014} line\n");
    let result = scan(&tree.root).expect("the tree is readable");
    assert_eq!(result.findings.len(), 1);
    let finding = &result.findings[0];
    assert_eq!(finding.path, planted);
    assert_eq!(finding.line, 2);
    assert_eq!(finding.character, '\u{2014}');
    assert_eq!(finding.name, "em dash");
    assert_eq!(finding.replacement, "-");
}

#[test]
fn every_hit_is_its_own_finding() {
    let tree = Tree::new();
    tree.write("a.toml", "x = \"\u{201C}a\u{201D}\"\n");
    let result = scan(&tree.root).expect("the tree is readable");
    assert_eq!(result.findings.len(), 2);
}

#[test]
fn arrows_accents_and_box_drawing_are_accepted() {
    let tree = Tree::new();
    tree.write(
        "docs/fr/guide.md",
        "Étape 1 \u{2192} étape 2 \u{2713} \u{2705}\n\
         Une phrase française : où l'élève, déjà prêt, finit l'été.\n\
         \u{250C}\u{2500}\u{2500}\u{252C}\u{2500}\u{2500}\u{2510}\n\
         \u{2502} a \u{2502} b \u{2502}\n\
         \u{2514}\u{2500}\u{2500}\u{2534}\u{2500}\u{2500}\u{2518}\n\
         - [x] done\n",
    );
    let result = scan(&tree.root).expect("the tree is readable");
    assert!(result.findings.is_empty(), "{:?}", result.findings);
    assert_eq!(result.scanned.len(), 1);
}

#[test]
fn the_oe_ligature_is_refused_but_oe_written_out_is_not() {
    assert_eq!(check_text(Path::new("p.md"), "c\u{0153}ur").len(), 1);
    assert!(check_text(Path::new("p.md"), "coeur, été, à").is_empty());
}

#[test]
fn the_scan_reaches_nested_subdirectories() {
    // A guard that silently scanned only the top level is the failure this project has
    // already paid for: prove the walk goes down, with a violation five levels deep.
    let tree = Tree::new();
    tree.write("top.md", "clean\n");
    let deep = tree.write("a/b/c/d/e/deep.rs", "// bad \u{2013} dash\n");
    let result = scan(&tree.root).expect("the tree is readable");
    assert!(
        result.scanned.contains(&deep),
        "the walk never read {}",
        deep.display()
    );
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].path, deep);
}

#[test]
fn only_the_listed_extensions_are_read() {
    let tree = Tree::new();
    for extension in ["rs", "md", "toml", "ftl", "json", "yml", "ps1"] {
        tree.write(&format!("f.{extension}"), "x\n");
    }
    tree.write("f.png", "\u{2014}");
    tree.write("f.txt", "\u{2014}");
    let result = scan(&tree.root).expect("the tree is readable");
    assert_eq!(result.scanned.len(), 7);
    assert!(result.findings.is_empty());
}

#[test]
fn target_git_and_local_are_skipped() {
    let tree = Tree::new();
    for skipped in ["target", ".git", "local"] {
        tree.write(&format!("{skipped}/notes.md"), "\u{2014}\n");
        tree.write(&format!("crate/{skipped}/notes.md"), "\u{2014}\n");
    }
    let kept = tree.write("src/notes.md", "fine\n");
    let result = scan(&tree.root).expect("the tree is readable");
    assert!(result.findings.is_empty(), "{:?}", result.findings);
    assert_eq!(result.scanned, vec![kept]);
}

#[test]
fn every_refused_character_is_detected() {
    for entry in REFUSED {
        let text = format!("before {} after", entry.character);
        let findings = check_text(Path::new("probe.md"), &text);
        assert_eq!(
            findings.len(),
            1,
            "U+{:04X} not detected",
            u32::from(entry.character)
        );
        assert_eq!(findings[0].replacement, entry.replacement);
    }
}

#[test]
fn no_accented_letter_is_refused() {
    for letter in "àâäçéèêëîïôöùûüÿÀÂÇÉÈÊËÎÏÔÙÛÜŸ".chars() {
        assert!(
            !REFUSED.iter().any(|entry| entry.character == letter),
            "{letter} must stay allowed"
        );
    }
}

#[test]
fn the_repository_contains_no_refused_character() {
    let result = scan(&workspace_root()).expect("the workspace is readable");
    let report: Vec<String> = result.findings.iter().map(ToString::to_string).collect();
    assert!(
        report.is_empty(),
        "refused characters:\n{}",
        report.join("\n")
    );
}
