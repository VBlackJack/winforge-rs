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

//! The offline archive written against a throwaway HTTP server on the loopback interface.
//!
//! The server is a `TcpListener` on a thread, as in the download tests, so these tests need
//! no dependency and reach no network beyond this computer.

mod support;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::thread;

use sha2::{Digest, Sha256};
use winforge_core::app::{Application, Environment};
use winforge_core::catalog::Catalog;
use winforge_core::detection::{DetectionObstacle, DetectionOutcome};
use winforge_core::ids::AppId;
use winforge_core::install::InstallerFamily;
use winforge_core::plan::{Plan, SkipReason};
use winforge_core::source::{DirectSource, Sha256Digest, SourceSpec, UrlResolver};
use winforge_engine::archive::{
    ARTIFACTS_DIRECTORY, MANIFEST_FILE_NAME, MANIFEST_FORMAT, MIN_MANIFEST_FORMAT,
    PROFILE_FILE_NAME, write_manifest,
};
use winforge_engine::error::EngineError;
use winforge_engine::{
    ArchiveError, DownloadOptions, Manifest, ManifestEntry, PackContents, RefusalReason,
    build_plan, open_archive, pack, plan_pack, read_manifest,
};

use support::{FakeInventory, app_id, application, present, requires, with_family};

const ALLOWED: &str = "127.0.0.1";

/// A body that starts like a Windows executable.
fn installer_bytes(length: usize) -> Vec<u8> {
    let mut bytes = b"MZ\x90\x00".to_vec();
    bytes.extend((0..length).map(|index| u8::try_from(index % 251).unwrap_or(0)));
    bytes
}

fn digest_of(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

fn response(status: &str, headers: &[(&str, String)], body: &[u8]) -> Vec<u8> {
    let mut text = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for (name, value) in headers {
        let _ = write!(text, "{name}: {value}\r\n");
    }
    let _ = write!(text, "Content-Length: {}\r\n\r\n", body.len());
    let mut bytes = text.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn ok(body: &[u8]) -> Vec<u8> {
    response(
        "200 OK",
        &[("Content-Type", "application/octet-stream".to_owned())],
        body,
    )
}

fn redirect(location: &str) -> Vec<u8> {
    response("302 Found", &[("Location", location.to_owned())], b"")
}

/// Answers every request from `route`, which is given the path with its query.
struct TestServer {
    port: u16,
}

impl TestServer {
    fn start(route: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind((ALLOWED, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let route = Arc::new(route);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let route = Arc::clone(&route);
                thread::spawn(move || serve(stream, &*route));
            }
        });
        Self { port }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{ALLOWED}:{}{path}", self.port)
    }
}

fn serve(mut stream: TcpStream, route: &(dyn Fn(&str) -> Vec<u8> + Send + Sync)) {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(count) => request.extend_from_slice(&buffer[..count]),
        }
    }
    let text = String::from_utf8_lossy(&request);
    let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
    let _ = stream.write_all(&route(&path));
    let _ = stream.flush();
}

fn options() -> DownloadOptions {
    DownloadOptions {
        allowed_hosts: vec![ALLOWED.to_owned()],
        require_https: false,
        use_system_proxy: false,
        ..DownloadOptions::default()
    }
}

/// An application that installs from `url`, in a family that runs without a window.
fn vendor_app(id: &str, url: &str, sha256: Option<Sha256Digest>) -> Application {
    let mut app = with_family(application(id, 10), InstallerFamily::InnoSetup);
    app.sources = vec![SourceSpec::Direct(DirectSource {
        url: url.to_owned(),
        resolver: UrlResolver::Static,
        sha256,
        expected_publisher: None,
        file_name: None,
    })];
    app
}

fn catalog_of(applications: Vec<Application>) -> Catalog {
    let mut catalog = Catalog::new("archive-test");
    for application in applications {
        catalog.insert_application(application).unwrap();
    }
    catalog
}

fn contents() -> PackContents<'static> {
    PackContents {
        profile: "name = \"archive\"\n",
        executable: None,
    }
}

fn files_in(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn pack_ignores_detection_and_includes_present_apps() {
    let catalog = catalog_of(vec![vendor_app(
        "alpha",
        "https://vendor.example/alpha.exe",
        None,
    )]);
    let ids = [app_id("alpha")];
    let inventory = FakeInventory::new();
    inventory.script("alpha", vec![present("1.0")]);

    // An installation leaves the application out, because it is already there.
    let install = build_plan(
        &catalog,
        &ids,
        &inventory,
        Environment::PhysicalMachine,
        &winforge_engine::archive_plan_options(),
    )
    .unwrap();
    assert!(install.operations.is_empty());
    assert!(matches!(
        install.skipped[0].reason,
        SkipReason::AlreadyPresent { .. }
    ));

    // An archive is for another computer: the one it is written on does not decide.
    let archive = plan_pack(&catalog, &ids, Environment::PhysicalMachine).unwrap();
    let packed: Vec<_> = archive
        .plan()
        .operations
        .iter()
        .map(|operation| operation.app_id.as_str())
        .collect();
    assert_eq!(packed, ["alpha"]);
    assert!(archive.plan().skipped.is_empty());
}

#[test]
fn manifest_records_declared_url_never_final_url_query() {
    let body = installer_bytes(2_000);
    let payload = body.clone();
    let server = TestServer::start(move |path| {
        if path.starts_with("/final") {
            ok(&payload)
        } else {
            redirect("/final/setup.exe?sig=SECRET-SIGNATURE&token=abc")
        }
    });
    let declared = server.url("/start");
    let catalog = catalog_of(vec![vendor_app("alpha", &declared, None)]);
    let folder = tempfile::tempdir().unwrap();
    let destination = folder.path().join("archive");
    let to_pack = plan_pack(&catalog, &[app_id("alpha")], Environment::PhysicalMachine).unwrap();

    let manifest = pack(
        &catalog,
        &to_pack,
        &destination,
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap();

    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.entries[0].url, declared);
    assert_eq!(manifest.entries[0].sha256, digest_of(&body));
    assert!(!manifest.entries[0].catalog_pinned);
    let text = std::fs::read_to_string(
        destination
            .join(ARTIFACTS_DIRECTORY)
            .join(MANIFEST_FILE_NAME),
    )
    .unwrap();
    for leaked in ["SECRET-SIGNATURE", "token=abc", "/final", "sig="] {
        assert!(
            !text.contains(leaked),
            "{leaked} reached the manifest: {text}"
        );
    }
    assert_eq!(read_manifest(&destination).unwrap(), manifest);
    assert!(destination.join(PROFILE_FILE_NAME).is_file());
}

#[test]
fn a_manifest_at_the_oldest_format_this_build_reads_is_accepted() {
    let folder = tempfile::tempdir().unwrap();
    let mut manifest = Manifest::new(vec![ManifestEntry {
        app_id: app_id("alpha"),
        url: "https://vendor.example/alpha.exe".to_owned(),
        file: "alpha.exe".to_owned(),
        bytes: 7,
        sha256: digest_of(b"MZ-alpha"),
        catalog_pinned: true,
    }]);
    manifest.format = MIN_MANIFEST_FORMAT;

    write_manifest(folder.path(), &manifest).unwrap();
    let read = read_manifest(folder.path()).unwrap();
    assert_eq!(read.format, MIN_MANIFEST_FORMAT);
    assert_eq!(read, manifest);
}

#[test]
fn manifest_round_trips_and_refuses_newer_format() {
    let folder = tempfile::tempdir().unwrap();
    let manifest = Manifest::new(vec![ManifestEntry {
        app_id: app_id("alpha"),
        url: "https://vendor.example/alpha.exe".to_owned(),
        file: "alpha.exe".to_owned(),
        bytes: 7,
        sha256: digest_of(b"MZ-alpha"),
        catalog_pinned: true,
    }]);
    assert_eq!(manifest.format, MANIFEST_FORMAT);

    write_manifest(folder.path(), &manifest).unwrap();
    assert_eq!(read_manifest(folder.path()).unwrap(), manifest);

    let path = folder
        .path()
        .join(ARTIFACTS_DIRECTORY)
        .join(MANIFEST_FILE_NAME);
    for number in [0, MANIFEST_FORMAT + 1] {
        // A later build may have changed everything but the number, which is read first.
        std::fs::write(
            &path,
            format!("{{\"format\": {number}, \"entries\": \"a shape this build does not know\"}}"),
        )
        .unwrap();
        match read_manifest(folder.path()).unwrap_err() {
            ArchiveError::ManifestFormat { found, supported } => {
                assert_eq!((found, supported), (number, MANIFEST_FORMAT));
            }
            other => panic!("unexpected error {other:?}"),
        }
    }

    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        read_manifest(folder.path()).unwrap_err(),
        ArchiveError::ManifestMissing(_)
    ));
}

#[test]
fn pack_digest_mismatch_against_catalog_pin_leaves_no_file() {
    let body = installer_bytes(3_000);
    let payload = body.clone();
    let server = TestServer::start(move |_| ok(&payload));
    let wrong = Sha256Digest::from_bytes([9; 32]);
    let catalog = catalog_of(vec![vendor_app(
        "alpha",
        &server.url("/alpha.exe"),
        Some(wrong),
    )]);
    let to_pack = plan_pack(&catalog, &[app_id("alpha")], Environment::PhysicalMachine).unwrap();
    let folder = tempfile::tempdir().unwrap();

    // A folder that did not exist is not left behind, parents included.
    let nested = folder.path().join("one").join("two");
    let error = pack(
        &catalog,
        &to_pack,
        &nested,
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap_err();
    match error {
        ArchiveError::Download { app_id, source } => {
            assert_eq!(app_id.as_str(), "alpha");
            assert!(matches!(source, EngineError::DigestMismatch { .. }));
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(
        files_in(folder.path()).is_empty(),
        "{:?}",
        files_in(folder.path())
    );

    // A folder that was there, empty, is empty again.
    let existing = folder.path().join("existing");
    std::fs::create_dir(&existing).unwrap();
    pack(
        &catalog,
        &to_pack,
        &existing,
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap_err();
    assert!(files_in(&existing).is_empty(), "{:?}", files_in(&existing));
}

#[test]
fn pack_pulls_required_dependencies_in_installation_order() {
    let server = TestServer::start(|_| ok(&installer_bytes(500)));
    let mut app = vendor_app("app", &server.url("/app.exe"), None);
    let mut middle = vendor_app("middle", &server.url("/middle.exe"), None);
    let runtime = vendor_app("runtime", &server.url("/runtime.exe"), None);
    requires(&mut app, "middle");
    requires(&mut middle, "runtime");
    let catalog = catalog_of(vec![app, middle, runtime]);
    let folder = tempfile::tempdir().unwrap();
    let destination = folder.path().join("archive");
    let to_pack = plan_pack(&catalog, &[app_id("app")], Environment::PhysicalMachine).unwrap();

    let manifest = pack(
        &catalog,
        &to_pack,
        &destination,
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap();

    let order: Vec<&str> = manifest
        .entries
        .iter()
        .map(|entry| entry.app_id.as_str())
        .collect();
    assert_eq!(order, ["runtime", "middle", "app"]);
    for entry in &manifest.entries {
        let file = destination
            .join(ARTIFACTS_DIRECTORY)
            .join(entry.app_id.as_str())
            .join(&entry.file);
        assert!(file.is_file(), "{}", file.display());
    }
}

#[test]
fn a_packed_archive_opens_and_says_what_the_catalog_vouched_for() {
    let body = installer_bytes(1_500);
    let payload = body.clone();
    let server = TestServer::start(move |_| ok(&payload));
    let catalog = catalog_of(vec![
        vendor_app("pinned", &server.url("/pinned.exe"), Some(digest_of(&body))),
        vendor_app("loose", &server.url("/loose.exe"), None),
    ]);
    let ids = [app_id("pinned"), app_id("loose")];
    let folder = tempfile::tempdir().unwrap();
    let to_pack = plan_pack(&catalog, &ids, Environment::PhysicalMachine).unwrap();
    let manifest = pack(
        &catalog,
        &to_pack,
        folder.path(),
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap();

    let plan = build_plan(
        &catalog,
        &ids,
        &FakeInventory::new(),
        Environment::PhysicalMachine,
        &winforge_engine::archive_plan_options(),
    )
    .unwrap();
    let work = tempfile::tempdir().unwrap();
    let mut set = open_archive(folder.path(), work.path(), &manifest, &plan, &catalog).unwrap();

    let pinned = set.take(&app_id("pinned")).unwrap().unwrap();
    let loose = set.take(&app_id("loose")).unwrap().unwrap();
    assert!(pinned.digest_verified);
    assert!(!loose.digest_verified);
    assert_eq!(loose.final_url, server.url("/loose.exe"));
}

/// An archive of one application, packed from a local server, and the plan that installs it.
fn packed_alpha(inventory: &FakeInventory) -> (tempfile::TempDir, Manifest, Catalog, Plan) {
    let server = TestServer::start(|_| ok(&installer_bytes(800)));
    let catalog = catalog_of(vec![vendor_app("alpha", &server.url("/alpha.exe"), None)]);
    let ids = [app_id("alpha")];
    let folder = tempfile::tempdir().unwrap();
    let to_pack = plan_pack(&catalog, &ids, Environment::PhysicalMachine).unwrap();
    let manifest = pack(
        &catalog,
        &to_pack,
        folder.path(),
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap();
    let plan = build_plan(
        &catalog,
        &ids,
        inventory,
        Environment::PhysicalMachine,
        &winforge_engine::archive_plan_options(),
    )
    .unwrap();
    (folder, manifest, catalog, plan)
}

#[test]
fn install_from_keeps_an_unsupported_detection_as_a_skip() {
    let inventory = FakeInventory::new();
    inventory.script(
        "alpha",
        vec![DetectionOutcome::Unsupported {
            reason: DetectionObstacle::Unknown,
        }],
    );
    let (folder, manifest, catalog, plan) = packed_alpha(&inventory);
    assert!(plan.operations.is_empty());
    assert!(matches!(
        plan.skipped[0].reason,
        SkipReason::DetectionUnsupported { .. }
    ));

    let work = tempfile::tempdir().unwrap();
    let mut set = open_archive(folder.path(), work.path(), &manifest, &plan, &catalog).unwrap();

    assert!(set.take(&app_id("alpha")).is_none());
}

#[test]
fn install_from_refuses_when_the_current_catalog_makes_an_app_unattended_blocked() {
    let (folder, manifest, catalog, _) = packed_alpha(&FakeInventory::new());
    let url = match &catalog.application(&app_id("alpha")).unwrap().sources[0] {
        SourceSpec::Direct(direct) => direct.url.clone(),
        other => panic!("unexpected source {other:?}"),
    };
    let blocked = with_family(
        vendor_app("alpha", &url, None),
        InstallerFamily::InstallShield,
    );
    let current = catalog_of(vec![blocked]);
    let plan = build_plan(
        &current,
        &[app_id("alpha")],
        &FakeInventory::new(),
        Environment::PhysicalMachine,
        &winforge_engine::archive_plan_options(),
    )
    .unwrap();

    let work = tempfile::tempdir().unwrap();
    let ArchiveError::Refused(refusals) =
        open_archive(folder.path(), work.path(), &manifest, &plan, &current).unwrap_err()
    else {
        panic!("expected a refusal");
    };

    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert!(matches!(
        refusals[0].reason,
        RefusalReason::Skipped(SkipReason::CannotRunUnattended { .. })
    ));
    assert_eq!(files_in(work.path()), Vec::<String>::new());
}

#[test]
fn an_archive_is_refused_whole_when_a_file_changed_or_is_missing() {
    let server = TestServer::start(|_| ok(&installer_bytes(800)));
    let catalog = catalog_of(vec![
        vendor_app("alpha", &server.url("/alpha.exe"), None),
        vendor_app("beta", &server.url("/beta.exe"), None),
    ]);
    let ids = [app_id("alpha"), app_id("beta")];
    let folder = tempfile::tempdir().unwrap();
    let to_pack = plan_pack(&catalog, &ids, Environment::PhysicalMachine).unwrap();
    let manifest = pack(
        &catalog,
        &to_pack,
        folder.path(),
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap();
    let plan = build_plan(
        &catalog,
        &ids,
        &FakeInventory::new(),
        Environment::PhysicalMachine,
        &winforge_engine::archive_plan_options(),
    )
    .unwrap();

    let file_of = |id: &AppId| {
        let entry = manifest.entry(id).unwrap();
        folder
            .path()
            .join(ARTIFACTS_DIRECTORY)
            .join(id.as_str())
            .join(&entry.file)
    };
    std::fs::write(file_of(&app_id("alpha")), b"MZ changed").unwrap();
    std::fs::remove_file(file_of(&app_id("beta"))).unwrap();

    let work = tempfile::tempdir().unwrap();
    let ArchiveError::Refused(refusals) =
        open_archive(folder.path(), work.path(), &manifest, &plan, &catalog).unwrap_err()
    else {
        panic!("expected a refusal");
    };
    assert_eq!(refusals.len(), 2, "{refusals:?}");
    let reason_of = |id: &str| {
        &refusals
            .iter()
            .find(|refusal| refusal.app_id.as_str() == id)
            .unwrap()
            .reason
    };
    assert!(matches!(reason_of("alpha"), RefusalReason::Changed { .. }));
    assert!(matches!(
        reason_of("beta"),
        RefusalReason::FileMissing { .. }
    ));
}

#[test]
fn pack_refuses_a_folder_that_holds_something() {
    let server = TestServer::start(|_| ok(&installer_bytes(500)));
    let catalog = catalog_of(vec![vendor_app("alpha", &server.url("/a.exe"), None)]);
    let to_pack = plan_pack(&catalog, &[app_id("alpha")], Environment::PhysicalMachine).unwrap();
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("keep.txt"), "mine").unwrap();

    let error = pack(
        &catalog,
        &to_pack,
        folder.path(),
        &contents(),
        &options(),
        &|_| {},
    )
    .unwrap_err();

    assert!(matches!(error, ArchiveError::DestinationNotEmpty(_)));
    assert_eq!(files_in(folder.path()), ["keep.txt"]);
}
