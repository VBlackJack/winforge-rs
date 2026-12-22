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

//! `pack` and `install --from`: the offline archive.
//!
//! `pack` fetches the installers of a selection once, into a folder, and refuses the whole
//! archive when one of them cannot be served from it. `install --from` is the other half: it
//! plans from vendor installers only, checks every file of the archive before the first one
//! runs, and hands the executor the files it checked. Nothing in either reaches a package
//! manager, so nothing in either probes for one.
//!
//! Under `--json`, `pack` prints the envelope every command prints, with the manifest it wrote
//! under `manifest`; the manifest keeps its own format number, which is the one of the file in
//! the archive. `install --from` prints what `install` prints.

use std::collections::BTreeMap;
use std::path::Path;

use i18n_embed_fl::fl;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::profile_to_toml;
use winforge_core::detection::Inventory;
use winforge_core::ids::{AppId, ProfileName};
use winforge_core::plan::{Plan, ResumeState};
use winforge_engine::archive::PROFILE_FILE_NAME;
use winforge_engine::{
    DownloadOptions, DownloadSet, Manifest, PackContents, RunReport, archive_plan_options,
    build_plan, discard_plan_downloads, open_archive, plan_pack, read_manifest,
};

use crate::cli::{InstallArgs, PackArgs};
use crate::error::CliError;
use crate::exit::Exit;
use crate::install::{
    ASSUMED_ENVIRONMENT, Artifacts, BootstrapOffer, DownloadReporter, Selection, Started,
};
use crate::render::plan_report;
use crate::save::{declared_name, flat_profile, shipped_name};
use crate::session::{JsonShape, Session};

/// The name declared in the profile of an archive that was not given a shipped profile.
const ARCHIVE_PROFILE_NAME: &str = "archive";

/// The names the applications of a plan are shown under.
fn names_of(plan: &Plan) -> BTreeMap<AppId, String> {
    plan.operations
        .iter()
        .map(|operation| (operation.app_id.clone(), operation.app_name.clone()))
        .collect()
}

/// The names of the applications whose file proves only that it is unchanged since it was
/// packed, because the catalog pinned no digest for it.
fn unpinned_names(plan: &Plan, pinned: impl Fn(&AppId) -> bool) -> Vec<String> {
    plan.operations
        .iter()
        .filter(|operation| !pinned(&operation.app_id))
        .map(|operation| operation.app_name.clone())
        .collect()
}

/// The text of the `profile.toml` of the archive: the selection, flat, under the name of the
/// shipped profile it came from.
fn archive_profile(
    base: &Catalog,
    store: &winforge_engine::profile_store::ProfileStore,
    selection: &Selection,
    args: &PackArgs,
) -> Result<String, CliError> {
    let name: ProfileName = match shipped_name(base, Some(store), args.profile.as_deref())? {
        Some(name) => name,
        None => declared_name(Some(ARCHIVE_PROFILE_NAME), None)?,
    };
    let profile = flat_profile(name, String::new(), selection, base);
    profile_to_toml(&profile).map_err(CliError::ProfileSerialize)
}

/// Creates the work folder of the plan, which must not exist: a folder that is already there
/// belongs to somebody else, and this call neither writes into it nor removes it.
fn claim_work_folder(work_directory: &Path) -> Result<(), CliError> {
    let io = |source| CliError::Io {
        path: work_directory.to_path_buf(),
        source,
    };
    if let Some(root) = work_directory.parent() {
        std::fs::create_dir_all(root).map_err(io)?;
    }
    match std::fs::create_dir(work_directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(CliError::RunInProgress)
        }
        Err(error) => Err(io(error)),
    }
}

/// Removes the verified copy this call made. A failure is a warning, never a failure of the run.
fn discard_own_copy(plan: &Plan) {
    if let Err(error) = discard_plan_downloads(&DownloadOptions::default().work_root, &plan.id) {
        log::warn!(
            "cannot discard the verified copy of plan {}: {error}",
            plan.id
        );
    }
}

impl<I: Inventory> Session<'_, I> {
    pub(crate) fn pack(&mut self, args: &PackArgs) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let selection = self.select(&loaded.catalog, args.profile.as_deref(), &args.apps)?;
        let to_pack = plan_pack(&selection.catalog, &selection.ids, ASSUMED_ENVIRONMENT)?;
        let profile = archive_profile(&loaded.catalog, &self.store(), &selection, args)?;

        let mut options = DownloadOptions::default();
        options
            .allowed_hosts
            .extend(loaded.extra_hosts.iter().map(|host| host.name.clone()));
        let executable = std::env::current_exe().map_err(CliError::CurrentExecutable)?;
        let contents = PackContents {
            profile: &profile,
            executable: Some(executable.as_path()),
        };
        let names = names_of(to_pack.plan());
        let manifest = {
            let reporter = DownloadReporter::new(
                &self.loader,
                &names,
                self.options.quiet,
                self.term.narration(),
            );
            winforge_engine::pack(
                &selection.catalog,
                &to_pack,
                &args.folder,
                &contents,
                &options,
                &|event| reporter.report(event),
            )?
        };
        self.report_packed(&manifest, &names, &args.folder)?;
        Ok(Exit::Success)
    }

    /// Says what was written: the manifest as JSON for a script, sentences for a person.
    fn report_packed(
        &mut self,
        manifest: &Manifest,
        names: &BTreeMap<AppId, String>,
        folder: &Path,
    ) -> Result<(), CliError> {
        if self.options.json {
            return self.json(JsonShape::Manifest, manifest);
        }
        let written = fl!(
            self.loader,
            "pack-written",
            count = manifest.entries.len(),
            path = folder.display().to_string()
        );
        self.term.say(&written)?;
        let unpinned: Vec<String> = manifest
            .entries
            .iter()
            .filter(|entry| !entry.catalog_pinned)
            .map(|entry| {
                names
                    .get(&entry.app_id)
                    .cloned()
                    .unwrap_or_else(|| entry.app_id.to_string())
            })
            .collect();
        if !unpinned.is_empty() {
            let text = fl!(
                self.loader,
                "pack-unpinned",
                count = unpinned.len(),
                apps = unpinned.join(", ")
            );
            self.term.say(&text)?;
        }
        let hint = fl!(
            self.loader,
            "pack-next-step",
            path = folder.display().to_string()
        );
        self.term.say(&hint)
    }

    /// `install --from`: the plan is built from vendor installers only, the archive is
    /// checked whole, and only then is anything asked or run.
    pub(crate) fn install_from(
        &mut self,
        args: &InstallArgs,
        folder: &Path,
    ) -> Result<Exit, CliError> {
        let loaded = self.load_catalog()?;
        let profile = args
            .profile
            .clone()
            .unwrap_or_else(|| folder.join(PROFILE_FILE_NAME));
        let selection = self.select(&loaded.catalog, Some(&profile), &args.apps)?;
        let manifest = read_manifest(folder)?;
        let plan = build_plan(
            &selection.catalog,
            &selection.ids,
            &self.services.inventory,
            ASSUMED_ENVIRONMENT,
            &archive_plan_options(),
        )?;
        let work_directory = DownloadOptions::default().plan_directory(&plan);
        claim_work_folder(&work_directory)?;
        // From here the folder is this call's own, so it is the only one this call may remove.
        let downloads = match open_archive(
            folder,
            &work_directory,
            &manifest,
            &plan,
            &selection.catalog,
        ) {
            Ok(downloads) => downloads,
            Err(error) => {
                discard_own_copy(&plan);
                return Err(error.into());
            }
        };

        // The verified copy is kept for diagnosis after a run that failed, stopped or left a
        // restart pending, and discarded for one that never started: declined, refused, dry,
        // or busy.
        let result = self.run_from(args, folder, &profile, &plan, &selection, downloads);
        let never_started = matches!(
            result,
            Ok(Started::No(_))
                | Err(CliError::RunInProgress | CliError::ResumeTakenUp | CliError::Engine(_))
        );
        if never_started {
            discard_own_copy(&plan);
        }
        result.map(Started::exit)
    }

    /// The part of `install --from` that follows the check of the archive.
    fn run_from(
        &mut self,
        args: &InstallArgs,
        folder: &Path,
        profile: &Path,
        plan: &Plan,
        selection: &Selection,
        downloads: DownloadSet,
    ) -> Result<Started, CliError> {
        self.say_profile_settings(selection, Some(profile))?;
        let report = plan_report(&self.loader, plan, &selection.catalog);
        if args.dry_run {
            if self.options.json {
                self.json(JsonShape::Plan, plan)?;
            } else {
                self.term.data(&report)?;
            }
            return Ok(Started::No(Exit::Success));
        }
        self.term.say(&report)?;
        self.term.say("")?;
        if plan.is_empty() {
            let text = fl!(self.loader, "install-nothing-to-do");
            self.term.say(&text)?;
            if self.options.json {
                self.json(JsonShape::Plan, plan)?;
            }
            return Ok(Started::No(Exit::Success));
        }
        self.say_checked(plan, &downloads, folder)?;

        let started = self.confirm_and_run_with(
            plan,
            &selection.catalog,
            Artifacts::Archive { downloads, folder },
            args.yes,
            BootstrapOffer::NotOffered,
        )?;
        Ok(started)
    }

    /// Says that every file was checked, and which of them proves no more than that it is
    /// unchanged since it was packed.
    fn say_checked(
        &mut self,
        plan: &Plan,
        downloads: &DownloadSet,
        folder: &Path,
    ) -> Result<(), CliError> {
        let checked = fl!(
            self.loader,
            "archive-checked",
            count = plan.operations.len(),
            path = folder.display().to_string()
        );
        self.term.say(&checked)?;
        let unpinned = unpinned_names(
            plan,
            |id| matches!(downloads.get(id), Some(Ok(artifact)) if artifact.digest_verified),
        );
        if !unpinned.is_empty() {
            let text = fl!(
                self.loader,
                "archive-unpinned",
                count = unpinned.len(),
                apps = unpinned.join(", ")
            );
            self.term.say(&text)?;
        }
        self.term.say("")
    }

    /// After a run from an archive that left work behind: how to carry on with no network.
    /// `winforge resume` plans again from the network, which is not what this run was.
    pub(crate) fn say_offline_resume(
        &mut self,
        report: &RunReport,
        folder: &Path,
    ) -> Result<(), CliError> {
        if report.resume.as_ref().is_some_and(ResumeState::has_work) {
            let text = fl!(
                self.loader,
                "archive-offline-resume",
                path = folder.display().to_string()
            );
            self.term.say(&text)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::claim_work_folder;
    use crate::error::CliError;

    #[test]
    fn a_new_work_folder_is_created() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("work").join("20261209T101010123Z");
        claim_work_folder(&folder).unwrap();
        assert!(folder.is_dir());
    }

    #[test]
    fn a_work_folder_that_exists_is_refused_and_left_untouched() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("20261209T101010123Z");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("theirs.exe"), b"MZ").unwrap();

        let refused = claim_work_folder(&folder);

        assert!(matches!(refused, Err(CliError::RunInProgress)));
        assert_eq!(fs::read(folder.join("theirs.exe")).unwrap(), b"MZ");
    }
}
