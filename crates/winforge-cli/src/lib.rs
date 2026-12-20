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

//! The `winforge` command line.
//!
//! The binary in `main.rs` only starts this library. It is a library so that the tests can
//! drive a whole run, arguments in and exit code out, with a fake inventory and fake
//! drivers, which is the only way to test an installer front end without installing
//! software.
//!
//! The pieces, from the outside in:
//!
//! - [`bootstrap`] is what `install --install-winget` does to the computer;
//! - [`cli`] declares the commands and applies the Fluent text to the parser;
//! - [`session`] holds what a run depends on and dispatches to a command;
//! - [`query`], [`profiles`], [`profile_edit`], [`save`], [`install`], [`archive`], [`update`], [`resume`],
//!   [`receipts`], [`settings`] and [`maintenance`] are the commands;
//! - [`render`] turns data into text and is pure;
//! - [`progress`], [`terminal`], [`data`], [`portable`], [`locale`], [`exit`] and [`error`]
//!   are the small parts they share.

pub mod archive;
pub mod bootstrap;
pub mod cli;
pub mod data;
pub mod error;
pub mod exit;
pub mod install;
pub mod interrupt;
pub mod launch;
pub mod locale;
pub mod maintenance;
pub mod portable;
pub mod profile_edit;
pub mod profiles;
pub mod progress;
pub mod query;
pub mod receipts;
pub mod render;
pub mod resume;
pub mod run_guard;
pub mod save;
pub mod session;
pub mod settings;
pub mod terminal;
pub(crate) mod unreadable;
pub mod update;

use std::ffi::OsString;
use std::io::{self, BufRead, Write};

use clap::FromArgMatches;
use i18n_embed_fl::fl;
use winforge_core::detection::Inventory;
use winforge_engine::diagnostics;

use crate::cli::Cli;
use crate::exit::Exit;
use crate::locale::{build_loader, language_from_args};
use crate::render::error_text;
use crate::session::{Options, Services, Session};

/// The environment variable that turns the diagnostics log on. It is off unless set.
pub const LOG_VARIABLE: &str = diagnostics::LOG_VARIABLE;

/// The front-end name the command line's diagnostics files carry.
const LOG_FRONT: &str = "winforge";

/// Starts the diagnostics log: a file under the user's data folder at `warn` or the most
/// verbose level `WINFORGE_LOG` names, and the error stream only when `WINFORGE_LOG` is set.
pub fn init_logging() {
    let variable = std::env::var(LOG_VARIABLE).ok();
    let stderr = diagnostics::StderrSink::new(variable.as_deref());
    let stderr_max = stderr.max_level();
    let level = diagnostics::file_level(variable.as_deref());
    let project = directories::ProjectDirs::from("", "", diagnostics::APPLICATION_DIRECTORY);
    let folder = diagnostics::log_folder(
        project
            .as_ref()
            .map(directories::ProjectDirs::data_local_dir),
    );
    // A second call, as a test makes, finds the logger already set and changes nothing.
    diagnostics::install(
        &folder,
        LOG_FRONT,
        level,
        Some((Box::new(stderr), stderr_max)),
    );
}

/// Runs the command line `args` (the program name first) and returns how it ended.
///
/// Everything the run touches comes in as arguments, which is how a test supplies a fake
/// computer. The real ones are [`run_system`].
pub fn run<I: Inventory>(
    args: &[OsString],
    services: Services<I>,
    out: &mut (dyn Write + Send),
    err: &mut (dyn Write + Send),
    input: &mut dyn BufRead,
) -> Exit {
    let loader = build_loader(language_from_args(args));
    let command = cli::command(&loader);

    let parsed = command
        .clone()
        .try_get_matches_from(args.iter().cloned())
        .and_then(|matches| Cli::from_arg_matches(&matches));
    let cli = match parsed {
        Ok(cli) => cli,
        Err(error) => {
            // Help and version are asked for, so they are not a usage error. A usage error
            // is worded in the chosen language, not in clap's English.
            let text = if error.use_stderr() {
                cli::usage_error_text(&loader, &error)
            } else {
                error.render().to_string()
            };
            let _ = if error.use_stderr() {
                write!(err, "{text}")
            } else {
                write!(out, "{text}")
            };
            return if error.use_stderr() {
                Exit::Usage
            } else {
                Exit::Success
            };
        }
    };

    // An archive folder is refused before the profile is looked for: an archive carries a
    // profile of its own, and a double click must not start an online run from it.
    if cli.command.is_none()
        && let Some(folder) = launch::archive_beside(services.executable_dir.as_deref())
    {
        let _ = launch::refuse_archive(&loader, &folder, err);
        launch::hold_console(&loader, services.interactive, cli.json, out, input);
        return Exit::Usage;
    }

    if cli.command.is_none() && portable::locate(services.executable_dir.as_deref()).is_none() {
        let hint = fl!(
            loader,
            "portable-nothing-found",
            file = portable::PROFILE_FILE_NAME
        );
        let _ = writeln!(err, "{hint}");
        let _ = write!(out, "{}", command.clone().render_help());
        launch::hold_console(&loader, services.interactive, cli.json, out, input);
        return Exit::Usage;
    }

    let options = Options {
        json: cli.json,
        quiet: cli.quiet,
        catalog: cli.catalog.clone(),
    };
    let terminal = terminal::Terminal::new(out, err, input, cli.json);
    Session::new(options, loader, services, terminal).execute(cli.command.as_ref())
}

/// Runs the command line on this computer, with its real registry, installers and
/// terminal.
pub fn run_system(args: &[OsString]) -> Exit {
    let mut out = io::stdout();
    let mut err = io::stderr();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    match Services::system() {
        Ok(services) => run(args, services, &mut out, &mut err, &mut input),
        Err(error) => {
            let loader = build_loader(language_from_args(args));
            let _ = writeln!(err, "{}", error_text(&loader, &error));
            Exit::Failure
        }
    }
}

#[cfg(test)]
mod tests {
    use log::{Level, LevelFilter, Log, Metadata};
    use winforge_engine::diagnostics::{CompositeLogger, FileSink, StderrSink};

    use super::diagnostics;

    fn enabled(logger: &dyn Log, target: &str, level: Level) -> bool {
        logger.enabled(&Metadata::builder().level(level).target(target).build())
    }

    #[test]
    fn the_error_stream_keeps_its_own_filter_through_the_composite() {
        let stderr = StderrSink::new(Some("winforge_engine=debug,warn"));
        assert_eq!(stderr.max_level(), LevelFilter::Debug);
        let directory = tempfile::tempdir().unwrap();
        // The file sink is off, so only the error stream's own directives can enable a record.
        let composite = CompositeLogger::new(
            FileSink::new(directory.path(), "winforge", LevelFilter::Off),
            Some(Box::new(stderr)),
        );
        assert!(enabled(&composite, "winforge_engine::runner", Level::Debug));
        assert!(!enabled(
            &composite,
            "winforge_engine::runner",
            Level::Trace
        ));
        assert!(enabled(&composite, "iced", Level::Warn));
        assert!(!enabled(&composite, "iced", Level::Info));
        assert_eq!(
            diagnostics::global_max_level(LevelFilter::Warn, Some(LevelFilter::Debug)),
            LevelFilter::Debug
        );
    }
}
