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

//! The catalog compiled into the binary.
//!
//! The repository `catalog/` directory is embedded as it is, so a single executable carries
//! every shipped application and profile. A file that fails to parse is an error naming that
//! file: a catalog entry that silently disappears is an application nobody can find.

use std::path::{Path, PathBuf};

use rust_embed::RustEmbed;

use crate::catalog::Catalog;
use crate::catalog::toml_io::{
    APPLICATIONS_DIR, FILE_EXTENSION, PROFILES_DIR, SETTINGS_DIR, parse_application,
    parse_catalog_profile, parse_setting,
};
use crate::error::CoreError;

/// The revision label of the embedded catalog, shown in diagnostics.
pub const EMBEDDED_REVISION: &str = concat!("embedded-", env!("CARGO_PKG_VERSION"));

#[derive(RustEmbed)]
#[folder = "../../catalog"]
struct Shipped;

/// The names of the embedded files under one sub-directory, sorted.
fn names_under(directory: &str) -> Vec<String> {
    let prefix = format!("{directory}/");
    let suffix = format!(".{FILE_EXTENSION}");
    let mut names: Vec<String> = Shipped::iter()
        .map(|name| name.to_string())
        .filter(|name| name.starts_with(&prefix) && name.ends_with(&suffix))
        .collect();
    names.sort();
    names
}

/// The text of one embedded file.
///
/// # Errors
///
/// Returns [`CoreError::MissingEmbeddedFile`] when there is no such file, and
/// [`CoreError::Parse`] when it is not valid UTF-8.
pub fn embedded_text(name: &str) -> Result<String, CoreError> {
    let file = Shipped::get(name).ok_or_else(|| CoreError::MissingEmbeddedFile(name.to_owned()))?;
    String::from_utf8(file.data.into_owned()).map_err(|source| CoreError::Parse {
        path: PathBuf::from(name),
        source: Box::new(source),
    })
}

/// The catalog shipped inside this build.
///
/// A build with no catalog in it is refused rather than returned as an empty catalog: the
/// product would otherwise report zero applications and never say why. The derive behind
/// [`Shipped`] checks that the folder exists, not that it has contents, so a tree where
/// `catalog/apps/` is present but empty compiles and would ship that way.
///
/// The emptiness check lives here and not in `names_under` or `embedded_text` on purpose: the
/// download-hosts reader maps [`CoreError::MissingEmbeddedFile`] to an empty default, and a
/// check pushed down into `embedded_text` would be swallowed by it.
///
/// Limit, stated so no test implies otherwise: nothing in this tree can prove that a debug
/// build fails closed. A debug build reads the folder named by the derive at run time, and the
/// only way to make that listing come back empty is to move the real `catalog/` directory, so
/// that configuration stays uncovered by construction. The tests below cover the assembly in
/// [`catalog_from`], which is where the check sits.
///
/// # Errors
///
/// Returns [`CoreError::EmbeddedCatalogEmpty`] naming the directory when the build embeds no
/// application file or no profile file, a [`CoreError`] naming the first embedded file that
/// does not parse, or [`CoreError::DuplicateApplication`] when two files declare one
/// application.
pub fn shipped_catalog() -> Result<Catalog, CoreError> {
    catalog_from(
        &names_under(APPLICATIONS_DIR),
        &names_under(PROFILES_DIR),
        &names_under(SETTINGS_DIR),
        embedded_text,
    )
}

/// Assembles a catalog from the names of its application, profile and setting files, reading
/// each one through `read`.
///
/// The application and profile lists must be non-empty: an empty one is
/// [`CoreError::EmbeddedCatalogEmpty`] naming its directory, checked before anything is read.
/// The settings list may be empty: a build with no setting declared is a build with nothing to
/// apply, not one that lost its catalog.
fn catalog_from(
    applications: &[String],
    profiles: &[String],
    settings: &[String],
    read: impl Fn(&str) -> Result<String, CoreError>,
) -> Result<Catalog, CoreError> {
    for (directory, names) in [(APPLICATIONS_DIR, applications), (PROFILES_DIR, profiles)] {
        if names.is_empty() {
            return Err(CoreError::EmbeddedCatalogEmpty(directory.to_owned()));
        }
    }
    let mut catalog = Catalog::new(EMBEDDED_REVISION);
    for name in applications {
        let text = read(name)?;
        catalog.insert_application(parse_application(&text, Path::new(name))?)?;
    }
    for name in profiles {
        let text = read(name)?;
        catalog.insert_profile(parse_catalog_profile(&text, Path::new(name))?);
    }
    for name in settings {
        let text = read(name)?;
        catalog.insert_setting(parse_setting(&text, Path::new(name))?);
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{catalog_from, embedded_text, shipped_catalog};
    use crate::error::CoreError;
    use crate::ids::{AppId, ProfileName};

    /// The applications the shipped catalog holds. A change here is a decision.
    /// 2026-12-06: 210, after fifteen `ArtCraft` suite entries.
    /// 2026-12-09: 208, after Julien removed perplexity and windsurf.
    /// 2026-12-09: 209, after dotnet-desktop-runtime10 was added.
    const EXPECTED_APPLICATIONS: usize = 209;
    /// The profiles the shipped catalog holds.
    const EXPECTED_PROFILES: usize = 5;
    /// The settings the shipped catalog holds. A change here is a decision.
    /// 2026-12-15: 3, the first three declarations, each measured on a real machine.
    const EXPECTED_SETTINGS: usize = 3;

    #[test]
    fn the_shipped_catalog_loads_and_is_not_empty() {
        let catalog = shipped_catalog().unwrap();
        assert!(!catalog.is_empty());
        assert_eq!(catalog.len(), EXPECTED_APPLICATIONS);
        assert_eq!(catalog.profiles().count(), EXPECTED_PROFILES);
        assert_eq!(catalog.settings().count(), EXPECTED_SETTINGS);
    }

    /// A declaration nobody measured is not acceptable in this catalog: each shipped setting
    /// carries a verification date and a note, and the three exercise the three cases a record
    /// of a change has to prove (a number, a string, and a value that is absent beforehand).
    #[test]
    fn every_shipped_setting_was_measured_and_the_three_cases_are_covered() {
        use crate::setting::RegistryValue;

        let catalog = shipped_catalog().unwrap();
        let mut numbers = 0_usize;
        let mut strings = 0_usize;
        let mut absent_before = 0_usize;
        for setting in catalog.settings() {
            assert!(setting.verified, "{} is not verified", setting.id);
            assert!(
                setting.last_verified.is_some(),
                "{} has no verification date",
                setting.id
            );
            assert!(
                !setting.maintainer_notes.is_empty(),
                "{} carries no measurement note",
                setting.id
            );
            match setting.wanted {
                RegistryValue::Dword { .. } => numbers += 1,
                RegistryValue::Sz { .. } => strings += 1,
            }
            if setting
                .maintainer_notes
                .iter()
                .any(|note| note.contains("was absent"))
            {
                absent_before += 1;
            }
        }
        assert!(numbers >= 1, "no shipped setting is a number");
        assert!(strings >= 1, "no shipped setting is a string");
        assert!(absent_before >= 1, "no shipped setting was measured absent");
    }

    #[test]
    fn a_missing_embedded_file_is_named() {
        let error = embedded_text("apps/does-not-exist.toml").unwrap_err();
        assert!(
            matches!(error, CoreError::MissingEmbeddedFile(name) if name.contains("does-not-exist"))
        );
    }

    #[test]
    fn every_shipped_profile_resolves_to_applications_the_catalog_has() {
        let catalog = shipped_catalog().unwrap();
        for profile in catalog.profiles() {
            let resolved = catalog.resolve_profile(&profile.name).unwrap();
            assert!(
                !resolved.applications.is_empty(),
                "{} is empty",
                profile.name
            );
            for entry in &resolved.applications {
                assert!(
                    catalog.application(&entry.app_id).is_some(),
                    "profile {} names {}, which the catalog does not have",
                    profile.name,
                    entry.app_id
                );
            }
        }
    }

    /// Guard for the MVP profiles, which are meant for a fresh Windows PC: every ticked entry
    /// must have a source that can install there. The criterion is a `winget` source, or a
    /// `direct` source whose resolver is supported. A Store source does not count (its
    /// detection is unsupported, so the entry is skipped), nor does Chocolatey (absent on a
    /// fresh PC, and the pre-flight refuses a plan that needs it when `choco.exe` is missing), nor a
    /// `windows_feature` (unavailable on Home), nor a `direct` source with an unsupported
    /// resolver. An entry that fails is unticked in the profile, not removed.
    #[test]
    fn every_ticked_entry_of_the_shipped_profiles_can_install_on_a_fresh_pc() {
        use crate::source::SourceSpec;

        let catalog = shipped_catalog().unwrap();
        let mut dead = Vec::new();
        for name in ["base", "office", "gaming", "personnel"] {
            let resolved = catalog
                .resolve_profile(&ProfileName::new(name).unwrap())
                .unwrap();
            for entry in resolved.selected() {
                let application = catalog.application(&entry.app_id).unwrap();
                let installs_on_a_fresh_pc =
                    application.sources.iter().any(|source| match source {
                        SourceSpec::Winget { .. } => true,
                        SourceSpec::Direct(direct) => direct.resolver.is_supported(),
                        SourceSpec::Chocolatey { .. }
                        | SourceSpec::Store { .. }
                        | SourceSpec::WindowsFeature { .. } => false,
                    });
                if !installs_on_a_fresh_pc {
                    dead.push(format!("{name}: {}", entry.app_id));
                }
            }
        }
        assert!(
            dead.is_empty(),
            "ticked entries with no source that installs on a fresh PC (set `selected = false`): {dead:?}"
        );
    }

    /// The owner rule of 2026-12-08: an application that installs for one account only is
    /// never ticked by a shipped profile, inheritance included.
    #[test]
    fn no_shipped_profile_ticks_a_per_user_only_application() {
        let catalog = shipped_catalog().unwrap();
        let mut offenders = Vec::new();
        for profile in catalog.profiles() {
            let resolved = catalog.resolve_profile(&profile.name).unwrap();
            for entry in resolved.selected() {
                let application = catalog.application(&entry.app_id).unwrap();
                if application.install.per_user {
                    offenders.push(format!("{}: {}", profile.name, entry.app_id));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "shipped profiles tick per-user applications (set `selected = false` or remove them): {offenders:?}"
        );
    }

    #[test]
    fn the_replacement_for_the_dropped_process_viewer_is_in_the_base_profile() {
        let catalog = shipped_catalog().unwrap();
        assert!(
            catalog
                .application(&AppId::new("process-hacker").unwrap())
                .is_none()
        );
        let system_informer = catalog
            .application(&AppId::new("system-informer").unwrap())
            .unwrap();
        assert!(!system_informer.verified);
        assert!(system_informer.last_verified.is_none());
        let base = catalog
            .resolve_profile(&ProfileName::new("base").unwrap())
            .unwrap();
        assert!(
            base.applications
                .iter()
                .any(|entry| entry.app_id.as_str() == "system-informer")
        );
    }

    #[test]
    fn the_shipped_catalog_reports_only_the_gaps_we_expect() {
        let gaps = shipped_catalog().unwrap().gaps();
        // Measured on the first import of the legacy data. A change in any of these
        // numbers means a catalog entry or a rule changed: read the diff, then update the
        // number on purpose.
        // battle-net (query endpoint, no package manager), fluent-cleaner (a ZIP archive, no
        // package manager) and windows-sandbox (its only source is a Windows feature, which is
        // not an installable source; its detection is a file rule since 2026-12-04).
        let names: Vec<&str> = gaps.no_supported_source.iter().map(AppId::as_str).collect();
        assert_eq!(names, ["battle-net", "fluent-cleaner", "windows-sandbox"]);
        assert_eq!(gaps.no_supported_source.len(), EXPECTED_NO_SUPPORTED_SOURCE);
        // 1 detection by command. The 14 by Store package are gone since 2026-12-08, when the
        // rule kind began to be read from the package API, and the 2 by Windows feature since
        // 2026-12-04: wsl2 and windows-sandbox now use file rules.
        assert_eq!(
            gaps.detection_unsupported.len(),
            EXPECTED_UNSUPPORTED_DETECTION
        );
        assert_eq!(
            gaps.cannot_run_unattended.len(),
            EXPECTED_CANNOT_RUN_UNATTENDED
        );
        assert_eq!(gaps.affected_applications(), EXPECTED_AFFECTED);
    }

    // Same shape as `no_entry_detects_by_a_windows_feature_today` in
    // `crates/winforge-cli/tests/documented_figures.rs`: it refuses a shipped declaration the
    // program cannot honour. Here the field is parsed and never read, so this closes the silent
    // half of the gap and not the enforcement itself. Only the shipped catalog is swept: the
    // test fixtures pin `min_version` bytes on purpose and must stay out of this population.
    #[test]
    fn no_shipped_dependency_declares_a_min_version_because_nothing_enforces_it_today() {
        let catalog = shipped_catalog().unwrap();
        let mut dependency_count = 0_usize;
        for application in catalog.applications() {
            for dependency in &application.dependencies {
                dependency_count += 1;
                assert!(
                    dependency.min_version.is_none(),
                    "application {} declares min_version {:?} on its dependency {}: the field                      is never enforced, so declaring it would be silently ignored",
                    application.id,
                    dependency.min_version,
                    dependency.app_id
                );
            }
        }
        assert!(
            dependency_count > 0,
            "the shipped catalog declares no dependency at all, so this sweep would prove nothing"
        );
    }

    /// 3 applications nothing can install, 15 whose presence cannot be decided and 12
    /// direct installers with no recorded family, 28 applications in all.
    ///
    /// 32 and 45 rather than 31 and 44 since 2026-12-03, on purpose: microsoft-teams moved
    /// from a file rule pointing at classic Teams, which Microsoft retired and which
    /// therefore answered "absent" with confidence and wrongly, to a `store_app` rule, which
    /// declares that it cannot tell. One more gap and one fewer wrong answer.
    ///
    /// 17 and 31 rather than 32 and 45 since 2026-12-04, on purpose: 15 of the 16 command
    /// rules were converted to file and registry rules, because detection by command was
    /// refused. `openai-codex` keeps its command rule and stays declared. Fourteen fewer
    /// applications have a gap rather than fifteen, because `git` still has the gap of an
    /// installer with no recorded family.
    const EXPECTED_NO_SUPPORTED_SOURCE: usize = 3;
    // 15 and 30 rather than 17 and 31 since 2026-12-04, on purpose: wsl2 and
    // windows-sandbox moved from the unimplemented windows_feature rule to file rules,
    // read from `catalog validate`. Only wsl2 leaves the affected set: windows-sandbox
    // still has no supported source, so it stays in the no-source bucket.
    const EXPECTED_UNSUPPORTED_DETECTION: usize = 1;
    // 1 and 15 rather than 15 and 28 since 2026-12-08, on purpose: the 14 Store package rules
    // are evaluated now, so they leave the static gap, and 13 applications leave the affected
    // set rather than 14, because windows-app-sdk21 keeps the gap of an installer with no
    // recorded family.
    // 12 and 28 rather than 14 and 30 since 2026-12-04: the installer family of parsec and
    // of git was measured on a clean virtual machine, so both left the unattended gap.
    const EXPECTED_CANNOT_RUN_UNATTENDED: usize = 12;
    const EXPECTED_AFFECTED: usize = 15;

    const FIXTURE_APPLICATION: &str = r#"
id = "fixture-app"
name = "Fixture"
category = "utility"
description = "A fixture"
homepage = "https://example.com/"
priority = 5
tags = []

[[sources]]
kind = "winget"
id = "Fixture.App"

[detection]
kind = "file"

[[detection.candidates]]
root = "program_files"
path = 'Fixture\fixture.exe'

[install]
family = "package_managed"
requires_elevation = false
per_user = false
"#;

    const FIXTURE_PROFILE: &str = r#"
name = "fixture-profile"
description = "A fixture profile"

[[applications]]
app_id = "fixture-app"
selected = true
"#;

    const FIXTURE_SETTING: &str = r#"
id = "fixture-setting"
name = "Fixture"
description = "A fixture setting"
hive = "HKCU"
key_path = 'Software\Fixture'
value_name = "Flag"

[wanted]
kind = "dword"
value = 1
"#;

    fn names(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    /// The text a reader would give for `name`: a fixture whose identifier is the file stem, so
    /// that every file handed to the reader in these tests really would parse and several can
    /// sit in one catalog.
    fn fixture_text(name: &str) -> String {
        let stem = Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap();
        if name.starts_with("settings/") {
            FIXTURE_SETTING.replace("fixture-setting", stem)
        } else if name.starts_with("profiles/") {
            FIXTURE_PROFILE.replace("fixture-profile", stem)
        } else {
            FIXTURE_APPLICATION.replace("fixture-app", stem)
        }
    }

    #[test]
    fn an_embedded_catalog_with_no_application_file_is_refused_naming_the_applications_directory() {
        let error = catalog_from(
            &[],
            &names(&["profiles/fixture-profile.toml"]),
            &[],
            |name| Ok(fixture_text(name)),
        )
        .unwrap_err();
        assert!(matches!(error, CoreError::EmbeddedCatalogEmpty(directory) if directory == "apps"));
    }

    #[test]
    fn an_embedded_catalog_with_no_profile_file_is_refused_naming_the_profiles_directory() {
        let error = catalog_from(&names(&["apps/fixture-app.toml"]), &[], &[], |name| {
            Ok(fixture_text(name))
        })
        .unwrap_err();
        assert!(
            matches!(error, CoreError::EmbeddedCatalogEmpty(directory) if directory == "profiles")
        );
    }

    #[test]
    fn an_embedded_catalog_with_both_directories_filled_assembles_every_application_and_profile() {
        let catalog = catalog_from(
            &names(&["apps/first-app.toml", "apps/second-app.toml"]),
            &names(&[
                "profiles/first-profile.toml",
                "profiles/second-profile.toml",
            ]),
            &names(&["settings/first-setting.toml"]),
            |name| Ok(fixture_text(name)),
        )
        .unwrap();
        assert_eq!(catalog.len(), 2);
        assert_eq!(catalog.profiles().count(), 2);
    }

    #[test]
    fn the_emptiness_check_runs_before_any_file_is_read() {
        let error = catalog_from(&names(&["apps/fixture-app.toml"]), &[], &[], |_| {
            Ok("this is not valid TOML [[[".to_owned())
        })
        .unwrap_err();
        assert!(
            matches!(error, CoreError::EmbeddedCatalogEmpty(directory) if directory == "profiles")
        );
    }

    #[test]
    fn battle_net_does_not_force_a_language() {
        let catalog = shipped_catalog().unwrap();
        let application = catalog
            .applications()
            .find(|application| application.id.as_str() == "battle-net")
            .unwrap();
        assert_eq!(application.install.arguments, ["--headless"]);
    }
}
