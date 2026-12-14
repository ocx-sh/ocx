// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Builders of the inspect report: project lib-level inspect results and composed entries into the
//! `ocx_package::report` wire types, so `ocx inspect` and the vendor manifest build one report.

use std::fmt;

use ocx_oci::digest::error::DigestError;
use ocx_oci::platform::error::PlatformError;
use ocx_oci::{Digest, PinnedPackageRef};
use ocx_package::metadata::env::entry::Entry;
use ocx_package::report::{
    BinaryAttribution, Body, CandidateOut, ChainOut, ClosureDepOut, ClosureEdgeOut, ClosureOut, ConflictsOut,
    EntrypointConflictOut, EnvEntry, EnvVarAttribution, Layer, NamespaceAttribution, PackageInspect,
    RepositoryConflictOut, Resolution, SurfaceOut, SurfacesOut,
};
use ocx_util::size::ByteSize;

use crate::{
    ClosureConflicts, ClosureEdge, ClosureEnvVar, ClosureNode, InspectClosure, InspectResult, ResolvedChain, Surface,
};

/// Projects admitted `(identifier, claimed name)` pairs into the wire shape, for `binaries` and
/// `entrypoints` alike (`adr_declared_binaries_metadata.md` §4 Decision A).
pub fn binary_attributions<T: fmt::Display>(pairs: &[(PinnedPackageRef, T)]) -> Vec<BinaryAttribution> {
    pairs
        .iter()
        .map(|(identifier, name)| BinaryAttribution {
            name: name.to_string(),
            package: Some(identifier.to_string()),
        })
        .collect()
}

/// Project composed env entries into the inspect report's wire shape, unmerged and in application order.
pub fn env_entries(entries: &[Entry]) -> Vec<EnvEntry> {
    entries
        .iter()
        .map(|entry| EnvEntry {
            key: entry.key.clone(),
            value: entry.value.clone(),
            kind: entry.kind,
            separator: entry.separator.clone(),
            package: entry.package.as_ref().map(ToString::to_string),
            source: None,
        })
        .collect()
}

/// Projects admitted `(identifier, ClosureEnvVar)` pairs into the wire shape.
pub fn env_var_attributions(pairs: &[(PinnedPackageRef, ClosureEnvVar)]) -> Vec<EnvVarAttribution> {
    pairs
        .iter()
        .map(|(identifier, var)| EnvVarAttribution {
            key: var.key.clone(),
            kind: var.kind,
            separator: var.separator.clone(),
            package: Some(identifier.to_string()),
            value: var.value.clone(),
        })
        .collect()
}

/// Projects admitted `(identifier, namespace key)` pairs into the wire shape.
pub fn namespace_attributions(pairs: &[(PinnedPackageRef, String)]) -> Vec<NamespaceAttribution> {
    pairs
        .iter()
        .map(|(identifier, namespace)| NamespaceAttribution {
            namespace: namespace.clone(),
            package: Some(identifier.to_string()),
        })
        .collect()
}

/// Projects a lib-level metadata closure into the wire shape: `deps`, both `surface` views and `conflicts`.
///
/// By reference, so a caller that still walks the closure's nodes builds the same projection `ocx inspect` prints.
pub fn closure_out(closure: &InspectClosure) -> ClosureOut {
    ClosureOut {
        // The root is not a dep: the top-level `identifier` already names it.
        deps: closure
            .nodes
            .iter()
            .filter(|node| !node.is_root)
            .map(closure_dep_out)
            .collect(),
        surface: SurfacesOut {
            interface: surface_out(&closure.interface),
            private: surface_out(&closure.private),
        },
        conflicts: conflicts_out(&closure.conflicts),
    }
}

fn surface_out(surface: &Surface) -> SurfaceOut {
    SurfaceOut {
        binaries: binary_attributions(&surface.binaries),
        entrypoints: binary_attributions(&surface.entrypoints),
        env: env_var_attributions(&surface.env),
        integrations: namespace_attributions(&surface.integrations),
        binaries_complete: surface.binaries_complete,
    }
}

fn closure_dep_out(node: &ClosureNode) -> ClosureDepOut {
    ClosureDepOut {
        name: node.identifier.as_identifier().name().to_string(),
        identifier: node.identifier.as_identifier().without_digest(),
        pinned_identifier: node.identifier.clone(),
        digest: node.identifier.digest(),
        effective_visibility: node.effective_visibility,
        binaries: node
            .binaries
            .as_ref()
            .map(|binaries| binaries.iter().map(ToString::to_string).collect()),
        entrypoints: node.entrypoints.iter().map(ToString::to_string).collect(),
        integrations: node.integrations.clone(),
        dependencies: node.dependencies.iter().map(closure_edge_out).collect(),
    }
}

fn closure_edge_out(edge: &ClosureEdge) -> ClosureEdgeOut {
    ClosureEdgeOut {
        identifier: edge.identifier.clone(),
        visibility: edge.visibility,
        name: edge.name.to_string(),
    }
}

fn conflicts_out(conflicts: &ClosureConflicts) -> ConflictsOut {
    ConflictsOut {
        entrypoints: conflicts
            .entrypoints
            .iter()
            .map(|conflict| EntrypointConflictOut {
                name: conflict.name.to_string(),
                packages: conflict.packages.iter().map(ToString::to_string).collect(),
            })
            .collect(),
        repositories: conflicts
            .repositories
            .iter()
            .map(|conflict| RepositoryConflictOut {
                repository: conflict.repository.to_string(),
                digests: conflict.digests.clone(),
            })
            .collect(),
    }
}

/// Projects raw OCI layer descriptors onto the report surface.
///
/// # Errors
///
/// A layer descriptor whose digest is not an OCI digest.
pub fn layers_from_descriptors(descriptors: &[ocx_oci::Descriptor]) -> Result<Vec<Layer>, DigestError> {
    descriptors
        .iter()
        .map(|descriptor| {
            Ok(Layer {
                digest: Digest::try_from(descriptor.digest.as_str())?,
                media_type: descriptor.media_type.clone(),
                size: byte_size(descriptor.size),
            })
        })
        .collect()
}

/// A wire size from the manager, which reports an unknown one as negative.
fn byte_size(size: i64) -> Option<ByteSize> {
    u64::try_from(size).ok().map(ByteSize::from)
}

/// Builds one report entry; `name` is how the caller addressed the package, `identifier` the
/// expanded request, and `platform` matters only under `--resolve`.
///
/// # Errors
///
/// A layer descriptor whose digest is not an OCI digest.
pub fn package_inspect(
    name: String,
    identifier: ocx_oci::PackageRef,
    platform: ocx_oci::Platform,
    result: InspectResult,
) -> Result<PackageInspect, DigestError> {
    Ok(match result {
        InspectResult::Candidates {
            pinned,
            candidates,
            annotations,
        } => PackageInspect {
            name,
            identifier,
            body: Body::Candidates {
                candidates: candidates
                    .into_iter()
                    .map(|c| CandidateOut {
                        digest: c.identifier.digest(),
                        pinned: c.identifier,
                        platform: c.platform,
                        media_type: Some(c.media_type),
                        size: byte_size(c.size),
                    })
                    .collect(),
                pinned,
                annotations,
            },
        },
        InspectResult::Manifest {
            pinned,
            metadata,
            layers,
            annotations,
            closure,
        } => PackageInspect {
            name,
            identifier,
            body: Body::Manifest {
                pinned,
                metadata: metadata.into(),
                layers: layers_from_descriptors(&layers)?,
                annotations,
                closure: closure.as_ref().map(closure_out),
            },
        },
        InspectResult::Resolved {
            pinned,
            metadata,
            chain,
            closure,
        } => PackageInspect {
            name,
            identifier,
            body: Body::Resolved {
                pinned,
                platform,
                metadata: metadata.into(),
                layers: layers_from_descriptors(&chain.final_manifest.layers)?,
                annotations: chain.final_manifest.annotations.clone().unwrap_or_default(),
                resolution: resolution_from_chain(&chain),
                closure: closure.as_ref().map(closure_out),
            },
        },
    })
}

/// Builds one entry straight from a locked toolchain binding (`ocx inspect` default mode): a pure
/// projection with no registry read and no pinned artifact.
///
/// # Errors
///
/// A platform key that is not a canonical platform string.
pub fn package_inspect_locked(
    name: String,
    identifier: ocx_oci::PackageRef,
    platforms: &std::collections::BTreeMap<String, Digest>,
) -> Result<PackageInspect, PlatformError> {
    let candidates = platforms
        .iter()
        .map(|(platform, digest)| {
            Ok(CandidateOut {
                digest: digest.clone(),
                pinned: PinnedPackageRef::pin(&identifier, digest.clone()),
                platform: platform.parse()?,
                media_type: None,
                size: None,
            })
        })
        .collect::<Result<_, PlatformError>>()?;
    Ok(PackageInspect {
        name,
        identifier,
        body: Body::Locked { candidates },
    })
}

fn resolution_from_chain(chain: &ResolvedChain) -> Resolution {
    Resolution {
        pinned: chain.pinned.clone(),
        chain: chain
            .chain
            .iter()
            .map(|blob| ChainOut {
                digest: blob.identifier.digest(),
                role: blob.role.to_string(),
                media_type: blob.media_type.clone(),
                size: byte_size(blob.size),
            })
            .collect(),
    }
}
