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

//! Building a plan, downloading what it needs, installing it, and recording how to take it
//! off again.
//!
//! A run goes through the same stages whoever drives it:
//!
//! 1. [`planner::build_plan`] turns a selection into a [`winforge_core::plan::Plan`],
//!    with everything it will not do and the reason.
//! 2. [`download::download_plan`] fetches the direct installers concurrently, behind a
//!    host allowlist, a content check and an optional SHA256.
//! 3. [`executor::Executor::run`] installs one operation at a time through a
//!    [`drivers::DriverSet`], decides each outcome by re-evaluating detection, and writes
//!    a receipt.
//! 4. [`receipts::remove_entry`] takes an application off again, but only by a method
//!    that can run without a window and that [`removal::assess_removal`] still allows
//!    against what Windows lists now. [`receipts::remove_approved`] does the same once a
//!    person was shown the answer, which is what another product of the same family needs.
//!
//! There is no async runtime. This crate runs no PowerShell, with one narrow exception:
//! [`deploy`] runs it to deploy an MSIX package while bootstrapping winget, authorised in
//! `docs/decisions.md` (entry of 2026-12-04). Detection, reading anything and installing an
//! application the catalog names stay without it. Downloads are `std::thread` workers over
//! a blocking HTTP client, and installers are started with [`std::process::Command`].

pub mod approval;
pub mod archive;
pub mod bootstrap;
pub mod cleanup;
pub mod deploy;
pub mod diagnostics;
pub mod download;
pub mod drivers;
pub mod elevation;
pub mod error;
pub mod executor;
pub mod planner;
pub mod preferences;
pub mod profile_store;
pub mod receipts;
pub mod removal;
pub mod run_lock;
pub mod runner;
pub mod settings;
pub mod stop;
pub mod tools;
pub mod updates;
pub mod verify;

mod durable;

pub use approval::plan_digest;
pub use archive::{
    ArchiveError, Manifest, ManifestEntry, PackContents, PackPlan, Refusal, RefusalReason,
    archive_plan_options, open_archive, pack, plan_pack, plan_refusals, read_manifest,
};
pub use bootstrap::{
    ArtifactFetcher, BOOTSTRAP_HOSTS, BootstrapArtifact, BootstrapCause, BootstrapFailure,
    BootstrapFiles, HttpFetcher, bootstrap_options, download_bootstrap,
};
pub use cleanup::discard_plan_downloads;
pub use deploy::{
    CheckCause, DeployCause, DeployFailure, ProcessRunner, SystemRunner, deploy_bootstrap,
    verify_winget_answers,
};
pub use download::{
    DownloadEvent, DownloadOptions, DownloadSet, DownloadedArtifact, download_artifact,
    download_jobs, download_plan,
};
pub use drivers::{
    ArtifactDriver, ChocolateyDriver, DriverReport, DriverSet, InstallDriver, InstallRequest,
    UninstallRequest, WingetDriver,
};
pub use elevation::{current_account, is_elevated};
pub use error::{
    ArtifactChange, EngineCause, EngineError, IoAction, RedirectOrigin, RequiredTool, Result,
    UrlRefusal,
};
pub use executor::{Executor, ExecutorOptions, ProgressEvent, RunReport};
pub use planner::{PlanOptions, build_plan, plan_kind};
pub use preferences::{SavePreferenceCause, SavePreferenceError, save_preference};
pub use receipts::{
    RemovalOutcome, ResumeScan, UnreadableResume, catalog_in_saved_order, find_resume,
    mark_removed, mark_resume_taken_up, remove_approved, remove_entry, resume_plan, scan_resumes,
};
pub use removal::{RemovalAssessment, RemovalRun, assess_removal};
pub use run_lock::{RUN_LOCK_FILE, RunLock, RunLockError, acquire_run_lock};
pub use settings::{
    RegistryAccess, SettingsError, SystemRegistry, apply_settings, read_settings_record,
    settings_record_path,
};
pub use stop::{RunsToTheEnd, StopSignal};
pub use tools::{MissingTool, SystemTools, ToolProbe, missing_tools, tool_name};
pub use updates::{
    NoUpdateSource, Offer, Offers, UpdateCheckError, UpdateOutcome, UpdateSource,
    WingetUpdateSource, outcome_for, parse_offers, winget_identifier,
};
pub use verify::InstallerRefusal;
