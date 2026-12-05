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

//! The inventory on a host that is not Windows: it exists so the workspace builds, and
//! refuses to answer.

use winforge_core::detection::{
    DetectionFailure, DetectionOutcome, DetectionRule, InstalledPackage, Inventory,
};

use crate::error::DetectError;

/// Stands in for the Windows inventory on another host. Every call is an error.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsInventory;

impl WindowsInventory {
    /// Creates the inventory.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Inventory for WindowsInventory {
    type Error = DetectError;

    fn evaluate(&self, _rule: &DetectionRule) -> Result<DetectionOutcome, DetectError> {
        Err(DetectError::UnsupportedPlatform)
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, DetectError> {
        Err(DetectError::UnsupportedPlatform)
    }

    fn failure(error: &DetectError) -> DetectionFailure {
        DetectionFailure::from(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_call_says_the_platform_is_unsupported() {
        let inventory = WindowsInventory::new();
        assert!(matches!(
            inventory.installed_packages(),
            Err(DetectError::UnsupportedPlatform)
        ));
    }

    #[test]
    fn the_refusal_is_typed_as_unsupported_platform() {
        let error = WindowsInventory::new().installed_packages().unwrap_err();
        assert_eq!(
            WindowsInventory::failure(&error),
            DetectionFailure::UnsupportedPlatform
        );
    }
}
