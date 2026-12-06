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

//! Every typed cause the core reports has a message in the window, in both languages.
//!
//! This binary holds two tests, and the one that switches the language of the process takes a
//! turn on a private mutex, so that nothing else in the binary can change the language under
//! it. The tests of `i18n.rs` also switch it, and two binaries never share a process. The
//! other test reads the English messages as static text and needs no turn.

mod ftl_text;

use std::collections::BTreeSet;
use std::sync::Mutex;

use ftl_text::message_text;
use winforge_core::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
use winforge_core::install::UnattendedObstacle;
use winforge_gui::i18n::use_language;
use winforge_gui::texts::{
    detection_blocker_cause, detection_failure_cause, detection_obstacle_cause,
    unattended_obstacle_cause,
};

/// One failure per variant. The match has no wildcard and gives each variant an index, so a
/// variant added to the enum stops this file from compiling until the match has an arm for
/// it. That is all the compiler forces: it does not force an entry in the list below, and
/// `VARIANTS` is a hand-written count. The developer who fixes the build by adding an arm to
/// `index` leaves the list and the count as they were, and the set check still passes with the
/// new variant never exercised. Keeping the guard honest takes two steps, the arm and the list
/// entry, and the compiler holds only the first.
/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn every_failure() -> Vec<DetectionFailure> {
    const VARIANTS: usize = 9;
    fn index(failure: &DetectionFailure) -> usize {
        match failure {
            DetectionFailure::NoCandidate => 0,
            DetectionFailure::TooManyWildcards { .. } => 1,
            DetectionFailure::LeavesKnownFolder { .. } => 2,
            DetectionFailure::MissingEnvironment { .. } => 3,
            DetectionFailure::PathUnreadable { .. } => 4,
            DetectionFailure::RegistryUnreadable { .. } => 5,
            DetectionFailure::UnsupportedPlatform => 6,
            DetectionFailure::Other { .. } => 7,
            DetectionFailure::Unknown => 8,
        }
    }
    let failures = vec![
        DetectionFailure::NoCandidate,
        DetectionFailure::TooManyWildcards {
            path: r"Vendor\*\*".to_owned(),
        },
        DetectionFailure::LeavesKnownFolder {
            path: r"..\Vendor".to_owned(),
        },
        DetectionFailure::MissingEnvironment {
            variable: "ProgramData".to_owned(),
        },
        DetectionFailure::PathUnreadable {
            path: r"C:\Vendor".to_owned(),
            detail: "access denied".to_owned(),
        },
        DetectionFailure::RegistryUnreadable {
            key: r"HKLM\SOFTWARE\Vendor".to_owned(),
            detail: "access denied".to_owned(),
        },
        DetectionFailure::UnsupportedPlatform,
        DetectionFailure::Other {
            detail: "the detail as it came".to_owned(),
        },
        DetectionFailure::Unknown,
    ];
    let covered: BTreeSet<usize> = failures.iter().map(index).collect();
    assert_eq!(covered.len(), VARIANTS);
    failures
}

/// Words of the English messages that must not survive into a French sentence.
const ENGLISH_WORDS: [&str; 9] = [
    "cannot",
    "not implemented",
    "needs",
    "the catalog",
    "installer",
    "response file",
    "package manager",
    "without a window",
    "is not set",
];

/// A text that is a real sentence: not empty, not the name of its variant, and with no
/// placeholder left in it.
fn assert_a_sentence(text: &str, variant: &str) {
    assert!(!text.trim().is_empty(), "{variant} renders as nothing");
    assert!(
        !text.contains(variant) && !text.contains('{') && !text.contains('$'),
        "{variant} renders as {text:?}"
    );
}

#[test]
fn every_cause_has_a_message_in_both_languages() {
    let _turn = turn();
    let mut english_texts = Vec::new();
    let mut french_texts = Vec::new();
    for (language, texts) in [("en", &mut english_texts), ("fr", &mut french_texts)] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        for obstacle in DetectionObstacle::ALL {
            let text = detection_obstacle_cause(obstacle);
            assert_a_sentence(&text, &format!("{obstacle:?}"));
            assert_eq!(
                detection_blocker_cause(&DetectionBlocker::Unsupported { obstacle }),
                text
            );
            texts.push((format!("{obstacle:?}"), text));
        }
        // The fallbacks are not rule kinds, so they are not in ALL and are checked on their own.
        let text = detection_obstacle_cause(DetectionObstacle::Unknown);
        assert_a_sentence(&text, "DetectionObstacle::Unknown");
        texts.push(("DetectionObstacle::Unknown".to_owned(), text));
        let text = detection_blocker_cause(&DetectionBlocker::Unknown);
        assert_a_sentence(&text, "DetectionBlocker::Unknown");
        texts.push(("DetectionBlocker::Unknown".to_owned(), text));
        for obstacle in UnattendedObstacle::ALL {
            let text = unattended_obstacle_cause(obstacle);
            assert_a_sentence(&text, &format!("{obstacle:?}"));
            texts.push((format!("{obstacle:?}"), text));
        }
        for failure in every_failure() {
            let text = detection_failure_cause(&failure);
            let debug = format!("{failure:?}");
            let name = debug
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            assert_a_sentence(&text, &name);
            assert_eq!(
                detection_blocker_cause(&DetectionBlocker::Failed {
                    failure: failure.clone()
                }),
                text
            );
            texts.push((name, text));
        }
    }
    use_language("en");

    assert_eq!(english_texts.len(), french_texts.len());
    for ((variant, english), (_, french)) in english_texts.iter().zip(&french_texts) {
        if variant == "Other" {
            // The one variant that shows an untranslated detail, as it came.
            assert_eq!(english, "the detail as it came");
            assert_eq!(french, "the detail as it came");
            continue;
        }
        assert_ne!(english, french, "{variant} is not translated");
        for word in ENGLISH_WORDS {
            assert!(
                !french.contains(word),
                "{word:?} left in the French text of {variant}: {french:?}"
            );
        }
    }
}

/// The English messages of the window. The guard below searches their value side only, never
/// the keys or the comments (see `ftl_text::message_text`). The sweep
/// above reads rendered output, so a word that occurs in no message text is certified by
/// nothing here, but a word that occurs in a message no sweep renders still is: a positive
/// verdict shows the entry matches some English message, not that this sweep reaches it.
const ENGLISH_FTL: &str = include_str!("../i18n/en/winforge-gui.ftl");

#[test]
fn every_english_word_occurs_in_the_english_messages() {
    // The sweep matches case-sensitively, so this check must too: an entry that differs
    // from the message text by its case would scan for nothing.
    let english = message_text(ENGLISH_FTL);
    let vacuous: Vec<&&str> = ENGLISH_WORDS
        .iter()
        .filter(|word| !english.contains(**word))
        .collect();
    assert!(
        vacuous.is_empty(),
        "entries that occur in no English message text, so the sweep never matches them: {vacuous:?}"
    );
}
