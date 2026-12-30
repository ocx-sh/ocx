// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Durations such as `1d 12h`, and the prune interval built on them.

use std::time::Duration;

use super::{Format, Number, TextOrInteger, ValueFormatError, normalize, text_or_integer_schema};

/// A duration as a setting spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DurationValue(Duration);

impl DurationValue {
    pub fn get(self) -> Duration {
        self.0
    }
}

impl From<Duration> for DurationValue {
    fn from(duration: Duration) -> Self {
        Self(duration)
    }
}

/// How often a store is pruned after an install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PruneInterval {
    /// After every install.
    Always,
    /// Never after an install.
    Never,
    /// When this long has passed since the last prune.
    Every(DurationValue),
}

const JOIN_WORDS: [&str; 3] = ["and", "with", "plus"];

/// The position of a unit, one per length of time, and its seconds.
fn unit(name: &str) -> Option<(usize, u64)> {
    Some(match name {
        "s" | "sec" | "secs" | "second" | "seconds" => (0, 1),
        "m" | "min" | "mins" | "minute" | "minutes" => (1, 60),
        "h" | "hr" | "hrs" | "hour" | "hours" => (2, 3_600),
        "d" | "dy" | "day" | "days" => (3, 86_400),
        "w" | "wk" | "wks" | "week" | "weeks" => (4, 604_800),
        "mo" | "mos" | "month" | "months" => (5, 2_592_000),
        "y" | "yr" | "yrs" | "year" | "years" => (6, 31_557_600),
        _ => return None,
    })
}

/// `text` without a comma at its front.
fn skip_comma(text: &str) -> &str {
    text.strip_prefix(',').map_or(text, str::trim_ascii_start)
}

/// The seconds in a normalized duration.
fn seconds(text: &str) -> Option<u64> {
    let whole_seconds = |number: Number<'_>, unit| number.times(unit).and_then(|(value, exact)| exact.then_some(value));
    let (mut number, mut rest) = Number::scan(text)?;
    if rest.is_empty() {
        return whole_seconds(number, 1);
    }
    let mut seen = [false; 7];
    let mut total = 0_u64;
    loop {
        rest = rest.trim_ascii_start();
        let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let (letters, after) = rest.split_at(end);
        // A joining word may be written against the unit: `3weeksand2days`.
        let (found, glued) = match unit(letters) {
            Some(found) => (found, false),
            None => (
                JOIN_WORDS
                    .iter()
                    .find_map(|word| letters.strip_suffix(word).and_then(unit))?,
                true,
            ),
        };
        let (position, length) = found;
        if std::mem::replace(&mut seen[position], true) {
            return None;
        }
        total = total.checked_add(whole_seconds(number, length)?)?;
        rest = after.trim_ascii_start();
        if rest.is_empty() && !glued {
            return Some(total);
        }
        rest = skip_comma(rest);
        if !glued && let Some(after_word) = JOIN_WORDS.iter().find_map(|word| rest.strip_prefix(word)) {
            rest = skip_comma(after_word.trim_ascii_start());
        }
        // Whatever joined the parts, another part has to follow.
        (number, rest) = Number::scan(rest)?;
        if rest.is_empty() {
            return None;
        }
    }
}

impl std::str::FromStr for DurationValue {
    type Err = ValueFormatError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        normalize(text)
            .and_then(|normalized| seconds(&normalized))
            .map(|seconds| Self(Duration::from_secs(seconds)))
            .ok_or_else(|| ValueFormatError::new(text, Format::Duration))
    }
}

impl<'de> serde::Deserialize<'de> for DurationValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(TextOrInteger {
            format: Format::Duration,
            from_integer: |seconds| Self(Duration::from_secs(seconds)),
        })
    }
}

impl schemars::JsonSchema for DurationValue {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Duration".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "ocx::Duration".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        text_or_integer_schema(
            "A duration: an integer of seconds, or text such as `90`, `30 days`, `1.5 days` or `1d 12h`. \
             Units run from seconds to years, parts may be joined with `,`, `and`, `with` or `plus`. \
             See https://ocx.sh/docs/reference/value-formats/#duration",
        )
    }
}

impl std::str::FromStr for PruneInterval {
    type Err = ValueFormatError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match normalize(text).as_deref() {
            Some("always") => Ok(Self::Always),
            Some("never") => Ok(Self::Never),
            _ => text
                .parse::<DurationValue>()
                .map(Self::from)
                .map_err(|_| ValueFormatError::new(text, Format::PruneInterval)),
        }
    }
}

impl From<DurationValue> for PruneInterval {
    /// A zero duration is [`PruneInterval::Always`].
    fn from(duration: DurationValue) -> Self {
        if duration.get().is_zero() {
            Self::Always
        } else {
            Self::Every(duration)
        }
    }
}

impl<'de> serde::Deserialize<'de> for PruneInterval {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(TextOrInteger {
            format: Format::PruneInterval,
            from_integer: |seconds| Self::from(DurationValue(Duration::from_secs(seconds))),
        })
    }
}

impl schemars::JsonSchema for PruneInterval {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PruneInterval".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "ocx::PruneInterval".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        text_or_integer_schema(
            "`always`, `never`, or a duration: an integer of seconds or text such as `1 day`; zero means \
             `always`. See https://ocx.sh/docs/reference/value-formats/#prune-interval",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCEPTED: &[(&str, u64)] = &[
        ("42", 42),
        ("42 seconds", 42),
        ("3 mins 4 sec", 184),
        ("2 hrs 20 min", 8400),
        ("2h20min", 8400),
        ("6 mos 1 day", 15638400),
        ("47 yrs 6 mos and 4d", 1499104800),
        ("3 weeks and 2 days", 1987200),
        ("3weeksand2days", 1987200),
        ("3 weeks, 2 days", 1987200),
        ("3 weeks, plus 2 days", 1987200),
        ("3 weeks and, 2 days", 1987200),
        ("3 weeks with 2 days", 1987200),
        ("1 week", 604800),
        ("1 wk", 604800),
        ("1 second", 1),
        ("10 secs", 10),
        ("10s", 10),
        ("1 minute", 60),
        ("5 minutes", 300),
        ("5min", 300),
        ("5m", 300),
        ("1 hour", 3600),
        ("1 hr", 3600),
        ("1h", 3600),
        ("2 hours", 7200),
        ("1 day", 86400),
        ("1 days", 86400),
        ("1d", 86400),
        ("1 Day", 86400),
        ("  1   day  ", 86400),
        ("1\tday", 86400),
        ("1 dy", 86400),
        ("30 days", 2592000),
        ("30days", 2592000),
        ("1 month", 2592000),
        ("1 mo", 2592000),
        ("30DAYS", 2592000),
        ("2 weeks", 1209600),
        ("2 wks", 1209600),
        ("2w", 1209600),
        ("3 months", 7776000),
        ("1 year", 31557600),
        ("1 yr", 31557600),
        ("1 hour plus 5 min", 3900),
        ("12h 1d", 129600),
        ("1d 12h", 129600),
        ("1.5 days", 129600),
        ("0", 0),
        ("0s", 0),
        ("0 days", 0),
        ("2.5 hrs", 9000),
        ("4.5d", 388800),
        ("0.5 min", 30),
        ("47 yrs 6 mos and 4.5d", 1499148000),
    ];

    const REFUSED: &[&str] = &[
        "",
        " ",
        "day",
        "-1 day",
        "+1 day",
        "2.5",
        ".5 h",
        "1. h",
        "1.2.3 h",
        "0.5 s",
        "1,5 days",
        "1:30:00",
        "P1D",
        "5 ms",
        "5 parsecs",
        "1 day and",
        "1 day,",
        "and 1 day",
        "days 1",
        "1 day 5",
        "99999999999999999999 days",
        "three weeks",
    ];

    /// Accepted rows beyond the list above.
    const MORE_ACCEPTED: &[(&str, u64)] = &[
        ("1 Day", 86400),
        ("1d, and, 12h", 129600),
        ("1day,with 12h", 129600),
        ("1dand,12h", 129600),
        ("1.0000000000000000000000000000000000000000 d", 86400),
        ("18446744073709551615", u64::MAX),
    ];

    const MORE_REFUSED: &[&str] = &[
        "0.5s and 0.5s",
        "1 2 days",
        "1d 1d",
        "5m 5 min",
        "1dand",
        "1d,,2h",
        "1d and and 2h",
        "1 da y",
        "1d a nd 2h",
        "1.0000000000000000000000000000000000000001 d",
        "300000000000000d",
        "18446744073709551616",
        "18446744073709551615s 1m",
        "1\u{a0}day",
    ];

    fn seconds_of(text: &str) -> Option<u64> {
        text.parse::<DurationValue>().ok().map(|value| value.get().as_secs())
    }

    #[test]
    fn every_row_of_the_table() {
        assert_eq!(ACCEPTED.len() + REFUSED.len(), 77);
        for &(text, expected) in ACCEPTED.iter().chain(MORE_ACCEPTED) {
            assert_eq!(seconds_of(text), Some(expected), "{text:?}");
        }
        for &text in REFUSED.iter().chain(MORE_REFUSED) {
            assert_eq!(seconds_of(text), None, "{text:?}");
        }
    }

    #[test]
    fn at_most_100_characters() {
        assert_eq!(seconds_of(&format!("{}1", "0".repeat(99))), Some(1));
        assert_eq!(seconds_of(&format!("{}1", "0".repeat(100))), None);
    }

    #[test]
    fn prune_interval_words_and_durations() {
        let day = PruneInterval::Every(Duration::from_secs(86400).into());
        for (text, expected) in [
            ("always", PruneInterval::Always),
            (" NEVER ", PruneInterval::Never),
            ("0", PruneInterval::Always),
            ("0s", PruneInterval::Always),
            ("1 Day", day),
        ] {
            assert_eq!(text.parse(), Ok(expected), "{text:?}");
        }
        assert!("sometimes".parse::<PruneInterval>().is_err());
    }

    #[test]
    fn the_error_has_an_example_and_keeps_the_value_and_page_apart() {
        for (error, value, message, anchor) in [
            (
                "Three Weeks".parse::<DurationValue>().map(drop),
                "Three Weeks",
                r#"not a duration, write for example "1d 12h""#,
                "duration",
            ),
            (
                "often".parse::<PruneInterval>().map(drop),
                "often",
                r#"not a prune interval, write "always", "never" or for example "1 day""#,
                "prune-interval",
            ),
        ] {
            let error = error.expect_err(value);
            assert_eq!(error.to_string(), message);
            assert_eq!(error.value(), value);
            assert_eq!(
                error.page(),
                format!("https://ocx.sh/docs/reference/value-formats/#{anchor}")
            );
        }
    }

    #[test]
    fn text_or_a_non_negative_integer() {
        #[derive(serde::Deserialize)]
        struct Setting {
            age: DurationValue,
            every: PruneInterval,
        }
        let setting: Setting = toml::from_str("age = 90\nevery = 0").expect("integers");
        assert_eq!(setting.age.get(), Duration::from_secs(90));
        assert_eq!(setting.every, PruneInterval::Always);
        let setting: Setting = toml::from_str("age = '2m'\nevery = 'never'").expect("text");
        assert_eq!(setting.age.get(), Duration::from_secs(120));
        assert_eq!(setting.every, PruneInterval::Never);
        for value in ["-1", "1.5", "true", "{}"] {
            assert!(
                toml::from_str::<Setting>(&format!("age = {value}\nevery = 1")).is_err(),
                "{value}"
            );
            assert!(
                toml::from_str::<Setting>(&format!("age = 1\nevery = {value}")).is_err(),
                "{value}"
            );
        }
    }
}
