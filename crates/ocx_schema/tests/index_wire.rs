// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `index` kind keeps the wire keys the v0.6.8 readers and writers agree on.

use std::collections::BTreeSet;

use ocx_schema::schema_for;

fn keys(defs: &serde_json::Value, name: &str) -> BTreeSet<String> {
    defs[name]["properties"]
        .as_object()
        .unwrap_or_else(|| panic!("`$defs/{name}` has no properties"))
        .keys()
        .cloned()
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn index_schema_keeps_the_v0_6_8_wire_keys() {
    let schema: serde_json::Value = serde_json::from_str(&schema_for("index").expect("`index` kind")).unwrap();
    let defs = &schema["$defs"];

    assert_eq!(
        keys(defs, "IndexFormatConfig"),
        set(&["format_version", "name_segments"])
    );
    assert_eq!(
        keys(defs, "IndexRoot"),
        set(&[
            "repository",
            "tags",
            "status",
            "deprecated_message",
            "superseded_by",
            "publishers"
        ])
    );
    assert_eq!(keys(defs, "RootTag"), set(&["content", "yanked", "ephemeral"]));
    assert_eq!(keys(defs, "YankMarker"), set(&["reason", "at"]));
    // `expires_at` is new since v0.6.8; the other two keys are the v0.6.8 set.
    assert_eq!(
        keys(defs, "CatalogDocument"),
        set(&["format_version", "packages", "expires_at"])
    );
}
