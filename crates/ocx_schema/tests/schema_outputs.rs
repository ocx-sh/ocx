// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Specification tests for the schema generator's output contract.
//!
//! These tests pin the published `$id` URLs and the structural shape that
//! consumers (taplo, Schema Store, downstream LSPs) depend on. They run
//! against [`ocx_schema::schema_for`] directly, except the two binary
//! contracts at the end of this file, which run the `ocx_schema` binary.
//!
//! Phase 10 specification scope (per plan_project_toolchain.md lines 859–873):
//! * `project` schema must publish at `https://ocx.sh/schemas/project/v1.json`
//!   and expose object-typed `tools` and `group` properties (the wire key
//!   for the named-groups surface — see the assertion below for why it
//!   differs from the Rust field name).
//! * `project-lock` schema must publish at
//!   `https://ocx.sh/schemas/project-lock/v1.json`, carry a top-level
//!   `$comment` flagging the format as machine-generated and subject to
//!   evolution (architect path-1 finding), and constrain the `lock_version`
//!   to `[1]`.
//! * Unknown schema kinds return `None`.
//!
//! Tests that hold today (the structural pieces already wired by the stub
//! phase — `$id`, `lock_version` enum) ensure no regression at the implement
//! gate. Tests that fail today (the architect's `$comment` requirement)
//! drive the implement-phase deliverable.

#[expect(
    clippy::disallowed_types,
    reason = "integration test running the built schema generator binary as its subject"
)]
use std::process::{Command, Output};

use serde_json::Value;

/// The `ocx_schema` binary itself (`src/main.rs`), for the two contracts only
/// the binary owns: every kind it prints parses and carries its canonical
/// `$id`, and an unknown kind exits nonzero. Cargo sets this for every
/// integration test of a package with a `[[bin]]`; under Bazel the
/// `schema_outputs` target sets it through `rustc_env` to the
/// `:ocx_schema_bin` runfile.
const SCHEMA_BINARY: &str = env!("CARGO_BIN_EXE_ocx_schema");

#[expect(
    clippy::disallowed_types,
    reason = "integration test running the built schema generator binary as its subject"
)]
fn run_binary(kind: &str) -> Output {
    Command::new(SCHEMA_BINARY)
        .arg(kind)
        .output()
        .unwrap_or_else(|e| panic!("failed to spawn {SCHEMA_BINARY} {kind}: {e}"))
}

/// Parse a generated schema string into a JSON `Value`. Panics with a
/// descriptive message if the generator emits malformed JSON.
fn parse(kind: &str) -> Value {
    let raw = ocx_schema::schema_for(kind).unwrap_or_else(|| panic!("schema_for({kind:?}) returned None"));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("schema_for({kind:?}) produced invalid JSON: {e}\n----\n{raw}"))
}

#[test]
fn project_schema_publishes_at_canonical_id() {
    let schema = parse("project");
    let id = schema
        .get("$id")
        .and_then(Value::as_str)
        .expect("project schema must carry a top-level $id");
    assert_eq!(
        id, "https://ocx.sh/schemas/project/v1.json",
        "project schema $id must match the canonical published URL"
    );
}

#[test]
fn the_project_schemas_admit_the_ocx_version() {
    let project = parse("project");
    assert!(
        project.pointer("/properties/use-version").is_some(),
        "ocx.toml takes use-version"
    );
    let lock = parse("project-lock");
    let table = lock
        .pointer("/$defs/LockedSelf/properties")
        .expect("ocx.lock takes [self]");
    for field in ["declared", "version", "digest"] {
        assert!(table.get(field).is_some(), "[self] holds {field}: {table}");
    }
    assert!(lock.pointer("/properties/self").is_some());
    assert!(
        lock.pointer("/$defs/LockedSelf/additionalProperties")
            .is_some_and(serde_json::Value::is_object),
        "a later version may add fields to [self]"
    );
}

#[test]
fn project_schema_exposes_tools_and_group_objects() {
    // ported-from: test/tests/test_schema_generation.py::test_project_schema_describes_tools_and_groups
    let schema = parse("project");
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("project schema must have a top-level `properties` object");

    // ProjectConfig serializes the `tools` field directly (no rename).
    let tools = properties
        .get("tools")
        .expect("project schema must declare `properties.tools`");
    assert_eq!(
        tools.get("type").and_then(Value::as_str),
        Some("object"),
        "`properties.tools.type` must be `object`"
    );

    // The named-groups field. `ProjectConfig::groups` carries
    // `#[serde(rename = "group")]` (singular) — deliberate, per ADR
    // `adr_project_env_declaration.md` S9b#1: the Rust field is plural
    // (it holds a map of groups) but the TOML table syntax is singular
    // per-entry (`[group.<name>]`), so the wire key mirrors the table
    // header, not the field name. The wire key must NOT be renamed.
    let groups = properties.get("group").unwrap_or_else(|| {
        panic!(
            "project schema must declare `properties.group` (the wire key \
             for the named-groups surface, per `rename = \"group\"`). \
             Properties present: {:?}",
            properties.keys().collect::<Vec<_>>()
        )
    });
    assert_eq!(
        groups.get("type").and_then(Value::as_str),
        Some("object"),
        "named-groups property must be an `object`"
    );
}

/// Resolve a schema node that may be inlined or a `$ref` into `#/$defs/`.
fn resolve<'a>(schema: &'a Value, node: &'a Value) -> &'a Value {
    node.get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix("#/$defs/"))
        .and_then(|name| schema.get("$defs").and_then(|defs| defs.get(name)))
        .unwrap_or(node)
}

/// S9a: the `[env]` value grammar is a string-or-table union, and schemars
/// cannot infer one from the normalized Rust struct — the struct only
/// describes the table arm. A derived schema therefore silently drops the
/// bare-string form, which is the common case (`CI = "1"`).
///
/// This is not hypothetical: the shipped `config` schema's `$defs.MirrorConfig`
/// has exactly that defect today. `taplo.toml` binds the `project` schema for
/// live editor validation, so losing the string arm would flag every ordinary
/// `[env]` entry as invalid in the user's editor.
///
/// Structural assertion rather than real validation because no JSON-Schema
/// validator crate is vendored — the acceptance suite covers actual validation
/// via `taplo check` against a freshly generated schema.
#[test]
fn project_schema_env_value_is_a_string_or_table_union() {
    let schema = parse("project");
    let env = schema
        .get("properties")
        .and_then(|p| p.get("env"))
        .expect("project schema must declare `properties.env`");
    let env = resolve(&schema, env);

    let value_schema = env
        .get("additionalProperties")
        .expect("`env` must constrain its values via `additionalProperties`");
    let arms = value_schema.get("oneOf").and_then(Value::as_array).unwrap_or_else(|| {
        panic!(
            "`env` value schema must be a `oneOf` union — a derived schema \
                 drops the bare-string arm. Got: {value_schema}"
        )
    });
    assert_eq!(
        arms.len(),
        2,
        "expected exactly the string and table arms, got {arms:?}"
    );

    // Arm order is not load-bearing; find each by shape.
    let string_arm = arms
        .iter()
        .find(|arm| arm.get("type").and_then(Value::as_str) == Some("string"))
        .expect("union must carry a bare-string arm — the constant shorthand, and the common case");
    assert!(
        string_arm.get("description").is_some(),
        "the string arm needs a description; it is what an editor shows on hover"
    );

    let table_arm = arms
        .iter()
        .find(|arm| arm.get("type").and_then(Value::as_str) == Some("object"))
        .expect("union must carry a `{ type, value }` table arm");
    let properties = table_arm
        .get("properties")
        .and_then(Value::as_object)
        .expect("table arm must declare `properties`");
    let modifier = properties
        .get("type")
        .map(|node| resolve(&schema, node))
        .expect("table arm must declare a `type` discriminant");
    // A documented variant set renders as a `oneOf` of `const`s, an undocumented one as `enum`.
    let variants: Vec<&str> = match modifier.get("oneOf").and_then(Value::as_array) {
        Some(arms) => arms
            .iter()
            .filter_map(|arm| arm.get("const").and_then(Value::as_str))
            .collect(),
        None => modifier
            .get("enum")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default(),
    };
    assert!(
        variants.contains(&"path") && variants.contains(&"constant"),
        "`type` must be constrained to exactly the two modifiers; got {variants:?}"
    );
    assert!(properties.contains_key("value"), "table arm must declare `value`");
    assert_eq!(
        table_arm.get("additionalProperties"),
        Some(&Value::Bool(false)),
        "table arm must reject unknown keys so a typo is caught in the editor"
    );
}

/// A group body is exactly `tools` and `env` — nothing else. The flat form
/// (`[group.ci] foo = "..."`) was removed deliberately (S8), so the schema
/// must not leave a hole that re-admits it.
#[test]
fn project_schema_group_body_is_closed_to_tools_and_env() {
    let schema = parse("project");
    let groups = schema
        .get("properties")
        .and_then(|p| p.get("group"))
        .expect("project schema must declare `properties.group` (the named-groups wire key)");
    let group = groups
        .get("additionalProperties")
        .map(|node| resolve(&schema, node))
        .expect("named-groups must constrain its values via `additionalProperties`");

    let properties = group
        .get("properties")
        .and_then(Value::as_object)
        .expect("group body must declare `properties`");
    assert!(
        properties.contains_key("tools") && properties.contains_key("env"),
        "group body must declare both `tools` and `env`; got {:?}",
        properties.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        group.get("additionalProperties"),
        Some(&Value::Bool(false)),
        "group body must be closed — an open body would silently re-admit the removed flat form"
    );
}

#[test]
fn project_lock_schema_publishes_at_canonical_id() {
    let schema = parse("project-lock");
    let id = schema
        .get("$id")
        .and_then(Value::as_str)
        .expect("project-lock schema must carry a top-level $id");
    assert_eq!(
        id, "https://ocx.sh/schemas/project-lock/v4.json",
        "project-lock schema $id must advance to v4 in lock-step with LockVersion::V4"
    );
}

#[test]
fn project_lock_schema_carries_machine_generated_comment() {
    // ported-from: test/tests/test_schema_generation.py::test_project_lock_schema_carries_machine_generated_comment
    // Architect path-1 finding: project-lock schema MUST carry a top-level
    // `$comment` flagging the format as machine-generated and subject to
    // evolution. The user-guide locking subsection mirrors this with a
    // callout warning users not to hand-author `ocx.lock` (see the doc-side
    // test in test/tests/test_doc_project_toolchain.py).
    let schema = parse("project-lock");
    let comment = schema.get("$comment").and_then(Value::as_str).expect(
        "project-lock schema must carry a top-level `$comment` \
             warning consumers that the format is machine-generated. \
             Architect finding: see plan_project_toolchain.md Phase 10 binding constraints.",
    );
    let lower = comment.to_lowercase();
    assert!(
        lower.contains("machine"),
        "$comment must mention `machine` (`{comment}`)"
    );
    assert!(
        lower.contains("evolve") || lower.contains("evolution") || lower.contains("evolving"),
        "$comment must indicate the format may evolve (`{comment}`)"
    );
    assert!(comment.len() >= 60, "$comment too short to be useful: {comment:?}");
}

#[test]
fn project_lock_schema_admits_lock_versions_three_and_four() {
    // ported-from: test/tests/test_schema_generation.py::test_project_lock_schema_pins_lock_version_to_three
    // The writer emits 4 and the reader still accepts 3, so `enum: [3, 4]`
    // rejects a v1/v2 manuscript instead of validating it silently.
    let schema = parse("project-lock");

    // Walk: properties.metadata is a `$ref` to `#/$defs/LockMetadata`,
    // which holds the `lock_version` shape. The walker prefers a direct
    // inline `properties.metadata.properties.lock_version` (legal under
    // schemars' inlining strategy) but falls back to `$defs.LockMetadata`.
    let metadata = schema
        .get("properties")
        .and_then(|p| p.get("metadata"))
        .expect("project-lock schema must declare `properties.metadata`");

    let metadata_props = metadata
        .get("properties")
        .or_else(|| {
            metadata
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
                .and_then(|name| schema.get("$defs").and_then(|d| d.get(name)))
                .and_then(|m| m.get("properties"))
        })
        .expect(
            "project-lock metadata must expose `properties` \
             (either inline or via `$ref` into `$defs`)",
        );

    let lock_version = metadata_props
        .get("lock_version")
        .expect("metadata must declare `lock_version` property");

    // `lock_version` may be inlined or a `$ref` into `#/$defs/LockVersion`.
    let lv_obj = if let Some(r) = lock_version.get("$ref").and_then(Value::as_str) {
        let name = r
            .strip_prefix("#/$defs/")
            .expect("lock_version $ref must point into #/$defs/");
        schema
            .get("$defs")
            .and_then(|d| d.get(name))
            .unwrap_or_else(|| panic!("lock_version $ref target {name} missing from $defs"))
    } else {
        lock_version
    };

    let enum_values = lv_obj
        .get("enum")
        .and_then(Value::as_array)
        .expect("lock_version must declare an `enum` constraint");
    let values: Vec<i64> = enum_values
        .iter()
        .map(|value| value.as_i64().expect("lock_version enum value must be an integer"))
        .collect();
    assert_eq!(
        values,
        vec![3, 4],
        "lock_version enum must constrain to `[3, 4]` (rejects v1/v2 manuscripts)"
    );
}

/// The lock schema must describe the per-platform leaf map: a `tool` array
/// whose items carry a bare `repository` string and a `platforms` object
/// mapping platform key → leaf digest. There is NO `pinned` index-digest
/// field (ADR: the outer index digest is not stored).
#[test]
fn project_lock_schema_describes_platforms_map() {
    let schema = parse("project-lock");

    // Resolve the per-tool item schema. The `tool` array's `items` may be
    // inline or a `$ref` into `$defs.LockedTool`.
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("project-lock schema must have a top-level `properties` object");
    let tool = properties
        .get("tool")
        .expect("project-lock schema must declare a `tool` array property");
    let items = tool.get("items").expect("`tool` must declare `items`");

    let resolve = |node: &Value| -> Value {
        if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
            let name = reference
                .strip_prefix("#/$defs/")
                .expect("$ref must point into #/$defs/");
            schema
                .get("$defs")
                .and_then(|defs| defs.get(name))
                .unwrap_or_else(|| panic!("$ref target {name} missing from $defs"))
                .clone()
        } else {
            node.clone()
        }
    };

    let item = resolve(items);
    let item_props = item
        .get("properties")
        .and_then(Value::as_object)
        .expect("per-tool item must expose a `properties` object");

    assert!(
        item_props.contains_key("repository"),
        "per-tool item must declare `repository`; got {:?}",
        item_props.keys().collect::<Vec<_>>()
    );

    let platforms = item_props
        .get("platforms")
        .expect("per-tool item must declare a `platforms` property");
    assert_eq!(
        platforms.get("type").and_then(Value::as_str),
        Some("object"),
        "`platforms` must be an object (platform-key → leaf-digest map)"
    );

    assert!(
        !item_props.contains_key("pinned"),
        "a lock item must NOT carry a `pinned` index-digest field"
    );
}

/// The patch descriptor schema must publish at its canonical `$id`. This is
/// the schema for the JSON document authored for
/// `ocx patch push --legacy` and carried in the `__ocx.patch`
/// artifact layer.
#[test]
fn patch_schema_publishes_at_canonical_id() {
    let schema = parse("patch");
    let id = schema
        .get("$id")
        .and_then(Value::as_str)
        .expect("patch schema must carry a top-level $id");
    assert_eq!(
        id, "https://ocx.sh/schemas/patch/v1.json",
        "patch schema $id must match the canonical published URL"
    );
}

/// The patch descriptor schema must describe the two top-level fields a
/// descriptor author writes: a `version` constrained to `[1]` and a `rules`
/// array whose items expose the `match` and `packages` keys.
#[test]
fn patch_schema_exposes_version_and_rules() {
    let schema = parse("patch");
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("patch schema must have a top-level `properties` object");

    // Resolve a node that may be inline or a `$ref` into `#/$defs/`.
    let resolve = |node: &Value| -> Value {
        if let Some(reference) = node.get("$ref").and_then(Value::as_str) {
            let name = reference
                .strip_prefix("#/$defs/")
                .expect("$ref must point into #/$defs/");
            schema
                .get("$defs")
                .and_then(|defs| defs.get(name))
                .unwrap_or_else(|| panic!("$ref target {name} missing from $defs"))
                .clone()
        } else {
            node.clone()
        }
    };

    // `version` constrains to the single supported discriminant `[1]`.
    let version = resolve(
        properties
            .get("version")
            .expect("patch schema must declare a `version` property"),
    );
    let version_enum = version
        .get("enum")
        .and_then(Value::as_array)
        .expect("`version` must carry an `enum` constraint");
    assert_eq!(
        version_enum.len(),
        1,
        "`version` enum must contain exactly one value (`[1]`); got {version_enum:?}"
    );
    assert_eq!(
        version_enum[0].as_i64(),
        Some(1),
        "`version` enum must constrain to `[1]`"
    );

    // `rules` is an array; each item exposes the `match` glob and `packages`.
    let rules = properties
        .get("rules")
        .expect("patch schema must declare a `rules` property");
    assert_eq!(
        rules.get("type").and_then(Value::as_str),
        Some("array"),
        "`rules` must be an array"
    );
    let item = resolve(rules.get("items").expect("`rules` must declare `items`"));
    let item_props = item
        .get("properties")
        .and_then(Value::as_object)
        .expect("a patch rule must expose a `properties` object");
    assert!(
        item_props.contains_key("match"),
        "a patch rule must declare the renamed `match` glob key; got {:?}",
        item_props.keys().collect::<Vec<_>>()
    );
    assert!(
        item_props.contains_key("packages"),
        "a patch rule must declare a `packages` array; got {:?}",
        item_props.keys().collect::<Vec<_>>()
    );
}

/// A `[[trust.policy]]` scope is a string-or-table union, and the table arm
/// carries a constraint no derive can express: one of `include` / `exclude`
/// must be present, because a table naming neither would otherwise read as a
/// fleet-wide catch-all and `ocx` refuses it at parse time (exit 78).
///
/// Without this pin the schema and the deserializer can drift silently — an
/// editor bound to this schema would show no error for `scope = {}` while the
/// binary rejects the same file. Nothing else in the suite touches `[trust]`.
#[test]
fn config_schema_trust_scope_is_a_union_whose_table_arm_requires_a_list() {
    let schema = parse("config");
    let scope = schema
        .get("$defs")
        .and_then(|defs| defs.get("ScopeSpec"))
        .expect("config schema must define `$defs.ScopeSpec`");

    let arms = scope.get("oneOf").and_then(Value::as_array).unwrap_or_else(|| {
        panic!(
            "`ScopeSpec` must be a `oneOf` union — a derive emits `anyOf` and drops the required-key rule. Got: {scope}"
        )
    });
    assert_eq!(
        arms.len(),
        2,
        "expected exactly the string and table arms, got {arms:?}"
    );

    assert!(
        arms.iter()
            .any(|arm| arm.get("type").and_then(Value::as_str) == Some("string")),
        "union must keep the bare-string arm — the common `scope = \"ghcr.io/acme/*\"` case"
    );

    let table = arms
        .iter()
        .find(|arm| arm.get("type").and_then(Value::as_str) == Some("object"))
        .expect("union must carry the include/exclude table arm");
    let required = table
        .get("anyOf")
        .and_then(Value::as_array)
        .expect("the table arm must constrain which keys are required; got {table}");
    let required: Vec<&str> = required
        .iter()
        .filter_map(|clause| clause.get("required")?.as_array()?.first()?.as_str())
        .collect();
    assert_eq!(
        required,
        vec!["include", "exclude"],
        "the table arm must require one of `include` / `exclude`, or `scope = {{}}` validates in an editor and \
         then fails the parse"
    );
}

#[test]
fn unknown_schema_kind_returns_none() {
    assert!(
        ocx_schema::schema_for("nonsense").is_none(),
        "unknown schema kinds must return None for the binary to surface a usage error"
    );
    assert!(
        ocx_schema::schema_for("").is_none(),
        "empty schema kind must return None"
    );
}

/// The `config.toml` schema publishes `toolchain_dir` as a root-level
/// key, spelled in **snake_case**, as an optional path (the shared `ConfigPath` definition).
///
/// The generated file is gitignored (`website/.gitignore`), regenerated on
/// every build, so a stale committed copy cannot drift and no diff gate can
/// catch one. This test is the only durable check of that spelling: re-add a
/// `#[serde(rename = "toolchain-dir")]` on `Config::toolchain_dir` and the
/// published key silently reverts to the retired kebab-case spelling, which
/// every editor bound to the schema then flags on a file `ocx` itself accepts.
///
/// The `toolchain-dir` half is not decoration: asserting only that
/// `toolchain_dir` is absent-or-present would pass on a schema publishing both
/// spellings, and the kebab-case one is what a re-added rename emits.
#[test]
fn config_schema_publishes_the_toolchain_dir_root_key_in_snake_case() {
    let schema = parse("config");
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("config schema must have a top-level `properties` object");

    let toolchain_dir = properties.get("toolchain_dir").unwrap_or_else(|| {
        panic!(
            "config schema must publish the root-level `toolchain_dir` key (C-016); got {:?}",
            properties.keys().collect::<Vec<_>>()
        )
    });
    assert!(
        !properties.contains_key("toolchain-dir"),
        "the published key is snake_case only — a kebab-case twin means a `#[serde(rename)]` crept back in"
    );

    // The key is a path, so it references the shared definition, which is a string.
    assert_eq!(
        toolchain_dir.get("$ref").and_then(Value::as_str),
        Some("#/$defs/ConfigPath"),
        "`toolchain_dir` is an optional path scalar that references the shared path definition; got {toolchain_dir}"
    );
    assert_eq!(
        schema.pointer("/$defs/ConfigPath/type").and_then(Value::as_str),
        Some("string"),
        "the shared path definition is a string"
    );
}

/// Every config key whose value is a filesystem path references the one `$defs/ConfigPath`
/// definition, in both config documents, and the string keys that are not paths stay bare.
///
/// A `PathBuf` renders as a bare `{"type": "string"}`, so without the shared definition no schema reader can tell
/// a path key from any other string key, and each key would restate the rule in its own words. List keys carry the
/// reference on their `items`. The signer `key` of a trust policy is a key reference (`[scheme://]<rest>`), a path
/// only in its file form, so it stays bare, as do the inlined PEM forms.
#[test]
fn config_path_keys_reference_one_shared_definition() {
    const REF: &str = "#/$defs/ConfigPath";
    for kind in ["config", "config-v2"] {
        let schema = parse(kind);
        let defs = schema.get("$defs").and_then(Value::as_object).expect("$defs");
        let definition = defs
            .get("ConfigPath")
            .unwrap_or_else(|| panic!("{kind}: `$defs.ConfigPath` must exist"));
        assert_eq!(
            defs.keys().filter(|name| name.starts_with("ConfigPath")).count(),
            1,
            "{kind}: exactly one ConfigPath definition"
        );
        assert_eq!(definition.get("type").and_then(Value::as_str), Some("string"), "{kind}");
        let description = definition
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            description.contains("leading `~`") && description.contains("relative"),
            "{kind}: the description states the home rule and the relative rule, got {description:?}"
        );

        let property = |holder: &str, key: &str| -> &Value {
            let node = if holder.is_empty() {
                schema.get("properties")
            } else {
                defs.get(holder).and_then(|def| def.get("properties"))
            };
            node.and_then(|props| props.get(key))
                .unwrap_or_else(|| panic!("{kind}: `{holder}.{key}` must exist"))
        };
        let reference_of = |node: &Value| node.get("$ref").and_then(Value::as_str).map(str::to_owned);

        for (holder, key) in [
            ("", "toolchain_dir"),
            ("", "extra_ca_certs"),
            ("CacheConfig", "dir"),
            ("RecordsOptions", "dir"),
            ("SigstoreInstance", "trusted_root"),
        ] {
            assert_eq!(
                reference_of(property(holder, key)).as_deref(),
                Some(REF),
                "{kind}: `{holder}.{key}` must reference {REF}"
            );
        }
        for (holder, key) in [("BlobsConfig", "dirs"), ("ShellConfig", "profiles")] {
            let list = property(holder, key);
            assert_eq!(
                list.get("type").and_then(Value::as_str),
                Some("array"),
                "{kind}: {holder}.{key}"
            );
            assert_eq!(
                list.get("items").and_then(reference_of).as_deref(),
                Some(REF),
                "{kind}: the items of `{holder}.{key}` must reference {REF}"
            );
        }
        for (holder, key) in [
            ("KeyMatcher", "key"),
            ("KeyMatcher", "key_pem"),
            ("", "extra_ca_certs_pem"),
        ] {
            assert!(
                property(holder, key).get("$ref").is_none(),
                "{kind}: `{holder}.{key}` is not a path and stays a bare string"
            );
        }
    }
}

/// The cache limit keys sit directly in `[cache]`; they and `update.interval` refer to the one definition of their format.
#[test]
fn cache_limit_keys_reference_one_definition_per_format() {
    for kind in ["config", "config-v2"] {
        let schema = parse(kind);
        let properties_of = |holder: &str| {
            schema
                .pointer(&format!("/$defs/{holder}/properties"))
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("`$defs.{holder}.properties`"))
        };
        let properties = properties_of("CacheConfig");
        assert!(properties.contains_key("read_only"), "{kind}: read_only");
        assert!(!properties.contains_key("retention"), "{kind}: the keys are not nested");
        for (holder, key, definition) in [
            ("CacheConfig", "max_age", "Duration"),
            ("CacheConfig", "max_size", "Size"),
            ("CacheConfig", "prune_interval", "PruneInterval"),
            ("UpdateConfig", "interval", "Duration"),
        ] {
            let node = properties_of(holder)
                .get(key)
                .unwrap_or_else(|| panic!("{kind}: `{holder}.{key}` must exist"));
            let reference = format!("#/$defs/{definition}");
            let refers = |node: &Value| node.get("$ref").and_then(Value::as_str) == Some(&reference);
            assert!(
                refers(node)
                    || node
                        .get("anyOf")
                        .and_then(Value::as_array)
                        .is_some_and(|arms| arms.iter().any(refers)),
                "{kind}: `{holder}.{key}` must reference {reference}, got {node}"
            );
            assert!(
                schema.pointer(&format!("/$defs/{definition}")).is_some(),
                "{kind}: {definition}"
            );
        }
    }
}

/// Every schema kind the binary prints is valid JSON carrying its canonical
/// published `$id` — the URL `taplo`, Schema Store and `#:schema` bindings
/// resolve. Runs the binary rather than `schema_for` so the stdout path
/// `src/main.rs` owns is the one under test.
#[test]
fn every_schema_kind_the_binary_prints_carries_its_canonical_id() {
    // ported-from: test/tests/test_schema_generation.py::test_schema_variant_emits_canonical_id
    for (kind, expected_id) in [
        ("metadata", "https://ocx.sh/schemas/metadata/v1.json"),
        ("config", "https://ocx.sh/schemas/config/v1.json"),
        ("project", "https://ocx.sh/schemas/project/v1.json"),
        ("config-v2", "https://ocx.sh/schemas/config/v2.json"),
        ("patch", "https://ocx.sh/schemas/patch/v1.json"),
        ("patch-v2", "https://ocx.sh/schemas/patch/v2.json"),
        ("vendor-manifest", "https://ocx.sh/schemas/vendor-manifest/v1.json"),
        ("project-lock", "https://ocx.sh/schemas/project-lock/v4.json"),
        ("execution-record", "https://ocx.sh/schemas/execution-record/v1.json"),
        ("reports", "https://ocx.sh/schemas/reports/v1.json"),
        ("errors", "https://ocx.sh/schemas/errors/v2.json"),
        ("cli-schema", "https://ocx.sh/schemas/cli/v1.json"),
        ("index", "https://ocx.sh/schemas/index/v1.json"),
    ] {
        let output = run_binary(kind);
        assert!(
            output.status.success(),
            "ocx_schema {kind} failed ({})\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!output.stdout.is_empty(), "ocx_schema {kind} produced empty stdout");
        let schema: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|e| panic!("ocx_schema {kind} produced invalid JSON: {e}"));
        assert_eq!(
            schema.get("$id").and_then(Value::as_str),
            Some(expected_id),
            "ocx_schema {kind}: schema $id mismatch"
        );
    }
}

/// `cli` prints the grammar document itself, led by its in-band version, rather than a schema.
#[test]
fn the_cli_kind_prints_the_versioned_grammar_document() {
    let output = run_binary("cli");
    assert!(output.status.success(), "ocx_schema cli failed ({})", output.status);
    let document: Value = serde_json::from_slice(&output.stdout).expect("ocx_schema cli prints JSON");
    assert_eq!(document.get("schema_version").and_then(Value::as_u64), Some(1));
    assert_eq!(
        document.pointer("/root/path").and_then(Value::as_array).map(Vec::len),
        Some(0),
        "the root command has an empty path"
    );
    assert!(
        document.get("$id").is_none(),
        "the grammar document is data, not a schema"
    );
}

/// Every public boolean variable set truthy leaves `cli.json` byte-identical: no clap default
/// reads the environment. A fresh process per run, because clap's derive caches a computed
/// default for the life of the process.
#[test]
#[expect(
    clippy::disallowed_types,
    reason = "integration test running the built schema generator binary as its subject"
)]
fn public_switches_leave_cli_json_unchanged() {
    let switches: Vec<&str> = ocx_env::all()
        .filter(|var| var.visibility == ocx_env::Visibility::Public && var.value == ocx_env::EnvValue::Bool)
        .map(|var| var.name)
        .collect();
    assert!(switches.len() >= 5, "only {} public switches", switches.len());
    let run = |value: Option<&str>| {
        let mut command = Command::new(SCHEMA_BINARY);
        command.arg("cli");
        for name in &switches {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let output = command.output().expect("ocx_schema runs");
        assert!(output.status.success(), "ocx_schema cli failed ({})", output.status);
        output.stdout
    };
    assert!(run(None) == run(Some("1")), "a clap default read the environment");
}

/// An unknown kind is a usage error at the process boundary, so a caller
/// never silently accepts an unsupported variant.
#[test]
fn unknown_schema_kind_exits_nonzero_from_the_binary() {
    // ported-from: test/tests/test_schema_generation.py::test_unknown_schema_kind_exits_nonzero
    let output = run_binary("nonsense-kind");
    assert!(
        !output.status.success(),
        "unknown schema kind must produce a non-zero exit code; got {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Largest integer a JSON number carries exactly; the bound every count, size and 64-bit field states.
const JSON_SAFE_MAX: u64 = 9_007_199_254_740_991;

/// Push the pointer of every integer node that is a bounded number the schema must state, or a `format: uint*`.
fn collect_unbounded(node: &Value, pointer: &str, found: &mut Vec<String>) {
    match node {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, item)| collect_unbounded(item, &format!("{pointer}/{i}"), found)),
        Value::Object(map) => {
            if map
                .get("format")
                .and_then(Value::as_str)
                .is_some_and(|f| f.starts_with("uint"))
            {
                found.push(format!("{pointer} keeps a uint format"));
            }
            let integer = match map.get("type") {
                Some(Value::String(t)) => t == "integer",
                Some(Value::Array(types)) => types.iter().any(|t| t == "integer"),
                _ => false,
            };
            let exempt = ["const", "enum", "x-ocx-enum"].iter().any(|key| map.contains_key(*key));
            if integer && !exempt {
                let min = map.get("minimum").and_then(Value::as_i64);
                let max = map.get("maximum").and_then(Value::as_u64);
                if min.is_none() || max.is_none_or(|m| m > JSON_SAFE_MAX) {
                    found.push(format!("{pointer} states no usable minimum and maximum"));
                }
            }
            for (key, child) in map {
                if key != "x-ocx-enum" {
                    collect_unbounded(child, &format!("{pointer}/{key}"), found);
                }
            }
        }
        _ => {}
    }
}

/// Every published integer states a lower and an upper bound, so a reader in any language knows the range.
#[test]
fn published_bounds_every_integer_is_bounded() {
    let mut found = Vec::new();
    for kind in [
        "reports",
        "errors",
        "vendor-manifest",
        "index",
        "metadata",
        "patch-v2",
        "execution-record",
    ] {
        let mut per_kind = Vec::new();
        collect_unbounded(&parse(kind), "", &mut per_kind);
        // `BundleMetadataVersion` is the open enum bounded by its own type; the test of that type owns it.
        per_kind.retain(|line| !line.contains("/BundleMetadataVersion"));
        found.extend(per_kind.into_iter().map(|line| format!("{kind}: {line}")));
    }
    assert!(found.is_empty(), "unbounded integers:\n{}", found.join("\n"));
}

/// A former 32-bit field states 4294967295, a count 2^53-1, the exit code 0 and 255, and the errors version is a constant.
#[test]
fn published_bounds_hold_the_type_limit() {
    let reports = parse("reports");
    let errors = parse("errors");
    let at = |doc: &Value, pointer: &str| {
        doc.pointer(pointer)
            .unwrap_or_else(|| panic!("no node at {pointer}"))
            .clone()
    };

    let versions = at(&reports, "/$defs/ContractVersions/properties/errors");
    assert_eq!(versions["maximum"], 4_294_967_295_u64, "a u32 field: {versions}");
    let pull = at(&reports, "/$defs/AnnounceReport/properties/pull_request_number");
    assert_eq!(pull["maximum"], JSON_SAFE_MAX, "a u64 field: {pull}");

    let exit = at(&errors, "/$defs/ExitCode");
    assert_eq!(
        (exit["minimum"].clone(), exit["maximum"].clone()),
        (0.into(), 255.into())
    );
    assert_eq!(at(&errors, "/properties/schema_version/const"), 2);
}

/// Push the pointer and format of every string property named `url`, `*_url` or `*_at` that has no `$ref` and states a format.
fn collect_named_formats(node: &Value, pointer: &str, found: &mut Vec<String>) {
    match node {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, item)| collect_named_formats(item, &format!("{pointer}/{i}"), found)),
        Value::Object(map) => {
            if let Some(Value::Object(properties)) = map.get("properties") {
                for (name, property) in properties {
                    let named = name == "url" || name.ends_with("_url") || name.ends_with("_at");
                    let string = match property.get("type") {
                        Some(Value::String(t)) => t == "string",
                        Some(Value::Array(types)) => types.iter().any(|t| t == "string"),
                        _ => false,
                    };
                    if let (true, true, false, Some(format)) = (
                        named,
                        string,
                        property.get("$ref").is_some(),
                        property.get("format").and_then(Value::as_str),
                    ) {
                        found.push(format!("{pointer}/properties/{name}={format}"));
                    }
                }
            }
            for (key, child) in map {
                collect_named_formats(child, &format!("{pointer}/{key}"), found);
            }
        }
        _ => {}
    }
}

/// URL keys state `format: uri` and the index and lock timestamp keys `format: date-time`; no other property is matched by the name rule.
#[test]
fn published_formats_url_and_timestamp_keys_state_their_format() {
    let mut found = Vec::new();
    for kind in ["reports", "index", "project-lock"] {
        let mut per_kind = Vec::new();
        collect_named_formats(&parse(kind), "", &mut per_kind);
        found.extend(per_kind.into_iter().map(|line| format!("{kind}:{line}")));
    }
    found.sort();
    let mut expected = vec![
        "index:/$defs/CatalogDocument/properties/expires_at=date-time",
        "project-lock:/$defs/LockMetadata/properties/generated_at=date-time",
        "reports:/$defs/AnnounceReport/properties/pull_request_url=uri",
        "reports:/$defs/AnnounceReportRoot/properties/pull_request_url=uri",
        "reports:/$defs/CiInfo/properties/run_url=uri",
        "reports:/$defs/ClaimReport/properties/pull_request_url=uri",
        "reports:/$defs/ClaimReportRoot/properties/pull_request_url=uri",
        "reports:/$defs/PruneIndexReport/properties/url=uri",
    ];
    expected.sort();
    assert_eq!(found, expected);
}

fn has_description(node: &Value) -> bool {
    node.get("description")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.trim().is_empty())
}

/// Every `properties.type` or `properties.kind` that is a string constant or the `not.enum` of an unknown arm.
fn collect_undescribed_tags(node: &Value, pointer: &str, found: &mut Vec<String>) {
    match node {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_undescribed_tags(item, &format!("{pointer}/{index}"), found);
            }
        }
        Value::Object(map) => {
            for tag in ["type", "kind"] {
                let Some(property) = map.get("properties").and_then(|properties| properties.get(tag)) else {
                    continue;
                };
                let constant = property.get("const").is_some_and(Value::is_string);
                let unknown = property.pointer("/not/enum").is_some();
                if (constant || unknown) && !has_description(property) {
                    found.push(format!("{pointer}/properties/{tag}"));
                }
            }
            for (key, child) in map {
                collect_undescribed_tags(child, &format!("{pointer}/{key}"), found);
            }
        }
        _ => {}
    }
}

/// A tag property and an unknown arm tell a reader what the discriminator is; the index wire fields and the report root say what they hold.
#[test]
fn published_descriptions_name_every_union_tag_and_root() {
    let mut found = Vec::new();
    for kind in [
        "config",
        "config-v2",
        "project",
        "metadata",
        "index",
        "reports",
        "vendor-manifest",
    ] {
        let mut per_kind = Vec::new();
        collect_undescribed_tags(&parse(kind), "", &mut per_kind);
        found.extend(per_kind.into_iter().map(|line| format!("{kind}:{line}")));
    }
    assert!(
        found.is_empty(),
        "{} tag nodes lack a description: {found:#?}",
        found.len()
    );

    let index = parse("index");
    for pointer in [
        "/$defs/IndexFormatConfig/properties/format_version",
        "/$defs/CatalogDocument/properties/format_version",
        "/$defs/CatalogDocument/properties/packages",
        "/$defs/IndexRoot/properties/deprecated_message",
        "/$defs/IndexRoot/properties/superseded_by",
        "/$defs/YankMarker/properties/reason",
        "/$defs/YankMarker/properties/at",
    ] {
        let node = index
            .pointer(pointer)
            .unwrap_or_else(|| panic!("index has no {pointer}"));
        assert!(has_description(node), "index {pointer} has no description");
    }

    let reports = parse("reports");
    for key in ["title", "description"] {
        assert!(
            reports
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty()),
            "the reports root has no {key}"
        );
    }
}
