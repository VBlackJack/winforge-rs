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

//! What can stop a command.
//!
//! The `Display` text of these errors is a diagnostic for the log and for a developer. What
//! the user reads is built from the variant by [`crate::render::error_text`], which
//! resolves a Fluent message, so no sentence in this file reaches a person.

use std::path::PathBuf;

use winforge_core::CoreError;
use winforge_core::catalog::legacy::ImportError;
use winforge_core::catalog::toml_io::CatalogWriteError;
use winforge_engine::profile_store::StoreError;
use winforge_engine::{ArchiveError, EngineError, SettingsError};

/// Anything that ends a command without it having done its work.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    /// The catalog could not be loaded or refused a request.
    #[error("catalog error")]
    Catalog(#[source] CoreError),
    /// The engine refused the request.
    #[error("engine error")]
    Engine(#[source] EngineError),
    /// The offline archive was refused, or could not be written or read.
    #[error("archive error")]
    Archive(#[source] ArchiveError),
    /// The path of the running program could not be found, so it cannot be copied.
    #[error("cannot find the running program")]
    CurrentExecutable(#[source] std::io::Error),
    /// A profile file could not be read or parsed.
    #[error("profile error: {path:?}")]
    Profile {
        /// The file.
        path: PathBuf,
        /// What was wrong with it.
        #[source]
        source: CoreError,
    },
    /// A `--profile` value that reads as a path names a file that does not exist.
    #[error("profile file missing: {0:?}")]
    ProfileFileMissing(PathBuf),
    /// A `--profile` value that reads as a name is not a shipped profile.
    #[error("unknown profile: {value:?}")]
    UnknownProfile {
        /// What was typed.
        value: String,
        /// The profiles the catalog has, to name in the message.
        known: Vec<String>,
    },
    /// The store of saved profiles refused a request or failed.
    #[error("saved profiles error")]
    Store(#[source] StoreError),
    /// The store refused a rename: the same errors, worded without the `--update` hint that
    /// only `profiles save` can act on.
    #[error("saved profiles error while renaming")]
    StoreRename(#[source] StoreError),
    /// A `--profile` name is both a profile of the catalog and a saved one, so which one
    /// is meant cannot be told.
    #[error("profile name in the catalog and in the store: {name:?}")]
    ProfileNameInBoth {
        /// The name.
        name: String,
        /// The saved file that declares it.
        path: PathBuf,
    },
    /// `save-profile` was asked to write a file that is already there, without `--force`.
    #[error("profile file exists: {0:?}")]
    ProfileExists(PathBuf),
    /// `save-profile` has no name to declare: none was given and no shipped profile was
    /// named.
    #[error("no profile name to declare")]
    ProfileNameMissing,
    /// The name given with `--name` is not a valid profile name.
    #[error("invalid profile name: {value:?}")]
    ProfileNameInvalid {
        /// What was typed.
        value: String,
        /// Why it is not a name.
        #[source]
        source: CoreError,
    },
    /// The profile could not be turned into TOML.
    #[error("cannot serialise the profile")]
    ProfileSerialize(#[source] CatalogWriteError),
    /// The directory given with `--catalog` does not exist.
    #[error("catalog directory missing: {0:?}")]
    CatalogDirectoryMissing(PathBuf),
    /// An application name is not a valid identifier.
    #[error("invalid application name: {value:?}")]
    InvalidApplication {
        /// What was typed.
        value: String,
        /// Why it is not an identifier.
        #[source]
        source: CoreError,
    },
    /// Applications named on the command line that the catalog does not have, when the
    /// command writes a file for somebody else.
    #[error("applications not in the catalog: {0:?}")]
    ApplicationsNotInCatalog(Vec<String>),
    /// Neither a profile nor an application was named.
    #[error("nothing selected")]
    NothingSelected,
    /// No application has the category that was asked for.
    #[error("no application in category {category:?}")]
    NoSuchCategory {
        /// What was asked for.
        category: String,
        /// The categories the catalog has.
        known: Vec<String>,
    },
    /// A category name is not a valid identifier.
    #[error("invalid category: {value:?}")]
    InvalidCategory {
        /// What was typed.
        value: String,
        /// Why it is not an identifier.
        #[source]
        source: CoreError,
    },
    /// No receipt has that plan identifier.
    #[error("no receipt for plan {0:?}")]
    ReceiptNotFound(String),
    /// No receipt records that application as installed.
    #[error("no receipt records {id:?}")]
    NoReceiptFor {
        /// The application asked for.
        id: String,
        /// Whether a receipt file could not be read, so the absence is only of what was read.
        unreadable: bool,
    },
    /// A settings record could not be written or read, or is in a format this build does not
    /// read.
    #[error("settings record error")]
    Settings(#[source] SettingsError),
    /// A setting identifier the catalog does not have.
    #[error("unknown setting: {value:?}")]
    UnknownSetting {
        /// What was typed.
        value: String,
        /// The settings the catalog has, to name in the message.
        known: Vec<String>,
    },
    /// A profile names a setting the catalog does not have. The profile is named because it is
    /// what is broken, not what was typed.
    #[error("profile {profile:?} names an unknown setting: {value:?}")]
    ProfileSettingUnknown {
        /// What `--profile` was given.
        profile: String,
        /// The setting the profile names.
        value: String,
        /// The settings the catalog has, to name in the message.
        known: Vec<String>,
    },
    /// A profile given to `settings` ticks no setting. It is refused rather than read as
    /// "every setting", which is what no names at all mean.
    #[error("profile {profile:?} ticks no setting")]
    ProfileTicksNoSetting {
        /// What `--profile` was given.
        profile: String,
    },
    /// No settings record has that plan identifier.
    #[error("no settings record for plan {0:?}")]
    NoSettingsRecord(String),
    /// A folder or a file could not be read or written.
    #[error("input or output error: {path:?}")]
    Io {
        /// The file or folder.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The output could not be written, for instance because the reader went away.
    #[error("cannot write the output")]
    Output(#[source] std::io::Error),
    /// A result could not be turned into JSON.
    #[error("cannot produce JSON")]
    Json(#[source] serde_json::Error),
    /// The per-user folders could not be determined.
    #[error("no home directory")]
    NoHomeDirectory,
    /// The legacy catalog could not be imported.
    #[error("legacy import failed")]
    Import(#[source] ImportError),
    /// Another run of this account holds the run lock. Never serialised: it is the end of a
    /// command, not a field of any file.
    #[error("another run is in progress")]
    RunInProgress,
    /// A `resume` found, under the lock, that another run had taken its state up. It is
    /// caught by `resume` and never reaches the user as an error.
    #[error("the saved state was taken up by another run")]
    ResumeTakenUp,
}

impl From<CoreError> for CliError {
    fn from(error: CoreError) -> Self {
        Self::Catalog(error)
    }
}

impl From<StoreError> for CliError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<EngineError> for CliError {
    fn from(error: EngineError) -> Self {
        Self::Engine(error)
    }
}

impl From<SettingsError> for CliError {
    fn from(error: SettingsError) -> Self {
        Self::Settings(error)
    }
}

impl From<ArchiveError> for CliError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// The error and everything beneath it, joined, for the part of a message that is a
/// technical detail rather than a sentence.
#[must_use]
pub fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(next) = source {
        text.push_str(": ");
        text.push_str(&next.to_string());
        source = next.source();
    }
    text
}
