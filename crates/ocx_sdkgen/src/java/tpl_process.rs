// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Template rows of this group as `(path, text)`.

pub(super) const TEMPLATES: &[(&str, &str)] = &[
    (
        "sh/ocx/sdk/Capture.java",
        include_str!("../../templates/java/sh/ocx/sdk/Capture.java"),
    ),
    (
        "sh/ocx/sdk/ChildEnvironment.java",
        include_str!("../../templates/java/sh/ocx/sdk/ChildEnvironment.java"),
    ),
    (
        "sh/ocx/sdk/Launcher.java",
        include_str!("../../templates/java/sh/ocx/sdk/Launcher.java"),
    ),
    (
        "sh/ocx/sdk/ProcessLauncher.java",
        include_str!("../../templates/java/sh/ocx/sdk/ProcessLauncher.java"),
    ),
    (
        "sh/ocx/sdk/ProcessTree.java",
        include_str!("../../templates/java/sh/ocx/sdk/ProcessTree.java"),
    ),
    (
        "sh/ocx/sdk/Pump.java",
        include_str!("../../templates/java/sh/ocx/sdk/Pump.java"),
    ),
    (
        "sh/ocx/sdk/Spawn.java",
        include_str!("../../templates/java/sh/ocx/sdk/Spawn.java"),
    ),
];

#[cfg(test)]
mod tests {
    use super::TEMPLATES;

    #[test]
    fn the_process_template_rows_load() {
        let files = crate::java::assemble(TEMPLATES, "").expect("the process rows are consistent");
        let paths: Vec<_> = files
            .iter()
            .map(|file| file.path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            paths,
            [
                "sh/ocx/sdk/Capture.java",
                "sh/ocx/sdk/ChildEnvironment.java",
                "sh/ocx/sdk/Launcher.java",
                "sh/ocx/sdk/ProcessLauncher.java",
                "sh/ocx/sdk/ProcessTree.java",
                "sh/ocx/sdk/Pump.java",
                "sh/ocx/sdk/Spawn.java",
            ]
        );
    }
}
