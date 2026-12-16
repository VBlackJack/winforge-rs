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

//! The `save-profile` command: a selection written as a profile file, which is the text form
//! of the window's "save selection" button. The file is what travels next to the program in
//! a portable folder, so it is flat: it inherits nothing and does not depend on this
//! program's catalog staying the same.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use i18n_embed_fl::fl;
use serde::{Deserialize, Serialize};
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::profile_to_toml;
use winforge_core::detection::Inventory;
use winforge_core::ids::ProfileName;
use winforge_core::profile::{PROFILE_FORMAT, Profile, ProfileEntry, ProfileSetting};
use winforge_core::setting::SettingId;

use crate::cli::SaveProfileArgs;
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{
    PATH_SEPARATORS, ProfileSource, RealFiles, Selection, resolve_profile_source_in,
};
use crate::portable::PROFILE_FILE_NAME;
use crate::query::parse_app_id;
use crate::session::{JsonShape, Session};

/// What was written, as `--json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedProfile {
    /// The file that was written.
    pub path: PathBuf,
    /// The name declared inside the file.
    pub name: ProfileName,
    /// How many applications the file holds, all of them ticked.
    pub applications: usize,
    /// How many settings the profile ticks. An entry the file names but leaves unticked is not
    /// counted.
    #[serde(default)]
    pub settings: usize,
}

/// The file a destination stands for: `profile.toml` inside it when it is a folder or is
/// written as one (a trailing separator), the destination itself otherwise.
fn target_file(destination: &Path) -> PathBuf {
    let written_as_folder = destination
        .to_str()
        .is_some_and(|text| text.ends_with(PATH_SEPARATORS));
    if written_as_folder || destination.is_dir() {
        destination.join(PROFILE_FILE_NAME)
    } else {
        destination.to_path_buf()
    }
}

/// The application names typed on the command line that the catalog does not have.
///
/// A profile file may legitimately name an application this catalog does not carry, since
/// the file can come from a newer one, and [`select`] tolerates that on purpose. A name
/// typed on the command line cannot: it is a typo, and this command writes a file meant to
/// be handed to somebody else, on whose computer the mistake would surface as an
/// application left out of the plan with nobody around who knows why. So this command, and
/// only this command, refuses them.
///
/// # Errors
///
/// Returns [`CliError::InvalidApplication`] for a name that is not an identifier at all.
pub(crate) fn unknown_applications(
    catalog: &Catalog,
    apps: &[String],
) -> Result<Vec<String>, CliError> {
    let mut unknown = Vec::new();
    for text in apps {
        let id = parse_app_id(text)?;
        if catalog.application(&id).is_none() {
            unknown.push(id.to_string());
        }
    }
    Ok(unknown)
}

/// The name to declare: the one asked for, or the shipped profile the selection came from.
pub(crate) fn declared_name(
    asked: Option<&str>,
    shipped: Option<ProfileName>,
) -> Result<ProfileName, CliError> {
    match asked {
        Some(value) => ProfileName::new(value).map_err(|source| CliError::ProfileNameInvalid {
            value: value.to_owned(),
            source,
        }),
        None => shipped.ok_or(CliError::ProfileNameMissing),
    }
}

/// The shipped profile `--profile` names, when it names one.
pub(crate) fn shipped_name(
    catalog: &Catalog,
    store: Option<&winforge_engine::profile_store::ProfileStore>,
    profile: Option<&Path>,
) -> Result<Option<ProfileName>, CliError> {
    let Some(value) = profile else {
        return Ok(None);
    };
    Ok(
        match resolve_profile_source_in(catalog, store, value, &RealFiles)? {
            ProfileSource::Shipped(name) => Some(name),
            ProfileSource::File(_) | ProfileSource::User(_) => None,
        },
    )
}

/// The flat profile for a selection: every application ticked, nothing inherited. A
/// priority is written only where the selection moved it away from the catalog's, so that
/// the file keeps the order it was asked for.
pub(crate) fn flat_profile(
    name: ProfileName,
    description: String,
    selection: &Selection,
    base: &Catalog,
) -> Profile {
    let applications = selection
        .ids
        .iter()
        .map(|id| {
            let moved = selection.catalog.application(id).map(|app| app.priority);
            let original = base.application(id).map(|app| app.priority);
            ProfileEntry {
                app_id: id.clone(),
                selected: true,
                priority: moved.filter(|priority| Some(*priority) != original),
            }
        })
        .collect();
    Profile {
        format: Some(PROFILE_FORMAT),
        name,
        description,
        inherits: Vec::new(),
        applications,
        settings: ticked_settings(&selection.settings),
    }
}

/// How many settings a profile ticks.
pub(crate) fn ticked_count(profile: &Profile) -> usize {
    profile
        .settings
        .iter()
        .filter(|setting| setting.selected)
        .count()
}

/// The entries of a profile for settings that are all ticked.
pub(crate) fn ticked_settings(ids: &[SettingId]) -> Vec<ProfileSetting> {
    ids.iter()
        .map(|id| ProfileSetting {
            setting_id: id.clone(),
            selected: true,
        })
        .collect()
}

/// Writes `text` to `path`, creating the folder it is in. Without `force`, a file already
/// there is [`CliError::ProfileExists`], and the check and the write are one operation so
/// that nothing is overwritten between them.
fn write_file(path: &Path, text: &str, force: bool) -> Result<(), CliError> {
    let io = |source| CliError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|source| CliError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let mut options = OpenOptions::new();
    options.write(true);
    if force {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    let mut file = options.open(path).map_err(|source| {
        if source.kind() == ErrorKind::AlreadyExists {
            CliError::ProfileExists(path.to_path_buf())
        } else {
            io(source)
        }
    })?;
    file.write_all(text.as_bytes()).map_err(io)
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn save_profile(&mut self, args: &SaveProfileArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let unknown = unknown_applications(&loaded.catalog, &args.apps)?;
        if !unknown.is_empty() {
            return Err(CliError::ApplicationsNotInCatalog(unknown));
        }
        let selection = self.select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let name = declared_name(
            args.name.as_deref(),
            shipped_name(
                &loaded.catalog,
                Some(&self.store()),
                args.profile.as_deref(),
            )?,
        )?;
        let profile = flat_profile(
            name.clone(),
            args.description.clone().unwrap_or_default(),
            &selection,
            &loaded.catalog,
        );
        let text = profile_to_toml(&profile).map_err(CliError::ProfileSerialize)?;
        let path = target_file(&args.destination);
        write_file(&path, &text, args.force)?;

        let saved = SavedProfile {
            path,
            name,
            applications: profile.applications.len(),
            settings: ticked_count(&profile),
        };
        if self.options.json {
            self.json(JsonShape::Profile, &saved)?;
        } else {
            let text = fl!(
                self.loader,
                "save-profile-written",
                path = saved.path.display().to_string(),
                name = saved.name.to_string(),
                apps = saved.applications,
                settings = saved.settings
            );
            self.term.say(&text)?;
        }
        Ok(Exit::Success)
    }
}
