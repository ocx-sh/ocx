// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Git-style plugin dispatch: `ocx <name> args` runs `ocx-<name> args` from PATH, before
//! `Context::try_init`. See `.claude/artifacts/adr_cli_plugin_pattern.md`.
//!
//! Plugins inherit the parent env like cargo/git plugins, through the one child-environment
//! projection in `Layer` mode with nothing composed. The dispatching parent's narrowing and root
//! flags travel in `__OCX_ENV_STATE`, not as public `OCX_*` variables, so a plugin's own `ocx`
//! child honours them. `ocx exec` and `ocx package exec` run with a composed env of their own.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::ExitCode;

use crate::error::UsageError;
use clap::CommandFactory as _;

use crate::tracing_init::LogSettings;
use ocx_config::exec_state::{Inherited, Owner, Selection, WriteMode};
use ocx_package_manager::exec_env::{ChildOcx, ExecMode, Spawn, project};

use crate::app::context_options::ContextOptions;
use crate::app::use_version::Running;
use crate::app::use_version::choose::OcxFiles;

/// Runs the plugin for `Command::External(argv)`, `argv[0]` being the unrecognized
/// subcommand name. On Unix the plugin replaces this process, so this returns only on failure;
/// elsewhere it returns the plugin's exit status.
pub async fn dispatch(argv: Vec<OsString>, opts: &ContextOptions, running: &Running) -> anyhow::Result<ExitCode> {
    // This path skips `Context::try_init`'s logging setup; without it `app::finish` logs returned errors nowhere.
    LogSettings::default()
        .with_console_level(opts.log_level)
        .with_stderr_color(opts.color.config().stderr)
        .init()
        .ok();

    let argv = rewrite_help_invocation(argv);

    // An empty argv must be a usage error, never a panic.
    let Some(name) = argv.first() else {
        return Err(UsageError::new("no subcommand name provided").into());
    };

    // `disable_help_subcommand` routes bare `ocx help` here; print top-level help, never look up `ocx-help`.
    if argv.len() == 1 && name == "help" {
        crate::app::command().print_help()?;
        // clap's print_help() omits trailing newline
        println!();
        return Ok(ExitCode::SUCCESS);
    }

    // `ocx help <built-in>` prints clap help, not an install hint for a missing `ocx-<built-in>`.
    let name_str = name.to_string_lossy();
    if argv.get(1).map(|a| a == "--help").unwrap_or(false)
        && let Some(mut sub) = builtin_help(&name_str)
    {
        sub.print_help()?;
        // clap's print_help() omits trailing newline
        println!();
        return Ok(ExitCode::SUCCESS);
    }

    // A separator makes `which` resolve the name against the working directory and skip `PATH` entirely.
    if let Some(refusal) = unusable_name_message(&name_str) {
        return Err(UsageError::new(refusal).into());
    }

    let bin_name = format!("ocx-{name_str}");
    // A relative or empty `PATH` entry would run a planted `ocx-<name>` from the working directory
    // (ARGS-CMD-23), so only absolute entries are searched; no absolute entry means not found.
    let binary = tokio::task::spawn_blocking(move || {
        let search = absolute_search_path(&ocx_env::PATH.get_raw()?)?;
        let cwd = std::env::current_dir().unwrap_or_default();
        which::which_in(bin_name, Some(search), cwd).ok()
    })
    .await?
    .ok_or_else(|| UsageError::new(unknown_subcommand_message(&name_str)))?;

    // Plugin dispatch runs before `Context`, so the pin is resolved here: once, off the async threads.
    let pin = tokio::task::spawn_blocking(plugin_binary_pin).await?;

    // A plugin needs no home to run; without one its children learn nothing about the choice of ocx.
    let ocx_files = match ocx_config::home::default_ocx_root() {
        Some(home) => {
            let file_structure = ocx_store::file_structure::FileStructure::with_root(home);
            OcxFiles::locate(&file_structure, std::env::current_exe().ok().as_deref()).await
        }
        None => OcxFiles::default(),
    };

    let mut cmd = build_plugin_command(&binary, &argv, opts, pin.as_deref(), ocx_files.child_ocx(running))?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;

        // Not a child: a signal sent to ocx alone would end ocx and leave the plugin running.
        #[expect(
            clippy::disallowed_methods,
            reason = "a plugin is an ocx extension, not a package tool: nothing to record, nothing to clean up"
        )]
        let error = cmd.as_std_mut().exec();
        Err(error.into())
    }
    #[cfg(not(unix))]
    {
        let status = cmd.status().await?;
        Ok(ocx_util::child_process::propagate_exit_code(status))
    }
}

/// The built-in command `name`, from the tagged tree `ocx help <name>` prints; `None` when no built-in has it.
fn builtin_help(name: &str) -> Option<clap::Command> {
    crate::app::command().find_subcommand(name).cloned()
}

/// The `OCX_BINARY_PIN` for the plugin's children, from the home this process resolves.
///
/// A plugin needs no home to run, so an unresolvable one pins nothing instead of failing the dispatch.
fn plugin_binary_pin() -> Option<std::path::PathBuf> {
    let file_structure =
        ocx_config::home::default_ocx_root().map(ocx_store::file_structure::FileStructure::with_root)?;
    let running = std::env::current_exe()
        .inspect_err(|e| log::warn!("could not resolve current exe: {e}"))
        .ok();
    ocx_package_manager::launcher::binary_pin_value(&file_structure, running.as_deref())
}

/// `path` reduced to its absolute entries, re-joined; `None` when none is left.
fn absolute_search_path(path: &OsStr) -> Option<OsString> {
    let kept: Vec<_> = std::env::split_paths(path).filter(|p| p.is_absolute()).collect();
    if kept.is_empty() {
        return None;
    }
    std::env::join_paths(kept).ok()
}

/// The visible built-in nearest to `name` (OSA distance 2 at most, first declared wins a tie).
fn nearest_builtin(name: &str) -> Option<String> {
    let command = crate::app::Cli::command();
    command
        .get_subcommands()
        .filter(|c| !c.is_hide_set())
        .map(|c| (strsim::osa_distance(name, c.get_name()), c.get_name()))
        .filter(|(distance, _)| *distance <= 2)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, builtin)| builtin.to_owned())
}

/// Why `name` cannot be a plugin name at all, when it cannot; the install hint would name a plugin that cannot exist.
fn unusable_name_message(name: &str) -> Option<String> {
    if name.is_empty() {
        Some("subcommand name must not be empty".to_owned())
    } else if name == "." || name == ".." {
        Some(format!("subcommand name '{name}' names a directory, not a plugin"))
    } else if name.contains(std::path::is_separator) {
        Some(format!("subcommand name '{name}' must not contain a path separator"))
    } else {
        None
    }
}

/// The not-found message: the nearest built-in, when one is close, ahead of the plugin install hint.
fn unknown_subcommand_message(name: &str) -> String {
    let hint = unknown_subcommand_hint(name);
    let Some(builtin) = nearest_builtin(name) else {
        return hint;
    };
    let prefix = format!("unknown subcommand '{name}';");
    match hint.strip_prefix(&prefix) {
        Some(rest) => format!("{prefix} did you mean '{builtin}'?{rest}"),
        None => hint,
    }
}

/// The hint shown when `ocx <name>` matches no built-in and no `ocx-<name>` binary is on PATH.
fn unknown_subcommand_hint(name: &str) -> String {
    format!(
        "unknown subcommand '{name}'; if `ocx-{name}` is an official OCX plugin, \
         install it with `ocx --global add ocx.sh/ocx/{name}`, otherwise put an \
         `ocx-{name}` binary on your PATH"
    )
}

/// Rewrites `[help, X]` to `[X, --help]`, so `ocx help foo` runs `ocx-foo --help`, not `ocx-help foo`.
fn rewrite_help_invocation(argv: Vec<OsString>) -> Vec<OsString> {
    if argv.len() == 2 && argv[0] == "help" {
        vec![argv[1].clone(), OsString::from("--help")]
    } else {
        argv
    }
}

/// Builds the plugin command: the user args after the subcommand name (git style, not cargo's
/// re-passed name), the ambient environment including the caller's credential variables, and the
/// execution state the plugin's own `ocx` children inherit.
#[expect(
    clippy::disallowed_types,
    reason = "git-style `ocx-<name>` plugin dispatch; an ocx extension, not a resolved package tool or a recording frame"
)]
fn build_plugin_command(
    binary: &Path,
    argv: &[OsString],
    opts: &ContextOptions,
    pin: Option<&Path>,
    ocx: ChildOcx<'_>,
) -> anyhow::Result<tokio::process::Command> {
    let inherited = Inherited::from_process_env();
    let written = super::context::with_policy_inputs(&opts.root_flags(), false, &inherited, |inputs| {
        inputs.to_write(WriteMode::Inherit)
    })?;
    let child = project(
        &inherited,
        &Spawn {
            mode: ExecMode::Layer,
            written: &written,
            binary_pin: pin,
            composed: &[],
            composed_owner: Owner::Inherited,
            composed_scope: None,
            invocation: &[],
            replay_env: &[],
            launch_identities: &[],
            selection: Selection::FollowCwd,
            ocx,
        },
    );
    super::report_projection_warnings(&child.warnings);

    let mut cmd = tokio::process::Command::new(binary);
    // Re-passing the name (cargo style) makes a plain clap plugin reject it as an unknown subcommand.
    cmd.args(argv.get(1..).unwrap_or(&[]));
    // Clearing keeps the child to exactly the projected environment; the caller's credentials ride along by design.
    cmd.env_clear().envs(child.env);

    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::*;

    fn osvec(items: &[&str]) -> Vec<OsString> {
        items.iter().map(|s| OsString::from(*s)).collect()
    }

    fn opts() -> ContextOptions {
        ContextOptions::parse_from(["ocx"])
    }

    /// A plugin needs no home: with none resolvable the dispatch pins nothing and does not panic.
    #[test]
    fn plugin_dispatch_pins_nothing_when_no_home_resolves() {
        let env = ocx_env::overrides::lock();
        env.hermetic(std::env::temp_dir());
        env.remove(&ocx_env::OCX_HOME);
        env.remove(&ocx_env::__OCX_ENV_STATE);
        env.remove(&ocx_env::HOME);
        assert_eq!(
            ocx_config::home::default_ocx_root(),
            None,
            "the fixture resolves no home"
        );
        assert_eq!(plugin_binary_pin(), None);
    }

    /// Regression: git-style dispatch drops the subcommand name so the plugin
    /// receives only the user args. `ocx help mirror` rewrites to
    /// `["mirror", "--help"]`, which must reach `ocx-mirror` as `["--help"]`
    /// (i.e. `ocx-mirror --help`), NOT `ocx-mirror mirror --help` (cargo style),
    /// which clap rejects because `ocx-mirror` has no `mirror` subcommand.
    #[test]
    fn plugin_command_drops_subcommand_name() {
        let argv = osvec(&["mirror", "--help"]);
        let cmd = build_plugin_command(
            Path::new("/usr/bin/ocx-mirror"),
            &argv,
            &opts(),
            None,
            Default::default(),
        )
        .unwrap();
        let args: Vec<_> = cmd.as_std().get_args().collect();
        assert_eq!(args, vec![std::ffi::OsStr::new("--help")]);
    }

    /// `ocx mirror sync --exact-version` forwards every user arg after the name.
    #[test]
    fn plugin_command_forwards_user_args_after_name() {
        let argv = osvec(&["mirror", "sync", "--exact-version"]);
        let cmd = build_plugin_command(
            Path::new("/usr/bin/ocx-mirror"),
            &argv,
            &opts(),
            None,
            Default::default(),
        )
        .unwrap();
        let args: Vec<_> = cmd.as_std().get_args().collect();
        assert_eq!(
            args,
            vec![std::ffi::OsStr::new("sync"), std::ffi::OsStr::new("--exact-version")]
        );
    }

    /// Bare `ocx mirror` forwards zero args; the plugin then prints its own
    /// missing-subcommand help, identical to running `ocx-mirror` directly.
    #[test]
    fn plugin_command_bare_name_forwards_no_args() {
        let argv = osvec(&["mirror"]);
        let cmd = build_plugin_command(
            Path::new("/usr/bin/ocx-mirror"),
            &argv,
            &opts(),
            None,
            Default::default(),
        )
        .unwrap();
        assert_eq!(cmd.as_std().get_args().count(), 0);
    }

    /// A plugin is a binary the caller put on `PATH`: it inherits each credential variable the
    /// caller set, with the caller's value.
    #[test]
    fn plugin_command_inherits_credential_variables() {
        let env = ocx_env::overrides::lock();
        let credentials: Vec<&'static ocx_env::EnvVar> = ocx_env::all()
            .filter(|var| var.propagation == ocx_env::Propagation::Credential)
            .collect();
        assert!(
            !credentials.is_empty(),
            "an empty credential list would make the loop below vacuous"
        );
        for credential in &credentials {
            env.set(credential, "fixture-secret-value");
        }
        let argv = osvec(&["mirror"]);
        let cmd = build_plugin_command(
            Path::new("/usr/bin/ocx-mirror"),
            &argv,
            &opts(),
            None,
            Default::default(),
        )
        .unwrap();
        let carried: std::collections::HashMap<_, _> = cmd
            .as_std()
            .get_envs()
            .filter_map(|(key, value)| {
                Some((
                    key.to_string_lossy().into_owned(),
                    value?.to_string_lossy().into_owned(),
                ))
            })
            .collect();
        for credential in credentials {
            assert_eq!(
                carried.get(credential.name).map(String::as_str),
                Some("fixture-secret-value"),
                "{} does not reach the plugin",
                credential.name
            );
        }
    }

    /// Regression: the not-found hint uses the three-segment OCI registry form
    /// `ocx.sh/ocx/<name>`, never the `ocx-sh` GitHub org slug or the old wrong
    /// `ocx-sh/ocx-<name>` identifier.
    #[test]
    fn unknown_subcommand_hint_uses_registry_identifier() {
        let hint = unknown_subcommand_hint("mirror");
        assert!(hint.contains("ocx.sh/ocx/mirror"), "hint = {hint}");
        assert!(!hint.contains("ocx-sh"), "must not use github-org slug: {hint}");
    }

    /// A name that cannot be a plugin gets its own sentence, not the install hint.
    #[test]
    fn unusable_name_message_names_the_defect() {
        assert_eq!(
            unusable_name_message(""),
            Some("subcommand name must not be empty".to_owned())
        );
        assert_eq!(
            unusable_name_message(".."),
            Some("subcommand name '..' names a directory, not a plugin".to_owned())
        );
        assert_eq!(
            unusable_name_message("foo/bar"),
            Some("subcommand name 'foo/bar' must not contain a path separator".to_owned())
        );
        assert_eq!(unusable_name_message("foo"), None);
    }

    /// A near built-in is suggested; far names, and hidden subcommands, are not.
    #[test]
    fn nearest_builtin_suggests_close_visible_names_only() {
        assert_eq!(nearest_builtin("pul").as_deref(), Some("pull"));
        assert_eq!(nearest_builtin("exce").as_deref(), Some("exec"));
        assert_eq!(nearest_builtin("zzzzzzzz"), None);
        // osa distance 3 from `pull`.
        assert_eq!(nearest_builtin("pxxyll"), None);
        let hidden: Vec<String> = crate::app::Cli::command()
            .get_subcommands()
            .filter(|c| c.is_hide_set())
            .map(|c| c.get_name().to_owned())
            .collect();
        for name in hidden {
            assert_ne!(nearest_builtin(&name).as_deref(), Some(name.as_str()));
        }
    }

    /// The suggestion precedes the install hint.
    #[test]
    fn unknown_subcommand_message_puts_suggestion_before_hint() {
        let message = unknown_subcommand_message("pul");
        let suggestion = message.find("did you mean 'pull'?").expect("suggestion");
        assert!(
            suggestion < message.find("ocx --global add").expect("hint"),
            "{message}"
        );
        assert!(!unknown_subcommand_message("zzzzzzzz").contains("did you mean"));
    }

    /// Relative and empty `PATH` entries are dropped; an all-relative input yields `None`.
    #[test]
    fn absolute_search_path_drops_relative_and_empty_segments() {
        let a = std::env::temp_dir().join("a");
        let b = std::env::temp_dir().join("b");
        let input = std::env::join_paths([
            Path::new("rel"),
            Path::new(""),
            a.as_path(),
            Path::new("."),
            b.as_path(),
        ])
        .unwrap();
        let got = absolute_search_path(&input).expect("absolute entries remain");
        let entries: Vec<_> = std::env::split_paths(&got).collect();
        assert_eq!(entries, vec![a, b]);

        let relative = std::env::join_paths([Path::new("rel"), Path::new(""), Path::new(".")]).unwrap();
        assert_eq!(absolute_search_path(&relative), None);
    }

    /// `ocx help` and `ocx help <command>` print the same tagged help as `--help`.
    #[test]
    fn help_prints_the_tagged_tree() {
        let root = crate::app::command().render_help().to_string();
        assert!(root.contains("[env: OCX_"), "{root}");
        let exec = builtin_help("exec").expect("exec has help").render_help().to_string();
        assert!(exec.contains("[env: OCX_RECORDS_DIR]"), "{exec}");
        assert!(builtin_help("no-such-command").is_none());
    }

    /// `[help, X]` rewrites to `[X, --help]` so `ocx help foo` dispatches to
    /// `ocx-foo --help` instead of `ocx-help foo`. Ref: plan Step 3.3 case 1.
    #[test]
    fn rewrites_help_followed_by_name() {
        let input = osvec(&["help", "foo"]);
        let output = rewrite_help_invocation(input);
        assert_eq!(output, osvec(&["foo", "--help"]));
    }

    /// `[help]` alone has no target name to rewrite to; pass through unchanged.
    /// Ref: plan Step 3.3 case 2.
    #[test]
    fn passes_through_help_alone() {
        let input = osvec(&["help"]);
        assert_eq!(rewrite_help_invocation(input.clone()), input);
    }

    /// `[help, foo, bar]` has extra args beyond the two-element form; pass through
    /// unchanged so the caller can handle multi-arg help forms separately.
    /// Ref: plan Step 3.3 case 3.
    #[test]
    fn passes_through_help_with_extra_args() {
        let input = osvec(&["help", "foo", "bar"]);
        assert_eq!(rewrite_help_invocation(input.clone()), input);
    }

    /// Argv whose first element is not `"help"` passes through unchanged.
    /// Ref: plan Step 3.3 case 4.
    #[test]
    fn passes_through_non_help() {
        let input = osvec(&["mirror", "--flag"]);
        assert_eq!(rewrite_help_invocation(input.clone()), input);
    }
}
