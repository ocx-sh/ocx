// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Cascade algebra and platform-aware push orchestration; the submodules back
//! `ocx package cascade check|repair`.

pub mod apply;
pub mod gather;
pub mod graph;

#[cfg(test)]
mod equivalence;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};

use crate::error::Error as PackageError;
use crate::version::Version;

type Result<T> = std::result::Result<T, PackageError>;

// ── Cascade algebra ─────────────────────────────────────────────

/// One level in the cascade chain.
pub struct CascadeLevel {
    pub target: Version,
    /// Versions in the blocking range (current, target) that could prevent cascade.
    pub blockers: Vec<Version>,
}

/// Result of [`decompose`].
pub struct CascadeDecomposition {
    /// Most-specific first.
    pub levels: Vec<CascadeLevel>,
    /// Always `false` for pre-release versions.
    pub latest_eligible: bool,
    /// Versions above the highest level that block `latest`.
    pub latest_blockers: Vec<Version>,
}

/// The cascade chain of a version taken alone, ignoring blockers.
pub struct CascadeTargets {
    /// Most-specific first.
    pub targets: Vec<Version>,
    /// Always `false` for pre-release versions.
    pub latest_eligible: bool,
}

/// Derives a version's cascade chain: none for a build-less pre-release, the
/// parent pre-release for one with a build.
pub fn decompose_targets(version: &Version) -> CascadeTargets {
    if version.has_prerelease() && !version.has_build() {
        return CascadeTargets {
            targets: vec![],
            latest_eligible: false,
        };
    }

    if version.has_prerelease() {
        let parent = version
            .parent()
            .expect("Versions with build fragment shall always have a parent.");
        return CascadeTargets {
            targets: vec![parent],
            latest_eligible: false,
        };
    }

    CascadeTargets {
        targets: std::iter::successors(version.parent(), Version::parent).collect(),
        latest_eligible: true,
    }
}

/// Decomposes a version's cascade into [`decompose_targets`]' levels, each with its blocking range.
pub fn decompose(version: &Version, others: &BTreeSet<Version>) -> CascadeDecomposition {
    let CascadeTargets {
        targets,
        latest_eligible,
    } = decompose_targets(version);

    // Only later builds of the same pre-release block; the build-less parent sorts
    // above them and would otherwise block its own cascade at the first build.
    if version.has_prerelease() {
        let blockers = || {
            others
                .range((Excluded(version), Unbounded))
                .take_while(|v| {
                    v.variant() == version.variant()
                        && v.major() == version.major()
                        && v.minor() == version.minor()
                        && v.patch() == version.patch()
                        && v.prerelease() == version.prerelease()
                        && v.has_build()
                })
                .cloned()
                .collect()
        };
        return CascadeDecomposition {
            levels: targets
                .into_iter()
                .map(|target| CascadeLevel {
                    target,
                    blockers: blockers(),
                })
                .collect(),
            latest_eligible,
            latest_blockers: vec![],
        };
    }

    // A pre-release never cascades into a stable alias or `latest`, so it cannot block one.
    // `take_while` relies on `Ord` clustering a variant's versions together.
    let mut current = version.clone();
    let mut levels = Vec::with_capacity(targets.len());
    for target in targets {
        levels.push(CascadeLevel {
            blockers: others
                .range((Excluded(&current), Excluded(&target)))
                .filter(|v| !v.has_prerelease())
                .cloned()
                .collect(),
            target: target.clone(),
        });
        current = target;
    }

    let latest_blockers: Vec<Version> = others
        .range((Excluded(&current), Unbounded))
        .take_while(|v| v.variant() == version.variant())
        .filter(|v| !v.has_prerelease())
        .cloned()
        .collect();

    CascadeDecomposition {
        levels,
        latest_eligible,
        latest_blockers,
    }
}

/// Computes the cascade chain for a version, stopping at the first level with any
/// blocker; [`resolve_cascade_tags`] is the platform-aware form.
pub fn cascade(version: &Version, others: impl IntoIterator<Item = Version>) -> (Vec<Version>, bool) {
    let others = others.into_iter().collect::<BTreeSet<_>>();
    let decomposition = decompose(version, &others);

    let mut versions = vec![version.clone()];
    for level in &decomposition.levels {
        if !level.blockers.is_empty() {
            return (versions, false);
        }
        versions.push(level.target.clone());
    }

    let is_latest = decomposition.latest_eligible && decomposition.latest_blockers.is_empty();
    (versions, is_latest)
}

/// The tags a document push writes, primary first: `primary`, the parent chain the cascade reaches, then
/// `latest` (the variant name for a variant) when `version` is the newest release.
///
/// `others` are the blockers; a registry's listed versions for a document cascade, none for a guard that must
/// see every tag the cascade could write.
pub fn document_tags(primary: &str, version: &Version, others: impl IntoIterator<Item = Version>) -> Vec<String> {
    let (versions, is_latest) = cascade(version, others);
    let mut tags = vec![primary.to_string()];
    tags.extend(versions.iter().skip(1).map(ToString::to_string));
    if is_latest {
        tags.push(version.variant().map_or_else(|| "latest".to_string(), str::to_string));
    }
    tags
}

// ── Platform-aware orchestration ────────────────────────────────

/// Resolves the cascade tags (excluding the primary tag) and whether the version
/// becomes `latest`, counting only blockers that carry `platform`.
///
/// A blocker read failure stops the cascade with a warning rather than failing the push.
pub async fn resolve_cascade_tags(
    client: &ocx_oci::Client,
    identifier: &ocx_oci::OciIdentifier,
    version: &Version,
    other_versions: &BTreeSet<Version>,
    platform: &ocx_oci::Platform,
) -> Result<(Vec<String>, bool)> {
    let decomposition = decompose(version, other_versions);
    let mut tags = Vec::new();

    for level in &decomposition.levels {
        match has_blocking_platform(client, identifier, &level.blockers, platform).await {
            Ok(true) => return Ok((tags, false)),
            Ok(false) => tags.push(level.target.to_string()),
            Err(e) => {
                log::warn!("Cascade stopped at {}: could not verify blocker — {e}", level.target);
                return Ok((tags, false));
            }
        }
    }

    let is_latest = if decomposition.latest_eligible {
        match has_blocking_platform(client, identifier, &decomposition.latest_blockers, platform).await {
            Ok(blocked) => !blocked,
            Err(e) => {
                log::warn!("Cascade skipping latest: could not verify blocker — {e}");
                false
            }
        }
    } else {
        false
    };
    if is_latest {
        match version.variant() {
            Some(variant) => tags.push(variant.to_string()),
            None => tags.push("latest".to_string()),
        }
    }
    Ok((tags, is_latest))
}

/// What one cascade push landed.
#[derive(Debug)]
pub struct CascadePushOutcome {
    /// Digest of the primary tag's image index after this platform merged in.
    pub index_digest: ocx_oci::Digest,
    /// Most-specific first.
    pub cascade_tags: Vec<String>,
    /// `None` when `keep_tag` was off or the merged index has no entry for this platform.
    pub keep_tag: Option<String>,
    /// The platform manifest digest this push landed on; `None` only when the
    /// merged index has no entry for this platform.
    pub platform_digest: Option<ocx_oci::Digest>,
    /// The un-prefixed track tags `--default` aliased this push onto, bare version first.
    pub aliases: Vec<String>,
    pub layer_counts: ocx_oci::LayerCounts,
}

/// A platform manifest on the registry by digest alone: no tag reaches it yet, so a
/// signature written against [`digest`](Self::digest) lands before anything can resolve it.
#[derive(Debug, Clone)]
pub struct StagedManifest {
    pub digest: ocx_oci::Digest,
    size: i64,
    layer_counts: ocx_oci::LayerCounts,
    manifest: ocx_oci::ImageManifest,
}

impl StagedManifest {
    pub fn layer_counts(&self) -> ocx_oci::LayerCounts {
        self.layer_counts
    }

    /// The manifest as pushed, with its digest.
    pub fn resolution(&self) -> (ocx_oci::Digest, ocx_oci::Manifest) {
        (self.digest.clone(), ocx_oci::Manifest::Image(self.manifest.clone()))
    }
}

/// Pushes `package_info`'s layers and manifest without writing any tag.
///
/// # Errors
///
/// Push authentication, a layer or manifest upload, or a manifest size beyond `i64::MAX`.
pub async fn stage_manifest(
    client: &ocx_oci::Client,
    target: &ocx_oci::OciIdentifier,
    package_info: &crate::info::Info,
    layers: &[ocx_oci::layer_ref::LayerRef],
    manifest_annotations: &BTreeMap<String, String>,
) -> Result<StagedManifest> {
    let (manifest, data, sha256, layer_counts) = client
        .push_multi_layer_manifest(
            target,
            layers,
            package_info.manifest_builder_annotated(manifest_annotations)?,
        )
        .await?;
    let size = i64::try_from(data.len()).map_err(|_| {
        ocx_oci::client::error::ClientError::InvalidManifest(format!("manifest size {} exceeds i64::MAX", data.len()))
    })?;
    let digest = ocx_oci::Digest::try_from(sha256).map_err(ocx_oci::client::error::ClientError::internal)?;
    Ok(StagedManifest {
        digest,
        size,
        layer_counts,
        manifest,
    })
}

/// Merges `platform` into the index of `target`'s tag, then of each of `extra_tags`.
/// Returns the primary index digest and data.
pub(crate) async fn merge_staged(
    client: &ocx_oci::Client,
    target: &ocx_oci::OciIdentifier,
    platform: &ocx_oci::Platform,
    staged: &StagedManifest,
    extra_tags: &[String],
    annotations: &BTreeMap<String, String>,
) -> Result<(ocx_oci::Digest, ocx_oci::ImageIndex)> {
    let sha256 = staged.digest.to_string();
    let primary_tag = target.tag_or_latest().to_string();
    let planned: Vec<String> = std::iter::once(primary_tag.clone())
        .chain(extra_tags.iter().cloned())
        .collect();
    let mut written: Vec<String> = Vec::new();
    // A registry with immutable tags answers 409; report what landed, like a document push does.
    let refused = |tag: &String, written: &[String], error: ocx_oci::client::error::ClientError| -> PackageError {
        if !error.is_tag_conflict() {
            return error.into();
        }
        PackageError::TagConflict {
            primary: *tag == primary_tag,
            tag: tag.clone(),
            tags_written: written.to_vec(),
            tags_not_written: planned.iter().filter(|t| !written.contains(t)).cloned().collect(),
        }
    };
    let primary = client
        .merge_platform_into_index(target, primary_tag.clone(), platform, &sha256, staged.size, annotations)
        .await
        .map_err(|e| refused(&primary_tag, &written, e))?;
    written.push(primary_tag.clone());
    for tag in extra_tags {
        log::debug!("Cascading to {tag}");
        client
            .merge_platform_into_index(target, tag.clone(), platform, &sha256, staged.size, annotations)
            .await
            .map_err(|e| refused(tag, &written, e))?;
        written.push(tag.clone());
    }
    Ok(primary)
}

/// [`stage_manifest`] then [`publish_with_cascade`], for a push with nothing to do between them.
#[expect(
    clippy::too_many_arguments,
    reason = "one push: where it lands, what to publish, which tracks it moves, and what to stamp on every index it writes"
)]
pub async fn push_with_cascade(
    client: &ocx_oci::Client,
    target: &ocx_oci::OciIdentifier,
    package_info: crate::info::Info,
    layers: &[ocx_oci::layer_ref::LayerRef],
    other_versions: BTreeSet<Version>,
    version: &Version,
    keep_tag: bool,
    default: bool,
    annotations: &BTreeMap<String, String>,
    options: &crate::publisher::PublishOptions,
) -> Result<CascadePushOutcome> {
    let manifest_annotations = options.platform_manifest_annotations(target.tag_or_latest());
    let staged = stage_manifest(client, target, &package_info, layers, &manifest_annotations).await?;
    publish_with_cascade(
        client,
        target,
        &package_info.platform,
        &staged,
        other_versions,
        version,
        keep_tag,
        default,
        annotations,
    )
    .await
}

/// Merges a staged platform manifest into its primary tag, then into each cascade tag,
/// most-specific first so a partial failure leaves no gap.
///
/// `keep_tag` adds the digest-named keep tag (`adr_index_indirection.md`
/// Decision E); `default` also aliases a variant onto the un-prefixed track.
#[expect(
    clippy::too_many_arguments,
    reason = "one push: where it lands, what to publish, which tracks it moves, and what to stamp on every index it writes"
)]
pub async fn publish_with_cascade(
    client: &ocx_oci::Client,
    target: &ocx_oci::OciIdentifier,
    platform: &ocx_oci::Platform,
    staged: &StagedManifest,
    other_versions: BTreeSet<Version>,
    version: &Version,
    keep_tag: bool,
    default: bool,
    annotations: &BTreeMap<String, String>,
) -> Result<CascadePushOutcome> {
    let (cascade_tags, _) = resolve_cascade_tags(client, target, version, &other_versions, platform).await?;

    let (manifest_digest, index) = merge_staged(client, target, platform, staged, &cascade_tags, annotations).await?;

    let merged = ocx_oci::Manifest::ImageIndex(index);
    // Outside the `keep_tag` branch: a signing input, needed under `--no-keep-tag` too.
    let platform_digest = ocx_oci::manifest::platform_manifest_digest(&merged, platform);

    let aliases = write_default_variant_aliases(
        client,
        target,
        platform,
        &merged,
        version,
        default,
        Some(&other_versions),
        annotations,
    )
    .await?;

    let keep_tag_written = if keep_tag {
        client.push_keep_tag(target, &merged, platform).await?
    } else {
        None
    };

    Ok(CascadePushOutcome {
        index_digest: manifest_digest,
        cascade_tags,
        keep_tag: keep_tag_written,
        platform_digest,
        aliases,
        layer_counts: staged.layer_counts,
    })
}

/// Re-tags the platform manifest this push landed under the un-prefixed track
/// when `default` is set and the version carries a variant; returns the tags
/// written, bare version first.
///
/// `other_versions` is `None` for a plain push, which aliases the bare version alone.
///
/// # Errors
///
/// Any registry failure resolving the bare track or writing an alias index.
#[expect(
    clippy::too_many_arguments,
    reason = "the manifest this push landed, the tag it landed under, and what the bare track has to clear"
)]
pub(crate) async fn write_default_variant_aliases(
    client: &ocx_oci::Client,
    identifier: &ocx_oci::OciIdentifier,
    platform: &ocx_oci::Platform,
    merged: &ocx_oci::Manifest,
    version: &Version,
    default: bool,
    other_versions: Option<&BTreeSet<Version>>,
    annotations: &BTreeMap<String, String>,
) -> Result<Vec<String>> {
    if !default {
        return Ok(Vec::new());
    }
    if version.variant().is_none() {
        return Ok(Vec::new());
    }
    let Some(entry) = ocx_oci::manifest::platform_manifest_entry(merged, platform) else {
        log::debug!("Skipping default-variant aliases for {identifier}: merged index carries no {platform} entry");
        return Ok(Vec::new());
    };

    // The variant-less version scopes the blocker scan to the bare track, by `Version`'s variant-first order.
    let bare = version.without_variant();
    let mut tags = vec![bare.to_string()];
    if let Some(others) = other_versions {
        let (cascade_tags, _) = resolve_cascade_tags(client, identifier, &bare, others, platform).await?;
        tags.extend(cascade_tags);
    }

    for tag in &tags {
        log::debug!("Aliasing default variant onto {tag}");
        client
            .merge_platform_into_index(
                identifier,
                tag.clone(),
                platform,
                &entry.digest,
                entry.size,
                annotations,
            )
            .await?;
    }
    Ok(tags)
}

/// Whether any blocker carries `platform`.
///
/// Reads the canonical registry, never a mirror: a mirror under-reporting a
/// blocker's platforms would walk `latest` back onto an older release.
async fn has_blocking_platform(
    client: &ocx_oci::Client,
    identifier: &ocx_oci::OciIdentifier,
    blockers: &[Version],
    platform: &ocx_oci::Platform,
) -> Result<bool> {
    for blocker in blockers {
        let blocker_id = identifier.clone_with_tag(blocker.to_string());
        let (_, manifest) = client.fetch_manifest(&blocker_id).await?;
        if ocx_oci::manifest::has_platform(&manifest, platform) {
            return Ok(true);
        }
        log::debug!("Blocker {blocker} lacks platform {platform}, skipping");
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_no_blockers_full_chain() {
        let version_build = Version::new_build(1, 7, 3, "20260216");
        let version_patch = Version::new_patch(1, 7, 3);
        let version_minor = Version::new_minor(1, 7);
        let version_major = Version::new_major(1);

        let (versions, is_latest) = cascade(&version_build, vec![]);
        assert_eq!(
            versions,
            vec![version_build, version_patch, version_minor, version_major]
        );
        assert!(is_latest);
    }

    #[test]
    fn cascade_older_versions_do_not_block() {
        let version_build = Version::new_build(1, 7, 3, "20260216");
        let (_, is_latest) = cascade(
            &version_build,
            vec![
                Version::new_build(1, 7, 3, "20260215"),
                Version::new_patch(1, 7, 2),
                Version::new_minor(1, 6),
                Version::new_major(0),
            ],
        );
        assert!(is_latest);
    }

    #[test]
    fn cascade_blocked_at_build_level() {
        let v = Version::new_build(1, 7, 3, "20260216");
        let (versions, is_latest) = cascade(&v, vec![Version::new_build(1, 7, 3, "20260217")]);
        assert_eq!(versions, vec![v]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_blocked_at_patch_level() {
        let v = Version::new_build(1, 7, 3, "20260216");
        let (versions, is_latest) = cascade(&v, vec![Version::new_patch(1, 7, 4)]);
        assert_eq!(versions, vec![v, Version::new_patch(1, 7, 3)]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_higher_prereleases_do_not_block_stable() {
        let v = Version::new_build(0, 1, 0, "20261023165815");
        let (versions, is_latest) = cascade(
            &v,
            vec![
                Version::new_prerelease(0, 1, 1, "canary"),
                Version::new_prerelease_with_build(0, 1, 1, "canary", "20261023"),
                Version::new_prerelease(1, 0, 0, "rc"),
            ],
        );
        assert_eq!(
            versions,
            vec![
                v,
                Version::new_patch(0, 1, 0),
                Version::new_minor(0, 1),
                Version::new_major(0),
            ]
        );
        assert!(is_latest);
    }

    #[test]
    fn cascade_blocked_at_minor_level() {
        let v = Version::new_build(1, 7, 3, "20260216");
        let (versions, is_latest) = cascade(&v, vec![Version::new_minor(1, 8)]);
        assert_eq!(versions, vec![v, Version::new_patch(1, 7, 3), Version::new_minor(1, 7)]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_blocked_at_major_level() {
        let v = Version::new_build(1, 7, 3, "20260216");
        let (versions, is_latest) = cascade(&v, vec![Version::new_major(2)]);
        assert_eq!(
            versions,
            vec![
                v,
                Version::new_patch(1, 7, 3),
                Version::new_minor(1, 7),
                Version::new_major(1),
            ]
        );
        assert!(!is_latest);
    }

    #[test]
    fn cascade_prerelease_without_build_no_cascade() {
        let v = Version::new_prerelease(1, 7, 3, "beta");
        let (versions, is_latest) = cascade(&v, vec![]);
        assert_eq!(versions, vec![v]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_prerelease_with_build_cascades_to_parent() {
        let v = Version::new_prerelease_with_build(1, 7, 3, "beta", "20260216");
        let parent = Version::new_prerelease(1, 7, 3, "beta");
        let (versions, is_latest) = cascade(&v, vec![]);
        assert_eq!(versions, vec![v, parent]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_prerelease_with_build_blocked() {
        let v = Version::new_prerelease_with_build(1, 7, 3, "beta", "20260216");
        let (versions, is_latest) = cascade(
            &v,
            vec![Version::new_prerelease_with_build(1, 7, 3, "beta", "20260217")],
        );
        assert_eq!(versions, vec![v]);
        assert!(!is_latest);
    }

    #[test]
    fn cascade_prerelease_with_build_not_blocked_by_different_prerelease() {
        let v = Version::new_prerelease_with_build(1, 7, 3, "beta", "20260216");
        let parent = Version::new_prerelease(1, 7, 3, "beta");
        let (versions, _) = cascade(&v, vec![Version::new_prerelease(1, 7, 3, "gamma")]);
        assert_eq!(versions, vec![v, parent]);
    }

    // ── dotted identifiers ──────────────────────────────────────

    fn parsed(texts: &[&str]) -> Vec<Version> {
        texts.iter().map(|text| Version::parse(text).expect(text)).collect()
    }

    /// Every tag `pushed` moves, itself first, with `existing` already published.
    fn moved(pushed: &str, existing: &[&str]) -> Vec<String> {
        let (versions, is_latest) = cascade(&Version::parse(pushed).expect(pushed), parsed(existing));
        let latest = is_latest.then(|| "latest".to_owned());
        versions.iter().map(Version::to_string).chain(latest).collect()
    }

    /// A build is one unit however many dots it has: no push moves another build tag.
    #[test]
    fn cascade_drops_a_dotted_build_as_a_whole() {
        assert_eq!(
            moved("17.0.9_9.1", &[]),
            ["17.0.9_9.1", "17.0.9", "17.0", "17", "latest"]
        );
        assert_eq!(
            moved("17.0.9_9.1", &["17.0.9_9", "17.0.9", "17.0", "17"]),
            ["17.0.9_9.1", "17.0.9", "17.0", "17", "latest"]
        );
        assert_eq!(
            moved("17.0.9_2027.01.02.1", &["17.0.9_2027.01.02"]),
            ["17.0.9_2027.01.02.1", "17.0.9", "17.0", "17", "latest"]
        );
        assert_eq!(
            moved("debug-17.0.9_9.1", &["debug-17.0.9_9"])[..4],
            ["debug-17.0.9_9.1", "debug-17.0.9", "debug-17.0", "debug-17"]
        );
    }

    #[test]
    fn cascade_moves_only_the_dotted_prerelease_of_its_build() {
        assert_eq!(moved("1.0.0-rc.1_9.1", &[]), ["1.0.0-rc.1_9.1", "1.0.0-rc.1"]);
        assert_eq!(
            moved("1.0.0-rc.1_2", &["1.0.0-rc.1_1", "1.0.0-rc.1", "1.0.0-rc"]),
            ["1.0.0-rc.1_2", "1.0.0-rc.1"]
        );
        assert_eq!(moved("1.0.0-rc.1", &[]), ["1.0.0-rc.1"]);
        assert_eq!(moved("1.0.0-rc.1.1", &["1.0.0-rc.1"]), ["1.0.0-rc.1.1"]);
    }

    #[test]
    fn cascade_is_blocked_by_every_newer_build() {
        for (pushed, newer) in [
            ("17.0.9_9", "17.0.9_9.1"),
            ("17.0.9_9.1", "17.0.9_9.2"),
            ("17.0.9_9.9", "17.0.9_9.10"),
            ("17.0.9_9.9", "17.0.9_10"),
            ("17.0.9_8001", "17.0.9_10001"),
            ("17.0.9_b9", "17.0.9_b10"),
            ("17.0.9_10001", "17.0.9_1a"),
            ("17.0.9_20270101120000", "17.0.9_20270102120000"),
            ("1.0.0-rc.1_9", "1.0.0-rc.1_9.1"),
            ("1.0.0-rc.1_9", "1.0.0-rc.1_10"),
        ] {
            assert_eq!(moved(pushed, &[newer]), [pushed], "{newer} is newer");
            assert!(moved(newer, &[pushed]).len() > 1, "{pushed} does not block {newer}");
        }
    }

    /// Neighbours in the order that belong to another pre-release, a zero-padded spelling included.
    #[test]
    fn cascade_of_a_prerelease_ignores_every_other_prerelease() {
        let others = [
            "1.0.0-rc.1.1_99",
            "1.0.0-rc.01_99",
            "1.0.0-rc.2_99",
            "1.0.0-rc.10",
            "1.0.0-rc1_99",
            "1.0.0-rc_99",
            "1.0.0_99",
        ];
        assert_eq!(moved("1.0.0-rc.1_5", &others), ["1.0.0-rc.1_5", "1.0.0-rc.1"]);
    }

    // ── decompose ───────────────────────────────────────────────

    #[test]
    fn decompose_no_blockers() {
        let v = Version::new_build(3, 28, 1, "b1");
        let others = BTreeSet::new();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 3);
        assert_eq!(d.levels[0].target, Version::new_patch(3, 28, 1));
        assert!(d.levels[0].blockers.is_empty());
        assert_eq!(d.levels[1].target, Version::new_minor(3, 28));
        assert!(d.levels[1].blockers.is_empty());
        assert_eq!(d.levels[2].target, Version::new_major(3));
        assert!(d.levels[2].blockers.is_empty());
        assert!(d.latest_eligible);
        assert!(d.latest_blockers.is_empty());
    }

    #[test]
    fn decompose_blocker_at_patch() {
        let v = Version::new_build(3, 28, 1, "b1");
        let blocker = Version::new_build(3, 28, 2, "b1");
        let others: BTreeSet<_> = [blocker.clone()].into();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 3);
        assert_eq!(d.levels[0].target, Version::new_patch(3, 28, 1));
        assert!(d.levels[0].blockers.is_empty()); // 3.28.2_b1 is NOT between self and 3.28.1
        assert_eq!(d.levels[1].target, Version::new_minor(3, 28));
        assert_eq!(d.levels[1].blockers, vec![blocker]); // 3.28.2_b1 IS between 3.28.1 and 3.28
        assert!(d.levels[2].blockers.is_empty());
        assert!(d.latest_eligible);
        assert!(d.latest_blockers.is_empty());
    }

    #[test]
    fn decompose_blockers_at_multiple_levels() {
        let v = Version::new_build(3, 28, 1, "b1");
        let blocker1 = Version::new_build(3, 28, 2, "b1");
        let blocker2 = Version::new_build(3, 29, 0, "b1");
        let others: BTreeSet<_> = [blocker1.clone(), blocker2.clone()].into();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 3);
        assert!(d.levels[0].blockers.is_empty());
        assert_eq!(d.levels[1].blockers, vec![blocker1]);
        assert_eq!(d.levels[2].blockers, vec![blocker2]);
        assert!(d.latest_eligible);
        assert!(d.latest_blockers.is_empty());
    }

    #[test]
    fn decompose_latest_blockers() {
        let v = Version::new_build(3, 28, 1, "b1");
        let higher = Version::new_build(4, 0, 0, "b1");
        let others: BTreeSet<_> = [higher.clone()].into();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 3);
        assert!(d.levels.iter().all(|l| l.blockers.is_empty()));
        assert!(d.latest_eligible);
        assert_eq!(d.latest_blockers, vec![higher]);
    }

    #[test]
    fn decompose_prerelease_with_build() {
        let v = Version::new_prerelease_with_build(1, 0, 0, "beta", "b1");
        let blocker = Version::new_prerelease_with_build(1, 0, 0, "beta", "b2");
        let others: BTreeSet<_> = [blocker.clone()].into();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 1);
        assert_eq!(d.levels[0].target, Version::new_prerelease(1, 0, 0, "beta"));
        assert_eq!(d.levels[0].blockers, vec![blocker]);
        assert!(!d.latest_eligible);
    }

    #[test]
    fn decompose_prerelease_without_build() {
        let v = Version::new_prerelease(1, 0, 0, "beta");
        let other = Version::new_prerelease(1, 0, 0, "gamma");
        let others: BTreeSet<_> = [other].into();
        let d = decompose(&v, &others);

        assert!(d.levels.is_empty());
        assert!(!d.latest_eligible);
    }

    #[test]
    fn decompose_prerelease_rolling_parent_does_not_self_block() {
        // The rolling parent prerelease (1.0.0-beta, build-less) must never appear
        // as a blocker of its own build-tagged child. `Version` Ord sorts a no-build
        // version above an otherwise-equal with-build version, so an unbounded blocker
        // range pulled the parent in and froze the floating tag at the first build.
        let v = Version::new_prerelease_with_build(1, 0, 0, "beta", "b2");
        let parent = Version::new_prerelease(1, 0, 0, "beta");
        let others: BTreeSet<_> = [parent.clone()].into();
        let d = decompose(&v, &others);

        assert_eq!(d.levels.len(), 1);
        assert_eq!(d.levels[0].target, parent);
        assert!(
            d.levels[0].blockers.is_empty(),
            "rolling parent must not block its own cascade, got {:?}",
            d.levels[0].blockers
        );
        assert!(!d.latest_eligible);
    }

    #[test]
    fn cascade_advances_rolling_parent_prerelease() {
        // A second (and every later) build must still advance the floating
        // `<core>-<prerelease>` tag even though it already exists in `others`.
        let v = Version::new_prerelease_with_build(1, 0, 0, "beta", "b2");
        let parent = Version::new_prerelease(1, 0, 0, "beta");
        let others: BTreeSet<_> = [parent.clone()].into();
        let (versions, is_latest) = cascade(&v, others);

        assert_eq!(versions, vec![v, parent]);
        assert!(!is_latest);
    }

    /// The two halves of the decomposition agree about where a version
    /// cascades to, whatever the version set is.
    ///
    /// `decompose_targets` exists so the audit's fold can derive an alias chain
    /// without paying for a blocker scan at every level; the moment it answered
    /// a different chain from the push path's `decompose`, check would expect a
    /// graph no push would ever have written. Composition is what makes that
    /// impossible, and this is the check on the composition.
    #[test]
    fn decompose_targets_is_the_chain_decompose_walks() {
        let versions = [
            "3.28.1_b1",
            "3.28.1",
            "3.28",
            "3",
            "debug-3.28.1_b1",
            "pgo.lto-1.0",
            "1.0.0-beta",
            "1.0.0-beta_b1",
        ];
        let populations: [Vec<Version>; 3] = [
            vec![],
            vec![v("3.28.2_b1"), v("4.0.0_b1")],
            vec![v("debug-3.28.2_b1"), v("1.0.0-beta_b2"), v("3.28.1")],
        ];

        for version in versions.map(v) {
            let targets = decompose_targets(&version);
            for population in &populations {
                let others: BTreeSet<Version> = population.iter().cloned().collect();
                let full = decompose(&version, &others);
                assert_eq!(
                    full.levels.iter().map(|level| &level.target).collect::<Vec<_>>(),
                    targets.targets.iter().collect::<Vec<_>>(),
                    "chain disagreement for {version} against {population:?}"
                );
                assert_eq!(
                    full.latest_eligible, targets.latest_eligible,
                    "latest eligibility disagreement for {version} against {population:?}"
                );
            }
        }
    }

    #[test]
    fn decompose_matches_cascade() {
        let v = Version::new_build(1, 7, 3, "20260216");
        let scenarios: Vec<Vec<Version>> = vec![
            vec![],
            vec![Version::new_build(1, 7, 3, "20260217")],
            vec![Version::new_build(1, 7, 4, "b1")],
            vec![Version::new_build(1, 8, 0, "b1")],
            vec![Version::new_build(2, 0, 0, "b1")],
        ];

        let expected: Vec<(Vec<Version>, bool)> = vec![
            (
                vec![
                    v.clone(),
                    Version::new_patch(1, 7, 3),
                    Version::new_minor(1, 7),
                    Version::new_major(1),
                ],
                true,
            ),
            (vec![v.clone()], false),
            (vec![v.clone(), Version::new_patch(1, 7, 3)], false),
            (
                vec![v.clone(), Version::new_patch(1, 7, 3), Version::new_minor(1, 7)],
                false,
            ),
            (
                vec![
                    v.clone(),
                    Version::new_patch(1, 7, 3),
                    Version::new_minor(1, 7),
                    Version::new_major(1),
                ],
                false,
            ),
        ];

        for (others, expected) in scenarios.into_iter().zip(expected) {
            let result = cascade(&v, others);
            assert_eq!(result, expected);
        }
    }

    // ── Additional algebra tests (Phase 5) ──────────────────────

    #[test]
    fn rolling_tags_in_others_dont_self_block() {
        // Rolling tags (3.28.0, 3.28, 3) should not appear as blockers
        // because they sort below their build-tagged children.
        let v = Version::new_build(3, 28, 0, "b1");
        let others: BTreeSet<_> = [
            Version::new_patch(3, 28, 0),
            Version::new_minor(3, 28),
            Version::new_major(3),
        ]
        .into();
        let d = decompose(&v, &others);
        assert!(d.levels.iter().all(|l| l.blockers.is_empty()));
        assert!(d.latest_blockers.is_empty());
    }

    #[test]
    fn old_version_blocked_by_newer_at_minor() {
        // 3.27.0_b1 should cascade to 3.27.0 and 3.27, but be blocked at 3
        // because 3.28.0_b1 is between 3.27 and 3.
        let v = Version::new_build(3, 27, 0, "b1");
        let others: BTreeSet<_> = [Version::new_build(3, 28, 0, "b1")].into();
        let (versions, is_latest) = cascade(&v, others);
        assert_eq!(
            versions,
            vec![v, Version::new_patch(3, 27, 0), Version::new_minor(3, 27)]
        );
        assert!(!is_latest);
    }

    #[test]
    fn self_in_others_doesnt_self_block() {
        // The version itself in `others` should not block because
        // Excluded bound prevents self-matching.
        let v = Version::new_build(3, 28, 0, "b1");
        let others: BTreeSet<_> = [v.clone()].into();
        let d = decompose(&v, &others);
        assert!(d.levels.iter().all(|l| l.blockers.is_empty()));
        assert!(d.latest_blockers.is_empty());
    }

    #[test]
    fn patch_without_build_cascades() {
        // A bare patch version like 3.28.1 cascades to 3.28, 3, latest.
        let v = Version::new_patch(3, 28, 1);
        let (versions, is_latest) = cascade(&v, vec![]);
        assert_eq!(versions, vec![v, Version::new_minor(3, 28), Version::new_major(3)]);
        assert!(is_latest);
    }

    #[test]
    fn minor_version_cascades() {
        // A bare minor version like 3.28 cascades to 3, latest.
        let v = Version::new_minor(3, 28);
        let (versions, is_latest) = cascade(&v, vec![]);
        assert_eq!(versions, vec![v, Version::new_major(3)]);
        assert!(is_latest);
    }

    // ── Orchestration tests (Phase 2) ───────────────────────────

    mod orchestration {
        use super::*;
        use ocx_oci::client::test_transport::StubTransportData;

        fn test_client(data: &StubTransportData) -> ocx_oci::Client {
            use ocx_oci::client::test_transport::StubTransport;
            ocx_oci::Client::with_transport(Box::new(StubTransport::new(data.clone())))
        }

        fn test_identifier() -> ocx_oci::OciIdentifier {
            ocx_oci::OciIdentifier::from_parts("test/pkg", "example.com")
        }

        fn platform(s: &str) -> ocx_oci::Platform {
            s.parse().unwrap()
        }

        /// Seed an image index manifest for a tag in the stub transport.
        fn seed_index(data: &StubTransportData, tag: &str, platforms: &[&str]) {
            let id = test_identifier().clone_with_tag(tag);
            let manifests: Vec<ocx_oci::ImageIndexEntry> = platforms
                .iter()
                .map(|p| {
                    let plat: ocx_oci::Platform = p.parse().unwrap();
                    let native: ocx_oci::native::Platform = plat.into();
                    ocx_oci::ImageIndexEntry {
                        media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                        digest: format!("sha256:fake_{tag}_{p}"),
                        size: 100,
                        platform: Some(native),
                        artifact_type: None,
                        annotations: None,
                    }
                })
                .collect();
            let index = ocx_oci::Manifest::ImageIndex(ocx_oci::ImageIndex {
                schema_version: 2,
                media_type: None,
                artifact_type: None,
                manifests,
                annotations: None,
            });
            let manifest_data = serde_json::to_vec(&index).unwrap();
            let digest = ocx_oci::Algorithm::Sha256.hash(&manifest_data).to_string();
            data.write()
                .manifests
                .insert(id.canonical_reference().to_string(), (manifest_data, digest));
        }

        /// Seeds an index under an explicit reference string, so a test can
        /// give the mirror host and the canonical host *different* answers.
        fn seed_index_at(data: &StubTransportData, reference: &str, platforms: &[&str]) {
            let manifests: Vec<ocx_oci::ImageIndexEntry> = platforms
                .iter()
                .map(|p| {
                    let plat: ocx_oci::Platform = p.parse().unwrap();
                    ocx_oci::ImageIndexEntry {
                        media_type: "application/vnd.oci.image.manifest.v1+json".to_string(),
                        digest: format!("sha256:fake_{p}"),
                        size: 100,
                        platform: Some(plat.into()),
                        artifact_type: None,
                        annotations: None,
                    }
                })
                .collect();
            let index = ocx_oci::Manifest::ImageIndex(ocx_oci::ImageIndex {
                schema_version: 2,
                media_type: None,
                artifact_type: None,
                manifests,
                annotations: None,
            });
            let manifest_data = serde_json::to_vec(&index).unwrap();
            let digest = ocx_oci::Algorithm::Sha256.hash(&manifest_data).to_string();
            data.write()
                .manifests
                .insert(reference.to_string(), (manifest_data, digest));
        }

        /// The blocker probe decides whether a rolling tag at the **canonical**
        /// registry moves, so it must read the canonical registry — Invariant #5.
        ///
        /// The two hosts are seeded with *different* answers, which is what makes
        /// this discriminate: the mirror under-reports the platform (the cheap
        /// half of the attack — the mirror never has to fail), the canonical host
        /// carries it. A mirrored read therefore reports "nothing blocks" and
        /// walks the rolling tag backwards onto the older release; a canonical
        /// read blocks. Asserting only that the mirror 404s would pass for a
        /// mirrored implementation too, via the conservative `Err` arm.
        #[tokio::test]
        async fn the_blocker_probe_reads_the_canonical_registry_not_a_mirror() {
            let data = StubTransportData::new();
            let blocker = Version::new_build(3, 28, 1, "b1");
            let identifier = test_identifier().clone_with_tag(blocker.to_string());
            let mirrored = test_client(&data).with_test_mirror("example.com", "mirror.invalid", "upstream");

            let mirror_reference = mirrored
                .read_reference(&identifier, ocx_oci::client::ReadAddressing::Mirrored)
                .to_string();
            let canonical_reference = identifier.canonical_reference().to_string();
            assert_ne!(
                mirror_reference, canonical_reference,
                "the fixture only discriminates while the two hosts differ"
            );

            // The mirror omits the platform; the canonical registry carries it.
            seed_index_at(&data, &mirror_reference, &["linux/arm64"]);
            seed_index_at(&data, &canonical_reference, &["linux/amd64"]);

            let blocked = has_blocking_platform(
                &mirrored,
                &test_identifier(),
                std::slice::from_ref(&blocker),
                &platform("linux/amd64"),
            )
            .await
            .expect("the canonical registry is seeded, so the probe resolves");

            assert!(
                blocked,
                "the probe must see the canonical registry's platform list; a mirror that merely \
                 under-reports would report 'nothing blocks' and move the rolling tag backwards"
            );
            let auth_hosts: Vec<String> = data
                .read()
                .auth_calls
                .iter()
                .map(|(registry, _)| registry.clone())
                .collect();
            assert!(
                auth_hosts.iter().all(|host| host == "example.com"),
                "a canonical read authenticates against the canonical host, got {auth_hosts:?}"
            );
        }

        // ── has_blocking_platform ───────────────────────────────

        #[tokio::test]
        async fn empty_blockers_returns_clear() {
            let data = StubTransportData::new();
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[], &platform("linux/amd64")).await;
            assert!(!result.unwrap());
        }

        #[tokio::test]
        async fn blocker_with_matching_platform_blocks() {
            let data = StubTransportData::new();
            let blocker = Version::new_build(3, 28, 1, "b1");
            seed_index(&data, &blocker.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[blocker], &platform("linux/amd64")).await;
            assert!(result.unwrap());
        }

        #[tokio::test]
        async fn blocker_without_matching_platform_passes() {
            let data = StubTransportData::new();
            let blocker = Version::new_build(3, 28, 1, "b1");
            seed_index(&data, &blocker.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[blocker], &platform("linux/arm64")).await;
            assert!(!result.unwrap());
        }

        #[tokio::test]
        async fn blocker_manifest_fetch_error_returns_err() {
            let data = StubTransportData::new();
            // No manifest seeded for this blocker — fetch will fail.
            let blocker = Version::new_build(3, 28, 1, "b1");
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[blocker], &platform("linux/amd64")).await;
            assert!(result.is_err());
        }

        #[tokio::test]
        async fn first_blocker_lacks_platform_second_has_it() {
            let data = StubTransportData::new();
            let b1 = Version::new_build(3, 28, 1, "b1");
            let b2 = Version::new_build(3, 28, 2, "b1");
            seed_index(&data, &b1.to_string(), &["linux/arm64"]);
            seed_index(&data, &b2.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[b1, b2], &platform("linux/amd64")).await;
            assert!(result.unwrap());
        }

        #[tokio::test]
        async fn all_blockers_lack_platform() {
            let data = StubTransportData::new();
            let b1 = Version::new_build(3, 28, 1, "b1");
            let b2 = Version::new_build(3, 28, 2, "b1");
            seed_index(&data, &b1.to_string(), &["linux/arm64"]);
            seed_index(&data, &b2.to_string(), &["linux/arm64"]);
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[b1, b2], &platform("linux/amd64")).await;
            assert!(!result.unwrap());
        }

        #[tokio::test]
        async fn blocker_is_image_manifest_not_index() {
            // A plain ImageManifest has no platform info → has_platform returns false.
            let data = StubTransportData::new();
            let blocker = Version::new_build(3, 28, 1, "b1");
            let id = test_identifier().clone_with_tag(blocker.to_string());
            let manifest = ocx_oci::Manifest::Image(ocx_oci::ImageManifest::default());
            let manifest_data = serde_json::to_vec(&manifest).unwrap();
            let digest = ocx_oci::Algorithm::Sha256.hash(&manifest_data).to_string();
            data.write()
                .manifests
                .insert(id.canonical_reference().to_string(), (manifest_data, digest));
            let client = test_client(&data);
            let result = has_blocking_platform(&client, &test_identifier(), &[blocker], &platform("linux/amd64")).await;
            assert!(!result.unwrap());
        }

        /// A tag-immutable registry answers 409 on a cascade tag: the error lists what landed.
        #[tokio::test]
        async fn a_refused_cascade_tag_lists_written_and_unwritten_tags() {
            let data = StubTransportData::new();
            let conflict = ocx_oci::native::oci_client::errors::OciDistributionError::ServerError {
                code: 409,
                url: "http://registry.test/v2/test/manifests/3.28".to_string(),
                message: String::new(),
            };
            data.write().push_results = vec![
                Ok("sha256:ok".to_string()),
                Err(ocx_oci::client::error::ClientError::Registry(Box::new(conflict))),
            ];
            let client = test_client(&data);
            let staged = StagedManifest {
                digest: ocx_oci::Algorithm::Sha256.hash(b"m"),
                size: 1,
                layer_counts: Default::default(),
                manifest: Default::default(),
            };
            let tags = vec!["3.28".to_string(), "3".to_string()];
            let error = merge_staged(
                &client,
                &test_identifier().clone_with_tag("3.28.1"),
                &platform("linux/amd64"),
                &staged,
                &tags,
                &BTreeMap::new(),
            )
            .await
            .unwrap_err();
            let PackageError::TagConflict {
                tag,
                tags_written,
                tags_not_written,
                primary,
            } = &error
            else {
                panic!("expected TagConflict, got {error:?}");
            };
            assert_eq!(tag, "3.28");
            assert!(!primary);
            assert_eq!(tags_written, &["3.28.1".to_string()]);
            assert_eq!(tags_not_written, &tags);
        }

        // ── resolve_cascade_tags ────────────────────────────────

        #[tokio::test]
        async fn no_blockers_full_cascade_with_latest() {
            let data = StubTransportData::new();
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others = BTreeSet::new();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["3.28.0", "3.28", "3", "latest"]);
            assert!(is_latest);
        }

        #[tokio::test]
        async fn blocker_at_minor_lacks_platform_cascade_continues() {
            let data = StubTransportData::new();
            // 3.28.1_b1 exists but only for arm64 — should not block amd64 cascade.
            let blocker = Version::new_build(3, 28, 1, "b1");
            seed_index(&data, &blocker.to_string(), &["linux/arm64"]);
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others: BTreeSet<_> = [blocker].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert!(
                tags.contains(&"3.28".to_string()),
                "3.28 should be in cascade: {tags:?}"
            );
            assert!(tags.contains(&"3".to_string()));
            assert!(is_latest);
        }

        #[tokio::test]
        async fn blocker_at_minor_has_platform_cascade_stops() {
            let data = StubTransportData::new();
            let blocker = Version::new_build(3, 28, 1, "b1");
            seed_index(&data, &blocker.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others: BTreeSet<_> = [blocker].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["3.28.0"]);
            assert!(!is_latest);
        }

        #[tokio::test]
        async fn latest_blocked_by_higher_version_with_platform() {
            let data = StubTransportData::new();
            let higher = Version::new_build(4, 0, 0, "b1");
            seed_index(&data, &higher.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others: BTreeSet<_> = [higher].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["3.28.0", "3.28", "3"]);
            assert!(!is_latest);
        }

        #[tokio::test]
        async fn error_on_blocker_stops_cascade_with_warning() {
            let data = StubTransportData::new();
            // Blocker 3.28.1_b1 has no manifest seeded — fetch will error.
            let blocker = Version::new_build(3, 28, 1, "b1");
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others: BTreeSet<_> = [blocker].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            // Cascade stops at 3.28.0 because minor-level blocker errored.
            assert_eq!(tags, vec!["3.28.0"]);
            assert!(!is_latest);
        }

        #[tokio::test]
        async fn error_on_latest_blocker_skips_latest() {
            let data = StubTransportData::new();
            // All levels clear, but latest blocker 4.0.0_b1 has no manifest.
            let higher = Version::new_build(4, 0, 0, "b1");
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others: BTreeSet<_> = [higher].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["3.28.0", "3.28", "3"]);
            assert!(!is_latest);
        }

        // ── Variant-aware resolve_cascade_tags ────────────────────

        #[tokio::test]
        async fn variant_no_blockers_full_cascade_with_variant_terminal() {
            let data = StubTransportData::new();
            let client = test_client(&data);
            let v = Version::parse("debug-3.28.0_b1").unwrap();
            let others = BTreeSet::new();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["debug-3.28.0", "debug-3.28", "debug-3", "debug"]);
            assert!(is_latest);
        }

        #[tokio::test]
        async fn variant_cross_variant_blocker_does_not_block() {
            let data = StubTransportData::new();
            let cross_variant = Version::parse("pgo-3.29.0_b1").unwrap();
            seed_index(&data, &cross_variant.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let v = Version::parse("debug-3.28.0_b1").unwrap();
            let others: BTreeSet<_> = [cross_variant].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["debug-3.28.0", "debug-3.28", "debug-3", "debug"]);
            assert!(is_latest);
        }

        #[tokio::test]
        async fn variant_same_variant_blocker_blocks() {
            let data = StubTransportData::new();
            let blocker = Version::parse("debug-3.28.1_b1").unwrap();
            seed_index(&data, &blocker.to_string(), &["linux/amd64"]);
            let client = test_client(&data);
            let v = Version::parse("debug-3.28.0_b1").unwrap();
            let others: BTreeSet<_> = [blocker].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["debug-3.28.0"]);
            assert!(!is_latest);
        }

        #[tokio::test]
        async fn variant_same_variant_blocker_different_platform_passes() {
            let data = StubTransportData::new();
            let blocker = Version::parse("debug-3.28.1_b1").unwrap();
            seed_index(&data, &blocker.to_string(), &["linux/arm64"]);
            let client = test_client(&data);
            let v = Version::parse("debug-3.28.0_b1").unwrap();
            let others: BTreeSet<_> = [blocker].into();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert!(tags.contains(&"debug-3.28".to_string()));
            assert!(tags.contains(&"debug-3".to_string()));
            assert!(tags.contains(&"debug".to_string()));
            assert!(is_latest);
        }

        #[tokio::test]
        async fn non_variant_terminal_unchanged() {
            let data = StubTransportData::new();
            let client = test_client(&data);
            let v = Version::new_build(3, 28, 0, "b1");
            let others = BTreeSet::new();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert!(tags.contains(&"latest".to_string()));
            assert!(!tags.contains(&"debug".to_string()));
            assert!(is_latest);
        }

        #[tokio::test]
        async fn dotted_variant_terminal() {
            let data = StubTransportData::new();
            let client = test_client(&data);
            let v = Version::parse("pgo.lto-3.28.0_b1").unwrap();
            let others = BTreeSet::new();
            let (tags, is_latest) =
                resolve_cascade_tags(&client, &test_identifier(), &v, &others, &platform("linux/amd64"))
                    .await
                    .unwrap();
            assert_eq!(tags, vec!["pgo.lto-3.28.0", "pgo.lto-3.28", "pgo.lto-3", "pgo.lto"]);
            assert!(is_latest);
        }

        // ── push_with_cascade keep-tag gating ────────────────

        fn test_info(tag: &str, platform_str: &str) -> (ocx_oci::OciIdentifier, crate::info::Info) {
            use crate::metadata::{
                Entrypoints, Metadata,
                bundle::{self, Bundle},
                dependency, env as metadata_env,
            };
            let metadata = Metadata::Bundle(Bundle {
                version: bundle::Version::V1,
                strip_components: None,
                env: metadata_env::Env::default(),
                dependencies: dependency::Dependencies::default(),
                entrypoints: Entrypoints::default(),
                binaries: None,
                integrations: Default::default(),
            });
            (
                test_identifier().clone_with_tag(tag),
                crate::info::Info {
                    metadata,
                    platform: platform(platform_str),
                },
            )
        }

        #[tokio::test]
        async fn keep_tag_true_tags_only_the_pushed_platform() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            // Pre-existing arm64 entry on the "3" cascade target — must never
            // get retro-tagged by this push (only linux/amd64 was pushed).
            seed_index(&data, "3", &["linux/arm64"]);

            let (target, info) = test_info("3.28.1", "linux/amd64");
            let version = Version::new_patch(3, 28, 1);

            let outcome = push_with_cascade(
                &client,
                &target,
                info,
                &[],
                BTreeSet::new(),
                &version,
                true,
                false,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");
            let keep_tag_written = outcome.keep_tag;

            let inner = data.read();
            let keep_tags: Vec<&String> = inner
                .manifests
                .keys()
                .filter(|key| key.contains(":__ocx.keep."))
                .collect();
            assert_eq!(
                keep_tags.len(),
                1,
                "exactly one keep tag must be pushed, for the platform this call pushed: {keep_tags:?}"
            );
            let reported = keep_tag_written.expect("the cascade push must report the keep tag it wrote");
            assert!(
                keep_tags[0].ends_with(&format!(":{reported}")),
                "the reported tag must be the one on the wire: reported {reported}, wire {keep_tags:?}"
            );
        }

        #[tokio::test]
        async fn keep_tag_false_pushes_no_extra_tag() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            let (target, info) = test_info("3.28.1", "linux/amd64");
            let version = Version::new_patch(3, 28, 1);

            let outcome = push_with_cascade(
                &client,
                &target,
                info,
                &[],
                BTreeSet::new(),
                &version,
                false,
                false,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert_eq!(outcome.keep_tag, None, "keep_tag=false must report no tag");
            // The independence claim, at the seam that could break it: the
            // platform digest is looked up outside the `keep_tag` branch, so
            // `--no-keep-tag` still reports it. Deriving it from the keep tag
            // would make this `None`.
            let platform_digest = outcome
                .platform_digest
                .expect("the platform digest must be reported with keep tagging off");
            assert_ne!(
                platform_digest, outcome.index_digest,
                "the platform manifest digest must not be the index digest"
            );
            let inner = data.read();
            assert!(
                inner.manifests.keys().all(|key| !key.contains(":__ocx.keep.")),
                "keep_tag=false must not push the extra tag: {:?}",
                inner.manifests.keys().collect::<Vec<_>>()
            );
        }

        // ── push_with_cascade default-variant aliasing ───────

        /// The tags this push wrote, in no particular order. A leaf manifest is
        /// pushed to a digest reference and is deliberately excluded — the
        /// caller counts those separately.
        fn written_tags(data: &StubTransportData) -> Vec<String> {
            let inner = data.read();
            inner
                .manifests
                .keys()
                .filter(|key| !key.contains('@'))
                .filter_map(|key| key.rsplit_once(':').map(|(_, tag)| tag.to_string()))
                .collect()
        }

        /// How many leaf manifests this push uploaded. Every index write goes
        /// to a tag; only `push_multi_layer_manifest` addresses a digest.
        fn manifest_uploads(data: &StubTransportData) -> usize {
            let inner = data.read();
            inner.manifests.keys().filter(|key| key.contains('@')).count()
        }

        #[tokio::test]
        async fn default_variant_aliases_the_bare_track_with_one_manifest_upload() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("full-1.2.3"),
                test_info("full-1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::new(),
                &v("full-1.2.3"),
                false,
                true,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert_eq!(
                outcome.aliases,
                vec!["1.2.3", "1.2", "1", "latest"],
                "the bare track is the variant's own cascade with the prefix stripped"
            );
            let mut tags = written_tags(&data);
            tags.sort();
            assert_eq!(
                tags,
                vec![
                    "1",
                    "1.2",
                    "1.2.3",
                    "full",
                    "full-1",
                    "full-1.2",
                    "full-1.2.3",
                    "latest"
                ],
                "both tag sets must be on the wire"
            );
            // The whole point of the feature: eight tags, one upload. A second
            // `push --identifier` would make this two.
            assert_eq!(
                manifest_uploads(&data),
                1,
                "aliasing must re-tag the manifest this push already produced, never upload a second one"
            );
            // The map-based helper above cannot witness a second upload of the
            // SAME digest (idempotent key); the monotonic counter can.
            assert_eq!(
                data.read().digest_manifest_writes,
                1,
                "exactly one leaf-manifest upload, counted rather than deduped by digest key"
            );
        }

        #[tokio::test]
        async fn default_on_a_variant_less_version_writes_no_alias() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            // The CLI refuses `--default` on a variant-less tag (exit 64); this
            // is the library no-op that backs that refusal. A version with no
            // variant has no default track to alias onto.
            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("1.2.3"),
                test_info("1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::new(),
                &v("1.2.3"),
                false,
                true,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert!(
                outcome.aliases.is_empty(),
                "a variant-less version aliases nothing even with default set: {:?}",
                outcome.aliases
            );
            // The variant track *is* the bare track here, so a leaked self-alias
            // would re-tag `1.2.3` and its rolling tags a second time. The
            // `manifests` map is keyed on the tag and would swallow that, so the
            // discriminating proof is the write COUNT against the distinct-tag
            // count: every tag written exactly once.
            let mut written = written_tags(&data);
            written.sort();
            assert_eq!(
                written,
                vec!["1", "1.2", "1.2.3", "latest"],
                "the version's own cascade tags: {:?}",
                written
            );
            assert_eq!(
                data.read().tag_manifest_writes,
                written.len(),
                "each cascade tag must be written exactly once — a self-alias would re-write them: \
                 {} writes for {} distinct tags",
                data.read().tag_manifest_writes,
                written.len()
            );
        }

        #[tokio::test]
        async fn without_the_flag_a_variant_push_leaves_the_bare_track_alone() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("full-1.2.3"),
                test_info("full-1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::new(),
                &v("full-1.2.3"),
                false,
                false,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert!(outcome.aliases.is_empty(), "no flag, no aliases: {:?}", outcome.aliases);
            assert!(
                written_tags(&data).iter().all(|tag| tag.starts_with("full")),
                "no bare-track tag may appear: {:?}",
                written_tags(&data)
            );
        }

        #[tokio::test]
        async fn without_the_flag_a_variant_less_push_writes_no_self_alias() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            let client = test_client(&data);

            // The flag is off, so nothing is aliased even though this version
            // carries no variant — the `!default` early return handles it
            // before the variant is ever inspected.
            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("1.2.3"),
                test_info("1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::new(),
                &v("1.2.3"),
                false,
                false,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert!(
                outcome.aliases.is_empty(),
                "an absent flag must not read as a match: {:?}",
                outcome.aliases
            );
        }

        #[tokio::test]
        async fn a_newer_bare_version_blocks_the_aliased_latest() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            seed_index(&data, "2.0.0", &["linux/amd64"]);
            let client = test_client(&data);

            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("full-1.2.3"),
                test_info("full-1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::from([v("2.0.0")]),
                &v("full-1.2.3"),
                false,
                true,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert_eq!(
                outcome.aliases,
                vec!["1.2.3", "1.2", "1"],
                "a published bare 2.0.0 must keep this push off `latest`"
            );
            // The variant's own track is judged against its own blockers and is
            // untouched by the bare release.
            assert_eq!(outcome.cascade_tags, vec!["full-1.2", "full-1", "full"]);
        }

        #[tokio::test]
        async fn a_newer_other_variant_does_not_block_the_aliased_latest() {
            let data = StubTransportData::new();
            data.write().capture_pushes = true;
            // Seeded carrying the very platform being pushed: what keeps it
            // from blocking is the track it is on, not its absence.
            seed_index(&data, "slim-2.0.0", &["linux/amd64"]);
            let client = test_client(&data);

            let outcome = push_with_cascade(
                &client,
                &test_identifier().clone_with_tag("full-1.2.3"),
                test_info("full-1.2.3", "linux/amd64").1,
                &[],
                BTreeSet::from([v("slim-2.0.0")]),
                &v("full-1.2.3"),
                false,
                true,
                &BTreeMap::new(),
                &crate::publisher::PublishOptions::default(),
            )
            .await
            .expect("cascade push succeeds");

            assert_eq!(
                outcome.aliases,
                vec!["1.2.3", "1.2", "1", "latest"],
                "a newer version on a different variant track has no say over the bare `latest`"
            );
        }
    }

    // ── Variant cascade algebra tests ─────────────────────────────

    /// Helper to parse a variant version string.
    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("Failed to parse version: {s}"))
    }

    // ── cascade() with variant versions, no blockers ──────────────

    #[test]
    fn variant_cascade_no_blockers_build_tagged() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![]);
        assert_eq!(
            versions,
            vec![v("debug-3.28.1_b1"), v("debug-3.28.1"), v("debug-3.28"), v("debug-3")]
        );
        assert!(is_latest);
    }

    #[test]
    fn variant_cascade_no_blockers_patch() {
        let version = v("debug-3.28.1");
        let (versions, is_latest) = cascade(&version, vec![]);
        assert_eq!(versions, vec![v("debug-3.28.1"), v("debug-3.28"), v("debug-3")]);
        assert!(is_latest);
    }

    #[test]
    fn variant_cascade_no_blockers_minor() {
        let version = v("debug-3.28");
        let (versions, is_latest) = cascade(&version, vec![]);
        assert_eq!(versions, vec![v("debug-3.28"), v("debug-3")]);
        assert!(is_latest);
    }

    #[test]
    fn variant_cascade_dotted_name() {
        let version = v("pgo.lto-1.0.0_b1");
        let (versions, is_latest) = cascade(&version, vec![]);
        assert_eq!(
            versions,
            vec![
                v("pgo.lto-1.0.0_b1"),
                v("pgo.lto-1.0.0"),
                v("pgo.lto-1.0"),
                v("pgo.lto-1")
            ]
        );
        assert!(is_latest);
    }

    // ── Same-variant blocking ─────────────────────────────────────

    #[test]
    fn variant_cascade_blocked_at_build() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![v("debug-3.28.1_b2")]);
        assert_eq!(versions, vec![v("debug-3.28.1_b1")]);
        assert!(!is_latest);
    }

    #[test]
    fn variant_cascade_blocked_at_minor() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![v("debug-3.28.2_b1")]);
        assert_eq!(versions, vec![v("debug-3.28.1_b1"), v("debug-3.28.1")]);
        assert!(!is_latest);
    }

    #[test]
    fn variant_cascade_blocked_at_major() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![v("debug-3.29.0_b1")]);
        assert_eq!(versions, vec![v("debug-3.28.1_b1"), v("debug-3.28.1"), v("debug-3.28")]);
        assert!(!is_latest);
    }

    #[test]
    fn variant_cascade_blocked_at_latest() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![v("debug-4.0.0_b1")]);
        assert_eq!(
            versions,
            vec![v("debug-3.28.1_b1"), v("debug-3.28.1"), v("debug-3.28"), v("debug-3")]
        );
        assert!(!is_latest);
    }

    // ── Cross-variant non-blocking ────────────────────────────────

    #[test]
    fn variant_not_blocked_by_different_variant() {
        let version = v("debug-3.28.1_b1");
        let (_, is_latest) = cascade(&version, vec![v("pgo-3.29.0_b1")]);
        assert!(is_latest, "pgo variant should not block debug cascade");
    }

    #[test]
    fn variant_not_blocked_by_default_variant() {
        let version = v("debug-3.28.1_b1");
        let (_, is_latest) = cascade(&version, vec![Version::new_build(3, 29, 0, "b1")]);
        assert!(is_latest, "default (None) variant should not block debug cascade");
    }

    #[test]
    fn default_not_blocked_by_variant() {
        let version = Version::new_build(3, 28, 1, "b1");
        let (_, is_latest) = cascade(&version, vec![v("debug-3.29.0_b1")]);
        assert!(is_latest, "debug variant should not block default cascade");
    }

    #[test]
    fn default_not_blocked_by_multiple_variants() {
        let version = Version::new_build(3, 28, 1, "b1");
        let (_, is_latest) = cascade(&version, vec![v("debug-4.0.0_b1"), v("pgo-5.0.0_b1")]);
        assert!(is_latest, "multiple variant versions should not block default");
    }

    #[test]
    fn variant_same_variant_blocks_cross_variant_doesnt() {
        let version = v("debug-3.28.1_b1");
        let (versions, is_latest) = cascade(&version, vec![v("debug-3.28.2_b1"), v("pgo-3.29.0_b1")]);
        // Blocked by debug-3.28.2_b1 at minor level; pgo-3.29.0_b1 is irrelevant
        assert_eq!(versions, vec![v("debug-3.28.1_b1"), v("debug-3.28.1")]);
        assert!(!is_latest);
    }

    // ── Mixed variant sets ────────────────────────────────────────

    #[test]
    fn variant_mixed_set_older_same_variant_doesnt_block() {
        let version = v("debug-3.28.1_b1");
        let (_, is_latest) = cascade(
            &version,
            vec![
                v("debug-3.27.0_b1"),
                v("pgo-3.29.0_b1"),
                Version::new_build(3, 30, 0, "b1"),
            ],
        );
        assert!(is_latest, "older debug + cross-variant versions should not block");
    }

    #[test]
    fn variant_mixed_set_newer_same_variant_blocks() {
        let version = v("debug-3.28.1_b1");
        let (versions, _) = cascade(
            &version,
            vec![v("debug-3.28.2_b1"), v("debug-3.27.0_b1"), v("pgo-3.28.0_b1")],
        );
        // Blocked by debug-3.28.2_b1 at minor level
        assert_eq!(versions, vec![v("debug-3.28.1_b1"), v("debug-3.28.1")]);
    }

    // ── Prerelease variant isolation ──────────────────────────────

    #[test]
    fn variant_prerelease_not_blocked_by_different_variant() {
        let version = v("debug-1.0.0-beta_b1");
        let parent = v("debug-1.0.0-beta");
        let (versions, _) = cascade(&version, vec![v("pgo-1.0.0-beta_b2")]);
        assert_eq!(versions, vec![version, parent], "pgo prerelease should not block debug");
    }

    #[test]
    fn variant_prerelease_blocked_by_same_variant() {
        let version = v("debug-1.0.0-beta_b1");
        let (versions, _) = cascade(&version, vec![v("debug-1.0.0-beta_b2")]);
        assert_eq!(versions, vec![version], "same variant prerelease should block");
    }

    #[test]
    fn variant_prerelease_without_build_no_cascade() {
        let version = v("debug-1.0.0-beta");
        let (versions, is_latest) = cascade(&version, vec![v("pgo-1.0.0-gamma")]);
        assert_eq!(versions, vec![version]);
        assert!(!is_latest);
    }

    // ── decompose() variant-specific assertions ───────────────────

    #[test]
    fn decompose_variant_latest_blockers_only_same_variant() {
        let version = v("debug-3.28.1_b1");
        let others: BTreeSet<_> = [
            v("debug-4.0.0_b1"),
            v("pgo-5.0.0_b1"),
            Version::new_build(6, 0, 0, "b1"),
        ]
        .into();
        let d = decompose(&version, &others);

        assert!(d.latest_eligible);
        // Only debug-4.0.0_b1 should be a latest_blocker; pgo and default are different tracks
        assert_eq!(d.latest_blockers, vec![v("debug-4.0.0_b1")]);
    }

    #[test]
    fn decompose_variant_level_blockers_only_same_variant() {
        let version = v("debug-3.28.1_b1");
        let others: BTreeSet<_> = [
            v("debug-3.28.2_b1"),
            v("pgo-3.28.3_b1"),
            Version::new_build(3, 28, 4, "b1"),
        ]
        .into();
        let d = decompose(&version, &others);

        // Only debug-3.28.2_b1 should appear as a blocker at the minor level
        assert!(d.levels[0].blockers.is_empty()); // patch level: nothing between debug-3.28.1_b1 and debug-3.28.1
        assert_eq!(d.levels[1].blockers, vec![v("debug-3.28.2_b1")]); // minor level
        assert!(d.levels[2].blockers.is_empty()); // major level
    }

    #[test]
    fn decompose_default_variant_not_affected_by_named_variants() {
        let version = Version::new_build(3, 28, 1, "b1");
        let others: BTreeSet<_> = [v("debug-3.29.0_b1"), v("pgo-4.0.0_b1")].into();
        let d = decompose(&version, &others);

        assert!(d.latest_eligible);
        assert!(
            d.latest_blockers.is_empty(),
            "Named variants should not be latest blockers for default"
        );
        assert!(
            d.levels.iter().all(|l| l.blockers.is_empty()),
            "Named variants should not appear as level blockers for default"
        );
    }
}
