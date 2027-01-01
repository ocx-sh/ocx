// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Declaration hash: RFC 8785 JCS canonicalization + SHA-256.

use std::collections::{BTreeMap, BTreeSet};

use ocx_oci::{PackageRef, PlatformFilter};
use sha2::{Digest, Sha256};

use super::ProjectConfig;

/// Hash canonicalization version, written to every lock; bump it with any
/// change to the hash input.
pub const DECLARATION_HASH_VERSION: u8 = 1;

const SHA256_PREFIX: &str = "sha256:";

/// `sha256:<hex>` of the RFC 8785 JCS form of
/// `{"default": [[name, identifier], ...], "group.<name>": [...]}`, pairs sorted by name.
///
/// A tool with a `platforms` list is `[name, identifier, [values]]`, and
/// `required-platforms` adds a root key of that name; values are canonical
/// spellings, sorted and unique.
pub fn declaration_hash(config: &ProjectConfig) -> String {
    let mut map = serde_json::Map::new();

    map.insert(
        super::internal::DEFAULT_GROUP.to_string(),
        entries(&config.tools, &config.platforms),
    );

    // Besides these two, only `required-platforms` is hashed: an `[env]` edit must not
    // stale `ocx.lock`, and hashing more needs a DECLARATION_HASH_VERSION bump.
    for (group_name, group) in &config.groups {
        map.insert(format!("group.{group_name}"), entries(&group.tools, &group.platforms));
    }

    // Absent when unset, so a file without the key hashes as before. No group key can
    // collide with it: each is `default` or starts with `group.`.
    if !config.required_platforms.is_empty() {
        map.insert(
            "required-platforms".to_string(),
            canonical_set(&config.required_platforms),
        );
    }

    let value = serde_json::Value::Object(map);

    let canonical = serde_json_canonicalizer::to_string(&value)
        .expect("JCS cannot fail on string/array/object JSON — no floats or invalid UTF-8 possible");

    let digest = Sha256::digest(canonical.as_bytes());
    format!("{SHA256_PREFIX}{}", hex::encode(digest))
}

fn entries(
    tools: &BTreeMap<String, PackageRef>,
    platforms: &BTreeMap<String, Vec<PlatformFilter>>,
) -> serde_json::Value {
    // `BTreeMap` iteration keeps the pairs sorted by name.
    tools
        .iter()
        .map(|(name, identifier)| match platforms.get(name) {
            Some(list) => serde_json::json!([name, identifier.to_string(), canonical_set(list)]),
            None => serde_json::json!([name, identifier.to_string()]),
        })
        .collect()
}

fn canonical_set(values: &[impl ToString]) -> serde_json::Value {
    let set: BTreeSet<String> = values.iter().map(ToString::to_string).collect();
    set.into_iter().collect()
}

#[cfg(test)]
mod tests {
    //! FROZEN CORPUS — these hashes are the permanent contract for
    //! `DECLARATION_HASH_VERSION = 1`. Changing any value here is a
    //! breaking change to the lock format and requires bumping the
    //! version constant plus a migration path. Do not "fix" a failing
    //! hash by updating the expected value; fix the algorithm or
    //! document why the algorithm changed.

    use super::*;

    // --- Helpers ------------------------------------------------------------

    fn empty_config() -> ProjectConfig {
        ProjectConfig::from_parts(BTreeMap::new(), BTreeMap::new())
    }

    /// Build a tool map from `(binding, identifier)` pairs. Every value
    /// is run through strict [`PackageRef::parse`] — bare-tag forms are
    /// rejected, mirroring the production `ocx.toml` parser.
    fn tools(pairs: &[(&str, &str)]) -> BTreeMap<String, PackageRef> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), PackageRef::parse(v).expect("valid identifier")))
            .collect()
    }

    // --- Non-corpus tests ---------------------------------------------------

    #[test]
    fn hash_format_sha256_prefix() {
        let config = empty_config();
        let got = declaration_hash(&config);
        assert!(got.starts_with("sha256:"), "unexpected prefix: {got}");
        let hex_part = got.strip_prefix("sha256:").expect("prefix");
        assert_eq!(hex_part.len(), 64, "sha256 hex must be 64 chars: {got}");
        assert!(
            hex_part
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "sha256 hex must be lowercase [0-9a-f]: {got}"
        );
    }

    #[test]
    fn hash_deterministic_same_input() {
        let config = ProjectConfig::from_parts(
            tools(&[("cmake", "ocx.sh/cmake:3.28"), ("ninja", "ocx.sh/ninja:1.11")]),
            BTreeMap::new(),
        );
        let a = declaration_hash(&config);
        let b = declaration_hash(&config);
        assert_eq!(a, b);
    }

    #[test]
    fn hash_changes_on_tool_added() {
        let base = ProjectConfig::from_parts(tools(&[("cmake", "ocx.sh/cmake:3.28")]), BTreeMap::new());
        let added = ProjectConfig::from_parts(
            tools(&[("cmake", "ocx.sh/cmake:3.28"), ("ninja", "ocx.sh/ninja:1.11")]),
            BTreeMap::new(),
        );
        let h1 = declaration_hash(&base);
        let h2 = declaration_hash(&added);
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_changes_on_group_added() {
        let base = ProjectConfig::from_parts(tools(&[("cmake", "ocx.sh/cmake:3.28")]), BTreeMap::new());
        let mut groups = BTreeMap::new();
        groups.insert("ci".to_string(), tools(&[("shellcheck", "ocx.sh/shellcheck:0.10")]));
        let added = ProjectConfig::from_parts(tools(&[("cmake", "ocx.sh/cmake:3.28")]), groups);
        let h1 = declaration_hash(&base);
        let h2 = declaration_hash(&added);
        assert_ne!(h1, h2);
    }

    #[test]
    fn hash_stable_with_unicode_tags() {
        // JCS normalizes strings by UTF-8 byte order; unicode must hash
        // deterministically across two invocations.
        let config = ProjectConfig::from_parts(
            tools(&[("tool", "ocx.sh/tool:v1.0-\u{03b1}")]), // α
            BTreeMap::new(),
        );
        let h1 = declaration_hash(&config);
        let h2 = declaration_hash(&config);
        assert_eq!(h1, h2);
    }

    // --- Frozen corpus ------------------------------------------------------
    //
    // Each case documents the canonical JSON shape that goes into JCS in
    // a comment, and asserts the production function matches a frozen
    // literal hash pinned below.
    //
    // These four constants are the permanent contract for
    // `DECLARATION_HASH_VERSION = 1`. They were captured from a run of
    // `declaration_hash` and baked in by hand. Changing any value is a
    // BREAKING change to the lock format that MUST bump
    // [`DECLARATION_HASH_VERSION`].
    const HASH_CASE_1: &str = "sha256:3110f8345dc4c5212b94d6a8286773b2e86ab817db53cf02ce7eede77c2c36ab";
    const HASH_CASE_2: &str = "sha256:d825a96ebbd3fdad80884e36a68e9cf72571f341d8a8c5fcff3ddee9c685f3bd";
    const HASH_CASE_3: &str = "sha256:9a8e3121ecbce48b94e1b0c4d5c0f5c9aa4c7e703170c601afc85a50072c57a4";
    const HASH_CASE_4: &str = "sha256:11bc3307cb28c26f9308ee80b360fba44646e16c78240af1f386e515dc2b5688";

    #[test]
    fn hash_corpus_case_1_empty_config() {
        // Canonical JSON shape:
        //   {"default":[]}
        let config = empty_config();
        let got = declaration_hash(&config);
        assert_eq!(got, HASH_CASE_1, "frozen literal mismatch — algorithm drift?");
    }

    #[test]
    fn hash_corpus_case_2_single_tool() {
        // Canonical JSON shape:
        //   {"default":[["cmake","ocx.sh/cmake:3.28"]]}
        let config = ProjectConfig::from_parts(tools(&[("cmake", "ocx.sh/cmake:3.28")]), BTreeMap::new());
        let got = declaration_hash(&config);
        assert_eq!(got, HASH_CASE_2, "frozen literal mismatch — algorithm drift?");
    }

    #[test]
    fn hash_corpus_case_3_multi_tools_and_groups() {
        // Canonical JSON shape:
        //   {"default":[["cmake","ocx.sh/cmake:3.28"],["ninja","ocx.sh/ninja:1.11"]],
        //    "group.ci":[["shellcheck","ocx.sh/shellcheck:0.10"],["shfmt","ocx.sh/shfmt:3.7"]],
        //    "group.release":[["goreleaser","ocx.sh/goreleaser:2.0"],["sbom","ocx.sh/sbom:0.1"]]}
        let mut groups = BTreeMap::new();
        groups.insert(
            "ci".to_string(),
            tools(&[("shellcheck", "ocx.sh/shellcheck:0.10"), ("shfmt", "ocx.sh/shfmt:3.7")]),
        );
        groups.insert(
            "release".to_string(),
            tools(&[("goreleaser", "ocx.sh/goreleaser:2.0"), ("sbom", "ocx.sh/sbom:0.1")]),
        );
        let config = ProjectConfig::from_parts(
            tools(&[("cmake", "ocx.sh/cmake:3.28"), ("ninja", "ocx.sh/ninja:1.11")]),
            groups,
        );
        let got = declaration_hash(&config);
        assert_eq!(got, HASH_CASE_3, "frozen literal mismatch — algorithm drift?");
    }

    #[test]
    fn hash_corpus_case_4_digest_suffixed_version() {
        // Tag string is opaque to the hash — the `@sha256:...` suffix
        // passes through verbatim in the canonical JSON via PackageRef::Display.
        // Canonical JSON shape:
        //   {"default":[["cmake","ocx.sh/cmake:3.28@sha256:deadbeef..."]]}
        let config = ProjectConfig::from_parts(
            tools(&[(
                "cmake",
                "ocx.sh/cmake:3.28@sha256:deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
            )]),
            BTreeMap::new(),
        );
        let got = declaration_hash(&config);
        assert_eq!(got, HASH_CASE_4, "frozen literal mismatch — algorithm drift?");

        // Also: changing the digest suffix must change the hash (proving
        // the digest is part of the canonical input, not stripped).
        let config2 = ProjectConfig::from_parts(
            tools(&[(
                "cmake",
                "ocx.sh/cmake:3.28@sha256:cafef00dcafef00dcafef00dcafef00dcafef00dcafef00dcafef00dcafef00d",
            )]),
            BTreeMap::new(),
        );
        assert_ne!(got, declaration_hash(&config2));
    }

    #[test]
    fn declaration_hash_version_is_one() {
        // Locked as a permanent contract: bumping this constant is a
        // migration event, not a drive-by edit.
        assert_eq!(DECLARATION_HASH_VERSION, 1);
    }

    // --- Insertion-order + clone determinism ------------------------------

    #[test]
    fn hash_independent_of_tool_insertion_order() {
        // BTreeMap keys sort on insertion, but this test documents the
        // contract: the hash must not depend on the order callers hand
        // tools to the builder. Insert in reverse-alphabetical order and
        // assert the hash matches a forward-order build.
        let forward = tools(&[
            ("cmake", "ocx.sh/cmake:3.28"),
            ("ninja", "ocx.sh/ninja:1.11"),
            ("zlib", "ocx.sh/zlib:1.3"),
        ]);

        let mut reversed: BTreeMap<String, PackageRef> = BTreeMap::new();
        reversed.insert("zlib".to_string(), PackageRef::parse("ocx.sh/zlib:1.3").expect("valid"));
        reversed.insert(
            "ninja".to_string(),
            PackageRef::parse("ocx.sh/ninja:1.11").expect("valid"),
        );
        reversed.insert(
            "cmake".to_string(),
            PackageRef::parse("ocx.sh/cmake:3.28").expect("valid"),
        );

        let mut groups_forward: BTreeMap<String, BTreeMap<String, PackageRef>> = BTreeMap::new();
        groups_forward.insert("alpha".to_string(), tools(&[("a", "ocx.sh/a:1"), ("b", "ocx.sh/b:2")]));
        groups_forward.insert("beta".to_string(), tools(&[("c", "ocx.sh/c:3"), ("d", "ocx.sh/d:4")]));

        let mut groups_reversed: BTreeMap<String, BTreeMap<String, PackageRef>> = BTreeMap::new();
        groups_reversed.insert("beta".to_string(), tools(&[("d", "ocx.sh/d:4"), ("c", "ocx.sh/c:3")]));
        groups_reversed.insert("alpha".to_string(), tools(&[("b", "ocx.sh/b:2"), ("a", "ocx.sh/a:1")]));

        let config_forward = ProjectConfig::from_parts(forward, groups_forward);
        let config_reversed = ProjectConfig::from_parts(reversed, groups_reversed);

        let h_forward = declaration_hash(&config_forward);
        let h_reversed = declaration_hash(&config_reversed);
        assert_eq!(
            h_forward, h_reversed,
            "hash must not depend on tool/group insertion order"
        );
    }

    #[test]
    fn hash_deterministic_across_cloned_config() {
        // Clone, mutate harmlessly (add+remove a tool), re-hash. The
        // clone and the original must produce the same hash — proves
        // internal state (BTreeMap buckets, etc.) does not leak into
        // the canonical JSON input.
        let config = ProjectConfig::from_parts(
            tools(&[("cmake", "ocx.sh/cmake:3.28"), ("ninja", "ocx.sh/ninja:1.11")]),
            BTreeMap::new(),
        );

        let mut clone = config.clone();
        clone.tools.insert(
            "transient".to_string(),
            PackageRef::parse("ocx.sh/transient:0.0").expect("valid"),
        );
        clone.tools.remove("transient");

        let h_original = declaration_hash(&config);
        let h_clone = declaration_hash(&clone);
        assert_eq!(h_original, h_clone);
    }

    // --- Unicode + special-character tag tests ----------------------------

    #[test]
    fn hash_differs_for_nfc_vs_nfd_tag() {
        // JCS serializes strings byte-for-byte as UTF-8; NFC vs NFD are
        // distinct byte sequences, so the hash MUST differ. If a future
        // change normalizes tags before canonicalization, this test is
        // the change marker.

        // NFC: "é" as single code point U+00E9.
        let nfc = ProjectConfig::from_parts(tools(&[("tool", "ocx.sh/tool:v1.0-\u{00e9}")]), BTreeMap::new());
        // NFD: "e" + combining acute U+0301.
        let nfd = ProjectConfig::from_parts(tools(&[("tool", "ocx.sh/tool:v1.0-e\u{0301}")]), BTreeMap::new());

        let h_nfc = declaration_hash(&nfc);
        let h_nfd = declaration_hash(&nfd);
        assert_ne!(
            h_nfc, h_nfd,
            "NFC and NFD byte sequences must hash differently; \
             got identical hash — has tag normalization been introduced?"
        );
    }

    #[test]
    fn hash_accepts_special_char_tags() {
        // Special-character tags must hash deterministically without
        // panic or canonicalization error. The set below covers the
        // characters most likely to round-trip through JSON badly that
        // also survive strict `PackageRef::parse`:
        // - `+` is normalized to `_` by `PackageRef::parse` (OCI spec
        //   forbids `+` in tags), so the *pre-normalization* form
        //   `1.0+build.1` becomes `1.0_build.1` in `Display` and the
        //   hash is computed against the normalized form.
        // - `@sha256:<hex>` digest suffix passes through verbatim.
        //
        // Whitespace (`v2 rc1`) and `=` (`k=v`) tag forms used to be
        // covered here but were dropped: although today's permissive
        // tag-splitter accepts them, they violate the OCI tag charset
        // (`[a-zA-Z0-9_][a-zA-Z0-9._-]{0,127}`) and may be rejected by
        // a future `PackageRef::parse` tightening.
        let special = &[
            ("build_meta", "ocx.sh/build_meta:1.0+build.1"),
            (
                "atref",
                "ocx.sh/atref:v1.0@sha256:deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
            ),
        ];
        let config = ProjectConfig::from_parts(tools(special), BTreeMap::new());
        let a = declaration_hash(&config);
        let b = declaration_hash(&config);
        assert_eq!(a, b, "special-char tags must hash deterministically");
    }

    // --- Platform lists ---------------------------------------------------

    fn hash_of(toml: &str) -> String {
        declaration_hash(&ProjectConfig::from_toml_str(toml).expect("parse"))
    }

    #[test]
    fn platform_lists_hash_their_canonical_set() {
        let plain = "[tools]\na = \"ocx.sh/a:1\"\n[group.g.tools]\nb = \"ocx.sh/b:1\"\n";
        let listed = |values: &str| {
            hash_of(&format!(
                "[tools]\na = {{ package = \"ocx.sh/a:1\", platforms = [{values}] }}\n[group.g.tools]\nb = \"ocx.sh/b:1\"\n"
            ))
        };
        assert_ne!(listed("\"linux\""), hash_of(plain));
        assert_ne!(listed("\"linux\""), listed("\"darwin\""));
        assert_eq!(
            listed("\"linux\", \"darwin\""),
            listed("\"darwin\", \"linux\", \"darwin\"")
        );
        assert_ne!(
            hash_of("[group.g.tools]\nb = { package = \"ocx.sh/b:1\", platforms = [\"linux\"] }\n"),
            hash_of("[group.g.tools]\nb = \"ocx.sh/b:1\"\n")
        );
    }

    #[test]
    fn required_platforms_hash_their_canonical_set() {
        let required = |values: &str| hash_of(&format!("required-platforms = [{values}]\n"));
        assert_ne!(required("\"linux/amd64\""), hash_of(""));
        assert_eq!(
            required("\"linux/amd64+libc.musl,libc.glibc\", \"darwin/arm64\""),
            required("\"darwin/arm64\", \"linux/amd64+libc.glibc,libc.musl\", \"darwin/arm64\"")
        );
    }

    #[test]
    fn platform_keys_extend_the_canonical_form() {
        let got = hash_of(
            "required-platforms = [\"linux/amd64\"]\n[tools]\na = { package = \"ocx.sh/a:1\", platforms = [\"linux\"] }\n",
        );
        let canonical = r#"{"default":[["a","ocx.sh/a:1",["linux"]]],"required-platforms":["linux/amd64"]}"#;
        assert_eq!(got, format!("sha256:{}", hex::encode(Sha256::digest(canonical))));
    }
}
