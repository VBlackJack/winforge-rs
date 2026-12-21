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

//! The routines that write a file to disk durably: one for JSON, one for ready-made text.
//!
//! A receipt, a resume state, a settings record and the window preferences go through them, so
//! that the sync below cannot be lost from one writer while it stays in another.

use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use serde::Serialize;

use crate::error::{EngineError, IoAction, Result};

/// Writes `value` as pretty JSON to `path` through a temporary file and a rename, flushing the
/// file to the disk before the rename so that a power cut cannot leave a renamed file with
/// nothing in it. A crash before the rename leaves the previous version whole.
///
/// The parent folder is created when it is missing.
///
/// The directory entry is not synced: a power cut can still lose the rename itself, and the
/// previous version, or no file at all, is what remains then. That is the limit of what this
/// function promises.
///
/// # Errors
///
/// Returns an error when the folder cannot be created, the value cannot be serialised, or the
/// temporary file cannot be written, flushed or renamed.
pub(crate) fn write_json_durably<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| EngineError::io(IoAction::Create, parent, error))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    let temporary = path.with_extension("json.tmp");
    let mut file = File::create(&temporary)
        .map_err(|error| EngineError::io(IoAction::Write, &temporary, error))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| EngineError::io(IoAction::Write, &temporary, error))?;
    drop(file);
    std::fs::rename(&temporary, path).map_err(|error| EngineError::io(IoAction::Save, path, error))
}

/// Writes `text` to `path` as [`write_json_durably`] writes its JSON: flushed before the
/// rename, the parent folder created when missing, the directory entry not synced.
///
/// The temporary carries the process and the time in its name and must not exist yet, so two
/// processes do not write into one file. It is removed when a later step fails.
///
/// # Errors
///
/// Returns an error when the folder cannot be created, or the temporary file cannot be
/// created, written, flushed or renamed.
pub(crate) fn write_text_durably(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| EngineError::io(IoAction::Create, parent, error))?;
    }
    let now = jiff::Timestamp::now().as_millisecond();
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{now}.tmp", std::process::id()));
    let staged = path.with_file_name(name);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)
        .map_err(|error| EngineError::io(IoAction::Create, &staged, error))
        // The closure owns the file, so it is closed before the rename.
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|error| EngineError::io(IoAction::Write, &staged, error))
        })
        .and_then(|()| {
            std::fs::rename(&staged, path)
                .map_err(|error| EngineError::io(IoAction::Save, path, error))
        })
        .inspect_err(|_| {
            // Best effort: the temporary may not exist when creating it failed.
            let _ = std::fs::remove_file(&staged);
        })
}

#[cfg(test)]
mod tests {
    use super::{write_json_durably, write_text_durably};

    /// Protects the routing: each writer must reach the disk through its durable helper, and
    /// it does not prove durability. It assumes each file holds exactly one `#[cfg(test)]`
    /// marker with all production code before it, and it asserts that assumption itself.
    #[test]
    fn the_two_writers_go_through_the_one_durable_helper() {
        let json: &[&str] = &["fs::write(", "File::create("];
        let text: &[&str] = &["fs::write(", "File::create(", "fs::rename("];
        for (name, source, helper, refused) in [
            (
                "settings.rs",
                include_str!("settings.rs"),
                "write_json_durably(",
                json,
            ),
            (
                "receipts.rs",
                include_str!("receipts.rs"),
                "write_json_durably(",
                json,
            ),
            (
                "preferences.rs",
                include_str!("preferences.rs"),
                "write_text_durably(",
                text,
            ),
        ] {
            assert_eq!(
                source.matches("#[cfg(test)]").count(),
                1,
                "{name} no longer holds exactly one #[cfg(test)] marker, so the part this guard \
                 scans is not the production part it believes it scans: review the guard \
                 instead of working around it"
            );
            let production = source.split("#[cfg(test)]").next().unwrap();
            assert!(
                production.contains(helper),
                "{name} does not call the durable helper"
            );
            for forbidden in refused {
                assert!(
                    !production.contains(forbidden),
                    "{name} writes a file with {forbidden} instead of the durable helper"
                );
            }
        }
    }

    /// The helper creates missing folders, writes the file and leaves no temporary behind. A
    /// leftover temporary is the one observable trace of a badly ordered sequence. This does
    /// not prove durability, which a test here cannot simulate.
    #[test]
    fn the_helper_creates_folders_writes_the_file_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("value.json");
        write_json_durably(&path, &vec![1_u32, 2, 3]).unwrap();
        let back: Vec<u32> =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back, vec![1, 2, 3]);
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("value.json")]);
    }

    /// Creating the folders, then replacing what is there, with nothing left beside it.
    #[test]
    fn the_text_helper_creates_folders_replaces_the_file_and_leaves_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("value.toml");
        write_text_durably(&path, "first = 1\n").unwrap();
        write_text_durably(&path, "second = 2\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second = 2\n");
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("value.toml")]);
    }

    /// A folder at the target makes the rename fail after the temporary was written.
    #[test]
    fn the_text_helper_removes_its_temporary_when_the_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("value.toml");
        std::fs::create_dir(&path).unwrap();
        assert!(write_text_durably(&path, "first = 1\n").is_err());
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("value.toml")]);
    }
}
