// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Deprecated flags: renamed spellings, each a hidden argument that still works, and flags that end with
//! the older format they write. Both warn once.
//!
//! A flag spelling is a hidden argument whose id [`RenamedFlag::arg_id`] derives, read back by
//! [`renamed_flags_used`]. A clap alias could never warn: `ArgMatches` reports only the canonical
//! name. The table holds the spellings of the open window; every row's notice names [`REMOVAL`].

use std::ffi::OsString;

use clap::ArgMatches;
use clap::parser::ValueSource;
use ocx_env::Release;

use super::leaf::Leaf;

/// The release that opened the window the spellings below are kept in.
pub const SINCE: Release = Release {
    major: 0,
    minor: 7,
    patch: 0,
};

/// The release that removes every spelling a window keeps.
pub const REMOVAL: Release = Release {
    major: 1,
    minor: 0,
    patch: 0,
};

/// A flag spelled as typed on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spelling {
    Long(&'static str),
    Short(char),
}

impl Spelling {
    /// Whether an argument named `long` and `short` is spelled this way.
    #[must_use]
    pub fn is_spelled(&self, long: Option<&str>, short: Option<char>) -> bool {
        match *self {
            Self::Long(name) => long == Some(name),
            Self::Short(letter) => short == Some(letter),
        }
    }
}

impl std::fmt::Display for Spelling {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Long(name) => write!(f, "--{name}"),
            Self::Short(letter) => write!(f, "-{letter}"),
        }
    }
}

/// A hidden flag spelling that still works on the command `path` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenamedFlag {
    pub path: Leaf,
    pub old: Spelling,
    pub new: Spelling,
    id: &'static str,
}

impl RenamedFlag {
    /// The clap id of the hidden argument that keeps the old spelling working: `--out` is `deprecated_out`,
    /// `-c` is `deprecated_c`.
    #[must_use]
    pub const fn arg_id(&self) -> &'static str {
        self.id
    }

    /// The warning for this spelling.
    #[must_use]
    pub fn notice(&self) -> String {
        format!(
            "warning: {} is deprecated and will be removed in {REMOVAL}; use {}",
            self.old, self.new
        )
    }
}

/// One flag row; the hidden argument's id is built from the old spelling here and nowhere else.
macro_rules! renamed_flag {
    ($path:ident, $old_kind:ident($old:literal) => $new_kind:ident($new:literal)) => {
        RenamedFlag {
            path: Leaf::$path,
            old: Spelling::$old_kind($old),
            new: Spelling::$new_kind($new),
            id: concat!("deprecated_", $old),
        }
    };
}

/// `ocx login --verify`, now `--probe`.
pub const LOGIN_VERIFY: RenamedFlag = renamed_flag!(Login, Long("verify") => Long("probe"));

/// `ocx login --no-verify`, now `--no-probe`.
pub const LOGIN_NO_VERIFY: RenamedFlag = renamed_flag!(Login, Long("no-verify") => Long("no-probe"));

/// Every flag spelling the open window renames.
pub static FLAGS: &[RenamedFlag] = &[
    // The second build takes `--verify` without a word, as a spelling of its own.
    #[cfg(not(feature = "__next"))]
    LOGIN_VERIFY,
    LOGIN_NO_VERIFY,
];

/// A flag [`REMOVAL`] removes with the older format it selects. It has no renamed twin, so it stays visible
/// under its own name until then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndingFlag {
    pub path: Leaf,
    pub flag: Spelling,
    /// The format to publish instead, as the notice names it.
    instead: &'static str,
}

impl EndingFlag {
    /// The warning for this flag.
    #[must_use]
    pub fn notice(&self) -> String {
        format!(
            "warning: {} is deprecated and will be removed in {REMOVAL}; use {}",
            self.flag, self.instead
        )
    }
}

/// Every flag that ends with the older format it selects.
pub static ENDING: &[EndingFlag] = &[
    EndingFlag {
        path: Leaf::ConfigPush,
        flag: Spelling::Long("legacy"),
        instead: "a config.v2 document",
    },
    EndingFlag {
        path: Leaf::ConfigTest,
        flag: Spelling::Long("legacy"),
        instead: "a config.v2 document",
    },
    EndingFlag {
        path: Leaf::PatchPush,
        flag: Spelling::Long("legacy"),
        instead: "a patch.v2 rule set",
    },
    EndingFlag {
        path: Leaf::PatchTest,
        flag: Spelling::Long("legacy"),
        instead: "a patch.v2 rule set",
    },
];

/// The flag rows of [`FLAGS`] the command line spelled the old way, in table order.
#[must_use]
pub fn renamed_flags_used(matches: &ArgMatches, argv: &[OsString]) -> Vec<RenamedFlag> {
    renamed_flags_in(FLAGS, matches, argv)
}

/// Whether `argv` types `spelling` before any `--`. clap erases an argument a later flag overrides, so the
/// matches alone miss `--no-verify --probe`. A short spelling inside a cluster counts; shortcut: a short
/// letter that is also another flag's value would over-report, and no short row exists yet.
fn typed(spelling: Spelling, argv: &[OsString]) -> bool {
    argv.iter()
        .skip(1)
        .map(|token| token.to_string_lossy())
        .take_while(|token| token != "--")
        .any(|token| match spelling {
            Spelling::Long(name) => token.strip_prefix("--").is_some_and(|rest| {
                rest.strip_prefix(name)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('='))
            }),
            Spelling::Short(letter) => token.starts_with('-') && !token.starts_with("--") && token.contains(letter),
        })
}

/// The words of the command `matches` runs, and that command's own matches.
fn leaf_of(matches: &ArgMatches) -> (Vec<&str>, &ArgMatches) {
    let mut path = Vec::new();
    let mut leaf = matches;
    while let Some((name, sub)) = leaf.subcommand() {
        path.push(name);
        leaf = sub;
    }
    (path, leaf)
}

/// The rows of `rows` the command line spelled the old way, in table order.
fn renamed_flags_in(rows: &[RenamedFlag], matches: &ArgMatches, argv: &[OsString]) -> Vec<RenamedFlag> {
    let (path, leaf) = leaf_of(matches);
    rows.iter()
        .copied()
        .filter(|row| {
            let id = row.arg_id();
            // `try_contains_id` first: `value_source` panics on an id the command lacks.
            row.path.path() == path.as_slice()
                && (typed(row.old, argv)
                    || leaf.try_contains_id(id).is_ok() && leaf.value_source(id) == Some(ValueSource::CommandLine))
        })
        .collect()
}

/// The rows of [`ENDING`] the command line typed, in table order.
fn ending_flags_used(matches: &ArgMatches, argv: &[OsString]) -> Vec<EndingFlag> {
    let (path, _) = leaf_of(matches);
    ENDING
        .iter()
        .copied()
        .filter(|row| row.path.path() == path.as_slice() && typed(row.flag, argv))
        .collect()
}

/// Warn on stderr once for each deprecated flag the command line typed. Direct stderr:
/// `ui().warn` is a log line off a terminal, and this notice must always reach the operator.
pub fn warn_used(matches: &ArgMatches, argv: &[OsString]) {
    warn_in(FLAGS, matches, argv, &mut std::io::stderr().lock());
}

fn warn_in(rows: &[RenamedFlag], matches: &ArgMatches, argv: &[OsString], out: &mut impl std::io::Write) {
    let renamed = renamed_flags_in(rows, matches, argv)
        .into_iter()
        .map(|row| row.notice());
    let ending = ending_flags_used(matches, argv).into_iter().map(|row| row.notice());
    for notice in renamed.chain(ending) {
        // A closed stderr must not fail the command the warning rides on.
        let _ = writeln!(out, "{notice}");
    }
}

#[cfg(test)]
mod tests {
    use clap::{Arg, ArgAction, Command, CommandFactory as _};

    /// `argv` as the OS strings the parser hands over.
    fn os(argv: &[&str]) -> Vec<std::ffi::OsString> {
        argv.iter().map(std::ffi::OsString::from).collect()
    }

    use super::{Leaf, REMOVAL, RenamedFlag, Spelling, renamed_flags_in, renamed_flags_used, warn_in};

    /// `"1.0.0"` is quoted as a literal, never read off [`REMOVAL`], so moving the constant reds it.
    #[test]
    fn notice_names_old_new_and_1_0_0() {
        let row: RenamedFlag = renamed_flag!(Login, Long("no-verify") => Long("no-probe"));
        assert_eq!(
            row.notice(),
            "warning: --no-verify is deprecated and will be removed in 1.0.0; use --no-probe"
        );
        assert_eq!(REMOVAL.to_string(), "1.0.0");
        assert_eq!(row.arg_id(), "deprecated_no-verify");
    }

    #[test]
    fn renamed_flags_used_reports_nothing_for_ocx_about() {
        let matches = crate::app::Cli::command()
            .try_get_matches_from(["ocx", "about"])
            .expect("`ocx about` parses");
        assert!(renamed_flags_used(&matches, &os(&["ocx", "about"])).is_empty());
    }

    /// The notices `argv` prints on the real command tree.
    fn notices(argv: &[&str]) -> String {
        let matches = crate::app::Cli::command().try_get_matches_from(argv).expect("parses");
        let mut out = Vec::new();
        warn_in(super::FLAGS, &matches, &os(argv), &mut out);
        String::from_utf8(out).expect("notice is UTF-8")
    }

    #[test]
    fn each_ending_flag_warns_once_with_its_release_and_its_successor() {
        let package = "warning: --legacy is deprecated and will be removed in 1.0.0; use a config.v2 document\n";
        let descriptor = "warning: --legacy is deprecated and will be removed in 1.0.0; use a patch.v2 rule set\n";
        for (argv, expected) in [
            (
                &["ocx", "config", "push", "-i", "r.example/c:1", "--legacy", "c.toml"][..],
                package,
            ),
            (&["ocx", "config", "test", "--legacy", "c.toml"], package),
            (&["ocx", "patch", "push", "--legacy", "--global", "d.json"], descriptor),
            (
                &["ocx", "patch", "test", "--legacy", "--base", "r.example/b:1", "d.json"],
                descriptor,
            ),
            (&["ocx", "config", "push", "-i", "r.example/c:1", "c.toml"], ""),
            (&["ocx", "config", "test", "c.toml"], ""),
            (&["ocx", "patch", "push", "-i", "r.example/p:1", "r.toml"], ""),
            (&["ocx", "patch", "test", "--base", "r.example/b:1", "r.toml"], ""),
        ] {
            assert_eq!(notices(argv), expected, "{argv:?}");
        }
    }

    #[test]
    fn login_rows_are_in_the_table() {
        let ids: Vec<_> = super::FLAGS.iter().map(RenamedFlag::arg_id).collect();
        assert_eq!(ids, ["deprecated_verify", "deprecated_no-verify"]);
        assert_eq!(
            super::FLAGS[0].notice(),
            "warning: --verify is deprecated and will be removed in 1.0.0; use --probe"
        );
        assert_eq!(
            super::FLAGS[1].notice(),
            "warning: --no-verify is deprecated and will be removed in 1.0.0; use --no-probe"
        );
    }

    /// Whether the real `login` command probes after `flags`, and which table rows the line used.
    fn login_probe(flags: &[&str]) -> (bool, Vec<&'static str>) {
        use clap::FromArgMatches as _;
        let mut argv = vec!["ocx", "login"];
        argv.extend_from_slice(flags);
        argv.push("ghcr.io");
        let matches = crate::app::Cli::command().try_get_matches_from(&argv).expect("parses");
        let used = renamed_flags_used(&matches, &os(&argv))
            .iter()
            .map(RenamedFlag::arg_id)
            .collect();
        let cli = crate::app::Cli::from_arg_matches(&matches).expect("builds");
        let Some(crate::command::Command::Login(login)) = cli.command else {
            panic!("not login");
        };
        (login.probes(), used)
    }

    #[test]
    fn login_old_and_new_spellings_resolve_last_wins() {
        assert!(!login_probe(&["--verify", "--no-probe"]).0);
        assert!(login_probe(&["--no-probe", "--verify"]).0);
        assert!(login_probe(&["--no-verify", "--probe"]).0);
        assert!(!login_probe(&["--probe", "--no-verify"]).0);
        assert!(!login_probe(&["--no-verify"]).0);
        assert_eq!(login_probe(&["--no-verify"]).1, ["deprecated_no-verify"]);
        assert_eq!(login_probe(&["--verify"]).1, ["deprecated_verify"]);
        assert!(login_probe(&["--no-probe"]).1.is_empty());
    }

    /// clap drops an overridden argument from the matches, so the typed old spelling must still be reported.
    #[test]
    fn an_old_spelling_overridden_by_a_later_flag_is_still_reported() {
        assert_eq!(login_probe(&["--no-verify", "--probe"]).1, ["deprecated_no-verify"]);
        assert_eq!(login_probe(&["--verify", "--no-probe"]).1, ["deprecated_verify"]);
        assert_eq!(
            login_probe(&["--no-verify", "--verify"]).1,
            ["deprecated_verify", "deprecated_no-verify"]
        );
    }

    /// A table row plus a command whose `login` and `lock` leaves both carry that row's hidden argument.
    fn row_and_command() -> ([RenamedFlag; 1], Command) {
        let row = renamed_flag!(Login, Long("no-verify") => Long("no-probe"));
        let hidden = || {
            Arg::new(row.arg_id())
                .long("no-verify")
                .hide(true)
                .action(ArgAction::SetTrue)
        };
        let command = Command::new("ocx")
            .subcommand(Command::new("login").arg(hidden()))
            .subcommand(Command::new("lock").arg(hidden()))
            .subcommand(Command::new("clean"));
        ([row], command)
    }

    /// A row on a command two levels deep, beside a command that carries the same hidden argument one level deep.
    fn nested_row_and_command() -> ([RenamedFlag; 1], Command) {
        let row = renamed_flag!(ConfigPush, Long("no-verify") => Long("no-probe"));
        let hidden = || {
            Arg::new(row.arg_id())
                .long("no-verify")
                .hide(true)
                .action(ArgAction::SetTrue)
        };
        let command = Command::new("ocx")
            .subcommand(Command::new("config").subcommand(Command::new("push").arg(hidden())))
            .subcommand(Command::new("push").arg(hidden()));
        ([row], command)
    }

    fn used_nested(argv: &[&str]) -> Vec<&'static str> {
        let (rows, command) = nested_row_and_command();
        let matches = command.try_get_matches_from(argv).expect("test argv parses");
        renamed_flags_in(&rows, &matches, &os(argv))
            .iter()
            .map(RenamedFlag::arg_id)
            .collect()
    }

    #[test]
    fn a_flag_typed_on_a_command_two_levels_deep_is_reported_only_on_that_path() {
        assert_eq!(
            used_nested(&["ocx", "config", "push", "--no-verify"]),
            ["deprecated_no-verify"]
        );
        assert!(used_nested(&["ocx", "push", "--no-verify"]).is_empty());
    }

    fn used(argv: &[&str]) -> Vec<&'static str> {
        let (rows, command) = row_and_command();
        let matches = command.try_get_matches_from(argv).expect("test argv parses");
        renamed_flags_in(&rows, &matches, &os(argv))
            .iter()
            .map(RenamedFlag::arg_id)
            .collect()
    }

    #[test]
    fn a_flag_typed_on_the_command_line_is_reported() {
        assert_eq!(used(&["ocx", "login", "--no-verify"]), ["deprecated_no-verify"]);
    }

    #[test]
    fn a_flag_left_at_its_default_is_not_reported() {
        assert!(used(&["ocx", "login"]).is_empty());
    }

    #[test]
    fn a_flag_typed_on_another_command_path_is_not_reported() {
        assert!(used(&["ocx", "lock", "--no-verify"]).is_empty());
    }

    #[test]
    fn a_leaf_without_the_hidden_argument_is_not_reported_and_does_not_panic() {
        let row = renamed_flag!(Clean, Long("no-verify") => Long("no-probe"));
        let (_, command) = row_and_command();
        let matches = command.try_get_matches_from(["ocx", "clean"]).expect("parses");
        assert!(renamed_flags_in(&[row], &matches, &os(&["ocx", "clean"])).is_empty());
    }

    #[test]
    fn warn_writes_one_notice_per_flag_typed_the_old_way_and_nothing_otherwise() {
        let (rows, command) = row_and_command();
        let typed = command
            .clone()
            .try_get_matches_from(["ocx", "login", "--no-verify"])
            .expect("parses");
        let mut out = Vec::new();
        warn_in(&rows, &typed, &os(&["ocx", "login", "--no-verify"]), &mut out);
        assert_eq!(
            String::from_utf8(out).expect("notice is UTF-8"),
            format!("{}\n", rows[0].notice())
        );

        let untyped = command.try_get_matches_from(["ocx", "login"]).expect("parses");
        let mut out = Vec::new();
        warn_in(&rows, &untyped, &os(&["ocx", "login"]), &mut out);
        assert!(out.is_empty());
    }
}
