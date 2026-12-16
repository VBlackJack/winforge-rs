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

//! The applications, profiles and settings this build knows about, held in memory.
//!
//! The catalog is one file per application so that a change to one entry is a readable
//! diff. A single large file was what the product being replaced had, and nobody could
//! review a change to it.
//!
//! What this module does not do is decide anything about the computer it is running on.
//! It answers "what could be installed and in what order", and reports what it cannot
//! support, so that a gap is a line in a report rather than an application that silently
//! disappears from the interface.

pub mod embedded;
pub mod hosts;
pub mod legacy;
pub mod toml_io;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::app::Application;
use crate::detection::DetectionObstacle;
use crate::error::CoreError;
use crate::ids::{AppId, Category, ProfileName};
use crate::install::UnattendedObstacle;
use crate::profile::{Profile, ResolvedProfile, resolve};
use crate::setting::{Setting, SettingId};

/// Applications, profiles and settings, keyed by identifier.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    applications: BTreeMap<AppId, Application>,
    profiles: BTreeMap<ProfileName, Profile>,
    settings: BTreeMap<SettingId, Setting>,
    revision: String,
}

impl Catalog {
    /// An empty catalog with the given revision, which is shown in diagnostics.
    #[must_use]
    pub fn new(revision: impl Into<String>) -> Self {
        Self {
            applications: BTreeMap::new(),
            profiles: BTreeMap::new(),
            settings: BTreeMap::new(),
            revision: revision.into(),
        }
    }

    /// The revision this catalog was built from.
    #[must_use]
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// Adds an application.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::DuplicateApplication`] when one of that identifier is already
    /// there, because a duplicate means two files disagree and neither should silently
    /// win.
    pub fn insert_application(&mut self, application: Application) -> Result<(), CoreError> {
        let id = application.id.clone();
        if self.applications.contains_key(&id) {
            return Err(CoreError::DuplicateApplication(id));
        }
        self.applications.insert(id, application);
        Ok(())
    }

    /// Adds an application, **replacing** one of the same identifier, and returns the one
    /// it replaced.
    ///
    /// This is the user overlay case: a file in the user's catalog directory is meant to
    /// override the shipped entry of the same name. It is a separate method from
    /// [`Catalog::insert_application`] on purpose, because two shipped files disagreeing is
    /// a bug that must be refused, while an override is a decision somebody took.
    pub fn overlay_application(&mut self, application: Application) -> Option<Application> {
        self.applications
            .insert(application.id.clone(), application)
    }

    /// Adds a profile, replacing one of the same name. A user profile is meant to
    /// override a shipped one of the same name, so this does not refuse a duplicate.
    pub fn insert_profile(&mut self, profile: Profile) {
        self.profiles.insert(profile.name.clone(), profile);
    }

    /// Adds a setting, replacing one of the same identifier.
    ///
    /// Like a profile, and unlike an application, a duplicate is not an error here: in the
    /// shipped catalog a file is named after the setting it holds, so two files cannot declare
    /// one identifier, and a user setting is meant to override a shipped one of the same name.
    pub fn insert_setting(&mut self, setting: Setting) {
        self.settings.insert(setting.id.clone(), setting);
    }

    /// The application of that identifier.
    #[must_use]
    pub fn application(&self, id: &AppId) -> Option<&Application> {
        self.applications.get(id)
    }

    /// Every application, by identifier.
    pub fn applications(&self) -> impl Iterator<Item = &Application> {
        self.applications.values()
    }

    /// How many applications there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.applications.len()
    }

    /// Whether there are no applications.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.applications.is_empty()
    }

    /// The profile of that name.
    #[must_use]
    pub fn profile(&self, name: &ProfileName) -> Option<&Profile> {
        self.profiles.get(name)
    }

    /// Every profile.
    pub fn profiles(&self) -> impl Iterator<Item = &Profile> {
        self.profiles.values()
    }

    /// The setting of that identifier.
    #[must_use]
    pub fn setting(&self, id: &SettingId) -> Option<&Setting> {
        self.settings.get(id)
    }

    /// Every setting, by identifier.
    pub fn settings(&self) -> impl Iterator<Item = &Setting> {
        self.settings.values()
    }

    /// Flattens a profile and everything it inherits.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::UnknownProfile`] when the profile or one of its parents is
    /// not in this catalog, and [`CoreError::ProfileCycle`] when inheritance loops.
    pub fn resolve_profile(&self, name: &ProfileName) -> Result<ResolvedProfile, CoreError> {
        let profile = self
            .profiles
            .get(name)
            .ok_or_else(|| CoreError::UnknownProfile(name.to_string()))?;
        resolve(profile, &self.profiles)
    }

    /// The applications whose name, identifier, description or tags contain `needle`,
    /// compared without case.
    pub fn search<'a>(&'a self, needle: &'a str) -> impl Iterator<Item = &'a Application> {
        let needle = needle.to_lowercase();
        self.applications.values().filter(move |application| {
            let haystack = [
                application.id.as_str(),
                application.name.as_str(),
                application.description.as_str(),
            ];
            haystack
                .iter()
                .any(|field| field.to_lowercase().contains(&needle))
                || application
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(&needle))
        })
    }

    /// The applications in one category.
    pub fn by_category<'a>(
        &'a self,
        category: &'a Category,
    ) -> impl Iterator<Item = &'a Application> {
        self.applications
            .values()
            .filter(move |application| application.category == *category)
    }

    /// Every category that has at least one application.
    #[must_use]
    pub fn categories(&self) -> BTreeSet<&Category> {
        self.applications
            .values()
            .map(|application| &application.category)
            .collect()
    }

    /// The order `requested` and their required dependencies must be installed in.
    ///
    /// Required dependencies are pulled in; recommended and optional ones are not. Within
    /// what the dependencies allow, the catalog priority decides, and the identifier
    /// breaks a tie so that the same request always gives the same order.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::UnknownApplication`] when a requested application or a
    /// required dependency is not in the catalog, and [`CoreError::DependencyCycle`] when
    /// the required dependencies loop.
    pub fn installation_order(&self, requested: &[AppId]) -> Result<Vec<AppId>, CoreError> {
        let mut wanted: BTreeSet<AppId> = BTreeSet::new();
        let mut queue: VecDeque<AppId> = requested.iter().cloned().collect();
        while let Some(id) = queue.pop_front() {
            let application = self
                .applications
                .get(&id)
                .ok_or_else(|| CoreError::UnknownApplication(id.clone()))?;
            if !wanted.insert(id) {
                continue;
            }
            for dependency in &application.dependencies {
                if dependency.kind.is_automatic() && !wanted.contains(&dependency.app_id) {
                    queue.push_back(dependency.app_id.clone());
                }
            }
        }

        // Kahn's algorithm over the required dependencies, taking the lowest priority
        // number first among the applications whose dependencies are all placed.
        let mut remaining: BTreeSet<AppId> = wanted.clone();
        let mut ordered: Vec<AppId> = Vec::with_capacity(remaining.len());
        while !remaining.is_empty() {
            let mut ready: Vec<&AppId> = remaining
                .iter()
                .filter(|id| {
                    self.applications.get(*id).is_some_and(|application| {
                        application
                            .dependencies
                            .iter()
                            .filter(|dependency| dependency.kind.is_automatic())
                            .all(|dependency| !remaining.contains(&dependency.app_id))
                    })
                })
                .collect();
            if ready.is_empty() {
                // Not a cycle: every application still waiting, alphabetical, which includes
                // those that only depend on a cycle.
                let chain: Vec<String> = remaining.iter().map(ToString::to_string).collect();
                return Err(CoreError::DependencyCycle(chain.join(", ")));
            }
            ready.sort_by_key(|id| {
                let priority = self
                    .applications
                    .get(*id)
                    .map_or(u16::MAX, |application| application.priority.get());
                (priority, (*id).clone())
            });
            let next = ready[0].clone();
            remaining.remove(&next);
            ordered.push(next);
        }
        Ok(ordered)
    }

    /// Everything this build cannot do with the catalog it was given.
    #[must_use]
    pub fn gaps(&self) -> CatalogGaps {
        let mut gaps = CatalogGaps::default();
        for application in self.applications.values() {
            if !application.is_installable() {
                gaps.no_supported_source.push(application.id.clone());
            }
            if let Some(obstacle) = application.detection.obstacle() {
                gaps.detection_unsupported
                    .push((application.id.clone(), obstacle));
            }
            let runs_an_artifact = application
                .sources
                .iter()
                .any(|source| source.kind() == crate::source::SourceKind::Direct);
            if !application.install.can_run_unattended()
                && runs_an_artifact
                && let Some(obstacle) = application.install.family.unattended_obstacle()
            {
                gaps.cannot_run_unattended
                    .push((application.id.clone(), obstacle));
            }
        }
        gaps
    }
}

/// What the catalog declares and this build cannot carry out.
///
/// This exists so that a limitation is reported once, by name, rather than discovered by
/// a user whose application quietly never installs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogGaps {
    /// Applications no source can install today.
    pub no_supported_source: Vec<AppId>,
    /// Applications whose presence cannot be decided, with what is missing.
    pub detection_unsupported: Vec<(AppId, DetectionObstacle)>,
    /// Applications whose installer cannot be run without a window, with what is in the
    /// way.
    pub cannot_run_unattended: Vec<(AppId, UnattendedObstacle)>,
}

impl CatalogGaps {
    /// Whether this build can carry out everything the catalog declares.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.no_supported_source.is_empty()
            && self.detection_unsupported.is_empty()
            && self.cannot_run_unattended.is_empty()
    }

    /// How many applications are affected by at least one gap.
    #[must_use]
    pub fn affected_applications(&self) -> usize {
        let mut ids: BTreeSet<&AppId> = BTreeSet::new();
        ids.extend(self.no_supported_source.iter());
        ids.extend(self.detection_unsupported.iter().map(|(id, _)| id));
        ids.extend(self.cannot_run_unattended.iter().map(|(id, _)| id));
        ids.len()
    }
}

#[cfg(test)]
mod tests {
    use super::Catalog;
    use crate::app::{Application, Dependency, DependencyKind};
    use crate::detection::{DetectionRule, FileCandidate, PathRoot};
    use crate::error::CoreError;
    use crate::ids::{AppId, Category, Priority};
    use crate::install::InstallSpec;
    use crate::profile::{Profile, ProfileEntry};
    use crate::source::SourceSpec;

    fn application(id: &str, priority: u16, requires: &[&str]) -> Application {
        Application {
            format: None,
            id: AppId::new(id).unwrap(),
            name: id.to_owned(),
            category: Category::new("utility").unwrap(),
            description: format!("The {id} application."),
            homepage: None,
            sources: vec![SourceSpec::Winget {
                id: format!("Example.{id}"),
            }],
            detection: DetectionRule::File {
                candidates: vec![FileCandidate {
                    root: PathRoot::ProgramFiles,
                    path: format!("{id}\\{id}.exe"),
                    read_version: true,
                }],
            },
            install: InstallSpec::default(),
            priority: Priority::new(priority).unwrap(),
            default_required: false,
            tags: vec!["example".to_owned()],
            dependencies: requires
                .iter()
                .map(|needed| Dependency {
                    app_id: AppId::new(*needed).unwrap(),
                    kind: DependencyKind::Required,
                    min_version: None,
                    reason: "needed".to_owned(),
                })
                .collect(),
            environment_restrictions: Vec::new(),
            known_issues: Vec::new(),
            maintainer_notes: Vec::new(),
            preferred_update_source: None,
            last_verified: None,
            verified: true,
        }
    }

    fn catalog(applications: Vec<Application>) -> Catalog {
        let mut catalog = Catalog::new("test");
        for application in applications {
            catalog.insert_application(application).unwrap();
        }
        catalog
    }

    #[test]
    fn two_files_declaring_the_same_application_is_refused() {
        let mut catalog = catalog(vec![application("vlc", 10, &[])]);
        let error = catalog
            .insert_application(application("vlc", 20, &[]))
            .unwrap_err();
        assert!(matches!(error, CoreError::DuplicateApplication(_)));
    }

    #[test]
    fn a_required_dependency_is_pulled_in_and_placed_first() {
        let catalog = catalog(vec![
            application("vscode", 5, &["git"]),
            application("git", 80, &[]),
        ]);
        let order = catalog
            .installation_order(&[AppId::new("vscode").unwrap()])
            .unwrap();
        let order: Vec<&str> = order.iter().map(AppId::as_str).collect();
        assert_eq!(order, ["git", "vscode"]);
    }

    #[test]
    fn a_recommended_dependency_is_not_pulled_in() {
        let mut vscode = application("vscode", 5, &[]);
        vscode.dependencies.push(Dependency {
            app_id: AppId::new("git").unwrap(),
            kind: DependencyKind::Recommended,
            min_version: None,
            reason: "source control".to_owned(),
        });
        let catalog = catalog(vec![vscode, application("git", 80, &[])]);
        let order = catalog
            .installation_order(&[AppId::new("vscode").unwrap()])
            .unwrap();
        assert_eq!(order.len(), 1);
    }

    #[test]
    fn priority_orders_what_dependencies_leave_free() {
        let catalog = catalog(vec![
            application("firefox", 30, &[]),
            application("chrome", 1, &[]),
        ]);
        let order = catalog
            .installation_order(&[
                AppId::new("firefox").unwrap(),
                AppId::new("chrome").unwrap(),
            ])
            .unwrap();
        let order: Vec<&str> = order.iter().map(AppId::as_str).collect();
        assert_eq!(order, ["chrome", "firefox"]);
    }

    #[test]
    fn a_dependency_cycle_is_refused_and_named() {
        let catalog = catalog(vec![
            application("left", 10, &["right"]),
            application("right", 10, &["left"]),
        ]);
        let error = catalog
            .installation_order(&[AppId::new("left").unwrap()])
            .unwrap_err();
        match error {
            CoreError::DependencyCycle(chain) => assert!(chain.contains("left")),
            other => panic!("expected a cycle, got {other:?}"),
        }
    }

    #[test]
    fn an_unknown_application_is_refused_by_name() {
        let catalog = catalog(vec![]);
        let error = catalog
            .installation_order(&[AppId::new("vlc").unwrap()])
            .unwrap_err();
        assert!(matches!(error, CoreError::UnknownApplication(_)));
    }

    #[test]
    fn search_looks_at_the_name_the_description_and_the_tags() {
        let catalog = catalog(vec![application("vlc", 10, &[])]);
        assert_eq!(catalog.search("VLC").count(), 1);
        assert_eq!(catalog.search("application").count(), 1);
        assert_eq!(catalog.search("example").count(), 1);
        assert_eq!(catalog.search("nothing").count(), 0);
    }

    #[test]
    fn a_profile_resolves_through_the_catalog() {
        let mut catalog = catalog(vec![application("vlc", 10, &[])]);
        catalog.insert_profile(Profile {
            format: None,
            name: crate::ids::ProfileName::new("base").unwrap(),
            description: "Everyday".to_owned(),
            inherits: Vec::new(),
            applications: vec![ProfileEntry {
                app_id: AppId::new("vlc").unwrap(),
                selected: true,
                priority: None,
            }],
            settings: Vec::new(),
        });
        let resolved = catalog
            .resolve_profile(&crate::ids::ProfileName::new("base").unwrap())
            .unwrap();
        assert_eq!(resolved.applications.len(), 1);
    }

    #[test]
    fn a_catalog_this_build_can_carry_out_reports_no_gaps() {
        let catalog = catalog(vec![application("vlc", 10, &[])]);
        let gaps = catalog.gaps();
        assert!(gaps.is_empty());
        assert_eq!(gaps.affected_applications(), 0);
    }

    #[test]
    fn an_unsupported_detection_is_reported_as_a_gap() {
        let mut sandbox = application("windows-sandbox", 10, &[]);
        sandbox.detection = DetectionRule::WindowsFeature {
            feature: "Containers-DisposableClientVM".to_owned(),
        };
        sandbox.sources = vec![SourceSpec::WindowsFeature {
            feature: "Containers-DisposableClientVM".to_owned(),
        }];
        let catalog = catalog(vec![sandbox]);
        let gaps = catalog.gaps();
        assert_eq!(gaps.no_supported_source.len(), 1);
        assert_eq!(gaps.detection_unsupported.len(), 1);
        assert_eq!(gaps.affected_applications(), 1);
    }
}
