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

//! What only Windows itself can do: open a file with its associated program, start this
//! program again asking for administrator permission, and say in a message box that the
//! window cannot go on.
//!
//! None is exercised by a test: one opens a window of another program, one raises a permission
//! prompt, and one waits for a person to press OK. They are the whole of this module so that
//! nothing else in the crate needs to know about the shell.

use std::path::Path;

use winforge_core::plan::OperationKind;
use winforge_core::preferences::{WindowLanguage, WindowTheme};

use crate::machine::ShellFailure;

/// The command-line option that names a profile to open on, as the executable's own
/// `profile.toml` is.
pub const PROFILE_OPTION: &str = "--profile";

/// The command-line option that carries the digest of the plan the person approved, so that
/// the elevated copy starts the run by itself when the plan it builds is that one.
pub const START_OPTION: &str = "--start";

/// The command-line flag that says the plan the elevated copy builds is one of updates and not
/// of installations. It has no value, and it is acted on only together with the start option
/// and an elevated process: see [`crate::launch::update_requested`].
pub const UPDATE_OPTION: &str = "--update";

/// The command-line option that names the language to show.
pub const LANGUAGE_OPTION: &str = "--language";

/// The command-line option that names the theme to draw in.
pub const THEME_OPTION: &str = "--theme";

/// How the window that asks for elevation looks, which the copy it starts is told to take:
/// that copy does not read the preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The language on screen, when it is one the window has.
    pub language: Option<WindowLanguage>,
    /// The theme on screen.
    pub theme: WindowTheme,
}

/// The parameters the elevated copy is started with: the profile, quoted because its path
/// may hold spaces, the digest of the approved plan, for a plan of updates the flag that says
/// so, and the look to take. Without the flag the copy builds an installation plan, whose
/// digest is another one, so it starts nothing. The language and the theme come from closed
/// sets, so neither can add an argument.
#[must_use]
pub fn relaunch_parameters(
    profile: &Path,
    digest: &str,
    kind: OperationKind,
    look: Look,
) -> String {
    let update = match kind {
        OperationKind::Install => String::new(),
        OperationKind::Update => format!(" {UPDATE_OPTION}"),
    };
    let language = look
        .language
        .map(|language| format!(" {LANGUAGE_OPTION} {}", language.as_str()))
        .unwrap_or_default();
    format!(
        "{PROFILE_OPTION} \"{}\" {START_OPTION} {digest}{update}{language} {THEME_OPTION} {}",
        profile.display(),
        look.theme.as_str()
    )
}

/// Microsoft's official winget page, which has an "Install winget" section that points to App
/// Installer. The window opens it, and only opens it, when winget is missing. Verified on
/// 2026-12-08: it answered HTTP 200. Written here and nowhere else.
pub const WINGET_INSTALL_PAGE: &str = "https://learn.microsoft.com/windows/package-manager/winget/";

/// Says `text` in a message box of its own, for when the window cannot say it, and returns
/// once it is closed. The box has no parent: there may be no window to give it one.
#[cfg(windows)]
pub fn show_failure(text: &str) {
    use winsafe::{HWND, co, prelude::*};

    if let Err(error) = HWND::NULL.MessageBox(
        text,
        &crate::i18n::fl!("window-title"),
        co::MB::ICONERROR | co::MB::SETFOREGROUND,
    ) {
        log::error!("the message box could not be shown: {error}");
    }
}

/// Writes `text` where a terminal shows it. Only Windows has the message box.
#[cfg(not(windows))]
pub fn show_failure(text: &str) {
    eprintln!("{text}");
}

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

/// Opens `url` in the default browser.
///
/// # Errors
///
/// Returns why the shell refused or no browser is associated.
#[cfg(windows)]
pub fn open_url(url: &str) -> Result<(), ShellFailure> {
    use winsafe::{SHELLEXECUTEINFO, ShellExecuteEx, co};

    ShellExecuteEx(&SHELLEXECUTEINFO {
        verb: Some("open"),
        file: url,
        show: co::SW::SHOWNORMAL,
        ..Default::default()
    })
    .map_err(|error| ShellFailure::Refused {
        detail: error.to_string(),
    })
}

/// Opens `url`. Only Windows has a shell this program drives.
///
/// # Errors
///
/// Always fails: there is nothing to open it with.
#[cfg(not(windows))]
pub fn open_url(_url: &str) -> Result<(), ShellFailure> {
    Err(ShellFailure::NotWindows)
}

/// Starts this executable again through `runas`, which makes Windows raise its one
/// administrator prompt, and hands it `profile` as the selection to open on and `digest` as the
/// digest of the plan that was approved. For a plan of updates the copy is also told so, and it
/// is told the `look` to take.
///
/// # Errors
///
/// Returns why the executable cannot be found, or why the prompt was declined or could not
/// be shown.
#[cfg(windows)]
pub fn relaunch_elevated(
    profile: &Path,
    digest: &str,
    kind: OperationKind,
    look: Look,
) -> Result<(), ShellFailure> {
    use winsafe::{SHELLEXECUTEINFO, ShellExecuteEx, co};

    let executable = std::env::current_exe().map_err(|error| ShellFailure::ExecutableUnknown {
        detail: error.to_string(),
    })?;
    let executable = executable.to_string_lossy();
    let parameters = relaunch_parameters(profile, digest, kind, look);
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
pub fn relaunch_elevated(
    _profile: &Path,
    _digest: &str,
    _kind: OperationKind,
    _look: Look,
) -> Result<(), ShellFailure> {
    Err(ShellFailure::NotWindows)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use winforge_core::plan::OperationKind;
    use winforge_core::preferences::{WindowLanguage, WindowTheme};

    use super::{
        LANGUAGE_OPTION, Look, PROFILE_OPTION, START_OPTION, THEME_OPTION, UPDATE_OPTION,
        relaunch_parameters,
    };

    const FRENCH_LIGHT: Look = Look {
        language: Some(WindowLanguage::French),
        theme: WindowTheme::Light,
    };

    #[test]
    fn the_parameters_name_the_profile_and_the_digest() {
        let parameters = relaunch_parameters(
            Path::new("C:\\scratch\\selection.toml"),
            "abc123",
            OperationKind::Install,
            FRENCH_LIGHT,
        );
        assert_eq!(
            parameters,
            format!(
                "{PROFILE_OPTION} \"C:\\scratch\\selection.toml\" {START_OPTION} abc123 \
                 {LANGUAGE_OPTION} fr {THEME_OPTION} light"
            )
        );
    }

    #[test]
    fn a_path_with_spaces_stays_in_one_quoted_argument() {
        let parameters = relaunch_parameters(
            Path::new("C:\\Users\\Jane Doe\\a b.toml"),
            "ff",
            OperationKind::Install,
            Look {
                language: None,
                theme: WindowTheme::Dracula,
            },
        );
        assert!(parameters.starts_with("--profile \"C:\\Users\\Jane Doe\\a b.toml\" "));
        assert!(parameters.ends_with(" --start ff --theme dracula"));
    }

    #[test]
    fn relaunch_parameters_carry_update() {
        let profile = Path::new("C:\\scratch\\selection.toml");
        let update = relaunch_parameters(profile, "abc123", OperationKind::Update, FRENCH_LIGHT);
        assert_eq!(
            update,
            format!(
                "{PROFILE_OPTION} \"C:\\scratch\\selection.toml\" {START_OPTION} abc123 \
                 {UPDATE_OPTION} {LANGUAGE_OPTION} fr {THEME_OPTION} light"
            )
        );
        let install = relaunch_parameters(profile, "abc123", OperationKind::Install, FRENCH_LIGHT);
        assert!(
            !install.contains(UPDATE_OPTION),
            "an installation plan is not marked as one of updates"
        );
    }
}
