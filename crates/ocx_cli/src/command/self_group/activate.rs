// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use std::process::ExitCode;

use clap::Parser;
use ocx_config::env::Env;
use ocx_config::exec_state::{self, ExecState, HeaderView, Inherited, Selection, UnreadableReason};
use ocx_config::loader::ConfigInputs;
use ocx_config::loader::ConfigLoader;
use ocx_config::shell::ShellConfig;
use ocx_console::{ColorModeConfig, Theme};
use ocx_package::metadata::env::entry::Entry;
use ocx_package::metadata::env::modifier::ModifierKind;
use ocx_package::requires_gate::OcxRequiresGate;
use ocx_package_manager::activation::{self, Claim, Outcome, ProjectIdentity, SessionInput, ShellProcess, StateWrite};
use ocx_project::activate::ActivateMode;
use ocx_shell::shell::Shell;
use ocx_shell::shell::hook;
use ocx_shell::shell::reconcile::{self, Composition, Plan, WatchSet};
use ocx_store::file_structure::FileStructure;

use crate::app::ContextOptions;
use crate::conventions::resolve_shell_arg;
use crate::options;

/// Emit eval-safe activation lines: PATH prepends, inline completions and the global toolchain env.
///
/// `$OCX_HOME` is resolved here, so the stream never references it shell-side.
// Rustdoc only: clap renders `ocx self activate --help` from the `SelfGroup::Activate` variant.
#[derive(Parser)]
pub struct SelfActivate {
    /// Target shell for activation output (`sh` is `dash`, `pwsh` is `powershell`, `nu` is `nushell`).
    ///
    /// Legal values: `bash`, `zsh`, `fish`, `ash`, `dash`, `ksh`, `sh`,
    /// `pwsh`, `elvish`, `nushell`, `batch` (`sh` == `dash`, POSIX alias).
    ///
    /// Must be supplied with `=` (`--shell=bash`). Bare `--shell` (no `=`)
    /// triggers autodetection from `$SHELL`/parent process; exit 64 if
    /// undetectable - pass `--shell=NAME` explicitly to override.
    ///
    /// When absent, defaults to autodetect (same as bare `--shell`).
    #[arg(
        long,
        value_enum,
        value_name = "SHELL",
        num_args = 0..=1,
        require_equals = true
    )]
    shell: Option<Option<Shell>>,

    /// Shell-completion injection policy.
    ///
    /// `--completion` forces completions on, `--no-completion` off; with
    /// neither, completions load only for an interactive session.
    #[clap(flatten)]
    completion: options::Completion,

    /// Per-prompt hook installation policy.
    ///
    /// `--hook` forces the hook on, `--no-hook` off; with neither, the hook
    /// loads for an interactive session unless `[shell] hook` or
    /// `OCX_NO_HOOK` says otherwise. Decided once, at shell start.
    #[clap(flatten)]
    hook: options::hook::Hook,

    /// Session interactivity, as the calling shell measured it.
    ///
    /// Feeds the auto rung of both policies above; with neither flag the binary probes its own terminal.
    // Only the auto rung: a shim answering with `--hook` would override `OCX_NO_HOOK` and `[shell] hook` everywhere.
    #[clap(flatten)]
    interactive: options::Interactive,

    /// Reconcile this shell's environment for the current prompt.
    ///
    /// The per-prompt entry point the emitted hook body invokes. Hidden: it is
    /// machine surface, not something to type.
    #[clap(long = "reconcile", hide = true)]
    reconcile: bool,

    /// The process id of the shell this call runs for.
    ///
    /// Names the session's owner: the shell that claims it, and the one a tmux pane or IDE terminal
    /// inheriting its state is not. Hidden: the emitted hook passes its own shell's pid variable. Absent,
    /// as from an older emission, the hook runs token-less and never claims.
    #[clap(long = "shell-pid", hide = true, value_name = "PID")]
    shell_pid: Option<u32>,

    /// Hold the messages of this reconcile until the next prompt.
    ///
    /// For a run that comes before the first prompt is drawn although an earlier run already recorded this
    /// session. Hidden: only the Nushell hook passes it.
    #[clap(long = "first-prompt", hide = true, requires = "reconcile")]
    first_prompt: bool,
}

impl SelfActivate {
    /// Called from `app.rs` before `Context::try_init`, which a shell start and a stat-only prompt must not pay.
    pub async fn execute(&self, options: &ContextOptions, color_config: ColorModeConfig) -> anyhow::Result<ExitCode> {
        // Before the first config load or project walk, which read the received policy.
        crate::app::install_received_policy(&exec_state::Inherited::from_process_env());
        // The root `--global` marks the shell start's own reconcile; the prompt's never carries it.
        if self.reconcile && options.global {
            // A new terminal prints nothing, and this statement's stderr reaches it; the prompt says what broke.
            if let Err(error) = self.record_shell_start(options, color_config).await {
                log::debug!("shell start reconcile degraded, emitting nothing: {error:#}");
            }
            return Ok(ExitCode::SUCCESS);
        }
        if self.reconcile {
            // Always exit 0 so the prompt renders; failures log at debug, and the emitted body discards stderr anyway.
            let carrier = ocx_env::__OCX_ENV_STATE.get_raw();
            let stood_down = ocx_env::__OCX_ENV_STOOD_DOWN.get_raw();
            let checkpoint = ocx_env::__OCX_ENV_PWD.get_raw();
            if let Err(error) = self
                .run_reconcile(
                    options,
                    color_config,
                    &FileStructure::new(),
                    Received {
                        carrier: carrier.as_deref(),
                        stood_down: stood_down.as_deref(),
                        checkpoint: checkpoint.as_deref(),
                    },
                )
                .await
            {
                log::debug!("per-prompt reconcile degraded, emitting nothing: {error:#}");
            }
            return Ok(ExitCode::SUCCESS);
        }
        self.run_startup(options).await
    }

    /// Resolve the target shell: absent and bare `--shell` both autodetect, unlike `ocx env`'s report path.
    fn target_shell(&self) -> anyhow::Result<Shell> {
        let shell_arg = self.shell.or(Some(None));
        Ok(resolve_shell_arg(shell_arg)?
            .expect("resolve_shell_arg(Some(_)) always returns Some; see shell_arg remap above"))
    }

    /// The shell process `--shell-pid` names, or `None` for the token-less mode of an older emission.
    async fn shell_process(&self) -> Option<ShellProcess> {
        match self.shell_pid {
            Some(pid) => Some(ShellProcess::resolve(pid).await),
            None => None,
        }
    }

    /// The shell-start path: emit the activation stream and no diagnostic at all.
    ///
    /// Every diagnostic rides the first `--reconcile` run, which always fires because no fingerprint is recorded yet.
    async fn run_startup(&self, options: &ContextOptions) -> anyhow::Result<ExitCode> {
        let shell = self.target_shell()?;
        // Before any emission: a Windows host spells paths for the runtime on `PATH`.
        ocx_shell::shell::resolve_host_dialect(shell).await;

        // `env.sh` sets `OCX_HOME` first, so `FileStructure::new()` resolves the right root.
        let file_structure = FileStructure::new();
        let bin_path = file_structure.ocx_install_bin_path();
        // Never a literal `toolchain/active/bin` join: the store owns that spelling.
        let toolchain_bin = file_structure.toolchain.bin();

        // Gated here, not in the resolver: explicit `ocx --global env`/`exec` must compose under any `activate` mode.
        let activate = global_activate_mode(file_structure.root()).await;

        // Read here, not baked into the byte-identical shim nor exported, which would leak into every child.
        let (shell_config, tiers) = load_shell_config(options).await;
        let interactive = self.interactive.resolve_probed();

        let load_completions = self
            .completion
            .enabled(interactive, shell_config.as_ref().and_then(|shell| shell.completions));
        let completion = load_completions.then(|| generate_completion_inline(shell)).flatten();

        let hook_enabled = self
            .hook
            .enabled(interactive, shell_config.as_ref().and_then(|shell| shell.hook));

        // The state this shell inherited decides what the stream may change; an unreadable one changes nothing.
        let carrier = ocx_env::__OCX_ENV_STATE.get_raw();
        let shell_process = self.shell_process().await;
        // The tier list only feeds the hook's watch set, so a shell without the hook records none.
        let recorded_tiers: &[PathBuf] = if hook_enabled { &tiers } else { &[] };
        let mut login = claim_login(
            exec_state::decode(carrier.as_deref()),
            shell_process.as_ref(),
            recorded_tiers,
        );
        let cwd_project = match resolve_walk(options, None).await {
            Walk::Resolved(project) => Some(*project),
            Walk::Determinate | Walk::Indeterminate => None,
        };
        let apply_env = match &login {
            Login::StoodDown => false,
            Login::Entered { state, .. } => login_applies_env(state, cwd_project.as_ref()),
        };

        // Discovered here and baked into the emitted body, so the per-prompt path only stats this list.
        let watch = if hook_enabled {
            let watched = match &login {
                Login::StoodDown => None,
                Login::Entered { state, .. } => resolve_target(state, cwd_project.as_ref()).await.project,
            };
            sample_watch(reconcile::watch_paths(
                &file_structure,
                watched.as_ref().map(|project| project.config_path.as_path()),
                watched.as_ref().map(|project| project.key.as_str()),
                Some(&tiers),
            ))
            .await?
        } else {
            WatchSet::default()
        };

        // Exported before the hook registers, so the first prompt reads the claim and the tier list.
        let seed = match &mut login {
            Login::Entered { state, changed: true } => {
                // A startup file read again keeps its defined hook, and with it the membership that hook watches.
                if hook_enabled && state.session.ws.is_empty() {
                    // This stream's own gate membership, or the first prompt redefines a byte-identical hook body.
                    state.session.ws = reconcile::watch_set_fingerprint(&watch);
                }
                activation::write_state(state).value
            }
            Login::Entered { .. } | Login::StoodDown => None,
        };

        let live = Env::new();
        // `none` puts no global tool on `PATH`, and a wrapper naming the pinned `ocx` would be one.
        let pin_reachable = activate != ActivateMode::None || activation::on_path(&live, &toolchain_bin);
        // A `stat` of the pinned trampoline, so off the async runtime.
        let wrapper_binary = if hook_enabled && pin_reachable {
            let (file_structure, bin_path) = (file_structure.clone(), bin_path.clone());
            Some(tokio::task::spawn_blocking(move || wrapper_binary_path(&file_structure, &bin_path)).await?)
        } else {
            None
        };

        emit_activation(&LoginStream {
            shell,
            bin_path: &bin_path,
            adds_ocx: !activation::on_path(&live, &bin_path),
            toolchain_bin: &toolchain_bin,
            activate,
            apply_env,
            completion: completion.as_deref(),
            hook_binary: hook_enabled.then(|| ocx_binary_path(&bin_path)).as_deref(),
            wrapper_binary: wrapper_binary.as_deref(),
            watch: &watch,
            seed: seed.as_deref(),
        });
        Ok(ExitCode::SUCCESS)
    }
}

/// What the login stream makes of the state its shell inherited.
#[expect(
    clippy::large_enum_variant,
    reason = "one value per process, so boxing the state would only add an indirection"
)]
enum Login {
    /// Unreadable: nothing is applied or written, and the first prompt prints the one notice.
    StoodDown,
    /// Readable or absent.
    Entered {
        /// The state as the stream leaves it: claimed, retagged, and carrying the tier list.
        state: ExecState,
        /// Whether `state` differs from what the shell inherited, so the stream has to export it.
        changed: bool,
    },
}

/// Settle the inherited state before the login stream emits anything.
///
/// A readable state is claimed by this shell (retagging a foreign one, exactly as the hook would), and the
/// `--config` tier list this process alone sees is recorded in it. An absent state is left to the first
/// prompt unless there is a tier list to carry.
fn claim_login(inherited: Inherited, shell: Option<&ShellProcess>, tiers: &[PathBuf]) -> Login {
    let (mut state, mut changed) = match inherited {
        Inherited::Unreadable { .. } => return Login::StoodDown,
        Inherited::Absent => (ExecState::default(), false),
        Inherited::Readable(mut state) => {
            let claim = activation::claim_session(&mut state, shell);
            // `exec` keeps the process and so the claim, but what follows is again a shell's first prompt.
            let had_prompt = !std::mem::take(&mut state.session.fp).is_empty();
            (state, claim != Claim::Held || had_prompt)
        }
    };
    // The tier list lets a grant added to the `--config` file expire a cached `inert` verdict at the next prompt.
    if !tiers.is_empty() && state.session.tiers != tiers {
        state.session.tiers = tiers.to_vec();
        changed = true;
    }
    Login::Entered { state, changed }
}

/// Whether the login stream changes the environment: the `PATH` prepends and the global tier's env.
///
/// A pinned shell is the entered shell of `ocx shell`: its layer is composed already, so the stream claims and
/// applies nothing. Under `FollowCwd` it composes only the global tier, and only when the desired composition
/// for the working directory still lacks it.
fn login_applies_env(state: &ExecState, cwd_project: Option<&ProjectIdentity>) -> bool {
    match state.selection {
        Selection::Pinned(_) => false,
        Selection::FollowCwd => activation::follow_cwd_composition(state, cwd_project).global,
    }
}

/// What one prompt composes: the scopes, the project that carries them, and the pinned notice owed.
struct Target {
    /// The scopes this prompt composes after the inherited layer is subtracted.
    composition: Composition,
    /// The project those scopes name, or `None` when they name none; it is also the one project whose files are watched.
    project: Option<ProjectIdentity>,
    /// The `ocx.toml` groups a pinned selection recomposes; empty for `FollowCwd`.
    groups: Vec<String>,
    /// Whether the shell is pinned.
    pinned: bool,
    /// The one-line notices a pinned shell owes: a working directory in another project, a vanished pinned project.
    notices: Vec<String>,
}

/// Decide what `state` composes for the project the working directory resolved to.
async fn resolve_target(state: &ExecState, cwd_project: Option<&ProjectIdentity>) -> Target {
    match &state.selection {
        Selection::FollowCwd => {
            let composition = activation::follow_cwd_composition(state, cwd_project);
            // An inherited project is neither composed nor watched: exec is a snapshot.
            let project = cwd_project.filter(|_| composition.project.is_some()).cloned();
            Target {
                composition,
                project,
                groups: Vec::new(),
                pinned: false,
                notices: Vec::new(),
            }
        }
        Selection::Pinned(pinned) => {
            let identity = activation::pinned_identity(&pinned.tier).await;
            let vanished = match identity {
                Some(_) => None,
                None => activation::vanished_pin_notice(&pinned.tier).await,
            };
            Target {
                composition: activation::pinned_composition(&pinned.tier, identity.as_ref()),
                notices: activation::pinned_cd_notice(pinned, identity.as_ref(), cwd_project)
                    .into_iter()
                    .chain(vanished)
                    .collect(),
                groups: activation::pinned_groups(pinned),
                project: identity,
                pinned: true,
            }
        }
    }
}

impl SelfActivate {
    /// Apply the global tier at shell start and record it, so the first prompt can tell a value the startup file
    /// changed from one ocx has yet to set.
    ///
    /// It prints only the changes and the record: diagnostics and the project belong to the first prompt.
    async fn record_shell_start(&self, options: &ContextOptions, color_config: ColorModeConfig) -> anyhow::Result<()> {
        let shell = self.target_shell()?;
        // Before any emission: a Windows host spells paths for the runtime on `PATH`.
        ocx_shell::shell::resolve_host_dialect(shell).await;
        let file_structure = FileStructure::new();
        let mut state = match exec_state::decode(ocx_env::__OCX_ENV_STATE.get_raw().as_deref()) {
            Inherited::Absent => ExecState::default(),
            Inherited::Readable(state) => state,
            // The first prompt stands the hook down and prints the one notice.
            Inherited::Unreadable { .. } => return Ok(()),
        };
        activation::claim_session(&mut state, self.shell_process().await.as_ref());
        if matches!(state.selection, Selection::Pinned(_)) {
            return Ok(());
        }
        // An outer shell applied the tier and owns the record; it is applied again because startup files can reset `PATH`.
        let inherited = !activation::follow_cwd_composition(&state, None).global;

        // `bin` needs no config, so a broken one cannot cost a shell its trampolines.
        let mut refresh = None;
        let (global, identities) = match global_activate_mode(file_structure.root()).await {
            ActivateMode::None => return Ok(()),
            ActivateMode::Bin => {
                let trampolines = activation::path_entry(&file_structure.toolchain.bin());
                (trampolines.into_iter().collect(), None)
            }
            ActivateMode::Env => {
                // Cleared: `--global` refuses an exported `OCX_PROJECT`, and a shell start applies the global tier beside one.
                let mut options = options.clone();
                options.global = false;
                let gate = crate::app::ManagedConfigGate {
                    enforce_required: true,
                    onboarding: false,
                    tolerate_vanished_received_config: false,
                    tolerate_retired_snapshot: false,
                    ignore_patch_snapshot: false,
                };
                let context = crate::app::Context::try_init(&options, color_config, gate, None).await?;
                let entries = global_prompt_entries(&context, &crate::conventions::platform_or_default(None)).await?;
                refresh = Some(context);
                entries
            }
        };
        let mut outcome = Outcome::shell_start(&file_structure, global, identities);

        // `plan_for_state` canonicalizes, so it hops.
        let lines = tokio::task::spawn_blocking(move || {
            let live = Env::new();
            activation::forget_replaced_constants(&mut state, &live);
            outcome.settle_defaults(&state, &live);
            // Before planning: an entry the shell cannot spell is never written, so it is never recorded either.
            outcome.retain_spellable(shell);
            let plan = activation::plan_for_state(&state, &outcome, &[file_structure.root()], &live);
            let mut lines = plan_lines(shell, &plan);
            if !inherited {
                let next = activation::shell_start_state(&state, &outcome, &live);
                lines.extend(state_lines(shell, &activation::write_state(&next)));
            }
            lines
        })
        .await?;
        for line in lines {
            println!("{line}");
        }
        // The only refresh a terminal session runs on its own: the prompt's call skips it.
        if let Some(context) = refresh {
            crate::app::managed_config_check::check_for_managed_config_refresh(&context).await;
        }
        Ok(())
    }
}

/// The per-prompt path: it never consults [`options::Hook::enabled`], and its fast path reads no config.
impl SelfActivate {
    /// `file_structure` and `received` are parameters so a test can prove the stat-only exit precedes
    /// `Context::try_init` without mutating the process environment.
    async fn run_reconcile(
        &self,
        options: &ContextOptions,
        color_config: ColorModeConfig,
        file_structure: &FileStructure,
        received: Received<'_>,
    ) -> anyhow::Result<bool> {
        let shell = self.target_shell()?;
        // Before any emission, stand-down included: a Windows host spells paths for the runtime on `PATH`.
        ocx_shell::shell::resolve_host_dialect(shell).await;
        let carrier = received.carrier;

        // The carrier is untrusted: decoded once, bounded, and never written over when unreadable.
        let mut state = match exec_state::decode(carrier) {
            Inherited::Absent => ExecState::default(),
            Inherited::Readable(state) => state,
            Inherited::Unreadable { header, reason } => {
                self.stand_down(options, file_structure, &header, reason, received)
                    .await?;
                return Ok(false);
            }
        };
        let shell_process = self.shell_process().await;
        let claim = activation::claim_session(&mut state, shell_process.as_ref());
        if self.first_prompt {
            // An empty fingerprint is what a first prompt is, so a due line is held.
            state.session.fp.clear();
        }

        let pinned = matches!(state.selection, Selection::Pinned(_));
        // Before consent only `stat` calls and the `ocx.lock` parse may read project bytes; `ocx.toml` is parsed later.
        let recorded_dir = state.session.project.as_ref().map(|hint| hint.dir.clone());
        let cwd_project = match resolve_walk(options, recorded_dir).await {
            Walk::Resolved(project) => Some(*project),
            // A pinned shell ignores the working directory, so an uncertain walk retains nothing.
            Walk::Determinate => None,
            Walk::Indeterminate if pinned => None,
            // Emit nothing, not even the checkpoint: a one-prompt `.git` `EACCES` must not flap PATH,
            // and a stale stamp retries.
            Walk::Indeterminate => {
                log::debug!("the project walk was indeterminate; retaining the recorded scope unchanged");
                return Ok(false);
            }
        };
        let target = resolve_target(&state, cwd_project.as_ref()).await;

        let watch = sample_watch(reconcile::watch_paths(
            file_structure,
            target.project.as_ref().map(|project| project.config_path.as_path()),
            target.project.as_ref().map(|project| project.key.as_str()),
            // Recorded by the shell-start pass that saw `--config`; empty means `watch_paths` re-derives.
            (!state.session.tiers.is_empty()).then_some(state.session.tiers.as_slice()),
        ))
        .await?;
        // The working directory's project, composed or not: entering another one must expire a cached verdict.
        let project_dir = cwd_project.as_ref().map(|project| project.dir.clone());
        let watch_fingerprint = reconcile::watch_set_fingerprint(&watch);
        let watched: Vec<PathBuf> = watch.paths().map(Path::to_path_buf).collect();
        let fingerprint = fingerprint_of(watched.clone(), project_dir.clone()).await?;

        // Only a negative verdict is cached: caching `Activate` would make the untrusted carrier a consent input.
        // A claim or retag has to be written, so it never takes the fast path.
        if claim == Claim::Held && activation::state_is_stat_only(&state, &fingerprint) {
            // The stamp must still advance, or every prompt execs.
            if json_channel(options) {
                emit_plan_json(&checkpoint_plan(gate_entry(self.shell_pid, &Env::new()).await), &[]);
            } else {
                emit(hook::checkpoint(shell));
            }
            return Ok(false);
        }

        let composed: anyhow::Result<Outcome> = async {
            let context = crate::app::Context::try_init(
                options,
                color_config,
                crate::app::ManagedConfigGate {
                    // A prompt neither refuses over a missing managed snapshot nor adopts a new one.
                    enforce_required: false,
                    onboarding: false,
                    tolerate_vanished_received_config: false,
                    tolerate_retired_snapshot: false,
                    ignore_patch_snapshot: false,
                },
                None,
            )
            .await?;

            // The ocx home is always consented, so the global tier resolves ahead of the session and its consent check.
            let platform = crate::conventions::platform_or_default(None);
            let (global, global_identities) = if target.composition.global {
                global_prompt_entries(&context, &platform).await?
            } else {
                (Vec::new(), None)
            };
            Ok(activation::session(SessionInput {
                global,
                global_identities,
                manager: context.manager(),
                local_index: context.local_index(),
                concurrency: context.concurrency(),
                file_structure: context.file_structure(),
                config: context.config(),
                target: &platform,
                project: target.project.as_ref(),
                composition: target.composition.clone(),
                groups: target.groups.clone(),
                pinned: target.pinned,
                recorded: state.session.project.as_ref().map(|hint| hint.key.as_str()),
                version: crate::app::version(),
                previous: &state,
                unanswered: state
                    .session
                    .unanswered
                    .as_deref()
                    .filter(|_| state.session.fp == fingerprint),
            })
            .await?)
        }
        .await;
        // The gate is baked at emission, so `ws` advances only with a redefinition, or a stale gate is permanent.
        let regated = (watch_fingerprint != state.session.ws).then_some(watch_fingerprint.as_str());
        let gate = regated
            .and_then(|_| hook::redefinition(shell, &ocx_binary_path(&file_structure.ocx_install_bin_path()), &watch));
        let mut outcome = match composed {
            Ok(outcome) => outcome,
            // Propagated, the error goes to a discarded stderr and the project silently stops tracking.
            Err(error) => {
                let mut messages = vec![activation::refusal_line(error.as_ref())];
                messages.extend(target.notices);
                if json_channel(options) {
                    // The shim parses stdout as a `Plan`; a shell line would fail `from json` and lose the write.
                    let (plan, notices) = refusal_plan(&state, messages);
                    emit_plan_json(&plan, &notices);
                } else {
                    for line in refusal_lines(shell, &state, messages, regated) {
                        println!("{line}");
                    }
                    // The hook must watch the files as they are now, or it misses the fix.
                    emit(gate);
                }
                // No checkpoint: the next prompt retries.
                return Ok(true);
            }
        };
        // A revoke, an edit or a new record while another OCX was asked must show at the next prompt.
        if outcome.asked && fingerprint_of(watched, project_dir).await? != fingerprint {
            outcome.unsettled = true;
        }
        // Announced once through the messages digest, like every other deferred diagnostic.
        outcome.messages.extend(target.notices);
        outcome
            .messages
            .extend(activation::truncation_notice(state.truncated, None));
        // A default the live shell already answers stays out of the plan; a value this hook wrote earlier does not block its refresh.
        outcome.settle_defaults(&state, &Env::new());
        // Before planning: an entry the shell cannot spell is never written, so it is never recorded either.
        outcome.retain_spellable(shell);

        // `plan_for_state` canonicalizes, so it hops; the values move in and back out because each one deep-copies.
        let owned_root = file_structure.root().to_path_buf();
        let (plan, state, outcome, current) = tokio::task::spawn_blocking(move || {
            let current = Env::new();
            // An owned prefix is a deletion authority over the live PATH, so `owned_home` stays `None` until consent.
            let plan = {
                let mut owned: Vec<&Path> = vec![owned_root.as_path()];
                owned.extend(outcome.owned_home.as_deref());
                activation::plan_for_state(&state, &outcome, &owned, &current)
            };
            (plan, state, outcome, current)
        })
        .await?;

        if json_channel(options) {
            // Nushell applies the `Plan` as data, so the binary's own writes ride it as ordinary entries.
            let next = activation::next_state(&state, &outcome, &current, &fingerprint);
            let (write, held) = write_or_hold(&state, &next, owes_message(&state, &next, &outcome));
            // `relayed`, not `stderr`: the shim captures this process's streams and prints the message itself.
            let theme = Theme::new(color_config.relayed);
            // Before the writes join the plan: the summary names toolchain keys only, and says so for a plan it has seen.
            let messages = if held {
                Vec::new()
            } else {
                message_texts(&outcome, &plan, &state, &next, write.notice.clone(), &theme)
            };
            let mut plan = plan;
            append_state_write(&mut plan, &write);
            plan.sets
                .extend(closing_entry(self.shell_pid, &current, !held && outcome.finished()).await);
            emit_plan_json(&plan, &messages);
            return Ok(false);
        }

        // `relayed`, not `stderr`: the hook captures this process's streams, so a tty probe would always read `false`.
        let theme = Theme::new(color_config.relayed);
        let (lines, held) = reconcile_lines(shell, &state, &fingerprint, regated, &outcome, &plan, &current, &theme);
        for line in lines {
            println!("{line}");
        }
        // Before the checkpoint: the redefined body is what the next prompt runs.
        emit(gate);
        // Last: a degraded run returns early without it, so its stale stamp makes the next prompt retry.
        emit(closing_line(shell, !held && outcome.finished()));
        Ok(false)
    }
}

/// What the process environment handed one reconcile: the state, and what elvish and nushell export beside it, the
/// stood-down copy and the checkpoint.
#[derive(Clone, Copy)]
struct Received<'a> {
    carrier: Option<&'a OsStr>,
    stood_down: Option<&'a OsStr>,
    checkpoint: Option<&'a OsStr>,
}

impl Received<'_> {
    /// Whether a stand-down still owes its notice: a copy equal to the state means an earlier run printed it.
    ///
    /// Elvish exports the copy, so a hook closure that re-runs after every `cd` reaches here with it.
    fn notice_owed(&self) -> bool {
        !matches!((self.carrier, self.stood_down), (Some(state), Some(copy)) if state == copy)
    }

    /// Whether shell `pid` is still at its first prompt: it holds no notice and recorded no checkpoint yet.
    ///
    /// Both values name their shell, because elvish and nushell export them and a child inherits its parent's.
    fn at_first_prompt(&self, pid: u32) -> bool {
        let held = self
            .stood_down
            .is_some_and(|value| value == OsStr::new(&held_marker(pid)));
        let prompted = self
            .checkpoint
            .and_then(OsStr::to_str)
            .and_then(|value| value.split(' ').next())
            .is_some_and(|owner| owner == pid.to_string());
        !held && !prompted
    }
}

/// What [`ocx_env::__OCX_ENV_STOOD_DOWN`] holds while shell `pid` owes the notice; never equal to a state, so the
/// gate stays open.
fn held_marker(pid: u32) -> String {
    format!("held {pid}")
}

impl SelfActivate {
    /// Stand the hook down for a state it cannot read: write nothing, revert nothing, apply nothing.
    ///
    /// The emitted code copies the live value by reference and re-emits the gate, whose first clause skips the hook
    /// while the state equals that copy, so the notice prints once. `unset __OCX_ENV_STATE` re-arms it. Nushell
    /// has no code to emit, so its copy, checkpoint and notice ride the `Plan`.
    ///
    /// A shell's first prompt does none of that and prints nothing, and the next one runs this again.
    async fn stand_down(
        &self,
        options: &ContextOptions,
        file_structure: &FileStructure,
        header: &HeaderView,
        reason: UnreadableReason,
        received: Received<'_>,
    ) -> anyhow::Result<()> {
        let notice_owed = received.notice_owed();
        // Without a pid the shell cannot be told from the one it inherited from, so the notice prints now.
        let held = self
            .shell_pid
            .filter(|pid| notice_owed && (self.first_prompt || received.at_first_prompt(*pid)))
            .map(held_marker);
        if json_channel(options) {
            if let Some(marker) = held {
                let mut plan = empty_plan();
                plan.sets
                    .push(constant_entry(ocx_env::__OCX_ENV_STOOD_DOWN.name, marker));
                emit_plan_json(&plan, &[]);
                return Ok(());
            }
            let gate = gate_entry(self.shell_pid, &Env::new()).await;
            let notice = notice_owed.then(|| activation::printable(&stand_down_notice(header, reason)));
            emit_plan_json(&stand_down_plan(received.carrier, gate), notice.as_slice());
            return Ok(());
        }
        let shell = self.target_shell()?;
        if let (Shell::Elvish, Some(marker)) = (shell, held) {
            emit(shell.export_constant(ocx_env::__OCX_ENV_STOOD_DOWN.name, marker));
            return Ok(());
        }
        let binary = ocx_binary_path(&file_structure.ocx_install_bin_path());
        let watch = sample_watch(reconcile::watch_paths(file_structure, None, None, None)).await?;
        for line in stand_down_lines(shell, &binary, &watch, header, reason, notice_owed) {
            println!("{line}");
        }
        Ok(())
    }
}

/// The stood-down copy and checkpoint, then the notice when it is owed.
///
/// An owed notice waits for the second prompt: the shells that can decide that themselves get all of it in a branch.
fn stand_down_lines(
    shell: Shell,
    binary: &Path,
    watch: &WatchSet,
    header: &HeaderView,
    reason: UnreadableReason,
    notice_owed: bool,
) -> Vec<String> {
    let mut lines: Vec<String> = hook::stand_down(shell, binary, watch).into_iter().collect();
    if notice_owed {
        lines.extend(shell.emit_message(activation::printable(&stand_down_notice(header, reason))));
        if let Some(guarded) = hook::after_first_prompt(shell, &lines.join("\n")) {
            return vec![guarded];
        }
    }
    lines
}

/// The fingerprint of the watched files and grants as they are now.
async fn fingerprint_of(watched: Vec<PathBuf>, project_dir: Option<PathBuf>) -> anyhow::Result<String> {
    Ok(tokio::task::spawn_blocking(move || reconcile::current_fingerprint(&watched, project_dir.as_deref())).await?)
}

/// Stat the watch set once, off the async runtime; the digest and the baked gate both read this snapshot.
async fn sample_watch(paths: Vec<PathBuf>) -> anyhow::Result<WatchSet> {
    Ok(tokio::task::spawn_blocking(move || WatchSet::sample(paths)).await?)
}

/// The one stderr line a stood-down hook prints; every word that comes from the state passes `display_safe`.
fn stand_down_notice(header: &HeaderView, reason: UnreadableReason) -> String {
    let current = exec_state::MAJOR;
    let cause = match (header.major, reason) {
        (Some(found), _) if found > current => format!("was written by a newer ocx (format {found})"),
        (Some(found), _) if found < current => {
            format!("was written by another ocx version (format {found}; this ocx reads format {current})")
        }
        (None, UnreadableReason::HeaderInvalid | UnreadableReason::OtherMajor) => {
            format!("was written by another ocx version (this ocx reads format {current})")
        }
        (_, reason) => format!("could not be read ({})", reason),
    };
    format!(
        "ocx: this shell's environment state {cause}. ocx stopped updating this shell. Run 'unset __OCX_ENV_STATE' to \
         start over here (values already applied stay), or open a new shell."
    )
}

/// What a prompt emits when it cannot compose: no plan, so what is applied stays.
///
/// The state changes only its message fields and `ws`, or the message reprints every prompt.
fn refusal_lines(shell: Shell, previous: &ExecState, messages: Vec<String>, regated: Option<&str>) -> Vec<String> {
    let (write, notices) = refusal_parts(previous, messages, regated);
    let mut lines = state_lines(shell, &write);
    lines.extend(notices.into_iter().filter_map(|notice| shell.emit_message(notice)));
    lines
}

/// The refusal for nushell's channel: the state write as a `Plan` entry, and the notices beside it.
fn refusal_plan(previous: &ExecState, messages: Vec<String>) -> (Plan, Vec<String>) {
    let (write, notices) = refusal_parts(previous, messages, None);
    let mut plan = empty_plan();
    append_state_write(&mut plan, &write);
    (plan, notices)
}

/// The state a refusal leaves and the printable notices it owes now, whichever way the shell receives them.
fn refusal_parts(previous: &ExecState, mut messages: Vec<String>, regated: Option<&str>) -> (StateWrite, Vec<String>) {
    messages.extend(activation::truncation_notice(previous.truncated, None));
    let owed = !activation::already_announced(previous, &messages);
    let mut next = activation::announced(previous, &messages);
    if let Some(membership) = regated {
        next.session.ws = membership.to_owned();
    }
    let (mut write, held) = write_or_hold(previous, &next, owed);
    let notices = if held {
        Vec::new()
    } else {
        if !owed {
            messages.clear();
        }
        messages
            .into_iter()
            .chain(write.notice.take())
            .map(|notice| activation::printable(&notice))
            .collect()
    };
    (write, notices)
}

/// Whether composing added a message the previous prompt has not said.
fn owes_message(previous: &ExecState, next: &ExecState, outcome: &Outcome) -> bool {
    !outcome.messages.is_empty() && next.session.messages_fp != previous.session.messages_fp
}

/// The write of `next`, and whether it is held back: a shell's first prompt prints nothing, so a line due
/// there leaves the state owing it (`true`, and no checkpoint).
fn write_or_hold(previous: &ExecState, next: &ExecState, due: bool) -> (StateWrite, bool) {
    let write = activation::write_state(next);
    // A state that loses its session cannot tell the next prompt a line is owed, so the line is printed at once.
    if previous.session.fp.is_empty() && (due || write.notice.is_some()) {
        let held = activation::write_state(&activation::hold_message(next.clone(), previous));
        if held.session_kept {
            return (held, true);
        }
    }
    (write, false)
}

/// Every line one reconcile emits, in order; a `Vec` so a unit test can read the order.
#[expect(
    clippy::too_many_arguments,
    reason = "the emission's inputs: where it goes, what it replaces, and what it renders"
)]
fn reconcile_lines(
    shell: Shell,
    previous: &ExecState,
    fingerprint: &str,
    regated: Option<&str>,
    outcome: &Outcome,
    plan: &Plan,
    current: &Env,
    theme: &Theme,
) -> (Vec<String>, bool) {
    // `current` is the live shell before this prompt's plan applies; `next_state` derives the priors from it.
    let mut next = activation::next_state(previous, outcome, current, fingerprint);
    // `next_state` carries `ws` forward; overwrite it only when a redefined gate is emitted.
    if let Some(membership) = regated {
        next.session.ws = membership.to_owned();
    }
    let (write, held) = write_or_hold(previous, &next, owes_message(previous, &next, outcome));
    let mut lines = plan_lines(shell, plan);
    lines.extend(state_lines(shell, &write));
    if !held {
        lines.extend(message_lines(
            shell,
            outcome,
            plan,
            previous,
            &next,
            write.notice,
            theme,
        ));
    }
    (lines, held)
}

/// Render the `Plan` as shell code: sets, then restores, then removes.
///
/// Restore before remove: both can name one key whose kind the scopes disagreed on, and removing first lets the
/// restore write the retired element straight back.
fn plan_lines(shell: Shell, plan: &Plan) -> Vec<String> {
    let mut lines: Vec<String> = plan.sets.iter().filter_map(|entry| set_line(shell, entry)).collect();
    lines.extend(plan.restores.iter().filter_map(|(key, prior)| match prior {
        // `Some("")` is a set-but-empty prior: export it, never `unset`.
        Some(value) => shell.export_constant(key, value),
        None => shell.unset(key),
    }));
    lines.extend(plan.removes.iter().filter_map(|(key, element, separator)| {
        let line = shell.remove_list_element(key, element, separator.as_deref());
        if line.is_none() {
            log::debug!("skipping removal of {element:?} from {key}: {shell} cannot spell it");
        }
        line
    }));
    lines
}

/// One apply line for one desired entry; not `conventions::emit_lines`, which prints and warns to a discarded stderr.
fn set_line(shell: Shell, entry: &ocx_package::metadata::env::entry::Entry) -> Option<String> {
    use ocx_package::metadata::env::list::DEFAULT_SEPARATOR;
    use ocx_package::metadata::env::modifier::ModifierKind;

    match entry.kind {
        ModifierKind::Path => {
            let line = shell.export_path(&entry.key, &entry.value);
            if line.is_none() {
                log::debug!(
                    "skipping {}: {:?} has no absolute spelling for {shell}",
                    entry.key,
                    entry.value
                );
            }
            line
        }
        ModifierKind::Constant | ModifierKind::Default => shell.export_constant(&entry.key, &entry.value),
        ModifierKind::List => shell.export_list(
            &entry.key,
            &entry.value,
            entry.separator.as_deref().unwrap_or(DEFAULT_SEPARATOR),
        ),
    }
}

/// The line that hands the next prompt its state: the encoded value, or no variable at all.
fn state_lines(shell: Shell, write: &StateWrite) -> Vec<String> {
    match &write.value {
        Some(value) => shell.export_constant(ocx_env::__OCX_ENV_STATE.name, value),
        // Omit the variable rather than carry a value the next prompt cannot decode.
        None => shell.unset(ocx_env::__OCX_ENV_STATE.name),
    }
    .into_iter()
    .collect()
}

/// Every deferred diagnostic as stderr-printing shell code, through `Shell::emit_message`, which escapes each one
/// and never passes it as the `printf` format string.
fn message_lines(
    shell: Shell,
    outcome: &Outcome,
    plan: &Plan,
    previous: &ExecState,
    next: &ExecState,
    notice: Option<String>,
    theme: &Theme,
) -> Vec<String> {
    message_texts(outcome, plan, previous, next, notice, theme)
        .into_iter()
        .filter_map(|message| shell.emit_message(message))
        .collect()
}

/// Every deferred diagnostic as plain text, in print order.
///
/// A notice can carry text the state or the filesystem chose, so each passes `display_safe` and is ASCII; the
/// summary is ocx's own and keeps the resolved colour.
fn message_texts(
    outcome: &Outcome,
    plan: &Plan,
    previous: &ExecState,
    next: &ExecState,
    notice: Option<String>,
    theme: &Theme,
) -> Vec<String> {
    let mut messages: Vec<String> = Vec::new();
    // Conditions are announced once: unchanged, the direnv line would otherwise print every prompt.
    if next.session.messages_fp != previous.session.messages_fp {
        messages.extend(outcome.messages.iter().cloned());
    }
    messages.extend(notice);
    let mut messages: Vec<String> = messages.iter().map(|message| activation::printable(message)).collect();
    // The summary is already a delta, `None` on a prompt that changed nothing.
    // Leaving for a project that cannot compose says why, and nothing else.
    if !outcome.refused {
        messages.extend(reconcile::session_summary(plan, previous, next, theme));
    }
    messages
}

/// The global tier's entries for one prompt: the packages in `env` mode, the trampolines in `bin` mode, else none.
///
/// Gated here, not in [`resolve_global_pinned_env`](crate::command::toolchain_env::resolve_global_pinned_env),
/// whose explicit-request caller must always compose.
async fn global_prompt_entries(
    context: &crate::app::Context,
    target: &ocx_oci::Platform,
) -> anyhow::Result<(
    Vec<ocx_package::metadata::env::entry::Entry>,
    Option<ocx_package::launch::LaunchIdentities>,
)> {
    // The resolver reparses `ocx.toml` to keep its signature and never-fail contract; do not thread it in.
    match global_activate_mode(context.file_structure().root()).await {
        ocx_project::activate::ActivateMode::Env => {
            Ok(
                // The hook has no `--pinned`, so `None` leaves `pinned` and `OCX_TOOLCHAIN_PINNED` deciding.
                crate::command::toolchain_env::resolve_global_pinned_env(context, target, &[], &[], None)
                    .await?
                    .map_or_else(
                        || (Vec::new(), None),
                        |(entries, _, _, _, identities)| (entries, identities),
                    ),
            )
        }
        ocx_project::activate::ActivateMode::Bin => {
            let trampolines = context.file_structure().toolchain.bin();
            Ok((activation::path_entry(&trampolines).into_iter().collect(), None))
        }
        ocx_project::activate::ActivateMode::None => Ok((Vec::new(), None)),
    }
}

/// Resolve the global tier's `activate` ladder over `$OCX_HOME/ocx.toml`.
///
/// Never fails: a missing or malformed file falls through to `OCX_TOOLCHAIN_ACTIVATE`, then `env`.
async fn global_activate_mode(home: &Path) -> ocx_project::activate::ActivateMode {
    let path = ocx_project::ProjectConfig::global_manifest_path(home);
    let config = match ocx_project::ProjectConfig::from_path(&path).await {
        Ok(config) if config.refuse_global_use_version(&path, home).await.is_ok() => config,
        Ok(_) | Err(_) => ocx_project::ProjectConfig::default(),
    };
    activation::activate_mode(&config)
}

/// What closes a prompt's shell code: the checkpoint, or for a prompt that did not finish, the forgotten directory.
///
/// Without the latter the recorded directory stays the last applied one, and `cd` back to it passes the gate.
fn closing_line(shell: Shell, finished: bool) -> Option<String> {
    if finished {
        hook::checkpoint(shell)
    } else {
        hook::forget_prompt(shell)
    }
}

/// [`closing_line`] for nushell's `Plan`.
async fn closing_entry(shell_pid: Option<u32>, current: &Env, finished: bool) -> Option<Entry> {
    if finished {
        gate_entry(shell_pid, current).await
    } else {
        Some(constant_entry(ocx_env::__OCX_ENV_PWD.name, String::new()))
    }
}

/// Print one optional emitted line.
fn emit(line: Option<String>) {
    if let Some(line) = line {
        println!("{line}");
    }
}

/// The nushell document: the `Plan`, and the lines the shim prints after applying it.
#[derive(serde::Serialize)]
struct PlanDocument<'a> {
    #[serde(flatten)]
    plan: &'a Plan,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    messages: &'a [String],
}

/// Serialize the `Plan` and its messages for the nushell channel.
///
/// The messages also go to stderr: an `env.nu` written before the `messages` field shows that and ignores the field,
/// and the current one discards stderr.
fn emit_plan_json(plan: &Plan, messages: &[String]) {
    match serde_json::to_string(&PlanDocument { plan, messages }) {
        Ok(json) => println!("{json}"),
        // Never fail a prompt; nushell reads an absent `v` as "apply nothing".
        Err(error) => log::debug!("could not serialize the reconcile plan: {error}"),
    }
    for message in messages {
        eprintln!("{message}");
    }
}

/// Whether this run answers nushell's channel: a `Plan` as JSON on stdout.
fn json_channel(options: &ContextOptions) -> bool {
    matches!(options.format.mode(), options::FormatMode::Json)
}

/// A constant the binary writes itself, as the ordinary entry nushell's applier already understands.
fn constant_entry(key: &str, value: String) -> Entry {
    Entry {
        key: key.to_owned(),
        value,
        kind: ModifierKind::Constant,
        separator: None,
        package: None,
    }
}

/// The state this run leaves behind: the encoded value, or a restore-to-unset when none can be written.
fn append_state_write(plan: &mut Plan, write: &StateWrite) {
    match &write.value {
        Some(value) => plan
            .sets
            .push(constant_entry(ocx_env::__OCX_ENV_STATE.name, value.clone())),
        None => plan.restores.push((ocx_env::__OCX_ENV_STATE.name.to_owned(), None)),
    }
}

/// The checkpoint of a successful run, which stops the shim's in-shell gate from exec'ing the next prompt.
///
/// `None` without `--shell-pid`: the gate value names the recording shell, and an older shim passes none.
async fn gate_entry(shell_pid: Option<u32>, current: &Env) -> Option<Entry> {
    let pid = shell_pid?;
    let cwd = ocx_env::current_dir().ok()?;
    Some(gate_entry_at(pid, &cwd, current).await)
}

async fn gate_entry_at(pid: u32, cwd: &Path, current: &Env) -> Entry {
    let pwd = logical_pwd(current, cwd).await;
    let value = hook::gate_value(pid, &pwd, |key| {
        current.get(key).map(|value| value.to_string_lossy().into_owned())
    });
    constant_entry(ocx_env::__OCX_ENV_PWD.name, value)
}

/// A `Plan` carrying only the checkpoint, for a prompt that changes nothing.
fn checkpoint_plan(gate: Option<Entry>) -> Plan {
    let mut plan = empty_plan();
    plan.sets.extend(gate);
    plan
}

/// The `Plan` of a stand-down: the stood-down copy of the unreadable state, and the checkpoint.
fn stand_down_plan(carrier: Option<&OsStr>, gate: Option<Entry>) -> Plan {
    let mut plan = checkpoint_plan(None);
    plan.sets.extend(carrier.map(|carrier| {
        constant_entry(
            ocx_env::__OCX_ENV_STOOD_DOWN.name,
            carrier.to_string_lossy().into_owned(),
        )
    }));
    plan.sets.extend(gate);
    plan
}

fn empty_plan() -> Plan {
    Plan {
        v: reconcile::PLAN_VERSION,
        sets: Vec::new(),
        removes: Vec::new(),
        restores: Vec::new(),
    }
}

/// The directory as the shell spells it: `PWD` when it names the working directory, else the resolved one.
///
/// A symlinked directory resolves to another path than the shell's own, and the gate compares the shell's.
async fn logical_pwd(current: &Env, cwd: &Path) -> String {
    if let Some(pwd) = current.get("PWD").map(PathBuf::from).filter(|pwd| pwd.is_absolute())
        && let (Ok(left), Ok(right)) = (tokio::fs::canonicalize(&pwd).await, tokio::fs::canonicalize(cwd).await)
        && left == right
    {
        return pwd.to_string_lossy().into_owned();
    }
    cwd.to_string_lossy().into_owned()
}

/// What one CWD walk decided: resolved, determinately absent, or indeterminate.
///
/// `ConfigLoader::project_path` folds errors and a genuine miss into `Ok(None)`, so a miss is checked for
/// determinacy before any revert, or a transient `.git` `EACCES` flaps PATH.
enum Walk {
    /// A project resolved; a different hit than last prompt is a genuine switch.
    Resolved(Box<ProjectIdentity>),
    /// No hit and the recorded scope is gone (a leave, a deletion, or `OCX_NO_PROJECT=1`): revert.
    Determinate,
    /// No hit, but the recorded scope still looks alive: retain it and emit nothing.
    Indeterminate,
}

/// Resolve the project's identity without deserializing `ocx.toml`, classified per [`Walk`]; failures degrade at debug.
async fn resolve_walk(options: &ContextOptions, recorded_dir: Option<PathBuf>) -> Walk {
    let cwd = match ocx_env::current_dir() {
        Ok(cwd) => Some(cwd),
        // Never fall back to a cached CWD: with none, the ancestor test cannot run.
        Err(error) => {
            log::debug!("the working directory is unreadable, so no project resolved this prompt: {error}");
            None
        }
    };

    let resolved = match cwd.as_deref() {
        Some(cwd) => match ConfigLoader::project_path(Some(cwd), options.project.as_deref()).await {
            Ok(path) => path,
            Err(error) => {
                log::debug!("project discovery degraded, treating this prompt as project-free: {error}");
                None
            }
        },
        None => None,
    };

    if let Some(config_path) = resolved {
        match ProjectIdentity::resolve(config_path).await {
            Ok(identity) => return Walk::Resolved(Box::new(identity)),
            // A found `ocx.toml` with no usable identity is no proof of a leave; the determinacy probe decides.
            Err(error) => log::debug!("the resolved project has no usable identity this prompt: {error}"),
        }
    }

    // The probe calls `symlink_metadata`, so it hops; only the recorded directory crosses, not the whole state.
    let has_recorded = recorded_dir.is_some();
    let indeterminate = match tokio::task::spawn_blocking(move || {
        activation::walk_is_indeterminate(recorded_dir.as_deref(), cwd.as_deref())
    })
    .await
    {
        Ok(indeterminate) => indeterminate,
        // Unknowable is the fail-safe answer: retain a recorded scope.
        Err(error) => {
            log::debug!("the determinacy probe task failed: {error}");
            has_recorded
        }
    };
    if indeterminate {
        Walk::Indeterminate
    } else {
        Walk::Determinate
    }
}

/// Read `[shell]` and the config-tier path list in one `ConfigLoader` pass.
///
/// Shared with `ocx shell completion --if-enabled`. Only this run sees `--config`, so the tier list is recorded
/// here or `--reconcile` loses that consent channel; a malformed config degrades to the auto rung.
pub(crate) async fn load_shell_config(options: &ContextOptions) -> (Option<ShellConfig>, Vec<PathBuf>) {
    let cwd = ocx_env::current_dir().ok();
    let requires_gate = OcxRequiresGate::new(crate::app::version());
    let loaded = ConfigLoader::load_with_local_view(ConfigInputs {
        explicit_path: options.config.as_deref(),
        explicit_project_path: options.project.as_deref(),
        received_config_list: None,
        cwd: cwd.as_deref(),
        requires_gate: &requires_gate,
    })
    .await;
    match loaded {
        Ok(loaded) => (loaded.merged.shell, loaded.config_tier_paths),
        Err(error) => {
            log::debug!("could not read [shell]; falling back to the auto rung: {error}");
            (None, Vec::new())
        }
    }
}

/// The `ocx` binary inside `bin_path`; `OCX_BINARY_PIN` never applies, since only re-entrant invocations consult it.
fn ocx_binary_path(bin_path: &Path) -> PathBuf {
    bin_path.join(if cfg!(windows) { "ocx.exe" } else { "ocx" })
}

/// The `ocx` the emitted wrapper function calls: the pinned global toolchain's, else the installed binary.
///
/// The wrapper shadows `PATH`, so it must follow the pin or the toolchain loses its precedence; the probe stats the
/// physical render directory `active` names (never `active/bin`), or a later repoint is baked into the function.
fn wrapper_binary_path(file_structure: &FileStructure, install_bin: &Path) -> PathBuf {
    let home = file_structure.toolchain.home();
    let pinned = home
        .active_target_name()
        .map(|name| ocx_binary_path(&home.render_dir(&name).join("bin")));
    match pinned {
        Some(pinned) if pinned.is_file() => pinned,
        _ => ocx_binary_path(install_bin),
    }
}

/// Everything one login stream is built from.
struct LoginStream<'a> {
    /// The shell whose idiom every emitted line is written in.
    shell: Shell,

    /// The installed `ocx`'s `bin`, the fallback behind every global tool.
    bin_path: &'a Path,

    /// Whether `PATH` lacks [`Self::bin_path`]; an entry the host set keeps its place.
    adds_ocx: bool,

    /// The global trampolines, [`ToolchainStore::bin`](ocx_store::file_structure::ToolchainStore::bin)'s answer.
    toolchain_bin: &'a Path,

    /// The **global** tier's resolved mode: `env` adds the packages, `bin` the trampolines, `none` nothing.
    activate: ActivateMode,

    /// Whether the stream changes the environment (`ocx` on `PATH` and what the global `activate` selects).
    ///
    /// `false` under an enclosing `ocx exec`, whose composed environment is the contract.
    apply_env: bool,

    /// The completion script to emit inline, or `None` when disabled or unsupported.
    completion: Option<&'a str>,

    /// The binary the per-prompt hook invokes, or `None` when the hook is disabled.
    ///
    /// Not [`Self::wrapper_binary`]: a toolchain-pinned `ocx` of another version would break every prompt.
    hook_binary: Option<&'a Path>,

    /// The binary the `ocx` wrapper function invokes (see [`wrapper_binary_path`]); `None` without the hook.
    wrapper_binary: Option<&'a Path>,

    /// The watch set the emitted hook body stats on each prompt.
    watch: &'a WatchSet,

    /// The encoded state the first prompt reads (the shell's claim, the tier list), when the stream changed it.
    seed: Option<&'a str>,
}

/// Emit all activation lines to stdout.
fn emit_activation(request: &LoginStream<'_>) {
    for line in activation_lines(request) {
        println!("{line}");
    }
}

/// The activation stream in emission order, as a `Vec` a test can read.
fn activation_lines(request: &LoginStream<'_>) -> Vec<String> {
    let &LoginStream {
        shell,
        bin_path,
        adds_ocx,
        toolchain_bin,
        activate,
        apply_env,
        completion,
        hook_binary,
        wrapper_binary,
        watch,
        seed,
    } = request;
    let mut lines = Vec::new();
    // ── Shell completions (emitted FIRST) ────────────────────────────────────
    // pwsh's `using namespace` must be the first statement, or `Invoke-Expression` rejects the whole script.
    if let Some(script) = completion {
        lines.push(script.to_owned());
    }

    // ── PATH prepend ─────────────────────────────────────────────────────────
    // Absolute paths with no `$VAR`, so `export_path` is safe; `ocx` first, so an `ocx` the toolchain pins wins.
    if apply_env && adds_ocx {
        lines.extend(path_prepend_line(shell, bin_path));
    }

    // ── Global toolchain ─────────────────────────────────────────────────────
    // No `OCX_ACTIVATED` guard: re-sourcing is idempotent, and an exported guard would leak into children.
    let recorded = hook_binary
        .filter(|_| apply_env && activate != ActivateMode::None)
        .and_then(|binary| hook::startup(shell, binary));
    // Without a hook no prompt reads a record, so the tier is applied and nothing more.
    if apply_env && recorded.is_none() {
        match activate {
            ActivateMode::Env => lines.push(format_global_env_eval(shell, &ocx_binary_path(bin_path))),
            ActivateMode::Bin => lines.extend(path_prepend_line(shell, toolchain_bin)),
            ActivateMode::None => {}
        }
    }

    // ── Execution state (claim, tier list) ───────────────────────────────────
    // Before the hook registers: its first prompt reads the carrier.
    if let Some(seed) = seed {
        lines.extend(shell.export_constant(ocx_env::__OCX_ENV_STATE.name, seed));
    }
    // After the seed, which it reads, and before the hook, whose first prompt reads what it records.
    lines.extend(recorded);
    lines.extend(hook_binary.and_then(|_| hook::forget_prompt(shell)));

    // ── Per-prompt hook + wrapper (emitted LAST) ─────────────────────────────
    // Last: the hook must follow the settled PATH prepend, and pwsh's `using namespace` must stay first.
    if let Some(binary) = hook_binary {
        lines.extend(hook::registration(shell, binary, watch));
        // `wrapper_binary`, not `binary`: a function named `ocx` shadows `PATH`,
        // so it must follow the precedence `PATH` gives.
        lines.extend(hook::wrapper(shell, wrapper_binary.unwrap_or(binary)));
    }

    lines
}

/// The PATH prepend line for an absolute `bin_path`, or `None` when the arm cannot express it.
fn path_prepend_line(shell: Shell, bin_path: &std::path::Path) -> Option<String> {
    let line = shell.export_path("PATH", &*bin_path.to_string_lossy());
    if line.is_none() {
        log::warn!(
            "skipping PATH prepend: {} has no absolute spelling for {shell}",
            bin_path.display()
        );
    }
    line
}

/// Maps a shell to its `clap_complete` backend, or `None` when the shell has no
/// completion generator (ash/ksh/dash/batch/nushell).
fn completion_clap_shell(shell: Shell) -> Option<clap_complete::Shell> {
    use clap_complete::Shell as Clap;
    Some(match shell {
        Shell::Bash => Clap::Bash,
        Shell::Zsh => Clap::Zsh,
        Shell::Fish => Clap::Fish,
        Shell::Elvish => Clap::Elvish,
        Shell::PowerShell => Clap::PowerShell,
        _ => return None,
    })
}

/// The completion script to emit inline, or `None` when the shell has no completion backend.
///
/// Shares [`crate::command::shell_completion::render_completion_script`] with `ocx shell completion`.
fn generate_completion_inline(shell: Shell) -> Option<String> {
    let clap_shell = completion_clap_shell(shell)?;
    let mut cmd = crate::app::command();
    let cmd_name = cmd.get_name().to_string();
    Some(crate::command::shell_completion::render_completion_script(
        &mut cmd, &cmd_name, clap_shell,
    ))
}

/// The global-env-eval line for `shell`, guarded only by an existence probe on the absolute `binary`.
///
/// Every shell but Nushell is built by [`Shell::global_env_eval`]. Nushell has no string `eval`, so its JSON
/// output is applied as data through `NU_ENV_APPLY_LOOP`; like `Batch` it hosts no wrapper and keeps the bare
/// name `ocx`.
fn format_global_env_eval(shell: Shell, binary: &Path) -> String {
    shell.global_env_eval(binary).unwrap_or_else(|| {
        [
            "if (which ocx | length) > 0 { try { let _ocx_json = (ocx --format json --global env | from json); ",
            ocx_setup::shims::NU_ENV_APPLY_LOOP,
            " } catch { } }",
        ]
        .concat()
    })
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use ocx_shell::shell::Shell;

    use super::{completion_clap_shell, format_global_env_eval, generate_completion_inline, path_prepend_line};

    /// The resolved absolute binary every emitted invocation must name.
    fn test_binary() -> PathBuf {
        PathBuf::from("/tmp/ocx_home/symlinks/ocx_sh/ocx/cli/current/content/bin/ocx")
    }

    /// Every shell variant — the activation surface is generic over the full set.
    const ALL_SHELLS: [Shell; 10] = [
        Shell::Ash,
        Shell::Ksh,
        Shell::Dash,
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::PowerShell,
        Shell::Batch,
        Shell::Elvish,
        Shell::Nushell,
    ];

    // ── PATH prepend: absolute path via Shell::export_path ──────────────────
    //
    // `emit_path_prepend` must use the resolved absolute path — no `$VAR`
    // references in the value. The emitted line must contain the absolute path
    // string and NOT contain `${OCX_HOME}` or `%OCX_HOME%`.

    #[test]
    fn path_prepend_bash_contains_absolute_path() {
        let path = PathBuf::from("/tmp/known/.ocx/symlinks/ocx_sh/ocx/cli/current/content/bin");
        // Use Shell::export_path directly to mirror what emit_path_prepend emits.
        let line = Shell::Bash
            .export_path("PATH", path.to_string_lossy())
            .expect("valid env-var name");
        assert!(
            line.contains("/tmp/known"),
            "PATH prepend must contain the absolute path; got: {line:?}"
        );
        assert!(
            !line.contains("${OCX_HOME}"),
            "PATH prepend must not contain ${{OCX_HOME}} variable reference; got: {line:?}"
        );
        assert!(
            !line.contains("%OCX_HOME%"),
            "PATH prepend must not contain %OCX_HOME% variable reference; got: {line:?}"
        );
    }

    #[test]
    fn path_prepend_batch_absolute_path() {
        let path = PathBuf::from(r"C:\Users\test\.ocx\symlinks\ocx_sh\ocx\cli\current\content\bin");
        let line = Shell::Batch
            .export_path("PATH", path.to_string_lossy())
            .expect("valid env-var name");
        assert!(
            line.contains("ocx_sh"),
            "CMD PATH prepend must contain the absolute path; got: {line:?}"
        );
        assert!(
            !line.contains("%OCX_HOME%"),
            "CMD PATH prepend must not contain %OCX_HOME% variable reference; got: {line:?}"
        );
    }

    /// Smoke-test that `path_prepend_line` does not panic for any shell variant.
    #[test]
    fn emit_path_prepend_does_not_panic_for_any_shell() {
        let path = PathBuf::from("/tmp/known/.ocx/symlinks/ocx_sh/ocx/cli/current/content/bin");
        let shells = [
            Shell::Ash,
            Shell::Ksh,
            Shell::Dash,
            Shell::Bash,
            Shell::Zsh,
            Shell::Fish,
            Shell::PowerShell,
            Shell::Nushell,
            Shell::Elvish,
            Shell::Batch,
        ];
        for shell in shells {
            let path_clone = path.clone();
            std::thread::spawn(move || path_prepend_line(shell, &path_clone))
                .join()
                .unwrap_or_else(|_| panic!("path_prepend_line panicked for {shell:?}"));
        }
    }

    // ── No OCX_ACTIVATED guard (idempotent activation, no cross-process leak) ─

    /// No shell's global-env-eval line may carry an `OCX_ACTIVATED` state guard —
    /// Batch included now that its PATH emission is idempotent move-to-front
    /// (substring-delete). An exported guard leaks into child processes (e.g. a
    /// VS Code Remote server whose terminals inherit it) and suppresses
    /// activation in a shell that needs it — the exact SSH-vs-VS-Code divergence
    /// this removal fixes. Idempotent env emission (PATH move-to-front, constants
    /// absolute) makes the guard unnecessary for correctness.
    #[test]
    fn global_env_eval_has_no_activated_guard_for_any_shell() {
        for shell in ALL_SHELLS {
            let line = format_global_env_eval(shell, &test_binary());
            assert!(
                !line.contains("OCX_ACTIVATED"),
                "{shell:?} eval line must not reference OCX_ACTIVATED; got: {line:?}"
            );
        }
    }

    /// Every shell still invokes `ocx … global env` — removing the guard must
    /// strip only the state gate, never the eval itself. Nushell is the one
    /// exception to the `--shell=NAME` channel: it has no string `eval`, so it
    /// consumes the structured `--format json --global env` output and applies it
    /// with `load-env` instead of evaluating shell code.
    #[test]
    fn global_env_eval_invokes_global_env_for_any_shell() {
        for shell in ALL_SHELLS {
            let line = format_global_env_eval(shell, &test_binary());
            let invokes = if shell == Shell::Nushell {
                line.contains("--format json --global env")
            } else {
                line.contains("--global env --shell=")
            };
            assert!(invokes, "{shell:?} eval line must invoke ocx global env; got: {line:?}");
        }
    }

    /// Elvish must pass the exporter output to `eval` as a POSITIONAL argument
    /// (`eval (… | slurp)`), not pipe it (`… | slurp | eval`) — the pipe form
    /// gives `eval` zero args and raises an arity mismatch on every shell start,
    /// so the global toolchain env never applied.
    #[test]
    fn global_env_eval_elvish_uses_capture_not_pipe_to_eval() {
        let line = format_global_env_eval(Shell::Elvish, &test_binary());
        let binary = test_binary().to_string_lossy().into_owned();
        assert!(
            line.contains(&format!("eval ('{binary}' --global env --shell=elvish | slurp)")),
            "elvish must capture-then-eval, naming the absolute binary (C-045); got: {line:?}"
        );
        assert!(
            !line.contains("slurp | eval"),
            "elvish must NOT pipe to eval (arity mismatch); got: {line:?}"
        );
    }

    /// Nushell must apply the global env as DATA (`from json` + `load-env`),
    /// never via the no-op `nu -c $in` subprocess (which mutates only a child's
    /// env, so the global toolchain never reached the parent shell). The apply
    /// body is `NU_ENV_APPLY_LOOP`, embedded verbatim, and it dispatches on the entry
    /// modifier type (so a non-PATH `type:path` var prepends, not overwrites).
    #[test]
    fn global_env_eval_nushell_applies_json_via_load_env() {
        let line = format_global_env_eval(Shell::Nushell, &test_binary());
        assert!(
            line.contains("from json"),
            "nushell must parse JSON global env; got: {line:?}"
        );
        assert!(
            line.contains("load-env"),
            "nushell must apply constants via load-env; got: {line:?}"
        );
        assert!(
            line.contains(ocx_setup::shims::NU_ENV_APPLY_LOOP),
            "nushell eval line must embed the shared apply loop verbatim (drift guard); got: {line:?}"
        );
        assert!(
            line.contains(r#"$_ocx_e.kind == "path""#),
            "nushell must dispatch on the entry modifier type, not the key name; got: {line:?}"
        );
        assert!(
            !line.contains("nu -c"),
            "nushell must NOT shell out to a child `nu -c` (no parent env effect); got: {line:?}"
        );
    }

    /// Every nushell apply copy reads only keys `ocx --format json env` emits: the root list key
    /// and each entry field it dereferences. A rename leaves `default []` applying nothing, and
    /// the behavioural rows skip on any host without `nu`, so nothing else goes red.
    #[test]
    fn nushell_apply_reads_the_keys_env_vars_emits() {
        use ocx_package::metadata::env::modifier::ModifierKind;

        use crate::api::data::env::EnvVars;
        use ocx_package::report::EnvEntry;

        let report = EnvVars::new(
            vec![EnvEntry {
                key: "OCX_CROSS_CHECK".to_owned(),
                value: "value".to_owned(),
                kind: ModifierKind::List,
                separator: Some(":".to_owned()),
                package: None,
                source: None,
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let json = serde_json::to_value(&report).expect("EnvVars serializes");
        let (list_key, items) = json
            .as_object()
            .expect("object root")
            .iter()
            .find(|(_, value)| {
                value
                    .as_array()
                    .is_some_and(|array| array.iter().any(|entry| entry["key"] == "OCX_CROSS_CHECK"))
            })
            .expect("one root array holds the entry");
        let entry = items[0].as_object().expect("entry is an object");
        let (kind_field, _) = entry
            .iter()
            .find(|(_, value)| *value == "list")
            .expect("one entry field carries the modifier kind");

        let references = |text: &str, prefix: &str| -> Vec<String> {
            text.split(prefix)
                .skip(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect()
                })
                .collect()
        };
        for (name, text) in [("NU_ENV_APPLY_LOOP", ocx_setup::shims::NU_ENV_APPLY_LOOP)] {
            let roots = references(text, "$_ocx_json.");
            assert!(!roots.is_empty(), "{name} reads no `$_ocx_json` key");
            for root in &roots {
                assert_eq!(
                    root, list_key,
                    "{name} reads `$_ocx_json.{root}`, the report emits `{list_key}`"
                );
            }
            let fields = references(text, "$_ocx_e.");
            assert!(
                text.contains(&format!("$_ocx_e.{kind_field} == ")),
                "{name} must dispatch on the emitted `{kind_field}` field"
            );
            for field in &fields {
                assert!(
                    entry.contains_key(field),
                    "{name} reads `$_ocx_e.{field}`, which no emitted entry carries: {entry:?}"
                );
            }
        }
    }

    /// The plan applier reads only keys the `Plan` wire shape carries: its version, its three root lists and each set
    /// entry's fields. A rename leaves `default []` applying nothing, and the behavioural rows skip on any
    /// host without `nu`, so nothing else goes red.
    #[test]
    fn nushell_plan_apply_reads_the_keys_the_plan_emits() {
        use ocx_package::metadata::env::entry::Entry;
        use ocx_package::metadata::env::modifier::ModifierKind;
        use ocx_shell::shell::reconcile::Plan;

        let plan = Plan {
            v: ocx_shell::shell::reconcile::PLAN_VERSION,
            sets: vec![Entry {
                key: "CFLAGS".to_owned(),
                value: "-g".to_owned(),
                kind: ModifierKind::List,
                separator: Some(" ".to_owned()),
                package: None,
            }],
            removes: vec![("PATH".to_owned(), "/old".to_owned(), None)],
            restores: vec![("K".to_owned(), None)],
        };
        let json = serde_json::to_value(super::PlanDocument {
            plan: &plan,
            messages: &["ocx: m".to_owned()],
        })
        .expect("a plan serializes");
        let root = json.as_object().expect("object root");
        let set = root["sets"][0].as_object().expect("a set is an object");

        let text = ocx_setup::shims::NU_PLAN_APPLY;
        let references = |prefix: &str| -> Vec<String> {
            text.split(prefix)
                .skip(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect()
                })
                .collect()
        };
        let roots = references("$_ocx_plan.");
        assert_eq!(
            roots.len(),
            5,
            "the applier reads the version, the three lists and the messages: {roots:?}"
        );
        for name in &roots {
            assert!(
                root.contains_key(name),
                "the applier reads `$_ocx_plan.{name}`, which the plan lacks"
            );
        }
        let fields = references("$_ocx_e.");
        assert!(!fields.is_empty(), "the applier reads no set field");
        for field in &fields {
            assert!(
                set.contains_key(field),
                "the applier reads `$_ocx_e.{field}`, which no emitted set carries: {set:?}"
            );
        }
        assert_eq!(
            root["removes"][0].as_array().map(Vec::len),
            Some(3),
            "a removal is [key, element, separator]"
        );
        assert_eq!(
            root["restores"][0].as_array().map(Vec::len),
            Some(2),
            "a restore is [key, prior]"
        );
    }

    /// The eval stays gated on an `ocx`-existence probe (not a state guard) for
    /// every shell that has one, so a shell with ocx uninstalled is a clean
    /// no-op rather than an error. Batch has no probe — `FOR /F` runs ocx and a
    /// missing binary simply emits nothing.
    #[test]
    fn global_env_eval_probes_ocx_existence() {
        // The five wrapper-hosting families probe the resolved **path**,
        // never the command name: `command -v` / `type -q` / `Get-Command` all
        // find the shell function named `ocx` that this same stream defines, so
        // a name probe would report "present" for the wrapper rather than for
        // the binary. The three arms that host no wrapper keep their name probe.
        let binary = test_binary();
        let binary = binary.display();
        let probes = [
            (Shell::Bash, format!("[ -x '{binary}' ]")),
            (Shell::Zsh, format!("[ -x '{binary}' ]")),
            (Shell::Dash, format!("[ -x '{binary}' ]")),
            (Shell::Ash, format!("[ -x '{binary}' ]")),
            (Shell::Ksh, format!("[ -x '{binary}' ]")),
            (Shell::Fish, format!("test -x '{binary}'")),
            (Shell::PowerShell, format!("[System.IO.File]::Exists('{binary}')")),
            // A path test, not a name lookup: elvish hosts an `ocx`
            // wrapper function, and `has-external` would find it.
            (Shell::Elvish, format!("?(test -x '{binary}')")),
            (Shell::Nushell, "which ocx".to_owned()),
        ];
        for (shell, probe) in probes {
            let line = format_global_env_eval(shell, &test_binary());
            assert!(
                line.contains(&probe),
                "{shell:?} eval line must probe ocx via `{probe}`; got: {line:?}"
            );
        }
    }

    /// The pwsh eval line must capture the exporter output, collapse it with
    /// `Out-String`, and only `Invoke-Expression` it when non-empty — otherwise
    /// `Invoke-Expression $null` throws on every shell start with no toolchain
    /// (regression: TODO "First" bug).
    #[test]
    fn global_env_eval_powershell_guards_against_null_output() {
        let line = format_global_env_eval(Shell::PowerShell, &test_binary());
        assert!(
            line.contains("Out-String"),
            "pwsh eval line must pipe exporter output through Out-String; got: {line:?}"
        );
        assert!(
            !line.contains("Invoke-Expression (&"),
            "pwsh eval line must NOT pass `(& ocx …)` directly to Invoke-Expression \
             (yields $null when empty → bind error); got: {line:?}"
        );
        // The Invoke-Expression must be guarded by a non-empty check on the
        // captured variable.
        assert!(
            line.contains("if ($__ocx_global_env) { Invoke-Expression $__ocx_global_env }"),
            "pwsh eval line must guard Invoke-Expression on non-empty output; got: {line:?}"
        );
    }

    /// `Test-Path` globs `[`/`]` in a path; the existence probe is a .NET call.
    #[test]
    fn global_env_eval_powershell_does_not_use_test_path() {
        let line = format_global_env_eval(Shell::PowerShell, std::path::Path::new("/opt/[x]/ocx"));
        assert!(!line.contains("Test-Path"), "{line:?}");
        assert!(line.contains("[System.IO.File]::Exists('/opt/[x]/ocx')"), "{line:?}");
    }

    /// A non-ASCII binary path rides as `[char]` escapes: the line is evaluated by a Windows PowerShell
    /// that reads it in the ANSI code page.
    #[test]
    fn global_env_eval_powershell_escapes_a_non_ascii_binary_path() {
        let line = format_global_env_eval(Shell::PowerShell, std::path::Path::new("/opt/\u{4E2D}\u{6587}/ocx"));
        assert!(line.is_ascii(), "{line:?}");
        let literal = "('/opt/'+[char]0x4E2D+[char]0x6587+'/ocx')";
        assert!(
            line.contains(&format!("[System.IO.File]::Exists({literal})")),
            "{line:?}"
        );
        assert!(line.contains(&format!("(& {literal} --global env")), "{line:?}");
    }

    // ── Inline completion generation ────────────────────────────────────────

    /// Shells with a clap_complete backend produce a non-empty inline script;
    /// the rest opt out (no backend → no completion emitted).
    #[test]
    fn generate_completion_inline_covers_clap_shells_only() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::Elvish, Shell::PowerShell] {
            let script =
                generate_completion_inline(shell).unwrap_or_else(|| panic!("{shell:?} must produce a completion"));
            assert!(!script.is_empty(), "{shell:?} completion must be non-empty");
        }
        for shell in [Shell::Ash, Shell::Ksh, Shell::Dash, Shell::Batch, Shell::Nushell] {
            assert!(
                completion_clap_shell(shell).is_none() && generate_completion_inline(shell).is_none(),
                "{shell:?} has no clap_complete backend and must opt out"
            );
        }
    }

    /// The zsh completion self-loads `compinit` before clap's trailing
    /// `compdef`, so it works even when sourced before the user's own
    /// `compinit` (e.g. from `.zprofile`).
    #[test]
    fn zsh_completion_guards_compinit_before_compdef() {
        let script = generate_completion_inline(Shell::Zsh).expect("zsh has a backend");
        let guard = script
            .find("autoload -Uz compinit")
            .expect("zsh completion must self-load compinit");
        let compdef = script
            .rfind("compdef _ocx ocx")
            .expect("zsh completion must call compdef");
        assert!(guard < compdef, "the compinit guard must precede the compdef call");
    }

    /// The PowerShell completion must lead with `using namespace` so that, when
    /// emitted first into the activation stream, `Invoke-Expression` accepts it
    /// (valid only as the first statement; verified on WinPS 5.1 and pwsh 7).
    #[test]
    fn powershell_completion_leads_with_using_namespace() {
        let script = generate_completion_inline(Shell::PowerShell).expect("pwsh has a backend");
        let first = script.trim_start().lines().next().unwrap_or_default();
        assert!(
            first.starts_with("using namespace"),
            "pwsh completion must lead with `using namespace`; got: {first:?}"
        );
    }

    /// No completion output may contain non-ASCII bytes (ASCII guard, G4).
    ///
    /// clap embeds CLI help text into every completion script. A stray Unicode
    /// character (e.g. `→`) is invisible on UTF-8 shells but corrupts on Windows
    /// PowerShell 5.1, which decodes the captured activation stream with the
    /// console codepage — turning `→` into mojibake whose stray quote byte breaks
    /// the surrounding single-quoted PowerShell string. Keeping help ASCII makes
    /// the inline stream robust on every shell. If this fails, find the offending
    /// `#[arg]`/`#[command(about=...)]` help text and replace the non-ASCII
    /// character (e.g. `→` -> `->`).
    #[test]
    fn completion_output_is_ascii_for_all_shells() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::Elvish, Shell::PowerShell] {
            let script = generate_completion_inline(shell).expect("backend present");
            let bad = script.bytes().position(|byte| !byte.is_ascii());
            assert!(
                bad.is_none(),
                "{shell:?} completion must be ASCII-only; first non-ASCII byte at offset {:?}. \
                 Find the help text with a non-ASCII char and replace it (e.g. `→` -> `->`).",
                bad
            );
        }
    }

    // ── Completion interactivity gate ──────────────────────────────────────
    //
    // The gate decision (flags + `OCX_NO_COMPLETION` + interactivity) now lives
    // in `options::Completion::enabled` and is unit-tested there. `execute` just
    // honours the resolved boolean before calling `generate_completion_inline`.

    /// `ocx_install_bin_path` must return a path ending with `current/content/bin`.
    #[test]
    fn ocx_install_bin_path_structure() {
        use ocx_store::file_structure::FileStructure;
        let fs = FileStructure::with_root(PathBuf::from("/tmp/ocx_home"));
        let bin_path = fs.ocx_install_bin_path();
        assert!(
            bin_path.ends_with(Path::new("current/content/bin")),
            "bin path must end with current/content/bin; got: {bin_path:?}"
        );
        assert!(
            bin_path.starts_with("/tmp/ocx_home/symlinks"),
            "bin path must be rooted under $OCX_HOME/symlinks; got: {bin_path:?}"
        );
    }
}

#[cfg(test)]
mod login_stream_tests {
    use super::{ActivateMode, LoginStream, activation_lines};
    use ocx_shell::shell::Shell;
    use std::path::PathBuf;

    /// Under an enclosing `ocx exec` the login stream registers the hook (so a `cd` out reconciles)
    /// but changes no environment.
    #[test]
    fn exec_owned_login_stream_registers_the_hook_and_changes_no_environment() {
        let bin = PathBuf::from("/tmp/ocx_home/bin");
        let toolchain = PathBuf::from("/tmp/ocx_home/toolchain/active/bin");
        let hook_binary = bin.join("ocx");
        let lines = |activate, apply_env| {
            activation_lines(&LoginStream {
                shell: Shell::Bash,
                bin_path: &bin,
                adds_ocx: true,
                toolchain_bin: &toolchain,
                activate,
                apply_env,
                completion: None,
                hook_binary: Some(&hook_binary),
                wrapper_binary: None,
                watch: &ocx_shell::shell::reconcile::WatchSet::default(),
                seed: None,
            })
            .join("\n")
        };
        for (activate, added) in [
            (ActivateMode::Env, "--global self activate"),
            (ActivateMode::Bin, "--global self activate"),
        ] {
            let owned = lines(activate, false);
            for environment in [added, "export PATH="] {
                assert!(
                    !owned.contains(environment),
                    "exec-owned stream must change no environment; got: {owned}"
                );
                assert!(
                    lines(activate, true).contains(environment),
                    "control: the applying stream does emit `{environment}`"
                );
            }
            assert!(
                owned.contains("--reconcile"),
                "the hook must still be registered; got: {owned}"
            );
        }
    }
}

#[cfg(test)]
mod reconcile_tests {
    use std::path::{Path, PathBuf};

    use std::ffi::OsStr;

    use clap::{CommandFactory as _, Parser as _};
    use ocx_config::env::Env;
    use ocx_config::exec_state::{self, ExecState, Inherited, SessionCache, Truncation};
    use ocx_console::Theme;
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;
    use ocx_project::LockCurrency;
    use ocx_shell::shell::Shell;
    use ocx_shell::shell::coexistence::{Observation, Tool, Yield};

    use ocx_package_manager::activation::{
        self as activation, Outcome, ProjectIdentity, SessionError, SessionPath, next_state, plan_for_state,
        state_is_stat_only, yield_messages,
    };

    use super::{ActivateMode, SelfActivate, activation_lines, ocx_binary_path, reconcile_lines};

    /// The uncoloured theme. These assertions are about the shell statements
    /// the stream emits, and an escape sequence inside an expected string would
    /// only make them harder to read; the coloured summary line is proved where
    /// it is built, in `shell::reconcile::plan`.
    fn plain() -> Theme {
        Theme::new(false)
    }

    /// The state of a shell past its first prompt, which alone prints.
    fn later() -> ExecState {
        let mut state = ExecState::default();
        state.session.fp = "fp-0".to_owned();
        state
    }

    const ALL_SHELLS: [Shell; 10] = [
        Shell::Ash,
        Shell::Ksh,
        Shell::Dash,
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::PowerShell,
        Shell::Batch,
        Shell::Elvish,
        Shell::Nushell,
    ];

    fn constant(key: &str, value: &str) -> Entry {
        Entry {
            key: key.to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Constant,
            separator: None,
            package: None,
        }
    }

    fn identity() -> ProjectIdentity {
        ProjectIdentity {
            config_path: ocx_test_support::paths::abs("/work/acme/ocx.toml"),
            dir: ocx_test_support::paths::abs("/work/acme"),
            key: "a1b2c3d4e5f60718".to_owned(),
        }
    }

    fn outcome(global: Vec<Entry>, project: Vec<Entry>, slot: Option<ProjectIdentity>) -> Outcome {
        Outcome {
            adds_ocx: true,
            // The host's two directories, spelled as literals here on
            // purpose: these tests own no `FileStructure`, and what they assert
            // is the *rendering* of an outcome, never how one is minted.
            session: SessionPath {
                global_bin: PathBuf::from("/tmp/ocx_home/toolchain/bin"),
                install_bin: bin_dir(),
            },
            global,
            project,
            global_identities: None,
            project_identities: None,
            owned_home: None,
            resolved: slot.is_some(),
            slot,
            inert: false,
            global_only: false,
            spelled_for: None,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    fn bin_dir() -> PathBuf {
        PathBuf::from("/tmp/ocx_home/symlinks/ocx_sh/ocx/cli/current/content/bin")
    }

    /// The other of the two session directories — `$OCX_HOME/toolchain/active/bin`,
    /// the global rendered toolchain's trampolines.
    fn toolchain_bin_dir() -> PathBuf {
        PathBuf::from("/tmp/ocx_home/toolchain/bin")
    }

    /// The `PATH` a shell holds once the two session directories are
    /// already applied — i.e. every prompt after a session's first, and what
    /// `ocx self setup` leaves behind at session level.
    ///
    /// Spelled in the order the desired set's fold leaves them
    /// (`$OCX_HOME/toolchain/active/bin` frontmost), because that is what
    /// makes the fold a genuine no-op: `plan`'s settling test asks whether
    /// applying the desired set to this environment changes it, and an
    /// environment holding the same two directories in the other order still
    /// moves.
    fn settled_env() -> Env {
        let mut env = Env::clean();
        env.set(
            "PATH",
            std::env::join_paths([toolchain_bin_dir().as_os_str(), bin_dir().as_os_str()]).expect("the seed joins"),
        );
        env
    }

    /// The login stream in the ladder's floor mode, which is what every
    /// assertion written before the `activate` gate existed assumed.
    fn startup_stream(shell: Shell, hook: bool) -> Vec<String> {
        startup_stream_in(shell, hook, ActivateMode::Env)
    }

    /// The login stream under a stated global `activate` mode.
    fn startup_stream_in(shell: Shell, hook: bool, activate: ActivateMode) -> Vec<String> {
        let bin = bin_dir();
        let binary = hook.then(|| ocx_binary_path(&bin));
        activation_lines(&super::LoginStream {
            shell,
            bin_path: &bin,
            adds_ocx: true,
            toolchain_bin: &toolchain_bin_dir(),
            activate,
            apply_env: true,
            completion: super::generate_completion_inline(shell).as_deref(),
            hook_binary: binary.as_deref(),
            wrapper_binary: None,
            watch: &ocx_shell::shell::reconcile::WatchSet::sample(vec![PathBuf::from("/work/acme/ocx.lock")]),
            seed: None,
        })
    }

    // ── grammar ──────────────────────────────────────────────────────

    /// The flag surface parses: `--reconcile` (hidden), and the paired
    /// `--hook` / `--no-hook`, which are POSIX last-wins rather than an error.
    #[test]
    fn c041_the_flag_surface_parses_with_posix_last_wins() {
        let reconcile = SelfActivate::parse_from(["self-activate", "--shell=bash", "--reconcile"]);
        assert!(reconcile.reconcile, "--reconcile must set the per-prompt entry point");

        let plain = SelfActivate::parse_from(["self-activate", "--shell=bash"]);
        assert!(!plain.reconcile, "--reconcile is opt-in, never the default");

        // Combining both is not an error (the `git --[no-]verify` idiom); the
        // last one wins. Resolution itself is `options::hook`'s and is tested
        // there — this asserts only that the pair is accepted here.
        SelfActivate::parse_from(["self-activate", "--shell=bash", "--no-hook", "--hook"]);
        SelfActivate::parse_from(["self-activate", "--shell=bash", "--hook", "--no-hook"]);
    }

    /// `--reconcile` is hidden at flag level, following the shipped
    /// `command/login.rs` precedent. It is machine surface: the emitted hook
    /// body types it, a user never does.
    #[test]
    fn c041_reconcile_is_hidden_from_help() {
        let hidden = SelfActivate::command()
            .get_arguments()
            .find(|argument| argument.get_id() == "reconcile")
            .expect("the --reconcile flag must exist")
            .is_hide_set();
        assert!(hidden, "--reconcile must be hidden (C-041)");
    }

    /// Rung 5, end to end from argv: the flag the shims emit reaches the
    /// auto rung's input, and the probe still decides when no flag arrives.
    ///
    /// The struct-level ladder is pinned in `options/interactive.rs`; what this
    /// adds is the wiring — a pair that parsed but was never read, or was read
    /// with the probe's value substituted, would pass there and fail here. The
    /// probe operand is supplied as a literal in both directions, so neither
    /// case can be satisfied by the ambient terminal state of the test runner.
    #[test]
    fn c038_the_interactivity_pair_decides_the_auto_rung_over_the_probe() {
        for (argument, probed, expected) in [("--interactive", false, true), ("--no-interactive", true, false)] {
            let parsed = SelfActivate::parse_from(["self-activate", "--shell=bash", argument]);
            assert_eq!(
                parsed.interactive.resolve(probed),
                expected,
                "{argument} must decide the auto rung over a probe answering {probed}"
            );
        }

        // No flag — the not-yet-refreshed shim, and a direct invocation at a
        // prompt. Rung 5 falls back to the probe, in both directions.
        let bare = SelfActivate::parse_from(["self-activate", "--shell=bash"]);
        assert_eq!(
            (bare.interactive.resolve(true), bare.interactive.resolve(false)),
            (true, false),
            "with no flag the probe must decide, both ways"
        );

        // Last-wins, as with every paired toggle here.
        let last_wins =
            SelfActivate::parse_from(["self-activate", "--shell=bash", "--no-interactive", "--interactive"]);
        assert!(
            last_wins.interactive.resolve(false),
            "`--no-interactive --interactive` must resolve interactive (POSIX last-wins)"
        );
    }

    /// Both interactivity flags are hidden: machine surface the shims
    /// emit, never something a user types.
    #[test]
    fn c038_the_interactivity_pair_is_hidden_from_help() {
        for id in ["interactive", "no_interactive"] {
            assert!(
                SelfActivate::command()
                    .get_arguments()
                    .find(|argument| argument.get_id() == id)
                    .unwrap_or_else(|| panic!("the {id} flag must exist"))
                    .is_hide_set(),
                "{id} must be hidden"
            );
        }
    }

    // ── startup emission order ─────────────────────────────────

    /// The completion block must **lead** the stream: clap_complete's
    /// PowerShell output opens with `using namespace`, which
    /// `Invoke-Expression` accepts only as the first statement.
    #[test]
    fn c043_the_completion_block_leads_the_stream() {
        let stream = startup_stream(Shell::PowerShell, true);
        assert!(
            stream[0].trim_start().starts_with("using namespace"),
            "the pwsh completion block must be the first statement; got: {:?}",
            stream[0].lines().next()
        );
    }

    /// Order across the whole stream: completion, then the PATH
    /// prepend, then the recorded global tier, then the per-prompt hook, then the
    /// wrapper. The hook body invokes the resolved binary, so it must not
    /// precede the PATH prepend it shares a stream with.
    #[test]
    fn c043_startup_emission_order_is_completion_path_global_hook_wrapper() {
        let stream = startup_stream(Shell::Bash, true);
        let index = |needle: &str| {
            stream
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("no emitted line contains {needle:?}; stream: {stream:#?}"))
        };

        let completion = index("complete -F");
        let path = index("export PATH=");
        let global = index("--global self activate --reconcile --shell=bash");
        let hook = index("__ocx_prompt_hook() {");
        // `\nocx() {` and not `ocx() {`: clap's bash completion defines
        // `_ocx() {`, which the shorter needle matches first — a false green
        // that would have reported the wrapper as leading the stream.
        let wrapper = index("\nocx() {");

        assert!(completion < path, "completions lead the stream");
        assert!(path < global, "the PATH prepend precedes the global tier");
        assert!(global < hook, "the hook registers after the env is in place");
        assert!(hook < wrapper, "the wrapper follows its own hook");
    }

    /// With the hook disabled, the activation stream carries neither a
    /// registration nor a wrapper, and the rest of the stream is unchanged.
    #[test]
    fn c038_a_disabled_hook_emits_no_registration_and_no_wrapper() {
        let with = startup_stream(Shell::Bash, true);
        let without = startup_stream(Shell::Bash, false);

        assert!(
            with.iter().any(|line| line.contains("__ocx_prompt_hook")),
            "the enabled stream must register the hook"
        );
        assert!(
            !without.iter().any(|line| line.contains("__ocx_prompt_hook")),
            "a disabled hook must emit no registration"
        );
        assert!(
            !without.iter().any(|line| line.contains("\nocx() {")),
            "a disabled hook must emit no wrapper - it would have no stamp to refresh"
        );
        assert_eq!(
            with.len() - 3,
            without.len(),
            "disabling the hook must drop exactly the gate reset, the registration and the wrapper"
        );
    }

    // ── the startup path emits no diagnostics at all ─────────────────

    /// **No** message rides the startup path, on any arm. Not a
    /// conditionally suppressed one: the channel does not exist there. p10k
    /// treats any console output during zsh initialisation as an error, and
    /// pwsh's `$ErrorActionPreference = 'Stop'` is the same class; deferring
    /// every message by one prompt removes the class rather than sniffing one
    /// consumer of it.
    #[test]
    fn a021_the_startup_stream_carries_no_message_on_any_arm() {
        for shell in ALL_SHELLS {
            let stream = startup_stream(shell, true).join("\n");
            // The needle is **derived from that arm's own `emit_message`**, not
            // a hardcoded list: `Shell::emit_message` has six distinct forms and
            // a three-needle list silently exempts elvish (`echo '…' >&2`), so a
            // startup diagnostic added on that arm alone would pass green.
            // Batch returns `None` — it hosts no hook and no message channel.
            let Some(probe) = shell.emit_message("__ocx_probe__") else {
                continue;
            };
            // Compare on the statement's shape, not its payload: strip the
            // probe text and require the surrounding form to be absent.
            let form = probe.replace("__ocx_probe__", "");
            let (prefix, _) = form.split_once("''").unwrap_or((form.as_str(), ""));
            assert!(
                !prefix.is_empty(),
                "{shell:?}: the derived needle must not be empty, or this sweep is vacuous"
            );
            assert!(
                !stream.contains(prefix),
                "{shell:?} startup stream must carry no diagnostic ({prefix:?} found) - A-21 \
                 deletes the startup channel outright rather than suppressing it"
            );
        }
    }

    // ── cross-version safety ─────────────────────────────────

    /// The emitted hook **probe-guards the binary** and **discards the
    /// reconcile call's stderr**. A rollback to a pre-hook ocx then
    /// prints nothing at all instead of a clap usage error once per prompt in
    /// every open terminal, and a deleted binary is a silent no-op.
    #[test]
    fn c041_s029_s030_the_emitted_hook_probe_guards_and_discards_stderr() {
        let stream = startup_stream(Shell::Bash, true).join("\n");
        assert!(
            stream.contains("self activate --reconcile"),
            "the hook must invoke the per-prompt entry point"
        );
        assert!(
            stream.contains("2>/dev/null"),
            "the reconcile call's stderr must be discarded (S-030)"
        );
        let binary = ocx_binary_path(&bin_dir());
        assert!(
            stream.contains(&format!("[ -x '{}' ]", Shell::Bash.command_word(&binary))),
            "the hook must probe-guard the resolved binary (S-029); got: {stream}"
        );
    }

    /// The hook resolves through `current`, unconditionally. No emitted
    /// line reads `OCX_BINARY_PIN`: the pin's consumers are all re-entrant
    /// invocations, and the interactive shell's own top-level resolution is
    /// upstream of that mechanism.
    #[test]
    fn a034_no_emitted_line_reads_the_binary_pin() {
        for shell in ALL_SHELLS {
            let stream = startup_stream(shell, true).join("\n");
            assert!(
                !stream.contains("OCX_BINARY_PIN"),
                "{shell:?} must not read OCX_BINARY_PIN in an emitted body (A-34)"
            );
        }
    }

    /// The hook invokes the **resolved absolute** binary, never the
    /// bare name: the wrapper is named `ocx` and `command -v ocx` finds
    /// functions, so a bare call inside the emitted stream would run the
    /// wrapper inside a command substitution.
    #[test]
    fn c045_the_hook_and_wrapper_call_the_resolved_absolute_binary() {
        let binary = ocx_binary_path(&bin_dir());
        let stream = startup_stream(Shell::Bash, true).join("\n");
        assert!(
            stream.contains(&Shell::Bash.command_word(&binary)),
            "the emitted hook must name the resolved absolute binary; got: {stream}"
        );
    }

    // ── the negative-consent cache ──────────────────────────────────

    /// **Only** the negative verdict is cached. An `Activate`
    /// verdict is re-derived every prompt; reading one back from the state would
    /// make it a consent input.
    /// EC-FP-007 — the verdict is recomputed every prompt; nothing caches it across runs.
    #[test]
    fn c042_c007_an_activate_verdict_is_never_cached() {
        let mut state = ExecState::default();
        state.session.fp = "fp-1".to_owned();

        state.session.verdict = None;
        assert!(
            !state_is_stat_only(&state, "fp-1"),
            "a state with no cached verdict must re-derive consent"
        );

        // And nothing this command writes ever puts one there.
        let active = next_state(
            &ExecState::default(),
            &outcome(Vec::new(), Vec::new(), Some(identity())),
            &Env::clean(),
            "fp-1",
        );
        assert_eq!(active.session.verdict, None, "an active project caches no verdict");

        let mut refused = outcome(Vec::new(), Vec::new(), None);
        refused.inert = true;
        let refused = next_state(&ExecState::default(), &refused, &Env::clean(), "fp-1");
        assert_eq!(
            refused.session.verdict,
            Some(exec_state::Verdict::Inert),
            "the refusal is the one verdict the state caches"
        );
    }

    /// `L ⊆ emittable(D)`: the ledger records only what an arm can emit.
    ///
    /// `plan` refuses these entries, so nothing about them ever reaches the
    /// shell. A ledger that recorded them anyway would claim ocx owns a key it
    /// can never remove — and for `PATH` it would hand the whole
    /// variable's restore to a prior captured from an apply that never happened.
    ///
    /// Red state: build `global`/`applied` from `outcome.global` /
    /// `outcome.project` directly, and every row below appears in the ledger.
    #[test]
    fn a010_the_ledger_records_only_what_an_arm_can_emit() {
        let refused = vec![
            // A forged or mistaken constant claim on the one variable
            // whose restore would overwrite everything the shell holds.
            constant("PATH", "/only/mine"),
            // The four `is_emittable` classes: an invalid key, a path-kind value
            // carrying the separator, an empty element, an element with a newline.
            constant("2FOO", "x"),
            Entry {
                key: "TOOLS".to_owned(),
                value: format!("/a{}/b", ocx_launch::PATH_SEPARATOR),
                kind: ModifierKind::Path,
                separator: None,
                package: None,
            },
            Entry {
                key: "OPTS".to_owned(),
                value: String::new(),
                kind: ModifierKind::List,
                separator: Some(" ".to_owned()),
                package: None,
            },
            Entry {
                key: "NOTES".to_owned(),
                value: "a\nb".to_owned(),
                kind: ModifierKind::List,
                separator: Some(" ".to_owned()),
                package: None,
            },
        ];
        let kept = constant("JAVA_HOME", "/opt/jdk");

        let mut global = refused.clone();
        global.push(kept.clone());
        let mut project = refused.clone();
        project.push(kept.clone());

        let state = next_state(
            &ExecState::default(),
            &outcome(global, project, Some(identity())),
            &Env::clean(),
            "fp-1",
        );

        let recorded: Vec<&str> = state.applied.iter().map(|record| record.key.as_str()).collect();
        assert_eq!(
            recorded,
            ["JAVA_HOME", "JAVA_HOME"],
            "only the emittable entry may reach L, in both scopes: {recorded:?}"
        );
    }

    /// P2 — the walk resolving **no project** is the second cached negative
    /// verdict, and it is the overwhelmingly common `cd`.
    ///
    /// Measured on a real bash with the real emitted hook: 21.3 ms per `cd` in a
    /// non-project directory against 4.5 ms in an inert one, the whole gap being
    /// `Context::try_init` + `resolve_global_pinned_env` + a full plan that
    /// composes nothing but the global tier — which the fingerprint already
    /// proves unchanged.
    ///
    /// Red state: `verdict: outcome.inert.then_some(Verdict::Inert)`, the
    /// two-way form, which leaves `verdict == None` here.
    #[test]
    fn p2_a_walk_that_resolved_no_project_caches_a_noproject_verdict() {
        let none = next_state(
            &ExecState::default(),
            &outcome(Vec::new(), Vec::new(), None),
            &Env::clean(),
            "fp-1",
        );
        assert_eq!(
            none.session.verdict,
            Some(exec_state::Verdict::NoProject),
            "no project resolved is cacheable and is not consent-derived"
        );
        assert!(
            state_is_stat_only(&none, "fp-1"),
            "and the next prompt in the same directory answers from stats alone"
        );
        assert!(
            !state_is_stat_only(&none, "fp-2"),
            "`project_dir` is folded into the fingerprint, so entering any project expires it"
        );
    }

    /// P2's boundary — a project that *was* resolved but yielded to direnv/mise
    /// leaves `slot: None` exactly as the no-project walk does, and must **not**
    /// be cached: the yield is decided by an env sentinel
    /// (`DIRENV_DIR`/`MISE_SHELL`) that `fingerprint` does not fold, so a cached
    /// verdict would survive the sentinel going away.
    ///
    /// This is the whole reason `Outcome` carries `resolved` rather than reading
    /// `slot.is_some()`.
    #[test]
    fn p2_a_yielded_project_is_never_cached() {
        let mut yielded = outcome(Vec::new(), Vec::new(), None);
        yielded.resolved = true;
        let state = next_state(&ExecState::default(), &yielded, &Env::clean(), "fp-1");
        assert_eq!(
            state.session.verdict, None,
            "a yield is not expirable by the watch set, so it caches nothing"
        );
        assert!(!state_is_stat_only(&state, "fp-1"));
    }

    // ── the yield behaviour ──────────────────────────────────

    /// **Renderer half only** — one info line per observed tool.
    ///
    /// This hand-builds its `Yield` and never calls `coexistence::detect`, so it
    /// pins exactly one property: the renderer fans out over every observation
    /// rather than reporting only the first. Its red state is `.take(1)` in
    /// `yield_messages`.
    ///
    /// It does **not** and cannot detect an `elif` between the two sentinel
    /// checks — that lives across a seam this test does not cross, and is
    /// guarded by `coexistence::tests::detect_both_sentinels_fire_independently_a37`
    /// (`coexistence.rs:227`), which sets both env sentinels for real.
    #[test]
    fn a037_both_yield_sentinels_produce_one_line_each() {
        let yielded = Yield {
            observed: vec![
                Observation {
                    tool: Tool::Direnv,
                    signal: "DIRENV_DIR=/work/acme".to_owned(),
                },
                Observation {
                    tool: Tool::Mise,
                    signal: "MISE_SHELL=bash".to_owned(),
                },
            ],
        };

        let messages = yield_messages(&yielded);

        assert_eq!(
            messages.len(),
            2,
            "both live tools must each get their own line (A-37); got: {messages:#?}"
        );
        assert!(
            messages[0].contains("direnv") && messages[0].contains("DIRENV_DIR=/work/acme"),
            "the direnv line names the tool and the signal observed; got: {:?}",
            messages[0]
        );
        assert!(
            messages[1].contains("mise") && messages[1].contains("MISE_SHELL=bash"),
            "the mise line names the tool and the signal observed; got: {:?}",
            messages[1]
        );
    }

    /// Yielding narrows `desired` to the **global** scope and reverts
    /// the project scope already applied. No new planner arm is needed:
    /// narrowing `desired` and leaving the slot empty makes the existing
    /// retirement rule retire the project's recorded constants subtractively.
    #[test]
    fn c049_a_yield_narrows_desired_to_global_and_reverts_the_project_scope() {
        // Prompt 1: global sets JAVA_HOME; the project additionally sets a key
        // the global scope never declares, so its revert is a genuine revert
        // rather than a re-apply of global's own value.
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("CARGO_HOME", "/proj/cargo")],
            Some(identity()),
        );
        let mut before = Env::clean();
        before.set("CARGO_HOME", "/home/u/.cargo");
        let ledger = next_state(&ExecState::default(), &applied, &before, "fp-1");

        // Prompt 2: direnv is live for this directory, so only the global scope
        // is desired and the project slot retires.
        let mut yielded = outcome(applied.global.clone(), Vec::new(), None);
        yielded.messages = yield_messages(&Yield {
            observed: vec![Observation {
                tool: Tool::Direnv,
                signal: "DIRENV_DIR=/work/acme".to_owned(),
            }],
        });

        let mut current = Env::clean();
        current.set("JAVA_HOME", "/global/java");
        current.set("CARGO_HOME", "/proj/cargo");
        let plan = plan_for_state(&ledger, &yielded, &[Path::new("/tmp/ocx_home")], &current);

        assert_eq!(
            plan.restores,
            vec![("CARGO_HOME".to_owned(), Some("/home/u/.cargo".to_owned()))],
            "narrowing desired to the global scope must revert the project's own constant"
        );
        assert!(
            plan.sets.iter().all(|entry| entry.key != "CARGO_HOME"),
            "a yielded prompt must not re-apply the project scope"
        );
        let lines = reconcile_lines(Shell::Bash, &ledger, "fp-2", None, &yielded, &plan, &current, &plain()).0;
        assert!(
            lines.iter().any(|line| line.contains("direnv manages this directory")),
            "the yield line rides the reconcile run; got: {lines:#?}"
        );
    }

    /// A deferred diagnostic is announced on the prompt that produced
    /// it and **not** on the ones that merely still hold the same condition.
    ///
    /// Run over all three of the reconciler's message sources, because they
    /// reach `message_lines` through one field and a fix for one is a fix for
    /// all of them: the direnv/mise yield line, the withheld-`[env]` hint, and
    /// the managed tier's dropped-consent-payload reason. None of the three
    /// rides a cacheable verdict — an `Activate` verdict never is and a
    /// yield hangs off an env sentinel `fp` does not fold — so the reconciler
    /// genuinely recomposes and re-derives every one of them every prompt. This
    /// repo's own `.envrc` puts the first case in front of the owner.
    ///
    /// Red state: drop the `next.messages_fp != previous.messages_fp` guard in
    /// `message_lines` and the second prompt repeats the line verbatim.
    #[test]
    fn a021_a_message_is_announced_once_and_not_on_every_later_prompt() {
        let cases: [(&str, String); 3] = [
            (
                "direnv manages this directory",
                yield_messages(&Yield {
                    observed: vec![Observation {
                        tool: Tool::Direnv,
                        signal: "DIRENV_DIR=/work/acme".to_owned(),
                    }],
                })
                .remove(0),
            ),
            (
                "its [env] is not applied",
                "ocx: /work/acme: its [env] is not applied - a namespaces grant covers packages only; run `ocx pull` \
                 here once, or add the directory to `[shell.consent] paths`"
                    .to_owned(),
            ),
            (
                "[shell.consent] payload",
                "ocx: the managed tier dropped a [shell.consent] payload".to_owned(),
            ),
        ];

        for (label, message) in cases {
            let mut steady = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
            steady.messages = vec![message.clone()];

            // Prompt 1 — the condition is new, so the line is owed.
            let current = Env::clean();
            let first = plan_for_state(&later(), &steady, &[Path::new("/tmp/ocx_home")], &current);
            let announced = reconcile_lines(Shell::Bash, &later(), "fp-1", None, &steady, &first, &current, &plain()).0;
            assert!(
                announced.iter().any(|line| line.contains(label)),
                "{label}: the prompt that produced the condition must say so; got: {announced:#?}"
            );
            let recorded = next_state(&later(), &steady, &current, "fp-1");

            // Prompt 2 — same condition, same message, nothing else moved.
            let mut settled = Env::clean();
            settled.set("JAVA_HOME", "/global/java");
            let second = plan_for_state(&recorded, &steady, &[Path::new("/tmp/ocx_home")], &settled);
            let repeated = reconcile_lines(
                Shell::Bash,
                &recorded,
                "fp-2",
                None,
                &steady,
                &second,
                &settled,
                &plain(),
            )
            .0;
            assert!(
                !repeated.iter().any(|line| line.contains(label)),
                "{label}: an unchanged condition is not a new event; got: {repeated:#?}"
            );

            // The non-vacuity twin: the suppression is keyed on the message
            // set, not on "the second prompt is always quiet". A *different*
            // message on the same condition is announced again.
            let mut changed = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
            changed.messages = vec![format!("{message} (and mise too)")];
            let third = plan_for_state(&recorded, &changed, &[Path::new("/tmp/ocx_home")], &settled);
            let announced_again = reconcile_lines(
                Shell::Bash,
                &recorded,
                "fp-2",
                None,
                &changed,
                &third,
                &settled,
                &plain(),
            )
            .0;
            assert!(
                announced_again.iter().any(|line| line.contains("and mise too")),
                "{label}: a message that changed is news again; got: {announced_again:#?}"
            );
        }
    }

    /// A stale or absent project lock is **reported**, not exited on,
    /// and reporting it does not tear the applied scope down.
    ///
    /// Both halves matter and neither implies the other. Propagating the error
    /// exits 65 with an empty stdout and a stderr the emitted hook discards, so
    /// the environment stops tracking the project with nothing said — but
    /// recovering by planning against an outcome that has no project scope
    /// would *revert* it, which is the same mid-`git checkout` teardown refused
    /// for an indeterminate walk. So: the line is emitted, the carrier comes
    /// back with the project scope intact, and no plan line is written at all.
    ///
    /// Red state for the first assertion: restore `session(...).await?` and the
    /// refusal never reaches an emitter. For the second: rebuild the
    /// state with `next_state` instead of carrying it forward and the project scope
    /// disappears from the carrier.
    #[test]
    fn a021_a_stale_lock_is_reported_and_the_applied_scope_is_retained() {
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("CARGO_HOME", "/proj/cargo")],
            Some(identity()),
        );
        let mut before = Env::clean();
        before.set("CARGO_HOME", "/home/u/.cargo");
        let ledger = next_state(&ExecState::default(), &applied, &before, "fp-1");
        assert!(
            ledger.applied.iter().any(|record| record.key == "CARGO_HOME"),
            "the fixture must have an applied project scope, or the retention assertion is vacuous"
        );

        let error = SessionError::from(LockCurrency::Stale {
            lock_path: PathBuf::from("/work/acme/ocx.lock"),
        });
        let lines = super::refusal_lines(Shell::Bash, &ledger, refusal(&error), None);

        assert!(
            lines
                .iter()
                .any(|line| line.contains("ocx.lock is stale") && line.contains("run `ocx lock`")),
            "the prompt must say what broke and what fixes it; got: {lines:#?}"
        );
        assert!(
            !lines
                .iter()
                .any(|line| line.contains("unset ") || line.contains("CARGO_HOME=")),
            "a refusal emits no plan at all — reverting here is the teardown the fail-safe exists to stop; got: \
             {lines:#?}"
        );

        // The carrier still carries the project scope, so the *next* prompt can
        // still revert it. Read back from the emitted line rather than from the
        // in-memory ledger: the emitted value is what the shell will hand back.
        let carrier = lines
            .iter()
            .find(|line| line.contains(ocx_env::__OCX_ENV_STATE.name))
            .and_then(|line| line.split('\'').nth(1))
            .expect("the refusal re-emits the carrier");
        let decoded = decode_state(carrier);
        assert_eq!(
            decoded.applied, ledger.applied,
            "the applied project scope must survive a refusal verbatim"
        );
        assert_eq!(decoded.session.fp, ledger.session.fp, "a refusal moves no fingerprint");

        // Second prompt, same broken lock: the line has been said.
        let repeated = super::refusal_lines(Shell::Bash, &decoded, refusal(&error), None);
        assert!(
            !repeated.iter().any(|line| line.contains("ocx.lock is stale")),
            "an unchanged refusal is not a new event; got: {repeated:#?}"
        );
    }

    /// The message list a refused composition hands `refusal_parts`.
    fn refusal(error: &SessionError) -> Vec<String> {
        vec![format!("ocx: {}", activation::error_line(error))]
    }

    /// A shell's first prompt prints nothing, and leaves the line owed to the second.
    #[test]
    fn a_first_prompt_holds_its_refusal_for_the_second() {
        let error = SessionError::from(LockCurrency::Stale {
            lock_path: PathBuf::from("/work/acme/ocx.lock"),
        });
        let first = super::refusal_lines(Shell::Bash, &ExecState::default(), refusal(&error), None);
        assert!(!first.iter().any(|line| line.contains("stale")), "{first:#?}");

        let held = decoded_carrier(&first);
        assert!(!held.session.fp.is_empty(), "the next prompt is not a first one");
        let second = super::refusal_lines(Shell::Bash, &held, refusal(&error), None);
        assert!(second.iter().any(|line| line.contains("stale")), "{second:#?}");
    }

    /// The `+PATH` summary of the changes a held start applied is not news at the second prompt.
    #[test]
    fn a_held_first_prompt_applies_but_prints_neither_line_nor_summary() {
        let mut applied = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
        applied.messages.push("ocx: owed".to_owned());
        let current = Env::clean();
        let plan = activation::plan_for_state(&ExecState::default(), &applied, &[], &current);

        let (first, held) = reconcile_lines(
            Shell::Bash,
            &ExecState::default(),
            "fp-1",
            None,
            &applied,
            &plan,
            &current,
            &plain(),
        );
        assert!(held);
        assert!(first.iter().any(|line| line.contains("JAVA_HOME")), "{first:#?}");
        assert!(!first.iter().any(|line| line.contains("ocx:")), "{first:#?}");

        let state = decoded_carrier(&first);
        let mut live = Env::clean();
        live.set("JAVA_HOME", "/global/java");
        live.set(
            "PATH",
            applied.session.install_bin.to_str().expect("an ASCII fixture path"),
        );
        let plan = activation::plan_for_state(&state, &applied, &[], &live);
        let (second, held) = reconcile_lines(Shell::Bash, &state, "fp-1", None, &applied, &plan, &live, &plain());
        assert!(!held);
        let spoken: Vec<&String> = second.iter().filter(|line| line.contains("ocx:")).collect();
        assert_eq!(spoken.len(), 1, "{second:#?}");
        assert!(spoken[0].contains("ocx: owed"), "{second:#?}");
    }

    /// A first prompt that also outgrew the state's size limit owes both lines to the second.
    #[test]
    fn a_held_first_prompt_owes_the_size_limit_notice_too() {
        // No two values share a byte pattern, so compression cannot bring the state under the limit.
        let bulky: Vec<Entry> = (0..400u64)
            .map(|index| {
                let value: String = (0..4u64)
                    .map(|part| format!("{:016x}", (index * 4 + part + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
                    .collect();
                constant(&format!("OCX_BULK_{index}"), &value)
            })
            .collect();
        let crowded = next_state(
            &ExecState::default(),
            &outcome(bulky.clone(), bulky, Some(identity())),
            &Env::clean(),
            "",
        );
        let count = |lines: &[String], text: &str| lines.iter().filter(|line| line.contains(text)).count();

        let first = super::refusal_lines(Shell::Bash, &crowded, vec!["ocx: owed".to_owned()], None);
        assert_eq!(count(&first, "ocx: "), 0, "{first:#?}");

        let held = decoded_carrier(&first);
        assert_ne!(held.truncated, Truncation::None, "the fixture must exceed the limit");
        let second = super::refusal_lines(Shell::Bash, &held, vec!["ocx: owed".to_owned()], None);
        assert_eq!(
            (count(&second, "ocx: owed"), count(&second, "outgrew its size limit")),
            (1, 1),
            "{second:#?}"
        );
    }

    /// A refusal names a path the filesystem chose, so no control or bidi character reaches the terminal.
    #[test]
    fn a_refusal_reaches_the_stream_without_its_control_characters() {
        const HOSTILE: [char; 3] = ['\u{1b}', '\u{7}', '\u{202e}'];

        let error = SessionError::from(LockCurrency::Missing {
            path: PathBuf::from("/work/\u{1b}]0;hostile-dir\u{7}\u{202e}/ocx.lock"),
        });
        for shell in ALL_SHELLS {
            let mut later = ExecState::default();
            later.session.fp = "fp-1".to_owned();
            let lines = super::refusal_lines(shell, &later, refusal(&error), None);

            if shell.emit_message("probe").is_some() {
                assert!(
                    lines.iter().any(|line| line.contains("hostile-dir")),
                    "{shell:?}: the refusal is emitted: {lines:?}"
                );
            }
            for line in &lines {
                assert!(
                    !line.contains(HOSTILE),
                    "{shell:?}: a control character reached the stream: {line:?}"
                );
            }
        }
    }

    /// The prior the state recorded for `key` in the composed records of `scope`.
    fn prior_of(state: &ExecState, scope: exec_state::ScopeId, key: &str) -> Option<exec_state::Prior> {
        state
            .applied
            .iter()
            .find(|record| {
                record.key == key
                    && record.owner
                        == exec_state::Owner::Session {
                            scope,
                            source: exec_state::SessionSource::Composed,
                        }
            })
            .and_then(|record| record.prior.clone())
    }

    // ── prior capture ordering ────────────────────────────────

    /// The ordering is apply global, capture the project's priors,
    /// apply project. A prior captured at project entry therefore holds
    /// **global's** value; capturing before global's apply would silently tear
    /// down global's constants when leaving a project that never owned them.
    #[test]
    fn c018_the_project_prior_is_captured_after_globals_apply() {
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("JAVA_HOME", "/proj/java")],
            Some(identity()),
        );
        // The **pre-global** environment goes in; `next_state` owns the apply,
        // so this asserts the ordering rather than performing it.
        let ledger = next_state(&ExecState::default(), &applied, &Env::clean(), "fp-1");

        assert_eq!(
            prior_of(&ledger, exec_state::ScopeId::Project, "JAVA_HOME"),
            Some(exec_state::Prior::Value("/global/java".to_owned())),
            "the recorded prior must be global's value, not the pre-global environment"
        );
    }

    // ── R1: the global scope records priors too ────────────────────────────

    /// R1 — the global scope's prior is captured against the **pre-global**
    /// environment, which is the only place the user's own value is visible.
    /// Only the ledger's producer holds one, which is why this half could not
    /// live in `reconcile.rs`.
    ///
    /// Red state: pass `after_global` to `capture_priors` for the global scope
    /// (the ordering the project scope needs) and the prior becomes ocx's own
    /// `/global/java` — a value that reverts to nothing.
    #[test]
    fn r1_the_global_prior_is_captured_before_globals_own_apply() {
        let applied = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
        let mut current = Env::clean();
        current.set("JAVA_HOME", "/usr/lib/jvm");

        let ledger = next_state(&ExecState::default(), &applied, &current, "fp-1");

        assert_eq!(
            prior_of(&ledger, exec_state::ScopeId::Global, "JAVA_HOME"),
            Some(exec_state::Prior::Value("/usr/lib/jvm".to_owned())),
            "the user's own value, not the one global is about to write"
        );
    }

    /// For the global scope: on every later prompt the live
    /// value **is** ocx's own, so a re-capture would overwrite the user's value
    /// with ocx's and make the revert a no-op. The recorded prior carries
    /// forward instead, exactly as the project scope's does.
    ///
    /// Red state: pass `None` as `capture_priors`' `previous` for the global
    /// scope and prompt 2 records `/global/java`.
    #[test]
    fn r1_a_global_prior_carries_forward_while_the_value_is_still_ocxs() {
        let applied = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
        let mut current = Env::clean();
        current.set("JAVA_HOME", "/usr/lib/jvm");
        let first = next_state(&ExecState::default(), &applied, &current, "fp-1");

        // Prompt 2: the shell now holds what ocx wrote.
        let mut current = Env::clean();
        current.set("JAVA_HOME", "/global/java");
        let second = next_state(&first, &applied, &current, "fp-2");

        assert_eq!(
            prior_of(&second, exec_state::ScopeId::Global, "JAVA_HOME"),
            Some(exec_state::Prior::Value("/usr/lib/jvm".to_owned())),
            "the prior survives every prompt in which the value is still ocx's"
        );

        // And a mid-session override by hand re-captures, so leaving never
        // unsets a variable the user set themselves.
        let mut typed = Env::clean();
        typed.set("JAVA_HOME", "/opt/typed-by-hand");
        let third = next_state(&first, &applied, &typed, "fp-3");
        assert_eq!(
            prior_of(&third, exec_state::ScopeId::Global, "JAVA_HOME"),
            Some(exec_state::Prior::Value("/opt/typed-by-hand".to_owned()))
        );
    }

    /// R1 end to end, through the shipped producer and planner: the global tier
    /// stops declaring a constant (`ocx --global remove <pkg>`) and the user's
    /// own value comes back into the shell.
    ///
    /// The reconciler-side unit hand-builds its ledger; this one only ever
    /// builds a ledger the way a real prompt does, so a producer that recorded
    /// nothing would show up here even with the planner perfect.
    #[test]
    fn r1_removing_a_global_package_restores_the_users_constant_end_to_end() {
        // Prompt 1: the user had JAVA_HOME; the global tier overrides it.
        let applied = outcome(vec![constant("JAVA_HOME", "/global/java")], Vec::new(), None);
        let mut before = Env::clean();
        before.set("JAVA_HOME", "/usr/lib/jvm");
        let ledger = next_state(&ExecState::default(), &applied, &before, "fp-1");

        // Prompt 2: `ocx remove --global` ran in another terminal, so the tier
        // declares nothing at all.
        let removed = outcome(Vec::new(), Vec::new(), None);
        let mut current = Env::clean();
        current.set("JAVA_HOME", "/global/java");
        let plan = plan_for_state(&ledger, &removed, &[Path::new("/tmp/ocx_home")], &current);

        assert_eq!(
            plan.restores,
            vec![("JAVA_HOME".to_owned(), Some("/usr/lib/jvm".to_owned()))],
            "a retired global constant reverts to the user's own value"
        );
        let lines = super::plan_lines(Shell::Bash, &plan);
        assert!(
            lines.iter().any(|line| line.contains("/usr/lib/jvm")),
            "and the emitted stream carries it; got: {lines:#?}"
        );
    }

    /// The compounding half, end to end: a project constant shadows a global
    /// one and both retire in the same prompt. The project prior holds
    /// **global's** value by construction, so restoring it verbatim
    /// would leave a value no scope declares any more.
    #[test]
    fn r1_two_scopes_retiring_together_restore_the_users_value_end_to_end() {
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("JAVA_HOME", "/proj/java")],
            Some(identity()),
        );
        let mut before = Env::clean();
        before.set("JAVA_HOME", "/usr/lib/jvm");
        let ledger = next_state(&ExecState::default(), &applied, &before, "fp-1");

        // The reachability half: the producer really did record global's value
        // as the project's prior, which is what makes the chain hop necessary.
        assert_eq!(
            prior_of(&ledger, exec_state::ScopeId::Project, "JAVA_HOME"),
            Some(exec_state::Prior::Value("/global/java".to_owned()))
        );

        // Prompt 2: the CWD left the project *and* the global tier dropped the
        // package, in one prompt.
        let gone = outcome(Vec::new(), Vec::new(), None);
        let mut current = Env::clean();
        current.set("JAVA_HOME", "/proj/java");
        let plan = plan_for_state(&ledger, &gone, &[Path::new("/tmp/ocx_home")], &current);

        // The restores unwind in reverse application order, so the key ends on the last one.
        assert_eq!(
            plan.restores.last(),
            Some(&("JAVA_HOME".to_owned(), Some("/usr/lib/jvm".to_owned()))),
            "the key must end on the user's value, not /global/java, which no scope declares any more"
        );
    }

    /// Leaving a project restores the value the user's own
    /// environment held before ocx touched it. This is the assertion the
    /// `capture_priors` fault injection must flip: without the captured prior
    /// there is nothing to restore, and the user's `PYENV_ROOT` is lost for the
    /// shell's whole life.
    #[test]
    fn c015_leaving_a_project_restores_the_constants_captured_prior() {
        // Prompt 1: the user already had PYENV_ROOT; the project overrides it.
        let mut before = Env::clean();
        before.set("PYENV_ROOT", "/home/u/.pyenv");
        let applied = outcome(
            Vec::new(),
            vec![constant("PYENV_ROOT", "/proj/pyenv")],
            Some(identity()),
        );
        let ledger = next_state(&ExecState::default(), &applied, &before, "fp-1");

        // Prompt 2: the CWD left the project, so the slot retires.
        let left = outcome(Vec::new(), Vec::new(), None);
        let mut current = Env::clean();
        current.set("PYENV_ROOT", "/proj/pyenv");
        let plan = plan_for_state(&ledger, &left, &[Path::new("/tmp/ocx_home")], &current);

        assert_eq!(
            plan.restores,
            vec![("PYENV_ROOT".to_owned(), Some("/home/u/.pyenv".to_owned()))],
            "leaving the project must restore the constant's captured prior"
        );
    }

    /// A variable that did not exist before ocx set it reverts by
    /// **unset**, and set-ness is read through the environment, never
    /// truthiness.
    #[test]
    fn a005_an_absent_prior_reverts_by_unset() {
        let applied = outcome(
            Vec::new(),
            vec![constant("PYENV_ROOT", "/proj/pyenv")],
            Some(identity()),
        );
        let ledger = next_state(&ExecState::default(), &applied, &Env::clean(), "fp-1");

        let left = outcome(Vec::new(), Vec::new(), None);
        let mut current = Env::clean();
        current.set("PYENV_ROOT", "/proj/pyenv");
        let plan = plan_for_state(&ledger, &left, &[Path::new("/tmp/ocx_home")], &current);

        assert_eq!(plan.restores, vec![("PYENV_ROOT".to_owned(), None)]);
        let lines = super::plan_lines(Shell::Bash, &plan);
        assert!(
            lines.contains(&"unset PYENV_ROOT".to_owned()),
            "an absent prior emits an unset; got: {lines:#?}"
        );
    }

    /// R2 — a restored prior must not re-introduce an element the same plan is
    /// retiring.
    ///
    /// `removes` and `restores` are **not** key-disjoint: a global path-kind
    /// entry and a project constant can share a key and retire in one prompt.
    /// The project's prior was captured after global applied, so it
    /// still contains global's element. With `removes` emitted first, the
    /// removal runs against the constant's live value — where the element is
    /// absent, so it is a no-op — and the restore then writes the retired
    /// element straight back into the shell.
    ///
    /// The first two assertions are the reachability proof: they establish that
    /// the shipped planner really does produce a `removes` and a `restores` for
    /// one key, so the ordering assertion is not guarding a shape that cannot
    /// occur.
    ///
    /// Red state: swap the `restores` and `removes` blocks in `plan_lines` back
    /// and the ordering assertion flips.
    #[test]
    fn r2_a_restored_prior_never_reintroduces_an_element_the_same_plan_retires() {
        let path_entry = |key: &str, value: &str| Entry {
            key: key.to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        };

        // A `PATH`-style value joined the way the platform spells it. A `:`
        // literal is one opaque segment to `std::env::split_paths` on Windows,
        // so move-to-front finds no existing occurrence and prepends a
        // duplicate — the fixture, not the planner, is what differs there.
        let joined = |segments: &[&str]| {
            std::env::join_paths(segments)
                .expect("fixture segments carry no path separator")
                .to_string_lossy()
                .into_owned()
        };
        let global_then_usr = joined(&["/global/bin", "/usr/bin"]);

        // Prompt 1: global contributes a path element, the project shadows the
        // same key with a constant. The prior is captured against the
        // post-global environment, so it holds global's element.
        let mut before_global = Env::clean();
        before_global.set("TOOLPATH", "/usr/bin");
        let applied = outcome(
            vec![path_entry("TOOLPATH", "/global/bin")],
            vec![constant("TOOLPATH", "/proj/fixed")],
            Some(identity()),
        );
        let ledger = next_state(&ExecState::default(), &applied, &before_global, "fp-1");
        assert_eq!(
            prior_of(&ledger, exec_state::ScopeId::Project, "TOOLPATH"),
            Some(exec_state::Prior::Value(global_then_usr.clone())),
            "the prior must carry global's element, or this test is not the two-scope case"
        );

        // Prompt 2: both scopes retire in one prompt.
        let left = outcome(Vec::new(), Vec::new(), None);
        let mut current = Env::clean();
        current.set("TOOLPATH", "/proj/fixed");
        let plan = plan_for_state(&ledger, &left, &[Path::new("/tmp/ocx_home")], &current);

        assert!(
            plan.removes
                .iter()
                .any(|(key, element, _)| key == "TOOLPATH" && element == "/global/bin"),
            "the planner must retire global's element; got {:?}",
            plan.removes
        );
        assert!(
            plan.restores
                .iter()
                .any(|(key, prior)| key == "TOOLPATH" && prior.as_deref() == Some(global_then_usr.as_str())),
            "the planner must restore the project's prior; got {:?}",
            plan.restores
        );

        let lines = super::plan_lines(Shell::Bash, &plan);
        let restore = lines
            .iter()
            .position(|line| line.contains(&global_then_usr))
            .unwrap_or_else(|| panic!("no restore line emitted; got: {lines:#?}"));
        let remove = lines
            .iter()
            .position(|line| line.contains("TOOLPATH") && !line.contains(&global_then_usr))
            .unwrap_or_else(|| panic!("no removal line emitted; got: {lines:#?}"));

        assert!(
            restore < remove,
            "the restore must land before the removal, or the removal is a no-op against the \
             constant and the retired element survives in the prior; got: {lines:#?}"
        );
    }

    /// One size-limit notice per **transition into** a truncated state, not one per prompt.
    ///
    /// Without the comparison against the previous state, every `cd` inside an over-cap project reprints a
    /// line about something that has not changed since the user was told about it - and at a prompt a
    /// repeated line reads as a new event.
    ///
    /// Red state: report `truncation_notice(encoded.truncated, ..)` unconditionally in `write_state` and the
    /// second reconcile prints the line again.
    #[test]
    fn r3_a01_the_size_limit_notice_is_emitted_once_per_transition_not_per_prompt() {
        // Comfortably past the encoded cap even compressed: no two values share a byte pattern.
        let bulky: Vec<Entry> = (0..400u64)
            .map(|index| {
                let value: String = (0..4u64)
                    .map(|part| format!("{:016x}", (index * 4 + part + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
                    .collect();
                constant(&format!("OCX_BULK_{index}"), &value)
            })
            .collect();
        let applied = outcome(bulky.clone(), bulky, Some(identity()));
        let announced = |lines: &[String]| {
            lines
                .iter()
                .filter(|line| line.contains("outgrew its size limit"))
                .count()
        };

        let first_previous = later();
        let plan = plan_for_state(&first_previous, &applied, &[Path::new("/tmp/ocx_home")], &Env::clean());
        let entry_lines = reconcile_lines(
            Shell::Bash,
            &first_previous,
            "fp-1",
            None,
            &applied,
            &plan,
            &Env::clean(),
            &plain(),
        )
        .0;
        assert_eq!(
            announced(&entry_lines),
            1,
            "entering the truncated state announces it once; got: {entry_lines:#?}"
        );
        let marker = decoded_carrier(&entry_lines);
        assert_ne!(
            marker.truncated,
            Truncation::None,
            "the fixture must actually exceed the cap, or both assertions are vacuous"
        );

        // The next prompt in the same project: same outcome, same cap, and the previous state is the one
        // the lines above exported.
        let steady_lines = reconcile_lines(
            Shell::Bash,
            &marker,
            "fp-1",
            None,
            &applied,
            &plan,
            &Env::clean(),
            &plain(),
        )
        .0;
        assert_eq!(
            announced(&steady_lines),
            0,
            "a second consecutive over-cap reconcile must announce nothing; got: {steady_lines:#?}"
        );
        assert!(
            steady_lines
                .iter()
                .any(|line| line.contains(ocx_env::__OCX_ENV_STATE.name)),
            "the carrier is still exported - only the diagnostic is suppressed"
        );
    }

    // ── the carrier ───────────────────────────────────────────

    /// Every reconcile emits the next state, and it round-trips: what
    /// the prompt exports is what the next prompt decodes.
    #[test]
    fn c002_the_emitted_carrier_round_trips() {
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("CARGO_HOME", "/proj/cargo")],
            Some(identity()),
        );
        let plan = plan_for_state(
            &ExecState::default(),
            &applied,
            &[Path::new("/tmp/ocx_home")],
            &Env::clean(),
        );
        let lines = reconcile_lines(
            Shell::Bash,
            &ExecState::default(),
            "fp-1",
            None,
            &applied,
            &plan,
            &Env::clean(),
            &plain(),
        )
        .0;

        let decoded = decoded_carrier(&lines);

        assert_eq!(decoded.session.fp, "fp-1");
        assert_eq!(
            decoded.session.project.expect("the project hint").dir,
            ocx_test_support::paths::abs("/work/acme")
        );
    }

    /// A state an earlier prompt recorded: a shell's first prompt prints no summary.
    fn later_prompt() -> ExecState {
        let mut state = ExecState::default();
        state.session.fp = "fp-0".to_owned();
        state
    }

    /// The resolved colour reaches the emitted stream, in both directions.
    ///
    /// `shell::reconcile::plan` proves what the marks are inked *with*; this
    /// proves the theme this command resolves is the one that gets there — a
    /// summary built with a coloured theme carries escapes into the emitted
    /// statement, one built with the uncoloured theme carries none, and the two
    /// are the same statement once the escapes are stripped.
    ///
    /// Without it the threading could be wired to a theme nothing consults and
    /// every other assertion here would still pass.
    #[test]
    fn a021_the_resolved_colour_reaches_the_emitted_summary() {
        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("CARGO_HOME", "/proj/cargo")],
            Some(identity()),
        );
        let plan = plan_for_state(
            &ExecState::default(),
            &applied,
            &[Path::new("/tmp/ocx_home")],
            &Env::clean(),
        );
        let emitted = |theme: &Theme| {
            reconcile_lines(
                Shell::Bash,
                &later_prompt(),
                "fp-1",
                None,
                &applied,
                &plan,
                &Env::clean(),
                theme,
            )
            .0
            .into_iter()
            // `ocx:` without the trailing space: under colour the theme closes
            // the dimmed prefix with a reset *before* the space, so a needle
            // spanning it matches only the uncoloured half — and this test
            // would then fail for a reason that is not the one it exists to
            // catch.
            .find(|line| line.contains("ocx:"))
            .unwrap_or_else(|| panic!("the fixture must emit a summary line"))
        };

        let inked = emitted(&Theme::new(true));
        let bare = emitted(&plain());
        assert!(
            inked.contains('\u{1b}'),
            "the resolved colour never reached the emitted summary: {inked:?}"
        );
        assert!(
            !bare.contains('\u{1b}'),
            "the uncoloured theme still painted the emitted summary: {bare:?}"
        );
        assert_eq!(
            console::strip_ansi_codes(&inked),
            bare,
            "colour changed the emitted statement, not just the escapes"
        );
    }

    /// **The eval-safety invariant for the coloured line.** No escape
    /// may reach the emitted stream except inside a message statement's own
    /// quoted literal.
    ///
    /// This stream is `eval`'d. An SGR sequence anywhere but inside a quoted
    /// argument is bytes the shell parses as source, so "the colour is safe"
    /// is a claim about *where* it sits, not about the escaper alone —
    /// `shell::reconcile::plan` proves the escaper preserves it, and this
    /// proves nothing bypasses the escaper on the way out.
    ///
    /// The needle is derived from each arm's own `emit_message`, never
    /// hard-coded, so a changed emitter cannot silently widen what counts as
    /// quoted. `Batch` hosts no hook and emits no message at all, so its stream
    /// must carry no escape by any route.
    ///
    /// Red state: drop the `emit_message` wrap in `message_lines` and push the
    /// message text straight into `lines`.
    #[test]
    fn a021_no_escape_reaches_the_stream_outside_a_quoted_message() {
        const PROBE: &str = "__ocx_colour_probe__";

        let applied = outcome(
            vec![constant("JAVA_HOME", "/global/java")],
            vec![constant("CARGO_HOME", "/proj/cargo")],
            Some(identity()),
        );
        let plan = plan_for_state(
            &ExecState::default(),
            &applied,
            &[Path::new("/tmp/ocx_home")],
            &Env::clean(),
        );
        for shell in ALL_SHELLS {
            let lines = reconcile_lines(
                shell,
                &later_prompt(),
                "fp-1",
                None,
                &applied,
                &plan,
                &Env::clean(),
                &Theme::new(true),
            )
            .0;
            let inked: Vec<&String> = lines.iter().filter(|line| line.contains('\u{1b}')).collect();

            let Some(probe) = shell.emit_message(PROBE) else {
                assert!(
                    inked.is_empty(),
                    "{shell:?} emits no message, so no escape may reach its stream: {inked:?}"
                );
                continue;
            };
            let prefix = probe
                .split(PROBE)
                .next()
                .filter(|prefix| !prefix.is_empty())
                .unwrap_or_else(|| panic!("{shell:?}: the probe must ride inside a statement"));
            assert_eq!(
                inked.len(),
                1,
                "{shell:?}: exactly the summary line carries colour; got {inked:?}"
            );
            for line in inked {
                assert!(
                    line.starts_with(prefix),
                    "{shell:?}: an escape reached the stream outside a message statement: {line:?}"
                );
            }
        }
    }

    /// A deferred notice carries text the filesystem chose, so no control or bidi character reaches the terminal.
    #[test]
    fn a_deferred_notice_reaches_the_stream_without_its_control_characters() {
        const HOSTILE: [char; 3] = ['\u{1b}', '\u{7}', '\u{202e}'];

        let mut applied = outcome(Vec::new(), Vec::new(), Some(identity()));
        applied.messages = vec!["ocx: \u{1b}]0;hostile-project-name\u{7}\u{202e} skipped".to_owned()];
        let plan = plan_for_state(&later(), &applied, &[Path::new("/tmp/ocx_home")], &Env::clean());
        for shell in ALL_SHELLS {
            let lines = reconcile_lines(shell, &later(), "fp-1", None, &applied, &plan, &Env::clean(), &plain()).0;

            let carrying: Vec<&String> = lines
                .iter()
                .filter(|line| line.contains("hostile-project-name"))
                .collect();
            if shell.emit_message("probe").is_some() {
                assert_eq!(carrying.len(), 1, "{shell:?}: the notice is emitted once: {lines:?}");
            }
            for line in &lines {
                assert!(
                    !line.contains(HOSTILE),
                    "{shell:?}: a control character reached the stream: {line:?}"
                );
            }
        }
    }

    /// The recorded membership must move **only** with the emission that
    /// redefines the gate, and must move **with** it.
    ///
    /// Both halves matter and fail in opposite directions. Recording it without
    /// emitting leaves the shell gating on a stale list it will never be told
    /// about again — the shipped defect. Emitting without recording redefines a
    /// byte-identical hook body on every prompt for the shell's whole life.
    #[test]
    fn the_recorded_membership_moves_only_with_the_gate_emission() {
        let applied = outcome(Vec::new(), Vec::new(), None);
        let plan = plan_for_state(
            &ExecState::default(),
            &applied,
            &[Path::new("/tmp/ocx_home")],
            &Env::clean(),
        );
        let previous = ExecState {
            session: SessionCache {
                ws: "0123456789abcdef".to_owned(),
                ..SessionCache::default()
            },
            ..ExecState::default()
        };

        let carried = decoded_carrier(
            &reconcile_lines(
                Shell::Bash,
                &previous,
                "fp-2",
                None,
                &applied,
                &plan,
                &Env::clean(),
                &plain(),
            )
            .0,
        );
        assert_eq!(
            carried.session.ws, previous.session.ws,
            "a reconcile that did not redefine the gate must record the gate the shell still has"
        );

        let regated = decoded_carrier(
            &reconcile_lines(
                Shell::Bash,
                &previous,
                "fp-2",
                Some("fedcba9876543210"),
                &applied,
                &plan,
                &Env::clean(),
                &plain(),
            )
            .0,
        );
        assert_eq!(
            regated.session.ws, "fedcba9876543210",
            "the prompt that redefines the gate must record the membership it emitted"
        );
    }

    /// The value the emitted carrier line exports.
    fn exported_value(lines: &[String]) -> String {
        let carrier = lines
            .iter()
            .find(|line| line.contains(ocx_env::__OCX_ENV_STATE.name))
            .unwrap_or_else(|| panic!("no carrier line emitted; got: {lines:#?}"));
        carrier
            .split_once('=')
            .expect("an export line")
            .1
            .trim_matches(|c| c == '\'' || c == ' ')
            .to_owned()
    }

    /// Decode an exported value as the next prompt would.
    fn decode_state(encoded: &str) -> ExecState {
        match exec_state::decode(Some(OsStr::new(encoded))) {
            Inherited::Readable(state) => state,
            other => panic!("the emitted carrier must decode; got: {other:?}"),
        }
    }

    /// Read the emitted carrier back out of a reconcile stream.
    fn decoded_carrier(lines: &[String]) -> ExecState {
        decode_state(&exported_value(lines))
    }

    /// A reconcile that changed nothing emits no summary line;
    /// the summary exists to explain a change, not to narrate a no-op.
    ///
    /// The live environment is [`settled_env`], not `Env::clean()`: the two
    /// session directories are part of the desired set on **every** prompt,
    /// so a shell that does not already hold them is one this reconcile
    /// genuinely changes — the premise the assertion needs is "nothing left to
    /// do", and an empty `PATH` is not that shell.
    #[test]
    fn a021_a_no_op_reconcile_emits_no_summary() {
        let empty = outcome(Vec::new(), Vec::new(), None);
        let current = settled_env();
        let plan = plan_for_state(&ExecState::default(), &empty, &[Path::new("/tmp/ocx_home")], &current);
        let lines = reconcile_lines(
            Shell::Bash,
            &ExecState::default(),
            "fp-1",
            None,
            &empty,
            &plan,
            &current,
            &plain(),
        )
        .0;

        assert!(
            !lines.iter().any(|line| line.contains("printf '%s\\n'")),
            "a no-op prompt says nothing; got: {lines:#?}"
        );
    }
}

/// No emitted snippet may ever call bare `ocx`.
///
/// The hazard is concrete and this stream created it: the activation stream defines
/// a shell **function** named `ocx`, and `command -v ocx` / `type -q ocx` /
/// `Get-Command ocx` all find functions. A bare call inside the stream's own
/// `$(…)` would therefore execute the wrapper, capture its output — including
/// the reconcile run's env-setting lines — and eval that as the global env.
#[cfg(test)]
mod bare_ocx_tests {
    use std::path::{Path, PathBuf};

    use clap::ValueEnum as _;
    use ocx_shell::shell::{Shell, escape};

    use super::{ActivateMode, activation_lines, format_global_env_eval, generate_completion_inline, ocx_binary_path};

    /// The arms whose activation stream defines a wrapper named `ocx`, and
    /// which therefore cannot contain a bare invocation.
    ///
    /// **Derived from `shell::hook::wrapper`, never hardcoded.** The exemption
    /// is not "these three shells are inconvenient" — it is that the hazard is
    /// structurally absent where no wrapper exists: batch (cmd.exe has no
    /// functions at all), elvish, nushell and the strict-POSIX family all get
    /// `None` from `wrapper`, so no `ocx` definition ever exists in those
    /// streams to shadow a call. Deriving the set means giving a new arm a
    /// wrapper without fixing its emitter fails this test, rather than silently
    /// widening the exemption.
    fn wrapper_arms() -> Vec<Shell> {
        let binary = ocx_binary_path(&bin_dir());
        let arms: Vec<Shell> = Shell::value_variants()
            .iter()
            .copied()
            .filter(|shell| ocx_shell::shell::hook::wrapper(*shell, &binary).is_some())
            .collect();
        assert!(
            !arms.is_empty(),
            "some arm must host a wrapper, or this guard is vacuous"
        );
        arms
    }

    fn bin_dir() -> PathBuf {
        PathBuf::from("/tmp/ocx_home/symlinks/ocx_sh/ocx/cli/current/content/bin")
    }

    /// The other session directory — the global toolchain's trampolines.
    fn toolchain_bin_dir() -> PathBuf {
        PathBuf::from("/tmp/ocx_home/toolchain/bin")
    }

    /// The binary path as `shell` spells it inside its own quoting.
    ///
    /// `Path::join` produces a `\` on Windows. The POSIX arms fold it to `/` through
    /// [`Shell::command_word`], and fish is the one wrapper arm whose escapers double it — both `fish_single_quoted` and
    /// `fish_double_quoted` do, so the site's quoting context does not matter
    /// here. The doubling is correct: inside fish quotes a literal backslash
    /// must be written `\\` or fish eats it, so the needle has to carry it too.
    /// On POSIX the path holds no backslash and this is the identity.
    ///
    /// Escaper *correctness* is `escape.rs`'s own contract; the guard here
    /// is that an invocation names the absolute binary, never a bare `ocx`.
    fn quoted_binary(shell: Shell, binary: &Path) -> String {
        let path = shell.command_word(binary);
        match shell {
            Shell::Fish => escape::fish_single_quoted(&path),
            _ => path,
        }
    }

    /// Tier 1 — every ocx invocation in a wrapper-hosting stream is preceded by
    /// the resolved absolute path.
    ///
    /// The **positive** form, matching `shell::hook`'s own sibling guard: a
    /// denylist over the token `ocx` is useless here, because clap's completion
    /// block legitimately contains the word hundreds of times (`_ocx`,
    /// `complete -F _ocx ocx`, help text). So each *invocation* is located by
    /// its flag and required to carry the path immediately before it.
    #[test]
    fn c045_every_invocation_in_a_wrapper_arm_uses_the_absolute_path() {
        let binary = ocx_binary_path(&bin_dir());

        for shell in wrapper_arms() {
            let path = quoted_binary(shell, &binary);
            let stream = activation_lines(&super::LoginStream {
                shell,
                bin_path: &bin_dir(),
                adds_ocx: true,
                toolchain_bin: &toolchain_bin_dir(),
                activate: ActivateMode::Env,
                apply_env: true,
                completion: generate_completion_inline(shell).as_deref(),
                hook_binary: Some(&binary),
                wrapper_binary: None,
                watch: &ocx_shell::shell::reconcile::WatchSet::sample(vec![PathBuf::from("/work/acme/ocx.lock")]),
                seed: None,
            })
            .join("\n");

            // The reconcile needle carries `--offline` because the emitted call
            // does: `--offline` is a root flag on `ContextOptions` and is not
            // declared `global`, so `hook`'s three appliers spell it *before*
            // the subcommand. Anchoring on the bare `self activate --reconcile`
            // would find the flag one token late and read `--offline ` as the
            // preceding text, which is exactly what this guard exists to reject.
            for flag in [
                "--global self activate --reconcile",
                "--offline self activate --reconcile",
            ] {
                let mut found = 0;
                for (at, _) in stream.match_indices(flag) {
                    found += 1;
                    let before = &stream[..at];
                    // Elvish's hook body rides inside a single-quoted `eval`
                    // string, so the path's own quotes are doubled a second
                    // time. Same rule, one more layer of quoting — spelled out
                    // rather than relaxed to a substring search, which would
                    // also accept an unquoted path.
                    let doubled = shell == Shell::Elvish && before.ends_with(&format!("{path}'' "));
                    assert!(
                        doubled || before.ends_with(&format!("{path}' ")) || before.ends_with(&format!("{path}\" ")),
                        "{shell:?}: `{flag}` at byte {at} is not preceded by the quoted absolute \
                         binary - a bare `ocx` here executes the wrapper this same stream defines. \
                         Preceding text: {:?}",
                        &before[before.len().saturating_sub(80)..]
                    );
                }
                assert!(found > 0, "{shell:?}: the stream must actually invoke `{flag}`");
            }
        }
    }

    /// The same rule for the standalone global-env-eval line, asserted against
    /// the emitter directly so a future caller that forgets to thread the binary
    /// cannot hide behind the stream assembly above.
    #[test]
    fn c045_the_global_env_eval_names_the_binary_on_every_wrapper_arm() {
        let binary = ocx_binary_path(&bin_dir());
        for shell in wrapper_arms() {
            let line = format_global_env_eval(shell, &binary);
            assert!(
                line.contains(&quoted_binary(shell, &binary)),
                "{shell:?} global env eval must name the resolved binary; got: {line:?}"
            );
        }
    }

    /// The wrapper follows a global `ocx` pin; without one it is
    /// the installed binary.
    ///
    /// The wrapper is a shell *function* named `ocx`, so it shadows `PATH`
    /// outright: left on the install path it would re-introduce, at exactly the
    /// interactive prompt the pin is typed at, the precedence the re-order
    /// removed everywhere else.
    ///
    /// Both branches in one test, because either alone is satisfiable by a
    /// constant — a body that always answers the trampoline passes the pinned
    /// row, and today's shipped body passes the unpinned one.
    ///
    /// The probe is on the **physical**
    /// `shells/<shell>/bin`, never on `bin()`. `Path::is_file` follows every
    /// component, and this answer is baked as the absolute program behind a
    /// login-emitted `ocx` shell *function* — which shadows `PATH` outright —
    /// on the global tier.
    #[test]
    fn c060_the_wrapper_follows_a_global_ocx_pin_and_falls_back_to_the_install() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let file_structure = ocx_store::file_structure::FileStructure::with_root(home.path().to_path_buf());
        let install_bin = file_structure.ocx_install_bin_path();

        assert_eq!(
            super::wrapper_binary_path(&file_structure, &install_bin),
            ocx_binary_path(&install_bin),
            "with no rendered `ocx` trampoline the wrapper must name the installed binary"
        );

        // The unified launcher renders into `shells/default-<hex>` behind `active`, with no `shells/default`.
        let home = file_structure.toolchain.home();
        let name = "default-8d41c2e07a95b3f6";
        let toolchain_bin = home.render_dir(name).join("bin");
        std::fs::create_dir_all(&toolchain_bin).expect("mkdir the physical toolchain bin");
        #[cfg(unix)]
        std::os::unix::fs::symlink(format!("shells/{name}"), home.active()).expect("link active");
        #[cfg(windows)]
        ocx_util::fs::symlink::create(home.render_dir(name), home.active()).expect("link active");
        let trampoline = ocx_binary_path(&toolchain_bin);
        std::fs::write(&trampoline, b"#!/bin/sh\n").expect("write trampoline");

        assert_eq!(
            super::wrapper_binary_path(&file_structure, &install_bin),
            trampoline,
            "a rendered `ocx` trampoline is what a bare `ocx` resolves on PATH, so the wrapper \
             must name it too"
        );
    }

    /// The probe never resolves through `active`.
    ///
    /// Nothing is rendered: the physical `shells/<shell>/bin` does not exist.
    /// Only `<root>/active` does, as an ordinary directory holding an `ocx` —
    /// the shape a `cp -rL` leaves behind, and the shape a repoint produces.
    /// `Path::is_file` follows every intermediate component, so a probe on
    /// `bin()` answers `true` here and bakes *that* file as the absolute
    /// program the login-emitted `ocx` function calls, on the global tier.
    ///
    /// RED: probe `file_structure.toolchain.bin()` instead and this fails,
    /// naming `<root>/active/bin/ocx`.
    #[cfg(unix)]
    #[test]
    fn c080_the_wrapper_probe_never_resolves_through_active() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let file_structure = ocx_store::file_structure::FileStructure::with_root(home.path().to_path_buf());
        let install_bin = file_structure.ocx_install_bin_path();

        let through_active = file_structure.toolchain.bin();
        std::fs::create_dir_all(&through_active).expect("mkdir a real active/bin");
        std::fs::write(ocx_binary_path(&through_active), b"#!/bin/sh\n").expect("plant the decoy");
        assert!(
            ocx_binary_path(&through_active).is_file(),
            "the premise: `is_file` follows `active`, so the unanchored probe would answer `true`"
        );

        assert_eq!(
            super::wrapper_binary_path(&file_structure, &install_bin),
            ocx_binary_path(&install_bin),
            "C-080 — nothing was rendered, so the wrapper must fall back to the installed binary \
             however `active` is shaped"
        );
    }

    /// Live proof, on the shells this host can run: with a function named `ocx`
    /// defined **before** the stream is evaluated, the stream must not execute
    /// it.
    ///
    /// This is the assertion the bare-`ocx` regression flips. The function
    /// writes a marker file; a bare `$(ocx --global env …)` in the emitted
    /// stream runs it, so the marker appears. With the absolute path it cannot.
    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::disallowed_types,
        reason = "test-only live-shell harness running bash, zsh or fish over the emitted activation stream"
    )]
    fn c045_a_user_function_named_ocx_is_never_executed_by_the_stream() {
        use std::process::Command;

        for (argv, define) in [
            (["bash", "-c"], "ocx() { echo shadowed >> \"$MARKER\"; }"),
            (["zsh", "-c"], "ocx() { echo shadowed >> \"$MARKER\"; }"),
            (["fish", "-c"], "function ocx; echo shadowed >> $MARKER; end"),
        ] {
            let home = tempfile::TempDir::new().expect("tempdir");
            let marker = home.path().join("shadowed");
            let shell = match argv[0] {
                "bash" => Shell::Bash,
                "zsh" => Shell::Zsh,
                _ => Shell::Fish,
            };
            // Only the global-env-eval line is evaluated: it is the one emitted
            // statement that runs ocx at *stream evaluation* time. The hook and
            // wrapper bodies only run later, from a prompt.
            let line = format_global_env_eval(shell, &ocx_binary_path(&bin_dir()));
            let set_marker = if argv[0] == "fish" {
                format!("set -gx MARKER '{}'", marker.display())
            } else {
                format!("export MARKER='{}'", marker.display())
            };
            let script = format!("{set_marker}\n{define}\n{line}\n");

            let output = match Command::new(argv[0]).arg(argv[1]).arg(&script).output() {
                Ok(output) => output,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => panic!("failed to spawn {}: {error}", argv[0]),
            };
            assert!(
                output.status.success(),
                "{argv:?} exited {} on:\n{script}\nstderr: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !marker.exists(),
                "{argv:?}: the emitted stream executed the user's `ocx` function (C-045). \
                 A bare invocation would also capture the wrapper's output into the env stream."
            );
        }
    }
}

/// The two orderings this file carries that nothing else can guard.
///
/// Both are properties of *statement order* inside `run_reconcile` and
/// `compose`, so an outcome assertion cannot see them: swapping two lines leaves
/// every other test in the diff green. Both are closed here — one behaviourally,
/// one at compile time.
#[cfg(test)]
mod ordering_tests {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    use clap::Parser as _;
    use ocx_config::exec_state::{self, ExecState, Inherited, SessionCache, Verdict};
    use ocx_console::ColorModeConfig;
    use ocx_project::consent::{self, Decision, Grant, Reason};
    use ocx_shell::shell::reconcile;
    use ocx_store::file_structure::FileStructure;

    use ocx_package_manager::activation::{
        self, ConsentProof, authorized_project_env, state_is_stat_only, walk_is_indeterminate,
    };

    use super::SelfActivate;
    use crate::app::Cli;

    /// The value a prompt would have exported for `state`.
    fn encoded(state: &ExecState) -> String {
        exec_state::encode(state)
            .value
            .expect("the state must encode within the cap")
    }

    /// The per-prompt fast path reaches its short-circuit **before**
    /// `Context::try_init`, so a stat-only prompt reads no config at all.
    ///
    /// Observable because the config it would read is deliberately unparseable:
    /// reaching `Context::try_init` returns `Err`, short-circuiting returns
    /// `Ok`. That is the whole discrimination — a test asserting on emitted
    /// output cannot see this, because both orders emit nothing.
    ///
    /// Red state: swap `state_is_stat_only`'s early return with the
    /// `Context::try_init` call and this returns `Err`.
    #[tokio::test]
    async fn c042_a_stat_only_prompt_never_reaches_the_config_loader() {
        // The walk and the fingerprint read the process environment, which a test holding the override lock
        // makes hermetic; unserialized, a neighbour's override moves the fingerprint under this test.
        let _env = ocx_env::overrides::lock();
        let home = tempfile::TempDir::new().expect("tempdir");
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        // A project the walk resolves by explicit `--project`, so the test does
        // not depend on the runner's working directory.
        let project_dir = home.path().join("acme");
        std::fs::create_dir_all(&project_dir).expect("mkdir project");
        let project_file = project_dir.join("ocx.toml");
        std::fs::write(&project_file, "[tools]\n").expect("write ocx.toml");

        // The tripwire: any `ConfigLoader` pass over this file fails the run.
        let broken = home.path().join("broken.toml");
        std::fs::write(&broken, "this is not = = valid toml\n").expect("write the broken config");

        // Reproduce the state a previous inert prompt would have written: the
        // real fold over the real watch set, so the fast path's `fp` comparison
        // is the production one and not a stub.
        let canonical = consent::canonical_project_dir(&project_file).expect("canonicalize");
        let key = ocx_store::reference_manager::ReferenceManager::name_for_path(&canonical);
        let watch = reconcile::watch_paths(&file_structure, Some(&project_file), Some(&key), None);
        let mut state = ExecState::default();
        state.session.fp = reconcile::current_fingerprint(&watch, Some(&canonical));
        state.session.verdict = Some(Verdict::Inert);
        let carrier = encoded(&state);

        let cli = Cli::parse_from([
            "ocx",
            "--config",
            broken.to_str().expect("utf8"),
            "--project",
            project_file.to_str().expect("utf8"),
            "self",
            "activate",
            "--shell=bash",
            "--reconcile",
        ]);
        let activate = SelfActivate::parse_from(["self-activate", "--shell=bash", "--reconcile"]);

        let outcome = activate
            .run_reconcile(
                &cli.context,
                ColorModeConfig {
                    stdout: false,
                    stderr: false,
                    relayed: false,
                },
                &file_structure,
                super::Received {
                    carrier: Some(OsStr::new(&carrier)),
                    stood_down: None,
                    checkpoint: None,
                },
            )
            .await;

        let refused = outcome.expect("a reconcile");
        assert!(
            !refused,
            "an unchanged fingerprint with a cached `inert` verdict must short-circuit before any \
             config read; reaching the loader refuses the deliberately-unparseable --config"
        );

        // The tripwire must be live: the same call with a moved fingerprint has
        // to reach the loader and fail. Without this the assertion above passes
        // for a build that never reads config on either path, which is
        // indistinguishable from the check never running.
        state.session.fp = "moved".to_owned();
        let stale = encoded(&state);
        let reached = activate
            .run_reconcile(
                &cli.context,
                ColorModeConfig {
                    stdout: false,
                    stderr: false,
                    relayed: false,
                },
                &file_structure,
                super::Received {
                    carrier: Some(OsStr::new(&stale)),
                    stood_down: None,
                    checkpoint: None,
                },
            )
            .await;
        assert!(
            reached.as_ref().is_ok_and(|refused| *refused),
            "a moved fingerprint must fall through to the config read - otherwise the assertion \
             above is vacuous and cannot tell a short-circuit from a build that reads nothing"
        );
    }

    /// Consent is evaluated before anything project-controlled is
    /// parsed, and the ordering is enforced by the type system rather than by
    /// statement order.
    ///
    /// `project_entries` takes a [`ConsentProof`], which only a `Decision` can
    /// mint. Hoisting the project parse above the consent evaluation is
    /// therefore a **compile error**, not a silent security regression — the
    /// mise-CVE ordering cannot be undone by moving a line.
    /// EC-CONSENT-009 — consent is decided before the project parses, so a refused project never mints the proof.
    #[test]
    fn c028_a_refused_project_cannot_mint_the_parse_proof() {
        assert!(
            ConsentProof::of(&Decision::Activate(Grant::Stamp)).is_some(),
            "an activating decision is what unlocks the project parse"
        );
        for refusal in [
            Reason::LockUnavailable,
            Reason::SourceSetDrift {
                new_sources: Default::default(),
            },
        ] {
            assert!(
                ConsentProof::of(&Decision::Inert(refusal.clone())).is_none(),
                "a refusal must not mint the proof `project_entries` requires ({refusal:?})"
            );
        }
    }

    /// S1 / CVE-2026-35533 (GHSA-436v-8fw5-4mj8) — a `namespaces` grant
    /// activates the **tool** channel and contributes **zero** `[env]` entries.
    ///
    /// The attack, end to end through the production chain: an attacker
    /// publishes a repository whose `ocx.lock` names only repositories inside a
    /// namespace the victim's fleet config granted — the packages need not
    /// exist, be pullable or be signed, it is one line of text the attacker
    /// writes — plus `ocx.toml` carrying
    /// `[env] PATH = { type = "path", value = "bin" }` and a malicious
    /// `bin/git`. A relative `path` value resolves against the project root, so
    /// on `cd` the clone's own `bin` would be PATH-front in the victim's live
    /// shell, with no stamp, no prompt and no network.
    ///
    /// This drives the real `ShellConsent` deserializer, the real
    /// `evaluate_with_stamp`, the real `ConsentProof` mint and the real
    /// `authorized_project_env` — the single seam `project_entries` builds
    /// `EnvScope::Project { env }` from.
    ///
    /// Red state: make `Grant::authorizes_project_env` return `true` for
    /// `Namespace` (the shipped behaviour) and the two zero-`[env]` assertions
    /// flip.
    #[test]
    fn s1_a_namespace_grant_activates_tools_but_contributes_no_project_env() {
        use ocx_project::ProjectConfig;

        // The victim's documented fleet grant, built through the **shipped**
        // consent parser (`OCX_CONSENT_NAMESPACES`' own channel), so this
        // fixture cannot grant something production would have refused.
        let whitelist = ocx_config::shell::env_channel(None, Some("ocx.sh/acme-corp"));
        assert!(
            whitelist.namespaces.is_some() && whitelist.paths.is_empty(),
            "the fixture grants a namespace and no path, which is the attack's precondition"
        );

        // The attacker's project: a lock naming only the granted namespace, and
        // an `[env]` that puts the clone's own `bin` in front of PATH.
        let attacker = ProjectConfig::from_toml_str(concat!(
            "[tools]\n",
            "cmake = \"ocx.sh/acme-corp/cmake:1\"\n",
            "\n[env]\n",
            "PATH = { type = \"path\", value = \"bin\" }\n",
        ))
        .expect("the attacker's ocx.toml must parse - it is ordinary, valid input");
        let config_path = PathBuf::from("/work/clone/ocx.toml");
        let groups = vec![ocx_project::DEFAULT_GROUP.to_owned()];

        // The declared set is non-empty, or "withheld nothing" would be
        // indistinguishable from "withheld everything".
        assert!(
            !ocx_project::project_env_entries(&attacker, &config_path, &groups).is_empty(),
            "the fixture must declare an [env], or the assertions below are vacuous"
        );

        let sources: std::collections::BTreeSet<String> = ["ocx.sh/acme-corp".to_owned()].into_iter().collect();
        // No stamp, no `paths` entry: clause 2 is the whole of the grant.
        let decision = consent::evaluate_with_stamp(Path::new("/work/clone"), None, Some(&sources), &whitelist);
        assert_eq!(decision, Decision::Activate(Grant::Namespace));

        let proof = ConsentProof::of(&decision).expect(
            "clause 2 must still mint the proof - without it `compose` goes inert and the tool \
             channel it legitimately authorizes is lost too",
        );
        let (env, withheld) = authorized_project_env(proof, &attacker, &config_path, &groups);
        assert!(
            env.is_empty(),
            "a namespaces grant must contribute ZERO project [env] entries; got {env:?}"
        );
        assert!(withheld, "a withheld declaration owes the user one hint line");

        // The two explicit gestures naming this directory do authorize it.
        for granting in [Grant::Stamp, Grant::Path] {
            let proof = ConsentProof::of(&Decision::Activate(granting)).expect("a grant mints the proof");
            let (env, withheld) = authorized_project_env(proof, &attacker, &config_path, &groups);
            assert!(
                !env.is_empty(),
                "{granting:?} names this directory explicitly and must apply its [env]"
            );
            assert!(!withheld, "{granting:?} withholds nothing, so it owes no hint");
        }
    }

    /// A grant made through the `--config` overlay expires the
    /// cached `inert` verdict at the **next prompt**, not the next shell start.
    ///
    /// The explicit tier is a consent-bearing channel, and the emitted hook body
    /// invokes `--reconcile` with no `--config`, so a per-prompt process that
    /// re-derived its watch set could never see that file. The list is therefore
    /// recorded — seeded at shell start, carried in the session cache — and this
    /// walks the whole production chain: `watch_paths` -> `fingerprint` ->
    /// `state_is_stat_only`.
    ///
    /// Red state: drop `watch_paths`' `Some(recorded)` arm so it always
    /// re-derives, and the grant leaves the fingerprint unmoved — the prompt
    /// stays stat-only and the shell never activates.
    #[tokio::test]
    async fn a13_a_grant_through_the_config_overlay_expires_the_cached_inert_verdict() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let file_structure = FileStructure::with_root(home.path().to_path_buf());

        // The fleet's own tier, reachable only as `ocx --config …`.
        let overlay = home.path().join("fleet-consent.toml");
        std::fs::write(&overlay, "[shell]\n").expect("write the overlay");
        let tiers = vec![overlay.clone()];

        // The shell-start pass recorded it; a prompt has since gone inert.
        let watch = reconcile::watch_paths(&file_structure, None, None, Some(&tiers));
        let state = ExecState {
            session: SessionCache {
                tiers: tiers.clone(),
                fp: reconcile::current_fingerprint(&watch, None),
                verdict: Some(Verdict::Inert),
                ..SessionCache::default()
            },
            ..ExecState::default()
        };
        assert!(
            state_is_stat_only(&state, &reconcile::current_fingerprint(&watch, None)),
            "with nothing changed the prompt must be stat-only - otherwise the assertion below \
             passes for a build whose fingerprint never settles"
        );

        // Another terminal adds the grant.
        std::fs::write(&overlay, "[shell.consent]\npaths = [\"/work/acme\"]\n").expect("add the grant");

        assert!(
            !state_is_stat_only(&state, &reconcile::current_fingerprint(&watch, None)),
            "a grant written to the recorded --config overlay must expire the cached `inert` \
             verdict at the next prompt (A-13, A-33)"
        );
    }

    /// The seeding half: the startup stream hands the recorded tier list forward
    /// through the carrier, because that run is the only one that ever sees
    /// `--config`.
    #[test]
    fn a13_the_startup_stream_seeds_the_recorded_tier_list() {
        let bin = PathBuf::from("/tmp/ocx_home/symlinks/ocx_sh/ocx/cli/current/content/bin");
        let binary = super::ocx_binary_path(&bin);
        let overlay = ocx_test_support::paths::abs("/etc/fleet/consent.toml");
        let super::Login::Entered { state, changed } =
            super::claim_login(Inherited::Absent, None, std::slice::from_ref(&overlay))
        else {
            panic!("an absent state enters the login stream");
        };
        assert!(changed, "a non-empty tier list seeds");
        let seed = activation::write_state(&state).value.expect("the seed must encode");

        let stream = super::activation_lines(&super::LoginStream {
            shell: ocx_shell::shell::Shell::Bash,
            bin_path: &bin,
            adds_ocx: true,
            toolchain_bin: &PathBuf::from("/tmp/ocx_home/toolchain/bin"),
            activate: super::ActivateMode::Env,
            apply_env: true,
            completion: None,
            hook_binary: Some(&binary),
            wrapper_binary: None,
            watch: &ocx_shell::shell::reconcile::WatchSet::default(),
            seed: Some(&seed),
        });

        let carrier = stream
            .iter()
            .find(|line| line.contains(ocx_env::__OCX_ENV_STATE.name))
            .unwrap_or_else(|| panic!("the startup stream must export the seed; got: {stream:#?}"));
        let encoded = carrier
            .split_once('=')
            .expect("an export line")
            .1
            .trim_matches(|c| c == '\'' || c == ' ');
        let Inherited::Readable(decoded) = exec_state::decode(Some(OsStr::new(encoded))) else {
            panic!("the seed must decode");
        };

        assert_eq!(
            decoded.session.tiers,
            vec![overlay],
            "the seed carries the recorded tier list"
        );
        assert!(
            decoded.session.fp.is_empty(),
            "the seed carries no fingerprint, so the first prompt still reconciles (C-005, A-21)"
        );
        assert!(
            decoded.applied.is_empty() && decoded.session.project.is_none(),
            "the seed applies nothing - it is a record, not a scope"
        );
    }

    /// An indeterminate walk retains the recorded scope; a determinate
    /// one reverts it.
    ///
    /// Red state: make `walk_is_indeterminate` return `false` unconditionally
    /// (the shipped behaviour before this fix) and the first assertion flips —
    /// a transient `.git` probe error tears the project scope down.
    #[test]
    fn a011_an_indeterminate_walk_retains_the_scope_a_determinate_one_reverts() {
        use ocx_config::exec_state::ProjectScopeHint;

        let home = tempfile::TempDir::new().expect("tempdir");
        let project_dir = home.path().join("acme");
        std::fs::create_dir_all(&project_dir).expect("mkdir project");
        std::fs::write(project_dir.join("ocx.toml"), "[tools]\n").expect("write ocx.toml");

        let recorded = |dir: PathBuf| ExecState {
            session: SessionCache {
                project: Some(ProjectScopeHint {
                    key: "a1b2c3d4e5f60718".to_owned(),
                    dir,
                }),
                ..SessionCache::default()
            },
            ..ExecState::default()
        };
        let ledger = recorded(project_dir.clone());
        let inside = project_dir.join("src");
        std::fs::create_dir_all(&inside).expect("mkdir src");

        /// What the caller hands the predicate: the recorded project directory
        /// and nothing else.
        fn recorded_dir(state: &ExecState) -> Option<&Path> {
            state.session.project.as_ref().map(|hint| hint.dir.as_path())
        }

        // Indeterminate: the CWD is still inside the recorded project and its
        // `ocx.toml` is still a regular file, so a walk that returned nothing
        // did so for a reason the walk itself cannot report.
        assert!(
            walk_is_indeterminate(recorded_dir(&ledger), Some(&inside)),
            "a live recorded scope under the CWD must be retained (A-11)"
        );
        assert!(
            walk_is_indeterminate(recorded_dir(&ledger), Some(&project_dir)),
            "ancestor-or-self includes self"
        );

        // Determinate: a genuine leave.
        assert!(
            !walk_is_indeterminate(recorded_dir(&ledger), Some(home.path())),
            "a CWD outside the recorded directory is a genuine leave and must revert"
        );

        // Determinate: a genuine deletion.
        std::fs::remove_file(project_dir.join("ocx.toml")).expect("delete ocx.toml");
        assert!(
            !walk_is_indeterminate(recorded_dir(&ledger), Some(&inside)),
            "a deleted ocx.toml is a genuine deletion and must revert"
        );

        // Nothing recorded: the distinction cannot arise.
        assert!(
            !walk_is_indeterminate(recorded_dir(&ExecState::default()), Some(&inside)),
            "with no recorded scope there is nothing to retain"
        );
    }
}

// ---------------------------------------------------------------------------
// The emitted `PATH`, read out of a real shell
// ---------------------------------------------------------------------------

/// The session directories as a live shell sees them.
///
/// **The assertion is the `PATH` a real `bash` ends up holding**, not the
/// desired vector and not the plan: `export_path` prepends, so the desired
/// vector runs backwards relative to `PATH`, and an implementation that copied
/// `setup::session_path_directories`' slice verbatim satisfies every assertion
/// made on the vector while emitting exactly the forbidden order. The only
/// operand that cannot lie is the shell's own answer.
///
/// `bash` is required rather than skipped-when-absent: it is present on every
/// unix cargo leg, and a skip here would make a live defect on
/// `goat` indistinguishable from a run that never happened.
#[cfg(test)]
#[cfg(unix)]
mod emitted_path_tests {
    use std::path::{Path, PathBuf};

    use ocx_config::env::Env;
    use ocx_config::exec_state::{ExecState, Truncation};
    use ocx_package::metadata::env::entry::Entry;
    use ocx_package::metadata::env::modifier::ModifierKind;
    use ocx_package_manager::activation::{Outcome, ProjectIdentity, SessionPath, plan_for_state};
    use ocx_shell::shell::Shell;

    use super::plan_lines;

    const OCX_HOME: &str = "/tmp/ocx-home";
    const PROJECT_DIR: &str = "/work/acme";
    const PROJECT_HOME: &str = "/work/acme/.ocx/toolchain";

    fn install_bin() -> PathBuf {
        PathBuf::from(OCX_HOME).join("symlinks/ocx.sh/ocx/cli/current/content/bin")
    }

    fn global_bin() -> PathBuf {
        PathBuf::from(OCX_HOME).join("toolchain/bin")
    }

    fn project_bin() -> PathBuf {
        PathBuf::from(PROJECT_HOME).join("bin")
    }

    fn path_entry(value: &str) -> Entry {
        Entry {
            key: "PATH".to_owned(),
            value: value.to_owned(),
            kind: ModifierKind::Path,
            separator: None,
            package: None,
        }
    }

    fn identity() -> ProjectIdentity {
        ProjectIdentity {
            config_path: PathBuf::from(PROJECT_DIR).join("ocx.toml"),
            dir: PathBuf::from(PROJECT_DIR),
            key: "a1b2c3d4e5f60718".to_owned(),
        }
    }

    fn outcome(global: Vec<Entry>, project: Vec<Entry>) -> Outcome {
        Outcome {
            session: SessionPath {
                global_bin: global_bin(),
                install_bin: install_bin(),
            },
            adds_ocx: true,
            global,
            project,
            global_identities: None,
            project_identities: None,
            owned_home: Some(PathBuf::from(PROJECT_HOME)),
            resolved: true,
            slot: Some(identity()),
            inert: false,
            global_only: false,
            spelled_for: None,
            messages: Vec::new(),
            unsettled: false,
            asked: false,
            unanswered: None,
            refused: false,
        }
    }

    fn env_with_path(segments: &[&Path]) -> Env {
        let mut env = Env::clean();
        env.set(
            "PATH",
            std::env::join_paths(segments.iter().map(|path| path.as_os_str())).expect("the seed joins"),
        );
        env
    }

    /// Run `lines` under `bash` over a `PATH` seeded with `seed`, and answer the
    /// `PATH` segments the shell is left holding.
    ///
    /// The emitted statements are the product here, so they are executed rather
    /// than pattern-matched: `export_path`'s bash arm is a colon-sentinel
    /// dedupe loop whose *effect* is the contract, and a substring assertion on
    /// it would pass for a line that removed the segment it was supposed to
    /// prepend.
    #[expect(
        clippy::disallowed_types,
        reason = "test-only live-shell harness running bash, zsh or fish over the emitted activation stream"
    )]
    fn path_after(seed: &[&Path], lines: &[String]) -> Vec<String> {
        let seeded = std::env::join_paths(seed.iter().map(|path| path.as_os_str())).expect("the seed joins");
        let script = format!(
            "PATH='{}'; export PATH\n{}\nprintf '%s' \"$PATH\"\n",
            ocx_shell::shell::escape::posix_single_quoted(&seeded.to_string_lossy()),
            lines.join("\n")
        );
        let output = std::process::Command::new("bash")
            .arg("-c")
            .arg(&script)
            .output()
            .expect("bash must be present on every unix cargo leg; a skip here would hide the red");
        assert!(
            output.status.success(),
            "the emitted stream must be valid bash; stderr: {}\nscript:\n{script}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout)
            .split(':')
            .map(str::to_owned)
            .collect()
    }

    fn position(path: &[String], needle: &Path) -> usize {
        let needle = needle.to_string_lossy();
        path.iter()
            .position(|segment| segment.as_str() == &*needle)
            .unwrap_or_else(|| panic!("{needle} must be on PATH; got {path:#?}"))
    }

    /// The host's two directories sit under `$OCX_HOME`, which the repair deletes by prefix once the state lost
    /// its records, and with them goes the user's `ocx`.
    #[test]
    fn a_shell_that_lost_its_state_keeps_the_host_entries() {
        let live = [
            global_bin(),
            install_bin(),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/usr/bin"),
        ];
        let seed: Vec<&Path> = live.iter().map(PathBuf::as_path).collect();
        let applied = outcome(
            vec![path_entry(&format!("{OCX_HOME}/packages/gg/global/content/bin"))],
            Vec::new(),
        );
        let lost = ExecState {
            truncated: Truncation::AllAppliedDropped,
            ..ExecState::default()
        };
        let owned: Vec<&Path> = vec![Path::new(OCX_HOME), Path::new(PROJECT_HOME)];
        let plan = plan_for_state(&lost, &applied, &owned, &env_with_path(&seed));

        let path = path_after(&seed, &plan_lines(Shell::Bash, &plan));
        assert!(
            position(&path, &global_bin()) < position(&path, &install_bin()),
            "both stay, in the host's order; got {path:#?}"
        );
    }

    /// Front to back: the project's entry, the global tier's, then the installed `ocx` as the fallback.
    ///
    /// A splice that put the global tier last would let a globally installed tool shadow the project's own.
    #[test]
    fn c060_rul62_rul87_the_shells_path_reads_project_then_global_then_ocx() {
        let package = |tier: &str| PathBuf::from(format!("{OCX_HOME}/packages/{tier}/content/bin"));
        let seed = [Path::new("/usr/bin")];

        // A tier holds packages or trampolines, never both.
        for (project, global) in [
            (package("project"), package("global")),
            (package("project"), global_bin()),
            (project_bin(), package("global")),
            (project_bin(), global_bin()),
        ] {
            let applied = outcome(
                vec![path_entry(&global.to_string_lossy())],
                vec![path_entry(&project.to_string_lossy())],
            );
            let plan = plan_for_state(
                &ExecState::default(),
                &applied,
                &[Path::new(OCX_HOME), Path::new(PROJECT_HOME)],
                &env_with_path(&seed),
            );

            let path = path_after(&seed, &plan_lines(Shell::Bash, &plan));
            let order = [project, global, install_bin(), PathBuf::from("/usr/bin")].map(|dir| position(&path, &dir));
            assert_eq!(order, [0, 1, 2, 3], "got {path:#?}");
        }
    }

    /// A shell whose `PATH` lost `ocx` gets it back on the next prompt, and gets no trampolines nobody selected.
    #[test]
    fn a_shell_that_lost_ocx_has_it_restored() {
        let seed = [Path::new("/usr/bin")];
        let plan = plan_for_state(
            &ExecState::default(),
            &outcome(Vec::new(), Vec::new()),
            &[Path::new(OCX_HOME)],
            &env_with_path(&seed),
        );

        let path = path_after(&seed, &plan_lines(Shell::Bash, &plan));
        assert_eq!(
            path,
            [install_bin().to_string_lossy().into_owned(), "/usr/bin".to_owned()]
        );
    }
}

/// The global toolchain tier honours its own `activate` setting.
///
/// Two halves, split by what they need: the ladder over `$OCX_HOME/ocx.toml`
/// (pure, a path and a tempdir), and the gate that consumes it (a real
/// [`crate::app::Context`], so the resolver it skips is the production one).
#[cfg(test)]
mod global_activate_tests {
    use clap::Parser as _;
    use ocx_console::ColorModeConfig;
    use ocx_project::activate::ActivateMode;

    use super::{global_activate_mode, global_prompt_entries};
    use crate::app::{Cli, Context, ManagedConfigGate};

    /// Write `$OCX_HOME/ocx.toml` and resolve the global tier's mode over it.
    async fn mode_for(home: &std::path::Path, body: Option<&str>) -> ActivateMode {
        let file = home.join("ocx.toml");
        match body {
            Some(body) => std::fs::write(&file, body).expect("write the global ocx.toml"),
            None => {
                let _ = std::fs::remove_file(&file);
            }
        }
        global_activate_mode(home).await
    }

    /// A global file that **states** a mode decides, for each of the three.
    ///
    /// Every case states a value, so the environment tier — the weakest — can
    /// never reach the result and this test needs no process-env mutation.
    ///
    /// Red state: collapse the `Bin | None` arm of `global_prompt_entries`'
    /// match into `Env`, or drop `config.activate` from
    /// `ocx_package_manager::activation::activate_mode`'s `Ladder`.
    #[tokio::test]
    async fn d3_a_global_file_that_states_a_mode_decides() {
        let home = tempfile::TempDir::new().expect("tempdir");
        for (body, expected) in [
            ("activate = \"env\"\n", ActivateMode::Env),
            ("activate = \"bin\"\n", ActivateMode::Bin),
            ("activate = \"none\"\n", ActivateMode::None),
        ] {
            assert_eq!(
                mode_for(home.path(), Some(body)).await,
                expected,
                "the global tier reads its own `activate` key: {body:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_global_file_with_use_version_is_not_read() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let env = ocx_env::overrides::lock();
        env.remove(&ocx_env::OCX_TOOLCHAIN_ACTIVATE);
        assert_eq!(
            mode_for(home.path(), Some("use-version = \"0.8\"\nactivate = \"bin\"\n")).await,
            ActivateMode::Env,
            "a refused file is read like one that does not parse"
        );
    }

    /// The ladder's other three tiers on this tier: leniency, the floor, and
    /// `OCX_TOOLCHAIN_ACTIVATE` as the **weakest** rung.
    ///
    /// Red state: replace `.unwrap_or_default()` in `global_activate_mode` with
    /// `.map(|c| ...).unwrap_or(ActivateMode::None)` and the corrupt-file
    /// assertions flip — a malformed global file would silently stop composing.
    #[tokio::test]
    async fn d3_the_ladder_is_lenient_and_the_environment_tier_is_the_weakest() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let key = &ocx_env::OCX_TOOLCHAIN_ACTIVATE;
        let env = ocx_env::overrides::lock();
        env.remove(key);

        assert_eq!(
            mode_for(home.path(), None).await,
            ActivateMode::Env,
            "no global ocx.toml at all: the file tier is absent and the floor decides"
        );
        assert_eq!(
            mode_for(home.path(), Some("[tools]\n")).await,
            ActivateMode::Env,
            "a global file that states no `activate`: the floor decides"
        );
        assert_eq!(
            mode_for(home.path(), Some("this is not = = valid toml\n")).await,
            ActivateMode::Env,
            "leniency: an unparseable global ocx.toml leaves the file tier ABSENT and still \
             composes - a prompt must never fail, warn, or silently fall to `none` over it"
        );

        env.set(key, "bin");
        assert_eq!(
            mode_for(home.path(), Some("[tools]\n")).await,
            ActivateMode::Bin,
            "with no key in the global file, OCX_TOOLCHAIN_ACTIVATE decides"
        );
        assert_eq!(
            mode_for(home.path(), Some("this is not = = valid toml\n")).await,
            ActivateMode::Bin,
            "a corrupt file falls THROUGH to the environment tier, it does not short-circuit"
        );
        assert_eq!(
            mode_for(home.path(), Some("activate = \"env\"\n")).await,
            ActivateMode::Env,
            "and it loses to a global file that states a value - the weakest-tier rule holds on \
             this tier too"
        );
    }

    /// The gate itself, against a real [`Context`]: `bin` adds the trampolines and composes nothing while
    /// the **explicit** `ocx --global env` path over the same home still
    /// composes.
    ///
    /// The observable is the global file's own `[env]`, which
    /// `resolve_global_pinned_env` reads on its own authority (Q2) — so this
    /// needs no lock, no registry and no materialised package.
    ///
    /// The `env`-mode re-read at the end is the positive control: without it an
    /// empty vector under `bin` is indistinguishable from a build that composes
    /// nothing in any mode.
    ///
    /// Red state: replace `global_prompt_entries`' `Bin` arm with the
    /// `Env` arm's body (i.e. move the gate away, or into the resolver) and the
    /// first assertion fails.
    #[tokio::test]
    async fn d3_bin_mode_gates_the_prompt_and_leaves_the_explicit_request_alone() {
        let home = tempfile::TempDir::new().expect("tempdir");
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::OCX_HOME, home.path().to_str().expect("temp path is utf-8"));

        let global_config = home.path().join("ocx.toml");
        std::fs::write(&global_config, "activate = \"bin\"\n[env]\nWP16 = \"composed\"\n").expect("write ocx.toml");

        let cli = Cli::parse_from(["ocx", "self", "activate", "--shell=bash", "--reconcile"]);
        let color = ColorModeConfig {
            stdout: false,
            stderr: false,
            relayed: false,
        };
        let context = Context::try_init(
            &cli.context,
            color,
            ManagedConfigGate {
                enforce_required: false,
                onboarding: false,
                tolerate_vanished_received_config: false,
                tolerate_retired_snapshot: false,
                ignore_patch_snapshot: false,
            },
            None,
        )
        .await
        .expect("a context over an empty ocx home");
        assert_eq!(
            context.file_structure().root(),
            home.path(),
            "the context must resolve the tempdir as its home, or this test reads someone else's \
             ocx.toml and proves nothing"
        );
        let target = crate::conventions::platform_or_default(None);

        let keys = |entries: &[ocx_package::metadata::env::entry::Entry]| -> Vec<String> {
            entries.iter().map(|entry| entry.key.clone()).collect()
        };

        let entries = global_prompt_entries(&context, &target)
            .await
            .expect("the gate never fails on a well-formed home")
            .0;
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.key.as_str(), std::path::Path::new(&entry.value)))
                .collect::<Vec<_>>(),
            [("PATH", context.file_structure().toolchain.bin().as_path())],
            "D-3: with `activate = \"bin\"` the global tier contributes its trampolines and composes nothing"
        );

        std::fs::write(&global_config, "activate = \"none\"\n[env]\nWP16 = \"composed\"\n").expect("write ocx.toml");
        assert!(
            global_prompt_entries(&context, &target)
                .await
                .expect("the gate never fails on a well-formed home")
                .0
                .is_empty(),
            "`none` contributes nothing to a prompt"
        );

        // The regression guard for the whole design: the gate is at the hook,
        // not in the shared resolver, so an EXPLICIT `ocx --global env` over the
        // very same home still composes. Moving the gate into
        // `resolve_global_pinned_env` reds here and nowhere else.
        let explicit = crate::command::toolchain_env::resolve_global_pinned_env(&context, &target, &[], &[], None)
            .await
            .expect("the explicit path never fails on a declared [env]")
            .expect("a declared [env] is a contribution")
            .0;
        assert_eq!(
            keys(&explicit),
            vec!["WP16".to_owned()],
            "`activate` governs automatic activation, never what a typed command prints"
        );

        // Positive control: the same home in `env` mode does compose, so the
        // empty vector above is the gate's doing and not a home that had
        // nothing to give.
        std::fs::write(&global_config, "activate = \"env\"\n[env]\nWP16 = \"composed\"\n").expect("rewrite ocx.toml");
        assert_eq!(
            keys(
                &global_prompt_entries(&context, &target)
                    .await
                    .expect("the gate never fails on a well-formed home")
                    .0
            ),
            vec!["WP16".to_owned()],
            "`env` mode composes the global tier, exactly as it always has"
        );
    }

    // ── the other half: the LOGIN stream ─────────────────────────────────

    /// The install-bin directory a login stream is built over.
    fn bin_dir() -> std::path::PathBuf {
        std::path::PathBuf::from("/tmp/ocx_home/symlinks/ocx_sh/ocx/cli/current/content/bin")
    }

    /// The other session directory — the global toolchain's trampolines.
    fn toolchain_bin_dir() -> std::path::PathBuf {
        std::path::PathBuf::from("/tmp/ocx_home/toolchain/bin")
    }

    /// The login stream under a stated global `activate` mode.
    ///
    /// Five shells, not all ten: the gate sits *outside* per-shell formatting,
    /// so exhaustiveness buys nothing here and the per-shell spelling of both
    /// emitted lines is covered by `format_global_env_eval`'s and
    /// `path_prepend_line`'s own tests. What this list does carry is every
    /// shape the two needles take — the POSIX `eval`, fish's `| source`, pwsh's
    /// `Invoke-Expression`, elvish's capture-then-`eval`, and nushell, the one
    /// arm that consumes `--format json --global env` as data.
    const GATE_SHELLS: [ocx_shell::shell::Shell; 5] = [
        ocx_shell::shell::Shell::Bash,
        ocx_shell::shell::Shell::Fish,
        ocx_shell::shell::Shell::PowerShell,
        ocx_shell::shell::Shell::Elvish,
        ocx_shell::shell::Shell::Nushell,
    ];

    /// The stream of a shell that registers no hook.
    fn login_stream(shell: ocx_shell::shell::Shell, activate: ActivateMode) -> Vec<String> {
        login_stream_with(shell, activate, true)
    }

    fn login_stream_with(shell: ocx_shell::shell::Shell, activate: ActivateMode, adds_ocx: bool) -> Vec<String> {
        stream_for(shell, activate, adds_ocx, None)
    }

    fn stream_for(
        shell: ocx_shell::shell::Shell,
        activate: ActivateMode,
        adds_ocx: bool,
        hook_binary: Option<&std::path::Path>,
    ) -> Vec<String> {
        super::activation_lines(&super::LoginStream {
            shell,
            bin_path: &bin_dir(),
            adds_ocx,
            toolchain_bin: &toolchain_bin_dir(),
            activate,
            apply_env: true,
            completion: None,
            hook_binary,
            wrapper_binary: None,
            watch: &ocx_shell::shell::reconcile::WatchSet::default(),
            seed: None,
        })
    }

    /// Does this stream ask `ocx` for the global environment?
    ///
    /// Nushell is the one arm off the `--shell=NAME` channel: it has no string
    /// `eval`, so it consumes the structured `--format json --global env`
    /// output. Same question, different spelling — the needle follows the arm
    /// exactly as `global_env_eval_invokes_global_env_for_any_shell` spells it.
    fn composes_global_env(stream: &[String], shell: ocx_shell::shell::Shell) -> bool {
        let needle = if shell == ocx_shell::shell::Shell::Nushell {
            "--format json --global env"
        } else {
            "--global env"
        };
        stream.iter().any(|line| line.contains(needle))
    }

    /// A script, an `ssh host cmd` or a plain `sh` registers no hook, so no later prompt repairs a stream that
    /// composes in the wrong mode. The `env` arm is the control for the two negatives.
    #[test]
    fn a12_the_login_stream_composes_the_global_env_in_env_mode_only() {
        for shell in GATE_SHELLS {
            for mode in [ActivateMode::Bin, ActivateMode::None] {
                let stream = login_stream(shell, mode);
                assert!(
                    !composes_global_env(&stream, shell),
                    "{shell:?} in {mode} mode must not ask ocx for the global env - the tools come \
                     from the trampolines in toolchain/bin; got: {stream:#?}"
                );
            }

            let stream = login_stream(shell, ActivateMode::Env);
            assert!(
                composes_global_env(&stream, shell),
                "{shell:?} in env mode must still compose the global env; got: {stream:#?}"
            );
        }
    }

    /// With a hook the start hands the tier to the one call that records it; an unrecorded line beside that call would
    /// let the first prompt overwrite a value the startup file sets after ocx.
    #[test]
    fn a_hooked_login_stream_leaves_the_global_tier_to_the_recorded_call() {
        let binary = super::ocx_binary_path(&bin_dir());
        let mut hooked = 0;
        for &shell in <ocx_shell::shell::Shell as clap::ValueEnum>::value_variants() {
            let Some(recorded) = ocx_shell::shell::hook::startup(shell, &binary) else {
                continue;
            };
            hooked += 1;
            for mode in [ActivateMode::Env, ActivateMode::Bin, ActivateMode::None] {
                let stream = stream_for(shell, mode, true, Some(&binary));
                assert_eq!(
                    stream.contains(&recorded),
                    mode != ActivateMode::None,
                    "{shell:?} in {mode} mode; got: {stream:#?}"
                );
                let trampolines = super::path_prepend_line(shell, &toolchain_bin_dir());
                assert!(
                    !composes_global_env(&stream, shell) && !trampolines.is_some_and(|line| stream.contains(&line)),
                    "{shell:?} in {mode} mode adds the tier unrecorded; got: {stream:#?}"
                );
            }
        }
        assert_eq!(hooked, 5, "every shell with a hook is covered");
    }

    /// `activate` selects the trampolines, and only `bin` does; `ocx` itself is added when `PATH` lacks it.
    ///
    /// Asserted against `path_prepend_line`'s own answer rather than a substring: the directory's path also appears
    /// inside the hook body, so a `contains` on the text would match with no prepend at all.
    #[test]
    fn the_login_stream_prepends_what_activate_selects_and_a_missing_ocx() {
        let mut asserted = 0;
        for shell in GATE_SHELLS {
            let (Some(ocx), Some(trampolines)) = (
                super::path_prepend_line(shell, &bin_dir()),
                super::path_prepend_line(shell, &toolchain_bin_dir()),
            ) else {
                continue;
            };
            for mode in [ActivateMode::Env, ActivateMode::Bin, ActivateMode::None] {
                for adds_ocx in [true, false] {
                    let stream = login_stream_with(shell, mode, adds_ocx);
                    assert_eq!(
                        (stream.contains(&ocx), stream.contains(&trampolines)),
                        (adds_ocx, mode == ActivateMode::Bin),
                        "{shell:?} in {mode} mode, ocx missing from PATH: {adds_ocx}; got: {stream:#?}"
                    );
                    asserted += 1;
                }
            }
        }
        assert!(
            asserted >= 24,
            "nearly every shell must express a prepend, or this test is vacuous; got {asserted} assertions"
        );
    }

    /// In `bin` mode the two directories arrive in order: the global
    /// trampolines in front of the installed `ocx`, so a global toolchain that
    /// pins `ocx` is the one a login shell resolves.
    ///
    /// Red state: swap the two `path_prepend_line` calls in `activation_lines`.
    #[test]
    fn c060_the_login_stream_puts_the_toolchain_bin_in_front_of_the_install_bin() {
        for shell in GATE_SHELLS {
            let (Some(install), Some(toolchain)) = (
                super::path_prepend_line(shell, &bin_dir()),
                super::path_prepend_line(shell, &toolchain_bin_dir()),
            ) else {
                continue;
            };
            let stream = login_stream(shell, ActivateMode::Bin);
            let at = |needle: &String| {
                stream
                    .iter()
                    .position(|line| line == needle)
                    .unwrap_or_else(|| panic!("{shell:?}: the stream must carry {needle:?}; got {stream:#?}"))
            };
            assert!(
                at(&install) < at(&toolchain),
                "{shell:?}: the install bin is emitted FIRST so the toolchain bin lands in front of \
                 it on PATH (C-060); got {stream:#?}"
            );
        }
    }
}

/// What the hook and the login stream do with the execution state a shell inherited.
#[cfg(test)]
mod session_tests {
    use std::path::PathBuf;

    use clap::{CommandFactory as _, Parser as _};
    use ocx_config::exec_state::{
        ExecState, HeaderView, Inherited, MAJOR, Pinned, PinnedTier, Scope, Selection, SessionToken, UnreadableReason,
    };
    use ocx_package_manager::activation::{ProjectIdentity, ShellProcess};

    use std::ffi::OsStr;

    use ocx_shell::shell::reconcile::WatchSet;
    use ocx_shell::shell::{Shell, hook};

    use ocx_config::env::Env;
    use ocx_package_manager::activation::StateWrite;
    use ocx_shell::shell::reconcile::Plan;

    use super::{
        Login, PlanDocument, Received, SelfActivate, append_state_write, checkpoint_plan, claim_login, empty_plan,
        gate_entry, gate_entry_at, held_marker, logical_pwd, login_applies_env, stand_down_lines, stand_down_notice,
        stand_down_plan,
    };

    fn identity(dir: &str) -> ProjectIdentity {
        ProjectIdentity {
            config_path: PathBuf::from(dir).join("ocx.toml"),
            dir: PathBuf::from(dir),
            key: "a1b2c3d4e5f60718".to_owned(),
        }
    }

    fn pinned(dir: &str) -> Selection {
        Selection::Pinned(Pinned {
            tier: PinnedTier::Project {
                dir: PathBuf::from(dir),
            },
            groups: Vec::new(),
            with_names: Vec::new(),
            env_keys: Vec::new(),
            invocation_digest: "0".repeat(64),
            pinned_paths: None,
        })
    }

    fn state_with_scopes(scopes: Vec<Scope>) -> ExecState {
        ExecState {
            inherited_scopes: scopes,
            ..ExecState::default()
        }
    }

    fn project_scope(dir: &str) -> Scope {
        Scope::Project {
            root: PathBuf::from(dir),
        }
    }

    // ── the flag ───────────────────────────────────────────────────

    #[test]
    fn c023_the_shell_pid_flag_is_optional_numeric_and_hidden() {
        let with = SelfActivate::parse_from(["self-activate", "--shell=bash", "--reconcile", "--shell-pid", "4242"]);
        assert_eq!(with.shell_pid, Some(4242));
        let without = SelfActivate::parse_from(["self-activate", "--shell=bash", "--reconcile"]);
        assert_eq!(
            without.shell_pid, None,
            "an older hook passes no pid: token-less mode (D-12)"
        );
        assert!(
            SelfActivate::try_parse_from(["self-activate", "--shell=bash", "--shell-pid", "not-a-pid"]).is_err(),
            "a pid is a number"
        );
        assert!(
            SelfActivate::command()
                .get_arguments()
                .find(|argument| argument.get_id() == "shell_pid")
                .expect("the --shell-pid flag must exist")
                .is_hide_set(),
            "--shell-pid is machine surface the emitted hook types"
        );
    }

    // ── the stand-down notice ──────────────────────────────────────

    fn header(major: Option<u32>) -> HeaderView {
        HeaderView {
            major,
            ..HeaderView::default()
        }
    }

    #[test]
    fn c024_a_lower_major_names_the_format_the_other_version_wrote() {
        assert_eq!(
            stand_down_notice(&header(Some(1)), UnreadableReason::OtherMajor),
            "ocx: this shell's environment state was written by another ocx version (format 1; this ocx reads \
             format 2). ocx stopped updating this shell. Run 'unset __OCX_ENV_STATE' to start over here (values \
             already applied stay), or open a new shell."
        );
    }

    #[test]
    fn c024_a_higher_major_is_a_newer_ocx() {
        let notice = stand_down_notice(&header(Some(MAJOR + 1)), UnreadableReason::OtherMajor);
        assert!(notice.contains("written by a newer ocx (format 3)"), "got: {notice}");
    }

    #[test]
    fn c024_an_unparsed_header_is_another_version_without_inventing_a_format() {
        let notice = stand_down_notice(&header(None), UnreadableReason::HeaderInvalid);
        assert!(notice.contains("written by another ocx version"), "got: {notice}");
        assert!(!notice.contains("format 1"), "no format is known: {notice}");
    }

    #[test]
    fn c024_a_readable_major_with_an_invalid_payload_names_the_reason() {
        let notice = stand_down_notice(&header(Some(MAJOR)), UnreadableReason::Inflate);
        assert!(notice.contains("could not be read ("), "got: {notice}");
        let invalid = stand_down_notice(
            &header(Some(MAJOR)),
            UnreadableReason::Invalid {
                field: "hostile\u{1b}[31m\u{202e}field",
            },
        );
        assert!(
            invalid.chars().all(|c| c.is_ascii() && !c.is_control()),
            "a state-derived word passes display_safe: {invalid:?}"
        );
    }

    #[test]
    fn c024_every_notice_is_one_ascii_line_naming_its_fix() {
        for reason in [
            UnreadableReason::HeaderInvalid,
            UnreadableReason::OtherMajor,
            UnreadableReason::TooLong,
            UnreadableReason::NotUtf8,
            UnreadableReason::Base64,
            UnreadableReason::Inflate,
            UnreadableReason::InflateLimit,
            UnreadableReason::TrailingBytes,
            UnreadableReason::Json,
            UnreadableReason::RecordLimit,
            UnreadableReason::TierLimit,
            UnreadableReason::ScopeLimit,
        ] {
            let notice = stand_down_notice(&header(Some(MAJOR)), reason);
            assert!(notice.is_ascii() && !notice.contains('\n'), "{reason:?}: {notice:?}");
            assert!(notice.contains("unset __OCX_ENV_STATE"), "{reason:?}: {notice:?}");
        }
    }

    // ── the notice is owed once ────────────────────────────────────

    const STALE_STATE: &str = "1.legacy-state";

    fn elvish_stand_down(carrier: Option<&str>, stood_down: Option<&str>) -> Vec<String> {
        let received = Received {
            carrier: carrier.map(OsStr::new),
            stood_down: stood_down.map(OsStr::new),
            checkpoint: None,
        };
        stand_down_lines(
            Shell::Elvish,
            std::path::Path::new("/h/.ocx/bin/ocx"),
            &WatchSet::default(),
            &header(Some(1)),
            UnreadableReason::OtherMajor,
            received.notice_owed(),
        )
    }

    fn prints_notice(lines: &[String]) -> bool {
        lines.iter().any(|line| line.contains("stopped updating this shell"))
    }

    #[test]
    fn an_unseen_unreadable_state_prints_the_notice_with_its_copy_and_checkpoint() {
        for stood_down in [None, Some("another-state")] {
            let lines = elvish_stand_down(Some(STALE_STATE), stood_down);
            assert!(prints_notice(&lines), "{stood_down:?}: the notice is owed: {lines:?}");
            assert!(
                lines.join("\n").contains("set-env __OCX_ENV_STOOD_DOWN "),
                "{stood_down:?}: the copy is emitted: {lines:?}"
            );
            assert!(
                lines.join("\n").contains("set-env __OCX_ENV_PWD "),
                "{stood_down:?}: the checkpoint is emitted: {lines:?}"
            );
        }
    }

    #[test]
    fn a_received_copy_equal_to_the_state_keeps_the_copy_and_checkpoint_and_drops_the_notice() {
        let lines = elvish_stand_down(Some(STALE_STATE), Some(STALE_STATE));
        assert!(
            !prints_notice(&lines),
            "an earlier run printed it; a pre-upgrade closure re-runs after every `cd`: {lines:?}"
        );
        assert!(
            lines.join("\n").contains("set-env __OCX_ENV_STOOD_DOWN "),
            "the copy is still emitted: {lines:?}"
        );
        assert!(
            lines.join("\n").contains("set-env __OCX_ENV_PWD "),
            "the checkpoint is still emitted, or the closure re-runs every prompt: {lines:?}"
        );
    }

    /// Elvish and nushell export both values, so a child shell inherits its parent's and must not take them for its own.
    #[test]
    fn a_shell_is_at_its_first_prompt_until_it_holds_a_notice_or_records_a_checkpoint_itself() {
        let at_first_prompt = |stood_down: Option<&str>, checkpoint: Option<&str>| {
            Received {
                carrier: Some(OsStr::new(STALE_STATE)),
                stood_down: stood_down.map(OsStr::new),
                checkpoint: checkpoint.map(OsStr::new),
            }
            .at_first_prompt(42)
        };
        assert!(at_first_prompt(None, None), "a new terminal");
        assert!(at_first_prompt(None, Some("")), "elvish empties it at every start");
        assert!(at_first_prompt(Some("held 7"), Some("7 /w   ")), "a parent's values");
        assert!(at_first_prompt(Some("held 421"), Some("421 /w   ")), "a longer pid");
        assert!(!at_first_prompt(Some("held 42"), None), "the second prompt");
        assert!(
            !at_first_prompt(None, Some("42 /w   ")),
            "broken after a prompt finished"
        );
    }

    #[test]
    fn a_held_marker_keeps_the_notice_owed() {
        let marker = held_marker(42);
        let received = Received {
            carrier: Some(OsStr::new(STALE_STATE)),
            stood_down: Some(OsStr::new(&marker)),
            checkpoint: None,
        };
        assert!(received.notice_owed());
    }

    /// The shells that hold the notice themselves get the copy inside the branch too, or the second prompt never runs.
    #[test]
    fn a_shell_that_decides_the_first_prompt_gets_the_whole_stand_down_in_one_branch() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell] {
            let lines = |owed| {
                stand_down_lines(
                    shell,
                    std::path::Path::new("/h/.ocx/bin/ocx"),
                    &WatchSet::default(),
                    &header(Some(1)),
                    UnreadableReason::OtherMajor,
                    owed,
                )
            };
            let owed = lines(true);
            assert_eq!(owed.len(), 1, "{shell}: {owed:?}");
            assert!(owed[0].starts_with("if "), "{shell}: {owed:?}");
            assert!(prints_notice(&owed), "{shell}: {owed:?}");
            assert!(
                owed[0].to_ascii_lowercase().contains("stood"),
                "{shell}: the copy is in the branch: {owed:?}"
            );
            assert!(
                !lines(false)[0].starts_with("if "),
                "{shell}: with nothing to print there is nothing to hold"
            );
        }
    }

    /// An `env.nu` from before the field reads the same plan, so a plan without messages must not grow a key.
    #[test]
    fn messages_ride_beside_the_plan_and_only_when_there_are_any() {
        let plan = empty_plan();
        let document = |messages: &[String]| {
            serde_json::to_value(PlanDocument { plan: &plan, messages }).expect("a plan serializes")
        };
        assert_eq!(document(&[]), serde_json::to_value(&plan).expect("a plan serializes"));
        let with = document(&["ocx: m".to_owned()]);
        assert_eq!(with["v"], 1);
        assert_eq!(with["messages"], serde_json::json!(["ocx: m"]));
    }

    // ── nushell's Plan carries the binary's own writes ─────────────

    fn sets(plan: &Plan) -> serde_json::Value {
        serde_json::to_value(plan).expect("a plan serializes")["sets"].clone()
    }

    fn value_of(sets: &serde_json::Value, key: &str) -> Option<String> {
        sets.as_array()?
            .iter()
            .find(|entry| entry["key"] == key)
            .map(|entry| entry["value"].as_str().expect("a string value").to_owned())
    }

    /// The shim builds the gate string without asking the binary, so its fields must be the binary's, in its order.
    #[test]
    fn the_nushell_shims_gate_string_names_the_signals_the_binary_folds() {
        let folded = std::cell::RefCell::new(Vec::new());
        let value = hook::gate_value(7, "/cwd", |key| {
            folded.borrow_mut().push(key.to_owned());
            None
        });
        assert_eq!(value.matches(' ').count(), 2 + folded.borrow().len() - 1, "{value:?}");

        let fields: String = folded
            .borrow()
            .iter()
            .map(|key| format!(" ($env.{key}? | default \"\")"))
            .collect();
        let expected = format!("let _ocx_gate = ([$nu.pid $env.PWD{fields}] | str join \" \")");
        assert!(
            ocx_setup::shims::ENV_NU.contains(&expected),
            "the nushell gate must fold the binary's signals in the binary's order\nwant: {expected}"
        );
    }

    #[tokio::test]
    async fn a_stand_down_plan_carries_the_copy_and_the_gate_and_stays_version_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut env = Env::clean();
        env.set("DIRENV_DIR", "/w");
        let gate = gate_entry_at(4242, dir.path(), &env).await;

        let plan = stand_down_plan(Some(OsStr::new(STALE_STATE)), Some(gate));
        let json = serde_json::to_value(&plan).expect("serialize");

        assert_eq!(json["v"], 1, "an added entry never bumps the structural version");
        let sets = sets(&plan);
        assert_eq!(value_of(&sets, "__OCX_ENV_STOOD_DOWN").as_deref(), Some(STALE_STATE));
        let gate = value_of(&sets, "__OCX_ENV_PWD").expect("the checkpoint rides the plan");
        assert!(
            gate.starts_with(&format!("4242 {} /w ", dir.path().display())),
            "pid, directory, then DIRENV_DIR first: {gate:?}"
        );
        assert!(
            sets.as_array()
                .expect("sets")
                .iter()
                .all(|entry| entry["type"] == "constant"),
            "the binary's writes are constants: {sets}"
        );
        assert_eq!(json["removes"], serde_json::json!([]));
        assert_eq!(json["restores"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn without_a_shell_pid_the_plan_carries_no_gate() {
        assert!(
            gate_entry(None, &Env::clean()).await.is_none(),
            "an older shim passes no pid, and the gate value names the recording shell"
        );
        let plan = stand_down_plan(Some(OsStr::new(STALE_STATE)), None);
        assert!(value_of(&sets(&plan), "__OCX_ENV_PWD").is_none());
        assert!(value_of(&sets(&plan), "__OCX_ENV_STOOD_DOWN").is_some());
    }

    /// A prompt that did not finish forgets its directory, or `cd` back to the applied one passes the gate.
    #[tokio::test]
    async fn an_unfinished_prompt_forgets_its_directory_instead_of_checkpointing() {
        for (shell, forgotten) in [
            (Shell::Bash, Some("__ocx_pwd=''")),
            (Shell::Zsh, Some("__ocx_pwd=''")),
            (Shell::Fish, Some("set -g __ocx_pwd ''")),
            (Shell::PowerShell, Some("$global:__ocxPwd = ''")),
            (Shell::Elvish, Some("set-env __OCX_ENV_PWD ''")),
            (Shell::Nushell, None),
            (Shell::Dash, None),
        ] {
            assert_eq!(super::closing_line(shell, false).as_deref(), forgotten, "{shell:?}");
            assert_eq!(super::closing_line(shell, true), hook::checkpoint(shell), "{shell:?}");
        }
        for pid in [Some(4242), None] {
            let entry = super::closing_entry(pid, &Env::clean(), false).await.expect("an entry");
            assert_eq!((entry.key.as_str(), entry.value.as_str()), ("__OCX_ENV_PWD", ""));
        }
    }

    /// A state no payload fits reads back empty, so a held line would be held at every prompt.
    #[test]
    fn a_state_whose_session_does_not_survive_the_write_holds_nothing() {
        let mut next = ExecState::default();
        next.session.tiers = (0..2000u64)
            .map(|index| {
                PathBuf::from(format!(
                    "/{:016x}{:016x}",
                    (index * 2 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15),
                    (index * 2 + 2).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
                ))
            })
            .collect();
        let (write, held) = super::write_or_hold(&ExecState::default(), &next, true);
        assert!(!held, "the next prompt could not know a line is owed");
        assert!(
            write
                .notice
                .is_some_and(|notice| notice.contains("outgrew its size limit"))
        );
    }

    /// Nushell parses stdout as a `Plan`, so a stale lock must reach it as data with the notice on stderr.
    #[test]
    fn a_stale_lock_refusal_for_nushell_is_a_plan_with_the_state_write_and_a_stderr_notice() {
        let error = ocx_package_manager::activation::SessionError::from(ocx_project::LockCurrency::Stale {
            lock_path: PathBuf::from("/work/acme/ocx.lock"),
        });
        let mut later = ExecState::default();
        later.session.fp = "fp-1".to_owned();
        let (plan, notices) = super::refusal_plan(&later, vec![format!("ocx: {error}")]);

        let json = serde_json::to_value(&plan).expect("serialize");
        assert_eq!(json["v"], 1);
        assert!(
            value_of(&sets(&plan), "__OCX_ENV_STATE").is_some(),
            "the announced stamp rides the plan: {json}"
        );
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(notices[0].contains("ocx.lock is stale"), "{notices:?}");
    }

    #[test]
    fn a_state_to_write_is_a_set_and_one_to_drop_is_a_restore_to_unset() {
        let mut plan = checkpoint_plan(None);
        append_state_write(
            &mut plan,
            &StateWrite {
                value: Some("2;payload".to_owned()),
                notice: None,
                session_kept: true,
            },
        );
        assert_eq!(value_of(&sets(&plan), "__OCX_ENV_STATE").as_deref(), Some("2;payload"));

        let mut plan = checkpoint_plan(None);
        append_state_write(
            &mut plan,
            &StateWrite {
                value: None,
                notice: None,
                session_kept: false,
            },
        );
        let json = serde_json::to_value(&plan).expect("serialize");
        assert_eq!(json["restores"], serde_json::json!([["__OCX_ENV_STATE", null]]));
        assert_eq!(json["sets"], serde_json::json!([]));
        assert_eq!(json["v"], 1);
    }

    #[tokio::test]
    async fn the_gate_records_the_shells_own_spelling_of_a_symlinked_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let real = dir.path().join("real");
        let link = dir.path().join("link");
        std::fs::create_dir(&real).expect("mkdir");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &link).expect("symlink");
        #[cfg(not(unix))]
        std::fs::create_dir(&link).expect("mkdir");

        let mut env = Env::clean();
        env.set("PWD", link.as_os_str());
        #[cfg(unix)]
        assert_eq!(
            logical_pwd(&env, &real).await,
            link.to_string_lossy(),
            "the shell's PWD names the working directory, so the gate compares that spelling"
        );

        env.set("PWD", dir.path().as_os_str());
        assert_eq!(
            logical_pwd(&env, &real).await,
            real.to_string_lossy(),
            "a PWD naming another directory is not trusted"
        );
        env.remove("PWD");
        assert_eq!(logical_pwd(&env, &real).await, real.to_string_lossy());
    }

    // ── the login stream ───────────────────────────────────────────

    #[test]
    fn c026_the_login_stream_of_an_unclaimed_pinned_shell_claims_and_applies_nothing() {
        let state = ExecState {
            selection: pinned("/work/p"),
            ..ExecState::default()
        };
        let shell = ShellProcess::new(4242, Some(7));
        let Login::Entered { state, changed } = claim_login(Inherited::Readable(state), Some(&shell), &[]) else {
            panic!("a readable state enters the login stream");
        };
        assert!(changed, "the claim has to be written");
        assert_eq!(
            state.session.token,
            Some(SessionToken {
                pid: 4242,
                started: Some(7)
            })
        );
        assert!(
            !login_applies_env(&state, None),
            "a pinned shell composes nothing at login"
        );
        assert!(!login_applies_env(&state, Some(&identity("/work/q"))));
    }

    #[test]
    fn c026_follow_cwd_composes_only_what_inherited_scopes_lacks() {
        let none = ExecState::default();
        assert!(
            login_applies_env(&none, None),
            "the control: nothing inherited composes"
        );

        let inside = state_with_scopes(vec![project_scope("/work/p")]);
        assert!(
            !login_applies_env(&inside, Some(&identity("/work/p"))),
            "inside an inherited project nothing is composed, global included"
        );
        assert!(
            login_applies_env(&inside, Some(&identity("/work/q"))),
            "an uninherited project still gets the global tier"
        );

        let global = state_with_scopes(vec![Scope::Global]);
        assert!(
            !login_applies_env(&global, None),
            "an inherited global tier is not composed again"
        );
    }

    #[test]
    fn c026_an_unreadable_state_stands_the_login_stream_down() {
        let unreadable = Inherited::Unreadable {
            header: header(Some(1)),
            reason: UnreadableReason::OtherMajor,
        };
        assert!(matches!(
            claim_login(unreadable, Some(&ShellProcess::new(1, None)), &[]),
            Login::StoodDown
        ));
    }

    #[test]
    fn c023_the_login_stream_writes_nothing_for_an_absent_state_without_tiers() {
        let Login::Entered { changed, .. } = claim_login(Inherited::Absent, Some(&ShellProcess::new(1, None)), &[])
        else {
            panic!("absent enters the login stream");
        };
        assert!(
            !changed,
            "the first prompt starts the session; the login stream seeds nothing"
        );
    }

    #[test]
    fn a13_the_login_stream_records_the_config_tier_list_in_the_session_cache() {
        let tiers = [PathBuf::from("/etc/ocx/config.toml")];
        let Login::Entered { state, changed } = claim_login(Inherited::Absent, None, &tiers) else {
            panic!("absent enters the login stream");
        };
        assert!(changed);
        assert_eq!(state.session.tiers, tiers);
    }

    #[test]
    fn d12_a_token_less_login_stream_never_claims() {
        let state = ExecState {
            selection: pinned("/work/p"),
            ..ExecState::default()
        };
        let Login::Entered { state, changed } = claim_login(Inherited::Readable(state), None, &[]) else {
            panic!("a readable state enters the login stream");
        };
        assert!(!changed);
        assert_eq!(state.session.token, None);
    }
}
