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

//! What the format numbers freeze: the closed lists a file can hold, and what an absent key
//! means.
//!
//! An enum without a `#[serde(other)]` variant makes a reader refuse the whole file when it
//! meets a name it does not know. A build that adds a name to such a list therefore writes a
//! higher format number, only in a file that holds the new name, and a rewrite never lowers a
//! number. Nothing in the compiler says so, which is why the names and the numbers are pinned
//! here.
//!
//! The names are not written down a second time by hand from the source: they are read out of
//! the error serde gives for an invented value, which lists what the reader accepts.
//!
//! The table of which list reaches which file was made by following the types from the root
//! type of each file. A new field of an enum type does not fail these tests by itself: it has
//! to be added to the table by whoever adds it.
//!
//! `MANIFEST_FORMAT` belongs to the engine crate, which this crate cannot see. The manifest of
//! an archive holds no enum.

use std::collections::BTreeSet;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use winforge_core::app::{
    APPLICATION_FORMAT, Application, DependencyKind, Environment, EnvironmentRestriction,
};
use winforge_core::catalog::toml_io::{parse_application, parse_profile, parse_setting};
use winforge_core::detection::{
    DetectionRule, FileCandidate, HiveScope, InstallScope, PathRoot, RegistryPath, RegistryView,
    UninstallMethod,
};
use winforge_core::ids::{AppId, Category, Priority, ProfileName};
use winforge_core::install::{ExitClass, InstallSpec, InstallerFamily, UnattendedObstacle};
use winforge_core::plan::{
    FailureCause, OperationKind, OperationOutcome, PlanId, PostRunDetection, RESUME_FORMAT,
    UpdateGap, WhatRan,
};
use winforge_core::preferences::PREFERENCES_FORMAT;
use winforge_core::profile::{PROFILE_FORMAT, Profile, ProfileEntry, ProfileSetting};
use winforge_core::receipt::{
    RECEIPT_FORMAT, Receipt, ReceiptEntry, RegistrationSeen, UninstallRecord,
};
use winforge_core::setting::{
    KeyPath, RegistryValue, SETTING_FORMAT, Setting, SettingHive, SettingId, ValueName,
};
use winforge_core::setting_record::{PreviousValue, SETTINGS_RECORD_FORMAT, SettingOutcome};
use winforge_core::source::{DirectSource, SourceKind, SourceSpec, UrlResolver};
use winforge_core::version::Version;

/// A name no build will ever give a variant.
const INVENTED: &str = "a_value_no_build_defines";

const DECIDE: &str = "Decide whether the number of the files this list reaches rises for a file \
                      holding the new value, write it in docs/format.md, then edit the table of \
                      this test.";

/// A closed list that a file can hold and that has no fallback.
struct Closed {
    name: &'static str,
    read_invented: fn() -> Result<(), serde_json::Error>,
    names: &'static [&'static str],
}

/// Reads an invented value as a list whose values are bare words.
fn word<T: DeserializeOwned>() -> Result<(), serde_json::Error> {
    serde_json::from_value::<T>(Value::from(INVENTED)).map(drop)
}

/// Reads an invented value as a list whose values are tables tagged by `kind`.
fn tagged<T: DeserializeOwned>() -> Result<(), serde_json::Error> {
    serde_json::from_value::<T>(json!({ "kind": INVENTED })).map(drop)
}

const CLOSED: &[Closed] = &[
    Closed {
        name: "DependencyKind",
        read_invented: word::<DependencyKind>,
        names: &["required", "recommended", "optional"],
    },
    Closed {
        name: "Environment",
        read_invented: word::<Environment>,
        names: &[
            "physical-machine",
            "windows-sandbox",
            "hyper-v",
            "vmware",
            "virtualbox",
        ],
    },
    Closed {
        name: "EnvironmentRestriction",
        read_invented: tagged::<EnvironmentRestriction>,
        names: &["excluded_in", "only_in"],
    },
    Closed {
        name: "InstallScope",
        read_invented: word::<InstallScope>,
        names: &["machine", "user"],
    },
    Closed {
        name: "OperationKind",
        read_invented: word::<OperationKind>,
        names: &["install", "update"],
    },
    Closed {
        name: "OperationOutcome",
        read_invented: tagged::<OperationOutcome>,
        names: &[
            "installed",
            "already_present",
            "installed_pending_restart",
            "reported_but_not_detected",
            "failed",
            "skipped",
            "updated",
            "updated_pending_restart",
            "update_did_not_move",
            "update_moved_backwards",
            "updated_but_not_detected",
            "update_unverified",
        ],
    },
    Closed {
        name: "PathRoot",
        read_invented: word::<PathRoot>,
        names: &[
            "program_files",
            "program_files_x86",
            "program_data",
            "app_data_roaming",
            "app_data_local",
            "windows",
            "system",
            "user_profile",
            "system_drive",
        ],
    },
    Closed {
        name: "PreviousValue",
        read_invented: tagged::<PreviousValue>,
        // `unknown` is a value of its own here, "could not be read", and not a fallback.
        names: &["absent", "present", "other", "unknown"],
    },
    Closed {
        name: "RegistryValue",
        read_invented: tagged::<RegistryValue>,
        names: &["dword", "sz"],
    },
    Closed {
        name: "RegistryView",
        read_invented: word::<RegistryView>,
        names: &["both", "bits64", "bits32"],
    },
    Closed {
        name: "SettingHive",
        read_invented: word::<SettingHive>,
        names: &["HKCU"],
    },
    Closed {
        name: "SettingOutcome",
        read_invented: tagged::<SettingOutcome>,
        names: &[
            "written",
            "already_correct",
            "outcome_not_recorded",
            "failed",
        ],
    },
    Closed {
        name: "SourceKind",
        read_invented: word::<SourceKind>,
        names: &["winget", "chocolatey", "store", "direct", "windows_feature"],
    },
    Closed {
        name: "SourceSpec",
        read_invented: tagged::<SourceSpec>,
        names: &["winget", "chocolatey", "store", "direct", "windows_feature"],
    },
    Closed {
        name: "UnattendedObstacle",
        read_invented: word::<UnattendedObstacle>,
        names: &[
            "response_file_required",
            "deployed_by_package_manager",
            "family_not_recorded",
            "needs_window",
        ],
    },
    Closed {
        name: "UninstallMethod",
        read_invented: tagged::<UninstallMethod>,
        names: &[
            "windows_installer",
            "quiet_command",
            "package_manager",
            "manual",
            "none",
        ],
    },
    Closed {
        name: "UpdateGap",
        read_invented: tagged::<UpdateGap>,
        names: &[
            "check_failed",
            "winget_did_not_list",
            "installed_version_unreadable",
            "several_installs",
            "row_unreadable",
            "store_source",
            "no_winget_source",
            "prefers_another_source",
        ],
    },
];

/// A file number, the value it is pinned at, and the closed lists a file of that kind can hold.
struct Numbered {
    constant: &'static str,
    value: u32,
    pinned: u32,
    lists: &'static [&'static str],
}

const NUMBERED: &[Numbered] = &[
    Numbered {
        constant: "RECEIPT_FORMAT",
        value: RECEIPT_FORMAT,
        pinned: 2,
        lists: &[
            "Environment",
            "InstallScope",
            "OperationKind",
            "OperationOutcome",
            "RegistryView",
            "SourceKind",
            "UnattendedObstacle",
            "UninstallMethod",
            "UpdateGap",
        ],
    },
    Numbered {
        constant: "RESUME_FORMAT",
        value: RESUME_FORMAT,
        pinned: 1,
        lists: &["OperationKind"],
    },
    Numbered {
        constant: "APPLICATION_FORMAT",
        value: APPLICATION_FORMAT,
        pinned: 1,
        lists: &[
            "DependencyKind",
            "Environment",
            "EnvironmentRestriction",
            "PathRoot",
            "RegistryView",
            "SourceKind",
            "SourceSpec",
        ],
    },
    Numbered {
        constant: "PROFILE_FORMAT",
        value: PROFILE_FORMAT,
        pinned: 2,
        lists: &[],
    },
    Numbered {
        constant: "SETTING_FORMAT",
        value: SETTING_FORMAT,
        pinned: 1,
        lists: &["RegistryValue", "SettingHive"],
    },
    Numbered {
        constant: "SETTINGS_RECORD_FORMAT",
        value: SETTINGS_RECORD_FORMAT,
        pinned: 1,
        lists: &[
            "PreviousValue",
            "RegistryValue",
            "SettingHive",
            "SettingOutcome",
        ],
    },
    // The theme and the language are read as words, and one this build does not know is
    // reported and kept, so they are not closed lists.
    Numbered {
        constant: "PREFERENCES_FORMAT",
        value: PREFERENCES_FORMAT,
        pinned: 1,
        lists: &[],
    },
];

/// The names serde says it would have accepted. It words the list in three ways, "expected
/// `a`", "expected `a` or `b`" and "expected one of `a`, `b`", so every name between
/// backquotes after "expected" is taken.
fn accepted_names(list: &Closed) -> BTreeSet<String> {
    let Err(error) = (list.read_invented)() else {
        panic!(
            "{} now reads a value it does not know, so it is no longer a closed list: take it \
             out of the table, and write in docs/format.md that it has a fallback",
            list.name
        );
    };
    let message = error.to_string();
    assert!(
        message.starts_with("unknown variant `"),
        "{}: the invented value was refused for another reason: {message}",
        list.name
    );
    let (_, expected) = message
        .split_once(", expected ")
        .unwrap_or_else(|| panic!("{}: no list of names in: {message}", list.name));
    expected
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_closed_list_or_a_file_number_cannot_change_without_a_decision_about_the_number() {
    for list in CLOSED {
        let pinned: BTreeSet<String> = list.names.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(
            accepted_names(list),
            pinned,
            "the names of {} changed. {DECIDE}",
            list.name
        );
    }
    for file in NUMBERED {
        assert_eq!(
            file.value, file.pinned,
            "{} changed. A number rises only in a file that holds what the older number does \
             not define, and never goes down. Write the decision in docs/format.md, then edit \
             the table of this test.",
            file.constant
        );
    }
    let reaching: BTreeSet<&str> = NUMBERED
        .iter()
        .flat_map(|file| file.lists.iter().copied())
        .collect();
    let closed: BTreeSet<&str> = CLOSED.iter().map(|list| list.name).collect();
    assert_eq!(
        reaching, closed,
        "every closed list of the table is named by the files it reaches, and only those"
    );
}

fn moment() -> jiff::Timestamp {
    "2026-12-22T10:00:00Z".parse().unwrap()
}

fn installed_entry(id: &str, outcome: OperationOutcome) -> ReceiptEntry {
    ReceiptEntry {
        kind: OperationKind::Install,
        app_id: AppId::new(id).unwrap(),
        app_name: id.to_owned(),
        source: SourceKind::Winget,
        source_identifier: "Example.Example".to_owned(),
        started_at: moment(),
        duration_ms: 1_200,
        version_before: None,
        version_after: Some(Version::parse("1.2.3")),
        exit_code: Some(0),
        outcome,
        uninstall: Some(UninstallRecord {
            method: UninstallMethod::PackageManager {
                manager: "winget".to_owned(),
                identifier: "Example.Example".to_owned(),
            },
            registered_as: None,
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

#[test]
fn an_exit_class_a_later_version_wrote_reads_as_unknown_and_costs_nothing_else() {
    assert_eq!(
        serde_json::from_value::<ExitClass>(Value::from(INVENTED)).unwrap(),
        ExitClass::Unknown
    );
    assert!(ExitClass::Unknown.plan_may_continue());
    assert!(!ExitClass::Unknown.is_retryable());

    let failed = OperationOutcome::Failed {
        class: ExitClass::Failed,
        exit_code: Some(1),
        detail: "the installer returned 1".to_owned(),
        cause: FailureCause::ProgramFailed {
            what_ran: WhatRan::Winget,
            after: PostRunDetection::NotFoundAfterwards,
        },
    };
    let receipt = Receipt {
        format: RECEIPT_FORMAT,
        plan_id: PlanId::from_text("20261222T100000000Z"),
        started_at: moment(),
        finished_at: Some(moment()),
        entries: vec![
            installed_entry("failed-one", failed),
            installed_entry(
                "installed-one",
                OperationOutcome::Installed {
                    version: Some(Version::parse("1.2.3")),
                },
            ),
        ],
    };
    let mut written = serde_json::to_value(&receipt).unwrap();
    written["entries"][0]["outcome"]["class"] = Value::from(INVENTED);

    let read: Receipt = serde_json::from_value(written).unwrap();

    let mut expected = receipt;
    let OperationOutcome::Failed { class, .. } = &mut expected.entries[0].outcome else {
        panic!("the first entry was built as a failure");
    };
    *class = ExitClass::Unknown;
    assert_eq!(read, expected);
    assert!(!read.entries[0].is_removable());
    assert!(read.entries[1].is_removable());
}

/// The smallest application file: everything it can leave out is left out.
const MINIMAL_APPLICATION: &str = r#"
id = "example"
name = "Example"
category = "utility"
description = "An example."

[[sources]]
kind = "direct"
url = "https://example.invalid/setup.exe"

[detection]
kind = "file"

[[detection.candidates]]
root = "program_files"
path = 'Example\example.exe'
"#;

/// An absent key means its documented default, and that default never changes under the same
/// number. Every field is written out, and the install defaults are not taken from
/// `InstallSpec::default`, so that changing a default cannot change what is expected with it.
#[test]
fn a_key_an_application_file_leaves_out_means_its_documented_default() {
    let expected = Application {
        format: None,
        id: AppId::new("example").unwrap(),
        name: "Example".to_owned(),
        category: Category::new("utility").unwrap(),
        description: "An example.".to_owned(),
        homepage: None,
        sources: vec![SourceSpec::Direct(DirectSource {
            url: "https://example.invalid/setup.exe".to_owned(),
            resolver: UrlResolver::Static,
            sha256: None,
            expected_publisher: None,
            file_name: None,
        })],
        detection: DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: "Example\\example.exe".to_owned(),
                read_version: true,
            }],
        },
        install: InstallSpec {
            family: InstallerFamily::Unknown,
            arguments: Vec::new(),
            requires_elevation: true,
            per_user: false,
            extra_success_exit_codes: Vec::new(),
        },
        priority: Priority::new(50).unwrap(),
        default_required: false,
        tags: Vec::new(),
        dependencies: Vec::new(),
        environment_restrictions: Vec::new(),
        known_issues: Vec::new(),
        maintainer_notes: Vec::new(),
        preferred_update_source: None,
        last_verified: None,
        verified: false,
    };
    // No `[install]` table and an empty one take their defaults by two different roads.
    let with_an_empty_install_table = format!("{MINIMAL_APPLICATION}\n[install]\n");
    for text in [MINIMAL_APPLICATION, with_an_empty_install_table.as_str()] {
        let read = parse_application(text, Path::new("example.toml")).unwrap();
        assert_eq!(read, expected, "{text}");
    }
}

#[test]
fn a_detection_rule_that_leaves_a_key_out_means_its_documented_default() {
    let rule: DetectionRule = toml::from_str(
        r#"
kind = "registry"

[path]
hive = "local_machine"
path = 'SOFTWARE\Example'
"#,
    )
    .unwrap();
    assert_eq!(
        rule,
        DetectionRule::Registry {
            path: RegistryPath {
                hive: HiveScope::LocalMachine,
                path: "SOFTWARE\\Example".to_owned(),
                view: RegistryView::Both,
            },
            version_key: None,
        }
    );
    let rule: DetectionRule =
        toml::from_str("kind = \"command\"\nprogram = \"example\"\n").unwrap();
    assert_eq!(
        rule,
        DetectionRule::Command {
            program: "example".to_owned(),
            arguments: Vec::new(),
        }
    );
}

#[test]
fn a_key_a_setting_or_a_profile_file_leaves_out_means_its_documented_default() {
    let setting = parse_setting(
        r#"
id = "example"
name = "Example"
description = "An example."
hive = "HKCU"
key_path = 'Software\Example'
value_name = "Example"

[wanted]
kind = "dword"
value = 1
"#,
        Path::new("example.toml"),
    )
    .unwrap();
    assert_eq!(
        setting,
        Setting {
            format: None,
            id: SettingId::new("example").unwrap(),
            name: "Example".to_owned(),
            description: "An example.".to_owned(),
            hive: SettingHive::CurrentUser,
            key_path: KeyPath::new("Software\\Example").unwrap(),
            value_name: ValueName::new("Example").unwrap(),
            wanted: RegistryValue::Dword { value: 1 },
            maintainer_notes: Vec::new(),
            last_verified: None,
            verified: false,
        }
    );

    let empty = Profile {
        format: None,
        name: ProfileName::new("example").unwrap(),
        description: String::new(),
        inherits: Vec::new(),
        applications: Vec::new(),
        settings: Vec::new(),
    };
    let path = Path::new("example.toml");
    assert_eq!(parse_profile("name = \"example\"\n", path).unwrap(), empty);

    let listed = parse_profile(
        "name = \"example\"\n\n[[applications]]\napp_id = \"example\"\n\n\
         [[settings]]\nsetting_id = \"example\"\n",
        path,
    )
    .unwrap();
    assert_eq!(
        listed,
        Profile {
            applications: vec![ProfileEntry {
                app_id: AppId::new("example").unwrap(),
                selected: true,
                priority: None,
            }],
            settings: vec![ProfileSetting {
                setting_id: SettingId::new("example").unwrap(),
                selected: true,
            }],
            ..empty
        }
    );
}
