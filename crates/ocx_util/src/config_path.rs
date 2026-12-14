// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The schema marker for a filesystem path in a config file.
//!
//! A `PathBuf` renders as a bare `{"type": "string"}`, so the published schema cannot tell a path key from any other
//! string key. [`ConfigPath`] is attached to a field with `#[schemars(with = "...")]`, which leaves the Rust field type
//! alone and makes every path key reference one definition that states the rule once.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

/// Schema-only stand-in for a path key of a config file: never constructed, named in a `schemars(with)` attribute.
pub struct ConfigPath;

impl JsonSchema for ConfigPath {
    fn schema_name() -> Cow<'static, str> {
        "ConfigPath".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "ocx::ConfigPath".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "description": "A filesystem path in a config file. A leading `~` expands to the home directory; \
                `~user` and a missing home are refused. A value that is still relative resolves against the \
                directory of the config file that declares it. An absolute path is left alone."
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_path_schema_is_one_named_string() {
        let schema = schemars::schema_for!(ConfigPath);
        assert_eq!(schema.get("type").and_then(|v| v.as_str()), Some("string"));
        assert!(
            schema
                .get("description")
                .and_then(|v| v.as_str())
                .is_some_and(|d| d.contains("leading `~`"))
        );
    }
}
