// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `[packages]` configuration section.
//!
//! Read from `config.toml` tiers only: the loader strips it from a project tier, because a
//! repository must not lift the write protection of installed packages.

use serde::Deserialize;

/// How ocx installs packages.
// No `deny_unknown_fields`: a section written for a newer ocx must not brick an older binary.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
pub struct PackagesConfig {
    /// Whether an installed package loses its write permission. Absent → `true`.
    ///
    /// A higher tier's value replaces a lower tier's.
    pub read_only: Option<bool>,

    /// Package names that are installed as a private, writable copy: no tag, no digest, no pattern.
    ///
    /// A name without a registry takes the default registry. The lists of all tiers add up.
    pub writable: Option<Vec<String>>,
}

impl PackagesConfig {
    /// Merge `other` into `self`: a set `read_only` wins, `writable` is the union.
    pub fn merge(&mut self, other: PackagesConfig) {
        if other.read_only.is_some() {
            self.read_only = other.read_only;
        }
        if let Some(names) = other.writable {
            let merged = self.writable.get_or_insert_default();
            for name in names {
                if !merged.contains(&name) {
                    merged.push(name);
                }
            }
        }
    }
}
