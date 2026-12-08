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

//! A direct MSI is installed with `ALLUSERS=1`, which needs elevation and means a
//! machine-wide installation. An entry that says otherwise contradicts the command.

use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::install::InstallerFamily;
use winforge_core::source::SourceSpec;

#[test]
fn every_direct_msi_entry_is_elevated_and_not_per_user() {
    let catalog = match shipped_catalog() {
        Ok(catalog) => catalog,
        Err(error) => panic!("the shipped catalog does not load: {error}"),
    };
    let mut checked = 0_usize;
    for application in catalog.applications() {
        let has_direct = application
            .sources
            .iter()
            .any(|source| matches!(source, SourceSpec::Direct(_)));
        if !has_direct || application.install.family != InstallerFamily::Msi {
            continue;
        }
        checked += 1;
        assert!(
            application.install.requires_elevation,
            "{}: a direct MSI is installed with ALLUSERS=1, so requires_elevation must be true",
            application.id
        );
        assert!(
            !application.install.per_user,
            "{}: a direct MSI is installed with ALLUSERS=1, so per_user must be false",
            application.id
        );
    }
    assert!(checked > 0, "no direct MSI entry was found to check");
}
