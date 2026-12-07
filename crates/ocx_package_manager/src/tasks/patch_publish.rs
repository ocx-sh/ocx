// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `ocx patch publish`: push a `__ocx.patch` descriptor to the patch registry
//! (`adr_infrastructure_patches.md § Patch maintainer workflow`).

use crate::patch::PatchDescriptor;
use ocx_oci::{
    self, Algorithm, ManifestBuilder, PackageRef, client::error::ClientError, media_type::MEDIA_TYPE_OCI_EMPTY_CONFIG,
    media_type::MEDIA_TYPE_OCI_IMAGE_MANIFEST, tag::InternalTag,
};

use super::super::{PackageManager, error::PackageErrorKind};

// ── The `__ocx.patch` wire shape ──────────────────────────────────────────────

/// Pushes a `__ocx.patch` artifact (empty config, one descriptor-JSON layer) and returns its manifest digest.
///
/// # Errors
///
/// - [`ClientError::InvalidManifest`] — not a valid patch descriptor, or manifest assembly failed.
/// - [`ClientError::Authentication`] / [`ClientError::Registry`] — auth or a push failed.
async fn push_patch_descriptor(
    client: &ocx_oci::Client,
    patch_repo_id: &PackageRef,
    descriptor_bytes: &[u8],
) -> crate::Result<ocx_oci::Digest> {
    // Before any network call, so a malformed descriptor is never published.
    PatchDescriptor::from_json_bytes(descriptor_bytes)
        .map_err(|e| ClientError::InvalidManifest(format!("invalid patch descriptor: {e}")))?;

    // Passthrough: a descriptor is not a package, so no index routes it.
    let patch_identifier = ocx_oci::OciIdentifier::passthrough(patch_repo_id).clone_with_tag(InternalTag::PATCH_TAG);
    client
        .ensure_auth(&patch_identifier, ocx_oci::RegistryOperation::Push)
        .await?;

    let config_data = b"{}".to_vec();
    let config_digest = Algorithm::Sha256.hash(&config_data);
    client.push_blob(&patch_identifier, config_data, &config_digest).await?;

    let layer_len = descriptor_bytes.len();
    let layer_digest = Algorithm::Sha256.hash(descriptor_bytes);
    client
        .push_blob(&patch_identifier, descriptor_bytes.to_vec(), &layer_digest)
        .await?;

    let layer_size = i64::try_from(layer_len)
        .map_err(|_| ClientError::InvalidManifest(format!("descriptor blob size {layer_len} exceeds i64::MAX")))?;
    let layers = vec![ocx_oci::Descriptor {
        media_type: ocx_oci::media_type::PATCH_DESCRIPTOR_LAYER_MEDIA_TYPE.to_string(),
        digest: layer_digest.to_string(),
        size: layer_size,
        urls: None,
        artifact_type: None,
        annotations: Some(
            [(
                ocx_oci::annotations::TITLE.to_string(),
                InternalTag::PATCH_TAG.to_string(),
            )]
            .into(),
        ),
    }];

    let parts = ManifestBuilder::new()
        .artifact_type(ocx_oci::media_type::PATCH_MANIFEST_ARTIFACT_TYPE)
        .config_bytes(MEDIA_TYPE_OCI_EMPTY_CONFIG, b"{}".to_vec())
        .layers(layers)
        .build()?;
    debug_assert_eq!(parts.config_digest.to_string(), config_digest.to_string());
    let manifest_digest = parts.manifest_digest.clone();

    // By tag, not digest, or the tag is never created.
    client
        .push_manifest_raw(&patch_identifier, parts.manifest_bytes, MEDIA_TYPE_OCI_IMAGE_MANIFEST)
        .await?;

    log::debug!(
        "Pushed patch descriptor for {} (manifest: {})",
        patch_repo_id,
        manifest_digest
    );
    Ok(manifest_digest)
}

// ── Public report type ────────────────────────────────────────────────────────

/// Summary of a completed [`PackageManager::publish_patch_descriptor`] run.
#[derive(Debug, Clone)]
pub struct PatchPublishReport {
    /// `registry/repository:__ocx.patch`.
    pub patch_reference: String,
    pub manifest_digest: ocx_oci::Digest,
    pub rule_count: usize,
}

// ── PackageManager::publish_patch_descriptor ──────────────────────────────────

impl PackageManager {
    /// Publishes a validated patch descriptor to `patch_repo_id`, which must not carry the `__ocx.patch` tag.
    ///
    /// # Errors
    ///
    /// - `PackageErrorKind::PatchDiscovery` — not a valid patch descriptor.
    /// - `PackageErrorKind::Internal` — offline mode, or a registry push error.
    pub async fn publish_patch_descriptor(
        &self,
        patch_repo_id: &PackageRef,
        descriptor_bytes: &[u8],
    ) -> Result<PatchPublishReport, PackageErrorKind> {
        let descriptor =
            PatchDescriptor::from_json_bytes(descriptor_bytes).map_err(PackageErrorKind::PatchDiscovery)?;
        let rule_count = descriptor.rules.len();

        let client = self.require_client().map_err(PackageErrorKind::Internal)?;

        let manifest_digest = push_patch_descriptor(client, patch_repo_id, descriptor_bytes)
            .await
            .map_err(PackageErrorKind::Internal)?;

        let patch_reference = patch_repo_id
            .clone_with_tag(ocx_oci::tag::InternalTag::PATCH_TAG)
            .to_string();

        Ok(PatchPublishReport {
            patch_reference,
            manifest_digest,
            rule_count,
        })
    }
}

/// What `ocx patch push` publishes.
pub struct RuleSetPushRequest<'a> {
    /// The repository and primary tag (`-i`); a tag starting `__ocx.` is refused.
    pub identifier: PackageRef,
    /// The authored rule document.
    pub authored: Vec<u8>,
    /// The directory scripts are read from (a plain file name beside the document).
    pub base_dir: std::path::PathBuf,
    /// Write the rolling tags of the primary version.
    pub cascade: bool,
    /// Sign the pushed manifest before any tag is written.
    pub sign: Option<&'a crate::SignOptions>,
}

/// The result of a rule-set push.
pub struct RuleSetPushReport {
    /// The reference the rule set is reachable under.
    pub reference: String,
    /// The pushed manifest's digest.
    pub manifest_digest: ocx_oci::Digest,
    /// Lints of § 7.3.2.
    pub lints: Vec<crate::patch::rule_set::Lint>,
    /// Companions that did not resolve (a warning, not a refusal).
    pub unresolvable_companions: Vec<String>,
    /// Tags written, primary first.
    pub tags_written: Vec<String>,
    /// Set when the push signed its manifest.
    pub signature: Option<crate::SignReport>,
}

/// Why a rule-set push was refused.
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum RuleSetPushError {
    /// The rule document, or one of its scripts, is invalid.
    #[error(transparent)]
    #[exit(delegate = 0)]
    RuleSet(#[from] crate::patch::rule_set::RuleSetError),
    /// The publish was refused or failed (reserved tag, tag of another kind, tag write).
    #[error(transparent)]
    #[exit(delegate = 0)]
    Publish(#[from] ocx_package::publisher::document::DocumentPublishError),
    /// The document is uploaded by digest; signing it failed, so no tag was written.
    #[error("rule set uploaded but signing it failed; no tag was written")]
    #[exit(delegate = 0)]
    SignFailed(#[source] Box<crate::Error>),
    /// Offline, or a registry call outside the publish failed.
    #[error(transparent)]
    #[exit(delegate = 0)]
    Client(#[from] crate::Error),
}

/// Compiles every inline script of a published rule document; the error never carries source bytes.
fn compile_scripts(published: &[u8]) -> Result<(), crate::patch::rule_set::RuleSetError> {
    use crate::patch::rule_set::RuleSetError;
    let text = std::str::from_utf8(published).map_err(|e| RuleSetError::Invalid { detail: e.to_string() })?;
    let table: toml::Table = text.parse().map_err(|e: toml::de::Error| RuleSetError::Invalid {
        detail: e.message().to_owned(),
    })?;
    let mut count = 0usize;
    for rule in table.get("rule").and_then(toml::Value::as_array).into_iter().flatten() {
        let name = rule.get("name").and_then(toml::Value::as_str).unwrap_or("?");
        for list in ["when", "unless"] {
            for (index, matcher) in rule
                .get(list)
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let Some(source) = matcher.get("script_source").and_then(toml::Value::as_str) else {
                    continue;
                };
                count += 1;
                ocx_script::matcher::check_script_matcher_count(count)
                    .map_err(|e| RuleSetError::Invalid { detail: e.to_string() })?;
                // The author's file name leads the diagnostic (ADR 7.10: a compile error names the file and line).
                let file = matcher.get("script").and_then(toml::Value::as_str).unwrap_or("script");
                ocx_script::matcher::MatcherScript::compile(&format!("{file} (rule '{name}' {list}[{index}])"), source)
                    .map_err(|e| RuleSetError::Invalid { detail: e.to_string() })?;
            }
        }
    }
    Ok(())
}

impl PackageManager {
    /// § 7.10.2: validate, lint, set `api`, inline and compile scripts, check companions, kind guard, then push
    /// the document, sign it when asked and only then write its tags (ADR § 8.3), so a sign failure leaves none.
    ///
    /// # Errors
    ///
    /// [`RuleSetPushError`]; every refusal happens before the first upload.
    pub async fn push_rule_set(&self, request: &RuleSetPushRequest<'_>) -> Result<RuleSetPushReport, RuleSetPushError> {
        use ocx_oci::client::{DocumentLimits, ReadAddressing, error::ClientError};
        use ocx_package::publisher::document::{
            DocumentPublishError, TagBlockers, plan_document_tags, push_document_untagged, tag_document,
        };

        let (published, lints) = crate::patch::rule_set::publish(&request.authored, &request.base_dir)?;
        crate::patch::rule_set::check_total_bytes([published.len()])?;
        compile_scripts(&published)?;

        let tag = request.identifier.tag_or_latest().to_owned();
        if tag.starts_with("__ocx.") {
            return Err(DocumentPublishError::TagInvalid { tag }.into());
        }
        let client = self.require_client()?;
        let id = ocx_oci::OciIdentifier::passthrough(&request.identifier);

        // A warning, never a refusal: a companion may be published after the rule set that names it.
        let parsed = crate::patch::rule_set::read_published(&published, crate::patch::rule_set::SUPPORTED_API)?;
        let mut unresolvable_companions = Vec::new();
        for companion in crate::patch::rule_set::named_companions(&parsed) {
            // A companion is an ordinary package: dial where the index routes it, read as a pull on this host does.
            let present = match self.index().route_for_dial(&companion).await {
                Ok(routed) => matches!(
                    client
                        .probe_manifest_digest_addressed(&routed, ReadAddressing::Mirrored)
                        .await,
                    Ok(Some(_))
                ),
                Err(_) => false,
            };
            if !present {
                unresolvable_companions.push(companion.to_string());
            }
        }

        // Kind guard: a tag that already holds another artifact kind is never overwritten.
        let limits = DocumentLimits {
            max_manifest_bytes: DocumentLimits::MAX_MANIFEST_BYTES,
            max_document_bytes: crate::patch::rule_set::MAX_DOCUMENT_BYTES as u64,
            max_annotations: DocumentLimits::MAX_ANNOTATIONS,
        };
        match client
            .fetch_document(
                &id,
                ocx_oci::media_type::DocumentKind::Patch,
                ReadAddressing::Canonical,
                &limits,
            )
            .await
        {
            Ok(_) => {}
            Err(ClientError::UnexpectedArtifactType { actual, .. }) => {
                return Err(DocumentPublishError::TagKindConflict {
                    tag,
                    existing: actual.unwrap_or_else(|| "package".to_owned()),
                    requested: "patch".to_owned(),
                }
                .into());
            }
            Err(ClientError::UnexpectedManifestType) => {
                return Err(DocumentPublishError::TagKindConflict {
                    tag,
                    existing: "image index".to_owned(),
                    requested: "patch".to_owned(),
                }
                .into());
            }
            Err(other) => return Err(DocumentPublishError::from(other).into()),
        }

        let tags = plan_document_tags(client, &id, request.cascade, TagBlockers::Listed).await?;
        let pushed = push_document_untagged(client, &id, ocx_oci::media_type::DocumentKind::Patch, &published).await?;
        let manifest_digest = pushed.manifest_digest.clone();
        let signature = match request.sign {
            None => None,
            Some(options) => {
                let subject = ocx_oci::PinnedPackageRef::pin(
                    &PackageRef::new_registry(id.repository(), id.registry()),
                    manifest_digest.clone(),
                );
                Some(
                    self.sign_document(&subject, options)
                        .await
                        .map_err(|e| RuleSetPushError::SignFailed(Box::new(e)))?,
                )
            }
        };
        let outcome = tag_document(client, &id, &pushed, &tags).await?;

        Ok(RuleSetPushReport {
            reference: id.to_string(),
            manifest_digest,
            lints,
            unresolvable_companions,
            tags_written: outcome.tags_written,
            signature,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    use ocx_oci::client::test_transport::StubTransportData;

    fn valid_descriptor_bytes() -> Vec<u8> {
        serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": ["internal.company.com/certs/ca:latest"] }]
        })
        .to_string()
        .into_bytes()
    }

    /// Offline publish surfaces `OfflineMode` (mapped to `Internal`) — no panic.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_offline_returns_error() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        let patch_repo = PackageRef::new_registry("global", "patches.example.com");

        let result = manager
            .publish_patch_descriptor(&patch_repo, &valid_descriptor_bytes())
            .await;
        assert!(result.is_err(), "offline publish must return Err");
        let debug = format!("{:?}", result.expect_err("the push is refused"));
        assert!(
            debug.contains("OfflineMode") || debug.contains("offline") || debug.contains("Offline"),
            "offline publish error must be OfflineMode; got: {debug}"
        );
    }

    /// A malformed descriptor is rejected before any client requirement.
    #[tokio::test(flavor = "multi_thread")]
    async fn publish_rejects_malformed_descriptor() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        let patch_repo = PackageRef::new_registry("global", "patches.example.com");

        let result = manager.publish_patch_descriptor(&patch_repo, b"not json {{{").await;
        assert!(
            matches!(result, Err(PackageErrorKind::PatchDiscovery(_))),
            "malformed descriptor must yield PatchDiscovery error, got: {result:?}"
        );
    }
    // ── push_patch_descriptor (moved here from `oci/client.rs` by WP-14b) ─────

    fn stub_client(data: &StubTransportData) -> ocx_oci::Client {
        ocx_oci::client::test_transport::stub_client(data)
    }

    /// `push_patch_descriptor` pushes a `__ocx.patch` manifest with the
    /// expected artifactType + a descriptor layer, and returns the manifest
    /// digest. Verified against the `StubTransport` via `capture_pushes`.
    #[tokio::test]
    async fn push_patch_descriptor_pushes_patch_artifact_and_returns_digest() {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let client = stub_client(&data);

        let descriptor_bytes = valid_descriptor_bytes();

        // Global patch repo identifier (reserved `global` repository at the patch registry).
        let patch_repo = PackageRef::new_registry("global", "patches.example.com");

        let digest = push_patch_descriptor(&client, &patch_repo, &descriptor_bytes)
            .await
            .expect("push_patch_descriptor must succeed");

        // A manifest was pushed.
        let inner = data.read();
        assert!(
            inner.calls.iter().any(|c| c == "push_manifest_raw"),
            "push_patch_descriptor must push a manifest; calls = {:?}",
            inner.calls
        );

        // The descriptor layer blob was pushed (push_blob:<layer_digest>).
        let layer_digest = Algorithm::Sha256.hash(&descriptor_bytes).to_string();
        assert!(
            inner.calls.iter().any(|c| c == &format!("push_blob:{layer_digest}")),
            "push_patch_descriptor must push the descriptor layer blob; calls = {:?}",
            inner.calls
        );

        // The captured manifest carries the patch artifactType + the descriptor layer media type.
        let (_image, (manifest_bytes, manifest_digest)) = inner
            .manifests
            .iter()
            .next()
            .expect("a manifest must have been captured");
        let manifest: ocx_oci::ImageManifest =
            serde_json::from_slice(manifest_bytes).expect("captured manifest must parse");
        assert_eq!(
            manifest.artifact_type.as_deref(),
            Some(ocx_oci::media_type::PATCH_MANIFEST_ARTIFACT_TYPE),
            "manifest artifactType must be the patch artifact type"
        );
        assert_eq!(manifest.layers.len(), 1, "patch manifest must have exactly one layer");
        assert_eq!(
            manifest.layers[0].media_type,
            ocx_oci::media_type::PATCH_DESCRIPTOR_LAYER_MEDIA_TYPE,
            "layer media type must be the descriptor layer media type"
        );

        // The returned digest matches the pushed manifest's digest.
        assert_eq!(
            digest.to_string(),
            *manifest_digest,
            "returned digest must equal the pushed manifest digest"
        );
    }

    /// `push_patch_descriptor` rejects malformed descriptor bytes before any push.
    #[tokio::test]
    async fn push_patch_descriptor_rejects_malformed_descriptor() {
        let data = StubTransportData::new();
        let client = stub_client(&data);
        let patch_repo = PackageRef::new_registry("global", "patches.example.com");

        let result = push_patch_descriptor(&client, &patch_repo, b"not valid json {{{").await;
        assert!(
            matches!(result, Err(crate::Error::OciClient(ClientError::InvalidManifest(_)))),
            "malformed descriptor must be rejected with InvalidManifest, got: {result:?}"
        );
        // No manifest was pushed.
        assert!(
            data.read().calls.iter().all(|c| c != "push_manifest_raw"),
            "no manifest must be pushed when the descriptor is malformed"
        );
    }

    /// The descriptor push authenticates with `Push` scope before it touches a
    /// blob or a manifest — the same property the `oci/client.rs` test module
    /// held while this orchestration lived there.
    #[tokio::test]
    async fn push_patch_descriptor_authenticates_with_push_first() {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let client = stub_client(&data);
        let patch_repo = PackageRef::new_registry("global", "patches.example.com");

        let _ = push_patch_descriptor(&client, &patch_repo, &valid_descriptor_bytes()).await;

        let inner = data.read();
        assert!(
            !inner.auth_calls.is_empty(),
            "push_patch_descriptor must call ensure_auth"
        );
        assert!(
            matches!(inner.auth_calls[0].1, ocx_oci::RegistryOperation::Push),
            "the first ensure_auth must carry Push scope, got {:?}",
            inner.auth_calls[0].1
        );
        // `auth_calls` is its own log, so its first entry is `Push` whether the
        // handshake preceded the blob upload or followed it. `first_call` is the
        // one observation that orders the two against each other.
        assert_eq!(
            inner.first_call.as_deref(),
            Some("ensure_auth"),
            "the handshake must precede every transport call, got {:?} first (calls: {:?})",
            inner.first_call,
            inner.calls
        );
        assert!(
            inner.calls.iter().any(|c| c.starts_with("push_blob:")),
            "a blob push must actually have happened, else the ordering above is vacuous; calls: {:?}",
            inner.calls
        );
    }

    // ── push_rule_set ─────────────────────────────────────────────────────────

    const COMPANION: &str = "registry.corp/ocx/companions/c:1";

    fn rule_doc(extra: &str) -> Vec<u8> {
        let when = if extra.contains("when") {
            ""
        } else {
            "when = [{ on = \"annotation:a.b\", match = \"present\" }]\n"
        };
        format!("[[rule]]\nname = \"r\"\npackages = [\"{COMPANION}\"]\n{when}{extra}").into_bytes()
    }

    fn online_manager(data: &StubTransportData) -> (TempDir, PackageManager) {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::manager(tmp.path(), "localhost:5000", Some(stub_client(data)));
        (tmp, manager)
    }

    fn request(tag: &str, authored: Vec<u8>, cascade: bool) -> RuleSetPushRequest<'static> {
        RuleSetPushRequest {
            identifier: PackageRef::new_registry("ocx/rules", "reg.example").clone_with_tag(tag),
            authored,
            base_dir: std::env::temp_dir(),
            cascade,
            sign: None,
        }
    }

    fn capturing(existing_tags: &[&str]) -> StubTransportData {
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        data.write().tags = vec![existing_tags.iter().map(ToString::to_string).collect()];
        data
    }

    #[tokio::test]
    async fn push_rule_set_refuses_ocx_prefixed_tag() {
        let data = capturing(&[]);
        let (_t, manager) = online_manager(&data);
        let err = manager
            .push_rule_set(&request("__ocx.patch", rule_doc(""), false))
            .await
            .err()
            .expect("the push is refused");
        assert!(matches!(
            err,
            RuleSetPushError::Publish(ocx_package::publisher::document::DocumentPublishError::TagInvalid { .. })
        ));
        assert!(data.read().calls.iter().all(|c| c != "push_manifest_raw"));
    }

    #[tokio::test]
    async fn push_rule_set_kind_guard() {
        let data = capturing(&[]);
        let (_t, manager) = online_manager(&data);
        // A config document already sits at the tag.
        let client = stub_client(&data);
        let id = ocx_oci::OciIdentifier::passthrough(&request("1.0.0", vec![], false).identifier);
        client
            .push_document(
                &id,
                ocx_oci::media_type::DocumentKind::Config,
                b"x = 1\n",
                &Default::default(),
            )
            .await
            .unwrap();
        // `push_document` writes by digest; tag it so the guard can find it.
        let (bytes, digest) = data.read().manifests.values().next().cloned().unwrap();
        data.write().manifests.insert(id.to_string(), (bytes, digest));
        let err = manager
            .push_rule_set(&request("1.0.0", rule_doc(""), false))
            .await
            .err()
            .expect("the push is refused");
        assert!(
            matches!(
                err,
                RuleSetPushError::Publish(
                    ocx_package::publisher::document::DocumentPublishError::TagKindConflict { .. }
                )
            ),
            "got {err:?}"
        );
    }

    #[tokio::test]
    async fn push_rule_set_inlines_scripts_and_sets_api() {
        let data = capturing(&[]);
        let (tmp, manager) = online_manager(&data);
        std::fs::write(tmp.path().join("m.star"), "def match(s):\n    return yes('ok')\n").unwrap();
        let mut req = request(
            "1.0.0",
            rule_doc("when = [{ match = \"script\", script = \"m.star\" }]\n"),
            false,
        );
        req.base_dir = tmp.path().to_path_buf();
        let report = manager.push_rule_set(&req).await.unwrap();
        assert_eq!(report.tags_written, vec!["1.0.0"]);
        let inner = data.read();
        let blob = inner
            .blobs
            .values()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .find(|b| b.contains("script_source"))
            .expect("published document blob");
        assert!(blob.contains("api = 1"), "{blob}");
        assert!(blob.contains("def match"), "{blob}");
    }

    #[tokio::test]
    async fn push_rule_set_broken_script_is_invalid_without_source() {
        let data = capturing(&[]);
        let (tmp, manager) = online_manager(&data);
        std::fs::write(tmp.path().join("m.star"), "def match(s) SECRET_TOKEN\n").unwrap();
        let mut req = request(
            "1.0.0",
            rule_doc("when = [{ match = \"script\", script = \"m.star\" }]\n"),
            false,
        );
        req.base_dir = tmp.path().to_path_buf();
        let err = manager.push_rule_set(&req).await.err().expect("the push is refused");
        assert!(matches!(err, RuleSetPushError::RuleSet(_)), "got {err:?}");
        assert!(!format!("{err}").contains("SECRET_TOKEN"));
        assert!(data.read().calls.iter().all(|c| c != "push_manifest_raw"));
    }

    #[tokio::test]
    async fn push_rule_set_warns_unresolvable_companion() {
        let data = capturing(&[]);
        data.write().probe_results = vec![Ok(ocx_oci::client::ManifestPresence::Absent(
            ocx_oci::client::NotFoundCode::ManifestUnknown,
        ))];
        let (_t, manager) = online_manager(&data);
        let report = manager
            .push_rule_set(&request("1.0.0", rule_doc(""), false))
            .await
            .unwrap();
        assert_eq!(report.unresolvable_companions, vec![COMPANION.to_string()]);
    }

    /// A companion served only by a host-local mirror resolves for a pull, so the publish check must not warn.
    #[tokio::test]
    async fn push_rule_set_companion_behind_a_mirror_is_not_unresolvable() {
        let data = capturing(&[]);
        let mirrored_reference = "mirror.invalid/upstream/ocx/companions/c:1";
        data.write().manifests.insert(
            mirrored_reference.to_string(),
            (b"{}".to_vec(), format!("sha256:{}", "a".repeat(64))),
        );
        let tmp = TempDir::new().unwrap();
        let client = stub_client(&data).with_test_mirror("registry.corp", "mirror.invalid", "upstream");
        let manager = crate::test_support::manager(tmp.path(), "localhost:5000", Some(client));
        let report = manager
            .push_rule_set(&request("1.0.0", rule_doc(""), false))
            .await
            .unwrap();
        assert!(
            report.unresolvable_companions.is_empty(),
            "{:?}",
            report.unresolvable_companions
        );
        assert!(
            data.read().calls.iter().any(|c| c == "fetch_manifest_digest"),
            "the companion probe must have reached the transport"
        );
    }

    #[tokio::test]
    async fn push_rule_set_lints_reported() {
        let data = capturing(&[]);
        let (_t, manager) = online_manager(&data);
        let doc = rule_doc(
            "when = [{ on = \"annotation:a.c\", match = \"present\" }]\nunless = [{ on = \"annotation:a.b\", match = \"literal\", values = \"x\" }]\n",
        );
        let report = manager.push_rule_set(&request("1.0.0", doc, false)).await.unwrap();
        assert!(report.lints.iter().any(|l| l.code == "unless_without_present_guard"));
    }

    #[tokio::test]
    async fn push_rule_set_cascade_writes_rolling_tags() {
        let data = capturing(&[]);
        let (_t, manager) = online_manager(&data);
        let report = manager
            .push_rule_set(&request("1.2.3", rule_doc(""), true))
            .await
            .unwrap();
        assert_eq!(report.tags_written, vec!["1.2.3", "1.2", "1", "latest"]);
    }

    /// ADR § 7.10 / § 8.3: push, sign, then tag. A sign failure leaves no tag.
    #[tokio::test]
    async fn push_rule_set_sign_failure_writes_no_tag() {
        let data = capturing(&[]);
        let (_t, manager) = online_manager(&data);
        let sign = crate::SignOptions {
            fulcio_url: url::Url::parse("http://127.0.0.1:1").unwrap(),
            rekor_url: url::Url::parse("http://127.0.0.1:1").unwrap(),
            identity_token: None,
            no_cache: true,
            no_tty: true,
            key: None,
            format: ocx_sign::sign::SignatureFormat::Bundle,
            rekor_upload: true,
        };
        let mut req = request("1.2.3", rule_doc(""), true);
        req.sign = Some(&sign);
        let err = manager.push_rule_set(&req).await.err().expect("the push is refused");
        assert!(matches!(err, RuleSetPushError::SignFailed(_)), "{err:?}");
        assert_eq!(
            data.read().tag_manifest_writes,
            0,
            "a tag was written before the signature"
        );
    }
}
