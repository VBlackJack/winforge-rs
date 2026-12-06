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

//! The message text of a Fluent file, without its keys and its comments.
//!
//! The guards of the word lists search this and not the file read whole: a word that occurs
//! only in a key name (`cause-detection-path-unreadable`) or in a comment is not a word any
//! message says, so it must not certify a list entry.
//!
//! One way remains to certify something no message says: `[variant]` selector lines are kept
//! whole, so the bare variant names (`0`, `1`, `one`, `other`, as in `*[other]`) enter the
//! haystack as words. No list entry equals one today, but an entry `"other"` or `"one"` added
//! later would be certified by Fluent syntax and not by any message. The `.ftl` files of this
//! repository use only the variants `[0]`, `[1]`, `[one]` and `*[other]`.
//!
//! This file has a twin: the same two functions live in the test module of
//! `crates/winforge-cli/src/render.rs`. Fix a parsing bug in both.

/// The message text of a Fluent file and nothing else: comment lines are dropped, a line that
/// defines a message or an attribute keeps only what follows its first `=`, and continuation
/// and `[variant]` selector lines are kept whole.
pub fn message_text(ftl: &str) -> String {
    let mut text = String::new();
    for line in ftl.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        text.push_str(definition_value(trimmed).unwrap_or(line));
        text.push('\n');
    }
    text
}

/// What follows the first `=` when the line has the shape `token = value`, where the token may
/// start with `.` (an attribute) or `-` (a term) and is otherwise ASCII alphanumerics, `-` and
/// `_`; `None` otherwise. It cannot tell a definition from a continuation line inside a
/// multiline pattern: a continuation reading `Ratio=1` would lose `Ratio`. Nothing in this
/// repository has such a line today, so that case is latent. Neither attribute lines nor term
/// lines occur in the `.ftl` files here yet, so that handling is untested, kept because Fluent
/// allows both.
fn definition_value(trimmed: &str) -> Option<&str> {
    let name = trimmed.strip_prefix(['.', '-']).unwrap_or(trimmed);
    let end = name
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(name.len());
    if end == 0 {
        return None;
    }
    name[end..].trim_start().strip_prefix('=')
}
