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

//! Ctrl+C during a run.
//!
//! The first press asks the run to stop after the operation in progress, an installation
//! or a removal, which is what the window's Stop button does, and says so. The second press
//! means "now" and ends the process at once, with the code of a run that did not complete
//! ([`Exit::Unfinished`]); whatever the run had not yet written down stays unwritten, which is
//! the price of insisting, and nothing is printed.
//!
//! The handler runs on a thread of its own, so what it shares with the run is a
//! process-wide flag. It is installed once per process, on the first run that arms it, and
//! re-armed by every run after that.
//!
//! A command that wants a stop signal does not call [`arm`] itself: it asks a
//! [`StopSource`] held by the session services, so that a test can hand it a signal of its
//! own instead of the process-wide one.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};

use winforge_engine::StopSignal;

use crate::exit::Exit;

/// Whether a stop was asked for during the current run.
static STOP_ASKED: AtomicBool = AtomicBool::new(false);

/// The sentence the first press prints, in the language of the current run.
static NOTICE: Mutex<String> = Mutex::new(String::new());

/// Installs the handler once.
static INSTALL: Once = Once::new();

/// What one press of Ctrl+C means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Nothing was asked yet: stop after the operation in progress.
    First,
    /// A stop was already asked: end now.
    Again,
}

/// Records a press on `flag` and says which one it was.
pub fn register_press(flag: &AtomicBool) -> Press {
    if flag.swap(true, Ordering::SeqCst) {
        Press::Again
    } else {
        Press::First
    }
}

/// Starts listening and returns the flag a run reads to know a stop was asked for.
///
/// `notice` is what the first press says. It is written whole, with its line end, in one
/// call to the error stream, so that it comes out in one piece even while the progress
/// output is being written. A handler that cannot be installed, because the process
/// already has one that is not ours, is logged and the run goes on without Ctrl+C
/// handling.
pub fn arm(notice: String) -> &'static AtomicBool {
    if let Ok(mut held) = NOTICE.lock() {
        *held = notice;
    }
    STOP_ASKED.store(false, Ordering::SeqCst);
    INSTALL.call_once(|| {
        if let Err(error) = ctrlc::set_handler(on_press) {
            log::warn!("cannot listen for Ctrl+C: {error}");
        }
    });
    &STOP_ASKED
}

/// Where a command gets the signal that asks it to stop.
///
/// A command arms it late, after its own question has been answered, so that a press while
/// the question is on screen keeps its usual meaning of ending the program. It is a trait
/// so that a test can hand over a signal that asks for a stop after a chosen number of
/// reads, which the process-wide flag cannot do: it is private, and arming resets it.
pub trait StopSource {
    /// Starts listening and returns the signal to read between two operations. `notice` is
    /// what the first press says.
    fn arm(&self, notice: String) -> Box<dyn StopSignal>;
}

/// The Ctrl+C of this process, which is what every real run uses.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessInterrupt;

impl StopSource for ProcessInterrupt {
    fn arm(&self, notice: String) -> Box<dyn StopSignal> {
        Box::new(ProcessFlag(arm(notice)))
    }
}

/// The process-wide flag as a signal a command can own, because a borrow of the session
/// services could not be held across the calls that need the session mutably.
struct ProcessFlag(&'static AtomicBool);

impl StopSignal for ProcessFlag {
    fn stop_requested(&self) -> bool {
        self.0.stop_requested()
    }
}

fn on_press() {
    match register_press(&STOP_ASKED) {
        Press::First => {
            let mut line = NOTICE.lock().map(|held| held.clone()).unwrap_or_default();
            line.push('\n');
            let mut stream = std::io::stderr().lock();
            // Best effort: a closed stream must not turn a polite stop into a failure.
            let _ = stream.write_all(line.as_bytes());
            let _ = stream.flush();
        }
        Press::Again => std::process::exit(i32::from(Exit::Unfinished.code())),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::{Press, register_press};

    #[test]
    fn the_first_press_asks_and_the_second_means_now() {
        let flag = AtomicBool::new(false);
        assert_eq!(register_press(&flag), Press::First);
        assert!(flag.load(Ordering::SeqCst));
        assert_eq!(register_press(&flag), Press::Again);
        assert_eq!(register_press(&flag), Press::Again);
    }
}
