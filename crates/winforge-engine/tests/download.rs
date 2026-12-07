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

//! The download stage against a throwaway HTTP server on the loopback interface.
//!
//! The server is a `TcpListener` on a thread, so these tests need no dependency and reach
//! no network beyond this computer.

mod support;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use sha2::{Digest, Sha256};
use winforge_core::catalog::Catalog;
use winforge_core::source::{DirectSource, Sha256Digest, SourceKind, SourceSpec, UrlResolver};
use winforge_engine::download::{DownloadEvent, DownloadOptions, download_artifact, download_plan};
use winforge_engine::error::{EngineError, RedirectOrigin};
use winforge_engine::verify::ContentKind;

use support::{app_id, application, operation, plan_of};

const ALLOWED: &str = "127.0.0.1";

/// A body that starts like a Windows executable and is long enough to need several reads.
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

fn ok(content_type: &str, body: &[u8]) -> Vec<u8> {
    response("200 OK", &[("Content-Type", content_type.to_owned())], body)
}

fn redirect(location: &str) -> Vec<u8> {
    response("302 Found", &[("Location", location.to_owned())], b"")
}

/// Answers every request from `route`, which is given the path and the port.
struct TestServer {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    fn start(route: impl Fn(&str, u16) -> Vec<u8> + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind((ALLOWED, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let route = Arc::new(route);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let route = Arc::clone(&route);
                let seen = Arc::clone(&seen);
                thread::spawn(move || serve(stream, port, &*route, &seen));
            }
        });
        Self { port, requests }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{ALLOWED}:{}{path}", self.port)
    }

    fn paths(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn serve(
    mut stream: TcpStream,
    port: u16,
    route: &(dyn Fn(&str, u16) -> Vec<u8> + Send + Sync),
    seen: &Mutex<Vec<String>>,
) {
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
    seen.lock().unwrap().push(path.clone());
    let _ = stream.write_all(&route(&path, port));
    let _ = stream.flush();
}

fn options(root: &Path) -> DownloadOptions {
    DownloadOptions {
        allowed_hosts: vec![ALLOWED.to_owned()],
        require_https: false,
        use_system_proxy: false,
        work_root: root.to_path_buf(),
        ..DownloadOptions::default()
    }
}

fn source(url: String, sha256: Option<Sha256Digest>) -> DirectSource {
    DirectSource {
        url,
        resolver: UrlResolver::Static,
        sha256,
        expected_publisher: None,
        file_name: None,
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
fn a_good_download_with_a_matching_digest_is_saved_and_reported_verified() {
    let body = installer_bytes(300_000);
    let payload = body.clone();
    let server = TestServer::start(move |_, _| ok("application/octet-stream", &payload));
    let folder = tempfile::tempdir().unwrap();
    let pinned = digest_of(&body);
    let mut last = (0, None);

    let artifact = download_artifact(
        &source(server.url("/files/setup"), Some(pinned)),
        folder.path(),
        &options(folder.path()),
        &mut |done, total| last = (done, total),
    )
    .unwrap();

    assert_eq!(std::fs::read(&artifact.path).unwrap(), body);
    assert_eq!(artifact.sha256, pinned);
    assert!(artifact.digest_verified);
    assert_eq!(artifact.kind, ContentKind::PortableExecutable);
    assert_eq!(artifact.bytes, body.len() as u64);
    assert_eq!(artifact.path.file_name().unwrap(), "setup.exe");
    assert_eq!(last, (body.len() as u64, Some(body.len() as u64)));
    assert_eq!(files_in(folder.path()), ["setup.exe"]);
}

#[test]
fn a_download_with_no_pinned_digest_is_saved_and_reported_unverified() {
    let body = installer_bytes(2_000);
    let payload = body.clone();
    let server = TestServer::start(move |_, _| ok("application/x-msdownload", &payload));
    let folder = tempfile::tempdir().unwrap();

    let artifact = download_artifact(
        &source(server.url("/a.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap();

    assert!(!artifact.digest_verified);
    assert_eq!(artifact.sha256, digest_of(&body));
}

#[test]
fn a_digest_mismatch_deletes_the_file_and_names_both_digests() {
    let body = installer_bytes(5_000);
    let payload = body.clone();
    let server = TestServer::start(move |_, _| ok("application/octet-stream", &payload));
    let folder = tempfile::tempdir().unwrap();
    let wrong = Sha256Digest::from_bytes([9; 32]);

    let error = download_artifact(
        &source(server.url("/a.exe"), Some(wrong)),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::DigestMismatch { .. }));
    let message = error.to_string();
    assert!(message.contains(&wrong.to_string()), "{message}");
    assert!(message.contains(&digest_of(&body).to_string()), "{message}");
    assert!(
        files_in(folder.path()).is_empty(),
        "left behind: {:?}",
        files_in(folder.path())
    );
}

#[test]
fn an_html_error_page_served_with_status_200_is_refused_as_a_web_page() {
    let page = b"<!DOCTYPE html><html><body>404 - the file has moved</body></html>".to_vec();
    let server = TestServer::start(move |_, _| ok("text/html; charset=utf-8", &page));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/old/setup.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::NotAnInstaller { .. }));
    assert!(error.to_string().contains("web page"), "{error}");
    assert!(files_in(folder.path()).is_empty());
}

#[test]
fn a_web_page_is_refused_even_when_the_server_calls_it_a_binary() {
    let page = b"\n<html><head><title>Not found</title></head></html>".to_vec();
    let server = TestServer::start(move |_, _| ok("application/octet-stream", &page));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(error.to_string().contains("web page"), "{error}");
    assert!(files_in(folder.path()).is_empty());
}

#[test]
fn an_executable_served_as_html_is_refused_on_the_content_type() {
    let body = installer_bytes(100);
    let server = TestServer::start(move |_, _| ok("text/html", &body));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::NotAnInstaller { .. }));
}

#[test]
fn a_zip_archive_and_an_empty_body_are_not_installers() {
    let server = TestServer::start(|path, _| match path {
        "/archive" => ok("application/zip", b"PK\x03\x04 files"),
        _ => ok("application/octet-stream", b""),
    });
    let folder = tempfile::tempdir().unwrap();

    for path in ["/archive", "/empty"] {
        let error = download_artifact(
            &source(server.url(path), None),
            folder.path(),
            &options(folder.path()),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert!(
            matches!(error, EngineError::NotAnInstaller { .. }),
            "{path}: {error}"
        );
    }
    assert!(files_in(folder.path()).is_empty());
}

#[test]
fn a_redirect_that_leaves_the_allowlist_is_refused_and_names_the_host() {
    let server =
        TestServer::start(|_, port| redirect(&format!("http://localhost:{port}/evil.exe")));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::HostNotAllowed { host, .. } => assert_eq!(host, "localhost"),
        other => panic!("unexpected error {other:?}"),
    }
    assert!(error.to_string().contains("localhost"));
    // The refused host was never contacted: only the first request reached the server.
    assert_eq!(server.paths(), ["/setup.exe"]);
}

#[test]
fn a_refused_redirect_keeps_the_starting_address_in_a_field_of_its_own() {
    let server =
        TestServer::start(|_, port| redirect(&format!("http://localhost:{port}/evil.exe")));
    let folder = tempfile::tempdir().unwrap();
    let start = server.url("/setup.exe");

    let error = download_artifact(
        &source(start.clone(), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::HostNotAllowed { url, redirect, .. } => {
            assert!(url.starts_with("http://localhost"), "{url}");
            assert!(!url.contains("through a redirect"), "{url}");
            assert_eq!(
                redirect.as_ref(),
                Some(&RedirectOrigin {
                    declared: start.clone(),
                    via: None,
                })
            );
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(error.to_string().contains("through a redirect to"));
}

#[test]
fn a_refusal_with_no_redirect_carries_no_origin_and_reads_as_it_always_did() {
    let folder = tempfile::tempdir().unwrap();
    let mut closed = options(folder.path());
    closed.allowed_hosts = vec!["good.example".to_owned()];

    let error = download_artifact(
        &source("http://127.0.0.1:9/setup.exe".to_owned(), None),
        folder.path(),
        &closed,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert_eq!(
        error.to_string(),
        "download refused: host 127.0.0.1 is not in the allowlist (from http://127.0.0.1:9/setup.exe)"
    );
    assert!(matches!(
        error,
        EngineError::HostNotAllowed { redirect: None, .. }
    ));
}

#[test]
fn a_refusal_after_two_redirects_names_the_hop_that_redirected_and_not_the_declared_address() {
    let server = TestServer::start(|path, port| match path {
        "/declared" => redirect("/middle"),
        _ => redirect(&format!("http://localhost:{port}/evil.exe")),
    });
    let folder = tempfile::tempdir().unwrap();
    let start = server.url("/declared");

    let error = download_artifact(
        &source(start.clone(), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    let middle = server.url("/middle");
    match &error {
        EngineError::HostNotAllowed { redirect, .. } => assert_eq!(
            redirect.as_ref(),
            Some(&RedirectOrigin {
                declared: start.clone(),
                via: Some(middle.clone()),
            })
        ),
        other => panic!("unexpected error {other:?}"),
    }
    assert_eq!(
        error.to_string(),
        format!(
            "download refused: host localhost is not in the allowlist (from {start}, through a redirect from {middle} to {})",
            error_url(&error)
        )
    );
}

#[test]
fn a_hop_that_redirected_is_reported_without_its_query() {
    let server = TestServer::start(|path, port| match path {
        "/declared" => redirect("/middle?sig=abc123&exp=99"),
        _ => redirect(&format!("http://localhost:{port}/evil.exe?sig=def456")),
    });
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/declared"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::HostNotAllowed {
            redirect: Some(RedirectOrigin { via: Some(via), .. }),
            ..
        } => assert!(via.ends_with("/middle"), "{via}"),
        other => panic!("unexpected error {other:?}"),
    }
    let text = error.to_string();
    for forbidden in ["abc123", "def456", "sig=", "exp=", "?"] {
        assert!(!text.contains(forbidden), "{forbidden}: {text}");
    }
    assert!(!format!("{error:?}").contains("abc123"), "{error:?}");
    assert!(!format!("{:?}", error.cause()).contains("abc123"));
}

fn error_url(error: &EngineError) -> String {
    match error {
        EngineError::HostNotAllowed { url, .. } => url.clone(),
        other => panic!("unexpected error {other:?}"),
    }
}

#[test]
fn a_redirect_inside_the_allowlist_is_followed() {
    let body = installer_bytes(1_000);
    let payload = body.clone();
    let server = TestServer::start(move |path, _| match path {
        "/latest" => redirect("/releases/setup-1.2.exe"),
        _ => ok("application/octet-stream", &payload),
    });
    let folder = tempfile::tempdir().unwrap();

    let artifact = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap();

    assert_eq!(artifact.path.file_name().unwrap(), "setup-1.2.exe");
    assert!(artifact.final_url.ends_with("/releases/setup-1.2.exe"));
    assert_eq!(server.paths(), ["/latest", "/releases/setup-1.2.exe"]);
}

#[test]
fn a_signed_redirect_is_requested_with_its_query_and_reported_without_it() {
    let body = installer_bytes(1_000);
    let payload = body.clone();
    let server = TestServer::start(move |path, _| match path {
        "/latest" => redirect("/assets/setup-1.2.exe?sig=abc123&exp=99"),
        "/assets/setup-1.2.exe?sig=abc123&exp=99" => ok("application/octet-stream", &payload),
        _ => response("403 Forbidden", &[], b"signature required"),
    });
    let folder = tempfile::tempdir().unwrap();

    let artifact = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap();

    assert_eq!(
        server.paths(),
        ["/latest", "/assets/setup-1.2.exe?sig=abc123&exp=99"]
    );
    assert!(artifact.final_url.ends_with("/assets/setup-1.2.exe"));
    assert!(!artifact.final_url.contains('?'), "{}", artifact.final_url);
    assert!(
        !artifact.final_url.contains("abc123"),
        "{}",
        artifact.final_url
    );
}

#[test]
fn a_refusal_after_a_signed_redirect_names_no_query() {
    let server = TestServer::start(|path, _| match path {
        "/latest" => redirect("/assets/page?sig=abc123"),
        _ => ok("text/html; charset=utf-8", b"<!DOCTYPE html><html></html>"),
    });
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::NotAnInstaller { url, .. } => {
            assert!(url.ends_with("/assets/page"), "{url}");
            assert!(!url.contains('?'), "{url}");
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(!error.to_string().contains("abc123"), "{error}");
}

#[test]
fn a_refused_signed_redirect_target_names_no_query() {
    let server = TestServer::start(|_, _| redirect("ftp://cdn.example.net/setup.exe?sig=abc123"));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::InvalidUrl { url, .. } => {
            assert_eq!(url, "ftp://cdn.example.net/setup.exe");
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(!error.to_string().contains("abc123"), "{error}");
}

#[test]
fn a_refused_redirect_target_with_userinfo_names_neither_account_nor_secret() {
    let server = TestServer::start(|_, _| {
        redirect("https://svcacct:s3cret@cdn.example/setup.exe?sig=abc123")
    });
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::InvalidUrl { url, .. } => {
            assert_eq!(url, "https://cdn.example/setup.exe");
        }
        other => panic!("unexpected error {other:?}"),
    }
    let text = error.to_string();
    for forbidden in ["svcacct", "s3cret", "@", "abc123", "?"] {
        assert!(!text.contains(forbidden), "{forbidden}: {text}");
    }
}

#[test]
fn an_archive_refused_by_its_bytes_after_a_signed_redirect_names_no_query() {
    let server = TestServer::start(|path, _| match path {
        "/latest" => redirect("/assets/tool.zip?sig=abc123"),
        _ => ok("application/octet-stream", b"PK files"),
    });
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/latest"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    match &error {
        EngineError::NotAnInstaller { url, .. } => {
            assert!(url.ends_with("/assets/tool.zip"), "{url}");
            assert!(!url.contains('?'), "{url}");
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert!(!error.to_string().contains("abc123"), "{error}");
}

#[test]
fn a_redirect_loop_stops_at_the_limit() {
    let server = TestServer::start(|_, _| redirect("/again"));
    let folder = tempfile::tempdir().unwrap();
    let mut limited = options(folder.path());
    limited.max_redirects = 3;

    let error = download_artifact(
        &source(server.url("/start"), None),
        folder.path(),
        &limited,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(
        error,
        EngineError::TooManyRedirects { limit: 3, .. }
    ));
}

#[test]
fn a_host_outside_the_allowlist_is_refused_before_any_connection() {
    let server = TestServer::start(|_, _| ok("application/octet-stream", b"MZ"));
    let folder = tempfile::tempdir().unwrap();
    let mut strict = options(folder.path());
    strict.allowed_hosts = vec!["github.com".to_owned()];

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &strict,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::HostNotAllowed { .. }));
    assert!(server.paths().is_empty());
}

#[test]
fn plain_http_is_refused_unless_the_options_allow_it() {
    let server = TestServer::start(|_, _| ok("application/octet-stream", b"MZ"));
    let folder = tempfile::tempdir().unwrap();
    let mut secure = options(folder.path());
    secure.require_https = true;

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &secure,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::InsecureUrl { .. }));
}

#[test]
fn a_server_error_is_reported_with_its_status() {
    let server = TestServer::start(|_, _| response("404 Not Found", &[], b"gone"));
    let folder = tempfile::tempdir().unwrap();

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::HttpStatus { status: 404, .. }));
}

#[test]
fn a_body_larger_than_the_limit_is_refused_and_removed() {
    let body = installer_bytes(50_000);
    let server = TestServer::start(move |_, _| ok("application/octet-stream", &body));
    let folder = tempfile::tempdir().unwrap();
    let mut small = options(folder.path());
    small.max_bytes = 10_000;

    let error = download_artifact(
        &source(server.url("/setup.exe"), None),
        folder.path(),
        &small,
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::TooLarge { .. }));
    assert!(files_in(folder.path()).is_empty());
}

#[test]
fn a_file_name_from_the_url_cannot_write_outside_the_working_folder() {
    let server = TestServer::start(|_, _| ok("application/octet-stream", b"MZ\x90\x00 body"));
    let folder = tempfile::tempdir().unwrap();
    let work = folder.path().join("work");
    let mut direct = source(server.url("/dl"), None);
    direct.file_name = Some("..\\..\\escaped.exe".to_owned());

    let artifact =
        download_artifact(&direct, &work, &options(folder.path()), &mut |_, _| {}).unwrap();

    assert_eq!(artifact.path.parent().unwrap(), work);
    assert!(!folder.path().join("escaped.exe").exists());
}

#[test]
fn a_plan_downloads_its_direct_operations_on_a_pool_and_reports_each() {
    let good = installer_bytes(4_000);
    let payload = good.clone();
    let server = TestServer::start(move |path, _| match path {
        "/moved.exe" => ok("text/html", b"<html>moved</html>"),
        _ => ok("application/octet-stream", &payload),
    });
    let mut catalog = Catalog::new("test");
    let mut operations = Vec::new();
    for (id, path) in [
        ("one", "/one.exe"),
        ("two", "/two.exe"),
        ("three", "/moved.exe"),
    ] {
        let mut app = application(id, 50);
        let url = server.url(path);
        app.sources = vec![SourceSpec::Direct(source(url.clone(), None))];
        let mut op = operation(&app, SourceKind::Direct);
        op.source_identifier = url;
        operations.push(op);
        catalog.insert_application(app).unwrap();
    }
    let plan = plan_of(operations);
    let folder = tempfile::tempdir().unwrap();
    let mut pool = options(folder.path());
    pool.concurrency = 2;
    let events = Mutex::new(Vec::new());

    let mut set = download_plan(&plan, &catalog, &pool, &|event| {
        events.lock().unwrap().push(event.clone());
    })
    .unwrap();

    assert_eq!(set.len(), 3);
    let one = set.take(&app_id("one")).unwrap().unwrap();
    assert!(one.path.starts_with(folder.path().join(plan.id.as_str())));
    assert!(set.take(&app_id("two")).unwrap().is_ok());
    let moved = set.take(&app_id("three")).unwrap().unwrap_err();
    assert!(moved.to_string().contains("web page"));

    let events = events.into_inner().unwrap();
    let started = events
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Started { .. }))
        .count();
    let finished = events
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Finished { .. }))
        .count();
    let failed = events
        .iter()
        .filter(|e| matches!(e, DownloadEvent::Failed { .. }))
        .count();
    assert_eq!((started, finished, failed), (3, 2, 1));
    assert!(events.iter().any(|e| matches!(
        e,
        DownloadEvent::Progress { done, total: Some(total), .. } if done == total
    )));
}

#[test]
fn an_update_through_a_direct_source_is_refused_before_anything_is_downloaded() {
    use winforge_core::plan::{OfferedUpdate, OperationKind};
    use winforge_core::version::Version;

    let mut app = application("firefox", 50);
    app.sources = vec![SourceSpec::Direct(source(
        "http://127.0.0.1:9/firefox.exe".to_owned(),
        None,
    ))];
    let mut catalog = Catalog::new("test");
    catalog.insert_application(app.clone()).unwrap();
    // A direct operation, which this stage would otherwise fetch, marked as an update.
    let mut op = operation(&app, SourceKind::Direct);
    op.source_identifier = "http://127.0.0.1:9/firefox.exe".to_owned();
    op.kind = OperationKind::Update;
    op.offered = Some(OfferedUpdate {
        installed: Version::parse("1.0"),
        available: Version::parse("2.0"),
    });
    let plan = plan_of(vec![op]);
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("never-created");
    let events = Mutex::new(0_usize);

    let result = download_plan(&plan, &catalog, &options(&root), &|_| {
        *events.lock().unwrap() += 1;
    });

    assert!(matches!(
        result,
        Err(EngineError::UpdateSourceNotWinget { app_id }) if app_id == self::app_id("firefox")
    ));
    assert_eq!(*events.lock().unwrap(), 0);
    assert!(!root.exists());
}

#[test]
fn a_plan_of_winget_updates_is_accepted_and_downloads_nothing() {
    use winforge_core::plan::{OfferedUpdate, OperationKind};
    use winforge_core::version::Version;

    let app = application("firefox", 50);
    let mut catalog = Catalog::new("test");
    catalog.insert_application(app.clone()).unwrap();
    let mut op = operation(&app, SourceKind::Winget);
    op.kind = OperationKind::Update;
    op.offered = Some(OfferedUpdate {
        installed: Version::parse("1.0"),
        available: Version::parse("2.0"),
    });
    let plan = plan_of(vec![op]);
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("never-created");

    let result = download_plan(&plan, &catalog, &options(&root), &|_| {});

    assert!(result.unwrap().is_empty());
    assert!(!root.exists());
}

#[test]
fn a_mixed_plan_and_an_update_holding_a_direct_source_are_still_refused() {
    use winforge_core::plan::{OfferedUpdate, OperationKind};
    use winforge_core::version::Version;

    let app = application("firefox", 50);
    let other = application("vlc", 60);
    let mut catalog = Catalog::new("test");
    catalog.insert_application(app.clone()).unwrap();
    catalog.insert_application(other.clone()).unwrap();
    let offered = Some(OfferedUpdate {
        installed: Version::parse("1.0"),
        available: Version::parse("2.0"),
    });
    let mut update = operation(&app, SourceKind::Winget);
    update.kind = OperationKind::Update;
    update.offered = offered.clone();
    let install = operation(&other, SourceKind::Winget);
    let mut direct_update = operation(&app, SourceKind::Direct);
    direct_update.kind = OperationKind::Update;
    direct_update.offered = offered;
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("never-created");

    let mixed = download_plan(
        &plan_of(vec![update, install]),
        &catalog,
        &options(&root),
        &|_| {},
    );
    let direct = download_plan(
        &plan_of(vec![direct_update]),
        &catalog,
        &options(&root),
        &|_| {},
    );

    assert!(matches!(
        mixed,
        Err(EngineError::MixedOperationKinds { .. })
    ));
    assert!(matches!(
        direct,
        Err(EngineError::UpdateSourceNotWinget { app_id }) if app_id == self::app_id("firefox")
    ));
    assert!(!root.exists());
}

#[test]
fn a_plan_with_nothing_to_download_creates_nothing() {
    let catalog = Catalog::new("test");
    let plan = plan_of(Vec::new());
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("never-created");

    let set = download_plan(&plan, &catalog, &options(&root), &|_| {}).unwrap();

    assert!(set.is_empty());
    assert!(!root.exists());
}

#[test]
fn the_allowlist_is_derived_from_the_shipped_catalog() {
    let catalog = winforge_core::catalog::embedded::shipped_catalog().unwrap();
    let mut derived = DownloadOptions::default();
    assert!(derived.allowed_hosts.is_empty());

    derived.allow_catalog_hosts(&catalog);

    // The Chrome enterprise MSI of catalog/apps/google-chrome.toml.
    assert!(derived.is_host_allowed("dl.google.com"));
    assert!(derived.is_host_allowed("DL.Google.COM"));
    assert!(!derived.is_host_allowed("downloads.unrelated-vendor.example"));
    assert!(!derived.is_host_allowed("evil-dl.google.com.attacker.example"));
}

#[test]
fn a_host_the_caller_adds_is_kept_beside_the_catalog_ones() {
    let catalog = winforge_core::catalog::embedded::shipped_catalog().unwrap();
    let mut options = DownloadOptions {
        allowed_hosts: vec!["objects.githubusercontent.com".to_owned()],
        ..DownloadOptions::default()
    };

    options.allow_catalog_hosts(&catalog);

    assert!(options.is_host_allowed("objects.githubusercontent.com"));
    assert!(options.is_host_allowed("dl.google.com"));
}

fn archive_options(root: &Path) -> DownloadOptions {
    DownloadOptions {
        accepted_kinds: vec![ContentKind::Archive],
        ..options(root)
    }
}

#[test]
fn an_accepted_archive_is_saved_under_the_name_its_source_gives() {
    let server = TestServer::start(|_, _| ok("application/octet-stream", b"PK\x03\x04 package"));
    let folder = tempfile::tempdir().unwrap();
    let mut named = source(server.url("/getwinget"), None);
    named.file_name = Some("App.msixbundle".to_owned());

    let artifact = download_artifact(
        &named,
        folder.path(),
        &archive_options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap();

    assert_eq!(artifact.kind, ContentKind::Archive);
    assert_eq!(
        artifact.path.file_name().and_then(|name| name.to_str()),
        Some("App.msixbundle")
    );
    assert_eq!(files_in(folder.path()), ["App.msixbundle"]);
}

#[test]
fn accepting_archives_does_not_let_a_web_page_through() {
    let page = b"<!DOCTYPE html><html><body>moved</body></html>".to_vec();
    let server = TestServer::start(move |_, _| ok("application/octet-stream", &page));
    let folder = tempfile::tempdir().unwrap();
    let mut named = source(server.url("/getwinget"), None);
    named.file_name = Some("App.msixbundle".to_owned());

    let error = download_artifact(
        &named,
        folder.path(),
        &archive_options(folder.path()),
        &mut |_, _| {},
    )
    .unwrap_err();

    assert!(matches!(error, EngineError::NotAnInstaller { .. }));
    assert!(error.to_string().contains("web page"), "{error}");
    assert!(files_in(folder.path()).is_empty());
}
