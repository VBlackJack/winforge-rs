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

//! Finding out what has a newer version, without upgrading anything.
//!
//! The installed version is already detected elsewhere. The available version comes from
//! one call to `winget upgrade`, whose table is read by [`parse_offers`] and turned into a
//! verdict per application by [`outcome_for`].
//!
//! Everything that decides something is a pure function over text, so it is tested with a
//! captured table and no process. [`WingetUpdateSource`] is the thin wrapper that runs the
//! program, and [`UpdateSource`] is the seam a caller substitutes.
//!
//! One call serves a whole run, never one call per application: eight parallel
//! `winget show` calls were measured to fail under contention, and one of them exited 1
//! and answered nothing while the same call alone exited 0.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use winforge_core::plan::{OfferedUpdate, UpdateGap};
use winforge_core::source::{SourceKind, SourceSpec};
use winforge_core::{Application, Version};

use crate::drivers::winget::is_winget_available;
use crate::error::{EngineError, RequiredTool};
use crate::runner::{ProcessSpec, run_tool};

const PROGRAM: &str = "winget.exe";
const UPGRADE_ARGUMENTS: [&str; 4] = [
    "upgrade",
    "--accept-source-agreements",
    "--disable-interactivity",
    "--include-unknown",
];

/// How long `winget upgrade` may run.
///
/// It was measured at 21525 ms for 120 rows on winget v1.29.380. That depends on the
/// machine: it grows with the number of installed packages and with the speed of the
/// network, because winget refreshes its sources first. The shorter 20 second limit used
/// to probe `winget --version` would kill this call half a second before it answers.
const UPGRADE_TIMEOUT: Duration = Duration::from_secs(180);

/// The cell winget writes in place of the end of a text that does not fit its column.
const TRUNCATION_MARK: char = '\u{2026}';
/// The same cell when the console cannot show [`TRUNCATION_MARK`].
const ASCII_TRUNCATION: &str = "...";
/// The fields after the identifier on a row: installed, available and source.
const FIELDS_AFTER_IDENTIFIER: usize = 3;
/// The source token of the winget community repository.
const WINGET_SOURCE_TOKEN: &str = "winget";
/// How many file names are tried before giving up on a fresh temporary log.
const TEMP_NAME_ATTEMPTS: u32 = 16;

/// One row of what an upstream source offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The version the source sees installed.
    pub installed: Version,
    /// The version the source offers.
    pub available: Version,
    /// Whether the row names the winget source. A row from the Store source carries a
    /// third versioning scheme and is not compared.
    pub from_winget_source: bool,
}

/// What one call to the source reported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offers {
    by_identifier: BTreeMap<String, Vec<Offer>>,
    refused: BTreeSet<String>,
    matched_rows: usize,
}

impl Offers {
    /// Adds a row for `identifier`, counted as matched.
    #[must_use]
    pub fn with_offer(mut self, identifier: impl Into<String>, offer: Offer) -> Self {
        self.by_identifier
            .entry(identifier.into())
            .or_default()
            .push(offer);
        self.matched_rows += 1;
        self
    }

    /// Records that a row for `identifier` was found and refused as unreadable.
    #[must_use]
    pub fn with_refused(mut self, identifier: impl Into<String>) -> Self {
        self.refused.insert(identifier.into());
        self
    }

    /// Every row that carries `identifier`, in the order the source listed them.
    #[must_use]
    pub fn for_identifier(&self, identifier: &str) -> &[Offer] {
        self.by_identifier
            .get(identifier)
            .map_or(&[], Vec::as_slice)
    }

    /// Whether a row for `identifier` was found but refused: a cell winget truncated.
    #[must_use]
    pub fn was_refused(&self, identifier: &str) -> bool {
        self.refused.contains(identifier)
    }

    /// How many rows matched an identifier that was asked for.
    #[must_use]
    pub const fn matched_rows(&self) -> usize {
        self.matched_rows
    }

    /// Whether any row at all matched.
    #[must_use]
    pub const fn any_matched(&self) -> bool {
        self.matched_rows > 0
    }
}

/// The verdict of the update check for one application.
///
/// It attributes, it never asserts: winget's installed version comes from the registry,
/// written by the vendor's installer, and its available version from a manifest written by
/// a community repository. Nothing here says an application is current, because for an
/// application detected by file nothing is registered for winget to match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", content = "detail", rename_all = "snake_case")]
pub enum UpdateOutcome {
    /// winget offers a version newer than the one it sees installed.
    WingetOffersNewer {
        /// The version winget sees installed.
        installed: Version,
        /// The version winget offers.
        available: Version,
    },
    /// winget did not list it. That is NOT proof it is current.
    NotListed,
    /// winget listed it but could not read the installed version.
    InstalledVersionUnreadable {
        /// The version winget offers.
        available: Version,
    },
    /// Two rows carry this identifier: two installs, not one.
    SeveralInstalls,
    /// The row could not be trusted: truncated, or its own two versions do not compare.
    RowUnreadable,
    /// The row came from the Store source, a third versioning scheme.
    StoreSource,
    /// The entry declares no winget source.
    NoWingetSource,
    /// The entry asks for another source: [`Application::preferred_update_source`].
    PrefersAnotherSource(SourceKind),
}

impl UpdateOutcome {
    /// Splits this verdict into the one that offers an update and the ones that do not:
    /// `Ok` with winget's two versions for the verdict that offers one, `Err` with the
    /// reason there is nothing to update for every other.
    ///
    /// The conversion is total, so a caller cannot fall back to a made-up reason for a case
    /// it believes cannot happen. The match is exhaustive on purpose, with no catch-all
    /// arm: a new [`UpdateOutcome`] variant must decide here whether it offers an update or
    /// is a gap, instead of being filed under an existing one by default.
    ///
    /// # Errors
    ///
    /// The [`UpdateGap`] that says why this verdict leaves nothing to update.
    pub fn into_offer_or_gap(self) -> Result<OfferedUpdate, UpdateGap> {
        match self {
            Self::WingetOffersNewer {
                installed,
                available,
            } => Ok(OfferedUpdate {
                installed,
                available,
            }),
            Self::NotListed => Err(UpdateGap::WingetDidNotList),
            Self::InstalledVersionUnreadable { available } => {
                Err(UpdateGap::InstalledVersionUnreadable { available })
            }
            Self::SeveralInstalls => Err(UpdateGap::SeveralInstalls),
            Self::RowUnreadable => Err(UpdateGap::RowUnreadable),
            Self::StoreSource => Err(UpdateGap::StoreSource),
            Self::NoWingetSource => Err(UpdateGap::NoWingetSource),
            Self::PrefersAnotherSource(kind) => Err(UpdateGap::PrefersAnotherSource(kind)),
        }
    }
}

/// Why the update check could not be carried out at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateCheckError {
    /// `winget.exe` cannot be run on this computer.
    #[error("winget is not installed or cannot be started")]
    WingetMissing,
    /// winget ran and ended with an exit code other than zero.
    #[error("winget ended with exit code {exit_code}")]
    SourceFailed {
        /// The exit code.
        exit_code: i32,
    },
    /// No answer could be read: a timeout, a temporary file not made, an unreadable output.
    #[error("{detail}")]
    Run {
        /// What went wrong, in English.
        detail: String,
    },
}

/// Where the available versions come from.
pub trait UpdateSource: Send + Sync {
    /// What the source offers for `wanted`, asked once for a whole run.
    ///
    /// # Errors
    ///
    /// Returns an [`UpdateCheckError`] when the source cannot answer at all. A source that
    /// answers and lists nothing is an empty [`Offers`], not an error.
    fn offers(&self, wanted: &BTreeSet<String>) -> Result<Offers, UpdateCheckError>;
}

/// A source that knows nothing: every application is [`UpdateOutcome::NotListed`].
#[derive(Debug, Clone, Copy, Default)]
pub struct NoUpdateSource;

impl UpdateSource for NoUpdateSource {
    fn offers(&self, _wanted: &BTreeSet<String>) -> Result<Offers, UpdateCheckError> {
        Ok(Offers::default())
    }
}

/// The source that runs `winget upgrade`.
#[derive(Debug, Clone, Copy, Default)]
pub struct WingetUpdateSource;

impl UpdateSource for WingetUpdateSource {
    fn offers(&self, wanted: &BTreeSet<String>) -> Result<Offers, UpdateCheckError> {
        // Without this, a computer with no winget would answer nothing, 201 times.
        if !is_winget_available() {
            return Err(UpdateCheckError::WingetMissing);
        }
        // The runner appends to its log, so a reused file would hold an older table too.
        let log = TempLog::create()?;
        let arguments = UPGRADE_ARGUMENTS
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect();
        let mut spec = ProcessSpec::new(PROGRAM, arguments, UPGRADE_TIMEOUT);
        // The runner sends output to a file or nowhere, never to a pipe, so the file is
        // how the table is captured.
        spec.log_path = Some(log.path.clone());
        let result = run_tool(RequiredTool::Winget, &spec).map_err(|error| match error {
            EngineError::ToolMissing { .. } => UpdateCheckError::WingetMissing,
            other => UpdateCheckError::Run {
                detail: other.to_string(),
            },
        })?;
        let bytes = fs::read(&log.path).map_err(|source| UpdateCheckError::Run {
            detail: format!("cannot read {}: {source}", log.path.display()),
        })?;
        check_run(result.exit_code, &decode_output(&bytes), wanted)
    }
}

/// Turns the end of one `winget upgrade` run into the offers or the reason there are none.
///
/// `text` is the content of the log the runner wrote, whose first line names the command.
///
/// An exit of zero always gives offers, even when none of them matched. Matching nothing is
/// deliberately NOT a failure: `winget upgrade` prints a sentence rather than a table when
/// it has nothing to offer, and a run where nothing of this catalog is upgradable looks the
/// same as one whose output could not be read. The two cannot be told apart without
/// guessing, and a run-wide failure that can be wrong is worth less than the count of
/// unchecked applications the command already prints. So an unmatched run reports "not
/// listed by winget" per application, which is what it honestly knows.
///
/// # Errors
///
/// [`UpdateCheckError::SourceFailed`] for a non-zero exit, which is unambiguous.
pub fn check_run(
    exit_code: i32,
    text: &str,
    wanted: &BTreeSet<String>,
) -> Result<Offers, UpdateCheckError> {
    if exit_code != 0 {
        return Err(UpdateCheckError::SourceFailed { exit_code });
    }
    Ok(parse_offers(text, wanted))
}

/// A fresh, empty log file in the temporary folder, removed when dropped.
struct TempLog {
    path: PathBuf,
}

impl TempLog {
    fn create() -> Result<Self, UpdateCheckError> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let folder = std::env::temp_dir();
        for _ in 0..TEMP_NAME_ATTEMPTS {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = folder.join(format!(
                "winforge-upgrade-{}-{nanos}-{serial}.log",
                std::process::id()
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Self { path }),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(UpdateCheckError::Run {
                        detail: format!("cannot create {}: {error}", path.display()),
                    });
                }
            }
        }
        Err(UpdateCheckError::Run {
            detail: format!("no free file name in {}", folder.display()),
        })
    }
}

impl Drop for TempLog {
    fn drop(&mut self) {
        // The file is scratch; failing to remove it is not worth an error.
        let _ = fs::remove_file(&self.path);
    }
}

/// Reads the bytes winget wrote as text: strips a UTF-8 byte order mark, reads UTF-16 when
/// its mark says so, and otherwise takes UTF-8 and replaces what is not valid.
///
/// Every identifier the catalog holds is ASCII, so a mangled accent in a name cannot change
/// a verdict, but a decode that failed outright would match no row at all.
#[must_use]
pub fn decode_output(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return decode_utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return decode_utf16(rest, u16::from_be_bytes);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    // A trailing odd byte is dropped.
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|pair| unit(*pair));
    char::decode_utf16(units)
        .map(|decoded| decoded.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// The winget identifier of an application: the one of its [`SourceSpec::Winget`] source.
///
/// It matches the variant on purpose. [`SourceSpec::identifier`] returns a URL for a direct
/// source and a package name for Chocolatey, which are not winget identifiers.
#[must_use]
pub fn winget_identifier(application: &Application) -> Option<&str> {
    application.sources.iter().find_map(|source| match source {
        SourceSpec::Winget { id } => Some(id.as_str()),
        _ => None,
    })
}

/// Reads a `winget upgrade` table for the rows of `wanted` identifiers.
///
/// Nothing here looks for the header or the dashes line: the anchor is the identifier. So
/// the second table winget prints, for packages that need explicit targeting, is read by
/// the same rules as the first.
#[must_use]
pub fn parse_offers(text: &str, wanted: &BTreeSet<String>) -> Offers {
    let mut offers = Offers::default();
    // Both LF and CRLF end a line here.
    for line in text.lines() {
        let cleaned = clean_line(line);
        let fields: Vec<&str> = cleaned.split_whitespace().collect();
        read_row(&fields, wanted, &mut offers);
    }
    offers
}

fn read_row(fields: &[&str], wanted: &BTreeSet<String>, offers: &mut Offers) {
    let Some((index, identifier)) = fields.iter().enumerate().find(|(index, field)| {
        // An exact match only: `Anthropic.Claude` is a prefix of `Anthropic.ClaudeCode`
        // (and three other pairs), and a relaxed match would hand one product's row to
        // another with full confidence. Every identifier holds a dot.
        field.contains('.')
            && wanted.contains(**field)
            // The identifier is the second column, followed by installed, available and
            // source and nothing else. A free-text name can hold a word equal to an
            // identifier, and a version with a space in it (a date, a prefix) shifts the
            // count; both are refused here rather than read as a different row.
            && fields.len() == index + 1 + FIELDS_AFTER_IDENTIFIER
    }) else {
        return;
    };
    let identifier = *identifier;
    // A cell winget truncated says less than it was: refuse the row.
    if fields.iter().any(|field| is_truncated(field)) {
        offers.refused.insert(identifier.to_owned());
        return;
    }
    let installed = Version::parse(fields[index + 1]);
    let available = Version::parse(fields[index + 2]);
    // A row from the Store source carries a third versioning scheme: only the exact word
    // "winget" is comparable.
    let from_winget_source = fields[index + 3] == WINGET_SOURCE_TOKEN;
    // Every row is kept, never only the first: two rows for one identifier (a 32-bit and a
    // 64-bit install, machine scope and user scope) are real, and picking one would make
    // the answer depend on the order winget lists them in.
    offers
        .by_identifier
        .entry(identifier.to_owned())
        .or_default()
        .push(Offer {
            installed,
            available,
            from_winget_source,
        });
    offers.matched_rows += 1;
}

fn is_truncated(field: &str) -> bool {
    field.contains(TRUNCATION_MARK) || field.ends_with(ASCII_TRUNCATION)
}

/// Removes ANSI escape sequences and ASCII control characters from one line.
///
/// winget emits spinner carriage returns even into a redirected handle, and they glue onto
/// the first token of the first data line, which would silently lose exactly one
/// application every run.
fn clean_line(line: &str) -> String {
    let mut cleaned = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            skip_escape_sequence(&mut characters);
        } else if !character.is_ascii_control() {
            cleaned.push(character);
        }
    }
    cleaned
}

/// Skips what follows an escape: a control sequence up to its final byte, or one character.
fn skip_escape_sequence(characters: &mut std::str::Chars<'_>) {
    if characters.next() == Some('[') {
        for character in characters.by_ref() {
            if ('@'..='~').contains(&character) {
                break;
            }
        }
    }
}

/// The verdict for one application, from what the source offered.
///
/// `preferred_update_source` is checked first: an entry that asks for another source is not
/// answered from winget's table, whatever that table holds.
///
/// The last guard, an offer whose available version is not newer than its installed one,
/// guards the parse and not winget. `winget upgrade` lists only rows whose own available
/// version exceeds its own installed one, so a correctly parsed row always passes it. It
/// therefore catches only a mis-parse that lands a non-numeric or oversized token in the
/// installed slot. Do not read it as a check of winget's data.
#[must_use]
pub fn outcome_for(application: &Application, offers: &Offers) -> UpdateOutcome {
    if let Some(kind) = application.preferred_update_source
        && kind != SourceKind::Winget
    {
        return UpdateOutcome::PrefersAnotherSource(kind);
    }
    let Some(identifier) = winget_identifier(application) else {
        return UpdateOutcome::NoWingetSource;
    };
    match offers.for_identifier(identifier) {
        [] if offers.was_refused(identifier) => UpdateOutcome::RowUnreadable,
        [] => UpdateOutcome::NotListed,
        [offer] => single_offer_outcome(offer),
        _ => UpdateOutcome::SeveralInstalls,
    }
}

fn single_offer_outcome(offer: &Offer) -> UpdateOutcome {
    if !offer.from_winget_source {
        return UpdateOutcome::StoreSource;
    }
    if !offer.installed.is_comparable() {
        return UpdateOutcome::InstalledVersionUnreadable {
            available: offer.available.clone(),
        };
    }
    if !offer.available.is_newer_than(&offer.installed) {
        return UpdateOutcome::RowUnreadable;
    }
    UpdateOutcome::WingetOffersNewer {
        installed: offer.installed.clone(),
        available: offer.available.clone(),
    }
}
