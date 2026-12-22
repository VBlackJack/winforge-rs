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

//! One name and one phrase, over both interfaces and both languages.
//!
//! The product is `WinForge` wherever it is named, in lower case only inside a command or a
//! file name, and the permission Windows asks for is "administrator permission" everywhere. The
//! guard reads the four message files and the two READMEs, and says which line breaks a rule.

use std::fs;
use std::path::PathBuf;

/// The message files of both interfaces.
const MESSAGE_FILES: [&str; 4] = [
    "crates/winforge-cli/i18n/en/winforge-cli.ftl",
    "crates/winforge-cli/i18n/fr/winforge-cli.ftl",
    "crates/winforge-gui/i18n/en/winforge-gui.ftl",
    "crates/winforge-gui/i18n/fr/winforge-gui.ftl",
];

/// The READMEs, each with the message file of the command line in its language.
const READMES: [(&str, &str); 2] = [
    ("README.md", MESSAGE_FILES[0]),
    ("README.fr.md", MESSAGE_FILES[1]),
];

/// The wordings that "administrator permission" replaced.
const OLD_PHRASES: [&str; 3] = [
    "administrator rights",
    "droits d'administrateur",
    "droits administrateur",
];

/// The name as a command and a file name spell it.
const COMMAND_NAME: &str = "winforge";

fn read(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The lines of a message file that a person can be shown, numbered: all but the comments.
fn value_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.starts_with('#'))
        .map(|(index, line)| (index + 1, line))
}

/// Whether every lower-case name in `line` is part of a command or of a file name: it opens a
/// quoted command, follows the words that introduce one, or names a program file.
fn names_the_product_properly(line: &str) -> bool {
    line.match_indices(COMMAND_NAME).all(|(at, _)| {
        let before = &line[..at];
        let after = &line[at + COMMAND_NAME.len()..];
        ["\"", "run: ", "lancez : "]
            .iter()
            .any(|lead| before.ends_with(lead))
            || [".exe", "-gui"].iter().any(|tail| after.starts_with(tail))
    })
}

/// The prose of a README: without its title, which is the name of the repository, its fenced
/// blocks, its code spans and its addresses.
fn prose(text: &str) -> String {
    let mut fenced = false;
    let mut kept = String::new();
    for line in text.lines().skip(1) {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            kept.push_str(line);
        }
        kept.push('\n');
    }
    // Every other piece between backticks is a code span.
    let outside: String = kept.split('`').step_by(2).collect();
    outside
        .split("https://")
        .enumerate()
        .map(|(index, piece)| {
            if index == 0 {
                piece
            } else {
                piece
                    .find(|character: char| character == ')' || character.is_whitespace())
                    .map_or("", |end| &piece[end..])
            }
        })
        .collect()
}

#[test]
fn the_product_is_written_with_its_capitals_outside_commands_and_file_names() {
    for file in MESSAGE_FILES {
        let text = read(file);
        let messages = value_lines(&text)
            .filter(|(_, line)| {
                line.split_once(" =").is_some_and(|(key, _)| {
                    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
            })
            .count();
        assert!(messages > 0, "no message was read from {file}");
        for (number, line) in value_lines(&text) {
            assert!(names_the_product_properly(line), "{file}:{number}: {line}");
        }
    }
    for (file, _) in READMES {
        let text = prose(&read(file));
        assert!(text.contains("WinForge"), "no prose was read from {file}");
        for line in text.lines() {
            let repository = line.replace("winforge-rs", "");
            assert!(names_the_product_properly(&repository), "{file}: {line}");
        }
    }
}

#[test]
fn the_permission_has_one_name() {
    let readmes = READMES.map(|(file, _)| file);
    for file in MESSAGE_FILES.iter().chain(&readmes) {
        let text = read(file);
        // A heading of a README opens with the sign a comment of a message file opens with.
        let lines: Vec<(usize, &str)> = if readmes.contains(file) {
            (1..).zip(text.lines()).collect()
        } else {
            value_lines(&text).collect()
        };
        assert!(!lines.is_empty(), "nothing was read from {file}");
        for (number, line) in lines {
            let lower = line.to_lowercase();
            for phrase in OLD_PHRASES {
                assert!(!lower.contains(phrase), "{file}:{number}: {line}");
            }
        }
    }
}

#[test]
fn the_readmes_give_exit_code_3_the_sentence_the_help_gives_it() {
    for (readme, messages) in READMES {
        let messages = read(messages);
        let help = value_lines(&messages)
            .find_map(|(_, line)| line.trim_start().strip_prefix("3  "))
            .expect("the help lists exit code 3");
        let row = format!("| 3 | {} |", help.trim_end());
        assert!(
            read(readme).lines().any(|line| line == row),
            "{readme} does not hold: {row}"
        );
    }
}
