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

//! Shared test support: a fake computer, a fake installer, and a window to draw in.
//!
//! Nothing here installs software, reads `HKLM` or reaches the network. The fake inventory
//! answers from a table of what is "installed", the fake driver changes that table when it is
//! asked to install, and the executor then looks at the table exactly as it would look at the
//! registry.

#![allow(
    dead_code,
    reason = "each integration test uses a different part of this module"
)]

pub mod contrast;
pub mod screen;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use iced::{Element, Rectangle, Settings, Size};
use iced_test::selector::Candidate;
use iced_test::simulator::Simulator;
use winforge_core::app::{Application, Dependency, DependencyKind, Environment};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{
    DetectionOutcome, DetectionRule, FileCandidate, InstalledPackage, Inventory, PathRoot,
};
use winforge_core::ids::{AppId, Category, Priority};
use winforge_core::install::{ExitClass, InstallSpec};
use winforge_core::plan::{OperationKind, Plan, WhatRan};
use winforge_core::source::SourceSpec;
use winforge_core::version::Version;
use winforge_engine::drivers::{
    DriverReport, DriverSet, InstallDriver, InstallRequest, UninstallRequest,
};
use winforge_engine::error::Result as EngineResult;
use winforge_engine::executor::ExecutorOptions;
use winforge_engine::{
    EngineCause, MissingTool, Offer, Offers, ToolProbe, UpdateCheckError, UpdateSource,
    missing_tools, winget_identifier,
};
use winforge_gui::app::{App, Config, Message, Paths, Work};
use winforge_gui::machine::{
    Machine, Presence, RunJob, ShellFailure, UpdatePlan, detect_all, plan_with, update_plan_with,
};
use winforge_gui::preferences::Opening;
use winforge_gui::room::Room;
use winforge_gui::system::Look;
use winforge_gui::widgets::{CURRENT_MARK, MARK_GAP};
use winforge_gui::worker::{self, RunEnd, RunEvent};

/// The text of an application's key in the fake computer: its detection rule, however it is
/// written.
pub fn key_of(rule: &DetectionRule) -> String {
    format!("{rule:?}")
}

#[derive(Default)]
pub struct Computer {
    /// What is installed, by detection key, with the version.
    pub installed: HashMap<String, Option<Version>>,
}

/// A computer whose answers are written in advance. See the module documentation.
pub struct FakeMachine {
    pub elevated: bool,
    computer: Arc<Mutex<Computer>>,
    failing: Mutex<HashSet<AppId>>,
    restart_on: Mutex<Option<AppId>>,
    restart_needed_on: Mutex<Option<AppId>>,
    user_only: Mutex<HashSet<AppId>>,
    pub opened: Mutex<Vec<PathBuf>>,
    pub relaunched: Mutex<Vec<(PathBuf, String)>>,
    /// The kind of plan each relaunch announced, in the order of [`FakeMachine::relaunched`].
    pub relaunched_kinds: Mutex<Vec<OperationKind>>,
    /// The look each relaunch passed on, in the order of [`FakeMachine::relaunched`].
    pub relaunched_looks: Mutex<Vec<Look>>,
    /// What winget offers, by winget identifier: the version it sees installed and the one it
    /// offers.
    offers: Mutex<BTreeMap<String, (String, String)>>,
    /// The version an update moves an application to, by detection key.
    upgrades: Mutex<HashMap<String, Version>>,
    /// Whether the check for updates cannot be made, and why.
    check_failure: Mutex<Option<UpdateCheckError>>,
    /// The applications whose update runs and does not move the version.
    stuck: Mutex<HashSet<AppId>>,
    /// How many times winget was asked what has a newer version.
    pub update_asks: Mutex<usize>,
    pub open_error: Mutex<Option<String>>,
    /// Why the elevation prompt is refused, when it is.
    pub relaunch_error: Mutex<Option<String>>,
    /// The web addresses the window asked to open, in order.
    pub opened_urls: Mutex<Vec<String>>,
    absent_tools: Mutex<HashSet<&'static str>>,
    /// How many times the window asked about tools.
    pub tool_asks: Mutex<usize>,
}

/// A tool probe that answers from the fake computer's list of absent tools.
struct FakeTools(HashSet<&'static str>);

impl ToolProbe for FakeTools {
    fn is_present(&self, kind: winforge_core::source::SourceKind) -> bool {
        winforge_engine::tool_name(kind).is_none_or(|tool| !self.0.contains(tool))
    }
}

impl FakeMachine {
    pub fn new() -> Self {
        Self {
            elevated: true,
            computer: Arc::new(Mutex::new(Computer::default())),
            failing: Mutex::new(HashSet::new()),
            restart_on: Mutex::new(None),
            restart_needed_on: Mutex::new(None),
            user_only: Mutex::new(HashSet::new()),
            opened: Mutex::new(Vec::new()),
            relaunched: Mutex::new(Vec::new()),
            relaunched_kinds: Mutex::new(Vec::new()),
            relaunched_looks: Mutex::new(Vec::new()),
            offers: Mutex::new(BTreeMap::new()),
            upgrades: Mutex::new(HashMap::new()),
            check_failure: Mutex::new(None),
            stuck: Mutex::new(HashSet::new()),
            update_asks: Mutex::new(0),
            open_error: Mutex::new(None),
            relaunch_error: Mutex::new(None),
            opened_urls: Mutex::new(Vec::new()),
            absent_tools: Mutex::new(HashSet::new()),
            tool_asks: Mutex::new(0),
        }
    }

    /// Declares `application` installed, at `version`.
    pub fn install(&self, application: &Application, version: &str) {
        self.computer.lock().unwrap().installed.insert(
            key_of(&application.detection),
            Some(Version::parse(version)),
        );
    }

    /// Makes winget offer `available` for `application`, which it sees installed at
    /// `installed`, and makes an update of it move the installed version there.
    pub fn offer(&self, application: &Application, installed: &str, available: &str) {
        let identifier = winget_identifier(application).expect("a winget source");
        self.offers.lock().unwrap().insert(
            identifier.to_owned(),
            (installed.to_owned(), available.to_owned()),
        );
        self.upgrades
            .lock()
            .unwrap()
            .insert(key_of(&application.detection), Version::parse(available));
    }

    /// Makes the check for updates fail, as it does on a computer with no winget.
    pub fn fail_check(&self) {
        *self.check_failure.lock().unwrap() = Some(UpdateCheckError::WingetMissing);
    }

    /// Makes the check for updates fail because winget ended with `exit_code`.
    pub fn fail_check_with_exit(&self, exit_code: i32) {
        *self.check_failure.lock().unwrap() = Some(UpdateCheckError::SourceFailed { exit_code });
    }

    /// Makes the update of `id` run and leave the version where it was.
    pub fn stuck(&self, id: &str) {
        self.stuck.lock().unwrap().insert(app_id(id));
    }

    /// Declares the tool named `tool` (for example "winget") absent from this computer. Every
    /// tool is present until this is called.
    pub fn lack_tool(&self, tool: &'static str) {
        self.absent_tools.lock().unwrap().insert(tool);
    }

    /// Makes the installer of `id` fail.
    pub fn fail(&self, id: &str) {
        self.failing.lock().unwrap().insert(app_id(id));
    }

    /// Makes the installer of `id` start a restart.
    pub fn restart_on(&self, id: &str) {
        *self.restart_on.lock().unwrap() = Some(app_id(id));
    }

    /// Makes the installer of `id` report that a restart is pending, without starting one.
    pub fn restart_needed_on(&self, id: &str) {
        *self.restart_needed_on.lock().unwrap() = Some(app_id(id));
    }

    /// Makes the plan built for `id` say that its operation does not need elevation, as an
    /// update of an application that lives under the user profile does.
    pub fn user_only(&self, id: &str) {
        self.user_only.lock().unwrap().insert(app_id(id));
    }

    fn inventory(&self) -> FakeInventory {
        FakeInventory {
            computer: Arc::clone(&self.computer),
        }
    }

    fn drivers(&self) -> DriverSet {
        let mut drivers = DriverSet::new();
        drivers.push(Box::new(FakeDriver {
            computer: Arc::clone(&self.computer),
            failing: self.failing.lock().unwrap().clone(),
            restart_on: self.restart_on.lock().unwrap().clone(),
            restart_needed_on: self.restart_needed_on.lock().unwrap().clone(),
            upgrades: self.upgrades.lock().unwrap().clone(),
            stuck: self.stuck.lock().unwrap().clone(),
        }));
        drivers
    }

    pub fn options(&self) -> ExecutorOptions {
        ExecutorOptions {
            elevated: self.elevated,
            install_timeout: Duration::from_secs(1),
            detection_timeout: Duration::from_millis(20),
            detection_interval: Duration::from_millis(1),
            update_settle_timeout: Duration::from_millis(20),
            already_running_retries: 0,
            already_running_delay: Duration::ZERO,
        }
    }
}

impl Machine for FakeMachine {
    fn environment(&self) -> Environment {
        Environment::PhysicalMachine
    }

    fn is_elevated(&self) -> bool {
        self.elevated
    }

    fn detect(&self, catalog: &Catalog) -> BTreeMap<AppId, Presence> {
        detect_all(catalog, &self.inventory())
    }

    fn build_plan(&self, catalog: &Catalog, selection: &[AppId]) -> Result<Plan, EngineCause> {
        let mut plan = plan_with(catalog, selection, &self.inventory(), self.environment())?;
        let user_only = self.user_only.lock().unwrap();
        for operation in &mut plan.operations {
            if user_only.contains(&operation.app_id) {
                operation.requires_elevation = false;
            }
        }
        drop(user_only);
        Ok(plan)
    }

    fn plan_updates(&self, catalog: &Catalog, wanted: &[AppId]) -> Result<UpdatePlan, EngineCause> {
        *self.update_asks.lock().unwrap() += 1;
        let source = FakeUpdates {
            offers: self.offers.lock().unwrap().clone(),
            failure: self.check_failure.lock().unwrap().clone(),
        };
        let mut planned = update_plan_with(
            catalog,
            wanted,
            &self.inventory(),
            &source,
            self.environment(),
        )?;
        let user_only = self.user_only.lock().unwrap();
        for operation in &mut planned.plan.operations {
            if user_only.contains(&operation.app_id) {
                operation.requires_elevation = false;
            }
        }
        drop(user_only);
        Ok(planned)
    }

    fn missing_tools(&self, plan: &Plan) -> Vec<MissingTool> {
        *self.tool_asks.lock().unwrap() += 1;
        missing_tools(&FakeTools(self.absent_tools.lock().unwrap().clone()), plan)
    }

    fn run_saving(
        &self,
        job: &RunJob,
        cancel: &AtomicBool,
        save_remaining: &AtomicBool,
        emit: &(dyn Fn(RunEvent) + Sync),
    ) -> RunEnd {
        worker::execute_saving(
            &self.inventory(),
            &self.drivers(),
            &self.options(),
            job,
            &worker::Flags {
                cancel,
                save_remaining,
            },
            emit,
        )
    }

    fn open(&self, path: &Path) -> Result<(), ShellFailure> {
        if let Some(error) = self.open_error.lock().unwrap().clone() {
            return Err(ShellFailure::Refused { detail: error });
        }
        self.opened.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }

    fn open_url(&self, url: &str) -> Result<(), ShellFailure> {
        if let Some(error) = self.open_error.lock().unwrap().clone() {
            return Err(ShellFailure::Refused { detail: error });
        }
        self.opened_urls.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn relaunch_elevated(
        &self,
        profile: &Path,
        digest: &str,
        kind: OperationKind,
        look: Look,
    ) -> Result<(), ShellFailure> {
        if let Some(error) = self.relaunch_error.lock().unwrap().clone() {
            return Err(ShellFailure::Refused { detail: error });
        }
        self.relaunched
            .lock()
            .unwrap()
            .push((profile.to_path_buf(), digest.to_owned()));
        self.relaunched_kinds.lock().unwrap().push(kind);
        self.relaunched_looks.lock().unwrap().push(look);
        Ok(())
    }
}

/// The update source of the fake computer: what winget offers, or why it cannot answer.
struct FakeUpdates {
    offers: BTreeMap<String, (String, String)>,
    failure: Option<UpdateCheckError>,
}

impl UpdateSource for FakeUpdates {
    fn offers(&self, wanted: &BTreeSet<String>) -> Result<Offers, UpdateCheckError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let mut offers = Offers::default();
        for (identifier, (installed, available)) in &self.offers {
            if wanted.contains(identifier) {
                offers = offers.with_offer(
                    identifier.clone(),
                    Offer {
                        installed: Version::parse(installed),
                        available: Version::parse(available),
                        from_winget_source: true,
                    },
                );
            }
        }
        Ok(offers)
    }
}

pub struct FakeInventory {
    computer: Arc<Mutex<Computer>>,
}

impl Inventory for FakeInventory {
    type Error = std::io::Error;

    fn evaluate(&self, rule: &DetectionRule) -> Result<DetectionOutcome, Self::Error> {
        if let Some(obstacle) = rule.obstacle() {
            return Ok(DetectionOutcome::Unsupported { reason: obstacle });
        }
        let computer = self.computer.lock().unwrap();
        Ok(computer
            .installed
            .get(&key_of(rule))
            .map_or(DetectionOutcome::Absent, |version| {
                DetectionOutcome::Present {
                    version: version.clone(),
                }
            }))
    }

    fn installed_packages(&self) -> Result<Vec<InstalledPackage>, Self::Error> {
        Ok(Vec::new())
    }
}

pub struct FakeDriver {
    computer: Arc<Mutex<Computer>>,
    failing: HashSet<AppId>,
    restart_on: Option<AppId>,
    restart_needed_on: Option<AppId>,
    upgrades: HashMap<String, Version>,
    stuck: HashSet<AppId>,
}

impl InstallDriver for FakeDriver {
    fn handles(&self, _source: winforge_core::source::SourceKind) -> bool {
        true
    }

    fn install(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        let id = &request.operation.app_id;
        if self.failing.contains(id) {
            return Ok(DriverReport {
                exit_code: 1603,
                class: ExitClass::Failed,
                what_ran: WhatRan::DownloadedInstaller,
            });
        }
        self.computer.lock().unwrap().installed.insert(
            key_of(&request.application.detection),
            Some(Version::parse("1.0.0")),
        );
        if self.restart_on.as_ref() == Some(id) {
            return Ok(DriverReport {
                exit_code: 1641,
                class: ExitClass::RebootInitiated,
                what_ran: WhatRan::DownloadedInstaller,
            });
        }
        if self.restart_needed_on.as_ref() == Some(id) {
            return Ok(DriverReport {
                exit_code: 3010,
                class: ExitClass::RebootRequired,
                what_ran: WhatRan::DownloadedInstaller,
            });
        }
        Ok(DriverReport {
            exit_code: 0,
            class: ExitClass::Reported,
            what_ran: WhatRan::DownloadedInstaller,
        })
    }

    fn upgrade(&self, request: &InstallRequest<'_>) -> EngineResult<DriverReport> {
        let id = &request.operation.app_id;
        let key = key_of(&request.application.detection);
        if !self.failing.contains(id)
            && !self.stuck.contains(id)
            && let Some(version) = self.upgrades.get(&key)
        {
            self.computer
                .lock()
                .unwrap()
                .installed
                .insert(key, Some(version.clone()));
        }
        let (exit_code, class) = if self.failing.contains(id) {
            (1603, ExitClass::Failed)
        } else {
            (0, ExitClass::Reported)
        };
        Ok(DriverReport {
            exit_code,
            class,
            what_ran: WhatRan::Winget,
        })
    }

    fn uninstall(&self, _request: &UninstallRequest<'_>) -> EngineResult<DriverReport> {
        Ok(DriverReport {
            exit_code: 0,
            class: ExitClass::Reported,
            what_ran: WhatRan::Winget,
        })
    }
}

pub fn app_id(id: &str) -> AppId {
    AppId::new(id).unwrap()
}

/// An application with one winget source, detected by one file.
pub fn application(id: &str, name: &str, category: &str, priority: u16) -> Application {
    Application {
        format: None,
        id: app_id(id),
        name: name.to_owned(),
        category: Category::new(category).unwrap(),
        description: format!("The {name} application"),
        homepage: None,
        sources: vec![SourceSpec::Winget {
            id: format!("Example.{id}"),
        }],
        detection: DetectionRule::File {
            candidates: vec![FileCandidate {
                root: PathRoot::ProgramFiles,
                path: format!("{id}\\{id}.exe"),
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

/// Makes `application` need `other`, for `reason`.
pub fn requires(application: &mut Application, other: &str, reason: &str) {
    application.dependencies.push(Dependency {
        app_id: app_id(other),
        kind: DependencyKind::Required,
        min_version: None,
        reason: reason.to_owned(),
    });
}

/// A catalog of exactly `applications`.
pub fn catalog_of(applications: Vec<Application>) -> Catalog {
    let mut catalog = Catalog::new("test");
    for application in applications {
        catalog.insert_application(application).unwrap();
    }
    catalog
}

/// The window's configuration over `catalog`, with every folder under `root`.
pub fn config(
    machine: Arc<FakeMachine>,
    catalog: Catalog,
    root: &Path,
    executable_dir: Option<PathBuf>,
    work: Work,
) -> Config {
    Config {
        machine,
        catalog: Arc::new(catalog),
        paths: Paths::under(root),
        executable_dir,
        profile_argument: None,
        approved_digest: None,
        update: false,
        opening: Opening::default(),
        work,
    }
}

/// Starts the window in English: the texts these tests look for are English.
pub fn app_with(config: Config) -> App {
    winforge_gui::i18n::use_language("en");
    let (app, _task) = App::new(config);
    app
}

/// Feeds `messages` to `app`, one after another.
pub fn feed(app: &mut App, messages: impl IntoIterator<Item = Message>) {
    for message in messages {
        let _task = app.update(message);
    }
}

/// One test at a time renders in a test binary: renderers made on several test threads at once
/// have ended whole test binaries in other projects of this author.
static RENDERING: Mutex<()> = Mutex::new(());

/// Takes the turn to render, for a test that makes a renderer of its own. [`draw`] takes it
/// too, so it must not be called while the turn is held.
pub fn rendering_turn() -> MutexGuard<'static, ()> {
    RENDERING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A simulator holding the turn to render until it is dropped.
pub struct Drawn<'a> {
    // Declared first: dropped, with its renderer, before the turn is given back.
    ui: Simulator<'a, Message>,
    /// The size the window is drawn at, which says which of its forms it has.
    size: Size,
    _turn: MutexGuard<'static, ()>,
}

impl<'a> Deref for Drawn<'a> {
    type Target = Simulator<'a, Message>;

    fn deref(&self) -> &Self::Target {
        &self.ui
    }
}

impl DerefMut for Drawn<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ui
    }
}

impl Drawn<'_> {
    /// The messages the window sent, the turn given back.
    pub fn into_messages(self) -> Vec<Message> {
        let Drawn { ui, _turn, .. } = self;
        ui.into_messages().collect()
    }

    /// The width of the list of places of the form drawn.
    pub fn places_width(&self) -> f32 {
        Room::of(self.size).places_width()
    }
}

/// The window of `app`, drawn at `size`.
pub fn draw(app: &App, size: Size) -> Drawn<'_> {
    let turn = rendering_turn();
    let element: Element<'_, Message> = app.view();
    Drawn {
        ui: Simulator::with_size(Settings::default(), size, element),
        size,
        _turn: turn,
    }
}

/// A window tall and wide enough for a long list.
pub const WINDOW: Size = Size::new(1100.0, 900.0);

/// Whether the text `label` is drawn anywhere in the window.
pub fn shows(ui: &mut Drawn<'_>, label: &str) -> bool {
    ui.find(label).is_ok()
}

/// Every piece of text the window draws, with where it sits, in the order the tree is walked.
///
/// A label is found by its words, and `find` returns the first text that has them: two places
/// that read the same are not told apart by it. This lists them all, so that a test can say
/// which one it means.
pub fn texts(ui: &mut Drawn<'_>) -> Vec<(String, Rectangle)> {
    let seen: Arc<Mutex<Vec<(String, Rectangle)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    // A selector that never selects walks the whole tree, and keeps what it passes on the way.
    let _ = ui.find(move |candidate: Candidate<'_>| -> Option<()> {
        if let Candidate::Text {
            bounds, content, ..
        } = candidate
        {
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((content.to_owned(), bounds));
        }
        None
    });
    seen.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Whether the text `label` is drawn in the page, to the right of the list of places, where the
/// list of places also says "Plan" and "Result".
pub fn shows_on_the_page(ui: &mut Drawn<'_>, label: &str) -> bool {
    let places = ui.places_width();
    texts(ui)
        .iter()
        .any(|(content, bounds)| content == label && bounds.x >= places)
}

/// Whether the text `label` is drawn in the list of places on the left.
pub fn shows_in_the_places(ui: &mut Drawn<'_>, label: &str) -> bool {
    let places = ui.places_width();
    texts(ui)
        .iter()
        .any(|(content, bounds)| content == label && bounds.x < places)
}

/// The labels of the choices the window marks as the current one: each text that has the mark
/// glyph directly in front of it, on its line, in the slot a choice keeps for it. A label that
/// is not marked has nothing in front of it.
pub fn marked(ui: &mut Drawn<'_>) -> Vec<String> {
    let all = texts(ui);
    let glyph = CURRENT_MARK.to_string();
    let tolerance = 0.5;
    all.iter()
        .filter(|(content, _)| *content == glyph)
        .filter_map(|(_, mark)| {
            all.iter()
                .find(|(content, label)| {
                    *content != glyph
                        && (label.x - (mark.x + mark.width) - MARK_GAP).abs() <= tolerance
                        && mark.center_y() >= label.y
                        && mark.center_y() <= label.y + label.height
                })
                .map(|(content, _)| content.clone())
        })
        .collect()
}

/// Whether the choice labelled `label` is the one marked as current.
///
/// A label read in two places (a profile in the chooser, a category in its list) is marked in
/// at most one of them, and the list of places marks its own current entry too: asking by the
/// label of the choice keeps a test from reading the wrong mark.
pub fn is_marked(ui: &mut Drawn<'_>, label: &str) -> bool {
    marked(ui).iter().any(|marked_label| marked_label == label)
}

/// What the window must never say about an update run, whichever way it ends: the
/// installation vocabulary, as phrases rather than the stem "install". The stem also belongs to
/// legitimate statements of state ("it is not installed, so there is nothing to update"), and a
/// guard that refuses those would be loosened until it guarded nothing. The phrases are the
/// install page's own: its group headings, its summary and its restart banner.
///
/// The command line keeps its own list in `crates/winforge-cli/tests/cli.rs`: the two crates do
/// not share a test support module, and a third crate to hold two short lists would cost more
/// than the duplication it removes.
pub const INSTALL_WORDS: [&str; 8] = [
    "Not installed (",
    "Installed (",
    "Already present (",
    "already present,",
    "some installations",
    "Installing",
    "to install",
    "finish installing",
];

/// The French of [`INSTALL_WORDS`].
pub const INSTALL_WORDS_FR: [&str; 8] = [
    "Non installées (",
    "Installées (",
    "Déjà présentes (",
    "déjà présente",
    "certaines installations",
    "Installation de",
    "à installer",
    "terminer l'installation",
];

/// What the plan and the progress of an update must never say, in either language: the stem
/// of every installation word, which the English and the French share ("install",
/// "installation", "installer", "installée"), in lower case and as the first letter of a
/// sentence. The update pages have no legitimate use for it: a statement of state such as "not
/// installed" is folded into a count line worded without it.
pub const UPDATE_PAGE_FORBIDDEN: [&str; 2] = ["install", "Install"];

/// The first text drawn in the window that contains one of `words`, if there is one.
pub fn text_containing_any(ui: &mut Drawn<'_>, words: &[&str]) -> Option<String> {
    text_containing_any_except(ui, words, &[])
}

/// Like [`text_containing_any`], but a text that is exactly one of `allowed` is not looked at:
/// it is a sentence that names a state and is right to hold a word.
pub fn text_containing_any_except(
    ui: &mut Drawn<'_>,
    words: &[&str],
    allowed: &[&str],
) -> Option<String> {
    use iced_test::selector::Candidate;

    let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let allowed: Vec<String> = allowed.iter().map(|text| (*text).to_owned()).collect();
    ui.find(move |candidate: Candidate<'_>| match candidate {
        Candidate::Text { content, .. }
            if words.iter().any(|word| content.contains(word))
                && !allowed.iter().any(|text| text == content) =>
        {
            Some(content.to_owned())
        }
        _ => None,
    })
    .ok()
}
