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

//! The `WinForge` window: choose applications, read the plan, watch it run, see what it left.
//!
//! The window is one `iced` application with its places in a list on the left. When a
//! `profile.toml` sits beside the executable it opens on the plan instead, which is the
//! gesture the product is sold on: receive a folder, double click, see what is about to be
//! installed, press one button.
//!
//! Everything the window does to the outside world goes through [`machine::Machine`], so the
//! whole interface can be driven in a test with a fake inventory and a fake installer.

pub mod app;
pub mod arguments;
pub mod close;
pub mod focus;
pub mod i18n;
pub mod launch;
pub mod machine;
pub mod model;
pub mod preferences;
pub mod room;
pub mod scroll;
pub mod system;
pub mod texts;
pub mod view;
pub mod view_afterwards;
pub mod view_applications;
pub mod view_plan;
pub mod view_preferences;
pub mod view_progress;
pub mod view_updates;
pub mod widgets;
pub mod worker;

use std::any::Any;
use std::ffi::OsString;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use iced::{Size, window};
use winforge_core::catalog::Catalog;
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_core::error::CoreError;
use winforge_core::preferences::{WindowLanguage, WindowTheme};
use winforge_engine::diagnostics;

use crate::app::{App, Config, Paths, Work};
use crate::arguments::value_of;
use crate::i18n::fl;
use crate::launch::update_requested;
use crate::machine::{Machine, SystemMachine};
use crate::preferences::Opening;
use crate::system::{LANGUAGE_OPTION, PROFILE_OPTION, START_OPTION, THEME_OPTION};

/// The front-end name the window's diagnostics files carry.
const LOG_FRONT: &str = "winforge-gui";

/// How large the window opens, in logical pixels. It is meant to fit a 1024x768 screen with a
/// 48 px taskbar, centred, the smallest still common on old PCs. Measured on such a virtual
/// machine, the previous 1100x760 window opened wider than the screen and its right side was
/// cut off; measured 2026-12-09 on that screen, the centred 1000x640 window is fully on screen above the taskbar.
pub const WINDOW_SIZE: Size = Size::new(1000.0, 640.0);
/// The smallest the window can be made.
pub const MIN_WINDOW_SIZE: Size = Size::new(760.0, 520.0);

/// The profile named by `--profile <file>` on the command line, if there is one.
///
/// A `--profile` that is the value of another option is that value, not the option.
#[must_use]
pub fn profile_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    value_of(arguments, PROFILE_OPTION).map(PathBuf::from)
}

/// The digest of the approved plan given by `--start <digest>` on the command line, if there
/// is one.
///
/// A `--start` that is the value of another option is that value, not the option.
#[must_use]
pub fn start_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<String> {
    value_of(arguments, START_OPTION).and_then(|value| value.into_string().ok())
}

/// The language given by `--language <tag>` on the command line, if it is one the window has.
#[must_use]
pub fn language_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<WindowLanguage> {
    closed_argument(arguments, LANGUAGE_OPTION, WindowLanguage::parse)
}

/// The theme given by `--theme <name>` on the command line, if it is one the window has.
#[must_use]
pub fn theme_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<WindowTheme> {
    closed_argument(arguments, THEME_OPTION, WindowTheme::parse)
}

/// The value of an option that takes one of a closed set. Any other value is logged, escaped,
/// and goes no further.
fn closed_argument<T>(
    arguments: impl IntoIterator<Item = OsString>,
    option: &str,
    parse: fn(&str) -> Option<T>,
) -> Option<T> {
    let value = value_of(arguments, option)?;
    let parsed = value.to_str().and_then(parse);
    if parsed.is_none() {
        log::warn!(
            "the value given to {option} is not known, so it is ignored: {:?}",
            value.to_string_lossy()
        );
    }
    parsed
}

/// What the window is built from for one command line, without the program name.
///
/// Reads the preferences under `paths`, unless the command line is that of a relay copy.
/// Nothing is written or created, and no text is worded.
#[must_use]
pub fn configure(
    arguments: &[OsString],
    paths: Paths,
    machine: Arc<dyn Machine>,
    catalog: Arc<Catalog>,
    executable_dir: Option<PathBuf>,
    work: Work,
) -> Config {
    let opening = Opening::read(arguments, paths.preferences.as_deref());
    Config {
        machine,
        catalog,
        paths,
        executable_dir,
        profile_argument: profile_argument(arguments.iter().cloned()),
        approved_digest: start_argument(arguments.iter().cloned()),
        update: update_requested(arguments.iter().cloned()),
        opening,
        work,
    }
}

/// Writes a panic to the diagnostics, then hands it to the hook that was there before. It
/// shows nothing: a message box raised from inside a hook would pump messages back into the
/// window procedure that is panicking.
fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        log::error!(
            "the thread {} {info}",
            thread.name().unwrap_or("without a name")
        );
        previous(info);
    }));
}

/// What a panic said, when it said it in words.
fn panic_detail(payload: &(dyn Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        fl!("window-panic-unknown")
    }
}

/// How the window ended. A normal end says nothing. A window that could not be shown, or that
/// panicked, is said through `show`, with the `folder` of the diagnostics files: a release
/// build has no console, so this is all the person is told.
///
/// The panic goes on afterwards, so that the exit code stays that of a panic. It is not logged
/// here: the hook already did.
///
/// # Errors
///
/// Returns the error the window ended with.
///
/// # Panics
///
/// Re-raises the panic the window ended with.
pub fn finish(
    outcome: std::thread::Result<iced::Result>,
    folder: &Path,
    show: impl FnOnce(&str),
) -> iced::Result {
    match outcome {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => {
            log::error!("the window failed: {error}");
            log::error!("the window failed, in full: {error:?}");
            show(&fl!(
                "window-failed",
                detail = error.to_string(),
                folder = folder.display().to_string()
            ));
            Err(error)
        }
        Err(payload) => {
            show(&fl!(
                "window-panicked",
                detail = panic_detail(payload.as_ref()),
                folder = folder.display().to_string()
            ));
            std::panic::resume_unwind(payload)
        }
    }
}

/// Says through `show` that the shipped catalog cannot be read, with its own cause: nothing is
/// wrong with the window, so the sentence does not blame it.
///
/// Returns the error the program ends with.
#[must_use]
pub fn catalog_unreadable(error: CoreError, folder: &Path, show: impl FnOnce(&str)) -> iced::Error {
    log::error!("the shipped catalog cannot be read: {error}");
    show(&fl!(
        "window-catalog-failed",
        detail = texts::core_cause(&error.cause()),
        folder = folder.display().to_string()
    ));
    iced::Error::WindowCreationFailed(Box::new(error))
}

/// Opens the window and runs it until it is closed. A failure to do so is shown in a message
/// box.
///
/// # Errors
///
/// Returns an error when the shipped catalog cannot be read or the window cannot be shown.
pub fn run() -> iced::Result {
    // First, so that nothing below logs into the void.
    let level = diagnostics::file_level(std::env::var(diagnostics::LOG_VARIABLE).ok().as_deref());
    let project = directories::ProjectDirs::from("", "", diagnostics::APPLICATION_DIRECTORY);
    let folder = diagnostics::log_folder(
        project
            .as_ref()
            .map(directories::ProjectDirs::data_local_dir),
    );
    diagnostics::install(&folder, LOG_FRONT, level, None);
    log_panics();
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let catalog = match shipped_catalog() {
        Ok(catalog) => catalog,
        Err(error) => {
            // The person's language, which the window would have settled below.
            let preferences = Paths::system().preferences;
            i18n::init(Opening::read(&arguments, preferences.as_deref()).language);
            return Err(catalog_unreadable(error, &folder, system::show_failure));
        }
    };
    // Around the whole run and not in a hook: winit holds a panic of its window procedure and
    // raises it again after that message, outside the procedure, where a box is safe to show.
    finish(
        std::panic::catch_unwind(AssertUnwindSafe(|| open(&arguments, catalog))),
        &folder,
        system::show_failure,
    )
}

/// Builds the window over `catalog` and runs it.
fn open(arguments: &[OsString], catalog: Catalog) -> iced::Result {
    // The one place the process is asked where its executable is: everything below takes the
    // folder as an argument, so a test can give it a folder of its own.
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf));
    let config = configure(
        arguments,
        Paths::system(),
        Arc::new(SystemMachine),
        Arc::new(catalog),
        executable_dir,
        Work::Background,
    );
    // The language is settled here, before any text: it is one of the answers read above.
    i18n::init(config.opening.language);

    iced::application(move || App::new(config.clone()), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(view::theme)
        .scale_factor(App::scale)
        .window(window::Settings {
            size: WINDOW_SIZE,
            min_size: Some(MIN_WINDOW_SIZE),
            position: window::Position::Centered,
            // A close during a run is read by `close`, which decides when the window goes.
            exit_on_close_request: false,
            ..window::Settings::default()
        })
        .run()
}
