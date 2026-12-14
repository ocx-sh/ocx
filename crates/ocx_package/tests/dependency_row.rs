// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The launch record's `DependencyRow` carries the same values as the report's `ClosureEdgeOut`.

use ocx_launch::launch::DependencyRow;
use ocx_package::{metadata::visibility::Visibility, report::ClosureEdgeOut};

const IDENTIFIER: &str =
    "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";

#[test]
fn dependency_row_carries_the_closure_edge_values_for_every_visibility() {
    let cases = [
        ("sealed", Visibility::SEALED),
        ("private", Visibility::PRIVATE),
        ("public", Visibility::PUBLIC),
        ("interface", Visibility::INTERFACE),
    ];
    for (wire, visibility) in cases {
        let edge = ClosureEdgeOut {
            identifier: serde_json::from_value(IDENTIFIER.into()).expect("pinned identifier parses"),
            visibility,
            name: "cmake".to_owned(),
        };
        let row = DependencyRow {
            identifier: IDENTIFIER.to_owned(),
            visibility: wire.to_owned(),
            name: "cmake".to_owned(),
        };
        let row = serde_json::to_value(&row).expect("row serializes");
        let edge = serde_json::to_value(&edge).expect("edge serializes");
        assert_eq!(row["pinned_identifier"], edge["pinned_identifier"], "visibility {wire}");
        assert_eq!(row["visibility"], edge["visibility"], "visibility {wire}");
        assert_eq!(row["name"], edge["name"], "visibility {wire}");
    }
}
