// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_console::Cell;
use ocx_oci::PinnedIdentity;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::env::LazyAdvisoryReport;
use crate::api::data::path_kind::PathKind;

/// One pre-warmed tool: what `ocx pull` put on disk for it, and which kind of
/// directory that is.
///
/// A tool pre-warmed eagerly yields its package root; a tool whose `lazy-mode`
/// resolved to `always` yields its generated shim directory instead: its
/// package directory does not exist yet.
// Never name the package directory for a lazy tool: a machine-read field would point at nothing.
#[derive(Serialize, schemars::JsonSchema)]
pub struct WarmedPath {
    /// The locked tool, and the artifact the lock pinned.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// The directory that now exists for the tool.
    pub path: PathBuf,
    /// Whether `path` is a package root or a shim tree.
    pub kind: PathKind,
    /// The pulled identifier, for the plain `Package` column only.
    #[serde(skip)]
    #[schemars(skip)]
    pub package: String,
}

/// Pre-warmed tools, one per locked tool in scope.
#[derive(Serialize, schemars::JsonSchema)]
pub struct WarmedPaths {
    /// One row per pre-warmed tool, in lock order.
    pub items: Vec<WarmedPath>,
    /// Advisories for the deferred packages this run pre-warmed, in the shape `ocx env` emits; also written to stderr.
    pub advisories: Vec<LazyAdvisoryReport>,
}

impl WarmedPaths {
    pub fn new(items: Vec<WarmedPath>) -> Self {
        Self {
            items,
            advisories: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_advisories(mut self, advisories: Vec<LazyAdvisoryReport>) -> Self {
        self.advisories = advisories;
        self
    }
}

impl Printable for WarmedPaths {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "WarmedPaths";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(entry.package.clone());
            rows[1].push(entry.kind.to_string());
            rows[2].push(entry.path.display().to_string());
        }
        printer.print_table(
            &["Package".into(), "Kind".into(), "Path".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DIGEST_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn warmed(name: &str, digest: &str, path: &str, kind: PathKind) -> WarmedPath {
        let id = ocx_oci::PackageRef::new_registry(name, "example.com");
        let pin = ocx_oci::PinnedPackageRef::pin(&id, ocx_oci::Digest::Sha256(digest.to_owned()));
        WarmedPath {
            identity: PinnedIdentity::new(id, pin.digest()),
            path: PathBuf::from(path),
            kind,
            package: ocx_oci::PackageRef::from(pin).to_string(),
        }
    }

    /// Rows carry the identity triple and name the directory that exists AND which kind it is. A consumer must
    /// be able to tell a shim tree from a package root without probing disk.
    #[test]
    fn a_deferred_row_names_the_shim_directory_and_says_so() {
        let report = WarmedPaths::new(vec![
            warmed("eager", DIGEST_A, "/store/packages/eager", PathKind::Package),
            warmed("lazy", DIGEST_B, "/store/shims/lazy", PathKind::Shim),
        ]);

        let json = serde_json::to_value(&report).expect("serializes");
        let items = &json["items"];
        assert_eq!(items[0]["kind"], "package");
        assert_eq!(items[0]["path"], "/store/packages/eager");
        assert_eq!(items[1]["kind"], "shim", "{json}");
        assert_eq!(items[1]["path"], "/store/shims/lazy");
        assert_eq!(items[1]["identifier"], "example.com/lazy");
        assert!(items[1]["pinned_identifier"].is_string(), "{json}");
        assert_eq!(items[1]["digest"], format!("sha256:{DIGEST_B}"));
        assert!(json.get("paths").is_none(), "{json}");
        assert_eq!(
            json["advisories"],
            serde_json::json!([]),
            "the advisories key is always present, empty when nothing was deferred: {json}"
        );
    }

    /// `ocx --format json pull --lazy-mode always` serializes the
    /// advisories it raises, in the same projection and under the same key as
    /// `ocx env`.
    #[test]
    fn a_deferred_pull_serializes_its_advisories_under_the_shared_key() {
        let report = WarmedPaths::new(vec![warmed("lazy", DIGEST_B, "/store/shims/lazy", PathKind::Shim)])
            .with_advisories(vec![LazyAdvisoryReport {
                kind: crate::api::data::env::LazyAdvisoryKind::UndeclaredBinaries,
                package: "example.com/lazy@sha256:b".to_owned(),
                key: None,
                message: "declares no binaries".to_owned(),
            }]);

        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(
            json["advisories"][0]["kind"], "undeclared_binaries",
            "an advisory raised by a deferred pull must reach the wire: {json}"
        );
        assert_eq!(json["advisories"][0]["package"], "example.com/lazy@sha256:b");
        assert_eq!(json["items"][0]["kind"], "shim", "{json}");
    }
}
