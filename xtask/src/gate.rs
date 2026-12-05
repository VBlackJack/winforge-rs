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
        // The interface tests run on one thread and draw through the software renderer.
        // The rest of the workspace does neither.
        //
        // The software renderer comes from `.cargo/config.toml`, which sets
        // ICED_TEST_BACKEND to tiny-skia; iced_test reads it. Left alone, iced_renderer's
        // fallback tries wgpu first and iced_wgpu's headless constructor builds a fresh
        // wgpu::Instance, adapter, Device and Queue per Simulator, 25 per run of the
        // interface binary at 0.77 s each.
        //
        // Diagnosed 2026-12-05 from a faulting stack, captured by running the binary under
        // the Win32 debug API because the fault leaves no Application Error event behind.
        // The faulting thread is three frames deep and not one of them is ours:
        // RtlUserThreadStart, BaseThreadInitThunk, nvoglv64.dll+0xa3b748. The access is an
        // execute of an address inside no loaded module, so an NVIDIA driver worker thread
        // called a stale code pointer. The wgpu process maps nvoglv64.dll, NVIDIA's
        // installable client driver, and ow-graphics-vulkan.dll, a third-party Vulkan layer
        // injected into it, 75 modules against 28 on tiny-skia, which maps neither. The
        // fault is in this machine's graphics stack, below iced and below wgpu, so no
        // change to this project's test support could have reached it.
        //
        // Measured 2026-12-05, every figure with its own denominator, none of them
        // averaged into another:
        //   - `cargo test -p winforge-gui -- --test-threads=1` on wgpu, earlier that day:
        //     9 runs, 1 crash. It exited 0xc0000005 at this step of a full gate run, after
        //     the_log_is_collapsed_until_it_is_opened reported ok; the other 8 were clean.
        //     That crash is what sent anybody looking.
        //   - the same command on wgpu, later that day: 20 runs, 20 clean. This does not
        //     retract the 9 above and the 9 do not weaken it. Two samples of one command,
        //     side by side: one crash in 29 runs of it on wgpu, all told. The backend has
        //     changed since, so the figure is now historical.
        //   - `cargo test -p winforge-gui` on the default thread count, wgpu: 40 runs,
        //     39 clean and one exit 101, which is the i18n race below, not this crash.
        //   - the interface binary alone under the debugger, one thread, wgpu: 43 runs,
        //     1 access violation, the one the stack above came from.
        //   - the same under tiny-skia: 200 runs, 200 clean, mean 3.55 s against 32.6 s.
        //   - 1200 renderer create and destroy cycles and nothing else: no fault, so that
        //     churn alone is not what trips it.
        //
        // One thread stays, and no longer for the crash, which was measured with one thread.
        // Nor is it for a missed lookup: none ever misses. It is for a race of this
        // project's own: i18n::select publishes new Fluent bundles with isolation marks on
        // and only then clears the flag, so a thread formatting a message in between gets
        // U+2068 and U+2069 around a placeable (more than one element in the pattern, and
        // a placeable that is not a message reference, a term reference or a string
        // literal). The loader is process-wide and five of the seven test binaries that
        // reach the language have no lock: three hold a single test (causes.rs,
        // skip_reasons.rs, update_after_page.rs), a fourth (update_outcomes.rs) has
        // already drifted to two, and the fifth, interface.rs, only ever passes the
        // language already current, so since the early return of use_language it never
        // reaches select. That is the exit 101 above, measured once in 40 runs of
        // `cargo test -p winforge-gui` on the default thread count, on wgpu, a different
        // experiment from the ones below.
        // Measured 2026-12-05 on tiny-skia, with the early return of use_language in
        // place: the interface binary alone, 20 runs on one thread and 20 on the default
        // thread count, all clean. What parallelism would buy: the whole package, 20 runs
        // each, mean 11.23 s on one thread against 9.89 s on the default, about 1.3 s, so
        // the question is closed and the setting stays.
        //
        // Both are recorded as known defects in docs/roadmap.md.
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
