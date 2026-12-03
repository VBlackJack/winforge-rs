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

/// Switches to the best language the desktop asks for.
pub fn init() {
    select(&DesktopLanguageRequester::requested_languages());
}

/// Switches to the language named by `code`, for example `fr`. An unknown or malformed code
/// leaves the language as it was.
pub fn use_language(code: &str) {
    match code.parse::<LanguageIdentifier>() {
        Ok(language) => select(&[language]),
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
fn select(requested: &[LanguageIdentifier]) {
    // On failure the fallback language, already loaded, stays active.
    if let Err(error) = i18n_embed::select(&*LOADER, &Localizations, requested) {
        log::warn!("the language could not be selected: {error}");
    }
    LOADER.set_use_isolating(false);
}
