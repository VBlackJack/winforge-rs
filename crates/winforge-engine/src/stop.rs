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

//! Asking a run to stop.
//!
//! A run is never cut off in the middle of an installation. The caller hands the executor
//! a [`StopSignal`] and the executor looks at it between two operations, so the command
//! line (Ctrl+C) and the window (its Stop button) share one mechanism. The signal is
//! usually set from another thread, which is why it is `Sync` and read through `&self`.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether somebody asked the run to stop.
pub trait StopSignal: Sync {
    /// Whether a stop has been asked for. It stays true once asked.
    fn stop_requested(&self) -> bool;
}

impl StopSignal for AtomicBool {
    fn stop_requested(&self) -> bool {
        self.load(Ordering::SeqCst)
    }
}

/// The signal of a caller that never stops a run: tests, and anything with nothing to pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunsToTheEnd;

impl StopSignal for RunsToTheEnd {
    fn stop_requested(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{RunsToTheEnd, StopSignal};

    #[test]
    fn an_atomic_flag_reports_what_was_stored() {
        let flag = AtomicBool::new(false);
        assert!(!flag.stop_requested());
        flag.store(true, Ordering::SeqCst);
        assert!(flag.stop_requested());
    }

    #[test]
    fn a_run_to_the_end_never_asks() {
        assert!(!RunsToTheEnd.stop_requested());
    }
}
