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

//! The hosts a download may reach on top of those the catalog's own URLs name.
//!
//! The download stage refuses every host that is not allowed, redirect targets included. A
//! vendor link that redirects to a content delivery network therefore needs that network
//! named, with the reason, or the download is refused at the redirect. The names live in
//! `download-hosts.toml` at the root of the embedded catalog rather than in a constant,
//! because they change when a vendor changes host, not when the program changes.
//!
//! A catalog without that file has no extra host: the file is optional. A file that does
//! not parse is an error, because a silently ignored allowlist would turn into download
//! failures far from their cause.

use std::path::Path;

use serde::Deserialize;

use crate::catalog::embedded::embedded_text;
use crate::error::CoreError;

/// The file in the embedded catalog that lists the extra hosts.
pub const DOWNLOAD_HOSTS_FILE: &str = "download-hosts.toml";

/// One host a download may reach, and why.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadHost {
    /// The host name, without a scheme, a port or a path.
    pub name: String,
    /// Why the host is allowed, for the person reviewing the list.
    pub reason: String,
}

/// The shape of the file: a list of `[[host]]` tables.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HostsFile {
    #[serde(default, rename = "host")]
    hosts: Vec<DownloadHost>,
}

/// Why an entry of the file was refused.
#[derive(Debug, thiserror::Error)]
enum HostError {
    #[error("a host has an empty name")]
    EmptyName,
    #[error(
        "{name:?} is not a bare host name: write it without a scheme, a port, a path or spaces"
    )]
    NotAHostName { name: String },
    #[error("the host {name:?} has no reason: say why it is allowed")]
    EmptyReason { name: String },
}

fn parse_error(path: &Path, source: impl std::error::Error + Send + Sync + 'static) -> CoreError {
    CoreError::Parse {
        path: path.to_path_buf(),
        source: Box::new(source),
    }
}

fn is_bare_host(name: &str) -> bool {
    !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
}

/// Parses the text of a hosts file.
///
/// `path` names the file in the error, and nothing is read from it.
///
/// # Errors
///
/// Returns [`CoreError::Parse`] when the text is not valid TOML of the expected shape, or
/// when an entry has an empty name, a name that is not a bare host name, or no reason.
pub fn parse_download_hosts(text: &str, path: &Path) -> Result<Vec<DownloadHost>, CoreError> {
    let file: HostsFile = toml::from_str(text).map_err(|source| parse_error(path, source))?;
    for host in &file.hosts {
        if host.name.trim().is_empty() {
            return Err(parse_error(path, HostError::EmptyName));
        }
        if !is_bare_host(&host.name) {
            return Err(parse_error(
                path,
                HostError::NotAHostName {
                    name: host.name.clone(),
                },
            ));
        }
        if host.reason.trim().is_empty() {
            return Err(parse_error(
                path,
                HostError::EmptyReason {
                    name: host.name.clone(),
                },
            ));
        }
    }
    Ok(file.hosts)
}

/// The extra hosts shipped inside this build.
///
/// # Errors
///
/// Returns [`CoreError::Parse`] when the embedded file does not parse. A build that ships
/// no such file returns an empty list.
pub fn shipped_download_hosts() -> Result<Vec<DownloadHost>, CoreError> {
    match embedded_text(DOWNLOAD_HOSTS_FILE) {
        Ok(text) => parse_download_hosts(&text, Path::new(DOWNLOAD_HOSTS_FILE)),
        Err(CoreError::MissingEmbeddedFile(_)) => Ok(Vec::new()),
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{parse_download_hosts, shipped_download_hosts};
    use crate::error::CoreError;

    #[test]
    fn the_shipped_file_names_the_github_release_host_with_a_reason() {
        let hosts = shipped_download_hosts().unwrap();
        let github = hosts
            .iter()
            .find(|host| host.name == "objects.githubusercontent.com")
            .expect("the shipped file allows the GitHub release asset host");
        assert!(github.reason.contains("GitHub"), "{}", github.reason);
    }

    #[test]
    fn an_empty_file_has_no_host() {
        assert!(
            parse_download_hosts("", Path::new("hosts.toml"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_file_that_does_not_parse_is_an_error_naming_the_file() {
        let error = parse_download_hosts("[[host]\nname =", Path::new("hosts.toml")).unwrap_err();
        assert!(matches!(&error, CoreError::Parse { path, .. } if path.ends_with("hosts.toml")));
    }

    #[test]
    fn a_host_written_as_a_url_is_refused() {
        let text = "[[host]]\nname = \"https://example.com/files\"\nreason = \"a CDN\"\n";
        let error = parse_download_hosts(text, Path::new("hosts.toml")).unwrap_err();
        assert!(matches!(error, CoreError::Parse { .. }));
    }

    #[test]
    fn a_host_with_no_reason_is_refused() {
        let text = "[[host]]\nname = \"example.com\"\nreason = \"  \"\n";
        let error = parse_download_hosts(text, Path::new("hosts.toml")).unwrap_err();
        assert!(matches!(error, CoreError::Parse { .. }));
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let text = "[[host]]\nname = \"example.com\"\nreason = \"a CDN\"\nnote = \"x\"\n";
        assert!(parse_download_hosts(text, Path::new("hosts.toml")).is_err());
    }
}
