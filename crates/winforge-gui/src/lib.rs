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
//! The window is one `iced` application with five places in a list on the left. When a
//! `profile.toml` sits beside the executable it opens on the plan instead, which is the
//! gesture the product is sold on: receive a folder, double click, see what is about to be
//! installed, press one button.
//!
//! Everything the window does to the outside world goes through [`machine::Machine`], so the
//! whole interface can be driven in a test with a fake inventory and a fake installer.

pub mod app;
pub mod close;
pub mod focus;
pub mod i18n;
pub mod launch;
pub mod machine;
pub mod model;
pub mod scroll;
pub mod system;
pub mod texts;
pub mod view;
pub mod view_afterwards;
pub mod view_applications;
pub mod view_plan;
pub mod view_progress;
pub mod view_updates;
pub mod widgets;
pub mod worker;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use iced::{Size, window};
use winforge_core::catalog::embedded::shipped_catalog;
use winforge_engine::diagnostics;

use crate::app::{App, Config, Paths, Work};
use crate::launch::update_requested;
use crate::machine::SystemMachine;
use crate::system::{PROFILE_OPTION, START_OPTION};

/// The front-end name the window's diagnostics files carry.
const LOG_FRONT: &str = "winforge-gui";

/// How large the window opens, in logical pixels. It is meant to fit a 1024x768 screen with a
/// 48 px taskbar, centred, the smallest still common on old PCs. Measured on such a virtual
/// machine, the previous 1100x760 window opened wider than the screen and its right side was
/// cut off; measured 2026-12-09 on that screen, the centred 1000x640 window is fully on screen above the taskbar.
const WINDOW_SIZE: Size = Size::new(1000.0, 640.0);
/// The smallest the window can be made.
const MIN_WINDOW_SIZE: Size = Size::new(760.0, 520.0);

/// The profile named by `--profile <file>` on the command line, if there is one.
///
/// A `--profile` that is the value of `--start` is a digest, not the option.
#[must_use]
pub fn profile_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == PROFILE_OPTION {
            return arguments.next().map(PathBuf::from);
        } else if argument == START_OPTION {
            // Whatever follows is the digest, even when it reads like an option.
            arguments.next();
        }
    }
    None
}

/// The digest of the approved plan given by `--start <digest>` on the command line, if there
/// is one.
///
/// A `--start` that is the value of `--profile` is a file name, not the option.
#[must_use]
pub fn start_argument(arguments: impl IntoIterator<Item = OsString>) -> Option<String> {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == PROFILE_OPTION {
            // Whatever follows is the profile's path, even when it reads like an option.
            arguments.next();
        } else if argument == START_OPTION {
            return arguments.next().and_then(|value| value.into_string().ok());
        }
    }
    None
}

/// Opens the window and runs it until it is closed.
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
    i18n::init();
    let catalog = shipped_catalog().map_err(|error| {
        log::error!("the shipped catalog cannot be read: {error}");
        iced::Error::WindowCreationFailed(Box::new(error))
    })?;
    // The one place the process is asked where its executable is: everything below takes the
    // folder as an argument, so a test can give it a folder of its own.
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(std::path::Path::to_path_buf));
    let config = Config {
        machine: Arc::new(SystemMachine),
        catalog: Arc::new(catalog),
        paths: Paths::system(),
        executable_dir,
        profile_argument: profile_argument(std::env::args_os().skip(1)),
        approved_digest: start_argument(std::env::args_os().skip(1)),
        update: update_requested(std::env::args_os().skip(1)),
        work: Work::Background,
    };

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
