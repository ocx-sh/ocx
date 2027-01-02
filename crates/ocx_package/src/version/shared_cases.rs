// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Parsing, order and cascade of versions against the cases every implementation of the rules shares,
//! `crates/ocx_schema/contract/conformance/version/cases.json`. The file ships with `ocx-sdkgen`. Its results
//! are written by hand: a disagreement is a bug here, or a change of the rules for every reader.

use std::cmp::Ordering;
use std::path::Path;

use serde_json::{Value, json};

use super::Version;
use crate::cascade::document_tags;

/// The cases of one group; fewer than `floor` means the file read is not the corpus.
fn cases(group: &str, floor: usize) -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ocx_schema/contract/conformance/version/cases.json");
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let document: Value = serde_json::from_slice(&bytes).expect("cases.json is JSON");
    let cases = document[group].as_array().expect("a group is a list").clone();
    assert!(cases.len() >= floor, "only {} {group} cases read", cases.len());
    cases
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a string")
}

fn version(tag: &Value) -> Version {
    Version::parse(text(tag)).unwrap_or_else(|| panic!("{tag} is not a version"))
}

/// Runs `actual` over every case and reports all disagreements at once.
fn check(cases: &[Value], actual: impl Fn(&Value) -> Value) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|case| (case, actual(case)))
        .filter(|(case, actual)| case["result"] != *actual)
        .map(|(case, actual)| format!("{case}\n    got {actual}"))
        .collect();
    assert!(wrong.is_empty(), "{} disagree:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn every_tag_parses_to_its_parts() {
    check(&cases("parse", 95), |case| {
        Version::parse(text(&case["tag"])).map_or(Value::Null, |version| {
            json!({
                "variant": version.variant(),
                "major": version.major(),
                "minor": version.minor(),
                "patch": version.patch(),
                "prerelease": version.prerelease(),
                "build": version.build(),
            })
        })
    });
}

#[test]
fn every_pair_compares_as_stated_in_both_directions() {
    let word = |order: Ordering| match order {
        Ordering::Less => "less",
        Ordering::Equal => "equal",
        Ordering::Greater => "greater",
    };
    check(&cases("compare", 110), |case| {
        let (lhs, rhs) = (version(&case["lhs"]), version(&case["rhs"]));
        let order = lhs.cmp(&rhs);
        assert_eq!(rhs.cmp(&lhs), order.reverse(), "{case}");
        word(order).into()
    });
}

#[test]
fn every_push_moves_exactly_the_stated_tags() {
    check(&cases("cascade", 45), |case| {
        let existing = case["existing"].as_array().expect("a list of tags");
        let others = existing.iter().filter_map(|tag| Version::parse(text(tag)));
        let tags = document_tags(text(&case["tag"]), &version(&case["tag"]), others);
        json!(tags[1..])
    });
}
