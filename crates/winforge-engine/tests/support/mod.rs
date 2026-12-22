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

//! Shared test support: a fake inventory, a fake driver and small builders.
//!
//! Nothing here touches the registry, the network or a real installer.

#![allow(
    dead_code,
    reason = "each integration test uses a different part of this module"
)]

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use winforge_core::app::{Application, Dependency, DependencyKind, Environment};
use winforge_core::detection::{
    DetectionFailure, DetectionOutcome, DetectionRule, FileCandidate, InstallScope,
    InstalledPackage, Inventory, PathRoot, RegistryView,
};
use winforge_core::ids::{AppId, Category, Priority};
use winforge_core::install::{ExitClass, InstallSpec, InstallerFamily};
use winforge_core::plan::{Operation, OperationReason, Plan, PlanId, WhatRan};
use winforge_core::source::{DirectSource, SourceKind, SourceSpec, UrlResolver};
use winforge_core::version::Version;
use winforge_engine::drivers::{DriverReport, InstallDriver, InstallRequest, UninstallRequest};
use winforge_engine::error::{EngineError, Result};

/// The key a detection rule is scripted under: the path of its first candidate.
fn rule_key(rule: &DetectionRule) -> String {
    match rule {
        DetectionRule::File { candidates } => candidates
            .first()
            .map(|candidate| candidate.path.clone())
            .unwrap_or_default(),
        // Every rule kind but a file collapses onto one empty key, `DetectionRule::Unknown`
        // included, which therefore shares a script with four other kinds.
        _ => String::new(),
    }
}

#[derive(Default)]
struct InventoryState {
    scripts: RefCell<HashMap<String, VecDeque<DetectionOutcome>>>,
    packages: RefCell<Vec<InstalledPackage>>,
    evaluations: RefCell<HashMap<String, usize>>,
}

/// An inventory whose answers are written in advance.
///
/// Each application has a queue of detection outcomes. Every evaluation takes the next one
/// and the last one stays, so a script `[Absent, Present]` reads "absent the first time,
/// present from then on". An application with no script is absent. Clones share their
/// state, so a fake driver can change the computer the executor then looks at.
#[derive(Clone, Default)]
pub struct FakeInventory {
    state: Rc<InventoryState>,
}

impl FakeInventory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn script(&self, id: &str, outcomes: Vec<DetectionOutcome>) {
        self.state
            .scripts
            .borrow_mut()
            .insert(detection_path(id), outcomes.into());
    }

    pub fn evaluations_of(&self, id: &str) -> usize {
        self.state
            .evaluations
            .borrow()
            .get(&detection_path(id))
            .copied()
            .unwrap_or(0)
    }

    pub fn register(&self, package: InstalledPackage) {
        self.state.packages.borrow_mut().push(package);
    }
}

impl Inventory for FakeInventory {
    type Error = std::io::Error;

    fn evaluate(&self, rule: &DetectionRule) -> std::result::Result<DetectionOutcome, Self::Error> {
        // Test double only: a rule kind or a hive scope this double does not model, such as
        // `DetectionRule::Unknown`, is answered `Absent` here, while production refuses it. A
        // future test that gives an application such a rule would see the engine plan an install,
        // which is the exact failure the fallback exists to prevent.
        let key = rule_key(rule);
        *self
            .state
            .evaluations
            .borrow_mut()
            .entry(key.clone())
            .or_default() += 1;
        let mut scripts = self.state.scripts.borrow_mut();
        let Some(queue) = scripts.get_mut(&key) else {
            return Ok(DetectionOutcome::Absent);
        };
        if queue.len() > 1 {
            Ok(queue.pop_front().unwrap_or(DetectionOutcome::Absent))
        } else {
            Ok(queue.front().cloned().unwrap_or(DetectionOutcome::Absent))
        }
    }

    fn installed_packages(&self) -> std::result::Result<Vec<InstalledPackage>, Self::Error> {
        Ok(self.state.packages.borrow().clone())
    }
}

pub fn present(version: &str) -> DetectionOutcome {
    DetectionOutcome::Present {
        version: Some(Version::parse(version)),
    }
}

pub fn detection_path(id: &str) -> String {
    format!("{id}\\{id}.exe")
}

pub fn app_id(id: &str) -> AppId {
    AppId::new(id).unwrap()
}

/// An application with one winget source, detected by one file.
pub fn application(id: &str, priority: u16) -> Application {
    Application {
        format: None,
        id: app_id(id),
        name: id.to_owned(),
        category: Category::new("utility").unwrap(),
        description: format!("The {id} application."),
        homepage: None,
        sources: vec![SourceSpec::Winget {
            id: format!("Example.{id}"),
        }],
        detection: DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: detection_path(id),
                read_version: true,
            }],
        },
        install: InstallSpec::default(),
        priority: Priority::new(priority).unwrap(),
        default_required: false,
        tags: Vec::new(),
        dependencies: Vec::new(),
        environment_restrictions: Vec::new(),
        known_issues: Vec::new(),
        maintainer_notes: Vec::new(),
        preferred_update_source: None,
        last_verified: None,
        verified: false,
    }
}

pub fn requires(application: &mut Application, other: &str) {
    application.dependencies.push(Dependency {
        app_id: app_id(other),
        kind: DependencyKind::Required,
        min_version: None,
        reason: format!("{other} is needed"),
    });
}

pub fn direct_source(url: &str) -> SourceSpec {
    SourceSpec::Direct(DirectSource {
        url: url.to_owned(),
        resolver: UrlResolver::Static,
        sha256: None,
        expected_publisher: None,
        file_name: None,
    })
}

pub fn with_family(mut application: Application, family: InstallerFamily) -> Application {
    application.install.family = family;
    application
}

pub fn operation(application: &Application, source: SourceKind) -> Operation {
    Operation {
        app_id: application.id.clone(),
        app_name: application.name.clone(),
        kind: winforge_core::plan::OperationKind::Install,
        offered: None,
        source,
        source_identifier: match source {
            SourceKind::Direct => "https://example.com/setup.exe".to_owned(),
            _ => format!("Example.{}", application.id),
        },
        priority: application.priority,
        requires_elevation: false,
        per_user: false,
        reason: OperationReason::Requested,
    }
}

pub fn plan_of(operations: Vec<Operation>) -> Plan {
    let created_at = jiff::Timestamp::now();
    Plan {
        id: PlanId::from_text("20261202T210000Z"),
        created_at,
        environment: Environment::PhysicalMachine,
        operations,
        skipped: Vec::new(),
    }
}

pub fn registered(key: &str, name: &str, product_code: Option<&str>) -> InstalledPackage {
    InstalledPackage {
        key: key.to_owned(),
        display_name: name.to_owned(),
        display_version: None,
        publisher: None,
        uninstall_string: Some("unins000.exe".to_owned()),
        quiet_uninstall_string: None,
        msi_product_code: product_code.map(str::to_owned),
        upgrade_code: None,
        install_location: None,
        scope: InstallScope::Machine,
        view: RegistryView::Bits64,
    }
}

/// What a fake driver was asked, shared with the test that built it.
#[derive(Default)]
pub struct DriverLog {
    pub installs: RefCell<Vec<String>>,
    pub upgrades: RefCell<Vec<String>>,
    pub uninstalls: RefCell<Vec<String>>,
    /// Whether each uninstall was told that the run is elevated, in the same order.
    pub uninstalls_elevated: RefCell<Vec<bool>>,
}

type Reaction = Box<dyn Fn(&InstallRequest<'_>)>;

/// A driver that answers from a script instead of running anything.
pub struct FakeDriver {
    kinds: Vec<SourceKind>,
    replies: RefCell<HashMap<String, VecDeque<Result<DriverReport>>>>,
    default_reply: DriverReport,
    uninstall_reply: Option<DriverReport>,
    log: Rc<DriverLog>,
    reaction: Option<Reaction>,
}

impl FakeDriver {
    pub fn new(kinds: &[SourceKind]) -> (Self, Rc<DriverLog>) {
        let log = Rc::new(DriverLog::default());
        let driver = Self {
            kinds: kinds.to_vec(),
            replies: RefCell::new(HashMap::new()),
            default_reply: report(0, ExitClass::Reported),
            uninstall_reply: None,
            log: Rc::clone(&log),
            reaction: None,
        };
        (driver, log)
    }

    /// Queues what the installation of `id` answers. The last reply stays.
    pub fn reply(&self, id: &str, replies: Vec<Result<DriverReport>>) {
        self.replies
            .borrow_mut()
            .insert(id.to_owned(), replies.into());
    }

    /// What every removal answers.
    pub fn reply_to_uninstall(&mut self, reply: DriverReport) {
        self.uninstall_reply = Some(reply);
    }

    /// Runs `reaction` whenever an installation is asked for, as an installer would change
    /// the computer.
    pub fn react(&mut self, reaction: impl Fn(&InstallRequest<'_>) + 'static) {
        self.reaction = Some(Box::new(reaction));
    }
}

pub fn report(exit_code: i32, class: ExitClass) -> DriverReport {
    DriverReport {
        exit_code,
        class,
        what_ran: WhatRan::DownloadedInstaller,
    }
}

pub fn boxed(driver: FakeDriver) -> Box<dyn InstallDriver> {
    Box::new(driver)
}

impl InstallDriver for FakeDriver {
    fn handles(&self, source: SourceKind) -> bool {
        self.kinds.contains(&source)
    }

    fn install(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        self.log
            .installs
            .borrow_mut()
            .push(request.operation.app_id.to_string());
        self.answer(request)
    }

    fn upgrade(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        self.log
            .upgrades
            .borrow_mut()
            .push(request.operation.app_id.to_string());
        self.answer(request)
    }

    fn uninstall(&self, request: &UninstallRequest<'_>) -> Result<DriverReport> {
        self.log
            .uninstalls
            .borrow_mut()
            .push(request.identifier.to_owned());
        self.log
            .uninstalls_elevated
            .borrow_mut()
            .push(request.elevated);
        Ok(self
            .uninstall_reply
            .clone()
            .unwrap_or_else(|| self.default_reply.clone()))
    }
}

impl FakeDriver {
    fn answer(&self, request: &InstallRequest<'_>) -> Result<DriverReport> {
        let id = request.operation.app_id.to_string();
        if let Some(reaction) = &self.reaction {
            reaction(request);
        }
        let mut replies = self.replies.borrow_mut();
        let Some(queue) = replies.get_mut(&id) else {
            return Ok(self.default_reply.clone());
        };
        let next = if queue.len() > 1 {
            queue.pop_front()
        } else {
            None
        };
        match next.as_ref().or(queue.front()) {
            Some(Ok(report)) => Ok(report.clone()),
            Some(Err(EngineError::ToolMissing { tool })) => {
                Err(EngineError::ToolMissing { tool: *tool })
            }
            Some(Err(EngineError::Timeout { program, seconds })) => Err(EngineError::Timeout {
                program: program.clone(),
                seconds: *seconds,
            }),
            // An operating-system error cannot be cloned, so it is rebuilt from its kind and
            // its message, which is all a cause keeps of it.
            Some(Err(EngineError::Spawn { program, source })) => Err(EngineError::Spawn {
                program: program.clone(),
                source: std::io::Error::new(source.kind(), source.to_string()),
            }),
            Some(Err(error)) => Err(EngineError::Inventory(error.to_string())),
            None => Ok(self.default_reply.clone()),
        }
    }
}

/// An inventory whose every lookup fails, and which types that failure itself.
pub struct FailingInventory;

impl Inventory for FailingInventory {
    type Error = std::io::Error;

    fn evaluate(
        &self,
        _rule: &DetectionRule,
    ) -> std::result::Result<DetectionOutcome, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn installed_packages(&self) -> std::result::Result<Vec<InstalledPackage>, Self::Error> {
        Err(std::io::Error::other("the lookup broke"))
    }

    fn failure(_error: &Self::Error) -> DetectionFailure {
        DetectionFailure::MissingEnvironment {
            variable: "ProgramData".to_owned(),
        }
    }
}
