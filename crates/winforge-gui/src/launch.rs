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

use std::path::{Path, PathBuf};

use winforge_core::catalog::Catalog;
use winforge_core::plan::PlanId;

use winforge_engine::{EngineCause, MissingTool};

use crate::machine::ShellFailure;
use crate::model::{
    PROFILE_FILE, ProfileChoice, ProfileOrigin, ProfileProblem, SaveFailure, read_profile_file,
};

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
    /// update run, so the banner only says so and names the command that finishes it.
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

/// Why this program could not start itself again with administrator permission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevationFailure {
    /// The selection to hand to the new copy could not be written.
    NotWritten(SaveFailure),
    /// The shell could not start the new copy.
    Shell(ShellFailure),
}
