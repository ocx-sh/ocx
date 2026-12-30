// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The limit flags of a command that prunes a store.

use std::str::FromStr;

use ocx_config::retention::NonZeroLimit;
use ocx_util::value_format::{DurationValue, SizeValue, ValueFormatError};

use crate::command::config_update::parse_value;

/// The limits given on the command line; each one replaces its config key for this run.
#[derive(Debug, Default, Clone, clap::Args)]
pub struct RetentionArgs {
    /// Remove what was not used for longer than this, for example "30 days".
    ///
    /// The age counts since the last use. Must be more than zero.
    #[arg(long, value_name = "DURATION", value_parser = parse_limit::<DurationValue>)]
    pub max_age: Option<DurationValue>,

    /// Remove the longest unused until the rest fits in this size, for example "20 GB".
    ///
    /// Must be more than zero.
    #[arg(long, value_name = "SIZE", value_parser = parse_limit::<SizeValue>)]
    pub max_size: Option<SizeValue>,
}

fn parse_limit<T: FromStr<Err = ValueFormatError> + NonZeroLimit>(value: &str) -> Result<T, String> {
    parse_value::<T>(value)?
        .above_zero()
        .ok_or_else(|| "must be more than zero".to_owned())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Debug, Parser)]
    struct Command {
        #[command(flatten)]
        limits: RetentionArgs,
    }

    fn refusal(flag: &str, value: &str) -> String {
        let error = Command::try_parse_from(["ocx", flag, value]).expect_err("refused");
        assert_eq!(error.exit_code(), 2, "a clap usage error, which ocx exits 64 on");
        error.to_string()
    }

    #[test]
    fn zero_is_refused_as_a_limit() {
        for (flag, name) in [("--max-age", "DURATION"), ("--max-size", "SIZE")] {
            let text = refusal(flag, "0");
            let expected = format!("invalid value '0' for '{flag} <{name}>': must be more than zero");
            assert!(text.contains(&expected), "{text}");
        }
    }

    #[test]
    fn a_wrong_value_names_an_example_and_the_page() {
        let text = refusal("--max-size", "20 XB");
        let expected = "invalid value '20 XB' for '--max-size <SIZE>': not a size, write for example \"20 GB\"\n\
                        help: https://ocx.sh/docs/reference/value-formats/#size";
        assert!(text.contains(expected), "{text}");
    }
}
