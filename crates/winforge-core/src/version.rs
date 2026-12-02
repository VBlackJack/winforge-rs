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
//! of the shipped catalog's applications hold `1.0.0908.1`, `2.43.0.windows.1`,
//! `126.0.6478.127`, `26.06.04` and plain `834`, so a semantic version parser would
//! refuse most of what it is given. This type keeps the text it was handed and compares
//! the runs of digits inside it, which is what "is the installed one older than the
//! catalog's" needs and all it can honestly claim.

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

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let width = self.parts.len().max(other.parts.len());
        for index in 0..width {
            let mine = self.parts.get(index).copied().unwrap_or(0);
            let theirs = other.parts.get(index).copied().unwrap_or(0);
            match mine.cmp(&theirs) {
                Ordering::Equal => {}
                other_order => return other_order,
            }
        }
        // Equal numbers, different text: order by the text so sorting stays stable.
        self.raw.cmp(&other.raw)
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
}
