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

//! A profile that names an application the catalog does not have is refused when it is read.
//!
//! Such an id has no row on the Applications page, so the person could not untick it, and
//! every plan built from the selection would fail. The same rule applies to the profile
//! beside the executable and to the ones the person saved.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::error::CoreCause;
use winforge_core::ids::AppId;
use winforge_engine::profile_store::ProfileStore;
use winforge_gui::launch::{Banner, Launch};
use winforge_gui::model::{PROFILE_FILE, ProfileProblem, user_profiles};

/// Writes a profile named `name` ticking `ids` into `folder`, and returns its path.
fn write_profile(folder: &Path, name: &str, ids: &[&str]) -> PathBuf {
    fs::create_dir_all(folder).expect("the folder is created");
    let mut text = format!(
        "name = \"{name}\"
description = \"A test profile\"
"
    );
    for id in ids {
        write!(
            text,
            "
[[applications]]
app_id = \"{id}\"
selected = true
"
        )
        .expect("writing to a string cannot fail");
    }
    let path = folder.join(PROFILE_FILE);
    fs::write(&path, text).expect("the profile is written");
    path
}

#[test]
fn a_portable_profile_naming_an_unknown_application_is_rejected() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_profile(directory.path(), "portable", &["vlc", "no-such-app"]);

    match Launch::read(Some(directory.path()), None, &catalog) {
        Launch::Rejected(Banner::ProfileRejected { problem, .. }) => {
            let expected = ProfileProblem::Unresolvable(CoreCause::UnknownApplication {
                app_id: AppId::new("no-such-app").expect("a valid id"),
            });
            assert_eq!(problem, expected);
        }
        other => panic!("the profile should be rejected, got {other:?}"),
    }
}

#[test]
fn a_saved_profile_naming_an_unknown_application_is_never_offered_as_usable() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_profile(&directory.path().join("good"), "good", &["vlc"]);
    write_profile(&directory.path().join("bad"), "bad", &["no-such-app"]);

    let found = user_profiles(&catalog, &ProfileStore::new(directory.path()));
    let usable: Vec<String> = found
        .iter()
        .filter(|choice| choice.problem.is_none())
        .map(|choice| choice.name.to_string())
        .collect();
    assert_eq!(usable, vec!["good".to_owned()]);
    // It is still listed, with its reason, so that it can be seen and deleted.
    let bad = found
        .iter()
        .find(|choice| choice.name.as_str() == "bad")
        .expect("the unusable profile is listed");
    assert_eq!(
        bad.problem,
        Some(ProfileProblem::Unresolvable(
            CoreCause::UnknownApplication {
                app_id: AppId::new("no-such-app").expect("a valid id"),
            }
        ))
    );
}

#[test]
fn a_portable_profile_of_known_applications_still_loads() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_profile(directory.path(), "portable", &["vlc", "git"]);

    match Launch::read(Some(directory.path()), None, &catalog) {
        Launch::Portable(choice) => {
            let ids: Vec<String> = choice.selection.iter().map(ToString::to_string).collect();
            assert!(ids.contains(&"vlc".to_owned()) && ids.contains(&"git".to_owned()));
        }
        other => panic!("the profile should load, got {other:?}"),
    }
}

/// Writes a profile named `name` that ticks no application and names `settings`.
fn write_settings_only_profile(folder: &Path, name: &str, settings: &[&str]) -> PathBuf {
    fs::create_dir_all(folder).expect("the folder is created");
    let mut text = format!("name = \"{name}\"\n");
    for id in settings {
        write!(text, "\n[[settings]]\nsetting_id = \"{id}\"\n")
            .expect("writing to a string cannot fail");
    }
    let path = folder.join(PROFILE_FILE);
    fs::write(&path, text).expect("the profile is written");
    path
}

#[test]
fn a_portable_profile_naming_only_a_setting_loads_with_no_ticked_application() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_settings_only_profile(directory.path(), "explorer", &["show-file-extensions"]);

    match Launch::read(Some(directory.path()), None, &catalog) {
        Launch::Portable(choice) => assert!(choice.selection.is_empty()),
        other => panic!("a settings-only profile should load, got {other:?}"),
    }
}

#[test]
fn a_saved_profile_naming_only_a_setting_is_listed_without_a_problem() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_settings_only_profile(
        &directory.path().join("explorer"),
        "explorer",
        &["show-file-extensions"],
    );

    let found = user_profiles(&catalog, &ProfileStore::new(directory.path()));
    let explorer = found
        .iter()
        .find(|choice| choice.name.as_str() == "explorer")
        .expect("the profile is listed");
    assert_eq!(explorer.problem, None);
    assert!(explorer.selection.is_empty());
}

#[test]
fn a_portable_profile_naming_nothing_at_all_is_still_refused_as_empty() {
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let directory = TempDir::new().expect("a temporary folder");
    write_profile(directory.path(), "quiet", &[]);

    match Launch::read(Some(directory.path()), None, &catalog) {
        Launch::Rejected(Banner::ProfileRejected { problem, .. }) => {
            assert_eq!(problem, ProfileProblem::Empty);
        }
        other => panic!("the profile should be rejected, got {other:?}"),
    }
}
