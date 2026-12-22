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

//! One application, as the catalog describes it.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::detection::DetectionRule;
use crate::ids::{AppId, Category, Priority};
use crate::install::InstallSpec;
use crate::source::{SourceKind, SourceSpec};
use crate::version::Version;

/// The format of an application file that this build reads and writes.
///
/// A file that carries no number is format 1, so the number is optional when a person writes a
/// file and stamped when the program does. A number above this one is refused when the file is
/// read, by `catalog::toml_io::parse_application`.
pub const APPLICATION_FORMAT: u32 = 1;

/// An application the catalog can install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    /// The format of the file this was read from, or [`APPLICATION_FORMAT`] when the program
    /// writes one. Absent means format 1. It is the first key of a written file, so that a
    /// person opening it finds it without scrolling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    /// The identifier a profile, a command line and a receipt name it by.
    pub id: AppId,
    /// The name shown to the user.
    pub name: String,
    /// The group it is listed under.
    pub category: Category,
    /// One sentence on what it is, shown to the user.
    pub description: String,
    /// The vendor page, so the user can check what they are installing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Where it comes from, in no particular order: the configured source order decides.
    pub sources: Vec<SourceSpec>,
    /// How to tell whether it is already there.
    pub detection: DetectionRule,
    /// How a downloaded artifact of it is installed. Unused when the source is a package
    /// manager, which owns its own arguments.
    #[serde(default)]
    pub install: InstallSpec,
    /// Where it comes in the installation order, 1 first.
    #[serde(default)]
    pub priority: Priority,
    /// Whether a profile that lists it should have it ticked by default.
    #[serde(default)]
    pub default_required: bool,
    /// Free text for searching and filtering.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Other applications this one needs or benefits from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<Dependency>,
    /// Environments it must not be installed in, or only in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environment_restrictions: Vec<EnvironmentRestriction>,
    /// Things known to go wrong with it, in English, shown before installing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_issues: Vec<String>,
    /// Notes for whoever maintains the entry, never shown to the user.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maintainer_notes: Vec<String>,
    /// The source this entry prefers for updates, when it is not the installation one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_update_source: Option<SourceKind>,
    /// When somebody last checked that this entry still works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_verified: Option<Date>,
    /// Whether that check succeeded.
    #[serde(default)]
    pub verified: bool,
}

impl Application {
    /// The sources that can be carried out today, in the order given.
    pub fn supported_sources(&self) -> impl Iterator<Item = &SourceSpec> {
        self.sources.iter().filter(|source| source.is_supported())
    }

    /// The first source whose kind appears earliest in `order` and that can be carried
    /// out today.
    #[must_use]
    pub fn preferred_source(&self, order: &[SourceKind]) -> Option<&SourceSpec> {
        order.iter().find_map(|kind| {
            self.sources
                .iter()
                .find(|s| s.kind() == *kind && s.is_supported())
        })
    }

    /// Whether anything at all can install this application today.
    #[must_use]
    pub fn is_installable(&self) -> bool {
        self.sources.iter().any(SourceSpec::is_supported)
    }

    /// Whether this application may be installed in `environment`.
    #[must_use]
    pub fn allowed_in(&self, environment: Environment) -> bool {
        let mut only_in_seen = false;
        for restriction in &self.environment_restrictions {
            match restriction {
                EnvironmentRestriction::ExcludedIn {
                    environment: excluded,
                } => {
                    if *excluded == environment {
                        return false;
                    }
                }
                EnvironmentRestriction::OnlyIn {
                    environment: allowed,
                } => {
                    if *allowed == environment {
                        return true;
                    }
                    only_in_seen = true;
                }
            }
        }
        !only_in_seen
    }
}

/// Another application this one needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    /// The application depended on.
    pub app_id: AppId,
    /// How strong the dependency is.
    pub kind: DependencyKind,
    /// The lowest version that satisfies it. This version cannot check it, so a file that
    /// carries it is refused when it is read, see `catalog::toml_io::parse_application`. The
    /// writer can still write it for a value built in code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_version: Option<Version>,
    /// Why it is needed, in English, shown to the user when it is added to a plan.
    pub reason: String,
}

/// How strong a dependency is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    /// The application does not work without it, so a plan adds it.
    Required,
    /// Strongly suggested. A plan mentions it and leaves the choice to the user.
    Recommended,
    /// Adds something optional. A plan ignores it.
    Optional,
}

impl DependencyKind {
    /// Whether a plan pulls this dependency in by itself.
    #[must_use]
    pub const fn is_automatic(self) -> bool {
        matches!(self, Self::Required)
    }
}

/// A kind of computer an application can be restricted to or kept out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Environment {
    /// Ordinary hardware.
    PhysicalMachine,
    /// Windows Sandbox.
    WindowsSandbox,
    /// A Hyper-V guest.
    HyperV,
    /// A `VMware` guest.
    #[serde(rename = "vmware")]
    VMware,
    /// A `VirtualBox` guest.
    #[serde(rename = "virtualbox")]
    VirtualBox,
}

/// Where an application may or may not be installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EnvironmentRestriction {
    /// Must not be installed in this environment.
    ExcludedIn {
        /// The environment it is kept out of.
        environment: Environment,
    },
    /// Only makes sense in this environment.
    OnlyIn {
        /// The environment it is restricted to.
        environment: Environment,
    },
}

#[cfg(test)]
mod tests {
    use super::{Application, DependencyKind, Environment, EnvironmentRestriction};
    use crate::detection::{DetectionRule, FileCandidate, PathRoot};
    use crate::ids::{AppId, Category, Priority};
    use crate::install::InstallSpec;
    use crate::source::{DirectSource, SourceKind, SourceSpec, UrlResolver};

    fn application(sources: Vec<SourceSpec>) -> Application {
        Application {
            format: None,
            id: AppId::new("example").unwrap(),
            name: "Example".to_owned(),
            category: Category::new("utility").unwrap(),
            description: "An example.".to_owned(),
            homepage: None,
            sources,
            detection: DetectionRule::File {
                candidates: vec![FileCandidate {
                    root: PathRoot::ProgramFiles,
                    path: "Example\\example.exe".to_owned(),
                    read_version: true,
                }],
            },
            install: InstallSpec::default(),
            priority: Priority::default(),
            default_required: false,
            tags: Vec::new(),
            dependencies: Vec::new(),
            environment_restrictions: Vec::new(),
            known_issues: Vec::new(),
            maintainer_notes: Vec::new(),
            preferred_update_source: None,
            last_verified: None,
            verified: false,
        }
    }

    fn unsupported_direct() -> SourceSpec {
        SourceSpec::Direct(DirectSource {
            url: "https://example.invalid/latest/".to_owned(),
            resolver: UrlResolver::Unsupported {
                mechanism: "directory-listing".to_owned(),
                detail: "pick the newest installer".to_owned(),
            },
            sha256: None,
            expected_publisher: None,
            file_name: None,
        })
    }

    #[test]
    fn the_configured_order_decides_not_the_catalog_order() {
        let app = application(vec![
            SourceSpec::Chocolatey {
                package: "example".to_owned(),
            },
            SourceSpec::Winget {
                id: "Example.Example".to_owned(),
            },
        ]);
        let preferred = app.preferred_source(&[SourceKind::Winget, SourceKind::Chocolatey]);
        assert_eq!(preferred.map(SourceSpec::kind), Some(SourceKind::Winget));
        let preferred = app.preferred_source(&[SourceKind::Chocolatey, SourceKind::Winget]);
        assert_eq!(
            preferred.map(SourceSpec::kind),
            Some(SourceKind::Chocolatey)
        );
    }

    #[test]
    fn a_source_nobody_can_follow_is_not_offered() {
        let app = application(vec![unsupported_direct()]);
        assert!(!app.is_installable());
        assert_eq!(app.supported_sources().count(), 0);
        assert!(app.preferred_source(&[SourceKind::Direct]).is_none());
    }

    #[test]
    fn an_exclusion_keeps_an_application_out_of_one_environment_only() {
        let mut app = application(vec![SourceSpec::Winget { id: "X".to_owned() }]);
        app.environment_restrictions = vec![EnvironmentRestriction::ExcludedIn {
            environment: Environment::WindowsSandbox,
        }];
        assert!(!app.allowed_in(Environment::WindowsSandbox));
        assert!(app.allowed_in(Environment::PhysicalMachine));
    }

    #[test]
    fn a_restriction_to_one_environment_excludes_the_others() {
        let mut app = application(vec![SourceSpec::Winget { id: "X".to_owned() }]);
        app.environment_restrictions = vec![EnvironmentRestriction::OnlyIn {
            environment: Environment::WindowsSandbox,
        }];
        assert!(app.allowed_in(Environment::WindowsSandbox));
        assert!(!app.allowed_in(Environment::PhysicalMachine));
    }

    #[test]
    fn with_no_restriction_every_environment_is_allowed() {
        let app = application(vec![SourceSpec::Winget { id: "X".to_owned() }]);
        assert!(app.allowed_in(Environment::HyperV));
        assert!(app.allowed_in(Environment::PhysicalMachine));
    }

    #[test]
    fn only_a_required_dependency_joins_a_plan_by_itself() {
        assert!(DependencyKind::Required.is_automatic());
        assert!(!DependencyKind::Recommended.is_automatic());
        assert!(!DependencyKind::Optional.is_automatic());
    }
}
