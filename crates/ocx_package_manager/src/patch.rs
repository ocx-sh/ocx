// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Patch domain — descriptor types and blob persistence primitive
//! (`adr_infrastructure_patches.md`); the config layer is `ocx_config::patch`.

pub mod admit;
pub mod descriptor;
pub mod error;
pub mod evaluate;
pub mod persistence;
pub mod rule_set;
pub mod snapshot;

pub use descriptor::{CompanionEntry, PatchDescriptor, PatchDescriptorVersion, PatchRule};
pub use error::PatchError;
pub use persistence::{
    FetchedDescriptorBlobs, PersistedDigests, fetch_patch_descriptor_blobs, persist_patch_descriptor,
    probe_patch_descriptor_digest,
};
pub use snapshot::{PATCH_SNAPSHOT_FILE, PatchSnapshot, SnapshotVersion};
