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

//! What a person chose for the window: its theme and its language.
//!
//! Every key of the file is optional. An absent theme is [`WindowTheme::DEFAULT`], and an
//! absent language is the language of Windows.
//!
//! The whole document is kept as it was read, so that a key written by a later build is
//! still there after this build rewrites the file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::error::{CoreCause, CoreError};

/// The format number this build reads and writes.
pub const PREFERENCES_FORMAT: u32 = 1;
/// The name of the preferences file.
pub const PREFERENCES_FILE: &str = "preferences.toml";

const FORMAT_KEY: &str = "format";
const THEME_KEY: &str = "theme";
const LANGUAGE_KEY: &str = "language";

/// The colours of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTheme {
    /// The dark theme.
    Dracula,
    /// The light theme.
    Light,
}

impl WindowTheme {
    /// Every theme.
    pub const ALL: [Self; 2] = [Self::Dracula, Self::Light];
    /// The theme of a window nobody has configured.
    pub const DEFAULT: Self = Self::Dracula;

    /// The word the file holds for this theme.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dracula => "dracula",
            Self::Light => "light",
        }
    }

    /// The theme written as exactly `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.as_str() == text)
    }
}

/// A language the window can be asked to speak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowLanguage {
    /// English.
    English,
    /// French.
    French,
}

impl WindowLanguage {
    /// Every language.
    pub const ALL: [Self; 2] = [Self::English, Self::French];

    /// The word the file holds for this language.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
        }
    }

    /// The language written as exactly `text`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| language.as_str() == text)
    }
}

/// One choice made on the Preferences page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceChange {
    /// Use this theme.
    Theme(WindowTheme),
    /// Use this language. `None` follows the language of Windows, and removes the key.
    Language(Option<WindowLanguage>),
}

/// A known key holding a value this build does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownValue {
    /// The key.
    pub key: &'static str,
    /// The text of a string value, or the TOML form of a value of another type.
    pub value: String,
}

/// The preferences, as the document that holds them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preferences {
    /// The whole document as read, so that unknown keys at any depth survive a rewrite.
    document: toml::Table,
}

impl Preferences {
    /// The chosen theme, or `None` when the key is absent or its value is not known.
    #[must_use]
    pub fn theme(&self) -> Option<WindowTheme> {
        self.word(THEME_KEY).and_then(WindowTheme::parse)
    }

    /// The chosen language, or `None` when the key is absent or its value is not known.
    #[must_use]
    pub fn language(&self) -> Option<WindowLanguage> {
        self.word(LANGUAGE_KEY).and_then(WindowLanguage::parse)
    }

    /// The known keys whose value this build does not know, for the log.
    #[must_use]
    pub fn unknown_values(&self) -> Vec<UnknownValue> {
        [
            (THEME_KEY, self.theme().is_some()),
            (LANGUAGE_KEY, self.language().is_some()),
        ]
        .into_iter()
        .filter(|(_, known)| !known)
        .filter_map(|(key, _)| {
            let value = self.document.get(key)?;
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            Some(UnknownValue { key, value })
        })
        .collect()
    }

    /// Makes `change` in the document and answers whether the document changed. The format
    /// number is left alone: [`Preferences::to_toml`] stamps it.
    pub fn apply(&mut self, change: PreferenceChange) -> bool {
        match change {
            PreferenceChange::Theme(theme) => self.set(THEME_KEY, theme.as_str()),
            PreferenceChange::Language(Some(language)) => self.set(LANGUAGE_KEY, language.as_str()),
            PreferenceChange::Language(None) => self.document.remove(LANGUAGE_KEY).is_some(),
        }
    }

    /// The document as TOML text, carrying [`PREFERENCES_FORMAT`].
    ///
    /// # Errors
    ///
    /// Returns [`PreferencesError::Serialize`] when the document cannot be written as TOML.
    pub fn to_toml(&self) -> Result<String, PreferencesError> {
        let mut document = self.document.clone();
        document.insert(
            FORMAT_KEY.to_owned(),
            toml::Value::Integer(i64::from(PREFERENCES_FORMAT)),
        );
        toml::to_string_pretty(&document).map_err(|source| PreferencesError::Serialize {
            source: Box::new(source),
        })
    }

    fn word(&self, key: &str) -> Option<&str> {
        self.document.get(key).and_then(toml::Value::as_str)
    }

    fn set(&mut self, key: &str, word: &str) -> bool {
        if self.word(key) == Some(word) {
            return false;
        }
        self.document
            .insert(key.to_owned(), toml::Value::String(word.to_owned()));
        true
    }
}

/// Why the preferences could not be read or turned into text.
#[derive(Debug, thiserror::Error)]
pub enum PreferencesError {
    /// The file cannot be read, or what it holds is not a preferences document.
    #[error(transparent)]
    Unusable(#[from] CoreError),

    /// The file was written by a later build, in a format this one does not read.
    #[error("{path} is in preferences format {found}, and this build reads format {expected}")]
    LaterFormat {
        /// The file.
        path: PathBuf,
        /// The number it declares.
        found: i64,
        /// The number this build reads.
        expected: u32,
    },

    /// The document cannot be written as TOML.
    #[error("the preferences cannot be written as TOML")]
    Serialize {
        /// The serialiser error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl PreferencesError {
    /// The closed cause of this error, for a presentation layer to word.
    ///
    /// The match has no catch-all arm, so a new variant fails to compile here until it is
    /// given a cause.
    #[must_use]
    pub fn cause(&self) -> PreferencesCause {
        match self {
            Self::Unusable(error) => PreferencesCause::Unusable(error.cause()),
            Self::LaterFormat {
                path,
                found,
                expected,
            } => PreferencesCause::LaterFormat {
                path: path.clone(),
                found: *found,
                expected: *expected,
            },
            Self::Serialize { source } => PreferencesCause::Serialize {
                detail: source.to_string(),
            },
        }
    }
}

/// What went wrong with the preferences, as data and without a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreferencesCause {
    /// The file cannot be read or parsed.
    Unusable(CoreCause),
    /// The file is in a later format.
    LaterFormat {
        /// The file.
        path: PathBuf,
        /// The number it declares.
        found: i64,
        /// The number this build reads.
        expected: u32,
    },
    /// The document cannot be written as TOML.
    Serialize {
        /// The serialiser's own message.
        detail: String,
    },
}

/// A format number that is not one: no build has ever written it.
#[derive(Debug, thiserror::Error)]
#[error("format = {value} is not a preferences format number")]
struct FormatNotANumber {
    value: String,
}

/// Looks at the format number before any other key: what a later build wrote is not judged
/// by the rules of this one. An absent number is format 1.
fn check_format(path: &Path, document: &toml::Table) -> Result<(), PreferencesError> {
    match document.get(FORMAT_KEY) {
        None => Ok(()),
        Some(&toml::Value::Integer(found)) if found > i64::from(PREFERENCES_FORMAT) => {
            Err(PreferencesError::LaterFormat {
                path: path.to_path_buf(),
                found,
                expected: PREFERENCES_FORMAT,
            })
        }
        Some(&toml::Value::Integer(found)) if found >= 1 => Ok(()),
        Some(other) => Err(CoreError::Parse {
            path: path.to_path_buf(),
            source: Box::new(FormatNotANumber {
                value: other.to_string(),
            }),
        }
        .into()),
    }
}

/// Reads the preferences at `path`. `Ok(None)` means there is no file there.
///
/// A value this build does not know never refuses the file: see
/// [`Preferences::unknown_values`].
///
/// # Errors
///
/// Returns [`PreferencesError::Unusable`] when the file cannot be read, is not UTF-8, is not
/// TOML or declares a format that is not a positive integer, and
/// [`PreferencesError::LaterFormat`] when it declares a later format.
pub fn read_preferences(path: &Path) -> Result<Option<Preferences>, PreferencesError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(CoreError::Read {
                path: path.to_path_buf(),
                source,
            }
            .into());
        }
    };
    let document: toml::Table = toml::from_str(&text).map_err(|source| CoreError::Parse {
        path: path.to_path_buf(),
        source: Box::new(source),
    })?;
    check_format(path, &document)?;
    Ok(Some(Preferences { document }))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{
        PREFERENCES_FILE, PreferenceChange, Preferences, PreferencesCause, PreferencesError,
        UnknownValue, WindowLanguage, WindowTheme, read_preferences,
    };
    use crate::error::{CoreCause, CoreError};

    /// Reads a file holding `bytes`. The folder is returned so that the path stays valid.
    fn read_bytes(
        bytes: &[u8],
    ) -> (
        tempfile::TempDir,
        PathBuf,
        Result<Option<Preferences>, PreferencesError>,
    ) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        fs::write(&path, bytes).unwrap();
        let result = read_preferences(&path);
        (folder, path, result)
    }

    fn read_text(text: &str) -> Preferences {
        read_bytes(text.as_bytes()).2.unwrap().unwrap()
    }

    fn assert_damaged(text: &str) {
        let (_folder, path, result) = read_bytes(text.as_bytes());
        match result {
            Err(PreferencesError::Unusable(CoreError::Parse { path: named, .. })) => {
                assert_eq!(named, path, "{text:?}");
            }
            other => panic!("{text:?} was read as {other:?}"),
        }
    }

    fn unknown(key: &'static str, value: &str) -> UnknownValue {
        UnknownValue {
            key,
            value: value.to_owned(),
        }
    }

    #[test]
    fn an_absent_file_reads_as_none() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        assert!(read_preferences(&path).unwrap().is_none());
    }

    #[test]
    fn damaged_toml_is_refused_with_a_parse_cause() {
        let (_folder, path, result) = read_bytes(b"theme = ");
        match result.unwrap_err().cause() {
            PreferencesCause::Unusable(CoreCause::Parse { path: named, .. }) => {
                assert_eq!(named, path);
            }
            other => panic!("expected a parse cause, got {other:?}"),
        }
    }

    #[test]
    fn a_file_that_is_not_utf_8_is_refused_with_a_read_cause() {
        let (_folder, path, result) = read_bytes(&[0xff, 0xfe, 0x00, 0x41]);
        match result.unwrap_err().cause() {
            PreferencesCause::Unusable(CoreCause::Read {
                path: named, kind, ..
            }) => {
                assert_eq!(named, path);
                assert_eq!(kind, std::io::ErrorKind::InvalidData);
            }
            other => panic!("expected a read cause, got {other:?}"),
        }
    }

    #[test]
    fn a_duplicate_key_is_damaged() {
        assert_damaged("theme = \"light\"\ntheme = \"dracula\"\n");
    }

    #[test]
    fn a_later_format_is_refused_naming_both_numbers_whatever_the_rest_holds() {
        for text in [
            "format = 2\n",
            "format = 2\ntheme = \"light\"\n",
            "format = 2\ntheme = 7\n[language]\nshape = \"new\"\n[[format_two]]\na = 1\n",
        ] {
            let (_folder, path, result) = read_bytes(text.as_bytes());
            assert_eq!(
                result.unwrap_err().cause(),
                PreferencesCause::LaterFormat {
                    path,
                    found: 2,
                    expected: 1,
                },
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_format_of_zero_a_negative_a_float_or_a_string_is_damaged_and_not_later() {
        for text in [
            "format = 0\n",
            "format = -1\n",
            "format = 2.0\n",
            "format = \"2\"\n",
        ] {
            assert_damaged(text);
        }
    }

    #[test]
    fn a_missing_format_is_format_one() {
        let preferences = read_text("theme = \"light\"\n");
        assert_eq!(preferences.theme(), Some(WindowTheme::Light));
        assert!(preferences.to_toml().unwrap().contains("format = 1"));
    }

    #[test]
    fn an_empty_file_is_the_defaults() {
        let preferences = read_text("");
        assert_eq!(preferences, Preferences::default());
        assert_eq!(preferences.theme(), None);
        assert_eq!(preferences.language(), None);
        assert!(preferences.unknown_values().is_empty());
    }

    #[test]
    fn an_unknown_theme_is_listed_and_the_language_is_still_read() {
        let preferences = read_text("theme = \"solarized\"\nlanguage = \"fr\"\n");
        assert_eq!(preferences.theme(), None);
        assert_eq!(preferences.language(), Some(WindowLanguage::French));
        assert_eq!(
            preferences.unknown_values(),
            vec![unknown("theme", "solarized")]
        );
    }

    #[test]
    fn an_unknown_language_is_listed_and_the_theme_is_still_read() {
        let preferences = read_text("theme = \"light\"\nlanguage = \"de\"\n");
        assert_eq!(preferences.theme(), Some(WindowTheme::Light));
        assert_eq!(preferences.language(), None);
        assert_eq!(
            preferences.unknown_values(),
            vec![unknown("language", "de")]
        );
    }

    #[test]
    fn a_value_of_the_wrong_type_is_unknown_and_does_not_refuse_the_file() {
        let preferences = read_text("theme = 3\nlanguage = true\n");
        assert_eq!(preferences.theme(), None);
        assert_eq!(preferences.language(), None);
        assert_eq!(
            preferences.unknown_values(),
            vec![unknown("theme", "3"), unknown("language", "true")]
        );
    }

    #[test]
    fn apply_answers_whether_the_document_changed() {
        let mut preferences = Preferences::default();
        let light = PreferenceChange::Theme(WindowTheme::Light);
        let french = PreferenceChange::Language(Some(WindowLanguage::French));
        assert!(preferences.apply(light));
        assert!(!preferences.apply(light));
        assert!(preferences.apply(french));
        assert!(!preferences.apply(french));
        assert!(preferences.apply(PreferenceChange::Theme(WindowTheme::Dracula)));
    }

    #[test]
    fn choosing_the_language_of_windows_removes_the_key() {
        let mut preferences = read_text("language = \"fr\"\n");
        assert!(preferences.apply(PreferenceChange::Language(None)));
        assert_eq!(preferences, Preferences::default());
        assert!(!preferences.apply(PreferenceChange::Language(None)));
    }

    #[test]
    fn unknown_keys_at_the_root_and_in_a_nested_table_survive_a_rewrite() {
        let text = "format = 1\nfuture = \"kept\"\n[outer.inner]\ndepth = 2\n";
        let preferences = read_text(text);
        let written = preferences.to_toml().unwrap();
        assert_eq!(read_text(&written), preferences);
    }

    #[test]
    fn parsing_the_word_of_a_choice_gives_the_choice_back() {
        for theme in WindowTheme::ALL {
            assert_eq!(WindowTheme::parse(theme.as_str()), Some(theme));
        }
        for language in WindowLanguage::ALL {
            assert_eq!(WindowLanguage::parse(language.as_str()), Some(language));
        }
    }

    #[test]
    fn other_spellings_are_refused() {
        for text in ["Dracula", "LIGHT", "", "light "] {
            assert_eq!(WindowTheme::parse(text), None, "{text:?}");
        }
        for text in ["EN", "fr-FR", "", "french"] {
            assert_eq!(WindowLanguage::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_preferences_error_maps_to_its_cause() {
        let path = PathBuf::from("preferences.toml");
        let unusable = CoreError::Read {
            path: path.clone(),
            source: std::io::Error::other("access denied"),
        };
        let expected = PreferencesCause::Unusable(unusable.cause());
        assert_eq!(PreferencesError::from(unusable).cause(), expected);

        let later = PreferencesError::LaterFormat {
            path: path.clone(),
            found: 9,
            expected: 1,
        };
        assert_eq!(
            later.cause(),
            PreferencesCause::LaterFormat {
                path,
                found: 9,
                expected: 1,
            }
        );

        let serialize = PreferencesError::Serialize {
            source: "no such shape".into(),
        };
        assert_eq!(
            serialize.cause(),
            PreferencesCause::Serialize {
                detail: "no such shape".to_owned(),
            }
        );
    }
}
