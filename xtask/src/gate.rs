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

//! The gate: the ordered steps behind `cargo xtask check` and `cargo xtask ci`.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::typography;

/// What a step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Runs `cargo` with these arguments.
    Cargo(Vec<&'static str>),
    /// Runs `cargo deny check`. When `required` is false and `cargo-deny` is not
    /// installed, the step says so and passes.
    Deny {
        /// Whether a missing `cargo-deny` fails the step.
        required: bool,
    },
    /// Runs the typography guard over the repository.
    Typography,
}

/// One named step of the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// Name printed when the step starts and when it fails.
    pub name: &'static str,
    /// What it runs.
    pub action: Action,
}

/// A step that did not pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Name of the failed step.
    pub step: &'static str,
    /// Why it failed.
    pub reason: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step `{}` failed: {}", self.step, self.reason)
    }
}

impl std::error::Error for Failure {}

/// The steps of the gate, in order. `ci` is the same as `check` but never skips `cargo deny`.
#[must_use]
pub fn plan(ci: bool) -> Vec<Step> {
    vec![
        Step {
            name: "cargo fmt --all --check",
            action: Action::Cargo(vec!["fmt", "--all", "--check"]),
        },
        Step {
            name: "cargo clippy --workspace --all-targets -- -D warnings",
            action: Action::Cargo(vec![
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]),
        },
        // The interface tests run on one thread, and the rest of the workspace does not.
        //
        // Measured 2026-12-03 on the interface test binary: 1 crash in 6 runs with the
        // default thread count, a STATUS_ACCESS_VIOLATION inside the test binary rather
        // than a failed assertion, and 10 runs out of 10 clean on one thread.
        //
        // Measured 2026-12-05, all with `cargo test -p winforge-gui -- --test-threads=1`:
        // 1 crash in 9 runs on one thread. The crash exited 0xc0000005,
        // STATUS_ACCESS_VIOLATION, in the interface test binary, after
        // the_log_is_collapsed_until_it_is_opened reported ok. The other 8 runs were clean.
        // The two measurements have different sizes and are not combined.
        //
        // So one thread lowers the rate of the fault and does not eliminate it. A single
        // red run of this step is not by itself evidence of a regression. The support
        // module already holds a mutex so that only one renderer exists at a time, and it
        // is not enough, so the fault is still below us, in the renderer or in the test
        // harness of the toolkit. It is a workaround and the cause is unexplained; it is
        // recorded as a known defect in docs/roadmap.md.
        //
        // Nothing is lost by it: the same runs took 47 to 107 seconds on one thread
        // against 51 to 96 with threads, because that mutex already serialised the slow
        // part. A gate that fails one run in six is worth less than a minute of wall
        // clock.
        Step {
            name: "cargo test --workspace --exclude winforge-gui",
            action: Action::Cargo(vec!["test", "--workspace", "--exclude", "winforge-gui"]),
        },
        Step {
            name: "cargo test -p winforge-gui -- --test-threads=1",
            action: Action::Cargo(vec!["test", "-p", "winforge-gui", "--", "--test-threads=1"]),
        },
        Step {
            name: "cargo deny check",
            action: Action::Deny { required: ci },
        },
        typography_step(),
    ]
}

/// The step of `cargo xtask fmt`.
#[must_use]
pub fn fmt_step() -> Step {
    Step {
        name: "cargo fmt --all",
        action: Action::Cargo(vec!["fmt", "--all"]),
    }
}

/// The step of `cargo xtask typography`.
#[must_use]
pub fn typography_step() -> Step {
    Step {
        name: "typography guard",
        action: Action::Typography,
    }
}

/// Root of the workspace, found from this crate's manifest directory.
#[must_use]
pub fn workspace_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_owned()
}

/// Runs `steps` in order from `root`, printing each as it starts, and stops at the first
/// failure.
///
/// # Errors
///
/// Returns the [`Failure`] of the first step that did not pass.
pub fn run(root: &Path, steps: &[Step]) -> Result<(), Failure> {
    let total = steps.len();
    for (index, step) in steps.iter().enumerate() {
        println!("[{}/{total}] {}", index + 1, step.name);
        run_step(root, step).map_err(|reason| Failure {
            step: step.name,
            reason,
        })?;
    }
    println!("all {total} step(s) passed");
    Ok(())
}

fn run_step(root: &Path, step: &Step) -> Result<(), String> {
    match &step.action {
        Action::Cargo(arguments) => run_cargo(root, arguments),
        Action::Deny { required } => {
            if deny_installed(root) {
                run_cargo(root, &["deny", "check"])
            } else if *required {
                Err("cargo-deny is not installed (cargo install cargo-deny --locked)".to_owned())
            } else {
                println!("      cargo-deny is not installed: skipped");
                Ok(())
            }
        }
        Action::Typography => run_typography(root),
    }
}

fn cargo_program() -> OsString {
    env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"))
}

fn run_cargo(root: &Path, arguments: &[&str]) -> Result<(), String> {
    let status = Command::new(cargo_program())
        .args(arguments)
        .current_dir(root)
        .status()
        .map_err(|error| format!("could not start cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "cargo {} exited with {status}",
            arguments.join(" ")
        ))
    }
}

fn deny_installed(root: &Path) -> bool {
    Command::new(cargo_program())
        .args(["deny", "--version"])
        .current_dir(root)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn run_typography(root: &Path) -> Result<(), String> {
    let result = typography::scan(root).map_err(|error| error.to_string())?;
    for finding in &result.findings {
        eprintln!("{finding}");
    }
    if result.findings.is_empty() {
        println!(
            "      {} file(s) read, no refused character",
            result.scanned.len()
        );
        Ok(())
    } else {
        Err(format!("{} refused character(s)", result.findings.len()))
    }
}
