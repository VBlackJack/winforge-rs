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

//! Domain types shared by every crate of winforge-rs.
//!
//! This crate owns the vocabulary and holds no platform code: it describes applications,
//! their sources, how to tell whether they are installed, what a plan is, and what an
//! execution leaves behind. The Windows side of detection lives in `winforge-detect`, and
//! resolution, download and installation in `winforge-engine`.
//!
//! Two rules shape the types here.
//!
//! The first is that **detection is the authority and the exit code is advisory**. An
//! installer that returns zero has not necessarily installed anything, and one that
//! crashes may have finished its work (the shipped catalog records Recuva returning
//! `0xC0000409` on a complete installation). So [`plan::OperationOutcome`] is decided by
//! re-evaluating the application's [`detection::DetectionRule`] afterwards, and
//! [`install::ExitClass`] only explains a failure.
//!
//! The second is that **what cannot be done silently is reported, never attempted**.
//! Uninstallation is the clearest case: roughly a third of installed packages publish a
//! `QuietUninstallString`, so [`detection::UninstallMethod`] separates what the engine may
//! run unattended from what the user has to be handed as a command.

pub mod app;
pub mod catalog;
pub mod detection;
pub mod error;
pub mod ids;
pub mod install;
pub mod plan;
pub mod preferences;
pub mod profile;
pub mod receipt;
pub mod setting;
pub mod setting_record;
pub mod source;
pub mod version;

pub use app::{Application, Dependency, DependencyKind, EnvironmentRestriction};
pub use error::{CoreCause, CoreError, Result};
pub use ids::{AppId, Category, IdentifierKind, IdentifierRefusal, Priority, ProfileName};
pub use preferences::{
    PreferenceChange, Preferences, PreferencesCause, PreferencesError, UnknownValue,
    WindowLanguage, WindowTheme, read_preferences,
};
pub use setting::{RegistryValue, Setting, SettingHive, SettingId};
pub use version::Version;
