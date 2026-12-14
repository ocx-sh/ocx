// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_console::Cell;
use ocx_oci::PinnedIdentity;
use ocx_package::metadata::Metadata;
use serde::Serialize;

use crate::api::Printable;

/// A single install or select result entry for CLI output.
///
/// The `path` field holds the symlink that was created or updated (candidate
/// for install, current for select). It is absent when no host symlink was
/// written: a foreign-platform install populates the object store but writes
/// neither host pointer.
#[derive(Serialize, schemars::JsonSchema)]
pub struct InstallEntry {
    /// The package as requested (registry-qualified), and the artifact it resolved to.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// The installed package's metadata.
    pub metadata: Metadata,
    /// The symlink written; absent when no host symlink was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// The caller's spelling, for the plain Package column only.
    #[serde(skip)]
    #[schemars(skip)]
    pub requested: String,
    /// The resolved reference without its digest, for the plain Version column only.
    #[serde(skip)]
    #[schemars(skip)]
    pub resolved: ocx_oci::PackageRef,
}

/// Installed or selected packages.
///
/// The plain `Version` column drops the digest; the pinned form stays in JSON.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Installs {
    /// One row per requested package, in request order.
    pub items: Vec<InstallEntry>,
}

impl Installs {
    pub fn new(items: Vec<InstallEntry>) -> Self {
        Self { items }
    }
}

impl Printable for Installs {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Installs";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let theme = printer.theme();
        let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(entry.requested.clone());
            // Digest dropped: it adds 71 columns to every row of the most-run command; JSON keeps it.
            rows[1].push(crate::api::data::ink_identifier(&theme, &entry.resolved));
            rows[2].push(
                entry
                    .path
                    .as_ref()
                    .map_or_else(|| "-".to_string(), |path| path.display().to_string()),
            );
        }
        printer.print_table(
            &["Package".into(), "Version".into(), "Path".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocx_oci::{Digest, PackageRef, PinnedPackageRef};

    fn sample_metadata() -> Metadata {
        serde_json::from_str(r#"{"type":"bundle","version":1}"#).expect("metadata parses")
    }

    fn entry(name: &str) -> InstallEntry {
        let id = PackageRef::new_registry(name, "registry.example").clone_with_tag("1");
        let pinned = PinnedPackageRef::pin(&id, Digest::Sha256("a".repeat(64)));
        InstallEntry {
            identity: PinnedIdentity::new(id.clone(), pinned.digest()),
            metadata: sample_metadata(),
            path: Some(PathBuf::from(format!("/packages/{name}"))),
            requested: name.to_string(),
            resolved: id,
        }
    }

    #[test]
    fn items_keep_request_order_and_carry_the_identity_triple() {
        let installs = Installs::new(vec![entry("zeta"), entry("alpha"), entry("mike")]);
        let json = serde_json::to_value(&installs).expect("serializes");

        assert!(json.get("packages").is_none(), "{json}");
        let items = json["items"].as_array().expect("items is an array");
        let ids: Vec<&str> = items.iter().map(|i| i["identifier"].as_str().unwrap()).collect();
        assert_eq!(
            ids,
            [
                "registry.example/zeta:1",
                "registry.example/alpha:1",
                "registry.example/mike:1"
            ]
        );
        assert!(items[0]["pinned_identifier"].is_string());
        assert!(items[0]["digest"].is_string());
        assert_eq!(items[0]["path"], "/packages/zeta");
    }

    #[test]
    fn a_repeated_argument_gives_a_repeated_row() {
        let installs = Installs::new(vec![entry("zeta"), entry("zeta")]);
        let json = serde_json::to_value(&installs).expect("serializes");
        assert_eq!(json["items"].as_array().unwrap().len(), 2);
    }
}
