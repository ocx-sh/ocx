// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Sigstore trust material (Fulcio CAs, CTFE log keys, Rekor log keys), implementing
//! [`sigstore::trust::TrustRoot`] for `sigstore`'s `Verifier`.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::time::Duration;

use pki_types::CertificateDer;
use sigstore::errors::SigstoreError;
use sigstore::trust::TrustRoot as SigstoreTrustRootTrait;
use sigstore::trust::sigstore::SigstoreTrustRoot;
use url::Url;

use super::error::{TrustRootLoadReason, VerifyErrorKind};
use ocx_oci::endpoint::{resolve_sigstore_url, sigstore_http_client};
use ocx_oci::ssrf::SsrfError;
use ocx_trust::SigstoreAuthority;

/// The public-good Sigstore TUF repository.
// Must equal `sigstore`'s unexported constant, or the SSRF guard clears a host the fetch never dials
// (`the_tuf_fetch_dials_through_the_injected_client`).
const SIGSTORE_TUF_URL: &str = "https://tuf-repo-cdn.sigstore.dev";

/// Reject a certificate body that is not a parseable X.509 certificate.
fn parse_certificate(der: &[u8]) -> Result<(), String> {
    use x509_cert::der::Decode;
    x509_cert::Certificate::from_der(der)
        .map(|_| ())
        .map_err(|e| format!("invalid X.509 certificate in trust root: {e}"))
}

/// Whole-operation deadline for the TUF fetch; per-request timeouts cannot bound its chain of sequential requests.
const TUF_FETCH_DEADLINE: Duration = Duration::from_secs(60);

/// Bound `fetch` by `deadline`, reporting expiry as [`TrustRootLoadReason::TufFetchTimeout`].
async fn with_deadline<T>(
    deadline: Duration,
    fetch: impl Future<Output = Result<T, VerifyErrorKind>>,
) -> Result<T, VerifyErrorKind> {
    match tokio::time::timeout(deadline, fetch).await {
        Ok(fetched) => fetched,
        Err(_elapsed) => Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchTimeout)),
    }
}

/// Report a refusal that never reached the network (URL parse, SSRF guard) as [`TrustRootLoadReason::AssetReadFailed`].
fn asset_read_failed(error: impl std::fmt::Display) -> VerifyErrorKind {
    VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed {
        source: Box::new(std::io::Error::other(format!("TUF trust-root fetch failed: {error}"))),
    })
}

/// Report an SSRF-guard failure on the TUF host: a refused target is [`TrustRootLoadReason::AssetReadFailed`], a
/// resolution failure [`TrustRootLoadReason::TufFetchFailed`] (a DNS outage is transient and may clear on retry).
fn ssrf_failure(error: SsrfError) -> VerifyErrorKind {
    match error {
        SsrfError::Resolution { .. } => VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed {
            detail: format!("TUF trust-root fetch failed: {error}"),
        }),
        SsrfError::ForbiddenTarget { .. } => asset_read_failed(error),
    }
}

/// Report a failure of the TUF fetch itself: [`TrustRootLoadReason::TufFetchFailed`] when its source chain holds a
/// transient `reqwest::Error` (a connect, a refused certificate, a timeout or a connection that died after it was established) or a network-kind `std::io::Error` (a retry may succeed), or when `tough`
/// reports the embedded root expired (see [`is_expired_root`]), else [`TrustRootLoadReason::AssetReadFailed`].
fn tuf_fetch_failed(error: &(dyn std::error::Error + 'static)) -> VerifyErrorKind {
    if std::iter::successors(Some(error), |e| e.source()).any(is_expired_root) {
        return VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed {
            detail: format!(
                "the built-in Sigstore root has expired and no newer root was fetched from the TUF repository: {error}; to proceed without the network, pin a root with --sigstore-trusted-root (or OCX_SIGSTORE_TRUSTED_ROOT)"
            ),
        });
    }
    if std::iter::successors(Some(error), |e| e.source()).any(|e| {
        e.downcast_ref::<reqwest::Error>()
            .is_some_and(ocx_oci::transport_policy::is_proxy_auth_refusal)
    }) {
        return VerifyErrorKind::ProxyAuthRefused;
    }
    // The connect test stays beside the shared predicate: a refused certificate is a connect error the shared one
    // excludes, and key-only verification must still carry on past it.
    let transport = std::iter::successors(Some(error), |e| e.source()).any(|e| {
        e.downcast_ref::<reqwest::Error>().is_some_and(|r| {
            r.is_connect() || r.is_timeout() || ocx_oci::transport_policy::is_transient_transport_error(r)
        }) || e.downcast_ref::<std::io::Error>().is_some_and(is_network_io)
    });
    if transport {
        VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed {
            detail: error.to_string(),
        })
    } else {
        asset_read_failed(error)
    }
}

/// Whether `error` is a network fault a retry may clear; a local cache-dir fault (EACCES, ENOSPC) is not.
fn is_network_io(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        error.kind(),
        ConnectionRefused
            | ConnectionReset
            | ConnectionAborted
            | NotConnected
            | TimedOut
            | BrokenPipe
            | UnexpectedEof
            | HostUnreachable
            | NetworkUnreachable
            | NetworkDown
            | AddrNotAvailable
    )
}

/// Whether `error` is `tough`'s expired-root failure, bare or wrapped by `sigstore`. `tough` treats any failure
/// fetching the next root as the end of the chain, so an unreachable repository surfaces as the embedded root being
/// expired rather than as a transport error.
fn is_expired_root(error: &(dyn std::error::Error + 'static)) -> bool {
    let expired = |e: &tough::error::Error| {
        matches!(
            e,
            tough::error::Error::ExpiredMetadata {
                role: tough::schema::RoleType::Root,
                ..
            }
        )
    };
    match error.downcast_ref::<SigstoreError>() {
        Some(SigstoreError::TufError(e)) => expired(e),
        _ => error.downcast_ref::<tough::error::Error>().is_some_and(expired),
    }
}

/// Sigstore trust material: Fulcio CAs, CTFE log keys, Rekor log keys (DER SPKI keyed by `logId` hex).
#[derive(Debug, Clone, Default)]
pub struct TrustRoot {
    /// DER-encoded Fulcio CA certificates; empty means every chain fails to build.
    der_certs: Vec<Vec<u8>>,

    /// CTFE log keys; empty means SCT verification cannot succeed.
    ctfe_keys: BTreeMap<String, Vec<u8>>,

    /// Rekor log keys; when empty, the pipeline TOFU-fetches one online.
    rekor_keys: BTreeMap<String, Vec<u8>>,

    /// The Sigstore instance this material belongs to; `None` is the public instance.
    instance: Option<SigstoreAuthority>,
}

impl TrustRoot {
    /// The Sigstore instance this trust root verifies for.
    #[must_use]
    pub fn instance(&self) -> SigstoreAuthority {
        self.instance.clone().unwrap_or_else(SigstoreAuthority::public)
    }

    /// Tag this trust root as the material of `instance`.
    #[must_use]
    pub fn for_instance(mut self, instance: SigstoreAuthority) -> Self {
        self.instance = Some(instance);
        self
    }

    /// Load the public-good Sigstore trust root over TUF, caching targets in `cache_dir`.
    ///
    /// # Errors
    /// [`VerifyErrorKind::TrustRootLoad`] with [`TrustRootLoadReason::AssetReadFailed`] when the repository host
    /// is refused or TUF yields no trusted root, [`TrustRootLoadReason::TufFetchFailed`] when the host does not
    /// resolve or the fetch fails on a transport cause, or [`TrustRootLoadReason::TufFetchTimeout`].
    pub async fn load_embedded(cache_dir: &Path) -> Result<Self, VerifyErrorKind> {
        // Best-effort: sigstore falls back to its embedded resources and the network.
        let _ = tokio::fs::create_dir_all(cache_dir).await;
        with_deadline(TUF_FETCH_DEADLINE, async {
            let tuf = Url::parse(SIGSTORE_TUF_URL).map_err(asset_read_failed)?;
            // No `trusted_hosts`: the public CDN never resolves privately, so admitting any would only lower the SSRF
            // floor.
            resolve_sigstore_url(&tuf, &[]).await.map_err(ssrf_failure)?;
            Self::fetch_with(cache_dir, sigstore_http_client().clone()).await
        })
        .await
    }

    /// The TUF fetch with the HTTP client injected.
    async fn fetch_with(cache_dir: &Path, client: reqwest::Client) -> Result<Self, VerifyErrorKind> {
        let root = SigstoreTrustRoot::new_with_client(Some(cache_dir), client)
            .await
            .map_err(|e| tuf_fetch_failed(&e))?;
        Self::harvest(&root)
    }

    /// Copy the material out of anything implementing sigstore's `TrustRoot`.
    fn harvest<R: SigstoreTrustRootTrait>(root: &R) -> Result<Self, VerifyErrorKind> {
        let der_certs: Vec<Vec<u8>> = root
            .fulcio_certs()
            .unwrap_or_default()
            .into_iter()
            .map(|c| c.as_ref().to_vec())
            .collect();
        if der_certs.is_empty() {
            return Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::NoCertificateBlocks));
        }
        let owned = |map: BTreeMap<String, &[u8]>| -> BTreeMap<String, Vec<u8>> {
            map.into_iter().map(|(k, v)| (k, v.to_vec())).collect()
        };
        // `sigstore`'s `Err` here means an empty map; failing on it would reject a self-hosted root with no CTFE key.
        Ok(Self {
            der_certs,
            ctfe_keys: root.ctfe_keys().map(owned).unwrap_or_default(),
            rekor_keys: root.rekor_keys().map(owned).unwrap_or_default(),
            instance: None,
        })
    }

    /// Rebuild trust material from the trust-root cache, without further validation.
    pub fn from_material(
        der_certs: Vec<Vec<u8>>,
        ctfe_keys: BTreeMap<String, Vec<u8>>,
        rekor_keys: BTreeMap<String, Vec<u8>>,
    ) -> Self {
        Self {
            der_certs,
            ctfe_keys,
            rekor_keys,
            instance: None,
        }
    }

    /// Parse a Sigstore [`TrustedRoot`][trusted-root] JSON document; no TUF metadata-expiry check applies.
    ///
    /// # Errors
    /// [`VerifyErrorKind::TrustRootLoad`] when the document does not parse or
    /// carries no currently-valid certificate authority.
    ///
    /// [trusted-root]: https://github.com/sigstore/protobuf-specs/blob/main/protos/sigstore_trustroot.proto
    pub fn load_trusted_root_json(json_bytes: &[u8]) -> Result<Self, VerifyErrorKind> {
        let root = SigstoreTrustRoot::from_trusted_root_json_unchecked(json_bytes).map_err(|e| {
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed {
                detail: format!("invalid TrustedRoot JSON: {e}"),
            })
        })?;
        let harvested = Self::harvest(&root)?;
        // The codec treats `rawBytes` as opaque, so an unparseable anchor would otherwise fail deep in chain building.
        for der in &harvested.der_certs {
            parse_certificate(der)
                .map_err(|detail| VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed { detail }))?;
        }
        Ok(harvested)
    }

    /// Pin a Rekor public key fetched at runtime (TOFU), filed under the empty log id.
    ///
    /// # Errors
    /// [`VerifyErrorKind::TrustRootLoad`] when `pem` is not a PEM public key.
    pub fn with_rekor_key_pem(mut self, pem: &str) -> Result<Self, VerifyErrorKind> {
        let block = pem::parse(pem).map_err(|e| {
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed {
                detail: format!("malformed Rekor public key PEM: {e}"),
            })
        })?;
        self.rekor_keys.insert(String::new(), block.contents().to_vec());
        Ok(self)
    }

    /// The DER-encoded Fulcio CA certificates held by this trust root.
    pub fn der_certs(&self) -> &[Vec<u8>] {
        &self.der_certs
    }

    /// The CTFE log keys, `logId` hex → DER SPKI.
    pub fn ctfe_key_map(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.ctfe_keys
    }

    /// The Rekor log keys, `logId` hex → DER SPKI.
    pub fn rekor_key_map(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.rekor_keys
    }

    /// The Rekor key whose `logId` sorts first, as PEM.
    ///
    /// Only for callers without a log id; with one use [`TrustRoot::rekor_public_key_pem_for`],
    /// or a rotated root's second log verifies against the first log's key and reports corrupt data.
    pub fn rekor_public_key_pem(&self) -> Option<String> {
        self.rekor_keys
            .values()
            .next()
            .map(|der| pem::encode(&pem::Pem::new("PUBLIC KEY", der.clone())))
    }

    /// The Rekor key as PEM when the root pins exactly one, else `None`.
    ///
    /// With one key a verify against this root necessarily used it, so it is the key a cache writer may record;
    /// with two the verify may have used either, and recording the wrong one hands a later offline verify a key
    /// that fails every entry.
    pub fn single_rekor_key_pem(&self) -> Option<String> {
        let mut keys = self.rekor_keys.values();
        match (keys.next(), keys.next()) {
            (Some(only), None) => Some(pem::encode(&pem::Pem::new("PUBLIC KEY", only.clone()))),
            _ => None,
        }
    }

    /// The pinned Rekor key for `log_id_hex`, as PEM.
    ///
    /// Falls back to [`TrustRoot::rekor_public_key_pem`] for an unknown id; refusing would break single-log
    /// private stacks, which write no meaningful id.
    pub fn rekor_public_key_pem_for(&self, log_id_hex: &str) -> Option<String> {
        self.rekor_keys
            .get(log_id_hex)
            .map(|der| pem::encode(&pem::Pem::new("PUBLIC KEY", der.clone())))
            .or_else(|| self.rekor_public_key_pem())
    }
}

impl SigstoreTrustRootTrait for TrustRoot {
    fn fulcio_certs(&self) -> sigstore::errors::Result<Vec<CertificateDer<'_>>> {
        Ok(self
            .der_certs
            .iter()
            .map(|der| CertificateDer::from(der.as_slice()))
            .collect())
    }

    fn rekor_keys(&self) -> sigstore::errors::Result<BTreeMap<String, &[u8]>> {
        Ok(self.rekor_keys.iter().map(|(k, v)| (k.clone(), v.as_slice())).collect())
    }

    fn ctfe_keys(&self) -> sigstore::errors::Result<BTreeMap<String, &[u8]>> {
        Ok(self.ctfe_keys.iter().map(|(k, v)| (k.clone(), v.as_slice())).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A real, self-signed P-256 certificate. Synthetic "structurally valid
    /// DER" fixtures cannot be used any more, and that is the point: the loader
    /// now runs a real X.509 parse, so only a real certificate passes it.
    fn real_cert_der() -> Vec<u8> {
        use p256::ecdsa::SigningKey;
        use p256::elliptic_curve::rand_core::OsRng;
        use std::str::FromStr;
        use std::time::Duration;
        use x509_cert::builder::{Builder, CertificateBuilder, Profile};
        use x509_cert::der::Encode;
        use x509_cert::name::Name;
        use x509_cert::serial_number::SerialNumber;
        use x509_cert::spki::SubjectPublicKeyInfoOwned;
        use x509_cert::time::Validity;

        let signing_key = SigningKey::random(&mut OsRng);
        let spki = SubjectPublicKeyInfoOwned::from_key(*signing_key.verifying_key()).expect("spki");
        let builder = CertificateBuilder::new(
            Profile::Root,
            SerialNumber::from(1u32),
            Validity::from_now(Duration::from_secs(3600)).expect("validity"),
            Name::from_str("CN=ocx-test-ca").expect("name"),
            spki,
            &signing_key,
        )
        .expect("builder");
        builder
            .build::<p256::ecdsa::DerSignature>()
            .expect("build")
            .to_der()
            .expect("der")
    }

    // A CERTIFICATE body that is `SEQUENCE { INTEGER 1 }` — valid DER, never a
    // certificate. A structural byte check accepts it; a real X.509 parse does
    // not, and a chain builder handed it as an anchor would choke later.
    const NOT_A_CERTIFICATE_DER: &[u8] = &[0x30, 0x03, 0x02, 0x01, 0x01];

    #[test]
    fn load_trusted_root_json_rejects_der_that_is_not_a_certificate() {
        let doc = trusted_root_json(NOT_A_CERTIFICATE_DER, true);
        match TrustRoot::load_trusted_root_json(&doc) {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed { detail })) => {
                assert!(
                    detail.contains("invalid X.509 certificate in trust root"),
                    "detail should name the failed parse: {detail}"
                );
            }
            other => panic!("expected TrustRootLoad(PemParseFailed), got: {other:?}"),
        }
    }

    /// Build a `TrustedRoot` JSON document the way `test/sigstore/generate-trusted-root.py`
    /// does, so this test pins the same shape the local stack ships.
    fn trusted_root_json(ca_der: &[u8], with_logs: bool) -> Vec<u8> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        // An arbitrary but well-formed DER SPKI: sigstore's codec treats a key
        // body as opaque bytes, so any blob round-trips.
        let key = b64.encode([0x30u8, 0x03, 0x02, 0x01, 0x01]);
        let log = |url: &str, id: &str| {
            format!(
                r#"{{"baseUrl":"{url}","hashAlgorithm":"SHA2_256","logId":{{"keyId":"{id}"}},
                    "publicKey":{{"rawBytes":"{key}","keyDetails":"PKIX_ECDSA_P256_SHA_256",
                    "validFor":{{"start":"1970-01-01T00:00:00Z"}}}}}}"#
            )
        };
        let logs = if with_logs {
            format!(
                r#""tlogs":[{}],"ctlogs":[{}],"#,
                log("http://localhost:3000", "AQID"),
                log("http://localhost:6962/ocx-test", "BAUG")
            )
        } else {
            String::new()
        };
        format!(
            r#"{{"mediaType":"application/vnd.dev.sigstore.trustedroot+json;version=0.1",
                {logs}
                "certificateAuthorities":[{{"uri":"http://localhost:5555",
                  "certChain":{{"certificates":[{{"rawBytes":"{ca}"}}]}},
                  "validFor":{{"start":"1970-01-01T00:00:00Z"}}}}]}}"#,
            ca = b64.encode(ca_der)
        )
        .into_bytes()
    }

    #[test]
    fn load_trusted_root_json_extracts_fulcio_ctfe_and_rekor_material() {
        let ca = real_cert_der();
        let tr = TrustRoot::load_trusted_root_json(&trusted_root_json(&ca, true)).expect("valid trusted root JSON");
        assert_eq!(tr.der_certs(), &[ca], "the Fulcio anchor must round-trip");
        // The CTFE key is what makes SCT verification possible at all; a trust
        // root that silently harvests zero of them verifies nothing.
        assert_eq!(tr.ctfe_key_map().len(), 1, "one CT log key: {:?}", tr.ctfe_key_map());
        assert_eq!(tr.rekor_key_map().len(), 1, "one Rekor key: {:?}", tr.rekor_key_map());
        let pem = tr.rekor_public_key_pem().expect("Rekor key pinned");
        assert!(pem.contains("BEGIN PUBLIC KEY"), "Rekor key re-encoded to PEM: {pem}");
    }

    #[test]
    fn load_trusted_root_json_without_logs_pins_no_rekor_key() {
        let tr = TrustRoot::load_trusted_root_json(&trusted_root_json(&real_cert_der(), false)).expect("valid");
        assert!(tr.rekor_public_key_pem().is_none(), "no tlogs -> no pinned Rekor key");
        assert!(tr.ctfe_key_map().is_empty(), "no ctlogs -> no CTFE key");
    }

    #[test]
    fn load_trusted_root_json_rejects_no_authorities() {
        match TrustRoot::load_trusted_root_json(br#"{"tlogs":[]}"#) {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::NoCertificateBlocks)) => {}
            other => panic!("expected NoCertificateBlocks, got: {other:?}"),
        }
    }

    #[test]
    fn load_trusted_root_json_rejects_malformed_json() {
        match TrustRoot::load_trusted_root_json(b"not json at all") {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed { .. })) => {}
            other => panic!("expected PemParseFailed, got: {other:?}"),
        }
    }

    #[test]
    fn load_trusted_root_json_rejects_a_ca_body_that_is_not_a_certificate() {
        let json = trusted_root_json(&[0x30, 0x03, 0x02, 0x01, 0x01], false);
        match TrustRoot::load_trusted_root_json(&json) {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::PemParseFailed { detail })) => {
                assert!(detail.contains("invalid X.509 certificate"), "detail: {detail}");
            }
            other => panic!("expected PemParseFailed for a non-certificate CA body, got: {other:?}"),
        }
    }

    #[test]
    fn from_material_carries_all_three_kinds() {
        let ca = real_cert_der();
        let tr = TrustRoot::from_material(
            vec![ca.clone()],
            BTreeMap::from([("ct".to_string(), vec![1, 2, 3])]),
            BTreeMap::from([("rekor".to_string(), vec![4, 5, 6])]),
        );
        assert_eq!(tr.der_certs(), &[ca]);
        assert_eq!(tr.ctfe_key_map().len(), 1);
        assert!(tr.rekor_public_key_pem().is_some());
    }

    #[test]
    fn the_sigstore_trait_impl_hands_back_what_was_loaded() {
        // The Verifier is constructed from exactly these three accessors, so a
        // trust root that loads material but fails to expose it verifies
        // nothing while looking healthy.
        let ca = real_cert_der();
        let tr = TrustRoot::load_trusted_root_json(&trusted_root_json(&ca, true)).expect("valid");
        assert_eq!(
            SigstoreTrustRootTrait::fulcio_certs(&tr).expect("certs").len(),
            1,
            "the verifier must see the Fulcio anchor"
        );
        assert_eq!(
            SigstoreTrustRootTrait::ctfe_keys(&tr).expect("ctfe").len(),
            1,
            "the verifier must see the CT log key"
        );
    }

    #[test]
    fn every_certificate_in_a_multi_hop_ca_chain_reaches_the_verifier() {
        // Where the intermediate comes from. Sigstore bundle v0.3 carries the
        // leaf alone -- `x509CertificateChain` is deprecated in favour of the
        // singular `certificate` field -- so `sigstore`'s `Verifier::new`
        // builds its `CertificatePool` from `fulcio_certs()` with an empty
        // untrusted-intermediates list. That is only sound because the trusted
        // root's `certChain` names the intermediate alongside the root, and
        // this layer hands back the whole chain.
        //
        // Dropping to the first certificate here would look harmless and would
        // still pass every test against the local stack, which runs Fulcio with
        // `--ca=fileca`: one CA, leaves signed directly by the root, no
        // intermediate to lose. It would then fail against public-good Fulcio,
        // whose leaves are signed by an intermediate.
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        let intermediate = real_cert_der();
        let root = real_cert_der();
        assert_ne!(intermediate, root, "the fixture must be two distinct certificates");
        let json = format!(
            r#"{{"mediaType":"application/vnd.dev.sigstore.trustedroot+json;version=0.1",
                "certificateAuthorities":[{{"uri":"http://localhost:5555",
                  "certChain":{{"certificates":[{{"rawBytes":"{a}"}},{{"rawBytes":"{b}"}}]}},
                  "validFor":{{"start":"1970-01-01T00:00:00Z"}}}}]}}"#,
            a = b64.encode(&intermediate),
            b = b64.encode(&root),
        )
        .into_bytes();

        let tr = TrustRoot::load_trusted_root_json(&json).expect("a two-hop CA chain is valid");
        let seen: Vec<Vec<u8>> = SigstoreTrustRootTrait::fulcio_certs(&tr)
            .expect("certs")
            .iter()
            .map(|c| c.as_ref().to_vec())
            .collect();
        assert_eq!(
            seen,
            vec![intermediate, root],
            "both hops must reach the verifier, in the order the document names them",
        );
    }

    /// The rotation case the log-id-aware selector exists for: two Rekor keys
    /// in one trust root. `rekor_public_key_pem` answers with whichever `logId`
    /// sorts first, so a bundle from the *other* log would verify against the
    /// wrong key and report a valid signature as corrupt data (`RekorSetInvalid`
    /// -> exit 65, whose remedy reads "file a bug"). Selecting by log id is what
    /// avoids that; an unknown id still falls back, so a single-log private
    /// stack that writes no meaningful id keeps working.
    #[test]
    fn the_rekor_key_is_selectable_by_log_id_and_falls_back_when_unknown() {
        let tr = TrustRoot::from_material(
            vec![real_cert_der()],
            BTreeMap::new(),
            BTreeMap::from([("aa".to_string(), vec![1, 1, 1]), ("bb".to_string(), vec![2, 2, 2])]),
        );
        let pem_of = |der: &[u8]| pem::encode(&pem::Pem::new("PUBLIC KEY", der.to_vec()));

        assert_eq!(
            tr.rekor_public_key_pem_for("bb").as_deref(),
            Some(pem_of(&[2, 2, 2]).as_str()),
            "the second log's key must be reachable, not shadowed by the first"
        );
        assert_eq!(
            tr.rekor_public_key_pem().as_deref(),
            Some(pem_of(&[1, 1, 1]).as_str()),
            "the log-id-unaware accessor answers with the first key in logId order"
        );
        assert_eq!(
            tr.rekor_public_key_pem_for("unknown").as_deref(),
            Some(pem_of(&[1, 1, 1]).as_str()),
            "an unknown log id falls back rather than refusing"
        );
    }

    /// A resolver that refuses every name and remembers which it was asked.
    struct RecordingResolver(Arc<Mutex<Vec<String>>>);

    impl reqwest::dns::Resolve for RecordingResolver {
        fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(name.as_str().to_owned());
            Box::pin(async { Err("refused by the recording resolver".into()) })
        }
    }

    /// A `reqwest::Error` that `is_connect()`, from a client whose resolver refuses every name.
    async fn connect_error() -> reqwest::Error {
        let client = reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(Arc::new(RecordingResolver(Arc::default())))
            .build()
            .expect("a client with a custom resolver builds");
        let error = client
            .get("http://tuf.invalid/")
            .send()
            .await
            .expect_err("the resolver refuses every name");
        assert!(error.is_connect(), "fixture must be a connect failure: {error:?}");
        error
    }

    /// An error wrapper that exposes its cause only through `source()`, like `tough`'s transport error.
    #[derive(Debug)]
    struct Wrapper(Box<dyn std::error::Error + 'static>);

    #[tokio::test]
    async fn a_proxy_407_on_the_tuf_fetch_is_an_authentication_failure() {
        let error = crate::sign::error::refused_by_a_407_proxy().await;
        assert!(matches!(
            tuf_fetch_failed(&Wrapper(Box::new(error))),
            VerifyErrorKind::ProxyAuthRefused
        ));
    }

    /// A connection that died after it was established is as transient on the TUF leg as on the registry's.
    #[tokio::test]
    async fn a_hang_up_after_connect_on_the_tuf_fetch_is_a_fetch_failure() {
        let addr = ocx_test_support::net::serve_hangup().await;
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("a stock client builds")
            .get(format!("http://{addr}/"))
            .send()
            .await
            .expect_err("a hang-up fails the request");
        assert!(
            !error.is_connect(),
            "precondition: the connection was established: {error:?}"
        );
        assert!(matches!(
            tuf_fetch_failed(&Wrapper(Box::new(error))),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
        ));
    }

    /// A certificate the client does not trust is a connect error: the fetch failed, and key-only verification carries on.
    #[tokio::test]
    async fn a_refused_certificate_on_the_tuf_fetch_is_a_fetch_failure() {
        use ocx_test_support::pki::{TestPki, serve_https};
        let pki = TestPki::mint();
        let addr = serve_https(&pki).await;
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("a stock client builds")
            .get(format!("https://{addr}/"))
            .send()
            .await
            .expect_err("the minted root is not trusted");
        assert!(
            error.is_connect(),
            "precondition: a refused certificate is a connect error: {error:?}"
        );
        assert!(matches!(
            tuf_fetch_failed(&Wrapper(Box::new(error))),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
        ));
    }

    /// A request that never left the client is no network fault.
    #[tokio::test]
    async fn a_builder_error_on_the_tuf_fetch_is_not_a_fetch_failure() {
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("a stock client builds")
            .get("http://[not-a-url")
            .send()
            .await
            .expect_err("the url does not parse");
        assert!(error.is_builder(), "precondition: {error:?}");
        assert!(matches!(
            tuf_fetch_failed(&Wrapper(Box::new(error))),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    impl std::fmt::Display for Wrapper {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("wrapper")
        }
    }

    impl std::error::Error for Wrapper {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(self.0.as_ref())
        }
    }

    #[tokio::test]
    async fn a_connect_failure_deep_in_the_chain_is_a_fetch_failure() {
        let error = Wrapper(Box::new(Wrapper(Box::new(connect_error().await))));
        assert!(
            matches!(
                tuf_fetch_failed(&error),
                VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
            ),
            "a connect failure in the source chain must classify as TufFetchFailed"
        );
    }

    #[test]
    fn a_local_io_fault_stays_asset_read_failed() {
        let error = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(matches!(
            tuf_fetch_failed(&error),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    #[test]
    fn a_network_io_fault_is_a_fetch_failure() {
        let error = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
        assert!(matches!(
            tuf_fetch_failed(&error),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
        ));
    }

    /// What `sigstore` raises when the embedded root has expired and `tough` found no newer one.
    fn expired(role: tough::schema::RoleType) -> SigstoreError {
        use snafu::GenerateImplicitData;
        SigstoreError::TufError(Box::new(tough::error::Error::ExpiredMetadata {
            role,
            backtrace: snafu::Backtrace::generate(),
        }))
    }

    #[test]
    fn an_expired_root_is_a_fetch_failure() {
        let kind = tuf_fetch_failed(&expired(tough::schema::RoleType::Root));
        assert!(
            matches!(
                kind,
                VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
            ),
            "an expired root means no newer root was fetched; got {kind:?}"
        );
        assert!(
            kind.to_string().contains("expired"),
            "the cause must stay visible: {kind}"
        );
        assert!(
            kind.to_string().contains("--sigstore-trusted-root"),
            "the offline way out must be named: {kind}"
        );
    }

    #[test]
    fn an_expired_timestamp_stays_asset_read_failed() {
        assert!(matches!(
            tuf_fetch_failed(&expired(tough::schema::RoleType::Timestamp)),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    /// Tampered TUF metadata is a refusal, never a retryable outage: a 75 here would invite a retry loop on forged
    /// roots and let verify fall back to key-only trust.
    #[test]
    fn a_root_that_fails_verification_stays_asset_read_failed() {
        use snafu::GenerateImplicitData;
        let tampered = tough::error::Error::VerifyMetadata {
            role: tough::schema::RoleType::Root,
            source: tough::schema::Error::SignatureThreshold {
                role: tough::schema::RoleType::Root,
                threshold: 3,
                valid: 1,
                backtrace: snafu::Backtrace::generate(),
            },
            backtrace: snafu::Backtrace::generate(),
        };
        let wrapped = SigstoreError::TufError(Box::new(tampered));
        assert!(matches!(
            tuf_fetch_failed(&wrapped),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    #[test]
    fn a_target_hash_mismatch_stays_asset_read_failed() {
        use snafu::GenerateImplicitData;
        let mismatch = || tough::error::Error::HashMismatch {
            context: "trusted_root.json".to_owned(),
            calculated: "aa".to_owned(),
            expected: "bb".to_owned(),
            backtrace: snafu::Backtrace::generate(),
        };
        assert!(matches!(
            tuf_fetch_failed(&mismatch()),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
        let wrapped = Wrapper(Box::new(SigstoreError::TufError(Box::new(mismatch()))));
        assert!(matches!(
            tuf_fetch_failed(&wrapped),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    #[test]
    fn a_non_tough_sigstore_error_stays_asset_read_failed() {
        assert!(matches!(
            tuf_fetch_failed(&SigstoreError::UnexpectedError("x".to_owned())),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    #[test]
    fn an_io_error_in_the_chain_is_a_fetch_failure() {
        let error = Wrapper(Box::new(std::io::Error::from(std::io::ErrorKind::ConnectionReset)));
        assert!(matches!(
            tuf_fetch_failed(&error),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
        ));
    }

    #[test]
    fn an_error_with_no_transport_cause_stays_asset_read_failed() {
        // A reqwest error that is neither connect nor timeout, under a wrapper with no other cause.
        let builder_error = reqwest::Client::new()
            .get("http://[bad")
            .build()
            .expect_err("an unparseable URL does not build");
        assert!(!builder_error.is_connect() && !builder_error.is_timeout());
        for error in [Wrapper(Box::new(builder_error)), Wrapper(Box::new(std::fmt::Error))] {
            assert!(
                matches!(
                    tuf_fetch_failed(&error),
                    VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
                ),
                "no transport cause must stay AssetReadFailed: {error:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_refused_repository_host_stays_asset_read_failed() {
        let refused = Url::parse("https://10.0.0.1/").expect("literal URL");
        let error = resolve_sigstore_url(&refused, &[])
            .await
            .expect_err("the SSRF guard refuses a private target");
        assert!(matches!(
            asset_read_failed(error),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    #[test]
    fn a_dns_failure_on_the_repository_host_is_a_fetch_failure() {
        let error = SsrfError::Resolution {
            host: "tuf.invalid".to_owned(),
            source: std::io::Error::other("no such host"),
        };
        let kind = ssrf_failure(error);
        assert!(
            matches!(
                kind,
                VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })
            ),
            "a resolution failure is a transient outage; got {kind:?}"
        );
    }

    #[test]
    fn a_forbidden_repository_target_stays_asset_read_failed() {
        let error = SsrfError::ForbiddenTarget {
            host: "tuf.example".to_owned(),
            ip: "10.0.0.1".parse().expect("literal IP"),
        };
        assert!(matches!(
            ssrf_failure(error),
            VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::AssetReadFailed { .. })
        ));
    }

    /// The seam itself: the TUF fetch dials through the client it is handed,
    /// and what it dials is the host [`SIGSTORE_TUF_URL`] names.
    ///
    /// Two reds. Fetching through `SigstoreTrustRoot::new` instead of
    /// `new_with_client` resolves with the default client, so the fetch either
    /// succeeds for real or fails without ever asking the recorder -- the
    /// match or the non-empty check fails; a drift between the literal here
    /// and the base `sigstore` hardcodes fails the equality. No network: the
    /// resolver refuses before any dial, and `no_proxy` keeps an ambient
    /// `HTTPS_PROXY` from turning the recorded name into the proxy's.
    #[tokio::test]
    async fn the_tuf_fetch_dials_through_the_injected_client() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let client = reqwest::Client::builder()
            .no_proxy()
            .dns_resolver(Arc::new(RecordingResolver(Arc::clone(&asked))))
            .build()
            .expect("a client with a custom resolver builds");
        let cache = tempfile::tempdir().expect("temp cache dir");

        match TrustRoot::fetch_with(cache.path(), client).await {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed { .. })) => {}
            other => panic!("expected TufFetchFailed from a refused dial, got: {other:?}"),
        }

        let expected = Url::parse(SIGSTORE_TUF_URL)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .expect("SIGSTORE_TUF_URL names a host");
        let asked = asked.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        assert!(
            !asked.is_empty(),
            "the fetch never asked the injected client's resolver: the seam is bypassed"
        );
        assert!(
            asked.iter().all(|name| name.eq_ignore_ascii_case(&expected)),
            "the fetch dialed {asked:?}, expected only {expected}"
        );
    }

    /// The blackholed-endpoint case: a TUF endpoint that completes the TCP
    /// handshake and then sends nothing. Without the deadline this is an
    /// unbounded hang with no exit code -- in `ocx package verify`, and through
    /// the auto-verify hook in every covered install on a machine whose trust
    /// cache is cold or expired, turning the fail-closed policy gate into
    /// fail-hung.
    ///
    /// Asserted at [`with_deadline`] rather than through `load_embedded`: the
    /// client seam could pin the repository host to a local listener that
    /// accepts and never answers, but that proves the budget only by waiting
    /// it out, and the shared client's own per-request timeouts would fire
    /// first.
    ///
    /// No clock dependence, so no flake and no multi-second test: the budget is
    /// already spent before the first poll and the fetch is never ready, so
    /// `Elapsed` is decided by poll order alone. That is stricter than a paused
    /// clock would be here, not weaker -- it removes the timer from the
    /// assertion rather than merely fast-forwarding it (ASYNC-13's concern is a
    /// real multi-second sleep in the suite, which this has none of).
    #[tokio::test]
    async fn a_tuf_fetch_that_never_answers_hits_the_deadline() {
        let never_answers = std::future::pending::<Result<(), VerifyErrorKind>>();
        match with_deadline(Duration::ZERO, never_answers).await {
            Err(VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchTimeout)) => {}
            other => panic!("expected TufFetchTimeout, got: {other:?}"),
        }
    }

    /// The other half of the proof: at the real budget, a fetch that is merely
    /// not ready on its first poll still passes its value through. Progress here
    /// comes from the scheduler, never from the clock, so for this to time out
    /// the full 60s would have to elapse across a handful of yields -- which is
    /// why it can carry [`TUF_FETCH_DEADLINE`] itself without becoming
    /// load-sensitive.
    #[tokio::test]
    async fn a_tuf_fetch_that_answers_inside_the_deadline_is_not_cut_short() {
        let answers_after_yielding = async {
            for _ in 0..8 {
                tokio::task::yield_now().await;
            }
            Ok::<_, VerifyErrorKind>(7u8)
        };
        let fetched = with_deadline(TUF_FETCH_DEADLINE, answers_after_yielding)
            .await
            .expect("a fetch that answers inside the deadline must pass through");
        assert_eq!(fetched, 7, "the fetched value must survive the wrapper");
    }
}
