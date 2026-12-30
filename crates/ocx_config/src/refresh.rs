// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Background refresh vocabulary shared by every config section that checks for drift:
//! the [`RefreshPolicy`] posture and the default throttle interval.

use std::time::Duration;

use ocx_util::value_format::DurationValue;
use ocx_util::wire_words;
use serde::{Deserialize, Deserializer, Serialize};

/// Default throttle interval between two background checks.
pub const DEFAULT_INTERVAL: &str = "1d";

wire_words! {
    /// What a background check does when it finds drift.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
    pub enum RefreshPolicy {
        /// A change is applied without asking, by the background check only, which runs only on an
        /// interactive terminal, outside CI, and online.
        Apply = "apply",
        /// A change prints a stderr notice naming the command that applies it; the check probes the registry but applies nothing.
        Notify = "notify",
        /// The background check is skipped entirely; only an explicit command refreshes.
        Manual = "manual",
    }
}

impl std::fmt::Display for RefreshPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl RefreshPolicy {
    /// The posture spelled `value` (`apply`, `notify` or `manual`), or `None` for anything else.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|policy| policy.as_str() == value)
    }
}

/// Deserializes an optional [`RefreshPolicy`] for the config key `key`; an unknown value, or a
/// value that is not a string, becomes "not set" with one warning.
///
/// Strict parsing would let a posture added by a later ocx fail the whole `config.toml` of an
/// older one, a managed payload included.
///
/// # Errors
///
/// None of its own: only a deserializer that cannot produce any value at all fails.
pub(crate) fn deserialize_lenient<'de, D: Deserializer<'de>>(
    deserializer: D,
    key: &str,
) -> Result<Option<RefreshPolicy>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Text(String),
        Other(serde::de::IgnoredAny),
    }

    let Some(raw) = Option::<Raw>::deserialize(deserializer)? else {
        return Ok(None);
    };
    let parsed = match &raw {
        Raw::Text(value) => RefreshPolicy::parse(value),
        Raw::Other(_) => None,
    };
    if parsed.is_none() {
        let shown = match raw {
            Raw::Text(value) => format!("'{value}'"),
            Raw::Other(_) => "a non-string value".to_string(),
        };
        ocx_util::diagnostic_warn!(
            "{key} = {shown} is not one of apply, notify or manual; ignored, the default applies"
        );
    }
    Ok(parsed)
}

/// [`DEFAULT_INTERVAL`] as a [`Duration`].
#[must_use]
pub fn default_interval() -> Duration {
    // The literal parses (pinned by a test); the fallback only keeps this path panic-free.
    DEFAULT_INTERVAL
        .parse()
        .map_or(Duration::from_secs(86_400), DurationValue::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ocx_env` cannot name `RefreshPolicy` (the dependency runs the other way), so its `Choice` literals are pinned here.
    #[test]
    fn the_refresh_env_vars_accept_exactly_the_policy_words() {
        let words: Vec<&str> = RefreshPolicy::ALL.iter().map(|policy| policy.as_str()).collect();
        for var in [&ocx_env::OCX_SELF_UPDATE, &ocx_env::OCX_TOOLCHAIN_UPDATE] {
            let ocx_env::EnvValue::Choice(choices) = var.value else {
                panic!("{} is not a choice variable", var.name);
            };
            assert_eq!(choices, words.as_slice(), "{}", var.name);
        }
    }

    /// Every value the duration settings took before the shared parser, with its meaning.
    const KEPT: &[(&str, u64)] = &[
        ("0", 0),
        ("0s", 0),
        ("0d", 0),
        ("30", 30),
        ("3600", 3_600),
        ("45s", 45),
        ("5m", 300),
        ("90m", 5_400),
        ("2h", 7_200),
        ("1d", 86_400),
        ("007d", 604_800),
        ("366d", 31_622_400),
        ("18446744073709551615", u64::MAX),
        ("18446744073709551615s", u64::MAX),
        ("213503982334601d", 213_503_982_334_601 * 86_400),
    ];

    #[test]
    fn every_value_accepted_before_keeps_its_meaning() {
        for (text, seconds) in KEPT {
            let parsed = text.parse::<DurationValue>().map(DurationValue::get);
            assert_eq!(parsed, Ok(Duration::from_secs(*seconds)), "{text}");
        }
    }

    /// The last value was capped at 64 bits before; it is refused now.
    #[test]
    fn values_refused_before_and_products_above_64_bits_are_refused() {
        for text in [
            "",
            "garbage",
            "-5",
            "5x",
            "5ss",
            "99999999999999999999d",
            "300000000000000d",
        ] {
            assert!(text.parse::<DurationValue>().is_err(), "{text}");
        }
    }

    #[test]
    fn the_default_interval_is_one_day() {
        assert_eq!(default_interval(), Duration::from_secs(86_400));
        assert!(DEFAULT_INTERVAL.parse::<DurationValue>().is_ok());
    }

    #[derive(Debug, Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "probe_policy")]
        policy: Option<RefreshPolicy>,
    }

    fn probe_policy<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<RefreshPolicy>, D::Error> {
        deserialize_lenient(deserializer, "probe")
    }

    #[test]
    fn lenient_policy_reads_every_known_posture() {
        for (text, expected) in [
            ("apply", RefreshPolicy::Apply),
            ("notify", RefreshPolicy::Notify),
            ("manual", RefreshPolicy::Manual),
        ] {
            let probe: Probe = toml::from_str(&format!("policy = \"{text}\"")).unwrap();
            assert_eq!(probe.policy, Some(expected), "{text}");
        }
    }

    #[test]
    fn lenient_policy_turns_an_unknown_value_into_not_set() {
        let probe: Probe = toml::from_str("policy = \"someday\"").unwrap();
        assert_eq!(probe.policy, None);
    }

    #[test]
    fn lenient_policy_turns_a_non_string_into_not_set() {
        let probe: Probe = toml::from_str("policy = 3").unwrap();
        assert_eq!(probe.policy, None);
    }

    #[test]
    fn lenient_policy_absent_is_not_set() {
        let probe: Probe = toml::from_str("").unwrap();
        assert_eq!(probe.policy, None);
    }
}
