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

//! The theme and the language: how the window opens, and what choosing one does.
//!
//! A relay copy, the window started by another one to carry out an approved plan, neither
//! reads nor writes the preferences file: it may run as another account, and it is told the
//! look to take on its command line.

use std::ffi::OsString;
use std::path::Path;

use winforge_core::preferences::{
    PreferenceChange, Preferences, PreferencesCause, WindowLanguage, WindowTheme, read_preferences,
};
use winforge_engine::{SavePreferenceCause, save_preference};

use crate::launch::is_relay_copy;
use crate::{language_argument, profile_argument, start_argument, theme_argument};

/// How the window opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    /// The theme to draw in.
    pub theme: WindowTheme,
    /// The language to show. `None` asks Windows.
    pub language: Option<WindowLanguage>,
    /// The language the preferences page marks: the one saved in the file, or in a relay copy
    /// the one it was given. It differs from the one shown when the command line names one.
    pub saved_language: Option<WindowLanguage>,
    /// Why the preferences file cannot be used, when it cannot.
    pub trouble: Option<PreferencesCause>,
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            theme: WindowTheme::DEFAULT,
            language: None,
            saved_language: None,
            trouble: None,
        }
    }
}

impl Opening {
    /// Reads how to open from the command line and the preferences `file`, which is not
    /// opened in a relay copy. Nothing is written or created.
    #[must_use]
    pub fn read(arguments: &[OsString], file: Option<&Path>) -> Self {
        let profile = profile_argument(arguments.iter().cloned());
        let digest = start_argument(arguments.iter().cloned());
        let theme = theme_argument(arguments.iter().cloned());
        let language = language_argument(arguments.iter().cloned());
        if is_relay_copy(profile.as_deref(), digest.as_deref()) {
            return Self {
                theme: theme.unwrap_or(WindowTheme::DEFAULT),
                language,
                saved_language: language,
                trouble: None,
            };
        }
        let (preferences, trouble) = stored(file);
        Self {
            theme: theme
                .or_else(|| preferences.theme())
                .unwrap_or(WindowTheme::DEFAULT),
            language: language.or_else(|| preferences.language()),
            saved_language: preferences.language(),
            trouble,
        }
    }
}

/// What the file holds, and why it cannot be used when it cannot. A file that is absent, or
/// cannot be used, holds nothing.
fn stored(file: Option<&Path>) -> (Preferences, Option<PreferencesCause>) {
    let Some(path) = file else {
        return (Preferences::default(), None);
    };
    match read_preferences(path) {
        Ok(found) => {
            let preferences = found.unwrap_or_default();
            for unknown in preferences.unknown_values() {
                log::warn!(
                    "the preferences give {} the unknown value {:?}, so the default is used",
                    unknown.key,
                    unknown.value
                );
            }
            (preferences, None)
        }
        Err(error) => {
            log::warn!(
                "the preferences cannot be used, so the default ones are: {}",
                with_sources(&error)
            );
            (Preferences::default(), Some(error.cause()))
        }
    }
}

/// An error followed by everything it came from, for the log.
fn with_sources(error: &(dyn std::error::Error + 'static)) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// Why a choice was not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSaved {
    /// Windows gave no folder to keep the preferences in.
    NoFolder,
    /// Saving was refused or failed.
    Refused(SavePreferenceCause),
}

/// A choice of language that was not saved.
#[derive(Debug)]
pub(crate) struct RefusedLanguage {
    /// The language that was chosen.
    pub(crate) wanted: Option<WindowLanguage>,
    /// Why it was not saved.
    pub(crate) reason: NotSaved,
}

/// What the preferences page shows, and what became of the last choices.
#[derive(Debug)]
pub(crate) struct Choices {
    /// The theme on screen.
    pub(crate) theme: WindowTheme,
    /// The language the page marks.
    pub(crate) saved_language: Option<WindowLanguage>,
    /// Why the file cannot be used, as far as the window knows.
    pub(crate) trouble: Option<PreferencesCause>,
    /// Why the theme last chosen was not saved.
    pub(crate) theme_not_saved: Option<NotSaved>,
    /// The language last chosen, when it was not saved.
    pub(crate) language_not_saved: Option<RefusedLanguage>,
    /// Whether this window is a relay copy, which neither reads nor writes the preferences:
    /// see [`crate::launch::is_relay_copy`]. Unlike `App::elevated_copy`, it asks nothing
    /// about elevation and nothing about the profile.
    pub(crate) relay_copy: bool,
}

impl Choices {
    /// The choices of a window that has just opened.
    pub(crate) fn opened(opening: Opening, relay_copy: bool) -> Self {
        Self {
            theme: opening.theme,
            saved_language: opening.saved_language,
            trouble: opening.trouble,
            theme_not_saved: None,
            language_not_saved: None,
            relay_copy,
        }
    }

    /// Draws in `theme` from now on, and saves it. The theme stays when saving fails.
    pub(crate) fn choose_theme(&mut self, theme: WindowTheme, file: Option<&Path>) {
        self.theme = theme;
        match self.save(file, PreferenceChange::Theme(theme)) {
            Ok(saved) => self.take(&saved),
            Err(reason) => self.theme_not_saved = Some(reason),
        }
    }

    /// Saves the language of the next opening. The mark moves only when it was saved.
    pub(crate) fn choose_language(
        &mut self,
        language: Option<WindowLanguage>,
        file: Option<&Path>,
    ) {
        match self.save(file, PreferenceChange::Language(language)) {
            Ok(saved) => {
                // Whatever language the earlier message was about, this choice replaces it.
                self.language_not_saved = None;
                self.take(&saved);
            }
            Err(reason) => {
                self.language_not_saved = Some(RefusedLanguage {
                    wanted: language,
                    reason,
                });
            }
        }
    }

    /// Takes what the file holds after a save, and drops the messages it contradicts.
    fn take(&mut self, saved: &Preferences) {
        self.trouble = None;
        self.saved_language = saved.language();
        if saved.theme() == Some(self.theme) {
            self.theme_not_saved = None;
        }
        self.language_not_saved
            .take_if(|refused| refused.wanted == saved.language());
    }

    fn save(
        &mut self,
        file: Option<&Path>,
        change: PreferenceChange,
    ) -> Result<Preferences, NotSaved> {
        let Some(path) = file else {
            log::warn!("a preference was not saved: there is no folder for the preferences");
            return Err(NotSaved::NoFolder);
        };
        save_preference(path, change).map_err(|error| {
            log::error!("a preference was not saved: {}", with_sources(&error));
            let cause = error.cause();
            match &cause {
                // A file found damaged or of a later format now is said as at the opening.
                SavePreferenceCause::Preferences(
                    found @ (PreferencesCause::Unusable(_) | PreferencesCause::LaterFormat { .. }),
                ) => self.trouble = Some(found.clone()),
                // These come after the file was read, so it can be used.
                SavePreferenceCause::Write(_)
                | SavePreferenceCause::Preferences(PreferencesCause::Serialize { .. }) => {
                    self.trouble = None;
                }
            }
            NotSaved::Refused(cause)
        })
    }
}
