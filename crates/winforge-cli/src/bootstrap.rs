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

//! What `install --install-winget` needs from the computer: downloading the artifacts that
//! bootstrap winget, deploying them, and asking winget whether it answers.
//!
//! This is a seam for the same reason [`winforge_engine::ToolProbe`] is one: a test that
//! reaches the real implementation would download 328 MB and deploy a package. The real
//! implementation only forwards to the engine; the decisions are in `install.rs`.

use std::path::{Path, PathBuf};

use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed_fl::fl;
use winforge_engine::{
    ArtifactFetcher, BootstrapArtifact, BootstrapCause, BootstrapFailure, BootstrapFiles,
    CheckCause, DeployCause, DeployFailure, DownloadOptions, HttpFetcher, ProcessRunner,
    SystemRunner, current_account, deploy_bootstrap, download_bootstrap, verify_winget_answers,
};

/// The name of the tool the bootstrap provides, as [`winforge_engine::tool_name`] spells it.
pub(crate) const BOOTSTRAPPED_TOOL: &str = "winget";

/// The flag that asks for the bootstrap, as a person types it. It is carried into messages as
/// an argument so that the wording never repeats it.
pub(crate) const INSTALL_WINGET_FLAG: &str = "--install-winget";

/// About how many megabytes the three artifacts weigh together, as measured on 2026-12-04.
/// No length is known before the transfers start, and the engine's size floors are truncation
/// checks, not sizes, so the question quotes this figure and says "about".
pub(crate) const EXPECTED_DOWNLOAD_MEGABYTES: u64 = 328;

/// Everything the bootstrap does to the computer.
pub trait WingetBootstrap {
    /// The folder the working folder of a run is created in. By default the download stage's
    /// own work root, like the plan folders; a test supplies a folder of its own so that
    /// parallel runs never share one.
    fn work_root(&self) -> PathBuf {
        DownloadOptions::default().work_root
    }

    /// The account the package will be registered for: the user of the process token, without
    /// a domain. `None` when the system does not say.
    fn account(&self) -> Option<String>;

    /// Downloads the three artifacts into `directory`.
    ///
    /// # Errors
    ///
    /// The artifact that failed and how.
    fn download(
        &self,
        directory: &Path,
        on_progress: &mut dyn FnMut(BootstrapArtifact, u64, Option<u64>),
    ) -> Result<BootstrapFiles, BootstrapFailure>;

    /// Deploys the artifacts, stopping at the first failure.
    ///
    /// # Errors
    ///
    /// The step that failed and how.
    fn deploy(&self, files: &BootstrapFiles, log_directory: &Path) -> Result<(), DeployFailure>;

    /// Asks winget for `identifier`, to prove it answers.
    ///
    /// # Errors
    ///
    /// How winget failed to answer.
    fn verify(&self, identifier: &str, log_directory: &Path) -> Result<(), CheckCause>;
}

/// The real bootstrap: the network, `PowerShell` and winget itself.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemBootstrap;

impl WingetBootstrap for SystemBootstrap {
    fn account(&self) -> Option<String> {
        // Asked of the process token, not of the environment: the package is registered for the
        // token's user, and an elevation through another account's credentials is exactly where
        // the environment variables disagree with it.
        current_account().filter(|name| !name.is_empty())
    }

    fn download(
        &self,
        directory: &Path,
        on_progress: &mut dyn FnMut(BootstrapArtifact, u64, Option<u64>),
    ) -> Result<BootstrapFiles, BootstrapFailure> {
        let fetcher: &dyn ArtifactFetcher = &HttpFetcher;
        download_bootstrap(fetcher, directory, on_progress)
    }

    fn deploy(&self, files: &BootstrapFiles, log_directory: &Path) -> Result<(), DeployFailure> {
        let runner: &dyn ProcessRunner = &SystemRunner;
        deploy_bootstrap(runner, files, log_directory)
    }

    fn verify(&self, identifier: &str, log_directory: &Path) -> Result<(), CheckCause> {
        let runner: &dyn ProcessRunner = &SystemRunner;
        verify_winget_answers(runner, identifier, log_directory)
    }
}

/// The cause of a failed download, in the words of the current language.
fn download_cause_text(loader: &FluentLanguageLoader, cause: &BootstrapCause) -> String {
    match cause {
        BootstrapCause::TooSmall { bytes, .. } => {
            fl!(
                loader,
                "bootstrap-cause-too-small",
                bytes = bytes.to_string()
            )
        }
        BootstrapCause::RefusedHost { host } => {
            fl!(loader, "bootstrap-cause-refused-host", host = host.clone())
        }
        BootstrapCause::NotHttps => fl!(loader, "bootstrap-cause-not-https"),
        BootstrapCause::HttpStatus { status } => {
            fl!(loader, "bootstrap-cause-http", status = i64::from(*status))
        }
        BootstrapCause::TooManyRedirects { .. } => fl!(loader, "bootstrap-cause-redirects"),
        BootstrapCause::Network { .. } => fl!(loader, "bootstrap-cause-network"),
        BootstrapCause::Io { .. } => fl!(loader, "bootstrap-cause-io"),
        BootstrapCause::WrongContent => fl!(loader, "bootstrap-cause-wrong-content"),
        BootstrapCause::TooLarge { .. } => fl!(loader, "bootstrap-cause-too-large"),
        BootstrapCause::Other { .. } => fl!(loader, "bootstrap-cause-other"),
    }
}

/// An HRESULT as a person reads it: eight hexadecimal digits.
fn hresult_text(hresult: i32) -> String {
    format!("0x{:08X}", u32::from_ne_bytes(hresult.to_ne_bytes()))
}

/// The cause of a failed deployment step, in the words of the current language.
fn deploy_cause_text(loader: &FluentLanguageLoader, cause: &DeployCause) -> String {
    match cause {
        DeployCause::ExitCode { code } => {
            fl!(loader, "bootstrap-cause-exit", code = i64::from(*code))
        }
        DeployCause::Hresult { hresult } => {
            fl!(
                loader,
                "bootstrap-cause-hresult",
                code = hresult_text(*hresult)
            )
        }
        DeployCause::TimedOut { seconds } => {
            fl!(
                loader,
                "bootstrap-cause-timeout",
                seconds = seconds.to_string()
            )
        }
        DeployCause::CannotStart { .. } => fl!(loader, "bootstrap-cause-cannot-start"),
        DeployCause::SystemRootUnknown => fl!(loader, "bootstrap-cause-system-root"),
        DeployCause::FileChanged => fl!(loader, "bootstrap-cause-changed"),
    }
}

/// The cause of a failed final check, in the words of the current language.
fn check_cause_text(loader: &FluentLanguageLoader, cause: &CheckCause) -> String {
    match cause {
        CheckCause::CannotStart { .. } => fl!(loader, "bootstrap-cause-cannot-start"),
        CheckCause::ExitCode { code } => {
            fl!(loader, "bootstrap-cause-exit", code = i64::from(*code))
        }
        CheckCause::TimedOut { seconds } => {
            fl!(
                loader,
                "bootstrap-cause-timeout",
                seconds = seconds.to_string()
            )
        }
    }
}

/// What to say when a download failed: which file, and why.
pub(crate) fn download_failure_text(
    loader: &FluentLanguageLoader,
    failure: &BootstrapFailure,
) -> String {
    fl!(
        loader,
        "bootstrap-failed-download",
        tool = BOOTSTRAPPED_TOOL,
        file = failure.artifact.file_name(),
        cause = download_cause_text(loader, &failure.cause)
    )
}

/// What to say when a deployment step failed: which file, and why.
pub(crate) fn deploy_failure_text(
    loader: &FluentLanguageLoader,
    failure: &DeployFailure,
) -> String {
    fl!(
        loader,
        "bootstrap-failed-deploy",
        tool = BOOTSTRAPPED_TOOL,
        file = failure.step.file_name(),
        cause = deploy_cause_text(loader, &failure.cause)
    )
}

/// What to say when everything was deployed and winget still does not answer.
pub(crate) fn check_failure_text(loader: &FluentLanguageLoader, cause: &CheckCause) -> String {
    fl!(
        loader,
        "bootstrap-failed-check",
        tool = BOOTSTRAPPED_TOOL,
        cause = check_cause_text(loader, cause)
    )
}

#[cfg(test)]
mod tests {
    use winforge_engine::{BootstrapArtifact, BootstrapFailure};

    use super::*;
    use crate::locale::{Language, build_loader};

    /// Every cause variant of the three cause enums, once, in both languages: each renders to
    /// something, with every argument resolved. An argument a message does not receive, or one
    /// it does not declare, shows up as a brace in the text.
    #[test]
    fn every_cause_renders_with_all_its_arguments_resolved() {
        let downloads = [
            BootstrapCause::TooSmall {
                bytes: 12,
                floor: 100,
            },
            BootstrapCause::RefusedHost {
                host: "example.test".to_owned(),
            },
            BootstrapCause::NotHttps,
            BootstrapCause::HttpStatus { status: 404 },
            BootstrapCause::TooManyRedirects { limit: 5 },
            BootstrapCause::Network {
                detail: "detail".to_owned(),
            },
            BootstrapCause::Io {
                detail: "detail".to_owned(),
            },
            BootstrapCause::WrongContent,
            BootstrapCause::TooLarge { limit: 1 },
            BootstrapCause::Other {
                detail: "detail".to_owned(),
            },
        ];
        let deployments = [
            DeployCause::ExitCode { code: 3 },
            DeployCause::Hresult {
                hresult: -2_147_009_255,
            },
            DeployCause::TimedOut { seconds: 60 },
            DeployCause::CannotStart {
                detail: "detail".to_owned(),
            },
            DeployCause::SystemRootUnknown,
            DeployCause::FileChanged,
        ];
        let checks = [
            CheckCause::CannotStart {
                detail: "detail".to_owned(),
            },
            CheckCause::ExitCode { code: 7 },
            CheckCause::TimedOut { seconds: 60 },
        ];

        for language in [Language::En, Language::Fr] {
            let loader = build_loader(Some(language));
            let mut texts: Vec<String> = Vec::new();
            texts.extend(
                downloads
                    .iter()
                    .map(|cause| download_cause_text(&loader, cause)),
            );
            texts.extend(
                deployments
                    .iter()
                    .map(|cause| deploy_cause_text(&loader, cause)),
            );
            texts.extend(checks.iter().map(|cause| check_cause_text(&loader, cause)));
            assert_eq!(texts.len(), 19);
            for text in texts {
                assert!(!text.is_empty());
                assert!(!text.contains('{'), "unresolved argument: {text}");
                assert!(!text.starts_with("No localization"), "missing key: {text}");
            }
        }
    }

    #[test]
    fn a_failure_text_names_the_tool_it_was_given() {
        let loader = build_loader(Some(Language::En));
        let failure = BootstrapFailure {
            artifact: BootstrapArtifact::Index,
            cause: BootstrapCause::NotHttps,
        };
        let text = download_failure_text(&loader, &failure);
        assert!(text.starts_with(BOOTSTRAPPED_TOOL), "{text}");
        assert!(!text.contains('{'), "{text}");
    }
}
