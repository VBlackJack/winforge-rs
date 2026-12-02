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
/// elevation is the safe answer to a doubt.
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

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn the_check_answers_without_panicking() {
        // The answer depends on how the tests were started; only that it can be asked.
        let _ = super::is_elevated();
    }
}
