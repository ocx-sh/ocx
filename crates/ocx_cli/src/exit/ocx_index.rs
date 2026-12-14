// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Test-only: the classification tests of the `ocx_index` family. Its types declare their own codes with `#[derive(Classify)]`.

use ocx_index::error::Error as OciIndexError;

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_exit::{ClassifyExitCode, ExitCode};

    // ── moved from ocx_lib::file_structure::index_store with the impl ──

    // ── moved from ocx_lib::oci::index::chained_index with the impl ──

    // ── moved from ocx_lib::oci::index::error with the impl ──

    // ── moved from ocx_lib::oci::index::local_index with the impl ──

    // ── moved from ocx_lib::oci::index::ocx_index with the impl ──

    // ── moved from ocx_lib::oci::index::regenerate with the impl ──

    // ── moved from ocx_lib::oci::index::file_transport with the impl ──

    // ── moved from ocx_lib::oci::index::ocx_index with the impl ──

    // ── moved from ocx_lib::oci::index::file_transport with the impl ──

    // ── moved from ocx_lib::oci::index::error with the impl ──

    /// A coordination failure with no leader error to defer to still carries its
    /// own meaning: a singleflight timeout is transient, so it must reach
    /// `TempFail` (75) — the retryable class — rather than collapsing to a
    /// generic failure the way the terminal arm did.
    #[test]
    fn singleflight_timeout_classifies_as_temp_fail() {
        let error = OciIndexError::SingleflightFailed(ocx_util::singleflight::Error::Timeout);
        assert_eq!(crate::exit::classify_library_error(&error), ExitCode::TempFail);
    }

    /// An SSRF *resolution* failure classifies to `TempFail` (75), not
    /// `ConfigError` (78): no `trusted_hosts` entry fixes a host that does not
    /// resolve, and a DNS failure at connect time is already 75, so the same
    /// host must not exit 69 or 75 depending on which check hit first.
    #[test]
    fn ssrf_resolution_classifies_as_temp_fail() {
        let error = OciIndexError::Ssrf {
            source: ocx_oci::ssrf::PhysicalDialRefused {
                namespace: "ocx.sh".to_string(),
                source: ocx_oci::ssrf::SsrfError::Resolution {
                    host: "no-such-registry.invalid".to_string(),
                    source: std::io::Error::new(std::io::ErrorKind::NotFound, "name or service not known"),
                },
            },
        };
        assert_eq!(error.classify(), Some(ExitCode::TempFail));
    }

    /// Reds on: the carrier hiding its source from the chain walk, and the missing `VerifyErrorKind` rung.
    #[test]
    fn an_unavailable_trust_root_takes_the_code_and_slug_of_its_source() {
        use crate::exit::tests::assert_detail;
        use ocx_index::{error::SourceError, trust_error::IndexTrustError};
        use ocx_sign::verify::{TrustRootLoadReason, VerifyErrorKind};

        let fetch = VerifyErrorKind::TrustRootLoad(TrustRootLoadReason::TufFetchFailed {
            detail: "connection refused".to_string(),
        });
        let error = IndexTrustError::TrustRootUnavailable {
            source: SourceError::new(fetch),
        };
        assert_eq!(crate::exit::classify_library_error(&error), ExitCode::TempFail);
        assert_detail(&error, "trust_root_fetch_failed");

        let opaque = IndexTrustError::TrustRootUnavailable {
            source: SourceError::new(std::io::Error::other("no idea")),
        };
        assert_eq!(crate::exit::classify_library_error(&opaque), ExitCode::Failure);
        assert_detail(&opaque, "index_trust_root_unavailable");
    }

    /// Reds on: the cause walk starting at the carrier, which skips the held error and leaves exit 1.
    #[test]
    fn an_unavailable_trust_root_holding_a_config_fault_exits_78() {
        use crate::exit::tests::assert_detail;
        use ocx_index::{error::SourceError, trust_error::IndexTrustError};
        use ocx_sign::verify::VerifyErrorKind;

        let error = IndexTrustError::TrustRootUnavailable {
            source: SourceError::new(VerifyErrorKind::SigstoreTrustedRootMissing {
                authority: "fulcio.corp.example".into(),
            }),
        };
        assert_eq!(crate::exit::classify_library_error(&error), ExitCode::ConfigError);
        assert_detail(&error, "sigstore_trusted_root_missing");
    }

    /// Reds on: an index slug, delegated or walked, naming another cause than the exit code does,
    /// and a waiter reporting another slug than its leader.
    #[test]
    fn index_details_name_the_cause_that_decides_the_code() {
        use crate::exit::tests::assert_detail;
        use ocx_util::singleflight;

        let cases: Vec<(OciIndexError, &str)> = vec![
            (
                OciIndexError::OciClient(ocx_oci::client::error::ClientError::Authentication(Box::new(
                    std::io::Error::other("token refused"),
                ))),
                "registry_auth_failed",
            ),
            (
                OciIndexError::YankedRefused {
                    identifier: "ocx.sh/kitware/cmake:3.28".to_string(),
                },
                "yanked_refused",
            ),
            (
                index_http_failed(Some(503), "unexpected status 503"),
                "index_http_transient",
            ),
            (
                index_http_failed(Some(403), "unexpected status 403"),
                "index_http_failed",
            ),
        ];
        for (inner, slug) in cases {
            assert_detail(&inner, slug);
            let arc = ocx_index::error::ArcError::from(inner);
            assert_detail(&OciIndexError::SourceWalkFailed(arc.clone()), slug);
            let waiter = OciIndexError::SingleflightFailed(singleflight::Error::Failed(
                singleflight::SharedError::for_test(OciIndexError::SourceWalkFailed(arc)),
            ));
            assert_detail(&waiter, slug);
        }
        let timeout = OciIndexError::SingleflightFailed(singleflight::Error::Timeout);
        assert_detail(&timeout, "singleflight_timeout");
        let refused = OciIndexError::Ssrf {
            source: ocx_oci::ssrf::PhysicalDialRefused {
                namespace: "ocx.sh".to_string(),
                source: ocx_oci::ssrf::SsrfError::Resolution {
                    host: "no-such-registry.invalid".to_string(),
                    source: std::io::Error::new(std::io::ErrorKind::NotFound, "name or service not known"),
                },
            },
        };
        assert_detail(&refused, "host_resolution_failed");
    }

    /// A source failure whose inner error classifies nowhere falls back to its own row, under its own code.
    #[test]
    fn an_unclassified_source_failure_falls_back_to_its_own_row() {
        use crate::exit::tests::assert_detail;
        use ocx_util::singleflight;

        let unclassified = || {
            OciIndexError::SingleflightFailed(singleflight::Error::Failed(singleflight::SharedError::for_test(
                std::io::Error::other("leader died"),
            )))
        };
        let arc = ocx_index::error::ArcError::from(unclassified());
        assert_detail(&OciIndexError::SourceFetchFailed(arc.clone()), "index_source_failed");
        assert_detail(&OciIndexError::SourceWalkFailed(arc), "index_source_failed");
    }

    fn index_http_failed(
        status: Option<u16>,
        source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
    ) -> OciIndexError {
        OciIndexError::IndexHttpFailed {
            url: "https://index.ocx.sh/p/acme/tool.json".to_string(),
            status,
            source: source.into(),
        }
    }

    /// A connect to a port the OS just handed back: refused, with no network.
    async fn refused_connect() -> reqwest::Error {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("bind a free loopback port")
            .port();
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("a stock client builds")
            .get(format!("http://127.0.0.1:{port}/p/acme/tool.json"))
            .send()
            .await
            .expect_err("a connect to a closed port fails");
        assert!(error.is_connect(), "precondition: a connect failure, got {error:?}");
        error
    }

    /// A peer that accepts and drops: the connection died after it was established, so a rerun may succeed.
    async fn hangup_after_connect() -> reqwest::Error {
        let addr = ocx_test_support::net::serve_hangup().await;
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("a stock client builds")
            .get(format!("http://{addr}/p/acme/tool.json"))
            .send()
            .await
            .expect_err("a dropped connection fails");
        assert!(
            !error.is_connect(),
            "precondition: the connection was established, got {error:?}"
        );
        error
    }

    /// A proxy that refuses the tunnel with 407 has wrong credentials: exit 80, never 75.
    #[tokio::test]
    async fn a_proxy_407_classifies_as_auth_error() {
        let proxy = ocx_test_support::net::serve_canned(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await;
        let source = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://{proxy}")).expect("proxy url"))
            .build()
            .expect("a client with a proxy builds")
            .get("https://index.ocx.sh/p/acme/tool.json")
            .send()
            .await
            .expect_err("the proxy refuses the tunnel");
        let error = index_http_failed(None, source);
        assert_eq!(error.classify(), Some(ExitCode::AuthError));
        crate::exit::tests::assert_detail(&error, "index_proxy_auth_failed");
    }

    /// A rerun may succeed: a refused connect, a connection that died after it was established, or a 408/429/502/503/504 answer.
    #[tokio::test]
    async fn transient_index_failures_classify_as_temp_fail() {
        for status in [408, 429, 502, 503, 504] {
            let error = index_http_failed(Some(status), format!("unexpected status {status}"));
            assert_eq!(error.classify(), Some(ExitCode::TempFail), "HTTP {status}");
        }
        assert_eq!(
            index_http_failed(None, refused_connect().await).classify(),
            Some(ExitCode::TempFail),
            "a refused connect"
        );
        assert_eq!(
            index_http_failed(None, hangup_after_connect().await).classify(),
            Some(ExitCode::TempFail),
            "a hang-up after connect"
        );
    }

    /// A rerun answers the same: a terminal status, a
    /// refused certificate, a `file://` refusal or the cap — each stays `Unavailable` (69).
    #[tokio::test]
    async fn terminal_index_failures_classify_as_unavailable() {
        for status in [403, 500, 501] {
            let error = index_http_failed(Some(status), format!("unexpected status {status}"));
            assert_eq!(error.classify(), Some(ExitCode::Unavailable), "HTTP {status}");
        }
        // The hint wraps only a refused certificate; wrapping a connect error
        // proves the wrapper alone decides, whatever it carries.
        let hinted = ocx_oci::transport_policy::UntrustedCertificateHint::for_url(None, refused_connect().await);
        let cases: Vec<(&str, OciIndexError)> = vec![
            ("refused certificate", index_http_failed(None, hinted)),
            (
                "file-transport refusal",
                index_http_failed(
                    None,
                    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "permission denied"),
                ),
            ),
            ("network refused", index_http_failed(None, "network access refused")),
            (
                "oversize body",
                index_http_failed(Some(200), "response body exceeds the cap"),
            ),
        ];
        for (what, error) in cases {
            assert_eq!(error.classify(), Some(ExitCode::Unavailable), "{what}");
        }
    }

    // recovered from ocx_index::error
    /// The exit code of a concurrent resolve must not depend on who reached the
    /// key first.
    ///
    /// Both errors are built in the exact shape `walk_chain` produces: the
    /// leader propagates `SourceWalkFailed(ArcError)`, and the waiter receives
    /// that same error broadcast inside
    /// `SingleflightFailed(Failed(SharedError(..)))`. Testing only the leader
    /// cannot see the bug — the leader arm was always correct; it was the
    /// waiter's terminal `Some(Failure)` that ended the walk before the typed
    /// error underneath was ever reached.
    ///
    /// Chain-walked via [`crate::exit::classify_library_error`] rather than a single-hop
    /// `classify()`, because the whole mechanism is the walk continuing through
    /// `#[source]`.
    #[test]
    fn leader_and_waiter_classify_a_source_walk_failure_identically() {
        use ocx_util::singleflight;

        // One case per exit-code class a source walk realistically produces:
        // a rejected credential, malformed publisher data, an index that refuses
        // and one that is briefly down.
        // E1: a source walk now carries the index tier's own error, so the
        // cases are built at that type. The client case goes through the tier's
        // `OciClient` variant, which reconstructs as `ocx_lib::Error::OciClient`
        // at the CLI boundary — same error, same code, one wrapper fewer.
        let cases: Vec<(OciIndexError, ExitCode)> = vec![
            (
                OciIndexError::OciClient(ocx_oci::client::error::ClientError::Authentication(Box::new(
                    std::io::Error::other("token refused"),
                ))),
                ExitCode::AuthError,
            ),
            (
                OciIndexError::YankedRefused {
                    identifier: "ocx.sh/kitware/cmake:3.28".to_string(),
                },
                ExitCode::DataError,
            ),
            (
                OciIndexError::IndexHttpFailed {
                    url: "https://index.ocx.sh/c/index.json".to_string(),
                    status: Some(403),
                    source: "unexpected status 403".into(),
                },
                ExitCode::Unavailable,
            ),
            (
                OciIndexError::IndexHttpFailed {
                    url: "https://index.ocx.sh/c/index.json".to_string(),
                    status: Some(503),
                    source: "unexpected status 503".into(),
                },
                ExitCode::TempFail,
            ),
        ];

        for (inner, expected) in cases {
            let arc = ocx_index::error::ArcError::from(inner);
            let leader = OciIndexError::SourceWalkFailed(arc.clone());
            let waiter = OciIndexError::SingleflightFailed(singleflight::Error::Failed(
                singleflight::SharedError::for_test(OciIndexError::SourceWalkFailed(arc)),
            ));

            let leader_code = crate::exit::classify_library_error(&leader);
            let waiter_code = crate::exit::classify_library_error(&waiter);
            assert_eq!(leader_code, expected, "leader must report the source walk's own code");
            assert_eq!(
                waiter_code, leader_code,
                "waiter must report the same code as the leader for the same failure"
            );
        }
    }

    /// Reds on: an index-trust slug filed under another code than the variant exits with, or a variant
    /// that stops reporting its slug.
    #[test]
    fn index_trust_details_follow_the_code_each_error_exits_with() {
        use crate::exit::tests::assert_detail;
        use ocx_index::IndexTrustError as Trust;

        let registry = || "ocx.sh".to_owned();
        let package = || "cmake".to_owned();
        let instant = || chrono::DateTime::from_timestamp(1_800_000_000, 0).expect("a valid instant");
        assert_detail(
            &Trust::SignatureNotFound { registry: registry() },
            "index_signature_not_found",
        );
        assert_detail(
            &Trust::SignatureInvalid {
                registry: registry(),
                reason: "bad".to_owned(),
            },
            "index_signature_invalid",
        );
        assert_detail(
            &Trust::PublisherMismatch { registry: registry() },
            "index_publisher_mismatch",
        );
        assert_detail(
            &Trust::PublishersUnrecognized { registry: registry() },
            "index_publishers_unrecognized",
        );
        assert_detail(
            &Trust::CatalogExpired {
                registry: registry(),
                expires: None,
            },
            "index_catalog_expired",
        );
        assert_detail(
            &Trust::CatalogRollback {
                registry: registry(),
                served: instant(),
                recorded: instant(),
            },
            "index_catalog_rollback",
        );
        assert_detail(
            &Trust::RootDigestMismatch {
                registry: registry(),
                package: package(),
            },
            "root_document_digest_mismatch",
        );
        assert_detail(
            &Trust::PackageNotInCatalog {
                registry: registry(),
                package: package(),
            },
            "index_package_not_in_catalog",
        );
        assert_detail(
            &Trust::RootNotFound {
                registry: registry(),
                package: package(),
            },
            "root_document_not_found",
        );
    }
}
