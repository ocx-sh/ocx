// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_console::Cell;
use serde::Serialize;

use crate::api::Printable;

/// Report emitted by `ocx [--global] patch freeze`.
///
/// Plain format: two-column table (`Kind | Count`) summarising how many
/// companions and descriptors were frozen, followed by the snapshot path.
///
/// JSON format: `{ "companion_count": N, "descriptor_count": N, "path": "..." }`.
#[derive(Serialize, schemars::JsonSchema)]
pub struct PatchFreezeReport {
    /// Number of companion packages pinned by the snapshot.
    #[serde(rename = "companion_count")]
    pub companions: usize,
    /// Number of descriptor blobs pinned by the snapshot.
    #[serde(rename = "descriptor_count")]
    pub descriptors: usize,
    /// Absolute path of the written `patches.snapshot.json` file.
    pub path: PathBuf,
    /// The snapshot file's own `version` (2 or 3), reported as `snapshot_version`; omitted until the freeze reports it.
    #[serde(rename = "snapshot_version", skip_serializing_if = "Option::is_none")]
    pub format_version: Option<u32>,
    /// The patch world the snapshot pins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world: Option<super::patch_why::PatchWorld>,
}

impl PatchFreezeReport {
    pub fn new(companions: usize, descriptors: usize, path: PathBuf) -> Self {
        Self {
            companions,
            descriptors,
            path,
            format_version: None,
            world: None,
        }
    }
}

impl Printable for PatchFreezeReport {
    const SCHEMA_VERSION: u32 = 2;
    const ROOT: &'static str = "PatchFreezeReport";

    fn print_plain(&self, printer: &ocx_console::DataInterface) {
        let rows: [Vec<String>; 2] = [
            vec!["companions".to_owned(), "descriptors".to_owned()],
            vec![self.companions.to_string(), self.descriptors.to_string()],
        ];
        printer.print_table(
            &["Kind".into(), "Count".into()],
            &rows.map(|c| c.into_iter().map(Cell::from).collect::<Vec<_>>()),
        );
        // Tells the user where to point `OCX_PATCH_SNAPSHOT`.
        printer.print_hint(&format!("snapshot: {}", self.path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_keys_are_the_frozen_names() {
        let mut report = PatchFreezeReport::new(2, 3, PathBuf::from("/x/patches.snapshot.json"));
        report.format_version = Some(3);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["companion_count"], 2);
        assert_eq!(json["descriptor_count"], 3);
        assert_eq!(json["snapshot_version"], 3);
        for old in ["companions", "descriptors", "format_version"] {
            assert!(json.get(old).is_none(), "{old} must be gone: {json}");
        }
    }
}
