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

//! The errors this crate reports.

use thiserror::Error;
use winforge_core::detection::DetectionFailure;

/// Why a lookup could not be carried out.
#[derive(Debug, Error)]
pub enum DetectError {
    /// The inventory was used on a host that is not Windows.
    #[error("this inventory reads the Windows registry and only works on Windows")]
    UnsupportedPlatform,
    /// A registry key could not be read for a reason other than being absent.
    #[error("could not read the registry key {key}: {message}")]
    Registry {
        /// The key, with its hive.
        key: String,
        /// What the system said.
        message: String,
    },
    /// None of the uninstall registry locations could be read.
    #[error("no uninstall registry location could be read: {details}")]
    NoUninstallRegistry {
        /// What went wrong at each location.
        details: String,
    },
    /// An environment variable needed to resolve a known folder is not set.
    #[error("the environment variable {name} is not set")]
    MissingEnvironment {
        /// The variable name.
        name: String,
    },
}

impl From<&DetectError> for DetectionFailure {
    /// Keeps the cause of a lookup that failed as a typed failure, so that the
    /// presentation layer can translate the known ones.
    fn from(error: &DetectError) -> Self {
        match error {
            DetectError::Registry { key, message } => Self::RegistryUnreadable {
                key: key.clone(),
                detail: message.clone(),
            },
            DetectError::MissingEnvironment { name } => Self::MissingEnvironment {
                variable: name.clone(),
            },
            DetectError::UnsupportedPlatform => Self::UnsupportedPlatform,
            DetectError::NoUninstallRegistry { .. } => Self::lookup_failed(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::detection::DetectionFailure;

    use super::DetectError;

    #[test]
    fn known_causes_stay_typed_and_the_rest_keep_their_words() {
        let missing = DetectError::MissingEnvironment {
            name: "ProgramData".to_owned(),
        };
        assert_eq!(
            DetectionFailure::from(&missing),
            DetectionFailure::MissingEnvironment {
                variable: "ProgramData".to_owned()
            }
        );
        let registry = DetectError::Registry {
            key: "HKLM\\X".to_owned(),
            message: "access denied".to_owned(),
        };
        assert!(matches!(
            DetectionFailure::from(&registry),
            DetectionFailure::RegistryUnreadable { .. }
        ));
        assert_eq!(
            DetectionFailure::from(&DetectError::UnsupportedPlatform),
            DetectionFailure::UnsupportedPlatform
        );
        assert!(matches!(
            DetectionFailure::from(&DetectError::NoUninstallRegistry {
                details: "no uninstall key".to_owned()
            }),
            DetectionFailure::Other { .. }
        ));
    }
}
