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

//! The Fluent texts of the window, embedded in the binary.
//!
//! Message identifiers follow `<area>-<thing>-<detail>`: Fluent forbids a dot in an
//! identifier, so the hyphen stands where the specification writes a dot.

use std::sync::LazyLock;

use i18n_embed::fluent::{FluentLanguageLoader, fluent_language_loader};
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{DesktopLanguageRequester, LanguageLoader};
use rust_embed::RustEmbed;
use winforge_core::preferences::WindowLanguage;

#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

/// The loader holding the window's texts, with the fallback language loaded.
pub static LOADER: LazyLock<FluentLanguageLoader> = LazyLock::new(|| {
    let loader: FluentLanguageLoader = fluent_language_loader!();
    if let Err(error) = loader.load_fallback_language(&Localizations) {
        log::error!("the fallback language of the window could not be loaded: {error}");
    }
    // Values are shown as plain text: bidirectional isolation marks would draw as boxes.
    loader.set_use_isolating(false);
    loader
});

/// Looks a key up in [`LOADER`]; a key that does not exist fails the build.
macro_rules! fl {
    ($id:literal) => {{ i18n_embed_fl::fl!($crate::i18n::LOADER, $id) }};
    ($id:literal, $($args:tt)*) => {{ i18n_embed_fl::fl!($crate::i18n::LOADER, $id, $($args)*) }};
}

pub(crate) use fl;

/// Switches to `choice`, or to the best language the desktop asks for when there is none.
pub fn init(choice: Option<WindowLanguage>) {
    select_from(choice, DesktopLanguageRequester::requested_languages());
}

/// What [`init`] does, with the desktop's list given, so that the order can be tested.
pub fn select_from(choice: Option<WindowLanguage>, desktop: Vec<LanguageIdentifier>) {
    select(&requested_languages(choice, desktop));
}

/// The languages to ask for: the one chosen and no other, or the desktop's list. The embedded
/// fallback stands behind both.
#[must_use]
pub fn requested_languages(
    choice: Option<WindowLanguage>,
    desktop: Vec<LanguageIdentifier>,
) -> Vec<LanguageIdentifier> {
    let Some(choice) = choice else {
        return desktop;
    };
    match choice.as_str().parse() {
        Ok(language) => vec![language],
        Err(error) => {
            log::warn!(
                "{:?} is not a language identifier: {error}",
                choice.as_str()
            );
            desktop
        }
    }
}

/// Switches to the language named by `code`, for example `fr`. An unknown or malformed code
/// leaves the language as it was.
///
/// Reached only from tests today: the window calls [`init`] once, before iced exists, so the
/// race described on `select` is a test-harness hazard and not a product defect.
///
/// A call that names the language already selected returns at once. The comparison is on
/// the whole identifier of the first current language, not on [`current_language`], which
/// keeps only the primary subtag: a regional folder such as `i18n/fr-CA/` must never be
/// skipped as if it were `fr`. The skip keeps the selection at least as good as the rebuild
/// would produce, which is not the same as a no-op: [`init`], with no language chosen, passes
/// the desktop's whole language list, so the current selection can carry a longer fallback
/// chain than re-selecting one language would rebuild. In a debug build `rust-embed` reads the
/// `.ftl` files from disk, so a same-language call used to pick up an edited message and no
/// longer does.
///
/// The claim that the skip keeps the selection at least as good as the rebuild would produce
/// says nothing about the isolation flag. The skip removes the caller's own clearing write: a
/// same-language call that lands while another thread is inside `select`, between the swap and
/// the clear, returns at once with isolation still on, where before the early return that
/// caller's own `select` would have cleared it. This is unreachable in this tree: the interface
/// binary never calls `select`, and every test binary that switches the language holds a
/// mutex. The direction still matters: adding one French test to `interface.rs` would expose
/// that binary more than before the early return, not less.
///
/// The fallback has a sibling consequence. If `load_fallback_language` fails,
/// `load_languages` returns before its swap, so no bundles are loaded while
/// `current_languages()` is still the seeded fallback, and `set_use_isolating` is documented
/// as a no-op in that state (i18n-embed `src/fluent.rs:413-416`; `winforge-cli`
/// `src/locale.rs:110` records the same fact). A call naming the fallback then skips the
/// retry the old code performed. The sweep's `"No localization"` assertion catches it in
/// tests, and a release build embeds the assets, so this is a consequence and not a defect.
pub fn use_language(code: &str) {
    match code.parse::<LanguageIdentifier>() {
        Ok(language) => {
            if LOADER.current_languages().first() == Some(&language) {
                return;
            }
            select(&[language]);
        }
        Err(error) => log::warn!("{code:?} is not a language identifier: {error}"),
    }
}

/// The language the window is showing, as its two-letter code.
#[must_use]
pub fn current_language() -> String {
    LOADER
        .current_languages()
        .first()
        .map_or_else(|| "en".to_owned(), |language| language.language.to_string())
}

/// Switches `LOADER` to the best of `requested`. Selecting builds new bundles, which start
/// with isolation marks on, so they are turned off again.
///
/// The two steps are not atomic together. `i18n_embed::select` publishes the new bundles
/// with one swap, and only the later `set_use_isolating(false)` clears the flag, under a
/// write lock. Between the two a reader on another thread sees the new bundles with
/// isolation on, and a message with a placeable in it comes back wrapped in U+2068 and
/// U+2069. A lookup never misses, because a reader loads one consistent snapshot. That is
/// why callers must not run concurrently with a lookup.
fn select(requested: &[LanguageIdentifier]) {
    // On failure the fallback language, already loaded, stays active.
    if let Err(error) = i18n_embed::select(&*LOADER, &Localizations, requested) {
        log::warn!("the language could not be selected: {error}");
    }
    LOADER.set_use_isolating(false);
}
