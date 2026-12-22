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

//! The files a listing could not read, as a `--json` document carries them.
//!
//! A listing that reads the receipts folder can meet a file it cannot read. The exit code says
//! so (`Exit::for_answer`), and this module is the other half: the document names each such
//! file and why, so that a reader of the document alone does not mistake a short list for a
//! complete one.
//!
//! The cause is typed and never a sentence. A sentence would be in the run's language, and a
//! machine reader must not depend on it. The convention is the one of the detection failures
//! (`DetectionFailure` in `winforge-core`): a `kind` discriminant, and where the cause is a
//! foreign error, a `detail` field holding that error's own message untranslated. That message
//! cannot be branched on, so a failed read also carries its kind, `io_kind`.

use std::io::ErrorKind;
use std::path::Path;

use serde::Serialize;
use winforge_engine::{EngineCause, EngineError};

/// The key the entry sits under, beside `format` and the payload's own key.
pub(crate) const KEY: &str = "unreadable";

/// `ERROR_SHARING_VIOLATION`: another program holds the file and does not share it.
const SHARING_VIOLATION: i32 = 32;
/// `ERROR_LOCK_VIOLATION`: another program holds a lock on the bytes being read.
const LOCK_VIOLATION: i32 = 33;

/// One file that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct UnreadableFile {
    /// The file, as the run saw it.
    path: String,
    /// Why it could not be read.
    cause: UnreadableCause,
}

impl UnreadableFile {
    /// The file at `path` that failed with `error`.
    pub(crate) fn new(path: &Path, error: &EngineError) -> Self {
        Self {
            // Lossy on purpose: a path that is not valid text must still be named, and a
            // serializer would refuse it and lose the whole document.
            path: path.to_string_lossy().into_owned(),
            cause: UnreadableCause::of(error),
        }
    }
}

/// Why a receipt or a resume state could not be read, as data.
///
/// Reading one of these files can only end in four ways, one variant each. Every other cause the
/// engine knows is a failure of something this read does not do (a download, a spawn, a plan):
/// they are named one by one in [`UnreadableCause::of`], with no wildcard, so that a cause added
/// to the engine stops that match compiling and is decided here, not absorbed by `Other`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum UnreadableCause {
    /// The file could not be opened or read.
    Io {
        /// The operating system's own message. For a file that is not valid text it is the
        /// standard library's own English.
        detail: String,
        /// What kind of failure it was, for a reader that cannot branch on a message.
        io_kind: IoKind,
    },
    /// The file is not the JSON this build expects.
    Json {
        /// The line the JSON library stopped at, 1 first; 0 when the failure is not about
        /// the text.
        line: usize,
        /// The column the JSON library stopped at, 1 first; 0 when the failure is not about
        /// the text.
        column: usize,
        /// The JSON library's own message.
        detail: String,
    },
    /// A receipt written in a format this build does not read.
    ReceiptFormat {
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },
    /// A resume state written in a format this build does not read.
    ResumeFormat {
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },
    /// A cause that reading one of these files does not produce today.
    Other {
        /// The engine's own English description of it.
        detail: String,
    },
}

/// The kinds of failed read a reader may act on differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum IoKind {
    /// The file is not there.
    NotFound,
    /// The system refused access.
    PermissionDenied,
    /// Another program holds the file.
    InUse,
    /// The file is not valid text.
    InvalidData,
    /// Any other failure.
    Other,
}

impl IoKind {
    /// The kind of the failure inside `error`, or `Other` when `error` is not a failed read.
    fn of(error: &EngineError) -> Self {
        let EngineError::Io { source, .. } = error else {
            return Self::Other;
        };
        // The two codes of Windows come first: the standard library gives neither a stable
        // kind of its own.
        let code = source.raw_os_error();
        let held = code == Some(SHARING_VIOLATION) || code == Some(LOCK_VIOLATION);
        if cfg!(windows) && held {
            return Self::InUse;
        }
        match source.kind() {
            ErrorKind::NotFound => Self::NotFound,
            ErrorKind::PermissionDenied => Self::PermissionDenied,
            ErrorKind::InvalidData => Self::InvalidData,
            _ => Self::Other,
        }
    }
}

impl UnreadableCause {
    /// The cause of `error`, as data.
    fn of(error: &EngineError) -> Self {
        match error.cause() {
            EngineCause::Io { detail, .. } => Self::Io {
                detail,
                io_kind: IoKind::of(error),
            },
            EngineCause::Json {
                line,
                column,
                detail,
                ..
            } => Self::Json {
                line,
                column,
                detail,
            },
            EngineCause::ReceiptFormat {
                found, expected, ..
            } => Self::ReceiptFormat { found, expected },
            EngineCause::ResumeFormat {
                found, expected, ..
            } => Self::ResumeFormat { found, expected },
            // Named one by one, never `_`: see the type's documentation.
            EngineCause::Core { .. }
            | EngineCause::InvalidUrl { .. }
            | EngineCause::HostNotAllowed { .. }
            | EngineCause::InsecureUrl { .. }
            | EngineCause::TooManyRedirects { .. }
            | EngineCause::HttpStatus { .. }
            | EngineCause::Network { .. }
            | EngineCause::NotAnInstaller { .. }
            | EngineCause::TooLarge { .. }
            | EngineCause::DigestMismatch { .. }
            | EngineCause::ArtifactChanged(_)
            | EngineCause::ToolMissing { .. }
            | EngineCause::Spawn { .. }
            | EngineCause::Timeout { .. }
            | EngineCause::CannotRunUnattended { .. }
            | EngineCause::NoDriver { .. }
            | EngineCause::MissingArtifact { .. }
            | EngineCause::UpgradeNotSupported { .. }
            | EngineCause::MixedOperationKinds { .. }
            | EngineCause::UpdateSourceNotWinget { .. }
            | EngineCause::Inventory { .. } => Self::Other {
                detail: error.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use winforge_engine::receipts::read_receipt;
    use winforge_engine::{EngineError, IoAction};

    use super::UnreadableFile;

    fn json_error() -> EngineError {
        EngineError::Json {
            path: PathBuf::from("a.json"),
            source: serde_json::from_str::<serde_json::Value>("nope").unwrap_err(),
        }
    }

    #[test]
    fn a_file_that_is_not_json_is_typed_as_json_with_its_position_and_message() {
        let file = UnreadableFile::new(Path::new("a.json"), &json_error());
        let value = serde_json::to_value(&file).unwrap();
        assert_eq!(value["path"], "a.json");
        assert_eq!(value["cause"]["kind"], "json");
        assert_eq!(value["cause"]["line"], 1);
        assert!(
            value["cause"]["detail"]
                .as_str()
                .is_some_and(|text| !text.is_empty())
        );
    }

    #[test]
    fn a_file_the_system_refused_is_typed_as_io_with_the_system_message() {
        let error = EngineError::Io {
            action: winforge_engine::IoAction::Read,
            path: PathBuf::from("a.json"),
            source: std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access refused"),
        };
        let value = serde_json::to_value(UnreadableFile::new(Path::new("a.json"), &error)).unwrap();
        assert_eq!(value["cause"]["kind"], "io");
        assert!(
            value["cause"]["detail"]
                .as_str()
                .is_some_and(|text| text.contains("access refused"))
        );
    }

    /// The `io_kind` given to a receipt the engine really failed to read, read the way the
    /// listing reads it.
    fn io_kind_of_a_refused_read(path: &Path) -> serde_json::Value {
        let error = read_receipt(path).unwrap_err();
        let value = serde_json::to_value(UnreadableFile::new(path, &error)).unwrap();
        assert_eq!(value["cause"]["kind"], "io", "{error}");
        value["cause"]["io_kind"].clone()
    }

    /// The `io_kind` given to a failed read whose system error is of `kind`.
    fn io_kind_of_a_built_error(kind: std::io::ErrorKind) -> serde_json::Value {
        let error = EngineError::Io {
            action: IoAction::Read,
            path: PathBuf::from("a.json"),
            source: std::io::Error::from(kind),
        };
        let value = serde_json::to_value(UnreadableFile::new(Path::new("a.json"), &error)).unwrap();
        value["cause"]["io_kind"].clone()
    }

    #[cfg(windows)]
    #[test]
    fn a_receipt_another_handle_holds_without_sharing_is_in_use() {
        use std::io::Write;
        use std::os::windows::fs::OpenOptionsExt;

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.json");
        // Created by the holder itself: a scanner may still hold a file that was written,
        // closed and opened again.
        let mut holder = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        holder.write_all(b"{}").unwrap();
        assert_eq!(io_kind_of_a_refused_read(&path), "in_use");
    }

    #[cfg(windows)]
    #[test]
    fn a_receipt_that_opens_but_is_locked_by_another_handle_is_in_use() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.json");
        std::fs::write(&path, "{}").unwrap();
        let holder = std::fs::File::open(&path).unwrap();
        holder.lock().unwrap();
        assert_eq!(io_kind_of_a_refused_read(&path), "in_use");
    }

    #[test]
    fn a_receipt_that_is_not_text_is_invalid_data() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.json");
        std::fs::write(&path, [0xFF, 0xFE, 0x00]).unwrap();
        assert_eq!(io_kind_of_a_refused_read(&path), "invalid_data");
    }

    #[test]
    fn a_missing_file_a_refused_one_and_any_other_failure_are_told_apart() {
        use std::io::ErrorKind;

        assert_eq!(io_kind_of_a_built_error(ErrorKind::NotFound), "not_found");
        assert_eq!(
            io_kind_of_a_built_error(ErrorKind::PermissionDenied),
            "permission_denied"
        );
        assert_eq!(io_kind_of_a_built_error(ErrorKind::TimedOut), "other");
    }

    #[test]
    fn a_receipt_and_a_resume_state_from_a_later_build_are_two_kinds_with_both_numbers() {
        let receipt = EngineError::ReceiptFormat {
            path: PathBuf::from("a.json"),
            found: 99,
            expected: 2,
        };
        let resume = EngineError::ResumeFormat {
            path: PathBuf::from("a.resume.json"),
            found: 98,
            expected: 1,
        };
        let receipt = serde_json::to_value(UnreadableFile::new(Path::new("a.json"), &receipt));
        let resume = serde_json::to_value(UnreadableFile::new(Path::new("a.resume.json"), &resume));
        let (receipt, resume) = (receipt.unwrap(), resume.unwrap());
        assert_eq!(receipt["cause"]["kind"], "receipt_format");
        assert_eq!(receipt["cause"]["found"], 99);
        assert_eq!(receipt["cause"]["expected"], 2);
        assert_eq!(resume["cause"]["kind"], "resume_format");
        assert_eq!(resume["cause"]["found"], 98);
        assert_eq!(resume["cause"]["expected"], 1);
    }

    #[test]
    fn a_cause_that_reading_does_not_produce_is_other_with_the_engine_description() {
        let error = EngineError::Inventory("registry gone".to_owned());
        let value = serde_json::to_value(UnreadableFile::new(Path::new("a.json"), &error)).unwrap();
        assert_eq!(value["cause"]["kind"], "other");
        assert!(
            value["cause"]["detail"]
                .as_str()
                .is_some_and(|text| text.contains("registry gone"))
        );
    }
}
