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

//! The download stage: vendor installers, fetched concurrently and checked before anything
//! is run.
//!
//! Three checks stand between a URL and `CreateProcess`.
//!
//! 1. The host must be in an allowlist, and so must every host a redirect leads to. A
//!    redirect is followed here, not by the HTTP client, so that each hop is checked
//!    before a connection is made to it.
//! 2. The bytes must be an installer. A vendor URL that has moved commonly answers 200
//!    with an HTML error page, so the `Content-Type` is checked when the server sends one
//!    and the first bytes are matched against the PE and OLE signatures, see
//!    [`crate::verify`]. A web page is refused with a message that says so.
//! 3. The SHA256, computed while the file is written, must match the digest the catalog
//!    pins. A mismatch deletes the file. No digest pinned means no digest check, and the
//!    result says it was unverified.
//!
//! Installations never run here: the pool only fetches.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use winforge_core::catalog::Catalog;
use winforge_core::ids::AppId;
use winforge_core::plan::Plan;
use winforge_core::source::{DirectSource, Sha256Digest, SourceKind, SourceSpec};

use crate::error::{
    ArtifactChange, EngineCause, EngineError, IoAction, RedirectOrigin, Result, UrlRefusal,
};
use crate::planner::plan_kind;
use crate::verify::{
    ContentKind, InstallerRefusal, SNIFF_LENGTH, StreamHasher, refused_content_type, sniff,
};

/// How many downloads run at once unless the caller says otherwise.
pub const DEFAULT_CONCURRENCY: usize = 4;

/// The most redirects one download follows.
pub const DEFAULT_MAX_REDIRECTS: u32 = 10;

/// The largest download accepted, 4 GiB.
pub const DEFAULT_MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// What a download is accepted as unless the caller says otherwise.
const DEFAULT_ACCEPTED_KINDS: [ContentKind; 2] = [
    ContentKind::PortableExecutable,
    ContentKind::WindowsInstallerPackage,
];

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(60);
const COPY_BUFFER: usize = 64 * 1024;
const PROGRESS_STEP: u64 = 128 * 1024;
const FALLBACK_FILE_NAME: &str = "installer";
const WORK_DIRECTORY: &str = "winforge-downloads";
const MAX_FILE_NAME_CHARS: usize = 120;
const FORBIDDEN_FILE_NAME_CHARS: &str = "\\/:*?\"<>|";

/// How the download stage behaves.
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    /// The hosts allowed, each matching itself and its subdomains. Empty by default: the
    /// hosts of the catalog's direct sources are added by [`DownloadOptions::allow_catalog_hosts`],
    /// which [`download_plan`] calls itself, and this list holds only what the caller adds
    /// on top, for instance a CDN a vendor redirects to.
    pub allowed_hosts: Vec<String>,
    /// How many downloads run at once.
    pub concurrency: usize,
    /// Whether a plain HTTP URL, or a redirect to one, is refused.
    pub require_https: bool,
    /// Whether the proxy named by the environment is used.
    pub use_system_proxy: bool,
    /// The most redirects one download follows.
    pub max_redirects: u32,
    /// The largest body accepted, in bytes.
    pub max_bytes: u64,
    /// How long connecting may take.
    pub connect_timeout: Duration,
    /// How long the server may stay silent mid-transfer.
    pub read_timeout: Duration,
    /// The folder the per-plan working folders are created in.
    pub work_root: PathBuf,
    /// The content kinds the caller accepts, decided from the first bytes of the body. The
    /// default is exactly what a process can be started from: a Windows executable and a
    /// Windows Installer package. A caller that fetches a package which is a ZIP, such as an
    /// MSIX, adds [`ContentKind::Archive`] here, and then the saved file keeps the extension
    /// the source names instead of one forced from the bytes.
    pub accepted_kinds: Vec<ContentKind>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            allowed_hosts: Vec::new(),
            concurrency: DEFAULT_CONCURRENCY,
            require_https: true,
            use_system_proxy: true,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            max_bytes: DEFAULT_MAX_BYTES,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            read_timeout: DEFAULT_READ_TIMEOUT,
            work_root: std::env::temp_dir().join(WORK_DIRECTORY),
            accepted_kinds: DEFAULT_ACCEPTED_KINDS.to_vec(),
        }
    }
}

impl DownloadOptions {
    /// The working folder of one plan: one subfolder per plan under the work root.
    #[must_use]
    pub fn plan_directory(&self, plan: &Plan) -> PathBuf {
        self.work_root.join(plan.id.as_str())
    }

    /// Allows the host of every direct source the catalog holds, so that the allowlist
    /// follows the catalog and is never a second list to keep in step with it.
    pub fn allow_catalog_hosts(&mut self, catalog: &Catalog) {
        for application in catalog.applications() {
            for source in &application.sources {
                let SourceSpec::Direct(direct) = source else {
                    continue;
                };
                if let Ok(target) = Target::parse(&direct.url)
                    && !self.allowed_hosts.contains(&target.host)
                {
                    self.allowed_hosts.push(target.host);
                }
            }
        }
    }

    /// Whether a body that sniffs as `kind` is accepted.
    #[must_use]
    pub fn accepts(&self, kind: ContentKind) -> bool {
        self.accepted_kinds.contains(&kind)
    }

    /// Whether a download from `host` is allowed.
    #[must_use]
    pub fn is_host_allowed(&self, host: &str) -> bool {
        self.host_allowed(&host.to_ascii_lowercase())
    }

    fn host_allowed(&self, host: &str) -> bool {
        self.allowed_hosts.iter().any(|entry| {
            let entry = entry.trim().trim_start_matches('.').to_ascii_lowercase();
            !entry.is_empty()
                && (host == entry
                    || host
                        .strip_suffix(entry.as_str())
                        .is_some_and(|rest| rest.ends_with('.')))
        })
    }
}

/// An installer that was downloaded and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedArtifact {
    /// Where it was saved.
    pub path: PathBuf,
    /// The SHA256 of the bytes saved.
    pub sha256: Sha256Digest,
    /// How many bytes were saved.
    pub bytes: u64,
    /// Whether the catalog pinned a digest and the bytes matched it. `false` means no
    /// digest was pinned, so the installer is unverified.
    pub digest_verified: bool,
    /// The URL the bytes came from, after redirects.
    pub final_url: String,
    /// What the first bytes said it was.
    pub kind: ContentKind,
    /// Whether the file was read from an offline archive instead of downloaded.
    pub from_archive: bool,
}

/// What the download stage reports while it works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadEvent {
    /// A download began.
    Started {
        /// The application.
        app_id: AppId,
        /// The URL from the catalog.
        url: String,
    },
    /// Bytes arrived.
    Progress {
        /// The application.
        app_id: AppId,
        /// Bytes saved so far.
        done: u64,
        /// The size the server announced, when it did.
        total: Option<u64>,
    },
    /// A download finished and passed its checks.
    Finished {
        /// The application.
        app_id: AppId,
        /// How many bytes were saved.
        bytes: u64,
        /// Whether a pinned digest was checked.
        digest_verified: bool,
    },
    /// A download failed.
    Failed {
        /// The application.
        app_id: AppId,
        /// What went wrong, as data: the presentation layer words it.
        cause: EngineCause,
    },
}

/// The outcome of the download stage, one entry per direct operation of the plan.
#[derive(Debug, Default)]
pub struct DownloadSet {
    results: BTreeMap<AppId, Result<DownloadedArtifact>>,
}

impl DownloadSet {
    /// A set with nothing in it, for a plan that downloads nothing.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Records the result for one application.
    pub fn insert(&mut self, app_id: AppId, result: Result<DownloadedArtifact>) {
        self.results.insert(app_id, result);
    }

    /// Takes the result for one application out of the set.
    pub fn take(&mut self, app_id: &AppId) -> Option<Result<DownloadedArtifact>> {
        self.results.remove(app_id)
    }

    /// The result for one application.
    #[must_use]
    pub fn get(&self, app_id: &AppId) -> Option<&Result<DownloadedArtifact>> {
        self.results.get(app_id)
    }

    /// How many results the set holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.results.len()
    }

    /// Whether the set holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.results.is_empty()
    }
}

/// Downloads every direct operation of `plan`, concurrently.
///
/// `observer` is called from the worker threads, so it must be safe to share.
///
/// A plan is checked whole before anything is fetched, by the same rule the executor applies
/// ([`plan_kind`]): the rail is the first thing a plan meets, whichever stage it reaches
/// first. An update plan passes it and yields an empty set: only `Direct` operations are
/// fetched, and [`plan_kind`] refuses an update whose source is not winget, so no vendor
/// installer can be downloaded for an update.
///
/// # Errors
///
/// The errors of [`plan_kind`] for a plan of mixed kinds or an update through another
/// source than winget. Nothing is downloaded and no folder is created.
pub fn download_plan(
    plan: &Plan,
    catalog: &Catalog,
    options: &DownloadOptions,
    observer: &(dyn Fn(&DownloadEvent) + Sync),
) -> Result<DownloadSet> {
    plan_kind(plan)?;
    let jobs = direct_jobs(plan, catalog);

    if jobs.is_empty() {
        return Ok(DownloadSet::empty());
    }

    let mut options = options.clone();
    options.allow_catalog_hosts(catalog);
    Ok(download_jobs(
        &jobs,
        &options.plan_directory(plan),
        &options,
        observer,
    ))
}

/// The direct operations of `plan`, each with the catalog's source it names.
pub(crate) fn direct_jobs(plan: &Plan, catalog: &Catalog) -> Vec<(AppId, DirectSource)> {
    plan.operations
        .iter()
        .filter(|operation| operation.source == SourceKind::Direct)
        .filter_map(|operation| {
            let application = catalog.application(&operation.app_id)?;
            let direct = application.sources.iter().find_map(|source| match source {
                SourceSpec::Direct(direct) if direct.url == operation.source_identifier => {
                    Some(direct.clone())
                }
                _ => None,
            })?;
            Some((operation.app_id.clone(), direct))
        })
        .collect()
}

/// Downloads `jobs` concurrently, each into its own folder named after its application under
/// `directory`, and checks them as [`download_artifact`] does.
///
/// This is the pool of [`download_plan`], reached without a plan: the offline archive writes
/// its artifacts through it. `options` is used as given, so a caller that wants the catalog's
/// hosts allowed does so first with [`DownloadOptions::allow_catalog_hosts`].
pub fn download_jobs(
    jobs: &[(AppId, DirectSource)],
    directory: &Path,
    options: &DownloadOptions,
    observer: &(dyn Fn(&DownloadEvent) + Sync),
) -> DownloadSet {
    let mut set = DownloadSet::empty();
    if jobs.is_empty() {
        return set;
    }
    let workers = options.concurrency.clamp(1, jobs.len());
    let next = AtomicUsize::new(0);
    let finished: Mutex<Vec<(AppId, Result<DownloadedArtifact>)>> = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    let Some((app_id, direct)) = jobs.get(index) else {
                        break;
                    };
                    let result = run_job(app_id, direct, directory, options, observer);
                    if let Ok(mut guard) = finished.lock() {
                        guard.push((app_id.clone(), result));
                    }
                }
            });
        }
    });

    if let Ok(results) = finished.into_inner() {
        for (app_id, result) in results {
            set.insert(app_id, result);
        }
    }
    set
}

fn run_job(
    app_id: &AppId,
    direct: &DirectSource,
    plan_directory: &Path,
    options: &DownloadOptions,
    observer: &(dyn Fn(&DownloadEvent) + Sync),
) -> Result<DownloadedArtifact> {
    observer(&DownloadEvent::Started {
        app_id: app_id.clone(),
        url: direct.url.clone(),
    });
    let mut report = |done: u64, total: Option<u64>| {
        observer(&DownloadEvent::Progress {
            app_id: app_id.clone(),
            done,
            total,
        });
    };
    let directory = plan_directory.join(app_id.as_str());
    let result = download_artifact(direct, &directory, options, &mut report);
    match &result {
        Ok(artifact) => observer(&DownloadEvent::Finished {
            app_id: app_id.clone(),
            bytes: artifact.bytes,
            digest_verified: artifact.digest_verified,
        }),
        Err(error) => observer(&DownloadEvent::Failed {
            app_id: app_id.clone(),
            cause: error.cause(),
        }),
    }
    result
}

/// Downloads one installer into `directory` and checks it.
///
/// `on_progress` receives the bytes saved so far and, when the server sent a length, the
/// total.
///
/// # Errors
///
/// Returns an error when the URL is invalid, its host (or a redirect's) is not allowed,
/// the transfer fails, the body is not an installer, it is too large, or a pinned digest
/// does not match. In every failing case nothing is left in `directory` for this file.
pub fn download_artifact(
    source: &DirectSource,
    directory: &Path,
    options: &DownloadOptions,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<DownloadedArtifact> {
    fs::create_dir_all(directory)
        .map_err(|error| EngineError::io(IoAction::Create, directory, error))?;

    let agent = build_agent(options);
    let (response, final_url) = fetch(&agent, &source.url, options)?;

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if let Some(refusal) = refused_content_type(content_type.as_deref()) {
        return Err(EngineError::NotAnInstaller {
            url: final_url,
            refusal,
        });
    }
    let total = response.body().content_length();
    let mut reader = response.into_body().into_reader();

    let mut head = vec![0_u8; SNIFF_LENGTH];
    let head_length = read_fully(&mut reader, &mut head, &final_url)?;
    head.truncate(head_length);
    let kind = sniff(&head);
    if !options.accepts(kind) {
        return Err(EngineError::NotAnInstaller {
            url: final_url,
            refusal: InstallerRefusal::WrongKind {
                found: kind,
                expected: options.accepted_kinds.clone(),
                media: content_type,
            },
        });
    }

    let file_name = saved_file_name(source, &final_url, kind, options);
    let destination = directory.join(&file_name);
    let partial = directory.join(format!("{file_name}.part"));

    let body = Body {
        head: &head,
        total,
        url: &final_url,
    };
    let (bytes, digest) = match write_body(&mut reader, &body, &partial, options, on_progress) {
        Ok(done) => done,
        Err(error) => {
            let _ = fs::remove_file(&partial);
            return Err(error);
        }
    };

    if let Some(expected) = source.sha256
        && expected != digest
    {
        let _ = fs::remove_file(&partial);
        return Err(EngineError::DigestMismatch {
            url: final_url,
            expected,
            actual: digest,
        });
    }

    let _ = fs::remove_file(&destination);
    fs::rename(&partial, &destination).map_err(|error| {
        let _ = fs::remove_file(&partial);
        EngineError::io(IoAction::Save, &destination, error)
    })?;

    Ok(DownloadedArtifact {
        path: destination,
        sha256: digest,
        bytes,
        digest_verified: source.sha256.is_some(),
        final_url,
        kind,
        from_archive: false,
    })
}

/// What has been read of a response before the rest is streamed.
struct Body<'a> {
    head: &'a [u8],
    total: Option<u64>,
    url: &'a str,
}

fn write_body(
    reader: &mut dyn Read,
    body: &Body<'_>,
    partial: &Path,
    options: &DownloadOptions,
    on_progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<(u64, Sha256Digest)> {
    let io_error = |error| EngineError::io(IoAction::Write, partial, error);
    let mut file = File::create(partial).map_err(io_error)?;
    let mut hasher = StreamHasher::new();

    hasher.update(body.head);
    file.write_all(body.head).map_err(io_error)?;
    let mut done = body.head.len() as u64;
    let mut reported = done;
    on_progress(done, body.total);

    let mut buffer = vec![0_u8; COPY_BUFFER];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| EngineError::Network {
                url: body.url.to_owned(),
                message: error.to_string(),
            })?;
        if count == 0 {
            break;
        }
        done += count as u64;
        if done > options.max_bytes {
            return Err(EngineError::TooLarge {
                url: body.url.to_owned(),
                limit: options.max_bytes,
            });
        }
        hasher.update(&buffer[..count]);
        file.write_all(&buffer[..count]).map_err(io_error)?;
        if done - reported >= PROGRESS_STEP {
            reported = done;
            on_progress(done, body.total);
        }
    }
    file.flush().map_err(io_error)?;
    if done != reported {
        on_progress(done, body.total);
    }
    Ok((done, hasher.finish()))
}

fn read_fully(reader: &mut dyn Read, buffer: &mut [u8], url: &str) -> Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        let count = reader
            .read(&mut buffer[filled..])
            .map_err(|error| EngineError::Network {
                url: url.to_owned(),
                message: error.to_string(),
            })?;
        if count == 0 {
            break;
        }
        filled += count;
    }
    Ok(filled)
}

fn build_agent(options: &DownloadOptions) -> ureq::Agent {
    let mut builder = ureq::Agent::config_builder()
        // Redirects are followed by `fetch`, so that each hop is checked first.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_connect(Some(options.connect_timeout))
        .timeout_per_read(Some(options.read_timeout))
        .user_agent(concat!("winforge/", env!("CARGO_PKG_VERSION")));
    if !options.use_system_proxy {
        builder = builder.proxy(None);
    }
    // The Windows certificate store, not a bundled root list: a corporate certificate
    // authority is the normal case on the computers this is for, and there is no root
    // store of ours to keep current.
    #[cfg(windows)]
    {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        builder = builder.tls_config(tls);
    }
    ureq::Agent::new_with_config(builder.build())
}

/// Follows redirects by hand, checking the allowlist before each connection.
fn fetch(
    agent: &ureq::Agent,
    start: &str,
    options: &DownloadOptions,
) -> Result<(ureq::http::Response<ureq::Body>, String)> {
    let mut target = Target::parse(start)?;
    // The reportable address of the hop that redirected to `target`, absent on the first pass.
    let mut previous: Option<String> = None;
    let mut hops = 0_u32;
    for _ in 0..=options.max_redirects {
        let url = target.to_string();
        let origin = previous.as_ref().map(|hop| RedirectOrigin {
            declared: start.to_owned(),
            // One hop led here from the declared address itself; only a longer chain has an
            // intermediate address to name.
            via: (hops > 1).then(|| hop.clone()),
        });
        target.check(&url, origin, options)?;
        let response =
            agent
                .get(target.request_url())
                .call()
                .map_err(|error| EngineError::Network {
                    url: url.clone(),
                    message: error.to_string(),
                })?;
        let status = response.status().as_u16();
        match status {
            200..=299 => return Ok((response, url)),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| EngineError::HttpStatus {
                        url: url.clone(),
                        status,
                    })?;
                target = target.join(location)?;
                previous = Some(url);
                hops += 1;
            }
            _ => return Err(EngineError::HttpStatus { url, status }),
        }
    }
    Err(EngineError::TooManyRedirects {
        url: start.to_owned(),
        limit: options.max_redirects,
    })
}

/// A URL reduced to what the checks need.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    scheme: String,
    host: String,
    port: Option<u16>,
    path: String,
    /// The query without its `?`, kept apart from `path` so that no report can print it.
    ///
    /// A redirect to a signed download carries its signature and token here, and the text of
    /// a target ends up in the log and in error messages. Only [`Target::request_url`] reads
    /// it back.
    query: Option<String>,
}

impl Target {
    fn parse(text: &str) -> Result<Self> {
        // A refusal reports the address without its query and without any userinfo. A
        // redirect to a signed URL puts a signature and a token in the query, and a server can
        // put a password in the userinfo of the very address this function refuses, so
        // neither may reach a message. The scheme, host, port and path stay, which is enough
        // to recognise the address.
        let reported = reportable(text);
        let invalid = |reason| EngineError::InvalidUrl {
            url: reported.clone(),
            reason,
        };
        let (scheme, rest) = text
            .trim()
            .split_once("://")
            .ok_or_else(|| invalid(UrlRefusal::NoScheme))?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(invalid(UrlRefusal::UnsupportedScheme));
        }
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, remainder) = rest.split_at(end);
        if authority.contains('@') {
            return Err(invalid(UrlRefusal::UserInfo));
        }
        if authority.starts_with('[') {
            return Err(invalid(UrlRefusal::Ipv6Host));
        }
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => {
                let port = port
                    .parse::<u16>()
                    .map_err(|_| invalid(UrlRefusal::InvalidPort))?;
                (host, Some(port))
            }
            None => (authority, None),
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return Err(invalid(UrlRefusal::NoHost));
        }
        let remainder = remainder.split('#').next().unwrap_or_default();
        let (path, query) = match remainder.split_once('?') {
            Some((path, query)) => (path, Some(query.to_owned())),
            None => (remainder, None),
        };
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Ok(Self {
            scheme,
            host,
            port,
            path,
            query,
        })
    }

    /// The URL to request, query included.
    ///
    /// This is the only form that carries the query, because a signed download is refused
    /// without it. Every report uses `Display`, which leaves the query out so that a
    /// signature or token never reaches a log or an error message.
    fn request_url(&self) -> String {
        match &self.query {
            Some(query) => format!("{self}?{query}"),
            None => self.to_string(),
        }
    }

    /// Resolves a `Location` header against this URL.
    fn join(&self, location: &str) -> Result<Self> {
        let location = location.trim();
        if location.contains("://") {
            return Self::parse(location);
        }
        let authority = self
            .port
            .map_or_else(|| self.host.clone(), |port| format!("{}:{port}", self.host));
        let absolute = if let Some(without_scheme) = location.strip_prefix("//") {
            format!("{}://{without_scheme}", self.scheme)
        } else if location.starts_with('/') {
            format!("{}://{authority}{location}", self.scheme)
        } else {
            let directory = self
                .path
                .rsplit_once('/')
                .map_or("", |(directory, _)| directory);
            format!("{}://{authority}{directory}/{location}", self.scheme)
        };
        Self::parse(&absolute)
    }

    /// Refuses a scheme or a host the options do not allow. `url` is this target's reportable
    /// address and `redirect` says where it came from, when a redirect led to it.
    fn check(
        &self,
        url: &str,
        redirect: Option<RedirectOrigin>,
        options: &DownloadOptions,
    ) -> Result<()> {
        if options.require_https && self.scheme != "https" {
            return Err(EngineError::InsecureUrl {
                url: url.to_owned(),
                redirect,
            });
        }
        if !options.host_allowed(&self.host) {
            return Err(EngineError::HostNotAllowed {
                host: self.host.clone(),
                url: url.to_owned(),
                redirect,
            });
        }
        Ok(())
    }
}

/// The text of an address that is safe to put in a message: no fragment, no query and no
/// userinfo, see [`Target::parse`].
fn reportable(text: &str) -> String {
    let without_query = text.split(['?', '#']).next().unwrap_or_default();
    let Some((scheme, rest)) = without_query.split_once("://") else {
        return without_query.to_owned();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!("{scheme}://{host}{path}")
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}", self.scheme, self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        f.write_str(&self.path)
    }
}

/// The name the artifact is saved under.
///
/// An archive the caller accepted keeps the extension its source names, because the bytes
/// cannot tell an `.msix` from an `.msixbundle` and a forced `.exe` would be wrong. Every
/// other kind gets the extension the system needs to run it, see [`installer_file_name`].
fn saved_file_name(
    source: &DirectSource,
    final_url: &str,
    kind: ContentKind,
    options: &DownloadOptions,
) -> String {
    if kind == ContentKind::Archive && options.accepts(kind) {
        source_file_name(source, final_url)
    } else {
        installer_file_name(source, final_url, kind)
    }
}

/// A file name that is safe to create in the working folder, taken from the catalog's
/// `file_name` and else from the path of the URL.
fn source_file_name(source: &DirectSource, final_url: &str) -> String {
    let from_catalog = source.file_name.as_deref().map(sanitize_file_name);
    let from_url = || {
        let without_scheme = final_url
            .split_once("://")
            .map_or(final_url, |(_, rest)| rest);
        let path = without_scheme.split(['?', '#']).next().unwrap_or_default();
        path.split_once('/')
            .and_then(|(_, path)| path.rsplit('/').next())
            .map(sanitize_file_name)
    };
    from_catalog
        .filter(|name| !name.is_empty())
        .or_else(|| from_url().filter(|name| !name.is_empty()))
        .unwrap_or_else(|| FALLBACK_FILE_NAME.to_owned())
}

/// A file name that is safe to create in the working folder, with an extension that lets
/// the system run it.
fn installer_file_name(source: &DirectSource, final_url: &str, kind: ContentKind) -> String {
    let name = source_file_name(source, final_url);
    // Exhaustive on purpose, with no catch-all arm: a new `ContentKind` variant must decide
    // here which extension it gets. `Html`, `Unrecognised` and `Archive` cannot arrive here
    // on today's paths and keep the answer they had.
    let extension = match kind {
        ContentKind::WindowsInstallerPackage => ".msi",
        ContentKind::PortableExecutable
        | ContentKind::Html
        | ContentKind::Archive
        | ContentKind::Unrecognised => ".exe",
    };
    if name.to_ascii_lowercase().ends_with(extension) {
        name
    } else {
        format!("{name}{extension}")
    }
}

fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_control() || FORBIDDEN_FILE_NAME_CHARS.contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    cleaned
        .trim()
        .trim_matches('.')
        .chars()
        .take(MAX_FILE_NAME_CHARS)
        .collect()
}

impl DownloadedArtifact {
    /// Hashes the file as it is now and compares it to the digest recorded when it was
    /// written.
    ///
    /// The installer is checked once, on the way in, and then waits on disk until its turn:
    /// a long plan leaves a window in which anything able to write there can swap it. Calling
    /// this right before the installer is spawned narrows that window to the gap between this
    /// read and the spawn, and costs one sequential read of the file, bounded by the download
    /// size limit.
    ///
    /// # Errors
    ///
    /// [`EngineError::Io`] when the file cannot be read (it was removed, or locked), and
    /// [`EngineError::ArtifactChanged`] when the bytes are no longer the ones that were saved.
    pub fn verify_unchanged(&self) -> Result<()> {
        let io_error = |error| EngineError::io(IoAction::Read, &self.path, error);
        let mut file = File::open(&self.path).map_err(io_error)?;
        let mut hasher = StreamHasher::new();
        let mut buffer = vec![0_u8; COPY_BUFFER];
        loop {
            let count = file.read(&mut buffer).map_err(io_error)?;
            if count == 0 {
                break;
            }
            hasher.update(&buffer[..count]);
        }
        let actual = hasher.finish();
        if actual == self.sha256 {
            Ok(())
        } else {
            Err(EngineError::ArtifactChanged(Box::new(ArtifactChange {
                path: self.path.clone(),
                recorded: self.sha256,
                actual,
            })))
        }
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::source::{DirectSource, UrlResolver};

    use super::{
        DownloadOptions, Target, installer_file_name, sanitize_file_name, saved_file_name,
    };
    use crate::error::{EngineError, RedirectOrigin};
    use crate::verify::{ContentKind, InstallerRefusal};

    fn direct(file_name: Option<&str>) -> DirectSource {
        DirectSource {
            url: "https://example.com/dl".to_owned(),
            resolver: UrlResolver::Static,
            sha256: None,
            expected_publisher: None,
            file_name: file_name.map(str::to_owned),
        }
    }

    #[test]
    fn an_insecure_address_reached_by_redirect_carries_where_it_came_from() {
        let options = DownloadOptions {
            allowed_hosts: vec!["good.example".to_owned()],
            require_https: true,
            ..DownloadOptions::default()
        };
        let target = Target::parse("http://good.example/setup.exe?sig=abc123").unwrap();
        let url = target.to_string();
        let origin = RedirectOrigin {
            declared: "https://declared.example/dl".to_owned(),
            via: Some("https://good.example/hop".to_owned()),
        };

        let error = target
            .check(&url, Some(origin.clone()), &options)
            .unwrap_err();

        match &error {
            EngineError::InsecureUrl { url, redirect } => {
                assert_eq!(url, "http://good.example/setup.exe");
                assert_eq!(redirect.as_ref(), Some(&origin));
            }
            other => panic!("unexpected error {other:?}"),
        }
        assert!(!error.to_string().contains("abc123"), "{error}");
        assert!(matches!(
            target.check(&url, None, &options).unwrap_err(),
            EngineError::InsecureUrl { redirect: None, .. }
        ));
    }

    #[test]
    fn a_host_matches_itself_and_its_subdomains_only() {
        let options = DownloadOptions {
            allowed_hosts: vec!["github.com".to_owned()],
            ..DownloadOptions::default()
        };
        assert!(options.host_allowed("github.com"));
        assert!(options.host_allowed("objects.github.com"));
        assert!(!options.host_allowed("evilgithub.com"));
        assert!(!options.host_allowed("github.com.evil.net"));
    }

    #[test]
    fn a_user_name_in_the_url_cannot_disguise_the_host() {
        assert!(Target::parse("https://github.com@evil.net/a.exe").is_err());
        assert!(Target::parse("ftp://github.com/a.exe").is_err());
        assert!(Target::parse("https:///a.exe").is_err());
    }

    #[test]
    fn a_location_is_resolved_against_the_current_url() {
        let base = Target::parse("https://Example.com:8443/a/b.exe?x=1").unwrap();
        assert_eq!(
            base.join("/c.exe").unwrap().to_string(),
            "https://example.com:8443/c.exe"
        );
        assert_eq!(
            base.join("d.exe").unwrap().to_string(),
            "https://example.com:8443/a/d.exe"
        );
        assert_eq!(
            base.join("//cdn.net/e.exe").unwrap().to_string(),
            "https://cdn.net/e.exe"
        );
        assert_eq!(
            base.join("http://other.net/f").unwrap().to_string(),
            "http://other.net/f"
        );
    }

    #[test]
    fn a_relative_location_ignores_a_slash_inside_the_query_of_the_current_url() {
        let base = Target::parse("https://h/a/b.exe?redirect=/x/y").unwrap();
        assert_eq!(base.join("d.exe").unwrap().to_string(), "https://h/a/d.exe");
    }

    #[test]
    fn a_refused_address_is_reported_without_userinfo_query_or_fragment() {
        for text in [
            "https://u:s3cret@cdn.example/x?sig=1#top",
            "ftp://u:s3cret@cdn.example/x?sig=1",
        ] {
            match Target::parse(text).unwrap_err() {
                crate::error::EngineError::InvalidUrl { url, .. } => {
                    assert!(url.ends_with("cdn.example/x"), "{url}");
                    assert!(!url.contains(['@', '?', '#']), "{url}");
                    assert!(!url.contains("s3cret"), "{url}");
                }
                other => panic!("unexpected error {other:?}"),
            }
        }
    }

    #[test]
    fn a_relative_location_does_not_inherit_the_query_of_the_current_url() {
        let base = Target::parse("https://example.com/a/b.exe?sig=secret#frag").unwrap();
        for location in ["/c.exe", "d.exe", "//cdn.net/e.exe"] {
            assert_eq!(base.join(location).unwrap().query, None, "{location}");
        }
        let signed = base.join("/c.exe?sig=next").unwrap();
        assert_eq!(signed.request_url(), "https://example.com/c.exe?sig=next");
        assert_eq!(signed.to_string(), "https://example.com/c.exe");
        assert_eq!(base.request_url(), "https://example.com/a/b.exe?sig=secret");
    }

    #[test]
    fn a_file_name_cannot_leave_the_working_folder() {
        assert_eq!(sanitize_file_name("..\\..\\evil.exe"), "_.._evil.exe");
        assert!(!sanitize_file_name("a/b:c.exe").contains(['/', ':']));
    }

    #[test]
    fn the_extension_follows_what_the_bytes_are() {
        let source = direct(None);
        let url = "https://example.com/get?id=7";
        assert_eq!(
            installer_file_name(&source, url, ContentKind::PortableExecutable),
            "get.exe"
        );
        let named = direct(Some("tool.exe"));
        let kind = ContentKind::WindowsInstallerPackage;
        assert_eq!(
            installer_file_name(&named, "https://example.com/x", kind),
            "tool.exe.msi"
        );
        let bare = "https://example.com";
        assert_eq!(
            installer_file_name(&source, bare, ContentKind::PortableExecutable),
            "installer.exe"
        );
    }

    #[test]
    fn by_default_only_an_executable_and_an_installer_package_are_accepted() {
        let options = DownloadOptions::default();
        assert!(options.accepts(ContentKind::PortableExecutable));
        assert!(options.accepts(ContentKind::WindowsInstallerPackage));
        assert!(!options.accepts(ContentKind::Archive));
        assert!(!options.accepts(ContentKind::Html));
        assert!(!options.accepts(ContentKind::Unrecognised));
    }

    #[test]
    fn a_web_page_is_refused_even_when_archives_are_accepted() {
        let options = DownloadOptions {
            accepted_kinds: vec![ContentKind::Archive],
            ..DownloadOptions::default()
        };
        assert!(!options.accepts(ContentKind::Html));
        assert!(
            InstallerRefusal::WrongKind {
                found: ContentKind::Html,
                expected: vec![ContentKind::Archive],
                media: Some("text/html".to_owned()),
            }
            .to_string()
            .contains("web page")
        );
    }

    #[test]
    fn an_accepted_archive_keeps_the_extension_its_source_names() {
        let options = DownloadOptions {
            accepted_kinds: vec![ContentKind::Archive],
            ..DownloadOptions::default()
        };
        let kind = ContentKind::Archive;
        let bundle = direct(Some("App.msixbundle"));
        assert_eq!(
            saved_file_name(&bundle, "https://example.com/x", kind, &options),
            "App.msixbundle"
        );
        let from_url = direct(None);
        assert_eq!(
            saved_file_name(
                &from_url,
                "https://example.com/a/source2.msix?x=1",
                kind,
                &options
            ),
            "source2.msix"
        );
    }

    #[test]
    fn default_callers_still_get_an_extension_forced_from_the_bytes() {
        let options = DownloadOptions::default();
        let named = direct(Some("tool"));
        assert_eq!(
            saved_file_name(
                &named,
                "https://example.com/x",
                ContentKind::PortableExecutable,
                &options
            ),
            "tool.exe"
        );
        assert_eq!(
            saved_file_name(
                &named,
                "https://example.com/x",
                ContentKind::WindowsInstallerPackage,
                &options
            ),
            "tool.msi"
        );
        // An archive is refused before a name is chosen, but were it asked, it is not renamed
        // after the archive unless the caller accepted archives.
        assert_eq!(
            saved_file_name(
                &named,
                "https://example.com/x",
                ContentKind::Archive,
                &options
            ),
            "tool.exe"
        );
    }
}
