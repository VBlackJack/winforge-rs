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

//! Where the catalog, the receipts and the per-user folders come from.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::{ProjectDirs, UserDirs};
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::hosts::{DownloadHost, shipped_download_hosts};
use winforge_core::catalog::toml_io::{OverlayOutcome, apply_overlay};
use winforge_core::receipt::Receipt;
use winforge_engine::receipts::{RESUME_SUFFIX, read_receipt};

use crate::error::CliError;

/// The application name the per-user folders are named after.
const APPLICATION_DIRECTORY: &str = winforge_engine::diagnostics::APPLICATION_DIRECTORY;
/// The folder of the user's catalog entries, under the per-user configuration folder.
const OVERLAY_DIRECTORY: &str = "catalog";
/// The folder receipts are written to, under the per-user data folder.
const RECEIPTS_DIRECTORY: &str = "receipts";
/// The folder of the saved profiles, under the root a test gives.
const SAVED_PROFILES_DIRECTORY: &str = "profiles";
/// The extension of a receipt file.
const RECEIPT_EXTENSION: &str = "json";
/// The folder the settings records are written to. Not `settings`: beside `receipts` under the
/// per-user data folder, a reader would take that name for the program's own configuration.
const SETTINGS_RECORDS_DIRECTORY: &str = "settings-records";

/// The folders winforge reads and writes outside the catalog it ships.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locations {
    /// The user's catalog entries, read when `--catalog` does not name another folder.
    pub overlay_catalog: PathBuf,
    /// Where receipts are written and read.
    pub receipts: PathBuf,
    /// Where the profiles a person saved live, shared with the window.
    pub saved_profiles: PathBuf,
    /// Where the records of the settings runs are written and read. Never the receipts folder:
    /// the receipt lister would read a settings record there as a corrupt receipt.
    pub settings_records: PathBuf,
}

impl Locations {
    /// The per-user folders of the account running the program.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::NoHomeDirectory`] when the system does not say where they are.
    pub fn system() -> Result<Self, CliError> {
        let directories =
            ProjectDirs::from("", "", APPLICATION_DIRECTORY).ok_or(CliError::NoHomeDirectory)?;
        Ok(Self {
            overlay_catalog: directories.config_dir().join(OVERLAY_DIRECTORY),
            receipts: directories.data_local_dir().join(RECEIPTS_DIRECTORY),
            saved_profiles: winforge_engine::profile_store::default_location(
                UserDirs::new().as_ref().and_then(UserDirs::document_dir),
                directories.data_local_dir(),
            ),
            settings_records: directories
                .data_local_dir()
                .join(SETTINGS_RECORDS_DIRECTORY),
        })
    }

    /// Folders under `root`, so that a test touches nothing outside it.
    #[must_use]
    pub fn under(root: &Path) -> Self {
        Self {
            overlay_catalog: root.join(OVERLAY_DIRECTORY),
            receipts: root.join(RECEIPTS_DIRECTORY),
            saved_profiles: root.join(SAVED_PROFILES_DIRECTORY),
            settings_records: root.join(SETTINGS_RECORDS_DIRECTORY),
        }
    }
}

/// What the user's catalog folder did to the shipped catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlaySummary {
    /// The folder it was read from.
    pub directory: PathBuf,
    /// What it added, replaced and how many profiles it brought.
    pub outcome: OverlayOutcome,
}

/// The catalog a command works on, and what comes with it.
#[derive(Debug, Clone)]
pub struct LoadedCatalog {
    /// The shipped catalog with the user's entries over it.
    pub catalog: Catalog,
    /// The hosts a download may reach on top of those the catalog's URLs name.
    pub extra_hosts: Vec<DownloadHost>,
    /// The user's folder, when there was one.
    pub overlay: Option<OverlaySummary>,
}

/// Loads the shipped catalog and lays the user's entries over it.
///
/// `explicit` is the folder named with `--catalog`: it has to exist. Without it, the
/// per-user folder is read when it exists and ignored when it does not.
///
/// # Errors
///
/// Returns [`CliError::CatalogDirectoryMissing`] when `explicit` is not a folder, and
/// [`CliError::Catalog`] when a shipped or user file does not parse.
pub fn load_catalog(
    explicit: Option<&Path>,
    default_overlay: &Path,
) -> Result<LoadedCatalog, CliError> {
    let mut catalog = shipped_catalog()?;
    let extra_hosts = shipped_download_hosts()?;
    let directory = match explicit {
        Some(path) if path.is_dir() => Some(path),
        Some(path) => return Err(CliError::CatalogDirectoryMissing(path.to_path_buf())),
        None if default_overlay.is_dir() => Some(default_overlay),
        None => None,
    };
    let overlay = match directory {
        Some(directory) => Some(OverlaySummary {
            directory: directory.to_path_buf(),
            outcome: apply_overlay(&mut catalog, directory)?,
        }),
        None => None,
    };
    Ok(LoadedCatalog {
        catalog,
        extra_hosts,
        overlay,
    })
}

/// One receipt file, read or not.
#[derive(Debug)]
pub struct StoredReceipt {
    /// The file.
    pub path: PathBuf,
    /// What it holds, or why it could not be read.
    pub receipt: Result<Receipt, winforge_engine::EngineError>,
}

/// Every receipt under `directory`, oldest first. A missing folder holds none. A file that
/// cannot be read is returned as such rather than skipped, so that a corrupt receipt is
/// seen and not mistaken for no receipt.
///
/// # Errors
///
/// Returns [`CliError::Io`] when the folder exists and cannot be listed.
pub fn read_receipts(directory: &Path) -> Result<Vec<StoredReceipt>, CliError> {
    let io_error = |source: io::Error| CliError::Io {
        path: directory.to_path_buf(),
        source,
    };
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(io_error(source)),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry.map_err(io_error)?.path();
        let is_receipt = path.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == RECEIPT_EXTENSION)
            && !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(RESUME_SUFFIX));
        if is_receipt {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths
        .into_iter()
        .map(|path| StoredReceipt {
            receipt: read_receipt(&path),
            path,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Locations, load_catalog, read_receipts};
    use crate::error::CliError;

    #[test]
    fn the_shipped_catalog_loads_with_its_extra_hosts_and_no_overlay() {
        let root = tempfile::tempdir().unwrap();
        let locations = Locations::under(root.path());
        let loaded = load_catalog(None, &locations.overlay_catalog).unwrap();
        assert_eq!(loaded.catalog.len(), 209);
        assert!(
            loaded
                .extra_hosts
                .iter()
                .any(|host| host.name == "objects.githubusercontent.com")
        );
        assert!(loaded.overlay.is_none());
    }

    #[test]
    fn an_explicit_catalog_folder_that_does_not_exist_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        let locations = Locations::under(root.path());
        let missing = root.path().join("nowhere");
        let error = load_catalog(Some(&missing), &locations.overlay_catalog).unwrap_err();
        assert!(matches!(error, CliError::CatalogDirectoryMissing(_)));
    }

    #[test]
    fn a_missing_receipts_folder_holds_no_receipt() {
        let root = tempfile::tempdir().unwrap();
        assert!(read_receipts(&root.path().join("none")).unwrap().is_empty());
    }

    #[test]
    fn a_corrupt_receipt_is_returned_as_an_error_and_a_resume_state_is_not_a_receipt() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("20261203T100000Z.json"), "not json").unwrap();
        fs::write(root.path().join("20261203T100000Z.resume.json"), "{}").unwrap();
        let stored = read_receipts(root.path()).unwrap();
        assert_eq!(stored.len(), 1);
        assert!(stored[0].receipt.is_err());
    }
}
