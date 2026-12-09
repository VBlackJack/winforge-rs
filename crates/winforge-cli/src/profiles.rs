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
use serde::{Deserialize, Serialize};
use winforge_core::detection::Inventory;
use winforge_core::ids::ProfileName;

use crate::error::CliError;
use crate::exit::Exit;
use crate::render::table;
use crate::session::{JsonShape, Session};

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
                })
            })
            .collect::<Result<Vec<_>, CliError>>()?;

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
            fl!(self.loader, "table-header-description"),
            fl!(self.loader, "table-header-applications"),
        ]];
        // A shipped profile reads in the language of the person; a profile of the data that
        // happens to bear a shipped name but says something else keeps its own text.
        let shipped = winforge_core::catalog::embedded::shipped_catalog().ok();
        for entry in &entries {
            rows.push(vec![
                entry.name.to_string(),
                self.describe(shipped.as_ref(), entry),
                entry.applications.to_string(),
            ]);
        }
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        let count = fl!(self.loader, "profiles-count", count = entries.len());
        self.term.data("")?;
        self.term.data(&count)?;
        Ok(Exit::Success)
    }
}
