/*
 * Copyright 2026 Julien Bombled
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 * http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! A one-shot import of the catalog of the product being replaced.
//!
//! The old product kept one 170 KB JSON file of applications, one JSON file per profile and
//! a separate JSON file of extra download data. This module reads those three kinds of file
//! and produces the one-file-per-entry TOML catalog, plus a report of everything that did
//! not map cleanly. Nothing is dropped silently: a field with no home in the new types is
//! named in the report, with the applications it was found on.
//!
//! The conversion is deliberately strict where the legacy data is ambiguous and honest
//! where it cannot be faithful. A URL that is not a static artifact becomes an unsupported
//! resolver rather than a download that fails at run time, and an entry the new detection
//! rules cannot express keeps its original text in the maintainer notes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde_json::{Map, Value};

use crate::app::{
    APPLICATION_FORMAT, Application, Dependency, DependencyKind, Environment,
    EnvironmentRestriction,
};
use crate::catalog::Catalog;
use crate::catalog::toml_io::{CatalogWriteError, write_application, write_profile};
use crate::detection::{
    DetectionRule, FileCandidate, HiveScope, PathRoot, RegistryPath, RegistryView,
};
use crate::error::CoreError;
use crate::ids::{AppId, Category, Priority, ProfileName};
use crate::install::{InstallSpec, InstallerFamily};
use crate::profile::{PROFILE_FORMAT, Profile, ProfileEntry};
use crate::source::{DirectSource, Sha256Digest, SourceKind, SourceSpec, UrlResolver};

/// The legacy key of the application the product owner dropped.
const DROPPED_KEY: &str = "ProcessHacker";
/// The identifier that takes its place in the catalog and in every profile.
const REPLACEMENT_ID: &str = "system-informer";
/// The top of the range the legacy data documented. It shipped values above it.
const LEGACY_DOCUMENTED_PRIORITY_MAX: u16 = 100;
/// The literal the legacy download data uses where it declined to pin a digest.
const SKIP_VALIDATION: &str = "SKIP_VALIDATION";

/// Legacy keys that the download data names differently from the application database.
const DOWNLOAD_KEY_ALIASES: [(&str, &str); 2] =
    [("Chrome", "GoogleChrome"), ("Firefox", "MozillaFirefox")];

/// Identifiers the kebab rule gets wrong, from what it generates to what the entry is
/// called. The rule stays one rule; the exceptions are data, reviewed here.
const ID_OVERRIDES: [(&str, &str); 75] = [
    ("abdownload-manager", "ab-download-manager"),
    ("adopt-open-jdk", "adoptopenjdk"),
    ("advanced-ipscanner", "advanced-ip-scanner"),
    ("any-desk", "anydesk"),
    ("bleach-bit", "bleachbit"),
    ("blue-screen-view", "bluescreenview"),
    ("capture2-text", "capture2text"),
    ("cpuz", "cpu-z"),
    ("cute-pdf", "cutepdf"),
    ("direct-x", "directx"),
    ("dot-net-desktop-runtime8", "dotnet-desktop-runtime8"),
    ("dot-net-desktop-runtime9", "dotnet-desktop-runtime9"),
    ("dot-net-framework48", "dotnet-framework48"),
    ("dot-net-sdk", "dotnet-sdk"),
    ("eaapp", "ea-app"),
    ("fast-stone-viewer", "faststone-viewer"),
    ("file-zilla", "filezilla"),
    ("full-event-log-view", "fulleventlogview"),
    ("goggalaxy", "gog-galaxy"),
    ("gpuz", "gpu-z"),
    ("hash-my-files", "hashmyfiles"),
    ("heidi-sql", "heidisql"),
    ("hwi-nfo64", "hwinfo64"),
    ("i-tunes", "itunes"),
    ("img-burn", "imgburn"),
    ("kee-pass", "keepass"),
    ("kee-pass-xc", "keepassxc"),
    ("klite-codecs", "k-lite-codecs"),
    ("last-activity-view", "lastactivityview"),
    ("libre-office", "libreoffice"),
    ("lmstudio", "lm-studio"),
    ("lock-hunter", "lockhunter"),
    ("m-remote-ng", "mremoteng"),
    ("media-monkey", "mediamonkey"),
    ("microsoft-aishell", "microsoft-ai-shell"),
    ("microsoft-pcmanager", "microsoft-pc-manager"),
    ("moba-xterm", "mobaxterm"),
    ("mpchc", "mpc-hc"),
    ("music-bee", "musicbee"),
    ("nana-zip", "nanazip"),
    ("network-interfaces-view", "networkinterfacesview"),
    ("node-js", "nodejs"),
    ("obsstudio", "obs-studio"),
    ("one-drive", "onedrive"),
    ("open-aicodex", "openai-codex"),
    ("paint-net", "paint-dot-net"),
    ("p-cloud-drive", "pcloud-drive"),
    ("pdfxchange-editor", "pdf-xchange-editor"),
    ("power-shell7", "powershell7"),
    ("power-toys", "powertoys"),
    ("pu-tty", "putty"),
    ("q-bittorrent", "qbittorrent"),
    ("real-vnc", "realvnc"),
    ("search-my-files", "searchmyfiles"),
    ("share-x", "sharex"),
    ("shell-ex-view", "shellexview"),
    ("team-viewer", "teamviewer"),
    ("tera-copy", "teracopy"),
    ("tight-vnc", "tightvnc"),
    ("translucent-tb", "translucenttb"),
    ("tree-size-free", "treesize-free"),
    ("turned-on-times-view", "turnedontimesview"),
    ("uninstall-view", "uninstallview"),
    ("virtual-box", "virtualbox"),
    ("whats-app-desktop", "whatsapp-desktop"),
    ("wi-fi-analyzer", "wifi-analyzer"),
    ("wifi-info-view", "wifiinfoview"),
    ("win-aero-tweaker", "winaero-tweaker"),
    ("win-dir-stat", "windirstat"),
    ("win-merge", "winmerge"),
    ("win-rar", "winrar"),
    ("win-scp", "winscp"),
    ("wiz-tree", "wiztree"),
    ("xn-view", "xnview"),
    ("yubi-key-manager", "yubikey-manager"),
];

/// Categories the kebab rule gets wrong, in the same way.
const CATEGORY_OVERRIDES: [(&str, &str); 1] = [("3-dprint", "3d-print")];

const KNOWN_ENTRY_KEYS: [&str; 20] = [
    "Name",
    "Category",
    "Description",
    "Sources",
    "Detection",
    "DefaultPriority",
    "DefaultRequired",
    "EnvironmentRestrictions",
    "Tags",
    "LastVerified",
    "Verified",
    "Homepage",
    "Notes",
    "SourceEvidence",
    "KnownIssues",
    "InstallArguments",
    "Dependencies",
    "InstallMethod",
    "InstallationOptions",
    "PreferredUpdateSource",
];

const KNOWN_SOURCE_KEYS: [&str; 6] = [
    "Winget",
    "Chocolatey",
    "Store",
    "DirectUrl",
    "ExpectedPublisher",
    "ExpectedSHA256",
];

/// Path prefixes of a legacy file detection, longest first within a family, compared
/// without case.
const FILE_ROOTS: [(&str, PathRoot); 15] = [
    ("%ProgramFiles(x86)%\\", PathRoot::ProgramFilesX86),
    ("%ProgramFiles%\\", PathRoot::ProgramFiles),
    ("%ProgramData%\\", PathRoot::ProgramData),
    ("%APPDATA%\\", PathRoot::AppDataRoaming),
    ("%LOCALAPPDATA%\\", PathRoot::AppDataLocal),
    ("%SystemRoot%\\System32\\", PathRoot::System),
    ("%SystemRoot%\\", PathRoot::Windows),
    ("%windir%\\", PathRoot::Windows),
    ("%USERPROFILE%\\", PathRoot::UserProfile),
    ("C:\\ProgramData\\", PathRoot::ProgramData),
    ("C:\\Program Files (x86)\\", PathRoot::ProgramFilesX86),
    ("C:\\Program Files\\", PathRoot::ProgramFiles),
    ("C:\\Windows\\System32\\", PathRoot::System),
    ("C:\\Windows\\", PathRoot::Windows),
    ("C:\\", PathRoot::SystemDrive),
];

/// Why an import failed.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// A legacy file could not be read.
    #[error("cannot read {path}")]
    Read {
        /// The file.
        path: PathBuf,
        /// The file system error.
        #[source]
        source: std::io::Error,
    },
    /// A legacy file is not UTF-8.
    #[error("{path} is not valid UTF-8")]
    NotUtf8 {
        /// The file.
        path: PathBuf,
        /// The decoding error.
        #[source]
        source: std::string::FromUtf8Error,
    },
    /// A legacy file is not valid JSON.
    #[error("cannot parse {path}")]
    Json {
        /// The file.
        path: PathBuf,
        /// The parser error.
        #[source]
        source: serde_json::Error,
    },
    /// A legacy file is valid JSON of a shape this importer does not know.
    #[error("{what}: {reason}")]
    Shape {
        /// What was being read.
        what: String,
        /// What was wrong with it.
        reason: String,
    },
    /// Two legacy keys convert to one identifier.
    #[error("the legacy keys {first} and {second} both convert to {id}")]
    IdCollision {
        /// The first key.
        first: String,
        /// The second key.
        second: String,
        /// The identifier both became.
        id: String,
    },
    /// A converted value broke a rule of the target types.
    #[error(transparent)]
    Core(#[from] CoreError),
    /// A converted file could not be written.
    #[error(transparent)]
    Write(#[from] CatalogWriteError),
}

fn shape(what: impl Into<String>, reason: impl Into<String>) -> ImportError {
    ImportError::Shape {
        what: what.into(),
        reason: reason.into(),
    }
}

/// A URL that cannot be followed as it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedUrl {
    /// The application.
    pub app: AppId,
    /// The mechanism that would have to be implemented.
    pub mechanism: String,
    /// The URL.
    pub url: String,
}

/// A value the application database and the download data state differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disagreement {
    /// The application.
    pub app: AppId,
    /// Which value.
    pub field: &'static str,
    /// What the application database says. This is the value that was kept.
    pub applications_json: String,
    /// What the download data says.
    pub download_sources: String,
}

/// A direct URL that names a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedUrl {
    /// The application.
    pub app: AppId,
    /// The URL.
    pub url: String,
    /// When the entry was last verified, as the legacy data recorded it.
    pub last_verified: Option<Date>,
}

/// A legacy field that has no home in the target types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmappedField {
    /// Why it has no home, and what became of it.
    pub detail: String,
    /// The applications, profiles or files it was found on.
    pub subjects: Vec<String>,
}

/// Everything the import wants a person to look at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// How many applications were converted.
    pub applications_written: usize,
    /// How many profiles were converted.
    pub profiles_written: usize,
    /// Direct URLs that became unsupported resolvers.
    pub unsupported_urls: Vec<UnsupportedUrl>,
    /// Values the two legacy sources disagree on.
    pub disagreements: Vec<Disagreement>,
    /// Applications whose digest the legacy data declined to pin.
    pub skipped_validations: Vec<String>,
    /// Direct URLs that name a version.
    pub pinned_urls: Vec<PinnedUrl>,
    /// Applications that had no source at all in the legacy data.
    pub without_source: Vec<AppId>,
    /// Environment restrictions written `!Sandbox`, read as an exclusion.
    pub environment_corrections: Vec<AppId>,
    /// Applications whose legacy priority is above the 100 the old data documented, kept as
    /// they were.
    pub high_priorities: Vec<(AppId, u16)>,
    /// Applications whose file detection contains a `*` inside a path component.
    pub wildcard_paths: Vec<AppId>,
    /// Legacy keys whose identifier is not what the kebab rule generates, with the result.
    pub renamed: Vec<(String, AppId)>,
    /// Override table entries that matched no legacy key.
    pub unused_overrides: Vec<String>,
    /// Fields with no home in the target types, by field name.
    pub unmapped: BTreeMap<String, UnmappedField>,
    /// Catalog content decisions applied during the import.
    pub catalog_changes: Vec<String>,
    /// Other things worth reading.
    pub notes: Vec<String>,
    /// Profile entries that name an application the catalog does not have.
    pub profile_problems: Vec<String>,
}

impl ImportReport {
    fn unmapped(&mut self, field: &str, detail: &str, subject: &str) {
        let entry = self
            .unmapped
            .entry(field.to_owned())
            .or_insert_with(|| UnmappedField {
                detail: detail.to_owned(),
                subjects: Vec::new(),
            });
        entry.subjects.push(subject.to_owned());
    }

    /// Renders the report as Markdown, in ASCII.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        line(&mut out, "# Catalog import report");
        line(&mut out, "");
        line(
            &mut out,
            "Generated by the one-shot import of the legacy catalog. Every gap named here is a \
             decision for a person, not something the importer settled.",
        );
        self.summary_section(&mut out);
        self.unsupported_section(&mut out);
        self.disagreement_section(&mut out);
        self.digest_section(&mut out);
        self.pinned_section(&mut out);
        self.no_source_section(&mut out);
        self.environment_section(&mut out);
        self.identifier_section(&mut out);
        self.priority_section(&mut out);
        self.wildcard_section(&mut out);
        self.unmapped_section(&mut out);
        self.notes_section(&mut out);
        out
    }

    fn summary_section(&self, out: &mut String) {
        line(out, "");
        line(out, "## Summary");
        line(out, "");
        line(
            out,
            &format!("- Applications written: {}", self.applications_written),
        );
        line(
            out,
            &format!("- Profiles written: {}", self.profiles_written),
        );
        line(
            out,
            &format!(
                "- URLs that became unsupported: {}",
                self.unsupported_urls.len()
            ),
        );
        line(
            out,
            &format!(
                "- Values the two legacy sources disagree on: {}",
                self.disagreements.len()
            ),
        );
        line(
            out,
            &format!(
                "- SKIP_VALIDATION digests: {}",
                self.skipped_validations.len()
            ),
        );
        line(
            out,
            &format!("- Version-pinned direct URLs: {}", self.pinned_urls.len()),
        );
        line(
            out,
            &format!(
                "- Entries with no source at all: {}",
                self.without_source.len()
            ),
        );
        line(
            out,
            &format!(
                "- Environment restrictions corrected: {}",
                self.environment_corrections.len()
            ),
        );
        line(
            out,
            &format!(
                "- Identifiers changed by the override table: {}",
                self.renamed.len()
            ),
        );
        line(
            out,
            &format!(
                "- Priorities above 100, kept verbatim: {}",
                self.high_priorities.len()
            ),
        );
        line(
            out,
            &format!(
                "- File detections with a * inside a path component: {}",
                self.wildcard_paths.len()
            ),
        );
        line(
            out,
            &format!("- Legacy fields with no home: {}", self.unmapped.len()),
        );
        line(out, "");
        line(
            out,
            "## Catalog content changes decided by the product owner",
        );
        line(out, "");
        for change in &self.catalog_changes {
            line(out, &format!("- {change}"));
        }
    }

    fn unsupported_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## URLs that became unsupported ({})",
                self.unsupported_urls.len()
            ),
        );
        line(out, "");
        line(
            out,
            "The URL is kept in the entry, with a mechanism and a detail. The engine never \
             attempts these and the catalog validator reports them.",
        );
        line(out, "");
        for item in &self.unsupported_urls {
            line(
                out,
                &format!("- `{}`: {} - {}", item.app, item.mechanism, item.url),
            );
        }
    }

    fn disagreement_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## Where download-sources.json and applications.json disagree ({})",
                self.disagreements.len()
            ),
        );
        line(out, "");
        line(
            out,
            "The value of applications.json was kept in every case.",
        );
        line(out, "");
        for item in &self.disagreements {
            line(
                out,
                &format!(
                    "- `{}` {}: applications.json says `{}`, download-sources.json says `{}`",
                    item.app, item.field, item.applications_json, item.download_sources
                ),
            );
        }
    }

    fn digest_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!("## SKIP_VALIDATION ({})", self.skipped_validations.len()),
        );
        line(out, "");
        line(
            out,
            "The literal is not a digest: sha256 is absent from these entries, so nothing \
             verifies their download.",
        );
        line(out, "");
        for app in &self.skipped_validations {
            line(out, &format!("- `{app}`"));
        }
    }

    fn pinned_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!("## Version-pinned direct URLs ({})", self.pinned_urls.len()),
        );
        line(out, "");
        line(
            out,
            "These URLs name a version. Whether a newer one exists was not checked online; the \
             date is when the legacy data last verified the entry.",
        );
        line(out, "");
        for item in &self.pinned_urls {
            let verified = item
                .last_verified
                .map_or_else(|| "never".to_owned(), |date| date.to_string());
            line(
                out,
                &format!("- `{}` (verified {verified}): {}", item.app, item.url),
            );
        }
    }

    fn no_source_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## Entries with no source at all ({})",
                self.without_source.len()
            ),
        );
        line(out, "");
        for app in &self.without_source {
            line(out, &format!("- `{app}`"));
        }
    }

    fn environment_section(&self, out: &mut String) {
        line(out, "");
        line(out, "## The !Sandbox correction");
        line(out, "");
        line(
            out,
            "The first import read `!Sandbox` as `only_in windows-sandbox`, as decided at the time. That was exactly backwards: a leading `!` means NOT, and the application cannot run inside Windows Sandbox anyway. It is now `excluded_in windows-sandbox`.",
        );
        line(out, "");
        for app in &self.environment_corrections {
            line(out, &format!("- `{app}`"));
        }
    }

    fn identifier_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!("## Identifier override table ({})", self.renamed.len()),
        );
        line(out, "");
        line(
            out,
            "The kebab rule stays one rule (a hyphen between a lower-case letter or digit and an upper-case letter). These identifiers are what a person would type, so they are listed as data in the importer, from the legacy key to the identifier. The category `3-dprint` is likewise `3d-print`.",
        );
        line(out, "");
        for (key, id) in &self.renamed {
            line(out, &format!("- `{key}` -> `{id}`"));
        }
        if !self.unused_overrides.is_empty() {
            line(out, "");
            line(out, "Override entries that matched no legacy key:");
            line(out, "");
            for entry in &self.unused_overrides {
                line(out, &format!("- `{entry}`"));
            }
        }
    }

    fn priority_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## Priorities kept verbatim ({} above 100)",
                self.high_priorities.len()
            ),
        );
        line(out, "");
        line(
            out,
            "Every `DefaultPriority` is imported unchanged. The old data documented 1 to 100 and shipped values up to 212 (the NirSoft tools sit at 201 to 212), so the target range is 1 to 1000.",
        );
        line(out, "");
        let highest = self.high_priorities.iter().map(|(_, value)| *value).max();
        line(
            out,
            &format!(
                "Highest value: {}.",
                highest.map_or_else(|| "none above 100".to_owned(), |value| value.to_string())
            ),
        );
    }

    fn wildcard_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## File detections with a * ({})",
                self.wildcard_paths.len()
            ),
        );
        line(out, "");
        line(
            out,
            "These paths are kept verbatim and rely on the detector expanding a `*` inside one path component. Note that in the legacy data the `*` is part of a component (`Blender*`, `app-*`, `..._Source_*`), not a whole component of its own, so the expansion must match a partial component.",
        );
        line(out, "");
        for app in &self.wildcard_paths {
            line(out, &format!("- `{app}`"));
        }
    }

    fn unmapped_section(&self, out: &mut String) {
        line(out, "");
        line(
            out,
            &format!(
                "## Legacy data with no home in the target types ({})",
                self.unmapped.len()
            ),
        );
        line(out, "");
        for (field, item) in &self.unmapped {
            line(
                out,
                &format!(
                    "- `{field}` ({} found): {}",
                    item.subjects.len(),
                    item.detail
                ),
            );
            line(out, &format!("  - found on: {}", item.subjects.join(", ")));
        }
    }

    fn notes_section(&self, out: &mut String) {
        line(out, "");
        line(out, "## Other notes");
        line(out, "");
        for note in &self.notes {
            line(out, &format!("- {note}"));
        }
        if !self.profile_problems.is_empty() {
            line(out, "");
            line(out, "## Profile entries naming an unknown application");
            line(out, "");
            for problem in &self.profile_problems {
                line(out, &format!("- {problem}"));
            }
        }
    }
}

fn line(out: &mut String, text: &str) {
    out.push_str(text);
    out.push('\n');
}

/// The result of an import.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The converted applications, sorted by identifier.
    pub applications: Vec<Application>,
    /// The converted profiles, sorted by name.
    pub profiles: Vec<Profile>,
    /// What a person should look at.
    pub report: ImportReport,
}

impl Imported {
    /// The converted data as a catalog.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::DuplicateApplication`] when two applications share an
    /// identifier, which the import itself already refuses.
    pub fn catalog(&self, revision: &str) -> Result<Catalog, CoreError> {
        let mut catalog = Catalog::new(revision);
        for application in &self.applications {
            catalog.insert_application(application.clone())?;
        }
        for profile in &self.profiles {
            catalog.insert_profile(profile.clone());
        }
        Ok(catalog)
    }

    /// Writes `apps/*.toml` and `profiles/*.toml` under `root`.
    ///
    /// # Errors
    ///
    /// Returns a [`CatalogWriteError`] naming the first file that could not be written.
    pub fn write_to(&self, root: &Path) -> Result<(), CatalogWriteError> {
        for application in &self.applications {
            write_application(root, application)?;
        }
        for profile in &self.profiles {
            write_profile(root, profile)?;
        }
        Ok(())
    }
}

/// Converts a legacy key to a kebab-case identifier.
///
/// A hyphen goes between a lower-case letter or a digit and an upper-case letter, the
/// result is lower-cased, any other character becomes a hyphen, repeats collapse and the
/// ends are trimmed. `GoogleChrome` becomes `google-chrome` and `VSCode` becomes `vscode`.
#[must_use]
pub fn kebab_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut previous: Option<char> = None;
    for c in text.chars() {
        let after_word_end = previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit());
        if c.is_ascii_uppercase() && after_word_end {
            out.push('-');
        }
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else {
            out.push('-');
        }
        previous = Some(c);
    }
    out.split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

// ---------------------------------------------------------------------------------------
// URLs
// ---------------------------------------------------------------------------------------

struct UrlParts<'a> {
    host: &'a str,
    path: &'a str,
    query: Option<&'a str>,
}

fn split_url(url: &str) -> UrlParts<'_> {
    let without_fragment = url.split('#').next().unwrap_or(url);
    let (before_query, query) = match without_fragment.split_once('?') {
        Some((before, query)) => (before, Some(query)),
        None => (without_fragment, None),
    };
    let rest = before_query
        .split_once("://")
        .map_or(before_query, |(_, rest)| rest);
    match rest.find('/') {
        Some(index) => UrlParts {
            host: &rest[..index],
            path: &rest[index..],
            query,
        },
        None => UrlParts {
            host: rest,
            path: "",
            query,
        },
    }
}

/// Decides whether a legacy URL is a static artifact. Returns the mechanism and the detail
/// when it is not.
#[must_use]
pub fn classify_url(url: &str) -> Option<(String, String)> {
    let parts = split_url(url);
    let host = parts.host.to_ascii_lowercase();
    let path = parts.path.to_ascii_lowercase();
    let file = path.rsplit('/').next().unwrap_or_default();

    if file.contains("websetup") || file.contains("webinstall") {
        return Some((
            "online-bootstrapper".to_owned(),
            "the file is a web bootstrapper that downloads its payload at run time, so it can \
             be neither hashed nor bundled"
                .to_owned(),
        ));
    }
    if [".zip", ".7z", ".rar", ".tar", ".gz"]
        .iter()
        .any(|extension| file.ends_with(extension))
    {
        return Some((
            "archive".to_owned(),
            "the artifact is an archive, not an installer: it would have to be extracted and \
             the installer inside found"
                .to_owned(),
        ));
    }
    if (host == "github.com" || host == "www.github.com")
        && path.contains("/releases")
        && !path.contains("/releases/download/")
        && !path.contains("/releases/latest/download/")
    {
        return Some((
            "github-release".to_owned(),
            "the URL names a releases page, not an asset: the newest release and its Windows \
             installer asset would have to be looked up through the releases API"
                .to_owned(),
        ));
    }
    if host.ends_with("sourceforge.net") && path.ends_with("/download") {
        return Some((
            "sourceforge-redirect".to_owned(),
            "the URL serves an HTML redirect page, not the file: the redirect would have to be \
             followed to the mirror"
                .to_owned(),
        ));
    }
    if parts.query.is_some_and(|query| !query.is_empty()) {
        return Some((
            "query-endpoint".to_owned(),
            "the URL is a query-style endpoint that redirects to the current installer: the \
             redirect would have to be followed and the final file name checked"
                .to_owned(),
        ));
    }
    if path.is_empty() || path.ends_with('/') {
        return Some((
            "directory-listing".to_owned(),
            "the URL ends in a directory, not a file: the listing would have to be read and \
             the newest matching installer picked"
                .to_owned(),
        ));
    }
    None
}

/// Whether a URL path names a version, such as `2.43.0` or `_834.exe`.
#[must_use]
pub fn looks_version_pinned(url: &str) -> bool {
    let parts = split_url(url);
    let path = parts.path;
    let mut run = String::new();
    let mut runs: Vec<String> = Vec::new();
    for c in path.chars() {
        if c.is_ascii_digit() || c == '.' {
            run.push(c);
        } else if !run.is_empty() {
            runs.push(std::mem::take(&mut run));
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    let dotted = runs.iter().any(|run| {
        let trimmed = run.trim_matches('.');
        trimmed.matches('.').count() >= 2 && !trimmed.contains("..")
    });
    dotted || has_underscore_number(path)
}

fn has_underscore_number(path: &str) -> bool {
    let bytes = path.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'_' {
            let digits = bytes[index + 1..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            let after = bytes.get(index + 1 + digits);
            if digits >= 3 && after.is_some_and(|byte| *byte == b'.') {
                return true;
            }
        }
        index += 1;
    }
    false
}

fn artifact_extension_is(url: &str, extension: &str) -> bool {
    split_url(url)
        .path
        .to_ascii_lowercase()
        .ends_with(extension)
}

/// Splits an argument string on spaces, honouring double quotes and dropping them.
#[must_use]
pub fn split_arguments(text: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for c in text.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    arguments.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        arguments.push(current);
    }
    arguments
}

// ---------------------------------------------------------------------------------------
// JSON access
// ---------------------------------------------------------------------------------------

fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn text_list(object: &Map<String, Value>, key: &str) -> Vec<String> {
    match object.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => vec![value.trim().to_owned()],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn required<'a>(
    entry: &str,
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, ImportError> {
    text(object, key)
        .ok_or_else(|| shape(format!("legacy entry {entry}"), format!("{key} is missing")))
}

fn compact(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn format_evidence(evidence: &Value) -> Vec<String> {
    let Some(sources) = evidence.as_object() else {
        return Vec::new();
    };
    sources
        .iter()
        .map(|(source, details)| {
            let parts: Vec<String> = details
                .as_object()
                .map(|map| {
                    map.iter()
                        .filter(|(_, value)| !value.is_null())
                        .map(|(key, value)| format!("{key}={}", compact(value)))
                        .collect()
                })
                .unwrap_or_default();
            format!("source evidence for {source}: {}", parts.join("; "))
        })
        .collect()
}

fn read_json(path: &Path) -> Result<Value, ImportError> {
    let bytes = fs::read(path).map_err(|source| ImportError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8(bytes).map_err(|source| ImportError::NotUtf8 {
        path: path.to_path_buf(),
        source,
    })?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str(text).map_err(|source| ImportError::Json {
        path: path.to_path_buf(),
        source,
    })
}

// ---------------------------------------------------------------------------------------
// Download data
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct DownloadExtra {
    url: Option<String>,
    silent_arguments: Option<String>,
    sha256: Option<String>,
    pattern: Option<String>,
    notes: Option<String>,
}

fn load_downloads(downloads: &Value, report: &mut ImportReport) -> BTreeMap<String, DownloadExtra> {
    let mut extras = BTreeMap::new();
    let Some(object) = downloads.as_object() else {
        return extras;
    };
    for key in object.keys() {
        if key != "directDownloads" {
            let (field, detail) = download_section_detail(key);
            report.unmapped(&format!("download-sources.{key}"), detail, field);
        }
    }
    let Some(applications) = object
        .get("directDownloads")
        .and_then(|section| section.get("applications"))
        .and_then(Value::as_object)
    else {
        return extras;
    };
    for (name, entry) in applications {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let key = DOWNLOAD_KEY_ALIASES
            .iter()
            .find(|(alias, _)| alias == name)
            .map_or(name.as_str(), |(_, legacy)| *legacy)
            .to_owned();
        let extra = DownloadExtra {
            url: text(entry, "url").map(str::to_owned),
            silent_arguments: text(entry, "silentArgs").map(str::to_owned),
            sha256: text(entry, "sha256").map(str::to_owned),
            pattern: text(entry, "pattern").map(str::to_owned),
            notes: text(entry, "notes").map(str::to_owned),
        };
        if extra.sha256.as_deref() == Some(SKIP_VALIDATION) {
            report.skipped_validations.push(kebab_case(&key));
        }
        extras.insert(key, extra);
    }
    extras
}

fn download_section_detail(section: &str) -> (&'static str, &'static str) {
    match section {
        "trustedDomains" => (
            "config/download-sources.json",
            "the trusted-domain allow-list for direct downloads has no field in the catalog; it \
             belongs to the engine configuration, not to an entry",
        ),
        "prerequisites" => (
            "config/download-sources.json",
            "package-manager prerequisites (Chocolatey, PowerShell 7, Java) are not catalog \
             applications; the engine has to bootstrap them on its own",
        ),
        _ => (
            "config/download-sources.json",
            "framework settings of the old product, not catalog data",
        ),
    }
}

// ---------------------------------------------------------------------------------------
// Conversion
// ---------------------------------------------------------------------------------------

struct Converter<'a> {
    report: &'a mut ImportReport,
    downloads: &'a BTreeMap<String, DownloadExtra>,
}

/// The identifier of a legacy key: the kebab rule, then the override table.
#[must_use]
pub fn identifier_for(key: &str) -> String {
    let generated = kebab_case(key);
    ID_OVERRIDES
        .iter()
        .find(|(from, _)| *from == generated)
        .map_or(generated, |(_, to)| (*to).to_owned())
}

fn category_for(name: &str) -> String {
    let generated = kebab_case(name);
    CATEGORY_OVERRIDES
        .iter()
        .find(|(from, _)| *from == generated)
        .map_or(generated, |(_, to)| (*to).to_owned())
}

/// Refuses a legacy name that holds a character outside ASCII: [`kebab_case`] would drop the
/// letter or turn it into a separator, and the identifier, which is also a file name, would no
/// longer say the name that was written.
fn ascii<'a>(what: &str, name: &'a str) -> Result<&'a str, ImportError> {
    if name.is_ascii() {
        Ok(name)
    } else {
        Err(shape(
            format!("legacy {what} {name}"),
            "holds a character outside ASCII",
        ))
    }
}

fn app_id(key: &str) -> Result<AppId, ImportError> {
    Ok(AppId::new(identifier_for(ascii("key", key)?))?)
}

impl Converter<'_> {
    fn convert(&mut self, key: &str, value: &Value) -> Result<Application, ImportError> {
        let object = value
            .as_object()
            .ok_or_else(|| shape(format!("legacy entry {key}"), "is not an object"))?;
        let id = app_id(key)?;
        for field in object.keys() {
            if !KNOWN_ENTRY_KEYS.contains(&field.as_str()) {
                self.report.unmapped(
                    &format!("entry.{field}"),
                    "a field this importer does not know, so it was not converted",
                    key,
                );
            }
        }
        let sources = self.convert_sources(&id, key, object)?;
        let direct_url = text(
            object
                .get("Sources")
                .and_then(Value::as_object)
                .unwrap_or(&Map::new()),
            "DirectUrl",
        )
        .map(str::to_owned);
        let (detection, detection_note) = self.convert_detection(&id, key, object)?;
        let install = self.convert_install(&id, key, object, direct_url.as_deref());

        let mut maintainer_notes = text_list(object, "Notes");
        if let Some(evidence) = object.get("SourceEvidence") {
            maintainer_notes.extend(format_evidence(evidence));
        }
        maintainer_notes.extend(detection_note);
        if direct_url.is_some() {
            if let Some(notes) = self
                .downloads
                .get(key)
                .and_then(|extra| extra.notes.as_ref())
            {
                maintainer_notes.push(format!("download-sources note: {notes}"));
            }
            if let Some(pattern) = self
                .downloads
                .get(key)
                .and_then(|extra| extra.pattern.as_ref())
            {
                self.report.unmapped(
                    "download-sources.pattern",
                    "a file name glob for picking an installer out of a directory listing; kept \
                     in the maintainer notes",
                    key,
                );
                maintainer_notes.push(format!("download-sources pattern: {pattern}"));
            }
        }

        Ok(Application {
            format: Some(APPLICATION_FORMAT),
            id: id.clone(),
            name: required(key, object, "Name")?.to_owned(),
            category: Category::new(category_for(ascii(
                "category",
                required(key, object, "Category")?,
            )?))?,
            description: required(key, object, "Description")?.to_owned(),
            homepage: text(object, "Homepage").map(str::to_owned),
            sources,
            detection,
            install,
            priority: self.priority(&id, key, object)?,
            default_required: object
                .get("DefaultRequired")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            tags: text_list(object, "Tags")
                .into_iter()
                .map(|tag| tag.to_lowercase())
                .collect(),
            dependencies: self.convert_dependencies(key, object)?,
            environment_restrictions: self.convert_environments(&id, key, object),
            known_issues: text_list(object, "KnownIssues"),
            maintainer_notes,
            preferred_update_source: Self::preferred_update_source(key, object)?,
            last_verified: Self::last_verified(key, object)?,
            verified: object
                .get("Verified")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// The legacy priority, verbatim. Values above 100 are kept and counted in the report.
    fn priority(
        &mut self,
        id: &AppId,
        key: &str,
        object: &Map<String, Value>,
    ) -> Result<Priority, ImportError> {
        let Some(value) = object.get("DefaultPriority").and_then(Value::as_u64) else {
            return Ok(Priority::default());
        };
        let value = u16::try_from(value).map_err(|_| {
            shape(
                format!("legacy entry {key}"),
                "DefaultPriority is too large",
            )
        })?;
        if value > LEGACY_DOCUMENTED_PRIORITY_MAX {
            self.report.high_priorities.push((id.clone(), value));
        }
        Ok(Priority::new(value)?)
    }

    fn last_verified(key: &str, object: &Map<String, Value>) -> Result<Option<Date>, ImportError> {
        text(object, "LastVerified")
            .map(|date| {
                Date::strptime("%Y-%m-%d", date).map_err(|_| {
                    shape(
                        format!("legacy entry {key}"),
                        format!("LastVerified {date:?} is not a date"),
                    )
                })
            })
            .transpose()
    }

    fn preferred_update_source(
        key: &str,
        object: &Map<String, Value>,
    ) -> Result<Option<SourceKind>, ImportError> {
        text(object, "PreferredUpdateSource")
            .map(|name| match name.to_ascii_lowercase().as_str() {
                "winget" => Ok(SourceKind::Winget),
                "chocolatey" => Ok(SourceKind::Chocolatey),
                "store" => Ok(SourceKind::Store),
                "direct" | "directurl" => Ok(SourceKind::Direct),
                other => Err(shape(
                    format!("legacy entry {key}"),
                    format!("PreferredUpdateSource {other:?} is not a known source"),
                )),
            })
            .transpose()
    }

    fn convert_sources(
        &mut self,
        id: &AppId,
        key: &str,
        object: &Map<String, Value>,
    ) -> Result<Vec<SourceSpec>, ImportError> {
        let sources = object
            .get("Sources")
            .and_then(Value::as_object)
            .ok_or_else(|| shape(format!("legacy entry {key}"), "Sources is missing"))?;
        for field in sources.keys() {
            if !KNOWN_SOURCE_KEYS.contains(&field.as_str()) {
                self.report.unmapped(
                    &format!("entry.Sources.{field}"),
                    "a source field this importer does not know",
                    key,
                );
            }
        }
        let mut out = Vec::new();
        if let Some(winget) = text(sources, "Winget") {
            out.push(SourceSpec::Winget {
                id: winget.to_owned(),
            });
        }
        if let Some(package) = text(sources, "Chocolatey") {
            out.push(SourceSpec::Chocolatey {
                package: package.to_owned(),
            });
        }
        if let Some(product) = text(sources, "Store") {
            out.push(SourceSpec::Store {
                product_id: product.to_owned(),
            });
        }
        if let Some(url) = text(sources, "DirectUrl") {
            out.push(SourceSpec::Direct(
                self.direct_source(id, key, sources, url)?,
            ));
        }
        if out.is_empty() {
            self.report.without_source.push(id.clone());
        }
        if text(object, "InstallMethod") == Some("WindowsFeature") {
            let feature = object
                .get("Detection")
                .and_then(Value::as_object)
                .and_then(|detection| text(detection, "Feature"));
            if let Some(feature) = feature {
                if self.report.without_source.contains(id) {
                    self.report.notes.push(format!(
                        "`{id}` has no source in the legacy data, but its InstallMethod is WindowsFeature, so a windows_feature source was added from its detection. That source is not supported yet, so it is still not installable by this build."
                    ));
                }
                out.push(SourceSpec::WindowsFeature {
                    feature: feature.to_owned(),
                });
            }
        } else if let Some(method) = text(object, "InstallMethod") {
            self.report.unmapped(
                "entry.InstallMethod",
                &format!("the value {method:?} has no equivalent source"),
                key,
            );
        }
        Ok(out)
    }

    fn direct_source(
        &mut self,
        id: &AppId,
        key: &str,
        sources: &Map<String, Value>,
        url: &str,
    ) -> Result<DirectSource, ImportError> {
        let extra = self.downloads.get(key).cloned().unwrap_or_default();
        let pinned = text(sources, "ExpectedSHA256")
            .map(|digest| digest_of(key, digest))
            .transpose()?;
        let from_downloads = match extra.sha256.as_deref() {
            Some(value) if value != SKIP_VALIDATION => Some(digest_of(key, value)?),
            _ => None,
        };
        if let (Some(left), Some(right)) = (pinned, from_downloads)
            && left != right
        {
            self.disagree(id, "sha256", &left.to_string(), &right.to_string());
        }
        if let Some(other) = extra.url.as_deref()
            && other != url
        {
            self.disagree(id, "DirectUrl", url, other);
        }
        let resolver = match classify_url(url) {
            None => UrlResolver::Static,
            Some((mechanism, detail)) => {
                self.report.unsupported_urls.push(UnsupportedUrl {
                    app: id.clone(),
                    mechanism: mechanism.clone(),
                    url: url.to_owned(),
                });
                UrlResolver::Unsupported { mechanism, detail }
            }
        };
        if looks_version_pinned(url) {
            self.report.pinned_urls.push(PinnedUrl {
                app: id.clone(),
                url: url.to_owned(),
                last_verified: None,
            });
        }
        Ok(DirectSource {
            url: url.to_owned(),
            resolver,
            sha256: pinned.or(from_downloads),
            expected_publisher: text(sources, "ExpectedPublisher").map(str::to_owned),
            file_name: None,
        })
    }

    fn disagree(&mut self, app: &AppId, field: &'static str, kept: &str, other: &str) {
        self.report.disagreements.push(Disagreement {
            app: app.clone(),
            field,
            applications_json: kept.to_owned(),
            download_sources: other.to_owned(),
        });
    }

    fn convert_install(
        &mut self,
        id: &AppId,
        key: &str,
        object: &Map<String, Value>,
        direct_url: Option<&str>,
    ) -> InstallSpec {
        let family = match direct_url {
            None => InstallerFamily::PackageManaged,
            Some(url) if artifact_extension_is(url, ".msi") => InstallerFamily::Msi,
            Some(_) => InstallerFamily::Unknown,
        };
        let extra = self
            .downloads
            .get(key)
            .and_then(|extra| extra.silent_arguments.clone());
        let own = text(object, "InstallArguments").map(str::to_owned);
        if let (Some(own), Some(other)) = (own.as_deref(), extra.as_deref())
            && own != other
        {
            self.disagree(id, "install arguments", own, other);
        }
        let arguments = if direct_url.is_some() {
            own.or(extra)
                .map(|text| split_arguments(&text))
                .unwrap_or_default()
        } else {
            own.map(|text| split_arguments(&text)).unwrap_or_default()
        };
        let mut extra_success_exit_codes = Vec::new();
        if let Some(options) = object.get("InstallationOptions").and_then(Value::as_object) {
            extra_success_exit_codes = options
                .get("ValidExitCodes")
                .and_then(Value::as_array)
                .map(|codes| {
                    codes
                        .iter()
                        .filter_map(Value::as_i64)
                        .filter_map(|code| i32::try_from(code).ok())
                        .filter(|code| *code != 0)
                        .collect()
                })
                .unwrap_or_default();
            if options.contains_key("IgnoreExitCodeIfFileExists") {
                self.report.unmapped(
                    "entry.InstallationOptions.IgnoreExitCodeIfFileExists",
                    "the target treats detection as the authority and the exit code as advisory, \
                     so a failing exit code with the files present is already not a failure; no \
                     field was needed",
                    key,
                );
            }
        }
        InstallSpec {
            family,
            arguments,
            extra_success_exit_codes,
            ..InstallSpec::default()
        }
    }

    fn convert_dependencies(
        &mut self,
        key: &str,
        object: &Map<String, Value>,
    ) -> Result<Vec<Dependency>, ImportError> {
        let Some(items) = object.get("Dependencies").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for item in items {
            let item = item.as_object().ok_or_else(|| {
                shape(
                    format!("legacy entry {key}"),
                    "a dependency is not an object",
                )
            })?;
            let kind = match required(key, item, "Type")?.to_ascii_lowercase().as_str() {
                "required" => DependencyKind::Required,
                "recommended" => DependencyKind::Recommended,
                "optional" => DependencyKind::Optional,
                other => {
                    return Err(shape(
                        format!("legacy entry {key}"),
                        format!("dependency type {other:?} is unknown"),
                    ));
                }
            };
            if item.get("MinVersion").is_some_and(|value| !value.is_null()) {
                self.report.unmapped(
                    "entry.Dependencies.MinVersion",
                    "a minimum version of a dependency, which this version cannot check; it was \
                     dropped",
                    key,
                );
            }
            out.push(Dependency {
                app_id: app_id(required(key, item, "AppId")?)?,
                kind,
                min_version: None,
                reason: text(item, "Reason").unwrap_or_default().to_owned(),
            });
        }
        Ok(out)
    }

    fn convert_environments(
        &mut self,
        id: &AppId,
        key: &str,
        object: &Map<String, Value>,
    ) -> Vec<EnvironmentRestriction> {
        let mut out = Vec::new();
        for name in text_list(object, "EnvironmentRestrictions") {
            if name == "!Sandbox" {
                self.report.environment_corrections.push(id.clone());
                out.push(EnvironmentRestriction::ExcludedIn {
                    environment: Environment::WindowsSandbox,
                });
                continue;
            }
            let environment = match name.to_ascii_lowercase().as_str() {
                "windowssandbox" => Some(Environment::WindowsSandbox),
                "vmware" => Some(Environment::VMware),
                "hyperv" => Some(Environment::HyperV),
                "virtualbox" => Some(Environment::VirtualBox),
                _ => None,
            };
            match environment {
                Some(environment) => out.push(EnvironmentRestriction::ExcludedIn { environment }),
                None => self.report.unmapped(
                    "entry.EnvironmentRestrictions",
                    &format!("the environment {name:?} is not one the target knows"),
                    key,
                ),
            }
        }
        out
    }

    fn convert_detection(
        &mut self,
        id: &AppId,
        key: &str,
        object: &Map<String, Value>,
    ) -> Result<(DetectionRule, Option<String>), ImportError> {
        let detection = object
            .get("Detection")
            .and_then(Value::as_object)
            .ok_or_else(|| shape(format!("legacy entry {key}"), "Detection is missing"))?;
        let method = required(key, detection, "Method")?;
        let (rule, handled, note): (DetectionRule, &[&str], Option<String>) = match method {
            "Registry" => (
                registry_rule(key, detection)?,
                &["Method", "Path", "VersionKey"],
                None,
            ),
            "File" => (file_rule(key, detection)?, &["Method", "Path"], None),
            "Command" => (command_rule(key, detection)?, &["Method", "Command"], None),
            "StoreApp" => (
                DetectionRule::StoreApp {
                    family_name: required(key, detection, "PackageName")?.to_owned(),
                },
                &["Method", "PackageName"],
                None,
            ),
            "WindowsFeature" => (
                DetectionRule::WindowsFeature {
                    feature: required(key, detection, "Feature")?.to_owned(),
                },
                &["Method", "Feature"],
                None,
            ),
            other => {
                return Err(shape(
                    format!("legacy entry {key}"),
                    format!("detection method {other:?} is unknown"),
                ));
            }
        };
        self.note_detection_caveats(id, key, method, detection);
        for (field, value) in detection {
            if !handled.contains(&field.as_str()) && !value.is_null() {
                self.report.unmapped(
                    &format!("Detection.{method}.{field}"),
                    unmapped_detection_detail(field),
                    key,
                );
            }
        }
        Ok((rule, note))
    }
}

impl Converter<'_> {
    /// Records what a detection kept but could not express exactly.
    fn note_detection_caveats(
        &mut self,
        id: &AppId,
        key: &str,
        method: &str,
        detection: &Map<String, Value>,
    ) {
        if method == "File" && text(detection, "Path").is_some_and(|path| path.contains('*')) {
            self.report.wildcard_paths.push(id.clone());
        }
        if method == "StoreApp" {
            self.report.unmapped(
                "Detection.StoreApp.PackageName",
                "mapped to family_name, but the legacy value is a package name (for example Microsoft.WindowsTerminal), not a package family name, which ends with a publisher hash. The detector must match on the name part",
                key,
            );
        }
    }
}

fn unmapped_detection_detail(field: &str) -> &'static str {
    match field {
        "VersionRegex" => {
            "the target command detection has no version pattern, so the version is not \
             extracted from the command output"
        }
        "Arguments" => {
            "an output filter of the legacy command (for example a runtime name to look for), \
             which is not an argument of the command itself; it was not appended"
        }
        "Value" | "RegistryValue" | "ExpectedValue" => {
            "the target registry detection checks that a key exists and reads version_key; it \
             cannot compare a named value"
        }
        _ => "a detection field with no equivalent in the target",
    }
}

fn digest_of(key: &str, text: &str) -> Result<Sha256Digest, ImportError> {
    Sha256Digest::parse(text).map_err(|error| {
        shape(
            format!("legacy entry {key}"),
            format!("the SHA256 {text:?} is not a digest: {error}"),
        )
    })
}

fn registry_rule(key: &str, detection: &Map<String, Value>) -> Result<DetectionRule, ImportError> {
    let path = required(key, detection, "Path")?;
    let (hive, rest) = [
        ("HKLM:", HiveScope::LocalMachine),
        ("HKCU:", HiveScope::CurrentUser),
        ("HKCR:", HiveScope::ClassesRoot),
    ]
    .iter()
    .find_map(|(prefix, hive)| path.strip_prefix(prefix).map(|rest| (*hive, rest)))
    .ok_or_else(|| {
        shape(
            format!("legacy entry {key}"),
            format!("registry path {path:?} has an unknown hive"),
        )
    })?;
    Ok(DetectionRule::Registry {
        path: RegistryPath {
            hive,
            path: rest.trim_start_matches('\\').to_owned(),
            view: RegistryView::Both,
        },
        version_key: text(detection, "VersionKey").map(str::to_owned),
    })
}

fn file_rule(key: &str, detection: &Map<String, Value>) -> Result<DetectionRule, ImportError> {
    let path = required(key, detection, "Path")?;
    let lowered = path.to_ascii_lowercase();
    let (root, rest) = FILE_ROOTS
        .iter()
        .find(|(prefix, _)| lowered.starts_with(&prefix.to_ascii_lowercase()))
        .map(|(prefix, root)| (*root, path[prefix.len()..].to_owned()))
        .ok_or_else(|| {
            shape(
                format!("legacy entry {key}"),
                format!("file detection path {path:?} starts with no known root"),
            )
        })?;
    Ok(DetectionRule::File {
        candidates: vec![FileCandidate {
            root,
            path: rest,
            read_version: true,
        }],
    })
}

fn command_rule(key: &str, detection: &Map<String, Value>) -> Result<DetectionRule, ImportError> {
    let command = required(key, detection, "Command")?;
    let mut words = split_arguments(command);
    if words.is_empty() {
        return Err(shape(format!("legacy entry {key}"), "Command is empty"));
    }
    let program = words.remove(0);
    Ok(DetectionRule::Command {
        program,
        arguments: words,
    })
}

/// The product owner's replacement for the dropped process viewer.
fn system_informer(dropped: Option<&Map<String, Value>>) -> Result<Application, ImportError> {
    let priority = dropped
        .and_then(|object| object.get("DefaultPriority"))
        .and_then(Value::as_u64)
        .and_then(|value| u16::try_from(value).ok())
        .map_or(Ok(Priority::default()), Priority::new)?;
    let tags = dropped.map_or_else(Vec::new, |object| {
        text_list(object, "Tags")
            .into_iter()
            .map(|tag| tag.to_lowercase())
            .collect()
    });
    Ok(Application {
        format: Some(APPLICATION_FORMAT),
        id: AppId::new(REPLACEMENT_ID)?,
        name: "System Informer".to_owned(),
        category: Category::new("system")?,
        description: dropped
            .and_then(|object| text(object, "Description"))
            .unwrap_or("Advanced process viewer and system monitor")
            .to_owned(),
        homepage: Some("https://github.com/winsiderss/systeminformer".to_owned()),
        sources: vec![SourceSpec::Winget {
            id: "WinsiderSS.SystemInformer".to_owned(),
        }],
        detection: DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: "SystemInformer\\SystemInformer.exe".to_owned(),
                read_version: true,
            }],
        },
        install: InstallSpec {
            family: InstallerFamily::PackageManaged,
            ..InstallSpec::default()
        },
        priority,
        default_required: dropped
            .and_then(|object| object.get("DefaultRequired"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        tags,
        dependencies: Vec::new(),
        environment_restrictions: Vec::new(),
        known_issues: Vec::new(),
        maintainer_notes: vec![
            "Added by the product owner in place of the dropped process viewer; nobody has \
             checked this entry yet."
                .to_owned(),
        ],
        preferred_update_source: None,
        last_verified: None,
        verified: false,
    })
}

fn convert_profile(value: &Value, report: &mut ImportReport) -> Result<Profile, ImportError> {
    let object = value
        .as_object()
        .ok_or_else(|| shape("profile", "is not an object"))?;
    let legacy_name = required("profile", object, "Name")?;
    let name = ProfileName::new(kebab_case(ascii("profile name", legacy_name)?))?;
    for field in ["Version", "SystemConfig"] {
        if object.contains_key(field) {
            let detail = if field == "Version" {
                "the profile format version of the old product; the target profile has no version"
            } else {
                "the system configuration section (Explorer, taskbar, network, privacy, \
                 performance) has no field in a profile; it is system tuning, not an application \
                 selection"
            };
            report.unmapped(&format!("profile.{field}"), detail, legacy_name);
        }
    }
    let mut seen = BTreeSet::new();
    let mut applications = Vec::new();
    let keys = object.get("Applications").and_then(Value::as_array);
    for item in keys.map(Vec::as_slice).unwrap_or_default() {
        let key = item.as_str().ok_or_else(|| {
            shape(
                format!("profile {legacy_name}"),
                "an application is not a string",
            )
        })?;
        let id = if key == DROPPED_KEY {
            AppId::new(REPLACEMENT_ID)?
        } else {
            app_id(key)?
        };
        if seen.insert(id.clone()) {
            applications.push(ProfileEntry {
                app_id: id,
                selected: true,
                priority: None,
            });
        }
    }
    // A parent written again moves to where it was written last, because the parent written
    // last wins.
    let mut inherits = Vec::new();
    for parent in text_list(object, "Inherits") {
        let parent = ProfileName::new(kebab_case(ascii("parent profile", &parent)?))?;
        inherits.retain(|kept| *kept != parent);
        inherits.push(parent);
    }
    Ok(Profile {
        format: Some(PROFILE_FORMAT),
        name,
        description: text(object, "Description").unwrap_or_default().to_owned(),
        inherits,
        applications,
        settings: Vec::new(),
    })
}

/// Converts already-parsed legacy JSON. [`run_import`] reads the files and calls this.
///
/// # Errors
///
/// Returns an [`ImportError`] naming the first entry that cannot be converted.
pub fn import_values(
    database: &Value,
    downloads: &Value,
    profiles: &[Value],
) -> Result<Imported, ImportError> {
    let mut report = ImportReport::default();
    let extras = load_downloads(downloads, &mut report);
    let entries = database
        .get("Applications")
        .and_then(Value::as_object)
        .ok_or_else(|| shape("applications.json", "has no Applications object"))?;
    report_database_metadata(database, &mut report);

    let mut applications: BTreeMap<AppId, (String, Application)> = BTreeMap::new();
    {
        let mut converter = Converter {
            report: &mut report,
            downloads: &extras,
        };
        for (key, value) in entries {
            if key == DROPPED_KEY {
                continue;
            }
            let application = converter.convert(key, value)?;
            if let Some((first, _)) = applications.get(&application.id) {
                return Err(ImportError::IdCollision {
                    first: first.clone(),
                    second: key.clone(),
                    id: application.id.to_string(),
                });
            }
            applications.insert(application.id.clone(), (key.clone(), application));
        }
    }
    record_renames(entries, &mut report);
    fill_pinned_dates(&mut report, &applications);
    apply_product_owner_changes(entries, &mut applications, &mut report)?;
    note_unused_downloads(&extras, entries, &mut report);

    let applications: Vec<Application> = applications.into_values().map(|(_, app)| app).collect();
    let mut converted_profiles = Vec::new();
    for value in profiles {
        converted_profiles.push(convert_profile(value, &mut report)?);
    }
    converted_profiles.sort_by(|left, right| left.name.cmp(&right.name));
    report.applications_written = applications.len();
    report.profiles_written = converted_profiles.len();
    report.high_priorities.sort();
    report.skipped_validations.sort();
    report.skipped_validations.dedup();
    check_profiles(&applications, &converted_profiles, &mut report);
    Ok(Imported {
        applications,
        profiles: converted_profiles,
        report,
    })
}

fn report_database_metadata(database: &Value, report: &mut ImportReport) {
    if let Some(object) = database.as_object() {
        for field in ["Categories", "Tags", "PriorityRanges", "DependencySchema"] {
            if object.contains_key(field) {
                report.unmapped(
                    &format!("applications.json.{field}"),
                    "a file-level table (category display names, tag descriptions, priority \
                     bands, the dependency schema) that is documentation or user-interface data \
                     of the old product; the Categories display names also contain mojibake. \
                     Category names are derived from the entries instead",
                    "applications.json",
                );
            }
        }
    }
}

fn record_renames(entries: &Map<String, Value>, report: &mut ImportReport) {
    let generated: BTreeSet<String> = entries.keys().map(|key| kebab_case(key)).collect();
    for key in entries.keys() {
        let id = identifier_for(key);
        if id != kebab_case(key)
            && let Ok(id) = AppId::new(id)
        {
            report.renamed.push((key.clone(), id));
        }
    }
    for (from, to) in ID_OVERRIDES {
        if !generated.contains(from) {
            report.unused_overrides.push(format!("{from} -> {to}"));
        }
    }
}

fn fill_pinned_dates(
    report: &mut ImportReport,
    applications: &BTreeMap<AppId, (String, Application)>,
) {
    for item in &mut report.pinned_urls {
        item.last_verified = applications
            .get(&item.app)
            .and_then(|(_, app)| app.last_verified);
    }
}

fn apply_product_owner_changes(
    entries: &Map<String, Value>,
    applications: &mut BTreeMap<AppId, (String, Application)>,
    report: &mut ImportReport,
) -> Result<(), ImportError> {
    let dropped = entries.get(DROPPED_KEY).and_then(Value::as_object);
    if dropped.is_some() {
        report.catalog_changes.push(format!(
            "Dropped `{}` ({DROPPED_KEY}): no source at all in the legacy data, unmaintained and \
             flagged by several antivirus engines. Removed from every profile that listed it.",
            kebab_case(DROPPED_KEY)
        ));
    }
    let replacement = system_informer(dropped)?;
    report.catalog_changes.push(format!(
        "Added `{REPLACEMENT_ID}` (System Informer, category system, winget \
         WinsiderSS.SystemInformer, detection by file under Program Files) in its place, with the \
         priority, default_required flag and tags of the dropped entry, verified = false and no \
         last_verified. It takes the dropped entry's position in each profile."
    ));
    if applications
        .insert(
            replacement.id.clone(),
            (REPLACEMENT_ID.to_owned(), replacement),
        )
        .is_some()
    {
        return Err(shape(
            "catalog",
            format!("{REPLACEMENT_ID} already exists in the legacy data"),
        ));
    }
    Ok(())
}

fn note_unused_downloads(
    extras: &BTreeMap<String, DownloadExtra>,
    entries: &Map<String, Value>,
    report: &mut ImportReport,
) {
    for (key, extra) in extras {
        let Some(entry) = entries.get(key) else {
            report.notes.push(format!(
                "download-sources.json names `{key}`, which is not an application of \
                 applications.json; its data was not imported"
            ));
            continue;
        };
        let has_direct = entry
            .get("Sources")
            .and_then(Value::as_object)
            .and_then(|sources| text(sources, "DirectUrl"))
            .is_some();
        if !has_direct {
            report.notes.push(format!(
                "download-sources.json has a direct download for `{}` ({}), but applications.json \
                 has no DirectUrl for it, so no direct source was added (silent arguments: {}, \
                 notes: {})",
                kebab_case(key),
                extra.url.as_deref().unwrap_or("no URL"),
                extra.silent_arguments.as_deref().unwrap_or("none"),
                extra.notes.as_deref().unwrap_or("none"),
            ));
        }
    }
}

fn check_profiles(applications: &[Application], profiles: &[Profile], report: &mut ImportReport) {
    let known: BTreeSet<&AppId> = applications.iter().map(|app| &app.id).collect();
    let names: BTreeSet<&ProfileName> = profiles.iter().map(|profile| &profile.name).collect();
    for profile in profiles {
        for entry in &profile.applications {
            if !known.contains(&entry.app_id) {
                report.profile_problems.push(format!(
                    "profile `{}` names `{}`, which the catalog does not have",
                    profile.name, entry.app_id
                ));
            }
        }
        for parent in &profile.inherits {
            if !names.contains(parent) {
                report.profile_problems.push(format!(
                    "profile `{}` inherits `{parent}`, which was not imported",
                    profile.name
                ));
            }
        }
    }
}

/// Reads the legacy product at `root` and converts it.
///
/// `root` holds `Apps/Database/applications.json`, `Profiles/*.json` and
/// `Config/download-sources.json`. The files are read as UTF-8.
///
/// # Errors
///
/// Returns an [`ImportError`] when a file cannot be read or parsed, or an entry cannot be
/// converted.
pub fn run_import(root: &Path) -> Result<Imported, ImportError> {
    let database = read_json(&root.join("Apps").join("Database").join("applications.json"))?;
    let downloads = read_json(&root.join("Config").join("download-sources.json"))?;
    let profile_dir = root.join("Profiles");
    let mut files: Vec<PathBuf> = fs::read_dir(&profile_dir)
        .map_err(|source| ImportError::Read {
            path: profile_dir.clone(),
            source,
        })?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    let mut profiles = Vec::new();
    for file in &files {
        profiles.push(read_json(file)?);
    }
    import_values(&database, &downloads, &profiles)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::{Value, json};

    use super::{
        ID_OVERRIDES, ImportError, Imported, category_for, classify_url, identifier_for,
        import_values, kebab_case, looks_version_pinned, run_import, split_arguments,
    };
    use crate::app::{DependencyKind, Environment, EnvironmentRestriction};
    use crate::detection::{DetectionRule, HiveScope, PathRoot};
    use crate::ids::{AppId, ProfileName};
    use crate::install::InstallerFamily;
    use crate::source::{SourceKind, SourceSpec, UrlResolver};

    fn entry(detection: &Value, sources: &Value) -> Value {
        json!({
            "Name": "Example",
            "Category": "Utility",
            "Description": "An example.",
            "Sources": sources,
            "Detection": detection,
            "DefaultPriority": 10,
            "DefaultRequired": false,
            "EnvironmentRestrictions": [],
            "Tags": ["Example"],
            "LastVerified": "2026-01-02",
            "Verified": true,
            "Homepage": "https://example.invalid/"
        })
    }

    fn file_detection(path: &str) -> Value {
        json!({"Method": "File", "Path": path})
    }

    fn winget_only(id: &str) -> Value {
        json!({"Winget": id, "Chocolatey": null, "Store": null, "DirectUrl": null})
    }

    fn direct_only(url: &str) -> Value {
        json!({"Winget": null, "Chocolatey": null, "Store": null, "DirectUrl": url,
               "ExpectedPublisher": "Example Ltd"})
    }

    fn import(applications: &Value, downloads: &Value, profiles: &[Value]) -> Imported {
        let database = json!({"Applications": applications});
        import_values(&database, downloads, profiles).unwrap()
    }

    fn find<'a>(imported: &'a Imported, id: &str) -> &'a crate::app::Application {
        imported
            .applications
            .iter()
            .find(|app| app.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id} was not imported"))
    }

    #[test]
    fn identifiers_are_kebab_case_by_one_rule() {
        assert_eq!(kebab_case("GoogleChrome"), "google-chrome");
        assert_eq!(kebab_case("VSCode"), "vscode");
        assert_eq!(kebab_case("7Zip"), "7-zip");
        assert_eq!(kebab_case("NotepadPlusPlus"), "notepad-plus-plus");
        assert_eq!(kebab_case("Battle.net  Launcher"), "battle-net-launcher");
        assert_eq!(kebab_case("CloudStorage"), "cloud-storage");
        assert!(AppId::new(kebab_case("WindowsAppSDK21")).is_ok());
    }

    #[test]
    fn a_file_detection_maps_each_root() {
        let cases = [
            (
                "%ProgramFiles%\\A\\a.exe",
                PathRoot::ProgramFiles,
                "A\\a.exe",
            ),
            (
                "%ProgramFiles(x86)%\\A\\a.exe",
                PathRoot::ProgramFilesX86,
                "A\\a.exe",
            ),
            (
                "%LOCALAPPDATA%\\A\\a.exe",
                PathRoot::AppDataLocal,
                "A\\a.exe",
            ),
            ("%APPDATA%\\A\\a.exe", PathRoot::AppDataRoaming, "A\\a.exe"),
            (
                "C:\\ProgramData\\chocolatey\\bin\\a.exe",
                PathRoot::ProgramData,
                "chocolatey\\bin\\a.exe",
            ),
        ];
        for (legacy, root, rest) in cases {
            let imported = import(
                &json!({"Sample": entry(&file_detection(legacy), &winget_only("A.B"))}),
                &json!({}),
                &[],
            );
            match &find(&imported, "sample").detection {
                DetectionRule::File { candidates } => {
                    assert_eq!(candidates.len(), 1);
                    assert_eq!(candidates[0].root, root);
                    assert_eq!(candidates[0].path, rest);
                }
                other => panic!("expected a file rule, got {other:?}"),
            }
        }
    }

    #[test]
    fn an_absolute_path_under_the_system_drive_gets_that_root() {
        let imported = import(
            &json!({"Sample": entry(&file_detection("C:\\Odd\\a.exe"), &winget_only("A.B"))}),
            &json!({}),
            &[],
        );
        match &find(&imported, "sample").detection {
            DetectionRule::File { candidates } => {
                assert_eq!(candidates.len(), 1);
                assert_eq!(candidates[0].root, PathRoot::SystemDrive);
                assert_eq!(candidates[0].path, "Odd\\a.exe");
            }
            other => panic!("expected a file rule, got {other:?}"),
        }
    }

    #[test]
    fn a_path_with_a_star_is_kept_and_listed() {
        let imported = import(
            &json!({"Sample": entry(&file_detection("%LOCALAPPDATA%\\App\\app-*\\a.exe"), &winget_only("A.B"))}),
            &json!({}),
            &[],
        );
        let DetectionRule::File { candidates } = &find(&imported, "sample").detection else {
            panic!("expected a file rule");
        };
        assert_eq!(candidates[0].path, "App\\app-*\\a.exe");
        assert_eq!(imported.report.wildcard_paths.len(), 1);
        assert!(
            !imported
                .report
                .unmapped
                .contains_key("Detection.File.wildcard")
        );
    }

    #[test]
    fn priorities_above_one_hundred_are_kept_verbatim() {
        let mut value = entry(
            &file_detection("%ProgramFiles%\\a.exe"),
            &winget_only("A.B"),
        );
        value
            .as_object_mut()
            .unwrap()
            .insert("DefaultPriority".into(), json!(212));
        let imported = import(&json!({"Sample": value}), &json!({}), &[]);
        assert_eq!(find(&imported, "sample").priority.get(), 212);
        assert_eq!(imported.report.high_priorities.len(), 1);
    }

    #[test]
    fn the_override_table_has_no_pointless_or_colliding_entry() {
        let mut targets = std::collections::BTreeSet::new();
        let mut sources = std::collections::BTreeSet::new();
        for (from, to) in ID_OVERRIDES {
            assert_ne!(from, to, "{from} overrides itself");
            assert_eq!(
                kebab_case(from),
                from,
                "{from} is not what the rule generates"
            );
            assert_eq!(kebab_case(to), to, "{to} is not in kebab form");
            assert!(AppId::new(to).is_ok(), "{to} is not a valid identifier");
            assert!(sources.insert(from), "{from} is listed twice");
            assert!(targets.insert(to), "{to} is the target of two entries");
        }
        for (from, to) in ID_OVERRIDES {
            assert!(
                !sources.contains(to),
                "{from} -> {to}: the target is itself overridden"
            );
        }
    }

    #[test]
    fn the_override_applies_to_every_reference_to_an_identifier() {
        assert_eq!(identifier_for("VirtualBox"), "virtualbox");
        assert_eq!(identifier_for("GoogleChrome"), "google-chrome");
        let applications = json!({
            "VirtualBox": entry(&file_detection("%ProgramFiles%\\v.exe"), &winget_only("V.V")),
            "Tool": entry(&file_detection("%ProgramFiles%\\t.exe"), &winget_only("T.T")),
        });
        let mut tool = entry(
            &file_detection("%ProgramFiles%\\t.exe"),
            &winget_only("T.T"),
        );
        tool.as_object_mut().unwrap().insert(
            "Dependencies".into(),
            json!([{"AppId": "VirtualBox", "Type": "required", "Reason": "needs it"}]),
        );
        let mut applications = applications;
        applications["Tool"] = tool;
        let profile = json!({"Name": "Base", "Applications": ["VirtualBox", "Tool"]});
        let imported = import(&applications, &json!({}), &[profile]);
        assert_eq!(
            find(&imported, "tool").dependencies[0].app_id.as_str(),
            "virtualbox"
        );
        assert_eq!(
            imported.profiles[0].applications[0].app_id.as_str(),
            "virtualbox"
        );
        assert!(imported.report.profile_problems.is_empty());
        assert_eq!(imported.report.renamed.len(), 1);
    }

    #[test]
    fn the_category_override_fixes_the_digit_case() {
        assert_eq!(category_for("3DPrint"), "3d-print");
        assert_eq!(category_for("CloudStorage"), "cloud-storage");
    }

    #[test]
    fn a_registry_detection_splits_the_hive_off() {
        let detection = json!({"Method": "Registry", "Path": "HKCU:\\SOFTWARE\\Example",
                               "Value": "DisplayName", "VersionKey": "DisplayVersion"});
        let imported = import(
            &json!({"Sample": entry(&detection, &winget_only("A.B"))}),
            &json!({}),
            &[],
        );
        match &find(&imported, "sample").detection {
            DetectionRule::Registry { path, version_key } => {
                assert_eq!(path.hive, HiveScope::CurrentUser);
                assert_eq!(path.path, "SOFTWARE\\Example");
                assert_eq!(version_key.as_deref(), Some("DisplayVersion"));
            }
            other => panic!("expected a registry rule, got {other:?}"),
        }
        assert!(
            imported
                .report
                .unmapped
                .contains_key("Detection.Registry.Value")
        );
    }

    #[test]
    fn command_store_and_feature_detections_keep_their_variants() {
        let command = json!({"Method": "Command", "Command": "git --version",
                             "VersionRegex": "git version (\\d+)"});
        let store = json!({"Method": "StoreApp", "PackageName": "Microsoft.WindowsTerminal"});
        let feature =
            json!({"Method": "WindowsFeature", "Feature": "Containers-DisposableClientVM"});
        let imported = import(
            &json!({
                "C": entry(&command, &winget_only("A.B")),
                "S": entry(&store, &winget_only("A.B")),
                "F": entry(&feature, &winget_only("A.B")),
            }),
            &json!({}),
            &[],
        );
        assert!(matches!(&find(&imported, "c").detection,
            DetectionRule::Command { program, arguments }
                if program == "git" && arguments == &["--version"]));
        assert!(matches!(&find(&imported, "s").detection,
            DetectionRule::StoreApp { family_name } if family_name == "Microsoft.WindowsTerminal"));
        assert!(matches!(
            &find(&imported, "f").detection,
            DetectionRule::WindowsFeature { .. }
        ));
        assert!(
            imported
                .report
                .unmapped
                .contains_key("Detection.Command.VersionRegex")
        );
    }

    #[test]
    fn every_source_kind_is_mapped_and_a_null_is_absent() {
        let sources = json!({"Winget": "A.B", "Chocolatey": "ab", "Store": "9ABC",
                             "DirectUrl": "https://example.invalid/setup.msi",
                             "ExpectedPublisher": "Example Ltd"});
        let imported = import(
            &json!({"Sample": entry(&file_detection("%ProgramFiles%\\a.exe"), &sources)}),
            &json!({}),
            &[],
        );
        let app = find(&imported, "sample");
        let kinds: Vec<SourceKind> = app.sources.iter().map(SourceSpec::kind).collect();
        assert_eq!(
            kinds,
            [
                SourceKind::Winget,
                SourceKind::Chocolatey,
                SourceKind::Store,
                SourceKind::Direct
            ]
        );
        let SourceSpec::Direct(direct) = &app.sources[3] else {
            panic!("expected a direct source");
        };
        assert_eq!(direct.resolver, UrlResolver::Static);
        assert_eq!(direct.expected_publisher.as_deref(), Some("Example Ltd"));
        assert_eq!(app.install.family, InstallerFamily::Msi);

        let only_winget = import(
            &json!({"Sample": entry(&file_detection("%ProgramFiles%\\a.exe"), &winget_only("A.B"))}),
            &json!({}),
            &[],
        );
        let app = find(&only_winget, "sample");
        assert_eq!(app.sources.len(), 1);
        assert_eq!(app.install.family, InstallerFamily::PackageManaged);
    }

    #[test]
    fn urls_that_are_not_static_artifacts_are_classified() {
        let cases = [
            ("https://github.com/o/r/releases", "github-release"),
            ("https://github.com/o/r/releases/latest", "github-release"),
            (
                "https://sourceforge.net/projects/x/files/x_834.exe/download",
                "sourceforge-redirect",
            ),
            (
                "https://get.videolan.org/vlc/last/win64/",
                "directory-listing",
            ),
            (
                "https://discord.com/api/installers/latest?channel=stable",
                "query-endpoint",
            ),
            ("https://aimp.ru/?do=download.file&id=3", "query-endpoint"),
            (
                "https://download.microsoft.com/x/dxwebsetup.exe",
                "online-bootstrapper",
            ),
            (
                "https://github.com/o/r/releases/download/v1/x-win.zip",
                "archive",
            ),
        ];
        for (url, mechanism) in cases {
            let (found, detail) = classify_url(url).unwrap_or_else(|| panic!("{url} is static"));
            assert_eq!(found, mechanism, "{url}");
            assert!(!detail.is_empty());
        }
        for url in [
            "https://github.com/o/r/releases/download/v1.2.3/setup.exe",
            "https://github.com/o/r/releases/latest/download/setup.exe",
            "https://cdn.example.invalid/SteamSetup.exe",
            "https://dl.google.com/chrome/install/GoogleChromeStandaloneEnterprise64.msi",
            "https://aka.ms/dotnet/9.0/dotnet-sdk-win-x64.exe",
        ] {
            assert!(classify_url(url).is_none(), "{url} should be static");
        }
    }

    #[test]
    fn the_online_bootstrapper_is_unsupported_with_the_reason_it_cannot_be_hashed() {
        let imported = import(
            &json!({"DirectX": entry(
                &file_detection("%SystemRoot%\\System32\\d3dx9_43.dll"),
                &direct_only("https://download.microsoft.com/x/dxwebsetup.exe"))}),
            &json!({}),
            &[],
        );
        let SourceSpec::Direct(direct) = &find(&imported, "directx").sources[0] else {
            panic!("expected a direct source");
        };
        match &direct.resolver {
            UrlResolver::Unsupported { mechanism, detail } => {
                assert_eq!(mechanism, "online-bootstrapper");
                assert!(detail.contains("neither hashed nor bundled"));
            }
            other @ (UrlResolver::Static | UrlResolver::Unknown) => {
                panic!("expected an unsupported resolver, got {other:?}")
            }
        }
        assert_eq!(imported.report.unsupported_urls.len(), 1);
    }

    #[test]
    fn a_version_in_the_url_is_reported_as_pinned() {
        assert!(looks_version_pinned(
            "https://github.com/o/r/releases/download/v2.43.0.windows.1/Git.exe"
        ));
        assert!(looks_version_pinned(
            "https://sourceforge.net/p/hwinfo/files/hwi64_834.exe/download"
        ));
        assert!(!looks_version_pinned(
            "https://aka.ms/dotnet/9.0/dotnet-sdk-win-x64.exe"
        ));
        assert!(!looks_version_pinned(
            "https://dl.google.com/chrome/GoogleChromeStandaloneEnterprise64.msi"
        ));
    }

    #[test]
    fn download_data_supplies_arguments_and_the_database_wins_a_disagreement() {
        let mut battle_entry = entry(
            &file_detection(r"%ProgramFiles(x86)%\Battle.net\Battle.net.exe"),
            &direct_only("https://downloader.example.invalid/getInstaller?os=win"),
        );
        battle_entry
            .as_object_mut()
            .unwrap()
            .insert("InstallArguments".into(), json!("--headless --locale=frFR"));
        let applications = json!({
            "Steam": entry(&file_detection("%ProgramFiles(x86)%\\Steam\\steam.exe"),
                &direct_only("https://cdn.example.invalid/SteamSetup.exe")),
            "BattleNet": battle_entry,
        });
        let downloads = json!({"directDownloads": {"applications": {
            "Steam": {"url": "https://cdn.example.invalid/SteamSetup.exe", "silentArgs": "/S",
                      "sha256": "SKIP_VALIDATION"},
            "BattleNet": {"url": "https://downloader.example.invalid/getInstallerForGame",
                          "silentArgs": "--lang=enUS --installpath=\"C:\\Program Files\\B\""},
        }}});
        let imported = import(&applications, &downloads, &[]);

        let steam = find(&imported, "steam");
        assert_eq!(steam.install.arguments, ["/S"]);
        let SourceSpec::Direct(direct) = &steam.sources[0] else {
            panic!("expected a direct source");
        };
        assert!(direct.sha256.is_none());
        assert_eq!(imported.report.skipped_validations, ["steam"]);

        let battle = find(&imported, "battle-net");
        assert_eq!(battle.install.arguments, ["--headless", "--locale=frFR"]);
        let fields: Vec<&str> = imported
            .report
            .disagreements
            .iter()
            .filter(|item| item.app.as_str() == "battle-net")
            .map(|item| item.field)
            .collect();
        assert_eq!(fields, ["DirectUrl", "install arguments"]);
    }

    #[test]
    fn a_download_entry_for_an_application_with_no_direct_url_is_noted_not_imported() {
        let applications = json!({
            "MozillaFirefox": entry(&file_detection("%ProgramFiles%\\Mozilla Firefox\\firefox.exe"),
                &winget_only("Mozilla.Firefox")),
        });
        let downloads = json!({"directDownloads": {"applications": {
            "Firefox": {"url": "https://download.example.invalid/?product=firefox-latest",
                        "silentArgs": "-ms"},
        }}});
        let imported = import(&applications, &downloads, &[]);
        assert_eq!(find(&imported, "mozilla-firefox").sources.len(), 1);
        assert!(
            imported
                .report
                .notes
                .iter()
                .any(|note| note.contains("mozilla-firefox"))
        );
    }

    #[test]
    fn restrictions_dependencies_notes_and_exit_codes_are_carried() {
        let mut value = entry(
            &file_detection("%ProgramFiles%\\a.exe"),
            &winget_only("A.B"),
        );
        let object = value.as_object_mut().unwrap();
        object.insert(
            "EnvironmentRestrictions".into(),
            json!(["WindowsSandbox", "VMware", "!Sandbox"]),
        );
        object.insert(
            "Dependencies".into(),
            json!([{"AppId": "Git", "Type": "recommended",
                      "Reason": "source control", "MinVersion": "2.0"}]),
        );
        object.insert("Notes".into(), json!("A note."));
        object.insert("KnownIssues".into(), json!("Crashes."));
        object.insert(
            "InstallationOptions".into(),
            json!({"ValidExitCodes": [0, -1_073_740_791], "IgnoreExitCodeIfFileExists": true}),
        );
        object.insert("PreferredUpdateSource".into(), json!("Chocolatey"));
        object.insert(
            "SourceEvidence".into(),
            json!({"Winget": {"Identifier": "A.B", "Reason": null}}),
        );
        let imported = import(&json!({"Sample": value}), &json!({}), &[]);
        let app = find(&imported, "sample");
        assert_eq!(
            app.environment_restrictions,
            [
                EnvironmentRestriction::ExcludedIn {
                    environment: Environment::WindowsSandbox
                },
                EnvironmentRestriction::ExcludedIn {
                    environment: Environment::VMware
                },
                EnvironmentRestriction::ExcludedIn {
                    environment: Environment::WindowsSandbox
                },
            ]
        );
        assert_eq!(imported.report.environment_corrections.len(), 1);
        assert_eq!(app.dependencies[0].app_id.as_str(), "git");
        assert_eq!(app.dependencies[0].kind, DependencyKind::Recommended);
        assert_eq!(app.dependencies[0].min_version, None);
        assert_eq!(
            imported.report.unmapped["entry.Dependencies.MinVersion"].subjects,
            ["Sample"]
        );
        assert_eq!(app.known_issues, ["Crashes."]);
        assert!(app.maintainer_notes[0].contains("A note."));
        assert!(
            app.maintainer_notes
                .iter()
                .any(|note| note.contains("Identifier=A.B"))
        );
        assert_eq!(app.install.extra_success_exit_codes, [-1_073_740_791]);
        assert_eq!(app.preferred_update_source, Some(SourceKind::Chocolatey));
        assert_eq!(app.tags, ["example"]);
        assert!(
            imported
                .report
                .unmapped
                .contains_key("entry.InstallationOptions.IgnoreExitCodeIfFileExists")
        );
    }

    #[test]
    fn the_dropped_process_viewer_is_replaced_in_the_catalog_and_every_profile() {
        let mut dropped = entry(
            &file_detection("%ProgramFiles%\\Process Hacker 2\\ProcessHacker.exe"),
            &json!({"Winget": null, "Chocolatey": "processhacker", "Store": null, "DirectUrl": null}),
        );
        let object = dropped.as_object_mut().unwrap();
        object.insert("Tags".into(), json!(["diagnostic", "process"]));
        object.insert("DefaultPriority".into(), json!(17));
        object.insert("DefaultRequired".into(), json!(true));
        let applications = json!({
            "ProcessHacker": dropped,
            "Vlc": entry(&file_detection("%ProgramFiles%\\v.exe"), &winget_only("V.V")),
        });
        let profile = json!({"Name": "Base", "Description": "d", "Version": "1", "Inherits": [],
            "Applications": ["Vlc", "ProcessHacker"], "SystemConfig": {"a": 1}});
        let imported = import(&applications, &json!({}), &[profile]);

        assert!(
            imported
                .applications
                .iter()
                .all(|app| app.id.as_str() != "process-hacker")
        );
        let replacement = find(&imported, "system-informer");
        assert_eq!(replacement.name, "System Informer");
        assert_eq!(replacement.category.as_str(), "system");
        assert_eq!(replacement.priority.get(), 17);
        assert!(replacement.default_required);
        assert_eq!(replacement.tags, ["diagnostic", "process"]);
        assert!(!replacement.verified);
        assert!(replacement.last_verified.is_none());
        assert!(matches!(&replacement.sources[0],
            SourceSpec::Winget { id } if id == "WinsiderSS.SystemInformer"));

        let ids: Vec<&str> = imported.profiles[0]
            .applications
            .iter()
            .map(|entry| entry.app_id.as_str())
            .collect();
        assert_eq!(ids, ["vlc", "system-informer"]);
        assert!(
            imported
                .report
                .unmapped
                .contains_key("profile.SystemConfig")
        );
        assert!(imported.report.profile_problems.is_empty());
    }

    #[test]
    fn a_non_ascii_character_in_a_name_or_description_reaches_the_imported_application() {
        let root = tempfile::tempdir().unwrap();
        let database_dir = root.path().join("Apps").join("Database");
        std::fs::create_dir_all(&database_dir).unwrap();
        std::fs::create_dir_all(root.path().join("Config")).unwrap();
        std::fs::create_dir_all(root.path().join("Profiles")).unwrap();
        let mut value = entry(
            &file_detection(r"%ProgramFiles%\a.exe"),
            &winget_only("A.B"),
        );
        let object = value.as_object_mut().unwrap();
        object.insert("Name".into(), json!("Caf\u{e9} Player"));
        object.insert(
            "Description".into(),
            json!("A media player named after a caf\u{e9}."),
        );
        let database = json!({"Applications": {"Player": value}});
        std::fs::write(
            database_dir.join("applications.json"),
            serde_json::to_vec(&database).unwrap(),
        )
        .unwrap();
        std::fs::write(
            root.path().join("Config").join("download-sources.json"),
            "{}",
        )
        .unwrap();

        let imported = run_import(root.path()).unwrap();

        let app = find(&imported, "player");
        assert_eq!(app.name, "Caf\u{e9} Player");
        assert_eq!(app.description, "A media player named after a caf\u{e9}.");
    }

    #[test]
    fn a_repeated_parent_and_a_minimum_version_give_files_that_read_back() {
        let mut value = entry(
            &file_detection("%ProgramFiles%\\a.exe"),
            &winget_only("A.B"),
        );
        value.as_object_mut().unwrap().insert(
            "Dependencies".into(),
            json!([{"AppId": "Sample", "Type": "optional", "MinVersion": "2.0"}]),
        );
        let base = json!({"Name": "Base", "Applications": []});
        let extra = json!({"Name": "Extra", "Applications": []});
        let child = json!({"Name": "Child", "Inherits": ["Base", "Extra", "Base"],
            "Applications": ["Sample"]});
        let imported = import(&json!({"Sample": value}), &json!({}), &[base, extra, child]);
        let parents: Vec<&str> = imported
            .profiles
            .iter()
            .find(|profile| profile.name.as_str() == "child")
            .unwrap()
            .inherits
            .iter()
            .map(ProfileName::as_str)
            .collect();
        assert_eq!(parents, ["extra", "base"]);

        let root = tempfile::tempdir().unwrap();
        imported.write_to(root.path()).unwrap();
        let read = crate::catalog::toml_io::read_directory(root.path()).unwrap();
        assert_eq!(read.profiles, imported.profiles);
        assert_eq!(read.applications, imported.applications);
    }

    #[test]
    fn a_name_outside_ascii_that_becomes_an_identifier_is_refused_naming_it() {
        let sample = || {
            entry(
                &file_detection("%ProgramFiles%\\a.exe"),
                &winget_only("A.B"),
            )
        };
        let mut category = sample();
        category["Category"] = json!("Utilit\u{e9}");
        let cases = [
            (
                json!({"Caf\u{e9}Player": sample()}),
                None,
                "Caf\u{e9}Player",
            ),
            (json!({"Sample": category}), None, "Utilit\u{e9}"),
            (
                json!({"Sample": sample()}),
                Some(json!({"Name": "\u{c9}cole"})),
                "\u{c9}cole",
            ),
            (
                json!({"Sample": sample()}),
                Some(json!({"Name": "Child", "Inherits": ["Bas\u{e9}"]})),
                "Bas\u{e9}",
            ),
        ];
        for (applications, profile, original) in cases {
            let database = json!({"Applications": applications});
            let profiles: Vec<Value> = profile.into_iter().collect();
            let error = import_values(&database, &json!({}), &profiles).unwrap_err();
            assert!(
                matches!(&error, ImportError::Shape { what, .. } if what.ends_with(original)),
                "{original}: {error:?}"
            );
        }
    }

    #[test]
    fn two_keys_that_become_one_identifier_are_refused() {
        let applications = json!({
            "GoogleChrome": entry(&file_detection("%ProgramFiles%\\a.exe"), &winget_only("A.B")),
            "Google-Chrome": entry(&file_detection("%ProgramFiles%\\a.exe"), &winget_only("A.B")),
        });
        let database = json!({"Applications": applications});
        assert!(import_values(&database, &json!({}), &[]).is_err());
    }

    #[test]
    fn arguments_are_split_on_spaces_outside_quotes() {
        assert_eq!(
            split_arguments("/install /quiet /norestart"),
            ["/install", "/quiet", "/norestart"]
        );
        assert_eq!(
            split_arguments("--path=\"C:\\A B\" -s"),
            ["--path=C:\\A B", "-s"]
        );
    }

    /// Regenerates the shipped catalog and the report from the legacy product. It is the
    /// importer's entry point until the command line exposes it, so it only runs when asked:
    /// `WINFORGE_LEGACY_ROOT=... WINFORGE_CATALOG_OUT=... WINFORGE_REPORT_OUT=... cargo test
    /// -p winforge-core regenerate_catalog_from_legacy -- --ignored`.
    #[test]
    #[ignore = "reads the legacy product and rewrites the shipped catalog"]
    fn regenerate_catalog_from_legacy() {
        let root = PathBuf::from(std::env::var("WINFORGE_LEGACY_ROOT").unwrap());
        let out = PathBuf::from(std::env::var("WINFORGE_CATALOG_OUT").unwrap());
        let report_out = PathBuf::from(std::env::var("WINFORGE_REPORT_OUT").unwrap());
        let imported = run_import(&root).unwrap();
        assert!(
            imported.report.unused_overrides.is_empty(),
            "{:?}",
            imported.report.unused_overrides
        );
        assert!(
            imported.report.profile_problems.is_empty(),
            "{:?}",
            imported.report.profile_problems
        );
        let catalog = imported.catalog("legacy-import").unwrap();
        for profile in catalog.profiles() {
            catalog.resolve_profile(&profile.name).unwrap();
        }
        imported.write_to(&out).unwrap();
        std::fs::create_dir_all(report_out.parent().unwrap()).unwrap();
        std::fs::write(&report_out, imported.report.to_markdown()).unwrap();
        assert!(
            catalog
                .profile(&ProfileName::new("base").unwrap())
                .is_some()
        );
    }
}
