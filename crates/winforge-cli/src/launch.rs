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

//! A launch with no command, which is what a double click is.
//!
//! Two things happen here that are not an installation: a folder that is an offline archive is
//! refused with the command that does use it, and a console that was opened by the double
//! click waits for Enter before it closes, so that what it said can be read.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use winforge_engine::archive::{ARTIFACTS_DIRECTORY, EXECUTABLE_FILE_NAME, MANIFEST_FILE_NAME};

/// The folder of an offline archive, when `executable_dir` holds the manifest of one.
#[must_use]
pub fn archive_beside(executable_dir: Option<&Path>) -> Option<PathBuf> {
    let folder = executable_dir?;
    folder
        .join(ARTIFACTS_DIRECTORY)
        .join(MANIFEST_FILE_NAME)
        .is_file()
        .then(|| folder.to_path_buf())
}

/// Says that `folder` is an archive and prints the command that installs from it, with the
/// program and the folder in quotes so that it can be pasted as it is.
///
/// Nothing is installed: a double click does not use an archive, and starting an online run
/// from a folder made for an offline one would answer a question nobody asked.
///
/// # Errors
///
/// Returns the error of the stream when it cannot be written.
pub fn refuse_archive(
    loader: &FluentLanguageLoader,
    folder: &Path,
    err: &mut dyn Write,
) -> std::io::Result<()> {
    let text = fl!(loader, "portable-archive-refused");
    let command = fl!(
        loader,
        "portable-archive-command",
        program = quoted_text(&program_in(folder)),
        folder = quoted_text(folder)
    );
    let powershell = fl!(
        loader,
        "portable-archive-command-powershell",
        program = quoted_text(&program_in(folder)),
        folder = quoted_text(folder)
    );
    writeln!(err, "{text}")?;
    writeln!(err, "{command}")?;
    writeln!(err, "{powershell}")
}

/// The program to name in the command: the running executable when it is in `folder`, and the
/// name `pack` gives the copy of the program otherwise.
fn program_in(folder: &Path) -> PathBuf {
    std::env::current_exe()
        .ok()
        .filter(|exe| exe.parent() == Some(folder))
        .unwrap_or_else(|| folder.join(EXECUTABLE_FILE_NAME))
}

/// `path` as text that can sit between double quotes on a command line.
///
/// A backslash right before the closing quote escapes it, so a drive root such as `E:\` would
/// arrive as `E:"`. A run of trailing backslashes is doubled to prevent that.
fn quoted_text(path: &Path) -> String {
    let text = path.display().to_string();
    let trailing = text.len() - text.trim_end_matches('\\').len();
    format!("{text}{}", "\\".repeat(trailing))
}

/// Waits for Enter when the launch is interactive and prints text, so that a console opened
/// by a double click does not vanish with its message.
///
/// A script, a pipe and `--json` are never interactive, and never wait.
pub fn hold_console(
    loader: &FluentLanguageLoader,
    interactive: bool,
    json: bool,
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) {
    if !interactive || json {
        return;
    }
    let prompt = fl!(loader, "portable-press-enter");
    // Best effort: a closed stream means nobody is there to read or to answer.
    let _ = writeln!(out, "{prompt}");
    let _ = out.flush();
    let mut line = String::new();
    let _ = input.read_line(&mut line);
}

#[cfg(test)]
mod tests {
    use std::fs;

    use winforge_engine::archive::{ARTIFACTS_DIRECTORY, MANIFEST_FILE_NAME};

    use std::path::Path;

    use crate::locale::{build_loader, language_from_args};

    use super::{archive_beside, quoted_text, refuse_archive};

    #[test]
    fn a_manifest_beside_the_executable_is_an_archive() {
        let directory = tempfile::tempdir().unwrap();
        let artifacts = directory.path().join(ARTIFACTS_DIRECTORY);
        fs::create_dir(&artifacts).unwrap();
        fs::write(artifacts.join(MANIFEST_FILE_NAME), "{}").unwrap();
        assert_eq!(
            archive_beside(Some(directory.path())),
            Some(directory.path().to_path_buf())
        );
    }

    #[test]
    fn a_folder_without_a_manifest_is_not_one() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(archive_beside(Some(directory.path())), None);
        assert_eq!(archive_beside(None), None);
    }

    #[test]
    fn a_manifest_that_is_a_folder_is_not_one() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir_all(
            directory
                .path()
                .join(ARTIFACTS_DIRECTORY)
                .join(MANIFEST_FILE_NAME),
        )
        .unwrap();
        assert_eq!(archive_beside(Some(directory.path())), None);
    }

    #[test]
    fn a_trailing_backslash_is_doubled_so_it_does_not_escape_the_closing_quote() {
        assert_eq!(quoted_text(Path::new("E:\\")), "E:\\\\");
        assert_eq!(quoted_text(Path::new("E:\\pack")), "E:\\pack");
    }

    #[test]
    fn the_command_for_a_drive_root_reads_back_as_the_drive_root() {
        let args = [
            std::ffi::OsString::from("winforge"),
            "--language".into(),
            "en".into(),
        ];
        let loader = build_loader(language_from_args(&args));
        let mut text = Vec::new();
        refuse_archive(&loader, Path::new("E:\\"), &mut text).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains("--from \"E:\\\\\""), "{text}");
        assert!(text.contains("\"E:\\winforge.exe\" install"), "{text}");
    }
}
