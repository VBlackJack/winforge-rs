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

//! What closing the window means while a run is going.
//!
//! The window does not exit on its own when it is asked to close. With nothing running it
//! closes at once. With a run going, the first request acts as Cancel and also asks the worker
//! to save what is left as an interrupted run, so that the person can pick it up again; the
//! window then closes by itself when the run has ended. A second request quits at once, which
//! leaves the installation in progress to the system: the run lock is released with the
//! process and no resume state is written for what was left.
//!
//! There is no dialog: a question on the way out is one more thing to answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iced::{Task, window};

use crate::app::{App, Message, RunState};

/// What to do with a request to close the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseStep {
    /// Close the window now.
    Close(window::Id),
    /// Stop after the installation in progress, save what is left, and close when it ends.
    StopThenClose,
}

/// The state of a close that waits for the run to end.
#[derive(Debug, Default)]
pub struct Closing {
    /// Raised to ask the worker to save what is left when it stops.
    save_remaining: Arc<AtomicBool>,
    /// The window to close once the run has ended, once it was asked to close mid-run.
    pending: Option<window::Id>,
}

impl Closing {
    /// A flag for the run about to start, lowered, that [`Closing::request`] raises.
    pub fn begin_run(&mut self) -> Arc<AtomicBool> {
        self.save_remaining = Arc::new(AtomicBool::new(false));
        self.pending = None;
        Arc::clone(&self.save_remaining)
    }

    /// Reads a request to close `window`, while a run is going or not.
    ///
    /// The first request during a run is [`CloseStep::StopThenClose`]; the second, and any
    /// request with no run going, closes at once.
    pub fn request(&mut self, window: window::Id, running: bool) -> CloseStep {
        if !running || self.pending.is_some() {
            return CloseStep::Close(window);
        }
        self.save_remaining.store(true, Ordering::SeqCst);
        self.pending = Some(window);
        CloseStep::StopThenClose
    }

    /// Whether the window waits for the run to end before it closes.
    #[must_use]
    pub const fn is_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// The window to close now that the run has ended, if it was asked to close.
    pub fn run_ended(&mut self) -> Option<window::Id> {
        self.pending.take()
    }
}

impl App {
    /// Reads a request to close `window`: see the module documentation.
    pub(crate) fn close_requested(&mut self, window: window::Id) -> Task<Message> {
        let running = self.run.as_ref().is_some_and(RunState::is_running);
        match self.closing.request(window, running) {
            CloseStep::Close(id) => window::close(id),
            CloseStep::StopThenClose => {
                if let Some(run) = self.run.as_mut() {
                    run.cancel.store(true, Ordering::SeqCst);
                    run.cancel_requested = true;
                }
                // The window now says it will close by itself.
                self.show_head()
            }
        }
    }

    /// Closes the window that was asked to close during a run, once that run has ended.
    pub(crate) fn close_if_run_ended(&mut self) -> Task<Message> {
        let ended = self.run.as_ref().is_some_and(|run| !run.is_running());
        match ended.then(|| self.closing.run_ended()).flatten() {
            Some(id) => window::close(id),
            None => Task::none(),
        }
    }

    /// Whether the window will close by itself when the run in progress ends.
    #[must_use]
    pub fn is_closing(&self) -> bool {
        self.closing.is_pending()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_idle_window_closes_at_once() {
        let id = window::Id::unique();
        let mut closing = Closing::default();
        assert_eq!(closing.request(id, false), CloseStep::Close(id));
        assert!(!closing.is_pending());
    }

    #[test]
    fn the_first_request_mid_run_stops_and_the_second_quits() {
        let id = window::Id::unique();
        let mut closing = Closing::default();
        let save = closing.begin_run();
        assert!(!save.load(Ordering::SeqCst));
        assert_eq!(closing.request(id, true), CloseStep::StopThenClose);
        assert!(save.load(Ordering::SeqCst));
        assert!(closing.is_pending());
        assert_eq!(closing.request(id, true), CloseStep::Close(id));
    }

    #[test]
    fn the_end_of_the_run_gives_the_window_back_once() {
        let id = window::Id::unique();
        let mut closing = Closing::default();
        closing.begin_run();
        closing.request(id, true);
        assert_eq!(closing.run_ended(), Some(id));
        assert_eq!(closing.run_ended(), None);
    }

    #[test]
    fn a_new_run_forgets_an_old_request() {
        let id = window::Id::unique();
        let mut closing = Closing::default();
        let first = closing.begin_run();
        closing.request(id, true);
        let second = closing.begin_run();
        assert!(first.load(Ordering::SeqCst));
        assert!(!second.load(Ordering::SeqCst));
        assert!(!closing.is_pending());
    }
}
