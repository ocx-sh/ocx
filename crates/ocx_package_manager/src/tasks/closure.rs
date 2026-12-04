// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The metadata-only dependency closure walk shared by `inspect --closure`, `prepare_lazy`, `pull` and the
//! toolchain render.

use std::collections::{HashMap, HashSet};

use tokio::task::JoinSet;

use super::common::{blob_needs_fetch, load_config_metadata, select_platform, verify_requested_digest};
use crate::error::PackageErrorKind;
use ocx_package::{metadata, resolved_package::ResolvedPackage};
use ocx_store::file_structure;

/// Caps how many per-node fetch tasks [`gather_closure_nodes`] has spawned at once.
pub(super) const CLOSURE_FETCH_CONCURRENCY: usize = 8;

/// One node of a metadata-only dependency closure.
#[derive(Debug)]
pub struct ClosureNode {
    /// Digest-addressed; the tag is advisory, for display.
    pub identifier: ocx_oci::PinnedPackageRef,
    /// Digest of the node's metadata config blob, in [`identifier`](Self::identifier)'s registry.
    ///
    /// A deferred tool has no package directory, so this is the only route to its config blob.
    pub config_digest: ocx_oci::Digest,
    /// Composed from the root; `None` iff `is_root`.
    pub effective_visibility: Option<metadata::visibility::Visibility>,
    /// `None` means undeclared; `Some(empty)` asserts zero interface executables.
    pub binaries: Option<metadata::Binaries>,
    pub entrypoints: Vec<metadata::EntrypointName>,
    /// The node's own env vars, with declared visibility.
    pub env: Vec<ClosureEnvVar>,
    /// Declared integration namespace keys, in `BTreeMap` order.
    pub integrations: Vec<String>,
    pub dependencies: Vec<ClosureEdge>,
    pub is_root: bool,
}

/// One declared env var of a [`ClosureNode`]; `value` is the author's text, `${…}` keys unexpanded.
#[derive(Debug, Clone)]
pub struct ClosureEnvVar {
    pub key: String,
    pub kind: metadata::env::modifier::ModifierKind,
    /// The declared separator of a `list`-kind var; `None` for every other kind.
    pub separator: Option<String>,
    /// The author's value template, `${…}` keys unexpanded; `None` for an unknown modifier type.
    pub value: Option<String>,
    pub visibility: metadata::visibility::Visibility,
}

/// A declared dependency edge, as authored.
#[derive(Debug, Clone)]
pub struct ClosureEdge {
    pub identifier: ocx_oci::PinnedPackageRef,
    /// Declared edge visibility, not [`ClosureNode::effective_visibility`].
    pub visibility: metadata::visibility::Visibility,
    pub name: metadata::dependency::DependencyName,
}

/// Resolved identity (the platform-selected child for an image-index dep), config digest, metadata, declared edges.
type GatheredClosureNode = (
    ocx_oci::PinnedPackageRef,
    ocx_oci::Digest,
    metadata::ValidMetadata,
    Vec<ClosureEdge>,
);

/// A [`GatheredClosureNode`] tagged with its spawn slot, the edge's declared identity and whether a
/// source supplied the node's manifest.
type SlottedClosureNode = (
    usize,
    ocx_oci::PinnedPackageRef,
    ocx_oci::PinnedPackageRef,
    ocx_oci::Digest,
    metadata::ValidMetadata,
    Vec<ClosureEdge>,
    bool,
);

/// Stages `pinned`'s raw manifest bytes into the blob store when not already local, without ref-linking.
///
/// # Errors
///
/// Returns an error if the manifest cannot be fetched, fails its digest check, or cannot be written.
pub async fn stage_leaf_manifest(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    pinned: &ocx_oci::PinnedPackageRef,
) -> Result<(), PackageErrorKind> {
    if blob_needs_fetch(fs, pinned).await?
        && let Some((bytes, _, _)) = index
            .fetch_manifest_raw_bytes(pinned.as_identifier())
            .await
            .map_err(|error| PackageErrorKind::Internal(error.into()))?
    {
        verify_requested_digest(pinned, &bytes)?;
        fs.blobs
            .write_blob(pinned.registry(), &pinned.digest(), &bytes)
            .await
            .map_err(|error| PackageErrorKind::Internal(error.into()))?;
    }
    Ok(())
}

/// Walks the metadata-only dependency closure: deduped nodes, deps before dependents, root last.
///
/// Diamonds merge to their most-open visibility; one node error aborts the whole closure.
///
/// # Errors
///
/// See `adr_inspect_metadata_closure.md` Error Taxonomy: offline miss → `Internal(OfflineMode)`;
/// absent with a source consulted → `NotFound`; bad config → [`load_config_metadata`]'s errors;
/// no platform match → `FeatureMismatch`.
pub async fn walk_closure_nodes(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    offline: bool,
    root_pinned: &ocx_oci::PinnedPackageRef,
    root_metadata: &metadata::ValidMetadata,
    root_config_digest: ocx_oci::Digest,
    platform: &ocx_oci::Platform,
) -> Result<Vec<ClosureNode>, PackageErrorKind> {
    walk_closure_nodes_with_origins(
        fs,
        index,
        offline,
        root_pinned,
        root_metadata,
        root_config_digest,
        platform,
    )
    .await
    .map(|(nodes, _)| nodes)
}

/// [`walk_closure_nodes`] plus the resolved nodes whose manifest this walk read from a source: the walk
/// leaves a home copy behind, so a later pull would otherwise see a home hit and record no origin.
pub(super) async fn walk_closure_nodes_with_origins(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    offline: bool,
    root_pinned: &ocx_oci::PinnedPackageRef,
    root_metadata: &metadata::ValidMetadata,
    root_config_digest: ocx_oci::Digest,
    platform: &ocx_oci::Platform,
) -> Result<(Vec<ClosureNode>, HashSet<ocx_oci::PinnedPackageRef>), PackageErrorKind> {
    let frontier = closure_edges_from_metadata(root_metadata);
    let (gathered, resolved_identity, network) = gather_closure_nodes(fs, index, offline, frontier, platform).await?;
    let nodes = fold_effective_visibility(
        root_pinned,
        root_metadata,
        root_config_digest,
        gathered,
        &resolved_identity,
    );
    Ok((nodes, network))
}

/// Per-gather invariants shared by every spawned fetch.
struct GatherContext<'a> {
    fs: &'a file_structure::FileStructure,
    index: &'a ocx_index::Index,
    offline: bool,
    platform: &'a ocx_oci::Platform,
}

/// Parallel BFS metadata gather; returns nodes deduped by resolved identity plus the declared→resolved alias map.
async fn gather_closure_nodes(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    offline: bool,
    frontier: Vec<ClosureEdge>,
    platform: &ocx_oci::Platform,
) -> Result<
    (
        Vec<GatheredClosureNode>,
        HashMap<ocx_oci::PinnedPackageRef, ocx_oci::PinnedPackageRef>,
        HashSet<ocx_oci::PinnedPackageRef>,
    ),
    PackageErrorKind,
> {
    let context = GatherContext {
        fs,
        index,
        offline,
        platform,
    };
    let mut visited: HashSet<ocx_oci::PinnedPackageRef> = HashSet::new();
    let mut tasks: JoinSet<Result<SlottedClosureNode, PackageErrorKind>> = JoinSet::new();
    let mut next_slot = 0usize;
    // Slots are assigned at discovery, not admission, or the output order follows scheduling.
    let mut pending: std::collections::VecDeque<(usize, ClosureEdge)> = std::collections::VecDeque::new();

    fn spawn(
        tasks: &mut JoinSet<Result<SlottedClosureNode, PackageErrorKind>>,
        context: &GatherContext<'_>,
        slot: usize,
        edge: ClosureEdge,
    ) {
        let fs = context.fs.clone();
        let index = context.index.clone();
        let offline = context.offline;
        let platform = context.platform.clone();
        tasks.spawn(async move {
            let declared = edge.identifier.clone();
            let (resolved_pinned, config_digest, metadata, edges, from_network) =
                fetch_closure_node(&fs, &index, offline, &declared, &platform).await?;
            Ok((
                slot,
                declared,
                resolved_pinned,
                config_digest,
                metadata,
                edges,
                from_network,
            ))
        });
    }

    // Bounds spawned tasks, not just fetch bodies: a `Semaphore` inside each task would still spawn the whole frontier.
    fn admit(
        tasks: &mut JoinSet<Result<SlottedClosureNode, PackageErrorKind>>,
        context: &GatherContext<'_>,
        pending: &mut std::collections::VecDeque<(usize, ClosureEdge)>,
    ) {
        while tasks.len() < CLOSURE_FETCH_CONCURRENCY {
            let Some((slot, edge)) = pending.pop_front() else {
                break;
            };
            spawn(tasks, context, slot, edge);
        }
    }

    for edge in frontier {
        if visited.insert(edge.identifier.strip_advisory()) {
            let slot = next_slot;
            next_slot += 1;
            pending.push_back((slot, edge));
        }
    }
    admit(&mut tasks, &context, &mut pending);

    let mut slots: Vec<Option<GatheredClosureNode>> = Vec::new();
    // A `ClosureEdge` names the declared identity, which differs from the resolved node for an image-index dep.
    let mut resolved_identity: HashMap<ocx_oci::PinnedPackageRef, ocx_oci::PinnedPackageRef> = HashMap::new();
    // Two declared edges can resolve to one digest; without this dedup claims double-count downstream.
    let mut resolved_seen: HashSet<ocx_oci::PinnedPackageRef> = HashSet::new();
    let mut network: HashSet<ocx_oci::PinnedPackageRef> = HashSet::new();
    while let Some(joined) = tasks.join_next().await {
        let (slot, declared, resolved_pinned, config_digest, metadata, edges, from_network) =
            joined.map_err(|_| PackageErrorKind::TaskPanicked)??;
        if from_network {
            network.insert(resolved_pinned.strip_advisory());
        }
        resolved_identity.insert(declared.strip_advisory(), resolved_pinned.strip_advisory());

        for child_edge in &edges {
            if visited.insert(child_edge.identifier.strip_advisory()) {
                let slot = next_slot;
                next_slot += 1;
                pending.push_back((slot, child_edge.clone()));
            }
        }

        if resolved_seen.insert(resolved_pinned.strip_advisory()) {
            if slot >= slots.len() {
                slots.resize_with(slot + 1, || None);
            }
            slots[slot] = Some((resolved_pinned, config_digest, metadata, edges));
        }

        admit(&mut tasks, &context, &mut pending);
    }

    Ok((slots.into_iter().flatten().collect(), resolved_identity, network))
}

/// Fetches one closure node; a dep pinned to an image index resolves to its platform-selected child.
async fn fetch_closure_node(
    fs: &file_structure::FileStructure,
    index: &ocx_index::Index,
    offline: bool,
    dep_pinned: &ocx_oci::PinnedPackageRef,
    platform: &ocx_oci::Platform,
) -> Result<
    (
        ocx_oci::PinnedPackageRef,
        ocx_oci::Digest,
        metadata::ValidMetadata,
        Vec<ClosureEdge>,
        bool,
    ),
    PackageErrorKind,
> {
    let dep_identifier = dep_pinned.as_identifier().clone();
    // Probed before the read that fetches the manifest, which leaves a home copy behind.
    let dep_origin = super::resolve::probe_manifest_origin(index, &dep_identifier, offline).await;
    let manifest = match index
        .fetch_manifest(&dep_identifier, ocx_index::IndexOperation::Resolve)
        .await
        .map_err(|error| PackageErrorKind::Internal(error.into()))?
    {
        Some((_, manifest)) => manifest,
        None => return Err(closure_fetch_miss(offline)),
    };

    let mut from_network = dep_origin == ocx_index::BlobOrigin::Network;
    let (resolved_pinned, image) = match manifest {
        ocx_oci::Manifest::Image(img) => (dep_pinned.clone(), img),
        ocx_oci::Manifest::ImageIndex(_) => {
            let selected =
                select_platform(index, &dep_identifier, platform, ocx_index::IndexOperation::Resolve).await?;
            let child_pinned =
                ocx_oci::PinnedPackageRef::try_from(selected.clone()).map_err(|_| PackageErrorKind::DigestMissing)?;
            from_network = super::resolve::probe_manifest_origin(index, &selected, offline).await
                == ocx_index::BlobOrigin::Network;
            let image = match index
                .fetch_manifest(&selected, ocx_index::IndexOperation::Resolve)
                .await
                .map_err(|error| PackageErrorKind::Internal(error.into()))?
            {
                Some((_, ocx_oci::Manifest::Image(img))) => img,
                Some((_, ocx_oci::Manifest::ImageIndex(_))) | None => return Err(closure_fetch_miss(offline)),
            };
            (child_pinned, image)
        }
    };

    stage_leaf_manifest(fs, index, &resolved_pinned).await?;

    let config_digest = config_blob_digest(&image)?;
    let metadata = load_config_metadata(index, &resolved_pinned, &image).await?;
    let edges = closure_edges_from_metadata(&metadata);
    Ok((resolved_pinned, config_digest, metadata, edges, from_network))
}

/// The digest of an image manifest's config descriptor, the OCX metadata blob.
///
/// # Errors
///
/// Returns an error if the config descriptor's digest string is malformed.
pub fn config_blob_digest(image: &ocx_oci::ImageManifest) -> Result<ocx_oci::Digest, PackageErrorKind> {
    ocx_oci::Digest::try_from(image.config.digest.as_str())
        .map_err(|e| PackageErrorKind::Internal(crate::Error::from(e)))
}

/// A closure manifest miss: an offline policy block, or a genuine not-found when a source could be consulted.
fn closure_fetch_miss(offline: bool) -> PackageErrorKind {
    if offline {
        PackageErrorKind::Internal(crate::Error::OfflineMode)
    } else {
        PackageErrorKind::NotFound
    }
}

/// A node's declared dependency edges, as authored.
fn closure_edges_from_metadata(metadata: &metadata::ValidMetadata) -> Vec<ClosureEdge> {
    metadata
        .dependencies()
        .iter()
        .map(|dep| ClosureEdge {
            identifier: dep.identifier.clone(),
            visibility: dep.visibility,
            name: dep.name(),
        })
        .collect()
}

/// Pure visibility fold, the same algorithm as
/// [`ocx_package::resolved_package::ResolvedPackage::with_dependencies`], over gathered metadata.
fn fold_effective_visibility(
    root_pinned: &ocx_oci::PinnedPackageRef,
    root_metadata: &metadata::ValidMetadata,
    root_config_digest: ocx_oci::Digest,
    gathered: Vec<GatheredClosureNode>,
    resolved_identity: &HashMap<ocx_oci::PinnedPackageRef, ocx_oci::PinnedPackageRef>,
) -> Vec<ClosureNode> {
    let by_identity: HashMap<ocx_oci::PinnedPackageRef, GatheredClosureNode> = gathered
        .into_iter()
        .map(|entry| (entry.0.strip_advisory(), entry))
        .collect();

    // Post-order: each node's `ResolvedPackage` needs its children's first.
    let mut resolved: HashMap<ocx_oci::PinnedPackageRef, ResolvedPackage> = HashMap::new();
    let mut order: Vec<ocx_oci::PinnedPackageRef> = Vec::new();
    let root_edges = closure_edges_from_metadata(root_metadata);
    for edge in &root_edges {
        let resolved_key = resolved_edge_identity(resolved_identity, edge);
        visit_closure_node(
            &resolved_key,
            &by_identity,
            resolved_identity,
            &mut resolved,
            &mut order,
        );
    }

    // Keyed by resolved identity, or an image-index dep fragments into two packages.
    let root_children: Vec<(
        ocx_oci::PinnedPackageRef,
        ResolvedPackage,
        metadata::visibility::Visibility,
    )> = root_edges
        .iter()
        .map(|edge| {
            let resolved_key = resolved_edge_identity(resolved_identity, edge);
            let child_resolved = resolved.get(&resolved_key).cloned().unwrap_or_default();
            (resolved_key, child_resolved, edge.visibility)
        })
        .collect();
    let effective: HashMap<ocx_oci::PinnedPackageRef, metadata::visibility::Visibility> = ResolvedPackage::new()
        .with_dependencies(root_children)
        .dependencies
        .into_iter()
        .map(|dep| (dep.identifier.strip_advisory(), dep.visibility))
        .collect();

    let mut nodes: Vec<ClosureNode> = order
        .into_iter()
        .map(|key| {
            let (identifier, config_digest, metadata, edges) = by_identity
                .get(&key)
                .expect("fold_effective_visibility only visits keys populated by gather_closure_nodes");
            let effective_visibility = Some(
                *effective
                    .get(&key)
                    .expect("every gathered node is reachable from root by construction"),
            );
            ClosureNode {
                identifier: identifier.clone(),
                config_digest: config_digest.clone(),
                effective_visibility,
                binaries: metadata.binaries().cloned(),
                entrypoints: metadata
                    .entrypoints()
                    .map(|entries| entries.names().cloned().collect())
                    .unwrap_or_default(),
                env: closure_env_vars(metadata),
                integrations: closure_integrations(metadata),
                dependencies: edges.clone(),
                is_root: false,
            }
        })
        .collect();

    nodes.push(ClosureNode {
        identifier: root_pinned.clone(),
        config_digest: root_config_digest,
        effective_visibility: None,
        binaries: root_metadata.binaries().cloned(),
        entrypoints: root_metadata
            .entrypoints()
            .map(|entries| entries.names().cloned().collect())
            .unwrap_or_default(),
        env: closure_env_vars(root_metadata),
        integrations: closure_integrations(root_metadata),
        dependencies: root_edges,
        is_root: true,
    });

    nodes
}

/// A node's own declared env vars, unfiltered, so both surface projections gate per-axis later.
fn closure_env_vars(metadata: &metadata::ValidMetadata) -> Vec<ClosureEnvVar> {
    metadata
        .env()
        .into_iter()
        .flatten()
        .map(|var| ClosureEnvVar {
            key: var.key.clone(),
            kind: metadata::env::modifier::ModifierKind::try_from(&var.modifier)
                .expect("ValidMetadata rejects unknown modifier types before any closure walk"),
            separator: match &var.modifier {
                metadata::env::modifier::Modifier::List(list) => list.separator.clone(),
                _ => None,
            },
            value: var.value().map(str::to_owned),
            visibility: var.visibility,
        })
        .collect()
}

/// A node's own declared integration namespace keys, unfiltered; payloads need an install path it lacks.
fn closure_integrations(metadata: &metadata::ValidMetadata) -> Vec<String> {
    metadata
        .integrations()
        .iter()
        .map(|(namespace, _)| namespace.to_owned())
        .collect()
}

/// The resolved identity [`gather_closure_nodes`] gathered `edge` under.
fn resolved_edge_identity(
    resolved_identity: &HashMap<ocx_oci::PinnedPackageRef, ocx_oci::PinnedPackageRef>,
    edge: &ClosureEdge,
) -> ocx_oci::PinnedPackageRef {
    resolved_identity
        .get(&edge.identifier.strip_advisory())
        .cloned()
        .expect("gather_closure_nodes populates the alias map for every edge reachable from root")
}

/// Post-order DFS memoizing each node's [`ResolvedPackage`] under its resolved identity.
fn visit_closure_node(
    key: &ocx_oci::PinnedPackageRef,
    by_identity: &HashMap<ocx_oci::PinnedPackageRef, GatheredClosureNode>,
    resolved_identity: &HashMap<ocx_oci::PinnedPackageRef, ocx_oci::PinnedPackageRef>,
    resolved: &mut HashMap<ocx_oci::PinnedPackageRef, ResolvedPackage>,
    order: &mut Vec<ocx_oci::PinnedPackageRef>,
) {
    if resolved.contains_key(key) {
        return;
    }
    let (_, _, _, edges) = by_identity
        .get(key)
        .expect("gather_closure_nodes populates by_identity for every edge reachable from root");
    let children: Vec<(
        ocx_oci::PinnedPackageRef,
        ResolvedPackage,
        metadata::visibility::Visibility,
    )> = edges
        .iter()
        .map(|edge| {
            let child_key = resolved_edge_identity(resolved_identity, edge);
            visit_closure_node(&child_key, by_identity, resolved_identity, resolved, order);
            let child_resolved = resolved.get(&child_key).cloned().unwrap_or_default();
            (child_key, child_resolved, edge.visibility)
        })
        .collect();
    resolved.insert(key.clone(), ResolvedPackage::new().with_dependencies(children));
    order.push(key.clone());
}
