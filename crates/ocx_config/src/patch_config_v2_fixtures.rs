// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Structure of the shared `patch_config_v2` fixture documents: every file parses as TOML except the two
//! that exist to be unparseable, so a typo in a fixture cannot pass for the refusal it was named after.

use std::path::{Path, PathBuf};

const UNPARSEABLE: [&str; 2] = ["not_toml.toml", "not_utf8.toml"];

fn fixture_root() -> PathBuf {
    ocx_test_support::data::data_dir().join("patch_config_v2")
}

fn toml_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.expect("dir entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort();
    files
}

fn all_documents() -> Vec<PathBuf> {
    let root = fixture_root();
    let mut files = Vec::new();
    for dir in ["config", "config/refused", "rules", "rules/refused"] {
        files.extend(toml_files(&root.join(dir)));
    }
    files
}

#[test]
fn fixture_files_parse_as_toml_except_the_unparseable_pair() {
    let documents = all_documents();
    assert!(
        documents.len() >= 30,
        "fixture reader found only {} documents",
        documents.len()
    );
    for path in documents {
        let name = path.file_name().and_then(|n| n.to_str()).expect("utf-8 file name");
        let bytes = std::fs::read(&path).expect("read fixture");
        let text = String::from_utf8(bytes);
        if UNPARSEABLE.contains(&name) {
            let unparseable = text.map(|t| toml::from_str::<toml::Table>(&t).is_err()).unwrap_or(true);
            assert!(unparseable, "{} must not parse as UTF-8 TOML", path.display());
        } else {
            let text = text.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            toml::from_str::<toml::Table>(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        }
    }
}

#[test]
fn every_document_kind_has_one_valid_document_and_refusals() {
    let root = fixture_root();
    for kind in ["config", "rules"] {
        assert!(root.join(kind).join("valid.toml").is_file(), "{kind}/valid.toml");
        assert!(
            toml_files(&root.join(kind).join("refused")).len() >= 7,
            "{kind}/refused holds too few refusals"
        );
    }
}
