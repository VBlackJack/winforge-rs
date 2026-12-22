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

//! The bytes of the JSON files a run leaves on disk, and the file names that tell them apart.
//!
//! Four shapes are pinned here: a receipt, a resume state, an offline archive's manifest and a
//! settings record. Each one has the same three kinds of fixture, as far as its writer allows:
//! a golden (the bytes this build writes), a `-future-format` file (a format number from the
//! future, to prove the reader refuses it clearly), and a `-from-a-later-build` file (unknown
//! fields a later build might add, to prove the reader tolerates them).
//!
//! The golden tests go through the production writers, `write_receipt`, `write_resume`,
//! `write_manifest` and `apply_settings`, into a temporary directory, then read the file they
//! left back as bytes and compare it with the committed golden. Nothing in that comparison
//! calls `serde_json` itself, so a change to `write_json_durably` (compact output, a byte
//! order mark, a trailing newline) or to `write_manifest` fails it. The read-back and refusal
//! tests read the committed files with the production readers instead.
//!
//! The settings record is the one shape whose golden cannot be the finished file. The writer
//! of a record is private, so the only door is `apply_settings`, and that function stamps
//! `finished_at` with the clock when the run ends. A finished file therefore differs from one
//! run to the next, and a golden of it would have to be edited by the test before comparing,
//! which would no longer be the bytes the writer left. The golden is instead the file as it is
//! on disk at the instant the last setting is about to be written: every earlier line is
//! final, the last line carries its previous value and `outcome_not_recorded`, and there is no
//! `finished_at` yet. It is a real state of a real run (the one a power cut would leave), and
//! it is deterministic. What it does not pin is the spelling of `finished_at`, which the test
//! of the finished file reads back instead.
//!
//! The golden files under `tests/fixtures` are read at run time, so that a change to one is
//! a change to a file in the diff and not to a string baked into the binary. The receipt,
//! resume and settings goldens end without a newline, because `write_json_durably` writes
//! none; `manifest-golden.json` ends with one, because `write_manifest` pushes one. The
//! `receipt-from-a-later-build.json`, `receipt-future-format.json`,
//! `resume-from-a-later-build.json`, `manifest-from-a-later-build.json`,
//! `manifest-future-format.json`, `settings-record-from-a-later-build.json` and
//! `settings-record-future-format.json` files are written by hand and are never produced by
//! this build.
//!
//! Pinning bytes does not freeze a shape. A golden makes a change visible in the diff of one
//! file; it does not forbid the change. Updating a golden on purpose is allowed, and each
//! assertion says what else the change means.
//!
//! The `.json` fixtures carry no licence header, because JSON has no comments.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use winforge_core::detection::{
    DetectionBlocker, DetectionFailure, DetectionObstacle, InstallScope, RegistryView,
    UninstallMethod,
};
use winforge_core::ids::AppId;
use winforge_core::install::{ExitClass, UnattendedObstacle};
use winforge_core::plan::{
    AcquisitionRefusal, FailureCause, IoFailureKind, MIN_RESUME_FORMAT, OperationKind,
    OperationOutcome, PlanId, PostRunDetection, RESUME_FORMAT, ResumeReason, ResumeState,
    SkipReason, StartRefusal, WhatRan,
};
use winforge_core::receipt::{
    RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord,
};
use winforge_core::setting::{KeyPath, RegistryValue, Setting, SettingHive, SettingId, ValueName};
use winforge_core::setting_record::{
    MIN_SETTINGS_RECORD_FORMAT, PreviousValue, SETTINGS_RECORD_FORMAT, SettingOutcome,
    SettingRecordLine, SettingsRecord,
};
use winforge_core::source::{Sha256Digest, SourceKind};
use winforge_core::version::Version;
use winforge_engine::archive::{
    ArchiveError, MANIFEST_FORMAT, MIN_MANIFEST_FORMAT, Manifest, ManifestEntry, manifest_path,
    read_manifest, write_manifest,
};
use winforge_engine::error::EngineError;
use winforge_engine::receipts::{
    log_relative_path, mark_resume_taken_up, read_receipt, read_resume, receipt_path, resume_path,
    scan_resumes, write_receipt, write_resume,
};
use winforge_engine::settings::{
    RegistryAccess, SettingsError, apply_settings, read_settings_record, settings_record_path,
};

const PLAN: &str = "20261203T100000Z";

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Parses a committed fixture as plain JSON, without going through a production reader, so a
/// test can assert what the committed bytes carry.
fn committed_json(name: &str) -> serde_json::Value {
    let text = fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|error| panic!("{name} must be readable: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{name} must be valid JSON: {error}"))
}

fn ts(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

fn app(id: &str) -> AppId {
    AppId::new(id).unwrap()
}

/// Compares the bytes of a file the production writer left on disk with a committed golden
/// file, byte for byte. `consequence` says what a deliberate change of the golden also
/// requires, because that differs between a receipt and a resume state.
fn assert_file_matches_golden(written_path: &Path, golden_name: &str, consequence: &str) {
    let written = fs::read(written_path).expect("the file just written can be read back");
    let golden = fs::read(fixture_path(golden_name)).expect("the golden file can be read");
    assert!(
        written == golden,
        "the on-disk format changed: what this build writes no longer matches tests/fixtures/{golden_name}.\n\
         Either the change is wrong and must be undone, or the format was changed on purpose: \
         then update the golden file deliberately, and {consequence}\n\
         --- written ---\n{}\n--- golden ---\n{}",
        String::from_utf8_lossy(&written),
        String::from_utf8_lossy(&golden)
    );
}

fn entry(id: &str, started: &str, outcome: OperationOutcome) -> ReceiptEntry {
    ReceiptEntry {
        kind: OperationKind::Install,
        app_id: app(id),
        app_name: id.to_owned(),
        source: SourceKind::Direct,
        source_identifier: format!("https://example.com/{id}/setup.exe"),
        started_at: ts(started),
        duration_ms: 1500,
        version_before: None,
        version_after: None,
        exit_code: None,
        outcome,
        uninstall: None,
        log: None,
        artifact_sha256: None,
        digest_verified: false,
        removed_at: None,
    }
}

fn failed(cause: FailureCause) -> OperationOutcome {
    OperationOutcome::Failed {
        class: ExitClass::Failed,
        exit_code: Some(1603),
        detail: "the installer returned 1603".to_owned(),
        cause,
    }
}

/// A receipt with every timestamp and identifier frozen, covering a success, failures that
/// carry a cause, a skip with its reason, and an update.
fn rich_receipt() -> Receipt {
    let mut installed = entry(
        "alpha",
        "2026-12-03T10:00:01Z",
        OperationOutcome::Installed {
            version: Some(Version::parse("1.2.3")),
        },
    );
    installed.source = SourceKind::Winget;
    "Example.Alpha".clone_into(&mut installed.source_identifier);
    installed.version_after = Some(Version::parse("1.2.3"));
    installed.exit_code = Some(0);
    installed.uninstall = Some(UninstallRecord {
        method: UninstallMethod::PackageManager {
            manager: "winget".to_owned(),
            identifier: "Example.Alpha".to_owned(),
        },
        registered_as: Some("Alpha".to_owned()),
        uninstall_string: Some("unins000.exe".to_owned()),
        scope: Some(InstallScope::Machine),
        install_location: Some("C:\\Program Files\\Alpha".to_owned()),
        registry_key: Some("Alpha_is1".to_owned()),
        registry_view: Some(RegistryView::Bits64),
        registration: RegistrationSeen::Appeared,
        upgrade_code: Some("{0A1B2C3D-4E5F-6789-ABCD-EF0123456789}".to_owned()),
    });
    installed.log = Some(format!("logs/{PLAN}/alpha.log"));
    installed.artifact_sha256 = Some("ab".repeat(32));
    installed.digest_verified = true;
    installed.removed_at = Some(ts("2026-12-03T11:00:00Z"));

    let program_failed = entry(
        "beta",
        "2026-12-03T10:00:20Z",
        failed(FailureCause::ProgramFailed {
            what_ran: WhatRan::DownloadedInstaller,
            after: PostRunDetection::Inconclusive {
                blocker: DetectionBlocker::Failed {
                    failure: DetectionFailure::PathUnreadable {
                        path: "C:\\Program Files\\Beta".to_owned(),
                        detail: "access is denied".to_owned(),
                    },
                },
            },
        }),
    );

    let not_obtained = entry(
        "gamma",
        "2026-12-03T10:00:40Z",
        failed(FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::Other {
                    detail: "there is not enough space on the disk".to_owned(),
                },
            },
        }),
    );

    let skipped = entry(
        "delta",
        "2026-12-03T10:00:50Z",
        OperationOutcome::Skipped {
            reason: SkipReason::CannotRunUnattended {
                obstacle: UnattendedObstacle::NeedsWindow,
            },
        },
    );

    let mut updated = entry(
        "epsilon",
        "2026-12-03T10:01:00Z",
        OperationOutcome::UpdateUnverified {
            before: Some(Version::parse("2.0.0")),
            after: None,
            blocker: Some(DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::StoreApp,
            }),
        },
    );
    updated.kind = OperationKind::Update;
    updated.source = SourceKind::Winget;
    "Example.Epsilon".clone_into(&mut updated.source_identifier);
    updated.version_before = Some(Version::parse("2.0.0"));

    Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_text(PLAN),
        started_at: ts("2026-12-03T10:00:00Z"),
        finished_at: Some(ts("2026-12-03T10:02:00Z")),
        entries: vec![installed, program_failed, not_obtained, skipped, updated],
    }
}

fn resume_state() -> ResumeState {
    ResumeState {
        format: RESUME_FORMAT,
        plan_id: PlanId::from_text(PLAN),
        stopped_at: ts("2026-12-03T10:05:00Z"),
        reason: ResumeReason::RestartStarted {
            app_id: app("alpha"),
        },
        completed: vec![app("alpha")],
        remaining: vec![app("beta"), app("gamma")],
        kind: OperationKind::Update,
    }
}

#[test]
fn a_receipt_is_written_exactly_as_the_golden_file_says() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_receipt(directory.path(), &rich_receipt()).unwrap();
    assert_file_matches_golden(
        &path,
        "receipt-golden.json",
        "decide whether RECEIPT_FORMAT must move.",
    );
}

#[test]
fn a_resume_state_is_written_exactly_as_the_golden_file_says() {
    let directory = tempfile::tempdir().unwrap();
    let path = write_resume(directory.path(), &resume_state()).unwrap();
    assert_file_matches_golden(
        &path,
        "resume-golden.json",
        "decide whether RESUME_FORMAT must move.",
    );
}

#[test]
fn a_receipt_from_a_higher_format_is_refused_naming_both_numbers() {
    // Extends `receipts.rs`: `a_receipt_from_another_format_is_named_rather_than_called_corrupt`
    // with the HIGHER-than-current direction. That test builds its fixture from
    // `RECEIPT_FORMAT - 1` at run time, so it survives a bump untouched but never covers a
    // file from a later build.
    // This fixture is written by hand and must NEVER be regenerated from the current build.
    // A file produced by this build would carry whatever RECEIPT_FORMAT is today, so after a
    // bump of the constant it would silently become a readable receipt. It declares a number
    // far above any the program is likely to reach, on purpose.
    let path = fixture_path("receipt-future-format.json");
    let error = read_receipt(&path).expect_err("a higher format must be refused");
    match &error {
        EngineError::ReceiptFormat {
            found, expected, ..
        } => {
            assert_eq!(*found, 99);
            assert_eq!(*expected, RECEIPT_FORMAT);
        }
        other => panic!("expected a ReceiptFormat refusal, got {other:?}"),
    }
    let sentence = error.to_string();
    assert!(
        sentence.contains("99"),
        "the refusal must name the number found: {sentence}"
    );
    assert!(
        sentence.contains(&RECEIPT_FORMAT.to_string()),
        "the refusal must name the number expected: {sentence}"
    );
}

/// Writes `value` as a receipt file in a temporary directory and returns the directory with
/// the path, so the directory outlives the read.
fn written_receipt(value: &serde_json::Value) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(format!("{PLAN}.json"));
    fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    (directory, path)
}

#[test]
fn a_receipt_without_a_format_number_is_refused_naming_the_field() {
    let mut value = committed_json("receipt-golden.json");
    value.as_object_mut().unwrap().remove("format").unwrap();
    let (_directory, path) = written_receipt(&value);
    let error = read_receipt(&path).expect_err("a receipt with no format must be refused");
    assert!(
        error.to_string().contains("format"),
        "the refusal must name the missing field: {error}"
    );
    assert!(
        error.to_string().contains("missing field"),
        "the refusal must say the field is missing: {error}"
    );
}

#[test]
fn a_receipt_entry_without_a_kind_is_refused_naming_the_field() {
    let mut value = committed_json("receipt-golden.json");
    value["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("kind")
        .unwrap();
    let (_directory, path) = written_receipt(&value);
    let error = read_receipt(&path).expect_err("an entry with no kind must be refused");
    assert!(
        error.to_string().contains("kind"),
        "the refusal must name the missing field: {error}"
    );
}

#[test]
fn a_receipt_file_with_an_entry_lacking_digest_verified_is_refused_naming_the_field() {
    let mut value = committed_json("receipt-golden.json");
    value["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("digest_verified")
        .unwrap();
    let (_directory, path) = written_receipt(&value);
    let error = read_receipt(&path).expect_err("an entry with no digest_verified must be refused");
    assert!(
        error.to_string().contains("digest_verified"),
        "the refusal must name the missing field: {error}"
    );
}

#[test]
fn a_later_build_receipt_whose_body_does_not_parse_is_refused_as_a_format_refusal() {
    // The body is deliberately unreadable under this build's types: `entries` is a string.
    // The number must be read and refused first, so the person is told the file is newer
    // rather than that it is corrupt.
    let later = RECEIPT_FORMAT + 1;
    let value = serde_json::json!({
        "format": later,
        "plan_id": PLAN,
        "started_at": "2026-12-03T10:00:00Z",
        "entries": "a shape this build has never seen",
    });
    let (_directory, path) = written_receipt(&value);
    let error = read_receipt(&path).expect_err("a later format must be refused");
    match &error {
        EngineError::ReceiptFormat {
            found, expected, ..
        } => {
            assert_eq!(*found, later);
            assert_eq!(*expected, RECEIPT_FORMAT);
        }
        other => panic!("expected a ReceiptFormat refusal, got {other:?}"),
    }
    let sentence = error.to_string();
    assert!(sentence.contains(&later.to_string()), "{sentence}");
    assert!(sentence.contains(&RECEIPT_FORMAT.to_string()), "{sentence}");
}

#[test]
fn a_receipt_saved_with_a_byte_order_mark_reads() {
    // The fixture is a `.txt` because the typography guard refuses a byte order mark in a
    // `.json` file; the reader takes a path, so the extension does not matter to it.
    let path = fixture_path("receipt-with-byte-order-mark.txt");
    let bytes = fs::read(&path).unwrap();
    assert!(
        bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
        "the fixture must start with a byte order mark"
    );
    let read = read_receipt(&path).expect("a byte order mark must be accepted and stripped");
    let golden = read_receipt(&fixture_path("receipt-golden.json")).unwrap();
    assert_eq!(read, golden);
}

#[test]
fn a_receipt_a_later_build_could_have_written_reads_with_unknown_parts_set_aside() {
    // Hand-written like receipt-future-format.json: never regenerate it from this build. It
    // stands for a file written by a later build that has only added things, so it declares
    // the format this build reads.
    // The committed bytes must carry an unknown field at the top level (`written_by`) and one
    // inside the first entry (`a_future_entry_field`); the reader must accept the file anyway.
    let committed = committed_json("receipt-from-a-later-build.json");
    assert!(
        committed.get("written_by").is_some(),
        "receipt-from-a-later-build.json must carry the unknown top-level field `written_by`"
    );
    assert!(
        committed["entries"][0]
            .get("a_future_entry_field")
            .is_some(),
        "receipt-from-a-later-build.json must carry the unknown field `a_future_entry_field` \
         inside its first entry"
    );

    let receipt = read_receipt(&fixture_path("receipt-from-a-later-build.json"))
        .expect("a later build's additions must not make a receipt unreadable");
    assert_eq!(receipt.format, RECEIPT_FORMAT);
    // Nine entries for twelve fallback types: the entry at position 1 (`what-ran`) carries two,
    // `WhatRan` and `PostRunDetection`, both inside one `ProgramFailed`, and the entry at
    // position 4 (`cause`) carries three, `FailureCause` and the two of the test below.
    assert_eq!(receipt.entries.len(), 9);

    let outcome = |position: usize| &receipt.entries[position].outcome;
    let cause = |position: usize| match outcome(position) {
        OperationOutcome::Failed { cause, .. } => cause,
        other => panic!("entry {position} should be a failure, got {other:?}"),
    };

    // The file carries both unknown fields (asserted above) and still reads: the entry that
    // carries one has its known fields intact.
    assert_eq!(receipt.entries[0].app_id, app("future-skip"));

    assert_eq!(
        outcome(0),
        &OperationOutcome::Skipped {
            reason: SkipReason::Unknown
        },
        "SkipReason"
    );
    match cause(1) {
        FailureCause::ProgramFailed { what_ran, after } => {
            assert_eq!(*what_ran, WhatRan::Unknown, "WhatRan");
            assert_eq!(*after, PostRunDetection::Unknown, "PostRunDetection");
        }
        other => panic!("entry 1 should be ProgramFailed, got {other:?}"),
    }
    assert_eq!(
        cause(2),
        &FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::Unknown
        },
        "AcquisitionRefusal"
    );
    assert_eq!(
        cause(3),
        &FailureCause::DriverCouldNotStart {
            refusal: StartRefusal::Unknown
        },
        "StartRefusal"
    );
    assert_eq!(cause(4), &FailureCause::Unknown, "FailureCause");
    assert_eq!(
        cause(5),
        &FailureCause::InstallerNotObtained {
            refusal: AcquisitionRefusal::NotSaved {
                failure: IoFailureKind::Unknown
            }
        },
        "IoFailureKind"
    );
    assert_eq!(
        cause(6),
        &FailureCause::DetectionInconclusive {
            blocker: DetectionBlocker::Unknown
        },
        "DetectionBlocker"
    );
    assert_eq!(
        cause(7),
        &FailureCause::DetectionInconclusive {
            blocker: DetectionBlocker::Unsupported {
                obstacle: DetectionObstacle::Unknown
            }
        },
        "DetectionObstacle"
    );
    assert_eq!(
        cause(8),
        &FailureCause::DetectionInconclusive {
            blocker: DetectionBlocker::Failed {
                failure: DetectionFailure::Unknown
            }
        },
        "DetectionFailure"
    );
}

#[test]
fn an_exit_class_and_a_registration_a_later_build_invented_read_as_their_fallbacks() {
    let committed = committed_json("receipt-from-a-later-build.json");
    let written = &committed["entries"][4];
    assert_eq!(written["outcome"]["class"], "a_future_class");
    // Absence reads as `NotKnown` too, so the committed bytes must hold the invented value.
    assert_eq!(written["uninstall"]["registration"], "a_future_sighting");

    let receipt = read_receipt(&fixture_path("receipt-from-a-later-build.json"))
        .expect("a later build's additions must not make a receipt unreadable");
    let entry = &receipt.entries[4];
    match &entry.outcome {
        OperationOutcome::Failed { class, .. } => {
            assert_eq!(*class, ExitClass::Unknown, "ExitClass");
        }
        other => panic!("entry 4 should be a failure, got {other:?}"),
    }
    assert_eq!(
        entry.uninstall.as_ref().map(|record| record.registration),
        Some(RegistrationSeen::NotKnown),
        "RegistrationSeen"
    );
}

#[test]
fn a_resume_state_is_read_back_from_the_golden_file() {
    // This reads the golden file back, which keeps the two directions of the format tied to
    // one file. The write direction is `a_resume_state_is_written_exactly_as_the_golden_file_says`.
    // The direction of a file written by a later build is
    // `a_resume_state_a_later_build_could_have_written_reads_with_its_reason_set_aside`.
    let read = read_resume(&fixture_path("resume-golden.json")).unwrap();
    assert_eq!(read, resume_state());
}

// Hand-written like receipt-future-format.json and receipt-from-a-later-build.json: never
// regenerate it from this build. It stands for a file written by a later build that has only
// added things, so it declares the format this build reads; nothing else on disk pins a
// resume state's future shape apart from this file. Three things are exercised on purpose: a `reason.kind`
// this build does not know, carrying payload fields it has no field for; an unknown field at
// the top level (`written_by`); and a `kind` verb this build does know (`update`), so the test
// shows what survives next to what is set aside. The other direction, an unknown `kind` verb
// that still refuses to parse, is pinned by
// `a_resume_state_with_an_unknown_verb_still_refuses_to_parse`
// in `crates/winforge-engine/src/receipts.rs`.
#[test]
fn a_resume_state_a_later_build_could_have_written_reads_with_its_reason_set_aside() {
    // The committed bytes must carry an unknown top-level field (`written_by`); the reader
    // must accept the file anyway.
    let committed = committed_json("resume-from-a-later-build.json");
    assert!(
        committed.get("written_by").is_some(),
        "resume-from-a-later-build.json must carry the unknown top-level field `written_by`"
    );

    let read = read_resume(&fixture_path("resume-from-a-later-build.json"))
        .expect("a later build's reason must not make a resume state unreadable");
    assert_eq!(read.reason, ResumeReason::Unknown);

    // Every known field reads back exactly although the file carries the unknown `written_by`.
    let plan_id = PlanId::from_text("20261206T100000Z");
    assert_eq!(read.plan_id, plan_id);
    assert_eq!(read.stopped_at, ts("2026-12-06T10:05:00Z"));
    assert_eq!(read.completed, vec![app("alpha")]);
    assert_eq!(read.remaining, vec![app("beta"), app("gamma")]);
    // `OperationKind` has no fallback variant: a known verb reading back correctly is what
    // keeps the refusal of an unknown verb meaningful.
    assert_eq!(read.kind, OperationKind::Update);
    assert!(read.has_work());

    // A resume state from a later build must land in `pending`: landing in `unreadable` would
    // tell the user their interrupted run is damaged when it is only newer.
    let directory = tempfile::tempdir().unwrap();
    let copied = resume_path(directory.path(), &plan_id).unwrap();
    fs::write(
        &copied,
        fs::read(fixture_path("resume-from-a-later-build.json")).unwrap(),
    )
    .unwrap();
    let scan = scan_resumes(directory.path()).unwrap();
    assert_eq!(scan.pending, vec![read]);
    assert!(scan.unreadable.is_empty());
}

#[test]
fn a_resume_state_from_a_higher_format_is_refused_naming_both_numbers() {
    // Hand-written like receipt-future-format.json and never regenerated from this build: a
    // file produced today would carry whatever RESUME_FORMAT is, and would become readable
    // after a bump. It declares a number far above any the program is likely to reach.
    let error = read_resume(&fixture_path("resume-future-format.json"))
        .expect_err("a higher format must be refused");
    match &error {
        EngineError::ResumeFormat {
            found, expected, ..
        } => {
            assert_eq!(*found, 99);
            assert_eq!(*expected, RESUME_FORMAT);
        }
        other => panic!("expected a ResumeFormat refusal, got {other:?}"),
    }
    let sentence = error.to_string();
    assert!(
        sentence.contains("99"),
        "the refusal must name the number found: {sentence}"
    );
    assert!(
        sentence.contains(&RESUME_FORMAT.to_string()),
        "the refusal must name the number expected: {sentence}"
    );
}

#[test]
fn a_resume_state_below_the_minimum_format_is_refused_naming_both_numbers() {
    let mut value = committed_json("resume-golden.json");
    value["format"] = serde_json::json!(MIN_RESUME_FORMAT - 1);
    let (_directory, path) = written_resume(&value);
    let error = read_resume(&path).expect_err("a format below the minimum must be refused");
    match &error {
        EngineError::ResumeFormat {
            found, expected, ..
        } => {
            assert_eq!(*found, MIN_RESUME_FORMAT - 1);
            assert_eq!(*expected, RESUME_FORMAT);
        }
        other => panic!("expected a ResumeFormat refusal, got {other:?}"),
    }
}

#[test]
fn a_later_build_resume_state_whose_body_does_not_parse_is_refused_as_a_format_refusal() {
    // The body is deliberately unreadable under this build's types: `remaining` is a string.
    // The number must be read and refused first, so the person is told the file is newer
    // rather than that it is corrupt.
    let later = RESUME_FORMAT + 1;
    let value = serde_json::json!({
        "format": later,
        "plan_id": PLAN,
        "remaining": "a shape this build has never seen",
    });
    let (_directory, path) = written_resume(&value);
    let error = read_resume(&path).expect_err("a later format must be refused");
    match &error {
        EngineError::ResumeFormat {
            found, expected, ..
        } => {
            assert_eq!(*found, later);
            assert_eq!(*expected, RESUME_FORMAT);
        }
        other => panic!("expected a ResumeFormat refusal, got {other:?}"),
    }
    let sentence = error.to_string();
    assert!(sentence.contains(&later.to_string()), "{sentence}");
    assert!(sentence.contains(&RESUME_FORMAT.to_string()), "{sentence}");
}

/// Writes `value` as a resume state file in a temporary directory and returns the directory
/// with the path, so the directory outlives the read.
fn written_resume(value: &serde_json::Value) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = resume_path(directory.path(), &PlanId::from_text(PLAN)).unwrap();
    fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    (directory, path)
}

#[test]
fn a_resume_state_without_a_format_number_is_refused_naming_the_field() {
    // The fixture is the golden state with its `format` line removed and nothing else changed,
    // so the refusal can only come from the missing number.
    let committed = committed_json("resume-without-format.json");
    assert!(
        committed.get("format").is_none(),
        "resume-without-format.json must not carry a format number"
    );
    let error = read_resume(&fixture_path("resume-without-format.json"))
        .expect_err("a resume state with no format must be refused");
    assert!(
        error.to_string().contains("format"),
        "the refusal must name the missing field: {error}"
    );
    assert!(
        error.to_string().contains("missing field"),
        "the refusal must say the field is missing: {error}"
    );
}

#[test]
fn a_resume_state_without_a_format_number_is_reported_unreadable_by_the_scan() {
    // A refused state must surface in `unreadable`, not vanish and not land in `pending`.
    let directory = tempfile::tempdir().unwrap();
    let copied = resume_path(directory.path(), &PlanId::from_text(PLAN)).unwrap();
    fs::write(
        &copied,
        fs::read(fixture_path("resume-without-format.json")).unwrap(),
    )
    .unwrap();
    let scan = scan_resumes(directory.path()).unwrap();
    assert!(scan.pending.is_empty());
    assert_eq!(scan.unreadable.len(), 1);
}

#[test]
fn a_resume_state_without_a_kind_is_refused_naming_the_field_when_read_from_a_file() {
    let mut value = committed_json("resume-golden.json");
    value.as_object_mut().unwrap().remove("kind").unwrap();
    let (_directory, path) = written_resume(&value);
    let error = read_resume(&path).expect_err("a resume state with no kind must be refused");
    assert!(
        error.to_string().contains("kind"),
        "the refusal must name the missing field: {error}"
    );
}

#[test]
fn a_receipt_is_read_back_from_the_golden_file() {
    let read = read_receipt(&fixture_path("receipt-golden.json")).unwrap();
    assert_eq!(read, rich_receipt());
}

#[test]
fn the_file_names_keep_receipts_resumes_and_taken_up_markers_apart() {
    let directory = tempfile::tempdir().unwrap();
    let plan_id = PlanId::from_text(PLAN);
    let receipt = rich_receipt();
    let state = resume_state();

    // A receipt and a resume state of the same plan are two files.
    let receipt_file = write_receipt(directory.path(), &receipt).unwrap();
    let resume_file = write_resume(directory.path(), &state).unwrap();
    assert_eq!(
        receipt_file,
        receipt_path(directory.path(), &plan_id).unwrap()
    );
    assert_eq!(
        resume_file,
        resume_path(directory.path(), &plan_id).unwrap()
    );
    assert_ne!(receipt_file, resume_file);
    let resume_name = resume_file.file_name().unwrap().to_str().unwrap();
    assert!(resume_name.ends_with(".resume.json"), "{resume_name}");
    assert!(
        !receipt_file
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .ends_with(".resume.json")
    );

    // The scan finds the resume state, and the receipt next to it is not taken for one.
    let scan = scan_resumes(directory.path()).unwrap();
    assert_eq!(scan.pending, vec![state.clone()]);
    assert!(scan.unreadable.is_empty());

    // Stale temporaries of a save that never finished sit next to the files. They are ignored
    // by the scan, which is proven here rather than assumed, and they are the leftovers that
    // could be mistaken for the marker below.
    let mut receipt_tmp_name = receipt_file.as_os_str().to_owned();
    receipt_tmp_name.push(".tmp");
    let stale_receipt_tmp = PathBuf::from(receipt_tmp_name);
    let mut resume_tmp_name = resume_file.as_os_str().to_owned();
    resume_tmp_name.push(".tmp");
    let stale_resume_tmp = PathBuf::from(resume_tmp_name);
    fs::write(&stale_receipt_tmp, b"stale").unwrap();
    fs::write(&stale_resume_tmp, b"stale").unwrap();
    let scan = scan_resumes(directory.path()).unwrap();
    assert_eq!(scan.pending, vec![state]);
    assert!(scan.unreadable.is_empty());

    // Once taken up, the marker is neither found as a resume state nor a `.json` file. This
    // checks the extension; it matters because the receipts listing in `winforge-cli`
    // (`data.rs`), which this crate does not depend on, reads `.json` files, so a marker
    // ending in `.json` would be offered there as a receipt.
    mark_resume_taken_up(directory.path(), &plan_id).unwrap();
    assert!(!resume_file.exists());
    // The marker is whatever is left once the files this test created are set aside, and
    // exactly one name must be left. A `find` on the plan prefix could return a leftover
    // temporary instead, and the two checks below would then pass without ever looking at
    // the marker.
    let created = [&receipt_file, &stale_receipt_tmp, &stale_resume_tmp]
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned());
    let remaining: Vec<String> = fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_str().unwrap().to_owned())
        .filter(|name| !created.contains(name))
        .collect();
    assert_eq!(
        remaining.len(),
        1,
        "exactly the taken-up marker must be left: {remaining:?}"
    );
    let marker = remaining.into_iter().next().unwrap();
    assert!(
        Path::new(&marker)
            .extension()
            .is_none_or(|extension| extension != "json"),
        "the taken-up marker must not end in .json: {marker}"
    );
    assert!(
        !marker.ends_with(".resume.json"),
        "the taken-up marker must not look like a waiting resume state: {marker}"
    );
    let scan = scan_resumes(directory.path()).unwrap();
    assert!(scan.pending.is_empty());
    assert!(scan.unreadable.is_empty());
}

#[test]
fn the_golden_receipt_file_is_the_source_of_truth_for_the_log_path_layout() {
    let text = fs::read_to_string(fixture_path("receipt-golden.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_str(&text).unwrap();
    let plan_id = PlanId::from_text(golden["plan_id"].as_str().unwrap());
    let logged: Vec<&serde_json::Value> = golden["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry.get("log").is_some())
        .collect();
    assert_eq!(logged.len(), 1, "the golden file names one log");
    let entry = logged[0];
    assert_eq!(
        log_relative_path(&plan_id, entry["app_id"].as_str().unwrap()),
        entry["log"].as_str().unwrap(),
        "the log layout no longer matches the committed golden receipt"
    );
}

/// Pins the name of a resume state file to a file committed in the repository, not to a
/// string in the code. The assertions that already exist compare the name with a Rust
/// literal, so renaming every copy of the suffix at once keeps them green while every resume
/// file already on a user's disk stops being found. The suffix lives in three places in
/// production (a constant and a hard-coded format string in `receipts.rs`, and a copy in the
/// CLI crate); this test measures the writer at `resume_path` and the scanner at
/// `scan_resumes` against the same committed bytes, and learns the name from the directory
/// listing, so the committed file keeps the old name whatever the code is renamed to.
#[test]
fn a_resume_state_committed_by_an_earlier_build_is_found_and_named_by_the_current_one() {
    let directory = fixture_path("resume-tree");

    // The name is learned from the directory, never written in this test.
    let names: Vec<String> = fs::read_dir(&directory)
        .unwrap_or_else(|error| panic!("the committed resume tree must be listable: {error}"))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        names.len(),
        1,
        "the committed resume tree must hold exactly one file: {names:?}"
    );
    let committed_name = &names[0];
    // A plan identifier is a timestamp and carries no dot, so what precedes the first dot is
    // the identifier the file name declares.
    let declared_id = committed_name.split('.').next().unwrap();
    assert!(
        !declared_id.is_empty() && declared_id != committed_name,
        "the committed file name must be an identifier followed by a suffix: {committed_name}"
    );
    let plan_id = PlanId::from_text(declared_id);

    // The scanner finds the committed file and routes it to `pending`.
    let scan = scan_resumes(&directory).unwrap();
    assert!(
        scan.unreadable.is_empty(),
        "the committed resume state must be readable: {:?}",
        scan.unreadable
    );
    assert_eq!(
        scan.pending.len(),
        1,
        "the scanner no longer finds the committed resume state: {committed_name}"
    );
    assert_eq!(scan.pending[0].plan_id, plan_id);

    // The writer's path for that plan is the committed file, byte for byte in its name.
    assert_eq!(
        resume_path(&directory, &plan_id).unwrap(),
        directory.join(committed_name),
        "the writer no longer names a resume state the way the committed file is named"
    );
}

// ---------------------------------------------------------------------------------------
// The manifest of an offline archive
// ---------------------------------------------------------------------------------------

fn digest(pair: &str) -> Sha256Digest {
    Sha256Digest::parse(&pair.repeat(32)).expect("thirty-two repeats of a pair is 64 digits")
}

/// A manifest with every timestamp and number frozen. It is built field by field and not with
/// `Manifest::new`, which stamps the moment and the version of the program that is running, so
/// the golden would change with every clock tick and every release. The bytes still come from
/// the production writer: only the value handed to it is built here.
fn manifest() -> Manifest {
    Manifest {
        format: MANIFEST_FORMAT,
        created_at: ts("2026-12-03T10:00:00Z"),
        winforge_version: "0.0.0-golden".to_owned(),
        entries: vec![
            ManifestEntry {
                app_id: app("alpha"),
                url: "https://example.com/alpha/setup.exe".to_owned(),
                file: "setup.exe".to_owned(),
                bytes: 1_048_576,
                sha256: digest("ab"),
                catalog_pinned: true,
            },
            ManifestEntry {
                app_id: app("beta"),
                url: "https://example.com/beta/download?id=7".to_owned(),
                file: "beta-installer.msi".to_owned(),
                bytes: 2048,
                sha256: digest("cd"),
                catalog_pinned: false,
            },
        ],
    }
}

/// An archive folder in a temporary directory whose manifest holds exactly `bytes`, so that a
/// committed fixture can be handed to `read_manifest`, which takes the folder of an archive and
/// not the path of a file. The directory is returned so that it outlives the read.
fn archive_holding(bytes: &[u8]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let path = manifest_path(directory.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    directory
}

fn archive_holding_fixture(name: &str) -> tempfile::TempDir {
    archive_holding(&fs::read(fixture_path(name)).unwrap())
}

#[test]
fn a_manifest_is_written_exactly_as_the_golden_file_says() {
    let directory = tempfile::tempdir().unwrap();
    write_manifest(directory.path(), &manifest()).unwrap();
    assert_file_matches_golden(
        &manifest_path(directory.path()),
        "manifest-golden.json",
        "decide whether MANIFEST_FORMAT must move: an archive is packed on one computer and \
         installed from on another, by whichever build is there, so a renamed or dropped field \
         can leave an archive that is already packed unreadable. Archives written by the \
         published pre-release must stay readable, which is what MIN_MANIFEST_FORMAT records.",
    );
}

#[test]
fn a_manifest_is_read_back_from_the_golden_file() {
    let archive = archive_holding_fixture("manifest-golden.json");
    let read = read_manifest(archive.path()).expect("the golden manifest reads");
    assert_eq!(read, manifest());
}

#[test]
fn a_manifest_from_a_higher_format_is_refused_naming_both_numbers() {
    // Hand-written like receipt-future-format.json and never regenerated from this build: a
    // file produced today would carry whatever MANIFEST_FORMAT is, and would become readable
    // after a bump. It also carries a field this build has no name for, to show that the
    // number is what refuses it.
    let archive = archive_holding_fixture("manifest-future-format.json");
    let error = read_manifest(archive.path()).expect_err("a higher format must be refused");
    match &error {
        ArchiveError::ManifestFormat { found, supported } => {
            assert_eq!(*found, 99);
            assert_eq!(*supported, MANIFEST_FORMAT);
        }
        other => panic!("expected a ManifestFormat refusal, got {other:?}"),
    }
    let sentence = error.to_string();
    assert!(
        sentence.contains("99"),
        "the refusal must name the number found: {sentence}"
    );
    assert!(
        sentence.contains(&format!("{MIN_MANIFEST_FORMAT} to {MANIFEST_FORMAT}")),
        "the refusal must name the range this build reads: {sentence}"
    );
}

#[test]
fn a_manifest_below_the_minimum_format_is_refused_naming_both_numbers() {
    let mut value = committed_json("manifest-golden.json");
    value["format"] = serde_json::json!(MIN_MANIFEST_FORMAT - 1);
    let archive = archive_holding(serde_json::to_string_pretty(&value).unwrap().as_bytes());
    let error = read_manifest(archive.path()).expect_err("a format below the minimum is refused");
    match &error {
        ArchiveError::ManifestFormat { found, supported } => {
            assert_eq!(*found, MIN_MANIFEST_FORMAT - 1);
            assert_eq!(*supported, MANIFEST_FORMAT);
        }
        other => panic!("expected a ManifestFormat refusal, got {other:?}"),
    }
}

#[test]
fn a_later_build_manifest_whose_body_does_not_parse_is_refused_as_a_format_refusal() {
    // The body is deliberately unreadable under this build's types: `entries` is a string.
    // The number must be read and refused first, so the person is told the file is newer
    // rather than that it is corrupt.
    let later = MANIFEST_FORMAT + 1;
    let value = serde_json::json!({
        "format": later,
        "created_at": "2026-12-03T10:00:00Z",
        "entries": "a shape this build has never seen",
    });
    let archive = archive_holding(serde_json::to_string_pretty(&value).unwrap().as_bytes());
    let error = read_manifest(archive.path()).expect_err("a later format must be refused");
    match &error {
        ArchiveError::ManifestFormat { found, supported } => {
            assert_eq!(*found, later);
            assert_eq!(*supported, MANIFEST_FORMAT);
        }
        other => panic!("expected a ManifestFormat refusal, got {other:?}"),
    }
}

#[test]
fn a_manifest_without_a_format_number_is_refused_naming_the_field() {
    let mut value = committed_json("manifest-golden.json");
    value.as_object_mut().unwrap().remove("format").unwrap();
    let archive = archive_holding(serde_json::to_string_pretty(&value).unwrap().as_bytes());
    let error = read_manifest(archive.path()).expect_err("a manifest with no format is refused");
    let sentence = error.to_string();
    assert!(
        sentence.contains("format") && sentence.contains("missing field"),
        "the refusal must name the missing field: {sentence}"
    );
}

#[test]
fn a_manifest_a_later_build_could_have_written_reads_with_unknown_parts_set_aside() {
    // Hand-written like receipt-from-a-later-build.json: never regenerate it from this build.
    // It stands for a file written by a later build that has only added things, so it
    // declares the format this build reads. The committed bytes must carry an unknown field at
    // the top level (`written_by`) and one inside the first entry (`a_future_entry_field`);
    // the reader must accept the file anyway.
    let committed = committed_json("manifest-from-a-later-build.json");
    assert!(
        committed.get("written_by").is_some(),
        "manifest-from-a-later-build.json must carry the unknown top-level field `written_by`"
    );
    assert!(
        committed["entries"][0]
            .get("a_future_entry_field")
            .is_some(),
        "manifest-from-a-later-build.json must carry the unknown field `a_future_entry_field` \
         inside its first entry"
    );

    let archive = archive_holding_fixture("manifest-from-a-later-build.json");
    let read = read_manifest(archive.path())
        .expect("a later build's additions must not make a manifest unreadable");
    assert_eq!(read.format, MANIFEST_FORMAT);
    assert_eq!(read.created_at, ts("2026-12-06T10:00:00Z"));
    assert_eq!(read.winforge_version, "0.2.0");
    assert_eq!(read.entries.len(), 2);

    // Every known field of the entry that carries an unknown one reads back exactly.
    let alpha = read.entry(&app("alpha")).expect("alpha is in the manifest");
    assert_eq!(alpha.url, "https://example.com/alpha/setup.exe");
    assert_eq!(alpha.file, "setup.exe");
    assert_eq!(alpha.bytes, 1_048_576);
    assert_eq!(
        alpha.sha256,
        Sha256Digest::parse("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
            .unwrap()
    );
    assert!(alpha.catalog_pinned);
    let beta = read.entry(&app("beta")).expect("beta is in the manifest");
    assert!(!beta.catalog_pinned);
}

// ---------------------------------------------------------------------------------------
// The record of a settings run
// ---------------------------------------------------------------------------------------

const SETTINGS_KEY: &str = r"Software\WinForgeGolden";

fn golden_setting(id: &str, name: &str, value_name: &str, wanted: RegistryValue) -> Setting {
    Setting {
        format: None,
        id: SettingId::new(id).unwrap(),
        name: name.to_owned(),
        description: format!("{name} for the golden record."),
        hive: SettingHive::CurrentUser,
        key_path: KeyPath::new(SETTINGS_KEY).unwrap(),
        value_name: ValueName::new(value_name).unwrap(),
        wanted,
        maintainer_notes: Vec::new(),
        last_verified: None,
        verified: false,
    }
}

fn dword(value: u32) -> RegistryValue {
    RegistryValue::Dword { value }
}

fn text(value: &str) -> RegistryValue {
    RegistryValue::Sz {
        value: value.to_owned(),
    }
}

/// Five settings, chosen so that the record holds every kind of previous value (a value that
/// was there, one that was already right, one that could not be read, one of a kind this
/// build cannot write, one that was absent) and every kind of outcome.
fn golden_settings() -> Vec<Setting> {
    vec![
        golden_setting("alpha-text", "Alpha text", "AlphaText", text("new")),
        golden_setting("beta-number", "Beta number", "BetaNumber", dword(0)),
        golden_setting(
            "gamma-unreadable",
            "Gamma unreadable",
            "GammaUnreadable",
            dword(1),
        ),
        golden_setting("delta-binary", "Delta binary", "DeltaBinary", dword(1)),
        golden_setting(
            "epsilon-absent",
            "Epsilon absent",
            "EpsilonAbsent",
            text("added"),
        ),
    ]
}

/// A registry in memory that answers each read from a table and, when the value named
/// `snapshot_at` is about to be written, copies the record file as it is on disk at that
/// moment to `snapshot`. Nothing here is the writer of the record: the copy is of the bytes the
/// production writer left.
struct SnapshottingRegistry {
    reads: HashMap<&'static str, Result<PreviousValue, String>>,
    snapshot_at: &'static str,
    record: PathBuf,
    snapshot: PathBuf,
    written: RefCell<Vec<String>>,
}

impl RegistryAccess for SnapshottingRegistry {
    fn read(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        name: &ValueName,
    ) -> Result<PreviousValue, String> {
        match self.reads.get(name.as_str()) {
            Some(answer) => answer.clone(),
            None => panic!("the test registry has no answer for {name:?}"),
        }
    }

    fn write(
        &self,
        _hive: SettingHive,
        _key: &KeyPath,
        name: &ValueName,
        _value: &RegistryValue,
    ) -> Result<(), String> {
        self.written.borrow_mut().push(name.as_str().to_owned());
        if name.as_str() == self.snapshot_at {
            fs::copy(&self.record, &self.snapshot).map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

fn golden_reads() -> HashMap<&'static str, Result<PreviousValue, String>> {
    HashMap::from([
        (
            "AlphaText",
            Ok(PreviousValue::Present { value: text("old") }),
        ),
        ("BetaNumber", Ok(PreviousValue::Present { value: dword(0) })),
        ("GammaUnreadable", Err("access is denied".to_owned())),
        (
            "DeltaBinary",
            Ok(PreviousValue::Other {
                registry_type: "REG_BINARY".to_owned(),
                data_hex: "0a0b".to_owned(),
            }),
        ),
        ("EpsilonAbsent", Ok(PreviousValue::Absent)),
    ])
}

fn golden_line(
    id: &str,
    name: &str,
    value_name: &str,
    previous: PreviousValue,
    written: RegistryValue,
    outcome: SettingOutcome,
) -> SettingRecordLine {
    SettingRecordLine {
        setting_id: SettingId::new(id).unwrap(),
        name: name.to_owned(),
        hive: SettingHive::CurrentUser,
        key_path: KeyPath::new(SETTINGS_KEY).unwrap(),
        value_name: ValueName::new(value_name).unwrap(),
        previous,
        written,
        outcome,
    }
}

/// The record as it is on disk while the last of the five settings is about to be written:
/// four lines final, the fifth holding its previous value and no outcome yet, and no finish
/// time.
fn in_flight_record() -> SettingsRecord {
    SettingsRecord {
        format: SETTINGS_RECORD_FORMAT,
        plan_id: PlanId::from_text(PLAN),
        started_at: ts("2026-12-03T10:00:00Z"),
        finished_at: None,
        lines: vec![
            golden_line(
                "alpha-text",
                "Alpha text",
                "AlphaText",
                PreviousValue::Present { value: text("old") },
                text("new"),
                SettingOutcome::Written,
            ),
            golden_line(
                "beta-number",
                "Beta number",
                "BetaNumber",
                PreviousValue::Present { value: dword(0) },
                dword(0),
                SettingOutcome::AlreadyCorrect,
            ),
            golden_line(
                "gamma-unreadable",
                "Gamma unreadable",
                "GammaUnreadable",
                PreviousValue::Unknown,
                dword(1),
                SettingOutcome::Failed {
                    detail: "cannot read the value, so it was left alone: access is denied"
                        .to_owned(),
                },
            ),
            golden_line(
                "delta-binary",
                "Delta binary",
                "DeltaBinary",
                PreviousValue::Other {
                    registry_type: "REG_BINARY".to_owned(),
                    data_hex: "0a0b".to_owned(),
                },
                dword(1),
                SettingOutcome::Written,
            ),
            golden_line(
                "epsilon-absent",
                "Epsilon absent",
                "EpsilonAbsent",
                PreviousValue::Absent,
                text("added"),
                SettingOutcome::OutcomeNotRecorded,
            ),
        ],
    }
}

/// Runs the five golden settings through `apply_settings` into a fresh directory, with the
/// registry copying the record when `snapshot_at` is about to be written. Returns the
/// directory of the record, the directory of the copy, the registry and the record the call
/// returned.
fn run_golden_settings(
    snapshot_at: &'static str,
) -> (
    tempfile::TempDir,
    tempfile::TempDir,
    SnapshottingRegistry,
    SettingsRecord,
) {
    let records = tempfile::tempdir().unwrap();
    let copies = tempfile::tempdir().unwrap();
    let plan_id = PlanId::from_text(PLAN);
    let registry = SnapshottingRegistry {
        reads: golden_reads(),
        snapshot_at,
        record: settings_record_path(records.path(), &plan_id).unwrap(),
        snapshot: copies.path().join("snapshot.json"),
        written: RefCell::new(Vec::new()),
    };
    let record = apply_settings(
        &registry,
        &golden_settings(),
        plan_id,
        ts("2026-12-03T10:00:00Z"),
        records.path(),
    )
    .expect("the settings run completes");
    (records, copies, registry, record)
}

#[test]
fn a_settings_record_is_on_disk_exactly_as_the_golden_file_says_while_its_last_setting_is_written()
{
    let (_records, copies, registry, _record) = run_golden_settings("EpsilonAbsent");
    // The three writes are the three settings that needed one: the value already right and
    // the value that could not be read were not written, so the copy was taken at the last.
    assert_eq!(
        *registry.written.borrow(),
        ["AlphaText", "DeltaBinary", "EpsilonAbsent"]
    );
    assert_file_matches_golden(
        &copies.path().join("snapshot.json"),
        "settings-record-golden.json",
        "decide whether SETTINGS_RECORD_FORMAT must move: this record holds the only copy of \
         the value a run replaced, so a record that an older or a newer build can no longer \
         read is a value nobody can put back.",
    );
}

#[test]
fn a_settings_record_is_read_back_from_the_golden_file() {
    let read = read_settings_record(&fixture_path("settings-record-golden.json")).unwrap();
    assert_eq!(read, in_flight_record());
}

#[test]
fn a_finished_settings_record_carries_the_time_the_run_ended_and_reads_back_as_returned() {
    // The golden above cannot pin this, because `apply_settings` stamps `finished_at` with the
    // clock, so the bytes of a finished file differ from one run to the next. What is pinned
    // here instead is that the key is written, that it holds a timestamp, and that the file
    // reads back as the record the call returned.
    let (records, _copies, _registry, record) = run_golden_settings("");
    let path = settings_record_path(records.path(), &PlanId::from_text(PLAN)).unwrap();
    let on_disk: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let finished = on_disk["finished_at"]
        .as_str()
        .expect("a finished record carries `finished_at` as text");
    assert!(
        ts(finished) >= ts("2026-12-03T10:00:00Z"),
        "the finish time must not precede the start: {finished}"
    );
    assert_eq!(read_settings_record(&path).unwrap(), record);
    assert_eq!(
        record.lines.last().map(|line| &line.outcome),
        Some(&SettingOutcome::Written),
        "the in-flight line must have been revised once its write reported"
    );
}

#[test]
fn a_settings_record_from_a_higher_format_is_refused_naming_both_numbers() {
    // Hand-written like receipt-future-format.json and never regenerated from this build: a
    // file produced today would carry whatever SETTINGS_RECORD_FORMAT is, and would become
    // readable after a bump. Its body holds a value kind this build refuses to fold, so the
    // test also shows the number is read before the body is.
    let error = read_settings_record(&fixture_path("settings-record-future-format.json"))
        .expect_err("a higher format must be refused");
    match &error {
        SettingsError::Format {
            found, expected, ..
        } => {
            assert_eq!(*found, 99);
            assert_eq!(*expected, SETTINGS_RECORD_FORMAT);
        }
        other @ SettingsError::Engine(_) => {
            panic!("expected a Format refusal, got {other:?}")
        }
    }
    let sentence = error.to_string();
    assert!(
        sentence.contains("99"),
        "the refusal must name the number found: {sentence}"
    );
    assert!(
        sentence.contains(&format!(
            "{MIN_SETTINGS_RECORD_FORMAT} to {SETTINGS_RECORD_FORMAT}"
        )),
        "the refusal must name the range this build reads: {sentence}"
    );
}

#[test]
fn a_settings_record_below_the_minimum_format_is_refused_naming_both_numbers() {
    let mut value = committed_json("settings-record-golden.json");
    value["format"] = serde_json::json!(MIN_SETTINGS_RECORD_FORMAT - 1);
    let directory = tempfile::tempdir().unwrap();
    let path = settings_record_path(directory.path(), &PlanId::from_text(PLAN)).unwrap();
    fs::write(&path, serde_json::to_string_pretty(&value).unwrap()).unwrap();
    let error = read_settings_record(&path).expect_err("a format below the minimum is refused");
    match &error {
        SettingsError::Format {
            found, expected, ..
        } => {
            assert_eq!(*found, MIN_SETTINGS_RECORD_FORMAT - 1);
            assert_eq!(*expected, SETTINGS_RECORD_FORMAT);
        }
        other @ SettingsError::Engine(_) => {
            panic!("expected a Format refusal, got {other:?}")
        }
    }
}

#[test]
fn a_settings_record_a_later_build_could_have_written_reads_with_unknown_parts_set_aside() {
    // Hand-written like receipt-from-a-later-build.json: never regenerate it from this build.
    // It stands for a file written by a later build that has only added fields, so it declares
    // the format this build reads. The committed bytes must carry an unknown field at the top
    // level, in the first line, inside that line's previous value and inside its outcome; the
    // reader must accept the file anyway.
    //
    // This is about unknown FIELDS only. A value kind or an outcome this build does not know
    // is refused on purpose, never folded: the payload is the value a run replaced.
    let committed = committed_json("settings-record-from-a-later-build.json");
    assert!(
        committed.get("written_by").is_some(),
        "the file must carry the unknown top-level field `written_by`"
    );
    let first = &committed["lines"][0];
    assert!(first.get("a_future_line_field").is_some());
    assert!(
        first["previous"]["value"]
            .get("a_future_value_field")
            .is_some()
    );
    assert!(first["outcome"].get("a_future_outcome_field").is_some());

    let read = read_settings_record(&fixture_path("settings-record-from-a-later-build.json"))
        .expect("a later build's additions must not make a settings record unreadable");
    assert_eq!(read.format, SETTINGS_RECORD_FORMAT);
    assert_eq!(read.plan_id, PlanId::from_text("20261206T100000Z"));
    assert_eq!(read.started_at, ts("2026-12-06T10:00:00Z"));
    assert_eq!(read.finished_at, Some(ts("2026-12-06T10:00:05Z")));
    assert_eq!(read.lines.len(), 2);
    assert_eq!(
        read.lines[0],
        golden_line(
            "alpha-text",
            "Alpha text",
            "AlphaText",
            PreviousValue::Present { value: text("old") },
            text("new"),
            SettingOutcome::Written,
        )
    );
    assert_eq!(read.lines[1].previous, PreviousValue::Absent);
    assert_eq!(
        read.lines[1].outcome,
        SettingOutcome::Failed {
            detail: "cannot write the value: access is denied".to_owned()
        }
    );
}
