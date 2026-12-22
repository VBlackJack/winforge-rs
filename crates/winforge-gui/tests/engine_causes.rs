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

//! Every typed cause the engine and the catalog report has a sentence in the window, in both
//! languages, and none of them is made by formatting an English `Display`.

mod ftl_text;

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ftl_text::message_text;
use winforge_core::app::APPLICATION_FORMAT;
use winforge_core::catalog::toml_io::{parse_application, parse_profile, parse_setting};
use winforge_core::error::{CoreCause, CoreError, ProfileList};
use winforge_core::ids::{AppId, IdentifierKind, IdentifierRefusal};
use winforge_core::install::UnattendedObstacle;
use winforge_core::profile::PROFILE_FORMAT;
use winforge_core::setting::SETTING_FORMAT;
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_engine::verify::ContentKind;
use winforge_engine::{
    ArtifactChange, EngineCause, InstallerRefusal, IoAction, RedirectOrigin, RequiredTool,
    UrlRefusal,
};
use winforge_gui::i18n::use_language;
use winforge_gui::launch::ElevationFailure;
use winforge_gui::machine::ShellFailure;
use winforge_gui::model::SaveFailure;
use winforge_gui::texts::{
    abort_cause, core_cause, elevation_failure, engine_cause, run_warning, save_failure,
    shell_failure,
};
use winforge_gui::worker::{AbortCause, RunWarning};

/// The language is process-wide state: tests that switch it take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn() -> std::sync::MutexGuard<'static, ()> {
    LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A detail as a foreign program would word it: no word of the lists below.
const DETAIL: &str = "ERR_STUB_77";

fn app(text: &str) -> AppId {
    AppId::new(text).expect("a valid identifier")
}

fn url() -> String {
    "https://example.com/setup.exe".to_owned()
}

/// One cause per variant. The match has no wildcard and gives each variant an index, so a
/// variant added to the enum stops this file from compiling until the match has an arm for
/// it. That is all the compiler forces: it does not force an entry in the list below, and
/// the count is a hand-written literal. The developer who fixes the build by adding an arm to
/// the index match leaves the list and the count as they were, and the set check still
/// passes with the new variant never exercised. Keeping the guard honest takes two steps, the
/// arm and the list entry, and the compiler holds only the first.
fn engine_index(cause: &EngineCause) -> usize {
    match cause {
        EngineCause::Core { .. } => 0,
        EngineCause::Io { .. } => 1,
        EngineCause::Json { .. } => 2,
        EngineCause::InvalidUrl { .. } => 3,
        EngineCause::HostNotAllowed { .. } => 4,
        EngineCause::InsecureUrl { .. } => 5,
        EngineCause::TooManyRedirects { .. } => 6,
        EngineCause::HttpStatus { .. } => 7,
        EngineCause::Network { .. } => 8,
        EngineCause::NotAnInstaller { .. } => 9,
        EngineCause::TooLarge { .. } => 10,
        EngineCause::DigestMismatch { .. } => 11,
        EngineCause::ToolMissing { .. } => 12,
        EngineCause::Spawn { .. } => 13,
        EngineCause::Timeout { .. } => 14,
        EngineCause::CannotRunUnattended { .. } => 15,
        EngineCause::ReceiptFormat { .. } => 16,
        EngineCause::NoDriver { .. } => 17,
        EngineCause::MissingArtifact { .. } => 18,
        EngineCause::UpgradeNotSupported { .. } => 19,
        EngineCause::MixedOperationKinds { .. } => 20,
        EngineCause::UpdateSourceNotWinget { .. } => 21,
        EngineCause::Inventory { .. } => 22,
        EngineCause::ResumeFormat { .. } => 23,
        EngineCause::ArtifactChanged(_) => 24,
    }
}

/// A refusal of a declared address that no redirect led to.
fn direct_insecure_url() -> EngineCause {
    EngineCause::InsecureUrl {
        url: url(),
        redirect: None,
    }
}

/// The causes of a file written in a format this version does not read, one per kind of file.
fn format_causes() -> Vec<EngineCause> {
    vec![
        EngineCause::ReceiptFormat {
            path: PathBuf::from(r"C:\data\receipt.json"),
            found: 7,
            expected: 3,
        },
        EngineCause::ResumeFormat {
            path: PathBuf::from(r"C:\data\state.resume.json"),
            found: 7,
            expected: 1,
        },
    ]
}

fn every_engine_cause() -> Vec<EngineCause> {
    const VARIANTS: usize = 25;
    let causes = vec![
        EngineCause::Core {
            cause: CoreCause::PriorityOutOfRange { value: 9000 },
        },
        EngineCause::Io {
            action: IoAction::Write,
            path: PathBuf::from(r"C:\data\x"),
            kind: ErrorKind::Other,
            detail: DETAIL.to_owned(),
        },
        EngineCause::Json {
            path: PathBuf::from(r"C:\data\x.json"),
            line: 3,
            column: 14,
            detail: DETAIL.to_owned(),
        },
        EngineCause::InvalidUrl {
            url: "ftp".to_owned(),
            reason: UrlRefusal::NoScheme,
        },
        EngineCause::HostNotAllowed {
            host: "evil.example".to_owned(),
            url: url(),
            redirect: None,
        },
        direct_insecure_url(),
        EngineCause::TooManyRedirects {
            url: url(),
            limit: 5,
        },
        EngineCause::HttpStatus {
            url: url(),
            status: 404,
        },
        EngineCause::Network {
            url: url(),
            detail: DETAIL.to_owned(),
        },
        EngineCause::NotAnInstaller {
            url: url(),
            refusal: InstallerRefusal::DeclaredWebPage {
                media: "text/html".to_owned(),
            },
        },
        EngineCause::TooLarge {
            url: url(),
            limit: 4_300_000,
        },
        EngineCause::DigestMismatch {
            url: url(),
            expected: Sha256Digest::from_bytes([0xAA; 32]),
            actual: Sha256Digest::from_bytes([0xBB; 32]),
        },
        EngineCause::ArtifactChanged(Box::new(ArtifactChange {
            path: PathBuf::from(r"C:\data\setup.exe"),
            recorded: Sha256Digest::from_bytes([0xAA; 32]),
            actual: Sha256Digest::from_bytes([0xBB; 32]),
        })),
        EngineCause::ToolMissing {
            tool: RequiredTool::Winget,
        },
        EngineCause::Spawn {
            program: "setup.exe".to_owned(),
            kind: ErrorKind::Other,
            detail: DETAIL.to_owned(),
        },
        EngineCause::Timeout {
            program: "setup.exe".to_owned(),
            seconds: 90,
        },
        EngineCause::CannotRunUnattended {
            app_id: app("app-one"),
            obstacle: UnattendedObstacle::NeedsWindow,
        },
        EngineCause::NoDriver {
            source_kind: SourceKind::Store,
        },
        EngineCause::MissingArtifact {
            app_id: app("app-one"),
        },
        EngineCause::UpgradeNotSupported {
            source_kind: SourceKind::Direct,
        },
        EngineCause::MixedOperationKinds {
            app_id: app("app-two"),
        },
        EngineCause::UpdateSourceNotWinget {
            app_id: app("app-two"),
        },
        EngineCause::Inventory {
            detail: DETAIL.to_owned(),
        },
    ];
    let mut causes = causes;
    causes.extend(format_causes());
    let covered: BTreeSet<usize> = causes.iter().map(engine_index).collect();
    assert_eq!(covered.len(), VARIANTS);
    assert_eq!(causes.len(), VARIANTS);
    causes
}

/// One cause per variant, checked the same way.
fn every_core_cause() -> Vec<CoreCause> {
    const VARIANTS: usize = 14;
    fn index(cause: &CoreCause) -> usize {
        match cause {
            CoreCause::InvalidIdentifier { .. } => 0,
            CoreCause::PriorityOutOfRange { .. } => 1,
            CoreCause::Read { .. } => 2,
            CoreCause::Parse { .. } => 3,
            CoreCause::DuplicateApplication { .. } => 4,
            CoreCause::UnknownApplication { .. } => 5,
            CoreCause::UnknownProfile { .. } => 6,
            CoreCause::ProfileCycle { .. } => 7,
            CoreCause::DependencyOrderImpossible { .. } => 8,
            CoreCause::MissingEmbeddedFile { .. } => 9,
            CoreCause::EmbeddedCatalogEmpty { .. } => 10,
            CoreCause::NamedTwice { .. } => 11,
            CoreCause::MinVersionNotSupported { .. } => 12,
            CoreCause::Format { .. } => 13,
        }
    }
    let causes = vec![
        CoreCause::InvalidIdentifier {
            kind: IdentifierKind::Application,
            value: "Bad Name".to_owned(),
            reason: IdentifierRefusal::ForbiddenCharacter,
        },
        CoreCause::PriorityOutOfRange { value: 9000 },
        CoreCause::Read {
            path: PathBuf::from(r"C:\data\stub.toml"),
            kind: ErrorKind::Other,
            detail: DETAIL.to_owned(),
        },
        CoreCause::Parse {
            path: PathBuf::from(r"C:\data\stub.toml"),
            detail: DETAIL.to_owned(),
        },
        CoreCause::DuplicateApplication {
            app_id: app("app-one"),
        },
        CoreCause::UnknownApplication {
            app_id: app("app-one"),
        },
        CoreCause::UnknownProfile {
            name: "base".to_owned(),
        },
        CoreCause::ProfileCycle {
            chain: vec!["alpha".to_owned(), "beta".to_owned(), "alpha".to_owned()],
        },
        CoreCause::DependencyOrderImpossible {
            unorderable: vec!["app-one".to_owned(), "app-two".to_owned()],
        },
        CoreCause::MissingEmbeddedFile {
            name: "extra.toml".to_owned(),
        },
        CoreCause::EmbeddedCatalogEmpty {
            directory: "apps".to_owned(),
        },
        CoreCause::NamedTwice {
            path: PathBuf::from(r"C:\data\stub.toml"),
            list: ProfileList::Application,
            name: "app-one".to_owned(),
        },
        CoreCause::MinVersionNotSupported {
            path: PathBuf::from(r"C:\data\stub.toml"),
            app_id: app("app-one"),
        },
        CoreCause::Format {
            path: PathBuf::from(r"C:\data\stub.toml"),
            found: 3,
            newest: 2,
        },
    ];
    let covered: BTreeSet<usize> = causes.iter().map(index).collect();
    assert_eq!(covered.len(), VARIANTS);
    assert_eq!(causes.len(), VARIANTS);
    causes
}

/// The English messages of the window. The guards below search their value side only, never
/// the keys or the comments (see `ftl_text::message_text`).
const ENGLISH_FTL: &str = include_str!("../i18n/en/winforge-gui.ftl");

/// Words of the English sentences that must not survive into a French one. None of them is a
/// French word.
///
/// Every entry is one lowercase alphabetic word, because `assert_no_english_word` compares
/// whole tokens: see `every_english_word_is_one_lowercase_word`.
///
/// "unreadable" is not listed, for two reasons, both measured. No `*-unreadable` key is
/// reachable from any of the five sweeps over this list, so no English wording could ever
/// make the entry live there. And no English message text in either crate uses the word at
/// all: it lives only in Fluent key names (`cause-detection-path-unreadable`) and in Rust
/// variant names, so the entry matched nothing a French sentence could leak.
const ENGLISH_WORDS: [&str; 33] = [
    "cannot",
    "the",
    "is",
    "not",
    "does",
    "was",
    "refused",
    "download",
    "expected",
    "received",
    "found",
    "answered",
    "redirects",
    "declared",
    "missing",
    "loops",
    "installed",
    "valid",
    "identifier",
    "only",
    "contain",
    "hyphens",
    "dots",
    "start",
    "exist",
    "denied",
    "server",
    "catalog",
    "with",
    "from",
    "than",
    "once",
    "limit",
];

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// An entry the sweep can never match is silently inert, and `assert_no_english_word`
/// compares one token with each entry: a multi-word entry such as "could not" never equals a
/// token, and an entry with a capital never equals a lowercased one. So every entry must be
/// a single lowercase alphabetic word.
#[test]
fn every_english_word_is_one_lowercase_word() {
    let malformed: Vec<&&str> = ENGLISH_WORDS
        .iter()
        .filter(|entry| {
            entry.is_empty() || !entry.chars().all(|c| c.is_alphabetic() && c.is_lowercase())
        })
        .collect();
    assert!(
        malformed.is_empty(),
        "entries that are not one lowercase alphabetic word, so no token equals them: {malformed:?}"
    );
}

/// The sweep compares lowercased tokens, so the guard does too: each entry must be a word of
/// the English message text, split and lowercased by the same `words()`. The keys and the
/// comments are left out, so a word that lives only there is not certified. This does not
/// prove that a sweep renders the message that holds the word.
#[test]
fn every_english_word_is_a_word_of_the_english_messages() {
    let english: BTreeSet<String> = words(&message_text(ENGLISH_FTL)).into_iter().collect();
    let vacuous: Vec<&&str> = ENGLISH_WORDS
        .iter()
        .filter(|entry| !english.contains(**entry))
        .collect();
    assert!(
        vacuous.is_empty(),
        "entries that are no word of the English message text, so no sweep matches them: {vacuous:?}"
    );
}

fn assert_no_english_word(french: &str, what: &str) {
    for word in words(french) {
        assert!(
            !ENGLISH_WORDS.contains(&word.as_str()),
            "{word:?} left in the French text of {what}: {french}"
        );
    }
}

fn assert_a_sentence(text: &str, what: &str) {
    assert!(!text.trim().is_empty(), "{what} renders as nothing");
    assert!(
        !text.contains('{') && !text.contains('$') && !text.starts_with("No localization"),
        "{what} renders as {text:?}"
    );
}

#[test]
fn every_engine_cause_has_a_sentence_in_both_languages() {
    let _turn = turn();
    let mut english = Vec::new();
    let mut french = Vec::new();
    for (language, texts) in [("en", &mut english), ("fr", &mut french)] {
        use_language(language);
        assert_eq!(winforge_gui::i18n::current_language(), language);
        for cause in every_engine_cause() {
            let text = engine_cause(&cause);
            assert_a_sentence(&text, &format!("{cause:?}"));
            texts.push((format!("{cause:?}"), text));
        }
    }
    use_language("en");
    for ((what, english), (_, french)) in english.iter().zip(&french) {
        assert_ne!(english, french, "{what} is not translated");
        assert_no_english_word(french, what);
    }
}

#[test]
fn every_core_cause_has_a_sentence_in_both_languages() {
    let _turn = turn();
    let mut english = Vec::new();
    let mut french = Vec::new();
    for (language, texts) in [("en", &mut english), ("fr", &mut french)] {
        use_language(language);
        for cause in every_core_cause() {
            let text = core_cause(&cause);
            assert_a_sentence(&text, &format!("{cause:?}"));
            texts.push((format!("{cause:?}"), text));
        }
    }
    use_language("en");
    for ((what, english), (_, french)) in english.iter().zip(&french) {
        assert_ne!(english, french, "{what} is not translated");
        assert_no_english_word(french, what);
    }
}

#[test]
fn a_core_cause_inside_an_engine_cause_reads_the_same() {
    let _turn = turn();
    for language in ["en", "fr"] {
        use_language(language);
        for cause in every_core_cause() {
            assert_eq!(
                engine_cause(&EngineCause::Core {
                    cause: cause.clone()
                }),
                core_cause(&cause)
            );
        }
    }
    use_language("en");
}

#[test]
fn a_size_limit_and_a_duration_are_pinned_in_both_languages() {
    let _turn = turn();
    let too_large = EngineCause::TooLarge {
        url: url(),
        limit: 4_300_000,
    };
    let timeout = |seconds| EngineCause::Timeout {
        program: "setup.exe".to_owned(),
        seconds,
    };
    use_language("en");
    assert_eq!(
        engine_cause(&too_large),
        "Download refused: https://example.com/setup.exe is larger than 4.1 MiB."
    );
    assert_eq!(
        engine_cause(&timeout(90)),
        "setup.exe did not finish within 90 seconds and was stopped."
    );
    assert_eq!(
        engine_cause(&timeout(1)),
        "setup.exe did not finish within 1 second and was stopped."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&too_large),
        "Téléchargement refusé : https://example.com/setup.exe dépasse 4,1 Mio."
    );
    assert_eq!(
        engine_cause(&timeout(90)),
        "setup.exe ne s'est pas terminé en 90 secondes et a été arrêté."
    );
    assert_eq!(
        engine_cause(&timeout(1)),
        "setup.exe ne s'est pas terminé en 1 seconde et a été arrêté."
    );
    use_language("en");
}

#[test]
fn only_a_missing_file_and_a_refused_access_have_sentences_of_their_own() {
    let _turn = turn();
    let io = |kind| EngineCause::Io {
        action: IoAction::Read,
        path: PathBuf::from(r"C:\data\x"),
        kind,
        detail: DETAIL.to_owned(),
    };
    use_language("en");
    assert_eq!(
        engine_cause(&io(ErrorKind::NotFound)),
        r"Cannot read C:\data\x: it does not exist."
    );
    assert_eq!(
        engine_cause(&io(ErrorKind::PermissionDenied)),
        r"Cannot read C:\data\x: access is denied."
    );
    assert_eq!(
        engine_cause(&io(ErrorKind::TimedOut)),
        format!(r"Cannot read C:\data\x: {DETAIL}.")
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&io(ErrorKind::NotFound)),
        r"Impossible de lire C:\data\x : il n'existe pas."
    );
    assert_eq!(
        engine_cause(&io(ErrorKind::TimedOut)),
        format!(r"Impossible de lire C:\data\x : {DETAIL}.")
    );
    use_language("en");
}

#[test]
fn a_json_failure_names_a_position_only_when_it_has_one() {
    let _turn = turn();
    let json = |line, column| EngineCause::Json {
        path: PathBuf::from("x.json"),
        line,
        column,
        detail: DETAIL.to_owned(),
    };
    for language in ["en", "fr"] {
        use_language(language);
        let without = engine_cause(&json(0, 0));
        assert!(!without.contains('0'), "{language}: {without}");
        let with = engine_cause(&json(3, 14));
        assert!(
            with.contains('3') && with.contains("14"),
            "{language}: {with}"
        );
    }
    use_language("en");
}

#[test]
fn a_wrong_kind_says_what_was_found_and_what_was_expected_without_calling_it_an_installer() {
    let _turn = turn();
    let wrong = |found, expected: Vec<ContentKind>| EngineCause::NotAnInstaller {
        url: url(),
        refusal: InstallerRefusal::WrongKind {
            found,
            expected,
            media: None,
        },
    };
    let cause = wrong(
        ContentKind::PortableExecutable,
        vec![ContentKind::Archive, ContentKind::Html],
    );
    use_language("en");
    assert_eq!(
        engine_cause(&cause),
        "The file from https://example.com/setup.exe was refused: the file is not of the \
         expected kind (found: Windows executable; expected: ZIP archive or web page)."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&cause),
        "Le fichier provenant de https://example.com/setup.exe a été refusé : le fichier \
         n'est pas du type attendu (trouvé : exécutable Windows ; attendu : archive ZIP ou \
         page web)."
    );
    for language in ["en", "fr"] {
        use_language(language);
        for kind in [
            ContentKind::PortableExecutable,
            ContentKind::WindowsInstallerPackage,
        ] {
            let text = engine_cause(&wrong(kind, vec![ContentKind::Archive])).to_lowercase();
            for claim in [
                "looks like",
                "resembles",
                "ressemble",
                "did not serve an installer",
            ] {
                assert!(!text.contains(claim), "{language}: {text}");
            }
        }
    }
    use_language("en");
}

#[test]
fn an_order_that_cannot_be_found_never_claims_a_cycle_but_a_profile_loop_may() {
    let _turn = turn();
    let order = CoreCause::DependencyOrderImpossible {
        unorderable: vec!["app-one".to_owned()],
    };
    let loops = CoreCause::ProfileCycle {
        chain: vec!["alpha".to_owned(), "beta".to_owned(), "alpha".to_owned()],
    };
    for language in ["en", "fr"] {
        use_language(language);
        let text = core_cause(&order).to_lowercase();
        for claim in ["cycle", "boucle", "circular", "circulaire"] {
            assert!(!text.contains(claim), "{language}: {text}");
        }
        assert!(text.contains("app-one"), "{language}: {text}");
        // The closing name is shown once: the sentence itself says the loop returns.
        let text = core_cause(&loops);
        assert!(text.contains("alpha -> beta"), "{language}: {text}");
        assert!(!text.contains("beta -> alpha"), "{language}: {text}");
    }
    use_language("en");
}

#[test]
fn an_order_lists_every_name_in_one_sentence() {
    let _turn = turn();
    let cause = CoreCause::DependencyOrderImpossible {
        unorderable: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
    };
    use_language("en");
    assert!(core_cause(&cause).contains("a, b and c"));
    use_language("fr");
    assert!(core_cause(&cause).contains("a, b et c"));
    use_language("en");
}

#[test]
fn a_run_that_could_not_carry_on_and_its_warnings_are_worded_in_the_language_shown() {
    let _turn = turn();
    let missing = EngineCause::ToolMissing {
        tool: RequiredTool::Winget,
    };
    use_language("fr");
    assert_eq!(
        abort_cause(&AbortCause::Engine(missing.clone())),
        "winget n'est pas installé ou n'est pas dans le PATH."
    );
    let warning = run_warning(&RunWarning::ReceiptNotSaved {
        cause: missing.clone(),
    });
    assert!(warning.starts_with("Le reçu n'a pas pu être enregistré."));
    assert_no_english_word(&warning, "the receipt warning");
    use_language("en");
    assert_eq!(
        abort_cause(&AbortCause::Engine(missing)),
        "winget is not installed or is not on the PATH."
    );
    assert_eq!(
        run_warning(&RunWarning::Engine {
            detail: "as the engine said it".to_owned()
        }),
        "as the engine said it"
    );
    assert_eq!(
        abort_cause(&AbortCause::EndedWithoutReport),
        "It ended without saying what it did."
    );
}

fn shell_index(failure: &ShellFailure) -> usize {
    match failure {
        ShellFailure::Refused { .. } => 0,
        ShellFailure::ExecutableUnknown { .. } => 1,
        ShellFailure::NotWindows => 2,
    }
}

fn every_shell_failure() -> Vec<ShellFailure> {
    const VARIANTS: usize = 3;
    let failures = vec![
        ShellFailure::Refused {
            detail: DETAIL.to_owned(),
        },
        ShellFailure::ExecutableUnknown {
            detail: DETAIL.to_owned(),
        },
        ShellFailure::NotWindows,
    ];
    let covered: BTreeSet<usize> = failures.iter().map(shell_index).collect();
    assert_eq!(covered.len(), VARIANTS);
    failures
}

fn save_index(failure: &SaveFailure) -> usize {
    match failure {
        SaveFailure::Cause(_) => 0,
        SaveFailure::Serialize { .. } => 1,
    }
}

fn every_save_failure() -> Vec<SaveFailure> {
    const VARIANTS: usize = 2;
    let failures = vec![
        SaveFailure::Cause(EngineCause::Io {
            action: IoAction::Create,
            path: PathBuf::from(r"C:\data\x"),
            kind: ErrorKind::PermissionDenied,
            detail: DETAIL.to_owned(),
        }),
        SaveFailure::Serialize {
            detail: DETAIL.to_owned(),
        },
    ];
    let covered: BTreeSet<usize> = failures.iter().map(save_index).collect();
    assert_eq!(covered.len(), VARIANTS);
    failures
}

fn elevation_index(failure: &ElevationFailure) -> usize {
    match failure {
        ElevationFailure::NotWritten(_) => 0,
        ElevationFailure::Shell(_) => 1,
    }
}

fn every_elevation_failure() -> Vec<ElevationFailure> {
    const VARIANTS: usize = 2;
    let mut failures: Vec<ElevationFailure> = every_save_failure()
        .into_iter()
        .map(ElevationFailure::NotWritten)
        .collect();
    failures.extend(
        every_shell_failure()
            .into_iter()
            .map(ElevationFailure::Shell),
    );
    let covered: BTreeSet<usize> = failures.iter().map(elevation_index).collect();
    assert_eq!(covered.len(), VARIANTS);
    failures
}

#[test]
fn every_shell_save_and_elevation_failure_has_a_sentence_in_both_languages() {
    let _turn = turn();
    let mut english: Vec<(String, String)> = Vec::new();
    let mut french: Vec<(String, String)> = Vec::new();
    for (language, texts) in [("en", &mut english), ("fr", &mut french)] {
        use_language(language);
        for failure in every_shell_failure() {
            texts.push((format!("{failure:?}"), shell_failure(&failure)));
        }
        for failure in every_save_failure() {
            texts.push((format!("{failure:?}"), save_failure(&failure)));
        }
        for failure in every_elevation_failure() {
            texts.push((format!("{failure:?}"), elevation_failure(&failure)));
        }
    }
    use_language("en");
    assert_eq!(english.len(), french.len());
    for ((what, english), (_, french)) in english.iter().zip(&french) {
        assert_a_sentence(english, what);
        assert_a_sentence(french, what);
        assert_no_english_word(french, what);
        if what.starts_with("Refused") || what.starts_with("Shell(Refused") {
            // The system's own message, shown as it came.
            assert!(
                english.contains(DETAIL) && french.contains(DETAIL),
                "{what}"
            );
        } else {
            assert_ne!(english, french, "{what} is not translated");
        }
    }
}

#[test]
fn the_shell_failures_read_as_the_clauses_their_banners_expect() {
    let _turn = turn();
    use_language("en");
    assert_eq!(
        shell_failure(&ShellFailure::Refused {
            detail: "no program is associated".to_owned()
        }),
        "no program is associated"
    );
    assert_eq!(
        shell_failure(&ShellFailure::NotWindows),
        "this is not Windows, so there is no shell to ask"
    );
    // A banner may go on with a sentence of its own after an elevation failure.
    for failure in every_elevation_failure() {
        assert!(elevation_failure(&failure).ends_with('.'), "{failure:?}");
    }
    use_language("fr");
    assert_eq!(
        shell_failure(&ShellFailure::NotWindows),
        "ce n'est pas Windows, il n'y a donc pas de shell à solliciter"
    );
    use_language("en");
}

/// A foreign message as Windows words an `io::Error`: it holds a parenthesis and a period.
const WINDOWS_DETAIL: &str = "Cannot create a file when that file already exists. (os error 183)";

const KINDS: [ErrorKind; 3] = [
    ErrorKind::NotFound,
    ErrorKind::PermissionDenied,
    ErrorKind::Other,
];

fn file_branches() -> Vec<EngineCause> {
    const ACTIONS: [IoAction; 8] = [
        IoAction::Create,
        IoAction::Save,
        IoAction::Write,
        IoAction::List,
        IoAction::MarkDone,
        IoAction::Read,
        IoAction::Share,
        IoAction::Open,
    ];
    let mut causes = Vec::new();
    for action in ACTIONS {
        for kind in KINDS {
            causes.push(EngineCause::Io {
                action,
                path: PathBuf::from(r"C:\data\x"),
                kind,
                detail: WINDOWS_DETAIL.to_owned(),
            });
        }
    }
    for kind in KINDS {
        causes.push(EngineCause::Spawn {
            program: "setup.exe".to_owned(),
            kind,
            detail: WINDOWS_DETAIL.to_owned(),
        });
    }
    causes
}

/// Every branch of the engine's nested enums, once, each with a foreign message that holds a
/// parenthesis. The count is explicit: a variant added to a nested enum changes it and the
/// tests that count fail until the new value is listed here and given a sentence.
/// The refusals of an address a redirect led to, each with and without an intermediate hop.
fn redirected_refusals() -> Vec<EngineCause> {
    let mut causes = Vec::new();
    for via in [None, Some("https://middle.example/hop".to_owned())] {
        let redirect = Some(RedirectOrigin {
            declared: url(),
            via,
        });
        causes.push(EngineCause::HostNotAllowed {
            host: "evil.example".to_owned(),
            url: "https://evil.example/x".to_owned(),
            redirect: redirect.clone(),
        });
        causes.push(EngineCause::InsecureUrl {
            url: "http://evil.example/x".to_owned(),
            redirect,
        });
    }
    causes
}

fn engine_branches() -> Vec<EngineCause> {
    const REFUSALS: [UrlRefusal; 6] = [
        UrlRefusal::NoScheme,
        UrlRefusal::UnsupportedScheme,
        UrlRefusal::UserInfo,
        UrlRefusal::Ipv6Host,
        UrlRefusal::InvalidPort,
        UrlRefusal::NoHost,
    ];
    const TOOLS: [RequiredTool; 3] = [
        RequiredTool::Winget,
        RequiredTool::Choco,
        RequiredTool::Uninstaller,
    ];
    const FOUND: [ContentKind; 5] = [
        ContentKind::PortableExecutable,
        ContentKind::WindowsInstallerPackage,
        ContentKind::Html,
        ContentKind::Archive,
        ContentKind::Unrecognised,
    ];
    let detail = || WINDOWS_DETAIL.to_owned();
    let mut causes = file_branches();
    causes.push(EngineCause::Json {
        path: PathBuf::from("x.json"),
        line: 0,
        column: 0,
        detail: detail(),
    });
    causes.push(EngineCause::Json {
        path: PathBuf::from("x.json"),
        line: 3,
        column: 14,
        detail: detail(),
    });
    causes.push(EngineCause::Network {
        url: url(),
        detail: detail(),
    });
    causes.push(EngineCause::Inventory { detail: detail() });
    for reason in REFUSALS {
        causes.push(EngineCause::InvalidUrl { url: url(), reason });
    }
    for tool in TOOLS {
        causes.push(EngineCause::ToolMissing { tool });
    }
    for obstacle in UnattendedObstacle::ALL {
        causes.push(EngineCause::CannotRunUnattended {
            app_id: app("app-one"),
            obstacle,
        });
    }
    for media in [Some("text/html".to_owned()), None] {
        for expected in [vec![ContentKind::Archive], Vec::new()] {
            for found in FOUND {
                causes.push(EngineCause::NotAnInstaller {
                    url: url(),
                    refusal: InstallerRefusal::WrongKind {
                        found,
                        expected: expected.clone(),
                        media: media.clone(),
                    },
                });
            }
        }
    }
    for media in ["text/html", "text/plain"] {
        causes.push(EngineCause::NotAnInstaller {
            url: url(),
            refusal: InstallerRefusal::DeclaredWebPage {
                media: media.to_owned(),
            },
        });
        causes.push(EngineCause::NotAnInstaller {
            url: url(),
            refusal: InstallerRefusal::DeclaredText {
                media: media.to_owned(),
            },
        });
    }
    for limit in [0, 1, 5] {
        causes.push(EngineCause::TooManyRedirects { url: url(), limit });
    }
    causes.extend(redirected_refusals());
    assert_eq!(
        causes.len(),
        ENGINE_BRANCHES,
        "a branch was added or removed"
    );
    causes
}

/// The number of values [`engine_branches`] lists: 8 actions by 3 kinds, 3 spawn kinds, 2 JSON
/// shapes, the network and the inventory, 6 URL refusals, 3 tools, 4 obstacles, 2 by 2 by 5
/// wrong kinds, 4 declared types, 3 redirect limits and 4 redirected refusals (a host and an insecure
/// address, each with and without an intermediate hop).
const ENGINE_BRANCHES: usize = 24 + 3 + 2 + 2 + 6 + 3 + 4 + 20 + 4 + 3 + 4;

fn core_branches() -> Vec<CoreCause> {
    const KINDS_NAMED: [IdentifierKind; 3] = [
        IdentifierKind::Application,
        IdentifierKind::Category,
        IdentifierKind::Profile,
    ];
    const REASONS: [IdentifierRefusal; 4] = [
        IdentifierRefusal::Empty,
        IdentifierRefusal::TooLong,
        IdentifierRefusal::ForbiddenCharacter,
        IdentifierRefusal::EdgeSeparator,
    ];
    let mut causes = Vec::new();
    for kind in KINDS_NAMED {
        for reason in REASONS {
            causes.push(CoreCause::InvalidIdentifier {
                kind,
                value: "Bad Name".to_owned(),
                reason,
            });
        }
    }
    for kind in KINDS {
        causes.push(CoreCause::Read {
            path: PathBuf::from(r"C:\data\stub.toml"),
            kind,
            detail: WINDOWS_DETAIL.to_owned(),
        });
    }
    causes.push(CoreCause::Parse {
        path: PathBuf::from(r"C:\data\stub.toml"),
        detail: WINDOWS_DETAIL.to_owned(),
    });
    causes.push(CoreCause::DependencyOrderImpossible {
        unorderable: vec!["a".to_owned()],
    });
    causes.push(CoreCause::DependencyOrderImpossible {
        unorderable: vec!["a".to_owned(), "b".to_owned()],
    });
    for list in [
        ProfileList::Application,
        ProfileList::Setting,
        ProfileList::Parent,
    ] {
        causes.push(CoreCause::NamedTwice {
            path: PathBuf::from(r"C:\data\stub.toml"),
            list,
            name: "app-one".to_owned(),
        });
    }
    for (found, newest) in [(2, 1), (3, 2)] {
        causes.push(CoreCause::Format {
            path: PathBuf::from(r"C:\data\stub.toml"),
            found,
            newest,
        });
    }
    assert_eq!(causes.len(), CORE_BRANCHES, "a branch was added or removed");
    causes
}

/// 3 kinds by 4 reasons, 3 read kinds, the parse failure, 2 unorderable sets, 3 profile lists
/// and the format refusal with one format and with a range.
const CORE_BRANCHES: usize = 12 + 3 + 1 + 2 + 3 + 2;

/// The refusals are produced by the readers, so that a reader that stopped typing one, or that
/// named the wrong number or file, changes a sentence below.
#[test]
fn a_format_number_this_version_does_not_read_is_refused_in_both_languages() {
    let _turn = turn();
    let file = Path::new("x.toml");
    let number = |found: u32| format!("format = {found}\n");
    let application = |found| parse_application(&number(found), file).unwrap_err();
    let setting = |found| parse_setting(&number(found), file).unwrap_err();
    let profile = |found| parse_profile(&number(found), file).unwrap_err();
    let one = |found: u32| {
        (
            format!(
                "The file x.toml is in format {found}, and this version reads format 1 \
                 only."
            ),
            format!(
                "Le fichier x.toml est au format {found}, et cette version ne lit que le \
                 format 1."
            ),
        )
    };
    let range = |found: u32| {
        (
            format!(
                "The file x.toml is in format {found}, and this version reads formats 1 \
                 to 2."
            ),
            format!(
                "Le fichier x.toml est au format {found}, et cette version lit les formats \
                 1 à 2."
            ),
        )
    };
    let mut cases = Vec::new();
    for found in [0, APPLICATION_FORMAT + 1] {
        cases.push((application(found), one(found)));
    }
    for found in [0, SETTING_FORMAT + 1] {
        cases.push((setting(found), one(found)));
    }
    for found in [0, PROFILE_FORMAT + 1] {
        cases.push((profile(found), range(found)));
    }
    for (language, english) in [("en", true), ("fr", false)] {
        use_language(language);
        for (error, (en, fr)) in &cases {
            let expected = if english { en } else { fr };
            assert_eq!(&core_cause(&error.cause()), expected);
        }
    }
    use_language("en");
}

/// Each refusal names the file, what is wrong in it and what to remove.
#[test]
fn a_repeated_name_and_a_minimum_version_are_refused_in_both_languages() {
    let _turn = turn();
    let file = Path::new("x.toml");
    let twice = |text: &str| parse_profile(text, file).unwrap_err();
    let entry = "[[applications]]\napp_id = \"vlc\"\n";
    let applications = twice(&format!("name = \"x\"\n{entry}{entry}"));
    let entry = "[[settings]]\nsetting_id = \"dark\"\n";
    let settings = twice(&format!("name = \"x\"\n{entry}{entry}"));
    let parents = twice("name = \"x\"\ninherits = [\"base\", \"base\"]\n");
    let version = CoreError::MinVersionNotSupported {
        path: file.to_path_buf(),
        app_id: app("git"),
    };
    let cases = [
        (
            applications,
            (
                "The profile x.toml names the application vlc twice. Keep one of the two \
                 lines.",
                "Le profil x.toml nomme deux fois l'application vlc. Ne gardez qu'une des \
                 deux lignes.",
            ),
        ),
        (
            settings,
            (
                "The profile x.toml names the setting dark twice. Keep one of the two lines.",
                "Le profil x.toml nomme deux fois le réglage dark. Ne gardez qu'une des deux \
                 lignes.",
            ),
        ),
        (
            parents,
            (
                "The profile x.toml names the parent profile base twice. Keep one of the two.",
                "Le profil x.toml nomme deux fois le profil parent base. N'en gardez qu'un.",
            ),
        ),
        (
            version,
            (
                "The file x.toml asks for a minimum version of git, which this version \
                 cannot check. Remove its min_version line.",
                "Le fichier x.toml demande une version minimale de git, que cette version ne \
                 sait pas vérifier. Retirez sa ligne min_version.",
            ),
        ),
    ];
    for (language, english) in [("en", true), ("fr", false)] {
        use_language(language);
        for (error, (en, fr)) in &cases {
            let expected = if english { en } else { fr };
            assert_eq!(core_cause(&error.cause()), *expected);
        }
    }
    use_language("en");
}

#[test]
fn every_branch_of_the_nested_enums_is_a_sentence_in_both_languages() {
    let _turn = turn();
    let engine = engine_branches();
    let core = core_branches();
    let mut english = Vec::new();
    let mut french = Vec::new();
    for (language, texts) in [("en", &mut english), ("fr", &mut french)] {
        use_language(language);
        for cause in &engine {
            let text = engine_cause(cause);
            assert_a_sentence(&text, &format!("{cause:?}"));
            texts.push((format!("{cause:?}"), text));
        }
        for cause in &core {
            let text = core_cause(cause);
            assert_a_sentence(&text, &format!("{cause:?}"));
            texts.push((format!("{cause:?}"), text));
        }
    }
    use_language("en");
    // The zip is order-safe by construction: both vectors are filled by the same two loops
    // over the same two slices, so entry n of each is the same cause. The two branch counts
    // are already pinned against literals where the lists are built.
    for ((what, english), (_, french)) in english.iter().zip(&french) {
        // Compared as rendered: stripping the system detail here would weaken the check.
        assert_ne!(english, french, "{what} is not translated");
        // A message from the system stays as it came: take it out before looking for English.
        assert_no_english_word(&french.replace(WINDOWS_DETAIL, ""), what);
    }
}

#[test]
fn no_cause_sentence_nests_a_parenthesis_inside_another_or_doubles_a_period() {
    let _turn = turn();
    let mut texts = Vec::new();
    for language in ["en", "fr"] {
        use_language(language);
        for cause in engine_branches() {
            texts.push(engine_cause(&cause));
        }
        for cause in core_branches() {
            texts.push(core_cause(&cause));
        }
        for failure in [
            SaveFailure::Serialize {
                detail: WINDOWS_DETAIL.to_owned(),
            },
            SaveFailure::Cause(EngineCause::Inventory {
                detail: WINDOWS_DETAIL.to_owned(),
            }),
        ] {
            texts.push(save_failure(&failure));
            texts.push(elevation_failure(&ElevationFailure::NotWritten(failure)));
        }
        texts.push(elevation_failure(&ElevationFailure::Shell(
            ShellFailure::ExecutableUnknown {
                detail: WINDOWS_DETAIL.to_owned(),
            },
        )));
    }
    use_language("en");
    for text in texts {
        let mut depth = 0_u32;
        for character in text.chars() {
            match character {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            assert!(depth <= 1, "nested parentheses in {text:?}");
        }
        assert!(!text.contains(".."), "a doubled period in {text:?}");
        assert!(
            !text.contains(".)."),
            "a period inside a parenthesis in {text:?}"
        );
        assert!(text.ends_with('.'), "no final period in {text:?}");
    }
}

#[test]
fn a_redirect_limit_of_zero_does_not_say_there_were_redirects_beyond_the_limit() {
    let _turn = turn();
    let limit = |limit| EngineCause::TooManyRedirects { url: url(), limit };
    use_language("en");
    assert_eq!(
        engine_cause(&limit(0)),
        "Download refused: https://example.com/setup.exe redirects, and no redirect is followed."
    );
    assert_eq!(
        engine_cause(&limit(1)),
        "Download refused: https://example.com/setup.exe redirects more than once."
    );
    assert_eq!(
        engine_cause(&limit(5)),
        "Download refused: https://example.com/setup.exe redirects more than 5 times."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&limit(0)),
        "Téléchargement refusé : https://example.com/setup.exe redirige, et aucune redirection n'est suivie."
    );
    assert_eq!(
        engine_cause(&limit(1)),
        "Téléchargement refusé : https://example.com/setup.exe redirige plus d'une fois."
    );
    assert_eq!(
        engine_cause(&limit(5)),
        "Téléchargement refusé : https://example.com/setup.exe redirige plus de 5 fois."
    );
    use_language("en");
}

#[test]
fn the_unattended_frame_carries_the_application_and_the_obstacle_the_reason() {
    let _turn = turn();
    let cause = EngineCause::CannotRunUnattended {
        app_id: app("app-one"),
        obstacle: UnattendedObstacle::NeedsWindow,
    };
    use_language("en");
    assert_eq!(
        engine_cause(&cause),
        "app-one cannot be installed without a window: no more precise reason is recorded."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&cause),
        "app-one ne peut pas être installée sans fenêtre : aucune raison plus précise n'est enregistrée."
    );
    use_language("en");
}

#[test]
fn the_sources_are_named_by_apposition_and_never_as_a_bare_noun() {
    let _turn = turn();
    let no_driver = EngineCause::NoDriver {
        source_kind: SourceKind::Direct,
    };
    use_language("en");
    assert_eq!(
        engine_cause(&no_driver),
        "No installer driver handles this source: download from the vendor."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&no_driver),
        "Aucun pilote d'installation ne gère cette source : téléchargement chez l'éditeur."
    );
    use_language("en");
}

#[test]
fn the_banner_for_a_selection_that_was_not_written_never_says_a_prompt_was_refused() {
    let _turn = turn();
    for language in ["en", "fr"] {
        use_language(language);
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("i18n")
                .join(language)
                .join("winforge-gui.ftl"),
        )
        .expect("the Fluent file reads");
        let keys = winforge_i18n::message_variables(&source).expect("the file parses");
        assert!(keys.contains_key("banner-elevation-failed"), "{language}");
        assert!(
            keys.contains_key("banner-elevation-not-prepared"),
            "{language}"
        );
        let rendered = winforge_gui::i18n::LOADER.get_args_concrete(
            "banner-elevation-not-prepared",
            std::collections::HashMap::from([("detail", "stub".into())]),
        );
        let lower = rendered.to_lowercase();
        assert!(
            !lower.contains("not given") && !lower.contains("pas été donnée"),
            "{language}: {rendered}"
        );
    }
    use_language("en");
}

/// The branch lists name their values by hand, so a variant added to a nested enum would not
/// be noticed there. Each match below has no wildcard: it stops compiling when a variant is
/// added, and the set check proves the list in `engine_branches` holds exactly the variants.
#[test]
fn the_branch_lists_hold_every_variant_of_every_nested_enum() {
    fn action(value: IoAction) -> usize {
        match value {
            IoAction::Create => 0,
            IoAction::Save => 1,
            IoAction::Write => 2,
            IoAction::List => 3,
            IoAction::MarkDone => 4,
            IoAction::Read => 5,
            IoAction::Share => 6,
            IoAction::Open => 7,
        }
    }
    fn refusal(value: UrlRefusal) -> usize {
        match value {
            UrlRefusal::NoScheme => 0,
            UrlRefusal::UnsupportedScheme => 1,
            UrlRefusal::UserInfo => 2,
            UrlRefusal::Ipv6Host => 3,
            UrlRefusal::InvalidPort => 4,
            UrlRefusal::NoHost => 5,
        }
    }
    fn tool(value: RequiredTool) -> usize {
        match value {
            RequiredTool::Winget => 0,
            RequiredTool::Choco => 1,
            RequiredTool::Uninstaller => 2,
        }
    }
    fn content(value: ContentKind) -> usize {
        match value {
            ContentKind::PortableExecutable => 0,
            ContentKind::WindowsInstallerPackage => 1,
            ContentKind::Html => 2,
            ContentKind::Archive => 3,
            ContentKind::Unrecognised => 4,
        }
    }
    fn identifier_kind(value: IdentifierKind) -> usize {
        match value {
            IdentifierKind::Application => 0,
            IdentifierKind::Category => 1,
            IdentifierKind::Profile => 2,
        }
    }
    fn identifier_refusal(value: IdentifierRefusal) -> usize {
        match value {
            IdentifierRefusal::Empty => 0,
            IdentifierRefusal::TooLong => 1,
            IdentifierRefusal::ForbiddenCharacter => 2,
            IdentifierRefusal::EdgeSeparator => 3,
        }
    }
    let mut actions = BTreeSet::new();
    let mut refusals = BTreeSet::new();
    let mut tools = BTreeSet::new();
    let mut found = BTreeSet::new();
    for cause in engine_branches() {
        match cause {
            EngineCause::Io { action: value, .. } => {
                actions.insert(action(value));
            }
            EngineCause::InvalidUrl { reason, .. } => {
                refusals.insert(refusal(reason));
            }
            EngineCause::ToolMissing { tool: value } => {
                tools.insert(tool(value));
            }
            EngineCause::NotAnInstaller {
                refusal: InstallerRefusal::WrongKind { found: value, .. },
                ..
            } => {
                found.insert(content(value));
            }
            _ => {}
        }
    }
    assert_eq!(actions.len(), 8);
    assert_eq!(refusals.len(), 6);
    assert_eq!(tools.len(), 3);
    assert_eq!(found.len(), 5);
    let mut kinds = BTreeSet::new();
    let mut reasons = BTreeSet::new();
    for cause in core_branches() {
        if let CoreCause::InvalidIdentifier { kind, reason, .. } = cause {
            kinds.insert(identifier_kind(kind));
            reasons.insert(identifier_refusal(reason));
        }
    }
    assert_eq!(kinds.len(), 3);
    assert_eq!(reasons.len(), 4);
    let obstacles: BTreeSet<_> = UnattendedObstacle::ALL.iter().map(|o| *o as u8).collect();
    assert_eq!(obstacles.len(), 4);
}

/// Every class, listed through a match with no wildcard, so that a class added to the enum
/// stops this file from compiling until the match has an arm for it. That is all the compiler
/// forces: it does not force an entry in the list below, and the count asserted at the end is
/// a hand-written literal, so a class with an arm but no entry is silently never exercised.
fn every_exit_class() -> Vec<winforge_core::install::ExitClass> {
    use winforge_core::install::ExitClass;
    fn index(class: ExitClass) -> usize {
        match class {
            ExitClass::Reported => 0,
            ExitClass::RebootRequired => 1,
            ExitClass::RebootInitiated => 2,
            ExitClass::AlreadyRunning => 3,
            ExitClass::UserCancelled => 4,
            ExitClass::AnotherVersionPresent => 5,
            ExitClass::NoApplicableUpgrade => 6,
            ExitClass::NoInstalledPackage => 7,
            ExitClass::Failed => 8,
            ExitClass::Unknown => 9,
        }
    }
    let classes = vec![
        ExitClass::Reported,
        ExitClass::RebootRequired,
        ExitClass::RebootInitiated,
        ExitClass::AlreadyRunning,
        ExitClass::UserCancelled,
        ExitClass::AnotherVersionPresent,
        ExitClass::NoApplicableUpgrade,
        ExitClass::NoInstalledPackage,
        ExitClass::Failed,
        ExitClass::Unknown,
    ];
    let covered: BTreeSet<usize> = classes.iter().copied().map(index).collect();
    assert_eq!(covered.len(), 10);
    classes
}

#[test]
fn a_failure_with_no_exit_code_shows_its_cause_alone_whatever_its_class() {
    use winforge_core::plan::{FailureCause, OperationOutcome};
    use winforge_gui::texts::{failure_cause, outcome_detail};
    const LOG_ENGLISH: &str = "detail as the engine wrote it";
    let _turn = turn();
    for language in ["en", "fr"] {
        use_language(language);
        let sentence = failure_cause(&FailureCause::NotInCatalog);
        for class in every_exit_class() {
            let outcome = OperationOutcome::Failed {
                class,
                exit_code: None,
                detail: LOG_ENGLISH.to_owned(),
                cause: FailureCause::NotInCatalog,
            };
            // The engine's English is for the logs: only the typed cause is worded.
            assert_eq!(
                outcome_detail(&outcome).as_deref(),
                Some(sentence.as_str()),
                "{language}: {class:?}"
            );
            // With a code, the class does speak, and the code is named.
            let with_code = OperationOutcome::Failed {
                class,
                exit_code: Some(1603),
                detail: LOG_ENGLISH.to_owned(),
                cause: FailureCause::NotInCatalog,
            };
            let text = outcome_detail(&with_code).expect("a sentence");
            assert!(
                text.contains("1603") && text.contains(&sentence) && !text.contains(LOG_ENGLISH),
                "{text}"
            );
        }
    }
    use_language("en");
}

#[test]
fn a_refused_redirect_names_both_addresses_and_leaves_no_english_in_french() {
    let _turn = turn();
    let cause = EngineCause::HostNotAllowed {
        host: "evil.example".to_owned(),
        url: "https://evil.example".to_owned(),
        redirect: Some(RedirectOrigin {
            declared: "https://example.com/setup.exe".to_owned(),
            via: None,
        }),
    };
    use_language("en");
    assert_eq!(
        engine_cause(&cause),
        concat!(
            "Download refused: https://example.com/setup.exe redirected to ",
            "https://evil.example, and the host evil.example is not on the list of allowed hosts."
        )
    );
    use_language("fr");
    let french = engine_cause(&cause);
    assert_eq!(
        french,
        concat!(
            "Téléchargement refusé : https://example.com/setup.exe redirige vers ",
            "https://evil.example, et l'hôte evil.example ne figure pas dans la liste des ",
            "hôtes autorisés."
        )
    );
    assert!(!french.contains("through a redirect"));
    use_language("en");
}

#[test]
fn a_refusal_after_two_redirects_names_the_hop_that_redirected_in_both_languages() {
    let _turn = turn();
    let origin = Some(RedirectOrigin {
        declared: "https://a.example/x".to_owned(),
        via: Some("https://b.example/y".to_owned()),
    });
    let host = EngineCause::HostNotAllowed {
        host: "c.example".to_owned(),
        url: "https://c.example/z".to_owned(),
        redirect: origin.clone(),
    };
    let insecure = EngineCause::InsecureUrl {
        url: "http://c.example/z".to_owned(),
        redirect: origin,
    };
    use_language("en");
    assert_eq!(
        engine_cause(&host),
        concat!(
            "Download refused: https://a.example/x was redirected, https://b.example/y ",
            "redirected to https://c.example/z, and the host c.example is not on the list of ",
            "allowed hosts."
        )
    );
    assert_eq!(
        engine_cause(&insecure),
        concat!(
            "Download refused: https://a.example/x was redirected, https://b.example/y ",
            "redirected to http://c.example/z, which does not use HTTPS."
        )
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&host),
        concat!(
            "Téléchargement refusé : https://a.example/x subit une redirection, https://b.example/y ",
            "redirige vers https://c.example/z, et l'hôte c.example ne figure pas dans la ",
            "liste des hôtes autorisés."
        )
    );
    assert_eq!(
        engine_cause(&insecure),
        concat!(
            "Téléchargement refusé : https://a.example/x subit une redirection, https://b.example/y ",
            "redirige vers http://c.example/z, qui n'utilise pas HTTPS."
        )
    );
    use_language("en");
}

#[test]
fn an_insecure_refusal_after_one_redirect_does_not_say_the_catalog_declared_the_address() {
    let _turn = turn();
    let cause = EngineCause::InsecureUrl {
        url: "http://b.example/y".to_owned(),
        redirect: Some(RedirectOrigin {
            declared: "https://a.example/x".to_owned(),
            via: None,
        }),
    };
    use_language("en");
    assert_eq!(
        engine_cause(&cause),
        "Download refused: https://a.example/x redirected to http://b.example/y, which does not use HTTPS."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&cause),
        "Téléchargement refusé : https://a.example/x redirige vers http://b.example/y, qui n'utilise pas HTTPS."
    );
    use_language("en");
}

#[test]
fn a_missing_uninstaller_claims_neither_the_path_nor_an_installation() {
    let _turn = turn();
    let missing = EngineCause::ToolMissing {
        tool: RequiredTool::Uninstaller,
    };
    for language in ["en", "fr"] {
        use_language(language);
        let text = engine_cause(&missing);
        let lowered = text.to_lowercase();
        assert!(!text.contains("PATH"), "{language}: {text:?}");
        assert!(!lowered.contains("installed"), "{language}: {text:?}");
        assert!(!lowered.contains("installé"), "{language}: {text:?}");
    }
    use_language("en");
    assert_eq!(
        engine_cause(&missing),
        "The uninstall program this receipt recorded could not be found."
    );
    use_language("fr");
    assert_eq!(
        engine_cause(&missing),
        "Le programme de désinstallation enregistré dans ce reçu est introuvable."
    );
    use_language("en");
}

#[test]
fn a_failed_download_is_kept_as_a_cause_and_worded_in_the_language_shown() {
    use winforge_gui::app::{LogLine, RowState};
    use winforge_gui::texts::{log_line, state_word};
    let _turn = turn();
    let cause = EngineCause::ToolMissing {
        tool: RequiredTool::Winget,
    };
    let line = LogLine::DownloadFailed {
        name: "Alpha".to_owned(),
        cause: cause.clone(),
    };
    use_language("fr");
    assert_eq!(
        log_line(&line),
        "Alpha : téléchargement échoué. winget n'est pas installé ou n'est pas dans le PATH."
    );
    assert_eq!(
        state_word(&RowState::DownloadFailed(cause.clone())),
        "Téléchargement échoué"
    );
    use_language("en");
    assert_eq!(
        log_line(&line),
        "Alpha: download failed. winget is not installed or is not on the PATH."
    );
}

/// The typed causes of a failed operation, worded in the window in both languages.
mod failure_causes {
    use std::collections::BTreeSet;

    use winforge_core::Version;
    use winforge_core::detection::{DetectionBlocker, DetectionFailure};
    use winforge_core::install::UnattendedObstacle;
    use winforge_core::plan::{
        AcquisitionRefusal, FailureCause, IoFailureKind, PostRunDetection, StartRefusal, WhatRan,
    };
    use winforge_core::source::SourceKind;
    use winforge_gui::i18n::use_language;
    use winforge_gui::texts::{
        acquisition_refusal_cause, detection_blocker_cause, failure_cause, io_failure_kind_cause,
        post_run_detection_cause, start_refusal_cause, what_ran_label,
    };

    use super::turn;
    use crate::ENGLISH_FTL;
    use crate::ftl_text::message_text;

    /// What the system said, as it came: neither language translates it.
    const SYSTEM_WORDS: &str = "the words of the system";

    /// Words of the English messages that must not survive into a French sentence.
    ///
    /// This list is NOT a duplicate of the command line's `ENGLISH_WORDS` in
    /// `crates/winforge-cli/src/render.rs` and must stay separate: the window renders
    /// sentences and its message is capitalised (`cause-failure-not-in-catalog`, "The
    /// catalog"), while the command line renders clauses and its message is lowercase
    /// (`failure-cause-not-in-catalog`, "the catalog"). Under a case-sensitive `contains` the
    /// two spellings are disjoint, so merging the lists would make one of the two inert.
    const ENGLISH_WORDS: [&str; 10] = [
        "cannot",
        "could not",
        "needs",
        "The catalog",
        "installer",
        "without a window",
        "was not found",
        "afterwards",
        "read a reason",
        "not a success",
    ];

    /// Case-sensitive, like the sweep in `assert_worded`. Only the value side of the English
    /// messages is searched, so a word that occurs only in a key name or a comment is not
    /// certified. This does not prove that a sweep renders the message that holds the word.
    #[test]
    fn every_english_word_occurs_in_the_english_messages() {
        let english = message_text(ENGLISH_FTL);
        let vacuous: Vec<&&str> = ENGLISH_WORDS
            .iter()
            .filter(|word| !english.contains(**word))
            .collect();
        assert!(
            vacuous.is_empty(),
            "entries that occur in no English message text: {vacuous:?}"
        );
    }

    fn blocker() -> DetectionBlocker {
        DetectionBlocker::Failed {
            failure: DetectionFailure::NoCandidate,
        }
    }

    /// Each list is paired with a match that has no wildcard, so a new variant stops this file
    /// from compiling; the count then fails until the list holds it too.
    fn io_failures() -> Vec<IoFailureKind> {
        let all = vec![
            IoFailureKind::NotFound,
            IoFailureKind::PermissionDenied,
            IoFailureKind::Other {
                detail: SYSTEM_WORDS.to_owned(),
            },
            IoFailureKind::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                IoFailureKind::NotFound => 0,
                IoFailureKind::PermissionDenied => 1,
                IoFailureKind::Other { .. } => 2,
                IoFailureKind::Unknown => 3,
            })
            .collect();
        assert_eq!(covered.len(), 4);
        all
    }

    fn acquisition_refusals() -> Vec<AcquisitionRefusal> {
        let all = vec![
            AcquisitionRefusal::AddressRefused,
            AcquisitionRefusal::Unreachable,
            AcquisitionRefusal::ServerRefused,
            AcquisitionRefusal::NotAnInstaller,
            AcquisitionRefusal::TooLarge,
            AcquisitionRefusal::DigestMismatch,
            AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::NotFound,
            },
            AcquisitionRefusal::NotDownloaded,
            AcquisitionRefusal::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                AcquisitionRefusal::AddressRefused => 0,
                AcquisitionRefusal::Unreachable => 1,
                AcquisitionRefusal::ServerRefused => 2,
                AcquisitionRefusal::NotAnInstaller => 3,
                AcquisitionRefusal::TooLarge => 4,
                AcquisitionRefusal::DigestMismatch => 5,
                AcquisitionRefusal::NotSaved { .. } => 6,
                AcquisitionRefusal::NotDownloaded => 7,
                AcquisitionRefusal::Unknown => 8,
            })
            .collect();
        assert_eq!(covered.len(), 9);
        all
    }

    fn start_refusals() -> Vec<StartRefusal> {
        let all = vec![
            StartRefusal::CouldNotStart {
                failure: IoFailureKind::PermissionDenied,
            },
            StartRefusal::TimedOut { seconds: 1800 },
            StartRefusal::NeedsWindow {
                obstacle: UnattendedObstacle::NeedsWindow,
            },
            StartRefusal::LogUnavailable {
                failure: IoFailureKind::NotFound,
            },
            StartRefusal::NoInstallerFile,
            StartRefusal::UpdateNotSupported,
            StartRefusal::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                StartRefusal::CouldNotStart { .. } => 0,
                StartRefusal::TimedOut { .. } => 1,
                StartRefusal::NeedsWindow { .. } => 2,
                StartRefusal::LogUnavailable { .. } => 3,
                StartRefusal::NoInstallerFile => 4,
                StartRefusal::UpdateNotSupported => 5,
                StartRefusal::Unknown => 6,
            })
            .collect();
        assert_eq!(covered.len(), 7);
        all
    }

    fn post_run_detections() -> Vec<PostRunDetection> {
        let all = vec![
            PostRunDetection::Inconclusive { blocker: blocker() },
            PostRunDetection::NotFoundAfterwards,
            PostRunDetection::VersionsRead {
                before: Some(Version::parse("1.2.3")),
                after: Some(Version::parse("4.5.6")),
            },
            PostRunDetection::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                PostRunDetection::Inconclusive { .. } => 0,
                PostRunDetection::NotFoundAfterwards => 1,
                PostRunDetection::VersionsRead { .. } => 2,
                PostRunDetection::Unknown => 3,
            })
            .collect();
        assert_eq!(covered.len(), 4);
        all
    }

    fn programs() -> Vec<WhatRan> {
        let all = vec![
            WhatRan::Winget,
            WhatRan::Chocolatey,
            WhatRan::Msiexec,
            WhatRan::DownloadedInstaller,
            WhatRan::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                WhatRan::Winget => 0,
                WhatRan::Chocolatey => 1,
                WhatRan::Msiexec => 2,
                WhatRan::DownloadedInstaller => 3,
                WhatRan::Unknown => 4,
            })
            .collect();
        assert_eq!(covered.len(), 5);
        all
    }

    fn failure_causes() -> Vec<FailureCause> {
        let all = vec![
            FailureCause::NotInCatalog,
            FailureCause::NotInstalled,
            FailureCause::DetectionInconclusive { blocker: blocker() },
            FailureCause::ElevationRequired,
            FailureCause::SourceNotSupported {
                source: SourceKind::Store,
            },
            FailureCause::InstallerNotObtained {
                refusal: AcquisitionRefusal::DigestMismatch,
            },
            FailureCause::DriverCouldNotStart {
                refusal: StartRefusal::NoInstallerFile,
            },
            FailureCause::ProgramFailed {
                what_ran: WhatRan::Msiexec,
                after: PostRunDetection::NotFoundAfterwards,
            },
            FailureCause::Unknown,
        ];
        let covered: BTreeSet<usize> = all
            .iter()
            .map(|value| match value {
                FailureCause::NotInCatalog => 0,
                FailureCause::NotInstalled => 1,
                FailureCause::DetectionInconclusive { .. } => 2,
                FailureCause::ElevationRequired => 3,
                FailureCause::SourceNotSupported { .. } => 4,
                FailureCause::InstallerNotObtained { .. } => 5,
                FailureCause::DriverCouldNotStart { .. } => 6,
                FailureCause::ProgramFailed { .. } => 7,
                FailureCause::Unknown => 8,
            })
            .collect();
        assert_eq!(covered.len(), 9);
        all
    }

    /// The text of every value in one language.
    fn render_all<T>(values: &[T], render: impl Fn(&T) -> String, language: &str) -> Vec<String> {
        use_language(language);
        values.iter().map(render).collect()
    }

    /// Each value renders to a text of its own in each language, the French carries no
    /// English, and the system's own words come through untouched.
    fn assert_worded<T: std::fmt::Debug>(values: &[T], render: impl Fn(&T) -> String + Copy) {
        let _turn = turn();
        let english = render_all(values, render, "en");
        let french = render_all(values, render, "fr");
        use_language("en");
        for ((value, english), french) in values.iter().zip(&english).zip(&french) {
            for text in [english, french] {
                assert!(
                    !text.trim().is_empty() && !text.contains(['{', '$']),
                    "{value:?} renders as {text:?}"
                );
                assert!(!text.starts_with("No localization"), "{value:?}: {text:?}");
            }
            if english.contains(SYSTEM_WORDS) {
                assert!(french.contains(SYSTEM_WORDS), "{value:?}: {french:?}");
                continue;
            }
            assert_ne!(english, french, "{value:?} is not translated");
            for word in ENGLISH_WORDS {
                assert!(!french.contains(word), "{word:?} left in {french:?}");
            }
        }
        for texts in [&english, &french] {
            let distinct: BTreeSet<&String> = texts.iter().collect();
            assert_eq!(distinct.len(), values.len(), "two variants read alike");
        }
    }

    #[test]
    fn every_failure_cause_has_a_sentence_in_both_languages() {
        assert_worded(&failure_causes(), failure_cause);
    }

    #[test]
    fn every_acquisition_refusal_has_a_sentence_in_both_languages() {
        assert_worded(&acquisition_refusals(), acquisition_refusal_cause);
    }

    #[test]
    fn every_start_refusal_has_a_sentence_in_both_languages() {
        assert_worded(&start_refusals(), start_refusal_cause);
    }

    #[test]
    fn every_io_failure_has_a_sentence_in_both_languages() {
        assert_worded(&io_failures(), io_failure_kind_cause);
    }

    #[test]
    fn every_post_run_detection_has_a_sentence_in_both_languages() {
        assert_worded(&post_run_detections(), post_run_detection_cause);
    }

    #[test]
    fn every_program_that_ran_has_a_name_in_both_languages() {
        let _turn = turn();
        let names = render_all(&programs(), |what_ran| what_ran_label(*what_ran), "en");
        let french = render_all(&programs(), |what_ran| what_ran_label(*what_ran), "fr");
        use_language("en");
        assert!(names.iter().chain(&french).all(|name| !name.is_empty()));
        assert!(!names.iter().chain(&french).any(|name| name.contains('{')));
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), 5);
        // The fallback is the one name that is a phrase: it invents no program.
        assert_ne!(names[4], french[4]);
    }

    #[test]
    fn a_fallback_concludes_nothing_and_says_so_in_the_same_words_everywhere() {
        let _turn = turn();
        for language in ["en", "fr"] {
            use_language(language);
            let doctrine = detection_blocker_cause(&DetectionBlocker::Unknown);
            // A proper noun keeps its capital: the French sentence opens on "WinForge".
            let doctrine_clause = if doctrine.starts_with("WinForge") {
                doctrine.clone()
            } else {
                doctrine.to_lowercase()
            };
            assert_eq!(failure_cause(&FailureCause::Unknown), doctrine);
            assert_eq!(
                acquisition_refusal_cause(&AcquisitionRefusal::Unknown),
                doctrine
            );
            assert_eq!(start_refusal_cause(&StartRefusal::Unknown), doctrine);
            assert_eq!(
                post_run_detection_cause(&PostRunDetection::Unknown),
                doctrine
            );
            // Inside a sentence it is a clause, so it starts in lower case.
            assert_eq!(
                io_failure_kind_cause(&IoFailureKind::Unknown),
                doctrine_clause.trim_end_matches('.')
            );
        }
        use_language("en");
    }

    #[test]
    fn what_a_cause_holds_reaches_the_sentence() {
        let _turn = turn();
        use_language("en");
        assert_eq!(
            failure_cause(&FailureCause::DetectionInconclusive { blocker: blocker() }),
            format!(
                "Detection could not determine whether this application is installed, so it is \
                 not updated. {}",
                detection_blocker_cause(&blocker())
            )
        );
        assert!(start_refusal_cause(&StartRefusal::TimedOut { seconds: 1800 }).contains("1800"));
        assert!(
            acquisition_refusal_cause(&AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::Other {
                    detail: SYSTEM_WORDS.to_owned()
                }
            })
            .contains(SYSTEM_WORDS)
        );
        assert_eq!(
            post_run_detection_cause(&PostRunDetection::VersionsRead {
                before: None,
                after: Some(Version::parse("4.5.6")),
            }),
            "Detection read no version before and 4.5.6 afterwards."
        );
        let program = failure_cause(&FailureCause::ProgramFailed {
            what_ran: WhatRan::Chocolatey,
            after: PostRunDetection::NotFoundAfterwards,
        });
        assert!(program.contains("Chocolatey"), "{program}");
        assert!(program.contains("not found afterwards"), "{program}");
    }
}
