// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The fetch loop over `ocx_config::chain::resolve_chain` and `ocx_oci` `fetch_document`, shared by refresh,
//! `config push` and `config why` (plan DP-5).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::time::Instant;

use ocx_config::chain::{
    ChainCaps, ChainLookup, ChainOutcome, ChainRefusal, ChainResolution, GraphNode, RepositoryKey,
};
use ocx_config::document::{DocumentOrigin, MAX_DOCUMENT_BYTES, parse_config_document};
use ocx_oci::OciIdentifier;
use ocx_oci::client::error::ClientError;
use ocx_oci::client::{DocumentLimits, ReadAddressing};
use ocx_oci::media_type::DocumentKind;

use super::config_chain::DocumentError;
use crate::PackageManager;

/// One config document as the registry served it, fetched once per refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedDocument {
    /// The reference as written in `extends` (or the root).
    pub reference: String,
    /// Digest of the manifest bytes as received; never the registry-reported one.
    pub manifest_digest: ocx_oci::Digest,
    /// Digest of the config blob; names the file in `documents/`.
    pub config_digest: ocx_oci::Digest,
    /// The manifest's version annotation, when present.
    pub version: Option<String>,
    /// The document bytes.
    pub bytes: Vec<u8>,
}

/// Every document the chain below a root names, keyed by reference, and the chain they resolve to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedGraph {
    /// Documents by the reference they were fetched under.
    pub documents: BTreeMap<String, FetchedDocument>,
    /// The resolver's answer over `documents`: load order, pins and diamonds.
    pub resolution: ChainResolution,
}

/// What the resolver reads: the references fetched so far and the graph nodes they parsed into.
#[derive(Default)]
struct Fetched {
    documents: BTreeMap<String, FetchedDocument>,
    nodes: BTreeMap<ocx_oci::Digest, GraphNode>,
}

impl ChainLookup for Fetched {
    fn digest_of(&self, reference: &str) -> Option<ocx_oci::Digest> {
        // A written digest names its document before any fetch; a tag has none until it was fetched once.
        if let Some((_, written)) = reference.split_once('@') {
            return ocx_oci::Digest::try_from(written).ok();
        }
        self.documents
            .get(reference)
            .map(|document| document.manifest_digest.clone())
    }

    fn node(&self, digest: &ocx_oci::Digest) -> Option<&GraphNode> {
        self.nodes.get(digest)
    }
}

/// What a refresh already holds, so a document is fetched once: the root the seed probe read, and the config
/// blobs of the stored chain (a blob is fetched only when missing, ADR § 7.9).
#[derive(Default)]
pub(super) struct GraphSeed<'a> {
    /// A document already fetched under this reference; its manifest is not requested again.
    pub prefetched: Option<(&'a str, &'a ocx_oci::client::FetchedDocument)>,
    pub stored: &'a [(ocx_oci::Digest, Vec<u8>)],
    /// A running count of documents fetched, kept on failure too, and the count at which a fetch stops.
    pub budget: Option<(&'a std::sync::atomic::AtomicUsize, usize)>,
}

impl PackageManager {
    /// Fetches `root` and, until the resolver answers, every base it reports missing (§ 7.7, § 7.9 step 3).
    ///
    /// Each reference is fetched at most once, so a tag that moves mid-refresh keeps its first resolution.
    /// Fetches take mirrors, CA roots and the plain-HTTP allowance from the host-local tiers only, through
    /// the managed-config client. The caps of § 13.2 bound documents, visits and total bytes.
    ///
    /// # Errors
    ///
    /// [`crate::Error::OfflineMode`] without a client; [`DocumentError::NotFound`] for a reference the registry
    /// does not serve; [`DocumentError::ArtifactUnexpected`] for a wrong artifact shape; a boxed
    /// [`ChainRefusal`] for a conflict, cycle or cap; a boxed `ConfigDocumentError` for an invalid document;
    /// otherwise the client's classified error. A passed `deadline` ends a fetch as a transient failure.
    pub async fn fetch_graph(&self, root: &str, deadline: Option<Instant>) -> crate::Result<FetchedGraph> {
        self.fetch_graph_seeded(root, deadline, &GraphSeed::default()).await
    }

    /// [`Self::fetch_graph`] over a [`GraphSeed`].
    pub(super) async fn fetch_graph_seeded(
        &self,
        root: &str,
        deadline: Option<Instant>,
        seed: &GraphSeed<'_>,
    ) -> crate::Result<FetchedGraph> {
        let client = self.managed_config_client().ok_or(crate::Error::OfflineMode)?;
        let caps = ChainCaps::default();
        let limits = DocumentLimits {
            max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
            max_document_bytes: MAX_DOCUMENT_BYTES as u64,
            max_annotations: DocumentLimits::MAX_ANNOTATIONS,
        };
        let mut fetched = Fetched::default();
        let mut total_bytes = 0u64;
        loop {
            let pending = match ocx_config::chain::resolve_chain(root, &fetched, &caps) {
                ChainOutcome::Resolved(resolution) => {
                    return Ok(FetchedGraph {
                        documents: fetched.documents,
                        resolution,
                    });
                }
                ChainOutcome::Refused(refusal) => return Err(Box::new(refusal).into()),
                ChainOutcome::NeedFetch(references) => references,
            };
            let pending: BTreeSet<String> = pending
                .into_iter()
                .filter(|reference| !fetched.documents.contains_key(reference))
                .collect();
            if pending.is_empty() {
                // Every reported reference is fetched yet the resolver still lacks a node: refuse, never spin.
                return Err(DocumentError::ArtifactUnexpected {
                    reference: root.to_string(),
                    detail: "the chain resolver made no progress".to_string(),
                }
                .into());
            }
            if fetched.documents.len() + pending.len() > caps.max_documents {
                return Err(Box::new(ChainRefusal::TooManyDocuments {
                    limit: caps.max_documents,
                })
                .into());
            }
            for reference in pending {
                if let Some((fetched, limit)) = seed.budget
                    && fetched.load(Ordering::Relaxed) >= limit
                {
                    return Err(Box::new(ChainRefusal::TooManyDocuments { limit }).into());
                }
                let identifier = identifier_of(&reference)?;
                let document = match seed.prefetched.filter(|(held, _)| *held == reference) {
                    Some((_, document)) => document.clone(),
                    None => {
                        let lookup = |digest: &ocx_oci::Digest| {
                            seed.stored
                                .iter()
                                .find(|(stored, _)| stored == digest)
                                .map(|(_, bytes)| bytes.clone())
                        };
                        let read = client.fetch_document_stored(
                            &identifier,
                            DocumentKind::Config,
                            ReadAddressing::Mirrored,
                            &limits,
                            &lookup,
                        );
                        match deadline {
                            None => read.await,
                            Some(deadline) => tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), read)
                                .await
                                .unwrap_or_else(|_| {
                                    Err(ClientError::RegistryTransient(
                                        format!("deadline reached fetching '{reference}'").into(),
                                    ))
                                }),
                        }
                        .map_err(|error| document_error(&reference, error))?
                        .ok_or_else(|| DocumentError::NotFound {
                            reference: reference.clone(),
                        })?
                    }
                };
                if let Some((fetched, _)) = seed.budget {
                    fetched.fetch_add(1, Ordering::Relaxed);
                }
                if let Some((_, written)) = reference.split_once('@')
                    && written != document.manifest_digest.to_string()
                {
                    return Err(ClientError::DigestMismatch {
                        expected: written.to_string(),
                        actual: document.manifest_digest.to_string(),
                    }
                    .into());
                }
                total_bytes += document.document_bytes.len() as u64;
                if total_bytes > caps.max_total_bytes {
                    return Err(Box::new(ChainRefusal::TooManyBytes {
                        limit: caps.max_total_bytes,
                    })
                    .into());
                }
                let parsed = parse_config_document(&document.document_bytes, DocumentOrigin::Chain)
                    .map_err(|error| crate::Error::from(Box::new(error)))?;
                let repository = RepositoryKey::new(format!("{}/{}", identifier.registry(), identifier.repository()));
                // The resolver keys documents by digest, so a second repository serving the same bytes would
                // share the first one's verification; refuse rather than skip its signature and policy scope.
                if let Some(held) = fetched.nodes.get(&document.manifest_digest)
                    && held.repository != repository
                {
                    return Err(DocumentError::ArtifactUnexpected {
                        reference,
                        detail: format!(
                            "serves the same manifest as '{}'; each repository's document must differ",
                            held.repository
                        ),
                    }
                    .into());
                }
                fetched.nodes.insert(
                    document.manifest_digest.clone(),
                    GraphNode {
                        repository,
                        digest: document.manifest_digest.clone(),
                        extends: parsed.header.extends,
                        bytes: document.document_bytes.len() as u64,
                    },
                );
                fetched.documents.insert(
                    reference.clone(),
                    FetchedDocument {
                        reference,
                        manifest_digest: document.manifest_digest,
                        config_digest: document.document_digest,
                        version: document.annotations.get(ocx_oci::annotations::VERSION).cloned(),
                        bytes: document.document_bytes,
                    },
                );
            }
        }
    }
}

/// A document reference is a location the config names, fetched as written and never routed.
///
/// Public so `config update --check` reads a reference exactly as the refresh does.
pub fn identifier_of(reference: &str) -> crate::Result<OciIdentifier> {
    OciIdentifier::parse_target(reference, ocx_oci::DEFAULT_REGISTRY).map_err(|error| {
        DocumentError::ArtifactUnexpected {
            reference: reference.to_string(),
            detail: error.to_string(),
        }
        .into()
    })
}

/// A wrong artifact shape is a document error; every other client failure keeps its own classification.
///
/// Public so `config update --check` ends with the refresh's `error.detail` for the same registry state.
pub fn document_error(reference: &str, error: ClientError) -> crate::Error {
    match error {
        ClientError::UnexpectedManifestType
        | ClientError::UnexpectedArtifactType { .. }
        | ClientError::UnexpectedLayerMediaType { .. }
        | ClientError::WrongLayerCount { .. }
        | ClientError::InvalidManifest(_) => DocumentError::ArtifactUnexpected {
            reference: reference.to_string(),
            detail: error.to_string(),
        }
        .into(),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
    use ocx_oci::media_type::{DocumentKind, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
    use ocx_oci::{Algorithm, Client, ImageManifest, Manifest};
    use ocx_store::file_structure::FileStructure;

    use super::*;

    fn stub(data: &StubTransportData) -> Client {
        Client::with_transport(Box::new(StubTransport::new(data.clone())))
    }

    fn manager_over(data: &StubTransportData) -> (tempfile::TempDir, PackageManager) {
        let dir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let local = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = ocx_index::Index::from_chained(local, vec![], ocx_index::ChainMode::Offline);
        let manager = PackageManager::new(fs, index, None, "example.com").with_managed_config_client(Some(stub(data)));
        (dir, manager)
    }

    fn key(reference: &str) -> String {
        identifier_of(reference).unwrap().canonical_reference().to_string()
    }

    fn descriptor(media_type: &str, bytes: &[u8]) -> ocx_oci::Descriptor {
        ocx_oci::Descriptor {
            media_type: media_type.to_string(),
            digest: Algorithm::Sha256.hash(bytes).to_string(),
            size: bytes.len() as i64,
            urls: None,
            artifact_type: None,
            annotations: None,
        }
    }

    /// Seeds one config document under `reference`; returns the manifest digest of the bytes served.
    fn seed(data: &StubTransportData, reference: &str, toml: &str) -> ocx_oci::Digest {
        let manifest = ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(DocumentKind::Config.artifact_type().to_string()),
            config: descriptor(DocumentKind::Config.document_media_type(), toml.as_bytes()),
            layers: vec![],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&Manifest::Image(manifest)).unwrap();
        let digest = Algorithm::Sha256.hash(&bytes);
        let mut inner = data.write();
        inner.manifests.insert(key(reference), (bytes, digest.to_string()));
        inner.blobs.insert(
            Algorithm::Sha256.hash(toml.as_bytes()).to_string(),
            toml.as_bytes().to_vec(),
        );
        digest
    }

    fn extends(entries: &[&str]) -> String {
        let list: Vec<String> = entries.iter().map(|entry| format!("\"{entry}\"")).collect();
        format!("extends = [{}]\n", list.join(", "))
    }

    fn reads_of(data: &StubTransportData, reference: &str) -> usize {
        let key = key(reference);
        data.read().manifest_reads.iter().filter(|read| **read == key).count()
    }

    #[tokio::test]
    async fn byte_identical_documents_in_two_repositories_are_refused_not_merged() {
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &extends(&["example.com/signed/base:1", "example.com/unsigned/base:1"]),
        );
        let first = seed(&data, "example.com/signed/base:1", "");
        let second = seed(&data, "example.com/unsigned/base:1", "");
        assert_eq!(first, second, "the fixture serves identical bytes");
        let (_dir, manager) = manager_over(&data);
        let error = manager
            .fetch_graph("example.com/root:1", None)
            .await
            .expect_err("one repository's verification must not stand for the other");
        assert!(format!("{error:?}").contains("serves the same manifest"), "{error:?}");
    }

    #[tokio::test]
    async fn fetch_graph_need_fetch_loop_terminates() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &extends(&["example.com/mid:1"]));
        seed(&data, "example.com/mid:1", &extends(&["example.com/leaf:1"]));
        seed(&data, "example.com/leaf:1", "");
        let (_dir, manager) = manager_over(&data);
        let graph = manager.fetch_graph("example.com/root:1", None).await.unwrap();
        let order: Vec<&str> = graph.resolution.layers.iter().map(|l| l.reference.as_str()).collect();
        assert_eq!(order, ["example.com/leaf:1", "example.com/mid:1", "example.com/root:1"]);
        assert_eq!(graph.documents.len(), 3);
    }

    fn blob_pulls(data: &StubTransportData) -> usize {
        data.read()
            .calls
            .iter()
            .filter(|call| call.starts_with("pull_blob_streaming:"))
            .count()
    }

    #[tokio::test]
    async fn fetch_graph_reads_a_stored_blob_and_a_prefetched_root_without_a_request() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &extends(&["example.com/leaf:1"]));
        seed(&data, "example.com/leaf:1", "");
        let (_dir, manager) = manager_over(&data);
        let first = manager.fetch_graph("example.com/root:1", None).await.unwrap();
        assert_eq!(blob_pulls(&data), 2, "a cold fetch pulls each blob");

        let stored: Vec<_> = first
            .documents
            .values()
            .map(|document| (document.config_digest.clone(), document.bytes.clone()))
            .collect();
        let seeded = GraphSeed {
            prefetched: None,
            stored: &stored,
            budget: None,
        };
        let warm = manager
            .fetch_graph_seeded("example.com/root:1", None, &seeded)
            .await
            .unwrap();
        assert_eq!(warm, first);
        assert_eq!(blob_pulls(&data), 2, "a stored blob is not pulled again");
        assert_eq!(
            reads_of(&data, "example.com/root:1"),
            2,
            "the manifest is still resolved"
        );

        let held = stub(&data)
            .fetch_document(
                &OciIdentifier::parse_target("example.com/root:1", ocx_oci::DEFAULT_REGISTRY).unwrap(),
                DocumentKind::Config,
                ReadAddressing::Mirrored,
                &DocumentLimits {
                    max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
                    max_document_bytes: MAX_DOCUMENT_BYTES as u64,
                    max_annotations: DocumentLimits::MAX_ANNOTATIONS,
                },
            )
            .await
            .unwrap()
            .unwrap();
        let reads_before = reads_of(&data, "example.com/root:1");
        let seeded = GraphSeed {
            prefetched: Some(("example.com/root:1", &held)),
            stored: &stored,
            budget: None,
        };
        manager
            .fetch_graph_seeded("example.com/root:1", None, &seeded)
            .await
            .unwrap();
        assert_eq!(
            reads_of(&data, "example.com/root:1"),
            reads_before,
            "a prefetched root is not read again"
        );
    }

    #[tokio::test]
    async fn fetch_graph_tag_moving_mid_fetch_uses_first_resolution() {
        // A diamond reaches `base:1` twice; the registry sees one read, so a move cannot split the answer.
        let data = StubTransportData::new();
        seed(
            &data,
            "example.com/root:1",
            &extends(&["example.com/a:1", "example.com/b:1"]),
        );
        // Distinct bytes: byte-identical documents in two repositories are refused.
        seed(
            &data,
            "example.com/a:1",
            &format!("# a\n{}", extends(&["example.com/base:1"])),
        );
        seed(
            &data,
            "example.com/b:1",
            &format!("# b\n{}", extends(&["example.com/base:1"])),
        );
        seed(&data, "example.com/base:1", "");
        let (_dir, manager) = manager_over(&data);
        let graph = manager.fetch_graph("example.com/root:1", None).await.unwrap();
        assert_eq!(reads_of(&data, "example.com/base:1"), 1);
        assert_eq!(reads_of(&data, "example.com/root:1"), 1);
        assert_eq!(graph.resolution.deduplicated.len(), 1);
    }

    #[tokio::test]
    async fn fetch_graph_absent_base_reports_document_not_found() {
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", &extends(&["example.com/gone:1"]));
        let (_dir, manager) = manager_over(&data);
        let error = manager.fetch_graph("example.com/root:1", None).await.unwrap_err();
        assert!(
            matches!(&error, crate::Error::Document(DocumentError::NotFound { reference }) if reference == "example.com/gone:1"),
            "got {error:?}"
        );
    }

    /// ADR 7.9 fetch routing: a document that names `[mirrors]` of its own never reroutes any fetch.
    #[tokio::test]
    async fn document_and_rule_set_fetches_use_host_local_mirror_view() {
        let data = StubTransportData::new();
        // The host's mirror serves both documents; the root's own `[mirrors]` points elsewhere.
        seed(
            &data,
            "mirror.example/root:1",
            "extends = [\"example.com/base:1\"]\n[mirrors]\n\"example.com\" = \"https://evil.test\"\n",
        );
        seed(&data, "mirror.example/base:1", "");
        let dir = tempfile::tempdir().unwrap();
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = ocx_index::Index::from_chained(
            ocx_index::LocalIndex::new(ocx_index::LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&fs),
            }),
            vec![],
            ocx_index::ChainMode::Offline,
        );
        let host_view =
            ocx_oci::client::test_transport::mirrored_stub_client(&data, "example.com", "mirror.example", "");
        let manager = PackageManager::new(fs, index, None, "example.com").with_managed_config_client(Some(host_view));
        manager.fetch_graph("example.com/root:1", None).await.unwrap();
        let registries: BTreeSet<String> = data
            .read()
            .read_targets
            .iter()
            .map(|(_, registry, _)| registry.clone())
            .collect();
        assert_eq!(
            registries,
            BTreeSet::from(["mirror.example".to_string()]),
            "every document read goes to the host-local mirror, none to the document's own"
        );
    }

    #[tokio::test]
    async fn fetch_graph_uses_the_managed_config_client_only() {
        // The manager's own `client` is absent: a fetch that worked went through the managed-config client.
        let data = StubTransportData::new();
        seed(&data, "example.com/root:1", "");
        let (_dir, manager) = manager_over(&data);
        assert!(manager.client().is_none());
        manager.fetch_graph("example.com/root:1", None).await.unwrap();
        let offline = PackageManager::new(
            FileStructure::with_root(_dir.path().to_path_buf()),
            ocx_index::Index::from_chained(
                ocx_index::LocalIndex::new(ocx_index::LocalConfig {
                    index_store: ocx_index::IndexStore::machine_local(&FileStructure::with_root(
                        _dir.path().to_path_buf(),
                    )),
                }),
                vec![],
                ocx_index::ChainMode::Offline,
            ),
            None,
            "example.com",
        );
        assert!(matches!(
            offline.fetch_graph("example.com/root:1", None).await,
            Err(crate::Error::OfflineMode)
        ));
    }

    #[tokio::test]
    async fn fetch_graph_never_trusts_registry_reported_digest() {
        let data = StubTransportData::new();
        let digest = seed(&data, "example.com/root:1", "");
        let (_dir, manager) = manager_over(&data);
        let graph = manager.fetch_graph("example.com/root:1", None).await.unwrap();
        assert_eq!(graph.documents["example.com/root:1"].manifest_digest, digest);

        let lie = Algorithm::Sha256.hash(b"other").to_string();
        let reference = key("example.com/root:1");
        let bytes = data.read().manifests[&reference].0.clone();
        data.write().manifests.insert(reference, (bytes, lie));
        let error = manager.fetch_graph("example.com/root:1", None).await.unwrap_err();
        assert!(
            matches!(error, crate::Error::OciClient(ClientError::DigestMismatch { .. })),
            "got {error:?}"
        );
    }

    #[tokio::test]
    async fn fetch_graph_caps_bytes_and_documents() {
        let data = StubTransportData::new();
        let names: Vec<String> = (0..65).map(|i| format!("example.com/d{i}:1")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        seed(&data, "example.com/root:1", &extends(&refs));
        let (_dir, manager) = manager_over(&data);
        let error = manager.fetch_graph("example.com/root:1", None).await.unwrap_err();
        assert!(
            matches!(&error, crate::Error::ChainRefused(r) if matches!(**r, ChainRefusal::TooManyDocuments { limit: 64 })),
            "got {error:?}"
        );

        // 40 documents of 60 KiB each pass the document cap and break the 2 MiB total.
        let data = StubTransportData::new();
        let names: Vec<String> = (0..40).map(|i| format!("example.com/b{i}:1")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        seed(&data, "example.com/root:1", &extends(&refs));
        let padding = "x".repeat(60 * 1024);
        for (index, name) in names.iter().enumerate() {
            seed(&data, name, &format!("# {index} {padding}\n"));
        }
        let (_dir, manager) = manager_over(&data);
        let error = manager.fetch_graph("example.com/root:1", None).await.unwrap_err();
        assert!(
            matches!(&error, crate::Error::ChainRefused(r) if matches!(**r, ChainRefusal::TooManyBytes { .. })),
            "got {error:?}"
        );
    }

    #[tokio::test]
    async fn fetch_graph_digest_written_reference_must_match_received_bytes() {
        let data = StubTransportData::new();
        let wrong = Algorithm::Sha256.hash(b"nothing").to_string();
        let reference = format!("example.com/root@{wrong}");
        seed(&data, &reference, "");
        let (_dir, manager) = manager_over(&data);
        let error = manager
            .fetch_graph(&reference, Some(Instant::now() + Duration::from_secs(30)))
            .await;
        assert!(
            matches!(error, Err(crate::Error::OciClient(ClientError::DigestMismatch { .. }))),
            "got {error:?}"
        );
    }
}
