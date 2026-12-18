// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Template rows of this group as `(path, text)`: the `json` package and the support files of `types`.

pub(super) const TEMPLATES: &[(&str, &str)] = &[
    (
        "sh/ocx/sdk/json/Json.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/Json.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonArray.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonArray.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonBoolean.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonBoolean.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonException.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonException.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonNull.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonNull.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonNumber.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonNumber.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonObject.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonObject.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonReader.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonReader.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonString.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonString.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonValue.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonValue.java"),
    ),
    (
        "sh/ocx/sdk/json/JsonWriter.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/JsonWriter.java"),
    ),
    (
        "sh/ocx/sdk/json/package-info.java",
        include_str!("../../templates/java/sh/ocx/sdk/json/package-info.java"),
    ),
    (
        "sh/ocx/sdk/types/Generated.java",
        include_str!("../../templates/java/sh/ocx/sdk/types/Generated.java"),
    ),
    (
        "sh/ocx/sdk/types/Model.java",
        include_str!("../../templates/java/sh/ocx/sdk/types/Model.java"),
    ),
    (
        "sh/ocx/sdk/types/Unknowns.java",
        include_str!("../../templates/java/sh/ocx/sdk/types/Unknowns.java"),
    ),
    (
        "sh/ocx/sdk/types/Wire.java",
        include_str!("../../templates/java/sh/ocx/sdk/types/Wire.java"),
    ),
    (
        "sh/ocx/sdk/types/package-info.java",
        include_str!("../../templates/java/sh/ocx/sdk/types/package-info.java"),
    ),
];

#[cfg(test)]
mod tests {
    use super::TEMPLATES;

    #[test]
    fn the_json_template_rows_load() {
        let files = crate::java::assemble(TEMPLATES, "").expect("the json rows are consistent");
        assert_eq!(files.len(), 17);
    }
}
