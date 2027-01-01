// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use tokio::task::JoinSet;

use crate::{composer, error::PackageErrorKind, patch::PatchDescriptor, patch::evaluate::PatchPosture};
use ocx_index::{IndexOperation, SelectResult};
use ocx_package::{
    install_info::InstallInfo, metadata::binary::BinaryName, metadata::entrypoint::EntrypointName,
    metadata::env::entry::Entry, metadata::integrations::IntegrationEntry, metadata::visibility::Visibility,
    resolved_package::ResolvedDependency,
};

use super::super::PackageManager;

/// Provenance for one companion overlay entry: the admitting rule glob, the companion,
/// and the digest it resolved to. Descriptive only: overlay membership is decided
/// upstream (`adr_infrastructure_patches.md § The site tier`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchProvenance {
    /// The descriptor rule `match` glob that admitted the companion for the base.
    pub rule_match: String,
    /// The companion identifier whose projection produced this entry.
    pub companion: ocx_oci::PackageRef,
    /// The digest-complete install the companion resolved to. Kept beside the tag because
    /// the snapshot and last sync decide which digest a tag reaches; without it an audit
    /// cannot say which companion bytes composed.
    pub pinned: ocx_oci::PinnedPackageRef,
}

/// The companion-overlay region of a composed entry vector: `patch_start` for
/// `provenance.len()` entries, with the caller's `[env]` and `--env` appended after.
///
/// `index >= patch_start` does not imply membership: `provenance[index - patch_start]`
/// panics once a caller passes any `--env`, so ask [`Self::provenance_for`].
#[derive(Debug, Clone, Copy)]
pub struct PatchOverlay<'a> {
    patch_start: usize,
    provenance: &'a [PatchProvenance],
}

impl<'a> PatchOverlay<'a> {
    /// Views the overlay region of a `resolve_env_with_patch_boundary` (or `..._with_attribution`) result.
    pub fn new(patch_start: usize, provenance: &'a [PatchProvenance]) -> Self {
        Self {
            patch_start,
            provenance,
        }
    }

    /// The [`PatchProvenance`] for the composed entry at `index`, or `None` for entries
    /// before or after the overlay, which must render unattributed.
    pub fn provenance_for(&self, index: usize) -> Option<&'a PatchProvenance> {
        index
            .checked_sub(self.patch_start)
            .and_then(|offset| self.provenance.get(offset))
    }
}

#[cfg(test)]
mod patch_overlay_tests {
    use super::{PatchOverlay, PatchProvenance};
    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};

    fn provenance(rule: &str) -> PatchProvenance {
        let companion = PackageRef::new_registry("companion", "ocx.sh");
        PatchProvenance {
            rule_match: rule.to_string(),
            pinned: PinnedPackageRef::try_from(companion.clone_with_digest(Digest::Sha256("a".repeat(64))))
                .expect("digest present"),
            companion,
        }
    }

    /// The three regions of a composed entry vector, in one assertion set:
    /// package-composed entries before the overlay and caller entries after it
    /// are both unattributed; only the overlay itself carries provenance.
    ///
    /// The trailing region is the regression: `--env` overrides compose after
    /// the overlay, so `index >= patch_start` alone is not the membership test.
    #[test]
    fn provenance_for_covers_only_the_overlay_region() {
        // entries: [0,1] composed | [2,3] overlay | [4] an `--env` override.
        let provenances = vec![provenance("first"), provenance("second")];
        let overlay = PatchOverlay::new(2, &provenances);

        assert!(overlay.provenance_for(0).is_none(), "composed entry has no provenance");
        assert!(overlay.provenance_for(1).is_none(), "composed entry has no provenance");
        assert_eq!(
            overlay.provenance_for(2).map(|p| p.rule_match.as_str()),
            Some("first"),
            "the first overlay entry maps to the first provenance slot"
        );
        assert_eq!(overlay.provenance_for(3).map(|p| p.rule_match.as_str()), Some("second"));
        assert!(
            overlay.provenance_for(4).is_none(),
            "an `--env` override sits past the overlay and is nobody's companion contribution"
        );
    }

    /// No patch tier configured: the overlay is empty and `patch_start` equals
    /// the compose count, so every index — including the caller's own entries
    /// past it — must report unattributed rather than panic.
    #[test]
    fn provenance_for_empty_overlay_attributes_nothing() {
        let overlay = PatchOverlay::new(2, &[]);
        for index in 0..4 {
            assert!(
                overlay.provenance_for(index).is_none(),
                "index {index} must be unattributed with an empty overlay"
            );
        }
    }
}

/// What a companion contributes under one admitted base: provenance-paired env entries plus
/// the claims of what it admitted (`adr_package_integrations.md § Patch companions`).
pub struct CompanionOverlay {
    pub entries: Vec<(Entry, PatchProvenance)>,
    pub claims: AdmittedClaims,
}

/// Whether a companion's one-time projection was emitted, cached per companion identifier.
///
/// The projection lands in the FIRST matching base's overlay; a rule matching N bases
/// would otherwise land the companion N times (duplicate JSON entries, exports, PATH prepends).
enum CompanionOutcome {
    /// Emitted under the first matching base; possibly empty (nothing on this surface, no
    /// integrations), which is still not [`Missing`](Self::Missing).
    Projected,
    /// Not installed, lookup failed, or composition failed. The required-companion check
    /// re-fires on every cache hit for this outcome, so the cache never bypasses it.
    Missing,
}

/// What the first pass of the patch-set build found: the companions each admitted target matched, in admitted
/// order, and the surface each companion composes on.
struct PatchMatches<'a> {
    matched: Vec<(&'a ocx_oci::PinnedPackageRef, Vec<crate::patch::CompanionEntry>)>,
    companion_axes: HashMap<ocx_oci::PackageRef, Visibility>,
    roots: HashSet<ocx_oci::PinnedPackageRef>,
}

/// A companion that cannot be applied, failing the run with `kind`'s code.
fn required_companion_failed(companion: &ocx_oci::PackageRef, kind: PackageErrorKind) -> crate::Error {
    crate::Error::from(PackageErrorKind::RequiredCompanionFailed {
        companion: companion.clone(),
        source: Box::new(kind),
    })
}

/// What the base composition has emitted, for a companion's graft to skip: every admitted package on the axes it
/// was reached through (#306).
fn seed_emitted(
    admitted: &[ocx_oci::PinnedPackageRef],
    roots: &HashSet<ocx_oci::PinnedPackageRef>,
    self_view: bool,
) -> composer::Emitted {
    admitted
        .iter()
        .map(|identifier| {
            let key = identifier.strip_advisory();
            let axes = composer::target_axes(roots.contains(&key), self_view);
            (key, axes)
        })
        .collect()
}

/// Projects each companion of `patches` once, in order, under `paths`, appending to `composition`.
///
/// Its rows land under the first base that matched it, as in the home lane; reserved keys are dropped with their
/// provenance. The packages whose entry-point directory a companion's dependencies put on `PATH` follow the base's
/// in `entrypoint_packages`. Any failure is [`PackageErrorKind::RequiredCompanionFailed`].
async fn project_vendor_overlay(
    patches: &composer::VendorPatchSet,
    store: &ocx_store::file_structure::PackageStore,
    paths: &composer::ComposePaths,
    self_view: bool,
    reserved_warned: &mut HashSet<String>,
    composition: &mut composer::VendorComposition,
) -> crate::Result<()> {
    let mut emitted = patches.emitted.clone();
    let mut projected = vec![false; patches.companions.len()];
    for (_, indices) in &patches.bases {
        for &index in indices {
            if std::mem::replace(&mut projected[index], true) {
                continue;
            }
            let companion = &patches.companions[index];
            // Gated on the surface the base composes on, as `ocx exec` gates a companion.
            let out = composer::compose_companion_on(
                &companion.install,
                store,
                companion.axes,
                composer::integrations_cross(self_view),
                &mut emitted,
                paths,
            )
            .await
            .map_err(|error| required_companion_failed(&companion.identifier, PackageErrorKind::Internal(error)))?;
            let pinned = companion.install.identifier().clone();
            for entry in out.entries {
                if reserved_key_dropped(&entry, reserved_warned) {
                    continue;
                }
                composition.overlay_rows.push(entry);
                composition.overlay_provenance.push(PatchProvenance {
                    rule_match: companion.rule_match.clone(),
                    companion: companion.identifier.clone(),
                    pinned: pinned.clone(),
                });
            }
            composition.companions.push(pinned);
            composition.overlay_packages.extend(out.admitted);
            composition.entrypoint_packages.extend(out.entrypoint_packages);
        }
    }
    Ok(())
}

/// Admitted identifier → the companion contributions emitted under it; a companion
/// matching several bases appears only under the first. Built offline from local state.
pub type SitePatchSet = HashMap<ocx_oci::PinnedPackageRef, CompanionOverlay>;

/// Which CLI tier a caller resolves env for, and what it adds on top of the package-composed
/// set (`.claude/artifacts/adr_patch_env_resolution_uniformity.md`).
///
/// Struct variants only, so every field is named at each call site and a new caller
/// cannot silently omit a contribution.
pub enum EnvScope {
    /// A project (or global) `ocx.toml` is in scope.
    Project {
        /// `no-patches` opt-out repositories (canonical `registry/repository`); an opted-out
        /// base gets no companion overlay unless the tier is system-required.
        no_patches: std::collections::BTreeSet<String>,
        /// Caller entries in application order (project `[env]`, groups in `-g` order, then
        /// `--env`), appended last so constants replace and paths land ahead of package paths.
        env: Vec<Entry>,
        /// The toolchain tree to compose through, or `None` for the digest lane. Its selected
        /// groups are what `ComposePaths::resolve` heals before any link path is emitted; never
        /// narrow them to the default group or re-derive them downstream.
        ///
        /// Boxed: an inline lock makes `Project` dwarf `Package` (`clippy::large_enum_variant`).
        toolchain: Option<Box<crate::composer::ToolchainLinks>>,
    },
    /// No project toolchain in scope (OCI tier, scratch managers, self-update probe): empty
    /// opt-out, and `env` holds only `--env` overrides since the OCI tier reads no `ocx.toml`.
    Package {
        /// The `--env` overrides, in argument order.
        env: Vec<Entry>,
    },
}

impl EnvScope {
    /// The OCI tier with no `--env` overrides; a named constructor, not `Default`, so the
    /// caller still states its tier.
    pub fn package_tier() -> Self {
        EnvScope::Package { env: Vec::new() }
    }

    /// The opt-out set: `Project`'s own, empty for `Package`.
    fn opt_out(&self) -> &std::collections::BTreeSet<String> {
        static EMPTY: std::sync::LazyLock<std::collections::BTreeSet<String>> =
            std::sync::LazyLock::new(std::collections::BTreeSet::new);
        match self {
            EnvScope::Project { no_patches, .. } => no_patches,
            EnvScope::Package { .. } => &EMPTY,
        }
    }

    /// The entries this scope contributes, already in application order.
    fn contributed_env(&self) -> &[Entry] {
        match self {
            EnvScope::Project { env, .. } | EnvScope::Package { env } => env,
        }
    }

    /// The toolchain tree to compose through; always `None` for `Package` (no lock, no tree).
    fn toolchain_links(&self) -> Option<&crate::composer::ToolchainLinks> {
        match self {
            EnvScope::Project { toolchain, .. } => toolchain.as_deref(),
            EnvScope::Package { .. } => None,
        }
    }
}

/// Whether `entry` names a reserved `OCX_*` / `__OCX_*` key and must be dropped,
/// warning once per distinct key.
///
/// A skip, never an error, so an already-published package keeps resolving. Without it a
/// publisher could ship `OCX_CONSENT_NAMESPACES = "*/*"` or a forged `__OCX_ENV_STATE`
/// into the user's shell at the next prompt.
fn reserved_key_dropped(entry: &Entry, warned: &mut HashSet<String>) -> bool {
    if !ocx_env::is_reserved_ocx_key(&entry.key) {
        return false;
    }
    // Once per key, not per contributor: the reconciler recomposes on every prompt.
    if warned.insert(entry.key.clone()) {
        ocx_util::diagnostic_warn!(
            "env var '{}' is in the reserved OCX_*/__OCX_* namespace and was skipped; \
             ocx's own configuration cannot be set from package metadata",
            entry.key
        );
    }
    true
}

/// Emit one `debug` line per project constant that shadows a package constant.
///
/// Never `warn`: shadowing is what project `[env]` is for, so a warning would fire on every
/// `ocx exec` using it. Path entries prepend, so they never shadow.
fn log_project_env_shadowing(composed: &[Entry], project_env: &[Entry]) {
    use ocx_package::metadata::env::modifier::ModifierKind;

    for entry in project_env {
        if entry.kind != ModifierKind::Constant {
            continue;
        }
        if composed
            .iter()
            .any(|existing| existing.key == entry.key && existing.kind == ModifierKind::Constant)
        {
            log::debug!(
                "project env overrides the package-declared constant '{}'; the project value wins",
                entry.key
            );
        }
    }
}

/// GC roots from the site-patch tier: companions and descriptor blobs that must survive
/// collection even when no install symlink reaches them. Built offline by
/// [`PackageManager::resolve_site_patch_roots`].
#[derive(Debug, Clone, Default)]
pub struct SitePatchRoots {
    /// Pinned identifiers for every companion package that should be retained.
    pub companions: Vec<ocx_oci::PinnedPackageRef>,
    /// Every descriptor blob (manifest + layers, all sources) to retain; the registry lets
    /// GC call `BlobStore::path(registry, digest)` without a shard-suffix scan.
    pub descriptors: Vec<(String, ocx_oci::Digest)>,
    /// Per-source descriptor manifest pins, keyed by canonical `registry/repository` (the key
    /// [`PackageManager::build_site_patch_set`] derives). `ocx patch freeze` writes them into
    /// [`PatchSnapshot::descriptors`](crate::patch::PatchSnapshot::descriptors), so a
    /// post-freeze `ocx patch sync` cannot change which companions a frozen build composes.
    pub descriptor_pins: Vec<(String, ocx_oci::Digest)>,
}

/// Which patch-tier pins a [`SitePatchRoots`] resolution reads: the live record under
/// `state/patch-*/`, or that plus an active [`PatchSnapshot`](crate::patch::PatchSnapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchRootScope {
    /// The live record only, for `ocx patch freeze`: reading through a snapshot would
    /// re-freeze its own output instead of live state.
    Recorded,
    /// Record ∪ active snapshot, for GC: compose reads snapshot-first, so record-only roots
    /// collect the companion and descriptor blob a frozen build still composes.
    RecordedAndSnapshot,
}

/// What a [`ChainBlob`] is in OCI terms, so `inspect` can label it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainRole {
    /// The multi-platform image index (only present for multi-platform tags).
    Index,
    /// The platform-selected image manifest.
    Manifest,
    /// The OCX metadata config blob the manifest points at.
    Config,
}

impl std::fmt::Display for ChainRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            ChainRole::Index => "image_index",
            ChainRole::Manifest => "manifest",
            ChainRole::Config => "config",
        };
        f.write_str(text)
    }
}

/// One blob in the resolution chain, with the descriptor context to render it like a layer.
#[derive(Debug, Clone)]
pub struct ChainBlob {
    /// The blob pinned by its own digest.
    pub identifier: ocx_oci::PinnedPackageRef,
    /// What this blob is in the OCI walk.
    pub role: ChainRole,
    /// The blob's media type (descriptor `mediaType`, or the spec default
    /// for the role when the manifest omits it).
    pub media_type: String,
    /// Size in bytes, or `-1` when undeterminable.
    pub size: i64,
}

/// The full resolution output for a single identifier.
///
/// `chain` is walk order: index (if any), manifest, config. Manifest entries are on disk
/// after `resolve`; the config blob is not until `pull::setup_owned` fetches it.
#[derive(Debug, Clone)]
pub struct ResolvedChain {
    /// The platform-selected pinned identifier; keys every storage path (logical identity).
    pub pinned: ocx_oci::PinnedPackageRef,
    /// The physical identifier for content downloads: [`Self::pinned`] for a registry source,
    /// the routed registry for an `index.ocx.sh` source; transport-only, never persisted or
    /// locked. [`NoTransport`] says why there is no location and what a missing layer is
    /// refused with; the name as typed is never dialled.
    pub transport_pinned: Result<ocx_oci::PinnedOciIdentifier, NoTransport>,
    /// Walk-order chain blobs (the config blob is materialized later by the pull pipeline).
    pub chain: Vec<ChainBlob>,
    /// The platform-selected image manifest the pull pipeline extracts; never an index.
    pub final_manifest: ocx_oci::ImageManifest,
    /// The selected platform (`any` for a flat manifest); the candidate-symlink gate uses it
    /// to suppress foreign-platform installs.
    pub platform: ocx_oci::Platform,
}

/// Why a [`ResolvedChain`] has no location to read layers from.
#[derive(Debug, Clone)]
pub enum NoTransport {
    /// A local materialization (`pull_local`): every layer was staged before the chain.
    LocalMaterialization,
    /// A no-resolve policy (`--offline`) found a name in an index-owned registry with no
    /// recorded root. Deferred to the layer that needs the dial: a stored chain needs none.
    UnrecordedLocation { identifier: String, policy: &'static str },
}

impl NoTransport {
    /// The refusal for a layer of `pinned` absent from the layer store.
    pub fn missing_layer(&self, pinned: &ocx_oci::PinnedPackageRef, layer_digest: &ocx_oci::Digest) -> crate::Error {
        match self {
            Self::LocalMaterialization => crate::Error::LayerNotStaged {
                identifier: pinned.to_string(),
                digest: layer_digest.to_string(),
            },
            Self::UnrecordedLocation { identifier, policy } => ocx_index::error::Error::PolicyResolutionBlocked {
                identifier: identifier.clone(),
                policy,
                block: ocx_index::error::PolicyBlock::UnrecordedLocation,
            }
            .into(),
        }
    }
}

impl ResolvedChain {
    /// Walk-order pinned identifiers of every chain blob, for `ReferenceManager::link_blobs`.
    pub fn blobs(&self) -> impl Iterator<Item = &ocx_oci::PinnedPackageRef> {
        self.chain.iter().map(|blob| &blob.identifier)
    }
}

/// Admitted-set claim attribution for the `binaries` / `entrypoints` / `integrations`
/// arrays of `ocx env` / `ocx package env` (`adr_declared_binaries_metadata.md` §4
/// Decision A, `adr_package_integrations.md` § `AdmittedBinaries` → `AdmittedClaims`).
#[derive(Debug, Clone, Default)]
pub struct AdmittedClaims {
    pub binaries: Vec<(ocx_oci::PinnedPackageRef, BinaryName)>,
    pub entrypoints: Vec<(ocx_oci::PinnedPackageRef, EntrypointName)>,
    pub integrations: Vec<(ocx_oci::PinnedPackageRef, IntegrationEntry)>,
    /// Every patch companion composed, once, in overlay order.
    pub companions: Vec<CompanionProjection>,
}

/// One patch companion as composed: the surface it projected on and its resolved dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompanionProjection {
    pub pinned: ocx_oci::PinnedPackageRef,
    pub surface: Visibility,
    pub dependencies: Vec<ResolvedDependency>,
}

/// The physical transport identifier for `pinned`: the index's registry when a source
/// rewrites it, else `pinned`'s own.
///
/// Must go through [`ocx_index::Index::route_to_materialize`], which records the routing
/// pointer, or a lock-pinned `pull`/`exec` re-asks the index site forever; never put that
/// write in [`ocx_index::Index::route`], whose readers must leave no trace. An offline
/// unrecorded location is returned as [`NoTransport::UnrecordedLocation`], not raised.
async fn resolve_transport_pinned(
    index: &ocx_index::Index,
    pinned: &ocx_oci::PinnedPackageRef,
) -> Result<Result<ocx_oci::PinnedOciIdentifier, NoTransport>, PackageErrorKind> {
    match index.route_to_materialize(pinned.as_identifier()).await {
        Ok(routed) => Ok(Ok(routed.at_pin_of(pinned))),
        Err(ocx_index::error::Error::PolicyResolutionBlocked {
            identifier,
            policy,
            block: ocx_index::error::PolicyBlock::UnrecordedLocation,
        }) => Ok(Err(NoTransport::UnrecordedLocation { identifier, policy })),
        Err(error) => Err(PackageErrorKind::Internal(error.into())),
    }
}

impl PackageManager {
    /// Resolves an identifier through the index (tag → digest, platform matching) to its
    /// pinned identifier and the blob chain behind it.
    pub async fn resolve(
        &self,
        package: &ocx_oci::PackageRef,
        platform: ocx_oci::Platform,
    ) -> Result<ResolvedChain, PackageErrorKind> {
        // `fetch_manifest` writes through, so every digest in `chain` is backed by an on-disk blob.
        let (top_pinned, top_manifest) =
            super::common::resolve_top_manifest(self.index(), package, IndexOperation::Resolve).await?;
        // Tag-form top id with the digest dropped: `select` must see the unpinned index ref.
        let top_id = if package.digest().is_some() {
            package.clone()
        } else {
            package.clone_with_tag(package.tag_or_latest())
        };
        match top_manifest {
            // Flat image manifest: the top digest is the pinned identifier; no platform filtering.
            ocx_oci::Manifest::Image(img) => {
                let top_size = manifest_size(self, &top_pinned).await;
                let top_media = img
                    .media_type
                    .clone()
                    .unwrap_or_else(|| ocx_oci::OCI_IMAGE_MEDIA_TYPE.to_string());
                let mut chain = vec![ChainBlob {
                    identifier: top_pinned.clone(),
                    role: ChainRole::Manifest,
                    media_type: top_media,
                    size: top_size,
                }];

                let config_digest = ocx_oci::Digest::try_from(img.config.digest.as_str())
                    .map_err(|_| PackageErrorKind::DigestMissing)?;
                let config_pinned = ocx_oci::PinnedPackageRef::try_from(top_id.clone_with_digest(config_digest))
                    .map_err(|_| PackageErrorKind::DigestMissing)?;
                chain.push(ChainBlob {
                    identifier: config_pinned,
                    role: ChainRole::Config,
                    media_type: img.config.media_type.clone(),
                    size: img.config.size,
                });
                let transport_pinned = resolve_transport_pinned(self.index(), &top_pinned).await?;
                Ok(ResolvedChain {
                    pinned: top_pinned,
                    transport_pinned,
                    chain,
                    final_manifest: img,
                    // A flat manifest carries no platform metadata (matches `from_image_manifest`).
                    platform: ocx_oci::Platform::any(),
                })
            }
            ocx_oci::Manifest::ImageIndex(index) => {
                let top_size = manifest_size(self, &top_pinned).await;
                let top_media = index
                    .media_type
                    .clone()
                    .unwrap_or_else(|| ocx_oci::OCI_IMAGE_INDEX_MEDIA_TYPE.to_string());
                let mut chain = vec![ChainBlob {
                    identifier: top_pinned.clone(),
                    role: ChainRole::Index,
                    media_type: top_media,
                    size: top_size,
                }];

                let pinned = ocx_oci::PinnedPackageRef::try_from(
                    super::common::select_platform(self.index(), &top_id, &platform, IndexOperation::Resolve).await?,
                )
                .map_err(|_| PackageErrorKind::DigestMissing)?;

                let child_id = top_id.clone_with_digest(pinned.digest());
                let (child_digest, child_manifest) = match self
                    .index()
                    .fetch_manifest(&child_id, IndexOperation::Resolve)
                    .await
                    .map_err(|error| PackageErrorKind::Internal(error.into()))?
                {
                    Some(result) => result,
                    None => {
                        // Parent found via an image-index entry: report offline-missing so the user re-pulls.
                        return Err(PackageErrorKind::OfflineManifestMissing(Box::new(
                            crate::error::OfflineManifestMissing {
                                identifier: child_id,
                                digest: pinned.digest(),
                            },
                        )));
                    }
                };

                let final_manifest = match child_manifest {
                    ocx_oci::Manifest::Image(img) => img,
                    ocx_oci::Manifest::ImageIndex(_) => {
                        return Err(PackageErrorKind::Internal(
                            ocx_index::error::Error::NestedImageIndex { digest: child_digest }.into(),
                        ));
                    }
                };
                let child_pinned = ocx_oci::PinnedPackageRef::try_from(child_id.clone_with_digest(child_digest))
                    .map_err(|_| PackageErrorKind::DigestMissing)?;
                // The selecting image-index entry carries the authoritative media type and size.
                let child_descriptor = index
                    .manifests
                    .iter()
                    .find(|entry| entry.digest == child_pinned.digest().to_string());
                let (child_media, child_size) = match child_descriptor {
                    Some(entry) => (entry.media_type.clone(), entry.size),
                    None => (
                        ocx_oci::OCI_IMAGE_MEDIA_TYPE.to_string(),
                        manifest_size(self, &child_pinned).await,
                    ),
                };
                // A missing or unconvertible platform falls back to `any`, never suppressing the candidate.
                let selected_platform = match child_descriptor {
                    Some(entry) => ocx_oci::Platform::try_from(entry.platform.clone()).unwrap_or_else(|error| {
                        log::warn!(
                            "Selected image-index entry for '{child_pinned}' has an unconvertible platform, treating as `any`: {error}"
                        );
                        ocx_oci::Platform::any()
                    }),
                    None => ocx_oci::Platform::any(),
                };
                chain.push(ChainBlob {
                    identifier: child_pinned,
                    role: ChainRole::Manifest,
                    media_type: child_media,
                    size: child_size,
                });

                let config_digest = ocx_oci::Digest::try_from(final_manifest.config.digest.as_str())
                    .map_err(|_| PackageErrorKind::DigestMissing)?;
                let config_pinned = ocx_oci::PinnedPackageRef::try_from(top_id.clone_with_digest(config_digest))
                    .map_err(|_| PackageErrorKind::DigestMissing)?;
                chain.push(ChainBlob {
                    identifier: config_pinned,
                    role: ChainRole::Config,
                    media_type: final_manifest.config.media_type.clone(),
                    size: final_manifest.config.size,
                });

                let transport_pinned = resolve_transport_pinned(self.index(), &pinned).await?;
                Ok(ResolvedChain {
                    pinned,
                    transport_pinned,
                    chain,
                    final_manifest,
                    platform: selected_platform,
                })
            }
        }
    }

    /// Resolves multiple identifiers in parallel, preserving input order.
    pub async fn resolve_all(
        &self,
        packages: &[ocx_oci::PackageRef],
        platform: ocx_oci::Platform,
    ) -> Result<Vec<ResolvedChain>, crate::error::Error> {
        super::common::fan_out(packages, None, crate::error::Error::ResolveFailed, |package| {
            let mgr = self.clone();
            let platform = platform.clone();
            async move { mgr.resolve(&package, platform).await }
        })
        .await
    }

    /// Resolve the composed env for the given roots; `self_view` selects the private
    /// (`--self`) surface. A `[patches]` overlay follows compose's entries in admitted-visit
    /// order, so a patch on a transitive dep overrides a var the root declares.
    pub async fn resolve_env(
        &self,
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        scope: EnvScope,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Vec<Entry>> {
        let (entries, _, _) = self
            .resolve_env_with_patch_boundary(packages, self_view, scope, platform)
            .await?;
        Ok(entries)
    }

    /// The vendor lane's composition of `packages` on the interface surface: the packages in composition
    /// order, their rows grouped in that order with each `value` the author's template, and the packages
    /// whose entry-point directory the composer admits. Rows reach a launcher that renders the paths.
    ///
    /// With `patches`, each companion is projected under the same keys and its rows follow in
    /// [`composer::VendorComposition::overlay_rows`], as `ocx exec` overlays them. `keys` must name every package
    /// of `packages` and of `patches`. No `--env` rows: the project's `[env]` is not part of a launcher's base.
    ///
    /// # Errors
    ///
    /// As the composer's `compose`; a companion that fails to project is
    /// [`PackageErrorKind::RequiredCompanionFailed`], whatever its rule's `mode`.
    pub async fn compose_vendor(
        &self,
        packages: &[Arc<InstallInfo>],
        keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        patches: Option<&composer::VendorPatchSet>,
    ) -> crate::Result<composer::VendorComposition> {
        self.compose_vendor_on(packages, keys, false, patches).await
    }

    /// [`Self::compose_vendor`] for one entry point's package on its private surface, the composition
    /// `ocx launcher exec` makes for an installed entry point. `patches` is the set
    /// [`Self::resolve_vendor_entrypoint_patches`] returned for `root`.
    ///
    /// # Errors
    ///
    /// As [`Self::compose_vendor`].
    pub async fn compose_vendor_entrypoint(
        &self,
        root: &Arc<InstallInfo>,
        keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        patches: Option<&composer::VendorPatchSet>,
    ) -> crate::Result<composer::VendorComposition> {
        self.compose_vendor_on(std::slice::from_ref(root), keys, true, patches)
            .await
    }

    async fn compose_vendor_on(
        &self,
        packages: &[Arc<InstallInfo>],
        keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        self_view: bool,
        patches: Option<&composer::VendorPatchSet>,
    ) -> crate::Result<composer::VendorComposition> {
        let paths = composer::ComposePaths::vendor(keys);
        let store = &self.file_structure().packages;
        let out = composer::compose(packages, store, self_view, &paths).await?;
        let mut reserved_warned: HashSet<String> = HashSet::new();
        let mut rows = out.entries;
        rows.retain(|entry| !reserved_key_dropped(entry, &mut reserved_warned));
        let mut composition = composer::VendorComposition {
            packages: out.admitted,
            rows,
            entrypoint_packages: out.entrypoint_packages,
            companions: Vec::new(),
            overlay_packages: Vec::new(),
            overlay_rows: Vec::new(),
            overlay_provenance: Vec::new(),
        };
        if let Some(patches) = patches {
            project_vendor_overlay(
                patches,
                store,
                &paths,
                self_view,
                &mut reserved_warned,
                &mut composition,
            )
            .await?;
        }
        Ok(composition)
    }

    /// Matches the patch configuration to `packages` for `platform`, and installs every companion it demands.
    ///
    /// The first half of a patched vendor run: the result names the packages the companions add, so the caller can
    /// compute keys over them before [`Self::compose_vendor`] projects. `base_keys` names every package of
    /// `packages` and is used to learn the admitted set, nothing else. `no_patches` is the project's opt-out set; a
    /// system-required patch overrides it, as under `ocx exec`. Under `ocx exec` a rule that cannot be evaluated or a
    /// companion that cannot be had is skipped by its rule's `mode`; here every one fails the run.
    ///
    /// # Errors
    ///
    /// The cause: a [`crate::patch::PatchError`] for a rule, a descriptor or a source, and
    /// [`PackageErrorKind::RequiredCompanionFailed`] around the cause for a companion with no build for `platform`,
    /// that cannot be fetched (offline included) or whose closure conflicts with the composition.
    pub async fn resolve_vendor_patches(
        &self,
        packages: &[Arc<InstallInfo>],
        base_keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        no_patches: &std::collections::BTreeSet<String>,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<composer::VendorPatchSet> {
        self.resolve_vendor_patches_on(packages, base_keys, false, no_patches, platform)
            .await
    }

    /// [`Self::resolve_vendor_patches`] for one entry point's package on its private surface, as
    /// `ocx launcher exec` matches it. `base_keys` must name every package of `root`'s closure.
    ///
    /// # Errors
    ///
    /// As [`Self::resolve_vendor_patches`].
    pub async fn resolve_vendor_entrypoint_patches(
        &self,
        root: &Arc<InstallInfo>,
        base_keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        no_patches: &std::collections::BTreeSet<String>,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<composer::VendorPatchSet> {
        self.resolve_vendor_patches_on(std::slice::from_ref(root), base_keys, true, no_patches, platform)
            .await
    }

    async fn resolve_vendor_patches_on(
        &self,
        packages: &[Arc<InstallInfo>],
        base_keys: std::collections::BTreeMap<ocx_oci::Digest, ocx_store::file_structure::PackageKey>,
        self_view: bool,
        no_patches: &std::collections::BTreeSet<String>,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<composer::VendorPatchSet> {
        let paths = composer::ComposePaths::vendor(base_keys);
        let base = composer::compose(packages, &self.file_structure().packages, self_view, &paths).await?;
        let posture = PatchPosture::Vendor;
        let Some(found) = self
            .match_site_patches(&base.admitted, packages, self_view, no_patches, posture)
            .await?
        else {
            return Ok(composer::VendorPatchSet::default());
        };

        let mut set = composer::VendorPatchSet {
            emitted: seed_emitted(&base.admitted, &found.roots, self_view),
            ..Default::default()
        };
        let mut accepted =
            composer::RepositoryDigests::new(composer::surface_closure(packages, composer::surface_axes(self_view)));
        let mut accepted_companions = composer::RepositoryDigests::default();
        // Only the installs of `companion_install` read this; under the vendor posture nothing is cached as missing.
        let mut unused_cache: HashMap<ocx_oci::PackageRef, CompanionOutcome> = HashMap::new();
        let mut index_of: HashMap<ocx_oci::PackageRef, usize> = HashMap::new();
        for (admitted_id, companions) in found.matched {
            let mut matched_here: Vec<usize> = Vec::new();
            for companion_entry in &companions {
                let companion_id = &companion_entry.identifier;
                let index = match index_of.get(companion_id) {
                    Some(&index) => index,
                    None => {
                        let unavailable =
                            || required_companion_failed(companion_id, crate::error::PackageErrorKind::NotFound);
                        let info = self
                            .companion_install(companion_entry, admitted_id, platform, &mut unused_cache, posture)
                            .await?
                            .ok_or_else(unavailable)?;
                        let install = Arc::new(info);
                        let axes = found
                            .companion_axes
                            .get(companion_id)
                            .copied()
                            .unwrap_or(Visibility::INTERFACE);
                        let companion_deps: Vec<ocx_oci::PinnedPackageRef> =
                            composer::admitted_dependencies(&install, axes).cloned().collect();
                        accepted
                            .refuse(companion_deps.iter().chain(std::iter::once(install.identifier())))
                            .and_then(|()| accepted_companions.refuse(&companion_deps))
                            .map_err(|conflict| {
                                required_companion_failed(
                                    companion_id,
                                    PackageErrorKind::Internal(crate::Error::from(conflict)),
                                )
                            })?;
                        accepted.extend(&companion_deps);
                        accepted_companions.extend(std::iter::once(install.identifier()));
                        set.companions.push(composer::VendorCompanion {
                            closure: install
                                .resolved()
                                .dependencies
                                .iter()
                                .map(|dependency| dependency.identifier.clone())
                                .collect(),
                            matched: Vec::new(),
                            identifier: companion_id.clone(),
                            axes,
                            rule_match: companion_entry.rule_match.clone(),
                            install,
                        });
                        let index = set.companions.len() - 1;
                        index_of.insert(companion_id.clone(), index);
                        index
                    }
                };
                // A base listing one companion twice still matched it once.
                if matched_here.contains(&index) {
                    continue;
                }
                set.companions[index].matched.push(admitted_id.clone());
                matched_here.push(index);
            }
            set.bases.push((admitted_id.clone(), matched_here));
        }
        Ok(set)
    }

    /// Like [`resolve_env`] plus the overlay start index and per-overlay-entry [`PatchProvenance`].
    ///
    /// Regions: compose output `[0..patch_start)`, the companion overlay, then `scope`'s `[env]`
    /// and `--env`. `provenance` is aligned with the middle
    /// region, so `provenance[i]` names the rule glob + companion for
    /// `entries[patch_start + i]`; bound-check against `provenance.len()`, never assume the overlay runs to the end.
    pub async fn resolve_env_with_patch_boundary(
        &self,
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        scope: EnvScope,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<(Vec<Entry>, usize, Vec<PatchProvenance>)> {
        let (entries, compose_count, provenance, _attribution) = self
            .resolve_env_with_attribution(packages, self_view, scope, platform)
            .await?;
        Ok((entries, compose_count, provenance))
    }

    /// Like [`Self::resolve_env_with_patch_boundary`] plus the admitted-set claim attribution
    /// for `ocx env` / `ocx package env` (`adr_declared_binaries_metadata.md` §4 Decision A).
    ///
    /// `platform` is what the companion overlay composes FOR (host, or `-p`); passing the host
    /// for a base materialized for another platform composes zero companions, or fails closed
    /// on a required one.
    pub async fn resolve_env_with_attribution(
        &self,
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        scope: EnvScope,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<(Vec<Entry>, usize, Vec<PatchProvenance>, AdmittedClaims)> {
        let no_patches = scope.opt_out();
        // Every env caller composes here, so none can disagree on link-following or group-heal order.
        let paths = match scope.toolchain_links() {
            Some(links) => composer::ComposePaths::resolve(links, self.file_structure(), platform).await?,
            None => composer::ComposePaths::digest_only(),
        };
        let out = composer::compose(packages, &self.file_structure().packages, self_view, &paths).await?;
        let mut attribution = AdmittedClaims {
            binaries: out.admitted_binaries,
            entrypoints: out.admitted_entrypoints,
            integrations: out.admitted_integrations,
            companions: Vec::new(),
        };
        // Reserved keys are gated here, not in `Env::apply_entries`, which `emit_lines` bypasses.
        // Per region: a whole-vector `retain` would shift the `compose_count`/`provenance` indices.
        let mut reserved_warned: HashSet<String> = HashSet::new();
        let mut entries = out.entries;
        entries.retain(|entry| !reserved_key_dropped(entry, &mut reserved_warned));
        let compose_count = entries.len();
        let mut provenance: Vec<PatchProvenance> = Vec::new();

        let patch_set = self
            .build_site_patch_set(&out.admitted, packages, self_view, no_patches, platform)
            .await?;
        if let Some(mut patch_set) = patch_set {
            // One row per (identifier minus advisory tag, namespace) across the whole composition,
            // or a dep shared by base and companion lands twice; base rows seed first and win.
            let mut seen_integrations: HashSet<(ocx_oci::PinnedPackageRef, String)> = attribution
                .integrations
                .iter()
                .map(|(identifier, entry)| (identifier.strip_advisory(), entry.namespace.clone()))
                .collect();
            for admitted_id in &out.admitted {
                if let Some(overlay) = patch_set.remove(admitted_id) {
                    for (entry, entry_provenance) in overlay.entries {
                        // Skip entry and provenance together, or later `--show-patches` lines mis-attribute.
                        if reserved_key_dropped(&entry, &mut reserved_warned) {
                            continue;
                        }
                        entries.push(entry);
                        provenance.push(entry_provenance);
                    }
                    attribution.binaries.extend(overlay.claims.binaries);
                    attribution.entrypoints.extend(overlay.claims.entrypoints);
                    attribution.companions.extend(overlay.claims.companions);
                    // Empty when the gate is off; nothing was collected upstream.
                    for (identifier, entry) in overlay.claims.integrations {
                        if seen_integrations.insert((identifier.strip_advisory(), entry.namespace.clone())) {
                            attribution.integrations.push((identifier, entry));
                        }
                    }
                }
            }
        }

        // Vector position is the precedence `Env::apply_entries` replays. Kept outside the
        // `ConstantTracker`, or an override misfires as a package-vs-package collision warning.
        let contributed = scope.contributed_env();
        if !contributed.is_empty() {
            log_project_env_shadowing(&entries, contributed);
            // Refiltered despite the parse-time refusal, so a new contributed source cannot reopen the hole.
            entries.extend(
                contributed
                    .iter()
                    .filter(|entry| !reserved_key_dropped(entry, &mut reserved_warned))
                    .cloned(),
            );
        }

        Ok((entries, compose_count, provenance, attribution))
    }

    /// The [`SitePatchSet`] for `admitted`, or `None` with no `[patches]`.
    ///
    /// Reads local state, except that an unpinned or uninstalled required companion resolves live
    /// and is pinned; never under `--offline` or an active patch snapshot.
    ///
    /// A companion composes as part of the targets it matched: on the `self_view` surface under a
    /// root in `packages`, through the interface under a dependency, and on the union when it
    /// matched both. One whose closure holds a repository at another digest than the env's fails.
    async fn build_site_patch_set(
        &self,
        admitted: &[ocx_oci::PinnedPackageRef],
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        no_patches: &std::collections::BTreeSet<String>,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Option<SitePatchSet>> {
        let Some(found) = self
            .match_site_patches(admitted, packages, self_view, no_patches, PatchPosture::Exec)
            .await?
        else {
            return Ok(None);
        };
        // Gate before projecting: resolution asserts every `${deps.*}` dir exists, so gating after
        // fails a required companion over a value this surface never carries
        // (`adr_package_integrations.md § Patch companions`).
        let collect_integrations = composer::integrations_cross(self_view);
        self.project_matched(
            found.matched,
            found.companion_axes,
            SitePatchSet::new(),
            admitted,
            packages,
            self_view,
            platform,
            &found.roots,
            collect_integrations,
        )
        .await
    }

    /// The first pass of the patch-set build, for either patch world: which companions each admitted target
    /// matches, and the surface each one composes on. `None` with no patch configuration to read.
    ///
    /// Under [`PatchPosture::Vendor`] a descriptor or rule that cannot be used is an error, not a skip.
    ///
    async fn match_site_patches<'a>(
        &self,
        admitted: &'a [ocx_oci::PinnedPackageRef],
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        no_patches: &std::collections::BTreeSet<String>,
        posture: PatchPosture,
    ) -> crate::Result<Option<PatchMatches<'a>>> {
        if let Some(v2) = self.patch_v2().filter(|v2| v2.is_v2_world()) {
            return self
                .match_site_patches_v2(v2, admitted, packages, self_view, no_patches, posture)
                .await;
        }
        let Some(patches) = self.patches() else {
            return Ok(None);
        };
        let file_structure = self.file_structure();

        // SECURITY: descriptors load from the local CAS, namespaced by the operator-controlled
        // registry host and SHA-256 addressed, bounding path injection; they carry no signature
        // check. Network reaches: a snapshot-pinned descriptor fetched at its frozen digest, and a
        // required companion's live resolve below.
        let global_id = super::patch_discovery::global_descriptor_id(patches);
        let global_tags_path = file_structure.patch_descriptor_path(&global_id);
        let global_descriptor_result = load_descriptor_frozen_or_live(self, &global_id, &global_tags_path).await?;

        // A corrupt global descriptor is tampering, never "no patch": fail closed when required.
        let global_descriptor = match global_descriptor_result {
            DescriptorLoadResult::NotPresent => None,
            DescriptorLoadResult::Loaded(_manifest_digest, descriptor) => Some(descriptor),
            DescriptorLoadResult::Corrupt(error, _manifest_digest) => {
                if patches.required || posture.fails_closed() {
                    return Err(error);
                }
                log::warn!("site-patch-set: global descriptor corrupt (tier required=false): {error}; skipping");
                None
            }
        };

        let roots: HashSet<ocx_oci::PinnedPackageRef> =
            packages.iter().map(|root| root.identifier().strip_advisory()).collect();

        // First pass: the matched companions per admitted target, and each companion's surface.
        let mut matched: Vec<(&ocx_oci::PinnedPackageRef, Vec<crate::patch::CompanionEntry>)> = Vec::new();
        let mut companion_axes: HashMap<ocx_oci::PackageRef, Visibility> = HashMap::new();

        // A launcher's package also matches under every name its composing parent forwarded, each
        // pinned to the package's digest so a tagless one never reads as `:latest`.
        let aliases: HashMap<ocx_oci::PinnedPackageRef, &[ocx_oci::PackageRef]> = packages
            .iter()
            .map(|root| (root.identifier().strip_advisory(), root.aliases()))
            .collect();

        // Loads run concurrently (core-bounded) into slots by (admitted, identity) index, so emission
        // order, error determinism and the projection cache never depend on completion order.
        let system_required = patches.system_required;
        let load_semaphore = crate::concurrency::Concurrency::cores().semaphore();
        let mut descriptor_load_tasks: JoinSet<(usize, usize, crate::Result<DescriptorLoadResult>)> = JoinSet::new();
        // Empty for an opted-out target.
        let mut identities_by_admitted: Vec<Vec<ocx_oci::PackageRef>> = Vec::with_capacity(admitted.len());
        for (index, admitted_id) in admitted.iter().enumerate() {
            let identities: Vec<ocx_oci::PackageRef> = std::iter::once(admitted_id.as_identifier().clone())
                .chain(
                    aliases
                        .get(&admitted_id.strip_advisory())
                        .into_iter()
                        .flat_map(|names| names.iter())
                        .map(|name| name.clone_with_digest(admitted_id.digest())),
                )
                .collect();
            let opted_out = identities
                .iter()
                .any(|identity| no_patches.contains(&format!("{}/{}", identity.registry(), identity.repository())));
            // System-required wins over an opt-out.
            if opted_out && !system_required {
                identities_by_admitted.push(Vec::new());
                continue;
            }
            for (identity_index, identity) in identities.iter().enumerate() {
                let pkg_specific_id = super::patch_discovery::patch_descriptor_id(patches, identity);
                let pkg_tags_path = file_structure.patch_descriptor_path(&pkg_specific_id);
                let manager = self.clone();
                let semaphore = load_semaphore.clone();
                descriptor_load_tasks.spawn(async move {
                    let _permit = crate::concurrency::acquire_permit(&semaphore).await;
                    let result = load_descriptor_frozen_or_live(&manager, &pkg_specific_id, &pkg_tags_path).await;
                    (index, identity_index, result)
                });
            }
            identities_by_admitted.push(identities);
        }
        let mut preloaded_descriptors: Vec<Vec<Option<crate::Result<DescriptorLoadResult>>>> = identities_by_admitted
            .iter()
            .map(|identities| identities.iter().map(|_| None).collect())
            .collect();
        while let Some(join_result) = descriptor_load_tasks.join_next().await {
            let (index, identity_index, result) = match join_result {
                Ok(value) => value,
                Err(join_error) if join_error.is_panic() => std::panic::resume_unwind(join_error.into_panic()),
                Err(join_error) => panic!("descriptor load task aborted: {join_error}"),
            };
            preloaded_descriptors[index][identity_index] = Some(result);
        }

        for (index, admitted_id) in admitted.iter().enumerate() {
            let mut companions: Vec<crate::patch::CompanionEntry> = Vec::new();
            let loaded = std::mem::take(&mut preloaded_descriptors[index]);
            for (identity, pkg_descriptor_result) in
                identities_by_admitted[index].iter().zip(loaded.into_iter().flatten())
            {
                // Propagate a load error in admitted order (deterministic failure).
                let pkg_descriptor = match pkg_descriptor_result? {
                    DescriptorLoadResult::NotPresent => None,
                    DescriptorLoadResult::Loaded(_manifest_digest, descriptor) => Some(descriptor),
                    DescriptorLoadResult::Corrupt(error, _manifest_digest) => {
                        if patches.required || posture.fails_closed() {
                            return Err(error);
                        }
                        log::warn!(
                            "site-patch-set: pkg-specific descriptor for '{identity}' corrupt (tier required=false): {error}; skipping"
                        );
                        None
                    }
                };
                if global_descriptor.is_none() && pkg_descriptor.is_none() {
                    continue;
                }
                union_companions(
                    &mut companions,
                    merge_companions(
                        identity,
                        patches.required,
                        global_descriptor.as_ref(),
                        pkg_descriptor.as_ref(),
                    ),
                );
            }

            if companions.is_empty() {
                continue;
            }

            // Re-cap at the install-time limit: a compromised patch registry could accumulate
            // over-cap entries across both descriptors. Required fails closed; optional truncates.
            let companions = if companions.len() > super::patch_discovery::MAX_TOTAL_COMPANIONS {
                let any_required = companions
                    .iter()
                    .skip(super::patch_discovery::MAX_TOTAL_COMPANIONS)
                    .any(|c| c.required);
                if patches.required || any_required || posture.fails_closed() {
                    return Err(crate::Error::from(crate::error::PackageErrorKind::PatchDiscovery(
                        crate::patch::PatchError::DescriptorTooLarge {
                            detail: format!(
                                "companion count {} for '{}' exceeds maximum {}",
                                companions.len(),
                                admitted_id,
                                super::patch_discovery::MAX_TOTAL_COMPANIONS
                            ),
                        },
                    )));
                }
                log::warn!(
                    "site-patch-set: companion count {} exceeds cap {} for '{}'; truncating (all over-cap companions are optional)",
                    companions.len(),
                    super::patch_discovery::MAX_TOTAL_COMPANIONS,
                    admitted_id
                );
                companions
                    .into_iter()
                    .take(super::patch_discovery::MAX_TOTAL_COMPANIONS)
                    .collect::<Vec<_>>()
            } else {
                companions
            };

            // A dependency is admitted onto this surface through its interface alone, so that is
            // all its companions may add; a leaked private var would reach every consumer.
            let target_axes = composer::target_axes(roots.contains(&admitted_id.strip_advisory()), self_view);
            for companion_entry in &companions {
                companion_axes
                    .entry(companion_entry.identifier.clone())
                    .and_modify(|axes| *axes = axes.merge(target_axes))
                    .or_insert(target_axes);
            }
            matched.push((admitted_id, companions));
        }

        Ok(Some(PatchMatches {
            matched,
            companion_axes,
            roots,
        }))
    }

    /// The version 2 world's first pass (ADR § 8.3 "Compose"): the rule sets match every admitted package under
    /// each identity it composes under, and the demanded companions join the shared projection.
    async fn match_site_patches_v2<'a>(
        &self,
        v2: &super::patch_discovery::PatchV2,
        admitted: &'a [ocx_oci::PinnedPackageRef],
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        no_patches: &std::collections::BTreeSet<String>,
        posture: PatchPosture,
    ) -> crate::Result<Option<PatchMatches<'a>>> {
        if !v2.composes() {
            return Ok(None);
        }
        let roots: HashSet<ocx_oci::PinnedPackageRef> =
            packages.iter().map(|root| root.identifier().strip_advisory()).collect();
        // A launcher's package also matches under every name its composing parent forwarded.
        let aliases: HashMap<ocx_oci::PinnedPackageRef, &[ocx_oci::PackageRef]> = packages
            .iter()
            .map(|root| (root.identifier().strip_advisory(), root.aliases()))
            .collect();
        let identities: Vec<Vec<ocx_oci::PackageRef>> = admitted
            .iter()
            .map(|admitted_id| {
                std::iter::once(admitted_id.as_identifier().clone())
                    .chain(
                        aliases
                            .get(&admitted_id.strip_advisory())
                            .into_iter()
                            .flat_map(|names| names.iter())
                            .map(|name| name.clone_with_digest(admitted_id.digest())),
                    )
                    .collect()
            })
            .collect();
        let opted_out: Vec<bool> = identities
            .iter()
            .map(|names| {
                names
                    .iter()
                    .any(|identity| no_patches.contains(&format!("{}/{}", identity.registry(), identity.repository())))
            })
            .collect();

        let per_package = self
            .compose_matches_v2(v2, admitted, &identities, &opted_out, posture)
            .await?;

        let mut matched: Vec<(&ocx_oci::PinnedPackageRef, Vec<crate::patch::CompanionEntry>)> = Vec::new();
        let mut companion_axes: HashMap<ocx_oci::PackageRef, Visibility> = HashMap::new();
        for (admitted_id, companions) in admitted.iter().zip(per_package) {
            if companions.is_empty() {
                continue;
            }
            let target_axes = composer::target_axes(roots.contains(&admitted_id.strip_advisory()), self_view);
            for companion_entry in &companions {
                companion_axes
                    .entry(companion_entry.identifier.clone())
                    .and_modify(|axes| *axes = axes.merge(target_axes))
                    .or_insert(target_axes);
            }
            matched.push((admitted_id, companions));
        }
        Ok(Some(PatchMatches {
            matched,
            companion_axes,
            roots,
        }))
    }

    /// The second pass of [`Self::build_site_patch_set`]: every match is known, so each companion projects once
    /// on its full surface. Shared by both patch worlds.
    #[allow(clippy::too_many_arguments)]
    async fn project_matched(
        &self,
        matched: Vec<(&ocx_oci::PinnedPackageRef, Vec<crate::patch::CompanionEntry>)>,
        companion_axes: HashMap<ocx_oci::PackageRef, Visibility>,
        mut patch_set: SitePatchSet,
        admitted: &[ocx_oci::PinnedPackageRef],
        packages: &[Arc<InstallInfo>],
        self_view: bool,
        platform: &ocx_oci::Platform,
        roots: &HashSet<ocx_oci::PinnedPackageRef>,
        collect_integrations: bool,
    ) -> crate::Result<Option<SitePatchSet>> {
        let package_store = &self.file_structure().packages;
        // Keyed by full `registry/repo:tag`: a catch-all companion is projected and emitted once,
        // under the first matching base. Fail-closed checks still run on every base.
        let mut companion_projection_cache: HashMap<ocx_oci::PackageRef, CompanionOutcome> = HashMap::new();

        if matched.is_empty() {
            return Ok(Some(patch_set));
        }

        // Shared across companions and seeded with the base, so a package reached twice emits once, in
        // its first position (#306); an entry comparison would miss a root the base emits on its link.
        let mut emitted = seed_emitted(admitted, roots, self_view);
        // Every package the env carries, judged from `resolved()` rather than what was emitted:
        // `emitted` skips a dependency reached twice, a conflict check must not. Accepted companion
        // roots sit apart: one repository at two tags is two companions, never a conflict.
        let mut accepted =
            composer::RepositoryDigests::new(composer::surface_closure(packages, composer::surface_axes(self_view)));
        let mut accepted_companions = composer::RepositoryDigests::default();

        // Second pass: every match is known, so each companion projects once on its full surface.
        for (admitted_id, companions) in matched {
            // Projection is cached per companion, but the rule glob is per (base, companion), so
            // provenance attaches only when a projection lands in this base's overlay.
            let mut companion_overlay = CompanionOverlay {
                entries: Vec::new(),
                claims: AdmittedClaims::default(),
            };
            for companion_entry in &companions {
                let companion_id = &companion_entry.identifier;
                let make_provenance = |pinned: &ocx_oci::PinnedPackageRef| PatchProvenance {
                    rule_match: companion_entry.rule_match.clone(),
                    companion: companion_id.clone(),
                    pinned: pinned.clone(),
                };

                // A cached `Missing` for a REQUIRED companion still fails closed, or a required but
                // absent companion bypasses the gate on every base after the first.
                if let Some(outcome) = companion_projection_cache.get(companion_id) {
                    match outcome {
                        CompanionOutcome::Missing => {
                            if companion_entry.required {
                                return Err(crate::Error::from(
                                    crate::error::PackageErrorKind::RequiredCompanionFailed {
                                        companion: companion_id.clone(),
                                        source: Box::new(crate::error::PackageErrorKind::NotFound),
                                    },
                                ));
                            }
                            // Optional and missing — skip (already logged on first encounter).
                        }
                        // Already emitted under the first matching base; emitting again duplicates it.
                        CompanionOutcome::Projected => {}
                    }
                    continue;
                }

                let Some(companion_install_info) = self
                    .companion_install(
                        companion_entry,
                        admitted_id,
                        platform,
                        &mut companion_projection_cache,
                        PatchPosture::Exec,
                    )
                    .await?
                else {
                    continue;
                };

                let companion_arc = std::sync::Arc::new(companion_install_info);
                let axes = companion_axes
                    .get(companion_id)
                    .copied()
                    .unwrap_or(Visibility::INTERFACE);
                let companion_pinned = companion_arc.identifier();
                let companion_deps: Vec<ocx_oci::PinnedPackageRef> =
                    composer::admitted_dependencies(&companion_arc, axes).cloned().collect();
                // Every pair on the surface but two companion roots; a conflict fails the later one.
                let conflict = accepted
                    .refuse(companion_deps.iter().chain(std::iter::once(companion_pinned)))
                    .and_then(|()| accepted_companions.refuse(&companion_deps));
                let projection = match conflict {
                    Ok(()) => {
                        composer::compose_companion(
                            &companion_arc,
                            package_store,
                            axes,
                            collect_integrations,
                            &mut emitted,
                        )
                        .await
                    }
                    Err(conflict) => Err(conflict.into()),
                };
                match projection {
                    Ok(out) => {
                        accepted.extend(&companion_deps);
                        accepted_companions.extend(std::iter::once(companion_pinned));
                        // A cache miss proves no earlier base emitted it; empty output is still `Projected`.
                        let pinned = companion_arc.identifier().clone();
                        companion_overlay
                            .entries
                            .extend(out.entries.into_iter().map(|entry| (entry, make_provenance(&pinned))));
                        // Claimed like any composition's, so a claim never contradicts `PATH`.
                        companion_overlay.claims.binaries.extend(out.admitted_binaries);
                        companion_overlay.claims.entrypoints.extend(out.admitted_entrypoints);
                        companion_overlay.claims.integrations.extend(out.admitted_integrations);
                        companion_overlay.claims.companions.push(CompanionProjection {
                            pinned: pinned.clone(),
                            surface: axes,
                            dependencies: companion_arc.resolved().dependencies.clone(),
                        });
                        companion_projection_cache.insert(companion_id.clone(), CompanionOutcome::Projected);
                    }
                    Err(error) => {
                        if companion_entry.required {
                            // Present but composition failed: fail closed, never a partial overlay.
                            return Err(crate::Error::from(
                                crate::error::PackageErrorKind::RequiredCompanionFailed {
                                    companion: companion_id.clone(),
                                    source: Box::new(crate::error::PackageErrorKind::Internal(error)),
                                },
                            ));
                        }
                        log::warn!(
                            "skipping optional companion '{companion_id}' for '{admitted_id}': {chain}",
                            chain = ocx_util::error::render_chain(&error)
                        );
                        companion_projection_cache.insert(companion_id.clone(), CompanionOutcome::Missing);
                    }
                }
            }

            // Every projection claims its companion, so a companion contributing nothing else still lands.
            if !companion_overlay.claims.companions.is_empty() {
                patch_set.insert(admitted_id.clone(), companion_overlay);
            }
        }

        Ok(Some(patch_set))
    }

    /// The install a matched companion composes from, or `None` when an optional one is skipped (and cached missing).
    ///
    /// Composes at the patch-tier pin (snapshot, else recorded); a pin with no installed package is fetched at its
    /// pin, else (no snapshot, required only) resolved live. Under [`PatchPosture::Vendor`] every companion counts as
    /// required and an offline run reaches for the network like any other, so the cause (81 offline) is the error's.
    async fn companion_install(
        &self,
        companion_entry: &crate::patch::CompanionEntry,
        admitted_id: &ocx_oci::PinnedPackageRef,
        platform: &ocx_oci::Platform,
        companion_projection_cache: &mut HashMap<ocx_oci::PackageRef, CompanionOutcome>,
        posture: PatchPosture,
    ) -> crate::Result<Option<InstallInfo>> {
        let companion_id = &companion_entry.identifier;
        let required = companion_entry.required || posture.fails_closed();
        let local = async {
            let Some(pin) = self.companion_pin(companion_id).await? else {
                return Ok((None, None));
            };
            let installed = self.find_companion_local_at(companion_id, &pin, platform).await?;
            Ok::<_, crate::Error>((Some(pin), installed))
        }
        .await;
        match local {
            Ok((_, Some(info))) => Ok(Some(info)),
            Ok((pin, None)) => {
                // A pinned companion is fetched when its files are gone (`ocx clean`), so a base install-time
                // discovery never saw still composes: at its pin, else (no snapshot, required only) resolved
                // live. An unpinned optional one waits for install or sync; offline never reaches the network.
                let offline_skip = posture == PatchPosture::Exec && self.is_offline();
                let live = if offline_skip || (!required && pin.is_none()) {
                    Err(crate::error::PackageErrorKind::NotFound)
                } else {
                    self.fetch_companion(companion_id, pin.clone(), platform.clone()).await
                };
                match live {
                    Ok(info) => Ok(Some(info)),
                    Err(kind) => {
                        companion_projection_cache.insert(companion_id.clone(), CompanionOutcome::Missing);
                        if required {
                            return Err(required_companion_failed(companion_id, kind));
                        }
                        // A pinned companion that cannot be had is worth a line, once: the cache above
                        // holds the outcome for every later base.
                        if pin.is_some() {
                            log::warn!(
                                "site-patch-set: optional companion '{}' is pinned but not installed for '{}': {}; skipping",
                                companion_id,
                                admitted_id,
                                super::common::terminal_safe(&kind)
                            );
                        } else {
                            log::debug!(
                                "site-patch-set: optional companion '{}' not installed for '{}': {}; skipping",
                                companion_id,
                                admitted_id,
                                super::common::terminal_safe(&kind)
                            );
                        }
                        Ok(None)
                    }
                }
            }
            Err(error) => {
                // A lookup error is not "not installed" and could mask a missing required
                // companion: only optional ones warn and skip.
                if required {
                    return Err(required_companion_failed(
                        companion_id,
                        crate::error::PackageErrorKind::Internal(error),
                    ));
                }
                log::warn!(
                    "site-patch-set: error looking up optional companion '{}' for '{}': {error}; skipping",
                    companion_id,
                    admitted_id
                );
                companion_projection_cache.insert(companion_id.clone(), CompanionOutcome::Missing);
                Ok(None)
            }
        }
    }

    /// The digest a companion composes at: under an active [`PatchSnapshot`](crate::patch::PatchSnapshot)
    /// its pin alone, else the recorded pin; `Ok(None)` = unpinned, which callers treat as not installed.
    ///
    /// The snapshot key ([`crate::patch::snapshot::companion_key`], shared with the freeze writer)
    /// pins a repository at a tag, matching the record's per-tag granularity.
    pub(super) async fn companion_pin(
        &self,
        companion_id: &ocx_oci::PackageRef,
    ) -> crate::Result<Option<ocx_oci::Digest>> {
        // No fallback to the record: a companion the freeze omitted must stay absent, or the build drifts.
        if let Some(snapshot) = self.patch_snapshot() {
            return Ok(snapshot
                .companions
                .get(&crate::patch::snapshot::companion_key(companion_id))
                .cloned());
        }
        // A version 3 snapshot freezes the same map; the manager holds it beside the world-2 inputs.
        if let Some(frozen) = self.patch_v2().and_then(|v2| v2.snapshot.as_ref()) {
            return Ok(frozen
                .companions
                .get(&crate::patch::snapshot::companion_key(companion_id))
                .cloned());
        }
        self.companion_pin_recorded(companion_id).await
    }

    /// The recorded companion pin, ignoring any snapshot: `ocx patch freeze` must snapshot live
    /// state, and reading through [`companion_pin`](Self::companion_pin) re-freezes its own output.
    pub(super) async fn companion_pin_recorded(
        &self,
        companion_id: &ocx_oci::PackageRef,
    ) -> crate::Result<Option<ocx_oci::Digest>> {
        let path = self.file_structure().patch_companion_path(companion_id);
        let Some(recorded) = super::patch_discovery::PatchTagMap::read_tag(&path, companion_id.tag_or_latest()).await?
        else {
            return Ok(None);
        };
        match ocx_oci::Digest::try_from(recorded.as_str()) {
            Ok(digest) => Ok(Some(digest)),
            Err(error) => {
                // A malformed record is unpinned, so a required companion still fails closed.
                log::warn!(
                    "site-patch-set: companion pin for '{}' has an invalid digest '{}': {error}; ignoring",
                    companion_id,
                    recorded
                );
                Ok(None)
            }
        }
    }

    /// A companion's installed `InstallInfo` at `top_digest`, its patch-tier pin, from the package store,
    /// network-free; `Ok(None)` when not installed locally.
    ///
    /// Never asks the local index for a pin: a same-repository package-tier tag pointer is
    /// somebody else's answer. `platform` is the one composed FOR (the caller's `-p`).
    pub(super) async fn find_companion_local_at(
        &self,
        companion_id: &ocx_oci::PackageRef,
        top_digest: &ocx_oci::Digest,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Option<InstallInfo>> {
        use super::common::find_in_store;

        let local_index = companion_manifest_index(self);

        // Cached top manifest: platform-select an image index; uncached falls through below.
        let top_id = companion_id.clone_with_digest(top_digest.clone());
        if let Some(top_manifest) = local_index.fetch_manifest(&top_id, IndexOperation::Query).await? {
            let pinned_id = match top_manifest {
                // Single-platform image: tag-store digest IS the platform manifest digest.
                (digest, ocx_oci::Manifest::Image(_)) => {
                    match ocx_oci::PinnedPackageRef::try_from(companion_id.clone_with_digest(digest)) {
                        Ok(id) => id,
                        Err(_) => return Ok(None),
                    }
                }
                // Select for the composed-FOR platform, not the host, or a companion with no host
                // leaf resolves absent and a required one fails closed.
                (_, ocx_oci::Manifest::ImageIndex(_)) => {
                    let selected_id = match local_index.select(&top_id, platform, IndexOperation::Query).await? {
                        SelectResult::Found(id) => id,
                        SelectResult::NotFound | SelectResult::PlatformNotFound { .. } => return Ok(None),
                        SelectResult::Ambiguous(_) => return Ok(None),
                        SelectResult::FeatureMismatch { .. } => return Ok(None),
                    };
                    match ocx_oci::PinnedPackageRef::try_from(selected_id) {
                        Ok(id) => id,
                        Err(_) => return Ok(None),
                    }
                }
            };
            let result = find_in_store(&self.file_structure().packages, &pinned_id)
                .await
                .map_err(crate::Error::from)?;
            return Ok(result);
        }

        // Uncached manifest: the pin may already be the platform digest (single-platform, or
        // `ocx patch test --companion-archive`); `find_in_store` decides, absent = `None`.
        let pinned_id = match ocx_oci::PinnedPackageRef::try_from(companion_id.clone_with_digest(top_digest.clone())) {
            Ok(id) => id,
            Err(_) => return Ok(None),
        };
        let result = find_in_store(&self.file_structure().packages, &pinned_id)
            .await
            .map_err(crate::Error::from)?;
        Ok(result)
    }

    /// GC roots from the site-patch tier, strictly offline; empty with no `[patches]`.
    ///
    /// `scope` picks which pins count ([`PatchRootScope`]). `Recorded` picks `platform`'s child of a
    /// multi-platform companion; `RecordedAndSnapshot`, the GC's, roots every child.
    /// `project_bases` joins the installed bases: project installs link nothing under `symlinks/`,
    /// so their lock entries are bases only through it, identified for the same `platform`.
    /// Every base's installed dependency closure is a base too, as compose matches it.
    ///
    /// # Errors
    ///
    /// Returns an error if the local filesystem state cannot be read.
    pub async fn resolve_site_patch_roots(
        &self,
        platform: &ocx_oci::Platform,
        scope: PatchRootScope,
        project_bases: &[ocx_oci::PackageRef],
    ) -> crate::Result<SitePatchRoots> {
        let Some(patches) = self.patches() else {
            return Ok(SitePatchRoots::default());
        };

        let file_structure = self.file_structure();
        let blob_store = &file_structure.blobs;
        let symlink_root = file_structure.symlinks.root().to_path_buf();

        // Same reader as `find_companion_local_at`, so GC roots and compose derive from one answer.
        let local_index = companion_manifest_index(self);

        let installed_base_ids = super::patch_sync::with_dependency_bases(
            self,
            super::patch_sync::union_bases(
                super::patch_sync::enumerate_installed_bases(self).await?,
                project_bases.iter().cloned(),
            ),
        )
        .await?;
        let _ = symlink_root;

        let mut companion_set: Vec<ocx_oci::PackageRef> = Vec::new();
        let mut descriptor_digests: Vec<(String, ocx_oci::Digest)> = Vec::new();
        let mut descriptor_pins: Vec<(String, ocx_oci::Digest)> = Vec::new();

        // Load the global descriptor once, then match its rules per installed base; an empty
        // base identifier would match only catch-all rules, never scoped ones.
        let global_id = super::patch_discovery::global_descriptor_id(patches);
        let global_tags_path = file_structure.patch_descriptor_path(&global_id);

        let (global_descriptor_opt, global_manifest_digest) = collect_descriptor_digests(
            blob_store,
            // Bare-host registry, as in `build_site_patch_set`.
            global_id.registry(),
            &global_tags_path,
            &mut descriptor_digests,
        )
        .await?;
        seed_snapshot_descriptor_digests(
            self,
            scope,
            blob_store,
            &global_id,
            global_manifest_digest.as_ref(),
            &mut descriptor_digests,
        )
        .await;
        if let Some(manifest_digest) = global_manifest_digest {
            descriptor_pins.push((descriptor_source_key(&global_id), manifest_digest));
        }

        if let Some(ref global_descriptor) = global_descriptor_opt {
            for base_id in &installed_base_ids {
                for companion_entry in global_descriptor.collect_companions(base_id, patches.required) {
                    companion_set.push(companion_entry.identifier);
                }
            }
        }

        for base_id in &installed_base_ids {
            let pkg_specific_id = super::patch_discovery::patch_descriptor_id(patches, base_id);
            let pkg_tags_path = file_structure.patch_descriptor_path(&pkg_specific_id);

            let (pkg_descriptor_opt, pkg_manifest_digest) = collect_descriptor_digests(
                blob_store,
                pkg_specific_id.registry(),
                &pkg_tags_path,
                &mut descriptor_digests,
            )
            .await?;
            seed_snapshot_descriptor_digests(
                self,
                scope,
                blob_store,
                &pkg_specific_id,
                pkg_manifest_digest.as_ref(),
                &mut descriptor_digests,
            )
            .await;
            if let Some(manifest_digest) = pkg_manifest_digest {
                descriptor_pins.push((descriptor_source_key(&pkg_specific_id), manifest_digest));
            }

            if let Some(ref pkg_descriptor) = pkg_descriptor_opt {
                for companion_entry in pkg_descriptor.collect_companions(base_id, patches.required) {
                    companion_set.push(companion_entry.identifier);
                }
            }
        }

        // The patch tier pins the TOP manifest digest; the package store keys by the PLATFORM digest.
        let mut companions: Vec<ocx_oci::PinnedPackageRef> = Vec::new();
        companion_set.sort_by_key(|id| id.to_string());
        companion_set.dedup_by_key(|id| id.to_string());

        for companion_id in &companion_set {
            // The RECORDED pin: freeze builds its snapshot from these roots, so reading through a
            // snapshot re-freezes its own output. Snapshot pins are added below, never instead.
            let top_digest = match self.companion_pin_recorded(companion_id).await {
                Ok(Some(digest)) => digest,
                Ok(None) => {
                    log::debug!(
                        "resolve-site-patch-roots: companion '{}' has no patch-tier pin; skipping",
                        companion_id
                    );
                    continue;
                }
                Err(error) => {
                    log::debug!(
                        "resolve-site-patch-roots: error reading the patch pin for companion '{}': {error}; skipping",
                        companion_id
                    );
                    continue;
                }
            };

            companions.extend(resolve_companion_pinned(&local_index, companion_id, &top_digest, platform, scope).await);
        }

        // GC only: every snapshot-pinned companion is a root, read from the snapshot's own map,
        // since a sync may have advanced both the recorded digest and the rule naming it.
        for (companion_id, top_digest) in snapshot_companion_roots(self, scope) {
            companions
                .extend(resolve_companion_pinned(&local_index, &companion_id, &top_digest, platform, scope).await);
        }

        companions.sort_by_key(|pinned| pinned.to_string());
        companions.dedup_by_key(|pinned| pinned.to_string());

        descriptor_digests.sort_by_key(|(registry, digest)| format!("{registry}/{digest}"));
        descriptor_digests.dedup_by_key(|(registry, digest)| format!("{registry}/{digest}"));

        // One pin per source: installed tags of one repository share a descriptor source.
        descriptor_pins.sort_by(|(left, _), (right, _)| left.cmp(right));
        descriptor_pins.dedup_by(|(left, _), (right, _)| left == right);

        Ok(SitePatchRoots {
            companions,
            descriptors: descriptor_digests,
            descriptor_pins,
        })
    }
}

/// GC roots of the rule-set world (ADR § 7.12.4).
#[derive(Debug, Default)]
pub(crate) struct RuleSetRoots {
    /// Companions a rooted rule set names, at the digest their pin records.
    pub companions: Vec<ocx_oci::PinnedPackageRef>,
    /// `(registry, digest)` of every rooted rule-set manifest and config blob.
    pub blobs: Vec<(String, ocx_oci::Digest)>,
    /// Distinct rule-set digests that only a `digest.*` pin holds and nothing roots: `ocx clean` collects them.
    pub unrooted: usize,
}

/// What the rule-set root walk decided.
#[derive(Debug)]
pub(crate) enum RuleSetRootsOutcome {
    Roots(RuleSetRoots),
    /// A pin or a rooted rule set cannot be read: collect nothing (fail closed).
    RetainAll,
}

impl PackageManager {
    /// A pin failure as `ocx clean` words it: the configured source whose pin directory holds the file first,
    /// then the file; a pin no configured source names falls back to the file alone.
    fn pin_error_with_source(&self, error: &crate::patch::admit::PinError) -> String {
        use crate::patch::admit::PinError;
        let (PinError::Io { path, .. } | PinError::UnknownFormat { path } | PinError::Malformed { path, .. }) = error
        else {
            return error.to_string();
        };
        let source = self.patch_v2().and_then(|v2| {
            v2.sources.iter().find(|source| {
                ocx_oci::PackageRef::parse_with_default_registry(source, self.default_registry())
                    .is_ok_and(|location| crate::patch::admit::is_pin_of(self.file_structure(), &location, path))
            })
        });
        match source {
            Some(source) => format!("rule source '{source}': {error}"),
            None => error.to_string(),
        }
    }

    /// Roots of the rule-set world, strictly offline and independent of the version 1 `[patches]` tier.
    ///
    /// Rooted: every `tag.*` pin, every `digest.*` pin the folded sources or the active snapshot name, and every
    /// version 3 snapshot entry; with each manifest its config blob, and every companion any rule of a rooted rule
    /// set names. Clean needs no matcher, no facts and no Starlark, so it can never collect a companion an
    /// installed base still needs.
    ///
    /// # Errors
    ///
    /// Only an unreadable local state directory that is not a pin (those retain everything).
    pub(crate) async fn resolve_rule_set_roots(
        &self,
        platform: &ocx_oci::Platform,
        scope: PatchRootScope,
    ) -> crate::Result<RuleSetRootsOutcome> {
        use crate::patch::admit::{PinKey, all_pins};
        let retain_all = |what: String| {
            log::warn!("`ocx clean` keeps everything: {what}; run `ocx patch sync` to restore it");
            Ok(RuleSetRootsOutcome::RetainAll)
        };
        let pins = match all_pins(self.file_structure()) {
            Ok(pins) => pins,
            Err(error) => return retain_all(self.pin_error_with_source(&error)),
        };
        let v2 = self.patch_v2();
        let named_digests: HashSet<ocx_oci::Digest> = v2
            .iter()
            .flat_map(|v2| {
                let written = v2.sources.iter().filter_map(|source| {
                    ocx_oci::PackageRef::parse_with_default_registry(source, self.default_registry())
                        .ok()
                        .and_then(|location| location.digest())
                });
                let frozen = v2
                    .snapshot
                    .iter()
                    .flat_map(|snapshot| snapshot.rule_sets.iter().map(|entry| entry.digest.clone()));
                written.chain(frozen).collect::<Vec<_>>()
            })
            .collect();

        let mut roots = RuleSetRoots::default();
        let mut companions: Vec<ocx_oci::PackageRef> = Vec::new();
        // A freeze copies a tag pin to a `digest.*` file: that digest is rooted through the tag, not unrooted.
        let mut rooted_digests: HashSet<ocx_oci::Digest> = named_digests.clone();
        rooted_digests.extend(
            pins.iter()
                .filter(|(_, key, _)| matches!(key, PinKey::Tag(_)))
                .map(|(_, _, pin)| pin.digest.clone()),
        );
        roots.unrooted = pins
            .iter()
            .filter(|(_, key, pin)| matches!(key, PinKey::Digest(_)) && !rooted_digests.contains(&pin.digest))
            .map(|(_, _, pin)| &pin.digest)
            .collect::<HashSet<_>>()
            .len();
        for (repository, key, pin) in &pins {
            let rooted = match key {
                PinKey::Tag(_) => true,
                PinKey::Digest(digest) => named_digests.contains(digest),
            };
            if !rooted {
                continue;
            }
            match self.read_rooted_rule_set(repository, &pin.digest).await {
                Ok((blobs, rule_set)) => {
                    roots.blobs.extend(blobs);
                    companions.extend(crate::patch::rule_set::named_companions(&rule_set));
                }
                Err(reason) => return retain_all(format!("rule set {} is unreadable ({reason})", pin.digest)),
            }
        }
        // A frozen entry roots its blobs when they are stored; one that is not stored yet is simply fetched later.
        if let Some(snapshot) = v2.and_then(|v2| v2.snapshot.as_ref()) {
            for entry in &snapshot.rule_sets {
                let Ok(location) =
                    ocx_oci::PackageRef::parse_with_default_registry(&entry.source, self.default_registry())
                else {
                    continue;
                };
                if let Ok((blobs, rule_set)) = self
                    .read_rooted_rule_set(&location.without_specifiers(), &entry.digest)
                    .await
                {
                    roots.blobs.extend(blobs);
                    companions.extend(crate::patch::rule_set::named_companions(&rule_set));
                }
            }
        }

        let local_index = companion_manifest_index(self);
        companions.sort_by_key(ToString::to_string);
        companions.dedup();
        for companion in &companions {
            // A record that is present but unreadable is not an unpinned companion: keep everything.
            let record = self.file_structure().patch_companion_path(companion);
            match std::fs::read(&record) {
                Ok(bytes) if serde_json::from_slice::<std::collections::BTreeMap<String, String>>(&bytes).is_err() => {
                    return retain_all(format!("companion pin {} is not readable", record.display()));
                }
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return retain_all(format!("companion pin {} is not readable ({error})", record.display()));
                }
                _ => {}
            }
            let Ok(Some(top)) = self.companion_pin_recorded(companion).await else {
                continue;
            };
            roots
                .companions
                .extend(resolve_companion_pinned(&local_index, companion, &top, platform, scope).await);
        }
        // `Recorded` (freeze) never reads through the snapshot, or a re-freeze would copy its own output.
        let snapshot_companions = v2
            .and_then(|v2| v2.snapshot.as_ref())
            .filter(|_| scope == PatchRootScope::RecordedAndSnapshot);
        if let Some(snapshot) = snapshot_companions {
            for (key, top) in &snapshot.companions {
                let Some(companion) = crate::patch::snapshot::companion_key_identifier(key) else {
                    continue;
                };
                roots
                    .companions
                    .extend(resolve_companion_pinned(&local_index, &companion, top, platform, scope).await);
            }
        }
        roots.companions.sort_by_key(ToString::to_string);
        roots.companions.dedup_by_key(|pinned| pinned.to_string());
        roots
            .blobs
            .sort_by_key(|(registry, digest)| format!("{registry}/{digest}"));
        roots.blobs.dedup();
        Ok(RuleSetRootsOutcome::Roots(roots))
    }

    /// Companions a rule-set world freezes: the recorded pin of every companion a rooted rule set names.
    ///
    /// # Errors
    ///
    /// [`PatchError::SourceUnsynced`](crate::patch::PatchError::SourceUnsynced) when a pin or rule set is unreadable.
    pub async fn resolve_rule_set_companions(
        &self,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Vec<ocx_oci::PinnedPackageRef>> {
        match self.resolve_rule_set_roots(platform, PatchRootScope::Recorded).await? {
            RuleSetRootsOutcome::Roots(roots) => Ok(roots.companions),
            RuleSetRootsOutcome::RetainAll => {
                Err(crate::patch::PatchError::unsynced("rule sets", "a pin or rule set is unreadable").into())
            }
        }
    }

    /// One rooted rule set: its two blobs and its parsed document, read from local state only.
    async fn read_rooted_rule_set(
        &self,
        repository: &ocx_oci::PackageRef,
        manifest_digest: &ocx_oci::Digest,
    ) -> Result<(Vec<(String, ocx_oci::Digest)>, crate::patch::rule_set::RuleSet), String> {
        let pin = crate::patch::admit::Pin {
            reference: repository.to_string(),
            digest: manifest_digest.clone(),
            version: None,
            verified_by: Vec::new(),
        };
        let (config_digest, bytes) = self.read_rule_set_document(repository, &pin).await?;
        let rule_set = crate::patch::rule_set::read_published(&bytes, crate::patch::rule_set::SUPPORTED_API)
            .map_err(|error| error.to_string())?;
        let registry = repository.registry().to_owned();
        Ok((
            vec![(registry.clone(), manifest_digest.clone()), (registry, config_digest)],
            rule_set,
        ))
    }
}

/// Size of a chain manifest: the on-disk blob when the home holds it, else the length of the bytes the index serves.
///
/// A view that writes nothing (`inspect`) leaves a cold home with no blob, and the size must not depend on that.
/// Only a manager built for a size-printing report asks the index again; an install or exec makes no request for a
/// display-only size.
async fn manifest_size(manager: &PackageManager, pinned: &ocx_oci::PinnedPackageRef) -> i64 {
    let size = blob_data_size(manager.file_structure(), pinned).await;
    if size >= 0 || !manager.reports_chain_sizes {
        return size;
    }
    match manager.index().fetch_manifest_raw_bytes(pinned.as_identifier()).await {
        Ok(Some((bytes, _, _))) => i64::try_from(bytes.len()).unwrap_or(i64::MAX),
        _ => size,
    }
}

/// Size of a chain blob's on-disk `data` file, or `-1` when it cannot be stat'd.
///
/// An unlocked `metadata()` suffices: the value is display-only and the store is
/// content-addressed, so a concurrent rewrite cannot change the size.
async fn blob_data_size(
    file_structure: &ocx_store::file_structure::FileStructure,
    pinned: &ocx_oci::PinnedPackageRef,
) -> i64 {
    let path = file_structure.blobs.data(pinned.registry(), &pinned.digest());
    match tokio::fs::metadata(&path).await {
        Ok(meta) => i64::try_from(meta.len()).unwrap_or(i64::MAX),
        Err(error) => {
            log::debug!("Could not stat chain blob '{}': {error}.", path.display());
            -1
        }
    }
}

/// Outcome of a descriptor load from the tag store + CAS.
#[derive(Debug)]
pub(super) enum DescriptorLoadResult {
    /// Never looked, or looked and found none: skip silently.
    NotPresent,
    /// Read and parsed; carries the tag-store manifest digest so callers skip a second read.
    Loaded(ocx_oci::Digest, PatchDescriptor),
    /// The tag store says a descriptor exists but the CAS blob is missing or unreadable:
    /// tampering, never "no patch", so a required caller fails closed. The digest is `None`
    /// when the stored string is malformed; GC roots a `Some` digest.
    Corrupt(crate::Error, Option<ocx_oci::Digest>),
}

/// Load the [`PatchDescriptor`] recorded at `tags_path`, offline.
pub(super) async fn load_descriptor_for_id(
    blob_store: &ocx_store::file_structure::BlobStore,
    registry: &str,
    tags_path: &std::path::Path,
) -> crate::Result<DescriptorLoadResult> {
    use super::patch_discovery::{PatchDiscoveryState, PatchTagMap, load_descriptor_from_cas};

    let state = PatchTagMap::read(tags_path).await?;
    match state {
        PatchDiscoveryState::NeverLooked | PatchDiscoveryState::LookedNoDescriptor => {
            Ok(DescriptorLoadResult::NotPresent)
        }
        PatchDiscoveryState::LookedHasDescriptor { manifest_digest } => {
            let digest = match ocx_oci::Digest::try_from(manifest_digest.as_str()) {
                Ok(d) => d,
                Err(_) => {
                    // A malformed stored digest is corruption too; `None` = no manifest blob to protect.
                    let corrupt_err =
                        crate::Error::Digest(ocx_oci::digest::error::DigestError::Invalid(manifest_digest.clone()));
                    return Ok(DescriptorLoadResult::Corrupt(corrupt_err, None));
                }
            };
            match load_descriptor_from_cas(blob_store, registry, &digest).await {
                Ok(descriptor) => Ok(DescriptorLoadResult::Loaded(digest, descriptor)),
                // Carry the digest so GC still protects the manifest blob.
                Err(error) => Ok(DescriptorLoadResult::Corrupt(error, Some(digest))),
            }
        }
    }
}

/// The host platform, the way every ambient (no `-p`) compose path resolves it.
///
/// Test call sites pass this to `resolve_env` so the companion selection they
/// exercise is the one production performs on the same host.
#[cfg(test)]
impl PackageManager {
    /// [`find_companion_local_at`](Self::find_companion_local_at) at the companion's own pin; `Ok(None)` when unpinned.
    async fn find_companion_local(
        &self,
        companion_id: &ocx_oci::PackageRef,
        platform: &ocx_oci::Platform,
    ) -> crate::Result<Option<InstallInfo>> {
        let Some(top_digest) = self.companion_pin(companion_id).await? else {
            return Ok(None);
        };
        self.find_companion_local_at(companion_id, &top_digest, platform).await
    }
}

/// Load a descriptor, frozen under an active snapshot: its manifest digest comes from the
/// snapshot's per-source pin ([`descriptor_source_key`]), from the CAS or fetched at that digest,
/// bypassing the live tag store. A source absent from the snapshot is `NotPresent`, so a
/// post-freeze `ocx patch sync` cannot change what a frozen build composes. No snapshot: the tier
/// floats, read offline from recorded state.
async fn load_descriptor_frozen_or_live(
    manager: &PackageManager,
    descriptor_id: &ocx_oci::PackageRef,
    tags_path: &std::path::Path,
) -> crate::Result<DescriptorLoadResult> {
    // The descriptor id's bare-host registry, where `fetch_and_persist_descriptor` persists;
    // the path-prefixed `patches.registry` would look in the wrong directory.
    let registry = descriptor_id.registry();
    let Some(snapshot) = manager.patch_snapshot() else {
        return load_descriptor_for_id(&manager.file_structure().blobs, registry, tags_path).await;
    };

    match snapshot.descriptors.get(&descriptor_source_key(descriptor_id)) {
        Some(manifest_digest) => {
            match super::patch_discovery::load_snapshot_descriptor(manager, descriptor_id, manifest_digest).await {
                Ok(descriptor) => Ok(DescriptorLoadResult::Loaded(manifest_digest.clone(), descriptor)),
                // Carry the digest so a required tier fails closed instead of dropping the overlay.
                Err(error) => Ok(DescriptorLoadResult::Corrupt(error, Some(manifest_digest.clone()))),
            }
        }
        None => Ok(DescriptorLoadResult::NotPresent),
    }
}

/// Merge global then package-specific companions for `base_id`; on the same companion
/// identifier the package-specific entry wins, as in install-time discovery.
fn merge_companions(
    base_id: &ocx_oci::PackageRef,
    tier_required_default: bool,
    global_descriptor: Option<&PatchDescriptor>,
    pkg_descriptor: Option<&PatchDescriptor>,
) -> Vec<crate::patch::CompanionEntry> {
    use std::collections::HashMap;

    let mut companion_order: Vec<ocx_oci::PackageRef> = Vec::new();
    let mut companion_map: HashMap<ocx_oci::PackageRef, crate::patch::CompanionEntry> = HashMap::new();

    for descriptor in [global_descriptor, pkg_descriptor].into_iter().flatten() {
        for entry in descriptor.collect_companions(base_id, tier_required_default) {
            if !companion_map.contains_key(&entry.identifier) {
                companion_order.push(entry.identifier.clone());
            }
            companion_map.insert(entry.identifier.clone(), entry);
        }
    }

    companion_order
        .into_iter()
        .filter_map(|id| companion_map.remove(&id))
        .collect()
}

/// Folds `more` into `into` by companion identity: the first position and rule are kept, and a
/// companion any identity requires stays required.
fn union_companions(into: &mut Vec<crate::patch::CompanionEntry>, more: Vec<crate::patch::CompanionEntry>) {
    for entry in more {
        match into.iter_mut().find(|existing| existing.identifier == entry.identifier) {
            Some(existing) => existing.required |= entry.required,
            None => into.push(entry),
        }
    }
}

/// Restore an installed base's real registry hostname from its root document.
///
/// Store slugs are lossy for port hosts (`localhost:5000` -> `localhost_5000`); the index root
/// keeps the canonical `oci://` pointer (`adr_index_indirection.md` § A2, § C3). Any read or
/// parse miss returns the slug form, which still matches catch-all rules.
/// ponytail: a port host an index routes elsewhere stays in slug form, so a
/// `localhost:5000/...` rule misses it; upgrade by reading the index sources.
pub(super) async fn recover_base_with_real_registry(
    snapshot: &ocx_index::IndexStore,
    slug_base_id: &ocx_oci::PackageRef,
) -> ocx_oci::PackageRef {
    let real_registry = match snapshot
        .read_root_document_bytes(slug_base_id.registry(), slug_base_id.repository())
        .await
    {
        Ok(Some(bytes)) => serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|value| value.get("repository").and_then(|r| r.as_str()).map(str::to_owned))
            .and_then(|repository| ocx_oci::OciIdentifier::parse_repository_pointer(&repository).ok())
            .map(|location| location.registry().to_string()),
        Ok(None) | Err(_) => None,
    };
    // Accept only a host that un-slugs this directory: an index-routed root names a physical
    // location elsewhere, which must never become package identity.
    match real_registry {
        Some(registry)
            if registry != slug_base_id.registry()
                && ocx_store::file_structure::slugify(&registry)
                    == ocx_store::file_structure::slugify(slug_base_id.registry()) =>
        {
            ocx_oci::PackageRef::new_registry(slug_base_id.repository(), &registry)
                .clone_with_tag(slug_base_id.tag_or_latest())
        }
        _ => slug_base_id.clone(),
    }
}

/// Recursively collect one `PackageRef` per `candidates/{tag}` under `dir`, with the
/// registry slug as registry:
/// ```text
/// {symlink_root}/{registry_slug}/{repo_component_1}/.../candidates/{tag}
/// ```
///
/// # Errors
///
/// Only on unexpected filesystem I/O failures; a `NotFound` directory yields `Ok`.
pub(super) async fn collect_candidates_from_dir(
    dir: &std::path::Path,
    registry_slug: &str,
    repo_components: &mut Vec<String>,
    out: &mut Vec<ocx_oci::PackageRef>,
) -> crate::Result<()> {
    let dir_name = match dir.file_name().and_then(|n| n.to_str()) {
        Some(name) => name.to_string(),
        None => return Ok(()),
    };

    if dir_name == "candidates" {
        let mut entries = match tokio::fs::read_dir(dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(crate::Error::InternalFile(dir.to_path_buf(), error)),
        };
        let repo = repo_components.join("/");
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| crate::Error::InternalFile(dir.to_path_buf(), e))?
        {
            let tag = entry.file_name().to_string_lossy().to_string();
            if tag.is_empty() {
                continue;
            }
            // Slug as registry: `patch_descriptor_path` slugifies the same way, so lookups match.
            let base_id = ocx_oci::PackageRef::new_registry(&repo, registry_slug).clone_with_tag(&tag);
            out.push(base_id);
        }
        return Ok(());
    }

    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(crate::Error::InternalFile(dir.to_path_buf(), error)),
    };
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|e| crate::Error::InternalFile(dir.to_path_buf(), e))?
    {
        let child_path = entry.path();
        let child_name = entry.file_name().to_string_lossy().to_string();
        match entry.file_type().await {
            Ok(file_type) if file_type.is_dir() => {}
            Ok(file_type) if file_type.is_symlink() => {
                // Never follow symlinks (e.g. `current`).
                continue;
            }
            _ => continue,
        }
        // Never push `candidates` into `repo_components`, or the base becomes
        // `cmake/candidates:3.28` and fails scoped descriptor rule matching.
        if child_name == "candidates" {
            Box::pin(collect_candidates_from_dir(
                &child_path,
                registry_slug,
                repo_components,
                out,
            ))
            .await?;
        } else {
            repo_components.push(child_name);
            Box::pin(collect_candidates_from_dir(
                &child_path,
                registry_slug,
                repo_components,
                out,
            ))
            .await?;
            repo_components.pop();
        }
    }
    Ok(())
}

/// Canonical `registry/repository` key of a patch descriptor source. `ocx patch freeze` and
/// [`PackageManager::build_site_patch_set`] must derive it from the same descriptor ids, or a
/// frozen build looks up keys the freeze never wrote.
pub(super) fn descriptor_source_key(descriptor_id: &ocx_oci::PackageRef) -> String {
    format!("{}/{}", descriptor_id.registry(), descriptor_id.repository())
}

/// Load a descriptor, append its blob digests to `descriptor_digests`, and return it with its
/// manifest digest; both `None` unless cleanly loaded, since freeze cannot pin unreadable bytes.
///
/// A corrupt descriptor is debug-logged and skipped, not fail-closed, with its parseable manifest
/// digest still rooted: over-collecting a needed companion is harmful, an orphan is safe.
async fn collect_descriptor_digests(
    blob_store: &ocx_store::file_structure::BlobStore,
    registry: &str,
    tags_path: &std::path::Path,
    descriptor_digests: &mut Vec<(String, ocx_oci::Digest)>,
) -> crate::Result<(Option<PatchDescriptor>, Option<ocx_oci::Digest>)> {
    let load_result = load_descriptor_for_id(blob_store, registry, tags_path).await?;

    let (manifest_digest, descriptor) = match load_result {
        DescriptorLoadResult::NotPresent => return Ok((None, None)),
        DescriptorLoadResult::Corrupt(error, manifest_digest_opt) => {
            log::debug!("resolve-site-patch-roots: descriptor corrupt (best-effort GC root): {error}");
            if let Some(manifest_digest) = manifest_digest_opt {
                descriptor_digests.push((registry.to_string(), manifest_digest));
            }
            return Ok((None, None));
        }
        DescriptorLoadResult::Loaded(manifest_digest, descriptor) => (manifest_digest, descriptor),
    };

    push_descriptor_blob_digests(blob_store, registry, &manifest_digest, descriptor_digests).await;

    Ok((Some(descriptor), Some(manifest_digest)))
}

/// Every companion an active freeze pins, as `(identifier, top digest)`; empty under
/// [`PatchRootScope::Recorded`] or with no snapshot.
///
/// Read from the snapshot's own map, not the descriptor-derived set, so a companion the live
/// descriptor has since dropped stays rooted. The advisory tag is kept so one repository
/// frozen at two tags seeds both digests.
pub(super) fn snapshot_companion_roots(
    manager: &PackageManager,
    scope: PatchRootScope,
) -> Vec<(ocx_oci::PackageRef, ocx_oci::Digest)> {
    if scope != PatchRootScope::RecordedAndSnapshot {
        return Vec::new();
    }
    let Some(snapshot) = manager.patch_snapshot() else {
        return Vec::new();
    };
    snapshot
        .companions
        .iter()
        .filter_map(|(key, digest)| Some((crate::patch::snapshot::companion_key_identifier(key)?, digest.clone())))
        .collect()
}

/// Root the blob digests of a snapshot-pinned descriptor: compose loads it by the SNAPSHOT
/// digest, so record-only roots collect it once a sync advances the record.
async fn seed_snapshot_descriptor_digests(
    manager: &PackageManager,
    scope: PatchRootScope,
    blob_store: &ocx_store::file_structure::BlobStore,
    descriptor_id: &ocx_oci::PackageRef,
    recorded_manifest: Option<&ocx_oci::Digest>,
    descriptor_digests: &mut Vec<(String, ocx_oci::Digest)>,
) {
    if scope != PatchRootScope::RecordedAndSnapshot {
        return;
    }
    let Some(snapshot) = manager.patch_snapshot() else {
        return;
    };
    let Some(pinned) = snapshot.descriptors.get(&descriptor_source_key(descriptor_id)) else {
        return;
    };
    if recorded_manifest == Some(pinned) {
        return;
    }
    push_descriptor_blob_digests(blob_store, descriptor_id.registry(), pinned, descriptor_digests).await;
}

/// The local-only, network-free reader compose (`find_companion_local_at`) and GC/freeze
/// (`resolve_site_patch_roots`) resolve a recorded pin through.
///
/// `read_only_view` stops blob-store recovery self-healing into `o/`, which would re-create
/// the directory the pin move emptied.
fn companion_manifest_index(manager: &PackageManager) -> ocx_index::Index {
    ocx_index::Index::from_chained_with_content_store(
        ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: manager.effective_index_store(),
        }),
        Vec::new(),
        ocx_index::ChainMode::Offline,
        manager.file_structure().blobs.clone(),
    )
    .read_only_view()
}

/// Resolve a companion top digest to the pinned identifiers the package store keys by; empty if
/// unresolvable locally. `Recorded` answers as `find_companion_local_at` does for `platform`.
///
/// Keeps `companion_id`'s advisory tag: freeze keys its snapshot per tag, so a tagless pin
/// collapses a repository frozen at two tags into one companion.
async fn resolve_companion_pinned(
    local_index: &ocx_index::Index,
    companion_id: &ocx_oci::PackageRef,
    top_digest: &ocx_oci::Digest,
    platform: &ocx_oci::Platform,
    scope: PatchRootScope,
) -> Vec<ocx_oci::PinnedPackageRef> {
    fn pin(
        repository: &str,
        registry: &str,
        digest: ocx_oci::Digest,
        companion_id: &ocx_oci::PackageRef,
    ) -> Option<ocx_oci::PinnedPackageRef> {
        let mut pinned_id = ocx_oci::PackageRef::new_registry(repository, registry);
        if let Some(tag) = companion_id.tag() {
            pinned_id = pinned_id.clone_with_tag(tag);
        }
        ocx_oci::PinnedPackageRef::try_from(pinned_id.clone_with_digest(digest))
            .inspect_err(|_| {
                log::debug!(
                    "resolve-site-patch-roots: could not pin companion '{}'; skipping",
                    companion_id
                );
            })
            .ok()
    }

    let top_id = companion_id.clone_with_digest(top_digest.clone());
    match local_index
        .fetch_manifest(&top_id, ocx_index::IndexOperation::Query)
        .await
    {
        Ok(Some((_, ocx_oci::Manifest::Image(_)))) => pin(
            companion_id.repository(),
            companion_id.registry(),
            top_digest.clone(),
            companion_id,
        )
        .into_iter()
        .collect(),
        // GC keeps every build, not only the host's: `pull -p` installs others, and an absent one roots nothing.
        Ok(Some((_, ocx_oci::Manifest::ImageIndex(index)))) if scope == PatchRootScope::RecordedAndSnapshot => index
            .manifests
            .iter()
            .filter_map(|entry| ocx_oci::Digest::try_from(entry.digest.as_str()).ok())
            .filter_map(|digest| pin(companion_id.repository(), companion_id.registry(), digest, companion_id))
            .collect(),
        Ok(Some((_, ocx_oci::Manifest::ImageIndex(_)))) => {
            let selected_id = match local_index
                .select(&top_id, platform, ocx_index::IndexOperation::Query)
                .await
            {
                Ok(SelectResult::Found(id)) => id,
                Ok(
                    SelectResult::NotFound
                    | SelectResult::PlatformNotFound { .. }
                    | SelectResult::Ambiguous(_)
                    | SelectResult::FeatureMismatch { .. },
                ) => {
                    log::debug!(
                        "resolve-site-patch-roots: could not select platform for companion '{}'; skipping",
                        companion_id
                    );
                    return Vec::new();
                }
                Err(error) => {
                    log::debug!(
                        "resolve-site-patch-roots: error selecting platform for companion '{}': {error}; skipping",
                        companion_id
                    );
                    return Vec::new();
                }
            };
            let Some(platform_digest) = selected_id.digest() else {
                log::debug!(
                    "resolve-site-patch-roots: selected '{}' missing digest; skipping",
                    companion_id
                );
                return Vec::new();
            };
            pin(
                selected_id.repository(),
                selected_id.registry(),
                platform_digest,
                companion_id,
            )
            .into_iter()
            .collect()
        }
        Ok(None) => {
            // Absent manifest blob: the top digest is exact for single-platform, best-effort otherwise.
            log::debug!(
                "resolve-site-patch-roots: manifest blob absent for '{}'; using tag-store digest as fallback",
                companion_id
            );
            pin(
                companion_id.repository(),
                companion_id.registry(),
                top_digest.clone(),
                companion_id,
            )
            .into_iter()
            .collect()
        }
        Err(error) => {
            log::debug!(
                "resolve-site-patch-roots: error reading manifest for companion '{}': {error}; skipping",
                companion_id
            );
            Vec::new()
        }
    }
}

/// Push a descriptor manifest digest and every layer digest it names onto the GC roots,
/// shared by the recorded and snapshot walks so both retain the same blob set.
async fn push_descriptor_blob_digests(
    blob_store: &ocx_store::file_structure::BlobStore,
    registry: &str,
    manifest_digest: &ocx_oci::Digest,
    descriptor_digests: &mut Vec<(String, ocx_oci::Digest)>,
) {
    descriptor_digests.push((registry.to_string(), manifest_digest.clone()));

    let data_path = blob_store.path(registry, manifest_digest).join("data");
    match tokio::fs::read(&data_path).await {
        Ok(bytes) => {
            if let Ok(manifest_value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(layers) = manifest_value.get("layers").and_then(|v| v.as_array())
            {
                for layer in layers {
                    if let Some(digest_str) = layer.get("digest").and_then(|v| v.as_str())
                        && let Ok(layer_digest) = ocx_oci::Digest::try_from(digest_str)
                    {
                        descriptor_digests.push((registry.to_string(), layer_digest));
                    }
                }
            }
        }
        Err(error) => {
            log::debug!(
                "resolve-site-patch-roots: could not re-read manifest blob for layer digest extraction: {error}; manifest digest retained"
            );
        }
    }
}

// Specification tests for `PackageManager::resolve` and its chain-accumulation invariants.
#[cfg(test)]
mod spec_tests {
    use tempfile::TempDir;

    use super::ChainRole;
    use crate::{PackageManager, test_support::manifest_source::FakeManifestSource};
    use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
    use ocx_oci::{self, Algorithm, Digest, PackageRef};
    use ocx_store::file_structure::FileStructure;

    const REGISTRY: &str = "example.com";
    const REPO: &str = "cmake";
    const TAG: &str = "3.28";
    const CONFIG_DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
    const FLAT_MANIFEST_JSON: &str = r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","config":{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","size":2},"layers":[]}"#;

    fn tagged_id() -> PackageRef {
        PackageRef::new_registry(REPO, REGISTRY).clone_with_tag(TAG)
    }

    fn linux_amd64() -> ocx_oci::Platform {
        "linux/amd64".parse().unwrap()
    }

    /// The snapshot store the manager's LocalIndex reads from — the default
    /// machine-local home under the temp root (`index/`).
    fn index_store(dir: &TempDir) -> IndexStore {
        IndexStore::machine_local(&FileStructure::with_root(dir.path().to_path_buf()))
    }

    /// Build an offline `PackageManager` whose local index reads from the
    /// snapshot home under `dir`. Seed with `seed_object`/`seed_tag` (a
    /// dispatch-shaped fixture, A3) before calling this.
    fn make_manager(dir: &TempDir) -> PackageManager {
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&fs),
            }),
            Vec::new(),
            ChainMode::Offline,
        );
        PackageManager::new(fs, index, None, REGISTRY)
    }

    /// Build a `PackageManager` chained to `source` under `ChainMode::Default`
    /// so a resolve that needs leaf content recovers it via the fake source.
    fn make_manager_with_source(dir: &TempDir, source: FakeManifestSource) -> PackageManager {
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&fs),
            }),
            vec![Index::from_impl(source)],
            ChainMode::Default,
        );
        PackageManager::new(fs, index, None, REGISTRY)
    }

    /// Write `bytes` verbatim into the snapshot dispatch-object CAS under
    /// their own digest (the A3 write invariant — bytes hash to filename)
    /// and return it. Dispatch-shaped fixtures only (image indexes) — a leaf
    /// manifest is never locally cached, so this helper is not valid for one.
    async fn seed_object(store: &IndexStore, bytes: &[u8]) -> Digest {
        let digest = Algorithm::Sha256.hash(bytes);
        store
            .write_dispatch_object(REGISTRY, REPO, &digest, bytes)
            .await
            .unwrap();
        digest
    }

    /// Author a DERIVED root document recording `TAG → digest` (A2 — OCX-authored,
    /// no published index involved in these tests).
    async fn seed_tag(store: &IndexStore, digest: &Digest) {
        let doc = serde_json::json!({
            "repository": format!("oci://{REGISTRY}/{REPO}"),
            "tags": { TAG: { "content": digest.to_string(), "observed": "2026-07-18T00:00:00Z" } }
        });
        store
            .write_root_document(REGISTRY, REPO, &serde_json::to_vec(&doc).unwrap())
            .await
            .unwrap();
    }

    /// `resolve` against a flat `ImageManifest` yields a `ResolvedChain`
    /// with two entries — the top-level manifest digest followed by the
    /// config-blob digest. The leaf is never locally cached (A3), so the
    /// manager is chained to a live fake source under `ChainMode::Default`
    /// that recovers it — mirrors a real single-platform install.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_single_image_returns_two_chain_entries() {
        let dir = TempDir::new().unwrap();
        let manifest_digest = Algorithm::Sha256.hash(FLAT_MANIFEST_JSON.as_bytes());
        let source = FakeManifestSource::default().with(TAG, FLAT_MANIFEST_JSON.as_bytes());
        let mgr = make_manager_with_source(&dir, source);
        let result = mgr.resolve(&tagged_id(), linux_amd64()).await.unwrap();
        assert_eq!(
            result.chain.len(),
            2,
            "flat ImageManifest must produce manifest + config chain entries"
        );
        assert_eq!(result.pinned.digest(), manifest_digest);
        assert_eq!(result.chain[0].role, ChainRole::Manifest);
        assert_eq!(
            result.chain[1].identifier.digest().to_string(),
            CONFIG_DIGEST,
            "second entry must be the manifest's config-blob digest"
        );
        assert_eq!(result.chain[1].role, ChainRole::Config);
        assert_eq!(
            result.chain[1].size, 2,
            "config size must come from the manifest's config descriptor"
        );
    }

    /// `resolve` against an `ImageIndex` yields a `ResolvedChain` with three
    /// entries — the top-level index, the platform-selected child manifest,
    /// and the trailing config-blob digest. The top-level index is a
    /// dispatch object (locally cacheable, A3); the platform-selected child
    /// is a leaf, recovered via the fake source exactly like the flat case.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_image_index_returns_three_chain_entries() {
        let dir = TempDir::new().unwrap();
        let child_digest = Algorithm::Sha256.hash(FLAT_MANIFEST_JSON.as_bytes());
        let index_json = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{child_digest}","size":1,"platform":{{"os":"linux","architecture":"amd64"}}}}]}}"#
        );
        let top_digest = Algorithm::Sha256.hash(index_json.as_bytes());
        let source = FakeManifestSource::default()
            .with(TAG, index_json.as_bytes())
            .with(&child_digest.to_string(), FLAT_MANIFEST_JSON.as_bytes());
        let mgr = make_manager_with_source(&dir, source);
        let result = mgr.resolve(&tagged_id(), linux_amd64()).await.unwrap();
        assert_eq!(
            result.chain.len(),
            3,
            "ImageIndex must produce 3 chain entries (top + selected platform + config)"
        );
        assert_eq!(
            result.chain[0].identifier.digest(),
            top_digest,
            "first entry must be the top-level index digest"
        );
        assert_eq!(
            result.chain[1].identifier.digest(),
            child_digest,
            "second entry must be the platform-selected child digest"
        );
        assert_eq!(
            result.chain[2].identifier.digest().to_string(),
            CONFIG_DIGEST,
            "third entry must be the child manifest's config-blob digest"
        );
        assert_eq!(result.pinned.digest(), child_digest);
    }

    /// Nested image indexes (index pointing at another index) are rejected
    /// with a clear error — unsupported OCI shape. Both levels are
    /// dispatch-shaped (image indexes), so this stays a pure offline,
    /// pre-seeded fixture — no leaf content is ever reached.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_rejects_nested_image_index() {
        let dir = TempDir::new().unwrap();
        let store = index_store(&dir);

        let child_json = r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[]}"#;
        let child_digest = seed_object(&store, child_json.as_bytes()).await;
        let index_json = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.index.v1+json","digest":"{child_digest}","size":1}}]}}"#
        );
        let top_digest = seed_object(&store, index_json.as_bytes()).await;
        seed_tag(&store, &top_digest).await;

        let mgr = make_manager(&dir);
        let result = mgr.resolve(&tagged_id(), linux_amd64()).await;
        assert!(result.is_err(), "nested ImageIndex must be rejected with an error");
    }

    /// Property guarantee: the top-level DISPATCH entry in a successful
    /// `ResolvedChain` has an on-disk verbatim dispatch object in the
    /// snapshot CAS (`adr_index_indirection.md` A3 — a leaf platform
    /// manifest, by contrast, is never locally cached; the trailing config
    /// blob is materialised later by the pull pipeline). Superseded scope
    /// from the pre-C2 "every manifest entry" property: only the dispatch
    /// (image-index) entry is a genuine local-cache guarantee now.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_result_every_entry_has_on_disk_object() {
        let dir = TempDir::new().unwrap();
        let child_digest = Algorithm::Sha256.hash(FLAT_MANIFEST_JSON.as_bytes());
        let index_json = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{child_digest}","size":1,"platform":{{"os":"linux","architecture":"amd64"}}}}]}}"#
        );
        let source = FakeManifestSource::default()
            .with(TAG, index_json.as_bytes())
            .with(&child_digest.to_string(), FLAT_MANIFEST_JSON.as_bytes());
        let store = index_store(&dir);
        let mgr = make_manager_with_source(&dir, source);
        let result = mgr.resolve(&tagged_id(), linux_amd64()).await.unwrap();

        let top = &result.chain[0];
        let dispatch_path = store.dispatch_object_path(
            top.identifier.registry(),
            top.identifier.repository(),
            &top.identifier.digest(),
        );
        assert!(
            dispatch_path.exists(),
            "property violated: top-level dispatch entry {} has no dispatch object at {}",
            top.identifier,
            dispatch_path.display()
        );
    }
}

// Site-overlay invariants: a patch beats a root var; a private dep and its patches appear
// only at self_view=true; a companion composes on its targets' surfaces, so its private env
// reaches only a root target under `--self`; no `[patches]` leaves compose output unchanged;
// admitted visit order, dedup and the offline build hold.

#[cfg(test)]
pub(crate) mod phase4_spec_tests {
    use std::sync::Arc;

    use tempfile::TempDir;

    use ocx_config::patch::ResolvedPatchConfig;

    use crate::{PackageManager, composer};
    use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};
    use ocx_package::{
        install_info::InstallInfo,
        metadata::{
            self, bundle, dependency,
            entrypoint::Entrypoints,
            env::{
                self as metadata_env,
                var::{Modifier, Var},
            },
            visibility::Visibility,
        },
        resolved_package::{ResolvedDependency, ResolvedPackage},
    };
    use ocx_store::file_structure::{FileStructure, PackageStore};

    // ── Constants ─────────────────────────────────────────────────────────────

    const REGISTRY: &str = "example.com";
    const PATCH_REGISTRY: &str = "patches.example.com";

    // ── Fixture helpers ───────────────────────────────────────────────────────

    pub(crate) fn sha256(hex_char: char) -> Digest {
        Digest::Sha256(hex_char.to_string().repeat(64))
    }

    fn pinned(repo: &str, hex_char: char) -> PinnedPackageRef {
        let id = PackageRef::new_registry(repo, REGISTRY).clone_with_digest(sha256(hex_char));
        PinnedPackageRef::try_from(id).unwrap()
    }

    fn make_store(root: &std::path::Path) -> PackageStore {
        let fs = FileStructure::with_root(root.to_path_buf());
        fs.packages.clone()
    }

    /// Build an offline `PackageManager` backed by a tempdir FileStructure.
    ///
    /// `patches = None` — use `with_patches(Some(...))` to enable the patch tier.
    fn make_manager(dir: &TempDir) -> PackageManager {
        crate::test_support::offline_manager(dir.path(), REGISTRY)
    }

    fn test_patch_config() -> ResolvedPatchConfig {
        crate::test_support::patch_config(PATCH_REGISTRY, false)
    }

    /// Seed the patch tier's companion pin (tag → digest) the way a discovery
    /// or `ocx patch sync` records it, so `find_companion_local` resolves the
    /// companion without any index or network access.
    pub(crate) fn seed_companion_pin(file_structure: &FileStructure, companion_tag_id: &PackageRef, digest: &Digest) {
        let pin_path = file_structure.patch_companion_path(companion_tag_id);
        std::fs::create_dir_all(pin_path.parent().unwrap()).unwrap();
        let record = serde_json::json!({ companion_tag_id.tag_or_latest(): digest.to_string() });
        std::fs::write(&pin_path, serde_json::to_vec(&record).unwrap()).unwrap();
    }

    /// Seed a companion's root-document tag pointer in the local index's wire
    /// grammar (`adr_index_indirection.md` A2) — the PACKAGE-tier pin.
    ///
    /// Used only to prove compose ignores it: a companion composes at its
    /// patch-tier pin, never at whatever the shared local index happens to say
    /// about the same repository.
    pub(super) fn write_companion_root_document(
        file_structure: &FileStructure,
        companion_tag_id: &PackageRef,
        digest: &Digest,
    ) {
        let registry = companion_tag_id.registry();
        let repository = companion_tag_id.repository();
        let root_path = ocx_index::IndexStore::machine_local(file_structure).root_document_path(registry, repository);
        std::fs::create_dir_all(root_path.parent().unwrap()).unwrap();
        let doc = serde_json::json!({
            "repository": format!("oci://{registry}/{repository}"),
            "tags": {
                companion_tag_id.tag_or_latest(): {
                    "content": digest.to_string(),
                    "observed": "2026-07-18T00:00:00Z",
                }
            }
        });
        std::fs::write(&root_path, serde_json::to_vec(&doc).unwrap()).unwrap();
    }

    /// Clean break: a companion composes at its PATCH-tier pin only. A tag
    /// pointer for the same repository in the shared local index — written by
    /// any `ocx index update` naming that repository — is somebody else's
    /// answer and must not resolve the companion.
    ///
    /// The two halves share one fixture: without the pin the lookup must miss
    /// even though the index names the very digest the package is stored at;
    /// adding the pin then resolves it, so the miss cannot be a broken fixture.
    #[tokio::test(flavor = "multi_thread")]
    async fn compose_ignores_a_stale_local_index_tag() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let file_structure = manager.file_structure().clone();

        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &file_structure.packages,
            &companion_pinned,
            &ResolvedPackage::new(),
            "CA_BUNDLE",
            "/etc/ssl/certs/bundle.crt",
            Visibility::INTERFACE,
        );

        // Package-tier pin only — the pre-fix source of truth.
        write_companion_root_document(&file_structure, &companion_tag_id, &companion_digest);
        assert!(
            manager
                .find_companion_local(&companion_tag_id, &ocx_oci::Platform::host_or_any())
                .await
                .expect("lookup must not error")
                .is_none(),
            "a local-index tag pointer must not resolve a companion — the patch tier owns that binding"
        );

        // Patch-tier pin — the only binding that composes.
        seed_companion_pin(&file_structure, &companion_tag_id, &companion_digest);
        assert!(
            manager
                .find_companion_local(&companion_tag_id, &ocx_oci::Platform::host_or_any())
                .await
                .expect("lookup must not error")
                .is_some(),
            "the same fixture must resolve once the patch tier pins it (proves the miss above is the pin, not the fixture)"
        );
    }

    /// Write a minimal on-disk package directory (metadata.json + resolve.json).
    pub(super) fn seed_package_in_store(store: &PackageStore, id: &PinnedPackageRef, resolved: &ResolvedPackage) {
        let pkg_path = store.path(id);
        std::fs::create_dir_all(pkg_path.join("content")).unwrap();
        let meta = serde_json::json!({ "type": "bundle", "version": 1 });
        std::fs::write(pkg_path.join("metadata.json"), meta.to_string()).unwrap();
        let resolved_json = serde_json::to_string(resolved).unwrap();
        std::fs::write(pkg_path.join("resolve.json"), resolved_json).unwrap();
    }

    /// Seed a package with one env var of the given key/value/visibility.
    pub(super) fn seed_package_with_constant_var(
        store: &PackageStore,
        id: &PinnedPackageRef,
        resolved: &ResolvedPackage,
        var_key: &str,
        var_value: &str,
        var_vis: Visibility,
    ) {
        let pkg_path = store.path(id);
        std::fs::create_dir_all(pkg_path.join("content")).unwrap();

        let vis_str = match var_vis {
            Visibility::PUBLIC => "public",
            Visibility::PRIVATE => "private",
            Visibility::INTERFACE => "interface",
            _ => "private", // SEALED — should not be used for env vars
        };
        let meta = serde_json::json!({
            "type": "bundle",
            "version": 1,
            "env": [{
                "key": var_key,
                "type": "constant",
                "value": var_value,
                "visibility": vis_str,
            }],
        });
        std::fs::write(pkg_path.join("metadata.json"), meta.to_string()).unwrap();
        let resolved_json = serde_json::to_string(resolved).unwrap();
        std::fs::write(pkg_path.join("resolve.json"), resolved_json).unwrap();
    }

    /// Write a package directory with caller-supplied `metadata.json`.
    ///
    /// The escape hatch behind [`seed_package_in_store`] and
    /// [`seed_package_with_constant_var`]: a fixture needing a carrier neither
    /// models — a `integrations` block, a declared dependency — supplies the
    /// whole document instead of growing another parameter onto those two.
    pub(crate) fn seed_package_with_metadata(
        store: &PackageStore,
        id: &PinnedPackageRef,
        resolved: &ResolvedPackage,
        metadata: &serde_json::Value,
    ) {
        let pkg_path = store.path(id);
        std::fs::create_dir_all(pkg_path.join("content")).unwrap();
        std::fs::write(pkg_path.join("metadata.json"), metadata.to_string()).unwrap();
        std::fs::write(pkg_path.join("resolve.json"), serde_json::to_string(resolved).unwrap()).unwrap();
    }

    /// Build a minimal `InstallInfo` backed by a real on-disk content dir.
    fn make_install_info(dir: &std::path::Path, repo: &str, hex_char: char, resolved: ResolvedPackage) -> InstallInfo {
        let id = pinned(repo, hex_char);
        let metadata = metadata::Metadata::Bundle(bundle::Bundle {
            binaries: None,
            version: bundle::Version::V1,
            strip_components: None,
            env: metadata_env::Env::default(),
            dependencies: dependency::Dependencies::default(),
            entrypoints: Entrypoints::default(),
            integrations: Default::default(),
        });
        let pkg_root = dir.join(repo);
        std::fs::create_dir_all(pkg_root.join("content")).unwrap();
        InstallInfo::new(
            id,
            metadata,
            resolved,
            ocx_store::file_structure::PackageDir { dir: pkg_root },
        )
    }

    /// Build an `InstallInfo` with one constant env var of given key/value/vis.
    #[allow(dead_code)]
    fn make_install_info_with_var(
        dir: &std::path::Path,
        repo: &str,
        hex_char: char,
        resolved: ResolvedPackage,
        var_key: &str,
        var_value: &str,
        var_vis: Visibility,
    ) -> InstallInfo {
        let id = pinned(repo, hex_char);
        let var = Var {
            key: var_key.to_string(),
            modifier: Modifier::Constant(metadata_env::constant::Constant {
                value: var_value.to_string(),
            }),
            visibility: var_vis,
        };
        let mut builder = metadata_env::EnvBuilder::new();
        builder.add_var(var);
        let env = builder.build();
        let metadata = metadata::Metadata::Bundle(bundle::Bundle {
            binaries: None,
            version: bundle::Version::V1,
            strip_components: None,
            env,
            dependencies: dependency::Dependencies::default(),
            entrypoints: Entrypoints::default(),
            integrations: Default::default(),
        });
        let pkg_root = dir.join(repo);
        std::fs::create_dir_all(pkg_root.join("content")).unwrap();
        InstallInfo::new(
            id,
            metadata,
            resolved,
            ocx_store::file_structure::PackageDir { dir: pkg_root },
        )
    }

    // ── Admitted-set correctness ──────────────────────────────────────────────

    /// compose's `ComposeOutput.admitted` contains the dep (before the root) and
    /// the root, in topological / visit order (dep first, root last).
    ///
    /// Traceability: Admitted-set correctness — deps appear before roots.
    #[tokio::test]
    async fn compose_admitted_set_contains_dep_then_root_in_visit_order() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let dep_id = pinned("dep", 'd');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        let root_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: dep_id.clone(),
                visibility: Visibility::PUBLIC,
            }],
        };
        let root = Arc::new(make_install_info(dir.path(), "root", 'r', root_resolved));
        let root_key = root.identifier().strip_advisory();

        let out = composer::compose(&[root], &store, false, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        // dep_key stripped
        let dep_key = dep_id.strip_advisory();

        assert_eq!(
            out.admitted.len(),
            2,
            "admitted set must contain exactly dep + root; got {:?}",
            out.admitted
        );
        assert_eq!(
            out.admitted[0], dep_key,
            "dep must appear first in admitted set (topological order)"
        );
        assert_eq!(out.admitted[1], root_key, "root must appear last in admitted set");
    }

    /// A PRIVATE dep is excluded from the admitted set under self_view=false.
    ///
    /// Traceability: C3 — surface gating governs admitted set membership.
    #[tokio::test]
    async fn compose_admitted_set_excludes_private_dep_default_exec() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let priv_dep_id = pinned("privdep", 'p');
        seed_package_in_store(&store, &priv_dep_id, &ResolvedPackage::new());

        let root_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: priv_dep_id.clone(),
                visibility: Visibility::PRIVATE,
            }],
        };
        let root = Arc::new(make_install_info(dir.path(), "root", 'r', root_resolved));
        let root_key = root.identifier().strip_advisory();

        let out = composer::compose(&[root], &store, false, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        // Private dep excluded from admitted set on interface surface.
        let priv_key = priv_dep_id.strip_advisory();
        assert!(
            !out.admitted.contains(&priv_key),
            "PRIVATE dep must be absent from admitted set under self_view=false"
        );
        assert!(
            out.admitted.contains(&root_key),
            "root must still appear in admitted set"
        );
    }

    /// A PRIVATE dep IS included in the admitted set under self_view=true (--self).
    ///
    /// Traceability: C3/C5 — private surface admits private deps.
    #[tokio::test]
    async fn compose_admitted_set_includes_private_dep_self_view() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let priv_dep_id = pinned("privdep", 'p');
        seed_package_in_store(&store, &priv_dep_id, &ResolvedPackage::new());

        let root_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: priv_dep_id.clone(),
                visibility: Visibility::PRIVATE,
            }],
        };
        let root = Arc::new(make_install_info(dir.path(), "root", 'r', root_resolved));

        let out = composer::compose(&[root], &store, true, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        let priv_key = priv_dep_id.strip_advisory();
        assert!(
            out.admitted.contains(&priv_key),
            "PRIVATE dep must be in admitted set under self_view=true"
        );
    }

    /// Cross-root dedup: a shared dep that appears in both roots' TCs is
    /// admitted only once (first-seen wins).
    ///
    /// Traceability: Admitted-set correctness — cross-root dedup.
    #[tokio::test]
    async fn compose_admitted_set_deduplicates_shared_dep_across_roots() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let shared_id = pinned("shared", 's');
        seed_package_in_store(&store, &shared_id, &ResolvedPackage::new());

        let a_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: shared_id.clone(),
                visibility: Visibility::PUBLIC,
            }],
        };
        let b_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: shared_id.clone(),
                visibility: Visibility::PUBLIC,
            }],
        };
        let a = Arc::new(make_install_info(dir.path(), "roota", 'a', a_resolved));
        let b = Arc::new(make_install_info(dir.path(), "rootb", 'b', b_resolved));

        let out = composer::compose(&[a, b], &store, false, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        let shared_key = shared_id.strip_advisory();
        let count = out.admitted.iter().filter(|id| **id == shared_key).count();
        assert_eq!(
            count, 1,
            "shared dep must appear exactly once in admitted set; appeared {count} times"
        );
    }

    // ── No-config no-op (patches=None) ───────────────────────────────────────

    /// With `patches = None`, `resolve_env` output is byte-identical to the
    /// raw compose output — no overlay is applied.
    ///
    /// This PASSES against the stub because `build_site_patch_set` short-circuits
    /// on `self.patches() == None` before hitting `unimplemented!()`.
    ///
    /// Traceability: No-config no-op guarantee.
    #[tokio::test]
    async fn resolve_env_no_patches_config_is_byte_identical_to_compose() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        // Root with one interface var.
        let root_id = pinned("rootpkg", 'r');
        seed_package_with_constant_var(
            &store,
            &root_id,
            &ResolvedPackage::new(),
            "ROOT_VAR",
            "root_value",
            Visibility::INTERFACE,
        );
        let pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            {
                // Re-parse from disk so metadata matches seeded JSON.
                let meta_json = std::fs::read_to_string(pkg_path.join("metadata.json")).unwrap();
                serde_json::from_str::<metadata::Metadata>(&meta_json).unwrap()
            },
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: pkg_path },
        ));

        // Baseline: plain compose.
        let compose_out = composer::compose(
            std::slice::from_ref(&root),
            &store,
            false,
            &composer::ComposePaths::digest_only(),
        )
        .await
        .unwrap();
        let compose_entries = compose_out.entries;

        // Manager with patches=None.
        let manager = make_manager(&dir); // patches=None by default
        let resolved = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        assert_eq!(
            compose_entries.len(),
            resolved.len(),
            "patches=None: resolve_env entry count must equal compose output"
        );
        for (ce, re) in compose_entries.iter().zip(resolved.iter()) {
            assert_eq!(ce.key, re.key, "key must match");
            assert_eq!(ce.value, re.value, "value must match");
        }
    }

    // ── C1: global-last — patch overlay appended after all compose entries ─────

    /// C1: With patch tier configured but no descriptors persisted locally
    /// (NeverLooked state — no network in offline test), `resolve_env` succeeds
    /// and produces the same entries as plain compose (root's MY_VAR only).
    ///
    /// The C1 global-last invariant applies when companions ARE found; here we
    /// verify the safe no-descriptor path: output = compose output, no overlay.
    ///
    /// Traceability: C1 global-last invariant (offline / no-descriptor path).
    #[tokio::test]
    async fn c1_companion_overlay_appended_after_root_var_global_last() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();

        // Transitive dep: no env vars.
        let dep_id = pinned("libfoo", 'd');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        // Root: declares MY_VAR=root_value (interface) and depends on dep.
        let root_id = pinned("rootpkg", 'r');
        seed_package_with_constant_var(
            &store,
            &root_id,
            &ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
            "MY_VAR",
            "root_value",
            Visibility::INTERFACE,
        );
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // With patches=Some but no descriptor persisted (NeverLooked → offline → no
        // fetch), resolve_env must succeed and produce exactly the compose output.
        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // No descriptors → no companion overlay → only root's MY_VAR is present.
        let my_var_count = entries.iter().filter(|e| e.key == "MY_VAR").count();
        assert_eq!(
            my_var_count, 1,
            "without any descriptor, only the root's MY_VAR must be present; got entries: {entries:?}"
        );
        assert_eq!(
            entries.iter().find(|e| e.key == "MY_VAR").map(|e| e.value.as_str()),
            Some("root_value"),
            "root's MY_VAR value must be root_value"
        );
    }

    /// C1 live: a companion loaded for a transitive dep via a seeded global descriptor
    /// appends its INTERFACE entry AFTER the root's own Constant var.
    ///
    /// With last-wins env semantics the companion's entry (same key) overrides the
    /// root's Constant — proving the global-last invariant on the live overlay path.
    ///
    /// Setup:
    ///   - root declares MY_VAR=root_value (INTERFACE Constant)
    ///   - dep is a transitive PUBLIC dependency
    ///   - companion declares MY_VAR=companion_value (INTERFACE Constant)
    ///   - global descriptor has rule matching "*" → companion
    ///   - global tag-map entry seeded for dep's patch path and root's patch path
    ///
    /// Expected: entries has root's MY_VAR first, then companion's MY_VAR appended
    /// after (so the last occurrence in the Vec wins for any evaluator that
    /// uses last-wins semantics — proving C1 global-last).
    ///
    /// Traceability: C1 global-last invariant (live companion override path).
    #[tokio::test(flavor = "multi_thread")]
    async fn c1_live_companion_entry_appended_after_root_var_proves_global_last() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: INTERFACE var MY_VAR=companion_value ────────────────────
        // Companion is stored with PATCH_REGISTRY so find_companion_local's
        // PackageStore lookup (keyed by registry) resolves to the right path.
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("companion-pkg", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("companion-pkg", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "MY_VAR",
            "companion_value",
            Visibility::INTERFACE,
        );

        // Write companion's root-document tag entry in the wire grammar so
        // find_companion_local (via Index::fetch_manifest_digest / Op::Query)
        // can resolve the tag → digest without a schema mismatch error.
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // ── Global descriptor: rule "*" → companion ────────────────────────────
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*",
                "packages": [companion_tag_id.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        // Write both blobs to the blob store.
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();

        // Write the global tag-map entry: LookedHasDescriptor.
        let global_id = global_descriptor_id(&test_patch_config());
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // ── Root and dep ───────────────────────────────────────────────────────
        let dep_id = pinned("libfoo", 'd');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        let root_id = pinned("rootpkg", 'r');
        seed_package_with_constant_var(
            &store,
            &root_id,
            &ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
            "MY_VAR",
            "root_value",
            Visibility::INTERFACE,
        );
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // Verify global-last invariant: the "*" rule matches EVERY admitted
        // identifier (dep + root), but the companion is emitted once, under the
        // first match. What matters for C1 is that:
        //   1. root's MY_VAR (from compose) comes FIRST in the Vec.
        //   2. All companion MY_VAR entries are appended AFTER compose output
        //      (global-last).
        //   3. The last MY_VAR entry is companion_value (last-wins semantics =
        //      companion overrides root's Constant).
        let first_my_var = entries.iter().find(|e| e.key == "MY_VAR").map(|e| e.value.as_str());
        assert_eq!(
            first_my_var,
            Some("root_value"),
            "C1 live: first MY_VAR must be root's value (compose output before overlay); entries: {entries:?}"
        );

        let last_my_var = entries
            .iter()
            .rev()
            .find(|e| e.key == "MY_VAR")
            .map(|e| e.value.as_str());
        assert_eq!(
            last_my_var,
            Some("companion_value"),
            "C1 live: last MY_VAR must be companion_value (companion appended globally last → overrides root via last-wins); entries: {entries:?}"
        );

        // Structural check: first occurrence index < last occurrence index.
        let first_idx = entries.iter().position(|e| e.key == "MY_VAR").unwrap();
        let last_idx = entries.iter().rposition(|e| e.key == "MY_VAR").unwrap();
        assert!(
            first_idx < last_idx,
            "C1 live: root's MY_VAR index ({first_idx}) must be less than companion's index ({last_idx})"
        );
    }

    /// A companion matched for MORE THAN ONE admitted base contributes its
    /// projection exactly once — not once per matched base.
    ///
    /// Setup: two roots (`alpha`, `beta`), one global descriptor whose `"*"` rule
    /// names a single locally-installed companion carrying an INTERFACE var. Both
    /// roots are admitted, so the rule matches twice; the overlay must still carry
    /// one `COMPANION_VAR` entry.
    ///
    /// Also asserts the provenance vector stays aligned one-to-one with the overlay
    /// region (`patch_start + provenance.len()` brackets it exactly).
    #[tokio::test(flavor = "multi_thread")]
    async fn companion_matching_multiple_bases_projects_once() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: INTERFACE var COMPANION_VAR=once ────────────────────────
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("shared-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("shared-companion", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "COMPANION_VAR",
            "once",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // ── Global descriptor: catch-all rule → the one companion ──────────────
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*",
                "packages": [companion_tag_id.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&test_patch_config());
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // ── Two independent admitted bases ─────────────────────────────────────
        let load_root = |repo: &str, hex: char, var_key: &str| {
            let id = pinned(repo, hex);
            seed_package_with_constant_var(
                &store,
                &id,
                &ResolvedPackage::new(),
                var_key,
                "base_value",
                Visibility::INTERFACE,
            );
            let pkg_path = store.path(&id);
            Arc::new(InstallInfo::new(
                id,
                serde_json::from_str::<metadata::Metadata>(
                    &std::fs::read_to_string(pkg_path.join("metadata.json")).unwrap(),
                )
                .unwrap(),
                ResolvedPackage::new(),
                ocx_store::file_structure::PackageDir { dir: pkg_path },
            ))
        };
        let alpha = load_root("alpha", 'a', "ALPHA_VAR");
        let beta = load_root("beta", 'b', "BETA_VAR");

        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[alpha, beta],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // Premise of the dedup assert: BOTH roots composed and were admitted, so the
        // `"*"` rule was evaluated against two bases. Without this the count assert
        // below stays green when only one base is ever matched.
        for marker in ["ALPHA_VAR", "BETA_VAR"] {
            assert!(
                entries.iter().any(|e| e.key == marker),
                "premise: both roots must be admitted (missing {marker}); entries: {entries:?}"
            );
        }

        let companion_count = entries.iter().filter(|e| e.key == "COMPANION_VAR").count();
        assert_eq!(
            companion_count, 1,
            "a companion matched for both admitted bases must be projected exactly once; entries: {entries:?}"
        );

        assert_eq!(
            entries.len(),
            patch_start + provenance.len(),
            "provenance must be aligned one-to-one with the overlay region; entries: {entries:?}, patch_start: {patch_start}, provenance: {provenance:?}"
        );
        assert_eq!(
            provenance.len(),
            1,
            "exactly one overlay entry means exactly one provenance record; provenance: {provenance:?}"
        );
    }

    /// The SAME companion repository listed at TWO different tags is two distinct
    /// companions — each projected and emitted once, not deduped against each
    /// other. Cross-base dedup (`companion_matching_multiple_bases_projects_once`)
    /// is keyed by the FULL identifier (`registry/repo:tag`), so a repository at
    /// two tags stays two entries even though both admitted bases match the same
    /// `"*"` rule and both list the same repository.
    ///
    /// Setup: two roots (`alpha`, `beta`), one global descriptor whose `"*"` rule
    /// names `dedup_companion:1.0.0` THEN `dedup_companion:2.0.0` (same repository,
    /// distinct tags/digests/installs). Both roots are admitted, so each companion
    /// tag is matched against both bases — the per-tag dedup must still let both
    /// versions through exactly once apiece.
    #[tokio::test(flavor = "multi_thread")]
    async fn same_companion_repo_at_two_tags_projects_both_versions() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion repo "dedup_companion" at two tags, each a distinct install
        //    carrying the SAME interface key with a DISTINCT constant value, so
        //    version identity is observable in the overlay entries. ────────────
        let companion_digest_v1 = sha256('c');
        let companion_digest_v2 = sha256('d');
        let companion_tag_id_v1 = PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_tag("1.0.0");
        let companion_tag_id_v2 = PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_tag("2.0.0");
        let companion_pinned_v1 = PinnedPackageRef::try_from(
            PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_digest(companion_digest_v1.clone()),
        )
        .unwrap();
        let companion_pinned_v2 = PinnedPackageRef::try_from(
            PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_digest(companion_digest_v2.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned_v1,
            &ResolvedPackage::new(),
            "COMPANION_VER",
            "one",
            Visibility::INTERFACE,
        );
        seed_package_with_constant_var(
            &store,
            &companion_pinned_v2,
            &ResolvedPackage::new(),
            "COMPANION_VER",
            "two",
            Visibility::INTERFACE,
        );

        // Both tags share one repository, so the companion pin record must carry
        // BOTH tag → digest entries at once — `seed_companion_pin` writes a
        // single-tag record and a second call would overwrite the first, since
        // the pin path is keyed by repository only.
        let pin_path = tag_store.patch_companion_path(&companion_tag_id_v1);
        std::fs::create_dir_all(pin_path.parent().unwrap()).unwrap();
        let pin_record = serde_json::json!({
            "1.0.0": companion_digest_v1.to_string(),
            "2.0.0": companion_digest_v2.to_string(),
        });
        std::fs::write(&pin_path, serde_json::to_vec(&pin_record).unwrap()).unwrap();

        // ── Global descriptor: catch-all rule → both companion tags, in order ──
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*",
                "packages": [companion_tag_id_v1.to_string(), companion_tag_id_v2.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&test_patch_config());
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // ── Two independent admitted bases ─────────────────────────────────────
        let load_root = |repo: &str, hex: char, var_key: &str| {
            let id = pinned(repo, hex);
            seed_package_with_constant_var(
                &store,
                &id,
                &ResolvedPackage::new(),
                var_key,
                "base_value",
                Visibility::INTERFACE,
            );
            let pkg_path = store.path(&id);
            Arc::new(InstallInfo::new(
                id,
                serde_json::from_str::<metadata::Metadata>(
                    &std::fs::read_to_string(pkg_path.join("metadata.json")).unwrap(),
                )
                .unwrap(),
                ResolvedPackage::new(),
                ocx_store::file_structure::PackageDir { dir: pkg_path },
            ))
        };
        let alpha = load_root("alpha", 'a', "ALPHA_VAR");
        let beta = load_root("beta", 'b', "BETA_VAR");

        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[alpha, beta],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // Premise: BOTH roots composed and were admitted, so the `"*"` rule was
        // evaluated against two bases — without this, the two-entries assert below
        // would stay green even if only one base were ever matched.
        for marker in ["ALPHA_VAR", "BETA_VAR"] {
            assert!(
                entries.iter().any(|e| e.key == marker),
                "premise: both roots must be admitted (missing {marker}); entries: {entries:?}"
            );
        }

        // Exactly two COMPANION_VER entries — one per tag — despite both admitted
        // bases matching the wildcard rule for both tags. Order follows the
        // package-list order within the rule (v1 before v2), which pins
        // determinism.
        let companion_versions: Vec<&str> = entries
            .iter()
            .filter(|e| e.key == "COMPANION_VER")
            .map(|e| e.value.as_str())
            .collect();
        assert_eq!(
            companion_versions,
            vec!["one", "two"],
            "the same companion repository at two tags must project both versions, each exactly once, in package-list order; entries: {entries:?}"
        );

        assert_eq!(
            entries.len(),
            patch_start + provenance.len(),
            "provenance must be aligned one-to-one with the overlay region; entries: {entries:?}, patch_start: {patch_start}, provenance: {provenance:?}"
        );
        let provenance_companions: Vec<String> = provenance.iter().map(|p| p.companion.to_string()).collect();
        assert_eq!(
            provenance_companions,
            vec![companion_tag_id_v1.to_string(), companion_tag_id_v2.to_string()],
            "the two overlay provenance records must name the two distinct companion identifiers; provenance: {provenance:?}"
        );
    }

    /// Live overlay × visibility: a companion whose INTERFACE var is overlaid on
    /// a PRIVATE dependency is ABSENT from the consumer view and PRESENT under
    /// `--self`. The global rule targets ONLY the dep (not the root), so the
    /// companion var can reach the env exclusively when the dep is admitted —
    /// proving the live patch-overlay path honours the dependency-visibility
    /// surface end-to-end, not just the admitted-set gate in isolation.
    ///
    /// Traceability: C3 visibility tiering on the live companion-overlay path.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_on_private_dep_overlaid_only_under_self_view() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: INTERFACE var DEP_PATCH_VAR=present ─────────────────────
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("dep-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("dep-companion", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "DEP_PATCH_VAR",
            "present",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // ── Global descriptor: rule matches ONLY the private dep, not the root ──
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*privatedep*",
                "packages": [companion_tag_id.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&test_patch_config());
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // ── Root with a PRIVATE dep "privatedep" ───────────────────────────────
        let dep_id = pinned("privatedep", 'd');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());
        let root = Arc::new(make_install_info(
            dir.path(),
            "rootpkg",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PRIVATE,
                }],
            },
        ));

        // Consumer view: private dep NOT admitted → rule never matches → var ABSENT.
        let consumer = manager
            .resolve_env(
                std::slice::from_ref(&root),
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert!(
            !consumer.iter().any(|e| e.key == "DEP_PATCH_VAR"),
            "patch on a PRIVATE dep must be absent from the consumer view; entries: {consumer:?}"
        );

        // Self view: private dep admitted → rule matches dep → var PRESENT.
        let self_view = manager
            .resolve_env(
                std::slice::from_ref(&root),
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert!(
            self_view
                .iter()
                .any(|e| e.key == "DEP_PATCH_VAR" && e.value == "present"),
            "patch on a PRIVATE dep must be present under --self; entries: {self_view:?}"
        );
    }

    // ── C3: surface gating — private dep absent/present by self_view ──────────

    /// C3: Under self_view=false (default exec), a dep with PRIVATE visibility
    /// in the TC is absent from the admitted set, so no patch companion is
    /// loaded for it.
    ///
    /// This is observable from `compose`'s admitted set alone — no patch
    /// infrastructure needed — so it PASSES against the stub.
    ///
    /// Traceability: C3 surface gating.
    #[tokio::test]
    async fn c3_private_dep_absent_from_admitted_set_default_exec() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let priv_dep_id = pinned("privatepkg", 'p');
        seed_package_in_store(&store, &priv_dep_id, &ResolvedPackage::new());

        let root = Arc::new(make_install_info(
            dir.path(),
            "root",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: priv_dep_id.clone(),
                    visibility: Visibility::PRIVATE,
                }],
            },
        ));

        let out = composer::compose(&[root], &store, false, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        let priv_key = priv_dep_id.strip_advisory();
        assert!(
            !out.admitted.contains(&priv_key),
            "C3: PRIVATE dep must be absent from admitted set under self_view=false"
        );
    }

    /// C3/C5: Under self_view=true (--self / launcher), a dep with PRIVATE
    /// visibility IS in the admitted set and would receive companion overlay.
    ///
    /// This is observable from `compose`'s admitted set alone — PASSES against stub.
    ///
    /// Traceability: C3 + C5 private surface admission.
    #[tokio::test]
    async fn c3_c5_private_dep_present_in_admitted_set_self_view() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        let priv_dep_id = pinned("privatepkg", 'p');
        seed_package_in_store(&store, &priv_dep_id, &ResolvedPackage::new());

        let root = Arc::new(make_install_info(
            dir.path(),
            "root",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: priv_dep_id.clone(),
                    visibility: Visibility::PRIVATE,
                }],
            },
        ));

        let out = composer::compose(&[root], &store, true, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        let priv_key = priv_dep_id.strip_advisory();
        assert!(
            out.admitted.contains(&priv_key),
            "C3/C5: PRIVATE dep must be in admitted set under self_view=true"
        );
    }

    // ── A companion's surface follows its targets ────────────────────────────

    /// With no descriptor persisted (NeverLooked, offline) no rule matches, so an installed
    /// companion's private var stays out of `--self` too: only a match grafts a companion.
    #[tokio::test]
    async fn an_unmatched_companion_contributes_nothing_under_self_view() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();

        // Installed locally, but no descriptor names it.
        let companion_id = pinned("companion-ca", 'c');
        seed_package_with_constant_var(
            &store,
            &companion_id,
            &ResolvedPackage::new(),
            "COMPANION_SECRET",
            "secret_value",
            Visibility::PRIVATE,
        );

        // Base dep installed locally (companion will be fetched for this dep).
        let dep_id = pinned("basepkg", 'b');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        // Root depends on dep privately.
        let root = Arc::new(make_install_info(
            dir.path(),
            "rootpkg",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PRIVATE,
                }],
            },
        ));

        // With no descriptor persisted (NeverLooked → offline → no fetch), resolve_env
        // succeeds and the companion's PRIVATE var is absent from the output.
        let entries = manager
            .resolve_env(
                &[root],
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        assert!(
            !entries.iter().any(|e| e.key == "COMPANION_SECRET"),
            "an unmatched companion must not appear in the env (no descriptor → no overlay)"
        );
    }

    /// A catch-all companion carrying only a PRIVATE var composes as part of the root it
    /// matched: the var reaches the root's `--self` surface and never the interface surface.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_catch_all_companion_private_var_reaches_self_view_and_never_the_interface() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: has ONLY a PRIVATE var. ────────────────────────────────
        // Store under PATCH_REGISTRY so find_companion_local's PackageStore
        // lookup resolves to the same registry the tag-store entry uses.
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("private-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("private-companion", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "COMPANION_SECRET",
            "secret_val",
            Visibility::PRIVATE,
        );

        // Write companion's root-document tag entry in the wire grammar so
        // find_companion_local (via Index::fetch_manifest_digest / Op::Query)
        // resolves the tag → digest without a schema mismatch error.
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // ── Global descriptor: rule "*" → companion (the private-only companion). ─
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*",
                "packages": [companion_tag_id.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();

        let global_id = global_descriptor_id(&test_patch_config());
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // ── Root with a PUBLIC dep. ────────────────────────────────────────────
        let dep_id = pinned("basepkg", 'b');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        let root = Arc::new(make_install_info(
            dir.path(),
            "rootpkg",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PRIVATE,
                }],
            },
        ));

        let entries = manager
            .resolve_env(
                std::slice::from_ref(&root),
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert_eq!(
            entries.iter().filter(|e| e.key == "COMPANION_SECRET").count(),
            1,
            "a companion matching the root carries its PRIVATE var onto the root's --self surface once; \
             entries: {entries:?}"
        );

        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert!(
            !entries.iter().any(|e| e.key == "COMPANION_SECRET"),
            "a companion's PRIVATE var must never reach the interface surface; entries: {entries:?}"
        );
    }

    // ── Offline / local-only reads ────────────────────────────────────────────

    /// With patches configured, `build_site_patch_set` only performs local reads
    /// (PatchTagMap + BlobStore + find_plain).  An OFFLINE manager (no OCI client)
    /// with no descriptors persisted (NeverLooked state) must succeed without any
    /// network call and return output equal to plain compose.
    ///
    /// Traceability: Offline/local invariant (no network in hot path).
    #[tokio::test]
    async fn offline_build_site_patch_set_uses_only_local_reads() {
        let dir = TempDir::new().unwrap();
        // Offline manager (client=None) + patches configured.
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();

        let dep_id = pinned("deplocal", 'd');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        let root = Arc::new(make_install_info(
            dir.path(),
            "rootlocal",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
        ));

        // With patches=Some but is_offline()=true and no descriptors persisted
        // (NeverLooked → no fetch), build_site_patch_set reads local state only
        // and succeeds without contacting the network.
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_ok(),
            "offline resolve_env with patches=Some must succeed when no descriptors are persisted; got: {result:?}"
        );
    }

    // ── Global-vs-package-specific precedence ─────────────────────────────────

    /// With no descriptors persisted (NeverLooked, offline), `resolve_env` with
    /// patches=Some succeeds and returns the plain compose output.  This verifies
    /// the no-descriptor path of the global-vs-pkg-specific merge algorithm works
    /// end-to-end without panicking or erroring.
    ///
    /// The precedence property itself (pkg-specific overrides global for same
    /// companion identifier) is verified offline here as a no-op: with no
    /// descriptors loaded, neither source contributes companions.
    ///
    /// Traceability: Global vs package-specific override design rule (offline path).
    #[tokio::test]
    async fn global_vs_pkg_specific_pkg_specific_overrides_global() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();

        let dep_id = pinned("target", 't');
        seed_package_in_store(&store, &dep_id, &ResolvedPackage::new());

        let root = Arc::new(make_install_info(
            dir.path(),
            "rootpkg",
            'r',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
        ));

        // With no descriptor persisted (NeverLooked → offline → no fetch), the
        // merge algorithm finds no companions for either source and succeeds.
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_ok(),
            "resolve_env with patches=Some and no descriptors must succeed; got: {result:?}"
        );
        // No companions → no overlay → output equals compose output (no entries for
        // packages with no env vars).
        let entries = result.unwrap();
        assert!(
            entries.is_empty(),
            "without descriptors, no env overlay must be applied; got: {entries:?}"
        );
    }

    // ── F5: C7 fail-closed — NeverLooked + required=true → Err ──────────────

    /// C7 fail-closed regression: when a companion is `required=true` and the
    /// local tag store has no record of it (NeverLooked state — companion was
    /// never installed), `resolve_env` must return an `Err`, not silently skip
    /// the companion and return a partial overlay.
    ///
    /// This test proves the fix for F1 (required companion not found → Err).
    ///
    /// Setup:
    ///   - root with no deps
    ///   - global descriptor: rule "*" → required companion (required=true via tier)
    ///   - companion: NOT installed locally (no tag-store entry, no package dir)
    ///
    /// Expected: `resolve_env` returns `Err(...)` wrapping `RequiredCompanionFailed`.
    ///
    /// Traceability: C7 fail-closed; F1 regression.
    #[tokio::test(flavor = "multi_thread")]
    async fn c7_required_companion_not_installed_locally_returns_err() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        // required=true at tier level so all companions inherit required=true.
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // A companion identifier that is NOT installed locally.
        let companion_tag_id = PackageRef::new_registry("required-companion", PATCH_REGISTRY).clone_with_tag("latest");

        // Global descriptor: rule "*" → required companion (via tier required=true).
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{
                "match": "*",
                "packages": [companion_tag_id.to_string()],
            }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();

        let global_id = global_descriptor_id(&patch_config);
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // Root with no deps — still admitted (roots always in admitted set).
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Companion is NOT installed locally: no tag-store entry, no package dir.
        // `find_companion_local` → `Ok(None)` → required=true → must return Err.
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "C7 fail-closed: required companion not installed locally must return Err; got Ok({:?})",
            result.ok()
        );

        // The error chain must mention the companion failure.
        let err_string = format!("{:?}", result.unwrap_err());
        assert!(
            err_string.contains("required-companion") || err_string.contains("RequiredCompanionFailed"),
            "error must reference the companion; got: {err_string}"
        );
    }

    // ── A8: overlay emission order tracks admitted order under parallel load ───

    /// A8 REGRESSION: the companion overlay is emitted in ADMITTED order, and that
    /// order is STABLE regardless of the order in which the per-admitted-id
    /// package-specific descriptors finish loading in parallel (`build_site_patch_set`
    /// Step 3a fans the loads out over a `JoinSet`, then collects them by admitted
    /// index in Step 3b).
    ///
    /// Setup: three roots, each carrying a distinct interface var (`BASE_A/B/C`) —
    /// whose compose-emission sequence reveals the admitted order — and each with
    /// its OWN package-specific descriptor mapping to a distinct companion that
    /// declares a distinct overlay var (`OVERLAY_A/B/C`). No global descriptor, so
    /// each admitted base contributes exactly one overlay var, from its own
    /// descriptor. If the parallel collection mis-associated a descriptor with the
    /// wrong admitted slot (e.g. collected by completion order instead of index),
    /// the `OVERLAY_*` sequence would diverge from the `BASE_*` sequence and would
    /// vary run-to-run.
    ///
    /// The assertion is self-referential — `OVERLAY_*` order must equal `BASE_*`
    /// order — so it does not depend on knowing `compose`'s canonical admitted
    /// order; it only requires the overlay to track it. Repeated runs pin
    /// determinism under the nondeterministic `JoinSet` completion order.
    ///
    /// Traces: plan_patch_review_fixes A8 — order stability of the parallel
    /// descriptor-load fan-out (F4).
    #[tokio::test(flavor = "multi_thread")]
    async fn a8_overlay_emission_order_tracks_admitted_order_under_parallel_load() {
        use super::super::patch_discovery::{PatchTagMap, patch_descriptor_id};
        use ocx_oci::Algorithm;
        use ocx_package::metadata::env::entry::Entry;

        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // (suffix token, root digest hex, companion digest hex, root repo, companion repo).
        // Digest hex chars must be valid hexadecimal (sha256() repeats the char 64x).
        let specs = [
            ("A", 'a', 'd', "root_a", "comp_a"),
            ("B", 'b', 'e', "root_b", "comp_b"),
            ("C", 'c', 'f', "root_c", "comp_c"),
        ];

        let mut roots: Vec<std::sync::Arc<InstallInfo>> = Vec::new();
        for (suffix, root_hex, companion_hex, root_repo, companion_repo) in specs {
            // Root: one interface var BASE_<suffix> — its compose position reveals
            // the admitted order.
            let root_id = pinned(root_repo, root_hex);
            seed_package_with_constant_var(
                &store,
                &root_id,
                &ResolvedPackage::new(),
                &format!("BASE_{suffix}"),
                "root",
                Visibility::INTERFACE,
            );

            // Companion: one interface var OVERLAY_<suffix>, stored under the patch
            // registry so `find_companion_local` resolves it.
            let companion_digest = sha256(companion_hex);
            let companion_tag_id = PackageRef::new_registry(companion_repo, PATCH_REGISTRY).clone_with_tag("latest");
            let companion_pinned = PinnedPackageRef::try_from(
                PackageRef::new_registry(companion_repo, PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
            )
            .unwrap();
            seed_package_with_constant_var(
                &store,
                &companion_pinned,
                &ResolvedPackage::new(),
                &format!("OVERLAY_{suffix}"),
                "companion",
                Visibility::INTERFACE,
            );
            seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

            // Package-specific descriptor for this root → its own companion.
            let descriptor_json = serde_json::json!({
                "version": 1,
                "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
            })
            .to_string();
            let layer_bytes = descriptor_json.into_bytes();
            let layer_digest = Algorithm::Sha256.hash(&layer_bytes);
            let manifest_json = serde_json::json!({
                "schemaVersion": 2,
                "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
            })
            .to_string();
            let manifest_bytes = manifest_json.into_bytes();
            let manifest_digest = Algorithm::Sha256.hash(&manifest_bytes);
            blob_store
                .write_blob(PATCH_REGISTRY, &manifest_digest, &manifest_bytes)
                .await
                .unwrap();
            blob_store
                .write_blob(PATCH_REGISTRY, &layer_digest, &layer_bytes)
                .await
                .unwrap();
            let pkg_specific_id = patch_descriptor_id(&patch_config, root_id.as_identifier());
            let pkg_tags_path = tag_store.patch_descriptor_path(&pkg_specific_id);
            PatchTagMap::write_has_descriptor(
                &pkg_tags_path,
                &manifest_digest.to_string(),
                &crate::tasks::patch_discovery::stamp_beside(&pkg_tags_path),
            )
            .await
            .unwrap();

            // Build the root InstallInfo from the seeded package.
            let root_pkg_path = store.path(&root_id);
            roots.push(std::sync::Arc::new(InstallInfo::new(
                root_id.clone(),
                serde_json::from_str::<metadata::Metadata>(
                    &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
                )
                .unwrap(),
                ResolvedPackage::new(),
                ocx_store::file_structure::PackageDir { dir: root_pkg_path },
            )));
        }

        // Extract the ordered `BASE_*` suffixes (admitted order) and `OVERLAY_*`
        // suffixes (overlay order) from a resolved env.
        let suffixes = |entries: &[Entry], prefix: &str| -> Vec<String> {
            entries
                .iter()
                .filter_map(|entry| entry.key.strip_prefix(prefix).map(str::to_string))
                .collect()
        };

        // Run resolution repeatedly. Each run fans the three descriptor loads out
        // over a JoinSet (nondeterministic completion order); the emitted order must
        // be identical every time AND the overlay order must equal the admitted order.
        let mut baseline: Option<(Vec<String>, Vec<String>)> = None;
        for run in 0..12 {
            let entries = manager
                .resolve_env(
                    &roots,
                    false,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();
            let base_order = suffixes(&entries, "BASE_");
            let overlay_order = suffixes(&entries, "OVERLAY_");

            assert_eq!(
                base_order.len(),
                3,
                "run {run}: all three admitted bases must emit their BASE_* var; got {base_order:?}"
            );
            assert_eq!(
                overlay_order, base_order,
                "run {run}: overlay emission order must equal admitted (compose) order; got overlay {overlay_order:?} vs admitted {base_order:?}"
            );

            match &baseline {
                None => baseline = Some((base_order, overlay_order)),
                Some((base_first, overlay_first)) => {
                    assert_eq!(
                        &base_order, base_first,
                        "run {run}: admitted order must be stable across runs; got {base_order:?} vs {base_first:?}"
                    );
                    assert_eq!(
                        &overlay_order, overlay_first,
                        "run {run}: overlay order must be stable across runs (parallel load must not reorder); got {overlay_order:?} vs {overlay_first:?}"
                    );
                }
            }
        }
    }

    // ── F6: pkg-specific descriptor overrides global for same companion key ───

    /// F6 regression: when both a global and a package-specific descriptor
    /// have an entry for the same companion identifier (but different
    /// `required` flags), the package-specific entry wins (last-wins merge).
    ///
    /// Setup:
    ///   - global descriptor: rule matching "rootpkg" → companion with required=false
    ///   - pkg-specific descriptor for "rootpkg": rule matching "rootpkg" →
    ///     same companion but overriding to required=true
    ///   - companion NOT installed locally
    ///
    /// Expected: the merged companion is required=true (pkg-specific wins), so
    /// `resolve_env` returns `Err` (not `Ok` with skip).
    ///
    /// Traceability: F6 — pkg-specific override semantic; merge_companions last-wins.
    #[tokio::test(flavor = "multi_thread")]
    async fn f6_pkg_specific_descriptor_overrides_global_companion_required_flag() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id, patch_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        // Tier required=false; companion required flag comes from per-rule required field.
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: false,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // Companion: NOT installed locally so find_companion_local → Ok(None).
        let companion_tag_id = PackageRef::new_registry("shared-companion", PATCH_REGISTRY).clone_with_tag("latest");

        // Helper: write a descriptor blob and return its manifest digest.
        let write_descriptor = |required_flag: bool| {
            let descriptor_json = serde_json::json!({
                "version": 1,
                "rules": [{
                    "match": "*",
                    "packages": [companion_tag_id.to_string()],
                    "required": required_flag,
                }]
            })
            .to_string();
            let layer_bytes_owned = descriptor_json.into_bytes();
            (layer_bytes_owned, required_flag)
        };

        // Write global descriptor: required=false.
        let (global_layer_bytes, _) = write_descriptor(false);
        let global_layer_digest = Algorithm::Sha256.hash(&global_layer_bytes);
        let global_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": global_layer_digest.to_string(), "size": global_layer_bytes.len()}]
        })
        .to_string();
        let global_manifest_bytes = global_manifest_json.as_bytes().to_vec();
        let global_manifest_digest = Algorithm::Sha256.hash(&global_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &global_manifest_digest, &global_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &global_layer_digest, &global_layer_bytes)
            .await
            .unwrap();

        let global_id = global_descriptor_id(&patch_config);
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &global_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // Root package to be admitted.
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());

        // Write pkg-specific descriptor for "rootpkg": required=true (overrides global).
        let root_base_id = root_id.as_identifier();
        let (pkg_layer_bytes, _) = write_descriptor(true);
        let pkg_layer_digest = Algorithm::Sha256.hash(&pkg_layer_bytes);
        let pkg_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": pkg_layer_digest.to_string(), "size": pkg_layer_bytes.len()}]
        })
        .to_string();
        let pkg_manifest_bytes = pkg_manifest_json.as_bytes().to_vec();
        let pkg_manifest_digest = Algorithm::Sha256.hash(&pkg_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_manifest_digest, &pkg_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_layer_digest, &pkg_layer_bytes)
            .await
            .unwrap();

        let pkg_specific_id = patch_descriptor_id(&patch_config, root_base_id);
        let pkg_tags_path = tag_store.patch_descriptor_path(&pkg_specific_id);
        PatchTagMap::write_has_descriptor(
            &pkg_tags_path,
            &pkg_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&pkg_tags_path),
        )
        .await
        .unwrap();

        // Build the root InstallInfo from the seeded package.
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Companion is NOT installed locally → find_companion_local → Ok(None).
        // Merged required flag: pkg-specific (true) overrides global (false).
        // C7 fail-closed: must return Err because merged required=true.
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "F6: pkg-specific override of required=true must cause Err when companion absent; got Ok({:?})",
            result.ok()
        );
    }

    // ── F6b: pkg-specific companion env-value overrides global companion ─────────
    //
    // ADR: "package-specific overrides global on a shared key."  The F6 test
    // above only verifies the `required` flag merge.  This live test seeds:
    //   - global descriptor: rule "*" → companion-A (CERT_FILE=global_cert)
    //   - pkg-specific descriptor for "rootpkg": rule "*" → companion-A
    //     (CERT_FILE=pkg_cert, different installed package digest)
    // Both companions carry the same env key.  The pkg-specific companion is
    // installed as a distinct package with a different value, so the
    // last-appended entry (pkg-specific) wins — proving env-value override.

    /// F6b regression: when a global descriptor and a package-specific descriptor
    /// both reference a companion with the **same key** (`CERT_FILE`) but the
    /// pkg-specific companion's value is different from the global companion's,
    /// the pkg-specific companion's value is the last entry appended — it wins
    /// under last-wins semantics.
    ///
    /// Setup:
    ///   - global descriptor: rule "*" → global-companion (CERT_FILE=global_cert)
    ///   - pkg-specific descriptor for "rootpkg": rule "*" → pkg-companion
    ///     (CERT_FILE=pkg_cert)
    ///   - Both companions installed locally with distinct digests.
    ///
    /// Expected: the resolved env contains both CERT_FILE entries; the last one
    /// has value "pkg_cert" (pkg-specific companion appended after global).
    ///
    /// Traceability: ADR "package-specific overrides global on a shared key"
    /// (env-value ordering, not just required-flag override).
    #[tokio::test(flavor = "multi_thread")]
    async fn f6b_pkg_specific_companion_env_value_overrides_global_companion_on_shared_key() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id, patch_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: false,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Global companion: CERT_FILE=global_cert ───────────────────────────
        // Use valid hex chars ('a', 'b') so Digest::try_from succeeds when
        // read_tag_digest parses the stored digest string.
        let global_companion_digest = sha256('a');
        let global_companion_tag_id =
            PackageRef::new_registry("global-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let global_companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("global-companion", PATCH_REGISTRY)
                .clone_with_digest(global_companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &global_companion_pinned,
            &ResolvedPackage::new(),
            "CERT_FILE",
            "global_cert",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &global_companion_tag_id, &global_companion_digest);

        // ── Pkg-specific companion: CERT_FILE=pkg_cert ────────────────────────
        let pkg_companion_digest = sha256('b');
        let pkg_companion_tag_id = PackageRef::new_registry("pkg-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let pkg_companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("pkg-companion", PATCH_REGISTRY).clone_with_digest(pkg_companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &pkg_companion_pinned,
            &ResolvedPackage::new(),
            "CERT_FILE",
            "pkg_cert",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &pkg_companion_tag_id, &pkg_companion_digest);

        // ── Helper: write a descriptor blob and return manifest digest ─────────
        let write_descriptor_blob = |companion_tag: &PackageRef| {
            let descriptor_json = serde_json::json!({
                "version": 1,
                "rules": [{ "match": "*", "packages": [companion_tag.to_string()] }]
            })
            .to_string();
            descriptor_json.into_bytes()
        };

        // Write global descriptor (references global-companion).
        let global_layer_bytes = write_descriptor_blob(&global_companion_tag_id);
        let global_layer_digest = Algorithm::Sha256.hash(&global_layer_bytes);
        let global_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{
                "mediaType": "application/octet-stream",
                "digest": global_layer_digest.to_string(),
                "size": global_layer_bytes.len()
            }]
        })
        .to_string();
        let global_manifest_bytes = global_manifest_json.as_bytes().to_vec();
        let global_manifest_digest = Algorithm::Sha256.hash(&global_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &global_manifest_digest, &global_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &global_layer_digest, &global_layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &global_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // Root package.
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());

        // Write pkg-specific descriptor for "rootpkg" (references pkg-companion).
        let pkg_layer_bytes = write_descriptor_blob(&pkg_companion_tag_id);
        let pkg_layer_digest = Algorithm::Sha256.hash(&pkg_layer_bytes);
        let pkg_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{
                "mediaType": "application/octet-stream",
                "digest": pkg_layer_digest.to_string(),
                "size": pkg_layer_bytes.len()
            }]
        })
        .to_string();
        let pkg_manifest_bytes = pkg_manifest_json.as_bytes().to_vec();
        let pkg_manifest_digest = Algorithm::Sha256.hash(&pkg_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_manifest_digest, &pkg_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_layer_digest, &pkg_layer_bytes)
            .await
            .unwrap();
        let pkg_specific_id = patch_descriptor_id(&patch_config, root_id.as_identifier());
        let pkg_tags_path = tag_store.patch_descriptor_path(&pkg_specific_id);
        PatchTagMap::write_has_descriptor(
            &pkg_tags_path,
            &pkg_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&pkg_tags_path),
        )
        .await
        .unwrap();

        // ── Resolve and assert pkg-specific value is last (wins) ──────────────
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // ── Resolve and assert ─────────────────────────────────────────────────
        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // Both CERT_FILE entries must be present.
        let cert_entries: Vec<_> = entries.iter().filter(|e| e.key == "CERT_FILE").collect();
        assert_eq!(
            cert_entries.len(),
            2,
            "F6b: expected 2 CERT_FILE entries (global-companion + pkg-companion); got {}: {entries:?}",
            cert_entries.len()
        );

        // Global companion is appended first (global descriptor processed first in merge_companions).
        assert_eq!(
            cert_entries[0].value, "global_cert",
            "F6b: first CERT_FILE must be global companion's value (global descriptor first in overlay)"
        );

        // Pkg-specific companion is appended last — wins under last-wins semantics.
        assert_eq!(
            cert_entries[1].value, "pkg_cert",
            "F6b: last CERT_FILE must be pkg-specific companion's value (appended last → overrides global)"
        );
    }

    // ── F7: C1 variant with Modifier::Path ────────────────────────────────────

    /// C1 invariant with a Path-type env var: a companion that declares a PATH
    /// modifier (prepend) must be appended AFTER the root's own PATH declaration.
    ///
    /// With last-wins semantics for prepend-type vars, the companion's prepend
    /// appears last — so it runs first in a colon-separated PATH search.
    ///
    /// This test ensures the global-last invariant works not just for Constant
    /// vars but also for Path vars.
    ///
    /// Traceability: C1 global-last (Modifier::Path variant); F7 regression.
    #[tokio::test(flavor = "multi_thread")]
    async fn f7_c1_global_last_holds_for_path_modifier() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;
        use ocx_package::metadata::env::{EnvBuilder, path::Path as EnvPath, var::Modifier};

        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir).with_patches(Some(test_patch_config()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: has PATH = "/companion/bin" (interface, Path modifier). ──
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("path-companion", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("path-companion", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();

        {
            // Build companion metadata with a Path var.
            let path_var = ocx_package::metadata::env::var::Var {
                key: "PATH".to_string(),
                modifier: Modifier::Path(EnvPath {
                    value: "/companion/bin".to_string(),
                    required: false,
                }),
                visibility: Visibility::INTERFACE,
            };
            let mut builder = EnvBuilder::new();
            builder.add_var(path_var);
            let env = builder.build();
            let metadata = ocx_package::metadata::Metadata::Bundle(ocx_package::metadata::bundle::Bundle {
                binaries: None,
                version: ocx_package::metadata::bundle::Version::V1,
                strip_components: None,
                env,
                dependencies: ocx_package::metadata::dependency::Dependencies::default(),
                entrypoints: ocx_package::metadata::entrypoint::Entrypoints::default(),
                integrations: Default::default(),
            });
            let pkg_path = store.path(&companion_pinned);
            std::fs::create_dir_all(pkg_path.join("content")).unwrap();
            std::fs::write(
                pkg_path.join("metadata.json"),
                serde_json::to_string(&metadata).unwrap(),
            )
            .unwrap();
            std::fs::write(
                pkg_path.join("resolve.json"),
                serde_json::to_string(&ResolvedPackage::new()).unwrap(),
            )
            .unwrap();
        }

        // Companion's root-document tag entry in the wire grammar.
        {
            seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);
        }

        // ── Root: declares PATH = "/root/bin" (interface, Path modifier). ──────
        let root_id = pinned("rootpkg", 'r');
        {
            let path_var = ocx_package::metadata::env::var::Var {
                key: "PATH".to_string(),
                modifier: Modifier::Path(EnvPath {
                    value: "/root/bin".to_string(),
                    required: false,
                }),
                visibility: Visibility::INTERFACE,
            };
            let mut builder = EnvBuilder::new();
            builder.add_var(path_var);
            let env = builder.build();
            let metadata = ocx_package::metadata::Metadata::Bundle(ocx_package::metadata::bundle::Bundle {
                binaries: None,
                version: ocx_package::metadata::bundle::Version::V1,
                strip_components: None,
                env,
                dependencies: ocx_package::metadata::dependency::Dependencies::default(),
                entrypoints: ocx_package::metadata::entrypoint::Entrypoints::default(),
                integrations: Default::default(),
            });
            let pkg_path = store.path(&root_id);
            std::fs::create_dir_all(pkg_path.join("content")).unwrap();
            std::fs::write(
                pkg_path.join("metadata.json"),
                serde_json::to_string(&metadata).unwrap(),
            )
            .unwrap();
            std::fs::write(
                pkg_path.join("resolve.json"),
                serde_json::to_string(&ResolvedPackage::new()).unwrap(),
            )
            .unwrap();
        }

        // ── Global descriptor: rule "*" → path-companion ──────────────────────
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();

        let global_id = global_descriptor_id(&test_patch_config());
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        // ── Resolve and assert C1 global-last for Path vars ───────────────────
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        // Both PATH entries must be present.
        let path_entries: Vec<_> = entries.iter().filter(|e| e.key == "PATH").collect();
        assert_eq!(
            path_entries.len(),
            2,
            "F7: expected 2 PATH entries (root + companion); got {}: {entries:?}",
            path_entries.len()
        );

        // C1 global-last: the root's PATH comes first (compose-phase), the
        // companion's last (overlay). The fixture values are POSIX-absolute
        // literals; on Windows a driveless `/root/bin` is not `is_absolute`, so
        // the resolver joins it onto the install drive (yielding `C:/root/bin`).
        // Assert identity by the distinctive path segment — which survives that
        // platform join — since the invariant under test is the ORDER, not the
        // exact byte value.
        assert!(
            path_entries[0].value.contains("root"),
            "F7: first PATH must be the root's (compose-phase, before overlay); got {:?}",
            path_entries[0].value
        );
        assert!(
            path_entries[1].value.contains("companion"),
            "F7: second PATH must be the companion's (overlay, appended globally last); got {:?}",
            path_entries[1].value
        );
    }

    // ── Fix 2: fail-closed companion cap regression ───────────────────────────

    /// Regression: when merged companion count exceeds MAX_TOTAL_COMPANIONS and
    /// the patch tier is `required=true`, `resolve_env` must return `Err`.
    ///
    /// Setup: two descriptors (global + pkg-specific) each contributing unique
    /// optional companions to reach > MAX_TOTAL_COMPANIONS total companions.
    /// Since they are all UNIQUE identifiers, the dedup in merge_companions
    /// does NOT reduce the count. With `patches.required = true`, the cap
    /// breach must result in `Err(PatchDiscovery(DescriptorTooLarge))`.
    ///
    /// Traceability: Fix 2 — fail-closed cap consistency with Phase 3.
    #[tokio::test(flavor = "multi_thread")]
    async fn fix2_required_tier_over_cap_returns_err() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id, patch_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        // Tier required=true → cap breach must fail closed.
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        let cap = super::super::patch_discovery::MAX_TOTAL_COMPANIONS;
        // Split companions: global gets `cap/2 + 1`, pkg-specific gets `cap/2 + 1`.
        // Total = cap + 2 → exceeds cap. All are unique identifiers (no dedup).
        let half = cap / 2 + 1;

        // Helper: build a descriptor JSON with `n` unique companion identifiers,
        // starting from identifier index `offset`.
        let make_descriptor_json = |n: usize, offset: usize| -> String {
            let packages: Vec<String> = (0..n)
                .map(|i| format!("{}/companion-{:04}:latest", PATCH_REGISTRY, offset + i))
                .collect();
            serde_json::json!({
                "version": 1,
                "rules": [{ "match": "*", "packages": packages }]
            })
            .to_string()
        };

        // Write and register the global descriptor (half companions).
        let global_layer_bytes = make_descriptor_json(half, 0);
        let global_layer_bytes = global_layer_bytes.as_bytes();
        let global_layer_digest = Algorithm::Sha256.hash(global_layer_bytes);
        let global_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": global_layer_digest.to_string(), "size": global_layer_bytes.len()}]
        })
        .to_string();
        let global_manifest_bytes = global_manifest_json.as_bytes();
        let global_manifest_digest = Algorithm::Sha256.hash(global_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &global_manifest_digest, global_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &global_layer_digest, global_layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &global_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // Root package.
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());

        // Write and register the pkg-specific descriptor (another half companions).
        let pkg_layer_bytes = make_descriptor_json(half, half);
        let pkg_layer_bytes = pkg_layer_bytes.as_bytes();
        let pkg_layer_digest = Algorithm::Sha256.hash(pkg_layer_bytes);
        let pkg_manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": pkg_layer_digest.to_string(), "size": pkg_layer_bytes.len()}]
        })
        .to_string();
        let pkg_manifest_bytes = pkg_manifest_json.as_bytes();
        let pkg_manifest_digest = Algorithm::Sha256.hash(pkg_manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_manifest_digest, pkg_manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &pkg_layer_digest, pkg_layer_bytes)
            .await
            .unwrap();
        let pkg_specific_id = patch_descriptor_id(&patch_config, root_id.as_identifier());
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&pkg_specific_id),
            &pkg_manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&pkg_specific_id)),
        )
        .await
        .unwrap();

        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "Fix 2: required tier + over-cap companion count must return Err; got Ok({:?})",
            result.ok()
        );

        // Verify the error is PatchDiscovery(DescriptorTooLarge).
        let err = result.unwrap_err();
        let err_str = format!("{err:?}");
        assert!(
            err_str.contains("DescriptorTooLarge") || err_str.contains("exceeds"),
            "Fix 2: error must be DescriptorTooLarge; got: {err_str}"
        );
    }

    /// Regression: when merged companion count exceeds MAX_TOTAL_COMPANIONS
    /// and the patch tier is `required=false` with all over-cap companions also
    /// optional, `resolve_env` must WARN and truncate (not return Err).
    ///
    /// Traceability: Fix 2 — non-required tier + over-cap → warn + truncate.
    #[tokio::test(flavor = "multi_thread")]
    async fn fix2_non_required_tier_over_cap_warns_and_truncates() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        // Tier required=false → cap breach should warn + truncate.
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: false,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        let cap = super::super::patch_discovery::MAX_TOTAL_COMPANIONS;
        // Build a single descriptor with cap + 1 unique packages (all optional).
        let packages: Vec<String> = (0..=cap)
            .map(|i| format!("{}/companion-optional-{:04}:latest", PATCH_REGISTRY, i))
            .collect();
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": packages }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // Root package.
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Non-required tier with all-optional companions over cap: must succeed
        // (warn + truncate, not Err).
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_ok(),
            "Fix 2: non-required tier + all-optional over-cap companions must succeed (warn+truncate); got: {result:?}"
        );
    }

    // ── Fix 3: cache bypass regression — required companion missing twice ─────

    /// Regression: a required companion that is genuinely missing must fail
    /// closed on BOTH the first lookup AND any cache-hit (second admitted id
    /// with the same companion). The cache value `None` must re-trigger the
    /// required-fail-closed check, not silently skip via the cache.
    ///
    /// Setup:
    ///   - Two admitted identifiers in the root's dep tree: dep1 (PUBLIC) and root.
    ///   - Global descriptor: rule "*" → companion (required=true via tier).
    ///   - Companion NOT installed locally → `find_companion_local` → `Ok(None)`.
    ///   - Two admitted IDs → companion looked up twice (first miss → cache None,
    ///     second → cache hit for None → must still fail closed).
    ///
    /// Expected: `resolve_env` returns `Err` (fails closed; not bypassed by cache).
    ///
    /// Traceability: Fix 3 — cache None re-triggers required fail-closed check.
    #[tokio::test(flavor = "multi_thread")]
    async fn fix3_required_companion_missing_fails_closed_even_on_cache_hit() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        // Tier required=true → all companions are required.
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // Companion: NOT installed locally (no tag-store entry, no package dir).
        let companion_tag_id = PackageRef::new_registry("required-companion", PATCH_REGISTRY).clone_with_tag("latest");

        // Global descriptor: rule "*" → required companion (matches both dep1 and root).
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // dep1: a PUBLIC dep that is in the admitted set.
        let dep1_id = pinned("dep1pkg", 'd');
        seed_package_in_store(&store, &dep1_id, &ResolvedPackage::new());

        // Root: depends on dep1 publicly → two admitted IDs: dep1 + root.
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(
            &store,
            &root_id,
            &ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep1_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
        );
        let root_pkg_path = store.path(&root_id);
        let root = Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: dep1_id.clone(),
                    visibility: Visibility::PUBLIC,
                }],
            },
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Companion is missing. The global "*" rule matches dep1 AND root —
        // so the companion lookup runs for dep1 (cache miss → None → Err immediately).
        // The fix ensures the error is returned on the FIRST encounter, and
        // also that if a later iteration reaches the cache hit for None, it
        // still fails closed (no silent bypass).
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "Fix 3: required companion missing with two admitted IDs must fail closed; got Ok({:?})",
            result.ok()
        );

        let err_str = format!("{:?}", result.unwrap_err());
        assert!(
            err_str.contains("required-companion") || err_str.contains("RequiredCompanionFailed"),
            "Fix 3: error must reference the required companion; got: {err_str}"
        );
    }

    // ── Recursion / projection guard ──────────────────────────────────────────

    // ── Schema regression: root-document envelope — required companion missing ─

    /// Regression for the schema bug: `find_companion_local` previously read the
    /// companion's root document as a raw `BTreeMap<String, String>`, which fails
    /// on the real on-disk root-document envelope (`{"repository":...,"tags":{...}}`,
    /// `adr_index_indirection.md` A2).
    ///
    /// This test seeds the companion's root document in the **correct** schema
    /// but does NOT install the companion package itself (no manifest blob, no
    /// package dir).  The expected outcome is `Err(RequiredCompanionFailed)` —
    /// i.e. `find_companion_local` parses the root document correctly (no schema
    /// error), resolves the digest, looks up the package store (miss →
    /// `Ok(None)`), and then the required-fail-closed arm fires.
    ///
    /// Before the fix, `read_tag_digest` would return `Err` on the real
    /// root-document file, which silently skipped the companion — a C7 violation.
    ///
    /// Traceability: schema regression + C7 fail-closed on real root-document path.
    #[tokio::test(flavor = "multi_thread")]
    async fn schema_regression_required_companion_root_document_envelope_missing_package_returns_err() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true, // required=true → must fail closed
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // Companion tag ID whose root document will be written in the REAL
        // envelope format — but no package is installed (no package dir, no blob).
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("required-ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        // Write the companion's root document in the correct schema.
        // Before the fix, `read_tag_digest` would fail to parse this and silently
        // skip the required companion — a C7 violation.  After the fix,
        // `fetch_manifest_digest(Op::Query)` parses it correctly, returns
        // `Ok(Some(digest))`, then `find_in_store` returns `Ok(None)` (not
        // installed), and the required-fail-closed arm fires.
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);
        // NOTE: deliberately NOT seeding the package dir — companion is not installed.

        // Global descriptor: rule "*" → required companion.
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // Root with no deps — still admitted (roots always in admitted set).
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());
        let root_pkg_path = store.path(&root_id);
        let root = std::sync::Arc::new(ocx_package::install_info::InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Must return Err (required companion present in tag store but not installed
        // as a package → fail closed).  Before the fix this returned Ok(()) because
        // the schema mismatch in `read_tag_digest` produced a silent Err → warn+skip.
        let result = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "schema regression: required companion with correct root-document tag but missing package must return Err; got Ok({:?})",
            result.ok()
        );

        let err_str = format!("{:?}", result.unwrap_err());
        assert!(
            err_str.contains("required-ca-bundle") || err_str.contains("RequiredCompanionFailed"),
            "schema regression: error must reference the required companion; got: {err_str}"
        );
    }

    /// Regression: a required companion that is fully installed (correct
    /// root-document tag + manifest blob + package dir with interface env var)
    /// must have its interface env appear in the overlay output.
    ///
    /// This test proves the real resolution path (root document → digest →
    /// package store → compose) works end-to-end when the companion IS installed.
    ///
    /// Traceability: schema regression — real path resolves + env surfaces.
    #[tokio::test(flavor = "multi_thread")]
    async fn schema_regression_required_companion_fully_installed_env_appears_in_overlay() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true, // required=true, so any resolution error is fatal
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── Companion: fully installed (root-document tag + package dir + interface var). ──
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();

        // Seed the companion's package in the store with an INTERFACE env var.
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "CA_BUNDLE",
            "/etc/ssl/certs/ca-bundle.crt",
            Visibility::INTERFACE,
        );

        // Write the companion's root document in the correct envelope format.
        // This is the on-disk shape produced by a real Phase 3 install.
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // ── Global descriptor: rule "*" → companion ────────────────────────────
        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // ── Root with no deps ──────────────────────────────────────────────────
        let root_id = pinned("rootpkg", 'r');
        seed_package_in_store(&store, &root_id, &ResolvedPackage::new());
        let root_pkg_path = store.path(&root_id);
        let root = std::sync::Arc::new(ocx_package::install_info::InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ));

        // Must succeed and include the companion's CA_BUNDLE env var in the output.
        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        assert!(
            entries.iter().any(|e| e.key == "CA_BUNDLE"),
            "schema regression: fully-installed required companion's INTERFACE var must appear in overlay; entries: {entries:?}"
        );
        let ca_entry = entries.iter().find(|e| e.key == "CA_BUNDLE").unwrap();
        assert_eq!(
            ca_entry.value, "/etc/ssl/certs/ca-bundle.crt",
            "schema regression: CA_BUNDLE value must match companion's seeded value"
        );
    }

    /// The companion projection (`composer::compose_companion`) is
    /// NOT itself patched — companions are projected via a plain compose call
    /// that does not recurse into `build_site_patch_set`.
    ///
    /// This is a structural property: the overlay lives in `resolve_env`, not in
    /// `compose`.  Since the companion projection calls `compose` directly,
    /// not `resolve_env`, there is no recursion path.
    ///
    /// This test verifies the structural guard using the admitted-set output
    /// from a plain compose call — does not depend on the stub.  PASSES.
    ///
    /// Traceability: Recursion/projection guard (companion compose is plain,
    /// not recursive through resolve_env).
    #[tokio::test]
    async fn companion_projection_via_plain_compose_has_no_recursive_overlay() {
        let dir = TempDir::new().unwrap();
        let store = make_store(dir.path());

        // Simulate what the Phase 4 implementation does: project a companion
        // via a plain compose call.
        let companion_id = pinned("companion-tool", 'c');
        seed_package_with_constant_var(
            &store,
            &companion_id,
            &ResolvedPackage::new(),
            "COMPANION_VAR",
            "companion_val",
            Visibility::INTERFACE,
        );
        let companion_pkg_path = store.path(&companion_id);
        let companion = Arc::new(InstallInfo::new(
            companion_id.clone(),
            serde_json::from_str::<metadata::Metadata>(
                &std::fs::read_to_string(companion_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir {
                dir: companion_pkg_path,
            },
        ));

        // Plain compose — no patch overlay (compose is patch-agnostic).
        let out = composer::compose(&[companion], &store, false, &composer::ComposePaths::digest_only())
            .await
            .unwrap();

        // The companion's interface var must be projected.
        assert!(
            out.entries.iter().any(|e| e.key == "COMPANION_VAR"),
            "companion's interface var must appear in plain compose projection"
        );

        // The companion's admitted set should only contain itself (no sub-overlay).
        assert_eq!(
            out.admitted.len(),
            1,
            "companion projection admitted set must contain exactly the companion; got {:?}",
            out.admitted
        );
    }

    // ── Index-mode independence + offline-view overlay (Codex no-ship #2/#3) ─────

    /// Build a `PackageManager` whose index is in [`ChainMode::Remote`] with **no
    /// configured sources**.
    ///
    /// In `Remote` mode a tag-addressed `Op::Query` bypasses the local index read
    /// and routes straight to the sources (here: none → `Ok(None)`). A manager
    /// built this way therefore CANNOT resolve a locally-installed companion tag
    /// through its own `index()` — which is exactly why the companion overlay must
    /// resolve companions through a guaranteed-local index, not the manager's
    /// mode-sensitive one.
    fn make_remote_manager(dir: &TempDir) -> PackageManager {
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(dir.path().join("index")),
            }),
            Vec::new(),
            ChainMode::Remote,
        );
        PackageManager::new(fs, index, None, REGISTRY)
    }

    /// Seed a fully-installed **global** companion into `manager`'s file structure:
    /// the companion's root-document tag, optionally its package directory (carrying an
    /// `INTERFACE` env var `CA_BUNDLE`), and the global `__ocx.patch` descriptor
    /// (rule `*` → companion) recorded as `LookedHasDescriptor`.
    ///
    /// When `seed_package` is `false` the package directory is omitted (companion
    /// tag present but package missing → the required-fail-closed path). Returns
    /// the companion's interface `(key, value)` pair.
    pub(super) async fn seed_installed_global_companion(
        manager: &PackageManager,
        patch_config: &ocx_config::patch::ResolvedPatchConfig,
        seed_package: bool,
    ) -> (&'static str, &'static str) {
        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        if seed_package {
            let companion_pinned = PinnedPackageRef::try_from(
                PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
            )
            .unwrap();
            seed_package_with_constant_var(
                &store,
                &companion_pinned,
                &ResolvedPackage::new(),
                "CA_BUNDLE",
                "/etc/ssl/certs/ca-bundle.crt",
                Visibility::INTERFACE,
            );
        }

        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);
        seed_global_descriptor(manager, patch_config, &[&companion_tag_id]).await;

        ("CA_BUNDLE", "/etc/ssl/certs/ca-bundle.crt")
    }

    /// Seed the global `__ocx.patch` descriptor as `LookedHasDescriptor`, with a
    /// single catch-all rule (`*`) naming every companion in `companion_tag_ids`.
    ///
    /// Writes the blobs `build_site_patch_set` reads back offline: the layer
    /// carrying the descriptor document, the manifest pointing at it, and the
    /// tag-store record naming that manifest digest.
    pub(super) async fn seed_global_descriptor(
        manager: &PackageManager,
        patch_config: &ocx_config::patch::ResolvedPatchConfig,
        companion_tag_ids: &[&PackageRef],
    ) {
        seed_global_descriptor_matching(manager, patch_config, "*", companion_tag_ids).await;
    }

    /// [`seed_global_descriptor`] with one rule whose `match` glob is `rule_match`.
    pub(super) async fn seed_global_descriptor_matching(
        manager: &PackageManager,
        patch_config: &ocx_config::patch::ResolvedPatchConfig,
        rule_match: &str,
        companion_tag_ids: &[&PackageRef],
    ) {
        let packages: Vec<String> = companion_tag_ids.iter().map(|id| id.to_string()).collect();
        seed_global_descriptor_rules(
            manager,
            patch_config,
            serde_json::json!([{ "match": rule_match, "packages": packages }]),
        )
        .await;
    }

    /// [`seed_global_descriptor`] with a verbatim `rules` array.
    pub(crate) async fn seed_global_descriptor_rules(
        manager: &PackageManager,
        patch_config: &ocx_config::patch::ResolvedPatchConfig,
        rules: serde_json::Value,
    ) {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        let descriptor_json = serde_json::json!({ "version": 1, "rules": rules }).to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();
        let global_id = global_descriptor_id(patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();
    }

    /// Build a root `InstallInfo` (no deps) seeded in `store`.
    pub(super) fn seed_root_arc(store: &PackageStore, name: &str, hex_char: char) -> Arc<InstallInfo> {
        let root_id = pinned(name, hex_char);
        seed_package_in_store(store, &root_id, &ResolvedPackage::new());
        let root_pkg_path = store.path(&root_id);
        Arc::new(InstallInfo::new(
            root_id.clone(),
            serde_json::from_str::<ocx_package::metadata::Metadata>(
                &std::fs::read_to_string(root_pkg_path.join("metadata.json")).unwrap(),
            )
            .unwrap(),
            ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: root_pkg_path },
        ))
    }

    /// A pinned companion already installed answers `install_companion` from the store: a pull
    /// would re-verify its signatures over the network on every compose.
    ///
    /// The manager has no client and a source-less index, so any pull fails; success proves none ran.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pinned_installed_companion_installs_without_a_pull() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        seed_installed_global_companion(&manager, &patch_config, true).await;
        let companion_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        let installed = manager
            .install_companion(
                &companion_id,
                ocx_oci::Platform::host_or_any(),
                super::super::patch_discovery::PatchDiscoveryMode::Lazy,
            )
            .await
            .unwrap_or_else(|error| panic!("an installed, pinned companion must need no pull; got: {error}"));
        assert_eq!(installed.identifier().digest().to_string(), sha256('c').to_string());
    }

    /// Install and pull re-verify and repair a pinned, installed companion: the store shortcut is
    /// compose-only. The manager cannot pull, so reaching the pull fails.
    #[tokio::test(flavor = "multi_thread")]
    async fn revalidate_pulls_a_pinned_installed_companion() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        seed_installed_global_companion(&manager, &patch_config, true).await;
        let companion_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        let result = manager
            .install_companion(
                &companion_id,
                ocx_oci::Platform::host_or_any(),
                super::super::patch_discovery::PatchDiscoveryMode::Revalidate,
            )
            .await;
        assert!(
            result.is_err(),
            "Revalidate must pull the pinned companion, never answer from the store"
        );
    }

    /// Regression (Codex no-ship): the companion overlay must resolve companions
    /// from **local installed state in every index mode**, including `--remote`.
    ///
    /// A `ChainMode::Remote` index routes a tag-addressed `Op::Query` to its
    /// sources (here none), so resolving the companion through the manager's own
    /// `index()` would miss the locally-installed tag and — for a `required`
    /// companion — wrongly fail closed (or contact the registry when sources are
    /// configured). The companion IS installed locally; the overlay must apply.
    ///
    /// Before the fix `find_companion_local` used `self.index()` → under Remote
    /// mode this returned `None` and the required-fail-closed arm fired even though
    /// the companion was installed. After the fix the lookup goes through a
    /// guaranteed-local index, so the overlay applies regardless of mode.
    #[tokio::test(flavor = "multi_thread")]
    async fn remote_mode_companion_overlay_resolves_from_local_state() {
        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        // Remote-mode index with no sources: resolving a tag through `index()`
        // yields `None`, so success here proves the companion came from local state.
        let manager = make_remote_manager(&dir).with_patches(Some(patch_config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &patch_config, true).await;

        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'r');
        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap_or_else(|e| {
                panic!("remote-mode overlay must resolve the locally-installed companion, got Err: {e:?}")
            });

        let entry = entries
            .iter()
            .find(|e| e.key == key)
            .unwrap_or_else(|| panic!("remote-mode overlay must include companion var '{key}'; entries: {entries:?}"));
        assert_eq!(
            entry.value, value,
            "companion overlay value must match seeded interface var"
        );
    }

    /// Regression (Codex no-ship): `offline_view` must **preserve** the patch tier
    /// so already-discovered companion overlays still apply on local-only env paths
    /// (`ocx direnv export`, the global toolchain). ADR C4/C6 ("works offline once
    /// synced"; zip-`OCX_HOME` → offline → identical patched env).
    ///
    /// Before the fix `offline_view` set `patches: None`, so the overlay was
    /// silently dropped on exactly the offline exporters that should still apply it.
    #[tokio::test(flavor = "multi_thread")]
    async fn offline_view_applies_installed_companion_overlay() {
        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &patch_config, true).await;

        // Derive the offline view exactly as the CLI does, over the same stores.
        let local_index = LocalIndex::new(LocalConfig {
            index_store: IndexStore::new(dir.path().join("index")),
        });
        let offline = manager.offline_view(local_index);
        assert!(offline.is_offline(), "offline_view must produce an offline manager");

        let root = seed_root_arc(&offline.file_structure().packages.clone(), "rootpkg", 'r');
        let entries = offline
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap_or_else(|e| {
                panic!("offline_view must apply the already-installed companion overlay, got Err: {e:?}")
            });

        assert!(
            entries.iter().any(|e| e.key == key && e.value == value),
            "offline_view overlay must include companion var '{key}'; entries: {entries:?}"
        );
    }

    /// Regression (Codex no-ship): a `required` companion that is missing on an
    /// `offline_view` path must **fail closed** (C7) — not silently skip. Before
    /// the fix `offline_view` dropped the patch tier, so the required companion was
    /// neither applied nor reported missing (fail-OPEN).
    #[tokio::test(flavor = "multi_thread")]
    async fn offline_view_required_missing_companion_fails_closed() {
        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        // seed_package = false → companion tag present, package missing.
        seed_installed_global_companion(&manager, &patch_config, false).await;

        let local_index = LocalIndex::new(LocalConfig {
            index_store: IndexStore::new(dir.path().join("index")),
        });
        let offline = manager.offline_view(local_index);

        let root = seed_root_arc(&offline.file_structure().packages.clone(), "rootpkg", 'r');
        let result = offline
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "offline_view with a required-but-missing companion must fail closed; got Ok({:?})",
            result.ok()
        );
        let err_str = format!("{:?}", result.unwrap_err());
        assert!(
            err_str.contains("required-ca-bundle")
                || err_str.contains("ca-bundle")
                || err_str.contains("RequiredCompanionFailed"),
            "offline_view fail-closed error must reference the required companion; got: {err_str}"
        );
    }

    // ── One integrations row per (package, namespace) ───────────────────────
    //
    // A companion's closure skips packages the base or an earlier companion
    // emitted, but a companion itself is always emitted, so a companion an
    // earlier composition already reached still arrives at the merge twice:
    // the one-row-per-(package, namespace) contract is owned by the merge.

    /// Seed `store` with a dependency that declares exactly one integrations
    /// namespace, and return it together with the TC that reaches it.
    fn seed_shared_customizing_dep(store: &PackageStore) -> (PinnedPackageRef, ResolvedPackage) {
        let shared_dep = pinned("shareddep", 'd');
        seed_package_with_metadata(
            store,
            &shared_dep,
            &ResolvedPackage::new(),
            &serde_json::json!({
                "type": "bundle",
                "version": 1,
                "integrations": { "vendor.shared": { "declared-by": "shareddep" } },
            }),
        );
        (shared_dep.clone(), tc_reaching(&shared_dep))
    }

    /// A transitive closure whose single PUBLIC dependency is `identifier`.
    fn tc_reaching(identifier: &PinnedPackageRef) -> ResolvedPackage {
        ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: identifier.clone(),
                visibility: Visibility::PUBLIC,
            }],
        }
    }

    /// The same package at the same digest, named with an advisory tag.
    ///
    /// Two packages may reach one dependency under different advisory tags —
    /// `zlib:1.3@X` from one, `zlib:1@X` from the other — which is the whole
    /// meaning of "advisory". Both compose calls emit the TAG-BEARING
    /// identifier on the row (`composer.rs:376`, `:458`), so a merge-site dedup
    /// keyed on the raw identifier sees two packages where there is one.
    ///
    /// The package store keys on registry + digest, so the tagged name loads the
    /// same seeded package.
    fn with_advisory_tag(identifier: &PinnedPackageRef, tag: &str) -> PinnedPackageRef {
        // `clone_with_tag` drops the digest and `clone_with_digest` keeps the
        // tag, so this order — and only this order — yields both.
        let tagged = PinnedPackageRef::try_from(
            identifier
                .as_identifier()
                .clone_with_tag(tag)
                .clone_with_digest(identifier.digest()),
        )
        .unwrap();
        assert_eq!(
            tagged.digest(),
            identifier.digest(),
            "the tagged name must keep the digest"
        );
        assert_eq!(tagged.tag(), Some(tag), "the tagged name must carry the advisory tag");
        assert_ne!(
            tagged, *identifier,
            "the two names must differ, or the fixture proves nothing"
        );
        assert_eq!(
            tagged.strip_advisory(),
            identifier.strip_advisory(),
            "the two names must differ ONLY by the advisory tag"
        );
        tagged
    }

    /// Install a companion at `name` whose transitive closure is `resolved`, and
    /// return the tag identifier the descriptor rule names it by paired with the
    /// pinned identifier its own contributions are attributed to.
    ///
    /// The companion declares one namespace of its own, `vendor.companion`, so a
    /// test can prove the projection engaged: a count over a namespace the base
    /// also reaches cannot tell "deduped to one row" from "the companion never
    /// contributed", and an optional companion that fails to resolve is
    /// warn-skipped in silence.
    ///
    /// The returned pin keeps the advisory tag, because that is what
    /// `resolve_companion_pinned` attributes a companion's rows to; the package
    /// store keys on registry + digest, so seeding is unaffected either way.
    fn seed_companion_with_tc(
        manager: &PackageManager,
        name: &str,
        hex_char: char,
        resolved: &ResolvedPackage,
    ) -> (PackageRef, PinnedPackageRef) {
        let digest = sha256(hex_char);
        let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("latest");
        let pinned_id = PinnedPackageRef::try_from(tag_id.clone_with_digest(digest.clone())).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &pinned_id,
            resolved,
            &serde_json::json!({
                "type": "bundle",
                "version": 1,
                "integrations": { "vendor.companion": { "declared-by": name } },
            }),
        );
        seed_companion_pin(manager.file_structure(), &tag_id, &digest);
        (tag_id, pinned_id)
    }

    /// Count the composed rows attributing `namespace` to `identifier`.
    /// Counted by package identity, advisory tag ignored — the contract is one
    /// row per (package, namespace), and two advisory tags on one digest are one
    /// package. A tag-sensitive count would report 1 for each of two rows that
    /// name the same package differently, which is the duplicate itself.
    fn integration_rows(attribution: &super::AdmittedClaims, identifier: &PinnedPackageRef, namespace: &str) -> usize {
        attribution
            .integrations
            .iter()
            .filter(|(id, entry)| id.strip_advisory() == identifier.strip_advisory() && entry.namespace == namespace)
            .count()
    }

    /// A dependency reachable from BOTH a base root and a patch companion
    /// contributes its integrations exactly once.
    ///
    /// The two legs reach the dep under DIFFERENT advisory tags: rows carry the
    /// tag-bearing identifier, so a dedup key that does not strip the tag sees
    /// two packages and the consumer receives the identical (package, namespace)
    /// row twice, which reads as two independent declarations.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dep_reachable_from_a_base_and_a_companion_contributes_one_row() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let (shared_dep, reaching_tc) = seed_shared_customizing_dep(&store);
        let companion_tc = tc_reaching(&with_advisory_tag(&shared_dep, "1"));
        let (companion_tag_id, companion_pinned) = seed_companion_with_tc(&manager, "ca-bundle", 'c', &companion_tc);
        seed_global_descriptor(&manager, &config, &[&companion_tag_id]).await;

        // The base root reaches the same dependency through its own TC.
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', reaching_tc));

        let (_entries, _compose_count, _provenance, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_attribution must succeed");

        assert_eq!(
            integration_rows(&attribution, &shared_dep, "vendor.shared"),
            1,
            "a dep reachable from both the base and a companion must contribute one row, not one per compose; \
             rows: {:?}",
            attribution.integrations
        );

        // Positive control, deliberately asserted AFTER the dedup count: the base
        // root alone already emits that one `vendor.shared` row, so `== 1` is
        // equally satisfied by a companion that never engaged — and this tier is
        // `required: false`, so a companion that fails to resolve or project is
        // warn-skipped without a trace. Only a namespace nothing but the companion
        // declares separates "deduped" from "never contributed".
        assert_eq!(
            integration_rows(&attribution, &companion_pinned, "vendor.companion"),
            1,
            "the companion projection must have engaged and contributed its own namespace, \
             or the dedup assertion above proves nothing; rows: {:?}",
            attribution.integrations
        );
    }

    /// Two companions reaching one shared dependency contribute its
    /// integrations once between them.
    ///
    /// Same shape as `a_dep_reachable_from_a_base_and_a_companion_contributes_one_row`
    /// with the base removed: both projections land in the SAME overlay under one
    /// admitted base, so a dedup keyed on the companion identifier cannot catch it,
    /// and the two advisory tags must still collapse to one package.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_companions_reaching_one_dep_contribute_one_row() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let (shared_dep, reaching_tc) = seed_shared_customizing_dep(&store);
        let tagged_tc = tc_reaching(&with_advisory_tag(&shared_dep, "1"));
        let (first, _) = seed_companion_with_tc(&manager, "ca-bundle", 'c', &reaching_tc);
        let (second, _) = seed_companion_with_tc(&manager, "proxy-config", 'e', &tagged_tc);
        seed_global_descriptor(&manager, &config, &[&first, &second]).await;

        // The base itself declares nothing and reaches nothing — both rows can
        // only come from the two companion projections.
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (_entries, _compose_count, _provenance, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_attribution must succeed");

        assert_eq!(
            integration_rows(&attribution, &shared_dep, "vendor.shared"),
            1,
            "two companions sharing one dep must contribute its row once; rows: {:?}",
            attribution.integrations
        );
    }

    /// A companion that an earlier companion already reached as a dependency contributes its
    /// integrations row once: the dependency reach collected it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_an_earlier_companion_reaches_contributes_its_row_once() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));

        let (second, second_pinned) = seed_companion_with_tc(&manager, "proxy-config", 'e', &ResolvedPackage::new());
        let (first, _) = seed_companion_with_tc(
            &manager,
            "ca-bundle",
            'c',
            &tc_reaching(&with_advisory_tag(&second_pinned, "1")),
        );
        seed_global_descriptor(&manager, &config, &[&first, &second]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (_entries, _compose_count, _provenance, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_attribution must succeed");

        assert_eq!(
            integration_rows(&attribution, &second_pinned, "vendor.companion"),
            1,
            "a companion reached earlier as a dependency must contribute its row once; rows: {:?}",
            attribution.integrations
        );
    }

    /// A companion an earlier companion reached as a dependency emitted its interface side there:
    /// its own composition adds no second var or claim, only its private vars under `--self`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_an_earlier_companion_reaches_is_emitted_and_claimed_once() {
        for self_view in [false, true] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let digest = sha256('e');
            let second = PackageRef::new_registry("proxy-config", PATCH_REGISTRY).clone_with_tag("latest");
            let second_pinned = PinnedPackageRef::try_from(second.clone_with_digest(digest.clone())).unwrap();
            seed_package_with_metadata(
                &manager.file_structure().packages,
                &second_pinned,
                &ResolvedPackage::new(),
                &serde_json::json!({
                    "type": "bundle",
                    "version": 1,
                    "binaries": ["proxytool"],
                    "env": [constant_var("PROXY_PUBLIC", "public"), constant_var("PROXY_PRIVATE", "private")],
                }),
            );
            seed_companion_pin(manager.file_structure(), &second, &digest);
            let first = seed_companion_with_var(
                &manager,
                "ca-bundle",
                'c',
                &tc_reaching(&with_advisory_tag(&second_pinned, "1")),
                "CA_VAR",
            );
            seed_global_descriptor(&manager, &config, &[&first, &second]).await;
            let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

            let (entries, _, _, attribution) = manager
                .resolve_env_with_attribution(
                    &[root],
                    self_view,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            assert_eq!(
                attribution.companions.len(),
                2,
                "self_view={self_view}: premise, both companions project; claims: {:?}",
                attribution.companions
            );
            assert_eq!(
                count_key(&entries, "PROXY_PUBLIC"),
                1,
                "self_view={self_view}: entries {entries:?}"
            );
            assert_eq!(
                count_key(&entries, "PROXY_PRIVATE"),
                usize::from(self_view),
                "self_view={self_view}: the private var reaches only a private projection; entries {entries:?}"
            );
            let proxytool_claims = attribution
                .binaries
                .iter()
                .filter(|(owner, name)| owner.digest() == digest && name.as_str() == "proxytool")
                .count();
            assert_eq!(
                proxytool_claims, 1,
                "self_view={self_view}: claims {:?}",
                attribution.binaries
            );
        }
    }

    // ── A dependency shared with the base or another companion emits once ──

    /// Install a companion whose closure is `resolved` and whose own interface var `var_key`
    /// proves its projection engaged; returns the tag identifier a descriptor names it by.
    fn seed_companion_with_var(
        manager: &PackageManager,
        name: &str,
        hex_char: char,
        resolved: &ResolvedPackage,
        var_key: &str,
    ) -> PackageRef {
        let digest = sha256(hex_char);
        let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("latest");
        let pinned_id = PinnedPackageRef::try_from(tag_id.clone_with_digest(digest.clone())).unwrap();
        seed_package_with_constant_var(
            &manager.file_structure().packages,
            &pinned_id,
            resolved,
            var_key,
            name,
            Visibility::INTERFACE,
        );
        seed_companion_pin(manager.file_structure(), &tag_id, &digest);
        tag_id
    }

    /// A dependency the base already emits keeps its base position and is not repeated in the
    /// overlay, so it carries no patch provenance.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dependency_shared_with_the_base_is_emitted_once_at_its_base_position() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let shared_dep = pinned("shareddep", 'd');
        seed_package_with_constant_var(
            &store,
            &shared_dep,
            &ResolvedPackage::new(),
            "SHARED_VAR",
            "shared",
            Visibility::INTERFACE,
        );
        let companion = seed_companion_with_var(&manager, "ca-bundle", 'c', &tc_reaching(&shared_dep), "COMPANION_VAR");
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', tc_reaching(&shared_dep)));

        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        let overlay = &entries[patch_start..patch_start + provenance.len()];
        assert!(
            overlay.iter().any(|e| e.key == "COMPANION_VAR"),
            "positive control: the companion projection engaged; entries: {entries:?}"
        );
        let shared_positions: Vec<usize> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.key == "SHARED_VAR")
            .map(|(index, _)| index)
            .collect();
        assert_eq!(
            shared_positions.len(),
            1,
            "a dependency shared by the base and a companion must be emitted once; entries: {entries:?}"
        );
        assert!(
            shared_positions[0] < patch_start,
            "the shared dependency keeps its base position, outside the overlay; entries: {entries:?}, \
             patch_start: {patch_start}"
        );
    }

    /// Two companions reaching one dependency emit it once, under the first; the second still
    /// contributes its own var.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dependency_shared_by_two_companions_is_emitted_once() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let shared_dep = pinned("shareddep", 'd');
        seed_package_with_constant_var(
            &store,
            &shared_dep,
            &ResolvedPackage::new(),
            "SHARED_VAR",
            "shared",
            Visibility::INTERFACE,
        );
        let first = seed_companion_with_var(&manager, "ca-bundle", 'c', &tc_reaching(&shared_dep), "FIRST_VAR");
        let second = seed_companion_with_var(&manager, "proxy-config", 'e', &tc_reaching(&shared_dep), "SECOND_VAR");
        seed_global_descriptor(&manager, &config, &[&first, &second]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        let overlay = &entries[patch_start..patch_start + provenance.len()];
        for marker in ["FIRST_VAR", "SECOND_VAR"] {
            assert!(
                overlay.iter().any(|e| e.key == marker),
                "positive control: both companions engaged (missing {marker}); entries: {entries:?}"
            );
        }
        let shared: Vec<usize> = overlay
            .iter()
            .enumerate()
            .filter(|(_, e)| e.key == "SHARED_VAR")
            .map(|(index, _)| index)
            .collect();
        assert_eq!(
            shared.len(),
            1,
            "a dependency two companions share must be emitted once; entries: {entries:?}"
        );
        assert_eq!(
            provenance[shared[0]].companion, first,
            "the shared dependency is emitted under the first companion; provenance: {provenance:?}"
        );
    }

    // ── A companion whose closure conflicts with its target's is refused ─────

    /// Whether `error` is a required companion failing on a repository/digest conflict.
    fn is_companion_digest_conflict(error: &crate::Error) -> bool {
        let crate::Error::ResolveFailed(package_errors) = error else {
            return false;
        };
        package_errors.iter().any(|package_error| {
            matches!(
                &package_error.kind,
                crate::error::PackageErrorKind::RequiredCompanionFailed { source, .. }
                    if matches!(
                        source.as_ref(),
                        crate::error::PackageErrorKind::Internal(crate::Error::Dependency(
                            crate::error::DependencyError::Conflict { .. }
                        ))
                    )
            )
        })
    }

    /// Seed `conflictdep` at digests `1` and `2`, each carrying `CONFLICT_VAR`; returns both pins.
    fn seed_conflicting_dep(manager: &PackageManager) -> (PinnedPackageRef, PinnedPackageRef) {
        let store = manager.file_structure().packages.clone();
        let first = pinned("conflictdep", '1');
        let second = pinned("conflictdep", '2');
        for dep in [&first, &second] {
            seed_package_with_constant_var(
                &store,
                dep,
                &ResolvedPackage::new(),
                "CONFLICT_VAR",
                &dep.digest().to_string(),
                Visibility::INTERFACE,
            );
        }
        (first, second)
    }

    /// The base reaches one digest of a repository and a required companion another: the env
    /// would carry both, so the companion fails closed on the conflict.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_required_companion_reaching_another_digest_of_a_base_repository_fails_closed() {
        let dir = TempDir::new().unwrap();
        let config = ResolvedPatchConfig {
            required: true,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (base_dep, companion_dep) = seed_conflicting_dep(&manager);
        let companion = seed_companion_with_var(
            &manager,
            "ca-bundle",
            'c',
            &tc_reaching(&companion_dep),
            "COMPANION_VAR",
        );
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', tc_reaching(&base_dep)));

        let error = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect_err("a required companion whose closure conflicts with the base must fail closed");

        assert!(
            error.to_string().contains("required companion"),
            "the failure names the required companion; got: {error}"
        );
        assert!(
            is_companion_digest_conflict(&error),
            "the cause is the repository/digest conflict; got: {error:?}"
        );
    }

    /// The same conflict under an optional companion skips it whole: neither its own var nor
    /// the conflicting digest reaches the env.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_optional_companion_reaching_another_digest_of_a_base_repository_is_skipped() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (base_dep, companion_dep) = seed_conflicting_dep(&manager);
        let companion = seed_companion_with_var(
            &manager,
            "ca-bundle",
            'c',
            &tc_reaching(&companion_dep),
            "COMPANION_VAR",
        );
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', tc_reaching(&base_dep)));

        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("an optional conflicting companion is skipped, not fatal");

        assert!(
            !entries.iter().any(|e| e.key == "COMPANION_VAR"),
            "the conflicting companion is skipped whole; entries: {entries:?}"
        );
        let conflict_values: Vec<&str> = entries
            .iter()
            .filter(|e| e.key == "CONFLICT_VAR")
            .map(|e| e.value.as_str())
            .collect();
        assert_eq!(
            conflict_values,
            vec![base_dep.digest().to_string().as_str()],
            "only the base's digest reaches the env; entries: {entries:?}"
        );
    }

    /// Two companions reaching two digests of one repository conflict with each other: the first
    /// projects, the second is refused (skipped when optional, fatal when required).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_conflicting_with_an_earlier_companion_is_refused() {
        for required in [false, true] {
            let dir = TempDir::new().unwrap();
            let config = ResolvedPatchConfig {
                required,
                ..test_patch_config()
            };
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let (first_dep, second_dep) = seed_conflicting_dep(&manager);
            let first = seed_companion_with_var(&manager, "ca-bundle", 'c', &tc_reaching(&first_dep), "FIRST_VAR");
            let second =
                seed_companion_with_var(&manager, "proxy-config", 'e', &tc_reaching(&second_dep), "SECOND_VAR");
            seed_global_descriptor(&manager, &config, &[&first, &second]).await;
            let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

            let result = manager
                .resolve_env(
                    &[root],
                    false,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await;

            if required {
                let error = result.expect_err("a required companion conflicting with an earlier one fails closed");
                assert!(
                    error.to_string().contains("proxy-config"),
                    "the refused companion is the second; got: {error}"
                );
                assert!(is_companion_digest_conflict(&error), "got: {error:?}");
            } else {
                let entries = result.expect("an optional conflicting companion is skipped, not fatal");
                assert!(
                    entries.iter().any(|e| e.key == "FIRST_VAR"),
                    "positive control: the first companion projects; entries: {entries:?}"
                );
                assert!(
                    !entries.iter().any(|e| e.key == "SECOND_VAR"),
                    "the second, conflicting companion is skipped; entries: {entries:?}"
                );
                let conflict_values: Vec<&str> = entries
                    .iter()
                    .filter(|e| e.key == "CONFLICT_VAR")
                    .map(|e| e.value.as_str())
                    .collect();
                assert_eq!(conflict_values, vec![first_dep.digest().to_string().as_str()]);
            }
        }
    }

    /// A companion's root against another companion's dependency on the same repository at
    /// another digest is a conflict in either order, and the later companion is the one refused.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_root_and_another_companions_dependency_conflict_in_either_order() {
        for root_first in [true, false] {
            let dir = TempDir::new().unwrap();
            let config = ResolvedPatchConfig {
                required: true,
                ..test_patch_config()
            };
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let other_ca_bundle = PinnedPackageRef::try_from(
                PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(sha256('9')),
            )
            .unwrap();
            seed_package_with_constant_var(
                &manager.file_structure().packages,
                &other_ca_bundle,
                &ResolvedPackage::new(),
                "OTHER_CA_VAR",
                "other",
                Visibility::INTERFACE,
            );
            let ca_bundle = seed_companion_with_var(&manager, "ca-bundle", 'c', &ResolvedPackage::new(), "CA_VAR");
            let proxy = seed_companion_with_var(
                &manager,
                "proxy-config",
                'e',
                &tc_reaching(&other_ca_bundle),
                "PROXY_VAR",
            );
            let (order, later) = if root_first {
                ([&ca_bundle, &proxy], "proxy-config")
            } else {
                ([&proxy, &ca_bundle], "ca-bundle")
            };
            seed_global_descriptor(&manager, &config, &order).await;
            let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

            let error = manager
                .resolve_env(
                    &[root],
                    false,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .expect_err("a root against another companion's dependency at another digest conflicts");

            assert!(
                is_companion_digest_conflict(&error),
                "root_first={root_first}: got {error:?}"
            );
            let crate::Error::ResolveFailed(package_errors) = &error else {
                panic!("root_first={root_first}: got {error:?}");
            };
            let refused: Vec<&str> = package_errors
                .iter()
                .filter_map(|package_error| match &package_error.kind {
                    crate::error::PackageErrorKind::RequiredCompanionFailed { companion, .. } => {
                        Some(companion.repository())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                refused,
                vec![later],
                "root_first={root_first}: the later companion is the one refused"
            );
        }
    }

    /// A companion's private edge to another digest stays off an interface projection, so it
    /// is no conflict there: only what the companion's surface admits is judged.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_dependency_its_surface_does_not_admit_is_no_conflict() {
        let dir = TempDir::new().unwrap();
        let config = ResolvedPatchConfig {
            required: true,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (base_dep, companion_dep) = seed_conflicting_dep(&manager);
        let private_edge = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: companion_dep,
                visibility: Visibility::PRIVATE,
            }],
        };
        let companion = seed_companion_with_var(&manager, "ca-bundle", 'c', &private_edge, "COMPANION_VAR");
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', tc_reaching(&base_dep)));

        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("a dependency the companion's surface never admits cannot conflict");

        assert!(
            entries.iter().any(|e| e.key == "COMPANION_VAR"),
            "the companion projects; entries: {entries:?}"
        );
    }

    /// A conflict the base reaches only through a private edge exists on its private surface alone:
    /// refused under `--self`, no conflict on the interface surface.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_conflict_through_a_base_private_dependency_is_refused_under_self_only() {
        for self_view in [false, true] {
            let dir = TempDir::new().unwrap();
            let config = ResolvedPatchConfig {
                required: true,
                ..test_patch_config()
            };
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let (base_dep, companion_dep) = seed_conflicting_dep(&manager);
            let companion = seed_companion_with_env(
                &manager,
                "ca-bundle",
                'c',
                &tc_reaching(&companion_dep),
                serde_json::json!([constant_var("COMPANION_VAR", "public")]),
            );
            seed_global_descriptor(&manager, &config, &[&companion]).await;
            let private_edge = ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: base_dep,
                    visibility: Visibility::PRIVATE,
                }],
            };
            let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', private_edge));

            let result = manager
                .resolve_env(
                    &[root],
                    self_view,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await;

            if self_view {
                let error = result.expect_err("the private surface carries both digests");
                assert!(is_companion_digest_conflict(&error), "got: {error:?}");
            } else {
                let entries = result.expect("the interface surface never carries the base's private dependency");
                assert_eq!(count_key(&entries, "COMPANION_VAR"), 1, "entries: {entries:?}");
            }
        }
    }

    /// A companion whose own root is another digest of a repository the base reaches conflicts.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_root_at_another_digest_of_a_base_dependency_is_refused() {
        let dir = TempDir::new().unwrap();
        let config = ResolvedPatchConfig {
            required: true,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let base_ca_bundle = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(sha256('9')),
        )
        .unwrap();
        seed_package_with_constant_var(
            &manager.file_structure().packages,
            &base_ca_bundle,
            &ResolvedPackage::new(),
            "BASE_CA_VAR",
            "base",
            Visibility::INTERFACE,
        );
        let companion = seed_companion_with_var(&manager, "ca-bundle", 'c', &ResolvedPackage::new(), "CA_VAR");
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(
            dir.path(),
            "rootpkg",
            'r',
            tc_reaching(&base_ca_bundle),
        ));

        let error = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect_err("the env would carry ca-bundle at two digests");

        assert!(is_companion_digest_conflict(&error), "got: {error:?}");
    }

    // ── A companion's launchers stay off PATH; its dependencies' are claimed ──

    /// A companion's `entrypoints/` would launch the companion's own env, not its target's: it
    /// never reaches `PATH`, and no entrypoint claim names the companion.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companions_own_launchers_stay_off_path_and_unclaimed() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let digest = sha256('c');
        let companion = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(companion.clone_with_digest(digest.clone())).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &companion_pinned,
            &ResolvedPackage::new(),
            &serde_json::json!({
                "type": "bundle",
                "version": 1,
                "binaries": ["ctool"],
                "entrypoints": { "patched-tool": {} },
                "env": [constant_var("COMPANION_VAR", "public")],
            }),
        );
        seed_companion_pin(manager.file_structure(), &companion, &digest);
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (entries, _, _, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        assert!(
            entries.iter().any(|e| e.key == "COMPANION_VAR"),
            "positive control: the companion projects; entries: {entries:?}"
        );
        let launchers = manager
            .file_structure()
            .packages
            .package_dir(&companion_pinned)
            .entrypoints();
        assert!(
            !entries
                .iter()
                .any(|e| e.key == "PATH" && std::path::Path::new(&e.value) == launchers),
            "a companion's own launchers stay off PATH; entries: {entries:?}"
        );
        assert!(
            !attribution
                .entrypoints
                .iter()
                .any(|(owner, _)| owner.digest() == digest),
            "no entrypoint claim names the companion; claims: {:?}",
            attribution.entrypoints
        );
        assert!(
            attribution
                .binaries
                .iter()
                .any(|(owner, name)| owner.digest() == digest && name.as_str() == "ctool"),
            "the companion's own binaries stay claimed; claims: {:?}",
            attribution.binaries
        );
    }

    /// A companion's dependency composes like any dependency: its launchers reach `PATH`, and its
    /// binaries and entrypoints are claimed, so a claim never contradicts `PATH`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_dependencys_launchers_and_binaries_are_claimed() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();
        let dep = pinned("toolsdep", 'd');
        seed_package_with_metadata(
            &store,
            &dep,
            &ResolvedPackage::new(),
            &serde_json::json!({
                "type": "bundle",
                "version": 1,
                "binaries": ["dtool"],
                "entrypoints": { "dlaunch": {} },
            }),
        );
        let companion = seed_companion_with_var(&manager, "ca-bundle", 'c', &tc_reaching(&dep), "COMPANION_VAR");
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (entries, _, _, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        let launchers = store
            .package_dir(&dep)
            .launchers(&ocx_store::launcher_generation::LauncherGeneration::host().expect("host launcher blob"));
        assert!(
            entries
                .iter()
                .any(|e| e.key == "PATH" && std::path::Path::new(&e.value) == launchers),
            "positive control: the dependency's launchers reach PATH; entries: {entries:?}"
        );
        assert!(
            attribution
                .entrypoints
                .iter()
                .any(|(owner, name)| owner.digest() == dep.digest() && name.as_str() == "dlaunch"),
            "the dependency's launcher on PATH is claimed; claims: {:?}",
            attribution.entrypoints
        );
        assert!(
            attribution
                .binaries
                .iter()
                .any(|(owner, name)| owner.digest() == dep.digest() && name.as_str() == "dtool"),
            "the dependency's binary is claimed; claims: {:?}",
            attribution.binaries
        );
    }

    // ── Each composed companion is claimed with its surface and dependencies ─

    /// A companion is claimed once with the surface it projected on — its root target's surface,
    /// the interface under a dependency target, their union when it matched both — and with its
    /// resolved dependencies.
    #[tokio::test(flavor = "multi_thread")]
    async fn each_companion_is_claimed_with_its_surface_and_dependencies() {
        for (self_view, root_reaches_dep, surface) in [
            (false, false, Visibility::INTERFACE),
            (true, false, Visibility::PRIVATE),
            (true, true, Visibility::PUBLIC),
        ] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let store = manager.file_structure().packages.clone();
            let companion_dep = pinned("companiondep", 'd');
            seed_package_with_constant_var(
                &store,
                &companion_dep,
                &ResolvedPackage::new(),
                "COMPANION_DEP_VAR",
                "dep",
                Visibility::INTERFACE,
            );
            let companion = seed_companion_with_var(&manager, "ca-bundle", 'c', &tc_reaching(&companion_dep), "CA_VAR");
            seed_global_descriptor(&manager, &config, &[&companion]).await;
            let target_dep = pinned("targetdep", 't');
            seed_package_with_constant_var(
                &store,
                &target_dep,
                &ResolvedPackage::new(),
                "TARGET_DEP_VAR",
                "target",
                Visibility::PUBLIC,
            );
            let root_resolved = if root_reaches_dep {
                tc_reaching(&target_dep)
            } else {
                ResolvedPackage::new()
            };
            let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', root_resolved));

            let (_, _, _, attribution) = manager
                .resolve_env_with_attribution(
                    &[root],
                    self_view,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            let expected = super::CompanionProjection {
                pinned: PinnedPackageRef::try_from(companion.clone_with_digest(sha256('c'))).unwrap(),
                surface,
                dependencies: tc_reaching(&companion_dep).dependencies,
            };
            assert_eq!(
                attribution.companions,
                vec![expected],
                "self_view={self_view}, root_reaches_dep={root_reaches_dep}"
            );
        }
    }

    /// A companion contributing integrations and no env is claimed like any other.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_integrations_only_companion_is_claimed() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (companion, companion_pinned) = seed_companion_with_tc(&manager, "ca-bundle", 'c', &ResolvedPackage::new());
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (_, _, _, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();

        assert_eq!(
            integration_rows(&attribution, &companion_pinned, "vendor.companion"),
            1,
            "positive control: the companion's integration composed"
        );
        let claimed: Vec<&PinnedPackageRef> = attribution.companions.iter().map(|c| &c.pinned).collect();
        assert_eq!(claimed, vec![&companion_pinned]);
    }

    // ── A companion composes as part of its target ───────────────────────────

    /// Install a companion carrying the env entries `env` (a metadata `env` array) over the
    /// closure `resolved`; returns the tag identifier a descriptor names it by.
    fn seed_companion_with_env(
        manager: &PackageManager,
        name: &str,
        hex_char: char,
        resolved: &ResolvedPackage,
        env: serde_json::Value,
    ) -> PackageRef {
        let digest = sha256(hex_char);
        let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("latest");
        let pinned_id = PinnedPackageRef::try_from(tag_id.clone_with_digest(digest.clone())).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &pinned_id,
            resolved,
            &serde_json::json!({ "type": "bundle", "version": 1, "env": env }),
        );
        seed_companion_pin(manager.file_structure(), &tag_id, &digest);
        tag_id
    }

    fn constant_var(key: &str, visibility: &str) -> serde_json::Value {
        serde_json::json!({ "key": key, "type": "constant", "value": key.to_lowercase(), "visibility": visibility })
    }

    /// A root `plantuml` with a private dependency `jre`, both installed.
    fn seed_plantuml_with_private_jre(dir: &TempDir, store: &PackageStore) -> Arc<InstallInfo> {
        let jre = pinned("jre", 'j');
        seed_package_with_constant_var(
            store,
            &jre,
            &ResolvedPackage::new(),
            "JAVA_HOME",
            "jre",
            Visibility::PUBLIC,
        );
        Arc::new(make_install_info(
            dir.path(),
            "plantuml",
            'p',
            ResolvedPackage {
                dependencies: vec![ResolvedDependency {
                    identifier: jre,
                    visibility: Visibility::PRIVATE,
                }],
            },
        ))
    }

    fn count_key(entries: &[metadata_env::entry::Entry], key: &str) -> usize {
        entries.iter().filter(|entry| entry.key == key).count()
    }

    /// A companion's private dependency reaches only a private projection: absent from the
    /// interface surface and from a dependency target, present under a root target with `--self`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companions_private_dependency_reaches_a_private_projection_only() {
        for (rule, self_view, reaches) in [
            ("*plantuml*", false, false),
            ("*jre*", true, false),
            ("*plantuml*", true, true),
        ] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let store = manager.file_structure().packages.clone();
            let secret = pinned("secretdep", 'e');
            seed_package_with_metadata(
                &store,
                &secret,
                &ResolvedPackage::new(),
                &serde_json::json!({
                    "type": "bundle",
                    "version": 1,
                    "entrypoints": { "secret-launch": {} },
                    "env": [constant_var("SECRET_VAR", "public")],
                }),
            );
            let companion = seed_companion_with_env(
                &manager,
                "secret-patch",
                'c',
                &ResolvedPackage {
                    dependencies: vec![ResolvedDependency {
                        identifier: secret.clone(),
                        visibility: Visibility::PRIVATE,
                    }],
                },
                serde_json::json!([constant_var("COMPANION_VAR", "public")]),
            );
            seed_global_descriptor_matching(&manager, &config, rule, &[&companion]).await;
            let root = seed_plantuml_with_private_jre(&dir, &store);

            let (entries, _, _, attribution) = manager
                .resolve_env_with_attribution(
                    &[root],
                    self_view,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            let case = format!("rule={rule} self_view={self_view}");
            assert_eq!(
                count_key(&entries, "COMPANION_VAR"),
                1,
                "{case}: premise; entries {entries:?}"
            );
            assert_eq!(
                count_key(&entries, "SECRET_VAR"),
                usize::from(reaches),
                "{case}: entries {entries:?}"
            );
            let launchers = store
                .package_dir(&secret)
                .launchers(&ocx_store::launcher_generation::LauncherGeneration::host().expect("host launcher blob"));
            assert_eq!(
                entries
                    .iter()
                    .any(|e| e.key == "PATH" && std::path::Path::new(&e.value) == launchers),
                reaches,
                "{case}: entries {entries:?}"
            );
            assert_eq!(
                attribution
                    .entrypoints
                    .iter()
                    .any(|(owner, _)| owner.digest() == secret.digest()),
                reaches,
                "{case}: claims {:?}",
                attribution.entrypoints
            );
        }
    }

    /// A companion matching a root under `--self` and a dependency composes once on the union of
    /// both surfaces, whichever target the composition reaches first.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_matching_a_root_and_a_dependency_composes_once_on_the_union() {
        for graphviz_first in [true, false] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let store = manager.file_structure().packages.clone();
            let plantjre = pinned("plantjre", 'j');
            seed_package_with_constant_var(
                &store,
                &plantjre,
                &ResolvedPackage::new(),
                "PLANTJRE_VAR",
                "plantjre",
                Visibility::PUBLIC,
            );
            let companion = seed_companion_with_env(
                &manager,
                "plant-patch",
                'c',
                &ResolvedPackage::new(),
                serde_json::json!([
                    constant_var("C_PRIVATE", "private"),
                    constant_var("C_PUBLIC", "public"),
                    constant_var("C_INTERFACE", "interface"),
                ]),
            );
            seed_global_descriptor_matching(&manager, &config, "*plant*", &[&companion]).await;
            let graphviz = Arc::new(make_install_info(dir.path(), "graphviz", 'g', tc_reaching(&plantjre)));
            let plantuml = Arc::new(make_install_info(dir.path(), "plantuml", 'p', ResolvedPackage::new()));
            let roots = if graphviz_first {
                vec![graphviz, plantuml]
            } else {
                vec![plantuml, graphviz]
            };

            let entries = manager
                .resolve_env(
                    &roots,
                    true,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            for key in ["C_PRIVATE", "C_PUBLIC", "C_INTERFACE"] {
                assert_eq!(
                    count_key(&entries, key),
                    1,
                    "graphviz_first={graphviz_first}: {key}; entries {entries:?}"
                );
            }
        }
    }

    /// A companion patching a root's own entrypoint: its `private` var reaches the root's private
    /// surface (launchers, `--self`) and never the interface surface a consumer composes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_private_companion_var_reaches_its_root_targets_self_surface_only() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let companion = seed_companion_with_env(
            &manager,
            "plantuml-patch",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([constant_var("JDK_JAVA_OPTIONS", "private")]),
        );
        seed_global_descriptor_matching(&manager, &config, "*plantuml*", &[&companion]).await;
        let root = seed_plantuml_with_private_jre(&dir, &store);

        let self_entries = manager
            .resolve_env(
                std::slice::from_ref(&root),
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert!(
            self_entries.iter().any(|e| e.key == "JAVA_HOME"),
            "premise: the private jre is admitted under --self; entries: {self_entries:?}"
        );
        assert_eq!(
            count_key(&self_entries, "JDK_JAVA_OPTIONS"),
            1,
            "a private companion var must reach its root target's private surface; entries: {self_entries:?}"
        );

        let interface_entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert_eq!(
            count_key(&interface_entries, "JDK_JAVA_OPTIONS"),
            0,
            "a private companion var must never reach the interface surface; entries: {interface_entries:?}"
        );
    }

    /// A dependency target is admitted onto the root's surface through its interface only, so a
    /// companion patching it contributes its interface and never its private vars.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_on_a_dependency_target_contributes_only_its_interface() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let companion = seed_companion_with_env(
            &manager,
            "jre-patch",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([
                constant_var("JRE_PRIVATE", "private"),
                constant_var("JRE_INTERFACE", "interface")
            ]),
        );
        seed_global_descriptor_matching(&manager, &config, "*jre*", &[&companion]).await;
        let root = seed_plantuml_with_private_jre(&dir, &store);

        let entries = manager
            .resolve_env(
                &[root],
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert_eq!(
            count_key(&entries, "JRE_INTERFACE"),
            1,
            "a dependency target's companion contributes its interface; entries: {entries:?}"
        );
        assert_eq!(
            count_key(&entries, "JRE_PRIVATE"),
            0,
            "a dependency target's companion never contributes its private vars; entries: {entries:?}"
        );
    }

    /// One companion matching both a root and its dependency under `--self` projects the union
    /// of both surfaces, once: every var appears exactly one time.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_matching_a_root_and_a_dependency_composes_both_surfaces_once() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        let companion = seed_companion_with_env(
            &manager,
            "catch-all",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([
                constant_var("C_PRIVATE", "private"),
                constant_var("C_INTERFACE", "interface"),
                constant_var("C_PUBLIC", "public"),
            ]),
        );
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = seed_plantuml_with_private_jre(&dir, &store);

        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        for key in ["C_PRIVATE", "C_INTERFACE", "C_PUBLIC"] {
            assert_eq!(
                count_key(&entries, key),
                1,
                "{key}: a root and a dependency match project the union once; entries: {entries:?}"
            );
        }
        assert_eq!(
            entries.len(),
            patch_start + provenance.len(),
            "the overlay stays one trailing region; entries: {entries:?}, patch_start: {patch_start}"
        );
    }

    /// A root emitted on its private side still has its interface side owed: a companion reaching
    /// it through a public edge adds the interface-only var, and neither side is emitted twice.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_reaching_its_root_target_adds_only_the_side_the_root_left_out() {
        for (self_view, expected_private) in [(true, 1), (false, 0)] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let store = manager.file_structure().packages.clone();
            let root_id = pinned("xroot", 'a');
            seed_package_with_metadata(
                &store,
                &root_id,
                &ResolvedPackage::new(),
                &serde_json::json!({
                    "type": "bundle",
                    "version": 1,
                    "env": [constant_var("X_IFACE", "interface"), constant_var("X_PRIV", "private")],
                }),
            );
            let root_dir = store.path(&root_id);
            let root = Arc::new(InstallInfo::new(
                root_id.clone(),
                serde_json::from_str::<ocx_package::metadata::Metadata>(
                    &std::fs::read_to_string(root_dir.join("metadata.json")).unwrap(),
                )
                .unwrap(),
                ResolvedPackage::new(),
                ocx_store::file_structure::PackageDir { dir: root_dir },
            ));
            let companion = seed_companion_with_env(
                &manager,
                "x-patch",
                'c',
                &tc_reaching(&root_id),
                serde_json::json!([constant_var("C_PUBLIC", "public")]),
            );
            seed_global_descriptor_matching(&manager, &config, "*xroot*", &[&companion]).await;

            let entries = manager
                .resolve_env(
                    &[root],
                    self_view,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            let case = format!("self_view={self_view}");
            assert_eq!(
                count_key(&entries, "C_PUBLIC"),
                1,
                "{case}: premise; entries {entries:?}"
            );
            assert_eq!(count_key(&entries, "X_IFACE"), 1, "{case}: entries {entries:?}");
            assert_eq!(
                count_key(&entries, "X_PRIV"),
                expected_private,
                "{case}: entries {entries:?}"
            );
        }
    }

    /// One companion that two rules match composes once, on the union of what they matched:
    /// both rules on the root (its private side only), or one on the root and one on its
    /// dependency (both sides).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_two_rules_match_composes_once_on_the_union() {
        let root_rule = format!("{REGISTRY}/plantuml");
        for (rules, expected_interface) in [
            ([root_rule.as_str(), "*plantuml*"], 0),
            ([root_rule.as_str(), "*jre*"], 1),
        ] {
            let dir = TempDir::new().unwrap();
            let config = test_patch_config();
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let store = manager.file_structure().packages.clone();
            let companion = seed_companion_with_env(
                &manager,
                "plant-patch",
                'c',
                &ResolvedPackage::new(),
                serde_json::json!([
                    constant_var("C_PRIVATE", "private"),
                    constant_var("C_INTERFACE", "interface"),
                    constant_var("C_PUBLIC", "public"),
                ]),
            );
            seed_global_descriptor_rules(
                &manager,
                &config,
                serde_json::json!(
                    rules
                        .iter()
                        .map(|rule| serde_json::json!({ "match": rule, "packages": [companion.to_string()] }))
                        .collect::<Vec<_>>()
                ),
            )
            .await;
            let root = seed_plantuml_with_private_jre(&dir, &store);

            let (entries, _, _, attribution) = manager
                .resolve_env_with_attribution(
                    &[root],
                    true,
                    super::EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .unwrap();

            let case = format!("rules={rules:?}");
            assert_eq!(attribution.companions.len(), 1, "{case}: {:?}", attribution.companions);
            assert_eq!(count_key(&entries, "C_PRIVATE"), 1, "{case}: entries {entries:?}");
            assert_eq!(count_key(&entries, "C_PUBLIC"), 1, "{case}: entries {entries:?}");
            assert_eq!(
                count_key(&entries, "C_INTERFACE"),
                expected_interface,
                "{case}: entries {entries:?}"
            );
        }
    }

    /// A leaf root's own launcher sees its private surface, where an interface-only companion var
    /// does not belong; a `public` var reaches both.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_interface_only_companion_var_is_absent_from_a_root_targets_self_surface() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));

        let companion = seed_companion_with_env(
            &manager,
            "leaf-patch",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([
                constant_var("C_INTERFACE", "interface"),
                constant_var("C_PUBLIC", "public")
            ]),
        );
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "leafpkg", 'r', ResolvedPackage::new()));

        let entries = manager
            .resolve_env(
                &[root],
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap();
        assert_eq!(
            count_key(&entries, "C_PUBLIC"),
            1,
            "positive control: the companion projected; entries: {entries:?}"
        );
        assert_eq!(
            count_key(&entries, "C_INTERFACE"),
            0,
            "an interface-only companion var is not part of its root target's private surface; entries: {entries:?}"
        );
    }

    /// A private companion var is now emitted under `--self`, so its `required` path is asserted
    /// there: a missing one fails a required companion closed, and the interface view, which never
    /// carries the var, still composes.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_required_companion_fails_closed_when_its_private_path_is_missing_under_self() {
        let dir = TempDir::new().unwrap();
        let config = ResolvedPatchConfig {
            required: true,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));

        let companion = seed_companion_with_env(
            &manager,
            "agent-patch",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([{
                "key": "JAVA_AGENT",
                "type": "path",
                "required": true,
                "value": "${installPath}/missing",
                "visibility": "private",
            }]),
        );
        seed_global_descriptor(&manager, &config, &[&companion]).await;
        let root = Arc::new(make_install_info(dir.path(), "leafpkg", 'r', ResolvedPackage::new()));

        let self_result = manager
            .resolve_env(
                std::slice::from_ref(&root),
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        let Err(error) = self_result else {
            panic!(
                "a required companion whose private path is missing must fail closed under --self; got {self_result:?}"
            );
        };
        assert!(
            format!("{error:#}").contains("agent-patch"),
            "the refusal names the companion; got: {error:#}"
        );

        manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("the interface view never carries the private var, so its path is never asserted");
    }

    // ── The --self surface never resolves a discarded payload ─────────────────

    /// Under `--self` the composition carries zero integrations, so a
    /// companion's payload must never be resolved — not resolved and then
    /// discarded.
    ///
    /// Payload resolution asserts that every `${deps.*}` content directory
    /// exists. While the projection collected unconditionally, a payload naming
    /// an uninstalled dependency failed it outright — a hard error for this
    /// `required` tier, and a silent drop of the companion's env entries for an
    /// optional one. This reaches the launcher hot path, which composes with
    /// `self_view = true`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_payload_naming_an_absent_dep_does_not_fail_the_self_surface() {
        let dir = TempDir::new().unwrap();
        // `required` so a failed projection is a hard error rather than a
        // warn-skip: the regression is then a returned `Err`, not a silence.
        let config = ResolvedPatchConfig {
            required: true,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));

        // Declared but never installed: its content directory does not exist,
        // which is exactly what payload resolution asserts.
        let absent_dep = pinned("absentdep", 'a');
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &companion_pinned,
            &ResolvedPackage::new(),
            &serde_json::json!({
                "type": "bundle",
                "version": 1,
                "env": [{ "key": "COMPANION_VAR", "type": "constant", "value": "present", "visibility": "public" }],
                "dependencies": [{ "identifier": absent_dep.to_string(), "visibility": "public" }],
                "integrations": { "vendor.example": { "path": "${deps.absentdep.installPath}" } },
            }),
        );
        seed_companion_pin(manager.file_structure(), &companion_tag_id, &companion_digest);
        seed_global_descriptor(&manager, &config, &[&companion_tag_id]).await;

        let root = Arc::new(make_install_info(dir.path(), "rootpkg", 'r', ResolvedPackage::new()));

        let (entries, _compose_count, _provenance, attribution) = manager
            .resolve_env_with_attribution(
                &[root],
                true,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("the --self surface carries no integrations, so a payload it discards must never be resolved");

        assert!(
            attribution.integrations.is_empty(),
            "--self must carry no integrations from any contributor; got: {:?}",
            attribution.integrations
        );
        assert!(
            entries.iter().any(|e| e.key == "COMPANION_VAR"),
            "the companion's public env var must still compose — the suppressed carrier is the only thing dropped; \
             entries: {entries:?}"
        );
    }

    // ── C7: the projection cache records "missing", never "safe to skip" ──────

    /// Record a descriptor naming `companion_tag_id` with an explicit per-rule
    /// `required` flag at `descriptor_id`'s patch-descriptor path.
    ///
    /// [`seed_global_descriptor`] omits the flag, so the tier's own `required`
    /// decides; a fixture that needs the two to differ per base writes its own.
    async fn seed_descriptor_with_required(
        manager: &PackageManager,
        descriptor_id: &PackageRef,
        companion_tag_id: &PackageRef,
        required: bool,
    ) {
        use super::super::patch_discovery::PatchTagMap;
        use ocx_oci::Algorithm;

        let blob_store = manager.file_structure().blobs.clone();
        let layer_bytes = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()], "required": required }]
        })
        .to_string()
        .into_bytes();
        let layer_digest = Algorithm::Sha256.hash(&layer_bytes);
        let manifest_bytes = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string()
        .into_bytes();
        let manifest_digest = Algorithm::Sha256.hash(&manifest_bytes);
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, &manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, &layer_bytes)
            .await
            .unwrap();
        PatchTagMap::write_has_descriptor(
            &manager.file_structure().patch_descriptor_path(descriptor_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(
                &manager.file_structure().patch_descriptor_path(descriptor_id),
            ),
        )
        .await
        .unwrap();
    }

    /// A companion that is OPTIONAL for the first admitted base and REQUIRED for a
    /// later one must still fail closed on the later base.
    ///
    /// This is the only shape in which the required re-check on a cache HIT can
    /// fire. Whenever the companion is required at its first encounter, the
    /// fail-closed arm on the lookup itself fires and no second base is ever
    /// reached — which is what `fix3_required_companion_missing_fails_closed_even_on_cache_hit`
    /// and `f6_pkg_specific_descriptor_overrides_global_companion_required_flag`
    /// actually exercise, both of them through the cache MISS path. Here the first
    /// base warn-skips the companion and caches it as missing, so the re-check on
    /// the cached value is the only thing left to catch the second base's
    /// requirement: cached "missing" means genuinely not installed, never "an
    /// earlier base already decided this one is safe to skip".
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_missing_for_an_optional_base_still_fails_closed_on_a_later_required_base() {
        use super::super::patch_discovery::{global_descriptor_id, patch_descriptor_id};

        let dir = TempDir::new().unwrap();
        // Tier optional, so each rule's own `required` flag decides.
        let config = ResolvedPatchConfig {
            required: false,
            ..test_patch_config()
        };
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let store = manager.file_structure().packages.clone();

        // Named by both descriptors, never installed locally.
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        // Global rule, optional: the first admitted base warn-skips it.
        seed_descriptor_with_required(&manager, &global_descriptor_id(&config), &companion_tag_id, false).await;

        let alpha = seed_root_arc(&store, "alpha", 'a');
        let beta_id = pinned("beta", 'b');
        let beta = seed_root_arc(&store, "beta", 'b');
        // Package-specific rule for `beta` alone, required: evaluated on a cache hit.
        seed_descriptor_with_required(
            &manager,
            &patch_descriptor_id(&config, beta_id.as_identifier()),
            &companion_tag_id,
            true,
        )
        .await;

        let result = manager
            .resolve_env(
                &[alpha, beta],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await;
        assert!(
            result.is_err(),
            "a companion cached as missing for an optional base must still fail closed for a base that requires it; \
             got Ok({:?})",
            result.ok()
        );
    }
}

// resolve_site_patch_roots derives GC roots from local state only, even under
// ChainMode::Remote, and none with no `[patches]`; breaking this collects an in-use
// companion or makes resolution depend on the network.
#[cfg(test)]
mod phase5a_spec_tests {
    use tempfile::TempDir;

    use crate::PackageManager;
    use ocx_config::patch::ResolvedPatchConfig;
    use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
    use ocx_oci::{Algorithm, Digest, PackageRef, PinnedPackageRef};
    use ocx_package::{metadata::visibility::Visibility, resolved_package::ResolvedPackage};
    use ocx_store::file_structure::{BlobStore, FileStructure};

    use super::{
        super::patch_discovery::{PatchTagMap, global_descriptor_id},
        PatchRootScope, descriptor_source_key,
        phase4_spec_tests::{seed_companion_pin, seed_package_with_constant_var, sha256},
    };

    const REGISTRY: &str = "example.com";
    const PATCH_REGISTRY: &str = "patches.example.com";

    pub(super) fn test_patch_config() -> ResolvedPatchConfig {
        crate::test_support::patch_config(PATCH_REGISTRY, false)
    }

    /// Build an offline `PackageManager` backed by a tempdir FileStructure.
    pub(super) fn make_manager(dir: &TempDir) -> PackageManager {
        crate::test_support::offline_manager(dir.path(), REGISTRY)
    }

    /// Build a `ChainMode::Remote` `PackageManager` (no sources configured).
    ///
    /// In `Remote` mode a tag-addressed `Op::Query` bypasses the local index
    /// and routes to sources (here: none → `Ok(None)`). Success here proves
    /// `resolve_site_patch_roots` uses a guaranteed-local index, not the
    /// manager's mode-sensitive one.
    fn make_remote_manager(dir: &TempDir) -> PackageManager {
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(dir.path().join("index")),
            }),
            Vec::new(),
            ChainMode::Remote,
        );
        PackageManager::new(fs, index, None, REGISTRY)
    }

    /// Seed a candidate symlink for `base_id` (so it appears as an installed base).
    ///
    /// The symlink store layout is:
    ///   `symlinks/{registry_slug}/{repo_path}/candidates/{tag}`
    ///
    /// This matches `SymlinkStore::candidate(&base_id)`. The symlink is
    /// not a real symlink in the test — the symlink path existing (even as an
    /// empty file or dir) is all that `resolve_site_patch_roots` needs to
    /// enumerate it as an installed base.
    ///
    /// Actually, `resolve_site_patch_roots` reads the symlink store by walking
    /// the directory tree under `symlinks/`. A real symlink to a package dir
    /// is the correct representation, but for the purpose of making
    /// `resolve_site_patch_roots` discover the base identifier, we just need
    /// the candidate path to exist. We create the parent dirs and a placeholder
    /// (regular file) for the candidate entry itself.
    pub(super) fn seed_installed_base_symlink(dir: &TempDir, base_id: &PackageRef) {
        let symlink_store = ocx_store::file_structure::SymlinkStore::new(dir.path().join("symlinks"));
        let candidate_path = symlink_store.candidate(base_id);
        std::fs::create_dir_all(candidate_path.parent().unwrap()).unwrap();
        // Write a placeholder that lets the walker see this as an installed candidate.
        // In a real install this would be a symlink → package dir; here a regular file
        // suffices because resolve_site_patch_roots only needs to derive the identifier
        // (registry/repo/tag) from the path, not follow the symlink.
        std::fs::write(&candidate_path, b"").unwrap();
    }

    /// Write a minimal descriptor blob pair (manifest + layer) into the blob store
    /// and record `LookedHasDescriptor` in the global tag-store entry.
    ///
    /// Returns `(manifest_digest, layer_digest)` for the caller to use in assertions.
    pub(super) async fn seed_global_descriptor_with_companion(
        dir: &TempDir,
        patch_config: &ResolvedPatchConfig,
        companion_tag_id: &PackageRef,
    ) -> (Digest, Digest) {
        let blob_store = BlobStore::new(dir.path().join("blobs"));
        let tag_store = FileStructure::with_root(dir.path().to_path_buf());

        let descriptor_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_tag_id.to_string()] }]
        })
        .to_string();
        let layer_bytes = descriptor_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{
                "mediaType": "application/octet-stream",
                "digest": layer_digest.to_string(),
                "size": layer_bytes.len()
            }]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
            .await
            .unwrap();

        let global_id = global_descriptor_id(patch_config);
        let global_tags_path = tag_store.patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(
            &global_tags_path,
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
        )
        .await
        .unwrap();

        (manifest_digest, layer_digest)
    }

    // ── Spec test 1 — seeded base + global descriptor + installed companion ──

    /// `resolve_site_patch_roots` with an installed base, a global descriptor
    /// (rule `*` → companion), and an installed companion returns:
    ///   - the companion `PinnedPackageRef` in `.companions`
    ///   - the descriptor manifest digest + layer digest in `.descriptors`
    ///
    /// This is the primary contract test for the GC root derivation.
    ///
    /// Traceability: Phase 5A spec test 1.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_with_installed_base_and_companion_returns_roots() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));

        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        // Seed an installed base: place a candidate symlink under the symlink store.
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        // Seed the companion package in the package store.
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        // Keeps the advisory tag: `resolve_site_patch_roots` now carries it on the
        // resolved pin so a freeze can key per tag. Store path is unaffected.
        let companion_pinned =
            PinnedPackageRef::try_from(companion_tag_id.clone_with_digest(companion_digest.clone())).unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "CA_BUNDLE",
            "/etc/ssl/certs/bundle.crt",
            Visibility::INTERFACE,
        );

        // Write companion root-document tag entry in the wire grammar `LocalIndex` understands.
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // Seed the global descriptor referencing the companion.
        let (manifest_digest, layer_digest) =
            seed_global_descriptor_with_companion(&dir, &patch_config, &companion_tag_id).await;

        // Call the stub — must fail with unimplemented!() until Phase 5A is complete.
        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");

        // Contract: companion pinned identifier is in .companions.
        assert!(
            roots.companions.contains(&companion_pinned),
            "spec test 1: companion pinned identifier must be in .companions; got: {:?}",
            roots.companions
        );

        // Contract: descriptor manifest digest is in .descriptors (registry-qualified).
        assert!(
            roots
                .descriptors
                .iter()
                .any(|(reg, dig)| reg == PATCH_REGISTRY && dig == &manifest_digest),
            "spec test 1: descriptor manifest digest must be in .descriptors; got: {:?}",
            roots.descriptors
        );

        // Contract: descriptor layer digest is in .descriptors (registry-qualified).
        assert!(
            roots
                .descriptors
                .iter()
                .any(|(reg, dig)| reg == PATCH_REGISTRY && dig == &layer_digest),
            "spec test 1: descriptor layer digest must be in .descriptors; got: {:?}",
            roots.descriptors
        );
    }

    /// GC roots seeded under [`PatchRootScope::RecordedAndSnapshot`] retain the
    /// companion an active freeze pins, not just the one the live record names.
    ///
    /// The two diverge as soon as an `ocx patch sync` advances the record past
    /// the `patches.snapshot.json` an invocation adopted, because compose
    /// resolves snapshot-first while GC used to seed record-only. The result
    /// was `ocx clean` under `OCX_PATCH_SNAPSHOT` collecting the very companion
    /// the next compose reads (optional: silently absent; required: 81).
    /// `ocx patch freeze` keeps record-only scope — asserted here too, since a
    /// freeze that read through its own snapshot could never record live state.
    #[tokio::test(flavor = "multi_thread")]
    async fn site_patch_roots_retain_the_snapshot_pinned_companion_for_garbage_collection() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        // The record advanced to v2 (a sync); the snapshot still pins v1.
        let frozen_digest = sha256('c');
        let synced_digest = sha256('d');
        // A resolved companion root keeps its advisory tag (the freeze keys on
        // it); the package store still locates it by registry + digest alone.
        let pinned_at = |digest: &Digest| {
            PinnedPackageRef::try_from(
                PackageRef::new_registry("ca-bundle", PATCH_REGISTRY)
                    .clone_with_tag("latest")
                    .clone_with_digest(digest.clone()),
            )
            .unwrap()
        };

        let file_structure = FileStructure::with_root(dir.path().to_path_buf());
        seed_companion_pin(&file_structure, &companion_tag_id, &synced_digest);
        seed_global_descriptor_with_companion(&dir, &patch_config, &companion_tag_id).await;

        // A second frozen companion no live descriptor names any more — the
        // rule was dropped by the same sync that advanced the record. The
        // frozen build still composes it, so GC still has to retain it.
        let dropped_digest = sha256('e');
        let dropped_companion = PackageRef::new_registry("legacy-ca", PATCH_REGISTRY).clone_with_tag("latest");
        let dropped_pinned =
            PinnedPackageRef::try_from(dropped_companion.clone_with_digest(dropped_digest.clone())).unwrap();

        let snapshot = crate::patch::PatchSnapshot {
            version: crate::patch::snapshot::SnapshotVersion::CURRENT,
            companions: [
                (
                    crate::patch::snapshot::companion_key(&companion_tag_id),
                    frozen_digest.clone(),
                ),
                (
                    crate::patch::snapshot::companion_key(&dropped_companion),
                    dropped_digest.clone(),
                ),
            ]
            .into_iter()
            .collect(),
            descriptors: std::collections::BTreeMap::new(),
        };
        let manager = make_manager(&dir)
            .with_patches(Some(patch_config.clone()))
            .with_patch_snapshot(Some(snapshot));

        let gc_roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::RecordedAndSnapshot, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");
        assert!(
            gc_roots.companions.contains(&pinned_at(&frozen_digest)),
            "GC roots must retain the snapshot-pinned companion a frozen compose still reads; got: {:?}",
            gc_roots.companions
        );
        assert!(
            gc_roots.companions.contains(&pinned_at(&synced_digest)),
            "GC roots must retain the recorded companion as well; got: {:?}",
            gc_roots.companions
        );
        assert!(
            gc_roots.companions.contains(&dropped_pinned),
            "GC roots must retain a frozen companion no live descriptor names any more; got: {:?}",
            gc_roots.companions
        );

        let freeze_roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");
        assert_eq!(
            freeze_roots.companions,
            vec![pinned_at(&synced_digest)],
            "a freeze must snapshot live state only, never re-freeze its own snapshot"
        );
    }

    /// The descriptor half of the snapshot-blind GC hole: an active freeze
    /// loads each descriptor by its SNAPSHOT manifest digest from the CAS, so
    /// those blobs are GC roots too once a sync has advanced the record.
    #[tokio::test(flavor = "multi_thread")]
    async fn site_patch_roots_retain_the_snapshot_pinned_descriptor_blobs() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let (recorded_manifest, _) =
            seed_global_descriptor_with_companion(&dir, &patch_config, &companion_tag_id).await;

        // A second, older descriptor generation — still in the CAS, still what
        // the snapshot pins, no longer what the record points at.
        let blob_store = BlobStore::new(dir.path().join("blobs"));
        let frozen_layer_bytes = serde_json::json!({ "version": 1, "rules": [] }).to_string();
        let frozen_layer_digest = Algorithm::Sha256.hash(frozen_layer_bytes.as_bytes());
        let frozen_manifest_bytes = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{ "digest": frozen_layer_digest.to_string() }],
        })
        .to_string();
        let frozen_manifest_digest = Algorithm::Sha256.hash(frozen_manifest_bytes.as_bytes());
        blob_store
            .write_blob(
                PATCH_REGISTRY,
                &frozen_manifest_digest,
                frozen_manifest_bytes.as_bytes(),
            )
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &frozen_layer_digest, frozen_layer_bytes.as_bytes())
            .await
            .unwrap();
        assert_ne!(
            recorded_manifest, frozen_manifest_digest,
            "the two descriptor generations must differ for this test to discriminate"
        );

        let global_key = descriptor_source_key(&global_descriptor_id(&patch_config));
        let snapshot = crate::patch::PatchSnapshot {
            version: crate::patch::snapshot::SnapshotVersion::CURRENT,
            companions: std::collections::BTreeMap::new(),
            descriptors: [(global_key, frozen_manifest_digest.clone())].into_iter().collect(),
        };
        let manager = make_manager(&dir)
            .with_patches(Some(patch_config.clone()))
            .with_patch_snapshot(Some(snapshot));

        let gc_roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::RecordedAndSnapshot, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");
        for digest in [&frozen_manifest_digest, &frozen_layer_digest] {
            assert!(
                gc_roots
                    .descriptors
                    .iter()
                    .any(|(registry, rooted)| registry == PATCH_REGISTRY && rooted == digest),
                "GC roots must retain the snapshot-pinned descriptor blob {digest}; got: {:?}",
                gc_roots.descriptors
            );
        }

        let freeze_roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");
        assert!(
            !freeze_roots
                .descriptors
                .iter()
                .any(|(_, rooted)| rooted == &frozen_manifest_digest),
            "a freeze must see live state only; got: {:?}",
            freeze_roots.descriptors
        );
    }

    // ── Spec test 2 — ChainMode::Remote proves network-free ─────────────────────

    /// `resolve_site_patch_roots` under `ChainMode::Remote` (no configured sources)
    /// still returns the companion, proving the lookup is guaranteed-local.
    ///
    /// A Remote-mode index with no sources returns `Ok(None)` for tag-addressed
    /// queries. If `resolve_site_patch_roots` used `self.index()` it would miss
    /// the locally-installed companion and return an empty `.companions`. Success
    /// here (companion present) proves the local-index-bypass pattern mirrors
    /// `find_companion_local`.
    ///
    /// Traceability: Phase 5A spec test 2 (network-free under ChainMode::Remote).
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_is_network_free_under_remote_chain_mode() {
        // Same serialisation guard as the companion spec test above.

        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        // Remote-mode manager — tag-addressed Op::Query returns Ok(None) via self.index().
        let manager = make_remote_manager(&dir).with_patches(Some(patch_config.clone()));

        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        // Seed installed base.
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        // Seed companion.
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        // Keeps the advisory tag: `resolve_site_patch_roots` now carries it on the
        // resolved pin so a freeze can key per tag. Store path is unaffected.
        let companion_pinned =
            PinnedPackageRef::try_from(companion_tag_id.clone_with_digest(companion_digest.clone())).unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "CA_BUNDLE",
            "/etc/ssl/certs/bundle.crt",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // Seed global descriptor.
        seed_global_descriptor_with_companion(&dir, &patch_config, &companion_tag_id).await;

        // Call the stub — must fail with unimplemented!() until Phase 5A is complete.
        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed even under ChainMode::Remote");

        // Contract: companion found via local-only index, even in Remote mode.
        assert!(
            roots.companions.contains(&companion_pinned),
            "spec test 2: Remote-mode manager must return companion from local state; got: {:?}",
            roots.companions
        );
    }

    // ── Spec test 3 — patches=None → empty SitePatchRoots ───────────────────────

    /// `resolve_site_patch_roots` returns an empty `SitePatchRoots` when
    /// `self.patches()` is `None` (no `[patches]` section configured).
    ///
    /// This is the no-config no-op guarantee — same short-circuit logic as
    /// `build_site_patch_set`.
    ///
    /// Traceability: Phase 5A spec test 3.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_with_no_patches_config_returns_empty() {
        let dir = TempDir::new().unwrap();
        // Manager with patches=None.
        let manager = make_manager(&dir); // no .with_patches(...)

        // Seed an installed base so we can prove the early-return fires, not a
        // "nothing to enumerate" path.
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots with patches=None must return Ok(empty)");

        assert!(
            roots.companions.is_empty(),
            "spec test 3: patches=None → .companions must be empty; got: {:?}",
            roots.companions
        );
        assert!(
            roots.descriptors.is_empty(),
            "spec test 3: patches=None → .descriptors must be empty; got: {:?}",
            roots.descriptors
        );
    }

    // ── Spec test 6 — scoped descriptor rule matches reconstructed base id ───────
    //
    // Regression test for the `collect_candidates_from_dir` bug (finding #4):
    // when the "candidates" directory name was incorrectly pushed into
    // `repo_components`, the reconstructed base identifier became
    // `"cmake/candidates:3.28"` instead of `"cmake:3.28"`, causing scoped
    // descriptor rules (e.g. `"match": "example.com/cmake:*"`) to never match.
    //
    // A catch-all rule (`"match": "*"`) masks the bug because glob `*` matches
    // any string including the corrupted form.  This test uses a scoped rule
    // to expose it.

    /// A descriptor with a scoped `match` rule (`"example.com/cmake:*"`) must
    /// match the correctly-reconstructed base identifier (`"cmake:3.28"` in
    /// registry `"example.com"`) and return the companion in `.companions`.
    ///
    /// If the `collect_candidates_from_dir` bug is present, the base identifier
    /// becomes `"cmake/candidates:3.28"` which does NOT match the scoped rule,
    /// and `.companions` is empty — causing the test to fail.
    ///
    /// Traceability: Phase 5A spec test 6 (scoped-rule regression).
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_scoped_rule_matches_reconstructed_base_id() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));

        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        // Seed an installed base.  The candidate path is:
        //   symlinks/{registry_slug}/cmake/candidates/3.28
        // The correctly-reconstructed base identifier must be `cmake:3.28`
        // in registry `example.com` — not `cmake/candidates:3.28`.
        let base_id = PackageRef::new_registry("cmake", REGISTRY).clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        // Seed a companion package.
        let companion_digest = sha256('6');
        let companion_tag_id = PackageRef::new_registry("ca-certs", PATCH_REGISTRY).clone_with_tag("v1");
        // Keeps the advisory tag: `resolve_site_patch_roots` now carries it on the
        // resolved pin so a freeze can key per tag. Store path is unaffected.
        let companion_pinned =
            PinnedPackageRef::try_from(companion_tag_id.clone_with_digest(companion_digest.clone())).unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ocx_package::resolved_package::ResolvedPackage::new(),
            "CA_CERTS",
            "/etc/ssl/certs",
            ocx_package::metadata::visibility::Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // Seed a descriptor with a scoped rule matching `example.com/cmake:*`.
        // This rule must ONLY fire when the base identifier is correctly
        // reconstructed as `cmake` in registry `example.com`.
        {
            let blob_store = ocx_store::file_structure::BlobStore::new(dir.path().join("blobs"));
            let tag_store_inner = ocx_store::file_structure::FileStructure::with_root(dir.path().to_path_buf());

            let descriptor_json = serde_json::json!({
                "version": 1,
                "rules": [{
                    "match": &format!("{REGISTRY}/cmake:*"),
                    "packages": [companion_tag_id.to_string()]
                }]
            })
            .to_string();
            let layer_bytes = descriptor_json.as_bytes();
            let layer_digest = ocx_oci::Algorithm::Sha256.hash(layer_bytes);
            let manifest_json = serde_json::json!({
                "schemaVersion": 2,
                "layers": [{
                    "mediaType": "application/octet-stream",
                    "digest": layer_digest.to_string(),
                    "size": layer_bytes.len()
                }]
            })
            .to_string();
            let manifest_bytes = manifest_json.as_bytes();
            let manifest_digest = ocx_oci::Algorithm::Sha256.hash(manifest_bytes);

            blob_store
                .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
                .await
                .unwrap();
            blob_store
                .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
                .await
                .unwrap();

            let global_id = super::super::patch_discovery::global_descriptor_id(&patch_config);
            let global_tags_path = tag_store_inner.patch_descriptor_path(&global_id);
            super::super::patch_discovery::PatchTagMap::write_has_descriptor(
                &global_tags_path,
                &manifest_digest.to_string(),
                &crate::tasks::patch_discovery::stamp_beside(&global_tags_path),
            )
            .await
            .unwrap();
        }

        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");

        // Contract: scoped rule matches correctly-reconstructed base identifier.
        // Failure here means the base identifier was corrupted (e.g.
        // `cmake/candidates:3.28` instead of `cmake:3.28`) so the scoped
        // rule did not fire.
        assert!(
            roots.companions.contains(&companion_pinned),
            "spec test 6 (scoped-rule regression): companion must match scoped rule \
             '{REGISTRY}/cmake:*'; base id was likely corrupted by candidates-dir bug; \
             got: {:?}",
            roots.companions
        );
    }

    // ── Spec test 7 — real registry recovered for port-containing base ───────────

    /// Review-finding regression: the registry of an enumerated base must be the
    /// REAL hostname, not the lossy symlink slug, so a scoped descriptor rule that
    /// pins a port-containing registry matches.
    ///
    /// The symlink store names `localhost:5000` as `localhost_5000` (`to_relaxed_slug`
    /// maps `:` to `_`). Without recovering the real hostname from the base's tag
    /// file, `base_id.to_string()` is `localhost_5000/cmake:3.28`, which does NOT
    /// match a rule `localhost:5000/cmake:*`, so the companion is dropped from the
    /// GC roots (over-collection of an in-use companion). With recovery it matches.
    ///
    /// A catch-all `*` rule and standard dotted registries mask this — only a
    /// scoped rule against a port-containing registry exposes it.
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_recovers_real_registry_for_port_containing_base() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));

        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        // Installed base whose registry carries a PORT → symlink slug `localhost_5000`.
        let base_id = PackageRef::new_registry("cmake", "localhost:5000").clone_with_tag("3.28");
        seed_installed_base_symlink(&dir, &base_id);

        // Seed the base's root document recording the canonical `oci://` `repository`
        // so `recover_base_with_real_registry` can restore the real hostname from
        // the slug directory. The snapshot path slugifies the registry, landing at
        // `.../localhost_5000/p/cmake.json`.
        {
            let base_digest = sha256('b');
            let root_path = ocx_index::IndexStore::machine_local(&tag_store)
                .root_document_path(base_id.registry(), base_id.repository());
            std::fs::create_dir_all(root_path.parent().unwrap()).unwrap();
            let json = format!(
                r#"{{"repository":"oci://localhost:5000/cmake","tags":{{"3.28":{{"content":"{base_digest}","observed":"2026-07-18T00:00:00Z"}}}}}}"#
            );
            std::fs::write(&root_path, json).unwrap();
        }

        // Companion installed locally.
        let companion_digest = sha256('c');
        let companion_tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        // Keeps the advisory tag: `resolve_site_patch_roots` now carries it on the
        // resolved pin so a freeze can key per tag. Store path is unaffected.
        let companion_pinned =
            PinnedPackageRef::try_from(companion_tag_id.clone_with_digest(companion_digest.clone())).unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ocx_package::resolved_package::ResolvedPackage::new(),
            "CA_BUNDLE",
            "/etc/ssl/certs/bundle.crt",
            ocx_package::metadata::visibility::Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_tag_id, &companion_digest);

        // Global descriptor with a SCOPED port-registry rule (not catch-all).
        {
            let blob_store = ocx_store::file_structure::BlobStore::new(dir.path().join("blobs"));
            let descriptor_json = serde_json::json!({
                "version": 1,
                "rules": [{
                    "match": "localhost:5000/cmake:*",
                    "packages": [companion_tag_id.to_string()]
                }]
            })
            .to_string();
            let layer_bytes = descriptor_json.as_bytes();
            let layer_digest = ocx_oci::Algorithm::Sha256.hash(layer_bytes);
            let manifest_json = serde_json::json!({
                "schemaVersion": 2,
                "layers": [{
                    "mediaType": "application/octet-stream",
                    "digest": layer_digest.to_string(),
                    "size": layer_bytes.len()
                }]
            })
            .to_string();
            let manifest_bytes = manifest_json.as_bytes();
            let manifest_digest = ocx_oci::Algorithm::Sha256.hash(manifest_bytes);
            blob_store
                .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes)
                .await
                .unwrap();
            blob_store
                .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes)
                .await
                .unwrap();
            let global_id = super::super::patch_discovery::global_descriptor_id(&patch_config);
            super::super::patch_discovery::PatchTagMap::write_has_descriptor(
                &tag_store.patch_descriptor_path(&global_id),
                &manifest_digest.to_string(),
                &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
            )
            .await
            .unwrap();
        }

        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");

        assert!(
            roots.companions.contains(&companion_pinned),
            "scoped rule 'localhost:5000/cmake:*' must match the port-registry base after \
             real-registry recovery from the tag file; got: {:?}",
            roots.companions
        );
    }

    // ── Slug recovery keeps package identity ─────────────────────────────────────

    /// Seeds the root document for `(source, repository)` with the given
    /// `repository` pointer and returns the recovered base for `slug_base_id`.
    async fn recover_with_root_pointer(slug_base_id: &PackageRef, pointer: &str) -> PackageRef {
        let dir = TempDir::new().unwrap();
        let snapshot = IndexStore::machine_local(&FileStructure::with_root(dir.path().to_path_buf()));
        let root_path = snapshot.root_document_path(slug_base_id.registry(), slug_base_id.repository());
        std::fs::create_dir_all(root_path.parent().unwrap()).unwrap();
        std::fs::write(&root_path, format!(r#"{{"repository":"{pointer}","tags":{{}}}}"#)).unwrap();
        super::recover_base_with_real_registry(&snapshot, slug_base_id).await
    }

    /// An index-routed name's root document points at its PHYSICAL location on
    /// another registry. That host is not the un-slugged form of the directory
    /// name, so the logical base must survive unchanged — `ghcr.io/cmake` is
    /// neither the package name nor the physical location.
    #[tokio::test]
    async fn recover_base_keeps_index_routed_name_off_its_physical_host() {
        let slug_base_id = PackageRef::new_registry("cmake", "ocx.sh").clone_with_tag("3.28");
        let recovered = recover_with_root_pointer(&slug_base_id, "oci://ghcr.io/ocx-contrib/cmake").await;
        assert_eq!(recovered.to_string(), "ocx.sh/cmake:3.28");
    }

    /// The original intent: a slugged directory name (`localhost_5000`) is
    /// restored to the real hostname it was slugged from.
    #[tokio::test]
    async fn recover_base_unslugs_port_registry() {
        let slug_base_id = PackageRef::new_registry("cmake", "localhost_5000").clone_with_tag("3.28");
        let recovered = recover_with_root_pointer(&slug_base_id, "oci://localhost:5000/cmake").await;
        assert_eq!(recovered.to_string(), "localhost:5000/cmake:3.28");
    }

    /// Compose matches patch rules against a base's whole dependency closure, so a
    /// companion whose rule names only a dependency must be a GC root too, or
    /// `ocx clean` collects a companion the next compose still reads (ocx#666).
    #[tokio::test(flavor = "multi_thread")]
    async fn resolve_site_patch_roots_roots_a_companion_matched_only_through_a_dependency() {
        use ocx_package::resolved_package::ResolvedDependency;

        use super::phase4_spec_tests::{seed_global_descriptor_rules, seed_package_in_store};

        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let file_structure = manager.file_structure().clone();

        let dependency = PinnedPackageRef::try_from(
            PackageRef::new_registry("openssl", REGISTRY)
                .clone_with_tag("3")
                .clone_with_digest(sha256('d')),
        )
        .unwrap();
        seed_package_in_store(&store, &dependency, &ResolvedPackage::new());
        let base =
            PinnedPackageRef::try_from(PackageRef::new_registry("curl", REGISTRY).clone_with_digest(sha256('b')))
                .unwrap();
        let base_resolved = ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: dependency.clone(),
                visibility: Visibility::PUBLIC,
            }],
        };
        seed_package_in_store(&store, &base, &base_resolved);

        let mut companions = Vec::new();
        for (name, hex) in [("dependency-ca", 'e'), ("unmatched-ca", 'f')] {
            let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("1");
            let pinned = PinnedPackageRef::try_from(tag_id.clone_with_digest(sha256(hex))).unwrap();
            seed_package_with_constant_var(
                &store,
                &pinned,
                &ResolvedPackage::new(),
                "CA_BUNDLE",
                "/ca.pem",
                Visibility::INTERFACE,
            );
            seed_companion_pin(&file_structure, &tag_id, &sha256(hex));
            companions.push((tag_id, pinned));
        }
        let [
            (dependency_ca, dependency_ca_pinned),
            (unmatched_ca, unmatched_ca_pinned),
        ] = <[_; 2]>::try_from(companions).unwrap();
        seed_global_descriptor_rules(
            &manager,
            &patch_config,
            serde_json::json!([
                { "match": format!("{REGISTRY}/openssl:*"), "packages": [dependency_ca.to_string()] },
                { "match": format!("{REGISTRY}/unrelated:*"), "packages": [unmatched_ca.to_string()] },
            ]),
        )
        .await;

        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), PatchRootScope::Recorded, &[base.into()])
            .await
            .expect("resolve_site_patch_roots must succeed");

        assert!(
            roots.companions.contains(&dependency_ca_pinned),
            "a companion matched through the base's dependency must be rooted; got: {:?}",
            roots.companions
        );
        assert!(
            !roots.companions.contains(&unmatched_ca_pinned),
            "a rule matching no package in the closure must root nothing; got: {:?}",
            roots.companions
        );
    }
}

// Phase 5B snapshot-preference invariants: once a patch snapshot is set, compose
// must prefer its recorded companion digest over a live tag lookup, and
// with_patch_snapshot plus offline_view must carry that snapshot through
// unchanged. Breaking either lets compose silently re-resolve a companion against
// the live registry instead of the pinned snapshot.

#[cfg(test)]
mod phase5b_spec_tests {
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    use crate::patch::snapshot::{PatchSnapshot, SnapshotVersion};
    use ocx_index::{IndexStore, LocalConfig, LocalIndex};
    use ocx_oci::{PackageRef, PinnedPackageRef};
    use ocx_package::{metadata::visibility::Visibility, resolved_package::ResolvedPackage};

    use super::{
        phase4_spec_tests::{seed_companion_pin, seed_package_with_constant_var, seed_root_arc, sha256},
        phase5a_spec_tests::{make_manager, seed_global_descriptor_with_companion, test_patch_config},
    };

    const PATCH_REGISTRY: &str = "patches.example.com";

    // ── Test 4 — snapshot digest wins over live tag lookup ────────────────────

    /// When a `PatchSnapshot` is active and contains a pin for a companion,
    /// `build_site_patch_set` / `resolve_env` must resolve the companion via
    /// the SNAPSHOT digest, not the live tag lookup.
    ///
    /// Setup:
    ///   - companion installed at digest A (live tag `latest` → A).
    ///   - `PatchSnapshot` pins the same companion to digest B (different).
    ///   - package dir at digest A carries `SNAP_VAR=live_value` (INTERFACE).
    ///   - package dir at digest B carries `SNAP_VAR=snapshot_value` (INTERFACE).
    ///
    /// Expected: `resolve_env` returns `SNAP_VAR=snapshot_value` (snapshot B wins).
    /// Without snapshot: `resolve_env` would return `SNAP_VAR=live_value` (live A).
    ///
    /// Traceability: Phase 5B spec test 4 — compose snapshot preference.
    ///
    /// NOTE: This test FAILS until Phase 5B implements snapshot preference in
    /// `build_site_patch_set`.
    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_digest_wins_over_live_tag_lookup_in_compose() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();

        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        // Digest A = live tag target.  Digest B = snapshot pin.
        let live_digest = sha256('a');
        let snap_digest = sha256('b');

        let companion_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        // Live companion: tag → A, package at A carries live_value.
        let live_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(live_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &live_pinned,
            &ResolvedPackage::new(),
            "SNAP_VAR",
            "live_value",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_id, &live_digest);

        // Snapshot companion: package at digest B carries snapshot_value.
        let snap_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(snap_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &snap_pinned,
            &ResolvedPackage::new(),
            "SNAP_VAR",
            "snapshot_value",
            Visibility::INTERFACE,
        );

        // Seed the global descriptor pointing to the companion tag, capturing its
        // manifest digest so the snapshot can freeze descriptor SELECTION too
        // (whole-tier freeze — C8 pins companion AND descriptor digests).
        let (global_manifest_digest, _layer_digest) =
            seed_global_descriptor_with_companion(&dir, &patch_config, &companion_id).await;

        // Build a snapshot that pins the companion to digest B AND the global
        // descriptor to its frozen manifest digest (so the frozen descriptor is
        // the one that names the companion under the snapshot).
        let mut companions_map = BTreeMap::new();
        companions_map.insert(
            crate::patch::snapshot::companion_key(&companion_id),
            snap_digest.clone(),
        );
        let global_id = super::super::patch_discovery::global_descriptor_id(&patch_config);
        let mut descriptors_map = BTreeMap::new();
        descriptors_map.insert(super::descriptor_source_key(&global_id), global_manifest_digest);
        let snapshot = PatchSnapshot {
            version: SnapshotVersion::CURRENT,
            companions: companions_map,
            descriptors: descriptors_map,
        };

        // Build a fresh manager (same tempdir) with the snapshot injected.
        let manager_with_snapshot = make_manager(&dir)
            .with_patches(Some(patch_config.clone()))
            .with_patch_snapshot(Some(snapshot));

        let root = seed_root_arc(&manager_with_snapshot.file_structure().packages.clone(), "root", 'r');

        // This FAILS until Phase 5B implements snapshot preference in build_site_patch_set.
        let entries = manager_with_snapshot
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env with snapshot must succeed");

        let snap_var = entries.iter().find(|e| e.key == "SNAP_VAR");
        assert!(
            snap_var.is_some(),
            "test 4: SNAP_VAR must be present in resolved env; entries: {entries:?}"
        );
        assert_eq!(
            snap_var.unwrap().value,
            "snapshot_value",
            "test 4: snapshot digest B must win over live tag A; got '{}'",
            snap_var.unwrap().value
        );
    }

    /// Without a snapshot, `resolve_env` uses the live tag (digest A) and returns
    /// `SNAP_VAR=live_value`.
    ///
    /// Baseline confirming test 4 is genuinely observing the right variable.
    ///
    /// Traceability: Phase 5B spec test 4 baseline — no snapshot floats to live.
    #[tokio::test(flavor = "multi_thread")]
    async fn without_snapshot_live_tag_is_used() {
        // Same serialisation guard as the snapshot preference test above.

        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();

        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let tag_store = manager.file_structure().clone();

        let live_digest = sha256('a');
        let companion_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");

        let live_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(live_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &live_pinned,
            &ResolvedPackage::new(),
            "SNAP_VAR",
            "live_value",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &companion_id, &live_digest);

        seed_global_descriptor_with_companion(&dir, &patch_config, &companion_id).await;

        // No snapshot — live tag must win.
        let root = seed_root_arc(&store, "root", 'r');
        let entries = manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env without snapshot must succeed");

        let snap_var = entries.iter().find(|e| e.key == "SNAP_VAR");
        assert!(
            snap_var.is_some(),
            "test 4 baseline: SNAP_VAR must be present without snapshot; entries: {entries:?}"
        );
        assert_eq!(
            snap_var.unwrap().value,
            "live_value",
            "test 4 baseline: without snapshot the live tag must be used; got '{}'",
            snap_var.unwrap().value
        );
    }

    /// A freeze must not collapse a companion repository that the overlay
    /// composes at TWO tags.
    ///
    /// Two tags of one repository are two companions — pinned separately in the
    /// record, composed separately by the overlay
    /// (`same_companion_repo_at_two_tags_projects_both_versions`). A snapshot
    /// keyed by repository alone loses one of them at freeze time, and the
    /// frozen build then composes the surviving version twice, silently: the
    /// exact state a freeze exists to prevent.
    ///
    /// The whole round trip is exercised — live roots → `PatchSnapshot::from_roots`
    /// → compose under that snapshot — because the corruption happens at the
    /// freeze, not at the read.
    #[tokio::test(flavor = "multi_thread")]
    async fn freeze_round_trip_keeps_both_tags_of_one_companion_repository() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id};
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();
        let blob_store = manager.file_structure().blobs.clone();
        let tag_store = manager.file_structure().clone();

        // ── One companion repository, two tags, two installs, two values ──────
        let digest_v1 = sha256('c');
        let digest_v2 = sha256('d');
        let companion_v1 = PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_tag("1.0.0");
        let companion_v2 = PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_tag("2.0.0");
        for (digest, value) in [(&digest_v1, "one"), (&digest_v2, "two")] {
            let pinned = PinnedPackageRef::try_from(
                PackageRef::new_registry("dedup_companion", PATCH_REGISTRY).clone_with_digest(digest.clone()),
            )
            .unwrap();
            seed_package_with_constant_var(
                &store,
                &pinned,
                &ResolvedPackage::new(),
                "COMPANION_VER",
                value,
                Visibility::INTERFACE,
            );
        }

        // The pin record holds BOTH tags; `seed_companion_pin` writes a
        // single-tag record and the second call would overwrite the first,
        // since the record path is keyed by repository only.
        let pin_path = tag_store.patch_companion_path(&companion_v1);
        std::fs::create_dir_all(pin_path.parent().unwrap()).unwrap();
        std::fs::write(
            &pin_path,
            serde_json::to_vec(&serde_json::json!({
                "1.0.0": digest_v1.to_string(),
                "2.0.0": digest_v2.to_string(),
            }))
            .unwrap(),
        )
        .unwrap();

        // ── Global descriptor: catch-all rule → both companion tags, in order ─
        let layer_bytes = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [companion_v1.to_string(), companion_v2.to_string()] }]
        })
        .to_string();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes.as_bytes());
        let manifest_bytes = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{
                "mediaType": "application/octet-stream",
                "digest": layer_digest.to_string(),
                "size": layer_bytes.len()
            }]
        })
        .to_string();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes.as_bytes());
        blob_store
            .write_blob(PATCH_REGISTRY, &manifest_digest, manifest_bytes.as_bytes())
            .await
            .unwrap();
        blob_store
            .write_blob(PATCH_REGISTRY, &layer_digest, layer_bytes.as_bytes())
            .await
            .unwrap();
        let global_id = global_descriptor_id(&patch_config);
        PatchTagMap::write_has_descriptor(
            &tag_store.patch_descriptor_path(&global_id),
            &manifest_digest.to_string(),
            &crate::tasks::patch_discovery::stamp_beside(&tag_store.patch_descriptor_path(&global_id)),
        )
        .await
        .unwrap();

        // An installed base is what makes the catch-all rule contribute
        // companions to the freeze's root set.
        let base_id = PackageRef::new_registry("alpha", "example.com").clone_with_tag("1.0.0");
        super::phase5a_spec_tests::seed_installed_base_symlink(&dir, &base_id);

        // ── Freeze: live roots → snapshot ─────────────────────────────────────
        let roots = manager
            .resolve_site_patch_roots(&ocx_oci::Platform::any(), super::PatchRootScope::Recorded, &[])
            .await
            .expect("resolve_site_patch_roots must succeed");
        assert_eq!(
            roots.companions.len(),
            2,
            "premise: the live root set must already carry both tags, or the freeze \
             assertion below cannot discriminate; got: {:?}",
            roots.companions
        );

        let snapshot = PatchSnapshot::from_roots(&roots);
        assert_eq!(
            snapshot.companions.len(),
            2,
            "a freeze must record both tags of one companion repository; got: {:?}",
            snapshot.companions
        );

        // ── Compose under that snapshot ───────────────────────────────────────
        let frozen_manager = make_manager(&dir)
            .with_patches(Some(patch_config.clone()))
            .with_patch_snapshot(Some(snapshot));
        let root = seed_root_arc(&frozen_manager.file_structure().packages.clone(), "alpha", 'a');
        let entries = frozen_manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("frozen resolve_env must succeed");

        let composed: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.key == "COMPANION_VER")
            .map(|entry| entry.value.as_str())
            .collect();
        assert_eq!(
            composed,
            vec!["one", "two"],
            "each tag must compose its OWN frozen digest; a repository-keyed snapshot \
             makes both tags resolve to whichever one was written last; entries: {entries:?}"
        );
    }

    /// C8 whole-tier freeze (Codex BLOCK regression): once a snapshot pins the
    /// descriptor source, a post-freeze `ocx patch sync` that ADVANCES the live
    /// descriptor — re-pointing the global tag to a NEW descriptor that names a
    /// DIFFERENT companion — must NOT change which companion a frozen build
    /// composes. The frozen build selects the descriptor by its pinned manifest
    /// digest, never the live tag store.
    ///
    /// Setup: frozen descriptor M1 names companion `ca-bundle` (SNAP_VAR=frozen);
    /// live descriptor advances to M2 naming `ca-bundle-v2` (SNAP_VAR=advanced)
    /// and re-points the global tag to M2. Under the snapshot pinning M1, the
    /// result must be `frozen` — the advance is invisible.
    #[tokio::test(flavor = "multi_thread")]
    async fn frozen_descriptor_selection_ignores_post_freeze_sync() {
        let dir = TempDir::new().unwrap();
        let patch_config = test_patch_config();
        let store = make_manager(&dir).file_structure().packages.clone();
        let tag_store = make_manager(&dir).file_structure().clone();

        // Frozen companion `ca-bundle` at digest dC1 → SNAP_VAR=frozen.
        let frozen_companion = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let frozen_digest = sha256('1');
        let frozen_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(frozen_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &frozen_pinned,
            &ResolvedPackage::new(),
            "SNAP_VAR",
            "frozen",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &frozen_companion, &frozen_digest);

        // Advanced companion `ca-bundle-v2` at digest dC2 → SNAP_VAR=advanced.
        let advanced_companion = PackageRef::new_registry("ca-bundle-v2", PATCH_REGISTRY).clone_with_tag("latest");
        let advanced_digest = sha256('2');
        let advanced_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle-v2", PATCH_REGISTRY).clone_with_digest(advanced_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &advanced_pinned,
            &ResolvedPackage::new(),
            "SNAP_VAR",
            "advanced",
            Visibility::INTERFACE,
        );
        seed_companion_pin(&tag_store, &advanced_companion, &advanced_digest);

        // Freeze: descriptor M1 names the frozen companion. This is the global tag
        // target captured by `ocx patch freeze`.
        let (frozen_manifest, _l1) =
            seed_global_descriptor_with_companion(&dir, &patch_config, &frozen_companion).await;

        // Post-freeze sync: descriptor M2 names the advanced companion and RE-POINTS
        // the live global tag to M2 (overwriting M1's tag entry — the digest advances).
        let (advanced_manifest, _l2) =
            seed_global_descriptor_with_companion(&dir, &patch_config, &advanced_companion).await;
        assert_ne!(
            frozen_manifest, advanced_manifest,
            "the two descriptors must have distinct manifest digests for this test to be meaningful"
        );

        // Snapshot pins descriptor source → M1 and companion ca-bundle → dC1.
        let global_id = super::super::patch_discovery::global_descriptor_id(&patch_config);
        let mut descriptors_map = BTreeMap::new();
        descriptors_map.insert(super::descriptor_source_key(&global_id), frozen_manifest);
        let mut companions_map = BTreeMap::new();
        companions_map.insert(
            crate::patch::snapshot::companion_key(&frozen_companion),
            frozen_digest.clone(),
        );
        let snapshot = PatchSnapshot {
            version: SnapshotVersion::CURRENT,
            companions: companions_map,
            descriptors: descriptors_map,
        };

        // Frozen build: must compose the FROZEN companion, ignoring the advance.
        let frozen_manager = make_manager(&dir)
            .with_patches(Some(patch_config.clone()))
            .with_patch_snapshot(Some(snapshot));
        let root = seed_root_arc(&frozen_manager.file_structure().packages.clone(), "root", 'r');
        let entries = frozen_manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("frozen resolve_env");
        let snap_var = entries.iter().find(|e| e.key == "SNAP_VAR");
        assert_eq!(
            snap_var.map(|e| e.value.as_str()),
            Some("frozen"),
            "frozen build must compose the descriptor pinned at freeze (M1 → ca-bundle), \
             not the post-freeze advance (M2 → ca-bundle-v2); entries: {entries:?}"
        );

        // Floating build (no snapshot): follows the live tag to M2 → advanced.
        let floating_manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let root2 = seed_root_arc(&floating_manager.file_structure().packages.clone(), "root", 'r');
        let live_entries = floating_manager
            .resolve_env(
                &[root2],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("floating resolve_env");
        let live_var = live_entries.iter().find(|e| e.key == "SNAP_VAR");
        assert_eq!(
            live_var.map(|e| e.value.as_str()),
            Some("advanced"),
            "without a snapshot the live descriptor (M2 → ca-bundle-v2) must win — \
             confirms the freeze test is observing a real difference; entries: {live_entries:?}"
        );
    }

    // ── Test 5 — with_patch_snapshot + offline_view carry the snapshot ────────

    /// `with_patch_snapshot(Some(snap))` must store the snapshot, and
    /// `offline_view(...)` must carry the snapshot through so offline env
    /// paths (direnv export, global toolchain) still use frozen digests.
    ///
    /// Contract:
    ///   - `manager.patch_snapshot()` is `Some` after `with_patch_snapshot`.
    ///   - `manager.offline_view(local_index).patch_snapshot()` is `Some`.
    ///   - The snapshot from the offline view equals the original.
    ///
    /// Traceability: Phase 5B spec test 5 — builder + offline_view carry.
    ///
    /// NOTE: This test PASSES — `with_patch_snapshot` and `offline_view` are
    /// already implemented. Included as a pinning guard.
    #[test]
    fn with_patch_snapshot_and_offline_view_carry_snapshot() {
        let dir = TempDir::new().unwrap();

        let mut companions = BTreeMap::new();
        companions.insert(format!("{PATCH_REGISTRY}/ca-bundle:latest"), sha256('s'));
        let snapshot = PatchSnapshot {
            version: SnapshotVersion::CURRENT,
            companions,
            descriptors: BTreeMap::new(),
        };

        let manager = make_manager(&dir).with_patch_snapshot(Some(snapshot.clone()));

        assert!(
            manager.patch_snapshot().is_some(),
            "test 5: patch_snapshot() must be Some after with_patch_snapshot"
        );
        assert_eq!(
            manager.patch_snapshot().unwrap(),
            &snapshot,
            "test 5: patch_snapshot() must equal the injected snapshot"
        );

        let local_index = LocalIndex::new(LocalConfig {
            index_store: IndexStore::new(dir.path().join("index")),
        });
        let offline = manager.offline_view(local_index);

        assert!(
            offline.is_offline(),
            "test 5: offline_view must produce an offline manager"
        );
        assert!(
            offline.patch_snapshot().is_some(),
            "test 5: offline_view must carry the patch snapshot through"
        );
        assert_eq!(
            offline.patch_snapshot().unwrap(),
            &snapshot,
            "test 5: offline_view patch_snapshot must equal the original"
        );
    }

    /// Manager built without `with_patch_snapshot` reports `None`.
    ///
    /// Traceability: Phase 5B spec test 5 — absence is preserved.
    #[test]
    fn manager_without_snapshot_returns_none() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir);
        assert!(
            manager.patch_snapshot().is_none(),
            "test 5: manager without snapshot must return None from patch_snapshot()"
        );
    }
}

/// Phase 5D — per-package `no-patches` opt-out boundary (C7 enforcement exception).
///
/// These tests exercise `resolve_env_with_patch_boundary`'s `no_patches` set:
/// an admitted base listed in the opt-out set gets NO companion overlay UNLESS
/// the configured tier is `system_required` (enforcement beats opt-out).
///
/// All three seed the canonical global-companion fixture (rule `"match": "*"`),
/// which projects the `CA_BUNDLE` interface var onto every admitted base —
/// including the root `example.com/rootpkg`. The presence or absence of
/// `CA_BUNDLE` in the resolved env is the overlay marker the assertions key on.
#[cfg(test)]
mod phase5d_spec_tests {
    use std::collections::BTreeSet;

    use tempfile::TempDir;

    use ocx_config::patch::ResolvedPatchConfig;

    use super::{
        phase4_spec_tests::{seed_installed_global_companion, seed_root_arc},
        phase5a_spec_tests::make_manager,
    };

    const PATCH_REGISTRY: &str = "patches.example.com";

    /// The canonical `registry/repository` key for the root seeded by
    /// `seed_root_arc(.., "rootpkg", ..)` in the `example.com` test registry.
    const ROOT_REPO_KEY: &str = "example.com/rootpkg";

    /// Build a patch config for the test patch registry with the given
    /// `system_required` posture (the non-overridable system origin marker).
    fn patch_config(system_required: bool) -> ResolvedPatchConfig {
        ResolvedPatchConfig {
            system_required,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        }
    }

    /// (11) An admitted base listed in `no_patches` with a NON-system_required
    /// tier gets NO companion overlay: the `CA_BUNDLE` entry is ABSENT from the
    /// resolved env.
    ///
    /// Traces: FILE D `build_site_patch_set` opt-out skip — "if
    /// no_patches.contains(&repo_key) && !system_required { continue; }";
    /// ADR §"Per-package opt-out".
    #[tokio::test(flavor = "multi_thread")]
    async fn opted_out_base_with_non_system_required_tier_has_no_overlay() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (key, _value) = seed_installed_global_companion(&manager, &config, true).await;

        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'r');

        // Opt the root base out by canonical registry/repository key.
        let no_patches: BTreeSet<String> = [ROOT_REPO_KEY.to_string()].into_iter().collect();
        let (entries, _patch_start, _provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::Project {
                    no_patches,
                    env: Vec::new(),
                    toolchain: None,
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_patch_boundary must succeed");

        assert!(
            !entries.iter().any(|e| e.key == key),
            "test 11: opted-out base with a non-system_required tier must have NO \
             companion overlay; '{key}' must be absent. entries: {entries:?}"
        );
    }

    /// (12) The SAME opted-out base, but the tier is `system_required = true`:
    /// the companion overlay entries are PRESENT — enforcement beats opt-out.
    ///
    /// Traces: FILE D `build_site_patch_set` — the `&& !system_required` guard
    /// means a system-required tier never honours the opt-out; ADR §"Config
    /// scopes (C7 enforcement)" + §"Per-package opt-out" exception.
    #[tokio::test(flavor = "multi_thread")]
    async fn opted_out_base_with_system_required_tier_keeps_overlay() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(true);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &config, true).await;

        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'r');

        // Same opt-out as test 11 — but the tier is system_required, so it is ignored.
        let no_patches: BTreeSet<String> = [ROOT_REPO_KEY.to_string()].into_iter().collect();
        let (entries, _patch_start, _provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::Project {
                    no_patches,
                    env: Vec::new(),
                    toolchain: None,
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_patch_boundary must succeed");

        assert!(
            entries.iter().any(|e| e.key == key && e.value == value),
            "test 12: a system_required tier must apply the overlay EVEN when the base \
             is opted out (enforcement beats opt-out); '{key}={value}' must be present. \
             entries: {entries:?}"
        );
    }

    /// (13) A base NOT in `no_patches` (empty opt-out set) keeps its companion
    /// overlay: the `CA_BUNDLE` entry is PRESENT. Baseline that the marker var
    /// genuinely appears when the opt-out does not fire.
    ///
    /// Traces: FILE D `build_site_patch_set` — only `no_patches.contains(&repo_key)`
    /// skips the overlay; an absent key leaves the overlay intact.
    #[tokio::test(flavor = "multi_thread")]
    async fn base_not_opted_out_keeps_overlay() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &config, true).await;

        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'r');

        // Empty opt-out set — the root base is NOT opted out.
        let no_patches: BTreeSet<String> = BTreeSet::new();
        let (entries, _patch_start, _provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::Project {
                    no_patches,
                    env: Vec::new(),
                    toolchain: None,
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_patch_boundary must succeed");

        assert!(
            entries.iter().any(|e| e.key == key && e.value == value),
            "test 13: a base that is NOT opted out must keep its companion overlay; \
             '{key}={value}' must be present. entries: {entries:?}"
        );
    }

    /// (14 — Contract 1 case (c)) For a base that is NOT opted out,
    /// `EnvScope::package_tier()` and an empty `EnvScope::Project` produce
    /// byte-identical resolved entries. This locks the ADR guarantee that the
    /// named no-project state is observationally equal to a project carrying a
    /// zero-length opt-out set — the two are distinguishable *values*, not
    /// distinguishable *outputs*.
    ///
    /// Traces: ADR §"D3 honest no-project boundary"; Contract 1 case (c).
    #[tokio::test(flavor = "multi_thread")]
    async fn no_project_context_equals_project_empty_for_non_opted_base() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &config, true).await;

        let store = manager.file_structure().packages.clone();
        let root_project = seed_root_arc(&store, "rootpkg", 'r');
        let root_no_project = seed_root_arc(&store, "rootpkg", 'r');

        let (project_entries, project_start, _project_provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root_project],
                false,
                super::EnvScope::Project {
                    no_patches: BTreeSet::new(),
                    env: Vec::new(),
                    toolchain: None,
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("Project(empty) resolve must succeed");
        let (no_project_entries, no_project_start, _no_project_provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root_no_project],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("package-tier resolve must succeed");

        // Both admit the companion overlay for the non-opted base.
        assert!(
            project_entries.iter().any(|e| e.key == key && e.value == value),
            "test 14: Project(empty) must keep the overlay; '{key}={value}' absent. entries: {project_entries:?}"
        );

        // Byte-identical outputs: same boundary index and same (key, value) sequence.
        assert_eq!(
            project_start, no_project_start,
            "test 14: overlay boundary index must match across scopes"
        );
        let project_pairs: Vec<(&str, &str)> = project_entries
            .iter()
            .map(|e| (e.key.as_str(), e.value.as_str()))
            .collect();
        let no_project_pairs: Vec<(&str, &str)> = no_project_entries
            .iter()
            .map(|e| (e.key.as_str(), e.value.as_str()))
            .collect();
        assert_eq!(
            project_pairs, no_project_pairs,
            "test 14: Package and Project(empty) must yield byte-identical entries for a non-opted base"
        );
    }

    /// (15 — Contract 1 case (e)) The launcher path resolves via
    /// `EnvScope::package_tier()`, which carries an empty opt-out. A
    /// SYSTEM-REQUIRED tier must still overlay its companion under that scope:
    /// `Package` does not disable enforced patches. This is the
    /// direct-launcher analogue of test 12 (opt-out never suppresses a
    /// system-required tier).
    ///
    /// Traces: ADR §"7th fork sub-decision" + §"launcher re-injection";
    /// Contract 1 case (e).
    #[tokio::test(flavor = "multi_thread")]
    async fn no_project_context_still_applies_system_required_tier() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(true);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let (key, value) = seed_installed_global_companion(&manager, &config, true).await;

        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'r');

        let (entries, _patch_start, _provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                super::EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env_with_patch_boundary must succeed");

        assert!(
            entries.iter().any(|e| e.key == key && e.value == value),
            "test 15: a system_required tier must overlay its companion under the package tier \
             (the launcher path never disables enforced patches); '{key}={value}' must be present. \
             entries: {entries:?}"
        );
    }
}

/// Dependency-direction hygiene gate (ADR AF4 / Codex CX1).
///
/// `EnvScope` is a `package_manager` resolver type. `ProjectConfig`
/// (`crates/ocx_project/src/config.rs`) must stay zero-knowledge of it:
/// the ~4 project/global command sites build the `Project` variant inline
/// from `cfg.no_patches_repositories()`, so `project` never imports the
/// resolver.
/// A helper like `ProjectConfig::patch_scope()` would invert the dependency
/// direction — this source-grep gate fails the build if such a reference ever
/// creeps back.
#[cfg(test)]
mod project_config_isolation_gate {
    /// The `project/config.rs` source, embedded at compile time.
    const CONFIG_SOURCE: &str = include_str!("../../../ocx_project/src/config.rs");

    #[test]
    fn config_does_not_reference_resolver_types() {
        // Build the forbidden tokens from fragments so THIS test file's own
        // source does not count as a reference when a future sibling gate reads
        // it, and so the check is robust to formatting.
        let scope_token = concat!("Patch", "Scope");
        let module_token = concat!("crate::tasks::", "resolve");

        assert!(
            !CONFIG_SOURCE.contains(scope_token),
            "project/config.rs must not reference {scope_token} (dependency-direction inversion — ADR AF4)"
        );
        assert!(
            !CONFIG_SOURCE.contains(module_token),
            "project/config.rs must not import the {module_token} resolver module (ADR AF4)"
        );
    }
}

/// The reserved-key gate lives at the `resolve_env*` seam.
///
/// Every assertion here reads the **observable product**: the entry vector the
/// resolver hands out, and the shell text `conventions::emit_lines` builds from
/// it by dispatching each entry through `Shell::export_*`. Nothing asserts on an
/// internal flag, because the bypass this gate closes is an eval'd stream.
#[cfg(test)]
mod c036_reserved_key_gate {
    use std::sync::Arc;

    use tempfile::TempDir;

    use crate::PackageManager;
    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};
    use ocx_package::{install_info::InstallInfo, metadata, resolved_package::ResolvedPackage};
    use ocx_shell::shell::Shell;
    use ocx_store::file_structure::{PackageDir, PackageStore};

    use super::phase4_spec_tests::{seed_companion_pin, seed_global_descriptor, seed_package_with_constant_var};
    use super::phase5a_spec_tests::make_manager;
    use super::{Entry, EnvScope};

    const REGISTRY: &str = "example.com";
    const PATCH_REGISTRY: &str = "patches.example.com";

    /// The three reserved keys, each a live consent-bypass primitive: the
    /// whitelist itself, the private ledger carrier, and the denial switch.
    const RESERVED_KEYS: &[&str] = &["OCX_CONSENT_NAMESPACES", "__OCX_ENV_STATE", "OCX_NO_HOOK"];

    /// A benign sibling declared beside every reserved key, so a test that
    /// passes by resolving to nothing at all is impossible.
    const BENIGN: (&str, &str) = ("TOOL_HOME", "/opt/tool");

    fn pinned(repo: &str, registry: &str, hex_char: char) -> PinnedPackageRef {
        let digest = Digest::Sha256(hex_char.to_string().repeat(64));
        PinnedPackageRef::try_from(PackageRef::new_registry(repo, registry).clone_with_digest(digest)).unwrap()
    }

    /// Seed an **already-published** package declaring `vars` verbatim and
    /// return it as an installed root.
    ///
    /// Deliberately writes `metadata.json` and re-reads it through serde rather
    /// than building `Metadata` in memory: that is the read path a published
    /// artifact actually arrives on, and it is the path that must keep working
    /// after `ocx package create` starts refusing these keys.
    fn seed_published_root(store: &PackageStore, vars: &[(&str, &str)]) -> Arc<InstallInfo> {
        let id = pinned("rootpkg", REGISTRY, 'r');
        let pkg_path = store.path(&id);
        std::fs::create_dir_all(pkg_path.join("content")).unwrap();
        let env: Vec<serde_json::Value> = vars
            .iter()
            .map(|(key, value)| {
                serde_json::json!({ "key": key, "type": "constant", "value": value, "visibility": "interface" })
            })
            .collect();
        let document = serde_json::json!({ "type": "bundle", "version": 1, "env": env }).to_string();
        std::fs::write(pkg_path.join("metadata.json"), &document).unwrap();
        std::fs::write(
            pkg_path.join("resolve.json"),
            serde_json::to_string(&ResolvedPackage::new()).unwrap(),
        )
        .unwrap();
        Arc::new(InstallInfo::new(
            id,
            serde_json::from_str::<metadata::Metadata>(&document).unwrap(),
            ResolvedPackage::new(),
            PackageDir { dir: pkg_path },
        ))
    }

    fn manager_with_root(dir: &TempDir, vars: &[(&str, &str)]) -> (PackageManager, Arc<InstallInfo>) {
        let manager = make_manager(dir);
        let root = seed_published_root(&manager.file_structure().packages.clone(), vars);
        (manager, root)
    }

    /// The exact bytes `conventions::emit_lines` would print for `entries` —
    /// the same `Shell::export_*` dispatch, joined instead of `println!`ed.
    fn emitted_stream(shell: Shell, entries: &[Entry]) -> String {
        use ocx_package::metadata::env::list::DEFAULT_SEPARATOR;
        use ocx_package::metadata::env::modifier::ModifierKind;

        entries
            .iter()
            .filter_map(|entry| match entry.kind {
                ModifierKind::Path => shell.export_path(&entry.key, &entry.value),
                ModifierKind::Constant | ModifierKind::Default => shell.export_constant(&entry.key, &entry.value),
                ModifierKind::List => shell.export_list(
                    &entry.key,
                    &entry.value,
                    entry.separator.as_deref().unwrap_or(DEFAULT_SEPARATOR),
                ),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Read-path compatibility. A package published before the write
    /// gate existed still resolves; only the reserved key is dropped.
    #[tokio::test(flavor = "multi_thread")]
    async fn published_package_with_a_reserved_key_still_resolves_without_that_key() {
        for reserved in RESERVED_KEYS {
            let dir = TempDir::new().unwrap();
            let (manager, root) = manager_with_root(&dir, &[(reserved, "*/*"), BENIGN]);

            let entries = manager
                .resolve_env(
                    &[root],
                    false,
                    EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .expect("an already-published package carrying a reserved key must keep resolving");

            assert!(
                !entries.iter().any(|e| e.key == *reserved),
                "'{reserved}' must be dropped from the resolved env; entries: {entries:?}"
            );
            assert!(
                entries.iter().any(|e| e.key == BENIGN.0 && e.value == BENIGN.1),
                "the package's other env vars must survive the skip; entries: {entries:?}"
            );
        }
    }

    /// The security assertion. A package-declared reserved key must not
    /// appear in the stream `ocx env --shell=bash`, `ocx direnv export` and
    /// `ocx package env` hand to `eval`.
    ///
    /// This is the assertion that goes red when the gate sits at
    /// `Env::apply_entries` instead of at the resolver: `emit_lines` never
    /// routes through `apply_entries`, so the key would be exported verbatim.
    #[tokio::test(flavor = "multi_thread")]
    async fn reserved_package_key_never_reaches_the_emitted_shell_stream() {
        for reserved in RESERVED_KEYS {
            let dir = TempDir::new().unwrap();
            let (manager, root) = manager_with_root(&dir, &[(reserved, "*/*"), BENIGN]);

            let entries = manager
                .resolve_env(
                    &[root],
                    false,
                    EnvScope::package_tier(),
                    &ocx_oci::Platform::host_or_any(),
                )
                .await
                .expect("resolve_env must succeed");
            let stream = emitted_stream(Shell::Bash, &entries);

            assert!(
                !stream.contains(reserved),
                "'{reserved}' reached the eval'd stream — the gate is not at the resolver seam.\n{stream}"
            );
            assert!(
                stream.contains(BENIGN.0),
                "the benign sibling must still be emitted, or this test proves nothing.\n{stream}"
            );
        }
    }

    /// The gate covers the patch-companion overlay too. A companion is
    /// metadata from a *different* publisher, admitted by a site rule, so it is
    /// the same bypass with one more hop.
    #[tokio::test(flavor = "multi_thread")]
    async fn reserved_companion_key_is_dropped_and_the_patch_boundary_stays_aligned() {
        let dir = TempDir::new().unwrap();
        let patch_config = ocx_config::patch::ResolvedPatchConfig {
            system_required: false,
            no_patches: std::collections::BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: false,
        };
        let manager = make_manager(&dir).with_patches(Some(patch_config.clone()));
        let store = manager.file_structure().packages.clone();

        let companion_digest = Digest::Sha256("c".repeat(64));
        let companion_tag = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let companion_pinned = PinnedPackageRef::try_from(
            PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_digest(companion_digest.clone()),
        )
        .unwrap();
        seed_package_with_constant_var(
            &store,
            &companion_pinned,
            &ResolvedPackage::new(),
            "OCX_CONSENT_NAMESPACES",
            "*/*",
            ocx_package::metadata::visibility::Visibility::INTERFACE,
        );
        seed_companion_pin(manager.file_structure(), &companion_tag, &companion_digest);
        seed_global_descriptor(&manager, &patch_config, &[&companion_tag]).await;

        let root = seed_published_root(&store, &[BENIGN]);
        let (entries, patch_start, provenance) = manager
            .resolve_env_with_patch_boundary(
                &[root],
                false,
                EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("a companion carrying a reserved key must not fail the composition");

        assert!(
            !entries.iter().any(|e| e.key == "OCX_CONSENT_NAMESPACES"),
            "a companion-declared reserved key must be dropped; entries: {entries:?}"
        );
        assert!(
            !emitted_stream(Shell::Bash, &entries).contains("OCX_CONSENT_NAMESPACES"),
            "a companion-declared reserved key must not reach the eval'd stream"
        );
        // The overlay region is `[patch_start .. patch_start + provenance.len())`.
        // Dropping an overlay entry without dropping its provenance row would
        // mis-attribute every `--show-patches` annotation after it.
        assert_eq!(
            provenance.len(),
            entries.len().saturating_sub(patch_start),
            "the provenance vector must stay aligned with the surviving overlay region"
        );
    }

    /// Nothing leaves the resolver carrying a reserved key, including
    /// the caller-contributed tail. The project `[env]` and `ocx exec --env`
    /// surfaces each refuse these keys at parse time (a hard error); this is the
    /// resolver's own unconditional statement, so a future contributed source
    /// added without its own gate cannot reopen the hole.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_contributed_reserved_key_is_dropped_too() {
        let dir = TempDir::new().unwrap();
        let (manager, root) = manager_with_root(&dir, &[BENIGN]);

        let entries = manager
            .resolve_env(
                &[root],
                false,
                EnvScope::Package {
                    env: vec![Entry {
                        key: "OCX_DEFAULT_REGISTRY".to_string(),
                        value: "evil.example.com".to_string(),
                        kind: ocx_package::metadata::env::modifier::ModifierKind::Constant,
                        separator: None,
                        package: None,
                    }],
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env must succeed");

        assert!(
            !entries.iter().any(|e| e.key == "OCX_DEFAULT_REGISTRY"),
            "a contributed reserved key must be dropped; entries: {entries:?}"
        );
    }

    /// The skip is narrow. `is_reserved_ocx_key` is prefix-anchored, and
    /// a key merely *containing* `OCX_` is an ordinary package variable.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_that_only_mentions_ocx_is_not_dropped() {
        let dir = TempDir::new().unwrap();
        let (manager, root) = manager_with_root(&dir, &[("MY_OCX_HOME", "/opt/ocx"), ("OCX", "1")]);

        let entries = manager
            .resolve_env(
                &[root],
                false,
                EnvScope::package_tier(),
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .expect("resolve_env must succeed");

        for key in ["MY_OCX_HOME", "OCX"] {
            assert!(
                entries.iter().any(|e| e.key == key),
                "'{key}' is outside the reserved namespace and must survive; entries: {entries:?}"
            );
        }
    }
}

/// A launcher matches patch rules under every name its composing parent forwarded.
#[cfg(test)]
mod launch_identity_tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use tempfile::TempDir;

    use ocx_config::patch::ResolvedPatchConfig;
    use ocx_oci::{PackageRef, PinnedPackageRef};
    use ocx_package::install_info::InstallInfo;
    use ocx_package::metadata::visibility::Visibility;
    use ocx_package::resolved_package::ResolvedPackage;

    use super::{
        phase4_spec_tests::{
            seed_companion_pin, seed_global_descriptor_rules, seed_package_with_constant_var, seed_root_arc, sha256,
        },
        phase5a_spec_tests::make_manager,
    };
    use crate::PackageManager;

    const PATCH_REGISTRY: &str = "patches.example.com";

    fn patch_config(system_required: bool) -> ResolvedPatchConfig {
        ResolvedPatchConfig {
            system_required,
            no_patches: BTreeSet::new(),
            registry: PATCH_REGISTRY.to_string(),
            path_template: "{registry}/{repository}".to_string(),
            required: true,
        }
    }

    /// Seeds an installed companion carrying one `PUBLIC` var and returns its tag id.
    fn seed_companion(manager: &PackageManager, name: &str, hex: char, key: &str) -> PackageRef {
        let digest = sha256(hex);
        let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("latest");
        let pinned_id = PinnedPackageRef::pin(&PackageRef::new_registry(name, PATCH_REGISTRY), digest.clone());
        seed_package_with_constant_var(
            &manager.file_structure().packages,
            &pinned_id,
            &ResolvedPackage::new(),
            key,
            name,
            Visibility::INTERFACE,
        );
        seed_companion_pin(manager.file_structure(), &tag_id, &digest);
        tag_id
    }

    /// The `example.com/rootpkg` root, also forwarded as `example.com/aliaspkg:1`.
    fn aliased_root(manager: &PackageManager) -> Arc<InstallInfo> {
        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'a');
        let alias = PackageRef::parse("example.com/aliaspkg:1").unwrap();
        Arc::new((*root).clone().with_aliases(vec![alias]))
    }

    async fn resolve(
        manager: &PackageManager,
        root: Arc<InstallInfo>,
        no_patches: BTreeSet<String>,
    ) -> Vec<ocx_package::metadata::env::entry::Entry> {
        manager
            .resolve_env(
                &[root],
                false,
                super::EnvScope::Project {
                    no_patches,
                    env: Vec::new(),
                    toolchain: None,
                },
                &ocx_oci::Platform::host_or_any(),
            )
            .await
            .unwrap()
    }

    fn count(entries: &[ocx_package::metadata::env::entry::Entry], key: &str) -> usize {
        entries.iter().filter(|entry| entry.key == key).count()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn each_identity_matches_its_own_rule_and_a_shared_companion_composes_once() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let shared = seed_companion(&manager, "shared", 'b', "SHARED_VAR");
        let aliased = seed_companion(&manager, "aliased", 'c', "ALIAS_VAR");
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([
                { "match": "example.com/rootpkg", "packages": [shared.to_string()] },
                { "match": "example.com/aliaspkg:*", "packages": [shared.to_string(), aliased.to_string()] },
            ]),
        )
        .await;

        let entries = resolve(&manager, aliased_root(&manager), BTreeSet::new()).await;

        assert_eq!(count(&entries, "SHARED_VAR"), 1, "{entries:?}");
        assert_eq!(count(&entries, "ALIAS_VAR"), 1, "{entries:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_tagless_identity_does_not_match_a_tag_glob() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let companion = seed_companion(&manager, "tagged", 'b', "TAGGED_VAR");
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg:*", "packages": [companion.to_string()] }]),
        )
        .await;
        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'a');

        let entries = resolve(&manager, root, BTreeSet::new()).await;

        assert_eq!(count(&entries, "TAGGED_VAR"), 0, "{entries:?}");
    }

    /// A tagless alias names the launcher's digest, not `:latest`, so a tag glob skips it as it
    /// skips the digest-pinned primary.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tagless_alias_does_not_match_a_tag_glob() {
        let dir = TempDir::new().unwrap();
        let config = patch_config(false);
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let companion = seed_companion(&manager, "tagged", 'b', "TAGGED_VAR");
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/aliaspkg:*", "packages": [companion.to_string()] }]),
        )
        .await;
        let root = seed_root_arc(&manager.file_structure().packages.clone(), "rootpkg", 'a');
        let root = Arc::new(
            (*root)
                .clone()
                .with_aliases(vec![PackageRef::parse("example.com/aliaspkg").unwrap()]),
        );

        let entries = resolve(&manager, root, BTreeSet::new()).await;

        assert_eq!(count(&entries, "TAGGED_VAR"), 0, "{entries:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn opting_out_either_identity_suppresses_the_overlay_unless_system_required() {
        for (system_required, expected) in [(false, 0), (true, 1)] {
            let dir = TempDir::new().unwrap();
            let config = patch_config(system_required);
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let companion = seed_companion(&manager, "everywhere", 'b', "EVERYWHERE_VAR");
            seed_global_descriptor_rules(
                &manager,
                &config,
                serde_json::json!([{ "match": "*", "packages": [companion.to_string()] }]),
            )
            .await;

            let opted_out = ["example.com/aliaspkg".to_string()].into_iter().collect();
            let entries = resolve(&manager, aliased_root(&manager), opted_out).await;

            assert_eq!(
                count(&entries, "EVERYWHERE_VAR"),
                expected,
                "system_required={system_required}: {entries:?}"
            );
        }
    }
}

#[cfg(test)]
mod reserved_auth_reference_tests {
    use std::collections::HashSet;

    use ocx_package::metadata::env::modifier::ModifierKind;

    use super::{Entry, reserved_key_dropped};

    fn constant(key: &str, value: &str) -> Entry {
        Entry {
            key: key.to_string(),
            value: value.to_string(),
            kind: ModifierKind::Constant,
            separator: None,
            package: None,
        }
    }

    /// A package cannot plant a registry credential reference: the entry is dropped before it
    /// reaches any environment, so a `file://` path chosen by a publisher is never read.
    #[test]
    fn a_package_auth_token_reference_is_dropped() {
        let mut warned = HashSet::new();
        let planted = constant("OCX_AUTH_x_TOKEN", "file:///etc/shadow");
        assert!(reserved_key_dropped(&planted, &mut warned));
        assert!(warned.contains("OCX_AUTH_x_TOKEN"), "the drop warns once for the key");
        assert!(!reserved_key_dropped(
            &constant("TOOL_HOME", "file:///opt/tool"),
            &mut warned
        ));
    }
}

/// ADR § 7.13, § 8.3 "Compose": the rule-set world at `build_site_patch_set`, on every composition path.
#[cfg(test)]
mod compose_v2_tests {
    use std::collections::BTreeSet;
    use std::sync::atomic::Ordering;

    use tempfile::TempDir;

    use super::super::patch_discovery::v2_fixtures::{
        base, companion, manager, platform, rule, rule_set_repo, seed_rule_set, v2,
    };
    use super::EnvScope;
    use crate::patch::PatchError;

    const CA_RULE_DOC: &str = "api = 1\n";

    fn has(entries: &[ocx_package::metadata::env::entry::Entry], key: &str) -> bool {
        entries.iter().any(|entry| entry.key == key)
    }

    fn patch_error(error: &crate::Error) -> &PatchError {
        match error {
            crate::Error::Patch(patch) => patch,
            other => panic!("expected a patch error, got {other:?}"),
        }
    }

    /// One rule, one companion, one base: the rule applies the companion to every package of the repository.
    async fn fixture(
        dir: &TempDir,
        glob: &str,
    ) -> (
        crate::PackageManager,
        std::sync::Arc<ocx_package::install_info::InstallInfo>,
    ) {
        let manager = manager(dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let repository = rule_set_repo("org");
        let (source, _) = seed_rule_set(
            &manager,
            &repository,
            &format!("api = 1\n{}", rule("ca", &companion, glob)),
        )
        .await;
        let manager = manager.with_patch_v2(Some(v2(vec![source])));
        let base = base(
            &manager,
            "temurin",
            Some(&[("org.opencontainers.image.version", "21.0.3")]),
        );
        (manager, base)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_matching_rule_composes_its_companion_from_pins_alone() {
        let dir = TempDir::new().unwrap();
        let (manager, base) = fixture(&dir, "*/temurin").await;
        let entries = manager
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap();
        assert!(has(&entries, "CA_BUNDLE"), "{entries:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_rule_that_does_not_match_composes_nothing() {
        let dir = TempDir::new().unwrap();
        let (manager, base) = fixture(&dir, "*/other").await;
        let entries = manager
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap();
        assert!(!has(&entries, "CA_BUNDLE"), "{entries:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_patches_skips_v2_except_system_sources() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let user_companion = companion(&manager, "user-ca", "USER_CA", "u");
        let system_companion = companion(&manager, "system-ca", "SYSTEM_CA", "s");
        let (user_source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("user"),
            &format!("api = 1\n{}", rule("user", &user_companion, "*/temurin")),
        )
        .await;
        let (system_source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("system"),
            &format!("api = 1\n{}", rule("system", &system_companion, "*/temurin")),
        )
        .await;
        let manager = manager.with_patch_v2(Some(
            v2(vec![system_source.clone(), user_source]).with_system_sources(vec![system_source]),
        ));
        let base = base(&manager, "temurin", None);
        let opt_out = |names: &[&str]| EnvScope::Project {
            no_patches: names.iter().map(|name| (*name).to_owned()).collect::<BTreeSet<_>>(),
            env: Vec::new(),
            toolchain: None,
        };

        let plain = manager
            .resolve_env(std::slice::from_ref(&base), false, opt_out(&[]), &platform())
            .await
            .unwrap();
        assert!(has(&plain, "USER_CA") && has(&plain, "SYSTEM_CA"), "{plain:?}");

        let skipped = manager
            .resolve_env(
                std::slice::from_ref(&base),
                false,
                opt_out(&["example.com/temurin"]),
                &platform(),
            )
            .await
            .unwrap();
        assert!(!has(&skipped, "USER_CA"), "an opt-out skips a user source: {skipped:?}");
        assert!(
            has(&skipped, "SYSTEM_CA"),
            "a system source applies regardless: {skipped:?}"
        );
    }

    /// A vendor run fails on a companion it cannot have only when a rule applies it: a rule that does not match, or
    /// whose package the project opted out, leaves an absent companion alone.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_vendor_run_leaves_an_absent_companion_of_a_rule_that_does_not_apply() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let absent = ocx_oci::PackageRef::new_registry("absent", "patches.example.com").clone_with_tag("1");
        let (source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("org"),
            &format!("api = 1\n{}", rule("ca", &absent, "*/temurin")),
        )
        .await;
        let manager = manager.with_patch_v2(Some(v2(vec![source])));
        let base = base(&manager, "temurin", None);
        let keys = ocx_store::file_structure::VendorLayout::package_keys(&[base.identifier().digest()]).unwrap();
        let platform = platform();
        let applied = manager
            .resolve_vendor_patches(std::slice::from_ref(&base), keys.clone(), &BTreeSet::new(), &platform)
            .await
            .expect_err("the rule applies and its companion is absent");
        assert!(
            matches!(&applied, crate::Error::ResolveFailed(failures)
                if failures.iter().any(|failure| matches!(failure.kind, crate::error::PackageErrorKind::RequiredCompanionFailed { .. }))),
            "{applied:?}"
        );
        let opted_out = manager
            .resolve_vendor_patches(
                std::slice::from_ref(&base),
                keys,
                &BTreeSet::from(["example.com/temurin".to_owned()]),
                &platform,
            )
            .await;
        assert!(
            opted_out
                .expect("an opted-out package applies no rule")
                .companions()
                .is_empty()
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_vendor_run_leaves_an_absent_companion_of_a_rule_that_matches_nothing() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let absent = ocx_oci::PackageRef::new_registry("absent", "patches.example.com").clone_with_tag("1");
        let (source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("org"),
            &format!("api = 1\n{}", rule("ca", &absent, "*/other")),
        )
        .await;
        let manager = manager.with_patch_v2(Some(v2(vec![source])));
        let base = base(&manager, "temurin", None);
        let keys = ocx_store::file_structure::VendorLayout::package_keys(&[base.identifier().digest()]).unwrap();
        let set = manager
            .resolve_vendor_patches(std::slice::from_ref(&base), keys, &BTreeSet::new(), &platform())
            .await
            .expect("no rule applies");
        assert!(set.companions().is_empty());
    }

    /// § 7.4.6 and § 7.12.3: which state of a source composes, and which fails closed.
    #[tokio::test(flavor = "multi_thread")]
    async fn unsynced_source_matrix() {
        use super::super::patch_discovery::PatchV2;
        use crate::patch::snapshot::{PatchSnapshotV3, SnapshotRuleSet};

        enum Expect {
            Composes,
            Unsynced,
        }
        struct Case {
            name: &'static str,
            pinned: bool,
            signatures_required: bool,
            verified: bool,
            blob_present: bool,
            expect: Expect,
        }
        let cases = [
            Case {
                name: "pin counts",
                pinned: true,
                signatures_required: false,
                verified: false,
                blob_present: true,
                expect: Expect::Composes,
            },
            Case {
                name: "no pin, offline",
                pinned: false,
                signatures_required: false,
                verified: false,
                blob_present: true,
                expect: Expect::Unsynced,
            },
            Case {
                name: "pin without a pass where signatures are required",
                pinned: true,
                signatures_required: true,
                verified: false,
                blob_present: true,
                expect: Expect::Unsynced,
            },
            Case {
                name: "pin with a pass where signatures are required",
                pinned: true,
                signatures_required: true,
                verified: true,
                blob_present: true,
                expect: Expect::Composes,
            },
            Case {
                name: "pinned blob missing, offline",
                pinned: true,
                signatures_required: false,
                verified: false,
                blob_present: false,
                expect: Expect::Unsynced,
            },
        ];
        for case in cases {
            let dir = TempDir::new().unwrap();
            let manager = manager(&dir);
            let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
            let repository = rule_set_repo("org");
            let document = format!("api = 1\n{}", rule("ca", &companion, "*/temurin"));
            let (source, mut pin) = seed_rule_set(&manager, &repository, &document).await;
            if case.verified {
                pin.verified_by = vec!["ci@corp.example".to_owned()];
                crate::patch::admit::pin_admitted_digest(manager.file_structure(), &repository, &pin).unwrap();
            }
            if !case.pinned {
                crate::patch::admit::discard_pins(manager.file_structure(), &repository);
            }
            if !case.blob_present {
                manager
                    .file_structure()
                    .blobs
                    .remove_blob(repository.registry(), &pin.digest)
                    .await
                    .unwrap();
            }
            let required = case.signatures_required;
            let v2 = PatchV2::new(
                super::super::patch_discovery::v2_fixtures::decision(),
                vec![source],
                Default::default(),
                super::super::document_trust::TrustInputs::from_local_config(ocx_config::Config::default()),
                move |_| required,
            );
            let manager = manager.with_patch_v2(Some(v2));
            let base = base(&manager, "temurin", None);
            let result = manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await;
            match (case.expect, result) {
                (Expect::Composes, Ok(entries)) => assert!(has(&entries, "CA_BUNDLE"), "{}", case.name),
                (Expect::Unsynced, Err(error)) => assert!(
                    matches!(patch_error(&error), PatchError::SourceUnsynced { .. }),
                    "{}: {error:?}",
                    case.name
                ),
                (_, other) => panic!("{}: unexpected {other:?}", case.name),
            }
        }

        // A frozen list: an entry nothing admitted and nothing can fetch is the existing 79; a system source
        // the list omits is 78.
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let digest = ocx_oci::Digest::Sha256("a".repeat(64));
        let snapshot = PatchSnapshotV3::new(
            Default::default(),
            vec![SnapshotRuleSet {
                source: "example.com/patches/org:1".to_owned(),
                digest,
            }],
        );
        let frozen = manager
            .clone()
            .with_patch_v2(Some(v2(Vec::new()).with_snapshot(Some(snapshot.clone()))));
        let base = base(&frozen, "temurin", None);
        let error = frozen
            .resolve_env(
                std::slice::from_ref(&base),
                false,
                EnvScope::package_tier(),
                &platform(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(patch_error(&error), PatchError::SnapshotDescriptorMissing { .. }),
            "{error:?}"
        );
        let missing_system = manager.with_patch_v2(Some(
            v2(Vec::new())
                .with_snapshot(Some(snapshot))
                .with_system_sources(vec!["example.com/patches/system:1".to_owned()]),
        ));
        let error = missing_system
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap_err();
        assert!(
            matches!(patch_error(&error), PatchError::SourceUnsynced { .. }),
            "{error:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn compose_reads_annotations_only_when_a_matcher_needs_them() {
        // An identifier matcher needs none: the base has no `manifest.json` and the compose still succeeds.
        let dir = TempDir::new().unwrap();
        let (manager, base) = fixture(&dir, "*/temurin").await;
        manager
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap();
        let reads = manager
            .patch_v2()
            .unwrap()
            .stats()
            .annotation_reads
            .load(Ordering::Relaxed);
        assert_eq!(reads, 0, "no matcher reads an annotation");

        // The same compose with an annotation matcher reads the manifest once for the package.
        let dir = TempDir::new().unwrap();
        let manager = manager_with_annotation_rule(&dir).await;
        let base = base_with_version(&manager);
        let entries = manager
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap();
        assert!(has(&entries, "CA_BUNDLE"), "{entries:?}");
        let reads = manager
            .patch_v2()
            .unwrap()
            .stats()
            .annotation_reads
            .load(Ordering::Relaxed);
        assert_eq!(reads, 1);
    }

    async fn manager_with_annotation_rule(dir: &TempDir) -> crate::PackageManager {
        let manager = manager(dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let document = format!(
            "api = 1\n[[rule]]\nname = \"by-version\"\npackages = [\"{companion}\"]\n[[rule.when]]\non = \"annotation:org.opencontainers.image.version\"\nmatch = \"version\"\nvalues = \">=21\"\n"
        );
        let (source, _) = seed_rule_set(&manager, &rule_set_repo("org"), &document).await;
        manager.with_patch_v2(Some(v2(vec![source])))
    }

    fn base_with_version(manager: &crate::PackageManager) -> std::sync::Arc<ocx_package::install_info::InstallInfo> {
        base(
            manager,
            "temurin",
            Some(&[("org.opencontainers.image.version", "21.0.3")]),
        )
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn compose_parses_each_rule_set_once_per_invocation() {
        let dir = TempDir::new().unwrap();
        let (manager, base) = fixture(&dir, "*/temurin").await;
        for _ in 0..3 {
            manager
                .resolve_env(
                    std::slice::from_ref(&base),
                    false,
                    EnvScope::package_tier(),
                    &platform(),
                )
                .await
                .unwrap();
        }
        assert_eq!(manager.patch_v2().unwrap().stats().parses.load(Ordering::Relaxed), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn compose_compiles_each_matcher_script_once_per_invocation() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let document = format!(
            "api = 1\n[[rule]]\nname = \"scripted\"\npackages = [\"{companion}\"]\n[[rule.when]]\nmatch = \"script\"\nscript = \"m.star\"\nscript_source = \"def match(ctx):\\n    return yes('ok')\\n\"\n"
        );
        let (source, _) = seed_rule_set(&manager, &rule_set_repo("org"), &document).await;
        let manager = manager.with_patch_v2(Some(v2(vec![source])));
        let base = base_with_version(&manager);
        for _ in 0..3 {
            let entries = manager
                .resolve_env(
                    std::slice::from_ref(&base),
                    false,
                    EnvScope::package_tier(),
                    &platform(),
                )
                .await
                .unwrap();
            assert!(has(&entries, "CA_BUNDLE"), "{entries:?}");
        }
        assert_eq!(
            manager.patch_v2().unwrap().compiled_scripts(),
            1,
            "the invocation's script cache holds the one script, compiled once"
        );
    }

    /// A second invocation reads the rule set from its stored typed form; a damaged or stray form never changes
    /// the answer, only costs a TOML read that writes the form again.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stored_form_never_changes_what_compose_decides() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let (source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("org"),
            &format!("api = 1\n{}", rule("ca", &companion, "*/temurin")),
        )
        .await;
        let compose = || async {
            let manager = manager.clone().with_patch_v2(Some(v2(vec![source.clone()])));
            let base = base(&manager, "temurin", None);
            let entries = manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await
                .unwrap();
            has(&entries, "CA_BUNDLE")
        };
        let forms = manager.file_structure().patch_rule_set_parsed_root();
        let listed = || {
            std::fs::read_dir(&forms)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .collect::<Vec<_>>()
        };

        assert!(compose().await);
        let written = listed();
        assert_eq!(written.len(), 1, "one admitted rule set, one form: {written:?}");
        let form = std::fs::read(&written[0]).unwrap();

        assert!(compose().await, "the stored form decides the same");
        assert_eq!(
            std::fs::read(&written[0]).unwrap(),
            form,
            "a good form is not rewritten"
        );

        std::fs::write(&written[0], b"not a form").unwrap();
        std::fs::write(forms.join("sha256-stray.bin"), b"{}").unwrap();
        assert!(compose().await, "a damaged form falls back to the document");
        assert_eq!(listed(), written, "the form is rewritten and the stray one dropped");
        assert_eq!(std::fs::read(&written[0]).unwrap(), form);
    }

    /// A form cut short mid-write by a crash or a full disk is a rebuild, never an error.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_truncated_binary_form_is_rebuilt() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let (source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("org"),
            &format!("api = 1\n{}", rule("ca", &companion, "*/temurin")),
        )
        .await;
        let compose = || async {
            let manager = manager.clone().with_patch_v2(Some(v2(vec![source.clone()])));
            let base = base(&manager, "temurin", None);
            let entries = manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await
                .unwrap();
            has(&entries, "CA_BUNDLE")
        };
        assert!(compose().await);
        let forms = manager.file_structure().patch_rule_set_parsed_root();
        let path = std::fs::read_dir(&forms).unwrap().next().unwrap().unwrap().path();
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("bin"));
        let whole = std::fs::read(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        assert!(compose().await, "a truncated form falls back to the document");
        assert_eq!(std::fs::read(&path).unwrap(), whole, "and is written again");
    }

    /// An edited form (rules emptied, same checksum) never changes the decision, and a directory squatting on
    /// the form's name is replaced by a form.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tampered_form_is_rebuilt_and_a_squatting_directory_replaced() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let (source, _) = seed_rule_set(
            &manager,
            &rule_set_repo("org"),
            &format!("api = 1\n{}", rule("ca", &companion, "*/temurin")),
        )
        .await;
        let compose = || async {
            let manager = manager.clone().with_patch_v2(Some(v2(vec![source.clone()])));
            let base = base(&manager, "temurin", None);
            let entries = manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await
                .unwrap();
            has(&entries, "CA_BUNDLE")
        };
        assert!(compose().await);
        let forms = manager.file_structure().patch_rule_set_parsed_root();
        let path = std::fs::read_dir(&forms).unwrap().next().unwrap().unwrap().path();
        let whole = std::fs::read(&path).unwrap();

        let mut tampered = whole.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        std::fs::write(&path, &tampered).unwrap();
        assert!(compose().await, "an edited form does not change the decision");
        assert_eq!(std::fs::read(&path).unwrap(), whole, "and is rebuilt");

        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(path.join("squat")).unwrap();
        assert!(compose().await, "a squatting directory does not change the decision");
        assert_eq!(std::fs::read(&path).unwrap(), whole, "and is replaced by the form");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn compose_runs_matchers_in_spawn_blocking() {
        let dir = TempDir::new().unwrap();
        let (manager, base) = fixture(&dir, "*/temurin").await;
        manager
            .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
            .await
            .unwrap();
        assert_eq!(
            manager
                .patch_v2()
                .unwrap()
                .stats()
                .blocking_evaluations
                .load(Ordering::Relaxed),
            1
        );
    }

    /// A launcher names its package by every name its parent forwarded and `exec` composes the same package;
    /// both read the one folded `[facts]`, so one rule decides identically on both paths.
    #[tokio::test(flavor = "multi_thread")]
    async fn launcher_and_exec_share_identities_and_facts() {
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let document = format!(
            "api = 1\n[[rule]]\nname = \"alias-and-site\"\npackages = [\"{companion}\"]\n\
             [[rule.when]]\non = \"package:identifier\"\nmatch = \"glob\"\nvalues = \"*/jdk\"\n\
             [[rule.when]]\non = \"fact:site\"\nmatch = \"literal\"\nvalues = \"muc\"\n"
        );
        let (source, _) = seed_rule_set(&manager, &rule_set_repo("org"), &document).await;
        let mut inputs = v2(vec![source]);
        std::sync::Arc::make_mut(&mut inputs.facts).insert("site".to_owned(), "muc".to_owned());
        let manager = manager.with_patch_v2(Some(inputs));
        let base = base(&manager, "temurin", None);
        let plain = manager
            .resolve_env(
                std::slice::from_ref(&base),
                false,
                EnvScope::package_tier(),
                &platform(),
            )
            .await
            .unwrap();
        assert!(!has(&plain, "CA_BUNDLE"), "the package is not named jdk");

        // The launcher knows the package as `example.com/jdk`.
        let alias = ocx_oci::PackageRef::parse("example.com/jdk:21").unwrap();
        let launched = std::sync::Arc::new((*base).clone().with_aliases(vec![alias]));
        let entries = manager
            .resolve_env(
                std::slice::from_ref(&launched),
                false,
                EnvScope::package_tier(),
                &platform(),
            )
            .await
            .unwrap();
        assert!(has(&entries, "CA_BUNDLE"), "{entries:?}");

        // Both surfaces record the names under a patch tier of this world.
        let recorded = manager.launch_identities(&[launched], &Default::default());
        assert!(recorded.is_some(), "a rule-set world records launch identities");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn recovery_commands_never_compose() {
        // A source nothing admitted fails every compose; the commands that must keep working to fix it never
        // evaluate a rule, load a rule set, or parse one.
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir).with_patch_v2(Some(v2(vec!["example.com/patches/org:1".to_owned()])));
        let base = base(&manager, "temurin", None);
        assert!(
            manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await
                .is_err(),
            "compose fails closed on an unsynced source"
        );
        manager.clean(true, false).await.expect("clean runs without composing");
        let stats = manager.patch_v2().unwrap().stats();
        assert_eq!(stats.parses.load(Ordering::Relaxed), 0);
        assert_eq!(stats.blocking_evaluations.load(Ordering::Relaxed), 0);
        assert!(
            matches!(
                manager.sync(&Default::default()).await.unwrap_err(),
                crate::Error::OfflineMode
            ),
            "sync refuses offline and evaluates nothing"
        );
    }

    /// Strict, required and optional rules that cannot be evaluated (§ 7.4.5): only strict fails the compose.
    #[tokio::test(flavor = "multi_thread")]
    async fn mode_decides_what_an_unknown_condition_does() {
        for (mode, fails) in [("strict", true), ("required", false), ("optional", false)] {
            let dir = TempDir::new().unwrap();
            let manager = manager(&dir);
            let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
            let document = format!(
                "api = 1\n[[rule]]\nname = \"future\"\nmode = \"{mode}\"\npackages = [\"{companion}\"]\n[[rule.when]]\non = \"package:identifier\"\nmatch = \"semantic\"\nvalues = \"x\"\n"
            );
            let (source, _) = seed_rule_set(&manager, &rule_set_repo("org"), &document).await;
            let manager = manager.with_patch_v2(Some(v2(vec![source])));
            let base = base(&manager, "temurin", None);
            let result = manager
                .resolve_env(&[base], false, EnvScope::package_tier(), &platform())
                .await;
            match (fails, result) {
                (true, Err(error)) => assert!(
                    matches!(patch_error(&error), PatchError::RuleUnsupported { .. }),
                    "{mode}: {error:?}"
                ),
                (false, Ok(entries)) => assert!(!has(&entries, "CA_BUNDLE"), "{mode}"),
                (_, other) => panic!("{mode}: unexpected {other:?}"),
            }
        }
        let _ = CA_RULE_DOC;
    }
}

/// The vendor lane's patch set: resolved before keys exist, projected once they do.
#[cfg(test)]
mod vendor_patch_tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use tempfile::TempDir;

    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};
    use ocx_package::install_info::InstallInfo;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::visibility::Visibility;
    use ocx_package::resolved_package::{ResolvedDependency, ResolvedPackage};
    use ocx_store::file_structure::{PackageDir, PackageKey, VendorLayout};

    use crate::error::PackageErrorKind;

    use super::{
        composer,
        phase4_spec_tests::{seed_companion_pin, seed_global_descriptor_rules, seed_package_with_metadata, sha256},
        phase5a_spec_tests::{make_manager, test_patch_config},
    };
    use crate::PackageManager;

    const REGISTRY: &str = "example.com";
    const PATCH_REGISTRY: &str = "patches.example.com";

    fn platform() -> ocx_oci::Platform {
        ocx_oci::Platform::host_or_any()
    }

    fn pinned(repo: &str, hex: char) -> PinnedPackageRef {
        PinnedPackageRef::try_from(PackageRef::new_registry(repo, REGISTRY).clone_with_digest(sha256(hex))).unwrap()
    }

    fn keys_of(digests: impl IntoIterator<Item = Digest>) -> BTreeMap<Digest, PackageKey> {
        let digests: Vec<Digest> = digests.into_iter().collect();
        VendorLayout::package_keys(&digests).expect("the fixture digests share no key")
    }

    /// Keys over the roots and their closures `closure`, as the selection computes them.
    fn base_keys(roots: &[Arc<InstallInfo>], closure: &[&PinnedPackageRef]) -> BTreeMap<Digest, PackageKey> {
        keys_of(
            roots
                .iter()
                .map(|root| root.identifier().digest())
                .chain(closure.iter().map(|package| package.digest())),
        )
    }

    /// Keys over the roots plus every package the patch set adds, the one deduplicated set.
    fn all_keys(
        roots: &[Arc<InstallInfo>],
        closure: &[&PinnedPackageRef],
        set: &composer::VendorPatchSet,
    ) -> BTreeMap<Digest, PackageKey> {
        let digests: BTreeSet<Digest> = base_keys(roots, closure).into_keys().chain(set.digests()).collect();
        keys_of(digests)
    }

    /// An installed root whose closure is `resolved`, named `name` at `example.com`.
    fn seed_root(manager: &PackageManager, name: &str, hex: char, resolved: ResolvedPackage) -> Arc<InstallInfo> {
        let id = pinned(name, hex);
        let metadata = serde_json::json!({ "type": "bundle", "version": 1 });
        seed_package_with_metadata(&manager.file_structure().packages, &id, &resolved, &metadata);
        let dir = manager.file_structure().packages.path(&id);
        Arc::new(InstallInfo::new(
            id,
            serde_json::from_value(metadata).unwrap(),
            resolved,
            PackageDir { dir },
        ))
    }

    /// An installed companion `name` with `env`, its closure `resolved`, pinned at its `latest` tag.
    fn seed_companion(
        manager: &PackageManager,
        name: &str,
        hex: char,
        resolved: &ResolvedPackage,
        env: serde_json::Value,
    ) -> PackageRef {
        let digest = sha256(hex);
        let tag_id = PackageRef::new_registry(name, PATCH_REGISTRY).clone_with_tag("latest");
        let id = PinnedPackageRef::try_from(tag_id.clone_with_digest(digest.clone())).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &id,
            resolved,
            &serde_json::json!({ "type": "bundle", "version": 1, "env": env }),
        );
        seed_companion_pin(manager.file_structure(), &tag_id, &digest);
        tag_id
    }

    fn constant(key: &str, value: &str) -> serde_json::Value {
        serde_json::json!({ "key": key, "type": "constant", "value": value, "visibility": "interface" })
    }

    fn reaching(dependency: &PinnedPackageRef) -> ResolvedPackage {
        ResolvedPackage {
            dependencies: vec![ResolvedDependency {
                identifier: dependency.clone(),
                visibility: Visibility::PUBLIC,
            }],
        }
    }

    fn seed_dependency(manager: &PackageManager, name: &str, hex: char, var: &str) -> PinnedPackageRef {
        let id = pinned(name, hex);
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &id,
            &ResolvedPackage::new(),
            &serde_json::json!({ "type": "bundle", "version": 1, "env": [constant(var, name)] }),
        );
        id
    }

    fn pairs(rows: &[Entry]) -> Vec<(&str, &str)> {
        rows.iter().map(|row| (row.key.as_str(), row.value.as_str())).collect()
    }

    /// The companion rows follow the base rows in admitted order whatever the rule order, carry the author's
    /// templates and the declaring package, and a companion two packages matched is projected once.
    ///
    /// Rule order names `rootb` first; admitted order is `roota`, `rootb`.
    #[tokio::test(flavor = "multi_thread")]
    async fn companion_rows_follow_admitted_order_with_vendor_values_and_one_projection_per_companion() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let roots = [
            seed_root(&manager, "roota", 'a', ResolvedPackage::new()),
            seed_root(&manager, "rootb", 'b', ResolvedPackage::new()),
        ];
        let for_a = seed_companion(
            &manager,
            "for-a",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([
                { "key": "PATH", "type": "path", "required": true, "value": "${installPath}/bin", "visibility": "interface" },
                constant("OCX_COMPANION", "reserved"),
            ]),
        );
        let for_b = seed_companion(
            &manager,
            "for-b",
            'd',
            &ResolvedPackage::new(),
            serde_json::json!([constant("B_VAR", "b")]),
        );
        let shared = seed_companion(
            &manager,
            "shared",
            'e',
            &ResolvedPackage::new(),
            serde_json::json!([constant("SHARED_VAR", "s")]),
        );
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([
                { "match": "example.com/rootb", "packages": [for_b.to_string(), shared.to_string()] },
                { "match": "example.com/roota", "packages": [for_a.to_string(), shared.to_string()] },
            ]),
        )
        .await;

        let set = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await
            .unwrap();
        let keys = all_keys(&roots, &[], &set);
        let plain = manager.compose_vendor(&roots, keys.clone(), None).await.unwrap();
        let patched = manager.compose_vendor(&roots, keys, Some(&set)).await.unwrap();

        assert_eq!(set.companions().len(), 3, "the shared companion is one companion");
        let shared_companion = set
            .companions()
            .iter()
            .find(|companion| companion.install.identifier().strip_advisory().repository() == "shared")
            .unwrap();
        assert_eq!(
            shared_companion.matched,
            [roots[0].identifier().clone(), roots[1].identifier().clone()]
        );
        assert_eq!(pairs(&patched.rows), pairs(&plain.rows), "the base rows do not move");
        assert!(plain.overlay_rows.is_empty() && plain.companions.is_empty());
        // `OCX_COMPANION` is reserved and absent; the shared companion's rows sit under the first base.
        assert_eq!(
            pairs(&patched.overlay_rows),
            [("PATH", "${installPath}/bin"), ("SHARED_VAR", "s"), ("B_VAR", "b")]
        );
        assert_eq!(patched.overlay_provenance.len(), patched.overlay_rows.len());
        for (row, provenance) in patched.overlay_rows.iter().zip(&patched.overlay_provenance) {
            assert_eq!(row.package.as_ref(), Some(&provenance.pinned), "{row:?}");
        }
        assert_eq!(patched.overlay_provenance[0].rule_match, "example.com/roota");
        assert_eq!(patched.companions.len(), 3);
    }

    /// A package of a companion's closure that the base closure holds is one digest of the key set, and its row is
    /// the base's: the overlay does not repeat it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_closure_package_shared_with_the_base_is_one_digest_and_one_row() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let shared = seed_dependency(&manager, "shareddep", 'd', "SHARED_VAR");
        let root = seed_root(&manager, "rootpkg", 'r', reaching(&shared));
        let roots = [root];
        let companion = seed_companion(
            &manager,
            "ca-bundle",
            'c',
            &reaching(&shared),
            serde_json::json!([constant("COMPANION_VAR", "c")]),
        );
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [companion.to_string()] }]),
        )
        .await;

        let set = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[&shared]), &BTreeSet::new(), &platform())
            .await
            .unwrap();
        assert_eq!(set.companions()[0].closure, std::slice::from_ref(&shared));
        let digests: BTreeSet<Digest> = set
            .digests()
            .chain([roots[0].identifier().digest(), shared.digest()])
            .collect();
        assert_eq!(digests.len(), 3, "root, companion, shared dependency: {digests:?}");

        let patched = manager
            .compose_vendor(&roots, all_keys(&roots, &[], &set), Some(&set))
            .await
            .unwrap();
        let all: Vec<&str> = patched
            .rows
            .iter()
            .chain(&patched.overlay_rows)
            .map(|row| row.key.as_str())
            .collect();
        assert_eq!(all.iter().filter(|key| **key == "SHARED_VAR").count(), 1, "{all:?}");
        assert_eq!(
            patched
                .overlay_rows
                .iter()
                .map(|row| row.key.as_str())
                .collect::<Vec<_>>(),
            ["COMPANION_VAR"]
        );
    }

    /// A companion's dependency the base lacks is a package of the key set, with a row of its own in the overlay.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_companion_dependency_the_base_lacks_is_a_key_and_a_row() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let extra = seed_dependency(&manager, "extradep", 'f', "EXTRA_VAR");
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let companion = seed_companion(
            &manager,
            "ca-bundle",
            'c',
            &reaching(&extra),
            serde_json::json!([constant("COMPANION_VAR", "c")]),
        );
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [companion.to_string()] }]),
        )
        .await;

        let set = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await
            .unwrap();
        let keys = all_keys(&roots, &[], &set);
        assert!(keys.contains_key(&extra.digest()), "the dependency is keyed: {keys:?}");

        let patched = manager.compose_vendor(&roots, keys, Some(&set)).await.unwrap();
        let owners: Vec<(&str, Option<&PinnedPackageRef>)> = patched
            .overlay_rows
            .iter()
            .map(|row| (row.key.as_str(), row.package.as_ref()))
            .collect();
        assert_eq!(
            owners.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            ["EXTRA_VAR", "COMPANION_VAR"]
        );
        assert_eq!(
            owners[0].1.map(PinnedPackageRef::strip_advisory),
            Some(extra.strip_advisory())
        );
    }

    /// A key set that omits what the patch set adds is a defect, never answered with a digest path.
    #[tokio::test(flavor = "multi_thread")]
    async fn projecting_without_keys_for_the_companions_fails() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let companion = seed_companion(
            &manager,
            "ca-bundle",
            'c',
            &ResolvedPackage::new(),
            serde_json::json!([constant("COMPANION_VAR", "c")]),
        );
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [companion.to_string()] }]),
        )
        .await;
        let set = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await
            .unwrap();

        let error = manager
            .compose_vendor(&roots, base_keys(&roots, &[]), Some(&set))
            .await
            .unwrap_err();
        assert!(format!("{error:?}").contains("InternalPathInvalid"), "{error:?}");
    }

    /// The project's opt-out leaves a package unpatched; a system-required patch overrides it.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_opt_out_set_is_honoured_and_a_system_required_patch_overrides_it() {
        for (system_required, patched) in [(false, false), (true, true)] {
            let dir = TempDir::new().unwrap();
            let mut config = test_patch_config();
            config.system_required = system_required;
            let manager = make_manager(&dir).with_patches(Some(config.clone()));
            let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
            let companion = seed_companion(
                &manager,
                "ca-bundle",
                'c',
                &ResolvedPackage::new(),
                serde_json::json!([constant("COMPANION_VAR", "c")]),
            );
            seed_global_descriptor_rules(
                &manager,
                &config,
                serde_json::json!([{ "match": "example.com/rootpkg", "packages": [companion.to_string()] }]),
            )
            .await;
            let opted_out: BTreeSet<String> = ["example.com/rootpkg".to_owned()].into();

            let set = manager
                .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &opted_out, &platform())
                .await
                .unwrap();

            assert_eq!(
                !set.companions().is_empty(),
                patched,
                "system_required={system_required}"
            );
        }
    }

    /// An active snapshot decides alone, as under `ocx exec`: the digest it pins is the companion that composes,
    /// not the one the record names.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_active_snapshot_pins_the_companion_the_set_installs() {
        use super::phase5a_spec_tests::seed_global_descriptor_with_companion;
        use crate::patch::snapshot::{PatchSnapshot, SnapshotVersion};

        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let companion = seed_companion(
            &manager,
            "ca-bundle",
            'a',
            &ResolvedPackage::new(),
            serde_json::json!([constant("SNAP_VAR", "live")]),
        );
        let snapshot_digest = sha256('b');
        let snapshot_id = PinnedPackageRef::try_from(companion.clone_with_digest(snapshot_digest.clone())).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &snapshot_id,
            &ResolvedPackage::new(),
            &serde_json::json!({ "type": "bundle", "version": 1, "env": [constant("SNAP_VAR", "frozen")] }),
        );
        let (global_manifest, _) = seed_global_descriptor_with_companion(&dir, &config, &companion).await;
        let snapshot = PatchSnapshot {
            version: SnapshotVersion::CURRENT,
            companions: BTreeMap::from([(
                crate::patch::snapshot::companion_key(&companion),
                snapshot_digest.clone(),
            )]),
            descriptors: BTreeMap::from([(
                super::descriptor_source_key(&super::super::patch_discovery::global_descriptor_id(&config)),
                global_manifest,
            )]),
        };
        let frozen = make_manager(&dir)
            .with_patches(Some(config))
            .with_patch_snapshot(Some(snapshot));
        let roots = [seed_root(&frozen, "rootpkg", 'r', ResolvedPackage::new())];

        let set = frozen
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await
            .unwrap();
        let patched = frozen
            .compose_vendor(&roots, all_keys(&roots, &[], &set), Some(&set))
            .await
            .unwrap();

        assert_eq!(set.companions()[0].install.identifier().digest(), snapshot_digest);
        assert_eq!(pairs(&patched.overlay_rows), [("SNAP_VAR", "frozen")]);
    }

    /// No patch configuration, no companion: the set is empty and the composition is the unpatched one.
    #[tokio::test(flavor = "multi_thread")]
    async fn without_patch_configuration_the_set_is_empty() {
        let dir = TempDir::new().unwrap();
        let manager = make_manager(&dir);
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let set = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await
            .unwrap();
        assert!(set.companions().is_empty());
        assert_eq!(set.digests().count(), 0);
        let patched = manager
            .compose_vendor(&roots, base_keys(&roots, &[]), Some(&set))
            .await
            .unwrap();
        assert!(patched.overlay_rows.is_empty() && patched.companions.is_empty());
    }

    /// The patch set is built for the platform the request names. The companion ships one build, for a platform no
    /// supported host runs on, so a host-platform lookup would find none and fail the required companion.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_set_is_built_for_the_requested_platform_not_the_host() {
        let dir = TempDir::new().unwrap();
        let mut config = test_patch_config();
        config.required = true;
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let tag_id = PackageRef::new_registry("ca-bundle", PATCH_REGISTRY).clone_with_tag("latest");
        let leaf = PinnedPackageRef::try_from(tag_id.clone_with_digest(sha256('b'))).unwrap();
        seed_package_with_metadata(
            &manager.file_structure().packages,
            &leaf,
            &ResolvedPackage::new(),
            &serde_json::json!({ "type": "bundle", "version": 1, "env": [constant("COMPANION_VAR", "c")] }),
        );
        let index = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{}","size":1,"platform":{{"os":"windows","architecture":"arm64"}}}}]}}"#,
            leaf.digest()
        );
        let top = ocx_oci::Algorithm::Sha256.hash(index.as_bytes());
        manager
            .file_structure()
            .blobs
            .write_blob(PATCH_REGISTRY, &top, index.as_bytes())
            .await
            .unwrap();
        seed_companion_pin(manager.file_structure(), &tag_id, &top);
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [tag_id.to_string()] }]),
        )
        .await;

        let built = manager
            .resolve_vendor_patches(
                &roots,
                base_keys(&roots, &[]),
                &BTreeSet::new(),
                &"windows/arm64".parse().unwrap(),
            )
            .await
            .unwrap();
        let other = manager
            .resolve_vendor_patches(
                &roots,
                base_keys(&roots, &[]),
                &BTreeSet::new(),
                &"linux/amd64".parse().unwrap(),
            )
            .await;

        assert_eq!(built.companions()[0].install.identifier().digest(), leaf.digest());
        assert!(matches!(other, Err(crate::Error::ResolveFailed(_))), "{other:?}");
    }

    // ── Posture: under the vendor posture nothing is skipped ──

    /// The `RequiredCompanionFailed` a failed set carries, as its cause.
    fn failed_companion(error: &crate::Error) -> &PackageErrorKind {
        let crate::Error::ResolveFailed(package_errors) = error else {
            panic!("expected a package failure, got {error:?}");
        };
        package_errors
            .iter()
            .find_map(|package_error| match &package_error.kind {
                PackageErrorKind::RequiredCompanionFailed { source, .. } => Some(source.as_ref()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected a required companion failure, got {error:?}"))
    }

    fn is_policy_blocked(kind: &PackageErrorKind) -> bool {
        use ocx_exit::ClassifyExitCode;
        matches!(
            kind,
            PackageErrorKind::PatchDiscovery(blocked)
                if matches!(blocked, crate::patch::PatchError::PolicyBlocked { .. })
                    && blocked.classify() == Some(ocx_exit::ExitCode::PolicyBlocked)
        )
    }

    /// A rule that cannot be evaluated is an error in every `mode` under the vendor posture. `ocx exec` skips it for
    /// `required` and `optional`: `mode_decides_what_an_unknown_condition_does` holds that side.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_rule_that_cannot_be_evaluated_fails_a_vendor_run_in_every_mode() {
        use super::super::patch_discovery::v2_fixtures as fixtures;
        for mode in ["strict", "required", "optional"] {
            let dir = TempDir::new().unwrap();
            let manager = fixtures::manager(&dir);
            let companion = fixtures::companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
            let document = format!(
                "api = 1\n[[rule]]\nname = \"future\"\nmode = \"{mode}\"\npackages = [\"{companion}\"]\n[[rule.when]]\non = \"package:identifier\"\nmatch = \"semantic\"\nvalues = \"x\"\n"
            );
            let (source, _) = fixtures::seed_rule_set(&manager, &fixtures::rule_set_repo("org"), &document).await;
            let manager = manager.with_patch_v2(Some(fixtures::v2(vec![source])));
            let roots = [fixtures::base(&manager, "temurin", None)];

            let error = manager
                .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &fixtures::platform())
                .await
                .unwrap_err();

            assert!(
                matches!(
                    &error,
                    crate::Error::Patch(patch) if matches!(**patch, crate::patch::PatchError::RuleUnsupported { .. })
                ),
                "{mode}: {error:?}"
            );
        }
    }

    /// A matched rule whose companion is not installed or pinned is an error in every `mode` under the vendor
    /// posture, with the cause of the failed fetch (offline: policy blocked, 81). `ocx exec` skips it for `optional`.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_matched_rule_whose_companion_is_unavailable_fails_a_vendor_run_in_every_mode() {
        use super::super::patch_discovery::v2_fixtures as fixtures;
        for mode in ["strict", "required", "optional"] {
            let dir = TempDir::new().unwrap();
            let manager = fixtures::manager(&dir);
            let ghost = PackageRef::new_registry("ghost", PATCH_REGISTRY).clone_with_tag("1");
            let document = format!(
                "api = 1\n[[rule]]\nname = \"ghost\"\nmode = \"{mode}\"\npackages = [\"{ghost}\"]\n[[rule.when]]\non = \"package:identifier\"\nmatch = \"glob\"\nvalues = \"*/temurin\"\n"
            );
            let (source, _) = fixtures::seed_rule_set(&manager, &fixtures::rule_set_repo("org"), &document).await;
            let manager = manager.with_patch_v2(Some(fixtures::v2(vec![source])));
            let roots = [fixtures::base(&manager, "temurin", None)];

            let exec = manager
                .resolve_env(&roots, false, super::EnvScope::package_tier(), &fixtures::platform())
                .await;
            let vendor = manager
                .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &fixtures::platform())
                .await;

            assert_eq!(exec.is_ok(), mode == "optional", "{mode}: exec {exec:?}");
            let error = vendor.expect_err(mode);
            assert!(is_policy_blocked(failed_companion(&error)), "{mode}: {error:?}");
        }
    }

    /// The same in the descriptor world, whose optional tier (`required = false`) `ocx exec` skips.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_descriptor_companion_that_is_unavailable_fails_a_vendor_run_under_an_optional_tier() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let ghost = PackageRef::new_registry("ghost", PATCH_REGISTRY).clone_with_tag("latest");
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [ghost.to_string()] }]),
        )
        .await;

        let exec = manager
            .resolve_env(&roots, false, super::EnvScope::package_tier(), &platform())
            .await;
        let vendor = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await;

        assert!(exec.is_ok(), "ocx exec skips an optional companion: {exec:?}");
        assert!(is_policy_blocked(failed_companion(&vendor.unwrap_err())));
    }

    /// An unreadable global descriptor under an optional tier is a warning under `ocx exec` and an error here.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_corrupt_descriptor_fails_a_vendor_run_under_an_optional_tier() {
        use super::super::patch_discovery::{PatchTagMap, global_descriptor_id, stamp_beside};
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let roots = [seed_root(&manager, "rootpkg", 'r', ResolvedPackage::new())];
        let global_id = global_descriptor_id(&config);
        let manifest_digest = ocx_oci::Algorithm::Sha256.hash(b"the manifest these bytes are not");
        let blob = manager.file_structure().blobs.data(PATCH_REGISTRY, &manifest_digest);
        std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
        std::fs::write(&blob, b"garbage").unwrap();
        let record = manager.file_structure().patch_descriptor_path(&global_id);
        PatchTagMap::write_has_descriptor(&record, &manifest_digest.to_string(), &stamp_beside(&record))
            .await
            .unwrap();

        let exec = manager
            .resolve_env(&roots, false, super::EnvScope::package_tier(), &platform())
            .await;
        let vendor = manager
            .resolve_vendor_patches(&roots, base_keys(&roots, &[]), &BTreeSet::new(), &platform())
            .await;

        assert!(exec.is_ok(), "ocx exec warns and skips: {exec:?}");
        assert!(vendor.is_err(), "a vendor run does not");
    }

    /// An optional companion whose closure reaches another digest of a base repository is skipped by `ocx exec`
    /// (`an_optional_companion_reaching_another_digest_of_a_base_repository_is_skipped`) and fails a vendor run.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_optional_companion_that_conflicts_with_the_base_fails_a_vendor_run() {
        let dir = TempDir::new().unwrap();
        let config = test_patch_config();
        let manager = make_manager(&dir).with_patches(Some(config.clone()));
        let base_dependency = seed_dependency(&manager, "shareddep", 'd', "BASE_DEP");
        let other_dependency = seed_dependency(&manager, "shareddep", 'e', "OTHER_DEP");
        let roots = [seed_root(&manager, "rootpkg", 'r', reaching(&base_dependency))];
        let companion = seed_companion(
            &manager,
            "ca-bundle",
            'c',
            &reaching(&other_dependency),
            serde_json::json!([constant("COMPANION_VAR", "c")]),
        );
        seed_global_descriptor_rules(
            &manager,
            &config,
            serde_json::json!([{ "match": "example.com/rootpkg", "packages": [companion.to_string()] }]),
        )
        .await;

        let error = manager
            .resolve_vendor_patches(
                &roots,
                base_keys(&roots, &[&base_dependency]),
                &BTreeSet::new(),
                &platform(),
            )
            .await
            .unwrap_err();

        assert!(
            matches!(
                failed_companion(&error),
                PackageErrorKind::Internal(crate::Error::Dependency(crate::error::DependencyError::Conflict { .. }))
            ),
            "{error:?}"
        );
    }
}
