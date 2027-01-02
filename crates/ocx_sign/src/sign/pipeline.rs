// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Sign pipeline — the push-side state machine: bundle referrer and/or `.sig` cosign tag
//! (`adr_oci_referrers_signing_v1.md` § Amendment 10).

use std::future::Future;
use std::pin::Pin;

use url::Url;

use super::error::{SignError, SignErrorKind};
use super::oidc::TokenProvider;
use super::signer::{Signer, SignerIdentity};
use crate::attest::COSIGN_SIGN_PREDICATE_TYPE;
use crate::attest::statement;
use crate::sign::bundle::BUNDLE_V03_MEDIA_TYPE;
use crate::sign::format::SignatureFormat;
use crate::sign::referrers::{
    ExistingSignature, IdentityProbe, ReferrerPayload, find_bundle_referrer, map_client_error, push_referrer,
    referrers_capability,
};
use crate::sign::simplesigning_write;
use crate::sign::state::SigningStatePaths;
use crate::simplesigning::SimpleSigningClaim;
use ocx_oci::client::error::ClientError;
use ocx_oci::client::{Client, OciTransport};
use ocx_oci::media_type::{SUBJECT_MANIFEST_TYPES, manifest_media_type};
use ocx_oci::referrer::manifest::{bundle_annotations, bundle_created, bundle_now};
use ocx_oci::referrer::media_types::{BUNDLE_CONTENT_DSSE, SIGSTORE_BUNDLE_V03};
use ocx_oci::resolve_target::{ResolveTargetError, ResolvedSubject, SignTarget};
use ocx_oci::ssrf::DialPolicy;
use ocx_oci::{Descriptor, Digest, PackageRef, Platform, native};

/// A caller-supplied subject resolution, shared by the sign and attest pipelines.
///
/// Its error type is [`SignErrorKind`], so every refusal keeps its sign exit code.
pub type SubjectResolver<'a> = dyn Fn(
        &'a PackageRef,
        Option<&'a Platform>,
    ) -> Pin<Box<dyn Future<Output = Result<ResolvedSubject, SignErrorKind>> + Send + 'a>>
    + Send
    + Sync
    + 'a;

/// Context passed into [`SignPipeline::run`] — all external dependencies.
pub struct SignContext<'a> {
    /// Target identifier (`registry/repo:tag[@digest]`).
    pub identifier: &'a PackageRef,
    /// Narrowing selector; `None` acts on whatever the reference resolved to.
    /// The rule is [`resolve_sign_target`](ocx_oci::resolve_target::resolve_sign_target)'s.
    pub platform: Option<&'a Platform>,
    /// Signer producing the cryptographic bundle.
    pub signer: &'a dyn Signer,
    pub token_provider: &'a dyn TokenProvider,
    /// When true, bypass the referrers-capability cache.
    pub no_cache: bool,
    /// The dial-site SSRF floor for this run's logical registry.
    pub dial: DialPolicy<'a>,
    /// Resolves `identifier` and follows the index-indirection pointer.
    ///
    /// Boxed, not borrowed: `'a` in argument position makes `SignContext<'a>` invariant.
    pub resolve: Box<SubjectResolver<'a>>,
    /// Fulcio URL (validated at the CLI boundary).
    pub fulcio_url: &'a Url,
    /// Rekor URL (validated at the CLI boundary).
    pub rekor_url: &'a Url,
    /// Owns the referrers-capability cache.
    pub state: SigningStatePaths,
    /// Which wire shape(s) to write; each is an independent signature with its own certificate and Rekor entry.
    pub format: SignatureFormat,
}

/// Result emitted by a sign pipeline run.
///
/// Best-effort per leg, not atomic: the caller takes the exit code from [`Self::first_failure`].
pub struct SignResult {
    pub subject_digest: Digest,
    /// Per-format outcome, in write order. Never empty.
    pub legs: Vec<SignatureLeg>,
    /// Cert SAN (the OIDC subject), from the first leg that succeeded.
    pub certificate_identity: String,
    pub certificate_oidc_issuer: String,
    /// Which key model produced the signature(s).
    pub key_backend: ocx_trust::key_ref::KeyBackendKind,
    /// The signing key's cosign hint, in key mode only.
    pub public_key_hint: Option<String>,
    /// The Rekor log index of the first successful leg; `None` is legal under a key.
    pub transparency_log_index: Option<u64>,
}

impl SignResult {
    /// The first leg that failed, if any — the run's exit-code source.
    #[must_use]
    pub fn first_failure(&self) -> Option<&SignErrorKind> {
        self.legs.iter().find_map(|leg| leg.outcome.as_ref().err())
    }
}

/// One wire shape's outcome.
pub struct SignatureLeg {
    pub format: SignatureFormat,
    pub outcome: Result<LegDigests, SignErrorKind>,
}

/// The two addresses a written signature occupies.
#[derive(Debug)]
pub struct LegDigests {
    /// The payload blob: the Sigstore bundle, the simplesigning claim, or the `.att` DSSE envelope.
    pub payload_digest: Digest,
    /// The manifest the payload hangs from: the referrer, or the `.sig`/`.att` cosign tag.
    pub manifest_digest: Digest,
}

/// The identity facts a report reads, from the first leg that succeeded.
#[derive(Clone)]
struct SignedIdentity {
    certificate_identity: String,
    certificate_oidc_issuer: String,
    key_backend: ocx_trust::key_ref::KeyBackendKind,
    public_key_hint: Option<String>,
    transparency_log_index: Option<u64>,
}

impl SignedIdentity {
    /// The report facts for a leg skipped because `existing` already carries this identity.
    fn existing(existing: &ExistingSignature) -> Self {
        let (certificate_identity, certificate_oidc_issuer, key_backend, public_key_hint) = match &existing.identity {
            SignerIdentity::Keyless {
                certificate_identity,
                certificate_oidc_issuer,
            } => (
                certificate_identity.clone(),
                certificate_oidc_issuer.clone(),
                ocx_trust::key_ref::KeyBackendKind::Keyless,
                None,
            ),
            SignerIdentity::Key {
                public_key_hint,
                key_backend,
            } => (
                String::new(),
                String::new(),
                *key_backend,
                Some(public_key_hint.clone()),
            ),
        };
        Self {
            certificate_identity,
            certificate_oidc_issuer,
            key_backend,
            public_key_hint,
            transparency_log_index: existing.transparency_log_index,
        }
    }
}

impl Default for SignedIdentity {
    /// By hand: a `Default` on `KeyBackendKind` would let an unpopulated report claim `keyless`.
    fn default() -> Self {
        Self {
            certificate_identity: String::new(),
            certificate_oidc_issuer: String::new(),
            key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
            public_key_hint: None,
            transparency_log_index: None,
        }
    }
}

/// The SAN of a PEM leaf, via the verify side's extractor so sign and verify cannot disagree.
fn identity_from_pem(pem: &str) -> Option<String> {
    parse_leaf(pem).and_then(|leaf| crate::verify::identity::subject_identity(&leaf))
}

fn issuer_from_pem(pem: &str) -> Option<String> {
    parse_leaf(pem).and_then(|leaf| crate::verify::identity::oidc_issuer(&leaf))
}

fn parse_leaf(pem: &str) -> Option<x509_cert::Certificate> {
    use x509_cert::der::DecodePem as _;
    x509_cert::Certificate::from_pem(pem.as_bytes()).ok()
}

/// Apply the SSRF floor to exactly the Sigstore endpoints `signer` will dial; shared with attest.
pub(crate) async fn guard_dialed_endpoints(
    trusted: &[String],
    signer: &dyn Signer,
    fulcio_url: &Url,
    rekor_url: &Url,
) -> Result<(), SignErrorKind> {
    let endpoints = [
        (signer.requires_identity_token(), fulcio_url, "--fulcio-url"),
        (signer.uploads_to_transparency_log(), rekor_url, "--rekor-url"),
    ];
    for (dialed, url, flag) in endpoints {
        if !dialed {
            continue;
        }
        ocx_oci::endpoint::resolve_sigstore_url(url, trusted)
            .await
            .map_err(|error| SignErrorKind::InvalidEndpointUrl {
                endpoint: flag.into(),
                reason: ocx_oci::endpoint::UrlRejection::from(error),
            })?;
    }
    Ok(())
}

/// Decide what a sign or attest run acts on, given `Index::fetch_manifest(.., Resolve)`'s answer.
///
/// # Errors
///
/// [`SignErrorKind::TargetNotFound`], [`SignErrorKind::TargetNotAnIndex`], or
/// [`SignErrorKind::SubjectDigestUnsupported`] for a non-sha256 subject.
pub fn sign_target_from_resolution(
    resolved: Option<&(Digest, ocx_oci::Manifest)>,
    platform: Option<&Platform>,
) -> Result<SignTarget, SignErrorKind> {
    let Some((resolved_digest, manifest)) = resolved else {
        return Err(SignErrorKind::TargetNotFound {
            platform: Platform::display_or_any(platform),
            available: Vec::new(),
        });
    };
    let target = SignTarget::from_resolved(resolved_digest, manifest, platform).map_err(map_resolve_target_error)?;
    // The sha256 floor lives here, not in `resolve_sign_target`: verify shares that and must read any algorithm.
    let algorithm = target.subject_digest.algorithm();
    if algorithm != ocx_oci::Algorithm::Sha256 {
        return Err(SignErrorKind::SubjectDigestUnsupported {
            algorithm: algorithm.prefix().to_owned(),
        });
    }
    Ok(target)
}

/// Map the shared `--platform` decision's refusals into the sign taxonomy.
pub(crate) fn map_resolve_target_error(error: ResolveTargetError) -> SignErrorKind {
    match error {
        ResolveTargetError::NotAnIndex { platform } => SignErrorKind::TargetNotAnIndex { platform },
        ResolveTargetError::PlatformNotFound { platform, available } => {
            SignErrorKind::TargetNotFound { platform, available }
        }
        ResolveTargetError::AmbiguousPlatform { platform } => SignErrorKind::TargetNotFound {
            platform,
            available: Vec::new(),
        },
        ResolveTargetError::FeatureMismatch {
            host_features,
            available,
        } => SignErrorKind::FeatureMismatch {
            host_features,
            available,
        },
    }
}

/// Sign pipeline entry point.
pub struct SignPipeline;

impl SignPipeline {
    /// Run the push-side sign state machine.
    pub async fn run(client: &Client, ctx: SignContext<'_>) -> Result<SignResult, SignError> {
        let identifier = ctx.identifier.clone();
        Self::run_inner(client, ctx)
            .await
            .map_err(|kind| SignError::new(identifier, kind))
    }

    async fn run_inner(client: &Client, ctx: SignContext<'_>) -> Result<SignResult, SignErrorKind> {
        // Only dialed endpoints: guarding one never contacted fails an air-gapped key-mode sign on DNS.
        guard_dialed_endpoints(ctx.dial.trusted_hosts, ctx.signer, ctx.fulcio_url, ctx.rekor_url).await?;

        let transport = client.transport();
        // Every transport call below targets `physical`, not the logical name.
        let ResolvedSubject {
            target: SignTarget { subject_digest, .. },
            physical,
            ..
        } = (ctx.resolve)(ctx.identifier, ctx.platform).await?;
        let resolved = ctx.identifier.clone_with_digest(subject_digest.clone());
        // Fail-closed dial guard: the upstream floor tolerates DNS failure and the shared client has no SSRF resolver (CWE-918).
        ocx_oci::ssrf::guard_physical_dial(&ctx.dial, &resolved, &physical)
            .await
            .map_err(|error| SignErrorKind::ForbiddenRegistryTarget {
                reason: error.to_string(),
            })?;
        // Reads may hit a mirror; the push must reach the canonical host, as mirrors are read-only.
        let read_image = client.transport_reference(&physical);
        let write_image = client.transport_write_reference(&physical);

        // Digest-only: a `repo:tag@digest` reference keys a different registry path and 404s.
        let subject_ref = read_image.clone_with_digest(subject_digest.to_string());
        let (subject_bytes, served_digest) = transport
            .pull_manifest_raw(&subject_ref, SUBJECT_MANIFEST_TYPES)
            .await
            .map_err(map_client_error)?;
        // Bind the mirror-served bytes to the resolved digest, or a wrong `size` yields a signature strict verifiers reject.
        if Digest::try_from(served_digest.as_str()).ok().as_ref() != Some(&subject_digest) {
            return Err(map_client_error(ClientError::DigestMismatch {
                expected: subject_digest.to_string(),
                actual: served_digest,
            }));
        }

        let subject_media_type = manifest_media_type(&subject_bytes).ok_or_else(|| {
            map_client_error(ClientError::InvalidManifest(
                "subject manifest is not a JSON object with a signable media type".to_string(),
            ))
        })?;

        // Probe the PUSH host: a mirror's referrers support says nothing about the upstream's.
        let referrers_support =
            referrers_capability(transport, &write_image, &subject_digest, &ctx.state, ctx.no_cache).await?;

        let token = match ctx.signer.requires_identity_token() {
            true => Some(ctx.token_provider.acquire("sigstore").await?),
            false => None,
        };

        // Best-effort per leg: hiding a landed leg behind the other's failure leaves the operator re-signing it.
        let subject_descriptor = Descriptor {
            media_type: subject_media_type,
            digest: subject_digest.to_string(),
            size: subject_bytes.len() as i64,
            ..Descriptor::default()
        };
        let mut legs = Vec::new();
        let mut identity = None;
        let mut probe = IdentityProbe::new(ctx.signer, token.as_ref(), ctx.fulcio_url);

        if ctx.format.writes_bundle() {
            let outcome = Self::write_bundle_leg(
                transport,
                &ctx,
                &write_image,
                &physical,
                &subject_digest,
                subject_descriptor.clone(),
                token.as_ref(),
                referrers_support,
                &mut probe,
            )
            .await;
            if let Ok((digests, signed)) = &outcome {
                let _ = digests;
                identity.get_or_insert_with(|| signed.clone());
            }
            legs.push(SignatureLeg {
                format: SignatureFormat::Bundle,
                outcome: outcome.map(|(digests, _)| digests),
            });
        }

        if ctx.format.writes_simplesigning() {
            let outcome = Self::write_simplesigning_leg(
                transport,
                &ctx,
                &write_image,
                &physical,
                &subject_digest,
                token.as_ref(),
                &mut probe,
            )
            .await;
            if let Ok((_, signed)) = &outcome {
                identity.get_or_insert_with(|| signed.clone());
            }
            legs.push(SignatureLeg {
                format: SignatureFormat::Simplesigning,
                outcome: outcome.map(|(digests, _)| digests),
            });
        }

        if legs.iter().all(|leg| leg.outcome.is_err()) {
            let first = legs
                .into_iter()
                .find_map(|leg| leg.outcome.err())
                .unwrap_or_else(|| SignErrorKind::Internal("no signature format was selected".into()));
            return Err(first);
        }

        let identity = identity.unwrap_or_default();
        Ok(SignResult {
            subject_digest,
            legs,
            certificate_identity: identity.certificate_identity,
            certificate_oidc_issuer: identity.certificate_oidc_issuer,
            key_backend: identity.key_backend,
            public_key_hint: identity.public_key_hint,
            transparency_log_index: identity.transparency_log_index,
        })
    }

    /// The `bundle` leg: a cosign-shaped DSSE image signature published as an OCI referrer.
    #[allow(clippy::too_many_arguments)]
    async fn write_bundle_leg(
        transport: &dyn OciTransport,
        ctx: &SignContext<'_>,
        write_image: &native::Reference,
        physical: &ocx_oci::OciIdentifier,
        subject_digest: &Digest,
        subject_descriptor: Descriptor,
        token: Option<&crate::sign::OidcToken>,
        referrers_support: ocx_oci::referrer::capability::ReferrersSupport,
        probe: &mut IdentityProbe<'_>,
    ) -> Result<(LegDigests, SignedIdentity), SignErrorKind> {
        // Before signing: a re-dispatched release must not stack one more referrer per run (#701).
        if let Some(existing) = find_bundle_referrer(
            transport,
            write_image,
            subject_digest,
            COSIGN_SIGN_PREDICATE_TYPE,
            None,
            probe,
        )
        .await?
        {
            let signed = SignedIdentity::existing(&existing);
            return Ok((existing.digests, signed));
        }
        // cosign v3 wraps the digest in a DSSE Statement (empty predicate), not a `messageSignature`.
        let statement = statement::build_image_signature(physical.repository(), subject_digest);
        let statement_bytes = serde_json::to_vec(&statement).map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        let bundle = ctx
            .signer
            .sign_dsse(&statement_bytes, token, ctx.fulcio_url, ctx.rekor_url)
            .await?;

        // Byte-for-byte cosign v3.1.1's annotations (`test/tests/fixtures/golden/keyless_referrer_manifest.json`).
        let annotations = bundle_annotations(
            &bundle_created(bundle_now()),
            BUNDLE_CONTENT_DSSE,
            COSIGN_SIGN_PREDICATE_TYPE,
        );
        let payload = ReferrerPayload {
            digest: bundle.digest.clone(),
            bytes: bundle.bytes,
            media_type: BUNDLE_V03_MEDIA_TYPE,
            artifact_type: SIGSTORE_BUNDLE_V03,
        };
        let (manifest_digest, _descriptor) = push_referrer(
            transport,
            write_image,
            subject_digest,
            subject_descriptor,
            payload,
            Some(annotations),
            referrers_support,
        )
        .await?;

        Ok((
            LegDigests {
                payload_digest: bundle.digest,
                manifest_digest,
            },
            SignedIdentity {
                certificate_identity: bundle.certificate_identity,
                certificate_oidc_issuer: bundle.certificate_oidc_issuer,
                key_backend: bundle.key_backend,
                public_key_hint: bundle.public_key_hint,
                transparency_log_index: bundle.transparency_log_index,
            },
        ))
    }

    /// The `simplesigning` leg: a second signature, over the claim bytes, in a `.sig` cosign tag.
    async fn write_simplesigning_leg(
        transport: &dyn OciTransport,
        ctx: &SignContext<'_>,
        write_image: &native::Reference,
        physical: &ocx_oci::OciIdentifier,
        subject_digest: &Digest,
        token: Option<&crate::sign::OidcToken>,
        probe: &mut IdentityProbe<'_>,
    ) -> Result<(LegDigests, SignedIdentity), SignErrorKind> {
        let docker_reference = format!("{}/{}", physical.registry(), physical.repository());
        let claim = SimpleSigningClaim::new(docker_reference, subject_digest);
        // The one producer of the signed bytes; the layer's SHA-256 is their address.
        let payload = claim
            .to_signing_bytes()
            .map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        let payload_digest = ocx_oci::Algorithm::Sha256.hash(&payload);
        if let Some(existing) = simplesigning_write::find_signed_layer(
            transport,
            write_image,
            subject_digest,
            crate::verify::CosignTagKind::Signature,
            Some(&payload_digest),
            None,
            probe,
        )
        .await?
        {
            let signed = SignedIdentity::existing(&existing);
            return Ok((existing.digests, signed));
        }

        let signed = ctx
            .signer
            .sign_blob(&payload, token, ctx.fulcio_url, ctx.rekor_url)
            .await?;
        let layer = simplesigning_write::CosignTagLayer::signature(payload, &signed);
        let manifest_digest = simplesigning_write::append_layer(transport, write_image, subject_digest, &layer).await?;

        Ok((
            LegDigests {
                payload_digest,
                manifest_digest,
            },
            SignedIdentity {
                certificate_identity: signed
                    .certificate_pem
                    .as_deref()
                    .and_then(identity_from_pem)
                    .unwrap_or_default(),
                certificate_oidc_issuer: signed
                    .certificate_pem
                    .as_deref()
                    .and_then(issuer_from_pem)
                    .unwrap_or_default(),
                key_backend: signed.key_backend,
                public_key_hint: signed.public_key_hint,
                transparency_log_index: signed.transparency_log_index,
            },
        ))
    }
}

#[cfg(test)]
mod platform_narrowing_tests {
    //! WP1: `--platform` is a narrowing modifier, not a required selector.
    //!
    //! `resolve_target.rs` owns the rule and tests it against a candidate list
    //! handed to it directly. What is untested there — and is the whole of what
    //! this pipeline seam adds — is the step before: turning a resolved
    //! `Manifest` into that candidate list, and turning the rule's refusals into
    //! this side's error kinds. A bug in either is invisible to `resolve_target`'s
    //! own suite, so each row below drives the seam end to end.

    use super::*;
    use ocx_oci::{INDEX_SCHEMA_VERSION, ImageIndex, ImageIndexEntry, ImageManifest, OCI_IMAGE_MEDIA_TYPE};

    fn digest(byte: u8) -> Digest {
        Digest::Sha256(format!("{byte:064x}"))
    }

    fn platform(value: &str) -> Platform {
        value.parse::<Platform>().expect("test platform parses")
    }

    /// A child descriptor naming `os/arch`, the shape a real image index holds.
    fn child(os: native::Os, architecture: native::Arch, byte: u8) -> ImageIndexEntry {
        ImageIndexEntry {
            digest: digest(byte).to_string(),
            media_type: OCI_IMAGE_MEDIA_TYPE.to_string(),
            size: 1,
            platform: Some(native::Platform {
                os,
                architecture,
                variant: None,
                features: None,
                os_version: None,
                os_features: None,
            }),
            artifact_type: None,
            annotations: None,
        }
    }

    /// A resolution onto a bare image manifest — the shape a test picks when
    /// the axis under test is what the reference RESOLVED to, not how it was
    /// written.
    fn bare_manifest() -> (Digest, ocx_oci::Manifest) {
        (digest(0xaa), ocx_oci::Manifest::Image(ImageManifest::default()))
    }

    /// The two-child index every `image_index()` test resolves to, as a bare
    /// manifest — so a supplied resolution can carry the same shape the index
    /// would have answered with.
    fn image_index_manifest() -> ocx_oci::Manifest {
        ocx_oci::Manifest::ImageIndex(ImageIndex {
            schema_version: INDEX_SCHEMA_VERSION,
            media_type: Some(ocx_oci::OCI_IMAGE_INDEX_MEDIA_TYPE.to_string()),
            artifact_type: None,
            manifests: vec![
                child(native::Os::Linux, native::Arch::Amd64, 0x01),
                child(native::Os::Linux, native::Arch::ARM64, 0x02),
            ],
            annotations: None,
        })
    }

    /// The same two-child index, as a resolution.
    fn image_index() -> (Digest, ocx_oci::Manifest) {
        (digest(0xaa), image_index_manifest())
    }

    /// A sha384 digest. 96 hex characters, and a perfectly legal OCI address —
    /// which is the point: nothing stops an index author from publishing one.
    fn sha384(byte: u8) -> Digest {
        Digest::Sha384(format!("{byte:096x}"))
    }

    /// A resolution onto an index whose one `linux/arm64` child is addressed by
    /// `child_digest`.
    fn index_listing(child_digest: &Digest) -> (Digest, ocx_oci::Manifest) {
        let mut entry = child(native::Os::Linux, native::Arch::ARM64, 0x02);
        entry.digest = child_digest.to_string();
        (
            digest(0xaa),
            ocx_oci::Manifest::ImageIndex(ImageIndex {
                schema_version: INDEX_SCHEMA_VERSION,
                media_type: Some(ocx_oci::OCI_IMAGE_INDEX_MEDIA_TYPE.to_string()),
                artifact_type: None,
                manifests: vec![entry],
                annotations: None,
            }),
        )
    }

    /// **A subject OCX cannot address in a cosign artifact is refused here**,
    /// at resolution, before a blob, a cosign tag or a Rekor entry exists.
    ///
    /// `--platform` is what makes this reachable with nothing hand-written: the
    /// child descriptor's algorithm is the index author's choice, and nothing
    /// between here and the write narrowed it. The digest then travelled
    /// verbatim into both artifacts, each of which fails later and worse — the
    /// cosign tag was spelled with 96 hex characters and read back with 64
    /// (exit 79 `no_signatures_found`, for a signature OCX had just written),
    /// and the in-toto Statement carried a DigestSet `binds_subject` refuses,
    /// discovered only after a permanent transparency-log entry was burned.
    ///
    /// The sha256 control comes first, through the same helper: without it a
    /// resolution broken in some unrelated way would refuse vacuously.
    #[test]
    fn a_non_sha256_subject_is_refused_before_anything_is_written() {
        // The control narrows through `--platform` too, so it exercises the
        // same child-selection path the refusal takes; a control that only
        // signed the index would leave that path unproven in the green half.
        let accepted = sign_target_from_resolution(Some(&index_listing(&digest(0x02))), Some(&platform("linux/arm64")))
            .expect("a sha256 child is signable");
        assert_eq!(accepted.subject_digest, digest(0x02));
        assert_eq!(accepted.subject_digest.algorithm(), ocx_oci::Algorithm::Sha256);

        let narrowed = sign_target_from_resolution(Some(&index_listing(&sha384(0x02))), Some(&platform("linux/arm64")))
            .expect_err("cosign addresses its subject by sha256 alone");
        assert!(
            matches!(&narrowed, SignErrorKind::SubjectDigestUnsupported { algorithm } if algorithm == "sha384"),
            "expected SubjectDigestUnsupported naming sha384, got {narrowed:?}",
        );

        // The flagless path too: `--platform` is only the cheapest way in, not
        // the only one. A reference resolving straight onto a sha384 manifest
        // is the same refusal.
        let bare = (sha384(0xaa), ocx_oci::Manifest::Image(ImageManifest::default()));
        let _resolved = sign_target_from_resolution(Some(&bare), None)
            .expect_err("the resolved object is the subject, and it is sha384");
    }

    /// The absent flag on a BARE MANIFEST: sign what resolved.
    #[test]
    fn no_platform_against_a_bare_manifest_acts_on_the_resolved_object() {
        let target =
            sign_target_from_resolution(Some(&bare_manifest()), None).expect("a bare manifest needs no narrowing");
        assert_eq!(target.subject_digest, digest(0xaa));
        assert_eq!(target.enclosing_index, None);
    }

    /// The absent flag on an INDEX: sign the index itself, not a child. This is
    /// the row `--platform required` made unreachable, and the one cosign's
    /// multi-platform tag signature lives on.
    #[test]
    fn no_platform_against_an_index_signs_the_index_itself() {
        let target = sign_target_from_resolution(Some(&image_index()), None).expect("an index is a legal subject");
        assert_eq!(
            target.subject_digest,
            digest(0xaa),
            "the subject must be the index digest, never a child's"
        );
        assert_eq!(target.enclosing_index, None);
    }

    /// The present flag on an INDEX: narrow to that child.
    #[test]
    fn a_platform_against_an_index_narrows_to_that_child() {
        let target =
            sign_target_from_resolution(Some(&image_index()), Some(&platform("linux/arm64"))).expect("arm64 is listed");
        assert_eq!(target.subject_digest, digest(0x02));
        assert_eq!(target.enclosing_index, Some(digest(0xaa)));
    }

    /// The present flag on a BARE MANIFEST: refused, with a kind of its own.
    ///
    /// The slug is byte-identical to verify's for the same refusal, and the
    /// exit code is 79 — the same code `--platform typo` already produced, so a
    /// `case $?` contract is untouched while the word tells the two apart.
    #[test]
    fn a_platform_against_a_bare_manifest_is_refused_as_not_an_index() {
        let error = sign_target_from_resolution(Some(&bare_manifest()), Some(&platform("linux/amd64")))
            .expect_err("there is nothing to narrow into");
        assert!(
            matches!(&error, SignErrorKind::TargetNotAnIndex { platform } if platform == "linux/amd64"),
            "expected TargetNotAnIndex, got {error:?}"
        );
    }

    /// A platform the index does not list keeps the pre-existing answer:
    /// `target_not_found`, exit 79. Nothing about widening the flag may
    /// reclassify a plain typo.
    #[test]
    fn a_platform_the_index_does_not_list_is_still_target_not_found() {
        let _error = sign_target_from_resolution(Some(&image_index()), Some(&platform("windows/amd64")))
            .expect_err("windows is not listed");
    }

    /// A reference that resolves to nothing reports the platform it was asked
    /// for, and `any` when it was asked for none — the label must not render as
    /// an empty tail.
    #[test]
    fn an_unresolvable_reference_labels_the_absent_platform_as_any() {
        let error = sign_target_from_resolution(None, None).expect_err("nothing resolved");
        assert!(
            matches!(&error, SignErrorKind::TargetNotFound { platform, .. } if platform == "any"),
            "expected the `any` label, got {error:?}"
        );
        let named = sign_target_from_resolution(None, Some(&platform("linux/amd64"))).expect_err("nothing resolved");
        assert!(
            matches!(&named, SignErrorKind::TargetNotFound { platform, .. } if platform == "linux/amd64"),
            "expected the requested platform, got {named:?}"
        );
    }

    /// `FeatureMismatch` and a `PlatformNotFound` carrying a list map one to one, lists intact.
    #[test]
    fn map_resolve_target_error_carries_the_platform_lists() {
        let available = vec![platform("linux/amd64+libc.musl")];
        let mapped = map_resolve_target_error(ResolveTargetError::FeatureMismatch {
            host_features: vec!["libc.glibc".into()],
            available: available.clone(),
        });
        assert!(
            matches!(&mapped, SignErrorKind::FeatureMismatch { host_features, available: listed }
                if host_features == &["libc.glibc".to_owned()] && listed == &available),
            "expected FeatureMismatch with its lists, got {mapped:?}"
        );
        let mapped = map_resolve_target_error(ResolveTargetError::PlatformNotFound {
            platform: "windows/amd64".into(),
            available: available.clone(),
        });
        assert!(
            matches!(&mapped, SignErrorKind::TargetNotFound { platform, available: listed }
                if platform == "windows/amd64" && listed == &available),
            "expected TargetNotFound with its list, got {mapped:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use ocx_oci::OCI_IMAGE_MEDIA_TYPE;
    use ocx_oci::native;
    use ocx_oci::referrer::capability::ReferrersApiCapability;
    use ocx_oci::testing::RecordingTransport;

    #[test]
    fn map_client_error_preserves_referrers_unsupported() {
        let mapped = map_client_error(ClientError::ReferrersUnsupported {
            registry: "example.com".to_string(),
        });
        assert!(matches!(mapped, SignErrorKind::ReferrersUnsupported));
    }

    #[test]
    fn map_client_error_wraps_other_errors_as_internal() {
        let mapped = map_client_error(ClientError::InvalidManifest("bad".to_string()));
        assert!(matches!(mapped, SignErrorKind::Internal(_)));
    }

    #[test]
    fn map_client_error_keeps_invalid_image_index_internal_and_still_exits_65() {
        // The sign taxonomy has no exit-65 kind whose message fits a registry-side
        // malformed image index (`RekorSetMalformed` would blame the transparency
        // log), so the kind stays `Internal` -- but the exit code must not: the
        // wrapped `ClientError` classifies itself as `DataError`, and
        // `SignError::classify` deferring on `Internal` is what lets it through.
        let index: ocx_oci::ImageIndex =
            serde_json::from_slice(br#"{"schemaVersion":1,"manifests":[]}"#).expect("image index json");
        let invalid = ocx_oci::manifest::validate_image_index(&index).expect_err("schemaVersion 1 is refused");
        let kind = map_client_error(ClientError::InvalidImageIndex(invalid));
        assert!(matches!(kind, SignErrorKind::Internal(_)));
    }

    // ── Index indirection: transport traffic follows the PHYSICAL registry ──

    /// SHA-256 the indirecting test index reports as the subject digest.
    fn indirection_subject_digest() -> Digest {
        ocx_oci::Algorithm::Sha256.hash(b"indirected subject manifest")
    }

    /// The resolution the indirecting fixture stands for: the logical name
    /// resolves to a bare image manifest at `indirection_subject_digest()`, and
    /// the subject rewrites onto a DIFFERENT physical registry — the
    /// `index.ocx.sh` shape (`ocx.sh/<ns>/<pkg>` pointing at
    /// `oci://8.8.8.8/<org>/<repo>`) reduced to what the pipeline consumes.
    ///
    /// An `IndexImpl` double stood here until inversion 1.9 took the index off
    /// the pipeline; the answer it produced is unchanged, and it now arrives
    /// through the seam the caller supplies.
    fn indirecting_resolver<'a>(physical: PackageRef) -> Box<SubjectResolver<'a>> {
        Box::new(move |_identifier, platform| {
            let physical = ocx_oci::OciIdentifier::passthrough(&physical);
            Box::pin(async move {
                let resolved = (
                    indirection_subject_digest(),
                    ocx_oci::Manifest::Image(ocx_oci::ImageManifest::default()),
                );
                let target = sign_target_from_resolution(Some(&resolved), platform)?;
                Ok(ResolvedSubject {
                    target,
                    index_members: Vec::new(),
                    physical,
                })
            })
        })
    }

    /// Owns the borrows a [`DialPolicy`] needs. Every unit test here runs with
    /// no `insecure` host and no `trusted_hosts` entry — what an unconfigured
    /// registry looks like, and what the `IndexImpl` doubles these fixtures
    /// used to hand the pipeline.
    struct TestDial(std::sync::Arc<ocx_oci::ssrf::ProxyRules>);

    impl TestDial {
        fn new() -> Self {
            Self(ocx_oci::ssrf::proxy_rules())
        }

        fn policy(&self) -> DialPolicy<'_> {
            DialPolicy {
                insecure_hosts: &[],
                trusted_hosts: &[],
                rules: &self.0,
            }
        }
    }

    /// The shared recording transport, configured the way this pipeline needs
    /// it: a registry that claims the subject digest the indirecting index
    /// resolved, and whose `sha256-`-prefixed doors (the referrers fallback
    /// index and the cosign tag) are empty until sign writes them.
    fn recording_transport() -> RecordingTransport {
        RecordingTransport::default()
            .serving_subject_digest(indirection_subject_digest().to_string())
            .absent_cosign_tags()
    }

    /// The cosign tag a rival writer clobbers ours with: a well-formed
    /// simplesigning manifest carrying someone else's signature layer.
    fn rival_cosign_tag() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 2,
            "mediaType": OCI_IMAGE_MEDIA_TYPE,
            "config": {
                "mediaType": "application/vnd.oci.empty.v1+json",
                "digest": ocx_oci::referrer::media_types::EMPTY_CONFIG_DIGEST,
                "size": 2,
            },
            "layers": [{
                "mediaType": ocx_oci::referrer::media_types::SIMPLESIGNING_MEDIA_TYPE,
                "digest": format!("sha256:{}", "cc".repeat(32)),
                "size": 9,
                "annotations": { "dev.cosignproject.cosign/signature": "cml2YWw=" },
            }],
        }))
        .expect("rival manifest")
    }

    /// Build an unsigned JWT (`header.payload.sig`) whose payload is `claims`.
    fn jwt_with_payload(claims: &serde_json::Value) -> String {
        use base64::Engine as _;
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims.to_string());
        format!("eyJhbGciOiJFUzI1NiJ9.{payload}.sig")
    }

    struct FixedTokenProvider;

    #[async_trait::async_trait]
    impl TokenProvider for FixedTokenProvider {
        async fn acquire(&self, _: &str) -> Result<super::super::oidc::OidcToken, SignErrorKind> {
            Ok(super::super::oidc::OidcToken::new(jwt_with_payload(
                &serde_json::json!({ "sub": "me@example.com", "iss": "https://issuer.example" }),
            )))
        }
    }

    /// Records the statement bytes it was asked to sign, so a test can assert
    /// the DSSE payload's shape rather than merely that signing happened.
    #[derive(Clone, Default)]
    struct FixedSigner {
        statement: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>,
        blob_payload: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>,
        /// What `identity` answers; `None` is a signer that cannot tell.
        identity: Option<SignerIdentity>,
        /// The bundle `sign_dsse` returns instead of the opaque stand-in.
        bundle: Option<Vec<u8>>,
    }

    #[async_trait::async_trait]
    impl Signer for FixedSigner {
        async fn identity(
            &self,
            _: Option<&super::super::oidc::OidcToken>,
            _: &Url,
        ) -> Result<Option<SignerIdentity>, SignErrorKind> {
            Ok(self.identity.clone())
        }

        async fn sign_blob(
            &self,
            payload: &[u8],
            _: Option<&super::super::oidc::OidcToken>,
            _: &Url,
            _: &Url,
        ) -> Result<crate::sign::SignedBlob, SignErrorKind> {
            // Records the claim bytes, so a test can assert what was signed
            // rather than merely that signing happened.
            *self.blob_payload.lock().expect("payload lock") = Some(payload.to_vec());
            Ok(crate::sign::SignedBlob {
                signature: b"test-signature".to_vec(),
                certificate_pem: Some("-----BEGIN CERTIFICATE-----\ntest\n-----END CERTIFICATE-----\n".to_string()),
                chain_pem: None,
                rekor_bundle: Some(r#"{"SignedEntryTimestamp":"c2V0"}"#.to_string()),
                transparency_log_index: Some(7),
                key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
                public_key_hint: None,
            })
        }

        async fn sign_dsse(
            &self,
            statement_bytes: &[u8],
            _: Option<&super::super::oidc::OidcToken>,
            _: &Url,
            _: &Url,
        ) -> Result<crate::sign::bundle::SignedBundle, SignErrorKind> {
            // Records what it was handed, so a test can assert the pipeline
            // signed an in-toto Statement rather than a bare digest.
            *self.statement.lock().expect("statement lock") = Some(statement_bytes.to_vec());
            let bytes = self
                .bundle
                .clone()
                .unwrap_or_else(|| br#"{"mediaType":"test-bundle"}"#.to_vec());
            let digest = ocx_oci::Algorithm::Sha256.hash(&bytes);
            Ok(crate::sign::bundle::SignedBundle {
                key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
                public_key_hint: None,
                transparency_log_index: Some(1),
                bytes,
                digest,
                certificate_identity: "me@example.com".to_string(),
                certificate_oidc_issuer: "https://issuer.example".to_string(),
                envelope_json: br#"{"payloadType":"application/vnd.in-toto+json"}"#.to_vec(),
                certificate_pem: None,
                rekor_bundle: None,
            })
        }

        fn signer_kind(&self) -> &'static str {
            "test-fixed"
        }
    }

    /// Drive a full sign run against the recording transport for the logical
    /// name `ocx.sh/acme/tool:1.0`, indirected to the physical
    /// `8.8.8.8/acme/tool:1.0`. Returns the `"<method>:<registry>"` log plus the
    /// state dir, so a caller can read back the persisted capability record.
    /// Panics if the run does not complete.
    async fn run_recorded_sign(mirrors: ocx_oci::client::MirrorMap) -> (Vec<String>, tempfile::TempDir) {
        let (result, calls, temp, _signer) = drive_sign(mirrors, recording_transport()).await;
        if let Err(error) = result {
            panic!("sign must complete against the recording transport: {error}");
        }
        (calls, temp)
    }

    /// The run itself, with the transport injectable and the outcome returned
    /// rather than asserted — so a test can drive a failing sign.
    async fn drive_sign(
        mirrors: ocx_oci::client::MirrorMap,
        transport: RecordingTransport,
    ) -> (
        Result<SignResult, SignError>,
        Vec<String>,
        tempfile::TempDir,
        FixedSigner,
    ) {
        // A public IP literal, not a name: the pipeline now resolves the physical
        // host before dialing it (dial-site SSRF guard), and an IP literal resolves
        // locally -- a DNS name here would make this unit test open a socket.
        drive_sign_at("8.8.8.8/acme/tool:1.0", mirrors, transport, SignatureFormat::Bundle).await
    }

    /// `drive_sign` with the physical registry the index rewrites to made an
    /// argument, so a test can point the indirection at a forbidden target.
    async fn drive_sign_at(
        physical: &str,
        mirrors: ocx_oci::client::MirrorMap,
        transport: RecordingTransport,
        format: SignatureFormat,
    ) -> (
        Result<SignResult, SignError>,
        Vec<String>,
        tempfile::TempDir,
        FixedSigner,
    ) {
        drive_sign_with(physical, mirrors, transport, format, FixedSigner::default()).await
    }

    /// `drive_sign_at` with the signer injected.
    async fn drive_sign_with(
        physical: &str,
        mirrors: ocx_oci::client::MirrorMap,
        transport: RecordingTransport,
        format: SignatureFormat,
        signer: FixedSigner,
    ) -> (
        Result<SignResult, SignError>,
        Vec<String>,
        tempfile::TempDir,
        FixedSigner,
    ) {
        let logical = PackageRef::parse("ocx.sh/acme/tool:1.0").expect("logical identifier");
        let physical = PackageRef::parse(physical).expect("physical identifier");

        let mut client = Client::with_transport(Box::new(transport.clone()));
        client.set_mirrors(mirrors);
        let temp = tempfile::TempDir::new().expect("state dir");
        let state = SigningStatePaths::new(temp.path());
        // Loopback rather than a `.example` name: the pipeline's dial-time SSRF
        // guard resolves the endpoint before use, and a documentation domain does
        // not resolve -- which would make this unit test depend on DNS. Loopback is
        // also what a real local stack looks like.
        let fulcio_url = Url::parse("http://127.0.0.1:5555").expect("fulcio url");
        let rekor_url = Url::parse("http://127.0.0.1:3000").expect("rekor url");
        // `None`, not `Some(Platform::any())`: `IndirectingIndex` resolves to a
        // bare image manifest, and under the narrowing rule a platform against
        // a bare manifest is `TargetNotAnIndex`. Signing whatever resolved is
        // what this fixture is about.
        let token_provider = FixedTokenProvider;
        // Declared last so they drop first: `SignContext<'a>` is invariant in
        // `'a` (the resolver takes `&'a PackageRef`), so `'a` is pinned to the
        // resolver's own region and must end before anything it borrows does.
        let dial = TestDial::new();
        let resolve = indirecting_resolver(physical);

        let result = SignPipeline::run(
            &client,
            SignContext {
                format,
                identifier: &logical,
                platform: None,
                signer: &signer,
                token_provider: &token_provider,
                no_cache: true,
                dial: dial.policy(),
                resolve,
                fulcio_url: &fulcio_url,
                rekor_url: &rekor_url,
                state,
            },
        )
        .await;
        (result, transport.calls(), temp, signer)
    }

    /// An image index, which a registry enforcing `Accept` serves only when the request names the index type.
    const INDEX_SUBJECT: &[u8] =
        br#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[]}"#;

    #[tokio::test]
    async fn signing_an_image_index_subject_works_where_accept_is_enforced_and_names_the_index_type() {
        let transport = recording_transport()
            .enforcing_accept()
            .serving_subject_manifest(INDEX_SUBJECT);
        let (result, _calls, _temp, _signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), transport.clone()).await;
        if let Err(error) = result {
            panic!("an index subject must sign where Accept is enforced: {error}");
        }
        assert_eq!(
            transport.pushed_referrer()["subject"]["mediaType"],
            ocx_oci::OCI_IMAGE_INDEX_MEDIA_TYPE,
            "the signed subject descriptor must carry the fetched manifest's media type",
        );
    }

    #[tokio::test]
    async fn signing_refuses_a_subject_that_is_not_json_before_anything_is_pushed() {
        let transport = recording_transport().serving_subject_manifest(b"not a manifest");
        let (result, _calls, _temp, _signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), transport.clone()).await;
        let error = result.err().expect("an unreadable subject must be refused");
        assert!(
            matches!(&error.kind, SignErrorKind::Internal(inner)
                if matches!(inner.downcast_ref::<ClientError>(), Some(ClientError::InvalidManifest(_)))),
            "{:?}",
            error.kind
        );
    }

    #[tokio::test]
    async fn signing_refuses_a_subject_declaring_a_media_type_outside_the_signable_list() {
        let transport = recording_transport()
            .serving_subject_manifest(br#"{"schemaVersion":2,"mediaType":"application/vnd.example.other+json"}"#);
        let (result, _calls, _temp, _signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), transport.clone()).await;
        let error = result.err().expect("an unsignable declared type must be refused");
        assert!(
            matches!(&error.kind, SignErrorKind::Internal(inner)
                if matches!(inner.downcast_ref::<ClientError>(), Some(ClientError::InvalidManifest(_)))),
            "{:?}",
            error.kind
        );
    }

    // ── Re-signing under the same identity is idempotent ──

    const GOLDEN_KEYLESS_BUNDLE: &str = include_str!("../../../../test/tests/fixtures/golden/keyless_bundle.json");

    /// The SAN and issuer of the golden keyless leaf.
    fn golden_identity() -> SignerIdentity {
        SignerIdentity::Keyless {
            certificate_identity: "ocx-test@example.com".to_string(),
            certificate_oidc_issuer: "http://dex:5556/dex".to_string(),
        }
    }

    fn signer_as(identity: SignerIdentity) -> FixedSigner {
        FixedSigner {
            identity: Some(identity),
            bundle: Some(GOLDEN_KEYLESS_BUNDLE.as_bytes().to_vec()),
            ..FixedSigner::default()
        }
    }

    /// Sign once under the golden identity, then again against a registry holding what the first run pushed.
    async fn sign_twice(second: FixedSigner) -> (SignResult, SignResult, RecordingTransport, FixedSigner) {
        let physical = "8.8.8.8/acme/tool:1.0";
        let first_transport = recording_transport();
        let (first, _, _first_temp, _) = drive_sign_with(
            physical,
            ocx_oci::client::MirrorMap::default(),
            first_transport.clone(),
            SignatureFormat::Bundle,
            signer_as(golden_identity()),
        )
        .await;
        let first = first.expect("the first sign completes");
        let [pushed] = first_transport
            .referrer_manifests()
            .try_into()
            .expect("one referrer pushed");
        let listed = Descriptor {
            media_type: OCI_IMAGE_MEDIA_TYPE.to_string(),
            digest: ocx_oci::Algorithm::Sha256.hash(&pushed).to_string(),
            size: pushed.len() as i64,
            artifact_type: Some(SIGSTORE_BUNDLE_V03.to_string()),
            ..Descriptor::default()
        };

        let second_transport = recording_transport()
            .serving_subject_manifest(b"{}")
            .serving_referrers(vec![listed])
            .serving_manifest(&pushed)
            .serving_blob(GOLDEN_KEYLESS_BUNDLE.as_bytes());
        let (second_result, _, _second_temp, second_signer) = drive_sign_with(
            physical,
            ocx_oci::client::MirrorMap::default(),
            second_transport.clone(),
            SignatureFormat::Bundle,
            second,
        )
        .await;
        (
            first,
            second_result.expect("the second sign completes"),
            second_transport,
            second_signer,
        )
    }

    fn bundle_leg(result: &SignResult) -> &LegDigests {
        result.legs[0].outcome.as_ref().expect("the bundle leg succeeded")
    }

    #[tokio::test]
    async fn signing_again_under_the_same_identity_writes_no_second_referrer() {
        let (first, second, transport, signer) = sign_twice(signer_as(golden_identity())).await;
        assert!(
            transport.referrer_manifests().is_empty(),
            "a second referrer was pushed under the same identity"
        );
        assert!(
            signer.statement.lock().expect("statement lock").is_none(),
            "nothing may be signed, or a Rekor entry is spent for a skipped leg"
        );
        assert_eq!(bundle_leg(&second).manifest_digest, bundle_leg(&first).manifest_digest);
        assert_eq!(bundle_leg(&second).payload_digest, bundle_leg(&first).payload_digest);
        assert_eq!(second.certificate_identity, "ocx-test@example.com");
    }

    #[tokio::test]
    async fn signing_again_under_a_different_identity_still_writes_a_referrer() {
        let other = SignerIdentity::Keyless {
            certificate_identity: "someone-else@example.com".to_string(),
            certificate_oidc_issuer: "http://dex:5556/dex".to_string(),
        };
        let (_, _, transport, _) = sign_twice(signer_as(other)).await;
        assert_eq!(
            transport.referrer_manifests().len(),
            1,
            "another identity must still sign"
        );
    }

    #[tokio::test]
    async fn a_signer_that_cannot_tell_its_identity_still_writes_a_referrer() {
        let unknown = FixedSigner {
            identity: None,
            ..signer_as(golden_identity())
        };
        let (_, _, transport, _) = sign_twice(unknown).await;
        assert_eq!(
            transport.referrer_manifests().len(),
            1,
            "fail-open: an unknown identity signs"
        );
    }

    // ── WP5b: the cosign simplesigning cosign tag ──

    /// The `.sig` cosign tag for `indirection_subject_digest()`.
    fn cosign_tag_reference() -> String {
        format!("8.8.8.8/acme/tool:sha256-{}.sig", indirection_subject_digest().hex())
    }

    /// Drive a run at `format` and hand back the transport so a test can read
    /// what landed.
    async fn drive_format(format: SignatureFormat) -> (SignResult, RecordingTransport, FixedSigner) {
        let transport = recording_transport();
        let (result, _calls, _temp, signer) = drive_sign_at(
            "8.8.8.8/acme/tool:1.0",
            ocx_oci::client::MirrorMap::default(),
            transport.clone(),
            format,
        )
        .await;
        (result.expect("signing must complete"), transport, signer)
    }

    /// The cosign tag manifest stored at the `.sig` tag, parsed.
    fn stored_cosign_tag(transport: &RecordingTransport) -> serde_json::Value {
        let bytes = transport
            .stored(&cosign_tag_reference())
            .expect("the simplesigning cosign tag was written");
        serde_json::from_slice(&bytes).expect("the cosign tag is JSON")
    }

    /// WP5b round trip: layer media type, the claim bytes as the layer, and the
    /// cosign annotations a reader looks for.
    ///
    /// The claim is signed as **opaque bytes**, so the layer's digest is the
    /// digest of exactly what was signed — asserted here rather than trusted.
    #[tokio::test]
    async fn a_simplesigning_cosign_tag_carries_the_claim_and_its_cosign_annotations() {
        let (result, transport, signer) = drive_format(SignatureFormat::Simplesigning).await;

        let payload = signer
            .blob_payload
            .lock()
            .expect("payload lock")
            .clone()
            .expect("the pipeline signed a claim");
        let claim: serde_json::Value = serde_json::from_slice(&payload).expect("the claim is JSON");
        assert_eq!(
            claim["critical"]["image"]["docker-manifest-digest"],
            indirection_subject_digest().to_string(),
            "the claim binds the subject digest a verifier checks",
        );
        assert_eq!(
            claim["critical"]["type"],
            crate::simplesigning::SIMPLESIGNING_CLAIM_TYPE
        );
        assert_eq!(claim["critical"]["identity"]["docker-reference"], "8.8.8.8/acme/tool");

        let cosign_tag = stored_cosign_tag(&transport);
        let layers = cosign_tag["layers"].as_array().expect("the cosign tag has layers");
        assert_eq!(layers.len(), 1, "one signature, one layer");
        assert_eq!(
            layers[0]["mediaType"],
            ocx_oci::referrer::media_types::SIMPLESIGNING_MEDIA_TYPE,
        );
        assert_eq!(
            layers[0]["digest"],
            ocx_oci::Algorithm::Sha256.hash(&payload).to_string(),
            "the layer addresses exactly the bytes that were signed",
        );

        let annotations = &layers[0]["annotations"];
        assert!(
            annotations["dev.cosignproject.cosign/signature"].is_string(),
            "the signature annotation is what cosign reads first: {annotations}",
        );
        assert!(
            annotations["dev.sigstore.cosign/certificate"].is_string(),
            "a keyless cosign tag carries its Fulcio leaf in an annotation: {annotations}",
        );
        assert!(
            annotations["dev.sigstore.cosign/bundle"].is_string(),
            "the offline Rekor bundle rides the same annotation set: {annotations}",
        );
        // `/chain` is absent, and legally so: bundle v0.3 dropped the chain
        // field, Fulcio's intermediates come from the trust root, and cosign
        // v3.1.1's own `.sig` manifests carry no `/chain` either.
        assert!(annotations["dev.sigstore.cosign/chain"].is_null());

        let leg = result.legs.first().expect("one leg");
        assert_eq!(leg.format, SignatureFormat::Simplesigning);
        assert!(leg.outcome.is_ok(), "the simplesigning leg must have landed");
    }

    /// The claim bytes this harness's runs sign, and their digest.
    ///
    /// A simplesigning claim carries no `optional` section, so it is a pure
    /// function of the repository and the subject digest — which is exactly why
    /// a second signer's layer has the **same address** as ours and can only be
    /// told apart by its signature annotation.
    fn harness_claim_digest() -> Digest {
        let claim = SimpleSigningClaim::new("8.8.8.8/acme/tool", &indirection_subject_digest());
        ocx_oci::Algorithm::Sha256.hash(claim.to_signing_bytes().expect("claim serializes"))
    }

    /// Re-signing **appends** rather than replaces: a second signature over the
    /// same subject — a second signer, a re-sign after a key rotation — must not
    /// silently delete the first.
    ///
    /// The seeded layer carries **our own payload digest** under someone else's
    /// signature, because that is the only shape a second signer of this subject
    /// can have. A foreign digest would make this pass against a writer that
    /// deduped on the address alone, which is the defect the layer identity
    /// predicate exists to stop.
    #[tokio::test]
    async fn re_signing_appends_a_layer_rather_than_replacing_the_cosign_tag() {
        let transport = recording_transport();
        let their_digest = harness_claim_digest().to_string();
        let foreign = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": OCI_IMAGE_MEDIA_TYPE,
            "config": {
                "mediaType": "application/vnd.oci.empty.v1+json",
                "digest": ocx_oci::referrer::media_types::EMPTY_CONFIG_DIGEST,
                "size": 2,
            },
            "layers": [{
                "mediaType": ocx_oci::referrer::media_types::SIMPLESIGNING_MEDIA_TYPE,
                "digest": their_digest,
                "size": 12,
                "annotations": { "dev.cosignproject.cosign/signature": "c29tZW9uZS1lbHNl" },
            }],
        });
        transport.seed(
            &cosign_tag_reference(),
            serde_json::to_vec(&foreign).expect("seed manifest"),
        );

        let (result, _calls, _temp, _signer) = drive_sign_at(
            "8.8.8.8/acme/tool:1.0",
            ocx_oci::client::MirrorMap::default(),
            transport.clone(),
            SignatureFormat::Simplesigning,
        )
        .await;
        result.expect("signing must complete against an existing cosign tag");

        let cosign_tag = stored_cosign_tag(&transport);
        let layers = cosign_tag["layers"].as_array().expect("layers");
        assert_eq!(layers.len(), 2, "the existing signature survives: {cosign_tag}");
        assert_eq!(
            layers[0]["annotations"]["dev.cosignproject.cosign/signature"], "c29tZW9uZS1lbHNl",
            "the pre-existing signature stays first and unmodified: {cosign_tag}",
        );
        assert_ne!(
            layers[1]["annotations"]["dev.cosignproject.cosign/signature"],
            layers[0]["annotations"]["dev.cosignproject.cosign/signature"],
            "the appended layer must be OUR signature, not a copy of theirs: {cosign_tag}",
        );
    }

    /// The other half of the same identity question: a cosign tag that already
    /// holds **our** signature is not appended to twice.
    ///
    /// Without it the predicate could be "annotations differ" alone, and a retry
    /// after an ambiguous read-back would stack a duplicate every time.
    #[tokio::test]
    async fn a_cosign_tag_already_holding_this_signature_is_left_alone() {
        let transport = recording_transport();
        let (first, calls, _temp, _signer) = drive_sign_at(
            "8.8.8.8/acme/tool:1.0",
            ocx_oci::client::MirrorMap::default(),
            transport.clone(),
            SignatureFormat::Simplesigning,
        )
        .await;
        first.expect("the first signature lands");
        let published = stored_cosign_tag(&transport);
        assert_eq!(published["layers"].as_array().expect("layers").len(), 1);
        let _ = calls;

        // Re-run `append_signature` with the very layer that landed, which is
        // what a retry does after a read-back it could not confirm.
        // The same signature bytes `FixedSigner` produced above: a retry
        // re-presents the layer it already built, annotation included.
        let signed = crate::sign::SignedBlob {
            signature: b"test-signature".to_vec(),
            certificate_pem: None,
            chain_pem: None,
            rekor_bundle: None,
            transparency_log_index: None,
            key_backend: ocx_trust::key_ref::KeyBackendKind::Keyless,
            public_key_hint: None,
        };
        let claim = SimpleSigningClaim::new("8.8.8.8/acme/tool", &indirection_subject_digest());
        let payload = claim.to_signing_bytes().expect("claim serializes");
        let image = native::Reference::try_from("8.8.8.8/acme/tool:1.0").expect("reference");
        let before = transport.stored(&cosign_tag_reference()).expect("cosign tag exists");
        let layer = simplesigning_write::CosignTagLayer::signature(payload, &signed);
        simplesigning_write::append_layer(&transport, &image, &indirection_subject_digest(), &layer)
            .await
            .expect("a re-append of the same signature is a no-op, not a failure");
        let after = transport.stored(&cosign_tag_reference()).expect("cosign tag exists");
        assert_eq!(before, after, "the cosign tag must not have been rewritten");
    }

    /// The concurrent case D4 names: a writer that clobbers our PUT is caught
    /// by the read-back, and the retry lands our layer on top of theirs.
    ///
    /// Modelled by a transport that drops the FIRST manifest PUT to the cosign tag
    /// tag and substitutes a rival's — precisely the lost update a plain
    /// read-append-write cannot see.
    #[tokio::test]
    async fn a_clobbered_cosign_tag_write_is_caught_by_the_read_back_and_retried() {
        let transport = recording_transport().clobbering_first_cosign_tag_put(&rival_cosign_tag());
        let (result, calls, _temp, _signer) = drive_sign_at(
            "8.8.8.8/acme/tool:1.0",
            ocx_oci::client::MirrorMap::default(),
            transport.clone(),
            SignatureFormat::Simplesigning,
        )
        .await;
        result.expect("the append must converge rather than lose the signature");

        let cosign_tag_puts = calls
            .iter()
            .filter(|call| call == &&format!("push_manifest_raw:{}", cosign_tag_reference()))
            .count();
        assert!(
            cosign_tag_puts >= 2,
            "the read-back must have forced a retry; puts were {calls:?}",
        );

        let cosign_tag = stored_cosign_tag(&transport);
        let layers = cosign_tag["layers"].as_array().expect("layers");
        assert!(
            layers
                .iter()
                .any(|layer| layer["annotations"]["dev.cosignproject.cosign/signature"]
                    == serde_json::json!("dGVzdC1zaWduYXR1cmU=")),
            "our signature must be present after the retry: {cosign_tag}",
        );
        assert!(
            layers
                .iter()
                .any(|layer| layer["digest"] == serde_json::json!(format!("sha256:{}", "cc".repeat(32)))),
            "the rival's layer must survive too — an append never deletes: {cosign_tag}",
        );
    }

    /// `--signature-format both` emits **each** shape: an OCI referrer and a
    /// `.sig` cosign tag, from two independent signatures.
    #[tokio::test]
    async fn signature_format_both_emits_each_shape() {
        let (result, transport, _signer) = drive_format(SignatureFormat::Both).await;

        let formats: Vec<SignatureFormat> = result.legs.iter().map(|leg| leg.format).collect();
        assert_eq!(formats, vec![SignatureFormat::Bundle, SignatureFormat::Simplesigning]);
        assert!(result.legs.iter().all(|leg| leg.outcome.is_ok()), "both legs must land",);

        assert_eq!(
            transport.referrer_manifests().len(),
            1,
            "the bundle leg publishes exactly one OCI referrer",
        );
        assert!(
            transport.stored(&cosign_tag_reference()).is_some(),
            "the simplesigning leg publishes the cosign tag",
        );
    }

    /// The default is `bundle` alone: no cosign tag is written unless asked
    /// for. A second wire shape nobody selected is a second thing to verify and
    /// a second thing to get wrong.
    #[tokio::test]
    async fn the_default_format_writes_no_simplesigning_cosign_tag() {
        let (result, transport, _signer) = drive_format(SignatureFormat::Bundle).await;
        assert_eq!(result.legs.len(), 1);
        assert_eq!(result.legs[0].format, SignatureFormat::Bundle);
        assert!(
            transport.stored(&cosign_tag_reference()).is_none(),
            "no cosign tag without --signature-format simplesigning|both",
        );
    }

    // ── WP3: the image signature is a cosign-shaped DSSE Statement ──

    /// The statement bytes the pipeline handed the signer, as JSON.
    async fn signed_statement() -> serde_json::Value {
        let (result, _calls, _temp, signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), recording_transport()).await;
        result.expect("sign must complete against the recording transport");
        let bytes = signer
            .statement
            .lock()
            .expect("statement lock")
            .clone()
            .expect("the pipeline signed a DSSE statement");
        serde_json::from_slice(&bytes).expect("the signed payload is an in-toto Statement")
    }

    /// WP3 / spec D2. cosign v3 signs an image by wrapping the digest in a DSSE
    /// in-toto Statement with an **empty** predicate under the cosign
    /// image-signature predicateType — not by putting the digest in a
    /// `messageSignature`.
    ///
    /// Asserted on the payload shape rather than on the exit code: a run that
    /// signed the wrong bytes exits 0 just as happily as one that signed the
    /// right ones.
    #[tokio::test]
    async fn the_image_signature_payload_is_a_cosign_shaped_in_toto_statement() {
        let statement = signed_statement().await;

        assert_eq!(statement["_type"], "https://in-toto.io/Statement/v1");
        assert_eq!(statement["predicateType"], COSIGN_SIGN_PREDICATE_TYPE);
        assert_eq!(
            statement["predicate"],
            serde_json::json!({}),
            "the cosign image-signature predicate is empty",
        );

        let subjects = statement["subject"].as_array().expect("subject array");
        assert_eq!(subjects.len(), 1, "one subject: the digest being signed");
        assert_eq!(
            subjects[0]["digest"]["sha256"],
            indirection_subject_digest().hex(),
            "the subject digest is the manifest the signature covers",
        );
    }

    /// The referrer's annotations are the listing-time discriminator: a cosign
    /// reader tells an image signature from an attestation by
    /// `content` + `predicateType` without fetching the blob. Both must move
    /// with the payload, or a DSSE signature is advertised as a
    /// `message-signature` and skipped.
    #[tokio::test]
    async fn the_signature_referrer_announces_a_dsse_envelope_and_the_cosign_predicate_type() {
        let transport = recording_transport();
        let (result, _calls, _temp, _signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), transport.clone()).await;
        result.expect("sign must complete");

        let pushed = transport.referrer_manifests();
        let [bytes] = pushed.as_slice() else {
            panic!("expected exactly one referrer manifest push, got {}", pushed.len());
        };
        let manifest: serde_json::Value = serde_json::from_slice(bytes).expect("referrer manifest is JSON");

        assert_eq!(
            manifest["annotations"]["dev.sigstore.bundle.content"],
            BUNDLE_CONTENT_DSSE
        );
        assert_eq!(
            manifest["annotations"]["dev.sigstore.bundle.predicateType"],
            COSIGN_SIGN_PREDICATE_TYPE,
        );
        assert_eq!(manifest["artifactType"], SIGSTORE_BUNDLE_V03);
    }

    /// The referrers fallback tag for `indirection_subject_digest()`.
    fn fallback_tag_reference() -> String {
        format!("8.8.8.8/acme/tool:sha256-{}", indirection_subject_digest().hex())
    }

    /// **C-009, in the positive.** A registry with no Referrers API used to
    /// refuse the whole sign with exit 82; it now gets the OCI tag-schema
    /// fallback index written alongside the referrer manifest.
    ///
    /// Loop A shipped `append_referrer_fallback_index` with no production
    /// caller, and `-D dead-code` cannot fire on a `pub` trait method in a
    /// library crate — so nothing in the build would have noticed if this
    /// wiring never happened. This is the check that notices.
    #[tokio::test]
    async fn a_registry_without_the_referrers_api_gets_the_fallback_index_written() {
        let transport = recording_transport().referrers_unsupported();
        let (result, calls, _temp, _signer) =
            drive_sign(ocx_oci::client::MirrorMap::default(), transport.clone()).await;
        result.expect("signing must succeed on a registry without the Referrers API");

        let tag_reference = fallback_tag_reference();
        assert!(
            calls.contains(&format!("push_manifest_raw:{tag_reference}")),
            "the fallback index tag must be written, got: {calls:?}",
        );

        // Spec step 5 is a MUST, and the half sigstore/cosign#4641 gets wrong:
        // the appended descriptor keeps the referrer's `artifactType`.
        let stored = transport.stored(&tag_reference).expect("the fallback index was stored");
        let index: ocx_oci::ImageIndex = serde_json::from_slice(&stored).expect("fallback index parses");
        assert_eq!(index.manifests.len(), 1, "one referrer descriptor appended");
        assert_eq!(
            index.manifests[0].artifact_type.as_deref(),
            Some(SIGSTORE_BUNDLE_V03),
            "artifactType survives the append",
        );
    }

    /// The fallback write goes to the CANONICAL host, never the mirror.
    ///
    /// `sibling_tag_reference` propagates whatever host it is handed, so a
    /// mirrored read reference here would PUT signatures to a read-only mirror —
    /// deciding on one host while writing to another (CWE-345/367).
    #[tokio::test]
    async fn the_fallback_index_is_written_to_the_canonical_host_not_the_mirror() {
        let mirrors = ocx_oci::client::MirrorMap::new([(
            "8.8.8.8".to_string(),
            ocx_oci::client::mirror_map::ParsedMirror {
                protocol: "https".to_string(),
                host: "mirror.example".to_string(),
                path_prefix: "proxy".to_string(),
            },
        )]);
        let transport = recording_transport().referrers_unsupported();
        let (result, calls, _temp, _signer) = drive_sign(mirrors, transport).await;
        result.expect("signing must succeed through a mirror on a fallback registry");

        assert!(
            calls.contains(&format!("push_manifest_raw:{}", fallback_tag_reference())),
            "the fallback index must be written to the canonical host, got: {calls:?}",
        );
        assert!(
            !calls
                .iter()
                .any(|call| call.starts_with("push_manifest_raw:mirror.example")),
            "no fallback write may reach the read-only mirror, got: {calls:?}",
        );
    }

    /// The other half: a registry that serves the Referrers API computes its own
    /// listing, so nothing writes the attacker-authorable tag beside it.
    #[tokio::test]
    async fn a_registry_with_the_referrers_api_gets_no_fallback_index() {
        let (calls, _state_dir) = run_recorded_sign(ocx_oci::client::MirrorMap::default()).await;
        assert!(
            !calls.iter().any(|call| call.starts_with("push_manifest_raw:")),
            "a supported registry needs no fallback tag, got: {calls:?}",
        );
    }

    #[tokio::test]
    async fn sign_pushes_the_referrer_to_the_physical_registry_not_the_logical_one() {
        // Index indirection (`adr_index_indirection.md` C2): the logical
        // `ocx.sh/...` name is a pointer; the artifact lives on the physical
        // registry the index root names. A pipeline that builds its transport
        // reference from the LOGICAL identifier attaches the signature to a
        // host that does not hold the subject manifest — the signature is
        // written where no verifier will ever look for it.
        let (calls, _state_dir) = run_recorded_sign(ocx_oci::client::MirrorMap::default()).await;
        assert!(
            calls.iter().any(|call| call == "push_referrer_manifest:8.8.8.8"),
            "the referrer manifest must be pushed to the physical registry, got: {calls:?}",
        );
        assert!(
            calls.iter().any(|call| call == "push_blob:8.8.8.8"),
            "the bundle blob must be pushed to the physical registry, got: {calls:?}",
        );
        assert!(
            calls.iter().all(|call| call.ends_with(":8.8.8.8")),
            "no transport call may target the logical index host, got: {calls:?}",
        );
    }

    #[tokio::test]
    async fn sign_reads_from_the_mirror_but_writes_to_the_canonical_host() {
        // ADR Q5: remote/proxy mirrors are read-only. The subject fetch is a
        // read and may come from the mirror; the capability probe and every
        // push must reach the canonical host, or signing breaks outright in a
        // mirrored deployment — and against a writable mirror it "succeeds"
        // while depositing the signature where no canonical verifier looks.
        let mirrors = ocx_oci::client::MirrorMap::new([(
            "8.8.8.8".to_string(),
            ocx_oci::client::mirror_map::ParsedMirror {
                protocol: "https".to_string(),
                host: "mirror.example".to_string(),
                path_prefix: "proxy".to_string(),
            },
        )]);
        let (calls, state_dir) = run_recorded_sign(mirrors).await;

        assert!(
            calls.iter().any(|call| call == "pull_manifest_raw:mirror.example"),
            "the subject-manifest read must go to the mirror, got: {calls:?}",
        );
        for write in ["push_blob:8.8.8.8", "push_referrer_manifest:8.8.8.8"] {
            assert!(
                calls.iter().any(|call| call == write),
                "`{write}` must target the canonical host, got: {calls:?}",
            );
        }
        assert!(
            calls.iter().any(|call| call == "list_referrers:8.8.8.8"),
            "the capability probe must ask the host we push to, got: {calls:?}",
        );
        assert!(
            !calls
                .iter()
                .any(|call| call.starts_with("push_") && call.ends_with(":mirror.example")),
            "no write may reach the read-only mirror, got: {calls:?}",
        );

        // The capability record must be keyed on the host actually probed — the
        // canonical one for sign. `from_cache` returns None when the stored
        // `registry` disagrees with the lookup key, so these two pin the key.
        let state = SigningStatePaths::new(state_dir.path());
        assert!(
            ReferrersApiCapability::from_cache("8.8.8.8", &state.referrers_capability_file("8.8.8.8"))
                .await
                .expect("cache read")
                .is_some(),
            "sign must cache the capability under the canonical host it probed",
        );
        assert!(
            ReferrersApiCapability::from_cache("mirror.example", &state.referrers_capability_file("mirror.example"))
                .await
                .expect("cache read")
                .is_none(),
            "sign must not cache the canonical verdict under the mirror",
        );
    }

    #[tokio::test]
    async fn sign_refuses_a_subject_manifest_the_read_host_served_under_a_different_digest() {
        // The subject bytes come from the READ host (a different machine under
        // a `[mirrors]` entry) but their length becomes the descriptor `size`
        // pushed to the canonical host. A poisoned length yields a signature
        // strict verifiers reject, so the read must be bound to the resolved
        // digest and fail closed BEFORE anything is written.
        let transport = recording_transport()
            .serving_subject_digest(ocx_oci::Algorithm::Sha256.hash(b"a different manifest").to_string());
        let (result, calls, _state_dir, _signer) = drive_sign(ocx_oci::client::MirrorMap::default(), transport).await;

        let Err(error) = result else {
            panic!("sign must refuse a subject manifest served under the wrong digest");
        };
        // The kind's own Display is deliberately generic ("internal signing
        // error"); the cause rides the `source()` chain, so walk it.
        let chain = std::iter::successors(Some(&error as &dyn std::error::Error), |e| e.source())
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(": ");
        assert!(
            chain.contains("digest mismatch"),
            "the refusal must carry the mismatch in its source chain, got: {chain}",
        );
        assert!(
            !calls.iter().any(|call| call.starts_with("push_")),
            "nothing may be pushed after a subject-digest mismatch, got: {calls:?}",
        );
    }

    #[tokio::test]
    async fn sign_refuses_a_rewritten_registry_that_resolves_into_a_forbidden_range() {
        // CWE-918 at the dial site. The index root is remote data: a compromised
        // or hostile index can rewrite `ocx.sh/acme/tool` to point at a link-local
        // address, and the signing pipeline would then POST the bundle -- carrying
        // an OIDC-derived certificate -- at the cloud metadata endpoint. The
        // string-level check upstream (`ChainedIndex::guard_local_physical`)
        // TOLERATES a resolution failure by design; only the dial-site guard is
        // fail-closed, and until this call existed sign and verify never reached it.
        let (result, calls, _state, _signer) = drive_sign_at(
            "169.254.169.254/acme/tool:1.0",
            ocx_oci::client::MirrorMap::default(),
            recording_transport(),
            SignatureFormat::Bundle,
        )
        .await;
        let Err(error) = result else {
            panic!("a link-local rewrite target must be refused");
        };
        assert!(
            matches!(error.kind, SignErrorKind::ForbiddenRegistryTarget { .. }),
            "expected the SSRF refusal, got: {error}",
        );
        // The refusal must land BEFORE any traffic -- an error raised after the
        // first request has already leaked the credential it was meant to protect.
        assert!(
            calls.is_empty(),
            "no transport call may precede the refusal, got: {calls:?}",
        );
    }
}
