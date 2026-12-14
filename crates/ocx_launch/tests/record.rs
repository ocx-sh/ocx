// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Contract table for the `direct` launch record: byte-stable round trip and one refusal per rule.

use ocx_launch::launch::{LaunchRecord, MAX_RECORD_BYTES, RecordError};
use serde_json::{Value, json};

const CMAKE: &str =
    "ocx.sh/kitware/cmake:3.31.6@sha256:1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c5b6a7988";
const NODE: &str = "ocx.sh/nodejs/node:24.1.0@sha256:5a0c1e9d2b7f3a4c5a0c1e9d2b7f3a4c5a0c1e9d2b7f3a4c5a0c1e9d2b7f3a4c";
const ICU: &str = "ocx.sh/unicode/icu:76.1@sha256:9b8a7c6d5e4f30219b8a7c6d5e4f30219b8a7c6d5e4f30219b8a7c6d5e4f3021";

/// The source discussion's first example, placeholders filled, in the encoder's field order.
fn cmake_example() -> String {
    format!(
        concat!(
            r#"{{"type":"direct","schema_version":1,"#,
            r#""platform":{{"architecture":"amd64","os":"linux","os.features":["libc.glibc"]}},"#,
            r#""self":"l/cmake","command":"cmake","args":[],"#,
            r#""unset_keys":["OCX_ANNOUNCE_GIT_TOKEN","OCX_BINARY_PIN","OCX_IDENTITY_TOKEN","OCX_KEY_PASSWORD","OCX_SIGNING_KEY","OCX_TELEMETRY_HEADERS","__OCX_ENV_STATE"],"#,
            r#""packages":[{{"pinned_identifier":"{id}","content_dir":"p/1f2e3d4c5b6a7988/c","dependencies":[]}}],"#,
            r#""env":[{{"key":"PATH","kind":"path","package":"{id}","value":"${{installPath}}/bin"}},"#,
            r#"{{"key":"CMAKE_ROOT","kind":"constant","package":"{id}","value":"${{installPath}}/share/cmake-3.31"}}],"#,
            r#""entrypoints":[]}}"#,
            "\n"
        ),
        id = CMAKE
    )
}

/// The source discussion's entry-point example, placeholders filled, in the encoder's field order.
fn npm_example() -> String {
    format!(
        concat!(
            r#"{{"type":"direct","schema_version":1,"#,
            r#""platform":{{"architecture":"amd64","os":"linux","os.features":["libc.glibc"]}},"#,
            r#""self":"l/npm","command":"npm","args":[],"unset_keys":["OCX_BINARY_PIN"],"#,
            r#""packages":[{{"pinned_identifier":"{id}","content_dir":"p/5a0c1e9d2b7f3a4c/c","entrypoints_dir":"p/5a0c1e9d2b7f3a4c/e","dependencies":[]}}],"#,
            r#""env":[{{"key":"PATH","kind":"path","package":"{id}","value":"${{installPath}}/bin"}}],"#,
            r#""entrypoints":[{{"name":"npm","package":"{id}"}}]}}"#,
            "\n"
        ),
        id = NODE
    )
}

fn assert_round_trips(example: &str) {
    let record = LaunchRecord::decode(example.as_bytes(), false).expect("example decodes");
    assert_eq!(String::from_utf8(record.encode()).expect("utf-8"), example);
}

#[test]
fn cmake_example_decodes_and_reencodes_byte_identically() {
    assert_round_trips(&cmake_example());
}

#[test]
fn entry_point_example_decodes_and_reencodes_byte_identically() {
    assert_round_trips(&npm_example());
}

#[test]
fn list_row_keeps_its_separator_in_the_wire_order() {
    let example = cmake_example().replace(
        r#"{"key":"CMAKE_ROOT","kind":"constant","#,
        r#"{"key":"CMAKE_MODULE_PATH","kind":"list","separator":":","#,
    );
    assert_round_trips(&example);
}

#[test]
fn default_row_decodes_validates_and_round_trips() {
    let example = cmake_example().replace(
        r#"{"key":"CMAKE_ROOT","kind":"constant","#,
        r#"{"key":"CMAKE_ROOT","kind":"default","#,
    );
    assert!(example.contains(r#""kind":"default""#));
    assert_round_trips(&example);
}

#[test]
fn examples_also_decode_for_a_windows_platform() {
    assert!(LaunchRecord::decode(cmake_example().as_bytes(), true).is_ok());
    assert!(LaunchRecord::decode(npm_example().as_bytes(), true).is_ok());
}

// ── refusals ────────────────────────────────────────────────────────────

/// A valid two-package record: `node` depends on `icu` as `icu`; rows grouped in `packages` order.
fn baseline() -> Value {
    json!({
        "type": "direct",
        "schema_version": 1,
        "platform": { "architecture": "amd64", "os": "linux" },
        "self": "l/npm",
        "command": "npm",
        "args": ["--version"],
        "unset_keys": ["OCX_BINARY_PIN"],
        "packages": [
            {
                "pinned_identifier": NODE,
                "content_dir": "p/5a0c1e9d2b7f3a4c/c",
                "entrypoints_dir": "p/5a0c1e9d2b7f3a4c/e",
                "dependencies": [{ "pinned_identifier": ICU, "visibility": "public", "name": "icu" }]
            },
            { "pinned_identifier": ICU, "content_dir": "p/9b8a7c6d5e4f3021/c", "dependencies": [] }
        ],
        "env": [
            { "key": "PATH", "kind": "path", "package": NODE, "value": "${installPath}/bin" },
            { "key": "ICU_LIB", "kind": "constant", "package": NODE, "value": "${deps.icu.installPath}/lib" },
            { "key": "ICU_DATA", "kind": "constant", "package": ICU, "value": "${self.installPath}/data" }
        ],
        "entrypoints": [{ "name": "npm", "package": NODE }]
    })
}

fn decode(value: &Value) -> Result<LaunchRecord, RecordError> {
    LaunchRecord::decode(&serde_json::to_vec(value).expect("serialises"), false)
}

/// The mutated baseline must be refused; the unmutated one must decode, so the refusal is the mutation's.
fn assert_refused(mutate: impl FnOnce(&mut Value)) {
    decode(&baseline()).expect("baseline decodes");
    let mut value = baseline();
    mutate(&mut value);
    assert!(decode(&value).is_err(), "mutated record decoded: {value}");
}

#[test]
fn baseline_decodes_and_reencodes_through_the_same_struct() {
    let record = decode(&baseline()).expect("baseline decodes");
    assert_eq!(LaunchRecord::decode(&record.encode(), false), Ok(record));
}

#[test]
fn default_row_on_a_reserved_key_is_refused_like_a_constant_row() {
    for kind in ["constant", "default"] {
        let mut value = baseline();
        value["env"]
            .as_array_mut()
            .expect("env is an array")
            .push(json!({ "key": "OCX_BINARY_PIN", "kind": kind, "package": ICU, "value": "x" }));
        assert!(
            matches!(decode(&value), Err(RecordError::ReservedKey(_))),
            "{kind}: {:?}",
            decode(&value)
        );
    }
}

#[test]
fn platform_without_architecture_is_refused() {
    assert_refused(|value| {
        value["platform"]
            .as_object_mut()
            .expect("object")
            .remove("architecture");
    });
}

#[test]
fn platform_without_os_is_refused() {
    assert_refused(|value| {
        value["platform"].as_object_mut().expect("object").remove("os");
    });
}

#[test]
fn platform_architecture_that_is_not_a_string_is_refused() {
    assert_refused(|value| value["platform"]["architecture"] = json!(64));
}

#[test]
fn platform_os_that_is_not_a_string_is_refused() {
    assert_refused(|value| value["platform"]["os"] = json!(["linux"]));
}

#[test]
fn absolute_self_is_refused() {
    assert_refused(|value| value["self"] = json!("/vendor/l/npm"));
}

#[test]
fn self_with_a_parent_segment_is_refused() {
    assert_refused(|value| value["self"] = json!("../l/npm"));
}

#[test]
fn absolute_content_dir_is_refused() {
    assert_refused(|value| value["packages"][0]["content_dir"] = json!("/vendor/p/5a0c1e9d2b7f3a4c/c"));
}

#[test]
fn content_dir_with_a_parent_segment_is_refused() {
    assert_refused(|value| value["packages"][1]["content_dir"] = json!("p/../c"));
}

#[test]
fn absolute_entrypoints_dir_is_refused() {
    assert_refused(|value| value["packages"][0]["entrypoints_dir"] = json!("/vendor/p/5a0c1e9d2b7f3a4c/e"));
}

#[test]
fn entrypoints_dir_with_a_parent_segment_is_refused() {
    assert_refused(|value| value["packages"][0]["entrypoints_dir"] = json!("p/../e"));
}

#[test]
fn empty_command_is_refused() {
    assert_refused(|value| value["command"] = json!(""));
}

#[test]
fn nul_in_command_is_refused() {
    assert_refused(|value| value["command"] = json!("n\u{0}pm"));
}

#[test]
fn nul_in_an_argument_is_refused() {
    assert_refused(|value| value["args"] = json!(["--ver\u{0}sion"]));
}

#[test]
fn nul_in_unset_is_refused() {
    assert_refused(|value| value["unset_keys"] = json!(["OCX_BINARY\u{0}_PIN"]));
}

#[test]
fn nul_in_a_package_identifier_is_refused() {
    assert_refused(|value| value["packages"][1]["pinned_identifier"] = json!(format!("{ICU}\u{0}")));
}

#[test]
fn nul_in_a_content_dir_is_refused() {
    assert_refused(|value| value["packages"][0]["content_dir"] = json!("p/5a0c\u{0}/c"));
}

#[test]
fn nul_in_a_dependency_name_is_refused() {
    assert_refused(|value| value["packages"][0]["dependencies"][0]["name"] = json!("ic\u{0}u"));
}

#[test]
fn nul_in_an_env_value_is_refused() {
    assert_refused(|value| value["env"][0]["value"] = json!("${installPath}/b\u{0}in"));
}

#[test]
fn nul_in_a_platform_string_is_refused() {
    assert_refused(|value| value["platform"]["os"] = json!("lin\u{0}ux"));
}

#[test]
fn env_package_outside_packages_is_refused() {
    assert_refused(|value| value["env"][0]["package"] = json!(CMAKE));
}

#[test]
fn entry_point_package_outside_packages_is_refused() {
    assert_refused(|value| value["entrypoints"][0]["package"] = json!(CMAKE));
}

#[test]
fn env_row_without_package_is_refused() {
    assert_refused(|value| {
        value["env"][0].as_object_mut().expect("object").remove("package");
    });
}

#[test]
fn env_row_without_value_is_refused() {
    assert_refused(|value| {
        value["env"][0].as_object_mut().expect("object").remove("value");
    });
}

#[test]
fn entry_point_row_without_package_is_refused() {
    assert_refused(|value| {
        value["entrypoints"][0]
            .as_object_mut()
            .expect("object")
            .remove("package");
    });
}

#[test]
fn env_rows_not_in_packages_order_are_refused() {
    assert_refused(|value| {
        value["env"].as_array_mut().expect("array").reverse();
    });
}

#[test]
fn env_rows_of_one_package_split_by_another_are_refused() {
    assert_refused(|value| {
        let rows = value["env"].as_array_mut().expect("array");
        rows.swap(1, 2);
    });
}

#[test]
fn env_value_that_does_not_scan_is_refused() {
    assert_refused(|value| value["env"][0]["value"] = json!("${bogus}/bin"));
}

#[test]
fn env_value_with_an_unterminated_key_is_refused() {
    assert_refused(|value| value["env"][0]["value"] = json!("${installPath/bin"));
}

#[test]
fn argument_that_does_not_scan_is_refused() {
    assert_refused(|value| value["args"] = json!(["${bogus}"]));
}

#[test]
fn dependency_key_naming_an_unknown_dependency_is_refused() {
    assert_refused(|value| value["env"][1]["value"] = json!("${deps.nope.installPath}/lib"));
}

#[test]
fn dependency_key_of_a_package_without_that_dependency_is_refused() {
    // `icu` declares no dependencies, so its own row cannot name `${deps.icu...}`.
    assert_refused(|value| value["env"][2]["value"] = json!("${deps.icu.installPath}/data"));
}

#[test]
fn dependency_key_whose_identifier_is_not_in_packages_is_refused() {
    assert_refused(|value| {
        value["packages"][0]["dependencies"][0]["pinned_identifier"] = json!(CMAKE);
    });
}

#[test]
fn self_env_key_is_refused_because_the_writer_expands_it() {
    assert_refused(|value| value["env"][0]["value"] = json!("${self.env.HOME}/bin"));
}

#[test]
fn key_in_command_with_empty_packages_is_refused() {
    let mut value = baseline();
    value["packages"] = json!([]);
    value["env"] = json!([]);
    value["entrypoints"] = json!([]);
    value["command"] = json!("npm");
    assert!(decode(&value).is_ok(), "no key and no packages is a valid record");
    value["command"] = json!("${installPath}/bin/npm");
    assert!(decode(&value).is_err());
}

#[test]
fn key_in_args_with_empty_packages_is_refused() {
    let mut value = baseline();
    value["packages"] = json!([]);
    value["env"] = json!([]);
    value["entrypoints"] = json!([]);
    value["args"] = json!(["${installPath}"]);
    assert!(decode(&value).is_err());
}

#[test]
fn record_over_the_size_ceiling_is_refused_as_too_large() {
    let mut value = baseline();
    let padding = usize::try_from(MAX_RECORD_BYTES).expect("fits usize") + 1;
    value["args"] = json!(["x".repeat(padding)]);
    assert_eq!(decode(&value), Err(RecordError::TooLarge));
}

#[test]
fn unknown_top_level_field_is_refused_as_malformed() {
    let mut value = baseline();
    value["vendor_id"] = json!("abc");
    assert!(matches!(decode(&value), Err(RecordError::Malformed(_))));
}

#[test]
fn unknown_package_row_field_is_refused_as_malformed() {
    let mut value = baseline();
    value["packages"][0]["extra"] = json!(1);
    assert!(matches!(decode(&value), Err(RecordError::Malformed(_))));
}

#[test]
fn unknown_env_row_field_is_refused_as_malformed() {
    let mut value = baseline();
    value["env"][0]["extra"] = json!(1);
    assert!(matches!(decode(&value), Err(RecordError::Malformed(_))));
}

#[test]
fn unknown_dependency_row_field_is_refused_as_malformed() {
    let mut value = baseline();
    value["packages"][0]["dependencies"][0]["extra"] = json!(1);
    assert!(matches!(decode(&value), Err(RecordError::Malformed(_))));
}

#[test]
fn unknown_entry_point_row_field_is_refused_as_malformed() {
    let mut value = baseline();
    value["entrypoints"][0]["extra"] = json!(1);
    assert!(matches!(decode(&value), Err(RecordError::Malformed(_))));
}
