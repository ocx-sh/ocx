// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Why a signed index catalog was refused; each variant declares its exit code and `error.detail` slug.

use chrono::{DateTime, Utc};

use crate::error::SourceError;

/// A refusal under `index_signature = "enforce"`.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum IndexTrustError {
    /// The source serves no signature beside its catalog.
    #[error("{registry} serves no catalog signature")]
    #[exit(
        NotFound,
        slug = "index_signature_not_found",
        summary = "The index serves no signature for its catalog"
    )]
    SignatureNotFound { registry: String },

    /// The signature does not hold over the catalog bytes.
    #[error("{registry} serves a catalog signature that does not verify: {reason}")]
    #[exit(
        DataError,
        slug = "index_signature_invalid",
        summary = "The index catalog's signature does not verify"
    )]
    SignatureInvalid { registry: String, reason: String },

    /// The catalog's signer is not on `index_publishers` for this registry.
    #[error("{registry} catalog is not signed by a signer that index_publishers lists")]
    #[exit(
        PermissionDenied,
        slug = "index_publisher_mismatch",
        summary = "The index catalog is not signed by a signer that index_publishers lists"
    )]
    PublisherMismatch { registry: String },

    /// The signature could not be checked because no Sigstore trust root was available.
    ///
    /// Classified as its source is, so a failed TUF fetch exits as the retryable fetch fault it is.
    #[error("index catalog signature could not be checked")]
    #[exit(
        with = source_cause,
        rows((
            Failure,
            slug = "index_trust_root_unavailable",
            summary = "The index catalog signature could not be checked: no trust root"
        ))
    )]
    TrustRootUnavailable {
        #[source]
        source: SourceError,
    },

    /// Every `index_publishers` entry is of a kind this build does not know.
    #[error("no index_publishers entry for {registry} is of a kind this ocx understands")]
    #[exit(
        Unsupported,
        slug = "index_publishers_unrecognized",
        summary = "No index publisher entry is of a kind this build understands"
    )]
    PublishersUnrecognized { registry: String },

    /// The catalog's validity window has ended, or it carries none.
    #[error("{registry} catalog is expired{}", expires.map(|at| format!(" since {}", at.to_rfc3339())).unwrap_or_default())]
    #[exit(
        PolicyBlocked,
        slug = "index_catalog_expired",
        summary = "The index catalog's validity window has ended"
    )]
    CatalogExpired {
        registry: String,
        expires: Option<DateTime<Utc>>,
    },

    /// A verified catalog expires earlier than one this machine verified before.
    #[error("{registry} catalog expires {served}, before the {recorded} this machine already verified")]
    #[exit(
        DataError,
        slug = "index_catalog_rollback",
        summary = "The index catalog is older than one already verified"
    )]
    CatalogRollback {
        registry: String,
        served: DateTime<Utc>,
        recorded: DateTime<Utc>,
    },

    /// A root document's digest differs from the one the verified catalog lists.
    #[error("{registry} root for {package} does not match the digest its signed catalog lists")]
    #[exit(
        DataError,
        slug = "root_document_digest_mismatch",
        summary = "A root document differs from the digest its signed catalog lists"
    )]
    RootDigestMismatch { registry: String, package: String },

    /// The verified catalog lists no entry for the package.
    #[error("{registry} signed catalog lists no entry for {package}")]
    #[exit(
        NotFound,
        slug = "index_package_not_in_catalog",
        summary = "The signed catalog lists no entry for the package"
    )]
    PackageNotInCatalog { registry: String, package: String },

    /// The catalog lists a root the server does not serve.
    #[error("{registry} signed catalog lists {package}, which the index does not serve")]
    #[exit(
        NotFound,
        slug = "root_document_not_found",
        summary = "A package the signed catalog lists is not served"
    )]
    RootNotFound { registry: String, package: String },
}

/// Starts the cause walk at the held error: [`SourceError::source`] skips it, so a chain over the field would lose
/// its verdict.
fn source_cause(error: &IndexTrustError, [row]: [ocx_exit::Row; 1]) -> ocx_exit::Pick<'_> {
    match error {
        IndexTrustError::TrustRootUnavailable { source } => ocx_exit::Pick::chain(source.as_error(), row),
        _ => ocx_exit::Pick::row(row),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reds on: the carrier both displaying its cause and returning it from `source()`.
    #[test]
    fn an_unavailable_trust_root_prints_its_cause_once() {
        let error = IndexTrustError::TrustRootUnavailable {
            source: SourceError::new(std::io::Error::other("no trusted root for localhost:5555")),
        };
        let mut chain = vec![error.to_string()];
        let mut next = std::error::Error::source(&error);
        while let Some(cause) = next {
            chain.push(cause.to_string());
            next = cause.source();
        }
        let text = chain.join(": ");
        assert_eq!(text.matches("no trusted root for localhost:5555").count(), 1, "{text}");
    }
}
