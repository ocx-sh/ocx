// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! `[facts]`: host facts for `fact:<name>` matchers (ADR § 7.2.2). Pure; the loader calls [`fold`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// Name to value. Names are `[a-z][a-z0-9_]{0,63}`, values at most 1 KiB, at most 256 keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct Facts(
    pub BTreeMap<String, String>,
    // Names a system tier set; runtime provenance, never read from or written to disk.
    #[serde(skip)]
    #[schemars(skip)]
    BTreeSet<String>,
);

impl Facts {
    pub const MAX_KEYS: usize = 256;
    pub const MAX_VALUE_BYTES: usize = 1024;

    /// Whether a system tier set `name`, so no other tier may override it.
    #[must_use]
    pub fn is_locked(&self, name: &str) -> bool {
        self.1.contains(name)
    }

    /// Marks every fact present as system-locked; the loader calls it on the system tier's table.
    #[must_use]
    pub fn locked(mut self) -> Self {
        self.1 = self.0.keys().cloned().collect();
        self
    }
}

/// Whether `name` is a legal fact name; `ocx patch test --fact` applies the same rule.
pub fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Valid entries of `facts`; each dropped one adds a warning.
fn valid_entries<'a>(
    facts: &'a Facts,
    warnings: &mut Vec<FactWarning>,
) -> impl Iterator<Item = (&'a String, &'a String)> {
    facts.0.iter().filter(move |(name, value)| {
        if !valid_name(name) {
            warnings.push(FactWarning::InvalidName { name: (*name).clone() });
            false
        } else if value.len() > Facts::MAX_VALUE_BYTES {
            warnings.push(FactWarning::ValueTooLong { name: (*name).clone() });
            false
        } else {
            true
        }
    })
}

/// A host-local tier, lowest to highest precedence; the order is the derived `Ord`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    System,
    User,
    OcxHome,
    OcxConfig,
    ExplicitConfig,
}

/// An entry the fold dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactWarning {
    InvalidName { name: String },
    ValueTooLong { name: String },
    TooManyKeys { limit: usize },
}

/// Config layers in load order, then host-local tiers (the machine is its own authority); a system-tier
/// fact is locked. Invalid entries are dropped with a warning.
#[must_use]
pub fn fold(config_layers: &[&Facts], host_local: &[(Tier, &Facts)]) -> (Facts, Vec<FactWarning>) {
    let mut warnings = Vec::new();
    let mut folded = BTreeMap::new();
    for layer in config_layers {
        folded.extend(valid_entries(layer, &mut warnings).map(|(k, v)| (k.clone(), v.clone())));
    }
    let mut tiers: Vec<&(Tier, &Facts)> = host_local.iter().collect();
    tiers.sort_by_key(|(tier, _)| *tier); // stable: equal tiers keep the caller's order
    let mut locked = BTreeSet::new();
    for (tier, facts) in tiers {
        for (name, value) in valid_entries(facts, &mut warnings) {
            if locked.contains(name) {
                continue;
            }
            folded.insert(name.clone(), value.clone());
            if *tier == Tier::System {
                locked.insert(name.clone());
            }
        }
    }
    if folded.len() > Facts::MAX_KEYS {
        // Locked facts survive the cap; the rest keep name order.
        let mut keep: Vec<String> = folded.keys().filter(|k| locked.contains(*k)).cloned().collect();
        keep.extend(folded.keys().filter(|k| !locked.contains(*k)).cloned());
        keep.truncate(Facts::MAX_KEYS);
        folded.retain(|k, _| keep.contains(k));
        locked.retain(|k| folded.contains_key(k));
        warnings.push(FactWarning::TooManyKeys { limit: Facts::MAX_KEYS });
    }
    (Facts(folded, locked), warnings)
}

/// `Config::merge` arm: `other` wins per key, unless a system tier locked the key.
pub(crate) fn merge(into: &mut Option<Facts>, other: Facts) {
    let Some(base) = into.as_mut() else {
        *into = Some(other);
        return;
    };
    for (name, value) in other.0 {
        let other_locked = other.1.contains(&name);
        if base.1.contains(&name) && !other_locked {
            continue;
        }
        if other_locked {
            base.1.insert(name.clone());
        }
        base.0.insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_local_tiers_order_from_system_to_explicit_config() {
        let ordered = [
            Tier::System,
            Tier::User,
            Tier::OcxHome,
            Tier::OcxConfig,
            Tier::ExplicitConfig,
        ];
        assert!(ordered.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn facts_serialize_as_a_plain_table() {
        let facts: Facts = toml::from_str("site = \"ber\"\nbusiness_unit = \"payments\"").expect("parses");
        assert_eq!(facts.0.len(), 2);
        assert_eq!(Facts::MAX_KEYS, 256);
        assert_eq!(Facts::MAX_VALUE_BYTES, 1024);
    }

    fn facts(pairs: &[(&str, &str)]) -> Facts {
        Facts(
            pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            BTreeSet::new(),
        )
    }

    #[test]
    fn facts_host_local_tiers_win_over_config_layers() {
        let layer = facts(&[("site", "cfg"), ("unit", "a")]);
        let user = facts(&[("site", "user")]);
        let (out, warnings) = fold(&[&layer], &[(Tier::User, &user)]);
        assert_eq!(out.0["site"], "user");
        assert_eq!(out.0["unit"], "a");
        assert!(warnings.is_empty());
    }

    #[test]
    fn facts_config_layers_fold_in_load_order() {
        let (first, second) = (facts(&[("site", "1")]), facts(&[("site", "2")]));
        assert_eq!(fold(&[&first, &second], &[]).0.0["site"], "2");
    }

    #[test]
    fn facts_system_tier_locked_against_user_and_config_flag() {
        let system = facts(&[("site", "sys")]);
        let user = facts(&[("site", "user"), ("other", "u")]);
        let flag = facts(&[("site", "flag")]);
        let (out, _) = fold(
            &[],
            &[
                (Tier::ExplicitConfig, &flag),
                (Tier::System, &system),
                (Tier::User, &user),
            ],
        );
        assert_eq!(out.0["site"], "sys");
        assert_eq!(out.0["other"], "u");
        assert!(out.is_locked("site"));
        assert!(!out.is_locked("other"));
    }

    #[test]
    fn facts_invalid_entries_dropped_with_warning() {
        let bad = facts(&[("Bad", "x"), ("1x", "x"), ("", "x"), ("ok", "x")]);
        let (out, warnings) = fold(&[&bad], &[]);
        assert_eq!(out.0.keys().collect::<Vec<_>>(), ["ok"]);
        assert_eq!(warnings.len(), 3);
        assert!(warnings.iter().all(|w| matches!(w, FactWarning::InvalidName { .. })));
    }

    #[test]
    fn facts_name_length_cap_is_64() {
        let ok = "a".repeat(64);
        let long = "a".repeat(65);
        let (out, warnings) = fold(&[&facts(&[(&ok, "x"), (&long, "x")])], &[]);
        assert!(out.0.contains_key(&ok) && !out.0.contains_key(&long));
        assert_eq!(warnings, [FactWarning::InvalidName { name: long }]);
    }

    #[test]
    fn facts_value_over_one_kib_dropped() {
        let at_cap = "v".repeat(1024);
        let over = "v".repeat(1025);
        let (out, warnings) = fold(&[&facts(&[("fit", &at_cap), ("big", &over)])], &[]);
        assert!(out.0.contains_key("fit") && !out.0.contains_key("big"));
        assert_eq!(warnings, [FactWarning::ValueTooLong { name: "big".into() }]);
    }

    #[test]
    fn facts_more_than_256_keys_capped_with_warning() {
        let many: Vec<(String, &str)> = (0..257).map(|i| (format!("k{i:03}"), "v")).collect();
        let layer = Facts(
            many.iter().map(|(k, v)| (k.clone(), (*v).into())).collect(),
            BTreeSet::new(),
        );
        let (out, warnings) = fold(&[&layer], &[]);
        assert_eq!(out.0.len(), 256);
        assert_eq!(warnings, [FactWarning::TooManyKeys { limit: 256 }]);
    }

    #[test]
    fn facts_cap_keeps_locked_system_facts() {
        let many: Vec<(String, &str)> = (0..256).map(|i| (format!("k{i:03}"), "v")).collect();
        let layer = Facts(
            many.iter().map(|(k, v)| (k.clone(), (*v).into())).collect(),
            BTreeSet::new(),
        );
        let system = facts(&[("zzz", "sys")]);
        let (out, _) = fold(&[&layer], &[(Tier::System, &system)]);
        assert_eq!(out.0.len(), 256);
        assert!(out.is_locked("zzz"));
    }

    #[test]
    fn facts_fold_is_pure_and_order_defined() {
        let (a, b) = (facts(&[("site", "a")]), facts(&[("site", "b")]));
        let tiers = [(Tier::OcxHome, &b), (Tier::User, &a)];
        let reversed = [(Tier::User, &a), (Tier::OcxHome, &b)];
        assert_eq!(fold(&[], &tiers), fold(&[], &tiers));
        assert_eq!(fold(&[], &tiers), fold(&[], &reversed));
        assert_eq!(fold(&[], &tiers).0.0["site"], "b");
    }

    #[test]
    fn facts_merge_other_wins_unless_locked() {
        let mut base = facts(&[("site", "sys"), ("a", "1")]);
        base.1.remove("a");
        base.1.insert("site".into());
        let mut into = Some(base);
        merge(&mut into, facts(&[("site", "user"), ("a", "2")]));
        let merged = into.expect("set");
        assert_eq!((merged.0["site"].as_str(), merged.0["a"].as_str()), ("sys", "2"));
    }
}
