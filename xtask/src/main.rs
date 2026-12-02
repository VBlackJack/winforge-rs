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

//! Entry point of `cargo xtask`.
//!
//! Commands:
//!
//! - `check`: the whole gate (format, clippy, tests, `cargo deny` when installed, typography).
//! - `ci`: the same, but a missing `cargo-deny` fails.
//! - `fmt`: `cargo fmt --all`.
//! - `typography`: the typography guard alone.

use std::env;
use std::process::ExitCode;

use xtask::gate::{self, Step};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let steps: Vec<Step> = match args.as_slice() {
        [command] if command == "check" => gate::plan(false),
        [command] if command == "ci" => gate::plan(true),
        [command] if command == "fmt" => vec![gate::fmt_step()],
        [command] if command == "typography" => vec![gate::typography_step()],
        _ => {
            eprintln!("usage: cargo xtask <check|ci|fmt|typography>");
            return ExitCode::FAILURE;
        }
    };
    match gate::run(&gate::workspace_root(), &steps) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::FAILURE
        }
    }
}
