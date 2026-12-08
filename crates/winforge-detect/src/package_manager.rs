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

//! The real [`PackageSource`], over the Windows package manager API.

use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;
use windows::core::{HRESULT, HSTRING};

use crate::packages::{PackageQueryError, PackageRecord, PackageSource};

/// Asks the package manager. Safe calls only: the bindings initialise COM themselves.
pub(crate) struct WindowsPackageSource;

impl PackageSource for WindowsPackageSource {
    fn user_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
        // An empty security identifier means the user running.
        let manager = PackageManager::new().map_err(|error| classify(&error))?;
        let packages = manager
            .FindPackagesByUserSecurityId(&HSTRING::new())
            .map_err(|error| classify(&error))?;
        records(packages)
    }

    fn provisioned_packages(&self) -> Result<Vec<PackageRecord>, PackageQueryError> {
        let manager = PackageManager::new().map_err(|error| classify(&error))?;
        let packages = manager
            .FindProvisionedPackages()
            .map_err(|error| classify(&error))?;
        records(packages)
    }
}

fn records(
    packages: impl IntoIterator<Item = Package>,
) -> Result<Vec<PackageRecord>, PackageQueryError> {
    let mut found = Vec::new();
    for package in packages {
        let id = package.Id().map_err(|error| classify(&error))?;
        let version = id.Version().map_err(|error| classify(&error))?;
        found.push(PackageRecord {
            name: id.Name().map_err(|error| classify(&error))?.to_string(),
            family_name: id
                .FamilyName()
                .map_err(|error| classify(&error))?
                .to_string(),
            version: format!(
                "{}.{}.{}.{}",
                version.Major, version.Minor, version.Build, version.Revision
            ),
        });
    }
    Ok(found)
}

fn classify(error: &windows::core::Error) -> PackageQueryError {
    if error.code() == HRESULT::from_win32(ACCESS_DENIED) {
        PackageQueryError::AccessDenied
    } else {
        PackageQueryError::Unavailable(error.to_string())
    }
}

/// `ERROR_ACCESS_DENIED`, which the API reports as the HRESULT form of this Win32 code.
const ACCESS_DENIED: u32 = 5;

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use winsafe::{HACCESSTOKEN, TokenInfo, co};

    use super::*;

    /// Whether this process holds an elevated token, read the way `winforge-engine` reads it.
    /// Duplicated here because the engine depends on this crate.
    fn elevated() -> bool {
        matches!(
            HACCESSTOKEN::GetCurrentProcessToken()
                .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::Elevation),
            Ok(TokenInfo::Elevation(elevation)) if elevation.TokenIsElevated()
        )
    }

    #[test]
    fn the_user_list_can_be_read_and_names_are_not_empty() {
        let list = WindowsPackageSource
            .user_packages()
            .expect("the package list of the user running must be readable");
        assert!(list.iter().all(|record| !record.name.is_empty()));
    }

    #[test]
    fn the_provisioned_list_is_readable_when_elevated_and_refused_when_not() {
        let result = WindowsPackageSource.provisioned_packages();
        if elevated() {
            assert!(result.is_ok(), "elevated, but the list failed: {result:?}");
        } else {
            assert_eq!(
                result.map(|list| list.len()),
                Err(PackageQueryError::AccessDenied),
                "the design relies on an unelevated read failing instead of returning nothing"
            );
        }
    }

    /// Prints what the real source returns and how long it takes. Run on purpose with
    /// `cargo test -p winforge-detect --lib measure_ -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_the_real_source() {
        println!("elevated: {}", elevated());
        for _ in 0..3 {
            let started = Instant::now();
            let user = WindowsPackageSource.user_packages().map(|list| list.len());
            println!("user_packages: {user:?} in {:?}", started.elapsed());
            let started = Instant::now();
            let provisioned = WindowsPackageSource
                .provisioned_packages()
                .map(|list| list.len());
            println!(
                "provisioned_packages: {provisioned:?} in {:?}",
                started.elapsed()
            );
        }
    }
}
