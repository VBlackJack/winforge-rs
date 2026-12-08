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

//! The diagnostics file: one log file per process, written with one call per record.
//!
//! A file shared between the normal process and its elevated copy was measured to lose the
//! lines of one of them when rotated, so each process owns its file. A record is formatted
//! whole and handed to a single `write_all`, which was measured atomic between two
//! processes. The file is created on the first record that passes the level, so a process
//! that logs nothing leaves nothing. Creating it also trims the folder to a bounded number
//! of this front end's own files. Nothing here can fail the program: every I/O error is
//! swallowed and the sink falls back to writing nothing.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use log::{Level, LevelFilter, Log, Metadata, Record};

/// The folder, under the per-user data folder, that holds the diagnostics files.
pub const LOG_DIRECTORY: &str = "logs";

/// The environment variable that raises the level of the diagnostics file.
pub const LOG_VARIABLE: &str = "WINFORGE_LOG";

/// The application name the per-user folders are named after.
pub const APPLICATION_DIRECTORY: &str = "WinForge";

/// The target prefix of our own crates (all of them are `winforge_*`). A diagnostics file keeps
/// a record from another crate only when it is an error.
pub const OWN_TARGET_PREFIX: &str = "winforge";

/// The level a diagnostics file records when `WINFORGE_LOG` names none.
pub const DEFAULT_FILE_LEVEL: LevelFilter = LevelFilter::Warn;

/// The most diagnostics files of one front end kept in the folder, the new one included.
pub const MAX_LOG_FILES: usize = 20;

/// The extension of a diagnostics file, with its dot.
const LOG_EXTENSION: &str = ".log";

/// The separator between the parts of a file name.
const NAME_SEPARATOR: char = '-';

/// The `strftime` pattern of the compact UTC stamp in a file name.
const STAMP_FORMAT: &str = "%Y%m%dT%H%M%SZ";

/// The digits of the date part of the stamp that [`STAMP_FORMAT`] produces.
const STAMP_DATE_DIGITS: usize = 8;

/// The digits of the time part of the stamp that [`STAMP_FORMAT`] produces.
const STAMP_TIME_DIGITS: usize = 6;

/// The character between the date and the time of the stamp.
const STAMP_TIME_MARK: char = 'T';

/// The character that ends the stamp, for UTC.
const STAMP_UTC_MARK: char = 'Z';

/// The separator between the directives of a `WINFORGE_LOG` value.
const DIRECTIVE_SEPARATOR: char = ',';

/// The separator between the target and the level of a directive.
const DIRECTIVE_ASSIGNMENT: char = '=';

/// What replaces a line break inside a message, so that one record stays one line.
const LINE_BREAK_REPLACEMENT: &str = " | ";

/// The state of the file behind a sink.
enum FileState {
    /// No record has passed the level yet.
    Unopened,
    /// The file exists and receives the records.
    Open(File),
    /// Creating the file failed once; nothing is tried again.
    Disabled,
}

/// A logger that appends every record at or above its level to this process's own file.
pub struct FileSink {
    folder: PathBuf,
    front: String,
    level: LevelFilter,
    state: Mutex<FileState>,
}

impl FileSink {
    /// A sink that will write under `folder`, in a file named after `front`, for records at
    /// or above `level`. Nothing is touched on disk until the first record.
    #[must_use]
    pub fn new(folder: &Path, front: &str, level: LevelFilter) -> Self {
        Self {
            folder: folder.to_path_buf(),
            front: front.to_owned(),
            level,
            state: Mutex::new(FileState::Unopened),
        }
    }

    /// The level this sink records.
    #[must_use]
    pub fn level(&self) -> LevelFilter {
        self.level
    }

    /// Trims the folder, then creates this process's file.
    fn open(&self) -> Option<File> {
        fs::create_dir_all(&self.folder).ok()?;
        prune(&self.folder, &self.front, MAX_LOG_FILES.saturating_sub(1));
        let stamp = Timestamp::now().strftime(STAMP_FORMAT).to_string();
        let name = format!(
            "{front}{NAME_SEPARATOR}{stamp}{NAME_SEPARATOR}{pid}{LOG_EXTENSION}",
            front = self.front,
            pid = std::process::id(),
        );
        OpenOptions::new()
            .create_new(true)
            .append(true)
            .open(self.folder.join(name))
            .ok()
    }
}

impl Log for FileSink {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
            && (metadata.level() == Level::Error
                || metadata.target().starts_with(OWN_TARGET_PREFIX))
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_record(record);
        // A panic elsewhere while the lock was held must not silence the file for good.
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, FileState::Unopened) {
            *state = self.open().map_or(FileState::Disabled, FileState::Open);
        }
        if let FileState::Open(file) = &mut *state {
            // One call, so two processes never interleave inside a record.
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let FileState::Open(file) = &mut *state {
            let _ = file.flush();
        }
    }
}

/// Forwards every record to a file sink and, when there is one, to another logger.
pub struct CompositeLogger {
    sink: FileSink,
    also: Option<Box<dyn Log>>,
}

impl CompositeLogger {
    /// A logger that feeds `sink` and, if given, `also`.
    #[must_use]
    pub fn new(sink: FileSink, also: Option<Box<dyn Log>>) -> Self {
        Self { sink, also }
    }
}

impl Log for CompositeLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        self.sink.enabled(metadata)
            || self
                .also
                .as_ref()
                .is_some_and(|other| other.enabled(metadata))
    }

    fn log(&self, record: &Record) {
        self.sink.log(record);
        if let Some(other) = &self.also {
            other.log(record);
        }
    }

    fn flush(&self) {
        self.sink.flush();
        if let Some(other) = &self.also {
            other.flush();
        }
    }
}

/// The folder of the diagnostics files: under `data_dir`, the per-user data folder, or under
/// the temporary folder when the system does not say where that is.
#[must_use]
pub fn log_folder(data_dir: Option<&Path>) -> PathBuf {
    data_dir
        .map_or_else(
            || std::env::temp_dir().join(APPLICATION_DIRECTORY),
            Path::to_path_buf,
        )
        .join(LOG_DIRECTORY)
}

/// The most verbose level the global logger must let through so that both the file sink at
/// `level` and, when there is one, the other logger at `also_max` see their records.
#[must_use]
pub fn global_max_level(level: LevelFilter, also_max: Option<LevelFilter>) -> LevelFilter {
    also_max.map_or(level, |other| level.max(other))
}

/// Installs the global logger: a file sink under `folder` for `front` at `level`, plus
/// `also` when given, with `also_max` the most verbose level `also` wants, so the global
/// maximum covers both. Does nothing when a logger is already installed.
pub fn install(
    folder: &Path,
    front: &str,
    level: LevelFilter,
    also: Option<(Box<dyn Log>, LevelFilter)>,
) {
    let (also, also_max) = match also {
        Some((logger, max)) => (Some(logger), Some(max)),
        None => (None, None),
    };
    let logger = CompositeLogger::new(FileSink::new(folder, front, level), also);
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(global_max_level(level, also_max));
    }
}

/// The parsed value of `WINFORGE_LOG`: a comma-separated list of directives, each a level or
/// `target=level`. An entry that does not parse is skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Directives {
    /// The `target=level` directives, in the order written.
    targets: Vec<(String, LevelFilter)>,
    /// The bare level, when one is named; the last one written wins.
    bare: Option<LevelFilter>,
}

impl Directives {
    /// Parses `variable_value`; `None` or nothing that parses gives no directive at all.
    #[must_use]
    pub fn parse(variable_value: Option<&str>) -> Self {
        let mut directives = Self::default();
        for directive in variable_value
            .unwrap_or_default()
            .split(DIRECTIVE_SEPARATOR)
        {
            match directive.rsplit_once(DIRECTIVE_ASSIGNMENT) {
                Some((target, level)) => {
                    if let Ok(level) = level.trim().parse::<LevelFilter>() {
                        directives.targets.push((target.trim().to_owned(), level));
                    }
                }
                None => {
                    if let Ok(level) = directive.trim().parse::<LevelFilter>() {
                        directives.bare = Some(level);
                    }
                }
            }
        }
        directives
    }

    /// The most verbose level named anywhere, or `None` when no directive parsed.
    #[must_use]
    pub fn most_verbose(&self) -> Option<LevelFilter> {
        self.targets
            .iter()
            .map(|(_, level)| *level)
            .chain(self.bare)
            .max()
    }

    /// The level that applies to `target`: the directive with the longest target that
    /// `target` starts with, else the bare level, else off.
    #[must_use]
    pub fn level_for(&self, target: &str) -> LevelFilter {
        self.targets
            .iter()
            .filter(|(prefix, _)| target.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, level)| *level)
            .or(self.bare)
            .unwrap_or(LevelFilter::Off)
    }
}

/// The level a diagnostics file records. `variable_value` is a comma-separated list of
/// directives, each a level or `target=level`; the file takes the most verbose level named
/// anywhere in it, since the file's own target filter is fixed. Nothing that parses gives the
/// default.
#[must_use]
pub fn file_level(variable_value: Option<&str>) -> LevelFilter {
    Directives::parse(variable_value)
        .most_verbose()
        .unwrap_or(DEFAULT_FILE_LEVEL)
}

/// A logger that writes every record its directives let through to the error stream, in the
/// same one-line format as the file. It is off unless a directive names a level.
pub struct StderrSink {
    directives: Directives,
}

impl StderrSink {
    /// A sink filtered by the directives in `variable_value`; with none, it writes nothing.
    #[must_use]
    pub fn new(variable_value: Option<&str>) -> Self {
        Self {
            directives: Directives::parse(variable_value),
        }
    }

    /// The most verbose level this sink can let through.
    #[must_use]
    pub fn max_level(&self) -> LevelFilter {
        self.directives.most_verbose().unwrap_or(LevelFilter::Off)
    }
}

impl Log for StderrSink {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.directives.level_for(metadata.target())
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format_record(record);
        // One call on a locked stream, so a record is never split by another thread's.
        let _ = std::io::stderr().lock().write_all(line.as_bytes());
    }

    fn flush(&self) {}
}

/// One record as one line, newline included.
fn format_record(record: &Record) -> String {
    let message = record.args().to_string();
    let message = message
        .lines()
        .collect::<Vec<_>>()
        .join(LINE_BREAK_REPLACEMENT);
    format!(
        "{} {} {}: {}\n",
        Timestamp::now(),
        record.level(),
        record.target(),
        message
    )
}

/// Whether `text` has the exact shape of the stamp [`STAMP_FORMAT`] produces.
fn is_stamp(text: &str) -> bool {
    let Some(rest) = text.strip_suffix(STAMP_UTC_MARK) else {
        return false;
    };
    let Some((date, time)) = rest.split_once(STAMP_TIME_MARK) else {
        return false;
    };
    let digits =
        |part: &str, count: usize| part.len() == count && part.chars().all(|c| c.is_ascii_digit());
    digits(date, STAMP_DATE_DIGITS) && digits(time, STAMP_TIME_DIGITS)
}

/// Whether `name` is one of `front`'s own diagnostics files.
fn is_own_file(name: &str, front: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(front)
        .and_then(|rest| rest.strip_prefix(NAME_SEPARATOR))
    else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(LOG_EXTENSION) else {
        return false;
    };
    let Some((stamp, pid)) = rest.split_once(NAME_SEPARATOR) else {
        return false;
    };
    is_stamp(stamp) && !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit())
}

/// Deletes the oldest of `front`'s own files in `folder` until at most `keep` remain.
/// Anything else in the folder is left alone, and a failed deletion is ignored.
fn prune(folder: &Path, front: &str, keep: usize) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut own: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_own_file(name, front))
        .collect();
    // The compact stamp sorts the same way as time.
    own.sort();
    let surplus = own.len().saturating_sub(keep);
    for name in own.into_iter().take(surplus) {
        let _ = fs::remove_file(folder.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRONT: &str = "winforge";

    const OWN_TARGET: &str = "winforge_engine::runner";
    const FOREIGN_TARGET: &str = "iced_winit";

    fn emit_to(logger: &dyn Log, target: &str, level: Level, message: &str) {
        logger.log(
            &Record::builder()
                .args(format_args!("{message}"))
                .level(level)
                .target(target)
                .build(),
        );
    }

    fn emit(sink: &FileSink, level: Level, message: &str) {
        emit_to(sink, OWN_TARGET, level, message);
    }

    fn enabled(logger: &dyn Log, target: &str, level: Level) -> bool {
        logger.enabled(&Metadata::builder().level(level).target(target).build())
    }

    /// A logger that remembers the messages it was given, at its own level.
    struct Capture {
        level: LevelFilter,
        seen: std::sync::Arc<Mutex<Vec<String>>>,
    }

    impl Log for Capture {
        fn enabled(&self, metadata: &Metadata) -> bool {
            metadata.level() <= self.level
        }

        fn log(&self, record: &Record) {
            if self.enabled(record.metadata()) {
                self.seen.lock().unwrap().push(record.args().to_string());
            }
        }

        fn flush(&self) {}
    }

    fn files(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn no_record_means_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(LOG_DIRECTORY);
        let _sink = FileSink::new(&folder, FRONT, LevelFilter::Warn);
        assert!(!folder.exists());
    }

    #[test]
    fn first_record_creates_one_named_file() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Warn);
        emit(&sink, Level::Warn, "first");
        emit(&sink, Level::Error, "second");
        let names = files(dir.path());
        assert_eq!(names.len(), 1);
        assert!(is_own_file(&names[0], FRONT), "{names:?}");
        assert!(names[0].ends_with(&format!("-{}.log", std::process::id())));
        let text = fs::read_to_string(dir.path().join(&names[0])).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(
            text.lines()
                .next()
                .unwrap()
                .ends_with(&format!("WARN {OWN_TARGET}: first"))
        );
    }

    #[test]
    fn record_below_the_level_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Warn);
        emit(&sink, Level::Info, "quiet");
        assert!(files(dir.path()).is_empty());
    }

    #[test]
    fn multi_line_message_gives_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Warn);
        emit(&sink, Level::Warn, "one\r\ntwo\nthree");
        let names = files(dir.path());
        let text = fs::read_to_string(dir.path().join(&names[0])).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(text.ends_with("one | two | three\n"), "{text}");
    }

    #[test]
    fn retention_keeps_the_limit_and_spares_foreign_files() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..(MAX_LOG_FILES + 5) {
            let name = format!("{FRONT}-20200101T0000{index:02}Z-{index}.log");
            fs::write(dir.path().join(name), "old").unwrap();
        }
        fs::write(dir.path().join("other.txt"), "x").unwrap();
        fs::write(dir.path().join("winforge-notes.md"), "x").unwrap();
        fs::write(dir.path().join("winforge-gui-20200101T000000Z-1.log"), "x").unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Warn);
        emit(&sink, Level::Warn, "now");
        let names = files(dir.path());
        let own = names.iter().filter(|n| is_own_file(n, FRONT)).count();
        assert_eq!(own, MAX_LOG_FILES);
        assert!(names.contains(&"other.txt".to_owned()));
        assert!(names.contains(&"winforge-notes.md".to_owned()));
        assert!(names.contains(&"winforge-gui-20200101T000000Z-1.log".to_owned()));
        // Exactly the oldest files beyond the limit went; the first one kept stayed.
        let surplus = (MAX_LOG_FILES + 5) - (MAX_LOG_FILES - 1);
        for index in 0..surplus {
            let name = format!("{FRONT}-20200101T0000{index:02}Z-{index}.log");
            assert!(!names.contains(&name), "{name} should be deleted");
        }
        for index in surplus..(MAX_LOG_FILES + 5) {
            let name = format!("{FRONT}-20200101T0000{index:02}Z-{index}.log");
            assert!(names.contains(&name), "{name} should be kept");
        }
    }

    #[test]
    fn unwritable_folder_does_not_panic() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("file");
        fs::write(&blocker, "x").unwrap();
        let sink = FileSink::new(&blocker.join("logs"), FRONT, LevelFilter::Warn);
        emit(&sink, Level::Error, "lost");
        emit(&sink, Level::Error, "still lost");
        sink.flush();
    }

    #[test]
    fn file_level_reads_a_level_name_or_falls_back() {
        assert_eq!(file_level(None), DEFAULT_FILE_LEVEL);
        assert_eq!(file_level(Some("debug")), LevelFilter::Debug);
        assert_eq!(file_level(Some("nonsense")), DEFAULT_FILE_LEVEL);
        assert_eq!(file_level(Some("")), DEFAULT_FILE_LEVEL);
    }

    #[test]
    fn file_level_is_the_most_verbose_level_named_anywhere() {
        assert_eq!(
            file_level(Some("winforge_engine=debug,warn")),
            LevelFilter::Debug
        );
        assert_eq!(
            file_level(Some("error, winforge_detect=trace ,info")),
            LevelFilter::Trace
        );
        assert_eq!(file_level(Some("iced=info")), LevelFilter::Info);
        assert_eq!(file_level(Some("junk,x=nonsense")), DEFAULT_FILE_LEVEL);
        assert_eq!(file_level(Some("junk,x=error")), LevelFilter::Error);
    }

    #[test]
    fn directives_pick_the_longest_matching_target_then_the_bare_level() {
        let directives = Directives::parse(Some(
            "winforge_engine=debug, winforge_engine::runner=error,warn",
        ));
        assert_eq!(
            directives.level_for("winforge_engine::catalog"),
            LevelFilter::Debug
        );
        assert_eq!(
            directives.level_for("winforge_engine::runner::x"),
            LevelFilter::Error
        );
        assert_eq!(directives.level_for("iced"), LevelFilter::Warn);
        assert_eq!(directives.most_verbose(), Some(LevelFilter::Debug));
        let targets_only = Directives::parse(Some("winforge_engine=info"));
        assert_eq!(targets_only.level_for("iced"), LevelFilter::Off);
        assert_eq!(
            Directives::parse(None).level_for("winforge"),
            LevelFilter::Off
        );
        assert_eq!(
            Directives::parse(Some("junk,x=nonsense")).most_verbose(),
            None
        );
    }

    #[test]
    fn stderr_sink_is_off_unless_directives_name_a_level() {
        let off = StderrSink::new(None);
        assert_eq!(off.max_level(), LevelFilter::Off);
        assert!(!enabled(&off, OWN_TARGET, Level::Error));
        let sink = StderrSink::new(Some("winforge_engine=debug,warn"));
        assert_eq!(sink.max_level(), LevelFilter::Debug);
        assert!(enabled(&sink, OWN_TARGET, Level::Debug));
        assert!(!enabled(&sink, OWN_TARGET, Level::Trace));
        assert!(enabled(&sink, FOREIGN_TARGET, Level::Warn));
        assert!(!enabled(&sink, FOREIGN_TARGET, Level::Info));
    }

    #[test]
    fn file_sink_keeps_our_targets_and_foreign_errors_only() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Trace);
        assert!(enabled(&sink, OWN_TARGET, Level::Debug));
        assert!(enabled(&sink, OWN_TARGET_PREFIX, Level::Warn));
        assert!(enabled(&sink, FOREIGN_TARGET, Level::Error));
        assert!(!enabled(&sink, FOREIGN_TARGET, Level::Warn));
        assert!(!enabled(&sink, FOREIGN_TARGET, Level::Debug));
        emit_to(&sink, FOREIGN_TARGET, Level::Warn, "noise");
        assert!(files(dir.path()).is_empty());
        emit_to(&sink, FOREIGN_TARGET, Level::Error, "real");
        assert_eq!(files(dir.path()).len(), 1);
    }

    #[test]
    fn file_sink_never_exceeds_its_level_even_for_errors() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Off);
        assert!(!enabled(&sink, FOREIGN_TARGET, Level::Error));
        assert!(!enabled(&sink, OWN_TARGET, Level::Error));
    }

    #[test]
    fn composite_routes_each_record_by_each_sinks_own_filter() {
        let dir = tempfile::tempdir().unwrap();
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let other = Capture {
            level: LevelFilter::Info,
            seen: std::sync::Arc::clone(&seen),
        };
        let composite = CompositeLogger::new(
            FileSink::new(dir.path(), FRONT, LevelFilter::Warn),
            Some(Box::new(other)),
        );
        emit_to(&composite, OWN_TARGET, Level::Info, "own-info");
        emit_to(&composite, OWN_TARGET, Level::Warn, "own-warn");
        emit_to(&composite, FOREIGN_TARGET, Level::Warn, "foreign-warn");
        emit_to(&composite, FOREIGN_TARGET, Level::Error, "foreign-error");
        emit_to(&composite, OWN_TARGET, Level::Debug, "own-debug");
        composite.flush();
        assert_eq!(
            *seen.lock().unwrap(),
            ["own-info", "own-warn", "foreign-warn", "foreign-error"]
        );
        let names = files(dir.path());
        let text = fs::read_to_string(dir.path().join(&names[0])).unwrap();
        let messages: Vec<&str> = text
            .lines()
            .filter_map(|line| line.rsplit(": ").next())
            .collect();
        assert_eq!(messages, ["own-warn", "foreign-error"]);
        assert!(enabled(&composite, OWN_TARGET, Level::Info));
        assert!(enabled(&composite, FOREIGN_TARGET, Level::Warn));
        assert!(!enabled(&composite, OWN_TARGET, Level::Debug));
    }

    #[test]
    fn composite_without_another_logger_is_the_file_sink_alone() {
        let dir = tempfile::tempdir().unwrap();
        let composite =
            CompositeLogger::new(FileSink::new(dir.path(), FRONT, LevelFilter::Warn), None);
        assert!(enabled(&composite, OWN_TARGET, Level::Warn));
        assert!(!enabled(&composite, OWN_TARGET, Level::Info));
        assert!(!enabled(&composite, FOREIGN_TARGET, Level::Warn));
    }

    #[test]
    fn global_maximum_covers_both_sinks() {
        assert_eq!(global_max_level(LevelFilter::Warn, None), LevelFilter::Warn);
        assert_eq!(
            global_max_level(LevelFilter::Warn, Some(LevelFilter::Off)),
            LevelFilter::Warn
        );
        assert_eq!(
            global_max_level(LevelFilter::Warn, Some(LevelFilter::Trace)),
            LevelFilter::Trace
        );
        assert_eq!(
            global_max_level(LevelFilter::Debug, Some(LevelFilter::Error)),
            LevelFilter::Debug
        );
    }

    #[test]
    fn log_folder_sits_under_the_data_folder_or_the_temporary_one() {
        let base = Path::new("data");
        assert_eq!(log_folder(Some(base)), base.join(LOG_DIRECTORY));
        assert_eq!(
            log_folder(None),
            std::env::temp_dir()
                .join(APPLICATION_DIRECTORY)
                .join(LOG_DIRECTORY)
        );
    }

    #[test]
    fn a_poisoned_lock_does_not_silence_the_sink() {
        let dir = tempfile::tempdir().unwrap();
        let sink = FileSink::new(dir.path(), FRONT, LevelFilter::Warn);
        let _ = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _guard = sink.state.lock().unwrap();
                    panic!("poison the lock");
                })
                .join()
        });
        assert!(sink.state.is_poisoned());
        emit(&sink, Level::Warn, "after the panic");
        let names = files(dir.path());
        assert_eq!(names.len(), 1);
        let text = fs::read_to_string(dir.path().join(&names[0])).unwrap();
        assert!(text.contains("after the panic"));
    }

    #[test]
    fn own_file_requires_the_exact_stamp_shape() {
        assert!(is_own_file("winforge-20261207T123456Z-42.log", FRONT));
        assert!(!is_own_file("winforge-ZZZZZZZZZZZZZZZZ-1.log", FRONT));
        assert!(!is_own_file("winforge-2026120TT123456Z-1.log", FRONT));
        assert!(!is_own_file("winforge-20261207T12345Z-1.log", FRONT));
        assert!(!is_own_file("winforge-20261207T123456Z-.log", FRONT));
        assert!(!is_own_file("winforge-20261207T123456Z-x.log", FRONT));
        assert!(!is_own_file("winforge-gui-20261207T123456Z-1.log", FRONT));
    }

    #[test]
    fn the_stamp_the_sink_writes_has_the_shape_the_check_expects() {
        let stamp = Timestamp::now().strftime(STAMP_FORMAT).to_string();
        assert!(is_stamp(&stamp), "{stamp}");
    }
}
