// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use crate::compression;

#[derive(Default)]
pub struct ExtractOptions {
    pub algorithm: Option<compression::CompressionAlgorithm>,
    pub strip_components: usize,
    /// Where to write the symlink sidecar; `None` creates the links.
    pub symlinks_to: Option<PathBuf>,
}
