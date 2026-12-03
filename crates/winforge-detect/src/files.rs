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

//! Detection by file: resolving known folders and looking for the candidates.
//!
//! Nothing here is Windows-specific, so it is tested on any host. Two seams are
//! deliberate:
//!
//! - [`RootResolver`] turns a [`PathRoot`] into a folder. The default,
//!   [`EnvironmentRoots`], reads the environment; a test or another front end supplies its
//!   own, so that no test depends on the machine it runs on.
//! - [`FileVersionReader`] reads the version of a file that was found. On Windows the
//!   default reads the file's `VS_VERSIONINFO` resource through `winsafe`; the reading is
//!   Windows-only, while the choice of which string to believe is a pure function tested on
//!   any host. [`NoFileVersion`] reads nothing and remains the seam tests plug in.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use winforge_core::Version;
use winforge_core::detection::{DetectionFailure, DetectionOutcome, FileCandidate, PathRoot};

use crate::error::DetectError;

const PROGRAM_FILES: &str = "ProgramFiles";
const PROGRAM_FILES_X86: &str = "ProgramFiles(x86)";
const PROGRAM_DATA: &str = "ProgramData";
const APP_DATA_ROAMING: &str = "APPDATA";
const APP_DATA_LOCAL: &str = "LOCALAPPDATA";
const SYSTEM_ROOT: &str = "SystemRoot";
const SYSTEM_DRIVE: &str = "SystemDrive";
const WILDCARD: char = '*';
const USER_PROFILE: &str = "USERPROFILE";
const SYSTEM_SUBFOLDER: &str = "System32";
const WINDOWS_SEPARATOR: char = '\\';

/// Turns a [`PathRoot`] into a folder on this computer.
pub trait RootResolver: Send + Sync {
    /// The folder `root` stands for.
    ///
    /// # Errors
    ///
    /// Returns [`DetectError::MissingEnvironment`] when the folder cannot be known.
    fn resolve(&self, root: PathRoot) -> Result<PathBuf, DetectError>;
}

impl<F> RootResolver for F
where
    F: Fn(PathRoot) -> Result<PathBuf, DetectError> + Send + Sync,
{
    fn resolve(&self, root: PathRoot) -> Result<PathBuf, DetectError> {
        self(root)
    }
}

type Lookup = dyn Fn(&str) -> Option<OsString> + Send + Sync;

/// Resolves known folders from environment variables, never from a drive letter.
pub struct EnvironmentRoots {
    lookup: Box<Lookup>,
}

impl EnvironmentRoots {
    /// Reads the real process environment.
    #[must_use]
    pub fn new() -> Self {
        Self::with_lookup(|name| std::env::var_os(name))
    }

    /// Reads variables through `lookup`, which lets a test supply its own environment.
    #[must_use]
    pub fn with_lookup(lookup: impl Fn(&str) -> Option<OsString> + Send + Sync + 'static) -> Self {
        Self {
            lookup: Box::new(lookup),
        }
    }

    fn variable(&self, name: &str) -> Result<PathBuf, DetectError> {
        match (self.lookup)(name) {
            Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
            _ => Err(DetectError::MissingEnvironment {
                name: name.to_owned(),
            }),
        }
    }
}

impl EnvironmentRoots {
    /// The root of the system drive: `%SystemDrive%` first, then the drive prefix of
    /// `%SystemRoot%` when that variable is missing or empty.
    fn system_drive(&self) -> Result<PathBuf, DetectError> {
        let source = self
            .variable(SYSTEM_DRIVE)
            .or_else(|_| self.variable(SYSTEM_ROOT))
            .ok();
        let text = source.as_deref().and_then(Path::to_str).unwrap_or_default();
        let mut letters = text.chars();
        match (letters.next(), letters.next()) {
            (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => {
                Ok(PathBuf::from(format!("{letter}:{WINDOWS_SEPARATOR}")))
            }
            _ => Err(DetectError::MissingEnvironment {
                name: SYSTEM_DRIVE.to_owned(),
            }),
        }
    }
}

impl Default for EnvironmentRoots {
    fn default() -> Self {
        Self::new()
    }
}

impl RootResolver for EnvironmentRoots {
    fn resolve(&self, root: PathRoot) -> Result<PathBuf, DetectError> {
        match root {
            PathRoot::ProgramFiles => self.variable(PROGRAM_FILES),
            PathRoot::ProgramFilesX86 => self.variable(PROGRAM_FILES_X86),
            PathRoot::ProgramData => self.variable(PROGRAM_DATA),
            PathRoot::AppDataRoaming => self.variable(APP_DATA_ROAMING),
            PathRoot::AppDataLocal => self.variable(APP_DATA_LOCAL),
            PathRoot::Windows => self.variable(SYSTEM_ROOT),
            PathRoot::System => Ok(self.variable(SYSTEM_ROOT)?.join(SYSTEM_SUBFOLDER)),
            PathRoot::UserProfile => self.variable(USER_PROFILE),
            PathRoot::SystemDrive => self.system_drive(),
        }
    }
}

/// Reads the version of a file that detection found.
pub trait FileVersionReader: Send + Sync {
    /// The version of `file`, when it can be read.
    fn read(&self, file: &Path) -> Option<Version>;
}

/// Reads no version. The seam tests use; the Windows inventory defaults to a real reader.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFileVersion;

impl FileVersionReader for NoFileVersion {
    fn read(&self, _file: &Path) -> Option<Version> {
        None
    }
}

/// Looks for each candidate; one that exists is enough.
#[must_use]
pub fn evaluate_candidates(
    candidates: &[FileCandidate],
    roots: &dyn RootResolver,
    versions: &dyn FileVersionReader,
) -> DetectionOutcome {
    if candidates.is_empty() {
        return DetectionOutcome::Failed {
            reason: DetectionFailure::NoCandidate,
        };
    }
    let mut first_failure: Option<DetectionFailure> = None;
    for candidate in candidates {
        match find_candidate(candidate, roots) {
            Ok(Some(path)) => {
                let version = if candidate.read_version {
                    versions.read(&path)
                } else {
                    None
                };
                return DetectionOutcome::Present { version };
            }
            Ok(None) => {}
            Err(reason) => {
                first_failure.get_or_insert(reason);
            }
        }
    }
    match first_failure {
        Some(reason) => DetectionOutcome::Failed { reason },
        None => DetectionOutcome::Absent,
    }
}

/// Looks for one candidate. `Ok(None)` means it is not there; `Err` means the candidate
/// could not be looked at, and carries why.
fn find_candidate(
    candidate: &FileCandidate,
    roots: &dyn RootResolver,
) -> Result<Option<PathBuf>, DetectionFailure> {
    let parts: Vec<&str> = candidate
        .path
        .split(WINDOWS_SEPARATOR)
        .filter(|part| !part.is_empty())
        .collect();
    let wildcards: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.contains(WILDCARD))
        .map(|(index, _)| index)
        .collect();
    let too_many = wildcards.len() > 1
        || wildcards
            .first()
            .is_some_and(|&index| parts[index].matches(WILDCARD).count() > 1);
    if too_many {
        return Err(DetectionFailure::TooManyWildcards {
            path: candidate.path.clone(),
        });
    }
    let escapes = parts.iter().any(|part| *part == ".." || part.contains(':'));
    if escapes {
        return Err(DetectionFailure::LeavesKnownFolder {
            path: candidate.path.clone(),
        });
    }
    let base = roots
        .resolve(candidate.root)
        .map_err(|error| DetectionFailure::from(&error))?;
    match wildcards.first() {
        None => {
            let path = parts.iter().fold(base, |path, part| path.join(part));
            match path.try_exists() {
                Ok(true) => Ok(Some(path)),
                Ok(false) => Ok(None),
                Err(error) => Err(DetectionFailure::PathUnreadable {
                    path: path.display().to_string(),
                    detail: error.to_string(),
                }),
            }
        }
        Some(&index) => {
            let directory = parts[..index]
                .iter()
                .fold(base, |path, part| path.join(part));
            Ok(find_under_wildcard(
                &directory,
                parts[index],
                &parts[index + 1..],
            ))
        }
    }
}

/// Reads `directory` once and returns the entry matching `pattern` under which `rest`
/// exists. A directory that is not there is a plain miss; one that exists but cannot be
/// read is logged and also a miss.
///
/// Several entries can match and coexist: Discord keeps old `app-x.y.z` folders beside the
/// current one. The one whose name holds the greatest [`Version`] wins, because the newest
/// folder is the install that runs and the version read from it is the one to report. The
/// comparison is on numeric parts, so `app-1.0.10` beats `app-1.0.9`, which the directory
/// order (by text) would get backwards.
fn find_under_wildcard(directory: &Path, pattern: &str, rest: &[&str]) -> Option<PathBuf> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) => {
            if error.kind() != ErrorKind::NotFound {
                log::warn!(
                    "cannot read {} to match {pattern}: {error}",
                    directory.display()
                );
            }
            return None;
        }
    };
    let mut best: Option<(Version, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !wildcard_matches(pattern, &name) {
            continue;
        }
        let path = rest.iter().fold(entry.path(), |path, part| path.join(part));
        if !(rest.is_empty() || path.try_exists().unwrap_or(false)) {
            continue;
        }
        let version = Version::parse(name);
        if best
            .as_ref()
            .is_none_or(|(greatest, _)| version > *greatest)
        {
            best = Some((version, path));
        }
    }
    best.map(|(_, path)| path)
}

/// Whether `name` fits `pattern`, which holds one `*` standing for any run of characters,
/// possibly between a prefix and a suffix (`app-*`). Case is ignored, as Windows does.
fn wildcard_matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let name = name.to_lowercase();
    match pattern.split_once(WILDCARD) {
        Some((prefix, suffix)) => {
            name.len() >= prefix.len() + suffix.len()
                && name.starts_with(prefix)
                && name.ends_with(suffix)
        }
        None => pattern == name,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn candidate(root: PathRoot, path: &str, read_version: bool) -> FileCandidate {
        FileCandidate {
            root,
            path: path.to_owned(),
            read_version,
        }
    }

    fn roots_in(dir: &TempDir) -> impl RootResolver + use<> {
        let base = dir.path().to_path_buf();
        move |_root: PathRoot| Ok(base.clone())
    }

    struct FixedVersion;

    impl FileVersionReader for FixedVersion {
        fn read(&self, _file: &Path) -> Option<Version> {
            Some(Version::parse("9.8.7"))
        }
    }

    #[test]
    fn an_existing_candidate_is_present_with_no_version_by_default() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("App")).unwrap();
        fs::write(dir.path().join("App").join("app.exe"), b"x").unwrap();
        let rule = [candidate(PathRoot::ProgramFiles, "App\\app.exe", true)];
        let outcome = evaluate_candidates(&rule, &roots_in(&dir), &NoFileVersion);
        assert_eq!(outcome, DetectionOutcome::Present { version: None });
    }

    #[test]
    fn the_version_reader_is_honoured_only_when_the_candidate_asks_for_it() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("app.exe"), b"x").unwrap();
        let wanted = [candidate(PathRoot::ProgramFiles, "app.exe", true)];
        let outcome = evaluate_candidates(&wanted, &roots_in(&dir), &FixedVersion);
        assert_eq!(outcome.version(), Some(&Version::parse("9.8.7")));
        let unwanted = [candidate(PathRoot::ProgramFiles, "app.exe", false)];
        let outcome = evaluate_candidates(&unwanted, &roots_in(&dir), &FixedVersion);
        assert_eq!(outcome, DetectionOutcome::Present { version: None });
    }

    #[test]
    fn any_one_candidate_is_enough() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("second.exe"), b"x").unwrap();
        let rule = [
            candidate(PathRoot::ProgramFiles, "first.exe", false),
            candidate(PathRoot::ProgramFilesX86, "second.exe", false),
        ];
        assert!(evaluate_candidates(&rule, &roots_in(&dir), &NoFileVersion).is_present());
    }

    #[test]
    fn nothing_found_is_absent() {
        let dir = TempDir::new().unwrap();
        let rule = [candidate(PathRoot::ProgramFiles, "missing.exe", false)];
        let outcome = evaluate_candidates(&rule, &roots_in(&dir), &NoFileVersion);
        assert_eq!(outcome, DetectionOutcome::Absent);
    }

    #[test]
    fn a_missing_variable_is_a_failure_that_names_it() {
        let roots = EnvironmentRoots::with_lookup(|_| None);
        let rule = [candidate(PathRoot::ProgramFilesX86, "a.exe", false)];
        let outcome = evaluate_candidates(&rule, &roots, &NoFileVersion);
        match outcome {
            DetectionOutcome::Failed {
                reason: DetectionFailure::MissingEnvironment { variable },
            } => assert_eq!(variable, "ProgramFiles(x86)"),
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[test]
    fn a_failed_candidate_does_not_hide_a_later_hit() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("b.exe"), b"x").unwrap();
        let base = dir.path().to_path_buf();
        let roots = move |root: PathRoot| match root {
            PathRoot::ProgramFiles => Err(DetectError::MissingEnvironment {
                name: "ProgramFiles".to_owned(),
            }),
            _ => Ok(base.clone()),
        };
        let rule = [
            candidate(PathRoot::ProgramFiles, "a.exe", false),
            candidate(PathRoot::ProgramData, "b.exe", false),
        ];
        assert!(evaluate_candidates(&rule, &roots, &NoFileVersion).is_present());
    }

    #[test]
    fn the_environment_resolver_maps_each_root_to_its_variable() {
        let roots = EnvironmentRoots::with_lookup(|name| Some(OsString::from(format!("<{name}>"))));
        let resolve = |root| roots.resolve(root).unwrap();
        assert_eq!(
            resolve(PathRoot::ProgramFiles),
            PathBuf::from("<ProgramFiles>")
        );
        assert_eq!(
            resolve(PathRoot::ProgramFilesX86),
            PathBuf::from("<ProgramFiles(x86)>")
        );
        assert_eq!(
            resolve(PathRoot::ProgramData),
            PathBuf::from("<ProgramData>")
        );
        assert_eq!(
            resolve(PathRoot::AppDataRoaming),
            PathBuf::from("<APPDATA>")
        );
        assert_eq!(
            resolve(PathRoot::AppDataLocal),
            PathBuf::from("<LOCALAPPDATA>")
        );
        assert_eq!(resolve(PathRoot::Windows), PathBuf::from("<SystemRoot>"));
        assert_eq!(
            resolve(PathRoot::System),
            PathBuf::from("<SystemRoot>").join("System32")
        );
        assert_eq!(
            resolve(PathRoot::UserProfile),
            PathBuf::from("<USERPROFILE>")
        );
    }

    #[test]
    fn an_empty_variable_counts_as_missing() {
        let roots = EnvironmentRoots::with_lookup(|_| Some(OsString::new()));
        assert!(matches!(
            roots.resolve(PathRoot::ProgramData),
            Err(DetectError::MissingEnvironment { .. })
        ));
    }

    #[test]
    fn a_path_that_climbs_out_of_its_folder_is_refused() {
        let dir = TempDir::new().unwrap();
        let rule = [candidate(PathRoot::ProgramFiles, "..\\outside.exe", false)];
        let outcome = evaluate_candidates(&rule, &roots_in(&dir), &NoFileVersion);
        assert!(matches!(outcome, DetectionOutcome::Failed { .. }));
    }

    #[test]
    fn a_rule_without_candidates_is_a_failure_not_absence() {
        let dir = TempDir::new().unwrap();
        let outcome = evaluate_candidates(&[], &roots_in(&dir), &NoFileVersion);
        assert!(matches!(outcome, DetectionOutcome::Failed { .. }));
    }

    fn make(dir: &TempDir, relative: &str) {
        let path = dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    fn outcome_for(dir: &TempDir, path: &str) -> DetectionOutcome {
        let rule = [candidate(PathRoot::ProgramFiles, path, false)];
        evaluate_candidates(&rule, &roots_in(dir), &NoFileVersion)
    }

    #[test]
    fn a_wildcard_with_a_prefix_matches_a_versioned_folder_and_not_a_sibling() {
        let dir = TempDir::new().unwrap();
        make(&dir, "Discord/app-1.0.9/Discord.exe");
        make(&dir, "Discord/other-2/Update.exe");
        assert!(outcome_for(&dir, "Discord\\app-*\\Discord.exe").is_present());
        assert_eq!(
            outcome_for(&dir, "Discord\\other-*\\Discord.exe"),
            DetectionOutcome::Absent
        );
        assert_eq!(
            outcome_for(&dir, "Discord\\zzz-*\\Discord.exe"),
            DetectionOutcome::Absent
        );
    }

    #[test]
    fn the_greatest_matching_folder_wins_on_its_numbers_not_its_text() {
        let dir = TempDir::new().unwrap();
        make(&dir, "Discord/app-1.0.9/Discord.exe");
        make(&dir, "Discord/app-1.0.10/Discord.exe");
        let chosen = find_under_wildcard(&dir.path().join("Discord"), "app-*", &["Discord.exe"]);
        let expected = dir
            .path()
            .join("Discord")
            .join("app-1.0.10")
            .join("Discord.exe");
        assert_eq!(chosen, Some(expected));
    }

    #[test]
    fn a_wildcard_with_text_on_both_sides_checks_prefix_and_suffix() {
        assert!(wildcard_matches("app-*-x64", "app-1.2-x64"));
        assert!(wildcard_matches("app-*-x64", "APP--x64"));
        assert!(!wildcard_matches("app-*-x64", "app-1.2-x86"));
        assert!(!wildcard_matches("ab*ba", "aba"));
        assert!(wildcard_matches("*", "anything"));
    }

    #[test]
    fn a_final_wildcard_matches_any_file() {
        let dir = TempDir::new().unwrap();
        make(&dir, "Tool/anything.bin");
        assert!(outcome_for(&dir, "Tool\\*").is_present());
        fs::create_dir_all(dir.path().join("Empty")).unwrap();
        assert_eq!(outcome_for(&dir, "Empty\\*"), DetectionOutcome::Absent);
    }

    #[test]
    fn a_wildcard_in_the_middle_resolves_the_rest_underneath() {
        let dir = TempDir::new().unwrap();
        make(&dir, "Vendor/1.2.3/bin/tool.exe");
        make(&dir, "Vendor/4.5.6/readme.txt");
        assert!(outcome_for(&dir, "Vendor\\*\\bin\\tool.exe").is_present());
        assert_eq!(
            outcome_for(&dir, "Vendor\\*\\bin\\missing.exe"),
            DetectionOutcome::Absent
        );
    }

    #[test]
    fn two_wildcards_are_a_failure_that_names_the_path() {
        let dir = TempDir::new().unwrap();
        for path in ["A\\*\\*\\x.exe", "A\\app-*-*\\x.exe"] {
            match outcome_for(&dir, path) {
                DetectionOutcome::Failed {
                    reason: DetectionFailure::TooManyWildcards { path: named },
                } => assert_eq!(named, path),
                other => panic!("expected a failure, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_missing_directory_under_a_wildcard_is_absent_not_failed() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            outcome_for(&dir, "Nowhere\\app-*\\x.exe"),
            DetectionOutcome::Absent
        );
    }

    #[test]
    fn the_system_drive_comes_from_its_variable() {
        let roots = EnvironmentRoots::with_lookup(|name| match name {
            "SystemDrive" => Some(OsString::from("D:")),
            "SystemRoot" => Some(OsString::from("C:\\Windows")),
            _ => None,
        });
        assert_eq!(
            roots.resolve(PathRoot::SystemDrive).unwrap(),
            PathBuf::from("D:\\\\")
        );
    }

    #[test]
    fn the_system_drive_falls_back_to_the_drive_of_the_system_root() {
        for empty in [None, Some(OsString::new())] {
            let roots = EnvironmentRoots::with_lookup(move |name| match name {
                "SystemDrive" => empty.clone(),
                "SystemRoot" => Some(OsString::from("E:\\Windows")),
                _ => None,
            });
            assert_eq!(
                roots.resolve(PathRoot::SystemDrive).unwrap(),
                PathBuf::from("E:\\\\")
            );
        }
    }

    #[test]
    fn the_system_drive_fails_naming_its_variable_when_nothing_is_known() {
        let roots = EnvironmentRoots::with_lookup(|_| None);
        match roots.resolve(PathRoot::SystemDrive) {
            Err(DetectError::MissingEnvironment { name }) => assert_eq!(name, "SystemDrive"),
            other => panic!("expected a missing variable, got {other:?}"),
        }
    }
}
