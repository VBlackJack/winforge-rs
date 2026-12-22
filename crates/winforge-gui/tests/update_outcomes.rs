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

//! What the window says about the outcome of an update, in both languages.
//!
//! The language is process-wide, so each test that switches it takes a turn on a private mutex,
//! and nothing else in this file's process can change it under it. The test of the run counters
//! renders nothing, so it needs no turn. The sentence for a check that gave no answer is pinned
//! here too.

use std::sync::Mutex;

use winforge_core::detection::{DetectionBlocker, DetectionFailure, DetectionObstacle};
use winforge_core::plan::OperationOutcome;
use winforge_core::version::Version;
use winforge_engine::UpdateCheckError;
use winforge_gui::i18n::use_language;
use winforge_gui::texts::{outcome_detail, outcome_word, update_check_failure};

/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn v(text: &str) -> Version {
    Version::parse(text)
}

/// A text a sentence must name, in English and in French. Most are versions, which read the
/// same in both languages; a translated cause does not.
type Phrase = (&'static str, &'static str);

/// The cause of a Windows optional feature that detection cannot look at, as the window
/// words it in each language.
const WINDOWS_FEATURE_CAUSE: Phrase = (
    "Detection of a Windows optional feature",
    "La détection d'une fonctionnalité facultative de Windows",
);

/// A text that reads the same in both languages.
fn same(text: &'static str) -> Phrase {
    (text, text)
}

/// Every update outcome, with the texts its sentence must name.
fn outcomes() -> Vec<(OperationOutcome, Vec<Phrase>)> {
    let mut all = verdict_outcomes();
    all.extend(unverified_outcomes());
    all
}

/// The outcomes that carry a verdict, a failure or a success.
fn verdict_outcomes() -> Vec<(OperationOutcome, Vec<Phrase>)> {
    vec![
        (
            OperationOutcome::Updated {
                from: v("1.0"),
                to: v("2.0"),
            },
            vec![same("1.0"), same("2.0")],
        ),
        (
            OperationOutcome::UpdatedPendingRestart {
                before: Some(v("1.5")),
                after: Some(v("1.6")),
            },
            vec![same("1.5"), same("1.6")],
        ),
        (
            OperationOutcome::UpdatedPendingRestart {
                before: None,
                after: None,
            },
            vec![],
        ),
        (
            OperationOutcome::UpdatedPendingRestart {
                before: Some(v("1.7")),
                after: None,
            },
            vec![same("1.7")],
        ),
        (
            OperationOutcome::UpdatedPendingRestart {
                before: None,
                after: Some(v("1.8")),
            },
            vec![same("1.8")],
        ),
        (
            OperationOutcome::UpdatedPendingRestart {
                before: Some(v("1.9")),
                after: Some(v("1.9")),
            },
            vec![same("1.9")],
        ),
        (
            OperationOutcome::UpdateDidNotMove {
                before: v("3.1"),
                after: v("3.1.0"),
            },
            vec![same("3.1"), same("3.1.0")],
        ),
        (
            OperationOutcome::UpdatedButNotDetected { before: None },
            vec![],
        ),
        (
            OperationOutcome::UpdatedButNotDetected {
                before: Some(v("9.1")),
            },
            vec![same("9.1")],
        ),
        (
            OperationOutcome::UpdateMovedBackwards {
                from: v("4.0"),
                to: v("3.9"),
            },
            vec![same("4.0"), same("3.9")],
        ),
    ]
}

/// The outcomes that could not be judged.
fn unverified_outcomes() -> Vec<(OperationOutcome, Vec<Phrase>)> {
    vec![
        (
            OperationOutcome::UpdateUnverified {
                before: None,
                after: None,
                blocker: None,
            },
            vec![],
        ),
        (
            OperationOutcome::UpdateUnverified {
                before: Some(v("5.0")),
                after: None,
                blocker: None,
            },
            vec![same("5.0")],
        ),
        (
            OperationOutcome::UpdateUnverified {
                before: None,
                after: Some(v("6.0")),
                blocker: None,
            },
            vec![same("6.0")],
        ),
        (
            OperationOutcome::UpdateUnverified {
                before: Some(v("7.0")),
                after: Some(v("8.0")),
                blocker: None,
            },
            vec![same("7.0"), same("8.0")],
        ),
        (
            OperationOutcome::UpdateUnverified {
                before: None,
                after: None,
                blocker: Some(DetectionBlocker::Unsupported {
                    obstacle: DetectionObstacle::WindowsFeature,
                }),
            },
            vec![WINDOWS_FEATURE_CAUSE],
        ),
        (
            OperationOutcome::UpdateUnverified {
                before: Some(v("7.5")),
                after: None,
                blocker: Some(DetectionBlocker::Unsupported {
                    obstacle: DetectionObstacle::WindowsFeature,
                }),
            },
            vec![same("7.5"), WINDOWS_FEATURE_CAUSE],
        ),
    ]
}

#[test]
fn every_update_outcome_has_a_word_and_a_sentence_naming_its_versions_in_both_languages() {
    let _turn = turn();
    let mut passes: Vec<Vec<(String, String)>> = Vec::new();
    for language in ["en", "fr"] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        let mut texts = Vec::new();
        for (outcome, versions) in outcomes() {
            let word = outcome_word(&outcome);
            let detail = outcome_detail(&outcome).expect("an update outcome has a sentence");
            for text in [&word, &detail] {
                assert!(!text.trim().is_empty(), "{outcome:?} renders as nothing");
                assert!(
                    !text.contains('{') && !text.contains('$'),
                    "{outcome:?} renders as {text:?}"
                );
            }
            for (english, french) in versions {
                let expected = if language == "fr" { french } else { english };
                assert!(
                    detail.contains(expected),
                    "{outcome:?} does not name {expected} in {language}: {detail:?}"
                );
            }
            texts.push((word, detail));
        }
        passes.push(texts);
    }
    use_language("en");

    // A restart that follows a reading which already moved must not deny that reading.
    let moved = outcome_detail(&OperationOutcome::UpdatedPendingRestart {
        before: Some(v("1.5")),
        after: Some(v("1.6")),
    })
    .unwrap();
    assert!(!moved.contains("cannot be read"), "{moved}");
    let stale = outcome_detail(&OperationOutcome::UpdatedPendingRestart {
        before: Some(v("1.9")),
        after: Some(v("1.9")),
    })
    .unwrap();
    assert!(stale.contains("cannot be read"), "{stale}");
    // The did-not-move sentence names both readings and never says "still".
    let unmoved = outcome_detail(&OperationOutcome::UpdateDidNotMove {
        before: v("3.0.20"),
        after: v("3.0.20.0"),
    })
    .unwrap();
    assert!(
        unmoved.contains("3.0.20 before") && unmoved.contains("3.0.20.0 afterwards"),
        "{unmoved}"
    );
    assert!(!unmoved.contains("still"), "{unmoved}");

    for ((english, french), (outcome, _)) in passes[0].iter().zip(&passes[1]).zip(outcomes()) {
        assert_ne!(english.0, french.0, "{outcome:?} has an untranslated word");
        assert_ne!(
            english.1, french.1,
            "{outcome:?} has an untranslated sentence"
        );
    }
}

#[test]
fn a_check_that_gave_no_answer_never_says_that_winget_could_not_be_run_or_asked() {
    let _turn = turn();
    // The same error covers a timeout after winget started and an output that could not be
    // read, so a sentence about starting or asking it would be false for those.
    let error = UpdateCheckError::Run {
        detail: "a detail".to_owned(),
    };
    for (language, said, claims) in [
        (
            "en",
            "no answer that could be read",
            ["could not be run", "be started", "be asked"],
        ),
        (
            "fr",
            "aucune réponse lisible",
            ["pu être exécuté", "pu être démarré", "pu être interrogé"],
        ),
    ] {
        use_language(language);
        let text = update_check_failure(&error);
        assert!(text.contains(said), "{text}");
        for claim in claims {
            assert!(!text.contains(claim), "{claim:?} in {text:?}");
        }
    }
    use_language("en");
}

#[test]
fn an_update_whose_application_vanished_counts_as_failed_and_never_as_unverified() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use jiff::Timestamp;
    use winforge_core::app::Environment;
    use winforge_core::ids::AppId;
    use winforge_core::plan::{Plan, PlanId};
    use winforge_core::source::SourceKind;
    use winforge_gui::app::{Row, RowState, RunState};

    let moment: Timestamp = "2026-12-04T10:00:00Z".parse().unwrap();
    let row = |id: &str, outcome: OperationOutcome| Row {
        app_id: AppId::new(id).unwrap(),
        name: id.to_owned(),
        source: SourceKind::Winget,
        state: RowState::Finished(outcome),
    };
    let run = RunState {
        plan: Arc::new(Plan {
            id: PlanId::from_time(moment),
            created_at: moment,
            environment: Environment::PhysicalMachine,
            operations: Vec::new(),
            skipped: Vec::new(),
        }),
        rows: vec![
            row(
                "gone",
                OperationOutcome::UpdatedButNotDetected {
                    before: Some(v("1.0")),
                },
            ),
            row(
                "unreadable",
                OperationOutcome::UpdateUnverified {
                    before: None,
                    after: None,
                    blocker: Some(DetectionBlocker::Failed {
                        failure: DetectionFailure::Other {
                            detail: "the registry could not be read".to_owned(),
                        },
                    }),
                },
            ),
        ],
        finished: 2,
        log: Vec::new(),
        log_open: false,
        cancel: Arc::new(AtomicBool::new(false)),
        cancel_requested: false,
        end: None,
    };

    assert_eq!(run.failed(), 1, "the vanished application is a failure");
    assert_eq!(
        run.unverified(),
        1,
        "only the unreadable one has no verdict"
    );
}
