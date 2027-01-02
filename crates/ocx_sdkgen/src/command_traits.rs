// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Which commands a blind retry is unsafe for. `cli.json` does not say, so the generator owns the table: every
//! command is listed once, as [`MUTATING`] or [`RETRYABLE`], and a test holds both lists to the command paths of
//! the golden, so a new upstream command fails it until someone classifies it.
//!
//! Mutating: a repeat after a failure that may have had an effect can leave another state or a second external
//! effect (registry, index or forge writes, credentials, configuration, consent, signing, deletion, self-update,
//! files created where the caller says). Retryable: only reads, fills the store and index cache, or runs a
//! manifest and lock transaction that a rerun completes (`add`, `lock`, `update`, `upgrade`). In doubt: mutating.

/// Commands whose repeat is unsafe, by their words below `ocx`, sorted.
pub const MUTATING: &[&str] = &[
    "cache prune",
    "clean",
    "config history undo",
    "config push",
    "config setup",
    "config update",
    "config upgrade",
    "direnv init",
    "export",
    "import",
    "index regenerate",
    "index sign",
    "init",
    "login",
    "logout",
    "package announce",
    "package attest",
    "package cascade repair",
    "package claim",
    "package copy",
    "package create",
    "package description push",
    "package deselect",
    "package export",
    "package import",
    "package prune",
    "package push",
    "package select",
    "package sign",
    "package uninstall",
    "package vendor",
    "patch freeze",
    "patch push",
    "patch sync",
    "remove",
    "self setup",
    "self update",
    "shell allow",
    "shell revoke",
    "vendor",
];

/// Commands a retry after a transient failure cannot harm, by their words below `ocx`, sorted. The commands that
/// hand stdio to a child program (`exec`, `shell`, ...) are listed here too: the runtime never retries them anyway.
pub const RETRYABLE: &[&str] = &[
    "about",
    "add",
    "config test",
    "config why",
    "direnv export",
    "env",
    "exec",
    "index catalog",
    "index list",
    "index sync",
    "index update",
    "inspect",
    "launcher exec",
    "launcher shim",
    "lock",
    "package cascade check",
    "package deps",
    "package description pull",
    "package env",
    "package exec",
    "package inspect",
    "package install",
    "package pull",
    "package receipt",
    "package sbom",
    "package test",
    "package verify",
    "package which",
    "patch test",
    "patch why",
    "pull",
    "self activate",
    "shell",
    "shell completion",
    "shell state",
    "status",
    "update",
    "upgrade",
    "version",
];

/// Whether `command` (its words, space-separated) is classified mutating.
pub fn is_mutating(command: &str) -> bool {
    MUTATING.contains(&command)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::ir;

    fn published() -> BTreeSet<String> {
        let ir = ir::load(&ir::tests::documents()).expect("the goldens load");
        ir.commands.iter().map(|command| command.path.join(" ")).collect()
    }

    #[test]
    fn every_entry_names_a_published_command() {
        let published = published();
        for entry in MUTATING.iter().chain(RETRYABLE) {
            assert!(published.contains(*entry), "`{entry}` is not a command of cli.json");
        }
    }

    #[test]
    fn every_published_command_is_classified_exactly_once() {
        let mutating: BTreeSet<&str> = MUTATING.iter().copied().collect();
        let retryable: BTreeSet<&str> = RETRYABLE.iter().copied().collect();
        assert_eq!(mutating.len(), MUTATING.len(), "a duplicate in MUTATING");
        assert_eq!(retryable.len(), RETRYABLE.len(), "a duplicate in RETRYABLE");
        for command in published() {
            let classes =
                usize::from(mutating.contains(command.as_str())) + usize::from(retryable.contains(command.as_str()));
            assert_eq!(
                classes, 1,
                "`{command}` must be listed in exactly one of MUTATING and RETRYABLE (crates/ocx_sdkgen/src/command_traits.rs)"
            );
        }
    }

    #[test]
    fn both_lists_are_sorted() {
        for list in [MUTATING, RETRYABLE] {
            assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "{list:?}");
        }
    }

    #[test]
    fn push_and_login_are_mutating_and_exec_is_not() {
        assert!(is_mutating("package push") && is_mutating("login"));
        assert!(!is_mutating("exec") && !is_mutating("pull"));
    }
}
