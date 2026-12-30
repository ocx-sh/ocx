// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The spellings of durations, sizes and the prune interval, shared by config keys, flags and variables.

mod duration;
mod size;

pub use duration::{DurationValue, PruneInterval};
pub use size::SizeValue;

/// The page that describes how a duration is written.
pub const DURATION_PAGE: &str = "https://ocx.sh/docs/reference/value-formats/#duration";
/// The page that describes how a size is written.
pub const SIZE_PAGE: &str = "https://ocx.sh/docs/reference/value-formats/#size";
/// The page that describes how a prune interval is written.
pub const PRUNE_INTERVAL_PAGE: &str = "https://ocx.sh/docs/reference/value-formats/#prune-interval";

/// A value that is not written in the format it was read as.
///
/// The message holds neither the value nor the address of the page: the caller quotes
/// [`value`](Self::value) and shows [`page`](Self::page).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueFormatError {
    value: String,
    format: Format,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Duration,
    Size,
    PruneInterval,
}

impl std::fmt::Display for ValueFormatError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self.format {
            Format::Duration => r#"not a duration, write for example "1d 12h""#,
            Format::Size => r#"not a size, write for example "20 GB""#,
            Format::PruneInterval => r#"not a prune interval, write "always", "never" or for example "1 day""#,
        })
    }
}

impl std::error::Error for ValueFormatError {}

impl ValueFormatError {
    fn new(value: impl Into<String>, format: Format) -> Self {
        Self {
            value: value.into(),
            format,
        }
    }

    /// The refused text, as it was written.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// The address of the page that describes the format.
    pub fn page(&self) -> &'static str {
        match self.format {
            Format::Duration => DURATION_PAGE,
            Format::Size => SIZE_PAGE,
            Format::PruneInterval => PRUNE_INTERVAL_PAGE,
        }
    }
}

const MAX_LENGTH: usize = 100;

/// The text as the parsers read it: within the length limit, lower case, trimmed.
fn normalize(text: &str) -> Option<String> {
    (text.len() <= MAX_LENGTH).then(|| text.trim_ascii().to_ascii_lowercase())
}

/// `digits [ "." digits ]`, as written.
struct Number<'a> {
    whole: &'a str,
    fraction: &'a str,
}

impl<'a> Number<'a> {
    /// Splits a number off the front of `text`.
    fn scan(text: &'a str) -> Option<(Self, &'a str)> {
        let digits = |text: &'a str| {
            let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
            (end > 0).then(|| text.split_at(end))
        };
        let (whole, rest) = digits(text)?;
        let (fraction, rest) = match rest.strip_prefix('.') {
            Some(rest) => digits(rest)?,
            None => ("", rest),
        };
        Some((Self { whole, fraction }, rest))
    }

    /// The number times `unit`, rounded down, and whether nothing was rounded off; `None` above 64 bits.
    fn times(&self, unit: u64) -> Option<(u64, bool)> {
        let unit = u128::from(unit);
        // Long multiplication from the last digit: the carry stays below `unit`, so no length overflows.
        let (carry, exact) = self.fraction.bytes().rev().fold((0, true), |(carry, exact), digit| {
            let product = u128::from(digit - b'0') * unit + carry;
            (product / 10, exact && product % 10 == 0)
        });
        let whole = u128::from(self.whole.parse::<u64>().ok()?);
        let value = whole.checked_mul(unit)?.checked_add(carry)?;
        Some((u64::try_from(value).ok()?, exact))
    }
}

/// Reads a setting written as text, or as an integer in the format's base unit.
struct TextOrInteger<T> {
    format: Format,
    from_integer: fn(u64) -> T,
}

impl<T> serde::de::Visitor<'_> for TextOrInteger<T>
where
    T: std::str::FromStr<Err = ValueFormatError>,
{
    type Value = T;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a string or a non-negative integer")
    }

    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<T, E> {
        text.parse().map_err(E::custom)
    }

    fn visit_u64<E: serde::de::Error>(self, integer: u64) -> Result<T, E> {
        Ok((self.from_integer)(integer))
    }

    fn visit_i64<E: serde::de::Error>(self, integer: i64) -> Result<T, E> {
        u64::try_from(integer)
            .map(self.from_integer)
            .map_err(|_| E::custom(ValueFormatError::new(integer.to_string(), self.format)))
    }
}

/// The published shape of such a setting.
fn text_or_integer_schema(description: &str) -> schemars::Schema {
    schemars::json_schema!({
        "type": ["string", "integer"],
        "minimum": 0,
        // The largest integer a JSON number carries exactly.
        "maximum": 9_007_199_254_740_991_u64,
        "description": description
    })
}
