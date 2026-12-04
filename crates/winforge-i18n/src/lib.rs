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

//! Localisation infrastructure shared by the workspace crates that show text to the user.
//!
//! The `fl!` macro of `i18n-embed-fl` resolves a key against the `i18n.toml` of the crate
//! that calls it, so every crate with user-facing text owns its files, at
//! `i18n/<language>/<name>.ftl`. This crate holds what they share: the supported languages,
//! the fallback, the name of the assets directory, and [`find_gaps`], which each of them
//! runs in a test.
//!
//! New text is written in the fallback language first and translated later, so a key
//! missing from another language is allowed (the fallback shows meanwhile). A key the
//! fallback lacks is refused, because nothing resolves it. A translation whose variables
//! are not the fallback's is refused too, in both directions: Fluent prints an error in
//! place of a variable it is never given, and silently drops one it is given and not
//! asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use fluent_syntax::parser;

/// Language used when a message is missing in the requested one.
pub const FALLBACK_LANGUAGE: &str = "en";

/// Languages every user-facing crate ships, fallback first.
pub const SUPPORTED_LANGUAGES: [&str; 2] = ["en", "fr"];

/// Directory, relative to a crate root, that holds its Fluent files. The `i18n.toml` of
/// each crate names the same directory.
pub const ASSETS_DIR: &str = "i18n";

/// Extension of a Fluent resource file.
const FTL_EXTENSION: &str = "ftl";

/// How a translation differs from the fallback language for one key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GapKind {
    /// The key exists in the fallback language and not in this one. Allowed: the fallback
    /// shows meanwhile.
    Missing,
    /// The key exists in this language and not in the fallback one. A defect: nothing
    /// resolves it.
    Extra,
    /// The key exists in both, and this language's text names other variables. A defect.
    Variables {
        /// Variables the fallback text names.
        expected: BTreeSet<String>,
        /// Variables this language's text names.
        found: BTreeSet<String>,
    },
}

/// One key that is not the same in a translation as in the fallback language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    /// Language the gap was found in.
    pub language: String,
    /// Fluent file name, without its extension.
    pub domain: String,
    /// Fluent message identifier.
    pub key: String,
    /// Direction of the difference.
    pub kind: GapKind,
}

impl Gap {
    /// Whether this gap must fail a test. A missing translation does not.
    #[must_use]
    pub fn is_defect(&self) -> bool {
        !matches!(self.kind, GapKind::Missing)
    }
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let location = format!("{}/{}.{FTL_EXTENSION}", self.language, self.domain);
        match &self.kind {
            GapKind::Missing => write!(
                f,
                "{location}: key `{}` is not translated yet (the {FALLBACK_LANGUAGE} text shows)",
                self.key
            ),
            GapKind::Extra => write!(
                f,
                "{location}: key `{}` is missing from the fallback language \
                 ({FALLBACK_LANGUAGE}), so nothing resolves it",
                self.key
            ),
            GapKind::Variables { expected, found } => write!(
                f,
                "{location}: key `{}` names variables {} where the fallback language \
                 ({FALLBACK_LANGUAGE}) names {}",
                self.key,
                variable_list(found),
                variable_list(expected)
            ),
        }
    }
}

fn variable_list(names: &BTreeSet<String>) -> String {
    if names.is_empty() {
        return "{none}".to_owned();
    }
    let joined: Vec<String> = names.iter().map(|name| format!("${name}")).collect();
    format!("{{{}}}", joined.join(", "))
}

/// Everything [`find_gaps`] found, allowed gaps included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GapReport {
    /// Every gap, ordered by file, then language, then key.
    pub gaps: Vec<Gap>,
}

impl GapReport {
    /// The gaps that must fail a test.
    #[must_use]
    pub fn defects(&self) -> Vec<&Gap> {
        self.gaps.iter().filter(|gap| gap.is_defect()).collect()
    }

    /// The keys still to translate; allowed.
    #[must_use]
    pub fn untranslated(&self) -> Vec<&Gap> {
        self.gaps.iter().filter(|gap| !gap.is_defect()).collect()
    }

    /// Whether no gap is a defect.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.gaps.iter().all(|gap| !gap.is_defect())
    }
}

/// Lists the defects, one per line, so a failing test names the keys. Allowed gaps are
/// left out: see [`GapReport::untranslated`].
impl fmt::Display for GapReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let defects = self.defects();
        if defects.is_empty() {
            return write!(f, "no localisation defect");
        }
        write!(f, "{} localisation defect(s):", defects.len())?;
        for gap in defects {
            write!(f, "\n  {gap}")?;
        }
        Ok(())
    }
}

/// Reasons [`find_gaps`] could not compare the languages.
#[derive(Debug)]
pub enum CheckError {
    /// A directory or a Fluent file could not be read.
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// A Fluent file did not parse.
    Parse {
        /// File that failed.
        path: PathBuf,
        /// Number of syntax errors reported by the parser.
        errors: usize,
    },
    /// The directory has no folder for the fallback language.
    MissingFallback {
        /// The `i18n` directory that was checked.
        path: PathBuf,
    },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Parse { path, errors } => {
                write!(f, "{}: {errors} Fluent syntax error(s)", path.display())
            }
            Self::MissingFallback { path } => write!(
                f,
                "{}: no folder for the fallback language ({FALLBACK_LANGUAGE})",
                path.display()
            ),
        }
    }
}

impl std::error::Error for CheckError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse { .. } | Self::MissingFallback { .. } => None,
        }
    }
}

/// What one Fluent entry names: the variables it reads and the functions it calls.
#[derive(Debug, Default)]
struct Names {
    variables: BTreeSet<String>,
    functions: BTreeSet<String>,
}

/// What every message and term of a Fluent source names, by identifier. A term keeps its
/// leading dash, so it cannot collide with a message.
fn entry_names(source: &str) -> Result<BTreeMap<String, (bool, Names)>, usize> {
    let resource = parser::parse(source).map_err(|(_, errors)| errors.len())?;
    Ok(resource
        .body
        .iter()
        .filter_map(|entry| {
            let (key, is_message, value, attributes) = match entry {
                Entry::Message(message) => (
                    message.id.name.to_owned(),
                    true,
                    message.value.as_ref(),
                    &message.attributes,
                ),
                Entry::Term(term) => (
                    format!("-{}", term.id.name),
                    false,
                    Some(&term.value),
                    &term.attributes,
                ),
                _ => return None,
            };
            let mut names = Names::default();
            value
                .into_iter()
                .chain(attributes.iter().map(|attribute| &attribute.value))
                .for_each(|pattern| pattern_names(pattern, &mut names));
            Some((key, (is_message, names)))
        })
        .collect())
}

/// Variables each message of a Fluent source names, in its value, its variants and its
/// attributes, by message identifier.
///
/// # Errors
///
/// Returns the number of syntax errors when the source does not parse cleanly.
pub fn message_variables(source: &str) -> Result<BTreeMap<String, BTreeSet<String>>, usize> {
    Ok(entry_names(source)?
        .into_iter()
        .filter(|(_, (is_message, _))| *is_message)
        .map(|(key, (_, names))| (key, names.variables))
        .collect())
}

/// Functions each message or term of a Fluent source calls, by identifier, leaving out the
/// entries that call none. A term is named with its leading dash.
///
/// # Errors
///
/// Returns the number of syntax errors when the source does not parse cleanly.
pub fn entry_functions(source: &str) -> Result<BTreeMap<String, BTreeSet<String>>, usize> {
    Ok(entry_names(source)?
        .into_iter()
        .filter(|(_, (_, names))| !names.functions.is_empty())
        .map(|(key, (_, names))| (key, names.functions))
        .collect())
}

fn pattern_names(pattern: &Pattern<&str>, names: &mut Names) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            expression_names(expression, names);
        }
    }
}

fn expression_names(expression: &Expression<&str>, names: &mut Names) {
    match expression {
        Expression::Select { selector, variants } => {
            inline_names(selector, names);
            for variant in variants {
                pattern_names(&variant.value, names);
            }
        }
        Expression::Inline(inline) => inline_names(inline, names),
    }
}

fn inline_names(inline: &InlineExpression<&str>, names: &mut Names) {
    let arguments = match inline {
        InlineExpression::VariableReference { id } => {
            names.variables.insert(id.name.to_owned());
            None
        }
        InlineExpression::Placeable { expression } => {
            expression_names(expression, names);
            None
        }
        InlineExpression::FunctionReference { id, arguments } => {
            names.functions.insert(id.name.to_owned());
            Some(arguments)
        }
        InlineExpression::TermReference { arguments, .. } => arguments.as_ref(),
        InlineExpression::StringLiteral { .. }
        | InlineExpression::NumberLiteral { .. }
        | InlineExpression::MessageReference { .. } => None,
    };
    if let Some(arguments) = arguments {
        for argument in arguments
            .positional
            .iter()
            .chain(arguments.named.iter().map(|named| &named.value))
        {
            inline_names(argument, names);
        }
    }
}

/// The messages of one Fluent file, with the variables each names.
type Messages = BTreeMap<String, BTreeSet<String>>;

/// Compares every language folder under `i18n_dir` against the fallback language.
///
/// `i18n_dir` is the `i18n` directory of a crate; each `<language>/<name>.ftl` below it is
/// parsed. A file that exists in one language only counts as empty in the others.
///
/// # Errors
///
/// Returns [`CheckError`] when the fallback folder is absent, a path is unreadable, or a
/// file does not parse.
pub fn find_gaps(i18n_dir: &Path) -> Result<GapReport, CheckError> {
    let catalogs = load_catalogs(i18n_dir)?;
    let empty = BTreeMap::new();
    let reference = catalogs
        .get(FALLBACK_LANGUAGE)
        .ok_or_else(|| CheckError::MissingFallback {
            path: i18n_dir.to_owned(),
        })?;
    let domains: BTreeSet<&String> = catalogs.values().flat_map(BTreeMap::keys).collect();
    let mut gaps = Vec::new();
    for domain in domains {
        let expected = reference.get(domain).unwrap_or(&empty);
        for (language, files) in &catalogs {
            if language == FALLBACK_LANGUAGE {
                continue;
            }
            let translated = files.get(domain).unwrap_or(&empty);
            compare(language, domain, expected, translated, &mut gaps);
        }
    }
    Ok(GapReport { gaps })
}

fn compare(
    language: &str,
    domain: &str,
    expected: &Messages,
    found: &Messages,
    out: &mut Vec<Gap>,
) {
    let gap = |key: &String, kind: GapKind| Gap {
        language: language.to_owned(),
        domain: domain.to_owned(),
        key: key.clone(),
        kind,
    };
    for (key, variables) in expected {
        match found.get(key) {
            None => out.push(gap(key, GapKind::Missing)),
            Some(translated) if translated != variables => out.push(gap(
                key,
                GapKind::Variables {
                    expected: variables.clone(),
                    found: translated.clone(),
                },
            )),
            Some(_) => {}
        }
    }
    out.extend(
        found
            .keys()
            .filter(|key| !expected.contains_key(*key))
            .map(|key| gap(key, GapKind::Extra)),
    );
}

/// Every `<language>/<name>.ftl` under `i18n_dir`, parsed, by language then file name.
fn load_catalogs(
    i18n_dir: &Path,
) -> Result<BTreeMap<String, BTreeMap<String, Messages>>, CheckError> {
    let mut catalogs = BTreeMap::new();
    for language_dir in read_dir_paths(i18n_dir)?
        .into_iter()
        .filter(|path| path.is_dir())
    {
        let Some(language) = language_dir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let mut files = BTreeMap::new();
        for path in read_dir_paths(&language_dir)? {
            let is_ftl = path
                .extension()
                .is_some_and(|extension| extension == FTL_EXTENSION);
            let Some(domain) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if is_ftl && path.is_file() {
                files.insert(domain.to_owned(), load_messages(&path)?);
            }
        }
        catalogs.insert(language.to_owned(), files);
    }
    Ok(catalogs)
}

fn read_dir_paths(dir: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let io_error = |source| CheckError::Io {
        path: dir.to_owned(),
        source,
    };
    fs::read_dir(dir)
        .map_err(io_error)?
        .map(|entry| entry.map(|entry| entry.path()).map_err(io_error))
        .collect()
}

fn load_messages(path: &Path) -> Result<Messages, CheckError> {
    let source = fs::read_to_string(path).map_err(|source| CheckError::Io {
        path: path.to_owned(),
        source,
    })?;
    message_variables(&source).map_err(|errors| CheckError::Parse {
        path: path.to_owned(),
        errors,
    })
}

/// One call of a Fluent function in a message or a term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionReference {
    /// Language folder the file is in.
    pub language: String,
    /// The Fluent file.
    pub file: PathBuf,
    /// Message identifier, or term identifier with its leading dash.
    pub key: String,
    /// Name of the function, for example the one Fluent spells in capitals for numbers.
    pub function: String,
}

impl fmt::Display for FunctionReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: key `{}` calls the Fluent function `{}`",
            self.file.display(),
            self.key,
            self.function
        )
    }
}

/// Result of [`find_function_references`]: what was found, and which files were read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionScan {
    /// Every function call found, ordered by language, file, then key.
    pub references: Vec<FunctionReference>,
    /// Every Fluent file read, so a caller can prove the scan reached where it should.
    pub scanned: Vec<PathBuf>,
}

impl FunctionScan {
    /// Whether no Fluent function is called anywhere.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.references.is_empty()
    }
}

/// Lists the calls, one per line, with the reason a call is refused.
impl fmt::Display for FunctionScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.references.is_empty() {
            return write!(f, "no Fluent function reference");
        }
        write!(
            f,
            "{} Fluent function reference(s); the loader does not register the built-in \
             functions (i18n-embed 0.16.0), so each call is printed literally. Pass plain \
             variables and let each language own the whole pattern:",
            self.references.len()
        )?;
        for reference in &self.references {
            write!(f, "\n  {reference}")?;
        }
        Ok(())
    }
}

/// Finds every call of a Fluent function under `i18n_dir`, whatever its name.
///
/// The parser resolves a call whatever the spacing around its parentheses, so this does
/// not depend on how the call is written. Every function is refused, not only the one
/// that is known to fail today: the next one would fail the same way.
///
/// # Errors
///
/// Returns [`CheckError`] when a path is unreadable or a file does not parse.
pub fn find_function_references(i18n_dir: &Path) -> Result<FunctionScan, CheckError> {
    let mut scan = FunctionScan::default();
    for language_dir in read_dir_paths(i18n_dir)?
        .into_iter()
        .filter(|path| path.is_dir())
    {
        let language = language_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_owned();
        for path in ftl_files(&language_dir)? {
            let source = fs::read_to_string(&path).map_err(|source| CheckError::Io {
                path: path.clone(),
                source,
            })?;
            let functions = entry_functions(&source).map_err(|errors| CheckError::Parse {
                path: path.clone(),
                errors,
            })?;
            for (key, names) in functions {
                for function in names {
                    scan.references.push(FunctionReference {
                        language: language.clone(),
                        file: path.clone(),
                        key: key.clone(),
                        function,
                    });
                }
            }
            scan.scanned.push(path);
        }
    }
    Ok(scan)
}

/// The Fluent files directly inside a language folder.
fn ftl_files(language_dir: &Path) -> Result<Vec<PathBuf>, CheckError> {
    Ok(read_dir_paths(language_dir)?
        .into_iter()
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|extension| extension == FTL_EXTENSION)
        })
        .collect())
}
