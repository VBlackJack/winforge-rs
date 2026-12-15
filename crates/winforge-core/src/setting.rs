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

//! One Windows setting, as the catalog declares it.
//!
//! This module is the declaration side only. It names a registry value under the current
//! user's hive and the value the catalog wants there. Nothing here reads or writes the
//! registry: the program that applies a setting, and the record it keeps of what it
//! replaced, are separate pieces of work.
//!
//! Two decisions are made by the types, so that a catalog file cannot state the opposite:
//!
//! - the hive is a closed enum with one variant, so a machine-wide declaration is refused when
//!   the file is read, not when somebody tries to apply it;
//! - the value is a tagged enum with no fallback, so a value kind this build does not know is
//!   refused rather than folded into something that has lost its payload.

use std::fmt;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// The format of a setting file that this build reads and writes.
///
/// A file that carries no number is format 1, so the number is optional when a person writes a
/// file and stamped when the program does. A number above this one is refused when the file is
/// read, by `catalog::toml_io::parse_setting`.
pub const SETTING_FORMAT: u32 = 1;

/// Longest setting identifier, in bytes.
const SETTING_ID_MAX_LENGTH: usize = 64;

/// Characters a setting identifier may contain, beyond lower case ASCII letters and digits.
const SETTING_ID_EXTRA: [char; 2] = ['-', '.'];

/// The separator of a registry key path.
const KEY_SEPARATOR: char = '\\';

/// A stable setting identifier, for example `show-file-extensions`.
///
/// It follows the same rule as an application identifier and is validated when it is read from
/// a file, for the reason [`crate::plan::PlanId`] is: the same text must be refused wherever it
/// comes from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SettingId(String);

/// A setting identifier, key path or value name that was refused, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingTextError {
    /// The setting identifier is empty, too long, or holds a forbidden character.
    #[error(
        "the setting identifier {0:?} is not valid: it must be 1 to 64 characters of lower case \
         ASCII letters, digits, hyphens and dots, and may not start or end with a hyphen or a dot"
    )]
    Identifier(String),
    /// The key path is empty, or starts or ends with a separator.
    #[error(
        "the registry key path {0:?} is not valid: it must not be empty and must not start or \
         end with a backslash"
    )]
    KeyPath(String),
    /// The value name is empty.
    #[error(
        "the registry value name must not be empty: the default value of a key is not a setting"
    )]
    ValueName,
}

impl SettingId {
    /// Validates `value` and keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`SettingTextError::Identifier`] when `value` is empty, longer than 64 bytes,
    /// holds anything but lower case ASCII letters, digits, hyphens and dots, or starts or ends
    /// with a hyphen or a dot.
    pub fn new(value: impl Into<String>) -> Result<Self, SettingTextError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= SETTING_ID_MAX_LENGTH
            && value.chars().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || SETTING_ID_EXTRA.contains(&c)
            })
            && !value.starts_with(SETTING_ID_EXTRA)
            && !value.ends_with(SETTING_ID_EXTRA);
        if valid {
            Ok(Self(value))
        } else {
            Err(SettingTextError::Identifier(value))
        }
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SettingId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for SettingId {
    type Error = SettingTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<SettingId> for String {
    fn from(value: SettingId) -> Self {
        value.0
    }
}

/// A registry key path below the hive, for example `Software\Microsoft\Windows`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct KeyPath(String);

impl KeyPath {
    /// Validates `value` and keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`SettingTextError::KeyPath`] when `value` is empty or starts or ends with a
    /// backslash.
    pub fn new(value: impl Into<String>) -> Result<Self, SettingTextError> {
        let value = value.into();
        if value.is_empty() || value.starts_with(KEY_SEPARATOR) || value.ends_with(KEY_SEPARATOR) {
            Err(SettingTextError::KeyPath(value))
        } else {
            Ok(Self(value))
        }
    }

    /// The path as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for KeyPath {
    type Error = SettingTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<KeyPath> for String {
    fn from(value: KeyPath) -> Self {
        value.0
    }
}

/// The name of a value under a key. Never empty: the unnamed default value is not a setting.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ValueName(String);

impl ValueName {
    /// Validates `value` and keeps it.
    ///
    /// # Errors
    ///
    /// Returns [`SettingTextError::ValueName`] when `value` is empty.
    pub fn new(value: impl Into<String>) -> Result<Self, SettingTextError> {
        let value = value.into();
        if value.is_empty() {
            Err(SettingTextError::ValueName)
        } else {
            Ok(Self(value))
        }
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ValueName {
    type Error = SettingTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl From<ValueName> for String {
    fn from(value: ValueName) -> Self {
        value.0
    }
}

/// The registry hive a setting lives in.
///
/// There is exactly one variant, on purpose. A setting that wrote to a machine-wide hive would
/// need elevation and would change the computer for every account, and this feature is a
/// per-user one. With one variant, a catalog file that names `HKLM` (or anything else) does
/// not parse: the refusal happens when the file is read, and no code downstream can be handed
/// a machine-wide setting. Adding a second variant is a decision about the whole feature, not
/// an edit to this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SettingHive {
    /// `HKEY_CURRENT_USER`, the registry of the account the program runs as.
    #[serde(rename = "HKCU")]
    CurrentUser,
}

impl fmt::Display for SettingHive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::CurrentUser => "HKCU",
        })
    }
}

/// A registry value: its kind and its content.
///
/// Every variant is a struct variant. An internally tagged enum cannot serialise a newtype
/// variant over a primitive (`Dword(u32)` fails when it is written, not when it is declared),
/// so the content is always a named field.
///
/// There is deliberately **no `#[serde(other)]` fallback**. That attribute must sit on a unit
/// variant, so on an internally tagged enum the fallback throws the payload away. For a value
/// the payload is the value: a fallback would turn a recorded prior value into nothing, which
/// is the one thing the record of a change exists to prevent. A kind this build does not know
/// is refused instead. The same hazard is written up in `docs/roadmap.md`, in the item on
/// removing one application from a receipt written by a later build.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RegistryValue {
    /// A 32-bit number (`REG_DWORD`).
    Dword {
        /// The number.
        value: u32,
    },
    /// A string (`REG_SZ`).
    Sz {
        /// The text.
        value: String,
    },
}

/// One Windows setting the catalog can apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    /// The format of the file this was read from, or [`SETTING_FORMAT`] when the program
    /// writes one. Absent means format 1. It is the first key of a written file, so that a
    /// person opening it finds it without scrolling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    /// The identifier a command line and a record name it by.
    pub id: SettingId,
    /// The name shown to the user.
    pub name: String,
    /// One sentence on what the person gains, shown to the user.
    pub description: String,
    /// The hive the value lives in. Only the current user's.
    pub hive: SettingHive,
    /// The key that holds the value, below the hive.
    pub key_path: KeyPath,
    /// The name of the value.
    pub value_name: ValueName,
    /// What the value should be once the setting is applied. The declared type is what the
    /// program intends to write: for a value absent before the first write it is a declaration,
    /// not an observation.
    pub wanted: RegistryValue,
    /// Notes for whoever maintains the entry, never shown to the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maintainer_notes: Vec<String>,
    /// The day the declaration was last measured on a real machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_verified: Option<Date>,
    /// Whether the key and the value were read on a real machine on `last_verified`. For a
    /// value found absent it cannot cover the type of `wanted`, because an absent value has no
    /// type to read; `maintainer_notes` says what each entry did and did not measure.
    #[serde(default)]
    pub verified: bool,
}

#[cfg(test)]
mod tests {
    use super::{KeyPath, RegistryValue, Setting, SettingId, SettingTextError, ValueName};

    const DECLARATION: &str = r#"
id = "show-file-extensions"
name = "Show file extensions"
description = "File names show their extension."
hive = "HKCU"
key_path = 'Software\Example\Advanced'
value_name = "HideFileExt"

[wanted]
kind = "dword"
value = 0
"#;

    #[test]
    fn a_current_user_declaration_is_read() {
        let setting: Setting = toml::from_str(DECLARATION).unwrap();
        assert_eq!(setting.id.as_str(), "show-file-extensions");
        assert_eq!(setting.wanted, RegistryValue::Dword { value: 0 });
        assert!(!setting.verified);
    }

    #[test]
    fn a_machine_wide_hive_is_refused_naming_the_hive() {
        for hive in ["HKLM", "HKEY_LOCAL_MACHINE", "hkcu", ""] {
            let text = DECLARATION.replace("hive = \"HKCU\"", &format!("hive = \"{hive}\""));
            let error = toml::from_str::<Setting>(&text).unwrap_err().to_string();
            assert!(
                error.contains("unknown variant") && error.contains("HKCU"),
                "{hive:?} was not refused with a message naming the problem: {error}"
            );
        }
    }

    #[test]
    fn both_value_kinds_survive_a_round_trip_through_toml_and_json() {
        let values = [
            RegistryValue::Dword { value: u32::MAX },
            RegistryValue::Sz {
                value: "Consolas".to_owned(),
            },
        ];
        for value in values {
            let mut setting: Setting = toml::from_str(DECLARATION).unwrap();
            setting.wanted = value.clone();
            let text = toml::to_string_pretty(&setting).unwrap();
            assert_eq!(toml::from_str::<Setting>(&text).unwrap().wanted, value);
            let json = serde_json::to_string(&value).unwrap();
            assert_eq!(serde_json::from_str::<RegistryValue>(&json).unwrap(), value);
        }
    }

    #[test]
    fn a_value_kind_this_build_does_not_know_is_refused_not_folded() {
        let error = serde_json::from_str::<RegistryValue>(r#"{"kind":"qword","value":1}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown variant"), "{error}");
    }

    #[test]
    fn a_value_whose_content_does_not_fit_its_kind_is_refused() {
        let too_big = r#"{"kind":"dword","value":4294967296}"#;
        assert!(serde_json::from_str::<RegistryValue>(too_big).is_err());
        let wrong_type = r#"{"kind":"sz","value":7}"#;
        assert!(serde_json::from_str::<RegistryValue>(wrong_type).is_err());
    }

    #[test]
    fn an_identifier_follows_the_catalog_rule() {
        assert!(SettingId::new("show-file-extensions").is_ok());
        for value in ["", "Show", "has space", "-edge", "edge.", &"a".repeat(65)] {
            assert!(
                matches!(SettingId::new(value), Err(SettingTextError::Identifier(_))),
                "{value:?} should be refused"
            );
        }
    }

    #[test]
    fn a_key_path_and_a_value_name_are_checked_when_read() {
        assert!(KeyPath::new(r"Software\Example").is_ok());
        for value in ["", r"\Software", r"Software\"] {
            assert!(KeyPath::new(value).is_err(), "{value:?} should be refused");
        }
        assert!(ValueName::new("").is_err());
        let text = DECLARATION.replace("value_name = \"HideFileExt\"", "value_name = \"\"");
        assert!(toml::from_str::<Setting>(&text).is_err());
    }
}
