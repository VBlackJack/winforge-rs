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

//! The read-only commands: `list`, `search` and `status`.

use i18n_embed_fl::fl;
use serde::{Deserialize, Serialize};
use winforge_core::Application;
use winforge_core::detection::{DetectionOutcome, Inventory};
use winforge_core::ids::{AppId, Category};

use crate::cli::{ListArgs, SearchArgs, StatusArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::render::{detection_text, table};
use crate::session::Session;

/// One application in a listing, as `--json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListEntry {
    /// The identifier.
    pub app_id: AppId,
    /// The name.
    pub name: String,
    /// The category.
    pub category: Category,
    /// Whether it is installed, when the listing asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detection: Option<DetectionOutcome>,
}

/// One application in `status`, as `--json` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusEntry {
    /// The identifier that was asked about.
    pub app_id: AppId,
    /// Its name, or nothing when the catalog does not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What detection found, or nothing when the catalog does not have the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detection: Option<DetectionOutcome>,
}

/// Parses what a person typed as an application name. Case does not matter to them, so it
/// does not matter here.
pub(crate) fn parse_app_id(text: &str) -> Result<AppId, CliError> {
    AppId::new(text.trim().to_ascii_lowercase()).map_err(|source| CliError::InvalidApplication {
        value: text.to_owned(),
        source,
    })
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn list(&mut self, args: &ListArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let catalog = &loaded.catalog;
        let category = args
            .category
            .as_ref()
            .map(|text| {
                Category::new(text.trim().to_ascii_lowercase()).map_err(|source| {
                    CliError::InvalidCategory {
                        value: text.clone(),
                        source,
                    }
                })
            })
            .transpose()?;
        let applications: Vec<&Application> = match &category {
            Some(category) => {
                let found: Vec<&Application> = catalog.by_category(category).collect();
                if found.is_empty() {
                    return Err(CliError::NoSuchCategory {
                        category: category.to_string(),
                        known: catalog
                            .categories()
                            .iter()
                            .map(ToString::to_string)
                            .collect(),
                    });
                }
                found
            }
            None => catalog.applications().collect(),
        };

        let filtering = args.installed || args.available;
        let mut entries = Vec::with_capacity(applications.len());
        for application in applications {
            let detection = filtering.then(|| self.detect(application));
            let keep = match &detection {
                None => true,
                Some(outcome) if args.installed => outcome.is_present(),
                Some(outcome) => {
                    matches!(outcome, DetectionOutcome::Absent) && application.is_installable()
                }
            };
            if keep {
                entries.push(ListEntry {
                    app_id: application.id.clone(),
                    name: application.name.clone(),
                    category: application.category.clone(),
                    detection,
                });
            }
        }
        self.print_listing(&entries)?;
        Ok(Exit::Success)
    }

    pub(crate) fn search(&mut self, args: &SearchArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let needle = args.text.join(" ");
        let entries: Vec<ListEntry> = loaded
            .catalog
            .search(&needle)
            .map(|application| ListEntry {
                app_id: application.id.clone(),
                name: application.name.clone(),
                category: application.category.clone(),
                detection: None,
            })
            .collect();
        if entries.is_empty() && !self.options.json {
            let text = fl!(self.loader, "search-none", text = needle);
            self.term.say(&text)?;
            return Ok(Exit::Success);
        }
        self.print_listing(&entries)?;
        Ok(Exit::Success)
    }

    fn print_listing(&mut self, entries: &[ListEntry]) -> Result<(), CliError> {
        if self.options.json {
            return self.json(&entries);
        }
        if entries.is_empty() {
            let text = fl!(self.loader, "list-none");
            return self.term.say(&text);
        }
        let with_status = entries.iter().any(|entry| entry.detection.is_some());
        let mut header = vec![
            fl!(self.loader, "table-header-id"),
            fl!(self.loader, "table-header-name"),
            fl!(self.loader, "table-header-category"),
        ];
        if with_status {
            header.push(fl!(self.loader, "table-header-status"));
        }
        let mut rows = vec![header];
        for entry in entries {
            let mut row = vec![
                entry.app_id.to_string(),
                entry.name.clone(),
                entry.category.to_string(),
            ];
            if let Some(outcome) = &entry.detection {
                row.push(detection_text(&self.loader, outcome));
            }
            rows.push(row);
        }
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        let count = fl!(self.loader, "list-count", count = entries.len());
        self.term.data("")?;
        self.term.data(&count)
    }

    pub(crate) fn status(&mut self, args: &StatusArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let catalog = &loaded.catalog;
        let ids: Vec<AppId> = if args.apps.is_empty() {
            catalog
                .applications()
                .map(|application| application.id.clone())
                .collect()
        } else {
            args.apps
                .iter()
                .map(|text| parse_app_id(text))
                .collect::<Result<_, _>>()?
        };

        let entries: Vec<StatusEntry> = ids
            .into_iter()
            .map(|id| match catalog.application(&id) {
                Some(application) => StatusEntry {
                    name: Some(application.name.clone()),
                    detection: Some(self.detect(application)),
                    app_id: id,
                },
                None => StatusEntry {
                    app_id: id,
                    name: None,
                    detection: None,
                },
            })
            .collect();

        if self.options.json {
            self.json(&entries)?;
            return Ok(Exit::Success);
        }
        let mut rows = vec![vec![
            fl!(self.loader, "table-header-id"),
            fl!(self.loader, "table-header-name"),
            fl!(self.loader, "table-header-status"),
        ]];
        for entry in &entries {
            let state = match &entry.detection {
                Some(outcome) => detection_text(&self.loader, outcome),
                None => fl!(self.loader, "status-not-in-catalog"),
            };
            rows.push(vec![
                entry.app_id.to_string(),
                entry.name.clone().unwrap_or_default(),
                state,
            ]);
        }
        for line in table(&rows) {
            self.term.data(&line)?;
        }
        Ok(Exit::Success)
    }
}
