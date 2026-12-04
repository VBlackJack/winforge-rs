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

//! Deciding whether downloaded bytes are an installer, and what their digest is.
//!
//! A vendor URL that has moved commonly answers 200 with an HTML error page. Handed to
//! `CreateProcess` that fails with "not a valid Win32 application", which tells the user
//! nothing. The check here looks at the `Content-Type` the server sent and at the first
//! bytes of the body, and names what was really served.

use std::fmt;

use sha2::{Digest, Sha256};
use winforge_core::source::Sha256Digest;

/// How many leading bytes the signature check needs.
pub const SNIFF_LENGTH: usize = 512;

/// What the first bytes of a download say it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    /// A Windows executable: the `MZ` header.
    PortableExecutable,
    /// A Windows Installer package: an OLE compound document.
    WindowsInstallerPackage,
    /// A web page.
    Html,
    /// A ZIP archive, which an MSIX package also is. Neither is run as a process.
    Archive,
    /// Something else, or nothing.
    Unrecognised,
}

impl ContentKind {
    /// Whether this is something a process can be started from, or `msiexec` given.
    #[must_use]
    pub const fn is_installer(self) -> bool {
        matches!(
            self,
            Self::PortableExecutable | Self::WindowsInstallerPackage
        )
    }
}

const PE_SIGNATURE: &[u8] = b"MZ";
const OLE_SIGNATURE: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const ZIP_SIGNATURE: &[u8] = b"PK\x03\x04";
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Looks at the first bytes of a download.
#[must_use]
pub fn sniff(head: &[u8]) -> ContentKind {
    if head.starts_with(PE_SIGNATURE) {
        return ContentKind::PortableExecutable;
    }
    if head.starts_with(OLE_SIGNATURE) {
        return ContentKind::WindowsInstallerPackage;
    }
    if head.starts_with(ZIP_SIGNATURE) {
        return ContentKind::Archive;
    }
    if looks_like_html(head) {
        return ContentKind::Html;
    }
    ContentKind::Unrecognised
}

fn looks_like_html(head: &[u8]) -> bool {
    let head = head.strip_prefix(UTF8_BOM).unwrap_or(head);
    let start = head
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(head.len());
    let text: Vec<u8> = head[start..]
        .iter()
        .take(64)
        .map(u8::to_ascii_lowercase)
        .collect();
    [
        b"<!doctype".as_slice(),
        b"<html",
        b"<head",
        b"<body",
        b"<?xml",
        b"<script",
    ]
    .iter()
    .any(|tag| text.starts_with(tag))
}

/// Why bytes were refused as an installer, as carried by
/// [`EngineError::NotAnInstaller`](crate::error::EngineError::NotAnInstaller).
///
/// The `Display` text is English, for logs and maintainers; what a person reads is chosen
/// by the presentation crates from the variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallerRefusal {
    /// The `Content-Type` header said the server answered with a web page.
    DeclaredWebPage {
        /// The media type, lower case and without parameters.
        media: String,
    },
    /// The `Content-Type` header said the server answered with text.
    DeclaredText {
        /// The media type, lower case and without parameters.
        media: String,
    },
    /// The first bytes of the body are not a kind the caller accepts.
    ///
    /// `found` can be a kind that is an installer: a caller that accepts only archives
    /// refuses an executable. `expected` says what would have been accepted, so a reader
    /// can be told the kind was not the expected one without a contradiction.
    WrongKind {
        /// What the first bytes say the body is.
        found: ContentKind,
        /// The kinds the caller accepts.
        expected: Vec<ContentKind>,
        /// The `Content-Type` header as the server sent it, when there was one.
        media: Option<String>,
    },
}

impl fmt::Display for InstallerRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeclaredWebPage { media } => write!(
                f,
                "it answered with a web page (Content-Type: {media}); the URL served a web page \
                 or text instead of an installer"
            ),
            Self::DeclaredText { media } => write!(
                f,
                "it answered with text (Content-Type: {media}); the URL served a web page or \
                 text instead of an installer"
            ),
            Self::WrongKind { found, media, .. } => match found {
                ContentKind::Html => f.write_str(
                    "the URL served a web page instead of an installer; the vendor link has \
                     probably moved",
                ),
                ContentKind::Archive => f.write_str(
                    "the URL served a ZIP archive, which is not an installer that can be run",
                ),
                ContentKind::Unrecognised => {
                    f.write_str(
                        "the first bytes are neither a Windows executable nor a Windows \
                         Installer package",
                    )?;
                    media
                        .as_ref()
                        .map_or(Ok(()), |value| write!(f, " (Content-Type: {value})"))
                }
                ContentKind::PortableExecutable | ContentKind::WindowsInstallerPackage => {
                    f.write_str("the download looks like an installer")
                }
            },
        }
    }
}

/// What the `Content-Type` header, when there is one, rules out.
///
/// Returns what the server claims to have served when that cannot be an installer, and
/// nothing when the header is absent or compatible. An `application/octet-stream` or an
/// `application/x-msdownload` is compatible: servers are loose about installers, so only
/// types that are certainly not one are refused.
#[must_use]
pub fn refused_content_type(content_type: Option<&str>) -> Option<InstallerRefusal> {
    let media = content_type?.split(';').next()?.trim().to_ascii_lowercase();
    let is_page = media == "text/html" || media == "application/xhtml+xml";
    if is_page {
        return Some(InstallerRefusal::DeclaredWebPage { media });
    }
    let is_text =
        media.starts_with("text/") || media == "application/json" || media == "application/xml";
    is_text.then_some(InstallerRefusal::DeclaredText { media })
}

/// A SHA256 computed while bytes are written.
#[derive(Debug, Default)]
pub struct StreamHasher {
    inner: Sha256,
}

impl StreamHasher {
    /// A hasher that has seen nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds more bytes.
    pub fn update(&mut self, bytes: &[u8]) {
        self.inner.update(bytes);
    }

    /// The digest of everything fed so far.
    #[must_use]
    pub fn finish(self) -> Sha256Digest {
        let bytes: [u8; 32] = self.inner.finalize().into();
        Sha256Digest::from_bytes(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::{ContentKind, InstallerRefusal, StreamHasher, refused_content_type, sniff};

    fn wrong_kind(found: ContentKind, media: Option<&str>) -> InstallerRefusal {
        InstallerRefusal::WrongKind {
            found,
            expected: vec![ContentKind::Archive],
            media: media.map(str::to_owned),
        }
    }

    #[test]
    fn executables_and_installer_packages_are_recognised_by_signature() {
        assert_eq!(sniff(b"MZ\x90\x00\x03"), ContentKind::PortableExecutable);
        let ole = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0];
        assert_eq!(sniff(&ole), ContentKind::WindowsInstallerPackage);
        assert!(sniff(b"MZ").is_installer());
    }

    #[test]
    fn a_web_page_is_recognised_whatever_its_case_or_leading_space() {
        assert_eq!(sniff(b"<!DOCTYPE html><html>"), ContentKind::Html);
        assert_eq!(sniff(b"\n  <HTML lang=en>"), ContentKind::Html);
        assert_eq!(sniff(b"\xEF\xBB\xBF<html>"), ContentKind::Html);
        assert!(!sniff(b"<html>").is_installer());
    }

    #[test]
    fn an_archive_and_an_empty_body_are_not_installers() {
        assert_eq!(sniff(b"PK\x03\x04rest"), ContentKind::Archive);
        assert_eq!(sniff(b""), ContentKind::Unrecognised);
        assert_eq!(sniff(b"hello"), ContentKind::Unrecognised);
    }

    #[test]
    fn only_content_types_that_cannot_be_an_installer_are_refused() {
        assert!(refused_content_type(Some("text/html; charset=utf-8")).is_some());
        assert!(refused_content_type(Some("TEXT/HTML")).is_some());
        assert!(refused_content_type(Some("application/json")).is_some());
        assert!(refused_content_type(Some("application/octet-stream")).is_none());
        assert!(refused_content_type(Some("application/x-msdownload")).is_none());
        assert!(refused_content_type(None).is_none());
    }

    #[test]
    fn the_refusal_for_a_web_page_says_so() {
        let message = wrong_kind(ContentKind::Html, Some("text/html")).to_string();
        assert!(message.contains("web page"));
    }

    #[test]
    fn installer_refusals_display_the_sentences_they_replaced() {
        let page = InstallerRefusal::DeclaredWebPage {
            media: "text/html".to_owned(),
        };
        assert_eq!(
            page.to_string(),
            "it answered with a web page (Content-Type: text/html); the URL served a web page \
             or text instead of an installer"
        );
        let text = InstallerRefusal::DeclaredText {
            media: "application/json".to_owned(),
        };
        assert_eq!(
            text.to_string(),
            "it answered with text (Content-Type: application/json); the URL served a web page \
             or text instead of an installer"
        );
        let content = |kind, media: Option<&str>| wrong_kind(kind, media).to_string();
        assert_eq!(
            content(ContentKind::Html, Some("text/html")),
            "the URL served a web page instead of an installer; the vendor link has probably moved"
        );
        assert_eq!(
            content(ContentKind::Archive, None),
            "the URL served a ZIP archive, which is not an installer that can be run"
        );
        assert_eq!(
            content(ContentKind::Unrecognised, None),
            "the first bytes are neither a Windows executable nor a Windows Installer package"
        );
        assert_eq!(
            content(ContentKind::Unrecognised, Some("application/pdf")),
            "the first bytes are neither a Windows executable nor a Windows Installer package \
             (Content-Type: application/pdf)"
        );
        assert_eq!(
            content(ContentKind::PortableExecutable, None),
            "the download looks like an installer"
        );
        assert_eq!(
            content(ContentKind::WindowsInstallerPackage, None),
            "the download looks like an installer"
        );
    }

    #[test]
    fn the_wrong_kind_text_does_not_depend_on_what_was_expected() {
        let refusal = |expected| InstallerRefusal::WrongKind {
            found: ContentKind::PortableExecutable,
            expected,
            media: None,
        };
        assert_eq!(
            refusal(vec![ContentKind::Archive]).to_string(),
            refusal(Vec::new()).to_string()
        );
    }

    #[test]
    fn a_refused_content_type_keeps_its_lower_case_media_type() {
        assert_eq!(
            refused_content_type(Some("Text/HTML; charset=utf-8")),
            Some(InstallerRefusal::DeclaredWebPage {
                media: "text/html".to_owned()
            })
        );
        assert_eq!(
            refused_content_type(Some("text/plain")),
            Some(InstallerRefusal::DeclaredText {
                media: "text/plain".to_owned()
            })
        );
    }

    #[test]
    fn the_digest_of_nothing_is_the_well_known_one() {
        let digest = StreamHasher::new().finish();
        assert_eq!(
            digest.to_string(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_zip_and_a_web_page_are_told_apart_by_their_first_bytes() {
        // An MSIX is a ZIP: the signature is tested before any web page marker, and the
        // two cannot both match, so accepting archives never lets a web page through.
        assert_eq!(sniff(b"PK\x03\x04<html>"), ContentKind::Archive);
        assert_eq!(sniff(b"<html>PK\x03\x04"), ContentKind::Html);
        assert!(!ContentKind::Archive.is_installer());
    }

    #[test]
    fn the_default_accepted_kinds_are_exactly_the_installer_kinds() {
        // `is_installer` and the default `accepted_kinds` of the download stage are one
        // policy written twice. This keeps them from drifting apart.
        let kinds = [
            ContentKind::PortableExecutable,
            ContentKind::WindowsInstallerPackage,
            ContentKind::Html,
            ContentKind::Archive,
            ContentKind::Unrecognised,
        ];
        let options = crate::download::DownloadOptions::default();
        for kind in kinds {
            assert_eq!(options.accepts(kind), kind.is_installer(), "{kind:?}");
        }
    }
}
