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

//! The names and numbers the catalog is keyed by.
//!
//! Identifiers are validated on the way in rather than checked at every use. They are
//! lower case with hyphens so that a catalog file name, a CLI argument and a profile entry
//! are the same text, whatever the file system's case rules.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Lowest priority the catalog may give an application.
pub const PRIORITY_MIN: u16 = 1;
/// Highest priority the catalog may give an application.
///
/// The product being replaced documented a range of 1 to 100 and then shipped 78 entries
/// between 101 and 212, so the documented range was the wrong one to believe. The ceiling
/// is high enough to import that data verbatim and to leave room, because clamping it
/// would have thrown away the relative order of 78 applications.
pub const PRIORITY_MAX: u16 = 1000;

/// A stable application identifier, for example `google-chrome`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AppId(String);

/// A category an application is grouped under in the interface, for example `browser`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Category(String);

/// A profile name, for example `office`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProfileName(String);

/// Installation order, 1 first and [`PRIORITY_MAX`] last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Priority(u16);

/// Characters an identifier may contain, beyond the lower case ASCII letters and digits.
const ID_EXTRA: [char; 2] = ['-', '.'];

/// What an identifier names, as carried by [`CoreError::InvalidIdentifier`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentifierKind {
    /// An [`AppId`].
    Application,
    /// A [`Category`].
    Category,
    /// A [`ProfileName`].
    Profile,
}

impl fmt::Display for IdentifierKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Application => "application",
            Self::Category => "category",
            Self::Profile => "profile",
        })
    }
}

/// Why an identifier was refused, as carried by [`CoreError::InvalidIdentifier`].
///
/// The `Display` text is English, for logs and maintainers; what a person reads is chosen
/// by the presentation crates from the variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IdentifierRefusal {
    /// The text is empty.
    Empty,
    /// The text is longer than 64 characters.
    TooLong,
    /// The text holds a character other than lower case ASCII letters, digits, hyphens
    /// and dots.
    ForbiddenCharacter,
    /// The text starts or ends with a hyphen or a dot.
    EdgeSeparator,
}

impl fmt::Display for IdentifierRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "it is empty",
            Self::TooLong => "it is longer than 64 characters",
            Self::ForbiddenCharacter => {
                "it may only contain lower case ASCII letters, digits, hyphens and dots"
            }
            Self::EdgeSeparator => "it may not start or end with a hyphen or a dot",
        })
    }
}

/// Longest identifier, in bytes.
const ID_MAX_LENGTH: usize = 64;

fn validate(kind: IdentifierKind, value: &str) -> Result<(), CoreError> {
    let refuse = |reason: IdentifierRefusal| CoreError::InvalidIdentifier {
        kind,
        value: value.to_owned(),
        reason,
    };
    if value.is_empty() {
        return Err(refuse(IdentifierRefusal::Empty));
    }
    if value.len() > ID_MAX_LENGTH {
        return Err(refuse(IdentifierRefusal::TooLong));
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ID_EXTRA.contains(&c))
    {
        return Err(refuse(IdentifierRefusal::ForbiddenCharacter));
    }
    if value.starts_with(ID_EXTRA) || value.ends_with(ID_EXTRA) {
        return Err(refuse(IdentifierRefusal::EdgeSeparator));
    }
    Ok(())
}

macro_rules! text_id {
    ($type:ident, $kind:expr) => {
        impl $type {
            /// Validates `value` and keeps it.
            ///
            /// # Errors
            ///
            /// Returns [`CoreError::InvalidIdentifier`] when `value` is empty, too long,
            /// or contains anything but lower case ASCII letters, digits, hyphens and dots.
            pub fn new(value: impl Into<String>) -> Result<Self, CoreError> {
                let value = value.into();
                validate($kind, &value)?;
                Ok(Self(value))
            }

            /// The identifier as text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $type {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl TryFrom<String> for $type {
            type Error = CoreError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::new(value)
            }
        }

        impl From<$type> for String {
            fn from(value: $type) -> Self {
                value.0
            }
        }

        impl AsRef<str> for $type {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

text_id!(AppId, IdentifierKind::Application);
text_id!(Category, IdentifierKind::Category);
text_id!(ProfileName, IdentifierKind::Profile);

impl Priority {
    /// Priority given to an application whose catalog entry does not state one.
    pub const DEFAULT: Self = Self(50);

    /// Checks that `value` is within [`PRIORITY_MIN`] and [`PRIORITY_MAX`] and keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::PriorityOutOfRange`] when it is not.
    pub fn new(value: u16) -> Result<Self, CoreError> {
        if !(PRIORITY_MIN..=PRIORITY_MAX).contains(&value) {
            return Err(CoreError::PriorityOutOfRange(value));
        }
        Ok(Self(value))
    }

    /// The priority as a number, 1 first and [`PRIORITY_MAX`] last.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

impl Default for Priority {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl fmt::Display for Priority {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<u16> for Priority {
    type Error = CoreError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<Priority> for u16 {
    fn from(value: Priority) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::{AppId, IdentifierKind, IdentifierRefusal, Priority};
    use crate::error::CoreError;

    #[test]
    fn accepts_a_catalog_style_identifier() {
        assert_eq!(
            AppId::new("google-chrome").unwrap().as_str(),
            "google-chrome"
        );
        assert_eq!(AppId::new("dotnet-sdk.9").unwrap().as_str(), "dotnet-sdk.9");
    }

    #[test]
    fn refuses_upper_case_spaces_and_edge_punctuation() {
        for value in ["GoogleChrome", "google chrome", "-chrome", "chrome.", ""] {
            assert!(AppId::new(value).is_err(), "{value:?} should be refused");
        }
    }

    #[test]
    fn an_identifier_of_exactly_the_maximum_length_is_accepted() {
        // The refusing side of this boundary is pinned, with its message, by the test below.
        let longest = "a".repeat(super::ID_MAX_LENGTH);
        assert_eq!(AppId::new(longest.clone()).unwrap().as_str(), longest);
    }

    #[test]
    fn priority_range_is_closed_at_both_ends() {
        assert_eq!(Priority::new(1).unwrap().get(), 1);
        assert_eq!(Priority::new(1000).unwrap().get(), 1000);
        assert!(Priority::new(0).is_err());
        assert!(Priority::new(1001).is_err());
        assert_eq!(Priority::default().get(), 50);
    }

    #[test]
    fn the_legacy_priorities_above_one_hundred_are_kept_verbatim() {
        // 78 entries of the catalog being replaced sit between 101 and 212. Clamping them
        // would have collapsed the installation order of 78 applications into one value.
        assert_eq!(Priority::new(212).unwrap().get(), 212);
        assert!(Priority::new(101).unwrap() > Priority::new(100).unwrap());
    }

    #[test]
    fn identifier_kinds_display_the_nouns_they_replaced() {
        assert_eq!(IdentifierKind::Application.to_string(), "application");
        assert_eq!(IdentifierKind::Category.to_string(), "category");
        assert_eq!(IdentifierKind::Profile.to_string(), "profile");
    }

    #[test]
    fn identifier_refusals_display_the_sentences_they_replaced() {
        assert_eq!(IdentifierRefusal::Empty.to_string(), "it is empty");
        assert_eq!(
            IdentifierRefusal::TooLong.to_string(),
            "it is longer than 64 characters"
        );
        assert_eq!(
            IdentifierRefusal::ForbiddenCharacter.to_string(),
            "it may only contain lower case ASCII letters, digits, hyphens and dots"
        );
        assert_eq!(
            IdentifierRefusal::EdgeSeparator.to_string(),
            "it may not start or end with a hyphen or a dot"
        );
    }

    #[test]
    fn each_refusal_is_reported_with_its_closed_cause() {
        let refusal = |value: &str| match AppId::new(value) {
            Err(CoreError::InvalidIdentifier { kind, reason, .. }) => (kind, reason),
            other => panic!("{value:?} should be refused, got {other:?}"),
        };
        let long = "a".repeat(65);
        assert_eq!(
            refusal(""),
            (IdentifierKind::Application, IdentifierRefusal::Empty)
        );
        assert_eq!(refusal(&long).1, IdentifierRefusal::TooLong);
        assert_eq!(refusal("Chrome").1, IdentifierRefusal::ForbiddenCharacter);
        assert_eq!(refusal("-chrome").1, IdentifierRefusal::EdgeSeparator);
        assert_eq!(
            crate::ids::Category::new("").unwrap_err().to_string(),
            "invalid category identifier \"\": it is empty"
        );
        assert_eq!(
            crate::ids::ProfileName::new("A").unwrap_err().to_string(),
            concat!(
                "invalid profile identifier \"A\": it may only contain lower case ASCII ",
                "letters, digits, hyphens and dots"
            )
        );
    }
}
