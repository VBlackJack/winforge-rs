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

//! Receipts on disk, and how to remove what they record.
//!
//! A receipt is written per run, named by the plan identifier. For each application that
//! was installed, the way it could be removed is read from the uninstall registry straight
//! afterwards: that is the one moment the registry is certainly describing what was just
//! installed, because the entries that did not exist before the installation are the ones
//! it made.
//!
//! Removal runs only a method that [`UninstallMethod::is_unattended`] allows. Anything
//! else is returned as a command for the caller to show, because an uninstaller that opens
//! a window and waits would hang until its timeout.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use winforge_core::app::Application;
use winforge_core::detection::{InstalledPackage, Inventory, UninstallMethod};
use winforge_core::install::{ExitClass, InstallSpec, classify_exit_code};
use winforge_core::plan::{PlanId, ResumeState};
use winforge_core::receipt::{Receipt, ReceiptEntry, UninstallRecord};
use winforge_core::source::SourceKind;

use crate::drivers::{DriverSet, UninstallRequest};
use crate::error::{EngineError, Result};
use crate::runner::{ProcessSpec, run_tool, split_command_line};

const MSIEXEC: &str = "msiexec.exe";
const WINGET_MANAGER: &str = "winget";
const CHOCOLATEY_MANAGER: &str = "chocolatey";
const MIN_PARTIAL_NAME: usize = 4;

/// The file a plan's receipt is written to.
#[must_use]
pub fn receipt_path(directory: &Path, plan_id: &PlanId) -> PathBuf {
    directory.join(format!("{plan_id}.json"))
}

/// The file a plan's resume state is written to.
#[must_use]
pub fn resume_path(directory: &Path, plan_id: &PlanId) -> PathBuf {
    directory.join(format!("{plan_id}.resume.json"))
}

/// The folder an operation's log is written to, relative to the receipts folder.
#[must_use]
pub fn log_relative_path(plan_id: &PlanId, app_id: &str) -> String {
    format!("logs/{plan_id}/{app_id}.log")
}

/// Writes a receipt under `directory`, replacing one of the same plan.
///
/// # Errors
///
/// Returns an error when the folder or the file cannot be written.
pub fn write_receipt(directory: &Path, receipt: &Receipt) -> Result<PathBuf> {
    let path = receipt_path(directory, &receipt.plan_id);
    write_json(&path, receipt)?;
    Ok(path)
}

/// Reads a receipt back.
///
/// # Errors
///
/// Returns an error when the file cannot be read or is not a receipt.
pub fn read_receipt(path: &Path) -> Result<Receipt> {
    read_json(path)
}

/// Writes the state a stopped run is picked up from.
///
/// # Errors
///
/// Returns an error when the folder or the file cannot be written.
pub fn write_resume(directory: &Path, state: &ResumeState) -> Result<PathBuf> {
    let path = resume_path(directory, &state.plan_id);
    write_json(&path, state)?;
    Ok(path)
}

/// Reads a resume state back.
///
/// # Errors
///
/// Returns an error when the file cannot be read or is not a resume state.
pub fn read_resume(path: &Path) -> Result<ResumeState> {
    read_json(path)
}

/// Writes through a temporary file so that a crash leaves the previous version whole.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            EngineError::io(format!("cannot create {}", parent.display()), error)
        })?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text)
        .map_err(|error| EngineError::io(format!("cannot write {}", temporary.display()), error))?;
    fs::rename(&temporary, path)
        .map_err(|error| EngineError::io(format!("cannot save {}", path.display()), error))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path)
        .map_err(|error| EngineError::io(format!("cannot read {}", path.display()), error))?;
    serde_json::from_str(&text).map_err(|source| EngineError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads the uninstall registry, or nothing when it cannot be read. A failed scan must
/// not fail an installation that already happened.
pub fn snapshot<I: Inventory>(inventory: &I) -> Vec<InstalledPackage> {
    match inventory.installed_packages() {
        Ok(packages) => packages,
        Err(error) => {
            log::warn!("cannot read the uninstall registry: {error}");
            Vec::new()
        }
    }
}

/// Works out how an application that was just installed could be taken off again.
///
/// `before` and `after` are registry scans either side of the installation. When the
/// source was a package manager the answer is [`UninstallMethod::PackageManager`], and a
/// matching registration only fills in the name it is shown under. Otherwise the answer
/// comes from the registration itself, and there is none when nothing can be matched with
/// certainty.
#[must_use]
pub fn capture_uninstall(
    application: &Application,
    source: SourceKind,
    source_identifier: &str,
    before: &[InstalledPackage],
    after: &[InstalledPackage],
) -> Option<UninstallRecord> {
    let registration = find_registration(&application.name, before, after);
    let manager = match source {
        SourceKind::Winget | SourceKind::Store => Some(WINGET_MANAGER),
        SourceKind::Chocolatey => Some(CHOCOLATEY_MANAGER),
        SourceKind::Direct | SourceKind::WindowsFeature => None,
    };
    if let Some(manager) = manager {
        return Some(UninstallRecord {
            method: UninstallMethod::PackageManager {
                manager: manager.to_owned(),
                identifier: source_identifier.to_owned(),
            },
            registered_as: registration.map(|package| package.display_name.clone()),
            uninstall_string: registration.and_then(published_command),
        });
    }
    let package = registration?;
    Some(UninstallRecord {
        method: package.uninstall_method(),
        registered_as: Some(package.display_name.clone()),
        uninstall_string: published_command(package),
    })
}

fn published_command(package: &InstalledPackage) -> Option<String> {
    package
        .uninstall_string
        .clone()
        .or_else(|| package.quiet_uninstall_string.clone())
}

fn same_registration(left: &InstalledPackage, right: &InstalledPackage) -> bool {
    left.key == right.key && left.scope == right.scope && left.view == right.view
}

fn normalised(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The registration that belongs to the application, or nothing when it is not certain.
fn find_registration<'a>(
    application_name: &str,
    before: &[InstalledPackage],
    after: &'a [InstalledPackage],
) -> Option<&'a InstalledPackage> {
    let created: Vec<&InstalledPackage> = after
        .iter()
        .filter(|package| !before.iter().any(|old| same_registration(old, package)))
        .collect();
    let diffed = !created.is_empty();
    let pool: Vec<&InstalledPackage> = if diffed {
        created
    } else {
        after.iter().collect()
    };

    let wanted = normalised(application_name);
    if wanted.is_empty() {
        return None;
    }
    let tier = |package: &InstalledPackage| -> Option<u8> {
        let registered = normalised(&package.display_name);
        if registered == wanted {
            Some(0)
        } else if registered.contains(&wanted) {
            Some(1)
        } else if registered.len() >= MIN_PARTIAL_NAME && wanted.contains(&registered) {
            Some(2)
        } else {
            None
        }
    };

    let best = pool.iter().filter_map(|package| tier(package)).min();
    if let Some(best) = best {
        let mut matching = pool.iter().filter(|package| tier(package) == Some(best));
        let first = matching.next().copied();
        // Several equally good candidates in a scan that was not narrowed by the
        // installation cannot be told apart. Narrowed, the first is as good as any.
        return if diffed || matching.next().is_none() {
            first
        } else {
            None
        };
    }
    // Exactly one registration appeared during the installation: it is this one, even if
    // the vendor names it differently from the catalog.
    if diffed && pool.len() == 1 {
        pool.first().copied()
    } else {
        None
    }
}

/// What a removal did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemovalOutcome {
    /// The removal ran and reported success.
    Removed {
        /// What the program returned.
        exit_code: i32,
        /// Whether the computer has to restart for the removal to finish.
        restart_pending: bool,
    },
    /// The removal ran and failed, or could not be started.
    Failed {
        /// What the program returned, when it ran.
        exit_code: Option<i32>,
        /// What went wrong, in English.
        message: String,
    },
    /// Nothing was run: the way to remove it needs a person.
    ShowToUser {
        /// The command to show, when the registry published one.
        command: Option<String>,
        /// Why it was not run, in English.
        reason: String,
    },
}

/// Takes one application off again, when that can be done without anybody watching.
///
/// A Windows Installer product code is removed with `msiexec /x <code> /qn /norestart`, a
/// published quiet command is run as published, and a package manager is asked to remove
/// what it installed. Everything else comes back as [`RemovalOutcome::ShowToUser`].
#[must_use]
pub fn remove_entry(
    entry: &ReceiptEntry,
    drivers: &DriverSet,
    timeout: Duration,
) -> RemovalOutcome {
    if !entry.outcome.is_success() {
        return RemovalOutcome::ShowToUser {
            command: None,
            reason: format!("{} was not installed by this run", entry.app_name),
        };
    }
    let Some(record) = &entry.uninstall else {
        return RemovalOutcome::ShowToUser {
            command: None,
            reason: format!("no way of removing {} was recorded", entry.app_name),
        };
    };
    match &record.method {
        UninstallMethod::WindowsInstaller { product_code } => {
            remove_with_msiexec(product_code, timeout)
        }
        UninstallMethod::QuietCommand { command } => run_published_command(command, timeout),
        UninstallMethod::PackageManager {
            manager,
            identifier,
        } => remove_with_manager(manager, identifier, drivers, timeout),
        UninstallMethod::Manual { command } => RemovalOutcome::ShowToUser {
            command: Some(command.clone()),
            reason: "this uninstaller opens a window, so it is not run unattended".to_owned(),
        },
        UninstallMethod::None => RemovalOutcome::ShowToUser {
            command: None,
            reason: "the application publishes no way of removing it".to_owned(),
        },
    }
}

fn remove_with_msiexec(product_code: &str, timeout: Duration) -> RemovalOutcome {
    let looks_like_code = product_code.len() > 2
        && product_code.starts_with('{')
        && product_code.ends_with('}')
        && product_code
            .chars()
            .all(|character| character.is_ascii_hexdigit() || "{}-".contains(character));
    if !looks_like_code {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: format!("{product_code:?} is not a Windows Installer product code"),
        };
    }
    let arguments = ["/x", product_code, "/qn", "/norestart"]
        .map(str::to_owned)
        .to_vec();
    run_removal(&ProcessSpec::new(MSIEXEC, arguments, timeout))
}

fn run_published_command(command: &str, timeout: Duration) -> RemovalOutcome {
    let (program, tail) = split_command_line(command);
    if program.is_empty() {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: "the published uninstall command is empty".to_owned(),
        };
    }
    let mut spec = ProcessSpec::new(program, Vec::new(), timeout);
    spec.raw_tail = tail;
    run_removal(&spec)
}

fn run_removal(spec: &ProcessSpec) -> RemovalOutcome {
    match run_tool("the uninstaller", spec) {
        Ok(result) => classify_removal(result.exit_code),
        Err(error) => RemovalOutcome::Failed {
            exit_code: None,
            message: error.to_string(),
        },
    }
}

fn classify_removal(exit_code: i32) -> RemovalOutcome {
    match classify_exit_code(exit_code, &InstallSpec::default()) {
        ExitClass::Reported => RemovalOutcome::Removed {
            exit_code,
            restart_pending: false,
        },
        ExitClass::RebootRequired | ExitClass::RebootInitiated => RemovalOutcome::Removed {
            exit_code,
            restart_pending: true,
        },
        ExitClass::AlreadyRunning => RemovalOutcome::Failed {
            exit_code: Some(exit_code),
            message: "another installation is in progress (1618); try again when it ends"
                .to_owned(),
        },
        ExitClass::UserCancelled | ExitClass::AnotherVersionPresent | ExitClass::Failed => {
            RemovalOutcome::Failed {
                exit_code: Some(exit_code),
                message: format!("the uninstaller returned {exit_code}"),
            }
        }
    }
}

fn remove_with_manager(
    manager: &str,
    identifier: &str,
    drivers: &DriverSet,
    timeout: Duration,
) -> RemovalOutcome {
    let kind = match manager {
        WINGET_MANAGER => SourceKind::Winget,
        CHOCOLATEY_MANAGER => SourceKind::Chocolatey,
        other => {
            return RemovalOutcome::ShowToUser {
                command: None,
                reason: format!("the package manager {other} is not one this version can drive"),
            };
        }
    };
    let Some(driver) = drivers.for_source(kind) else {
        return RemovalOutcome::Failed {
            exit_code: None,
            message: format!("no driver is available for {manager}"),
        };
    };
    let request = UninstallRequest {
        identifier,
        log_path: None,
        timeout,
    };
    match driver.uninstall(&request) {
        Ok(report) => match report.class {
            ExitClass::Reported => RemovalOutcome::Removed {
                exit_code: report.exit_code.unwrap_or(0),
                restart_pending: false,
            },
            ExitClass::RebootRequired | ExitClass::RebootInitiated => RemovalOutcome::Removed {
                exit_code: report.exit_code.unwrap_or(0),
                restart_pending: true,
            },
            _ => RemovalOutcome::Failed {
                exit_code: report.exit_code,
                message: report.message,
            },
        },
        Err(error) => RemovalOutcome::Failed {
            exit_code: None,
            message: error.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use winforge_core::detection::{InstallScope, InstalledPackage, RegistryView};

    use super::find_registration;

    fn package(key: &str, name: &str) -> InstalledPackage {
        InstalledPackage {
            key: key.to_owned(),
            display_name: name.to_owned(),
            display_version: None,
            publisher: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            msi_product_code: None,
            scope: InstallScope::Machine,
            view: RegistryView::Bits64,
        }
    }

    #[test]
    fn the_registration_that_appeared_during_the_installation_is_the_one() {
        let old = package("a", "Mozilla Firefox (x64 en-US)");
        let new = package("b", "Mozilla Firefox (x64 fr)");
        let before = vec![old.clone()];
        let after = vec![old, new];
        let found = find_registration("Firefox", &before, &after).unwrap();
        assert_eq!(found.key, "b");
    }

    #[test]
    fn a_single_new_registration_is_taken_even_when_named_differently() {
        let before = vec![package("a", "Something Else")];
        let after = vec![
            package("a", "Something Else"),
            package("b", "ACME Suite Pro"),
        ];
        assert_eq!(
            find_registration("Widget", &before, &after).unwrap().key,
            "b"
        );
    }

    #[test]
    fn two_equally_good_candidates_in_an_unnarrowed_scan_give_no_answer() {
        let after = vec![package("a", "Tool (x86)"), package("b", "Tool (x64)")];
        assert!(find_registration("Tool", &after, &after).is_none());
    }
}
