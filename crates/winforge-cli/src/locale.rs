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

//! Choosing the language and loading the Fluent messages.
//!
//! The language is, in order: `--language`, then what the desktop asks for, then the
//! fallback of `i18n.toml`. The choice has to be known before the arguments are parsed,
//! because the help text is itself a Fluent message.

use std::ffi::OsString;

use clap::ValueEnum;
use i18n_embed::fluent::{FluentLanguageLoader, fluent_language_loader};
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{DesktopLanguageRequester, LanguageLoader};
use rust_embed::RustEmbed;

/// The Fluent files compiled into the binary.
#[derive(RustEmbed)]
#[folder = "i18n/"]
struct Localizations;

/// The flag naming the language, scanned for before the arguments are parsed.
const LANGUAGE_FLAG: &str = "--language";

/// A language the command line speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Language {
    /// English, the fallback.
    En,
    /// French.
    Fr,
}

impl Language {
    /// The language tag, which is also the name of its folder under `i18n`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    fn identifier(self) -> Option<LanguageIdentifier> {
        self.tag().parse().ok()
    }
}

/// The language named by `--language`, read from the raw arguments.
///
/// This is a scan and not a parse: it exists so that the parser can be built in the right
/// language. A value that is not a language is ignored here, and the parser then refuses
/// it with its own message.
#[must_use]
pub fn language_from_args(args: &[OsString]) -> Option<Language> {
    let mut found = None;
    let mut iterator = args.iter().skip(1);
    while let Some(argument) = iterator.next() {
        let Some(text) = argument.to_str() else {
            continue;
        };
        if text == "--" {
            break;
        }
        let value = if text == LANGUAGE_FLAG {
            iterator.next().and_then(|next| next.to_str())
        } else {
            text.strip_prefix(LANGUAGE_FLAG)
                .and_then(|rest| rest.strip_prefix('='))
        };
        if let Some(language) = value.and_then(|value| Language::from_str(value, true).ok()) {
            found = Some(language);
        }
    }
    found
}

/// A loader with the messages of the requested language, and of the fallback behind it.
///
/// Fluent normally wraps every inserted value in invisible direction marks. They show up as
/// garbage in a Windows console and in a log, so they are turned off.
#[must_use]
pub fn build_loader(requested: Option<Language>) -> FluentLanguageLoader {
    let loader = fluent_language_loader!();
    let wanted: Vec<LanguageIdentifier> = match requested.and_then(Language::identifier) {
        Some(identifier) => vec![identifier],
        None => DesktopLanguageRequester::requested_languages(),
    };
    if let Err(error) = i18n_embed::select(&loader, &Localizations, &wanted) {
        log::error!("cannot load the requested language: {error}");
        let fallback = vec![loader.fallback_language().clone()];
        if let Err(error) = loader.load_languages(&Localizations, &fallback) {
            log::error!("cannot load the fallback language: {error}");
        }
    }
    // Only bundles that are already loaded are affected, so this comes last.
    loader.set_use_isolating(false);
    loader
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use clap::ValueEnum;
    use i18n_embed::LanguageLoader;
    use winforge_i18n::SUPPORTED_LANGUAGES;

    use super::{Language, build_loader, language_from_args};

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_flag_is_found_in_both_spellings() {
        assert_eq!(
            language_from_args(&args(&["winforge", "--language", "fr", "list"])),
            Some(Language::Fr)
        );
        assert_eq!(
            language_from_args(&args(&["winforge", "list", "--language=en"])),
            Some(Language::En)
        );
        assert_eq!(language_from_args(&args(&["winforge", "list"])), None);
        assert_eq!(
            language_from_args(&args(&["winforge", "--language", "klingon"])),
            None
        );
    }

    #[test]
    fn the_languages_are_the_ones_the_workspace_supports() {
        let tags: Vec<&str> = Language::value_variants()
            .iter()
            .map(|language| language.tag())
            .collect();
        assert_eq!(tags, SUPPORTED_LANGUAGES);
    }

    #[test]
    fn the_requested_language_is_the_one_loaded() {
        let loader = build_loader(Some(Language::Fr));
        assert_eq!(loader.current_language().language.as_str(), "fr");
    }
}
