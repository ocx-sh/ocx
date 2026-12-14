// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_console::Cell;
use ocx_oci::{PinnedIdentity, PinnedPackageRef};
use ocx_util::wire_words;
use serde::Serialize;

use crate::api::Printable;

wire_words! {
    /// Whether a locked tool is already in the object store or would be
    /// pulled by a real `ocx pull`.
    #[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
    pub enum PullStatus {
        /// Already in the object store.
        Unchanged = "unchanged",
        /// A real `ocx pull` would download it.
        WouldPull = "would_pull",
    }
}

/// A single dry-run preview row.
///
/// `path` is the package root directory (parent of `content/` and
/// `launchers/`) for `unchanged` rows and absent for `would_pull` rows, where
/// nothing has been materialised yet.
#[derive(Serialize, schemars::JsonSchema)]
pub struct DryRunEntry {
    /// The locked tool: `identifier` is digest-free, the pin sits beside it.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// Whether the tool is already in the store or would be pulled.
    pub status: PullStatus,
    /// The package root; absent when nothing is materialised yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// The pin the plain table shortens; JSON carries it through `identity`.
    #[serde(skip)]
    #[schemars(skip)]
    plain: PinnedPackageRef,
}

impl DryRunEntry {
    pub fn new(package: PinnedPackageRef, status: PullStatus, path: Option<PathBuf>) -> Self {
        let identity = PinnedIdentity::from_pinned(&package);
        Self {
            identity,
            status,
            path,
            plain: package,
        }
    }
}

/// Preview of what `ocx pull` would do without writing to the store.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PullDryRun {
    /// One entry per locked tool, in lock-file order.
    pub items: Vec<DryRunEntry>,
}

impl PullDryRun {
    pub fn new(items: Vec<DryRunEntry>) -> Self {
        Self { items }
    }
}

impl Printable for PullDryRun {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "PullDryRun";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for entry in &self.items {
            // Shortened, not dropped: a locked leaf has no tag, so the digest is its only version.
            rows[0].push(format!(
                "{}@{}",
                entry.plain.without_digest(),
                entry.plain.digest().to_short_string()
            ));
            rows[1].push(entry.status.as_str().to_owned());
        }
        printer.print_table(
            &["Package".into(), "Status".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_oci::{Digest, PackageRef};

    #[test]
    fn a_dry_run_row_carries_the_identity_triple_and_the_new_status_words() {
        let id = PackageRef::new_registry("cmake", "example.com").clone_with_tag("3.28");
        let pin = PinnedPackageRef::pin(&id, Digest::Sha256("a".repeat(64)));
        let value = serde_json::to_value(DryRunEntry::new(pin.clone(), PullStatus::WouldPull, None)).unwrap();
        let object = value.as_object().unwrap();
        assert!(!object.contains_key("package"));
        assert_eq!(object["identifier"], id.to_string());
        assert_eq!(object["pinned_identifier"], pin.to_string());
        assert_eq!(object["digest"], pin.digest().to_string());
        assert_eq!(object["status"], "would_pull");
        let cached = serde_json::to_value(DryRunEntry::new(pin, PullStatus::Unchanged, None)).unwrap();
        assert_eq!(cached["status"], "unchanged");
    }
}
