// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Rekor v1 transparency-log client — `POST /api/v1/log/entries`.
//!
//! Rekor v2 is not supported: ocx-sh/ocx#107.

use std::collections::BTreeMap;

use ocx_oci::endpoint::BodyReadError;
use ocx_oci::transport_policy::{Attempt, RetryBudget, RetryPolicy, run};
use serde::{Deserialize, Serialize};
use sigstore::rekor::models::log_entry::RekorInclusionProof;
use url::Url;

use super::error::SignErrorKind;
use crate::attest::TLOG_KIND_WRITTEN;

/// A Rekor log entry with its Signed Entry Timestamp.
pub(super) struct RekorEntry {
    pub(super) log_index: u64,
    pub(super) integrated_time: u64,
    pub(super) log_id: String,
    pub(super) signed_entry_timestamp: Vec<u8>,
    /// The log-entry body as Rekor persisted it, never our proposal bytes: Rekor
    /// re-canonicalizes, and the SET and Merkle leaf cover its bytes.
    pub(super) canonicalized_body: Vec<u8>,
    /// The Merkle inclusion proof, when the log returned one inline.
    pub(super) inclusion_proof: Option<RekorInclusionProof>,
}

/// Rekor v1 client.
pub(super) struct RekorClient {
    url: Url,
}

#[derive(Serialize)]
struct HashedRekordProposal<'a> {
    kind: &'a str,
    #[serde(rename = "apiVersion")]
    api_version: &'a str,
    spec: HashedRekordSpec<'a>,
}

#[derive(Serialize)]
struct HashedRekordSpec<'a> {
    signature: RekorSignature<'a>,
    data: RekorData<'a>,
}

#[derive(Serialize)]
struct RekorSignature<'a> {
    content: &'a str,
    #[serde(rename = "publicKey")]
    public_key: RekorPublicKey<'a>,
}

#[derive(Serialize)]
struct RekorPublicKey<'a> {
    content: &'a str,
}

#[derive(Serialize)]
struct RekorData<'a> {
    hash: RekorHash<'a>,
}

#[derive(Serialize)]
struct RekorHash<'a> {
    algorithm: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
struct DsseProposal<'a> {
    kind: &'a str,
    #[serde(rename = "apiVersion")]
    api_version: &'a str,
    spec: DsseSpec<'a>,
}

#[derive(Serialize)]
struct DsseSpec<'a> {
    #[serde(rename = "proposedContent")]
    proposed_content: DsseProposedContent<'a>,
}

#[derive(Serialize)]
struct DsseProposedContent<'a> {
    /// A JSON string, not a nested object: the log hashes exactly the bytes the signer produced.
    envelope: &'a str,
    verifiers: [String; 1],
}

#[derive(Deserialize)]
struct RekorLogEntry {
    body: String,
    #[serde(rename = "logIndex")]
    log_index: u64,
    #[serde(rename = "integratedTime")]
    integrated_time: u64,
    #[serde(rename = "logID")]
    log_id: String,
    verification: RekorVerification,
}

#[derive(Deserialize)]
struct RekorVerification {
    #[serde(rename = "signedEntryTimestamp")]
    signed_entry_timestamp: String,
    #[serde(rename = "inclusionProof")]
    inclusion_proof: Option<RekorInclusionProof>,
}

impl RekorClient {
    pub(super) fn new(url: Url) -> Self {
        Self { url }
    }

    /// Upload a `hashedrekord` entry for `signature_der` over `payload_digest_hex` (lowercase hex SHA-256),
    /// returning the log entry + SET.
    pub(super) async fn upload_entry(
        &self,
        signature_der: &[u8],
        cert_pem: &str,
        payload_digest_hex: &str,
    ) -> Result<RekorEntry, SignErrorKind> {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD;
        let sig_b64 = b64.encode(signature_der);
        let cert_b64 = b64.encode(cert_pem.as_bytes());

        let proposal = HashedRekordProposal {
            kind: "hashedrekord",
            api_version: "0.0.1",
            spec: HashedRekordSpec {
                signature: RekorSignature {
                    content: &sig_b64,
                    public_key: RekorPublicKey { content: &cert_b64 },
                },
                data: RekorData {
                    hash: RekorHash {
                        algorithm: "sha256",
                        value: payload_digest_hex,
                    },
                },
            },
        };
        let body = serde_json::to_vec(&proposal).map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        self.post_proposal(body).await
    }

    /// Upload a `dsse:0.0.1` entry for `envelope_json`, returning the log entry.
    ///
    /// `envelope_json` must be the exact serialized envelope, never a re-serialization of a parsed one.
    pub(super) async fn upload_dsse_entry(
        &self,
        envelope_json: &[u8],
        leaf_pem: &str,
    ) -> Result<RekorEntry, SignErrorKind> {
        let envelope = std::str::from_utf8(envelope_json).map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        self.post_proposal(dsse_proposal_body(envelope, leaf_pem)?).await
    }

    /// POST a proposed entry and decode the log's answer.
    ///
    /// A transient failure is retried on the shared ladder: the proposal bytes are fixed, so a repeat is idempotent,
    /// and a log that is slow under load (Trillian queueing) answers the next attempt.
    async fn post_proposal(&self, body: Vec<u8>) -> Result<RekorEntry, SignErrorKind> {
        let policy = RetryPolicy::default();
        let budget = RetryBudget::new();
        run(&policy, &budget, |index| {
            let body = body.clone();
            async move {
                match self.post_once(body, index > 0).await {
                    Err(SignErrorKind::TransparencyLogUnavailable) => Attempt::Retry {
                        retry_after: None,
                        terminal: Err(SignErrorKind::TransparencyLogUnavailable),
                    },
                    outcome => Attempt::Done(outcome),
                }
            }
        })
        .await
    }

    /// One POST. `retried` marks a repeat, where a 409 can be the earlier attempt's own entry landing late.
    async fn post_once(&self, body: Vec<u8>, retried: bool) -> Result<RekorEntry, SignErrorKind> {
        let endpoint = self
            .url
            .join("api/v1/log/entries")
            .map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        let response = send(
            ocx_oci::endpoint::sigstore_http_client()
                .post(endpoint)
                .header("Content-Type", "application/json")
                .body(body),
        )
        .await?;

        let status = response.status();
        if retried && status == reqwest::StatusCode::CONFLICT {
            return self.existing_entry(&response).await;
        }
        if !status.is_success() {
            return Err(classify_upload_status(status));
        }
        Self::decode(response).await
    }

    /// Fetch the entry a 409 names, so an attempt that landed before its reply was lost still yields the SET.
    async fn existing_entry(&self, conflict: &reqwest::Response) -> Result<RekorEntry, SignErrorKind> {
        // Only the entry id is taken from `Location`; the host is always ours, never the response's.
        let entry_id = conflict
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|location| location.trim_end_matches('/').rsplit('/').next())
            .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or(SignErrorKind::RekorSetMalformed)?;
        let endpoint = self
            .url
            .join(&format!("api/v1/log/entries/{entry_id}"))
            .map_err(|e| SignErrorKind::Internal(Box::new(e)))?;
        let response = send(ocx_oci::endpoint::sigstore_http_client().get(endpoint)).await?;
        if !response.status().is_success() {
            return Err(classify_upload_status(response.status()));
        }
        Self::decode(response).await
    }

    async fn decode(response: reqwest::Response) -> Result<RekorEntry, SignErrorKind> {
        // Capped: nothing in the Rekor API bounds what the endpoint returns.
        let raw = ocx_oci::endpoint::read_body_capped(response)
            .await
            .map_err(|fault| match fault {
                // The log accepted the entry and the stream broke: the same retry as a failed send.
                BodyReadError::Transport => SignErrorKind::TransparencyLogUnavailable,
                BodyReadError::Oversize => SignErrorKind::RekorSetMalformed,
            })?;
        parse_upload_response(&raw)
    }
}

/// The `dsse:0.0.1` proposed-entry body for `envelope_json` and `leaf_pem`.
fn dsse_proposal_body(envelope_json: &str, leaf_pem: &str) -> Result<Vec<u8>, SignErrorKind> {
    use base64::Engine as _;
    let (kind, api_version) = TLOG_KIND_WRITTEN;

    let proposal = DsseProposal {
        kind,
        api_version,
        spec: DsseSpec {
            proposed_content: DsseProposedContent {
                envelope: envelope_json,
                verifiers: [base64::engine::general_purpose::STANDARD.encode(leaf_pem.as_bytes())],
            },
        },
    };
    serde_json::to_vec(&proposal).map_err(|e| SignErrorKind::Internal(Box::new(e)))
}

/// Send one Rekor request; both the upload and the entry lookup go through here so a failure is classified once.
async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, SignErrorKind> {
    request.send().await.map_err(send_failure)
}

/// The kind a failed Rekor request answers with: a refused tunnel is an authentication failure, a transient fault a
/// retry, anything else a log that cannot be reached on a rerun.
fn send_failure(e: reqwest::Error) -> SignErrorKind {
    if ocx_oci::transport_policy::is_proxy_auth_refusal(&e) {
        SignErrorKind::ProxyAuthRefused
    } else if ocx_oci::transport_policy::is_transient_transport_error(&e) {
        SignErrorKind::TransparencyLogUnavailable
    } else {
        // The cause carries the remedy (a refused redirect says to point the URL at the final host).
        tracing::warn!(
            "Rekor request failed and a rerun will not change that: {}",
            ocx_oci::endpoint::describe_send_failure(e)
        );
        SignErrorKind::TransparencyLogUnreachable
    }
}

/// Which failure a non-2xx upload response is.
///
/// A transient status (429 included) is a retry, or a throttled log sends the operator to file a bug; any other 5xx
/// repeats on rerun (69); a 4xx is the log refusing the entry.
fn classify_upload_status(status: reqwest::StatusCode) -> SignErrorKind {
    if ocx_oci::transport_policy::is_transient_status(status.as_u16()) {
        SignErrorKind::TransparencyLogUnavailable
    } else if status.is_server_error() {
        SignErrorKind::TransparencyLogUnreachable
    } else {
        SignErrorKind::RekorSetMalformed
    }
}

/// Decode a Rekor upload response; every failure is `RekorSetMalformed`, as the log answered 2xx.
fn parse_upload_response(raw: &[u8]) -> Result<RekorEntry, SignErrorKind> {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::STANDARD;

    let entries: BTreeMap<String, RekorLogEntry> =
        serde_json::from_slice(raw).map_err(|_| SignErrorKind::RekorSetMalformed)?;
    // Keyed by entry UUID; we uploaded one, and an empty map recorded nothing.
    let entry = entries.into_values().next().ok_or(SignErrorKind::RekorSetMalformed)?;
    let set = b64
        .decode(entry.verification.signed_entry_timestamp.as_bytes())
        .map_err(|_| SignErrorKind::RekorSetMalformed)?;
    let canonicalized_body = b64
        .decode(entry.body.as_bytes())
        .map_err(|_| SignErrorKind::RekorSetMalformed)?;

    Ok(RekorEntry {
        log_index: entry.log_index,
        integrated_time: entry.integrated_time,
        log_id: entry.log_id,
        signed_entry_timestamp: set,
        canonicalized_body,
        inclusion_proof: entry.verification.inclusion_proof,
    })
}

#[cfg(test)]
mod tests {
    //! The two branching halves of an upload response, tested over values
    //! rather than over a live log. Separate named tests per case rather than
    //! `#[rstest] #[case(...)]` rows because `rstest` is not a workspace
    //! dependency; a `for` loop over an array would abort at the first failure
    //! and report one opaque name, which is the property TEST-04 protects.

    use base64::Engine as _;
    use reqwest::StatusCode;

    use super::*;

    /// Both uploads and the entry lookup read a refused tunnel as an authentication failure, never a retry.
    #[tokio::test]
    async fn a_proxy_407_on_a_rekor_request_is_an_authentication_failure() {
        let error = crate::sign::error::refused_by_a_407_proxy().await;
        assert!(matches!(super::send_failure(error), SignErrorKind::ProxyAuthRefused));
    }

    /// A client whose proxy answers every tunnel request with a 407.
    async fn client_behind_a_407_proxy() -> reqwest::Client {
        let proxy = ocx_test_support::net::serve_canned(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await;
        reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://{proxy}")).expect("proxy url"))
            .build()
            .expect("a client with a proxy builds")
    }

    /// `send` reads a 407 on a POST (the upload's request kind) as an authentication failure.
    #[tokio::test]
    async fn send_reads_a_proxy_407_on_a_post_as_an_authentication_failure() {
        let client = client_behind_a_407_proxy().await;
        let failure = send(client.post("https://sigstore.invalid/api/v1/log/entries"))
            .await
            .err();
        assert!(
            matches!(failure, Some(SignErrorKind::ProxyAuthRefused)),
            "POST got: {failure:?}"
        );
    }

    /// `send` reads a 407 on a GET (the entry lookup's request kind) as an authentication failure.
    #[tokio::test]
    async fn send_reads_a_proxy_407_on_a_get_as_an_authentication_failure() {
        let client = client_behind_a_407_proxy().await;
        let failure = send(client.get("https://sigstore.invalid/api/v1/log/entries"))
            .await
            .err();
        assert!(
            matches!(failure, Some(SignErrorKind::ProxyAuthRefused)),
            "GET got: {failure:?}"
        );
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// A well-formed single-entry upload response, with `set` and `body` as
    /// given so a test can substitute one field at a time.
    fn response(set: &str, body: &str, inclusion_proof: &str) -> Vec<u8> {
        format!(
            r#"{{"24296f...":{{"body":"{body}","logIndex":42,"integratedTime":1700000000,\
"logID":"c0d23d","verification":{{"signedEntryTimestamp":"{set}","inclusionProof":{inclusion_proof}}}}}}}"#
        )
        .replace("\\\n", "")
        .into_bytes()
    }

    fn well_formed() -> Vec<u8> {
        response(&b64(b"set-bytes"), &b64(br#"{"kind":"hashedrekord"}"#), "null")
    }

    // ── status classification ────────────────────────────────────────────────

    #[test]
    fn a_500_repeats_on_rerun_so_it_is_not_the_retry_set() {
        // The transport retry policy keeps 500 out of the transient set: a rerun gets the same answer.
        assert!(matches!(
            classify_upload_status(StatusCode::INTERNAL_SERVER_ERROR),
            SignErrorKind::TransparencyLogUnreachable
        ));
    }

    #[test]
    fn a_502_is_the_log_being_unavailable() {
        assert!(matches!(
            classify_upload_status(StatusCode::BAD_GATEWAY),
            SignErrorKind::TransparencyLogUnavailable
        ));
    }

    #[test]
    fn a_501_is_not_the_retry_set() {
        assert!(matches!(
            classify_upload_status(StatusCode::NOT_IMPLEMENTED),
            SignErrorKind::TransparencyLogUnreachable
        ));
    }

    #[test]
    fn a_503_is_the_log_being_unavailable() {
        assert!(matches!(
            classify_upload_status(StatusCode::SERVICE_UNAVAILABLE),
            SignErrorKind::TransparencyLogUnavailable
        ));
    }

    #[test]
    fn a_429_is_the_log_being_unavailable_despite_not_being_a_server_error() {
        // The case the status class alone gets wrong: a throttled signer is
        // told to retry (exit 75), not to file a bug (exit 65).
        assert!(matches!(
            classify_upload_status(StatusCode::TOO_MANY_REQUESTS),
            SignErrorKind::TransparencyLogUnavailable
        ));
    }

    #[test]
    fn a_400_is_a_malformed_entry() {
        assert!(matches!(
            classify_upload_status(StatusCode::BAD_REQUEST),
            SignErrorKind::RekorSetMalformed
        ));
    }

    #[test]
    fn a_409_conflict_is_a_malformed_entry() {
        // Rekor answers 409 for a duplicate entry. It is not retryable and the
        // operator cannot fix it by waiting, so it must not read as unavailable.
        assert!(matches!(
            classify_upload_status(StatusCode::CONFLICT),
            SignErrorKind::RekorSetMalformed
        ));
    }

    #[test]
    fn a_422_is_a_malformed_entry() {
        assert!(matches!(
            classify_upload_status(StatusCode::UNPROCESSABLE_ENTITY),
            SignErrorKind::RekorSetMalformed
        ));
    }

    // ── response decoding ────────────────────────────────────────────────────

    #[test]
    fn a_well_formed_response_decodes_to_the_entry() {
        let entry = parse_upload_response(&well_formed()).expect("well-formed response decodes");
        assert_eq!(entry.log_index, 42);
        assert_eq!(entry.integrated_time, 1_700_000_000);
        assert_eq!(entry.log_id, "c0d23d");
        assert_eq!(entry.signed_entry_timestamp, b"set-bytes");
        assert_eq!(entry.canonicalized_body, br#"{"kind":"hashedrekord"}"#);
        assert!(entry.inclusion_proof.is_none(), "this fixture carries no proof");
    }

    #[test]
    fn an_empty_entry_map_is_malformed() {
        // A 2xx that recorded nothing. Reachable, so not `TransparencyLogUnavailable`.
        assert!(matches!(
            parse_upload_response(b"{}"),
            Err(SignErrorKind::RekorSetMalformed)
        ));
    }

    #[test]
    fn a_non_json_body_is_malformed() {
        assert!(matches!(
            parse_upload_response(b"<html>gateway</html>"),
            Err(SignErrorKind::RekorSetMalformed)
        ));
    }

    #[test]
    fn a_set_that_is_not_base64_is_malformed() {
        let raw = response("not-base64!!", &b64(br#"{"kind":"hashedrekord"}"#), "null");
        assert!(matches!(
            parse_upload_response(&raw),
            Err(SignErrorKind::RekorSetMalformed)
        ));
    }

    #[test]
    fn a_body_that_is_not_base64_is_malformed() {
        // Distinct from the SET case: the two decodes are separate `?` arms and
        // one can be dropped without the other's test noticing.
        let raw = response(&b64(b"set-bytes"), "not-base64!!", "null");
        assert!(matches!(
            parse_upload_response(&raw),
            Err(SignErrorKind::RekorSetMalformed)
        ));
    }

    // ── dsse:0.0.1 proposal ──────────────────────────────────────────────────

    #[test]
    fn a_dsse_proposal_is_the_pinned_wire_shape() {
        // Pinned as a literal, not rebuilt from the inputs: every field name
        // here is a spelling rekor matches exactly, and a body assembled by the
        // same code that the assertion re-derives would agree with itself no
        // matter which spelling it used. `envelope` is the stringified envelope
        // JSON — a JSON string, not a nested object — and `verifiers` is a
        // one-element array of the base64 leaf PEM.
        let body = dsse_proposal_body(r#"{"payload":"cA==","payloadType":"t","signatures":[]}"#, "PEM")
            .expect("a well-formed envelope encodes");
        assert_eq!(
            String::from_utf8(body).expect("the proposal is UTF-8 JSON"),
            concat!(
                r#"{"kind":"dsse","apiVersion":"0.0.1","spec":{"proposedContent":{"#,
                r#""envelope":"{\"payload\":\"cA==\",\"payloadType\":\"t\",\"signatures\":[]}","#,
                r#""verifiers":["UEVN"]}}}"#
            )
        );
    }

    #[test]
    fn a_response_missing_the_verification_object_is_malformed() {
        let raw = br#"{"24296f...":{"body":"e30=","logIndex":42,"integratedTime":1,"logID":"c0"}}"#;
        assert!(matches!(
            parse_upload_response(raw),
            Err(SignErrorKind::RekorSetMalformed)
        ));
    }

    // ── upload over a loopback stub ──────────────────────────────────────────

    /// Serve one canned HTTP response to every connection on a loopback port; returns a client on it.
    async fn client_on_stub(response: &'static [u8]) -> RekorClient {
        let addr = ocx_test_support::net::serve_canned(response).await;
        RekorClient {
            url: Url::parse(&format!("http://{addr}/")).expect("the rekor stub url parses"),
        }
    }

    #[tokio::test]
    async fn an_upload_body_that_breaks_mid_stream_is_the_log_being_unavailable() {
        let client =
            client_on_stub(b"HTTP/1.1 201 Created\r\nContent-Length: 500\r\nConnection: close\r\n\r\nabc").await;
        let failure = client.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::TransparencyLogUnavailable)),
            "got: {failure:?}"
        );
    }

    #[tokio::test]
    async fn an_oversize_upload_body_is_malformed() {
        let declared = ocx_oci::endpoint::MAX_SIGSTORE_RESPONSE_BYTES + 1;
        let head: &'static [u8] = Box::leak(
            format!("HTTP/1.1 201 Created\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n")
                .into_bytes()
                .into_boxed_slice(),
        );
        let client = client_on_stub(head).await;
        let failure = client.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::RekorSetMalformed)),
            "got: {failure:?}"
        );
    }

    #[tokio::test]
    async fn a_refused_redirect_is_permanent_not_a_retry() {
        let client = client_on_stub(
            b"HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:9/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let failure = client.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::TransparencyLogUnreachable)),
            "got: {failure:?}"
        );
    }

    #[tokio::test]
    async fn a_refused_connection_is_the_log_being_unavailable() {
        let url = {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("addr");
            drop(listener);
            Url::parse(&format!("http://{addr}/")).expect("url")
        };
        let failure = RekorClient { url }.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::TransparencyLogUnavailable)),
            "got: {failure:?}"
        );
    }

    // ── retry of a transient failure ─────────────────────────────────────────

    /// Serve `responses` in order, one per connection (the last repeats); returns the client and the request lines seen.
    async fn client_on_script(responses: Vec<String>) -> (RekorClient, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind the rekor stub");
        let addr = listener.local_addr().expect("the rekor stub has an address");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = seen.clone();
        tokio::spawn(async move {
            let mut served = 0_usize;
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut scratch = [0_u8; 8192];
                let read = socket.read(&mut scratch).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&scratch[..read]);
                let line = head.lines().next().unwrap_or_default().to_owned();
                recorded.lock().expect("request log lock").push(line);
                let response = &responses[served.min(responses.len() - 1)];
                served += 1;
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        let client = RekorClient {
            url: Url::parse(&format!("http://{addr}/")).expect("the rekor stub url parses"),
        };
        (client, seen)
    }

    fn http(status_line: &str, extra_headers: &str, body: &[u8]) -> String {
        format!(
            "HTTP/1.1 {status_line}\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            String::from_utf8_lossy(body)
        )
    }

    #[tokio::test]
    async fn a_transient_failure_is_retried_and_the_next_answer_is_used() {
        let (client, seen) = client_on_script(vec![
            http("503 Service Unavailable", "", b""),
            http("201 Created", "", &well_formed()),
        ])
        .await;
        let entry = client
            .post_proposal(b"{}".to_vec())
            .await
            .expect("the second attempt succeeds");
        assert_eq!(entry.log_index, 42);
        assert_eq!(seen.lock().expect("request log lock").len(), 2);
    }

    #[tokio::test]
    async fn a_persistent_transient_failure_stops_after_the_bounded_attempts() {
        let (client, seen) = client_on_script(vec![http("503 Service Unavailable", "", b"")]).await;
        let failure = client.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::TransparencyLogUnavailable)),
            "got: {failure:?}"
        );
        assert_eq!(seen.lock().expect("request log lock").len(), 3);
    }

    #[tokio::test]
    async fn a_conflict_after_a_retry_yields_the_entry_the_first_attempt_landed() {
        let (client, seen) = client_on_script(vec![
            http("503 Service Unavailable", "", b""),
            // The Location host is hostile: only the id may be taken from it.
            http(
                "409 Conflict",
                "Location: http://127.0.0.1:9/api/v1/log/entries/24296fab\r\n",
                b"{}",
            ),
            http("200 OK", "", &well_formed()),
        ])
        .await;
        let entry = client
            .post_proposal(b"{}".to_vec())
            .await
            .expect("the existing entry is fetched");
        assert_eq!(entry.log_index, 42);
        let requests = seen.lock().expect("request log lock").clone();
        assert_eq!(requests.len(), 3, "got: {requests:?}");
        assert!(
            requests[2].starts_with("GET /api/v1/log/entries/24296fab "),
            "got: {requests:?}"
        );
    }

    #[tokio::test]
    async fn a_conflict_on_the_first_attempt_is_not_looked_up() {
        let (client, seen) = client_on_script(vec![http(
            "409 Conflict",
            "Location: /api/v1/log/entries/24296fab\r\n",
            b"{}",
        )])
        .await;
        let failure = client.post_proposal(b"{}".to_vec()).await.err();
        assert!(
            matches!(failure, Some(SignErrorKind::RekorSetMalformed)),
            "got: {failure:?}"
        );
        assert_eq!(seen.lock().expect("request log lock").len(), 1);
    }
}
