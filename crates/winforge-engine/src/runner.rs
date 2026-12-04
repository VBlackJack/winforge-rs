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

//! Running one program to completion with a time limit.
//!
//! Standard output and error go to a log file rather than a pipe: an installer that
//! prints more than a pipe buffer holds would otherwise block until somebody reads it.
//! The process is started with the token of this one and no other, which is how a
//! per-user installer ends up in the profile of the person running the program (see
//! [`crate::elevation`]).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{EngineError, Result};

/// How often a running process is checked for completion.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Stops the process from opening a console window of its own.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// One program to run.
#[derive(Debug, Clone)]
pub struct ProcessSpec {
    /// The program, resolved on the PATH when it has no directory.
    pub program: String,
    /// Its arguments, each passed as one argument.
    pub args: Vec<String>,
    /// A command line tail passed exactly as written, for a published uninstall command
    /// whose quoting must not be rebuilt. Appended after `args`.
    pub raw_tail: Option<String>,
    /// A file that receives the output of the process, appended to.
    pub log_path: Option<PathBuf>,
    /// How long it may run before it is stopped.
    pub timeout: Duration,
    /// Variables set in the environment of the child only, as name and value pairs.
    ///
    /// Empty by default, so a spec that never touches it behaves exactly as before. They are
    /// applied to the child on top of the environment it inherits, and the environment of
    /// this process is never modified: `std::env::set_var` is unsafe in edition 2024, which
    /// this workspace forbids, and it would race the download threads.
    pub env: Vec<(String, String)>,
}

impl ProcessSpec {
    /// A program and its arguments, with no log and the given limit.
    #[must_use]
    pub fn new(program: impl Into<String>, args: Vec<String>, timeout: Duration) -> Self {
        Self {
            program: program.into(),
            args,
            raw_tail: None,
            log_path: None,
            timeout,
            env: Vec::new(),
        }
    }

    /// The command line as one string, for the log.
    #[must_use]
    pub fn display(&self) -> String {
        let mut text = self.program.clone();
        for argument in &self.args {
            text.push(' ');
            text.push_str(argument);
        }
        if let Some(tail) = &self.raw_tail {
            text.push(' ');
            text.push_str(tail);
        }
        text
    }
}

/// How a program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessResult {
    /// Its exit code. A Windows exit code is 32 bits and negative values are HRESULTs.
    pub exit_code: i32,
}

/// Runs a program and waits for it.
///
/// # Errors
///
/// Returns [`EngineError::Spawn`] when the program cannot be started,
/// [`EngineError::Timeout`] when it outlives its limit (it is killed first, though a
/// program it launched may carry on), and [`EngineError::Io`] when the log cannot be
/// opened.
pub fn run_process(spec: &ProcessSpec) -> Result<ProcessResult> {
    let mut command = Command::new(&spec.program);
    command.args(&spec.args);
    command.envs(spec.env.iter().map(|(name, value)| (name, value)));
    append_raw_tail(&mut command, spec.raw_tail.as_deref());
    command.stdin(Stdio::null());
    apply_output(&mut command, spec)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    log::info!("running {}", spec.display());
    let mut child = command.spawn().map_err(|source| EngineError::Spawn {
        program: spec.program.clone(),
        source,
    })?;

    let deadline = Instant::now() + spec.timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let exit_code = status.code().unwrap_or(-1);
                log::info!("{} exited with {exit_code}", spec.program);
                return Ok(ProcessResult { exit_code });
            }
            Ok(None) => {}
            Err(source) => {
                return Err(EngineError::Spawn {
                    program: spec.program.clone(),
                    source,
                });
            }
        }
        if Instant::now() >= deadline {
            // Killing can fail only when the process has just ended, which is fine.
            let _ = child.kill();
            let _ = child.wait();
            return Err(EngineError::Timeout {
                program: spec.program.clone(),
                seconds: spec.timeout.as_secs(),
            });
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Runs a program a driver depends on, saying so when it is not installed.
///
/// # Errors
///
/// Returns [`EngineError::ToolMissing`] when the program is not found, and the errors of
/// [`run_process`] otherwise.
pub fn run_tool(tool: &'static str, spec: &ProcessSpec) -> Result<ProcessResult> {
    match run_process(spec) {
        Err(EngineError::Spawn { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            Err(EngineError::ToolMissing { tool })
        }
        other => other,
    }
}

#[cfg(windows)]
fn append_raw_tail(command: &mut Command, tail: Option<&str>) {
    use std::os::windows::process::CommandExt;
    if let Some(tail) = tail {
        command.raw_arg(tail);
    }
}

#[cfg(not(windows))]
fn append_raw_tail(command: &mut Command, tail: Option<&str>) {
    if let Some(tail) = tail {
        command.args(tail.split_whitespace());
    }
}

fn apply_output(command: &mut Command, spec: &ProcessSpec) -> Result<()> {
    let Some(path) = &spec.log_path else {
        command.stdout(Stdio::null()).stderr(Stdio::null());
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| {
            EngineError::io(format!("cannot create {}", parent.display()), source)
        })?;
    }
    let mut file = open_log(path)?;
    // A failed header is not worth stopping an installation for.
    let _ = writeln!(file, "> {}", spec.display());
    let second = file
        .try_clone()
        .map_err(|source| EngineError::io(format!("cannot share {}", path.display()), source))?;
    command
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(second));
    Ok(())
}

fn open_log(path: &std::path::Path) -> Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|source| EngineError::io(format!("cannot open {}", path.display()), source))
}

/// Splits a published command line into the program and the tail that follows it.
///
/// A program path with spaces is quoted in the registry, so a leading quote is read up to
/// the closing one. Anything else ends at the first space. The tail is returned as it was
/// written, ready for [`ProcessSpec::raw_tail`].
#[must_use]
pub fn split_command_line(command: &str) -> (String, Option<String>) {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return match rest.find('"') {
            Some(end) => {
                let tail = rest[end + 1..].trim();
                (
                    rest[..end].to_owned(),
                    (!tail.is_empty()).then(|| tail.to_owned()),
                )
            }
            None => (rest.to_owned(), None),
        };
    }
    match command.split_once(char::is_whitespace) {
        Some((program, tail)) => {
            let tail = tail.trim();
            (
                program.to_owned(),
                (!tail.is_empty()).then(|| tail.to_owned()),
            )
        }
        None => (command.to_owned(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::{ProcessSpec, run_process, split_command_line};

    #[test]
    fn a_quoted_program_path_keeps_its_spaces() {
        let (program, tail) =
            split_command_line(r#""C:\Program Files\Tool\unins000.exe" /VERYSILENT /NORESTART"#);
        assert_eq!(program, r"C:\Program Files\Tool\unins000.exe");
        assert_eq!(tail.as_deref(), Some("/VERYSILENT /NORESTART"));
    }

    #[test]
    fn an_unquoted_command_ends_at_the_first_space() {
        let (program, tail) = split_command_line("MsiExec.exe /X{ABC} /quiet");
        assert_eq!(program, "MsiExec.exe");
        assert_eq!(tail.as_deref(), Some("/X{ABC} /quiet"));
    }

    #[test]
    fn a_bare_program_has_no_tail() {
        assert_eq!(
            split_command_line("  tool.exe "),
            ("tool.exe".to_owned(), None)
        );
        assert_eq!(
            split_command_line("\"a b.exe\""),
            ("a b.exe".to_owned(), None)
        );
    }

    #[test]
    fn a_new_spec_has_no_environment() {
        let spec = ProcessSpec::new("tool.exe", Vec::new(), std::time::Duration::from_secs(1));
        assert!(spec.env.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn the_child_receives_the_variable_and_this_process_does_not() {
        const NAME: &str = "WINFORGE_RUNNER_TEST_VARIABLE";
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("echo.log");
        let mut spec = ProcessSpec::new(
            "cmd.exe",
            vec!["/C".to_owned(), "echo".to_owned(), format!("%{NAME}%")],
            std::time::Duration::from_secs(30),
        );
        spec.log_path = Some(log.clone());
        spec.env = vec![(NAME.to_owned(), "forge-env-ok".to_owned())];
        assert_eq!(run_process(&spec).unwrap().exit_code, 0);
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(
            text.lines().any(|line| line.trim() == "forge-env-ok"),
            "{text}"
        );
        assert!(std::env::var_os(NAME).is_none());
    }
}
