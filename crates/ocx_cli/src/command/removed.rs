// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Tombstones: command and flag spellings that no longer exist, each refused with the spelling that
//! replaces it.

use std::ffi::OsString;

use clap::CommandFactory;

use crate::app::Cli;

use super::deprecated::Spelling;
use super::leaf::Leaf;

/// What was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// A command: `parent` words, then its `name`.
    Command {
        parent: &'static [&'static str],
        name: &'static str,
    },
    /// A flag of the command `path` names.
    Flag { path: Leaf, old: Spelling },
}

/// One removed spelling, the release that removed it and what to type instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tombstone {
    pub spelling: Removed,
    pub release: ocx_env::Release,
    pub replacement: &'static str,
}

/// Every removed spelling. Permanent: a row stays at least two releases.
pub static REMOVED: &[Tombstone] = &[
    // The second build takes `run` and `index catalog --tags` again.
    #[cfg(not(feature = "__next"))]
    command("run", &[], "'exec'"),
    command("describe", &["package"], "'package description push'"),
    command("info", &["package"], "'package description pull'"),
    command(
        "publish",
        &["patch"],
        "'patch push --legacy <--global|--base <BASE-ID>> <FILE>'",
    ),
    flag(Leaf::ConfigPush, Spelling::Short('c'), "--cascade"),
    flag(Leaf::PackageCopy, Spelling::Short('c'), "--cascade"),
    flag(Leaf::PackagePush, Spelling::Short('c'), "--cascade"),
    flag(Leaf::PackageCreate, Spelling::Short('l'), "--compression-level"),
    #[cfg(not(feature = "__next"))]
    flag(Leaf::IndexCatalog, Spelling::Long("tags"), "--with-tags"),
    flag(Leaf::PackageCopy, Spelling::Long("description"), "--with-description"),
    flag(Leaf::PackageAnnounce, Spelling::Long("out"), "--output"),
    flag(Leaf::PackageClaim, Spelling::Long("out"), "--output"),
    flag(
        Leaf::PackageAnnounce,
        Spelling::Long("package"),
        "the <PACKAGE> positional",
    ),
    flag(
        Leaf::PatchTest,
        Spelling::Long("descriptor"),
        "'patch test --legacy --base <BASE-ID> <FILE>'",
    ),
];

const REMOVED_IN: ocx_env::Release = ocx_env::Release {
    major: 0,
    minor: 7,
    patch: 0,
};

const fn command(name: &'static str, parent: &'static [&'static str], replacement: &'static str) -> Tombstone {
    Tombstone {
        spelling: Removed::Command { parent, name },
        release: REMOVED_IN,
        replacement,
    }
}

const fn flag(path: Leaf, old: Spelling, replacement: &'static str) -> Tombstone {
    Tombstone {
        spelling: Removed::Flag { path, old },
        release: REMOVED_IN,
        replacement,
    }
}

/// The tombstone `argv` (program name first) runs into, if any.
///
/// Walks the clap tree like clap does: a value of an option is skipped, a word that names a subcommand
/// descends, and the first other word below a command group is the only candidate for a removed
/// command. Words after `--` belong to a child and are never read.
#[must_use]
pub fn find(argv: &[OsString]) -> Option<&'static Tombstone> {
    let words: Vec<&str> = argv.iter().skip(1).map_while(|word| word.to_str()).collect();
    // Runs on every invocation: skip the clap tree unless a word could be a removed spelling.
    if !words
        .iter()
        .take_while(|word| **word != "--")
        .any(|word| REMOVED.iter().any(|row| row.is_spelled_by(word)))
    {
        return None;
    }
    let root = Cli::command();
    let mut chain = vec![&root];
    let mut path: Vec<&str> = Vec::new();
    let mut rest = words.iter().copied();
    while let Some(word) = rest.next() {
        if word == "--" {
            return None;
        }
        let node = *chain.last()?;
        if node.has_subcommands() {
            if let Some(long) = word.strip_prefix("--") {
                // A value option swallows the next word; `--x=v` carries its own.
                if !long.contains('=') && takes_value(&chain, |arg| arg.get_long() == Some(long)) {
                    rest.next();
                }
            } else if let Some(shorts) = word.strip_prefix('-') {
                let mut letters = shorts.chars();
                if let (Some(letter), None) = (letters.next(), letters.next())
                    && takes_value(&chain, |arg| arg.get_short() == Some(letter))
                {
                    rest.next();
                }
            } else if let Some(sub) = node.find_subcommand(word) {
                path.push(word);
                chain.push(sub);
            } else {
                return REMOVED.iter().find(|row| {
                    matches!(row.spelling, Removed::Command { parent, name } if parent == path.as_slice() && name == word)
                });
            }
            continue;
        }
        // A leaf: only the removed flags of this command remain to look for.
        if let Some(row) = REMOVED
            .iter()
            .find(|row| row.is_flag_of(&path) && row.is_spelled_by(word))
        {
            return Some(row);
        }
        if word.starts_with('-') && !word.contains('=') && takes_value(&chain, |arg| arg_named(arg, word)) {
            rest.next();
        }
    }
    None
}

fn arg_named(arg: &clap::Arg, word: &str) -> bool {
    match word.strip_prefix("--") {
        Some(long) => arg.get_long() == Some(long),
        None => word.strip_prefix('-').and_then(|s| s.chars().next()) == arg.get_short(),
    }
}

/// Whether a live option matching `is` takes a value, on the command or an ancestor it inherits from.
fn takes_value(chain: &[&clap::Command], is: impl Fn(&clap::Arg) -> bool) -> bool {
    chain
        .iter()
        .flat_map(|node| node.get_arguments())
        .any(|arg| is(arg) && arg.get_action().takes_values())
}

impl Tombstone {
    /// The removed spelling as typed: `'run'` for a command, `--flag` for a flag.
    #[must_use]
    pub fn old(&self) -> String {
        match self.spelling {
            Removed::Command { parent, name } => {
                let words: Vec<&str> = parent.iter().copied().chain([name]).collect();
                format!("'{}'", words.join(" "))
            }
            Removed::Flag { old, .. } => old.to_string(),
        }
    }

    /// The two stderr lines, `error:` then `help:`; every part is static text.
    #[must_use]
    pub fn refusal_text(&self) -> String {
        format!(
            "error: {} was removed in {}\n{}\n",
            self.old(),
            self.release,
            self.help_line()
        )
    }

    fn help_line(&self) -> String {
        format!("help: {}", self.help())
    }

    /// Whether the word `word` is this row's spelling: a command name, or a flag with or without `=value`.
    fn is_spelled_by(&self, word: &str) -> bool {
        match self.spelling {
            Removed::Command { name, .. } => word == name,
            Removed::Flag { old, .. } => {
                let flag = old.to_string();
                word == flag || word.strip_prefix(&flag).is_some_and(|tail| tail.starts_with('='))
            }
        }
    }

    fn is_flag_of(&self, path: &[&str]) -> bool {
        matches!(self.spelling, Removed::Flag { path: leaf, .. } if leaf.path() == path)
    }

    /// The one-line pointer to the replacement.
    #[must_use]
    pub fn help(&self) -> String {
        format!("use {}", self.replacement)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{Removed, Tombstone, find};
    use crate::command::deprecated::Spelling;
    use crate::command::leaf::Leaf;

    fn argv(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn find_matches_every_removed_spelling() {
        let cases: [(&[&str], &str, &str); 14] = [
            (&["ocx", "run", "--", "true"], "'run'", "use 'exec'"),
            (
                &["ocx", "package", "describe", "acme/widget"],
                "'package describe'",
                "use 'package description push'",
            ),
            (
                &["ocx", "package", "info", "acme/widget"],
                "'package info'",
                "use 'package description pull'",
            ),
            (
                &["ocx", "patch", "publish", "--descriptor", "d.json", "--global"],
                "'patch publish'",
                "use 'patch push --legacy <--global|--base <BASE-ID>> <FILE>'",
            ),
            (&["ocx", "config", "push", "-c", "r.example/a:1"], "-c", "use --cascade"),
            (&["ocx", "package", "copy", "-c", "a", "b"], "-c", "use --cascade"),
            (
                &["ocx", "package", "push", "-c", "-i", "r.example/a:1", "a.tar.xz"],
                "-c",
                "use --cascade",
            ),
            (
                &["ocx", "package", "create", "-l", "9", "dir"],
                "-l",
                "use --compression-level",
            ),
            (&["ocx", "index", "catalog", "--tags"], "--tags", "use --with-tags"),
            (
                &["ocx", "package", "copy", "--description", "a", "b"],
                "--description",
                "use --with-description",
            ),
            (
                &["ocx", "package", "announce", "--out=x", "acme/widget"],
                "--out",
                "use --output",
            ),
            (&["ocx", "package", "claim", "--out", "x", "p"], "--out", "use --output"),
            (
                &["ocx", "package", "announce", "--package", "acme/widget"],
                "--package",
                "use the <PACKAGE> positional",
            ),
            (
                &["ocx", "patch", "test", "--descriptor", "d.json", "cmake:1.0"],
                "--descriptor",
                "use 'patch test --legacy --base <BASE-ID> <FILE>'",
            ),
        ];
        for (words, old, help) in cases {
            let found = find(&argv(words)).unwrap_or_else(|| panic!("no tombstone for {words:?}"));
            assert_eq!((found.old().as_str(), found.help().as_str()), (old, help), "{words:?}");
        }
    }

    #[test]
    fn find_never_refuses_a_live_spelling() {
        for words in [
            &["ocx", "--config", "run", "about"][..],
            &["ocx", "exec", "--", "run"],
            &["ocx", "exec", "run"],
            &["ocx", "help", "run"],
            &["ocx", "package", "push", "--tags"],
            &["ocx", "package", "announce", "--tags", "1", "acme/widget"],
            &["ocx", "index", "catalog", "--with-tags"],
            &["ocx", "package", "push", "--", "-c"],
            &["ocx"],
        ] {
            assert!(find(&argv(words)).is_none(), "{words:?}");
        }
    }

    #[test]
    fn refusal_text_is_two_lines() {
        let found = find(&argv(&["ocx", "run", "x"])).expect("run is removed");
        assert_eq!(
            found.refusal_text(),
            "error: 'run' was removed in 0.7.0\nhelp: use 'exec'\n"
        );
    }

    #[test]
    fn old_and_help_render_the_spelling_and_its_replacement() {
        let command = Tombstone {
            spelling: Removed::Command {
                parent: &["package"],
                name: "info",
            },
            release: ocx_env::Release {
                major: 1,
                minor: 0,
                patch: 0,
            },
            replacement: "'package description pull'",
        };
        assert_eq!(command.old(), "'package info'");
        assert_eq!(command.help(), "use 'package description pull'");
        let flag = Tombstone {
            spelling: Removed::Flag {
                path: Leaf::About,
                old: Spelling::Long("x"),
            },
            ..command
        };
        assert_eq!(flag.old(), "--x");
    }
}
