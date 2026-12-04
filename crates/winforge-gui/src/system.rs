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

//! The two things only the shell can do: open a file with its associated program, and start
//! this program again asking for administrator permission.
//!
//! Neither is exercised by a test: one opens a window of another program, the other raises a
//! permission prompt. They are the whole of this module so that nothing else in the crate
//! needs to know about the shell.

use std::path::Path;

use crate::machine::ShellFailure;

/// The command-line option that names a profile to open on, as the executable's own
/// `profile.toml` is.
pub const PROFILE_OPTION: &str = "--profile";

/// Opens `path` with the program the computer associates with it, or opens the folder.
///
/// # Errors
///
/// Returns why the shell refused or no program is associated.
#[cfg(windows)]
pub fn open_path(path: &Path) -> Result<(), ShellFailure> {
    use winsafe::{SHELLEXECUTEINFO, ShellExecuteEx, co};

    let file = path.to_string_lossy();
    ShellExecuteEx(&SHELLEXECUTEINFO {
        verb: Some("open"),
        file: &file,
        show: co::SW::SHOWNORMAL,
        ..Default::default()
    })
    .map_err(|error| ShellFailure::Refused {
        detail: error.to_string(),
    })
}

/// Opens `path`. Only Windows has a shell this program drives.
///
/// # Errors
///
/// Always fails: there is nothing to open it with.
#[cfg(not(windows))]
pub fn open_path(_path: &Path) -> Result<(), ShellFailure> {
    Err(ShellFailure::NotWindows)
}

/// Starts this executable again through `runas`, which makes Windows raise its one
/// administrator prompt, and hands it `profile` as the selection to open on.
///
/// # Errors
///
/// Returns why the executable cannot be found, or why the prompt was declined or could not
/// be shown.
#[cfg(windows)]
pub fn relaunch_elevated(profile: &Path) -> Result<(), ShellFailure> {
    use winsafe::{SHELLEXECUTEINFO, ShellExecuteEx, co};

    let executable = std::env::current_exe().map_err(|error| ShellFailure::ExecutableUnknown {
        detail: error.to_string(),
    })?;
    let executable = executable.to_string_lossy();
    let parameters = format!("{PROFILE_OPTION} \"{}\"", profile.display());
    ShellExecuteEx(&SHELLEXECUTEINFO {
        verb: Some("runas"),
        file: &executable,
        parameters: Some(&parameters),
        show: co::SW::SHOWNORMAL,
        ..Default::default()
    })
    .map_err(|error| ShellFailure::Refused {
        detail: error.to_string(),
    })
}

/// Starts this executable again with administrator permission. Only Windows has such a
/// prompt.
///
/// # Errors
///
/// Always fails.
#[cfg(not(windows))]
pub fn relaunch_elevated(_profile: &Path) -> Result<(), ShellFailure> {
    Err(ShellFailure::NotWindows)
}
