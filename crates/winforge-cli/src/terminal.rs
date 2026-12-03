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

//! The three streams a command talks through, held together so that a test can supply its
//! own.
//!
//! Results go to the output. Narration, which is everything a person reads while the
//! program works, goes to the output too, except with `--json`: then the output carries
//! the JSON and nothing else, and the narration moves to the error stream.

use std::io::{BufRead, Write};

use crate::error::CliError;

/// Output, error stream and input.
pub struct Terminal<'a> {
    out: &'a mut (dyn Write + Send),
    err: &'a mut (dyn Write + Send),
    input: &'a mut dyn BufRead,
    json: bool,
}

impl<'a> Terminal<'a> {
    /// Holds the streams. With `json`, narration is written to `err`.
    pub fn new(
        out: &'a mut (dyn Write + Send),
        err: &'a mut (dyn Write + Send),
        input: &'a mut dyn BufRead,
        json: bool,
    ) -> Self {
        Self {
            out,
            err,
            input,
            json,
        }
    }

    /// Writes a result, one line per call, to the output.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Output`] when the output cannot be written.
    pub fn data(&mut self, text: &str) -> Result<(), CliError> {
        writeln!(self.out, "{text}").map_err(CliError::Output)
    }

    /// Writes a line a person reads. See the module documentation for where it goes.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Output`] when the stream cannot be written.
    pub fn say(&mut self, text: &str) -> Result<(), CliError> {
        writeln!(self.narration(), "{text}").map_err(CliError::Output)
    }

    /// Writes a line to the error stream, whatever the mode.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Output`] when the stream cannot be written.
    pub fn problem(&mut self, text: &str) -> Result<(), CliError> {
        writeln!(self.err, "{text}").map_err(CliError::Output)
    }

    /// The stream narration goes to.
    pub fn narration(&mut self) -> &mut (dyn Write + Send) {
        if self.json {
            &mut *self.err
        } else {
            &mut *self.out
        }
    }

    /// Writes `prompt` without a line break and reads one line of the answer.
    ///
    /// Returns `None` when there is no input to read, which a caller treats as a refusal:
    /// a script that did not pass `--yes` must not install by accident. An input that
    /// cannot be read is treated the same as no input.
    ///
    /// # Errors
    ///
    /// Returns [`CliError::Output`] when the prompt cannot be written.
    pub fn ask(&mut self, prompt: &str) -> Result<Option<String>, CliError> {
        let stream = self.narration();
        write!(stream, "{prompt} ").map_err(CliError::Output)?;
        stream.flush().map_err(CliError::Output)?;
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => Ok(None),
            Ok(_) => Ok(Some(line.trim().to_owned())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::Terminal;

    #[test]
    fn narration_moves_to_the_error_stream_with_json() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = Cursor::new(Vec::new());
        {
            let mut terminal = Terminal::new(&mut out, &mut err, &mut input, true);
            terminal.data("{}").unwrap();
            terminal.say("hello").unwrap();
        }
        assert_eq!(String::from_utf8(out).unwrap(), "{}\n");
        assert_eq!(String::from_utf8(err).unwrap(), "hello\n");
    }

    #[test]
    fn no_input_is_no_answer() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = Cursor::new(Vec::new());
        let mut terminal = Terminal::new(&mut out, &mut err, &mut input, false);
        assert_eq!(terminal.ask("Sure?").unwrap(), None);
    }

    #[test]
    fn an_answer_is_trimmed() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = Cursor::new(b"  yes \r\n".to_vec());
        let mut terminal = Terminal::new(&mut out, &mut err, &mut input, false);
        assert_eq!(terminal.ask("Sure?").unwrap(), Some("yes".to_owned()));
    }
}
