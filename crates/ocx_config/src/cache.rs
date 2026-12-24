// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `[cache]` configuration section.
//!
//! Read from `config.toml` tiers only: the loader strips it from a project tier, because a
//! repository must not redirect where a machine writes blobs.

use std::path::PathBuf;

use serde::Deserialize;

/// Where ocx keeps the blobs it fetches.
// No `deny_unknown_fields`: a section written for a newer ocx must not brick an older binary.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
pub struct CacheConfig {
    /// Directory where blobs fetched from a registry are kept for later runs. Absent → no blob cache.
    ///
    /// A leading `~` expands to the home directory, and a relative path resolves against the directory of the
    /// `config.toml` that declares it.
    /// A `[managed]` payload expands `~` too but refuses a relative value, which has no declaring file.
    /// Overridden by the `OCX_CACHE_DIR` environment variable and the `--cache-dir` flag.
    #[schemars(with = "Option<ocx_util::config_path::ConfigPath>")]
    pub dir: Option<PathBuf>,
}

impl CacheConfig {
    /// Merge `other` into `self`; each key a higher tier sets replaces the lower tier's value.
    pub fn merge(&mut self, other: CacheConfig) {
        if other.dir.is_some() {
            self.dir = other.dir;
        }
    }
}
