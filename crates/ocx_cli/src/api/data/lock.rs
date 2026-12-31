// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::collections::BTreeMap;

use ocx_console::Cell;
use ocx_oci::PinnedPackageRef;
use ocx_project::ProjectLock;
use serde::Serialize;

use crate::api::Printable;

/// One locked binding in the `ocx lock` report.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LockEntry {
    /// The binding's key in `ocx.toml`.
    pub name: String,
    /// The owning group: `default` for the top-level `[tools]` table, else the `[group.*]` key.
    pub group: String,
    /// The host platform's leaf digest; absent when no leaf, or more than one, fits the host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<ocx_oci::Digest>,
    /// Every leaf the lock records, keyed by the canonical platform string
    /// (`os/arch[/variant][+feature,…]` or `any`).
    pub platform_digests: BTreeMap<String, ocx_oci::Digest>,
}

/// The OCX version that `ocx.lock` records for the project.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LockedOcx {
    /// The text of `use-version` in `ocx.toml`.
    pub declared: String,
    /// The OCX package that the lock holds, pinned by digest.
    pub pinned_identifier: PinnedPackageRef,
    /// The version that this OCX reports.
    pub version: String,
}

/// The pull identifier of the OCX package with `digest`.
pub(crate) fn pinned_ocx(digest: &ocx_oci::Digest) -> PinnedPackageRef {
    PinnedPackageRef::pin(&ocx_oci::ocx_cli_identifier(), digest.clone())
}

/// Report emitted by `ocx lock`, `ocx add` and `ocx remove`: every locked binding.
///
/// Plain format: three-column table (Binding | Group | Digest) of the host-platform leaf.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LockReport {
    /// The locked bindings, in lock order.
    items: Vec<LockEntry>,
    /// The OCX version of the project; absent without `use-version`.
    #[serde(skip_serializing_if = "Option::is_none")]
    ocx: Option<LockedOcx>,
}

impl LockEntry {
    /// Builds a report entry from a [`LockedTool`](ocx_project::LockedTool); `digest` is the host leaf.
    pub fn from_tool(tool: &ocx_project::LockedTool, host: &ocx_oci::Platform) -> Self {
        let digest = match ocx_project::lookup_host_leaf(&tool.platforms, host) {
            ocx_oci::Selection::Found((digest, _key)) => Some(digest.clone()),
            ocx_oci::Selection::None | ocx_oci::Selection::Ambiguous(_) => None,
        };
        Self {
            name: tool.name.clone(),
            group: tool.group.clone(),
            digest,
            platform_digests: tool.platforms.clone(),
        }
    }
}

impl LockReport {
    /// The report of `lock`, with each digest taken for `host`.
    pub fn new(lock: &ProjectLock, host: &ocx_oci::Platform) -> Self {
        Self {
            items: lock.tools.iter().map(|tool| LockEntry::from_tool(tool, host)).collect(),
            ocx: lock.locked_self.as_ref().map(|table| LockedOcx {
                declared: table.declared.clone(),
                pinned_identifier: pinned_ocx(&table.digest),
                version: table.version.clone(),
            }),
        }
    }
}

impl Printable for LockReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "LockReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(entry.name.clone());
            rows[1].push(entry.group.clone());
            rows[2].push(entry.digest.as_ref().map(ToString::to_string).unwrap_or_default());
        }
        printer.print_table(
            &["Binding".into(), "Group".into(), "Digest".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entry names its binding `name`, like every other report row, and the root is at version 2.
    #[test]
    fn lock_entry_names_the_binding_name() {
        let entry = LockEntry {
            name: "cmake".into(),
            group: "default".into(),
            digest: None,
            platform_digests: BTreeMap::new(),
        };
        let json = serde_json::to_value(&entry).expect("serializes");
        assert_eq!(json["name"], "cmake");
        assert!(json.get("binding").is_none());
        assert_eq!(<LockReport as Printable>::SCHEMA_VERSION, 2);
    }
}
