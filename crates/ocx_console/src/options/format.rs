// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use clap::ValueEnum;

// `overrides_with`, never `conflicts_with`: a conflict makes plain unreachable when `--json` comes from an alias.
/// How stdout reports are rendered. Both flags are global: they parse before or after the subcommand.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct Format {
    /// Output format for stdout reports: `plain` (default) or `json`.
    ///
    /// Applies to every command, before or after the subcommand. The
    /// `--shell[=NAME]` output of `env` / `package env` is unaffected. Each report's fields are
    /// in the reports schema, <https://ocx.sh/schemas/reports/v1.json>.
    #[clap(long, global = true, value_enum, value_name = "FORMAT", overrides_with = "json")]
    format: Option<FormatMode>,

    /// Shorthand for `--format json`.
    ///
    /// Last one wins if combined with `--format`.
    #[clap(long, global = true, overrides_with = "format")]
    json: bool,

    /// Which spelling came last on the command line, when the caller knows; see [`Self::note_json_last`].
    #[clap(skip)]
    last: Option<LastFlag>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastFlag {
    Format,
    Json,
}

/// Resolved output format for stdout reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum FormatMode {
    Json,
    #[default]
    Plain,
}

impl Format {
    /// Resolves the flags to a [`FormatMode`]: `Plain` when neither is given, the last one when both are.
    pub fn mode(&self) -> FormatMode {
        self.requested().unwrap_or_default()
    }

    /// The format the command line asked for, or `None` without a flag, for a binary whose commands keep a
    /// default of their own that an explicit `--format plain` must override.
    pub fn requested(&self) -> Option<FormatMode> {
        // Both set only across command levels (clap's `overrides_with` is per level): the caller's word decides.
        if self.last == Some(LastFlag::Json) && self.json {
            return Some(FormatMode::Json);
        }
        self.format.or(self.json.then_some(FormatMode::Json))
    }

    /// Records that `--json` came last on the command line. clap reconciles `--format` and `--json`
    /// within one command level only, so a global flag typed on both sides of the subcommand leaves
    /// both set and only the caller can tell the order.
    pub fn note_json_last(&mut self) {
        self.last = Some(LastFlag::Json);
    }

    /// Records that `--format` came last on the command line; see [`Self::note_json_last`].
    pub fn note_format_last(&mut self) {
        self.last = Some(LastFlag::Format);
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::*;

    #[derive(clap::Parser)]
    struct Harness {
        #[clap(flatten)]
        format: Format,
    }

    fn mode(args: &[&str]) -> FormatMode {
        let mut argv = vec!["harness"];
        argv.extend_from_slice(args);
        Harness::try_parse_from(argv).expect("parse").format.mode()
    }

    /// Neither flag → `Plain`.
    #[test]
    fn no_flags_yield_plain() {
        assert_eq!(mode(&[]), FormatMode::Plain);
    }

    fn requested(args: &[&str]) -> Option<FormatMode> {
        let mut argv = vec!["harness"];
        argv.extend_from_slice(args);
        Harness::try_parse_from(argv).expect("parse").format.requested()
    }

    /// `requested` tells an absent flag from an explicit `plain`, and agrees
    /// with `mode` whenever a flag was given.
    #[test]
    fn requested_is_none_only_without_a_flag() {
        assert_eq!(requested(&[]), None);
        assert_eq!(requested(&["--format", "plain"]), Some(FormatMode::Plain));
        assert_eq!(requested(&["--json"]), Some(FormatMode::Json));
        assert_eq!(requested(&["--json", "--format", "plain"]), Some(FormatMode::Plain));
    }

    /// Both spellings of JSON resolve identically.
    #[test]
    fn json_flag_is_an_alias_for_format_json() {
        assert_eq!(mode(&["--json"]), FormatMode::Json);
        assert_eq!(mode(&["--format", "json"]), FormatMode::Json);
    }

    /// `--format plain` stays plain, and is not overridden by the default.
    #[test]
    fn explicit_plain_is_honored() {
        assert_eq!(mode(&["--format", "plain"]), FormatMode::Plain);
    }

    /// POSIX last-wins in both directions when the two spellings disagree.
    /// The `--json … --format plain` case is the one that matters: it keeps
    /// plain reachable when `--json` is injected by an alias or wrapper.
    #[test]
    fn last_wins() {
        assert_eq!(
            mode(&["--format", "plain", "--json"]),
            FormatMode::Json,
            "--json wins when last"
        );
        assert_eq!(
            mode(&["--json", "--format", "plain"]),
            FormatMode::Plain,
            "--format wins when last"
        );
        assert_eq!(mode(&["--json", "--format", "json"]), FormatMode::Json);
        assert_eq!(mode(&["--format", "json", "--json"]), FormatMode::Json);
    }

    /// With both set across command levels, the spelling the caller names as last wins.
    #[test]
    fn note_last_decides_when_both_are_set() {
        let mut both = Harness::try_parse_from(["harness", "--format", "plain"])
            .expect("parse")
            .format;
        both.json = true;
        assert_eq!(both.requested(), Some(FormatMode::Plain));
        both.note_json_last();
        assert_eq!(both.requested(), Some(FormatMode::Json));
        both.note_format_last();
        assert_eq!(both.requested(), Some(FormatMode::Plain));
    }

    /// `mode`'s doc claims clap drops the losing occurrence, so at most one
    /// field is set. Assert it directly — `mode` reads `format` first, so a
    /// stale `json: true` would stay invisible through the public path.
    #[test]
    fn the_losing_occurrence_is_dropped() {
        let loser_json = Harness::try_parse_from(["harness", "--json", "--format", "plain"])
            .expect("parse")
            .format;
        assert!(!loser_json.json, "an overridden --json must not stay set");
        assert_eq!(loser_json.format, Some(FormatMode::Plain));

        let loser_format = Harness::try_parse_from(["harness", "--format", "plain", "--json"])
            .expect("parse")
            .format;
        assert!(loser_format.json);
        assert_eq!(loser_format.format, None, "an overridden --format must not stay set");
    }
}
