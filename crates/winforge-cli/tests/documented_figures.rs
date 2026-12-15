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

//! The mechanical figures the project documentation states.
//!
//! `docs/roadmap.md` and `docs/decisions.md` quote counts taken from the shipped catalog and
//! from the Fluent translation files. A count that was true when it was written goes stale
//! the day an entry is added. This test recomputes each count from the typed model and
//! compares it with the figure the documents state.
//!
//! The marker syntax cannot be quoted inside either document: the parser treats any literal
//! occurrence of it as a marker.
//!
//! A figure is tied to its sentence by an HTML comment, `figure: name = value`, at the end
//! of the line that carries the digits. The test fails when the value differs from the
//! measurement. Only present facts about the catalog or the assets are marked, whatever date
//! the sentence says they were measured on: the date is provenance. A retracted value, or the
//! result of an event that cannot be recomputed, is left unmarked and is invisible here.
//!
//! Figures stated in a Rust doc comment are locked the same way, with a second marker form: a
//! plain `//` line, `figure: name = value`, which rustdoc never renders. See `RUST_SOURCES`.
//!
//! Nothing is counted from the text of a file: the catalog goes through the typed model and
//! the Fluent files through the real parser.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::detection::{DetectionRule, HiveScope, PathRoot, looks_user_profile_only};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_core::{Application, EnvironmentRestriction};

/// The documents that carry figure markers, relative to the repository root.
const DOCUMENTS: [&str; 4] = [ROADMAP, DECISIONS, README, README_FRENCH];
const ROADMAP: &str = "docs/roadmap.md";
const DECISIONS: &str = "docs/decisions.md";
const README: &str = "README.md";
const README_FRENCH: &str = "README.fr.md";

/// The Rust sources that carry figure markers, relative to the repository root, each with the
/// number of markers it must hold. A renamed or deleted marker changes the number and fails
/// the guard, for the reason `EXPECTED_ROADMAP_MARKERS` gives.
///
/// The form is a plain `//` comment line, `// figure: name = value`, never a `///` or `//!`
/// line, so that nothing appears in the rendered documentation. It loses one property of the
/// Markdown form. In Markdown the marker sits on the claim's own line, so whoever edits the
/// sentence sees it. In Rust it sits in one contiguous comment block below the doc block, so
/// that block must name which sentences it covers, and whoever edits a sentence there has to
/// look below the doc comment for the markers.
const RUST_SOURCES: [(&str, usize); 5] = [
    (DETECTION_SOURCE, EXPECTED_DETECTION_MARKERS),
    (SOURCE_SOURCE, EXPECTED_SOURCE_MARKERS),
    (WINGET_DRIVER_SOURCE, EXPECTED_WINGET_DRIVER_MARKERS),
    (PLANNER_SOURCE, EXPECTED_PLANNER_MARKERS),
    (BOOTSTRAP_SOURCE, EXPECTED_BOOTSTRAP_MARKERS),
];
const DETECTION_SOURCE: &str = "crates/winforge-core/src/detection.rs";
const SOURCE_SOURCE: &str = "crates/winforge-core/src/source.rs";
const WINGET_DRIVER_SOURCE: &str = "crates/winforge-engine/src/drivers/winget.rs";
const PLANNER_SOURCE: &str = "crates/winforge-engine/src/planner.rs";
const BOOTSTRAP_SOURCE: &str = "crates/winforge-engine/src/bootstrap.rs";
const EXPECTED_DETECTION_MARKERS: usize = 5;
const EXPECTED_SOURCE_MARKERS: usize = 4;
const EXPECTED_WINGET_DRIVER_MARKERS: usize = 1;
const EXPECTED_PLANNER_MARKERS: usize = 2;
const EXPECTED_BOOTSTRAP_MARKERS: usize = 2;

/// The folder walked for Rust sources, relative to the repository root. Every `.rs` file under
/// it is read, so a marker in a file that `RUST_SOURCES` does not list is found and refused
/// instead of being ignored.
const RUST_ROOT: &str = "crates";

/// The line prefix of a marker in a Rust source. A `///` or `//!` line does not start with it.
const RUST_MARKER: &str = "// figure: ";

/// The marker that opens a claim about the catalog or the assets as they are now.
const MARKER: &str = "<!-- figure: ";
/// What closes a marker.
const MARKER_END: &str = " -->";

/// How many markers each document carries. A renamed or deleted marker changes its
/// document's number and fails the guard, so a figure cannot silently leave it, and a marker
/// moved from one document to the other fails both. Raise a number on purpose when a new
/// figure is marked.
const EXPECTED_ROADMAP_MARKERS: usize = 40;
const EXPECTED_DECISIONS_MARKERS: usize = 43;
const EXPECTED_README_MARKERS: usize = 4;
const EXPECTED_README_FRENCH_MARKERS: usize = 4;

/// The line that opens the freeze list in the roadmap, matched as a prefix so the heading's
/// tail can be reworded without silently measuring nothing.
const FREEZE_HEADING_PREFIX: &str = "## Before the first release freezes";
/// Any other heading of that level ends the freeze section.
const SECTION_HEADING_PREFIX: &str = "## ";
/// An item of the freeze list starts a line, at column zero, with this.
const FREEZE_ITEM_PREFIX: &str = "- **";
/// What the text after `FREEZE_ITEM_PREFIX` begins with when the item is closed.
const FREEZE_CLOSED_PREFIX: &str = "Closed on";
/// What the text after `FREEZE_ITEM_PREFIX` begins with when the item is partly closed.
const FREEZE_PARTLY_CLOSED_PREFIX: &str = "Partly closed on";

/// The text a winget publisher-hash wildcard has in a file candidate. The detection rules
/// that look inside the winget package folder end it with `_Microsoft.Winget.Source_` and a
/// hash. In 15 entries the wildcard IS that hash. In a few others the hash is written out
/// and the wildcard stands for a file name (`google-antigravity-cli`), which is a different
/// claim and is deliberately not counted here.
const PUBLISHER_HASH_WILDCARD: &str = "_Microsoft.Winget.Source_*";

/// The Fluent files whose install keys are counted, relative to the repository root.
const FLUENT_CLI_ENGLISH: &str = "crates/winforge-cli/i18n/en/winforge-cli.ftl";
const FLUENT_GUI_ENGLISH: &str = "crates/winforge-gui/i18n/en/winforge-gui.ftl";
/// The folders `find_gaps` compares, language by language.
const FLUENT_CLI_DIR: &str = "crates/winforge-cli/i18n";
const FLUENT_GUI_DIR: &str = "crates/winforge-gui/i18n";
/// What a message id contains to count as an install key.
const INSTALL_KEY_FRAGMENT: &str = "install";

/// The catalog folder on disk, relative to the repository root.
const CATALOG_APPS_DIR: &str = "catalog/apps";
/// The profiles folder on disk, relative to the repository root.
const CATALOG_PROFILES_DIR: &str = "catalog/profiles";

/// One decimal digit of a share is stored in tenths of a percent.
const TENTHS_PER_PERCENT: usize = 10;
const PERCENT_SCALE: usize = 100 * TENTHS_PER_PERCENT;

/// The repository root: from `crates/winforge-cli`, two levels up.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two levels under the repository root")
        .to_owned()
}

fn read_text(relative: &str) -> String {
    let path = repository_root().join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is unreadable: {error}", path.display()))
}

fn catalog() -> Catalog {
    shipped_catalog().expect("the shipped catalog loads")
}

fn has_source(application: &Application, wanted: SourceKind) -> bool {
    application
        .sources
        .iter()
        .any(|source| source.kind() == wanted)
}

fn file_candidates(application: &Application) -> &[winforge_core::detection::FileCandidate] {
    match &application.detection {
        DetectionRule::File { candidates } => candidates,
        _ => &[],
    }
}

fn has_direct(application: &Application) -> bool {
    has_source(application, SourceKind::Direct)
}

/// Whether the entry pins a digest. The digest lives on the direct source
/// (`DirectSource::sha256`); no other source kind or table carries one.
fn is_digest_pinned(application: &Application) -> bool {
    application
        .sources
        .iter()
        .any(|source| matches!(source, SourceSpec::Direct(direct) if direct.sha256.is_some()))
}

/// Whether the entry has a direct source whose URL this program can resolve, which is what
/// `UrlResolver::is_supported` answers. Not a match on one resolver kind: a second supported
/// kind would then silently stop counting.
fn has_static_direct(application: &Application) -> bool {
    application.sources.iter().any(
        |source| matches!(source, SourceSpec::Direct(direct) if direct.resolver.is_supported()),
    )
}

/// One walk over the file candidates: how many entries hold a wildcard candidate, and how
/// many wildcard candidates there are. Two units that were once confused, so they come out of
/// the same loop.
fn wildcard_counts(applications: &[&Application]) -> (usize, usize) {
    let (mut entries, mut candidates) = (0, 0);
    for application in applications {
        let here = file_candidates(application)
            .iter()
            .filter(|candidate| candidate.path.contains('*'))
            .count();
        entries += usize::from(here > 0);
        candidates += here;
    }
    (entries, candidates)
}

/// How many distinct (root, parent directory) pairs the wildcard candidates search in. For
/// each wildcard candidate the parent is the path before the first component that contains
/// `*`, so `Python3*\python.exe` has the empty parent under its root. This counts a unit
/// that is neither an entry nor a candidate.
fn wildcard_parents(applications: &[&Application]) -> usize {
    let mut parents = std::collections::HashSet::new();
    for application in applications {
        for candidate in file_candidates(application) {
            if !candidate.path.contains('*') {
                continue;
            }
            let parent: Vec<&str> = candidate
                .path
                .split('\\')
                .take_while(|component| !component.contains('*'))
                .collect();
            parents.insert((candidate.root, parent.join("\\")));
        }
    }
    parents.len()
}

/// Whether the entry's registry rule searches the current user hive, alone or with the
/// machine hive.
fn touches_current_user(application: &Application) -> bool {
    matches!(
        &application.detection,
        DetectionRule::Registry { path, .. }
            if matches!(path.hive, HiveScope::CurrentUser | HiveScope::MachineAndUser)
    )
}

/// The environment a restriction names, whichever way round the restriction goes.
const fn environment_of(restriction: EnvironmentRestriction) -> Environment {
    match restriction {
        EnvironmentRestriction::ExcludedIn { environment }
        | EnvironmentRestriction::OnlyIn { environment } => environment,
    }
}

/// Whether the entry has a restriction whose environment is Windows Sandbox (`sandbox`) or
/// any other environment (not `sandbox`).
fn restricted_in_sandbox(application: &Application, sandbox: bool) -> bool {
    application
        .environment_restrictions
        .iter()
        .any(|restriction| (environment_of(*restriction) == Environment::WindowsSandbox) == sandbox)
}

/// Whether the entry detects by a registry rule whose key sits under the uninstall subtree.
/// The key is nested: `[detection.path]` holds `hive`, `path` and `view`, and the path text
/// is that table's `path`, not a string on `[detection]`.
fn registry_under_uninstall(application: &Application) -> Option<HiveScope> {
    match &application.detection {
        DetectionRule::Registry { path, .. }
            if path.path.contains("CurrentVersion") && path.path.contains("Uninstall") =>
        {
            Some(path.hive)
        }
        _ => None,
    }
}

/// A share of `part` over `whole` as a percentage with one decimal, rounded half up.
fn share(part: usize, whole: usize) -> String {
    let tenths = (part * PERCENT_SCALE + whole / 2) / whole;
    format!(
        "{}.{}",
        tenths / TENTHS_PER_PERCENT,
        tenths % TENTHS_PER_PERCENT
    )
}

/// How many message ids of one Fluent file carry the install fragment. The real parser
/// reads the file: a key whose value starts on the next line, or that has no space after
/// the equals sign, is a message like any other and a line-anchored grep misses it.
fn install_keys(relative: &str) -> usize {
    let source = read_text(relative);
    let messages = winforge_i18n::message_variables(&source)
        .unwrap_or_else(|line| panic!("{relative} does not parse, first error near line {line}"));
    messages
        .keys()
        .filter(|key| key.contains(INSTALL_KEY_FRAGMENT))
        .count()
}

/// The Fluent measurements, English files only: the key sets of both languages are proved
/// identical by a separate test, so counting one language is a consequence and not a habit.
fn add_fluent_measurements(values: &mut BTreeMap<&'static str, String>) {
    let cli = install_keys(FLUENT_CLI_ENGLISH);
    let gui = install_keys(FLUENT_GUI_ENGLISH);
    values.insert("fluent-install-keys-cli", cli.to_string());
    values.insert("fluent-install-keys-gui", gui.to_string());
    // The sum of the two, never a third count.
    values.insert("fluent-install-keys-total", (cli + gui).to_string());
}

/// The measurements about sources, profiles, restrictions and registry keys.
fn add_structure_measurements(
    values: &mut BTreeMap<&'static str, String>,
    catalog: &Catalog,
    applications: &[&Application],
) {
    let count = |predicate: &dyn Fn(&Application) -> bool| {
        applications
            .iter()
            .filter(|application| predicate(application))
            .count()
    };
    let mut put = |name: &'static str, value: usize| {
        values.insert(name, value.to_string());
    };
    put(
        "store-sources",
        count(&|a| has_source(a, SourceKind::Store)),
    );
    put("catalog-profiles", catalog.profiles().count());
    put(
        "elevation-required-entries",
        count(&|a| a.install.requires_elevation),
    );
    put(
        "detection-store-app-rules",
        count(&|a| matches!(a.detection, DetectionRule::StoreApp { .. })),
    );
    put(
        "detection-command-rules",
        count(&|a| matches!(a.detection, DetectionRule::Command { .. })),
    );
    put(
        "detection-windows-feature-rules",
        count(&|a| matches!(a.detection, DetectionRule::WindowsFeature { .. })),
    );
    put(
        "per-user-false-with-user-profile-detection",
        count(&|a| !a.install.per_user && looks_user_profile_only(&a.detection)),
    );
    put("per-user-entries", count(&|a| a.install.per_user));
    put(
        "sandbox-restricted-entries",
        count(&|a| restricted_in_sandbox(a, true)),
    );
    put(
        "hypervisor-restricted-entries",
        count(&|a| restricted_in_sandbox(a, false)),
    );
    put(
        "registry-rules-under-uninstall",
        count(&|a| registry_under_uninstall(a).is_some()),
    );
    // Of the uninstall-subtree rules, the ones that cover both scopes.
    put(
        "converted-registry-rules",
        count(&|a| registry_under_uninstall(a) == Some(HiveScope::MachineAndUser)),
    );
    // By hive alone, with no condition on the path. It equals `converted-registry-rules`
    // today only because all 9 machine-and-user rules sit inside the uninstall subtree. The
    // day one is written outside it, the two figures part company, which is why they are
    // two measurements.
    put(
        "registry-rules-both-scopes",
        count(&|a| {
            matches!(
                &a.detection,
                DetectionRule::Registry { path, .. } if path.hive == HiveScope::MachineAndUser
            )
        }),
    );
    put(
        "program-files-x86-candidates",
        applications
            .iter()
            .flat_map(|a| file_candidates(a))
            .filter(|candidate| candidate.root == PathRoot::ProgramFilesX86)
            .count(),
    );
}

/// How the items of the roadmap's freeze list stand, read from the document itself.
#[derive(Default)]
struct FreezeList {
    total: usize,
    closed: usize,
    partly_closed: usize,
    open: usize,
    /// The first words of each open item, to catch a status header written in a form the
    /// parser does not know and would silently file as open.
    open_headers: Vec<String>,
}

/// Parse the freeze section of `docs/roadmap.md` by the list's written convention.
fn freeze_list() -> FreezeList {
    let text = read_text(ROADMAP);
    let mut list = FreezeList::default();
    let mut in_section = false;
    for line in text.lines() {
        if line.starts_with(FREEZE_HEADING_PREFIX) {
            in_section = true;
            continue;
        }
        if in_section && line.starts_with(SECTION_HEADING_PREFIX) {
            break;
        }
        let Some(header) = in_section
            .then(|| line.strip_prefix(FREEZE_ITEM_PREFIX))
            .flatten()
        else {
            continue;
        };
        list.total += 1;
        if header.starts_with(FREEZE_CLOSED_PREFIX) {
            list.closed += 1;
        } else if header.starts_with(FREEZE_PARTLY_CLOSED_PREFIX) {
            list.partly_closed += 1;
        } else {
            list.open += 1;
            list.open_headers.push(header.chars().take(40).collect());
        }
    }
    list
}

/// The measurements about the roadmap's freeze list.
fn add_freeze_measurements(values: &mut BTreeMap<&'static str, String>) {
    let freeze = freeze_list();
    for (name, value) in [
        ("freeze-items", freeze.total),
        ("freeze-items-closed", freeze.closed),
        ("freeze-items-partly-closed", freeze.partly_closed),
        ("freeze-items-open", freeze.open),
    ] {
        values.insert(name, value.to_string());
    }
}

/// Every measurement, by the name a marker uses, as the text the documents state.
fn measurements() -> BTreeMap<&'static str, String> {
    let catalog = catalog();
    let total = catalog.len();
    let mut values: BTreeMap<&'static str, String> = BTreeMap::new();
    let mut put = |name: &'static str, value: usize| {
        values.insert(name, value.to_string());
    };

    let applications: Vec<&Application> = catalog.applications().collect();
    let count = |predicate: &dyn Fn(&Application) -> bool| {
        applications
            .iter()
            .filter(|application| predicate(application))
            .count()
    };

    let winget = count(&|a| has_source(a, SourceKind::Winget));
    let direct = count(&|a| has_source(a, SourceKind::Direct));
    let winget_without_vendor =
        count(&|a| has_source(a, SourceKind::Winget) && !has_source(a, SourceKind::Direct));
    let resolvable = count(&has_static_direct);
    let resolvable_unattended = count(&|a| has_static_direct(a) && a.install.can_run_unattended());
    let direct_not_unattended =
        count(&|a| has_source(a, SourceKind::Direct) && !a.install.can_run_unattended());

    put("catalog-applications", total);
    put("winget-sources", winget);
    put(
        "chocolatey-sources",
        count(&|a| has_source(a, SourceKind::Chocolatey)),
    );
    put("winget-without-vendor-url", winget_without_vendor);
    put(
        "neither-winget-nor-vendor-url",
        count(&|a| !has_source(a, SourceKind::Winget) && !has_source(a, SourceKind::Direct)),
    );
    put(
        "detection-file-rules",
        count(&|a| matches!(a.detection, DetectionRule::File { .. })),
    );
    put(
        "detection-registry-rules",
        count(&|a| matches!(a.detection, DetectionRule::Registry { .. })),
    );
    // Through the gap report, not a recount: this is the number the validator prints.
    put(
        "detection-unimplemented-entries",
        catalog.gaps().detection_unsupported.len(),
    );
    put("wildcard-entries", wildcard_counts(&applications).0);
    put(
        "wildcard-parent-directories",
        wildcard_parents(&applications),
    );
    put(
        "publisher-hash-wildcard-entries",
        count(&|a| {
            file_candidates(a)
                .iter()
                .any(|candidate| candidate.path.contains(PUBLISHER_HASH_WILDCARD))
        }),
    );
    put(
        "environment-restrictions",
        applications
            .iter()
            .map(|a| a.environment_restrictions.len())
            .sum(),
    );
    put(
        "environment-restriction-entries",
        count(&|a| !a.environment_restrictions.is_empty()),
    );
    put("direct-sources", direct);
    put("digest-pinned-entries", count(&is_digest_pinned));
    put(
        "direct-unpinned",
        count(&|a| has_direct(a) && !is_digest_pinned(a)),
    );
    put(
        "direct-resolvable-unpinned",
        count(&|a| has_static_direct(a) && !is_digest_pinned(a)),
    );
    put("direct-resolvable", resolvable);
    put("direct-resolvable-unattended", resolvable_unattended);
    put("direct-not-unattended", direct_not_unattended);
    put("registry-rules-touching-hkcu", count(&touches_current_user));

    add_structure_measurements(&mut values, &catalog, &applications);
    add_fluent_measurements(&mut values);
    add_freeze_measurements(&mut values);
    values.insert("winget-source-share", share(winget, total));
    values.insert("direct-source-share", share(direct, total));
    values.insert(
        "winget-without-vendor-url-share",
        share(winget_without_vendor, total),
    );
    values
}

/// One marker found in a document.
struct Marker {
    file: String,
    line: usize,
    name: String,
    value: String,
}

/// Every marker of one document, in file order.
fn markers_in(file: &str) -> Vec<Marker> {
    let mut found = Vec::new();
    for (index, text) in read_text(file).lines().enumerate() {
        let line = index + 1;
        let mut rest = text;
        while let Some(start) = rest.find(MARKER) {
            let after = &rest[start + MARKER.len()..];
            let end = after
                .find(MARKER_END)
                .unwrap_or_else(|| panic!("{file}:{line}: a marker is not closed"));
            let (name, value) = after[..end]
                .split_once(" = ")
                .unwrap_or_else(|| panic!("{file}:{line}: a marker is not `name = value`"));
            found.push(Marker {
                file: file.to_owned(),
                line,
                name: name.to_owned(),
                value: value.to_owned(),
            });
            rest = &after[end..];
        }
    }
    found
}

/// Every marker of one Rust source, in file order. Only a line that, once indented, starts
/// with `// figure: ` is a marker, so a doc comment that quotes the form is not one.
fn rust_markers_in(file: &str) -> Vec<Marker> {
    let mut found = Vec::new();
    for (index, text) in read_text(file).lines().enumerate() {
        let line = index + 1;
        let Some(rest) = text.trim_start().strip_prefix(RUST_MARKER) else {
            continue;
        };
        let (name, value) = rest
            .split_once(" = ")
            .unwrap_or_else(|| panic!("{file}:{line}: a marker is not `name = value`"));
        found.push(Marker {
            file: file.to_owned(),
            line,
            name: name.trim().to_owned(),
            value: value.trim().to_owned(),
        });
    }
    found
}

/// Every `.rs` file under `RUST_ROOT`, recursively, as a path relative to the repository root
/// with `/` separators, sorted.
fn rust_files() -> Vec<String> {
    fn walk(directory: &Path, root: &Path, found: &mut Vec<String>) {
        let entries = fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()));
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path
                    .strip_prefix(root)
                    .expect("a walked path is under the repository root");
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let root = repository_root();
    let mut found = Vec::new();
    walk(&root.join(RUST_ROOT), &root, &mut found);
    found.sort();
    found
}

/// The folders at the repository root that the Markdown walk does not enter, each with the
/// reason. Nothing else is skipped: the walk covers the repository root and every folder
/// under it, so a marker in `docs/release-notes/`, in `docs/fr/` or in a README is found.
const MARKDOWN_SKIPPED: [(&str, &str); 4] = [
    (".git", "version control internals, not documentation"),
    ("target", "build output, regenerated and never versioned"),
    (
        ".claude",
        "agent worktrees and settings: copies of the documents, never versioned",
    ),
    (
        "local",
        "private working notes, ignored by git and never published",
    ),
];

/// Every `.md` file of the repository outside `MARKDOWN_SKIPPED`, recursively, as a path
/// relative to the repository root with `/` separators, sorted.
fn markdown_files() -> Vec<String> {
    fn walk(directory: &Path, root: &Path, found: &mut Vec<String>) {
        let entries = fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()));
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .expect("a walked path is under the repository root")
                .to_string_lossy()
                .replace('\\', "/");
            if path.is_dir() {
                if !MARKDOWN_SKIPPED.iter().any(|(name, _)| *name == relative) {
                    walk(&path, root, found);
                }
            } else if path.extension().is_some_and(|extension| extension == "md") {
                found.push(relative);
            }
        }
    }
    let root = repository_root();
    let mut found = Vec::new();
    walk(&root, &root, &mut found);
    found.sort();
    found
}

/// Every marker of every document and of every Rust source under `RUST_ROOT`, listed or not.
fn all_markers() -> Vec<Marker> {
    let documents = DOCUMENTS.into_iter().flat_map(markers_in);
    let sources = rust_files()
        .into_iter()
        .flat_map(|file| rust_markers_in(&file));
    documents.chain(sources).collect()
}

#[test]
fn every_documented_figure_matches_the_catalog() {
    let measured = measurements();
    let mut report = String::new();
    for marker in &all_markers() {
        let Some(actual) = measured.get(marker.name.as_str()) else {
            continue;
        };
        if *actual != marker.value {
            let _ = writeln!(
                report,
                "{} at {}:{} states {}, the catalog measures {}",
                marker.name, marker.file, marker.line, marker.value, actual
            );
        }
    }
    assert!(
        report.is_empty(),
        "documented figures went stale, fix the sentence:\n{report}"
    );
}

#[test]
fn the_freeze_list_was_found_and_holds_items() {
    let text = read_text(ROADMAP);
    assert_eq!(
        text.lines()
            .filter(|line| line.starts_with(FREEZE_HEADING_PREFIX))
            .count(),
        1,
        "{ROADMAP}: the freeze heading is missing, renamed or duplicated"
    );
    let list = freeze_list();
    assert!(
        list.total > 0 && list.closed > 0,
        "the freeze section was read but holds {} items, {} closed: the parser reached nothing",
        list.total,
        list.closed
    );
}

#[test]
fn the_freeze_items_split_exactly_into_closed_partly_closed_and_open() {
    let list = freeze_list();
    assert_eq!(
        list.total,
        list.closed + list.partly_closed + list.open,
        "an item of the freeze list is counted in none of the three states"
    );
    let misfiled: Vec<&String> = list
        .open_headers
        .iter()
        .filter(|header| {
            let lower = header.to_lowercase();
            lower.starts_with("closed") || lower.starts_with("partly")
        })
        .collect();
    assert!(
        misfiled.is_empty(),
        "items that look closed but do not use the `Closed on` or `Partly closed on` form, so \
         they are counted open: {misfiled:#?}"
    );
}

#[test]
fn every_marker_names_a_measurement_the_test_knows() {
    let measured = measurements();
    let unknown: Vec<String> = all_markers()
        .iter()
        .filter(|marker| !measured.contains_key(marker.name.as_str()))
        .map(|marker| format!("{}:{} names `{}`", marker.file, marker.line, marker.name))
        .collect();
    assert!(
        unknown.is_empty(),
        "markers naming an unknown measurement: {unknown:#?}"
    );
}

#[test]
fn the_documents_carry_the_expected_number_of_markers() {
    for (file, expected) in [
        (ROADMAP, EXPECTED_ROADMAP_MARKERS),
        (DECISIONS, EXPECTED_DECISIONS_MARKERS),
        (README, EXPECTED_README_MARKERS),
        (README_FRENCH, EXPECTED_README_FRENCH_MARKERS),
    ] {
        assert_eq!(
            markers_in(file).len(),
            expected,
            "{file}: a marker was renamed, deleted, added or moved"
        );
    }
    for (file, expected) in RUST_SOURCES {
        assert_eq!(
            rust_markers_in(file).len(),
            expected,
            "{file}: a marker was renamed, deleted, added or moved"
        );
    }
}

#[test]
fn no_rust_file_outside_the_list_carries_a_marker() {
    let files = rust_files();
    // The walk is recursive: a file four folders down must be among those read, or a guard
    // that stopped at the first level would pass while reading almost nothing.
    for nested in [WINGET_DRIVER_SOURCE, DETECTION_SOURCE] {
        assert!(
            files.iter().any(|file| file == nested),
            "the walk of {RUST_ROOT} did not reach {nested}"
        );
    }
    let listed: BTreeSet<&str> = RUST_SOURCES.iter().map(|(file, _)| *file).collect();
    let unlisted: Vec<String> = files
        .iter()
        .filter(|file| !listed.contains(file.as_str()))
        .flat_map(|file| rust_markers_in(file))
        .map(|marker| format!("{}:{} names `{}`", marker.file, marker.line, marker.name))
        .collect();
    assert!(
        unlisted.is_empty(),
        "markers in a file that RUST_SOURCES does not list, add it with its count: {unlisted:#?}"
    );
}

#[test]
fn no_markdown_file_outside_the_list_carries_a_marker() {
    let files = markdown_files();
    // The walk is recursive and starts at the repository root: files two folders down and at
    // the root must be among those read, or a guard that stopped early would pass while
    // reading almost nothing.
    for expected in [ROADMAP, "docs/fr/format.md", README, README_FRENCH] {
        assert!(
            files.iter().any(|file| file == expected),
            "the Markdown walk did not reach {expected}"
        );
    }
    for (name, _) in MARKDOWN_SKIPPED {
        assert!(
            !files
                .iter()
                .any(|file| file.starts_with(&format!("{name}/"))),
            "the Markdown walk entered the skipped folder {name}"
        );
    }
    let unlisted: Vec<String> = files
        .iter()
        .filter(|file| !DOCUMENTS.contains(&file.as_str()))
        .flat_map(|file| markers_in(file))
        .map(|marker| format!("{}:{} names `{}`", marker.file, marker.line, marker.name))
        .collect();
    assert!(
        unlisted.is_empty(),
        "markers in a document that DOCUMENTS does not list, add it with its count: {unlisted:#?}"
    );
}

#[test]
fn the_detection_rules_partition_the_catalog_exactly() {
    let catalog = catalog();
    let (mut file, mut registry, mut store_app, mut command, mut feature, mut unknown) =
        (0, 0, 0, 0, 0, 0);
    for application in catalog.applications() {
        match application.detection {
            DetectionRule::File { .. } => file += 1,
            DetectionRule::Registry { .. } => registry += 1,
            DetectionRule::StoreApp { .. } => store_app += 1,
            DetectionRule::Command { .. } => command += 1,
            DetectionRule::WindowsFeature { .. } => feature += 1,
            DetectionRule::Unknown => unknown += 1,
        }
    }
    assert_eq!(
        file + registry + store_app + command + feature + unknown,
        catalog.len(),
        "every entry has exactly one detection rule kind"
    );
    assert_eq!(
        unknown, 0,
        "the shipped catalog is written by this build, so it can never hold a rule kind this \
         build does not know"
    );
}

#[test]
fn no_entry_detects_by_a_windows_feature_today() {
    let features = catalog()
        .applications()
        .filter(|application| matches!(application.detection, DetectionRule::WindowsFeature { .. }))
        .count();
    assert_eq!(
        features, 0,
        "no entry may detect by a Windows feature today: the rule is unimplemented"
    );
}

#[test]
fn wildcard_entries_and_candidates_come_from_one_walk_and_entries_never_exceed_candidates() {
    let catalog = catalog();
    let applications: Vec<&Application> = catalog.applications().collect();
    let (entries, candidates) = wildcard_counts(&applications);
    assert!(entries > 0, "the catalog holds wildcard entries");
    assert!(
        entries <= candidates,
        "{entries} wildcard entries cannot exceed {candidates} wildcard candidates"
    );
}

#[test]
fn the_embedded_catalog_serves_every_application_file_on_disk() {
    let directory = repository_root().join(CATALOG_APPS_DIR);
    let on_disk: BTreeSet<String> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "toml")
        })
        .filter_map(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .collect();
    let embedded: BTreeSet<String> = catalog()
        .applications()
        .map(|application| application.id.as_str().to_owned())
        .collect();
    assert_eq!(
        embedded, on_disk,
        "the embedded catalog is a stale snapshot of {CATALOG_APPS_DIR}"
    );
}

#[test]
fn the_embedded_catalog_serves_every_profile_file_on_disk() {
    let directory = repository_root().join(CATALOG_PROFILES_DIR);
    let on_disk: BTreeSet<String> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "toml")
        })
        .filter_map(|path| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .collect();
    let embedded: BTreeSet<String> = catalog()
        .profiles()
        .map(|profile| profile.name.as_str().to_owned())
        .collect();
    assert_eq!(
        embedded, on_disk,
        "the embedded catalog is a stale snapshot of {CATALOG_PROFILES_DIR}"
    );
}

#[test]
fn the_english_and_french_fluent_keys_are_identical_so_counting_english_is_enough() {
    for relative in [FLUENT_CLI_DIR, FLUENT_GUI_DIR] {
        let directory = repository_root().join(relative);
        let report = winforge_i18n::find_gaps(&directory)
            .unwrap_or_else(|error| panic!("{} does not load: {error}", directory.display()));
        assert!(report.defects().is_empty(), "{relative}: {report}");
        assert!(
            report.untranslated().is_empty(),
            "{relative} has messages without a translation: {report}"
        );
    }
}

/// The word-spelled figures: a figure whose sentence writes its number in words, as
/// `(figure name, the word the sentence uses, why the digits are not there)`.
///
/// The exception is assertive. A marker of a listed figure passes when its scope holds the
/// digits, or holds the word. And the entry itself fails the guard when no marker of that
/// figure is found with the word and without the digits, so the day a sentence is rewritten
/// from "the nine rules" to "the 9 rules" the entry stops being exercised and has to be
/// deleted, instead of exempting the figure silently for ever.
///
/// The limit of the word check: for the values 0 and 1 the words "no", "none" and "one" appear
/// almost everywhere in prose, so for those figures an entry documents an intent more than it
/// verifies anything. For the other values the word is specific enough to mean the figure.
const WORD_FIGURES: [(&str, &str, &str); 6] = [
    (
        "catalog-profiles",
        "five",
        "the roadmap says \"the five shipped profiles\" where it describes the profile picker",
    ),
    (
        "registry-rules-under-uninstall",
        "ten",
        "the roadmap writes \"Ten catalog rules\", \"ten point at a key\" and \"those ten\"",
    ),
    (
        "registry-rules-both-scopes",
        "nine",
        "both documents write \"the nine rules that search both scopes\" and \"nine entries\"",
    ),
    (
        "registry-rules-touching-hkcu",
        "ten",
        "the decisions record says \"so ten rules touch HKCU\"",
    ),
    (
        "detection-windows-feature-rules",
        "none",
        "detection.rs says \"and none as a Windows optional feature\"; the word is weak for 0",
    ),
    (
        "per-user-false-with-user-profile-detection",
        "no",
        "winget.rs says \"no catalog entry ... declares a scope its detection contradicts\"; \
         the word is weak for 0",
    ),
];

/// The Rust markers that sit in a `//` block with no `///` or `//!` block above it, as
/// `(source file, figure name, why)`. The guard reads the documentation above the marker's
/// comment block and there is none to read. The entry is assertive too: it fails when a doc
/// block appears above the marker (delete the entry, the guard then reads it) and when no
/// marker matches it.
const UNDOCUMENTED_MARKERS: [(&str, &str, &str); 2] = [
    (
        PLANNER_SOURCE,
        "per-user-false-with-user-profile-detection",
        "the marker sits in a `//` block inside a struct literal in a function body; reading \
         that block would make its pointer sentence \"The 0 above\" vouch for itself",
    ),
    (
        PLANNER_SOURCE,
        "elevation-required-entries",
        "same block as the marker above; the claim prose there is a `//` comment, not a doc \
         comment",
    ),
];

/// The lines of one document or source that a marker's claim is read from.
struct Scope {
    /// The first line of the text, counting from 1.
    first: usize,
    /// The last line of the text, counting from 1.
    last: usize,
    /// The text, with every figure marker removed so a marker never vouches for itself.
    text: String,
}

/// A marker with the text its claim sits in; `None` when a Rust marker has no doc block.
struct Claim {
    marker: Marker,
    scope: Option<Scope>,
}

/// The text of `line` with every Markdown figure marker removed.
fn without_markers(line: &str) -> String {
    let mut kept = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(MARKER) {
        kept.push_str(&rest[..start]);
        let after = &rest[start..];
        rest = after
            .find(MARKER_END)
            .map_or("", |end| &after[end + MARKER_END.len()..]);
    }
    kept.push_str(rest);
    kept
}

fn is_blank_line(line: &str) -> bool {
    line.trim().is_empty()
}

fn is_heading_line(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// Whether the line opens a list item: a bullet, or a number followed by a dot.
fn starts_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || (digits > 0 && trimmed[digits..].starts_with(". "))
}

/// Whether a line next to the marker's own line belongs to the same claim. A blank line, a
/// heading and a table row end the claim, and so does the start of a list item: a bullet must
/// not vouch for another bullet, nor a table row for another row.
fn neighbor_in_scope(own: &str, neighbor: &str, above: bool) -> bool {
    if is_blank_line(neighbor)
        || is_heading_line(neighbor)
        || is_table_row(own)
        || is_table_row(neighbor)
    {
        return false;
    }
    // Above the marker, the own line opening an item cuts off the previous item. Below it, a
    // neighbor opening an item is the next item.
    !(if above {
        starts_list_item(own)
    } else {
        starts_list_item(neighbor)
    })
}

/// The marker's own line plus the line above and the line below, clipped as
/// `neighbor_in_scope` says. `index` counts from 0.
fn markdown_scope(lines: &[&str], index: usize) -> Scope {
    let own = lines[index];
    let first = if index > 0 && neighbor_in_scope(own, lines[index - 1], true) {
        index - 1
    } else {
        index
    };
    let last = if index + 1 < lines.len() && neighbor_in_scope(own, lines[index + 1], false) {
        index + 1
    } else {
        index
    };
    Scope {
        first: first + 1,
        last: last + 1,
        text: lines[first..=last]
            .iter()
            .map(|line| without_markers(line))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn is_doc_comment_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("///") || trimmed.starts_with("//!")
}

fn is_plain_comment_line(line: &str) -> bool {
    line.trim_start().starts_with("//") && !is_doc_comment_line(line)
}

/// The doc block directly above the plain `//` block that holds the marker at `index`, or
/// `None` when there is no such block. The plain block itself is never read: it is pointer
/// prose, and the text nobody reads is the one a stale quotation hides in.
fn rust_doc_scope(lines: &[&str], index: usize) -> Option<Scope> {
    let mut plain_start = index;
    while plain_start > 0 && is_plain_comment_line(lines[plain_start - 1]) {
        plain_start -= 1;
    }
    let mut doc_start = plain_start;
    while doc_start > 0 && is_doc_comment_line(lines[doc_start - 1]) {
        doc_start -= 1;
    }
    (doc_start < plain_start).then(|| Scope {
        first: doc_start + 1,
        last: plain_start,
        text: lines[doc_start..plain_start].join("\n"),
    })
}

/// Whether `text` holds `value` as a whole number: not inside a longer run of digits, and not
/// as the integer or the decimal part of another number (`5` in `5.7` or in `17.5`, `4` in
/// `4,123,955`).
fn contains_figure(text: &str, value: &str) -> bool {
    text.match_indices(value).any(|(position, _)| {
        let mut before = text[..position].chars().rev();
        let mut after = text[position + value.len()..].chars();
        let glued_before = match before.next() {
            Some(c) if c.is_ascii_digit() => true,
            Some('.' | ',') => before.next().is_some_and(|c| c.is_ascii_digit()),
            _ => false,
        };
        let glued_after = match after.next() {
            Some(c) if c.is_ascii_digit() => true,
            Some('.' | ',') => after.next().is_some_and(|c| c.is_ascii_digit()),
            _ => false,
        };
        !glued_before && !glued_after
    })
}

/// Whether `text` holds `word` as a whole word, case apart.
fn contains_word(text: &str, word: &str) -> bool {
    let (text, word) = (text.to_lowercase(), word.to_lowercase());
    text.match_indices(&word).any(|(position, _)| {
        let before = text[..position].chars().next_back();
        let after = text[position + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Every marker of the documents and of the listed Rust sources with the text it claims from.
fn claims() -> Vec<Claim> {
    let mut claims = Vec::new();
    for file in DOCUMENTS {
        let text = read_text(file);
        let lines: Vec<&str> = text.lines().collect();
        for marker in markers_in(file) {
            let scope = Some(markdown_scope(&lines, marker.line - 1));
            claims.push(Claim { marker, scope });
        }
    }
    for (file, _) in RUST_SOURCES {
        let text = read_text(file);
        let lines: Vec<&str> = text.lines().collect();
        for marker in rust_markers_in(file) {
            let scope = rust_doc_scope(&lines, marker.line - 1);
            claims.push(Claim { marker, scope });
        }
    }
    claims
}

/// The failures of one claim, one line each: the file, the line, the figure, the value that
/// was wanted and the text that was searched.
fn claim_failures(claim: &Claim, report: &mut String) {
    let marker = &claim.marker;
    let Some(scope) = &claim.scope else {
        let listed = UNDOCUMENTED_MARKERS
            .iter()
            .any(|(file, name, _)| *file == marker.file && *name == marker.name);
        if !listed {
            let _ = writeln!(
                report,
                "{}:{} figure `{}` = {}: no `///` or `//!` block sits above its comment block, so \
                 there is no sentence to compare; document the item, or list the marker in \
                 UNDOCUMENTED_MARKERS with a reason",
                marker.file, marker.line, marker.name, marker.value
            );
        }
        return;
    };
    let word = WORD_FIGURES
        .iter()
        .find(|(name, _, _)| *name == marker.name)
        .map(|(_, word, _)| *word);
    if contains_figure(&scope.text, &marker.value)
        || word.is_some_and(|w| contains_word(&scope.text, w))
    {
        return;
    }
    let _ = writeln!(
        report,
        "{}:{} figure `{}` wants `{}` in its sentence{}, searched lines {}-{}:\n{}\n",
        marker.file,
        marker.line,
        marker.name,
        marker.value,
        word.map_or_else(String::new, |w| format!(" or the word `{w}`")),
        scope.first,
        scope.last,
        scope.text
    );
}

/// The failures of the exception lists themselves: an entry that no marker exercises.
fn exception_failures(claims: &[Claim], report: &mut String) {
    for (name, word, _) in WORD_FIGURES {
        let exercised = claims.iter().any(|claim| {
            claim.marker.name == name
                && claim.scope.as_ref().is_some_and(|scope| {
                    contains_word(&scope.text, word)
                        && !contains_figure(&scope.text, &claim.marker.value)
                })
        });
        if !exercised {
            let _ = writeln!(
                report,
                "WORD_FIGURES entry `{name}` (`{word}`) is stale: no marker of that figure has the \
                 word without the digits any more, delete the entry"
            );
        }
    }
    for (file, name, _) in UNDOCUMENTED_MARKERS {
        let exercised = claims.iter().any(|claim| {
            claim.marker.file == file && claim.marker.name == name && claim.scope.is_none()
        });
        if !exercised {
            let _ = writeln!(
                report,
                "UNDOCUMENTED_MARKERS entry `{file}` `{name}` is stale: no such marker without a \
                 doc block, delete the entry"
            );
        }
    }
}

#[test]
fn every_figure_value_appears_in_the_sentence_it_is_attached_to() {
    let claims = claims();
    let documented = claims
        .iter()
        .filter(|claim| DOCUMENTS.contains(&claim.marker.file.as_str()))
        .count();
    let in_rust = claims.len() - documented;
    assert!(
        documented > 0 && in_rust > 0,
        "the sentence guard read {documented} Markdown markers and {in_rust} Rust markers: it \
         is reading nothing"
    );
    let mut report = String::new();
    for claim in &claims {
        claim_failures(claim, &mut report);
    }
    exception_failures(&claims, &mut report);
    assert!(
        report.is_empty(),
        "a marker's value is not in the sentence it is attached to, edit the sentence or the \
         marker:\n{report}"
    );
}

#[test]
fn a_scope_stops_at_a_bullet_a_table_row_a_heading_and_a_blank_line() {
    let lines = [
        "# Title",
        "- first bullet with 5 items",
        "  and a wrapped end <!-- figure: a = 9 -->",
        "- second bullet with 9 items",
        "",
        "| row | 3 |",
        "| row | 4 | <!-- figure: b = 4 -->",
        "| row | 7 |",
    ];
    let wrapped = markdown_scope(&lines, 2);
    assert!(
        contains_figure(&wrapped.text, "5"),
        "the wrapped line above is read"
    );
    assert!(
        !contains_figure(&wrapped.text, "9"),
        "the next bullet is not read"
    );
    assert!(!wrapped.text.contains("figure"), "the marker is removed");
    let row = markdown_scope(&lines, 6);
    assert_eq!(
        (row.first, row.last),
        (7, 7),
        "a table row reads itself only"
    );
    assert!(contains_figure("17 and 4,123,955 and 5.7", "17"));
    assert!(!contains_figure("4,123,955 and 5.7 and 17.5", "4"));
    assert!(!contains_figure("5.7", "5"));
    assert!(!contains_figure("17.5", "5"));
    assert!(contains_figure("(10.0%)", "10.0"));
    assert!(!contains_figure("2026-12-09", "0"));
}
