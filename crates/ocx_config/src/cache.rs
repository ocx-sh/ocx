// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The `[cache]` configuration section.
//!
//! Read from `config.toml` tiers only: the loader strips it from a project tier, because a
//! repository must not redirect where a machine writes blobs.

use std::path::PathBuf;

use ocx_util::value_format::{DurationValue, PruneInterval, SizeValue};
use serde::Deserialize;

use crate::retention::RetentionConfig;

/// Where ocx keeps the blobs it fetches.
#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(from = "CacheKeys")]
pub struct CacheConfig {
    /// The cache directory.
    #[schemars(with = "Option<ocx_util::config_path::ConfigPath>")]
    pub dir: Option<PathBuf>,
    /// Whether this machine only reads the cache.
    pub read_only: Option<bool>,
    /// The limits of the cache.
    #[schemars(skip)]
    pub retention: RetentionConfig,
}

impl From<CacheKeys> for CacheConfig {
    fn from(keys: CacheKeys) -> Self {
        Self {
            dir: keys.dir,
            read_only: keys.read_only,
            retention: RetentionConfig::from_values(keys.max_age, keys.max_size, keys.prune_interval),
        }
    }
}

// The keys as `[cache]` spells them. Flat, not `serde(flatten)`, which hides unknown keys from `ocx config test`.
// No `deny_unknown_fields`: a section written for a newer ocx must not brick an older binary.
/// Where ocx keeps the blobs it fetches.
#[derive(Deserialize, schemars::JsonSchema)]
#[schemars(rename = "CacheConfig")]
struct CacheKeys {
    /// Directory where blobs fetched from a registry are kept for later runs. Absent → no blob cache.
    ///
    /// A leading `~` expands to the home directory, and a relative path resolves against the directory of the
    /// `config.toml` that declares it.
    /// A `[managed]` payload expands `~` too but refuses a relative value, which has no declaring file.
    /// Overridden by the `OCX_CACHE_DIR` environment variable and the `--cache-dir` flag.
    #[schemars(with = "Option<ocx_util::config_path::ConfigPath>")]
    pub dir: Option<PathBuf>,

    /// Use the cache without writing to it: no new blobs, no removals, no change of file times. Defaults to `false`.
    read_only: Option<bool>,

    // Any TOML value: a wrong limit must not fail the file.
    /// Longest time since the last use before an entry may be pruned. Must be more than zero. Absent → no limit.
    #[schemars(with = "Option<DurationValue>")]
    max_age: Option<toml::Value>,

    /// Most bytes the cache may take before a prune removes entries. Must be more than zero. Absent → no limit.
    #[schemars(with = "Option<SizeValue>")]
    max_size: Option<toml::Value>,

    /// How often an install prunes the cache; it prunes only when `max_age` or `max_size` is set. Defaults to `1 day`.
    #[schemars(with = "Option<PruneInterval>")]
    prune_interval: Option<toml::Value>,
}

impl CacheConfig {
    /// Merge `other` into `self`; each key a higher tier sets replaces the lower tier's value.
    pub fn merge(&mut self, other: CacheConfig) {
        if other.dir.is_some() {
            self.dir = other.dir;
        }
        if other.read_only.is_some() {
            self.read_only = other.read_only;
        }
        self.retention.merge(other.retention);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::update::{Rejected, Setting};

    fn parse(text: &str) -> CacheConfig {
        toml::from_str(text).expect("parses")
    }

    #[test]
    fn a_higher_tier_replaces_read_only_and_keeps_what_it_does_not_set() {
        let mut config = parse("dir = \"/c\"\nread_only = true");
        config.merge(parse(""));
        assert_eq!(config.read_only, Some(true));
        config.merge(parse("read_only = false"));
        assert_eq!(config.read_only, Some(false));
        assert_eq!(config.dir, Some(PathBuf::from("/c")));
    }

    fn rejected<T>(value: &str) -> Option<Setting<T>> {
        Some(Err(Rejected {
            value: value.to_owned(),
            origin: None,
        }))
    }

    #[test]
    fn the_limits_are_read_from_text_and_from_integers() {
        let limits = parse("max_age = \"1d\"\nmax_size = 20\nprune_interval = 0").retention;
        assert_eq!(
            limits.max_age,
            Some(Ok(DurationValue::from(Duration::from_secs(86_400))))
        );
        assert_eq!(limits.max_size, Some(Ok(SizeValue::from(20))));
        assert_eq!(limits.prune_interval, Some(Ok(PruneInterval::Always)));
    }

    #[test]
    fn a_wrong_limit_is_kept_as_rejected_and_the_section_still_loads() {
        for value in [
            "0",
            "\"0s\"",
            "-1",
            "1.5",
            "true",
            "[]",
            "{}",
            "\"3 dayz\"",
            "1979-05-27",
        ] {
            let config = parse(&format!("dir = \"/c\"\nmax_age = {value}\nmax_size = {value}"));
            assert_eq!(config.dir, Some(PathBuf::from("/c")), "{value}");
            assert_eq!(config.retention.max_age, rejected(value), "{value}");
            assert_eq!(config.retention.max_size, rejected(value), "{value}");
        }
        for value in ["-1", "1.5", "true", "[]", "{}", "\"3 dayz\""] {
            let config = parse(&format!("prune_interval = {value}"));
            assert_eq!(config.retention.prune_interval, rejected(value), "{value}");
        }
    }
}
