// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The vendor manifest: `DIR/manifest.json` of `ocx vendor`, the document a build rule reads instead of the store.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use ocx_oci::PinnedIdentity;
use ocx_util::fs::path::RelativePath;

use crate::report::InspectReport;

/// File name of the manifest inside `DIR`.
pub const MANIFEST_FILE: &str = "manifest.json";

/// Value of `schema_version`; bumped only through the contract ledger.
pub const SCHEMA_VERSION: u32 = 1;

/// The vendor manifest, `https://ocx.sh/schemas/vendor-manifest/v1.json`: the inspect report plus the `vendor` object.
///
/// Every path field of `vendor` is relative to `DIR`, `/`-separated.
#[derive(Serialize, JsonSchema)]
pub struct VendorManifest {
    /// Always [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The inspect report for the same selection.
    #[serde(flatten)]
    pub report: InspectReport,
    /// Absent after `--manifest-only`: nothing is on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<VendorTree>,
}

/// What a full run put on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct VendorTree {
    /// The link modes that were applied.
    #[serde(rename = "link_modes")]
    pub link_mode: LinkModes,
    /// One row per package of the closure.
    pub packages: Vec<VendorPackage>,
    /// One row per name on the interface surface.
    pub launchers: Vec<VendorLauncher>,
}

/// The mode applied to each link kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LinkModes {
    /// Mode for symbolic links.
    pub symlink: LinkMode,
    /// Mode for hard links.
    pub hardlink: LinkMode,
}

/// How one kind of link is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LinkMode {
    /// Write the link.
    Keep,
    /// Write what the link resolves to.
    Copy,
    /// Write no link.
    Skip,
}

/// One package of the closure on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct VendorPackage {
    /// The package as resolved: `identifier`, `pinned_identifier` and `digest`.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// `p/<HEX16>`.
    pub package_dir: RelativePath,
    /// `<package_dir>/c`.
    pub content_dir: RelativePath,
    /// The package's entry-point directory, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entrypoints_dir: Option<RelativePath>,
    /// Every symlink of the content; sorted by `path`.
    pub symlinks: Vec<SymlinkEntry>,
    /// Every group of hard-linked names; sorted.
    pub hardlinks: Vec<HardlinkGroup>,
    /// The site-patch companions applied to this package; omitted when none is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub patches: Vec<PinnedIdentity>,
}

/// A symlink of a package's content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SymlinkEntry {
    /// Relative to `DIR`.
    pub path: String,
    /// The link text.
    #[serde(rename = "link_target")]
    pub target: String,
}

/// Every name of one hard-linked file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HardlinkGroup {
    /// Relative to `DIR`; sorted; two or more.
    #[serde(rename = "files")]
    pub paths: Vec<String>,
}

/// A launcher under `l/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VendorLauncher {
    /// The exposed name.
    pub name: String,
    /// `l/<name>[.exe]`.
    pub launcher_path: RelativePath,
    /// `l/<name>.launch`, the record the launcher reads.
    pub record_path: RelativePath,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_mode_serializes_snake_case() {
        assert_eq!(serde_json::to_string(&LinkMode::Keep).expect("serializes"), "\"keep\"");
    }
}
