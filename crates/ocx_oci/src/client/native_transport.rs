// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt as _;
use tokio::io::AsyncWriteExt as _;

use super::builder::MAX_UPLOAD_REQUEST_BYTES;
use super::error::ClientError;
use super::progress_reader::ProgressReader;
use super::transport::{MountOutcome, OciTransport, ProgressFn, Result};
use crate::auth;
use crate::transport_policy;

/// Real OCI transport over the `oci_client` fork, resolving auth itself via [`auth::Auth`].
#[derive(Clone)]
pub(super) struct NativeTransport {
    client: crate::native::Client,
    auth: auth::Auth,
    /// Wait before the first push restart; only the wire tests shrink it.
    push_retry_backoff: std::time::Duration,
}

impl NativeTransport {
    pub fn new(client: crate::native::Client, auth: auth::Auth) -> Self {
        Self {
            client,
            auth,
            push_retry_backoff: PUSH_RETRY_INITIAL_BACKOFF,
        }
    }

    /// Shrinks the restart backoff for a test that counts requests, not seconds.
    ///
    /// `the_shipped_push_retry_backoff_is_one_second` keeps this seam from becoming the production value.
    #[cfg(test)]
    pub(super) fn with_push_retry_backoff(mut self, backoff: std::time::Duration) -> Self {
        self.push_retry_backoff = backoff;
        self
    }

    /// The restart backoff this transport will use.
    #[cfg(test)]
    pub(super) fn push_retry_backoff(&self) -> std::time::Duration {
        self.push_retry_backoff
    }

    async fn auth_for(&self, image: &crate::native::Reference) -> Result<crate::native::Auth> {
        Ok(self.auth.get_or_fallback(image.registry()).await?)
    }

    async fn authenticate(&self, image: &crate::native::Reference, operation: crate::RegistryOperation) -> Result<()> {
        let auth = self.auth_for(image).await?;
        self.client
            .auth(image, &auth, operation)
            .await
            .map_err(registry_error)?;
        Ok(())
    }
}

/// Classifies any failed registry operation onto the [`ClientError`] taxonomy.
///
/// [`ClientError::RegistryTransient`] (75) promises a rerun may succeed, [`ClientError::Registry`] (69) that it
/// will not, [`ClientError::Authentication`] (80) blames the registry's credentials and
/// [`ClientError::ProxyAuthRefused`] (80) the proxy's.
pub(crate) fn registry_error(e: oci_client::errors::OciDistributionError) -> ClientError {
    use oci_client::errors::DigestError as WireDigestError;
    use oci_client::errors::OciDistributionError::{
        AuthenticationFailure, ConfigConversionError, CrossHostRefused, DigestError, GenericError, HeaderValueError,
        ImageIndexParsingNoPlatformResolverError, ImageManifestNotFoundError, IncompatibleLayerMediaTypeError,
        InsecureAuthRealm, IoError, JsonError, ManifestEncodingError, ManifestParsingError, PullNoLayersError,
        PushLayerNoDataError, PushNoDataError, RegistryError, RegistryNoDigestError, RegistryNoLocationError,
        RegistryTokenDecodeError, RequestError, ResponseTooLargeError, ServerError, SpecViolationError,
        UnauthorizedError, UnexpectedContentType, UnsupportedMediaTypeError, UnsupportedSchemaVersionError,
        UrlParseError, VersionedParsingError,
    };
    use oci_client::errors::OciErrorCode;
    match &e {
        // Before the connect arm, which would otherwise match: a refused certificate is terminal, and carries the
        // extra-CA-roots remedy.
        RequestError(request) if transport_policy::is_tls_certificate_refusal(request) => {
            let url = request.url().cloned();
            ClientError::Registry(Box::new(transport_policy::UntrustedCertificateHint::for_url(
                url.as_ref(),
                e,
            )))
        }
        // Before the connect arm, which would otherwise match: the proxy's credentials are wrong, a rerun repeats it.
        RequestError(request) if transport_policy::is_proxy_auth_refusal(request) => {
            ClientError::ProxyAuthRefused(Box::new(e))
        }
        // Stays transient, or `push_blob`'s retry stops on common refused-connection/DNS causes; an `https` connect
        // proves the host is not plain-HTTP-allowed, so the hint names it unchecked.
        RequestError(request) if transport_policy::is_transient_transport_error(request) => {
            match https_allowance_name(request.url()).filter(|_| request.is_connect()) {
                Some(host) => ClientError::RegistryTransient(Box::new(PlainHttpAllowanceHint { host, source: e })),
                None => ClientError::RegistryTransient(Box::new(e)),
            }
        }
        CrossHostRefused { .. } | InsecureAuthRealm { .. } => ClientError::UnsafeDestination(Box::new(e)),
        // Redirect-policy refusals (https -> http, hop limit) must arrive as errors: `attempt.stop()` returns the 3xx
        // as `Ok`, reporting an unwritten layer as uploaded.
        RequestError(request) if request.is_redirect() => ClientError::UnfollowedRedirect(Box::new(e)),
        AuthenticationFailure(_) | UnauthorizedError { .. } => ClientError::Authentication(Box::new(e)),
        ServerError { code: 401 | 403, .. } => ClientError::Authentication(Box::new(e)),
        // A 3xx no client acted on (a declined mid-upload handoff, an unfollowable redirect); a rerun walks
        // the same chain.
        ServerError { code: 301..=308, .. } => ClientError::UnfollowedRedirect(Box::new(e)),
        ServerError { code, .. } if transport_policy::is_transient_status(*code) => {
            ClientError::RegistryTransient(Box::new(e))
        }
        // On an envelope, auth wins over rate-limit: retrying a denial risks an account lockout.
        RegistryError { envelope, .. } => {
            let has = |wanted: OciErrorCode| envelope.errors.iter().any(|err| err.code == wanted);
            if has(OciErrorCode::Unauthorized) || has(OciErrorCode::Denied) {
                ClientError::Authentication(Box::new(e))
            } else if has(OciErrorCode::Toomanyrequests) {
                ClientError::RegistryTransient(Box::new(e))
            } else {
                ClientError::Registry(Box::new(e))
            }
        }
        // Wrong bytes (65), not an unavailable registry: 69 would invite a retry wrapper.
        UnexpectedContentType { .. } => ClientError::NotAManifest(Box::new(e)),
        // Only this `DigestError` moves to 65; the others are a bad answer, not corrupted content, and stay 69.
        DigestError(WireDigestError::VerificationError { expected, actual }) => ClientError::DigestMismatch {
            expected: expected.clone(),
            actual: actual.clone(),
        },
        // No `_` arm, so a new fork variant is a compile error rather than a silently mis-classified 69.
        ConfigConversionError(_)
        | DigestError(_)
        | GenericError(_)
        | HeaderValueError(_)
        | ImageManifestNotFoundError(_)
        | ImageIndexParsingNoPlatformResolverError
        | IncompatibleLayerMediaTypeError(_)
        | IoError(_)
        | JsonError(_)
        | ManifestEncodingError(_)
        | ManifestParsingError(_)
        | PushNoDataError
        | PushLayerNoDataError
        | PullNoLayersError
        | RegistryNoDigestError
        | RegistryNoLocationError
        | RegistryTokenDecodeError(_)
        | RequestError(_)
        | ServerError { .. }
        | ResponseTooLargeError { .. }
        | SpecViolationError(_)
        | UrlParseError(_)
        | UnsupportedMediaTypeError(_)
        | UnsupportedSchemaVersionError(_)
        | VersionedParsingError(_) => ClientError::Registry(Box::new(e)),
    }
}

/// The `[registries."<name>"]` key that would have licensed plain HTTP for this `https` URL's host.
///
/// Misses a host configured with its default port (`mirror.corp:443`); the fork's `url_authority` derives the
/// same `host[:port]`, so change both together.
fn https_allowance_name(url: Option<&reqwest::Url>) -> Option<String> {
    let url = url.filter(|url| url.scheme() == "https")?;
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    })
}

/// Carries the plain-HTTP remediation on a failed HTTPS connect, whose rustls message names neither remedy.
///
/// A wrapper, not a `ClientError` variant, so the failure stays transient and keeps `push_blob`'s retry.
#[derive(Debug, thiserror::Error)]
#[error(
    "could not connect to '{host}' over https; if it serves plain HTTP, set insecure = true \
     under [registries.\"{host}\"] or add the host to OCX_INSECURE_REGISTRIES"
)]
struct PlainHttpAllowanceHint {
    host: String,
    #[source]
    source: oci_client::errors::OciDistributionError,
}

/// Maps a 404 / `MANIFEST_UNKNOWN` to [`ClientError::ManifestNotFound`], else defers to [`registry_error`].
fn manifest_not_found_or_registry_error(
    e: oci_client::errors::OciDistributionError,
    image: &crate::native::Reference,
) -> ClientError {
    use oci_client::errors::OciDistributionError::{ImageManifestNotFoundError, RegistryError, ServerError};
    use oci_client::errors::OciErrorCode;
    let is_not_found = match &e {
        ImageManifestNotFoundError(_) | ServerError { code: 404, .. } => true,
        RegistryError { envelope, .. } => envelope.errors.iter().any(|err| {
            matches!(
                err.code,
                OciErrorCode::ManifestUnknown | OciErrorCode::NotFound | OciErrorCode::NameUnknown
            )
        }),
        _ => false,
    };
    if is_not_found {
        ClientError::ManifestNotFound(image.to_string())
    } else {
        registry_error(e)
    }
}

/// Maps a 404 / `NAME_UNKNOWN` to [`ClientError::RepositoryNotFound`], else defers to [`registry_error`].
///
/// Kept apart, or an absent repository and a transient failure read alike and callers fail open.
fn repository_not_found_or_registry_error(
    e: oci_client::errors::OciDistributionError,
    image: &crate::native::Reference,
) -> ClientError {
    use oci_client::errors::OciDistributionError::{RegistryError, ServerError};
    use oci_client::errors::OciErrorCode;
    let is_not_found = match &e {
        ServerError { code: 404, .. } => true,
        RegistryError { envelope, .. } => envelope
            .errors
            .iter()
            .any(|err| matches!(err.code, OciErrorCode::NotFound | OciErrorCode::NameUnknown)),
        _ => false,
    };
    if is_not_found {
        ClientError::RepositoryNotFound(format!("{}/{}", image.registry(), image.repository()))
    } else {
        registry_error(e)
    }
}

/// Maps a referrers-endpoint 404 to [`ClientError::ReferrersUnsupported`], else [`ClientError::Registry`].
///
/// A 404 means no Referrers API; a subject with no referrers is a 200 with an empty list.
fn referrers_unsupported_or_registry_error(
    e: oci_client::errors::OciDistributionError,
    image: &crate::native::Reference,
) -> ClientError {
    use oci_client::errors::OciDistributionError::*;
    use oci_client::errors::OciErrorCode;
    let registry = image.resolve_registry().to_string();
    match &e {
        RegistryError { envelope, .. } => {
            let is_not_found = envelope.errors.iter().any(|err| {
                matches!(
                    err.code,
                    OciErrorCode::ManifestUnknown | OciErrorCode::NotFound | OciErrorCode::NameUnknown
                )
            });
            if is_not_found {
                ClientError::ReferrersUnsupported { registry }
            } else {
                ClientError::Registry(Box::new(e))
            }
        }
        ServerError { code: 404, .. } => ClientError::ReferrersUnsupported { registry },
        _ => ClientError::Registry(Box::new(e)),
    }
}

/// Maps a tag DELETE's answer: 404 or 400 `NAME_UNKNOWN` is already absent, a refused verb is
/// [`ClientError::DeleteUnsupported`], anything else defers to [`registry_error`].
fn delete_outcome_or_error(
    result: std::result::Result<(), oci_client::errors::OciDistributionError>,
    image: &crate::native::Reference,
) -> Result<super::DeleteOutcome> {
    use super::DeleteOutcome::AlreadyAbsent;
    use oci_client::errors::OciDistributionError::{RegistryError, ServerError};
    use oci_client::errors::OciErrorCode::{DigestInvalid, NameUnknown, Unsupported};
    let Err(e) = result else {
        return Ok(super::DeleteOutcome::Deleted);
    };
    let unsupported = |status| {
        Err(ClientError::DeleteUnsupported {
            registry: image.registry().to_string(),
            status,
        })
    };
    let mapped = match &e {
        RegistryError { status, envelope, .. } => {
            let has = |wanted| envelope.errors.iter().any(|err| err.code == wanted);
            match *status {
                404 => Some(Ok(AlreadyAbsent)),
                // The repository is gone, so a rerun over it converges.
                400 if has(NameUnknown) => Some(Ok(AlreadyAbsent)),
                // A 405 carrying another code (`DENIED` for a referenced manifest) is not a missing verb.
                405 if has(Unsupported) => Some(unsupported(405)),
                400 if has(Unsupported) || has(DigestInvalid) => Some(unsupported(400)),
                _ => None,
            }
        }
        ServerError { code: 404, .. } => Some(Ok(AlreadyAbsent)),
        ServerError { code: 405, .. } => Some(unsupported(405)),
        _ => None,
    };
    mapped.unwrap_or_else(|| Err(registry_error(e)))
}

/// Maps a manifest GET's answer to its digest or the not-found code the envelope carried,
/// read before the fold in [`manifest_not_found_or_registry_error`] erases it.
fn manifest_presence_or_error(
    result: std::result::Result<String, oci_client::errors::OciDistributionError>,
    image: &crate::native::Reference,
) -> Result<super::ManifestPresence> {
    use super::NotFoundCode;
    use oci_client::errors::OciDistributionError::{ImageManifestNotFoundError, RegistryError, ServerError};
    use oci_client::errors::OciErrorCode;
    let e = match result {
        Ok(digest) => {
            return crate::Digest::try_from(digest.as_str())
                .map(super::ManifestPresence::Present)
                .map_err(|err| {
                    ClientError::InvalidManifest(format!("digest '{digest}' served for {image} is malformed: {err}"))
                });
        }
        Err(e) => e,
    };
    // The same misses the fetch path folds into `ManifestNotFound`, with the code kept; a code on any
    // status but 404 is not a miss, or a 403 carrying `MANIFEST_UNKNOWN` would drive a removal.
    let code = match &e {
        ImageManifestNotFoundError(_) | ServerError { code: 404, .. } => Some(NotFoundCode::Unspecified),
        RegistryError {
            status: 404, envelope, ..
        } => {
            let has = |wanted| envelope.errors.iter().any(|err| err.code == wanted);
            // `NAME_UNKNOWN` first: only `MANIFEST_UNKNOWN` may drive a removal, so a mixed answer must not.
            if has(OciErrorCode::NameUnknown) {
                Some(NotFoundCode::NameUnknown)
            } else if has(OciErrorCode::ManifestUnknown) {
                Some(NotFoundCode::ManifestUnknown)
            } else if has(OciErrorCode::NotFound) {
                Some(NotFoundCode::Unspecified)
            } else {
                None
            }
        }
        _ => None,
    };
    match code {
        Some(code) => Ok(super::ManifestPresence::Absent(code)),
        None => Err(registry_error(e)),
    }
}

/// Filters referrer entries by `artifact_type` and converts them to [`crate::Descriptor`].
///
/// The only filtering callers can rely on: a server may ignore the query filter.
fn filter_and_convert_referrers(
    entries: Vec<oci_client::manifest::ImageIndexEntry>,
    artifact_type: Option<&str>,
) -> Vec<crate::Descriptor> {
    entries
        .into_iter()
        .filter(|entry| match artifact_type {
            Some(wanted) => entry.artifact_type.as_deref() == Some(wanted),
            None => true,
        })
        .map(|entry| crate::Descriptor {
            media_type: entry.media_type,
            digest: entry.digest,
            size: entry.size,
            urls: None,
            // Kept, or every consumer's client-side artifactType re-filter drops server-matched referrers.
            artifact_type: entry.artifact_type,
            annotations: entry.annotations,
        })
        .collect()
}

fn io_error(path: &Path, e: impl Into<std::io::Error>) -> ClientError {
    ClientError::Io {
        path: path.to_path_buf(),
        source: e.into(),
    }
}

impl crate::sealed::Sealed for NativeTransport {}

#[async_trait]
impl OciTransport for NativeTransport {
    async fn ensure_auth(&self, image: &crate::native::Reference, operation: crate::RegistryOperation) -> Result<()> {
        self.authenticate(image, operation).await
    }

    async fn list_tags(
        &self,
        image: &crate::native::Reference,
        chunk_size: usize,
        last: Option<String>,
    ) -> Result<Vec<String>> {
        let auth = self.auth_for(image).await?;
        let response = self
            .client
            .list_tags(image, &auth, Some(chunk_size), last.as_deref())
            .await
            .map_err(|e| repository_not_found_or_registry_error(e, image))?;
        Ok(response.tags)
    }

    async fn catalog(
        &self,
        image: &crate::native::Reference,
        chunk_size: usize,
        last: Option<String>,
    ) -> Result<Vec<String>> {
        let auth = self.auth_for(image).await?;
        let response = self
            .client
            .catalog(image, &auth, Some(chunk_size), last.as_deref())
            .await
            .map_err(registry_error)?;
        Ok(response.repositories)
    }

    async fn fetch_manifest_digest(&self, image: &crate::native::Reference) -> Result<String> {
        let auth = self.auth_for(image).await?;
        self.client
            .fetch_manifest_digest(image, &auth)
            .await
            .map_err(|e| manifest_not_found_or_registry_error(e, image))
    }

    async fn pull_manifest_raw(
        &self,
        image: &crate::native::Reference,
        accepted_media_types: &[&str],
    ) -> Result<(Vec<u8>, String)> {
        let auth = self.auth_for(image).await?;
        let (data, digest) = self
            .client
            .pull_manifest_raw(image, &auth, accepted_media_types)
            .await
            .map_err(|e| manifest_not_found_or_registry_error(e, image))?;
        Ok((data.to_vec(), digest))
    }

    async fn pull_manifest_raw_capped(
        &self,
        image: &crate::native::Reference,
        accepted_media_types: &[&str],
        max_bytes: usize,
    ) -> Result<super::CappedManifest> {
        let auth = self.auth_for(image).await?;
        match self
            .client
            .pull_manifest_raw_capped(image, &auth, accepted_media_types, max_bytes as u64)
            .await
        {
            Ok((data, digest)) => Ok(super::CappedManifest::Body(data.to_vec(), digest)),
            // The fork counts the stream and does not report the registry's declared size.
            Err(oci_client::errors::OciDistributionError::ResponseTooLargeError { .. }) => {
                Ok(super::CappedManifest::OverCap {
                    observed: max_bytes.saturating_add(1),
                })
            }
            Err(e) => Err(manifest_not_found_or_registry_error(e, image)),
        }
    }

    async fn pull_blob(&self, image: &crate::native::Reference, digest: &crate::Digest) -> Result<Vec<u8>> {
        self.authenticate(image, crate::RegistryOperation::Pull).await?;
        let digest_str = digest.to_string();
        log::debug!("Pulling blob {} for image {} into memory", digest_str, image);
        let mut buf = Vec::new();
        self.client
            .pull_blob(image, digest_str.as_str(), &mut buf)
            .await
            .map_err(registry_error)?;
        Ok(buf)
    }

    async fn pull_blob_to_file(
        &self,
        image: &crate::native::Reference,
        digest: &crate::Digest,
        path: &Path,
    ) -> Result<()> {
        self.authenticate(image, crate::RegistryOperation::Pull).await?;
        let digest_str = digest.to_string();
        log::debug!("Pulling blob {} for image {} to {}", digest_str, image, path.display());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
        }
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .await
            .map_err(|e| io_error(path, e))?;
        self.client
            .pull_blob(image, digest_str.as_str(), &mut file)
            .await
            .map_err(registry_error)?;
        // Closed explicitly: Windows closes a dropped handle asynchronously, so an immediate reopen hits
        // ERROR_LOCK_VIOLATION.
        file.shutdown().await.map_err(|e| io_error(path, e))?;
        Ok(())
    }

    async fn head_blob(&self, image: &crate::native::Reference, digest: &crate::Digest) -> Result<u64> {
        self.authenticate(image, crate::RegistryOperation::Pull).await?;
        let digest_str = digest.to_string();
        log::debug!("HEAD blob {} for image {}", digest_str, image);
        match self.client.fetch_blob_size(image, digest_str.as_str()).await {
            Ok(Some(size)) => Ok(size),
            Ok(None) => Err(ClientError::blob_not_found(image, digest)),
            Err(e) => Err(registry_error(e)),
        }
    }

    async fn pull_blob_streaming(
        &self,
        image: &crate::native::Reference,
        digest: &crate::Digest,
    ) -> Result<Box<dyn tokio::io::AsyncRead + Send + Unpin + 'static>> {
        self.authenticate(image, crate::RegistryOperation::Pull).await?;
        let digest_str = digest.to_string();
        log::debug!("Streaming blob {} for image {}", digest_str, image);

        // The fork's `VerifyingStream` surfaces a digest mismatch as an `io::Error` when the stream ends.
        let sized_stream = self
            .client
            .pull_blob_stream(image, digest_str.as_str())
            .await
            .map_err(registry_error)?;

        let stream_reader = tokio_util::io::StreamReader::new(sized_stream.stream);

        Ok(Box::new(stream_reader))
    }

    async fn push_manifest(&self, image: &crate::native::Reference, manifest: &crate::Manifest) -> Result<String> {
        self.client.push_manifest(image, manifest).await.map_err(registry_error)
    }

    async fn push_manifest_raw(
        &self,
        image: &crate::native::Reference,
        data: Vec<u8>,
        media_type: &str,
    ) -> Result<String> {
        let content_type = media_type
            .parse()
            .map_err(|_| ClientError::InvalidManifest(format!("invalid media type: {}", media_type)))?;
        self.client
            .push_manifest_raw(image, data, content_type)
            .await
            .map_err(registry_error)
    }

    async fn push_blob(
        &self,
        image: &crate::native::Reference,
        data: Vec<u8>,
        digest: &crate::Digest,
        on_progress: ProgressFn,
    ) -> Result<String> {
        self.do_push_blob(image, BlobBody::Memory(Bytes::from(data)), digest, on_progress)
            .await
    }

    async fn push_blob_from_path(
        &self,
        image: &crate::native::Reference,
        path: &Path,
        digest: &crate::Digest,
        on_progress: ProgressFn,
    ) -> Result<String> {
        let size = tokio::fs::metadata(path)
            .await
            .map_err(|e| ClientError::Io {
                path: path.to_path_buf(),
                source: e,
            })?
            .len();
        self.do_push_blob(
            image,
            BlobBody::File {
                path: path.to_path_buf(),
                size,
            },
            digest,
            on_progress,
        )
        .await
    }

    async fn mount_blob(
        &self,
        image: &crate::native::Reference,
        source_repository: &str,
        digest: &crate::Digest,
    ) -> Result<MountOutcome> {
        let source = crate::oci_identifier::mount_source_reference(image.registry(), source_repository);
        let digest_str = digest.to_string();
        log::debug!(
            "Attempting to mount blob {} from {} into {}",
            digest_str,
            source_repository,
            image
        );
        // A 202 mount-miss or a transport error both mean `UploadRequired`: mounting is only an optimization.
        match self.client.mount_blob(image, &source, digest_str.as_str()).await {
            Ok(oci_client::client::BlobMountResponse::Mounted) => Ok(MountOutcome::Mounted),
            Ok(oci_client::client::BlobMountResponse::UploadSessionOpened(_)) => Ok(MountOutcome::UploadRequired),
            Err(e) => {
                log::warn!(
                    "Mount of blob {} from {} into {} declined, falling back to upload: {}",
                    digest_str,
                    source_repository,
                    image,
                    e
                );
                Ok(MountOutcome::UploadRequired)
            }
        }
    }

    async fn delete_manifest(&self, image: &crate::native::Reference) -> Result<super::DeleteOutcome> {
        let auth = self.auth_for(image).await?;
        delete_outcome_or_error(self.client.delete_manifest(image, &auth).await, image)
    }

    async fn probe_manifest(&self, image: &crate::native::Reference) -> Result<super::ManifestPresence> {
        let auth = self.auth_for(image).await?;
        let answer = self
            .client
            .pull_manifest_raw(image, &auth, crate::media_type::ACCEPTED_MANIFEST_MEDIA_TYPES)
            .await
            .map(|(_, digest)| digest);
        manifest_presence_or_error(answer, image)
    }

    async fn push_referrer_manifest(
        &self,
        image: &crate::native::Reference,
        _subject_digest: &crate::Digest,
        manifest_bytes: &[u8],
        media_type: &str,
    ) -> Result<crate::Descriptor> {
        // Referrer manifests are untagged: a plain PUT addressed by the manifest's own digest.
        let expected_size = i64::try_from(manifest_bytes.len()).map_err(|_| {
            ClientError::InvalidManifest(format!(
                "referrer manifest size {} exceeds i64::MAX",
                manifest_bytes.len()
            ))
        })?;
        let expected_digest = crate::Algorithm::Sha256.hash(manifest_bytes).to_string();
        let target = image.clone_with_digest(expected_digest.clone());

        // Content-addressed PUT of the exact bytes hashed: the registry stores them at `expected_digest` or refuses.
        self.push_manifest_raw(&target, manifest_bytes.to_vec(), media_type)
            .await?;

        // Read back from the bytes, or the fallback index loses the facets tag-schema step 5 requires
        // (sigstore/cosign#4641).
        let (artifact_type, annotations) = super::transport::referrer_descriptor_facets(manifest_bytes);

        Ok(crate::Descriptor {
            media_type: media_type.to_string(),
            digest: expected_digest,
            size: expected_size,
            urls: None,
            artifact_type,
            annotations,
        })
    }

    async fn list_referrers(
        &self,
        image: &crate::native::Reference,
        subject_digest: &crate::Digest,
        artifact_type: Option<&str>,
    ) -> Result<Vec<crate::Descriptor>> {
        self.authenticate(image, crate::RegistryOperation::Pull).await?;
        let target = image.clone_with_digest(subject_digest.to_string());
        // A 404 is a capability verdict (`ReferrersUnsupported`), never an empty listing: the fallback path and
        // exit 82 both depend on telling the two apart.
        match self
            .client
            .pull_referrers_native(&target, artifact_type)
            .await
            .map_err(|e| referrers_unsupported_or_registry_error(e, image))?
        {
            Some(index) => Ok(filter_and_convert_referrers(index.manifests, artifact_type)),
            None => Err(ClientError::ReferrersUnsupported {
                registry: image.resolve_registry().to_string(),
            }),
        }
    }

    fn box_clone(&self) -> Box<dyn OciTransport> {
        Box::new(self.clone())
    }
}

/// The `ClientError::DigestMismatch` a fork `DigestError::VerificationError` inside `error` stands for.
///
/// Typed downcast only, never a message match: matching "digest" in text would spoof a security event (CWE-20).
pub(super) fn check_fork_io_error(error: &std::io::Error) -> Option<ClientError> {
    if let Some(inner) = error.get_ref()
        && let Some(oci_client::errors::DigestError::VerificationError { expected, actual }) =
            inner.downcast_ref::<oci_client::errors::DigestError>()
    {
        return Some(ClientError::DigestMismatch {
            expected: expected.clone(),
            actual: actual.clone(),
        });
    }
    None
}

/// Maps an `io::Error` from the fork's `VerifyingStream` (digest mismatch as
/// `io::Error { kind: Other, source: DigestError }`) to the typed
/// [`ClientError::DigestMismatch`]; any other `io::Error` maps to
/// `Err(ClientError::Io { path: PathBuf::new(), source: error })` with no
/// path context.
///
/// Holds the error taxonomy regardless of whether the fork's
/// `VerifyingStream` or OCX's `HashingAsyncReader` fires first. Used only in
/// unit tests validating the mapping contract — production code uses
/// [`check_fork_io_error`] directly.
#[cfg(test)]
pub(super) fn map_fork_io_error_to_client_error(error: std::io::Error) -> super::transport::Result<()> {
    if let Some(client_err) = check_fork_io_error(&error) {
        return Err(client_err);
    }
    Err(ClientError::Io {
        path: std::path::PathBuf::new(),
        source: error,
    })
}

/// Whole-blob push restarts allowed after a transient registry fault —
/// three total attempts.
///
/// Each *request* is bounded by
/// [`REGISTRY_READ_TIMEOUT`](super::builder::REGISTRY_READ_TIMEOUT) (120 s),
/// not each attempt: a restart re-uploads the whole blob, so an attempt is
/// as many bounded requests as the blob has chunks. Worst case is three
/// attempts, each stalling the full 120 s deadline plus 1 s + 2 s backoff —
/// larger stops looking like resilience and starts looking like a hang.
const PUSH_RETRY_ATTEMPTS: u8 = 2;

/// Wait before the first restart, doubled per attempt (the house pattern
/// from `project::resolve::retry_fetch`). No jitter: two retries across at
/// most four concurrent layers is not a thundering herd.
///
/// [`NativeTransport::new`] installs this into `push_retry_backoff` for
/// every production transport; only the wire tests override it, and
/// `the_shipped_push_retry_backoff_is_one_second` pins the number against
/// that override leaking back into the default.
const PUSH_RETRY_INITIAL_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);

impl NativeTransport {
    /// Checks blob existence, then uploads via a streamed chunked push with
    /// progress, restarting on a transient registry fault and falling back
    /// to a buffered push on a `SpecViolationError`. Wraps the blob in a
    /// [`ProgressReader`]-backed stream (see [`progress_body_stream`]) so
    /// progress advances per [`UPLOAD_FRAME_SIZE`] frame as the wire pulls it.
    ///
    /// Deliberately skipped: re-checking `blob_exists` between attempts — it
    /// only pays off when a committing `PUT` succeeded server-side and the
    /// response timed out.
    // ponytail: whole-blob restart. Per-chunk retry needs a fork change
    // (buffer the chunk into Bytes for a replayable body) — do it when a
    // re-sent layer measurably costs more than the fork PR.
    async fn do_push_blob(
        &self,
        image: &crate::native::Reference,
        body_source: BlobBody,
        digest: &crate::Digest,
        on_progress: ProgressFn,
    ) -> Result<String> {
        let digest_str = digest.to_string();
        log::debug!("Checking if blob {} already exists in registry", digest_str);
        match self.client.blob_exists(image, digest_str.as_str()).await {
            Ok(true) => {
                log::debug!("Blob {} already exists, skipping upload", digest_str);
                on_progress(body_source.size());
                return Ok(digest_str);
            }
            Ok(false) => {
                log::debug!("Blob {} does not exist, uploading", digest_str);
            }
            Err(e) => {
                log::warn!(
                    "Failed to check blob {} existence, will attempt upload: {}",
                    digest_str,
                    e
                );
            }
        }

        let total = body_source.size();
        // Checked, not `as`: a narrowing cast would hand the fork a short length
        // on a 32-bit target, its `while remaining > 0` loop would upload a
        // prefix, and the failure would surface as a rejected committing PUT
        // rather than as the size problem it is.
        let total_len = usize::try_from(total).map_err(|_| ClientError::LayerSizeExceeded {
            // A file length never exceeds i64::MAX, so both saturations are
            // unreachable; they exist so the error stays total.
            declared: i64::try_from(total).unwrap_or(i64::MAX),
            maximum: u64::try_from(usize::MAX).unwrap_or(u64::MAX),
        })?;

        let mut attempt: u8 = 0;
        let mut backoff = self.push_retry_backoff;
        loop {
            let body = body_source.stream(Arc::clone(&on_progress)).await?;
            match self
                .client
                .push_blob_stream(image, body, digest_str.as_str(), Some(total_len))
                .await
            {
                Ok(url) => {
                    // The final frame already reported `total`; repeat so callers still
                    // see completion for a zero-length blob (which yields no frames).
                    on_progress(total);
                    return Ok(url);
                }
                // Falls back to a buffered, one-request push only below MAX_UPLOAD_REQUEST_BYTES:
                // above it, that single PUT would itself be rejected by the same per-request cap,
                // trading a diagnosable spec violation for the 416 this chunking exists to avoid
                // -- so it propagates unchanged. Not transient: the fallback runs once, never
                // retried -- resending cannot resolve a disagreement about what was stored.
                Err(error @ oci_client::errors::OciDistributionError::SpecViolationError(_)) => {
                    log::warn!("Registry spec violation during streamed chunked push: {}", error);
                    if total > MAX_UPLOAD_REQUEST_BYTES as u64 {
                        log::warn!(
                            "Not falling back to buffered push: it ends in a single {total}-byte request, \
                             over the {MAX_UPLOAD_REQUEST_BYTES}-byte per-request cap, so the registry would \
                             reject it too"
                        );
                        return Err(registry_error(error));
                    }
                    log::warn!("Falling back to buffered push (chunked-then-monolithic retry, no progress)");
                    // Bounded by the cap checked directly above: the fallback ends in one
                    // request, so reading a file-backed body into RAM here can never exceed
                    // what that single request was already going to carry.
                    let data = body_source.read_all().await?;
                    return self
                        .client
                        .push_blob(image, data, digest_str.as_str())
                        .await
                        .map_err(registry_error);
                }
                // A transient fault restarts the whole blob: each attempt
                // opens a fresh POST, which a registry discards if
                // unreferenced, so no range reconciliation is needed.
                // Progress rewinds harmlessly since it's driven by absolute
                // `set_position`, never double-counted.
                Err(e) => {
                    let mapped = registry_error(e);
                    if !matches!(mapped, ClientError::RegistryTransient(_)) || attempt >= PUSH_RETRY_ATTEMPTS {
                        return Err(mapped);
                    }
                    attempt += 1;
                    log::warn!(
                        "Transient registry failure uploading blob {digest_str} ({mapped}); \
                         restarting the upload in {backoff:?} (attempt {attempt} of {PUSH_RETRY_ATTEMPTS})"
                    );
                    tokio::time::sleep(backoff).await;
                    backoff = backoff.saturating_mul(2);
                }
            }
        }
    }
}

/// Where a blob's bytes come from for a streamed push.
///
/// Both arms produce a *fresh* body on every attempt, which is what makes the
/// whole-blob restart in [`NativeTransport::do_push_blob`] replayable: an
/// in-memory body re-reads a refcounted [`Bytes`], a file-backed body re-opens
/// the file. Neither ever holds a second copy of the blob.
enum BlobBody {
    /// Bytes already in RAM — the ordinary publish path, where the caller built
    /// them.
    Memory(Bytes),
    /// Bytes on disk, streamed frame by frame. Used by transfers (a
    /// registry-to-registry copy) that spooled the source blob to a file rather
    /// than buffering a whole layer per concurrent transfer.
    File { path: PathBuf, size: u64 },
}

impl BlobBody {
    fn size(&self) -> u64 {
        match self {
            Self::Memory(data) => data.len() as u64,
            Self::File { size, .. } => *size,
        }
    }

    /// Opens a fresh progress-reporting body stream for one upload attempt.
    async fn stream(&self, on_progress: ProgressFn) -> Result<BlobBodyStream> {
        match self {
            Self::Memory(data) => Ok(progress_body_stream(std::io::Cursor::new(data.clone()), on_progress)),
            Self::File { path, .. } => {
                let file = tokio::fs::File::open(path).await.map_err(|e| ClientError::Io {
                    path: path.clone(),
                    source: e,
                })?;
                Ok(progress_body_stream(file, on_progress))
            }
        }
    }

    /// Materializes the whole blob in RAM, for the buffered fallback only.
    async fn read_all(&self) -> Result<Bytes> {
        match self {
            Self::Memory(data) => Ok(data.clone()),
            Self::File { path, .. } => {
                let data = tokio::fs::read(path).await.map_err(|e| ClientError::Io {
                    path: path.clone(),
                    source: e,
                })?;
                Ok(Bytes::from(data))
            }
        }
    }
}

/// The body stream handed to the fork's `push_blob_stream`.
///
/// Boxed because [`BlobBody::stream`] returns one of two concrete stream types
/// from a single call site.
type BlobBodyStream =
    futures::stream::BoxStream<'static, std::result::Result<Bytes, oci_client::errors::OciDistributionError>>;

/// Frame size for the streamed push body — the granularity at which upload
/// progress advances. Small enough that progress looks smooth, large enough that
/// per-frame overhead stays negligible against the blob size.
const UPLOAD_FRAME_SIZE: usize = 128 * 1024;

/// Wraps a blob's byte source as a progress-reporting stream for a streamed push.
///
/// The source is teed through [`ProgressReader`] (cumulative byte count on every
/// read), then framed into [`UPLOAD_FRAME_SIZE`] chunks by
/// [`ReaderStream`](tokio_util::io::ReaderStream). The fork's `push_blob_stream`
/// pulls from this stream only as the socket accepts more of each streamed PATCH
/// body (backpressure), so `ProgressReader` fires per [`UPLOAD_FRAME_SIZE`] frame
/// as it is pulled for the wire — progress leads the actual socket hand-off by at
/// most one frame. This mirrors the pull path (`Client::pull_layer`), which wraps
/// the fork's streaming reader in the same [`ProgressReader`].
fn progress_body_stream<R>(source: R, on_progress: ProgressFn) -> BlobBodyStream
where
    R: tokio::io::AsyncRead + Send + Unpin + 'static,
{
    let reader = ProgressReader::new(source, on_progress);
    tokio_util::io::ReaderStream::with_capacity(reader, UPLOAD_FRAME_SIZE)
        .map(|frame| {
            // A read error is real for a file-backed body and impossible for a
            // `Cursor`; either way this reconciles it with the fork's stream item.
            frame.map_err(|error| oci_client::errors::OciDistributionError::GenericError(Some(error.to_string())))
        })
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::super::transport::no_progress;
    use super::*;
    use futures::StreamExt;
    use futures::stream;
    use std::sync::Mutex;

    use oci_client::errors::{OciDistributionError, OciEnvelope, OciError, OciErrorCode};

    fn reference() -> crate::native::Reference {
        crate::native::Reference::try_from("registry.test/mirror/cmake:4.3.3").expect("valid reference")
    }

    fn envelope_error(code: OciErrorCode) -> OciDistributionError {
        OciDistributionError::RegistryError {
            status: 404,
            envelope: OciEnvelope {
                errors: vec![OciError {
                    code,
                    message: String::new(),
                    detail: serde_json::Value::Null,
                }],
            },
            url: "https://registry.test/v2/mirror/cmake/tags/list".to_string(),
        }
    }

    fn server_error(code: u16) -> OciDistributionError {
        OciDistributionError::ServerError {
            code,
            url: "https://registry.test/v2/mirror/cmake/tags/list".to_string(),
            message: String::new(),
        }
    }

    /// Bind a loopback listener that answers exactly one connection with `raw`,
    /// returning the port and the task handle so the caller can abort it.
    async fn one_shot_http(raw: &'static [u8]) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

                // Drain the request before answering, then close the write half
                // explicitly. Closing a socket that still holds unread inbound
                // bytes is an ABORTIVE close: Windows sends RST, which discards
                // the response already queued for send, and the client's
                // `send()` fails with WSAECONNABORTED (10053) instead of
                // returning the 3xx these tests exist to classify. Linux only
                // ever passed on timing — the client usually parsed the response
                // before the drop landed.
                let mut request = Vec::new();
                let mut chunk = [0_u8; 512];
                while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => request.extend_from_slice(&chunk[..read]),
                    }
                }

                let _ = socket.write_all(raw).await;
                let _ = socket.flush().await;
                let _ = socket.shutdown().await;
            }
        });
        (port, server)
    }

    /// The two typed guards are terminal refusals, not availability faults.
    /// Before this they fell through the `_` arm to `Registry` (exit 69), which
    /// tells a CI retry wrapper to re-issue the push against the same hostile
    /// `Location` — the one thing the guard exists to prevent. Asserting they
    /// are NOT `Registry` is what pins the arm; `UnsafeDestination` alone would
    /// also hold if the whole taxonomy collapsed.
    #[test]
    fn the_forks_local_refusals_are_unsafe_destinations_not_registry_faults() {
        let cross_host = OciDistributionError::CrossHostRefused {
            url: "https://evil.example/v2/x/blobs/uploads/1".to_string(),
            registry: "registry.test".to_string(),
        };
        let plaintext_realm = OciDistributionError::InsecureAuthRealm {
            realm: "http://collector.example/token".to_string(),
        };

        for wire in [cross_host, plaintext_realm] {
            let label = format!("{wire:?}");
            let mapped = registry_error(wire);
            assert!(
                matches!(mapped, ClientError::UnsafeDestination(_)),
                "{label} must map to UnsafeDestination, got {mapped:?}"
            );
        }
    }

    /// A declined hop reaches ocx as a reqwest *error*, not a typed fork
    /// variant, because the policy is a closure inside reqwest. Driven through
    /// a real client so the `is_redirect()` predicate is exercised against the
    /// error reqwest actually builds, not an assumption about it.
    ///
    /// Loopback only — one accept, one hand-written `302`, no TLS needed: the
    /// policy under test here is ocx's classification of the refusal, and the
    /// fork owns the downgrade decision itself.
    #[tokio::test]
    async fn a_declined_redirect_hop_is_an_unfollowed_redirect_not_a_registry_fault() {
        let (port, server) =
            one_shot_http(b"HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\n\r\n").await;

        let wire = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                attempt.error(std::io::Error::other("refusing this hop"))
            }))
            .build()
            .expect("client")
            .get(format!("http://127.0.0.1:{port}/v2/"))
            .send()
            .await
            .expect_err("a refused redirect must fail the request");
        server.abort();

        assert!(wire.is_redirect(), "precondition: reqwest must report a redirect error");

        let mapped = registry_error(wire.into());
        assert!(
            matches!(mapped, ClientError::UnfollowedRedirect(_)),
            "a declined hop must not read as an unavailable registry, got {mapped:?}"
        );
    }

    /// A `Location`-less 3xx is handed back as the 3xx itself, by a client whose
    /// policy would gladly have followed it — the shape that made the old
    /// `UnsafeDestination` name a lie, since nothing was named and nothing was
    /// refused. The precondition assertion is the load-bearing half: it proves
    /// the arm is reachable on the ordinary follow-redirects client, so the
    /// classification below is not a statement about the upload path alone.
    #[tokio::test]
    async fn a_location_less_redirect_is_an_unfollowed_redirect_on_a_following_client() {
        let (port, server) = one_shot_http(b"HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n").await;

        let response = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .expect("client")
            .get(format!("http://127.0.0.1:{port}/v2/"))
            .send()
            .await
            .expect("a Location-less 3xx is handed back as a successful response, not an error");
        server.abort();

        assert_eq!(
            response.status().as_u16(),
            302,
            "precondition: a following client cannot act on a Location-less redirect, so it \
             surfaces the 3xx as the response"
        );

        // The fork's status handler turns any unhandled status into `ServerError`,
        // carrying nothing that distinguishes this from the upload path's refusal.
        let mapped = registry_error(server_error(response.status().as_u16()));
        assert!(
            matches!(mapped, ClientError::UnfollowedRedirect(_)),
            "a malformed redirect must not read as a refused unsafe destination, got {mapped:?}"
        );
    }

    /// The `host[:port]` the plain-HTTP allowance would be written as, derived
    /// from the URL the failed request carried. `Url::port` is `None` on the
    /// scheme default, which is exactly when the allowance is the bare host.
    #[test]
    fn the_allowance_name_is_derived_only_from_an_https_url() {
        let name = |raw: &str| {
            let url = reqwest::Url::parse(raw).expect("valid url");
            https_allowance_name(Some(&url))
        };

        assert_eq!(
            name("https://registry.corp:5000/v2/"),
            Some("registry.corp:5000".into())
        );
        assert_eq!(name("https://registry.corp/v2/"), Some("registry.corp".into()));
        assert_eq!(
            name("https://registry.corp:443/v2/"),
            Some("registry.corp".into()),
            "the default port is not part of the name the allowance is written as"
        );
        assert_eq!(
            name("http://registry.corp:5000/v2/"),
            None,
            "the hint is only correct when TLS is what was attempted"
        );
        assert_eq!(https_allowance_name(None), None);
    }

    /// End to end on a real `reqwest` connect failure: the refusal an operator
    /// actually sees must name the config key and the env var. Loopback only —
    /// the port is one the OS just told us is free, so the connect is refused
    /// locally with no network and no DNS.
    #[tokio::test]
    async fn a_failed_https_connect_names_both_ways_to_allow_plain_http() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .expect("bind a free port")
            .local_addr()
            .expect("local addr")
            .port();

        let wire = reqwest::Client::builder()
            .build()
            .expect("client")
            .get(format!("https://127.0.0.1:{port}/v2/"))
            .send()
            .await
            .expect_err("a connect to a closed port must fail");
        assert!(wire.is_connect(), "precondition: this must be a connect failure");

        let mapped = registry_error(wire.into());
        let rendered = mapped.to_string();

        assert!(
            matches!(mapped, ClientError::RegistryTransient(_)),
            "the bucket must not move — a refused connect is still retryable, got {mapped:?}"
        );
        assert!(
            rendered.contains(&format!("[registries.\"127.0.0.1:{port}\"]")),
            "the refusal must quote the exact config key that would grant it: {rendered}"
        );
        assert!(
            rendered.contains("insecure = true"),
            "the refusal must name the config spelling: {rendered}"
        );
        assert!(
            rendered.contains("OCX_INSECURE_REGISTRIES"),
            "the refusal must name the env spelling too: {rendered}"
        );
    }

    #[tokio::test]
    async fn a_proxy_407_maps_to_a_proxy_refusal_not_a_registry_authentication() {
        let proxy = ocx_test_support::net::serve_canned(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await;
        let wire = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://{proxy}")).expect("proxy url"))
            .build()
            .expect("client")
            .get("https://registry.invalid/v2/")
            .send()
            .await
            .expect_err("the proxy refuses the tunnel");
        let mapped = registry_error(wire.into());
        assert!(matches!(mapped, ClientError::ProxyAuthRefused(_)), "got {mapped:?}");
    }

    /// A peer that accepts the connection and resets it dies after the connect, so the failure is neither a
    /// connect nor a timeout error. A rerun may succeed, so it is transient (75) like a refused connect.
    #[tokio::test]
    async fn a_connection_reset_after_connect_is_a_transient_registry_fault() {
        use ocx_test_support::net::serve_reset;

        let (addr, _seen) = serve_reset().await;
        let wire = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client")
            .post(format!("http://{addr}/v2/test/blobs/uploads/"))
            .body(vec![0_u8; 1024])
            .send()
            .await
            .expect_err("a reset connection must fail the request");
        assert!(!wire.is_connect(), "precondition: the connection was established");

        let mapped = registry_error(wire.into());
        assert!(
            matches!(mapped, ClientError::RegistryTransient(_)),
            "a connection that died after it was established is transient, got {mapped:?}"
        );
    }

    /// The push restart reads the same verdict: a reset upload session is opened again.
    #[tokio::test]
    async fn a_connection_reset_during_a_push_restarts_the_upload() {
        use ocx_test_support::net::serve_reset;

        let (addr, seen) = serve_reset().await;
        let config = super::super::builder::ClientBuilder::new()
            .plain_http_registries(vec![addr.to_string()])
            .config();
        let transport = NativeTransport::new(crate::native::Client::new(config), auth::Auth::default())
            .with_push_retry_backoff(std::time::Duration::from_millis(1));
        let image: crate::native::Reference = format!("{addr}/test/blob:latest").parse().expect("reference");
        let data = vec![7_u8; 1024];
        let digest = {
            use sha2::Digest as _;
            crate::Digest::Sha256(hex::encode(sha2::Sha256::digest(&data)))
        };

        let error = transport
            .push_blob(&image, data, &digest, no_progress())
            .await
            .expect_err("every connection is reset");

        let posts = seen
            .lock()
            .expect("log")
            .iter()
            .filter(|l| l.starts_with("POST"))
            .count();
        assert_eq!(posts, 1 + usize::from(PUSH_RETRY_ATTEMPTS), "{error:?}");
        assert!(matches!(error, ClientError::RegistryTransient(_)), "{error:?}");
    }

    /// A certificate the verifier refuses dies in the connector, the same
    /// place the refused connect above dies -- and the two must part here:
    /// that one stays 75, this one is 69, because no number of re-dials
    /// changes a verifier's verdict, and 75 told `push_blob` to re-dial and a
    /// CI wrapper to retry. Driven through the production transport recipe
    /// against an in-process TLS server presenting a leaf from a root the
    /// client was not seeded with, so the error is the one the transport really
    /// builds (reqwest -> hyper-util connect -> `io::Error` -> rustls), not a
    /// hand-made stand-in. The `assert_untrusted_root` precondition is what
    /// keeps a dead server or a timeout from passing as the refusal.
    ///
    /// Mutation: point the `is_tls_certificate_refusal` arm in `registry_error`
    /// at `RegistryTransient` and this reds.
    #[tokio::test]
    async fn a_refused_certificate_is_a_registry_fault_not_a_transient_one() {
        use ocx_test_support::pki::{TestPki, assert_untrusted_root, error_chain, serve_https};

        let pki = TestPki::mint();
        let addr = serve_https(&pki).await;
        let transport = NativeTransport::new(
            crate::native::Client::new(super::super::builder::ClientBuilder::new().config()),
            auth::Auth::default(),
        );
        let image: crate::native::Reference = format!("{addr}/test/blob:latest").parse().expect("reference");
        let digest = crate::Digest::Sha256("a".repeat(64));

        let error = OciTransport::pull_blob(&transport, &image, &digest)
            .await
            .expect_err("the default root set does not know the minted root");
        let chain = error_chain(&error);
        assert_untrusted_root(&chain);
        assert!(
            matches!(error, ClientError::Registry(_)),
            "a certificate the verifier refused is terminal (69), got {error:?}"
        );
        assert!(
            chain.contains("extra_ca_certs") && chain.contains("OCX_EXTRA_CA_CERTS"),
            "the refusal must name the remedy (review H3): {chain}"
        );
        assert!(
            !chain.contains("insecure = true"),
            "the plain-HTTP hint is the wrong remedy for a refused certificate: {chain}"
        );
    }

    /// An unresolvable `OCX_AUTH_*` reference stops every call that needs credentials before it dials: the
    /// listener below is bound, so a request would be a connection waiting to be accepted.
    #[tokio::test]
    async fn an_unresolvable_reference_is_a_credential_error_and_sends_no_request() {
        use ocx_util::prelude::*;

        let env = ocx_env::overrides::lock();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let address = listener.local_addr().expect("address").to_string();
        let dir = tempfile::tempdir().expect("tempdir");
        env.set_raw(
            format!("OCX_AUTH_{}_TOKEN", address.to_slug()),
            format!("file://{}", dir.path().join("missing-token").display()),
        );
        let transport = NativeTransport::new(
            crate::native::Client::new(super::super::builder::ClientBuilder::new().config()),
            auth::Auth::default(),
        );
        let image: crate::native::Reference = format!("{address}/test/blob:latest").parse().expect("reference");

        let outcomes = [
            (
                "ensure_auth",
                OciTransport::ensure_auth(&transport, &image, crate::RegistryOperation::Pull)
                    .await
                    .err(),
            ),
            (
                "list_tags",
                OciTransport::list_tags(&transport, &image, 10, None).await.err(),
            ),
            (
                "catalog",
                OciTransport::catalog(&transport, &image, 10, None).await.err(),
            ),
            (
                "fetch_manifest_digest",
                OciTransport::fetch_manifest_digest(&transport, &image).await.err(),
            ),
            (
                "pull_manifest_raw",
                OciTransport::pull_manifest_raw(&transport, &image, &[]).await.err(),
            ),
            (
                "delete_manifest",
                OciTransport::delete_manifest(&transport, &image).await.err(),
            ),
            (
                "probe_manifest",
                OciTransport::probe_manifest(&transport, &image).await.err(),
            ),
        ];
        for (call, error) in outcomes {
            assert!(
                matches!(
                    error,
                    Some(ClientError::Credential(auth::AuthError::Reference(
                        ocx_env::ReferenceError::FileUnreadable { .. }
                    )))
                ),
                "{call} must fail with the reference error, got {error:?}"
            );
        }
        let dialled = listener.accept();
        assert!(
            matches!(&dialled, Err(error) if error.kind() == std::io::ErrorKind::WouldBlock),
            "no connection may reach the registry, got {dialled:?}"
        );
    }

    /// Regression tests for issue #157 — `list_tags` errors must distinguish
    /// an authoritative "repository absent" from a transient registry failure
    /// so discover callers can stay fail-safe.
    mod repository_not_found_mapping {
        use super::*;

        #[test]
        fn name_unknown_maps_to_repository_not_found() {
            let mapped =
                repository_not_found_or_registry_error(envelope_error(OciErrorCode::NameUnknown), &reference());
            assert!(
                matches!(&mapped, ClientError::RepositoryNotFound(repo) if repo == "registry.test/mirror/cmake"),
                "expected RepositoryNotFound, got {mapped:?}"
            );
        }

        #[test]
        fn not_found_code_maps_to_repository_not_found() {
            let mapped = repository_not_found_or_registry_error(envelope_error(OciErrorCode::NotFound), &reference());
            assert!(matches!(mapped, ClientError::RepositoryNotFound(_)), "got {mapped:?}");
        }

        #[test]
        fn server_404_maps_to_repository_not_found() {
            let mapped = repository_not_found_or_registry_error(server_error(404), &reference());
            assert!(matches!(mapped, ClientError::RepositoryNotFound(_)), "got {mapped:?}");
        }

        #[test]
        fn server_5xx_is_transient_registry_failure() {
            let mapped = repository_not_found_or_registry_error(server_error(503), &reference());
            assert!(matches!(mapped, ClientError::RegistryTransient(_)), "got {mapped:?}");
        }

        #[test]
        fn rate_limit_envelope_is_transient_registry_failure() {
            let mapped =
                repository_not_found_or_registry_error(envelope_error(OciErrorCode::Toomanyrequests), &reference());
            assert!(matches!(mapped, ClientError::RegistryTransient(_)), "got {mapped:?}");
        }
    }

    /// A tag DELETE's answer decides whether prune converges (already gone), stops for an operator
    /// (the registry will not delete tags) or fails like any other registry call.
    mod delete_mapping {
        use super::*;
        use crate::client::DeleteOutcome;

        fn wire(status: u16, code: OciErrorCode) -> OciDistributionError {
            OciDistributionError::RegistryError {
                status,
                envelope: OciEnvelope {
                    errors: vec![OciError {
                        code,
                        message: String::new(),
                        detail: serde_json::Value::Null,
                    }],
                },
                url: "https://registry.test/v2/mirror/cmake/manifests/4.3.3".to_string(),
            }
        }

        /// A refusal whose body was not an envelope reaches the mapper as a bare status.
        fn bare(status: u16) -> OciDistributionError {
            OciDistributionError::ServerError {
                code: status,
                url: "https://registry.test/v2/mirror/cmake/manifests/4.3.3".to_string(),
                message: String::new(),
            }
        }

        fn map(error: OciDistributionError) -> crate::client::Result<DeleteOutcome> {
            delete_outcome_or_error(Err(error), &reference())
        }

        #[test]
        fn an_accepted_delete_is_deleted() {
            assert_eq!(
                delete_outcome_or_error(Ok(()), &reference()).expect("success maps to Deleted"),
                DeleteOutcome::Deleted
            );
        }

        #[test]
        fn a_404_with_or_without_an_envelope_is_already_absent() {
            for error in [
                wire(404, OciErrorCode::ManifestUnknown),
                wire(404, OciErrorCode::NameUnknown),
                wire(404, OciErrorCode::Unsupported),
                bare(404),
            ] {
                let label = format!("{error:?}");
                assert_eq!(
                    map(error).unwrap_or_else(|e| panic!("{label} must converge, got {e:?}")),
                    DeleteOutcome::AlreadyAbsent,
                    "{label}"
                );
            }
        }

        /// A registry that answers a DELETE in a repository it has never held with 400, not 404.
        #[test]
        fn a_400_name_unknown_is_already_absent() {
            assert_eq!(
                map(wire(400, OciErrorCode::NameUnknown)).expect("must converge"),
                DeleteOutcome::AlreadyAbsent
            );
        }

        #[test]
        fn a_refused_verb_is_delete_unsupported_and_keeps_the_status() {
            for (error, status) in [
                (wire(405, OciErrorCode::Unsupported), 405),
                (bare(405), 405),
                (wire(400, OciErrorCode::Unsupported), 400),
                // A registry that deletes by digest only rejects a tag reference this way.
                (wire(400, OciErrorCode::DigestInvalid), 400),
            ] {
                let label = format!("{error:?}");
                let mapped = map(error).expect_err(&label);
                assert!(
                    matches!(
                        &mapped,
                        ClientError::DeleteUnsupported { registry, status: seen }
                            if registry == "registry.test" && *seen == status
                    ),
                    "{label} must be DeleteUnsupported, got {mapped:?}"
                );
            }
        }

        /// A referenced manifest refused as `DENIED` is a permission answer, not a missing verb.
        #[test]
        fn a_405_denied_keeps_the_existing_mapping() {
            let mapped = map(wire(405, OciErrorCode::Denied)).expect_err("a denial is an error");
            assert!(matches!(mapped, ClientError::Authentication(_)), "got {mapped:?}");
        }

        #[test]
        fn a_bare_400_is_not_a_refused_verb() {
            for error in [bare(400), wire(400, OciErrorCode::NameInvalid)] {
                let label = format!("{error:?}");
                let mapped = map(error).expect_err(&label);
                assert!(
                    matches!(mapped, ClientError::Registry(_)),
                    "{label} must stay a registry fault, got {mapped:?}"
                );
            }
        }

        #[test]
        fn a_401_or_403_is_an_authentication_error() {
            for error in [
                OciDistributionError::UnauthorizedError {
                    url: "https://registry.test/v2/mirror/cmake/manifests/4.3.3".to_string(),
                },
                wire(401, OciErrorCode::Unauthorized),
                wire(403, OciErrorCode::Denied),
                bare(401),
                bare(403),
            ] {
                let label = format!("{error:?}");
                let mapped = map(error).expect_err(&label);
                assert!(
                    matches!(mapped, ClientError::Authentication(_)),
                    "{label} must be Authentication, got {mapped:?}"
                );
            }
        }

        #[test]
        fn a_429_or_503_is_transient() {
            for error in [bare(429), bare(503), wire(429, OciErrorCode::Toomanyrequests)] {
                let label = format!("{error:?}");
                let mapped = map(error).expect_err(&label);
                assert!(
                    matches!(mapped, ClientError::RegistryTransient(_)),
                    "{label} must be transient, got {mapped:?}"
                );
            }
        }

        #[test]
        fn any_other_status_is_a_registry_fault() {
            for error in [bare(500), bare(409), wire(409, OciErrorCode::ManifestInvalid)] {
                let label = format!("{error:?}");
                let mapped = map(error).expect_err(&label);
                assert!(
                    matches!(mapped, ClientError::Registry(_)),
                    "{label} must fall back to Registry, got {mapped:?}"
                );
            }
        }
    }

    /// A manifest GET's miss keeps which code it carried, because only `MANIFEST_UNKNOWN` may drive a
    /// removal.
    mod probe_mapping {
        use super::*;
        use crate::client::{ManifestPresence, NotFoundCode};

        fn wire(code: OciErrorCode) -> OciDistributionError {
            envelope_error(code)
        }

        fn map(result: std::result::Result<String, OciDistributionError>) -> crate::client::Result<ManifestPresence> {
            manifest_presence_or_error(result, &reference())
        }

        fn absent(error: OciDistributionError) -> NotFoundCode {
            let label = format!("{error:?}");
            match map(Err(error)) {
                Ok(ManifestPresence::Absent(code)) => code,
                other => panic!("{label} must be Absent, got {other:?}"),
            }
        }

        #[test]
        fn a_200_is_present_with_its_digest() {
            let digest = format!("sha256:{}", "a".repeat(64));
            assert_eq!(
                map(Ok(digest)).expect("a served manifest is present"),
                ManifestPresence::Present(crate::Digest::Sha256("a".repeat(64)))
            );
        }

        #[test]
        fn a_not_found_code_on_a_status_other_than_404_is_not_a_miss() {
            let mut error = wire(OciErrorCode::ManifestUnknown);
            if let OciDistributionError::RegistryError { status, .. } = &mut error {
                *status = 403;
            }
            let mapped = map(Err(error));
            assert!(
                !matches!(mapped, Ok(ManifestPresence::Absent(_))),
                "a 403 carrying MANIFEST_UNKNOWN must not read as absent, got {mapped:?}"
            );
        }

        /// Only `MANIFEST_UNKNOWN` drives a removal, so an answer carrying both codes must not.
        #[test]
        fn name_unknown_wins_over_manifest_unknown() {
            let mut error = wire(OciErrorCode::ManifestUnknown);
            if let OciDistributionError::RegistryError { envelope, .. } = &mut error {
                envelope.errors.push(OciError {
                    code: OciErrorCode::NameUnknown,
                    message: String::new(),
                    detail: serde_json::Value::Null,
                });
            }
            assert_eq!(absent(error), NotFoundCode::NameUnknown);
        }

        #[test]
        fn manifest_unknown_is_kept() {
            assert_eq!(
                absent(wire(OciErrorCode::ManifestUnknown)),
                NotFoundCode::ManifestUnknown
            );
        }

        #[test]
        fn name_unknown_is_kept() {
            assert_eq!(absent(wire(OciErrorCode::NameUnknown)), NotFoundCode::NameUnknown);
        }

        #[test]
        fn a_404_without_an_envelope_is_unspecified() {
            assert_eq!(absent(server_error(404)), NotFoundCode::Unspecified);
            assert_eq!(
                absent(OciDistributionError::ImageManifestNotFoundError(
                    "registry.test/mirror/cmake:4.3.3".to_string()
                )),
                NotFoundCode::Unspecified
            );
        }

        /// A generic `NOT_FOUND` names neither of the two codes a removal decision reads.
        #[test]
        fn a_404_carrying_another_code_is_unspecified() {
            assert_eq!(absent(wire(OciErrorCode::NotFound)), NotFoundCode::Unspecified);
        }

        #[test]
        fn a_failure_that_is_not_a_miss_stays_an_error() {
            let unavailable = map(Err(server_error(503))).expect_err("a 503 is not a miss");
            assert!(
                matches!(unavailable, ClientError::RegistryTransient(_)),
                "got {unavailable:?}"
            );

            let denied = map(Err(OciDistributionError::UnauthorizedError {
                url: "https://registry.test/v2/mirror/cmake/manifests/4.3.3".to_string(),
            }))
            .expect_err("a 401 is not a miss");
            assert!(matches!(denied, ClientError::Authentication(_)), "got {denied:?}");
        }
    }

    /// The fetch path folds every not-found flavour into `ManifestNotFound`; keeping the code for a
    /// probe must not change what those callers see.
    mod manifest_not_found_mapping {
        use super::*;

        #[test]
        fn every_not_found_flavour_still_folds_to_manifest_not_found() {
            for error in [
                envelope_error(OciErrorCode::ManifestUnknown),
                envelope_error(OciErrorCode::NameUnknown),
                envelope_error(OciErrorCode::NotFound),
                server_error(404),
                OciDistributionError::ImageManifestNotFoundError("registry.test/mirror/cmake:4.3.3".to_string()),
            ] {
                let label = format!("{error:?}");
                let mapped = manifest_not_found_or_registry_error(error, &reference());
                assert!(
                    matches!(&mapped, ClientError::ManifestNotFound(image) if image == "registry.test/mirror/cmake:4.3.3"),
                    "{label} must stay ManifestNotFound, got {mapped:?}"
                );
            }
        }

        #[test]
        fn a_failure_that_is_not_a_miss_is_not_manifest_not_found() {
            let mapped = manifest_not_found_or_registry_error(server_error(503), &reference());
            assert!(matches!(mapped, ClientError::RegistryTransient(_)), "got {mapped:?}");
        }
    }

    /// Regression tests for issue #194 — `list_referrers` must distinguish a
    /// registry that lacks the OCI 1.1 Referrers API (404 on the endpoint)
    /// from a subject with zero referrers (200, empty `manifests`), and from
    /// a transient registry failure.
    mod referrers_unsupported_mapping {
        use super::*;
        use oci_client::errors::{OciDistributionError, OciEnvelope, OciError, OciErrorCode};

        fn reference() -> crate::native::Reference {
            crate::native::Reference::try_from("registry.test/mirror/cmake:4.3.3").expect("valid reference")
        }

        fn envelope_error(code: OciErrorCode) -> OciDistributionError {
            OciDistributionError::RegistryError {
                status: 404,
                envelope: OciEnvelope {
                    errors: vec![OciError {
                        code,
                        message: String::new(),
                        detail: serde_json::Value::Null,
                    }],
                },
                url: "https://registry.test/v2/mirror/cmake/referrers/sha256:1111".to_string(),
            }
        }

        #[test]
        fn server_404_maps_to_referrers_unsupported() {
            let error = OciDistributionError::ServerError {
                code: 404,
                url: "https://registry.test/v2/mirror/cmake/referrers/sha256:1111".to_string(),
                message: "not found".to_string(),
            };
            let mapped = referrers_unsupported_or_registry_error(error, &reference());
            assert!(
                matches!(&mapped, ClientError::ReferrersUnsupported { registry } if registry == "registry.test"),
                "expected ReferrersUnsupported, got {mapped:?}"
            );
        }

        #[test]
        fn envelope_not_found_maps_to_referrers_unsupported() {
            let mapped =
                referrers_unsupported_or_registry_error(envelope_error(OciErrorCode::NameUnknown), &reference());
            assert!(
                matches!(mapped, ClientError::ReferrersUnsupported { .. }),
                "got {mapped:?}"
            );
        }

        #[test]
        fn server_5xx_stays_registry_error() {
            let error = OciDistributionError::ServerError {
                code: 503,
                url: "https://registry.test/v2/mirror/cmake/referrers/sha256:1111".to_string(),
                message: "service unavailable".to_string(),
            };
            let mapped = referrers_unsupported_or_registry_error(error, &reference());
            assert!(matches!(mapped, ClientError::Registry(_)), "got {mapped:?}");
        }

        #[test]
        fn rate_limit_envelope_stays_registry_error() {
            let mapped =
                referrers_unsupported_or_registry_error(envelope_error(OciErrorCode::Toomanyrequests), &reference());
            assert!(matches!(mapped, ClientError::Registry(_)), "got {mapped:?}");
        }
    }

    /// Unit tests for [`filter_and_convert_referrers`] — the client-side
    /// `artifactType` filter that must apply regardless of whether the
    /// registry honored the server-side query filter (OCI spec §"Listing
    /// Referrers": servers MAY ignore `?artifactType=`).
    mod referrer_filtering {
        use super::*;

        fn entry(digest: &str, artifact_type: Option<&str>) -> oci_client::manifest::ImageIndexEntry {
            oci_client::manifest::ImageIndexEntry {
                media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                digest: digest.to_string(),
                size: 123,
                platform: None,
                artifact_type: artifact_type.map(str::to_string),
                annotations: None,
            }
        }

        #[test]
        fn no_filter_passes_all_entries_through() {
            let entries = vec![
                entry("sha256:aaa", Some("application/vnd.ocx.signature")),
                entry("sha256:bbb", None),
            ];
            let result = filter_and_convert_referrers(entries, None);
            assert_eq!(result.len(), 2);
            assert_eq!(result[0].digest, "sha256:aaa");
            assert_eq!(result[1].digest, "sha256:bbb");
        }

        #[test]
        fn filter_keeps_only_matching_artifact_type() {
            let entries = vec![
                entry("sha256:aaa", Some("application/vnd.ocx.signature")),
                entry("sha256:bbb", Some("application/vnd.ocx.sbom")),
                entry("sha256:ccc", None),
            ];
            let result = filter_and_convert_referrers(entries, Some("application/vnd.ocx.signature"));
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].digest, "sha256:aaa");
        }

        #[test]
        fn filter_with_no_matches_returns_empty() {
            let entries = vec![entry("sha256:aaa", Some("application/vnd.ocx.sbom"))];
            let result = filter_and_convert_referrers(entries, Some("application/vnd.ocx.signature"));
            assert!(result.is_empty());
        }

        #[test]
        fn empty_manifests_returns_empty_vec_not_error() {
            // A 200 response with an empty `manifests` array means "subject
            // exists, zero referrers" — must be `Ok(vec![])`, never an error.
            let result = filter_and_convert_referrers(vec![], None);
            assert!(result.is_empty());
        }
    }

    /// Bug 12: a genuine 401/403 (surfaced by `oci_client` as
    /// `AuthenticationFailure` / `UnauthorizedError`, never `RequestError`) is a
    /// credentials failure — stays `Authentication` (exit 80).
    #[test]
    fn genuine_auth_rejection_stays_authentication() {
        let failure = OciDistributionError::AuthenticationFailure("bad token".to_string());
        assert!(
            matches!(registry_error(failure), ClientError::Authentication(_)),
            "AuthenticationFailure must classify as Authentication"
        );
        let unauthorized = OciDistributionError::UnauthorizedError {
            url: "https://registry.test/v2/".to_string(),
        };
        assert!(
            matches!(registry_error(unauthorized), ClientError::Authentication(_)),
            "UnauthorizedError must classify as Authentication"
        );
    }

    /// The push path never sees an enveloped 401/403: `extract_location_header`
    /// turns every non-`202` into a bare `ServerError`, so a chunk `PATCH`
    /// rejected for credentials arrives as `ServerError { code: 401 }`. Reading
    /// only the envelope shape would classify it as a plain registry failure
    /// and hand a 69 to a caller whose credentials are the actual problem.
    #[test]
    fn server_401_and_403_are_authentication() {
        for code in [401u16, 403] {
            let mapped = registry_error(server_error(code));
            assert!(
                matches!(mapped, ClientError::Authentication(_)),
                "a {code} answer must classify as Authentication, got {mapped:?}"
            );
        }
    }

    /// `DENIED` is the enveloped form of "your credentials do not cover this",
    /// and the envelope check runs before the rate-limit one: under retry the
    /// costs are asymmetric — retrying a denial burns the budget and can trip
    /// an account lockout, while surfacing a rate limit as an auth failure only
    /// misnames a wait.
    #[test]
    fn denied_envelope_is_authentication() {
        let mapped = registry_error(envelope_error(OciErrorCode::Denied));
        assert!(
            matches!(mapped, ClientError::Authentication(_)),
            "a DENIED envelope must classify as Authentication, got {mapped:?}"
        );
    }

    /// Bug 15: a token-endpoint 5xx / 408 / 429 (tagged `ServerError` in the patched
    /// `authenticate`) is never a credentials failure — it is transient
    /// (`RegistryTransient` → 75). An unparseable token body is neither: it
    /// falls to the catch-all `Registry` (69), which is what proves the
    /// catch-all still exists after the classification table grew.
    #[test]
    fn token_service_faults_are_never_authentication() {
        for code in [503u16, 429, 408] {
            let mapped = registry_error(server_error(code));
            assert!(
                matches!(mapped, ClientError::RegistryTransient(_)),
                "token-service {code} must classify as RegistryTransient, got {mapped:?}"
            );
        }
        let decode = OciDistributionError::RegistryTokenDecodeError("bad json".to_string());
        let mapped = registry_error(decode);
        assert!(
            matches!(mapped, ClientError::Registry(_)),
            "an unparseable token body must fall through to Registry, got {mapped:?}"
        );
    }

    /// Bug 12 root cause: a connection-refused auth ping (the registry never
    /// answered) must NOT classify as `Authentication` (80). It is transient
    /// (`RegistryTransient` → 75): nothing about the credentials was ever
    /// tested, and the same command may succeed once the host is reachable.
    /// Port 1 on loopback is closed, so the connect fails immediately and
    /// deterministically.
    #[tokio::test]
    async fn connect_refused_auth_ping_is_transient_not_authentication() {
        let transport = NativeTransport::new(
            crate::native::Client::new(crate::native::ClientConfig::default()),
            crate::auth::Auth::new(),
        );
        let reference = crate::native::Reference::try_from("127.0.0.1:1/ocx/probe:latest").expect("valid reference");
        let result = transport.authenticate(&reference, crate::RegistryOperation::Pull).await;
        assert!(
            matches!(result, Err(ClientError::RegistryTransient(_))),
            "a refused connection must be RegistryTransient (TempFail/75), got {result:?}"
        );
    }

    /// Drives `progress_body_stream` to completion, returning the yielded frames
    /// and the cumulative progress values reported along the way.
    async fn collect_push_frames_and_progress(blob: Vec<u8>) -> (Vec<Bytes>, Vec<u64>) {
        let reports = Arc::new(Mutex::new(Vec::<u64>::new()));
        let reports_clone = Arc::clone(&reports);
        let on_progress: ProgressFn = Arc::new(move |n| reports_clone.lock().unwrap().push(n));

        let frames: Vec<Bytes> = progress_body_stream(std::io::Cursor::new(Bytes::from(blob)), on_progress)
            .map(|frame| frame.expect("Cursor-backed frames never error"))
            .collect()
            .await;

        let reports = reports.lock().unwrap().clone();
        (frames, reports)
    }

    /// Concatenates streamed frames back into a single buffer.
    fn reassemble(frames: &[Bytes]) -> Vec<u8> {
        frames.iter().flat_map(|frame| frame.iter().copied()).collect()
    }

    /// Streamed-push progress wiring (the push-side mirror of the `ProgressReader`
    /// unit test): the `Cursor → ProgressReader → ReaderStream` pipeline that
    /// `do_push_blob` hands to `push_blob_stream` must report cumulative bytes on
    /// each frame — strictly increasing across frames, ending exactly at the blob
    /// size — and must forward the blob bytes unchanged.
    #[tokio::test]
    async fn streamed_push_progress_is_cumulative_and_reaches_total() {
        // Larger than UPLOAD_FRAME_SIZE so the stream yields several frames.
        let blob: Vec<u8> = (0..300 * 1024).map(|byte| byte as u8).collect();
        let total = blob.len() as u64;

        let (frames, reports) = collect_push_frames_and_progress(blob.clone()).await;

        assert_eq!(
            reassemble(&frames),
            blob,
            "streamed frames must reassemble to the original blob"
        );
        assert!(
            reports.len() > 1,
            "a >128 KiB blob must produce multiple progress callbacks, got {}",
            reports.len()
        );
        for window in reports.windows(2) {
            assert!(
                window[1] > window[0],
                "progress must be strictly increasing across frames: {reports:?}"
            );
        }
        assert_eq!(
            *reports.last().unwrap(),
            total,
            "final progress callback must equal the blob size"
        );
    }

    /// A blob smaller than one frame (the common case for OCX config / README /
    /// patch layers) must still stream unchanged and report a single cumulative
    /// callback equal to the blob size.
    #[tokio::test]
    async fn streamed_push_sub_frame_blob_reports_total_once() {
        let blob: Vec<u8> = (0..1000u32).map(|byte| byte as u8).collect();
        let total = blob.len() as u64;

        let (frames, reports) = collect_push_frames_and_progress(blob.clone()).await;

        assert_eq!(reassemble(&frames), blob, "sub-frame blob must reassemble unchanged");
        assert_eq!(
            reports,
            vec![total],
            "a blob smaller than one frame must report exactly one callback equal to total"
        );
    }

    /// A zero-length blob yields no frames, so `progress_body_stream` fires no
    /// callbacks — this is why `do_push_blob` re-fires `on_progress(total)` after a
    /// successful push, to still signal completion for an empty blob.
    #[tokio::test]
    async fn streamed_push_empty_blob_yields_no_frames_or_progress() {
        let (frames, reports) = collect_push_frames_and_progress(Vec::new()).await;

        assert!(
            frames.is_empty(),
            "empty blob must yield no frames, got {}",
            frames.len()
        );
        assert!(
            reports.is_empty(),
            "empty blob must fire no progress callbacks, got {reports:?}"
        );
    }

    /// Creates a chunked progress stream that mirrors the pre-streaming
    /// `do_push_blob` upload logic (progress reports lag one chunk behind the
    /// yielded chunk). Retained as a standalone regression witness for the
    /// conservative-reporting invariant, independent of the streamed push path.
    ///
    /// Returns the progress reports collector and the byte stream.
    fn make_progress_stream(
        data: Bytes,
        chunk_size: usize,
    ) -> (
        Arc<Mutex<Vec<u64>>>,
        impl futures::Stream<Item = std::result::Result<Bytes, std::io::Error>>,
    ) {
        let total = data.len() as u64;
        let chunk_count = (total as usize).div_ceil(chunk_size);
        let reports = Arc::new(Mutex::new(Vec::new()));
        let reports_clone = Arc::clone(&reports);
        let progress: Arc<dyn Fn(u64) + Send + Sync> = Arc::new(move |n| {
            reports_clone.lock().unwrap().push(n);
        });
        let progress_stream = stream::unfold((0usize, 0u64), move |(index, confirmed)| {
            if index >= chunk_count {
                return std::future::ready(None);
            }
            let start = index * chunk_size;
            let end = ((index + 1) * chunk_size).min(total as usize);
            let chunk = data.slice(start..end);
            progress(confirmed);
            let confirmed = confirmed + chunk.len() as u64;
            std::future::ready(Some((Ok::<_, std::io::Error>(chunk), (index + 1, confirmed))))
        });
        (reports, progress_stream)
    }

    /// Replicates the chunking + progress stream from `do_push_blob` and verifies
    /// that progress reports lag behind yielded chunks (conservative reporting).
    #[tokio::test]
    async fn upload_progress_stream_reports_confirmed_bytes() {
        let (reports, progress_stream) = make_progress_stream(Bytes::from(vec![0u8; 100]), 30);

        // Consume the stream (simulates push_blob_stream polling).
        let collected: Vec<Bytes> = progress_stream.map(|r| r.unwrap()).collect().await;

        let reports = reports.lock().unwrap();

        // 100 bytes / 30-byte chunks = 4 chunks (30, 30, 30, 10).
        assert_eq!(collected.len(), 4);
        assert_eq!(collected[0].len(), 30);
        assert_eq!(collected[1].len(), 30);
        assert_eq!(collected[2].len(), 30);
        assert_eq!(collected[3].len(), 10);

        // Progress reports are conservative: each report reflects bytes from
        // previously consumed chunks, not the chunk being yielded.
        assert_eq!(reports.len(), 4);
        assert_eq!(reports[0], 0); // yielding chunk[0], nothing confirmed yet
        assert_eq!(reports[1], 30); // yielding chunk[1], chunk[0] confirmed
        assert_eq!(reports[2], 60); // yielding chunk[2], chunks[0-1] confirmed
        assert_eq!(reports[3], 90); // yielding chunk[3], chunks[0-2] confirmed
        // After stream completes, caller adds on_progress(total=100).
    }

    #[tokio::test]
    async fn upload_chunking_single_chunk() {
        let (reports, progress_stream) = make_progress_stream(Bytes::from(vec![0u8; 10]), 1024);

        let collected: Vec<Bytes> = progress_stream.map(|r| r.unwrap()).collect().await;

        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].len(), 10);

        let reports = reports.lock().unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0], 0); // nothing confirmed when yielding the only chunk
    }

    /// The response-shape split, pinned end to end: a manifest request answered
    /// with a login portal exits 65 (the bytes were wrong, rerunning changes
    /// nothing), not 69 (the registry is unavailable). Before the fork read the
    /// content type this arrived as a digest mismatch; before this arm it fell
    /// to the catch-all and exited 69.
    #[test]
    fn an_html_manifest_response_classifies_as_a_data_error() {
        let mapped = registry_error(OciDistributionError::UnexpectedContentType {
            content_type: "text/html; charset=utf-8".to_string(),
            url: "https://portal.example.com/login".to_string(),
        });

        assert!(matches!(mapped, ClientError::NotAManifest(_)), "got {mapped:?}");
        // The `{:#}` chain render `anyhow` would give, written out: this crate
        // carries no `anyhow` edge, not even a dev one, and
        // `workspace_structure::anyhow_only_in_cli_runtime` permits exactly two
        // libraries to. Widening that list to buy one `format!` would trade a
        // standing guard for a one-off.
        let rendered = {
            let mut chain = vec![mapped.to_string()];
            let mut cause = std::error::Error::source(&mapped);
            while let Some(current) = cause {
                chain.push(current.to_string());
                cause = current.source();
            }
            chain.join(": ")
        };
        assert!(
            rendered.contains("text/html") && rendered.contains("portal.example.com"),
            "the chain must name what arrived and where from, got: {rendered}"
        );
    }

    /// The wire told us the bytes are not what they claimed to be. That is a
    /// data fault (65) -- rerunning fetches the same wrong bytes -- where the
    /// catch-all's 69 tells a retry wrapper the opposite.
    #[test]
    fn a_wire_digest_mismatch_maps_to_digest_mismatch() {
        use oci_client::errors::DigestError as WireDigestError;

        let mapped = registry_error(OciDistributionError::DigestError(WireDigestError::VerificationError {
            expected: format!("sha256:{}", "a".repeat(64)),
            actual: format!("sha256:{}", "b".repeat(64)),
        }));

        let ClientError::DigestMismatch { expected, actual } = &mapped else {
            panic!("expected DigestMismatch, got {mapped:?}");
        };
        assert_eq!(expected, &format!("sha256:{}", "a".repeat(64)));
        assert_eq!(actual, &format!("sha256:{}", "b".repeat(64)));
    }

    /// The other half of the split: a digest header naming an algorithm we
    /// cannot compute is a bad answer, not corrupted content, so it stays a
    /// registry failure. Pinning both directions is what keeps the arm from
    /// widening to every `DigestError` on the next edit.
    #[test]
    fn an_unusable_digest_header_stays_a_registry_failure() {
        use oci_client::errors::DigestError as WireDigestError;

        let mapped = registry_error(OciDistributionError::DigestError(
            WireDigestError::UnsupportedAlgorithm("md5".to_string()),
        ));

        assert!(matches!(mapped, ClientError::Registry(_)), "got {mapped:?}");
    }

    /// A file-backed body must be byte-identical to the in-memory one, and must
    /// stay replayable: `do_push_blob`'s transient-failure path restarts the whole
    /// blob, so `stream()` is called again on the same `BlobBody` and the second
    /// body has to carry the same bytes as the first. A source consumed by its
    /// first read would upload a truncated blob on the retry and only fail later,
    /// at the registry's digest check.
    #[tokio::test]
    async fn file_backed_body_streams_the_same_bytes_as_memory_and_replays() {
        // Larger than one frame, so the equality is over a real multi-frame stream
        // rather than a single chunk that any source shape would get right.
        let blob: Vec<u8> = (0..(UPLOAD_FRAME_SIZE * 2 + 7)).map(|i| (i % 251) as u8).collect();

        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("layer.bin");
        std::fs::write(&path, &blob).expect("write blob");

        let memory = BlobBody::Memory(Bytes::from(blob.clone()));
        let file = BlobBody::File {
            path: path.clone(),
            size: blob.len() as u64,
        };
        assert_eq!(memory.size(), file.size());

        async fn drain(body: &BlobBody) -> Vec<u8> {
            let frames: Vec<Bytes> = body
                .stream(no_progress())
                .await
                .expect("open body")
                .map(|frame| frame.expect("frames never error here"))
                .collect()
                .await;
            reassemble(&frames)
        }

        assert_eq!(drain(&memory).await, blob, "in-memory body");
        assert_eq!(drain(&file).await, blob, "first file-backed attempt");
        assert_eq!(drain(&file).await, blob, "restarted file-backed attempt");
    }

    /// The buffered fallback reads the whole blob back, so a file-backed body has
    /// to materialize the same bytes the streamed path would have sent.
    #[tokio::test]
    async fn file_backed_body_reads_back_the_whole_blob() {
        let blob: Vec<u8> = (0..5000).map(|i| (i % 97) as u8).collect();
        let directory = tempfile::tempdir().expect("tempdir");
        let path = directory.path().join("layer.bin");
        std::fs::write(&path, &blob).expect("write blob");

        let body = BlobBody::File {
            path,
            size: blob.len() as u64,
        };
        assert_eq!(body.read_all().await.expect("read back"), Bytes::from(blob));
    }

    /// Serves `body` once per connection with an honest `Content-Length`, from a loopback listener.
    async fn serve_body(body: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("addr").to_string();
        let server = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let body = body.clone();
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut chunk = [0_u8; 512];
                    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => request.extend_from_slice(&chunk[..read]),
                        }
                    }
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.oci.image.manifest.v1+json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        (address, server)
    }

    /// The cap is `>`, not `>=`: a body of exactly the cap and one under it are read whole, one over is refused.
    #[tokio::test]
    async fn a_manifest_body_at_or_under_the_cap_is_returned_and_one_over_is_refused() {
        const CAP: usize = 1024;
        for (len, over) in [(CAP - 1, false), (CAP, false), (CAP + 1, true)] {
            let (address, server) = serve_body(vec![b' '; len]).await;
            let mut config = super::super::builder::ClientBuilder::new().config();
            config.protocol = crate::native::ClientProtocol::HttpsExcept(vec![address.clone()]);
            let transport = NativeTransport::new(crate::native::Client::new(config), auth::Auth::default());
            let image: crate::native::Reference = format!("{address}/test/doc:latest").parse().expect("reference");

            let outcome = OciTransport::pull_manifest_raw_capped(&transport, &image, &[], CAP).await;
            server.abort();

            match (outcome, over) {
                (Ok(crate::client::CappedManifest::Body(bytes, _)), false) => assert_eq!(bytes.len(), len),
                (Ok(crate::client::CappedManifest::OverCap { observed }), true) => assert_eq!(observed, CAP + 1),
                (other, _) => panic!("len {len}: got {other:?}"),
            }
        }
    }

    /// A registry that streams a manifest past the cap is cut off at the cap: the declared length is refused
    /// before a read and an undeclared (chunked) body is counted, so neither buffers more than `cap + 1`.
    #[tokio::test]
    async fn a_hostile_manifest_body_is_refused_without_buffering_past_the_cap() {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        for chunked in [false, true] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let address = listener.local_addr().expect("addr").to_string();
            let written = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let served = written.clone();
            let server = tokio::spawn(async move {
                while let Ok((mut socket, _)) = listener.accept().await {
                    let served = served.clone();
                    tokio::spawn(async move {
                        let mut request = Vec::new();
                        let mut chunk = [0_u8; 512];
                        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                            match socket.read(&mut chunk).await {
                                Ok(0) | Err(_) => return,
                                Ok(read) => request.extend_from_slice(&chunk[..read]),
                            }
                        }
                        let framing = if chunked {
                            "Transfer-Encoding: chunked".to_string()
                        } else {
                            format!("Content-Length: {}", 64_u64 * 1024 * 1024 * 1024)
                        };
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.oci.image.manifest.v1+json\r\n{framing}\r\n\r\n"
                        );
                        if socket.write_all(head.as_bytes()).await.is_err() {
                            return;
                        }
                        let block = vec![b'a'; 4096];
                        let framed = if chunked {
                            let mut piece = format!("{:x}\r\n", block.len()).into_bytes();
                            piece.extend_from_slice(&block);
                            piece.extend_from_slice(b"\r\n");
                            piece
                        } else {
                            block
                        };
                        // Unbounded unless the client hangs up; the kernel buffers bound what is written first.
                        while served.load(std::sync::atomic::Ordering::Relaxed) < 1 << 28 {
                            if socket.write_all(&framed).await.is_err() {
                                return;
                            }
                            served.fetch_add(framed.len() as u64, std::sync::atomic::Ordering::Relaxed);
                        }
                    });
                }
            });

            let mut config = super::super::builder::ClientBuilder::new().config();
            config.protocol = crate::native::ClientProtocol::HttpsExcept(vec![address.clone()]);
            let transport = NativeTransport::new(crate::native::Client::new(config), auth::Auth::default());
            let image: crate::native::Reference = format!("{address}/test/doc:latest").parse().expect("reference");

            let outcome = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                OciTransport::pull_manifest_raw_capped(&transport, &image, &[], 1024),
            )
            .await
            .expect("the capped read must stop, not drain the stream");
            server.abort();

            assert!(
                matches!(outcome, Ok(crate::client::CappedManifest::OverCap { .. })),
                "chunked={chunked}: got {outcome:?}"
            );
            let sent = written.load(std::sync::atomic::Ordering::Relaxed);
            assert!(
                sent < 16 * 1024 * 1024,
                "chunked={chunked}: the server was allowed to write {sent} bytes"
            );
        }
    }
}
