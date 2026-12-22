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

//! The `profiles save`, `profiles rename` and `profiles delete` commands: the text form of
//! the window's "save as", "update", "rename" and "delete" on the profiles a person saved.
//!
//! The profiles live in one store shared with the window. A name that ships with the program
//! is never reused by a saved profile, so a `--profile` name means one thing.

use std::collections::BTreeMap;
use std::path::Path;

use i18n_embed_fl::fl;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::detection::Inventory;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::profile::{Profile, ResolvedEntry, ResolvedProfile, resolve};
use winforge_core::setting::SettingId;
use winforge_engine::profile_store::{
    ProfileStore, StoreError, StoredProfile, StoredState, Taken, flat_profile, reticked_profile,
};

use crate::cli::{ProfilesAction, ProfilesDeleteArgs, ProfilesSaveArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{ProfileSource, RealFiles, Selection, resolve_profile_source_in, select_in};
use crate::profiles::listing_name;
use crate::query::parse_app_id;
use crate::save::{SavedProfile, ticked_count, ticked_settings, unknown_applications};
use crate::session::{JsonShape, Session};

/// A profile name typed on the command line.
fn profile_name(value: &str) -> Result<ProfileName, CliError> {
    ProfileName::new(value.trim().to_ascii_lowercase()).map_err(|source| {
        CliError::ProfileNameInvalid {
            value: value.to_owned(),
            source,
        }
    })
}

/// Who already has a name that a saved profile may not take: a profile that ships with the
/// program, or one only the loaded catalog has.
fn taken_by<'a>(
    shipped: Option<&'a Catalog>,
    loaded: &'a Catalog,
) -> impl Fn(&ProfileName) -> Option<Taken> + 'a {
    move |wanted| {
        if shipped.is_some_and(|shipped| shipped.profile(wanted).is_some()) {
            Some(Taken::Shipped)
        } else if loaded.profile(wanted).is_some() {
            Some(Taken::Overlay)
        } else {
            None
        }
    }
}

/// The one unreadable stored profile whose folder bears `name`. A file that cannot be read
/// declares no name, so its folder is all that is left to designate it by. Several of them
/// designate none.
fn unreadable_in_folder(store: &ProfileStore, name: &ProfileName) -> Option<StoredProfile> {
    let mut folders: Vec<StoredProfile> = store
        .list()
        .into_iter()
        .filter(|stored| {
            matches!(stored.state, StoredState::Unreadable(_))
                && stored
                    .folder
                    .file_name()
                    .is_some_and(|folder| listing_name(&folder.to_string_lossy()) == *name)
        })
        .collect();
    (folders.len() == 1).then(|| folders.remove(0))
}

/// Why the saved profile a name designates cannot be used, when the store has no profile
/// declaring the name but an unreadable one in the folder of that name: without this, a file
/// that worked until it was refused would be said not to exist. Nothing when the file reads.
pub(crate) fn unreadable_profile(store: &ProfileStore, name: &ProfileName) -> Option<CliError> {
    let path = unreadable_in_folder(store, name)?.file;
    read_profile(&path)
        .err()
        .map(|source| CliError::Profile { path, source })
}

/// The stored profile a name designates for anything but a deletion, which needs it read.
fn find_to_use(store: &ProfileStore, name: &ProfileName) -> Result<StoredProfile, CliError> {
    match store.find(name) {
        Ok(stored) => Ok(stored),
        Err(StoreError::NotFound(missing)) => Err(unreadable_profile(store, name)
            .unwrap_or(CliError::Store(StoreError::NotFound(missing)))),
        Err(other) => Err(CliError::Store(other)),
    }
}

/// The stored profile a name designates for deletion: the one that declares it, or, when
/// none does, the unreadable one whose folder bears that name, since a file that cannot be
/// read declares nothing and could never be deleted otherwise.
fn find_for_delete(store: &ProfileStore, name: &ProfileName) -> Result<StoredProfile, CliError> {
    match store.find(name) {
        Ok(stored) => Ok(stored),
        Err(StoreError::NotFound(missing)) => {
            unreadable_in_folder(store, name).ok_or(CliError::Store(StoreError::NotFound(missing)))
        }
        Err(other) => Err(CliError::Store(other)),
    }
}

/// The description of the profile a `--from` value designates.
fn source_description(
    catalog: &Catalog,
    store: &ProfileStore,
    value: &Path,
) -> Result<String, CliError> {
    Ok(
        match resolve_profile_source_in(catalog, Some(store), value, &RealFiles)? {
            ProfileSource::Shipped(name) => catalog
                .profile(&name)
                .map(|profile| profile.description.clone())
                .unwrap_or_default(),
            ProfileSource::File(path) | ProfileSource::User(path) => {
                read_profile(&path)
                    .map_err(|source| CliError::Profile {
                        path: path.clone(),
                        source,
                    })?
                    .description
            }
        },
    )
}

/// The saved profile flattened with its parents, when it parses: what it ticks includes what
/// it inherits, and what is written back must not forget either.
///
/// # Errors
///
/// Returns the core error when a parent is unknown or inheritance loops.
fn resolved_parents(
    catalog: &Catalog,
    existing: Option<&StoredProfile>,
) -> Result<Option<ResolvedProfile>, CliError> {
    match existing {
        Some(StoredProfile {
            state: StoredState::Usable(profile),
            ..
        }) => {
            let mut known: BTreeMap<ProfileName, Profile> = catalog
                .profiles()
                .map(|shipped| (shipped.name.clone(), shipped.clone()))
                .collect();
            known.insert(profile.name.clone(), profile.clone());
            Ok(Some(resolve(profile, &known)?))
        }
        _ => Ok(None),
    }
}

/// Whether the profile `profiles save` is about to write ticks a setting. An update is judged
/// on what the saved profile resolves to, parents included, as what it declares holds only the
/// differences from them; a new profile has no parent and is judged on what it is written with.
fn ticks_a_setting(resolved: Option<&ResolvedProfile>, named: &[SettingId]) -> bool {
    resolved.map_or(!named.is_empty(), |resolved| !resolved.settings.is_empty())
}

/// The profile to write over `stored` once `ids` are ticked: the loaded one with only its
/// ticks changed, or a flat one when the file did not parse and there is nothing to keep.
fn rewritten(
    stored: &StoredProfile,
    resolved: Option<&[ResolvedEntry]>,
    name: &ProfileName,
    description: String,
    ids: &[AppId],
) -> Profile {
    match (&stored.state, resolved) {
        (StoredState::Usable(current), Some(entries)) => {
            let mut kept = reticked_profile(current, entries, ids);
            kept.description = description;
            kept
        }
        _ => flat_profile(name.clone(), description, ids),
    }
}

impl<I: Inventory> Session<'_, I> {
    /// The store of the profiles this person saved.
    pub(crate) fn store(&self) -> ProfileStore {
        ProfileStore::new(self.services.locations.saved_profiles.clone())
    }

    /// Turns a profile and application names into a selection, a saved profile name being
    /// one of the things the profile can be.
    pub(crate) fn select(
        &self,
        base: &Catalog,
        profile: Option<&Path>,
        applications: &[String],
    ) -> Result<Selection, CliError> {
        select_in(base, Some(&self.store()), profile, applications)
    }

    /// Prints the sentence that says what `profiles save` wrote, or its `--json` payload.
    fn report_saved(&mut self, saved: &SavedProfile) -> Result<(), CliError> {
        if self.options.json {
            return self.json(JsonShape::Profile, saved);
        }
        let text = fl!(
            self.loader,
            "profiles-saved",
            path = saved.path.display().to_string(),
            name = saved.name.to_string(),
            apps = saved.applications,
            settings = saved.settings
        );
        self.term.say(&text)
    }

    pub(crate) fn profiles_action(&mut self, action: &ProfilesAction) -> Result<Exit, CliError> {
        match action {
            ProfilesAction::Save(args) => self.profiles_save(args),
            ProfilesAction::Rename { old, new } => self.profiles_rename(old, new),
            ProfilesAction::Delete(args) => self.profiles_delete(args),
        }
    }

    fn profiles_save(&mut self, args: &ProfilesSaveArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let catalog = &loaded.catalog;
        let name = profile_name(&args.name)?;
        let unknown = unknown_applications(catalog, &args.apps)?;
        if !unknown.is_empty() {
            return Err(CliError::ApplicationsNotInCatalog(unknown));
        }
        let removed: Vec<AppId> = args
            .without
            .iter()
            .map(|text| parse_app_id(text))
            .collect::<Result<_, _>>()?;
        let store = self.store();
        // An update with no --from starts from what the saved profile already ticks.
        let existing = if args.update {
            Some(find_to_use(&store, &name)?)
        } else {
            None
        };
        // Nothing new to name is fine for an update: it only removes or keeps what is ticked.
        let (named, named_settings): (Vec<AppId>, Vec<SettingId>) =
            if args.update && args.source.is_none() && args.apps.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                let selection = self.select(catalog, args.source.as_deref(), &args.apps)?;
                (selection.ids, selection.settings)
            };
        let resolved = resolved_parents(catalog, existing.as_ref())?;
        let mut chosen: Vec<AppId> = match (&resolved, &args.source) {
            (Some(saved), None) => saved
                .applications
                .iter()
                .filter(|entry| entry.selected)
                .map(|entry| entry.app_id.clone())
                .collect(),
            _ => Vec::new(),
        };
        for id in &named {
            if !chosen.contains(id) {
                chosen.push(id.clone());
            }
        }
        let ids: Vec<AppId> = chosen
            .into_iter()
            .filter(|id| !removed.contains(id))
            .collect();
        if ids.is_empty() && !ticks_a_setting(resolved.as_ref(), &named_settings) {
            return Err(CliError::NothingSelected);
        }

        let shipped = shipped_catalog().ok();
        let taken = taken_by(shipped.as_ref(), catalog);
        let (path, written) = if let Some(stored) = existing {
            let description = match (&args.description, &stored.state) {
                (Some(text), _) => text.clone(),
                (None, StoredState::Usable(profile)) => profile.description.clone(),
                (None, StoredState::Unreadable(_)) => String::new(),
            };
            let entries = resolved.as_ref().map(|saved| saved.applications.as_slice());
            let new = rewritten(&stored, entries, &name, description, &ids);
            store.update(&stored, &new)?;
            (stored.file, new)
        } else {
            let description = match (&args.description, args.source.as_deref()) {
                (Some(text), _) => text.clone(),
                (None, Some(source)) => source_description(catalog, &store, source)?,
                (None, None) => String::new(),
            };
            let mut created = flat_profile(name.clone(), description, &ids);
            created.settings = ticked_settings(&named_settings);
            let file = store.create(&created, &taken)?;
            (file, created)
        };

        let saved = SavedProfile {
            path,
            name,
            applications: ids.len(),
            settings: resolved
                .as_ref()
                .map_or_else(|| ticked_count(&written), |saved| saved.settings.len()),
        };
        self.report_saved(&saved)?;
        for id in &ids {
            if let Some(application) = catalog.application(id)
                && application.install.per_user
            {
                let line = fl!(
                    self.loader,
                    "profiles-saved-per-user",
                    app = application.name.clone()
                );
                self.term.say(&line)?;
            }
        }
        Ok(Exit::Success)
    }

    fn profiles_rename(&mut self, old: &str, new: &str) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let old = profile_name(old)?;
        let new = profile_name(new)?;
        let store = self.store();
        let stored = find_to_use(&store, &old)?;
        let shipped = shipped_catalog().ok();
        let taken = taken_by(shipped.as_ref(), &loaded.catalog);
        let path = store
            .rename(&stored, &new, &taken)
            .map_err(CliError::StoreRename)?;
        let text = fl!(
            self.loader,
            "profiles-renamed",
            old = old.to_string(),
            new = new.to_string(),
            path = path.display().to_string()
        );
        self.term.say(&text)?;
        Ok(Exit::Success)
    }

    fn profiles_delete(&mut self, args: &ProfilesDeleteArgs) -> Result<Exit, CliError> {
        let name = profile_name(&args.name)?;
        let store = self.store();
        let stored = find_for_delete(&store, &name)?;
        if !args.yes {
            let prompt = fl!(
                self.loader,
                "profiles-delete-confirm",
                name = name.to_string(),
                path = stored.file.display().to_string(),
                hint = fl!(self.loader, "prompt-hint")
            );
            if !self.ask_yes(&prompt)? {
                let text = fl!(self.loader, "profiles-delete-declined");
                self.term.say(&text)?;
                return Ok(Exit::Declined);
            }
        }
        store.delete(&stored)?;
        let text = fl!(
            self.loader,
            "profiles-deleted",
            name = name.to_string(),
            path = stored.file.display().to_string()
        );
        self.term.say(&text)?;
        Ok(Exit::Success)
    }
}
