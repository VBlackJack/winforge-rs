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

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{EngineError, IoAction, RequiredTool, Result};

/// How often a running process is checked for completion.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The Windows Installer client, which is always taken from the system directory.
const MSIEXEC_NAME: &str = "msiexec.exe";

/// The same program written without its extension.
const MSIEXEC_STEM: &str = "msiexec";

/// Extension appended when a bare name without one is looked up on the PATH.
const EXECUTABLE_EXTENSION: &str = ".exe";

/// Characters that make a program name carry a directory (or a drive).
const DIRECTORY_MARKERS: [char; 3] = ['\\', '/', ':'];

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
    let Some(program) = resolve_program(
        &spec.program,
        system_directory().as_deref(),
        std::env::var_os("PATH").as_deref(),
    ) else {
        // Never hand an unresolved name to `Command`: it would search the application
        // directory, which is exactly what the resolution exists to avoid.
        return Err(EngineError::Spawn {
            program: spec.program.clone(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        });
    };
    let mut command = Command::new(&program);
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

    log::info!(
        "running {} (resolved to {})",
        spec.display(),
        program.display()
    );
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

/// The system directory of this computer, as the operating system reports it.
///
/// Asked of the operating system and not read from `SystemRoot`, which is inherited from
/// whoever launched this program. `None` anywhere but Windows.
#[cfg(windows)]
pub(crate) fn system_directory() -> Option<PathBuf> {
    winsafe::GetSystemDirectory()
        .ok()
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(not(windows))]
pub(crate) fn system_directory() -> Option<PathBuf> {
    None
}

/// Whether a program name is the Windows Installer client written without a folder, which is
/// the name [`resolve_program`] takes from the system directory.
pub(crate) fn is_msiexec(name: &str) -> bool {
    name.eq_ignore_ascii_case(MSIEXEC_NAME) || name.eq_ignore_ascii_case(MSIEXEC_STEM)
}

/// Chooses the file that is really run for a program name, or `None` when there is none.
///
/// `Command` on Windows looks in the directory of the running application before the PATH,
/// so a `msiexec.exe` or `winget.exe` planted next to this program would run elevated. This
/// function takes that choice away:
///
/// - a name with a directory is returned as is when it is absolute, and is `None` when it is
///   relative (`sub\x.exe`, `.\x.exe`, `C:x.exe`);
/// - `msiexec` and `msiexec.exe` are taken from `system_dir` when there is one;
/// - any other bare name is searched in the absolute entries of `path_var` only, never in
///   the application directory nor the current directory. A name with a dot is tried as it
///   is, a name without one only with `.exe` appended, as `std` does. Existence is tested
///   without following the file, so the zero-byte `WindowsApps` alias of `winget.exe` is
///   found, and a directory never counts;
/// - a name found nowhere is `None`. The caller must not hand it to `Command`, whose own
///   search would look in the application directory.
#[must_use]
pub fn resolve_program(
    name: &str,
    system_dir: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Option<PathBuf> {
    if name.contains(DIRECTORY_MARKERS) {
        return Path::new(name).is_absolute().then(|| PathBuf::from(name));
    }
    if let Some(directory) = system_dir
        && is_msiexec(name)
    {
        return Some(directory.join(MSIEXEC_NAME));
    }
    let file_name = if name.contains('.') {
        name.to_owned()
    } else {
        format!("{name}{EXECUTABLE_EXTENSION}")
    };
    std::env::split_paths(path_var?)
        .filter(|entry| entry.is_absolute())
        .map(|entry| entry.join(&file_name))
        .find(|candidate| fs::symlink_metadata(candidate).is_ok_and(|meta| !meta.is_dir()))
}

/// Runs a program a driver depends on, saying so when it is not installed.
///
/// # Errors
///
/// Returns [`EngineError::ToolMissing`] when the program is not found, and the errors of
/// [`run_process`] otherwise.
pub fn run_tool(tool: RequiredTool, spec: &ProcessSpec) -> Result<ProcessResult> {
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
        fs::create_dir_all(parent)
            .map_err(|source| EngineError::io(IoAction::Create, parent, source))?;
    }
    let mut file = open_log(path)?;
    // A failed header is not worth stopping an installation for.
    let _ = writeln!(file, "> {}", spec.display());
    let second = file
        .try_clone()
        .map_err(|source| EngineError::io(IoAction::Share, path, source))?;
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
        .map_err(|source| EngineError::io(IoAction::Open, path, source))
}

/// Splits a published command line into the program and the tail that follows it.
///
/// A program path with spaces is quoted in the registry, so a leading quote is read up to
/// the closing one. Anything else ends at the first space, except that an unquoted path
/// whose first word has no extension (`C:\Program Files\App\uninst.exe /S`) is cut after the
/// first `.exe` that is followed by white space or the end of the text. The tail is returned
/// as it was written, ready for [`ProcessSpec::raw_tail`].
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
    // A first word that already ends in an extension is the program, whatever follows it.
    let first_word = command.split_whitespace().next().unwrap_or_default();
    if Path::new(first_word).extension().is_none()
        && let Some(end) = executable_end(command)
    {
        let tail = command[end..].trim();
        return (
            command[..end].to_owned(),
            (!tail.is_empty()).then(|| tail.to_owned()),
        );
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

/// The end of the first `.exe` that is followed by white space or the end of the text, so an
/// unquoted path with spaces is cut after its executable and not at its first space.
fn executable_end(command: &str) -> Option<usize> {
    let lower = command.to_ascii_lowercase();
    lower
        .match_indices(EXECUTABLE_EXTENSION)
        .find_map(|(start, found)| {
            let end = start + found.len();
            lower[end..]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
                .then_some(end)
        })
}

#[cfg(test)]
mod tests {
    use super::{ProcessSpec, resolve_program, run_process, run_tool, split_command_line};
    use crate::error::{EngineError, RequiredTool};
    use std::path::Path;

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
    fn an_unquoted_path_with_spaces_is_cut_after_its_executable() {
        let (program, tail) = split_command_line(r"C:\Program Files\App\uninst.exe /S");
        assert_eq!(program, r"C:\Program Files\App\uninst.exe");
        assert_eq!(tail.as_deref(), Some("/S"));
        let (program, tail) = split_command_line(r"C:\Program Files\App\UNINST.EXE");
        assert_eq!(program, r"C:\Program Files\App\UNINST.EXE");
        assert_eq!(tail, None);
    }

    #[test]
    fn a_planted_msiexec_is_not_chosen() {
        let app = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        std::fs::write(app.path().join("msiexec.exe"), b"x").unwrap();
        let path_var = std::env::join_paths([app.path()]).unwrap();
        for name in ["MsiExec.exe", "msiexec", "MSIEXEC"] {
            let resolved = resolve_program(name, Some(system.path()), Some(&path_var));
            assert_eq!(resolved, Some(system.path().join("msiexec.exe")), "{name}");
        }
    }

    #[test]
    fn a_relative_path_entry_is_skipped() {
        // A relative PATH entry needs a real file under the working directory, hence ".".
        let planted = tempfile::tempdir_in(".").unwrap();
        std::fs::write(planted.path().join("winget.exe"), b"").unwrap();
        let relative = planted.path().file_name().unwrap().to_owned();
        let path_var = std::env::join_paths([Path::new("."), Path::new(&relative)]).unwrap();
        assert_eq!(resolve_program("winget.exe", None, Some(&path_var)), None);
    }

    #[test]
    fn a_name_without_a_dot_is_found_with_its_extension_only() {
        let listed = tempfile::tempdir().unwrap();
        std::fs::write(listed.path().join("winget"), b"").unwrap();
        let path_var = std::env::join_paths([listed.path()]).unwrap();
        assert_eq!(resolve_program("winget", None, Some(&path_var)), None);
        std::fs::write(listed.path().join("winget.exe"), b"").unwrap();
        assert_eq!(
            resolve_program("winget", None, Some(&path_var)),
            Some(listed.path().join("winget.exe"))
        );
    }

    #[test]
    fn a_directory_on_the_path_does_not_count() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        std::fs::create_dir(first.path().join("winget.exe")).unwrap();
        std::fs::write(second.path().join("winget.exe"), b"").unwrap();
        let path_var = std::env::join_paths([first.path(), second.path()]).unwrap();
        assert_eq!(
            resolve_program("winget.exe", None, Some(&path_var)),
            Some(second.path().join("winget.exe"))
        );
    }

    #[test]
    fn a_name_found_nowhere_has_no_resolution() {
        let empty = tempfile::tempdir().unwrap();
        let path_var = std::env::join_paths([empty.path()]).unwrap();
        assert_eq!(resolve_program("nothing.exe", None, Some(&path_var)), None);
        assert_eq!(resolve_program("nothing.exe", None, None), None);
    }

    #[test]
    fn a_name_with_a_directory_is_kept_only_when_absolute() {
        let absolute = std::env::temp_dir().join("a.exe");
        let name = absolute.to_string_lossy().into_owned();
        assert_eq!(resolve_program(&name, None, None), Some(absolute));
        for relative in [r"sub\x.exe", r".\x.exe", "C:x.exe", "sub/x.exe"] {
            assert_eq!(resolve_program(relative, None, None), None, "{relative}");
        }
    }

    #[test]
    fn an_absent_bare_name_is_a_missing_tool_and_nothing_is_spawned() {
        let spec = ProcessSpec::new(
            "winforge-no-such-tool-4f1c.exe",
            Vec::new(),
            std::time::Duration::from_secs(1),
        );
        assert!(matches!(
            run_tool(RequiredTool::Winget, &spec),
            Err(EngineError::ToolMissing { .. })
        ));
    }

    #[test]
    fn a_first_word_with_an_extension_keeps_the_first_space_split() {
        let (program, tail) = split_command_line(r"C:\x.exe.old\a.exe /S");
        assert_eq!(program, r"C:\x.exe.old\a.exe");
        assert_eq!(tail.as_deref(), Some("/S"));
        let (program, tail) = split_command_line(r"C:\Program Files\a.exes\b.exe");
        assert_eq!(program, r"C:\Program Files\a.exes\b.exe");
        assert_eq!(tail, None);
        let (program, tail) = split_command_line(r"C:\PROGRA~1\App\uninst.com /log C:\x.exe /S");
        assert_eq!(program, r"C:\PROGRA~1\App\uninst.com");
        assert_eq!(tail.as_deref(), Some(r"/log C:\x.exe /S"));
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
