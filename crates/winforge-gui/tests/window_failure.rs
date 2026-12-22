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

//! What a window that cannot open, or cannot go on, says.
//!
//! What shows the text is handed in, so no test raises a message box. The language is
//! process-wide, so the tests that read texts take a turn on a private mutex.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Mutex;

use winforge_core::error::CoreError;
use winforge_gui::i18n::use_language;
use winforge_gui::{catalog_unreadable, finish};

/// The language is process-wide state: tests that read texts take turns.
static LANGUAGE: Mutex<()> = Mutex::new(());

fn turn(language: &str) -> std::sync::MutexGuard<'static, ()> {
    let turn = LANGUAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    use_language(language);
    turn
}

const FOLDER: &str = "scratch-logs";

fn window_error() -> iced::Error {
    iced::Error::WindowCreationFailed("no adapter".into())
}

/// Ends a window with a panic carrying `payload`, and returns what was shown and what went on
/// unwinding. The payload is made by hand, so nothing panics here but the re-raise.
fn end_in_panic(payload: Box<dyn Any + Send>) -> (Vec<String>, Box<dyn Any + Send>) {
    let mut shown = Vec::new();
    let raised = catch_unwind(AssertUnwindSafe(|| {
        finish(Err(payload), Path::new(FOLDER), |text| {
            shown.push(text.to_owned());
        })
    }))
    .expect_err("the panic goes on");
    (shown, raised)
}

fn panicked(detail: &str) -> String {
    format!(
        "WinForge met an error it cannot recover from and has to close.\n\n{detail}\n\nIf a run was in progress, it goes on while this message is open. Pressing OK ends WinForge: an installer already started may still finish, and will not be recorded.\n\nA diagnostics file may say more: {FOLDER}"
    )
}

#[test]
fn a_window_that_closed_normally_says_nothing() {
    let mut shown = Vec::new();
    let outcome = finish(Ok(Ok(())), Path::new(FOLDER), |text| {
        shown.push(text.to_owned());
    });
    assert!(outcome.is_ok());
    assert!(shown.is_empty(), "{shown:?}");
}

#[test]
fn a_window_that_cannot_be_shown_says_so_once_with_the_detail_and_the_folder() {
    let _turn = turn("en");
    let mut shown = Vec::new();
    let outcome = finish(Ok(Err(window_error())), Path::new(FOLDER), |text| {
        shown.push(text.to_owned());
    });
    assert!(
        matches!(outcome, Err(iced::Error::WindowCreationFailed(_))),
        "{outcome:?}"
    );
    assert_eq!(
        shown,
        [format!(
            "WinForge cannot show its window and has to close.\n\n{}\n\nA diagnostics file may say more: {FOLDER}",
            window_error()
        )]
    );
}

#[test]
fn a_panic_with_a_fixed_message_is_shown_once_and_goes_on() {
    let _turn = turn("en");
    let (shown, raised) = end_in_panic(Box::new("Create window"));
    assert_eq!(shown, [panicked("Create window")]);
    assert_eq!(raised.downcast_ref::<&str>(), Some(&"Create window"));
}

#[test]
fn a_panic_with_a_formatted_message_is_shown_once_and_goes_on() {
    let _turn = turn("en");
    let (shown, raised) = end_in_panic(Box::new(String::from("index 3 of 2")));
    assert_eq!(shown, [panicked("index 3 of 2")]);
    assert_eq!(
        raised.downcast_ref::<String>().map(String::as_str),
        Some("index 3 of 2")
    );
}

#[test]
fn a_panic_that_carries_no_words_is_shown_once_and_goes_on() {
    let _turn = turn("en");
    let (shown, raised) = end_in_panic(Box::new(7_u8));
    assert_eq!(shown, [panicked("The error carried no description.")]);
    assert_eq!(raised.downcast_ref::<u8>(), Some(&7));
}

#[test]
fn a_catalog_that_cannot_be_read_is_said_with_its_own_cause_and_not_blamed_on_the_window() {
    let _turn = turn("en");
    let error = CoreError::EmbeddedCatalogEmpty("apps".to_owned());
    let cause = winforge_gui::texts::core_cause(&error.cause());
    let mut shown = Vec::new();
    let returned = catalog_unreadable(error, Path::new(FOLDER), |text| {
        shown.push(text.to_owned());
    });
    assert!(matches!(returned, iced::Error::WindowCreationFailed(_)));
    assert_eq!(
        shown,
        [format!(
            "WinForge cannot read its list of applications and has to close.\n\n{cause}\n\nA diagnostics file may say more: {FOLDER}"
        )]
    );
}

#[test]
fn both_languages_hold_the_sentences_of_a_window_that_cannot_go_on() {
    let openings = [
        (
            "en",
            "WinForge cannot show its window and has to close.",
            "WinForge met an error it cannot recover from and has to close.",
            "WinForge cannot read its list of applications and has to close.",
            "A diagnostics file may say more: ",
        ),
        (
            "fr",
            "WinForge ne peut pas afficher sa fenêtre et doit se fermer.",
            "WinForge a rencontré une erreur dont il ne peut pas se remettre et doit se fermer.",
            "WinForge ne peut pas lire sa liste d'applications et doit se fermer.",
            "Un fichier de diagnostic en dit peut-être plus : ",
        ),
    ];
    for (language, failed, met_panic, catalog, diagnostics) in openings {
        let _turn = turn(language);
        let mut shown = Vec::new();
        let _outcome = finish(Ok(Err(window_error())), Path::new(FOLDER), |text| {
            shown.push(text.to_owned());
        });
        shown.extend(end_in_panic(Box::new("x")).0);
        let _error = catalog_unreadable(
            CoreError::EmbeddedCatalogEmpty("apps".to_owned()),
            Path::new(FOLDER),
            |text| shown.push(text.to_owned()),
        );
        assert_eq!(shown.len(), 3, "{language}");
        for (text, opening) in shown.iter().zip([failed, met_panic, catalog]) {
            assert!(text.starts_with(opening), "{language}: {text}");
            assert!(
                text.ends_with(&format!("{diagnostics}{FOLDER}")),
                "{language}: {text}"
            );
        }
        use_language("en");
    }
}
