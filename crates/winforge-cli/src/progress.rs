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

//! What is said while installers download.
//!
//! Only what was measured is shown. When the server announced a length the line says a
//! percentage of it; when it did not, the line says the bytes received and no percentage,
//! because a bar that moves toward a total nobody knows is a guess drawn as a fact.
//!
//! Several downloads run at once and the terminal may be a pipe, so there is no line that
//! is rewritten in place: each report is a line of its own, and a download reports only
//! when it has moved a whole step, which keeps a large file from printing thousands.

use std::collections::BTreeMap;

use winforge_core::ids::AppId;

/// A percentage is reported each time it crosses a multiple of this.
pub const PERCENT_STEP: u64 = 10;
/// Bytes are reported each time the count crosses a multiple of this, when there is no
/// total to take a percentage of.
pub const BYTES_STEP: u64 = 5 * 1024 * 1024;

/// What one report says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// A share of a length the server announced.
    Percent {
        /// Bytes received.
        done: u64,
        /// The announced length.
        total: u64,
        /// `done` as a whole percentage of `total`, never above 100.
        percent: u64,
    },
    /// Bytes received from a server that announced no length.
    Bytes {
        /// Bytes received.
        done: u64,
    },
}

/// Decides when a download has moved far enough to be worth a line.
#[derive(Debug, Default)]
pub struct ProgressTracker {
    last_step: BTreeMap<AppId, u64>,
}

impl ProgressTracker {
    /// An empty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes one measurement, and returns a report when it crossed a step the download had
    /// not reported yet.
    pub fn observe(&mut self, app_id: &AppId, done: u64, total: Option<u64>) -> Option<Report> {
        let (step, report) = match total {
            Some(total) if total > 0 => {
                let percent = (done.saturating_mul(100) / total).min(100);
                (
                    percent / PERCENT_STEP,
                    Report::Percent {
                        done,
                        total,
                        percent,
                    },
                )
            }
            _ => (done / BYTES_STEP, Report::Bytes { done }),
        };
        if step == 0 {
            return None;
        }
        match self.last_step.get(app_id) {
            Some(last) if *last >= step => None,
            _ => {
                self.last_step.insert(app_id.clone(), step);
                Some(report)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::ids::AppId;

    use super::{BYTES_STEP, ProgressTracker, Report};

    fn id() -> AppId {
        AppId::new("vlc").unwrap()
    }

    #[test]
    fn a_known_length_is_reported_as_a_percentage_once_per_step() {
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.observe(&id(), 5, Some(100)), None);
        assert_eq!(
            tracker.observe(&id(), 10, Some(100)),
            Some(Report::Percent {
                done: 10,
                total: 100,
                percent: 10
            })
        );
        assert_eq!(tracker.observe(&id(), 15, Some(100)), None);
        assert!(matches!(
            tracker.observe(&id(), 30, Some(100)),
            Some(Report::Percent { percent: 30, .. })
        ));
    }

    #[test]
    fn an_unknown_length_is_reported_as_bytes_and_never_as_a_percentage() {
        let mut tracker = ProgressTracker::new();
        assert_eq!(tracker.observe(&id(), BYTES_STEP - 1, None), None);
        assert_eq!(
            tracker.observe(&id(), BYTES_STEP, None),
            Some(Report::Bytes { done: BYTES_STEP })
        );
        assert_eq!(tracker.observe(&id(), BYTES_STEP + 1, None), None);
    }

    #[test]
    fn a_zero_length_is_treated_as_unknown() {
        let mut tracker = ProgressTracker::new();
        assert_eq!(
            tracker.observe(&id(), BYTES_STEP, Some(0)),
            Some(Report::Bytes { done: BYTES_STEP })
        );
    }

    #[test]
    fn more_bytes_than_announced_never_passes_one_hundred_percent() {
        let mut tracker = ProgressTracker::new();
        assert!(matches!(
            tracker.observe(&id(), 500, Some(100)),
            Some(Report::Percent { percent: 100, .. })
        ));
    }

    #[test]
    fn each_download_is_tracked_on_its_own() {
        let mut tracker = ProgressTracker::new();
        let other = AppId::new("7-zip").unwrap();
        assert!(tracker.observe(&id(), 50, Some(100)).is_some());
        assert!(tracker.observe(&other, 50, Some(100)).is_some());
    }
}
