// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use crate::{Digest, OciIdentifier, PinnedOciIdentifier, native};

/// Errors that can occur during OCI client operations.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum ClientError {
    /// Authentication with the registry failed.
    #[error("registry authentication failed")]
    #[exit(
        AuthError,
        slug = "registry_auth_failed",
        summary = "The registry rejected the request's authentication"
    )]
    Authentication(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// A proxy answered the CONNECT tunnel with 407 for want of credentials.
    ///
    /// Kept apart from [`ClientError::Authentication`], which blames the registry's credentials: the proxy's are
    /// wrong, and a rerun repeats the refusal.
    #[error("a proxy refused the tunnel for want of credentials")]
    #[exit(
        AuthError,
        slug = "registry_proxy_auth_failed",
        summary = "A proxy refused the registry request's tunnel for want of credentials"
    )]
    ProxyAuthRefused(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// Digest mismatch between expected and actual content hash, for manifests and verified blobs.
    #[error("digest mismatch: expected '{expected}', got '{actual}'")]
    #[exit(
        DataError,
        slug = "digest_mismatch",
        summary = "Downloaded content does not hash to its expected digest; retry the download, or check the registry content"
    )]
    DigestMismatch { expected: String, actual: String },
    /// The transport delivered fewer bytes than the manifest-declared blob size.
    ///
    /// Kept apart from [`ClientError::DigestMismatch`], or every truncated transfer reads as the registry
    /// serving wrong content.
    #[error("short blob read: got {actual} of {expected} bytes")]
    #[exit(
        TempFail,
        slug = "short_blob_read",
        summary = "The registry ended a blob download early"
    )]
    ShortBlobRead { expected: u64, actual: u64 },
    /// A layer's decompressed output crossed the `cap`-byte decompression-bomb ceiling (CWE-400).
    #[error("decompressed layer exceeded the {cap}-byte cap (possible decompression bomb)")]
    #[exit(
        DataError,
        slug = "decompression_cap_exceeded",
        summary = "A layer decompressed past the size cap"
    )]
    DecompressionCapExceeded { cap: u64 },
    /// Expected an image manifest but got an image index or unknown type.
    #[error("expected an image manifest, got an image index")]
    #[exit(
        DataError,
        slug = "unexpected_manifest_type",
        summary = "An image index arrived where an image manifest was expected"
    )]
    UnexpectedManifestType,
    /// Manifest structure is invalid (e.g. wrong layer count, missing fields).
    #[error("invalid manifest: {0}")]
    #[exit(DataError, slug = "invalid_manifest", summary = "A manifest is invalid")]
    InvalidManifest(String),
    /// The registry answered a manifest request with something that cannot be a manifest (a login portal, a
    /// proxy error page).
    #[error("registry did not answer with a manifest")]
    #[exit(
        DataError,
        slug = "not_a_manifest",
        summary = "The registry did not answer with a manifest"
    )]
    NotAManifest(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// A served image index violates the OCI image spec; refused before its bytes reach the index.
    #[error(transparent)]
    #[exit(
        DataError,
        slug = "invalid_image_index",
        summary = "An image index document is invalid"
    )]
    InvalidImageIndex(#[from] crate::manifest::InvalidImageIndex),
    /// A single-layer artifact's `artifactType` was not the expected one.
    #[error("unexpected artifact type: expected '{expected}', got {actual:?}")]
    #[exit(
        DataError,
        slug = "unexpected_artifact_type",
        summary = "An artifact carries an unexpected artifact type"
    )]
    UnexpectedArtifactType { expected: String, actual: Option<String> },
    /// A single-layer artifact manifest had zero or more than one layer.
    #[error("expected exactly one layer, got {count}")]
    #[exit(
        DataError,
        slug = "wrong_layer_count",
        summary = "An artifact carries other than exactly one layer"
    )]
    WrongLayerCount { count: usize },
    /// A single-layer artifact's layer `mediaType` was not the expected one.
    #[error("unexpected layer media type: expected '{expected}', got '{actual}'")]
    #[exit(
        DataError,
        slug = "unexpected_layer_media_type",
        summary = "A layer carries an unexpected media type"
    )]
    UnexpectedLayerMediaType { expected: String, actual: String },
    /// A single-layer artifact's declared size exceeded the caller's ceiling, checked before any fetch.
    #[error("layer size {declared} exceeds the maximum allowed {maximum} bytes")]
    #[exit(
        DataError,
        slug = "layer_size_exceeded",
        summary = "A layer declares a size above the allowed maximum"
    )]
    LayerSizeExceeded { declared: i64, maximum: u64 },
    /// A document manifest, its config blob or its annotation count exceeded the caller's cap.
    #[error("{part} of {subject} exceeds the maximum allowed {maximum} (at least {actual})")]
    #[exit(
        DataError,
        slug = "document_too_large",
        summary = "A document artifact exceeds its size or annotation cap; use a smaller document"
    )]
    DocumentTooLarge {
        /// What overran: `manifest`, `document` or `annotations`.
        part: &'static str,
        /// The reference the document was read from.
        subject: String,
        /// What was seen when the read stopped: a lower bound, never the registry's declared size.
        actual: u64,
        maximum: u64,
    },
    /// A registry-supplied graph exceeded a traversal limit.
    ///
    /// Refused, never truncated: a copy that dropped a signature past the limit would report success for an
    /// unsigned target.
    #[error("{limit_kind} limit of {limit} exceeded (reached {actual}) while copying {subject}")]
    #[exit(
        DataError,
        slug = "traversal_limit_exceeded",
        summary = "Copying a manifest graph exceeded a traversal limit"
    )]
    TraversalLimitExceeded {
        limit_kind: TraversalLimit,
        limit: usize,
        actual: usize,
        subject: String,
    },
    /// The requested manifest does not exist in the registry.
    #[error("manifest not found: {0}")]
    #[exit(NotFound, slug = "manifest_not_found", summary = "The registry has no such manifest")]
    ManifestNotFound(String),
    /// The requested repository does not exist; callers treat this (a first publish) apart from
    /// [`ClientError::Registry`].
    #[error("repository not found: {0}")]
    #[exit(
        NotFound,
        slug = "repository_not_found",
        summary = "The registry has no such repository"
    )]
    RepositoryNotFound(String),
    /// A referenced blob does not exist: the looked-up image's `registry/repository[:tag]` plus the missing
    /// blob's digest.
    #[error("blob not found: {0}")]
    #[exit(NotFound, slug = "blob_not_found", summary = "The registry has no such blob")]
    BlobNotFound(Box<PinnedOciIdentifier>),
    /// A registry operation failed.
    #[error("registry operation failed: {0}")]
    // 75 means a rerun may succeed, 69 that it will not; wrappers retry on 75.
    #[exit(
        Unavailable,
        slug = "registry_unavailable",
        summary = "A registry operation failed in a way a retry does not clear"
    )]
    Registry(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The registry named a destination the transport refuses: an off-origin upload `Location` (CWE-918)
    /// or a plaintext auth realm from an HTTPS registry (CWE-319).
    #[error("registry named a destination the transport refuses: {0}")]
    #[exit(
        DataError,
        slug = "unsafe_destination",
        summary = "The registry named a destination the transport refuses"
    )]
    UnsafeDestination(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The registry answered with a redirect the transport did not follow: a declined `https`->`http` hop,
    /// a declined mid-upload handoff, the hop limit, or a missing or unparseable `Location`.
    #[error("registry answered with a redirect the transport did not follow: {0}")]
    #[exit(
        DataError,
        slug = "unfollowed_redirect",
        summary = "The registry answered with a redirect the transport did not follow"
    )]
    UnfollowedRedirect(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// A failure that may not repeat: a connect or timeout, a connection that died after it was established, or a
    /// status [`crate::transport_policy::is_transient_status`] accepts.
    ///
    /// Kept apart from [`ClientError::Registry`], which answers the same way on a rerun.
    #[error("transient registry failure: {0}")]
    #[exit(
        TempFail,
        slug = "registry_transient",
        summary = "A registry operation failed in a way a retry may clear"
    )]
    RegistryTransient(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// File I/O error with path context.
    #[error("I/O error for '{}': {source}", path.display())]
    #[exit(
        IoError,
        slug = "client_io",
        summary = "Reading or writing a local file during a registry operation failed"
    )]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// JSON serialization or deserialization failed.
    #[error("serialization error: {0}")]
    #[exit(
        DataError,
        slug = "client_serialization",
        summary = "A registry document could not be serialized or parsed"
    )]
    Serialization(#[source] serde_json::Error),
    /// Invalid UTF-8 encoding encountered.
    #[error("invalid UTF-8 encoding: {0}")]
    #[exit(
        DataError,
        slug = "invalid_encoding",
        summary = "Registry content is not valid UTF-8"
    )]
    InvalidEncoding(#[source] std::string::FromUtf8Error),
    /// A digest string the registry served could not be parsed.
    #[error(transparent)]
    #[exit(delegate)]
    Digest(#[from] crate::digest::error::DigestError),
    /// The credential for a registry could not be resolved.
    #[error(transparent)]
    #[exit(delegate)]
    Credential(#[from] crate::auth::AuthError),
    /// An internal library error (e.g. codesign, archive processing).
    #[error("{0}")]
    // `None` lets the chain walker reach the wrapped source; a `Some` would exit a hostile-layer `SymlinkEscape` as 1, not 65.
    #[exit(
        chain,
        fallback(
            Failure,
            slug = "client_internal",
            summary = "A registry operation failed with an unclassified cause"
        )
    )]
    Internal(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// A read routed through a configured mirror failed, with the routing that caused it.
    ///
    /// Never wraps a not-found sentinel, or callers matching it as "absent" turn a missing tag into a hard failure.
    #[error("fetching '{physical}' via mirror '{mirror}' configured for '{origin}'")]
    #[exit(delegate = source)]
    Mirrored {
        origin: String,
        mirror: String,
        physical: String,
        #[source]
        source: Box<ClientError>,
    },

    /// The reachable registry has no referrers path this operation can use; the raising site logs the cause.
    #[error("registry {registry} has no usable OCI referrers path for this subject")]
    #[exit(
        Unsupported,
        slug = "referrers_unsupported",
        summary = "The registry supports neither the OCI Referrers API nor a referrers fallback tag"
    )]
    ReferrersUnsupported { registry: String },

    /// The registry refused a tag delete as an operation it does not offer; retrying cannot help.
    #[error("registry {registry} does not support deleting tags (HTTP {status})")]
    #[exit(
        Unsupported,
        slug = "registry_delete_unsupported",
        summary = "The registry API cannot delete tags; on ghcr.io, `ocx package prune --forge github` deletes them"
    )]
    DeleteUnsupported { registry: String, status: u16 },

    /// A tag delete was handed a reference without an explicit tag, or with a digest.
    #[error("'{0}' does not name exactly one tag; a tag delete takes an explicit tag and no digest")]
    #[exit(
        UsageError,
        slug = "delete_needs_tag",
        summary = "A tag delete names no single tag, or also names a digest"
    )]
    DeleteNeedsTag(String),

    /// A tag outside the OCI grammar, refused before it reaches a manifest URL.
    #[error("'{0}' is not a valid OCI tag")]
    #[exit(
        UsageError,
        slug = "invalid_tag",
        summary = "A tag is malformed, or not one the operation may act on"
    )]
    InvalidTag(String),
}

/// Which bounded traversal ran out of room, for [`ClientError::TraversalLimitExceeded`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraversalLimit {
    /// How deep a referrer-of-a-referrer chain is followed.
    ReferrerDepth,
    /// How many referrer manifests one leaf may carry, across the whole chain.
    ReferrersPerLeaf,
    /// How many distinct blobs one manifest may name.
    BlobsPerManifest,
}

impl std::fmt::Display for TraversalLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ReferrerDepth => "referrer depth",
            Self::ReferrersPerLeaf => "referrers per leaf",
            Self::BlobsPerManifest => "blobs per manifest",
        })
    }
}

impl ClientError {
    /// Whether the registry refused to overwrite an existing tag, which no retry clears.
    ///
    /// 409 is the distribution-spec answer; others refuse another way: ECR and Quay answer `TAG_INVALID` (400),
    /// Harbor immutable-tag rules 412, and a 400/403 naming immutability in its body. Tags are validated before
    /// the write, so `TAG_INVALID` here is an overwrite refusal.
    pub fn is_tag_conflict(&self) -> bool {
        use oci_client::errors::OciDistributionError::{RegistryError, ServerError};
        use oci_client::errors::OciErrorCode;
        // A 403 is classified as an authentication failure before it reaches here, so its body decides.
        let (Self::Registry(source) | Self::Authentication(source)) = self else {
            return false;
        };
        let names_overwrite = |text: &str| {
            let text = text.to_ascii_lowercase();
            ["immutable", "overwrit", "already exists"]
                .iter()
                .any(|hint| text.contains(hint))
        };
        match source.downcast_ref::<oci_client::errors::OciDistributionError>() {
            Some(RegistryError { status, envelope, .. }) => {
                matches!(status, 409 | 412)
                    || envelope.errors.iter().any(|error| {
                        error.code == OciErrorCode::TagInvalid
                            || (matches!(status, 400 | 403)
                                && matches!(error.code, OciErrorCode::ManifestInvalid | OciErrorCode::Denied)
                                && names_overwrite(&error.message))
                    })
            }
            Some(ServerError { code, message, .. }) => {
                matches!(code, 409 | 412) || (matches!(code, 400 | 403) && names_overwrite(message))
            }
            _ => false,
        }
    }

    /// Wrap any error as a [`ClientError::Internal`].
    pub fn internal(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Internal(Box::new(error))
    }

    /// Builds a [`ClientError::BlobNotFound`] naming the looked-up image and the missing blob's digest.
    ///
    /// Falls back to [`ClientError::Registry`] on an unparseable reference, unreachable after a HEAD succeeded.
    pub fn blob_not_found(image: &native::Reference, blob_digest: &Digest) -> Self {
        let identifier = match OciIdentifier::from_native(image.clone()) {
            Ok(id) => id.clone_with_digest(blob_digest.clone()),
            Err(e) => {
                debug_assert!(false, "unreachable after HEAD succeeded: {e}");
                return Self::Registry(Box::new(e));
            }
        };
        match PinnedOciIdentifier::try_from(identifier) {
            Ok(pinned) => Self::BlobNotFound(Box::new(pinned)),
            Err(e) => {
                debug_assert!(false, "unreachable after HEAD succeeded: {e}");
                Self::Registry(Box::new(e))
            }
        }
    }
}

// ── Shared artifact-fetch shape classification ──────────────────────────────

/// Shape classification of a [`crate::client::Client::fetch_single_layer_artifact`] failure, for callers
/// mapping it onto their own error enum.
#[derive(Debug)]
pub enum ArtifactFetchError {
    /// The manifest was not a single-image manifest.
    UnexpectedManifest { detail: String },
    /// The artifact type did not match what the caller expected.
    UnexpectedArtifactType { actual: Option<String> },
    /// The manifest had zero or more than one layer.
    WrongLayerCount { count: usize },
    /// The layer's `mediaType` did not match what the caller expected.
    UnexpectedLayerMediaType { expected: String, actual: String },
    /// The declared layer size exceeded the caller-supplied ceiling.
    LayerSizeExceeded { declared: i64, maximum: u64 },
    /// Every other `ClientError`.
    Other(ClientError),
}

impl ArtifactFetchError {
    /// Classifies `error`; `manifest_kind` names the artifact in the unexpected-manifest detail.
    pub fn classify(error: ClientError, manifest_kind: &str) -> Self {
        match error {
            ClientError::UnexpectedManifestType => Self::UnexpectedManifest {
                detail: format!("expected image manifest for {manifest_kind}, got image index"),
            },
            ClientError::UnexpectedArtifactType { actual, .. } => Self::UnexpectedArtifactType { actual },
            ClientError::WrongLayerCount { count } => Self::WrongLayerCount { count },
            ClientError::UnexpectedLayerMediaType { expected, actual } => {
                Self::UnexpectedLayerMediaType { expected, actual }
            }
            ClientError::LayerSizeExceeded { declared, maximum } => Self::LayerSizeExceeded { declared, maximum },
            ClientError::InvalidManifest(detail) => Self::UnexpectedManifest { detail },
            source => Self::Other(source),
        }
    }
}

/// Converts a byte length to a descriptor's `i64` size, naming `what` in the error when it does not fit.
pub(crate) fn descriptor_size(
    len: impl TryInto<i64> + std::fmt::Display + Copy,
    what: &str,
) -> Result<i64, ClientError> {
    len.try_into()
        .map_err(|_| ClientError::InvalidManifest(format!("{what} size {len} exceeds i64::MAX")))
}

/// A blob write failure in the client's vocabulary: a wrong hash stays a digest mismatch (65), a disk failure is I/O.
pub(crate) fn client_error_from_lookup(error: crate::blob_lookup::LookupError) -> ClientError {
    use crate::blob_lookup::LookupError;
    match error {
        LookupError::DigestMismatch { expected, actual, .. } => ClientError::DigestMismatch { expected, actual },
        LookupError::Io { path, source } => ClientError::Io { path, source },
        other => ClientError::internal(other),
    }
}

/// Why [`pull_blob_capped`](super::pull_blob_capped) returned no bytes.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CappedBlobError {
    /// The transport could not open the blob stream.
    #[error(transparent)]
    Client(#[from] ClientError),
    /// Reading the open stream failed.
    #[error("reading blob stream failed")]
    Read(#[source] std::io::Error),
    /// The stream held more than `cap` bytes.
    #[error("blob exceeds the {cap} byte cap")]
    OverCap { cap: u64 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_size_passes_in_range_and_names_the_subject_out_of_range() {
        assert_eq!(descriptor_size(7usize, "blob").unwrap(), 7);
        let err = descriptor_size(u64::MAX, "manifest").unwrap_err();
        assert!(
            err.to_string()
                .ends_with("manifest size 18446744073709551615 exceeds i64::MAX"),
            "got: {err}"
        );
    }

    /// The message must name all three: what was fetched, the mirror it went
    /// to, and the upstream that mirror stands in for. Any one alone leaves the
    /// reader unable to connect the failure to the config entry behind it.
    #[test]
    fn a_mirrored_failure_names_the_routing_in_its_message() {
        let rendered = ClientError::Mirrored {
            origin: "ghcr.io".to_string(),
            mirror: "artifactory.example.com".to_string(),
            physical: "artifactory.example.com/ghcr-remote/owner/tool:1.0".to_string(),
            source: Box::new(ClientError::NotAManifest(Box::new(std::io::Error::other(
                "unexpected content type 'text/html'",
            )))),
        }
        .to_string();

        assert!(rendered.contains("ghcr.io"), "must name the upstream, got: {rendered}");
        assert!(
            rendered.contains("artifactory.example.com"),
            "must name the mirror, got: {rendered}"
        );
        assert!(
            rendered.contains("ghcr-remote/owner/tool:1.0"),
            "must name the physical reference, got: {rendered}"
        );
    }

    fn registry(status: u16, code: oci_client::errors::OciErrorCode, message: &str) -> ClientError {
        ClientError::Registry(Box::new(oci_client::errors::OciDistributionError::RegistryError {
            status,
            envelope: oci_client::errors::OciEnvelope {
                errors: vec![oci_client::errors::OciError {
                    code,
                    message: message.to_string(),
                    detail: serde_json::Value::Null,
                }],
            },
            url: "https://registry.example/v2/x/manifests/1".to_string(),
        }))
    }

    fn server(code: u16, message: &str) -> ClientError {
        ClientError::Registry(Box::new(oci_client::errors::OciDistributionError::ServerError {
            code,
            url: "https://registry.example/v2/x/manifests/1".to_string(),
            message: message.to_string(),
        }))
    }

    #[test]
    fn a_tag_overwrite_refusal_is_a_conflict_in_each_known_registry_shape() {
        use oci_client::errors::OciErrorCode::{Denied, ManifestInvalid, TagInvalid, Unsupported};
        let conflicts = [
            ("spec 409", server(409, "")),
            ("spec 409 envelope", registry(409, Unsupported, "")),
            ("harbor immutable 412", server(412, "configured as immutable")),
            (
                "ecr/quay TAG_INVALID 400",
                registry(400, TagInvalid, "tag already exists"),
            ),
            (
                "manifest invalid naming immutability",
                registry(400, ManifestInvalid, "tag is Immutable"),
            ),
            ("server 403 naming overwrite", server(403, "tag cannot be overwritten")),
        ];
        for (name, error) in conflicts {
            assert!(error.is_tag_conflict(), "{name} must be a tag conflict");
        }
        let denied = ClientError::Authentication(Box::new(oci_client::errors::OciDistributionError::RegistryError {
            status: 403,
            envelope: oci_client::errors::OciEnvelope {
                errors: vec![oci_client::errors::OciError {
                    code: Denied,
                    message: "immutable tag".to_string(),
                    detail: serde_json::Value::Null,
                }],
            },
            url: String::new(),
        }));
        assert!(
            denied.is_tag_conflict(),
            "a 403 DENIED naming immutability must be a tag conflict"
        );
    }

    #[test]
    fn other_refusals_are_not_tag_conflicts() {
        use oci_client::errors::OciErrorCode::{Denied, ManifestInvalid, NameUnknown};
        let others = [
            ("plain 400", server(400, "bad request")),
            ("plain 500", server(500, "boom")),
            (
                "manifest invalid without hint",
                registry(400, ManifestInvalid, "layer missing"),
            ),
            ("name unknown 404", registry(404, NameUnknown, "no such repo")),
            ("plain 403 denied", registry(403, Denied, "insufficient scope")),
            ("not a registry error", ClientError::InvalidTag("x".to_string())),
        ];
        for (name, error) in others {
            assert!(!error.is_tag_conflict(), "{name} must not be a tag conflict");
        }
    }
}
