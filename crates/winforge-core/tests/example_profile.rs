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

//! The example profile that ships with the repository.
//!
//! `examples/profile.toml` is the artifact the product is sold on: the file somebody puts
//! next to the executable before handing the folder on. An example naming an application
//! the catalog does not have would be worse than no example, because the first thing a
//! new user did would fail. So it is checked like code.

use std::path::{Path, PathBuf};

use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::toml_io::read_profile;

fn example_path() -> PathBuf {
    // From crates/winforge-core up to the repository root.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("profile.toml")
}

#[test]
fn the_example_profile_names_only_applications_the_catalog_has() {
    let path = example_path();
    let profile = match read_profile(&path) {
        Ok(profile) => profile,
        Err(error) => panic!("{} does not load: {error}", path.display()),
    };
    let catalog = shipped_catalog().expect("the shipped catalog loads");

    let unknown: Vec<String> = profile
        .applications
        .iter()
        .filter(|entry| catalog.application(&entry.app_id).is_none())
        .map(|entry| entry.app_id.to_string())
        .collect();

    assert!(
        unknown.is_empty(),
        "examples/profile.toml names {} application(s) the catalog does not have: {}",
        unknown.len(),
        unknown.join(", ")
    );
    assert!(
        !profile.applications.is_empty(),
        "an example profile that selects nothing teaches nothing"
    );
}

#[test]
fn the_example_profile_shows_both_a_ticked_and_an_unticked_entry() {
    let profile = read_profile(&example_path()).expect("the example profile loads");
    assert!(
        profile.applications.iter().any(|entry| entry.selected),
        "the example must show what a selected entry looks like"
    );
    assert!(
        profile.applications.iter().any(|entry| !entry.selected),
        "the example must show that an entry can be listed without being selected"
    );
}

#[test]
fn the_example_profile_is_installable_in_order() {
    let profile = read_profile(&example_path()).expect("the example profile loads");
    let catalog = shipped_catalog().expect("the shipped catalog loads");

    let selected: Vec<_> = profile
        .applications
        .iter()
        .filter(|entry| entry.selected)
        .map(|entry| entry.app_id.clone())
        .collect();

    let order = catalog
        .installation_order(&selected)
        .expect("the example selection has an installation order");
    assert!(
        order.len() >= selected.len(),
        "an order must cover every selected application and any dependency it pulls in"
    );
}
