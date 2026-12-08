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

//! Version numbers as Windows actually reports them.
//!
//! Installed software does not publish semantic versions. The registry and file metadata
//! of installed applications hold values such as `1.0.0908.1`, `2.43.0.windows.1`,
//! `126.0.6478.127`, `26.06.04` and plain `834`, so a semantic version parser would
//! refuse most of what it is given. This type keeps the text it was handed and compares
//! the runs of digits inside it, which is all it can honestly claim.
//!
//! Two different questions are asked of a version, and they have different answers:
//!
//! - **Which of these goes first?** [`Ord`], used to sort and to pick one of several. When
//!   the numbers are equal it orders by the text, so that two different strings never
//!   compare equal and a sort stays stable.
//! - **Is this one a newer release?** [`Version::is_newer_than`], which an update check
//!   asks. It reads the numbers only, so `3.0.20.0` is not newer than `3.0.20`, and it
//!   refuses to answer at all when either side holds no digits.
//!
//! Keeping them apart is deliberate, decided 2026-12-03. Using `>` to decide an update
//! would announce a new release for every application whose only difference is a trailing
//! zero, which is the common case once a version is read out of a file.

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Number of numeric parts compared. Windows file versions carry four.
const MAX_PARTS: usize = 8;

/// A version as reported by Windows, compared on its numeric parts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Version {
    raw: String,
    parts: Vec<u64>,
}

impl Version {
    /// Reads `raw` and keeps both the original text and its numeric parts.
    #[must_use]
    pub fn parse(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        let parts = numeric_parts(&raw);
        Self { raw, parts }
    }

    /// The version exactly as it was reported.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// The numeric parts the comparison uses.
    #[must_use]
    pub fn parts(&self) -> &[u64] {
        &self.parts
    }

    /// Whether any numeric part was found, and so whether an order means anything.
    #[must_use]
    pub fn is_comparable(&self) -> bool {
        !self.parts.is_empty()
    }

    /// Whether this version is a newer release than `other`, counting the numbers only.
    ///
    /// This, and never `>`, is what decides an update. [`Ord`] orders two versions whose
    /// numbers are equal by their text, so `Version::parse("3.0.20.0") > Version::parse("3.0.20")`
    /// holds while both name the same build. Writing a trailing zero is not shipping a
    /// release, so this answers `false` there.
    ///
    /// It also answers `false` when either side holds no digits, rather than treating a
    /// missing number as zero: `beta` is not older than `1.0`, it is a version this program
    /// cannot compare. Ask [`Version::is_comparable`] first when the difference between
    /// "not newer" and "cannot tell" has to be shown to somebody.
    #[must_use]
    pub fn is_newer_than(&self, other: &Self) -> bool {
        self.is_comparable()
            && other.is_comparable()
            && numeric_order(&self.parts, &other.parts) == Ordering::Greater
    }
}

fn numeric_parts(raw: &str) -> Vec<u64> {
    let mut parts = Vec::new();
    let mut current: Option<u64> = None;
    for c in raw.chars() {
        if let Some(digit) = c.to_digit(10) {
            let digit = u64::from(digit);
            current = Some(match current {
                // A run of digits longer than u64 saturates rather than wrapping: a
                // version that long is already not a number anybody compares.
                Some(value) => value.saturating_mul(10).saturating_add(digit),
                None => digit,
            });
        } else if let Some(value) = current.take() {
            parts.push(value);
            if parts.len() == MAX_PARTS {
                return parts;
            }
        }
    }
    if let Some(value) = current {
        parts.push(value);
    }
    parts
}

/// Compares two part lists, a part the shorter one does not have counting as zero.
fn numeric_order(left: &[u64], right: &[u64]) -> Ordering {
    let width = left.len().max(right.len());
    for index in 0..width {
        let mine = left.get(index).copied().unwrap_or(0);
        let theirs = right.get(index).copied().unwrap_or(0);
        match mine.cmp(&theirs) {
            Ordering::Equal => {}
            order => return order,
        }
    }
    Ordering::Equal
}

impl Ord for Version {
    /// A sort order, not an update test. Use [`Version::is_newer_than`] to decide whether a
    /// version is a newer release.
    fn cmp(&self, other: &Self) -> Ordering {
        // Equal numbers, different text: order by the text so sorting stays stable.
        numeric_order(&self.parts, &other.parts).then_with(|| self.raw.cmp(&other.raw))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl From<String> for Version {
    fn from(value: String) -> Self {
        Self::parse(value)
    }
}

impl From<&str> for Version {
    fn from(value: &str) -> Self {
        Self::parse(value)
    }
}

impl From<Version> for String {
    fn from(value: Version) -> Self {
        value.raw
    }
}

#[cfg(test)]
mod tests {
    use super::Version;

    #[test]
    fn compares_windows_file_versions_part_by_part() {
        assert!(Version::parse("1.0.0908.1") < Version::parse("1.0.0908.2"));
        assert!(Version::parse("126.0.6478.127") > Version::parse("126.0.6478.56"));
        assert!(Version::parse("5.11.0") > Version::parse("5.9.9"));
    }

    #[test]
    fn a_missing_part_counts_as_zero() {
        assert_eq!(Version::parse("5.11"), Version::parse("5.11"));
        assert!(Version::parse("5.11") < Version::parse("5.11.1"));
        assert!(Version::parse("5.11.0") > Version::parse("5.11"));
    }

    #[test]
    fn reads_the_numbers_out_of_decorated_text() {
        assert_eq!(Version::parse("v2.1.4").parts(), [2, 1, 4]);
        assert_eq!(Version::parse("2.43.0.windows.1").parts(), [2, 43, 0, 1]);
        assert_eq!(Version::parse("hwi64_834").parts(), [64, 834]);
    }

    #[test]
    fn text_without_a_number_is_kept_but_not_comparable() {
        let version = Version::parse("latest");
        assert!(!version.is_comparable());
        assert_eq!(version.as_str(), "latest");
    }

    #[test]
    fn the_original_text_survives_a_round_trip() {
        let version = Version::parse("26.06.04");
        assert_eq!(version.to_string(), "26.06.04");
        assert_eq!(version.parts(), [26, 6, 4]);
    }

    #[test]
    fn a_trailing_zero_orders_last_but_is_not_a_new_release() {
        let padded = Version::parse("3.0.20.0");
        let short = Version::parse("3.0.20");
        // The sort order separates them, which is what keeps a sort stable.
        assert!(padded > short);
        // An update check must not read that as a release: same numbers, same build. This
        // is the pair the whole distinction exists for, and the version read out of a file
        // is where it shows up, since a file resource carries four parts.
        assert!(!padded.is_newer_than(&short));
        assert!(!short.is_newer_than(&padded));
    }

    #[test]
    fn a_real_increase_is_newer_whatever_the_part_count() {
        // Measured: four Discord folders on the development machine.
        assert!(Version::parse("1.0.9271").is_newer_than(&Version::parse("1.0.9059")));
        // Fewer parts can still be newer: Firefox reports 147.0 in its string and
        // 147.0.0.11 in its fixed block.
        assert!(Version::parse("147.1").is_newer_than(&Version::parse("147.0.0.11")));
        // 7-Zip writes 26.01 in its resource and 26.1 in the registry. One product.
        assert!(!Version::parse("26.01").is_newer_than(&Version::parse("26.1")));
        assert!(!Version::parse("26.1").is_newer_than(&Version::parse("26.01")));
    }

    #[test]
    fn a_version_with_no_numbers_is_not_compared_at_all() {
        let text = Version::parse("beta");
        let numbered = Version::parse("1.0");
        // Neither direction is an answer: a missing number is not a zero.
        assert!(!numbered.is_newer_than(&text));
        assert!(!text.is_newer_than(&numbered));
        assert!(!Version::parse("latest").is_newer_than(&Version::parse("latest")));
    }
}
