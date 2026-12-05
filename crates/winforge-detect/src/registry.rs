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

//! Reading the registry through `windows-registry`, in either view.

use windows_registry::{CLASSES_ROOT, CURRENT_USER, Key, LOCAL_MACHINE, Type};
use winforge_core::Version;
use winforge_core::detection::{
    DetectionFailure, DetectionOutcome, Hive, HiveScope, RegistryPath, RegistryView,
};

use crate::error::DetectError;
use crate::uninstall::RawEntry;

/// `ERROR_FILE_NOT_FOUND` as an HRESULT.
const NOT_FOUND: u32 = 0x8007_0002;
/// `ERROR_PATH_NOT_FOUND` as an HRESULT.
const PATH_NOT_FOUND: u32 = 0x8007_0003;

/// One concrete view; `Both` is resolved by the caller into these two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bitness {
    /// `KEY_WOW64_64KEY`.
    Bits64,
    /// `KEY_WOW64_32KEY`.
    Bits32,
}

impl Bitness {
    /// The views a rule asks for, in the order they are tried.
    pub const fn of(view: RegistryView) -> &'static [Self] {
        match view {
            RegistryView::Both => &[Self::Bits64, Self::Bits32],
            RegistryView::Bits64 => &[Self::Bits64],
            RegistryView::Bits32 => &[Self::Bits32],
        }
    }
}

/// The hives a rule asks for, in the order they are tried.
pub const fn hives_of(scope: HiveScope) -> &'static [Hive] {
    match scope {
        HiveScope::LocalMachine => &[Hive::LocalMachine],
        HiveScope::CurrentUser => &[Hive::CurrentUser],
        HiveScope::ClassesRoot => &[Hive::ClassesRoot],
        HiveScope::MachineAndUser => &[Hive::LocalMachine, Hive::CurrentUser],
    }
}

fn root(hive: Hive) -> &'static Key {
    match hive {
        Hive::LocalMachine => LOCAL_MACHINE,
        Hive::CurrentUser => CURRENT_USER,
        Hive::ClassesRoot => CLASSES_ROOT,
    }
}

/// Opens `path` for reading. `Ok(None)` means the key is not there.
pub fn open(hive: Hive, path: &str, bitness: Bitness) -> Result<Option<Key>, DetectError> {
    let mut options = root(hive).options();
    options.read();
    match bitness {
        Bitness::Bits64 => options.wow64_64(),
        Bitness::Bits32 => options.wow64_32(),
    };
    match options.open(path) {
        Ok(key) => Ok(Some(key)),
        Err(error) => {
            let code = error.code().0.cast_unsigned();
            if code == NOT_FOUND || code == PATH_NOT_FOUND {
                Ok(None)
            } else {
                Err(DetectError::Registry {
                    key: format!("{hive:?}\\{path}"),
                    message: error.message(),
                })
            }
        }
    }
}

/// A value read as text: a string as it is, a number in decimal. `None` when it is
/// missing, empty, or of a type that is neither.
pub fn read_text(key: &Key, name: &str) -> Option<String> {
    let text = match key.get_type(name).ok()? {
        Type::String | Type::ExpandString => key.get_string(name).ok()?,
        Type::U32 | Type::U64 => key.get_u64(name).ok()?.to_string(),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Reads the values an uninstall key is built from.
pub fn read_entry(key: &Key) -> RawEntry {
    RawEntry {
        display_name: read_text(key, "DisplayName"),
        display_version: read_text(key, "DisplayVersion"),
        publisher: read_text(key, "Publisher"),
        uninstall_string: read_text(key, "UninstallString"),
        quiet_uninstall_string: read_text(key, "QuietUninstallString"),
        system_component: key.get_u64("SystemComponent").ok(),
        windows_installer: key.get_u64("WindowsInstaller").ok(),
    }
}

/// Evaluates a registry detection rule.
pub fn evaluate(path: &RegistryPath, version_key: Option<&str>) -> DetectionOutcome {
    let mut first_failure: Option<DetectionFailure> = None;
    for &hive in hives_of(path.hive) {
        for &bitness in Bitness::of(path.view) {
            match open(hive, &path.path, bitness) {
                Ok(Some(key)) => {
                    let version = version_key
                        .and_then(|name| read_text(&key, name))
                        .map(Version::parse);
                    if let Some(reason) = &first_failure {
                        log::warn!(
                            "{} answered from {hive:?} while another hive refused to be read: {reason}",
                            path.path
                        );
                    }
                    return DetectionOutcome::Present { version };
                }
                Ok(None) => {}
                Err(error) => {
                    first_failure.get_or_insert(DetectionFailure::from(&error));
                }
            }
        }
    }
    match first_failure {
        Some(reason) => DetectionOutcome::Failed { reason },
        None => DetectionOutcome::Absent,
    }
}

#[cfg(test)]
mod tests {
    use super::{Hive, HiveScope, hives_of};

    #[test]
    fn every_scope_maps_to_its_own_hives_and_every_hive_stays_reachable() {
        assert_eq!(hives_of(HiveScope::LocalMachine), &[Hive::LocalMachine]);
        assert_eq!(hives_of(HiveScope::CurrentUser), &[Hive::CurrentUser]);
        assert_eq!(hives_of(HiveScope::ClassesRoot), &[Hive::ClassesRoot]);
        assert_eq!(
            hives_of(HiveScope::MachineAndUser),
            &[Hive::LocalMachine, Hive::CurrentUser]
        );
        // The four mappings above say nothing about `HiveScope::ALL`: a variant missing from
        // it would leave them intact, and only this loop would fail.
        let reachable: Vec<Hive> = HiveScope::ALL
            .iter()
            .flat_map(|scope| hives_of(*scope).iter().copied())
            .collect();
        for hive in [Hive::LocalMachine, Hive::CurrentUser, Hive::ClassesRoot] {
            assert!(
                reachable.contains(&hive),
                "{hive:?} is reachable from no scope"
            );
        }
    }
}
