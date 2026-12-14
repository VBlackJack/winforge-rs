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

//! Fetching the three artifacts that bootstrap winget on a computer that has none.
//!
//! This module downloads and checks. It deploys nothing and starts no process.
//!
//! # No pinned digest
//!
//! No SHA256 is pinned, on purpose. The index package changed size under the same URL
//! within one day: 4,123,955 bytes in the morning and 4,123,212 bytes the same evening of
//! 2026-12-04. The other two URLs are "latest" aliases. A pinned digest would turn an
//! ordinary Microsoft publication into a hard failure of this stage. For comparison, the
//! repository pins a digest on only 6 of its 21 direct sources today (4 until 2026-12-09).
//!
//! A signature check on the framework executable is deliberately deferred: this engine has
//! no Authenticode capability at all today, and `expected_publisher` is read nowhere, so
//! there is nothing to build such a check on yet. The size floor below is therefore not a
//! replacement for a digest or a signature, only a truncation check.
//!
//! # The size floor
//!
//! Each artifact has a minimum size, see [`BootstrapArtifact::min_bytes`]. It is not a
//! security control. It catches a truncated body, or an error page that happens to start
//! like a ZIP, and nothing more: a body above the floor is not thereby genuine.
//!
//! # Resolved URLs are never kept
//!
//! Every attempt starts again from the constant URL of the artifact. The GitHub hop of App
//! Installer is a signed URL valid for about an hour, and a cached copy would be a stale
//! credential.
// The figures stated in the module documentation above (the "No pinned digest" section, where the
// repository "pins a digest on only 6 of its 21 direct sources today") are locked by
// `crates/winforge-cli/tests/documented_figures.rs`. They are listed here, in one block,
// because a `//` line does not appear in the rendered documentation. Edit the sentence and
// these lines together.
// figure: digest-pinned-entries = 6
// figure: direct-sources = 21

use std::fs;
use std::path::{Path, PathBuf};

use winforge_core::source::{DirectSource, UrlResolver};

use crate::download::{DownloadOptions, DownloadedArtifact, download_artifact};
use crate::error::EngineError;
use crate::verify::ContentKind;

/// The hosts this module is allowed to fetch from, each matching itself and its subdomains.
///
/// The host policy checks every redirect hop, not only the first URL, so all five are
/// needed: `aka.ms` answers with a redirect to `download.microsoft.com`, and `getwinget`
/// redirects to `github.com` and then to `release-assets.githubusercontent.com`.
///
/// This list is this module's own and is never merged with the catalog's. Three of the
/// five (`github.com`, `aka.ms` and `download.microsoft.com`) happen to be allowed by the
/// catalog today only because unrelated catalog entries use them, which is why this module
/// names them itself. The fourth, `release-assets.githubusercontent.com`, is allowed by a
/// deliberate `[[host]]` grant in `catalog/download-hosts.toml` made for this very redirect.
pub const BOOTSTRAP_HOSTS: [&str; 5] = [
    "aka.ms",
    "download.microsoft.com",
    "github.com",
    "release-assets.githubusercontent.com",
    "cdn.winget.microsoft.com",
];

const FRAMEWORK_URL: &str =
    "https://aka.ms/windowsappsdk/1.8/latest/windowsappruntimeinstall-x64.exe";
const INDEX_URL: &str = "https://cdn.winget.microsoft.com/cache/source2.msix";
const APP_INSTALLER_URL: &str = "https://aka.ms/getwinget";

const FRAMEWORK_FILE_NAME: &str = "WindowsAppRuntimeInstall-x64.exe";
const INDEX_FILE_NAME: &str = "source2.msix";
const APP_INSTALLER_FILE_NAME: &str = "Microsoft.DesktopAppInstaller.msixbundle";

const MEGABYTE: u64 = 1024 * 1024;
const LARGE_ARTIFACT_FLOOR: u64 = 50 * MEGABYTE;
const INDEX_FLOOR: u64 = MEGABYTE;

/// One of the three artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BootstrapArtifact {
    /// The Windows App Runtime framework installer, an ordinary executable.
    Framework,
    /// The winget source index package.
    Index,
    /// App Installer, which carries winget itself.
    AppInstaller,
}

impl BootstrapArtifact {
    /// The three artifacts in the order the step that deploys them is expected to use:
    /// framework, index, App Installer.
    ///
    /// Downloading in this order has no effect on deployment. The order is recorded here for
    /// that later step, and was measured to work on a clean Windows 11 build 10.0.26200
    /// virtual machine. App Installer comes last so that winget never appears on a computer
    /// where it could not yet search.
    pub const ALL: [Self; 3] = [Self::Framework, Self::Index, Self::AppInstaller];

    /// The constant URL every attempt starts from.
    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::Framework => FRAMEWORK_URL,
            Self::Index => INDEX_URL,
            Self::AppInstaller => APP_INSTALLER_URL,
        }
    }

    /// The name the artifact is saved under.
    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Framework => FRAMEWORK_FILE_NAME,
            Self::Index => INDEX_FILE_NAME,
            Self::AppInstaller => APP_INSTALLER_FILE_NAME,
        }
    }

    /// The smallest body accepted, in bytes. A truncation check, not a security control.
    #[must_use]
    pub const fn min_bytes(self) -> u64 {
        match self {
            Self::Framework | Self::AppInstaller => LARGE_ARTIFACT_FLOOR,
            Self::Index => INDEX_FLOOR,
        }
    }

    /// What the first bytes of this artifact must say it is: an executable for the
    /// framework, a ZIP for the two MSIX packages.
    #[must_use]
    pub const fn content_kind(self) -> ContentKind {
        match self {
            Self::Framework => ContentKind::PortableExecutable,
            Self::Index | Self::AppInstaller => ContentKind::Archive,
        }
    }
}

/// How one artifact failed. The words belong to the presentation layer: every fact a message
/// needs (a status, a host, a size) is a field, never part of a sentence.
///
/// The `Display` text is English for logs and maintainers, as with
/// `winforge_core::install::UnattendedObstacle`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BootstrapCause {
    /// The body is under the size floor of its artifact.
    #[error("the body is {bytes} bytes, under the floor of {floor}")]
    TooSmall {
        /// How many bytes arrived.
        bytes: u64,
        /// The floor of this artifact.
        floor: u64,
    },
    /// A host the URL or a redirect names is outside this module's list.
    #[error("host {host} is not allowed")]
    RefusedHost {
        /// The host that was refused.
        host: String,
    },
    /// The URL or a redirect is not HTTPS.
    #[error("a plain HTTP URL was refused")]
    NotHttps,
    /// The server answered with a status that is not a success, a moved vendor URL being
    /// the most likely case.
    #[error("the server answered HTTP {status}")]
    HttpStatus {
        /// The status it answered with.
        status: u16,
    },
    /// The server redirected more often than allowed.
    #[error("more than {limit} redirects")]
    TooManyRedirects {
        /// The limit that was exceeded.
        limit: u32,
    },
    /// The transfer itself failed: name resolution, connection, TLS, a broken body.
    #[error("network failure: {detail}")]
    Network {
        /// Developer text taken from the transport, for logs. Not for a reader: it is in
        /// English and cannot be translated.
        detail: String,
    },
    /// A file or folder could not be written.
    #[error("file system failure: {detail}")]
    Io {
        /// Developer text taken from the operating system, for logs. Not for a reader.
        detail: String,
    },
    /// The first bytes are not what this artifact must be, for instance a web page.
    #[error("the content is not the expected kind of file")]
    WrongContent,
    /// The body is above the largest size the download stage accepts.
    #[error("the body is larger than {limit} bytes")]
    TooLarge {
        /// The limit that was exceeded.
        limit: u64,
    },
    /// A failure the download stage can report but that cannot occur for these constant
    /// artifacts: an invalid URL, a digest mismatch (none is pinned), a missing tool.
    #[error("the download stage failed: {detail}")]
    Other {
        /// Developer text, for logs. Not for a reader.
        detail: String,
    },
}

/// A failure, naming which artifact and how.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{artifact:?}: {cause}")]
pub struct BootstrapFailure {
    /// The artifact that failed.
    pub artifact: BootstrapArtifact,
    /// How it failed.
    pub cause: BootstrapCause,
}

/// One exhaustive match with no catch-all arm, so that a new [`EngineError`] variant fails to
/// compile here and forces a decision about its cause.
impl From<EngineError> for BootstrapCause {
    fn from(error: EngineError) -> Self {
        match &error {
            EngineError::HostNotAllowed { host, .. } => Self::RefusedHost { host: host.clone() },
            EngineError::InsecureUrl { .. } => Self::NotHttps,
            EngineError::HttpStatus { status, .. } => Self::HttpStatus { status: *status },
            EngineError::TooManyRedirects { limit, .. } => Self::TooManyRedirects { limit: *limit },
            EngineError::Network { message, .. } => Self::Network {
                detail: message.clone(),
            },
            EngineError::Io { source, .. } => Self::Io {
                detail: source.to_string(),
            },
            EngineError::NotAnInstaller { .. } => Self::WrongContent,
            EngineError::TooLarge { limit, .. } => Self::TooLarge { limit: *limit },
            EngineError::Core(_)
            | EngineError::Json { .. }
            | EngineError::InvalidUrl { .. }
            | EngineError::DigestMismatch { .. }
            | EngineError::ArtifactChanged(_)
            | EngineError::ToolMissing { .. }
            | EngineError::Spawn { .. }
            | EngineError::Timeout { .. }
            | EngineError::CannotRunUnattended { .. }
            | EngineError::ReceiptFormat { .. }
            | EngineError::ResumeFormat { .. }
            | EngineError::NoDriver { .. }
            | EngineError::MissingArtifact(_)
            | EngineError::UpgradeNotSupported { .. }
            | EngineError::MixedOperationKinds { .. }
            | EngineError::UpdateSourceNotWinget { .. }
            | EngineError::Inventory(_) => Self::Other {
                detail: error.to_string(),
            },
        }
    }
}

/// Fetches one artifact, so that a caller can fake the transfer in its tests.
pub trait ArtifactFetcher: Send + Sync {
    /// Downloads `artifact` into `directory` and returns what was saved.
    ///
    /// `on_progress` receives the bytes saved so far and, when the server sent a length,
    /// the total. The size floor is applied by [`download_bootstrap`], not here.
    ///
    /// # Errors
    ///
    /// The cause of the failure.
    fn fetch(
        &self,
        artifact: BootstrapArtifact,
        directory: &Path,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadedArtifact, BootstrapCause>;
}

/// The options one artifact is downloaded with: this module's own hosts, HTTPS required, and
/// only the content kind that artifact must be.
///
/// Built from [`DownloadOptions::default`], which allows no host at all: the catalog's
/// allowlist is never inherited.
#[must_use]
pub fn bootstrap_options(artifact: BootstrapArtifact) -> DownloadOptions {
    DownloadOptions {
        allowed_hosts: BOOTSTRAP_HOSTS
            .iter()
            .map(|host| (*host).to_owned())
            .collect(),
        require_https: true,
        accepted_kinds: vec![artifact.content_kind()],
        ..DownloadOptions::default()
    }
}

/// The real fetcher: it goes to the network.
#[derive(Debug, Default, Clone, Copy)]
pub struct HttpFetcher;

impl ArtifactFetcher for HttpFetcher {
    fn fetch(
        &self,
        artifact: BootstrapArtifact,
        directory: &Path,
        on_progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadedArtifact, BootstrapCause> {
        let source = DirectSource {
            url: artifact.url().to_owned(),
            resolver: UrlResolver::Static,
            sha256: None,
            expected_publisher: None,
            file_name: Some(artifact.file_name().to_owned()),
        };
        download_artifact(
            &source,
            directory,
            &bootstrap_options(artifact),
            on_progress,
        )
        .map_err(BootstrapCause::from)
    }
}

/// The three artifacts, downloaded and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootstrapFiles {
    /// The Windows App Runtime framework installer.
    pub framework: DownloadedArtifact,
    /// The winget source index package.
    pub index: DownloadedArtifact,
    /// App Installer.
    pub app_installer: DownloadedArtifact,
}

impl BootstrapFiles {
    /// The paths in the order of [`BootstrapArtifact::ALL`].
    #[must_use]
    pub fn paths_in_order(&self) -> [&PathBuf; 3] {
        [
            &self.framework.path,
            &self.index.path,
            &self.app_installer.path,
        ]
    }
}

/// Downloads the three artifacts into `directory`, in the order of
/// [`BootstrapArtifact::ALL`], and stops at the first failure.
///
/// `on_progress` receives the artifact, the bytes saved so far and the total when known.
/// A body under the floor of its artifact is refused, and its file is removed on a best-effort
/// basis: a file that cannot be removed, for instance because it is locked, is left behind.
///
/// # Errors
///
/// The artifact that failed and the cause. Artifacts fetched before it stay in `directory`.
pub fn download_bootstrap(
    fetcher: &dyn ArtifactFetcher,
    directory: &Path,
    on_progress: &mut dyn FnMut(BootstrapArtifact, u64, Option<u64>),
) -> Result<BootstrapFiles, BootstrapFailure> {
    let mut collected = Vec::with_capacity(BootstrapArtifact::ALL.len());
    for artifact in BootstrapArtifact::ALL {
        let mut report = |done, total| on_progress(artifact, done, total);
        let saved = fetcher
            .fetch(artifact, directory, &mut report)
            .map_err(|cause| BootstrapFailure { artifact, cause })?;
        let floor = artifact.min_bytes();
        if saved.bytes < floor {
            let _ = fs::remove_file(&saved.path);
            return Err(BootstrapFailure {
                artifact,
                cause: BootstrapCause::TooSmall {
                    bytes: saved.bytes,
                    floor,
                },
            });
        }
        collected.push(saved);
    }
    let mut queue = collected.into_iter();
    match (queue.next(), queue.next(), queue.next()) {
        (Some(framework), Some(index), Some(app_installer)) => Ok(BootstrapFiles {
            framework,
            index,
            app_installer,
        }),
        _ => unreachable!("one artifact is fetched for each of the three entries of ALL"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use winforge_core::source::Sha256Digest;

    use super::{
        ArtifactFetcher, BOOTSTRAP_HOSTS, BootstrapArtifact, BootstrapCause, BootstrapFailure,
        HttpFetcher, bootstrap_options, download_bootstrap,
    };
    use crate::download::DownloadedArtifact;
    use crate::error::EngineError;
    use crate::verify::ContentKind;
    use crate::verify::InstallerRefusal;

    fn saved(artifact: BootstrapArtifact, directory: &Path, bytes: u64) -> DownloadedArtifact {
        DownloadedArtifact {
            path: directory.join(artifact.file_name()),
            sha256: Sha256Digest::from_bytes([0; 32]),
            bytes,
            digest_verified: false,
            final_url: artifact.url().to_owned(),
            kind: artifact.content_kind(),
            from_archive: false,
        }
    }

    /// A fetcher that records the order and answers with a size per artifact.
    struct Fake {
        calls: Mutex<Vec<BootstrapArtifact>>,
        index_bytes: u64,
    }

    impl ArtifactFetcher for Fake {
        fn fetch(
            &self,
            artifact: BootstrapArtifact,
            directory: &Path,
            _on_progress: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<DownloadedArtifact, BootstrapCause> {
            self.calls.lock().unwrap().push(artifact);
            let bytes = match artifact {
                BootstrapArtifact::Index => self.index_bytes,
                _ => 200 * 1024 * 1024,
            };
            Ok(saved(artifact, directory, bytes))
        }
    }

    fn fake(index_bytes: u64) -> Fake {
        Fake {
            calls: Mutex::new(Vec::new()),
            index_bytes,
        }
    }

    #[test]
    fn the_five_hosts_are_allowed_and_a_sixth_is_not() {
        for artifact in BootstrapArtifact::ALL {
            let options = bootstrap_options(artifact);
            for host in BOOTSTRAP_HOSTS {
                assert!(options.is_host_allowed(host), "{host} must be allowed");
            }
            assert!(!options.is_host_allowed("example.com"));
            assert!(!options.is_host_allowed("evilgithub.com"));
            assert!(options.require_https);
        }
    }

    #[test]
    fn the_artifacts_are_in_the_measured_order() {
        assert_eq!(
            BootstrapArtifact::ALL,
            [
                BootstrapArtifact::Framework,
                BootstrapArtifact::Index,
                BootstrapArtifact::AppInstaller
            ]
        );
        let fetcher = fake(4_123_212);
        let folder = tempfile::tempdir().unwrap();
        download_bootstrap(&fetcher, folder.path(), &mut |_, _, _| {}).unwrap();
        assert_eq!(*fetcher.calls.lock().unwrap(), BootstrapArtifact::ALL);
    }

    #[test]
    fn a_body_under_the_floor_names_its_artifact_and_the_numbers() {
        let fetcher = fake(1024);
        let folder = tempfile::tempdir().unwrap();
        let failure = download_bootstrap(&fetcher, folder.path(), &mut |_, _, _| {}).unwrap_err();
        assert_eq!(
            failure,
            BootstrapFailure {
                artifact: BootstrapArtifact::Index,
                cause: BootstrapCause::TooSmall {
                    bytes: 1024,
                    floor: 1024 * 1024
                },
            }
        );
        // Stopped at the first failure: App Installer was never asked for.
        assert_eq!(
            *fetcher.calls.lock().unwrap(),
            [BootstrapArtifact::Framework, BootstrapArtifact::Index]
        );
    }

    #[test]
    fn the_measured_index_sizes_are_above_the_floor() {
        for bytes in [4_123_955, 4_123_212] {
            let fetcher = fake(bytes);
            let folder = tempfile::tempdir().unwrap();
            assert!(download_bootstrap(&fetcher, folder.path(), &mut |_, _, _| {}).is_ok());
        }
    }

    #[test]
    fn the_saved_names_keep_their_msix_extensions() {
        assert_eq!(
            BootstrapArtifact::AppInstaller.file_name(),
            "Microsoft.DesktopAppInstaller.msixbundle"
        );
        assert_eq!(BootstrapArtifact::Index.file_name(), "source2.msix");
        assert_eq!(
            BootstrapArtifact::Framework.file_name(),
            "WindowsAppRuntimeInstall-x64.exe"
        );
    }

    #[test]
    fn only_the_framework_is_accepted_as_an_executable_and_only_the_packages_as_zip() {
        let framework = bootstrap_options(BootstrapArtifact::Framework);
        assert!(framework.accepts(ContentKind::PortableExecutable));
        assert!(!framework.accepts(ContentKind::Archive));
        for artifact in [BootstrapArtifact::Index, BootstrapArtifact::AppInstaller] {
            let options = bootstrap_options(artifact);
            assert!(options.accepts(ContentKind::Archive));
            assert!(!options.accepts(ContentKind::PortableExecutable));
            assert!(!options.accepts(ContentKind::Html));
        }
    }

    #[test]
    fn download_errors_map_to_a_cause_that_keeps_the_facts_as_fields() {
        let refused = EngineError::HostNotAllowed {
            host: "evil.net".to_owned(),
            url: "https://evil.net/x".to_owned(),
            redirect: None,
        };
        assert_eq!(
            BootstrapCause::from(refused),
            BootstrapCause::RefusedHost {
                host: "evil.net".to_owned()
            }
        );
        let page = EngineError::NotAnInstaller {
            url: "u".to_owned(),
            refusal: InstallerRefusal::WrongKind {
                found: ContentKind::Html,
                expected: vec![ContentKind::Archive],
                media: None,
            },
        };
        assert_eq!(BootstrapCause::from(page), BootstrapCause::WrongContent);
        let status = EngineError::HttpStatus {
            url: "https://aka.ms/getwinget".to_owned(),
            status: 404,
        };
        assert_eq!(
            BootstrapCause::from(status),
            BootstrapCause::HttpStatus { status: 404 }
        );
        let insecure = EngineError::InsecureUrl {
            url: "http://x".to_owned(),
            redirect: None,
        };
        assert_eq!(BootstrapCause::from(insecure), BootstrapCause::NotHttps);
        let large = EngineError::TooLarge {
            url: "u".to_owned(),
            limit: 7,
        };
        assert_eq!(
            BootstrapCause::from(large),
            BootstrapCause::TooLarge { limit: 7 }
        );
        let loops = EngineError::TooManyRedirects {
            url: "u".to_owned(),
            limit: 10,
        };
        assert_eq!(
            BootstrapCause::from(loops),
            BootstrapCause::TooManyRedirects { limit: 10 }
        );
    }

    #[test]
    fn every_url_is_https_on_an_allowed_host_and_the_fetcher_is_constructible() {
        for artifact in BootstrapArtifact::ALL {
            assert!(artifact.url().starts_with("https://"));
            let host = artifact
                .url()
                .trim_start_matches("https://")
                .split('/')
                .next()
                .unwrap();
            assert!(bootstrap_options(artifact).is_host_allowed(host));
        }
        let _ = HttpFetcher;
    }
}
