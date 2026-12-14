// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

use super::{binary::Binaries, dependency::Dependencies, entrypoint::Entrypoints, env, integrations::Integrations};

/// Known bundle metadata format versions; `serde_repr` rejects unknown ones.
#[derive(Debug, Clone, Copy, Serialize_repr, Deserialize_repr, PartialEq, Default)]
#[repr(u8)]
pub enum Version {
    #[default]
    V1 = 1,
}

// Qualified: `crate::version::Version` shares the `$defs` map, and the bare name collides.
impl schemars::JsonSchema for Version {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("BundleMetadataVersion")
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Bundle metadata format version.",
            "minimum": 0,
            "maximum": 255,
            "oneOf": [{"type": "integer", "const": 1, "description": "The first bundle metadata format."}]
        })
    }
}

/// Bundle package metadata.
///
/// Declares the format version, optional extraction options, environment variables,
/// dependencies, and entry points that OCX should expose when running commands with
/// this package.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct Bundle {
    /// The version of the bundle metadata format.
    /// Reserved for future schema evolution.
    pub version: Version,

    /// Number of leading path components to strip when extracting the bundle.
    /// This is a convenient feature for archives not created by OCX, which often contain a single top-level directory.
    /// By default, OCX will not strip any components, and will extract the archive as-is.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub strip_components: Option<u8>,

    /// Environment variables the package declares, in declaration order.
    #[serde(skip_serializing_if = "env::Env::is_empty", default)]
    pub env: env::Env,

    /// Ordered list of package dependencies, pinned by digest.
    /// Array order defines environment import order.
    #[serde(skip_serializing_if = "Dependencies::is_empty", default)]
    pub dependencies: Dependencies,

    /// Named entry points that `ocx install` generates launchers for.
    ///
    /// Each entry produces a launcher `NAME` (`NAME.exe` on Windows) and its
    /// `NAME.launch` record under the package's `launchers/<generation>/`
    /// directory at install time.
    /// Absent or empty means no launchers are generated.
    #[serde(skip_serializing_if = "Entrypoints::is_empty", default)]
    pub entrypoints: Entrypoints,

    /// Publisher-declared, unverified claim of interface-surface executable
    /// names exposed on `PATH` by this package. Absent means undeclared
    /// (predates this field); `[]` means the publisher asserts zero interface
    /// binaries. Deliberately distinct wire states.
    // See `adr_declared_binaries_metadata.md` §1. NOT the `Entrypoints`/`Env`/
    // `Dependencies` pattern (`X::is_empty` skip) — `None` and empty carry
    // different meaning here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binaries: Option<Binaries>,

    /// Vendor-namespaced configuration blocks for tools OCX does not model.
    /// Keys are namespaces (reverse-DNS by convention, not enforced); values
    /// are opaque JSON OCX never interprets, merges, or validates the contents
    /// of. Absent and empty are the same state.
    // The `Entrypoints`/`Env`/`Dependencies` skip pattern, deliberately NOT
    // `binaries`' `Option` tri-state, because nothing here distinguishes
    // "declares none" from "did not say".
    #[serde(default, skip_serializing_if = "Integrations::is_empty")]
    pub integrations: Integrations,
}

impl Bundle {
    pub fn binaries(&self) -> Option<&Binaries> {
        self.binaries.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::visibility::Visibility;

    #[test]
    fn a_bundle_metadata_version_states_its_bounds() {
        let schema = schemars::SchemaGenerator::default().into_root_schema_for::<Version>();
        let value = serde_json::to_value(&schema).unwrap();
        assert_eq!(value["minimum"], 0);
        assert_eq!(value["maximum"], 255);
        assert_eq!(value["oneOf"][0]["const"], 1);
    }

    /// Default `Var.visibility` when absent in serialized form is `private` —
    /// matches ADR `archive/adr_visibility_two_axis_and_exec_modes.md` Tension 1
    /// (decision A, post-research-flip default).
    #[test]
    fn bundle_with_absent_visibility_defaults_to_private() {
        let json = r#"{
            "version": 1,
            "env": [
                { "key": "PATH", "type": "path", "value": "${installPath}/bin", "required": true }
            ]
        }"#;
        let bundle: Bundle = serde_json::from_str(json).expect("metadata parses");
        assert_eq!(bundle.version, Version::V1);
        let vars: Vec<_> = bundle.env.into_iter().collect();
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].key, "PATH");
        assert_eq!(
            vars[0].visibility,
            Visibility::PRIVATE,
            "absent Var.visibility must default to private",
        );
    }

    // ── C-001: `Bundle.integrations` — absent ≡ empty ──────────────────────
    //
    // `#[serde(skip_serializing_if = "Integrations::is_empty")]` calls
    // `Integrations::is_empty()` internally during serialization — the
    // tests below pin that absent and explicit `{}` both deserialize to
    // empty, and that an empty map is omitted again on serialize.

    #[test]
    fn bundle_without_a_integrations_field_parses_to_an_empty_map() {
        let json = r#"{"version": 1}"#;
        let bundle: Bundle = serde_json::from_str(json).expect("metadata parses");
        assert!(bundle.integrations.is_empty(), "absent field must deserialize to empty");
    }

    #[test]
    fn bundle_with_an_explicit_empty_integrations_object_is_also_empty() {
        let json = r#"{"version": 1, "integrations": {}}"#;
        let bundle: Bundle = serde_json::from_str(json).expect("metadata parses");
        assert!(
            bundle.integrations.is_empty(),
            "explicit {{}} must be treated as empty, same as absent"
        );
    }

    #[test]
    fn a_bundle_with_empty_integrations_omits_the_field_on_serialize() {
        let json = r#"{"version": 1}"#;
        let bundle: Bundle = serde_json::from_str(json).expect("metadata parses");
        let reserialized = serde_json::to_string(&bundle).expect("serializes");
        assert!(
            !reserialized.contains("\"integrations\""),
            "empty integrations must be omitted, not emitted as {{}}: {reserialized}"
        );
    }

    #[test]
    fn a_bundle_with_declared_integrations_includes_the_field_on_serialize() {
        let json = r#"{"version": 1, "integrations": {"com.example": "value"}}"#;
        let bundle: Bundle = serde_json::from_str(json).expect("metadata parses");
        let reserialized = serde_json::to_string(&bundle).expect("serializes");
        assert!(
            reserialized.contains("\"integrations\""),
            "a non-empty integrations map must be present on serialize: {reserialized}"
        );
    }
}
