// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The launch record's `DependencyRow` and the report's `ClosureEdgeOut` are one wire shape.

use ocx_launch::launch::DependencyRow;
use ocx_package::{metadata::visibility::Visibility, report::ClosureEdgeOut};

const IDENTIFIER: &str =
    "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";

#[test]
fn dependency_row_serializes_like_closure_edge_for_every_visibility() {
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
        assert_eq!(
            serde_json::to_string(&row).expect("row serializes"),
            serde_json::to_string(&edge).expect("edge serializes"),
            "visibility {wire}"
        );
    }
}
