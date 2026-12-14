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

//! The error type this crate returns.

use std::fmt;
use std::path::{Path, PathBuf};

use winforge_core::error::{CoreCause, CoreError};
use winforge_core::ids::AppId;
use winforge_core::install::UnattendedObstacle;
use winforge_core::plan::MIN_RESUME_FORMAT;
use winforge_core::receipt::MIN_RECEIPT_FORMAT;
use winforge_core::source::{Sha256Digest, SourceKind};

use crate::verify::InstallerRefusal;

/// Result of a fallible engine operation.
pub type Result<T> = std::result::Result<T, EngineError>;

/// What an installer was when it was saved and what it is now, as carried by
/// [`EngineError::ArtifactChanged`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactChange {
    /// The saved file.
    pub path: PathBuf,
    /// The digest recorded when it was written.
    pub recorded: Sha256Digest,
    /// The digest of the file as it is now.
    pub actual: Sha256Digest,
}

/// A program the engine depends on, as named by [`EngineError::ToolMissing`].
///
/// The `Display` text is the name the engine's messages have always used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RequiredTool {
    /// The Windows Package Manager.
    Winget,
    /// Chocolatey.
    Choco,
    /// The uninstall program a receipt recorded for an application.
    Uninstaller,
}

impl fmt::Display for RequiredTool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Winget => "winget",
            Self::Choco => "choco",
            Self::Uninstaller => "the uninstaller",
        })
    }
}

/// What the engine was doing to a file or a folder when it failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IoAction {
    /// Creating a folder.
    Create,
    /// Moving a finished file into place.
    Save,
    /// Writing a file.
    Write,
    /// Listing a folder.
    List,
    /// Renaming a file to mark it as done.
    MarkDone,
    /// Reading a file.
    Read,
    /// Duplicating a file handle so two streams can write to it.
    Share,
    /// Opening a file.
    Open,
}

/// The cause for a file system failure met while doing `action` to `path`.
fn io_cause(action: IoAction, path: &Path, source: &std::io::Error) -> EngineCause {
    EngineCause::Io {
        action,
        path: path.to_path_buf(),
        kind: source.kind(),
        detail: source.to_string(),
    }
}

/// The cause for a JSON file that could not be parsed.
fn json_cause(path: &Path, source: &serde_json::Error) -> EngineCause {
    EngineCause::Json {
        path: path.to_path_buf(),
        line: source.line(),
        column: source.column(),
        detail: source.to_string(),
    }
}

/// The cause for a program that could not be started.
fn spawn_cause(program: &str, source: &std::io::Error) -> EngineCause {
    EngineCause::Spawn {
        program: program.to_owned(),
        kind: source.kind(),
        detail: source.to_string(),
    }
}

/// Where a refused address came from, when a redirect led to it.
///
/// A refusal that no redirect led to carries no origin at all, so its shape and its wording are
/// those of a declared address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectOrigin {
    /// The address the catalog declared, as the catalog wrote it. It is this project's own text,
    /// not a value a server minted, so its query is kept to let a reader recognise the entry.
    pub declared: String,
    /// The address that redirected to the refused one, when that is not the declared address
    /// itself, that is after two or more redirects. Server-minted, so it never holds a query or
    /// userinfo: it is the text of a `Target`, never a raw `Location` header.
    pub via: Option<String>,
}

/// The cause for a host outside the allowlist.
fn refused_host(host: &str, url: &str, redirect: Option<&RedirectOrigin>) -> EngineCause {
    EngineCause::HostNotAllowed {
        host: host.to_owned(),
        url: url.to_owned(),
        redirect: redirect.cloned(),
    }
}

/// The URL of a refused address as the log has always written it: the address itself, or the
/// declared address and what led from it to the refused one.
struct RedirectedUrl<'a>(Option<&'a RedirectOrigin>, &'a str);

impl fmt::Display for RedirectedUrl<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(RedirectOrigin {
                declared,
                via: None,
            }) => write!(f, "{declared}, through a redirect to {}", self.1),
            Some(RedirectOrigin {
                declared,
                via: Some(via),
            }) => write!(f, "{declared}, through a redirect from {via} to {}", self.1),
            None => f.write_str(self.1),
        }
    }
}

/// The origin of a refused address as a parenthetical after it: nothing for a direct address,
/// otherwise the declared address and what led from it to the refused one.
struct RedirectSuffix<'a>(Option<&'a RedirectOrigin>, &'a str);

impl fmt::Display for RedirectSuffix<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(_) => write!(f, " (from {})", RedirectedUrl(self.0, self.1)),
            None => Ok(()),
        }
    }
}

/// The English words for an action on a path, for logs and for [`EngineError`]'s `Display`.
struct IoContext<'a>(IoAction, &'a Path);

impl fmt::Display for IoContext<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.1.display();
        match self.0 {
            IoAction::Create => write!(f, "cannot create {path}"),
            IoAction::Save => write!(f, "cannot save {path}"),
            IoAction::Write => write!(f, "cannot write {path}"),
            IoAction::List => write!(f, "cannot list {path}"),
            IoAction::MarkDone => write!(f, "cannot mark {path} as done"),
            IoAction::Read => write!(f, "cannot read {path}"),
            IoAction::Share => write!(f, "cannot share {path}"),
            IoAction::Open => write!(f, "cannot open {path}"),
        }
    }
}

/// Why a download URL was refused before any request was made.
///
/// The `Display` text is English, for logs and maintainers; what a person reads is chosen
/// by the presentation crates from the variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UrlRefusal {
    /// There is no `scheme://` in front.
    NoScheme,
    /// The scheme is neither http nor https.
    UnsupportedScheme,
    /// The URL carries a user name.
    UserInfo,
    /// The host is an IPv6 address.
    Ipv6Host,
    /// The port is not a number from 0 to 65535.
    InvalidPort,
    /// There is no host.
    NoHost,
}

impl fmt::Display for UrlRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoScheme => "no scheme",
            Self::UnsupportedScheme => "only http and https are supported",
            Self::UserInfo => "a user name in the URL is not accepted",
            Self::Ipv6Host => "an IPv6 address is not accepted",
            Self::InvalidPort => "invalid port",
            Self::NoHost => "no host",
        })
    }
}

/// Anything that can stop a plan, a download, an installation or a removal.
///
/// The `Display` text is English, for logs and maintainers. What a person reads is chosen
/// by the presentation crates from [`EngineError::cause`].
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The catalog refused the request: an unknown application, a dependency cycle.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// A file or a folder could not be read or written.
    #[error("{}: {source}", IoContext(*.action, .path))]
    Io {
        /// What was being done.
        action: IoAction,
        /// The file or folder concerned.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },

    /// A receipt or a resume state could not be turned into JSON or read back.
    #[error("cannot process {path}: {source}")]
    Json {
        /// The file concerned.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: serde_json::Error,
    },

    /// A URL could not be understood.
    #[error("invalid download URL {url:?}: {reason}")]
    InvalidUrl {
        /// The text that was refused.
        url: String,
        /// Why.
        reason: UrlRefusal,
    },

    /// A URL names a host outside the allowlist, possibly through a redirect.
    #[error(
        "download refused: host {host} is not in the allowlist (from {})",
        RedirectedUrl(.redirect.as_ref(), .url)
    )]
    HostNotAllowed {
        /// The host that was refused.
        host: String,
        /// The one URL that named it: the address the download was redirected to when
        /// `redirect` is set.
        url: String,
        /// Where `url` came from, when a redirect led to it.
        redirect: Option<RedirectOrigin>,
    },

    /// A URL uses plain HTTP while the options require HTTPS.
    #[error(
        "download refused: {url} is not HTTPS{}",
        RedirectSuffix(.redirect.as_ref(), .url)
    )]
    InsecureUrl {
        /// The URL that was refused.
        url: String,
        /// Where `url` came from, when a redirect led to it.
        redirect: Option<RedirectOrigin>,
    },

    /// The server redirected more often than the options allow.
    #[error("download refused: more than {limit} redirects from {url}")]
    TooManyRedirects {
        /// The URL the download started from.
        url: String,
        /// The limit that was exceeded.
        limit: u32,
    },

    /// The server answered with a status that is not a success.
    #[error("the server answered HTTP {status} for {url}")]
    HttpStatus {
        /// The URL requested.
        url: String,
        /// The status it answered with.
        status: u16,
    },

    /// The request itself failed: name resolution, connection, TLS, a broken transfer.
    #[error("cannot download {url}: {message}")]
    Network {
        /// The URL requested.
        url: String,
        /// What the transport said.
        message: String,
    },

    /// What was downloaded is not a Windows installer.
    #[error("{url} did not serve an installer: {refusal}")]
    NotAnInstaller {
        /// The URL requested.
        url: String,
        /// What was found instead.
        refusal: InstallerRefusal,
    },

    /// The download is larger than the options allow.
    #[error("download refused: {url} is larger than {limit} bytes")]
    TooLarge {
        /// The URL requested.
        url: String,
        /// The limit that was exceeded.
        limit: u64,
    },

    /// The downloaded bytes do not have the digest the catalog pins.
    #[error("SHA256 mismatch for {url}: the catalog pins {expected} but the download is {actual}")]
    DigestMismatch {
        /// The URL requested.
        url: String,
        /// The digest the catalog pins.
        expected: Sha256Digest,
        /// The digest of what arrived.
        actual: Sha256Digest,
    },

    /// An installer that was saved and recorded no longer has the bytes it had.
    ///
    /// Boxed so that the error stays small enough to be returned by value: two digests and a
    /// path would make it the largest variant.
    #[error(
        "{} changed after it was saved: it was {} and is now {}, so it is not run",
        .0.path.display(),
        .0.recorded,
        .0.actual
    )]
    ArtifactChanged(Box<ArtifactChange>),

    /// A program the operation needs is not on this computer.
    #[error("{tool} is not installed or not on the PATH")]
    ToolMissing {
        /// The program.
        tool: RequiredTool,
    },

    /// A program could not be started.
    #[error("cannot start {program}: {source}")]
    Spawn {
        /// The program.
        program: String,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },

    /// A program ran for longer than the options allow and was stopped.
    #[error("{program} did not finish within {seconds} seconds and was stopped")]
    Timeout {
        /// The program.
        program: String,
        /// The limit, in seconds.
        seconds: u64,
    },

    /// The installer cannot be run without a window.
    #[error("{app_id} cannot be installed unattended: {obstacle}")]
    CannotRunUnattended {
        /// The application.
        app_id: AppId,
        /// What is in the way.
        obstacle: UnattendedObstacle,
    },

    /// A receipt was written in a format this build does not read.
    #[error("{path} was written in receipt format {found}, and this build reads formats {min} to {expected}", min = MIN_RECEIPT_FORMAT)]
    ReceiptFormat {
        /// The file that was read.
        path: PathBuf,
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },

    /// A resume state was written in a format this build does not read.
    #[error("{path} was written in resume state format {found}, and this build reads formats {min} to {expected}", min = MIN_RESUME_FORMAT)]
    ResumeFormat {
        /// The file that was read.
        path: PathBuf,
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },

    /// No driver is registered for the source the plan chose.
    #[error("no installer driver handles the {source_kind} source")]
    NoDriver {
        /// The source kind.
        source_kind: SourceKind,
    },

    /// The operation needs a downloaded artifact and there is none.
    #[error("no downloaded installer is available for {0}")]
    MissingArtifact(AppId),

    /// The driver for the source does not know how to carry out an update.
    #[error("the {source_kind} source cannot carry out an update")]
    UpgradeNotSupported {
        /// The source kind.
        source_kind: SourceKind,
    },

    /// A plan holds operations of more than one kind. The whole plan is refused and nothing
    /// runs, because a mixed plan must not half-run.
    #[error(
        "the plan mixes operation kinds: the operation for {app_id} is not the same kind as the \
         first one"
    )]
    MixedOperationKinds {
        /// The first application whose operation differs from the first operation's kind.
        app_id: AppId,
    },

    /// An update operation names a source other than winget. An update goes through winget
    /// only: any other source would download and run a vendor installer.
    #[error("the update for {app_id} does not go through winget, and only winget can update")]
    UpdateSourceNotWinget {
        /// The first application whose update operation has another source.
        app_id: AppId,
    },

    /// The inventory could not be read.
    #[error("cannot read what is installed: {0}")]
    Inventory(String),
}

impl EngineError {
    /// Wraps an I/O error with what was being done and to which path.
    pub(crate) fn io(action: IoAction, path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.into(),
            source,
        }
    }

    /// The closed cause of this error, for a presentation layer to word.
    ///
    /// The match has no catch-all arm, so a new variant fails to compile here until it is
    /// given a cause.
    #[must_use]
    pub fn cause(&self) -> EngineCause {
        match self {
            Self::Core(error) => EngineCause::Core {
                cause: error.cause(),
            },
            Self::Io {
                action,
                path,
                source,
            } => io_cause(*action, path, source),
            Self::Json { path, source } => json_cause(path, source),
            Self::InvalidUrl { url, reason } => EngineCause::InvalidUrl {
                url: url.clone(),
                reason: *reason,
            },
            Self::HostNotAllowed {
                host,
                url,
                redirect,
            } => refused_host(host, url, redirect.as_ref()),
            Self::InsecureUrl { url, redirect } => EngineCause::InsecureUrl {
                url: url.clone(),
                redirect: redirect.clone(),
            },
            Self::TooManyRedirects { url, limit } => EngineCause::TooManyRedirects {
                url: url.clone(),
                limit: *limit,
            },
            Self::HttpStatus { url, status } => EngineCause::HttpStatus {
                url: url.clone(),
                status: *status,
            },
            Self::Network { url, message } => EngineCause::Network {
                url: url.clone(),
                detail: message.clone(),
            },
            Self::NotAnInstaller { url, refusal } => EngineCause::NotAnInstaller {
                url: url.clone(),
                refusal: refusal.clone(),
            },
            Self::TooLarge { url, limit } => EngineCause::TooLarge {
                url: url.clone(),
                limit: *limit,
            },
            Self::DigestMismatch {
                url,
                expected,
                actual,
            } => EngineCause::DigestMismatch {
                url: url.clone(),
                expected: *expected,
                actual: *actual,
            },
            Self::ArtifactChanged(change) => EngineCause::ArtifactChanged(change.clone()),
            Self::ToolMissing { tool } => EngineCause::ToolMissing { tool: *tool },
            Self::Spawn { program, source } => spawn_cause(program, source),
            Self::Timeout { program, seconds } => EngineCause::Timeout {
                program: program.clone(),
                seconds: *seconds,
            },
            Self::CannotRunUnattended { app_id, obstacle } => EngineCause::CannotRunUnattended {
                app_id: app_id.clone(),
                obstacle: *obstacle,
            },
            Self::ReceiptFormat {
                path,
                found,
                expected,
            } => EngineCause::ReceiptFormat {
                path: path.clone(),
                found: *found,
                expected: *expected,
            },
            Self::ResumeFormat {
                path,
                found,
                expected,
            } => EngineCause::ResumeFormat {
                path: path.clone(),
                found: *found,
                expected: *expected,
            },
            Self::NoDriver { source_kind } => EngineCause::NoDriver {
                source_kind: *source_kind,
            },
            Self::MissingArtifact(app_id) => EngineCause::MissingArtifact {
                app_id: app_id.clone(),
            },
            Self::UpgradeNotSupported { source_kind } => EngineCause::UpgradeNotSupported {
                source_kind: *source_kind,
            },
            Self::MixedOperationKinds { app_id } => EngineCause::MixedOperationKinds {
                app_id: app_id.clone(),
            },
            Self::UpdateSourceNotWinget { app_id } => EngineCause::UpdateSourceNotWinget {
                app_id: app_id.clone(),
            },
            Self::Inventory(detail) => EngineCause::Inventory {
                detail: detail.clone(),
            },
        }
    }
}

/// What went wrong, as data and without a sentence.
///
/// This is what a presentation layer chooses its words from: one variant per
/// [`EngineError`] variant, carrying typed fields. It is `Clone` and `Eq`, so it can travel
/// inside types that derive them. Where the cause is a foreign error (the file system, the
/// JSON parser, the transport), `detail` holds that error's own message, which stays as
/// its author wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineCause {
    /// The catalog refused the request.
    Core {
        /// The catalog's own cause.
        cause: CoreCause,
    },
    /// A file or a folder could not be read or written.
    Io {
        /// What was being done.
        action: IoAction,
        /// The file or folder concerned.
        path: PathBuf,
        /// What the operating system classed the failure as, for a branch on it.
        kind: std::io::ErrorKind,
        /// The operating system's own message.
        detail: String,
    },
    /// A receipt or a resume state could not be turned into JSON or read back.
    Json {
        /// The file concerned.
        path: PathBuf,
        /// The line the JSON library stopped at, 1 first; 0 when the failure is not about
        /// the text.
        line: usize,
        /// The column the JSON library stopped at, 1 first; 0 when the failure is not about
        /// the text.
        column: usize,
        /// The JSON library's own message.
        detail: String,
    },
    /// A URL could not be understood.
    InvalidUrl {
        /// The text that was refused.
        url: String,
        /// Why.
        reason: UrlRefusal,
    },
    /// A URL names a host outside the allowlist.
    HostNotAllowed {
        /// The host that was refused.
        host: String,
        /// The one URL that named it: the address the download was redirected to when
        /// `redirect` is set.
        url: String,
        /// Where `url` came from, when a redirect led to it.
        redirect: Option<RedirectOrigin>,
    },
    /// A URL uses plain HTTP while the options require HTTPS.
    InsecureUrl {
        /// The URL that was refused.
        url: String,
        /// Where `url` came from, when a redirect led to it.
        redirect: Option<RedirectOrigin>,
    },
    /// The server redirected more often than the options allow.
    TooManyRedirects {
        /// The URL the download started from.
        url: String,
        /// The limit that was exceeded.
        limit: u32,
    },
    /// The server answered with a status that is not a success.
    HttpStatus {
        /// The URL requested.
        url: String,
        /// The status it answered with.
        status: u16,
    },
    /// The request itself failed.
    Network {
        /// The URL requested.
        url: String,
        /// What the transport said.
        detail: String,
    },
    /// What was downloaded is not a Windows installer.
    NotAnInstaller {
        /// The URL requested.
        url: String,
        /// What was found instead.
        refusal: InstallerRefusal,
    },
    /// The download is larger than the options allow.
    TooLarge {
        /// The URL requested.
        url: String,
        /// The limit that was exceeded, in bytes.
        limit: u64,
    },
    /// The downloaded bytes do not have the digest the catalog pins.
    DigestMismatch {
        /// The URL requested.
        url: String,
        /// The digest the catalog pins.
        expected: Sha256Digest,
        /// The digest of what arrived.
        actual: Sha256Digest,
    },
    /// An installer that was saved and recorded no longer has the bytes it had.
    ArtifactChanged(Box<ArtifactChange>),
    /// A program the operation needs is not on this computer.
    ToolMissing {
        /// The program.
        tool: RequiredTool,
    },
    /// A program could not be started.
    Spawn {
        /// The program.
        program: String,
        /// What the operating system classed the failure as, for a branch on it.
        kind: std::io::ErrorKind,
        /// The operating system's own message.
        detail: String,
    },
    /// A program ran for longer than the options allow and was stopped.
    Timeout {
        /// The program.
        program: String,
        /// The limit, in seconds.
        seconds: u64,
    },
    /// The installer cannot be run without a window.
    CannotRunUnattended {
        /// The application.
        app_id: AppId,
        /// What is in the way.
        obstacle: UnattendedObstacle,
    },
    /// A receipt was written in a format this build does not read.
    ReceiptFormat {
        /// The file that was read.
        path: PathBuf,
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },
    /// A resume state was written in a format this build does not read.
    ResumeFormat {
        /// The file that was read.
        path: PathBuf,
        /// The format the file declares.
        found: u32,
        /// The format this build writes and reads.
        expected: u32,
    },
    /// No driver is registered for the source the plan chose.
    NoDriver {
        /// The source kind.
        source_kind: SourceKind,
    },
    /// The operation needs a downloaded artifact and there is none.
    MissingArtifact {
        /// The application.
        app_id: AppId,
    },
    /// The driver for the source does not know how to carry out an update.
    UpgradeNotSupported {
        /// The source kind.
        source_kind: SourceKind,
    },
    /// A plan holds operations of more than one kind.
    MixedOperationKinds {
        /// The first application whose operation differs from the first operation's kind.
        app_id: AppId,
    },
    /// An update operation names a source other than winget.
    UpdateSourceNotWinget {
        /// The first application whose update operation has another source.
        app_id: AppId,
    },
    /// The inventory could not be read.
    Inventory {
        /// What the inventory reader said.
        detail: String,
    },
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use winforge_core::error::{CoreCause, CoreError};
    use winforge_core::ids::AppId;
    use winforge_core::install::UnattendedObstacle;
    use winforge_core::source::{Sha256Digest, SourceKind};

    use super::{
        ArtifactChange, EngineCause, EngineError, IoAction, RedirectOrigin, RequiredTool,
        UrlRefusal,
    };
    use crate::verify::{ContentKind, InstallerRefusal};

    fn app(text: &str) -> AppId {
        AppId::new(text).unwrap()
    }

    fn changed() -> ArtifactChange {
        ArtifactChange {
            path: PathBuf::from("setup.exe"),
            recorded: digest(1),
            actual: digest(2),
        }
    }

    fn digest(byte: u8) -> Sha256Digest {
        Sha256Digest::from_bytes([byte; 32])
    }

    fn denied() -> std::io::Error {
        std::io::Error::other("access denied")
    }

    fn url() -> String {
        "https://example.com/setup.exe".to_owned()
    }

    #[test]
    fn io_actions_display_the_sentences_they_replaced() {
        let path = Path::new("C:\\data\\x");
        let message = |action| EngineError::io(action, path, denied()).to_string();
        assert_eq!(
            message(IoAction::Create),
            "cannot create C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::Save),
            "cannot save C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::Write),
            "cannot write C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::List),
            "cannot list C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::MarkDone),
            "cannot mark C:\\data\\x as done: access denied"
        );
        assert_eq!(
            message(IoAction::Read),
            "cannot read C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::Share),
            "cannot share C:\\data\\x: access denied"
        );
        assert_eq!(
            message(IoAction::Open),
            "cannot open C:\\data\\x: access denied"
        );
    }

    #[test]
    fn required_tools_display_the_names_they_replaced() {
        assert_eq!(RequiredTool::Winget.to_string(), "winget");
        assert_eq!(RequiredTool::Choco.to_string(), "choco");
        assert_eq!(RequiredTool::Uninstaller.to_string(), "the uninstaller");
        assert_eq!(
            EngineError::ToolMissing {
                tool: RequiredTool::Uninstaller
            }
            .to_string(),
            "the uninstaller is not installed or not on the PATH"
        );
    }

    #[test]
    fn a_refused_host_displays_the_literal_it_always_did_with_or_without_a_redirect() {
        let direct = EngineError::HostNotAllowed {
            host: "evil.net".to_owned(),
            url: "https://evil.net/x".to_owned(),
            redirect: None,
        };
        assert_eq!(
            direct.to_string(),
            "download refused: host evil.net is not in the allowlist (from https://evil.net/x)"
        );
        let redirected = EngineError::HostNotAllowed {
            host: "evil.net".to_owned(),
            url: "https://evil.net".to_owned(),
            redirect: Some(RedirectOrigin {
                declared: "https://good.example/setup.exe".to_owned(),
                via: None,
            }),
        };
        assert_eq!(
            redirected.to_string(),
            "download refused: host evil.net is not in the allowlist (from https://good.example/setup.exe, through a redirect to https://evil.net)"
        );
        assert_eq!(
            redirected.cause(),
            EngineCause::HostNotAllowed {
                host: "evil.net".to_owned(),
                url: "https://evil.net".to_owned(),
                redirect: Some(RedirectOrigin {
                    declared: "https://good.example/setup.exe".to_owned(),
                    via: None,
                }),
            }
        );
    }

    #[test]
    fn an_insecure_url_displays_the_literal_it_always_did_and_reads_as_a_sentence_after_a_redirect()
    {
        let direct = EngineError::InsecureUrl {
            url: "http://b/y".to_owned(),
            redirect: None,
        };
        assert_eq!(
            direct.to_string(),
            "download refused: http://b/y is not HTTPS"
        );
        let one_hop = EngineError::InsecureUrl {
            url: "http://b/y".to_owned(),
            redirect: Some(RedirectOrigin {
                declared: "https://a/x".to_owned(),
                via: None,
            }),
        };
        assert_eq!(
            one_hop.to_string(),
            "download refused: http://b/y is not HTTPS (from https://a/x, through a redirect to http://b/y)"
        );
        let chain = EngineError::InsecureUrl {
            url: "http://b/y".to_owned(),
            redirect: Some(RedirectOrigin {
                declared: "https://a/x".to_owned(),
                via: Some("https://c/z".to_owned()),
            }),
        };
        assert_eq!(
            chain.to_string(),
            "download refused: http://b/y is not HTTPS (from https://a/x, through a redirect from https://c/z to http://b/y)"
        );
    }

    #[test]
    fn url_refusals_display_the_literals_they_replaced() {
        assert_eq!(UrlRefusal::NoScheme.to_string(), "no scheme");
        assert_eq!(
            UrlRefusal::UnsupportedScheme.to_string(),
            "only http and https are supported"
        );
        assert_eq!(
            UrlRefusal::UserInfo.to_string(),
            "a user name in the URL is not accepted"
        );
        assert_eq!(
            UrlRefusal::Ipv6Host.to_string(),
            "an IPv6 address is not accepted"
        );
        assert_eq!(UrlRefusal::InvalidPort.to_string(), "invalid port");
        assert_eq!(UrlRefusal::NoHost.to_string(), "no host");
    }

    #[test]
    fn the_display_of_each_error_is_unchanged() {
        let invalid = EngineError::InvalidUrl {
            url: "ftp://x".to_owned(),
            reason: UrlRefusal::UnsupportedScheme,
        };
        assert_eq!(
            invalid.to_string(),
            "invalid download URL \"ftp://x\": only http and https are supported"
        );
        let page = EngineError::NotAnInstaller {
            url: url(),
            refusal: InstallerRefusal::WrongKind {
                found: ContentKind::Html,
                expected: vec![ContentKind::Archive],
                media: None,
            },
        };
        assert_eq!(
            page.to_string(),
            "https://example.com/setup.exe did not serve an installer: the URL served a web \
             page instead of an installer; the vendor link has probably moved"
        );
        assert_eq!(
            EngineError::NoDriver {
                source_kind: SourceKind::Chocolatey
            }
            .to_string(),
            "no installer driver handles the chocolatey source"
        );
        assert_eq!(
            EngineError::UpgradeNotSupported {
                source_kind: SourceKind::Direct
            }
            .to_string(),
            "the direct source cannot carry out an update"
        );
        assert_eq!(
            EngineError::Core(CoreError::PriorityOutOfRange(0)).to_string(),
            "priority 0 is outside the range 1 to 1000"
        );
    }

    /// How many variants `EngineError` has.
    const VARIANTS: usize = 25;

    fn index(error: &EngineError) -> usize {
        match error {
            EngineError::Core(_) => 0,
            EngineError::Io { .. } => 1,
            EngineError::Json { .. } => 2,
            EngineError::InvalidUrl { .. } => 3,
            EngineError::HostNotAllowed { .. } => 4,
            EngineError::InsecureUrl { .. } => 5,
            EngineError::TooManyRedirects { .. } => 6,
            EngineError::HttpStatus { .. } => 7,
            EngineError::Network { .. } => 8,
            EngineError::NotAnInstaller { .. } => 9,
            EngineError::TooLarge { .. } => 10,
            EngineError::DigestMismatch { .. } => 11,
            EngineError::ToolMissing { .. } => 12,
            EngineError::Spawn { .. } => 13,
            EngineError::Timeout { .. } => 14,
            EngineError::CannotRunUnattended { .. } => 15,
            EngineError::ReceiptFormat { .. } => 16,
            EngineError::NoDriver { .. } => 17,
            EngineError::MissingArtifact(_) => 18,
            EngineError::UpgradeNotSupported { .. } => 19,
            EngineError::MixedOperationKinds { .. } => 20,
            EngineError::UpdateSourceNotWinget { .. } => 21,
            EngineError::Inventory(_) => 22,
            EngineError::ResumeFormat { .. } => 23,
            EngineError::ArtifactChanged(_) => 24,
        }
    }

    /// One error per variant. The match gives each variant an index and has no wildcard, so a
    /// variant added to the enum stops this file compiling until the match has an arm for it. That
    /// is all the compiler forces: it does not force an entry in the list, and a variant with an
    /// arm but no entry is silently never exercised. The count is a hand-written literal, so
    /// keeping the guard whole takes two steps and the compiler holds only the first.
    fn every_error() -> Vec<EngineError> {
        let json = serde_json::from_str::<u8>("x").unwrap_err();
        let errors = vec![
            EngineError::Core(CoreError::UnknownProfile("office".to_owned())),
            EngineError::io(IoAction::Read, "r.json", denied()),
            EngineError::Json {
                path: PathBuf::from("j.json"),
                source: json,
            },
            EngineError::InvalidUrl {
                url: "x".to_owned(),
                reason: UrlRefusal::NoScheme,
            },
            EngineError::HostNotAllowed {
                host: "evil.net".to_owned(),
                url: url(),
                redirect: None,
            },
            EngineError::InsecureUrl {
                url: url(),
                redirect: None,
            },
            EngineError::TooManyRedirects {
                url: url(),
                limit: 5,
            },
            EngineError::HttpStatus {
                url: url(),
                status: 404,
            },
            EngineError::Network {
                url: url(),
                message: "connection reset".to_owned(),
            },
            EngineError::NotAnInstaller {
                url: url(),
                refusal: InstallerRefusal::DeclaredText {
                    media: "text/plain".to_owned(),
                },
            },
            EngineError::TooLarge {
                url: url(),
                limit: 10,
            },
            EngineError::DigestMismatch {
                url: url(),
                expected: digest(1),
                actual: digest(2),
            },
            EngineError::ArtifactChanged(Box::new(changed())),
            EngineError::ToolMissing {
                tool: RequiredTool::Winget,
            },
            EngineError::Spawn {
                program: "winget".to_owned(),
                source: denied(),
            },
            EngineError::Timeout {
                program: "winget".to_owned(),
                seconds: 30,
            },
            EngineError::CannotRunUnattended {
                app_id: app("chrome"),
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            EngineError::ReceiptFormat {
                path: PathBuf::from("p.json"),
                found: 1,
                expected: 2,
            },
            EngineError::NoDriver {
                source_kind: SourceKind::Store,
            },
            EngineError::MissingArtifact(app("vlc")),
            EngineError::UpgradeNotSupported {
                source_kind: SourceKind::WindowsFeature,
            },
            EngineError::MixedOperationKinds { app_id: app("a") },
            EngineError::UpdateSourceNotWinget { app_id: app("b") },
            EngineError::Inventory("registry unreadable".to_owned()),
            EngineError::ResumeFormat {
                path: PathBuf::from("s.resume.json"),
                found: 2,
                expected: 1,
            },
        ];
        let covered: BTreeSet<usize> = errors.iter().map(index).collect();
        assert_eq!(covered.len(), VARIANTS);
        errors
    }

    #[test]
    fn every_error_maps_to_its_own_cause() {
        let expected = vec![
            EngineCause::Core {
                cause: CoreCause::UnknownProfile {
                    name: "office".to_owned(),
                },
            },
            EngineCause::Io {
                action: IoAction::Read,
                path: PathBuf::from("r.json"),
                kind: std::io::ErrorKind::Other,
                detail: "access denied".to_owned(),
            },
            EngineCause::Json {
                path: PathBuf::from("j.json"),
                line: 1,
                column: 1,
                detail: serde_json::from_str::<u8>("x").unwrap_err().to_string(),
            },
            EngineCause::InvalidUrl {
                url: "x".to_owned(),
                reason: UrlRefusal::NoScheme,
            },
            EngineCause::HostNotAllowed {
                host: "evil.net".to_owned(),
                url: url(),
                redirect: None,
            },
            EngineCause::InsecureUrl {
                url: url(),
                redirect: None,
            },
            EngineCause::TooManyRedirects {
                url: url(),
                limit: 5,
            },
            EngineCause::HttpStatus {
                url: url(),
                status: 404,
            },
            EngineCause::Network {
                url: url(),
                detail: "connection reset".to_owned(),
            },
            EngineCause::NotAnInstaller {
                url: url(),
                refusal: InstallerRefusal::DeclaredText {
                    media: "text/plain".to_owned(),
                },
            },
            EngineCause::TooLarge {
                url: url(),
                limit: 10,
            },
            EngineCause::DigestMismatch {
                url: url(),
                expected: digest(1),
                actual: digest(2),
            },
            EngineCause::ArtifactChanged(Box::new(changed())),
            EngineCause::ToolMissing {
                tool: RequiredTool::Winget,
            },
            EngineCause::Spawn {
                program: "winget".to_owned(),
                kind: std::io::ErrorKind::Other,
                detail: "access denied".to_owned(),
            },
            EngineCause::Timeout {
                program: "winget".to_owned(),
                seconds: 30,
            },
            EngineCause::CannotRunUnattended {
                app_id: app("chrome"),
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            EngineCause::ReceiptFormat {
                path: PathBuf::from("p.json"),
                found: 1,
                expected: 2,
            },
            EngineCause::NoDriver {
                source_kind: SourceKind::Store,
            },
            EngineCause::MissingArtifact { app_id: app("vlc") },
            EngineCause::UpgradeNotSupported {
                source_kind: SourceKind::WindowsFeature,
            },
            EngineCause::MixedOperationKinds { app_id: app("a") },
            EngineCause::UpdateSourceNotWinget { app_id: app("b") },
            EngineCause::Inventory {
                detail: "registry unreadable".to_owned(),
            },
            EngineCause::ResumeFormat {
                path: PathBuf::from("s.resume.json"),
                found: 2,
                expected: 1,
            },
        ];
        let causes: Vec<EngineCause> = every_error().iter().map(EngineError::cause).collect();
        assert_eq!(causes, expected);
    }

    #[test]
    fn the_causes_are_clone_and_eq() {
        let engine = EngineError::Core(CoreError::PriorityOutOfRange(7)).cause();
        let copy = engine.clone();
        assert_eq!(engine, copy);
        assert_ne!(engine, EngineError::Inventory("x".to_owned()).cause());
        let core: CoreCause = CoreError::PriorityOutOfRange(7).cause();
        assert_eq!(core.clone(), core);
        assert!(matches!(
            engine,
            EngineCause::Core { cause } if cause == core
        ));
    }
}
