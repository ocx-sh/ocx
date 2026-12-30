// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Sizes such as `20 GB`.

use super::{Format, Number, TextOrInteger, ValueFormatError, normalize, text_or_integer_schema};

/// A number of bytes as a setting spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SizeValue(u64);

impl SizeValue {
    pub fn get(self) -> u64 {
        self.0
    }
}

impl From<u64> for SizeValue {
    fn from(bytes: u64) -> Self {
        Self(bytes)
    }
}

/// The bytes in one of the unit, from its lower-case name.
fn unit(name: &str) -> Option<u64> {
    if matches!(name, "" | "b") {
        return Some(1);
    }
    let name = name.strip_suffix('b').unwrap_or(name);
    let (prefix, base) = match name.strip_suffix('i') {
        Some(prefix) => (prefix, 1024_u64),
        None => (name, 1000),
    };
    let power = ["k", "m", "g", "t", "p", "e"]
        .iter()
        .position(|&known| known == prefix)?;
    Some((0..=power).map(|_| base).product())
}

/// The bytes in a normalized size.
fn bytes(text: &str) -> Option<u64> {
    let (number, rest) = Number::scan(text)?;
    Some(number.times(unit(rest.trim_ascii_start())?)?.0)
}

impl std::str::FromStr for SizeValue {
    type Err = ValueFormatError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        normalize(text)
            .and_then(|normalized| bytes(&normalized))
            .map(Self)
            .ok_or_else(|| ValueFormatError::new(text, Format::Size))
    }
}

impl<'de> serde::Deserialize<'de> for SizeValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(TextOrInteger {
            format: Format::Size,
            from_integer: Self,
        })
    }
}

impl schemars::JsonSchema for SizeValue {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Size".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "ocx::Size".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        text_or_integer_schema(
            "A size: an integer of bytes, or text such as `1024`, `20 GB` or `1.5 GiB`. `kB` to `EB` count \
             in 1000, `KiB` to `EiB` in 1024. See https://ocx.sh/docs/reference/value-formats/#size",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCEPTED: &[(&str, u64)] = &[
        ("20GB", 20000000000),
        ("20 GB", 20000000000),
        ("20gb", 20000000000),
        ("20 Gb", 20000000000),
        ("20G", 20000000000),
        ("20 g", 20000000000),
        ("  20   GB ", 20000000000),
        ("20 GiB", 21474836480),
        ("20gib", 21474836480),
        ("20Gi", 21474836480),
        ("500 MB", 500000000),
        ("500M", 500000000),
        ("500 MiB", 524288000),
        ("100 kB", 100000),
        ("100k", 100000),
        ("100 KiB", 102400),
        ("1 TB", 1000000000000),
        ("1TiB", 1099511627776),
        ("1.5 GB", 1500000000),
        ("1024", 1024),
        ("1024 B", 1024),
        ("0", 0),
    ];

    const REFUSED: &[&str] = &["", "GB", "-1 GB", "1,5 GB", "20 gigabytes", "20 GB 5 MB", "20 XB"];

    /// Accepted rows beyond the list above.
    const MORE_ACCEPTED: &[(&str, u64)] = &[
        ("20 gb", 20_000_000_000),
        ("1.1 GiB", 1_181_116_006),
        ("1 PB", 1_000_000_000_000_000),
        ("1 PiB", 1 << 50),
        ("1 EB", 1_000_000_000_000_000_000),
        ("1 EiB", 1 << 60),
        ("1.9999999999999999999999999999999999999999 B", 1),
        ("18446744073709551615", u64::MAX),
    ];

    const MORE_REFUSED: &[&str] = &[
        ".5 GB",
        "1 2 GB",
        "20 EB",
        "1. GB",
        "20 G B",
        "1 ib",
        "1 bb",
        "1 i",
        "18446744073709551616",
    ];

    fn bytes_of(text: &str) -> Option<u64> {
        text.parse::<SizeValue>().ok().map(SizeValue::get)
    }

    #[test]
    fn every_row_of_the_table() {
        assert_eq!(ACCEPTED.len() + REFUSED.len(), 29);
        for &(text, expected) in ACCEPTED.iter().chain(MORE_ACCEPTED) {
            assert_eq!(bytes_of(text), Some(expected), "{text:?}");
        }
        for &text in REFUSED.iter().chain(MORE_REFUSED) {
            assert_eq!(bytes_of(text), None, "{text:?}");
        }
        assert_eq!(bytes_of(&format!("{}1", "0".repeat(100))), None);
    }

    #[test]
    fn text_or_a_non_negative_integer_and_the_error() {
        #[derive(serde::Deserialize)]
        struct Setting {
            size: SizeValue,
        }
        for (value, expected) in [("2048", 2048), ("'2 KiB'", 2048)] {
            let setting: Setting = toml::from_str(&format!("size = {value}")).expect("valid");
            assert_eq!(setting.size.get(), expected);
        }
        for value in ["-1", "1.5", "true", "{}"] {
            assert!(
                toml::from_str::<Setting>(&format!("size = {value}")).is_err(),
                "{value}"
            );
        }
        let error = "20 XB".parse::<SizeValue>().expect_err("unknown unit");
        assert_eq!(error.to_string(), r#"not a size, write for example "20 GB""#);
        assert_eq!(error.value(), "20 XB");
        assert_eq!(error.page(), "https://ocx.sh/docs/reference/value-formats/#size");
    }
}
