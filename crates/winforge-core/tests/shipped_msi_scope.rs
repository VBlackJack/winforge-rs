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

//! A direct MSI that is not per-user is installed with `ALLUSERS=1`, which needs elevation and
//! means a machine-wide installation. An entry that says otherwise contradicts the command. A
//! per-user direct MSI never gets that property, so it must not ask for elevation.

use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::install::InstallerFamily;
use winforge_core::source::SourceSpec;

#[test]
fn every_direct_msi_entry_has_a_coherent_scope() {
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
        if application.install.per_user {
            assert!(
                !application.install.requires_elevation,
                "{}: a per-user direct MSI is installed without ALLUSERS=1, so requires_elevation must be false",
                application.id
            );
        } else {
            assert!(
                application.install.requires_elevation,
                "{}: a machine-wide direct MSI is installed with ALLUSERS=1, so requires_elevation must be true",
                application.id
            );
        }
    }
    assert!(checked > 0, "no direct MSI entry was found to check");
}
