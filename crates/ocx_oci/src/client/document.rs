// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::BTreeMap;

use super::{Client, ClientError, ReadAddressing, is_valid_oci_tag, parse_registry_manifest};
use crate::manifest_builder::ManifestBuilder;
use crate::media_type::{DocumentKind, MEDIA_TYPE_OCI_EMPTY_CONFIG, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
use crate::{Digest, OciIdentifier};

/// A document artifact read from a registry.
#[derive(Debug, Clone)]
pub struct FetchedDocument {
    /// Computed from the received bytes, never from a header.
    pub manifest_digest: Digest,
    pub manifest_bytes: Vec<u8>,
    /// The config-blob digest.
    pub document_digest: Digest,
    pub document_bytes: Vec<u8>,
    pub annotations: BTreeMap<String, String>,
}

/// A tag write that failed part-way: `tags_written` is what landed first, in call order.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub struct TagWriteError {
    pub tags_written: Vec<String>,
    #[source]
    pub source: ClientError,
}

/// Size caps are product policy and come from the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentLimits {
    pub max_manifest_bytes: u64,
    pub max_document_bytes: u64,
    pub max_annotations: usize,
}

impl DocumentLimits {
    /// Manifest size cap of a document artifact (ADR § 13.2).
    pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
    /// Annotations a document manifest may carry (ADR § 13.2).
    pub const MAX_ANNOTATIONS: usize = 64;
}

impl Client {
    /// Reads a document artifact; `None` when the tag or digest is absent.
    ///
    /// Digests come from the received bytes, never a header. A document is a read-only input here: nothing is
    /// written, so `addressing` decides only which host serves it.
    ///
    /// # Errors
    ///
    /// Every row of ADR § 9.2: a shape mismatch, [`ClientError::DocumentTooLarge`] over any cap, or
    /// [`ClientError::DigestMismatch`] when the config blob does not hash to its descriptor.
    pub async fn fetch_document(
        &self,
        id: &OciIdentifier,
        kind: DocumentKind,
        addressing: ReadAddressing,
        limits: &DocumentLimits,
    ) -> Result<Option<FetchedDocument>, ClientError> {
        self.fetch_document_stored(id, kind, addressing, limits, &|_| None)
            .await
    }

    /// [`Self::fetch_document`] that reads the config blob from `stored` when it has the bytes (ADR § 7.9: a blob
    /// is fetched only when missing). The manifest is always requested, since it is the tag resolution; stored
    /// bytes that do not hash to the descriptor are ignored and the blob is fetched.
    ///
    /// # Errors
    ///
    /// As [`Self::fetch_document`].
    pub async fn fetch_document_stored(
        &self,
        id: &OciIdentifier,
        kind: DocumentKind,
        addressing: ReadAddressing,
        limits: &DocumentLimits,
        stored: &(dyn Fn(&Digest) -> Option<Vec<u8>> + Sync),
    ) -> Result<Option<FetchedDocument>, ClientError> {
        // The cap runs inside the read, before the body is parsed, and reports `DocumentTooLarge`.
        let Some((manifest_bytes, manifest_digest, manifest)) = self
            .fetch_manifest_raw_bytes_with(
                id,
                usize::try_from(limits.max_manifest_bytes).unwrap_or(usize::MAX),
                addressing,
                |actual, maximum| ClientError::DocumentTooLarge {
                    part: "manifest",
                    subject: id.to_string(),
                    actual: actual as u64,
                    maximum: maximum as u64,
                },
            )
            .await?
        else {
            return Ok(None);
        };
        let image = match manifest {
            crate::Manifest::Image(image) => image,
            crate::Manifest::ImageIndex(_) => return Err(ClientError::UnexpectedManifestType),
        };

        match &image.artifact_type {
            Some(actual) if actual == kind.artifact_type() => {}
            Some(actual) => {
                return Err(ClientError::UnexpectedArtifactType {
                    expected: kind.artifact_type().to_string(),
                    actual: Some(actual.clone()),
                });
            }
            None if image.config.media_type == kind.document_media_type() => {}
            None => {
                return Err(ClientError::UnexpectedArtifactType {
                    expected: kind.artifact_type().to_string(),
                    actual: None,
                });
            }
        }

        match image.layers.as_slice() {
            [] => {}
            [layer] => {
                if layer.media_type != MEDIA_TYPE_OCI_EMPTY_CONFIG {
                    return Err(ClientError::UnexpectedLayerMediaType {
                        expected: MEDIA_TYPE_OCI_EMPTY_CONFIG.to_string(),
                        actual: layer.media_type.clone(),
                    });
                }
                // The empty descriptor is `{}`; its blob is never fetched.
                if layer.size != 2 {
                    return Err(ClientError::InvalidManifest(format!(
                        "empty-descriptor layer has size {}, expected 2",
                        layer.size
                    )));
                }
            }
            layers => return Err(ClientError::WrongLayerCount { count: layers.len() }),
        }

        let annotations = image.annotations.clone().unwrap_or_default();
        if annotations.len() > limits.max_annotations {
            return Err(ClientError::DocumentTooLarge {
                part: "annotations",
                subject: id.to_string(),
                actual: annotations.len() as u64,
                maximum: limits.max_annotations as u64,
            });
        }

        // Refused before the blob fetch (CWE-400); a negative size is malformed.
        let declared = image.config.size;
        match u64::try_from(declared) {
            Ok(size) if size <= limits.max_document_bytes => {}
            Ok(size) => {
                return Err(ClientError::DocumentTooLarge {
                    part: "document",
                    subject: id.to_string(),
                    actual: size,
                    maximum: limits.max_document_bytes,
                });
            }
            Err(_) => {
                return Err(ClientError::InvalidManifest(format!(
                    "config descriptor size '{declared}' is not a valid byte count"
                )));
            }
        }
        let document_digest = Digest::try_from(image.config.digest.as_str()).map_err(|_| {
            ClientError::InvalidManifest(format!("config digest '{}' is malformed", image.config.digest))
        })?;
        let kept = stored(&document_digest).filter(|bytes| {
            bytes.len() as u64 <= limits.max_document_bytes
                && document_digest.algorithm().hash(bytes) == document_digest
        });
        let document_bytes = match kept {
            Some(bytes) => bytes,
            None => {
                self.fetch_document_blob(id, addressing, &document_digest, limits.max_document_bytes)
                    .await?
            }
        };

        Ok(Some(FetchedDocument {
            manifest_digest,
            manifest_bytes,
            document_digest,
            document_bytes,
            annotations,
        }))
    }

    /// Reads the config blob from the host `addressing` names, capped on the stream and hashed on arrival.
    async fn fetch_document_blob(
        &self,
        id: &OciIdentifier,
        addressing: ReadAddressing,
        digest: &Digest,
        max_bytes: u64,
    ) -> Result<Vec<u8>, ClientError> {
        use tokio::io::AsyncReadExt as _;
        let image = self.read_reference(id, addressing);
        self.transport()
            .ensure_auth(&image, crate::RegistryOperation::Pull)
            .await
            .map_err(|e| self.via_mirror(id, &image, e))?;
        let stream = self
            .transport()
            .pull_blob_streaming(&image, digest)
            .await
            .map_err(|e| self.via_mirror(id, &image, e))?;
        let mut bytes = Vec::new();
        stream
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .await
            .map_err(|source| {
                // The transport verifies while streaming; a rewritten body surfaces here as an io error.
                super::native_transport::check_fork_io_error(&source).map_or_else(
                    || ClientError::Io {
                        path: std::path::PathBuf::from("<document config blob>"),
                        source,
                    },
                    |mismatch| self.via_mirror(id, &image, mismatch),
                )
            })?;
        if bytes.len() as u64 > max_bytes {
            // The stream was cut at the cap, so the true size is unknown: report the first byte over.
            return Err(ClientError::DocumentTooLarge {
                part: "document",
                subject: id.to_string(),
                actual: max_bytes.saturating_add(1),
                maximum: max_bytes,
            });
        }
        let recomputed = digest.algorithm().hash(&bytes);
        if &recomputed != digest {
            return Err(self.via_mirror(
                id,
                &image,
                ClientError::DigestMismatch {
                    expected: digest.to_string(),
                    actual: recomputed.to_string(),
                },
            ));
        }
        Ok(bytes)
    }

    /// Pushes a zero-layer document manifest by digest, without a tag.
    ///
    /// `annotations` are written as given; whether the primary tag earns a version annotation is the publisher's
    /// call, which this crate cannot make (it knows no version grammar). Returns the manifest digest.
    pub async fn push_document(
        &self,
        id: &OciIdentifier,
        kind: DocumentKind,
        document: &[u8],
        annotations: &BTreeMap<String, String>,
    ) -> Result<Digest, ClientError> {
        let mut builder = ManifestBuilder::new()
            .artifact_type(kind.artifact_type())
            .config_bytes(kind.document_media_type(), document.to_vec());
        if !annotations.is_empty() {
            builder = builder.annotations(annotations.clone());
        }
        let artifacts = builder.build()?;

        self.ensure_auth(id, crate::RegistryOperation::Push).await?;
        self.push_blob(id, artifacts.config_bytes, &artifacts.config_digest)
            .await?;
        // By digest, so the write names no tag: a tag reference on `id` would create one.
        let by_digest = OciIdentifier::from_parts(id.repository(), id.registry())
            .clone_with_digest(artifacts.manifest_digest.clone());
        // The transport returns the manifest's location URL, not a digest; a push by digest is
        // refused by the registry unless the bytes hash to it, so the computed digest stands.
        self.push_manifest_raw(&by_digest, artifacts.manifest_bytes, MEDIA_TYPE_OCI_IMAGE_MANIFEST)
            .await?;
        Ok(artifacts.manifest_digest)
    }

    /// Writes the same manifest bytes under each tag, in order and never through an index.
    ///
    /// Stops at the first failure; [`TagWriteError::tags_written`] lists what landed before it, so a re-run
    /// (idempotent) and the report can say where the write stopped.
    pub async fn tag_manifest(
        &self,
        id: &OciIdentifier,
        manifest_bytes: &[u8],
        tags: &[String],
    ) -> Result<(), TagWriteError> {
        let fail = |source| TagWriteError {
            tags_written: Vec::new(),
            source,
        };
        // Validate everything before the first write, so a bad tag never leaves a half-written set.
        if let Some(bad) = tags.iter().find(|tag| !is_valid_oci_tag(tag)) {
            return Err(fail(ClientError::InvalidTag(bad.clone())));
        }
        if matches!(
            parse_registry_manifest(manifest_bytes),
            Ok(crate::Manifest::ImageIndex(_))
        ) {
            return Err(fail(ClientError::UnexpectedManifestType));
        }
        self.ensure_auth(id, crate::RegistryOperation::Push)
            .await
            .map_err(fail)?;

        let mut tags_written = Vec::with_capacity(tags.len());
        for tag in tags {
            let tagged = OciIdentifier::from_parts(id.repository(), id.registry()).clone_with_tag(tag.as_str());
            match self
                .push_manifest_raw(&tagged, manifest_bytes.to_vec(), MEDIA_TYPE_OCI_IMAGE_MANIFEST)
                .await
            {
                Ok(_) => tags_written.push(tag.clone()),
                // A registry that refuses tag overwrites answers a re-push of identical content with a
                // conflict too; the tag already holding these bytes is the write having happened.
                Err(source) if source.is_tag_conflict() && self.tag_holds(&tagged, manifest_bytes).await => {
                    tags_written.push(tag.clone());
                }
                Err(source) => return Err(TagWriteError { tags_written, source }),
            }
        }
        Ok(())
    }

    /// Whether `tagged` currently resolves to the digest of `manifest_bytes`; any probe failure is `false`.
    async fn tag_holds(&self, tagged: &OciIdentifier, manifest_bytes: &[u8]) -> bool {
        matches!(
            self.probe_manifest_canonical(tagged).await,
            Ok(crate::client::ManifestPresence::Present(digest)) if digest == crate::Algorithm::Sha256.hash(manifest_bytes)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::test_transport::{StubTransport, StubTransportData};
    use crate::media_type::{
        MEDIA_TYPE_OCI_EMPTY_CONFIG, MEDIA_TYPE_OCI_IMAGE_INDEX, MEDIA_TYPE_OCI_IMAGE_MANIFEST, MEDIA_TYPE_PACKAGE_V1,
    };
    use crate::{Algorithm, ImageManifest, Manifest};

    const LIMITS: DocumentLimits = DocumentLimits {
        max_manifest_bytes: 64 * 1024,
        max_document_bytes: 64 * 1024,
        max_annotations: 64,
    };
    const DOC: &[u8] = b"name = \"base\"\n";

    fn stub(data: &StubTransportData) -> Client {
        Client::with_transport(Box::new(StubTransport::new(data.clone())))
    }

    fn id(tag: &str) -> OciIdentifier {
        OciIdentifier::from_parts("test/doc", "example.com").clone_with_tag(tag)
    }

    fn descriptor(media_type: &str, bytes: &[u8]) -> crate::Descriptor {
        crate::Descriptor {
            media_type: media_type.to_string(),
            digest: Algorithm::Sha256.hash(bytes).to_string(),
            size: bytes.len() as i64,
            urls: None,
            artifact_type: None,
            annotations: None,
        }
    }

    /// A config document manifest over `DOC`, with every field a test may need to bend.
    fn config_manifest() -> ImageManifest {
        ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(DocumentKind::Config.artifact_type().to_string()),
            config: descriptor(DocumentKind::Config.document_media_type(), DOC),
            layers: vec![],
            ..Default::default()
        }
    }

    /// Seeds `manifest` under `tag` and `DOC` as its config blob; returns the manifest bytes' digest.
    fn seed(data: &StubTransportData, tag: &str, manifest: &Manifest) -> String {
        let bytes = serde_json::to_vec(manifest).unwrap();
        let digest = Algorithm::Sha256.hash(&bytes).to_string();
        let mut inner = data.write();
        inner.manifests.insert(id(tag).to_string(), (bytes, digest.clone()));
        inner
            .blobs
            .insert(Algorithm::Sha256.hash(DOC).to_string(), DOC.to_vec());
        digest
    }

    async fn fetch(data: &StubTransportData, limits: &DocumentLimits) -> Result<Option<FetchedDocument>, ClientError> {
        stub(data)
            .fetch_document(&id("1"), DocumentKind::Config, ReadAddressing::Canonical, limits)
            .await
    }

    fn empty_layer(size: i64) -> crate::Descriptor {
        let mut layer = descriptor(MEDIA_TYPE_OCI_EMPTY_CONFIG, b"{}");
        layer.size = size;
        layer
    }

    #[tokio::test]
    async fn fetch_document_result_matrix() {
        // (name, manifest, check)
        type Check = fn(&Result<Option<FetchedDocument>, ClientError>) -> bool;
        let mut rows: Vec<(&str, Manifest, Check)> = Vec::new();

        rows.push((
            "zero layers",
            Manifest::Image(config_manifest()),
            |r| matches!(r, Ok(Some(d)) if d.document_bytes == DOC),
        ));

        let mut one_empty = config_manifest();
        one_empty.layers = vec![empty_layer(2)];
        rows.push(("one empty-descriptor layer", Manifest::Image(one_empty), |r| {
            matches!(r, Ok(Some(_)))
        }));

        let mut empty_wrong_size = config_manifest();
        empty_wrong_size.layers = vec![empty_layer(3)];
        rows.push((
            "empty-descriptor layer of size 3",
            Manifest::Image(empty_wrong_size),
            |r| matches!(r, Err(ClientError::InvalidManifest(_))),
        ));

        let mut no_artifact_type = config_manifest();
        no_artifact_type.artifact_type = None;
        rows.push((
            "artifactType absent, config type matches",
            Manifest::Image(no_artifact_type),
            |r| matches!(r, Ok(Some(_))),
        ));

        let mut absent_and_wrong_config = config_manifest();
        absent_and_wrong_config.artifact_type = None;
        absent_and_wrong_config.config = descriptor(MEDIA_TYPE_OCI_EMPTY_CONFIG, DOC);
        rows.push((
            "artifactType absent, config type wrong",
            Manifest::Image(absent_and_wrong_config),
            |r| matches!(r, Err(ClientError::UnexpectedArtifactType { actual: None, .. })),
        ));

        rows.push((
            "image index",
            Manifest::ImageIndex(crate::ImageIndex {
                schema_version: 2,
                media_type: Some(MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
                artifact_type: None,
                manifests: vec![],
                annotations: None,
            }),
            |r| matches!(r, Err(ClientError::UnexpectedManifestType)),
        ));

        let mut other_type = config_manifest();
        other_type.artifact_type = Some(MEDIA_TYPE_PACKAGE_V1.to_string());
        rows.push(("other artifactType", Manifest::Image(other_type), |r| {
            matches!(r, Err(ClientError::UnexpectedArtifactType { actual: Some(_), .. }))
        }));

        let mut other_layer = config_manifest();
        other_layer.layers = vec![descriptor("application/vnd.example.layer", b"x")];
        rows.push(("one layer of another media type", Manifest::Image(other_layer), |r| {
            matches!(r, Err(ClientError::UnexpectedLayerMediaType { .. }))
        }));

        let mut two_layers = config_manifest();
        two_layers.layers = vec![empty_layer(2), empty_layer(2)];
        rows.push(("two layers", Manifest::Image(two_layers), |r| {
            matches!(r, Err(ClientError::WrongLayerCount { count: 2 }))
        }));

        for (name, manifest, check) in rows {
            let data = StubTransportData::new();
            seed(&data, "1", &manifest);
            let result = fetch(&data, &LIMITS).await;
            assert!(check(&result), "row '{name}' got: {result:?}");
        }

        let absent = StubTransportData::new();
        assert!(matches!(fetch(&absent, &LIMITS).await, Ok(None)), "absent tag is None");
    }

    #[tokio::test]
    async fn fetch_document_digest_from_received_bytes_not_header() {
        let data = StubTransportData::new();
        let digest = seed(&data, "1", &Manifest::Image(config_manifest()));
        let fetched = fetch(&data, &LIMITS).await.unwrap().unwrap();
        assert_eq!(fetched.manifest_digest.to_string(), digest);
        assert_eq!(fetched.manifest_digest, Algorithm::Sha256.hash(&fetched.manifest_bytes));
        assert_eq!(fetched.document_digest, Algorithm::Sha256.hash(DOC));

        // A header naming other bytes must never be believed.
        let lying = StubTransportData::new();
        seed(&lying, "1", &Manifest::Image(config_manifest()));
        let lie = Algorithm::Sha256.hash(b"other").to_string();
        let key = id("1").to_string();
        let bytes = lying.read().manifests[&key].0.clone();
        lying.write().manifests.insert(key, (bytes, lie));
        assert!(matches!(
            fetch(&lying, &LIMITS).await,
            Err(ClientError::DigestMismatch { .. })
        ));
    }

    #[tokio::test]
    async fn fetch_document_config_blob_digest_mismatch_refused() {
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(config_manifest()));
        let digest = Algorithm::Sha256.hash(DOC).to_string();
        data.write().blobs.insert(digest, b"name = \"evil\"\n".to_vec());
        assert!(matches!(
            fetch(&data, &LIMITS).await,
            Err(ClientError::DigestMismatch { .. })
        ));
    }

    #[tokio::test]
    async fn fetch_document_declared_config_size_over_cap_refused_before_fetch() {
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(config_manifest()));
        let limits = DocumentLimits {
            max_document_bytes: DOC.len() as u64 - 1,
            ..LIMITS
        };
        let result = fetch(&data, &limits).await;
        assert!(
            matches!(result, Err(ClientError::DocumentTooLarge { part: "document", .. })),
            "got: {result:?}"
        );
        assert!(
            !data.read().calls.iter().any(|c| c.starts_with("pull_blob")),
            "the blob must not be fetched: {:?}",
            data.read().calls
        );
    }

    #[tokio::test]
    async fn fetch_document_streamed_config_over_cap_refused() {
        // The manifest declares a small config; the registry streams more.
        let big = vec![b'a'; 200];
        let mut manifest = config_manifest();
        manifest.config = descriptor(DocumentKind::Config.document_media_type(), &big);
        manifest.config.size = 10;
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(manifest.clone()));
        data.write().blobs.insert(manifest.config.digest.clone(), big);
        let limits = DocumentLimits {
            max_document_bytes: 100,
            ..LIMITS
        };
        let result = fetch(&data, &limits).await;
        assert!(
            matches!(result, Err(ClientError::DocumentTooLarge { part: "document", .. })),
            "got: {result:?}"
        );
    }

    #[tokio::test]
    async fn fetch_document_manifest_over_cap_refused() {
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(config_manifest()));
        let limits = DocumentLimits {
            max_manifest_bytes: 16,
            ..LIMITS
        };
        let result = fetch(&data, &limits).await;
        assert!(
            matches!(result, Err(ClientError::DocumentTooLarge { part: "manifest", .. })),
            "got: {result:?}"
        );
    }

    #[tokio::test]
    async fn fetch_document_manifest_cap_is_handed_to_the_transport_read() {
        // The ceiling must reach the transport, which counts the stream: a post-read check lets a hostile
        // registry buffer an unbounded body first.
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(config_manifest()));
        let limits = DocumentLimits {
            max_manifest_bytes: 16,
            ..LIMITS
        };
        let _ = fetch(&data, &limits).await;
        assert_eq!(data.read().manifest_caps, vec![16]);
    }

    #[tokio::test]
    async fn fetch_document_oversize_unparseable_manifest_reports_the_cap_not_a_parse_error() {
        let data = StubTransportData::new();
        let body = vec![b'x'; 100];
        let digest = Algorithm::Sha256.hash(&body).to_string();
        data.write().manifests.insert(id("1").to_string(), (body, digest));
        let limits = DocumentLimits {
            max_manifest_bytes: 16,
            ..LIMITS
        };
        let result = fetch(&data, &limits).await;
        assert!(
            matches!(
                result,
                Err(ClientError::DocumentTooLarge {
                    part: "manifest",
                    actual: 100,
                    maximum: 16,
                    ..
                })
            ),
            "got: {result:?}"
        );
        let message = result.unwrap_err().to_string();
        assert!(message.contains("at least 100"), "the size is a lower bound: {message}");
        assert!(
            message.contains(&id("1").to_string()),
            "the reference is named: {message}"
        );
    }

    #[tokio::test]
    async fn fetch_document_more_than_64_annotations_refused() {
        let annotations = |n: usize| (0..n).map(|i| (format!("k{i}"), "v".to_string())).collect();
        let mut manifest = config_manifest();
        manifest.annotations = Some(annotations(65));
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(manifest));
        let result = fetch(&data, &LIMITS).await;
        assert!(
            matches!(
                result,
                Err(ClientError::DocumentTooLarge {
                    part: "annotations",
                    ..
                })
            ),
            "got: {result:?}"
        );

        let mut at_cap = config_manifest();
        at_cap.annotations = Some(annotations(64));
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(at_cap));
        assert_eq!(fetch(&data, &LIMITS).await.unwrap().unwrap().annotations.len(), 64);
    }

    #[tokio::test]
    async fn fetch_document_empty_descriptor_layer_blob_never_fetched() {
        let mut manifest = config_manifest();
        manifest.layers = vec![empty_layer(2)];
        let layer_digest = manifest.layers[0].digest.clone();
        let data = StubTransportData::new();
        seed(&data, "1", &Manifest::Image(manifest));
        fetch(&data, &LIMITS).await.unwrap().unwrap();
        assert!(
            !data.read().calls.iter().any(|c| c.contains(&layer_digest)),
            "the empty layer must not be fetched: {:?}",
            data.read().calls
        );
    }

    #[tokio::test]
    async fn push_document_writes_layers_key_as_empty_array() {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let digest = stub(&data)
            .push_document(&id("1"), DocumentKind::Config, DOC, &BTreeMap::new())
            .await
            .unwrap();
        let inner = data.read();
        let (bytes, stored) = inner
            .manifests
            .iter()
            .find(|(key, _)| key.contains('@'))
            .map(|(_, v)| v.clone())
            .expect("manifest pushed by digest");
        assert_eq!(stored, digest.to_string());
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["layers"], serde_json::json!([]));
        assert_eq!(json["artifactType"], DocumentKind::Config.artifact_type());
        assert_eq!(json["config"]["mediaType"], DocumentKind::Config.document_media_type());
        assert!(json.get("annotations").is_none(), "no annotations when none given");
        assert_eq!(inner.tag_manifest_writes, 0, "push_document writes no tag");
        assert_eq!(inner.digest_manifest_writes, 1);
        assert!(inner.blobs.contains_key(&Algorithm::Sha256.hash(DOC).to_string()));
    }

    #[tokio::test]
    async fn push_document_sets_version_annotation_only_for_version_tag() {
        // The caller decides whether the primary tag is a version; the writer records exactly what it is given.
        let version_key = "org.opencontainers.image.version";
        for (given, expected) in [
            (
                BTreeMap::from([(version_key.to_string(), "1.2.3".to_string())]),
                Some("1.2.3"),
            ),
            (BTreeMap::new(), None),
        ] {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            stub(&data)
                .push_document(&id("latest"), DocumentKind::Patch, DOC, &given)
                .await
                .unwrap();
            let bytes = data
                .read()
                .manifests
                .iter()
                .find(|(key, _)| key.contains('@'))
                .unwrap()
                .1
                .0
                .clone();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["annotations"][version_key].as_str(), expected);
        }
    }

    #[tokio::test]
    async fn pushed_document_reads_back_through_fetch_document() {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let client = stub(&data);
        let digest = client
            .push_document(&id("1"), DocumentKind::Patch, DOC, &BTreeMap::new())
            .await
            .unwrap();
        let by_digest = OciIdentifier::from_parts("test/doc", "example.com").clone_with_digest(digest.clone());
        let fetched = client
            .fetch_document(&by_digest, DocumentKind::Patch, ReadAddressing::Canonical, &LIMITS)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched.manifest_digest, digest);
        assert_eq!(fetched.document_bytes, DOC);
    }

    fn document_bytes() -> Vec<u8> {
        serde_json::to_vec(&Manifest::Image(config_manifest())).unwrap()
    }

    #[tokio::test]
    async fn tag_manifest_never_creates_index() {
        let bytes = document_bytes();
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        // A pre-existing index at the tag must be replaced, never merged into.
        let prior = Algorithm::Sha256.hash(b"prior").to_string();
        data.write()
            .manifests
            .insert(id("1").to_string(), (b"{\"manifests\":[]}".to_vec(), prior));
        stub(&data)
            .tag_manifest(&id("1"), &bytes, &["1".into(), "1.2".into()])
            .await
            .unwrap();
        let inner = data.read();
        assert_eq!(inner.manifests[&id("1").to_string()].0, bytes);
        assert_eq!(inner.manifests[&id("1.2").to_string()].0, bytes);
        assert_eq!(inner.tag_manifest_writes, 2);
        assert!(!inner.calls.iter().any(|c| c.contains("index")), "{:?}", inner.calls);
    }

    #[tokio::test]
    async fn tag_manifest_refuses_an_index_body() {
        let index = serde_json::to_vec(&Manifest::ImageIndex(crate::ImageIndex {
            schema_version: 2,
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_INDEX.to_string()),
            artifact_type: None,
            manifests: vec![],
            annotations: None,
        }))
        .unwrap();
        let data = StubTransportData::new();
        let error = stub(&data)
            .tag_manifest(&id("1"), &index, &["1".into()])
            .await
            .unwrap_err();
        assert!(matches!(error.source, ClientError::UnexpectedManifestType), "{error:?}");
        assert!(error.tags_written.is_empty());
    }

    #[tokio::test]
    async fn tag_writer_reports_tags_written_when_a_rolling_tag_fails() {
        let bytes = document_bytes();
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        data.write().push_results = vec![
            Ok("sha256:x".into()),
            Err(ClientError::Authentication(Box::new(std::io::Error::other(
                "immutable tag",
            )))),
        ];
        let error = stub(&data)
            .tag_manifest(&id("1.2.3"), &bytes, &["1.2.3".into(), "1.2".into(), "1".into()])
            .await
            .unwrap_err();
        assert_eq!(error.tags_written, vec!["1.2.3".to_string()]);
        assert!(matches!(error.source, ClientError::Authentication(_)));
        assert!(
            !data.read().manifests.contains_key(&id("1").to_string()),
            "stops at the first failure"
        );
    }

    #[tokio::test]
    async fn tag_manifest_refuses_an_invalid_tag_before_writing() {
        let data = StubTransportData::new();
        let error = stub(&data)
            .tag_manifest(&id("1"), &document_bytes(), &["1".into(), "bad tag".into()])
            .await
            .unwrap_err();
        assert!(matches!(error.source, ClientError::InvalidTag(_)));
        assert!(error.tags_written.is_empty());
        assert!(!data.read().calls.iter().any(|c| c == "push_manifest_raw"));
    }

    #[test]
    fn document_caps_match_the_adr() {
        assert_eq!(DocumentLimits::MAX_MANIFEST_BYTES, 64 * 1024);
        assert_eq!(DocumentLimits::MAX_ANNOTATIONS, 64);
    }
}
