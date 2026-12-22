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

//! The profiles a person saved, kept as one folder each under a root folder.
//!
//! A profile lives at `<root>/<folder>/profile.toml`. The folder name need not equal the
//! name declared inside the file, because a person may have made the folder by hand, so the
//! declared name is what identifies a profile. Nothing here ever deletes a folder with its
//! content: a folder is removed only when it is empty, so a file a person put beside a
//! profile survives the profile.
//!
//! Whether a profile names applications the catalog knows is not decided here; callers
//! validate a [`StoredState::Usable`] profile against their own catalog.

use std::collections::BTreeSet;
use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use winforge_core::catalog::toml_io::{parse_profile, profile_to_toml, read_profile};
use winforge_core::error::CoreCause;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::profile::{PROFILE_FORMAT, Profile, ProfileEntry, ResolvedEntry};

use crate::error::IoAction;

/// The name of the file that holds a profile inside its folder.
pub const PROFILE_FILE: &str = "profile.toml";

/// The folder, inside the documents folder, that holds the profiles a person saved.
const DOCUMENTS_FOLDER: &str = "WinForge";

/// The folder, inside the local application data, used when there is no documents folder.
const FALLBACK_FOLDER: &str = "profiles";

/// The prefix of the name given to a profile saved without being named.
const TIMESTAMP_PREFIX: &str = "selection-";

/// The suffix of a file that is written first and moved into place afterwards.
const TEMP_SUFFIX: &str = "tmp";

/// The Windows device names that cannot be used as a file or a folder name.
const RESERVED_DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// The prefixes of the numbered Windows device names, `com1` to `com9` and `lpt1` to `lpt9`.
const RESERVED_NUMBERED: [&str; 2] = ["com", "lpt"];

/// Where the profiles a person saved live when nothing else was chosen.
///
/// This is `WinForge` inside the documents folder when there is one, otherwise `profiles`
/// inside the local application data. The caller finds both folders itself.
#[must_use]
pub fn default_location(documents: Option<&Path>, data_local: &Path) -> PathBuf {
    documents.map_or_else(
        || data_local.join(FALLBACK_FOLDER),
        |folder| folder.join(DOCUMENTS_FOLDER),
    )
}

/// A profile with `ids` all ticked, no parent and no order override.
///
/// An application listed again in `ids` is written once: a file that names it twice is refused
/// when it is read, and this program must not write a file it refuses.
#[must_use]
pub fn flat_profile(name: ProfileName, description: String, ids: &[AppId]) -> Profile {
    let mut seen = BTreeSet::new();
    Profile {
        format: Some(PROFILE_FORMAT),
        name,
        description,
        inherits: Vec::new(),
        applications: ids
            .iter()
            .filter(|id| seen.insert(*id))
            .map(|id| ProfileEntry {
                app_id: id.clone(),
                selected: true,
                priority: None,
            })
            .collect(),
        settings: Vec::new(),
    }
}

/// `current` with its ticks replaced by `ticked`, keeping everything else it declared.
///
/// `current` is the profile as it was read from disk and `resolved` is `current` flattened
/// with its parents, as `winforge_core::profile::resolve` returns it, so `resolved` always
/// holds every application `current` declares itself. The result keeps `name`, `description`
/// and `inherits`, and is stamped with [`PROFILE_FORMAT`] because the program is writing it.
/// It records only what differs from the parents:
///
/// 1. every entry `current` declares itself stays, in its order, with its priority, and is
///    ticked exactly when `ticked` contains it; when `current` has no parent, an entry that
///    is unticked and has no priority overrides nothing and is dropped, while a profile with
///    parents keeps every entry it declares, as a deliberate override;
/// 2. an application only a parent names gets an own entry when the tick now differs from
///    what the parents give, carrying the parent's priority because an own entry replaces
///    the parent's wholesale, and none when they agree, so a later change to the parent
///    still flows through;
/// 3. an application named nowhere yet and ticked gets a new ticked entry with no priority.
///
/// The settings `current` names are kept as they were found: nothing in the window can tick
/// a setting, so there is nothing to edit and what was not edited is kept.
#[must_use]
pub fn reticked_profile(
    current: &Profile,
    resolved: &[ResolvedEntry],
    ticked: &[AppId],
) -> Profile {
    let mut applications: Vec<ProfileEntry> = current
        .applications
        .iter()
        .map(|entry| ProfileEntry {
            app_id: entry.app_id.clone(),
            selected: ticked.contains(&entry.app_id),
            priority: entry.priority,
        })
        .filter(|entry| !current.inherits.is_empty() || entry.selected || entry.priority.is_some())
        .collect();
    for parent in resolved {
        if current
            .applications
            .iter()
            .any(|entry| entry.app_id == parent.app_id)
        {
            continue;
        }
        let now = ticked.contains(&parent.app_id);
        if now != parent.selected {
            applications.push(ProfileEntry {
                app_id: parent.app_id.clone(),
                selected: now,
                priority: parent.priority,
            });
        }
    }
    for id in ticked {
        if !resolved.iter().any(|entry| &entry.app_id == id) {
            applications.push(ProfileEntry {
                app_id: id.clone(),
                selected: true,
                priority: None,
            });
        }
    }
    Profile {
        format: Some(PROFILE_FORMAT),
        name: current.name.clone(),
        description: current.description.clone(),
        inherits: current.inherits.clone(),
        applications,
        settings: current.settings.clone(),
    }
}

/// What a stored file turned out to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredState {
    /// The file parsed into a profile.
    Usable(Profile),
    /// The file could not be read or does not parse.
    Unreadable(CoreCause),
}

/// One profile found in the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredProfile {
    /// The folder the profile lives in.
    pub folder: PathBuf,
    /// The `profile.toml` inside it.
    pub file: PathBuf,
    /// What the file held.
    pub state: StoredState,
    /// The text of the file as it was read, so a later write can tell whether the file
    /// changed in between.
    pub loaded_text: String,
}

impl StoredProfile {
    /// The name the file declares, when it parsed.
    #[must_use]
    pub fn name(&self) -> Option<&ProfileName> {
        match &self.state {
            StoredState::Usable(profile) => Some(&profile.name),
            StoredState::Unreadable(_) => None,
        }
    }
}

/// Who already uses a name, as reported by the caller of a store operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    /// A profile that ships with the program.
    Shipped,
    /// A profile of the catalog overlay.
    Overlay,
    /// A profile a person saved, in this file.
    User(PathBuf),
}

impl fmt::Display for Taken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Shipped => f.write_str("a profile that ships with the program"),
            Self::Overlay => f.write_str("a profile of the catalog overlay"),
            Self::User(path) => write!(f, "the saved profile {}", path.display()),
        }
    }
}

/// Why a store operation was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The name is a Windows device name and cannot be a folder name.
    #[error("{0} is a reserved Windows device name")]
    ReservedName(String),
    /// Another profile already has this name.
    #[error("the name {name} is already used by {by}")]
    NameTaken {
        /// The name that was refused.
        name: ProfileName,
        /// Who has it.
        by: Taken,
    },
    /// A folder of that name exists, and the store never writes into an existing folder.
    #[error("the folder {} already exists", .0.display())]
    FolderExists(PathBuf),
    /// No saved profile declares this name.
    #[error("no saved profile is named {0}")]
    NotFound(ProfileName),
    /// Several saved profiles declare this name.
    #[error("{} saved profiles are named {name}", files.len())]
    Ambiguous {
        /// The name that several files declare.
        name: ProfileName,
        /// The files that declare it.
        files: Vec<PathBuf>,
    },
    /// The file is not what it was when it was loaded.
    #[error("{} changed since it was loaded", .0.display())]
    Changed(PathBuf),
    /// The profile ticks no application and no setting, and inherits from no other profile.
    #[error("the profile has neither a ticked application nor a ticked setting")]
    Empty,
    /// A file or a folder could not be read or written.
    #[error("cannot access {}: {detail}", path.display())]
    Io {
        /// What was being done.
        action: IoAction,
        /// The file or folder concerned.
        path: PathBuf,
        /// What the operating system classed the failure as.
        kind: std::io::ErrorKind,
        /// The operating system's own message.
        detail: String,
    },
    /// The profile could not be turned into TOML.
    #[error("cannot serialise the profile: {detail}")]
    Serialize {
        /// The serialiser's own message.
        detail: String,
    },
}

fn io_error(action: IoAction, path: &Path, source: &std::io::Error) -> StoreError {
    StoreError::Io {
        action,
        path: path.to_path_buf(),
        kind: source.kind(),
        detail: source.to_string(),
    }
}

/// Refuses the names Windows reserves for devices, whatever follows the first dot.
fn check_reserved(name: &ProfileName) -> Result<(), StoreError> {
    let text = name.as_str();
    let stem = text.split('.').next().unwrap_or(text).to_ascii_lowercase();
    let numbered = RESERVED_NUMBERED.iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            rest.len() == 1 && rest.chars().all(|digit| ('1'..='9').contains(&digit))
        })
    });
    if numbered || RESERVED_DEVICES.contains(&stem.as_str()) {
        return Err(StoreError::ReservedName(text.to_owned()));
    }
    Ok(())
}

fn check_not_empty(profile: &Profile) -> Result<(), StoreError> {
    let ticks_application = profile.applications.iter().any(|entry| entry.selected);
    let ticks_setting = profile.settings.iter().any(|setting| setting.selected);
    if ticks_application || ticks_setting || !profile.inherits.is_empty() {
        Ok(())
    } else {
        Err(StoreError::Empty)
    }
}

fn serialise(profile: &Profile) -> Result<String, StoreError> {
    profile_to_toml(profile).map_err(|error| StoreError::Serialize {
        detail: error.to_string(),
    })
}

/// Reads one profile file and keeps the text it was read from.
fn load(folder: PathBuf, file: PathBuf) -> StoredProfile {
    let (state, loaded_text) = match std::fs::read_to_string(&file) {
        Ok(text) => match parse_profile(&text, &file) {
            Ok(profile) => (StoredState::Usable(profile), text),
            Err(error) => (StoredState::Unreadable(error.cause()), text),
        },
        Err(_) => match read_profile(&file) {
            Err(error) => (StoredState::Unreadable(error.cause()), String::new()),
            Ok(profile) => (StoredState::Usable(profile), String::new()),
        },
    };
    StoredProfile {
        folder,
        file,
        state,
        loaded_text,
    }
}

/// Removes an empty folder, and only an empty one. A failure is logged and ignored, because
/// a folder that still holds another file is meant to stay.
fn remove_folder_if_empty(folder: &Path) {
    if let Err(error) = std::fs::remove_dir(folder) {
        log::warn!("kept the folder {}: {error}", folder.display());
    }
}

/// The profiles a person saved, under one root folder.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    root: PathBuf,
}

impl ProfileStore {
    /// A store rooted at `root`. Nothing is created until something is written.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The root folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Every subfolder that holds a `profile.toml`, sorted by folder path.
    ///
    /// A missing root gives an empty list. A file that does not parse is listed as
    /// [`StoredState::Unreadable`] rather than dropped. Loose files and `.tmp` files are
    /// ignored.
    #[must_use]
    pub fn list(&self) -> Vec<StoredProfile> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    log::warn!("cannot list {}: {error}", self.root.display());
                }
                return Vec::new();
            }
        };
        let mut folders: Vec<PathBuf> = entries
            .filter_map(std::result::Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir() && path.join(PROFILE_FILE).is_file())
            .collect();
        folders.sort();
        folders
            .into_iter()
            .map(|folder| {
                let file = folder.join(PROFILE_FILE);
                load(folder, file)
            })
            .collect()
    }

    /// The saved profile that declares `name`.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] when none does and [`StoreError::Ambiguous`] when
    /// two or more do.
    pub fn find(&self, name: &ProfileName) -> Result<StoredProfile, StoreError> {
        let mut found: Vec<StoredProfile> = self
            .list()
            .into_iter()
            .filter(|stored| stored.name() == Some(name))
            .collect();
        match found.len() {
            0 => Err(StoreError::NotFound(name.clone())),
            1 => Ok(found.remove(0)),
            _ => Err(StoreError::Ambiguous {
                name: name.clone(),
                files: found.into_iter().map(|stored| stored.file).collect(),
            }),
        }
    }

    /// Saves `profile` as `<root>/<name>/profile.toml` and returns the file.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Empty`] when nothing is ticked or inherited,
    /// [`StoreError::ReservedName`], [`StoreError::NameTaken`] when `taken` or another saved
    /// profile has the name, [`StoreError::FolderExists`] when the folder is already there,
    /// and [`StoreError::Io`] or [`StoreError::Serialize`] when writing fails.
    pub fn create(
        &self,
        profile: &Profile,
        taken: &dyn Fn(&ProfileName) -> Option<Taken>,
    ) -> Result<PathBuf, StoreError> {
        check_not_empty(profile)?;
        self.check_name(&profile.name, None, taken)?;
        self.write_new(&profile.name, profile)
    }

    /// Saves `ids` as a flat profile named `selection-YYYYMMDD-HHMMSSmmm` after `now`, to
    /// the millisecond, and returns the file.
    ///
    /// That name cannot be a shipped one, so no one is asked whether it is taken. An empty
    /// selection is written as it is. A folder of that name is never written into.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::FolderExists`] when the folder is already there and
    /// [`StoreError::Io`] or [`StoreError::Serialize`] when writing fails.
    pub fn create_timestamped(
        &self,
        ids: &[AppId],
        description: String,
        now: jiff::Timestamp,
    ) -> Result<PathBuf, StoreError> {
        let moment = format!(
            "{}{:03}",
            now.strftime("%Y%m%d-%H%M%S"),
            now.subsec_millisecond()
        );
        let name = ProfileName::new(format!("{TIMESTAMP_PREFIX}{moment}")).map_err(|error| {
            StoreError::Serialize {
                detail: error.to_string(),
            }
        })?;
        let profile = flat_profile(name.clone(), description, ids);
        self.write_new(&name, &profile)
    }

    /// Replaces the content of `stored` with `new`, atomically, keeping its declared name.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Empty`] when nothing is ticked or inherited,
    /// [`StoreError::Changed`] when the file is missing or differs from what was loaded, and
    /// [`StoreError::Io`] or [`StoreError::Serialize`] when writing fails.
    pub fn update(&self, stored: &StoredProfile, new: &Profile) -> Result<(), StoreError> {
        check_not_empty(new)?;
        Self::check_unchanged(stored)?;
        let mut profile = new.clone();
        if let Some(name) = stored.name() {
            debug_assert_eq!(name, &new.name, "an update never renames");
            profile.name = name.clone();
        }
        let text = serialise(&profile)?;
        let now = jiff::Timestamp::now().as_millisecond();
        let temp = stored.folder.join(format!(
            "{PROFILE_FILE}.{}-{now}.{TEMP_SUFFIX}",
            std::process::id()
        ));
        Self::write_temp(&temp, &text)
            .and_then(|()| {
                std::fs::rename(&temp, &stored.file)
                    .map_err(|error| io_error(IoAction::Save, &stored.file, &error))
            })
            .inspect_err(|_| {
                // Best effort: the temp file may not exist when opening it failed.
                let _ = std::fs::remove_file(&temp);
            })
    }

    /// Moves `stored` to a folder named after `new_name` and declares that name in it.
    ///
    /// The old file is removed after the new one is written, and the old folder only when
    /// that leaves it empty.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::ReservedName`], [`StoreError::NameTaken`],
    /// [`StoreError::Changed`], [`StoreError::FolderExists`], or [`StoreError::Io`] and
    /// [`StoreError::Serialize`] when writing fails. A profile that does not parse cannot be
    /// renamed and is reported as [`StoreError::Serialize`].
    pub fn rename(
        &self,
        stored: &StoredProfile,
        new_name: &ProfileName,
        taken: &dyn Fn(&ProfileName) -> Option<Taken>,
    ) -> Result<PathBuf, StoreError> {
        self.check_name(new_name, Some(&stored.file), taken)?;
        Self::check_unchanged(stored)?;
        let StoredState::Usable(profile) = &stored.state else {
            return Err(StoreError::Serialize {
                detail: "the profile file does not parse".to_owned(),
            });
        };
        let mut renamed = profile.clone();
        renamed.name = new_name.clone();
        let file = self.write_new(new_name, &renamed)?;
        std::fs::remove_file(&stored.file)
            .map_err(|error| io_error(IoAction::Write, &stored.file, &error))?;
        remove_folder_if_empty(&stored.folder);
        Ok(file)
    }

    /// Removes `stored`, and its folder when that leaves it empty.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Changed`] when the file is missing or differs from what was
    /// loaded, and [`StoreError::Io`] when the file cannot be removed.
    pub fn delete(&self, stored: &StoredProfile) -> Result<(), StoreError> {
        Self::check_unchanged(stored)?;
        std::fs::remove_file(&stored.file)
            .map_err(|error| io_error(IoAction::Write, &stored.file, &error))?;
        remove_folder_if_empty(&stored.folder);
        Ok(())
    }

    /// Refuses a reserved name, a name `taken` reports, and a name another saved profile
    /// declares. `except` is the file that is allowed to hold it.
    fn check_name(
        &self,
        name: &ProfileName,
        except: Option<&Path>,
        taken: &dyn Fn(&ProfileName) -> Option<Taken>,
    ) -> Result<(), StoreError> {
        check_reserved(name)?;
        if let Some(by) = taken(name) {
            return Err(StoreError::NameTaken {
                name: name.clone(),
                by,
            });
        }
        let other = self
            .list()
            .into_iter()
            .find(|stored| stored.name() == Some(name) && Some(stored.file.as_path()) != except);
        if let Some(other) = other {
            return Err(StoreError::NameTaken {
                name: name.clone(),
                by: Taken::User(other.file),
            });
        }
        Ok(())
    }

    /// Fails when the file is missing or is not the text that was loaded.
    fn check_unchanged(stored: &StoredProfile) -> Result<(), StoreError> {
        match std::fs::read_to_string(&stored.file) {
            Ok(text) if text == stored.loaded_text => Ok(()),
            _ => Err(StoreError::Changed(stored.file.clone())),
        }
    }

    fn write_temp(temp: &Path, text: &str) -> Result<(), StoreError> {
        let mut handle = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temp)
            .map_err(|error| io_error(IoAction::Create, temp, &error))?;
        handle
            .write_all(text.as_bytes())
            .map_err(|error| io_error(IoAction::Write, temp, &error))?;
        handle
            .sync_all()
            .map_err(|error| io_error(IoAction::Write, temp, &error))
    }

    /// Writes `profile` as `<root>/<name>/profile.toml` into a folder that must not exist
    /// yet. A failure after the folder was made removes what was made.
    fn write_new(&self, name: &ProfileName, profile: &Profile) -> Result<PathBuf, StoreError> {
        let text = serialise(profile)?;
        std::fs::create_dir_all(&self.root)
            .map_err(|error| io_error(IoAction::Create, &self.root, &error))?;
        let folder = self.root.join(name.as_str());
        std::fs::create_dir(&folder).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                StoreError::FolderExists(folder.clone())
            } else {
                io_error(IoAction::Create, &folder, &error)
            }
        })?;
        let file = folder.join(PROFILE_FILE);
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .map_err(|error| io_error(IoAction::Create, &file, &error))
            .and_then(|mut handle| {
                handle
                    .write_all(text.as_bytes())
                    .map_err(|error| io_error(IoAction::Write, &file, &error))
            });
        if let Err(error) = written {
            // The folder was created by this call, so it holds at most this file.
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_dir(&folder);
            return Err(error);
        }
        Ok(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> ProfileName {
        ProfileName::new(text).expect("valid name")
    }

    fn ids(list: &[&str]) -> Vec<AppId> {
        list.iter()
            .map(|id| AppId::new(*id).expect("valid id"))
            .collect()
    }

    fn profile(text: &str) -> Profile {
        flat_profile(name(text), "A test profile.".to_owned(), &ids(&["firefox"]))
    }

    fn free(_: &ProfileName) -> Option<Taken> {
        None
    }

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = ProfileStore::new(dir.path().join("profiles"));
        (dir, store)
    }

    #[test]
    fn a_flat_profile_of_a_repeated_application_names_it_once_and_reads_back() {
        let built = flat_profile(name("office"), String::new(), &ids(&["vlc", "7zip", "vlc"]));
        let written: Vec<&str> = built
            .applications
            .iter()
            .map(|entry| entry.app_id.as_str())
            .collect();
        assert_eq!(written, ["vlc", "7zip"]);
        let (_dir, store) = store();
        store.create(&built, &free).expect("create");
        assert_eq!(store.list()[0].state, StoredState::Usable(built));
    }

    fn stored_named(store: &ProfileStore, text: &str) -> StoredProfile {
        store.find(&name(text)).expect("stored")
    }

    #[test]
    fn create_refuses_every_kind_of_taken_name() {
        let (_dir, store) = store();
        for by in [
            Taken::Shipped,
            Taken::Overlay,
            Taken::User(PathBuf::from("x")),
        ] {
            let expected = by.clone();
            let outcome = store.create(&profile("office"), &|_| Some(by.clone()));
            match outcome {
                Err(StoreError::NameTaken { by, .. }) => assert_eq!(by, expected),
                other => panic!("expected NameTaken, got {other:?}"),
            }
        }
        assert!(store.list().is_empty());
    }

    #[test]
    fn create_refuses_a_name_another_saved_profile_declares() {
        let (_dir, store) = store();
        let file = store.create(&profile("office"), &free).expect("first");
        let hand_made = store.root().join("whatever");
        std::fs::create_dir(&hand_made).expect("folder");
        std::fs::copy(&file, hand_made.join(PROFILE_FILE)).expect("copy");
        let outcome = store.create(&profile("office"), &free);
        assert!(matches!(
            outcome,
            Err(StoreError::NameTaken {
                by: Taken::User(_),
                ..
            })
        ));
    }

    #[test]
    fn create_refuses_reserved_names_but_not_lookalikes() {
        let (_dir, store) = store();
        for reserved in ["con", "nul", "com1", "lpt9", "nul.backup", "aux", "prn"] {
            let outcome = store.create(&profile(reserved), &free);
            assert!(
                matches!(outcome, Err(StoreError::ReservedName(_))),
                "{reserved}"
            );
        }
        for fine in ["console", "com10", "com0", "lpt", "com"] {
            store
                .create(&profile(fine), &free)
                .unwrap_or_else(|error| panic!("{fine}: {error}"));
        }
    }

    #[test]
    fn create_never_writes_into_an_existing_folder() {
        let (_dir, store) = store();
        let folder = store.root().join("office");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("keep.txt"), "mine").expect("file");
        let outcome = store.create(&profile("office"), &free);
        assert!(matches!(outcome, Err(StoreError::FolderExists(_))));
        assert!(!folder.join(PROFILE_FILE).exists());
        assert!(folder.join("keep.txt").exists());
    }

    #[test]
    fn create_refuses_an_empty_profile() {
        let (_dir, store) = store();
        let mut empty = profile("office");
        empty.applications[0].selected = false;
        assert!(matches!(
            store.create(&empty, &free),
            Err(StoreError::Empty)
        ));
        empty.applications.clear();
        assert!(matches!(
            store.create(&empty, &free),
            Err(StoreError::Empty)
        ));
        assert!(!store.root().exists());
    }

    #[test]
    fn update_replaces_the_content_and_leaves_no_temp_file() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        let new = flat_profile(name("office"), String::new(), &ids(&["vlc", "7zip"]));
        store.update(&stored, &new).expect("update");
        let again = stored_named(&store, "office");
        assert_eq!(again.state, StoredState::Usable(new));
        let leftovers: Vec<_> = std::fs::read_dir(&stored.folder)
            .expect("read")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec![PROFILE_FILE.to_owned()]);
    }

    #[test]
    fn update_refuses_when_the_file_changed_since_it_was_loaded() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        std::fs::write(&stored.file, "# edited by hand\n").expect("edit");
        let outcome = store.update(&stored, &profile("office"));
        assert!(matches!(outcome, Err(StoreError::Changed(_))));
        assert_eq!(
            std::fs::read_to_string(&stored.file).expect("read"),
            "# edited by hand\n"
        );
        std::fs::remove_file(&stored.file).expect("remove");
        assert!(matches!(
            store.update(&stored, &profile("office")),
            Err(StoreError::Changed(_))
        ));
    }

    #[test]
    fn update_refuses_an_empty_profile() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        let mut empty = profile("office");
        empty.applications.clear();
        assert!(matches!(
            store.update(&stored, &empty),
            Err(StoreError::Empty)
        ));
    }

    #[test]
    fn rename_refuses_a_taken_name_and_an_existing_folder() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("office");
        store.create(&profile("gaming"), &free).expect("gaming");
        let stored = stored_named(&store, "office");
        let outcome = store.rename(&stored, &name("gaming"), &free);
        assert!(matches!(
            outcome,
            Err(StoreError::NameTaken {
                by: Taken::User(_),
                ..
            })
        ));
        let outcome = store.rename(&stored, &name("shipped"), &|_| Some(Taken::Shipped));
        assert!(matches!(outcome, Err(StoreError::NameTaken { .. })));
        let outcome = store.rename(&stored, &name("con"), &free);
        assert!(matches!(outcome, Err(StoreError::ReservedName(_))));
        std::fs::create_dir(store.root().join("fresh")).expect("folder");
        let outcome = store.rename(&stored, &name("fresh"), &free);
        assert!(matches!(outcome, Err(StoreError::FolderExists(_))));
        assert!(stored.file.exists());
    }

    #[test]
    fn rename_removes_an_empty_old_folder_and_declares_the_new_name() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        let file = store.rename(&stored, &name("work"), &free).expect("rename");
        assert_eq!(file, store.root().join("work").join(PROFILE_FILE));
        assert!(!stored.folder.exists());
        assert_eq!(stored_named(&store, "work").file, file);
        assert!(matches!(
            store.find(&name("office")),
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn rename_keeps_the_other_files_of_the_old_folder() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        std::fs::write(stored.folder.join("notes.txt"), "mine").expect("sibling");
        store.rename(&stored, &name("work"), &free).expect("rename");
        assert!(stored.folder.join("notes.txt").exists());
        assert!(!stored.file.exists());
    }

    #[test]
    fn rename_refuses_when_the_file_changed() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        std::fs::write(&stored.file, "# edited\n").expect("edit");
        let outcome = store.rename(&stored, &name("work"), &free);
        assert!(matches!(outcome, Err(StoreError::Changed(_))));
        assert!(!store.root().join("work").exists());
    }

    #[test]
    fn delete_removes_the_file_and_an_empty_folder_only() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("office");
        store.create(&profile("gaming"), &free).expect("gaming");
        let office = stored_named(&store, "office");
        store.delete(&office).expect("delete");
        assert!(!office.folder.exists());
        let gaming = stored_named(&store, "gaming");
        std::fs::write(gaming.folder.join("notes.txt"), "mine").expect("sibling");
        store.delete(&gaming).expect("delete");
        assert!(!gaming.file.exists());
        assert!(gaming.folder.join("notes.txt").exists());
    }

    #[test]
    fn delete_refuses_when_the_file_changed_since_it_was_loaded() {
        let (_dir, store) = store();
        store.create(&profile("office"), &free).expect("create");
        let stored = stored_named(&store, "office");
        std::fs::write(&stored.file, "# edited by hand\n").expect("edit");
        assert!(matches!(store.delete(&stored), Err(StoreError::Changed(_))));
        assert!(stored.file.exists());

        let folder = store.root().join("broken");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join(PROFILE_FILE), "not = [valid").expect("file");
        let broken = store
            .list()
            .into_iter()
            .find(|entry| entry.folder == folder)
            .expect("listed");
        std::fs::write(&broken.file, "still = [broken").expect("edit");
        assert!(matches!(store.delete(&broken), Err(StoreError::Changed(_))));
        assert!(broken.file.exists());
    }

    #[test]
    fn delete_works_on_an_unreadable_entry() {
        let (_dir, store) = store();
        let folder = store.root().join("broken");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join(PROFILE_FILE), "not = [valid").expect("file");
        let listed = store.list();
        assert_eq!(listed.len(), 1);
        store.delete(&listed[0]).expect("delete");
        assert!(!folder.exists());
    }

    #[test]
    fn list_reports_unreadable_and_ignores_temp_and_loose_files() {
        let (_dir, store) = store();
        assert!(store.list().is_empty());
        store.create(&profile("office"), &free).expect("create");
        let broken = store.root().join("broken");
        std::fs::create_dir(&broken).expect("folder");
        std::fs::write(broken.join(PROFILE_FILE), "not = [valid").expect("file");
        std::fs::write(store.root().join("loose.toml"), "x").expect("loose");
        let only_temp = store.root().join("temp-only");
        std::fs::create_dir(&only_temp).expect("folder");
        std::fs::write(only_temp.join("profile.toml.1-2.tmp"), "x").expect("temp");
        let listed = store.list();
        assert_eq!(listed.len(), 2);
        assert!(matches!(listed[0].state, StoredState::Unreadable(_)));
        assert_eq!(listed[0].folder, broken);
        assert_eq!(listed[1].name(), Some(&name("office")));
    }

    #[test]
    fn two_folders_declaring_one_name_are_ambiguous() {
        let (_dir, store) = store();
        let file = store.create(&profile("office"), &free).expect("create");
        let twin = store.root().join("twin");
        std::fs::create_dir(&twin).expect("folder");
        std::fs::copy(&file, twin.join(PROFILE_FILE)).expect("copy");
        assert_eq!(store.list().len(), 2);
        match store.find(&name("office")) {
            Err(StoreError::Ambiguous { files, .. }) => assert_eq!(files.len(), 2),
            other => panic!("expected Ambiguous, got {other:?}"),
        }
    }

    #[test]
    fn default_location_prefers_documents() {
        let documents = Path::new("docs");
        let local = Path::new("local");
        assert_eq!(
            default_location(Some(documents), local),
            documents.join("WinForge")
        );
        assert_eq!(default_location(None, local), local.join("profiles"));
    }

    #[test]
    fn create_timestamped_names_to_the_millisecond() {
        let (_dir, store) = store();
        let now = jiff::Timestamp::from_millisecond(1_700_000_000_123).expect("timestamp");
        let file = store
            .create_timestamped(&ids(&["firefox"]), "Saved.".to_owned(), now)
            .expect("create");
        assert_eq!(
            file,
            store
                .root()
                .join("selection-20231114-221320123")
                .join(PROFILE_FILE)
        );
        let again = store.create_timestamped(&[], String::new(), now);
        assert!(matches!(again, Err(StoreError::FolderExists(_))));
    }

    fn entry(id: &str, selected: bool, priority: Option<u16>) -> ProfileEntry {
        ProfileEntry {
            app_id: AppId::new(id).expect("valid id"),
            selected,
            priority: priority
                .map(|value| winforge_core::ids::Priority::new(value).expect("priority")),
        }
    }

    fn child_of_base(applications: Vec<ProfileEntry>) -> (Profile, Vec<ResolvedEntry>) {
        let base = Profile {
            format: Some(PROFILE_FORMAT),
            name: name("base"),
            description: String::new(),
            inherits: Vec::new(),
            applications: vec![entry("vlc", true, None), entry("7zip", false, None)],
            settings: Vec::new(),
        };
        let child = Profile {
            format: Some(PROFILE_FORMAT),
            name: name("mine"),
            description: "Mine.".to_owned(),
            inherits: vec![name("base")],
            applications,
            settings: Vec::new(),
        };
        let mut known = std::collections::BTreeMap::new();
        known.insert(base.name.clone(), base);
        known.insert(child.name.clone(), child.clone());
        let resolved = winforge_core::profile::resolve(&child, &known).expect("resolves");
        (child, resolved.applications)
    }

    #[test]
    fn reticked_keeps_the_header_the_parents_and_the_priority_of_its_own_entries() {
        let (child, resolved) = child_of_base(vec![entry("firefox", true, Some(5))]);
        let result = reticked_profile(&child, &resolved, &ids(&["vlc", "firefox"]));
        assert_eq!(result.format, Some(PROFILE_FORMAT));
        assert_eq!(result.name, child.name);
        assert_eq!(result.description, "Mine.");
        assert_eq!(result.inherits, vec![name("base")]);
        assert_eq!(result.applications, vec![entry("firefox", true, Some(5))]);
    }

    #[test]
    fn reticked_unticks_an_own_entry_in_place_and_keeps_its_order() {
        let (child, resolved) = child_of_base(vec![
            entry("firefox", true, Some(5)),
            entry("git", true, None),
        ]);
        let result = reticked_profile(&child, &resolved, &ids(&["vlc", "git"]));
        assert_eq!(
            result.applications,
            vec![entry("firefox", false, Some(5)), entry("git", true, None)]
        );
    }

    #[test]
    fn reticked_writes_a_parent_application_only_where_the_tick_differs() {
        let (child, resolved) = child_of_base(Vec::new());
        let agree = reticked_profile(&child, &resolved, &ids(&["vlc"]));
        assert!(agree.applications.is_empty());
        let both = reticked_profile(&child, &resolved, &ids(&["7zip"]));
        assert_eq!(
            both.applications,
            vec![entry("7zip", true, None), entry("vlc", false, None)]
        );
    }

    #[test]
    fn reticked_adds_a_ticked_application_nobody_names() {
        let (child, resolved) = child_of_base(vec![entry("firefox", false, None)]);
        let result = reticked_profile(&child, &resolved, &ids(&["vlc", "git"]));
        assert_eq!(
            result.applications,
            vec![entry("firefox", false, None), entry("git", true, None)]
        );
    }

    #[test]
    fn rename_keeps_the_inheritance_and_the_priorities_as_it_always_did() {
        // Pins behaviour this change did not touch: it is not coverage of `reticked_profile`.
        let (_dir, store) = store();
        let (child, _) = child_of_base(vec![entry("firefox", true, Some(5))]);
        store.create(&child, &free).expect("create");
        let stored = stored_named(&store, "mine");
        store.rename(&stored, &name("work"), &free).expect("rename");
        let renamed = stored_named(&store, "work");
        let StoredState::Usable(profile) = renamed.state else {
            panic!("the renamed profile parses");
        };
        assert_eq!(profile.inherits, vec![name("base")]);
        assert_eq!(profile.applications, vec![entry("firefox", true, Some(5))]);
    }

    #[test]
    fn reticked_stamps_the_format_it_writes() {
        let (mut child, resolved) = child_of_base(vec![entry("firefox", true, None)]);
        child.format = None;
        let result = reticked_profile(&child, &resolved, &ids(&["vlc", "firefox"]));
        assert_eq!(result.format, Some(PROFILE_FORMAT));
    }

    #[test]
    fn reticked_gives_a_parent_application_the_priority_the_parent_declared() {
        let mut base_entry = entry("7zip", false, Some(9));
        base_entry.selected = false;
        let base = Profile {
            format: Some(PROFILE_FORMAT),
            name: name("base"),
            description: String::new(),
            inherits: Vec::new(),
            applications: vec![base_entry],
            settings: Vec::new(),
        };
        let child = Profile {
            format: Some(PROFILE_FORMAT),
            name: name("mine"),
            description: String::new(),
            inherits: vec![name("base")],
            applications: vec![entry("firefox", true, None)],
            settings: Vec::new(),
        };
        let mut known = std::collections::BTreeMap::new();
        known.insert(base.name.clone(), base);
        known.insert(child.name.clone(), child.clone());
        let resolved = winforge_core::profile::resolve(&child, &known).expect("resolves");
        let result = reticked_profile(&child, &resolved.applications, &ids(&["firefox", "7zip"]));
        assert_eq!(
            result.applications,
            vec![entry("firefox", true, None), entry("7zip", true, Some(9))]
        );
    }

    #[test]
    fn reticked_drops_an_unticked_entry_without_priority_when_there_is_no_parent() {
        let current = Profile {
            format: Some(PROFILE_FORMAT),
            name: name("flat"),
            description: String::new(),
            inherits: Vec::new(),
            applications: vec![
                entry("firefox", true, None),
                entry("git", true, None),
                entry("vlc", true, Some(3)),
            ],
            settings: Vec::new(),
        };
        let resolved = winforge_core::profile::resolve(
            &current,
            &std::collections::BTreeMap::from([(current.name.clone(), current.clone())]),
        )
        .expect("resolves");
        let result = reticked_profile(&current, &resolved.applications, &ids(&["firefox"]));
        assert_eq!(
            result.applications,
            vec![entry("firefox", true, None), entry("vlc", false, Some(3))]
        );
    }

    #[test]
    fn reticked_keeps_an_unticked_entry_without_priority_when_there_is_a_parent() {
        let (child, resolved) = child_of_base(vec![entry("firefox", true, None)]);
        let result = reticked_profile(&child, &resolved, &ids(&["vlc"]));
        assert_eq!(result.applications, vec![entry("firefox", false, None)]);
    }

    fn naming_settings(text: &str, settings: &[(&str, bool)]) -> Profile {
        let mut profile = flat_profile(name(text), String::new(), &[]);
        profile.settings = settings
            .iter()
            .map(|(id, selected)| winforge_core::profile::ProfileSetting {
                setting_id: winforge_core::SettingId::new(*id).expect("valid id"),
                selected: *selected,
            })
            .collect();
        profile
    }

    #[test]
    fn a_profile_ticking_only_a_setting_is_accepted_by_create_and_update() {
        let (_dir, store) = store();
        let settings_only = naming_settings("explorer", &[("show-file-extensions", true)]);
        store.create(&settings_only, &free).expect("create");
        let stored = stored_named(&store, "explorer");
        assert_eq!(stored.state, StoredState::Usable(settings_only.clone()));
        store.update(&stored, &settings_only).expect("update");
    }

    #[test]
    fn a_profile_whose_only_setting_is_unticked_is_still_empty() {
        let (_dir, store) = store();
        let unticked = naming_settings("explorer", &[("show-file-extensions", false)]);
        assert!(matches!(
            store.create(&unticked, &free),
            Err(StoreError::Empty)
        ));
    }

    #[test]
    fn a_profile_of_unticked_lines_is_accepted_by_create_and_update_when_it_inherits() {
        let (_dir, store) = store();
        let mut child = profile("child");
        child.inherits = vec![name("base")];
        child.applications[0].selected = false;
        store.create(&child, &free).expect("create");
        let stored = stored_named(&store, "child");
        store.update(&stored, &child).expect("update");
    }

    #[test]
    fn reticked_keeps_the_settings_verbatim() {
        let mut current = naming_settings(
            "mine",
            &[("show-file-extensions", true), ("dark-mode", false)],
        );
        current.applications = vec![entry("firefox", true, None)];
        let resolved = winforge_core::profile::resolve(
            &current,
            &std::collections::BTreeMap::from([(current.name.clone(), current.clone())]),
        )
        .expect("resolves");
        let result = reticked_profile(&current, &resolved.applications, &ids(&["firefox"]));
        assert_eq!(result.settings, current.settings);
    }
}
