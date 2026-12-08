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

//! Store (MSIX) package detection, behind a seam.
//!
//! Whether an MSIX package is registered is answered by the package API and by nothing
//! else: every registry route was measured wrong on 2026-12-04. [`PackageSource`] is the
//! seam the answer is read through, so the semantics below are tested on any host with a
//! fake source while the real one lives in the Windows-only module.
//!
//! Two lists exist. The user list holds what is registered for the person running. The
//! provisioned list holds what is staged for every profile created afterwards, and reading
//! it needs administrator rights. The rules, in one place:
//!
//! - present when the name is in either list, with the highest version found;
//! - absent only when both lists were read and neither holds the name;
//! - unsupported otherwise, because a list that could not be read is not evidence of
//!   absence and the program never concludes absent without having looked.

use std::sync::atomic::{AtomicBool, Ordering};

use winforge_core::detection::{DetectionObstacle, DetectionOutcome};
use winforge_core::version::Version;

/// One registered package, as the package API reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRecord {
    /// The package name, for example `Microsoft.WindowsTerminal`.
    pub name: String,
    /// The package family name, which ends with the publisher hash.
    pub family_name: String,
    /// The version, as `major.minor.build.revision`.
    pub version: String,
}

/// Why a list of packages could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageQueryError {
    /// The caller is not allowed to read this list. Expected for the provisioned list when
    /// the program is not elevated.
    AccessDenied,
    /// The list could not be read for another reason, with what the system said.
    Unavailable(String),
}

/// Where the registered packages are read from.
pub trait PackageSource: Send + Sync {
    /// The packages registered for the user running.
    ///
    /// # Errors
    ///
    /// When the package API refuses or fails.
    fn user_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError>;

    /// The packages provisioned for every profile created afterwards. Needs administrator
    /// rights.
    ///
    /// # Errors
    ///
    /// When the package API refuses or fails, which is the normal case unelevated.
    fn provisioned_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError>;
}

/// The package lists of an inventory.
///
/// Nothing is cached except one fact that cannot change during the life of a process: the
/// provisioned list was refused for lack of administrator rights. An inventory lives for a
/// whole session and the executor detects again after an installer ran, so a list read once
/// would describe the computer from before the installation. Every evaluation therefore reads
/// both lists afresh.
pub(crate) struct PackageLists {
    source: Box<dyn PackageSource>,
    provisioned_denied: AtomicBool,
}

impl PackageLists {
    pub(crate) fn new(source: impl PackageSource + 'static) -> Self {
        Self {
            source: Box::new(source),
            provisioned_denied: AtomicBool::new(false),
        }
    }

    /// What the two lists say about the package called `name`, read now.
    pub(crate) fn evaluate(&self, name: &str) -> DetectionOutcome {
        let user = match self.source.user_packages() {
            Ok(list) => list,
            Err(error) => {
                log::debug!("the user package list could not be read: {error:?}");
                return unsupported();
            }
        };
        let mut found = highest_version(&user, name);
        if found.is_some() {
            log::debug!("package {name} found in the user list");
        }
        match self.provisioned() {
            Ok(list) => {
                if let Some(staged) = highest_version(&list, name) {
                    log::debug!("package {name} found in the provisioned list");
                    found = Some(match found {
                        Some(version) => newer(version, staged),
                        None => staged,
                    });
                }
            }
            Err(error) => {
                log::debug!("the provisioned package list could not be read: {error:?}");
                if found.is_none() {
                    return unsupported();
                }
            }
        }
        match found {
            Some(version) => DetectionOutcome::Present {
                version: Some(version),
            },
            None => DetectionOutcome::Absent,
        }
    }

    /// The provisioned list, read now unless it is already known to be refused.
    fn provisioned(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
        if self.provisioned_denied.load(Ordering::Relaxed) {
            return Err(PackageQueryError::AccessDenied);
        }
        let result = self.source.provisioned_packages();
        if matches!(result, Err(PackageQueryError::AccessDenied)) {
            self.provisioned_denied.store(true, Ordering::Relaxed);
        }
        result
    }
}

fn unsupported() -> DetectionOutcome {
    DetectionOutcome::Unsupported {
        reason: DetectionObstacle::StoreApp,
    }
}

fn newer(a: Version, b: Version) -> Version {
    if b.is_newer_than(&a) { b } else { a }
}

/// The highest version among the records called `name`, compared without regard to case.
fn highest_version(records: &[PackageRecord], name: &str) -> Option<Version> {
    records
        .iter()
        .filter(|record| record.name.eq_ignore_ascii_case(name))
        .map(|record| Version::parse(record.version.as_str()))
        .reduce(newer)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        user: Result<Vec<PackageRecord>, PackageQueryError>,
        provisioned: Result<Vec<PackageRecord>, PackageQueryError>,
    }

    impl PackageSource for Fake {
        fn user_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
            self.user.clone()
        }
        fn provisioned_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
            self.provisioned.clone()
        }
    }

    fn record(name: &str, version: &str) -> PackageRecord {
        PackageRecord {
            name: name.to_owned(),
            family_name: format!("{name}_8wekyb3d8bbwe"),
            version: version.to_owned(),
        }
    }

    fn lists(
        user: Result<Vec<PackageRecord>, PackageQueryError>,
        provisioned: Result<Vec<PackageRecord>, PackageQueryError>,
    ) -> PackageLists {
        PackageLists::new(Fake { user, provisioned })
    }

    fn present(version: &str) -> DetectionOutcome {
        DetectionOutcome::Present {
            version: Some(Version::parse(version)),
        }
    }

    #[test]
    fn a_package_in_the_user_list_alone_is_present() {
        let lists = lists(Ok(vec![record("Vendor.App", "1.2.3.0")]), Ok(Vec::new()));
        assert_eq!(lists.evaluate("Vendor.App"), present("1.2.3.0"));
    }

    #[test]
    fn a_package_in_the_provisioned_list_alone_is_present() {
        let lists = lists(Ok(Vec::new()), Ok(vec![record("Vendor.App", "2.0.0.0")]));
        assert_eq!(lists.evaluate("Vendor.App"), present("2.0.0.0"));
    }

    #[test]
    fn a_package_in_neither_list_is_absent_when_both_were_read() {
        let lists = lists(Ok(vec![record("Other.App", "1.0.0.0")]), Ok(Vec::new()));
        assert_eq!(lists.evaluate("Vendor.App"), DetectionOutcome::Absent);
    }

    #[test]
    fn a_missing_package_with_the_provisioned_list_denied_is_unsupported_never_absent() {
        let lists = lists(Ok(Vec::new()), Err(PackageQueryError::AccessDenied));
        assert_eq!(lists.evaluate("Vendor.App"), unsupported());
    }

    #[test]
    fn a_package_found_for_the_user_is_present_even_when_the_provisioned_list_is_denied() {
        let lists = lists(
            Ok(vec![record("Vendor.App", "1.0.0.0")]),
            Err(PackageQueryError::AccessDenied),
        );
        assert_eq!(lists.evaluate("Vendor.App"), present("1.0.0.0"));
    }

    #[test]
    fn a_failure_of_the_user_list_is_unsupported_even_if_the_other_list_has_it() {
        let lists = lists(
            Err(PackageQueryError::Unavailable("boom".to_owned())),
            Ok(vec![record("Vendor.App", "1.0.0.0")]),
        );
        assert_eq!(lists.evaluate("Vendor.App"), unsupported());
    }

    #[test]
    fn two_versions_resolve_to_the_highest_and_the_name_ignores_case() {
        let lists = lists(
            Ok(vec![
                record("vendor.app", "1.9.0.0"),
                record("Vendor.App", "1.10.0.0"),
            ]),
            Ok(vec![record("VENDOR.APP", "1.2.0.0")]),
        );
        assert_eq!(lists.evaluate("Vendor.App"), present("1.10.0.0"));
    }

    #[test]
    fn a_list_that_changes_between_two_evaluations_is_seen_by_the_second() {
        use std::sync::{Arc, Mutex};

        struct Changing(Arc<Mutex<Vec<PackageRecord>>>);
        impl PackageSource for Changing {
            fn user_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
                Ok(self.0.lock().unwrap().clone())
            }
            fn provisioned_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
                Ok(Vec::new())
            }
        }
        let installed = Arc::new(Mutex::new(Vec::new()));
        let lists = PackageLists::new(Changing(Arc::clone(&installed)));
        assert_eq!(lists.evaluate("Vendor.App"), DetectionOutcome::Absent);
        installed
            .lock()
            .unwrap()
            .push(record("Vendor.App", "3.0.0.0"));
        assert_eq!(lists.evaluate("Vendor.App"), present("3.0.0.0"));
        installed.lock().unwrap().clear();
        assert_eq!(lists.evaluate("Vendor.App"), DetectionOutcome::Absent);
    }

    #[test]
    fn a_refused_provisioned_list_is_not_asked_for_again() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicUsize;

        struct Denied(Arc<AtomicUsize>);
        impl PackageSource for Denied {
            fn user_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
                Ok(Vec::new())
            }
            fn provisioned_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err(PackageQueryError::AccessDenied)
            }
        }
        let asked = Arc::new(AtomicUsize::new(0));
        let lists = PackageLists::new(Denied(Arc::clone(&asked)));
        for name in ["A.One", "B.Two", "C.Three"] {
            assert_eq!(lists.evaluate(name), unsupported());
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }
}
