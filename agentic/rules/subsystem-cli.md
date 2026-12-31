---
paths:
  - crates/ocx_cli/src/**
---

# CLI Subsystem

Thin CLI shell. Clap at `crates/ocx_cli/src/`. One file per subcommand. Output via `Printable` trait.

> **Authority:** `.claude/artifacts/handshake_toolchain_cli.md` (signed 2026-05-16). `ocx shell hook`, `ocx shell init`, `ocx shell env`, root `ocx install/uninstall/select/deselect/which/deps` and `ocx ci` (the **command**) describe the **deleted** model: do not implement. Root `ocx exec` is live (toolchain-tier, renamed from `ocx run`). CI export is NOT a command: it is the `--ci[=provider]` flag on `ocx env` / `ocx package env` (handshake §6, ADR `adr_ci_env_export_flag.md`).

## High-Level vs OCI-Tier Layering

Tier table, command lists, deleted-command table → `subsystem-cli-commands.md` § Layering: Toolchain-Tier vs OCI-Tier, § Toolchain-Tier Commands, § OCI-Tier Commands, § Deleted vs Deprecated Commands. Toolchain-tier commands operate on `ocx.toml` + `ocx.lock`; missing `ocx.toml` = usage error (exit 64). OCI-tier commands (`ocx package <verb>`) take OCI identifiers and never consult `ocx.toml`. Removed root commands exit 64 (clap usage error → EX_USAGE, via `clap_parse` / `App::run`).

**One documented OCI-tier carve-out (#98):** `ocx package verify` reads `[[trust.policy]]` from the project `ocx.toml` when `--certificate-identity`/`--certificate-oidc-issuer` are omitted. Operator `config.toml` trust set is authoritative (`trust::resolve_tiered`: a project policy can only add trust for scopes no operator policy governs). Scoped SOLELY to trust policy (never package resolution), a security concern, policy mode only (no flags). ADR `adr_trust_policy.md`.

## Command Taxonomy

Command grammar and flags → `subsystem-cli-commands.md`. Implementation notes only:

- `--global` is a root flag, see "Cross-Cutting: `--global` Toolchain Tier".
- `ocx status`: offline, no flock, no staleness gate. A missing / stale / unparseable lock is payload with exit 0 (every other project-tier command refuses on exactly those). Takes NO selectors (`-g` would only hide rows from a keyed object; unlike `inspect`, where selection decides what composes). Routes through `project_context::resolve_project_paths` + `ProjectConfig::from_path` + `ProjectLock::from_path`, deliberately NOT `load_project_with_lock`.
- `ocx inspect`: shares `api::data::package_inspect::InspectReport` verbatim with `ocx package inspect` (one schema, both tiers), keyed by binding, plus the composed `env` array. Pipeline, same order as `ocx exec`: `select_tool_set` → `project_context::filter_by_names` → `check_duplicate_selection` → `resolve_selected_tools` → `inspect_all`. Needs a current lock (78 / 65).
- `ocx env`: output format is a **context-only concern** (root `--format`, default plain; no subcommand `--format`, handshake §3 amended 2026-05-19). `--shell[=NAME]` is the ONLY eval-safe channel. Installs on miss by default (`options::Pull`, eager default): a present tool resolves locally with no network, only a genuine miss pulls; `--no-pull` = offline local probe (warn on stderr + omit); the global tier never installs.
- `ocx shell`: opens `$SHELL` (else parent shell) inside the project environment composed like `ocx exec`. Pinned session: composed once for the shell's lifetime; the prompt hook, reading `inherited_scopes` from `__OCX_ENV_STATE`, never recomposes a scope the shell already holds, so leaving the project resumes activation. Records consent like `exec`; `--no-consent` opts out. Program resolves against the ambient `PATH` before composition; `cmd` uses `%ComSpec%`; the Windows parent ignores Ctrl-C while the child runs.
- `ocx shell allow [PATH]`: writes a consent stamp for the project governing PATH (default cwd), resolved through the full precedence chain with PATH substituting for the CWD (`resolve_project_paths`'s `walk_from`). One of two stamp writers outside the seven mutating commands (`ocx init` is the other, unless `--no-consent`, `options::Consent`). **The one writer `OCX_NO_CONSENT` does not reach**: it calls `consent::record` directly, not `project_context::record_activation_consent_over`, because it *is* the explicit gesture the variable exists to tell machine invocation apart from. Exit 64 when no `ocx.toml` governs PATH, and when the target is `$OCX_HOME` (A-44), enforced once in `consent::record`'s `same_dir` guard and surfaced by `Recorded::OcxHomeNeedsNoStamp`, never re-tested at the CLI.
- `ocx shell revoke [PATH]`: `consent::revoke`. Idempotent: absent stamp = exit 0 + `nothing to revoke` status line. Never touches `[shell.consent]` grants (in `config.toml`).
- `ocx shell state [-v/--verbose]` (ADR Decision 10, C-050): read-only per-prompt-reconciliation diagnostics. Default = the answer only (`$OCX_HOME`, project in effect, active/inert verdict, and when inert the enumerated reason + one-line `fix:`). `--verbose` adds evidence (decoded ledger + carrier accounting, fingerprint watch set with sizes/mtimes, project state key + stamp, hook ladder). `--verbose` is a **plain-rendering tier, not a payload**: `VerboseShellState` serializes as its inner `ShellStateReport`, so root `--format json` emits the complete report at either verbosity (same contract as `VerboseVersionData`). Colour from `DataInterface::theme()` (`Theme::alert`/`ok`/`label`), never raw ANSI. **Never eval-able**: no line is valid `export`/`set`/`$env.` syntax in any arm, either tier, coloured or not (assertions strip ANSI first, paired with a colour-parity check). Exit 0 in every reportable state (inert, corrupt ledger, over-cap, yielded); exit 74 only if `$OCX_HOME` is unreadable. Not a stamp writer: a named non-member of the consent-stamp allowlist.
- `ocx shell hook|init|env`: **DELETED** (handshake §7); no tombstone row, so it fails as a clap usage error (exit 64).
- `ocx config setup`: shares `ocx_setup::apply_managed_config` and `command/config_setup.rs::resolve_managed_config_arg` (flag > `OCX_MANAGED_CONFIG` > seed) with `ocx self setup --managed-config`. Nothing resolved → exit 64; dirty `[managed]` fence without `--force` → exit 81; `--managed-config ""` clears. Rest of `config` group → `subsystem-cli-commands.md` § Managed-Config Commands.
- `ocx self setup`:
  - Re-running is safe (shims and blocks are diff-gated).
  - Session PATH: registers the ocx install `bin` dir, then `$OCX_HOME/toolchain/active/bin`, in that order (`setup::register_session_path` in `ocx_setup/src/session_path/`; `HKCU\Environment\Path` on Windows, `~/.config/environment.d/ocx.conf` on Linux, a `~/Library/LaunchAgents` plist on macOS). Only the global tier: a project's `.ocx/toolchain/active/bin` never reaches a session PATH by ocx's own hand. A session-PATH *write* failure is an outcome (warn, exit 0); a value that cannot be *encoded* for the host format is refused before any write (exit 78).
  - `--toolchain-activate MODE` writes `activate` into `$OCX_HOME/ocx.toml` only (global tier, never the project in effect); see "Toolchain Activation".
  - `--no-modify-path` (or truthy `OCX_NO_MODIFY_PATH`) writes shims only: skips profiles **and** session-PATH registration (stores reported `SkippedOptOut`). The opt-out **persists** as `[shell] modify_path = false`. `OCX_NO_MODIFY_PATH` is boolean-parsed (1/y/yes/on/true, 0/n/no/off/false; other non-empty → exit 78 naming the variable: every public closed-grammar `OCX_*` variable declares `on_invalid = ErrorInCommand` or, when it decides trust, network access or a place on disk, `ErrorAlways`; the download ahead of a version handover reads the first kind as not set; and only a foreign variable such as `CI`, or a config-file value, still falls back): "any non-empty string = true" is NOT the contract. `VERSION` grammar, exits → `subsystem-cli-commands.md` § Installation Management Commands; read by `command/self_group/setup.rs::env_modify_path`.
  - `--profile`/`--no-profile` persist as `[shell] profiles` (absent = auto-detect, `[]` = no blocks, a set list replaces detection, never unions).
  - Dirty managed block (user edits inside the fence) without `--force` → exit 81 (`PolicyBlocked`; scripts: `case $? in 81)`). 82 is `Unsupported` ([`adr_exit_code_taxonomy.md`](../artifacts/adr_exit_code_taxonomy.md)); `self setup` never exits it.
- `ocx self update` after a binary swap: the new binary is re-executed as `ocx self setup <tag>@<digest> --handoff` (`hand_off_setup`, `crates/ocx_package_manager/src/tasks/update_check.rs`). `--handoff` is hidden: heals an existing ocx-authored profile block / shim, never introduces one, writes no config, so an update never adopts an opted-out surface and never clobbers a user-edited block (stays dirty → run `ocx self setup --force`). Refresh failure is non-fatal to the update.
- `Self_` is in the auto-check **skip list** (`app.rs` `should_check_for_update`): `self activate` runs on every shell startup and must not trigger a background update check. Applies to all `Self_` variants, `self setup` included.
- `ocx self activate`: emits eval-safe PATH prepend + completion injection + what the global `activate` selects; called from `$OCX_HOME/env.sh` at shell startup. In a hooked shell that last part is one nested `ocx --global self activate --reconcile` call that also records it (`hook::startup`, `record_shell_start`), else a plain prepend or `ocx --global env` eval. Completion detail, `--completion`/`--no-completion`, hidden `--interactive`/`--no-interactive` → `subsystem-cli-commands.md` § Installation Management Commands.

## Cross-Cutting: OCX Version Choice (ahead of the parse)

- **Order in `App::run`**: the version decision (`app/pre_read.rs` reads argv, `app/use_version.rs` decides, `app/use_version/choose.rs` gathers the facts and hands over) stands at the top, ahead of `ColorMode::from_args`, removed spellings, clap and plugin dispatch. Anything that can print or refuse ahead of it answers for a command line that belongs to another version.
- **A new root option with a value takes only `--name=value`** (`require_equals`), and no short letter with a value: the installed OCX finds the command word of later versions with a closed table that cannot learn new names. Unit test `new_root_values_need_an_equals_sign`. A table row is never removed.
- `main` takes the handover marker before the runtime starts (one thread only). Contracts: [`adr_ocx_version_selection.md`](../artifacts/adr_ocx_version_selection.md).

## Design Rationale

CLI thin on purpose: business logic lives in the library crates (`ocx_package_manager`, `ocx_project`, `ocx_setup`, …) so other consumers reuse it (mirror tool, future SDK). Single `Context` struct, lazy init, no unused client/index built. `Printable` gives each report type its own formatting (plain + JSON), enforcing the single-table rule without a central formatter. Pattern catalog → `arch-principles.md`.

## Module Map

| Path | Purpose |
|------|---------|
| `main.rs` | Entry point (tokio runtime) |
| `app.rs` | CLI parser root + `Cli` struct |
| `command.rs` | `Command` enum dispatching to subcommands; `External(Vec<OsString>)` variant routes unknown names to plugin dispatch |
| `app/context.rs` | `Context`: per-invocation state (`FileStructure`, indexes, `PackageManager`, `Api`, …) |
| `app/context_options.rs` | `ContextOptions`: seven global flags (`--remote`, `--offline`, `--frozen`, `-q/--quiet`, `--color`, `--format`, `--json`: parse before or after the subcommand) and the root-only ones (`--config`, `--project`, `--global`, `--jobs`, `--index`, `--blob-dir`, `--cache-dir`, `--log-level`) |
| `app/update_check.rs` | Self update check: notice, and the `apply` hook that installs after the command |
| `app/background_check.rs` | The one gate in front of every background check that reaches the network |
| `app/managed_config_check.rs` | `[managed]` refresh tick, behind the shared gate |
| `app/toolchain_drift_check.rs` | Toolchain drift notice, behind the shared gate |
| `app/version.rs` | Version string accessor |
| `app/plugin_dispatch.rs` | Git/cargo-style external subcommand dispatch; see "Cross-Cutting: Plugin Dispatch" |
| `command/*.rs` | One file per subcommand |
| `command/removed.rs` | Permanent tombstone table: a removed command or flag answers exit 64, `removed_spelling`, before plugin lookup |
| `command/deprecated.rs` | Open-window tables: hidden renamed spellings, and visible flags that end with the older format they select; stays until 1.0.0, when each row becomes a `removed.rs` row |
| `command/stability.rs` | Stability level of every leaf (stable, experimental, internal); a label in help, `cli.json` and the docs, no runtime gate |
| `command/env.rs` | OCI-tier `ocx package env` |
| `command/toolchain_env.rs` | Toolchain-tier composed-env command (`ocx env`) |
| `command/toolchain_exec.rs` | Toolchain-tier child-spawn command (`ocx exec`) |
| `command/package.rs` | OCI-tier `ocx package` group dispatcher |
| `conventions.rs` | Shared CLI helpers (`resolve_ci_arg`, `export_ci`, `refuse_spaced_enum_value`) |
| `api.rs` | `Api` facade: dispatches JSON vs plain text |
| `api/data/*.rs` | Report data types implementing `Printable` |
| `options/*.rs` | Shared arg parsing helpers |

## Command Module Structure

A command group with subcommands is **flat, not a subdirectory**: no `mod.rs` (`arch-principles.md` "one concept per file"):

- `<command>.rs`: dispatcher only (the `Subcommand` enum + `execute` delegating to each leaf).
- `<command>_<subcommand>.rs`: one leaf per subcommand (`Args` struct + `execute`).
- `<command>_common.rs` (optional): helpers shared by 2+ leaves.

Exemplars: `package.rs` + `package_{create,push,test}.rs`; `index.rs` + `index_{list,update}.rs`; `patch.rs` + `patch_{freeze,sync,push,test,why}.rs`.

A leaf can itself dispatch a **nested** group, still flat files: `package.rs` (`Cascade(#[command(subcommand)] …)` variant) + `package_cascade.rs` (dispatcher, `CascadeGroup`) + `package_cascade_{check,repair}.rs`. `ocx package cascade check`/`repair` is the first command two levels below `package`.

## Flag Naming Convention

Name a flag for the thing it denotes (semantic domain name), never suffixed `-file`/`-path` (Warn-tier). That suffix is reserved for a flag that **writes to** a file (output sink), e.g. `--export-file`. `--metadata`, `--readme`, `--logo`, `--script` take a file path as input and carry no suffix. A qualifier distinguishing a local resource from a registry identifier belongs in the domain word (`--companion-archive`), not a `-file` suffix.

**One exception: a shared file with two ends.** A `-file` flag may also *read* a file another OCX command wrote, when both ends deliberately carry one spelling: `push --tags-file` and `cascade repair --tags-file` write the tag list that `announce --tags-file` and `sign --tags-file` read. Two names for one file is the worse failure, so the writer's spelling wins on the read side, and every writer of the same file spells it the same way.

## `--shell` Flag Convention

Declared `Option<Option<Shell>>` with clap `num_args=0..=1, require_equals=true, default_missing_value=…` (pattern from `package_push.rs`):
- `--shell` absent → structured-report path through the context `Api` (format = root `--format`, default plain; same for `ocx env` / `ocx package env` as every command)
- bare `--shell` (equals form, no value) → autodetect from `$SHELL`/parent; exit 64 if undetectable
- `--shell=bash` → explicit shell

`require_equals=true` guarantees a following positional (`ocx package env --shell ripgrep`) is never swallowed. `--shell=sh` resolves to `Shell::Dash` via `PossibleValue::new("dash").alias("sh")` (`ocx_shell/src/shell.rs`): **no new enum variant**, zero new match arms (handshake C5).

## Cross-Cutting: Paired Boolean Toggles (`--X`/`--no-X`)

Standing convention (owner request) for a boolean or tri-state mode as `--X`/`--no-X` (`options::Pull`, `options::BinScan`, `options::Completion`): flatten a dedicated struct with `#[clap(flatten)]`, declare both flags with `overrides_with` each other (POSIX last-wins; combining both is not an error, the `git --[no-]verify` idiom), resolve to a typed value via a method on the struct.

- **Struct location**: `crates/ocx_cli/src/options/<name>.rs`, one file per pair, flat. Templates: `options/pull.rs` (bistate, `enabled(default: bool) -> bool`), `options/bin_scan.rs` (tri-state, `mode() -> BinScanMode`).
- **Bistate vs tri-state**: bistate when "neither flag" resolves to one fixed default and the flags only override it (`--pull`/`--no-pull` around an eager default). Tri-state when "neither" is its own behavior, not "off" (`--bin-scan`/`--no-bin-scan`: neither = `Auto`, not `--no-bin-scan`'s `Off`). Model tri-state as an enum from a `mode()` method; never overload one `bool` for three states.
- **A pair whose ladder resolves elsewhere returns `Option<bool>`**, not a `bool` or enum. `options::Consent` is the instance: `--consent`/`--no-consent` sit above `OCX_NO_CONSENT`, read once at the write seam (`project_context::record_activation_consent_over`), not at the eight commands reaching it. `Consent::explicit()` answers "what did the user type" (`None` = neither); the seam fills `None` from the env. A collapsing `bool` accessor would make the env var unheard; reading the env at *both* levels would make it outrank the flag. Neither failure is visible in a diff of either site alone, so `c400_the_consent_env_var_is_read_only_at_the_seam` pins the read to one depth.
- **The refusal, and only the refusal, crosses a spawn.** An explicit `--no-consent` is written into the child's `__OCX_ENV_STATE` as narrowing header name `n=no_consent` (`PolicyInputs::to_write`; the projection writes no public `OCX_*`); an ambient `OCX_NO_CONSENT` (`Propagation::UserInput`) is inherited untouched. So a nested ocx inherits a `--no-consent` that would otherwise die with argv. Asymmetric on purpose: `--consent` leaves the field `false` and never *clears* an inherited refusal, because it answers for the one project this invocation targets, not everything the child touches.
- **Never read the raw booleans** in a command's `execute`; go through the struct's resolution method, so call sites and tests reason about the mode name.

## Cross-Cutting: `--lazy-mode` / `--lazy-report` (deferred tools)

`--lazy-mode <never|always>` is flattened from `options::LazyMode` into the **seven** env-composing commands, and **only** those. Never read the raw field at a call site: `LazyMode::mode()` returns the ladder's *top tier* (`Option`; `None` = "inherit", never "resolves to `never`"), fed to `lazy::LazyModeLadder::cli`.

| Command | Tier | Why it takes the flag |
|---|---|---|
| `ocx env` | project | composes |
| `ocx exec` | project | composes, then spawns |
| `ocx pull` | project | pre-warms; a deferred tool is skipped rather than pulled |
| `ocx direnv export` | project | composes; the `ocx.toml` tiers defer a tool with no flag typed, so a direnv-composed environment ignoring `lazy-mode` would differ from the `ocx env` one for the same project |
| `ocx package env` | OCI | composes |
| `ocx package exec` | OCI | composes, then spawns |
| `ocx package which` | OCI | reports the path a name would resolve to, which the policy selects |

**`ocx package install` and `ocx package select` never accept it** (unknown-argument usage error): both write the `candidates/` + `current` symlink namespace, and a symlink must never point at a shim directory, so they always materialize.

`--lazy-report <silent|progress>` is a **separate four-tier ladder** on `ocx launcher shim` (the process that materializes), not on the composing commands. No `[group.<g>]` tier: `lazy-mode` resolves while composing, where the group is known; `lazy-report` resolves in a separate process that receives only a pinned identifier and a basename and cannot learn the group. A settable-but-unreadable tier is the defect, so it is absent rather than ignored.

Both value grammars are **case-sensitive** (nothing sets `Arg::ignore_case`); only the env readers `LazyMode::from_env` / `LazyReport::from_env` fold case, and an unrecognized value exits 78 naming the variable (`on_invalid = ErrorInCommand`), an empty one is ignored.

## Cross-Cutting: `--env` Per-Invocation Override

`--env KEY[:TYPE]=VALUE` is flattened from `options::EnvOverride` into **every** env-composing command, both tiers: `exec`, `env`, `direnv export` (project); `package exec`, `package env`, `package test`, `patch test` (OCI). Never read the raw `Vec<String>`; use `EnvOverride::entries(cwd)`.

- **It does not cross the tier boundary.** Per-invocation CLI argument, not project configuration. OCI-tier commands carry `EnvScope::Package { env }`, which has no `no_patches` and no project entries by construction, so they still read no `ocx.toml`.
- **`-g` is project-tier only** (`options::GroupSelection`). On an OCI-tier command it would parse and silently do nothing (no groups without a project file).
- **Export/execute parity.** `ocx exec` never prints (it replaces the child via `exec`), so `ocx env --env X` must compose exactly what `ocx exec --env X` executes with. Same for `package env` / `package exec`. Tests assert both against one shared oracle.
- **A command that composes AND spawns goes through the projection.** `exec_env::project` (`crates/ocx_package_manager/src/exec_env.rs`, reached via `apply_child_env`) records the composed entries in `__OCX_ENV_STATE`, so a generated entrypoint launcher re-entering `ocx launcher exec` replays the override instead of silently reverting it. `ocx exec` and `ocx package exec` both do. The same inputs carry `identities: Some(&LaunchIdentities::from_infos(..))` for the composed roots; with `None` a launcher matches patch rules only by `*`, since its package dir has no name.

## Cross-Cutting: CI Env Export (`--ci`)

`--ci[=PROVIDER]` is a third emit branch on `ocx env` and `ocx package env`, beside `--shell` and the structured report. It writes the composed env into a CI system's persistence channel so tool dirs/vars reach **later** pipeline steps (`--shell` affects only the current step). Handshake §6; ADR `adr_ci_env_export_flag.md`. Library half in `ocx_shell::ci` (`CiFlavor`, `github_flavor.rs`, `gitlab_flavor.rs`); CLI wiring is three helpers in `conventions.rs` (`resolve_ci_arg`, `export_ci`, `refuse_spaced_enum_value`).

**A `require_equals` flag declared beside a positional calls `refuse_spaced_enum_value` when the positional's value space does not plausibly collide with the flag's value vocabulary.** Three do (`package env --ci`, `package push --ci-annotations`, `package push --build-timestamp`); `--shell` deliberately does not. Each call site states its own precondition; the discriminator and the `--shell` trade are in that helper's `ponytail:` comment.

- Declared `Option<Option<CiFlavor>>` with `num_args=0..=1, require_equals=true, conflicts_with = "shell"` (same grammar as `--shell`). Bare `--ci` autodetects from `$GITHUB_ACTIONS` / `$GITLAB_CI`; exit 64 if none detected.
- Values: `github` (alias `github-actions`), `gitlab` (alias `gitlab-ci`).
- `--ci` ⟂ `--shell` (clap `conflicts_with`, exit 64).
- `--export-file PATH` is `requires = "ci"` (exit 64 without it). GitLab-only: rejected for `--ci=github` (exit 64) in `export_ci`.
- **GitHub** (`--ci=github`): inferred two-file sink: appends to `$GITHUB_PATH` (path entries) and `$GITHUB_ENV` (everything else). Explicit `--ci=github` outside GitHub Actions fails `from_env()` with exit 78 (`ConfigError`): an invalid public `OCX_*` value or an explicit misconfigured channel is strict: exit 78, never a silent fallback.
- **GitLab** (`--ci=gitlab`): JSON-lines `{"name","value"}`, one per key, to `--export-file` or stdout. No path channel: `PATH` and every path var are flattened (prepend package values to existing, join with `PATH_SEPARATOR`).

**Not `package push --ci-annotations[=PROVIDER]`** (`package_push.rs`): a same-shaped flag (`Option<Option<CiFlavor>>`, `num_args=0..=1, require_equals=true`, bare autodetects) deriving OCI annotations (`org.opencontainers.image.{source,revision,created,version}`) from the CI environment onto the pushed index, not emitting a composed env. Reads its own variables (`package_push/annotations.rs`): `$GITHUB_SERVER_URL`/`$GITHUB_REPOSITORY`/`$GITHUB_SHA` and `$CI_PROJECT_URL`/`$CI_COMMIT_SHA`/`$CI_PIPELINE_CREATED_AT`, plus `$SOURCE_DATE_EPOCH` on either provider; the `--ci` flag touches none of them.

## `ContextOptions.format`: flattened `options::Format` (single format authority)

`ContextOptions.format` is a flattened `options::Format` group (`options/format.rs`) carrying `--format` plus its `--json` shorthand, resolved to `options::FormatMode` by `Format::mode()`. The single `Api::new` call site, `ContextOptions::build_api`, calls it: the **only** place a format is decided; the two flags are private to the group. **No subcommand declares its own `--format`/`--json` or builds its own `Api`**: `ocx env` and `ocx package env` report through `context.api()` like every command (handshake §3 amended 2026-05-19).

`--json` and `--format` are mutually `overrides_with` (POSIX last-wins both directions, same idiom as the boolean toggles). Two spellings of one value, not an on/off pair, so combining them is not an error. `conflicts_with` was rejected: it makes plain unexpressible when `--json` is injected from outside (shell alias or wrapper), leaving the user no way to override it back.

## Context Struct

Made once per command invocation via `Context::try_init(options, color_config)` (`app/context.rs`); fields (offline flag, project path, remote client, indexes, `FileStructure`, `Api`, `PackageManager`, …) are read there, not restated here.

## Command Pattern

Every command, same flow:

1. **Transform identifiers**: `options::Identifier::transform_all(packages, default_registry)`
2. **Call manager task**: `context.manager().task_all(identifiers, ...)`
3. **Build report data** from task return values (never from CLI args alone)
4. **Report**: `context.api().report(&data_type)?`

## Cross-Cutting: `--global` Toolchain Tier

`--global` is a **ROOT flag** (before the subcommand), peer of `--project`, defined **once** on `ContextOptions` as `pub global: bool` with `conflicts_with = "project"`. Of the context flags only `--remote`, `--offline`, `--frozen`, `-q/--quiet`, `--color`, `--format` and `--json` are global; `--global`, `--config` and `--log-level` stay root-only because a global argument copies its short letter into every subcommand, and `-g`, `-c`, `-l` already mean `--group`, `--cascade` and `--compression-level` there. Selects `$OCX_HOME/ocx.toml` as the project file for `add`, `remove`, `lock`, `update`, `pull`, `exec`, `env`. Canonical: `ocx --global <subcommand>`, e.g. `ocx --global add ripgrep:14`. Per-command `--global` flags and the `with_command_global` seam no longer exist.

Strict isolation:
- `--global` + `--project` → clap `conflicts_with` conflict (exit 64; clap usage errors map to EX_USAGE 64). No precedence guessing.
- `check_global_project_exclusivity` (`app/context.rs`, called from `Context::try_init`) closes env-sourced gaps (the `OCX_PROJECT` env) that clap `conflicts_with` cannot see.
- `ocx exec` is hermetic: without `--global` it reads only the in-effect project file; the global file is never consulted.
- `ocx --global exec -- cmd` composes the global toolchain env for the child only; never mutates the parent shell.
- `--global` has no env-var form; a child ocx selects its own tier, so a nested `--project` cannot hit the exclusivity check.
- No implicit `$OCX_HOME/ocx.toml` discovery: project resolution is explicit `--project`/`OCX_PROJECT` → CWD walk → None.
- `ocx package install --global` → clap unknown-flag error (exit 64). `--global` is NOT on any `ocx package` subcommand.

Activation: `ocx self setup` writes `$OCX_HOME/env.sh` (per-family siblings for fish/nu/elvish/PowerShell) and appends a managed activation block to the login profile. The install script bootstraps the binary then delegates to `ocx self setup`. No `$OCX_HOME/init.<shell>` static files. ADR: `adr_global_toolchain_tier.md`.

## Cross-Cutting: Toolchain Activation (`activate`, `pinned`, `toolchain-dir`)

Two toolchain-tier settings resolve through one ladder, `ocx_project::ladder::Ladder<T>`: **CLI ▸ `ocx.toml` ▸ environment ▸ floor**. Each tier is independently optional; a `None` tier means "inherit from the next-less-specific one", never "take the floor". Only `Ladder::resolve(floor)` applies the floor, once every tier is `None`.

**The environment tier is the weakest, not an override.** `OCX_TOOLCHAIN_ACTIVATE` / `OCX_TOOLCHAIN_PINNED` sit *below* `ocx.toml`: an exported value loses to a project that states one and decides only for a project that states none. Opposite of the usual "environment beats config" reflex: never write a rule, help text or doc that inverts it.

- **`activate`**: `ocx.toml` key, `ActivateMode` = `env` | `bin` | `none`. `env` composes the toolchain environment on every prompt (the floor, `ACTIVATE_FLOOR`); `bin` puts `<home>/toolchain/active/bin` on `PATH` and composes nothing else (a tool resolves by its trampoline when run); `none` does neither. **No `--activate` flag**: the ladder's CLI tier is deliberately unpopulated (C-006/C-042). `ocx self setup --toolchain-activate MODE` is not that tier: it *writes* the key into `$OCX_HOME/ocx.toml`. Unrecognised `ocx.toml` value = parse error (exit 78); unrecognised `OCX_TOOLCHAIN_ACTIVATE` exits 78.
- **`pinned`**: `ocx.toml` key plus paired `--pinned` / `--no-pinned` (`options::Pinned`, `overrides_with`, last-wins), declared by `ocx exec` and `ocx env` and nothing else. `--pinned` selects digest paths (the exact packages `ocx.lock` pins now, consulting no `links/<group>/<entry>` link); `--no-pinned` selects the rendered links, so a later `ocx update` takes effect with no re-render. Following the links is the floor (`PINNED_FLOOR`). `Pinned::pinned()` returns `Option<bool>`; `None` = neither flag, so file and environment tiers still speak: never collapse it to `false`. The resolved value also reaches `ocx pull` (`RenderRequest.pinned`, deciding what the render writes) and `ocx shell state` (reporting), neither of which declares the flag: `ocx pull` omits it on purpose (RUL-72), because it would be inert on the tree it renders and accepting it would read as if it changed something.
- **`toolchain-dir`**: `config.toml` root-level key (not `ocx.toml`) relocating every **project** toolchain home under one contained root: `<root>/<project-key>/toolchain`, keyed by the same 16-hex `name_for_path` the `projects/` ledger and `state/projects/<key>/` use (`ocx_project::toolchain_home::resolve_toolchain_home`). The global home ignores the key (C-016). Validation is `ToolchainRoot::resolve` (`ocx_config`) at the `config.toml` seam: a relative root, a path that exists and is not a directory, and an insufficiently contained one are refused there. `ToolchainRoot` is constructible only by that call, so an unvalidated path cannot reach the resolver.

## Cross-Cutting: Shell Startup and Prompt Output

**A new terminal prints nothing** (owner ruling 2026-12-31), whatever state the project is in: healthy, stale lock, not consented, no host build, not installed. Prompt themes that draw early (powerlevel10k instant prompt) report any byte printed before the first prompt is drawn, and the hook's **first** run is still inside that window ([#874](https://github.com/ocx-sh/ocx/issues/874)).

Applies to every change that adds, moves or rewords output reachable from `ocx self activate` (with or without `--reconcile`), `$OCX_HOME/env.*` or the emitted hook body. Code: `command/self_group/activate.rs`, `ocx_package_manager/src/activation.rs`, `crates/ocx_shell/src/shell/{hook.rs,reconcile/}`, the shims in `ocx_setup`.

- **Startup stream and first prompt: zero bytes** on the terminal, stdout and stderr. A notice due there waits for the second prompt; never drop it, because someone who always opens the terminal inside the project would not see it. `cd` into a project later prints at once.
- **Channel:** `Shell::emit_message`, code on stdout that prints to stderr when eval'd. The shims and the hook discard the binary's own stderr, so `log::warn!` or `eprintln!` is a message nobody sees; plain text on stdout is run as shell code.
- **Once per change of message**, never on every prompt (`activation::announced` / `already_announced`).
- **Never silent on failure:** an error the user must act on reaches a line and `ocx shell state`, not only `log::debug!` ([#906](https://github.com/ocx-sh/ocx/issues/906)). The exit code stays 0.
- **A composed prompt that refuses a project the shell just entered, or holds a line, clears the shell's recorded directory:** it may have removed another project's environment, so returning there must reconcile.
- **Test per new message:** open a shell inside the triggering project and assert zero bytes through the first prompt, then the line exactly once.
- **Nushell runs the hook twice before it draws:** once from `env.nu`, once more when `config.nu` changed directory. The second run passes `--first-prompt`, which holds its line.

Three exceptions are left. The "ocx stopped updating this shell" line (stand-down, for a state an older or newer `ocx` wrote) still prints at the first prompt ([#910](https://github.com/ocx-sh/ocx/issues/910)). A state too large to carry the owed line prints it at once. In bash, zsh, fish and PowerShell a startup file that runs `ocx` after activation uses up the quiet first run.

## Cross-Cutting: Background Checks

Three checks ride along with a command: self update check, `[managed]` refresh tick, toolchain drift notice. All best-effort. None may fail a command or write to stdout.

**One gate.** `background_check::skip_reason(kill_switch, received, offline)` returns the first reason a check must not run, or `None`. Order: kill switch, `is_ci()`, offline, stderr not a terminal. A caller logs the reason at debug level. A new check calls this helper, never re-implements the gate. Kill switch is the only per-check input: `OCX_NO_UPDATE_CHECK` for the self check and drift notice, `OCX_NO_CONFIG_REFRESH` for the managed tick.

**Usage telemetry is not a background check.** The OTLP export of `adr_otel_telemetry.md` runs once after the command, only when an operator armed it, and exists to report CI runs, so it never calls `skip_reason`: neither `CI` nor a non-terminal stderr stops it. It keeps the rest of this contract: never fails a command, never writes to stdout, adds at most its timeout.

**One policy.** `ctx.update_policy()` yields a `ResolvedUpdatePolicy` (`self_policy`, `toolchain`, `interval`), resolved once per invocation by `ocx_config::update`. Precedence per key: env, then `[update]`, then default. No error path: an invalid file value falls through to the next source with one warning; an invalid env value exits 78 (`on_invalid = ErrorInCommand`). `toolchain` is never `Apply`. A check reads the policy only after the gate passed, so `ocx config` and `ocx version` print no `[update]` warning. `self_policy == Manual` returns before the probe so the throttle state file is untouched. Never add an `update` field to `ProjectConfig`: `[update]` is a personal `config.toml` setting; the managed tier and `ocx.toml` must not carry it. Throttle convention (`throttle: Option<Duration>`, state-file touch policy, drift markers) → `subsystem-package-manager.md` § Update-Check Throttle Convention.

**Hook sites in `App::run`**, after `Context::try_init`, under `!in_seam()`:

| Site | Gate | Runs |
|------|------|------|
| `update_check::check_for_update(&ctx)` | `should_check_for_update` | Before the command; returns `Option<SelfUpdate>`: `Notice(row)`, or `Apply(identifier)` only for `self = "apply"` with an update available. Skipped under `--frozen` |
| `managed_config_check::check_for_managed_config_refresh(&ctx)` | `should_check_managed_config_refresh` | Before the command |
| `toolchain_drift_check::check_for_toolchain_drift(&ctx)` | `should_check_toolchain_drift` | Before the command; returns notice rows |
| `update_check::apply_pending(&manager, &identifier, &handoff)` | `Some(Apply)` from the first row | After `command.execute`, on `Ok` and on `Err` |

**Static warnings on environment evaluation.** `app.rs::is_env_evaluation_command` (an exhaustive `leaf_evaluates_environment` match over `Leaf`, so a new verb is a compile error until decided) names the commands whose stderr a shell hook or script reads: `env`, `exec`, `package env`, `package exec`, `direnv export`, `launcher exec`, `launcher shim`, `self activate`, `shell completion`, `shell state`. `App::run` sets `ocx_util::diagnostics::set_quiet` from it before any config loads; sites that print config, context-init, index-trust, reserved-key and optional-patch warnings go through `ocx_util::diagnostic_warn!`, which logs at DEBUG when quiet and at WARN otherwise. Errors and refusals never use it, and it never mutes the global log level. A new static warning on those paths uses the macro, not `log::warn!`.

`should_check_toolchain_drift` is an exhaustive match (a new command is a compile error until decided): the `should_check_for_update` skip set plus `Update`, `Upgrade`, `Lock`, `Add`, `Remove`, `Init` (`Shell(_)` and `External(_)` skip too). `apply_pending` takes the `Context` manager clone captured before `execute` consumes the context, because that manager carries `with_auto_verify`. It never changes the command's result. The throttle is touched before the outcome, so a failed apply is not retried within the interval.

The drift probe reads leaf digests through `index().remote_view()`, never runs `resolve_lock`. A project toolchain is probed only when `ocx_project::consent::evaluate` reports it consented, so a freshly cloned `ocx.lock` cannot make every command contact its registries. The per-prompt hook never runs any of these checks.

User-facing surface: generated `website/src/content/docs/reference/configuration.md` `[update]`, and `reference/environment.md` `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE`, `OCX_UPDATE_CHECK_INTERVAL`, `OCX_NO_UPDATE_CHECK`.

**Cache prune after an install** is not one of these checks: it runs at the end of a command that installed at least one package, when a cache directory and a limit are set, it is not `read_only`, and `prune_interval` has passed. It never changes the exit code (at most one warning). Starting an installed tool never prunes.

## Cross-Cutting: Plugin Dispatch

`External(Vec<OsString>)` on `Command` routes unknown subcommand names to `ocx-<name>` binaries on `$PATH` (cargo / git / kubectl pattern). Order: `App::run` checks the tombstone table (`removed::find`) first, so a removed spelling answers exit 64 with `removed_spelling` and never reaches `External`; then clap matches built-ins; only then plugin lookup. Lookup searches absolute `PATH` entries only (relative and empty entries are skipped), and a name with a path separator or an empty name is refused. A not-found name suggests the nearest built-in (edit distance 2 at most) before the install hint. Dispatch fires from `App::run` before `Context::try_init`, so plugins bypass `FileStructure` / OCI client init. On Unix the plugin replaces the `ocx` process, so a signal sent to `ocx` reaches it; on Windows `ocx` waits for it. Its env is built through `exec_env::project`: it receives `__OCX_ENV_STATE` and `OCX_BINARY_PIN`, otherwise inherits the parent env, `Credential` variables included (trust boundary, see module doc). Built-ins always shadow plugins (clap matches built-in variants first). Plugin not-found exits 64 (`EX_USAGE`) with a stderr install hint. Implementation: `app/plugin_dispatch.rs`. ADR: `adr_cli_plugin_pattern.md`.

## Cross-Cutting: Exec-Env Projection

`exec_env::project` is the one projection that writes `__OCX_ENV_STATE` and `OCX_BINARY_PIN` into every ocx descendant. Any code that spawns a subprocess MUST build the child env through it (via `apply_child_env`) and run the child with `env_clear().envs(child.env)`. The firewall test in `crates/ocx_package_manager/src/launch.rs` (`firewall_tests`) pins every `exec_env::project(` call site; a new spawn path that disagrees with its projection table reds it. `ocx_env::Propagation` classes every variable (UserInput, SecretInput, SetupWritten, State, BinaryPin, HookLocal, Credential) and decides what a child sees; the state codec lives in `ocx_config::exec_state` (`types`, `header`, `decode`, `encode`, `policy`, `revert`, `display`). A new resolution-affecting variable is declared in `crates/ocx_env/src/vars.rs` with its `propagation` and documented in `website/src/content/docs/reference/environment.md`. Presentation fields (log-level / format / color) MUST NOT propagate via env.

Exec modes (`ExecModeOptions`, `crates/ocx_cli/src/options/exec_mode.rs`): the default layers the composition onto the calling environment; `--isolate` first reverts every value ocx applied to it; `--clean` starts from an empty environment holding only the composed variables. The two flags conflict.

### Credential variables

A process started by `ocx` inherits every variable a caller sets, secrets included. That covers `ocx exec`, `ocx package exec`, `ocx launcher exec`, a vendored launcher, plugin dispatch (`ocx-<name>`) and `ocx.run` in a test script. The five variables below pass to the child like `OCX_AUTH_*`, so a nested `ocx` can sign, announce over git and export telemetry. `--clean` starts the child empty and withholds them.

`Propagation::Credential` therefore means one thing: a secret that no state record holds in any form and that is never printed. `is_never_recorded` is wider: it also covers the `OCX_AUTH_*` prefix, which is not `Credential`. `unforwarded_keys()` is `HookLocal` plus `State` only. `ocx_env::credential_keys()` is the set of `Credential` variables. The test-script host reserves them for the `ocx.run` overlay only: a script cannot set one there, but `ocx.env` still reads them, since it hides nothing the composed environment holds. The record writer refuses a package `env` key equal to one of them.

Env vars carrying bearer credentials are read directly via `std::env::var` or `ocx_env`, and classed `Credential`. A direct read is compliant, not a forwarding-rule violation.

| Var | Read site | Holds |
|-----|-----------|-------|
| `OCX_IDENTITY_TOKEN` | `crates/ocx_cli/src/command/package_sign_common.rs::resolve_override_token` | Short-lived OIDC bearer token for Sigstore signing |
| `OCX_KEY_PASSWORD` | `crates/ocx_sign/src/sign/key_backend.rs::key_password` | Passphrase for a cosign `ENCRYPTED SIGSTORE PRIVATE KEY`; empty is legal, so absent and empty must stay indistinguishable |
| `OCX_SIGNING_KEY` | `crates/ocx_sign/src/sign/key_backend.rs::PemKeyBackend::open_env`, `crates/ocx_trust/src/lib.rs::compile_key_reference` | The signing key PEM itself, for `--key env://OCX_SIGNING_KEY`; a raw private key rather than a token |
| `OCX_ANNOUNCE_GIT_TOKEN` | `crates/ocx_announce/src/forge/credentials.rs::ForgeCredentials::resolve` | The push half of the forge credential pair, the secret of an HTTP Basic pair to `git push` |
| `OCX_TELEMETRY_HEADERS` | `crates/ocx_telemetry/src/destination.rs` (via `ocx_env::OCX_TELEMETRY_HEADERS.get()`) | Bearer headers for the operator's OTLP collector (`name=value` pairs). A nested `ocx` inherits them and sends them only to a `[telemetry].endpoint` from a config file |

Three variables are secret-shaped and not `Credential`. A reviewer should not read the absence as an oversight:

| Var | Why it is not a member |
|-----|------------------------|
| `OCX_ANNOUNCE_TOKEN` | A forge PAT, class `SecretInput`: inherited, written by nobody in ocx. `ocx-mirror` announces from a plugin process and reads it. |
| `OCX_AUTH_<slug>_TOKEN` | A name *pattern*, so a fixed `&[&str]` cannot hold it. `crates/ocx_script/src/ocx_module.rs::is_reserved_env_key` masks the family from Starlark by prefix. |
| `OCX_ANNOUNCE_GIT_USERNAME` | The user half of the HTTP Basic pair (default `gitlab-ci-token`). Holding it authenticates nobody. |

Reviewers: read these through their `ocx_env` declaration (a `secret` one yields `Sensitive`). A new bearer-secret variable, one whose value alone lets its holder act as the operator, must be declared in `crates/ocx_env/src/vars.rs` with `secret, propagation = Credential`, so no state record ever holds it. Add it to this table and to `website/src/content/docs/reference/environment.md` in the same change. `credential_keys()` carries the membership rule and the edit checklist. Where the new member has a sibling that stays out, say so on both rows.

Trust boundary: every process `ocx` starts, and so every composed package's tools, can read the credential variables the caller exported. A package `env` row may set `HOME` or `XDG_CONFIG_HOME` and so steer which config file a nested `ocx` reads. Open decision for the owner: whether the composer should refuse the config-discovery variables ([ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801)).

### Secret-bearing values: the `env://` convention

A flag that takes a secret takes an `env://VAR` reference to it, never the secret itself. `--key env://OCX_SIGNING_KEY` is the first instance and the general shape: a value in `argv` is visible to every process on the host, a value in a file needs a writable disk, and a variable needs neither. The reference names the variable; the variable holds the material. Adopt the same spelling for the next secret-bearing flag rather than inventing a second one.

An `env://` target is an ordinary variable. A nested `ocx` under `ocx exec` resolves the reference against its own environment, where package or project `[env]` may define `X`. Resolution never chains, and a resolved value is never projected into a child.

The conventional name `OCX_SIGNING_KEY` is `Credential`, so the state never records it. An operator who picks another name signs fine, but the state may record that variable when a package or project `[env]` composes it. Nothing can tell that name from any other variable in the environment.

## Quality Gate

Per task / review-fix iteration: `task verify:scoped --force`. No local full `task verify`, finalize included — CI is the full gate; `task verify:mark` is always allowed — pick the level the change needs (`workflow-git.md` § Verification Levels).
