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

//! How the window opens: on the plan, when it was handed a profile; on the applications
//! otherwise.
//!
//! This is the gesture the product is sold on. Somebody receives a folder holding
//! `winforge.exe` and `profile.toml`, double clicks the executable, and sees what is about to be
//! installed. The profile is read with [`winforge_core::catalog::toml_io::read_profile`], the
//! core function that does not require the file's name to match the name it declares: the file
//! is always called `profile.toml` and declares whatever its author called the selection.
//!
//! # The seam
//!
//! The folder to look in is an argument, never read from the process here. [`Launch::read`]
//! takes `Option<&Path>`; the real executable's folder is read once, in [`crate::run`], and a
//! test passes a folder of its own. A profile named on the command line with
//! [`crate::system::PROFILE_OPTION`] takes the same road, which is how the copy of the program
//! restarted with administrator permission receives the selection.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use winforge_core::catalog::Catalog;
use winforge_core::plan::PlanId;

use winforge_engine::{EngineCause, MissingTool};

use crate::arguments::has_flag;
use crate::machine::ShellFailure;
use crate::model::{
    PROFILE_FILE, ProfileChoice, ProfileOrigin, ProfileProblem, SaveFailure, StoreFailure,
    read_profile_file,
};
use crate::system::UPDATE_OPTION;

/// What there was to open on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// No profile was handed over: open on the applications.
    Absent,
    /// A profile was handed over and is usable: open on its plan.
    Portable(ProfileChoice),
    /// A profile was there and could not be used. Open on the applications and say why: a
    /// profile that is silently ignored looks like a program that does nothing.
    Rejected(Banner),
}

impl Launch {
    /// Looks for a profile: the one named by `argument`, else `profile.toml` in `directory`.
    #[must_use]
    pub fn read(directory: Option<&Path>, argument: Option<&Path>, catalog: &Catalog) -> Self {
        let path = match (argument, directory) {
            (Some(path), _) => path.to_path_buf(),
            (None, Some(directory)) => {
                let beside = directory.join(PROFILE_FILE);
                if !beside.is_file() {
                    return Self::Absent;
                }
                beside
            }
            (None, None) => return Self::Absent,
        };
        match read_profile_file(&path, catalog, ProfileOrigin::Portable) {
            Ok(choice) => Self::Portable(choice),
            Err(problem) => Self::Rejected(Banner::ProfileRejected { path, problem }),
        }
    }
}

/// Whether `--update` is on the command line.
///
/// The flag has no value, and the value of another option is never the flag: a file or a
/// digest that reads like it is skipped, as every reader of the command line skips it.
#[must_use]
pub fn update_requested(arguments: impl IntoIterator<Item = OsString>) -> bool {
    has_flag(arguments, UPDATE_OPTION)
}

/// Whether this window is a relay copy, the one another window started to carry out a plan:
/// it was handed both a profile and the digest of the approved plan.
///
/// A relay copy neither reads nor writes the preferences. There is no elevation term, on
/// purpose: the elevation check answers false when it cannot tell, and a doubt must lead to
/// not reading and not writing.
#[must_use]
pub const fn is_relay_copy(profile: Option<&Path>, digest: Option<&str>) -> bool {
    profile.is_some() && digest.is_some()
}

/// Whether the update flag is acted on.
///
/// Only the elevated copy the relaunch started is told to build a plan of updates: it was
/// given a profile and the digest of the approved plan, and it holds elevation. Anything else
/// that carries the flag (a hand-typed command, a copy that did not obtain elevation) is
/// opened as a window always is, on the applications or on the profile's installation plan, so
/// that the flag alone can neither start a run nor ask for the administrator prompt again.
#[must_use]
pub const fn update_honoured(
    requested: bool,
    profile: Option<&Path>,
    digest: Option<&str>,
    elevated: bool,
) -> bool {
    requested && profile.is_some() && digest.is_some() && elevated
}

/// A message above the page, which stays until the person leaves the place it concerns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    /// The profile handed over could not be used.
    ProfileRejected {
        /// The file.
        path: PathBuf,
        /// Why.
        problem: ProfileProblem,
    },
    /// The selection handed to a relay copy could not be used, so the plan the person
    /// approved was not carried out.
    HandoffRefused {
        /// The temporary file the selection was handed over in.
        path: PathBuf,
        /// Why.
        problem: ProfileProblem,
    },
    /// A run that a restart interrupted is waiting to be picked up.
    ResumeAvailable {
        /// The plan that was interrupted.
        plan_id: PlanId,
        /// How many applications are left.
        count: usize,
        /// How many other saved states could not be read, and so are not offered. The offer
        /// says so rather than hiding the damage behind the one thing that can be acted on.
        damaged: usize,
        /// The folder the saved states are kept in, so that the damage said beside the offer
        /// can be reached.
        folder: PathBuf,
    },
    /// Saved states are there and none of them could be read, so nothing can be offered. A
    /// window that said nothing here would let an interrupted run be forgotten unseen.
    ResumeDamaged {
        /// The folder the saved states are kept in.
        folder: PathBuf,
        /// How many saved states could not be read.
        count: usize,
        /// Why the first of them could not be read. The cause names the file.
        cause: EngineCause,
    },
    /// A saved run that was updating applications is waiting. This window cannot continue an
    /// update run, so the banner only says so and names the command that updates what is left.
    UpdateResumeUnsupported {
        /// The plan that was interrupted.
        plan_id: PlanId,
        /// The applications left, as the identifiers to type after `winforge update`.
        ids: String,
        /// How many applications are left.
        count: usize,
        /// How many other saved states could not be read, said beside the notice as the
        /// offer says it.
        damaged: usize,
        /// The folder the saved states are kept in, so that the damage said beside the notice
        /// can be reached.
        folder: PathBuf,
    },
    /// The selection was saved to this file.
    ProfileSaved(PathBuf),
    /// The selection could not be saved.
    ProfileSaveFailed(SaveFailure),
    /// A saved profile was rewritten from the ticks.
    ProfileUpdated(String),
    /// A saved profile was given another name.
    ProfileRenamed {
        /// The name it had.
        from: String,
        /// The name it has.
        to: String,
    },
    /// A saved profile was deleted.
    ProfileDeleted(String),
    /// Something done to a saved profile was refused or failed.
    ProfileStoreFailed(StoreFailure),
    /// A file or a folder could not be opened. This is the notice only when no other banner is
    /// up: a refusal met from a banner is said beside it, never in its place.
    OpenFailed(ShellFailure),
    /// The administrator prompt was declined or could not be shown.
    ElevationFailed(ElevationFailure),
    /// The administrator copy rebuilt a plan that is not the one that was approved, so it
    /// started nothing.
    PlanChangedSinceApproval,
    /// The plan needs a tool this computer lacks, so nothing was started and no administrator
    /// prompt was shown.
    ToolsMissing {
        /// Each missing tool with the applications that need it.
        missing: Vec<MissingTool>,
        /// The identifiers of the plan's applications, space-separated, for the command that
        /// installs the tool and then these applications.
        ids: String,
    },
}

impl Banner {
    /// This banner as a window says it: in a relay copy, see [`is_relay_copy`], a profile
    /// that could not be used is the handoff of an approved plan that failed, not a file the
    /// person chose.
    pub(crate) fn in_window(self, relay_copy: bool) -> Self {
        match self {
            Self::ProfileRejected { path, problem } if relay_copy => {
                Self::HandoffRefused { path, problem }
            }
            other => other,
        }
    }
}

/// Why this program could not start itself again with administrator permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevationFailure {
    /// The selection to hand to the new copy could not be written.
    NotWritten(SaveFailure),
    /// The shell could not start the new copy.
    Shell(ShellFailure),
}

/// Why a saved run the person does not want offered again could not be set aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgetFailure {
    /// Another run holds the run lock, and the saved states are its own until it ends.
    AnotherRun,
    /// The lock could not be tried, or the file of the state could not be renamed.
    NotSetAside(EngineCause),
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::Path;

    use super::{update_honoured, update_requested};

    fn read(arguments: &[&str]) -> bool {
        update_requested(arguments.iter().map(OsString::from))
    }

    #[test]
    fn the_flag_is_read_wherever_it_stands_among_the_options() {
        assert!(read(&["--profile", "a.toml", "--start", "abc", "--update"]));
        assert!(read(&["--update", "--profile", "a.toml", "--start", "abc"]));
        assert!(!read(&["--profile", "a.toml", "--start", "abc"]));
        assert!(!read(&[]));
    }

    #[test]
    fn the_flag_given_as_a_value_is_that_value() {
        assert!(!read(&["--profile", "--update"]));
        assert!(!read(&["--start", "--update"]));
        assert!(read(&["--profile", "--update", "--update"]));
    }

    #[test]
    fn update_without_start_or_unelevated_is_ignored() {
        let profile = Some(Path::new("selection.toml"));
        let digest = Some("abc");
        assert!(update_honoured(true, profile, digest, true));
        assert!(
            !update_honoured(true, profile, None, true),
            "without --start the flag is ignored"
        );
        assert!(
            !update_honoured(true, None, digest, true),
            "without a profile there is nothing to update from"
        );
        assert!(
            !update_honoured(true, profile, digest, false),
            "a copy that did not obtain elevation ignores it"
        );
        assert!(
            !update_honoured(false, profile, digest, true),
            "and nothing is asked when it was not given"
        );
    }
}
