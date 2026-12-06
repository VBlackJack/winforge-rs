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

//! Where an application comes from.
//!
//! The catalog lists the sources an application can be installed from, and a configured
//! order decides which one is tried. The shipped catalog lists a winget source for 201 of
//! its 210 applications and a vendor URL for only 21, of which 15 are a URL this program
//! can follow and the other six parse as unsupported (see below), so winget is the default
//! first choice and a vendor URL the fallback: the opposite order would mean writing and
//! re-verifying a resolver per vendor for the whole catalog, which is the work nobody has
//! been doing. Nothing in the shipped catalog had been re-verified for six months when it
//! was read.
//!
//! A vendor URL that has to be discovered at run time is deliberately not expressible
//! yet. The shipped data already needs four different discovery mechanisms: a GitHub
//! release asset, a vendor JSON index, an HTML directory listing, and a redirecting query
//! endpoint. A declarative language for all four is a programming language without a type
//! checker. Until one is designed, such a source parses into [`UrlResolver::Unsupported`]
//! and the catalog validator names it as a gap rather than pretending to support it.
// The figures stated in the module documentation above (the sentence that begins "The shipped
// catalog lists": the applications, those with a winget source, those with a vendor URL, and
// those whose vendor URL this program can follow)
// are locked by `crates/winforge-cli/tests/documented_figures.rs`. They are listed here, in
// one block, because a `//` line does not appear in the rendered documentation. Edit the
// sentence and these lines together.
// figure: winget-sources = 201
// figure: catalog-applications = 210
// figure: direct-sources = 21
// figure: direct-resolvable = 15

use std::fmt;

use serde::{Deserialize, Serialize};

/// Which kind of source a [`SourceSpec`] is, for ordering and reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// The Windows Package Manager.
    Winget,
    /// Chocolatey.
    Chocolatey,
    /// The Microsoft Store, through the winget msstore source.
    Store,
    /// An installer downloaded straight from the vendor.
    Direct,
    /// A Windows optional feature, enabled rather than installed.
    WindowsFeature,
}

/// The order sources are tried in when the configuration does not say otherwise.
pub const DEFAULT_SOURCE_ORDER: [SourceKind; 5] = [
    SourceKind::Winget,
    SourceKind::Direct,
    SourceKind::Chocolatey,
    SourceKind::Store,
    SourceKind::WindowsFeature,
];

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Winget => "winget",
            Self::Chocolatey => "chocolatey",
            Self::Store => "store",
            Self::Direct => "direct",
            Self::WindowsFeature => "windows-feature",
        };
        f.write_str(text)
    }
}

/// One way of installing an application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceSpec {
    /// Installed by the winget command.
    Winget {
        /// The winget package identifier, for example Google.Chrome.
        id: String,
    },
    /// Installed by the choco command.
    Chocolatey {
        /// The Chocolatey package name, for example googlechrome.
        package: String,
    },
    /// Installed from the Microsoft Store through the winget msstore source.
    Store {
        /// The store product identifier.
        product_id: String,
    },
    /// Downloaded from the vendor and run.
    Direct(DirectSource),
    /// Enabled with DISM rather than installed. Not supported yet.
    WindowsFeature {
        /// The optional feature name, for example Containers-DisposableClientVM.
        feature: String,
    },
}

impl SourceSpec {
    /// Which kind of source this is.
    #[must_use]
    pub const fn kind(&self) -> SourceKind {
        match self {
            Self::Winget { .. } => SourceKind::Winget,
            Self::Chocolatey { .. } => SourceKind::Chocolatey,
            Self::Store { .. } => SourceKind::Store,
            Self::Direct(_) => SourceKind::Direct,
            Self::WindowsFeature { .. } => SourceKind::WindowsFeature,
        }
    }

    /// The identifier this source is named by, for a log line or a receipt.
    #[must_use]
    pub fn identifier(&self) -> &str {
        match self {
            Self::Winget { id } => id,
            Self::Chocolatey { package } => package,
            Self::Store { product_id } => product_id,
            Self::Direct(direct) => &direct.url,
            Self::WindowsFeature { feature } => feature,
        }
    }

    /// Whether the engine can carry this source out unattended today.
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        match self {
            Self::Winget { .. } | Self::Chocolatey { .. } | Self::Store { .. } => true,
            Self::Direct(direct) => direct.resolver.is_supported(),
            Self::WindowsFeature { .. } => false,
        }
    }
}

/// An installer downloaded straight from the vendor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectSource {
    /// The URL the artifact is fetched from, or the resolver starting point.
    pub url: String,
    /// How the final URL is arrived at.
    #[serde(default)]
    pub resolver: UrlResolver,
    /// The digest the downloaded bytes must have, when the vendor publishes a stable one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Digest>,
    /// The certificate subject the signature is expected to name. Recorded but not
    /// enforced yet, because verifying it needs `WinVerifyTrust`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_publisher: Option<String>,
    /// The name to save the artifact under, when the URL does not end in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
}

/// How the final download URL is arrived at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UrlResolver {
    /// The URL in the catalog is the artifact. The only kind supported today.
    #[default]
    Static,
    /// A discovery mechanism the engine does not implement. Carried so the catalog can
    /// record it and the validator can report it, never attempted.
    Unsupported {
        /// A short name for the mechanism, for example github-release.
        mechanism: String,
        /// What would have to be done, in English, for whoever implements it.
        detail: String,
    },
    /// A resolver mechanism written by a newer build that this build does not know.
    ///
    /// Never attempted, like [`UrlResolver::Unsupported`]. `#[serde(other)]` must sit on a
    /// unit variant, so when this fallback fires the `mechanism` and `detail` a later build
    /// wrote in an `Unsupported` row are discarded. That loss is unavoidable and is still
    /// better than refusing every command.
    #[serde(other)]
    Unknown,
}

impl UrlResolver {
    /// Whether the engine can follow this resolver today.
    #[must_use]
    pub const fn is_supported(&self) -> bool {
        matches!(self, Self::Static)
    }
}

/// A SHA256 digest, written in the catalog as 64 hexadecimal characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Sha256Digest([u8; 32]);

impl Sha256Digest {
    /// Reads a digest from 64 hexadecimal characters, in either case.
    ///
    /// # Errors
    ///
    /// Returns [`DigestError`] when the text is not 64 hexadecimal characters.
    pub fn parse(text: &str) -> Result<Self, DigestError> {
        let text = text.trim();
        if text.len() != 64 {
            return Err(DigestError::Length(text.len()));
        }
        let mut bytes = [0_u8; 32];
        for (index, chunk) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
            let pair = std::str::from_utf8(chunk).map_err(|_| DigestError::NotHexadecimal)?;
            bytes[index] = u8::from_str_radix(pair, 16).map_err(|_| DigestError::NotHexadecimal)?;
        }
        Ok(Self(bytes))
    }

    /// The digest as bytes, to compare against a computed one.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Builds a digest from bytes a hash function produced.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// Why a digest could not be read.
#[derive(Debug, thiserror::Error)]
pub enum DigestError {
    /// The text was not 64 characters long.
    #[error("a SHA256 digest is 64 hexadecimal characters, this one is {0}")]
    Length(usize),
    /// The text held something other than hexadecimal digits.
    #[error("a SHA256 digest holds hexadecimal digits only")]
    NotHexadecimal,
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

impl TryFrom<String> for Sha256Digest {
    type Error = DigestError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Sha256Digest> for String {
    fn from(value: Sha256Digest) -> Self {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{DirectSource, Sha256Digest, SourceKind, SourceSpec, UrlResolver};

    #[test]
    fn an_unknown_resolver_kind_reads_as_the_fallback_variant() {
        let future = r#"{"kind":"a_future_resolver","mechanism":"x","extra":{"nested":[1,2]}}"#;
        let resolver: UrlResolver = serde_json::from_str(future).unwrap();
        assert_eq!(resolver, UrlResolver::Unknown);
        assert!(!resolver.is_supported());
        let source = SourceSpec::Direct(DirectSource {
            url: "https://example.invalid/setup.exe".to_owned(),
            resolver,
            sha256: None,
            expected_publisher: None,
            file_name: None,
        });
        assert!(!source.is_supported());
    }

    #[test]
    fn a_known_resolver_still_round_trips_next_to_the_fallback() {
        for resolver in [
            UrlResolver::Static,
            UrlResolver::Unsupported {
                mechanism: "github-release".to_owned(),
                detail: "pick the asset".to_owned(),
            },
        ] {
            let json = serde_json::to_string(&resolver).unwrap();
            assert_eq!(
                serde_json::from_str::<UrlResolver>(&json).unwrap(),
                resolver
            );
        }
    }

    #[test]
    fn a_digest_survives_a_round_trip_in_either_case() {
        let text = "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855";
        let digest = Sha256Digest::parse(text).unwrap();
        assert_eq!(digest.to_string(), text.to_lowercase());
        assert_eq!(Sha256Digest::parse(&digest.to_string()).unwrap(), digest);
    }

    #[test]
    fn a_digest_of_the_wrong_shape_is_refused() {
        assert!(Sha256Digest::parse("abc").is_err());
        assert!(Sha256Digest::parse(&"z".repeat(64)).is_err());
    }

    #[test]
    fn a_windows_feature_source_is_not_supported_yet() {
        let source = SourceSpec::WindowsFeature {
            feature: "Containers-DisposableClientVM".to_owned(),
        };
        assert_eq!(source.kind(), SourceKind::WindowsFeature);
        assert!(!source.is_supported());
    }

    #[test]
    fn an_unsupported_resolver_keeps_the_catalog_honest() {
        let resolver = UrlResolver::Unsupported {
            mechanism: "directory-listing".to_owned(),
            detail: "pick the win64 installer out of the listing".to_owned(),
        };
        assert!(!resolver.is_supported());
        assert!(UrlResolver::default().is_supported());
    }
}
