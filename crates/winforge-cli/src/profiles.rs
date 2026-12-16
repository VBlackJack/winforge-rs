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

//! The `profiles` command: the profiles of the catalog, which is the text form of the
//! window's profile chooser. The name in the first column is what `--profile` takes.

use i18n_embed_fl::fl;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use winforge_core::catalog::Catalog;
use winforge_core::detection::Inventory;
use winforge_core::ids::ProfileName;
use winforge_engine::profile_store::{StoredProfile, StoredState};

use crate::error::CliError;
use crate::exit::Exit;
use crate::render::table;
use crate::session::{JsonShape, Session};

/// What an unreadable saved profile is listed under when its folder name is no profile name.
const UNNAMED: &str = "unnamed";

/// The message that words each shipped profile, by profile name.
const ABOUT_KEYS: [(&str, &str); 5] = [
    ("base", "profile-about-base"),
    ("office", "profile-about-office"),
    ("gaming", "profile-about-gaming"),
    ("enterprise", "profile-about-enterprise"),
    ("personnel", "profile-about-personnel"),
];

/// One profile in the listing, as `--json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileListEntry {
    /// The name, which is the word to pass to `--profile`.
    pub name: ProfileName,
    /// The line on who the profile is for.
    pub description: String,
    /// How many applications the profile selects once what it inherits is added and what
    /// is not ticked is left out.
    pub applications: usize,
    /// How many settings the profile ticks once what it inherits is added.
    #[serde(default)]
    pub settings: usize,
    /// Where the profile comes from.
    #[serde(default)]
    pub origin: ProfileOrigin,
    /// The file of a saved profile; nothing for the others.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Why a saved profile cannot be used, in the language of the run; nothing when it can.
    #[serde(default)]
    pub problem: Option<String>,
}

/// Where a listed profile comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileOrigin {
    /// It ships with the program.
    #[default]
    Shipped,
    /// It comes from the catalog folder laid over the shipped one.
    Overlay,
    /// A person saved it.
    User,
}

impl<I: Inventory> Session<'_, I> {
    /// The description to show for `entry`: the translated text of a shipped profile whose
    /// description is still the shipped one, the data text otherwise.
    fn describe(
        &self,
        shipped: Option<&winforge_core::catalog::Catalog>,
        entry: &ProfileListEntry,
    ) -> String {
        let key = ABOUT_KEYS
            .iter()
            .find_map(|(name, key)| (*name == entry.name.as_str()).then_some(*key));
        let is_shipped_text = shipped
            .and_then(|catalog| catalog.profile(&entry.name))
            .is_some_and(|profile| profile.description == entry.description);
        match key {
            Some(key) if is_shipped_text && self.loader.has(key) => self.loader.get(key),
            _ => entry.description.clone(),
        }
    }

    pub(crate) fn profiles(&mut self) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let catalog = &loaded.catalog;
        let entries = catalog
            .profiles()
            .map(|profile| {
                let resolved = catalog.resolve_profile(&profile.name)?;
                Ok(ProfileListEntry {
                    name: profile.name.clone(),
                    description: profile.description.clone(),
                    applications: resolved.selected().count(),
                    settings: resolved.settings.len(),
                    origin: ProfileOrigin::Shipped,
                    path: None,
                    problem: None,
                })
            })
            .collect::<Result<Vec<_>, CliError>>()?;
        let shipped = winforge_core::catalog::embedded::shipped_catalog().ok();
        let mut entries = entries;
        for entry in &mut entries {
            let in_shipped = shipped
                .as_ref()
                .is_some_and(|shipped| shipped.profile(&entry.name).is_some());
            if !in_shipped {
                entry.origin = ProfileOrigin::Overlay;
            }
        }
        let mut saved: Vec<ProfileListEntry> = self
            .store()
            .list()
            .iter()
            .map(|stored| self.saved_entry(catalog, stored))
            .collect();
        saved.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
        entries.extend(saved);

        if self.options.json {
            self.json(JsonShape::Profiles, &entries)?;
            return Ok(Exit::Success);
        }
        if entries.is_empty() {
            let text = fl!(self.loader, "profiles-none");
            self.term.say(&text)?;
            return Ok(Exit::Success);
        }
        let mut rows = vec![vec![
            fl!(self.loader, "table-header-profile"),
            fl!(self.loader, "table-header-origin"),
            fl!(self.loader, "table-header-description"),
            fl!(self.loader, "table-header-applications"),
            fl!(self.loader, "table-header-settings"),
        ]];
        // A shipped profile reads in the language of the person; a profile of the data that
        // happens to bear a shipped name but says something else keeps its own text.
        for entry in &entries {
            rows.push(vec![
                entry.name.to_string(),
                self.origin_word(entry.origin),
                self.describe(shipped.as_ref(), entry),
                entry.applications.to_string(),
                entry.settings.to_string(),
            ]);
        }
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        for entry in entries.iter().filter(|entry| entry.problem.is_some()) {
            let line = fl!(
                self.loader,
                "profiles-problem",
                name = entry.name.to_string(),
                path = entry
                    .path
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                problem = entry.problem.clone().unwrap_or_default()
            );
            self.term.data("")?;
            self.term.data(&line)?;
        }
        let count = fl!(self.loader, "profiles-count", count = entries.len());
        self.term.data("")?;
        self.term.data(&count)?;
        Ok(Exit::Success)
    }
}

impl<I: Inventory> Session<'_, I> {
    /// The word for where a profile comes from.
    fn origin_word(&self, origin: ProfileOrigin) -> String {
        match origin {
            ProfileOrigin::Shipped => fl!(self.loader, "profiles-origin-shipped"),
            ProfileOrigin::Overlay => fl!(self.loader, "profiles-origin-overlay"),
            ProfileOrigin::User => fl!(self.loader, "profiles-origin-user"),
        }
    }

    /// The listing entry of one saved profile. One that cannot be used is kept, with
    /// nothing selected and the reason, so that it is seen and not mistaken for absent.
    fn saved_entry(&self, catalog: &Catalog, stored: &StoredProfile) -> ProfileListEntry {
        let folder_name = stored
            .folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let unusable = |name: ProfileName, description: String, problem: String| ProfileListEntry {
            name,
            description,
            applications: 0,
            settings: 0,
            origin: ProfileOrigin::User,
            path: Some(stored.file.clone()),
            problem: Some(problem),
        };
        match &stored.state {
            StoredState::Unreadable(cause) => unusable(
                listing_name(&folder_name),
                String::new(),
                crate::render::core_cause_text(&self.loader, cause),
            ),
            StoredState::Usable(profile) => {
                let mut copy = catalog.clone();
                copy.insert_profile(profile.clone());
                let resolved = copy.resolve_profile(&profile.name);
                let (applications, settings, problem) = match resolved {
                    Err(error) => (
                        0,
                        0,
                        Some(crate::render::core_cause_text(&self.loader, &error.cause())),
                    ),
                    Ok(resolved) => {
                        let ticked: Vec<_> = resolved.selected().collect();
                        let unknown: Vec<String> = ticked
                            .iter()
                            .filter(|entry| catalog.application(&entry.app_id).is_none())
                            .map(|entry| entry.app_id.to_string())
                            .collect();
                        if !unknown.is_empty() {
                            (
                                0,
                                0,
                                Some(fl!(
                                    self.loader,
                                    "profiles-problem-unknown-apps",
                                    apps = unknown.join(", ")
                                )),
                            )
                        } else if ticked.is_empty() && resolved.settings.is_empty() {
                            (0, 0, Some(fl!(self.loader, "profiles-problem-empty")))
                        } else {
                            (ticked.len(), resolved.settings.len(), None)
                        }
                    }
                };
                ProfileListEntry {
                    name: profile.name.clone(),
                    description: profile.description.clone(),
                    applications,
                    settings,
                    origin: ProfileOrigin::User,
                    path: Some(stored.file.clone()),
                    problem,
                }
            }
        }
    }
}

/// The name an unreadable saved profile is listed under: its folder name, made into a valid
/// profile name when it is not one.
pub(crate) fn listing_name(folder_name: &str) -> ProfileName {
    let cleaned: String = folder_name
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(['-', '.']);
    ProfileName::new(trimmed)
        .or_else(|_| ProfileName::new(UNNAMED))
        .expect("the fallback name is a valid profile name")
}
