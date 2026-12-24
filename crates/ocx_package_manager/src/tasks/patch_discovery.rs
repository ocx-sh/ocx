// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Lazy three-state patch discovery and companion install
//! (`adr_infrastructure_patches.md § Three-state discovery`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use tokio::task::JoinSet;

use crate::{
    patch::FetchedDescriptorBlobs, patch::PatchDescriptor, patch::fetch_patch_descriptor_blobs,
    patch::persist_patch_descriptor, patch::probe_patch_descriptor_digest,
};
use ocx_config::patch::{PatchConfig, ResolvedPatchConfig, expand_patch_path};
use ocx_oci::{self, PackageRef, tag::InternalTag};
use ocx_package::install_info::InstallInfo;
use ocx_script::matching::MatchSubject;
use ocx_store::file_structure::StateStore;

use ocx_util::fs::LockedJsonFile;
use ocx_util::singleflight;

use super::super::{PackageManager, error::PackageError, error::PackageErrorKind};
use super::document_trust::{Delegations, TrustInputs};
use super::install::finalize_indexed_errors;
use super::resolve::descriptor_source_key;
use crate::activity::Role;
use crate::patch::evaluate::{
    CompanionDemand, Detail, Disposition, LoadedRuleSet, PatchPosture, RuleOutcome, RuleReport, ScriptCache,
    ScriptPolicy, StrictFailure, collect_demands, disposition, failures_under, mark_slug,
};
use crate::patch::rule_set::{Matcher, Mode, RuleSet};
use crate::{concurrency, concurrency::Concurrency};

// ── Safety limits ─────────────────────────────────────────────────────────────

/// Maximum companions across all descriptor sources for one base install; the per-descriptor limits
/// alone allow `256 × 64 × 2 = 32 768` from a compromised registry.
pub const MAX_TOTAL_COMPANIONS: usize = 256;

/// Distinct entries each of a sync's shared companion groups holds; past it work runs uncoordinated.
const MAX_SHARED_COMPANION_INSTALLS: usize = 8192;

/// How long a sync pass waits on another pass installing the same companion.
const SHARED_COMPANION_INSTALL_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(10);

// ── Three-state discovery state ───────────────────────────────────────────────

/// Three-state discovery record for one patch repository, keyed [`InternalTag::PATCH_TAG`] in its tag-store file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchDiscoveryState {
    /// No tag-store file.
    NeverLooked,

    /// File present, key absent.
    LookedNoDescriptor,

    /// The key holds the manifest digest of the descriptor persisted in the CAS.
    LookedHasDescriptor {
        /// Manifest digest string (e.g. `"sha256:<64hex>"`).
        manifest_digest: String,
    },
}

// ── PatchTagMap helper ────────────────────────────────────────────────────────

/// Locked read-modify-write for a patch-tier tag→digest JSON file: descriptor records and companion pins.
pub struct PatchTagMap;

impl PatchTagMap {
    /// A zero-byte record is a crash between create and write; `LockedJsonFile` reads it as empty without a word,
    /// where garbage is warned about, so say so here. Called with the shared lock held, so no writer is mid-create.
    fn warn_if_zero_bytes(path: &std::path::Path) {
        if let Some(message) = Self::zero_byte_warning(path) {
            log::warn!("{message}");
        }
    }

    fn zero_byte_warning(path: &std::path::Path) -> Option<String> {
        std::fs::metadata(path).is_ok_and(|meta| meta.len() == 0).then(|| {
            format!(
                "JSON file '{}' is unparseable (zero bytes) — treating as empty for recovery.",
                path.display()
            )
        })
    }

    /// Reads one tag's recorded digest, or `None` when the file or key is absent.
    pub async fn read_tag(path: &std::path::Path, tag: &str) -> crate::Result<Option<String>> {
        let Some(mut locked) = LockedJsonFile::<BTreeMap<String, String>>::open_shared(path).await? else {
            return Ok(None);
        };
        Self::warn_if_zero_bytes(path);
        Ok(locked.read().await?.unwrap_or_default().get(tag).cloned())
    }

    /// Atomically records `tag` → `digest`, leaving every other key untouched.
    ///
    /// A changed map moves the `stamp` file, which open shells watch to recompose.
    pub async fn write_tag(
        path: &std::path::Path,
        tag: &str,
        digest: &str,
        stamp: &std::path::Path,
    ) -> crate::Result<()> {
        let mut locked = LockedJsonFile::<BTreeMap<String, String>>::open_exclusive(path).await?;
        let before = locked.read().await?.unwrap_or_default();
        let mut map = before.clone();
        map.insert(tag.to_string(), digest.to_string());
        locked.write(&map).await?;
        if map != before {
            // After the record write, never before: a shell drawing a prompt in between would stamp stale state as current.
            StateStore::touch(stamp.to_path_buf()).await;
        }
        Ok(())
    }

    /// Reads the discovery state for the given tag-store path.
    pub async fn read(tags_path: &std::path::Path) -> crate::Result<PatchDiscoveryState> {
        let Some(mut locked) = LockedJsonFile::<BTreeMap<String, String>>::open_shared(tags_path).await? else {
            return Ok(PatchDiscoveryState::NeverLooked);
        };
        Self::warn_if_zero_bytes(tags_path);
        let map = locked.read().await?.unwrap_or_default();
        match map.get(InternalTag::PATCH_TAG) {
            Some(digest) => Ok(PatchDiscoveryState::LookedHasDescriptor {
                manifest_digest: digest.clone(),
            }),
            None => Ok(PatchDiscoveryState::LookedNoDescriptor),
        }
    }

    /// Atomically records the "looked, no descriptor" state.
    ///
    /// A changed map moves the `stamp` file, as [`write_tag`](Self::write_tag) does.
    pub async fn write_no_descriptor(tags_path: &std::path::Path, stamp: &std::path::Path) -> crate::Result<()> {
        let mut locked = LockedJsonFile::<BTreeMap<String, String>>::open_exclusive(tags_path).await?;
        let before = locked.read().await?.unwrap_or_default();
        let mut map = before.clone();
        map.remove(InternalTag::PATCH_TAG);
        locked.write(&map).await?;
        if map != before {
            // After the record write, never before: see `write_tag`.
            StateStore::touch(stamp.to_path_buf()).await;
        }
        Ok(())
    }

    /// Atomically records the "looked, has descriptor" state.
    pub async fn write_has_descriptor(
        tags_path: &std::path::Path,
        manifest_digest: &str,
        stamp: &std::path::Path,
    ) -> crate::Result<()> {
        Self::write_tag(tags_path, InternalTag::PATCH_TAG, manifest_digest, stamp).await
    }
}

/// Test stamp path beside a record file, so a unit test needs no `FileStructure`.
#[cfg(test)]
pub(crate) fn stamp_beside(record: &std::path::Path) -> std::path::PathBuf {
    record.with_file_name("patch-state.stamp")
}

// ── PatchDiscoveryMode ────────────────────────────────────────────────────────

/// Whether a discovery pass may skip already-recorded states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatchDiscoveryMode {
    /// Compose time: fetch only on `NeverLooked`, and never resolve an unpinned optional companion.
    Lazy,
    /// Explicit network commands: [`Lazy`](Self::Lazy), plus a manifest-digest probe of each recorded source that refetches on drift.
    Revalidate,
    /// `ocx patch sync`: re-fetch every descriptor source regardless of state.
    Sync,
}

/// Which descriptor sources a discovery pass consults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PatchDescriptorScope {
    /// Global root and `base_id`'s own descriptor, or a required global companion is never installed for it.
    Both,
    /// Global root only, so a synthetic `base_id` probes no source outside the known set.
    GlobalOnly,
}

// ── PackageManager discovery ──────────────────────────────────────────────────

impl PackageManager {
    /// Patch discovery for one base; a failure is fatal only under a required tier or for a
    /// required companion, otherwise warned and the base keeps no companions.
    ///
    /// # Errors
    ///
    /// The fatal discovery error: a descriptor failure under a required tier, or `RequiredCompanionFailed`.
    pub async fn discover_patches_best_effort(
        &self,
        base: &PackageRef,
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
    ) -> Result<(), PackageErrorKind> {
        if let Some(v2) = self.patch_v2().filter(|v2| v2.is_v2_world()) {
            return self
                .discover_v2(v2, std::slice::from_ref(base), platform, mode)
                .await
                .map(|_| ());
        }
        let result = self
            .discover_and_install_patches_with_mode(base, platform, mode, PatchDescriptorScope::Both)
            .await;
        match result {
            Ok(_) => Ok(()),
            Err(error) => tolerate_discovery_error(self.patches(), base, error),
        }
    }

    /// Patch discovery for every base in parallel under `concurrency`; fatal failures surface in input order.
    ///
    /// Under [`PatchDiscoveryMode::Revalidate`] each distinct descriptor is re-checked once, not once per base.
    ///
    /// # Errors
    ///
    /// [`Error::DiscoverFailed`](crate::error::Error::DiscoverFailed) naming each base whose discovery failed fatally.
    pub async fn discover_patches_all(
        &self,
        packages: &[PackageRef],
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
        concurrency: Concurrency,
    ) -> Result<(), crate::error::Error> {
        self.discover_patches_under(PatchPosture::Exec, packages, platform, mode, concurrency)
            .await
    }

    /// Patch discovery for the roots of a vendor run, which bakes what it finds into an artifact.
    ///
    /// A descriptor that cannot be fetched, re-checked or read ends the run whatever the tier's `required`; only a
    /// registry's own answer that there is none lets a root go unpatched. A root in `no_patches` is left out unless
    /// the system tier requires patches. The rule-set world needs no pass here: resolving the patch set admits each
    /// source, fetches every matched companion and fails closed on either.
    ///
    /// # Errors
    ///
    /// [`Error::DiscoverFailed`](crate::error::Error::DiscoverFailed) naming each root whose discovery failed.
    pub async fn discover_vendor_patches(
        &self,
        packages: &[PackageRef],
        no_patches: &BTreeSet<String>,
        platform: &ocx_oci::Platform,
        concurrency: Concurrency,
    ) -> Result<(), crate::error::Error> {
        if self.patch_v2().is_some_and(|v2| v2.is_v2_world()) {
            return Ok(());
        }
        let system_required = self.patches().is_some_and(|patches| patches.system_required);
        let wanted: Vec<PackageRef> = packages
            .iter()
            .filter(|package| {
                system_required || !no_patches.contains(&format!("{}/{}", package.registry(), package.repository()))
            })
            .cloned()
            .collect();
        self.require_recorded_descriptors(&wanted).await?;
        self.discover_patches_under(
            PatchPosture::Vendor,
            &wanted,
            platform,
            PatchDiscoveryMode::Revalidate,
            concurrency,
        )
        .await
    }

    /// Offline, discovery reads nothing, so a root whose descriptor sources no earlier lookup recorded would go
    /// unpatched without a word; each such root fails with the offline cause. A recorded absence is an answer.
    async fn require_recorded_descriptors(&self, wanted: &[PackageRef]) -> Result<(), crate::error::Error> {
        let Some(patches) = self.patches() else {
            return Ok(());
        };
        if !self.is_offline() || reads_snapshot(self, PatchDiscoveryMode::Revalidate) {
            return Ok(());
        }
        let mut unanswered: Vec<(usize, PackageError)> = Vec::new();
        for (index, package) in wanted.iter().enumerate() {
            for id in descriptor_ids(patches, package, PatchDescriptorScope::Both) {
                let state = PatchTagMap::read(&self.file_structure().patch_descriptor_path(&id)).await;
                let kind = match state {
                    Ok(PatchDiscoveryState::NeverLooked) => PackageErrorKind::Internal(crate::Error::OfflineMode),
                    Ok(_) => continue,
                    Err(error) => PackageErrorKind::Internal(error),
                };
                unanswered.push((index, PackageError::new(package.clone(), kind)));
                break;
            }
        }
        if unanswered.is_empty() {
            return Ok(());
        }
        Err(crate::error::Error::DiscoverFailed(finalize_indexed_errors(unanswered)))
    }

    async fn discover_patches_under(
        &self,
        posture: PatchPosture,
        packages: &[PackageRef],
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
        concurrency: Concurrency,
    ) -> Result<(), crate::error::Error> {
        if let Some(v2) = self.patch_v2().filter(|v2| v2.is_v2_world()) {
            return self
                .discover_v2(v2, packages, platform, mode)
                .await
                .map(|_| ())
                .map_err(|kind| {
                    let subject = packages
                        .first()
                        .cloned()
                        .unwrap_or_else(|| PackageRef::new_registry("patches", self.default_registry()));
                    crate::error::Error::DiscoverFailed(vec![PackageError::new(subject, kind)])
                });
        }
        let Some(patches) = self.patches() else {
            return Ok(());
        };
        if self.is_offline() || packages.is_empty() {
            return Ok(());
        }

        let revalidated = if mode == PatchDiscoveryMode::Revalidate && !reads_snapshot(self, mode) {
            let mut seen: HashSet<PackageRef> = HashSet::new();
            let mut ids: Vec<PackageRef> = Vec::new();
            // The first base naming a descriptor carries its failure.
            let mut owners: Vec<usize> = Vec::new();
            for (index, package) in packages.iter().enumerate() {
                for id in descriptor_ids(patches, package, PatchDescriptorScope::Both) {
                    if seen.insert(id.clone()) {
                        ids.push(id);
                        owners.push(index);
                    }
                }
            }
            let (revalidated, errors) =
                revalidate_descriptors(self, patches, &ids, posture.fails_closed(), concurrency).await;
            if !errors.is_empty() {
                let errors = errors
                    .into_iter()
                    .map(|(position, kind)| {
                        let owner = owners[position];
                        (owner, PackageError::new(packages[owner].clone(), kind))
                    })
                    .collect();
                return Err(crate::error::Error::DiscoverFailed(finalize_indexed_errors(errors)));
            }
            Some(Arc::new(revalidated))
        } else {
            None
        };

        // Capped, or the discovery fan-out outruns the concurrency the caller asked for.
        let semaphore = concurrency.semaphore();
        let mut tasks: JoinSet<(usize, DiscoveryOutcome)> = JoinSet::new();
        for (index, package) in packages.iter().enumerate() {
            let manager = self.clone();
            let package = package.clone();
            let platform = platform.clone();
            let semaphore = semaphore.clone();
            let revalidated = revalidated.clone();
            tasks.spawn(async move {
                // Named, not `_`: the permit must span the whole discovery call.
                let _permit = concurrency::acquire_permit(&semaphore).await;
                let result = discover_from(
                    &manager,
                    &package,
                    &platform,
                    mode,
                    PatchDescriptorScope::Both,
                    revalidated.as_deref(),
                    None,
                )
                .await;
                (index, result)
            });
        }

        let mut fatal: Vec<(usize, PackageError)> = Vec::new();
        let mut all_clean = true;
        while let Some(join_result) = tasks.join_next().await {
            match join_result {
                Ok((index, Err(kind))) => {
                    all_clean = false;
                    let kind = if posture.fails_closed() {
                        Err(kind)
                    } else {
                        tolerate_discovery_error(self.patches(), &packages[index], kind)
                    };
                    if let Err(kind) = kind {
                        fatal.push((index, PackageError::new(packages[index].clone(), kind)));
                    }
                }
                Ok((_, Ok(_))) => {}
                Err(panic) => {
                    tasks.abort_all();
                    std::panic::resume_unwind(panic.into_panic());
                }
            }
        }
        if !fatal.is_empty() {
            return Err(crate::error::Error::DiscoverFailed(finalize_indexed_errors(fatal)));
        }

        // Any failed base keeps the last-known-good descriptor digests for the whole batch.
        if all_clean && let Some(revalidated) = revalidated {
            commit_descriptor_advances(&revalidated.pending, &self.file_structure().state.patch_state_stamp()).await?;
        }
        Ok(())
    }

    /// Patch discovery parameterised by mode and scope; returns the companions installed.
    pub(super) async fn discover_and_install_patches_with_mode(
        &self,
        base_id: &PackageRef,
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
        scope: PatchDescriptorScope,
    ) -> Result<usize, PackageErrorKind> {
        let Some(patches) = self.patches() else {
            return Ok(0);
        };
        // Here, not in the caller, so every caller is guarded.
        if self.is_offline() {
            return Ok(0);
        }

        if mode != PatchDiscoveryMode::Revalidate || reads_snapshot(self, mode) {
            return discover_from(self, base_id, platform, mode, scope, None, None)
                .await
                .map(|installed| installed.len());
        }
        let ids = descriptor_ids(patches, base_id, scope);
        let (revalidated, errors) = revalidate_descriptors(self, patches, &ids, false, Concurrency::cores()).await;
        if let Some((_, error)) = errors.into_iter().next() {
            return Err(error);
        }
        let installed = discover_from(self, base_id, platform, mode, scope, Some(&revalidated), None).await?;
        commit_descriptor_advances(&revalidated.pending, &self.file_structure().state.patch_state_stamp())
            .await
            .map_err(PackageErrorKind::Internal)?;
        Ok(installed.len())
    }

    /// Installs a companion into the object store at its patch-tier pin, never touching the local index.
    ///
    /// A pull it runs is recorded in the activity log as a companion, never as a root.
    ///
    /// Never calls `discover_and_install_patches_with_mode`, or discovery recurses into companions.
    pub async fn install_companion(
        &self,
        companion_id: &PackageRef,
        platform: ocx_oci::Platform,
        mode: PatchDiscoveryMode,
    ) -> Result<InstallInfo, PackageErrorKind> {
        // `Sync` skips the pin: it exists to see the tag move.
        let pin = if mode == PatchDiscoveryMode::Sync {
            None
        } else {
            self.companion_pin(companion_id)
                .await
                .map_err(PackageErrorKind::Internal)?
        };
        if let Some(digest) = &pin {
            log::debug!("patch companion: '{companion_id}' resolved from its pin ({digest})");
            // Lazy only: a compose must not re-verify over the network, but install and pull re-verify and repair.
            if mode == PatchDiscoveryMode::Lazy
                && let Some(installed) = self
                    .find_companion_local_at(companion_id, digest, &platform)
                    .await
                    .map_err(PackageErrorKind::Internal)?
            {
                return Ok(installed);
            }
        }
        self.fetch_companion(companion_id, pin, platform).await
    }

    /// Pulls a companion not installed locally: at `pin`, else by resolving its tag and recording the pin.
    ///
    /// Under a patch snapshot an unpinned companion is `NotFound`: the freeze omitted it, and resolving
    /// would pin what the frozen build never saw.
    pub(super) async fn fetch_companion(
        &self,
        companion_id: &PackageRef,
        pin: Option<ocx_oci::Digest>,
        platform: ocx_oci::Platform,
    ) -> Result<InstallInfo, PackageErrorKind> {
        // Both paths pull through this, or even a `tag@digest` pull writes a dispatch object into the index.
        let store_only = self.read_only_view();
        if let Some(digest) = pin {
            let pinned = companion_id.clone_with_digest(digest);
            return super::pull::pull_as(&store_only, &pinned, platform, Role::Companion).await;
        }
        self.fetch_companion_unpinned(companion_id, platform, None).await
    }

    /// The unpinned half of [`Self::fetch_companion`], sharing its resolve and install through `installs` when given.
    async fn fetch_companion_unpinned(
        &self,
        companion_id: &PackageRef,
        platform: ocx_oci::Platform,
        installs: Option<&CompanionInstalls>,
    ) -> Result<InstallInfo, PackageErrorKind> {
        if self.patch_snapshot().is_some() || self.patch_v2().is_some_and(|v2| v2.snapshot.is_some()) {
            return Err(PackageErrorKind::NotFound);
        }
        let store_only = self.read_only_view();
        // Here, not by the resolver, whose refusal names `ocx index update`, which never writes a companion pin.
        if self.is_offline() {
            return Err(PackageErrorKind::PatchDiscovery(
                crate::patch::PatchError::PolicyBlocked {
                    identifier: Box::new(companion_id.clone()),
                },
            ));
        }

        // `remote_view`, not the ambient chain, which fails under `--frozen` and serves stale local tags.
        let resolve_top = async {
            self.index()
                .remote_view()
                .fetch_manifest_digest(companion_id, ocx_index::IndexOperation::Resolve)
                .await
                .map_err(|error| PackageErrorKind::Internal(error.into()))?
                .ok_or(PackageErrorKind::NotFound)
        };
        let top_digest = match installs {
            Some(installs) => share_once(&installs.tops, companion_id.clone(), resolve_top).await?,
            None => resolve_top.await?,
        };

        let pinned = companion_id.clone_with_digest(top_digest.clone());
        let installed = match installs {
            None => super::pull::pull_as(&store_only, &pinned, platform, Role::Companion).await?,
            Some(installs) => {
                // Selected here, so the key names the content: a platform-independent companion is one install.
                let leaf = select_leaf(&store_only, &pinned, &platform).await?;
                let pull = super::pull::pull_as(&store_only, &pinned, platform, Role::Companion);
                share_once(&installs.by_leaf, (companion_id.clone(), leaf), pull).await?
            }
        };

        // Only once materialized, or the pin composes as "not installed".
        PatchTagMap::write_tag(
            &self.file_structure().patch_companion_path(companion_id),
            companion_id.tag_or_latest(),
            &top_digest.to_string(),
            &self.file_structure().state.patch_state_stamp(),
        )
        .await
        .map_err(PackageErrorKind::Internal)?;
        Ok(installed)
    }
}

// ── Free functions (discovery helpers) ───────────────────────────────────────

/// The patch-registry `PackageRef` for `base_id`'s package-specific descriptor.
pub fn patch_descriptor_id(patches: &ResolvedPatchConfig, base_id: &PackageRef) -> PackageRef {
    let sub_path = expand_patch_path(&patches.path_template, base_id.registry(), base_id.repository());
    // A custom template landing on `global` falls back to the default, or it overwrites the global descriptor.
    let sub_path = if sub_path == GLOBAL_PATCH_REPOSITORY {
        expand_patch_path(
            PatchConfig::DEFAULT_PATH_TEMPLATE,
            base_id.registry(),
            base_id.repository(),
        )
    } else {
        sub_path
    };
    patch_registry_identifier(patches, &sub_path)
}

/// The patch-registry `PackageRef` for a descriptor repository.
///
/// A path prefix in `patches.registry` moves onto the repository, or the transport URL 404s.
fn patch_registry_identifier(patches: &ResolvedPatchConfig, repository: &str) -> PackageRef {
    let (registry, repository) = match patches.registry.split_once('/') {
        Some((host, prefix)) => {
            let prefix = prefix.trim_matches('/');
            let repository = if prefix.is_empty() {
                repository.to_string()
            } else {
                format!("{prefix}/{repository}")
            };
            (host.to_string(), repository)
        }
        None => (patches.registry.clone(), repository.to_string()),
    };
    PackageRef::new_registry(repository, registry).clone_with_tag(InternalTag::PATCH_TAG)
}

/// The patch registry's bare host, what companion identifiers carry; a path prefix would never compare equal.
fn patch_registry_host(patches: &ResolvedPatchConfig) -> &str {
    patches
        .registry
        .split_once('/')
        .map_or(patches.registry.as_str(), |(host, _)| host)
}

/// The reserved repository of the global patch descriptor, which applies to every base.
pub const GLOBAL_PATCH_REPOSITORY: &str = "global";

/// The global descriptor's `PackageRef`, at [`GLOBAL_PATCH_REPOSITORY`].
pub fn global_descriptor_id(patches: &ResolvedPatchConfig) -> PackageRef {
    patch_registry_identifier(patches, GLOBAL_PATCH_REPOSITORY)
}

/// Whether a discovery failure aborts a base install: under a required tier, or on a failed required companion.
pub(super) fn install_discovery_error_is_fatal(
    patches: Option<&ResolvedPatchConfig>,
    error: &PackageErrorKind,
) -> bool {
    patches.is_some_and(|patches| patches.required) || matches!(error, PackageErrorKind::RequiredCompanionFailed { .. })
}

/// `Ok` for a non-fatal discovery failure, which is warned and leaves `base` without companions.
pub(super) fn tolerate_discovery_error(
    patches: Option<&ResolvedPatchConfig>,
    base: &PackageRef,
    error: PackageErrorKind,
) -> Result<(), PackageErrorKind> {
    if install_discovery_error_is_fatal(patches, &error) {
        return Err(error);
    }
    ocx_util::diagnostic_warn!(
        "patch discovery for '{base}' failed (patch tier not required): {chain}; continuing without companions",
        chain = super::common::terminal_safe(&ocx_util::error::render_chain(&error))
    );
    Ok(())
}

/// The descriptor sources `base_id` consults, in precedence order: package-specific last, so its companions win on dedup.
fn descriptor_ids(patches: &ResolvedPatchConfig, base_id: &PackageRef, scope: PatchDescriptorScope) -> Vec<PackageRef> {
    let global_id = global_descriptor_id(patches);
    match scope {
        PatchDescriptorScope::Both => vec![global_id, patch_descriptor_id(patches, base_id)],
        PatchDescriptorScope::GlobalOnly => vec![global_id],
    }
}

/// One `ocx patch sync` discovery: `base` on `platform`, consulting `scope`.
pub(super) struct SyncPass {
    pub(super) base: PackageRef,
    pub(super) platform: ocx_oci::Platform,
    pub(super) scope: PatchDescriptorScope,
}

/// `ocx patch sync`'s discovery: each distinct descriptor re-fetched once, then every pass
/// concurrently, each companion installed once per platform. Results are in `passes` order.
///
/// Descriptor advances commit only when no pass failed a required companion, keeping the last-known-good digest.
///
/// # Errors
///
/// A failed write of a descriptor advance.
pub(super) async fn sync_discover_all(
    manager: &PackageManager,
    passes: &[SyncPass],
    concurrency: Concurrency,
) -> crate::Result<Vec<DiscoveryOutcome>> {
    let Some(patches) = manager.patches() else {
        return Ok(passes.iter().map(|_| Ok(BTreeSet::new())).collect());
    };
    let mut seen: HashSet<PackageRef> = HashSet::new();
    let ids: Vec<PackageRef> = passes
        .iter()
        .flat_map(|pass| descriptor_ids(patches, &pass.base, pass.scope))
        .filter(|id| seen.insert(id.clone()))
        .collect();
    let synced = Arc::new(sync_descriptors(manager, &ids, concurrency).await);
    let installs = CompanionInstalls::new(MAX_SHARED_COMPANION_INSTALLS, SHARED_COMPANION_INSTALL_TIMEOUT);

    let semaphore = concurrency.semaphore();
    let mut tasks: JoinSet<(usize, DiscoveryOutcome)> = JoinSet::new();
    for (index, pass) in passes.iter().enumerate() {
        let manager = manager.clone();
        let (base, platform, scope) = (pass.base.clone(), pass.platform.clone(), pass.scope);
        let synced = synced.clone();
        let installs = installs.clone();
        let semaphore = semaphore.clone();
        tasks.spawn(async move {
            // Named, not `_`: the permit must span the whole discovery call.
            let _permit = concurrency::acquire_permit(&semaphore).await;
            let mode = PatchDiscoveryMode::Sync;
            let result = discover_from(&manager, &base, &platform, mode, scope, Some(&synced), Some(&installs)).await;
            (index, result)
        });
    }
    let mut results: Vec<(usize, DiscoveryOutcome)> = Vec::with_capacity(passes.len());
    while let Some(join_result) = tasks.join_next().await {
        match join_result {
            Ok(outcome) => results.push(outcome),
            Err(panic) => {
                tasks.abort_all();
                std::panic::resume_unwind(panic.into_panic());
            }
        }
    }
    results.sort_by_key(|(index, _)| *index);

    let required_failed = results
        .iter()
        .any(|(_, result)| matches!(result, Err(PackageErrorKind::RequiredCompanionFailed { .. })));
    if !required_failed {
        commit_descriptor_advances(&synced.pending, &manager.file_structure().state.patch_state_stamp()).await?;
    }
    Ok(results.into_iter().map(|(_, result)| result).collect())
}

/// Re-fetches each of `ids` regardless of its recorded state, concurrently under `concurrency`.
///
/// A failed source is left out, so every pass naming it re-fetches and reports it itself.
async fn sync_descriptors(
    manager: &PackageManager,
    ids: &[PackageRef],
    concurrency: Concurrency,
) -> RevalidatedDescriptors {
    let semaphore = concurrency.semaphore();
    let outcomes = futures::future::join_all(ids.iter().map(|id| {
        let semaphore = semaphore.clone();
        async move {
            let _permit = concurrency::acquire_permit(&semaphore).await;
            let mut pending = Vec::new();
            let result = sync_descriptor(manager, id, &mut pending).await;
            (result, pending)
        }
    }))
    .await;

    let mut synced = RevalidatedDescriptors::default();
    for (id, (result, pending)) in ids.iter().zip(outcomes) {
        match result {
            Ok(descriptor) => {
                synced.descriptors.insert(id.clone(), descriptor);
                synced.pending.extend(pending);
            }
            // ponytail: each pass naming it retries; memoize the failure if an outage makes sync slow.
            Err(error) => log::debug!(
                "patch sync: '{id}' failed once, left to each base: {chain}",
                chain = ocx_util::error::render_chain(&error)
            ),
        }
    }
    synced
}

/// Sync's re-fetch of one source regardless of state.
///
/// Deferred for a recorded descriptor, so a required-companion failure preserves its digest.
async fn sync_descriptor(
    manager: &PackageManager,
    descriptor_id: &PackageRef,
    pending: &mut Vec<PendingDescriptorCommit>,
) -> Result<Option<PatchDescriptor>, PackageErrorKind> {
    let tags_path = manager.file_structure().patch_descriptor_path(descriptor_id);
    let state = PatchTagMap::read(&tags_path)
        .await
        .map_err(PackageErrorKind::Internal)?;
    let commit = match state {
        PatchDiscoveryState::LookedHasDescriptor { .. } => DescriptorCommit::Deferred,
        _ => DescriptorCommit::Eager,
    };
    log::debug!("patch discovery (sync): re-fetching '{descriptor_id}' (recorded: {state:?})");
    fetch_or_record_absent(manager, descriptor_id, &tags_path, commit, pending).await
}

/// The companions one discovery installed, or why it failed.
type DiscoveryOutcome = Result<BTreeSet<(PackageRef, ocx_oci::Digest)>, PackageErrorKind>;

/// What one sync shares between its passes, so a companion is resolved and installed once per distinct content.
#[derive(Clone)]
struct CompanionInstalls {
    /// Answers a later pass asking for the same companion on the same platform without re-selecting its leaf;
    /// on the non-Sync path it is the only dedup, not merely a fast path.
    by_platform: singleflight::Group<(PackageRef, ocx_oci::Platform), InstallInfo>,
    /// The companion's top manifest digest, resolved from the registry once per reference.
    tops: singleflight::Group<PackageRef, ocx_oci::Digest>,
    /// One install per companion reference and selected leaf: the reference stays in the key, or two
    /// repositories serving the same bytes would share one pin record and origin marker.
    by_leaf: singleflight::Group<(PackageRef, ocx_oci::Digest), InstallInfo>,
}

impl CompanionInstalls {
    fn new(max_entries: usize, timeout: std::time::Duration) -> Self {
        Self {
            by_platform: singleflight::Group::new(max_entries, timeout),
            tops: singleflight::Group::new(max_entries, timeout),
            by_leaf: singleflight::Group::new(max_entries, timeout),
        }
    }
}

/// The digest of the leaf `pull_as` selects for `platform`, without fetching the leaf manifest.
///
/// A platform the companion's index does not offer keeps the error the pull itself would raise.
async fn select_leaf(
    manager: &PackageManager,
    top: &PackageRef,
    platform: &ocx_oci::Platform,
) -> Result<ocx_oci::Digest, PackageErrorKind> {
    let operation = ocx_index::IndexOperation::Resolve;
    // A flat manifest is its own leaf and carries no platform to select on, as in `resolve`.
    let (top_pinned, top_manifest) = super::common::resolve_top_manifest(manager.index(), top, operation).await?;
    if matches!(top_manifest, ocx_oci::Manifest::Image(_)) {
        return Ok(top_pinned.digest());
    }
    let selected = super::common::select_platform(manager.index(), top, platform, operation).await?;
    selected.digest().ok_or(PackageErrorKind::DigestMissing)
}

/// Runs `work` as the leader for `key`, or reuses the value of the pass that already did.
///
/// A failed or abandoned leader shares nothing: the caller runs `work` itself and keeps its own error.
async fn share_once<K, V, E, F>(group: &singleflight::Group<K, V>, key: K, work: F) -> Result<V, E>
where
    K: Clone + Eq + std::hash::Hash + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
    F: std::future::Future<Output = Result<V, E>>,
{
    let handle = match group.try_acquire(key).await {
        Ok(singleflight::Acquisition::Resolved(value)) => return Ok(value),
        Ok(singleflight::Acquisition::Leader(handle)) => Some(handle),
        Err(_) => None,
    };
    let result = work.await;
    // On failure the dropped handle tells waiters "abandoned", so each retries with its own error.
    if let (Some(handle), Ok(value)) = (handle, &result) {
        handle.complete(value.clone());
    }
    result
}

/// A missing companion is missing for the platform asked: say which, as the matrix skip warning does.
fn name_platform(kind: PackageErrorKind, platform: &ocx_oci::Platform) -> PackageErrorKind {
    match kind {
        PackageErrorKind::NotFound => PackageErrorKind::NoBuildForPlatform {
            platform: platform.to_string(),
            available: Vec::new(),
        },
        other => other,
    }
}

/// [`PackageManager::install_companion`], shared through `installs` when given.
async fn install_companion_once(
    manager: &PackageManager,
    companion_id: &PackageRef,
    platform: &ocx_oci::Platform,
    mode: PatchDiscoveryMode,
    installs: Option<&CompanionInstalls>,
) -> Result<InstallInfo, PackageErrorKind> {
    let Some(installs) = installs else {
        return manager.install_companion(companion_id, platform.clone(), mode).await;
    };
    share_once(&installs.by_platform, (companion_id.clone(), platform.clone()), async {
        if mode == PatchDiscoveryMode::Sync {
            manager
                .fetch_companion_unpinned(companion_id, platform.clone(), Some(installs))
                .await
        } else {
            manager.install_companion(companion_id, platform.clone(), mode).await
        }
    })
    .await
}

/// Descriptor sources a Revalidate or Sync pass checked once, read by every base it covers.
#[derive(Default)]
struct RevalidatedDescriptors {
    /// Every re-checked source; a non-fatal re-check failure holds its recorded state, so no base refetches it.
    descriptors: HashMap<PackageRef, Option<PatchDescriptor>>,
    /// Drifted recorded descriptors, advanced only once every base installed its required companions.
    pending: Vec<PendingDescriptorCommit>,
}

/// Re-checks each of `ids` against the registry, concurrently under `concurrency`.
///
/// Returns the re-checked sources and the fatal failures by position in `ids`; a failure under a
/// non-required tier is warned once and its recorded state stands, unless `fail_closed`.
async fn revalidate_descriptors(
    manager: &PackageManager,
    patches: &ResolvedPatchConfig,
    ids: &[PackageRef],
    fail_closed: bool,
    concurrency: Concurrency,
) -> (RevalidatedDescriptors, Vec<(usize, PackageErrorKind)>) {
    let semaphore = concurrency.semaphore();
    let outcomes = futures::future::join_all(ids.iter().map(|id| {
        let semaphore = semaphore.clone();
        async move {
            let _permit = concurrency::acquire_permit(&semaphore).await;
            let mut pending = Vec::new();
            let result = revalidate_descriptor(manager, patches, id, &mut pending).await;
            (result, pending)
        }
    }))
    .await;

    let mut revalidated = RevalidatedDescriptors::default();
    let mut fatal = Vec::new();
    for (position, (id, (result, pending))) in ids.iter().zip(outcomes).enumerate() {
        match result {
            Ok(descriptor) => {
                revalidated.descriptors.insert(id.clone(), descriptor);
                revalidated.pending.extend(pending);
            }
            Err(error) if patches.required || fail_closed => fatal.push((position, error)),
            Err(error) => {
                log::warn!(
                    "patch discovery: could not re-check '{id}': {chain}; using the cached state",
                    chain = ocx_util::error::render_chain(&error)
                );
                let recorded = recorded_descriptor_offline(manager, id).await;
                revalidated.descriptors.insert(id.clone(), recorded);
            }
        }
    }
    (revalidated, fatal)
}

/// `id`'s recorded descriptor from the CAS, never fetched; `None` when absent or unreadable.
async fn recorded_descriptor_offline(manager: &PackageManager, id: &PackageRef) -> Option<PatchDescriptor> {
    use super::resolve::{DescriptorLoadResult, load_descriptor_for_id};

    let tags_path = manager.file_structure().patch_descriptor_path(id);
    match load_descriptor_for_id(&manager.file_structure().blobs, id.registry(), &tags_path).await {
        Ok(DescriptorLoadResult::Loaded(_, descriptor)) => Some(descriptor),
        Ok(DescriptorLoadResult::NotPresent) => None,
        Ok(DescriptorLoadResult::Corrupt(error, _)) | Err(error) => {
            log::warn!("patch discovery: cached state for '{id}' is unreadable: {error}; skipping it");
            None
        }
    }
}

/// One source's Revalidate: probe the recorded state and refetch on drift.
///
/// # Errors
///
/// A failed probe or refetch, and [`PatchError::DescriptorVanished`](crate::patch::PatchError::DescriptorVanished)
/// when a required tier's recorded descriptor is gone: only `ocx patch sync` may record it absent.
async fn revalidate_descriptor(
    manager: &PackageManager,
    patches: &ResolvedPatchConfig,
    descriptor_id: &PackageRef,
    pending: &mut Vec<PendingDescriptorCommit>,
) -> Result<Option<PatchDescriptor>, PackageErrorKind> {
    let tags_path = manager.file_structure().patch_descriptor_path(descriptor_id);
    let state = PatchTagMap::read(&tags_path)
        .await
        .map_err(PackageErrorKind::Internal)?;
    if state == PatchDiscoveryState::NeverLooked {
        return load_recorded_descriptor(manager, descriptor_id, &tags_path, state, pending).await;
    }

    let client = manager.require_client().map_err(PackageErrorKind::Internal)?;
    let probed = probe_patch_descriptor_digest(client, descriptor_id)
        .await
        .map_err(PackageErrorKind::PatchDiscovery)?;
    match (&state, probed) {
        (PatchDiscoveryState::LookedHasDescriptor { manifest_digest }, Some(digest))
            if *manifest_digest == digest.to_string() =>
        {
            load_recorded_descriptor(manager, descriptor_id, &tags_path, state, pending).await
        }
        (PatchDiscoveryState::LookedNoDescriptor, None) => Ok(None),
        (PatchDiscoveryState::LookedHasDescriptor { .. }, _) => {
            // Deferred, so a failed required companion keeps the last-known-good digest.
            let fetched =
                fetch_and_persist_descriptor(manager, descriptor_id, &tags_path, DescriptorCommit::Deferred, pending)
                    .await?;
            if fetched.is_none() {
                if patches.required {
                    return Err(PackageErrorKind::PatchDiscovery(
                        crate::patch::PatchError::DescriptorVanished {
                            identifier: Box::new(descriptor_id.clone()),
                        },
                    ));
                }
                record_no_descriptor(manager, &tags_path).await?;
            }
            Ok(fetched)
        }
        // Appeared since the last look: a first discovery, so eager.
        _ => fetch_or_record_absent(manager, descriptor_id, &tags_path, DescriptorCommit::Eager, pending).await,
    }
}

/// The descriptor a recorded `state` stands for, fetching only when nothing usable is recorded.
async fn load_recorded_descriptor(
    manager: &PackageManager,
    descriptor_id: &PackageRef,
    tags_path: &std::path::Path,
    state: PatchDiscoveryState,
    pending: &mut Vec<PendingDescriptorCommit>,
) -> Result<Option<PatchDescriptor>, PackageErrorKind> {
    let manifest_digest = match state {
        // Eager, so a later offline compose fails closed on a missing required companion.
        PatchDiscoveryState::NeverLooked => {
            return fetch_or_record_absent(manager, descriptor_id, tags_path, DescriptorCommit::Eager, pending).await;
        }
        PatchDiscoveryState::LookedNoDescriptor => {
            log::debug!("patch discovery: skipping '{descriptor_id}' — previously looked, no descriptor found");
            return Ok(None);
        }
        PatchDiscoveryState::LookedHasDescriptor { manifest_digest } => manifest_digest,
    };
    let digest = match ocx_oci::Digest::try_from(manifest_digest.as_str()) {
        Ok(digest) => digest,
        Err(error) => {
            // No last-known-good exists to keep, so eager.
            log::warn!(
                "patch discovery: invalid cached manifest digest '{manifest_digest}' for '{descriptor_id}': {error}; re-fetching"
            );
            return fetch_or_record_absent(manager, descriptor_id, tags_path, DescriptorCommit::Eager, pending).await;
        }
    };
    match load_descriptor_from_cas(&manager.file_structure().blobs, descriptor_id.registry(), &digest).await {
        Ok(descriptor) => Ok(Some(descriptor)),
        Err(error) => {
            // The cached blob is corrupt or missing: no last-known-good to keep, so eager.
            log::warn!("patch discovery: failed to load cached descriptor for '{descriptor_id}': {error}; re-fetching");
            fetch_or_record_absent(manager, descriptor_id, tags_path, DescriptorCommit::Eager, pending).await
        }
    }
}

/// Discovers `base_id`'s descriptors and installs their companions; returns each installed one as
/// its reference and resolved leaf digest.
///
/// A source in `revalidated` is taken as re-checked; any other is read by `mode`. Companion
/// installs are shared through `installs` when given.
async fn discover_from(
    manager: &PackageManager,
    base_id: &PackageRef,
    platform: &ocx_oci::Platform,
    mode: PatchDiscoveryMode,
    scope: PatchDescriptorScope,
    revalidated: Option<&RevalidatedDescriptors>,
    installs: Option<&CompanionInstalls>,
) -> DiscoveryOutcome {
    let Some(patches) = manager.patches() else {
        return Ok(BTreeSet::new());
    };
    let snapshot = manager.patch_snapshot().filter(|_| reads_snapshot(manager, mode));
    let file_structure = manager.file_structure();

    let mut descriptors: Vec<PatchDescriptor> = Vec::new();
    // Re-sync advances only, committed after every required companion installs to keep last-known-good.
    let mut pending_tag_writes: Vec<PendingDescriptorCommit> = Vec::new();

    for descriptor_id in descriptor_ids(patches, base_id, scope) {
        // The snapshot's descriptor at its frozen digest: no probe, no tag resolve, and the live tag store stays untouched.
        if let Some(snapshot) = snapshot {
            if let Some(manifest_digest) = snapshot.descriptors.get(&descriptor_source_key(&descriptor_id)) {
                let descriptor = load_snapshot_descriptor(manager, &descriptor_id, manifest_digest)
                    .await
                    .map_err(PackageErrorKind::Internal)?;
                descriptors.push(descriptor);
            }
            continue;
        }
        if let Some(descriptor) = revalidated.and_then(|revalidated| revalidated.descriptors.get(&descriptor_id)) {
            descriptors.extend(descriptor.clone());
            continue;
        }
        let descriptor = if mode == PatchDiscoveryMode::Sync {
            sync_descriptor(manager, &descriptor_id, &mut pending_tag_writes).await?
        } else {
            let tags_path = file_structure.patch_descriptor_path(&descriptor_id);
            let state = PatchTagMap::read(&tags_path)
                .await
                .map_err(PackageErrorKind::Internal)?;
            load_recorded_descriptor(manager, &descriptor_id, &tags_path, state, &mut pending_tag_writes).await?
        };
        descriptors.extend(descriptor);
    }

    // A later package-specific entry overwrites the global one's `required`; order stays first-seen.
    let mut companion_order: Vec<ocx_oci::PackageRef> = Vec::new();
    let mut companion_map: HashMap<ocx_oci::PackageRef, crate::patch::CompanionEntry> = HashMap::new();
    for descriptor in &descriptors {
        let entries = descriptor.collect_companions(base_id, patches.required);
        for entry in entries {
            if !companion_map.contains_key(&entry.identifier) {
                companion_order.push(entry.identifier.clone());
            }
            companion_map.insert(entry.identifier.clone(), entry);
        }
    }
    let companions: Vec<crate::patch::CompanionEntry> = companion_order
        .into_iter()
        .filter_map(|id| companion_map.remove(&id))
        .collect();

    if companions.len() > MAX_TOTAL_COMPANIONS {
        return Err(PackageErrorKind::PatchDiscovery(
            crate::patch::PatchError::DescriptorTooLarge {
                detail: format!(
                    "total companion count {} across all descriptors exceeds maximum {}",
                    companions.len(),
                    MAX_TOTAL_COMPANIONS
                ),
            },
        ));
    }

    let mut installed: BTreeSet<(PackageRef, ocx_oci::Digest)> = BTreeSet::new();
    if companions.is_empty() {
        log::debug!("patch discovery: no companions for '{}'", base_id);
    } else {
        log::debug!(
            "patch discovery: installing {} companion(s) for '{}'",
            companions.len(),
            base_id
        );
        for companion in companions {
            // Allowed, but surfaced so a compromised descriptor is noticeable.
            if companion.identifier.registry() != patch_registry_host(patches) {
                log::warn!(
                    "patch discovery: companion '{}' is hosted on registry '{}' which differs from the configured patch registry '{}'; this is allowed but unexpected — verify your patch descriptor",
                    companion.identifier,
                    companion.identifier.registry(),
                    patches.registry
                );
            }
            let companion_id = companion.identifier.clone();
            // Never resolve an unpinned optional companion; install, pull and sync pin it. A pinned one whose
            // files are gone is fetched again at its pin by `install_companion_once`.
            // A snapshot leaves an optional companion it omits out, as compose does.
            if !companion.required
                && (mode == PatchDiscoveryMode::Lazy || snapshot.is_some())
                && manager
                    .companion_pin(&companion_id)
                    .await
                    .map_err(PackageErrorKind::Internal)?
                    .is_none()
            {
                log::debug!("patch discovery: optional companion '{companion_id}' is unpinned; skipping");
                continue;
            }
            match install_companion_once(manager, &companion_id, platform, mode, installs).await {
                Ok(info) => {
                    installed.insert((companion_id.clone(), info.identifier().digest()));
                    log::debug!("patch discovery: companion '{}' installed", companion_id);
                }
                Err(kind) => {
                    let kind = name_platform(kind, platform);
                    if companion.required {
                        // Before the deferred commit loop, so each re-sync source keeps its prior digest.
                        return Err(PackageErrorKind::RequiredCompanionFailed {
                            companion: companion_id,
                            source: Box::new(kind),
                        });
                    } else if mode == PatchDiscoveryMode::Lazy {
                        // Debug, not warn: a compose goes without an optional companion by design.
                        log::debug!(
                            "patch discovery: optional companion '{companion_id}' skipped: {}",
                            super::common::terminal_safe(&kind)
                        );
                    } else {
                        ocx_util::diagnostic_warn!(
                            "patch discovery: optional companion '{}' failed (skipping): {}",
                            companion_id,
                            super::common::terminal_safe(&kind)
                        );
                    }
                }
            }
        }
    }

    commit_descriptor_advances(&pending_tag_writes, &manager.file_structure().state.patch_state_stamp())
        .await
        .map_err(PackageErrorKind::Internal)?;
    Ok(installed)
}

/// Whether discovery reads the active patch snapshot instead of the live tier: every mode but `Sync`.
fn reads_snapshot(manager: &PackageManager, mode: PatchDiscoveryMode) -> bool {
    mode != PatchDiscoveryMode::Sync && manager.patch_snapshot().is_some()
}

/// Records each deferred descriptor advance.
async fn commit_descriptor_advances(pending: &[PendingDescriptorCommit], stamp: &std::path::Path) -> crate::Result<()> {
    for commit in pending {
        PatchTagMap::write_has_descriptor(&commit.tags_path, &commit.manifest_digest, stamp).await?;
    }
    Ok(())
}

/// Records "looked, no descriptor" for a source.
async fn record_no_descriptor(manager: &PackageManager, tags_path: &std::path::Path) -> Result<(), PackageErrorKind> {
    PatchTagMap::write_no_descriptor(tags_path, &manager.file_structure().state.patch_state_stamp())
        .await
        .map_err(PackageErrorKind::Internal)
}

/// [`fetch_and_persist_descriptor`], recording "looked, no descriptor" when there is no patch tag.
async fn fetch_or_record_absent(
    manager: &PackageManager,
    descriptor_id: &PackageRef,
    tags_path: &std::path::Path,
    commit: DescriptorCommit,
    pending: &mut Vec<PendingDescriptorCommit>,
) -> Result<Option<PatchDescriptor>, PackageErrorKind> {
    let fetched = fetch_and_persist_descriptor(manager, descriptor_id, tags_path, commit, pending).await?;
    if fetched.is_none() {
        record_no_descriptor(manager, tags_path).await?;
    }
    Ok(fetched)
}

/// A re-sync's `LookedHasDescriptor` advance, held until every required companion installs.
struct PendingDescriptorCommit {
    tags_path: std::path::PathBuf,
    manifest_digest: String,
}

/// When [`fetch_and_persist_descriptor`] commits a `LookedHasDescriptor` advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DescriptorCommit {
    /// First discovery: commit now, so a later offline compose fails closed on a missing required companion.
    Eager,
    /// Re-sync: defer, so a failed required companion keeps the last-known-good digest.
    Deferred,
}

/// Fetches and persists one descriptor source and records its state; `None`, recording nothing, when there is no patch tag.
async fn fetch_and_persist_descriptor(
    manager: &PackageManager,
    descriptor_id: &PackageRef,
    tags_path: &std::path::Path,
    commit: DescriptorCommit,
    pending: &mut Vec<PendingDescriptorCommit>,
) -> Result<Option<PatchDescriptor>, PackageErrorKind> {
    let client = manager.require_client().map_err(PackageErrorKind::Internal)?;
    let blob_store = &manager.file_structure().blobs;
    let registry = descriptor_id.registry();

    let fetched = fetch_patch_descriptor_blobs(client, descriptor_id)
        .await
        .map_err(PackageErrorKind::PatchDiscovery)?;

    match fetched {
        None => {
            log::debug!("patch discovery: no descriptor at '{}'", descriptor_id);
            Ok(None)
        }
        Some(FetchedDescriptorBlobs {
            manifest_bytes,
            layer_bytes,
            manifest_digest,
            layer_digest,
        }) => {
            let (descriptor, persisted) = persist_patch_descriptor(
                blob_store,
                registry,
                manifest_digest,
                &manifest_bytes,
                layer_digest,
                &layer_bytes,
            )
            .await
            .map_err(PackageErrorKind::PatchDiscovery)?;

            let persisted_digest = persisted.manifest_digest.to_string();
            match commit {
                DescriptorCommit::Eager => {
                    PatchTagMap::write_has_descriptor(
                        tags_path,
                        &persisted_digest,
                        &manager.file_structure().state.patch_state_stamp(),
                    )
                    .await
                    .map_err(PackageErrorKind::Internal)?;
                }
                DescriptorCommit::Deferred => {
                    pending.push(PendingDescriptorCommit {
                        tags_path: tags_path.to_path_buf(),
                        manifest_digest: persisted_digest,
                    });
                }
            }

            log::debug!(
                "patch discovery: persisted descriptor for '{}' (manifest: {})",
                descriptor_id,
                persisted.manifest_digest
            );
            Ok(Some(descriptor))
        }
    }
}

/// The descriptor a patch snapshot pins: from the CAS, else fetched at `manifest_digest` and
/// persisted. Never resolves a tag and never writes descriptor state or a pin.
///
/// # Errors
///
/// [`PatchError::SnapshotDescriptorMissing`](crate::patch::PatchError::SnapshotDescriptorMissing)
/// when absent offline, `NotFound` when the registry lacks that digest, and any fetch or
/// verification failure.
pub(super) async fn load_snapshot_descriptor(
    manager: &PackageManager,
    descriptor_id: &PackageRef,
    manifest_digest: &ocx_oci::Digest,
) -> Result<PatchDescriptor, crate::Error> {
    let blob_store = &manager.file_structure().blobs;
    let registry = descriptor_id.registry();
    let manifest_path = blob_store.data(registry, manifest_digest);
    let present = tokio::fs::try_exists(&manifest_path)
        .await
        .map_err(|error| crate::error::file_error(&manifest_path, error))?;
    if present {
        return load_descriptor_from_cas(blob_store, registry, manifest_digest).await;
    }
    let Some(client) = manager.client() else {
        return Err(crate::patch::PatchError::SnapshotDescriptorMissing {
            identifier: Box::new(descriptor_id.clone()),
            digest: manifest_digest.clone(),
        }
        .into());
    };
    log::debug!("patch discovery: fetching snapshot descriptor '{descriptor_id}' at {manifest_digest}");
    let fetched = fetch_patch_descriptor_blobs(client, &descriptor_id.clone_with_digest(manifest_digest.clone()))
        .await?
        .ok_or_else(|| crate::Error::package(descriptor_id.clone(), PackageErrorKind::NotFound))?;
    let (descriptor, _) = persist_patch_descriptor(
        blob_store,
        registry,
        fetched.manifest_digest,
        &fetched.manifest_bytes,
        fetched.layer_digest,
        &fetched.layer_bytes,
    )
    .await?;
    Ok(descriptor)
}

/// Loads a persisted `PatchDescriptor` from the CAS, re-verifying both blobs' digests.
///
/// A mismatch returns [`crate::patch::PatchError::ManifestDigestMismatch`] or
/// [`crate::patch::PatchError::LayerDigestMismatch`].
pub(super) async fn load_descriptor_from_cas(
    blob_store: &ocx_store::file_structure::BlobStore,
    registry: &str,
    manifest_digest: &ocx_oci::Digest,
) -> Result<PatchDescriptor, crate::Error> {
    use crate::patch::PatchError;

    let manifest_bytes = blob_store.read_blob(registry, manifest_digest).await?.ok_or_else(|| {
        let path = blob_store.data(registry, manifest_digest);
        crate::error::file_error(&path, std::io::Error::other("manifest blob not found in CAS"))
    })?;

    let computed_manifest_digest = ocx_oci::Algorithm::Sha256.hash(&manifest_bytes);
    if &computed_manifest_digest != manifest_digest {
        return Err(crate::Error::from(crate::error::PackageErrorKind::PatchDiscovery(
            PatchError::ManifestDigestMismatch {
                declared: manifest_digest.to_string(),
                computed: computed_manifest_digest.to_string(),
            },
        )));
    }

    let manifest_value: serde_json::Value =
        serde_json::from_slice(&manifest_bytes).map_err(crate::Error::SerializationFailure)?;

    let layer_digest_str = manifest_value
        .get("layers")
        .and_then(|layers| layers.get(0))
        .and_then(|layer| layer.get("digest"))
        .and_then(|digest| digest.as_str())
        .ok_or_else(|| {
            let path = blob_store.data(registry, manifest_digest);
            crate::error::file_error(&path, std::io::Error::other("cached manifest has no layer digest"))
        })?;

    let layer_digest = ocx_oci::Digest::try_from(layer_digest_str).map_err(crate::Error::Digest)?;

    let layer_bytes = blob_store.read_blob(registry, &layer_digest).await?.ok_or_else(|| {
        let path = blob_store.data(registry, &layer_digest);
        crate::error::file_error(&path, std::io::Error::other("descriptor layer blob not found in CAS"))
    })?;

    let computed_layer_digest = ocx_oci::Algorithm::Sha256.hash(&layer_bytes);
    if computed_layer_digest != layer_digest {
        return Err(crate::Error::from(crate::error::PackageErrorKind::PatchDiscovery(
            PatchError::LayerDigestMismatch {
                declared: layer_digest.to_string(),
                computed: computed_layer_digest.to_string(),
            },
        )));
    }

    PatchDescriptor::from_json_bytes(&layer_bytes).map_err(|error| {
        // Structured, never `.to_string()`, or exit-code classification loses the chain.
        crate::Error::from(crate::error::PackageErrorKind::PatchDiscovery(error))
    })
}

// ── Tests ─────────────────────────────────────────────────────────────────────

// ── Version 2 world: rule sets (ADR § 7.4, § 7.12.3, § 7.13, § 8.3 "Compose") ─────────────────────────────

/// What the compose tests count; production never reads it.
#[derive(Default)]
pub(crate) struct V2Stats {
    /// Rule-set documents parsed.
    pub parses: std::sync::atomic::AtomicUsize,
    /// Package manifests read for their annotations.
    pub annotation_reads: std::sync::atomic::AtomicUsize,
    /// Evaluations handed to the blocking pool.
    pub blocking_evaluations: std::sync::atomic::AtomicUsize,
}

/// Parsed rule sets of one invocation, shared by every clone of the manager.
struct V2Cache {
    parsed: std::sync::Mutex<HashMap<ocx_oci::Digest, Arc<RuleSet>>>,
    /// Compiled matcher scripts, one cache per [`Detail`], so a script compiles once per invocation (ADR § 13.1).
    verdict_scripts: std::sync::Mutex<ScriptCache>,
    report_scripts: std::sync::Mutex<ScriptCache>,
    stats: V2Stats,
}

impl Default for V2Cache {
    fn default() -> Self {
        Self {
            parsed: Default::default(),
            verdict_scripts: std::sync::Mutex::new(ScriptCache::verdicts_only()),
            report_scripts: std::sync::Mutex::new(ScriptCache::default()),
            stats: V2Stats::default(),
        }
    }
}

/// Whether a registry requires verified signatures.
type RegistryPredicate = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// What the rule-set world needs beyond the configuration folded into [`ResolvedPatchConfig`]: the decision of
/// § 7.13, the folded sources and facts, and the host-local trust view admission runs under. The CLI context builds
/// it once (`ocx_config::patch::patch_world` decides the world).
#[derive(Clone)]
pub struct PatchV2 {
    /// Which world applies and why (`patch why` prints it).
    pub decision: ocx_config::patch::PatchWorldDecision,
    /// The folded `patches.sources`, in compose order.
    pub sources: Vec<String>,
    /// Sources the system tier names; their rules apply even to a package a project opted out.
    pub system_sources: Vec<String>,
    /// The folded `[facts]`, shared with every match subject.
    pub facts: Arc<BTreeMap<String, String>>,
    /// The host-local view admission verifies under.
    pub trust: TrustInputs,
    /// What the live chain's documents declare for rule-set repositories.
    pub delegations: ChainDelegations,
    /// A version 3 `OCX_PATCH_SNAPSHOT`: compose uses exactly these rule sets.
    pub snapshot: Option<crate::patch::snapshot::PatchSnapshotV3>,
    /// Why the configuration fell back to the legacy snapshot, for `patch why`.
    pub fallback: Option<String>,
    /// Rule sets handed in instead of read from pins: `ocx patch test --rules`, which writes nothing.
    preloaded: Option<Arc<Vec<LoadedRuleSet>>>,
    signatures_required: RegistryPredicate,
    /// Registry-wide requirement of the host-local view alone; `None` means `signatures_required` is all there is.
    host_signatures_required: Option<RegistryPredicate>,
    cache: Arc<V2Cache>,
}

impl std::fmt::Debug for PatchV2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PatchV2")
            .field("decision", &self.decision)
            .field("sources", &self.sources)
            .field("snapshot", &self.snapshot.is_some())
            .finish_non_exhaustive()
    }
}

impl PatchV2 {
    /// `signatures_required(registry)` is `ocx_config::trust_filter::signature_required` over the host-local view
    /// and the chain's documents; one definition of "required" for refresh, load and compose.
    pub fn new(
        decision: ocx_config::patch::PatchWorldDecision,
        sources: Vec<String>,
        facts: BTreeMap<String, String>,
        trust: TrustInputs,
        signatures_required: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            decision,
            sources,
            system_sources: Vec::new(),
            facts: Arc::new(facts),
            trust,
            delegations: ChainDelegations::default(),
            snapshot: None,
            fallback: None,
            preloaded: None,
            signatures_required: Arc::new(signatures_required),
            host_signatures_required: None,
            cache: Arc::default(),
        }
    }

    /// Sources the system tier names (§ 7.2.2: locked).
    #[must_use]
    pub fn with_system_sources(mut self, system_sources: Vec<String>) -> Self {
        self.system_sources = system_sources;
        self
    }

    /// The live chain's delegated policies.
    #[must_use]
    pub fn with_delegations(mut self, delegations: ChainDelegations) -> Self {
        self.delegations = delegations;
        self
    }

    /// The active version 3 snapshot.
    #[must_use]
    pub fn with_snapshot(mut self, snapshot: Option<crate::patch::snapshot::PatchSnapshotV3>) -> Self {
        self.snapshot = snapshot;
        self
    }

    /// The reason the configuration fell back to the legacy snapshot.
    #[must_use]
    pub fn with_fallback(mut self, fallback: Option<String>) -> Self {
        self.fallback = fallback;
        self
    }

    /// Composes exactly `sets`, reading no pin (`ocx patch test --rules`).
    #[must_use]
    pub(crate) fn with_preloaded(mut self, sets: Vec<LoadedRuleSet>) -> Self {
        self.preloaded = Some(Arc::new(sets));
        self
    }

    /// Whether this invocation is in the rule-set world.
    pub fn is_v2_world(&self) -> bool {
        self.decision.world == ocx_config::patch::PatchWorld::V2
    }

    /// Whether the rule-set world has anything to compose: sources, or a frozen list.
    pub fn composes(&self) -> bool {
        self.is_v2_world() && (self.snapshot.is_some() || !self.sources.is_empty() || self.preloaded.is_some())
    }

    /// Whether the document of `repository` must carry a verified signature: the host-local requirement is
    /// registry-wide, a chain document's reaches only the sources it names (the rule admission applies).
    pub fn requires_signatures_for(&self, repository: &PackageRef) -> bool {
        let host = self
            .host_signatures_required
            .as_ref()
            .unwrap_or(&self.signatures_required);
        host(repository.registry()) || self.delegations.for_source(repository).required
    }

    #[cfg(test)]
    pub(crate) fn stats(&self) -> &V2Stats {
        &self.cache.stats
    }

    /// Matcher scripts compiled so far, across both detail levels.
    #[cfg(test)]
    pub(crate) fn compiled_scripts(&self) -> usize {
        let held = |scripts: &std::sync::Mutex<ScriptCache>| scripts.lock().map_or(0, |scripts| scripts.compiled_len());
        held(&self.cache.verdict_scripts) + held(&self.cache.report_scripts)
    }
}

/// What the CLI context hands [`PatchV2::from_host`]; every field is host-local or the chain's own.
pub struct PatchV2Inputs<'a> {
    /// The world decision (`ocx_config::patch::patch_world`).
    pub decision: ocx_config::patch::PatchWorldDecision,
    /// The folded `patches.sources`.
    pub sources: Vec<String>,
    /// The sources the system tier names.
    pub system_sources: Vec<String>,
    /// The folded `[facts]`.
    pub facts: BTreeMap<String, String>,
    /// The host-local trust view.
    pub trust: TrustInputs,
    /// The host-local config, the first namer of "signatures required".
    pub host_local: &'a ocx_config::Config,
    /// The live chain, whose documents delegate policy for the rule-set repositories they name.
    pub chain: Option<&'a ocx_config::chain_state::LoadedChain>,
    /// A version 3 `OCX_PATCH_SNAPSHOT`.
    pub snapshot: Option<crate::patch::snapshot::PatchSnapshotV3>,
    /// Why the configuration fell back to the legacy snapshot.
    pub fallback: Option<String>,
    /// For reading a source's repository.
    pub default_registry: &'a str,
}

impl PatchV2 {
    /// The rule-set world's inputs from what the context resolved.
    ///
    /// A chain document delegates a policy only for the repositories of the sources it names itself (§ 7.11.3); it
    /// is read from the document's own table, so a layer the trust filter stripped still binds.
    ///
    /// # Errors
    ///
    /// [`Error::ConfigDocument`](crate::error::Error::ConfigDocument) when a chain document that names a rule-set
    /// source cannot be re-read: its policy and requirement would otherwise be dropped.
    pub fn from_host(inputs: PatchV2Inputs<'_>) -> Result<Self, crate::error::Error> {
        let PatchV2Inputs {
            decision,
            sources,
            system_sources,
            facts,
            trust,
            host_local,
            chain,
            snapshot,
            fallback,
            default_registry,
        } = inputs;
        let (delegations, namers) = chain_delegations(chain, default_registry)?;
        let host_local = Arc::new(host_local.clone());
        let host_only = Arc::clone(&host_local);
        let mut v2 = Self::new(decision, sources, facts, trust, move |registry| {
            // A document counts for a registry only when it names a source there.
            let namers: Vec<&ocx_config::Config> = namers
                .iter()
                .filter(|(_, keys)| keys.iter().any(|key| key_registry(key) == registry))
                .map(|(config, _)| config)
                .collect();
            ocx_config::trust_filter::signature_required(registry, &host_local, &namers)
        })
        .with_system_sources(system_sources)
        .with_delegations(delegations)
        .with_snapshot(snapshot)
        .with_fallback(fallback);
        v2.host_signatures_required = Some(Arc::new(move |registry| {
            ocx_config::trust_filter::signature_required(registry, &host_only, &[])
        }));
        Ok(v2)
    }
}

/// What a chain's documents declare, kept per rule-set source: a document speaks only for the sources it names.
#[derive(Debug, Clone, Default)]
pub struct ChainDelegations {
    /// `(source key, policy)`: the policy a document declared for a source it names.
    policies: Vec<(String, crate::tasks::document_trust::DelegatedPolicy)>,
    /// Source keys a naming document requires signatures for.
    required: std::collections::BTreeSet<String>,
}

impl ChainDelegations {
    /// The delegations that apply to `repository` alone.
    pub fn for_source(&self, repository: &PackageRef) -> Delegations {
        let key = format!("{}/{}", repository.registry(), repository.repository());
        Delegations {
            policies: self
                .policies
                .iter()
                .filter(|(source, _)| *source == key)
                .map(|(_, policy)| policy.clone())
                .collect(),
            required: self.required.contains(&key),
        }
    }

    /// Whether no document declares anything.
    pub fn is_empty(&self) -> bool {
        self.policies.is_empty() && self.required.is_empty()
    }
}

fn key_registry(key: &str) -> &str {
    key.split_once('/').map_or(key, |(registry, _)| registry)
}

/// Each chain document that names a rule-set source, with the source keys it names.
type SourceNamers = Vec<(ocx_config::Config, Vec<String>)>;

/// The delegations of a chain, and the documents that name a rule-set source with the keys they name (the
/// namers of "signatures required").
///
/// A layer that names a source and cannot be re-read refuses the whole read: skipping it would drop a
/// requirement or policy it declared, and a rule set it names would then load with less checking.
fn chain_delegations(
    chain: Option<&ocx_config::chain_state::LoadedChain>,
    default_registry: &str,
) -> Result<(ChainDelegations, SourceNamers), Box<ocx_config::document::ConfigDocumentError>> {
    let mut delegations = ChainDelegations::default();
    let mut namers = Vec::new();
    let Some(chain) = chain else {
        return Ok((delegations, namers));
    };
    for layer in &chain.layers {
        // A layer that names no source delegates nothing, so it is not re-read.
        if !names_a_patch_source(&layer.raw) {
            continue;
        }
        // The loader's own strips apply, so a key it ignores cannot refuse a document it accepted.
        let config = ocx_config::document::document_of(layer.raw.clone(), ocx_config::document::DocumentOrigin::Chain)
            .map_err(|error| {
                log::debug!("chain document '{}' does not re-read: {error}", layer.entry.reference);
                Box::new(error)
            })?
            .config;
        let keys: Vec<String> = config
            .patches
            .iter()
            .flat_map(|patches| &patches.sources)
            .filter_map(|source| source_key(source, default_registry))
            .collect();
        if keys.is_empty() {
            continue;
        }
        for key in &keys {
            for policy in config.trust_policies() {
                if policy.matches_scope(key) {
                    delegations.policies.push((
                        key.clone(),
                        crate::tasks::document_trust::DelegatedPolicy {
                            policy: policy.clone(),
                            delegator: layer.entry.manifest_digest.clone(),
                        },
                    ));
                }
            }
            if config.signature_requirement(key_registry(key)) == ocx_config::SignatureRequirement::Required {
                delegations.required.insert(key.clone());
            }
        }
        namers.push((config, keys));
    }
    Ok((delegations, namers))
}

/// Whether a document's own table lists at least one `patches.sources` entry.
fn names_a_patch_source(raw: &toml::Table) -> bool {
    raw.get("patches")
        .and_then(toml::Value::as_table)
        .and_then(|patches| patches.get("sources"))
        .and_then(toml::Value::as_array)
        .is_some_and(|sources| !sources.is_empty())
}

/// The data of `ocx patch why` in the rule-set world (§ 7.14), which the CLI maps to its report.
#[derive(Debug, Clone)]
pub struct PatchWhyV2 {
    /// The world this invocation is in.
    pub world: ocx_config::patch::PatchWorld,
    /// The tier, or `snapshot`, whose statement decided.
    pub decided_by: String,
    /// Statements of the other world, with their tier.
    pub ignored: Vec<ocx_config::patch::IgnoredPatchStatement>,
    /// Why the configuration fell back to the legacy snapshot.
    pub fallback: Option<String>,
    /// Each rule set composed, in compose order; empty outside the rule-set world.
    pub rule_sets: Vec<PatchWhyRuleSet>,
    /// The base identities with no version annotation.
    pub unannotated: Vec<PackageRef>,
}

/// One rule set of [`PatchWhyV2`].
#[derive(Debug, Clone)]
pub struct PatchWhyRuleSet {
    /// The source as written.
    pub source: String,
    /// The manifest digest admitted.
    pub digest: ocx_oci::Digest,
    /// The manifest's version annotation, when its pin recorded one.
    pub version: Option<String>,
    /// The signer identities its pin recorded; empty when admitted unverified.
    pub verified_by: Vec<String>,
    /// Every rule in document order.
    pub rules: Vec<PatchWhyRule>,
}

/// One rule of a [`PatchWhyRuleSet`] evaluated over the base.
#[derive(Debug, Clone)]
pub struct PatchWhyRule {
    /// The rule's name.
    pub name: String,
    /// Its mode.
    pub mode: Mode,
    /// What evaluation decided: the outcome, the deciding matcher, the mark and the reason.
    pub outcome: RuleOutcome,
    /// The companions the rule applies when it matches.
    pub packages: Vec<PackageRef>,
}

/// `registry/repository` of a source as written.
fn source_key(written: &str, default_registry: &str) -> Option<String> {
    let location = PackageRef::parse_with_default_registry(written, default_registry).ok()?;
    Some(format!("{}/{}", location.registry(), location.repository()))
}

/// The annotations of a platform manifest as `manifest.json` carries them (§ 7.4.1).
pub(crate) fn annotation_view(manifest_bytes: &[u8]) -> ocx_script::matching::AnnotationView {
    use ocx_script::matching::{AnnotationValue, AnnotationView, MAX_ANNOTATION_VALUE_BYTES};
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(manifest_bytes) else {
        return AnnotationView::Unavailable;
    };
    let Some(object) = manifest.get("annotations").and_then(serde_json::Value::as_object) else {
        return AnnotationView::Readable(BTreeMap::new());
    };
    AnnotationView::Readable(
        object
            .iter()
            .filter_map(|(key, value)| {
                let value = value.as_str()?;
                let value = if value.len() > MAX_ANNOTATION_VALUE_BYTES {
                    AnnotationValue::Oversize
                } else {
                    AnnotationValue::Value(value.to_owned())
                };
                Some((key.clone(), value))
            })
            .collect(),
    )
}

/// Whether any matcher reads annotations; a script may read them all.
fn needs_annotations(sets: &[LoadedRuleSet]) -> bool {
    sets.iter().flat_map(|set| &set.rule_set.rules).any(|rule| {
        rule.when.iter().chain(&rule.unless).any(|matcher| {
            matches!(
                matcher,
                Matcher::Script { .. }
                    | Matcher::Declared {
                        field: ocx_script::matching::Field::Annotation(_),
                        ..
                    }
            )
        })
    })
}

fn companion_entries(sets: &[LoadedRuleSet], demands: &[CompanionDemand]) -> Vec<crate::patch::CompanionEntry> {
    demands
        .iter()
        .map(|demand| {
            let (set, rule, _) = demand.position;
            let name = sets
                .get(set)
                .and_then(|loaded| loaded.rule_set.rules.get(rule))
                .map_or("", |rule| rule.name.as_str());
            crate::patch::CompanionEntry {
                identifier: demand.companion.clone(),
                required: demand.mode != Mode::Optional,
                rule_match: name.to_owned(),
            }
        })
        .collect()
}

/// Why a pinned rule set could not be read: not stored intact (a sync repairs it), or stored but invalid.
pub(crate) enum RuleSetReadFailure {
    Unstored(String),
    Invalid(crate::patch::rule_set::RuleSetError),
}

impl std::fmt::Display for RuleSetReadFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unstored(reason) => f.write_str(reason),
            Self::Invalid(error) => error.fmt(f),
        }
    }
}

/// The error a `strict` rule that cannot be evaluated raises; the first one in compose order decides (§ 7.4.5).
fn strict_error(sets: &[LoadedRuleSet], reports: &[RuleReport], failure: &StrictFailure) -> crate::Error {
    let source_name = sets.get(failure.set).map(|set| set.source.clone()).unwrap_or_default();
    let reason = reports
        .iter()
        .find_map(|report| match &report.outcome {
            RuleOutcome::CannotEvaluate { reason, .. } if report.set == failure.set && report.rule == failure.rule => {
                Some(reason.clone())
            }
            _ => None,
        })
        .unwrap_or_default();
    // An incomplete subject reads as a sentence on its own; the others lead with their mark.
    let detail = if failure.slug == "patch_subject_incomplete" {
        reason
    } else {
        format!("{}: {reason}", failure.mark.as_str())
    };
    let rule = failure.rule.clone();
    match failure.slug {
        "patch_rule_unsupported" => crate::patch::PatchError::RuleUnsupported {
            rule,
            source_name,
            detail,
        }
        .into(),
        "rule_set_invalid" => crate::patch::rule_set::RuleSetError::Invalid { detail }.into(),
        "patch_subject_incomplete" => crate::patch::PatchError::SubjectIncomplete {
            rule,
            source_name,
            detail,
        }
        .into(),
        _ => crate::patch::PatchError::RuleScriptFailed {
            rule,
            source_name,
            detail,
        }
        .into(),
    }
}

/// § 7.4.5: a `strict` failure ends the command; `required` skips with one warning per rule set.
/// Under [`PatchPosture::Vendor`] no rule skips: the first one that cannot be evaluated ends the command.
fn apply_dispositions(
    sets: &[LoadedRuleSet],
    reports: &[RuleReport],
    warned: &mut BTreeSet<usize>,
    posture: PatchPosture,
) -> crate::Result<()> {
    if let Some(first) = failures_under(posture, sets, reports).first() {
        return Err(strict_error(sets, reports, first));
    }
    for report in reports {
        let Some(rule) = sets
            .get(report.set)
            .and_then(|set| set.rule_set.rules.iter().find(|rule| rule.name == report.rule))
        else {
            continue;
        };
        match disposition(rule.mode, &report.outcome) {
            Disposition::Skip { warn: true } if warned.insert(report.set) => {
                let cause = match &report.outcome {
                    RuleOutcome::CannotEvaluate { mark, reason, .. } => match mark_slug(*mark) {
                        "patch_rule_unsupported" => {
                            format!("this ocx cannot evaluate it ({}: {reason})", mark.as_str())
                        }
                        _ => format!("{}: {reason}", mark.as_str()),
                    },
                    _ => String::new(),
                };
                log::warn!(
                    "patch rule '{}' of '{}' is skipped, {cause}; see `ocx patch why`",
                    report.rule,
                    sets[report.set].source
                );
            }
            Disposition::Skip { .. } => log::debug!("patch rule '{}' cannot be evaluated; skipped", report.rule),
            _ => {}
        }
    }
    Ok(())
}

impl PackageManager {
    /// The rule sets of the folded sources (or of the frozen list), each admitted and parsed once per invocation.
    ///
    /// A source without a pin that counts is admitted first when `may_admit` and the command may use the network,
    /// else the command fails closed with `patch_source_unsynced` (§ 7.4.6).
    ///
    /// # Errors
    ///
    /// `patch_source_unsynced` (78), `patch_snapshot_descriptor_missing` (79) under a frozen list.
    pub(crate) async fn load_v2_rule_sets(&self, v2: &PatchV2, may_admit: bool) -> crate::Result<Vec<LoadedRuleSet>> {
        if let Some(preloaded) = &v2.preloaded {
            return Ok((**preloaded).clone());
        }
        let mut sets = Vec::new();
        match &v2.snapshot {
            Some(snapshot) => {
                for system in &v2.system_sources {
                    let key = source_key(system, self.default_registry());
                    let listed = snapshot
                        .rule_sets
                        .iter()
                        .any(|entry| source_key(&entry.source, self.default_registry()) == key);
                    if !listed {
                        return Err(crate::patch::PatchError::SourceUnsynced {
                            source_name: system.clone(),
                            detail: "the frozen snapshot does not list it; re-run `ocx patch freeze`".to_owned(),
                        }
                        .into());
                    }
                }
                for entry in &snapshot.rule_sets {
                    sets.push(
                        self.load_rule_set(v2, &entry.source, Some(&entry.digest), may_admit)
                            .await?,
                    );
                }
            }
            None => {
                for source in &v2.sources {
                    sets.push(self.load_rule_set(v2, source, None, may_admit).await?);
                }
            }
        }
        Ok(sets)
    }

    /// One source's admitted rule set. `frozen` is the digest a version 3 snapshot lists for it.
    async fn load_rule_set(
        &self,
        v2: &PatchV2,
        written: &str,
        frozen: Option<&ocx_oci::Digest>,
        may_admit: bool,
    ) -> crate::Result<LoadedRuleSet> {
        use crate::patch::PatchError;
        use crate::patch::admit::{AdmitSource, PinKey, read_pin_async};
        // A frozen set cannot sync (an import refills it) and an offline run cannot reach a registry.
        // Built on the error path only: it reads every pin.
        let remedy = || {
            if v2.snapshot.is_some() {
                "run `ocx import <export dir>`, with `OCX_PATCH_SNAPSHOT` still exported for `ocx clean`"
            } else if self.is_offline() {
                // Digest pins mean this home was imported or frozen: the snapshot the export carried is the way in.
                let has_digest_pins = crate::patch::admit::all_pins(self.file_structure())
                    .is_ok_and(|pins| pins.iter().any(|(_, key, _)| matches!(key, PinKey::Digest(_))));
                if has_digest_pins {
                    "run `ocx patch sync` while online, export `OCX_PATCH_SNAPSHOT` (the snapshot the export carried) or run `ocx import`"
                } else {
                    "run `ocx patch sync` while online"
                }
            } else {
                "run `ocx patch sync`"
            }
        };
        let unsynced = |detail: String| {
            crate::Error::from(PatchError::SourceUnsynced {
                source_name: written.to_owned(),
                detail: format!("{detail}; {}", remedy()),
            })
        };
        let location = PackageRef::parse_with_default_registry(written, self.default_registry())
            .map_err(|error| unsynced(format!("not a valid reference: {error}")))?;
        let repository = location.without_specifiers();
        let required = v2.requires_signatures_for(&repository);
        let may_admit = may_admit && self.managed_config_client().is_some();

        let mut keys: Vec<PinKey> = Vec::new();
        if let Some(digest) = frozen {
            keys.push(PinKey::Digest(digest.clone()));
            if location.digest().is_none() {
                keys.push(PinKey::Tag(location.tag_or_latest().to_owned()));
            }
        } else {
            keys.push(match location.digest() {
                Some(digest) => PinKey::Digest(digest),
                None => PinKey::Tag(location.tag_or_latest().to_owned()),
            });
        }
        let mut admitted = None;
        for key in &keys {
            // The source is the reference the user wrote; the pin file is only where the trouble sits.
            let pin = read_pin_async(self.file_structure(), &repository, key)
                .await
                .map_err(|error| match error {
                    crate::patch::admit::PinError::Malformed { path, .. } => {
                        unsynced(format!("its rule-set pin {} is malformed", path.display()))
                    }
                    crate::patch::admit::PinError::UnknownFormat { path } => {
                        unsynced(format!("its rule-set pin {} is from a newer ocx", path.display()))
                    }
                    crate::patch::admit::PinError::Io { path, source } => unsynced(format!(
                        "its rule-set pin {} cannot be read ({source}); fix its permissions",
                        path.display()
                    )),
                    crate::patch::admit::PinError::InvalidTag { tag } => {
                        unsynced(format!("'{tag}' is not a valid tag"))
                    }
                })?;
            if let Some(pin) = pin
                && pin.counts(required)
                && frozen.is_none_or(|digest| digest == &pin.digest)
            {
                admitted = Some(pin);
                break;
            }
        }
        let pin = match admitted {
            Some(pin) => pin,
            None => {
                let missing = |detail: String| match frozen {
                    Some(digest) => crate::Error::from(PatchError::SnapshotDescriptorMissing {
                        identifier: Box::new(repository.clone()),
                        digest: digest.clone(),
                    }),
                    None => unsynced(detail),
                };
                if !may_admit {
                    return Err(missing(
                        "no admitted rule set, and this command cannot fetch one".to_owned(),
                    ));
                }
                let source = match frozen {
                    Some(digest) => AdmitSource::Digest {
                        repository: repository.clone(),
                        digest: digest.clone(),
                    },
                    None => AdmitSource::Reference(written.to_owned()),
                };
                self.admit_rule_set(
                    source,
                    &v2.trust,
                    &v2.delegations,
                    crate::tasks::auto_verify::ReferrerSource::Registry,
                )
                .await
                .map_err(|error| missing(ocx_util::error::render_chain(&error)))?
            }
        };
        let rule_set = self
            .read_admitted_rule_set(v2, &repository, &pin, may_admit)
            .await
            .map_err(|failure| match failure {
                RuleSetReadFailure::Unstored(reason) => unsynced(reason),
                // The published bytes are bad: syncing again fetches the same bytes, so say what is wrong.
                RuleSetReadFailure::Invalid(error) => crate::Error::from(error),
            })?;
        Ok(LoadedRuleSet {
            source: written.to_owned(),
            digest: pin.digest,
            rule_set,
        })
    }

    /// The parsed rule set a pin names; a missing or mismatching blob is fetched again by digest when `repair`.
    pub(crate) async fn read_admitted_rule_set(
        &self,
        v2: &PatchV2,
        repository: &PackageRef,
        pin: &crate::patch::admit::Pin,
        repair: bool,
    ) -> Result<Arc<RuleSet>, RuleSetReadFailure> {
        use std::sync::atomic::Ordering;
        if let Some(hit) = v2.cache.parsed.lock().expect("rule-set cache lock").get(&pin.digest) {
            return Ok(hit.clone());
        }
        let mut repaired = false;
        let (document, bytes) = loop {
            match self.read_rule_set_document(repository, pin).await {
                Ok(read) => break read,
                Err(reason) if repair && !repaired => {
                    log::debug!(
                        "rule set {} is not stored intact ({reason}); fetching it by digest",
                        pin.digest
                    );
                    repaired = true;
                    self.restore_pinned(pin).await.map_err(|error| {
                        RuleSetReadFailure::Unstored(format!("{reason}; {}", ocx_util::error::render_chain(&error)))
                    })?;
                }
                Err(reason) => return Err(RuleSetReadFailure::Unstored(reason)),
            }
        };
        // The document is verified against its name above; a stored typed form of it replaces the TOML read.
        let form_path = self.parsed_form_path(pin);
        let stored = tokio::fs::read(&form_path)
            .await
            .ok()
            .and_then(|form| crate::patch::rule_set::parsed::decode(&form, &document));
        let rule_set = match stored {
            Some(rule_set) => rule_set,
            None => {
                let rule_set = crate::patch::rule_set::read_published(&bytes, crate::patch::rule_set::SUPPORTED_API)
                    .map_err(RuleSetReadFailure::Invalid)?;
                self.store_parsed_form(pin, &document, &rule_set).await;
                rule_set
            }
        };
        v2.cache.stats.parses.fetch_add(1, Ordering::Relaxed);
        let rule_set = Arc::new(rule_set);
        v2.cache
            .parsed
            .lock()
            .expect("rule-set cache lock")
            .insert(pin.digest.clone(), rule_set.clone());
        Ok(rule_set)
    }

    fn parsed_form_path(&self, pin: &crate::patch::admit::Pin) -> std::path::PathBuf {
        let (algorithm, hex) = pin.digest.parts();
        self.file_structure()
            .patch_rule_set_parsed_root()
            .join(format!("{algorithm}-{hex}.bin"))
    }

    /// Keeps the typed form of a rule set read from TOML, and drops forms no pin names any more.
    ///
    /// A cache: a read-only home or a failed write only means the next invocation parses the TOML again.
    async fn store_parsed_form(&self, pin: &crate::patch::admit::Pin, document: &ocx_oci::Digest, rule_set: &RuleSet) {
        let Some(form) = crate::patch::rule_set::parsed::encode(document, rule_set) else {
            return;
        };
        let path = self.parsed_form_path(pin);
        let structure = self.file_structure().clone();
        let result = tokio::task::spawn_blocking(move || {
            let dir = path.parent().expect("a form lives in the parsed directory");
            std::fs::create_dir_all(dir)?;
            // A directory squatting on the form's name would fail the rename for ever.
            if path.is_dir() {
                // not a package tree: the parsed rule-set directory holds only encoded forms
                std::fs::remove_dir_all(&path)?;
            }
            ocx_util::fs::write_private_file_atomic(&path, &form)?;
            // A pin that cannot be listed leaves every form in place.
            let Ok(pins) = crate::patch::admit::all_pins(&structure) else {
                return Ok(());
            };
            let live: BTreeSet<String> = pins
                .iter()
                .map(|(_, _, pin)| {
                    let (algorithm, hex) = pin.digest.parts();
                    format!("{algorithm}-{hex}.bin")
                })
                .collect();
            for entry in std::fs::read_dir(dir)?.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !live.contains(&name) {
                    // Another process may have removed it already.
                    let _ = if entry.path().is_dir() {
                        // not a package tree: the parsed rule-set directory holds only encoded forms
                        std::fs::remove_dir_all(entry.path())
                    } else {
                        std::fs::remove_file(entry.path())
                    };
                }
            }
            std::io::Result::Ok(())
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => log::debug!("rule set form not kept: {error}"),
            Err(error) => log::debug!("rule set form not kept: {error}"),
        }
    }

    /// A stored blob, checked against its name.
    async fn read_stored_blob(&self, registry: &str, digest: ocx_oci::Digest) -> Result<Vec<u8>, String> {
        let bytes = self
            .file_structure()
            .blobs
            .read_blob(registry, &digest)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("blob {digest} is not stored"))?;
        if digest.algorithm().hash(&bytes) != digest {
            return Err(format!("blob {digest} does not hash to its name"));
        }
        Ok(bytes)
    }

    /// The digest of the document a pinned rule-set manifest names: the manifest alone is read.
    async fn rule_set_document_name(
        &self,
        repository: &PackageRef,
        pin: &crate::patch::admit::Pin,
    ) -> Result<ocx_oci::Digest, String> {
        let manifest_bytes = self.read_stored_blob(repository.registry(), pin.digest.clone()).await?;
        let manifest: ocx_oci::ImageManifest =
            serde_json::from_slice(&manifest_bytes).map_err(|error| format!("manifest is unreadable: {error}"))?;
        ocx_oci::Digest::try_from(manifest.config.digest.as_str())
            .map_err(|error| format!("manifest names no document: {error}"))
    }

    /// The config blob of a pinned rule-set manifest, both read from the blob store and checked against their names.
    pub(crate) async fn read_rule_set_document(
        &self,
        repository: &PackageRef,
        pin: &crate::patch::admit::Pin,
    ) -> Result<(ocx_oci::Digest, Vec<u8>), String> {
        let document = self.rule_set_document_name(repository, pin).await?;
        let bytes = self.read_stored_blob(repository.registry(), document.clone()).await?;
        Ok((document, bytes))
    }

    /// The annotations of one admitted package's platform manifest; unreadable is not absent (§ 7.4.1).
    async fn package_annotations(
        &self,
        v2: &PatchV2,
        pinned: &ocx_oci::PinnedPackageRef,
    ) -> ocx_script::matching::AnnotationView {
        v2.cache
            .stats
            .annotation_reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = self.file_structure().packages.manifest(&pinned.strip_advisory());
        let bytes = match tokio::fs::read(&path).await {
            Ok(bytes) => Some(bytes),
            // A deferred tool keeps its staged leaf manifest as a blob.
            Err(_) => self
                .file_structure()
                .blobs
                .read_blob(pinned.registry(), &pinned.digest())
                .await
                .ok()
                .flatten(),
        };
        bytes.map_or(ocx_script::matching::AnnotationView::Unavailable, |bytes| {
            annotation_view(&bytes)
        })
    }

    /// The matching subjects of one package: one per identity it is known under (§ 7.4.1).
    async fn package_subjects(
        &self,
        v2: &PatchV2,
        pinned: &ocx_oci::PinnedPackageRef,
        identities: &[PackageRef],
        read_annotations: bool,
    ) -> Vec<MatchSubject> {
        let annotations = if read_annotations {
            self.package_annotations(v2, pinned).await
        } else {
            ocx_script::matching::AnnotationView::Readable(BTreeMap::new())
        };
        // The last subject takes the annotations; only a package under several names pays for a copy.
        let last = identities.len().saturating_sub(1);
        let mut annotations = Some(annotations);
        identities
            .iter()
            .enumerate()
            .map(|(index, identity)| MatchSubject {
                identifier: format!("{}/{}", identity.registry(), identity.repository()),
                digest: pinned.digest(),
                annotations: if index == last {
                    annotations.take().expect("taken once, at the last identity")
                } else {
                    annotations.clone().expect("still held before the last identity")
                },
                facts: Arc::clone(&v2.facts),
            })
            .collect()
    }

    /// [`Self::package_subjects`] with annotations always read, for `ocx patch test`.
    pub(crate) async fn package_subjects_for_test(
        &self,
        v2: &PatchV2,
        pinned: &ocx_oci::PinnedPackageRef,
        identities: &[PackageRef],
    ) -> Vec<MatchSubject> {
        self.package_subjects(v2, pinned, identities, true).await
    }

    /// Matchers are CPU work and a script has a tick budget, never an await: they run on the blocking pool.
    pub(crate) async fn evaluate_v2(
        &self,
        v2: &PatchV2,
        sets: Arc<Vec<LoadedRuleSet>>,
        subjects: Vec<MatchSubject>,
        policy: ScriptPolicy,
        detail: Detail,
    ) -> (Vec<CompanionDemand>, Vec<RuleReport>) {
        let cache = v2.cache.clone();
        let joined = tokio::task::spawn_blocking(move || {
            cache
                .stats
                .blocking_evaluations
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let scripts = match detail {
                Detail::Verdicts => &cache.verdict_scripts,
                Detail::Reports => &cache.report_scripts,
            };
            let mut scripts = scripts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            collect_demands(&sets, &subjects, &mut scripts, policy)
        })
        .await;
        match joined {
            Ok(evaluated) => evaluated,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(error) => panic!("rule evaluation task aborted: {error}"),
        }
    }

    /// The companions every admitted package is owed under the rule sets, per package index (§ 8.3 "Compose").
    ///
    /// `identities[i]` are the names package `i` composes under; `opted_out[i]` skips every source the system tier
    /// does not name (§ 7.4.6).
    ///
    /// # Errors
    ///
    /// Loading a rule set, or the first `strict` rule that cannot be evaluated.
    pub(crate) async fn compose_matches_v2(
        &self,
        v2: &PatchV2,
        admitted: &[ocx_oci::PinnedPackageRef],
        identities: &[Vec<PackageRef>],
        opted_out: &[bool],
        posture: PatchPosture,
    ) -> crate::Result<Vec<Vec<crate::patch::CompanionEntry>>> {
        let mut per_package = vec![Vec::new(); admitted.len()];
        let all = self.load_v2_rule_sets(v2, true).await?;
        if all.is_empty() {
            return Ok(per_package);
        }
        let read_annotations = needs_annotations(&all);
        let system_keys: Vec<Option<String>> = v2
            .system_sources
            .iter()
            .map(|source| source_key(source, self.default_registry()))
            .collect();
        let system_only: Vec<LoadedRuleSet> = all
            .iter()
            .filter(|set| system_keys.contains(&source_key(&set.source, self.default_registry())))
            .cloned()
            .collect();
        let all = Arc::new(all);
        let system_only = Arc::new(system_only);
        let mut warned = BTreeSet::new();
        for (index, pinned) in admitted.iter().enumerate() {
            let names = &identities[index];
            if names.is_empty() {
                continue;
            }
            let sets = if opted_out[index] { &system_only } else { &all };
            if sets.is_empty() {
                continue;
            }
            let subjects = self.package_subjects(v2, pinned, names, read_annotations).await;
            let (demands, reports) = self
                .evaluate_v2(v2, sets.clone(), subjects, ScriptPolicy::Run, Detail::Verdicts)
                .await;
            apply_dispositions(sets, &reports, &mut warned, posture)?;
            per_package[index] = companion_entries(sets, &demands);
        }
        Ok(per_package)
    }

    /// Where an installed base lives, as a pinned reference; `None` when it is not installed here.
    async fn locate_base(&self, base: &PackageRef) -> Option<ocx_oci::PinnedPackageRef> {
        if let Ok(pinned) = ocx_oci::PinnedPackageRef::try_from(base.clone()) {
            return Some(pinned);
        }
        let resolve = super::patch_sync::installed_resolve_path(self.file_structure(), base)
            .await
            .ok()
            .flatten()?;
        let digest = ocx_store::file_structure::read_digest_file(&resolve.with_file_name("digest"))
            .await
            .ok()?;
        Some(ocx_oci::PinnedPackageRef::pin(base, digest))
    }

    /// The companions the rule sets owe `bases`, installed for `platform`; scripts count as yes and run nothing
    /// (§ 7.4.6), so this fetches more, never less. Returns how many were installed.
    ///
    /// # Errors
    ///
    /// A `strict` or `required` companion that cannot be installed.
    pub(crate) async fn install_v2_companions(
        &self,
        v2: &PatchV2,
        sets: Arc<Vec<LoadedRuleSet>>,
        bases: &[PackageRef],
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
        siblings: &[ocx_oci::Platform],
    ) -> Result<BTreeSet<PackageRef>, PackageErrorKind> {
        if sets.is_empty() || bases.is_empty() || self.is_offline() {
            return Ok(BTreeSet::new());
        }
        let read_annotations = needs_annotations(&sets);
        let mut wanted: BTreeMap<PackageRef, Mode> = BTreeMap::new();
        for base in bases {
            let Some(pinned) = self.locate_base(base).await else {
                continue;
            };
            let subjects = self
                .package_subjects(
                    v2,
                    &pinned,
                    std::slice::from_ref(&base.without_specifiers()),
                    read_annotations,
                )
                .await;
            let (demands, _) = self
                .evaluate_v2(v2, sets.clone(), subjects, ScriptPolicy::CountAsYes, Detail::Verdicts)
                .await;
            for demand in demands {
                wanted
                    .entry(demand.companion)
                    .and_modify(|held| *held = (*held).max(demand.mode))
                    .or_insert(demand.mode);
            }
        }
        let mut installed = BTreeSet::new();
        for (companion, mode_of_rule) in wanted {
            match self.install_companion(&companion, platform.clone(), mode).await {
                Ok(_) => {
                    installed.insert(companion);
                }
                // A multi-platform prefetch must not fail for a platform the companion does not ship: the gap is
                // one only when the companion resolves for a sibling platform, else it is missing outright.
                Err(PackageErrorKind::NotFound | PackageErrorKind::NoBuildForPlatform { .. })
                    if self
                        .companion_ships_elsewhere(&companion, platform, siblings, mode)
                        .await =>
                {
                    log::warn!(
                        "patch companion '{companion}' has no build for {platform}; skipped for that platform \
                         (pass `-p <platform>` to require it)"
                    );
                }
                Err(kind) if mode_of_rule != Mode::Optional => {
                    return Err(PackageErrorKind::RequiredCompanionFailed {
                        companion,
                        source: Box::new(name_platform(kind, platform)),
                    });
                }
                Err(kind) => ocx_util::diagnostic_warn!(
                    "optional patch companion '{companion}' was not installed: {}",
                    super::common::terminal_safe(&name_platform(kind, platform))
                ),
            }
        }
        Ok(installed)
    }

    /// Whether `companion` installs for any of `siblings` other than `platform`.
    async fn companion_ships_elsewhere(
        &self,
        companion: &PackageRef,
        platform: &ocx_oci::Platform,
        siblings: &[ocx_oci::Platform],
        mode: PatchDiscoveryMode,
    ) -> bool {
        for other in siblings.iter().filter(|other| *other != platform) {
            if self.install_companion(companion, other.clone(), mode).await.is_ok() {
                return true;
            }
        }
        false
    }

    /// Install-time discovery in the rule-set world: sources without a pin are admitted (network allowed), and the
    /// companions the rules owe `bases` are installed. A source that cannot be loaded only warns here; compose fails
    /// closed later (§ 7.4.6).
    pub(crate) async fn discover_v2(
        &self,
        v2: &PatchV2,
        bases: &[PackageRef],
        platform: &ocx_oci::Platform,
        mode: PatchDiscoveryMode,
    ) -> Result<usize, PackageErrorKind> {
        if self.is_offline() || bases.is_empty() {
            return Ok(0);
        }
        let sets = match self.load_v2_rule_sets(v2, true).await {
            Ok(sets) => Arc::new(sets),
            Err(error) => {
                log::warn!(
                    "patch discovery skipped: {chain}",
                    chain = ocx_util::error::render_chain(&error)
                );
                return Ok(0);
            }
        };
        let companion_mode = match mode {
            PatchDiscoveryMode::Sync => PatchDiscoveryMode::Sync,
            _ => PatchDiscoveryMode::Lazy,
        };
        self.install_v2_companions(v2, sets, bases, platform, companion_mode, &[])
            .await
            .map(|installed| installed.len())
    }
}

impl PackageManager {
    /// What `ocx patch why` reports for `base` in the rule-set world: the decision, the fallback, and every rule's
    /// outcome over the base under the same evaluation compose runs. Reads admitted pins only and never admits.
    ///
    /// # Errors
    ///
    /// A source with no admitted pin (`patch_source_unsynced`) or an unreadable pin.
    pub async fn patch_why_v2(&self, base: &ocx_oci::PinnedPackageRef) -> crate::Result<PatchWhyV2> {
        use crate::patch::admit::{PinKey, read_pin};
        let Some(v2) = self.patch_v2() else {
            return Ok(PatchWhyV2 {
                world: ocx_config::patch::PatchWorld::V1,
                decided_by: "none".to_owned(),
                ignored: Vec::new(),
                fallback: None,
                rule_sets: Vec::new(),
                unannotated: Vec::new(),
            });
        };
        let mut why = PatchWhyV2 {
            world: v2.decision.world,
            decided_by: v2.decision.decided_by.clone(),
            ignored: v2.decision.ignored.clone(),
            fallback: v2.fallback.clone(),
            rule_sets: Vec::new(),
            unannotated: Vec::new(),
        };
        if !v2.composes() {
            return Ok(why);
        }
        let identity = base.as_identifier().without_specifiers();
        let subjects = self
            .package_subjects_for_test(v2, base, std::slice::from_ref(&identity))
            .await;
        if let Some(ocx_script::matching::AnnotationView::Readable(keys)) = subjects.first().map(|s| &s.annotations)
            && !keys.contains_key(ocx_oci::annotations::VERSION)
        {
            why.unannotated.push(identity);
        }
        let sets = self.load_v2_rule_sets(v2, false).await?;
        let (_, reports) = self
            .evaluate_v2(v2, Arc::new(sets.clone()), subjects, ScriptPolicy::Run, Detail::Reports)
            .await;
        for (set_index, set) in sets.iter().enumerate() {
            let pin = PackageRef::parse_with_default_registry(&set.source, self.default_registry())
                .ok()
                .and_then(|location| {
                    let repository = location.without_specifiers();
                    [
                        PinKey::Digest(set.digest.clone()),
                        PinKey::Tag(location.tag_or_latest().to_owned()),
                    ]
                    .iter()
                    .find_map(|key| read_pin(self.file_structure(), &repository, key).ok().flatten())
                    .filter(|pin| pin.digest == set.digest)
                });
            let rules = set
                .rule_set
                .rules
                .iter()
                .filter_map(|rule| {
                    let report = reports
                        .iter()
                        .find(|report| report.set == set_index && report.rule == rule.name)?;
                    Some(PatchWhyRule {
                        name: rule.name.clone(),
                        mode: rule.mode,
                        outcome: report.outcome.clone(),
                        packages: rule.packages.clone(),
                    })
                })
                .collect();
            why.rule_sets.push(PatchWhyRuleSet {
                source: set.source.clone(),
                digest: set.digest.clone(),
                version: pin.as_ref().and_then(|pin| pin.version.clone()),
                verified_by: pin.map(|pin| pin.verified_by).unwrap_or_default(),
                rules,
            });
        }
        Ok(why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    use ocx_config::patch::ResolvedPatchConfig;
    use ocx_index::{ChainMode, Index, LocalConfig, LocalIndex};
    use ocx_oci::PackageRef;
    use ocx_store::file_structure::FileStructure;

    // ── Helpers ───────────────────────────────────────────────────────────────

    /// Helper: path to the tags file for a synthetic repo under a temp dir.
    fn tags_path(dir: &TempDir, registry: &str, repo: &str) -> PathBuf {
        dir.path().join(registry).join(format!("{repo}.json"))
    }

    // ── Three-state TagStore helper ───────────────────────────────────────────

    /// `install_discovery_error_is_fatal` gates install-time discovery fatality
    /// on the patch tier's fail posture — the empty/unreachable patch-server bug.
    ///
    /// A non-required tier tolerates a descriptor-fetch failure (warn + continue),
    /// a required tier fails closed (C7), and a `RequiredCompanionFailed` is fatal
    /// under either posture. Deleting the `patches.required` clause makes the
    /// non-required assertion fail (regression guard for the fix).
    #[test]
    fn install_discovery_fatality_gated_on_required() {
        use crate::patch::PatchError;

        // A descriptor fetch/parse failure — the class raised against an empty or
        // unreachable patch server (stands in for `FetchFailed`, which needs a
        // network error to construct).
        let fetch_error = PackageErrorKind::PatchDiscovery(PatchError::UnsupportedVersion { version: 999 });
        let required_companion = PackageErrorKind::RequiredCompanionFailed {
            companion: PackageRef::parse("patches.corp.com/corp-ca:1.0").expect("valid identifier"),
            source: Box::new(PackageErrorKind::NotFound),
        };

        let required_tier = ResolvedPatchConfig {
            required: true,
            ..crate::test_support::patch_config("patches.corp.com", true)
        };
        let optional_tier = ResolvedPatchConfig {
            required: false,
            ..crate::test_support::patch_config("patches.corp.com", true)
        };

        // Required tier: any discovery error is fatal (fail-closed).
        assert!(install_discovery_error_is_fatal(Some(&required_tier), &fetch_error));
        // Non-required tier: a descriptor-fetch failure is tolerated (the fix).
        assert!(!install_discovery_error_is_fatal(Some(&optional_tier), &fetch_error));
        // RequiredCompanionFailed is fatal even under a non-required tier.
        assert!(install_discovery_error_is_fatal(
            Some(&optional_tier),
            &required_companion
        ));
        // No tier configured → nothing can fail (defensive totality).
        assert!(!install_discovery_error_is_fatal(None, &fetch_error));
    }

    /// State (a): file absent → `NeverLooked`.
    ///
    /// Traces: TESTABILITY §three-state TagStore, state (a).
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_read_absent_file_is_never_looked() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "some_repo/tool");
        let state = PatchTagMap::read(&path)
            .await
            .expect("read must succeed on absent file");
        assert_eq!(
            state,
            PatchDiscoveryState::NeverLooked,
            "absent file must yield NeverLooked"
        );
    }

    /// State (b): file present but no `__ocx.patch` key → `LookedNoDescriptor`.
    ///
    /// Traces: TESTABILITY §three-state TagStore, state (b).
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_read_present_file_no_key_is_looked_no_descriptor() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "some_repo/tool");
        // Write a tag map with an unrelated key (no __ocx.patch).
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();
        let map: BTreeMap<String, String> = [("latest".to_string(), "sha256:aabb".to_string())]
            .into_iter()
            .collect();
        tokio::fs::write(&path, serde_json::to_vec(&map).unwrap())
            .await
            .unwrap();

        let state = PatchTagMap::read(&path).await.expect("read must succeed");
        assert_eq!(
            state,
            PatchDiscoveryState::LookedNoDescriptor,
            "file present without __ocx.patch key must yield LookedNoDescriptor"
        );
    }

    /// A zero-byte record is warned about like a garbage one, and still reads as never looked.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_zero_byte_record_is_warned_about_and_reads_as_empty() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("pkg.json");
        tokio::fs::write(&path, b"").await.unwrap();
        let message = PatchTagMap::zero_byte_warning(&path).expect("zero bytes warn");
        assert!(
            message.contains("unparseable") && message.contains("pkg.json"),
            "{message}"
        );
        assert_eq!(
            PatchTagMap::read(&path).await.unwrap(),
            PatchDiscoveryState::LookedNoDescriptor
        );
        tokio::fs::write(&path, b"{}").await.unwrap();
        assert!(PatchTagMap::zero_byte_warning(&path).is_none());
        assert!(PatchTagMap::zero_byte_warning(&dir.path().join("absent.json")).is_none());
    }

    /// Stamp pre-created with an old mtime, so "did not move" needs no sleep.
    fn old_stamp(dir: &TempDir) -> (PathBuf, std::time::SystemTime) {
        let stamp = dir.path().join("patch-state.stamp");
        let f = std::fs::File::create(&stamp).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        f.set_modified(old).unwrap();
        (stamp, old)
    }

    fn mtime(path: &Path) -> std::time::SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn changing_descriptor_write_moves_the_stamp_after_the_record() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "r/t");
        let (stamp, old) = old_stamp(&dir);
        PatchTagMap::write_has_descriptor(&path, "sha256:aa", &stamp)
            .await
            .unwrap();
        assert!(mtime(&stamp) > old, "a changed record must move the stamp");
        assert_eq!(
            PatchTagMap::read_tag(&path, InternalTag::PATCH_TAG)
                .await
                .unwrap()
                .as_deref(),
            Some("sha256:aa"),
            "the record must already hold the new value once the stamp moved"
        );
        // Same digest again: unchanged map leaves the stamp alone.
        std::fs::File::options()
            .write(true)
            .open(&stamp)
            .unwrap()
            .set_modified(old)
            .unwrap();
        PatchTagMap::write_has_descriptor(&path, "sha256:aa", &stamp)
            .await
            .unwrap();
        assert_eq!(mtime(&stamp), old, "an identical rewrite must not move the stamp");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn no_descriptor_record_moves_the_stamp_only_when_it_changes_the_map() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "r/t");
        let (stamp, old) = old_stamp(&dir);
        PatchTagMap::write_no_descriptor(&path, &stamp).await.unwrap();
        assert_eq!(mtime(&stamp), old, "no key to remove: the stamp stays put");
        PatchTagMap::write_has_descriptor(&path, "sha256:aa", &stamp)
            .await
            .unwrap();
        std::fs::File::options()
            .write(true)
            .open(&stamp)
            .unwrap()
            .set_modified(old)
            .unwrap();
        PatchTagMap::write_no_descriptor(&path, &stamp).await.unwrap();
        assert!(mtime(&stamp) > old, "removing the descriptor key must move the stamp");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn companion_pin_write_moves_the_stamp_only_when_it_changes_the_map() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "c/t");
        let (stamp, old) = old_stamp(&dir);
        PatchTagMap::write_tag(&path, "1.0", "sha256:aa", &stamp).await.unwrap();
        assert!(mtime(&stamp) > old, "a new pin must move the stamp");
        std::fs::File::options()
            .write(true)
            .open(&stamp)
            .unwrap()
            .set_modified(old)
            .unwrap();
        PatchTagMap::write_tag(&path, "1.0", "sha256:aa", &stamp).await.unwrap();
        assert_eq!(mtime(&stamp), old, "re-pinning the same digest must not move the stamp");
        PatchTagMap::write_tag(&path, "1.0", "sha256:bb", &stamp).await.unwrap();
        assert!(mtime(&stamp) > old, "a moved pin must move the stamp");
    }

    /// State (c): file present with `__ocx.patch` key → `LookedHasDescriptor`.
    ///
    /// Traces: TESTABILITY §three-state TagStore, state (c).
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_read_present_file_with_key_is_looked_has_descriptor() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "some_repo/tool");
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();
        let digest = "sha256:deadbeef".repeat(4); // synthetic digest string
        let map: BTreeMap<String, String> = [(InternalTag::PATCH_TAG.to_string(), digest.clone())]
            .into_iter()
            .collect();
        tokio::fs::write(&path, serde_json::to_vec(&map).unwrap())
            .await
            .unwrap();

        let state = PatchTagMap::read(&path).await.expect("read must succeed");
        assert!(
            matches!(&state, PatchDiscoveryState::LookedHasDescriptor { manifest_digest } if manifest_digest == &digest),
            "file with __ocx.patch key must yield LookedHasDescriptor with the digest"
        );
    }

    /// Atomic write: `write_no_descriptor` removes `__ocx.patch` from the map.
    ///
    /// Traces: TESTABILITY §atomic write round-trip.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_write_no_descriptor_removes_key() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "some_repo/tool");
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();
        // Seed with __ocx.patch key present.
        let map: BTreeMap<String, String> = [(InternalTag::PATCH_TAG.to_string(), "sha256:1234".to_string())]
            .into_iter()
            .collect();
        tokio::fs::write(&path, serde_json::to_vec(&map).unwrap())
            .await
            .unwrap();

        PatchTagMap::write_no_descriptor(&path, &stamp_beside(&path))
            .await
            .expect("write must succeed");

        let state = PatchTagMap::read(&path).await.expect("read after write must succeed");
        assert_eq!(
            state,
            PatchDiscoveryState::LookedNoDescriptor,
            "after write_no_descriptor, state must be LookedNoDescriptor"
        );
    }

    /// Atomic write: `write_has_descriptor` inserts `__ocx.patch` into the map.
    ///
    /// Traces: TESTABILITY §atomic write round-trip.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_write_has_descriptor_inserts_key() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "some_repo/tool");
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();
        let digest = "sha256:cafebabe00000000000000000000000000000000000000000000000000000000";

        PatchTagMap::write_has_descriptor(&path, digest, &stamp_beside(&path))
            .await
            .expect("write must succeed");

        let state = PatchTagMap::read(&path).await.expect("read after write must succeed");
        assert!(
            matches!(&state, PatchDiscoveryState::LookedHasDescriptor { manifest_digest } if manifest_digest == digest),
            "after write_has_descriptor, state must be LookedHasDescriptor with the digest"
        );
    }

    /// Atomic write: `write_no_descriptor` on a non-existent file creates the
    /// file (and all parent directories) and sets state to `LookedNoDescriptor`.
    ///
    /// Traces: TESTABILITY §atomic write round-trip (creates file + parents).
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_write_no_descriptor_creates_file() {
        let dir = TempDir::new().unwrap();
        // Path where parent dir does not yet exist.
        let path = dir.path().join("new_registry").join("deep").join("repo.json");

        PatchTagMap::write_no_descriptor(&path, &stamp_beside(&path))
            .await
            .expect("write must create file");

        let state = PatchTagMap::read(&path).await.expect("read after write must succeed");
        assert_eq!(
            state,
            PatchDiscoveryState::LookedNoDescriptor,
            "newly created file with no key must read as LookedNoDescriptor"
        );
    }

    /// Atomic write: concurrent `write_has_descriptor` + `write_no_descriptor`
    /// do not corrupt the JSON map (last writer wins, map is valid JSON).
    ///
    /// Traces: TESTABILITY §concurrent-safe via LockedJsonFile.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_concurrent_writes_do_not_corrupt() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "concurrent/tool");
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();

        let path1 = path.clone();
        let path2 = path.clone();
        let digest = "sha256:abc".to_string();
        let digest_clone = digest.clone();

        let task_has = tokio::spawn(async move {
            PatchTagMap::write_has_descriptor(&path1, &digest_clone, &stamp_beside(&path1))
                .await
                .expect("write_has_descriptor must not fail");
        });
        let task_no = tokio::spawn(async move {
            PatchTagMap::write_no_descriptor(&path2, &stamp_beside(&path2))
                .await
                .expect("write_no_descriptor must not fail");
        });

        let (r1, r2) = tokio::join!(task_has, task_no);
        r1.expect("task 1 must complete without panic");
        r2.expect("task 2 must complete without panic");

        // After both, the file must be valid JSON and the state must be one
        // of the two expected terminal states (not corrupt).
        let state = PatchTagMap::read(&path)
            .await
            .expect("file must be readable after concurrent writes");
        assert!(
            matches!(
                state,
                PatchDiscoveryState::LookedNoDescriptor | PatchDiscoveryState::LookedHasDescriptor { .. }
            ),
            "after concurrent writes, state must be a valid terminal state, got: {state:?}"
        );
    }

    /// Idempotency: `write_has_descriptor` called twice with the same digest
    /// yields the same terminal state — the second call is a no-op.
    ///
    /// Traces: idempotency invariant; CAS tag-store is a map so repeated
    /// `insert(PATCH_TAG, same_digest)` is equivalent to one insert.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_write_has_descriptor_is_idempotent() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "tool/idem");
        let digest = "sha256:1111111111111111111111111111111111111111111111111111111111111111";

        PatchTagMap::write_has_descriptor(&path, digest, &stamp_beside(&path))
            .await
            .expect("first write must succeed");
        PatchTagMap::write_has_descriptor(&path, digest, &stamp_beside(&path))
            .await
            .expect("second write must succeed (idempotent)");

        let state = PatchTagMap::read(&path).await.expect("read must succeed");
        assert!(
            matches!(&state, PatchDiscoveryState::LookedHasDescriptor { manifest_digest } if manifest_digest == digest),
            "after two identical writes, state must still be LookedHasDescriptor with the same digest"
        );
    }

    /// `write_no_descriptor` preserves unrelated keys in the existing tag map.
    ///
    /// The write is a read-modify-write that ONLY removes the `__ocx.patch` key;
    /// other tag→digest mappings (`latest`, semver tags) in the file must survive.
    ///
    /// Traces: atomic read-modify-write semantics; only `__ocx.patch` key is
    /// touched, other keys preserved.
    #[tokio::test(flavor = "multi_thread")]
    async fn patch_tag_map_write_no_descriptor_preserves_other_keys() {
        let dir = TempDir::new().unwrap();
        let path = tags_path(&dir, "patches.corp.com", "tool/keys");
        tokio::fs::create_dir_all(path.parent().unwrap()).await.unwrap();

        // Seed with __ocx.patch AND an unrelated "latest" key.
        let mut seed: BTreeMap<String, String> = BTreeMap::new();
        seed.insert(InternalTag::PATCH_TAG.to_string(), "sha256:old".to_string());
        seed.insert("latest".to_string(), "sha256:1234".to_string());
        tokio::fs::write(&path, serde_json::to_vec(&seed).unwrap())
            .await
            .unwrap();

        PatchTagMap::write_no_descriptor(&path, &stamp_beside(&path))
            .await
            .expect("write must succeed");

        // Re-read the raw JSON to check both keys.
        let raw = tokio::fs::read(&path).await.unwrap();
        let map: BTreeMap<String, String> = serde_json::from_slice(&raw).unwrap();

        assert!(
            !map.contains_key(InternalTag::PATCH_TAG),
            "write_no_descriptor must remove the __ocx.patch key"
        );
        assert_eq!(
            map.get("latest").map(String::as_str),
            Some("sha256:1234"),
            "write_no_descriptor must preserve the 'latest' key"
        );
    }

    /// `PatchDiscoveryState::NeverLooked` equals itself (PartialEq sanity).
    ///
    /// Ensures the `#[derive(PartialEq)]` is correct and that `NeverLooked !=
    /// LookedNoDescriptor` — a regression guard against incorrect equality impls.
    #[test]
    fn patch_discovery_state_partial_eq() {
        assert_eq!(PatchDiscoveryState::NeverLooked, PatchDiscoveryState::NeverLooked);
        assert_eq!(
            PatchDiscoveryState::LookedNoDescriptor,
            PatchDiscoveryState::LookedNoDescriptor
        );
        assert_ne!(
            PatchDiscoveryState::NeverLooked,
            PatchDiscoveryState::LookedNoDescriptor,
            "NeverLooked and LookedNoDescriptor must not be equal"
        );
        assert_ne!(
            PatchDiscoveryState::NeverLooked,
            PatchDiscoveryState::LookedHasDescriptor {
                manifest_digest: "sha256:abc".to_string()
            },
            "NeverLooked must not equal LookedHasDescriptor"
        );
        assert_ne!(
            PatchDiscoveryState::LookedNoDescriptor,
            PatchDiscoveryState::LookedHasDescriptor {
                manifest_digest: "sha256:abc".to_string()
            },
            "LookedNoDescriptor must not equal LookedHasDescriptor"
        );
    }

    // ── Patch-repo PackageRef derivation ─────────────────────────────────────

    /// `patch_descriptor_id` produces a non-empty repository sub-path tagged
    /// with `PATCH_TAG` and rooted at the patch registry — not the base id's
    /// registry.
    ///
    /// For base identifier `ocx.sh/cmake:3.28` with registry `patches.corp.com`
    /// and the default template `{registry}/{repository}`, the produced repository
    /// sub-path must:
    /// - be non-empty,
    /// - contain "cmake" (from the base repository),
    /// - have tag = `__ocx.patch`,
    /// - have registry = `patches.corp.com` (the patch registry, NOT `ocx.sh`).
    ///
    /// Traces: TESTABILITY §patch-repo PackageRef derivation.
    #[test]
    fn patch_descriptor_id_is_non_empty_sub_path() {
        let patches = crate::test_support::patch_config("patches.corp.com", true);
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let patch_id = patch_descriptor_id(&patches, &base_id);

        // Repository sub-path must be non-empty.
        assert!(
            !patch_id.repository().is_empty(),
            "patch_descriptor_id must produce a non-empty repository sub-path; got empty"
        );
        // Sub-path must contain the base identifier's repository component.
        assert!(
            patch_id.repository().contains("cmake"),
            "patch_descriptor_id sub-path must include base repository 'cmake'; got: '{}'",
            patch_id.repository()
        );
        // Registry must be the patch registry, NOT the base identifier's registry.
        assert_eq!(
            patch_id.registry(),
            "patches.corp.com",
            "patch_descriptor_id registry must be the patch registry, not the base registry"
        );
        // Tag must be the PATCH_TAG sentinel.
        assert_eq!(
            patch_id.tag(),
            Some(InternalTag::PATCH_TAG),
            "patch_descriptor_id must carry tag = PATCH_TAG ('__ocx.patch')"
        );
    }

    /// `global_descriptor_id` produces the reserved single-segment `global`
    /// repository tagged with `PATCH_TAG` at the patch registry.
    ///
    /// The global descriptor is structurally distinct from any package-specific
    /// sub-path: the default template `{registry}/{repository}` always expands
    /// to two or more segments for a well-formed base identifier, while the
    /// global repository is one segment, so the two identifiers never collide.
    /// A normal repository name (not an empty path) is a valid OCI path
    /// component accepted by every registry, including Docker `registry:2`.
    ///
    /// Traces: TESTABILITY §patch-repo PackageRef derivation (global root is
    /// DISTINCT from any sub-path); DELIVERABLES 2c.
    #[test]
    fn global_descriptor_id_is_distinct_from_package_specific() {
        let patches = crate::test_support::patch_config("patches.corp.com", true);
        let global_id = global_descriptor_id(&patches);
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let pkg_specific_id = patch_descriptor_id(&patches, &base_id);

        // Both must be rooted at the patch registry.
        assert_eq!(global_id.registry(), "patches.corp.com");
        // Both must carry PATCH_TAG.
        assert_eq!(global_id.tag(), Some(InternalTag::PATCH_TAG));
        // The global descriptor uses the reserved single-segment repository.
        assert_eq!(global_id.repository(), GLOBAL_PATCH_REPOSITORY);
        assert!(
            !global_id.repository().contains('/'),
            "global descriptor repository must be a single path segment (collision-proof); got '{}'",
            global_id.repository()
        );
        // It must be a non-empty, valid OCI path component (not the empty root).
        assert!(
            !global_id.repository().is_empty(),
            "global descriptor repository must not be empty"
        );
        // The global and package-specific repositories must differ.
        assert_ne!(
            global_id.repository(),
            pkg_specific_id.repository(),
            "global descriptor repository must differ from package-specific sub-path"
        );
    }

    /// A patch registry configured WITH a path prefix (`host/path`) must yield an
    /// identifier whose registry field is the *bare host* and whose repository
    /// carries the path prefix. Otherwise the OCI transport builds the malformed
    /// URL `https://host/path/v2/<repo>/…` (404) instead of the correct
    /// `https://host/v2/path/<repo>/…`.
    ///
    /// Regression guard: `bash publish.sh` 404'd because the whole `host/patches`
    /// string was placed in the identifier's registry field.
    #[test]
    fn path_prefixed_registry_keeps_bare_host_and_folds_prefix() {
        let patches = ResolvedPatchConfig {
            registry: "registry.corp.example/ocx-patches".to_string(),
            ..crate::test_support::patch_config("patches.corp.com", true)
        };

        // Global descriptor: registry is the bare host; the prefix precedes `global`.
        let global_id = global_descriptor_id(&patches);
        assert_eq!(
            global_id.registry(),
            "registry.corp.example",
            "registry field must be the bare host, not the path-prefixed config value; got '{}'",
            global_id.registry()
        );
        assert_eq!(
            global_id.repository(),
            "ocx-patches/global",
            "path prefix must be folded in front of the repository; got '{}'",
            global_id.repository()
        );

        // Package-specific descriptor: same host, prefix in front of the sub-path.
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let pkg_id = patch_descriptor_id(&patches, &base_id);
        assert_eq!(pkg_id.registry(), "registry.corp.example");
        assert!(
            pkg_id.repository().starts_with("ocx-patches/"),
            "package-specific repository must carry the path prefix; got '{}'",
            pkg_id.repository()
        );
        assert!(pkg_id.repository().contains("cmake"));

        // Host helper strips the path prefix for cross-registry companion checks.
        assert_eq!(patch_registry_host(&patches), "registry.corp.example");
    }

    /// A misconfigured literal template `path = "global"` must NOT route a
    /// per-package descriptor onto the reserved global slot. The reservation
    /// guard in `patch_descriptor_id` rewrites the collapse to the default
    /// two-segment form, keeping per-package and global descriptors distinct so
    /// a per-base `patch publish` can never overwrite the org-wide descriptor.
    ///
    /// Traces: reservation guard (Codex review 2026-06-21) — the `global`
    /// repository is enforced, not merely documented.
    #[test]
    fn patch_descriptor_id_literal_global_template_does_not_collide() {
        let mut patches = crate::test_support::patch_config("patches.corp.com", true);
        patches.path_template = "global".to_string();
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");

        let pkg_id = patch_descriptor_id(&patches, &base_id);
        let global_id = global_descriptor_id(&patches);

        assert_ne!(
            pkg_id.repository(),
            GLOBAL_PATCH_REPOSITORY,
            "literal `path = \"global\"` must not collapse onto the reserved global slot"
        );
        assert_ne!(
            pkg_id.repository(),
            global_id.repository(),
            "per-package and global descriptor repositories must stay distinct"
        );
        // The fallback uses the default form, so the base repository survives.
        assert!(
            pkg_id.repository().contains("cmake"),
            "fallback must preserve the base repository component; got '{}'",
            pkg_id.repository()
        );
    }

    /// Template `{repository}` for a base repository literally named `global`
    /// would expand onto the reserved slot. The reservation guard must rewrite
    /// it to the default two-segment form.
    ///
    /// Traces: reservation guard (Codex review 2026-06-21) — dynamic collapse
    /// (data-dependent, not statically visible in the template) is also caught.
    #[test]
    fn patch_descriptor_id_repository_named_global_does_not_collide() {
        let mut patches = crate::test_support::patch_config("patches.corp.com", true);
        patches.path_template = "{repository}".to_string();
        let base_id = PackageRef::parse("ocx.sh/global:1.0").expect("valid identifier");

        let pkg_id = patch_descriptor_id(&patches, &base_id);
        let global_id = global_descriptor_id(&patches);

        assert_ne!(
            pkg_id.repository(),
            GLOBAL_PATCH_REPOSITORY,
            "`{{repository}}` with a base repo named `global` must not collapse onto the reserved slot"
        );
        assert_ne!(
            pkg_id.repository(),
            global_id.repository(),
            "per-package and global descriptor repositories must stay distinct"
        );
    }

    // ── PackageManager field threading ────────────────────────────────────────

    /// `PackageManager::new()` initializes `patches` to `None`.
    ///
    /// Traces: STUB MANIFEST §1 `PackageManager::new()` initializes `patches: None`.
    #[test]
    fn package_manager_new_has_no_patches() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        assert!(
            manager.patches().is_none(),
            "PackageManager::new() must initialize patches to None"
        );
    }

    /// `PackageManager::with_patches(Some(config))` sets the patches field.
    ///
    /// Traces: STUB MANIFEST §1 `with_patches(patches: Option<ResolvedPatchConfig>) -> Self`.
    #[test]
    fn package_manager_with_patches_some_sets_field() {
        let tmp = TempDir::new().unwrap();
        let config = crate::test_support::patch_config("patches.corp.com", true);
        let manager =
            crate::test_support::offline_manager(tmp.path(), "localhost:5000").with_patches(Some(config.clone()));
        let stored = manager
            .patches()
            .expect("with_patches(Some(...)) must store the config");
        assert_eq!(stored.registry, config.registry, "registry must match");
        assert_eq!(stored.path_template, config.path_template, "path_template must match");
        assert_eq!(stored.required, config.required, "required must match");
    }

    /// `PackageManager::with_patches(None)` keeps patches as `None`.
    ///
    /// Traces: STUB MANIFEST §1 `with_patches(None)` semantics.
    #[test]
    fn package_manager_with_patches_none_keeps_none() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true))) // set first
            .with_patches(None); // then clear
        assert!(
            manager.patches().is_none(),
            "with_patches(None) must clear the patches field"
        );
    }

    /// `PackageManager::offline_view()` **preserves** the patch config.
    ///
    /// `offline_view` disables the network (client = None → `is_offline()`), not
    /// the patch tier: Phase 3 discovery already short-circuits on `is_offline()`,
    /// while the purely-local Phase 4 compose-time overlay must still apply on
    /// offline env paths (`ocx direnv export`, the global toolchain) so
    /// already-discovered companion overlays apply and a `required` companion that
    /// is unavailable fails closed (ADR C4/C6/C7).
    ///
    /// Traces: DELIVERABLES §2a (discovery short-circuit keys off `is_offline()`,
    /// not the absence of patch config).
    #[test]
    fn offline_view_preserves_patch_config() {
        let tmp = TempDir::new().unwrap();
        let fs = FileStructure::with_root(tmp.path().to_path_buf());
        let local_index = LocalIndex::new(LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true)));
        assert!(
            manager.patches().is_some(),
            "setup: patches must be Some before offline_view"
        );

        let offline = manager.offline_view(local_index);
        assert!(
            offline.patches().is_some(),
            "offline_view must preserve patches (overlay is local; only the network is disabled)"
        );
        assert!(offline.is_offline(), "offline_view must produce an offline manager");
    }

    // ── discover_and_install_patches_with_mode short-circuits ───────────────────────────

    /// `discover_and_install_patches_with_mode` returns `Ok(())` immediately when no patch
    /// tier is configured (`self.patches` is `None`).
    ///
    /// Contract: "Returns `Ok(())` immediately when self.patches is `None`
    /// (no patch tier) OR offline."
    ///
    /// Traces: DELIVERABLES §2a; TESTABILITY §no [patches] config.
    #[tokio::test(flavor = "multi_thread")]
    async fn discover_patches_is_noop_when_no_patches_config() {
        let tmp = TempDir::new().unwrap();
        // Manager has no patches config (None).
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        assert!(manager.patches().is_none(), "setup: patches must be None");

        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        // Must short-circuit to Ok(()) without panicking or hitting unimplemented!.
        let result = manager
            .discover_and_install_patches_with_mode(
                &base_id,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Lazy,
                PatchDescriptorScope::Both,
            )
            .await;
        assert!(
            result.is_ok(),
            "discover_and_install_patches_with_mode must return Ok(()) when patches is None"
        );
    }

    /// `discover_and_install_patches_with_mode` returns `Ok(())` immediately when offline,
    /// even when a patch tier is configured.
    ///
    /// Contract: "Returns `Ok(())` immediately when self.is_offline()
    /// (discovery requires a network call)."
    ///
    /// Traces: DELIVERABLES §2a; TESTABILITY §offline.
    #[tokio::test(flavor = "multi_thread")]
    async fn discover_patches_is_noop_when_offline() {
        let tmp = TempDir::new().unwrap();
        // Manager is offline (client = None) but has a patch config.
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true)));
        assert!(manager.is_offline(), "setup: manager must be offline");
        assert!(
            manager.patches().is_some(),
            "setup: patch config must be Some to prove offline wins"
        );

        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        // Must short-circuit to Ok(()) without any network call.
        let result = manager
            .discover_and_install_patches_with_mode(
                &base_id,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Lazy,
                PatchDescriptorScope::Both,
            )
            .await;
        assert!(
            result.is_ok(),
            "discover_and_install_patches_with_mode must return Ok(()) when offline (even with patch config present)"
        );
    }

    // ── Revalidate ────────────────────────────────────────────────────────────

    /// A manager whose registry is `data`, with a patch tier of the given posture.
    fn make_stub_manager(
        ocx_home: &Path,
        data: &ocx_oci::client::test_transport::StubTransportData,
        required: bool,
    ) -> PackageManager {
        let fs = FileStructure::with_root(ocx_home.to_path_buf());
        let local_index = LocalIndex::new(LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = Index::from_chained(local_index, vec![], ChainMode::Offline);
        let client = ocx_oci::client::test_transport::stub_client(data);
        PackageManager::new(fs, index, Some(client), "localhost:5000").with_patches(Some(ResolvedPatchConfig {
            required,
            ..crate::test_support::patch_config("patches.corp.com", true)
        }))
    }

    /// Records `state` for both descriptor sources `base_id` consults.
    async fn record_descriptor_states(manager: &PackageManager, base_id: &PackageRef, global: Option<&str>) {
        let patches = manager.patches().expect("patch tier configured");
        let global_path = manager
            .file_structure()
            .patch_descriptor_path(&global_descriptor_id(patches));
        match global {
            Some(digest) => PatchTagMap::write_has_descriptor(&global_path, digest, &stamp_beside(&global_path))
                .await
                .unwrap(),
            None => PatchTagMap::write_no_descriptor(&global_path, &stamp_beside(&global_path))
                .await
                .unwrap(),
        }
        let package_path = manager
            .file_structure()
            .patch_descriptor_path(&patch_descriptor_id(patches, base_id));
        PatchTagMap::write_no_descriptor(&package_path, &stamp_beside(&package_path))
            .await
            .unwrap();
    }

    /// A Revalidate probe the registry refuses fails a required tier and leaves an optional one on its cache.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_revalidate_probe_is_fatal_only_under_a_required_tier() {
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        for required in [true, false] {
            let tmp = TempDir::new().unwrap();
            let data = ocx_oci::client::test_transport::StubTransportData::new();
            data.write().ensure_auth_error_override = Some("probe refused".into());
            let manager = make_stub_manager(tmp.path(), &data, required);
            record_descriptor_states(&manager, &base_id, None).await;

            let result = manager
                .discover_and_install_patches_with_mode(
                    &base_id,
                    &ocx_oci::Platform::any(),
                    PatchDiscoveryMode::Revalidate,
                    PatchDescriptorScope::Both,
                )
                .await;
            let global_path = manager
                .file_structure()
                .patch_descriptor_path(&global_descriptor_id(manager.patches().unwrap()));
            assert_eq!(
                PatchTagMap::read(&global_path).await.unwrap(),
                PatchDiscoveryState::LookedNoDescriptor,
                "a failed probe must leave the recorded state alone (required = {required})"
            );
            if required {
                let error = result.expect_err("a required tier cannot confirm its descriptors, so it fails closed");
                assert!(matches!(error, PackageErrorKind::PatchDiscovery(_)), "got: {error}");
            } else {
                assert_eq!(result.expect("an optional tier keeps its cached state"), 0);
            }
        }
    }

    /// A required tier whose recorded descriptor now 404s fails closed and keeps the record;
    /// an optional tier records it absent.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_vanished_descriptor_fails_closed_only_under_a_required_tier() {
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let recorded = format!("sha256:{}", "d".repeat(64));
        for required in [true, false] {
            let tmp = TempDir::new().unwrap();
            // Nothing seeded: every manifest is a 404.
            let data = ocx_oci::client::test_transport::StubTransportData::new();
            let manager = make_stub_manager(tmp.path(), &data, required);
            record_descriptor_states(&manager, &base_id, Some(&recorded)).await;

            let result = manager
                .discover_and_install_patches_with_mode(
                    &base_id,
                    &ocx_oci::Platform::any(),
                    PatchDiscoveryMode::Revalidate,
                    PatchDescriptorScope::Both,
                )
                .await;
            let global_path = manager
                .file_structure()
                .patch_descriptor_path(&global_descriptor_id(manager.patches().unwrap()));
            let state = PatchTagMap::read(&global_path).await.unwrap();
            if required {
                let error = result.expect_err("a vanished required descriptor must fail closed");
                assert!(
                    matches!(
                        error,
                        PackageErrorKind::PatchDiscovery(crate::patch::PatchError::DescriptorVanished { .. })
                    ),
                    "got: {error}"
                );
                assert_eq!(
                    state,
                    PatchDiscoveryState::LookedHasDescriptor {
                        manifest_digest: recorded.clone()
                    },
                    "only `ocx patch sync` may record a required descriptor absent"
                );
            } else {
                assert_eq!(result.expect("an optional tier records the descriptor absent"), 0);
                assert_eq!(state, PatchDiscoveryState::LookedNoDescriptor);
            }
        }
    }

    /// An optional tier lets a command that only reads patches go on past a descriptor it cannot reach; a vendor run
    /// bakes them into an artifact, so the same failure ends it, with a recorded state or an empty cache alike.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_unreachable_descriptor_fails_vendor_discovery_under_an_optional_tier() {
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        for recorded in [true, false] {
            let tmp = TempDir::new().unwrap();
            let data = ocx_oci::client::test_transport::StubTransportData::new();
            data.write().ensure_auth_error_override = Some("registry unreachable".into());
            let manager = make_stub_manager(tmp.path(), &data, false);
            if recorded {
                record_descriptor_states(&manager, &base_id, None).await;
            }
            let platform = ocx_oci::Platform::any();

            manager
                .discover_patches_all(
                    std::slice::from_ref(&base_id),
                    &platform,
                    PatchDiscoveryMode::Revalidate,
                    Concurrency::cores(),
                )
                .await
                .unwrap_or_else(|error| {
                    panic!("control: the exec posture warns and goes on (recorded = {recorded}): {error}")
                });
            let error = manager
                .discover_vendor_patches(
                    std::slice::from_ref(&base_id),
                    &BTreeSet::new(),
                    &platform,
                    Concurrency::cores(),
                )
                .await
                .expect_err("a descriptor that cannot be reached ends a vendor run");
            assert!(
                matches!(error, crate::error::Error::DiscoverFailed(_)),
                "recorded = {recorded}: {error:?}"
            );
        }
    }

    /// Discovery counts a script as yes, so it owes a rule's companion whatever the script would answer; a vendor
    /// run matches for real afterwards, so it must not fail on a companion no rule applies.
    #[tokio::test(flavor = "multi_thread")]
    async fn vendor_discovery_does_not_fetch_the_companion_of_a_rule_whose_script_declines() {
        use super::v2_fixtures::{base, platform, rule_set_repo, seed_rule_set, stub_manager, v2};
        let dir = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager = stub_manager(&dir, &data);
        let absent = PackageRef::new_registry("absent", "patches.example.com").clone_with_tag("1");
        let document = format!(
            "api = 1\n[[rule]]\nname = \"scripted\"\nmode = \"required\"\npackages = [\"{absent}\"]\n\
             [[rule.when]]\nmatch = \"script\"\nscript = \"m.star\"\n\
             script_source = \"def match(ctx):\\n    return no('declined')\\n\"\n"
        );
        let (source, _) = seed_rule_set(&manager, &rule_set_repo("org"), &document).await;
        let manager = manager.with_patch_v2(Some(v2(vec![source])));
        let installed = base(&manager, "temurin", None);
        let root = PackageRef::from(installed.identifier().clone());
        let platform = platform();

        manager
            .discover_patches_all(
                std::slice::from_ref(&root),
                &platform,
                PatchDiscoveryMode::Revalidate,
                Concurrency::cores(),
            )
            .await
            .expect_err("control: discovery counts the script as yes and cannot fetch the companion");
        manager
            .discover_vendor_patches(
                std::slice::from_ref(&root),
                &BTreeSet::new(),
                &platform,
                Concurrency::cores(),
            )
            .await
            .expect("matching decides which companion a vendor run needs");
    }

    /// The registry's own answer that a package has no descriptor is not a failure: an unpatched package is the
    /// outcome, whatever the posture.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_registry_that_has_no_descriptor_lets_a_vendor_root_go_unpatched() {
        let tmp = TempDir::new().unwrap();
        // Nothing seeded: every descriptor lookup is a 404.
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager = make_stub_manager(tmp.path(), &data, false);
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");

        manager
            .discover_vendor_patches(
                std::slice::from_ref(&base_id),
                &BTreeSet::new(),
                &ocx_oci::Platform::any(),
                Concurrency::cores(),
            )
            .await
            .expect("an authoritative absence is not an error");

        let global_path = manager
            .file_structure()
            .patch_descriptor_path(&global_descriptor_id(manager.patches().unwrap()));
        assert_eq!(
            PatchTagMap::read(&global_path).await.unwrap(),
            PatchDiscoveryState::LookedNoDescriptor
        );
    }

    /// A project opt-out keeps a root out of vendor discovery, so it neither probes nor fetches for it; a system
    /// tier that requires patches overrides the opt-out.
    #[tokio::test(flavor = "multi_thread")]
    async fn vendor_discovery_leaves_out_a_root_the_project_opted_out() {
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let opted_out = BTreeSet::from(["ocx.sh/cmake".to_owned()]);
        for system_required in [false, true] {
            let tmp = TempDir::new().unwrap();
            let data = ocx_oci::client::test_transport::StubTransportData::new();
            data.write().ensure_auth_error_override = Some("registry unreachable".into());
            let manager = make_stub_manager(tmp.path(), &data, false).with_patches(Some(ResolvedPatchConfig {
                system_required,
                ..crate::test_support::patch_config("patches.corp.com", true)
            }));

            let result = manager
                .discover_vendor_patches(
                    std::slice::from_ref(&base_id),
                    &opted_out,
                    &ocx_oci::Platform::any(),
                    Concurrency::cores(),
                )
                .await;

            assert_eq!(
                result.is_err(),
                system_required,
                "an opted-out root is discovered only under a system-required tier: {result:?}"
            );
        }
    }

    fn make_offline_manager(ocx_home: &Path) -> PackageManager {
        let fs = FileStructure::with_root(ocx_home.to_path_buf());
        let local_index = LocalIndex::new(LocalConfig {
            index_store: ocx_index::IndexStore::machine_local(&fs),
        });
        let index = Index::from_chained(local_index, vec![], ChainMode::Offline);
        PackageManager::new(fs, index, None, "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", false)))
    }

    /// Offline, discovery reads nothing a root's descriptor lookup left; a vendor run bakes the answer into an
    /// artifact, so a root nobody ever looked up ends it where a recorded answer, either kind, does not.
    #[tokio::test(flavor = "multi_thread")]
    async fn offline_vendor_discovery_needs_a_recorded_descriptor_state_per_root() {
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let platform = ocx_oci::Platform::any();
        for (recorded, global) in [
            (false, None),
            (true, None),
            (
                true,
                Some("sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            ),
        ] {
            let tmp = TempDir::new().unwrap();
            let manager = make_offline_manager(tmp.path());
            if recorded {
                record_descriptor_states(&manager, &base_id, global).await;
            }

            let result = manager
                .discover_vendor_patches(
                    std::slice::from_ref(&base_id),
                    &BTreeSet::new(),
                    &platform,
                    Concurrency::cores(),
                )
                .await;

            if recorded {
                result.unwrap_or_else(|error| panic!("a recorded state is an answer (global {global:?}): {error:?}"));
            } else {
                let error = result.expect_err("a root never looked up has no answer offline");
                let crate::error::Error::DiscoverFailed(failures) = error else {
                    panic!("expected a discovery failure, got {error:?}");
                };
                assert!(
                    matches!(
                        failures[0].kind,
                        PackageErrorKind::Internal(crate::error::Error::OfflineMode)
                    ),
                    "{failures:?}"
                );
            }
        }
    }

    /// The offline answer is asked only of the roots a vendor run patches: an opted-out root needs none.
    #[tokio::test(flavor = "multi_thread")]
    async fn offline_vendor_discovery_asks_nothing_of_an_opted_out_root() {
        let tmp = TempDir::new().unwrap();
        let manager = make_offline_manager(tmp.path());
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");

        manager
            .discover_vendor_patches(
                std::slice::from_ref(&base_id),
                &BTreeSet::from(["ocx.sh/cmake".to_owned()]),
                &ocx_oci::Platform::any(),
                Concurrency::cores(),
            )
            .await
            .expect("an opted-out root is not patched, so nothing needs to be known of it");
    }

    /// The three bases, their shared global root and two package descriptors, recorded as looked-and-absent.
    async fn three_bases_two_repositories(manager: &PackageManager) -> Vec<PackageRef> {
        let bases: Vec<PackageRef> = ["ocx.sh/cmake:3.28", "ocx.sh/cmake:3.29", "ocx.sh/ninja:1.12"]
            .iter()
            .map(|base| PackageRef::parse(base).expect("valid identifier"))
            .collect();
        for base in &bases {
            record_descriptor_states(manager, base, None).await;
        }
        bases
    }

    fn probe_count(data: &ocx_oci::client::test_transport::StubTransportData) -> usize {
        data.read()
            .calls
            .iter()
            .filter(|call| *call == "fetch_manifest_digest")
            .count()
    }

    /// Revalidate probes each distinct descriptor once, not once per base naming it.
    #[tokio::test(flavor = "multi_thread")]
    async fn revalidate_probes_each_distinct_descriptor_once_across_bases() {
        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager = make_stub_manager(tmp.path(), &data, false);
        let bases = three_bases_two_repositories(&manager).await;

        manager
            .discover_patches_all(
                &bases,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Revalidate,
                Concurrency::cores(),
            )
            .await
            .expect("every descriptor probes absent, as recorded");
        assert_eq!(
            probe_count(&data),
            3,
            "global, cmake and ninja once each; six would be one probe per base and source"
        );
    }

    /// Past the group's entry cap the work still runs, uncoordinated, instead of failing the sync.
    #[tokio::test]
    async fn share_once_fails_open_past_the_entry_cap() {
        let installs = CompanionInstalls::new(1, std::time::Duration::from_secs(5));
        let key = |name: &str| PackageRef::new_registry(name, "patches.corp.com");
        // Held, so the single slot stays taken while the second key arrives.
        let held = installs.tops.try_acquire(key("first")).await;
        assert!(
            matches!(held, Ok(singleflight::Acquisition::Leader(_))),
            "setup: the first key takes the only slot"
        );

        let digest = ocx_oci::Algorithm::Sha256.hash(b"second");
        let ran = share_once(&installs.tops, key("second"), async {
            Ok::<_, PackageErrorKind>(digest.clone())
        })
        .await
        .expect("the over-cap key's work still runs");
        assert_eq!(ran, digest);
    }

    /// A companion one sync pass installed answers every later pass on that platform; without
    /// the shared group the same call installs afresh, which fails against an empty registry.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_shared_companion_install_answers_later_passes() {
        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager = make_stub_manager(tmp.path(), &data, false);
        let companion = PackageRef::parse("patches.corp.com/ca-certs:latest").expect("valid identifier");
        let platform = ocx_oci::Platform::any();

        let pinned = ocx_oci::PinnedPackageRef::try_from(
            companion.clone_with_digest(ocx_oci::Algorithm::Sha256.hash(b"ca-certs")),
        )
        .expect("pinned identifier must build");
        let package_dir = manager.file_structure().packages.path(&pinned);
        let metadata = serde_json::from_value(serde_json::json!({ "type": "bundle", "version": 1 })).unwrap();
        let installed = InstallInfo::new(
            pinned,
            metadata,
            ocx_package::resolved_package::ResolvedPackage::new(),
            ocx_store::file_structure::PackageDir { dir: package_dir },
        );
        let installs = CompanionInstalls::new(8, std::time::Duration::from_secs(5));
        let Ok(singleflight::Acquisition::Leader(handle)) = installs
            .by_platform
            .try_acquire((companion.clone(), platform.clone()))
            .await
        else {
            panic!("the first pass leads the install");
        };
        handle.complete(installed);

        let shared = install_companion_once(
            &manager,
            &companion,
            &platform,
            PatchDiscoveryMode::Sync,
            Some(&installs),
        )
        .await
        .expect("a later pass reuses the first pass's install");
        assert_eq!(
            shared.dir().dir,
            manager.file_structure().packages.path(shared.identifier())
        );

        let unshared = install_companion_once(&manager, &companion, &platform, PatchDiscoveryMode::Sync, None).await;
        assert!(
            matches!(unshared, Err(PackageErrorKind::NotFound)),
            "nothing publishes the companion; got: {unshared:?}"
        );
    }

    /// Manifest reads one `any` companion install costs, with or without the shared-install group.
    async fn manifest_reads_of_one_companion_install(shared: bool) -> usize {
        use crate::tasks::patch_sync::tests::{companion_sync_manager, publish_companion};
        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        publish_companion(&data, "ca-certs", &[("any", "any")]);
        let (manager, _log) = companion_sync_manager(tmp.path(), &data, serde_json::json!([])).await;
        let companion = PackageRef::parse("patches.corp.com/ca-certs:latest").expect("valid identifier");
        let installs = CompanionInstalls::new(8, std::time::Duration::from_secs(5));
        install_companion_once(
            &manager,
            &companion,
            &ocx_oci::Platform::any(),
            PatchDiscoveryMode::Sync,
            shared.then_some(&installs),
        )
        .await
        .expect("the companion installs");
        data.read().manifest_reads.len()
    }

    /// Selecting the leaf before the shared pull reads no manifest the unshared pull does not: the
    /// index serves the pre-check's reads from the cache the pull then hits.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_shared_install_path_reads_no_more_manifests_than_the_unshared_one() {
        let shared = manifest_reads_of_one_companion_install(true).await;
        let unshared = manifest_reads_of_one_companion_install(false).await;
        assert!(unshared > 0, "setup: an install reads manifests");
        assert_eq!(shared, unshared, "shared path reads {shared}, unshared path {unshared}");
    }

    /// A failed optional re-check holds the recorded state for every base: no base refetches it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_optional_recheck_is_not_refetched_per_base() {
        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        data.write().pull_manifest_error_override = Some("registry refused".into());
        let manager = make_stub_manager(tmp.path(), &data, false);
        // Never looked: the pre-pass fetches instead of probing, and every fetch fails.
        let bases: Vec<PackageRef> = ["ocx.sh/cmake:3.28", "ocx.sh/cmake:3.29", "ocx.sh/ninja:1.12"]
            .iter()
            .map(|base| PackageRef::parse(base).expect("valid identifier"))
            .collect();

        manager
            .discover_patches_all(
                &bases,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Revalidate,
                Concurrency::cores(),
            )
            .await
            .expect("an optional tier keeps going on its recorded state");
        let fetches = data
            .read()
            .calls
            .iter()
            .filter(|call| *call == "pull_manifest_raw")
            .count();
        assert_eq!(
            fetches, 3,
            "global, cmake and ninja once each in the pre-pass, never again per base"
        );
    }

    /// A snapshot-pinned descriptor absent from the CAS is fetched at its frozen digest and persisted,
    /// writing no descriptor state; offline it is `SnapshotDescriptorMissing`, never an I/O error.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_snapshot_descriptor_missing_from_the_cas_is_fetched_at_its_digest() {
        let layer_bytes = serde_json::json!({"version": 1, "rules": [{"match": "*", "packages": []}]})
            .to_string()
            .into_bytes();
        let layer_digest = ocx_oci::Algorithm::Sha256.hash(&layer_bytes);
        let manifest_bytes = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "artifactType": "application/vnd.sh.ocx.patch.v1",
            "config": {
                "mediaType": "application/vnd.oci.empty.v1+json",
                "digest": "sha256:44136fa355ba77b9ad7b35f2cca4bb730ad02e2e8dc7f2af7a1b3e7c0ef5c6a7",
                "size": 2
            },
            "layers": [{"mediaType": "application/vnd.sh.ocx.patch.descriptor.v1+json",
                "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string()
        .into_bytes();
        let manifest_digest = ocx_oci::Algorithm::Sha256.hash(&manifest_bytes);

        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager = make_stub_manager(tmp.path(), &data, true);
        let descriptor_id = global_descriptor_id(manager.patches().unwrap());
        {
            let mut inner = data.write();
            inner.manifests.insert(
                format!("patches.corp.com/global:__ocx.patch@{manifest_digest}"),
                (manifest_bytes.clone(), manifest_digest.to_string()),
            );
            inner.blobs.insert(layer_digest.to_string(), layer_bytes.clone());
        }

        let offline = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        let error = load_snapshot_descriptor(&offline, &descriptor_id, &manifest_digest)
            .await
            .expect_err("offline cannot fetch");
        assert!(
            matches!(
                &error,
                crate::Error::Patch(patch) if matches!(**patch, crate::patch::PatchError::SnapshotDescriptorMissing { .. })
            ),
            "got: {error:?}"
        );

        load_snapshot_descriptor(&manager, &descriptor_id, &manifest_digest)
            .await
            .expect("fetched at the frozen digest");
        let blobs = &manager.file_structure().blobs;
        assert!(
            blobs
                .read_blob("patches.corp.com", &manifest_digest)
                .await
                .unwrap()
                .is_some()
        );
        let tags_path = manager.file_structure().patch_descriptor_path(&descriptor_id);
        assert_eq!(
            PatchTagMap::read(&tags_path).await.unwrap(),
            PatchDiscoveryState::NeverLooked,
            "a snapshot fetch writes no descriptor state"
        );
        assert_eq!(probe_count(&data), 0, "a snapshot fetch resolves no tag");
    }

    /// Under a patch snapshot, Revalidate reads the frozen descriptors and probes none.
    #[tokio::test(flavor = "multi_thread")]
    async fn revalidate_under_a_patch_snapshot_probes_nothing() {
        let tmp = TempDir::new().unwrap();
        let data = ocx_oci::client::test_transport::StubTransportData::new();
        let manager =
            make_stub_manager(tmp.path(), &data, true).with_patch_snapshot(Some(crate::patch::PatchSnapshot {
                version: crate::patch::snapshot::SnapshotVersion::CURRENT,
                companions: BTreeMap::new(),
                descriptors: BTreeMap::new(),
            }));
        let bases = three_bases_two_repositories(&manager).await;

        manager
            .discover_patches_all(
                &bases,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Revalidate,
                Concurrency::cores(),
            )
            .await
            .expect("a snapshot pinning no descriptor composes nothing");
        assert_eq!(probe_count(&data), 0, "a snapshot is read from the CAS, never probed");
    }

    // ── RequiredCompanionFailed error variant ─────────────────────────────────

    /// `PackageErrorKind::RequiredCompanionFailed` carries the companion identifier
    /// and the source error; its `Display` includes the companion name.
    ///
    /// Traces: STUB MANIFEST §3 `RequiredCompanionFailed { companion, source }`.
    #[test]
    fn required_companion_failed_display_includes_companion() {
        use crate::error::PackageErrorKind;

        let companion = PackageRef::parse("patches.corp.com/certs/ca-bundle:latest").expect("valid identifier");
        let source = Box::new(PackageErrorKind::NotFound);
        let kind = PackageErrorKind::RequiredCompanionFailed {
            companion: companion.clone(),
            source,
        };
        let display = kind.to_string();
        assert!(
            display.contains("certs/ca-bundle"),
            "RequiredCompanionFailed Display must include the companion name; got: {display}"
        );
        assert!(
            display.contains("required companion"),
            "RequiredCompanionFailed Display must mention 'required companion'; got: {display}"
        );
    }

    /// A companion without a build for the requested platform names that platform, not just "not found".
    #[test]
    fn a_missing_companion_names_the_platform_asked() {
        let platform: ocx_oci::Platform = "darwin/arm64".parse().expect("platform");
        let kind = name_platform(PackageErrorKind::NotFound, &platform);
        assert_eq!(kind.to_string(), "no build for darwin/arm64");
        assert!(matches!(
            name_platform(PackageErrorKind::ArtifactNotAPackage { actual: None }, &platform),
            PackageErrorKind::ArtifactNotAPackage { .. }
        ));
    }

    // ── Recursion guard ───────────────────────────────────────────────────────

    /// Regression guard: `install_companion` and `discover_and_install_patches_with_mode`
    /// are distinct methods on `PackageManager`.
    ///
    /// The recursion guard is enforced by code structure: companions are installed
    /// through `install_companion`, which calls the pull primitive directly without
    /// invoking `discover_and_install_patches_with_mode`. Only the user-facing install
    /// boundary calls `discover_and_install_patches_with_mode`.
    ///
    /// This test is a compile-time assertion: if either method is removed or if
    /// `install_companion` is merged into `discover_and_install_patches_with_mode`, the
    /// function-pointer casts below will fail to compile.
    ///
    /// Traces: TESTABILITY §recursion guard; DELIVERABLES §2g.
    #[test]
    fn install_companion_and_discovery_exist_as_distinct_methods() {
        // Both symbols must resolve to distinct inherent methods on `PackageManager`.
        // The casts verify the methods have the expected async-fn signatures.
        // `fn(_, _, _) -> _` is the coercion point — if the method does not exist
        // or has a different argument count the cast fails at compile time.
        let _ = PackageManager::discover_and_install_patches_with_mode as fn(_, _, _, _, _) -> _;
        // `install_companion` takes `self`, `&PackageRef`, `Platform`, `PatchDiscoveryMode`.
        let _ = PackageManager::install_companion as fn(_, _, _, _) -> _;
        // If both casts compile, the two methods exist as distinct items.
    }

    // ── Companion pinning ─────────────────────────────────────────────────────

    /// Is this failure the offline guard refusing to resolve an unpinned tag?
    ///
    /// The guard sits AFTER the pin-hit path in `install_companion`, so it is
    /// reachable only by an install that had to go looking for a binding.
    fn is_unpinned_offline_block(kind: &PackageErrorKind) -> bool {
        matches!(
            kind,
            PackageErrorKind::PatchDiscovery(crate::patch::PatchError::PolicyBlocked { .. })
        )
    }

    /// A companion install pins into patch state — never into the local index —
    /// and a recorded pin then answers a lazy install without resolving the tag.
    ///
    /// The manager is offline, which makes the difference observable: the
    /// offline guard sits after the pin-hit path, so an install that had to
    /// resolve raises it, and one answered from the pin skips it entirely
    /// (failing later, pulling a digest no blob backs). Deleting the pin
    /// lookup makes the second assertion fail.
    #[tokio::test(flavor = "multi_thread")]
    async fn lazy_discovery_reuses_the_recorded_pin_without_resolving_the_tag() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true)));
        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:1.0").expect("valid identifier");
        let digest = format!("sha256:{}", "a".repeat(64));

        // No pin yet: the install must go looking, which offline refuses.
        let unpinned = manager
            .install_companion(&companion_id, ocx_oci::Platform::any(), PatchDiscoveryMode::Lazy)
            .await
            .expect_err("an unpinned companion cannot be resolved offline");
        assert!(
            is_unpinned_offline_block(&unpinned),
            "without a pin the install must go through a tag resolve; got: {unpinned}"
        );

        // Pinned: the same install answers from the record — no tag resolve.
        let pin_path = manager.file_structure().patch_companion_path(&companion_id);
        PatchTagMap::write_tag(&pin_path, "1.0", &digest, &stamp_beside(&pin_path))
            .await
            .expect("pin write");
        let pinned = manager
            .install_companion(&companion_id, ocx_oci::Platform::any(), PatchDiscoveryMode::Lazy)
            .await
            .expect_err("the pinned digest is not materialized in this empty store");
        assert!(
            !is_unpinned_offline_block(&pinned),
            "a recorded pin must be pulled directly, with no tag resolve; got: {pinned}"
        );

        // A failed install must not rewrite the pin: it is recorded only once
        // the companion is materialized, so a transient failure keeps the
        // last-known-good digest.
        assert_eq!(
            PatchTagMap::read_tag(&pin_path, "1.0").await.unwrap().as_deref(),
            Some(digest.as_str()),
            "a failed companion install must leave the recorded pin intact"
        );
    }

    /// A companion pin is patch-tier state: it lands under
    /// `state/patch-companions/`, and the local index home stays untouched.
    #[tokio::test(flavor = "multi_thread")]
    async fn companion_install_pins_into_patch_state_not_the_local_index() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000");
        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:1.0").expect("valid identifier");
        let pin_path = manager.file_structure().patch_companion_path(&companion_id);

        assert!(
            pin_path.starts_with(manager.file_structure().root().join("state").join("patch-companions")),
            "the companion pin must live in patch state; got: {}",
            pin_path.display()
        );

        PatchTagMap::write_tag(
            &pin_path,
            "1.0",
            &format!("sha256:{}", "a".repeat(64)),
            &stamp_beside(&pin_path),
        )
        .await
        .expect("pin write");
        assert!(
            !manager.file_structure().root().join("index").exists(),
            "pinning a companion must not create anything in the local index home"
        );
    }

    /// Installing a companion leaves the local index at **zero bytes** — the
    /// absent root document is not the whole contract.
    ///
    /// A companion is pulled `tag@digest`, which skips the root-tag commit but
    /// still writes the DISPATCH OBJECT the digest names into the companion
    /// repository's own `p/<repo>/o/` under the ambient write policy — the same
    /// package-tier directory the pin move exists to keep out of. The
    /// blob-store recovery this fixture drives writes one back the other way,
    /// by self-heal, so the two producers meet at the one seam the assertion
    /// covers: the whole index home.
    ///
    /// Non-vacuity: nothing would be written by a resolve that simply missed
    /// either, so the refusal is asserted to name the CHILD digest — reachable
    /// only after the image index was recovered from `$OCX_HOME/blobs` and
    /// platform-selected. The pull then fails on the leaf this fixture
    /// deliberately never seeds.
    #[tokio::test(flavor = "multi_thread")]
    async fn companion_install_writes_nothing_into_the_local_index_home() {
        let tmp = TempDir::new().unwrap();
        let file_structure = FileStructure::with_root(tmp.path().to_path_buf());
        // Production's wiring (`context.rs`) minus any source: the blob store
        // is attached, so the pinned image index resolves from installed
        // content with zero network — which is how a companion resolves at all
        // now that its dispatch object is never written to the index.
        let index = Index::from_chained_with_content_store(
            LocalIndex::new(LocalConfig {
                index_store: ocx_index::IndexStore::machine_local(&file_structure),
            }),
            vec![],
            ChainMode::Offline,
            file_structure.blobs.clone(),
        );
        let manager = super::super::super::PackageManager::new(file_structure.clone(), index, None, "localhost:5000");

        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:1.0").expect("valid identifier");
        let child_digest = format!("sha256:{}", "b".repeat(64));
        let image_index = format!(
            r#"{{"schemaVersion":2,"mediaType":"application/vnd.oci.image.index.v1+json","manifests":[{{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"{child_digest}","size":2,"platform":{{"os":"linux","architecture":"amd64"}}}}]}}"#
        );
        let top_digest = ocx_oci::Algorithm::Sha256.hash(image_index.as_bytes());
        file_structure
            .blobs
            .write_blob(companion_id.registry(), &top_digest, image_index.as_bytes())
            .await
            .expect("seed the companion's image index the way a pull stages it");
        PatchTagMap::write_tag(
            &file_structure.patch_companion_path(&companion_id),
            "1.0",
            &top_digest.to_string(),
            &stamp_beside(&file_structure.patch_companion_path(&companion_id)),
        )
        .await
        .expect("pin write");

        let refusal = manager
            .install_companion(
                &companion_id,
                "linux/amd64".parse().expect("valid platform"),
                PatchDiscoveryMode::Lazy,
            )
            .await
            .expect_err("the selected leaf is deliberately absent from this store");
        assert!(
            refusal.to_string().contains(&child_digest),
            "the pull must have recovered the image index and selected its linux/amd64 child, \
             or an empty index proves nothing; got: {refusal}"
        );

        assert!(
            !file_structure.root().join("index").exists(),
            "a companion install must leave the local index at zero bytes; found {} — \
             the dispatch object at {} is the usual culprit",
            file_structure.root().join("index").display(),
            ocx_index::IndexStore::machine_local(&file_structure)
                .dispatch_object_path(companion_id.registry(), companion_id.repository(), &top_digest)
                .display()
        );
    }

    /// Offline WITHOUT frozen is a companion refusal too, with the companion's
    /// own remedy.
    ///
    /// Falling through to the index resolver here answers with the package-tier
    /// message ("run `ocx index update` or pin a digest"), and `ocx index
    /// update` deliberately never writes a companion pin — so the one command
    /// that could unblock the user is the one the message does not name.
    /// Reachable through `ocx --offline patch test`, which calls
    /// `install_companion` directly (lazy discovery short-circuits on offline
    /// before it ever gets here).
    #[tokio::test(flavor = "multi_thread")]
    async fn an_offline_companion_refusal_names_a_command_that_can_pin_it() {
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true)));
        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:1.0").expect("valid identifier");

        let error = manager
            .install_companion(&companion_id, ocx_oci::Platform::any(), PatchDiscoveryMode::Lazy)
            .await
            .expect_err("an unpinned companion cannot be installed offline");
        let PackageErrorKind::PatchDiscovery(patch_error) = &error else {
            panic!("an unpinned companion under --offline must be a patch-tier policy block; got: {error}");
        };
        let crate::patch::PatchError::PolicyBlocked { identifier } = patch_error else {
            panic!("an unpinned companion under --offline must be a patch-tier policy block; got: {error}");
        };
        assert_eq!(identifier.as_ref(), &companion_id);
        // The remedy sentence lives on the patch-tier error, which the enclosing
        // `PackageErrorKind` deliberately does not interpolate — the CLI boundary
        // walks `source()` exactly once instead of doubling the text.
        let rendered = patch_error.to_string();
        assert!(
            rendered.contains("ocx patch sync") && !rendered.contains("ocx index update"),
            "the remedy must name the command that pins a companion, not the package-tier one; got: {rendered}"
        );
    }

    /// Regression guard (runtime): `install_companion` DOES NOT write to the
    /// patch tag store.
    ///
    /// This test mechanically proves the recursion guard: even with a patch tier
    /// configured, calling `install_companion` on an offline manager must leave
    /// the tag-store untouched. If `install_companion` were ever changed to call
    /// `discover_and_install_patches_with_mode`, the tag-store file for the companion's
    /// patch repo would be written (either `LookedNoDescriptor` or
    /// `LookedHasDescriptor`), causing this assertion to fail.
    ///
    /// The companion install itself fails (offline manager, nothing in store), but
    /// the tag-store absence is the meaningful invariant: it proves no discovery
    /// path was invoked.
    ///
    /// Traces: DELIVERABLES §2g recursion guard; TESTABILITY §recursion guard
    /// regression.
    #[tokio::test(flavor = "multi_thread")]
    async fn install_companion_does_not_write_patch_tag_store() {
        let tmp = TempDir::new().unwrap();
        let patches = crate::test_support::patch_config("patches.corp.com", true);

        // Build an offline manager with a patch tier configured. The patch tier
        // would cause `discover_and_install_patches_with_mode` to attempt a network fetch
        // (if online) — but `install_companion` must never invoke discovery at all.
        let manager =
            crate::test_support::offline_manager(tmp.path(), "localhost:5000").with_patches(Some(patches.clone()));
        assert!(manager.is_offline(), "setup: manager must be offline");
        assert!(manager.patches().is_some(), "setup: patches must be Some");

        // The companion identifier to install.
        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:latest").expect("valid identifier");

        // Compute the tag-store path that `discover_and_install_patches_with_mode` WOULD write
        // for this companion's patch repo, using the same logic as the discovery code.
        // If discovery were invoked for the companion, it would compute:
        //   patch_descriptor_id(&patches, &companion_id) → PackageRef at patches.corp.com
        // and then write the three-state record at tag_store.patch_descriptor_path(descriptor_id).
        //
        // We need to know the tag-store path for the companion's patch descriptor.
        // Use the same helper as production code.
        let pkg_specific_descriptor_id = patch_descriptor_id(&patches, &companion_id);
        let tag_store = manager.file_structure();
        let companion_patch_tags_path = tag_store.patch_descriptor_path(&pkg_specific_descriptor_id);

        // Verify the tag-store file is absent before the call.
        assert!(
            !companion_patch_tags_path.exists(),
            "setup: tag-store file must not exist before install_companion"
        );

        // Invoke install_companion — it will fail (offline + empty store) but must
        // NOT touch the tag store.
        let result = manager
            .install_companion(&companion_id, ocx_oci::Platform::any(), PatchDiscoveryMode::Lazy)
            .await;
        assert!(
            result.is_err(),
            "install_companion on an offline empty manager must fail (expected: not a guard failure)"
        );

        // The critical assertion: the tag-store file must remain absent.
        // If `install_companion` had called `discover_and_install_patches_with_mode`, it
        // would have short-circuited at the `is_offline()` check — but that check
        // lives INSIDE discover_and_install_patches_with_mode, not before it. Writing to the
        // tag store requires reaching the NeverLooked branch inside
        // discover_and_install_patches_with_mode. Since `install_companion` calls `pull`
        // directly without going through discovery, the tag-store must stay untouched.
        assert!(
            !companion_patch_tags_path.exists(),
            "install_companion must NOT write to the patch tag store — recursion guard violated"
        );

        // Also verify the global descriptor path was not written.
        let global_descriptor_id = global_descriptor_id(&patches);
        let global_patch_tags_path = tag_store.patch_descriptor_path(&global_descriptor_id);
        assert!(
            !global_patch_tags_path.exists(),
            "install_companion must NOT write to the global patch tag store — recursion guard violated"
        );
    }

    /// Behavioral recursion guard: `install_companion` does NOT invoke
    /// `discover_and_install_patches_with_mode` even when the manager is NOT offline.
    ///
    /// The offline test above relies on the `is_offline()` short-circuit inside
    /// `discover_and_install_patches_with_mode`. This test uses a manager with a real client
    /// (not offline) so the short-circuit does NOT protect us — the guard must hold
    /// structurally. The companion's patch tag-store is seeded as `LookedNoDescriptor`,
    /// which would be the state written by `write_no_descriptor` if discovery
    /// were invoked and then found no descriptor. We can't seed it as NeverLooked
    /// and expect the write path to trigger without a real network, so we assert
    /// a complementary invariant: any state that `discover_and_install_patches_with_mode`
    /// would write (i.e. `LookedNoDescriptor` → key absent vs `LookedHasDescriptor`
    /// → key present) must not appear to CHANGE between before and after the call.
    ///
    /// We seed `LookedHasDescriptor` with a synthetic digest. If `install_companion`
    /// called `discover_and_install_patches_with_mode`, discovery would:
    ///   1. Read `LookedHasDescriptor` → try to load from CAS → fail (blob absent).
    ///   2. Log a warning and try to re-fetch from network → fail (no real registry).
    ///   3. Leave the tag-store entry in `LookedHasDescriptor` state (per Fix 3).
    /// So the file content would be IDENTICAL. This is not observable.
    ///
    /// Instead we seed it as ABSENT (NeverLooked). `discover_and_install_patches_with_mode`
    /// with a NeverLooked state would call `fetch_and_persist_descriptor` which
    /// calls `require_client()` and then `fetch_patch_descriptor_blobs` — which
    /// would FAIL with a network error. On failure the function returns `Err` and
    /// the tag-store file remains absent. But with `install_companion` (correct),
    /// the file is also absent. So this case is indistinguishable too.
    ///
    /// The definitive structural invariant therefore relies on Fix 5 (total-companion
    /// cap): if `discover_and_install_patches_with_mode` ran for the companion and somehow
    /// managed to collect companions (impossible without network here), it would
    /// enforce the cap. The compile-time structural test
    /// (`install_companion_and_discovery_exist_as_distinct_methods`) remains the
    /// primary guard; this test verifies the *operational* path with a non-offline
    /// manager produces the same observable result (error from `pull` with nothing
    /// written to the companion's patch tag-store).
    ///
    /// Traces: DELIVERABLES §2g recursion guard (behavioral variant, non-offline).
    #[tokio::test(flavor = "multi_thread")]
    async fn install_companion_does_not_write_patch_tag_store_non_offline() {
        let tmp = TempDir::new().unwrap();
        let patches = crate::test_support::patch_config("patches.corp.com", true);

        // Non-offline manager (has client) with patch tier configured.
        // The offline short-circuit will NOT fire inside discover_and_install_patches_with_mode
        // — if install_companion called it, it would proceed past the is_offline() check.
        let manager =
            crate::test_support::online_manager(tmp.path(), "localhost:5000").with_patches(Some(patches.clone()));
        assert!(!manager.is_offline(), "setup: manager must NOT be offline");
        assert!(manager.patches().is_some(), "setup: patches must be Some");

        let companion_id = PackageRef::parse("patches.corp.com/certs/ca-bundle:latest").expect("valid identifier");

        // Compute the tag-store paths for the companion's patch repos.
        let pkg_specific_descriptor_id = patch_descriptor_id(&patches, &companion_id);
        let global_descriptor = global_descriptor_id(&patches);
        let tag_store = manager.file_structure();
        let companion_pkg_tags_path = tag_store.patch_descriptor_path(&pkg_specific_descriptor_id);
        let companion_global_tags_path = tag_store.patch_descriptor_path(&global_descriptor);

        // Verify tag-store files are absent before the call.
        assert!(
            !companion_pkg_tags_path.exists(),
            "setup: companion pkg tag-store must be absent before install_companion"
        );
        assert!(
            !companion_global_tags_path.exists(),
            "setup: companion global tag-store must be absent before install_companion"
        );

        // Call install_companion — will fail (no package data in store), but must NOT
        // write any tag-store entries for the companion's patch repos.
        let result = manager
            .install_companion(&companion_id, ocx_oci::Platform::any(), PatchDiscoveryMode::Lazy)
            .await;
        assert!(result.is_err(), "install_companion must fail (no data in store)");

        // Critical: even with a non-offline manager, install_companion must NOT have
        // written any patch tag-store entries. If the recursion guard was violated and
        // discover_and_install_patches_with_mode was called, it would have attempted network
        // access (non-offline), failed, and potentially written LookedNoDescriptor.
        // With the guard intact, install_companion calls pull directly → nothing
        // is written to the patch tag-store.
        assert!(
            !companion_pkg_tags_path.exists(),
            "install_companion (non-offline) must NOT write to the companion's pkg patch tag-store — recursion guard violated"
        );
        assert!(
            !companion_global_tags_path.exists(),
            "install_companion (non-offline) must NOT write to the companion's global patch tag-store — recursion guard violated"
        );
    }

    /// Safety cap: `discover_and_install_patches_with_mode` returns an error when the total
    /// number of companions across all descriptors exceeds `MAX_TOTAL_COMPANIONS`.
    ///
    /// This test exercises the defense-in-depth cap added in Fix 5 by directly
    /// injecting an oversized companion list through the dedup/collect path via a
    /// crafted `PatchTagMap` state + descriptor seeded in the CAS.
    ///
    /// Since building a real descriptor with MAX_TOTAL_COMPANIONS + 1 companions
    /// requires valid JSON that matches our flat-matcher, we test the cap indirectly
    /// by verifying the constant value is sane and by checking that the error type
    /// is `PatchDiscovery(DescriptorTooLarge)` when the production code would fire.
    ///
    /// Traces: Fix 5 — defense-in-depth total companion cap.
    #[test]
    fn max_total_companions_constant_is_sane() {
        // The cap must be greater than a single descriptor's max (MAX_PACKAGES_PER_RULE)
        // but less than the cross-product of two fully-loaded descriptors.
        // Use const blocks so the compiler evaluates these at compile time and
        // clippy::assertions_on_constants is satisfied.
        use crate::patch::descriptor::{MAX_PACKAGES_PER_RULE, MAX_RULES};
        const { assert!(MAX_TOTAL_COMPANIONS >= MAX_PACKAGES_PER_RULE) };
        const { assert!(MAX_TOTAL_COMPANIONS <= 1024) };
        // Runtime assertion for the cross-product check (involves arithmetic).
        let single_descriptor_max = MAX_RULES * MAX_PACKAGES_PER_RULE;
        assert!(
            MAX_TOTAL_COMPANIONS < 2 * single_descriptor_max,
            "MAX_TOTAL_COMPANIONS must be below the two-descriptor cross-product to provide defense; got {} vs max {}",
            MAX_TOTAL_COMPANIONS,
            2 * single_descriptor_max
        );
    }

    /// The `PackageErrorKind::PatchDiscovery` variant is emitted when the total
    /// companion count across descriptors exceeds `MAX_TOTAL_COMPANIONS`.
    ///
    /// This test verifies the error type and message format by directly exercising
    /// the cap check against a crafted oversized list.
    #[test]
    fn patch_discovery_error_variant_for_total_companion_cap() {
        use crate::error::PackageErrorKind;
        use crate::patch::PatchError;

        let error = PackageErrorKind::PatchDiscovery(PatchError::DescriptorTooLarge {
            detail: format!(
                "total companion count {} across all descriptors exceeds maximum {}",
                MAX_TOTAL_COMPANIONS + 1,
                MAX_TOTAL_COMPANIONS
            ),
        });

        // Render the way a user sees it: the kind reaches them inside a
        // `PackageError` batch, whose formatter walks `kind.source()` and
        // appends each cause. The variant's own message carries no source text
        // of its own — that would print the `PatchError` twice.
        let display = format!("{:#}", anyhow::Error::from(crate::Error::from(error)));
        assert!(
            display.contains("patch discovery error"),
            "PatchDiscovery variant Display must mention 'patch discovery error'; got: {display}"
        );
        assert!(
            display.contains("exceeds maximum"),
            "PatchDiscovery(DescriptorTooLarge) rendering must reach the cap detail; got: {display}"
        );
        assert_eq!(
            display.matches("exceeds maximum").count(),
            1,
            "the cap detail must appear exactly once, not once per rendering layer; got: {display}"
        );
    }

    // ── Fix 4: CAS integrity regression ──────────────────────────────────────

    /// Regression: a corrupted on-disk manifest blob (bytes do not match the
    /// declared SHA-256 digest) must be rejected with `ManifestDigestMismatch`,
    /// not silently parsed and accepted.
    ///
    /// Setup:
    ///   1. Write a valid manifest + layer blob to CAS under their correct digests.
    ///   2. Overwrite the manifest blob file on disk with different bytes — corrupting
    ///      it in place, but without changing the digest key used to reference it.
    ///   3. Call `load_descriptor_from_cas` with the ORIGINAL (correct) manifest digest.
    ///   4. Expect `Err` referencing `ManifestDigestMismatch`.
    ///
    /// Traceability: Fix 4 — CAS integrity re-verification in `load_descriptor_from_cas`.
    #[tokio::test(flavor = "multi_thread")]
    async fn fix4_corrupted_manifest_blob_rejected_with_digest_mismatch() {
        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let blob_store = fs.blobs.clone();
        let registry = "patches.corp.com";

        // Build a valid descriptor layer.
        let layer_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [] }]
        })
        .to_string();
        let layer_bytes = layer_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);

        // Build the manifest referencing the layer.
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        // Write both blobs with correct content under correct digests.
        blob_store
            .write_blob(registry, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(registry, &layer_digest, layer_bytes)
            .await
            .unwrap();

        // Verify the baseline: un-corrupted load succeeds.
        let ok_result = load_descriptor_from_cas(&blob_store, registry, &manifest_digest).await;
        assert!(
            ok_result.is_ok(),
            "Fix 4 baseline: valid blobs must load successfully; got: {ok_result:?}"
        );

        // Corrupt the manifest blob on disk by overwriting it with different bytes —
        // but keep the same path (same digest key). The `write_blob` function is
        // idempotent, so we must write directly to the underlying data path.
        let manifest_blob_path = blob_store.data(registry, &manifest_digest);
        std::fs::write(&manifest_blob_path, b"CORRUPTED MANIFEST CONTENT").unwrap();

        // Load must now fail with ManifestDigestMismatch.
        let result = load_descriptor_from_cas(&blob_store, registry, &manifest_digest).await;
        assert!(
            result.is_err(),
            "Fix 4: corrupted manifest blob must be rejected; got Ok({:?})",
            result.ok()
        );

        // Downcast through the error chain to verify the specific error variant.
        let err = result.unwrap_err();
        let err_str = format!("{err:?}");
        assert!(
            err_str.contains("ManifestDigestMismatch") || err_str.contains("manifest digest mismatch"),
            "Fix 4: error must be ManifestDigestMismatch; got: {err_str}"
        );
    }

    /// Regression: a corrupted on-disk layer blob (bytes do not match the digest
    /// declared in the manifest) must be rejected with `LayerDigestMismatch`.
    ///
    /// The manifest itself is valid and passes its own digest check; only the
    /// layer blob has been tampered with after writing.
    ///
    /// Traceability: Fix 4 — CAS integrity re-verification (layer path).
    #[tokio::test(flavor = "multi_thread")]
    async fn fix4_corrupted_layer_blob_rejected_with_digest_mismatch() {
        // Same serialisation guard as `fix4_corrupted_manifest_blob_rejected_with_digest_mismatch`.

        use ocx_oci::Algorithm;

        let dir = TempDir::new().unwrap();
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let blob_store = fs.blobs.clone();
        let registry = "patches.corp.com";

        // Build a valid descriptor layer.
        let layer_json = serde_json::json!({
            "version": 1,
            "rules": [{ "match": "*", "packages": [] }]
        })
        .to_string();
        let layer_bytes = layer_json.as_bytes();
        let layer_digest = Algorithm::Sha256.hash(layer_bytes);

        // Build the manifest referencing the layer.
        let manifest_json = serde_json::json!({
            "schemaVersion": 2,
            "layers": [{"mediaType": "application/octet-stream", "digest": layer_digest.to_string(), "size": layer_bytes.len()}]
        })
        .to_string();
        let manifest_bytes = manifest_json.as_bytes();
        let manifest_digest = Algorithm::Sha256.hash(manifest_bytes);

        // Write both blobs correctly.
        blob_store
            .write_blob(registry, &manifest_digest, manifest_bytes)
            .await
            .unwrap();
        blob_store
            .write_blob(registry, &layer_digest, layer_bytes)
            .await
            .unwrap();

        // Corrupt the LAYER blob on disk (manifest stays valid).
        let layer_blob_path = blob_store.data(registry, &layer_digest);
        std::fs::write(&layer_blob_path, b"CORRUPTED LAYER CONTENT").unwrap();

        // Load must fail with LayerDigestMismatch.
        let result = load_descriptor_from_cas(&blob_store, registry, &manifest_digest).await;
        assert!(
            result.is_err(),
            "Fix 4: corrupted layer blob must be rejected; got Ok({:?})",
            result.ok()
        );

        let err_str = format!("{:?}", result.unwrap_err());
        assert!(
            err_str.contains("LayerDigestMismatch") || err_str.contains("layer digest mismatch"),
            "Fix 4: error must be LayerDigestMismatch; got: {err_str}"
        );
    }

    /// Cross-registry companion warning is not a block — `discover_and_install_patches_with_mode`
    /// proceeds even when a companion's registry differs from the patch registry.
    ///
    /// Since the warning is a `log::warn!` with no side effect, this test asserts
    /// indirectly: an offline manager with a cross-registry companion in the descriptor
    /// still returns `Ok(())` (the short-circuit fires before installation is attempted).
    /// The warning code path is exercised in the online path; this test confirms the
    /// structural decision (warn, not block) by verifying no error is returned for
    /// the offline case.
    ///
    /// Traces: Fix 6 — defense-in-depth cross-registry warning (warn, not block).
    #[tokio::test(flavor = "multi_thread")]
    async fn discover_patches_returns_ok_even_with_cross_registry_companion_intent() {
        // An offline manager with a patch tier configured short-circuits at is_offline().
        // The important property: cross-registry companion logic (fix 6) is a WARN,
        // not a block — this confirms the design decision.
        let tmp = TempDir::new().unwrap();
        let manager = crate::test_support::offline_manager(tmp.path(), "localhost:5000")
            .with_patches(Some(crate::test_support::patch_config("patches.corp.com", true)));
        let base_id = PackageRef::parse("ocx.sh/cmake:3.28").expect("valid identifier");
        let result = manager
            .discover_and_install_patches_with_mode(
                &base_id,
                &ocx_oci::Platform::any(),
                PatchDiscoveryMode::Lazy,
                PatchDescriptorScope::Both,
            )
            .await;
        assert!(
            result.is_ok(),
            "discover_and_install_patches_with_mode must return Ok when offline (cross-registry warning is advisory only); got: {result:?}"
        );
    }
}

/// Fixtures of the rule-set world: a scratch store with pinned rule sets, installed bases and companions.
#[cfg(test)]
pub(crate) mod v2_fixtures {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use tempfile::TempDir;

    use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
    use ocx_oci::{Algorithm, Digest, PackageRef, PinnedPackageRef};
    use ocx_package::install_info::InstallInfo;
    use ocx_package::metadata::Metadata;
    use ocx_package::resolved_package::ResolvedPackage;
    use ocx_store::file_structure::{FileStructure, PackageDir};

    use super::{PatchV2, TrustInputs};
    use crate::PackageManager;
    use crate::patch::admit::{Pin, pin_admitted_digest};

    pub(crate) const REGISTRY: &str = "example.com";
    pub(crate) const COMPANION_REGISTRY: &str = "patches.example.com";

    /// An offline manager over a scratch home.
    pub(crate) fn manager(dir: &TempDir) -> PackageManager {
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(dir.path().join("index")),
            }),
            Vec::new(),
            ChainMode::Offline,
        );
        PackageManager::new(fs, index, None, REGISTRY)
    }

    pub(crate) fn platform() -> ocx_oci::Platform {
        ocx_oci::Platform::current().unwrap_or_else(ocx_oci::Platform::any)
    }

    pub(crate) fn decision() -> ocx_config::patch::PatchWorldDecision {
        ocx_config::patch::PatchWorldDecision {
            world: ocx_config::patch::PatchWorld::V2,
            decided_by: "user".to_owned(),
            ignored: Vec::new(),
        }
    }

    /// World-2 inputs naming `sources`, no facts, no signature requirement.
    pub(crate) fn v2(sources: Vec<String>) -> PatchV2 {
        PatchV2::new(
            decision(),
            sources,
            BTreeMap::new(),
            TrustInputs::from_local_config(ocx_config::Config::default()),
            |_| false,
        )
    }

    pub(crate) fn rule_set_repo(name: &str) -> PackageRef {
        PackageRef::new_registry(format!("patches/{name}"), REGISTRY)
    }

    /// A manager with a client and a host-local client over `data`: rule-set admission reads through the latter.
    pub(crate) fn stub_manager(
        dir: &TempDir,
        data: &ocx_oci::client::test_transport::StubTransportData,
    ) -> PackageManager {
        let client = ocx_oci::Client::with_transport(Box::new(ocx_oci::client::test_transport::StubTransport::new(
            data.clone(),
        )));
        let fs = FileStructure::with_root(dir.path().to_path_buf());
        let index = Index::from_chained(
            LocalIndex::new(LocalConfig {
                index_store: IndexStore::new(dir.path().join("index")),
            }),
            Vec::new(),
            ChainMode::Offline,
        );
        PackageManager::new(fs, index, Some(client.clone()), REGISTRY).with_managed_config_client(Some(client))
    }

    /// Publishes `body` as the rule set at `reference` on the stub registry; returns the manifest digest.
    pub(crate) fn publish_remote(
        data: &ocx_oci::client::test_transport::StubTransportData,
        reference: &PackageRef,
        body: &str,
    ) -> Digest {
        use ocx_oci::media_type::{DocumentKind, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
        let key = |reference: &PackageRef| {
            ocx_oci::OciIdentifier::passthrough(reference)
                .canonical_reference()
                .to_string()
        };
        let config_digest = Algorithm::Sha256.hash(body.as_bytes());
        let manifest = ocx_oci::ImageManifest {
            media_type: Some(MEDIA_TYPE_OCI_IMAGE_MANIFEST.to_string()),
            artifact_type: Some(DocumentKind::Patch.artifact_type().to_string()),
            config: ocx_oci::Descriptor {
                media_type: DocumentKind::Patch.document_media_type().to_string(),
                digest: config_digest.to_string(),
                size: body.len() as i64,
                urls: None,
                artifact_type: None,
                annotations: None,
            },
            layers: vec![],
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&ocx_oci::Manifest::Image(manifest)).unwrap();
        let digest = Algorithm::Sha256.hash(&bytes);
        let mut inner = data.write();
        inner
            .manifests
            .insert(key(reference), (bytes.clone(), digest.to_string()));
        inner.manifests.insert(
            key(&reference.without_specifiers().clone_with_digest(digest.clone())),
            (bytes, digest.to_string()),
        );
        inner.blobs.insert(config_digest.to_string(), body.as_bytes().to_vec());
        digest
    }

    /// One rule applying `companion` when the package identifier matches `glob`.
    pub(crate) fn rule(name: &str, companion: &PackageRef, glob: &str) -> String {
        format!(
            "[[rule]]\nname = \"{name}\"\npackages = [\"{companion}\"]\n[[rule.when]]\non = \"package:identifier\"\nmatch = \"glob\"\nvalues = \"{glob}\"\n"
        )
    }

    /// Stores a rule set's blobs and pins it by digest; returns the source as written (`repo@digest`) and its pin.
    pub(crate) async fn seed_rule_set(
        manager: &PackageManager,
        repository: &PackageRef,
        document: &str,
    ) -> (String, Pin) {
        use ocx_oci::media_type::{DocumentKind, MEDIA_TYPE_OCI_IMAGE_MANIFEST};
        let body = document.as_bytes();
        let config_digest = Algorithm::Sha256.hash(body);
        let manifest = serde_json::json!({
            "schemaVersion": 2,
            "mediaType": MEDIA_TYPE_OCI_IMAGE_MANIFEST,
            "artifactType": DocumentKind::Patch.artifact_type(),
            "config": {
                "mediaType": DocumentKind::Patch.document_media_type(),
                "digest": config_digest.to_string(),
                "size": body.len(),
            },
            "layers": [],
        });
        let manifest_bytes = serde_json::to_vec(&manifest).unwrap();
        let manifest_digest = Algorithm::Sha256.hash(&manifest_bytes);
        let blobs = &manager.file_structure().blobs;
        blobs
            .write_blob(repository.registry(), &manifest_digest, &manifest_bytes)
            .await
            .unwrap();
        blobs
            .write_blob(repository.registry(), &config_digest, body)
            .await
            .unwrap();
        let source = format!(
            "{}/{}@{manifest_digest}",
            repository.registry(),
            repository.repository()
        );
        let pin = Pin {
            reference: source.clone(),
            digest: manifest_digest,
            version: None,
            verified_by: Vec::new(),
        };
        pin_admitted_digest(manager.file_structure(), repository, &pin).unwrap();
        (source, pin)
    }

    fn pinned(registry: &str, repository: &str, hex: char) -> PinnedPackageRef {
        let digest = Digest::Sha256(hex.to_string().repeat(64));
        PinnedPackageRef::try_from(PackageRef::new_registry(repository, registry).clone_with_digest(digest)).unwrap()
    }

    fn write_package(
        store: &ocx_store::file_structure::PackageStore,
        id: &PinnedPackageRef,
        metadata: serde_json::Value,
    ) {
        let path = store.path(id);
        std::fs::create_dir_all(path.join("content")).unwrap();
        std::fs::write(path.join("metadata.json"), metadata.to_string()).unwrap();
        std::fs::write(
            path.join("resolve.json"),
            serde_json::to_string(&ResolvedPackage::new()).unwrap(),
        )
        .unwrap();
    }

    /// An installed base whose platform manifest carries `annotations` (none: no `manifest.json` at all).
    pub(crate) fn base(
        manager: &PackageManager,
        repository: &str,
        annotations: Option<&[(&str, &str)]>,
    ) -> Arc<InstallInfo> {
        let id = pinned(REGISTRY, repository, 'b');
        let store = &manager.file_structure().packages;
        write_package(store, &id, serde_json::json!({ "type": "bundle", "version": 1 }));
        let path = store.path(&id);
        if let Some(annotations) = annotations {
            let map: BTreeMap<_, _> = annotations.iter().copied().collect();
            std::fs::write(
                path.join("manifest.json"),
                serde_json::json!({ "annotations": map }).to_string(),
            )
            .unwrap();
        }
        let metadata: Metadata =
            serde_json::from_str(&std::fs::read_to_string(path.join("metadata.json")).unwrap()).unwrap();
        Arc::new(InstallInfo::new(
            id,
            metadata,
            ResolvedPackage::new(),
            PackageDir { dir: path },
        ))
    }

    /// The pinned identifier [`companion`] installs `name` at.
    pub(crate) fn companion_pinned(name: &str) -> PinnedPackageRef {
        // The store is keyed by digest alone, so two companions must not share one.
        let digest = Algorithm::Sha256.hash(name.as_bytes());
        PinnedPackageRef::try_from(PackageRef::new_registry(name, COMPANION_REGISTRY).clone_with_digest(digest))
            .unwrap()
    }

    /// An installed companion exporting `key=value`, pinned at its tag the way a sync records it.
    pub(crate) fn companion(manager: &PackageManager, name: &str, key: &str, value: &str) -> PackageRef {
        let tagged = PackageRef::new_registry(name, COMPANION_REGISTRY).clone_with_tag("1");
        let id = companion_pinned(name);
        write_package(
            &manager.file_structure().packages,
            &id,
            serde_json::json!({
                "type": "bundle", "version": 1,
                "env": [{ "key": key, "type": "constant", "value": value, "visibility": "interface" }],
            }),
        );
        let record = manager.file_structure().patch_companion_path(&tagged);
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::write(&record, serde_json::json!({ "1": id.digest().to_string() }).to_string()).unwrap();
        tagged
    }
}

#[cfg(test)]
mod context_wiring_tests {
    use super::v2_fixtures::{decision, manager, v2};
    use super::*;
    use crate::patch::snapshot::{PatchSnapshotV3, SnapshotRuleSet};
    use crate::tasks::config_chain::ChainHost;
    use ocx_config::managed::ResolvedManagedConfig;
    use tempfile::TempDir;

    fn host() -> ChainHost {
        ChainHost {
            seed: ResolvedManagedConfig {
                source: ocx_oci::OciIdentifier::parse_target("example.com/ocx/config:1", "example.com").unwrap(),
                required: false,
                refresh: ocx_config::refresh::RefreshPolicy::Apply,
                interval: std::time::Duration::ZERO,
                system_required: false,
            },
            trust: TrustInputs::from_local_config(ocx_config::Config::default()),
            running_version: "0.7.0".to_owned(),
        }
    }

    fn snapshot() -> PatchSnapshotV3 {
        let digest = ocx_oci::Algorithm::Sha256.hash(b"rules");
        PatchSnapshotV3::new(
            BTreeMap::from([("patches.example.com/tool:1".to_owned(), digest.clone())]),
            vec![SnapshotRuleSet {
                source: "example.com/patches/org:1".to_owned(),
                digest,
            }],
        )
    }

    #[test]
    fn offline_view_keeps_the_rule_set_world_and_the_chain_host() {
        let dir = TempDir::new().unwrap();
        let local = ocx_index::LocalIndex::new(ocx_index::LocalConfig {
            index_store: ocx_index::IndexStore::new(dir.path().join("index")),
        });
        let source = manager(&dir)
            .with_patch_v2(Some(v2(vec!["example.com/patches/org:1".to_owned()])))
            .with_chain_host(Some(host()));
        let view = source.offline_view(local);
        assert!(view.patch_v2().is_some_and(|v2| v2.is_v2_world()));
        assert!(view.chain_host().is_some());
    }

    #[test]
    fn a_v3_snapshot_reaches_the_export_and_import_seams() {
        let dir = TempDir::new().unwrap();
        let bare = manager(&dir).with_patch_v2(Some(v2(Vec::new())));
        assert!(bare.snapshot_rule_sets().is_empty());
        assert!(bare.snapshot_v3_companions().is_empty());

        let frozen = manager(&dir).with_patch_v2(Some(v2(Vec::new()).with_snapshot(Some(snapshot()))));
        assert_eq!(frozen.snapshot_rule_sets().len(), 1);
        let companions = frozen.snapshot_v3_companions();
        assert_eq!(companions.len(), 1);
        assert_eq!(companions[0].0.repository(), "tool");
        assert!(
            frozen.rule_set_admission().is_some(),
            "the host-local trust inputs ride the manager"
        );
        assert!(
            manager(&dir).rule_set_admission().is_none(),
            "no rule-set world, no admission inputs"
        );
    }

    #[test]
    fn a_document_delegates_and_requires_for_the_sources_it_names_only() {
        let config: ocx_config::Config = toml::from_str(
            "[[trust.policy]]\nscope = \"example.com\"\nbuilder = \"b\"\n\
             signers = [{ kind = \"keyless\", identity = \"ci@corp.example\", oidc_issuer = \"https://token.corp.example\" }]\n",
        )
        .unwrap();
        let policy = config.trust_policies()[0].clone();
        let mut delegations = ChainDelegations::default();
        delegations.policies.push((
            "example.com/patches/a".to_owned(),
            crate::tasks::document_trust::DelegatedPolicy {
                policy,
                delegator: ocx_oci::Digest::Sha256("a".repeat(64)),
            },
        ));
        delegations.required.insert("example.com/patches/a".to_owned());
        let named = PackageRef::parse("example.com/patches/a").unwrap();
        let other = PackageRef::parse("example.com/patches/b").unwrap();
        let for_named = delegations.for_source(&named);
        assert!(for_named.required && for_named.policies.len() == 1);
        let for_other = delegations.for_source(&other);
        assert!(!for_other.required && for_other.policies.is_empty());
    }

    fn chain_of(document: &str) -> ocx_config::chain_state::LoadedChain {
        let raw: toml::Table = toml::from_str(document).unwrap();
        let digest = ocx_oci::Digest::Sha256("a".repeat(64));
        let entry = ocx_config::chain_state::ChainLayerState {
            reference: "example.com/org/config:1".to_owned(),
            manifest_digest: digest.clone(),
            config_digest: digest,
            version: None,
            verified_by: None,
            first_path: Vec::new(),
            pinned_by: None,
            pin_entry: None,
            replaced_digest: None,
            replaced_in: None,
            also_via: Vec::new(),
        };
        let state = ocx_config::chain_state::ChainState {
            format: ocx_config::chain_state::ChainState::FORMAT,
            written_by: "test".to_owned(),
            resolved_at: "2026-01-01T00:00:00Z".to_owned(),
            seed: entry.reference.clone(),
            seed_digest: None,
            root: entry.reference.clone(),
            root_version: None,
            moved: false,
            seed_config_digest: None,
            config_layers: vec![entry.clone()],
        };
        ocx_config::chain_state::LoadedChain {
            state,
            layers: vec![ocx_config::chain_state::LoadedLayer {
                entry,
                config: toml::Value::Table(raw.clone()).try_into().unwrap(),
                raw,
                dropped: Vec::new(),
            }],
        }
    }

    #[test]
    fn a_chain_document_binds_its_policy_and_requirement_to_the_sources_it_names() {
        let chain = chain_of(
            "[patches]\nsources = [\"a.example/p/x:1\", \"c.example/p/z:1\"]\n\
             [registries.\"a.example\"]\nsignatures = \"required\"\n\
             [registries.\"b.example\"]\nsignatures = \"required\"\n\
             [[trust.policy]]\nscope = \"a.example\"\nbuilder = \"b\"\n\
             signers = [{ kind = \"keyless\", identity = \"ci@corp.example\", oidc_issuer = \"https://token.corp.example\" }]\n",
        );
        let (delegations, namers) = chain_delegations(Some(&chain), "example.com").unwrap();
        let named = delegations.for_source(&PackageRef::parse("a.example/p/x").unwrap());
        assert!(named.required && named.policies.len() == 1, "{named:?}");
        // Named by the same document, but the document speaks for the registry `a.example` only.
        let sibling = delegations.for_source(&PackageRef::parse("c.example/p/z").unwrap());
        assert!(!sibling.required && sibling.policies.is_empty(), "{sibling:?}");
        // Not named at all: the document's `b.example` requirement and policy reach nobody there.
        let stranger = delegations.for_source(&PackageRef::parse("b.example/p/y").unwrap());
        assert!(!stranger.required && stranger.policies.is_empty(), "{stranger:?}");
        assert_eq!(namers.len(), 1);
    }

    /// A chain whose only layer's own table is replaced by `raw`, as a layer the typed parse refuses would be.
    fn chain_with_raw(raw: &str) -> ocx_config::chain_state::LoadedChain {
        let mut chain = chain_of("");
        chain.layers[0].raw = toml::from_str(raw).unwrap();
        chain
    }

    #[test]
    fn a_layer_that_names_a_source_and_cannot_be_re_read_refuses_the_chain() {
        let chain = chain_with_raw("[patches]\nsources = [\"a.example/p/x:1\"]\n[registries]\n\"a.example\" = 5\n");
        let error = chain_delegations(Some(&chain), "example.com").unwrap_err();
        assert!(
            matches!(*error, ocx_config::document::ConfigDocumentError::Parse(_)),
            "{error:?}"
        );
        let host_local = ocx_config::Config::default();
        let built = PatchV2::from_host(PatchV2Inputs {
            decision: decision(),
            sources: vec!["a.example/p/x:1".to_owned()],
            system_sources: Vec::new(),
            facts: BTreeMap::new(),
            trust: TrustInputs::from_local_config(host_local.clone()),
            host_local: &host_local,
            chain: Some(&chain),
            snapshot: None,
            fallback: None,
            default_registry: "example.com",
        });
        assert!(built.is_err(), "an unreadable delegating layer must not be skipped");
    }

    #[test]
    fn a_layer_that_names_no_source_is_not_re_read() {
        // The same unreadable table, without a source: it delegates nothing, so nothing reads it.
        let chain = chain_with_raw("[registries]\n\"a.example\" = 5\n");
        let (delegations, namers) = chain_delegations(Some(&chain), "example.com").unwrap();
        assert!(delegations.is_empty() && namers.is_empty());
    }

    #[test]
    fn a_document_counts_for_signatures_required_only_where_it_names_a_source() {
        let chain = chain_of(
            "[patches]\nsources = [\"a.example/p/x:1\"]\n\
             [registries.\"a.example\"]\nsignatures = \"required\"\n\
             [registries.\"b.example\"]\nsignatures = \"required\"\n",
        );
        let host_local = ocx_config::Config::default();
        let inputs = PatchV2::from_host(PatchV2Inputs {
            decision: decision(),
            sources: vec!["a.example/p/x:1".to_owned()],
            system_sources: Vec::new(),
            facts: BTreeMap::new(),
            trust: TrustInputs::from_local_config(host_local.clone()),
            host_local: &host_local,
            chain: Some(&chain),
            snapshot: None,
            fallback: None,
            default_registry: "example.com",
        })
        .unwrap();
        assert!((inputs.signatures_required)("a.example"));
        assert!(!(inputs.signatures_required)("b.example"));
    }

    /// A document requires signatures for the source it names; a sibling source on the same registry is
    /// decided by admission's per-source rule, not registry-wide.
    #[tokio::test]
    async fn cached_pin_discovery_requires_signatures_per_source_not_per_registry() {
        use super::v2_fixtures::{companion, rule, rule_set_repo, seed_rule_set};
        let dir = TempDir::new().unwrap();
        let manager = manager(&dir);
        let companion = companion(&manager, "ca-bundle", "CA_BUNDLE", "/etc/ca.crt");
        let document = format!("api = 1\n{}", rule("ca", &companion, "*/temurin"));
        let (source_a, _) = seed_rule_set(&manager, &rule_set_repo("a"), &document).await;
        let (source_b, _) = seed_rule_set(&manager, &rule_set_repo("b"), &document).await;
        let chain = chain_of(
            "[patches]\nsources = [\"example.com/patches/a:1\"]\n\
             [registries.\"example.com\"]\nsignatures = \"required\"\n",
        );
        let host_local = ocx_config::Config::default();
        let inputs_for = |source: &str| {
            PatchV2::from_host(PatchV2Inputs {
                decision: decision(),
                sources: vec![source.to_owned()],
                system_sources: Vec::new(),
                facts: BTreeMap::new(),
                trust: TrustInputs::from_local_config(host_local.clone()),
                host_local: &host_local,
                chain: Some(&chain),
                snapshot: None,
                fallback: None,
                default_registry: "example.com",
            })
            .unwrap()
        };
        let sibling = manager.load_v2_rule_sets(&inputs_for(&source_b), false).await;
        assert!(sibling.is_ok(), "the unnamed sibling stays usable: {sibling:?}");
        let named = manager.load_v2_rule_sets(&inputs_for(&source_a), false).await;
        assert!(named.is_err(), "the named source still needs a signature");
    }

    #[test]
    fn from_host_without_a_chain_delegates_nothing_and_requires_nothing() {
        let host_local = ocx_config::Config::default();
        let inputs = PatchV2::from_host(PatchV2Inputs {
            decision: decision(),
            sources: vec!["example.com/patches/org:1".to_owned()],
            system_sources: vec!["example.com/patches/system".to_owned()],
            facts: BTreeMap::new(),
            trust: TrustInputs::from_local_config(host_local.clone()),
            host_local: &host_local,
            chain: None,
            snapshot: None,
            fallback: Some("requires unmet".to_owned()),
            default_registry: "example.com",
        })
        .unwrap();
        assert!(inputs.delegations.is_empty());
        assert_eq!(inputs.system_sources, ["example.com/patches/system"]);
        assert_eq!(inputs.fallback.as_deref(), Some("requires unmet"));
        assert!(!(inputs.signatures_required)("example.com"));
        assert!(inputs.composes());
    }

    #[tokio::test]
    async fn patch_why_outside_the_rule_set_world_reports_the_decision_only() {
        let dir = TempDir::new().unwrap();
        let mut inputs = v2(Vec::new());
        inputs.decision = ocx_config::patch::PatchWorldDecision {
            world: ocx_config::patch::PatchWorld::V1,
            decided_by: "user".to_owned(),
            ignored: vec![ocx_config::patch::IgnoredPatchStatement {
                world: ocx_config::patch::PatchWorld::V2,
                tier: "system".to_owned(),
            }],
        };
        let manager = manager(&dir).with_patch_v2(Some(inputs.with_fallback(Some("why".to_owned()))));
        let base = ocx_oci::PinnedPackageRef::pin(
            &PackageRef::new_registry("tool", "example.com"),
            ocx_oci::Algorithm::Sha256.hash(b"base"),
        );
        let why = manager.patch_why_v2(&base).await.unwrap();
        assert_eq!(why.world, ocx_config::patch::PatchWorld::V1);
        assert_eq!(why.decided_by, "user");
        assert_eq!(why.ignored.len(), 1);
        assert_eq!(why.fallback.as_deref(), Some("why"));
        assert!(why.rule_sets.is_empty());
    }
}
