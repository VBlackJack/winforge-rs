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
//! Nothing is counted from the text of a file: the catalog goes through the typed model and
//! the Fluent files through the real parser.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use winforge_core::app::Environment;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::detection::{DetectionRule, HiveScope, PathRoot};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_core::{Application, EnvironmentRestriction};

/// The documents that carry figure markers, relative to the repository root.
const DOCUMENTS: [&str; 2] = [ROADMAP, DECISIONS];
const ROADMAP: &str = "docs/roadmap.md";
const DECISIONS: &str = "docs/decisions.md";

/// The marker that opens a claim about the catalog or the assets as they are now.
const MARKER: &str = "<!-- figure: ";
/// What closes a marker.
const MARKER_END: &str = " -->";

/// How many markers each document carries. A renamed or deleted marker changes its
/// document's number and fails the guard, so a figure cannot silently leave it, and a marker
/// moved from one document to the other fails both. Raise a number on purpose when a new
/// figure is marked.
const EXPECTED_ROADMAP_MARKERS: usize = 38;
const EXPECTED_DECISIONS_MARKERS: usize = 42;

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
    file: &'static str,
    line: usize,
    name: String,
    value: String,
}

/// Every marker of one document, in file order.
fn markers_in(file: &'static str) -> Vec<Marker> {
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
                file,
                line,
                name: name.to_owned(),
                value: value.to_owned(),
            });
            rest = &after[end..];
        }
    }
    found
}

fn all_markers() -> Vec<Marker> {
    DOCUMENTS.into_iter().flat_map(markers_in).collect()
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
    ] {
        assert_eq!(
            markers_in(file).len(),
            expected,
            "{file}: a marker was renamed, deleted, added or moved"
        );
    }
}

#[test]
fn the_detection_rules_partition_the_catalog_exactly() {
    let catalog = catalog();
    let (mut file, mut registry, mut store_app, mut command, mut feature) = (0, 0, 0, 0, 0);
    for application in catalog.applications() {
        match application.detection {
            DetectionRule::File { .. } => file += 1,
            DetectionRule::Registry { .. } => registry += 1,
            DetectionRule::StoreApp { .. } => store_app += 1,
            DetectionRule::Command { .. } => command += 1,
            DetectionRule::WindowsFeature { .. } => feature += 1,
        }
    }
    assert_eq!(
        file + registry + store_app + command + feature,
        catalog.len(),
        "every entry has exactly one detection rule kind"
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
    let on_disk = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("{} is unreadable: {error}", directory.display()))
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "toml")
        })
        .count();
    assert_eq!(
        catalog().profiles().count(),
        on_disk,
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
