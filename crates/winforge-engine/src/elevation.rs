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

//! Whether this process is elevated, and what that means for each kind of operation.
//!
//! # The check
//!
//! [`is_elevated`] asks the token of the current process whether it is elevated
//! (`TokenElevation`), through the safe `GetTokenInformation` wrapper of `winsafe`. That
//! is the question that matters: a member of the Administrators group who has not
//! accepted the consent prompt holds a filtered token and is *not* elevated, so probing
//! group membership or write access to `HKLM` would be a proxy for it. Asking the token
//! needs no `unsafe` in this crate and no extra dependency.
//!
//! # Per-user installers
//!
//! This crate never changes the identity a process runs under. Every program it starts
//! (`winget.exe`, `choco.exe`, `msiexec.exe`, a downloaded installer) is created with
//! [`std::process::Command`], which gives the child the token of this process. It never
//! calls `runas`, `CreateProcessWithLogonW` or any other API that takes credentials. So
//! an operation marked `per_user` writes into the profile of whoever started the run.
//! The planner also never marks such an operation as needing elevation, and winget is
//! given `--scope user` for it. What the engine cannot do is *undo* an elevation the
//! caller applied to the whole process with other credentials: relaunching elevated as a
//! different account is the command line's decision, and it has to keep per-user
//! operations out of that relaunch (see
//! [`winforge_core::plan::Plan::per_user_operations`]).

/// Whether this process holds an elevated token.
///
/// Returns `false` when the token cannot be read: refusing an operation that needs
/// elevation is the safe answer to a doubt. A removal is the exception: `false` is there the
/// looser answer, since it accepts the registrations of one account, asks nothing of the
/// folder of the program and does not ask winget for the machine scope. Reading its own
/// token does not fail in practice, and a failure is logged.
#[cfg(windows)]
#[must_use]
pub fn is_elevated() -> bool {
    use winsafe::{HACCESSTOKEN, TokenInfo, co};

    match HACCESSTOKEN::GetCurrentProcessToken()
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::Elevation)
    {
        Ok(TokenInfo::Elevation(elevation)) => elevation.TokenIsElevated(),
        Ok(_) => false,
        Err(error) => {
            log::warn!("cannot read the process token, assuming not elevated: {error}");
            false
        }
    }
}

/// Whether this process holds an elevated token.
///
/// Elevation is a Windows concept. Anywhere else this reports `false`.
#[cfg(not(windows))]
#[must_use]
pub fn is_elevated() -> bool {
    false
}

/// The user name of the token this process runs under, or `None` when it cannot be read.
///
/// It asks the token and not the environment: `USERNAME` and `USERDOMAIN` are inherited from
/// whoever launched the process, and when an elevation was performed with another account's
/// credentials they are the values most likely to disagree with the token that decides whose
/// profile a per-user operation writes into. Same reasoning as the system directory in the
/// deploy module.
///
/// The answer carries no domain: `GetUserName` gives the name alone, which is the string a
/// person recognises anyway.
#[cfg(windows)]
#[must_use]
pub fn current_account() -> Option<String> {
    match winsafe::GetUserName() {
        Ok(name) => Some(name),
        Err(error) => {
            log::warn!("cannot read the account name of the process token: {error}");
            None
        }
    }
}

/// The user name of the token this process runs under.
///
/// Accounts are asked of the Windows token. Anywhere else this reports `None`.
#[cfg(not(windows))]
#[must_use]
pub fn current_account() -> Option<String> {
    None
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_check_answers_without_panicking() {
        // The answer depends on how the tests were started; only that it can be asked.
        let _ = super::is_elevated();
    }

    #[test]
    fn the_account_can_be_asked_without_panicking() {
        let _ = super::current_account();
    }
}
