// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Detached in-toto statements: a signature over a file's bytes that lives in a file beside it,
//! not in a registry referrer. The bundle is the same Sigstore v0.3 DSSE bundle a package attestation carries.

use chrono::{DateTime, Duration, Utc};
use ocx_oci::Algorithm;
use ocx_trust::key_ref::KeyBackendKind;
use ocx_trust::{CompiledPolicy, PolicyBackend};
use serde::Deserialize;
use sigstore_protobuf_specs::dev::sigstore::bundle::v1::verification_material;
use url::Url;

use crate::attest::predicate::PredicateType;
use crate::attest::statement;
use crate::sign::bundle::{MAX_BUNDLE_SIZE_BYTES, parse_bundle};
use crate::sign::pipeline::guard_dialed_endpoints;
use crate::sign::{OidcToken, SignErrorKind, Signer, SignerIdentity};
use crate::verify::pipeline::verify_detached_statement;
use crate::verify::{TrustRoot, VerifyContentMode, VerifyErrorKind};

/// The predicate type of a signed index catalog, the domain separator that keeps a signature the same
/// identity made over anything else from passing as a catalog signature.
pub const INDEX_CATALOG_PREDICATE_TYPE: &str = "https://ocx.sh/attestation/index-catalog/v1";

/// Where a signing run reaches the Sigstore services, and the identity token the certificate authority takes.
pub struct SigningEndpoints<'a> {
    pub fulcio_url: &'a Url,
    pub rekor_url: &'a Url,
    /// `Some` exactly when the signer needs an identity token.
    pub token: Option<&'a OidcToken>,
    /// Hosts the registry configuration admits on a private address, for the SSRF floor on the dialed endpoints.
    pub trusted_hosts: &'a [String],
}

/// A signed statement over one payload.
#[derive(Debug, Clone)]
pub struct SignedStatement {
    /// The serialized Sigstore bundle v0.3, ready to write to a file.
    pub bundle: Vec<u8>,
    /// Who the signature is attributed to.
    pub signer: SignerIdentity,
    /// The Rekor log index; absent when no upload happened.
    pub tlog_index: Option<u64>,
}

/// A statement that passed every check.
#[derive(Debug, Clone)]
pub struct VerifiedStatement {
    /// Position, within the policy's backends, of the signer entry that matched.
    pub signer_index: usize,
    /// Who signed, as read from the verified certificate or key.
    pub signer: SignerIdentity,
    /// The Rekor log index of the verified entry, when the bundle carries one.
    pub tlog_index: Option<u64>,
}

/// Signs an in-toto Statement v1 whose single subject is `subject_name` at `sha256(payload)`.
///
/// # Errors
///
/// Any [`SignErrorKind`] the signer or the transparency log raises, and
/// [`SignErrorKind::InvalidEndpointUrl`] for a dialed Sigstore endpoint the SSRF floor refuses.
pub async fn sign_statement(
    payload: &[u8],
    subject_name: &str,
    predicate_type: &str,
    predicate: &serde_json::Value,
    signer: &dyn Signer,
    endpoints: &SigningEndpoints<'_>,
) -> Result<SignedStatement, SignErrorKind> {
    guard_dialed_endpoints(
        endpoints.trusted_hosts,
        signer,
        endpoints.fulcio_url,
        endpoints.rekor_url,
    )
    .await?;
    let internal = |error: serde_json::Error| SignErrorKind::Internal(Box::new(error));
    let predicate = serde_json::value::to_raw_value(predicate).map_err(internal)?;
    let statement = statement::build(
        subject_name,
        &Algorithm::Sha256.hash(payload),
        &PredicateType::Uri(predicate_type.to_owned()),
        &predicate,
        chrono::Utc::now(),
    )?;
    let statement_bytes = serde_json::to_vec(&statement).map_err(internal)?;

    let signed = signer
        .sign_dsse(
            &statement_bytes,
            endpoints.token,
            endpoints.fulcio_url,
            endpoints.rekor_url,
        )
        .await?;
    let identity = match signed.key_backend {
        KeyBackendKind::Keyless => SignerIdentity::Keyless {
            certificate_identity: signed.certificate_identity,
            certificate_oidc_issuer: signed.certificate_oidc_issuer,
        },
        key_backend => SignerIdentity::Key {
            public_key_hint: signed.public_key_hint.unwrap_or_default(),
            key_backend,
        },
    };
    Ok(SignedStatement {
        bundle: signed.bytes,
        signer: identity,
        tlog_index: signed.transparency_log_index,
    })
}

/// Verifies `bundle` as a signature over `payload`.
///
/// Refuses a bundle over 256 KiB or one that does not parse, a non-DSSE content, another payload
/// type, a statement with other than exactly one subject, a subject name other than `subject_name`,
/// a subject digest other than `sha256(payload)`, a predicate type other than `predicate_type` or a
/// predicate `predicate_check` rejects, and a failed signature, certificate chain or transparency proof.
/// No network is reached: a Rekor key the trust root does not pin is a refusal.
///
/// # Errors
///
/// The [`VerifyErrorKind`] of the first refusal.
pub async fn verify_statement(
    payload: &[u8],
    bundle: &[u8],
    subject_name: &str,
    predicate_type: &str,
    predicate_check: &(dyn Fn(&serde_json::Value) -> bool + Sync),
    signers: &CompiledPolicy,
    trust_root: &TrustRoot,
) -> Result<VerifiedStatement, VerifyErrorKind> {
    let verified = verify_detached_statement(
        payload,
        bundle,
        subject_name,
        predicate_type,
        predicate_check,
        signers,
        trust_root,
        &VerifyContentMode::Attestation { predicate_type: None },
    )
    .await?;
    Ok(VerifiedStatement {
        signer_index: verified.signer_index,
        signer: verified.signer,
        tlog_index: verified.tlog_index,
    })
}

/// The one file in a source's catalog the signature covers, and the statement's subject name.
const CATALOG_SUBJECT: &str = "c/index.json";
/// The longest an `expires` may lie ahead; the signer's own maximum is 366 days.
const MAX_EXPIRES_AHEAD_DAYS: i64 = 400;

/// Whether an expired catalog is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogExpiry {
    Check,
    Ignore,
}

/// What [`judge_catalog`] concluded about a signed catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogJudgement {
    /// The signature and signer hold, and the expiry does too unless [`CatalogExpiry::Ignore`] was asked, which
    /// makes no freshness claim.
    Verified {
        expires: Option<DateTime<Utc>>,
        /// A display description of the matched signer, never certificate contents.
        signer: String,
        /// The index into the `trust_roots` argument of the root that verified; the one a caller may cache.
        root_index: usize,
    },
    /// The signature, the signed statement or the catalog does not hold; `reason` is for a human.
    Invalid { reason: String },
    /// The catalog's signer is not on the list.
    PublisherMismatch,
    /// The signature holds and its validity window has ended, or it names no end.
    Expired { expires: Option<DateTime<Utc>> },
    /// The signer lists hold no entry this build understands.
    Unrecognized,
}

/// The `expires` of a catalog document, read the way the index crate reads it.
#[derive(Deserialize)]
struct CatalogExpiryField {
    #[serde(default, rename = "expires_at", deserialize_with = "expires_rfc3339")]
    expires: Option<DateTime<Utc>>,
}

// A copy of the `expires` read in `ocx_index`'s `wire.rs` (`expires_rfc3339::deserialize`); this crate may not
// depend on `ocx_index`. Change both together: the tests of the two sites pin the same accepted and refused forms.
fn expires_rfc3339<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<DateTime<Utc>>, D::Error> {
    let Some(text) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };
    DateTime::parse_from_rfc3339(&text)
        .map(|instant| Some(instant.with_timezone(&Utc)))
        .map_err(serde::de::Error::custom)
}

/// Judges a catalog's detached signature against `signers` as one any-of list: subject `c/index.json`,
/// the index-catalog predicate type, `registry` in the predicate, and an expiry at most 400 days ahead.
/// `trust_roots` holds one root per Sigstore instance a keyless entry names; one accepting root is enough.
///
/// A caller must still:
/// - parse the whole catalog after `Verified`, since only `expires` was read here;
/// - apply its own high-water rollback bound to `expires`;
/// - decide what an absent signature means: an absent one is never judged;
/// - hand `ocx_index::check_root_against_catalog` a verified catalog only;
/// - seed a trust-root cache only from a root that was actually fetched.
pub async fn judge_catalog(
    catalog_bytes: &[u8],
    signature: &[u8],
    registry: &str,
    signers: &[CompiledPolicy],
    trust_roots: &[TrustRoot],
    expiry: CatalogExpiry,
    now: DateTime<Utc>,
) -> CatalogJudgement {
    let backends: Vec<PolicyBackend> = signers
        .iter()
        .flat_map(|policy| policy.backends.iter().cloned())
        .collect();
    if backends.is_empty() {
        return CatalogJudgement::Unrecognized;
    }
    let policy = CompiledPolicy {
        builder: None,
        backends,
    };
    let (signer, root_index) =
        match verify_against_roots(catalog_bytes, signature, registry, &policy, trust_roots).await {
            Ok(accepted) => accepted,
            Err(judgement) => return judgement,
        };

    let document: CatalogExpiryField = match serde_json::from_slice(catalog_bytes) {
        Ok(document) => document,
        Err(error) => {
            return CatalogJudgement::Invalid {
                reason: format!("the catalog does not parse: {error}"),
            };
        }
    };
    if let Some(expires) = document.expires
        && expires - now > Duration::days(MAX_EXPIRES_AHEAD_DAYS)
    {
        return CatalogJudgement::Invalid {
            reason: format!("the catalog expires {expires}, more than {MAX_EXPIRES_AHEAD_DAYS} days ahead"),
        };
    }
    let expired = document.expires.is_none_or(|expires| now >= expires);
    if expired && expiry == CatalogExpiry::Check {
        return CatalogJudgement::Expired {
            expires: document.expires,
        };
    }
    CatalogJudgement::Verified {
        expires: document.expires,
        signer,
        root_index,
    }
}

/// Verifies the signature against each root; one root that accepts it is enough, and its index is returned with
/// the signer.
async fn verify_against_roots(
    catalog_bytes: &[u8],
    signature: &[u8],
    registry: &str,
    policy: &CompiledPolicy,
    trust_roots: &[TrustRoot],
) -> Result<(String, usize), CatalogJudgement> {
    // A certificate-carrying bundle is a keyless signature; with no keyless entry on the list its signer cannot
    // be listed, so say so before a root is chosen, rather than let a keys-only policy fail on the empty root.
    let has_keyless = policy
        .backends
        .iter()
        .any(|backend| matches!(backend, PolicyBackend::Keyless(_)));
    if !has_keyless && bundle_carries_certificate(signature) {
        return Err(CatalogJudgement::PublisherMismatch);
    }
    let keyless_only = !policy
        .backends
        .iter()
        .any(|backend| matches!(backend, PolicyBackend::Key(_)));
    // A key entry needs no root; the empty one stands in when no keyless instance supplied any.
    let stand_in;
    let roots: &[TrustRoot] = match (trust_roots.is_empty(), keyless_only) {
        (false, _) => trust_roots,
        // Keyless entries only, and none names an instance with a local table: nobody can match.
        (true, true) => return Err(CatalogJudgement::PublisherMismatch),
        (true, false) => {
            stand_in = [TrustRoot::default()];
            &stand_in
        }
    };
    // The registry a refused predicate named: the generic refusal calls a registry mismatch a type mismatch.
    let signed_for = std::sync::Mutex::new(None::<String>);
    let registry_is = |predicate: &serde_json::Value| {
        let signed = predicate.get("registry").and_then(serde_json::Value::as_str);
        let accepted = signed == Some(registry);
        if !accepted && let Ok(mut slot) = signed_for.lock() {
            *slot = Some(signed.unwrap_or("no registry").to_owned());
        }
        accepted
    };
    let mut outcomes = Vec::with_capacity(roots.len());
    for (index, root) in roots.iter().enumerate() {
        let outcome = verify_statement(
            catalog_bytes,
            signature,
            CATALOG_SUBJECT,
            INDEX_CATALOG_PREDICATE_TYPE,
            &registry_is,
            policy,
            root,
        )
        .await
        .map(|verified| (describe(&verified.signer), index));
        let accepted = outcome.is_ok();
        outcomes.push(outcome);
        if accepted {
            break;
        }
    }

    let mut failure = None;
    for outcome in outcomes {
        match outcome {
            Ok(accepted) => return Ok(accepted),
            Err(VerifyErrorKind::IdentityMismatch | VerifyErrorKind::IssuerMismatch) => {
                failure.get_or_insert(CatalogJudgement::PublisherMismatch);
            }
            // A refusal that is not a plain mismatch outranks one: it says the signature itself is bad.
            Err(error) => {
                if matches!(failure, None | Some(CatalogJudgement::PublisherMismatch)) {
                    let registry_refusal = match error {
                        VerifyErrorKind::PredicateTypeMismatch { .. } => {
                            signed_for.lock().ok().and_then(|slot| slot.clone())
                        }
                        _ => None,
                    };
                    let reason = match registry_refusal {
                        Some(signed) => {
                            format!("the catalog is signed for registry {signed:?}, but this source is {registry:?}")
                        }
                        None => error.to_string(),
                    };
                    failure = Some(CatalogJudgement::Invalid { reason });
                }
            }
        }
    }
    Err(failure.unwrap_or(CatalogJudgement::PublisherMismatch))
}

/// Whether the bundle's verification material is a certificate; a bundle that does not parse is not.
fn bundle_carries_certificate(signature: &[u8]) -> bool {
    parse_bundle(signature, MAX_BUNDLE_SIZE_BYTES)
        .and_then(|bundle| bundle.verification_material)
        .and_then(|material| material.content)
        .is_some_and(|content| {
            matches!(
                content,
                verification_material::Content::Certificate(_)
                    | verification_material::Content::X509CertificateChain(_)
            )
        })
}

/// A display description of a signer: its certificate identity and issuer, or its key hint.
fn describe(signer: &SignerIdentity) -> String {
    match signer {
        SignerIdentity::Keyless {
            certificate_identity,
            certificate_oidc_issuer,
        } => format!("{certificate_identity} ({certificate_oidc_issuer})"),
        SignerIdentity::Key { public_key_hint, .. } => format!("key {public_key_hint}"),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::sign::key_backend::{KeyBackend, StubKeyBackend};
    use crate::sign::key_signer::KeySigner;
    use ocx_trust::PolicyBackend;

    /// Mirrors `ocx_index`'s `wire.rs` test of the same name: the two `expires` reads must agree.
    #[test]
    fn expires_accepts_and_refuses_the_same_rfc3339_forms_as_the_index_crate() {
        let read = |text: &str| serde_json::from_str::<CatalogExpiryField>(&format!(r#"{{"expires_at":"{text}"}}"#));
        let accepted = read("2026-06-01T02:00:00+02:00").expect("an offset form parses");
        assert_eq!(accepted.expires, "2026-06-01T00:00:00Z".parse().ok());
        assert!(read("tomorrow").is_err());
    }

    const PREDICATE_TYPE: &str = INDEX_CATALOG_PREDICATE_TYPE;
    const SUBJECT: &str = "c/index.json";
    const CATALOG: &[u8] = br#"{"schema_version":1,"expires":"2030-01-01T00:00:00Z","packages":{}}"#;
    const GOLDEN_KEY_BUNDLE: &str = include_str!("../../../test/tests/fixtures/golden/key_bundle.json");
    const GOLDEN_PUBLIC_KEY_PEM: &str = include_str!("../../../test/tests/fixtures/golden/keys/cosign.pub");

    fn urls() -> (Url, Url) {
        (
            Url::parse("https://fulcio.example").unwrap(),
            Url::parse("https://rekor.example").unwrap(),
        )
    }

    fn stub_signer() -> KeySigner {
        KeySigner::new(Arc::new(StubKeyBackend::fixed()), None)
    }

    fn key_policy_from_pem(pem: &str) -> CompiledPolicy {
        CompiledPolicy {
            builder: None,
            backends: vec![PolicyBackend::Key(
                sigstore::crypto::CosignVerificationKey::try_from_pem(pem.as_bytes()).expect("an SPKI PEM"),
            )],
        }
    }

    fn stub_policy() -> CompiledPolicy {
        let der = StubKeyBackend::fixed().public_key_der().to_vec();
        key_policy_from_pem(&pem::encode(&pem::Pem::new("PUBLIC KEY", der)))
    }

    fn registry_is(registry: &'static str) -> impl Fn(&serde_json::Value) -> bool {
        move |predicate| predicate.get("registry").and_then(serde_json::Value::as_str) == Some(registry)
    }

    async fn sign_with(signer: &dyn Signer, payload: &[u8], subject: &str, predicate_type: &str) -> SignedStatement {
        let (fulcio, rekor) = urls();
        let endpoints = SigningEndpoints {
            fulcio_url: &fulcio,
            rekor_url: &rekor,
            token: None,
            trusted_hosts: &[],
        };
        sign_statement(
            payload,
            subject,
            predicate_type,
            &serde_json::json!({ "registry": "ocx.sh" }),
            signer,
            &endpoints,
        )
        .await
        .expect("a key signer signs")
    }

    async fn verify(
        payload: &[u8],
        bundle: &[u8],
        subject: &str,
        predicate_type: &str,
        registry: &'static str,
        policy: &CompiledPolicy,
    ) -> Result<VerifiedStatement, VerifyErrorKind> {
        verify_statement(
            payload,
            bundle,
            subject,
            predicate_type,
            &registry_is(registry),
            policy,
            &TrustRoot::default(),
        )
        .await
    }

    /// Index signing reaches the same SSRF floor package signing does: a private-address endpoint a keyless
    /// signer would dial is refused before any identity token or request is used.
    #[tokio::test]
    async fn a_private_address_sigstore_endpoint_is_refused() {
        let private = Url::parse("http://10.1.2.3").expect("a url");
        let endpoints = SigningEndpoints {
            fulcio_url: &private,
            rekor_url: &private,
            token: None,
            trusted_hosts: &[],
        };
        let error = sign_statement(
            CATALOG,
            SUBJECT,
            PREDICATE_TYPE,
            &serde_json::json!({}),
            &crate::sign::KeylessSigner::new(),
            &endpoints,
        )
        .await
        .expect_err("a private endpoint is refused");
        assert!(matches!(error, SignErrorKind::InvalidEndpointUrl { .. }), "{error:?}");
    }

    /// The round trip the refusals below are only meaningful against.
    #[tokio::test]
    async fn a_key_signed_statement_verifies_and_names_the_matching_entry() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        assert!(matches!(signed.signer, SignerIdentity::Key { .. }));
        assert_eq!(signed.tlog_index, None);
        let verified = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await
        .expect("the statement verifies");
        assert_eq!(verified.signer_index, 0);
        assert_eq!(verified.signer, signed.signer);
        assert_eq!(verified.tlog_index, None);
    }

    /// The matched entry's position is reported, not always the first.
    #[tokio::test]
    async fn the_second_of_two_entries_is_the_one_reported() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let other = key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM);
        let mut both = other;
        both.backends.extend(stub_policy().backends);
        let verified = verify(CATALOG, &signed.bundle, SUBJECT, PREDICATE_TYPE, "ocx.sh", &both)
            .await
            .expect("the second entry matches");
        assert_eq!(verified.signer_index, 1);
    }

    #[tokio::test]
    async fn a_changed_payload_is_refused() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let result = verify(
            b"{\"schema_version\":1}",
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(
            matches!(result, Err(VerifyErrorKind::StatementSubjectMismatch { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_right_digest_under_a_wrong_subject_name_is_refused() {
        let signed = sign_with(&stub_signer(), CATALOG, "c/other.json", PREDICATE_TYPE).await;
        let result = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(
            matches!(result, Err(VerifyErrorKind::StatementSubjectMismatch { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_right_subject_under_another_predicate_type_is_refused() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, "https://example.com/other/v1").await;
        let result = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(
            matches!(result, Err(VerifyErrorKind::PredicateTypeMismatch { .. })),
            "{result:?}"
        );
    }

    /// The image-signature predicate type is its own content kind and never a detached statement.
    #[tokio::test]
    async fn a_right_subject_under_the_image_signature_predicate_type_is_refused() {
        let signed = sign_with(
            &stub_signer(),
            CATALOG,
            SUBJECT,
            crate::attest::COSIGN_SIGN_PREDICATE_TYPE,
        )
        .await;
        let result = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(matches!(result, Err(VerifyErrorKind::NoUsableBundle)), "{result:?}");
    }

    /// One identity signing two indexes cannot have one catalog accepted for the other.
    #[tokio::test]
    async fn a_predicate_the_caller_refuses_is_refused() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let result = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "other.example",
            &stub_policy(),
        )
        .await;
        assert!(
            matches!(result, Err(VerifyErrorKind::PredicateTypeMismatch { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_statement_with_two_subjects_is_refused_even_when_one_binds() {
        use sha2::Digest as _;
        let digest = hex::encode(sha2::Sha256::digest(CATALOG));
        let statement = format!(
            r#"{{"_type":"https://in-toto.io/Statement/v1","subject":[{{"name":"{SUBJECT}","digest":{{"sha256":"{digest}"}}}},{{"name":"c/other.json","digest":{{"sha256":"{}"}}}}],"predicateType":"{PREDICATE_TYPE}","predicate":{{"registry":"ocx.sh"}}}}"#,
            "11".repeat(32)
        );
        let (fulcio, rekor) = urls();
        let bundle = stub_signer()
            .sign_dsse(statement.as_bytes(), None, &fulcio, &rekor)
            .await
            .expect("the signer signs any statement");
        let result = verify(
            CATALOG,
            &bundle.bytes,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(
            matches!(result, Err(VerifyErrorKind::StatementSubjectMismatch { .. })),
            "{result:?}"
        );
    }

    #[tokio::test]
    async fn a_signature_by_another_key_is_refused() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let result = verify(
            CATALOG,
            &signed.bundle,
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM),
        )
        .await;
        assert!(matches!(result, Err(VerifyErrorKind::SignatureInvalid)), "{result:?}");
    }

    /// 256 KiB is the ceiling; the file is refused before it is parsed.
    #[tokio::test]
    async fn a_bundle_over_256_kib_is_refused_unparsed() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let mut padded = signed.bundle.clone();
        padded.extend(std::iter::repeat_n(b' ', 300 * 1024));
        assert!(
            serde_json::from_slice::<serde_json::Value>(&padded).is_ok(),
            "the padded file still parses, so only the cap can refuse it"
        );
        let result = verify(CATALOG, &padded, SUBJECT, PREDICATE_TYPE, "ocx.sh", &stub_policy()).await;
        assert!(matches!(result, Err(VerifyErrorKind::BundleParseFailed)), "{result:?}");
    }

    #[tokio::test]
    async fn a_bundle_that_is_not_json_is_refused() {
        let result = verify(
            CATALOG,
            b"not a bundle",
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &stub_policy(),
        )
        .await;
        assert!(matches!(result, Err(VerifyErrorKind::BundleParseFailed)), "{result:?}");
    }

    #[tokio::test]
    async fn a_message_signature_bundle_is_refused() {
        let bundle = br#"{"mediaType":"application/vnd.dev.sigstore.bundle.v0.3+json","verificationMaterial":{"publicKey":{"hint":"x"}},"messageSignature":{"messageDigest":{"algorithm":"SHA2_256","digest":"AAAA"},"signature":"AAAA"}}"#;
        let result = verify(CATALOG, bundle, SUBJECT, PREDICATE_TYPE, "ocx.sh", &stub_policy()).await;
        assert!(matches!(result, Err(VerifyErrorKind::NoUsableBundle)), "{result:?}");
    }

    /// cosign's own image signature under the identity the policy trusts is not a catalog signature.
    #[tokio::test]
    async fn an_image_signature_replayed_as_the_catalog_signature_is_refused() {
        let result = verify(
            CATALOG,
            GOLDEN_KEY_BUNDLE.as_bytes(),
            SUBJECT,
            PREDICATE_TYPE,
            "ocx.sh",
            &key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM),
        )
        .await;
        assert!(matches!(result, Err(VerifyErrorKind::NoUsableBundle)), "{result:?}");
    }

    #[tokio::test]
    async fn signing_returns_the_statement_it_built() {
        let signed = sign_with(&stub_signer(), CATALOG, SUBJECT, PREDICATE_TYPE).await;
        let bundle: serde_json::Value = serde_json::from_slice(&signed.bundle).expect("a bundle is JSON");
        let payload = base64_decode(bundle["dsseEnvelope"]["payload"].as_str().expect("a payload"));
        let statement: serde_json::Value = serde_json::from_slice(&payload).expect("a statement");
        assert_eq!(statement["subject"].as_array().map(Vec::len), Some(1));
        assert_eq!(statement["subject"][0]["name"], SUBJECT);
        assert_eq!(statement["predicateType"], PREDICATE_TYPE);
        assert_eq!(statement["predicate"], serde_json::json!({ "registry": "ocx.sh" }));
    }

    const GOLDEN_KEY: &[u8] = include_bytes!("../../../test/tests/fixtures/golden/keys/cosign.key");
    const OTHER_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\nMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEHKf0zqUEudwCix/9rS4Fn7nEjpG3\nIJt/JQukjC1J2EuX6CcB6cX/2wtIoc1arumQbrlNjFWMT6QAz3SEHOOcjA==\n-----END PUBLIC KEY-----\n";

    fn now() -> DateTime<Utc> {
        "2026-06-01T00:00:00Z".parse().expect("a fixed instant")
    }

    fn catalog(expires: Option<&str>) -> Vec<u8> {
        let mut document = serde_json::json!({ "format_version": 1, "packages": {} });
        if let Some(expires) = expires {
            document["expires_at"] = expires.into();
        }
        serde_json::to_vec(&document).expect("a catalog serializes")
    }

    async fn golden_sign(payload: &[u8], predicate: serde_json::Value, predicate_type: &str) -> Vec<u8> {
        use crate::sign::key_backend::PemKeyBackend;
        use ocx_trust::key_ref::KeyBackendKind;
        let backend = PemKeyBackend::from_encrypted_pem(GOLDEN_KEY, b"ocxtest", KeyBackendKind::File)
            .expect("the golden key decrypts");
        let signer = KeySigner::new(Arc::new(backend), None);
        let (fulcio, rekor) = urls();
        let endpoints = SigningEndpoints {
            fulcio_url: &fulcio,
            rekor_url: &rekor,
            token: None,
            trusted_hosts: &[],
        };
        sign_statement(payload, SUBJECT, predicate_type, &predicate, &signer, &endpoints)
            .await
            .expect("a key signer signs")
            .bundle
    }

    async fn judged(
        payload: &[u8],
        bundle: &[u8],
        signers: &[CompiledPolicy],
        roots: &[TrustRoot],
        expiry: CatalogExpiry,
    ) -> CatalogJudgement {
        judge_catalog(payload, bundle, "ocx.sh", signers, roots, expiry, now()).await
    }

    async fn judged_by_golden_key(expires: Option<&str>, expiry: CatalogExpiry) -> CatalogJudgement {
        let payload = catalog(expires);
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        judged(
            &payload,
            &bundle,
            &[key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM)],
            &[],
            expiry,
        )
        .await
    }

    #[tokio::test]
    async fn judge_verifies_a_catalog_signed_by_a_listed_key() {
        let judgement = judged_by_golden_key(Some("2026-07-01T00:00:00Z"), CatalogExpiry::Check).await;
        let CatalogJudgement::Verified {
            expires,
            signer,
            root_index,
        } = judgement
        else {
            panic!("expected verified: {judgement:?}");
        };
        assert_eq!(expires, "2026-07-01T00:00:00Z".parse().ok());
        assert!(signer.starts_with("key "), "{signer}");
        assert_eq!(root_index, 0);
    }

    #[tokio::test]
    async fn judge_reports_the_root_that_verified() {
        let payload = catalog(Some("2026-07-01T00:00:00Z"));
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let roots = [TrustRoot::default(), TrustRoot::default()];
        let judgement = judged(
            &payload,
            &bundle,
            &[key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM)],
            &roots,
            CatalogExpiry::Check,
        )
        .await;
        assert!(
            matches!(judgement, CatalogJudgement::Verified { root_index: 0, .. }),
            "{judgement:?}"
        );
    }

    #[tokio::test]
    async fn judge_refuses_an_unlisted_key_changed_catalog_and_other_registry_or_predicate_as_invalid() {
        let payload = catalog(Some("2026-07-01T00:00:00Z"));
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let golden = [key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM)];
        let unlisted = judged(
            &payload,
            &bundle,
            &[key_policy_from_pem(OTHER_PUBLIC_KEY)],
            &[],
            CatalogExpiry::Check,
        )
        .await;
        assert!(matches!(unlisted, CatalogJudgement::Invalid { .. }), "{unlisted:?}");
        let changed = judged(
            &catalog(Some("2026-07-02T00:00:00Z")),
            &bundle,
            &golden,
            &[],
            CatalogExpiry::Check,
        )
        .await;
        assert!(matches!(changed, CatalogJudgement::Invalid { .. }), "{changed:?}");

        let other_registry = golden_sign(
            &payload,
            serde_json::json!({ "registry": "other.example" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let CatalogJudgement::Invalid { reason } =
            judged(&payload, &other_registry, &golden, &[], CatalogExpiry::Check).await
        else {
            panic!("invalid");
        };
        assert!(
            reason.contains("other.example") && reason.contains("ocx.sh"),
            "{reason}"
        );
        assert!(!reason.contains("predicate type mismatch"), "{reason}");

        let other_type = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            "https://example.com/other/v1",
        )
        .await;
        let other_type = judged(&payload, &other_type, &golden, &[], CatalogExpiry::Check).await;
        assert!(matches!(other_type, CatalogJudgement::Invalid { .. }), "{other_type:?}");
    }

    #[tokio::test]
    async fn judge_reports_keyless_entries_without_a_root_as_a_publisher_mismatch() {
        let payload = catalog(Some("2026-07-01T00:00:00Z"));
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let list = serde_json::json!([{
            "kind": "keyless", "identity": "me", "oidc_issuer": "https://token.actions.githubusercontent.com"
        }]);
        let keyless = ocx_trust::parse_publishers(&list).compile().expect("compiles");
        let judgement = judged(&payload, &bundle, &[keyless], &[], CatalogExpiry::Check).await;
        assert_eq!(judgement, CatalogJudgement::PublisherMismatch);
    }

    #[tokio::test]
    async fn judge_reports_a_certificate_bundle_against_keys_only_policy_as_a_publisher_mismatch() {
        let payload = catalog(Some("2026-07-01T00:00:00Z"));
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let keyless: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../test/tests/fixtures/golden/keyless_bundle.json"
        ))
        .expect("the keyless fixture is JSON");
        let mut swapped: serde_json::Value = serde_json::from_slice(&bundle).expect("a bundle is JSON");
        swapped["verificationMaterial"] = keyless["verificationMaterial"].clone();
        let swapped = serde_json::to_vec(&swapped).expect("a bundle serializes");
        let keys = [key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM)];
        let judgement = judged(&payload, &swapped, &keys, &[], CatalogExpiry::Check).await;
        assert_eq!(judgement, CatalogJudgement::PublisherMismatch);
        // An unparseable bundle stays Invalid, not a mismatch.
        let garbled = judged(&payload, b"not a bundle", &keys, &[], CatalogExpiry::Check).await;
        assert!(matches!(garbled, CatalogJudgement::Invalid { .. }), "{garbled:?}");
    }

    #[tokio::test]
    async fn judge_reports_an_empty_signer_list_as_unrecognized() {
        let payload = catalog(None);
        let judgement = judged(&payload, b"not judged", &[], &[], CatalogExpiry::Check).await;
        assert_eq!(judgement, CatalogJudgement::Unrecognized);
    }

    /// `(expires, mode, expected)` against `now()` = 2026-06-01T00:00:00Z.
    #[tokio::test]
    async fn judge_expiry_boundaries() {
        use CatalogExpiry::{Check, Ignore};
        let cases = [
            (Some("2026-06-01T00:00:00Z"), Check, "expired"),
            (Some("2026-05-31T23:59:59Z"), Check, "expired"),
            (Some("2026-06-01T00:00:01Z"), Check, "verified"),
            (Some("2026-06-01T00:00:00Z"), Ignore, "verified"),
            (None, Check, "expired"),
            (None, Ignore, "verified"),
            (Some("2027-07-06T00:00:00Z"), Check, "verified"),
            (Some("2027-07-06T00:00:01Z"), Check, "invalid"),
            (Some("2027-07-06T00:00:01Z"), Ignore, "invalid"),
        ];
        for (expires, mode, expected) in cases {
            let name = match judged_by_golden_key(expires, mode).await {
                CatalogJudgement::Verified { .. } => "verified",
                CatalogJudgement::Expired { .. } => "expired",
                CatalogJudgement::Invalid { .. } => "invalid",
                other => panic!("{other:?}"),
            };
            assert_eq!(name, expected, "{expires:?} {mode:?}");
        }
    }

    #[tokio::test]
    async fn judge_names_when_a_catalog_expired() {
        let judgement = judged_by_golden_key(Some("2026-05-31T23:59:59Z"), CatalogExpiry::Check).await;
        assert_eq!(
            judgement,
            CatalogJudgement::Expired {
                expires: "2026-05-31T23:59:59Z".parse().ok()
            }
        );
    }

    #[tokio::test]
    async fn judge_refuses_a_malformed_expires_in_a_signed_catalog() {
        let payload = br#"{"format_version":1,"packages":{},"expires_at":"tomorrow"}"#.to_vec();
        let bundle = golden_sign(
            &payload,
            serde_json::json!({ "registry": "ocx.sh" }),
            INDEX_CATALOG_PREDICATE_TYPE,
        )
        .await;
        let judgement = judged(
            &payload,
            &bundle,
            &[key_policy_from_pem(GOLDEN_PUBLIC_KEY_PEM)],
            &[],
            CatalogExpiry::Check,
        )
        .await;
        assert!(matches!(judgement, CatalogJudgement::Invalid { .. }), "{judgement:?}");
    }

    fn base64_decode(text: &str) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(text).expect("base64")
    }
}
