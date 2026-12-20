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

//! Every skip reason has a sentence in the window, in both languages.
//!
//! The list comes from `SkipReason::all()`, which the command line test walks too, so a
//! twelfth reason forces both interfaces at once.
//!
//! Unlike the command line, all 11 window sentences are standalone: none interpolates a
//! clause that is itself translated, so the differential assertion (the French differs from
//! the English) is fully effective here, and the word list is a second net.
//!
//! This binary holds two tests, and the one that switches the language of the process takes a
//! turn on a private mutex, so that nothing else in the binary can change the language under
//! it. The tests of `i18n.rs` also switch it, and two binaries never share a process. The
//! other test checks a static word list and needs no turn.

mod ftl_text;

use std::sync::Mutex;

use ftl_text::message_text;
use winforge_core::plan::SkipReason;
use winforge_gui::i18n::use_language;
use winforge_gui::texts::skip_reason;

/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Words of the English sentences that must not survive into a French sentence.
const ENGLISH_WORDS: [&str; 9] = [
    "Already installed",
    "cannot run",
    "without a window",
    "not in the catalog",
    "No update",
    "disagreement",
    "does not find",
    "read a reason",
    "it does not know",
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
fn every_skip_reason_has_a_sentence_in_both_languages() {
    let _turn = turn();
    let reasons = SkipReason::all();
    let mut english_texts = Vec::new();
    let mut french_texts = Vec::new();
    for (language, texts) in [("en", &mut english_texts), ("fr", &mut french_texts)] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        for reason in &reasons {
            let debug = format!("{reason:?}");
            let name = debug
                .split([' ', '{'])
                .next()
                .unwrap_or_default()
                .to_owned();
            let text = skip_reason(reason);
            assert_a_sentence(&text, &name);
            texts.push((debug, text));
        }
    }
    use_language("en");

    assert_eq!(english_texts.len(), reasons.len());
    assert_eq!(english_texts.len(), french_texts.len());
    for ((variant, english), (_, french)) in english_texts.iter().zip(&french_texts) {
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
