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

//! Saving one choice of the window.
//!
//! Reading lives in [`winforge_core::preferences`]; this module is the only writer.

use std::io;
use std::path::Path;

use winforge_core::preferences::{
    PreferenceChange, Preferences, PreferencesCause, PreferencesError, read_preferences,
};

use crate::durable::write_text_durably;
use crate::error::{EngineCause, EngineError, IoAction};

/// Why a choice could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum SavePreferenceError {
    /// The file that is there cannot be used, or the new one cannot be turned into text.
    #[error(transparent)]
    Preferences(#[from] PreferencesError),
    /// The file cannot be written.
    #[error(transparent)]
    Write(#[from] EngineError),
}

/// What went wrong while saving, as data and without a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavePreferenceCause {
    /// See [`SavePreferenceError::Preferences`].
    Preferences(PreferencesCause),
    /// See [`SavePreferenceError::Write`].
    Write(EngineCause),
}

impl SavePreferenceError {
    /// The closed cause of this error, for a presentation layer to word.
    #[must_use]
    pub fn cause(&self) -> SavePreferenceCause {
        match self {
            Self::Preferences(error) => SavePreferenceCause::Preferences(error.cause()),
            Self::Write(error) => SavePreferenceCause::Write(error.cause()),
        }
    }
}

/// Makes `change` in the preferences file at `path` and returns the preferences as the file
/// then holds them.
///
/// The file is read again first, so that a choice saved by another window since this one
/// started is kept. A change that changes nothing writes nothing, not even the format
/// number.
///
/// The limits: comments and the order of the keys are lost on a rewrite; two windows saving
/// within the same milliseconds can lose one of the two choices; a crash can leave a
/// temporary file behind; a symbolic link at `path` is replaced by a file.
///
/// # Errors
///
/// Returns [`SavePreferenceError::Preferences`] when the file that is there cannot be read
/// or is in a later format, and [`SavePreferenceError::Write`] when it is read-only or
/// cannot be written. Nothing is written over a file in either of the first two states.
pub fn save_preference(
    path: &Path,
    change: PreferenceChange,
) -> std::result::Result<Preferences, SavePreferenceError> {
    let mut preferences = read_preferences(path)?.unwrap_or_default();
    if !preferences.apply(change) {
        return Ok(preferences);
    }
    // A person who set that attribute meant it, and a rename on Windows may ignore it.
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.permissions().readonly()) {
        let refused = io::Error::from(io::ErrorKind::PermissionDenied);
        return Err(EngineError::io(IoAction::Save, path, refused).into());
    }
    let text = preferences.to_toml()?;
    write_text_durably(path, &text)?;
    // Read back so that the value returned carries the format number the file now carries.
    // The write has succeeded, so a failure to read it back is not reported as a failure.
    Ok(read_preferences(path).ok().flatten().unwrap_or(preferences))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};

    use winforge_core::error::CoreError;
    use winforge_core::preferences::{
        PREFERENCES_FILE, PreferenceChange, Preferences, PreferencesError, WindowLanguage,
        WindowTheme, read_preferences,
    };

    use super::{SavePreferenceCause, SavePreferenceError, save_preference};
    use crate::error::{EngineError, IoAction};

    const LIGHT: PreferenceChange = PreferenceChange::Theme(WindowTheme::Light);
    const DRACULA: PreferenceChange = PreferenceChange::Theme(WindowTheme::Dracula);
    const FRENCH: PreferenceChange = PreferenceChange::Language(Some(WindowLanguage::French));

    fn folder_with(text: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        fs::write(&path, text).unwrap();
        (folder, path)
    }

    fn read(path: &Path) -> Preferences {
        read_preferences(path).unwrap().unwrap()
    }

    /// What a file holding `text` reads as, to compare whole documents.
    fn document(text: &str) -> Preferences {
        let (_folder, path) = folder_with(text);
        read(&path)
    }

    fn names(folder: &Path) -> Vec<OsString> {
        fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    fn assert_only_the_preferences_file(folder: &Path) {
        assert_eq!(names(folder), vec![OsString::from(PREFERENCES_FILE)]);
    }

    #[test]
    fn each_theme_saved_is_read_back() {
        for theme in WindowTheme::ALL {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join(PREFERENCES_FILE);
            let saved = save_preference(&path, PreferenceChange::Theme(theme)).unwrap();
            assert_eq!(saved.theme(), Some(theme));
            assert_eq!(saved, read(&path));
            assert_only_the_preferences_file(folder.path());
        }
    }

    #[test]
    fn each_language_saved_is_read_back_and_the_language_of_windows_removes_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        for language in WindowLanguage::ALL {
            let change = PreferenceChange::Language(Some(language));
            let saved = save_preference(&path, change).unwrap();
            assert_eq!(saved.language(), Some(language));
            assert_eq!(saved, read(&path));
        }
        let saved = save_preference(&path, PreferenceChange::Language(None)).unwrap();
        assert_eq!(saved.language(), None);
        assert_eq!(saved, read(&path));
        assert_eq!(saved, document("format = 1\n"));
    }

    #[test]
    fn the_first_save_creates_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config").join(PREFERENCES_FILE);
        assert!(read_preferences(&path).unwrap().is_none());
        save_preference(&path, LIGHT).unwrap();
        assert_eq!(read(&path).theme(), Some(WindowTheme::Light));
    }

    #[test]
    fn a_damaged_file_is_reported_and_left_as_it_is() {
        let (folder, path) = folder_with("theme = ");
        let error = save_preference(&path, LIGHT).unwrap_err();
        assert!(matches!(
            error,
            SavePreferenceError::Preferences(PreferencesError::Unusable(CoreError::Parse { .. }))
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "theme = ");
        assert_only_the_preferences_file(folder.path());
    }

    #[test]
    fn a_file_in_a_later_format_is_reported_and_left_as_it_is() {
        let text = "format = 2\ntheme = \"dracula\"\n";
        let (folder, path) = folder_with(text);
        let error = save_preference(&path, LIGHT).unwrap_err();
        assert!(matches!(
            error,
            SavePreferenceError::Preferences(PreferencesError::LaterFormat { found: 2, .. })
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_only_the_preferences_file(folder.path());
    }

    #[test]
    fn a_path_that_cannot_be_read_is_reported_and_nothing_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        fs::create_dir(&path).unwrap();
        let error = save_preference(&path, LIGHT).unwrap_err();
        assert!(matches!(
            error,
            SavePreferenceError::Preferences(PreferencesError::Unusable(CoreError::Read { .. }))
        ));
        assert_only_the_preferences_file(folder.path());
        assert!(names(&path).is_empty());
    }

    #[test]
    fn unknown_keys_and_the_unknown_value_of_the_other_key_survive_a_save() {
        let (_folder, path) =
            folder_with("language = \"de\"\nfuture = \"kept\"\n[outer.inner]\ndepth = 2\n");
        let saved = save_preference(&path, LIGHT).unwrap();
        let expected = document(
            "format = 1\ntheme = \"light\"\nlanguage = \"de\"\nfuture = \"kept\"\n\
             [outer.inner]\ndepth = 2\n",
        );
        assert_eq!(saved, expected);
        assert_eq!(read(&path), expected);
    }

    #[test]
    fn an_unknown_value_survives_until_its_key_is_chosen() {
        let (_folder, path) = folder_with("theme = \"solarized\"\n");
        let saved = save_preference(&path, FRENCH).unwrap();
        assert_eq!(saved.unknown_values().len(), 1);
        let saved = save_preference(&path, LIGHT).unwrap();
        assert!(saved.unknown_values().is_empty());
        assert_eq!(read(&path).theme(), Some(WindowTheme::Light));
    }

    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let text = "# mine\ntheme = \"light\"\n";
        let (folder, path) = folder_with(text);
        let saved = save_preference(&path, LIGHT).unwrap();
        assert_eq!(saved, read(&path));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_only_the_preferences_file(folder.path());
    }

    #[test]
    fn choosing_the_language_of_windows_with_no_file_creates_none() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        let saved = save_preference(&path, PreferenceChange::Language(None)).unwrap();
        assert_eq!(saved, Preferences::default());
        assert!(names(folder.path()).is_empty());
    }

    #[test]
    fn a_choice_saved_by_another_window_survives() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        save_preference(&path, DRACULA).unwrap();
        // The other window.
        save_preference(&path, FRENCH).unwrap();
        let saved = save_preference(&path, LIGHT).unwrap();
        assert_eq!(saved.theme(), Some(WindowTheme::Light));
        assert_eq!(saved.language(), Some(WindowLanguage::French));
    }

    #[test]
    fn the_clicked_value_is_written_when_the_file_holds_another_one() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(PREFERENCES_FILE);
        save_preference(&path, DRACULA).unwrap();
        // The other window: this one still shows the first theme.
        save_preference(&path, LIGHT).unwrap();
        save_preference(&path, DRACULA).unwrap();
        assert_eq!(read(&path).theme(), Some(WindowTheme::Dracula));
    }

    #[test]
    fn a_read_only_file_is_refused_and_left_as_it_is() {
        let text = "theme = \"dracula\"\n";
        let (folder, path) = folder_with(text);
        let original = fs::metadata(&path).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        let result = save_preference(&path, LIGHT);
        // Restored before anything is asserted, so that the folder can be removed.
        fs::set_permissions(&path, original).unwrap();
        match result.unwrap_err() {
            SavePreferenceError::Write(EngineError::Io { action, source, .. }) => {
                assert_eq!(action, IoAction::Save);
                assert_eq!(source.kind(), std::io::ErrorKind::PermissionDenied);
            }
            other => panic!("expected a refused write, got {other:?}"),
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_only_the_preferences_file(folder.path());
    }

    // Windows answers "path not found" when a file sits where a folder should be, so the
    // read finds nothing and the write is what fails.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_created_is_a_write_failure() {
        let folder = tempfile::tempdir().unwrap();
        let blocker = folder.path().join("config");
        fs::write(&blocker, "in the way").unwrap();
        let error = save_preference(&blocker.join(PREFERENCES_FILE), LIGHT).unwrap_err();
        assert!(matches!(
            error,
            SavePreferenceError::Write(EngineError::Io {
                action: IoAction::Create,
                ..
            })
        ));
        assert_eq!(fs::read_to_string(&blocker).unwrap(), "in the way");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_without_sharing_is_left_as_it_is() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let text = "theme = \"dracula\"\n";
        let (folder, path) = folder_with(text);
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let result = save_preference(&path, LIGHT);
        drop(held);
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_only_the_preferences_file(folder.path());
    }

    #[test]
    fn every_save_error_maps_to_its_cause() {
        let later = PreferencesError::LaterFormat {
            path: PathBuf::from(PREFERENCES_FILE),
            found: 2,
            expected: 1,
        };
        let expected = SavePreferenceCause::Preferences(later.cause());
        assert_eq!(SavePreferenceError::from(later).cause(), expected);

        let write = EngineError::io(
            IoAction::Save,
            PREFERENCES_FILE,
            std::io::Error::other("disk full"),
        );
        let expected = SavePreferenceCause::Write(write.cause());
        assert_eq!(SavePreferenceError::from(write).cause(), expected);
    }
}
