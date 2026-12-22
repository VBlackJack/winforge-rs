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

//! The inventory on Windows.

use winforge_core::detection::{
    DetectionFailure, DetectionObstacle, DetectionOutcome, DetectionRule, Hive, InstallScope,
    InstalledPackage, Inventory, RegistryView,
};

use crate::error::DetectError;
use crate::files::{EnvironmentRoots, FileVersionReader, RootResolver, evaluate_candidates};
use crate::package_manager::WindowsPackageSource;
use crate::packages::{PackageLists, PackageSource};
use crate::registry::{self, Bitness};
use crate::uninstall::build_package;
use crate::upgrade_codes::{Family, LoneProducts, give_upgrade_codes};
use crate::version_resource::ResourceVersion;
use winsafe::{HKEY, SysResult, co, guard::RegCloseKeyGuard};

const UNINSTALL_KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

/// Where Windows Installer lists its product families. The key exists in the 64-bit view only.
const UPGRADE_CODES_KEY: &str =
    "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer\\UpgradeCodes";

/// The places the uninstall registry is read from. The per-user hive has one view only, so
/// it is reported as the 64-bit one.
const UNINSTALL_ROOTS: [(Hive, Bitness, InstallScope, RegistryView); 3] = [
    (
        Hive::LocalMachine,
        Bitness::Bits64,
        InstallScope::Machine,
        RegistryView::Bits64,
    ),
    (
        Hive::LocalMachine,
        Bitness::Bits32,
        InstallScope::Machine,
        RegistryView::Bits32,
    ),
    (
        Hive::CurrentUser,
        Bitness::Bits64,
        InstallScope::User,
        RegistryView::Bits64,
    ),
];

/// Reads the registry and the file system of this computer.
pub struct WindowsInventory {
    roots: Box<dyn RootResolver>,
    versions: Box<dyn FileVersionReader>,
    packages: PackageLists,
}

impl WindowsInventory {
    /// An inventory that resolves known folders from the environment and reads the version
    /// of a file from its `VS_VERSIONINFO` resource.
    #[must_use]
    pub fn new() -> Self {
        Self {
            roots: Box::new(EnvironmentRoots::new()),
            versions: Box::new(ResourceVersion),
            packages: PackageLists::new(WindowsPackageSource),
        }
    }

    /// Replaces how a [`winforge_core::detection::PathRoot`] becomes a folder. This is the
    /// seam file detection is tested through, and it leaves the public API unchanged.
    #[must_use]
    pub fn with_root_resolver(mut self, roots: impl RootResolver + 'static) -> Self {
        self.roots = Box::new(roots);
        self
    }

    /// Plugs in a reader for the version of a file found by a candidate.
    #[must_use]
    pub fn with_file_version_reader(mut self, versions: impl FileVersionReader + 'static) -> Self {
        self.versions = Box::new(versions);
        self
    }

    /// Replaces where the registered Store packages are read from. This is the seam Store
    /// package detection is tested through. Both lists are read on every evaluation; only a refused provisioned list is remembered.
    #[must_use]
    pub fn with_package_source(mut self, source: impl PackageSource + 'static) -> Self {
        self.packages = PackageLists::new(source);
        self
    }
}

impl Default for WindowsInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory for WindowsInventory {
    type Error = DetectError;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, DetectError> {
        Ok(match rule {
            DetectionRule::Registry { path, version_key } => {
                registry::evaluate(path, version_key.as_deref())
            }
            DetectionRule::File { candidates } => {
                evaluate_candidates(candidates, self.roots.as_ref(), self.versions.as_ref())
            }
            DetectionRule::Command { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::Command,
            },
            // The field is called family_name and holds the package name (see the rule).
            DetectionRule::StoreApp { family_name } => self.packages.evaluate(family_name),
            DetectionRule::WindowsFeature { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::WindowsFeature,
            },
            DetectionRule::Unknown => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::Unknown,
            },
        })
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, DetectError> {
        let mut packages = Vec::new();
        let mut failures = Vec::new();
        let mut readable = false;
        for (hive, bitness, scope, view) in UNINSTALL_ROOTS {
            match registry::open(hive, UNINSTALL_KEY, bitness) {
                Ok(Some(parent)) => {
                    readable = true;
                    let walked = read_children(
                        &parent,
                        (hive, UNINSTALL_KEY, bitness),
                        (scope, view),
                        &mut packages,
                    );
                    // The listing reports its own errors and retries, so a shortfall here is no
                    // longer evidence of a lost tail: the count is taken after the walk, and a
                    // key added in between is harmless. Deliberately kept as a cross-check
                    // (decided 2026-12-05), no longer pending any decision. Never a refusal or a
                    // failure.
                    if let Some(expected) = subkey_count(hive, UNINSTALL_KEY, bitness)
                        && expected > walked
                    {
                        log::warn!(
                            "the uninstall registry ({scope:?}, {view:?}) walked {walked} of \
                             {expected} subkeys; another writer added a key after the walk"
                        );
                    }
                }
                Ok(None) => readable = true,
                Err(error) => {
                    log::warn!("cannot read the uninstall registry: {error}");
                    failures.push(error.to_string());
                }
            }
        }
        if readable {
            give_upgrade_codes(&mut packages, &lone_products());
            Ok(packages)
        } else {
            Err(DetectError::NoUninstallRegistry {
                details: failures.join("; "),
            })
        }
    }

    fn failure(error: &DetectError) -> DetectionFailure {
        DetectionFailure::from(error)
    }
}

/// The products that are alone in their family on this computer. When the families cannot all
/// be listed it is nobody: a product missed could be the second one of a family.
fn lone_products() -> LoneProducts {
    match read_families(Hive::LocalMachine, UPGRADE_CODES_KEY, Bitness::Bits64) {
        Ok(families) => LoneProducts::from_families(&families),
        Err(error) => {
            log::warn!("cannot read the product families: {error}; no upgrade code is given");
            LoneProducts::default()
        }
    }
}

/// Reads the families listed under the key at `path`: one per subkey, its products being the
/// names of the values of that subkey.
fn read_families(hive: Hive, path: &str, bitness: Bitness) -> Result<Vec<Family>, co::ERROR> {
    families_from(collect_subkey_names(hive, path, bitness), |family| {
        collect_value_names(hive, &format!("{path}\\{family}"), bitness)
    })
}

/// Turns the listing of the families into families, `products_of` listing the values of one of
/// them. Any error, in the listing or for one family, is the whole answer: a partial one could
/// show a product as alone when it is not.
fn families_from(
    listing: SubkeyNames,
    mut products_of: impl FnMut(&str) -> Result<Vec<String>, co::ERROR>,
) -> Result<Vec<Family>, co::ERROR> {
    listing
        .complete()?
        .into_iter()
        .map(|packed_upgrade_code| {
            Ok(Family {
                packed_product_codes: products_of(&packed_upgrade_code)?,
                packed_upgrade_code,
            })
        })
        .collect()
}

/// Walks the subkeys of `parent`, pushes the packages it can build, and returns the number of
/// subkey names collected. That is names walked, not packages pushed: `build_package` filters
/// some entries out, so only the first number can be compared with a subkey count. The names
/// come from `collect_subkey_names` for the `(hive, path, bitness)` location of `parent`, and
/// an error that cut the listing short is logged, never propagated.
fn read_children(
    parent: &windows_registry::Key,
    (hive, path, bitness): (Hive, &str, Bitness),
    (scope, view): (InstallScope, RegistryView),
    packages: &mut Vec<InstalledPackage>,
) -> u32 {
    let listing = collect_subkey_names(hive, path, bitness);
    if let Some(error) = listing.error {
        log::warn!(
            "the uninstall registry listing ({scope:?}, {view:?}) ended in an error after {} \
             names: {error}",
            listing.names.len()
        );
    }
    let mut walked = 0_u32;
    for name in listing.names {
        walked = walked.saturating_add(1);
        match parent.open(&name) {
            Ok(child) => {
                let entry = registry::read_entry(&child);
                if let Some(package) = build_package(&name, entry, scope, view) {
                    packages.push(package);
                }
            }
            Err(error) => log::warn!("skipping the uninstall entry {name}: {error}"),
        }
    }
    walked
}

/// How many times the whole listing of a key is attempted before its error is reported.
const LISTING_ATTEMPTS: u32 = 3;

/// The subkey names of a key (or its value names, listed the same way), and the error that cut
/// the listing short, if any.
struct SubkeyNames {
    /// The names collected, all of them when `error` is `None`.
    names: Vec<String>,
    /// The error of the last attempt, `None` when the listing ran to its end.
    error: Option<co::ERROR>,
}

impl SubkeyNames {
    /// All the names, or the error that cut the listing short: for a reader that would draw a
    /// wrong conclusion from a part of them.
    fn complete(self) -> Result<Vec<String>, co::ERROR> {
        match self.error {
            Some(error) => Err(error),
            None => Ok(self.names),
        }
    }
}

/// Lists the subkey names of the key at `path`, walking again from scratch (at most
/// `LISTING_ATTEMPTS` times, without waiting) when a walk ends in an error. The iterator sizes
/// its name buffer once, from the longest name at the start of the walk, so a subkey created
/// during the sweep with a longer name fails that walk and a fresh one can succeed. Only names
/// are collected here: nothing is opened or pushed, so a retry cannot duplicate anything.
fn collect_subkey_names(hive: Hive, path: &str, bitness: Bitness) -> SubkeyNames {
    let key = match open_for_listing(hive, path, bitness) {
        Ok(key) => key,
        Err(error) => {
            return SubkeyNames {
                names: Vec::new(),
                error: Some(error),
            };
        }
    };
    retry_listing(LISTING_ATTEMPTS, || walk_subkey_names(&key))
}

/// The value names of the key at `path`, retried like the subkey names. An error anywhere gives
/// no names at all.
fn collect_value_names(hive: Hive, path: &str, bitness: Bitness) -> Result<Vec<String>, co::ERROR> {
    let key = open_for_listing(hive, path, bitness)?;
    retry_listing(LISTING_ATTEMPTS, || walk_value_names(&key)).complete()
}

/// Opens the key at `path` to list what is in it.
///
/// The access mask needs `QUERY_VALUE` as well as `ENUMERATE_SUB_KEYS`, because the iterators
/// size their buffer with `RegQueryInfoKey`. `ENUMERATE_SUB_KEYS` alone gives
/// `ERROR_ACCESS_DENIED` on a machine root.
fn open_for_listing(hive: Hive, path: &str, bitness: Bitness) -> SysResult<RegCloseKeyGuard> {
    let root = match hive {
        Hive::LocalMachine => HKEY::LOCAL_MACHINE,
        Hive::CurrentUser => HKEY::CURRENT_USER,
        Hive::ClassesRoot => HKEY::CLASSES_ROOT,
    };
    let view = match bitness {
        Bitness::Bits64 => co::KEY::WOW64_64KEY,
        Bitness::Bits32 => co::KEY::WOW64_32KEY,
    };
    root.RegOpenKeyEx(
        Some(path),
        co::REG_OPTION::NoValue,
        co::KEY::QUERY_VALUE | co::KEY::ENUMERATE_SUB_KEYS | view,
    )
}

/// Calls `walk` again, up to `attempts` times in total and without waiting, for as long as the
/// last call ended in an error, and returns the last result.
///
/// A winsafe walk ends by index exhaustion, never by an error code, so an error item is a real
/// failure. A subkey deleted mid-walk shrinks the real count below the frozen one and yields
/// `ERROR_NO_MORE_ITEMS`, which looks like any other failure. The retry is what makes a
/// concurrent deletion harmless, so the warning can mean a deletion as well as a truncation.
fn retry_listing(attempts: u32, mut walk: impl FnMut() -> SubkeyNames) -> SubkeyNames {
    let mut listing = walk();
    for _ in 1..attempts {
        if listing.error.is_none() {
            break;
        }
        listing = walk();
    }
    listing
}

/// One walk over the subkey names of an open key, stopping at the first error.
fn walk_subkey_names(key: &HKEY) -> SubkeyNames {
    match key.RegEnumKeyEx() {
        Ok(walk) => consume_names(walk),
        Err(error) => SubkeyNames {
            names: Vec::new(),
            error: Some(error),
        },
    }
}

/// One walk over the value names of an open key, stopping at the first error.
fn walk_value_names(key: &HKEY) -> SubkeyNames {
    match key.RegEnumValue() {
        Ok(walk) => consume_names(walk.map(|item| item.map(|(name, _)| name))),
        Err(error) => SubkeyNames {
            names: Vec::new(),
            error: Some(error),
        },
    }
}

/// Collects names from `items` until the first error, which is kept with the names that came
/// before it.
fn consume_names(items: impl Iterator<Item = Result<String, co::ERROR>>) -> SubkeyNames {
    let mut names = Vec::new();
    for item in items {
        match item {
            Ok(name) => names.push(name),
            Err(error) => {
                return SubkeyNames {
                    names,
                    error: Some(error),
                };
            }
        }
    }
    SubkeyNames { names, error: None }
}

/// Asks Windows how many subkeys the key at `path` has. A diagnostic aid: any failure to
/// open or query the key is a quiet `None`, never an error for the caller.
fn subkey_count(hive: Hive, path: &str, bitness: Bitness) -> Option<u32> {
    let key = open_for_listing(hive, path, bitness).ok()?;
    let mut count = 0_u32;
    key.RegQueryInfoKey(
        None,
        Some(&mut count),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    )
    .ok()?;
    Some(count)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use tempfile::TempDir;
    use windows_registry::CURRENT_USER;
    use winforge_core::Version;
    use winforge_core::detection::{
        FileCandidate, HiveScope, PathRoot, RegistryPath, UninstallMethod,
    };

    use super::*;

    #[test]
    fn every_uninstall_root_is_unique_and_its_labels_agree_with_what_it_opens() {
        // `find_registration` in the engine tells roots apart by this pair alone.
        for (index, left) in UNINSTALL_ROOTS.iter().enumerate() {
            for right in &UNINSTALL_ROOTS[index + 1..] {
                assert!(left.2 != right.2 || left.3 != right.3);
            }
        }
        // Uniqueness does not imply agreement: a row that opens one view but is labelled with
        // the other would leave the real view unread and report the opened one twice.
        for (hive, bitness, scope, view) in UNINSTALL_ROOTS {
            let view_opened = match bitness {
                Bitness::Bits64 => RegistryView::Bits64,
                Bitness::Bits32 => RegistryView::Bits32,
            };
            assert_eq!(
                view, view_opened,
                "({hive:?}, {bitness:?}) is labelled {view:?} but opens {view_opened:?}"
            );
            let scope_of_hive = match hive {
                Hive::LocalMachine => InstallScope::Machine,
                Hive::CurrentUser => InstallScope::User,
                Hive::ClassesRoot => {
                    panic!("HKCR is not an install scope, so it is never an uninstall root")
                }
            };
            assert_eq!(
                scope, scope_of_hive,
                "({hive:?}, {bitness:?}) reports {scope:?} but {hive:?} is {scope_of_hive:?}"
            );
        }
    }

    /// A throwaway key under HKCU, deleted on drop even when the assertion fails.
    struct TestKey {
        path: String,
    }

    impl TestKey {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let path = format!(
                "Software\\winforge-rs-test-{label}-{}-{nanos}",
                std::process::id()
            );
            CURRENT_USER.create(&path).unwrap();
            Self { path }
        }

        fn key(&self) -> windows_registry::Key {
            CURRENT_USER
                .options()
                .read()
                .write()
                .open(&self.path)
                .unwrap()
        }

        fn rule(&self, version_key: Option<&str>) -> DetectionRule {
            DetectionRule::Registry {
                path: RegistryPath {
                    hive: HiveScope::CurrentUser,
                    path: self.path.clone(),
                    view: RegistryView::Both,
                },
                version_key: version_key.map(str::to_owned),
            }
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.path);
        }
    }

    /// Creates `count` children under the test key, each with a display name.
    fn add_named_children(test: &TestKey, count: u32) {
        for index in 0..count {
            let child = CURRENT_USER
                .create(format!("{}\\child-{index}", test.path))
                .unwrap();
            child
                .set_string("DisplayName", format!("Child {index}"))
                .unwrap();
        }
    }

    #[test]
    fn read_children_returns_the_number_of_names_it_walked() {
        let test = TestKey::new("walked");
        add_named_children(&test, 3);
        let mut packages = Vec::new();
        let walked = read_children(
            &test.key(),
            (Hive::CurrentUser, &test.path, Bitness::Bits64),
            (InstallScope::User, RegistryView::Bits64),
            &mut packages,
        );
        assert_eq!(walked, 3);
        assert_eq!(packages.len(), 3);
    }

    #[test]
    fn the_walked_count_includes_entries_that_build_package_filters_out() {
        let test = TestKey::new("filtered");
        add_named_children(&test, 2);
        // No DisplayName: filtered out by `build_package`, but still a name that was walked.
        CURRENT_USER
            .create(format!("{}\\nameless", test.path))
            .unwrap();
        let hidden = CURRENT_USER
            .create(format!("{}\\hidden", test.path))
            .unwrap();
        hidden.set_string("DisplayName", "Hidden").unwrap();
        hidden.set_u32("SystemComponent", 1).unwrap();
        let mut packages = Vec::new();
        let walked = read_children(
            &test.key(),
            (Hive::CurrentUser, &test.path, Bitness::Bits64),
            (InstallScope::User, RegistryView::Bits64),
            &mut packages,
        );
        assert_eq!(walked, 4);
        assert_eq!(packages.len(), 2);
    }

    #[test]
    fn a_child_that_says_it_is_an_update_is_walked_and_never_returned() {
        let test = TestKey::new("updates");
        // Written under the names Windows uses, so that a name misspelt by the reader shows.
        for (name, value, data) in [
            ("parent", "ParentKeyName", "OperatingSystem"),
            ("release", "ReleaseType", "Security Update"),
            ("blank-parent", "ParentKeyName", ""),
        ] {
            let child = CURRENT_USER
                .create(format!("{}\\{name}", test.path))
                .unwrap();
            child.set_string("DisplayName", name).unwrap();
            child.set_string(value, data).unwrap();
        }
        let mut packages = Vec::new();
        let walked = read_children(
            &test.key(),
            (Hive::CurrentUser, &test.path, Bitness::Bits64),
            (InstallScope::User, RegistryView::Bits64),
            &mut packages,
        );
        assert_eq!(walked, 3);
        let keys: Vec<&str> = packages
            .iter()
            .map(|package| package.key.as_str())
            .collect();
        assert_eq!(keys, ["blank-parent"]);
    }

    #[test]
    fn the_subkey_count_helper_agrees_with_the_children_created() {
        let test = TestKey::new("count");
        assert_eq!(
            subkey_count(Hive::CurrentUser, &test.path, Bitness::Bits64),
            Some(0)
        );
        add_named_children(&test, 5);
        assert_eq!(
            subkey_count(Hive::CurrentUser, &test.path, Bitness::Bits64),
            Some(5)
        );
    }

    #[test]
    fn the_subkey_count_of_a_missing_key_is_nothing() {
        let test = TestKey::new("countgone");
        let path = test.path.clone();
        drop(test);
        assert_eq!(
            subkey_count(Hive::CurrentUser, &path, Bitness::Bits64),
            None
        );
    }

    #[test]
    fn the_collector_returns_the_names_of_the_children_without_an_error() {
        let test = TestKey::new("collect");
        add_named_children(&test, 3);
        let listing = collect_subkey_names(Hive::CurrentUser, &test.path, Bitness::Bits64);
        let mut names = listing.names;
        names.sort();
        assert_eq!(names, ["child-0", "child-1", "child-2"]);
        assert!(listing.error.is_none());
    }

    #[test]
    fn a_long_subkey_name_survives_the_walk_whole() {
        let test = TestKey::new("longname");
        let long = "n".repeat(200);
        CURRENT_USER
            .create(format!("{}\\{long}", test.path))
            .unwrap();
        add_named_children(&test, 2);
        let listing = collect_subkey_names(Hive::CurrentUser, &test.path, Bitness::Bits64);
        assert!(listing.error.is_none());
        assert_eq!(listing.names.len(), 3);
        assert!(listing.names.contains(&long));
    }

    #[test]
    fn the_collector_on_a_missing_key_returns_no_names() {
        let test = TestKey::new("collectgone");
        let path = test.path.clone();
        drop(test);
        let listing = collect_subkey_names(Hive::CurrentUser, &path, Bitness::Bits64);
        assert!(listing.names.is_empty());
        assert!(listing.error.is_some());
    }

    #[test]
    fn the_collector_sees_as_many_names_as_the_subkey_count_on_every_production_root() {
        // A fresh account, such as a CI runner, has no per-user Uninstall key, and production
        // treats a missing root as readable and empty. A root with no count must therefore be
        // shown absent by an independent open, and the collector must agree.
        let mut compared = 0_u32;
        for (hive, bitness, scope, view) in UNINSTALL_ROOTS {
            let listing = collect_subkey_names(hive, UNINSTALL_KEY, bitness);
            let Some(expected) = subkey_count(hive, UNINSTALL_KEY, bitness) else {
                let root = match hive {
                    Hive::LocalMachine => HKEY::LOCAL_MACHINE,
                    Hive::CurrentUser => HKEY::CURRENT_USER,
                    Hive::ClassesRoot => HKEY::CLASSES_ROOT,
                };
                let view_flag = match bitness {
                    Bitness::Bits64 => co::KEY::WOW64_64KEY,
                    Bitness::Bits32 => co::KEY::WOW64_32KEY,
                };
                let opened = root.RegOpenKeyEx(
                    Some(UNINSTALL_KEY),
                    co::REG_OPTION::NoValue,
                    co::KEY::QUERY_VALUE | co::KEY::ENUMERATE_SUB_KEYS | view_flag,
                );
                assert_eq!(
                    opened.err(),
                    Some(co::ERROR::FILE_NOT_FOUND),
                    "({scope:?}, {view:?}) has no count but is not absent"
                );
                assert!(
                    listing.names.is_empty(),
                    "({scope:?}, {view:?}) is absent but listed names"
                );
                assert_eq!(
                    listing.error,
                    Some(co::ERROR::FILE_NOT_FOUND),
                    "({scope:?}, {view:?}) is absent but the collector disagrees"
                );
                eprintln!("({scope:?}, {view:?}): absent");
                continue;
            };
            compared += 1;
            assert!(
                listing.error.is_none(),
                "({scope:?}, {view:?}) ended in {:?}",
                listing.error
            );
            assert_eq!(
                u32::try_from(listing.names.len()).unwrap(),
                expected,
                "({scope:?}, {view:?}) counts differ"
            );
            eprintln!("({scope:?}, {view:?}): {} names", listing.names.len());
        }
        // HKLM 64-bit always exists, so the test cannot pass by finding every root absent.
        assert!(compared > 0, "no production root was compared by count");
    }

    #[test]
    fn the_collector_on_a_deleted_key_reports_file_not_found() {
        let test = TestKey::new("collectnotfound");
        let path = test.path.clone();
        drop(test);
        let listing = collect_subkey_names(Hive::CurrentUser, &path, Bitness::Bits64);
        assert!(listing.names.is_empty());
        assert_eq!(listing.error, Some(co::ERROR::FILE_NOT_FOUND));
        assert_eq!(
            subkey_count(Hive::CurrentUser, &path, Bitness::Bits64),
            None
        );
    }

    fn named(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_walk_that_ends_in_an_error_keeps_the_names_before_it() {
        let items = vec![
            Ok("a".to_owned()),
            Ok("b".to_owned()),
            Err(co::ERROR::NO_MORE_ITEMS),
        ];
        let listing = consume_names(items.into_iter());
        assert_eq!(listing.names, named(&["a", "b"]));
        assert_eq!(listing.error, Some(co::ERROR::NO_MORE_ITEMS));
    }

    #[test]
    fn a_walk_without_an_error_reports_none() {
        let items = vec![Ok("a".to_owned()), Ok("b".to_owned())];
        let listing = consume_names(items.into_iter());
        assert_eq!(listing.names, named(&["a", "b"]));
        assert!(listing.error.is_none());
    }

    #[test]
    fn a_listing_is_complete_only_without_an_error() {
        let cut_short = SubkeyNames {
            names: named(&["a"]),
            error: Some(co::ERROR::MORE_DATA),
        };
        assert_eq!(cut_short.complete(), Err(co::ERROR::MORE_DATA));
        let whole = SubkeyNames {
            names: named(&["a", "b"]),
            error: None,
        };
        assert_eq!(whole.complete(), Ok(named(&["a", "b"])));
    }

    #[test]
    fn a_walk_that_fails_once_is_retried_and_the_second_attempt_is_returned() {
        let mut calls = 0_u32;
        let listing = retry_listing(LISTING_ATTEMPTS, || {
            calls += 1;
            if calls == 1 {
                SubkeyNames {
                    names: named(&["partial"]),
                    error: Some(co::ERROR::MORE_DATA),
                }
            } else {
                SubkeyNames {
                    names: named(&["a", "b"]),
                    error: None,
                }
            }
        });
        assert_eq!(calls, 2);
        assert_eq!(listing.names, named(&["a", "b"]));
        assert!(listing.error.is_none());
    }

    #[test]
    fn a_walk_that_always_fails_is_attempted_exactly_the_configured_number_of_times() {
        let mut calls = 0_u32;
        let listing = retry_listing(LISTING_ATTEMPTS, || {
            calls += 1;
            SubkeyNames {
                names: named(&["partial"]),
                error: Some(co::ERROR::MORE_DATA),
            }
        });
        assert_eq!(calls, LISTING_ATTEMPTS);
        assert_eq!(listing.error, Some(co::ERROR::MORE_DATA));
        assert_eq!(listing.names, named(&["partial"]));
    }

    #[test]
    fn the_families_of_a_key_are_read_back_whole() {
        let test = TestKey::new("families");
        for (family, products) in [("first", &["one", "two"][..]), ("second", &["three"][..])] {
            let key = CURRENT_USER
                .create(format!("{}\\{family}", test.path))
                .unwrap();
            for product in products {
                key.set_string(product, "").unwrap();
            }
        }
        let mut families = read_families(Hive::CurrentUser, &test.path, Bitness::Bits64).unwrap();
        families.sort_by(|left, right| left.packed_upgrade_code.cmp(&right.packed_upgrade_code));
        for family in &mut families {
            family.packed_product_codes.sort();
        }
        assert_eq!(
            families,
            [
                Family {
                    packed_upgrade_code: "first".to_owned(),
                    packed_product_codes: named(&["one", "two"]),
                },
                Family {
                    packed_upgrade_code: "second".to_owned(),
                    packed_product_codes: named(&["three"]),
                },
            ]
        );
    }

    #[test]
    fn the_families_of_a_missing_key_are_an_error() {
        let test = TestKey::new("familiesgone");
        let path = test.path.clone();
        drop(test);
        assert_eq!(
            read_families(Hive::CurrentUser, &path, Bitness::Bits64),
            Err(co::ERROR::FILE_NOT_FOUND)
        );
    }

    #[test]
    fn one_family_that_cannot_be_listed_fails_the_whole_answer() {
        let listing = SubkeyNames {
            names: named(&["first", "second", "third"]),
            error: None,
        };
        let families = families_from(listing, |family| {
            if family == "second" {
                Err(co::ERROR::ACCESS_DENIED)
            } else {
                Ok(named(&["one"]))
            }
        });
        assert_eq!(families, Err(co::ERROR::ACCESS_DENIED));
    }

    #[test]
    fn a_family_listing_cut_short_is_an_error_even_with_names() {
        let listing = SubkeyNames {
            names: named(&["first"]),
            error: Some(co::ERROR::MORE_DATA),
        };
        let families = families_from(listing, |_| Ok(named(&["one"])));
        assert_eq!(families, Err(co::ERROR::MORE_DATA));
    }

    #[test]
    fn errors_are_typed_through_the_inventory_override() {
        let error = DetectError::MissingEnvironment {
            name: "ProgramData".to_owned(),
        };
        assert_eq!(
            WindowsInventory::failure(&error),
            DetectionFailure::MissingEnvironment {
                variable: "ProgramData".to_owned()
            }
        );
    }

    #[test]
    fn a_key_with_a_string_version_is_present_with_it() {
        let test = TestKey::new("string");
        test.key().set_string("Version", "1.2.3.4").unwrap();
        let outcome = WindowsInventory::new()
            .evaluate(&test.rule(Some("Version")))
            .unwrap();
        assert_eq!(
            outcome,
            DetectionOutcome::Present {
                version: Some(Version::parse("1.2.3.4"))
            }
        );
    }

    #[test]
    fn a_numeric_version_value_still_works() {
        let test = TestKey::new("number");
        test.key().set_u32("Version", 42).unwrap();
        let outcome = WindowsInventory::new()
            .evaluate(&test.rule(Some("Version")))
            .unwrap();
        assert_eq!(outcome.version(), Some(&Version::parse("42")));
    }

    #[test]
    fn a_key_without_the_version_value_is_present_without_a_version() {
        let test = TestKey::new("noversion");
        let inventory = WindowsInventory::new();
        let outcome = inventory.evaluate(&test.rule(Some("Version"))).unwrap();
        assert_eq!(outcome, DetectionOutcome::Present { version: None });
        let outcome = inventory.evaluate(&test.rule(None)).unwrap();
        assert_eq!(outcome, DetectionOutcome::Present { version: None });
    }

    #[test]
    fn a_missing_key_is_absent_not_failed() {
        let test = TestKey::new("gone");
        let rule = test.rule(Some("Version"));
        drop(test);
        let outcome = WindowsInventory::new().evaluate(&rule).unwrap();
        assert_eq!(outcome, DetectionOutcome::Absent);
    }

    #[test]
    fn each_view_can_be_asked_for_alone() {
        let test = TestKey::new("views");
        let inventory = WindowsInventory::new();
        for view in [RegistryView::Bits64, RegistryView::Bits32] {
            let rule = DetectionRule::Registry {
                path: RegistryPath {
                    hive: HiveScope::CurrentUser,
                    path: test.path.clone(),
                    view,
                },
                version_key: None,
            };
            // Whether HKCU is redirected between the views is up to Windows; either way
            // the answer must be a conclusive one.
            assert!(inventory.evaluate(&rule).unwrap().is_conclusive());
        }
    }

    #[test]
    fn unsupported_rules_are_never_absent() {
        let inventory = WindowsInventory::new();
        let rules = [
            DetectionRule::Command {
                program: "git".to_owned(),
                arguments: vec!["--version".to_owned()],
            },
            DetectionRule::WindowsFeature {
                feature: "Microsoft-Hyper-V".to_owned(),
            },
        ];
        for rule in &rules {
            match inventory.evaluate(rule).unwrap() {
                DetectionOutcome::Unsupported { reason } => {
                    assert_eq!(Some(reason), rule.obstacle());
                }
                other => panic!("expected Unsupported, got {other:?}"),
            }
        }
    }

    #[test]
    fn file_detection_goes_through_the_root_seam() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("tool.exe"), b"x").unwrap();
        let base = dir.path().to_path_buf();
        let inventory =
            WindowsInventory::new().with_root_resolver(move |_root: PathRoot| Ok(base.clone()));
        let rule = |name: &str| DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: name.to_owned(),
                read_version: true,
            }],
        };
        assert!(inventory.evaluate(&rule("tool.exe")).unwrap().is_present());
        assert_eq!(
            inventory.evaluate(&rule("other.exe")).unwrap(),
            DetectionOutcome::Absent
        );
    }

    #[test]
    fn the_sweep_gives_every_package_of_this_computer_the_code_of_its_family() {
        let packages = WindowsInventory::new().installed_packages().unwrap();
        let lone = lone_products();
        for package in &packages {
            let expected = package
                .msi_product_code
                .as_deref()
                .and_then(|code| lone.upgrade_code_of(code));
            assert_eq!(package.upgrade_code.as_deref(), expected, "{}", package.key);
        }
        assert!(
            packages
                .iter()
                .any(|package| package.upgrade_code.is_some()),
            "no package of this computer has an upgrade code, so this test proves nothing"
        );
    }

    #[test]
    fn this_computer_has_installed_packages_with_names() {
        let packages = WindowsInventory::new().installed_packages().unwrap();
        assert!(!packages.is_empty());
        assert!(
            packages
                .iter()
                .all(|package| !package.display_name.trim().is_empty())
        );

        let quiet = packages
            .iter()
            .filter(|p| p.quiet_uninstall_string.is_some())
            .count();
        let msi = packages
            .iter()
            .filter(|p| p.msi_product_code.is_some())
            .count();
        let unattended = packages
            .iter()
            .filter(|p| p.uninstall_method().is_unattended())
            .count();
        println!(
            "measured: {} packages, {quiet} with a QuietUninstallString, {msi} Windows \
             Installer product codes, {unattended} removable unattended",
            packages.len()
        );

        for package in &packages {
            match package.uninstall_method() {
                UninstallMethod::WindowsInstaller { product_code } => {
                    assert_eq!(Some(&product_code), package.msi_product_code.as_ref());
                }
                UninstallMethod::QuietCommand { command } => {
                    assert!(package.msi_product_code.is_none());
                    assert_eq!(Some(&command), package.quiet_uninstall_string.as_ref());
                }
                UninstallMethod::Manual { command } => {
                    assert!(package.msi_product_code.is_none());
                    assert!(package.quiet_uninstall_string.is_none());
                    assert_eq!(Some(&command), package.uninstall_string.as_ref());
                }
                UninstallMethod::None | UninstallMethod::PackageManager { .. } => {}
            }
        }
    }
}
