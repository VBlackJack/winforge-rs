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

//! Reading and writing a catalog as files.
//!
//! A catalog directory holds `apps/<id>.toml` and `profiles/<name>.toml`, one entry per
//! file. The importer and a future editor write through the functions here, so the shape
//! on disk has one serialiser.
//!
//! A file must be named after what it holds. `apps/vlc.toml` declaring `id = "vlc-beta"`
//! is refused: a reviewer looking for an entry by file name must find that entry.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::app::{APPLICATION_FORMAT, Application};
use crate::catalog::Catalog;
use crate::error::{CoreError, ProfileList};
use crate::ids::{AppId, ProfileName};
use crate::profile::{PROFILE_FORMAT, Profile};
use crate::setting::{SETTING_FORMAT, Setting};

/// The sub-directory of a catalog directory that holds the applications.
pub const APPLICATIONS_DIR: &str = "apps";
/// The sub-directory of a catalog directory that holds the profiles.
pub const PROFILES_DIR: &str = "profiles";
/// The sub-directory of a catalog directory that holds the settings.
pub const SETTINGS_DIR: &str = "settings";
/// The extension of every catalog file.
pub const FILE_EXTENSION: &str = "toml";
/// The oldest format number an application, profile or setting file can declare, which is
/// also what a file with no number is read as.
pub const OLDEST_FILE_FORMAT: u32 = 1;

const FILE_HEADER: &str = "# Copyright 2026 Julien Bombled\n\
                           # Licensed under the Apache License, Version 2.0. See LICENSE.\n\n";

/// A file whose name and content disagree.
#[derive(Debug, thiserror::Error)]
#[error("the file is named {file_name:?} but declares {declared:?}")]
struct NameMismatch {
    file_name: String,
    declared: String,
}

/// Refuses a declared format number outside [`OLDEST_FILE_FORMAT`] to `newest`. An absent
/// number is format 1 and is accepted: the file may have been written by a person.
fn check_format(path: &Path, declared: Option<u32>, newest: u32) -> Result<(), CoreError> {
    match declared {
        Some(found) if !(OLDEST_FILE_FORMAT..=newest).contains(&found) => Err(CoreError::Format {
            path: path.to_path_buf(),
            found,
            newest,
        }),
        _ => Ok(()),
    }
}

/// Refuses a name written twice in one list of a profile.
fn check_named_once<'a>(
    path: &Path,
    list: ProfileList,
    names: impl Iterator<Item = &'a str>,
) -> Result<(), CoreError> {
    let mut seen = BTreeSet::new();
    for name in names {
        if !seen.insert(name) {
            return Err(CoreError::NamedTwice {
                path: path.to_path_buf(),
                list,
                name: name.to_owned(),
            });
        }
    }
    Ok(())
}

/// The one key of an application file that is read before the rest.
///
/// The rename mirrors the receipt's `FormatProbe`, where it keeps the private name out of the
/// message a person reads. In TOML, unlike JSON, it has no observable effect: the root of a TOML
/// document is always a table, so text that is not one fails inside the parser before serde is
/// asked for a type, and no error we can produce names the struct. Measured on 2026-12-07 with
/// `toml` 1.2.3: a bare number, string or boolean gives "key with no value, expected `=`", an
/// array gives "unclosed table, expected `]`", and `format = "x"` names the key, not the struct.
#[derive(serde::Deserialize)]
#[serde(rename = "Application")]
struct ApplicationFormatProbe {
    #[serde(default)]
    format: Option<u32>,
}

/// The one key of a profile file that is read before the rest, renamed for the same reason as
/// [`ApplicationFormatProbe`], and with the same lack of effect in TOML, as measured there.
#[derive(serde::Deserialize)]
#[serde(rename = "Profile")]
struct ProfileFormatProbe {
    #[serde(default)]
    format: Option<u32>,
}

/// The one key of a setting file that is read before the rest, renamed for the same reason as
/// [`ApplicationFormatProbe`].
#[derive(serde::Deserialize)]
#[serde(rename = "Setting")]
struct SettingFormatProbe {
    #[serde(default)]
    format: Option<u32>,
}

/// Why a catalog file could not be written.
#[derive(Debug, thiserror::Error)]
pub enum CatalogWriteError {
    /// The entry could not be turned into TOML.
    #[error("cannot serialise {name}")]
    Serialize {
        /// The identifier of the entry.
        name: String,
        /// The serialiser error.
        #[source]
        source: toml::ser::Error,
    },
    /// The file or its directory could not be written.
    #[error("cannot write {path}")]
    Write {
        /// The path that could not be written.
        path: PathBuf,
        /// The file system error.
        #[source]
        source: io::Error,
    },
}

/// Everything found in one catalog directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectoryContents {
    /// The applications, sorted by file name.
    pub applications: Vec<Application>,
    /// The profiles, sorted by file name.
    pub profiles: Vec<Profile>,
    /// The settings, sorted by file name.
    pub settings: Vec<Setting>,
}

/// What loading a user directory on top of a catalog changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OverlayOutcome {
    /// Applications of an identifier the catalog already had, now replaced.
    pub replaced: Vec<AppId>,
    /// Applications the catalog did not have.
    pub added: Vec<AppId>,
    /// How many profiles were loaded, replacing any of the same name.
    pub profiles: usize,
    /// How many settings were loaded, replacing any of the same identifier.
    pub settings: usize,
}

fn read_error(path: &Path, source: io::Error) -> CoreError {
    CoreError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn parse_error(path: &Path, source: impl std::error::Error + Send + Sync + 'static) -> CoreError {
    CoreError::Parse {
        path: path.to_path_buf(),
        source: Box::new(source),
    }
}

fn check_name(path: &Path, declared: &str) -> Result<(), CoreError> {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    if stem == declared {
        Ok(())
    } else {
        Err(parse_error(
            path,
            NameMismatch {
                file_name: stem.to_owned(),
                declared: declared.to_owned(),
            },
        ))
    }
}

/// Parses an application from TOML text. `path` names the file in errors and must be
/// named after the application.
///
/// # Errors
///
/// Returns [`CoreError::Format`] when the file declares a format number this build does not read
/// (a file with no number is read as format 1), [`CoreError::Parse`] when the text is not a
/// valid application or when the file name and the declared identifier differ, and
/// [`CoreError::MinVersionNotSupported`] when a dependency carries `min_version`.
///
/// The checks run in this order: the format number, then the body, then the name. The number is
/// read on its own and refused before the body is parsed, so that a file from a later build
/// whose body this build's types cannot read is still refused as newer, naming both numbers,
/// not as invalid TOML. The name is checked last because it needs a parsed value.
pub fn parse_application(text: &str, path: &Path) -> Result<Application, CoreError> {
    let probe = toml::from_str::<ApplicationFormatProbe>(text)
        .map_err(|source| parse_error(path, source))?;
    check_format(path, probe.format, APPLICATION_FORMAT)?;
    let application: Application =
        toml::from_str(text).map_err(|source| parse_error(path, source))?;
    check_name(path, application.id.as_str())?;
    if let Some(dependency) = application
        .dependencies
        .iter()
        .find(|dependency| dependency.min_version.is_some())
    {
        return Err(CoreError::MinVersionNotSupported {
            path: path.to_path_buf(),
            app_id: dependency.app_id.clone(),
        });
    }
    Ok(application)
}

/// Parses a setting from TOML text. `path` names the file in errors and must be named after
/// the setting.
///
/// The format number is read on its own and refused before the body is parsed, for the reason
/// given on [`parse_application`]. The hive, the key path, the value name and the value kind
/// are checked by the types they deserialise into, so a declaration naming a machine-wide hive
/// is refused here, naming the hive.
///
/// # Errors
///
/// Returns [`CoreError::Format`] when the file declares a format number this build does not read
/// (a file with no number is read as format 1), and [`CoreError::Parse`] when the text is not a
/// valid setting or when the file name and the declared identifier differ.
pub fn parse_setting(text: &str, path: &Path) -> Result<Setting, CoreError> {
    let probe =
        toml::from_str::<SettingFormatProbe>(text).map_err(|source| parse_error(path, source))?;
    check_format(path, probe.format, SETTING_FORMAT)?;
    let setting = toml::from_str::<Setting>(text).map_err(|source| parse_error(path, source))?;
    check_name(path, setting.id.as_str())?;
    Ok(setting)
}

/// Parses a profile from TOML text. `path` names the file in errors.
///
/// The file name is deliberately **not** checked against the declared name. A profile in
/// the catalog is named after its file, and [`read_catalog_profile`] enforces that; but
/// the profile somebody carries beside the executable is always called `profile.toml`
/// while declaring whatever name they gave their selection, and that is the gesture the
/// whole product is sold on.
///
/// # Errors
///
/// Returns [`CoreError::Format`] when the file declares a format number this build does not read
/// (a file with no number is read as format 1), [`CoreError::Parse`] when the text is not a
/// valid profile, and [`CoreError::NamedTwice`] when one list names one thing twice.
///
/// The format number is read on its own and refused before the body is parsed, for the reason
/// given on [`parse_application`].
pub fn parse_profile(text: &str, path: &Path) -> Result<Profile, CoreError> {
    let probe =
        toml::from_str::<ProfileFormatProbe>(text).map_err(|source| parse_error(path, source))?;
    check_format(path, probe.format, PROFILE_FORMAT)?;
    let profile = toml::from_str::<Profile>(text).map_err(|source| parse_error(path, source))?;
    check_named_once(
        path,
        ProfileList::Application,
        profile
            .applications
            .iter()
            .map(|entry| entry.app_id.as_str()),
    )?;
    check_named_once(
        path,
        ProfileList::Setting,
        profile
            .settings
            .iter()
            .map(|entry| entry.setting_id.as_str()),
    )?;
    check_named_once(
        path,
        ProfileList::Parent,
        profile.inherits.iter().map(ProfileName::as_str),
    )?;
    Ok(profile)
}

/// Parses a profile that belongs to a catalog, where the file name must be the profile
/// name: two files claiming the same profile would otherwise both load and one would
/// silently win.
///
/// # Errors
///
/// Returns what [`parse_profile`] returns, and [`CoreError::Parse`] when the file name and the
/// declared name differ.
pub fn parse_catalog_profile(text: &str, path: &Path) -> Result<Profile, CoreError> {
    let profile = parse_profile(text, path)?;
    check_name(path, profile.name.as_str())?;
    Ok(profile)
}

/// Reads one application file.
///
/// # Errors
///
/// Returns [`CoreError::Read`] when the file cannot be read, and otherwise what
/// [`parse_application`] returns.
pub fn read_application(path: &Path) -> Result<Application, CoreError> {
    let text = fs::read_to_string(path).map_err(|source| read_error(path, source))?;
    parse_application(&text, path)
}

/// Reads one setting file.
///
/// # Errors
///
/// Returns [`CoreError::Read`] when the file cannot be read, and otherwise what
/// [`parse_setting`] returns.
pub fn read_setting(path: &Path) -> Result<Setting, CoreError> {
    let text = fs::read_to_string(path).map_err(|source| read_error(path, source))?;
    parse_setting(&text, path)
}

/// Reads one profile file, from anywhere: a catalog, a user folder, or beside the
/// executable. The file name is not required to match the declared name.
///
/// # Errors
///
/// Returns [`CoreError::Read`] when the file cannot be read, and otherwise what
/// [`parse_profile`] returns.
pub fn read_profile(path: &Path) -> Result<Profile, CoreError> {
    let text = fs::read_to_string(path).map_err(|source| read_error(path, source))?;
    parse_profile(&text, path)
}

/// Reads one profile file that belongs to a catalog, where the file name must be the
/// profile name.
///
/// # Errors
///
/// Returns [`CoreError::Read`] when the file cannot be read, and otherwise what
/// [`parse_catalog_profile`] returns.
pub fn read_catalog_profile(path: &Path) -> Result<Profile, CoreError> {
    let text = fs::read_to_string(path).map_err(|source| read_error(path, source))?;
    parse_catalog_profile(&text, path)
}

/// The `.toml` files of one directory, sorted. A directory that does not exist holds none:
/// a user overlay may carry only applications, or only profiles.
fn toml_files(dir: &Path) -> Result<Vec<PathBuf>, CoreError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(read_error(dir, source)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| read_error(dir, source))?;
        let path = entry.path();
        let is_catalog_file = path
            .extension()
            .is_some_and(|extension| extension == FILE_EXTENSION);
        if is_catalog_file && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// Reads `apps/*.toml`, `profiles/*.toml` and `settings/*.toml` under `root`.
///
/// # Errors
///
/// Returns the first [`CoreError`] met: a file that cannot be read or parsed is named, not
/// skipped.
pub fn read_directory(root: &Path) -> Result<DirectoryContents, CoreError> {
    let mut contents = DirectoryContents::default();
    for path in toml_files(&root.join(APPLICATIONS_DIR))? {
        contents.applications.push(read_application(&path)?);
    }
    for path in toml_files(&root.join(PROFILES_DIR))? {
        contents.profiles.push(read_catalog_profile(&path)?);
    }
    for path in toml_files(&root.join(SETTINGS_DIR))? {
        contents.settings.push(read_setting(&path)?);
    }
    Ok(contents)
}

/// Builds a catalog from a directory, refusing two applications of one identifier.
///
/// # Errors
///
/// Returns a [`CoreError`] when a file cannot be read or parsed, or
/// [`CoreError::DuplicateApplication`] when two files declare one application.
pub fn read_catalog(root: &Path, revision: impl Into<String>) -> Result<Catalog, CoreError> {
    let contents = read_directory(root)?;
    let mut catalog = Catalog::new(revision);
    for application in contents.applications {
        catalog.insert_application(application)?;
    }
    for profile in contents.profiles {
        catalog.insert_profile(profile);
    }
    for setting in contents.settings {
        catalog.insert_setting(setting);
    }
    Ok(catalog)
}

/// Loads a user directory on top of `catalog`: an application, a profile or a setting of an
/// identifier the catalog already has replaces it.
///
/// # Errors
///
/// Returns a [`CoreError`] when a file cannot be read or parsed. Nothing is applied in
/// that case, so a broken overlay never leaves the catalog half changed.
pub fn apply_overlay(catalog: &mut Catalog, root: &Path) -> Result<OverlayOutcome, CoreError> {
    let contents = read_directory(root)?;
    let mut outcome = OverlayOutcome::default();
    for application in contents.applications {
        let id = application.id.clone();
        if catalog.overlay_application(application).is_some() {
            outcome.replaced.push(id);
        } else {
            outcome.added.push(id);
        }
    }
    for profile in contents.profiles {
        catalog.insert_profile(profile);
        outcome.profiles += 1;
    }
    for setting in contents.settings {
        catalog.insert_setting(setting);
        outcome.settings += 1;
    }
    Ok(outcome)
}

/// Serialises an application to TOML, without the file header.
///
/// # Errors
///
/// Returns [`CatalogWriteError::Serialize`] when the serialiser refuses the value.
pub fn application_to_toml(application: &Application) -> Result<String, CatalogWriteError> {
    toml::to_string_pretty(application).map_err(|source| CatalogWriteError::Serialize {
        name: application.id.to_string(),
        source,
    })
}

/// Serialises a profile to TOML, without the file header.
///
/// # Errors
///
/// Returns [`CatalogWriteError::Serialize`] when the serialiser refuses the value.
pub fn profile_to_toml(profile: &Profile) -> Result<String, CatalogWriteError> {
    toml::to_string_pretty(profile).map_err(|source| CatalogWriteError::Serialize {
        name: profile.name.to_string(),
        source,
    })
}

fn write_entry(dir: &Path, name: &str, body: &str) -> Result<PathBuf, CatalogWriteError> {
    let path = dir.join(format!("{name}.{FILE_EXTENSION}"));
    let write_error = |source| CatalogWriteError::Write {
        path: path.clone(),
        source,
    };
    fs::create_dir_all(dir).map_err(write_error)?;
    fs::write(&path, format!("{FILE_HEADER}{body}")).map_err(write_error)?;
    Ok(path)
}

/// Writes `apps/<id>.toml` under `root`, replacing a file of that name.
///
/// # Errors
///
/// Returns a [`CatalogWriteError`] when the entry cannot be serialised or written.
pub fn write_application(
    root: &Path,
    application: &Application,
) -> Result<PathBuf, CatalogWriteError> {
    let body = application_to_toml(application)?;
    write_entry(&root.join(APPLICATIONS_DIR), application.id.as_str(), &body)
}

/// Writes `profiles/<name>.toml` under `root`, replacing a file of that name.
///
/// # Errors
///
/// Returns a [`CatalogWriteError`] when the entry cannot be serialised or written.
pub fn write_profile(root: &Path, profile: &Profile) -> Result<PathBuf, CatalogWriteError> {
    let body = profile_to_toml(profile)?;
    write_entry(&root.join(PROFILES_DIR), profile.name.as_str(), &body)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use jiff::civil::Date;

    use super::{
        apply_overlay, parse_application, parse_profile, parse_setting, read_application,
        read_catalog, read_directory, read_profile, write_application, write_profile,
    };
    use crate::app::{
        Application, Dependency, DependencyKind, Environment, EnvironmentRestriction,
    };
    use crate::catalog::Catalog;
    use crate::detection::{
        DetectionRule, FileCandidate, HiveScope, PathRoot, RegistryPath, RegistryView,
    };
    use crate::error::{CoreError, ProfileList};
    use crate::ids::{AppId, Category, Priority, ProfileName};
    use crate::install::{InstallSpec, InstallerFamily};
    use crate::profile::{Profile, ProfileEntry};
    use crate::setting::{RegistryValue, SettingId};
    use crate::source::{DirectSource, Sha256Digest, SourceKind, SourceSpec, UrlResolver};
    use crate::version::Version;

    fn full_application() -> Application {
        Application {
            format: None,
            id: AppId::new("everything").unwrap(),
            name: "Everything".to_owned(),
            category: Category::new("utility").unwrap(),
            description: "Every field is populated.".to_owned(),
            homepage: Some("https://example.invalid/".to_owned()),
            sources: vec![
                SourceSpec::Winget {
                    id: "Example.Everything".to_owned(),
                },
                SourceSpec::Chocolatey {
                    package: "everything".to_owned(),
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
            priority: Priority::new(7).unwrap(),
            default_required: true,
            tags: vec!["one".to_owned(), "two".to_owned()],
            dependencies: vec![Dependency {
                app_id: AppId::new("git").unwrap(),
                kind: DependencyKind::Recommended,
                min_version: None,
                reason: "source control".to_owned(),
            }],
            environment_restrictions: vec![
                EnvironmentRestriction::ExcludedIn {
                    environment: Environment::VMware,
                },
                EnvironmentRestriction::OnlyIn {
                    environment: Environment::WindowsSandbox,
                },
            ],
            known_issues: vec!["Crashes on exit.".to_owned()],
            maintainer_notes: vec!["Checked by hand.".to_owned()],
            preferred_update_source: Some(SourceKind::Chocolatey),
            last_verified: Some(Date::constant(2026, 9, 7)),
            verified: true,
        }
    }

    fn variant(id: &str, priority: u16) -> Application {
        let mut application = full_application();
        application.id = AppId::new(id).unwrap();
        application.priority = Priority::new(priority).unwrap();
        application
    }

    #[test]
    fn an_application_with_every_field_survives_a_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let original = full_application();
        let path = write_application(directory.path(), &original).unwrap();
        assert_eq!(path, directory.path().join("apps").join("everything.toml"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# Copyright 2026 Julien Bombled"));
        assert_eq!(read_application(&path).unwrap(), original);
    }

    #[test]
    fn a_written_min_version_is_refused_when_it_is_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let mut original = full_application();
        original.dependencies[0].min_version = Some(Version::parse("2.43.0"));
        let path = write_application(directory.path(), &original).unwrap();
        let error = read_application(&path).unwrap_err();
        let CoreError::MinVersionNotSupported {
            path: reported,
            app_id,
        } = error
        else {
            panic!("expected a refused minimum version, got {error:?}");
        };
        assert_eq!(reported, path);
        assert_eq!(app_id.as_str(), "git");
    }

    #[test]
    fn a_profile_naming_one_thing_twice_in_a_list_is_refused_naming_the_list_and_the_name() {
        let application = "[[applications]]\napp_id = \"vlc\"\n";
        let setting = "[[settings]]\nsetting_id = \"show-file-extensions\"\n";
        let cases = [
            (
                format!("name = \"x\"\n{application}{application}selected = false\n"),
                ProfileList::Application,
                "vlc",
            ),
            (
                format!("name = \"x\"\n{setting}{setting}"),
                ProfileList::Setting,
                "show-file-extensions",
            ),
            (
                "name = \"x\"\ninherits = [\"base\", \"other\", \"base\"]\n".to_owned(),
                ProfileList::Parent,
                "base",
            ),
        ];
        for (text, expected_list, expected_name) in cases {
            let error = parse_profile(&text, Path::new("profile.toml")).unwrap_err();
            let CoreError::NamedTwice { path, list, name } = error else {
                panic!("expected a repeated name, got {error:?}");
            };
            assert_eq!(path, Path::new("profile.toml"));
            assert_eq!((list, name.as_str()), (expected_list, expected_name));
        }
    }

    #[test]
    fn a_file_detection_with_several_candidates_survives_a_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let mut original = full_application();
        original.detection = DetectionRule::File {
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
        };
        let path = write_application(directory.path(), &original).unwrap();
        assert_eq!(read_application(&path).unwrap(), original);
    }

    #[test]
    fn a_registry_detection_over_both_install_scopes_survives_a_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let mut original = full_application();
        original.detection = DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::MachineAndUser,
                path: "SOFTWARE\\Example".to_owned(),
                view: RegistryView::Both,
            },
            version_key: Some("Version".to_owned()),
        };
        let path = write_application(directory.path(), &original).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("hive = \"machine_and_user\""));
        assert_eq!(read_application(&path).unwrap(), original);
    }

    #[test]
    fn a_profile_survives_a_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let original = Profile {
            format: None,
            name: ProfileName::new("office").unwrap(),
            description: "Everyday work".to_owned(),
            inherits: vec![ProfileName::new("base").unwrap()],
            applications: vec![
                ProfileEntry {
                    app_id: AppId::new("vlc").unwrap(),
                    selected: false,
                    priority: Some(Priority::new(3).unwrap()),
                },
                ProfileEntry {
                    app_id: AppId::new("git").unwrap(),
                    selected: true,
                    priority: None,
                },
            ],
            settings: Vec::new(),
        };
        let path = write_profile(directory.path(), &original).unwrap();
        assert_eq!(read_profile(&path).unwrap(), original);
    }

    #[test]
    fn a_file_that_does_not_parse_is_named_in_the_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("apps").join("broken.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "id = \"broken\"\nname = ").unwrap();
        match read_application(&path).unwrap_err() {
            CoreError::Parse { path: reported, .. } => assert_eq!(reported, path),
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn a_missing_file_is_a_read_error_with_its_path() {
        let path = Path::new("nowhere").join("missing.toml");
        match read_application(&path).unwrap_err() {
            CoreError::Read { path: reported, .. } => assert_eq!(reported, path),
            other => panic!("expected a read error, got {other:?}"),
        }
    }

    #[test]
    fn a_file_named_after_something_else_is_refused() {
        let text = super::application_to_toml(&full_application()).unwrap();
        let error = parse_application(&text, Path::new("apps/other.toml")).unwrap_err();
        assert!(matches!(error, CoreError::Parse { .. }));
    }

    #[test]
    fn a_directory_loads_applications_and_profiles() {
        let directory = tempfile::tempdir().unwrap();
        write_application(directory.path(), &variant("alpha", 10)).unwrap();
        write_application(directory.path(), &variant("beta", 20)).unwrap();
        write_profile(
            directory.path(),
            &Profile {
                format: None,
                name: ProfileName::new("base").unwrap(),
                description: String::new(),
                inherits: Vec::new(),
                applications: Vec::new(),
                settings: Vec::new(),
            },
        )
        .unwrap();
        let contents = read_directory(directory.path()).unwrap();
        assert_eq!(contents.applications.len(), 2);
        assert_eq!(contents.profiles.len(), 1);
        let catalog = read_catalog(directory.path(), "test").unwrap();
        assert_eq!(catalog.len(), 2);
    }

    const SETTING_TEXT: &str = r#"
id = "example-setting"
name = "Example"
description = "An example setting."
hive = "HKCU"
key_path = 'Software\Example'
value_name = "Flag"

[wanted]
kind = "dword"
value = 1
"#;

    #[test]
    fn a_setting_naming_a_machine_wide_hive_is_refused_naming_the_problem() {
        let text = SETTING_TEXT.replace("hive = \"HKCU\"", "hive = \"HKLM\"");
        let error = parse_setting(&text, Path::new("settings/example-setting.toml")).unwrap_err();
        let CoreError::Parse { path, source } = &error else {
            panic!("expected a parse error, got {error:?}");
        };
        assert!(path.ends_with("example-setting.toml"));
        let message = source.to_string();
        assert!(
            message.contains("unknown variant `HKLM`") && message.contains("HKCU"),
            "the refusal does not name the problem: {message}"
        );
    }

    #[test]
    fn a_setting_declaring_a_later_format_is_refused_and_one_with_no_number_is_format_one() {
        let later = format!("format = 2\n{SETTING_TEXT}");
        let error = parse_setting(&later, Path::new("settings/example-setting.toml")).unwrap_err();
        assert!(
            matches!(
                error,
                CoreError::Format {
                    found: 2,
                    newest: 1,
                    ..
                }
            ),
            "{error:?}"
        );
        let current = format!("format = 1\n{SETTING_TEXT}");
        let stamped = parse_setting(&current, Path::new("settings/example-setting.toml")).unwrap();
        assert_eq!(stamped.format, Some(1));
        let unnumbered =
            parse_setting(SETTING_TEXT, Path::new("settings/example-setting.toml")).unwrap();
        assert_eq!(unnumbered.format, None);
    }

    #[test]
    fn a_setting_file_not_named_after_its_id_is_refused() {
        let error =
            parse_setting(SETTING_TEXT, Path::new("settings/another-name.toml")).unwrap_err();
        assert!(matches!(error, CoreError::Parse { .. }));
    }

    #[test]
    fn a_directory_of_settings_is_read_and_an_overlay_replaces_by_identifier() {
        let shipped = tempfile::tempdir().unwrap();
        let settings = shipped.path().join("settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(settings.join("example-setting.toml"), SETTING_TEXT).unwrap();
        let mut catalog = read_catalog(shipped.path(), "test").unwrap();
        let id = SettingId::new("example-setting").unwrap();
        assert_eq!(
            catalog.setting(&id).unwrap().wanted,
            RegistryValue::Dword { value: 1 }
        );

        let user = tempfile::tempdir().unwrap();
        let user_settings = user.path().join("settings");
        std::fs::create_dir_all(&user_settings).unwrap();
        let replacement = SETTING_TEXT.replace("value = 1", "value = 7");
        std::fs::write(user_settings.join("example-setting.toml"), replacement).unwrap();
        let outcome = apply_overlay(&mut catalog, user.path()).unwrap();
        assert_eq!(outcome.settings, 1);
        assert_eq!(catalog.settings().count(), 1);
        assert_eq!(
            catalog.setting(&id).unwrap().wanted,
            RegistryValue::Dword { value: 7 }
        );
    }

    #[test]
    fn a_directory_with_no_subdirectories_is_empty_not_an_error() {
        let directory = tempfile::tempdir().unwrap();
        assert!(
            read_directory(directory.path())
                .unwrap()
                .applications
                .is_empty()
        );
    }

    #[test]
    fn an_overlay_replaces_a_shipped_application_and_adds_a_new_one() {
        let shipped = tempfile::tempdir().unwrap();
        write_application(shipped.path(), &variant("alpha", 10)).unwrap();
        let mut catalog = read_catalog(shipped.path(), "test").unwrap();

        let user = tempfile::tempdir().unwrap();
        write_application(user.path(), &variant("alpha", 99)).unwrap();
        write_application(user.path(), &variant("gamma", 5)).unwrap();
        let outcome = apply_overlay(&mut catalog, user.path()).unwrap();

        assert_eq!(outcome.replaced, vec![AppId::new("alpha").unwrap()]);
        assert_eq!(outcome.added, vec![AppId::new("gamma").unwrap()]);
        assert_eq!(catalog.len(), 2);
        let alpha = catalog.application(&AppId::new("alpha").unwrap()).unwrap();
        assert_eq!(alpha.priority.get(), 99);
    }

    #[test]
    fn a_broken_overlay_changes_nothing() {
        let shipped = tempfile::tempdir().unwrap();
        write_application(shipped.path(), &variant("alpha", 10)).unwrap();
        let mut catalog: Catalog = read_catalog(shipped.path(), "test").unwrap();

        let user = tempfile::tempdir().unwrap();
        write_application(user.path(), &variant("alpha", 99)).unwrap();
        std::fs::write(user.path().join("apps").join("zzz.toml"), "not toml [").unwrap();
        assert!(apply_overlay(&mut catalog, user.path()).is_err());
        let alpha = catalog.application(&AppId::new("alpha").unwrap()).unwrap();
        assert_eq!(alpha.priority.get(), 10);
    }

    #[test]
    fn two_shipped_files_declaring_one_application_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        write_application(directory.path(), &variant("alpha", 10)).unwrap();
        let apps = directory.path().join("apps");
        std::fs::copy(apps.join("alpha.toml"), apps.join("alpha-copy.toml")).unwrap();
        assert!(read_catalog(directory.path(), "test").is_err());
    }
}
