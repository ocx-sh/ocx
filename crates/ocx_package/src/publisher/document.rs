// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Publishing a config or patch document artifact with the package cascade algebra.

use std::collections::BTreeSet;

use ocx_oci::client::{DocumentLimits, ReadAddressing};
use ocx_oci::{Client, Digest, OciIdentifier, media_type::DocumentKind};

use crate::version::Version;

/// Tags in this namespace belong to ocx itself (ADR § 7.1.3).
const RESERVED_TAG_PREFIX: &str = "__ocx.";

/// Which versions a document tag plan treats as blockers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagBlockers {
    /// The versions the registry lists: exactly what a document cascade writes.
    Listed,
    /// None: every tag the cascade could write, for a guard that must not miss one.
    None,
}

/// The tags a push of `id` writes, primary first (ADR § 7.10, § 9.3).
///
/// Raises every refusal a document push raises before its first upload, so a refused push leaves nothing behind.
///
/// # Errors
///
/// [`DocumentPublishError::TagInvalid`] for a reserved tag, `version_invalid` for `cascade` on a tag that is no
/// version, a client error from listing the existing tags.
pub async fn plan_document_tags(
    client: &Client,
    id: &OciIdentifier,
    cascade: bool,
    blockers: TagBlockers,
) -> Result<Vec<String>, DocumentPublishError> {
    let primary = id.tag_or_latest().to_string();
    if primary.starts_with(RESERVED_TAG_PREFIX) {
        return Err(DocumentPublishError::TagInvalid { tag: primary });
    }
    let version = Version::parse(&primary);
    if cascade && version.is_none() {
        return Err(crate::error::Error::VersionInvalid(primary).into());
    }
    let (true, Some(version)) = (cascade, &version) else {
        return Ok(vec![primary]);
    };
    // Canonical, never a mirror: a stale mirror would move `latest` backwards.
    let others: BTreeSet<Version> = match blockers {
        TagBlockers::Listed => client
            .list_tags_or_empty_addressed(id.clone(), ReadAddressing::Canonical)
            .await?
            .iter()
            .filter_map(|t| Version::parse(t))
            .collect(),
        TagBlockers::None => BTreeSet::new(),
    };
    Ok(crate::cascade::document_tags(&primary, version, others))
}

/// A document manifest uploaded by digest, with no tag pointing at it yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushedDocument {
    pub manifest_digest: Digest,
    /// The exact bytes the registry holds; [`tag_document`] re-writes them under each tag.
    pub manifest_bytes: Vec<u8>,
}

/// Uploads `document` as a zero-layer `kind` artifact by digest and writes no tag, so the caller can sign
/// the digest before any tag makes it reachable (ADR § 7.10, § 8.3).
///
/// # Errors
///
/// A client error from the upload or the read-back.
pub async fn push_document_untagged(
    client: &Client,
    id: &OciIdentifier,
    kind: DocumentKind,
    document: &[u8],
) -> Result<PushedDocument, DocumentPublishError> {
    let annotations = super::options::default_manifest_annotations(id.tag_or_latest());
    let digest = client.push_document(id, kind, document, &annotations).await?;
    // The manifest bytes are read back by digest: `tag_manifest` re-writes exactly what the registry holds.
    let by_digest = OciIdentifier::from_parts(id.repository(), id.registry()).clone_with_digest(digest.clone());
    let limits = DocumentLimits {
        max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
        max_document_bytes: document.len() as u64,
        max_annotations: DocumentLimits::MAX_ANNOTATIONS,
    };
    let fetched = client
        .fetch_document(&by_digest, kind, ReadAddressing::Canonical, &limits)
        .await?
        .ok_or_else(|| ocx_oci::client::error::ClientError::ManifestNotFound(by_digest.to_string()))?;
    Ok(PushedDocument {
        manifest_digest: digest,
        manifest_bytes: fetched.manifest_bytes,
    })
}

/// Writes `pushed` under each of `tags`, in order.
///
/// # Errors
///
/// [`DocumentPublishError::TagWrite`] (carrying `tags_written`) when a write fails part-way.
pub async fn tag_document(
    client: &Client,
    id: &OciIdentifier,
    pushed: &PushedDocument,
    tags: &[String],
) -> Result<DocumentPublishOutcome, DocumentPublishError> {
    client
        .tag_manifest(id, &pushed.manifest_bytes, tags)
        .await
        .map_err(|e| {
            if e.source.is_tag_conflict() {
                let tags_not_written: Vec<String> =
                    tags.iter().filter(|t| !e.tags_written.contains(t)).cloned().collect();
                let tag = tags_not_written.first().cloned().unwrap_or_default();
                DocumentPublishError::Package(crate::error::Error::TagConflict {
                    primary: tags.first() == Some(&tag),
                    tag,
                    tags_written: e.tags_written,
                    tags_not_written,
                })
            } else {
                DocumentPublishError::TagWrite {
                    tags_written: e.tags_written,
                    source: e.source,
                }
            }
        })?;
    Ok(DocumentPublishOutcome {
        tags_written: tags.to_vec(),
    })
}

/// Plans, uploads and tags in one call, signing nothing: a caller that signs composes
/// [`plan_document_tags`], [`push_document_untagged`], its signature and [`tag_document`] itself.
///
/// Every refusal happens before the first upload, so a refused push leaves nothing behind.
///
/// # Errors
///
/// As the three steps.
pub async fn publish_document_cascade(
    client: &Client,
    id: &OciIdentifier,
    kind: DocumentKind,
    document: &[u8],
    cascade: bool,
) -> Result<DocumentPublishOutcome, DocumentPublishError> {
    let tags = plan_document_tags(client, id, cascade, TagBlockers::Listed).await?;
    let pushed = push_document_untagged(client, id, kind, document).await?;
    tag_document(client, id, &pushed, &tags).await
}

/// Tags a document publish wrote, primary first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentPublishOutcome {
    pub tags_written: Vec<String>,
}

/// Why a document publish was refused.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum DocumentPublishError {
    /// The primary tag is in the reserved `__ocx.` namespace.
    #[error("tag '{tag}' is reserved: tags starting `__ocx.` belong to ocx")]
    #[exit(
        UsageError,
        slug = "document_push_tag_invalid",
        summary = "A document tag starts with the reserved `__ocx.` prefix; pick another tag"
    )]
    TagInvalid { tag: String },
    /// The tag already names an artifact of another kind.
    #[error("tag '{tag}' already holds a {existing} artifact, not a {requested}")]
    #[exit(
        PolicyBlocked,
        slug = "document_push_tag_kind_conflict",
        summary = "A document tag already holds another kind of artifact; push to a new tag"
    )]
    TagKindConflict {
        tag: String,
        existing: String,
        requested: String,
    },
    /// `--deny-notices` and the document carries a notice.
    #[error("the document carries a notice and `--deny-notices` is set: {notice}")]
    #[exit(
        PolicyBlocked,
        slug = "config_push_notice_denied",
        summary = "The config carries a notice and --deny-notices is set; remove the notice or the flag"
    )]
    NoticeDenied { notice: String },
    /// The tag or version is refused (`cascade` on a tag that is no version).
    #[error(transparent)]
    #[exit(delegate)]
    Package(#[from] crate::error::Error),
    /// A registry call failed before any tag was written.
    #[error(transparent)]
    #[exit(delegate)]
    Client(#[from] ocx_oci::client::error::ClientError),
    /// A tag write failed part-way; `tags_written` is what landed first.
    #[error("tag write failed after {} tag(s): {source}", .tags_written.len())]
    #[exit(delegate = source)]
    TagWrite {
        tags_written: Vec<String>,
        #[source]
        source: ocx_oci::client::error::ClientError,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

    const DOC: &[u8] = b"name = \"doc\"\n";
    const KINDS: [DocumentKind; 2] = [DocumentKind::Config, DocumentKind::Patch];

    fn id(tag: &str) -> OciIdentifier {
        OciIdentifier::from_parts("test/doc", "example.com").clone_with_tag(tag)
    }

    /// A stub that captures pushes and answers one `list_tags` with `existing`.
    fn stub(existing: &[&str]) -> (Client, StubTransportData) {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        data.write().tags = vec![existing.iter().map(ToString::to_string).collect()];
        (Client::with_transport(Box::new(StubTransport::new(data.clone()))), data)
    }

    async fn written(existing: &[&str], primary: &str, kind: DocumentKind, cascade: bool) -> Vec<String> {
        let (client, _) = stub(existing);
        publish_document_cascade(&client, &id(primary), kind, DOC, cascade)
            .await
            .unwrap()
            .tags_written
    }

    fn strings(tags: &[&str]) -> Vec<String> {
        tags.iter().map(ToString::to_string).collect()
    }

    /// ADR § 15.2 rows; every row runs for both kinds.
    #[tokio::test]
    async fn document_cascade_matrix() {
        // (existing, primary, cascade, expected tags written)
        let rows: &[(&[&str], &str, bool, &[&str])] = &[
            // release writes the parent chain and `latest`
            (&[], "1.2.3", true, &["1.2.3", "1.2", "1", "latest"]),
            // no cascade writes the primary only
            (&[], "1.2.3", false, &["1.2.3"]),
            // prerelease writes no rolling tag
            (&[], "1.2.3-rc1", true, &["1.2.3-rc1"]),
            // prerelease with a build writes the parent prerelease only
            (&[], "1.2.3-rc1_5", true, &["1.2.3-rc1_5", "1.2.3-rc1"]),
            // a higher patch blocks the minor and everything above it
            (&["1.2.4"], "1.2.3", true, &["1.2.3"]),
            // a higher minor blocks `1` and `latest` only
            (&["1.3.0"], "1.2.3", true, &["1.2.3", "1.2"]),
            // a higher major blocks `latest` only
            (&["2.0.0"], "1.2.3", true, &["1.2.3", "1.2", "1"]),
            // a variant writes the variant name, not `latest`
            (
                &[],
                "debug-1.2.3",
                true,
                &["debug-1.2.3", "debug-1.2", "debug-1", "debug"],
            ),
            // a tag that is no version, without cascade, is accepted
            (&[], "nightly", false, &["nightly"]),
        ];
        for kind in KINDS {
            for (existing, primary, cascade, expected) in rows {
                let got = written(existing, primary, kind, *cascade).await;
                assert_eq!(got, strings(expected), "{kind:?} {primary} existing={existing:?}");
            }
        }
    }

    #[tokio::test]
    async fn document_cascade_matches_package_cascade_on_version_grid() {
        let grid = [
            "1.2.3",
            "1.2.4",
            "1.3.0",
            "2.0.0",
            "1.2.3-rc1",
            "1.2.3-rc1_2",
            "0.1.0",
            "1.0.0",
            "debug-1.2.3",
            "debug-2.0.0",
        ];
        for kind in KINDS {
            for primary in grid {
                for existing in [
                    &[][..],
                    &grid[..],
                    &["1.2.4", "1.3.0"][..],
                    &["2.0.0", "debug-3.0.0"][..],
                ] {
                    let version = Version::parse(primary).unwrap();
                    let others = existing.iter().filter_map(|t| Version::parse(t));
                    let (versions, is_latest) = crate::cascade::cascade(&version, others);
                    let mut expected: Vec<String> = versions.iter().map(ToString::to_string).collect();
                    if is_latest {
                        expected.push(version.variant().map_or("latest".to_string(), str::to_string));
                    }
                    assert_eq!(
                        written(existing, primary, kind, true).await,
                        expected,
                        "{kind:?} {primary} existing={existing:?}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn document_push_checks_tag_before_upload() {
        for kind in KINDS {
            for (primary, cascade) in [("__ocx.x", false), ("__ocx.1.0.0", true), ("nightly", true)] {
                let (client, data) = stub(&[]);
                let error = publish_document_cascade(&client, &id(primary), kind, DOC, cascade)
                    .await
                    .unwrap_err();
                match primary {
                    "nightly" => assert!(
                        matches!(
                            error,
                            DocumentPublishError::Package(crate::error::Error::VersionInvalid(_))
                        ),
                        "{error:?}"
                    ),
                    _ => assert!(matches!(error, DocumentPublishError::TagInvalid { .. }), "{error:?}"),
                }
                let calls = data.read().calls.clone();
                assert!(
                    !calls.iter().any(|c| c.starts_with("push") || c == "list_tags"),
                    "{primary}: {calls:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn version_annotation_only_for_a_version_primary_tag() {
        let limits = DocumentLimits {
            max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
            max_document_bytes: 1024,
            max_annotations: 64,
        };
        for (primary, expected) in [("debug-1.2.3", Some("1.2.3")), ("nightly", None)] {
            let (client, _) = stub(&[]);
            publish_document_cascade(&client, &id(primary), DocumentKind::Config, DOC, false)
                .await
                .unwrap();
            let fetched = client
                .fetch_document(&id(primary), DocumentKind::Config, ReadAddressing::Canonical, &limits)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                fetched
                    .annotations
                    .get(ocx_oci::annotations::VERSION)
                    .map(String::as_str),
                expected,
                "{primary}"
            );
        }
    }

    #[tokio::test]
    async fn untagged_push_writes_no_tag_until_tag_document() {
        for kind in KINDS {
            let (client, data) = stub(&[]);
            let target = id("1.2.3");
            let pushed = push_document_untagged(&client, &target, kind, DOC).await.unwrap();
            assert_eq!(
                data.read().tag_manifest_writes,
                0,
                "{kind:?}: a tag was written before tagging"
            );
            assert_eq!(data.read().digest_manifest_writes, 1);
            let tags = strings(&["1.2.3", "1.2"]);
            let outcome = tag_document(&client, &target, &pushed, &tags).await.unwrap();
            assert_eq!(outcome.tags_written, tags);
            assert_eq!(data.read().tag_manifest_writes, 2);
        }
    }

    #[tokio::test]
    async fn partial_tag_failure_surfaces_tags_written() {
        // A dry run learns the manifest digest `push_document` verifies the registry's answer against.
        let (dry, dry_data) = stub(&[]);
        publish_document_cascade(&dry, &id("1.2.3"), DocumentKind::Patch, DOC, false)
            .await
            .unwrap();
        let digest = dry_data
            .read()
            .manifests
            .iter()
            .find(|(key, _)| key.contains('@'))
            .map(|(_, (_, digest))| digest.clone())
            .expect("manifest pushed by digest");

        let (client, data) = stub(&[]);
        // The config blob, the manifest, the primary tag, then the failing rolling tag.
        data.write().push_results = vec![
            Ok(digest.clone()),
            Ok(digest.clone()),
            Ok(digest),
            Err(ocx_oci::client::error::ClientError::Authentication(Box::new(
                std::io::Error::other("immutable tag"),
            ))),
        ];
        let error = publish_document_cascade(&client, &id("1.2.3"), DocumentKind::Patch, DOC, true)
            .await
            .unwrap_err();
        let DocumentPublishError::TagWrite { tags_written, .. } = error else {
            panic!("expected TagWrite, got {error:?}");
        };
        assert_eq!(tags_written, strings(&["1.2.3"]));
    }

    #[tokio::test]
    async fn a_refused_tag_overwrite_is_a_conflict_naming_written_and_unwritten_tags() {
        let (dry, dry_data) = stub(&[]);
        publish_document_cascade(&dry, &id("1.2.3"), DocumentKind::Patch, DOC, false)
            .await
            .unwrap();
        let digest = dry_data
            .read()
            .manifests
            .iter()
            .find(|(key, _)| key.contains('@'))
            .map(|(_, (_, digest))| digest.clone())
            .expect("manifest pushed by digest");

        let (client, data) = stub(&[]);
        let conflict = ocx_oci::native::oci_client::errors::OciDistributionError::ServerError {
            code: 409,
            url: "http://registry.test/v2/test/doc/manifests/1.2".to_string(),
            message: String::new(),
        };
        data.write().push_results = vec![
            Ok(digest.clone()),
            Ok(digest.clone()),
            Ok(digest),
            Err(ocx_oci::client::error::ClientError::Registry(Box::new(conflict))),
        ];
        let error = publish_document_cascade(&client, &id("1.2.3"), DocumentKind::Patch, DOC, true)
            .await
            .unwrap_err();
        let DocumentPublishError::Package(crate::error::Error::TagConflict {
            tag,
            tags_written,
            tags_not_written,
            primary,
        }) = &error
        else {
            panic!("expected TagConflict, got {error:?}");
        };
        assert!(!primary, "a rolling tag is not the pushed version");
        assert!(error.to_string().contains("move the rolling tags"), "{error}");
        assert_eq!(tag, "1.2");
        assert_eq!(tags_written, &strings(&["1.2.3"]));
        assert_eq!(tags_not_written, &strings(&["1.2", "1", "latest"]));
        assert_eq!(
            ocx_exit::ClassifyExitCode::classify(&error),
            Some(ocx_exit::ExitCode::PolicyBlocked)
        );
    }

    #[tokio::test]
    async fn a_refused_version_tag_says_publish_a_new_version() {
        let (dry, dry_data) = stub(&[]);
        publish_document_cascade(&dry, &id("1.2.3"), DocumentKind::Patch, DOC, false)
            .await
            .unwrap();
        let digest = dry_data
            .read()
            .manifests
            .iter()
            .find(|(key, _)| key.contains('@'))
            .map(|(_, (_, digest))| digest.clone())
            .expect("manifest pushed by digest");
        let (client, data) = stub(&[]);
        let conflict = ocx_oci::native::oci_client::errors::OciDistributionError::ServerError {
            code: 409,
            url: "http://registry.test/v2/test/doc/manifests/1.2.3".to_string(),
            message: String::new(),
        };
        data.write().push_results = vec![
            Ok(digest.clone()),
            Ok(digest),
            Err(ocx_oci::client::error::ClientError::Registry(Box::new(conflict))),
        ];
        let error = publish_document_cascade(&client, &id("1.2.3"), DocumentKind::Patch, DOC, true)
            .await
            .unwrap_err();
        let message = error.to_string();
        let DocumentPublishError::Package(crate::error::Error::TagConflict { primary, .. }) = &error else {
            panic!("expected TagConflict, got {error:?}");
        };
        assert!(primary, "{message}");
        assert!(message.contains("publish a new version"), "{message}");
        assert!(!message.contains("rolling tags"), "{message}");
    }
}
