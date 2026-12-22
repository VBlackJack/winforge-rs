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

//! What a run left behind.
//!
//! A receipt is the same lineage as the plan it came from: same identifier, same order,
//! one entry per operation. The product being replaced grew two separate formats, one for
//! the interface and one for the scripted deployments, and could not show one history;
//! there is one format here.
//!
//! The receipt is also what removal is built from. Each entry records how the application
//! could be taken off again, read from the uninstall registry straight after installing,
//! which is the only moment the answer is certainly about the thing just installed. An
//! entry whose [`crate::detection::UninstallMethod`] cannot run unattended is kept all
//! the same: the command is shown to the user rather than run behind their back.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::detection::{InstallScope, RegistryView, UninstallMethod};
use crate::ids::AppId;
use crate::plan::{OperationKind, OperationOutcome, PlanId};
use crate::source::SourceKind;
use crate::version::Version;

/// The format version written into every receipt, so a later reader knows what it has.
pub const RECEIPT_FORMAT: u32 = 2;

/// The oldest receipt format this build still reads.
///
/// It is 2 and not 1 because no receipt in format 1 exists anywhere: the published
/// pre-release `v0.1.0-pre.1` writes format 2. (Measured on 2026-12-07, before any build was
/// published: no receipt had ever been written.) A format number lower than this, or higher
/// than [`RECEIPT_FORMAT`], is refused.
pub const MIN_RECEIPT_FORMAT: u32 = 2;

/// Everything one run did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// The format of this file. A file without it is refused at read time.
    pub format: u32,
    /// The plan this receipt belongs to.
    pub plan_id: PlanId,
    /// When the run started.
    pub started_at: Timestamp,
    /// When it finished, or nothing if the run stopped before its whole plan was through;
    /// a resume state beside this receipt says why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<Timestamp>,
    /// One entry per operation, in the order they were carried out.
    pub entries: Vec<ReceiptEntry>,
}

impl Receipt {
    /// How many operations ended with the user having the application.
    #[must_use]
    pub fn succeeded(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.outcome.is_success())
            .count()
    }

    /// How many ended as a problem.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.outcome.is_failure())
            .count()
    }

    /// Whether the computer has to restart for the run to be finished.
    #[must_use]
    pub fn restart_pending(&self) -> bool {
        // Exhaustive on purpose, with no catch-all: a new outcome has to be classified here.
        self.entries.iter().any(|entry| match entry.outcome {
            OperationOutcome::InstalledPendingRestart { .. }
            // An update that needs a restart is a pending restart like any other.
            | OperationOutcome::UpdatedPendingRestart { .. } => true,
            OperationOutcome::Installed { .. }
            | OperationOutcome::AlreadyPresent { .. }
            | OperationOutcome::ReportedButNotDetected { .. }
            | OperationOutcome::Failed { .. }
            | OperationOutcome::Skipped { .. }
            | OperationOutcome::Updated { .. }
            | OperationOutcome::UpdateDidNotMove { .. }
            | OperationOutcome::UpdateMovedBackwards { .. }
            | OperationOutcome::UpdatedButNotDetected { .. }
            | OperationOutcome::UpdateUnverified { .. } => false,
        })
    }

    /// The entries that can be taken off again without anybody watching.
    pub fn removable(&self) -> impl Iterator<Item = &ReceiptEntry> {
        self.entries.iter().filter(|entry| entry.is_removable())
    }

    /// The entries that were installed and whose removal needs the user to run a command.
    pub fn removable_by_hand(&self) -> impl Iterator<Item = &ReceiptEntry> {
        self.entries.iter().filter(|entry| {
            entry.kind == OperationKind::Install
                && entry.outcome.is_success()
                && entry.removed_at.is_none()
                && !entry.is_removable()
                && entry.uninstall.is_some()
        })
    }

    /// The entry for one application, if the run touched it.
    #[must_use]
    pub fn entry(&self, app_id: &AppId) -> Option<&ReceiptEntry> {
        self.entries.iter().find(|entry| entry.app_id == *app_id)
    }
}

/// What happened to one application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptEntry {
    /// Which verb this entry records. The field is required: an entry without it is refused,
    /// because no receipt written without it exists.
    pub kind: OperationKind,
    /// The application.
    pub app_id: AppId,
    /// Its name, so the receipt reads on its own.
    pub app_name: String,
    /// The source that was used.
    pub source: SourceKind,
    /// What that source knew it by.
    pub source_identifier: String,
    /// When this operation started.
    pub started_at: Timestamp,
    /// How long it took, in milliseconds.
    pub duration_ms: u64,
    /// What detection found before anything was run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_before: Option<Version>,
    /// What detection found afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_after: Option<Version>,
    /// What the installer returned, when one was run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// What became of it.
    pub outcome: OperationOutcome,
    /// How it could be removed, read from the uninstall registry straight afterwards.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall: Option<UninstallRecord>,
    /// The log file this operation wrote, relative to the receipt folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    /// The SHA256 of the downloaded installer, in lower case hexadecimal, computed while
    /// it was saved. Only present when a vendor installer was downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_sha256: Option<String>,
    /// Whether the catalog pinned a digest and the download matched it. `false` with an
    /// `artifact_sha256` present means the digest was computed but there was nothing to
    /// check it against, so the installer is unverified. The field is required: an entry
    /// without it is refused.
    pub digest_verified: bool,
    /// When this program removed the application, or nothing while it is still there.
    /// A removal that is recorded here is not tried again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<Timestamp>,
}

impl ReceiptEntry {
    /// Whether this entry can be taken off again without anybody watching.
    ///
    /// Never true for an update: an update is not a claim of ownership, and its entry must
    /// not stand in for the install entry that holds the real removal method.
    #[must_use]
    pub fn is_removable(&self) -> bool {
        self.kind == OperationKind::Install
            && self.outcome.is_success()
            && self.removed_at.is_none()
            && self
                .uninstall
                .as_ref()
                .is_some_and(|record| record.method.is_unattended())
    }
}

/// How an application that was just installed could be taken off again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallRecord {
    /// The way found, which may be one that cannot run unattended.
    pub method: UninstallMethod,
    /// The name it is registered under, for the user to recognise it in Installed apps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_as: Option<String>,
    /// What was written in the uninstall registry, kept verbatim so that a method this
    /// version cannot run can still be shown to the user, or run by a later version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uninstall_string: Option<String>,
    /// Whether the registration was made for the computer or for one user, read off the
    /// registration and never inferred. Absent when no registration was found to read it
    /// from: a package manager removes by its own identifier, and when the registry holds
    /// nothing that could be matched with certainty there is no scope to report, so none is
    /// invented. Every record built from a registration carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<InstallScope>,
    /// The folder the registration publishes as `InstallLocation`, as published and trimmed,
    /// when it publishes one. Many registrations leave it empty, and then it is absent here too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_location: Option<String>,
    /// The name of the uninstall key the registration was read from, which stays when the
    /// name shown to the user changes with an update. Absent when no registration was matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_key: Option<String>,
    /// Which view of the registry holds that key: the same key name can exist in both.
    /// Absent when no registration was matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_view: Option<RegistryView>,
    /// Whether the sweep made before the installation had seen the registration. Always
    /// written by this build.
    #[serde(default)]
    pub registration: RegistrationSeen,
    /// The upgrade code of the product, when it was the only one of its family at the
    /// installation. Recorded only next to a product code. Lets a removal find the product
    /// that may have replaced this one; absent from older receipts, which then get no such
    /// offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_code: Option<String>,
}

/// What the two registry sweeps, one before the installation and one after it, saw of the
/// registration a record was built from.
///
/// It is what was seen, never a claim about who made the registration: another installer can
/// register itself during the wait of a retry, and a sweep can miss one key without saying
/// so.
///
/// A removal that nobody confirmed asks for [`RegistrationSeen::Appeared`]. A receipt written
/// without it can never gain it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationSeen {
    /// The sweep made before the installation did not list it and the sweep after it did.
    Appeared,
    /// It was listed before.
    AlreadyThere,
    /// No registration was matched, or the sweep before missed a whole registry root or found
    /// it empty, or an older build wrote the file. A value this version does not know reads as
    /// this too.
    #[default]
    #[serde(other)]
    NotKnown,
}

#[cfg(test)]
mod tests {
    use super::{RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord};
    use crate::detection::UninstallMethod;
    use crate::ids::AppId;
    use crate::plan::{OperationKind, OperationOutcome, PlanId};
    use crate::source::SourceKind;
    use crate::version::Version;
    use jiff::Timestamp;

    fn ts(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn entry(id: &str, outcome: OperationOutcome, method: Option<UninstallMethod>) -> ReceiptEntry {
        ReceiptEntry {
            kind: OperationKind::Install,
            app_id: AppId::new(id).unwrap(),
            app_name: id.to_owned(),
            source: SourceKind::Winget,
            source_identifier: "Example.Example".to_owned(),
            started_at: ts("2026-12-02T21:00:00Z"),
            duration_ms: 1_200,
            version_before: None,
            version_after: Some(Version::parse("1.2.3")),
            exit_code: Some(0),
            outcome,
            uninstall: method.map(|method| UninstallRecord {
                method,
                registered_as: Some(id.to_owned()),
                uninstall_string: None,
                scope: None,
                install_location: None,
                registry_key: None,
                registry_view: None,
                registration: RegistrationSeen::NotKnown,
                upgrade_code: None,
            }),
            log: None,
            artifact_sha256: None,
            digest_verified: false,
            removed_at: None,
        }
    }

    fn receipt(entries: Vec<ReceiptEntry>) -> Receipt {
        Receipt {
            format: RECEIPT_FORMAT,
            plan_id: PlanId::from_text("20261202T210000Z"),
            started_at: ts("2026-12-02T21:00:00Z"),
            finished_at: None,
            entries,
        }
    }

    #[test]
    fn a_receipt_counts_what_the_user_ended_up_with() {
        let receipt = receipt(vec![
            entry(
                "firefox",
                OperationOutcome::Installed { version: None },
                Some(UninstallMethod::WindowsInstaller {
                    product_code: "{1}".to_owned(),
                }),
            ),
            entry(
                "vlc",
                OperationOutcome::ReportedButNotDetected { exit_code: 0 },
                None,
            ),
        ]);
        assert_eq!(receipt.succeeded(), 1);
        assert_eq!(receipt.failed(), 1);
        assert!(!receipt.restart_pending());
    }

    #[test]
    fn only_a_successful_entry_with_a_silent_method_is_removable() {
        let silent = entry(
            "firefox",
            OperationOutcome::Installed { version: None },
            Some(UninstallMethod::QuietCommand {
                command: "unins000.exe /SILENT".to_owned(),
            }),
        );
        let windowed = entry(
            "tabby",
            OperationOutcome::Installed { version: None },
            Some(UninstallMethod::Manual {
                command: "unins000.exe".to_owned(),
            }),
        );
        let failed = entry(
            "vlc",
            OperationOutcome::Failed {
                class: crate::install::ExitClass::Failed,
                exit_code: Some(1),
                detail: "no".to_owned(),
                cause: crate::plan::FailureCause::NotInCatalog,
            },
            Some(UninstallMethod::WindowsInstaller {
                product_code: "{2}".to_owned(),
            }),
        );

        assert!(silent.is_removable());
        assert!(!windowed.is_removable());
        assert!(!failed.is_removable());

        let receipt = receipt(vec![silent, windowed, failed]);
        assert_eq!(receipt.removable().count(), 1);
        assert_eq!(receipt.removable_by_hand().count(), 1);
    }

    #[test]
    fn a_pending_restart_is_visible_on_the_receipt() {
        let receipt = receipt(vec![entry(
            "dotnet-sdk",
            OperationOutcome::InstalledPendingRestart { version: None },
            None,
        )]);
        assert!(receipt.restart_pending());
        assert_eq!(receipt.succeeded(), 1);
    }

    #[test]
    fn an_entry_can_be_found_by_application() {
        let receipt = receipt(vec![entry(
            "firefox",
            OperationOutcome::Installed { version: None },
            None,
        )]);
        assert!(receipt.entry(&AppId::new("firefox").unwrap()).is_some());
        assert!(receipt.entry(&AppId::new("vlc").unwrap()).is_none());
    }

    #[test]
    fn an_update_entry_is_never_removable_even_with_a_silent_method() {
        let mut update = entry(
            "firefox",
            OperationOutcome::Updated {
                from: Version::parse("1.0"),
                to: Version::parse("2.0"),
            },
            Some(UninstallMethod::QuietCommand {
                command: "unins000.exe /SILENT".to_owned(),
            }),
        );
        update.kind = OperationKind::Update;
        assert!(!update.is_removable());
        let mut by_hand = entry(
            "tabby",
            OperationOutcome::Updated {
                from: Version::parse("1.0"),
                to: Version::parse("2.0"),
            },
            Some(UninstallMethod::Manual {
                command: "unins000.exe".to_owned(),
            }),
        );
        by_hand.kind = OperationKind::Update;
        let receipt = receipt(vec![update, by_hand]);
        assert_eq!(receipt.removable().count(), 0);
        assert_eq!(receipt.removable_by_hand().count(), 0);
        assert_eq!(receipt.succeeded(), 2);
    }

    #[test]
    fn a_pending_restart_after_an_update_is_visible_on_the_receipt() {
        let mut update = entry(
            "dotnet-sdk",
            OperationOutcome::UpdatedPendingRestart {
                before: Some(Version::parse("1.0")),
                after: Some(Version::parse("1.0")),
            },
            None,
        );
        update.kind = OperationKind::Update;
        assert!(receipt(vec![update]).restart_pending());
    }

    #[test]
    fn an_application_gone_after_an_update_is_counted_as_failed_and_asks_for_no_restart() {
        // The readers of a new outcome are chosen on purpose: it is a failure, it is not a
        // success, and it does not make the computer restart.
        let mut gone = entry(
            "firefox",
            OperationOutcome::UpdatedButNotDetected {
                before: Some(Version::parse("1.0")),
            },
            None,
        );
        gone.kind = OperationKind::Update;
        let receipt = receipt(vec![gone]);
        assert_eq!(receipt.failed(), 1);
        assert_eq!(receipt.succeeded(), 0);
        assert!(!receipt.restart_pending());
    }

    #[test]
    fn an_entry_written_without_a_kind_is_refused_naming_the_field() {
        let mut value = serde_json::to_value(entry(
            "firefox",
            OperationOutcome::Installed { version: None },
            None,
        ))
        .unwrap();
        assert_eq!(value["kind"], "install");
        value.as_object_mut().unwrap().remove("kind");
        let error = serde_json::from_value::<ReceiptEntry>(value)
            .expect_err("an entry without a kind must be refused");
        assert!(
            error.to_string().contains("kind"),
            "the refusal must name the missing field: {error}"
        );
    }

    const UPGRADE_CODE: &str = "{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}";

    fn record(upgrade_code: Option<&str>) -> UninstallRecord {
        UninstallRecord {
            method: UninstallMethod::None,
            registered_as: None,
            uninstall_string: None,
            scope: None,
            install_location: None,
            registry_key: None,
            registry_view: None,
            registration: RegistrationSeen::NotKnown,
            upgrade_code: upgrade_code.map(str::to_owned),
        }
    }

    #[test]
    fn a_record_written_without_an_upgrade_code_reads_as_having_none() {
        let mut value = serde_json::to_value(record(Some(UPGRADE_CODE))).unwrap();
        value.as_object_mut().unwrap().remove("upgrade_code");
        let read = serde_json::from_value::<UninstallRecord>(value).unwrap();
        assert_eq!(read.upgrade_code, None);
    }

    #[test]
    fn a_record_without_an_upgrade_code_writes_no_such_key() {
        let value = serde_json::to_value(record(None)).unwrap();
        assert!(!value.as_object().unwrap().contains_key("upgrade_code"));
    }

    #[test]
    fn an_upgrade_code_survives_a_write_and_a_read() {
        let written = record(Some(UPGRADE_CODE));
        let text = serde_json::to_string(&written).unwrap();
        let read = serde_json::from_str::<UninstallRecord>(&text).unwrap();
        assert_eq!(read.upgrade_code.as_deref(), Some(UPGRADE_CODE));
    }

    #[test]
    fn an_update_kind_survives_a_round_trip() {
        let mut update = entry(
            "firefox",
            OperationOutcome::Updated {
                from: Version::parse("1.0"),
                to: Version::parse("2.0"),
            },
            None,
        );
        update.kind = OperationKind::Update;
        let text = serde_json::to_string(&update).unwrap();
        assert_eq!(serde_json::from_str::<ReceiptEntry>(&text).unwrap(), update);
    }
}
