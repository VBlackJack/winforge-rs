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

//! The command line of the window, read one way for every option.
//!
//! Every option that takes a value is in one list, so that the value of one is never read as
//! another option, whatever it looks like: a profile path that reads `--start` stays a path,
//! and a digest that reads `--update` stays a digest.

use std::ffi::{OsStr, OsString};

use crate::system::{LANGUAGE_OPTION, PROFILE_OPTION, START_OPTION, THEME_OPTION};

/// The options that are followed by a value.
const VALUED_OPTIONS: [&str; 4] = [PROFILE_OPTION, START_OPTION, LANGUAGE_OPTION, THEME_OPTION];

fn takes_a_value(argument: &OsStr) -> bool {
    VALUED_OPTIONS.into_iter().any(|option| argument == option)
}

/// The value that follows the first `option` of the command line. `None` when the option is
/// not there, or is the last argument.
#[must_use]
pub fn value_of(arguments: impl IntoIterator<Item = OsString>, option: &str) -> Option<OsString> {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if argument == option {
            return arguments.next();
        } else if takes_a_value(&argument) {
            // Whatever follows is that option's value, even when it reads like an option.
            arguments.next();
        }
    }
    None
}

/// Whether `flag`, which has no value, is on the command line.
#[must_use]
pub fn has_flag(arguments: impl IntoIterator<Item = OsString>, flag: &str) -> bool {
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        if takes_a_value(&argument) {
            arguments.next();
        } else if argument == flag {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{VALUED_OPTIONS, has_flag, value_of};
    use crate::system::{PROFILE_OPTION, START_OPTION, UPDATE_OPTION};

    fn line(arguments: &[&str]) -> Vec<OsString> {
        arguments.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_first_occurrence_of_an_option_wins() {
        let twice = line(&[PROFILE_OPTION, "a", PROFILE_OPTION, "b"]);
        assert_eq!(value_of(twice, PROFILE_OPTION), Some(OsString::from("a")));
    }

    #[test]
    fn an_option_with_no_value_after_it_reads_as_absent() {
        assert_eq!(value_of(line(&[START_OPTION]), START_OPTION), None);
        assert_eq!(value_of(line(&[]), START_OPTION), None);
    }

    #[test]
    fn the_value_of_every_valued_option_is_skipped_by_both_readers() {
        for valued in VALUED_OPTIONS {
            for wanted in VALUED_OPTIONS.into_iter().filter(|other| *other != valued) {
                let arguments = line(&[valued, wanted, "value"]);
                assert_eq!(value_of(arguments, wanted), None, "{valued} then {wanted}");
            }
            let arguments = line(&[valued, UPDATE_OPTION]);
            assert!(!has_flag(arguments, UPDATE_OPTION), "{valued}");
        }
    }
}
