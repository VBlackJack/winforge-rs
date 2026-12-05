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
use crate::registry::{self, Bitness};
use crate::uninstall::build_package;
use crate::version_resource::ResourceVersion;

const UNINSTALL_KEY: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";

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
}

impl WindowsInventory {
    /// An inventory that resolves known folders from the environment and reads the version
    /// of a file from its `VS_VERSIONINFO` resource.
    #[must_use]
    pub fn new() -> Self {
        Self {
            roots: Box::new(EnvironmentRoots::new()),
            versions: Box::new(ResourceVersion),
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
            DetectionRule::StoreApp { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::StoreApp,
            },
            DetectionRule::WindowsFeature { .. } => DetectionOutcome::Unsupported {
                reason: DetectionObstacle::WindowsFeature,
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
                    read_children(&parent, scope, view, &mut packages);
                }
                Ok(None) => readable = true,
                Err(error) => {
                    log::warn!("cannot read the uninstall registry: {error}");
                    failures.push(error.to_string());
                }
            }
        }
        if readable {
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

fn read_children(
    parent: &windows_registry::Key,
    scope: InstallScope,
    view: RegistryView,
    packages: &mut Vec<InstalledPackage>,
) {
    let names = match parent.keys() {
        Ok(names) => names,
        Err(error) => {
            log::warn!("cannot list the uninstall registry ({scope:?}, {view:?}): {error}");
            return;
        }
    };
    for name in names {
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
    fn every_uninstall_root_has_its_own_scope_and_view_pair() {
        // `find_registration` in the engine tells roots apart by this pair alone.
        for (index, left) in UNINSTALL_ROOTS.iter().enumerate() {
            for right in &UNINSTALL_ROOTS[index + 1..] {
                assert!(left.2 != right.2 || left.3 != right.3);
            }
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
            DetectionRule::StoreApp {
                family_name: "Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_owned(),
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
