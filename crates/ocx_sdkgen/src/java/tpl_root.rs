// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Template rows of this group as `(path, text)`.

pub(super) const TEMPLATES: &[(&str, &str)] = &[
    (
        "sh/ocx/sdk/Argv.java",
        include_str!("../../templates/java/sh/ocx/sdk/Argv.java"),
    ),
    (
        "sh/ocx/sdk/CancelToken.java",
        include_str!("../../templates/java/sh/ocx/sdk/CancelToken.java"),
    ),
    (
        "sh/ocx/sdk/Generated.java",
        include_str!("../../templates/java/sh/ocx/sdk/Generated.java"),
    ),
    (
        "sh/ocx/sdk/Handshake.java",
        include_str!("../../templates/java/sh/ocx/sdk/Handshake.java"),
    ),
    (
        "sh/ocx/sdk/Limits.java",
        include_str!("../../templates/java/sh/ocx/sdk/Limits.java"),
    ),
    (
        "sh/ocx/sdk/OcxBinaryNotFoundException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxBinaryNotFoundException.java"),
    ),
    (
        "sh/ocx/sdk/OcxCancelledException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxCancelledException.java"),
    ),
    (
        "sh/ocx/sdk/OcxContractMismatchException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxContractMismatchException.java"),
    ),
    (
        "sh/ocx/sdk/OcxDecodeException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxDecodeException.java"),
    ),
    (
        "sh/ocx/sdk/OcxException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxException.java"),
    ),
    (
        "sh/ocx/sdk/OcxExitedException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxExitedException.java"),
    ),
    (
        "sh/ocx/sdk/OcxFailedException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxFailedException.java"),
    ),
    (
        "sh/ocx/sdk/OcxInvalidArgumentException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxInvalidArgumentException.java"),
    ),
    (
        "sh/ocx/sdk/OcxOutputTooLargeException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxOutputTooLargeException.java"),
    ),
    (
        "sh/ocx/sdk/OcxSpawnException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxSpawnException.java"),
    ),
    (
        "sh/ocx/sdk/OcxTimedOutException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxTimedOutException.java"),
    ),
    (
        "sh/ocx/sdk/OcxUnsupportedException.java",
        include_str!("../../templates/java/sh/ocx/sdk/OcxUnsupportedException.java"),
    ),
    (
        "sh/ocx/sdk/Outcome.java",
        include_str!("../../templates/java/sh/ocx/sdk/Outcome.java"),
    ),
    (
        "sh/ocx/sdk/Raw.java",
        include_str!("../../templates/java/sh/ocx/sdk/Raw.java"),
    ),
    (
        "sh/ocx/sdk/Root.java",
        include_str!("../../templates/java/sh/ocx/sdk/Root.java"),
    ),
    (
        "sh/ocx/sdk/Secret.java",
        include_str!("../../templates/java/sh/ocx/sdk/Secret.java"),
    ),
    (
        "sh/ocx/sdk/StderrHandler.java",
        include_str!("../../templates/java/sh/ocx/sdk/StderrHandler.java"),
    ),
    (
        "sh/ocx/sdk/Stdio.java",
        include_str!("../../templates/java/sh/ocx/sdk/Stdio.java"),
    ),
    (
        "sh/ocx/sdk/Streamed.java",
        include_str!("../../templates/java/sh/ocx/sdk/Streamed.java"),
    ),
    (
        "sh/ocx/sdk/package-info.java",
        include_str!("../../templates/java/sh/ocx/sdk/package-info.java"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_template_rows_load() {
        let files = crate::java::assemble(TEMPLATES, "").expect("the root rows are well formed");
        assert_eq!(files.len(), 25);
    }
}
