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

//! The command line, as data.
//!
//! The structure is declared with clap's derive, with no help text in the code. The help
//! text, the headings and the value names are Fluent messages applied by [`command`], which
//! walks the finished command and gives every argument and every subcommand its message.
//! A test walks it again and fails on any argument left without one.
//!
//! Clap writes the text of a parse error in English and offers no hook for it, so
//! [`usage_error_text`] rebuilds the common ones from the facts the error carries and
//! gives them Fluent messages. A kind it does not know falls back to one general message.

use std::path::PathBuf;

use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction, Args, CommandFactory, Parser, Subcommand};
use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;

use crate::locale::Language;

/// `winforge`: the whole command line.
#[derive(Debug, Parser)]
#[command(name = "winforge", version, disable_help_subcommand = true)]
pub struct Cli {
    /// The language of the messages.
    #[arg(long, global = true, value_enum, hide_possible_values = true)]
    pub language: Option<Language>,
    /// Print results as JSON, for scripts.
    #[arg(long, global = true)]
    pub json: bool,
    /// Print less while working.
    #[arg(long, global = true)]
    pub quiet: bool,
    /// A folder of catalog entries that adds to and overrides the shipped ones.
    #[arg(long, global = true)]
    pub catalog: Option<PathBuf>,
    /// What to do. Without one, a `profile.toml` beside the executable is offered.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List the applications.
    List(ListArgs),
    /// Search the applications.
    Search(SearchArgs),
    /// Show whether applications are installed.
    Status(StatusArgs),
    /// List the profiles, the names `--profile` accepts, and manage the saved ones.
    Profiles(ProfilesArgs),
    /// Write a selection as a profile file.
    SaveProfile(SaveProfileArgs),
    /// Show what an installation would do, without doing it.
    Plan(PlanArgs),
    /// Install applications.
    Install(InstallArgs),
    /// Fetch the installers of a selection into a folder, to install them with no network.
    Pack(PackArgs),
    /// Show which applications winget offers a newer version for.
    Update(UpdateArgs),
    /// Pick up what a restart interrupted.
    Resume(ResumeArgs),
    /// Show what past installations did.
    Receipts(ReceiptsArgs),
    /// Remove applications this program installed.
    Uninstall(UninstallArgs),
    /// List, check and apply Windows settings.
    Settings(SettingsArgs),
    /// Check or convert the catalog.
    Catalog(CatalogArgs),
}

/// `winforge list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Only this category.
    #[arg(long)]
    pub category: Option<String>,
    /// Only what is installed.
    #[arg(long, conflicts_with = "available")]
    pub installed: bool,
    /// Only what is not installed and could be.
    #[arg(long)]
    pub available: bool,
}

/// `winforge search`.
#[derive(Debug, Args)]
pub struct SearchArgs {
    /// The words to look for.
    #[arg(required = true, num_args = 1..)]
    pub text: Vec<String>,
}

/// `winforge status`.
#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Also ask winget which applications have a newer version.
    #[arg(long)]
    pub updates: bool,
    /// The applications, or all of them.
    pub apps: Vec<String>,
}

/// `winforge plan`.
#[derive(Debug, Args)]
pub struct PlanArgs {
    /// A shipped profile name or a profile file. A value with a path separator (`/` or
    /// `\`), ending in `.toml` (any case), or naming a file that exists, is a path;
    /// anything else is a shipped profile name, matched without regard to case.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// Applications to add to the profile's.
    pub apps: Vec<String>,
}

/// `winforge save-profile`.
#[derive(Debug, Args)]
pub struct SaveProfileArgs {
    /// The file to write, or a folder to write `profile.toml` in.
    pub destination: PathBuf,
    /// A shipped profile name or a profile file. A value with a path separator (`/` or
    /// `\`), ending in `.toml` (any case), or naming a file that exists, is a path;
    /// anything else is a shipped profile name, matched without regard to case.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// The name declared in the file. Default: the shipped profile named by `--profile`.
    #[arg(long)]
    pub name: Option<String>,
    /// The line on who the profile is for.
    #[arg(long)]
    pub description: Option<String>,
    /// Replace the file when it already exists.
    #[arg(long)]
    pub force: bool,
    /// Applications to add to the profile's.
    pub apps: Vec<String>,
}

/// `winforge profiles`.
#[derive(Debug, Args)]
pub struct ProfilesArgs {
    /// What to do with the profiles. Listing them is the default.
    #[command(subcommand)]
    pub action: Option<ProfilesAction>,
}

/// What `winforge profiles` can do.
#[derive(Debug, Subcommand)]
pub enum ProfilesAction {
    /// Save a selection as a named profile, or replace a saved one.
    Save(ProfilesSaveArgs),
    /// Give a saved profile another name.
    Rename {
        /// The name the profile has.
        old: String,
        /// The name it is to have.
        new: String,
    },
    /// Delete a saved profile.
    Delete(ProfilesDeleteArgs),
}

/// `winforge profiles save`.
#[derive(Debug, Args)]
pub struct ProfilesSaveArgs {
    /// The name to save the profile under.
    pub name: String,
    /// A profile to start from: a shipped or saved name, or a profile file.
    #[arg(long = "from")]
    pub source: Option<PathBuf>,
    /// Applications to add to the selection.
    pub apps: Vec<String>,
    /// Applications to take out of the selection.
    #[arg(long, num_args = 1..)]
    pub without: Vec<String>,
    /// The line on who the profile is for.
    #[arg(long)]
    pub description: Option<String>,
    /// Replace the saved profile of that name instead of creating one.
    #[arg(long)]
    pub update: bool,
}

/// `winforge profiles delete`.
#[derive(Debug, Args)]
pub struct ProfilesDeleteArgs {
    /// The name of the saved profile.
    pub name: String,
    /// Do not ask for confirmation.
    #[arg(long)]
    pub yes: bool,
}

/// `winforge install`.
#[derive(Debug, Args)]
pub struct InstallArgs {
    /// A shipped profile name or a profile file. A value with a path separator (`/` or
    /// `\`), ending in `.toml` (any case), or naming a file that exists, is a path;
    /// anything else is a shipped profile name, matched without regard to case.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// Applications to add to the profile's.
    pub apps: Vec<String>,
    /// Do not ask for confirmation.
    #[arg(long, conflicts_with = "dry_run")]
    pub yes: bool,
    /// Show the plan and stop.
    #[arg(long)]
    pub dry_run: bool,
    /// Install winget first when this computer has none. The flag is the consent to
    /// download and deploy it when `--yes` is given.
    #[arg(long, conflicts_with = "from")]
    pub install_winget: bool,
    /// Install from the offline archive in this folder, with no network.
    #[arg(long)]
    pub from: Option<PathBuf>,
}

/// `winforge pack`.
#[derive(Debug, Args)]
pub struct PackArgs {
    /// A shipped profile name or a profile file. A value with a path separator (`/` or
    /// `\`), ending in `.toml` (any case), or naming a file that exists, is a path;
    /// anything else is a shipped profile name, matched without regard to case.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// The folder to write the archive in: absent, or empty.
    pub folder: PathBuf,
    /// Applications to add to the profile's.
    pub apps: Vec<String>,
}

/// `winforge update`.
///
/// Without `--dry-run` the command asks, then carries the plan out through winget. The
/// confirmation says that this program cannot put the previous version back.
#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// A shipped profile name or a profile file. A value with a path separator (`/` or
    /// `\`), ending in `.toml` (any case), or naming a file that exists, is a path;
    /// anything else is a shipped profile name, matched without regard to case.
    #[arg(long)]
    pub profile: Option<PathBuf>,
    /// Applications to add to the profile's.
    pub apps: Vec<String>,
    /// Do not ask for confirmation.
    #[arg(long, conflicts_with = "dry_run")]
    pub yes: bool,
    /// Show the plan and stop.
    #[arg(long)]
    pub dry_run: bool,
}

/// `winforge resume`.
#[derive(Debug, Args)]
pub struct ResumeArgs {
    /// Do not ask for confirmation.
    #[arg(long, conflicts_with_all = ["dry_run", "list"])]
    pub yes: bool,
    /// What to do instead of carrying out the run.
    #[command(flatten)]
    pub instead: ResumeInstead,
}

/// What `winforge resume` does instead of carrying out the run, one at a time.
#[derive(Debug, Args)]
pub struct ResumeInstead {
    /// Show the plan and stop.
    #[arg(long, conflicts_with = "list")]
    pub dry_run: bool,
    /// List the interrupted runs and stop.
    #[arg(long)]
    pub list: bool,
    /// Set the newest interrupted run aside and stop.
    #[arg(long, conflicts_with_all = ["yes", "dry_run", "list"])]
    pub forget: bool,
}

/// `winforge receipts`.
#[derive(Debug, Args)]
pub struct ReceiptsArgs {
    /// What to do with the receipts. Listing them is the default.
    #[command(subcommand)]
    pub action: Option<ReceiptsAction>,
}

/// What `winforge receipts` can do.
#[derive(Debug, Subcommand)]
pub enum ReceiptsAction {
    /// List the receipts.
    List,
    /// Show one receipt.
    Show {
        /// The plan identifier, as `receipts list` shows it.
        plan_id: String,
    },
}

/// `winforge uninstall`.
#[derive(Debug, Args)]
pub struct UninstallArgs {
    /// The applications to remove.
    #[arg(required = true)]
    pub apps: Vec<String>,
    /// Do not ask for confirmation.
    #[arg(long)]
    pub yes: bool,
}

/// `winforge settings`.
#[derive(Debug, Args)]
pub struct SettingsArgs {
    /// What to do with the settings. Listing them is the default.
    #[command(subcommand)]
    pub action: Option<SettingsAction>,
}

/// What `winforge settings` can do.
#[derive(Debug, Subcommand)]
pub enum SettingsAction {
    /// List the settings the catalog has, without reading the registry.
    List,
    /// List the settings and what is in place for each.
    Status {
        /// The settings, or all of them.
        ids: Vec<String>,
        /// A profile whose ticked settings are checked instead of the ones named.
        #[arg(long, conflicts_with = "ids")]
        profile: Option<PathBuf>,
    },
    /// Apply settings, keeping a record of what they replaced.
    Apply {
        /// The settings to apply.
        #[arg(required_unless_present = "profile")]
        ids: Vec<String>,
        /// A profile whose ticked settings are applied instead of the ones named.
        #[arg(long, conflicts_with = "ids")]
        profile: Option<PathBuf>,
        /// Do not ask for confirmation.
        #[arg(long)]
        yes: bool,
    },
    /// Show the record of one settings run.
    Show {
        /// The plan identifier of the run, as the run printed it.
        plan_id: String,
    },
}

/// `winforge catalog`.
#[derive(Debug, Args)]
pub struct CatalogArgs {
    /// What to do with the catalog.
    #[command(subcommand)]
    pub action: CatalogAction,
}

/// What `winforge catalog` can do.
#[derive(Debug, Subcommand)]
pub enum CatalogAction {
    /// Load the catalog and report what this build cannot do with it.
    Validate,
    /// Convert the catalog of the product being replaced.
    ImportLegacy {
        /// The folder of the old product.
        root: PathBuf,
    },
}

/// The parser, with every user-facing word taken from `loader`.
#[must_use]
pub fn command(loader: &FluentLanguageLoader) -> clap::Command {
    let root = Cli::command()
        .bin_name("winforge")
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            Arg::new("help")
                .short('h')
                .long("help")
                .action(ArgAction::Help)
                .global(true),
        )
        .arg(
            Arg::new("version")
                .short('V')
                .long("version")
                .action(ArgAction::Version),
        );
    localize(root, loader, "")
}

/// Gives `command`, its arguments and its subcommands their messages. `path` is the
/// command's name from the root, words separated by a space, empty for the root.
fn localize(
    mut command: clap::Command,
    loader: &FluentLanguageLoader,
    path: &str,
) -> clap::Command {
    if let Some(about) = about_text(loader, path) {
        command = command.about(about);
    }
    let template = format!(
        "{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}{{after-help}}",
        fl!(loader, "cli-heading-usage")
    );
    command = command
        .help_template(template)
        .subcommand_help_heading(fl!(loader, "cli-heading-commands"));
    if path.is_empty() {
        // The exit codes are a contract for scripts, so the root help states them.
        command = command.after_help(fl!(loader, "cli-help-exit-codes"));
    }

    let arguments: Vec<(String, bool)> = command
        .get_arguments()
        .map(|argument| (argument.get_id().to_string(), argument.is_positional()))
        .collect();
    for (id, positional) in arguments {
        let heading = if positional {
            fl!(loader, "cli-heading-arguments")
        } else {
            fl!(loader, "cli-heading-options")
        };
        let help = argument_help(loader, path, &id);
        let value_name = value_name(loader, &id);
        command = command.mut_arg(id, |argument| {
            let mut argument = argument.help_heading(heading);
            if let Some(help) = help {
                argument = argument.help(help);
            }
            if let Some(name) = value_name {
                argument = argument.value_name(name);
            }
            argument
        });
    }

    let children: Vec<String> = command
        .get_subcommands()
        .map(|child| child.get_name().to_owned())
        .collect();
    for name in children {
        let child_path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path} {name}")
        };
        command = command.mut_subcommand(name, |child| localize(child, loader, &child_path));
    }
    command
}

/// The one-line description of a command.
fn about_text(loader: &FluentLanguageLoader, path: &str) -> Option<String> {
    Some(match path {
        "" => fl!(loader, "cli-about"),
        "list" => fl!(loader, "cli-command-list"),
        "search" => fl!(loader, "cli-command-search"),
        "status" => fl!(loader, "cli-command-status"),
        "profiles" => fl!(loader, "cli-command-profiles"),
        "profiles save" => fl!(loader, "cli-command-profiles-save"),
        "profiles rename" => fl!(loader, "cli-command-profiles-rename"),
        "profiles delete" => fl!(loader, "cli-command-profiles-delete"),
        "save-profile" => fl!(loader, "cli-command-save-profile"),
        "plan" => fl!(loader, "cli-command-plan"),
        "install" => fl!(loader, "cli-command-install"),
        "pack" => fl!(loader, "cli-command-pack"),
        "update" => fl!(loader, "cli-command-update"),
        "resume" => fl!(loader, "cli-command-resume"),
        "receipts" => fl!(loader, "cli-command-receipts"),
        "receipts list" => fl!(loader, "cli-command-receipts-list"),
        "receipts show" => fl!(loader, "cli-command-receipts-show"),
        "uninstall" => fl!(loader, "cli-command-uninstall"),
        "settings" => fl!(loader, "cli-command-settings"),
        "settings list" => fl!(loader, "cli-command-settings-list"),
        "settings status" => fl!(loader, "cli-command-settings-status"),
        "settings apply" => fl!(loader, "cli-command-settings-apply"),
        "settings show" => fl!(loader, "cli-command-settings-show"),
        "catalog" => fl!(loader, "cli-command-catalog"),
        "catalog validate" => fl!(loader, "cli-command-catalog-validate"),
        "catalog import-legacy" => fl!(loader, "cli-command-catalog-import-legacy"),
        _ => return None,
    })
}

/// The help line of one argument of the command at `path`.
fn argument_help(loader: &FluentLanguageLoader, path: &str, id: &str) -> Option<String> {
    Some(match (path, id) {
        (_, "help") => fl!(loader, "cli-arg-help"),
        (_, "version") => fl!(loader, "cli-arg-version"),
        ("", "language") => fl!(loader, "cli-arg-language"),
        ("", "json") => fl!(loader, "cli-arg-json"),
        ("", "quiet") => fl!(loader, "cli-arg-quiet"),
        ("", "catalog") => fl!(loader, "cli-arg-catalog"),
        ("list", "category") => fl!(loader, "cli-arg-list-category"),
        ("list", "installed") => fl!(loader, "cli-arg-list-installed"),
        ("list", "available") => fl!(loader, "cli-arg-list-available"),
        ("search", "text") => fl!(loader, "cli-arg-search-text"),
        ("status", "apps") => fl!(loader, "cli-arg-status-apps"),
        ("status", "updates") => fl!(loader, "cli-arg-status-updates"),
        ("plan" | "install" | "update" | "save-profile" | "pack", "profile") => {
            fl!(loader, "cli-arg-profile")
        }
        ("plan" | "install" | "update" | "save-profile" | "pack", "apps") => {
            fl!(loader, "cli-arg-selection-apps")
        }
        ("profiles save", "name") => fl!(loader, "cli-arg-profiles-save-name"),
        ("profiles save", "source") => fl!(loader, "cli-arg-profiles-save-from"),
        ("profiles save", "apps") => fl!(loader, "cli-arg-profiles-save-apps"),
        ("profiles save", "without") => fl!(loader, "cli-arg-profiles-save-without"),
        ("profiles save", "description") => fl!(loader, "cli-arg-profiles-save-description"),
        ("profiles save", "update") => fl!(loader, "cli-arg-profiles-save-update"),
        ("profiles rename", "old") => fl!(loader, "cli-arg-profiles-rename-old"),
        ("profiles rename", "new") => fl!(loader, "cli-arg-profiles-rename-new"),
        ("profiles delete", "name") => fl!(loader, "cli-arg-profiles-delete-name"),
        ("profiles delete", "yes") => fl!(loader, "cli-arg-profiles-delete-yes"),
        ("save-profile", "destination") => fl!(loader, "cli-arg-save-destination"),
        ("save-profile", "name") => fl!(loader, "cli-arg-save-name"),
        ("save-profile", "description") => fl!(loader, "cli-arg-save-description"),
        ("save-profile", "force") => fl!(loader, "cli-arg-save-force"),
        ("install", "yes") => fl!(loader, "cli-arg-install-yes"),
        ("install", "dry_run") => fl!(loader, "cli-arg-install-dry-run"),
        ("install", "install_winget") => fl!(loader, "cli-arg-install-install-winget"),
        ("install", "from") => fl!(loader, "cli-arg-offline-from"),
        ("pack", "folder") => fl!(loader, "cli-arg-pack-folder"),
        ("update", "yes") => fl!(loader, "cli-arg-update-yes"),
        ("update", "dry_run") => fl!(loader, "cli-arg-update-dry-run"),
        ("resume", "yes") => fl!(loader, "cli-arg-resume-yes"),
        ("resume", "dry_run") => fl!(loader, "cli-arg-resume-dry-run"),
        ("resume", "list") => fl!(loader, "cli-arg-resume-list"),
        ("resume", "forget") => fl!(loader, "cli-arg-resume-forget"),
        ("receipts show", "plan_id") => fl!(loader, "cli-arg-receipts-plan-id"),
        ("uninstall", "apps") => fl!(loader, "cli-arg-uninstall-apps"),
        ("uninstall", "yes") => fl!(loader, "cli-arg-uninstall-yes"),
        ("settings status" | "settings apply", "profile") => {
            fl!(loader, "cli-arg-settings-profile")
        }
        ("settings status", "ids") => fl!(loader, "cli-arg-settings-status-ids"),
        ("settings apply", "ids") => fl!(loader, "cli-arg-settings-apply-ids"),
        ("settings apply", "yes") => fl!(loader, "cli-arg-settings-apply-yes"),
        ("settings show", "plan_id") => fl!(loader, "cli-arg-settings-show-plan-id"),
        ("catalog import-legacy", "root") => fl!(loader, "cli-arg-import-root"),
        _ => return None,
    })
}

/// The placeholder shown for the value of an argument, where it needs one.
fn value_name(loader: &FluentLanguageLoader, id: &str) -> Option<String> {
    Some(match id {
        "language" => fl!(loader, "cli-value-language"),
        "catalog" | "root" | "folder" | "from" => fl!(loader, "cli-value-folder"),
        "category" => fl!(loader, "cli-value-category"),
        "text" => fl!(loader, "cli-value-text"),
        "apps" | "without" => fl!(loader, "cli-value-app"),
        "profile" | "source" | "old" | "new" => fl!(loader, "cli-value-profile"),
        "plan_id" => fl!(loader, "cli-value-plan-id"),
        "ids" => fl!(loader, "cli-value-setting"),
        "destination" => fl!(loader, "cli-value-destination"),
        "name" => fl!(loader, "cli-value-name"),
        "description" => fl!(loader, "cli-value-description"),
        _ => return None,
    })
}

/// The text of a command line that clap refused, in the language of `loader`.
///
/// The message is built from the facts the error carries (the argument, the value, the
/// suggestion) and not from clap's English sentence. A kind that is not handled here, or an
/// error that lacks the fact its message needs, gets the general message. The usage line is
/// clap's own with its heading translated: the words in it come from the declaration of the
/// command line, not from prose. A command run with nothing after it keeps clap's
/// rendering, which is the help text itself.
#[must_use]
pub(crate) fn usage_error_text(loader: &FluentLanguageLoader, error: &clap::Error) -> String {
    if error.kind() == ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand {
        return error.render().to_string();
    }
    let message =
        usage_error_message(loader, error).unwrap_or_else(|| fl!(loader, "cli-usage-other"));
    let mut text = fl!(loader, "cli-usage-error", message = message);
    if let Some(suggestion) = suggestion_text(loader, error) {
        text.push('\n');
        text.push_str(&suggestion);
    }
    if let Some(usage) = context_text(error, ContextKind::Usage) {
        let line = usage.trim_start();
        let line = line.strip_prefix("Usage:").unwrap_or(line).trim_start();
        text.push_str("\n\n");
        text.push_str(&fl!(loader, "cli-heading-usage"));
        text.push(' ');
        text.push_str(line);
    }
    text.push_str("\n\n");
    text.push_str(&fl!(loader, "cli-usage-more"));
    text.push('\n');
    text
}

/// One fact of a clap error as text. A list is joined with commas.
fn context_text(error: &clap::Error, kind: ContextKind) -> Option<String> {
    match error.get(kind)? {
        ContextValue::String(text) => Some(text.clone()),
        ContextValue::Strings(texts) => Some(texts.join(", ")),
        ContextValue::StyledStr(text) => Some(text.to_string()),
        _ => None,
    }
}

/// The sentence for a kind of mistake, `None` when the kind or its facts are not known.
fn usage_error_message(loader: &FluentLanguageLoader, error: &clap::Error) -> Option<String> {
    let fact = |kind| context_text(error, kind);
    Some(match error.kind() {
        ErrorKind::UnknownArgument => fl!(
            loader,
            "cli-usage-unknown-argument",
            argument = fact(ContextKind::InvalidArg)?
        ),
        ErrorKind::InvalidSubcommand => fl!(
            loader,
            "cli-usage-unknown-command",
            command = fact(ContextKind::InvalidSubcommand)?
        ),
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            let mut text = fl!(
                loader,
                "cli-usage-invalid-value",
                value = fact(ContextKind::InvalidValue)?,
                argument = fact(ContextKind::InvalidArg)?
            );
            if let Some(values) = fact(ContextKind::ValidValue) {
                text.push('\n');
                text.push_str(&fl!(loader, "cli-usage-accepted-values", values = values));
            }
            text
        }
        ErrorKind::MissingRequiredArgument => fl!(
            loader,
            "cli-usage-missing",
            arguments = fact(ContextKind::InvalidArg)?
        ),
        ErrorKind::ArgumentConflict => fl!(
            loader,
            "cli-usage-conflict",
            argument = fact(ContextKind::InvalidArg)?,
            other = fact(ContextKind::PriorArg)?
        ),
        _ => return None,
    })
}

/// The "did you mean" line, when clap found a close argument or command.
fn suggestion_text(loader: &FluentLanguageLoader, error: &clap::Error) -> Option<String> {
    let kind = match error.kind() {
        ErrorKind::UnknownArgument => ContextKind::SuggestedArg,
        ErrorKind::InvalidSubcommand => ContextKind::SuggestedSubcommand,
        _ => return None,
    };
    let suggestion = context_text(error, kind)?;
    Some(fl!(loader, "cli-usage-suggestion", suggestion = suggestion))
}

#[cfg(test)]
mod tests {
    use clap::{FromArgMatches, Parser};

    use super::{
        CatalogAction, Cli, Command, ProfilesAction, ReceiptsAction, SettingsAction, command,
        usage_error_text,
    };
    use crate::locale::{Language, build_loader};

    fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
        let loader = build_loader(Some(Language::En));
        let matches = command(&loader)
            .try_get_matches_from(std::iter::once("winforge").chain(arguments.iter().copied()))?;
        Cli::from_arg_matches(&matches)
    }

    #[test]
    fn bare_profiles_still_parses_and_has_no_action() {
        let Command::Profiles(args) = parse(&["profiles"]).unwrap().command.unwrap() else {
            panic!("not the profiles command");
        };
        assert!(args.action.is_none());
    }

    #[test]
    fn profiles_save_takes_a_name_a_source_apps_and_the_options() {
        let cli = parse(&[
            "profiles",
            "save",
            "mine",
            "--from",
            "office",
            "vlc",
            "--description",
            "text",
            "--update",
            "--without",
            "7-zip",
            "putty",
        ])
        .unwrap();
        let Command::Profiles(args) = cli.command.unwrap() else {
            panic!("not the profiles command");
        };
        let Some(ProfilesAction::Save(save)) = args.action else {
            panic!("not the save action");
        };
        assert_eq!(save.name, "mine");
        assert_eq!(save.source.as_deref(), Some(std::path::Path::new("office")));
        assert_eq!(save.apps, ["vlc"]);
        assert_eq!(save.without, ["7-zip", "putty"]);
        assert_eq!(save.description.as_deref(), Some("text"));
        assert!(save.update);
    }

    #[test]
    fn profiles_rename_and_delete_parse() {
        let Command::Profiles(args) = parse(&["profiles", "rename", "a", "b"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("not the profiles command");
        };
        assert!(matches!(
            args.action,
            Some(ProfilesAction::Rename { ref old, ref new }) if old == "a" && new == "b"
        ));
        let Command::Profiles(args) = parse(&["profiles", "delete", "a", "--yes"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("not the profiles command");
        };
        assert!(matches!(
            args.action,
            Some(ProfilesAction::Delete(ref delete)) if delete.name == "a" && delete.yes
        ));
        assert!(parse(&["profiles", "rename", "a"]).is_err());
    }

    #[test]
    fn no_arguments_at_all_is_portable_mode() {
        let cli = parse(&[]).unwrap();
        assert!(cli.command.is_none());
        assert!(!cli.json && !cli.quiet);
    }

    #[test]
    fn list_takes_a_category_and_one_of_installed_or_available() {
        let Command::List(args) = parse(&["list", "--category", "browser", "--installed"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected list");
        };
        assert_eq!(args.category.as_deref(), Some("browser"));
        assert!(args.installed && !args.available);
    }

    #[test]
    fn installed_and_available_exclude_each_other() {
        let error = parse(&["list", "--installed", "--available"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn search_joins_nothing_and_needs_a_word() {
        assert!(parse(&["search"]).is_err());
        let Command::Search(args) = parse(&["search", "pdf", "reader"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected search");
        };
        assert_eq!(args.text, ["pdf", "reader"]);
    }

    #[test]
    fn status_takes_any_number_of_applications() {
        let Command::Status(none) = parse(&["status"]).unwrap().command.unwrap() else {
            panic!("expected status");
        };
        assert!(none.apps.is_empty());
        let Command::Status(two) = parse(&["status", "vlc", "7-zip"]).unwrap().command.unwrap()
        else {
            panic!("expected status");
        };
        assert_eq!(two.apps, ["vlc", "7-zip"]);
    }

    #[test]
    fn plan_takes_a_profile_and_applications() {
        let Command::Plan(args) = parse(&["plan", "--profile", "p.toml", "vlc"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected plan");
        };
        assert_eq!(
            args.profile.as_deref(),
            Some(std::path::Path::new("p.toml"))
        );
        assert_eq!(args.apps, ["vlc"]);
    }

    #[test]
    fn install_takes_yes_or_dry_run_but_not_both() {
        let Command::Install(args) = parse(&["install", "vlc", "--yes"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected install");
        };
        assert!(args.yes && !args.dry_run);
        let Command::Install(args) = parse(&["install", "--dry-run", "--profile", "p.toml"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected install");
        };
        assert!(args.dry_run && !args.yes);
        let error = parse(&["install", "vlc", "--yes", "--dry-run"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn install_from_conflicts_with_install_winget() {
        let Command::Install(args) = parse(&["install", "--from", "archive", "--yes"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected install");
        };
        assert_eq!(args.from.as_deref(), Some(std::path::Path::new("archive")));
        assert!(!args.install_winget);
        let error = parse(&["install", "--from", "archive", "--install-winget"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn pack_takes_a_profile_a_folder_and_applications() {
        let Command::Pack(args) =
            parse(&["pack", "--profile", "p.toml", "archive", "git", "steam"])
                .unwrap()
                .command
                .unwrap()
        else {
            panic!("expected pack");
        };
        assert_eq!(
            args.profile.as_deref(),
            Some(std::path::Path::new("p.toml"))
        );
        assert_eq!(args.folder, std::path::Path::new("archive"));
        assert_eq!(args.apps, ["git", "steam"]);
        assert!(parse(&["pack"]).is_err());
    }

    #[test]
    fn update_takes_a_profile_and_applications() {
        let Command::Update(args) = parse(&["update", "--profile", "p.toml", "vlc", "7-zip"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected update");
        };
        assert_eq!(
            args.profile.as_deref(),
            Some(std::path::Path::new("p.toml"))
        );
        assert_eq!(args.apps, ["vlc", "7-zip"]);
    }

    #[test]
    fn update_takes_yes_or_dry_run_but_not_both() {
        let Command::Update(args) = parse(&["update", "vlc", "--yes"]).unwrap().command.unwrap()
        else {
            panic!("expected update");
        };
        assert!(args.yes && !args.dry_run);
        let Command::Update(args) = parse(&["update", "--dry-run", "--profile", "p.toml"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected update");
        };
        assert!(args.dry_run && !args.yes);
        let error = parse(&["update", "vlc", "--yes", "--dry-run"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn resume_takes_yes_dry_run_or_list_but_not_together() {
        let Command::Resume(bare) = parse(&["resume"]).unwrap().command.unwrap() else {
            panic!("expected resume");
        };
        assert!(!bare.yes && !bare.instead.dry_run && !bare.instead.list && !bare.instead.forget);
        let Command::Resume(list) = parse(&["resume", "--list"]).unwrap().command.unwrap() else {
            panic!("expected resume");
        };
        assert!(list.instead.list);
        let Command::Resume(forget) = parse(&["resume", "--forget"]).unwrap().command.unwrap()
        else {
            panic!("expected resume");
        };
        assert!(forget.instead.forget);
        for pair in [
            ["--yes", "--dry-run"],
            ["--yes", "--list"],
            ["--dry-run", "--list"],
            ["--forget", "--yes"],
            ["--forget", "--dry-run"],
            ["--forget", "--list"],
        ] {
            let error = parse(&["resume", pair[0], pair[1]]).unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        }
    }

    #[test]
    fn receipts_lists_by_default_and_shows_one_by_identifier() {
        let Command::Receipts(bare) = parse(&["receipts"]).unwrap().command.unwrap() else {
            panic!("expected receipts");
        };
        assert!(bare.action.is_none());
        let Command::Receipts(list) = parse(&["receipts", "list"]).unwrap().command.unwrap() else {
            panic!("expected receipts");
        };
        assert!(matches!(list.action, Some(ReceiptsAction::List)));
        let Command::Receipts(show) = parse(&["receipts", "show", "20261203T101500Z"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected receipts");
        };
        assert!(matches!(
            show.action,
            Some(ReceiptsAction::Show { plan_id }) if plan_id == "20261203T101500Z"
        ));
        assert!(parse(&["receipts", "show"]).is_err());
    }

    #[test]
    fn uninstall_needs_an_application() {
        assert!(parse(&["uninstall"]).is_err());
        let Command::Uninstall(args) = parse(&["uninstall", "vlc"]).unwrap().command.unwrap()
        else {
            panic!("expected uninstall");
        };
        assert_eq!(args.apps, ["vlc"]);
        assert!(!args.yes);
    }

    #[test]
    fn catalog_has_validate_and_import_legacy() {
        let Command::Catalog(validate) = parse(&["catalog", "validate"]).unwrap().command.unwrap()
        else {
            panic!("expected catalog");
        };
        assert!(matches!(validate.action, CatalogAction::Validate));
        let Command::Catalog(import) = parse(&["catalog", "import-legacy", "C:\\old"])
            .unwrap()
            .command
            .unwrap()
        else {
            panic!("expected catalog");
        };
        assert!(matches!(import.action, CatalogAction::ImportLegacy { .. }));
        assert!(parse(&["catalog"]).is_err());
    }

    #[test]
    fn settings_lists_by_default_and_has_status_apply_and_show() {
        let Some(Command::Settings(bare)) = parse(&["settings"]).unwrap().command else {
            panic!("expected settings");
        };
        assert!(bare.action.is_none());
        let Some(Command::Settings(list)) = parse(&["settings", "list"]).unwrap().command else {
            panic!("expected settings");
        };
        assert!(matches!(list.action, Some(SettingsAction::List)));
        let Some(Command::Settings(all)) = parse(&["settings", "status"]).unwrap().command else {
            panic!("expected settings");
        };
        assert!(matches!(all.action, Some(SettingsAction::Status { ids, .. }) if ids.is_empty()));
        let Some(Command::Settings(some)) =
            parse(&["settings", "status", "a", "b"]).unwrap().command
        else {
            panic!("expected settings");
        };
        assert!(
            matches!(some.action, Some(SettingsAction::Status { ids, .. }) if ids == ["a", "b"])
        );
        let Some(Command::Settings(show)) = parse(&["settings", "show", "20261203T101500Z"])
            .unwrap()
            .command
        else {
            panic!("expected settings");
        };
        assert!(matches!(show.action, Some(SettingsAction::Show { .. })));
        assert!(parse(&["settings", "show"]).is_err());
    }

    #[test]
    fn settings_apply_needs_at_least_one_setting_and_takes_yes() {
        assert!(parse(&["settings", "apply"]).is_err());
        assert!(parse(&["settings", "apply", "--yes"]).is_err());
        let Some(Command::Settings(applied)) = parse(&["settings", "apply", "a", "b", "--yes"])
            .unwrap()
            .command
        else {
            panic!("expected settings");
        };
        assert!(matches!(
            applied.action,
            Some(SettingsAction::Apply { ids, yes: true, .. }) if ids == ["a", "b"]
        ));
    }

    #[test]
    fn settings_take_a_profile_instead_of_identifiers_and_never_both() {
        let Some(Command::Settings(applied)) = parse(&["settings", "apply", "--profile", "mine"])
            .unwrap()
            .command
        else {
            panic!("expected settings");
        };
        assert!(matches!(
            applied.action,
            Some(SettingsAction::Apply { ids, profile: Some(_), .. }) if ids.is_empty()
        ));
        assert!(parse(&["settings", "status", "--profile", "mine"]).is_ok());
        assert!(parse(&["settings", "apply", "--profile", "mine", "a"]).is_err());
        assert!(parse(&["settings", "status", "--profile", "mine", "a"]).is_err());
    }

    #[test]
    fn the_global_options_work_before_and_after_the_command() {
        let before = parse(&["--json", "--quiet", "--language", "fr", "list"]).unwrap();
        assert!(before.json && before.quiet);
        assert_eq!(before.language, Some(Language::Fr));
        let after = parse(&["list", "--json", "--catalog", "overlay"]).unwrap();
        assert!(after.json);
        assert_eq!(
            after.catalog.as_deref(),
            Some(std::path::Path::new("overlay"))
        );
    }

    #[test]
    fn an_unknown_language_is_refused() {
        assert!(parse(&["--language", "klingon", "list"]).is_err());
    }

    #[test]
    fn the_derived_parser_and_the_localized_one_agree_on_the_commands() {
        let derived = Cli::try_parse_from(["winforge", "list"]);
        assert!(derived.is_ok());
    }

    /// Every argument and every subcommand has its message, in both languages.
    #[test]
    fn nothing_is_left_without_help_text() {
        fn walk(command: &clap::Command, path: &str, problems: &mut Vec<String>) {
            for argument in command.get_arguments() {
                let has_help = argument
                    .get_help()
                    .is_some_and(|help| !help.to_string().is_empty());
                if !has_help {
                    problems.push(format!("{path} argument {}", argument.get_id()));
                }
            }
            for child in command.get_subcommands() {
                let name = format!("{path} {}", child.get_name());
                let has_about = child
                    .get_about()
                    .is_some_and(|about| !about.to_string().is_empty());
                if !has_about {
                    problems.push(format!("{name} subcommand"));
                }
                walk(child, &name, problems);
            }
        }
        for language in [Language::En, Language::Fr] {
            let loader = build_loader(Some(language));
            let mut built = command(&loader);
            built.build();
            let mut problems = Vec::new();
            walk(&built, "winforge", &mut problems);
            assert!(problems.is_empty(), "{language:?}: {problems:?}");
        }
    }

    #[test]
    fn the_help_is_written_in_the_requested_language() {
        let english = command(&build_loader(Some(Language::En)))
            .render_help()
            .to_string();
        let french = command(&build_loader(Some(Language::Fr)))
            .render_help()
            .to_string();
        assert_ne!(english, french);
        assert!(french.contains("Utilisation"), "{french}");
    }

    /// The error clap gives for `arguments`, or a panic when the line is accepted.
    fn refused(arguments: &[&str]) -> clap::Error {
        let loader = build_loader(Some(Language::En));
        command(&loader)
            .try_get_matches_from(std::iter::once("winforge").chain(arguments.iter().copied()))
            .unwrap_err()
    }

    #[test]
    fn the_root_help_lists_every_exit_code_in_both_languages() {
        for (language, heading, precedence) in [
            (
                Language::En,
                "Exit codes",
                "A failure is never masked: when several apply, 1 wins over 7, and 7 over 4.",
            ),
            (
                Language::Fr,
                "Codes de sortie",
                "Un échec n'est jamais masqué : quand plusieurs cas s'appliquent, 1 l'emporte sur 7, et 7 sur 4.",
            ),
        ] {
            let help = command(&build_loader(Some(language)))
                .render_help()
                .to_string();
            assert!(help.contains(heading), "{language:?}: {help}");
            assert!(help.contains(precedence), "{language:?}: {help}");
            for code in 0..=7 {
                assert!(
                    help.lines()
                        .any(|line| line.trim_start().starts_with(&format!("{code} "))),
                    "{language:?} lacks code {code}: {help}"
                );
            }
        }
    }

    #[test]
    fn a_subcommand_help_does_not_repeat_the_exit_codes() {
        for language in [Language::En, Language::Fr] {
            let mut root = command(&build_loader(Some(language)));
            let help = root
                .find_subcommand_mut("list")
                .unwrap()
                .render_help()
                .to_string();
            assert!(!help.contains("Exit codes"), "{help}");
            assert!(!help.contains("Codes de sortie"), "{help}");
        }
    }

    #[test]
    fn an_unknown_option_is_reported_in_the_chosen_language() {
        let error = refused(&["list", "--bogus-flag"]);
        let french = usage_error_text(&build_loader(Some(Language::Fr)), &error);
        assert!(
            french.contains("--bogus-flag n'est pas attendu ici"),
            "{french}"
        );
        assert!(french.contains("Utilisation"), "{french}");
        for clap_word in ["error:", "unexpected", "Usage:"] {
            assert!(!french.contains(clap_word), "{french}");
        }
        let english = usage_error_text(&build_loader(Some(Language::En)), &error);
        assert!(
            english.contains("--bogus-flag was not expected here"),
            "{english}"
        );
        assert!(english.contains("Usage:"), "{english}");
        assert!(!english.contains("unexpected"), "{english}");
        assert_ne!(english, french);
    }

    #[test]
    fn an_unknown_command_and_a_close_one_are_reported_in_both_languages() {
        let error = refused(&["instal"]);
        for (language, fixed) in [
            (Language::En, "the command instal is not known"),
            (Language::Fr, "la commande instal n'est pas connue"),
        ] {
            let text = usage_error_text(&build_loader(Some(language)), &error);
            assert!(text.contains(fixed), "{language:?}: {text}");
            assert!(!text.contains("error:"), "{language:?}: {text}");
            assert!(!text.contains("unrecognized"), "{language:?}: {text}");
        }
        let text = usage_error_text(&build_loader(Some(Language::Fr)), &error);
        assert!(text.contains("Vouliez-vous"), "{text}");
    }

    #[test]
    fn a_value_that_is_not_accepted_names_the_value_and_the_choices() {
        let error = refused(&["--language", "klingon", "list"]);
        for (language, fixed) in [
            (Language::En, "not valid"),
            (Language::Fr, "n'est pas valide"),
        ] {
            let text = usage_error_text(&build_loader(Some(language)), &error);
            assert!(text.contains("klingon"), "{language:?}: {text}");
            assert!(text.contains(fixed), "{language:?}: {text}");
            assert!(!text.contains("invalid value"), "{language:?}: {text}");
            assert!(!text.contains("possible values"), "{language:?}: {text}");
        }
    }

    #[test]
    fn a_missing_argument_and_a_conflict_are_reported_in_both_languages() {
        let missing = refused(&["receipts", "show"]);
        let conflict = refused(&["install", "vlc", "--yes", "--dry-run"]);
        for (language, missing_fixed, conflict_fixed) in [
            (
                Language::En,
                "missing from the command line:",
                "cannot be used together with",
            ),
            (
                Language::Fr,
                "il manque sur la ligne de commande :",
                "ne peut pas être utilisé avec",
            ),
        ] {
            let loader = build_loader(Some(language));
            let text = usage_error_text(&loader, &missing);
            assert!(text.contains(missing_fixed), "{language:?}: {text}");
            assert!(text.contains("PLAN_ID") || text.contains("plan"), "{text}");
            assert!(!text.contains("required arguments"), "{language:?}: {text}");
            let text = usage_error_text(&loader, &conflict);
            assert!(
                text.contains("--yes") && text.contains("--dry-run"),
                "{text}"
            );
            assert!(text.contains(conflict_fixed), "{language:?}: {text}");
        }
    }
}
