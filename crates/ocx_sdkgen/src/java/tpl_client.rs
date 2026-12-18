// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Template rows of this group as `(path, text)`: the client and the typed names of the environment variables.

pub(super) const TEMPLATES: &[(&str, &str)] = &[
    (
        "sh/ocx/sdk/EnvName.java",
        include_str!("../../templates/java/sh/ocx/sdk/EnvName.java"),
    ),
    (
        "sh/ocx/sdk/EnvPattern.java",
        include_str!("../../templates/java/sh/ocx/sdk/EnvPattern.java"),
    ),
    (
        "sh/ocx/sdk/EnvVar.java",
        include_str!("../../templates/java/sh/ocx/sdk/EnvVar.java"),
    ),
    (
        "sh/ocx/sdk/Ocx.java",
        include_str!("../../templates/java/sh/ocx/sdk/Ocx.java"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_template_rows_load() {
        let files = crate::java::assemble(TEMPLATES, "").expect("the rows are consistent");
        let paths: Vec<_> = files
            .iter()
            .map(|file| file.path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            paths,
            [
                "sh/ocx/sdk/EnvName.java",
                "sh/ocx/sdk/EnvPattern.java",
                "sh/ocx/sdk/EnvVar.java",
                "sh/ocx/sdk/Ocx.java"
            ]
        );
    }
}
