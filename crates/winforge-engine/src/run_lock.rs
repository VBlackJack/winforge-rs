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

//! One run at a time per account.
//!
//! Two runs writing the same receipts folder would race on resume states, and two installers
//! would fight over the Windows Installer mutex. A run takes this lock before it downloads or
//! executes anything and holds it until it ends. Windows releases it when the holder
//! exits, however it exits, though it may take a moment to do so, so a crashed run does not
//! leave a stale lock behind.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use crate::error::{EngineError, IoAction};

/// The name of the lock file inside the receipts folder.
pub const RUN_LOCK_FILE: &str = "run.lock";

/// The lock of a run, released when this value is dropped.
#[derive(Debug)]
pub struct RunLock(
    #[expect(dead_code, reason = "held only for its Drop, which releases the lock")] File,
);

/// Why the run lock could not be taken.
#[derive(Debug, thiserror::Error)]
pub enum RunLockError {
    /// Another run of this account holds the lock.
    #[error("another run holds the lock")]
    Busy,
    /// The lock could not be tried at all. The run is refused all the same: it never goes on
    /// without the lock.
    #[error(transparent)]
    Engine(EngineError),
}

/// Takes the run lock kept in `receipts_dir`, creating the folder when needed.
///
/// # Errors
///
/// Returns [`RunLockError::Busy`] when another run holds the lock, and
/// [`RunLockError::Engine`] when the folder or the file cannot be created or the lock cannot
/// be tried.
pub fn acquire_run_lock(receipts_dir: &Path) -> Result<RunLock, RunLockError> {
    std::fs::create_dir_all(receipts_dir).map_err(|error| {
        RunLockError::Engine(EngineError::io(IoAction::Create, receipts_dir, error))
    })?;
    let path = receipts_dir.join(RUN_LOCK_FILE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| RunLockError::Engine(EngineError::io(IoAction::Open, &path, error)))?;
    match file.try_lock() {
        Ok(()) => Ok(RunLock(file)),
        Err(TryLockError::WouldBlock) => Err(RunLockError::Busy),
        Err(TryLockError::Error(error)) => Err(RunLockError::Engine(EngineError::io(
            IoAction::Open,
            &path,
            error,
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{RUN_LOCK_FILE, RunLockError, acquire_run_lock};
    use crate::receipts::scan_resumes;

    #[test]
    fn a_second_acquire_in_the_same_folder_is_busy() {
        let root = tempfile::tempdir().unwrap();
        let _first = acquire_run_lock(root.path()).unwrap();
        assert!(matches!(
            acquire_run_lock(root.path()),
            Err(RunLockError::Busy)
        ));
    }

    #[test]
    fn the_lock_is_free_again_after_the_holder_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        drop(acquire_run_lock(root.path()).unwrap());
        assert!(acquire_run_lock(root.path()).is_ok());
    }

    #[test]
    fn the_folder_is_created_when_missing() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("a").join("b");
        let _lock = acquire_run_lock(&nested).unwrap();
        assert!(nested.join(RUN_LOCK_FILE).is_file());
    }

    #[test]
    fn a_receipts_folder_that_is_a_file_is_an_engine_error() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("not-a-folder");
        std::fs::write(&file, b"x").unwrap();
        assert!(matches!(
            acquire_run_lock(&file),
            Err(RunLockError::Engine(_))
        ));
    }

    #[test]
    fn two_folders_do_not_share_a_lock() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let _a = acquire_run_lock(first.path()).unwrap();
        assert!(acquire_run_lock(second.path()).is_ok());
    }

    #[test]
    fn the_lock_file_does_not_disturb_scanning_resume_states() {
        let root = tempfile::tempdir().unwrap();
        let _lock = acquire_run_lock(root.path()).unwrap();
        let scan = scan_resumes(root.path()).unwrap();
        assert!(scan.pending.is_empty());
        assert!(scan.unreadable.is_empty());
    }
}
