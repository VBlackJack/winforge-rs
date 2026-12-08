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

use std::collections::BTreeSet;

use i18n_embed_fl::fl;
use serde::{Deserialize, Serialize};
use winforge_core::Application;
use winforge_core::detection::{DetectionOutcome, Inventory};
use winforge_core::ids::{AppId, Category};
use winforge_engine::{Offers, UpdateOutcome, outcome_for, winget_identifier};

use crate::cli::{ListArgs, SearchArgs, StatusArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::render::{
    detection_text, table, update_check_error_text, update_not_checked_text, update_text,
};
use crate::session::{JsonShape, Session};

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
    /// The version winget reads as installed, when `--updates` asked and winget listed
    /// exactly one row for the application.
    ///
    /// It is winget's own reading, from the registry, and not the version detection read:
    /// the two come from different places and are not shown as one change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winget_installed: Option<String>,
    /// The version winget offers, when `--updates` asked and winget listed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winget_available: Option<String>,
    /// What winget reported, when `--updates` asked and the check could run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<UpdateOutcome>,
    /// `true` when `--updates` asked and the check could not run at all, so that `update`
    /// is empty for every application. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_check_failed: Option<bool>,
}

/// What `--updates` found for one application, before it is put in a row.
struct UpdateCells {
    winget_installed: Option<String>,
    winget_available: Option<String>,
    update: Option<UpdateOutcome>,
}

impl UpdateCells {
    /// The cells for an application, from what winget offered.
    fn of(application: &Application, offers: &Offers) -> Self {
        let outcome = outcome_for(application, offers);
        // The two versions winget compared sit together, because they are the pair the
        // verdict is about. The version detection read stays in the status column.
        let (installed, available) = match &outcome {
            UpdateOutcome::WingetOffersNewer {
                installed,
                available,
            } => (Some(installed.to_string()), Some(available.to_string())),
            UpdateOutcome::InstalledVersionUnreadable { available } => {
                (None, Some(available.to_string()))
            }
            // Exhaustive on purpose, with no catch-all arm: a new `UpdateOutcome` variant must
            // decide here whether it carries versions instead of defaulting to none.
            UpdateOutcome::NotListed
            | UpdateOutcome::SeveralInstalls
            | UpdateOutcome::RowUnreadable
            | UpdateOutcome::StoreSource
            | UpdateOutcome::NoWingetSource
            | UpdateOutcome::PrefersAnotherSource(_) => (None, None),
        };
        Self {
            winget_installed: installed,
            winget_available: available,
            update: Some(outcome),
        }
    }

    const fn none() -> Self {
        Self {
            winget_installed: None,
            winget_available: None,
            update: None,
        }
    }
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
            return self.json(JsonShape::Applications, &entries);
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

        let check = if args.updates {
            let applications: Vec<&Application> = ids
                .iter()
                .filter_map(|id| catalog.application(id))
                .collect();
            self.ask_for_updates(&applications)?
        } else {
            UpdateCheck::NotAsked
        };

        let entries: Vec<StatusEntry> = ids
            .into_iter()
            .map(|id| match catalog.application(&id) {
                Some(application) => {
                    let cells = match &check {
                        UpdateCheck::Offers(offers) => UpdateCells::of(application, offers),
                        // Unchanged behaviour: an empty answer, as before the variant existed.
                        UpdateCheck::NothingToAsk => {
                            UpdateCells::of(application, &Offers::default())
                        }
                        UpdateCheck::NotAsked | UpdateCheck::Failed => UpdateCells::none(),
                    };
                    StatusEntry {
                        name: Some(application.name.clone()),
                        detection: Some(self.detect(application)),
                        app_id: id,
                        winget_installed: cells.winget_installed,
                        winget_available: cells.winget_available,
                        update: cells.update,
                        update_check_failed: matches!(check, UpdateCheck::Failed).then_some(true),
                    }
                }
                None => StatusEntry {
                    app_id: id,
                    name: None,
                    detection: None,
                    winget_installed: None,
                    winget_available: None,
                    update: None,
                    update_check_failed: None,
                },
            })
            .collect();

        // A check that could not run was already explained on the error stream, once. The
        // exit code says so too, so that a script does not mistake the rows for an answer.
        let exit = if matches!(check, UpdateCheck::Failed) {
            Exit::Failure
        } else {
            Exit::Success
        };
        if self.options.json {
            self.json(JsonShape::Status, &entries)?;
            return Ok(exit);
        }
        let with_updates = !matches!(check, UpdateCheck::NotAsked);
        for line in table(&self.status_rows(&entries, with_updates)) {
            self.term.data(&line)?;
        }
        if with_updates {
            self.print_update_counts(&entries)?;
        }
        Ok(exit)
    }

    /// Asks the update source once, for the whole run, and says why when it cannot answer.
    ///
    /// This is the one place that asks: `status --updates` and `update` both come here, so
    /// that the three behaviours below cannot drift apart. Nothing wanted is an empty
    /// answer and not a failure; the question is announced once unless `--quiet`; a failure
    /// is reported once on the error stream and returned as [`UpdateCheck::Failed`].
    pub(crate) fn ask_for_updates(
        &mut self,
        applications: &[&Application],
    ) -> Result<UpdateCheck, CliError> {
        let wanted: BTreeSet<String> = applications
            .iter()
            .filter_map(|application| winget_identifier(application))
            .map(str::to_owned)
            .collect();
        // Nothing to ask winget, and a table that matched nothing would read as a failure.
        if wanted.is_empty() {
            return Ok(UpdateCheck::NothingToAsk);
        }
        // `Terminal::say` itself does not look at `--quiet`: each command decides.
        if !self.options.quiet {
            let text = fl!(self.loader, "updates-asking");
            self.term.say(&text)?;
        }
        match self.services.updates.offers(&wanted) {
            Ok(offers) => Ok(UpdateCheck::Offers(offers)),
            Err(error) => {
                log::debug!("update check failed: {error:?}");
                // Once, here, and not in every row.
                let text = update_check_error_text(&self.loader, &error);
                self.term.problem(&text)?;
                Ok(UpdateCheck::Failed)
            }
        }
    }

    /// The table of `status`, with the three columns of the update check when it was asked.
    fn status_rows(&self, entries: &[StatusEntry], with_updates: bool) -> Vec<Vec<String>> {
        let mut header = vec![
            fl!(self.loader, "table-header-id"),
            fl!(self.loader, "table-header-name"),
            fl!(self.loader, "table-header-status"),
        ];
        if with_updates {
            header.push(fl!(self.loader, "table-header-winget-installed"));
            header.push(fl!(self.loader, "table-header-winget-available"));
            header.push(fl!(self.loader, "table-header-update"));
        }
        let mut rows = vec![header];
        for entry in entries {
            let state = match &entry.detection {
                Some(outcome) => detection_text(&self.loader, outcome),
                None => fl!(self.loader, "status-not-in-catalog"),
            };
            let mut row = vec![
                entry.app_id.to_string(),
                entry.name.clone().unwrap_or_default(),
                state,
            ];
            if with_updates {
                row.push(entry.winget_installed.clone().unwrap_or_default());
                row.push(entry.winget_available.clone().unwrap_or_default());
                row.push(match &entry.update {
                    Some(outcome) => update_text(&self.loader, outcome),
                    None if entry.update_check_failed == Some(true) => {
                        update_not_checked_text(&self.loader)
                    }
                    None => String::new(),
                });
            }
            rows.push(row);
        }
        rows
    }

    /// Two counts under the table: what winget offers something newer for, and what could
    /// not be checked. An application winget did not list is counted as not checked, because
    /// that silence does not show it is current.
    fn print_update_counts(&mut self, entries: &[StatusEntry]) -> Result<(), CliError> {
        let offering = entries
            .iter()
            .filter(|entry| matches!(entry.update, Some(UpdateOutcome::WingetOffersNewer { .. })))
            .count();
        let unchecked = entries
            .iter()
            .filter(|entry| {
                entry.detection.is_some()
                    && !matches!(entry.update, Some(UpdateOutcome::WingetOffersNewer { .. }))
            })
            .count();
        let offers_line = if offering == 0 {
            fl!(self.loader, "updates-offers-none")
        } else {
            fl!(self.loader, "updates-offers-count", count = offering)
        };
        let unchecked_line = if unchecked == 0 {
            fl!(self.loader, "updates-unchecked-none")
        } else {
            fl!(self.loader, "updates-unchecked-count", count = unchecked)
        };
        self.term.data("")?;
        self.term.data(&offers_line)?;
        self.term.data(&unchecked_line)
    }
}

/// What asking for updates came to.
pub(crate) enum UpdateCheck {
    /// `--updates` was not given.
    NotAsked,
    /// The source could not answer at all.
    Failed,
    /// The source answered.
    Offers(Offers),
    /// No wanted application declares a winget source, so the source was never asked.
    /// Nothing is known about what it offers, which an empty [`UpdateCheck::Offers`] would
    /// have claimed.
    NothingToAsk,
}
