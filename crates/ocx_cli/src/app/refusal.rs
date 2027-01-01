// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

use clap::Parser as _;
use ocx_config::terminal::escape_for_terminal;
use ocx_package_manager::launch::handover::{Marker, MarkerRead, MarkerState};

use super::use_version::choose::{blocking, manifest_path, same_file};
use super::{Cli, json_requested, pre_read};
use crate::command;

const HINT: &str = "help: write --use-version directly after ocx";

/// What follows this process's usage error on stderr; [`super::finish`] prints it after the error.
static AFTER_USAGE_ERROR: OnceLock<String> = OnceLock::new();

pub(super) fn print_after_usage_error() {
    if let Some(line) = AFTER_USAGE_ERROR.get() {
        eprintln!("{line}");
    }
}

/// Keeps the line that follows `result`, when it is a usage error this ocx reports as text: why another
/// version than the installed one runs here, or where `--use-version` has to stand.
///
/// `typed` is the whole command line, program name first; `marker` is what a starting ocx left.
pub(super) async fn explain_usage_error(typed: &[OsString], marker: Option<&OsStr>, result: &anyhow::Result<ExitCode>) {
    let usage = ocx_exit::ExitCode::UsageError;
    if matches!(result, Ok(code) if *code != usage.into()) {
        return;
    }
    let arguments = pre_read::without_use_version(typed.get(1..).unwrap_or_default());
    let argv: Vec<OsString> = typed.iter().take(1).cloned().chain(arguments).collect();
    let refused = match result {
        Ok(_) => !returns_a_tool_code(&argv),
        Err(error) => crate::exit::classify_error(error.as_ref()) == usage,
    };
    if !refused || json_requested(&argv) {
        return;
    }
    let started_by = match MarkerRead::parse(marker) {
        // Some ocx started this one; which one, and why, cannot be told.
        MarkerRead::Unreadable => return,
        MarkerRead::Absent => None,
        // A marker for another file leaked through an ocx that does not know it.
        MarkerRead::Marker(marker) => names_this_file(&marker).await.then_some(marker),
    };
    let line = match started_by {
        // Without a choice, or in this state, the started ocx is the installed one.
        Some(marker) if marker.state != MarkerState::Installed && marker.choice.is_some() => note(&argv, &marker).await,
        _ => has_use_version(&argv).then(|| HINT.to_owned()),
    };
    if let Some(line) = line {
        // Set once: a process has one command line.
        let _ = AFTER_USAGE_ERROR.set(line);
    }
}

/// Whether the 64 that `argv` ends with is the code of a program it ran. Only these commands hand a
/// child's code back; every other one replaces this process to run a tool, or never returns.
fn returns_a_tool_code(argv: &[OsString]) -> bool {
    use command::leaf::Leaf;
    // Ahead of the parse: a removed spelling would read as a plugin.
    command::removed::find(argv).is_none()
        && Cli::try_parse_from(argv).is_ok_and(|cli| {
            cli.context.refuse_frozen_with_remote().is_ok()
                && cli.command.is_some_and(|command| {
                    matches!(command, command::Command::External(_))
                        || matches!(
                            command.leaf(),
                            Some(Leaf::PackageExec | Leaf::PackageTest | Leaf::PatchTest)
                        )
                })
        })
}

async fn names_this_file(marker: &Marker) -> bool {
    let program = marker.program.clone();
    blocking(move || {
        // An own file that cannot be examined counts as named, as for the choice itself.
        std::env::current_exe()
            .and_then(dunce::canonicalize)
            .map_or(true, |own| same_file(&own, Path::new(&program)))
    })
    .await
}

/// The line that names both versions, for a started ocx.
async fn note(argv: &[OsString], marker: &Marker) -> Option<String> {
    let reason = match marker.state {
        // The starter sets the variable for the option too, so a started ocx cannot tell the two apart.
        MarkerState::Call => "--use-version or OCX_USE_VERSION".to_owned(),
        MarkerState::Locked | MarkerState::Resolved => {
            let read = pre_read::pre_read(argv.get(1..)?).ok()?;
            let manifest = manifest_path(read.project.as_deref()).await?;
            let file = if marker.state == MarkerState::Locked {
                ocx_project::lock::lock_path_for(&manifest)
            } else {
                manifest
            };
            escape_for_terminal(&file.to_string_lossy()).into_owned()
        }
        MarkerState::Installed => return None,
    };
    Some(format!(
        "note: OCX {} runs here because of {reason}; the installed OCX is {}",
        crate::app::version(),
        marker.starter,
    ))
}

/// `argv` has lost the options ahead of the command word, so one that is left stands after it.
fn has_use_version(argv: &[OsString]) -> bool {
    argv.iter().skip(1).take_while(|word| *word != "--").any(|word| {
        let word = word.as_encoded_bytes();
        word == b"--use-version" || word.starts_with(b"--use-version=")
    })
}

/// A refusal the CLI decides itself, before or around any library call; each carries its message.
///
/// Return this, not `eprintln!` + `Ok(ExitCode::…)`, so the message flows through [`super::finish`].
#[derive(Debug, thiserror::Error, ocx_exit::Classify)]
pub enum CliRefusal {
    /// clap rejected the command line; only the `--format json` document path builds this.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "invalid_command_line",
        summary = "The command line names an unknown flag or nested subcommand, or a missing or malformed argument"
    )]
    InvalidCommandLine(String),

    /// Raw publisher-authored bytes bound for a terminal (CWE-150).
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "terminal_output_refused",
        summary = "Unsanitized document bytes were bound for a terminal; redirect to a file or a pipe"
    )]
    TerminalOutputRefused(String),

    /// `ocx shell allow` named the ocx home, which needs no consent.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "ocx_home_needs_no_consent",
        summary = "The OCX home is always active and takes no consent stamp"
    )]
    OcxHomeNeedsNoConsent(String),

    /// An empty `--group` segment.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "empty_group_filter",
        summary = "A group filter names an empty group"
    )]
    EmptyGroupFilter(String),

    /// A `--group` names an undeclared group.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "unknown_group",
        summary = "A group filter names a group ocx.toml does not declare"
    )]
    UnknownGroup(String),

    /// A named binding is declared in no group the selection covers.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "binding_not_selected",
        summary = "The named binding is declared in no selected group"
    )]
    BindingNotSelected(String),

    /// A named tool is skipped on the target platform by its `platforms` list.
    #[error("{0}")]
    #[exit(
        ConfigError,
        slug = "tool_skipped_on_platform",
        summary = "A named tool's platforms list leaves the target platform out"
    )]
    ToolSkippedOnPlatform(String),

    /// A command that does not resolve while tools are skipped; same slug and summary as the library's own.
    #[error("{0}")]
    #[exit(
        DataError,
        slug = "command_not_found",
        summary = "The command does not resolve in the composed environment"
    )]
    CommandNotFoundWithSkipped(String),

    /// The predecessor `ocx.lock` a project verb rewrites is absent.
    #[error("{0}")]
    #[exit(ConfigError, slug = "lock_missing", summary = "ocx.lock does not exist")]
    LockMissing(String),

    /// `ocx direnv init` would overwrite an `.envrc` without `--force`.
    #[error("{0}")]
    #[exit(
        ConfigError,
        slug = "envrc_exists",
        summary = "An .envrc already exists and --force was not given"
    )]
    EnvrcExists(String),

    /// `ocx index regenerate` named a registry that is not a published index source.
    #[error("{0}")]
    #[exit(
        ConfigError,
        slug = "index_source_not_published",
        summary = "The registry is not a published index source, so it has no catalog to regenerate"
    )]
    IndexSourceNotPublished(String),

    /// A discovery verb ran under `--frozen`.
    #[error("{0}")]
    #[exit(
        PolicyBlocked,
        slug = "frozen_refused",
        summary = "The verb discovers new digests, which frozen mode forbids"
    )]
    FrozenRefused(String),

    /// A credential helper's ocx was asked to run a helper that is not installed.
    #[error("{0}")]
    #[exit(
        PolicyBlocked,
        slug = "credential_helper_not_installed",
        summary = "The credential helper is not installed, and an OCX started by a credential helper never downloads"
    )]
    CredentialHelperNotInstalled(String),

    /// `ocx package create` extracted an archive to nothing.
    #[error("{0}")]
    #[exit(
        DataError,
        slug = "archive_extracted_no_entries",
        summary = "The archive extracted no entries"
    )]
    ArchiveExtractedNoEntries(String),

    /// `ocx package receipt` found no build receipt beside the bundle.
    #[error("{0}")]
    #[exit(
        NotFound,
        slug = "build_receipt_not_found",
        summary = "No build receipt exists beside the bundle"
    )]
    BuildReceiptNotFound(String),

    /// A forge write resolved no API credential.
    #[error("{0}")]
    #[exit(
        AuthError,
        slug = "forge_credential_missing",
        summary = "A forge write found no API credential to authenticate with"
    )]
    ForgeCredentialMissing(String),

    /// The command line spells a command or flag that was removed; the message names the replacement.
    #[error("{0}")]
    #[exit(
        UsageError,
        slug = "removed_spelling",
        summary = "The command or flag spelling was removed; the replacement is named"
    )]
    RemovedSpelling(String),
}

#[cfg(test)]
mod tests {
    use super::{CliRefusal, returns_a_tool_code};

    /// The 64 of a tool gets no line; one that ocx answers itself does.
    #[test]
    fn only_a_command_that_hands_a_code_back_returns_a_tools_code() {
        let argv = |line: &str| -> Vec<std::ffi::OsString> {
            std::iter::once("ocx").chain(line.split(' ')).map(Into::into).collect()
        };
        for line in [
            "package exec --rm cmake:3 -- true",
            "package test --identifier cmake:3 bundle.tar.xz -- true",
            "patch test --base cmake:3 r.toml",
            "some-plugin --flag",
        ] {
            assert!(returns_a_tool_code(&argv(line)), "{line}");
        }
        for line in [
            "about",
            "about --no-such-option",
            "package",
            "pull",
            "--frozen package exec --remote cmake:3 -- true",
        ] {
            assert!(!returns_a_tool_code(&argv(line)), "{line}");
        }
    }

    #[test]
    fn removed_spelling_exits_64_under_its_slug() {
        let error = CliRefusal::RemovedSpelling("x".into());
        crate::exit::tests::assert_detail(&error, "removed_spelling");
        assert_eq!(crate::exit::classify_error(&error), ocx_exit::ExitCode::UsageError);
    }
}
