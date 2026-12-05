// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

pub mod export_fixture;
pub mod manifest_source;
pub mod warnings;

use std::path::Path;

use ocx_config::patch::ResolvedPatchConfig;
use ocx_index::{ChainMode, Index, IndexStore, LocalConfig, LocalIndex};
use ocx_store::file_structure::FileStructure;

use crate::PackageManager;

/// A manager over a fresh home at `home` with no index source and the given client.
pub fn manager(home: &Path, registry: &str, client: Option<ocx_oci::Client>) -> PackageManager {
    let fs = FileStructure::with_root(home.to_path_buf());
    let local_index = LocalIndex::new(LocalConfig {
        index_store: IndexStore::machine_local(&fs),
    });
    let index = Index::from_chained(local_index, vec![], ChainMode::Offline);
    PackageManager::new(fs, index, client, registry)
}

/// A manager over a fresh home at `home` with no client and no source: `is_offline()` is `true`.
pub fn offline_manager(home: &Path, registry: &str) -> PackageManager {
    manager(home, registry, None)
}

/// A manager whose client is real but unreachable: `is_offline()` is `false`, and network calls fail.
pub fn online_manager(home: &Path, registry: &str) -> PackageManager {
    manager(home, registry, Some(ocx_oci::ClientBuilder::new().build()))
}

/// A patch tier on `registry` with the default path template and the given fail posture.
pub fn patch_config(registry: &str, required: bool) -> ResolvedPatchConfig {
    ResolvedPatchConfig {
        system_required: false,
        no_patches: std::collections::BTreeSet::new(),
        registry: registry.to_string(),
        path_template: "{registry}/{repository}".to_string(),
        required,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_and_online_managers_differ_in_client_and_patch_config_carries_posture() {
        let tmp = tempfile::TempDir::new().expect("tempdir");
        assert!(offline_manager(tmp.path(), "r.example").is_offline());
        assert!(!online_manager(tmp.path(), "r.example").is_offline());
        let cfg = patch_config("p.example", true);
        assert!(cfg.required);
        assert_eq!(cfg.registry, "p.example");
    }
}
