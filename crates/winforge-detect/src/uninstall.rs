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

//! Turning the values of one uninstall registry key into an [`InstalledPackage`].
//!
//! Reading the registry is in the Windows module; this part is pure so that it is tested on
//! any host.

use winforge_core::Version;
use winforge_core::detection::{InstallScope, InstalledPackage, RegistryView};

const BRACED_GUID_LEN: usize = 38;
pub(crate) const GUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
/// The `ReleaseType` values by which a record says it is an update of something else.
const UPDATE_RELEASE_TYPES: [&str; 4] = ["Security Update", "Update Rollup", "Hotfix", "Update"];

/// The values of one uninstall key that matter, as read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawEntry {
    /// `DisplayName`.
    pub display_name: Option<String>,
    /// `DisplayVersion`, as text.
    pub display_version: Option<String>,
    /// `Publisher`.
    pub publisher: Option<String>,
    /// `UninstallString`.
    pub uninstall_string: Option<String>,
    /// `QuietUninstallString`.
    pub quiet_uninstall_string: Option<String>,
    /// `InstallLocation`.
    pub install_location: Option<String>,
    /// `SystemComponent`.
    pub system_component: Option<u64>,
    /// `WindowsInstaller`.
    pub windows_installer: Option<u64>,
    /// `ParentKeyName`.
    pub parent_key_name: Option<String>,
    /// `ReleaseType`.
    pub release_type: Option<String>,
}

/// Whether `name` is a GUID in braces, the shape of a Windows Installer product code.
#[must_use]
pub fn is_braced_guid(name: &str) -> bool {
    if name.len() != BRACED_GUID_LEN {
        return false;
    }
    let Some(inner) = name
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    let groups: Vec<&str> = inner.split('-').collect();
    groups.len() == GUID_GROUPS.len()
        && groups
            .iter()
            .zip(GUID_GROUPS)
            .all(|(group, len)| group.len() == len && group.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Whether the record says it is an update of something else: it names a parent, or its
/// release type is one of `UPDATE_RELEASE_TYPES`.
fn is_update(entry: &RawEntry) -> bool {
    let has_parent = entry
        .parent_key_name
        .as_deref()
        .is_some_and(|parent| !parent.trim().is_empty());
    let has_update_type = entry.release_type.as_deref().is_some_and(|release_type| {
        UPDATE_RELEASE_TYPES
            .iter()
            .any(|known| release_type.trim().eq_ignore_ascii_case(known))
    });
    has_parent || has_update_type
}

/// Builds the package an uninstall key describes, or `None` when it is not an application: no
/// display name, a system component, or a record that says it is an update of something else.
/// The last is refused because a registration that appears during an installation is taken for
/// the application, with the command that removes it.
#[must_use]
pub fn build_package(
    key: &str,
    entry: RawEntry,
    scope: InstallScope,
    view: RegistryView,
) -> Option<InstalledPackage> {
    if entry.system_component == Some(1) {
        return None;
    }
    if is_update(&entry) {
        log::debug!("the uninstall entry {key} says it is an update of something else: dropped");
        return None;
    }
    let display_name = entry.display_name.filter(|name| !name.trim().is_empty())?;
    let msi_product_code =
        (entry.windows_installer == Some(1) && is_braced_guid(key)).then(|| key.to_owned());
    Some(InstalledPackage {
        key: key.to_owned(),
        display_name,
        display_version: entry.display_version.map(Version::parse),
        publisher: entry.publisher,
        uninstall_string: entry.uninstall_string,
        quiet_uninstall_string: entry.quiet_uninstall_string,
        msi_product_code,
        // Read from the product families, which one uninstall key says nothing about.
        upgrade_code: None,
        install_location: entry.install_location,
        scope,
        view,
    })
}

#[cfg(test)]
mod tests {
    use winforge_core::detection::UninstallMethod;

    use super::*;

    const GUID: &str = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";

    fn entry(name: &str) -> RawEntry {
        RawEntry {
            display_name: Some(name.to_owned()),
            ..RawEntry::default()
        }
    }

    fn build(key: &str, entry: RawEntry) -> Option<InstalledPackage> {
        build_package(key, entry, InstallScope::Machine, RegistryView::Bits64)
    }

    #[test]
    fn a_braced_guid_is_recognised_and_nothing_else() {
        assert!(is_braced_guid(GUID));
        assert!(!is_braced_guid("0A1B2C3D-4E5F-6789-ABCD-EF0123456789"));
        assert!(!is_braced_guid("{0A1B2C3D-4E5F-6789-ABCD-EF012345678}"));
        assert!(!is_braced_guid("{0A1B2C3D-4E5F-6789-ABCD-EF012345678G}"));
        assert!(!is_braced_guid("Git_is1"));
    }

    #[test]
    fn an_entry_without_a_display_name_is_skipped() {
        assert!(build("Key", RawEntry::default()).is_none());
        assert!(build("Key", entry("   ")).is_none());
    }

    #[test]
    fn a_system_component_is_skipped() {
        let raw = RawEntry {
            system_component: Some(1),
            ..entry("Hidden")
        };
        assert!(build("Key", raw).is_none());
    }

    #[test]
    fn an_entry_that_names_a_parent_is_an_update_and_is_skipped() {
        let raw = RawEntry {
            parent_key_name: Some("OperatingSystem".to_owned()),
            ..entry("Patch")
        };
        assert!(build("Key", raw).is_none());
    }

    #[test]
    fn every_release_type_of_an_update_is_skipped_whatever_its_case() {
        for release_type in ["SECURITY update", "update ROLLUP", "hotFix", " uPDATE "] {
            let raw = RawEntry {
                release_type: Some(release_type.to_owned()),
                ..entry("Patch")
            };
            assert!(build("Key", raw).is_none(), "{release_type:?}");
        }
    }

    #[test]
    fn an_unknown_release_type_and_a_blank_parent_are_kept() {
        let unknown = RawEntry {
            release_type: Some("Product".to_owned()),
            ..entry("App")
        };
        assert!(build("Key", unknown).is_some());
        let blank = RawEntry {
            parent_key_name: Some("   ".to_owned()),
            ..entry("App")
        };
        assert!(build("Key", blank).is_some());
    }

    #[test]
    fn a_product_code_needs_both_the_flag_and_the_guid_shape() {
        let msi = RawEntry {
            windows_installer: Some(1),
            ..entry("Msi")
        };
        let package = build(GUID, msi.clone()).unwrap();
        assert_eq!(package.msi_product_code.as_deref(), Some(GUID));
        assert!(build("NotAGuid", msi).unwrap().msi_product_code.is_none());
        assert!(
            build(GUID, entry("Plain"))
                .unwrap()
                .msi_product_code
                .is_none()
        );
    }

    #[test]
    fn the_values_are_carried_over() {
        let raw = RawEntry {
            display_version: Some("1.2.3".to_owned()),
            publisher: Some("Acme".to_owned()),
            uninstall_string: Some("unins.exe".to_owned()),
            quiet_uninstall_string: Some("unins.exe /S".to_owned()),
            install_location: Some(r"C:\Program Files\App".to_owned()),
            ..entry("App")
        };
        let package = build("App_is1", raw).unwrap();
        assert_eq!(
            package.install_location.as_deref(),
            Some(r"C:\Program Files\App")
        );
        assert_eq!(package.display_version, Some(Version::parse("1.2.3")));
        assert_eq!(package.publisher.as_deref(), Some("Acme"));
        assert!(matches!(
            package.uninstall_method(),
            UninstallMethod::QuietCommand { .. }
        ));
    }
}
