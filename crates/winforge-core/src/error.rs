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

use std::fmt;
use std::path::PathBuf;

use crate::catalog::toml_io::OLDEST_FILE_FORMAT;
use crate::ids::{AppId, IdentifierKind, IdentifierRefusal, PRIORITY_MAX, PRIORITY_MIN};

/// Result of a fallible core operation.
pub type Result<T> = std::result::Result<T, CoreError>;

/// Anything that can go wrong while reading or resolving the catalog and the profiles.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// An identifier did not meet the rules of its type.
    #[error("invalid {kind} identifier {value:?}: {reason}")]
    InvalidIdentifier {
        /// What was being named: an application, a profile, a category.
        kind: IdentifierKind,
        /// The text that was refused.
        value: String,
        /// Why it was refused.
        reason: IdentifierRefusal,
    },

    /// A priority outside the range between [`PRIORITY_MIN`] and [`PRIORITY_MAX`].
    #[error(
        "priority {0} is outside the range {min} to {max}",
        min = PRIORITY_MIN,
        max = PRIORITY_MAX
    )]
    PriorityOutOfRange(u16),

    /// A catalog, profile or preferences file could not be read.
    #[error("cannot read {path}")]
    Read {
        /// The file that could not be read.
        path: PathBuf,
        /// The underlying file system error.
        #[source]
        source: std::io::Error,
    },

    /// A catalog, profile or preferences file is not valid TOML, or does not match the schema.
    #[error("cannot parse {path}")]
    Parse {
        /// The file that could not be parsed.
        path: PathBuf,
        /// The underlying parser error.
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },

    /// A profile names one thing twice in one of its lists. Refused rather than settled by a
    /// rule, so that the person who wrote the file says which of the two lines they meant.
    #[error("{path} names the {list} {name} twice")]
    NamedTwice {
        /// The profile file.
        path: PathBuf,
        /// The list that holds the name twice.
        list: ProfileList,
        /// The name written twice.
        name: String,
    },

    /// An application file asks for a minimum version of a dependency, which nothing here
    /// checks. Refused so that the request is never silently ignored.
    #[error("{path} asks for a minimum version of {app_id}, which this build cannot check")]
    MinVersionNotSupported {
        /// The application file.
        path: PathBuf,
        /// The dependency whose version was asked for.
        app_id: AppId,
    },

    /// An application, profile or setting file declares a format number this build does not
    /// read.
    #[error(
        "{path} is in format {found}, and this build reads format {oldest} to {newest}",
        oldest = OLDEST_FILE_FORMAT
    )]
    Format {
        /// The file that declares the number.
        path: PathBuf,
        /// The number it declares.
        found: u32,
        /// The newest number this build reads for this kind of file.
        newest: u32,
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

    /// No installation order exists. The text is every application that could not be placed,
    /// alphabetical and joined with ", ": the applications on a dependency cycle and those
    /// that depend on one. It is not the cycle itself, and it can be a single name.
    #[error("application dependencies cannot be ordered; a cycle involves some of {0}")]
    DependencyCycle(String),

    /// The embedded catalog is missing a file it declares.
    #[error("the embedded catalog is missing {0}")]
    MissingEmbeddedFile(String),

    /// The catalog compiled into this build holds no file at all under one of its two
    /// directories (`apps` or `profiles`), so the build carries no catalog there.
    ///
    /// Unlike [`CoreError::MissingEmbeddedFile`], which names one optional file a caller may
    /// do without, this is a broken build and must fail closed: no caller may map it to an
    /// empty default.
    #[error(
        "this build carries no catalog: the embedded catalog holds no files under the {0} directory"
    )]
    EmbeddedCatalogEmpty(String),
}

/// The list of a profile in which a name was written twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileList {
    /// The `applications` entries.
    Application,
    /// The `settings` entries.
    Setting,
    /// The parents named by `inherits`.
    Parent,
}

impl fmt::Display for ProfileList {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Application => "application",
            Self::Setting => "setting",
            Self::Parent => "parent profile",
        })
    }
}

/// A profile name carried by an error, kept as text so an unparsed name can still be
/// reported back to the user.
pub type ProfileNameInError = String;

/// Separator [`CoreError::ProfileCycle`] puts between the profile names of its chain.
const PROFILE_CHAIN_SEPARATOR: &str = " -> ";

/// Separator [`CoreError::DependencyCycle`] puts between the application names it carries.
const DEPENDENCY_CHAIN_SEPARATOR: &str = ", ";

/// What went wrong, as data and without a sentence.
///
/// This is what a presentation layer chooses its words from: one variant per
/// [`CoreError`] variant, carrying typed fields. It is `Clone` and `Eq`, so it can travel
/// inside types that derive them. Where the cause is a foreign error (the file system, the
/// TOML parser), `detail` holds that error's own message, which stays as its author wrote
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreCause {
    /// An identifier did not meet the rules of its type.
    InvalidIdentifier {
        /// What was being named.
        kind: IdentifierKind,
        /// The text that was refused.
        value: String,
        /// Why it was refused.
        reason: IdentifierRefusal,
    },
    /// A priority outside the allowed range.
    PriorityOutOfRange {
        /// The refused value.
        value: u16,
    },
    /// A catalog, profile or preferences file could not be read.
    Read {
        /// The file that could not be read.
        path: PathBuf,
        /// What the file system classed the failure as, for a branch on it.
        kind: std::io::ErrorKind,
        /// The file system's own message.
        detail: String,
    },
    /// A catalog, profile or preferences file could not be parsed.
    Parse {
        /// The file that could not be parsed.
        path: PathBuf,
        /// The parser's own message.
        detail: String,
    },
    /// A profile names one thing twice in one of its lists.
    NamedTwice {
        /// The profile file.
        path: PathBuf,
        /// The list that holds the name twice.
        list: ProfileList,
        /// The name written twice.
        name: String,
    },
    /// An application file asks for a minimum version, which nothing checks.
    MinVersionNotSupported {
        /// The application file.
        path: PathBuf,
        /// The dependency whose version was asked for.
        app_id: AppId,
    },
    /// A catalog or profile file declares a format number this build does not read.
    Format {
        /// The file that declares the number.
        path: PathBuf,
        /// The number it declares.
        found: u32,
        /// The newest number this build reads for this kind of file.
        newest: u32,
    },
    /// Two files declare the same application identifier.
    DuplicateApplication {
        /// The identifier declared twice.
        app_id: AppId,
    },
    /// A profile, a dependency or a selection names an unknown application.
    UnknownApplication {
        /// The identifier that is not in the catalog.
        app_id: AppId,
    },
    /// A profile inherits from a profile the catalog does not have.
    UnknownProfile {
        /// The name that is not in the catalog, as it was written.
        name: String,
    },
    /// Profile inheritance forms a cycle.
    ProfileCycle {
        /// The profile names, in the order inheritance visited them. The chain is closed:
        /// the profile that starts the cycle is repeated last.
        chain: Vec<String>,
    },
    /// No installation order exists for the selected applications and their automatic
    /// dependencies.
    ///
    /// This is not a cycle. It is every application still waiting when no application was
    /// left whose dependencies were all placed, in alphabetical order. That set holds the
    /// applications on a cycle and also those that only depend on one, so a name in it is
    /// not necessarily in a cycle. It can hold a single name, for an application that
    /// depends on itself. Unlike [`CoreCause::ProfileCycle`], nothing here is closed or
    /// ordered by the dependencies.
    DependencyOrderImpossible {
        /// The applications that could not be placed, alphabetical.
        unorderable: Vec<String>,
    },
    /// The embedded catalog is missing a file it declares.
    MissingEmbeddedFile {
        /// The name of the missing file.
        name: String,
    },
    /// The embedded catalog holds no file under one of its directories.
    EmbeddedCatalogEmpty {
        /// The embedded directory that is empty: `apps` or `profiles`.
        directory: String,
    },
}

impl CoreError {
    /// The closed cause of this error, for a presentation layer to word.
    ///
    /// The match has no catch-all arm, so a new variant fails to compile here until it is
    /// given a cause.
    #[must_use]
    pub fn cause(&self) -> CoreCause {
        match self {
            Self::InvalidIdentifier {
                kind,
                value,
                reason,
            } => CoreCause::InvalidIdentifier {
                kind: *kind,
                value: value.clone(),
                reason: *reason,
            },
            Self::PriorityOutOfRange(value) => CoreCause::PriorityOutOfRange { value: *value },
            Self::Read { path, source } => CoreCause::Read {
                path: path.clone(),
                kind: source.kind(),
                detail: source.to_string(),
            },
            Self::Parse { path, source } => CoreCause::Parse {
                path: path.clone(),
                detail: source.to_string(),
            },
            Self::NamedTwice { path, list, name } => CoreCause::NamedTwice {
                path: path.clone(),
                list: *list,
                name: name.clone(),
            },
            Self::MinVersionNotSupported { path, app_id } => CoreCause::MinVersionNotSupported {
                path: path.clone(),
                app_id: app_id.clone(),
            },
            Self::Format {
                path,
                found,
                newest,
            } => CoreCause::Format {
                path: path.clone(),
                found: *found,
                newest: *newest,
            },
            Self::DuplicateApplication(app_id) => CoreCause::DuplicateApplication {
                app_id: app_id.clone(),
            },
            Self::UnknownApplication(app_id) => CoreCause::UnknownApplication {
                app_id: app_id.clone(),
            },
            Self::UnknownProfile(name) => CoreCause::UnknownProfile { name: name.clone() },
            Self::ProfileCycle(chain) => CoreCause::ProfileCycle {
                chain: split_chain(chain, PROFILE_CHAIN_SEPARATOR),
            },
            Self::DependencyCycle(unorderable) => CoreCause::DependencyOrderImpossible {
                unorderable: split_chain(unorderable, DEPENDENCY_CHAIN_SEPARATOR),
            },
            Self::MissingEmbeddedFile(name) => {
                CoreCause::MissingEmbeddedFile { name: name.clone() }
            }
            Self::EmbeddedCatalogEmpty(directory) => CoreCause::EmbeddedCatalogEmpty {
                directory: directory.clone(),
            },
        }
    }
}

/// Splits a chain the catalog joined with `separator`. Identifiers cannot contain the
/// separator, so the split gives back the names that were joined.
fn split_chain(chain: &str, separator: &str) -> Vec<String> {
    chain.split(separator).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::{CoreCause, CoreError, ProfileList};
    use crate::ids::{AppId, IdentifierKind, IdentifierRefusal};

    fn app(text: &str) -> AppId {
        AppId::new(text).unwrap()
    }

    /// One error per variant. The match gives each variant an index and has no wildcard, so a
    /// variant added to the enum stops this file compiling until the match has an arm for it. That
    /// is all the compiler forces: it does not force an entry in the list, and a variant with an
    /// arm but no entry is silently never exercised. The count is a hand-written literal, so
    /// keeping the guard whole takes two steps and the compiler holds only the first.
    fn every_error() -> Vec<CoreError> {
        const VARIANTS: usize = 14;
        fn index(error: &CoreError) -> usize {
            match error {
                CoreError::InvalidIdentifier { .. } => 0,
                CoreError::PriorityOutOfRange(_) => 1,
                CoreError::Read { .. } => 2,
                CoreError::Parse { .. } => 3,
                CoreError::DuplicateApplication(_) => 4,
                CoreError::UnknownApplication(_) => 5,
                CoreError::UnknownProfile(_) => 6,
                CoreError::ProfileCycle(_) => 7,
                CoreError::DependencyCycle(_) => 8,
                CoreError::MissingEmbeddedFile(_) => 9,
                CoreError::EmbeddedCatalogEmpty(_) => 10,
                CoreError::NamedTwice { .. } => 11,
                CoreError::MinVersionNotSupported { .. } => 12,
                CoreError::Format { .. } => 13,
            }
        }
        let errors = vec![
            CoreError::InvalidIdentifier {
                kind: IdentifierKind::Profile,
                value: "Bad".to_owned(),
                reason: IdentifierRefusal::ForbiddenCharacter,
            },
            CoreError::PriorityOutOfRange(0),
            CoreError::Read {
                path: PathBuf::from("a.toml"),
                source: std::io::Error::other("access denied"),
            },
            CoreError::Parse {
                path: PathBuf::from("b.toml"),
                source: "expected a table".into(),
            },
            CoreError::DuplicateApplication(app("chrome")),
            CoreError::UnknownApplication(app("vlc")),
            CoreError::UnknownProfile("office".to_owned()),
            CoreError::ProfileCycle("left -> right -> left".to_owned()),
            CoreError::DependencyCycle("a, b, c".to_owned()),
            CoreError::MissingEmbeddedFile("hosts.toml".to_owned()),
            CoreError::EmbeddedCatalogEmpty("profiles".to_owned()),
            CoreError::NamedTwice {
                path: PathBuf::from("c.toml"),
                list: ProfileList::Parent,
                name: "base".to_owned(),
            },
            CoreError::MinVersionNotSupported {
                path: PathBuf::from("d.toml"),
                app_id: app("git"),
            },
            CoreError::Format {
                path: PathBuf::from("e.toml"),
                found: 3,
                newest: 2,
            },
        ];
        let covered: BTreeSet<usize> = errors.iter().map(index).collect();
        assert_eq!(covered.len(), VARIANTS);
        errors
    }

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn every_error_maps_to_its_own_cause() {
        let expected = vec![
            CoreCause::InvalidIdentifier {
                kind: IdentifierKind::Profile,
                value: "Bad".to_owned(),
                reason: IdentifierRefusal::ForbiddenCharacter,
            },
            CoreCause::PriorityOutOfRange { value: 0 },
            CoreCause::Read {
                path: PathBuf::from("a.toml"),
                kind: std::io::ErrorKind::Other,
                detail: "access denied".to_owned(),
            },
            CoreCause::Parse {
                path: PathBuf::from("b.toml"),
                detail: "expected a table".to_owned(),
            },
            CoreCause::DuplicateApplication {
                app_id: app("chrome"),
            },
            CoreCause::UnknownApplication { app_id: app("vlc") },
            CoreCause::UnknownProfile {
                name: "office".to_owned(),
            },
            CoreCause::ProfileCycle {
                chain: names(&["left", "right", "left"]),
            },
            CoreCause::DependencyOrderImpossible {
                unorderable: names(&["a", "b", "c"]),
            },
            CoreCause::MissingEmbeddedFile {
                name: "hosts.toml".to_owned(),
            },
            CoreCause::EmbeddedCatalogEmpty {
                directory: "profiles".to_owned(),
            },
            CoreCause::NamedTwice {
                path: PathBuf::from("c.toml"),
                list: ProfileList::Parent,
                name: "base".to_owned(),
            },
            CoreCause::MinVersionNotSupported {
                path: PathBuf::from("d.toml"),
                app_id: app("git"),
            },
            CoreCause::Format {
                path: PathBuf::from("e.toml"),
                found: 3,
                newest: 2,
            },
        ];
        let causes: Vec<CoreCause> = every_error().iter().map(CoreError::cause).collect();
        assert_eq!(causes, expected);
    }

    #[test]
    fn the_dependency_message_claims_only_what_the_payload_proves() {
        assert_eq!(
            CoreError::DependencyCycle("a, b".to_owned()).to_string(),
            "application dependencies cannot be ordered; a cycle involves some of a, b"
        );
    }

    #[test]
    fn a_cause_is_clone_and_eq() {
        let cause = CoreError::PriorityOutOfRange(7).cause();
        let copy = cause.clone();
        assert_eq!(cause, copy);
        assert_ne!(cause, CoreError::PriorityOutOfRange(8).cause());
    }
}
