// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! A concept the vendor manifest shares with the report vocabulary is one `$def`.
//!
//! The manifest embeds the inspect report, so every `$defs` name that both committed goldens carry must hold an
//! identical definition: one Rust type, one schema definition.

use std::path::Path;

use serde_json::{Map, Value};

fn defs(golden: &str) -> Map<String, Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(golden);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let document: Value = serde_json::from_str(&text).expect("golden is JSON");
    document["$defs"]
        .as_object()
        .cloned()
        .expect("golden has a `$defs` object")
}

#[test]
fn defs_shared_by_vendor_manifest_and_reports_are_identical() {
    let manifest = defs("vendor-manifest.json");
    let reports = defs("reports.json");
    let shared: Vec<&String> = manifest.keys().filter(|name| reports.contains_key(*name)).collect();
    // Floor on the reader: an empty intersection would pass the loop below without comparing anything.
    assert!(
        shared.len() >= 5,
        "expected the manifest to share its report vocabulary with reports.json, found {shared:?}"
    );
    let differing: Vec<&&String> = shared
        .iter()
        .filter(|name| manifest[**name] != reports[**name])
        .collect();
    assert!(
        differing.is_empty(),
        "`$defs` defined differently in the two goldens: {differing:?}"
    );
}
