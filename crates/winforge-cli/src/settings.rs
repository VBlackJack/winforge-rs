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

//! `settings`: listing, checking and applying the Windows settings of the catalog, and reading
//! back the record of a run.
//!
//! The engine does the work and keeps the record. This module only resolves what a person
//! typed, says what is about to happen, asks, and prints what the engine kept. `list`,
//! `status` and `show` never take the run lock; `apply` does, after the question.

use std::path::Path;

use i18n_embed_fl::fl;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use winforge_core::detection::Inventory;
use winforge_core::plan::PlanId;
use winforge_core::setting::{KeyPath, RegistryValue, Setting, SettingHive, SettingId, ValueName};
use winforge_core::setting_record::PreviousValue;
use winforge_engine::receipts::is_plain_plan_id;
use winforge_engine::{
    apply_settings, current_account, read_settings_record, settings_record_path,
};

use crate::error::CliError;
use crate::exit::Exit;
use crate::render::{
    previous_value_text, registry_value_text, setting_location_text, settings_record_report,
};
use crate::session::{JsonShape, Session};

/// One setting in `settings list` or `settings status`, as `--json` prints it.
///
/// `list` reads nothing, so it leaves the last three fields out. `status` fills them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingEntry {
    /// The identifier.
    pub setting_id: SettingId,
    /// The name.
    pub name: String,
    /// What the person gains.
    pub description: String,
    /// The hive the value lives in.
    pub hive: SettingHive,
    /// The key that holds the value, below the hive.
    pub key_path: KeyPath,
    /// The name of the value.
    pub value_name: ValueName,
    /// The value the setting wants.
    pub wanted: RegistryValue,
    /// What is in place, when the registry was read and said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_place: Option<PreviousValue>,
    /// Why the value could not be read, in the registry's own words, when it could not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_failure: Option<String>,
    /// Whether what is in place is already the wanted value, by the rule `settings apply`
    /// uses, when the registry was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub already_holds: Option<bool>,
}

impl SettingEntry {
    /// The entry of `setting`, with nothing read.
    fn of(setting: &Setting) -> Self {
        Self {
            setting_id: setting.id.clone(),
            name: setting.name.clone(),
            description: setting.description.clone(),
            hive: setting.hive,
            key_path: setting.key_path.clone(),
            value_name: setting.value_name.clone(),
            wanted: setting.wanted.clone(),
            in_place: None,
            read_failure: None,
            already_holds: None,
        }
    }
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn settings_list(&mut self) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let entries: Vec<SettingEntry> = loaded.catalog.settings().map(SettingEntry::of).collect();
        self.print_settings(&entries)?;
        Ok(Exit::Success)
    }

    pub(crate) fn settings_status(
        &mut self,
        ids: &[String],
        profile: Option<&Path>,
    ) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let settings = self.settings_asked_for(&loaded.catalog, ids, profile)?;
        let entries: Vec<SettingEntry> = settings
            .iter()
            .map(|setting| {
                let mut entry = SettingEntry::of(setting);
                match self.services.registry.read(
                    setting.hive,
                    &setting.key_path,
                    &setting.value_name,
                ) {
                    Ok(previous) => {
                        entry.already_holds = Some(previous.already_holds(&setting.wanted));
                        entry.in_place = Some(previous);
                    }
                    Err(reason) => entry.read_failure = Some(reason),
                }
                entry
            })
            .collect();
        self.print_settings(&entries)?;
        Ok(Exit::Success)
    }

    /// Prints entries as JSON or as text. An entry that was read gets a line on what is in
    /// place.
    fn print_settings(&mut self, entries: &[SettingEntry]) -> Result<(), CliError> {
        if self.options.json {
            return self.json(JsonShape::Settings, &entries);
        }
        if entries.is_empty() {
            let text = fl!(self.loader, "settings-none");
            return self.term.say(&text);
        }
        for entry in entries {
            let heading = fl!(
                self.loader,
                "settings-entry",
                id = entry.setting_id.to_string(),
                name = entry.name.clone()
            );
            self.term.data(&heading)?;
            let indent = "     ";
            let description = fl!(
                self.loader,
                "settings-entry-description",
                description = entry.description.clone()
            );
            self.term.data(&format!("{indent}{description}"))?;
            let location =
                setting_location_text(&self.loader, entry.hive, &entry.key_path, &entry.value_name);
            let place = fl!(
                self.loader,
                "settings-entry-location",
                location = location,
                wanted = registry_value_text(&self.loader, &entry.wanted)
            );
            self.term.data(&format!("{indent}{place}"))?;
            if let Some(detail) = &entry.read_failure {
                let line = fl!(
                    self.loader,
                    "settings-state-unreadable",
                    detail = detail.clone()
                );
                self.term.data(&format!("{indent}{line}"))?;
            } else if let (Some(in_place), Some(holds)) = (&entry.in_place, entry.already_holds) {
                let current = previous_value_text(&self.loader, in_place);
                let line = if holds {
                    fl!(self.loader, "settings-state-holds", current = current)
                } else {
                    fl!(self.loader, "settings-state-differs", current = current)
                };
                self.term.data(&format!("{indent}{line}"))?;
            }
        }
        Ok(())
    }

    pub(crate) fn settings_apply(
        &mut self,
        ids: &[String],
        profile: Option<&Path>,
        yes: bool,
    ) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        // Every name is resolved before anything is written, so one unknown name stops the
        // run instead of half of it.
        let settings = self.settings_asked_for(&loaded.catalog, ids, profile)?;
        self.say_settings_list(&settings)?;

        if !yes {
            let prompt = fl!(
                self.loader,
                "settings-apply-confirm",
                count = settings.len(),
                hint = fl!(self.loader, "prompt-hint")
            );
            if !self.ask_yes(&prompt)? {
                let text = fl!(self.loader, "settings-apply-declined");
                self.term.say(&text)?;
                return Ok(Exit::Declined);
            }
        }

        self.lock_for_run()?;
        // One moment, used for the start of the run and for its identifier.
        let started_at = Timestamp::now();
        let plan_id = PlanId::from_time(started_at);
        let applied = apply_settings(
            &*self.services.registry,
            &settings,
            plan_id,
            started_at,
            &self.services.locations.settings_records,
        );
        // Released as soon as the call returns, so that the lock does not outlive the run.
        self.run_lock = None;
        let record = applied?;

        if self.options.json {
            self.json(JsonShape::SettingsRun, &record)?;
        } else {
            let report = settings_record_report(&self.loader, &record);
            self.term.data(&report)?;
        }
        if record.written() > 0 {
            let note = fl!(self.loader, "settings-explorer-note");
            self.term.say(&note)?;
        }
        Ok(if record.failed() > 0 {
            Exit::Failure
        } else {
            Exit::Success
        })
    }

    /// Says what each setting is wanted at and whose registry it is, before the question
    /// and on a `--yes` run too.
    fn say_settings_list(&mut self, settings: &[Setting]) -> Result<(), CliError> {
        let heading = fl!(self.loader, "settings-apply-heading");
        self.term.say(&heading)?;
        for setting in settings {
            let line = fl!(
                self.loader,
                "settings-apply-entry",
                name = setting.name.clone(),
                id = setting.id.to_string(),
                location = setting_location_text(
                    &self.loader,
                    setting.hive,
                    &setting.key_path,
                    &setting.value_name
                ),
                wanted = registry_value_text(&self.loader, &setting.wanted)
            );
            self.term.say(&line)?;
        }
        // An empty name is no name, as the bootstrap reads the same call.
        let account = match current_account().filter(|name| !name.is_empty()) {
            Some(account) => fl!(self.loader, "settings-apply-account", account = account),
            None => fl!(self.loader, "settings-apply-account-unknown"),
        };
        self.term.say(&account)?;
        // A fact beside the account, never a reason or a refusal: an elevation of the same
        // account keeps the same hive.
        if self.services.elevated {
            let elevated = fl!(self.loader, "settings-apply-elevated");
            self.term.say(&elevated)?;
        }
        Ok(())
    }

    pub(crate) fn settings_show(&mut self, plan_id: &str) -> Result<Exit, CliError> {
        if !is_plain_plan_id(plan_id) {
            return Err(CliError::NoSettingsRecord(plan_id.to_owned()));
        }
        let path = settings_record_path(
            &self.services.locations.settings_records,
            &PlanId::from_text(plan_id),
        )?;
        if !path.is_file() {
            return Err(CliError::NoSettingsRecord(plan_id.to_owned()));
        }
        let record = read_settings_record(&path)?;
        if self.options.json {
            self.json(JsonShape::SettingsRun, &record)?;
        } else {
            let report = settings_record_report(&self.loader, &record);
            self.term.data(&report)?;
        }
        Ok(Exit::Success)
    }
}

impl<I: Inventory> Session<'_, I> {
    /// The settings a `settings` command was asked for: the ones a profile ticks when
    /// `profile` is given, otherwise the ones `ids` name, or all of the catalog's when none
    /// was named.
    fn settings_asked_for(
        &self,
        catalog: &winforge_core::catalog::Catalog,
        ids: &[String],
        profile: Option<&Path>,
    ) -> Result<Vec<Setting>, CliError> {
        match profile {
            Some(value) => {
                let selection = self.select(catalog, Some(value), &[]).map_err(|error| {
                    // A profile that ticks nothing at all is a profile that ticks no setting.
                    if matches!(error, CliError::NothingSelected) {
                        CliError::ProfileTicksNoSetting {
                            profile: value.display().to_string(),
                        }
                    } else {
                        error
                    }
                })?;
                settings_of_profile(
                    &selection.catalog,
                    &value.display().to_string(),
                    &selection.settings,
                )
            }
            None => resolve_settings(catalog, ids),
        }
    }
}

/// The settings a profile ticks, from the catalog.
///
/// This is the one road from a profile to the registry, and it never reaches
/// [`resolve_settings`]: an empty list there means "every setting", and a profile that ticks
/// none must not write the whole catalog.
fn settings_of_profile(
    catalog: &winforge_core::catalog::Catalog,
    profile: &str,
    ticked: &[SettingId],
) -> Result<Vec<Setting>, CliError> {
    if ticked.is_empty() {
        return Err(CliError::ProfileTicksNoSetting {
            profile: profile.to_owned(),
        });
    }
    ticked
        .iter()
        .map(|id| {
            catalog
                .settings()
                .find(|setting| &setting.id == id)
                .cloned()
                .ok_or_else(|| CliError::ProfileSettingUnknown {
                    profile: profile.to_owned(),
                    value: id.to_string(),
                    known: catalog
                        .settings()
                        .map(|setting| setting.id.to_string())
                        .collect(),
                })
        })
        .collect()
}

/// The settings `ids` name, in the order given and each once, or all of the catalog's when
/// none was named. Case does not matter to a person typing, so it does not matter here.
fn resolve_settings(
    catalog: &winforge_core::catalog::Catalog,
    ids: &[String],
) -> Result<Vec<Setting>, CliError> {
    if ids.is_empty() {
        return Ok(catalog.settings().cloned().collect());
    }
    let mut found: Vec<Setting> = Vec::with_capacity(ids.len());
    for text in ids {
        let wanted = text.trim().to_ascii_lowercase();
        let Some(setting) = catalog
            .settings()
            .find(|setting| setting.id.as_str() == wanted)
        else {
            return Err(CliError::UnknownSetting {
                value: text.clone(),
                known: catalog
                    .settings()
                    .map(|setting| setting.id.to_string())
                    .collect(),
            });
        };
        if !found.iter().any(|already| already.id == setting.id) {
            found.push(setting.clone());
        }
    }
    Ok(found)
}
