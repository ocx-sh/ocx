// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::fmt;
use std::path::PathBuf;

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;

/// Whether the resource was actually removed, purged, or was already gone.
#[derive(Serialize, schemars::JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum RemovedStatus {
    /// The symlink was removed.
    Removed,
    /// The package's object directory was deleted.
    Purged,
    /// Nothing was there to remove, so nothing changed.
    Unchanged,
}

impl fmt::Display for RemovedStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RemovedStatus::Removed => write!(f, "removed"),
            RemovedStatus::Purged => write!(f, "purged"),
            RemovedStatus::Unchanged => write!(f, "unchanged"),
        }
    }
}

/// A single uninstall or deselect result entry.
///
/// A row reports the pin when the command knows what it removed: `uninstall` reads the digest
/// the candidate pointed at, `deselect` does not read the link target and reports the request only.
///
/// The `path` field holds the symlink that was removed (for `removed`) or the
/// object directory that was purged (for `purged`), and is absent when the
/// resource was already gone.
#[derive(Serialize, schemars::JsonSchema)]
pub struct RemovedEntry {
    /// The package as requested, registry-qualified, with the pin when the command knows the removed digest.
    #[serde(flatten)]
    pub identity: ocx_oci::PackageIdentity,
    /// What happened to it.
    pub status: RemovedStatus,
    /// What was removed; absent when nothing was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}

impl RemovedEntry {
    /// A row that names only the request: nothing was removed, or the command does not know the digest.
    pub fn new(request: &ocx_oci::PackageRef, status: RemovedStatus, path: Option<PathBuf>) -> Self {
        Self {
            identity: ocx_oci::PackageIdentity::unpinned(request.clone()),
            status,
            path,
        }
    }

    /// A row for the package at the digest the removed candidate pointed at.
    pub fn pinned(pinned: &ocx_oci::PinnedPackageRef, status: RemovedStatus, path: Option<PathBuf>) -> Self {
        Self {
            identity: ocx_oci::PackageIdentity::from_pinned(pinned),
            status,
            path,
        }
    }
}

impl RemovedEntry {
    /// A row for a removed candidate: pinned when the removal read the digest it pointed at, the request alone otherwise.
    pub fn removal(
        request: &ocx_oci::PackageRef,
        pinned: Option<&ocx_oci::PinnedPackageRef>,
        status: RemovedStatus,
        path: Option<PathBuf>,
    ) -> Self {
        match pinned {
            Some(pinned) => Self::pinned(pinned, status, path),
            None => Self::new(request, status, path),
        }
    }
}

/// Results of an uninstall or deselect; `path` gets no plain column since it names something now gone.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Removed {
    /// One entry per package, in request order.
    pub items: Vec<RemovedEntry>,
}

impl Removed {
    pub fn new(items: Vec<RemovedEntry>) -> Self {
        Self { items }
    }
}

impl Printable for Removed {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Removed";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(entry.identity.identifier().to_string());
            rows[1].push(entry.status.to_string());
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

    #[test]
    fn a_removed_entry_serialises_identifier_and_unchanged() {
        let id = ocx_oci::PackageRef::new_registry("cmake", "example.com").clone_with_tag("3.28");
        let json = serde_json::to_value(RemovedEntry::new(&id, RemovedStatus::Unchanged, None)).unwrap();
        assert_eq!(json["identifier"], "example.com/cmake:3.28");
        assert!(json.get("package").is_none());
        assert_eq!(json["status"], "unchanged");
    }

    #[test]
    fn a_removal_without_a_readable_digest_writes_the_request_alone() {
        let id = ocx_oci::PackageRef::new_registry("cmake", "example.com").clone_with_tag("3.28");
        let json = serde_json::to_value(RemovedEntry::removal(
            &id,
            None,
            RemovedStatus::Removed,
            Some(PathBuf::from("/c")),
        ))
        .unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["identifier", "path", "status"], "{json}");
        assert_eq!(json["identifier"], "example.com/cmake:3.28");
        assert_eq!(json["status"], "removed");
    }

    #[test]
    fn a_row_for_a_removed_candidate_reports_the_pin_it_pointed_at() {
        let digest = ocx_oci::Digest::Sha256("a".repeat(64));
        let id = ocx_oci::PackageRef::new_registry("cmake", "example.com").clone_with_tag("3.28");
        let pinned = ocx_oci::PinnedPackageRef::pin(&id, digest.clone());
        let json = serde_json::to_value(RemovedEntry::pinned(
            &pinned,
            RemovedStatus::Removed,
            Some(PathBuf::from("/c")),
        ))
        .unwrap();
        assert_eq!(json["identifier"], "example.com/cmake:3.28");
        assert_eq!(json["pinned_identifier"], pinned.to_string());
        assert_eq!(json["digest"], digest.to_string());
        assert_eq!(json["status"], "removed");
    }
}
