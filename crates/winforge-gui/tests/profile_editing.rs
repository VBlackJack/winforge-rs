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

//! Saved profiles changed from the Applications page: saved under another name, updated,
//! renamed and deleted, on a temporary folder and with a fake computer.

mod support;

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tempfile::TempDir;
use winforge_core::catalog::Catalog;
use winforge_core::catalog::toml_io::read_profile;
use winforge_core::ids::{AppId, Priority, ProfileName};
use winforge_core::profile::{Profile, ProfileEntry, resolve};
use winforge_engine::plan_digest;
use winforge_engine::profile_store::{ProfileStore, Taken, flat_profile};
use winforge_gui::app::{
    App, EditMode, Message, PROFILE_CANCEL_BUTTON, PROFILE_NAME_FIELD, Place, PlanState,
    SEARCH_FIELD, Work,
};
use winforge_gui::launch::Banner;
use winforge_gui::model::{ProfileOrigin, ProfileProblem, StoreFailure};

use support::{
    FakeMachine, WINDOW, app_id, app_with, application, catalog_of, config, draw, feed, is_marked,
    shows, text_containing_any,
};

const SHIPPED: &str = "everything";
const PER_USER_SENTENCE: &str = "Installed only for the account running WinForge: other users of this computer will not have it.";

fn catalog() -> Catalog {
    let mut alpha = application("alpha", "Alpha", "utility", 10);
    alpha.install.per_user = true;
    let mut catalog = catalog_of(vec![
        alpha,
        application("beta", "Beta", "utility", 20),
        application("gamma", "Gamma", "utility", 30),
    ]);
    catalog.insert_profile(Profile {
        format: None,
        name: ProfileName::new(SHIPPED).unwrap(),
        description: "Ticks two".to_owned(),
        inherits: Vec::new(),
        applications: flat_profile(
            ProfileName::new(SHIPPED).unwrap(),
            String::new(),
            &[app_id("alpha"), app_id("beta")],
        )
        .applications,
        settings: Vec::new(),
    });
    catalog
}

fn ids(values: &[&str]) -> BTreeSet<AppId> {
    values.iter().map(|value| app_id(value)).collect()
}

fn profiles_folder(dir: &TempDir) -> PathBuf {
    dir.path().join("profiles")
}

fn store(dir: &TempDir) -> ProfileStore {
    ProfileStore::new(profiles_folder(dir))
}

/// Saves a profile named `name` ticking `applications` straight into the store.
fn save_user(dir: &TempDir, name: &str, applications: &[&str]) -> PathBuf {
    let ticked: Vec<AppId> = applications.iter().map(|id| app_id(id)).collect();
    let profile = flat_profile(ProfileName::new(name).unwrap(), "Mine".to_owned(), &ticked);
    store(dir).create(&profile, &|_| None).unwrap()
}

fn window(dir: &TempDir) -> App {
    app_with(config(
        Arc::new(FakeMachine::new()),
        catalog(),
        dir.path(),
        None,
        Work::Inline,
    ))
}

fn index_of(app: &App, name: &str) -> usize {
    app.profiles()
        .iter()
        .position(|profile| profile.name.as_str() == name)
        .unwrap_or_else(|| panic!("{name} is on offer"))
}

fn choose(app: &mut App, name: &str) {
    let index = index_of(app, name);
    feed(app, [Message::ProfileChosen(Some(index))]);
}

fn open(app: &mut App, name: &str, mode: EditMode) {
    let index = index_of(app, name);
    feed(app, [Message::ProfileEditOpen { index, mode }]);
}

fn type_name(app: &mut App, name: &str) {
    feed(app, [Message::ProfileEditInput(name.to_owned())]);
}

/// Whether pressing `label` sends a message.
fn press(app: &App, label: &str) -> Vec<Message> {
    let mut ui = draw(app, WINDOW);
    ui.click(label).expect("the button is drawn");
    ui.into_messages()
}

fn declared_ids(file: &Path) -> BTreeSet<AppId> {
    read_profile(file)
        .unwrap()
        .applications
        .iter()
        .map(|entry| entry.app_id.clone())
        .collect()
}

#[test]
fn a_shipped_profile_offers_only_save_as_with_a_suggested_name() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    choose(&mut app, SHIPPED);

    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(&mut ui, "Save as"));
        for refused in ["Update profile", "Rename", "Delete"] {
            assert!(!shows(&mut ui, refused), "{refused} is not offered");
        }
        assert!(shows(
            &mut ui,
            "A profile that ships with WinForge is never changed. Save a copy under another name to adapt it."
        ));
    }
    let messages = press(&app, "Save as");
    assert!(
        matches!(
            messages.as_slice(),
            [Message::ProfileEditOpen {
                mode: EditMode::SaveAs,
                ..
            }]
        ),
        "{messages:?}"
    );
    feed(&mut app, messages);

    let edit = app.profile_edit().expect("the name field is open");
    assert_eq!(edit.mode, EditMode::SaveAs);
    assert_eq!(edit.field, "everything-2", "the suggestion is prefilled");
    assert_eq!(app.last_focus_request(), Some(PROFILE_NAME_FIELD));
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "Lower case letters, digits, hyphens and dots only."
    ));
}

#[test]
fn save_as_creates_a_user_profile_that_is_listed_and_chosen() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    choose(&mut app, SHIPPED);
    open(&mut app, SHIPPED, EditMode::SaveAs);
    type_name(&mut app, "my-copy");
    feed(&mut app, [Message::ProfileEditSubmit]);

    let file = profiles_folder(&dir).join("my-copy").join("profile.toml");
    assert_eq!(declared_ids(&file), ids(&["alpha", "beta"]));
    assert!(app.profile_edit().is_none());
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    assert!(matches!(app.notice(), Some(Banner::ProfileSaved(saved)) if *saved == file));
    let chosen = app.chosen_profile().expect("the new profile is chosen");
    assert_eq!(chosen.name.as_str(), "my-copy");
    assert_eq!(chosen.origin, ProfileOrigin::User);
    let mut ui = draw(&app, WINDOW);
    assert!(
        is_marked(&mut ui, "my-copy (saved by you)"),
        "the new profile is the one marked as current in the chooser"
    );
    assert!(shows(&mut ui, "Update profile"), "it can now be edited");
}

#[test]
fn save_as_refuses_a_shipped_name_a_device_name_and_a_malformed_name_with_a_visible_reason() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    choose(&mut app, SHIPPED);
    open(&mut app, SHIPPED, EditMode::SaveAs);

    type_name(&mut app, SHIPPED);
    feed(&mut app, [Message::ProfileEditSubmit]);
    assert!(
        matches!(
            app.profile_edit().and_then(|edit| edit.error.clone()),
            Some(StoreFailure::Taken {
                by: Taken::Shipped,
                ..
            })
        ),
        "{:?}",
        app.profile_edit()
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "The name everything belongs to a profile that ships with WinForge. Choose another one."
        ));
    }

    type_name(&mut app, "con");
    feed(&mut app, [Message::ProfileEditSubmit]);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "con is a reserved Windows name and cannot be used."
        ));
    }

    type_name(&mut app, "Bad Name");
    feed(&mut app, [Message::ProfileEditSubmit]);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "This name cannot be used: it may only contain lower case ASCII letters, digits, hyphens and dots."
        ));
    }

    assert!(app.profile_edit().is_some(), "the field stays open");
    assert!(store(&dir).list().is_empty(), "nothing was written");
}

#[test]
fn update_is_disabled_until_the_ticks_differ_then_rewrites_the_file() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha", "beta"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");
    assert!(!app.profile_changed());

    assert!(press(&app, "Update profile").is_empty(), "disabled");
    let before = std::fs::read_to_string(&file).unwrap();
    feed(&mut app, [Message::ProfileUpdate]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "The ticks are the ones of the profile: there is nothing to update."
        ));
    }

    feed(&mut app, [Message::Toggled(app_id("gamma"), true)]);
    assert!(app.profile_changed());
    let messages = press(&app, "Update profile");
    assert!(
        matches!(messages.as_slice(), [Message::ProfileUpdate]),
        "{messages:?}"
    );
    feed(&mut app, messages);

    let saved = read_profile(&file).unwrap();
    assert_eq!(saved.name.as_str(), "mine", "the name is kept");
    assert_eq!(saved.description, "Mine", "the description is kept");
    assert_eq!(declared_ids(&file), ids(&["alpha", "beta", "gamma"]));
    assert!(matches!(app.notice(), Some(Banner::ProfileUpdated(name)) if name == "mine"));
    assert!(!app.profile_changed(), "the profile now is the ticks");
    assert_eq!(app.chosen_profile().unwrap().name.as_str(), "mine");
    assert_eq!(
        app.last_focus_request(),
        Some(SEARCH_FIELD),
        "the button that was pressed is inert now"
    );
}

/// Saves a profile that inherits the shipped one and declares `own` itself.
fn save_inheriting(dir: &TempDir, name: &str, own: Vec<ProfileEntry>) -> PathBuf {
    let profile = Profile {
        format: None,
        name: ProfileName::new(name).unwrap(),
        description: "Mine".to_owned(),
        inherits: vec![ProfileName::new(SHIPPED).unwrap()],
        applications: own,
        settings: Vec::new(),
    };
    store(dir).create(&profile, &|_| None).unwrap()
}

fn own_entry(id: &str, selected: bool, priority: Option<u16>) -> ProfileEntry {
    ProfileEntry {
        app_id: app_id(id),
        selected,
        priority: priority.map(|value| Priority::new(value).unwrap()),
    }
}

/// What the file at `file` ticks once it is read back and flattened with the shipped profile.
fn ticked_after_resolving(file: &Path) -> BTreeSet<AppId> {
    let saved = read_profile(file).unwrap();
    let mut known: std::collections::BTreeMap<ProfileName, Profile> = catalog()
        .profiles()
        .map(|shipped| (shipped.name.clone(), shipped.clone()))
        .collect();
    known.insert(saved.name.clone(), saved.clone());
    resolve(&saved, &known)
        .unwrap()
        .selected()
        .map(|entry| entry.app_id.clone())
        .collect()
}

fn update_with(dir: &TempDir, name: &str, toggles: &[(&str, bool)]) {
    let mut app = window(dir);
    choose(&mut app, name);
    for (id, on) in toggles {
        feed(&mut app, [Message::Toggled(app_id(id), *on)]);
    }
    feed(&mut app, [Message::ProfileUpdate]);
}

#[test]
fn updating_a_profile_that_inherits_keeps_what_it_inherits() {
    let dir = TempDir::new().unwrap();
    let file = save_inheriting(&dir, "mine", vec![own_entry("alpha", true, None)]);
    update_with(&dir, "mine", &[("gamma", true)]);
    let saved = read_profile(&file).unwrap();
    assert_eq!(saved.inherits, vec![ProfileName::new(SHIPPED).unwrap()]);
    assert_eq!(
        ticked_after_resolving(&file),
        ids(&["alpha", "beta", "gamma"])
    );
}

#[test]
fn updating_a_profile_keeps_the_priority_of_the_entries_it_declares() {
    let dir = TempDir::new().unwrap();
    let file = save_inheriting(&dir, "mine", vec![own_entry("alpha", true, Some(5))]);
    update_with(&dir, "mine", &[("gamma", true)]);
    let saved = read_profile(&file).unwrap();
    let alpha = saved
        .applications
        .iter()
        .find(|entry| entry.app_id == app_id("alpha"))
        .expect("alpha is still declared");
    assert_eq!(alpha.priority, Some(Priority::new(5).unwrap()));
}

#[test]
fn unticking_what_only_the_parent_ticks_is_written_as_an_own_unticked_entry() {
    let dir = TempDir::new().unwrap();
    let file = save_inheriting(&dir, "mine", vec![own_entry("alpha", true, None)]);
    update_with(&dir, "mine", &[("beta", false)]);
    let saved = read_profile(&file).unwrap();
    assert_eq!(
        saved.applications,
        vec![
            own_entry("alpha", true, None),
            own_entry("beta", false, None)
        ]
    );
    assert_eq!(ticked_after_resolving(&file), ids(&["alpha"]));
}

#[test]
fn unticking_everything_the_file_declares_is_saved_while_the_parent_still_ticks() {
    let dir = TempDir::new().unwrap();
    let file = save_inheriting(&dir, "mine", vec![own_entry("gamma", true, None)]);
    update_with(&dir, "mine", &[("gamma", false), ("beta", false)]);
    let saved = read_profile(&file).unwrap();
    assert!(saved.applications.iter().all(|entry| !entry.selected));
    assert_eq!(ticked_after_resolving(&file), ids(&["alpha"]));
}

#[test]
fn ticking_what_only_the_parent_names_keeps_the_order_the_parent_gave_it() {
    let dir = TempDir::new().unwrap();
    let mut catalog = catalog();
    catalog.insert_profile(Profile {
        format: None,
        name: ProfileName::new("ranked").unwrap(),
        description: "Ranks gamma".to_owned(),
        inherits: Vec::new(),
        applications: vec![
            own_entry("alpha", true, None),
            own_entry("gamma", false, Some(7)),
        ],
        settings: Vec::new(),
    });
    let profile = Profile {
        format: None,
        name: ProfileName::new("mine").unwrap(),
        description: "Mine".to_owned(),
        inherits: vec![ProfileName::new("ranked").unwrap()],
        applications: vec![own_entry("beta", true, None)],
        settings: Vec::new(),
    };
    let file = store(&dir).create(&profile, &|_| None).unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        catalog,
        dir.path(),
        None,
        Work::Inline,
    ));
    choose(&mut app, "mine");
    feed(
        &mut app,
        [
            Message::Toggled(app_id("gamma"), true),
            Message::ProfileUpdate,
        ],
    );
    let saved = read_profile(&file).unwrap();
    let gamma = saved
        .applications
        .iter()
        .find(|entry| entry.app_id == app_id("gamma"))
        .expect("gamma is written");
    assert!(gamma.selected);
    assert_eq!(gamma.priority, Some(Priority::new(7).unwrap()));
}

#[test]
fn ticking_what_nobody_names_is_written_as_an_own_ticked_entry() {
    let dir = TempDir::new().unwrap();
    let file = save_inheriting(&dir, "mine", vec![own_entry("alpha", true, None)]);
    update_with(&dir, "mine", &[("gamma", true)]);
    let saved = read_profile(&file).unwrap();
    assert_eq!(
        saved.applications,
        vec![
            own_entry("alpha", true, None),
            own_entry("gamma", true, None)
        ]
    );
}

#[test]
fn update_after_the_file_changed_elsewhere_says_so_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");
    feed(&mut app, [Message::Toggled(app_id("beta"), true)]);

    let mut elsewhere = std::fs::read_to_string(&file).unwrap();
    elsewhere.push_str("# edited by hand\n");
    std::fs::write(&file, &elsewhere).unwrap();
    feed(&mut app, [Message::ProfileUpdate]);

    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        elsewhere,
        "the other edit is not overwritten"
    );
    assert!(
        matches!(
            app.notice(),
            Some(Banner::ProfileStoreFailed(StoreFailure::Changed(path))) if *path == file
        ),
        "{:?}",
        app.notice()
    );
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    let mut ui = draw(&app, WINDOW);
    assert!(text_containing_any(&mut ui, &["changed since WinForge read it"]).is_some());
}

#[test]
fn rename_moves_the_profile_and_refuses_a_taken_name() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, "one", &["alpha"]);
    save_user(&dir, "two", &["beta"]);
    let mut app = window(&dir);
    choose(&mut app, "one");
    open(&mut app, "one", EditMode::Rename);
    assert_eq!(app.profile_edit().unwrap().field, "one");

    type_name(&mut app, "two");
    feed(&mut app, [Message::ProfileEditSubmit]);
    assert!(matches!(
        app.profile_edit().and_then(|edit| edit.error.clone()),
        Some(StoreFailure::Taken {
            by: Taken::User(_),
            ..
        })
    ));
    type_name(&mut app, SHIPPED);
    feed(&mut app, [Message::ProfileEditSubmit]);
    assert!(matches!(
        app.profile_edit().and_then(|edit| edit.error.clone()),
        Some(StoreFailure::Taken {
            by: Taken::Shipped,
            ..
        })
    ));

    type_name(&mut app, "uno");
    feed(&mut app, [Message::ProfileEditSubmit]);
    assert!(
        profiles_folder(&dir)
            .join("uno")
            .join("profile.toml")
            .is_file()
    );
    assert!(!profiles_folder(&dir).join("one").exists());
    assert!(matches!(
        app.notice(),
        Some(Banner::ProfileRenamed { from, to }) if from == "one" && to == "uno"
    ));
    assert_eq!(app.chosen_profile().unwrap().name.as_str(), "uno");
    assert!(app.profile_edit().is_none());
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
}

#[test]
fn delete_asks_first_with_focus_on_cancel_and_escape_cancels() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");

    let messages = press(&app, "Delete");
    feed(&mut app, messages);
    assert_eq!(app.profile_edit().unwrap().mode, EditMode::ConfirmDelete);
    assert_eq!(
        app.last_focus_request(),
        Some(PROFILE_CANCEL_BUTTON),
        "the safe answer is under the keyboard"
    );
    {
        let mut ui = draw(&app, WINDOW);
        assert!(shows(
            &mut ui,
            "Delete the profile mine? Its file will be removed and this cannot be undone."
        ));
        assert!(shows(&mut ui, "Cancel"));
    }

    feed(&mut app, [Message::Escape]);
    assert!(app.profile_edit().is_none(), "Escape cancels the question");
    assert!(file.is_file(), "nothing was deleted");
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    assert_eq!(app.place(), Place::Applications);

    open(&mut app, "mine", EditMode::ConfirmDelete);
    feed(&mut app, [Message::ProfileDeleteConfirmed]);
    assert!(!file.exists());
    assert!(!profiles_folder(&dir).join("mine").exists());
    assert!(
        app.profiles()
            .iter()
            .all(|profile| profile.origin != ProfileOrigin::User),
        "the chooser is refreshed"
    );
    assert!(app.chosen_profile().is_none());
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    assert!(matches!(app.notice(), Some(Banner::ProfileDeleted(name)) if name == "mine"));
}

#[test]
fn delete_after_the_file_changed_elsewhere_says_so_and_deletes_nothing() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");
    open(&mut app, "mine", EditMode::ConfirmDelete);

    let mut elsewhere = std::fs::read_to_string(&file).unwrap();
    elsewhere.push_str("# edited by hand\n");
    std::fs::write(&file, &elsewhere).unwrap();
    feed(&mut app, [Message::ProfileDeleteConfirmed]);

    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        elsewhere,
        "the file is left in place"
    );
    assert!(
        matches!(
            app.notice(),
            Some(Banner::ProfileStoreFailed(StoreFailure::Changed(path))) if *path == file
        ),
        "{:?}",
        app.notice()
    );
    assert!(
        app.profiles()
            .iter()
            .any(|profile| profile.origin == ProfileOrigin::User),
        "the list is read again and still has it"
    );
    assert_eq!(app.last_focus_request(), Some(SEARCH_FIELD));
    let mut ui = draw(&app, WINDOW);
    assert!(text_containing_any(&mut ui, &["changed since WinForge read it"]).is_some());
}

#[test]
fn an_unusable_saved_profile_is_listed_disabled_and_offers_only_delete() {
    let dir = TempDir::new().unwrap();
    let broken = profiles_folder(&dir).join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("profile.toml"), "this is [not toml").unwrap();
    let unknown = save_user(&dir, "unknown-app", &["no-such-app"]);
    let mut app = window(&dir);

    let index = index_of(&app, "broken");
    let entry = &app.profiles()[index];
    assert!(matches!(entry.problem, Some(ProfileProblem::Unreadable(_))));
    let other = &app.profiles()[index_of(&app, "unknown-app")];
    assert!(matches!(
        other.problem,
        Some(ProfileProblem::Unresolvable(_))
    ));

    {
        let mut ui = draw(&app, WINDOW);
        assert!(
            text_containing_any(&mut ui, &["The saved profile", "cannot be used"]).is_some(),
            "the reason is visible text"
        );
        assert!(shows(&mut ui, "broken (saved by you)"), "it is listed");
    }
    assert!(
        press(&app, "broken (saved by you)").is_empty(),
        "its button is disabled"
    );
    feed(&mut app, [Message::ProfileChosen(Some(index))]);
    assert!(app.chosen_profile().is_none(), "it is never chosen");

    open(&mut app, "unknown-app", EditMode::ConfirmDelete);
    assert_eq!(app.last_focus_request(), Some(PROFILE_CANCEL_BUTTON));
    feed(&mut app, [Message::ProfileDeleteConfirmed]);
    assert!(!unknown.exists());
    assert!(broken.join("profile.toml").is_file(), "the other stays");
}

#[test]
fn nothing_ticked_refuses_update_and_save_as_with_a_reason() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = window(&dir);
    choose(&mut app, "mine");
    feed(&mut app, [Message::Toggled(app_id("alpha"), false)]);
    assert!(app.selection().is_empty());

    let before = std::fs::read_to_string(&file).unwrap();
    feed(&mut app, [Message::ProfileUpdate]);
    open(&mut app, "mine", EditMode::SaveAs);
    assert!(app.profile_edit().is_none(), "save as does not open");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert!(press(&app, "Update profile").is_empty());
    assert!(press(&app, "Save as").is_empty());
    let mut ui = draw(&app, WINDOW);
    assert!(shows(
        &mut ui,
        "Tick at least one application to save or update a profile."
    ));
}

#[test]
fn the_name_field_is_submitted_with_enter() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    choose(&mut app, SHIPPED);
    open(&mut app, SHIPPED, EditMode::SaveAs);

    let mut ui = draw(&app, WINDOW);
    ui.click("everything-2").expect("the field is drawn");
    let _ = ui.tap_key(iced::keyboard::Key::Named(
        iced::keyboard::key::Named::Enter,
    ));
    let messages = ui.into_messages();
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::ProfileEditSubmit)),
        "{messages:?}"
    );
}

#[test]
fn an_elevated_copy_edits_and_saves_no_profile() {
    let dir = TempDir::new().unwrap();
    let machine = Arc::new(FakeMachine::new());
    let handed = dir.path().join("handed");
    std::fs::create_dir_all(&handed).unwrap();
    let mut text = String::from("name = \"selection-test\"\ndescription = \"handed over\"\n");
    write!(
        text,
        "\n[[applications]]\napp_id = \"beta\"\nselected = true\n"
    )
    .unwrap();
    std::fs::write(handed.join("profile.toml"), text).unwrap();
    let launch = |digest: &str| {
        let mut config = config(
            Arc::clone(&machine),
            catalog(),
            dir.path(),
            None,
            Work::Inline,
        );
        config.profile_argument = Some(handed.join("profile.toml"));
        config.approved_digest = Some(digest.to_owned());
        app_with(config)
    };

    // First with a digest that does not match, to learn the digest of the plan it builds.
    let mut app = launch("not the digest");
    assert!(app.is_elevated_copy());
    let PlanState::Ready(plan) = app.plan().clone() else {
        panic!("the plan is built: {:?}", app.plan());
    };
    feed(&mut app, [Message::Navigate(Place::Applications)]);
    {
        let mut ui = draw(&app, WINDOW);
        for hidden in ["Save as", "Update profile", "Rename", "Delete"] {
            assert!(!shows(&mut ui, hidden), "{hidden} is not offered");
        }
    }
    feed(&mut app, [Message::SaveProfile]);
    assert!(!profiles_folder(&dir).exists(), "nothing is saved");

    // Then with the right one, which runs by itself and reaches the Afterwards page.
    let app = launch(&plan_digest(&plan));
    assert_eq!(app.place(), Place::Afterwards);
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Show the folder"));
    assert!(
        !shows(&mut ui, "Save this selection as a profile"),
        "no save button in the elevated copy"
    );
}

/// The window opened with `--profile` on a file holding `text`, and with `digest` as the
/// approved plan when there is one.
fn handed_window(dir: &TempDir, text: &str, digest: Option<&str>, elevated: bool) -> App {
    let handed = dir.path().join("handed");
    std::fs::create_dir_all(&handed).unwrap();
    std::fs::write(handed.join("profile.toml"), text).unwrap();
    let mut machine = FakeMachine::new();
    machine.elevated = elevated;
    let mut config = config(Arc::new(machine), catalog(), dir.path(), None, Work::Inline);
    config.profile_argument = Some(handed.join("profile.toml"));
    config.approved_digest = digest.map(str::to_owned);
    app_with(config)
}

/// The window of a relay copy handed a file that is not a profile.
fn refused_relay_copy(dir: &TempDir, elevated: bool) -> App {
    handed_window(dir, "this is not toml = = =", Some("approved"), elevated)
}

/// Asks `app`, which has the saved profile `mine` chosen with changed ticks, for every change
/// to the saved profiles, and checks that none is offered or made.
fn assert_profiles_are_left_alone(dir: &TempDir, app: &mut App, file: &Path) {
    let before = std::fs::read_to_string(file).unwrap();
    let folders = || std::fs::read_dir(profiles_folder(dir)).unwrap().count();
    choose(app, "mine");
    feed(app, [Message::Toggled(app_id("beta"), true)]);
    assert!(app.profile_changed());
    assert!(!app.can_edit_profiles());
    {
        let mut ui = draw(app, WINDOW);
        for hidden in ["Save as", "Update profile", "Rename", "Delete"] {
            assert!(!shows(&mut ui, hidden), "{hidden} is not offered");
        }
    }

    feed(app, [Message::SaveProfile, Message::ProfileUpdate]);
    for mode in [EditMode::SaveAs, EditMode::Rename] {
        open(app, "mine", mode);
        assert!(app.profile_edit().is_none(), "no edit opens");
        type_name(app, "other");
        feed(app, [Message::ProfileEditSubmit]);
    }
    open(app, "mine", EditMode::ConfirmDelete);
    assert!(app.profile_edit().is_none(), "no delete is asked");
    feed(
        app,
        [Message::ProfileEditSubmit, Message::ProfileDeleteConfirmed],
    );

    assert_eq!(folders(), 1, "nothing was saved or deleted");
    assert_eq!(std::fs::read_to_string(file).unwrap(), before);
}

#[test]
fn a_refused_relay_copy_edits_saves_and_deletes_no_profile() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = refused_relay_copy(&dir, true);
    assert!(app.is_elevated_copy());
    assert_profiles_are_left_alone(&dir, &mut app, &file);
}

#[test]
fn a_refused_relay_copy_that_is_not_known_to_be_elevated_edits_no_profile_either() {
    let dir = TempDir::new().unwrap();
    let file = save_user(&dir, "mine", &["alpha"]);
    let mut app = refused_relay_copy(&dir, false);
    assert!(!app.is_elevated_copy());
    assert!(
        matches!(
            app.notice(),
            Some(Banner::HandoffRefused {
                problem: ProfileProblem::Unreadable(_),
                ..
            })
        ),
        "{:?}",
        app.notice()
    );
    assert_profiles_are_left_alone(&dir, &mut app, &file);
}

#[test]
fn a_relay_copy_with_a_usable_profile_that_is_not_known_to_be_elevated_saves_nothing() {
    let dir = TempDir::new().unwrap();
    let text = "name = \"selection-test\"\ndescription = \"handed over\"\n\n\
                [[applications]]\napp_id = \"beta\"\nselected = true\n";
    let mut app = handed_window(&dir, text, Some("approved"), false);
    assert_eq!(*app.selection(), ids(&["beta"]), "the profile is usable");
    assert!(!app.is_elevated_copy());
    assert!(!app.can_edit_profiles());

    feed(&mut app, [Message::SaveProfile]);

    assert!(!profiles_folder(&dir).exists(), "nothing is saved");
}

#[test]
fn an_unusable_profile_named_without_a_digest_leaves_the_window_ordinary() {
    let dir = TempDir::new().unwrap();
    let app = handed_window(&dir, "this is not toml = = =", None, true);

    assert!(!app.is_elevated_copy());
    assert!(app.can_edit_profiles());
    assert!(
        matches!(
            app.notice(),
            Some(Banner::ProfileRejected {
                problem: ProfileProblem::Unreadable(_),
                ..
            })
        ),
        "{:?}",
        app.notice()
    );
}

#[test]
fn a_refused_relay_copy_says_why_a_saved_profile_cannot_be_used_and_offers_no_delete() {
    let dir = TempDir::new().unwrap();
    let broken = profiles_folder(&dir).join("broken");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("profile.toml"), "this is [not toml").unwrap();
    let app = refused_relay_copy(&dir, true);

    {
        let mut ui = draw(&app, WINDOW);
        assert!(
            text_containing_any(&mut ui, &["The saved profile"]).is_some(),
            "the reason is visible text"
        );
        assert!(shows(&mut ui, "broken (saved by you)"), "it is listed");
        assert!(!shows(&mut ui, "Delete"), "no delete is offered");
    }
    assert!(
        press(&app, "broken (saved by you)").is_empty(),
        "its button is disabled"
    );
}

#[test]
fn a_damaged_profile_beside_the_executable_leaves_an_elevated_window_ordinary() {
    let dir = TempDir::new().unwrap();
    save_user(&dir, "mine", &["alpha"]);
    let beside = dir.path().join("beside");
    std::fs::create_dir_all(&beside).unwrap();
    std::fs::write(beside.join("profile.toml"), "this is not toml = = =").unwrap();
    let mut app = app_with(config(
        Arc::new(FakeMachine::new()),
        catalog(),
        dir.path(),
        Some(beside),
        Work::Inline,
    ));

    assert!(!app.is_elevated_copy());
    assert!(app.can_edit_profiles());
    assert!(
        matches!(
            app.notice(),
            Some(Banner::ProfileRejected {
                problem: ProfileProblem::Unreadable(_),
                ..
            })
        ),
        "{:?}",
        app.notice()
    );
    choose(&mut app, "mine");
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, "Save as"));
}

#[test]
fn a_ticked_per_user_application_says_so_in_its_row() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(!shows(&mut ui, PER_USER_SENTENCE));
    }
    feed(&mut app, [Message::Toggled(app_id("beta"), true)]);
    {
        let mut ui = draw(&app, WINDOW);
        assert!(!shows(&mut ui, PER_USER_SENTENCE), "beta is not per user");
    }
    feed(&mut app, [Message::Toggled(app_id("alpha"), true)]);
    let mut ui = draw(&app, WINDOW);
    assert!(shows(&mut ui, PER_USER_SENTENCE));
}

#[test]
fn the_afterwards_save_names_the_moment_to_the_millisecond_and_lists_the_result() {
    let dir = TempDir::new().unwrap();
    let mut app = window(&dir);
    feed(
        &mut app,
        [
            Message::Toggled(app_id("beta"), true),
            Message::ReviewPlan,
            Message::StartRun,
            Message::SaveProfile,
        ],
    );
    let Some(Banner::ProfileSaved(file)) = app.notice().cloned() else {
        panic!("the save is reported: {:?}", app.notice());
    };
    let name = file
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap()
        .to_owned();
    let moment = name.strip_prefix("selection-").expect("the name's prefix");
    let (day, time) = moment.split_once('-').unwrap();
    assert_eq!((day.len(), time.len()), (8, 9), "{moment}");
    assert!(
        app.profiles()
            .iter()
            .any(|profile| profile.name.as_str() == name),
        "the saved profile is on offer"
    );
}
