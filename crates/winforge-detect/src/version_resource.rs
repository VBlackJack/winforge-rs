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

//! The version of a file, read from its `VS_VERSIONINFO` resource.
//!
//! The reading is Windows-only ([`ResourceVersion`]). The choice of which string to believe
//! is [`choose`], a pure function compiled and tested on every host.
//!
//! A version resource holds three candidates: the `ProductVersion` string, the
//! `FileVersion` string and the fixed four-part number. None of them is reliable alone, and
//! the rule below was derived from 22 real binaries:
//!
//! - Windows' own binaries (`kernel32.dll`, `explorer.exe`) carry a fixed number that
//!   starts `6.2.` while the strings say `10.0.`, and `explorer.exe` differs in its last
//!   part too. The product string wins over the fixed number.
//! - `FileVersion` often has a build suffix after a space (`10.0.26100.9974 (WinBuild...)`),
//!   so it is not a version as written. A clean `ProductVersion` is taken first.
//! - `ProductVersion` is sometimes prose (`pwsh.exe`: `7.6.10 SHA: ...`) or comma separated
//!   (`vlc.exe`: `3,0,24,0`). The first string that is a plain token is taken, and the
//!   comma form is only a fallback because `3.0.24` (the `FileVersion`) is better than
//!   `3,0,24,0`.
//! - Some resources use the old `3, 3, 8, 1` form (`setupsys.exe`, `cpuz.exe`,
//!   `EADesktop.exe`, `IDMan.exe`). When no string is a plain token, the form is repaired:
//!   the text is cut at the first whitespace once `", "` is folded, and the commas become
//!   dots. The dots are not decoration: `13, 791, 0, 6304` (EA App, measured) reads as the
//!   number thirteen thousand seven hundred ninety-one to anybody who has seen a thousands
//!   separator, and `13.791.0.6304` cannot be read that way.
//! - A resource with no usable string (`calibredb.exe`) still has the fixed number, which is
//!   the last resort, and an all-zero number means nothing was set.
//!
//! The digit-led rule is also what rejects the literal text `PARSING ERROR: ...` that
//! `winsafe` returns, instead of an error, when a string holds invalid UTF-16.

use winforge_core::Version;

/// Characters other than ASCII alphanumerics a version token may hold.
const TOKEN_PUNCTUATION: [char; 4] = ['.', '-', '+', '_'];
/// The separator the old resource form uses between the four parts.
const COMMA: char = ',';
/// The old resource form writes `3, 3, 8, 1`.
const COMMA_SPACE: &str = ", ";

/// Whether `text` starts with a digit and holds only ASCII alphanumerics and the allowed
/// punctuation, `extra` being one more allowed character.
fn is_token(text: &str, extra: Option<char>) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| {
            c.is_ascii_alphanumeric() || TOKEN_PUNCTUATION.contains(&c) || Some(c) == extra
        })
}

/// `text` unchanged when it is already one clean token.
fn plain(text: Option<&str>) -> Option<&str> {
    let text = text?.trim();
    is_token(text, None).then_some(text)
}

/// The leading token of `text`, with the old comma form written in dots. This is the only
/// place a version's text is rewritten rather than reported as it was found, and it happens
/// only when no candidate was already a plain token.
fn repaired(text: Option<&str>) -> Option<String> {
    let folded = text?.trim().replace(COMMA_SPACE, ",");
    let token = folded
        .split(|c: char| c.is_ascii_whitespace())
        .next()
        .unwrap_or_default();
    is_token(token, Some(COMMA)).then(|| token.replace(COMMA, "."))
}

/// Picks the version to report from the three things a version resource holds. The first
/// candidate accepted wins: the clean product string, the clean file string, the repaired
/// product string, the repaired file string, then the fixed number unless it is all zero.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn choose(
    product: Option<&str>,
    file: Option<&str>,
    fixed: Option<[u16; 4]>,
) -> Option<Version> {
    if let Some(text) = plain(product).or_else(|| plain(file)) {
        return Some(Version::parse(text));
    }
    if let Some(text) = repaired(product).or_else(|| repaired(file)) {
        return Some(Version::parse(text));
    }
    let [a, b, c, d] = fixed.filter(|parts| parts.iter().any(|&part| part != 0))?;
    Some(Version::parse(format!("{a}.{b}.{c}.{d}")))
}

#[cfg(windows)]
pub use reader::ResourceVersion;

#[cfg(windows)]
mod reader {
    use std::path::Path;

    use winforge_core::Version;
    use winsafe::{HVERSIONINFO, VS_FIXEDFILEINFO};

    use super::choose;
    use crate::files::FileVersionReader;

    const PRODUCT_VERSION: &str = "ProductVersion";
    const FILE_VERSION: &str = "FileVersion";

    /// Reads the version of a file from its `VS_VERSIONINFO` resource.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct ResourceVersion;

    impl FileVersionReader for ResourceVersion {
        fn read(&self, file: &Path) -> Option<Version> {
            // The API takes text: a path that is not valid Unicode has no version here.
            let text = file.to_str()?;
            // Keep the guard in this named binding for the whole read. `HVERSIONINFO` is
            // `Copy` and the guard only derefs to it, so `*GetFileVersionInfo(text)?`
            // compiles without `unsafe` and frees the buffer before it is read: a
            // use-after-free that the workspace ban on `unsafe` cannot catch.
            let guard = match HVERSIONINFO::GetFileVersionInfo(text) {
                Ok(guard) => guard,
                Err(error) => {
                    // A file with no resource answers 1812 or 1813: that is normal.
                    log::debug!("no version resource in {text}: {error}");
                    return None;
                }
            };
            let info: &HVERSIONINFO = &guard;

            // The list can be empty, so it is never indexed. The declared translation
            // often does not match the block that holds the strings, so a pair that
            // yields nothing is ordinary and the next one is tried.
            let pairs = info.langs_and_cps().unwrap_or(&[]);
            let mut product = None;
            let mut file_text = None;
            for &pair in pairs {
                product = info.str_val(pair, PRODUCT_VERSION).ok();
                file_text = info.str_val(pair, FILE_VERSION).ok();
                if product.is_some() || file_text.is_some() {
                    break;
                }
            }
            let fixed = info
                .version_info()
                .ok()
                .map(VS_FIXEDFILEINFO::dwFileVersion);
            choose(product.as_deref(), file_text.as_deref(), fixed)
        }
    }

    #[cfg(test)]
    mod tests {
        use std::io::Write;
        use std::path::PathBuf;

        use tempfile::NamedTempFile;

        use super::*;

        #[test]
        fn a_real_system_file_reports_a_version() {
            let Some(root) = std::env::var_os("SystemRoot") else {
                println!("SystemRoot is not set, nothing to measure");
                return;
            };
            let path = PathBuf::from(root).join("System32").join("kernel32.dll");
            if !path.exists() {
                println!("{} is absent, nothing to measure", path.display());
                return;
            }
            let version = ResourceVersion.read(&path);
            println!("kernel32.dll version measured: {version:?}");
            assert!(version.is_some_and(|version| version.is_comparable()));
        }

        #[test]
        fn a_file_with_no_resource_has_no_version() {
            let mut file = NamedTempFile::new().unwrap();
            file.write_all(b"not a portable executable").unwrap();
            file.flush().unwrap();
            assert_eq!(ResourceVersion.read(file.path()), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real file's name, the three things its resource holds, and the measured answer.
    type Case = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        Option<[u16; 4]>,
        Option<&'static str>,
    );

    /// Every case but the last three was measured on a real file, named here so the next
    /// person can check it rather than trust this table.
    const CASES: [Case; 16] = [
        (
            "kernel32.dll",
            Some("10.0.26100.9974"),
            Some("10.0.26100.9974 (WinBuild.160101.0800)"),
            Some([6, 2, 26100, 9974]),
            Some("10.0.26100.9974"),
        ),
        (
            "explorer.exe",
            Some("10.0.26100.9949"),
            Some("10.0.26100.9949 (WinBuild.160101.0800)"),
            Some([6, 2, 26100, 9974]),
            Some("10.0.26100.9949"),
        ),
        (
            "vlc.exe",
            Some("3,0,24,0"),
            Some("3.0.24"),
            Some([3, 0, 24, 0]),
            Some("3.0.24"),
        ),
        (
            "pwsh.exe",
            Some(
                "7.6.10 SHA: 16ac95d24d87c61a5d8300dae2d0619db06c555c+\
                     16ac95d24d87c61a5d8300dae2d0619db06c555c",
            ),
            Some("7.6.10.500"),
            Some([7, 6, 10, 500]),
            Some("7.6.10.500"),
        ),
        (
            "setupsys.exe",
            None,
            Some("3, 3, 8, 1"),
            Some([3, 3, 8, 1]),
            Some("3.3.8.1"),
        ),
        // The three applications of this machine whose resource holds only the old
        // comma form. EA App is why the commas become dots: "13, 791, 0, 6304" reads
        // as a number with a thousands separator.
        (
            "cpuz.exe",
            Some("2, 2, 0, 0"),
            Some("2, 2, 0, 0"),
            Some([2, 2, 0, 0]),
            Some("2.2.0.0"),
        ),
        (
            "EADesktop.exe",
            Some("13, 791, 0, 6304"),
            Some("13, 791, 0, 6304"),
            Some([13, 791, 0, 6304]),
            Some("13.791.0.6304"),
        ),
        (
            "IDMan.exe",
            Some("6, 43, 19, 3"),
            Some("6, 43, 19, 3"),
            Some([6, 43, 19, 3]),
            Some("6.43.19.3"),
        ),
        (
            "calibredb.exe",
            None,
            None,
            Some([9, 11, 0, 0]),
            Some("9.11.0.0"),
        ),
        (
            "7zFM.exe",
            Some("26.01"),
            Some("26.01"),
            Some([26, 1, 0, 0]),
            Some("26.01"),
        ),
        (
            "firefox.exe",
            Some("147.0"),
            Some("147.0"),
            Some([147, 0, 0, 11]),
            Some("147.0"),
        ),
        (
            "git.exe",
            Some("2.49.0.windows.1"),
            Some("2.49.0.windows.1"),
            Some([2, 49, 0, 1]),
            Some("2.49.0.windows.1"),
        ),
        (
            "OneCert host",
            Some("1.0.0"),
            Some("1.0.0.0"),
            Some([1, 0, 0, 0]),
            Some("1.0.0"),
        ),
        ("nothing at all", None, None, None, None),
        (
            "empty strings and a zero number",
            Some(""),
            Some(""),
            Some([0, 0, 0, 0]),
            None,
        ),
        // Deliberate, not a coincidence: winsafe's string reader goes through
        // `WString::to_string()`, whose Display returns this literal text instead of an
        // error when the resource holds invalid UTF-16. Only the rule that a version
        // starts with a digit rejects it.
        (
            "invalid utf-16 as winsafe reports it",
            Some("PARSING ERROR: invalid utf-16"),
            None,
            None,
            None,
        ),
    ];

    #[test]
    fn the_rule_gives_the_measured_answer_for_real_binaries() {
        for (name, product, file, fixed, expected) in CASES {
            let chosen = choose(product, file, fixed);
            assert_eq!(
                chosen.as_ref().map(Version::as_str),
                expected,
                "wrong version for {name}"
            );
        }
    }
}
