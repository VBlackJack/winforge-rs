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

//! A saved selection of applications, and what it inherits.
//!
//! Inheritance is a shipped feature of the product being replaced, so it is here from the
//! start: a profile can include everything one or more parents list. Resolution flattens
//! the tree, keeps the nearest entry when a parent and a child both name an application,
//! and refuses a cycle.
//!
//! A profile is also the portable artifact the product is sold on. Put `winforge.exe` and
//! a `profile.toml` in the same folder, hand the folder to somebody, and a double click
//! installs the selection. That is why the file is small, readable, and carries no
//! absolute paths.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::{AppId, Priority, ProfileName};

/// The format of a profile file that this build reads and writes.
///
/// A file that carries no number is format 1, so the number is optional when a person writes a
/// file and stamped when the program does. A number above this one is refused when the file is
/// read, by `catalog::toml_io::parse_profile`.
pub const PROFILE_FORMAT: u32 = 1;

/// A selection of applications, possibly built on other profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The format of the file this was read from, or [`PROFILE_FORMAT`] when the program
    /// writes one. Absent means format 1. It is the first key of a written file, so that a
    /// person opening it finds it without scrolling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    /// The name this profile is referred to by.
    pub name: ProfileName,
    /// One line on who it is for, shown in the interface.
    #[serde(default)]
    pub description: String,
    /// Profiles whose entries this one also includes, nearest last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inherits: Vec<ProfileName>,
    /// The applications this profile names itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applications: Vec<ProfileEntry>,
}

/// One application in a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileEntry {
    /// The application named.
    pub app_id: AppId,
    /// Whether it is ticked when the profile is opened.
    #[serde(default = "default_true")]
    pub selected: bool,
    /// An installation order for this profile only, replacing the catalog one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
}

const fn default_true() -> bool {
    true
}

/// A profile with its inheritance flattened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedProfile {
    /// The profile that was resolved.
    pub name: ProfileName,
    /// Its description.
    pub description: String,
    /// Every entry, the nearest declaration of each application winning.
    pub applications: Vec<ResolvedEntry>,
    /// The profiles it was built from, furthest first, for the interface to show.
    pub lineage: Vec<ProfileName>,
}

/// One entry of a resolved profile, with the profile it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedEntry {
    /// The application named.
    pub app_id: AppId,
    /// Whether it is ticked.
    pub selected: bool,
    /// The order override, when one was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The profile this entry was declared in, which may be a parent.
    pub declared_in: ProfileName,
}

impl ResolvedProfile {
    /// The applications that are ticked.
    pub fn selected(&self) -> impl Iterator<Item = &ResolvedEntry> {
        self.applications.iter().filter(|entry| entry.selected)
    }

    /// Whether this entry came from a parent rather than from the profile itself.
    #[must_use]
    pub fn is_inherited(&self, entry: &ResolvedEntry) -> bool {
        entry.declared_in != self.name
    }
}

/// Where [`resolve`] looks profiles up.
pub trait ProfileSource {
    /// The profile of that name, if there is one.
    fn profile(&self, name: &ProfileName) -> Option<&Profile>;
}

impl ProfileSource for BTreeMap<ProfileName, Profile> {
    fn profile(&self, name: &ProfileName) -> Option<&Profile> {
        self.get(name)
    }
}

/// Flattens `profile` and everything it inherits.
///
/// Parents are applied furthest first, so an entry declared closer to `profile` replaces
/// the same application declared further away. Entries are returned in installation
/// order: by priority, then by identifier so that two runs of the same profile produce
/// the same plan.
///
/// # Errors
///
/// Returns [`CoreError::UnknownProfile`] when a parent is not in `source`, and
/// [`CoreError::ProfileCycle`] when inheritance comes back to a profile already being
/// resolved.
pub fn resolve(
    profile: &Profile,
    source: &dyn ProfileSource,
) -> Result<ResolvedProfile, CoreError> {
    let mut entries: BTreeMap<AppId, ResolvedEntry> = BTreeMap::new();
    let mut lineage = Vec::new();
    let mut visiting = Vec::new();
    collect(profile, source, &mut entries, &mut lineage, &mut visiting)?;

    let mut applications: Vec<ResolvedEntry> = entries.into_values().collect();
    applications.sort_by(|left, right| {
        let left_priority = left.priority.unwrap_or_default();
        let right_priority = right.priority.unwrap_or_default();
        left_priority
            .cmp(&right_priority)
            .then_with(|| left.app_id.cmp(&right.app_id))
    });

    Ok(ResolvedProfile {
        name: profile.name.clone(),
        description: profile.description.clone(),
        applications,
        lineage,
    })
}

fn collect(
    profile: &Profile,
    source: &dyn ProfileSource,
    entries: &mut BTreeMap<AppId, ResolvedEntry>,
    lineage: &mut Vec<ProfileName>,
    visiting: &mut Vec<ProfileName>,
) -> Result<(), CoreError> {
    if visiting.contains(&profile.name) {
        let mut chain: Vec<String> = visiting.iter().map(ToString::to_string).collect();
        chain.push(profile.name.to_string());
        return Err(CoreError::ProfileCycle(chain.join(" -> ")));
    }
    visiting.push(profile.name.clone());

    for parent_name in &profile.inherits {
        let parent = source
            .profile(parent_name)
            .ok_or_else(|| CoreError::UnknownProfile(parent_name.to_string()))?;
        collect(parent, source, entries, lineage, visiting)?;
    }

    if !lineage.contains(&profile.name) {
        lineage.push(profile.name.clone());
    }

    for entry in &profile.applications {
        entries.insert(
            entry.app_id.clone(),
            ResolvedEntry {
                app_id: entry.app_id.clone(),
                selected: entry.selected,
                priority: entry.priority,
                declared_in: profile.name.clone(),
            },
        );
    }

    visiting.pop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Profile, ProfileEntry, resolve};
    use crate::error::CoreError;
    use crate::ids::{AppId, Priority, ProfileName};

    fn profile(name: &str, inherits: &[&str], apps: &[(&str, bool)]) -> Profile {
        Profile {
            format: None,
            name: ProfileName::new(name).unwrap(),
            description: String::new(),
            inherits: inherits
                .iter()
                .map(|parent| ProfileName::new(*parent).unwrap())
                .collect(),
            applications: apps
                .iter()
                .map(|(id, selected)| ProfileEntry {
                    app_id: AppId::new(*id).unwrap(),
                    selected: *selected,
                    priority: None,
                })
                .collect(),
        }
    }

    fn source(profiles: Vec<Profile>) -> BTreeMap<ProfileName, Profile> {
        profiles
            .into_iter()
            .map(|profile| (profile.name.clone(), profile))
            .collect()
    }

    #[test]
    fn a_child_sees_everything_its_parent_lists() {
        let base = profile("base", &[], &[("firefox", true), ("vlc", true)]);
        let office = profile("office", &["base"], &[("libreoffice", true)]);
        let source = source(vec![base, office.clone()]);

        let resolved = resolve(&office, &source).unwrap();
        let ids: Vec<&str> = resolved
            .applications
            .iter()
            .map(|e| e.app_id.as_str())
            .collect();
        assert_eq!(ids, ["firefox", "libreoffice", "vlc"]);
        assert_eq!(
            resolved
                .lineage
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            ["base", "office"]
        );
    }

    #[test]
    fn the_nearest_declaration_wins_and_says_where_it_came_from() {
        let base = profile("base", &[], &[("vlc", true)]);
        let office = profile("office", &["base"], &[("vlc", false)]);
        let source = source(vec![base, office.clone()]);

        let resolved = resolve(&office, &source).unwrap();
        let entry = &resolved.applications[0];
        assert!(!entry.selected);
        assert_eq!(entry.declared_in.as_str(), "office");
        assert!(!resolved.is_inherited(entry));
        assert_eq!(resolved.selected().count(), 0);
    }

    #[test]
    fn an_entry_only_a_parent_declares_is_marked_inherited() {
        let base = profile("base", &[], &[("vlc", true)]);
        let office = profile("office", &["base"], &[]);
        let source = source(vec![base, office.clone()]);

        let resolved = resolve(&office, &source).unwrap();
        let entry = &resolved.applications[0];
        assert_eq!(entry.declared_in.as_str(), "base");
        assert!(resolved.is_inherited(entry));
    }

    #[test]
    fn priority_then_identifier_decides_the_order() {
        let mut personal = profile("personal", &[], &[("zoxide", true), ("git", true)]);
        personal.applications[0].priority = Some(Priority::new(1).unwrap());
        let source = source(vec![personal.clone()]);

        let resolved = resolve(&personal, &source).unwrap();
        let ids: Vec<&str> = resolved
            .applications
            .iter()
            .map(|e| e.app_id.as_str())
            .collect();
        assert_eq!(ids, ["zoxide", "git"]);
    }

    #[test]
    fn a_cycle_is_refused_and_named() {
        let left = profile("left", &["right"], &[]);
        let right = profile("right", &["left"], &[]);
        let source = source(vec![left.clone(), right]);

        let error = resolve(&left, &source).unwrap_err();
        match error {
            CoreError::ProfileCycle(chain) => assert!(chain.contains("left")),
            other => panic!("expected a cycle, got {other:?}"),
        }
    }

    #[test]
    fn a_missing_parent_is_refused_by_name() {
        let office = profile("office", &["base"], &[]);
        let source = source(vec![office.clone()]);

        let error = resolve(&office, &source).unwrap_err();
        match error {
            CoreError::UnknownProfile(name) => assert_eq!(name, "base"),
            other => panic!("expected an unknown profile, got {other:?}"),
        }
    }

    #[test]
    fn a_diamond_does_not_duplicate_an_application() {
        let base = profile("base", &[], &[("vlc", true)]);
        let left = profile("left", &["base"], &[]);
        let right = profile("right", &["base"], &[]);
        let top = profile("top", &["left", "right"], &[]);
        let source = source(vec![base, left, right, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();
        assert_eq!(resolved.applications.len(), 1);
        assert_eq!(resolved.lineage.len(), 4);
    }
}
