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

//! Deploying the three bootstrap artifacts and checking that winget then answers.
//!
//! This is the one place where this workspace runs PowerShell. The permission is narrow: it
//! covers deploying an MSIX package while bootstrapping winget on a computer that has no
//! package manager, and nothing else. It does not cover detection, reading anything, or
//! installing an application. See the entry of 2026-12-04 in `docs/decisions.md`; widening
//! it is a decision, not a refactor.
//!
//! # The three steps
//!
//! 1. The framework executable, run directly with `--msix --license --quiet`.
//! 2. The winget source index package, deployed through PowerShell.
//! 3. App Installer, deployed through PowerShell, last.
//!
//! That order was measured to work. App Installer comes last so that winget never appears on
//! a computer where it cannot yet search.
//!
//! # The PowerShell command
//!
//! The command is [`DEPLOY_COMMAND`]. It was measured on a clean Windows 11 machine on
//! 2026-12-04, and each part of it has a reason:
//!
//! - `Add-AppxPackage` has no `-LiteralPath`. It has only `-Path`, which treats its value as
//!   a wildcard pattern.
//! - An unescaped path that contains brackets is a silent false success. Measured on
//!   `C:\lab\O'[Brien] dir\source2.msix`, the command exited 0 and deployed nothing: the
//!   brackets are a character class that matches nothing, and matching nothing is not an
//!   error. The temporary folder descends from a user name nobody chose, so this is
//!   reachable.
//! - `[System.Management.Automation.WildcardPattern]::Escape` makes the same path resolve,
//!   and the deployment then actually runs.
//! - `$_.Exception.HResult` is useless: it is 0x80131500, the generic .NET code, identical
//!   for every failure. `$_.Exception.GetBaseException().HResult` carries the real one,
//!   measured as 0x80073D19.
//! - That HRESULT survives as the process exit code: measured -2147009255, which is
//!   0x80073D19 as a signed 32-bit integer. A Windows exit code is 32 bits and a negative
//!   value is an HRESULT, as for the winget codes in `winforge_core::install`.
//! - The path travels in the environment variable [`PACKAGE_VARIABLE`], never interpolated
//!   into the command string, so no character of a path can become PowerShell syntax.
//! - `-ExecutionPolicy Bypass` is not passed. `-Command` with a string is not a script
//!   file, and the execution policy does not apply to it.
//! - `powershell.exe` is resolved by absolute path under the system directory, which is
//!   asked of the operating system, never by bare name. `std` searches the application
//!   directory before the `PATH` for a program name with no separator, and this process is
//!   elevated when it starts the interpreter.
//! - Before deploying, `Test-Path -LiteralPath` checks that the file exists. Unlike
//!   `Add-AppxPackage`, `Test-Path` does have `-LiteralPath`, so this existence check has no
//!   wildcard in it. This module exists because `-Path` once returned 0 having deployed
//!   nothing, and nothing else proves the path resolved to a file.
//! - The catch block floors the exit code: a caught exception whose base HRESULT is 0 would
//!   exit 0 and be read as success, so it exits 1 instead. This is defence, not a measured
//!   defect, in a module whose premise is distrust of exit 0.
//!
//! # Exit codes
//!
//! A Windows HRESULT arrives as a negative exit code and a failure of PowerShell itself is a
//! small positive one, so the sign tells them apart: a negative code is
//! [`DeployCause::Hresult`], any other non-zero code is [`DeployCause::ExitCode`].
//!
//! # winget is resolved by the runner
//!
//! `powershell.exe` is resolved by absolute path and `winget.exe` by bare name, on purpose.
//! The folder that holds the winget execution alias cannot be hardcoded, so the bare name
//! is resolved at spawn time by [`crate::runner::resolve_program`], which searches only the
//! absolute entries of the `PATH`, never the application directory nor the current one. The
//! winget driver resolves it the same way, so a check that resolved it differently would
//! test a different program from the one the installations run.
//!
//! Measured on a clean machine on 2026-12-04: winget resolves by bare name in a process that
//! started before App Installer was deployed. The execution alias folder is already on the
//! default user `PATH`, and the contents of a folder on the `PATH` are read at each call.
//! Therefore [`CheckCause::CannotStart`] from the check is a real failure, not the expected
//! consequence of a stale `PATH`. Do not "fix" it by refreshing the `PATH` or relaunching the
//! process.
//!
//! The check goes through [`ProcessRunner`], the ordinary process path, and not through the
//! tool path that turns a missing program into a typed "tool missing" error. That is
//! deliberate: a winget that is missing after a deployment surfaces as
//! [`CheckCause::CannotStart`], one failure of the bootstrap, instead of a different kind of
//! error.
//!
//! # A timeout is not a stop
//!
//! The deployment is driven out of process by the `AppX` service. Killing the process that
//! asked for it does not cancel it. A fired timeout therefore forbids continuing to the next
//! step, which would otherwise race a deployment that may still be running.
//!
//! # What the final check proves
//!
//! `Add-AppxPackage` without `-AllUsers` registers the package for the user of the process
//! token. If someone elevated with another account's credentials, the package lands in that
//! account, and [`verify_winget_answers`], running in the same elevated process, finds that
//! account's winget and reports success while the person at the keyboard still has nothing.
//! The check proves that winget answers here, never that the person has it.
//!
//! It proves no more about the package either. `winget search` exits with
//! `WINGET_NO_INSTALLED_PACKAGE` when it ran correctly and matched nothing, and that code is
//! accepted: a Store product id searched without `--source msstore` never matches, and a
//! deployment that worked must not be reported as a failure for that. What the check proves
//! is that winget runs and reaches a source, not that the package exists. A missing source
//! index answers a different code and stays a failure, because it is the very state this
//! feature exists to avoid.

use std::path::{Path, PathBuf};
use std::time::Duration;

use winforge_core::install::WINGET_NO_INSTALLED_PACKAGE;

use crate::bootstrap::{BootstrapArtifact, BootstrapFiles};
use crate::download::DownloadedArtifact;
use crate::error::EngineError;
use crate::runner::{ProcessResult, ProcessSpec, run_process, system_directory};

/// The environment variable that carries the package path to PowerShell.
pub const PACKAGE_VARIABLE: &str = "WINFORGE_PACKAGE";

/// The environment variable PowerShell searches for modules, pinned on the child so that an
/// inherited value cannot put another `Appx` module ahead of the system one.
const MODULE_PATH_VARIABLE: &str = "PSModulePath";

/// The folder of the system modules, relative to the system directory.
const MODULES_RELATIVE: [&str; 3] = ["WindowsPowerShell", "v1.0", "Modules"];

/// The PowerShell command that deploys the package named by [`PACKAGE_VARIABLE`].
///
/// See the module documentation for the reason of each part. It is one string with no
/// interpolation: the path is read from the environment inside PowerShell.
pub const DEPLOY_COMMAND: &str = concat!(
    "if (-not (Test-Path -LiteralPath $env:WINFORGE_PACKAGE)) { exit 1 } ",
    "try { Add-AppxPackage -Path ",
    "([System.Management.Automation.WildcardPattern]::Escape($env:WINFORGE_PACKAGE)) ",
    "-ErrorAction Stop } ",
    "catch { $code = $_.Exception.GetBaseException().HResult; ",
    "if ($code -eq 0) { exit 1 }; exit $code }"
);

/// The arguments the framework executable is run with.
///
/// Measured on a clean machine: this combination exits 0 and installs the framework.
pub const FRAMEWORK_ARGUMENTS: [&str; 3] = ["--msix", "--license", "--quiet"];

/// The path of `powershell.exe` below the system directory (`System32`).
const POWERSHELL_RELATIVE: [&str; 3] = ["WindowsPowerShell", "v1.0", "powershell.exe"];

const WINGET_PROGRAM: &str = "winget.exe";

/// How long one deployment step may run.
///
/// A generous bound, not a multiple of anything measured: the whole chain measured 60 seconds
/// on a clean Windows 11 machine on 2026-12-04, but that was mostly download time. Cutting a
/// real deployment short is worse than waiting on a hung one, so the limit is long. The
/// caller prints which step is running, so a long wait is not a silent one.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(600);

/// How long the final winget call may run.
///
/// A freshly deployed winget refreshes its source index on first use, over the network, which
/// is slower than the 20 second version probe of the winget driver.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(120);

/// How one deployment step failed. Every fact is a field, never part of a sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeployCause {
    /// A step ended with a non-zero exit code that is not a negative HRESULT: any code of the
    /// framework executable, or a small code of PowerShell itself.
    #[error("exit code {code}")]
    ExitCode {
        /// The exit code, as a signed 32-bit integer.
        code: i32,
    },
    /// A package deployment ended with a negative exit code, which is the HRESULT of the
    /// base exception as a signed 32-bit integer (0x80073D19 reads -2147009255). A
    /// non-negative non-zero code is [`DeployCause::ExitCode`] instead.
    #[error("HRESULT {hresult}")]
    Hresult {
        /// The HRESULT, as a signed 32-bit integer.
        hresult: i32,
    },
    /// The step outlived its limit and was killed. The deployment itself may still be
    /// running in the `AppX` service, which is why nothing runs after this.
    #[error("timed out after {seconds} seconds")]
    TimedOut {
        /// The limit that was exceeded, in seconds.
        seconds: u64,
    },
    /// The program could not be started, or its log could not be opened.
    #[error("cannot start the program: {detail}")]
    CannotStart {
        /// Developer text for logs. Not for a reader: it is in English and cannot be
        /// translated. It is the operating system's own message, preceded by the engine's own
        /// English "cannot open <path>" when the failure was opening the log.
        detail: String,
    },
    /// The operating system reported no system directory, so `powershell.exe` cannot be
    /// located by absolute path. It is never looked up by bare name instead. Checked before
    /// the first step, so nothing has been installed when this is reported.
    #[error("the system folder is unknown")]
    SystemRootUnknown,
    /// The file is no longer the one that was downloaded and checked: it was removed,
    /// locked, or its bytes changed between the download and the moment its step was about
    /// to run. Nothing runs after it, and the step it names did not start.
    #[error("the file changed after it was downloaded")]
    FileChanged,
}

/// A deployment failure, naming which step and how.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{step:?}: {cause}")]
pub struct DeployFailure {
    /// The step that failed, named by the artifact it deploys.
    pub step: BootstrapArtifact,
    /// How it failed.
    pub cause: DeployCause,
}

/// How the final winget call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckCause {
    /// winget could not be started, or its log could not be opened.
    #[error("cannot start winget: {detail}")]
    CannotStart {
        /// Developer text for logs. Not for a reader. It is the operating system's own
        /// message, preceded by the engine's own English "cannot open <path>" when the
        /// failure was opening the log.
        detail: String,
    },
    /// winget answered with a non-zero exit code other than
    /// `WINGET_NO_INSTALLED_PACKAGE`, which is accepted. A missing source index (0x8A15000F)
    /// and an App Installer too old to accept `--disable-interactivity` end up here.
    /// Measured on the clean VM on 2026-12-04: with App Installer deployed but the source
    /// index not yet deployed, `winget source update` reported "Done" without deploying
    /// anything and every search answered 0x8a15000f.
    #[error("winget exited with {code}")]
    ExitCode {
        /// The exit code, as a signed 32-bit integer.
        code: i32,
    },
    /// winget outlived its limit and was killed.
    #[error("timed out after {seconds} seconds")]
    TimedOut {
        /// The limit that was exceeded, in seconds.
        seconds: u64,
    },
}

/// Either half of the sequence failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BootstrapDeployError {
    /// A deployment step failed, and no later step ran.
    #[error("deployment: {0}")]
    Deploy(DeployFailure),
    /// All three steps ended well but winget does not answer.
    #[error("check: {0}")]
    Check(CheckCause),
}

/// Runs one process, so that a caller can fake the deployment in its tests.
pub trait ProcessRunner {
    /// Runs the program to completion within its limit.
    ///
    /// # Errors
    ///
    /// The error of [`run_process`] for the real implementation.
    fn run(&self, spec: &ProcessSpec) -> Result<ProcessResult, EngineError>;
}

/// The real runner: it starts the process.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl ProcessRunner for SystemRunner {
    fn run(&self, spec: &ProcessSpec) -> Result<ProcessResult, EngineError> {
        run_process(spec)
    }
}

/// The absolute path of `powershell.exe` under the given system directory.
fn powershell_path(system_directory: &Path) -> PathBuf {
    POWERSHELL_RELATIVE
        .iter()
        .fold(system_directory.to_path_buf(), |path, part| path.join(part))
}

/// The one module directory this program chooses, under `system_directory`, replacing whatever
/// was inherited.
///
/// `PSModulePath` is not inherited either, for the same reason as the system directory:
/// [`package_spec`] pins it to the `Modules` folder under that directory. `Add-AppxPackage`
/// is not a built-in: it comes from
/// the `Appx` module, which Windows PowerShell autoloads by scanning `PSModulePath` in order,
/// so a folder earlier in an inherited list that holds an `Appx\Appx.psd1` exporting that
/// name would win, and it would run elevated. `-NoProfile` does not cover module discovery.
///
/// The pin removes the inherited part, not every other folder. Measured on a clean Windows 11
/// VM (build 10.0.26200) on 2026-12-04: given exactly the pinned value, PowerShell prepended
/// its own machine-wide directory, `C:\Program Files\WindowsPowerShell\Modules`, ahead of it.
/// That directory is added by PowerShell itself and is writable only by administrators by
/// default, so planting a module there already takes the rights this step asks for. On the
/// same build and the same day, with the pin in place, `Add-AppxPackage` resolved from the
/// `Appx` module and `Test-Path` from `Microsoft.PowerShell.Management`, so the pinned
/// directory was sufficient for both commands. That Windows ships those modules there on
/// every build is not measured.
fn module_path(system_directory: &Path) -> PathBuf {
    MODULES_RELATIVE
        .iter()
        .fold(system_directory.to_path_buf(), |path, part| path.join(part))
}

/// The spec of the framework step: the executable run with [`FRAMEWORK_ARGUMENTS`].
#[must_use]
fn framework_spec(executable: &Path, log_path: PathBuf) -> ProcessSpec {
    let mut spec = ProcessSpec::new(
        executable.to_string_lossy().into_owned(),
        FRAMEWORK_ARGUMENTS
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect(),
        STEP_TIMEOUT,
    );
    spec.log_path = Some(log_path);
    spec
}

/// The spec of a package step: absolute `powershell.exe`, [`DEPLOY_COMMAND`], and the package
/// path in [`PACKAGE_VARIABLE`].
#[must_use]
fn package_spec(system_directory: &Path, package: &Path, log_path: PathBuf) -> ProcessSpec {
    let mut spec = ProcessSpec::new(
        powershell_path(system_directory)
            .to_string_lossy()
            .into_owned(),
        ["-NoProfile", "-NonInteractive", "-Command", DEPLOY_COMMAND]
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect(),
        STEP_TIMEOUT,
    );
    spec.log_path = Some(log_path);
    spec.env = vec![
        (
            PACKAGE_VARIABLE.to_owned(),
            package.to_string_lossy().into_owned(),
        ),
        (
            MODULE_PATH_VARIABLE.to_owned(),
            module_path(system_directory).to_string_lossy().into_owned(),
        ),
    ];
    spec
}

/// The spec of the final check: a search for `identifier`, with the two flags that every
/// winget call touching a source carries in this repository (see the install and upgrade
/// arguments of the winget driver).
#[must_use]
fn check_spec(identifier: &str, log_path: PathBuf) -> ProcessSpec {
    let mut spec = ProcessSpec::new(
        WINGET_PROGRAM,
        [
            "search",
            "--id",
            identifier,
            "--exact",
            "--accept-source-agreements",
            "--disable-interactivity",
        ]
        .iter()
        .map(|argument| (*argument).to_owned())
        .collect(),
        CHECK_TIMEOUT,
    );
    spec.log_path = Some(log_path);
    spec
}

fn log_for(log_directory: &Path, artifact: BootstrapArtifact) -> PathBuf {
    log_directory.join(format!("deploy-{}.log", artifact.file_name()))
}

fn timeout_seconds(error: &EngineError) -> Option<u64> {
    match error {
        EngineError::Timeout { seconds, .. } => Some(*seconds),
        _ => None,
    }
}

/// Deploys the three artifacts in order: framework, index, App Installer.
///
/// The first failure stops the sequence, and a timeout is a failure like any other: nothing
/// runs after it. Each step writes its own log in `log_directory`.
///
/// # Errors
///
/// The step that failed and the cause.
pub fn deploy_bootstrap(
    runner: &dyn ProcessRunner,
    files: &BootstrapFiles,
    log_directory: &Path,
) -> Result<(), DeployFailure> {
    deploy_with_directory(
        runner,
        files,
        log_directory,
        system_directory().as_deref(),
        &DownloadedArtifact::verify_unchanged,
    )
}

/// The sequence behind [`deploy_bootstrap`]. `check` is called with the file of a step right
/// before that step runs: the three files wait on disk while the earlier steps work, so a
/// file swapped in the meantime must not reach the system. A failed check is
/// [`DeployCause::FileChanged`] and ends the sequence there.
fn deploy_with_directory(
    runner: &dyn ProcessRunner,
    files: &BootstrapFiles,
    log_directory: &Path,
    system_directory: Option<&Path>,
    check: &dyn Fn(&DownloadedArtifact) -> Result<(), EngineError>,
) -> Result<(), DeployFailure> {
    // The precondition is checked before anything is installed: a run that cannot reach the
    // index step must not leave the framework installed behind it.
    let Some(root) = system_directory else {
        return Err(DeployFailure {
            step: BootstrapArtifact::Index,
            cause: DeployCause::SystemRootUnknown,
        });
    };
    for artifact in BootstrapArtifact::ALL {
        let log = log_for(log_directory, artifact);
        let spec = match artifact {
            BootstrapArtifact::Framework => framework_spec(&files.framework.path, log),
            BootstrapArtifact::Index => package_spec(root, &files.index.path, log),
            BootstrapArtifact::AppInstaller => package_spec(root, &files.app_installer.path, log),
        };
        let fail = |cause| DeployFailure {
            step: artifact,
            cause,
        };
        let file = match artifact {
            BootstrapArtifact::Framework => &files.framework,
            BootstrapArtifact::Index => &files.index,
            BootstrapArtifact::AppInstaller => &files.app_installer,
        };
        if let Err(error) = check(file) {
            log::warn!(
                "{} is refused before its step: {error}",
                file.path.display()
            );
            return Err(fail(DeployCause::FileChanged));
        }
        match runner.run(&spec) {
            Ok(result) if result.exit_code == 0 => {}
            Ok(result) if result.exit_code < 0 => {
                return Err(fail(DeployCause::Hresult {
                    hresult: result.exit_code,
                }));
            }
            Ok(result) => {
                return Err(fail(DeployCause::ExitCode {
                    code: result.exit_code,
                }));
            }
            Err(error) => {
                return Err(fail(match timeout_seconds(&error) {
                    Some(seconds) => DeployCause::TimedOut { seconds },
                    None => DeployCause::CannotStart {
                        detail: error.to_string(),
                    },
                }));
            }
        }
    }
    Ok(())
}

/// Calls winget for real, searching for `identifier`, to prove it answers.
///
/// The identifier is given by the caller: the plan that triggered the bootstrap has a winget
/// operation, which is why the bootstrap ran, and this is its package.
///
/// This replaces a version floor on purpose. An App Installer too old refuses
/// `--disable-interactivity` and fails here, so it is a capability check with no arbitrary
/// version number in it. The flag and `--accept-source-agreements` are carried because a
/// freshly deployed App Installer otherwise meets the source agreement prompt, and standard
/// input is null.
///
/// It proves that winget answers in this process, never that the person has it: see the
/// module documentation on `-AllUsers` and an elevation with another account.
///
/// # Errors
///
/// How winget failed to answer.
pub fn verify_winget_answers(
    runner: &dyn ProcessRunner,
    identifier: &str,
    log_directory: &Path,
) -> Result<(), CheckCause> {
    let spec = check_spec(identifier, log_directory.join("deploy-winget-check.log"));
    match runner.run(&spec) {
        Ok(result) if matches!(result.exit_code, 0 | WINGET_NO_INSTALLED_PACKAGE) => Ok(()),
        Ok(result) => Err(CheckCause::ExitCode {
            code: result.exit_code,
        }),
        Err(error) => Err(match timeout_seconds(&error) {
            Some(seconds) => CheckCause::TimedOut { seconds },
            None => CheckCause::CannotStart {
                detail: error.to_string(),
            },
        }),
    }
}

/// Deploys the artifacts and then checks winget, stopping at the first failure.
///
/// # Errors
///
/// Which half failed, and how.
pub fn deploy_and_verify(
    runner: &dyn ProcessRunner,
    files: &BootstrapFiles,
    identifier: &str,
    log_directory: &Path,
) -> Result<(), BootstrapDeployError> {
    deploy_and_verify_with_directory(
        runner,
        files,
        identifier,
        log_directory,
        system_directory().as_deref(),
        &DownloadedArtifact::verify_unchanged,
    )
}

fn deploy_and_verify_with_directory(
    runner: &dyn ProcessRunner,
    files: &BootstrapFiles,
    identifier: &str,
    log_directory: &Path,
    system_directory: Option<&Path>,
    check: &dyn Fn(&DownloadedArtifact) -> Result<(), EngineError>,
) -> Result<(), BootstrapDeployError> {
    deploy_with_directory(runner, files, log_directory, system_directory, check)
        .map_err(BootstrapDeployError::Deploy)?;
    verify_winget_answers(runner, identifier, log_directory).map_err(BootstrapDeployError::Check)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    use winforge_core::source::Sha256Digest;

    use winforge_core::install::WINGET_NO_INSTALLED_PACKAGE;

    use super::{
        BootstrapDeployError, CHECK_TIMEOUT, CheckCause, DEPLOY_COMMAND, DeployCause,
        DeployFailure, PACKAGE_VARIABLE, ProcessRunner, STEP_TIMEOUT, check_spec,
        deploy_and_verify_with_directory, deploy_with_directory, package_spec, powershell_path,
        verify_winget_answers,
    };
    use crate::bootstrap::{BootstrapArtifact, BootstrapFiles};
    use crate::download::DownloadedArtifact;
    use crate::error::{ArtifactChange, EngineError, IoAction};
    use crate::runner::{ProcessResult, ProcessSpec};
    use crate::verify::StreamHasher;

    const ROOT: &str = r"C:\Windows\System32";

    fn artifact(kind: BootstrapArtifact, folder: &str) -> DownloadedArtifact {
        DownloadedArtifact {
            path: PathBuf::from(folder).join(kind.file_name()),
            sha256: Sha256Digest::from_bytes([0; 32]),
            bytes: 1,
            digest_verified: false,
            final_url: kind.url().to_owned(),
            kind: kind.content_kind(),
            from_archive: false,
        }
    }

    fn files() -> BootstrapFiles {
        let folder = r"C:\lab\O'[Brien] dir";
        BootstrapFiles {
            framework: artifact(BootstrapArtifact::Framework, folder),
            index: artifact(BootstrapArtifact::Index, folder),
            app_installer: artifact(BootstrapArtifact::AppInstaller, folder),
        }
    }

    /// What the fake answers: an exit code, or an error of the engine.
    type Answer = Result<i32, EngineError>;

    fn timeout(seconds: u64) -> Answer {
        Err(EngineError::Timeout {
            program: "p".to_owned(),
            seconds,
        })
    }

    /// Answers from a script and records every spec it was asked to run.
    struct Fake {
        calls: RefCell<Vec<ProcessSpec>>,
        script: RefCell<Vec<Answer>>,
    }

    impl Fake {
        fn new(script: Vec<Answer>) -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                script: RefCell::new(script),
            }
        }
    }

    impl ProcessRunner for Fake {
        fn run(&self, spec: &ProcessSpec) -> Result<ProcessResult, EngineError> {
            self.calls.borrow_mut().push(spec.clone());
            let answer = if self.script.borrow().is_empty() {
                Ok(0)
            } else {
                self.script.borrow_mut().remove(0)
            };
            answer.map(|exit_code| ProcessResult { exit_code })
        }
    }

    fn deploy(fake: &Fake) -> Result<(), DeployFailure> {
        deploy_with_directory(
            fake,
            &files(),
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|_| Ok(()),
        )
    }

    #[test]
    fn the_steps_run_in_the_measured_order() {
        let fake = Fake::new(Vec::new());
        deploy(&fake).unwrap();
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 3);
        assert!(
            calls[0]
                .program
                .ends_with("WindowsAppRuntimeInstall-x64.exe")
        );
        assert_eq!(calls[0].args, ["--msix", "--license", "--quiet"]);
        assert!(calls[0].env.is_empty());
        assert!(calls[1].env[0].1.ends_with("source2.msix"));
        assert!(
            calls[2].env[0]
                .1
                .ends_with("Microsoft.DesktopAppInstaller.msixbundle")
        );
    }

    #[test]
    fn the_command_line_is_absolute_escaped_and_free_of_the_path() {
        let spec = package_spec(
            Path::new(ROOT),
            Path::new(r"C:\lab\O'[Brien] dir\source2.msix"),
            PathBuf::from("x.log"),
        );
        assert_eq!(
            Path::new(&spec.program),
            Path::new(ROOT)
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        );
        assert_eq!(
            spec.args,
            ["-NoProfile", "-NonInteractive", "-Command", DEPLOY_COMMAND]
        );
        assert_eq!(
            DEPLOY_COMMAND,
            "if (-not (Test-Path -LiteralPath $env:WINFORGE_PACKAGE)) { exit 1 } \
             try { Add-AppxPackage -Path \
             ([System.Management.Automation.WildcardPattern]::Escape($env:WINFORGE_PACKAGE)) \
             -ErrorAction Stop } \
             catch { $code = $_.Exception.GetBaseException().HResult; \
             if ($code -eq 0) { exit 1 }; exit $code }"
        );
        assert!(!DEPLOY_COMMAND.contains("Add-AppxPackage -LiteralPath"));
        assert!(!DEPLOY_COMMAND.contains("{WINFORGE"));
        assert!(!spec.args.iter().any(|argument| argument.contains("Bypass")));
        assert!(spec.args.iter().all(|argument| !argument.contains("Brien")));
        assert_eq!(
            spec.env[0],
            (
                PACKAGE_VARIABLE.to_owned(),
                r"C:\lab\O'[Brien] dir\source2.msix".to_owned()
            )
        );
        let pinned = spec
            .env
            .iter()
            .find(|(name, _)| name == "PSModulePath")
            .expect("PSModulePath is pinned");
        assert!(Path::new(&pinned.1).starts_with(ROOT));
        assert_eq!(
            Path::new(&pinned.1),
            Path::new(ROOT)
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("Modules")
        );
        assert_eq!(spec.env.len(), 2);
        assert_eq!(spec.timeout, STEP_TIMEOUT);
    }

    #[cfg(windows)]
    #[test]
    fn the_powershell_path_is_the_absolute_system_one() {
        assert_eq!(
            powershell_path(Path::new(ROOT)),
            PathBuf::from(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
        );
    }

    #[test]
    fn a_small_exit_code_is_not_an_hresult_and_a_negative_one_is() {
        let small = Fake::new(vec![Ok(0), Ok(1)]);
        let failure = deploy(&small).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert_eq!(failure.cause, DeployCause::ExitCode { code: 1 });
        let negative = Fake::new(vec![Ok(0), Ok(0), Ok(-2_147_009_255)]);
        let failure = deploy(&negative).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::AppInstaller);
        assert_eq!(
            failure.cause,
            DeployCause::Hresult {
                hresult: -2_147_009_255
            }
        );
    }

    #[test]
    fn a_program_that_cannot_start_is_a_typed_cause_with_developer_text() {
        let spawn = || {
            Err(EngineError::Spawn {
                program: "p".to_owned(),
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            })
        };
        let failure = deploy(&Fake::new(vec![spawn()])).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Framework);
        assert!(matches!(failure.cause, DeployCause::CannotStart { .. }));
        let io = Err(EngineError::io(
            IoAction::Open,
            "deploy.log",
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        ));
        let failure = deploy(&Fake::new(vec![Ok(0), io])).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert!(matches!(failure.cause, DeployCause::CannotStart { .. }));
        let check = verify_winget_answers(&Fake::new(vec![spawn()]), "A.B", Path::new("l"));
        assert!(matches!(check, Err(CheckCause::CannotStart { .. })));
    }

    #[test]
    fn a_failed_package_step_carries_the_hresult_and_stops() {
        let fake = Fake::new(vec![Ok(0), Ok(-2_147_009_255)]);
        let failure = deploy(&fake).unwrap_err();
        assert_eq!(
            failure,
            DeployFailure {
                step: BootstrapArtifact::Index,
                cause: DeployCause::Hresult {
                    hresult: -2_147_009_255
                },
            }
        );
        assert_eq!((-2_147_009_255_i32).cast_unsigned(), 0x8007_3D19);
        assert_eq!(fake.calls.borrow().len(), 2);
    }

    #[test]
    fn a_failed_framework_step_stops_before_any_powershell() {
        let fake = Fake::new(vec![Ok(5)]);
        let failure = deploy(&fake).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Framework);
        assert_eq!(failure.cause, DeployCause::ExitCode { code: 5 });
        assert_eq!(fake.calls.borrow().len(), 1);
    }

    #[test]
    fn a_timeout_forbids_the_next_step() {
        let fake = Fake::new(vec![Ok(0), timeout(600)]);
        let failure = deploy(&fake).unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert_eq!(failure.cause, DeployCause::TimedOut { seconds: 600 });
        assert_eq!(fake.calls.borrow().len(), 2);
    }

    #[test]
    fn without_a_system_directory_nothing_is_installed() {
        let fake = Fake::new(Vec::new());
        let failure =
            deploy_with_directory(&fake, &files(), Path::new(r"C:\logs"), None, &|_| Ok(()))
                .unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert_eq!(failure.cause, DeployCause::SystemRootUnknown);
        assert!(fake.calls.borrow().is_empty());
    }

    fn changed(path: &Path) -> EngineError {
        EngineError::ArtifactChanged(Box::new(ArtifactChange {
            path: path.to_path_buf(),
            recorded: Sha256Digest::from_bytes([0; 32]),
            actual: Sha256Digest::from_bytes([1; 32]),
        }))
    }

    #[test]
    fn a_package_changed_before_its_step_stops_the_sequence_there() {
        let fake = Fake::new(Vec::new());
        let all = files();
        let failure = deploy_with_directory(
            &fake,
            &all,
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|file| {
                if file.path == all.index.path {
                    Err(changed(&file.path))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert_eq!(failure.cause, DeployCause::FileChanged);
        assert_eq!(fake.calls.borrow().len(), 1);
    }

    #[test]
    fn a_real_file_changed_after_download_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("source2.msix");
        std::fs::write(&path, b"the bytes that were saved").unwrap();
        let mut hasher = StreamHasher::new();
        hasher.update(b"the bytes that were saved");
        let mut file = artifact(BootstrapArtifact::Index, "unused");
        file.path = path.clone();
        file.sha256 = hasher.finish();
        assert!(file.verify_unchanged().is_ok());

        std::fs::write(&path, b"swapped after the download").unwrap();
        let mut all = files();
        all.index = file;
        let fake = Fake::new(Vec::new());
        let failure = deploy_with_directory(
            &fake,
            &all,
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|file| {
                // Only the index file exists on disk, so only it gets the real check.
                if file.path == all.index.path {
                    file.verify_unchanged()
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(failure.step, BootstrapArtifact::Index);
        assert_eq!(failure.cause, DeployCause::FileChanged);
        assert_eq!(fake.calls.borrow().len(), 1);
        assert!(matches!(
            all.index.verify_unchanged(),
            Err(EngineError::ArtifactChanged(_))
        ));
    }

    #[test]
    fn the_check_carries_the_two_flags_and_the_caller_identifier() {
        let spec = check_spec("Some.Package", PathBuf::from("c.log"));
        assert_eq!(spec.program, "winget.exe");
        assert_eq!(
            spec.args,
            [
                "search",
                "--id",
                "Some.Package",
                "--exact",
                "--accept-source-agreements",
                "--disable-interactivity"
            ]
        );
        assert_eq!(spec.timeout, CHECK_TIMEOUT);
    }

    #[test]
    fn the_check_names_how_winget_failed() {
        let folder = Path::new(r"C:\logs");
        assert_eq!(
            verify_winget_answers(&Fake::new(vec![Ok(0)]), "A.B", folder),
            Ok(())
        );
        assert_eq!(
            verify_winget_answers(&Fake::new(vec![Ok(2)]), "A.B", folder),
            Err(CheckCause::ExitCode { code: 2 })
        );
        // Ran correctly and matched nothing: the only non-zero code accepted.
        assert_eq!(
            verify_winget_answers(
                &Fake::new(vec![Ok(WINGET_NO_INSTALLED_PACKAGE)]),
                "A.B",
                folder
            ),
            Ok(())
        );
        // A missing source index (0x8A15000F) is the state to avoid: still a failure.
        // Measured on the clean VM on 2026-12-04: with App Installer deployed but the source
        // index not yet deployed, `winget source update` reported "Done" without deploying
        // anything and every search answered 0x8a15000f. This test only proves that a code
        // other than the accepted one is rejected; the provenance is this comment.
        let missing_index = 0x8A15_000F_u32.cast_signed();
        assert_eq!(
            verify_winget_answers(&Fake::new(vec![Ok(missing_index)]), "A.B", folder),
            Err(CheckCause::ExitCode {
                code: missing_index
            })
        );
        assert_eq!(
            verify_winget_answers(&Fake::new(vec![timeout(120)]), "A.B", folder),
            Err(CheckCause::TimedOut { seconds: 120 })
        );
    }

    #[test]
    fn a_failed_step_means_the_check_never_runs() {
        let failing = Fake::new(vec![Ok(9)]);
        let error = deploy_and_verify_with_directory(
            &failing,
            &files(),
            "A.B",
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|_| Ok(()),
        )
        .unwrap_err();
        assert!(matches!(error, BootstrapDeployError::Deploy(_)));
        assert_eq!(failing.calls.borrow().len(), 1);
    }

    #[test]
    fn the_check_comes_fourth_after_the_three_steps() {
        let fake = Fake::new(Vec::new());
        deploy_and_verify_with_directory(
            &fake,
            &files(),
            "A.B",
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|_| Ok(()),
        )
        .unwrap();
        let calls = fake.calls.borrow();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[3].program, "winget.exe");
    }

    #[test]
    fn a_good_deployment_followed_by_a_failed_check_is_a_check_failure() {
        let fake = Fake::new(vec![Ok(0), Ok(0), Ok(0), Ok(2)]);
        let error = deploy_and_verify_with_directory(
            &fake,
            &files(),
            "A.B",
            Path::new(r"C:\logs"),
            Some(Path::new(ROOT)),
            &|_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(
            error,
            BootstrapDeployError::Check(CheckCause::ExitCode { code: 2 })
        );
        assert_eq!(fake.calls.borrow().len(), 4);
    }
}
