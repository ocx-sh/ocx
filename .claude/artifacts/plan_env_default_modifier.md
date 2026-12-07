# Plan: `default` env modifier

## Status
- State:   review         <!-- planning → plan-approved → executing → review → done -->
- Tier:    high
- Updated: 2026-12-07
- Next:    the owner merges pull request ocx-sh/ocx#842
- Reviewed: 71039276c1c3e4ce32e68c23dca3e5825222a726
- Finalized: 2026-12-07 — two commits on `qui` (the unrelated discussion commit from local `main`, then the feature), pull request ocx-sh/ocx#842. Release gate green; `verify-deep.yml` run 47802074899 and the pull request checks green on the first pushed head after one rerun of the jobs a build-cache outage failed.

## Overview

- Source: [ocx-sh/ocx#690](https://github.com/ocx-sh/ocx/issues/690). Plan approved by the owner on 2026-12-06, with two rulings (below).
- Scope: medium. Reversibility: an additive interface change (a new `type` value on the metadata wire, in `ocx.toml`, in `--env`, in the launch record and in the report schemas).
- Feature branch: `qui`. Pipeline branches `hex/env-default-modifier--<pipeline>`, worktrees `.agents/worktrees/<pipeline>`.
- Decision record: `adr_env_modifier_types.md` gains D5 (pipeline `launcher-docs`).

## Objective

Every env modifier acts unconditionally on the caller's value: `constant` replaces, `path` prepends, `list` appends. A package or patch companion that ships a default (license file, proxy, cache directory) therefore clobbers a value the user, the machine or the CI job set on purpose. A fourth type, `default`, sets the variable only when the caller has not set it.

## Owner rulings (2026-12-06)

1. **Constant always wins.** Precedence per key: `constant` (any stage) > caller's value > last-declared `default`.
2. **Any present value blocks.** A value an outer ocx layer wrote blocks an inner default like any other value. No `__OCX_ENV_STATE` wire change. `--isolate` and `--clean` are the ways out.

## Semantics

A default stands in for the caller's value when the caller has none.

| Contributors for key K | Caller unset | Caller set (the empty string counts as set) |
|---|---|---|
| `default` V | V | caller's value; nothing applied or recorded |
| package `default` V1, patch `default` V2, project `default` V3 | V3 (last declared) | caller's value |
| `default` V and `constant` C, any order, any stage | C | C |
| `default` V and `path` p | `p<pathsep>V` | `p<pathsep>caller` |
| `default` V and `list` l | `V<sep>l` | `caller<sep>l` |

## Component Contracts

- **C-1 Vocabulary.** `ocx_launch::ApplyKind::Default` (re-exported as `ModifierKind`), spelled `default` in serde, `Display` and `FromStr`. The parse error names all four types.
- **C-2 Local fold.** `apply_one(existing, ApplyKind::Default, value, ..)` returns `existing` when present, else `value`.
- **C-3 Settle.** In `crates/ocx_launch/src/lib.rs`:

  ```rust
  pub trait EnvRow { fn key(&self) -> &str; fn kind(&self) -> ApplyKind; fn set_kind(&mut self, kind: ApplyKind); }
  pub struct Settled<R> { pub rows: Vec<R>, pub blocked: Vec<R> }
  pub fn settle_defaults<R: EnvRow>(rows: Vec<R>, fold: KeyFold, caller_has: impl Fn(&str) -> bool) -> Settled<R>
  ```

  Per key (compared under `fold`): when `caller_has(key)`, every `Default` row is dropped and returned in `blocked`. When any row for the key is `Constant`, every `Default` row is dropped (not reported). Otherwise the last `Default` row is kept, its kind rewritten to `Constant`, and it moves to the position of the key's first row; every other `Default` row for the key is dropped. All other rows keep their relative order. `rows` holds no `Default` kind, so settling again changes nothing.
- **C-4 Wire.** `Modifier::Default(DefaultValue { value })`, `"type": "default"`. No `separator`. Value templates resolve as on `constant`. `visibility` unchanged. Any other unknown tag still parses to `Modifier::Unknown`.
- **C-5 Entry helper.** `ocx_package::metadata::env::settle_entries(entries: Vec<Entry>, caller_has: impl Fn(&str) -> bool) -> Vec<Entry>`: calls `settle_defaults` with the host's key fold and writes one `debug` log line per blocked entry, naming the key and the declaring package.
- **C-6 Boundaries.** Each boundary settles once, against its own caller:

  | Boundary | Site | Caller |
  |---|---|---|
  | In-process fold | `apply_entries`, `ocx_package/src/metadata/env/apply.rs` | the env being folded onto |
  | Exec spawn | `apply_child_env`, `ocx_package_manager/src/exec_env.rs`, over composed and invocation rows together | the start env after mode handling (Layer: process env; `--isolate`: after revert; `--clean`: empty) |
  | Exporters | `ocx env`, `ocx package env`, `ocx direnv export`, after `reconcile_list_separators`; plain, JSON, `--shell` and CI flavors | the ocx process env |
  | Shell hook | `Outcome::settle_defaults(previous, live)` in `activation.rs` | C-8 |
  | Launcher | `ocx_shim/src/direct.rs` | the launch-time env after the record's `unset` |
- **C-7 Exec state.** An applied default is recorded as an ordinary `Constant` record with prior `Unset`. A blocked default leaves no record. The replay payload carries no default: the child env already holds the outer result.
- **C-8 Hook.** Start from a copy of the live env. Revert, newest first, every record the next state rebuilds (through `exec_state::revert`, which acts only while the live value equals the recorded one). Settle the global entries against that env and apply them. Settle the project entries against the result. Outcomes: first entry sets V; a lock change V1 to V2 refreshes; a user export after activation wins and the record retires without a restore; leaving the project unsets; a live global-scope value blocks a project default; a lost ledger leaves the stale value in place.
- **C-9 Launch record.** Defaults stay raw, in composition order; `SCHEMA_VERSION` stays 1. The launcher seeds each winning default before its package loop, rendered with the owning package, and skips `default` rows inside the loop.
- **C-10 Reporting.** `ocx env` shows the settled result: the winner as `constant`, losers absent. The declared `type: default` stays visible in `ocx package inspect`, `ocx inspect` and `ocx status`.

## User-Experience Scenarios

- **S-1** A package declares `ACME_LICENSE_FILE` as `default`. `ocx package exec` passes the package value when the caller has none and the caller's value when it has one. `--clean` passes the package value.
- **S-2** A project `[env]` default beats a package default; a package `constant` beats both.
- **S-3** In an activated shell, `export K=mine` after activation survives the next prompt and a later lock change.
- **S-4** An ocx older than this change refuses the package (exit 65) or the `ocx.toml` (exit 78) and names the type.

## Contract wave

On `qui`, two serial steps, one frozen base:

1. `ocx_launch`: C-1, C-2, C-3 with their unit tests.
2. `ocx_package` and every exhaustive match in the workspace: C-4, C-5, `EnvRow for Entry`, and the arms. Pre-settle sites get a real arm; post-settle sites take `Constant | Default`. `cargo check --workspace` passes.

## Parallelization

| Pipeline | Scope | Expected Files | Depends on | Status |
|---|---|---|---|---|
| `exec` | C-6 exec row, C-7 | `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/exec_env/**`, `test/tests/test_exec_modes.py` | wave | merged |
| `export` | C-6 fold and exporter rows, C-10; parse surfaces | `crates/ocx_package/src/metadata/env/apply.rs`, `crates/ocx_cli/src/command/{env,toolchain_env,direnv_export}.rs`, `crates/ocx_project/src/env.rs`, `crates/ocx_cli/src/options/env_override.rs`, `crates/ocx_cli/src/conventions.rs` (patch labels follow their rows through the settle), `test/tests/{test_toolchain_env,test_env_list,test_metadata_forward_compat}.py` | wave | merged |
| `hook` | C-6 hook row, C-8 | `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `test/tests/test_shell_hook.py`; `crates/ocx_shell/src/shell/reconcile/plan.rs` only if the retire pin fails | wave | merged |
| `launcher-docs` | C-9; docs and records | `crates/ocx_shim/src/direct.rs`, `crates/ocx_launch/src/launch.rs` (an additive `EnvRow` impl only), `crates/ocx_launch/tests/record.rs` (a record decode test), `crates/ocx_package_manager/src/launcher/**` only if the record writer needs it, `test/tests/test_vendor*.py`, `website/src/content/docs/{reference/metadata/env.md,reference/env-composition.md,reference/project-file.md,publishing/env-surface.mdx}`, `.claude/artifacts/adr_env_modifier_types.md`, `.claude/rules/subsystem-package.md` | wave | merged |
| `fix-launch` | C-3 (a constant is tested before the caller, linear settle), C-9 test gaps | `crates/ocx_launch/src/{lib,launch}.rs`, `crates/ocx_launch/tests/record.rs`, `crates/ocx_shim/src/direct.rs`, `.claude/rules/subsystem-launcher.md`, `.claude/artifacts/adr_env_modifier_types.md` | `launcher-docs` | merged |
| `fix-export` | C-6 exporter row (`ocx direnv export` untested), C-10 and S-4 untested, wording | `crates/ocx_package/src/metadata/env/{apply,entry,default_value}.rs`, `crates/ocx_cli/src/options/env_override.rs`, `crates/ocx_project/src/env.rs`, `test/tests/{test_direnv,test_toolchain_env,test_env_list,test_metadata_forward_compat,test_package_inspect}.py` | `export` | merged |
| `fix-exec` | C-7 (a record's owner follows where the row was declared, not its position after the settle) | `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/exec_env/**`, `test/tests/test_exec_modes.py` | `exec`, `export` | merged |
| `fix-hook` | C-8 call-site pin, fast path | `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `test/tests/test_shell_hook.py` | `hook` | merged |
| `fix-docs` | pages that still name three types | `website/src/content/docs/{guides/project-toolchain.mdx,explanation/environments.mdx,reference/env-composition.md,reference/metadata/env.md}` | `launcher-docs` | merged |

Integration (orchestrator, once): schema and sdkgen goldens, generated command-line reference, then the gate. Launcher blobs follow the refresh flow in `subsystem-ci.md`.

## Pipeline steps

- `exec` — 1. settle at `apply_child_env`; extract the start env from `compose`; omit defaults from replay; unit tests `clean_mode_applies_default`, `layer_mode_outer_value_blocks_default`, `isolate_reverts_then_default_applies`, `default_recorded_as_constant_prior_unset`, `replay_omits_defaults`; acceptance cases `test_default_*` in `test_exec_modes.py`.
- `export` — 1. settle in `apply_entries` and in the three exporter commands; `apply_entries_settles_defaults`; acceptance `test_default_respects_caller` (plain, JSON, `--shell`, `--ci=github`), `test_default_then_list`. 2. parse surfaces: `default` in `ocx.toml` tables and `--env KEY:default=VALUE`, a separator on `default` refused; `default_table_form_parses`, `separator_on_default_refused`, `env_override_default_qualifier`; the forward-compat acceptance cases keep using a type no binary knows.
- `hook` — 1. `Outcome::settle_defaults` per C-8 and its call before `retain_spellable`; unit tests `settle_outcome_rolls_back_own_live_record`, `user_export_blocks_refresh`, `global_blocks_project_default`, `lost_ledger_keeps_stale`; acceptance `test_default_lock_bump_refreshes`, `test_user_export_wins`, `test_leave_unsets`.
- `launcher-docs` — 1. launcher seeding per C-9 with unit tests, plus one vendored-launcher acceptance case. 2. docs pages, ADR D5, rule table.
- `fix-launch` — 1. `settle_defaults`: one pass per key, a `Constant` row decides before the caller does (a default under a constant is not reported as blocked), `#[must_use]`, the doc states where each boundary settles; tests for interleaved keys, constant plus caller value, constant under a case-folded key; launcher tests for a default owned by a second package and for default plus `list`; the launcher rule and D5 name the launch-time decision and the residuals.
- `fix-export` — 1. remove the unused `EnvRow for Entry`; help and schema text say an empty value counts as set; acceptance: `ocx direnv export`, the two separator refusals, a group table default, the declared type in `ocx package inspect`, the previous release refusing a `default` row.
- `fix-exec` — 1. settle through `settle_tagged` with the row's origin as the tag, apply in settled order with the owner taken from the origin; no settle work when no row is a default; unit test with distinct owners; acceptance: `--isolate`, nested `ocx exec`, launcher re-entry, `--env KEY:default=VALUE`.
- `fix-hook` — 1. no settle work when no entry is a default; unit test for a kept pinned layer; acceptance: a value set before the first prompt survives entry and leave.
- `fix-docs` — 1. `default` in the type lists of the project guide and the environments page; group env in the declaration order; the nested-layer note where a guide reader meets it.

## Testing strategy

Every boundary test has a reachable red state: remove that boundary's settle call and the default clobbers the caller's value. Steps run the unit tests they wrote, once, with the narrowest `cargo test -p`. Acceptance cases are written in the pipelines and run at the integration gate.

## Risks

- `reconcile/plan.rs` retire behaviour for an undesired constant whose live value changed is assumed from the S-4 rule of `adr_shell_env_overhaul.md`; the `hook` pipeline pins it.
- The settle pass adds launcher code; the 640 KiB blob budget is measured at the blob refresh.
- This host has no Zig, so the launcher blobs come from the pull request run's `ocx-shim-fresh-<target>` artifacts.

## Deferred

- A structured "default skipped" row in `ocx env --format json`. v1 is the debug log.
- Nested-layer precision (an outer default not blocking an inner one). Ruled out; it would need a state-wire kind.

## Spec Deltas

Target: unresolved (the project documents no spec home). The decision record `adr_env_modifier_types.md` D5 was written in the `launcher-docs` pipeline.

## Schedule log

- 2026-12-06 — execution started; contract wave on `qui`.
- 2026-12-07 — contract wave frozen at `141caccd5`; four pipelines started, 3 build jobs each, debug info off to fit the disk.
- 2026-12-07 — `launcher-docs` merged (`e3fe58a01`). `reference/project-file.md` is generated, so its `default` text comes from the `ocx_project` doc comments at integration.
- 2026-12-07 — `exec` merged (`9db5d4166`) and `hook` merged (`7debcb00d`). `reconcile/plan.rs` needed no change: the planner already keeps a value the user changed. `export` step 2 also fixes patch labels that moved when a default settles.
- 2026-12-07 — `export` merged (`2f8fbf70e`); all four pipelines landed. `ocx env` and `ocx package env` settle inside `emit_env`, each row paired with its patch label first (`settle_tagged`). Integration next: goldens, generated reference, scoped gate, review.
- 2026-12-07 — review pass over `a214fa59f..b18ead706` (six correctness seats, quality, security, docs, Codex): Needs Work. One defect (exec record owner by position, found by three reviewers), test gaps, two pages. Five fix pipelines appended. Not changed: in an activated shell a global-scope row blocks a project default for the same key (ruling 2 applied to scopes, C-8); two reviewers flagged it as surprising.
- 2026-12-07 — fix pass 1: the five fix pipelines merged (`34fa5bd5b` to `2e1d2f42b`), suite floor and Windows skip ceilings raised (`3db1ab1d3`; the ceilings are counted from skip markers, not measured). Second review call over the fix range: Rust clean, one High in tests (the launcher re-entry and older-binary cases ran a host `ocx`, not the binary under test), fixed in `9e75191e6`.
- 2026-12-07 — fix pass 2: the first scoped gate failed six acceptance cases. One was a defect: `--ci` export wrote a path or list row without the constant declared before it (`71039276c`; two unit tests that pinned the old order as an accepted gap were replaced and ADR D5 updated). Four were test setup, one is the launcher case below. Third review call over that fold: no High. Declared limit: a key with constant, path and list rows loses the constant in `--ci` output.
- 2026-12-07 — a third round, lint only, beyond the cap of two fix passes: clippy `double_must_use`, two comment-length findings and one paragraph-shape finding (`2f1857629`, `faeeafc7a`). Not reviewed; `Reviewed:` stays at `71039276c`. `2f1857629` also lowered the comment ratchet baselines for six files this branch did not edit, because the ratchet's `--update` records every drop.
- 2026-12-07 — integration gate at `faeeafc7a`, lanes run one by one because `verify:scoped` stops at its first failing step. Green: format check, structure lint, website tests, reference check, Bazel unit tests, rustdoc ratchet, `cargo check --workspace --all-targets`, clippy on nine crates, smoke. Acceptance over the 116 modules of the scoped set: 2906 passed, 172 skipped, 1 expected failure, 1 failed. The failure is `test_vendor_launcher.py::test_default_env_row_applies_only_when_the_caller_has_no_value`: the committed launcher blobs are older than the `default` row and only CI builds them. Finalize takes the blobs from the pull request run's `ocx-shim-fresh-<target>` artifacts and updates the `RECORDED_SHA256` rows.
