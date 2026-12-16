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

//! `catalog validate` and `catalog import-legacy`.
//!
//! The gaps of the catalog, the applications this build cannot install, detect or run
//! unattended, are expected and documented, so they never fail the command. What does fail
//! it is a catalog that does not load, or one that contradicts itself: a profile naming an
//! application the catalog does not have, a profile that cannot be resolved, or
//! dependencies that cannot be put in order.

use std::path::Path;

use i18n_embed_fl::fl;
use serde::Serialize;
use serde_json::json;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::legacy::run_import;
use winforge_core::detection::Inventory;
use winforge_core::ids::AppId;

use crate::error::{CliError, chain};
use crate::exit::Exit;
use crate::render::gaps_report;
use crate::session::{JsonShape, Session};

/// A way the catalog contradicts itself. Not a gap: nothing about the computer is involved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Problem {
    /// A profile cannot be flattened: it inherits one that does not exist, or it loops.
    ProfileUnresolved {
        /// The profile.
        profile: String,
        /// What the catalog said, in English.
        detail: String,
    },
    /// A profile names an application the catalog does not have.
    ProfileUnknownApplication {
        /// The profile.
        profile: String,
        /// The application it names.
        app_id: AppId,
    },
    /// The dependencies of the applications cannot be put in an order.
    Ordering {
        /// What the catalog said, in English.
        detail: String,
    },
}

/// Everything wrong with the catalog that is not a gap.
#[must_use]
pub fn catalog_problems(catalog: &Catalog) -> Vec<Problem> {
    let mut problems = Vec::new();
    for profile in catalog.profiles() {
        match catalog.resolve_profile(&profile.name) {
            Ok(resolved) => {
                for entry in &resolved.applications {
                    if catalog.application(&entry.app_id).is_none() {
                        problems.push(Problem::ProfileUnknownApplication {
                            profile: profile.name.to_string(),
                            app_id: entry.app_id.clone(),
                        });
                    }
                }
            }
            Err(error) => problems.push(Problem::ProfileUnresolved {
                profile: profile.name.to_string(),
                detail: chain(&error),
            }),
        }
    }
    let every_application: Vec<AppId> = catalog
        .applications()
        .map(|application| application.id.clone())
        .collect();
    if let Err(error) = catalog.installation_order(&every_application) {
        problems.push(Problem::Ordering {
            detail: chain(&error),
        });
    }
    problems
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn catalog_validate(&mut self) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let catalog = &loaded.catalog;
        let gaps = catalog.gaps();
        let problems = catalog_problems(catalog);

        if self.options.json {
            let value = json!({
                "revision": catalog.revision(),
                "applications": catalog.len(),
                "profiles": catalog.profiles().count(),
                "settings": catalog.settings().count(),
                "gaps": {
                    "no_supported_source": gaps.no_supported_source,
                    "detection_unsupported": gaps
                        .detection_unsupported
                        .iter()
                        .map(|(id, reason)| json!({ "app_id": id, "reason": reason }))
                        .collect::<Vec<_>>(),
                    "cannot_run_unattended": gaps
                        .cannot_run_unattended
                        .iter()
                        .map(|(id, reason)| json!({ "app_id": id, "reason": reason }))
                        .collect::<Vec<_>>(),
                    "affected_applications": gaps.affected_applications(),
                },
                "problems": problems,
            });
            self.json(JsonShape::Validation, &value)?;
            return Ok(if problems.is_empty() {
                Exit::Success
            } else {
                Exit::Failure
            });
        }

        let report = gaps_report(&self.loader, catalog, &gaps);
        self.term.data(&report)?;
        if let Some(overlay) = &loaded.overlay {
            let text = fl!(
                self.loader,
                "validate-overlay",
                path = overlay.directory.display().to_string(),
                added = overlay.outcome.added.len(),
                replaced = overlay.outcome.replaced.len(),
                profiles = overlay.outcome.profiles
            );
            self.term.data("")?;
            self.term.data(&text)?;
        }

        self.term.data("")?;
        if problems.is_empty() {
            let text = fl!(self.loader, "validate-consistent");
            self.term.data(&text)?;
            return Ok(Exit::Success);
        }
        let heading = fl!(
            self.loader,
            "validate-problems-heading",
            count = problems.len()
        );
        self.term.data(&heading)?;
        for problem in &problems {
            let line = match problem {
                Problem::ProfileUnresolved { profile, detail } => fl!(
                    self.loader,
                    "validate-problem-profile",
                    profile = profile.clone(),
                    detail = detail.clone()
                ),
                Problem::ProfileUnknownApplication { profile, app_id } => fl!(
                    self.loader,
                    "validate-problem-unknown-application",
                    profile = profile.clone(),
                    id = app_id.to_string()
                ),
                Problem::Ordering { detail } => {
                    fl!(
                        self.loader,
                        "validate-problem-ordering",
                        detail = detail.clone()
                    )
                }
            };
            self.term.data(&format!("  {line}"))?;
        }
        Ok(Exit::Failure)
    }

    pub(crate) fn catalog_import_legacy(&mut self, root: &Path) -> Result<Exit, CliError> {
        let imported = run_import(root).map_err(CliError::Import)?;
        let report = &imported.report;

        let written_to = match &self.options.catalog {
            Some(directory) => {
                imported
                    .write_to(directory)
                    .map_err(|source| CliError::Import(source.into()))?;
                Some(directory.clone())
            }
            None => None,
        };

        if self.options.json {
            let value = json!({
                "applications": report.applications_written,
                "profiles": report.profiles_written,
                "written_to": written_to,
            });
            return self.json(JsonShape::Import, &value).map(|()| Exit::Success);
        }

        self.term.data(&report.to_markdown())?;
        self.term.data("")?;
        let text = match &written_to {
            Some(directory) => fl!(
                self.loader,
                "import-written",
                applications = report.applications_written,
                profiles = report.profiles_written,
                path = directory.display().to_string()
            ),
            None => fl!(self.loader, "import-not-written"),
        };
        self.term.data(&text)?;
        Ok(Exit::Success)
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::catalog::embedded::shipped_catalog;
    use winforge_core::ids::{AppId, ProfileName};
    use winforge_core::profile::{Profile, ProfileEntry};

    use super::{Problem, catalog_problems};

    #[test]
    fn the_shipped_catalog_contradicts_nothing() {
        let catalog = shipped_catalog().unwrap();
        assert_eq!(catalog_problems(&catalog), Vec::<Problem>::new());
    }

    #[test]
    fn a_profile_naming_an_unknown_application_is_a_problem() {
        let mut catalog = shipped_catalog().unwrap();
        catalog.insert_profile(Profile {
            format: None,
            name: ProfileName::new("broken").unwrap(),
            description: String::new(),
            inherits: Vec::new(),
            applications: vec![ProfileEntry {
                app_id: AppId::new("no-such-application").unwrap(),
                selected: true,
                priority: None,
            }],
            settings: Vec::new(),
        });
        let problems = catalog_problems(&catalog);
        assert_eq!(problems.len(), 1);
        assert!(matches!(
            &problems[0],
            Problem::ProfileUnknownApplication { profile, .. } if profile == "broken"
        ));
    }

    #[test]
    fn a_profile_that_inherits_a_missing_one_is_a_problem() {
        let mut catalog = shipped_catalog().unwrap();
        catalog.insert_profile(Profile {
            format: None,
            name: ProfileName::new("orphan").unwrap(),
            description: String::new(),
            inherits: vec![ProfileName::new("no-such-profile").unwrap()],
            applications: Vec::new(),
            settings: Vec::new(),
        });
        let problems = catalog_problems(&catalog);
        assert!(matches!(&problems[0], Problem::ProfileUnresolved { .. }));
    }
}
