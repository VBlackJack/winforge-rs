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

//! The update check over a captured `winget upgrade` table: no winget and no process.

use std::collections::BTreeSet;

use winforge_core::detection::{DetectionRule, FileCandidate, PathRoot};
use winforge_core::ids::{AppId, Category, Priority};
use winforge_core::install::InstallSpec;
use winforge_core::plan::{OfferedUpdate, UpdateGap};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_core::{Application, Version};
use winforge_engine::updates::{check_run, decode_output};
use winforge_engine::{
    NoUpdateSource, Offer, Offers, UpdateCheckError, UpdateOutcome, UpdateSource, outcome_for,
    parse_offers,
};

const FIXTURE: &str = include_str!("fixtures/winget-upgrade.txt");

/// Every identifier the fixture mentions, as a run would ask for them.
const FIXTURE_IDENTIFIERS: [&str; 10] = [
    "7zip.7zip",
    "Mozilla.Firefox",
    "Anthropic.Claude",
    "Anthropic.ClaudeCode",
    "Microsoft.WindowsTerminal",
    "Vendor.Driver",
    "Blizzard.BattleNet",
    "Store.Thing",
    "Dup.Product",
    "Chocolatey.Chocolatey",
];

fn wanted() -> BTreeSet<String> {
    FIXTURE_IDENTIFIERS
        .iter()
        .map(|identifier| (*identifier).to_owned())
        .collect()
}

/// The fixture with LF line endings, whatever the checkout did to it.
fn lf_fixture() -> String {
    FIXTURE.replace("\r\n", "\n")
}

fn fixture_offers() -> Offers {
    parse_offers(&lf_fixture(), &wanted())
}

fn offer(installed: &str, available: &str, from_winget_source: bool) -> Offer {
    Offer {
        installed: Version::parse(installed),
        available: Version::parse(available),
        from_winget_source,
    }
}

#[test]
fn a_plain_row_gives_both_versions_from_the_winget_source() {
    let offers = fixture_offers();
    let rows = offers.for_identifier("7zip.7zip");
    assert_eq!(rows, [offer("26.01", "26.06", true)]);
    assert_eq!(rows[0].installed.as_str(), "26.01");
    assert_eq!(rows[0].available.as_str(), "26.06");
}

#[test]
fn an_identifier_that_prefixes_another_does_not_take_its_row() {
    let offers = fixture_offers();
    assert_eq!(
        offers.for_identifier("Anthropic.Claude"),
        [offer("1.2.3", "1.3.0", true)]
    );
    assert_eq!(
        offers.for_identifier("Anthropic.ClaudeCode"),
        [offer("2.0.1", "2.1.0", true)]
    );
}

#[test]
fn asking_for_the_shorter_identifier_alone_still_finds_only_its_own_row() {
    let only_short: BTreeSet<String> = ["Anthropic.Claude".to_owned()].into();
    let offers = parse_offers(&lf_fixture(), &only_short);
    assert_eq!(offers.matched_rows(), 1);
    assert!(offers.for_identifier("Anthropic.ClaudeCode").is_empty());
}

#[test]
fn a_row_whose_identifier_cell_is_truncated_matches_nothing() {
    // The cell reads `Microsoft.WindowsTerminal` followed by the ellipsis character: it
    // is not equal to the identifier, and the row is refused as truncated anyway.
    let offers = fixture_offers();
    assert!(
        offers
            .for_identifier("Microsoft.WindowsTerminal")
            .is_empty()
    );
}

#[test]
fn a_date_with_a_space_in_the_installed_cell_shifts_the_count_and_is_refused() {
    // The installed cell reads `08/26/2008 2.00.0000.54090`, which splits into two fields,
    // so five fields follow the identifier instead of four. The positional rule of exactly
    // three fields after the identifier refuses the row: it is not matched at all, it is
    // not misread as an installed version of "08/26/2008", and the verdict is NotListed.
    let offers = fixture_offers();
    assert!(offers.for_identifier("Vendor.Driver").is_empty());
    assert!(!offers.was_refused("Vendor.Driver"));
    let app = application(&[winget("Vendor.Driver")], None);
    assert_eq!(outcome_for(&app, &offers), UpdateOutcome::NotListed);
}

#[test]
fn an_unknown_installed_version_is_not_comparable() {
    let offers = fixture_offers();
    let rows = offers.for_identifier("Blizzard.BattleNet");
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].installed.is_comparable());
    assert!(rows[0].available.is_comparable());
}

#[test]
fn a_store_row_is_matched_but_not_from_the_winget_source() {
    let offers = fixture_offers();
    let rows = offers.for_identifier("Store.Thing");
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].from_winget_source);
}

#[test]
fn two_rows_for_one_identifier_give_two_offers() {
    let offers = fixture_offers();
    assert_eq!(
        offers.for_identifier("Dup.Product"),
        [offer("1.0", "2.0", true), offer("1.5", "2.0", true)]
    );
}

#[test]
fn the_second_table_is_read_like_the_first() {
    let offers = fixture_offers();
    assert_eq!(
        offers.for_identifier("Chocolatey.Chocolatey"),
        [offer("2.6.0.0", "2.7.5.0", true)]
    );
}

#[test]
fn identifiers_that_appear_nowhere_match_no_row() {
    let nowhere: BTreeSet<String> = ["No.Such".to_owned(), "Other.Thing".to_owned()].into();
    let offers = parse_offers(&lf_fixture(), &nowhere);
    assert_eq!(offers.matched_rows(), 0);
    assert!(!offers.any_matched());
}

#[test]
fn crlf_line_endings_give_the_identical_result() {
    let crlf = lf_fixture().replace('\n', "\r\n");
    assert_eq!(parse_offers(&crlf, &wanted()), fixture_offers());
}

#[test]
fn the_fixture_matches_the_rows_it_was_built_to_match() {
    // 7zip, Firefox, both Anthropic rows, BattleNet, Store, two Dup rows, Chocolatey.
    assert_eq!(fixture_offers().matched_rows(), 9);
}

#[test]
fn a_spinner_and_color_codes_around_a_row_do_not_lose_it() {
    let line = "\r-\r\\\r|\r\u{1b}[1mName\u{1b}[0m   7zip.7zip   26.01   26.06   winget\r\n";
    let one: BTreeSet<String> = ["7zip.7zip".to_owned()].into();
    let offers = parse_offers(line, &one);
    assert_eq!(
        offers.for_identifier("7zip.7zip"),
        [offer("26.01", "26.06", true)]
    );
}

#[test]
fn a_name_word_equal_to_an_identifier_is_not_read_as_the_identifier() {
    let line = "Tool 7zip.7zip Extra   Other.Id   1.0   2.0   winget";
    let one: BTreeSet<String> = ["7zip.7zip".to_owned()].into();
    assert!(!parse_offers(line, &one).any_matched());
}

#[test]
fn a_truncated_cell_elsewhere_in_a_matching_row_refuses_the_row() {
    let line = "A very long product na\u{2026}   7zip.7zip   26.01   26.06   winget";
    let one: BTreeSet<String> = ["7zip.7zip".to_owned()].into();
    let offers = parse_offers(line, &one);
    assert!(!offers.any_matched());
    assert!(offers.was_refused("7zip.7zip"));
    let app = application(&[winget("7zip.7zip")], None);
    assert_eq!(outcome_for(&app, &offers), UpdateOutcome::RowUnreadable);
}

#[test]
fn a_utf16_output_is_decoded_and_parsed() {
    let text = "x   7zip.7zip   26.01   26.06   winget\n";
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    assert_eq!(decode_output(&bytes), text);
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(text.as_bytes());
    assert_eq!(decode_output(&with_bom), text);
    assert_eq!(decode_output(text.as_bytes()), text);
}

/// The captures here are the first committed bytes to reach `decode_output`: every other
/// test hands `parse_offers` a string, and the `include_str!` fixture above covers the
/// table and not the decoding. The same capture is committed as plain UTF-8, with a UTF-8
/// byte order mark, and as UTF-16 in both byte orders, and the four must give one answer.
/// Each begins with the `> ` line the runner writes before the process output, and that
/// line is pinned as something the parser steps over, not as a format: nothing here
/// compares it to what the runner prints. Breaking either decode branch leaves the offers
/// tests green, because `clean_line` strips the control characters and the mangled text
/// still yields the same three rows. The equality of the decoded text is what catches a
/// decoding regression, and the offers are not sensitive to it.
mod captured_bytes {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    const PLAIN: &str = "winget-upgrade-capture.txt";
    const UTF8_BOM: &str = "winget-upgrade-capture-utf8-bom.txt";
    const UTF16_LE: &str = "winget-upgrade-capture-utf16le.txt";
    const UTF16_BE: &str = "winget-upgrade-capture-utf16be.txt";

    /// The identifiers the capture lists, in table order.
    const LISTED: [&str; 3] = ["7zip.7zip", "Mozilla.Firefox", "Anthropic.ClaudeCode"];

    fn raw(name: &str) -> Vec<u8> {
        let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", name]
            .iter()
            .collect();
        fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    }

    /// The capture as the production path reads it: raw bytes, then `decode_output`.
    fn decoded(name: &str) -> String {
        decode_output(&raw(name))
    }

    #[test]
    fn the_four_encodings_start_with_the_marks_they_are_named_for() {
        assert!(raw(PLAIN).starts_with(b"> "));
        assert!(raw(UTF8_BOM).starts_with(&[0xEF, 0xBB, 0xBF, b'>', b' ']));
        assert!(raw(UTF16_LE).starts_with(&[0xFF, 0xFE, b'>', 0x00, b' ', 0x00]));
        assert!(raw(UTF16_BE).starts_with(&[0xFE, 0xFF, 0x00, b'>', 0x00, b' ']));
    }

    #[test]
    fn the_four_encodings_decode_to_the_same_text() {
        let plain = decoded(PLAIN);
        assert!(plain.starts_with("> "), "{plain:?}");
        for name in [UTF8_BOM, UTF16_LE, UTF16_BE] {
            assert_eq!(decoded(name), plain, "{name}");
        }
    }

    #[test]
    fn the_capture_has_a_header_line_before_the_table() {
        let text = decoded(PLAIN);
        let mut lines = text.lines();
        let first = lines.next().expect("the capture is not empty");
        assert!(first.starts_with("> "), "{first:?}");
        // The table header follows it: the reader meets both on a real machine.
        let second = lines.next().expect("the table header follows");
        assert!(!second.starts_with("> "), "{second:?}");
    }

    #[test]
    fn the_four_encodings_give_the_offers_the_table_says() {
        for name in [PLAIN, UTF8_BOM, UTF16_LE, UTF16_BE] {
            let offers = parse_offers(&decoded(name), &wanted());
            assert_eq!(offers.matched_rows(), 3, "{name}");
            assert_eq!(
                offers.for_identifier("7zip.7zip"),
                [offer("26.01", "26.06", true)],
                "{name}"
            );
            assert_eq!(
                offers.for_identifier("Mozilla.Firefox"),
                [offer("147.0", "160.0.1", true)],
                "{name}"
            );
            assert_eq!(
                offers.for_identifier("Anthropic.ClaudeCode"),
                [offer("2.0.1", "2.1.0", true)],
                "{name}"
            );
            for identifier in LISTED {
                assert!(!offers.was_refused(identifier), "{name} {identifier}");
            }
        }
    }

    /// No single change to `parse_offers` was found that turns this red, because the header
    /// is refused twice over: by the wanted-identifier test and by the field count. It records
    /// a property of the reader and does not guard one line of code. Dropping the field-count
    /// guard turns three existing tests red instead.
    #[test]
    fn the_header_line_is_stepped_over_and_not_read_as_a_row() {
        let with_header = parse_offers(&decoded(PLAIN), &wanted());
        let text = decoded(PLAIN);
        let without_header = text.split_once('\n').expect("a first line").1;
        assert!(!without_header.contains("> "));
        assert_eq!(parse_offers(without_header, &wanted()), with_header);
    }

    #[test]
    fn the_capture_goes_through_the_run_check_whole() {
        for name in [PLAIN, UTF8_BOM, UTF16_LE, UTF16_BE] {
            let offers = check_run(0, &decoded(name), &wanted()).expect("exit code 0");
            assert_eq!(offers.matched_rows(), 3, "{name}");
        }
    }
}

#[test]
fn a_run_that_exits_non_zero_is_a_failed_source() {
    let result = check_run(20, "> winget.exe upgrade\nanything\n", &wanted());
    assert_eq!(
        result,
        Err(UpdateCheckError::SourceFailed { exit_code: 20 })
    );
}

#[test]
fn a_run_that_matches_nothing_is_a_success_with_no_offers() {
    // Deliberate, and it was once the other way round. winget prints a sentence rather
    // than a table when it has nothing to offer, so a run where nothing in this catalog is
    // upgradable is indistinguishable from one whose output could not be read. Calling
    // either of them a failure would report a wrong run-wide failure to somebody whose
    // computer is simply up to date, so both answer "no offers" and every application
    // reports that winget did not list it.
    let header = "> winget.exe upgrade";
    let printed = format!("{header}\nSomething else entirely\n");
    let offers = check_run(0, &printed, &wanted()).expect("matching nothing is not a failure");
    assert!(!offers.any_matched());
    let silent = format!("{header}\n\n");
    assert_eq!(check_run(0, &silent, &wanted()), Ok(Offers::default()));
    let good = format!("{header}\n{}", lf_fixture());
    assert!(check_run(0, &good, &wanted()).unwrap().any_matched());
}

#[test]
fn no_update_source_lists_nothing() {
    let offers = NoUpdateSource.offers(&wanted()).unwrap();
    assert!(!offers.any_matched());
    let app = application(&[winget("7zip.7zip")], None);
    assert_eq!(outcome_for(&app, &offers), UpdateOutcome::NotListed);
}

fn winget(id: &str) -> SourceSpec {
    SourceSpec::Winget { id: id.to_owned() }
}

fn application(sources: &[SourceSpec], preferred: Option<SourceKind>) -> Application {
    Application {
        format: None,
        id: AppId::new("example").unwrap(),
        name: "Example".to_owned(),
        category: Category::new("utility").unwrap(),
        description: "An example.".to_owned(),
        homepage: None,
        sources: sources.to_vec(),
        detection: DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: "Example\\example.exe".to_owned(),
                read_version: true,
            }],
        },
        install: InstallSpec::default(),
        priority: Priority::default(),
        default_required: false,
        tags: Vec::new(),
        dependencies: Vec::new(),
        environment_restrictions: Vec::new(),
        known_issues: Vec::new(),
        maintainer_notes: Vec::new(),
        preferred_update_source: preferred,
        last_verified: None,
        verified: false,
    }
}

fn example() -> Application {
    application(&[winget("Example.Example")], None)
}

#[test]
fn a_newer_available_version_is_offered_by_winget() {
    let offers = Offers::default().with_offer("Example.Example", offer("1.0", "1.1", true));
    assert_eq!(
        outcome_for(&example(), &offers),
        UpdateOutcome::WingetOffersNewer {
            installed: Version::parse("1.0"),
            available: Version::parse("1.1"),
        }
    );
}

#[test]
fn an_identifier_winget_did_not_list_is_not_listed() {
    assert_eq!(
        outcome_for(&example(), &Offers::default()),
        UpdateOutcome::NotListed
    );
}

#[test]
fn an_unreadable_installed_version_keeps_the_available_one() {
    let offers = Offers::default().with_offer("Example.Example", offer("Unknown", "1.1", true));
    assert_eq!(
        outcome_for(&example(), &offers),
        UpdateOutcome::InstalledVersionUnreadable {
            available: Version::parse("1.1"),
        }
    );
}

#[test]
fn two_rows_are_several_installs() {
    let offers = Offers::default()
        .with_offer("Example.Example", offer("1.0", "2.0", true))
        .with_offer("Example.Example", offer("1.5", "2.0", true));
    assert_eq!(
        outcome_for(&example(), &offers),
        UpdateOutcome::SeveralInstalls
    );
}

#[test]
fn a_row_whose_versions_do_not_compare_is_unreadable() {
    let offers = Offers::default().with_offer("Example.Example", offer("3.0", "2.0", true));
    assert_eq!(
        outcome_for(&example(), &offers),
        UpdateOutcome::RowUnreadable
    );
}

#[test]
fn a_store_row_is_not_compared() {
    let offers = Offers::default().with_offer("Example.Example", offer("1.0", "1.1", false));
    assert_eq!(outcome_for(&example(), &offers), UpdateOutcome::StoreSource);
}

#[test]
fn an_entry_with_no_winget_source_says_so() {
    let app = application(
        &[SourceSpec::Chocolatey {
            package: "Example.Example".to_owned(),
        }],
        None,
    );
    // The Chocolatey package name must not be taken for a winget identifier.
    let offers = Offers::default().with_offer("Example.Example", offer("1.0", "1.1", true));
    assert_eq!(outcome_for(&app, &offers), UpdateOutcome::NoWingetSource);
}

#[test]
fn a_preferred_other_source_wins_over_a_present_offer() {
    let app = application(&[winget("Example.Example")], Some(SourceKind::Chocolatey));
    let offers = Offers::default().with_offer("Example.Example", offer("1.0", "1.1", true));
    assert_eq!(
        outcome_for(&app, &offers),
        UpdateOutcome::PrefersAnotherSource(SourceKind::Chocolatey)
    );
}

#[test]
fn preferring_winget_itself_changes_nothing() {
    let app = application(&[winget("Example.Example")], Some(SourceKind::Winget));
    let offers = Offers::default().with_offer("Example.Example", offer("1.0", "1.1", true));
    assert!(matches!(
        outcome_for(&app, &offers),
        UpdateOutcome::WingetOffersNewer { .. }
    ));
}

#[test]
fn every_outcome_maps_to_its_own_offer_or_gap() {
    let available = Version::parse("2.0");
    let cases = [
        (
            UpdateOutcome::WingetOffersNewer {
                installed: Version::parse("1.0"),
                available: available.clone(),
            },
            Ok(OfferedUpdate {
                installed: Version::parse("1.0"),
                available: available.clone(),
            }),
        ),
        (UpdateOutcome::NotListed, Err(UpdateGap::WingetDidNotList)),
        (
            UpdateOutcome::InstalledVersionUnreadable {
                available: available.clone(),
            },
            Err(UpdateGap::InstalledVersionUnreadable {
                available: available.clone(),
            }),
        ),
        (
            UpdateOutcome::SeveralInstalls,
            Err(UpdateGap::SeveralInstalls),
        ),
        (UpdateOutcome::RowUnreadable, Err(UpdateGap::RowUnreadable)),
        (UpdateOutcome::StoreSource, Err(UpdateGap::StoreSource)),
        (
            UpdateOutcome::NoWingetSource,
            Err(UpdateGap::NoWingetSource),
        ),
        (
            UpdateOutcome::PrefersAnotherSource(SourceKind::Chocolatey),
            Err(UpdateGap::PrefersAnotherSource(SourceKind::Chocolatey)),
        ),
    ];
    // One case per variant: a variant added without a case here fails the match below.
    for (outcome, _) in &cases {
        match outcome {
            UpdateOutcome::WingetOffersNewer { .. }
            | UpdateOutcome::NotListed
            | UpdateOutcome::InstalledVersionUnreadable { .. }
            | UpdateOutcome::SeveralInstalls
            | UpdateOutcome::RowUnreadable
            | UpdateOutcome::StoreSource
            | UpdateOutcome::NoWingetSource
            | UpdateOutcome::PrefersAnotherSource(_) => {}
        }
    }
    assert_eq!(cases.len(), 8);
    for (outcome, expected) in cases {
        assert_eq!(outcome.clone().into_offer_or_gap(), expected, "{outcome:?}");
    }
}
