// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Reads the `sha256-<hex>.att` cosign tag, the tag-only attestation shape.
//!
//! The `.att` manifest carries neither `artifactType` nor `subject`, as `attestation_cosign_tag_key_manifest.json`
//! pins, so the Referrers API never lists it; `cosign attest` referrers are found by [`super::pipeline`]'s bundle
//! scan. Structure is checked by [`super::dsse::verify_envelope`] and trust by the `Verifier` both other doors use.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use sigstore_protobuf_specs::dev::sigstore::bundle::v1::{Bundle, bundle};
use sigstore_protobuf_specs::io::intoto::{Envelope, Signature};
use x509_cert::der::EncodePem as _;

use super::DiscoveryMethod;
use super::dsse::{self, VerifiedAttestation, VerifiedEnvelope};
use super::error::VerifyErrorKind;
use super::identity::{self, matching_policies, oidc_issuer, parse_certificate, subject_identity};
use super::pipeline::{
    PolicyDeferredToOcx, RefusedCandidate, ScanStop, VerifiedSignature, VerifyResult, check_layer,
    fetch_cosign_tag_manifests, map_verification_error, pull_blob_capped,
};
use super::signing_instant::SigningInstant;
use super::simplesigning_read::{
    CosignTagKind, CosignTagVerification, LoggedEntry, SIGSTORE_BUNDLE_V01_MEDIA_TYPE, layer_certificate, layer_chain,
    logged_entry,
};
use super::tlog;
use crate::attest::dsse::{DsseEnvelope, pae};
use crate::attest::predicate::PredicateType;
use crate::attest::{DSSE_PAYLOAD_TYPE, MAX_ATTESTATION_CANDIDATES, MAX_ATTESTATION_ENVELOPE_BYTES};
use crate::sign::SignatureFormat;
use ocx_oci::client::OciTransport;
use ocx_oci::referrer::media_types::DSSE_ENVELOPE_MEDIA_TYPE;
use ocx_oci::{Algorithm, Descriptor, Digest, ImageManifest, native};
use ocx_trust::key_ref::KeyBackendKind;

/// What one `.att` cosign tag yielded.
///
/// Matches and refusals travel together so one malformed layer cannot hide every valid attestation beside it.
#[derive(Debug, Default)]
pub(super) struct AttestationCosignTagScan {
    /// How many manifests the tag named: one at a registry, any number in a store.
    pub manifests: usize,
    /// Every DSSE layer that verified, in manifest order.
    pub matches: Vec<CosignTagAttestation>,
    /// Every refused DSSE layer; `referrer_digest` is the **layer** digest, since one layer is one attestation.
    pub refused: Vec<RefusedCandidate>,
    /// Bytes actually read, so the caller charges its cross-candidate budget from reads, not declared sizes.
    pub bytes_read: u64,
    /// The bound that cut the walk short, if one did.
    ///
    /// The caller records it on the shared budget so `finish_scan` fails closed: a truncated list does not answer
    /// "every attestation on this subject".
    pub stop: Option<ScanStop>,
}

/// One verified `.att` layer.
///
/// [`VerifiedSignature`] rather than a bare [`VerifyResult`]: the dedup key falls back on the signature bytes whenever
/// no log index is credited, which is every key-mode `.att` layer.
#[derive(Debug)]
pub(super) struct CosignTagAttestation {
    /// The verification facts, plus the bytes the dedup key falls back on.
    pub verified: VerifiedSignature,
    pub attestation: VerifiedAttestation,
}

/// Fetch the `sha256-<hex>.att` tag and verify every DSSE layer it carries, of at most `limit` manifests.
///
/// `Ok(None)` means the tag does not exist. `predicate_type` narrows as on the bundle path: a layer of another type is
/// skipped without a refusal. The scan stops once `byte_budget` is spent, or the envelope reads behind one candidate
/// slot are unbounded (CWE-400).
///
/// # Errors
///
/// [`VerifyErrorKind`] when the registry fails other than on a missing manifest, or the only manifest is over-cap or
/// does not parse; a layer failure lands in [`AttestationCosignTagScan::refused`].
#[expect(
    clippy::too_many_arguments,
    reason = "the two subjects, the bounds, and the run-scoped material"
)]
pub(super) async fn read_attestation_cosign_tag(
    transport: &dyn OciTransport,
    image: &native::Reference,
    subject_digest: &Digest,
    subject_bytes: &[u8],
    verify: &CosignTagVerification<'_>,
    predicate_type: Option<&PredicateType>,
    byte_budget: u64,
    limit: usize,
) -> Result<Option<AttestationCosignTagScan>, VerifyErrorKind> {
    let tag = super::simplesigning_read::cosign_tag(subject_digest, CosignTagKind::Attestation);
    // One more than may be read, so that one left over is seen and reported as a truncation.
    let asked = limit.saturating_add(1);
    let mut manifests = fetch_cosign_tag_manifests(transport, image, subject_digest, tag, asked).await?;
    if manifests.is_empty() {
        return Ok(None);
    }
    let stop = (manifests.len() > limit).then_some(ScanStop::CandidateCap);
    manifests.truncate(limit);
    let mut scan = AttestationCosignTagScan {
        manifests: manifests.len(),
        stop,
        ..AttestationCosignTagScan::default()
    };
    for (digest, bytes) in &manifests {
        scan.bytes_read = scan.bytes_read.saturating_add(bytes.len() as u64);
        let read = read_attestation_cosign_tag_manifest(
            transport,
            image,
            bytes,
            subject_digest,
            subject_bytes,
            verify,
            predicate_type,
            byte_budget.saturating_sub(scan.bytes_read),
        )
        .await;
        match read {
            Ok(found) => {
                scan.matches.extend(found.matches);
                scan.refused.extend(found.refused);
                scan.bytes_read = scan.bytes_read.saturating_add(found.bytes_read);
                scan.stop = scan.stop.or(found.stop);
            }
            Err(reason) if manifests.len() == 1 => return Err(reason),
            Err(reason) => scan.refused.push(RefusedCandidate {
                referrer_digest: digest.to_string(),
                reason,
            }),
        }
    }
    Ok(Some(scan))
}

/// Verify every DSSE layer of an already-fetched `.att` manifest; other layers are skipped, not refused.
///
/// # Errors
///
/// [`VerifyErrorKind::BundleParseFailed`] when the manifest does not parse.
#[expect(
    clippy::too_many_arguments,
    reason = "one cosign tag, its two subjects, and the run-scoped material"
)]
async fn read_attestation_cosign_tag_manifest(
    transport: &dyn OciTransport,
    image: &native::Reference,
    manifest_bytes: &[u8],
    subject_digest: &Digest,
    subject_bytes: &[u8],
    verify: &CosignTagVerification<'_>,
    predicate_type: Option<&PredicateType>,
    byte_budget: u64,
) -> Result<AttestationCosignTagScan, VerifyErrorKind> {
    let manifest: ImageManifest =
        serde_json::from_slice(manifest_bytes).map_err(|_| VerifyErrorKind::BundleParseFailed)?;

    let mut scan = AttestationCosignTagScan::default();
    let layers: Vec<&Descriptor> = manifest
        .layers
        .iter()
        .filter(|layer| layer.media_type == DSSE_ENVELOPE_MEDIA_TYPE)
        .collect();
    if layers.len() > MAX_ATTESTATION_CANDIDATES {
        // Recorded, not only logged: otherwise a manifest listing one layer 32 times with the real attestation 33rd
        // exits 0 without ever fetching it.
        tracing::debug!(
            "`.att` cosign tag carries {} DSSE layers; examining the first {MAX_ATTESTATION_CANDIDATES}",
            layers.len()
        );
        scan.stop = Some(ScanStop::CandidateCap);
    }
    for layer in layers.into_iter().take(MAX_ATTESTATION_CANDIDATES) {
        if scan.bytes_read >= byte_budget {
            tracing::debug!("`.att` cosign tag scan stopped: the cross-candidate byte budget is spent");
            scan.stop.get_or_insert(ScanStop::ByteBudget);
            break;
        }
        let envelope_bytes = match pull_envelope(transport, image, layer, &mut scan.bytes_read).await {
            Ok(bytes) => bytes,
            Err(kind) => {
                scan.refused.push(RefusedCandidate {
                    referrer_digest: layer.digest.clone(),
                    reason: kind,
                });
                continue;
            }
        };
        match verify_layer(
            layer,
            &envelope_bytes,
            subject_digest,
            subject_bytes,
            verify,
            predicate_type,
        )
        .await
        {
            Ok(Some(found)) => scan.matches.push(found),
            // A narrowing miss records no refusal, so a scan of only these still reports not-found.
            Ok(None) => {}
            Err(reason) => scan.refused.push(RefusedCandidate {
                referrer_digest: layer.digest.clone(),
                reason,
            }),
        }
    }
    Ok(scan)
}

/// Pull one DSSE envelope under [`MAX_ATTESTATION_ENVELOPE_BYTES`], charging `bytes_read` for what the attempt cost.
///
/// The declared size is untrusted, so the read is bounded independently (CWE-400). The descriptor-only refusals charge
/// nothing, or two zero-cost descriptors could exhaust the run budget; a refusal past the fetch charges the cap.
async fn pull_envelope(
    transport: &dyn OciTransport,
    image: &native::Reference,
    layer: &Descriptor,
    bytes_read: &mut u64,
) -> Result<Vec<u8>, VerifyErrorKind> {
    let digest = check_layer(layer, MAX_ATTESTATION_ENVELOPE_BYTES)?;
    match pull_blob_capped(transport, image, &digest, MAX_ATTESTATION_ENVELOPE_BYTES).await {
        Ok(bytes) => {
            *bytes_read = bytes_read.saturating_add(bytes.len() as u64);
            Ok(bytes)
        }
        Err(kind) => {
            *bytes_read = bytes_read.saturating_add(MAX_ATTESTATION_ENVELOPE_BYTES as u64);
            Err(kind)
        }
    }
}

/// Verify one `.att` layer against `subject_digest`.
///
/// `Ok(None)` is the narrowing miss: a sound attestation of another predicateType. Keyless carries a Fulcio leaf plus
/// an offline Rekor bundle annotation; keyless with no transparency material is refused unless
/// `--allow-unlogged-signature` (see [`verify_keyless`]).
async fn verify_layer(
    layer: &Descriptor,
    envelope_bytes: &[u8],
    subject_digest: &Digest,
    subject_bytes: &[u8],
    verify: &CosignTagVerification<'_>,
    predicate_type: Option<&PredicateType>,
) -> Result<Option<CosignTagAttestation>, VerifyErrorKind> {
    let layer_digest = Digest::try_from(layer.digest.as_str()).map_err(|_| VerifyErrorKind::BundleParseFailed)?;

    let envelope = DsseEnvelope::parse(envelope_bytes)?;
    // Unreachable: `DsseEnvelope::parse` refuses any signature count but one; a defensive floor.
    let signature = envelope
        .signatures
        .first()
        .ok_or(VerifyErrorKind::SignatureInvalid)?
        .sig
        .clone();

    // No verification material yet: `verify_envelope` reads only the envelope.
    let structural = cosign_tag_bundle(&envelope, None, &signature)?;
    // Structural checks run first: a narrowing miss must not land in `refused`, or a registry could flip
    // `attestation_not_found` into a hard error by corrupting a document nobody asked for.
    let verified = match dsse::verify_envelope(&structural, subject_digest, predicate_type) {
        Ok(verified) => verified,
        Err(VerifyErrorKind::PredicateTypeMismatch { .. }) if predicate_type.is_some() => return Ok(None),
        Err(kind) => return Err(kind),
    };

    let signer = match layer_certificate(layer)? {
        // Gather keyless material before building the bundle: its entry must hold the log's `integratedTime`, or `sigstore`
        // judges the certificate against its own `notBefore` (`super::signing_instant`).
        Some(leaf_der) => {
            let keyless = gather_keyless(layer, leaf_der, verify).await?;
            let bundle = cosign_tag_bundle(&envelope, Some(&keyless), &signature)?;
            verify_keyless(keyless, subject_bytes, bundle, verify, &verified).await?
        }
        // Key mode verifies the PAE, never the bare payload, which is forgeable across payload types.
        // `DsseEnvelope::parse` refused any other `payloadType`, so the constant is the envelope's own.
        None => {
            let pae = pae(DSSE_PAYLOAD_TYPE, &verified.attestation.payload);
            let matched = identity::matching_key_policies(&pae, &signature, verify.policies)?;
            dsse::enforce_builder_pin(&matched, &verified.attestation)?;
            VerifiedSigner {
                key_backend: KeyBackendKind::File,
                certificate_identity: None,
                certificate_oidc_issuer: None,
                // A key signature's trust is a committed key, not a signing instant, so this arm never reads the bundle annotation.
                logged: None,
            }
        }
    };

    Ok(Some(CosignTagAttestation {
        verified: VerifiedSignature {
            result: VerifyResult {
                subject_digest: subject_digest.clone(),
                referrer_digest: layer_digest,
                key_backend: signer.key_backend,
                certificate_identity: signer.certificate_identity,
                certificate_oidc_issuer: signer.certificate_oidc_issuer,
                // Only from an entry whose SET verified and whose body is bound to this envelope; `None` otherwise, since
                // nothing proved a signing time.
                signed_at: signer
                    .logged
                    .as_ref()
                    .and_then(|entry| u64::try_from(entry.integrated_time()).ok()),
                signature_format: SignatureFormat::Simplesigning,
                discovery_method: DiscoveryMethod::CosignTag,
                // The verified annotation's index only: the synthesised entry's unchecked `log_index: 0` would key the
                // caller's dedup on a constant.
                rekor_log_index: signer.logged.as_ref().map(LoggedEntry::log_index),
                source: Default::default(),
            },
            // Kept for the dedup key's fallback when no log index was credited.
            signature,
        },
        attestation: verified.attestation,
    }))
}

/// The facts the two key models establish differently, typed so a swap of two adjacent `Option<String>`s cannot
/// type-check silently.
#[derive(Debug)]
struct VerifiedSigner {
    key_backend: KeyBackendKind,
    certificate_identity: Option<String>,
    certificate_oidc_issuer: Option<String>,
    /// The verified transparency-log entry, when the layer carried one.
    logged: Option<LoggedEntry>,
}

/// Everything the keyless arm needs, read once.
///
/// The log entry must be in hand before the bundle is built, because [`Self::anchor`] is what the synthesised entry
/// carries.
struct KeylessMaterial {
    /// The leaf certificate annotation, as DER.
    leaf_der: Vec<u8>,
    /// The same leaf, parsed once so the window check, identity read-back and bundle PEM cannot disagree.
    cert: x509_cert::Certificate,
    /// The intermediate chain annotation as DER, empty when absent.
    chain_ders: Vec<Vec<u8>>,
    /// The verified transparency-log entry, when the layer carried one.
    logged: Option<LoggedEntry>,
    /// The instant `sigstore` anchors its chain build and expiry check on: the entry's `integratedTime` when one exists.
    ///
    /// Under `--allow-unlogged-signature` the leaf's `notBefore` stands in, making that check vacuous by the opt-out's
    /// design; hence a bare `i64`, since a [`SigningInstant`] must never name a value nothing proved.
    anchor: i64,
}

/// Read one keyless `.att` layer's annotations and its log entry; there is no online Rekor lookup.
///
/// # Errors
///
/// [`VerifyErrorKind::CertChainInvalid`] when the leaf or chain annotation does not parse, plus everything
/// [`logged_entry`] refuses.
async fn gather_keyless(
    layer: &Descriptor,
    leaf_der: Vec<u8>,
    verify: &CosignTagVerification<'_>,
) -> Result<KeylessMaterial, VerifyErrorKind> {
    let cert = parse_certificate(&leaf_der)?;
    let chain_ders = layer_chain(layer)?;
    let logged = logged_entry(layer, verify).await?;
    // The sibling door's fold: the entry's instant, else the leaf's `notBefore`.
    let anchor = logged.as_ref().map_or_else(
        || tlog::unix_seconds(cert.tbs_certificate.validity.not_before),
        LoggedEntry::integrated_time,
    );
    Ok(KeylessMaterial {
        leaf_der,
        cert,
        chain_ders,
        logged,
        anchor,
    })
}

/// The full keyless gate over an annotation certificate; nothing is relaxed for arriving in annotations.
///
/// Chain, SCT and signature are `sigstore`'s [`Verifier`](sigstore::bundle::verify::Verifier); identity and issuer are
/// [`matching_policies`]; the `builder` pin is [`dsse::enforce_builder_pin`]; the body binding is
/// [`dsse::verify_tlog_binding`]; the window is [`tlog::verify_integrated_time_within_certificate`].
///
/// With no log entry a replayed ten-minute Fulcio leaf would verify for ever, so that is refused as
/// [`VerifyErrorKind::SignatureInvalid`] unless `allow_unlogged`.
async fn verify_keyless(
    keyless: KeylessMaterial,
    subject_bytes: &[u8],
    bundle: Bundle,
    verify: &CosignTagVerification<'_>,
    verified: &VerifiedEnvelope,
) -> Result<VerifiedSigner, VerifyErrorKind> {
    let KeylessMaterial {
        leaf_der, cert, logged, ..
    } = keyless;

    // `verify` over the subject bytes, not `verify_digest`, which takes `sigstore`'s `sha2` type from a different semver
    // line; the digest is compared against the Statement's subject, closing the cross-subject splice. `offline: true`
    // because `logged_entry` already checked the entry.
    if let Err(error) = verify
        .verifier
        .verify(subject_bytes, bundle, &PolicyDeferredToOcx, true)
        .await
    {
        return Err(map_verification_error(error));
    }

    // The matched subset, not a boolean: the `builder` pin is decided from the policies this certificate satisfied.
    let matched = matching_policies(&leaf_der, verify.policies, &verify.trust_root.instance())?;

    // Enforced here too, or a `builder`-pinned policy is silently unenforced for a keyless `.att`.
    dsse::enforce_builder_pin(&matched, &verified.attestation)?;

    match logged.as_ref() {
        // The bundle path's binder judges this body; its `verifier` PEM is not compared, since no round trip guarantees
        // cosign's exact bytes.
        Some(entry) => {
            // Bind here, after the certificate checks, so a tampered signature reports `signature_invalid` rather than a
            // tlog mismatch that blames the log.
            dsse::verify_tlog_binding(entry.body(), &verified.attestation.payload, &verified.signatures)?;
            // Re-asserted as on both other doors (CVE-2024-55655), against the SET-checked, bound `integratedTime`.
            tlog::verify_integrated_time_within_certificate(
                SigningInstant::TransparencyLog(entry.integrated_time()),
                &cert,
            )?;
        }
        // The opt-out skips the window check: fed the leaf's own `notBefore` it could never fail.
        None if verify.allow_unlogged => {
            tracing::debug!(
                "accepting a keyless `.att` cosign tag with no transparency-log evidence (--allow-unlogged-signature)"
            );
        }
        // Refused last, so a wrong-identity attestation still reports `identity_mismatch`, the verdict an operator can fix.
        None => return Err(VerifyErrorKind::SignatureInvalid),
    }

    Ok(VerifiedSigner {
        key_backend: KeyBackendKind::Keyless,
        certificate_identity: subject_identity(&cert),
        certificate_oidc_issuer: oidc_issuer(&cert),
        logged,
    })
}

/// The Sigstore bundle an `.att` layer describes, so the keyless gate is the code the bundle path runs. Under a key it
/// carries no verification material, only the envelope for the structural check.
///
/// `CheckedBundle` requires exactly one tlog entry, so one is synthesised; its body is never evidence, since `sigstore`
/// 0.14 verifies neither the SET nor the Merkle proof. The real entry is SET-checked by [`logged_entry`] and bound by
/// [`dsse::verify_tlog_binding`].
fn cosign_tag_bundle(
    envelope: &DsseEnvelope,
    keyless: Option<&KeylessMaterial>,
    signature: &[u8],
) -> Result<Bundle, VerifyErrorKind> {
    let proto = Envelope {
        payload: envelope.payload.clone(),
        payload_type: envelope.payload_type.clone(),
        signatures: envelope
            .signatures
            .iter()
            .map(|signature| Signature {
                sig: signature.sig.clone(),
                keyid: signature.keyid.clone(),
            })
            .collect(),
    };

    let verification_material = match keyless {
        None => None,
        Some(keyless) => {
            let leaf_pem = keyless
                .cert
                .to_pem(x509_cert::der::pem::LineEnding::LF)
                .map_err(|_| VerifyErrorKind::CertChainInvalid)?;
            // The exact bytes `CheckedBundle` hashes for `envelopeHash`, serialized from the same protobuf value.
            let envelope_json = serde_json::to_vec(&proto).map_err(|e| VerifyErrorKind::Internal(Box::new(e)))?;
            // Keep the synthesised body: the log's would compare a `verifier` PEM byte-for-byte against a round-tripped one.
            let body = serde_json::json!({
                "kind": "dsse",
                "apiVersion": "0.0.1",
                "spec": {
                    "envelopeHash": {
                        "algorithm": "sha256",
                        "value": Algorithm::Sha256.hash(&envelope_json).hex(),
                    },
                    "payloadHash": {
                        "algorithm": "sha256",
                        "value": Algorithm::Sha256.hash(&envelope.payload).hex(),
                    },
                    "signatures": [{
                        "signature": BASE64.encode(signature),
                        "verifier": BASE64.encode(leaf_pem.as_bytes()),
                    }],
                },
            });
            let canonicalized_body =
                serde_json_canonicalizer::to_vec(&body).map_err(|e| VerifyErrorKind::Internal(Box::new(e)))?;

            // Passing `notBefore` unconditionally would make `sigstore`'s expiry check vacuous: a ten-minute Fulcio leaf
            // verified for ever.
            Some(super::simplesigning_read::synthesized_material(
                keyless.leaf_der.clone(),
                keyless.chain_ders.iter().cloned(),
                keyless.anchor,
                canonicalized_body,
            ))
        }
    };

    Ok(Bundle {
        // The 0.1 profile: its structural check accepts an entry with no Merkle proof, the shape a cosign tag has.
        media_type: SIGSTORE_BUNDLE_V01_MEDIA_TYPE.to_owned(),
        verification_material,
        content: Some(bundle::Content::DsseEnvelope(proto)),
    })
}

#[cfg(test)]
mod tests {
    //! Verified against **committed cosign v3.1.1 output**, the precedent
    //! `simplesigning_read`'s own tests set: `include_str!`/`include_bytes!` so
    //! a moved fixture is a compile error, and the local trust root so every
    //! keyless assertion runs offline with no container.
    use super::*;
    use crate::verify::trust_root::TrustRoot;
    use ocx_oci::client::sibling_tag_reference;
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use ocx_oci::referrer::media_types::{ANNOTATION_COSIGN_BUNDLE, ANNOTATION_COSIGN_CERTIFICATE};
    use ocx_trust::{CompiledKeyless, CompiledPolicy, IdentityRule, PolicyBackend};
    use sigstore::bundle::verify::Verifier;
    use sigstore::rekor::apis::configuration::Configuration as RekorConfiguration;
    use url::Url;

    /// The `.att` cosign tag cosign v3.1.1 wrote, and the DSSE envelope its one
    /// layer holds. Captured by `generate.py::_capture_attestation_cosign_tag`.
    const ATT_MANIFEST: &str =
        include_str!("../../../../test/tests/fixtures/golden/attestation_cosign_tag_key_manifest.json");
    const ATT_ENVELOPE: &[u8] =
        include_bytes!("../../../../test/tests/fixtures/golden/attestation_cosign_tag_key_envelope.json");
    const COSIGN_PUBLIC_KEY_PEM: &str = include_str!("../../../../test/tests/fixtures/golden/keys/cosign.pub");
    const TRUSTED_ROOT_JSON: &[u8] = include_bytes!("../../../../test/sigstore/trusted_root.json");

    /// cosign's **keyless** DSSE bundle, the source of the certificate and the
    /// envelope the keyless test repackages into an `.att` layer. cosign v3.1.1
    /// cannot write that layer itself (`ATT_CERTIFICATE_GAP`), so the material
    /// is cosign's even though the packaging is this test's — and the packaging
    /// is exactly the one `ATT_MANIFEST` pins.
    const KEYLESS_BUNDLE: &str = include_str!("../../../../test/tests/fixtures/golden/keyless_bundle.json");

    /// The rogue-CA leaf D authored for the simplesigning chain test, borrowed
    /// here for the same job: a certificate carrying the golden SAN and issuer
    /// that does **not** chain to the committed Fulcio root, so nothing
    /// downstream of the chain check can be what refuses it.
    const UNTRUSTED_CA_MANIFEST: &str =
        include_str!("../../../../test/tests/fixtures/simplesigning/untrusted_ca_manifest.json");

    /// The local stack's Rekor **signer**, committed beside its public half and
    /// deliberately not a secret (`test/sigstore/README.md`).
    ///
    /// It is what lets a test mint a Signed Entry Timestamp over an entry of its
    /// own choosing. Without it the only SET-valid entry available is the golden
    /// bundle's own, and every negative below — a body about another envelope, an
    /// `integratedTime` outside the certificate's window — would red at the SET
    /// check instead of at the gate it is aimed at, proving nothing about either.
    const REKOR_PRIVATE_KEY_PEM: &str = include_str!("../../../../test/sigstore/keys/rekor.key.pem");

    /// The subject manifest every golden fixture signs, byte-for-byte —
    /// `push_minimal_image` over the fixed payload `b"ocx-golden-subject"`.
    /// Reproduced rather than committed, exactly as `pipeline`'s copy is, and
    /// tied to the fixtures by `the_att_fixture_binds_the_golden_subject`.
    const GOLDEN_SUBJECT_MANIFEST: &str = concat!(
        r#"{"schemaVersion": 2, "mediaType": "application/vnd.oci.image.manifest.v1+json", "#,
        r#""config": {"mediaType": "application/vnd.oci.empty.v1+json", "#,
        r#""digest": "sha256:44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a", "size": 2}, "#,
        r#""layers": [{"mediaType": "application/octet-stream", "#,
        r#""digest": "sha256:ee88d8a4c22bbe871bcee1c56bcc02377e249363600edcaf096ad7a5a862149f", "size": 18}]}"#,
    );

    /// The SAN and Fulcio issuer of the golden keyless leaf, as the test stack
    /// minted it — the pair `identity.rs` and `pipeline` both pin.
    const GOLDEN_IDENTITY: &str = "ocx-test@example.com";
    const GOLDEN_ISSUER: &str = "http://dex:5556/dex";

    const CYCLONEDX: &str = "https://cyclonedx.org/bom";
    const COSIGN_SIGN: &str = "https://sigstore.dev/cosign/sign/v1";

    fn golden_subject() -> Digest {
        Algorithm::Sha256.hash(GOLDEN_SUBJECT_MANIFEST.as_bytes())
    }

    fn layer_of(manifest: &str) -> Descriptor {
        let parsed: ImageManifest = serde_json::from_str(manifest).expect("manifest parses");
        parsed
            .layers
            .into_iter()
            .next()
            .expect("the cosign tag carries one layer")
    }

    fn verifier() -> Verifier {
        Verifier::new(
            RekorConfiguration::default(),
            TrustRoot::load_trusted_root_json(TRUSTED_ROOT_JSON).expect("the committed trusted root loads"),
        )
        .expect("the trusted root builds a verifier")
    }

    fn key_policy(pem: &str) -> CompiledPolicy {
        CompiledPolicy {
            builder: None,
            backends: vec![PolicyBackend::Key(
                sigstore::crypto::CosignVerificationKey::try_from_pem(pem.as_bytes()).expect("an SPKI PEM"),
            )],
        }
    }

    fn keyless_policy(identity: &str, issuer: &str) -> CompiledPolicy {
        CompiledPolicy {
            builder: None,
            backends: vec![PolicyBackend::Keyless(CompiledKeyless {
                instance: ocx_trust::SigstoreAuthority::public(),
                identity: Some(IdentityRule::Exact(identity.to_owned())),
                issuer: issuer.to_owned(),
                claims: Vec::new(),
            })],
        }
    }

    /// The committed local trust root, which pins the local Rekor public key —
    /// so a `dev.sigstore.cosign/bundle` annotation's SET verifies here with no
    /// container and no network.
    fn trust_root() -> TrustRoot {
        TrustRoot::load_trusted_root_json(TRUSTED_ROOT_JSON).expect("the committed trusted root loads")
    }

    fn rekor_url() -> Url {
        Url::parse("http://127.0.0.1:3000").expect("rekor url")
    }

    /// The default gate: transparency evidence is required, and an unpinned
    /// Rekor key would have to be fetched (which `offline` forbids, so no test
    /// can silently reach the network). The committed root pins the local key,
    /// so the real path is exercised rather than skipped.
    fn gate<'a>(
        verifier: &'a Verifier,
        policies: &'a [CompiledPolicy],
        root: &'a TrustRoot,
        rekor_url: &'a Url,
    ) -> CosignTagVerification<'a> {
        CosignTagVerification {
            verifier,
            policies,
            trust_root: root,
            rekor_url,
            offline: true,
            allow_unlogged: false,
            rekor_keys: crate::verify::pipeline::RekorKeyMemo::default(),
        }
    }

    /// The same gate with `--allow-unlogged-signature`, which lifts the evidence
    /// requirement and — the tests below are what hold this — nothing else.
    fn permissive_gate<'a>(
        verifier: &'a Verifier,
        policies: &'a [CompiledPolicy],
        root: &'a TrustRoot,
        rekor_url: &'a Url,
    ) -> CosignTagVerification<'a> {
        CosignTagVerification {
            allow_unlogged: true,
            ..gate(verifier, policies, root, rekor_url)
        }
    }

    /// The golden keyless bundle's own DSSE envelope, re-serialized as the layer
    /// body an `.att` cosign tag carries.
    fn golden_envelope() -> Vec<u8> {
        let bundle: serde_json::Value = serde_json::from_str(KEYLESS_BUNDLE).expect("the golden bundle is JSON");
        serde_json::to_vec(
            bundle
                .get("dsseEnvelope")
                .expect("a keyless bundle carries a DSSE envelope"),
        )
        .expect("the envelope re-serializes")
    }

    /// The golden keyless bundle's own Fulcio leaf, as the annotation carries it.
    fn golden_certificate_pem() -> String {
        let bundle: serde_json::Value = serde_json::from_str(KEYLESS_BUNDLE).expect("the golden bundle is JSON");
        let der = BASE64
            .decode(
                bundle
                    .pointer("/verificationMaterial/certificate/rawBytes")
                    .and_then(serde_json::Value::as_str)
                    .expect("a keyless bundle carries a certificate"),
            )
            .expect("rawBytes is base64");
        pem::encode(&pem::Pem::new("CERTIFICATE", der))
    }

    /// The golden bundle's `tlogEntries[0]`: a **real** `dsse:0.0.1` entry about
    /// the very envelope above, with a real `integratedTime`, `logIndex`,
    /// `logID` and Signed Entry Timestamp the committed trust root's Rekor key
    /// verifies.
    ///
    /// Every field is read out of the fixture rather than transcribed — a
    /// transcribed `logID` is a second source of truth, and the SET is a
    /// signature over all four.
    fn golden_entry() -> (Vec<u8>, i64, i64, String, Vec<u8>) {
        let bundle: serde_json::Value = serde_json::from_str(KEYLESS_BUNDLE).expect("the golden bundle is JSON");
        let entry = &bundle["verificationMaterial"]["tlogEntries"][0];
        let number = |field: &str| -> i64 {
            entry[field]
                .as_str()
                .expect("the entry field is a JSON string")
                .parse()
                .expect("the entry field is an integer")
        };
        let body = BASE64
            .decode(entry["canonicalizedBody"].as_str().expect("a canonical body"))
            .expect("the body is base64");
        let log_id = BASE64
            .decode(entry["logId"]["keyId"].as_str().expect("the entry names a log"))
            .expect("the log id is base64");
        let set = BASE64
            .decode(
                entry["inclusionPromise"]["signedEntryTimestamp"]
                    .as_str()
                    .expect("the golden entry carries a SET"),
            )
            .expect("the SET is base64");
        (
            body,
            number("integratedTime"),
            number("logIndex"),
            hex::encode(log_id),
            set,
        )
    }

    /// A Signed Entry Timestamp over `{body, integratedTime, logIndex, logID}`,
    /// minted with the committed local Rekor signer.
    ///
    /// The construction is `tlog::verify_set`'s read in reverse — RFC 8785 over
    /// the same four fields, ECDSA P-256 / SHA-256 in ASN.1 DER — written as a
    /// JSON literal rather than reusing that module's private `SetPayload`, so a
    /// drift in the field names is caught here instead of agreeing with itself.
    fn mint_set(body: &[u8], integrated_time: i64, log_index: i64, log_id_hex: &str) -> Vec<u8> {
        use p256::ecdsa::signature::Signer as _;
        use p256::ecdsa::{DerSignature, SigningKey};

        let payload = serde_json::json!({
            "body": BASE64.encode(body),
            "integratedTime": integrated_time,
            "logIndex": log_index,
            "logID": log_id_hex,
        });
        let canonical = serde_json_canonicalizer::to_vec(&payload).expect("the SET payload canonicalizes");
        let key = SigningKey::from(
            p256::SecretKey::from_sec1_pem(REKOR_PRIVATE_KEY_PEM).expect("the committed Rekor signer is SEC1 PEM"),
        );
        let signature: DerSignature = key.sign(&canonical);
        signature.to_bytes().to_vec()
    }

    /// The `dev.sigstore.cosign/bundle` annotation, in the Go struct tags cosign
    /// spells it with — the read twin of `sign::simplesigning_write`'s writer.
    fn offline_bundle_annotation(
        body: &[u8],
        integrated_time: i64,
        log_index: i64,
        log_id_hex: &str,
        set: &[u8],
    ) -> String {
        serde_json::json!({
            "SignedEntryTimestamp": BASE64.encode(set),
            "Payload": {
                "body": BASE64.encode(body),
                "integratedTime": integrated_time,
                "logIndex": log_index,
                "logID": log_id_hex,
            }
        })
        .to_string()
    }

    /// The annotation for the golden entry, verbatim: cosign's own body, cosign's
    /// own SET, nothing minted.
    fn golden_bundle_annotation() -> String {
        let (body, integrated_time, log_index, log_id, set) = golden_entry();
        offline_bundle_annotation(&body, integrated_time, log_index, &log_id, &set)
    }

    /// The keyless `.att` layer cosign 2.x wrote and cosign 3.1.1 cannot: the
    /// golden bundle's own DSSE envelope as the layer body, its own Fulcio leaf
    /// as the [`ANNOTATION_COSIGN_CERTIFICATE`] annotation, and its own
    /// transparency-log entry as the [`ANNOTATION_COSIGN_BUNDLE`] one.
    ///
    /// Returns the manifest JSON and the envelope bytes, so the caller seeds the
    /// same two artifacts a captured fixture would give it.
    fn keyless_att_cosign_tag() -> (String, Vec<u8>) {
        keyless_att_cosign_tag_with(
            &golden_certificate_pem(),
            golden_envelope(),
            Some(golden_bundle_annotation()),
        )
    }

    /// The same layer, with each of its three annotations open to substitution:
    /// a rogue certificate, a tampered envelope, a spliced or absent log entry.
    fn keyless_att_cosign_tag_with(
        certificate_pem: &str,
        envelope: Vec<u8>,
        bundle_annotation: Option<String>,
    ) -> (String, Vec<u8>) {
        let mut annotations = serde_json::Map::new();
        annotations.insert(
            ANNOTATION_COSIGN_CERTIFICATE.to_owned(),
            serde_json::Value::String(certificate_pem.to_owned()),
        );
        if let Some(annotation) = bundle_annotation {
            annotations.insert(
                ANNOTATION_COSIGN_BUNDLE.to_owned(),
                serde_json::Value::String(annotation),
            );
        }

        let manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "size": 0,
                "digest": Algorithm::Sha256.hash(b"").to_string(),
            },
            "layers": [{
                "mediaType": DSSE_ENVELOPE_MEDIA_TYPE,
                "size": envelope.len(),
                "digest": Algorithm::Sha256.hash(&envelope).to_string(),
                "annotations": annotations,
            }],
        });
        (manifest.to_string(), envelope)
    }

    /// Seed the `sha256-<hex>.att` tag and its envelope blob, so a test drives
    /// the real discovery door rather than calling the layer verifier directly.
    fn seed_att_tag(subject: &Digest, manifest: &str, envelope: &[u8]) -> (StubTransportData, native::Reference) {
        let image: native::Reference = "registry.example.com/ocx/tool:1.0".parse().expect("stub reference");
        let layer = layer_of(manifest);
        let data = StubTransportData::new();
        {
            let mut inner = data.write();
            inner.blobs.insert(layer.digest.clone(), envelope.to_vec());
            let tag_ref = sibling_tag_reference(
                &image,
                super::super::simplesigning_read::cosign_tag(subject, CosignTagKind::Attestation),
            );
            inner.manifests.insert(
                tag_ref.to_string(),
                (manifest.as_bytes().to_vec(), layer.digest.clone()),
            );
        }
        (data, image)
    }

    async fn read_tag_with(
        data: StubTransportData,
        image: &native::Reference,
        subject: &Digest,
        verify: &CosignTagVerification<'_>,
        predicate_type: Option<&PredicateType>,
    ) -> Option<AttestationCosignTagScan> {
        let transport = StubTransport::new(data);
        read_attestation_cosign_tag(
            &transport,
            image,
            subject,
            GOLDEN_SUBJECT_MANIFEST.as_bytes(),
            verify,
            predicate_type,
            u64::MAX,
            usize::MAX,
        )
        .await
        .expect("the cosign tag read does not fault")
    }

    /// The tag door under the default gate: transparency evidence required.
    async fn read_tag(
        data: StubTransportData,
        image: &native::Reference,
        subject: &Digest,
        policies: &[CompiledPolicy],
        predicate_type: Option<&PredicateType>,
    ) -> Option<AttestationCosignTagScan> {
        let verifier = verifier();
        let root = trust_root();
        let url = rekor_url();
        read_tag_with(
            data,
            image,
            subject,
            &gate(&verifier, policies, &root, &url),
            predicate_type,
        )
        .await
    }

    /// The same door under `--allow-unlogged-signature`.
    async fn read_tag_unlogged(
        data: StubTransportData,
        image: &native::Reference,
        subject: &Digest,
        policies: &[CompiledPolicy],
        predicate_type: Option<&PredicateType>,
    ) -> Option<AttestationCosignTagScan> {
        let verifier = verifier();
        let root = trust_root();
        let url = rekor_url();
        read_tag_with(
            data,
            image,
            subject,
            &permissive_gate(&verifier, policies, &root, &url),
            predicate_type,
        )
        .await
    }

    /// The one refusal a scan recorded, or a panic naming what it recorded
    /// instead. Every negative below asserts on a *kind*, never on `is_err()`:
    /// a refusal for a parse or chain reason would satisfy a bare "an error
    /// happened" while proving the gate under test never ran.
    fn sole_refusal(scan: &AttestationCosignTagScan) -> &VerifyErrorKind {
        assert!(scan.matches.is_empty(), "expected no match, got {:?}", scan.matches);
        match scan.refused.as_slice() {
            [only] => &only.reason,
            other => panic!("expected exactly one refusal, got {other:?}"),
        }
    }

    /// Ties the committed fixture to the reproduced subject bytes before
    /// anything is built on either. Without it every assertion below could pass
    /// against a Statement bound to some other manifest, because the harness
    /// supplies both halves.
    #[test]
    fn the_att_fixture_binds_the_golden_subject() {
        let envelope = DsseEnvelope::parse(ATT_ENVELOPE).expect("the committed envelope parses");
        let statement: serde_json::Value = serde_json::from_slice(&envelope.payload).expect("the payload is JSON");
        assert_eq!(
            format!(
                "sha256:{}",
                statement
                    .pointer("/subject/0/digest/sha256")
                    .and_then(serde_json::Value::as_str)
                    .expect("the Statement binds a subject")
            ),
            golden_subject().to_string(),
            "the reproduced subject manifest must hash to the digest the `.att` Statement names",
        );
        // The envelope is committed VERBATIM (`provenance.json`), so the
        // manifest's layer digest is over exactly these bytes. Without this,
        // a regeneration that reformatted the envelope keeps every test here
        // green — they seed the blob under the recomputed digest — while a real
        // registry serves the recorded digest and the read fails.
        assert_eq!(
            Algorithm::Sha256.hash(ATT_ENVELOPE).to_string(),
            layer_of(ATT_MANIFEST).digest,
            "the committed envelope must be the bytes the committed manifest's layer addresses",
        );
    }

    /// The measured evidence for outcome (B), asserted on the bytes rather than
    /// left in prose: cosign's `.att` manifest declares **no** `artifactType`
    /// and **no** `subject`, so no referrer listing can reach it and there is no
    /// attestation artifact type for `pipeline`'s client-side filter to match.
    /// A future cosign that grows either must fail here, not silently leave the
    /// tag door as the only one.
    #[test]
    fn a_cosign_att_cosign_tag_is_reachable_by_tag_and_by_nothing_else() {
        let manifest: serde_json::Value = serde_json::from_str(ATT_MANIFEST).expect("the fixture is JSON");
        assert!(
            manifest.get("artifactType").is_none(),
            "cosign grew an attestation artifactType; referrer discovery must then be revisited",
        );
        assert!(
            manifest.get("subject").is_none(),
            "cosign started writing a subject on `.att`; it would then be a referrer",
        );
        assert_eq!(layer_of(ATT_MANIFEST).media_type, DSSE_ENVELOPE_MEDIA_TYPE);
    }

    /// **§WP5, `.att` key mode.** cosign's own `sha256-<hex>.att` cosign tag is
    /// discovered by tag and verified against a `PolicyBackend::Key`.
    ///
    /// The assertion is on the returned match, not on "no error": it pins the
    /// signed predicateType, the subject the Statement bound, the layer that
    /// carried it, and that both identity fields are absent because a key-mode
    /// envelope has no certificate to read them from.
    #[tokio::test]
    async fn a_cosign_att_cosign_tag_verifies_against_a_pinned_key() {
        let subject = golden_subject();
        let (data, image) = seed_att_tag(&subject, ATT_MANIFEST, ATT_ENVELOPE);
        let scan = read_tag(data, &image, &subject, &[key_policy(COSIGN_PUBLIC_KEY_PEM)], None)
            .await
            .expect("the `.att` tag exists");

        assert!(scan.refused.is_empty(), "nothing was refused: {:?}", scan.refused);
        assert_eq!(scan.matches.len(), 1);
        let found = &scan.matches[0];
        assert_eq!(found.attestation.predicate_type, CYCLONEDX);
        assert_eq!(found.attestation.subject_digest, subject);
        assert_eq!(found.verified.result.subject_digest, subject);
        assert_eq!(
            found.verified.result.referrer_digest.to_string(),
            layer_of(ATT_MANIFEST).digest
        );
        assert_eq!(found.verified.result.key_backend, KeyBackendKind::File);
        assert_eq!(found.verified.result.discovery_method, DiscoveryMethod::CosignTag);
        assert_eq!(found.verified.result.certificate_identity, None);
        assert_eq!(found.verified.result.certificate_oidc_issuer, None);
        // No transparency evidence is credited on this path, so neither is
        // invented — the synthetic entry `cosign_tag_bundle` builds is never
        // reported.
        assert_eq!(found.verified.result.signed_at, None);
        assert_eq!(found.verified.result.rekor_log_index, None);
    }

    /// The DSSE signature is genuinely checked: the same cosign tag under a policy
    /// naming a *different* key is refused.
    ///
    /// Paired with the test above on purpose — an always-Ok signature check
    /// passes the first, an always-Err one passes this, and only the pair shows
    /// the verdict tracks the key.
    ///
    /// `signature_invalid`, not `identity_mismatch`: a key *was* tried and did
    /// not verify, which is what [`identity::matching_key_policies`] reports and
    /// what a caller scripting 65 as "this artifact did not verify" can act on.
    /// The identity kind is reserved there for a policy set naming no key at all.
    #[tokio::test]
    async fn an_att_cosign_tag_is_refused_by_a_policy_naming_another_key() {
        use p256::ecdsa::SigningKey;
        use p256::elliptic_curve::rand_core::OsRng;
        use p256::pkcs8::EncodePublicKey as _;

        let other = SigningKey::random(&mut OsRng);
        let other_pem = other
            .verifying_key()
            .to_public_key_pem(p256::pkcs8::LineEnding::LF)
            .expect("a P-256 public key encodes as SPKI PEM");

        let subject = golden_subject();
        let (data, image) = seed_att_tag(&subject, ATT_MANIFEST, ATT_ENVELOPE);
        let scan = read_tag(data, &image, &subject, &[key_policy(&other_pem)], None)
            .await
            .expect("the `.att` tag exists");

        assert!(
            matches!(sole_refusal(&scan), VerifyErrorKind::SignatureInvalid),
            "another key must not verify cosign's envelope: {:?}",
            scan.refused,
        );
    }

    /// The cross-subject splice guard. A genuine attestation of *another*
    /// manifest, re-attached under this subject's `.att` tag, is valid in every
    /// other respect — the Statement's own subject binding is the only thing
    /// that refuses it.
    #[tokio::test]
    async fn an_att_cosign_tag_bound_to_another_manifest_is_refused() {
        let foreign = Algorithm::Sha256.hash(b"some other manifest entirely");
        let (data, image) = seed_att_tag(&foreign, ATT_MANIFEST, ATT_ENVELOPE);
        let scan = read_tag(data, &image, &foreign, &[key_policy(COSIGN_PUBLIC_KEY_PEM)], None)
            .await
            .expect("the `.att` tag exists");

        assert!(scan.matches.is_empty());
        assert!(
            matches!(
                scan.refused.as_slice(),
                [RefusedCandidate {
                    reason: VerifyErrorKind::StatementSubjectMismatch { .. },
                    ..
                }]
            ),
            "expected a subject-binding refusal, got {:?}",
            scan.refused
        );
    }

    /// **S-017 on the `.att` door.** A narrowing miss is neither a match nor a
    /// defect: asking for a predicateType this cosign tag does not carry yields an
    /// empty scan with **nothing refused**, so a caller reports not-found
    /// rather than a malformed candidate.
    #[tokio::test]
    async fn an_att_cosign_tag_of_another_predicate_type_narrows_without_refusing() {
        let subject = golden_subject();
        let (data, image) = seed_att_tag(&subject, ATT_MANIFEST, ATT_ENVELOPE);
        let wanted = PredicateType::Uri(COSIGN_SIGN.to_owned());
        let scan = read_tag(
            data,
            &image,
            &subject,
            &[key_policy(COSIGN_PUBLIC_KEY_PEM)],
            Some(&wanted),
        )
        .await
        .expect("the `.att` tag exists");

        assert!(scan.matches.is_empty());
        assert!(
            scan.refused.is_empty(),
            "a narrowing miss records no refusal: {:?}",
            scan.refused
        );
    }

    /// An absent tag is "no legacy attestation", never an error — the
    /// overwhelmingly common case, and the one that must not cost a verdict.
    #[tokio::test]
    async fn an_absent_att_tag_is_not_an_error() {
        let subject = golden_subject();
        let image: native::Reference = "registry.example.com/ocx/tool:1.0".parse().expect("stub reference");
        let scan = read_tag(
            StubTransportData::new(),
            &image,
            &subject,
            &[key_policy(COSIGN_PUBLIC_KEY_PEM)],
            None,
        )
        .await;
        assert!(scan.is_none(), "a missing `.att` tag reads as absent, not as a fault");
    }

    /// **§WP5, `.att` keyless.** The shape cosign 2.x's `attest` wrote — a DSSE
    /// envelope layer, a `dev.sigstore.cosign/certificate` annotation and a
    /// `dev.sigstore.cosign/bundle` one — passes the full keyless gate: chain to
    /// the committed trust root, embedded SCT, the DSSE signature over the PAE,
    /// SAN + OIDC issuer, the logged body bound to this envelope, and the
    /// certificate's window against the entry's own `integratedTime`.
    ///
    /// The identity and issuer are read back off the certificate that just
    /// passed all of it, and the instant and the log position off the entry that
    /// just passed the SET check — so a pass proves the gate ran on real
    /// material rather than that a call returned `Ok`. Every reported value is
    /// read out of the fixture rather than transcribed.
    #[tokio::test]
    async fn a_keyless_att_cosign_tag_passes_the_full_keyless_gate() {
        let subject = golden_subject();
        let (manifest, envelope) = keyless_att_cosign_tag();
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let scan = read_tag(
            data,
            &image,
            &subject,
            &[keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)],
            None,
        )
        .await
        .expect("the `.att` tag exists");

        assert!(scan.refused.is_empty(), "nothing was refused: {:?}", scan.refused);
        assert_eq!(scan.matches.len(), 1);
        let found = &scan.matches[0];
        assert_eq!(found.verified.result.key_backend, KeyBackendKind::Keyless);
        assert_eq!(
            found.verified.result.certificate_identity.as_deref(),
            Some(GOLDEN_IDENTITY)
        );
        assert_eq!(
            found.verified.result.certificate_oidc_issuer.as_deref(),
            Some(GOLDEN_ISSUER)
        );
        // The golden keyless capture is cosign's own image *signature*: an
        // in-toto Statement with the cosign/sign predicateType. Asserted so the
        // test is pinned to the material it actually repackaged.
        assert_eq!(found.attestation.predicate_type, COSIGN_SIGN);

        let (_, integrated_time, log_index, ..) = golden_entry();
        assert_eq!(
            found.verified.result.signed_at,
            Some(u64::try_from(integrated_time).expect("the fixture's instant is non-negative")),
            "the entry's own integratedTime is the only signing instant there is",
        );
        assert_eq!(
            found.verified.result.rekor_log_index,
            Some(u64::try_from(log_index).expect("the fixture's log index is non-negative")),
        );
    }

    /// **The evidence gate, and the pair that makes either half mean anything.**
    /// The same keyless layer with **no** `dev.sigstore.cosign/bundle`
    /// annotation is refused by default and verifies under
    /// `--allow-unlogged-signature`.
    ///
    /// Alone, the refusal is satisfied by a gate that refuses every keyless
    /// `.att`; alone, the acceptance is satisfied by one that refuses none.
    /// Asserted as `SignatureInvalid` rather than as "an error", because a
    /// refusal for a parse or chain reason would pass a bare `is_err()` while
    /// proving the gate never ran.
    ///
    /// Both absences are asserted on the accepting half too: nothing
    /// timestamped this envelope, so a flag that bought acceptance *and*
    /// invented a signing instant would be worse than the contract it replaced.
    #[tokio::test]
    async fn a_keyless_att_cosign_tag_with_no_transparency_evidence_is_refused_unless_opted_out() {
        let subject = golden_subject();
        let (manifest, envelope) = keyless_att_cosign_tag_with(&golden_certificate_pem(), golden_envelope(), None);
        let policies = [keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)];

        // The layer really is the no-evidence shape: assert it before asserting
        // anything about how it is judged.
        assert!(
            layer_of(&manifest)
                .annotations
                .as_ref()
                .is_none_or(|annotations| !annotations.contains_key(ANNOTATION_COSIGN_BUNDLE)),
            "this half of the pair must carry no offline Rekor bundle",
        );

        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let refused = read_tag(data, &image, &subject, &policies, None)
            .await
            .expect("the `.att` tag exists");
        assert!(
            matches!(sole_refusal(&refused), VerifyErrorKind::SignatureInvalid),
            "a keyless `.att` with no transparency-log evidence must be refused: {:?}",
            refused.refused,
        );

        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let accepted = read_tag_unlogged(data, &image, &subject, &policies, None)
            .await
            .expect("the `.att` tag exists");
        assert!(
            accepted.refused.is_empty(),
            "the opt-out must bring back the layer the gate refuses: {:?}",
            accepted.refused
        );
        assert_eq!(accepted.matches.len(), 1);
        let found = &accepted.matches[0];
        assert_eq!(found.verified.result.key_backend, KeyBackendKind::Keyless);
        assert_eq!(
            found.verified.result.certificate_identity.as_deref(),
            Some(GOLDEN_IDENTITY)
        );
        assert_eq!(
            found.verified.result.signed_at, None,
            "the opt-out accepts an envelope nothing timestamps; it must not report an instant",
        );
        assert_eq!(
            found.verified.result.rekor_log_index, None,
            "the opt-out accepts an envelope no log holds; it must not report a log position",
        );
    }

    /// **The logged body must be about *this* envelope.** A real SET over a real
    /// entry for another artifact proves nothing about the bytes in hand, so the
    /// `dsse:0.0.1` body is bound to the envelope's payload and its signature.
    ///
    /// Both spliced bodies are minted with the committed Rekor signer, so their
    /// SETs are genuine and the SET check passes — which is what makes
    /// `TlogBindingMismatch`, rather than `RekorSetInvalid`, the proof that the
    /// binding is what refused them. The golden entry beside them (the test
    /// above) is the accepting half.
    #[tokio::test]
    async fn a_logged_body_about_another_envelope_is_refused() {
        let subject = golden_subject();
        let policies = [keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)];
        let (body, integrated_time, log_index, log_id, _) = golden_entry();
        let genuine: serde_json::Value = serde_json::from_slice(&body).expect("the golden body is JSON");

        // A body about another artifact: the same entry with a `payloadHash`
        // that is a real SHA-256 of other bytes rather than a value chosen to
        // differ.
        let mut other_payload = genuine.clone();
        other_payload["spec"]["payloadHash"]["value"] = serde_json::Value::String(
            Algorithm::Sha256
                .hash(b"some other statement entirely")
                .hex()
                .to_owned(),
        );
        // The same entry re-pointed at another signature over the same bytes.
        let mut other_signature = genuine.clone();
        other_signature["spec"]["signatures"][0]["signature"] =
            serde_json::Value::String(BASE64.encode(b"not the signature this envelope carries"));

        for (label, spliced) in [("payloadHash", other_payload), ("signature", other_signature)] {
            let spliced = serde_json::to_vec(&spliced).expect("the spliced body serializes");
            assert_ne!(spliced, body, "the {label} mutation must land, or this asserts nothing");
            let annotation = offline_bundle_annotation(
                &spliced,
                integrated_time,
                log_index,
                &log_id,
                &mint_set(&spliced, integrated_time, log_index, &log_id),
            );
            let (manifest, envelope) =
                keyless_att_cosign_tag_with(&golden_certificate_pem(), golden_envelope(), Some(annotation));
            let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
            let scan = read_tag(data, &image, &subject, &policies, None)
                .await
                .expect("the `.att` tag exists");
            assert!(
                matches!(sole_refusal(&scan), VerifyErrorKind::TlogBindingMismatch),
                "a logged body with a spliced {label} must not bind: {:?}",
                scan.refused,
            );
        }
    }

    /// **The anchor is the log's instant, not the certificate's own claim.**
    ///
    /// A genuine, SET-valid entry whose `integratedTime` falls an hour past the
    /// leaf's ten-minute window is refused. This is the test the old contract
    /// could not have failed: `cosign_tag_bundle` hardcoded the certificate's own
    /// `notBefore` as the entry's `integrated_time` and `verify_keyless` passed
    /// the same value as the signing instant, so both the library's expiry check
    /// and OCX's own asked the certificate when it was valid and then judged the
    /// certificate against that answer. Every `integratedTime` verified,
    /// including this one.
    ///
    /// The refusal arrives as `cert_chain_invalid` because `sigstore` reaches it
    /// first — it builds the chain *at* the anchor, and a leaf that was not yet
    /// valid then does not chain. That it can now fail at all is the point; OCX's
    /// own re-assertion of row 13 sits behind it as the redundancy CVE-2024-55655
    /// exists for.
    #[tokio::test]
    async fn an_entry_outside_the_certificate_window_is_refused() {
        let subject = golden_subject();
        let (body, integrated_time, log_index, log_id, _) = golden_entry();
        // Read the window off the fixture's own certificate rather than
        // transcribing it, then step an hour past `notAfter`.
        let leaf = layer_certificate(&layer_of(&keyless_att_cosign_tag().0))
            .expect("the layer carries a certificate")
            .expect("the layer carries a certificate");
        let cert = parse_certificate(&leaf).expect("the golden leaf parses");
        let not_after =
            i64::try_from(cert.tbs_certificate.validity.not_after.to_unix_duration().as_secs()).expect("a real window");
        let outside = not_after + 3600;
        assert!(
            integrated_time <= not_after,
            "the genuine entry must be inside the window, or the pair proves nothing",
        );

        let annotation = offline_bundle_annotation(
            &body,
            outside,
            log_index,
            &log_id,
            &mint_set(&body, outside, log_index, &log_id),
        );
        let (manifest, envelope) =
            keyless_att_cosign_tag_with(&golden_certificate_pem(), golden_envelope(), Some(annotation));
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let scan = read_tag(
            data,
            &image,
            &subject,
            &[keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)],
            None,
        )
        .await
        .expect("the `.att` tag exists");
        assert!(
            matches!(sole_refusal(&scan), VerifyErrorKind::CertChainInvalid),
            "an entry outside the leaf's window must be refused: {:?}",
            scan.refused,
        );
    }

    /// **The chain gate.** A keyless `.att` whose certificate does not chain to
    /// the committed Fulcio root is refused with `cert_chain_invalid`.
    ///
    /// The rogue leaf carries the *same* SAN and OIDC issuer as the genuine one,
    /// so nothing downstream of the chain check can be what refuses it — the
    /// identity gate would accept this certificate. Run under the opt-out, so
    /// the missing-entry refusal (which is also a refusal, and would be reached
    /// on this layer) cannot be what the verdict reports.
    #[tokio::test]
    async fn a_keyless_att_certificate_outside_the_fulcio_root_is_refused() {
        let rogue = layer_of(UNTRUSTED_CA_MANIFEST)
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.get(ANNOTATION_COSIGN_CERTIFICATE).cloned())
            .expect("the fixture carries a certificate");
        let cert = parse_certificate(&pem::parse(&rogue).expect("the rogue annotation is PEM").into_contents())
            .expect("the rogue certificate parses");
        assert_eq!(
            subject_identity(&cert).as_deref(),
            Some(GOLDEN_IDENTITY),
            "the rogue certificate must be identity-acceptable, or the chain is not what refuses it",
        );
        assert_eq!(oidc_issuer(&cert).as_deref(), Some(GOLDEN_ISSUER));

        let subject = golden_subject();
        let (manifest, envelope) = keyless_att_cosign_tag_with(&rogue, golden_envelope(), None);
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let scan = read_tag_unlogged(
            data,
            &image,
            &subject,
            &[keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)],
            None,
        )
        .await
        .expect("the `.att` tag exists");
        assert!(
            matches!(sole_refusal(&scan), VerifyErrorKind::CertChainInvalid),
            "a certificate outside the trust root must be refused: {:?}",
            scan.refused,
        );
    }

    /// **The delegated signature check.** The genuine certificate over an
    /// envelope with one flipped signature byte is refused.
    ///
    /// Separate from the chain test on purpose — chain, SCT and signature are
    /// one delegated `sigstore` call, so only two inputs that break different
    /// halves of it can tell the halves apart. Run under the opt-out for the
    /// same reason as the chain test: `SignatureInvalid` is also the
    /// missing-entry refusal's kind, so the flag is what makes this verdict
    /// attributable to the signature.
    #[tokio::test]
    async fn a_tampered_att_envelope_signature_is_refused() {
        let genuine = golden_envelope();
        let mut parsed: serde_json::Value = serde_json::from_slice(&genuine).expect("the envelope is JSON");
        let signature = parsed["signatures"][0]["sig"].as_str().expect("a base64 signature");
        let mut raw = BASE64.decode(signature).expect("the signature is base64");
        let last = raw.len() - 1;
        raw[last] ^= 0x01;
        parsed["signatures"][0]["sig"] = serde_json::Value::String(BASE64.encode(&raw));
        let tampered = serde_json::to_vec(&parsed).expect("the envelope re-serializes");
        assert_ne!(tampered, genuine, "the mutation must land, or this asserts nothing");

        let subject = golden_subject();
        let (manifest, envelope) = keyless_att_cosign_tag_with(&golden_certificate_pem(), tampered, None);
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let scan = read_tag_unlogged(
            data,
            &image,
            &subject,
            &[keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)],
            None,
        )
        .await
        .expect("the `.att` tag exists");
        assert!(
            matches!(sole_refusal(&scan), VerifyErrorKind::SignatureInvalid),
            "a tampered envelope signature must be refused: {:?}",
            scan.refused,
        );
    }

    /// **#103 on the keyless arm.** A `builder`-pinned trust policy is enforced
    /// for a keyless `.att`, not only for the key-mode one beside it.
    ///
    /// Driven at [`verify_keyless`] rather than through the tag door, because no
    /// committed fixture carries keyless-signed SLSA provenance: the golden
    /// keyless envelope is cosign's image-signature Statement, which the pin is
    /// deliberately inert on, and a Fulcio leaf cannot be re-signed over other
    /// bytes. What the seam proves is the wiring — that the *matched* policy set
    /// reaches [`dsse::enforce_builder_pin`] at all, which is what discarding
    /// [`matching_policies`]'s return value silently cost. The pin's own refusal
    /// logic is `dsse`'s and is tested there.
    ///
    /// Both directions, over the same real certificate, bundle and subject: the
    /// pin the provenance names verifies, another pin refuses.
    #[tokio::test]
    async fn a_builder_pinned_policy_is_enforced_on_the_keyless_att_arm() {
        const BUILDER: &str = "https://github.com/ocx-sh/ocx/.github/workflows/release.yml@refs/heads/main";

        // A provenance attestation, standing in for the one no fixture carries.
        // Only `enforce_builder_pin` reads it; every cryptographic input below
        // is the genuine golden material.
        let provenance = |builder: &str| dsse::VerifiedAttestation {
            predicate_type: "https://slsa.dev/provenance/v1".to_owned(),
            payload: Vec::new(),
            predicate: serde_json::value::RawValue::from_string(
                serde_json::json!({ "runDetails": { "builder": { "id": builder } } }).to_string(),
            )
            .expect("the predicate is JSON"),
            subject_digest: golden_subject(),
        };

        // No bundle annotation, and the opt-out below is what makes that legal:
        // the fabricated attestation carries no payload for the logged body to
        // bind to, and the pin is what this test is aimed at.
        let layer = layer_of(&keyless_att_cosign_tag_with(&golden_certificate_pem(), golden_envelope(), None).0);
        let envelope = DsseEnvelope::parse(&golden_envelope()).expect("the golden envelope parses");
        let signature = envelope.signatures[0].sig.clone();
        let verifier = verifier();
        let root = trust_root();
        let url = rekor_url();

        for (pin, expected_pass) in [(BUILDER, true), ("https://elsewhere.example/build", false)] {
            let policies = [CompiledPolicy {
                builder: Some(pin.to_owned()),
                backends: vec![PolicyBackend::Keyless(CompiledKeyless {
                    instance: ocx_trust::SigstoreAuthority::public(),
                    identity: Some(IdentityRule::Exact(GOLDEN_IDENTITY.to_owned())),
                    issuer: GOLDEN_ISSUER.to_owned(),
                    claims: Vec::new(),
                })],
            }];
            let verify = permissive_gate(&verifier, &policies, &root, &url);
            let keyless = gather_keyless(
                &layer,
                layer_certificate(&layer)
                    .expect("the layer carries a certificate")
                    .expect("the layer carries a certificate"),
                &verify,
            )
            .await
            .expect("the golden keyless material reads");
            let bundle = cosign_tag_bundle(&envelope, Some(&keyless), &signature).expect("the bundle builds");
            let verified = VerifiedEnvelope {
                attestation: provenance(BUILDER),
                signatures: envelope.signatures.clone(),
            };

            let verdict = verify_keyless(keyless, GOLDEN_SUBJECT_MANIFEST.as_bytes(), bundle, &verify, &verified).await;
            if expected_pass {
                // The signer read back off the certificate that just passed the
                // whole gate, not a bare `is_ok()`: a permissive `verify_keyless`
                // that skipped chain, SCT and identity satisfies "no error" while
                // proving nothing about what verified.
                let signer = verdict.expect("the pin the provenance names must verify");
                assert_eq!(signer.key_backend, KeyBackendKind::Keyless);
                assert_eq!(signer.certificate_identity.as_deref(), Some(GOLDEN_IDENTITY));
                assert_eq!(signer.certificate_oidc_issuer.as_deref(), Some(GOLDEN_ISSUER));
            } else {
                assert!(
                    matches!(verdict, Err(VerifyErrorKind::BuilderMismatch { .. })),
                    "a builder-pinned policy must refuse provenance from another builder: {verdict:?}",
                );
            }
        }
    }

    /// The keyless identity gate is not decorative: the same certificate under
    /// a policy naming another SAN is refused.
    #[tokio::test]
    async fn a_keyless_att_cosign_tag_is_refused_under_another_identity() {
        let subject = golden_subject();
        let (manifest, envelope) = keyless_att_cosign_tag();
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let scan = read_tag(
            data,
            &image,
            &subject,
            &[keyless_policy("someone-else@example.com", GOLDEN_ISSUER)],
            None,
        )
        .await
        .expect("the `.att` tag exists");

        assert!(scan.matches.is_empty());
        assert!(
            matches!(
                scan.refused.as_slice(),
                [RefusedCandidate {
                    reason: VerifyErrorKind::IdentityMismatch,
                    ..
                }]
            ),
            "expected an identity refusal, got {:?}",
            scan.refused
        );
    }

    /// **Byte accounting.** A descriptor refused *before* any I/O costs nothing.
    ///
    /// Both layers here are rejected from the descriptor alone — one declares a
    /// size over the 32 MiB envelope cap, the other an unparseable digest — so no
    /// connection is opened and no blob is served (neither is seeded, which is
    /// the second statement that nothing was fetched). Charging the flat cap for
    /// them, as this reader did, spends 64 MiB of a run's cross-candidate budget
    /// on two zero-cost descriptors: a hostile registry could truncate the scan
    /// for free.
    ///
    /// The assertion is the exact manifest length, not "small": a bound loose
    /// enough to pass under the old code would prove nothing.
    #[tokio::test]
    async fn a_descriptor_refused_before_any_fetch_costs_no_bytes() {
        let subject = golden_subject();
        let manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "size": 0,
                "digest": Algorithm::Sha256.hash(b"").to_string(),
            },
            "layers": [
                {
                    "mediaType": DSSE_ENVELOPE_MEDIA_TYPE,
                    "size": MAX_ATTESTATION_ENVELOPE_BYTES as u64 + 1,
                    "digest": Algorithm::Sha256.hash(b"over-cap").to_string(),
                },
                {
                    "mediaType": DSSE_ENVELOPE_MEDIA_TYPE,
                    "size": 1,
                    "digest": "not-a-digest",
                },
            ],
        })
        .to_string();

        let image: native::Reference = "registry.example.com/ocx/tool:1.0".parse().expect("stub reference");
        let data = StubTransportData::new();
        {
            let mut inner = data.write();
            let tag_ref = sibling_tag_reference(
                &image,
                super::super::simplesigning_read::cosign_tag(&subject, CosignTagKind::Attestation),
            );
            inner.manifests.insert(
                tag_ref.to_string(),
                (
                    manifest.as_bytes().to_vec(),
                    Algorithm::Sha256.hash(manifest.as_bytes()).to_string(),
                ),
            );
        }
        let calls = data.clone();
        let scan = read_tag(data, &image, &subject, &[key_policy(COSIGN_PUBLIC_KEY_PEM)], None)
            .await
            .expect("the `.att` tag exists");

        // The kinds, not the count: both are `bundle_parse_failed`, and asserting
        // that is what shows the descriptor gate refused them rather than some
        // later stage the loop happened to reach.
        assert!(
            matches!(
                scan.refused.as_slice(),
                [
                    RefusedCandidate {
                        reason: VerifyErrorKind::BundleParseFailed,
                        ..
                    },
                    RefusedCandidate {
                        reason: VerifyErrorKind::BundleParseFailed,
                        ..
                    }
                ]
            ),
            "both descriptors are refused from the descriptor alone: {:?}",
            scan.refused,
        );
        assert_eq!(
            scan.bytes_read,
            manifest.len() as u64,
            "a descriptor rejected before the fetch must cost only the manifest that listed it",
        );
        // `bytes_read` alone cannot tell "never fetched" from "fetched an
        // unseeded blob and got zero bytes" — the stub serves a missing blob as
        // empty. The transport's own call log can: it records every
        // `pull_blob_streaming`, so an empty tally is the second, independent
        // statement that no connection was opened.
        assert!(
            !calls
                .read()
                .calls
                .iter()
                .any(|call| call.starts_with("pull_blob_streaming:")),
            "no blob may be fetched for a descriptor refused before the fetch: {:?}",
            calls.read().calls,
        );
    }

    /// **#103 on the key arm.** A `builder`-pinned trust policy is enforced for
    /// a key-mode `.att` too — the arm cosign v3.1.1 actually writes, and the
    /// one that shipped with the identical omission the keyless arm was fixed
    /// for.
    ///
    /// Driven through the real tag door, over a self-signed layer: no committed
    /// fixture carries key-signed SLSA provenance, and unlike the keyless arm
    /// there is no seam below the door to call — the pin lives inline in
    /// `verify_layer`. So the test mints a P-256 key, signs the PAE of a real
    /// provenance Statement with it, and pins that key in the policy; every
    /// check the arm runs is therefore genuine, and only the builder pin varies.
    ///
    /// Both directions over one layer: the pin the provenance names verifies,
    /// another pin refuses. Deleting `enforce_builder_pin` from the key arm
    /// reds the second half.
    #[tokio::test]
    async fn a_builder_pinned_policy_is_enforced_on_the_key_att_arm() {
        use p256::ecdsa::signature::Signer as _;
        use p256::ecdsa::{DerSignature, SigningKey};
        use p256::elliptic_curve::rand_core::OsRng;
        use p256::pkcs8::EncodePublicKey as _;

        const BUILDER: &str = "https://github.com/ocx-sh/ocx/.github/workflows/release.yml@refs/heads/main";
        const PROVENANCE: &str = "https://slsa.dev/provenance/v1";

        let subject = golden_subject();
        let statement = serde_json::json!({
            "_type": "https://in-toto.io/Statement/v1",
            "subject": [{ "name": "pkg", "digest": { "sha256": subject.hex() } }],
            "predicateType": PROVENANCE,
            "predicate": { "runDetails": { "builder": { "id": BUILDER } } },
        })
        .to_string()
        .into_bytes();

        let key = SigningKey::random(&mut OsRng);
        let public_pem = key
            .verifying_key()
            .to_public_key_pem(p256::pkcs8::LineEnding::LF)
            .expect("a P-256 public key encodes as SPKI PEM");
        let signature: DerSignature = key.sign(&pae(DSSE_PAYLOAD_TYPE, &statement));
        let envelope = serde_json::to_vec(&DsseEnvelope {
            payload: statement,
            payload_type: DSSE_PAYLOAD_TYPE.to_owned(),
            signatures: vec![crate::attest::dsse::DsseSignature {
                sig: signature.to_bytes().to_vec(),
                keyid: String::new(),
            }],
        })
        .expect("the envelope serializes");

        // A key-mode `.att` layer: the envelope carries its own signature and
        // there is no certificate annotation, so `verify_layer` takes the key arm.
        let manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "size": 0,
                "digest": Algorithm::Sha256.hash(b"").to_string(),
            },
            "layers": [{
                "mediaType": DSSE_ENVELOPE_MEDIA_TYPE,
                "size": envelope.len(),
                "digest": Algorithm::Sha256.hash(&envelope).to_string(),
            }],
        })
        .to_string();

        for (pin, expected_pass) in [(BUILDER, true), ("https://elsewhere.example/build", false)] {
            let policies = [CompiledPolicy {
                builder: Some(pin.to_owned()),
                ..key_policy(&public_pem)
            }];
            let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
            let scan = read_tag(data, &image, &subject, &policies, None)
                .await
                .expect("the `.att` tag exists");

            if expected_pass {
                assert!(scan.refused.is_empty(), "nothing was refused: {:?}", scan.refused);
                assert_eq!(scan.matches.len(), 1);
                assert_eq!(scan.matches[0].attestation.predicate_type, PROVENANCE);
                assert_eq!(scan.matches[0].verified.result.key_backend, KeyBackendKind::File);
            } else {
                assert!(
                    matches!(sole_refusal(&scan), VerifyErrorKind::BuilderMismatch { .. }),
                    "a builder-pinned policy must refuse provenance from another builder: {:?}",
                    scan.refused,
                );
            }
        }
    }

    /// **The structural check runs before the transparency-log work.**
    ///
    /// A layer whose `dev.sigstore.cosign/bundle` annotation is unreadable, but
    /// whose signed predicateType is not the one asked for, must still be an
    /// `Ok(None)` narrowing miss — **not** a refusal. Reading the annotation
    /// first is what lets a registry turn `attestation_not_found` into
    /// `bundle_parse_failed` by corrupting the annotation of a document nobody
    /// asked for (S-017), and it spends a Rekor key resolution on a document
    /// already known to be the wrong type.
    ///
    /// The pair is the same corrupt layer under **no** narrowing: there the
    /// annotation genuinely is read, and genuinely does refuse. Either half
    /// alone is satisfied by a reader that never reads the annotation at all.
    #[tokio::test]
    async fn a_narrowing_miss_outruns_a_corrupt_transparency_annotation() {
        let subject = golden_subject();
        let policies = [keyless_policy(GOLDEN_IDENTITY, GOLDEN_ISSUER)];
        let (manifest, envelope) = keyless_att_cosign_tag_with(
            &golden_certificate_pem(),
            golden_envelope(),
            Some("{not a bundle annotation".to_owned()),
        );

        // The golden keyless envelope carries cosign's image-signature
        // predicateType, so asking for CycloneDX narrows it away.
        let wanted = PredicateType::Uri(CYCLONEDX.to_owned());
        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let narrowed = read_tag(data, &image, &subject, &policies, Some(&wanted))
            .await
            .expect("the `.att` tag exists");
        assert!(narrowed.matches.is_empty());
        assert!(
            narrowed.refused.is_empty(),
            "a document of another predicateType must narrow away before its annotation is read: {:?}",
            narrowed.refused,
        );

        let (data, image) = seed_att_tag(&subject, &manifest, &envelope);
        let unnarrowed = read_tag(data, &image, &subject, &policies, None)
            .await
            .expect("the `.att` tag exists");
        assert!(
            matches!(sole_refusal(&unnarrowed), VerifyErrorKind::BundleParseFailed),
            "the same corrupt annotation must still refuse when the document is the one asked for: {:?}",
            unnarrowed.refused,
        );
    }

    /// **A truncated walk says so.** Both bounds that can stop the layer loop
    /// are reported on the scan, so the caller can fail closed — a
    /// `tracing::debug!` is invisible to it, and collect-all is the mode that
    /// cannot answer "every attestation" from a prefix.
    ///
    /// Each bound is paired with the run that does **not** hit it, so neither
    /// assertion is satisfied by a reader that reports truncation always or
    /// never.
    #[tokio::test]
    async fn a_truncated_att_walk_reports_the_bound_that_stopped_it() {
        let subject = golden_subject();
        let policies = [key_policy(COSIGN_PUBLIC_KEY_PEM)];

        // The candidate cap, over a manifest repeating the one golden layer.
        let repeated = |count: usize| {
            let mut parsed: serde_json::Value = serde_json::from_str(ATT_MANIFEST).expect("the fixture is JSON");
            let layer = parsed["layers"][0].clone();
            parsed["layers"] = serde_json::Value::Array(vec![layer; count]);
            parsed.to_string()
        };

        for (count, expected) in [
            (MAX_ATTESTATION_CANDIDATES, None),
            (MAX_ATTESTATION_CANDIDATES + 1, Some(ScanStop::CandidateCap)),
        ] {
            let manifest = repeated(count);
            let (data, image) = seed_att_tag(&subject, &manifest, ATT_ENVELOPE);
            let scan = read_tag(data, &image, &subject, &policies, None)
                .await
                .expect("the `.att` tag exists");
            assert_eq!(
                scan.stop, expected,
                "{count} DSSE layers against a cap of {MAX_ATTESTATION_CANDIDATES}"
            );
            assert_eq!(
                scan.matches.len(),
                count.min(MAX_ATTESTATION_CANDIDATES),
                "the reader returns every layer it examined; dedup is the caller's",
            );
        }

        // The byte budget, over the ordinary one-layer cosign tag: a budget that
        // the manifest read alone exhausts stops the walk before its first blob.
        for (budget, expected) in [
            (u64::MAX, None),
            (ATT_MANIFEST.len() as u64, Some(ScanStop::ByteBudget)),
        ] {
            let (data, image) = seed_att_tag(&subject, ATT_MANIFEST, ATT_ENVELOPE);
            let transport = StubTransport::new(data);
            let verifier = verifier();
            let root = trust_root();
            let url = rekor_url();
            let scan = read_attestation_cosign_tag(
                &transport,
                &image,
                &subject,
                GOLDEN_SUBJECT_MANIFEST.as_bytes(),
                &gate(&verifier, &policies, &root, &url),
                None,
                budget,
                usize::MAX,
            )
            .await
            .expect("the cosign tag read does not fault")
            .expect("the `.att` tag exists");
            assert_eq!(scan.stop, expected, "byte budget {budget}");
            assert_eq!(scan.matches.len(), usize::from(expected.is_none()));
        }
    }

    /// **Row 13's own red, on the `.att` leaf.**
    ///
    /// `an_entry_outside_the_certificate_window_is_refused` above proves the
    /// *anchor* is the log's instant, but the refusal it observes comes from
    /// `sigstore`'s chain build, which reaches the out-of-window entry first —
    /// so OCX's own re-assertion of CVE-2024-55655 has no reachable red through
    /// that door. This calls it directly, on the very certificate the keyless
    /// `.att` arm judges, so the two guards are proven separately.
    #[test]
    fn the_att_leaf_window_guard_refuses_an_instant_outside_it() {
        let leaf = layer_certificate(&layer_of(&keyless_att_cosign_tag().0))
            .expect("the layer carries a certificate")
            .expect("the layer carries a certificate");
        let cert = parse_certificate(&leaf).expect("the golden leaf parses");
        let not_before = i64::try_from(cert.tbs_certificate.validity.not_before.to_unix_duration().as_secs())
            .expect("a real window");
        let not_after =
            i64::try_from(cert.tbs_certificate.validity.not_after.to_unix_duration().as_secs()).expect("a real window");

        assert!(
            tlog::verify_integrated_time_within_certificate(SigningInstant::TransparencyLog(not_before), &cert).is_ok(),
            "the window is inclusive at its lower end",
        );
        for outside in [not_before - 1, not_after + 1] {
            assert!(
                matches!(
                    tlog::verify_integrated_time_within_certificate(SigningInstant::TransparencyLog(outside), &cert),
                    Err(VerifyErrorKind::CertificateValidityWindow { .. })
                ),
                "an instant at {outside} is outside [{not_before}, {not_after}] and must be refused",
            );
        }
    }

    /// A layer whose media type is not the DSSE envelope one is **skipped**,
    /// not refused — a cosign tag legitimately carries other layers, and the same
    /// tolerance its simplesigning sibling applies.
    #[tokio::test]
    async fn a_non_dsse_layer_is_skipped_rather_than_refused() {
        let subject = golden_subject();
        let manifest = ATT_MANIFEST.replace(DSSE_ENVELOPE_MEDIA_TYPE, "application/octet-stream");
        assert!(
            !manifest.contains(DSSE_ENVELOPE_MEDIA_TYPE),
            "the mutation must land, or this asserts nothing",
        );
        let (data, image) = seed_att_tag(&subject, &manifest, ATT_ENVELOPE);
        let scan = read_tag(data, &image, &subject, &[key_policy(COSIGN_PUBLIC_KEY_PEM)], None)
            .await
            .expect("the `.att` tag exists");

        assert!(scan.matches.is_empty());
        assert!(
            scan.refused.is_empty(),
            "a foreign layer is skipped: {:?}",
            scan.refused
        );
    }
}
