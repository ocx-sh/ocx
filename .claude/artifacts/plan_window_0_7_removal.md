# Plan: close the 0.6→0.7 deprecation window on main

## Status

- **Plan:** plan_window_0_7_removal
- **State:** review
- **Tier:** medium
- **Updated:** 2026-12-02
- **Active phase:** integration gate green (`task verify:scoped --force`, `task satellite:verify`); review approved with deferred findings; the Windows and macOS compile is proven by CI only (`task rust:check:windows` failed twice on the MSVC SDK download)
- **Reviewed:** `3157db6d`
- **Feature branch:** `hex/window-0-7-removal` (pipelines on `hex/window-0-7-removal--<pipeline>`, worktrees under `.agents/worktrees/`)
- **Next:** `/hex-finalize`

## Pipelines

| Pipeline | Scope | Expected files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|
| W | contract wave: lint tolerance, env rows leave `Window`, `OCX_GLOBAL` gone, version 0.7.0 | as § Contract wave W | 0 | — | | merged |
| A | credential-helper marker removal | as § Pipeline A | 1 | W | | merged |
| B | CLI window removal (`deprecated.rs`, hidden commands and flags, announce `--package`) | as § Pipeline B | 1 | W | | merged |
| C | setup and clean local-state cleanups | as § Pipeline C | 1 | W | | merged |
| D | agent rules and release note for the early version | as § Pipeline D | 1 | W | | merged |

Pipeline S (sibling repositories) is not a federated pipeline of this run: no satellite gets a `hex/` branch or a
back-pointer. Each sibling gets one ordinary pull request, prepared by its own worker and pushed by the orchestrator.
Pipelines regenerate and commit the goldens their own change moves (the compat gate must run on them to name the ledger
entries); a merge conflict in a generated file is settled by regenerating, never by hand.

---


## Context

The next release is 0.7.0. Everything deprecated in 0.6 carries a written
"removed in 0.7" promise (two code registries, `// 0.7 removal:` markers, one
ADR). Main should hold the 0.7 state now, so the release itself is only
`release:prepare` + dispatch, and unrelated issue work keeps landing on top.

Decisions taken (owner, this session):

- **Workspace version goes to 0.7.0 now.** The contract gate
  (`crates/ocx_sdkgen/src/compat.rs` `removable()`) lets a hidden entry with
  `deprecated.removal = "0.7"` leave silently only once `CARGO_PKG_VERSION` ≥
  0.7.0. At release, `task release:prepare VERSION=0.7.0` then only renders the
  changelog; the bump hook is a no-op (proved in step W4, recorded in
  `workflow-release.md`).
- **Scope:** the 17 scheduled items plus two local-state cleanups (old
  profile-footprint migration, obsolete `projects.json` cleanup). The
  `ocx.lock` v3 reader stays.
- `command/deprecated.rs` is **deleted whole** (as `AGENTS.md` says); it has no
  test seam once its tables are empty. `ocx_schema` keeps its own `Deprecation`
  type and `deprecated` fields, so `cli-schema.json` does not change.
- `OCX_GLOBAL`: row **and** declaration deleted (ADR R6: "then inert").
- `test/lint/test_deprecated_spellings.py` is **kept**, made tolerant of zero
  rows; it re-arms itself when the next window opens.

Outcome: one merge-ready PR against `main` with a linear conventional-commit
series, green CI and a green `verify-deep.yml` run on the pushed head; plus
small PRs in sibling repos that still invoke old spellings.

## Removal set

| # | Item | Primary site |
|---|---|---|
| 1-3 | `ocx run`, `package describe`, `package info` (hidden commands) | `crates/ocx_cli/src/command/deprecated.rs`, `command.rs:405`, `command/package.rs:138` |
| 4-11 | `-c` (config push, package copy, package push), `package create -l`, `index catalog --tags`, `package copy --description`, `--out` (announce, claim) | `// 0.7 removal:` markers in `command/*.rs`, `options/forge_write.rs:71` |
| 12 | `package announce --package` → positional only | `command/package_announce.rs:80-100,166-186` |
| 13-14 | `OCX_NO_COMPLETIONS`, `OCX_LOG` → `Status::Removed` (exit 78, row stays) | `crates/ocx_env/src/retired.rs:99-114` |
| 15 | `OCX_GLOBAL` row + declaration | `retired.rs:115-122`, `vars.rs:112-117` |
| 16 | `__OCX_CREDENTIAL_HELPER` marker | `vars.rs:537`, `app/context.rs:1456`, `app/context_options.rs:194`, `command/toolchain_exec.rs:178`, `ocx_config/src/exec_state/policy.rs:100` |
| 17 | `retired_session_path_directories` + `deregister_session_path` chain | `crates/ocx_setup/src/lib.rs:368-375,493-501`, `session_path*.rs` |
| 18 | Profile-footprint migration (`# BEGIN ocx`, `.ocx/init.*`, `.ocx/env` lines) and the `migrated` JSON status | `ocx_setup/src/rc_block.rs:277-403`, `lib.rs:853-869`, `ocx_cli/src/api/data/self_setup.rs` |
| 19 | `ocx clean` removing `projects.json` / `.projects.lock` | `ocx_package_manager/src/tasks/clean.rs:72-85` |

## Execution shape

Runner: `/hex-execute` on this plan saved as
`.claude/artifacts/plan_window_0_7_removal.md`, then `/hex-finalize`.
Main session orchestrates only; every spawn sets `model` explicitly and carries
a `Model rationale:` line (project model policy).

- **Feature branch** `hex/window-0-7-removal` from `origin/main`, in
  `/home/mherwig/dev/ocx-sh/ocx/.agents/worktrees/window-0-7-removal`. Not the
  `tri` worktree: it carries the unrelated export-archive series. Sweep
  `.agents/worktrees/` for landed leftovers first (worktree hygiene rule).
- **Contract wave W** (serial, one Sonnet worker, on the feature branch), then
  **pipelines A ∥ B ∥ C ∥ D** (one Sonnet worker each, own worktree
  `…/window-0-7-removal--<letter>`, branch `hex/window-0-7-removal--<letter>`),
  in parallel with **satellite pipeline S** (one Sonnet worker per sibling
  repo). Escalate a worker to Opus only after it failed twice on Sonnet.
- **Merge order** onto the feature branch: A, B, C, D (rebase, no merge
  commits). Hub files, resolved by the orchestrator, never hand-merged:
  - generated files (`crates/ocx_schema/tests/golden/*.json`,
    `crates/ocx_sdkgen/tests/golden/**`, `website/…/reference/**`,
    `website/src/public/schemas/**`): on conflict take either side, then
    regenerate (`task schema:generate`, `task website:reference:generate`, the
    golden-update path the `ocx_schema`/`ocx_sdkgen` tests name) and require a
    clean `git diff` after a second regeneration;
  - `crates/ocx_schema/contract/ledger.toml`: keep both appended `[[break]]`
    tables.
- Never edit `CHANGELOG.md` or `crates/ocx_schema/contract/baseline/**`.

### Worker brief contract (every pipeline)

Goal, owned file set (below), the removal rows, the per-step commit subject,
and these rules: read before edit; grep every caller before deleting a symbol;
`cargo fmt`; run the narrowest tests touched (`cargo test -p <crate>`, single
pytest modules via `cd test && uv run pytest tests/<module>.py`); commit with
`--no-verify` on the pipeline branch; no `task verify`; `warnings = "deny"` is
workspace-wide, so no unused item may remain. Floors: lower
`test/SUITE_FLOOR` and every non-smoke `test/limits/*/SUITE_FLOOR` by exactly
the net number of collected acceptance cases removed (`pytest --collect-only
-q` before/after on the touched modules); lower a `crates/TEST_TARGET_MAP.toml`
row or `crates/NEXTEST_FLOOR` only by the unit tests deleted, and say so in the
commit body. Report back: commits, tests run with results, floors changed,
anything outside the owned set that still needs an edit.

### Contract wave W — prerequisites (Sonnet, serial, 4 commits)

- **W1** `test/lint/test_deprecated_spellings.py`: drop the "at least one
  row" floors at ~155 and ~168 (keep the command-list floor at ~125; add
  `"retired" in document`), make the positive controls conditional on the row
  existing, rewrite the two `[0]`-indexing tests with invented rows the way
  `test_the_flag_renderings_separate…` (~727) already does. Prove both
  outcomes: green on today's `cli.json`, green on a copy with rows removed,
  red when a stale spelling is planted.
- **W2** Flip `OCX_NO_COMPLETIONS` and `OCX_LOG` to `Status::Removed`.
  `test/tests/test_env_contract.py:68-108`: the old names now exit 78 naming
  the replacement (`RetiredEnvError`, `crates/ocx_cli/src/error.rs:108-143`),
  value never echoed. Regenerate goldens.
- **W3** Delete the `OCX_GLOBAL` row and declaration; delete
  `a_set_ocx_global_is_one_withdrawn_hit…` (`retired.rs:207-228`); switch
  `context_options.rs:297-312` to `set_raw("OCX_GLOBAL", …)`; fix the comment
  at `vars/tests.rs:50-55`. Acceptance: `test_global_toolchain.py:394-430,
  1013-1042` and `test_hardening_input.py:1133-1150` assert a silent ignore
  (exit 0, no notice). Ledger: `[[break]] document="cli" subjects=["*"]
  rule="G13" pointer="/env/11"`. `Change::Withdrawn`, frozen trampoline bodies
  and the Windows shim strip stay untouched. Regenerate goldens and
  `reference/environment.md`.
- **W4** Version 0.7.0: `cargo set-version 0.7.0`,
  `python3 scripts/bazel_pin_check.py --set-module-version 0.7.0`, refresh
  `Cargo.lock` and (if `task bazel:mod:check` asks) `MODULE.bazel.lock`.
  Proof for the release: run both bump commands a second time → empty
  `git diff`; `ocx exec -g release -- git-cliff --bumped-version` prints
  `v0.7.0`. Record both results in the commit body.

Gate before fork: `cargo test -p ocx_env -p ocx -p ocx_schema -p ocx_sdkgen`
(includes `compat_gate`), `task test:lint:structure`, `task bazel:pin:check`.

### Pipeline A — credential-helper marker (Sonnet)

Owns: `crates/ocx_env/src/vars.rs` + `vars/tests.rs:293`,
`crates/ocx_cli/src/app/context.rs`, `app/context_options.rs`,
`command/toolchain_exec.rs`, `crates/ocx_config/src/exec_state/**`,
`crates/ocx_package_manager/src/exec_env/compose_tests.rs`,
`.claude/artifacts/adr_exec_env_model.md`,
`system_design_exec_env_model.md`.

1. First move the last real reader: `toolchain_exec.rs:176-181` picks
   `Materialization::LocalOnly` from
   `Inherited::from_process_env().narrowing().credential_helper` (pattern:
   `project_context.rs:282`). `test_credential_helper_reentry.py:278` must stay
   green unchanged.
2. Then delete the write (`context.rs:1456`), the reads
   (`context_options.rs:194-197`, `policy.rs:100`), the declaration, and the
   marker-only tests (`context_options.rs:282-293`; edit `context.rs:1811`,
   `policy/tests.rs:347`, `compose_tests.rs:238`).
3. Correct the ADR and design text (the ADR claims "read by no new ocx").
   No ledger entry: the variable is `plumbing`. `conformance/spawn/cases.json`
   stays (opaque sample name).

Known, accepted: a 0.7 outer ocx running a 0.6.6–0.6.8 ocx as helper still
goes offline through the header, but loses the "not installed" wording.

### Pipeline B — CLI window (Sonnet, high effort)

Owns: `crates/ocx_cli/src/command/**` (except `toolchain_exec.rs`, and
`self_group*` which is C's), `crates/ocx_cli/src/app.rs`, `app/telemetry.rs`,
`options/**`, `api/data/package_cascade_check.rs` (comment),
`crates/ocx_schema/src/cli.rs`, `crates/ocx_env/src/retired.rs` + `tests.rs`,
`test/tests/test_announce.py`, `test_package_claim.py` (comment),
`test/scoped_rows.toml`, `.code-docs-length-test.json`.

- Delete `deprecated.rs`, `pub mod deprecated`, the three hidden variants and
  arms, `Leaf::{Run,PackageDescribe,PackageInfo}` with every match arm
  (`leaf.rs`, `app/telemetry.rs`, `app.rs:372,393`), `app.rs:172`, every hidden
  `deprecated_*` argument and its merge expression, and on announce the
  `package_selector` group, `package_flag`, `selected_package()`,
  `override_usage` — `package` becomes a plain required positional.
- `ocx_schema/src/cli.rs`: drop the `ocx::command::deprecated` import and
  `Sources.{renamed_commands,renamed_flags,removal}`; generation yields
  `deprecated: None`; delete `flag_rows`, `every_renamed_flag_exports_its_window`,
  `a_freed_short_letter_is_not_rebound` and the `package_flag` waiver assert.
- `ocx_env`: delete `REMOVAL_RELEASE` (no reader left); tests use a literal
  `Release`.
- Unit tests: per the inventory (`package_announce.rs:348-527`,
  `forge_write.rs:256-305`, `leaf.rs:630-646` array `6→4`, `app.rs:908-936,1178`,
  `telemetry.rs:361`, `lazy_report.rs:241-250`).
- Acceptance: delete `test_announce.py:1943-2006` (two window tests), empty
  `SOLE_ALLOWED_HIT` in the lint; add **one** parametrized test that each of
  the 12 old spellings now exits 64 (usage error) — red on the pre-change
  binary, green after.
- Contract: regenerate `golden/cli.json`; run `compat_gate`; add exactly the
  ledger entries it names — expected `G02` for `--package`
  (`subjects=["package announce"]`, `pointer="/root/commands/14/commands/0/args/1"`),
  possibly `G04` for the positional (`…/args/0`) — and bump the
  `PackageAnnounce` contract version `1→2` in `leaf.rs`. The 11 registry rows
  need none.
- Regenerate `website/src/public/schemas/execution-record/v1.json` after
  fixing the Rust doc comment that still names "the hidden deprecated
  `ocx run`"; delete `scoped_rows.toml:183` and the `deprecated.rs` row in
  `.code-docs-length-test.json`.

### Pipeline C — setup and clean local-state cleanups (Sonnet)

Owns: `crates/ocx_setup/**`, `crates/ocx_cli/src/api/data/self_setup.rs`,
`crates/ocx_cli/src/command/self_group.rs`, `self_group/setup.rs`,
`crates/ocx_package_manager/src/tasks/clean.rs`,
`test/tests/test_self_setup.py`, `test_session_path.py`,
`test_clean_project_backlinks.py`. May touch one row in `leaf.rs`
(`SelfSetup` contract version) — nothing else in B's set.

- **C1** Delete `retired_session_path_directories`, `deregister_session_path`,
  `deregister_in` and the per-OS `deregister`/`subtract`/`carries_any` chains
  with their tests (`lib.rs:368-375,493-501,1155-1183`, `session_path.rs`,
  `session_path/{linux,macos,windows}.rs`). `SessionPathOutcome::Removed` stays.
- **C2** Delete the legacy profile path: `has_legacy_artifacts`,
  `strip_block`, `is_legacy_{init,env}_line` and their tests
  (`rc_block.rs`), the `has_legacy` branch in `apply_fence`,
  `ProfileOutcome::Migrated`, `StatusKind::Migrated`,
  `ProfileOutcomeKind::Migrated`, help text (`self_group.rs:88,113,119`,
  `setup.rs:36`). `remove_block` (managed label) stays. Regenerate
  `golden/reports.json`, sdkgen `types.rs`, reference pages; run
  `compat_gate`; if it flags the removed `migrated` enum values
  (`baseline/reports.json:4839,4914`), add the ledger entries it names and bump
  the `self setup` report version.
- **C3** Delete the `projects.json` / `.projects.lock` block in `clean.rs`
  and any test asserting it.
- Platform proof: `task cross:build TARGET=<windows triple>` and
  `TARGET=<macOS triple>` (from `task cross:targets`) must build clean — the
  deleted helpers are `cfg(windows)` / `cfg(target_os = "macos")` and an
  orphan reds only there.

### Pipeline D — rules and release notes for agents (Sonnet)

Owns: `AGENTS.md`, `.claude/rules/**`, `.claude/tests/test_ai_config.py`.

- `AGENTS.md:25`: delete only the "In flight, all deprecated in 0.6 and
  removed in 0.7: …" sentence; say `deprecated.rs` exists only while a window
  is open.
- `.claude/rules/subsystem-cli.md:18`, `subsystem-cli-commands.md:28,129,
  236-245` (drop the three-row table, keep the mechanism paragraph),
  `subsystem-interface-contract.md:71`.
- `.claude/rules/workflow-release.md` § "Version Between Releases": main may
  carry the next version ahead of its tag; at release run
  `task release:prepare VERSION=<that version>` (changelog only, bump hook is
  a no-op); `task contract:rotate TAG=v0.7.0` after the tag clears the ledger.
- `.claude/tests/test_ai_config.py:2208`: drop the `"deprecated"` exemption.
- Check: `task claude:tests`, `task claude:lint:links`.

### Pipeline S — sibling repos (Sonnet, one worker per repo, parallel)

Old spellings found in executable files (`/home/mherwig/dev/ocx-sh/<repo>`):
`www-setup` 49 (workflows and taskfiles call `ocx run`), `ocx-mirror` 16,
`rules_ocx` 12, `ocx-mirror-sdk` 5, `catalog` 4, `conventions` 2, `website` 1.
Per repo: triage each hit (real invocation / fixture of old output / the
repo's own variable), replace real invocations with the 0.6-compatible new
spelling (`ocx exec`, `--cascade`, …; all already work on 0.6.8), run that
repo's own check, open a PR from a branch. No hit left that breaks on 0.7.
`ocx-mirror` additionally: `task satellite:verify` from the ocx feature branch
(it links `ocx_env`, which loses `OCX_GLOBAL`, `__OCX_CREDENTIAL_HELPER`,
`REMOVAL_RELEASE`).

## Integration, review, landing

1. Merge A→D, regenerate hub files, then on the feature branch:
   `cargo test` for the touched crates, `task test:lint:structure`,
   `task test:rows:check`, `task scripts:suite-census`, `task claude:tests`,
   the touched acceptance modules, `task verify:scoped --force`, then
   `task verify:mark`. No local full `task verify`.
2. `/hex-review` on the branch diff concurrent with the gate (Sonnet panel +
   one Codex `terra` pass); fixes go back through the owning pipeline.
3. `/hex-finalize`: conventional commits in this order, each subject written
   as the changelog line (`!` on interface breaks), no `CHANGELOG.md` edit:
   1. `chore: plan for closing the 0.6 deprecation window`
   2. `test(lint): the deprecated-spelling sweep passes with no spelling in flight`
   3. `feat(env)!: OCX_NO_COMPLETIONS and OCX_LOG are refused; set OCX_NO_COMPLETION and OCX_LOG_LEVEL`
   4. `feat(env)!: OCX_GLOBAL is no longer a declared variable and prints no notice`
   5. `chore: set the workspace version to 0.7.0`
   6. `refactor(exec)!: credential helpers are marked by the exec-state header alone`
   7. `feat(cli)!: the command and flag spellings deprecated in 0.6 are removed`
   8. `refactor(setup): setup no longer subtracts the unreleased root-level session PATH entry`
   9. `feat(setup)!: ocx self setup no longer migrates pre-0.6 profile blocks`
   10. `refactor(clean): ocx clean no longer removes the obsolete project ledger`
   11. `chore: retire the 0.6 deprecation window from the agent rules`
   Push `hex/window-0-7-removal`, open the PR against `main`, dispatch
   `verify-deep.yml` on the pushed head, watch both to green (rerun
   infrastructure flakes once per job per SHA; investigate a second red).
   The merge stays the owner's.
4. After the merge: remove every worktree and branch this run created.

## Verification (end to end)

- `ocx run -- true`, `ocx package describe`, `ocx package announce --package x`
  exit 64; `OCX_LOG=debug ocx about` exits 78 naming `OCX_LOG_LEVEL`;
  `OCX_GLOBAL=1 ocx about` exits 0 silently (built binary from the branch).
- `git grep -n -E '0\.7 removal|removed in 0\.7|until 0\.7|REMOVAL_RELEASE|command::deprecated' -- crates test AGENTS.md .claude/rules`
  returns nothing.
- `compat_gate` green with only the ledger entries the gate itself named; no
  stale entry.
- Second regeneration of goldens and reference pages leaves `git diff` empty.
- CI green and `verify-deep.yml` green on the PR head (Windows and macOS legs
  are the only proof for `ocx_setup` unit tests on those hosts).

## Not in this plan

- `ocx.lock` v3 reader (`crates/ocx_project/src/lock.rs:32-71`) — kept by
  decision.
- Cosmetic test docstrings still saying `ocx run` / `package describe`
  (`test_run_global_isolation.py`, `test_package_info.py`, `test_describe.py`):
  bodies already use the new commands.
- Cutting the release itself (`release:prepare`, readiness, dispatch, rotate).
