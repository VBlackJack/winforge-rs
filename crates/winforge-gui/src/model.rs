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

//! What the window knows about the catalog and the profiles, with no widget in sight.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use winforge_core::app::{Application, Environment};
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::detection::DetectionObstacle;
use winforge_core::error::{CoreCause, CoreError};
use winforge_core::ids::{AppId, IdentifierRefusal, ProfileName};
use winforge_core::install::UnattendedObstacle;
use winforge_core::profile::{Profile, ResolvedProfile, resolve};
use winforge_core::source::SourceKind;
use winforge_engine::profile_store::{ProfileStore, StoreError, StoredProfile, StoredState, Taken};
use winforge_engine::{EngineCause, IoAction};

/// The name given to a saved profile that has neither a readable name nor a usable folder name.
const UNNAMED_PROFILE: &str = "unnamed";

/// The file a selection is saved to, and read from when it sits beside the executable.
pub const PROFILE_FILE: &str = "profile.toml";

/// Whether an application can be installed on this computer, and if not why.
///
/// The checks are the planner's, in the planner's order, so that a row greyed out here is
/// exactly an application the plan would skip. It is never silently absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// Nothing stands in the way.
    Available,
    /// Whether it is installed cannot be decided on this computer, so the planner skips it.
    CannotBeDetected(DetectionObstacle),
    /// It must not be installed on this kind of computer.
    ExcludedHere(Environment),
    /// No source can be carried out today.
    NoSource,
    /// Its only source is an installer that cannot run without a window.
    CannotRunSilently(UnattendedObstacle),
}

impl Availability {
    /// Whether the application can be ticked freely.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }
}

/// Decides whether `application` can be installed on a computer of kind `environment`.
#[must_use]
pub fn availability(application: &Application, environment: Environment) -> Availability {
    if let Some(obstacle) = application.detection.obstacle() {
        return Availability::CannotBeDetected(obstacle);
    }
    if !application.allowed_in(environment) {
        return Availability::ExcludedHere(environment);
    }
    if !application.is_installable() {
        return Availability::NoSource;
    }
    let has_other_way = application
        .supported_sources()
        .any(|source| source.kind() != SourceKind::Direct);
    if !has_other_way && !application.install.can_run_unattended() {
        let obstacle = application
            .install
            .unattended_obstacle()
            .unwrap_or(UnattendedObstacle::NeedsWindow);
        return Availability::CannotRunSilently(obstacle);
    }
    Availability::Available
}

/// Where a profile on offer came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileOrigin {
    /// Shipped in the catalog.
    Shipped,
    /// Saved by the user.
    User,
    /// The `profile.toml` beside the executable.
    Portable,
    /// The selection the window that asked for elevation handed to this elevated copy, in a
    /// temporary file: neither shipped, nor saved by the person, nor a folder they were given.
    Handoff,
}

/// A profile on offer in the chooser, already flattened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileChoice {
    /// Its name.
    pub name: ProfileName,
    /// Its one-line description.
    pub description: String,
    /// Where it came from.
    pub origin: ProfileOrigin,
    /// Whether the description is word for word the one the program ships under this name, so
    /// that its translation may be shown in its place. An overlay can replace a shipped
    /// profile under the same name with a description of its own, which is shown as written.
    /// Decided once, when the profile is loaded.
    pub shipped_description: bool,
    /// The applications it ticks, in installation order.
    pub selection: Vec<AppId>,
    /// The entry of the store this profile was read from, for a profile the person saved. It
    /// is what an update, a rename or a delete is checked against.
    pub stored: Option<Box<StoredProfile>>,
    /// Why the profile cannot be used, when it cannot. Such a profile is still listed, so that
    /// it can be seen and deleted, and is never chosen.
    pub problem: Option<ProfileProblem>,
}

/// Why a profile file could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileProblem {
    /// The file could not be read or is not a profile.
    Unreadable(CoreCause),
    /// Its inheritance names a profile that is not there, or loops, or it ticks an application
    /// the catalog does not have.
    Unresolvable(CoreCause),
    /// It ticks nothing.
    Empty,
}

/// Why the selection could not be written as a profile file, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveFailure {
    /// The name, the folder or the file was refused by the catalog or the file system.
    Cause(EngineCause),
    /// The selection could not be turned into TOML. `detail` is the serialiser's own message.
    Serialize {
        /// The serialiser's message.
        detail: String,
    },
}

/// `profile` flattened with its parents, found among the catalog's profiles; `profile` itself
/// is used as given, over any profile of the same name the catalog holds.
///
/// # Errors
///
/// Returns [`CoreError::UnknownProfile`] or [`CoreError::ProfileCycle`] from the core.
pub fn resolve_in(catalog: &Catalog, profile: &Profile) -> Result<ResolvedProfile, CoreError> {
    let mut known: BTreeMap<ProfileName, Profile> = catalog
        .profiles()
        .map(|shipped| (shipped.name.clone(), shipped.clone()))
        .collect();
    known.insert(profile.name.clone(), profile.clone());
    resolve(profile, &known)
}

/// Flattens `profile`, finding its parents among the catalog's profiles.
///
/// # Errors
///
/// Returns [`CoreError::UnknownProfile`] or [`CoreError::ProfileCycle`] from the core.
pub fn flatten(
    catalog: &Catalog,
    profile: &Profile,
    origin: ProfileOrigin,
) -> Result<ProfileChoice, CoreError> {
    let resolved = resolve_in(catalog, profile)?;
    Ok(ProfileChoice {
        name: profile.name.clone(),
        description: profile.description.clone(),
        origin,
        shipped_description: false,
        selection: resolved
            .selected()
            .map(|entry| entry.app_id.clone())
            .collect(),
        stored: None,
        problem: None,
    })
}

/// Reads a profile file from anywhere. Its file name is not required to match the name it
/// declares: the one beside the executable is always `profile.toml`.
///
/// # Errors
///
/// Returns the reason the file cannot be used.
pub fn read_profile_file(
    path: &Path,
    catalog: &Catalog,
    origin: ProfileOrigin,
) -> Result<ProfileChoice, ProfileProblem> {
    let profile = read_profile(path).map_err(|error| ProfileProblem::Unreadable(error.cause()))?;
    usable_choice(catalog, &profile, origin)
}

/// Flattens `profile` and checks that the window can use it: it ticks an application or a
/// setting, and every application it ticks is in the catalog.
fn usable_choice(
    catalog: &Catalog,
    profile: &Profile,
    origin: ProfileOrigin,
) -> Result<ProfileChoice, ProfileProblem> {
    let choice = flatten(catalog, profile, origin)
        .map_err(|error| ProfileProblem::Unresolvable(error.cause()))?;
    // A profile that ticks only settings is legitimate: the window has no settings page yet, so
    // it shows no ticked application, but it is not broken.
    let ticks_setting =
        resolve_in(catalog, profile).is_ok_and(|resolved| !resolved.settings.is_empty());
    if choice.selection.is_empty() && !ticks_setting {
        return Err(ProfileProblem::Empty);
    }
    // An id the catalog lacks has no row on the Applications page, so it could never be
    // unticked and would fail every plan built from the selection.
    if let Some(unknown) = choice
        .selection
        .iter()
        .find(|id| catalog.application(id).is_none())
    {
        return Err(ProfileProblem::Unresolvable(
            CoreError::UnknownApplication(unknown.clone()).cause(),
        ));
    }
    Ok(choice)
}

/// The profiles the catalog ships, flattened.
#[must_use]
pub fn shipped_profiles(catalog: &Catalog) -> Vec<ProfileChoice> {
    // What the program itself ships, read once: the catalog handed in may have been overlaid.
    let embedded = winforge_core::catalog::embedded::shipped_catalog().ok();
    let ships_description = |profile: &Profile| {
        embedded.as_ref().is_some_and(|shipped| {
            shipped
                .profiles()
                .any(|own| own.name == profile.name && own.description == profile.description)
        })
    };
    catalog
        .profiles()
        .filter_map(
            |profile| match flatten(catalog, profile, ProfileOrigin::Shipped) {
                Ok(mut choice) => {
                    choice.shipped_description = ships_description(profile);
                    Some(choice)
                }
                Err(error) => {
                    log::warn!(
                        "the shipped profile {} cannot be flattened: {error}",
                        profile.name
                    );
                    None
                }
            },
        )
        .collect()
}

/// The profiles the user saved, every one of them: a profile that cannot be used is listed with
/// the reason, so that it can be seen and deleted, and is never silently dropped.
#[must_use]
pub fn user_profiles(catalog: &Catalog, store: &ProfileStore) -> Vec<ProfileChoice> {
    store
        .list()
        .into_iter()
        .filter_map(|stored| {
            let outcome = match &stored.state {
                StoredState::Usable(profile) => {
                    usable_choice(catalog, profile, ProfileOrigin::User)
                }
                StoredState::Unreadable(cause) => Err(ProfileProblem::Unreadable(cause.clone())),
            };
            match outcome {
                Ok(mut choice) => {
                    choice.stored = Some(Box::new(stored));
                    Some(choice)
                }
                Err(problem) => unusable_choice(stored, problem),
            }
        })
        .collect()
}

/// The entry of a profile that cannot be used, named after its folder when that is a valid
/// name: the reason shown with it names the file, so nothing is lost either way.
fn unusable_choice(stored: StoredProfile, problem: ProfileProblem) -> Option<ProfileChoice> {
    log::warn!("{} is not used: {problem:?}", stored.file.display());
    let folder_name = stored
        .folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = stored
        .name()
        .cloned()
        .or_else(|| ProfileName::new(folder_name).ok())
        .or_else(|| ProfileName::new(UNNAMED_PROFILE).ok())?;
    Some(ProfileChoice {
        name,
        description: String::new(),
        origin: ProfileOrigin::User,
        shipped_description: false,
        selection: Vec::new(),
        stored: Some(Box::new(stored)),
        problem: Some(problem),
    })
}

/// Why a store operation was refused, as data the window words in the language shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreFailure {
    /// The text typed is not a valid profile name.
    InvalidName(IdentifierRefusal),
    /// The name is a Windows device name.
    Reserved(String),
    /// Another profile has the name.
    Taken {
        /// The name that was refused.
        name: String,
        /// Who has it.
        by: Taken,
    },
    /// A folder of that name exists.
    FolderExists(PathBuf),
    /// No saved profile has the name.
    NotFound(String),
    /// Several saved profiles have the name.
    Ambiguous {
        /// The name.
        name: String,
        /// How many saved profiles have it.
        count: usize,
    },
    /// The file is not what it was when it was opened.
    Changed(PathBuf),
    /// Nothing is ticked.
    Empty,
    /// A file or a folder could not be read or written.
    Io(EngineCause),
    /// The profile could not be turned into TOML.
    Serialize {
        /// The serialiser's message.
        detail: String,
    },
}

impl From<StoreError> for StoreFailure {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::ReservedName(name) => Self::Reserved(name),
            StoreError::NameTaken { name, by } => Self::Taken {
                name: name.to_string(),
                by,
            },
            StoreError::FolderExists(path) => Self::FolderExists(path),
            StoreError::NotFound(name) => Self::NotFound(name.to_string()),
            StoreError::Ambiguous { name, files } => Self::Ambiguous {
                name: name.to_string(),
                count: files.len(),
            },
            StoreError::Changed(path) => Self::Changed(path),
            StoreError::Empty => Self::Empty,
            StoreError::Io {
                action,
                path,
                kind,
                detail,
            } => Self::Io(EngineCause::Io {
                action,
                path,
                kind,
                detail,
            }),
            StoreError::Serialize { detail } => Self::Serialize { detail },
        }
    }
}

/// What a failed store write comes to for the places that report a [`SaveFailure`]: the
/// selection saved from the afterwards page, and the one handed to the elevated copy.
pub(crate) fn save_failure_of(error: StoreError) -> SaveFailure {
    match error {
        StoreError::Serialize { detail } => SaveFailure::Serialize { detail },
        StoreError::Io {
            action,
            path,
            kind,
            detail,
        } => SaveFailure::Cause(EngineCause::Io {
            action,
            path,
            kind,
            detail,
        }),
        StoreError::FolderExists(path) => SaveFailure::Cause(EngineCause::Io {
            action: IoAction::Create,
            kind: std::io::ErrorKind::AlreadyExists,
            detail: "the folder already exists".to_owned(),
            path,
        }),
        other => SaveFailure::Serialize {
            detail: other.to_string(),
        },
    }
}
