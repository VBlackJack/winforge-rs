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

//! Committed fixtures that pin the TOML shapes the program writes and reads, and the legacy
//! JSON shape it reads and never writes.
//!
//! Every value below is built by hand in this file. Nothing is taken from the shipped
//! catalog: a fixture built from shipped data would only prove that the shipped files and
//! their reader travel together.
//!
//! The fixtures under `tests/fixtures/` are of three kinds. The `unknown-fields-*.toml` files
//! and everything under `legacy/` are hand-written. The eight goldens
//! (`application-*.toml`, `profile-catalog.toml`, `profile-portable.toml`,
//! `profile-no-description.toml`) are snapshots of the serialiser's output committed as files:
//! their keys follow the `Application` field declaration order with table fields hoisted, and
//! each `[[sources]]` puts its scalars before `[sources.resolver]`, which is the serialiser's
//! layout. Measured on 2026-12-06 on the seven goldens of that day, compared byte for byte
//! (header region aside, trailing newline ignored) against `application_to_toml` and
//! `profile_to_toml` of this build for the value each golden
//! parses to, four are identical (command, store, feature, portable) and three differ only
//! in style (registry, file, catalog profile: single-line arrays and escaped basic strings
//! in the golden, multi-line arrays and literal strings in this build's output), with the
//! same keys in the same order. The suite does not hold this: the body is compared by value
//! (see below), so this can stop being true without a test noticing. A golden produced by
//! the build it tests still pins the shape against a later change; it is not an independent
//! description of the format.
//!
//! The third kind is the `unknown-values-*.toml` files, also hand-written: they carry an
//! enum value a later build might write and this build does not know (an installer family,
//! a hive, a URL resolver, a detection rule kind), where the `unknown-fields-*.toml` files
//! carry an unknown key. They pin that the file still parses and that the value reads as the
//! fallback variant. They are two files because `DetectionRule` is internally tagged: an
//! unknown `detection.kind` collapses the whole table, `path` included, so it cannot share
//! a file with an unknown `detection.path.hive`.
//!
//! `refused-min-version.toml` is hand-written too: a file this version refuses because a
//! dependency carries `min_version`, which keeps the key pinned now that no golden writes it.
//!
//! The three `.json` files under `legacy/` carry no header because JSON has no comments. The
//! TOML fixtures carry the standard header, except that the three portable-profile fixtures
//! carry it at the end (see the test of the portable profile).
//!
//! # The setting file has a reader-side fixture only
//!
//! `setting-declaration.toml`, `setting-future-format.toml` and `unknown-fields-setting.toml`
//! are hand-written, and there is no golden of the setting file, on purpose. The program has
//! no writer for it: `write_entry` has two callers, `write_application` and `write_profile`,
//! both reached from the legacy importer, and nothing serialises a `Setting` to a file, so a
//! golden would be compared with a serialisation that no run of the program produces. A
//! setting file is authored by a person and read by this build. When a writer for it exists,
//! it gets a golden through that writer, next to the other eight.
//!
//! # The preferences file
//!
//! `preferences.toml` is a golden of `Preferences::to_toml`, written by hand and compared by
//! value; `preferences-future-format.toml` and `unknown-fields-preferences.toml` are
//! hand-written. The latter stands for a file from a later build, with unknown keys and
//! unknown values, and it pins that a rewrite keeps what this build does not know.
//!
//! # What the golden comparison is, and is not
//!
//! The header region of the written text, everything up to and including the first blank
//! line, must equal the header region of the committed golden byte for byte; the expected
//! bytes are read from the golden, and no copy of the header exists in this file. The body
//! is the serialiser's, and `to_string_pretty` carries no byte-stability guarantee (the
//! lock file resolves a newer `toml` than the manifest names, and the document serialiser
//! was rewritten between them). The body is therefore compared **by value**: the golden and
//! the written text are both parsed as `toml::Value` and the two values must be equal.
//!
//! Value comparison does **not** catch any of these, because none of them changes the
//! parsed value:
//!
//! - the order of tables and of keys inside a table (the order of the ELEMENTS of an array
//!   of tables, `[[sources]]`, `[[dependencies]]`, `[[environment_restrictions]]` and
//!   `[[applications]]`, is different: those are arrays, and a reordering changes the
//!   value, so it is caught);
//! - inline tables versus dotted or sub-table style;
//! - single-line versus multi-line array style;
//! - blank-line placement and comments inside the body.
//!
//! What it does catch: a renamed or dropped field, a changed tag or enum spelling, a
//! changed default that starts or stops a field being written, and a changed value type.

use std::fs;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use winforge_core::app::{
    APPLICATION_FORMAT, Application, Dependency, DependencyKind, Environment,
    EnvironmentRestriction,
};
use winforge_core::catalog::legacy::{Imported, run_import};
use winforge_core::catalog::toml_io::{
    application_to_toml, parse_application, parse_catalog_profile, parse_profile, parse_setting,
    profile_to_toml, read_application, read_catalog, read_catalog_profile, read_directory,
    read_profile, write_application, write_profile,
};
use winforge_core::detection::{
    DetectionObstacle, DetectionRule, FileCandidate, HiveScope, PathRoot, RegistryPath,
    RegistryView,
};
use winforge_core::error::{CoreCause, CoreError};
use winforge_core::ids::{AppId, Category, Priority, ProfileName};
use winforge_core::install::{InstallSpec, InstallerFamily, UnattendedObstacle};
use winforge_core::preferences::{
    PreferenceChange, Preferences, PreferencesError, WindowLanguage, WindowTheme, read_preferences,
};
use winforge_core::profile::{PROFILE_FORMAT, Profile, ProfileEntry};
use winforge_core::setting::{
    KeyPath, RegistryValue, SETTING_FORMAT, Setting, SettingHive, SettingId, ValueName,
};
use winforge_core::source::{DirectSource, Sha256Digest, SourceKind, SourceSpec, UrlResolver};

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn fixture(name: &str) -> String {
    let path = fixtures_dir().join(name);
    match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => panic!("cannot read the fixture {}: {error}", path.display()),
    }
}

fn as_value(label: &str, text: &str) -> toml::Value {
    match toml::from_str::<toml::Value>(text) {
        Ok(value) => value,
        Err(error) => panic!("{label} is not valid TOML: {error}\n---\n{text}"),
    }
}

/// Compares text written by the program with a committed golden, by value.
fn assert_body_matches_golden(golden_name: &str, written: &str) {
    let golden = fixture(golden_name);
    let expected = as_value(golden_name, &golden);
    let actual = as_value("the written text", written);
    assert_eq!(
        actual, expected,
        "the written text no longer has the value of {golden_name}\n--- written ---\n{written}"
    );
}

/// The header region of a headed file: everything up to and including the first blank line.
///
/// The expected header is read from a committed golden, never written in this file. The
/// extraction is guarded because three fixtures carry the licence header at the END of the
/// file on purpose, and their first blank line is a body blank line: a region that has a
/// line not starting with `#`, or that is not closed by a blank line, is refused by name.
fn header_region(label: &str, text: &str) -> String {
    let Some(blank) = text.find("\n\n") else {
        panic!("{label} has no blank line, so it carries no header region");
    };
    let region = &text[..blank + 2];
    for line in region[..region.len() - 1].lines() {
        assert!(
            line.starts_with('#'),
            "{label} does not open with a header: the line {line:?} is not a comment"
        );
    }
    assert!(
        region.ends_with("\n\n"),
        "{label} has a header region that does not end with a blank line"
    );
    region.to_owned()
}

/// As [`assert_body_matches_golden`], and the header of the written text must equal, byte for
/// byte, the header region of the committed golden.
fn assert_headed_file_matches_golden(golden_name: &str, written: &str) {
    let golden = fixture(golden_name);
    let expected_header = header_region(golden_name, &golden);
    let written_header = header_region("the written file", written);
    assert_eq!(
        written_header, expected_header,
        "the header of the written file differs from the header of {golden_name}"
    );
    assert_body_matches_golden(golden_name, written);
}

fn written_text(path: &Path) -> String {
    fs::read_to_string(path).expect("the file just written can be read back")
}

// ---------------------------------------------------------------------------------------
// Values built by hand
// ---------------------------------------------------------------------------------------

fn app_id(text: &str) -> AppId {
    AppId::new(text).expect("a valid identifier")
}

fn priority(value: u16) -> Priority {
    Priority::new(value).expect("a valid priority")
}

fn profile_name(text: &str) -> ProfileName {
    ProfileName::new(text).expect("a valid profile name")
}

fn minimal_application(id: &str, detection: DetectionRule) -> Application {
    Application {
        format: None,
        id: app_id(id),
        name: format!("Name of {id}"),
        category: Category::new("utility").expect("a valid category"),
        description: format!("Description of {id}."),
        homepage: None,
        sources: vec![SourceSpec::Winget {
            id: format!("Example.{id}"),
        }],
        detection,
        install: InstallSpec::default(),
        priority: Priority::default(),
        default_required: false,
        tags: Vec::new(),
        dependencies: Vec::new(),
        environment_restrictions: Vec::new(),
        known_issues: Vec::new(),
        maintainer_notes: Vec::new(),
        preferred_update_source: None,
        last_verified: None,
        verified: false,
    }
}

/// Every optional field populated, a registry detection, every source kind, every
/// dependency kind and every environment.
fn registry_application() -> Application {
    Application {
        format: None,
        id: app_id("example-registry"),
        name: "Example Registry".to_owned(),
        category: Category::new("utility").expect("a valid category"),
        description: "Every field is populated.".to_owned(),
        homepage: Some("https://example.invalid/".to_owned()),
        sources: vec![
            SourceSpec::Winget {
                id: "Example.Registry".to_owned(),
            },
            SourceSpec::Chocolatey {
                package: "example-registry".to_owned(),
            },
            SourceSpec::Store {
                product_id: "9NBLGGH4VVNH".to_owned(),
            },
            SourceSpec::Direct(DirectSource {
                url: "https://example.invalid/setup.msi".to_owned(),
                resolver: UrlResolver::Static,
                sha256: Some(Sha256Digest::from_bytes([7; 32])),
                expected_publisher: Some("Example Ltd".to_owned()),
                file_name: Some("setup.msi".to_owned()),
            }),
            SourceSpec::Direct(DirectSource {
                url: "https://example.invalid/latest/".to_owned(),
                resolver: UrlResolver::Unsupported {
                    mechanism: "directory-listing".to_owned(),
                    detail: "pick the newest installer".to_owned(),
                },
                sha256: None,
                expected_publisher: None,
                file_name: None,
            }),
            SourceSpec::WindowsFeature {
                feature: "Example-Feature".to_owned(),
            },
        ],
        detection: DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::CurrentUser,
                path: "SOFTWARE\\Example".to_owned(),
                view: RegistryView::Bits64,
            },
            version_key: Some("Version".to_owned()),
        },
        install: InstallSpec {
            family: InstallerFamily::InnoSetup,
            arguments: vec!["/S".to_owned(), "/D=C:\\Example".to_owned()],
            requires_elevation: false,
            per_user: true,
            extra_success_exit_codes: vec![-1_073_740_791, 5],
        },
        priority: priority(7),
        default_required: true,
        tags: vec!["one".to_owned(), "two".to_owned()],
        dependencies: vec![
            Dependency {
                app_id: app_id("git"),
                kind: DependencyKind::Required,
                min_version: None,
                reason: "source control".to_owned(),
            },
            Dependency {
                app_id: app_id("vlc"),
                kind: DependencyKind::Recommended,
                min_version: None,
                reason: "previews".to_owned(),
            },
            Dependency {
                app_id: app_id("notepad-plus-plus"),
                kind: DependencyKind::Optional,
                min_version: None,
                reason: "editing".to_owned(),
            },
        ],
        environment_restrictions: vec![
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::VMware,
            },
            EnvironmentRestriction::OnlyIn {
                environment: Environment::WindowsSandbox,
            },
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::PhysicalMachine,
            },
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::HyperV,
            },
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::VirtualBox,
            },
        ],
        known_issues: vec!["Crashes on exit.".to_owned()],
        maintainer_notes: vec!["Checked by hand.".to_owned()],
        preferred_update_source: Some(SourceKind::Chocolatey),
        last_verified: Some(Date::constant(2026, 9, 7)),
        verified: true,
    }
}

/// A file detection with two candidates, an MSI installer, and no optional field.
fn file_application() -> Application {
    let mut application = minimal_application(
        "example-file",
        DetectionRule::File {
            candidates: vec![
                FileCandidate {
                    root: PathRoot::ProgramFiles,
                    path: "Example\\example.exe".to_owned(),
                    read_version: true,
                },
                FileCandidate {
                    root: PathRoot::AppDataLocal,
                    path: "Example\\app-*\\example.exe".to_owned(),
                    read_version: false,
                },
            ],
        },
    );
    application.install = InstallSpec {
        family: InstallerFamily::Msi,
        ..InstallSpec::default()
    };
    application.priority = priority(40);
    application
}

fn command_application() -> Application {
    minimal_application(
        "example-command",
        DetectionRule::Command {
            program: "example".to_owned(),
            arguments: vec!["--version".to_owned()],
        },
    )
}

fn store_application() -> Application {
    let mut application = minimal_application(
        "example-store",
        DetectionRule::StoreApp {
            family_name: "Example.Package".to_owned(),
        },
    );
    application.install = InstallSpec {
        family: InstallerFamily::Msix,
        ..InstallSpec::default()
    };
    application
}

fn feature_application() -> Application {
    minimal_application(
        "example-feature",
        DetectionRule::WindowsFeature {
            feature: "Example-Feature".to_owned(),
        },
    )
}

fn catalog_profile() -> Profile {
    Profile {
        format: None,
        name: profile_name("office"),
        description: "Everyday work".to_owned(),
        inherits: vec![profile_name("base"), profile_name("extras")],
        applications: vec![
            ProfileEntry {
                app_id: app_id("vlc"),
                selected: false,
                priority: Some(priority(3)),
            },
            ProfileEntry {
                app_id: app_id("git"),
                selected: true,
                priority: None,
            },
        ],
        settings: Vec::new(),
    }
}

/// The profile somebody carries beside the executable: it declares its own name and the
/// file is called `profile.toml`.
fn portable_profile() -> Profile {
    Profile {
        format: None,
        name: profile_name("my-selection"),
        description: "Carried on a stick".to_owned(),
        inherits: Vec::new(),
        applications: vec![
            ProfileEntry {
                app_id: app_id("git"),
                selected: true,
                priority: None,
            },
            ProfileEntry {
                app_id: app_id("vlc"),
                selected: false,
                priority: Some(priority(12)),
            },
        ],
        settings: Vec::new(),
    }
}

fn applications_under_test() -> Vec<(&'static str, Application)> {
    vec![
        ("application-registry.toml", registry_application()),
        ("application-file.toml", file_application()),
        ("application-command.toml", command_application()),
        ("application-store.toml", store_application()),
        ("application-feature.toml", feature_application()),
    ]
}

// ---------------------------------------------------------------------------------------
// T1: what the program writes
// ---------------------------------------------------------------------------------------

#[test]
fn a_written_catalog_application_file_has_the_committed_shape() {
    for (golden, application) in applications_under_test() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = write_application(directory.path(), &application).expect("the file is written");
        assert_eq!(
            path,
            directory
                .path()
                .join("apps")
                .join(format!("{}.toml", application.id))
        );
        assert_headed_file_matches_golden(golden, &written_text(&path));
    }
}

#[test]
fn a_committed_catalog_application_file_reads_back_as_the_value_that_wrote_it() {
    // Extends `toml_io.rs`: `an_application_with_every_field_survives_a_round_trip` from an
    // in-memory value to a committed file.
    for (golden, application) in applications_under_test() {
        let text = fixture(golden);
        let path = PathBuf::from("apps").join(format!("{}.toml", application.id));
        let parsed = parse_application(&text, &path)
            .unwrap_or_else(|error| panic!("{golden} does not parse: {error}"));
        assert_eq!(parsed, application, "{golden}");
    }
}

#[test]
fn a_written_catalog_profile_file_has_the_committed_shape() {
    let profile = catalog_profile();
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = write_profile(directory.path(), &profile).expect("the file is written");
    assert_eq!(path, directory.path().join("profiles").join("office.toml"));
    assert_headed_file_matches_golden("profile-catalog.toml", &written_text(&path));
}

#[test]
fn a_committed_catalog_profile_file_reads_back_as_the_value_that_wrote_it() {
    // Extends `toml_io.rs`: `a_profile_survives_a_round_trip` from an in-memory value to a
    // committed file.
    let text = fixture("profile-catalog.toml");
    let parsed = parse_catalog_profile(&text, Path::new("profiles/office.toml"))
        .expect("the committed catalog profile parses");
    assert_eq!(parsed, catalog_profile());
}

/// Pins what the filesystem reader does with a committed `profiles` directory, which nothing
/// else in the repository does. The three names walked here are already held by committed
/// bytes: the shipped catalog is the repository's own `catalog/` directory, embedded as it is
/// and read through the same three constants, so renaming one of them empties the shipped
/// catalog and reddens its tests. What those tests do not reach is this traversal.
/// `embedded.rs` walks a compile-time list of names, while `read_directory` calls `read_dir`
/// and filters by extension, and the only committed tree that reached it carried applications
/// alone.
#[test]
fn a_committed_profiles_directory_is_found_by_the_filesystem_reader() {
    let root = fixtures_dir().join("catalog-tree");
    let catalog = read_catalog(&root, "committed-tree").expect("the committed tree reads");
    assert_eq!(catalog.len(), 1, "the application file was skipped");
    assert_eq!(
        catalog.profiles().count(),
        1,
        "the profile file was skipped"
    );
    assert!(catalog.application(&app_id("fixture-tree-app")).is_some());
    assert!(
        catalog
            .profile(&profile_name("fixture-tree-selection"))
            .is_some()
    );
}

#[test]
fn a_portable_profile_is_the_same_body_without_the_header() {
    // The portable fixtures carry the standard header at the END of the file, because
    // this test asserts that a portable profile does not START with `#`. The body is
    // compared by value, so the trailing comment changes nothing else.
    let written = profile_to_toml(&portable_profile()).expect("the profile serialises");
    assert!(
        !written.starts_with('#'),
        "a portable profile carries no header:\n{written}"
    );
    let golden = fixture("profile-portable.toml");
    assert!(
        !golden.starts_with('#'),
        "profile-portable.toml carries no header"
    );
    assert_body_matches_golden("profile-portable.toml", &written);

    let parsed = parse_profile(&golden, Path::new("profile.toml"))
        .expect("the committed portable profile parses");
    assert_eq!(parsed, portable_profile());
}

#[test]
fn a_profile_with_nothing_to_say_is_written_without_a_description_and_reads_back_equal() {
    let profile = Profile {
        description: String::new(),
        ..portable_profile()
    };
    let written = profile_to_toml(&profile).expect("the profile serialises");
    assert!(
        !written.contains("description"),
        "an empty description is not written:\n{written}"
    );
    assert_body_matches_golden("profile-no-description.toml", &written);
    let golden = fixture("profile-no-description.toml");
    assert!(
        !golden.starts_with('#'),
        "profile-no-description.toml carries no header"
    );
    for text in [&written, &golden] {
        let parsed = parse_profile(text, Path::new("profile.toml"))
            .expect("a profile without a description parses");
        assert_eq!(parsed, profile);
    }
}

#[test]
fn a_profile_that_still_carries_an_empty_description_reads_as_empty() {
    // What this program wrote before it left the key out.
    let text = "name = \"my-selection\"\ndescription = \"\"\n";
    let parsed = parse_profile(text, Path::new("profile.toml")).expect("the old shape parses");
    assert_eq!(parsed.description, "");
}

#[test]
fn the_headed_application_file_is_the_header_followed_by_the_body() {
    // `application_to_toml` is the header-free body: the headed file is that body behind
    // the header, byte for byte. Two serialiser calls are compared (this test's and
    // `write_application`'s own), and they agree because `toml::to_string_pretty` is
    // deterministic for one value within one build.
    let application = registry_application();
    let body = application_to_toml(&application).expect("the application serialises");
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = write_application(directory.path(), &application).expect("the file is written");
    let header = header_region(
        "application-registry.toml",
        &fixture("application-registry.toml"),
    );
    assert_eq!(written_text(&path), format!("{header}{body}"));
}

#[test]
fn the_headed_catalog_profile_file_is_the_committed_header_followed_by_profile_to_toml() {
    // The twin of the application test: `write_profile` writes `profile_to_toml`'s output
    // behind the header, and the expected header comes out of the committed golden.
    let profile = catalog_profile();
    let body = profile_to_toml(&profile).expect("the profile serialises");
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = write_profile(directory.path(), &profile).expect("the file is written");
    let header = header_region("profile-catalog.toml", &fixture("profile-catalog.toml"));
    assert_eq!(written_text(&path), format!("{header}{body}"));
}

// ---------------------------------------------------------------------------------------
// T2: the name contract
// ---------------------------------------------------------------------------------------

fn assert_parse_error_naming(error: &CoreError, expected: &Path) {
    match error {
        CoreError::Parse { path, .. } => assert_eq!(path, expected),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn an_application_file_not_named_after_its_id_is_refused_by_every_reader() {
    // Extends `toml_io.rs`: `a_file_named_after_something_else_is_refused` (one reader) to
    // all four readers.
    let text = fixture("application-registry.toml");
    let directory = tempfile::tempdir().expect("a temporary directory");
    let apps = directory.path().join("apps");
    fs::create_dir_all(&apps).expect("the directory is created");
    let wrong = apps.join("example-registry-beta.toml");
    fs::write(&wrong, &text).expect("the file is written");

    assert_parse_error_naming(&parse_application(&text, &wrong).unwrap_err(), &wrong);
    assert_parse_error_naming(&read_application(&wrong).unwrap_err(), &wrong);
    assert_parse_error_naming(&read_directory(directory.path()).unwrap_err(), &wrong);
    assert_parse_error_naming(&read_catalog(directory.path(), "test").unwrap_err(), &wrong);

    // The same text under the right name is accepted, so the refusal is about the name.
    let right = apps.join("example-registry.toml");
    fs::rename(&wrong, &right).expect("the file is renamed");
    assert_eq!(
        read_application(&right).expect("the right name is accepted"),
        registry_application()
    );
}

#[test]
fn a_catalog_profile_file_not_named_after_its_name_is_refused() {
    let text = fixture("profile-catalog.toml");
    let directory = tempfile::tempdir().expect("a temporary directory");
    let profiles = directory.path().join("profiles");
    fs::create_dir_all(&profiles).expect("the directory is created");
    let wrong = profiles.join("workday.toml");
    fs::write(&wrong, &text).expect("the file is written");

    assert_parse_error_naming(&parse_catalog_profile(&text, &wrong).unwrap_err(), &wrong);
    assert_parse_error_naming(&read_catalog_profile(&wrong).unwrap_err(), &wrong);
    assert_parse_error_naming(&read_directory(directory.path()).unwrap_err(), &wrong);

    let right = profiles.join("office.toml");
    fs::rename(&wrong, &right).expect("the file is renamed");
    assert_eq!(
        read_catalog_profile(&right).expect("the right name is accepted"),
        catalog_profile()
    );
}

#[test]
fn a_portable_profile_may_be_called_anything_and_declare_any_name() {
    // The documented asymmetry: the profile carried beside the executable is always
    // `profile.toml` and declares whatever name its owner gave the selection.
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("profile.toml");
    fs::write(&path, fixture("profile-portable.toml")).expect("the file is written");
    assert_eq!(
        read_profile(&path).expect("a portable profile is not name-checked"),
        portable_profile()
    );
}

// ---------------------------------------------------------------------------------------
// T3: an unknown field is ignored
// ---------------------------------------------------------------------------------------

#[test]
fn an_unknown_field_in_a_catalog_application_file_is_ignored() {
    let text = fixture("unknown-fields-application.toml");
    let parsed = parse_application(&text, Path::new("apps/example-unknown.toml"))
        .expect("unknown keys do not refuse the file");
    let mut expected = minimal_application(
        "example-unknown",
        DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::LocalMachine,
                path: "SOFTWARE\\Example".to_owned(),
                view: RegistryView::Both,
            },
            version_key: None,
        },
    );
    expected.sources = vec![
        SourceSpec::Winget {
            id: "Example.example-unknown".to_owned(),
        },
        SourceSpec::Direct(DirectSource {
            url: "https://example.invalid/setup.exe".to_owned(),
            resolver: UrlResolver::Static,
            sha256: None,
            expected_publisher: None,
            file_name: None,
        }),
    ];
    assert_eq!(parsed, expected);
}

// ---------------------------------------------------------------------------------------
// T3b: an unknown value is read as the fallback variant
// ---------------------------------------------------------------------------------------

/// Guards the whole point of the `#[serde(other)]` fallbacks: a file written by a later
/// build, carrying an installer family, a hive and a URL resolver this build does not know,
/// still parses, because `read_directory` names the first unreadable file instead of
/// skipping it and one such file would make every command fail.
///
/// This is a TOML test and not a JSON one because no catalog file ever goes through
/// `serde_json`: it is the `toml` deserialiser, a different version from the manifest's
/// floor, that must route an unknown bare string to the fallback.
#[test]
fn an_unknown_value_in_a_catalog_application_file_reads_as_the_fallback_variant() {
    let text = fixture("unknown-values-application.toml");
    let parsed = parse_application(&text, Path::new("apps/example-future-values.toml"))
        .expect("an unknown value does not refuse the file");

    assert_eq!(parsed.install.family, InstallerFamily::Unknown);
    match &parsed.detection {
        DetectionRule::Registry { path, .. } => assert_eq!(path.hive, HiveScope::Unknown),
        other => panic!("the registry rule was read as {other:?}"),
    }
    let direct = parsed
        .sources
        .iter()
        .find_map(|source| match source {
            SourceSpec::Direct(direct) => Some(direct),
            _ => None,
        })
        .expect("the direct source is kept");
    assert_eq!(direct.resolver, UrlResolver::Unknown);
}

/// Guards what follows from the fallbacks and not only the parse: an application whose
/// family was not recorded cannot be installed unattended, a direct source whose resolver
/// is not known is not supported, and a hive that is not known is carried as such so the
/// registry evaluation can refuse it. That evaluation lives in `winforge_detect`, which is
/// not a dependency of this crate, so its refusal is asserted beside `registry.rs` there.
#[test]
fn the_fallback_variants_of_an_unknown_value_refuse_instead_of_guessing() {
    let text = fixture("unknown-values-application.toml");
    let parsed = parse_application(&text, Path::new("apps/example-future-values.toml"))
        .expect("an unknown value does not refuse the file");

    assert!(!parsed.install.can_run_unattended());
    assert_eq!(
        parsed.install.family.unattended_obstacle(),
        Some(UnattendedObstacle::FamilyNotRecorded)
    );
    let direct = parsed
        .sources
        .iter()
        .find(|source| matches!(source, SourceSpec::Direct(_)))
        .expect("the direct source is kept");
    assert!(!direct.is_supported());
    match &parsed.detection {
        DetectionRule::Registry { path, .. } => assert_eq!(path.hive, HiveScope::Unknown),
        other => panic!("the registry rule was read as {other:?}"),
    }
}

/// Guards an unknown `detection.kind` read from a TOML file: the file parses, the rule is
/// `DetectionRule::Unknown` with its sibling `path` table dropped, and it reports itself
/// unsupported with the matching obstacle instead of being evaluated as absent. TOML and not
/// JSON for the reason given on the test above.
#[test]
fn an_unknown_detection_kind_in_a_catalog_application_file_reads_as_the_fallback_variant() {
    let text = fixture("unknown-values-detection-application.toml");
    let parsed = parse_application(&text, Path::new("apps/example-future-detection.toml"))
        .expect("an unknown detection kind does not refuse the file");

    assert_eq!(parsed.detection, DetectionRule::Unknown);
    assert!(!parsed.detection.is_supported());
    assert_eq!(
        parsed.detection.obstacle(),
        Some(DetectionObstacle::Unknown)
    );
}

#[test]
fn an_unknown_field_in_a_catalog_profile_file_is_ignored() {
    let text = fixture("unknown-fields-profile-catalog.toml");
    let parsed = parse_catalog_profile(&text, Path::new("profiles/office.toml"))
        .expect("unknown keys do not refuse the file");
    let expected = Profile {
        format: None,
        name: profile_name("office"),
        description: "Everyday work".to_owned(),
        inherits: Vec::new(),
        applications: vec![ProfileEntry {
            app_id: app_id("git"),
            selected: true,
            priority: None,
        }],
        settings: Vec::new(),
    };
    assert_eq!(parsed, expected);
}

#[test]
fn an_unknown_field_in_a_portable_profile_is_ignored() {
    let text = fixture("unknown-fields-profile-portable.toml");
    let parsed = parse_profile(&text, Path::new("profile.toml"))
        .expect("unknown keys do not refuse the file");
    let expected = Profile {
        format: None,
        name: profile_name("my-selection"),
        description: String::new(),
        inherits: Vec::new(),
        applications: vec![ProfileEntry {
            app_id: app_id("git"),
            selected: true,
            priority: None,
        }],
        settings: Vec::new(),
    };
    assert_eq!(parsed, expected);
}

// ---------------------------------------------------------------------------------------
// The preferences file
// ---------------------------------------------------------------------------------------

#[test]
fn the_written_preferences_have_the_committed_shape() {
    let mut preferences = Preferences::default();
    preferences.apply(PreferenceChange::Theme(WindowTheme::Light));
    preferences.apply(PreferenceChange::Language(Some(WindowLanguage::French)));
    let written = preferences.to_toml().expect("the preferences serialise");
    assert_body_matches_golden("preferences.toml", &written);

    let read = read_preferences(&fixtures_dir().join("preferences.toml"))
        .expect("the committed preferences read")
        .expect("the committed preferences are there");
    assert_eq!(read.theme(), Some(WindowTheme::Light));
    assert_eq!(read.language(), Some(WindowLanguage::French));
}

#[test]
fn a_preferences_file_in_a_future_format_is_refused() {
    let path = fixtures_dir().join("preferences-future-format.toml");
    match read_preferences(&path) {
        Err(PreferencesError::LaterFormat {
            found, expected, ..
        }) => assert_eq!((found, expected), (99, 1)),
        other => panic!("expected a later format, got {other:?}"),
    }
}

#[test]
fn a_preferences_file_from_a_later_build_is_rewritten_keeping_what_is_unknown() {
    let name = "unknown-fields-preferences.toml";
    let mut preferences = read_preferences(&fixtures_dir().join(name))
        .expect("unknown keys and values do not refuse the file")
        .expect("the fixture is there");
    assert_eq!(preferences.unknown_values().len(), 2);
    assert!(preferences.apply(PreferenceChange::Theme(WindowTheme::Light)));
    let written = preferences.to_toml().expect("the preferences serialise");

    let mut expected = as_value(name, &fixture(name));
    expected
        .as_table_mut()
        .expect("a document is a table")
        .insert("theme".to_owned(), toml::Value::String("light".to_owned()));
    assert_eq!(as_value("the written text", &written), expected);
}

// ---------------------------------------------------------------------------------------
// T4: the legacy format, read and never written
// ---------------------------------------------------------------------------------------

fn import_fixture() -> Imported {
    let root = fixtures_dir().join("legacy");
    match run_import(&root) {
        Ok(imported) => imported,
        Err(error) => panic!("the legacy fixture tree does not import: {error}"),
    }
}

fn imported_application<'a>(imported: &'a Imported, id: &str) -> &'a Application {
    imported
        .applications
        .iter()
        .find(|application| application.id.as_str() == id)
        .unwrap_or_else(|| panic!("{id} was not imported"))
}

#[test]
fn the_legacy_fixture_imports_the_expected_applications() {
    let imported = import_fixture();
    let ids: Vec<&str> = imported
        .applications
        .iter()
        .map(|application| application.id.as_str())
        .collect();
    // Sorted by identifier. `system-informer` is not in the fixture: the importer adds it
    // in place of the dropped process viewer, whether or not that one is present.
    assert_eq!(
        ids,
        ["example-editor", "example-runtime", "system-informer"]
    );
    assert_eq!(imported.report.applications_written, 3);
}

#[test]
fn a_legacy_application_with_every_mapped_field_converts_as_documented() {
    let imported = import_fixture();
    let editor = imported_application(&imported, "example-editor");

    assert_eq!(editor.name, "Example Editor");
    assert_eq!(editor.category.as_str(), "developer-tools");
    assert_eq!(editor.description, "A text editor used by the fixture.");
    assert_eq!(editor.homepage.as_deref(), Some("https://example.invalid/"));
    assert_eq!(editor.priority.get(), 20);
    assert!(editor.default_required);
    assert!(editor.verified);
    assert_eq!(editor.last_verified, Some(Date::constant(2026, 3, 4)));
    // Tags are lower-cased.
    assert_eq!(editor.tags, ["editor", "text"]);
    assert_eq!(editor.known_issues, ["Slow to start."]);
    assert_eq!(editor.preferred_update_source, Some(SourceKind::Winget));

    // Sources come in the fixed order winget, chocolatey, store, direct.
    assert_eq!(editor.sources.len(), 3);
    assert_eq!(
        editor.sources[0],
        SourceSpec::Winget {
            id: "Example.Editor".to_owned()
        }
    );
    assert_eq!(
        editor.sources[1],
        SourceSpec::Chocolatey {
            package: "example-editor".to_owned()
        }
    );
    match &editor.sources[2] {
        SourceSpec::Direct(direct) => {
            assert_eq!(
                direct.url,
                "https://example.invalid/downloads/editor-setup.msi"
            );
            assert_eq!(direct.resolver, UrlResolver::Static);
            assert_eq!(direct.expected_publisher.as_deref(), Some("Example Ltd"));
            assert_eq!(
                direct.sha256,
                Some(Sha256Digest::from_bytes([0xab; 32])),
                "the digest comes from the application database"
            );
            assert_eq!(direct.file_name, None);
        }
        other => panic!("expected a direct source, got {other:?}"),
    }

    // A file detection under %ProgramFiles% becomes a root and a relative path.
    assert_eq!(
        editor.detection,
        DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: "ExampleEditor\\editor.exe".to_owned(),
                read_version: true,
            }]
        }
    );

    // A direct .msi URL is an MSI; the application's own arguments win over the download
    // data's, and the zero exit code is dropped from the extra success codes.
    assert_eq!(editor.install.family, InstallerFamily::Msi);
    assert_eq!(editor.install.arguments, ["/quiet", "/norestart"]);
    assert_eq!(editor.install.extra_success_exit_codes, [3010]);

    assert_eq!(editor.dependencies.len(), 1);
    let dependency = &editor.dependencies[0];
    assert_eq!(dependency.app_id.as_str(), "example-runtime");
    assert_eq!(dependency.kind, DependencyKind::Required);
    // This version cannot check a minimum version, so the import drops it and says so.
    assert_eq!(dependency.min_version, None);
    assert_eq!(
        imported.report.unmapped["entry.Dependencies.MinVersion"].subjects,
        ["ExampleEditor"]
    );
    assert_eq!(dependency.reason, "needs the runtime");

    // `!Sandbox` is read as an exclusion and `VMware` is matched without case.
    assert_eq!(
        editor.environment_restrictions,
        [
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::WindowsSandbox
            },
            EnvironmentRestriction::ExcludedIn {
                environment: Environment::VMware
            },
        ]
    );
    assert!(
        editor
            .maintainer_notes
            .iter()
            .any(|note| note == "Checked against the vendor page.")
    );
}

#[test]
fn a_legacy_registry_detection_keeps_its_hive_and_reads_both_views() {
    let imported = import_fixture();
    let runtime = imported_application(&imported, "example-runtime");
    assert_eq!(
        runtime.detection,
        DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::LocalMachine,
                path: "SOFTWARE\\Example\\Runtime".to_owned(),
                view: RegistryView::Both,
            },
            version_key: Some("Version".to_owned()),
        }
    );
    assert_eq!(
        runtime.sources,
        [SourceSpec::Winget {
            id: "Example.Runtime".to_owned()
        }]
    );
    // No direct URL: the installer is whatever the package manager owns.
    assert_eq!(runtime.install.family, InstallerFamily::PackageManaged);
    assert_eq!(runtime.priority.get(), 5);
}

#[test]
fn the_legacy_profile_converts_and_swaps_the_dropped_application() {
    let imported = import_fixture();
    assert_eq!(imported.profiles.len(), 1);
    let profile = &imported.profiles[0];
    assert_eq!(profile.name.as_str(), "office-basics");
    assert_eq!(profile.description, "A small profile of the fixture.");
    assert_eq!(
        profile
            .inherits
            .iter()
            .map(ProfileName::as_str)
            .collect::<Vec<_>>(),
        ["base-set"]
    );
    // The duplicate is dropped, the order is kept, the dropped viewer is replaced in
    // place, and every entry is selected with no priority of its own.
    let entries: Vec<(&str, bool, Option<Priority>)> = profile
        .applications
        .iter()
        .map(|entry| (entry.app_id.as_str(), entry.selected, entry.priority))
        .collect();
    assert_eq!(
        entries,
        [
            ("example-editor", true, None),
            ("example-runtime", true, None),
            ("system-informer", true, None),
        ]
    );
}

#[test]
fn the_legacy_import_reports_what_it_could_not_map() {
    let imported = import_fixture();
    let report = &imported.report;

    // Repeated from the import test above on purpose: this test is about the whole report,
    // and reads on its own.
    assert_eq!(report.applications_written, 3);
    assert_eq!(report.profiles_written, 1);

    // The download data declined to pin a digest for the editor.
    assert_eq!(report.skipped_validations, ["example-editor"]);

    // The application's install arguments and the download data's silent arguments differ,
    // and the application database is the value that is kept.
    let disagreement = report
        .disagreements
        .iter()
        .find(|item| item.field == "install arguments")
        .expect("the argument disagreement is reported");
    assert_eq!(disagreement.app.as_str(), "example-editor");
    assert_eq!(disagreement.applications_json, "/quiet /norestart");
    assert_eq!(disagreement.download_sources, "/S");

    // Keys the importer does not know are named, with the application they were found on.
    let unknown_entry = report
        .unmapped
        .get("entry.LegacyOnly")
        .expect("an unknown application field is reported, not dropped silently");
    assert_eq!(unknown_entry.subjects, ["ExampleEditor"]);
    assert!(
        report
            .unmapped
            .contains_key("download-sources.trustedDomains")
    );
    assert!(report.unmapped.contains_key("profile.Version"));
    assert!(report.unmapped.contains_key("profile.SystemConfig"));
    assert!(report.unmapped.contains_key("applications.json.Categories"));

    // A parent profile that was not imported is a problem the report names.
    assert!(
        report
            .profile_problems
            .iter()
            .any(|problem| problem.contains("base-set")),
        "{:?}",
        report.profile_problems
    );
    // Download data for an application the database does not have is noted, not imported.
    assert!(
        report
            .notes
            .iter()
            .any(|note| note.contains("NoSuchApplication")),
        "{:?}",
        report.notes
    );
    // The product-owner replacement is recorded.
    assert!(
        report
            .catalog_changes
            .iter()
            .any(|change| change.contains("system-informer")),
        "{:?}",
        report.catalog_changes
    );
}

#[test]
fn a_legacy_import_written_out_and_read_back_is_the_same_catalog() {
    let imported = import_fixture();
    let directory = tempfile::tempdir().expect("a temporary directory");
    imported
        .write_to(directory.path())
        .expect("the import is written");
    let contents = read_directory(directory.path()).expect("the written directory reads back");
    assert_eq!(contents.applications, imported.applications);
    assert_eq!(contents.profiles, imported.profiles);
    let catalog = read_catalog(directory.path(), "fixture").expect("the written catalog loads");
    assert_eq!(catalog.len(), imported.applications.len());
}

// ---------------------------------------------------------------------------------------
// The format number of an application file and of a profile file
// ---------------------------------------------------------------------------------------
//
// The rule is strict about what the program writes and forgiving about what a person types:
// a file with no number is format 1 and is accepted, a number above the one this build reads
// is refused, and the program stamps the number as the first key of what it writes. The eight
// goldens above carry no number and must stay that way: they stand for files a person wrote.

/// The text of a committed golden with a `format` line put in front of everything else, which
/// is a valid place for a key whatever the file holds: at the very top, a bare key lands in the
/// document's root table, before any `[section]` header opens another one.
fn with_format_line(golden: &str, number: u32) -> String {
    format!("format = {number}\n{}", fixture(golden))
}

/// The typed refusal of a format number: the file, the number it declares and the newest one
/// read.
fn format_refusal(error: &CoreError) -> (&Path, u32, u32) {
    match error {
        CoreError::Format {
            path,
            found,
            newest,
        } => (path, *found, *newest),
        other => panic!("expected a format refusal, got {other:?}"),
    }
}

fn refusal_text(error: &CoreError) -> String {
    match error {
        CoreError::Parse { source, .. } => source.to_string(),
        other => panic!("expected a parse error, got {other:?}"),
    }
}

#[test]
fn an_application_file_with_no_format_number_is_accepted_as_format_one() {
    let text = fixture("application-command.toml");
    assert!(
        !text.contains("format"),
        "application-command.toml must carry no format number for this test to mean anything"
    );
    let path = PathBuf::from("apps").join("example-command.toml");
    let parsed = parse_application(&text, &path).expect("a file with no number is format 1");
    assert_eq!(parsed.format, None);
}

#[test]
fn an_application_file_from_a_higher_format_is_refused_naming_both_numbers() {
    let later = APPLICATION_FORMAT + 1;
    let text = with_format_line("application-command.toml", later);
    let path = PathBuf::from("apps").join("example-command.toml");
    let error = parse_application(&text, &path).expect_err("a higher format must be refused");
    assert_eq!(
        format_refusal(&error),
        (path.as_path(), later, APPLICATION_FORMAT)
    );
}

#[test]
fn an_application_file_declaring_the_current_format_is_accepted() {
    let text = with_format_line("application-command.toml", APPLICATION_FORMAT);
    let path = PathBuf::from("apps").join("example-command.toml");
    let parsed = parse_application(&text, &path).expect("the current format is read");
    assert_eq!(parsed.format, Some(APPLICATION_FORMAT));
}

#[test]
fn an_application_file_declaring_format_zero_is_refused() {
    let text = with_format_line("application-command.toml", 0);
    let path = PathBuf::from("apps").join("example-command.toml");
    let error = parse_application(&text, &path).expect_err("format 0 must be refused");
    assert_eq!(
        format_refusal(&error),
        (path.as_path(), 0, APPLICATION_FORMAT)
    );
}

#[test]
fn a_profile_file_with_no_format_number_is_accepted_as_format_one() {
    let text = fixture("profile-portable.toml");
    assert!(
        !text.contains("format"),
        "profile-portable.toml must carry no format number for this test to mean anything"
    );
    let parsed =
        parse_profile(&text, Path::new("profile.toml")).expect("a file with no number is format 1");
    assert_eq!(parsed.format, None);
}

#[test]
fn a_profile_file_from_a_higher_format_is_refused_naming_both_numbers() {
    let later = PROFILE_FORMAT + 1;
    let text = with_format_line("profile-portable.toml", later);
    let error = parse_profile(&text, Path::new("profile.toml"))
        .expect_err("a higher format must be refused");
    assert_eq!(
        format_refusal(&error),
        (Path::new("profile.toml"), later, PROFILE_FORMAT)
    );
    // The catalog reader goes through the same check.
    let catalog_text = with_format_line("profile-catalog.toml", later);
    assert!(parse_catalog_profile(&catalog_text, Path::new("profiles/office.toml")).is_err());
}

#[test]
fn a_profile_file_declaring_format_zero_is_refused() {
    let text = with_format_line("profile-portable.toml", 0);
    let error =
        parse_profile(&text, Path::new("profile.toml")).expect_err("format 0 must be refused");
    assert_eq!(
        format_refusal(&error),
        (Path::new("profile.toml"), 0, PROFILE_FORMAT)
    );
}

#[test]
fn a_stamped_profile_is_written_with_its_format_as_the_first_line() {
    let mut profile = portable_profile();
    profile.format = Some(PROFILE_FORMAT);
    let written = profile_to_toml(&profile).expect("the profile serialises");
    assert_eq!(
        written.lines().next(),
        Some(format!("format = {PROFILE_FORMAT}").as_str()),
        "{written}"
    );
    let parsed = parse_profile(&written, Path::new("profile.toml")).expect("it reads back");
    assert_eq!(parsed, profile);
}

#[test]
fn a_stamped_application_is_written_with_its_format_as_the_first_line() {
    let mut application = registry_application();
    application.format = Some(APPLICATION_FORMAT);
    let written = application_to_toml(&application).expect("the application serialises");
    assert_eq!(
        written.lines().next(),
        Some(format!("format = {APPLICATION_FORMAT}").as_str()),
        "{written}"
    );
    let path = PathBuf::from("apps").join(format!("{}.toml", application.id));
    let parsed = parse_application(&written, &path).expect("it reads back");
    assert_eq!(parsed, application);
}

#[test]
fn an_unstamped_value_is_written_without_a_format_line() {
    let written = profile_to_toml(&portable_profile()).expect("the profile serialises");
    assert!(!written.contains("format"), "{written}");
    let written = application_to_toml(&registry_application()).expect("it serialises");
    assert!(!written.contains("format"), "{written}");
}

#[test]
fn a_legacy_import_stamps_every_file_it_writes_with_the_current_format() {
    let imported = import_fixture();
    assert!(!imported.applications.is_empty() && !imported.profiles.is_empty());
    assert!(
        imported
            .applications
            .iter()
            .all(|application| application.format == Some(APPLICATION_FORMAT))
    );
    assert!(
        imported
            .profiles
            .iter()
            .all(|profile| profile.format == Some(PROFILE_FORMAT))
    );
    let directory = tempfile::tempdir().expect("a temporary directory");
    imported
        .write_to(directory.path())
        .expect("the import is written");
    let first = fs::read_dir(directory.path().join("apps"))
        .expect("the apps folder exists")
        .next()
        .expect("one application was written")
        .expect("the entry is readable")
        .path();
    let text = fs::read_to_string(first).expect("the file reads");
    let first_body_line = text
        .lines()
        .find(|line| !line.starts_with('#') && !line.is_empty());
    assert_eq!(
        first_body_line,
        Some(format!("format = {APPLICATION_FORMAT}").as_str())
    );
}

#[test]
fn a_later_build_application_file_whose_body_does_not_parse_is_refused_as_a_format_refusal() {
    // Built by hand: `with_format_line` prepends a number to a body that still parses, which
    // cannot tell whether the number is read before the body. Here `sources` is a string, which
    // this build's types cannot read, so only a number read first can refuse the file as newer.
    let later = APPLICATION_FORMAT + 1;
    let text = format!(
        "format = {later}
id = \"example-command\"
sources = \"a shape this build has never seen\"
"
    );
    let path = PathBuf::from("apps").join("example-command.toml");
    let error = parse_application(&text, &path).expect_err("a later format must be refused");
    assert_eq!(
        format_refusal(&error),
        (path.as_path(), later, APPLICATION_FORMAT)
    );
}

#[test]
fn a_later_build_profile_file_whose_body_does_not_parse_is_refused_as_a_format_refusal() {
    let later = PROFILE_FORMAT + 1;
    let text = format!(
        "format = {later}
name = \"later\"
applications = \"a shape this build has never seen\"
"
    );
    let error = parse_profile(&text, Path::new("profile.toml"))
        .expect_err("a later format must be refused");
    assert_eq!(
        format_refusal(&error),
        (Path::new("profile.toml"), later, PROFILE_FORMAT)
    );
}

#[test]
fn a_file_with_no_format_number_and_an_unparseable_body_is_a_parse_error() {
    // With no number there is no format to refuse: the body's own error is what is reported.
    let application = "id = \"example-command\"
sources = \"not a list\"
";
    let path = PathBuf::from("apps").join("example-command.toml");
    let sentence = refusal_text(&parse_application(application, &path).unwrap_err());
    assert!(!sentence.contains("this build reads format"), "{sentence}");
    let profile = "name = \"x\"
applications = \"not a list\"
";
    let sentence = refusal_text(&parse_profile(profile, Path::new("profile.toml")).unwrap_err());
    assert!(!sentence.contains("this build reads format"), "{sentence}");
}

// ---------------------------------------------------------------------------------------
// A key this version refuses: the minimum version of a dependency
// ---------------------------------------------------------------------------------------

#[test]
fn an_application_file_that_asks_for_a_minimum_version_is_refused_naming_the_dependency() {
    let text = fixture("refused-min-version.toml");
    let path = PathBuf::from("apps").join("example-command.toml");
    let error = parse_application(&text, &path).expect_err("a minimum version is refused");
    assert_eq!(
        error.cause(),
        CoreCause::MinVersionNotSupported {
            path: path.clone(),
            app_id: app_id("git"),
        }
    );
    // The one line is the only thing wrong with the file.
    let line = "min_version = \"2.43.0\"";
    assert!(text.contains(line), "{text}");
    let without = text.replace(line, "");
    parse_application(&without, &path).expect("without the line the file is read");
}

// ---------------------------------------------------------------------------------------
// The setting file: read by this build, written by nobody
// ---------------------------------------------------------------------------------------

/// The path a setting file of the fixtures is read as. The file name must be the identifier,
/// which the committed files are not (they are named for what they pin), so the reader is given
/// the name it would have in a catalog, as the application tests do.
fn setting_path() -> PathBuf {
    PathBuf::from("settings").join("example-setting.toml")
}

fn declared_setting() -> Setting {
    Setting {
        format: Some(SETTING_FORMAT),
        id: SettingId::new("example-setting").unwrap(),
        name: "Example setting".to_owned(),
        description: "A setting written by hand, with every field the reader knows.".to_owned(),
        hive: SettingHive::CurrentUser,
        key_path: KeyPath::new(r"Software\Example\Advanced").unwrap(),
        value_name: ValueName::new("ExampleValue").unwrap(),
        wanted: RegistryValue::Sz {
            value: "Consolas".to_owned(),
        },
        maintainer_notes: vec![
            "Measured on a real machine.".to_owned(),
            "Second note, never shown to the user.".to_owned(),
        ],
        last_verified: Some(Date::constant(2026, 12, 15)),
        verified: true,
    }
}

#[test]
fn a_committed_setting_file_is_read_with_every_field_it_declares() {
    // There is no `a_written_catalog_setting_file_has_the_committed_shape` next to this one
    // because nothing in the program writes a setting file; see the module documentation. What
    // is pinned is the reading side: the names of the keys, the spelling of the hive and of the
    // value kind, and that a literal-quoted key path keeps its backslashes.
    let text = fixture("setting-declaration.toml");
    let parsed = parse_setting(&text, &setting_path())
        .unwrap_or_else(|error| panic!("setting-declaration.toml does not parse: {error}"));
    assert_eq!(parsed, declared_setting());
}

#[test]
fn a_committed_setting_file_from_a_higher_format_is_refused_naming_both_numbers() {
    // Hand-written and never regenerated from this build: a file produced today would carry
    // whatever SETTING_FORMAT is, and would become readable after a bump. Its body holds a
    // value kind this build refuses, so only a number read before the body can refuse the
    // file as newer instead of calling it corrupt.
    let text = fixture("setting-future-format.toml");
    let error = parse_setting(&text, &setting_path()).expect_err("a higher format is refused");
    assert_eq!(
        format_refusal(&error),
        (setting_path().as_path(), 99, SETTING_FORMAT)
    );
    let zero = text.replace("format = 99", "format = 0");
    let error = parse_setting(&zero, &setting_path()).expect_err("format 0 is refused");
    assert_eq!(
        format_refusal(&error),
        (setting_path().as_path(), 0, SETTING_FORMAT)
    );
}

#[test]
fn an_unknown_field_in_a_catalog_setting_file_is_ignored() {
    // Hand-written like unknown-fields-application.toml. It stands for a file written by a
    // later build that has only added keys: one at the top level, one inside `wanted` and a
    // whole table. An unknown VALUE KIND is another matter and is refused, never folded, as
    // `setting.rs` explains: the payload is the value.
    let text = fixture("unknown-fields-setting.toml");
    let parsed =
        parse_setting(&text, &setting_path()).expect("unknown keys do not refuse the file");
    assert_eq!(parsed.format, Some(SETTING_FORMAT));
    assert_eq!(parsed.id.as_str(), "example-setting");
    assert_eq!(parsed.key_path.as_str(), r"Software\Example\Advanced");
    assert_eq!(parsed.value_name.as_str(), "ExampleValue");
    assert_eq!(parsed.wanted, RegistryValue::Dword { value: 7 });
    assert!(!parsed.verified);
}
