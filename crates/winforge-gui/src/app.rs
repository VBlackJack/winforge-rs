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

//! The state of the window and what changes it.
//!
//! One [`App`] holds everything: the selection, what detection found, the plan, the run in
//! progress and the receipt it left. [`App::update`] is the only place that changes it, and
//! the only place that starts work, which it always starts off the window thread.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use iced::futures::StreamExt;
use iced::widget::operation;
use iced::{Subscription, Task, Theme, event, keyboard, window};
use winforge_core::app::Application;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::hosts::shipped_download_hosts;
use winforge_core::ids::{AppId, Category, ProfileName};
use winforge_core::plan::{Operation, OperationKind, OperationOutcome, Plan, PlanId, ResumeState};
use winforge_core::preferences::{PREFERENCES_FILE, WindowLanguage, WindowTheme};
use winforge_core::receipt::{RECEIPT_FORMAT, Receipt};
use winforge_core::source::SourceKind;
use winforge_engine::download::{DownloadEvent, DownloadOptions};
use winforge_engine::executor::ProgressEvent;
use winforge_engine::profile_store::{
    ProfileStore, StoreError, StoredState, Taken, default_location, flat_profile, reticked_profile,
};
use winforge_engine::receipts::{catalog_in_saved_order, mark_resume_taken_up, scan_resumes};
use winforge_engine::{
    EngineCause, MissingTool, RunLockError, acquire_run_lock, discard_plan_downloads, plan_digest,
    plan_kind,
};

use crate::close::Closing;
use crate::i18n::current_language;
use crate::launch::{
    Banner, ElevationFailure, ForgetFailure, Launch, is_relay_copy, update_honoured,
};
use crate::machine::{Machine, Presence, RunJob, ShellFailure, UpdateCheck, UpdatePlan};
use crate::model::{
    Availability, ProfileChoice, ProfileOrigin, StoreFailure, availability, resolve_in,
    save_failure_of, shipped_profiles, user_profiles,
};
use crate::preferences::{Choices, Opening};
use crate::scroll::{self, ScrollKey, Seen};
use crate::system::Look;
use crate::view_applications;
use crate::worker::{AbortCause, EndKind, RunEnd, RunEvent, spawn_blocking, spawn_run_saving};

/// The name of the search field, so that the window can focus it.
///
/// It is also where focus goes when an edit of a profile ends, however it ends: it sits just
/// before the chooser in the tab order, and Enter does nothing in it, so a second quick press
/// cannot clear the ticks, which it would on "None (untick all)".
pub const SEARCH_FIELD: &str = "applications-search";

/// The name of the scrolling list of places on the left.
pub const NAVIGATION_LIST: &str = "navigation-list";

/// The name of the scrolling list of applications, so that the window can scroll it.
pub const APPLICATIONS_LIST: &str = "applications-list";

/// The name of what a tight window holds above the applications, inside their list.
pub const APPLICATIONS_HEAD: &str = "applications-head";

/// The name of the rows of the applications, inside their list.
pub const APPLICATIONS_ROWS: &str = "applications-rows";

/// The name of the folded categories of a tight window, button and chips together.
pub const APPLICATIONS_CATEGORIES: &str = "applications-categories";

/// The name of the button that opens the folded categories.
pub const CATEGORY_BUTTON: &str = "applications-category";

/// The name of the scrolling list of the plan, so that the window can scroll it.
pub const PLAN_LIST: &str = "plan-list";

/// The name of the button that starts the run, the primary control of the plan.
pub const PLAN_START: &str = "plan-start";

/// The name of the button that leaves the plan, which is where focus lands when the plan has
/// nothing to start.
pub const PLAN_BACK: &str = "plan-back";

/// The name of the scrolling list of the rows of a run.
pub const PROGRESS_ROWS: &str = "progress-rows";

/// The name of the scrolling pane of the log of a run.
pub const PROGRESS_LOG: &str = "progress-log";

/// The name of the one control of the run page: Stop while it runs, the inert "stopping"
/// while it stops, the way to the result once it ended. The same name for the three, so that
/// the focus it holds survives from one to the next.
pub const PROGRESS_CONTROL: &str = "progress-control";

/// The name of the scrolling list of the result.
pub const AFTERWARDS_LIST: &str = "afterwards-list";

/// The name of the first button of the result page.
pub const AFTERWARDS_PRIMARY: &str = "afterwards-primary";

/// The name of the scrolling text of the updates page.
pub const UPDATES_PAGE: &str = "updates-page";

/// The name of the button that asks what has a newer version.
pub const UPDATES_CHECK: &str = "updates-check";

/// The name of the scrolling page of the preferences.
pub const PREFERENCES_PAGE: &str = "preferences-page";

/// The name of the choice of the theme in force, which the preferences page opens on.
pub const PREFERENCES_THEME: &str = "preferences-theme";

/// The name of the field a profile name is typed in, so that the window can focus it.
pub const PROFILE_NAME_FIELD: &str = "profile-name";

/// The name of the button that cancels a profile edit, which is where focus goes when a delete
/// is asked for: the safe answer is the one under the keyboard.
pub const PROFILE_CANCEL_BUTTON: &str = "profile-edit-cancel";

/// The number that makes the suggested name of a copy: `<name>-2`.
const COPY_SUFFIX: &str = "-2";

/// The theme of the toolkit that draws `theme`. The Dracula one ships with `iced` and is the
/// palette the author's other products are themed with.
#[must_use]
pub const fn theme_of(theme: WindowTheme) -> Theme {
    match theme {
        WindowTheme::Dracula => Theme::Dracula,
        WindowTheme::Light => Theme::Light,
    }
}

/// How far one zoom step changes the scale of the window.
pub const ZOOM_STEP: f32 = 0.1;
/// The smallest scale the window can be zoomed to.
pub const ZOOM_MIN: f32 = 0.7;
/// The largest scale the window can be zoomed to.
pub const ZOOM_MAX: f32 = 2.0;

/// One of the places in the list on the left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// Choosing applications.
    Applications,
    /// Reading what is about to happen.
    Plan,
    /// Watching it happen.
    Progress,
    /// What it left.
    Afterwards,
    /// Asking what has a newer version.
    Updates,
    /// Choosing the theme and the language.
    Preferences,
}

/// Where the work that must not block the window runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// On threads of their own, reported back through the runtime. The real window.
    Background,
    /// On the calling thread, completed before [`App::update`] returns. Tests use this to
    /// drive the whole interface deterministically with a fake machine.
    Inline,
    /// As [`Work::Inline`], except that a run is only prepared and never started: its row
    /// states and its log change only by the messages the caller sends, which is how a test
    /// looks at the window half way through a run.
    Manual,
}

/// The folders the window reads and writes.
#[derive(Debug, Clone)]
pub struct Paths {
    /// Receipts, resume states and installer logs.
    pub receipts: PathBuf,
    /// Saved profiles: one folder each, holding a `profile.toml`.
    pub profiles: PathBuf,
    /// Where an installer is downloaded to.
    pub downloads: PathBuf,
    /// A scratch folder, for the selection handed to the elevated copy of this program.
    pub scratch: PathBuf,
    /// The preferences file. `None` when Windows gives no folder for it: a preference is
    /// never kept in the temporary folder.
    pub preferences: Option<PathBuf>,
}

impl Paths {
    /// The folders of the person running this program.
    #[must_use]
    pub fn system() -> Self {
        let project = directories::ProjectDirs::from("", "", "WinForge");
        let data = project.as_ref().map_or_else(
            || std::env::temp_dir().join("WinForge"),
            |dirs| dirs.data_local_dir().to_path_buf(),
        );
        // The command line computes the same place through the same function, so the two
        // programs cannot disagree about where the saved profiles are.
        let documents = directories::UserDirs::new()
            .and_then(|dirs| dirs.document_dir().map(Path::to_path_buf));
        let profiles = default_location(documents.as_deref(), &data);
        Self {
            receipts: data.join("receipts"),
            profiles,
            downloads: DownloadOptions::default().work_root,
            scratch: std::env::temp_dir().join("winforge-handoff"),
            preferences: project.map(|dirs| dirs.config_dir().join(PREFERENCES_FILE)),
        }
    }

    /// Every folder under `root`, which is how a test keeps off the real ones.
    #[must_use]
    pub fn under(root: &Path) -> Self {
        Self {
            receipts: root.join("receipts"),
            profiles: root.join("profiles"),
            downloads: root.join("downloads"),
            scratch: root.join("scratch"),
            preferences: Some(root.join("config").join(PREFERENCES_FILE)),
        }
    }
}

/// Everything [`App::new`] is given.
#[derive(Clone)]
pub struct Config {
    /// The computer being driven.
    pub machine: Arc<dyn Machine>,
    /// The catalog the window shows and plans from: in production the shipped one (lib.rs). The
    /// window loads no overlay.
    pub catalog: Arc<Catalog>,
    /// The folders it reads and writes.
    pub paths: Paths,
    /// The folder the executable is in, which is where a portable `profile.toml` is looked
    /// for. It is injected rather than read from the process so that a test can point it at a
    /// folder of its own; `None` means there is no such folder to look in.
    pub executable_dir: Option<PathBuf>,
    /// A profile named on the command line, which opens the window as the portable one does.
    pub profile_argument: Option<PathBuf>,
    /// The digest of the plan the person approved before this copy was started with
    /// administrator permission. It is acted on only together with a profile argument and an
    /// elevated process.
    pub approved_digest: Option<String>,
    /// Whether `--update` was on the command line. It is acted on only together with a profile
    /// argument, an approved digest and an elevated process, so it is the elevated copy of an
    /// update that builds a plan of updates, and nothing else.
    pub update: bool,
    /// The theme and the language the window opens with.
    pub opening: Opening,
    /// Where background work runs.
    pub work: Work,
}

/// Where the plan screen is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanState {
    /// No plan has been asked for.
    None,
    /// The planner is checking what is installed.
    Building,
    /// The plan is ready to read.
    Ready(Arc<Plan>),
    /// The plan could not be built.
    Failed(EngineCause),
}

/// What one application is doing in the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    /// Nothing has happened to it yet.
    Waiting,
    /// Its installer is being downloaded.
    Downloading {
        /// Bytes saved so far.
        done: u64,
        /// The size the server announced, when it did.
        total: Option<u64>,
    },
    /// Its installer is downloaded and waits for its turn to install.
    Downloaded,
    /// Its installer is running. Only one runs at a time.
    Installing,
    /// An installation met another transaction and is being run again.
    Retrying {
        /// Which retry this is.
        attempt: u32,
        /// How many are allowed.
        of: u32,
    },
    /// The installer ended and detection is being polled.
    Checking {
        /// Which poll this is.
        attempt: u32,
    },
    /// It ended, with this outcome.
    Finished(OperationOutcome),
    /// Its download failed, for this cause.
    DownloadFailed(EngineCause),
    /// The run ended before it was attempted.
    NotAttempted,
}

/// One application's row in the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The application.
    pub app_id: AppId,
    /// Its name.
    pub name: String,
    /// The source the plan chose.
    pub source: SourceKind,
    /// What it is doing.
    pub state: RowState,
}

/// A line of the log, kept as data and written out in the language shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogLine {
    /// The run began.
    Started {
        /// How many operations it holds.
        total: usize,
    },
    /// A download began.
    DownloadStarted {
        /// The application's name.
        name: String,
    },
    /// A download ended well.
    DownloadFinished {
        /// The application's name.
        name: String,
        /// Bytes saved.
        bytes: u64,
    },
    /// A download failed.
    DownloadFailed {
        /// The application's name.
        name: String,
        /// Why, as data: the window words it in the language shown.
        cause: EngineCause,
    },
    /// An installation began.
    Installing {
        /// The application's name.
        name: String,
    },
    /// An installation is being run again.
    Retrying {
        /// The application's name.
        name: String,
        /// Which retry.
        attempt: u32,
        /// How many are allowed.
        of: u32,
    },
    /// Detection is being polled.
    Checking {
        /// The application's name.
        name: String,
        /// Which poll.
        attempt: u32,
    },
    /// Something worth a line.
    Notice {
        /// The application's name.
        name: String,
        /// The engine's words.
        message: String,
    },
    /// An operation ended.
    Finished {
        /// The application's name.
        name: String,
        /// What became of it.
        outcome: OperationOutcome,
    },
    /// The run ended.
    Ended(EndKind),
}

/// The run in progress, or the one that just ended.
#[derive(Debug)]
pub struct RunState {
    /// The plan that was carried out.
    pub plan: Arc<Plan>,
    /// One row per operation, in plan order.
    pub rows: Vec<Row>,
    /// How many operations have ended, however they ended.
    pub finished: usize,
    /// What the run said, in order.
    pub log: Vec<LogLine>,
    /// Whether the log pane is open.
    pub log_open: bool,
    /// Set to ask the run to stop after the installation it is in.
    pub cancel: Arc<AtomicBool>,
    /// Whether the user asked to stop.
    pub cancel_requested: bool,
    /// How it ended, once it has.
    pub end: Option<Box<RunEnd>>,
}

impl RunState {
    /// Whether the run is still going.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.end.is_none()
    }

    /// The kind of plan this run carries out, which says what words the run is written in.
    ///
    /// The plan was accepted by the executor, which refuses a mixed one, so it has one kind.
    #[must_use]
    pub fn kind(&self) -> OperationKind {
        plan_kind(&self.plan).unwrap_or_default()
    }

    /// The place in the run of the row being worked on: the application whose installation is
    /// running, being checked or waiting to be tried again. Only one installs at a time, so
    /// there is at most one. Downloads are several at once and are not what is followed.
    #[must_use]
    pub fn working_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| {
            matches!(
                row.state,
                RowState::Installing | RowState::Checking { .. } | RowState::Retrying { .. }
            )
        })
    }

    /// How many operations ended as a problem so far.
    ///
    /// Counts what [`OperationOutcome::is_failure`] says, which now includes an update that
    /// did not move or went backwards. An update that could not be verified is neither a
    /// failure nor a success, so it is counted by [`RunState::unverified`] and never folded
    /// into this number: calling it failed would state a conclusion nobody reached.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| match &row.state {
                RowState::Finished(outcome) => outcome.is_failure(),
                RowState::DownloadFailed(_) => true,
                _ => false,
            })
            .count()
    }

    /// How many updates ended without a verdict so far: neither a success nor a failure.
    #[must_use]
    pub fn unverified(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| {
                matches!(
                    &row.state,
                    RowState::Finished(OperationOutcome::UpdateUnverified { .. })
                )
            })
            .count()
    }

    fn row_mut(&mut self, app_id: &AppId) -> Option<&mut Row> {
        self.rows.iter_mut().find(|row| row.app_id == *app_id)
    }

    fn name_of(&self, app_id: &AppId) -> String {
        self.rows
            .iter()
            .find(|row| row.app_id == *app_id)
            .map_or_else(|| app_id.to_string(), |row| row.name.clone())
    }
}

/// What a person is doing to a saved profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMode {
    /// Saving the ticks under a new name.
    SaveAs,
    /// Giving a saved profile another name.
    Rename,
    /// Being asked whether to delete a saved profile.
    ConfirmDelete,
}

/// A profile edit in progress on the Applications page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEdit {
    /// The profile it is about, by its place in the chooser.
    pub index: usize,
    /// What is being done.
    pub mode: EditMode,
    /// The name typed so far. Empty for a delete.
    pub field: String,
    /// Why the last attempt was refused, shown beside the field.
    pub error: Option<StoreFailure>,
}

/// What the window can be told.
#[derive(Debug, Clone)]
pub enum Message {
    /// A place in the list on the left was chosen.
    Navigate(Place),
    /// The search text changed.
    SearchChanged(String),
    /// A category was chosen, or all of them.
    CategoryChosen(Option<Category>),
    /// The button of the folded categories was pressed.
    CategoriesToggled,
    /// A category was chosen among the folded ones, which closes them.
    CategoryPicked(Option<Category>),
    /// The arrow keys moved from one application row to the next or the previous.
    ListMove {
        /// The row the key was pressed in.
        from: AppId,
        /// Plus one for the next row, minus one for the previous.
        step: i32,
    },
    /// An application was ticked or unticked.
    Toggled(AppId, bool),
    /// A profile was chosen, by its place in the chooser, or nothing.
    ProfileChosen(Option<usize>),
    /// Open the name field of a save as or a rename, or the question of a delete, for the
    /// profile at `index` of the chooser.
    ProfileEditOpen {
        /// The profile, by its place in the chooser.
        index: usize,
        /// What to do to it.
        mode: EditMode,
    },
    /// The name typed in the field changed.
    ProfileEditInput(String),
    /// Carry out the save as or the rename that is open (Enter in the field).
    ProfileEditSubmit,
    /// Close the edit that is open without doing anything.
    ProfileEditCancel,
    /// Write the ticks into the profile that is chosen.
    ProfileUpdate,
    /// The delete that was asked about was confirmed.
    ProfileDeleteConfirmed,
    /// The button that leaves for the plan.
    ReviewPlan,
    /// The planner answered. A stale generation is ignored.
    PlanBuilt {
        /// Which request this answers.
        generation: u64,
        /// The plan, or the engine's words.
        result: Result<Plan, EngineCause>,
    },
    /// The button of the updates place: ask winget what has a newer version and open the plan.
    CheckForUpdates,
    /// The check for updates answered. A stale generation is ignored.
    UpdatesPlanned {
        /// Which request this answers.
        generation: u64,
        /// The plan of updates and what the check came to, or the engine's words.
        result: Result<UpdatePlan, EngineCause>,
    },
    /// Detection answered.
    Detected(BTreeMap<AppId, Presence>),
    /// The one primary button of the plan.
    StartRun,
    /// The machine answered which tools the plan needs and this computer lacks.
    ToolsChecked {
        /// The plan generation the question was asked for.
        generation: u64,
        /// What is missing, empty when the plan can run.
        missing: Vec<MissingTool>,
    },
    /// The run reported.
    Run(RunEvent),
    /// The run's thread ended, whether it said so or not.
    RunStreamClosed,
    /// Stop after the installation in progress.
    Cancel,
    /// The log pane was opened or closed.
    LogToggled,
    /// Save the selection as a `profile.toml`.
    SaveProfile,
    /// Show the folder the run's receipt was written to. The folder, not the file: a computer
    /// with no program for `.json` answers an open of the file with success and shows nothing.
    OpenReceipt,
    /// Open a file or a folder.
    OpenPath(PathBuf),
    /// Open winget's official installation page in the browser.
    OpenWingetPage,
    /// Go back to choosing, keeping the selection, and forget the run.
    StartOver,
    /// Open the plan for what an interrupted run left.
    OpenResume,
    /// Close the message above the page.
    DismissNotice,
    /// Do not offer again the saved run of this plan, the one the banner on screen names.
    ForgetResume(PlanId),
    /// A key that reads on in the page: the scrollable of the place on show moves.
    Scroll(ScrollKey),
    /// A key that reads on in the log of the run, which holds focus.
    ScrollLog(ScrollKey),
    /// The log pane reports what it shows, whoever moved it.
    LogScrolled(Seen),
    /// Move keyboard focus on.
    FocusNext,
    /// Move keyboard focus back.
    FocusPrevious,
    /// Put keyboard focus in the search field.
    FocusSearch,
    /// Make everything larger.
    ZoomIn,
    /// Make everything smaller.
    ZoomOut,
    /// Back to the usual size.
    ZoomReset,
    /// The Escape key.
    Escape,
    /// The window was asked to close.
    CloseRequested(window::Id),
    /// A theme was chosen.
    ThemeChosen(WindowTheme),
    /// A language was chosen for the next opening. `None` is the language of Windows.
    LanguageChosen(Option<WindowLanguage>),
}

mod notice {
    use crate::launch::{Banner, ForgetFailure};
    use crate::machine::ShellFailure;

    /// What the window says above the page: a banner, and beside it the failure of the last
    /// attempt to open something from it, or to set aside the saved run it names. A failure is
    /// said beside the banner and never in its place, so that trying to reach a file cannot take
    /// away the offer or the command the banner carries. The fields are private to this module
    /// and a banner can only be put in by building a new notice, so no failure outlives the
    /// banner it was said beside.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Notice {
        banner: Banner,
        open_failure: Option<ShellFailure>,
        forget_failure: Option<ForgetFailure>,
    }

    impl Notice {
        /// The message itself.
        pub(crate) const fn banner(&self) -> &Banner {
            &self.banner
        }

        /// Why the last attempt to open something from the banner failed, if it did.
        pub(crate) const fn open_failure(&self) -> Option<&ShellFailure> {
            self.open_failure.as_ref()
        }

        /// Says that the last attempt to open something from the banner failed.
        pub(crate) fn fail_to_open(&mut self, failure: ShellFailure) {
            self.open_failure = Some(failure);
        }

        /// Why the saved run of the banner could not be set aside, if it was asked for.
        pub(crate) const fn forget_failure(&self) -> Option<&ForgetFailure> {
            self.forget_failure.as_ref()
        }

        /// Says that the saved run of the banner could not be set aside.
        pub(crate) fn fail_to_forget(&mut self, failure: ForgetFailure) {
            self.forget_failure = Some(failure);
        }
    }

    impl From<Banner> for Notice {
        fn from(banner: Banner) -> Self {
            Self {
                banner,
                open_failure: None,
                forget_failure: None,
            }
        }
    }
}

pub(crate) use notice::Notice;

/// Whether the folded categories of a tight window show their chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chips {
    Folded,
    Open,
}

/// What the page of a run keeps in view while the run goes on.
#[derive(Debug, Clone, Copy)]
struct Following {
    /// The row the window last asked the list of rows to bring into view.
    row: Option<usize>,
    /// Whether the open log pane shows its newest line and keeps doing so. It stops being true
    /// when the pane reports a view that somebody moved away from the end, and is true again
    /// once the view is back at the end. See [`scroll::follows`] for what can be known.
    log: bool,
    /// What the log pane last reported, to tell a line arriving from a person leaving.
    log_seen: Option<Seen>,
}

impl Default for Following {
    fn default() -> Self {
        Self {
            row: None,
            log: true,
            log_seen: None,
        }
    }
}

/// The whole window.
pub struct App {
    pub(crate) machine: Arc<dyn Machine>,
    pub(crate) catalog: Arc<Catalog>,
    pub(crate) paths: Paths,
    work: Work,
    inbox: VecDeque<Message>,
    pub(crate) place: Place,
    pub(crate) search: String,
    pub(crate) category: Option<Category>,
    category_chips: Chips,
    pub(crate) selection: BTreeSet<AppId>,
    pub(crate) presence: BTreeMap<AppId, Presence>,
    pub(crate) detecting: bool,
    pub(crate) availability: BTreeMap<AppId, Availability>,
    pub(crate) profiles: Vec<ProfileChoice>,
    /// The profile the ticks were last filled from, by its place in the chooser.
    pub(crate) chosen_profile: Option<usize>,
    /// The save as, the rename or the delete in progress.
    pub(crate) profile_edit: Option<ProfileEdit>,
    /// The control the window last asked the toolkit to focus by name.
    focus_requested: Option<&'static str>,
    /// The scrollable the window last asked the toolkit to scroll by name, and how.
    scroll_requested: Option<(&'static str, ScrollKey)>,
    /// What the run page was last asked to keep in view.
    following: Following,
    pub(crate) notice: Option<Notice>,
    /// The interrupted run the banner offers, until it is opened.
    resume: Option<ResumeState>,
    /// The interrupted run whose plan is on screen, so that it is taken up when the run
    /// that carries that plan out has ended.
    resuming: Option<PlanId>,
    /// The digest of the plan that was approved before this elevated copy was started: the
    /// run starts by itself when the plan built here has it. Taken by the first plan built.
    start_when_ready: Option<String>,
    /// Whether this process is the elevated copy the window started by relaunching itself with
    /// a profile and an approved digest, whether or not that profile could be used. Only such
    /// a copy leaves out the operations that do not need elevation: a window the person started
    /// elevated runs everything.
    elevated_copy: bool,
    /// The names of the operations the last run did not attempt because they do not need
    /// elevation and this copy is elevated.
    left_for_unelevated: Vec<String>,
    pub(crate) plan: PlanState,
    /// What kind of plan the plan screen was asked for, which says what words it is written
    /// in while the plan is still being built, and what is built when the plan place is opened
    /// again: an update plan is kept, and not replaced by an installation plan of whatever is
    /// ticked.
    plan_kind: OperationKind,
    /// What asking winget came to, for the update plan on screen.
    update_check: Option<UpdateCheck>,
    /// The generation of the update plan whose question to winget has not been answered yet.
    /// It outlives the plan on screen: the question runs on a thread that cannot be called
    /// back, so a plan replaced meanwhile leaves the question running, and a second one must
    /// not be started on top of it.
    update_check_pending: Option<u64>,
    plan_generation: u64,
    /// Whether the pre-flight question about the tools is being asked, so that the button
    /// cannot start it twice.
    checking_tools: bool,
    pub(crate) run: Option<RunState>,
    pub(crate) closing: Closing,
    pub(crate) scale: f32,
    /// The theme and the language, as the preferences page shows them. The theme is read
    /// every frame by [`crate::view::theme`].
    pub(crate) choices: Choices,
}

impl App {
    /// Builds the window's state and the work to start with.
    ///
    /// When a `profile.toml` sits beside the executable, or one was named on the command line,
    /// the window opens on the plan with that selection loaded. Otherwise it opens on the
    /// applications with the search field focused.
    pub fn new(config: Config) -> (Self, Task<Message>) {
        let availability = availability_in(&config);
        let mut profiles = shipped_profiles(&config.catalog);
        profiles.extend(user_profiles(
            &config.catalog,
            &ProfileStore::new(config.paths.profiles.clone()),
        ));

        let launch = Launch::read(
            config.executable_dir.as_deref(),
            config.profile_argument.as_deref(),
            &config.catalog,
        );
        let update_run = update_honoured(
            config.update,
            config.profile_argument.as_deref(),
            config.approved_digest.as_deref(),
            config.machine.is_elevated(),
        );
        let relay_copy = is_relay_copy(
            config.profile_argument.as_deref(),
            config.approved_digest.as_deref(),
        );
        // Decided by how this process was started, not by what it was handed: a copy whose
        // profile cannot be used is a relay copy all the same.
        let elevated_copy = relay_copy && config.machine.is_elevated();
        let approved_digest = config.approved_digest;
        let mut app = Self {
            machine: config.machine,
            catalog: config.catalog,
            paths: config.paths,
            work: config.work,
            inbox: VecDeque::new(),
            place: Place::Applications,
            search: String::new(),
            category: None,
            category_chips: Chips::Folded,
            selection: BTreeSet::new(),
            presence: BTreeMap::new(),
            detecting: true,
            availability,
            profiles,
            chosen_profile: None,
            profile_edit: None,
            focus_requested: None,
            scroll_requested: None,
            following: Following::default(),
            notice: None,
            resume: None,
            resuming: None,
            start_when_ready: None,
            elevated_copy,
            left_for_unelevated: Vec::new(),
            plan: PlanState::None,
            plan_kind: OperationKind::Install,
            update_check: None,
            update_check_pending: None,
            plan_generation: 0,
            checking_tools: false,
            run: None,
            closing: Closing::default(),
            scale: 1.0,
            choices: Choices::opened(config.opening, relay_copy),
        };

        let mut tasks = vec![app.start_detection()];
        match launch {
            Launch::Absent => {
                // Only when nothing was handed over: a folder given to somebody is a fresh
                // start, not the resumption of what happened on another computer.
                app.offer_resume(None);
                tasks.push(operation::focus(SEARCH_FIELD));
            }
            Launch::Rejected(banner) => {
                app.notice = Some(banner.in_window(relay_copy).into());
                tasks.push(operation::focus(SEARCH_FIELD));
            }
            Launch::Portable(choice) => {
                app.selection = choice.selection.iter().cloned().collect();
                app.profiles.insert(0, choice);
                app.chosen_profile = Some(0);
                app.go_to(Place::Plan);
                // The profile of an update copy holds the identifiers of the operations the
                // person approved, and nothing else: they are asked about again, not installed.
                tasks.push(if update_run {
                    app.start_update_plan(app.selection.iter().cloned().collect())
                } else {
                    app.start_plan()
                });
                // Set once the plan is asked for, which clears any earlier approval. Without
                // elevation the digest is ignored, so a relaunch that did not elevate cannot
                // ask for the prompt again in a loop.
                if app.elevated_copy {
                    app.start_when_ready = approved_digest;
                    // The handoff profile is a temporary file, not a folder the person was
                    // given: it has an origin of its own.
                    app.profiles[0].origin = ProfileOrigin::Handoff;
                }
                // The copy started by the elevation handoff touches no saved state: the
                // window that asked for the elevation already looked at them.
                if !app.elevated_copy {
                    app.offer_resume_beside_profile();
                }
            }
        }
        let task = Task::batch(tasks);
        let task = app.drain(task);
        (app, task)
    }

    /// The catalog the window shows.
    #[must_use]
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The names of what the plan on screen leaves for an unelevated run: the operations that
    /// do not need elevation, when the elevated copy started by the relaunch runs the plan, and
    /// in the window that asks for elevation, when the copy it starts will do so.
    ///
    /// Empty everywhere else, including in a window the person started elevated themselves.
    #[must_use]
    pub fn left_for_unelevated(&self) -> Vec<String> {
        match &self.plan {
            PlanState::Ready(plan) => plan
                .operations
                .iter()
                .filter(|operation| self.leaves_out(plan, operation))
                .map(|operation| operation.app_name.clone())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether `operation` of `plan` is left for an unelevated run, now or once the elevated
    /// copy starts.
    #[must_use]
    pub fn leaves_out(&self, plan: &Plan, operation: &Operation) -> bool {
        if operation.requires_elevation {
            return false;
        }
        if self.machine.is_elevated() {
            self.elevated_copy
        } else {
            plan.needs_elevation()
        }
    }

    /// Whether `operation` of the plan on screen is left for an unelevated run.
    #[must_use]
    pub fn plan_leaves_out(&self, operation: &Operation) -> bool {
        match &self.plan {
            PlanState::Ready(plan) => self.leaves_out(plan, operation),
            _ => false,
        }
    }

    /// The names of the operations the last run did not attempt for being unelevated work.
    #[must_use]
    pub fn left_by_last_run(&self) -> &[String] {
        &self.left_for_unelevated
    }

    /// Splits `plan` into what this copy runs and the names of what it leaves for an
    /// unelevated run.
    ///
    /// The digest was checked on the whole plan before this: the person approved that one, and
    /// what is left out is said, never silently dropped.
    fn split_for_elevated_copy(&self, plan: &Arc<Plan>) -> (Arc<Plan>, Vec<String>) {
        if !self.elevated_copy || !self.machine.is_elevated() {
            return (Arc::clone(plan), Vec::new());
        }
        let (kept, left): (Vec<_>, Vec<_>) = plan
            .operations
            .iter()
            .cloned()
            .partition(|operation| operation.requires_elevation);
        if left.is_empty() {
            return (Arc::clone(plan), Vec::new());
        }
        let names = left
            .into_iter()
            .map(|operation| operation.app_name)
            .collect();
        let carried = Plan {
            operations: kept,
            ..(**plan).clone()
        };
        (Arc::new(carried), names)
    }

    /// Whether this process is the elevated copy started by the window's own relaunch, with a
    /// usable profile or not.
    #[must_use]
    pub const fn is_elevated_copy(&self) -> bool {
        self.elevated_copy
    }

    /// Whether the window that asked for elevation handed this copy a selection it could use:
    /// only the elevated copy holds such a profile.
    #[must_use]
    pub fn selection_was_handed_over(&self) -> bool {
        self.profiles
            .iter()
            .any(|profile| profile.origin == ProfileOrigin::Handoff)
    }

    /// Whether the plan being built is the one approved in the window that asked for
    /// elevation, which starts by itself when it comes out the same.
    #[must_use]
    pub const fn rebuilds_approved_plan(&self) -> bool {
        self.start_when_ready.is_some()
    }

    /// Whether the pre-flight question about the tools a plan needs is being answered.
    #[must_use]
    pub const fn is_checking_tools(&self) -> bool {
        self.checking_tools
    }

    /// The place on show.
    #[must_use]
    pub const fn place(&self) -> Place {
        self.place
    }

    /// The ticked applications.
    #[must_use]
    pub const fn selection(&self) -> &BTreeSet<AppId> {
        &self.selection
    }

    /// The plan screen's state.
    #[must_use]
    pub const fn plan(&self) -> &PlanState {
        &self.plan
    }

    /// What kind of plan the plan screen was asked for last.
    #[must_use]
    pub const fn plan_kind(&self) -> OperationKind {
        self.plan_kind
    }

    /// The kind of plan the plan screen is written for: the kind of the plan on screen when it
    /// holds an operation, and otherwise the kind that was asked for, because a plan with no
    /// operation has no kind of its own to read.
    #[must_use]
    pub fn shown_kind(&self) -> OperationKind {
        match &self.plan {
            PlanState::Ready(plan) if !plan.operations.is_empty() => {
                plan_kind(plan).unwrap_or(self.plan_kind)
            }
            _ => self.plan_kind,
        }
    }

    /// What asking winget came to, for the update plan on screen. `None` when the plan on
    /// screen is not one built by the check for updates.
    #[must_use]
    pub const fn update_check(&self) -> Option<&UpdateCheck> {
        self.update_check.as_ref()
    }

    /// Whether winget is being asked what has a newer version, so that asking again would start
    /// a second question while the first is still running.
    #[must_use]
    pub const fn is_checking_for_updates(&self) -> bool {
        self.update_check_pending.is_some()
    }

    /// Whether the button that asks winget for updates can be pressed now: not while a run is
    /// going, and not while an earlier question has not been answered.
    #[must_use]
    pub fn can_check_for_updates(&self) -> bool {
        self.can_open(Place::Updates) && !self.is_checking_for_updates()
    }

    /// The run in progress or just ended.
    #[must_use]
    pub const fn run(&self) -> Option<&RunState> {
        self.run.as_ref()
    }

    /// What the window is telling the person above the page, if anything.
    #[must_use]
    pub const fn notice(&self) -> Option<&Banner> {
        match &self.notice {
            Some(notice) => Some(notice.banner()),
            None => None,
        }
    }

    /// The profiles on offer, in the order the chooser shows them.
    #[must_use]
    pub fn profiles(&self) -> &[ProfileChoice] {
        &self.profiles
    }

    /// The profile the ticks were last filled from, when there is one.
    #[must_use]
    pub fn chosen_profile(&self) -> Option<&ProfileChoice> {
        self.chosen_profile
            .and_then(|index| self.profiles.get(index))
    }

    /// The save as, the rename or the delete in progress.
    #[must_use]
    pub const fn profile_edit(&self) -> Option<&ProfileEdit> {
        self.profile_edit.as_ref()
    }

    /// Whether the ticks differ, as sets, from what the chosen profile ticks.
    #[must_use]
    pub fn profile_changed(&self) -> bool {
        self.chosen_profile().is_some_and(|profile| {
            let chosen: BTreeSet<&AppId> = profile.selection.iter().collect();
            chosen != self.selection.iter().collect::<BTreeSet<_>>()
        })
    }

    /// Whether the saved profiles may be edited from this window. A relay copy may run as
    /// another account, whose documents folder is not the one the person's saved profiles are
    /// in, so it edits and saves nothing. There is no elevation term, on purpose: the elevation
    /// check answers false when it cannot tell, and a doubt must lead to not writing.
    #[must_use]
    pub const fn can_edit_profiles(&self) -> bool {
        !self.choices.relay_copy
    }

    /// The control the window last asked the toolkit to focus by name.
    #[must_use]
    pub const fn last_focus_request(&self) -> Option<&'static str> {
        self.focus_requested
    }

    /// The scrollable the window last asked the toolkit to scroll by name, and the key that
    /// asked.
    #[must_use]
    pub const fn last_scroll_request(&self) -> Option<(&'static str, ScrollKey)> {
        self.scroll_requested
    }

    /// The row of the run the window last asked the list of rows to bring into view.
    #[must_use]
    pub const fn last_row_request(&self) -> Option<usize> {
        self.following.row
    }

    /// Whether the log pane, when open, brings each new line into view.
    #[must_use]
    pub const fn log_follows(&self) -> bool {
        self.following.log
    }

    /// The search text.
    #[must_use]
    pub fn search(&self) -> &str {
        &self.search
    }

    /// The category chosen, when one is.
    #[must_use]
    pub const fn category(&self) -> Option<&Category> {
        self.category.as_ref()
    }

    /// Whether the folded categories of a tight window show their chips.
    #[must_use]
    pub const fn categories_open(&self) -> bool {
        matches!(self.category_chips, Chips::Open)
    }

    /// The scale the window is drawn at.
    #[must_use]
    pub const fn scale(&self) -> f32 {
        self.scale
    }

    /// Whether detection is still reading what is installed.
    #[must_use]
    pub const fn is_detecting(&self) -> bool {
        self.detecting
    }

    /// What detection found for one application, once it has.
    #[must_use]
    pub fn presence_of(&self, id: &AppId) -> Option<&Presence> {
        self.presence.get(id)
    }

    /// Whether and why one application is unavailable.
    #[must_use]
    pub fn availability_of(&self, id: &AppId) -> Option<&Availability> {
        self.availability.get(id)
    }

    /// The applications the search and the category let through, by name.
    #[must_use]
    pub fn visible_applications(&self) -> Vec<&Application> {
        let matching: Option<BTreeSet<&AppId>> = if self.search.trim().is_empty() {
            None
        } else {
            Some(
                self.catalog
                    .search(self.search.trim())
                    .map(|application| &application.id)
                    .collect(),
            )
        };
        let mut shown: Vec<&Application> = self
            .catalog
            .applications()
            .filter(|application| {
                self.category
                    .as_ref()
                    .is_none_or(|category| application.category == *category)
                    && matching
                        .as_ref()
                        .is_none_or(|ids| ids.contains(&application.id))
            })
            .collect();
        shown.sort_by_cached_key(|application| application.name.to_lowercase());
        shown
    }

    /// How many applications each category holds, from the catalog.
    #[must_use]
    pub fn category_counts(&self) -> Vec<(Category, usize)> {
        self.catalog
            .categories()
            .into_iter()
            .map(|category| {
                let count = self.catalog.by_category(category).count();
                (category.clone(), count)
            })
            .collect()
    }

    /// Whether a place can be opened now.
    #[must_use]
    pub fn can_open(&self, place: Place) -> bool {
        let running = self.run.as_ref().is_some_and(RunState::is_running);
        match place {
            Place::Applications | Place::Preferences => true,
            Place::Plan => {
                // An update plan is on screen without anything being ticked.
                let has_plan = !self.selection.is_empty()
                    || (self.plan_kind == OperationKind::Update
                        && !matches!(self.plan, PlanState::None));
                has_plan && !running
            }
            Place::Updates => !running,
            Place::Progress => self.run.is_some(),
            Place::Afterwards => self.run.as_ref().is_some_and(|run| !run.is_running()),
        }
    }

    /// Applies one message and returns the work it starts.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.step(message);
        self.drain(task)
    }

    /// Applies the messages inline work queued, then returns every task started.
    fn drain(&mut self, first: Task<Message>) -> Task<Message> {
        let mut tasks = vec![first];
        while let Some(queued) = self.inbox.pop_front() {
            tasks.push(self.step(queued));
        }
        Task::batch(tasks)
    }

    #[allow(clippy::too_many_lines, reason = "one arm per message")]
    fn step(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Navigate(place) => self.navigate(place),
            Message::SearchChanged(text) => {
                self.search = text;
                // The results are read from the first one, wherever the list was.
                start_list_at(APPLICATIONS_ROWS)
            }
            Message::CategoryChosen(category) => {
                self.category = category;
                self.category_chips = Chips::Folded;
                Task::none()
            }
            Message::CategoriesToggled => {
                self.category_chips = if self.categories_open() {
                    Chips::Folded
                } else {
                    Chips::Open
                };
                // So that what opened is in view.
                start_list_at(APPLICATIONS_CATEGORIES)
            }
            Message::CategoryPicked(category) => {
                self.category = category;
                self.category_chips = Chips::Folded;
                // The chip that was pressed is gone, and would take the focus with it.
                self.focus(CATEGORY_BUTTON)
                    .chain(start_list_at(APPLICATIONS_CATEGORIES))
            }
            Message::ListMove { from, step } => self.move_in_list(&from, step),
            Message::Toggled(id, ticked) => {
                if ticked {
                    // A profile may tick what cannot be installed here, to show why in the
                    // plan; a person cannot.
                    let available = self
                        .availability
                        .get(&id)
                        .is_none_or(Availability::is_available);
                    if available {
                        self.selection.insert(id);
                    }
                } else {
                    self.selection.remove(&id);
                }
                Task::none()
            }
            Message::ProfileChosen(choice) => {
                self.choose_profile(choice);
                Task::none()
            }
            Message::ProfileEditOpen { index, mode } => self.open_profile_edit(index, mode),
            Message::ProfileEditInput(text) => {
                let mut refused = false;
                if let Some(edit) = &mut self.profile_edit {
                    edit.field = text;
                    refused = edit.error.take().is_some();
                }
                // A tight window said why above the field, which moves up as that goes.
                if refused {
                    reveal_focused()
                } else {
                    Task::none()
                }
            }
            Message::ProfileEditSubmit => self.submit_profile_edit(),
            Message::ProfileEditCancel => self.cancel_profile_edit(),
            Message::ProfileUpdate => self.update_chosen_profile(),
            Message::ProfileDeleteConfirmed => self.delete_profile(),
            Message::ReviewPlan => {
                // The button of the applications asks for what is ticked, which is an
                // installation, whatever plan was on screen before.
                self.plan_kind = OperationKind::Install;
                self.navigate(Place::Plan)
            }
            Message::PlanBuilt { generation, result } => {
                if generation != self.plan_generation {
                    return Task::none();
                }
                self.plan_ready(result)
            }
            Message::CheckForUpdates => self.check_for_updates(),
            Message::UpdatesPlanned { generation, result } => {
                // The question is over whatever became of the plan it was asked for.
                if self.update_check_pending == Some(generation) {
                    self.update_check_pending = None;
                }
                if generation != self.plan_generation {
                    return Task::none();
                }
                match result {
                    Ok(planned) => {
                        self.update_check = Some(planned.check);
                        self.plan_ready(Ok(planned.plan))
                    }
                    Err(cause) => self.plan_ready(Err(cause)),
                }
            }
            Message::Detected(found) => {
                self.presence = found;
                self.detecting = false;
                Task::none()
            }
            Message::StartRun => self.start_run(),
            Message::ToolsChecked {
                generation,
                missing,
            } => {
                self.checking_tools = false;
                if generation != self.plan_generation {
                    return Task::none();
                }
                if missing.is_empty() {
                    self.begin_run()
                } else {
                    let ids = match &self.plan {
                        PlanState::Ready(plan) => plan
                            .operations
                            .iter()
                            .map(|operation| operation.app_id.as_str())
                            .collect::<Vec<_>>()
                            .join(" "),
                        _ => String::new(),
                    };
                    self.say(Banner::ToolsMissing { missing, ids })
                }
            }
            Message::Run(event) => {
                let before = self.place;
                let worked = self.run.as_ref().and_then(RunState::working_row);
                let lines = self.run.as_ref().map(|run| run.log.len());
                self.apply(event);
                let following = self.follow_run(worked, lines);
                let closing = Task::batch([self.close_if_run_ended(), following]);
                // The run ended while its page was on show, and the result took its place:
                // the control that held focus went with the page.
                if before != self.place {
                    return Task::batch([closing, self.focus_primary()]);
                }
                closing
            }
            Message::RunStreamClosed => {
                self.close_stream();
                self.close_if_run_ended()
            }
            Message::CloseRequested(id) => self.close_requested(id),
            Message::Cancel => {
                if let Some(run) = self.run.as_mut().filter(|run| run.is_running()) {
                    run.cancel.store(true, Ordering::SeqCst);
                    run.cancel_requested = true;
                }
                Task::none()
            }
            Message::LogToggled => {
                let opened = self.run.as_mut().is_some_and(|run| {
                    run.log_open = !run.log_open;
                    run.log_open
                });
                // A pane just opened starts at its top, and what a person opens a log for is
                // what it said last.
                if opened {
                    self.following.log = true;
                    self.following.log_seen = None;
                    return self.scroll(PROGRESS_LOG, ScrollKey::End);
                }
                Task::none()
            }
            Message::SaveProfile => {
                self.save_profile();
                Task::none()
            }
            Message::OpenReceipt => {
                let folder = self
                    .run
                    .as_ref()
                    .and_then(|run| run.end.as_ref())
                    .and_then(|end| end.receipt_path.as_deref())
                    .and_then(Path::parent)
                    .map(Path::to_path_buf);
                folder.map_or_else(Task::none, |folder| self.open(&folder))
            }
            Message::OpenPath(path) => self.open_from_banner(&path),
            Message::OpenWingetPage => {
                let opened = self.machine.open_url(crate::system::WINGET_INSTALL_PAGE);
                self.say_open_failure(opened);
                Task::none()
            }
            Message::OpenResume => self.open_resume(),
            Message::DismissNotice => {
                self.notice = None;
                self.resume = None;
                self.focus_primary()
            }
            Message::ForgetResume(plan_id) => self.forget_resume(&plan_id),
            Message::StartOver => {
                if self.run.as_ref().is_none_or(|run| !run.is_running()) {
                    // After a run of updates the way on is to ask again, not to choose
                    // applications to install.
                    let after_updates = self
                        .run
                        .as_ref()
                        .is_some_and(|run| run.kind() == OperationKind::Update);
                    self.run = None;
                    self.resuming = None;
                    self.plan = PlanState::None;
                    self.plan_kind = OperationKind::Install;
                    self.update_check = None;
                    self.notice = None;
                    if after_updates {
                        self.go_to(Place::Updates);
                        return self.focus_primary();
                    }
                    self.go_to(Place::Applications);
                    return operation::focus(SEARCH_FIELD);
                }
                Task::none()
            }
            Message::Scroll(key) => self
                .scroll_target(key)
                .map_or_else(Task::none, |target| self.scroll(target, key)),
            Message::ScrollLog(key) => self.scroll(PROGRESS_LOG, key),
            Message::LogScrolled(seen) => {
                self.following.log = scroll::follows(self.following.log_seen, seen);
                self.following.log_seen = Some(seen);
                Task::none()
            }
            Message::FocusNext => operation::focus_next().chain(reveal_focused()),
            Message::FocusPrevious => operation::focus_previous().chain(reveal_focused()),
            Message::FocusSearch => {
                self.go_to(Place::Applications);
                operation::focus(SEARCH_FIELD)
            }
            Message::ZoomIn => self.zoom(self.scale + ZOOM_STEP),
            Message::ZoomOut => self.zoom(self.scale - ZOOM_STEP),
            Message::ZoomReset => self.zoom(1.0),
            Message::ThemeChosen(theme) => {
                // Refused here and not only drawn disabled: a relay copy writes nothing.
                if !self.choices.relay_copy {
                    let file = self.paths.preferences.as_deref();
                    self.choices.choose_theme(theme, file);
                }
                Task::none()
            }
            Message::LanguageChosen(language) => {
                if !self.choices.relay_copy {
                    let file = self.paths.preferences.as_deref();
                    self.choices.choose_language(language, file);
                }
                Task::none()
            }
            Message::Escape => {
                // An edit that is open is closed before Escape means what it usually does.
                if self.place == Place::Applications {
                    if self.profile_edit.is_some() {
                        return self.cancel_profile_edit();
                    }
                    // A field drops its own focus on Escape, the name field of a cancelled form
                    // as much as the search field: left like that, the next Tab would start
                    // again from the list of places. So a second press, or a press from a row
                    // of the list, lands on the search field.
                    return self.focus(SEARCH_FIELD);
                }
                if self.place == Place::Plan {
                    let back = match self.shown_kind() {
                        OperationKind::Install => Place::Applications,
                        OperationKind::Update => Place::Updates,
                    };
                    return self.navigate(back);
                }
                Task::none()
            }
        }
    }

    fn navigate(&mut self, place: Place) -> Task<Message> {
        if !self.can_open(place) {
            return Task::none();
        }
        self.go_to(place);
        match place {
            Place::Applications => operation::focus(SEARCH_FIELD),
            // An update plan is kept: building the installation plan of what is ticked would
            // replace it with something the person did not ask for.
            Place::Plan if self.keeps_update_plan() => self.focus_primary(),
            Place::Plan => {
                let building = self.start_plan();
                Task::batch([building, self.focus_primary()])
            }
            Place::Progress => Task::batch([self.focus_primary(), self.arrive_on_progress()]),
            Place::Afterwards | Place::Updates | Place::Preferences => self.focus_primary(),
        }
    }

    /// Puts `place` on show. Leaving the applications, by whatever route, folds their
    /// categories: they are not to be found open on the way back.
    fn go_to(&mut self, place: Place) {
        if place != Place::Applications {
            self.category_chips = Chips::Folded;
        }
        self.place = place;
    }

    /// Brings the page of the run back to what is happening. A page that is opened again starts
    /// at its top, so the row being worked on and the end of an open log are asked for again.
    fn arrive_on_progress(&mut self) -> Task<Message> {
        self.following.log = true;
        self.following.log_seen = None;
        self.follow_run(None, None)
    }

    /// Asks the toolkit to keep the run page on what is happening, after an event was applied:
    /// the row being worked on is brought into view when it is not the one it was, and an open
    /// log is taken to its end when it gained lines and was showing its newest line.
    ///
    /// `worked` is the row that was being worked on and `lines` how long the log was before the
    /// event, or `None` when the page was just drawn anew and shows neither.
    fn follow_run(&mut self, worked: Option<usize>, lines: Option<usize>) -> Task<Message> {
        if self.place != Place::Progress {
            return Task::none();
        }
        let Some(run) = &self.run else {
            return Task::none();
        };
        let (working, count) = (run.working_row(), run.rows.len());
        let grown = run.log_open && lines != Some(run.log.len());
        let mut tasks = Vec::new();
        if let Some(index) = working.filter(|index| worked != Some(*index)) {
            self.following.row = Some(index);
            tasks.push(iced::advanced::widget::operate(scroll::snap_to(
                PROGRESS_ROWS,
                scroll::fraction_of(index, count),
            )));
        }
        if grown && self.following.log {
            tasks.push(self.scroll(PROGRESS_LOG, ScrollKey::End));
        }
        Task::batch(tasks)
    }

    /// The control a place opens on: the one thing it is for, except on the plan, which opens
    /// on the way back. The plan is opened with the key that is still being pressed (Enter on
    /// the button that leads here), and a run started by a second quick press cannot be taken
    /// back, so the control that starts it is one Tab away and never under that key. `None`
    /// when the place shows no control yet.
    fn primary_control(&self) -> Option<&'static str> {
        match self.place {
            Place::Applications => Some(SEARCH_FIELD),
            Place::Updates => Some(UPDATES_CHECK),
            Place::Plan => Some(PLAN_BACK),
            Place::Progress => self.run.is_some().then_some(PROGRESS_CONTROL),
            Place::Afterwards => self
                .run
                .as_ref()
                .is_some_and(|run| run.end.is_some())
                .then_some(AFTERWARDS_PRIMARY),
            // A relay copy has no choice to press there.
            Place::Preferences => (!self.choices.relay_copy).then_some(PREFERENCES_THEME),
        }
    }

    /// Puts keyboard focus on the primary control of the place on show. Without it focus is
    /// left on the control that opened the place, which is gone, and the next Tab starts again
    /// from the first entry of the list of places.
    fn focus_primary(&mut self) -> Task<Message> {
        self.primary_control()
            .map_or_else(Task::none, |id| self.focus(id))
    }

    /// How many operations of the plan on show a run started from this window carries out.
    #[must_use]
    pub fn runnable_operations(&self) -> usize {
        let PlanState::Ready(plan) = &self.plan else {
            return 0;
        };
        // Only the elevated copy leaves operations out of its own run: the window that asks
        // for elevation hands the whole plan over.
        if self.machine.is_elevated() {
            plan.operations.len() - self.left_for_unelevated().len()
        } else {
            plan.operations.len()
        }
    }

    /// The scrollable the place on show reads on in for `key`, if it has one on screen.
    ///
    /// The applications list is moved by the arrows from row to row, so it takes only the
    /// keys that go by a page or to an end.
    fn scroll_target(&self, key: ScrollKey) -> Option<&'static str> {
        match self.place {
            Place::Applications => key.is_large().then_some(APPLICATIONS_LIST),
            Place::Updates => Some(UPDATES_PAGE),
            Place::Preferences => Some(PREFERENCES_PAGE),
            Place::Plan => matches!(self.plan, PlanState::Ready(_)).then_some(PLAN_LIST),
            Place::Progress => self.run.is_some().then_some(PROGRESS_ROWS),
            Place::Afterwards => self
                .run
                .as_ref()
                .is_some_and(|run| run.end.is_some())
                .then_some(AFTERWARDS_LIST),
        }
    }

    /// Asks the toolkit to scroll the scrollable called `target` as `key` says, and remembers
    /// that it was asked.
    fn scroll(&mut self, target: &'static str, key: ScrollKey) -> Task<Message> {
        self.scroll_requested = Some((target, key));
        iced::advanced::widget::operate(scroll::operation(target, key))
    }

    /// Whether the plan screen holds an update plan, or the wait for one, that opening the
    /// plan place must leave alone.
    ///
    /// It is kept even when something was ticked since: the plan cost a question to winget, and
    /// the heading and a note on the plan say that it is not the plan of what is ticked. Only
    /// the button of the applications asks for that.
    fn keeps_update_plan(&self) -> bool {
        self.plan_kind == OperationKind::Update && !matches!(self.plan, PlanState::None)
    }

    /// Moves keyboard focus to the next or previous row of the list, and brings the row into
    /// view. The toolkit scrolls nothing into view by itself.
    fn move_in_list(&self, from: &AppId, step: i32) -> Task<Message> {
        let ids: Vec<&AppId> = self
            .visible_applications()
            .into_iter()
            .map(|application| &application.id)
            .collect();
        let Some(position) = ids.iter().position(|id| *id == from) else {
            return Task::none();
        };
        let target = if step >= 0 {
            (position + 1).min(ids.len() - 1)
        } else {
            position.saturating_sub(1)
        };
        operation::focus(crate::view_applications::row_id(ids[target])).chain(reveal_focused())
    }

    fn choose_profile(&mut self, choice: Option<usize>) {
        self.profile_edit = None;
        match choice {
            None => {
                self.chosen_profile = None;
                self.selection.clear();
            }
            Some(index) => {
                // A profile that cannot be used ticks nothing and is never chosen.
                if let Some(profile) = self
                    .profiles
                    .get(index)
                    .filter(|profile| profile.problem.is_none())
                {
                    self.selection = profile.selection.iter().cloned().collect();
                    self.chosen_profile = Some(index);
                }
            }
        }
    }

    /// Draws the window at `scale`, held to its bounds. A zoom changes what fits, so a focused
    /// control that is no longer in view with what is written under it is brought back, when
    /// that takes a move of one view height at most. One that is in view is left alone.
    ///
    /// The applications page may change form, which replaces the controls that are not at the
    /// same place in both, and the focus with them. With none left, it goes to the edit that is
    /// open, or to the search, rather than leave the next Tab to start from the list of places.
    fn zoom(&mut self, scale: f32) -> Task<Message> {
        let scale = scale.clamp(ZOOM_MIN, ZOOM_MAX);
        // Steps add up with rounding, so a difference far under a step is no change.
        let changed = (scale - self.scale).abs() > ZOOM_STEP / 2.0;
        self.scale = scale;
        if !changed {
            Task::none()
        } else if self.place == Place::Applications {
            let fallback = match view_applications::drawn_edit(self).map(|edit| edit.mode) {
                Some(EditMode::SaveAs | EditMode::Rename) => PROFILE_NAME_FIELD,
                Some(EditMode::ConfirmDelete) => PROFILE_CANCEL_BUTTON,
                None => SEARCH_FIELD,
            };
            iced::advanced::widget::operate(scroll::reveal_or_focus(fallback))
        } else {
            iced::advanced::widget::operate(scroll::reveal_focused_nearby())
        }
    }

    /// Puts `banner` above the page, and into view when the applications are on show.
    fn say(&mut self, banner: Banner) -> Task<Message> {
        self.notice = Some(banner.into());
        self.show_head()
    }

    /// A tight applications page says what it has to say at the start of what scrolls: this
    /// brings it into view. An ample one has nothing there, so nothing moves.
    pub(crate) fn show_head(&self) -> Task<Message> {
        if self.place == Place::Applications {
            start_list_at(APPLICATIONS_HEAD)
        } else {
            Task::none()
        }
    }

    /// Says `banner`, which answers something done to a profile, with the focus back in the
    /// search.
    fn answer_with(&mut self, banner: Banner) -> Task<Message> {
        let shown = self.say(banner);
        self.focus(SEARCH_FIELD).chain(shown)
    }

    /// Asks the toolkit to focus the control called `id`, to bring it into view, and remembers
    /// that it was asked.
    fn focus(&mut self, id: &'static str) -> Task<Message> {
        self.focus_requested = Some(id);
        operation::focus(id).chain(reveal_focused())
    }

    fn store(&self) -> ProfileStore {
        ProfileStore::new(self.paths.profiles.clone())
    }

    /// Reads the saved profiles again from the store, keeping the shipped and the portable
    /// ones as they are. The profile chosen stays chosen when it is a saved one that is still
    /// there, found by its file, or is `prefer` when that is given. An edit in progress is
    /// closed: its place in the chooser may have moved.
    fn reload_user_profiles(&mut self, prefer: Option<PathBuf>) {
        let chosen_file = self
            .chosen_profile()
            .filter(|profile| profile.origin == ProfileOrigin::User)
            .and_then(|profile| profile.stored.as_ref())
            .map(|stored| stored.file.clone());
        let user_chosen = chosen_file.is_some();
        let mut kept: Vec<ProfileChoice> = self
            .profiles
            .iter()
            .filter(|choice| choice.origin != ProfileOrigin::User)
            .cloned()
            .collect();
        kept.extend(user_profiles(&self.catalog, &self.store()));
        self.profiles = kept;
        self.profile_edit = None;
        if user_chosen || prefer.is_some() {
            let target = prefer.or(chosen_file);
            self.chosen_profile = target.and_then(|file| {
                self.profiles.iter().position(|profile| {
                    profile.problem.is_none()
                        && profile
                            .stored
                            .as_ref()
                            .is_some_and(|stored| stored.file == file)
                })
            });
        }
    }

    fn open_profile_edit(&mut self, index: usize, mode: EditMode) -> Task<Message> {
        if !self.can_edit_profiles() {
            return Task::none();
        }
        let Some(profile) = self.profiles.get(index) else {
            return Task::none();
        };
        let saved = profile.origin == ProfileOrigin::User && profile.stored.is_some();
        let usable = profile.problem.is_none();
        let field = match mode {
            EditMode::SaveAs
                if usable
                    && profile.origin != ProfileOrigin::Handoff
                    && !self.selection.is_empty() =>
            {
                format!("{}{COPY_SUFFIX}", profile.name)
            }
            EditMode::Rename if saved && usable => profile.name.to_string(),
            EditMode::ConfirmDelete if saved => String::new(),
            _ => return Task::none(),
        };
        self.profile_edit = Some(ProfileEdit {
            index,
            mode,
            field,
            error: None,
        });
        match mode {
            EditMode::ConfirmDelete => self.focus(PROFILE_CANCEL_BUTTON),
            EditMode::SaveAs | EditMode::Rename => self.focus(PROFILE_NAME_FIELD),
        }
    }

    fn cancel_profile_edit(&mut self) -> Task<Message> {
        if self.profile_edit.take().is_some() {
            return self.focus(SEARCH_FIELD);
        }
        Task::none()
    }

    /// Carries out the save as or the rename that is open.
    fn submit_profile_edit(&mut self) -> Task<Message> {
        let Some(edit) = self.profile_edit.clone() else {
            return Task::none();
        };
        if edit.mode == EditMode::ConfirmDelete {
            return self.delete_profile();
        }
        let name = match ProfileName::new(edit.field.trim()) {
            Ok(name) => name,
            Err(error) => {
                let failure = match error.cause() {
                    winforge_core::error::CoreCause::InvalidIdentifier { reason, .. } => {
                        StoreFailure::InvalidName(reason)
                    }
                    other => StoreFailure::Serialize {
                        detail: format!("{other:?}"),
                    },
                };
                return self.refuse_profile_edit(failure);
            }
        };
        let store = self.store();
        // A shipped profile is not overwritten and not shadowed: a saved profile may never
        // take the name of one. The window loads no overlay.
        let catalog = Arc::clone(&self.catalog);
        let taken = move |name: &ProfileName| {
            catalog
                .profiles()
                .any(|profile| profile.name == *name)
                .then_some(Taken::Shipped)
        };
        let Some(profile) = self.profiles.get(edit.index).cloned() else {
            return Task::none();
        };
        let outcome = match edit.mode {
            EditMode::SaveAs => {
                let description = if profile.origin == ProfileOrigin::User {
                    profile.description.clone()
                } else {
                    saved_description()
                };
                let ids: Vec<AppId> = self.selection.iter().cloned().collect();
                store
                    .create(&flat_profile(name.clone(), description, &ids), &taken)
                    .map(|file| {
                        let banner = Banner::ProfileSaved(file.clone());
                        (file, banner)
                    })
            }
            EditMode::Rename => match profile.stored {
                Some(stored) => {
                    let from = profile.name.to_string();
                    store.rename(&stored, &name, &taken).map(|file| {
                        let banner = Banner::ProfileRenamed {
                            from,
                            to: name.to_string(),
                        };
                        (file, banner)
                    })
                }
                None => return Task::none(),
            },
            EditMode::ConfirmDelete => return Task::none(),
        };
        match outcome {
            Ok((file, banner)) => {
                self.reload_user_profiles(Some(file));
                self.answer_with(banner)
            }
            Err(StoreError::Changed(path)) => self.profile_changed_on_disk(path),
            Err(error) => self.refuse_profile_edit(error.into()),
        }
    }

    /// Keeps the edit open and says beside its field why it was refused.
    fn refuse_profile_edit(&mut self, failure: StoreFailure) -> Task<Message> {
        if let Some(edit) = &mut self.profile_edit {
            edit.error = Some(failure);
        }
        self.focus(PROFILE_NAME_FIELD)
    }

    /// The file of a saved profile is not what the window opened: the list is read again, so
    /// that what is shown is what is there, and the person is told.
    fn profile_changed_on_disk(&mut self, path: PathBuf) -> Task<Message> {
        self.reload_user_profiles(None);
        self.answer_with(Banner::ProfileStoreFailed(StoreFailure::Changed(path)))
    }

    /// Writes the ticks into the chosen saved profile, keeping its name and description.
    fn update_chosen_profile(&mut self) -> Task<Message> {
        if !self.can_edit_profiles() || !self.profile_changed() {
            return Task::none();
        }
        let Some(profile) = self.chosen_profile().cloned() else {
            return Task::none();
        };
        let Some(stored) = profile
            .stored
            .filter(|_| profile.origin == ProfileOrigin::User)
        else {
            return Task::none();
        };
        let StoredState::Usable(current) = &stored.state else {
            return Task::none();
        };
        let ids: Vec<AppId> = self.selection.iter().cloned().collect();
        // A profile the window marked usable resolves; if it somehow does not, nothing is
        // written rather than a file that forgets what the profile inherits.
        let resolved = match resolve_in(&self.catalog, current) {
            Ok(resolved) => resolved,
            Err(error) => {
                log::warn!(
                    "the saved profile {} cannot be flattened, so it is not updated: {error}",
                    current.name
                );
                return Task::none();
            }
        };
        let new = reticked_profile(current, &resolved.applications, &ids);
        match self.store().update(&stored, &new) {
            Ok(()) => {
                self.reload_user_profiles(Some(stored.file.clone()));
                // The focus goes to the search: the button that was pressed goes inert, and
                // would take it with it.
                self.answer_with(Banner::ProfileUpdated(profile.name.to_string()))
            }
            Err(StoreError::Changed(path)) => self.profile_changed_on_disk(path),
            Err(error) => self.answer_with(Banner::ProfileStoreFailed(error.into())),
        }
    }

    /// Deletes the saved profile the open question is about.
    fn delete_profile(&mut self) -> Task<Message> {
        let Some(edit) = self
            .profile_edit
            .clone()
            .filter(|edit| edit.mode == EditMode::ConfirmDelete)
        else {
            return Task::none();
        };
        let Some(profile) = self.profiles.get(edit.index).cloned() else {
            return Task::none();
        };
        let Some(stored) = profile
            .stored
            .filter(|_| profile.origin == ProfileOrigin::User)
        else {
            return Task::none();
        };
        let outcome = self.store().delete(&stored);
        let chosen_gone = self.chosen_profile == Some(edit.index);
        let banner = match outcome {
            Ok(()) => {
                self.reload_user_profiles(None);
                if chosen_gone {
                    self.chosen_profile = None;
                }
                Banner::ProfileDeleted(profile.name.to_string())
            }
            Err(StoreError::Changed(path)) => return self.profile_changed_on_disk(path),
            Err(error) => {
                self.reload_user_profiles(None);
                Banner::ProfileStoreFailed(error.into())
            }
        };
        self.answer_with(banner)
    }

    /// Runs `job` off the window thread and turns what it returns into a message.
    fn background<T: Send + 'static>(
        &mut self,
        job: impl FnOnce() -> T + Send + 'static,
        wrap: impl Fn(T) -> Message + Send + 'static,
    ) -> Task<Message> {
        match self.work {
            Work::Background => Task::future(spawn_blocking(job)).then(move |outcome| {
                outcome.map_or_else(Task::none, |value| Task::done(wrap(value)))
            }),
            Work::Inline | Work::Manual => {
                let value = job();
                self.inbox.push_back(wrap(value));
                Task::none()
            }
        }
    }

    fn start_detection(&mut self) -> Task<Message> {
        self.detecting = true;
        let machine = Arc::clone(&self.machine);
        let catalog = Arc::clone(&self.catalog);
        self.background(move || machine.detect(&catalog), Message::Detected)
    }

    /// The notice for a saved update run, which this window does not continue.
    fn update_resume_notice(state: &ResumeState, damaged: usize, folder: PathBuf) -> Banner {
        Banner::UpdateResumeUnsupported {
            plan_id: state.plan_id.clone(),
            ids: state
                .remaining
                .iter()
                .map(AppId::as_str)
                .collect::<Vec<_>>()
                .join(" "),
            count: state.remaining.len(),
            damaged,
            folder,
        }
    }

    /// Looks, on a portable launch, at the run a restart interrupted. The plan stays the
    /// profile's. An install run whose every application left is in the profile is taken up
    /// silently when this plan's run ends; anything else is offered above the plan.
    fn offer_resume_beside_profile(&mut self) {
        let selection = self.selection.clone();
        self.offer_resume(Some(&selection));
    }

    /// Looks for a run a restart interrupted and, when there is one, says so above the page.
    ///
    /// With `profile`, the selection of a portable launch: a saved install run that the
    /// profile covers entirely is not offered, the plan being built is marked as its
    /// continuation instead.
    fn offer_resume(&mut self, profile: Option<&BTreeSet<AppId>>) {
        match scan_resumes(&self.paths.receipts) {
            Ok(scan) => {
                if let Some(state) = scan.newest_pending() {
                    if let Some(profile) = profile
                        && state.kind != OperationKind::Update
                        && state.remaining.iter().all(|id| profile.contains(id))
                    {
                        self.resuming = Some(state.plan_id.clone());
                        if let Some(first) = scan.unreadable.first() {
                            self.notice = Some(
                                Banner::ResumeDamaged {
                                    folder: self.paths.receipts.clone(),
                                    count: scan.unreadable.len(),
                                    cause: first.error.cause(),
                                }
                                .into(),
                            );
                        }
                        return;
                    }
                    let folder = self.paths.receipts.clone();
                    let damaged = scan.unreadable.len();
                    let banner = if state.kind == OperationKind::Update {
                        Self::update_resume_notice(state, damaged, folder)
                    } else {
                        Banner::ResumeAvailable {
                            plan_id: state.plan_id.clone(),
                            count: state.remaining.len(),
                            damaged,
                            folder,
                        }
                    };
                    self.notice = Some(banner.into());
                    self.resume = Some(state.clone());
                } else if let Some(first) = scan.unreadable.first() {
                    self.notice = Some(
                        Banner::ResumeDamaged {
                            folder: self.paths.receipts.clone(),
                            count: scan.unreadable.len(),
                            cause: first.error.cause(),
                        }
                        .into(),
                    );
                }
            }
            Err(error) => log::warn!("cannot look for an interrupted run: {error}"),
        }
    }

    /// Opens the plan for what the interrupted run left. The plan is built afresh by the
    /// planner, in the order that was saved: what the restart finished is detected and left
    /// out, not installed twice.
    ///
    /// A saved update run is refused here, and left saved. The planner this window builds
    /// plans with is the install planner: it would find every application present, build an
    /// empty plan, and the run's own end would then mark the state taken up, so the updates
    /// left would vanish unseen. The notice says what is left and that `winforge update`
    /// updates what is left.
    fn open_resume(&mut self) -> Task<Message> {
        if let Some(state) = self
            .resume
            .as_ref()
            .filter(|state| state.kind == OperationKind::Update)
        {
            let damaged = match self.notice() {
                Some(Banner::UpdateResumeUnsupported { damaged, .. }) => *damaged,
                _ => 0,
            };
            let folder = self.paths.receipts.clone();
            let banner = Self::update_resume_notice(state, damaged, folder);
            return self.say(banner);
        }
        let Some(state) = self.resume.take() else {
            return Task::none();
        };
        self.notice = None;
        self.selection = state.remaining.iter().cloned().collect();
        self.go_to(Place::Plan);
        self.plan_generation += 1;
        let generation = self.plan_generation;
        self.plan = PlanState::Building;
        self.plan_kind = OperationKind::Install;
        self.update_check = None;
        self.resuming = Some(state.plan_id.clone());
        self.start_when_ready = None;
        let machine = Arc::clone(&self.machine);
        let ordered = catalog_in_saved_order(&self.catalog, &state);
        self.background(
            move || machine.build_plan(&ordered, &state.remaining),
            move |result| Message::PlanBuilt { generation, result },
        )
    }

    /// Takes the answer of the planner: the approval handed to this copy is spent on it, and the
    /// run starts by itself when the plan is the one that was approved.
    fn plan_ready(&mut self, result: Result<Plan, EngineCause>) -> Task<Message> {
        // The approval belongs to the first plan built here, whatever it turns out to be: it is
        // spent before anything else happens.
        let approved = self.start_when_ready.take();
        let mut said = Task::none();
        match result {
            Ok(plan) => {
                let mut start = false;
                // An approval always comes from a non-empty plan, so an empty one is a plan
                // that changed.
                if let Some(digest) = approved {
                    if !plan.operations.is_empty() && plan_digest(&plan) == digest {
                        start = true;
                    } else {
                        said = self.say(Banner::PlanChangedSinceApproval);
                    }
                }
                self.plan = PlanState::Ready(Arc::new(plan));
                if start {
                    return self.start_run();
                }
            }
            Err(cause) => self.plan = PlanState::Failed(cause),
        }
        // The way back moved from the line of the page being built to the row of buttons
        // under the plan, and the control that held focus did not survive the move.
        if self.place == Place::Plan {
            return self.focus_primary();
        }
        said
    }

    /// Sets aside the saved run of `plan_id`, which the person does not want offered again.
    ///
    /// Nothing is offered in its place, although an older run may be waiting: its banner would
    /// be drawn where the button just pressed was, and a second press would forget that one
    /// too, unread. It is offered at the next launch.
    fn forget_resume(&mut self, plan_id: &PlanId) -> Task<Message> {
        if let Err(failure) = set_aside(&self.paths, plan_id) {
            if let Some(notice) = &mut self.notice {
                notice.fail_to_forget(failure);
            }
            return Task::none();
        }
        self.notice = None;
        self.resume = None;
        self.focus_primary()
    }

    /// Asks winget, for the whole catalog, what has a newer version, and opens the plan.
    ///
    /// The whole catalog and not what is ticked: the question is "what is out of date here",
    /// asked once, as `winforge status --updates` asks it with no applications named.
    fn check_for_updates(&mut self) -> Task<Message> {
        if !self.can_check_for_updates() {
            return Task::none();
        }
        self.go_to(Place::Plan);
        let wanted = self
            .catalog
            .applications()
            .map(|application| application.id.clone())
            .collect();
        self.start_update_plan(wanted)
    }

    /// Builds the plan that updates `wanted`, off the window thread.
    fn start_update_plan(&mut self, wanted: Vec<AppId>) -> Task<Message> {
        // An update plan is not the resumption of anything: this window never continues a
        // saved update run, so none is ever marked taken up by one.
        self.resuming = None;
        self.start_when_ready = None;
        self.plan_generation += 1;
        let generation = self.plan_generation;
        self.plan = PlanState::Building;
        self.plan_kind = OperationKind::Update;
        self.update_check = None;
        self.update_check_pending = Some(generation);
        let machine = Arc::clone(&self.machine);
        let catalog = Arc::clone(&self.catalog);
        self.background(
            move || machine.plan_updates(&catalog, &wanted),
            move |result| Message::UpdatesPlanned { generation, result },
        )
    }

    fn start_plan(&mut self) -> Task<Message> {
        // A plan built from the selection is not the resumption of anything.
        self.resuming = None;
        self.start_when_ready = None;
        self.plan_generation += 1;
        let generation = self.plan_generation;
        self.plan = PlanState::Building;
        self.plan_kind = OperationKind::Install;
        self.update_check = None;
        let machine = Arc::clone(&self.machine);
        let catalog = Arc::clone(&self.catalog);
        let selection: Vec<AppId> = self.selection.iter().cloned().collect();
        self.background(
            move || machine.build_plan(&catalog, &selection),
            move |result| Message::PlanBuilt { generation, result },
        )
    }

    fn start_run(&mut self) -> Task<Message> {
        let PlanState::Ready(plan) = &self.plan else {
            return Task::none();
        };
        let plan = Arc::clone(plan);
        if plan.operations.is_empty() || self.run.as_ref().is_some_and(RunState::is_running) {
            return Task::none();
        }
        if self.checking_tools {
            return Task::none();
        }
        // Before the administrator prompt, so that none is wasted on a run that cannot work,
        // and as the person's own account, which is the one whose tools the run will use.
        self.checking_tools = true;
        let generation = self.plan_generation;
        let machine = Arc::clone(&self.machine);
        self.background(
            move || machine.missing_tools(&plan),
            move |missing| Message::ToolsChecked {
                generation,
                missing,
            },
        )
    }

    /// Goes on with a run whose tools are all present: asks for elevation when it is needed,
    /// then starts.
    fn begin_run(&mut self) -> Task<Message> {
        let PlanState::Ready(plan) = &self.plan else {
            return Task::none();
        };
        let plan = Arc::clone(plan);
        if plan.operations.is_empty() || self.run.as_ref().is_some_and(RunState::is_running) {
            return Task::none();
        }
        if plan.needs_elevation() && !self.machine.is_elevated() {
            return self.ask_for_elevation();
        }
        let (plan, left_out) = self.split_for_elevated_copy(&plan);
        if plan.operations.is_empty() {
            return Task::none();
        }
        self.left_for_unelevated = left_out;

        let cancel = Arc::new(AtomicBool::new(false));
        let save_remaining = self.closing.begin_run();
        let rows = plan
            .operations
            .iter()
            .map(|operation| Row {
                app_id: operation.app_id.clone(),
                name: operation.app_name.clone(),
                source: operation.source,
                state: RowState::Waiting,
            })
            .collect();
        self.run = Some(RunState {
            plan: Arc::clone(&plan),
            rows,
            finished: 0,
            log: Vec::new(),
            log_open: false,
            cancel: Arc::clone(&cancel),
            cancel_requested: false,
            end: None,
        });
        self.go_to(Place::Progress);
        self.following = Following::default();
        self.notice = None;

        let job = RunJob {
            catalog: Arc::clone(&self.catalog),
            plan,
            receipts_dir: self.paths.receipts.clone(),
            download: run_download_options(&self.paths),
            resumed: self.resuming.clone(),
        };
        let machine = Arc::clone(&self.machine);
        let started = match self.work {
            Work::Background => {
                let stream =
                    spawn_run_saving(machine, job, cancel, save_remaining).map(Message::Run);
                Task::stream(stream).chain(Task::done(Message::RunStreamClosed))
            }
            Work::Manual => Task::none(),
            Work::Inline => {
                let events = Mutex::new(Vec::new());
                let end = machine.run_saving(&job, &cancel, &save_remaining, &|event| {
                    if let Ok(mut held) = events.lock() {
                        held.push(event);
                    }
                });
                let events = events.into_inner().unwrap_or_default();
                self.inbox.extend(events.into_iter().map(Message::Run));
                self.inbox
                    .push_back(Message::Run(RunEvent::Ended(Box::new(end))));
                Task::none()
            }
        };
        // The button that was pressed to get here is on the plan page, which is gone.
        Task::batch([started, self.focus_primary()])
    }

    /// Hands the selection to an elevated copy of this program, which is the one prompt.
    fn ask_for_elevation(&mut self) -> Task<Message> {
        // The digest of the plan on screen travels with the selection: the elevated copy
        // starts the run by itself only when the plan it builds is this one.
        let PlanState::Ready(plan) = &self.plan else {
            return Task::none();
        };
        let digest = plan_digest(plan);
        let kind = plan_kind(plan).unwrap_or(self.plan_kind);
        // An update copy is given the operations of the plan and nothing else: the selection
        // is what is ticked, which an update plan never read, and the catalog is not handed
        // over to be asked about again.
        let ids: Vec<AppId> = match kind {
            OperationKind::Install => self.selection.iter().cloned().collect(),
            OperationKind::Update => plan
                .operations
                .iter()
                .map(|operation| operation.app_id.clone())
                .collect(),
        };
        let outcome = ProfileStore::new(self.paths.scratch.clone())
            .create_timestamped(&ids, saved_description(), jiff::Timestamp::now())
            .map_err(|error| ElevationFailure::NotWritten(save_failure_of(error)))
            .and_then(|file| {
                // The copy does not read the preferences: it is told what is on screen.
                let look = Look {
                    language: WindowLanguage::parse(&current_language()),
                    theme: self.choices.theme,
                };
                self.machine
                    .relaunch_elevated(&file, &digest, kind, look)
                    .map_err(ElevationFailure::Shell)
            });
        match outcome {
            Ok(()) => iced::exit(),
            Err(failure) => self.say(Banner::ElevationFailed(failure)),
        }
    }

    fn apply(&mut self, event: RunEvent) {
        let Some(run) = self.run.as_mut() else {
            return;
        };
        match event {
            RunEvent::Started { total } => run.log.push(LogLine::Started { total }),
            RunEvent::Download(event) => apply_download(run, event),
            RunEvent::Install(event) => apply_install(run, event),
            RunEvent::Ended(end) => {
                for row in &mut run.rows {
                    if end.remaining.contains(&row.app_id) && row.state == RowState::Waiting {
                        row.state = RowState::NotAttempted;
                    }
                }
                run.log.push(LogLine::Ended(end.kind.clone()));
                run.end = Some(end);
                // An update plan is spent by its run: it was built from what winget offered
                // before the run, so opening the plan place again must not offer the same
                // updates a second time. The check is asked again from the updates place.
                if run.kind() == OperationKind::Update {
                    self.plan = PlanState::None;
                }
                // The saved state was marked by the run itself, under the run lock.
                self.resuming = None;
                if self.place == Place::Progress {
                    self.go_to(Place::Afterwards);
                }
            }
        }
    }

    /// The run's thread ended. If it never said the run was over, say so.
    fn close_stream(&mut self) {
        let Some(run) = self.run.as_mut().filter(|run| run.is_running()) else {
            return;
        };
        let remaining: Vec<AppId> = run
            .rows
            .iter()
            .filter(|row| !matches!(row.state, RowState::Finished(_)))
            .map(|row| row.app_id.clone())
            .collect();
        let end = RunEnd {
            kind: EndKind::Aborted(AbortCause::EndedWithoutReport),
            receipt: Receipt {
                format: RECEIPT_FORMAT,
                plan_id: run.plan.id.clone(),
                started_at: jiff::Timestamp::now(),
                finished_at: None,
                entries: Vec::new(),
            },
            // The run wrote a receipt after each operation: name it only if it is there.
            receipt_path: winforge_engine::receipts::receipt_path(
                &self.paths.receipts,
                &run.plan.id,
            )
            .ok()
            .filter(|path| path.is_file()),
            remaining,
            warnings: Vec::new(),
        };
        self.apply(RunEvent::Ended(Box::new(end)));
    }

    /// Opens a file or a folder and, when the shell refuses, says so in place of the notice.
    fn open(&mut self, path: &Path) -> Task<Message> {
        if let Err(failure) = self.machine.open(path) {
            self.notice = Some(Banner::OpenFailed(failure).into());
        }
        Task::none()
    }

    /// Opens what a button on the banner points at. A refusal is said beside the banner, never
    /// in its place: the offer or the command it carries must survive an attempt to reach a
    /// file. Only a click on the banner itself comes here, so the failure is always about it.
    fn open_from_banner(&mut self, path: &Path) -> Task<Message> {
        let opened = self.machine.open(path);
        self.say_open_failure(opened);
        Task::none()
    }

    /// Says beside the banner on show that opening something from it failed, or in a banner
    /// of its own when none is on show, so the banner that offered the gesture stays readable.
    fn say_open_failure(&mut self, opened: Result<(), ShellFailure>) {
        match (opened, &mut self.notice) {
            (Err(failure), Some(notice)) => notice.fail_to_open(failure),
            (Err(failure), None) => self.notice = Some(Banner::OpenFailed(failure).into()),
            (Ok(()), _) => {}
        }
    }

    fn save_profile(&mut self) {
        // A relay copy may run as another account, whose documents folder is not the
        // person's: it saves nothing, and the button is not shown.
        if !self.can_edit_profiles() {
            return;
        }
        let selection: Vec<AppId> = self.selection.iter().cloned().collect();
        let saved = self.store().create_timestamped(
            &selection,
            saved_description(),
            jiff::Timestamp::now(),
        );
        match saved {
            Ok(file) => {
                self.reload_user_profiles(None);
                self.notice = Some(Banner::ProfileSaved(file).into());
            }
            Err(error) => {
                self.notice = Some(Banner::ProfileSaveFailed(save_failure_of(error)).into());
            }
        }
    }

    /// The window's title.
    #[must_use]
    pub fn title(&self) -> String {
        crate::i18n::fl!("window-title")
    }

    /// Keyboard shortcuts that act on the whole window.
    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            event::listen_with(shortcut),
            window::close_requests().map(Message::CloseRequested),
        ])
    }
}

/// Asks the toolkit to bring the focused control into view. It is chained after what moves
/// focus or changes what fits, never batched with it: a batch gives no order.
fn reveal_focused() -> Task<Message> {
    iced::advanced::widget::operate(scroll::reveal_focused())
}

/// Asks the toolkit to start the view of the list of applications at `part` of what it holds.
/// Nothing moves when that part is not drawn.
fn start_list_at(part: &'static str) -> Task<Message> {
    iced::advanced::widget::operate(scroll::start_at(APPLICATIONS_LIST, part))
}

/// Turns a key press into a window-wide message. Tab is taken whatever else saw it first: no
/// widget uses it, and the toolkit does not move focus on its own. The keys that read on in a
/// long page (the arrows, Page Up, Page Down, Home and End, with no modifier) are taken only
/// when no widget took them, which is what lets a field keep Home and End and a row that holds
/// focus keep the arrows.
///
/// A shortcut made of a character asks for the command key without Alt: Ctrl+Alt is how some
/// keyboards type a character, and typing must not zoom or jump to the search. The character
/// decides first. When it is no shortcut, the zoom is still reset by the key that types a 0 once
/// its modifiers apply, or that is the 0 of the top row by its place: with Ctrl held, a numeric
/// pad names its 0 Insert, and a French top row reads an accented a there.
pub fn shortcut(
    event: iced::Event,
    status: event::Status,
    _window: iced::window::Id,
) -> Option<Message> {
    use iced::keyboard::Key;
    use iced::keyboard::key::Named;

    let iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key,
        physical_key,
        modifiers,
        ..
    }) = event
    else {
        return None;
    };
    let commands = modifiers.command() && !modifiers.alt();
    match key.as_ref() {
        Key::Named(Named::Tab) => Some(if modifiers.shift() {
            Message::FocusPrevious
        } else {
            Message::FocusNext
        }),
        Key::Named(Named::Escape) => Some(Message::Escape),
        // The keys that read on are the window's only when nothing else took them: a field
        // that is typed in keeps Home and End, and a row that holds focus keeps the arrows.
        Key::Named(named) if status == event::Status::Ignored && modifiers.is_empty() => {
            ScrollKey::of(named).map(Message::Scroll)
        }
        Key::Character("f" | "F") if commands => Some(Message::FocusSearch),
        Key::Character("+" | "=") if commands => Some(Message::ZoomIn),
        Key::Character("-") if commands => Some(Message::ZoomOut),
        Key::Character("0") if commands => Some(Message::ZoomReset),
        // A named key reaches this too: the 0 of the numeric pad arrives as Insert.
        _ if commands && is_zero_key(&modified_key, physical_key) => Some(Message::ZoomReset),
        _ => None,
    }
}

/// Whether a press stands for the 0 although its own character does not say so.
fn is_zero_key(modified_key: &keyboard::Key, physical_key: keyboard::key::Physical) -> bool {
    use keyboard::key::{Code, Physical};

    matches!(modified_key.as_ref(), keyboard::Key::Character("0"))
        || physical_key == Physical::Code(Code::Digit0)
}

/// The description given to a profile saved from the window without one of its own.
fn saved_description() -> String {
    crate::i18n::fl!("profile-saved-description")
}

/// Marks the saved run of `plan_id` as taken up and throws away what it had downloaded, under
/// the run lock, which is not waited for. It is done on the window's thread: one rename and one
/// folder. A folder that cannot be removed is only logged, since the run is set aside by then.
fn set_aside(paths: &Paths, plan_id: &PlanId) -> Result<(), ForgetFailure> {
    let _lock = acquire_run_lock(&paths.receipts).map_err(|error| match error {
        RunLockError::Busy => ForgetFailure::AnotherRun,
        RunLockError::Engine(error) => ForgetFailure::NotSetAside(error.cause()),
    })?;
    mark_resume_taken_up(&paths.receipts, plan_id)
        .map_err(|error| ForgetFailure::NotSetAside(error.cause()))?;
    if let Err(error) = discard_plan_downloads(&paths.downloads, plan_id) {
        log::warn!("cannot remove the downloads of the forgotten run: {error}");
    }
    Ok(())
}

/// The download options of a run: the folder under `paths`, and the hosts named in the shipped
/// download-hosts data file added to the allowed ones, as the command line does. Without them a
/// release download that redirects to another host is refused at the redirect. A data file that
/// cannot be read leaves only the catalog's own hosts allowed, which refuses rather than
/// permits; the failure is logged.
fn run_download_options(paths: &Paths) -> DownloadOptions {
    let mut options = DownloadOptions {
        work_root: paths.downloads.clone(),
        ..DownloadOptions::default()
    };
    let hosts = shipped_download_hosts().unwrap_or_else(|error| {
        log::error!("the shipped download hosts cannot be read: {error}");
        Vec::new()
    });
    options
        .allowed_hosts
        .extend(hosts.into_iter().map(|host| host.name));
    options
}

/// What can be installed on this computer, for every application of the catalog.
fn availability_in(config: &Config) -> BTreeMap<AppId, Availability> {
    let environment = config.machine.environment();
    config
        .catalog
        .applications()
        .map(|application| {
            (
                application.id.clone(),
                availability(application, environment),
            )
        })
        .collect()
}

fn apply_download(run: &mut RunState, event: DownloadEvent) {
    match event {
        DownloadEvent::Started { app_id, .. } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Downloading {
                    done: 0,
                    total: None,
                };
            }
            run.log.push(LogLine::DownloadStarted { name });
        }
        DownloadEvent::Progress {
            app_id,
            done,
            total,
        } => {
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Downloading { done, total };
            }
        }
        DownloadEvent::Finished { app_id, bytes, .. } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Downloaded;
            }
            run.log.push(LogLine::DownloadFinished { name, bytes });
        }
        DownloadEvent::Failed { app_id, cause } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::DownloadFailed(cause.clone());
            }
            run.log.push(LogLine::DownloadFailed { name, cause });
        }
    }
}

fn apply_install(run: &mut RunState, event: ProgressEvent) {
    match event {
        ProgressEvent::OperationStarted { app_id, .. } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id)
                && !matches!(row.state, RowState::DownloadFailed(_))
            {
                row.state = RowState::Installing;
            }
            run.log.push(LogLine::Installing { name });
        }
        ProgressEvent::Retrying {
            app_id,
            attempt,
            of,
        } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Retrying { attempt, of };
            }
            run.log.push(LogLine::Retrying { name, attempt, of });
        }
        ProgressEvent::WaitingForDetection { app_id, attempt } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Checking { attempt };
            }
            run.log.push(LogLine::Checking { name, attempt });
        }
        ProgressEvent::Notice { app_id, message } => {
            let name = run.name_of(&app_id);
            run.log.push(LogLine::Notice { name, message });
        }
        ProgressEvent::OperationFinished {
            app_id, outcome, ..
        } => {
            let name = run.name_of(&app_id);
            if let Some(row) = run.row_mut(&app_id) {
                row.state = RowState::Finished(outcome.clone());
            }
            run.finished += 1;
            run.log.push(LogLine::Finished { name, outcome });
        }
        ProgressEvent::RunStarted { .. }
        | ProgressEvent::Stopped { .. }
        | ProgressEvent::Finished { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use winforge_core::catalog::hosts::shipped_download_hosts;

    use winforge_engine::profile_store::ProfileStore;

    use super::{Paths, run_download_options};

    #[test]
    fn run_download_options_allow_the_hosts_of_the_shipped_data_file() {
        let paths = Paths::under(Path::new("root"));

        let options = run_download_options(&paths);

        for host in shipped_download_hosts().unwrap() {
            assert!(options.allowed_hosts.contains(&host.name), "{}", host.name);
        }

        // This host is named only in catalog/download-hosts.toml, not in any catalog entry.
        assert!(
            options
                .allowed_hosts
                .iter()
                .any(|host| host == "release-assets.githubusercontent.com")
        );
        assert_eq!(options.work_root, paths.downloads);
    }

    #[test]
    fn a_saved_profile_is_named_to_the_millisecond() {
        let folder = tempfile::tempdir().unwrap();

        let file = ProfileStore::new(folder.path())
            .create_timestamped(&[], String::new(), jiff::Timestamp::now())
            .unwrap();

        let name = file
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap();
        let moment = name.strip_prefix("selection-").unwrap();
        let (day, time) = moment.split_once('-').unwrap();
        assert_eq!(day.len(), 8, "{moment}");
        assert_eq!(
            time.len(),
            9,
            "six digits of time and three of milliseconds: {moment}"
        );
        assert!(moment.chars().all(|c| c.is_ascii_digit() || c == '-'));
    }

    #[test]
    fn a_folder_of_the_same_name_is_left_alone_and_the_save_reports_a_failure() {
        let folder = tempfile::tempdir().unwrap();
        let moment = jiff::Timestamp::from_millisecond(1_796_817_600_123).unwrap();
        let name = format!(
            "selection-{}{:03}",
            moment.strftime("%Y%m%d-%H%M%S"),
            moment.subsec_millisecond()
        );
        let taken = folder.path().join(name);
        std::fs::create_dir_all(&taken).unwrap();
        std::fs::write(taken.join("profile.toml"), "mine").unwrap();

        let outcome =
            ProfileStore::new(folder.path()).create_timestamped(&[], String::new(), moment);

        assert!(outcome.is_err());
        assert_eq!(
            std::fs::read_to_string(taken.join("profile.toml")).unwrap(),
            "mine"
        );
    }
}
