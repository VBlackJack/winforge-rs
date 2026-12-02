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

//! The error types this crate returns.

use std::path::PathBuf;

use crate::ids::AppId;

/// Result of a fallible core operation.
pub type Result<T> = std::result::Result<T, CoreError>;

/// Anything that can go wrong while reading or resolving the catalog and the profiles.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// An identifier did not meet the rules of its type.
    #[error("invalid {kind} identifier {value:?}: {reason}")]
    InvalidIdentifier {
        /// What was being named: an application, a profile, a category.
        kind: &'static str,
        /// The text that was refused.
        value: String,
        /// Why it was refused.
        reason: &'static str,
    },

    /// A priority outside the documented 1 to 100 range.
    #[error("priority {0} is outside the range 1 to 100")]
    PriorityOutOfRange(u16),

    /// A catalog or profile file could not be read.
    #[error("cannot read {path}")]
    Read {
        /// The file that could not be read.
        path: PathBuf,
        /// The underlying file system error.
        #[source]
        source: std::io::Error,
    },

    /// A catalog or profile file is not valid TOML, or does not match the schema.
    #[error("cannot parse {path}")]
    Parse {
        /// The file that could not be parsed.
        path: PathBuf,
        /// The underlying parser error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    /// Two files declare the same application identifier.
    #[error("application {0} is declared twice")]
    DuplicateApplication(AppId),

    /// A profile, a dependency or a selection names an application the catalog does not have.
    #[error("unknown application {0}")]
    UnknownApplication(AppId),

    /// A profile inherits from a profile the catalog does not have.
    #[error("unknown profile {0}")]
    UnknownProfile(ProfileNameInError),

    /// Profile inheritance forms a cycle.
    #[error("profile inheritance forms a cycle: {0}")]
    ProfileCycle(String),

    /// Application dependencies form a cycle, so no installation order exists.
    #[error("application dependencies form a cycle: {0}")]
    DependencyCycle(String),

    /// The embedded catalog is missing a file it declares.
    #[error("the embedded catalog is missing {0}")]
    MissingEmbeddedFile(String),
}

/// A profile name carried by an error, kept as text so an unparsed name can still be
/// reported back to the user.
pub type ProfileNameInError = String;
