//! The layout of the profiles the window saves, recorded by a committed tree.
//!
//! The window saves a chosen selection as one folder per profile, named after the profile,
//! with a fixed file name inside, and reads them back by walking the directory. That nesting
//! is part of the on-disk format. It is recorded here by a tree under
//! `tests/fixtures/user-profiles` and not by a literal in Rust: this test names neither the
//! file nor the folders. It finds them in the committed tree, so renaming the file name the
//! reader looks for makes the profiles vanish and the test fail.
//!
//! The window's file name is also asserted in code, at `tests/interface.rs`. What this
//! fixture adds is the same name pinned from outside the code, which is what the v1.0 exit
//! condition asks for.
//!
//! The order the reader returns is asserted, but it is recorded and not pinned: deleting the
//! sort in `user_profiles` leaves this test green on this platform, because the directory
//! enumeration already yields the same order.
//!
//! A profile the program writes carries no license header, because `profile_to_toml` emits
//! none and both writers write its output raw. The standard header sits at the end of each
//! fixture file.

use std::fs;
use std::path::{Path, PathBuf};

use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_engine::profile_store::ProfileStore;
use winforge_gui::model::user_profiles;

const FIXTURE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/user-profiles");

/// The committed profile folders, in path order, and the profile file inside each.
fn committed_profile_files() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(Path::new(FIXTURE_ROOT))
        .expect("the fixture root exists")
        .map(|entry| entry.expect("a readable entry").path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .map(|folder| {
            let mut files: Vec<PathBuf> = fs::read_dir(&folder)
                .expect("a readable folder")
                .map(|entry| entry.expect("a readable entry").path())
                .filter(|path| path.is_file())
                .collect();
            assert_eq!(files.len(), 1, "one profile file per fixture folder");
            files.remove(0)
        })
        .collect()
}

#[test]
fn saved_profiles_are_found_one_folder_each() {
    let files = committed_profile_files();
    assert!(files.len() >= 2, "the fixture holds at least two profiles");
    let mut declared: Vec<String> = Vec::new();
    for file in &files {
        let name = read_profile(file)
            .expect("the committed profile reads")
            .name
            .to_string();
        let folder = file
            .parent()
            .and_then(Path::file_name)
            .expect("a folder name");
        assert_eq!(
            folder.to_string_lossy(),
            name,
            "a saved profile's folder is named after the profile declared inside it"
        );
        declared.push(name);
    }

    // A saved profile is only used when every application it ticks is in the catalog, so the
    // shipped catalog is the one these fixtures are read against.
    let catalog = shipped_catalog().expect("the shipped catalog parses");
    let found = user_profiles(&catalog, &ProfileStore::new(FIXTURE_ROOT));

    let found_names: Vec<String> = found.iter().map(|choice| choice.name.to_string()).collect();
    assert_eq!(
        found_names, declared,
        "every folder yields its profile; the order is recorded here, not pinned"
    );
}
