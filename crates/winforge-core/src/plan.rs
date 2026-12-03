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

//! What is about to happen, shown before anything happens.
//!
//! A plan is built, shown and only then carried out. Everything the plan will not do is
//! in it too, with the reason: an application already present, one with no source anybody
//! can follow, one whose installer cannot be run without a window. A plan that silently
//! drops what it cannot do teaches the user to distrust it.
//!
//! Downloads run concurrently and installations run one at a time. That is not a tuning
//! choice: a second Windows Installer transaction fails with 1618 while the first holds
//! the `_MSIExecute` mutex, so the concurrency setting applies to the download stage only.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::app::Environment;
use crate::detection::DetectionBlocker;
use crate::ids::{AppId, Priority};
use crate::install::{ExitClass, UnattendedObstacle};
use crate::source::SourceKind;
use crate::version::Version;

/// The identifier a plan and its receipt share.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PlanId(String);

impl PlanId {
    /// Builds the identifier of a plan created at `moment`.
    #[must_use]
    pub fn from_time(moment: Timestamp) -> Self {
        Self(moment.strftime("%Y%m%dT%H%M%SZ").to_string())
    }

    /// Keeps an identifier read back from a file.
    #[must_use]
    pub fn from_text(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for PlanId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Everything a run will do, and everything it will not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// The identifier this plan and its receipt share.
    pub id: PlanId,
    /// When it was built.
    pub created_at: Timestamp,
    /// The computer it was built for.
    pub environment: Environment,
    /// What will be installed, in order.
    pub operations: Vec<Operation>,
    /// What will not be, with the reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedOperation>,
}

impl Plan {
    /// Whether anything at all will be done.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    /// Whether any operation needs elevation, and so whether the run needs it once.
    #[must_use]
    pub fn needs_elevation(&self) -> bool {
        self.operations
            .iter()
            .any(|operation| operation.requires_elevation)
    }

    /// The operations that must run in the user session rather than elevated.
    pub fn per_user_operations(&self) -> impl Iterator<Item = &Operation> {
        self.operations
            .iter()
            .filter(|operation| operation.per_user)
    }
}

/// One application to install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    /// The application.
    pub app_id: AppId,
    /// Its name, so a receipt reads without the catalog.
    pub app_name: String,
    /// The source chosen for it.
    pub source: SourceKind,
    /// What that source knows it by.
    pub source_identifier: String,
    /// Where it comes in the order.
    pub priority: Priority,
    /// Whether it writes outside the user profile.
    pub requires_elevation: bool,
    /// Whether it writes into the profile of whoever runs it, and so must not be
    /// elevated to another account.
    pub per_user: bool,
    /// Why it is in the plan.
    pub reason: OperationReason,
}

/// Why an operation is in a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OperationReason {
    /// The user asked for it.
    Requested,
    /// Another application in the plan needs it.
    RequiredBy {
        /// The application that needs it.
        app_id: AppId,
        /// Why it needs it, from the catalog.
        reason: String,
    },
}

/// One application the plan will not install, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedOperation {
    /// The application.
    pub app_id: AppId,
    /// Why it was left out.
    pub reason: SkipReason,
}

/// Why an application was left out of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkipReason {
    /// It is already on this computer.
    AlreadyPresent {
        /// The version found, when detection could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// No source for it can be carried out today.
    NoSupportedSource,
    /// Its installer cannot be run without a window.
    CannotRunUnattended {
        /// What is in the way.
        obstacle: UnattendedObstacle,
    },
    /// Whether it is present cannot be decided, so installing might duplicate it.
    DetectionUnsupported {
        /// Why detection could not decide.
        reason: DetectionBlocker,
    },
    /// It must not be installed on this kind of computer.
    ExcludedInEnvironment {
        /// The environment that excludes it.
        environment: Environment,
    },
    /// The catalog does not have it.
    NotInCatalog,
}

/// What became of one operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OperationOutcome {
    /// Detection found it afterwards, so it is installed.
    Installed {
        /// The version detection read afterwards, when it could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// Detection found it before anything was run.
    AlreadyPresent {
        /// The version detection read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// Installed, and the computer has to restart for it to finish.
    InstalledPendingRestart {
        /// The version detection read afterwards, when it could read one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<Version>,
    },
    /// The installer reported success and detection still does not find it. Reported as
    /// a failure, because the user asked for an application and has not got one.
    ReportedButNotDetected {
        /// What the installer returned.
        exit_code: i32,
    },
    /// The installer failed.
    Failed {
        /// What its exit code says.
        class: ExitClass,
        /// What it returned, when it ran at all.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        /// What went wrong, in English.
        ///
        /// Deliberately free text and not a typed cause: it carries what an installer, a
        /// package manager or the system said, which is open-ended and loses meaning when
        /// forced into a fixed list. It is the one place where English can still reach a
        /// translated report.
        detail: String,
    },
    /// It was not attempted.
    Skipped {
        /// Why.
        reason: SkipReason,
    },
}

impl OperationOutcome {
    /// Whether the user ended up with the application.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        matches!(
            self,
            Self::Installed { .. }
                | Self::AlreadyPresent { .. }
                | Self::InstalledPendingRestart { .. }
        )
    }

    /// Whether this outcome is worth showing as a problem.
    #[must_use]
    pub const fn is_failure(&self) -> bool {
        matches!(
            self,
            Self::Failed { .. } | Self::ReportedButNotDetected { .. }
        )
    }
}

/// What a run saved so that it can be picked up after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeState {
    /// The plan being carried out.
    pub plan_id: PlanId,
    /// When it stopped.
    pub stopped_at: Timestamp,
    /// Why it stopped.
    pub reason: ResumeReason,
    /// What had already been done, so it is not done twice.
    pub completed: Vec<AppId>,
    /// What is left, in order.
    pub remaining: Vec<AppId>,
}

impl ResumeState {
    /// Whether there is anything to pick up.
    #[must_use]
    pub fn has_work(&self) -> bool {
        !self.remaining.is_empty()
    }
}

/// Why a run stopped before finishing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResumeReason {
    /// An installer started a restart, which takes the session with it.
    RestartStarted {
        /// The application whose installer did it.
        app_id: AppId,
    },
    /// Something stopped the run.
    Interrupted,
}

#[cfg(test)]
mod tests {
    use super::{
        OperationOutcome, Plan, PlanId, ResumeReason, ResumeState, SkipReason, SkippedOperation,
    };
    use crate::app::Environment;
    use crate::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
    use crate::ids::AppId;
    use crate::install::{ExitClass, UnattendedObstacle};
    use crate::version::Version;
    use jiff::Timestamp;

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn empty_plan() -> Plan {
        Plan {
            id: PlanId::from_time(ts("2026-12-02T21:00:00Z")),
            created_at: ts("2026-12-02T21:00:00Z"),
            environment: Environment::PhysicalMachine,
            operations: Vec::new(),
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_plan_identifier_is_the_moment_it_was_built() {
        let plan = empty_plan();
        assert_eq!(plan.id.as_str(), "20261202T210000Z");
        assert!(plan.is_empty());
        assert!(!plan.needs_elevation());
    }

    #[test]
    fn success_reported_without_detection_is_a_failure() {
        let outcome = OperationOutcome::ReportedButNotDetected { exit_code: 0 };
        assert!(!outcome.is_success());
        assert!(outcome.is_failure());
    }

    #[test]
    fn a_pending_restart_still_counts_as_installed() {
        let outcome = OperationOutcome::InstalledPendingRestart {
            version: Some(Version::parse("1.2.3")),
        };
        assert!(outcome.is_success());
        assert!(!outcome.is_failure());
    }

    #[test]
    fn every_typed_skip_reason_round_trips_through_json() {
        let mut reasons: Vec<SkipReason> = UnattendedObstacle::ALL
            .into_iter()
            .map(|obstacle| SkipReason::CannotRunUnattended { obstacle })
            .collect();
        reasons.extend(DetectionObstacle::ALL.into_iter().map(|obstacle| {
            SkipReason::DetectionUnsupported {
                reason: DetectionBlocker::Unsupported { obstacle },
            }
        }));
        reasons.push(SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Failed {
                failure: DetectionFailure::Other {
                    detail: "access denied".to_owned(),
                },
            },
        });
        for reason in reasons {
            let text = serde_json::to_string(&reason).unwrap();
            assert_eq!(serde_json::from_str::<SkipReason>(&text).unwrap(), reason);
        }
    }

    #[test]
    fn the_json_of_a_skip_reason_keeps_its_field_names() {
        let value = serde_json::to_value(SkipReason::CannotRunUnattended {
            obstacle: UnattendedObstacle::ResponseFileRequired,
        })
        .unwrap();
        assert_eq!(value["kind"], "cannot_run_unattended");
        assert_eq!(value["obstacle"], "response_file_required");
        let value = serde_json::to_value(SkipReason::DetectionUnsupported {
            reason: DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::Command,
            },
        })
        .unwrap();
        assert_eq!(value["kind"], "detection_unsupported");
        assert_eq!(value["reason"]["obstacle"], "command");
    }

    #[test]
    fn a_failure_carries_what_the_exit_code_said() {
        let outcome = OperationOutcome::Failed {
            class: ExitClass::UserCancelled,
            exit_code: Some(1602),
            detail: "somebody dismissed the window".to_owned(),
        };
        assert!(outcome.is_failure());
    }

    #[test]
    fn what_is_skipped_is_part_of_the_plan() {
        let mut plan = empty_plan();
        plan.skipped.push(SkippedOperation {
            app_id: AppId::new("windows-sandbox").unwrap(),
            reason: SkipReason::NoSupportedSource,
        });
        assert!(plan.is_empty());
        assert_eq!(plan.skipped.len(), 1);
    }

    #[test]
    fn a_started_restart_leaves_resumable_work() {
        let state = ResumeState {
            plan_id: PlanId::from_text("20261202T210000Z"),
            stopped_at: ts("2026-12-02T21:05:00Z"),
            reason: ResumeReason::RestartStarted {
                app_id: AppId::new("dotnet-sdk").unwrap(),
            },
            completed: vec![AppId::new("firefox").unwrap()],
            remaining: vec![AppId::new("vlc").unwrap()],
        };
        assert!(state.has_work());
    }
}
