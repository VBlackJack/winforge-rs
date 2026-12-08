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

//! The process exit codes, so that a script can tell why `winforge` stopped.

use std::process::ExitCode;

/// How a command ended.
#[must_use = "an exit decides the process exit code"]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The command did what was asked.
    Success,
    /// The command failed, or an installation or a removal ended as a problem.
    Failure,
    /// The command line was not understood.
    Usage,
    /// The plan needs administrator rights and the process does not have them.
    NeedsElevation,
    /// Something is left for the user to do by hand, such as an uninstall command to run.
    ManualStep,
    /// The user was asked to confirm and did not.
    Declined,
    /// The plan needs a program this computer does not have, such as winget.
    MissingTool,
    /// The run did not attempt everything it was asked to: an installation that left a resume
    /// state with work in it, or a removal that left entries unattempted. When the run got far
    /// enough to write its output, what is left is named there. A second Ctrl+C ends the
    /// process at once, before any output is written, with this same code.
    Unfinished,
}

impl Exit {
    /// The code the process ends with.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::Failure => 1,
            Self::Usage => 2,
            Self::NeedsElevation => 3,
            Self::ManualStep => 4,
            Self::Declined => 5,
            Self::MissingTool => 6,
            Self::Unfinished => 7,
        }
    }
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        Self::from(exit.code())
    }
}

#[cfg(test)]
mod tests {
    use super::Exit;

    /// Every variant, with a count the compiler holds through an exhaustive match: a new
    /// variant has to be placed here, and so gets a code that is checked.
    fn every_exit() -> [Exit; 8] {
        let all = [
            Exit::Success,
            Exit::Failure,
            Exit::Usage,
            Exit::NeedsElevation,
            Exit::ManualStep,
            Exit::Declined,
            Exit::MissingTool,
            Exit::Unfinished,
        ];
        let covered: std::collections::BTreeSet<usize> = all
            .iter()
            .map(|exit| match exit {
                Exit::Success => 0,
                Exit::Failure => 1,
                Exit::Usage => 2,
                Exit::NeedsElevation => 3,
                Exit::ManualStep => 4,
                Exit::Declined => 5,
                Exit::MissingTool => 6,
                Exit::Unfinished => 7,
            })
            .collect();
        assert_eq!(covered.len(), all.len());
        all
    }

    #[test]
    fn every_exit_has_its_own_code() {
        let all = every_exit();
        let mut codes: Vec<u8> = all.iter().map(|exit| exit.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        assert_eq!(Exit::Success.code(), 0);
    }
}
