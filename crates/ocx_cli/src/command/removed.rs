// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Tombstones: command and flag spellings that no longer exist, each refused with the spelling that
//! replaces it. The table is empty until a release removes a spelling.

use std::ffi::OsString;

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

/// Every removed spelling; empty until one is removed.
pub static REMOVED: &[Tombstone] = &[];

/// The tombstone `argv` (program name first) runs into, if any.
#[must_use]
pub fn find(argv: &[OsString]) -> Option<&'static Tombstone> {
    let _ = argv;
    None
}

impl Tombstone {
    /// The removed spelling as typed: `ocx run`, or `--flag` for a flag.
    #[must_use]
    pub fn old(&self) -> String {
        match self.spelling {
            Removed::Command { parent, name } => {
                let words: Vec<&str> = parent.iter().copied().chain([name]).collect();
                format!("ocx {}", words.join(" "))
            }
            Removed::Flag { old, .. } => old.to_string(),
        }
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

    use super::{REMOVED, Removed, Tombstone, find};
    use crate::command::deprecated::Spelling;
    use crate::command::leaf::Leaf;

    fn argv(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn find_matches_nothing_while_the_table_is_empty() {
        assert!(REMOVED.is_empty());
        for words in [
            &["ocx", "run", "x"][..],
            &["ocx", "package", "push", "-c", "x"],
            &["ocx"],
        ] {
            assert!(find(&argv(words)).is_none(), "{words:?}");
        }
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
            replacement: "ocx package description pull",
        };
        assert_eq!(command.old(), "ocx package info");
        assert_eq!(command.help(), "use ocx package description pull");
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
