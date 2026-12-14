// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Publish leg for the managed-config tier — `ocx config push`: one `config.toml`
//! as an ordinary package (`adr_managed_config_tier.md` v2 amendment).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ocx_config::ConfigTier;
use ocx_config::chain::{
    ChainCaps, ChainLookup, ChainOutcome, ChainRefusal, ChainResolution, GraphNode, RepositoryKey,
};
use ocx_config::document::{ConfigDocumentError, DocumentOrigin, MAX_SUCCESSORS, parse_config_document, read_header};
use ocx_config::tls::{ExtraRootsSource, TlsError, parse_pem, read_path};
use ocx_exit::{Pick, Row};
use ocx_oci::client::ReadAddressing;
use ocx_oci::layer_ref::LayerRef;
use ocx_oci::media_type::{ArtifactKind, DocumentKind, artifact_kind};
use ocx_oci::{Client, Digest, OciIdentifier, PackageRef, PinnedPackageRef, Platform};
use ocx_package::info::Info;
use ocx_package::metadata::{Metadata, bundle};
use ocx_package::publisher::document::{
    DocumentPublishError, TagBlockers, plan_document_tags, push_document_untagged, tag_document,
};
use ocx_package::publisher::{Publisher, PushOutcome};
use ocx_package::version::Version;
use ocx_util::fs::{BoundedReadError, read_bounded_async};

use crate::PackageManager;
use crate::tasks::config_graph::FetchedGraph;
use crate::{SignOptions, SignReport};

// ── Options ───────────────────────────────────────────────────────────────────

/// Options for [`publish_managed_config`].
#[derive(Debug, Clone)]
pub struct ManagedConfigPublishOptions {
    /// Also update the rolling tags derived from the pushed version tag.
    pub cascade: bool,
    /// `ocx config update` consumes only the `any/any` entry, so any other
    /// platform publishes a package it cannot use.
    pub platform: Platform,
}

// ── `ocx config push`: request and outcome ────────────────────────────────────

/// Which artifact a push writes.
#[derive(Debug, Clone)]
pub enum ConfigPushArtifact {
    /// A `config.v2` document, the default.
    Document,
    /// The flat package 0.6.x hosts read; only this form has a platform.
    LegacyPackage { platform: Platform },
}

impl ConfigPushArtifact {
    /// Reads the `--legacy-package` and `--platform` flags together.
    ///
    /// # Errors
    ///
    /// [`ManagedConfigPublishError::PlatformWithoutLegacyPackage`] for a platform on a document push.
    pub fn from_flags(legacy_package: bool, platform: Option<Platform>) -> Result<Self, ManagedConfigPublishError> {
        match (legacy_package, platform) {
            (true, platform) => Ok(Self::LegacyPackage {
                platform: platform.unwrap_or(Platform::Any),
            }),
            (false, None) => Ok(Self::Document),
            (false, Some(_)) => Err(ManagedConfigPublishError::PlatformWithoutLegacyPackage),
        }
    }
}

/// One `ocx config push`.
pub struct ConfigPushRequest<'a> {
    /// The primary tag is the tag of this identifier.
    pub identifier: &'a OciIdentifier,
    pub file: &'a Path,
    /// Also write the rolling tags derived from the primary tag.
    pub cascade: bool,
    /// Turn any notice into [`DocumentPublishError::NoticeDenied`].
    pub deny_notices: bool,
    pub artifact: ConfigPushArtifact,
    /// Sign the pushed document manifest; a legacy package signs through the package round instead.
    pub sign: Option<&'a SignOptions>,
}

/// A base of the chain that names a successor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupersededBase {
    pub base: String,
    pub successor: String,
}

/// The `requires.ocx` text before and after a push.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiresChanged {
    pub from: Option<String>,
    pub to: Option<String>,
}

/// What the push noticed about the chain and the document it replaces (ADR § 7.8.5).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfigPushNotices {
    pub superseded_bases: Vec<SupersededBase>,
    pub requires_changed: Option<RequiresChanged>,
}

impl ConfigPushNotices {
    fn any(&self) -> bool {
        !self.superseded_bases.is_empty() || self.requires_changed.is_some()
    }

    /// The notice that fired, named for the refusal under `--deny-notices`.
    fn describe(&self) -> String {
        let mut parts: Vec<String> = self
            .superseded_bases
            .iter()
            .map(|superseded| format!("base '{}' names a successor, {}", superseded.base, superseded.successor))
            .collect();
        if self.requires_changed.is_some() {
            parts.push("requires.ocx changed".to_owned());
        }
        parts.join("; ")
    }
}

/// What a push published.
#[derive(Debug)]
pub enum ConfigPushKind {
    /// A `config.v2` document at this manifest digest.
    Document { manifest_digest: Digest },
    /// The legacy package.
    LegacyPackage(PushOutcome),
}

/// The result of [`push_config`].
pub struct ConfigPushOutcome {
    pub kind: ConfigPushKind,
    /// Every tag written, primary first.
    pub tags_written: Vec<String>,
    pub notices: ConfigPushNotices,
    /// Set when a document push signed its manifest.
    pub signature: Option<SignReport>,
}

// ── Errors ────────────────────────────────────────────────────────────────────

/// Errors raised while validating or publishing a managed-config payload.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum ManagedConfigPublishError {
    /// A document has no platform, so `--platform` without `--legacy-package` is a usage error.
    #[error("a platform applies only with `--legacy-package`: a config document has none")]
    #[exit(
        UsageError,
        slug = "config_push_platform_requires_legacy_package",
        summary = "A platform was given for a config document; drop it or push with --legacy-package"
    )]
    PlatformWithoutLegacyPackage,

    /// A legacy package is read by 0.6.x hosts, which know none of the document header keys.
    #[error("a legacy managed-config package cannot carry `{key}`; push it as a config document instead")]
    #[exit(
        DataError,
        slug = "config_document_invalid",
        summary = "A config document is not valid TOML or breaks the document rules; fix the document and retry"
    )]
    LegacyPackageHeaderKey { key: &'static str },

    /// More `[[successor]]` entries than a reader keeps.
    #[error("config document names {count} successors; at most {maximum} are allowed")]
    #[exit(
        DataError,
        slug = "config_document_invalid",
        summary = "A config document is not valid TOML or breaks the document rules; fix the document and retry"
    )]
    TooManySuccessors { count: usize, maximum: usize },

    /// A `[[successor]]` names a source no host can read as a reference.
    #[error("config document names the successor `{source_text}`, which is not a valid package reference")]
    #[exit(
        DataError,
        slug = "config_document_invalid",
        summary = "A config document is not valid TOML or breaks the document rules; fix the document and retry"
    )]
    InvalidSuccessor { source_text: String },

    /// The document header or a version 1 `[patches]` key breaks the document rules.
    #[error("invalid config document")]
    #[exit(delegate = source)]
    Document {
        #[source]
        source: Box<ConfigDocumentError>,
    },

    /// The chain below the pushed document does not resolve (conflict, cycle, cap) or a base cannot be fetched.
    #[error("failed to resolve the config chain of the pushed document")]
    #[exit(delegate = source)]
    ChainFailed {
        #[source]
        source: Box<crate::Error>,
    },

    /// Kind guard, notice refusal or the document upload itself.
    #[error("failed to publish config document")]
    #[exit(delegate = source)]
    DocumentPublishFailed {
        #[source]
        source: Box<DocumentPublishError>,
    },

    /// The document is uploaded by digest; signing it failed, so no tag was written.
    #[error("config document uploaded but signing it failed; no tag was written")]
    #[exit(delegate = source)]
    SignFailed {
        #[source]
        source: Box<crate::Error>,
    },

    #[error("failed to read managed config payload '{}'", path.display())]
    #[exit(with = read_failure, rows((NotFound, slug = "managed_config_input_not_found", summary = "A file the managed-config payload names does not exist"), (PermissionDenied, slug = "permission_denied", summary = "The operating system refused access to a file or directory"), (IoError, slug = "managed_config_payload_read_failed", summary = "Reading the managed-config payload failed")))]
    ReadFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Over [`ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES`].
    #[error("managed config payload is {actual} bytes, exceeding the maximum allowed {maximum} bytes")]
    #[exit(
        ConfigError,
        slug = "managed_config_payload_too_large",
        summary = "The managed-config payload exceeds the allowed size"
    )]
    PayloadTooLarge {
        /// Both sizes are in bytes.
        actual: u64,
        maximum: u64,
    },

    /// Not UTF-8, not TOML, or not the config schema.
    #[error("managed config payload is not a valid config file")]
    #[exit(
        ConfigError,
        slug = "managed_config_payload_invalid_toml",
        summary = "The managed-config payload is not a valid config file"
    )]
    InvalidToml {
        #[source]
        source: ocx_config::error::ParseFailure,
    },

    /// A consumer strips a published `[managed]` section anyway.
    #[error("managed config payload must not contain a [managed] section")]
    #[exit(
        ConfigError,
        slug = "managed_config_contains_managed_section",
        summary = "The managed-config payload contains a [managed] section"
    )]
    ContainsManagedSection,

    /// The payload carries the retired `[trust.sigstore]` table, which no consumer reads.
    #[error(
        "managed config payload declares `[trust.sigstore]`, which is no longer read; move its keys to \
         `[sigstore.\"<fulcio host>\"]` (the host of its fulcio_url, or \"fulcio.sigstore.dev\"), and add \
         `sigstore = \"<fulcio host>\"` to each keyless signer that trusted it"
    )]
    #[exit(
        ConfigError,
        slug = "trust_sigstore_retired",
        summary = "A config file declares the retired [trust.sigstore] table"
    )]
    TrustSigstoreRetired,

    /// A `[sigstore."<authority>"]` key, or a keyless signer's `sigstore` value, is not a valid authority.
    #[error("managed config payload names an invalid Sigstore authority")]
    #[exit(
        ConfigError,
        slug = "sigstore_authority_invalid",
        summary = "A Sigstore authority is not a valid host and port"
    )]
    SigstoreAuthorityInvalid {
        #[source]
        source: ocx_trust::SigstoreAuthorityError,
    },

    /// Two `[sigstore."<key>"]` keys of the payload spell the same authority.
    #[error(
        "managed config payload names one Sigstore authority twice: [sigstore.\"{first}\"] and \
         [sigstore.\"{second}\"]; keep one table"
    )]
    #[exit(
        ConfigError,
        slug = "sigstore_authority_invalid",
        summary = "A Sigstore authority is not a valid host and port"
    )]
    SigstoreAuthorityDuplicate { first: String, second: String },

    /// A `[sigstore."<authority>"]` table whose `fulcio_url` names another authority than its key.
    #[error(
        "managed config payload: [sigstore.\"{authority}\"] sets fulcio_url `{fulcio_url}`, whose authority differs from the table key"
    )]
    #[exit(
        ConfigError,
        slug = "sigstore_table_key_mismatch",
        summary = "A Sigstore table's fulcio_url names another authority than its key"
    )]
    SigstoreTableKeyMismatch { authority: String, fulcio_url: String },

    /// Both `trusted_root` and `trusted_root_json`: which one wins is not predictable from the file.
    #[error(
        "managed config payload declares both trusted_root and trusted_root_json in [sigstore.\"{authority}\"]: keep one"
    )]
    #[exit(
        ConfigError,
        slug = "ambiguous_trust_root",
        summary = "The payload declares both trusted_root and trusted_root_json"
    )]
    AmbiguousTrustRoot { authority: String },

    /// Both `extra_ca_certs` and `extra_ca_certs_pem`, for the same reason as [`Self::AmbiguousTrustRoot`].
    #[error("managed config payload declares both extra_ca_certs and extra_ca_certs_pem: keep one")]
    #[exit(
        ConfigError,
        slug = "ambiguous_extra_ca_certs",
        summary = "Both extra_ca_certs and extra_ca_certs_pem are declared"
    )]
    AmbiguousExtraCaCerts,

    /// A `[[trust.policy]]` key signer names a path, which exists only on the operator's disk.
    #[error("managed config payload declares a key signer by path in [[trust.policy]]: inline it as `key_pem` instead")]
    #[exit(
        ConfigError,
        slug = "managed_config_key_by_path",
        summary = "The payload declares a trust-policy key signer by path instead of inline"
    )]
    ManagedConfigKeyByPath,

    /// A `[[trust.policy]]` entry does not compile, which would fail closed on every consumer at once.
    #[error("managed config payload declares an unusable [[trust.policy]] entry")]
    #[exit(with = trust_policy_backend, rows((Unsupported, slug = "unsupported_key_backend", summary = "A key reference names a recognised key backend this build does not implement"), (ConfigError, slug = "trust_policy_invalid", summary = "A trust policy entry is malformed")))]
    InvalidTrustPolicy {
        #[source]
        source: ocx_trust::TrustPolicyError,
    },

    /// A path key of the payload starts with a `~` that cannot expand.
    #[error("cannot resolve a path the payload declares")]
    #[exit(delegate = source)]
    DeclaredPathUnresolvable {
        #[source]
        source: Box<ocx_config::error::Error>,
    },

    #[error("failed to read trusted root '{}' named by a [sigstore] table trusted_root", path.display())]
    #[exit(with = read_failure, rows((NotFound, slug = "managed_config_input_not_found", summary = "A file the managed-config payload names does not exist"), (PermissionDenied, slug = "permission_denied", summary = "The operating system refused access to a file or directory"), (IoError, slug = "trusted_root_read_failed", summary = "Reading the trusted root the payload names failed")))]
    TrustedRootReadFailed {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("trusted root '{}' is not a usable Sigstore trusted root: {detail}", path.display())]
    #[exit(
        ConfigError,
        slug = "trusted_root_invalid",
        summary = "The named file is not a usable Sigstore trusted root"
    )]
    TrustedRootInvalid {
        /// The resolved trusted-root path.
        path: PathBuf,
        detail: String,
    },

    /// Carries [`ExtraRootsSource`], not a path, so a PEM body pasted where a
    /// path belongs is redacted rather than echoed (CWE-532).
    #[error("cannot read {origin} named by the payload")]
    #[exit(with = read_failure, rows((NotFound, slug = "managed_config_input_not_found", summary = "A file the managed-config payload names does not exist"), (PermissionDenied, slug = "permission_denied", summary = "The operating system refused access to a file or directory"), (IoError, slug = "extra_ca_certs_read_failed", summary = "Reading the extra CA bundle the payload names failed")))]
    ExtraCaCertsReadFailed {
        origin: ExtraRootsSource,
        #[source]
        source: std::io::Error,
    },

    /// The file named by `extra_ca_certs` is not a usable CA bundle (65: the
    /// bytes are wrong); the inner verdict names the path, so this must not.
    #[error("the extra CA certificate bundle named by the payload is not usable")]
    #[exit(
        DataError,
        slug = "extra_ca_certs_invalid",
        summary = "The extra CA bundle the payload names is not usable"
    )]
    ExtraCaCertsInvalid {
        #[source]
        source: ocx_config::tls::TlsError,
    },

    /// The inline `extra_ca_certs_pem` is not a usable CA bundle (78: the
    /// payload's own content is wrong); the inner verdict names the key, so this must not.
    #[error("the extra CA certificate bundle inlined in the payload is not usable")]
    #[exit(
        ConfigError,
        slug = "extra_ca_certs_pem_invalid",
        summary = "The extra CA bundle inlined in the payload is not usable"
    )]
    ExtraCaCertsPemInvalid {
        #[source]
        source: TlsError,
    },

    /// Strict, never lossy: a lossy decode can grow a bundle that fits the
    /// read cap past the consumer's equal inline cap.
    #[error(
        "{origin} is not UTF-8 and cannot be inlined; strip the non-UTF-8 label lines outside the \
         -----BEGIN/-----END blocks"
    )]
    #[exit(
        DataError,
        slug = "extra_ca_certs_not_utf8",
        summary = "The extra CA bundle is not UTF-8 and cannot be persisted"
    )]
    ExtraCaCertsNotUtf8 {
        origin: ExtraRootsSource,
        #[source]
        source: std::str::Utf8Error,
    },

    #[error("failed to stage managed config payload for publishing")]
    #[exit(
        IoError,
        slug = "managed_config_stage_failed",
        summary = "Staging the managed-config payload for publishing failed"
    )]
    StageFailed {
        #[source]
        source: std::io::Error,
    },

    #[error("failed to bundle managed config payload")]
    #[exit(delegate = source)]
    BundleFailed {
        #[source]
        source: Box<crate::Error>,
    },

    #[error("failed to list existing tags for '{identifier}'")]
    #[exit(delegate = source)]
    ListTagsFailed {
        identifier: Box<OciIdentifier>,
        #[source]
        source: Box<crate::Error>,
    },

    #[error("failed to push managed config package")]
    #[exit(delegate = source)]
    PushFailed {
        #[source]
        source: Box<crate::Error>,
    },
}

/// A read failure answers by the `io::Error` kind: 79 absent, 77 refused, else the variant's own 74 row.
fn read_failure(error: &ManagedConfigPublishError, [not_found, denied, other]: [Row; 3]) -> Pick<'_> {
    let (ManagedConfigPublishError::ReadFailed { source, .. }
    | ManagedConfigPublishError::TrustedRootReadFailed { source, .. }
    | ManagedConfigPublishError::ExtraCaCertsReadFailed { source, .. }) = error
    else {
        return Pick::row(other);
    };
    Pick::row(match source.kind() {
        std::io::ErrorKind::NotFound => not_found,
        std::io::ErrorKind::PermissionDenied => denied,
        _ => other,
    })
}

/// Parity with `--key` and the local config tiers, which answer 85 for an unsupported key backend.
fn trust_policy_backend(error: &ManagedConfigPublishError, [unsupported, invalid]: [Row; 2]) -> Pick<'_> {
    match error {
        ManagedConfigPublishError::InvalidTrustPolicy { source } if source.names_unsupported_backend() => {
            Pick::row(unsupported)
        }
        _ => Pick::row(invalid),
    }
}

/// Whether a key signer names its key by path; a KMS reference travels with the
/// payload and must not be refused, and an unparseable one is left to `compile()`.
fn names_a_path(key: &ocx_trust::KeyMatcher) -> bool {
    key.key
        .as_deref()
        .and_then(|reference| ocx_trust::key_ref::KeyRef::parse(reference).ok())
        .is_some_and(|reference| reference.as_path().is_some())
}

/// The publish-side spelling of a Sigstore table refusal the config loader raises.
fn sigstore_table_refusal(error: ocx_config::error::Error) -> ManagedConfigPublishError {
    use ocx_config::error::Error;
    match error {
        Error::SigstoreAuthorityInvalid(source) => ManagedConfigPublishError::SigstoreAuthorityInvalid { source },
        Error::SigstoreAuthorityDuplicate { first, second } => {
            ManagedConfigPublishError::SigstoreAuthorityDuplicate { first, second }
        }
        Error::SigstoreTableKeyMismatch { authority, fulcio_url } => {
            ManagedConfigPublishError::SigstoreTableKeyMismatch { authority, fulcio_url }
        }
        other => ManagedConfigPublishError::InvalidToml {
            source: ocx_config::error::ParseFailure::from_message(other.to_string()),
        },
    }
}

// ── Pure validation ───────────────────────────────────────────────────────────

/// Validates a managed-config payload purely over its bytes and returns it as text.
///
/// # Errors
///
/// [`ManagedConfigPublishError::PayloadTooLarge`],
/// [`ManagedConfigPublishError::InvalidToml`],
/// [`ManagedConfigPublishError::ContainsManagedSection`],
/// [`ManagedConfigPublishError::TrustSigstoreRetired`],
/// [`ManagedConfigPublishError::AmbiguousTrustRoot`],
/// [`ManagedConfigPublishError::AmbiguousExtraCaCerts`],
/// [`ManagedConfigPublishError::ManagedConfigKeyByPath`],
/// [`ManagedConfigPublishError::InvalidTrustPolicy`].
pub fn validate_managed_config_payload(bytes: &[u8]) -> Result<&str, ManagedConfigPublishError> {
    let actual = bytes.len() as u64;
    let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES;
    if actual > maximum {
        return Err(ManagedConfigPublishError::PayloadTooLarge { actual, maximum });
    }

    let text = std::str::from_utf8(bytes).map_err(|utf8_error| ManagedConfigPublishError::InvalidToml {
        source: ocx_config::error::ParseFailure::from_message(utf8_error.to_string()),
    })?;
    // Ahead of the typed parse, which would drop the table silently.
    if ocx_config::loader::ConfigLoader::declares_retired_trust_sigstore(text) {
        return Err(ManagedConfigPublishError::TrustSigstoreRetired);
    }
    ocx_config::loader::ConfigLoader::check_sigstore_authorities(text).map_err(sigstore_table_refusal)?;
    let parsed: ocx_config::Config = toml::from_str(text).map_err(|source| ManagedConfigPublishError::InvalidToml {
        source: ocx_config::error::ParseFailure::new(&source, text),
    })?;
    parsed.validate_sigstore_tables().map_err(sigstore_table_refusal)?;

    if parsed.managed.is_some() {
        return Err(ManagedConfigPublishError::ContainsManagedSection);
    }
    if let Some((authority, _)) = parsed
        .sigstore
        .iter()
        .flat_map(|tables| tables.iter())
        .find(|(_, table)| table.trusted_root.is_some() && table.trusted_root_json.is_some())
    {
        return Err(ManagedConfigPublishError::AmbiguousTrustRoot {
            authority: authority.to_string(),
        });
    }
    if parsed.extra_ca_certs.is_some() && parsed.extra_ca_certs_pem.is_some() {
        return Err(ManagedConfigPublishError::AmbiguousExtraCaCerts);
    }
    if let Some(trust) = parsed.trust.as_ref()
        && trust.policy.iter().any(|policy| {
            policy
                .signers
                .iter()
                .any(|signer| matches!(signer, ocx_trust::SignerSpec::Key(key) if names_a_path(key)))
        })
    {
        return Err(ManagedConfigPublishError::ManagedConfigKeyByPath);
    }
    // After the key-by-path refusal, or compiling would read a file from the operator's disk.
    for policy in parsed.trust.iter().flat_map(|trust| trust.policy.iter()) {
        policy
            .compile()
            .map_err(|source| ManagedConfigPublishError::InvalidTrustPolicy { source })?;
    }
    Ok(text)
}

/// Every path-form trust root a payload declares, with the instance whose table declares it.
#[must_use]
pub fn declared_trusted_roots(text: &str) -> Vec<(ocx_trust::SigstoreAuthority, PathBuf)> {
    let Ok(parsed) = toml::from_str::<ocx_config::Config>(text) else {
        return Vec::new();
    };
    parsed
        .sigstore
        .iter()
        .flat_map(|tables| tables.iter())
        .filter_map(|(authority, table)| Some((authority.clone(), table.trusted_root.clone()?)))
        .collect()
}

/// The path-form `extra_ca_certs` a payload declares, if any.
#[must_use]
pub fn declared_extra_ca_certs(text: &str) -> Option<PathBuf> {
    let parsed: ocx_config::Config = toml::from_str(text).ok()?;
    parsed.extra_ca_certs
}

/// The inline `extra_ca_certs_pem` a payload authors directly, if any.
#[must_use]
pub fn declared_extra_ca_certs_pem(text: &str) -> Option<String> {
    let parsed: ocx_config::Config = toml::from_str(text).ok()?;
    parsed.extra_ca_certs_pem
}

/// Replaces a path-form `extra_ca_certs` with `extra_ca_certs_pem`, leaving the
/// rest of the document byte-identical; a payload without one is returned unchanged.
///
/// # Errors
/// [`ManagedConfigPublishError::InvalidToml`] when the payload is not TOML.
pub fn inline_extra_ca_certs(text: &str, pem: &str) -> Result<String, ManagedConfigPublishError> {
    let mut document =
        text.parse::<toml_edit::DocumentMut>()
            .map_err(|error| ManagedConfigPublishError::InvalidToml {
                source: ocx_config::error::ParseFailure::from_message(error.message()),
            })?;
    if document.remove("extra_ca_certs").is_none() {
        return Ok(text.to_string());
    }
    document.insert("extra_ca_certs_pem", toml_edit::value(pem));
    Ok(document.to_string())
}

/// Re-checks the size cap after inlining, which can grow the payload past it.
///
/// # Errors
/// [`ManagedConfigPublishError::PayloadTooLarge`] over the cap.
fn guard_inlined_payload_size(bytes: &[u8]) -> Result<(), ManagedConfigPublishError> {
    let actual = bytes.len() as u64;
    let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES;
    if actual > maximum {
        return Err(ManagedConfigPublishError::PayloadTooLarge { actual, maximum });
    }
    Ok(())
}

/// Replaces the path-form `trusted_root` of the `[sigstore."<authority>"]` table with `trusted_root_json`,
/// leaving the rest of the document byte-identical; a payload without that table or key is returned unchanged.
///
/// # Errors
///
/// [`ManagedConfigPublishError::InvalidToml`] when the payload is not TOML.
pub fn inline_trusted_root(
    text: &str,
    authority: &ocx_trust::SigstoreAuthority,
    json: &str,
) -> Result<String, ManagedConfigPublishError> {
    let mut document =
        text.parse::<toml_edit::DocumentMut>()
            .map_err(|error| ManagedConfigPublishError::InvalidToml {
                source: ocx_config::error::ParseFailure::from_message(error.message()),
            })?;
    let Some(tables) = document
        .get_mut("sigstore")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Ok(text.to_string());
    };
    // The key as written may differ from the normalised authority (`Fulcio.Example:443`).
    let Some(table) = tables
        .iter_mut()
        .find(|(key, _)| ocx_trust::SigstoreAuthority::parse(key).is_ok_and(|parsed| parsed == *authority))
        .and_then(|(_, item)| item.as_table_like_mut())
    else {
        return Ok(text.to_string());
    };
    if table.remove("trusted_root").is_none() {
        return Ok(text.to_string());
    }
    table.insert("trusted_root_json", toml_edit::value(json));
    Ok(document.to_string())
}

/// Resolves a declared path key of the payload with the loader's config path rule, so `ocx config push`
/// reads the file `~/ca.pem` names that every later load reads.
///
/// # Errors
///
/// [`ManagedConfigPublishError::DeclaredPathUnresolvable`] (78) for a `~user` value or a `~` with no home.
fn anchor_declared_path(key: &str, declared: &Path, config_path: &Path) -> Result<PathBuf, ManagedConfigPublishError> {
    ocx_config::loader::resolve_declared_path(key, declared, config_path).map_err(|source| {
        ManagedConfigPublishError::DeclaredPathUnresolvable {
            source: Box::new(source),
        }
    })
}

/// Reads and validates the bundle a path-form `extra_ca_certs` names, on the
/// blocking pool because [`read_path`] and [`parse_pem`] both block.
///
/// # Errors
///
/// [`ManagedConfigPublishError::ExtraCaCertsReadFailed`] for any read refusal,
/// including an over-cap or non-regular file (74: `InvalidInput`);
/// [`ManagedConfigPublishError::ExtraCaCertsInvalid`] (65) for unusable bytes.
async fn read_extra_ca_certs(path: &Path) -> Result<Vec<u8>, ManagedConfigPublishError> {
    let origin = publish_origin(path);
    let target = path.to_path_buf();
    let read = tokio::task::spawn_blocking(move || {
        let (bytes, origin) = read_path(&target, publish_origin(&target)).map_err(|error| match error {
            TlsError::Unreadable { origin, io } => {
                ManagedConfigPublishError::ExtraCaCertsReadFailed { origin, source: io }
            }
            source => ManagedConfigPublishError::ExtraCaCertsInvalid { source },
        })?;
        parse_pem(&bytes, &origin).map_err(|source| ManagedConfigPublishError::ExtraCaCertsInvalid { source })?;
        Ok(bytes)
    })
    .await;
    match read {
        Ok(result) => result,
        Err(join) => Err(ManagedConfigPublishError::ExtraCaCertsReadFailed {
            origin,
            source: std::io::Error::other(format!("extra CA certificate read task panicked: {join}")),
        }),
    }
}

/// The refusal origin for a path-form `extra_ca_certs`, with no tier because the
/// payload is not one of the consumer's config tiers.
fn publish_origin(path: &Path) -> ExtraRootsSource {
    ExtraRootsSource::ConfigPath {
        path: path.to_path_buf(),
        tier: None,
    }
}

/// Proves an authored `extra_ca_certs_pem` is a usable bundle, on the blocking
/// pool because [`parse_pem`] loads the platform trust store.
///
/// # Errors
///
/// [`ManagedConfigPublishError::ExtraCaCertsPemInvalid`] (78) for an unusable
/// bundle; [`ManagedConfigPublishError::StageFailed`] for a panicking pool task.
async fn validate_extra_ca_certs_pem(pem: String) -> Result<(), ManagedConfigPublishError> {
    tokio::task::spawn_blocking(move || {
        parse_pem(pem.as_bytes(), &ExtraRootsSource::ConfigInline(ConfigTier::Managed))
            .map(|_| ())
            .map_err(|source| ManagedConfigPublishError::ExtraCaCertsPemInvalid { source })
    })
    .await
    .map_err(|join| ManagedConfigPublishError::StageFailed {
        source: std::io::Error::other(format!("extra CA certificate validation task panicked: {join}")),
    })?
}

/// Reads the candidate payload, bounded at
/// [`ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES`] and refusing a
/// non-regular file before `open(2)`, or a FIFO hangs and `/dev/zero` exhausts memory.
///
/// # Errors
///
/// [`ManagedConfigPublishError::PayloadTooLarge`] (78) over the cap;
/// [`ManagedConfigPublishError::ReadFailed`] for any other refusal.
pub async fn read_candidate_payload(path: &Path) -> Result<Vec<u8>, ManagedConfigPublishError> {
    let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES;
    let read_failed = |source| ManagedConfigPublishError::ReadFailed {
        path: path.to_path_buf(),
        source,
    };
    match read_bounded_async(path, maximum).await {
        Ok(bytes) => Ok(bytes),
        Err(BoundedReadError::TooLarge { .. }) => {
            // The bounded read stopped one byte past the cap, so the real size comes from metadata.
            let actual = tokio::fs::metadata(path).await.map_err(read_failed)?.len();
            Err(ManagedConfigPublishError::PayloadTooLarge { actual, maximum })
        }
        Err(refused) => Err(read_failed(refused.into_io_error())),
    }
}

// ── Publish orchestration ─────────────────────────────────────────────────────

/// What the payload becomes; decides which header keys are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PayloadShape {
    /// Read by 0.6.x hosts, which know no document header key.
    LegacyPackage,
    /// A `config.v2` document.
    Document,
}

/// Header keys only a `config.v2` document may carry.
pub fn refuse_document_header_keys(text: &str) -> Result<(), ManagedConfigPublishError> {
    let table: toml::Table =
        text.parse()
            .map_err(|source: toml::de::Error| ManagedConfigPublishError::InvalidToml {
                source: ocx_config::error::ParseFailure::new(&source, text),
            })?;
    for key in ["extends", "requires", "facts"] {
        if table.contains_key(key) {
            return Err(ManagedConfigPublishError::LegacyPackageHeaderKey { key });
        }
    }
    if table
        .get("patches")
        .and_then(toml::Value::as_table)
        .is_some_and(|patches| patches.contains_key("sources"))
    {
        return Err(ManagedConfigPublishError::LegacyPackageHeaderKey { key: "patches.sources" });
    }
    refuse_bad_successors(&table)
}

/// Successors past the cap and sources no host can read, on either payload shape.
fn refuse_bad_successors(table: &toml::Table) -> Result<(), ManagedConfigPublishError> {
    let Some(entries) = table.get("successor").and_then(toml::Value::as_array) else {
        return Ok(());
    };
    if entries.len() > MAX_SUCCESSORS {
        return Err(ManagedConfigPublishError::TooManySuccessors {
            count: entries.len(),
            maximum: MAX_SUCCESSORS,
        });
    }
    for source in entries
        .iter()
        .filter_map(|entry| entry.get("source").and_then(toml::Value::as_str))
    {
        if OciIdentifier::parse_target(source, ocx_oci::DEFAULT_REGISTRY).is_err() {
            return Err(ManagedConfigPublishError::InvalidSuccessor {
                source_text: source.to_owned(),
            });
        }
    }
    Ok(())
}

/// A document that is not UTF-8 TOML is `config_document_invalid` (ADR § 9.7), not the legacy payload's 78 slug;
/// runs ahead of [`validate_managed_config_payload`], whose own refusal is the legacy classification.
pub fn refuse_document_syntax(bytes: &[u8]) -> Result<(), ManagedConfigPublishError> {
    match read_header(bytes, DocumentOrigin::Chain) {
        Err(source @ (ConfigDocumentError::NotUtf8 | ConfigDocumentError::Parse(_))) => {
            Err(ManagedConfigPublishError::Document {
                source: Box::new(source),
            })
        }
        _ => Ok(()),
    }
}

/// What the typed parse of a document drops silently: version 1 `[patches]` keys, successors past the cap.
pub fn refuse_document_defects(text: &str) -> Result<(), ManagedConfigPublishError> {
    let table: toml::Table =
        text.parse()
            .map_err(|source: toml::de::Error| ManagedConfigPublishError::InvalidToml {
                source: ocx_config::error::ParseFailure::new(&source, text),
            })?;
    if let Some(patches) = table.get("patches").and_then(toml::Value::as_table) {
        for key in ["registry", "path", "required"] {
            if patches.contains_key(key) {
                return Err(ManagedConfigPublishError::Document {
                    source: Box::new(ConfigDocumentError::LegacyPatchKey { key }),
                });
            }
        }
    }
    refuse_bad_successors(&table)?;
    parse_config_document(text.as_bytes(), DocumentOrigin::Chain).map_err(|source| {
        ManagedConfigPublishError::Document {
            source: Box::new(source),
        }
    })?;
    Ok(())
}

/// Reads, validates and inlines the payload at `config_path`; the bytes are what gets published.
///
/// Path-form `trusted_root` and `extra_ca_certs` are proved usable and inlined, since the fleet cannot read
/// the operator's files and would otherwise get a silently inert trust root.
async fn prepare_payload(config_path: &Path, shape: PayloadShape) -> Result<Vec<u8>, ManagedConfigPublishError> {
    let bytes = read_candidate_payload(config_path).await?;
    if shape == PayloadShape::Document {
        refuse_document_syntax(&bytes)?;
    }
    let text = validate_managed_config_payload(&bytes)?;
    match shape {
        PayloadShape::LegacyPackage => refuse_document_header_keys(text)?,
        PayloadShape::Document => refuse_document_defects(text)?,
    }
    let mut text = text.to_string();
    for (authority, declared) in declared_trusted_roots(&text) {
        let path = anchor_declared_path(
            &format!("sigstore.\"{authority}\".trusted_root"),
            &declared,
            config_path,
        )?;
        // Verification's own size cap, so a root publish accepts is never too large for a consumer.
        let json = read_bounded_async(&path, ocx_sign::verify::MAX_TRUSTED_ROOT_BYTES)
            .await
            .map_err(|refused| ManagedConfigPublishError::TrustedRootReadFailed {
                path: path.clone(),
                source: refused.into_io_error(),
            })?;
        // Verification's own loader, so a published root is one every consumer can build.
        ocx_sign::verify::TrustRoot::load_trusted_root_json(&json).map_err(|kind| {
            ManagedConfigPublishError::TrustedRootInvalid {
                path: path.clone(),
                detail: kind.to_string(),
            }
        })?;
        let json = std::str::from_utf8(&json).map_err(|utf8_error| ManagedConfigPublishError::TrustedRootInvalid {
            path: path.clone(),
            detail: utf8_error.to_string(),
        })?;
        text = inline_trusted_root(&text, &authority, json)?;
    }
    let text = match declared_extra_ca_certs(&text) {
        None => {
            // A bad root published here breaks every consumer command, `config update` included.
            if let Some(pem) = declared_extra_ca_certs_pem(&text) {
                validate_extra_ca_certs_pem(pem).await?;
            }
            text
        }
        Some(declared) => {
            let path = anchor_declared_path("extra_ca_certs", &declared, config_path)?;
            let pem = read_extra_ca_certs(&path).await?;
            let pem = std::str::from_utf8(&pem).map_err(|source| ManagedConfigPublishError::ExtraCaCertsNotUtf8 {
                origin: publish_origin(&path),
                source,
            })?;
            inline_extra_ca_certs(&text, pem)?
        }
    };
    let bytes = text.into_bytes();
    guard_inlined_payload_size(&bytes)?;
    Ok(bytes)
}

/// Publishes `config_path` as a legacy managed-config package under `identifier`; the
/// caller owns [`Publisher::ensure_auth`]. Header keys of a `config.v2` document are refused.
///
/// # Errors
///
/// See [`ManagedConfigPublishError`] variants.
pub async fn publish_managed_config(
    publisher: &Publisher,
    identifier: &OciIdentifier,
    config_path: &Path,
    options: ManagedConfigPublishOptions,
) -> Result<PushOutcome, ManagedConfigPublishError> {
    let bytes = prepare_payload(config_path, PayloadShape::LegacyPackage).await?;
    publish_legacy_bytes(publisher, identifier, bytes, options).await
}

/// Stages `bytes` as the package's `config.toml` and pushes it.
async fn publish_legacy_bytes(
    publisher: &Publisher,
    identifier: &OciIdentifier,
    bytes: Vec<u8>,
    options: ManagedConfigPublishOptions,
) -> Result<PushOutcome, ManagedConfigPublishError> {
    // The archive entry must be `config.toml` whatever the input file is called.
    let stage = tokio::task::spawn_blocking(tempfile::tempdir)
        .await
        .map_err(|join_error| ManagedConfigPublishError::StageFailed {
            source: std::io::Error::other(join_error.to_string()),
        })?
        .map_err(|source| ManagedConfigPublishError::StageFailed { source })?;
    let staged = stage.path().join("config.toml");
    tokio::fs::write(&staged, &bytes)
        .await
        .map_err(|source| ManagedConfigPublishError::StageFailed { source })?;

    let archive = stage.path().join("config.tar.gz");
    ocx_package::bundle::BundleBuilder::from_path(&staged)
        .create(&archive)
        .await
        .map_err(|source| ManagedConfigPublishError::BundleFailed {
            source: Box::new(source.into()),
        })?;

    let info = Info {
        metadata: Metadata::Bundle(bundle::Bundle {
            version: bundle::Version::V1,
            strip_components: None,
            env: Default::default(),
            dependencies: Default::default(),
            entrypoints: Default::default(),
            binaries: None,
            integrations: Default::default(),
        }),
        platform: options.platform,
    };
    let layers = [LayerRef::File {
        path: archive,
        layout: Default::default(),
        mount_from: None,
    }];

    let outcome = if options.cascade {
        let existing_tags = publisher.list_tags(identifier.clone()).await.map_err(|source| {
            ManagedConfigPublishError::ListTagsFailed {
                identifier: Box::new(identifier.clone()),
                source: Box::new(source.into()),
            }
        })?;
        let existing_versions = Publisher::parse_versions(&existing_tags);
        // Keep tags (`adr_index_indirection.md` Decision E), annotations and `--default`
        // have no `ocx config push` surface, so all three stay off.
        publisher
            .push_cascade(
                identifier,
                vec![info],
                &layers,
                existing_versions,
                None,
                false,
                false,
                &BTreeMap::new(),
                &ocx_package::publisher::PublishOptions::default(),
            )
            .await
            .map_err(|source| ManagedConfigPublishError::PushFailed {
                source: Box::new(source.into()),
            })?
    } else {
        publisher
            .push(
                identifier,
                vec![info],
                &layers,
                None,
                false,
                false,
                &BTreeMap::new(),
                &ocx_package::publisher::PublishOptions::default(),
            )
            .await
            .map_err(|source| ManagedConfigPublishError::PushFailed {
                source: Box::new(source.into()),
            })?
    };

    // Held past the push, or the archive is deleted before it is read.
    drop(stage);
    Ok(outcome)
}

/// Tags in this namespace belong to ocx itself (ADR § 7.1.3).
const RESERVED_TAG_PREFIX: &str = "__ocx.";

/// Pushes `request.file` as a config document or a legacy package, per `request.artifact`.
///
/// A document push validates, resolves the chain below it (fetching its bases), runs the kind guard, reports the
/// notices of ADR § 7.8.5 and only then uploads; every refusal comes before the first upload. The caller owns
/// authentication of `publisher`.
///
/// # Errors
///
/// See [`ManagedConfigPublishError`].
pub async fn push_config(
    manager: &PackageManager,
    publisher: &Publisher,
    request: &ConfigPushRequest<'_>,
) -> Result<ConfigPushOutcome, ManagedConfigPublishError> {
    match &request.artifact {
        ConfigPushArtifact::Document => push_document(manager, publisher.client(), request).await,
        ConfigPushArtifact::LegacyPackage { platform } => push_legacy(publisher, request, platform.clone()).await,
    }
}

fn publish_failed(source: impl Into<DocumentPublishError>) -> ManagedConfigPublishError {
    ManagedConfigPublishError::DocumentPublishFailed {
        source: Box::new(source.into()),
    }
}

/// What a tag holds, in the words of a kind-conflict refusal; a remote `artifactType` is never echoed.
fn describe(kind: &ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::Package => "package",
        ArtifactKind::Document(DocumentKind::Config) => "config.v2 document",
        ArtifactKind::Document(DocumentKind::Patch) => "patch.v2 document",
        ArtifactKind::LegacyPatchDescriptor => "legacy patch descriptor",
        ArtifactKind::Other(_) => "unrecognised artifact",
    }
}

/// Refuses when any of `tags` already holds an artifact `accepts` rejects; returns the first tag that exists.
///
/// # Errors
///
/// [`DocumentPublishError::TagKindConflict`] for a tag of the wrong kind, a classified client error for a read.
async fn guard_tags(
    client: &Client,
    identifier: &OciIdentifier,
    tags: &[String],
    requested: &'static str,
    accepts: impl Fn(&ArtifactKind) -> bool,
) -> Result<Option<OciIdentifier>, ManagedConfigPublishError> {
    let mut first_existing = None;
    for tag in tags {
        let at_tag = identifier.without_specifiers().clone_with_tag(tag);
        let held = client
            .fetch_manifest_raw_bytes_addressed(&at_tag, ReadAddressing::Canonical)
            .await
            .map_err(publish_failed)?;
        let Some((_, _, manifest)) = held else {
            continue;
        };
        let existing = artifact_kind(&manifest);
        if !accepts(&existing) {
            return Err(publish_failed(DocumentPublishError::TagKindConflict {
                tag: tag.clone(),
                existing: describe(&existing).to_string(),
                requested: requested.to_string(),
            }));
        }
        first_existing.get_or_insert(at_tag);
    }
    Ok(first_existing)
}

async fn push_legacy(
    publisher: &Publisher,
    request: &ConfigPushRequest<'_>,
    platform: Platform,
) -> Result<ConfigPushOutcome, ManagedConfigPublishError> {
    let bytes = prepare_payload(request.file, PayloadShape::LegacyPackage).await?;
    // Every tag the package cascade could write: its platform-aware blockers only ever remove tags.
    let primary = request.identifier.tag_or_latest();
    let tags = if request.cascade && !primary.starts_with(RESERVED_TAG_PREFIX) && Version::parse(primary).is_some() {
        plan_document_tags(publisher.client(), request.identifier, true, TagBlockers::None)
            .await
            .map_err(publish_failed)?
    } else {
        vec![primary.to_string()]
    };
    guard_tags(publisher.client(), request.identifier, &tags, "package", |kind| {
        matches!(kind, ArtifactKind::Package)
    })
    .await?;
    let outcome = publish_legacy_bytes(
        publisher,
        request.identifier,
        bytes,
        ManagedConfigPublishOptions {
            cascade: request.cascade,
            platform,
        },
    )
    .await?;
    let tags_written = std::iter::once(outcome.primary_tag.clone())
        .chain(outcome.cascade_tags.iter().cloned())
        .collect();
    Ok(ConfigPushOutcome {
        kind: ConfigPushKind::LegacyPackage(outcome),
        tags_written,
        notices: ConfigPushNotices::default(),
        signature: None,
    })
}

async fn push_document(
    manager: &PackageManager,
    client: &Client,
    request: &ConfigPushRequest<'_>,
) -> Result<ConfigPushOutcome, ManagedConfigPublishError> {
    let identifier = request.identifier;
    let bytes = prepare_payload(request.file, PayloadShape::Document).await?;
    let document =
        parse_config_document(&bytes, DocumentOrigin::Chain).map_err(|source| ManagedConfigPublishError::Document {
            source: Box::new(source),
        })?;

    let tags = plan_document_tags(client, identifier, request.cascade, TagBlockers::Listed)
        .await
        .map_err(publish_failed)?;
    let graph = resolve_push_graph(manager, identifier, &bytes, &document.header.extends, None).await?;
    let replaced = guard_tags(
        client,
        identifier,
        &tags,
        "config.v2 document (`--legacy-package` pushes a package)",
        |kind| matches!(kind, ArtifactKind::Document(DocumentKind::Config)),
    )
    .await?;

    let notices = ConfigPushNotices {
        superseded_bases: graph.superseded_bases(),
        requires_changed: requires_changed(client, replaced.as_ref(), &document.header).await?,
    };
    if request.deny_notices && notices.any() {
        return Err(publish_failed(DocumentPublishError::NoticeDenied {
            notice: notices.describe(),
        }));
    }

    // Push, sign, then tag: a sign failure leaves the manifest reachable by digest only, never under a tag.
    let pushed = push_document_untagged(client, identifier, DocumentKind::Config, &bytes)
        .await
        .map_err(publish_failed)?;
    let manifest_digest = pushed.manifest_digest.clone();

    let signature = match request.sign {
        None => None,
        Some(options) => {
            let subject = PinnedPackageRef::pin(
                &PackageRef::new_registry(identifier.repository(), identifier.registry()),
                manifest_digest.clone(),
            );
            let report = manager.sign_document(&subject, options).await.map_err(|source| {
                ManagedConfigPublishError::SignFailed {
                    source: Box::new(source),
                }
            })?;
            Some(report)
        }
    };
    let published = tag_document(client, identifier, &pushed, &tags)
        .await
        .map_err(publish_failed)?;
    Ok(ConfigPushOutcome {
        kind: ConfigPushKind::Document { manifest_digest },
        tags_written: published.tags_written,
        notices,
        signature,
    })
}

/// The `requires.ocx` text of the document `replaced` names against the pushed one's, when they differ.
async fn requires_changed(
    client: &Client,
    replaced: Option<&OciIdentifier>,
    pushed: &ocx_config::document::DocumentHeader,
) -> Result<Option<RequiresChanged>, ManagedConfigPublishError> {
    let Some(replaced) = replaced else {
        return Ok(None);
    };
    let limits = ocx_oci::client::DocumentLimits {
        max_manifest_bytes: ocx_oci::client::DocumentLimits::MAX_MANIFEST_BYTES,
        max_document_bytes: ocx_config::document::MAX_DOCUMENT_BYTES as u64,
        max_annotations: ocx_oci::client::DocumentLimits::MAX_ANNOTATIONS,
    };
    let Some(held) = client
        .fetch_document(replaced, DocumentKind::Config, ReadAddressing::Canonical, &limits)
        .await
        .map_err(publish_failed)?
    else {
        return Ok(None);
    };
    // A replaced document that no longer parses has no requirement to compare.
    let from = parse_config_document(&held.document_bytes, DocumentOrigin::Chain)
        .ok()
        .and_then(|document| document.header.requires.and_then(|requires| requires.ocx));
    let to = pushed.requires.as_ref().and_then(|requires| requires.ocx.clone());
    Ok((from != to).then_some(RequiresChanged { from, to }))
}

// ── Chain resolution at push ──────────────────────────────────────────────────

/// What the resolver reads while a push resolves the chain below a document that is not on the registry yet.
struct PushGraph {
    root_reference: String,
    root: GraphNode,
    documents: BTreeMap<String, crate::tasks::config_graph::FetchedDocument>,
    nodes: BTreeMap<Digest, GraphNode>,
    resolution: Option<ChainResolution>,
}

impl ChainLookup for PushGraph {
    fn digest_of(&self, reference: &str) -> Option<Digest> {
        if reference == self.root_reference {
            return Some(self.root.digest.clone());
        }
        if let Some((_, written)) = reference.split_once('@') {
            return Digest::try_from(written).ok();
        }
        self.documents
            .get(reference)
            .map(|document| document.manifest_digest.clone())
    }

    fn node(&self, digest: &Digest) -> Option<&GraphNode> {
        if *digest == self.root.digest {
            Some(&self.root)
        } else {
            self.nodes.get(digest)
        }
    }
}

impl PushGraph {
    fn absorb(&mut self, graph: FetchedGraph) -> Result<(), ManagedConfigPublishError> {
        for (reference, document) in graph.documents {
            if self.documents.contains_key(&reference) {
                continue;
            }
            let parsed = parse_config_document(&document.bytes, DocumentOrigin::Chain).map_err(|source| {
                ManagedConfigPublishError::Document {
                    source: Box::new(source),
                }
            })?;
            let location = OciIdentifier::parse_target(&reference, ocx_oci::DEFAULT_REGISTRY).map_err(|_| {
                chain_failed(Box::new(ChainRefusal::InvalidEntry {
                    document: self.root_reference.clone(),
                    entry: reference.clone(),
                }))
            })?;
            self.nodes.insert(
                document.manifest_digest.clone(),
                GraphNode {
                    repository: RepositoryKey::new(format!("{}/{}", location.registry(), location.repository())),
                    digest: document.manifest_digest.clone(),
                    extends: parsed.header.extends,
                    bytes: document.bytes.len() as u64,
                },
            );
            self.documents.insert(reference, document);
        }
        Ok(())
    }

    /// Each base of the resolved chain that names a successor, load order, first successor only.
    fn superseded_bases(&self) -> Vec<SupersededBase> {
        let Some(resolution) = &self.resolution else {
            return Vec::new();
        };
        resolution
            .layers
            .iter()
            .filter(|layer| layer.digest != self.root.digest)
            .filter_map(|layer| {
                let document = self.documents.values().find(|d| d.manifest_digest == layer.digest)?;
                let header = parse_config_document(&document.bytes, DocumentOrigin::Chain)
                    .ok()?
                    .header;
                Some(SupersededBase {
                    base: layer.reference.clone(),
                    successor: header.successors.into_iter().next()?,
                })
            })
            .collect()
    }
}

fn chain_failed(error: impl Into<crate::Error>) -> ManagedConfigPublishError {
    ManagedConfigPublishError::ChainFailed {
        source: Box::new(error.into()),
    }
}

/// Resolves the chain the pushed document would have, each base fetched at most once.
///
/// Each missing reference comes through [`PackageManager::fetch_graph`], so mirrors, the caps and the digest
/// checks are the refresh's own; the root, which is not on the registry yet, is the one node supplied here.
///
/// # Errors
///
/// [`ManagedConfigPublishError::ChainFailed`] for a conflict (both paths named), a cycle, a cap or a base that
/// cannot be fetched.
async fn resolve_push_graph(
    manager: &PackageManager,
    identifier: &OciIdentifier,
    bytes: &[u8],
    extends: &[String],
    root_label: Option<&str>,
) -> Result<PushGraph, ManagedConfigPublishError> {
    let root_reference = root_label.map(str::to_owned).unwrap_or_else(|| {
        format!(
            "{}/{}:{}",
            identifier.registry(),
            identifier.repository(),
            identifier.tag_or_latest()
        )
    });
    let mut graph = PushGraph {
        root: GraphNode {
            repository: RepositoryKey::new(format!("{}/{}", identifier.registry(), identifier.repository())),
            digest: ocx_oci::Algorithm::Sha256.hash(bytes),
            extends: extends.to_vec(),
            bytes: bytes.len() as u64,
        },
        root_reference,
        documents: BTreeMap::new(),
        nodes: BTreeMap::new(),
        resolution: None,
    };
    let caps = ChainCaps::default();
    loop {
        match ocx_config::chain::resolve_chain(&graph.root_reference, &graph, &caps) {
            ChainOutcome::Resolved(resolution) => {
                graph.resolution = Some(resolution);
                return Ok(graph);
            }
            ChainOutcome::Refused(refusal) => return Err(chain_failed(Box::new(refusal))),
            ChainOutcome::NeedFetch(references) => {
                let missing: BTreeSet<String> = references
                    .into_iter()
                    .filter(|reference| !graph.documents.contains_key(reference))
                    .collect();
                if missing.is_empty() {
                    // Everything reported is fetched yet the resolver still lacks a node: refuse, never spin.
                    return Err(chain_failed(Box::new(ChainRefusal::InvalidEntry {
                        document: graph.root_reference.clone(),
                        entry: "a reference that does not resolve".to_string(),
                    })));
                }
                for reference in missing {
                    let fetched = manager.fetch_graph(&reference, None).await.map_err(chain_failed)?;
                    graph.absorb(fetched)?;
                }
            }
        }
    }
}

/// The chain-resolution refusals `config push` makes, for a candidate that has no identifier yet.
///
/// # Errors
///
/// [`ManagedConfigPublishError::ChainFailed`], as a push.
pub async fn check_candidate_chain(
    manager: &PackageManager,
    bytes: &[u8],
    extends: &[String],
) -> Result<(), ManagedConfigPublishError> {
    let identifier = OciIdentifier::parse_target("candidate.invalid/config:candidate", ocx_oci::DEFAULT_REGISTRY)
        .expect("the placeholder identifier is well formed");
    // The candidate has no reference to show: a refusal names it as the draft.
    resolve_push_graph(manager, &identifier, bytes, extends, Some("your draft"))
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    // `catch_unwind` on the FIFO rows, which only exist where `mkfifo` does.
    #[cfg(unix)]
    use futures::FutureExt as _;

    #[test]
    fn validate_accepts_plain_config() {
        let toml = b"[registry]\ndefault = \"corp.example.com\"\n";
        validate_managed_config_payload(toml).expect("plain config must validate");
    }

    /// Fleet forward-compat: a payload published by a newer ocx may carry
    /// top-level sections this binary does not know — accepted, matching the
    /// loader's no-`deny_unknown_fields` posture on [`ocx_config::Config`].
    #[test]
    fn validate_accepts_unknown_top_level_sections() {
        let toml = b"[registry]\ndefault = \"corp.example.com\"\n[future_section]\nkey = \"value\"\n";
        validate_managed_config_payload(toml).expect("unknown top-level sections must be tolerated");
    }

    #[test]
    fn validate_rejects_managed_section() {
        let toml = b"[managed]\nsource = \"corp.example.com/ocx-config:user\"\n";
        let err = validate_managed_config_payload(toml).expect_err("[managed] must be rejected");
        assert!(matches!(err, ManagedConfigPublishError::ContainsManagedSection));
    }

    /// `ocx config push` and `ocx config test` both validate through here, so a leftover
    /// `[trust.sigstore]` never reaches a fleet in any TOML form.
    #[test]
    fn validate_rejects_the_retired_trust_sigstore_table_in_every_form() {
        for payload in [
            "[trust.sigstore]\nrekor_upload = false\n",
            "trust.sigstore.rekor_upload = false\n",
            "trust = { sigstore = { rekor_upload = false } }\n",
            "[[trust.sigstore]]\nrekor_upload = false\n",
        ] {
            let err = validate_managed_config_payload(payload.as_bytes()).expect_err(payload);
            assert!(
                matches!(err, ManagedConfigPublishError::TrustSigstoreRetired),
                "{payload}: {err:?}"
            );
            let message = err.to_string();
            assert!(
                message.contains("[sigstore.\"") && message.contains("sigstore = \""),
                "{message}"
            );
        }
    }

    #[test]
    fn validate_rejects_an_invalid_sigstore_authority_and_a_mismatched_fulcio_url() {
        let invalid = validate_managed_config_payload(b"[sigstore.\"https://fulcio.example\"]\n").expect_err("scheme");
        assert!(
            matches!(invalid, ManagedConfigPublishError::SigstoreAuthorityInvalid { .. }),
            "{invalid:?}"
        );
        let mismatch = validate_managed_config_payload(
            b"[sigstore.\"fulcio.a.example\"]\nfulcio_url = \"https://fulcio.b.example\"\n",
        )
        .expect_err("mismatch");
        assert!(
            matches!(mismatch, ManagedConfigPublishError::SigstoreTableKeyMismatch { .. }),
            "{mismatch:?}"
        );
        validate_managed_config_payload(
            b"[sigstore.\"fulcio.a.example\"]\nfulcio_url = \"https://fulcio.a.example\"\n",
        )
        .expect("a table naming its own authority publishes");
    }

    #[test]
    fn validate_rejects_two_keys_spelling_one_sigstore_authority_as_config_loading_does() {
        let duplicate =
            validate_managed_config_payload(b"[sigstore.\"localhost:5555\"]\n[sigstore.\"LOCALHOST:5555\"]\n")
                .expect_err("two spellings of one authority");
        assert!(
            matches!(duplicate, ManagedConfigPublishError::SigstoreAuthorityDuplicate { .. }),
            "{duplicate:?}"
        );
    }

    #[test]
    fn validate_rejects_invalid_toml() {
        let err = validate_managed_config_payload(b"not = [valid").expect_err("invalid TOML must be rejected");
        assert!(matches!(err, ManagedConfigPublishError::InvalidToml { .. }));
    }

    #[test]
    fn invalid_toml_error_never_quotes_the_source_line() {
        let err = validate_managed_config_payload(b"[registry]\nsecret = Bearer s3cr3t\n")
            .expect_err("a broken line must be rejected");
        for rendered in [format!("{err:#}"), format!("{err:?}")] {
            assert!(
                !rendered.contains("s3cr3t") && !rendered.contains("Bearer"),
                "{rendered}"
            );
        }
        let mut chain = err.to_string();
        let mut cause = std::error::Error::source(&err);
        while let Some(next) = cause {
            chain.push_str(&format!(": {next}"));
            cause = next.source();
        }
        assert!(chain.contains("line 2"), "{chain}");
    }

    #[test]
    fn validate_rejects_non_utf8_payload() {
        let err = validate_managed_config_payload(&[0xff, 0xfe, 0x00]).expect_err("non-UTF-8 must be rejected");
        assert!(matches!(err, ManagedConfigPublishError::InvalidToml { .. }));
    }

    #[test]
    fn validate_rejects_oversize_payload() {
        let oversize = "# padding\n".repeat(7_000); // ~70 KiB > 64 KiB cap
        assert!(oversize.len() as u64 > ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES);
        let err = validate_managed_config_payload(oversize.as_bytes()).expect_err("oversize must be rejected");
        assert!(matches!(err, ManagedConfigPublishError::PayloadTooLarge { .. }));
    }

    /// Boundary: a payload of EXACTLY `MAX_MANAGED_CONFIG_BYTES` validates —
    /// the size gate is `> maximum` (strict), so the ceiling itself is
    /// admitted. Its MAX+1 twin is `validate_rejects_oversize_payload` above.
    /// (Padded as a single TOML comment line so the whole file is valid TOML.)
    #[test]
    fn validate_accepts_payload_of_exactly_maximum_bytes() {
        let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES;
        let payload = format!("# {}", "x".repeat((maximum - 2) as usize));
        assert_eq!(payload.len() as u64, maximum, "the payload must be exactly at the cap");
        validate_managed_config_payload(payload.as_bytes()).expect("a payload exactly at the cap must validate");
    }

    #[test]
    fn validate_rejects_both_trust_root_spellings() {
        let toml = r#"
[sigstore."fulcio.sigstore.dev"]
trusted_root = "sigstore/trusted-root.json"
trusted_root_json = "{}"
"#;
        let error = validate_managed_config_payload(toml.as_bytes()).expect_err("XOR is enforced");
        assert!(
            matches!(error, ManagedConfigPublishError::AmbiguousTrustRoot { authority } if authority == "fulcio.sigstore.dev")
        );
    }

    #[test]
    fn validate_accepts_either_trust_root_spelling_alone() {
        for toml in [
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"sigstore/trusted-root.json\"\n",
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root_json = \"{}\"\n",
        ] {
            validate_managed_config_payload(toml.as_bytes()).expect("one spelling alone is fine");
        }
    }

    fn public() -> ocx_trust::SigstoreAuthority {
        ocx_trust::SigstoreAuthority::public()
    }

    #[test]
    fn declared_trusted_roots_finds_every_path_form_and_no_inline_one() {
        let declared = declared_trusted_roots(
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"sigstore/trusted-root.json\"\n\
             [sigstore.\"fulcio.corp.example:5555\"]\ntrusted_root = \"corp.json\"\n\
             [sigstore.\"fulcio.inline.example\"]\ntrusted_root_json = \"{}\"\n",
        );
        assert_eq!(declared.len(), 2, "{declared:?}");
        assert!(declared.contains(&(public(), PathBuf::from("sigstore/trusted-root.json"))));
        assert!(declared.contains(&(
            ocx_trust::SigstoreAuthority::parse("fulcio.corp.example:5555").unwrap(),
            PathBuf::from("corp.json")
        )));
        assert!(declared_trusted_roots("[registry]\ndefault = \"ghcr.io\"\n").is_empty());
    }

    #[test]
    fn inline_trusted_root_swaps_the_path_for_the_document() {
        let payload = "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"sigstore/trusted-root.json\"\nrekor_url = \"https://rekor.corp.example\"\n";
        let rewritten = inline_trusted_root(payload, &public(), "{\"mediaType\":\"x\"}").expect("rewrite");

        assert!(
            !rewritten.contains("trusted_root ="),
            "the operator path must not survive: {rewritten}"
        );
        assert!(
            rewritten.contains("trusted_root_json ="),
            "the document replaces it: {rewritten}"
        );
        assert!(
            rewritten.contains("rekor_url = \"https://rekor.corp.example\""),
            "every untouched key is preserved: {rewritten}"
        );

        // And what comes out still validates — the rewrite cannot mint the
        // very ambiguity `validate_managed_config_payload` refuses.
        let parsed = validate_managed_config_payload(rewritten.as_bytes()).expect("rewritten payload is publishable");
        let sigstore = toml::from_str::<ocx_config::Config>(parsed)
            .expect("parses")
            .sigstore
            .expect("sigstore")
            .get(&public())
            .cloned()
            .expect("public table");
        assert_eq!(sigstore.trusted_root, None);
        assert_eq!(sigstore.trusted_root_json.as_deref(), Some("{\"mediaType\":\"x\"}"));
    }

    /// Only the named instance's table is rewritten, found by authority even when its key is spelled unnormalised.
    #[test]
    fn inline_trusted_root_rewrites_only_the_named_table() {
        let payload = "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"a.json\"\n\
                       [sigstore.\"Fulcio.Corp.Example:5555\"]\ntrusted_root = \"b.json\"\n";
        let corp = ocx_trust::SigstoreAuthority::parse("fulcio.corp.example:5555").unwrap();
        let rewritten = inline_trusted_root(payload, &corp, "{\"b\":1}").expect("rewrite");
        let tables = toml::from_str::<ocx_config::Config>(&rewritten)
            .expect("parses")
            .sigstore
            .expect("tables");
        assert_eq!(
            tables.get(&corp).and_then(|t| t.trusted_root_json.clone()).as_deref(),
            Some("{\"b\":1}")
        );
        assert_eq!(tables.get(&corp).and_then(|t| t.trusted_root.clone()), None);
        let public_table = tables.get(&public()).expect("public table");
        assert_eq!(
            public_table.trusted_root,
            Some(PathBuf::from("a.json")),
            "the other table is untouched"
        );
        assert_eq!(public_table.trusted_root_json, None);
    }

    #[test]
    fn inline_trusted_root_preserves_operator_comments() {
        // The reason this goes through `toml_edit` rather than a serde
        // round-trip: an operator's `config.toml` is hand-authored, and a
        // publish step that silently ate their comments would be noticed once,
        // in the worst way.
        let payload = "# corporate trust root, rotated quarterly\n[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"root.json\"\n";
        let rewritten = inline_trusted_root(payload, &public(), "{}").expect("rewrite");
        assert!(
            rewritten.contains("# corporate trust root, rotated quarterly"),
            "the comment survives: {rewritten}"
        );
    }

    #[test]
    fn inline_trusted_root_leaves_a_payload_with_no_path_form_untouched() {
        for payload in [
            "[registry]\ndefault = \"ghcr.io\"\n",
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root_json = \"{}\"\n",
        ] {
            assert_eq!(
                inline_trusted_root(payload, &public(), "{}").expect("rewrite"),
                payload,
                "byte-identical when there is nothing to inline"
            );
        }
    }

    /// The public half of the golden cosign pair — the only thing a `key_pem`
    /// entry ever carries.
    const GOLDEN_PUBLIC_KEY_PEM: &str = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");

    /// The reference is quoted by the TOML serializer rather than by the format
    /// string: one caller builds it from a tempdir, and a Windows tempdir is
    /// `C:\Users\…` — where `\U` in a basic string is a unicode escape, so an
    /// interpolated `"{reference}"` makes the payload unparseable on exactly one
    /// platform.
    fn payload_with_key_reference(reference: &str) -> String {
        let reference = toml::Value::from(reference);
        format!("[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\nsigners = [{{ kind = \"key\", key = {reference} }}]\n")
    }

    /// A payload is adopted fleet-wide at once, so a policy that cannot compile
    /// fails closed on every consumer simultaneously — with the diagnostic
    /// landing on the wrong person. Compiling here moves it to the operator who
    /// wrote it. Every remaining key is inline by this point, so no file is read.
    #[test]
    fn validate_rejects_a_policy_that_does_not_compile() {
        let empty_signers = "[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\nsigners = []\n";
        let error = validate_managed_config_payload(empty_signers.as_bytes())
            .expect_err("an empty signers array accepts nobody and must be refused");
        assert!(
            matches!(
                error,
                ManagedConfigPublishError::InvalidTrustPolicy {
                    source: ocx_trust::TrustPolicyError::NoSigners { .. }
                }
            ),
            "got {error:?}"
        );

        let malformed_pem =
            "[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\nsigners = [{ kind = \"key\", key_pem = \"not a pem\" }]\n";
        let error = validate_managed_config_payload(malformed_pem.as_bytes())
            .expect_err("key material that no consumer can parse must be refused here");
        assert!(
            matches!(
                error,
                ManagedConfigPublishError::InvalidTrustPolicy {
                    source: ocx_trust::TrustPolicyError::KeyMalformed { .. }
                }
            ),
            "got {error:?}"
        );
    }

    /// The other direction: a payload whose policies *do* compile is accepted,
    /// or the refusal above would be indistinguishable from "managed payloads
    /// may carry no `[[trust.policy]]` at all".
    #[test]
    fn validate_accepts_a_policy_that_compiles() {
        let keyless = "[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\n\
                       signers = [{ kind = \"keyless\", identity = \"ci@acme.example\", oidc_issuer = \"https://iss.example\" }]\n";
        validate_managed_config_payload(keyless.as_bytes()).expect("a compilable policy is publishable");
    }

    /// **A managed payload takes `key_pem` only.** It is a `config.toml` shipped
    /// as a package to a fleet, so a path in one names the *operator's* disk and
    /// means nothing on any consumer's. The refusal removes an incoherent state
    /// rather than adding a guard — the same convention `trusted_root` /
    /// `trusted_root_json` already follows.
    #[test]
    fn validate_rejects_a_key_signer_declared_by_path() {
        // Both spellings of the path form: relative and absolute name the
        // operator's disk alike, and a scan that caught only one would ship the
        // other as a payload that resolves to nothing on every consumer.
        for reference in ["etc/acme-release.pub", "/srv/keys/acme.pub"] {
            let error = validate_managed_config_payload(payload_with_key_reference(reference).as_bytes())
                .err()
                .unwrap_or_else(|| panic!("`{reference}` names a path and must be refused"));
            assert!(
                matches!(error, ManagedConfigPublishError::ManagedConfigKeyByPath),
                "`{reference}` got {error:?}"
            );
        }

        // The removed `file:` spelling is refused too — one door later, and by
        // the grammar rather than by this rule. `names_a_path` reads it through
        // `KeyRef::parse`, which no longer yields a path for it, so the payload
        // falls through to the `compile()` pass. Both halves asserted: still
        // refused, and *not* as `ManagedConfigKeyByPath`, whose `key_pem`
        // remedy is not the fix for a value that is simply misspelled.
        let removed =
            validate_managed_config_payload(payload_with_key_reference("file:etc/acme-release.pub").as_bytes())
                .expect_err("the removed spelling is not publishable either");
        assert!(
            matches!(
                &removed,
                ManagedConfigPublishError::InvalidTrustPolicy {
                    source: ocx_trust::TrustPolicyError::KeyReferenceInvalid {
                        source: ocx_trust::key_ref::KeyRefError::FileColonPrefix { .. },
                        ..
                    }
                }
            ),
            "the grammar names it, not the path rule; got {removed:?}"
        );
    }

    /// A KMS reference is not a path, and the path refusal must not eat it.
    ///
    /// `awskms://alias/release` travels with the payload and means the same
    /// thing on every consumer's machine, so the `key_pem` remedy the path
    /// refusal names is advice no operator can follow for one — a KMS key has
    /// no PEM to inline. It is refused, but as the third door onto 85
    /// `unsupported_key_backend`: the same code `--key awskms://…` and a local
    /// `config.toml` signer already answer for the identical value.
    ///
    /// Both halves, because either alone passes on a validator that answers the
    /// same way for everything: the KMS form must not be `ManagedConfigKeyByPath`
    /// **and** the path form must still be.
    #[test]
    fn a_kms_reference_is_85_not_the_path_refusal() {
        let error = validate_managed_config_payload(payload_with_key_reference("awskms://alias/release").as_bytes())
            .expect_err("an unimplemented backend cannot be published either");
        assert!(
            !matches!(error, ManagedConfigPublishError::ManagedConfigKeyByPath),
            "a KMS reference names no path, and `key_pem` is not a remedy for it; got {error:?}"
        );

        let by_path = validate_managed_config_payload(payload_with_key_reference("etc/acme.pub").as_bytes())
            .expect_err("a path form is refused in a managed payload");
        assert!(
            matches!(by_path, ManagedConfigPublishError::ManagedConfigKeyByPath),
            "narrowing the refusal to paths must not stop it refusing paths; got {by_path:?}"
        );
    }

    /// The refusal names `key_pem` as the fix — an operator who reads only the
    /// error message has to know what to write instead.
    #[test]
    fn the_key_by_path_refusal_names_key_pem_as_the_fix() {
        let error = validate_managed_config_payload(payload_with_key_reference("etc/acme.pub").as_bytes())
            .expect_err("a path form is refused in a managed payload");
        assert!(
            matches!(error, ManagedConfigPublishError::ManagedConfigKeyByPath),
            "got {error:?}"
        );
        assert!(
            error.to_string().contains("key_pem"),
            "the refusal must name the fix; got: {error}"
        );
    }

    /// The inline form is what travels, so it must be accepted — otherwise the
    /// refusal above would leave a fleet with no way to pin a key at all.
    #[test]
    fn validate_accepts_a_key_signer_declared_inline() {
        let toml = format!(
            "[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\nsigners = [{{ kind = \"key\", key_pem = \"\"\"\n{}\"\"\" }}]\n",
            GOLDEN_PUBLIC_KEY_PEM
        );
        validate_managed_config_payload(toml.as_bytes()).expect("an inline key travels with the payload");
    }

    /// The refusal is scoped to key signers. A keyless policy names no file at
    /// all, so it must publish unchanged — a broader scan would break every
    /// payload that already ships one.
    #[test]
    fn validate_accepts_a_keyless_signer_in_a_managed_payload() {
        let toml = "[[trust.policy]]\nscope = \"ghcr.io/acme/*\"\n\
                    signers = [{ kind = \"keyless\", identity = \"ci@acme.example\", oidc_issuer = \"https://iss.example\" }]\n";
        validate_managed_config_payload(toml.as_bytes()).expect("a keyless signer names no operator path");
    }

    /// **The local tier is unrestricted**, and this is the half that proves the
    /// rule is about *publishing*, not about the value. The identical `key`
    /// string that the managed payload refuses compiles fine when it is read as
    /// an ordinary config on the author's own disk.
    #[test]
    fn the_same_key_reference_is_accepted_in_a_local_tier() {
        let directory = tempfile::tempdir().expect("tempdir");
        let key_path = directory.path().join("acme-release.pub");
        std::fs::write(&key_path, GOLDEN_PUBLIC_KEY_PEM).expect("write the key");
        let reference = key_path.display().to_string();

        validate_managed_config_payload(payload_with_key_reference(&reference).as_bytes())
            .expect_err("refused as a published payload");

        let local: ocx_config::Config =
            toml::from_str(&payload_with_key_reference(&reference)).expect("the same text is ordinary config");
        local.trust_policies()[0]
            .compile()
            .expect("a local tier resolves the very same reference");
    }

    // ── `extra_ca_certs` → `extra_ca_certs_pem` inlining ─────

    /// A real self-signed CA (the test stack's Fulcio root): the positive
    /// cases need material the certificate parser accepts, not a placeholder.
    const EXTRA_CA_CERTS_FIXTURE_PEM: &str = include_str!("../../../../test/sigstore/keys/fulcio-ca.crt.pem");

    /// The per-file cap every `extra_ca_certs` read goes through.
    const EXTRA_CA_CERTS_CAP_BYTES: usize = ocx_util::tls::MAX_EXTRA_CA_CERTS_BYTES;

    /// The identifier and publisher are inert: nearly every case below fails
    /// before the first registry write, so an empty in-memory stub transport
    /// is enough — and the one positive control that reaches the push
    /// completes against it, proving the validation passed rather than that
    /// a registry answered.
    fn stub_publisher() -> Publisher {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            StubTransportData::new(),
        ))))
    }

    /// Stages `payload` as the operator's config file in a fresh tempdir and
    /// publishes it; the tempdir is returned so the caller can plant the
    /// bundle the payload names next to it.
    async fn publish_from_tempdir(
        directory: &tempfile::TempDir,
        payload: &str,
    ) -> Result<PushOutcome, ManagedConfigPublishError> {
        let config_path = directory.path().join("corp-config.toml");
        std::fs::write(&config_path, payload).expect("write the payload");
        publish_path(&config_path).await
    }

    /// Publishes whatever `config_path` names — a FIFO, an oversize file —
    /// against the stub publisher, bounded at five seconds: the reads on
    /// this path used to be unbounded, and a red here is "it hung", which
    /// the timeout turns into a failure instead.
    async fn publish_path(config_path: &Path) -> Result<PushOutcome, ManagedConfigPublishError> {
        let identifier = OciIdentifier::parse_target("registry.test/acme/config:v1", ocx_oci::DEFAULT_REGISTRY)
            .expect("identifier parses");
        let publisher = stub_publisher();
        let publish = publish_managed_config(
            &publisher,
            &identifier,
            config_path,
            ManagedConfigPublishOptions {
                cascade: false,
                platform: Platform::Any,
            },
        );
        match tokio::time::timeout(std::time::Duration::from_secs(5), publish).await {
            Ok(outcome) => outcome,
            Err(_elapsed) => panic!("publish of {} hung instead of refusing", config_path.display()),
        }
    }

    /// The candidate itself is a FIFO: refused as 74 before the open, not a
    /// hang on `open(2)` waiting for a writer that never comes.
    ///
    /// Mutation: restore `tokio::fs::read` in `read_candidate_payload` — the
    /// timeout fires. The FIFO is released afterwards so the pool thread the
    /// mutation left in `open(2)` lets the runtime shut down, and the red is
    /// a panic rather than a hang.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_refuses_a_fifo_candidate_without_blocking() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fifo = directory.path().join("corp-config.fifo");
        ocx_test_support::fifo::mkfifo(&fifo);

        let outcome = std::panic::AssertUnwindSafe(publish_path(&fifo)).catch_unwind().await;
        ocx_test_support::fifo::release_blocked_reader(&fifo);
        let error = outcome
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            .expect_err("a FIFO is not a payload");
        assert!(
            matches!(&error, ManagedConfigPublishError::ReadFailed { path, source }
                if *path == fifo && source.kind() == std::io::ErrorKind::InvalidInput),
            "got {error:?}"
        );
        assert!(
            error.to_string().contains("corp-config.fifo"),
            "the refusal names the path: {error}"
        );
    }

    /// A candidate over the 64 KiB cap is 78 with the file's real length —
    /// from its metadata, not from a buffer the bounded read stopped filling
    /// one byte past the cap.
    ///
    /// What this row pins is the code and the reported length, **not** the
    /// boundedness of the read: an unbounded `tokio::fs::read` of this
    /// fixture returns the same 78 with the same length (the size check ran
    /// on the whole payload before the fold too), so restoring it leaves
    /// this row green. The read's boundedness is
    /// [`publish_refuses_a_fifo_candidate_without_blocking`]'s guard.
    ///
    /// Mutation: report `cap + 1` as `actual` — the length assertion reds.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_oversize_candidate_is_78() {
        let directory = tempfile::tempdir().expect("tempdir");
        let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES;
        let payload = "# padding\n".repeat(maximum as usize / 10 + 1);
        assert!(
            payload.len() as u64 > maximum + 1,
            "the fixture must exceed the cap by more than one byte"
        );
        let candidate = directory.path().join("huge-config.toml");
        std::fs::write(&candidate, &payload).expect("write the payload");

        let error = publish_path(&candidate)
            .await
            .expect_err("an oversize candidate is refused");
        assert!(
            matches!(&error, ManagedConfigPublishError::PayloadTooLarge { actual, maximum: reported }
                if *actual == payload.len() as u64 && *reported == maximum),
            "the refusal carries the file's own length; got {error:?}"
        );
    }

    /// A `trusted_root` file over the 1 MiB read ceiling is a read failure
    /// (74), the same door a FIFO or `/dev/zero` takes — never read whole and
    /// handed to the parser for a 78.
    ///
    /// Mutation: restore `tokio::fs::read` for the trusted root — the whole
    /// file is read and refused by the parser as `TrustedRootInvalid` (78).
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_trusted_root_over_the_read_ceiling_is_74() {
        let directory = tempfile::tempdir().expect("tempdir");
        let cap = ocx_sign::verify::MAX_TRUSTED_ROOT_BYTES as usize;
        std::fs::write(directory.path().join("root.json"), vec![b' '; cap + 1]).expect("write the root");

        let error = publish_from_tempdir(
            &directory,
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"root.json\"\n",
        )
        .await
        .expect_err("an over-cap trust root is refused");
        assert!(
            matches!(&error, ManagedConfigPublishError::TrustedRootReadFailed { source, .. }
                if source.kind() == std::io::ErrorKind::InvalidInput),
            "size is a read failure, not a parse failure; got {error:?}"
        );
    }

    /// A `trusted_root` naming a FIFO is refused promptly (74), not a hang.
    ///
    /// Mutation: restore `tokio::fs::read` for the trusted root — the
    /// timeout fires; the FIFO is released so the red is a panic, not a hang.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_trusted_root_fifo_is_refused_promptly() {
        let directory = tempfile::tempdir().expect("tempdir");
        let fifo = directory.path().join("root.fifo");
        ocx_test_support::fifo::mkfifo(&fifo);

        let publish = publish_from_tempdir(
            &directory,
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"root.fifo\"\n",
        );
        let outcome = std::panic::AssertUnwindSafe(publish).catch_unwind().await;
        ocx_test_support::fifo::release_blocked_reader(&fifo);
        let error = outcome
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            .expect_err("a FIFO is not a trust root");
        assert!(
            matches!(&error, ManagedConfigPublishError::TrustedRootReadFailed { path, source }
                if *path == fifo && source.kind() == std::io::ErrorKind::InvalidInput),
            "got {error:?}"
        );
    }

    /// A leading `~` of a path key the payload declares reads the home directory, as the loader does.
    #[test]
    fn a_declared_tilde_path_is_read_from_the_home_directory() {
        let env = ocx_env::overrides::lock();
        let home = tempfile::tempdir().expect("tempdir");
        env.hermetic(home.path());
        env.set(
            if cfg!(windows) {
                &ocx_env::USERPROFILE
            } else {
                &ocx_env::HOME
            },
            home.path().to_str().expect("utf-8"),
        );
        let config = Path::new("/etc/ocx/c.toml");
        for declared in ["~/ca.pem", "file://~/ca.pem"] {
            let resolved = anchor_declared_path("extra_ca_certs", Path::new(declared), config).expect("resolves");
            assert_eq!(resolved, home.path().join("ca.pem"), "{declared}");
        }
    }

    /// Runs `prepare_payload` for a config file in a directory that is not the home directory, with the home
    /// directory set to a second temporary directory. The override guard is a blocking lock, so the future is
    /// driven to completion inside the guard's scope on a private runtime.
    fn prepare_with_home(payload: &str, home: &Path) -> Result<Vec<u8>, ManagedConfigPublishError> {
        let env = ocx_env::overrides::lock();
        env.hermetic(home);
        env.set(
            if cfg!(windows) {
                &ocx_env::USERPROFILE
            } else {
                &ocx_env::HOME
            },
            home.to_str().expect("utf-8"),
        );
        let config_directory = tempfile::tempdir().expect("tempdir");
        let config_path = config_directory.path().join("corp-config.toml");
        std::fs::write(&config_path, payload).expect("write the payload");
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(prepare_payload(&config_path, PayloadShape::LegacyPackage))
    }

    /// `extra_ca_certs = "~/ca.pem"` is read from the home directory and published inlined, not joined onto
    /// the config file's directory.
    #[test]
    fn a_tilde_extra_ca_certs_is_inlined_from_the_home_directory() {
        let home = tempfile::tempdir().expect("tempdir");
        std::fs::write(home.path().join("ca.pem"), EXTRA_CA_CERTS_FIXTURE_PEM).expect("write the bundle");
        let published = prepare_with_home(&payload_naming_extra_ca_certs("~/ca.pem"), home.path()).expect("publishes");
        let published = String::from_utf8(published).expect("utf-8");
        assert!(published.contains("extra_ca_certs_pem"), "{published}");
        assert!(!published.contains("~/ca.pem"), "{published}");
    }

    /// `trusted_root = "~/root.json"` is read from the home directory: the refusal names the home path.
    #[test]
    fn a_tilde_trusted_root_is_read_from_the_home_directory() {
        let home = tempfile::tempdir().expect("tempdir");
        let root = home.path().join("root.json");
        std::fs::write(&root, "{}").expect("write the root");
        let error = prepare_with_home(
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"~/root.json\"\n",
            home.path(),
        )
        .expect_err("`{}` is not a trusted root");
        assert!(
            matches!(&error, ManagedConfigPublishError::TrustedRootInvalid { path, .. } if *path == root),
            "got {error:?}"
        );
    }

    /// An unresolvable `trusted_root` names the authority table it was declared in.
    #[test]
    fn an_unresolvable_trusted_root_names_its_authority() {
        let home = tempfile::tempdir().expect("tempdir");
        let error = prepare_with_home(
            "[sigstore.\"fulcio.sigstore.dev\"]\ntrusted_root = \"~bob/root.json\"\n",
            home.path(),
        )
        .expect_err("~user never expands");
        assert!(
            ocx_util::error::render_chain(&error).contains("fulcio.sigstore.dev"),
            "{error:?}"
        );
    }

    /// `~user` cannot expand: the push refuses with the config error, naming the key.
    #[test]
    fn a_declared_tilde_user_path_is_a_configuration_error() {
        let error = anchor_declared_path(
            "trusted_root",
            Path::new("~bob/root.json"),
            Path::new("/etc/ocx/c.toml"),
        )
        .expect_err("~user never expands");
        assert_eq!(ClassifyExitCode::classify(&error), Some(ExitCode::ConfigError));
        assert!(
            ocx_util::error::render_chain(&error).contains("trusted_root"),
            "{error:?}"
        );
    }

    /// `extra_ca_certs = "<name>"` relative to the payload's own directory.
    fn payload_naming_extra_ca_certs(name: &str) -> String {
        format!("extra_ca_certs = {}\n", toml::Value::from(name))
    }

    /// Both spellings in one payload is the same
    /// unpredictable-winner ambiguity as `trusted_root` / `trusted_root_json`,
    /// refused by the shared validator (78) so `ocx config test` refuses it too.
    #[test]
    fn validate_rejects_both_extra_ca_certs_keys() {
        let toml =
            format!("extra_ca_certs = \"corp-ca.pem\"\nextra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n");
        let error = validate_managed_config_payload(toml.as_bytes()).expect_err("XOR is enforced");
        assert!(
            matches!(error, ManagedConfigPublishError::AmbiguousExtraCaCerts),
            "got {error:?}"
        );
    }

    /// The premise for the refusal above: either spelling alone validates.
    #[test]
    fn validate_accepts_either_extra_ca_certs_key_alone() {
        for toml in [
            "extra_ca_certs = \"corp-ca.pem\"\n".to_string(),
            format!("extra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n"),
        ] {
            validate_managed_config_payload(toml.as_bytes()).expect("one spelling alone is fine");
        }
    }

    /// The read is skipped for the overwhelmingly common payload that
    /// names no bundle — only the path form declares a file to read.
    #[test]
    fn declared_extra_ca_certs_finds_the_path_form_only() {
        assert_eq!(
            declared_extra_ca_certs("extra_ca_certs = \"certs/corp-ca.pem\"\n"),
            Some(PathBuf::from("certs/corp-ca.pem"))
        );
        assert_eq!(
            declared_extra_ca_certs(&format!("extra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n")),
            None,
            "an already-inline payload needs no read"
        );
        assert_eq!(declared_extra_ca_certs("[registry]\ndefault = \"ghcr.io\"\n"), None);
    }

    /// The path is replaced by the bundle it named, as
    /// `extra_ca_certs_pem` at the document root — asserted through the
    /// parser, so a rewrite that lands the key under some table instead of
    /// at the root reads back as `None` here. Every untouched key survives,
    /// and the result validates: the rewrite cannot mint the ambiguity the
    /// validator refuses.
    #[test]
    fn inline_extra_ca_certs_swaps_the_path_for_the_pem_at_the_document_root() {
        let payload = "extra_ca_certs = \"corp-ca.pem\"\n\n[registry]\ndefault = \"corp.example\"\n";
        let rewritten = inline_extra_ca_certs(payload, EXTRA_CA_CERTS_FIXTURE_PEM).expect("rewrite");

        let parsed = validate_managed_config_payload(rewritten.as_bytes()).expect("rewritten payload is publishable");
        let config: ocx_config::Config = toml::from_str(parsed).expect("parses");
        assert_eq!(
            config.extra_ca_certs, None,
            "the operator path must not survive: {rewritten}"
        );
        assert_eq!(
            config.extra_ca_certs_pem.as_deref(),
            Some(EXTRA_CA_CERTS_FIXTURE_PEM),
            "the bundle replaces it, byte-for-byte: {rewritten}"
        );
        assert_eq!(
            config.registry.as_ref().and_then(|r| r.default.as_deref()),
            Some("corp.example"),
            "every untouched key is preserved: {rewritten}"
        );
    }

    /// Nothing to inline, nothing rewritten — byte-identical.
    #[test]
    fn inline_extra_ca_certs_leaves_a_payload_with_no_path_form_untouched() {
        for payload in [
            "[registry]\ndefault = \"ghcr.io\"\n".to_string(),
            format!("extra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n"),
        ] {
            assert_eq!(
                inline_extra_ca_certs(&payload, EXTRA_CA_CERTS_FIXTURE_PEM).expect("rewrite"),
                payload,
                "byte-identical when there is nothing to inline"
            );
        }
    }

    /// A payload naming a bundle that does not exist exits 79 and the
    /// error names the resolved path — the operator wrote the wrong name, and
    /// the message has to say which file was looked for.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_missing_path_is_79() {
        let directory = tempfile::tempdir().expect("tempdir");
        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs("absent-ca.pem"))
            .await
            .expect_err("a missing bundle cannot be inlined");
        let expected = directory.path().join("absent-ca.pem");
        assert!(
            matches!(
                &error,
                ManagedConfigPublishError::ExtraCaCertsReadFailed {
                    origin: ExtraRootsSource::ConfigPath { path, tier: None },
                    ..
                } if *path == expected
            ),
            "the refusal names the resolved path; got {error:?}"
        );
        assert!(
            error
                .to_string()
                .contains(&format!("extra_ca_certs={}", expected.display())),
            "the message names the key and the path: {error}"
        );
    }

    /// Redaction at the publish door: a PEM body pasted under
    /// `extra_ca_certs` in the source config is a "path" over 256 bytes with
    /// newlines. The runtime door redacts it; `ocx config push` must too —
    /// the whole `{:#}` chain, since that is what the CLI prints.
    ///
    /// Mutation: render `path.display()` in `ExtraCaCertsReadFailed` again —
    /// the chain carries `-----BEGIN` and this reds.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_pathological_path_is_redacted_through_the_chain() {
        let directory = tempfile::tempdir().expect("tempdir");
        let body_probe = EXTRA_CA_CERTS_FIXTURE_PEM
            .lines()
            .find(|line| !line.starts_with("-----"))
            .expect("a PEM block has a body line")
            .to_owned();
        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs(EXTRA_CA_CERTS_FIXTURE_PEM))
            .await
            .expect_err("PEM text is not a readable path");

        let chain = ocx_util::error::render_chain(&error);
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsReadFailed { .. }),
            "got {error:?}"
        );
        assert!(!chain.contains("-----BEGIN"), "the chain echoes PEM: {chain}");
        assert!(!chain.contains(&body_probe), "the chain echoes a body: {chain}");
        assert!(
            chain.contains("bytes, not a readable path"),
            "the origin is redacted: {chain}"
        );
    }

    /// An unreadable bundle is 77, not a generic I/O failure — the fix
    /// is a chmod, not a different path. Observed-condition skip: under root
    /// the mode bits do not bite, so the test reads the file itself first.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_permission_denied_is_77() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().expect("tempdir");
        let bundle = directory.path().join("locked-ca.pem");
        std::fs::write(&bundle, EXTRA_CA_CERTS_FIXTURE_PEM).expect("write the bundle");
        std::fs::set_permissions(&bundle, std::fs::Permissions::from_mode(0o000)).expect("chmod 000");
        if std::fs::read(&bundle).is_ok() {
            eprintln!("skipped: this process bypasses mode bits (root), so PermissionDenied is unreachable");
            return;
        }

        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs("locked-ca.pem"))
            .await
            .expect_err("an unreadable bundle cannot be inlined");
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsReadFailed { .. }),
            "got {error:?}"
        );
    }

    /// The read goes through `read_bounded`, which refuses a non-regular
    /// file before reading a byte — `/dev/zero` would otherwise be an infinite
    /// bundle (the repo's own CWE-400 fix for `--key file:/dev/zero`). 74.
    #[cfg(target_os = "linux")]
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_non_regular_file_is_74() {
        let directory = tempfile::tempdir().expect("tempdir");
        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs("/dev/zero"))
            .await
            .expect_err("a character device is not a bundle");
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsReadFailed { .. }),
            "got {error:?}"
        );
    }

    /// A bundle over the 32 KiB cap is `read_bounded`'s `TooLarge`
    /// and surfaces as 74 (parity with a table's `trusted_root`), never
    /// as content error 65 — the file is well-formed PEM throughout, so the
    /// code can only come from the size gate.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_over_cap_file_is_74() {
        let directory = tempfile::tempdir().expect("tempdir");
        let copies = EXTRA_CA_CERTS_CAP_BYTES / EXTRA_CA_CERTS_FIXTURE_PEM.len() + 1;
        let bundle = EXTRA_CA_CERTS_FIXTURE_PEM.repeat(copies);
        assert!(
            bundle.len() > EXTRA_CA_CERTS_CAP_BYTES,
            "the fixture must exceed the cap"
        );
        std::fs::write(directory.path().join("huge-ca.pem"), &bundle).expect("write the bundle");

        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs("huge-ca.pem"))
            .await
            .expect_err("an over-cap bundle cannot be inlined");
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsReadFailed { .. }),
            "size is a read failure, not a content failure; got {error:?}"
        );
    }

    /// A file whose PEM block is not a `CERTIFICATE` —
    /// a public key here, the pasted-private-key case in the wild — is refused
    /// as data (65), never silently skipped the way `reqwest`'s bundle parser
    /// would. Garbage that is no PEM at all takes the same door.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_content_that_is_not_a_certificate_is_65() {
        for (name, content) in [("key.pem", GOLDEN_PUBLIC_KEY_PEM), ("garbage.pem", "not a pem\n")] {
            let directory = tempfile::tempdir().expect("tempdir");
            std::fs::write(directory.path().join(name), content).expect("write the file");

            let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs(name))
                .await
                .err()
                .unwrap_or_else(|| panic!("`{name}` is not a CA bundle and must be refused"));
            assert!(
                matches!(error, ManagedConfigPublishError::ExtraCaCertsInvalid { .. }),
                "`{name}` got {error:?}"
            );
            // Named once, by the inner verdict's origin — the wrapper adds no
            // second copy of it.
            let chain = ocx_util::error::render_chain(&error);
            let path = directory.path().join(name).display().to_string();
            assert_eq!(
                chain.matches(&path).count(),
                1,
                "`{name}`: the path is named once: {chain}"
            );
        }
    }

    /// A bundle the certificate parser accepts (the `pem` crate skips
    /// leading label text as bytes) but that is not UTF-8 cannot be inlined
    /// into a TOML string unchanged — refused as data (65), never expanded
    /// lossily.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_non_utf8_bundle_is_65() {
        let directory = tempfile::tempdir().expect("tempdir");
        let bundle = [b"subject=caf\xe9\n".as_slice(), EXTRA_CA_CERTS_FIXTURE_PEM.as_bytes()].concat();
        std::fs::write(directory.path().join("latin1-ca.pem"), &bundle).expect("write the bundle");

        let error = publish_from_tempdir(&directory, &payload_naming_extra_ca_certs("latin1-ca.pem"))
            .await
            .expect_err("a non-UTF-8 bundle cannot be inlined");
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsNotUtf8 { .. }),
            "got {error:?}"
        );
        assert!(
            error
                .to_string()
                .contains("strip the non-UTF-8 label lines outside the -----BEGIN/-----END blocks"),
            "the refusal names the remedy: {error}"
        );
    }

    /// Inline form: an `extra_ca_certs_pem` authored directly in the
    /// payload is proved usable at push — garbage is refused as config (78,
    /// the loader's verdict on the same text) and nothing is pushed — while
    /// a valid one passes through to the push itself. The validator stays
    /// pure (`ocx config test` catches only the ambiguity), so the proof
    /// lives on the publish path.
    ///
    /// Mutation: drop the `validate_extra_ca_certs_pem` call — the garbage
    /// payload reaches the stub publisher and this reds on the variant.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_pem_authored_inline_is_validated_at_push() {
        let directory = tempfile::tempdir().expect("tempdir");

        let error = publish_from_tempdir(&directory, "extra_ca_certs_pem = \"not a pem\"\n")
            .await
            .expect_err("garbage inline text is refused before the push");
        assert!(
            matches!(error, ManagedConfigPublishError::ExtraCaCertsPemInvalid { .. }),
            "got {error:?}"
        );
        // The key is named once, by the inner verdict's origin.
        let chain = ocx_util::error::render_chain(&error);
        assert_eq!(
            chain.matches("extra_ca_certs_pem").count(),
            1,
            "the key is named once: {chain}"
        );

        // Positive control: a usable bundle passes validation and publishes.
        let valid = format!("extra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n");
        publish_from_tempdir(&directory, &valid)
            .await
            .expect("a usable inline bundle publishes");
    }

    /// The ambiguity is refused by the validator BEFORE any file is
    /// read — the path named here does not exist, so a publish that read
    /// first would answer 79 instead of 78.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_refuses_both_extra_ca_certs_keys_before_reading_anything() {
        let directory = tempfile::tempdir().expect("tempdir");
        let payload =
            format!("extra_ca_certs = \"absent-ca.pem\"\nextra_ca_certs_pem = '''\n{EXTRA_CA_CERTS_FIXTURE_PEM}'''\n");
        let error = publish_from_tempdir(&directory, &payload)
            .await
            .expect_err("both spellings are refused");
        assert!(
            matches!(error, ManagedConfigPublishError::AmbiguousExtraCaCerts),
            "got {error:?}"
        );
    }

    /// The size gate runs again AFTER inlining. The payload and the
    /// bundle each sit under their own cap, so only their sum can trip it —
    /// a publish that checked size once, before the rewrite, would ship a
    /// payload no consumer can fetch.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_extra_ca_certs_inlined_payload_over_cap_is_refused() {
        let directory = tempfile::tempdir().expect("tempdir");
        let maximum = ocx_config::managed_config::MAX_MANAGED_CONFIG_BYTES as usize;

        // ~27 KiB of well-formed certificates: under the 32 KiB bundle cap.
        let bundle = EXTRA_CA_CERTS_FIXTURE_PEM.repeat(40);
        assert!(
            bundle.len() < EXTRA_CA_CERTS_CAP_BYTES,
            "the bundle alone must pass the read cap"
        );
        std::fs::write(directory.path().join("bundle.pem"), &bundle).expect("write the bundle");

        // Padded to sit under the payload cap on its own, over it once inlined.
        let padding_bytes = maximum - bundle.len() / 2;
        let payload = format!(
            "{}# {}\n",
            payload_naming_extra_ca_certs("bundle.pem"),
            "x".repeat(padding_bytes - 3)
        );
        assert!(
            payload.len() <= maximum,
            "the payload alone must pass the pre-inline cap"
        );
        assert!(
            payload.len() + bundle.len() > maximum,
            "payload plus bundle must exceed the cap, or the re-check is untested"
        );

        let error = publish_from_tempdir(&directory, &payload)
            .await
            .expect_err("the inlined payload exceeds the cap");
        assert!(
            matches!(error, ManagedConfigPublishError::PayloadTooLarge { .. }),
            "got {error:?}"
        );
    }

    // ── `push_config` ─────────────────────────────────────────────────────────

    use ocx_exit::{ClassifyErrorKind, ClassifyExitCode, ExitCode};
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use ocx_oci::media_type::{MEDIA_TYPE_OCI_IMAGE_MANIFEST, MEDIA_TYPE_PACKAGE_V1};
    use ocx_oci::{Algorithm, ImageManifest, Manifest};
    use ocx_store::file_structure::FileStructure;

    struct Fixture {
        _home: tempfile::TempDir,
        data: StubTransportData,
        manager: PackageManager,
        publisher: Publisher,
    }

    fn stub_client(data: &StubTransportData) -> Client {
        Client::with_transport(Box::new(StubTransport::new(data.clone())))
    }

    fn fixture() -> Fixture {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let home = tempfile::tempdir().expect("tempdir");
        let fs = FileStructure::with_root(home.path().to_path_buf());
        let local = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = ocx_index::Index::from_chained(local, vec![], ocx_index::ChainMode::Offline);
        let manager =
            PackageManager::new(fs, index, None, "registry.test").with_managed_config_client(Some(stub_client(&data)));
        Fixture {
            _home: home,
            publisher: Publisher::new(stub_client(&data)),
            data,
            manager,
        }
    }

    fn id(reference: &str) -> OciIdentifier {
        OciIdentifier::parse_target(reference, ocx_oci::DEFAULT_REGISTRY).expect("identifier parses")
    }

    fn key(reference: &str) -> String {
        id(reference).canonical_reference().to_string()
    }

    fn descriptor(media_type: &str, bytes: &[u8]) -> ocx_oci::Descriptor {
        ocx_oci::Descriptor {
            media_type: media_type.to_string(),
            digest: Algorithm::Sha256.hash(bytes).to_string(),
            size: bytes.len() as i64,
            urls: None,
            artifact_type: None,
            annotations: None,
        }
    }

    /// Seeds a manifest of `artifact_type` at `reference`, its config blob `config` of `config_type`.
    fn seed_manifest(data: &StubTransportData, reference: &str, artifact_type: &str, config_type: &str, config: &str) {
        let manifest = ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(artifact_type.to_string()),
            config: descriptor(config_type, config.as_bytes()),
            layers: vec![],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&Manifest::Image(manifest)).expect("manifest serializes");
        let digest = Algorithm::Sha256.hash(&bytes);
        let mut inner = data.write();
        inner.manifests.insert(key(reference), (bytes, digest.to_string()));
        inner.blobs.insert(
            Algorithm::Sha256.hash(config.as_bytes()).to_string(),
            config.as_bytes().to_vec(),
        );
    }

    fn seed_document(data: &StubTransportData, reference: &str, toml: &str) {
        seed_manifest(
            data,
            reference,
            DocumentKind::Config.artifact_type(),
            DocumentKind::Config.document_media_type(),
            toml,
        );
    }

    fn write_config(dir: &tempfile::TempDir, toml: &str) -> PathBuf {
        let path = dir.path().join("config.toml");
        std::fs::write(&path, toml).expect("write the config");
        path
    }

    struct Push {
        reference: &'static str,
        cascade: bool,
        deny_notices: bool,
        artifact: ConfigPushArtifact,
    }

    fn push(reference: &'static str) -> Push {
        Push {
            reference,
            cascade: false,
            deny_notices: false,
            artifact: ConfigPushArtifact::Document,
        }
    }

    async fn run(fx: &Fixture, toml: &str, push: Push) -> Result<ConfigPushOutcome, ManagedConfigPublishError> {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = write_config(&dir, toml);
        let identifier = id(push.reference);
        let request = ConfigPushRequest {
            identifier: &identifier,
            file: &file,
            cascade: push.cascade,
            deny_notices: push.deny_notices,
            artifact: push.artifact,
            sign: None,
        };
        push_config(&fx.manager, &fx.publisher, &request).await
    }

    fn exit_of(error: &ManagedConfigPublishError) -> ExitCode {
        error.classify().expect("the refusal classifies")
    }

    fn detail_of(error: &ManagedConfigPublishError) -> &'static str {
        let ocx_exit::Detail::Fixed(entry) = error.kind_detail() else {
            panic!("the refusal names its slug directly: {error:?}");
        };
        entry.slug
    }

    const PLAIN: &str = "[registry]\ndefault = \"corp.example.com\"\n";

    #[tokio::test]
    async fn config_push_default_is_config_v2() {
        let fx = fixture();
        let outcome = run(
            &fx,
            PLAIN,
            Push {
                cascade: true,
                ..push("registry.test/acme/config:1.2.3")
            },
        )
        .await
        .expect("a document push succeeds");
        assert!(matches!(outcome.kind, ConfigPushKind::Document { .. }));
        assert_eq!(outcome.tags_written, ["1.2.3", "1.2", "1", "latest"]);
        let (bytes, _) = fx
            .data
            .read()
            .manifests
            .get(&key("registry.test/acme/config:1.2.3"))
            .cloned()
            .expect("the primary tag holds the manifest");
        let manifest: Manifest = serde_json::from_slice(&bytes).expect("manifest parses");
        assert_eq!(artifact_kind(&manifest), ArtifactKind::Document(DocumentKind::Config));
    }

    #[tokio::test]
    async fn config_push_kind_guard_both_directions() {
        // A document push onto a tag that holds a package.
        let fx = fixture();
        seed_manifest(
            &fx.data,
            "registry.test/acme/config:1",
            MEDIA_TYPE_PACKAGE_V1,
            ocx_oci::media_type::MEDIA_TYPE_PACKAGE_METADATA_V1,
            "{}",
        );
        let error = run(&fx, PLAIN, push("registry.test/acme/config:1"))
            .await
            .map(|_| ())
            .expect_err("a package tag is refused");
        assert_eq!(exit_of(&error), ExitCode::PolicyBlocked, "{error:?}");
        assert_eq!(detail_of(&error), "document_push_tag_kind_conflict");

        // A legacy push onto a tag that holds a config document.
        let fx = fixture();
        seed_document(&fx.data, "registry.test/acme/config:1", PLAIN);
        let error = run(
            &fx,
            PLAIN,
            Push {
                artifact: ConfigPushArtifact::LegacyPackage {
                    platform: Platform::Any,
                },
                ..push("registry.test/acme/config:1")
            },
        )
        .await
        .map(|_| ())
        .expect_err("a document tag is refused");
        assert_eq!(exit_of(&error), ExitCode::PolicyBlocked, "{error:?}");
        assert_eq!(detail_of(&error), "document_push_tag_kind_conflict");

        // Same kind on the tag is the ordinary re-push.
        let fx = fixture();
        seed_document(&fx.data, "registry.test/acme/config:1", PLAIN);
        run(&fx, PLAIN, push("registry.test/acme/config:1"))
            .await
            .expect("a config document tag takes a document");
    }

    fn legacy() -> Push {
        Push {
            artifact: ConfigPushArtifact::LegacyPackage {
                platform: Platform::Any,
            },
            ..push("registry.test/acme/config:v1")
        }
    }

    #[tokio::test]
    async fn legacy_package_refuses_extends_and_requires() {
        for (payload, key) in [
            ("extends = [\"registry.test/acme/base:1\"]\n", "extends"),
            ("[requires]\nocx = \">=0.7\"\n", "requires"),
            ("[facts]\nteam = \"a\"\n", "facts"),
            (
                "[patches]\nsources = [\"registry.test/acme/rules:1\"]\n",
                "patches.sources",
            ),
        ] {
            let fx = fixture();
            let error = run(&fx, payload, legacy()).await.map(|_| ()).expect_err(payload);
            assert!(
                matches!(&error, ManagedConfigPublishError::LegacyPackageHeaderKey { key: found } if *found == key),
                "{payload}: {error:?}"
            );
            assert_eq!(exit_of(&error), ExitCode::DataError);
            assert_eq!(detail_of(&error), "config_document_invalid");
        }
        // `[[successor]]` stays legal on the legacy line.
        let fx = fixture();
        run(&fx, "[[successor]]\nsource = \"registry.test/acme/next:1\"\n", legacy())
            .await
            .expect("a successor travels in the legacy package");
    }

    #[tokio::test]
    async fn legacy_package_refuses_nine_successors_and_an_unreadable_source() {
        let nine: String = (0..9)
            .map(|n| format!("[[successor]]\nsource = \"registry.test/acme/next{n}:1\"\n"))
            .collect();
        let fx = fixture();
        let error = run(&fx, &nine, legacy())
            .await
            .map(|_| ())
            .expect_err("nine successors");
        assert!(
            matches!(
                error,
                ManagedConfigPublishError::TooManySuccessors { count: 9, maximum: 8 }
            ),
            "{error:?}"
        );
        let fx = fixture();
        let error = run(&fx, "[[successor]]\nsource = \"a b:1\"\n", legacy())
            .await
            .map(|_| ())
            .expect_err("unreadable source");
        assert!(
            matches!(error, ManagedConfigPublishError::InvalidSuccessor { .. }),
            "{error:?}"
        );
        assert_eq!(exit_of(&error), ExitCode::DataError);
    }

    #[tokio::test]
    async fn legacy_package_validates_signer_kind() {
        let payload = "[[trust.policy]]\nscope = \"registry.test/acme/next\"\nsigners = [{ identity = \"a@b\", oidc_issuer = \"https://issuer.example\" }]\n";
        let fx = fixture();
        let error = run(&fx, payload, legacy())
            .await
            .map(|_| ())
            .expect_err("no signer kind");
        assert_eq!(exit_of(&error), ExitCode::ConfigError, "{error:?}");
    }

    #[tokio::test]
    async fn config_v2_push_refuses_v1_patches_keys() {
        for key in ["registry", "path", "required"] {
            let fx = fixture();
            let payload = match key {
                "required" => "[patches]\nrequired = true\n".to_string(),
                other => format!("[patches]\n{other} = \"x\"\n"),
            };
            let error = run(&fx, &payload, push("registry.test/acme/config:1"))
                .await
                .map(|_| ())
                .expect_err(&payload);
            assert!(
                matches!(&error, ManagedConfigPublishError::Document { source }
                    if matches!(**source, ConfigDocumentError::LegacyPatchKey { key: found } if found == key)),
                "{payload}: {error:?}"
            );
            assert_eq!(exit_of(&error), ExitCode::DataError);
            assert_eq!(detail_of(&error), "config_document_invalid");
        }
    }

    #[tokio::test]
    async fn push_refuses_more_than_eight_successors() {
        let successors = |count: usize| {
            (0..count)
                .map(|n| format!("[[successor]]\nsource = \"registry.test/acme/next{n}:1\"\n"))
                .collect::<String>()
        };
        let fx = fixture();
        let error = run(&fx, &successors(9), push("registry.test/acme/config:1"))
            .await
            .map(|_| ())
            .expect_err("nine successors");
        assert!(
            matches!(
                error,
                ManagedConfigPublishError::TooManySuccessors { count: 9, maximum: 8 }
            ),
            "{error:?}"
        );
        assert_eq!(exit_of(&error), ExitCode::DataError);
        let fx = fixture();
        run(&fx, &successors(8), push("registry.test/acme/config:1"))
            .await
            .expect("eight successors publish");
    }

    #[tokio::test]
    async fn push_reports_superseded_bases_and_changed_requires() {
        let fx = fixture();
        seed_document(
            &fx.data,
            "registry.test/acme/base:1",
            "[[successor]]\nsource = \"registry.test/acme/base-next:1\"\n",
        );
        seed_document(&fx.data, "registry.test/acme/config:1", "[requires]\nocx = \">=0.6\"\n");
        let payload = "extends = [\"registry.test/acme/base:1\"]\n[requires]\nocx = \">=0.7\"\n";
        let outcome = run(&fx, payload, push("registry.test/acme/config:1"))
            .await
            .expect("notices exit 0");
        assert_eq!(
            outcome.notices.superseded_bases,
            [SupersededBase {
                base: "registry.test/acme/base:1".into(),
                successor: "registry.test/acme/base-next:1".into(),
            }]
        );
        assert_eq!(
            outcome.notices.requires_changed,
            Some(RequiresChanged {
                from: Some(">=0.6".into()),
                to: Some(">=0.7".into()),
            })
        );
        // An unchanged requirement and a clean base are no notice.
        let fx = fixture();
        seed_document(&fx.data, "registry.test/acme/base:1", "");
        seed_document(&fx.data, "registry.test/acme/config:1", "[requires]\nocx = \">=0.7\"\n");
        let outcome = run(&fx, payload, push("registry.test/acme/config:1"))
            .await
            .expect("push");
        assert_eq!(outcome.notices, ConfigPushNotices::default());
    }

    #[tokio::test]
    async fn deny_notices_turns_notice_into_81() {
        let fx = fixture();
        seed_document(
            &fx.data,
            "registry.test/acme/base:1",
            "[[successor]]\nsource = \"registry.test/acme/base-next:1\"\n",
        );
        let payload = "extends = [\"registry.test/acme/base:1\"]\n";
        let error = run(
            &fx,
            payload,
            Push {
                deny_notices: true,
                ..push("registry.test/acme/config:1")
            },
        )
        .await
        .map(|_| ())
        .expect_err("a notice under --deny-notices");
        assert_eq!(exit_of(&error), ExitCode::PolicyBlocked, "{error:?}");
        assert_eq!(detail_of(&error), "config_push_notice_denied");
        let text = ocx_util::error::render_chain(&error);
        assert!(
            text.contains("registry.test/acme/base:1") && text.contains("registry.test/acme/base-next:1"),
            "the refusal names the base and its successor: {text}"
        );
        assert!(
            !fx.data
                .read()
                .manifests
                .contains_key(&key("registry.test/acme/config:1")),
            "a denied push uploads nothing"
        );
    }

    #[tokio::test]
    async fn push_refuses_chain_conflict_with_both_paths() {
        let fx = fixture();
        let a = seed_pair(&fx.data);
        let payload = format!("extends = [\"{}\", \"{}\"]\n", a.0, a.1);
        let error = run(&fx, &payload, push("registry.test/acme/config:1"))
            .await
            .map(|_| ())
            .expect_err("two digests of one repository");
        assert_eq!(exit_of(&error), ExitCode::DataError, "{error:?}");
        assert_eq!(detail_of(&error), "config_chain_conflict");
        let ManagedConfigPublishError::ChainFailed { source } = &error else {
            panic!("{error:?}");
        };
        let crate::Error::ChainRefused(refusal) = &**source else {
            panic!("{source:?}");
        };
        let ChainRefusal::VersionConflict { first, second, .. } = &**refusal else {
            panic!("{refusal:?}");
        };
        assert!(
            first.1.len() > 1 && second.1.len() > 1,
            "both paths: {first:?} {second:?}"
        );
        assert_ne!(first.1, second.1);
        assert!(
            !fx.data
                .read()
                .manifests
                .contains_key(&key("registry.test/acme/config:1")),
            "a refused push uploads nothing"
        );
    }

    /// Two bases that extend one repository `shared` at two different tags that hold different documents.
    fn seed_pair(data: &StubTransportData) -> (String, String) {
        seed_document(
            data,
            "registry.test/acme/shared:1",
            "[registry]\ndefault = \"one.example\"\n",
        );
        seed_document(
            data,
            "registry.test/acme/shared:2",
            "[registry]\ndefault = \"two.example\"\n",
        );
        seed_document(
            data,
            "registry.test/acme/left:1",
            "extends = [\"registry.test/acme/shared:1\"]\n",
        );
        seed_document(
            data,
            "registry.test/acme/right:1",
            "extends = [\"registry.test/acme/shared:2\"]\n",
        );
        ("registry.test/acme/left:1".into(), "registry.test/acme/right:1".into())
    }

    #[tokio::test]
    async fn platform_flag_only_with_legacy_package() {
        let platform: Platform = "linux/amd64".parse().expect("platform parses");
        let error = ConfigPushArtifact::from_flags(false, Some(platform.clone())).expect_err("document + platform");
        assert_eq!(exit_of(&error), ExitCode::UsageError);
        assert!(matches!(
            ConfigPushArtifact::from_flags(true, Some(platform)),
            Ok(ConfigPushArtifact::LegacyPackage { .. })
        ));
        assert!(matches!(
            ConfigPushArtifact::from_flags(false, None),
            Ok(ConfigPushArtifact::Document)
        ));
    }

    /// ADR § 7.10 / § 8.3: push, sign, then tag. A sign failure leaves no tag, so a host that requires
    /// signatures never sees an unsigned tag.
    #[tokio::test]
    async fn sign_failure_writes_no_tag() {
        let fx = fixture();
        let sign = crate::SignOptions {
            fulcio_url: url::Url::parse("http://127.0.0.1:1").expect("fulcio url"),
            rekor_url: url::Url::parse("http://127.0.0.1:1").expect("rekor url"),
            identity_token: None,
            no_cache: true,
            no_tty: true,
            key: None,
            format: ocx_sign::sign::SignatureFormat::Bundle,
            rekor_upload: true,
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let file = write_config(&dir, PLAIN);
        let identifier = id("registry.test/acme/config:1.2.3");
        let request = ConfigPushRequest {
            identifier: &identifier,
            file: &file,
            cascade: true,
            deny_notices: false,
            artifact: ConfigPushArtifact::Document,
            sign: Some(&sign),
        };
        let error = push_config(&fx.manager, &fx.publisher, &request)
            .await
            .err()
            .expect("signing cannot succeed in a unit test");
        assert!(
            matches!(error, ManagedConfigPublishError::SignFailed { .. }),
            "{error:?}"
        );
        assert_eq!(
            fx.data.read().tag_manifest_writes,
            0,
            "a tag was written before the signature"
        );
    }
}
