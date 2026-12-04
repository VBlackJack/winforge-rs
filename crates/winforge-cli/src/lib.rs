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
//! - [`query`], [`profiles`], [`save`], [`install`], [`update`], [`resume`], [`receipts`]
//!   and [`maintenance`] are the commands;
//! - [`render`] turns data into text and is pure;
//! - [`progress`], [`terminal`], [`data`], [`portable`], [`locale`], [`exit`] and [`error`]
//!   are the small parts they share.

pub mod bootstrap;
pub mod cli;
pub mod data;
pub mod error;
pub mod exit;
pub mod install;
pub mod interrupt;
pub mod locale;
pub mod maintenance;
pub mod portable;
pub mod profiles;
pub mod progress;
pub mod query;
pub mod receipts;
pub mod render;
pub mod resume;
pub mod save;
pub mod session;
pub mod terminal;
pub mod update;

use std::ffi::OsString;
use std::io::{self, BufRead, Write};

use clap::FromArgMatches;
use i18n_embed_fl::fl;
use winforge_core::detection::Inventory;

use crate::cli::Cli;
use crate::exit::Exit;
use crate::locale::{build_loader, language_from_args};
use crate::render::error_text;
use crate::session::{Options, Services, Session};

/// The environment variable that turns the diagnostics log on. It is off unless set.
pub const LOG_VARIABLE: &str = "WINFORGE_LOG";

/// Starts the diagnostics log on the error stream, at the level `WINFORGE_LOG` names and
/// not at all when it is unset.
pub fn init_logging() {
    // A second call, as a test makes, finds the logger already set and changes nothing.
    let _ = env_logger::Builder::new()
        .filter_level(log::LevelFilter::Off)
        .parse_env(LOG_VARIABLE)
        .try_init();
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
            // Help and version are asked for, so they are not a usage error.
            let text = error.render().to_string();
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

    if cli.command.is_none() && portable::locate(services.executable_dir.as_deref()).is_none() {
        let hint = fl!(
            loader,
            "portable-nothing-found",
            file = portable::PROFILE_FILE_NAME
        );
        let _ = writeln!(err, "{hint}");
        let _ = write!(out, "{}", command.clone().render_help());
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
