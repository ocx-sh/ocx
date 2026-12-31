// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! How deep launchers and handovers may start one another: one rule for `ocx` and the launcher.

use std::ffi::OsStr;

/// The variable that counts the nested starts; `ocx_env` declares the same name, which this crate cannot link.
pub const LAUNCHER_DEPTH_VAR: &str = "__OCX_LAUNCHER_DEPTH";

/// A start that reads this depth or more is refused.
pub const MAX_LAUNCHER_DEPTH: u32 = 32;

/// Why nothing further may start; each caller words its own message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepthError<'a> {
    /// The variable holds this, which is not a whole number.
    NotANumber(&'a OsStr),
    /// The depth, at [`MAX_LAUNCHER_DEPTH`] or more.
    AtLimit(u32),
}

/// The depth a child carries: one above the depth `inherited` holds in [`LAUNCHER_DEPTH_VAR`].
///
/// An absent depth counts as 0. Digits past the `u32` range count as the limit.
///
/// # Errors
///
/// [`DepthError`] when the value is not a whole number or the limit is reached.
pub fn next_depth(inherited: Option<&OsStr>) -> Result<u32, DepthError<'_>> {
    let depth = match inherited {
        None => 0,
        Some(value) => match value.to_str().map(str::parse::<u32>) {
            Some(Ok(depth)) => depth,
            Some(Err(error)) if *error.kind() == std::num::IntErrorKind::PosOverflow => MAX_LAUNCHER_DEPTH,
            _ => return Err(DepthError::NotANumber(value)),
        },
    };
    if depth >= MAX_LAUNCHER_DEPTH {
        return Err(DepthError::AtLimit(depth));
    }
    Ok(depth + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_depth_counts_to_the_limit_and_refuses_what_it_cannot_read() {
        let limit = |depth| Err(DepthError::AtLimit(depth));
        let cases = [
            (None, Ok(1)),
            (Some("0"), Ok(1)),
            (Some("5"), Ok(6)),
            (Some("31"), Ok(32)),
            (Some("32"), limit(32)),
            (Some("33"), limit(33)),
            (Some("4294967295"), limit(u32::MAX)),
            (Some("4294967296"), limit(MAX_LAUNCHER_DEPTH)),
            (Some("99999999999999999999"), limit(MAX_LAUNCHER_DEPTH)),
        ];
        for (inherited, expected) in cases {
            assert_eq!(next_depth(inherited.map(OsStr::new)), expected, "{inherited:?}");
        }
        // A guard that reads garbage as 0 stops guarding.
        for garbage in ["", "x", "-1", " 5", "5 ", "1.0", "0x1"] {
            let value = OsStr::new(garbage);
            assert_eq!(
                next_depth(Some(value)),
                Err(DepthError::NotANumber(value)),
                "{garbage:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_depth_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;

        let value = OsStr::from_bytes(b"\xff");
        assert_eq!(next_depth(Some(value)), Err(DepthError::NotANumber(value)));
    }
}
