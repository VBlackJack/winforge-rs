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
use winforge_core::error::CoreError;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::install::UnattendedObstacle;
use winforge_core::profile::{Profile, resolve};
use winforge_core::source::SourceKind;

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
    /// The applications it ticks, in installation order.
    pub selection: Vec<AppId>,
}

/// Why a profile file could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileProblem {
    /// The file could not be read or is not a profile, in the core's words.
    Unreadable(String),
    /// Its inheritance names a profile that is not there, or loops, in the core's words.
    Unresolvable(String),
    /// It ticks nothing.
    Empty,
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
    let mut known: BTreeMap<ProfileName, Profile> = catalog
        .profiles()
        .map(|shipped| (shipped.name.clone(), shipped.clone()))
        .collect();
    known.insert(profile.name.clone(), profile.clone());
    let resolved = resolve(profile, &known)?;
    Ok(ProfileChoice {
        name: profile.name.clone(),
        description: profile.description.clone(),
        origin,
        selection: resolved
            .selected()
            .map(|entry| entry.app_id.clone())
            .collect(),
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
    let profile =
        read_profile(path).map_err(|error| ProfileProblem::Unreadable(describe(&error)))?;
    let choice = flatten(catalog, &profile, origin)
        .map_err(|error| ProfileProblem::Unresolvable(describe(&error)))?;
    if choice.selection.is_empty() {
        return Err(ProfileProblem::Empty);
    }
    Ok(choice)
}

/// A core error and the error under it, in one sentence.
fn describe(error: &CoreError) -> String {
    let mut sentence = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        sentence.push_str(": ");
        sentence.push_str(&inner.to_string());
        source = inner.source();
    }
    sentence
}

/// The profiles the catalog ships, flattened.
#[must_use]
pub fn shipped_profiles(catalog: &Catalog) -> Vec<ProfileChoice> {
    catalog
        .profiles()
        .filter_map(
            |profile| match flatten(catalog, profile, ProfileOrigin::Shipped) {
                Ok(choice) => Some(choice),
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

/// The profiles the user saved: one `profile.toml` in each folder of `directory`.
#[must_use]
pub fn user_profiles(catalog: &Catalog, directory: &Path) -> Vec<ProfileChoice> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path().join(PROFILE_FILE))
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(
            |path| match read_profile_file(path, catalog, ProfileOrigin::User) {
                Ok(choice) => Some(choice),
                Err(problem) => {
                    log::warn!("{} is not used: {problem:?}", path.display());
                    None
                }
            },
        )
        .collect()
}
