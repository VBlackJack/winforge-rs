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

//! Discarding what a finished run downloaded.
//!
//! The installers of a plan live in one folder per plan under the download work root. Once a
//! run ended cleanly nothing needs them again, and leaving them fills the temporary folder with
//! installers that are never read.

use std::path::Path;

use winforge_core::plan::PlanId;

use crate::archive::is_reparse_point;
use crate::error::{EngineError, IoAction, Result};

/// Removes the download folder of `plan_id` under `work_root`.
///
/// Returns `true` when a folder was removed and `false` when there was none. Another plan's
/// folder and the work root itself are never touched.
///
/// # Errors
///
/// Returns an error when the identifier is not one plain file name, when the folder is a
/// symbolic link or a junction (it is never followed), or when it cannot be removed.
pub fn discard_plan_downloads(work_root: &Path, plan_id: &PlanId) -> Result<bool> {
    let folder = work_root.join(plan_id.as_str());
    if !PlanId::is_plain(plan_id.as_str()) {
        return Err(EngineError::io(
            IoAction::Write,
            &folder,
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "the plan identifier is not a single file name",
            ),
        ));
    }
    match is_reparse_point(&folder) {
        Ok(false) => {}
        Ok(true) => {
            return Err(EngineError::io(
                IoAction::Write,
                &folder,
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "the download folder is a link and is not followed",
                ),
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(EngineError::io(IoAction::Read, &folder, error)),
    }
    std::fs::remove_dir_all(&folder)
        .map_err(|error| EngineError::io(IoAction::Write, &folder, error))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use winforge_core::app::Environment;
    use winforge_core::plan::{Plan, PlanId};

    use super::discard_plan_downloads;
    use crate::download::DownloadOptions;

    #[test]
    fn the_plan_folder_is_removed_and_its_neighbours_are_not() {
        let root = tempfile::tempdir().unwrap();
        let mine = root.path().join("20261209T101010123Z");
        let other = root.path().join("20261209T101010124Z");
        std::fs::create_dir_all(mine.join("app")).unwrap();
        std::fs::write(mine.join("app").join("setup.exe"), b"MZ").unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let removed =
            discard_plan_downloads(root.path(), &PlanId::from_text("20261209T101010123Z")).unwrap();
        assert!(removed);
        assert!(!mine.exists());
        assert!(other.is_dir());
        assert!(root.path().is_dir());
    }

    #[test]
    fn the_folder_the_download_stage_uses_is_the_one_discarded() {
        let root = tempfile::tempdir().unwrap();
        let options = DownloadOptions {
            work_root: root.path().join("work"),
            ..DownloadOptions::default()
        };
        let plan = Plan {
            id: PlanId::from_time("2026-12-09T10:10:10.123Z".parse().unwrap()),
            created_at: "2026-12-09T10:10:10.123Z".parse().unwrap(),
            environment: Environment::PhysicalMachine,
            operations: Vec::new(),
            skipped: Vec::new(),
        };
        let folder = options.plan_directory(&plan);
        std::fs::create_dir_all(&folder).unwrap();
        assert!(discard_plan_downloads(&options.work_root, &plan.id).unwrap());
        assert!(!folder.exists());
    }

    #[test]
    fn an_absent_folder_is_not_an_error() {
        let root = tempfile::tempdir().unwrap();
        let removed =
            discard_plan_downloads(root.path(), &PlanId::from_text("20261209T101010123Z")).unwrap();
        assert!(!removed);
    }

    #[test]
    fn an_identifier_that_is_not_plain_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let outside = root.path().join("keep");
        std::fs::create_dir_all(&outside).unwrap();
        let work = root.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        for bad in ["", "..", r"..\keep", "a/b", "a.b"] {
            assert!(discard_plan_downloads(&work, &PlanId::from_text(bad)).is_err());
        }
        assert!(outside.is_dir());
        assert!(work.is_dir());
    }

    #[test]
    fn a_junction_is_refused_and_its_target_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("precious.txt"), b"x").unwrap();
        let work = root.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let link = work.join("20261209T101010123Z");
        // A junction needs no privilege, unlike a symbolic link. The test is skipped when
        // mklink is unavailable in this environment.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .is_ok_and(|output| output.status.success());
        if !made {
            return;
        }
        let result = discard_plan_downloads(&work, &PlanId::from_text("20261209T101010123Z"));
        assert!(result.is_err());
        assert!(target.join("precious.txt").is_file());
    }
}
