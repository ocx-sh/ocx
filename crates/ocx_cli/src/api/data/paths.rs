// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_console::Cell;
use ocx_oci::PinnedIdentity;
use serde::Serialize;

use crate::api::Printable;
use crate::api::data::path_kind::PathKind;

/// A resolved package and its package root, the parent of `content/` and `launchers/`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PathEntry {
    /// The package as requested, and the artifact it resolved to.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// The package root.
    pub path: PathBuf,
    /// The caller's spelling, for the plain `Package` column only.
    #[serde(skip)]
    #[schemars(skip)]
    pub package: String,
}

/// Resolved package roots for `ocx package pull`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Paths {
    /// One row per requested package, in request order.
    pub items: Vec<PathEntry>,
}

impl Paths {
    pub fn new(items: Vec<PathEntry>) -> Self {
        Self { items }
    }
}

impl Printable for Paths {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "Paths";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let mut rows: [Vec<String>; 2] = [Vec::new(), Vec::new()];
        for entry in &self.items {
            rows[0].push(entry.package.clone());
            rows[1].push(entry.path.display().to_string());
        }
        printer.print_table(
            &["Package".into(), "Path".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
    }
}

// `PathKind` is shared with `ocx pull`'s report; never re-spell it here.
/// One located package: the directory `ocx package which` reports for it, and
/// which kind of directory that is.
///
/// A tool composed lazily has no package directory until its first invocation
/// materializes one, so the answer to "where is this on disk" is its generated
/// shim tree. `kind` tells the two apart.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LocatedPath {
    /// The package as requested, and the artifact its directory holds.
    #[serde(flatten)]
    pub identity: PinnedIdentity,
    /// The located directory.
    pub path: PathBuf,
    /// Whether `path` is a package root or a shim tree.
    pub kind: PathKind,
    /// The caller's spelling, for the plain `Package` column only.
    #[serde(skip)]
    #[schemars(skip)]
    pub package: String,
}

/// Located packages for `ocx package which`.
// Not a widened `Paths`: every `pull` row is a materialized root, so `kind` there would be constant.
#[derive(Serialize, schemars::JsonSchema)]
pub struct LocatedPaths {
    /// One row per requested package, in request order.
    pub items: Vec<LocatedPath>,
}

impl LocatedPaths {
    pub fn new(items: Vec<LocatedPath>) -> Self {
        Self { items }
    }
}

impl Printable for LocatedPaths {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "LocatedPaths";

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

    fn id(name: &str) -> ocx_oci::PackageRef {
        ocx_oci::PackageRef::parse_with_default_registry(name, "ocx.sh").expect("identifier")
    }

    fn located(package: &str, path: &str, kind: PathKind) -> LocatedPath {
        LocatedPath {
            identity: PinnedIdentity::new(id(package), ocx_oci::Digest::Sha256("a".repeat(64))),
            path: PathBuf::from(path),
            kind,
            package: package.to_owned(),
        }
    }

    /// An `items` array under the named property, each row carrying its identifier.
    #[test]
    fn the_report_is_an_items_array_of_rows() {
        let report = LocatedPaths::new(vec![located("cmake:3.28", "/store/packages/cmake", PathKind::Package)]);

        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(
            json.as_object()
                .map(|root| root.keys().map(String::as_str).collect::<Vec<_>>()),
            Some(vec!["items"]),
            "the rows sit under one named property: {json}"
        );
        assert_eq!(json["items"][0]["identifier"], "ocx.sh/cmake:3.28");
        assert_eq!(json["items"][0]["path"], "/store/packages/cmake");
        assert_eq!(json["items"][0]["kind"], "package");
        assert!(json.get("paths").is_none(), "no identifier-keyed map: {json}");
        assert_eq!(
            json["items"][0]["pinned_identifier"],
            format!("ocx.sh/cmake:3.28@sha256:{}", "a".repeat(64)),
            "{json}"
        );
    }

    /// A deferred tool's row names the shim tree **and says so**. Reporting a
    /// package directory that does not exist yet would be a lie in a
    /// machine-read field; reporting the shim without the discriminator would
    /// be a silent change of meaning.
    #[test]
    fn a_deferred_row_names_the_shim_directory_and_says_so() {
        let report = LocatedPaths::new(vec![
            located("cmake:3.28", "/store/packages/cmake", PathKind::Package),
            located("ripgrep:14", "/store/shims/ripgrep", PathKind::Shim),
        ]);

        let json = serde_json::to_value(&report).expect("serializes");
        let items = &json["items"];
        assert_eq!(items[1]["kind"], "shim", "a deferred row must announce itself: {json}");
        assert_eq!(items[1]["path"], "/store/shims/ripgrep");
        assert_eq!(items[0]["kind"], "package");
        assert_eq!(items.as_array().map(Vec::len), Some(2), "one row per request: {json}");
    }

    /// `ocx package pull` reports [`Paths`]: rows without a `kind`, with the pin it resolved.
    #[test]
    fn the_shared_paths_report_rows_carry_no_kind() {
        let report = Paths::new(vec![PathEntry {
            identity: PinnedIdentity::new(id("cmake:3.28"), ocx_oci::Digest::Sha256("a".repeat(64))),
            path: PathBuf::from("/store/packages/cmake"),
            package: "cmake:3.28".to_owned(),
        }]);

        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["items"][0]["path"], "/store/packages/cmake", "{json}");
        assert!(json["items"][0].get("kind").is_none(), "{json}");
    }

    /// Request order survives; a repeated argument is a repeated row.
    #[test]
    fn rows_keep_request_order() {
        let report = LocatedPaths::new(vec![
            located("zeta:1", "/z", PathKind::Package),
            located("alpha:1", "/a", PathKind::Package),
            located("zeta:1", "/z", PathKind::Package),
        ]);
        let json = serde_json::to_value(&report).expect("serializes");
        assert_eq!(json["items"][0]["identifier"], "ocx.sh/zeta:1");
        assert_eq!(json["items"][1]["identifier"], "ocx.sh/alpha:1");
        assert_eq!(json["items"][2]["identifier"], "ocx.sh/zeta:1");
    }
}
