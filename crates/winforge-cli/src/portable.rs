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

//! Portable mode: a folder holding `winforge.exe` and a `profile.toml`.
//!
//! This is the gesture the product is sold on. Somebody is handed the folder and double
//! clicks. With no command, the profile beside the executable is the plan to offer.
//!
//! The folder is **injected**: [`locate`] takes the directory as an argument, and the real
//! executable's directory is read in one place, [`crate::session::Services::system`]. A
//! test hands in a temporary directory and never looks at where the test binary is.

use std::path::{Path, PathBuf};

/// The name of the profile file that sits beside the executable.
pub const PROFILE_FILE_NAME: &str = "profile.toml";

/// The profile beside the executable, when there is one.
///
/// `executable_dir` is `None` when the system would not say where the executable is, and
/// then there is no portable profile.
#[must_use]
pub fn locate(executable_dir: Option<&Path>) -> Option<PathBuf> {
    let candidate = executable_dir?.join(PROFILE_FILE_NAME);
    candidate.is_file().then_some(candidate)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{PROFILE_FILE_NAME, locate};

    #[test]
    fn a_profile_beside_the_executable_is_found() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join(PROFILE_FILE_NAME), "name = \"x\"").unwrap();
        assert_eq!(
            locate(Some(directory.path())),
            Some(directory.path().join(PROFILE_FILE_NAME))
        );
    }

    #[test]
    fn a_folder_without_one_has_none() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(locate(Some(directory.path())), None);
        assert_eq!(locate(None), None);
    }

    #[test]
    fn a_folder_named_like_the_profile_is_not_a_profile() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir(directory.path().join(PROFILE_FILE_NAME)).unwrap();
        assert_eq!(locate(Some(directory.path())), None);
    }
}
