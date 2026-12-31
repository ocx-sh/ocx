// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::process::ExitCode;

use clap::Parser;
use ocx_config::exec_state::{Owner, Selection};
use ocx_package::launch::LaunchIdentities;
use ocx_package_manager::composer::ComposeRequest;
use ocx_package_manager::exec_env::{self, ChildEnvInputs, ExecMode};
use ocx_package_manager::launch::{self, Launch};
use ocx_package_manager::record::{RecordInputs, Scope};
use ocx_util::child_process;

use crate::{conventions::*, options};
use ocx_package::metadata::env::apply::reconcile_list_separators;

/// Runs installed packages.
///
/// Each positional accepts an OCI identifier (e.g. `node:20`).
/// Packages are resolved through the index and auto-installed when missing.
///
/// The command is looked up on the composed `PATH`; one that is found nowhere there exits 65, with no fall-back to
/// the lookup of the operating system, and a toolchain launcher found there is refused (exit 65), also under a path
/// that is not UTF-8. On Windows only the extensions of the child's
/// `PATHEXT` are tried. A name already ending in one is tried as given only. A `PATHEXT` entry
/// holding `/`, `\`, `:` or `..` is ignored.
#[derive(Parser)]
pub struct Exec {
    #[clap(flatten)]
    mode: options::ExecModeOptions,

    /// Expose the package's full env, including its private (self-only)
    /// entries. Off by default: only public + interface entries are loaded
    /// (the interface surface). Generated launchers use `ocx launcher exec` which
    /// enables self-view internally.
    #[arg(long_help = "\
        Expose the package's full env, including its private (self-only) entries. Off by default: \
        only public + interface entries are loaded (the interface surface). Generated launchers use \
        `ocx launcher exec` which enables self-view internally.\n\n\
        See https://ocx.sh/docs/explanation/environments/#visibility-views for the full view semantics.\n\n\
        Cannot be combined with `--lazy-mode always`: a generated shim is a launcher, launchers are \
        consumer-facing, and a package's private view bypasses them, so those two ask for \
        contradictory things (exit 64). `--lazy-mode never` agrees with this view and is accepted, \
        as is an `always` coming from `OCX_LAZY_MODE`, which composes eagerly.")]
    #[clap(long = "self", default_value_t = false)]
    self_view: bool,

    /// Remove the packages from the store once the command finishes.
    #[arg(long_help = "\
        Remove the packages from the store once the command finishes.\n\n\
        A package this invocation downloaded leaves nothing behind. Only what nothing else holds is \
        removed: a package that is also installed, one a project's `ocx.lock` pins, and a \
        site-patch companion all stay. Removed and kept packages are logged at the `info` level.\n\n\
        The exit code is the command's, always. A removal that fails warns on stderr and leaves the \
        exit code alone.\n\n\
        Without this flag OCX replaces itself with the command on Unix. With it, OCX stays running \
        as the command's parent, and the command's process id is no longer OCX's. A kill of OCX \
        itself skips the removal.")]
    #[clap(long = "rm", default_value_t = false)]
    rm: bool,

    #[clap(flatten)]
    env: options::EnvOverride,

    #[clap(flatten)]
    platform: options::PlatformOption,

    #[clap(flatten)]
    content_path: options::ContentPath,

    /// Top tier of the `lazy-mode` ladder for every package composed into the child environment.
    ///
    /// `always` composes a package as a generated shim: its declared names
    /// reach the child's `PATH` immediately and its content downloads the first
    /// time one of them runs. The shim directory sits *below* the package's own
    /// `launchers/` and `bin/`, so a second invocation of the same name
    /// inside the same child resolves to the materialized binary directly.
    ///
    /// Only this flag and `OCX_LAZY_MODE` apply here: the `ocx.toml` tiers
    /// belong to the toolchain commands, and this one reads no project file.
    #[clap(flatten)]
    lazy_mode: options::LazyMode,

    #[clap(flatten)]
    records: options::Records,

    /// Package identifiers to layer environment from.
    ///
    /// Each value is a bare OCI identifier (e.g. `node:20`); identifiers are
    /// resolved through the index and auto-installed when missing.
    #[clap(required = true, num_args = 1.., value_terminator = "--")]
    packages: Vec<options::Identifier>,

    /// Command to execute, with arguments. The command will be executed with the environment with the packages.
    // `--` is mandatory and ends ocx's own flags, so the global `-q`, `--json` and `--format` reach the child.
    // clap enforces non-emptiness, which the `.expect` in `execute` relies on. `last` needs clap 4.5.57 or later.
    #[clap(allow_hyphen_values = true, last = true, required = true, num_args = 1..)]
    command: Vec<String>,
}

impl Exec {
    /// Compose the packages' environment and replace this process with the requested command; returns
    /// only when start-up fails or a `required` record could not be written. `--rm` spawns and waits
    /// instead, since cleanup must run after the child.
    pub async fn execute(&self, context: crate::app::Context) -> anyhow::Result<ExitCode> {
        let manager = context.manager();
        let platform = platform_or_default(self.platform.platform.clone());

        // Before any registry work; a relative `:path` anchors to the invocation directory.
        let cwd = crate::conventions::current_dir()?;
        let mut env_overrides = self.env.entries(&cwd)?;

        // Before any registry work, so a malformed name template fails before installing.
        let records = context.records(self.records.options())?;

        let identifiers = options::Identifier::transform_all(&self.packages, context.default_registry())?;
        let mode = resolved_lazy_mode(self.lazy_mode.mode(), self.self_view)?;
        let materialization = link_materialization(&self.content_path, identifiers.len(), mode)?;
        // Cloned: `identifiers` is also the record's requested set.
        let requests: Vec<ComposeRequest> = identifiers
            .iter()
            .map(|identifier| ComposeRequest {
                identifier: identifier.clone(),
                mode,
            })
            .collect();
        let composed = manager
            .compose_roots(&requests, &platform, materialization, context.concurrency())
            .await?;
        for advisory in &composed.advisories {
            context.ui().warn(advisory.to_string());
        }
        let install_infos = composed.roots;
        // What this invocation pulled: half of the record's drift signal.
        let auto_installed = composed.pulled;
        // `Package` scope: this tier never reads `ocx.toml`.
        let (mut entries, _, _, admitted) = manager
            .resolve_env_with_attribution(
                &install_infos,
                self.self_view,
                ocx_package_manager::EnvScope::Package {
                    env: env_overrides.clone(),
                },
                &platform,
            )
            .await?;
        // `entries` and `env_overrides` (replayed to a launcher re-entry) hold independent copies of the
        // overrides; reconcile both so a package's `list` separator reaches the forwarded copy.
        reconcile_list_separators(entries.iter_mut().chain(env_overrides.iter_mut()))?;

        let mode = self.mode.mode();
        // Written for the child from the root flags and the received state; the records sink is the one
        // command flag added, because a launcher re-entry cannot re-derive it and would record elsewhere
        // or nowhere, losing the entrypoint pair's inner half.
        let mut written = context.written_policy(mode.write_mode())?.clone();
        let sink = records.forwarded();
        written.policy.records_name = sink.dir.as_ref().and(sink.name);
        written.policy.records_dir = sink.dir;
        // On this tier the `--env` overrides are the whole replayed slice.
        let child = exec_env::apply_child_env(
            context.inherited(),
            &ChildEnvInputs {
                mode,
                written: &written,
                binary_pin: context.binary_pin(),
                composed: &entries,
                composed_owner: Owner::Inherited,
                composed_scope: None,
                invocation: &[],
                replay_env: &env_overrides,
                identities: Some(&LaunchIdentities::from_infos(&install_infos)),
                selection: Selection::FollowCwd,
                ocx: context.child_ocx(),
            },
        );
        crate::app::report_projection_warnings(&child.warnings);
        let process_env = child.env;
        let (command, _) = self
            .command
            .split_first()
            .expect("clap required=true guarantees at least one command element");

        // Resolved once for record and launch, or the audit trail could misname the binary. An
        // unprovided name is 65 here, never an ambient `PATH` lookup.
        let resolved = process_env.resolve_command(command)?;
        let deferred_root = context.file_structure().deferred_root();
        let launch = Launch::recording(
            process_env,
            RecordInputs {
                packages: &install_infos,
                admitted: &admitted,
                executable: &resolved,
                store_root: context.file_structure().packages.root(),
                shim_root: &deferred_root,
                argv: &self.command,
                config: context.recorded_config(),
                insecure_registries: context.insecure_hosts(),
                // Read once at `try_init`; no I/O on the exec path.
                managed_config_digest: context.managed_config_snapshot().map(|snapshot| &snapshot.digest),
                patch_snapshot_digest: context.patch_snapshot_digest(),
                platform: Some(&platform),
                clean_env: mode == ExecMode::Clean,
                auto_installed: &auto_installed,
                scope: Scope::Package {
                    requested: identifiers,
                    env_mode: mode,
                },
            },
            &records,
        )?;

        if !self.rm {
            // Before the launch, which on Unix replaces this process.
            Box::pin(crate::app::cache_limits::AfterInstall::of(&context).prune()).await;
            return Err(anyhow::Error::from(launch::exec(launch).await));
        }

        // Spawned, so the pre-exec record guarantee drops to spawn-and-wait ordering and a SIGKILL of
        // ocx skips cleanup.
        let status = launch::spawn_and_wait(launch).await.map_err(anyhow::Error::from)?;
        let exit_code = child_process::propagate_exit_code(status);

        // The composed roots, not the request: a request is a tag, what landed is a digest.
        let pinned: Vec<_> = install_infos.iter().map(|info| info.identifier().clone()).collect();

        // The exit code stays the child's whatever happens below: a failed removal is not the tool's status.
        crate::conventions::report_purge(
            &context,
            manager.purge_unrooted(&pinned).await,
            "could not remove the packages this run composed",
        );

        Ok(exit_code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(flags: &[&str]) -> Result<ExecMode, clap::Error> {
        let argv = ["exec"]
            .into_iter()
            .chain(flags.iter().copied())
            .chain(["node:20", "--", "true"]);
        Exec::try_parse_from(argv).map(|exec| exec.mode.mode())
    }

    /// `ocx package exec` layers by default; `--isolate` and `--clean` each select theirs, never both.
    #[test]
    fn package_exec_selects_its_mode_from_the_flags() {
        assert_eq!(mode(&[]).ok(), Some(ExecMode::Layer));
        assert_eq!(mode(&["--isolate"]).ok(), Some(ExecMode::Isolate));
        assert_eq!(mode(&["--clean"]).ok(), Some(ExecMode::Clean));
        assert!(mode(&["--isolate", "--clean"]).is_err());
    }

    /// A flag after the `--` that ends the packages belongs to the child, though the root flags are global.
    #[test]
    fn child_flags_after_the_terminator_stay_the_childs() {
        let cli = <crate::app::Cli as clap::Parser>::try_parse_from([
            "ocx", "package", "exec", "node:20", "--", "sh", "-q", "--json", "--format", "x",
        ])
        .expect("parses");
        assert!(!cli.context.quiet);
        let Some(crate::command::Command::Package(crate::command::package::Package::Exec(exec))) = cli.command else {
            panic!("expected package exec");
        };
        assert_eq!(exec.command, ["sh", "-q", "--json", "--format", "x"]);
    }

    /// The usage line shows the command after a mandatory `--`; without `last` it would read as a second positional run.
    #[test]
    fn the_command_sits_after_a_mandatory_terminator() {
        let mut command = <crate::app::Cli as clap::CommandFactory>::command();
        let exec = command
            .find_subcommand_mut("package")
            .and_then(|package| package.find_subcommand_mut("exec"))
            .expect("package exec");
        let usage = exec.render_usage().to_string();
        assert!(usage.contains("-- <COMMAND>"), "{usage}");
    }
}
