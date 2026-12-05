// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Remote registry publishing facade, the registry-side counterpart to `PackageManager`.

pub mod copy;
pub mod document;
pub mod options;
pub mod publish_gate;

pub use copy::{CopiedPlatform, CopyError, CopyErrorKind, CopyOutcome, CopyRequest, Disposition};
pub use options::{ManifestAnnotations, PublishOptions, default_manifest_annotations};
pub use publish_gate::{PublishGateError, verify_dependency_pins};

use ocx_oci::layer_ref::LayerRef;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::error::Error as PackageError;
use crate::{description::Description, info::Info, version::Version};

type Result<T> = std::result::Result<T, PackageError>;
use ocx_oci::client::ReadAddressing;

/// Push operations against a remote registry, with optional cascade tag management.
#[derive(Clone)]
pub struct Publisher {
    client: ocx_oci::Client,
}

/// Outcome of a successful package push; construct through [`PushOutcome::new`].
// `#[non_exhaustive]` because ocx-mirror links this crate: a new field would break its struct literal.
#[derive(Debug)]
#[non_exhaustive]
pub struct PushOutcome {
    /// The primary tag as written, build-metadata suffix included.
    pub primary_tag: String,
    /// The primary tag's image-index digest after the last platform merge.
    pub manifest_digest: ocx_oci::Digest,
    /// Rolling cascade tags written besides the primary tag (`3.28`, `3`, `latest`), ordered
    /// and deduped across platforms; empty for a non-cascade push.
    pub cascade_tags: Vec<String>,
    /// `__ocx.keep.<algorithm>-<hex>` tags written, in push order, one per distinct platform
    /// manifest (identical metadata and layers share one); empty under `--no-keep-tag`.
    pub keep_tags: Vec<String>,
    /// The platform manifest digest each pushed platform landed on, in push order; the
    /// `push --sign` input, so never the index digest a later merge rewrites. A platform
    /// the merged index did not carry is omitted.
    pub platform_digests: Vec<(ocx_oci::Platform, ocx_oci::Digest)>,
    /// Un-prefixed track tags aliased onto the pushed variant under `--default`, bare version
    /// first, deduped; they name the manifests in `platform_digests`.
    pub aliases_written: Vec<String>,
    /// Layer-push outcomes summed over every platform; config blob and manifest excluded.
    pub layer_counts: ocx_oci::LayerCounts,
}

impl PushOutcome {
    pub fn new(
        primary_tag: String,
        manifest_digest: ocx_oci::Digest,
        cascade_tags: Vec<String>,
        keep_tags: Vec<String>,
        platform_digests: Vec<(ocx_oci::Platform, ocx_oci::Digest)>,
        aliases_written: Vec<String>,
        layer_counts: ocx_oci::LayerCounts,
    ) -> Self {
        Self {
            primary_tag,
            manifest_digest,
            cascade_tags,
            keep_tags,
            platform_digests,
            aliases_written,
            layer_counts,
        }
    }
}

/// Platform manifests on the registry by digest, no tag written; see [`Publisher::stage`].
#[derive(Debug)]
pub struct StagedPush {
    // The target with its build-metadata segment, so every platform lands on one tag.
    identifier: ocx_oci::OciIdentifier,
    platforms: Vec<(ocx_oci::Platform, crate::cascade::StagedManifest)>,
}

impl StagedPush {
    /// The platform manifest digest each platform staged on, in push order.
    pub fn platform_digests(&self) -> Vec<(ocx_oci::Platform, ocx_oci::Digest)> {
        self.platforms
            .iter()
            .map(|(platform, manifest)| (platform.clone(), manifest.digest.clone()))
            .collect()
    }

    /// What each platform manifest staged as, in push order: the resolution the registry may not yet
    /// serve back, so signing need not re-read it.
    pub fn platform_resolutions(&self) -> Vec<(ocx_oci::Platform, (ocx_oci::Digest, ocx_oci::Manifest))> {
        self.platforms
            .iter()
            .map(|(platform, staged)| (platform.clone(), staged.resolution()))
            .collect()
    }
}

impl Publisher {
    pub fn new(client: ocx_oci::Client) -> Self {
        Self { client }
    }

    pub fn client(&self) -> &ocx_oci::Client {
        &self.client
    }

    /// Pre-authenticates with Push scope, so a publishing command fails fast on credentials.
    pub async fn ensure_auth(&self, identifier: &ocx_oci::OciIdentifier) -> Result<()> {
        Ok(self
            .client
            .ensure_auth(identifier, ocx_oci::RegistryOperation::Push)
            .await?)
    }

    /// Pushes one platform's layers and manifest and merges its entry into the primary tag's
    /// index, returning that index, its digest and the layer counts.
    pub async fn push_package(
        &self,
        target: &ocx_oci::OciIdentifier,
        info: &Info,
        layers: &[LayerRef],
        annotations: &BTreeMap<String, String>,
    ) -> Result<(ocx_oci::Digest, ocx_oci::Manifest, ocx_oci::LayerCounts)> {
        // No options here: the library path always gets the default annotations.
        let manifest_annotations = PublishOptions::default().platform_manifest_annotations(target.tag_or_latest());
        let staged = crate::cascade::stage_manifest(&self.client, target, info, layers, &manifest_annotations).await?;
        let (index_digest, index) =
            crate::cascade::merge_staged(&self.client, target, &info.platform, &staged, &[], annotations).await?;
        Ok((
            index_digest,
            ocx_oci::Manifest::ImageIndex(index),
            staged.layer_counts(),
        ))
    }

    /// Pushes every platform's layers and manifest by digest and writes no tag, so a caller can
    /// sign what [`StagedPush::platform_digests`] names before [`publish`](Self::publish) or
    /// [`publish_cascade`](Self::publish_cascade) makes any of it reachable.
    ///
    /// With `build_meta`, `target`'s tag must be an `X.Y.Z` [`Version`] without build metadata.
    pub async fn stage(
        &self,
        target: &ocx_oci::OciIdentifier,
        infos: Vec<Info>,
        layers: &[LayerRef],
        build_meta: Option<&str>,
        options: &PublishOptions,
    ) -> Result<StagedPush> {
        let identifier = apply_build_meta(target, build_meta)?;
        let manifest_annotations = options.platform_manifest_annotations(identifier.tag_or_latest());
        if infos.is_empty() {
            return Err(crate::error::Error::EmptyPushSet);
        }
        let mut platforms = Vec::with_capacity(infos.len());
        for info in infos {
            log::info!("staging package {} (platform {})", identifier, info.platform);
            let staged =
                crate::cascade::stage_manifest(&self.client, &identifier, &info, layers, &manifest_annotations).await?;
            platforms.push((info.platform, staged));
        }
        Ok(StagedPush { identifier, platforms })
    }

    /// Pushes a package, one [`Info`] per target platform: [`stage`](Self::stage) then
    /// [`publish`](Self::publish).
    ///
    /// With `build_meta`, `target`'s tag must be an `X.Y.Z` [`Version`] without build metadata.
    /// `keep_tag` tags each platform manifest `__ocx.keep.<algorithm>-<hex>`
    /// (`adr_index_indirection.md` Decision E); `default` aliases the variant onto the bare track.
    #[expect(
        clippy::too_many_arguments,
        reason = "one push: where it lands, what to publish, which tracks it moves, and what to stamp on every index it writes"
    )]
    pub async fn push(
        &self,
        target: &ocx_oci::OciIdentifier,
        infos: Vec<Info>,
        layers: &[LayerRef],
        build_meta: Option<&str>,
        keep_tag: bool,
        default: bool,
        annotations: &BTreeMap<String, String>,
        options: &PublishOptions,
    ) -> Result<PushOutcome> {
        let staged = self.stage(target, infos, layers, build_meta, options).await?;
        self.publish(&staged, keep_tag, default, annotations).await
    }

    /// Writes the primary tag, keep tags and `--default` aliases for every staged platform.
    pub async fn publish(
        &self,
        staged: &StagedPush,
        keep_tag: bool,
        default: bool,
        annotations: &BTreeMap<String, String>,
    ) -> Result<PushOutcome> {
        let identifier = &staged.identifier;
        let mut manifest_digest: Option<ocx_oci::Digest> = None;
        let mut keep_tags: Vec<String> = Vec::new();
        let mut platform_digests: Vec<(ocx_oci::Platform, ocx_oci::Digest)> = Vec::new();
        let mut aliases_written: Vec<String> = Vec::new();
        let mut layer_counts = ocx_oci::LayerCounts::default();
        // Sequential: the index merge is a read-modify-write, so concurrent platforms would race.
        for (platform, manifest) in &staged.platforms {
            log::info!("publishing package {} (platform {})", identifier, platform);
            let (digest, index) =
                crate::cascade::merge_staged(&self.client, identifier, platform, manifest, &[], annotations).await?;
            let merged = ocx_oci::Manifest::ImageIndex(index);
            layer_counts += manifest.layer_counts();
            // Outside the keep-tag branch: `platform_digests` is needed under `--no-keep-tag` too.
            if let Some(platform_digest) = ocx_oci::manifest::platform_manifest_digest(&merged, platform) {
                platform_digests.push((platform.clone(), platform_digest));
            }
            // A non-version tag carries no variant, so `--default` is a no-op, not a refusal.
            if let Some(version) = Version::parse(identifier.tag_or_latest()) {
                let aliases = crate::cascade::write_default_variant_aliases(
                    &self.client,
                    identifier,
                    platform,
                    &merged,
                    &version,
                    default,
                    None,
                    annotations,
                )
                .await?;
                for tag in aliases {
                    if !aliases_written.contains(&tag) {
                        aliases_written.push(tag);
                    }
                }
            }
            if keep_tag
                && let Some(tag) = self.client.push_keep_tag(identifier, &merged, platform).await?
                && !keep_tags.contains(&tag)
            {
                keep_tags.push(tag);
            }
            manifest_digest = Some(digest);
        }
        Ok(PushOutcome {
            primary_tag: identifier.tag_or_latest().to_string(),
            manifest_digest: manifest_digest.ok_or(crate::error::Error::EmptyPushSet)?,
            cascade_tags: Vec::new(),
            keep_tags,
            platform_digests,
            aliases_written,
            layer_counts,
        })
    }

    /// [`Self::push`] with cascade tag management; `existing_versions` are the registry's
    /// versions, which decide the rolling tags each platform moves. Under `default` the
    /// bare track cascades too.
    #[expect(
        clippy::too_many_arguments,
        reason = "one push: what to publish, which tracks it moves, and what to stamp on every index it writes"
    )]
    pub async fn push_cascade(
        &self,
        target: &ocx_oci::OciIdentifier,
        infos: Vec<Info>,
        layers: &[LayerRef],
        existing_versions: BTreeSet<Version>,
        build_meta: Option<&str>,
        keep_tag: bool,
        default: bool,
        annotations: &BTreeMap<String, String>,
        options: &PublishOptions,
    ) -> Result<PushOutcome> {
        // Before any upload: a tag that is no version cascades nowhere.
        let identifier = apply_build_meta(target, build_meta)?;
        Self::cascade_version(&identifier)?;
        let staged = self.stage(target, infos, layers, build_meta, options).await?;
        self.publish_cascade(&staged, existing_versions, keep_tag, default, annotations)
            .await
    }

    /// The version a cascade push of `identifier` moves from.
    ///
    /// # Errors
    ///
    /// [`PackageError::VersionInvalid`] when the tag is not a version.
    pub fn cascade_version(identifier: &ocx_oci::OciIdentifier) -> Result<Version> {
        Version::parse(identifier.tag_or_latest())
            .ok_or_else(|| crate::error::Error::VersionInvalid(identifier.tag_or_latest().to_string()))
    }

    /// [`publish`](Self::publish) plus the rolling tags `existing_versions` leaves open.
    pub async fn publish_cascade(
        &self,
        staged: &StagedPush,
        existing_versions: BTreeSet<Version>,
        keep_tag: bool,
        default: bool,
        annotations: &BTreeMap<String, String>,
    ) -> Result<PushOutcome> {
        let identifier = &staged.identifier;
        let version = Self::cascade_version(identifier)?;
        let mut manifest_digest: Option<ocx_oci::Digest> = None;
        let mut cascade_tags: Vec<String> = Vec::new();
        let mut keep_tags: Vec<String> = Vec::new();
        let mut platform_digests: Vec<(ocx_oci::Platform, ocx_oci::Digest)> = Vec::new();
        let mut aliases_written: Vec<String> = Vec::new();
        let mut layer_counts = ocx_oci::LayerCounts::default();
        for (platform, manifest) in &staged.platforms {
            log::info!("publishing package {} (cascade, platform {})", identifier, platform);
            let outcome = crate::cascade::publish_with_cascade(
                &self.client,
                identifier,
                platform,
                manifest,
                existing_versions.clone(),
                &version,
                keep_tag,
                default,
                annotations,
            )
            .await?;
            manifest_digest = Some(outcome.index_digest);
            layer_counts += outcome.layer_counts;
            for tag in outcome.cascade_tags {
                if !cascade_tags.contains(&tag) {
                    cascade_tags.push(tag);
                }
            }
            for tag in outcome.aliases {
                if !aliases_written.contains(&tag) {
                    aliases_written.push(tag);
                }
            }
            if let Some(tag) = outcome.keep_tag
                && !keep_tags.contains(&tag)
            {
                keep_tags.push(tag);
            }
            if let Some(platform_digest) = outcome.platform_digest {
                platform_digests.push((platform.clone(), platform_digest));
            }
        }
        Ok(PushOutcome {
            primary_tag: identifier.tag_or_latest().to_string(),
            manifest_digest: manifest_digest.ok_or(crate::error::Error::EmptyPushSet)?,
            cascade_tags,
            keep_tags,
            platform_digests,
            aliases_written,
            layer_counts,
        })
    }

    /// Pushes a complete description artifact to the `__ocx.desc` tag.
    pub async fn push_description(&self, identifier: &ocx_oci::OciIdentifier, description: &Description) -> Result<()> {
        log::debug!("Pushing description for {}", identifier);
        crate::description::transport::push_description(&self.client, identifier, description).await
    }

    /// Pulls the `__ocx.desc` description from the canonical registry, unrouted; `Ok(None)` if
    /// none exists yet.
    // Canonical, because every caller writes back what it returns (`subsystem-oci.md` invariant 5).
    pub async fn pull_description(
        &self,
        identifier: &ocx_oci::OciIdentifier,
        temp_dir: &Path,
    ) -> Result<Option<Description>> {
        Ok(crate::description::transport::pull_description(&self.client, identifier, temp_dir).await?)
    }

    /// [`pull_description`](Self::pull_description) of `source`, read where
    /// `index` routes it ([`Index::route_for_dial`](ocx_index::Index::route_for_dial)):
    /// an index-served namespace such as `ocx.sh` is not a registry.
    pub async fn pull_source_description(
        &self,
        index: &ocx_index::Index,
        source: &ocx_oci::PackageRef,
        temp_dir: &Path,
    ) -> Result<Option<Description>> {
        let routed = index.route_for_dial(source).await?;
        self.pull_description(&routed, temp_dir).await
    }

    /// [`pull_source_description`](Self::pull_source_description) served by a configured mirror;
    /// only for a description nothing is written from.
    pub async fn pull_description_mirrored(
        &self,
        index: &ocx_index::Index,
        identifier: &ocx_oci::PackageRef,
        temp_dir: &Path,
    ) -> Result<Option<Description>> {
        let routed = index.route_for_dial(identifier).await?;
        Ok(crate::description::transport::pull_description_addressed(
            &self.client,
            &routed,
            temp_dir,
            ReadAddressing::Mirrored,
        )
        .await?)
    }

    /// The tags the push target already publishes; empty for a repository never pushed to.
    // Canonical, never a mirror: a stale mirror would move `latest` backwards (CWE-345).
    pub async fn list_tags(&self, identifier: ocx_oci::OciIdentifier) -> Result<Vec<String>> {
        Ok(self
            .client
            .list_tags_or_empty_addressed(identifier, ReadAddressing::Canonical)
            .await?)
    }

    /// The tags that parse as versions.
    pub fn parse_versions(tags: &[String]) -> BTreeSet<Version> {
        tags.iter().filter_map(|t| Version::parse(t)).collect()
    }
}

/// `target` at its tag plus the `build_meta` segment, if any.
// Computed once per push, so every platform of a fan-out lands on the same tag.
fn apply_build_meta(target: &ocx_oci::OciIdentifier, build_meta: Option<&str>) -> Result<ocx_oci::OciIdentifier> {
    let Some(build) = build_meta else {
        return Ok(target.clone());
    };
    let tag = target.tag_or_latest();
    let version = Version::parse(tag).ok_or_else(|| crate::error::Error::VersionInvalid(tag.to_string()))?;
    let with_build = version.with_build(build).map_err(crate::error::Error::from)?;
    Ok(target.clone_with_tag(with_build.to_string()))
}

#[cfg(test)]
mod tests {
    use ocx_util::prelude::VecExt as _;

    use super::*;
    use crate::metadata::{
        Entrypoints, Metadata,
        bundle::{self, Bundle},
        dependency, env as metadata_env,
    };

    fn test_target(tag: &str) -> ocx_oci::OciIdentifier {
        ocx_oci::OciIdentifier::from_parts("ocx", "ocx.sh").clone_with_tag(tag)
    }

    fn test_info() -> Info {
        let metadata = Metadata::Bundle(Bundle {
            binaries: None,
            version: bundle::Version::V1,
            strip_components: None,
            env: metadata_env::Env::default(),
            dependencies: dependency::Dependencies::default(),
            entrypoints: Entrypoints::default(),
            integrations: Default::default(),
        });
        Info {
            metadata,
            platform: "linux/amd64".parse().expect("platform parses"),
        }
    }

    #[test]
    fn none_returns_info_unchanged() {
        let target = test_target("mirror-0.3.0-dev");
        let out = apply_build_meta(&target, None).expect("no-op succeeds");
        assert_eq!(out.tag_or_latest(), "mirror-0.3.0-dev");
    }

    #[test]
    fn attaches_build_meta_to_variant_prerelease() {
        let target = test_target("mirror-0.3.0-dev");
        let out = apply_build_meta(&target, Some("20260514120000")).expect("attach succeeds");
        // Display normalizes `+` to `_` per OCI tag rules; clone_with_tag does the same.
        assert_eq!(out.tag_or_latest(), "mirror-0.3.0-dev_20260514120000");
    }

    #[test]
    fn attaches_build_meta_to_bare_patch_version() {
        let target = test_target("0.3.0");
        let out = apply_build_meta(&target, Some("20260514120000")).expect("attach succeeds");
        assert_eq!(out.tag_or_latest(), "0.3.0_20260514120000");
    }

    #[test]
    fn rejects_tag_that_already_carries_build_meta() {
        let target = test_target("0.3.0-dev_alreadyhere");
        let err = apply_build_meta(&target, Some("20260514120000")).expect_err("must reject double build meta");
        let msg = err.to_string();
        assert!(msg.contains("already has build metadata"), "unexpected error: {msg}");
    }

    #[test]
    fn rejects_tag_that_is_not_a_valid_version() {
        let target = test_target("latest");
        let err = apply_build_meta(&target, Some("20260514120000")).expect_err("must reject non-version tag");
        let msg = err.to_string();
        assert!(msg.contains("invalid package version"), "unexpected error: {msg}");
    }

    #[test]
    fn rejects_tag_that_lacks_patch_segment() {
        let target = test_target("1.2");
        let err = apply_build_meta(&target, Some("20260514120000")).expect_err("must reject X.Y tag");
        let msg = err.to_string();
        assert!(msg.contains("X.Y.Z"), "unexpected error: {msg}");
    }

    // ── Multi-platform fan-out — adr_dependency_manifest_pinning.md ──────

    #[tokio::test(flavor = "multi_thread")]
    async fn build_meta_lands_every_platform_on_the_same_tag() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        let mut mac = test_info();
        mac.platform = "darwin/arm64".parse().expect("platform parses");
        let outcome = publisher
            .push(
                &test_target("0.3.0"),
                vec![test_info(), mac],
                &[],
                Some("20260514120000"),
                false,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("fan-out push succeeds");
        assert_eq!(outcome.primary_tag, "0.3.0_20260514120000");

        let inner = data.read();
        let (index_bytes, _) = inner
            .manifests
            .get("ocx.sh/ocx:0.3.0_20260514120000")
            .expect("both platforms land on the one built tag");
        let index: serde_json::Value = serde_json::from_slice(index_bytes).expect("index parses");
        assert_eq!(index["manifests"].as_array().expect("manifests array").len(), 2);
        assert!(
            !inner.manifests.contains_key("ocx.sh/ocx:0.3.0"),
            "no platform may land on the unbuilt tag"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn empty_fan_out_set_is_an_error() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            StubTransportData::new(),
        ))));
        let err = publisher
            .push(
                &test_target("1.0.0"),
                Vec::new(),
                &[],
                None,
                false,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect_err("empty set");
        assert!(err.to_string().contains("at least one target platform"), "got: {err}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fan_out_merges_every_platform_into_the_primary_index() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let mut mac = test_info();
        mac.platform = "darwin/arm64".parse().expect("platform parses");
        let outcome = publisher
            .push(
                &test_target("1.0.0"),
                vec![test_info(), mac],
                &[],
                None,
                false,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("fan-out push succeeds");

        // The captured primary-tag index must carry BOTH platform entries —
        // the second (sequential) merge read the first platform back and
        // appended, never clobbered.
        let inner = data.read();
        let (index_bytes, digest) = inner
            .manifests
            .get("ocx.sh/ocx:1.0.0")
            .expect("primary tag index captured");
        let index: serde_json::Value = serde_json::from_slice(index_bytes).expect("index parses");
        let platforms: Vec<String> = index["manifests"]
            .as_array()
            .expect("manifests array")
            .iter()
            .map(|entry| {
                format!(
                    "{}/{}",
                    entry["platform"]["os"].as_str().unwrap_or("?"),
                    entry["platform"]["architecture"].as_str().unwrap_or("?")
                )
            })
            .collect();
        assert_eq!(platforms, vec!["linux/amd64", "darwin/arm64"]);
        assert_eq!(
            outcome.manifest_digest.to_string(),
            *digest,
            "outcome digest must be the final (last-merge) index digest"
        );
    }

    // ── keep_tag gating — adr_index_indirection.md Decision E ───────

    #[tokio::test(flavor = "multi_thread")]
    async fn keep_tag_true_pushes_the_sha256_dot_hex_tag() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let outcome = publisher
            .push(
                &test_target("1.0.0"),
                vec![test_info()],
                &[],
                None,
                true,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("push succeeds");

        assert_eq!(
            outcome.keep_tags.len(),
            1,
            "keep_tag=true must report exactly one written tag: {:?}",
            outcome.keep_tags
        );
        let reported = &outcome.keep_tags[0];
        assert!(
            reported.starts_with("__ocx.keep.sha256-"),
            "unexpected tag shape: {reported}"
        );
        let inner = data.read();
        assert!(
            inner.manifests.keys().any(|key| key.ends_with(&format!(":{reported}"))),
            "the reported tag must be the one on the wire: reported {reported}, wire {:?}",
            inner.manifests.keys().collect::<Vec<_>>()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn fan_out_reports_one_keep_tag_per_platform_in_push_order() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let mut mac = test_info();
        mac.platform = "darwin/arm64".parse().expect("platform parses");
        // The keep tag names the *platform manifest* digest, and that
        // manifest is the metadata config blob plus the layers — neither of
        // which the platform field touches. Two platforms carrying identical
        // metadata therefore share one digest and one keep tag (a Rosetta
        // alias is the real-world case). Diverge the metadata so this fan-out
        // produces the two distinct manifests the assertion is about.
        let Metadata::Bundle(ref mut bundle) = mac.metadata;
        bundle.strip_components = Some(1);

        let outcome = publisher
            .push(
                &test_target("1.0.0"),
                vec![test_info(), mac],
                &[],
                None,
                true,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("fan-out push succeeds");

        assert_eq!(
            outcome.keep_tags.len(),
            2,
            "a two-platform fan-out writes one keep tag per distinct platform manifest: {:?}",
            outcome.keep_tags
        );
        assert_ne!(
            outcome.keep_tags[0], outcome.keep_tags[1],
            "each platform manifest has its own digest"
        );
        let inner = data.read();
        for tag in &outcome.keep_tags {
            assert!(
                inner.manifests.keys().any(|key| key.ends_with(&format!(":{tag}"))),
                "reported tag {tag} missing from the wire: {:?}",
                inner.manifests.keys().collect::<Vec<_>>()
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn platforms_sharing_one_manifest_report_a_single_keep_tag() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        // Identical metadata, identical (empty) layers, two platforms — the
        // real-world Rosetta-alias / noarch-bundle shape. Both index entries
        // point at the same leaf manifest, so both platforms yield the same
        // keep tag and the report must carry it once.
        let mut alias = test_info();
        alias.platform = "darwin/arm64".parse().expect("platform parses");

        let outcome = publisher
            .push(
                &test_target("1.0.0"),
                vec![test_info(), alias],
                &[],
                None,
                true,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("fan-out push succeeds");

        assert_eq!(
            outcome.keep_tags.len(),
            1,
            "platforms sharing one manifest digest share one keep tag: {:?}",
            outcome.keep_tags
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cascade_fan_out_reports_each_tag_once() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        // Both platforms compute the same rolling tags, and (identical
        // metadata) the same platform-manifest digest — the cascade loop must
        // report each of them once, not once per `Info`.
        let mut alias = test_info();
        alias.platform = "darwin/arm64".parse().expect("platform parses");

        let outcome = publisher
            .push_cascade(
                &test_target("1.0.0"),
                vec![test_info(), alias],
                &[],
                BTreeSet::new(),
                None,
                true,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("cascade fan-out push succeeds");

        assert_eq!(
            outcome.cascade_tags.clone().unique_clone(),
            outcome.cascade_tags,
            "cascade tags must not repeat across platforms: {:?}",
            outcome.cascade_tags
        );
        assert!(
            !outcome.cascade_tags.is_empty(),
            "a 1.0.0 cascade push writes rolling tags"
        );
        assert_eq!(
            outcome.keep_tags.len(),
            1,
            "platforms sharing one manifest digest share one keep tag: {:?}",
            outcome.keep_tags
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn package_cascade_unchanged_with_default_annotations() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        // Default annotations change the platform manifest's digest, never which rolling tags a cascade writes.
        async fn cascade(options: PublishOptions) -> (Vec<String>, usize) {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(data))));
            let outcome = publisher
                .push_cascade(
                    &test_target("1.0.0"),
                    vec![test_info()],
                    &[],
                    BTreeSet::new(),
                    None,
                    true,
                    false,
                    &BTreeMap::new(),
                    &options,
                )
                .await
                .expect("cascade push succeeds");
            let mut tags: Vec<String> = outcome.cascade_tags.iter().map(ToString::to_string).collect();
            tags.sort();
            (tags, outcome.keep_tags.len())
        }

        let with_defaults = cascade(PublishOptions::default()).await;
        let without = cascade(PublishOptions {
            manifest_annotations: ManifestAnnotations::Off,
            ..Default::default()
        })
        .await;
        assert!(!with_defaults.0.is_empty(), "a 1.0.0 cascade push writes rolling tags");
        assert_eq!(with_defaults, without);
    }

    /// Pushed platform manifests (those with layers), parsed, from a capturing stub.
    fn pushed_platform_manifests(data: &ocx_oci::client::test_transport::StubTransportData) -> Vec<serde_json::Value> {
        data.read()
            .manifests
            .iter()
            .filter(|(key, _)| key.contains('@'))
            .filter_map(|(_, (bytes, _))| serde_json::from_slice::<serde_json::Value>(bytes).ok())
            .filter(|manifest| manifest.get("layers").is_some())
            .collect()
    }

    async fn push_with(tag: &str, options: &PublishOptions) -> Vec<serde_json::Value> {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        publisher
            .push(
                &test_target(tag),
                vec![test_info()],
                &[],
                None,
                false,
                false,
                &BTreeMap::new(),
                options,
            )
            .await
            .expect("push succeeds");
        pushed_platform_manifests(&data)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn publisher_library_path_writes_default_annotation() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        // The mirror's path: push_package takes no options.
        publisher
            .push_package(&test_target("debug-1.2.3"), &test_info(), &[], &BTreeMap::new())
            .await
            .expect("push_package succeeds");
        let manifests = pushed_platform_manifests(&data);
        assert_eq!(manifests.len(), 1);
        assert_eq!(manifests[0]["annotations"]["org.opencontainers.image.version"], "1.2.3");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_default_annotations_writes_none() {
        let options = PublishOptions {
            manifest_annotations: ManifestAnnotations::Off,
            ..Default::default()
        };
        let manifests = push_with("1.2.3", &options).await;
        assert_eq!(manifests.len(), 1);
        assert!(manifests[0].get("annotations").is_none(), "{:?}", manifests[0]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn non_version_tag_writes_no_version_annotation() {
        let manifests = push_with("nightly", &PublishOptions::default()).await;
        assert!(manifests[0].get("annotations").is_none(), "{:?}", manifests[0]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn annotation_flag_reaches_platform_manifest_and_index() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        let mut options = PublishOptions::default();
        options
            .extra_manifest_annotations
            .insert("com.example.k".into(), "v".into());
        // The CLI hands the same pairs to the index through `annotations`.
        let index_annotations = options.extra_manifest_annotations.clone();
        publisher
            .push(
                &test_target("1.2.3"),
                vec![test_info()],
                &[],
                None,
                false,
                false,
                &index_annotations,
                &options,
            )
            .await
            .expect("push succeeds");
        let manifests = pushed_platform_manifests(&data);
        assert_eq!(manifests[0]["annotations"]["com.example.k"], "v");
        assert_eq!(manifests[0]["annotations"]["org.opencontainers.image.version"], "1.2.3");
        let inner = data.read();
        let (index_bytes, _) = inner.manifests.get("ocx.sh/ocx:1.2.3").expect("index written");
        let index: serde_json::Value = serde_json::from_slice(index_bytes).expect("index parses");
        assert_eq!(index["annotations"]["com.example.k"], "v");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn build_meta_reaches_version_annotation() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};
        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));
        publisher
            .stage(
                &test_target("1.2.3"),
                vec![test_info()],
                &[],
                Some("20260514120000"),
                &PublishOptions::default(),
            )
            .await
            .expect("stage succeeds");
        let manifests = pushed_platform_manifests(&data);
        assert_eq!(
            manifests[0]["annotations"]["org.opencontainers.image.version"],
            "1.2.3_20260514120000"
        );
    }

    /// A staged push has written no tag, so a signature can land first; `publish_cascade` then
    /// writes the primary, rolling and keep tags.
    #[tokio::test(flavor = "multi_thread")]
    async fn stage_writes_no_tag_until_publish_cascade() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let staged = publisher
            .stage(
                &test_target("1.0.0"),
                vec![test_info()],
                &[],
                None,
                &PublishOptions::default(),
            )
            .await
            .expect("stage succeeds");
        let digests = staged.platform_digests();
        assert_eq!(digests.len(), 1, "one platform staged: {digests:?}");
        let tagged = |data: &StubTransportData| {
            data.read()
                .manifests
                .keys()
                .filter(|key| key.contains(":1") || key.contains(":latest") || key.contains(":__ocx.keep."))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert!(tagged(&data).is_empty(), "stage wrote tags: {:?}", tagged(&data));

        let outcome = publisher
            .publish_cascade(&staged, BTreeSet::new(), true, false, &BTreeMap::new())
            .await
            .expect("publish succeeds");
        assert_eq!(
            outcome.platform_digests, digests,
            "publish reports the digests stage returned"
        );
        assert!(!tagged(&data).is_empty(), "publish wrote no tag");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn keep_tag_false_skips_the_extra_tag_push() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let outcome = publisher
            .push(
                &test_target("1.0.0"),
                vec![test_info()],
                &[],
                None,
                false,
                false,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("push succeeds");

        assert!(
            outcome.keep_tags.is_empty(),
            "keep_tag=false must report no tags: {:?}",
            outcome.keep_tags
        );
        let inner = data.read();
        assert!(
            inner.manifests.keys().all(|key| !key.contains(":__ocx.keep.")),
            "keep_tag=false must not push the extra tag: {:?}",
            inner.manifests.keys().collect::<Vec<_>>()
        );
    }

    // ── default-variant aliasing (D4) ───────────────────────────────

    /// `--default` without `--cascade`: the pushed version's own variant
    /// re-tags the bare version alone (no rolling tags), and the manifest is
    /// re-tagged, not uploaded a second time. `cascade.rs` covers the cascade
    /// arm; this is the plain-`push` arm the deleted no-op block left untested.
    #[tokio::test(flavor = "multi_thread")]
    async fn default_without_cascade_aliases_the_bare_version() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let outcome = publisher
            .push(
                &test_target("full-1.2.3"),
                vec![test_info()],
                &[],
                None,
                false,
                true,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("push succeeds");

        assert_eq!(
            outcome.aliases_written,
            vec!["1.2.3".to_string()],
            "a non-cascade default push re-tags the bare version alone: {:?}",
            outcome.aliases_written
        );

        let inner = data.read();
        assert!(
            inner.manifests.keys().any(|key| key.ends_with(":1.2.3")),
            "the bare 1.2.3 tag must be on the wire: {:?}",
            inner.manifests.keys().collect::<Vec<_>>()
        );
        // Counted, not deduped by digest key: a HashMap keyed on the digest
        // could not witness a second upload of the same manifest.
        assert_eq!(
            inner.digest_manifest_writes, 1,
            "aliasing re-tags the manifest this push produced, never uploads a second"
        );
    }

    /// Two platforms both alias the same bare version, and the report carries
    /// it once — the `if !aliases_written.contains` dedup in the push loop.
    /// Without it the vector would read `["1.0.0", "1.0.0"]`.
    #[tokio::test(flavor = "multi_thread")]
    async fn fan_out_dedupes_default_aliases_across_platforms() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let mut mac = test_info();
        mac.platform = "darwin/arm64".parse().expect("platform parses");

        let outcome = publisher
            .push(
                &test_target("full-1.0.0"),
                vec![test_info(), mac],
                &[],
                None,
                false,
                true,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("fan-out push succeeds");

        assert_eq!(
            outcome.aliases_written,
            vec!["1.0.0".to_string()],
            "both platforms alias the same bare version; it must appear once: {:?}",
            outcome.aliases_written
        );
    }

    /// The same dedup on the cascade path (`push_cascade` alias loop): two
    /// platforms each clear the full bare track, and every alias appears once.
    #[tokio::test(flavor = "multi_thread")]
    async fn cascade_fan_out_dedupes_default_aliases_across_platforms() {
        use ocx_oci::client::test_transport::{StubTransport, StubTransportData};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(ocx_oci::Client::with_transport(Box::new(StubTransport::new(
            data.clone(),
        ))));

        let mut mac = test_info();
        mac.platform = "darwin/arm64".parse().expect("platform parses");

        let outcome = publisher
            .push_cascade(
                &test_target("full-1.2.3"),
                vec![test_info(), mac],
                &[],
                BTreeSet::new(),
                None,
                false,
                true,
                &BTreeMap::new(),
                &PublishOptions::default(),
            )
            .await
            .expect("cascade fan-out push succeeds");

        assert_eq!(
            outcome.aliases_written,
            vec![
                "1.2.3".to_string(),
                "1.2".to_string(),
                "1".to_string(),
                "latest".to_string()
            ],
            "each aliased bare-track tag must appear once across the fan-out: {:?}",
            outcome.aliases_written
        );
    }
    // ── Push authentication (moved here from `oci/client.rs` by WP-14b) ──────
    //
    // `Client::push_package` was the orchestration; it is now
    // `Publisher::push_package`, so the guard that the sequence STARTS with a
    // `Push`-scope handshake belongs here. Without it a publish issues
    // anonymous requests and a registry requiring auth answers 401 — a security
    // property, not incidental coverage.

    /// Stage a one-layer publish against the shared stub transport and return
    /// the recorded call log.
    async fn record_a_push() -> ocx_oci::client::test_transport::StubTransportData {
        use ocx_oci::client::test_transport::{StubTransportData, stub_client};

        let data = StubTransportData::new();
        data.write().capture_pushes = true;
        let publisher = Publisher::new(stub_client(&data));

        let dir = tempfile::tempdir().unwrap();
        let archive_path = dir.path().join("pkg.tar.gz");
        tokio::fs::write(&archive_path, b"fake-archive").await.unwrap();
        let layers = [LayerRef::File {
            path: archive_path,
            layout: ocx_oci::LayerLayoutSpec::default(),
            mount_from: None,
        }];

        let _ = publisher
            .push_package(&test_target("1.0.0"), &test_info(), &layers, &BTreeMap::new())
            .await;
        data
    }

    #[tokio::test]
    async fn push_package_authenticates_with_push() {
        let data = record_a_push().await;
        let calls = data.read().auth_calls.clone();
        // Must authenticate with Push before any blob/manifest operations.
        assert!(!calls.is_empty(), "push_package must call ensure_auth");
        assert!(
            matches!(calls[0].1, ocx_oci::RegistryOperation::Push),
            "the first ensure_auth must carry Push scope, got {:?}",
            calls[0].1
        );
    }

    /// The handshake does not merely happen — it happens FIRST.
    ///
    /// The sibling above reads `auth_calls`, which is its own log: its first
    /// entry is `Push` whether the handshake preceded the layer upload or
    /// followed it, so on its own it cannot see the anonymous-request bug at
    /// all. `first_call` is the single observation that orders the auth against
    /// the transport work, and it is why this test is not a duplicate.
    #[tokio::test]
    async fn ensure_auth_precedes_transport_calls_for_push() {
        let data = record_a_push().await;
        let inner = data.read();
        assert!(!inner.auth_calls.is_empty(), "ensure_auth must have been called");
        assert!(matches!(inner.auth_calls[0].1, ocx_oci::RegistryOperation::Push));
        assert_eq!(
            inner.first_call.as_deref(),
            Some("ensure_auth"),
            "the handshake must precede every transport call, got {:?} first (calls: {:?})",
            inner.first_call,
            inner.calls
        );
        // push_blob must actually have been called (for the package data),
        // otherwise the ordering assertion above is vacuous.
        assert!(
            inner.calls.iter().any(|c| c.starts_with("push_blob:")),
            "push_blob should follow ensure_auth, calls: {:?}",
            inner.calls
        );
    }

    // ── Description reads routed through the index (ocx#504) ─────────────

    /// `ghcr.io/served/tool` is served from `ghcr.io/owner/tool`: the logical
    /// name holds nothing, so a read that dials it as typed reads the wrong
    /// repository.
    fn routed_index() -> ocx_index::Index {
        ocx_index::test_source::RoutingSource::rewriting("ghcr.io", "owner/tool").into_index()
    }

    fn logical_identifier() -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::new_registry("served/tool", "ghcr.io")
    }

    /// `(registry, repository)` the description manifest read was handed.
    fn description_read_target(data: &ocx_oci::client::test_transport::StubTransportData) -> (String, String) {
        data.read()
            .read_targets
            .iter()
            .find(|(method, _, _)| *method == "pull_manifest_raw")
            .map(|(_, registry, repository)| (registry.clone(), repository.clone()))
            .expect("the description manifest was never read")
    }

    #[tokio::test]
    async fn pull_description_mirrored_reads_where_the_index_routes() {
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let publisher = Publisher::new(ocx_oci::client::test_transport::stub_client(&data));
        let dir = tempfile::tempdir().unwrap();

        let _ = publisher
            .pull_description_mirrored(&routed_index(), &logical_identifier(), dir.path())
            .await;

        assert_eq!(
            description_read_target(&data),
            ("ghcr.io".to_string(), "owner/tool".to_string())
        );
    }

    #[tokio::test]
    async fn pull_source_description_reads_where_the_index_routes() {
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let publisher = Publisher::new(ocx_oci::client::test_transport::stub_client(&data));
        let dir = tempfile::tempdir().unwrap();

        let _ = publisher
            .pull_source_description(&routed_index(), &logical_identifier(), dir.path())
            .await;

        assert_eq!(
            description_read_target(&data),
            ("ghcr.io".to_string(), "owner/tool".to_string())
        );
    }
}
