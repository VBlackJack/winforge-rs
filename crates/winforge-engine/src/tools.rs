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

//! Which program an installation source needs, and whether this computer has it.
//!
//! The question is asked once per run, before anything is downloaded, so that a plan that
//! cannot run is refused with the true cause instead of failing operation by operation.

use std::sync::OnceLock;

use winforge_core::plan::Plan;
use winforge_core::source::SourceKind;

use crate::drivers::chocolatey::is_choco_absent;
use crate::drivers::winget::is_winget_absent;

/// The program a source kind is driven by, when this program knows how to look for it.
///
/// [`SourceKind::Winget`] and [`SourceKind::Store`] are both driven by winget, and
/// [`SourceKind::Chocolatey`] by `choco`. Every other kind answers `None`: no probe exists for it, and claiming knowledge this program does
/// not have is exactly what it must not do.
#[must_use]
pub const fn tool_name(kind: SourceKind) -> Option<&'static str> {
    match kind {
        SourceKind::Winget | SourceKind::Store => Some("winget"),
        SourceKind::Chocolatey => Some("choco"),
        SourceKind::Direct | SourceKind::WindowsFeature => None,
    }
}

/// Says whether the program a source kind needs is on this computer.
///
/// A caller substitutes its own implementation to test what it does on a computer that
/// lacks a tool, as it does with [`crate::UpdateSource`].
pub trait ToolProbe: Send + Sync {
    /// Whether the tool that `kind` needs is present.
    ///
    /// A kind with no probe answers `true`: only a kind that [`tool_name`] names can be
    /// reported absent, and an implementation answers `false` only when it is certain.
    fn is_present(&self, kind: SourceKind) -> bool;
}

/// The real probe: it runs the tool.
///
/// Winget (and the Store through it) and Chocolatey have a probe. Direct downloads and
/// Windows features answer present, because inventing a probe for them is out of scope.
///
/// The answer is remembered per tool, not per kind: winget and the Store are one program, so
/// a plan that holds both spawns it once, and each probe is bounded by a 20 second timeout.
/// The probe stays lazy: a kind that [`tool_name`] does not name spawns nothing.
#[derive(Debug, Default)]
pub struct SystemTools {
    winget_present: OnceLock<bool>,
    choco_present: OnceLock<bool>,
}

impl SystemTools {
    /// A probe that has asked nothing yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            winget_present: OnceLock::new(),
            choco_present: OnceLock::new(),
        }
    }

    /// The decision, with the ways to ask each tool passed in so that a test can count the asks.
    fn is_present_with(
        &self,
        kind: SourceKind,
        ask_winget: impl FnOnce() -> bool,
        ask_choco: impl FnOnce() -> bool,
    ) -> bool {
        let Some(tool) = tool_name(kind) else {
            return true;
        };
        match tool {
            "winget" => *self.winget_present.get_or_init(ask_winget),
            "choco" => *self.choco_present.get_or_init(ask_choco),
            // A tool added to `tool_name` needs its own arm and its own probe here. Answering
            // it with winget's result would be a silent wrong answer.
            other => unreachable!("no probe is written for the tool {other}"),
        }
    }
}

impl ToolProbe for SystemTools {
    fn is_present(&self, kind: SourceKind) -> bool {
        self.is_present_with(kind, || !is_winget_absent(), || !is_choco_absent())
    }
}

/// A tool a plan needs and this computer lacks, with the applications that need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingTool {
    /// The tool's name, as [`tool_name`] gives it.
    pub tool: &'static str,
    /// The names of the applications whose operations need the tool, in plan order.
    pub applications: Vec<String>,
}

/// Asks `probe` about each distinct source `plan` uses, once per kind, and returns for every
/// tool that is absent the names of the applications that need it.
///
/// Winget and the Store share one tool: one entry per tool, not per kind. A plan that needs
/// no tool, or whose tools are all present, answers an empty list.
pub fn missing_tools<P: ToolProbe + ?Sized>(probe: &P, plan: &Plan) -> Vec<MissingTool> {
    let mut kinds: Vec<SourceKind> = Vec::new();
    for operation in &plan.operations {
        if !kinds.contains(&operation.source) {
            kinds.push(operation.source);
        }
    }
    let mut missing: Vec<MissingTool> = Vec::new();
    for kind in kinds {
        let Some(tool) = tool_name(kind) else {
            continue;
        };
        if probe.is_present(kind) {
            continue;
        }
        let index = missing
            .iter()
            .position(|entry| entry.tool == tool)
            .unwrap_or_else(|| {
                missing.push(MissingTool {
                    tool,
                    applications: Vec::new(),
                });
                missing.len() - 1
            });
        let apps = &mut missing[index].applications;
        for operation in plan.operations.iter().filter(|op| op.source == kind) {
            if !apps.contains(&operation.app_name) {
                apps.push(operation.app_name.clone());
            }
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use winforge_core::source::SourceKind;

    use super::{SystemTools, tool_name};

    const ALL_KINDS: [SourceKind; 5] = [
        SourceKind::Winget,
        SourceKind::Chocolatey,
        SourceKind::Store,
        SourceKind::Direct,
        SourceKind::WindowsFeature,
    ];

    #[test]
    fn winget_and_the_store_share_one_tool_chocolatey_has_its_own_and_the_rest_have_none() {
        assert_eq!(tool_name(SourceKind::Winget), Some("winget"));
        assert_eq!(tool_name(SourceKind::Store), Some("winget"));
        assert_eq!(tool_name(SourceKind::Chocolatey), Some("choco"));
        assert_eq!(tool_name(SourceKind::Direct), None);
        assert_eq!(tool_name(SourceKind::WindowsFeature), None);
    }

    #[test]
    fn every_tool_that_is_named_has_a_probe_written_for_it() {
        // `SystemTools` knows how to ask for winget and choco only. A tool added to
        // `tool_name` must get its own arm in `is_present_with`, and this test is where that
        // is noticed.
        for kind in ALL_KINDS {
            if let Some(tool) = tool_name(kind) {
                assert!(
                    matches!(tool, "winget" | "choco"),
                    "{kind} names a tool with no probe"
                );
            }
        }
    }

    #[test]
    fn a_kind_without_a_probe_is_present_and_spawns_nothing() {
        let tools = SystemTools::new();
        let asks = Cell::new(0);
        for kind in [SourceKind::Direct, SourceKind::WindowsFeature] {
            let ask = || {
                asks.set(asks.get() + 1);
                false
            };
            assert!(tools.is_present_with(kind, ask, ask));
        }
        assert_eq!(asks.get(), 0);
    }

    #[test]
    fn winget_and_the_store_ask_once_between_them() {
        let tools = SystemTools::new();
        let asks = Cell::new(0);
        let absent = || {
            asks.set(asks.get() + 1);
            false
        };
        assert!(!tools.is_present_with(SourceKind::Winget, absent, || true));
        assert!(!tools.is_present_with(SourceKind::Store, absent, || true));
        assert!(!tools.is_present_with(SourceKind::Winget, absent, || true));
        assert_eq!(asks.get(), 1);
    }

    #[test]
    fn chocolatey_is_reported_absent_when_its_own_probe_says_so() {
        let tools = SystemTools::new();
        let asks = Cell::new(0);
        let absent = || {
            asks.set(asks.get() + 1);
            false
        };
        assert!(
            !tools.is_present_with(SourceKind::Chocolatey, || true, absent),
            "a Chocolatey source must be refused when choco.exe is not found"
        );
        assert!(!tools.is_present_with(SourceKind::Chocolatey, || true, absent));
        assert_eq!(asks.get(), 1, "the answer is remembered after one ask");
    }

    #[test]
    fn chocolatey_and_winget_are_probed_independently() {
        let tools = SystemTools::new();
        assert!(tools.is_present_with(SourceKind::Winget, || true, || false));
        assert!(!tools.is_present_with(SourceKind::Chocolatey, || true, || false));
    }
}
