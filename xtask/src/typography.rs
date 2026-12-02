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

//! Typography guard: the characters that are only typographic versions of an ASCII one.
//!
//! Each refused character has a plain ASCII replacement that survives a Windows terminal, a
//! diff, a console code page and a CI log. Three things are deliberately **not** refused:
//! French accents (an AZERTY keyboard produces them), arrows and box-drawing characters,
//! checkboxes and emoji (they say something no pair of ASCII characters says as clearly).
//! The table below is a table of remedies for refused characters, never an allowlist, and
//! it is written with escapes so that this file passes its own guard.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One refused character and what to write instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// The refused character.
    pub character: char,
    /// Its Unicode name.
    pub name: &'static str,
    /// The ASCII text to write instead.
    pub replacement: &'static str,
}

const fn refused(character: char, name: &'static str, replacement: &'static str) -> Refused {
    Refused {
        character,
        name,
        replacement,
    }
}

/// Refused characters, each with the ASCII text to write instead.
pub const REFUSED: [Refused; 22] = [
    refused('\u{2014}', "em dash", "-"),
    refused('\u{2013}', "en dash", "-"),
    refused('\u{2010}', "Unicode hyphen", "-"),
    refused('\u{2011}', "non-breaking hyphen", "-"),
    refused('\u{2212}', "minus sign", "-"),
    refused('\u{201C}', "left curly double quote", "\""),
    refused('\u{201D}', "right curly double quote", "\""),
    refused('\u{201E}', "low double quote", "\""),
    refused('\u{00AB}', "left angle quote", "\""),
    refused('\u{00BB}', "right angle quote", "\""),
    refused('\u{2018}', "left curly single quote", "'"),
    refused('\u{2019}', "curly apostrophe", "'"),
    refused('\u{2026}', "one-character ellipsis", "..."),
    refused('\u{00A0}', "non-breaking space", "a plain space"),
    refused('\u{202F}', "narrow no-break space", "a plain space"),
    refused('\u{2009}', "thin space", "a plain space"),
    refused('\u{200B}', "zero-width space", "nothing"),
    refused('\u{FEFF}', "byte order mark", "nothing"),
    refused('\u{0152}', "OE ligature", "OE"),
    refused('\u{0153}', "oe ligature", "oe"),
    refused('\u{00C6}', "AE ligature", "AE"),
    refused('\u{00E6}', "ae ligature", "ae"),
];

/// Extensions of the text files the guard reads.
pub const SCANNED_EXTENSIONS: [&str; 7] = ["rs", "md", "toml", "ftl", "json", "yml", "ps1"];

/// Directory names the guard never enters, at any depth.
pub const SKIPPED_DIRECTORIES: [&str; 3] = ["target", ".git", "local"];

/// One refused character found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// File containing the character.
    pub path: PathBuf,
    /// One-based line number.
    pub line: usize,
    /// The refused character.
    pub character: char,
    /// Unicode name of the character.
    pub name: &'static str,
    /// What to write instead.
    pub replacement: &'static str,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: U+{:04X} {}, write {}",
            self.path.display(),
            self.line,
            u32::from(self.character),
            self.name,
            self.replacement
        )
    }
}

/// Result of a scan: what was found, and which files were read.
#[derive(Debug, Default)]
pub struct Scan {
    /// Refused characters found, one entry per occurrence.
    pub findings: Vec<Finding>,
    /// Every file read, so a caller can prove the scan reached where it should.
    pub scanned: Vec<PathBuf>,
}

/// A path the scan could not read.
#[derive(Debug)]
pub struct ScanError {
    /// Path that failed.
    pub path: PathBuf,
    /// Underlying error.
    pub source: io::Error,
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.source)
    }
}

impl std::error::Error for ScanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Scans `root` recursively.
///
/// # Errors
///
/// Returns the first path that could not be walked or read as UTF-8 text.
pub fn scan(root: &Path) -> Result<Scan, ScanError> {
    let mut result = Scan::default();
    walk(root, &mut result)?;
    Ok(result)
}

/// Refused characters in `text`, attributed to `path`.
#[must_use]
pub fn check_text(path: &Path, text: &str) -> Vec<Finding> {
    text.lines()
        .enumerate()
        .flat_map(|(index, line)| {
            line.chars().filter_map(move |character| {
                REFUSED
                    .iter()
                    .find(|entry| entry.character == character)
                    .map(|entry| Finding {
                        path: path.to_owned(),
                        line: index + 1,
                        character,
                        name: entry.name,
                        replacement: entry.replacement,
                    })
            })
        })
        .collect()
}

fn walk(dir: &Path, result: &mut Scan) -> Result<(), ScanError> {
    let fail = |path: &Path| {
        let path = path.to_owned();
        move |source| ScanError { path, source }
    };
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(fail(dir))? {
        paths.push(entry.map_err(fail(dir))?.path());
    }
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let skipped = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| SKIPPED_DIRECTORIES.contains(&name));
            if !skipped {
                walk(&path, result)?;
            }
        } else if is_scanned(&path) {
            let text = fs::read_to_string(&path).map_err(fail(&path))?;
            result.findings.extend(check_text(&path, &text));
            result.scanned.push(path);
        }
    }
    Ok(())
}

fn is_scanned(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SCANNED_EXTENSIONS.contains(&extension))
}
