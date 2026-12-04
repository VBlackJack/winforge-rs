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

use std::path::PathBuf;

use winforge_core::error::CoreError;
use winforge_core::ids::AppId;
use winforge_core::install::UnattendedObstacle;
use winforge_core::source::Sha256Digest;

/// Result of a fallible engine operation.
pub type Result<T> = std::result::Result<T, EngineError>;

/// Anything that can stop a plan, a download, an installation or a removal.
///
/// Every message is written to be shown to the user as it is, so each one says what
/// happened and, where it helps, what was expected.
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    /// The catalog refused the request: an unknown application, a dependency cycle.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// A file or a folder could not be read or written.
    #[error("{context}: {source}")]
    Io {
        /// What was being done, with the path.
        context: String,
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
        reason: &'static str,
    },

    /// A URL names a host outside the allowlist, possibly through a redirect.
    #[error("download refused: host {host} is not in the allowlist (from {url})")]
    HostNotAllowed {
        /// The host that was refused.
        host: String,
        /// The URL that named it.
        url: String,
    },

    /// A URL uses plain HTTP while the options require HTTPS.
    #[error("download refused: {url} is not HTTPS")]
    InsecureUrl {
        /// The URL that was refused.
        url: String,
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
    #[error("{url} did not serve an installer: {detail}")]
    NotAnInstaller {
        /// The URL requested.
        url: String,
        /// What was found instead, in English.
        detail: String,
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

    /// A program the operation needs is not on this computer.
    #[error("{tool} is not installed or not on the PATH")]
    ToolMissing {
        /// The program, for example winget.
        tool: &'static str,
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
    #[error("{path} was written in receipt format {found}, and this build reads {expected}")]
    ReceiptFormat {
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
        /// The source kind, as text.
        source_kind: String,
    },

    /// The operation needs a downloaded artifact and there is none.
    #[error("no downloaded installer is available for {0}")]
    MissingArtifact(AppId),

    /// The driver for the source does not know how to carry out an update.
    #[error("the {source_kind} source cannot carry out an update")]
    UpgradeNotSupported {
        /// The source kind, as text.
        source_kind: String,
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
    /// Wraps an I/O error with what was being done.
    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}
