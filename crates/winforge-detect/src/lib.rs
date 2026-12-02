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

//! Reading what is installed on this computer.
//!
//! [`WindowsInventory`] implements [`winforge_core::detection::Inventory`] over the
//! registry and the file system. On a host that is not Windows the same type exists but
//! every call returns [`DetectError::UnsupportedPlatform`], so the workspace builds and
//! checks anywhere while only being useful on Windows.
//!
//! Three rule kinds are not evaluated here and report `Unsupported` rather than
//! `Absent`: running a command, a Store package and a Windows optional feature. Reading
//! the version of a file out of its PE resource is not done either, see
//! [`files::FileVersionReader`].

mod error;
pub mod files;
#[cfg(windows)]
mod registry;
pub mod uninstall;
#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

pub use error::DetectError;
pub use files::{EnvironmentRoots, FileVersionReader, NoFileVersion, RootResolver};
#[cfg(not(windows))]
pub use unsupported::WindowsInventory;
#[cfg(windows)]
pub use windows::WindowsInventory;
