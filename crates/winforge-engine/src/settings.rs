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

//! Applying Windows settings, and keeping the record of what they replaced.
//!
//! Each setting is read first, compared with the wanted value, and written only when it
//! differs. Both values go into a [`SettingsRecord`] either way, and a failure on one setting is
//! recorded and the run goes on with the next.
//!
//! # The registry is injected
//!
//! Nothing here touches the registry directly. Every read and write goes through
//! [`RegistryAccess`], the way [`crate::tools::ToolProbe`] stands in front of the tools a
//! source needs. [`SystemRegistry`] is the real implementation, and it is the only code in this
//! module that reaches a machine. Every test of this module supplies its own implementation.
//!
//! # The record
//!
//! A settings record is kept in **its own folder**, which the caller passes in, and never in
//! the receipts folder: the receipt lister keeps every file there whose extension is `json` and
//! whose name does not end in `.resume.json`, so a settings record placed there would be read
//! as a corrupt receipt. The caller also holds the run lock of the **receipts** folder
//! ([`crate::run_lock::acquire_run_lock`]), not of the record folder, for the length of the call:
//! it is the per-account lock, so that a settings run and an install run never overlap.
//!
//! The record is rewritten **after each setting**, not once at the end. It is written through a
//! temporary file and a rename, so a stop before the rename of a single final write would leave
//! no trace of the settings already written, and the values they replaced would be gone for
//! good. That is the one failure where losing the record cannot be recovered, and a handful of
//! renames is a negligible price for avoiding it.
//!
//! A setting that is going to be written is also recorded **before** its write, with the
//! previous value and [`SettingOutcome::OutcomeNotRecorded`], and revised afterwards. Without
//! that, a stop between the registry write and the rewrite would change a value and keep
//! nothing of what was there.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::Deserialize;
use winforge_core::plan::PlanId;
use winforge_core::setting::{KeyPath, RegistryValue, Setting, SettingHive, ValueName};
use winforge_core::setting_record::{
    MIN_SETTINGS_RECORD_FORMAT, PreviousValue, SETTINGS_RECORD_FORMAT, SettingOutcome,
    SettingRecordLine, SettingsRecord,
};

use crate::error::{EngineError, IoAction};
use crate::receipts::{parse_json, plan_file_name, read_text};

/// Reads and writes one registry value. The only door to the registry of a machine.
pub trait RegistryAccess {
    /// What is under the value now.
    ///
    /// A key or a value that does not exist is [`PreviousValue::Absent`], not an error.
    ///
    /// # Errors
    ///
    /// Returns the reason in English when the value cannot be read for any other cause.
    fn read(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
    ) -> std::result::Result<PreviousValue, String>;

    /// Writes `value`, creating the key when it is missing.
    ///
    /// # Errors
    ///
    /// Returns the reason in English when the value cannot be written.
    fn write(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
        value: &RegistryValue,
    ) -> std::result::Result<(), String>;
}

/// The registry of this computer, for the account the program runs as.
///
/// Anywhere but Windows it reads and writes nothing and says why.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRegistry;

#[cfg(windows)]
impl RegistryAccess for SystemRegistry {
    fn read(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
    ) -> std::result::Result<PreviousValue, String> {
        windows_impl::read(hive, key, name)
    }

    fn write(
        &self,
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
        value: &RegistryValue,
    ) -> std::result::Result<(), String> {
        windows_impl::write(hive, key, name, value)
    }
}

#[cfg(not(windows))]
impl RegistryAccess for SystemRegistry {
    fn read(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        _name: &ValueName,
    ) -> std::result::Result<PreviousValue, String> {
        Err(NOT_WINDOWS.to_owned())
    }

    fn write(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        _name: &ValueName,
        _value: &RegistryValue,
    ) -> std::result::Result<(), String> {
        Err(NOT_WINDOWS.to_owned())
    }
}

#[cfg(not(windows))]
const NOT_WINDOWS: &str = "the registry is a Windows concept";

#[cfg(windows)]
mod windows_impl {
    use std::fmt::Write as _;

    use windows_registry::{CURRENT_USER, Key, Type};
    use winforge_core::setting::{KeyPath, RegistryValue, SettingHive, ValueName};
    use winforge_core::setting_record::PreviousValue;

    /// `ERROR_FILE_NOT_FOUND` as an HRESULT.
    const NOT_FOUND: u32 = 0x8007_0002;
    /// `ERROR_PATH_NOT_FOUND` as an HRESULT.
    const PATH_NOT_FOUND: u32 = 0x8007_0003;

    const fn root(hive: SettingHive) -> &'static Key {
        match hive {
            SettingHive::CurrentUser => CURRENT_USER,
        }
    }

    fn is_missing(hresult: i32) -> bool {
        let code = hresult.cast_unsigned();
        code == NOT_FOUND || code == PATH_NOT_FOUND
    }

    const fn type_name(kind: Type) -> &'static str {
        match kind {
            Type::U32 => "REG_DWORD",
            Type::U64 => "REG_QWORD",
            Type::String => "REG_SZ",
            Type::ExpandString => "REG_EXPAND_SZ",
            Type::MultiString => "REG_MULTI_SZ",
            Type::Bytes => "REG_BINARY",
            Type::Other(_) => "REG_UNKNOWN",
        }
    }

    pub(super) fn read(
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
    ) -> Result<PreviousValue, String> {
        let opened = match root(hive).options().read().open(key.as_str()) {
            Ok(opened) => opened,
            Err(error) if is_missing(error.code().0) => return Ok(PreviousValue::Absent),
            Err(error) => return Err(error.message()),
        };
        let value = match opened.get_value(name.as_str()) {
            Ok(value) => value,
            Err(error) if is_missing(error.code().0) => return Ok(PreviousValue::Absent),
            Err(error) => return Err(error.message()),
        };
        match value.ty() {
            Type::U32 => {
                let bytes: [u8; 4] = value
                    .as_ref()
                    .try_into()
                    .map_err(|_| "a REG_DWORD value is not four bytes long".to_owned())?;
                Ok(PreviousValue::Present {
                    value: RegistryValue::Dword {
                        value: u32::from_le_bytes(bytes),
                    },
                })
            }
            Type::String => {
                let text = String::try_from(value).map_err(|error| error.message())?;
                Ok(PreviousValue::Present {
                    value: RegistryValue::Sz { value: text },
                })
            }
            other => {
                let mut data_hex = String::new();
                for byte in value.as_ref() {
                    // Writing into a `String` cannot fail.
                    let _ = write!(data_hex, "{byte:02x}");
                }
                Ok(PreviousValue::Other {
                    registry_type: type_name(other).to_owned(),
                    data_hex,
                })
            }
        }
    }

    pub(super) fn write(
        hive: SettingHive,
        key: &KeyPath,
        name: &ValueName,
        value: &RegistryValue,
    ) -> Result<(), String> {
        let opened = root(hive)
            .create(key.as_str())
            .map_err(|error| error.message())?;
        match value {
            RegistryValue::Dword { value } => opened.set_u32(name.as_str(), *value),
            RegistryValue::Sz { value } => opened.set_string(name.as_str(), value),
        }
        .map_err(|error| error.message())
    }
}

/// Why a settings run or a settings record could not go on.
///
/// A failure of one setting is not here: it is a [`SettingOutcome::Failed`] line in the record.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// A file could not be read or written, or is not a settings record.
    #[error(transparent)]
    Engine(#[from] EngineError),
    /// A settings record in a format this build does not read.
    #[error(
        "{} is a settings record in format {found}; this build reads formats \
         {MIN_SETTINGS_RECORD_FORMAT} to {expected}",
        .path.display()
    )]
    Format {
        /// The file.
        path: PathBuf,
        /// The number it carries.
        found: u32,
        /// The newest number this build reads.
        expected: u32,
    },
}

/// The file a settings run's record is written to, inside the caller's folder.
///
/// # Errors
///
/// Returns an error when the plan identifier is not a single file name, so that a tampered
/// identifier cannot name a file outside `directory`.
pub fn settings_record_path(directory: &Path, plan_id: &PlanId) -> Result<PathBuf, SettingsError> {
    let name = plan_file_name(IoAction::Write, directory, plan_id, ".json")?;
    Ok(directory.join(name))
}

/// Reads a settings record back.
///
/// The format number is read on its own and checked as a range before the body is parsed, as
/// the receipt reader does, so that a record from a later build whose body this build cannot
/// parse is refused as a format refusal naming both numbers, not as a parse error.
///
/// # Errors
///
/// Returns an error when the file cannot be read, is not a settings record, carries no format
/// number, or was written in a format this build does not read.
pub fn read_settings_record(path: &Path) -> Result<SettingsRecord, SettingsError> {
    let text = read_text(path)?;
    let probe: FormatProbe = parse_json(path, &text)?;
    if !(MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT).contains(&probe.format) {
        return Err(SettingsError::Format {
            path: path.to_path_buf(),
            found: probe.format,
            expected: SETTINGS_RECORD_FORMAT,
        });
    }
    Ok(parse_json(path, &text)?)
}

/// The one field of a settings record that is read before the rest. The rename keeps the
/// helper's name out of the message a person reads, for the reason given on the receipt reader.
#[derive(Deserialize)]
#[serde(rename = "SettingsRecord")]
struct FormatProbe {
    format: u32,
}

/// Applies `settings` in order and keeps the record of the run in `directory`.
///
/// For each setting the value is read, compared with the wanted one, and written only when
/// they differ. An absent value is never equal to a wanted zero or empty string: it is written.
/// A value that cannot be read is not written, because what it held could not be recorded. A
/// failure on one setting is recorded as such and does not stop the others.
///
/// The record is first written empty, before the registry is touched, so that an unwritable
/// folder is found out while nothing has changed. It is then rewritten after each setting. A
/// record that cannot be written stops the run at once, before the next setting is touched,
/// and the lines already on disk stay.
///
/// The caller holds the run lock of the **receipts** folder for the length of the call, which is
/// the per-account lock, so that a settings run and an install run never overlap. It is not
/// the lock of `directory`.
///
/// # Errors
///
/// Returns an error when the record cannot be written. Registry failures are lines of the
/// record, never an error here.
pub fn apply_settings<R: RegistryAccess + ?Sized>(
    registry: &R,
    settings: &[Setting],
    plan_id: PlanId,
    started_at: Timestamp,
    directory: &Path,
) -> Result<SettingsRecord, SettingsError> {
    let path = settings_record_path(directory, &plan_id)?;
    let mut record = SettingsRecord {
        format: SETTINGS_RECORD_FORMAT,
        plan_id,
        started_at,
        finished_at: None,
        lines: Vec::with_capacity(settings.len()),
    };
    write_record(&path, &record)?;
    for setting in settings {
        apply_one(registry, setting, &path, &mut record)?;
    }
    record.finished_at = Some(Timestamp::now());
    write_record(&path, &record)?;
    Ok(record)
}

/// Carries out one setting and leaves its line, in its final state, in `record` and on disk.
///
/// When a write is going to happen, the line is first written to disk with the previous value
/// and [`SettingOutcome::OutcomeNotRecorded`], and only then is the registry written. After the
/// write the same line is rewritten with what happened. A setting already correct performs no
/// write and needs no line ahead of one. If the line cannot reach the disk, the registry is not
/// written for this setting and the error is returned.
fn apply_one<R: RegistryAccess + ?Sized>(
    registry: &R,
    setting: &Setting,
    path: &Path,
    record: &mut SettingsRecord,
) -> Result<(), SettingsError> {
    let line = |previous: PreviousValue, outcome: SettingOutcome| SettingRecordLine {
        setting_id: setting.id.clone(),
        name: setting.name.clone(),
        hive: setting.hive,
        key_path: setting.key_path.clone(),
        value_name: setting.value_name.clone(),
        previous,
        written: setting.wanted.clone(),
        outcome,
    };
    let previous = match registry.read(setting.hive, &setting.key_path, &setting.value_name) {
        Err(detail) => {
            record.lines.push(line(
                PreviousValue::Unknown,
                SettingOutcome::Failed {
                    detail: format!("cannot read the value, so it was left alone: {detail}"),
                },
            ));
            return write_record(path, record);
        }
        Ok(previous) => previous,
    };
    if previous.already_holds(&setting.wanted) {
        record
            .lines
            .push(line(previous, SettingOutcome::AlreadyCorrect));
        return write_record(path, record);
    }
    record
        .lines
        .push(line(previous, SettingOutcome::OutcomeNotRecorded));
    write_record(path, record)?;
    let outcome = match registry.write(
        setting.hive,
        &setting.key_path,
        &setting.value_name,
        &setting.wanted,
    ) {
        Ok(()) => SettingOutcome::Written,
        Err(detail) => SettingOutcome::Failed {
            detail: format!("cannot write the value: {detail}"),
        },
    };
    if let Some(last) = record.lines.last_mut() {
        last.outcome = outcome;
    }
    write_record(path, record)
}

/// Writes the record through a temporary file and a rename, flushing the file to the disk
/// before the rename so that a power cut cannot leave a renamed file with nothing in it.
fn write_record(path: &Path, record: &SettingsRecord) -> Result<(), SettingsError> {
    use std::io::Write as _;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| EngineError::io(IoAction::Create, parent, error))?;
    }
    let text = serde_json::to_string_pretty(record).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    let temporary = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| EngineError::io(IoAction::Write, &temporary, error))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| EngineError::io(IoAction::Write, &temporary, error))?;
    drop(file);
    std::fs::rename(&temporary, path)
        .map_err(|error| EngineError::io(IoAction::Save, path, error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;

    use jiff::Timestamp;
    use winforge_core::plan::PlanId;
    use winforge_core::setting::{
        KeyPath, RegistryValue, Setting, SettingHive, SettingId, ValueName,
    };
    use winforge_core::setting_record::{PreviousValue, SettingOutcome, SettingsRecord};

    use super::{
        RegistryAccess, SettingsError, apply_settings, read_settings_record, settings_record_path,
    };

    /// The key every test setting lives under.
    const TEST_KEY: &str = r"Software\WinForgeTest";

    /// The cell of a value: its hive, its key and its name, so that a value written under one
    /// location is never read back from another.
    fn cell(hive: SettingHive, key: &KeyPath, name: &ValueName) -> String {
        format!("{hive}\\{}\\{}", key.as_str(), name.as_str())
    }

    /// The cell of a value of the test key, by name.
    fn test_cell(name: &str) -> String {
        format!("HKCU\\{TEST_KEY}\\{name}")
    }

    /// A registry kept in memory. It is the only registry any test here reaches. Its values
    /// are keyed on the hive, the key and the name together.
    #[derive(Default)]
    struct FakeRegistry {
        values: RefCell<HashMap<String, PreviousValue>>,
        unreadable: Vec<String>,
        unwritable: Vec<String>,
        writes: RefCell<Vec<String>>,
        /// A file read just before the named value is written, to see the record as it is
        /// on disk at that moment.
        snapshot_before: Option<(String, PathBuf)>,
        snapshots: RefCell<Vec<SettingsRecord>>,
        /// A folder created just before the named value is read, to make the record's
        /// temporary file impossible to create from then on.
        block_before_read: Option<(String, PathBuf)>,
        /// A value whose write panics, standing in for a process that dies mid-list.
        crash_on: Option<String>,
    }

    impl FakeRegistry {
        fn with(self, name: &str, value: PreviousValue) -> Self {
            self.values.borrow_mut().insert(test_cell(name), value);
            self
        }

        fn has(&self, name: &str) -> Option<PreviousValue> {
            self.values.borrow().get(&test_cell(name)).cloned()
        }
    }

    impl RegistryAccess for FakeRegistry {
        fn read(
            &self,
            hive: SettingHive,
            key: &KeyPath,
            name: &ValueName,
        ) -> Result<PreviousValue, String> {
            if let Some((target, blocker)) = &self.block_before_read
                && target == name.as_str()
            {
                std::fs::create_dir_all(blocker).unwrap();
            }
            if self.unreadable.iter().any(|n| n == name.as_str()) {
                return Err("access denied".to_owned());
            }
            Ok(self
                .values
                .borrow()
                .get(&cell(hive, key, name))
                .cloned()
                .unwrap_or(PreviousValue::Absent))
        }

        fn write(
            &self,
            hive: SettingHive,
            key: &KeyPath,
            name: &ValueName,
            value: &RegistryValue,
        ) -> Result<(), String> {
            if let Some((target, path)) = &self.snapshot_before
                && target == name.as_str()
            {
                self.snapshots
                    .borrow_mut()
                    .extend(read_settings_record(path).ok());
            }
            assert!(
                self.crash_on.as_deref() != Some(name.as_str()),
                "the process died"
            );
            self.writes.borrow_mut().push(name.as_str().to_owned());
            if self.unwritable.iter().any(|n| n == name.as_str()) {
                return Err("key is locked".to_owned());
            }
            self.values.borrow_mut().insert(
                cell(hive, key, name),
                PreviousValue::Present {
                    value: value.clone(),
                },
            );
            Ok(())
        }
    }

    fn dword(value: u32) -> RegistryValue {
        RegistryValue::Dword { value }
    }

    fn text(value: &str) -> RegistryValue {
        RegistryValue::Sz {
            value: value.to_owned(),
        }
    }

    fn present(value: RegistryValue) -> PreviousValue {
        PreviousValue::Present { value }
    }

    fn setting(name: &str, wanted: RegistryValue) -> Setting {
        Setting {
            format: None,
            id: SettingId::new(format!("test-{}", name.to_lowercase())).unwrap(),
            name: format!("Setting {name}"),
            description: "A test setting.".to_owned(),
            hive: SettingHive::CurrentUser,
            key_path: KeyPath::new(TEST_KEY).unwrap(),
            value_name: ValueName::new(name).unwrap(),
            wanted,
            maintainer_notes: Vec::new(),
            last_verified: None,
            verified: false,
        }
    }

    fn plan_id() -> PlanId {
        PlanId::from_text("20261215T100000000Z")
    }

    fn run(
        registry: &FakeRegistry,
        settings: &[Setting],
        directory: &std::path::Path,
    ) -> SettingsRecord {
        apply_settings(
            registry,
            settings,
            plan_id(),
            "2026-12-15T10:00:00Z".parse::<Timestamp>().unwrap(),
            directory,
        )
        .unwrap()
    }

    #[test]
    fn a_value_that_differs_is_written_and_the_old_one_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default().with("Mode", present(dword(1)));
        let record = run(&registry, &[setting("Mode", dword(0))], dir.path());
        let line = &record.lines[0];
        assert_eq!(line.outcome, SettingOutcome::Written);
        assert_eq!(line.previous, present(dword(1)));
        assert_eq!(line.written, dword(0));
        assert_eq!(registry.has("Mode"), Some(present(dword(0))));
    }

    #[test]
    fn a_value_under_another_key_is_not_the_value_of_this_setting() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default().with("Mode", present(dword(0)));
        let mut elsewhere = setting("Mode", dword(0));
        elsewhere.key_path = KeyPath::new(r"Software\Elsewhere").unwrap();
        let record = run(&registry, &[elsewhere], dir.path());
        assert_eq!(record.lines[0].previous, PreviousValue::Absent);
        assert_eq!(record.lines[0].outcome, SettingOutcome::Written);
        // The value of the test key is untouched, and the write went to the other cell.
        assert_eq!(registry.has("Mode"), Some(present(dword(0))));
        assert_eq!(registry.values.borrow().len(), 2);
    }

    #[test]
    fn a_value_already_correct_is_not_written_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default().with("Font", present(text("Consolas")));
        let record = run(&registry, &[setting("Font", text("Consolas"))], dir.path());
        assert_eq!(record.lines[0].outcome, SettingOutcome::AlreadyCorrect);
        assert_eq!(record.lines[0].previous, present(text("Consolas")));
        assert!(registry.writes.borrow().is_empty());
        assert_eq!(record.written(), 0);
    }

    #[test]
    fn an_absent_value_is_recorded_as_absent_and_written() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default();
        let record = run(&registry, &[setting("Compact", dword(1))], dir.path());
        assert_eq!(record.lines[0].previous, PreviousValue::Absent);
        assert_eq!(record.lines[0].outcome, SettingOutcome::Written);
    }

    #[test]
    fn an_absent_value_is_never_taken_for_a_wanted_zero_or_empty_string() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default();
        let record = run(
            &registry,
            &[setting("Zero", dword(0)), setting("Blank", text(""))],
            dir.path(),
        );
        for line in &record.lines {
            assert_eq!(line.previous, PreviousValue::Absent);
            assert_eq!(line.outcome, SettingOutcome::Written);
        }
        assert_eq!(registry.writes.borrow().len(), 2);
    }

    #[test]
    fn an_empty_string_that_was_there_is_kept_as_empty_and_not_as_absent() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default().with("Blank", present(text("")));
        let record = run(&registry, &[setting("Blank", text("x"))], dir.path());
        assert_eq!(record.lines[0].previous, present(text("")));
        let on_disk =
            read_settings_record(&settings_record_path(dir.path(), &plan_id()).unwrap()).unwrap();
        assert_eq!(on_disk.lines[0].previous, present(text("")));
        assert_ne!(on_disk.lines[0].previous, PreviousValue::Absent);
    }

    #[test]
    fn a_value_of_a_kind_this_build_cannot_write_is_kept_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let binary = PreviousValue::Other {
            registry_type: "REG_BINARY".to_owned(),
            data_hex: "0a0b".to_owned(),
        };
        let registry = FakeRegistry::default().with("Blob", binary.clone());
        let record = run(&registry, &[setting("Blob", dword(1))], dir.path());
        assert_eq!(record.lines[0].previous, binary);
        assert_eq!(record.lines[0].outcome, SettingOutcome::Written);
    }

    #[test]
    fn a_failure_is_recorded_and_the_rest_go_on() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry {
            unwritable: vec!["Second".to_owned()],
            unreadable: vec!["Third".to_owned()],
            ..FakeRegistry::default()
        };
        let settings = [
            setting("First", dword(1)),
            setting("Second", dword(1)),
            setting("Third", dword(1)),
            setting("Fourth", dword(1)),
        ];
        let record = run(&registry, &settings, dir.path());
        assert_eq!(record.lines.len(), 4);
        assert_eq!(record.lines[0].outcome, SettingOutcome::Written);
        assert!(matches!(
            record.lines[1].outcome,
            SettingOutcome::Failed { .. }
        ));
        assert!(matches!(
            record.lines[2].outcome,
            SettingOutcome::Failed { .. }
        ));
        assert_eq!(record.lines[2].previous, PreviousValue::Unknown);
        assert_eq!(record.lines[3].outcome, SettingOutcome::Written);
        assert_eq!(record.failed(), 2);
        // A value that could not be read was not written over.
        assert!(!registry.writes.borrow().iter().any(|n| n == "Third"));
        assert!(record.finished_at.is_some());
    }

    #[test]
    fn the_record_on_disk_already_holds_the_previous_values_when_a_later_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_record_path(dir.path(), &plan_id()).unwrap();
        let registry = FakeRegistry {
            unwritable: vec!["Third".to_owned()],
            snapshot_before: Some(("Third".to_owned(), path)),
            ..FakeRegistry::default()
        }
        .with("First", present(dword(7)))
        .with("Second", present(text("old")))
        .with("Third", present(dword(9)));
        let settings = [
            setting("First", dword(0)),
            setting("Second", text("new")),
            setting("Third", dword(1)),
        ];
        run(&registry, &settings, dir.path());

        let snapshots = registry.snapshots.borrow();
        assert_eq!(
            snapshots.len(),
            1,
            "the record was not on disk before the write"
        );
        let seen = &snapshots[0];
        assert_eq!(seen.lines.len(), 3);
        assert_eq!(seen.lines[0].previous, present(dword(7)));
        assert_eq!(seen.lines[1].previous, present(text("old")));
        // The line of the write about to happen is already there, with what is being replaced.
        assert_eq!(seen.lines[2].previous, present(dword(9)));
        assert_eq!(seen.lines[2].outcome, SettingOutcome::OutcomeNotRecorded);
        assert!(seen.finished_at.is_none());
    }

    #[test]
    fn a_process_that_dies_mid_list_leaves_the_values_it_already_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry {
            crash_on: Some("Third".to_owned()),
            ..FakeRegistry::default()
        }
        .with("First", present(dword(7)))
        .with("Second", PreviousValue::Absent)
        .with("Third", present(dword(9)));
        let settings = [
            setting("First", dword(0)),
            setting("Second", text("new")),
            setting("Third", dword(1)),
        ];
        let died = catch_unwind(AssertUnwindSafe(|| {
            apply_settings(
                &registry,
                &settings,
                plan_id(),
                "2026-12-15T10:00:00Z".parse().unwrap(),
                dir.path(),
            )
        }));
        assert!(died.is_err());

        let on_disk =
            read_settings_record(&settings_record_path(dir.path(), &plan_id()).unwrap()).unwrap();
        assert_eq!(on_disk.lines.len(), 3);
        assert_eq!(on_disk.lines[0].previous, present(dword(7)));
        assert_eq!(on_disk.lines[1].previous, PreviousValue::Absent);
        // The write that never reported still left what it was about to replace.
        assert_eq!(on_disk.lines[2].previous, present(dword(9)));
        assert_eq!(on_disk.lines[2].outcome, SettingOutcome::OutcomeNotRecorded);
        assert!(on_disk.finished_at.is_none());
    }

    #[test]
    fn a_folder_that_stops_being_writable_after_the_first_write_stops_the_run_before_the_next_change()
     {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_record_path(dir.path(), &plan_id()).unwrap();
        let registry = FakeRegistry {
            block_before_read: Some(("Second".to_owned(), path.with_extension("json.tmp"))),
            ..FakeRegistry::default()
        }
        .with("First", present(dword(7)));
        let settings = [setting("First", dword(0)), setting("Second", dword(1))];
        let result = apply_settings(
            &registry,
            &settings,
            plan_id(),
            "2026-12-15T10:00:00Z".parse().unwrap(),
            dir.path(),
        );
        assert!(result.is_err());
        assert_eq!(*registry.writes.borrow(), vec!["First".to_owned()]);
        let on_disk = read_settings_record(&path).unwrap();
        assert_eq!(on_disk.lines.len(), 1);
        assert_eq!(on_disk.lines[0].previous, present(dword(7)));
    }

    #[test]
    fn a_record_that_cannot_be_written_stops_the_run_before_the_registry_is_touched() {
        let dir = tempfile::tempdir().unwrap();
        // A file stands where the folder should be, so nothing can be created in it.
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, "x").unwrap();
        let registry = FakeRegistry::default();
        let result = apply_settings(
            &registry,
            &[setting("Mode", dword(1))],
            plan_id(),
            "2026-12-15T10:00:00Z".parse().unwrap(),
            &blocker,
        );
        assert!(result.is_err());
        assert!(registry.writes.borrow().is_empty());
    }

    #[test]
    fn a_record_round_trips_through_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let registry = FakeRegistry::default().with("A", present(dword(5)));
        let record = run(
            &registry,
            &[setting("A", dword(5)), setting("B", text("x"))],
            dir.path(),
        );
        let path = settings_record_path(dir.path(), &plan_id()).unwrap();
        assert_eq!(read_settings_record(&path).unwrap(), record);
    }

    #[test]
    fn a_format_outside_the_range_is_refused_naming_both_numbers_before_the_body_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("later.json");
        // The body is not one this build could parse; only the number is read first.
        std::fs::write(&path, r#"{"format":99,"lines":"from a later build"}"#).unwrap();
        match read_settings_record(&path).unwrap_err() {
            SettingsError::Format {
                found, expected, ..
            } => {
                assert_eq!(found, 99);
                assert_eq!(expected, 1);
            }
            other @ SettingsError::Engine(_) => panic!("expected a format refusal, got {other:?}"),
        }
        std::fs::write(&path, r#"{"format":0}"#).unwrap();
        assert!(matches!(
            read_settings_record(&path),
            Err(SettingsError::Format { found: 0, .. })
        ));
        std::fs::write(&path, r#"{"lines":[]}"#).unwrap();
        assert!(matches!(
            read_settings_record(&path),
            Err(SettingsError::Engine(_))
        ));
    }

    #[test]
    fn a_plan_identifier_that_is_not_a_file_name_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert!(settings_record_path(dir.path(), &PlanId::from_text(r"..\escape")).is_err());
    }
}
