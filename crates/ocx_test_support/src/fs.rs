// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Filesystem fixture helpers.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Sets mode `0o755` on `path`.
pub fn make_executable(path: &Path) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("make a fixture executable");
}
