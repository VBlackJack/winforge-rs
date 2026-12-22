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
//! the tree and refuses a cycle. When several profiles name the same application, the
//! nearest declaration wins. Distance is the number of `inherits` steps from the resolved
//! profile to the profile that declares it, the shortest when several paths lead there. At
//! equal distance each declaration is taken at the last of its shortest paths, and the two
//! are then compared from the resolved profile down: at the first step where they differ,
//! the one through the parent written lower in `inherits` wins. A branch that merely
//! inherits a shared profile again can be the branch that wins: that profile's opinion is
//! the whole of that branch's opinion, and it is the branch declared last, see
//! `a_later_branch_reaching_the_same_profile_again_undoes_an_override_at_equal_distance`.
//! A file that names the same application, setting or parent twice is refused when it is read,
//! see `catalog::toml_io::parse_profile`. In a value built in code the last entry wins.
//!
//! A profile is also the portable artifact the product is sold on. Put `winforge.exe` and
//! a `profile.toml` in the same folder, hand the folder to somebody, and a double click
//! installs the selection. That is why the file is small, readable, and carries no
//! absolute paths.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ids::{AppId, Priority, ProfileName};
use crate::setting::SettingId;

/// The format of a profile file that this build reads and writes.
///
/// A file that carries no number is format 1, so the number is optional when a person writes a
/// file and stamped when the program does. A number above this one is refused when the file is
/// read, by `catalog::toml_io::parse_profile`.
pub const PROFILE_FORMAT: u32 = 2;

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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Profiles whose entries this one also includes. At equal distance the one written last
    /// wins.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inherits: Vec<ProfileName>,
    /// The applications this profile names itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applications: Vec<ProfileEntry>,
    /// The settings this profile names itself. Declared after `inherits` on purpose: the TOML
    /// writer emits fields in declaration order and refuses a plain value after a table.
    /// `inherits` serialises as an inline array, which is a value, so declaring this above
    /// it fails at write time. Between `inherits` and `applications` both are arrays of
    /// tables and it would serialise; it sits last so that the file reads applications first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<ProfileSetting>,
}

/// One setting in a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSetting {
    /// The setting named.
    pub setting_id: SettingId,
    /// Whether it is ticked when the profile is opened.
    #[serde(default = "default_true")]
    pub selected: bool,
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
    /// Every entry. The nearest declaration wins: distance is the number of `inherits` steps
    /// from the resolved profile to the declaring one, the shortest when several paths lead
    /// there. At equal distance each declaration is taken at the last of its shortest paths,
    /// and the two are compared from the resolved profile down: at the first step where they
    /// differ, the path through the parent written lower in `inherits` wins. See
    /// `a_shared_ancestor_reached_twice_does_not_override_a_nearer_application_unticking` and
    /// `a_later_branch_reaching_the_same_profile_again_undoes_an_override_at_equal_distance`.
    pub applications: Vec<ResolvedEntry>,
    /// The ticked settings, sorted by identifier. They follow the same rule as the
    /// applications: the nearest declaration wins, and at equal distance each declaration is
    /// taken at the last of its shortest paths, the two being compared from the resolved
    /// profile down with the parent written lower in `inherits` winning at the first step
    /// where they differ. See
    /// `a_shared_ancestor_reached_twice_does_not_override_a_nearer_unticking`.
    pub settings: Vec<SettingId>,
    /// The profiles it was built from, each listed once, in the order the walk leaves them: a
    /// profile is appended after all of its parents, so the resolved profile comes last. A
    /// profile can sit before another that is strictly nearer the resolved profile.
    /// Resolution does not read this order.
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
/// The nearest declaration wins. Distance is the number of `inherits` steps from `profile`
/// to the profile that declares it, the shortest when several paths lead there. At equal
/// distance each declaration is taken at the last of its shortest paths, and the two are
/// then compared from `profile` down: at the first step where they differ, the one through
/// the parent written lower in `inherits` wins. A shared ancestor reached down two branches
/// is walked twice and counts at its nearest distance,
/// see `a_shared_ancestor_reached_twice_does_not_override_a_nearer_unticking`. Entries are
/// returned in installation order: by priority, then by identifier so that two runs of the
/// same profile produce the same plan.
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
    let mut entries: BTreeMap<AppId, Distanced<ResolvedEntry>> = BTreeMap::new();
    let mut setting_flags: BTreeMap<SettingId, Distanced<bool>> = BTreeMap::new();
    let mut lineage = Vec::new();
    let mut visiting = Vec::new();
    let mut walk = Walk {
        entries: &mut entries,
        setting_flags: &mut setting_flags,
        lineage: &mut lineage,
        visiting: &mut visiting,
    };
    collect(profile, source, &mut walk)?;
    let settings: Vec<SettingId> = setting_flags
        .into_iter()
        .filter_map(|(id, flag)| flag.value.then_some(id))
        .collect();

    let mut applications: Vec<ResolvedEntry> =
        entries.into_values().map(|entry| entry.value).collect();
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
        settings,
        lineage,
    })
}

/// A collected value and the distance of the declaration that produced it.
struct Distanced<T> {
    value: T,
    /// The number of `inherits` steps between the resolved profile and the declaring one.
    distance: usize,
}

/// Records `value` under `key` unless a strictly nearer declaration is already there. A write
/// at the minimal distance is never blocked, so the final value is the last write made at that
/// distance. The walk visits the paths in `inherits` order, so that last write is the one from
/// the path the rule prefers: the one through the parent written lower in `inherits` at the
/// first step where the paths differ. An earlier write at the same distance is overwritten.
fn record<K: Ord, T>(map: &mut BTreeMap<K, Distanced<T>>, key: K, value: T, distance: usize) {
    let nearer_exists = map
        .get(&key)
        .is_some_and(|recorded| recorded.distance < distance);
    if !nearer_exists {
        map.insert(key, Distanced { value, distance });
    }
}

/// The state [`collect`] accumulates while it walks the inheritance tree.
struct Walk<'a> {
    entries: &'a mut BTreeMap<AppId, Distanced<ResolvedEntry>>,
    setting_flags: &'a mut BTreeMap<SettingId, Distanced<bool>>,
    lineage: &'a mut Vec<ProfileName>,
    visiting: &'a mut Vec<ProfileName>,
}

fn collect(
    profile: &Profile,
    source: &dyn ProfileSource,
    walk: &mut Walk<'_>,
) -> Result<(), CoreError> {
    if walk.visiting.contains(&profile.name) {
        let mut chain: Vec<String> = walk.visiting.iter().map(ToString::to_string).collect();
        chain.push(profile.name.to_string());
        return Err(CoreError::ProfileCycle(chain.join(" -> ")));
    }
    walk.visiting.push(profile.name.clone());

    for parent_name in &profile.inherits {
        let parent = source
            .profile(parent_name)
            .ok_or_else(|| CoreError::UnknownProfile(parent_name.to_string()))?;
        collect(parent, source, walk)?;
    }

    // Without a memo of visited profiles a shared ancestor is walked once per branch, so this
    // check is what keeps it in the lineage once.
    if !walk.lineage.contains(&profile.name) {
        walk.lineage.push(profile.name.clone());
    }

    // `visiting` holds the chain from the root to this profile, so its length minus one is
    // the distance from the root.
    let distance = walk.visiting.len() - 1;

    for entry in &profile.applications {
        let resolved = ResolvedEntry {
            app_id: entry.app_id.clone(),
            selected: entry.selected,
            priority: entry.priority,
            declared_in: profile.name.clone(),
        };
        record(walk.entries, entry.app_id.clone(), resolved, distance);
    }

    for setting in &profile.settings {
        record(
            walk.setting_flags,
            setting.setting_id.clone(),
            setting.selected,
            distance,
        );
    }

    walk.visiting.pop();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{Profile, ProfileEntry, ProfileSetting, resolve};
    use crate::error::CoreError;
    use crate::ids::{AppId, Priority, ProfileName};
    use crate::setting::SettingId;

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
            settings: Vec::new(),
        }
    }

    fn with_settings(mut profile: Profile, settings: &[(&str, bool)]) -> Profile {
        profile.settings = settings
            .iter()
            .map(|(id, selected)| ProfileSetting {
                setting_id: SettingId::new(*id).unwrap(),
                selected: *selected,
            })
            .collect();
        profile
    }

    fn setting_ids(resolved: &super::ResolvedProfile) -> Vec<&str> {
        resolved.settings.iter().map(SettingId::as_str).collect()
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

    #[test]
    fn a_child_adds_a_setting_its_parent_does_not_name() {
        let base = with_settings(profile("base", &[], &[]), &[("show-file-extensions", true)]);
        let child = with_settings(profile("child", &["base"], &[]), &[("dark-mode", true)]);
        let source = source(vec![base, child.clone()]);

        let resolved = resolve(&child, &source).unwrap();
        assert_eq!(
            setting_ids(&resolved),
            ["dark-mode", "show-file-extensions"]
        );
    }

    #[test]
    fn a_child_unticks_a_setting_its_parent_ticks() {
        let base = with_settings(
            profile("base", &[], &[]),
            &[("dark-mode", true), ("show-file-extensions", true)],
        );
        let child = with_settings(profile("child", &["base"], &[]), &[("dark-mode", false)]);
        let source = source(vec![base, child.clone()]);

        let resolved = resolve(&child, &source).unwrap();
        assert_eq!(setting_ids(&resolved), ["show-file-extensions"]);
    }

    #[test]
    fn a_diamond_does_not_duplicate_a_setting() {
        let base = with_settings(profile("base", &[], &[]), &[("dark-mode", true)]);
        let left = profile("left", &["base"], &[]);
        let right = profile("right", &["base"], &[]);
        let top = profile("top", &["left", "right"], &[]);
        let source = source(vec![base, left, right, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();
        assert_eq!(setting_ids(&resolved), ["dark-mode"]);
    }

    /// The diamond `top -> [left, right] -> base`, where `base` ticks an entry and `left`
    /// is the caller's own declaration over it: it unticks the entry in most callers, and
    /// ticks it with another priority in the priority test.
    fn unticked_in_left_diamond(
        base: Profile,
        left: Profile,
    ) -> (Profile, BTreeMap<ProfileName, Profile>) {
        let right = profile("right", &["base"], &[]);
        let top = profile("top", &["left", "right"], &[]);
        let source = source(vec![base, left, right, top.clone()]);
        (top, source)
    }

    #[test]
    fn a_shared_ancestor_reached_twice_does_not_override_a_nearer_unticking() {
        let base = with_settings(
            profile("base", &[], &[]),
            &[("dark-mode", true), ("show-file-extensions", true)],
        );
        let left = with_settings(profile("left", &["base"], &[]), &[("dark-mode", false)]);
        let (top, source) = unticked_in_left_diamond(base, left);

        let resolved = resolve(&top, &source).unwrap();

        // `left` is nearer to `top` than `base` is, so its unticking wins even though `base`
        // is walked a second time through `right`. The undisputed setting proves settings
        // are collected at all.
        assert_eq!(setting_ids(&resolved), ["show-file-extensions"]);
    }

    #[test]
    fn a_shared_ancestor_reached_twice_does_not_override_a_nearer_application_unticking() {
        let base = profile("base", &[], &[("vlc", true)]);
        let left = profile("left", &["base"], &[("vlc", false)]);
        let (top, source) = unticked_in_left_diamond(base, left);

        let resolved = resolve(&top, &source).unwrap();

        // `left` is nearer to `top` than `base` is, so its unticking wins even though `base`
        // is walked a second time through `right`.
        let entry = &resolved.applications[0];
        assert!(!entry.selected);
        assert_eq!(entry.declared_in.as_str(), "left");
    }

    #[test]
    fn a_nearer_declaration_wins_over_a_further_one_in_another_branch() {
        // top -> [a, b], b -> c. `a` is at distance 1 and `c` at distance 2, and `c` is
        // walked after `a`.
        let a = profile("a", &[], &[("vlc", false)]);
        let c = profile("c", &[], &[("vlc", true)]);
        let b = profile("b", &["c"], &[]);
        let top = profile("top", &["a", "b"], &[]);
        let source = source(vec![a, b, c, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert!(!entry.selected);
        assert_eq!(entry.declared_in.as_str(), "a");
    }

    #[test]
    fn at_equal_distance_the_sibling_declared_later_in_inherits_wins() {
        let first = profile("first", &[], &[("vlc", true)]);
        let second = profile("second", &[], &[("vlc", false)]);
        let top = profile("top", &["first", "second"], &[]);
        let source = source(vec![first, second, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert!(!entry.selected);
        assert_eq!(entry.declared_in.as_str(), "second");
    }

    #[test]
    fn a_later_branch_reaching_the_same_profile_again_undoes_an_override_at_equal_distance() {
        // This is the rule working. `shared` ticks vlc, `x` unticks it, `a -> [shared, x]`,
        // `b -> [shared]`, `top -> [a, b]`. On its own `a` resolves to unticked, since `x` is
        // the parent written lower in `a`. Under `top`, `shared` has two shortest paths, both
        // of length 2, through `a` and through `b`, and it is taken at the last of them, the
        // one through `b`. That path is compared with the only path to `x`, through `a`: they
        // differ at the first step, and `b` is the later parent. The whole of `b`'s opinion
        // about vlc is `shared`'s, so the ticked answer wins.
        let shared = profile("shared", &[], &[("vlc", true)]);
        let x = profile("x", &[], &[("vlc", false)]);
        let a = profile("a", &["shared", "x"], &[]);
        let b = profile("b", &["shared"], &[]);
        let top = profile("top", &["a", "b"], &[]);
        let source = source(vec![shared, x, a.clone(), b, top.clone()]);

        let alone = resolve(&a, &source).unwrap();
        assert!(!alone.applications[0].selected);
        assert_eq!(alone.applications[0].declared_in.as_str(), "x");

        let resolved = resolve(&top, &source).unwrap();
        let entry = &resolved.applications[0];
        assert!(entry.selected);
        assert_eq!(entry.declared_in.as_str(), "shared");
    }

    #[test]
    fn a_shared_ancestor_counts_at_its_nearest_distance_not_its_first_walked() {
        // top -> [a, b], a -> mid -> deep -> base, b -> base. `base` is at distance 2 by `b`
        // and 4 by `a`, and `deep` at distance 3 must lose to it. A memo of visited profiles
        // would record `base` at distance 4 and let `deep` win.
        let base = profile("base", &[], &[("vlc", true)]);
        let deep = profile("deep", &["base"], &[("vlc", false)]);
        let mid = profile("mid", &["deep"], &[]);
        let a = profile("a", &["mid"], &[]);
        let b = profile("b", &["base"], &[]);
        let top = profile("top", &["a", "b"], &[]);
        let source = source(vec![base, deep, mid, a, b, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert!(entry.selected);
        assert_eq!(entry.declared_in.as_str(), "base");
    }

    #[test]
    fn both_parents_agreeing_is_not_overturned_by_the_order_they_are_reached() {
        // `u` ticks vlc, `v` unticks it, `a -> [v]`, `b -> [u, v]`, `top -> [a, b]`. Both
        // parents resolve to unticked on their own, `a` through `v` and `b` because `v` is
        // written after `u`. The answer under `top` stays unticked, so a rule keyed on which
        // branch reached a profile first would invent a third answer here.
        let ticker = profile("u", &[], &[("vlc", true)]);
        let unticker = profile("v", &[], &[("vlc", false)]);
        let single_branch = profile("a", &["v"], &[]);
        let double_branch = profile("b", &["u", "v"], &[]);
        let top = profile("top", &["a", "b"], &[]);
        let source = source(vec![
            ticker,
            unticker,
            single_branch,
            double_branch,
            top.clone(),
        ]);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert!(!entry.selected);
        assert_eq!(entry.declared_in.as_str(), "v");
    }

    #[test]
    fn an_intermediate_declaration_loses_to_a_later_branch_at_equal_distance() {
        // `s` ticks vlc and `y -> [s]` unticks it, `top -> [a, b]`, `a -> x -> y -> s` and
        // `b -> z -> s`. The walk makes three writes:
        //   1. `s` at distance 4 through `a`, ticked.
        //   2. `y` at distance 3, unticked: nothing strictly nearer is recorded, so it passes.
        //   3. `s` at distance 3 through `b`, ticked: a tie in distance with `y`, written
        //      last, so it wins.
        // This catches an implementation that keeps the first write at equal distance: it
        // would leave `y` unticked and fail here.
        let target = profile("s", &[], &[("vlc", true)]);
        let overrider = profile("y", &["s"], &[("vlc", false)]);
        let long_link = profile("x", &["y"], &[]);
        let long_branch = profile("a", &["x"], &[]);
        let middle_link = profile("z", &["s"], &[]);
        let middle_branch = profile("b", &["z"], &[]);
        let top = profile("top", &["a", "b"], &[]);
        let source = source(vec![
            target,
            overrider,
            long_link,
            long_branch,
            middle_link,
            middle_branch,
            top.clone(),
        ]);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert!(entry.selected);
        assert_eq!(entry.declared_in.as_str(), "s");
    }

    #[test]
    fn a_nearer_declaration_wins_whichever_order_the_branches_are_written_in() {
        // `near` unticks vlc at distance 1, and `far` reaches a ticking `far-parent` at
        // distance 2. The distance decides, so permuting `inherits` changes nothing when the
        // declarations are at different distances.
        let near = profile("near", &[], &[("vlc", false)]);
        let far_parent = profile("far-parent", &[], &[("vlc", true)]);
        let far = profile("far", &["far-parent"], &[]);
        let first = profile("first", &["near", "far"], &[]);
        let second = profile("second", &["far", "near"], &[]);
        let source = source(vec![near, far_parent, far, first.clone(), second.clone()]);

        for resolved in [
            resolve(&first, &source).unwrap(),
            resolve(&second, &source).unwrap(),
        ] {
            let entry = &resolved.applications[0];
            assert!(!entry.selected);
            assert_eq!(entry.declared_in.as_str(), "near");
        }
    }

    #[test]
    fn a_diamond_lists_each_profile_once_furthest_first() {
        // "Furthest first" holds for this diamond only. In general the order is the one in
        // which the walk leaves each profile, see the `lineage` field.
        let base = profile("base", &[], &[]);
        let left = profile("left", &["base"], &[]);
        let right = profile("right", &["base"], &[]);
        let top = profile("top", &["left", "right"], &[]);
        let source = source(vec![base, left, right, top.clone()]);

        let resolved = resolve(&top, &source).unwrap();

        let lineage: Vec<String> = resolved.lineage.iter().map(ToString::to_string).collect();
        assert_eq!(lineage, ["base", "left", "right", "top"]);
    }

    #[test]
    fn a_cycle_reached_through_an_already_collected_profile_is_refused() {
        // top -> [clean, loopy], loopy -> mid -> loopy. `clean` has no parent and is fully
        // collected, with its entry recorded, before the second branch is entered. The loop
        // then lies entirely inside that second branch.
        let clean = profile("clean", &[], &[("vlc", true)]);
        let loopy = profile("loopy", &["mid"], &[]);
        let mid = profile("mid", &["loopy"], &[]);
        let top = profile("top", &["clean", "loopy"], &[]);
        let source = source(vec![clean, loopy, mid, top.clone()]);

        match resolve(&top, &source).unwrap_err() {
            CoreError::ProfileCycle(chain) => {
                assert!(chain.contains("loopy") && chain.contains("mid"));
                assert!(!chain.contains("clean"));
            }
            other => panic!("expected a cycle, got {other:?}"),
        }
    }

    #[test]
    fn the_winning_declaration_decides_the_priority_too() {
        let mut base = profile("base", &[], &[("vlc", true)]);
        base.applications[0].priority = Some(Priority::new(9).unwrap());
        let mut left = profile("left", &["base"], &[("vlc", true)]);
        left.applications[0].priority = Some(Priority::new(2).unwrap());
        let (top, source) = unticked_in_left_diamond(base, left);

        let resolved = resolve(&top, &source).unwrap();

        let entry = &resolved.applications[0];
        assert_eq!(entry.declared_in.as_str(), "left");
        assert_eq!(entry.priority, Some(Priority::new(2).unwrap()));
    }

    #[test]
    fn settings_come_out_sorted_by_identifier() {
        let mine = with_settings(
            profile("mine", &[], &[]),
            &[("zebra", true), ("alpha", true), ("middle", true)],
        );
        let source = source(vec![mine.clone()]);

        let resolved = resolve(&mine, &source).unwrap();
        assert_eq!(setting_ids(&resolved), ["alpha", "middle", "zebra"]);
    }

    #[test]
    fn a_setting_flagged_unselected_in_a_file_is_not_ticked() {
        let mine = with_settings(
            profile("mine", &[], &[]),
            &[("kept", true), ("dropped", false)],
        );
        let source = source(vec![mine.clone()]);

        let resolved = resolve(&mine, &source).unwrap();
        assert_eq!(setting_ids(&resolved), ["kept"]);
    }

    #[test]
    fn a_profile_naming_a_setting_is_written_with_format_two_and_read_back() {
        let mut mine = with_settings(
            profile("mine", &[], &[("firefox", true)]),
            &[("dark-mode", true), ("dropped", false)],
        );
        mine.format = Some(super::PROFILE_FORMAT);
        let text = crate::catalog::toml_io::profile_to_toml(&mine).unwrap();
        assert!(text.contains("format = 2"), "{text}");

        let back = crate::catalog::toml_io::parse_profile(&text, std::path::Path::new("mine.toml"))
            .unwrap();
        assert_eq!(back, mine);
    }
}
