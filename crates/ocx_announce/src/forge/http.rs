// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The hardened HTTP client both forge clients are built on.
//!
//! Keep one copy: a duplicated redirect policy drifts, and the drifted copy replays the credential.

use std::time::Duration;

use bytes::Bytes;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;

use super::ForgeError;
use super::error::status_detail;

/// Build the no-redirect, embedded-roots HTTP client the forge clients use.
///
/// Redirects stay off: reqwest replays the credential header on a cross-host 3xx,
/// leaking the token. Embedded roots keep TLS working on a host with no system trust store.
///
/// # Errors
///
/// Returns [`ForgeError::ClientBuild`] when reqwest cannot build the client.
pub fn build_forge_http_client(
    timeout: Duration,
    extra_roots: &ocx_util::tls::ExtraRoots,
) -> Result<reqwest::Client, ForgeError> {
    let builder = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(ocx_util::tls::USER_AGENT);
    extra_roots
        .seed(ocx_util::tls::seed_embedded_roots(builder))
        .build()
        .map_err(|source| ForgeError::ClientBuild { source })
}

/// Send `request` and read the whole body; a failure at either step is a [`ForgeError::Transport`] on `url`.
pub async fn send(request: reqwest::RequestBuilder, url: &str) -> Result<(StatusCode, Bytes), ForgeError> {
    let response = request.send().await.map_err(|source| ForgeError::Transport {
        url: url.to_string(),
        source,
    })?;
    let status = response.status();
    let body = response.bytes().await.map_err(|source| ForgeError::Transport {
        url: url.to_string(),
        source,
    })?;
    Ok((status, body))
}

/// A non-success `status` with `body` as its detail, `token` redacted.
pub fn status_error(url: &str, status: StatusCode, body: &[u8], token: &str) -> ForgeError {
    ForgeError::Status {
        url: url.to_string(),
        status: status.as_u16(),
        detail: status_detail(body, token),
    }
}

/// Decode `body` as JSON; a failure is a [`ForgeError::Decode`] on `url`.
pub fn parse_json(url: &str, body: &[u8]) -> Result<Value, ForgeError> {
    serde_json::from_slice(body).map_err(|source| ForgeError::Decode {
        url: url.to_string(),
        source,
    })
}

/// `builder` carrying `body` as JSON of `content_type`.
pub fn json_request(
    builder: reqwest::RequestBuilder,
    content_type: &str,
    body: &Value,
) -> Result<reqwest::RequestBuilder, ForgeError> {
    let encoded = serde_json::to_vec(body).map_err(|source| ForgeError::RequestEncode { source })?;
    Ok(builder.header(CONTENT_TYPE, content_type).body(encoded))
}

/// GET `builder` as JSON. `None` on 404; any other non-success is an error carrying `token`-redacted detail.
pub async fn get_json_optional(
    builder: reqwest::RequestBuilder,
    url: &str,
    token: &str,
) -> Result<Option<Value>, ForgeError> {
    let (status, body) = send(builder, url).await?;
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(status_error(url, status, &body, token));
    }
    Ok(Some(parse_json(url, &body)?))
}

#[cfg(test)]
mod tests {
    /// The redirect policy is the one line in this file that is a security
    /// control rather than a convenience, and `reqwest::Client` exposes no way
    /// to read its policy back — so this is a structural guard over the source.
    ///
    /// Two exclusions, and both were earned rather than anticipated. Comments are
    /// stripped so the rationale above cannot satisfy the needle. **And the test
    /// module is cut off before scanning**, because the needle is a string
    /// literal in the assertion below — which is code, not a comment. Without the
    /// split, the guard matched itself: a mutation to `Policy::limited(3)` was
    /// applied to the function above and the test still passed. The split was
    /// added after seeing that green, and the mutation now reds.
    #[test]
    fn the_forge_client_disables_redirects() {
        let source = include_str!("http.rs");
        let production = source
            .split("#[cfg(test)]")
            .next()
            .expect("split always yields a first part");
        let code: String = production
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        // The needle must be present...
        assert!(
            code.contains("redirect(reqwest::redirect::Policy::none())"),
            "the forge HTTP client must refuse redirects so the credential cannot be replayed at another host"
        );
        // ...and no OTHER redirect policy may be configured beside it, or a
        // second `.redirect(...)` call would override it while the assertion
        // above still passed.
        assert_eq!(
            code.matches(".redirect(").count(),
            1,
            "exactly one redirect policy may be configured on the forge client"
        );
    }

    /// C-007 / DX-5 / S-002 (unit tier): `build_forge_http_client` with a
    /// non-empty set succeeds, and the client it returns trusts that set — a
    /// 200 from an in-process server signed by a minted root; the same build
    /// with the default (empty) set ends in `UnknownIssuer`. Dialed by IP so
    /// no resolver is involved.
    #[tokio::test]
    async fn extra_ca_forge_client_builds_with_and_trusts_a_non_empty_root_set() {
        use ocx_test_support::pki::{TestPki, assert_untrusted_root, error_chain, serve_https};
        use ocx_util::tls::ExtraRoots;

        let pki = TestPki::mint();
        let addr = serve_https(&pki).await;
        let url = format!("https://{addr}/repos/ocx-sh/ocx/releases");

        let seeded = super::build_forge_http_client(
            std::time::Duration::from_secs(5),
            &ocx_util::tls::ExtraRoots::from_pem(pki.root_pem().as_bytes()).expect("a minted root parses"),
        )
        .expect("a non-empty root set builds");
        let response = seeded
            .get(&url)
            .send()
            .await
            .expect("the seeded forge client trusts the minted root");
        assert_eq!(response.status(), reqwest::StatusCode::OK);

        let unseeded = super::build_forge_http_client(std::time::Duration::from_secs(5), &ExtraRoots::default())
            .expect("the default set builds");
        let error = unseeded
            .get(&url)
            .send()
            .await
            .expect_err("without the root the forge client must refuse the handshake");
        let chain = error_chain(&error);
        assert_untrusted_root(&chain);
    }
}
