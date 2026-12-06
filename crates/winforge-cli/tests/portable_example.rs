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

//! The portable profile beside the executable, pinned by the repository's own example.
//!
//! The `examples/` directory stands for the folder that holds `winforge.exe`. It holds one
//! file, the example profile, and this test names it nowhere: `locate` must return it, and
//! `read_profile` must parse what `locate` returned. The example is already checked against
//! the shipped catalog by `winforge-core`, so it cannot rot into a non-profile unnoticed,
//! and renaming the file name `locate` looks for makes the lookup return nothing.

use std::fs;
use std::path::PathBuf;

use winforge_cli::portable::locate;
use winforge_core::catalog::toml_io::read_profile;

/// The repository's `examples/` directory, two levels above this crate.
fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|crates| crates.parent())
        .expect("the crate sits two levels below the repository root")
        .join("examples")
}

#[test]
fn the_example_profile_is_the_one_located_beside_the_executable() {
    let directory = examples_dir();
    let committed: Vec<PathBuf> = fs::read_dir(&directory)
        .expect("the examples directory exists")
        .map(|entry| entry.expect("a readable entry").path())
        .collect();
    assert_eq!(committed.len(), 1, "examples holds exactly one file");

    let located = locate(Some(&directory));
    assert_eq!(located, Some(committed[0].clone()));
    read_profile(&located.expect("located above")).expect("the located file is a profile");
}
