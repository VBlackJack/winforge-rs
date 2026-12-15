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

//! What a run of settings left behind.
//!
//! A settings run is a plan of settings, so the record is named by a [`PlanId`] like a receipt
//! is, and one line is kept per setting. The record exists for one reason: a line holds the
//! value that was in the registry **before** the run wrote its own, which is the only thing
//! that would let a later program put it back.
//!
//! It lives in its own file type, in its own folder, and never in the receipts folder: the
//! receipt lister keeps every file there whose extension is `json` and whose name does not end
//! in `.resume.json`, so a settings record placed there would be read as a corrupt receipt.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::plan::PlanId;
use crate::setting::{KeyPath, RegistryValue, SettingHive, SettingId, ValueName};

/// The format version written into every settings record, so a later reader knows what it has.
pub const SETTINGS_RECORD_FORMAT: u32 = 1;

/// The oldest settings record format this build still reads.
///
/// A format number lower than this, or higher than [`SETTINGS_RECORD_FORMAT`], is refused. It is
/// read as a range, never compared for equality, so that raising the current number later does
/// not orphan the files this build wrote.
pub const MIN_SETTINGS_RECORD_FORMAT: u32 = 1;

/// What was under a registry value before a run wrote to it.
///
/// **Absent is not empty.** A value that did not exist is not a number zero and not an empty
/// string: restoring it means deleting the value, while restoring a zero or an empty string
/// means writing one. A model that folds the two together (an `Option` flattened to a default,
/// a missing JSON field read back as an empty string) makes a restore leave behind a value the
/// computer never had, so absence has its own variant, which carries nothing and cannot be
/// mistaken for a [`PreviousValue::Present`] holding an empty value.
///
/// There is deliberately **no `#[serde(other)]` fallback**. That attribute must sit on a unit
/// variant, so on an internally tagged enum the fallback throws the payload away, and here the
/// payload is the value that was replaced. A variant this build does not know is refused.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviousValue {
    /// The value did not exist.
    Absent,
    /// The value existed, with a kind this build can write.
    Present {
        /// What it held.
        value: RegistryValue,
    },
    /// The value existed with a kind this build cannot write, such as a binary value. Its bytes
    /// are kept so that nothing the computer held is lost, even though nothing here replays it.
    Other {
        /// The registry kind, as text, for example `REG_BINARY`.
        registry_type: String,
        /// The raw data, in lower case hexadecimal, two digits per byte.
        data_hex: String,
    },
    /// The value could not be read, so nothing is known about it. A setting recorded with this
    /// was not written: a value that cannot be recorded is not replaced.
    Unknown,
}

impl PreviousValue {
    /// Whether the value in place is already `wanted`, so that nothing needs to be written.
    ///
    /// Only a present value of the same kind and content holds it. An absent value never does,
    /// not even for a wanted zero or an empty string, and a value of a kind this build cannot
    /// write or could not read does not either. The run that applies a setting and the report
    /// of what is in place both ask this, so that they cannot disagree.
    #[must_use]
    pub fn already_holds(&self, wanted: &RegistryValue) -> bool {
        matches!(self, Self::Present { value } if value == wanted)
    }
}

/// What became of one setting.
///
/// Exhaustive on purpose, with no fallback: a new outcome has to be classified wherever this is
/// matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingOutcome {
    /// The value was different (or absent) and the run wrote the wanted one.
    Written,
    /// The value was already the wanted one, so nothing was written. Without this variant the
    /// record would claim a write that did nothing, with a previous value identical to the new
    /// one, indistinguishable from a real change.
    AlreadyCorrect,
    /// The previous value was read and a write was about to happen, and nothing recorded
    /// whether it did.
    ///
    /// A reader may conclude that the `previous` value of the line is trustworthy: it was read
    /// before anything was written, and the line reached the disk before the write was tried.
    /// A reader may **not** conclude whether the value was changed. It may be untouched, or it
    /// may be the wanted one already, and only the registry itself can tell. Finding this does
    /// not prove the program was interrupted either: it proves only that the outcome went
    /// unrecorded. The line is written ahead of its write, so the previous value is on disk
    /// before it can have been replaced, and it is revised once the write has reported.
    OutcomeNotRecorded,
    /// The setting could not be read or written. The run went on with the next one.
    Failed {
        /// What went wrong, in English, for a log and a maintainer.
        detail: String,
    },
}

impl SettingOutcome {
    /// Whether the registry is known to have been changed for this setting. It is `false` for
    /// [`Self::OutcomeNotRecorded`]: that outcome knows nothing about the write.
    #[must_use]
    pub const fn changed_the_registry(&self) -> bool {
        matches!(self, Self::Written)
    }
}

/// One setting of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingRecordLine {
    /// The setting.
    pub setting_id: SettingId,
    /// Its name, so the record reads on its own.
    pub name: String,
    /// The hive it lives in.
    pub hive: SettingHive,
    /// The key that holds the value, below the hive.
    pub key_path: KeyPath,
    /// The name of the value.
    pub value_name: ValueName,
    /// What was there before the run touched it.
    pub previous: PreviousValue,
    /// The value the run wrote, or tried to write when the outcome is a failure.
    pub written: RegistryValue,
    /// What became of it.
    pub outcome: SettingOutcome,
}

/// Everything one settings run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsRecord {
    /// The format of this file. A file without it is refused at read time.
    pub format: u32,
    /// The settings plan this record belongs to.
    pub plan_id: PlanId,
    /// When the run started.
    pub started_at: Timestamp,
    /// When it finished, or nothing while it is still going or if it stopped before the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
    /// One line per setting, in the order they were carried out.
    pub lines: Vec<SettingRecordLine>,
}

impl SettingsRecord {
    /// How many settings the run changed in the registry.
    #[must_use]
    pub fn written(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.outcome.changed_the_registry())
            .count()
    }

    /// How many settings failed.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| matches!(line.outcome, SettingOutcome::Failed { .. }))
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::{PreviousValue, SettingOutcome};
    use crate::setting::RegistryValue;

    fn empty_text() -> PreviousValue {
        PreviousValue::Present {
            value: RegistryValue::Sz {
                value: String::new(),
            },
        }
    }

    #[test]
    fn an_absent_value_is_not_an_empty_one_in_the_text_it_is_written_as() {
        let absent = serde_json::to_string(&PreviousValue::Absent).unwrap();
        let empty = serde_json::to_string(&empty_text()).unwrap();
        let zero = serde_json::to_string(&PreviousValue::Present {
            value: RegistryValue::Dword { value: 0 },
        })
        .unwrap();
        assert_ne!(absent, empty);
        assert_ne!(absent, zero);
        assert_ne!(empty, zero);
    }

    #[test]
    fn absent_empty_and_zero_each_read_back_as_themselves() {
        let all = [
            PreviousValue::Absent,
            empty_text(),
            PreviousValue::Present {
                value: RegistryValue::Dword { value: 0 },
            },
            PreviousValue::Other {
                registry_type: "REG_BINARY".to_owned(),
                data_hex: "0a0b".to_owned(),
            },
            PreviousValue::Unknown,
        ];
        for value in &all {
            let json = serde_json::to_string(value).unwrap();
            assert_eq!(
                &serde_json::from_str::<PreviousValue>(&json).unwrap(),
                value
            );
        }
        assert_ne!(PreviousValue::Absent, empty_text());
    }

    #[test]
    fn a_previous_value_kind_this_build_does_not_know_is_refused_not_folded() {
        let error = serde_json::from_str::<PreviousValue>(r#"{"kind":"qword","value":1}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown variant"), "{error}");
    }

    #[test]
    fn an_absent_value_never_already_holds_a_wanted_zero_or_empty_string() {
        let zero = RegistryValue::Dword { value: 0 };
        let empty = RegistryValue::Sz {
            value: String::new(),
        };
        assert!(!PreviousValue::Absent.already_holds(&zero));
        assert!(!PreviousValue::Absent.already_holds(&empty));
        assert!(!PreviousValue::Unknown.already_holds(&zero));
        assert!(
            PreviousValue::Present {
                value: zero.clone()
            }
            .already_holds(&zero)
        );
        assert!(!PreviousValue::Present { value: zero }.already_holds(&empty));
        assert!(empty_text().already_holds(&empty));
    }

    #[test]
    fn only_a_written_outcome_changed_the_registry() {
        assert!(SettingOutcome::Written.changed_the_registry());
        assert!(!SettingOutcome::AlreadyCorrect.changed_the_registry());
        assert!(
            !SettingOutcome::Failed {
                detail: "no".to_owned()
            }
            .changed_the_registry()
        );
    }
}
