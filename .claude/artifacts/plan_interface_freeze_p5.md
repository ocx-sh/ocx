# Plan: interface freeze, phase 5 (sweep, the managed path rules, carry-overs, the persisted-document record, the satellite gate, consumers)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-14
- Next:     none
- Reviewed: c0a3204fde23b2082fc8d8fadf726a34a7bf0018
- **Plan:** plan_interface_freeze_p5
- **Parent plan:** plan_interface_freeze (resume after Step: finalized)
- **Active phase:** 5 - Sweep, the managed path rules, carry-overs, persisted-document record, satellite gate, consumers
- **Step:** /hex-execute → executed, reviewed in one call over three rounds and approved; all five pipelines merged and regenerated; four consumer work orders committed on local branches; the integration gate is green (18 lanes on the head of the first fix round, the scoped lane on the last commit, which changes three reason strings of one lint); a convergence check found the eleven ids that round 1 judged unmet delivered; pushed to the draft pull request; MIR.5, the mirror pin, is committed on the local mirror branch and the satellite build check passes against it; after the review one test fixture fix for Windows followed (two managed config tests wrote a POSIX path that Windows reads as relative), and the pull request checks are green on it
- **Last update:** 2026-12-14 (five pipelines with 14 steps and four consumer work orders with 13 steps ran; the integration step and one fix round are committed)

---

## Overview

**Status:** Draft
**Date:** 2026-12-14
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P5", sections 8 and 9
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md), [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md)
**Step briefs:** [`research_interface_freeze_p5_steps.md`](./research_interface_freeze_p5_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Finish the 0.7.0 interface freeze on the repository side and prepare every consumer that must move
with it. After this phase no removed command spelling, no removed environment name and no removed
report word survives outside the sites that declare it, and two lints with reader floors hold that
state; a managed config refuses a relative path in every path key and names the key (R38); a trust
key reference in a project `ocx.toml` expands a leading `~` like one in a `config.toml` (R39); the
carried items of phase 4 that can be done now are done; the differences of the six persisted
documents against the tag `v0.6.8` are recorded and held by a lint until the tag; the satellite
contract check floors on 10 distinct sites and the `satellite-verify` job blocks the deep tier. In the
consumer repositories ocx-mirror, ocx-sdk-python, rules_ocx, setup-ocx and www-setup, local branches
hold the changes their briefs name, each proven by that repository's own tests, with nothing pushed.

After this phase a contributor who writes `ocx run` in a test docstring sees the sweep lint name the
line, an operator whose managed config carries `[records] dir = "rel/records"` sees exit 78 and the
key `records.dir`, a project that writes `key = "~/keys/acme.pub"` in its `ocx.toml` verifies against
the key in the home directory, and a lockstep change that leaves the mirror with fewer than 10
contract sites turns the deep tier red. No CLI grammar changes (R33). The commit subjects carry the
changelog lines; the two breaking changes against 0.6.8 (R38, R39) say so with `!`. Generated files,
floors and counts are regenerated once, by the integration step INT-5, because no pipeline owns them.

## Scope

### In Scope

Five pipelines of this repository in one wave, four consumer work orders beside them, and the
integration step INT-5:

- SW: SWEEP (the two lints under `test/lint` and the stale prose of 28 files, five doc comment lines, one
  rule line). Covers C-001 to C-004; S-001 to S-003.
- PX: PAYLOAD-REL, then PROJ-TILDE (the managed path rule in `crates/ocx_config`, the project trust key
  in `crates/ocx_trust` and its caller, their pages). Covers C-005 to C-009; S-004 to S-010. Marked
  `hard`.
- CY: CARRY, the items its brief marks "do now": the relative `--bin` of the case lane, two success
  cases, the end-to-end proof of `OCX_BLOB_CACHE_DIR`. Covers C-010 to C-012; S-011 to S-013.
- PD: PERSIST (the record in the decision record, and the lint against the tag). Covers C-013, C-014;
  S-014 to S-016.
- SG: WS7 (the floor of 10, then the flip of `satellite-verify` as its last step). Starts only after
  the consumer order MIR reports ready (the plan's order of events, Execution limits). Covers C-015,
  C-016; S-017, S-018.
- INT-5: the regeneration, the floors of O84, the lane inputs, the re-measure of the sweep, the
  decision-record rows for R38, R39, O89 and O90, the Federation line of ocx-sdk-python, the
  integration gate, the review and the push. Covers C-017.
- Consumer work orders, in other repositories, each on a local branch and run by the orchestrator
  beside the pipelines (section "Consumer work orders"): MIR (WC-MIR, C-018; S-019 to S-021), SDK
  (WC-SDK, C-019; S-022, S-023), BZL (WC-RULES, C-020; S-024) and SML (WC-SMALL, C-021; S-025,
  S-026).

Already done in earlier phases or established by reading, so no step here:

- Every ocx-side wire change the consumer orders follow (reports, `--output`, `--expires-in`,
  `expires_at`, exit 88, the retirement of `OCX_LOG`, `InvalidEnv`, the `--probe` spelling) landed in
  phases 0 to 4; the goldens in `crates/ocx_schema/tests/golden/` are the record.
- SWEEP: website pages hold no old report key and no old slug; the invocation sweeps
  (`test/lint/test_deprecated_spellings.py`, `test/lint/test_stale_report_spellings.py`) are green; the
  slug tombstones and the retired-word help test exist; the exit-code prose of the three moved
  conditions is current.
- PAYLOAD-REL: phase 4 made `~` expand and refused a relative `[blobs]` path and `toolchain_dir` in a
  payload; `ocx config push` already ignores blob paths and gets no new check (O89).
- CARRY: item 8 (`ocx help` env tags, pinned in phase 4); the post-passes the persisted-document record
  names are in the goldens; `contract.toml` already classes the six kinds.
- PROJ-TILDE: the config tier already expands `~` for this key; only the project tier is new.
- SML: the `OCX_LOG_LEVEL` change in setup-ocx and the `ocx exec` change in www-setup and
  ocx-mirror-sdk are done on their branches of phase 0.

### Out of Scope

- Any change to the CLI grammar (R33), any runtime opt-in for experimental commands.
- The repositories that stay with the owner: e2e-index, find_ocx, e2e-mirror, conventions,
  devcontainer-features. What each needs is listed under "Owner actions" in Notes; nothing there changes.
- The platform limit files under `test/limits/` (O84): corrected from the deep run at finalize.
- The direct-subprocess call sites of the acceptance suite (O85): they stay unobserved in 0.7.0.
- ocx-mirror-sdk: no step (its two branches carry the whole change; the wrong line in its
  documentation is reported, O87).
- The pinning step of rules_ocx (pin 0.7.0, raise the floor, refresh the snapshot): an owner action
  after the tag (O82).
- The mirror's `skipped_existing` status branch (O80) and any closed list of error slugs in the SDK
  (O81).
- Any edit under `crates/ocx_shim/` or `crates/ocx_launch/` (a change there obliges a launcher
  re-cut), `CHANGELOG.md`, and the template-owned `taskfiles/baseline.taskfile.yml`.
- `/hex-finalize` and the release steps of parent plan section 9: Notes lists them as what follows.

## Research

**Research artifacts:**
[`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md) (the rename table the
sweep follows),
[`research_interface_freeze_p4_steps.md`](./research_interface_freeze_p4_steps.md) (the path rule and
the cases table this phase extends),
[`research_interface_freeze_p5_steps.md`](./research_interface_freeze_p5_steps.md) (step briefs of the
ten packages and the orchestrator corrections).

Read-only explorers checked every package against the tree at the anchor commit `e9df72eb3`, the
consumer packages against each repository's `origin/main` and local branches. No explorer ran a build
or a test, so every "red today" statement and every line anchor comes from reading or from a script
over the committed files. The step-brief file opens with the corrections this plan applies: the step
id map, one owner per shared file, the list of the 28 files SW.1 edits, the order inside PX and SW, the
cut of WC-MIR and the owner-ruled changes to WC-RULES and WC-SMALL.

## Technical Approach

### Architecture Changes

No new crate. New files:

```tree
test/
  lint/test_removed_report_words.py             # the removed report word lint (SW.3)
  lint/test_persisted_vs_tag.py                 # the persisted-document lint, deleted at the rotation (PD.2)
  tests/test_config_managed_paths.py            # a managed config refuses a relative path, through the binary (PX.1)
crates/
  ocx_schema/contract/lane/cases/receipt/hello-1.0.0-receipt.json  # fixture of the package receipt case (CY.2)
```

Every other change edits an existing file. Consumer work happens in other repositories, on new local
branches in new worktrees under each repository's `.agents/worktrees/` (setup-ocx excepted, O88).

**Bazel targets.** The new acceptance module needs no target of its own: the glob of `test/BUILD.bazel`
makes one `sh_test` per module, and the name `test_config_managed_paths.py` matches the glob
`tests/test_config*.py` of the `ocx_config` row of `test/scoped_rows.toml`. INT-5 adds the module to
`ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py`. No new Rust test file is added, so no
`rust_test` target or `TEST_TARGET_MAP` row is added; INT-5 only corrects the stale rows.

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Five pipelines in one wave, plus four consumer orders outside the table. | A plan with a `Repo` column needs the federation path; the orchestrator runs the orders with its own agents. The five pipelines own disjoint file sets. |
| PX is one chain: PAYLOAD-REL, then PROJ-TILDE. | Both change how a path in a config or project file is read and both edit the documentation of that rule, so one chain keeps the pages in one hand. Their code files do not overlap. |
| SW runs the Rust comment step before its last lint. | The removed-report-word lint measures an exemption table at the head and must be the last test edit of its chain; INT-5 re-measures it after the merge. |
| SG starts after the order MIR reports ready. | The floor of 10 counts sites that the mirror order adds (four new ones on top of seven). Inside the table SG is wave 1 with no pipeline dependency, because the dependency is on work in another repository. |
| One variant `ManagedPathRelative` with the slug `managed_path_relative` replaces the blob-only one (O89). | The old slug is new in 0.7.0 and absent from the baseline, so the replacement is not a break of a released slug. One rule gets one slug. |
| The project trust key is resolved by the command-line caller through `ocx_config::loader::resolve_declared_path` (O90). | `ocx_trust` may not depend on `ocx_config`; the CLI already depends on both, so no new edge and no new tilde code. |
| `satellite-verify` blocks (O83). | The approved parent plan says so. The deep run that proves it needs the mirror branch on its remote, which is an owner action. |
| Floors follow measurements (O84, amended by O102): `test/CONFORMANCE_FLOOR` stays 32, `test/SKIP_CEILING` unchanged. | The Linux job of this branch measured 57 distinct roots and 248 skips against a ceiling of 248; the macOS and Windows jobs of the deep run read the same floor file and measured 46 on main. |
| No pipeline owns a hub or generated file. | The goldens, the SDK golden, `ledger.toml`, `detail_rows.txt`, generated pages, `Cargo.lock`, the floors, the target map, the module list of the gate proofs, the lane ratchet files, the launcher blobs and `.agents/memory/hex.md` would conflict in every merge. A step regenerates what its test reads, runs it, then restores the file with `git checkout -- <path>` before it commits. INT-5 regenerates once. |
| The consumer orders prove each step with the repository's own test command and never push. | The owner pushes and merges; CI of each repository is the final gate. |

### Execution limits

- At most 3 chains run at once, consumer orders included (disk space). Start order: MIR first (SG waits
  for it), then PX (the longest chain) and SW; as slots free, CY, PD, SDK, BZL and SML; SG when MIR has
  reported ready and a slot is free. INT-5 runs alone after every chain has merged.
- Each worktree has its own cargo target directory. Never share one `CARGO_TARGET_DIR` between
  worktrees: a shared directory links the wrong crate. The one `__testing` build of ocx that MIR, SDK
  and BZL read is built once by the orchestrator at the head the worktrees are cut from, and a copy of
  the binary is handed over by path.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off (`CARGO_PROFILE_DEV_DEBUG=0`).
- No step runs `task verify`, `task verify:scoped` or a workspace-wide `cargo test`.
- A step that needs a file outside its pipeline's file set returns `infeasible`. No step edits a file
  under `crates/ocx_shim/` or `crates/ocx_launch/`; a step that would need to returns `infeasible`.
- Every step commit has a Conventional Commit subject; the step gives it. Add no `Co-Authored-By`
  trailer. A commit written by the plan tool as `docs(plan):` is recomposed as `chore:` at finalize.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on the files it edits
  before it commits.
- A cargo test command has one filter before `--`; several filters go after it.
- A pytest run under `test/` passes its own `--basetemp` below its worktree.
- A new test shares no process-wide state with another test: no shared temporary directory, no static,
  no environment variable it sets. A test that needs a home reads `ocx_env::home_dir()` and never
  changes it; an acceptance case gives its child process a `HOME` of its own.
- Nothing is pushed in any repository. No worker edits a consumer checkout that holds other work
  (ocx-mirror, rules_ocx): it runs `git fetch origin` there and works in a new worktree.
- Order MIR before SG: SG.1 and SG.2 start only after MIR.4 is committed and its test command passes. MIR.5, the pin,
  runs after the phase push (see the order).
- Register the plan before execution: `ln -s ../../artifacts/plan_interface_freeze_p5.md
  .claude/state/plans/plan_interface_freeze_p5.md`. The step commit command looks there.

### Effects on versions and generated documents

INT-5 works from this table. Phase 5 changes no report key, so no report root moves.

| Package | Effect | What INT-5 checks |
|---------|--------|-------------------|
| SW | Tests, comments and one rule line. The doc comments of SW.2 may sit on report types; then `reports.json` and the SDK golden move by description text only. | The diff of every golden holds only a claimed change. |
| PX | `config.json` and `config-v2.json` change in description text (three field comments gain one sentence). The slug `blob_path_relative` is replaced by `managed_path_relative`: `detail_rows.txt`, the errors golden, the SDK golden and `reference/exit-codes.md` move together. `reference/configuration.md` moves with the descriptions. | The errors document is still at version 2; the compat gate asks for no row and no version move. |
| CY | `cases.toml`, one fixture file; INT-5 writes `known-case-findings.json` (63 keys down to 61) and `test/CASE_FLOOR` (85 up to 87). | `samples` exits 0. |
| PD | The decision record and one lint. | `task claude:tests` green. |
| SG | A taskfile variable, a workflow, two rule files, two tests. | `task workflows:lint` and `task claude:tests` green. |
| Every root | None moves. | The errors document is still at version 2 and no report root is past baseline + 1. |

### Orchestrator rulings

Rulings win over a brief that says otherwise. The step-brief file records each correction. The
rulings and decisions of the phase 1 to 4 plans stay in force: R18 to R37 and O1 to O78
([`plan_interface_freeze_p1.md`](./plan_interface_freeze_p1.md),
[`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md),
[`plan_interface_freeze_p3.md`](./plan_interface_freeze_p3.md),
[`plan_interface_freeze_p4.md`](./plan_interface_freeze_p4.md)), and correction 15 of the parent plan
still binds the lint lane. R38 and R39 are owner rulings of 2026-12-14; O79 to O90 are orchestrator
decisions open to the owner's overruling; O91 to O98 are this plan's own and open as well.

**Owner rulings of 2026-12-14**

- **R38 (a managed config refuses a relative path in every path key).** A relative `[records] dir` or
  `[shell] profiles` entry in a managed config payload, and in a chain layer, exits 78 and the error
  names the key. One rule for a managed config: a path is absolute or starts with `~`. It breaks
  against 0.6.8, where such a value stayed as written.
- **R39 (a project trust key expands `~`).** A trust key reference in a project `ocx.toml` expands a
  leading `~` to the home directory, as in a `config.toml`. `~user`, or a host with no absolute home
  directory, fails with an error that names the key. A relative reference keeps resolving beside the
  `ocx.toml`. It breaks against 0.6.8, where `~/k.pub` resolved to `<dir>/~/k.pub`.

**Orchestrator decisions given with the rulings**

- O79: the two removed environment rows (`OCX_LOG`, `OCX_NO_COMPLETIONS`) are swept like a removed
  command spelling. The project rule says a removed spelling gets a repository sweep.
- O80: ocx-mirror keeps its own `skipped_existing` status branch. Removing it is not part of this series.
- O81: the Python SDK ships no closed list of error slugs. `error.detail` stays a string, because the
  errors schema marks the slug set as extensible.
- O82: rules_ocx: the reader step and the exit 88 step are prepared now on a local branch and proven by
  its unit suites. The step that pins ocx 0.7.0 and raises the floor needs the released tag: it is an
  owner action after the tag, not a step.
- O83: `satellite-verify` becomes blocking, as the approved parent plan says. The flip is the last
  commit of its pipeline. The deep run that proves it needs the ocx-mirror branch on its remote, which is
  an owner action.
- O84: floors and ceilings follow measurements. The merged Linux acceptance job of the last green run on
  this branch reported 5632 cases (floor 5632), 248 skipped (ceiling 248), 3 expected failures (ceiling
  5), 57 distinct roots validated (floor 32), 63 report leaves each observed at exit 0. So
  `test/CONFORMANCE_FLOOR` stays 32 (O102) and `test/SKIP_CEILING` stays. The platform
  files under `test/limits/` are corrected from the deep run at finalize, not in this phase.
  `crates/NEXTEST_FLOOR` and the stale rows of `crates/TEST_TARGET_MAP.toml` are corrected by the
  integration step from the Bazel unit lane of the gate.
- O85: acceptance tests that start the binary with `subprocess` and so bypass the schema check stay as
  they are in 0.7.0. A follow-up issue is proposed to the owner when the pull request leaves draft.
- O86: a `config.toml` with a `[trust.sigstore]` table is refused since a breaking commit that is on the
  main branch already. The persisted-document record lists it as a known difference; nothing changes.
- O87: the line `ocx install ocx-mirror` in the ocx-mirror-sdk documentation was wrong before this
  series. It is reported to the owner and not changed.
- O88: in www-setup and ocx-mirror-sdk a pushed branch `chore/ocx-0-7-spellings` with an open pull
  request holds the phase 0 change and more. The local `fix/ocx-exec` branches of phase 0 are superseded;
  no worker touches either. A further change in one of these repositories goes on a NEW local branch cut
  from `origin/chore/ocx-0-7-spellings`. setup-ocx: its checkout is clean and on the phase 0 branch
  `fix/ocx-log-level`; a worker may commit there. Its built `dist/` file is rebuilt with the repository's
  own build command, never edited by hand.
- O89 (PAYLOAD-REL): one error variant that names the key replaces the blob-only one. Its slug may be
  renamed because `blob_path_relative` is new in 0.7.0. A relative `toolchain_dir` in a payload keeps its
  own later refusal and its own slug. `ocx config push` gets no new check. The commit that makes a
  relative `[records] dir` or `[shell] profiles` entry fail carries `!`.
- O90 (PROJ-TILDE): the project trust key is resolved by the command-line caller through the public
  config path rule, because the trust crate may not depend on the config crate. The failure for `~user`
  and for a missing home uses exit 78 and the slug `config_path_unexpandable`, and its message names the
  `ocx.toml` and the key. The commit carries `!`. The `[env]` `path` values of `ocx.toml` are not changed.

**This plan's own decisions**

- O91: the pipeline cut and the step id map of the research file, correction 1. SW runs its doc-comment
  step before its last lint; PX is one chain and carries the mark `hard`.
- O92: PX.1 adds one acceptance module, `test/tests/test_config_managed_paths.py`, beside the unit tests
  the brief names, so the evidence of the interface change sits in a dedicated test file. The unit tests
  stay: they cover both callers of the payload resolver and the chain layer, which the acceptance module
  covers only where the repository's managed-config helpers can publish the form.
- O93: SG.1 judges nine and ten sites with the script's own `check` function and the floor read from the
  taskfile variable, not with a `task` subprocess (research file, correction 9).
- O94: MIR is cut into MIR.1 to MIR.5. The order reports ready after MIR.4; MIR.5, the pin, follows the
  push of the phase and names the head of this branch as pushed. The owner re-points it after the merge.
- O95: SML.1 runs setup-ocx's own build command and commits the rebuilt `dist/` file only if it differs
  from the committed one (O88: never by hand).
- O96: one `__testing` build of ocx serves MIR, SDK step 3 and BZL. The orchestrator builds it once at
  the head the worktrees are cut from and hands a copy of the binary over by path; no order builds ocx
  in its own target directory. The mirror order's `external/ocx` is a copy of this branch's working
  tree, made as `task satellite:verify` makes it, and the two satellite tasks run in the integration
  gate, not in a step.
- O97: the SDK order starts by `git fetch origin` in the existing checkout, which is clean on `main`; a
  clone is made only if the directory is missing. The Federation line for ocx-sdk-python in
  `.agents/memory/hex.md` is written by INT-5.
- O99: the mirror keeps its command line. Phase 1 made the root `--format` and `--json` of the shared
  console crate clap globals; the mirror flattens that group and has seven `--format` flags of its own,
  so its binary panicked on those commands against this branch. Step MIR.4a switches the two inherited
  flags back to root-only in the mirror's root command. Whether the mirror should later take the global
  flags and drop its own is the mirror owner's choice, not part of this series.
- O100: files a consumer step changed outside its list are accepted where the step's contract change
  forced them: MIR.1 edited the patch leg's test stub and one doc comment that claimed an empty object
  parses. SDK.3 gains `tests/contract/test_env_contract.py` (two lines for the `items` root). The six
  documentation fences of the SDK that install a published 0.7.0 stay red until the tag exists.
- O101: MIR.6 corrects seven stale comment lines in the mirror that MIR.2 had to leave.
- O102: `test/CONFORMANCE_FLOOR` stays 32. The file has no per-platform copy: the macOS and Windows
  jobs of the deep run read it too, and they validate fewer distinct roots than Linux (46 against 57,
  because Docker-bound cases skip there). A floor of 57 would turn both jobs red at finalize. A floor
  per platform profile is a follow-up, not part of this series.
- O98: the two assertion messages in `test/tests/test_sign.py` that still say "JSON bundle_digest" stay;
  `scripts/test_diff_guard.py` is not run; the exit 75 claim of `update-ocx.mdx` for a failed
  `self update` hand-off is not compared with the code here (Notes lists it as not checked).
- O103: an empty path value in a managed config is refused only where the reader of that key does not treat
  an empty value as unset. An empty `[records] dir` loads, as it did in 0.6.8; the other three keys keep the
  refusal. The refusal keeps `is_relative()`, so on Windows a rooted path without a drive stays refused.
- O104: the Python SDK keeps refusing an env entry of kind `default`, which ocx reports since 0.7.0. Reading
  it is a new SDK feature and its owner decides it; the compatibility checklist of the SDK states the refusal.
- O105: a consumer fix outside the file list of its work order is accepted where a review finding names the
  file (the exit-code lines of `AGENTS.md` in rules_ocx, the guide pages of the SDK, two readers in the
  mirror's own acceptance suite). `test/LINT_FLOOR` is the count of the task's own selection
  (`lint/ -m "not deep"`), 1006.

## Component Contracts

- **C-001** No removed command spelling in prose. No file under `test/`, `website/src`, `scripts`,
  `taskfiles`, `.github`, `README.md` or `AGENTS.md` holds `ocx run`, `ocx --global run`,
  `ocx --frozen run`, `package info` or `package describe` in command position, with backticks kept, outside
  `test/lint/` and the tombstone cases of `test/tests/test_exit_codes.py`. The spellings are read from the
  `removed` rows of `cli.json`, not typed. The rule separates a use from a neighbour: `ocx --global run -- x`
  hits; `ocx exec`, `an ocx-run plugin` and `ocx runs` do not. The 156 lines in 28 files that hold the
  old spellings at the anchor are reworded (comments, docstrings and messages only; no argv element, no
  module renamed).
- **C-002** The retired environment rows are swept. `renamed_env_spellings` returns the rows whose status
  is `window` or `removed`, so `OCX_LOG` and `OCX_NO_COMPLETIONS` are swept like a removed command
  spelling (O79): a whole-token hit outside the declaring files and the control file
  `test/tests/test_env_contract.py` fails the lint.
- **C-003** No removed report word survives. Every word that contains `_` or `.` and sits in the 0.6.8
  reports baseline but not in the current `reports.json` (a property, an `enum`, `x-ocx-enum` or `const`
  string) has no quoted or backticked occurrence under `test/`, `website/src/content/docs` (generated pages
  and release history excluded), `scripts`, `.claude/rules`, `AGENTS.md` and `README.md`, except in a
  shrink-only exemption table with a reason per path. The lint reads at least 25 words and 900 files, and
  each exemption still holds its word, so an emptied baseline or a deleted file cannot leave a green run.
- **C-004** Five doc comment lines and one rule line name the final words: `bundle_digest` is `payload_digest`
  in two comments of `signature.rs`, `no_op` and `already_adopted` are `unchanged` in two comments of `self_setup.rs` and one of
  `config_setup.rs`, and `companions_installed` is `installed_companion_count` in
  `.claude/rules/subsystem-cli-commands.md`.
- **C-005** A managed config refuses a relative path in every path key. In a legacy payload and in a chain
  layer, a relative `[records] dir`, a relative `[shell] profiles` entry, a relative `[blobs] dirs` entry and
  a relative `[blobs] cache_dir` fail the load with exit 78, and the message names the key
  (`records.dir`, `shell.profiles`, `blobs.dirs`, `blobs.cache_dir`), the path and the rule "absolute or
  begins with ~". A value that starts with `~` expands; an absolute one is accepted. A relative
  `toolchain_dir` keeps its own later refusal and slug `toolchain_dir_relative`. `ocx config push` gets
  no new check. The refusal runs after the guard that drops a managed trust path, so a path the guard
  removes never fails a layer.
- **C-006** One error, one slug. `Error::ManagedPathRelative { key, path }` with the slug
  `managed_path_relative` and exit 78 replaces `Error::BlobPathRelative` and `blob_path_relative`; the
  slug registry holds one row for it and none for the old one; the errors document stays at version 2.
- **C-007** The toolchain guide states that a managed payload, legacy or chain layer, expands `~` and
  refuses any path key whose value is still relative (exit 78, naming the key), `toolchain_dir`
  included. The field comments of `records.dir`, `shell.profiles` and `blobs.cache_dir` say the same in
  one sentence. No migration prose.
- **C-008** A project trust key follows the config path rule. In a project `ocx.toml`, a trust key
  reference in file form that begins with `~` resolves to the home directory; `~user`, and a `~` with no
  absolute home, fail with exit 78, the slug `config_path_unexpandable` and a message that names the
  `ocx.toml` and the key `trust.policy.signers.key`; a relative reference still resolves beside the
  `ocx.toml`, whatever the working directory; an absolute one is unchanged; an environment, KMS or inline
  key is untouched. `ocx_trust` no longer anchors keys: `anchor_relative_keys` is gone and
  `policies_from_ocx_toml` takes no directory. The `[env]` `path` values of `ocx.toml` keep their rule.
- **C-009** The key reference page and the signer guide state the rule for a project `ocx.toml`: a leading
  `~` is the home directory (`~user` and a host with no home exit 78), a relative path resolves beside the
  file, an absolute one is used as written; the guide says it holds for `config.toml` and `ocx.toml`.
- **C-010** The case lane resolves a relative `--bin`. `python3 -B -I scripts/contract_lane.py samples
  --bin target/debug/ocx` runs the cases (today it exits 2); the help and the module text say "path;
  resolved against the working directory"; the two files are import-sorted.
- **C-011** The cases table runs `config test` and `package receipt` to success. `cases.toml` holds a
  `success` case for each, the receipt fixture is tracked, and with the two keys removed from
  `known-case-findings.json` (63 down to 61) `samples` exits 0 and `test/CASE_FLOOR` is 87. If the sample
  lint judges either new document, the case is dropped and its key stays listed; no pin is added.
- **C-012** A relative `OCX_BLOB_CACHE_DIR` resolves against the working directory in a real `ocx pull`:
  the acceptance case sets `OCX_BLOB_CACHE_DIR=relcache`, pulls a locked project and finds at least 3
  verified blobs under `relcache`; it goes red when the environment branch of the blob settings is made
  unreachable (a scratch mutation, never committed).
- **C-013** The persisted-document record. The decision record states, for the six kinds `config`,
  `project`, `project-lock`, `metadata`, `patch` and `execution-record`, the direction, the counts per
  classification and the rule "every difference is an addition or a post-pass effect", with one
  exception: `[trust.sigstore]` is retired and a 0.6.8 `config.toml` that sets it is refused (exit 78, slug
  `trust_sigstore_retired`; O86); `ocx.toml` still loads. It names the three differ artifacts and the
  removal the differ misses, says `index` is not comparable (no golden at the tag), names the unreviewed
  `~` semantics of `extra_ca_certs` and `records.dir`, and corrects the stale deferral of the input
  direction. No read-path break of package metadata exists.
- **C-014** A lint holds the record until the tag. `test/lint/test_persisted_vs_tag.py` runs the shipped
  `schema_diff.py` over the six kinds at `v0.6.8` against the head, asserts that the set of removed
  properties equals the one recorded pointer, that the run reached all six documents, and that a mutated
  copy changes the set; a missing tag fails with the `FETCH_TAGS` hint instead of skipping. Its docstring
  says the rotation commit after the tag deletes it.
- **C-015** The satellite contract floor is 10. `CONTRACT_SITE_FLOOR` is 10 in
  `taskfiles/satellite.taskfile.yml`; the text that restates the floor says 10; a report of nine distinct
  passed sites is below the floor and one of ten is not.
- **C-016** `satellite-verify` blocks. Neither mirror job of `deep-repo.yml` carries
  `continue-on-error`; the comments and the two rule files say both block and the floor is 10.
- **C-017** Integration. The generated and hub files agree with the code after the merges: every golden,
  the slug registry, the SDK golden, the reference pages, the ledger (no stanza expected), the lane
  inputs, and the floors of O84 and O102 (`test/CONFORMANCE_FLOOR` 32, `test/CASE_FLOOR` 87, the new
  `SUITE_FLOOR`, `LINT_FLOOR`, `NEXTEST_FLOOR` and the stale `TEST_TARGET_MAP` rows); the errors
  document is at version 2; no report root is past baseline + 1; both SW lints are green on the merged
  head; the compile of ocx-mirror against this workspace succeeds.
- **C-018** ocx-mirror follows the 0.7 interface (order MIR). Every ocx report the mirror parses goes
  through one schema-version check that refuses an unknown version with a message that names the version
  found, the versions read and "upgrade ocx-mirror"; wire types are apart from the persisted
  `run-summary.json` types, whose names do not move; it spawns `--output`, `--expires-in <n>d` and no
  `OCX_LOG`; it reads exit 88 as unrepaired; it reads the catalog expiry under `expires_at`; a bad
  `OCX_OFFLINE` value fails the run; four new contract sites make at least 11 distinct ids; the mirror
  compiles against this branch (`task satellite:verify`) and `task satellite:contract` counts the sites.
- **C-019** ocx-sdk-python follows the 0.7.0 interface (order SDK). Parsers read the flat roots, `items`
  arrays, the identity triple and the renamed keys of the vendored schema; a root with another
  `schema_version` raises `ValueError` that names the command and the versions; the exit table has 82
  `Unsupported` and 88 `PendingWork` and no 83 to 86; `ErrorEnvelope` requires `retryable` and version 2;
  `lock --check` drift raises `PendingWorkError` and `update` and `config update` with `check_only` return
  their report; `login` emits `--no-probe`; the floors are 0.7.0; the contract tier passes against the
  locally built binary; the SDK ships no closed slug list (O81).
- **C-020** rules_ocx reads the 0.7.0 shapes (order BZL). `env_entries` reads `items` only,
  `package_report` reads the `items` array, every report root passes `check_schema_version`, the install
  hint prints `pinned_identifier`, exit 88 has a hint that names `ocx lock` and is never retried, and the
  65 hint no longer names a stale lock. The unit suites are red first on payloads derived from the schema.
  The pin and the floor are not part of the order (O82).
- **C-021** setup-ocx and www-setup state the final surface (order SML). The debug step of setup-ocx
  exports `OCX_LOG_LEVEL` and a test asserts it never exports `OCX_LOG`; its notes say `ocx exec` without
  the removed wrapper; the lock gate comment of www-setup says exit 88 for drift; ocx-mirror-sdk is
  unchanged.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A contributor writes `ocx run` in the docstring of an acceptance test and runs the lint. | The prose lint fails and names `path:line`. | `ocx exec`, `an ocx-run plugin` and `ocx runs` do not hit. |
| S-002 | A contributor sets `OCX_LOG` in a script outside the declaring files. | The environment sweep fails and names the file. | The control file `test_env_contract.py` is allowed to set both retired names. |
| S-003 | A contributor quotes `companions_installed` in a rule file. | The removed-word lint names the word and the file. | An exemption whose file no longer holds the word fails its own check. |
| S-004 | An operator's managed config payload sets `[records] dir = "rel/records"`. | The command exits 78 and the message names `records.dir`. | `dir = "~/records"` loads and expands. |
| S-005 | A chain layer sets `[shell] profiles = ["rel/profile"]`. | Exit 78 naming `shell.profiles`; the failure is hard, not hidden by a fallback. | An absolute entry loads. |
| S-006 | A payload sets a relative `[blobs] dirs` entry. | Exit 78 naming `blobs.dirs`. | A relative `toolchain_dir` still exits 78 with `toolchain_dir_relative`. |
| S-007 | A project writes `key = "~/keys/acme.pub"` in its `ocx.toml` and runs `ocx package verify`. | The key is read from the home directory and verification proceeds. | A host with no absolute home exits 78 naming the key. |
| S-008 | A project writes `key = "~nobody/acme.pub"`. | Exit 78, slug `config_path_unexpandable`, message names the `ocx.toml` and `trust.policy.signers.key`. | None. |
| S-009 | A project writes `key = "acme.pub"` with the file beside the `ocx.toml` and runs verify from another directory. | Verification reads the file beside the `ocx.toml`. | An absolute key is unchanged. |
| S-010 | A reader of the key reference looks up how a relative or `~` key is read. | The page states the rule and says the key follows the config path rule. | None. |
| S-011 | A contributor runs the case lane with `--bin target/debug/ocx`. | The cases run; the lane no longer exits 2. | A missing binary still exits 2 with its own message. |
| S-012 | A contributor lists the leaves that still lack a success case. | `config test` and `package receipt` are no longer listed; 61 keys remain. | A new document the sample lint rejects keeps its key listed. |
| S-013 | A CI job exports a relative `OCX_BLOB_CACHE_DIR` and pulls. | Blobs land under that directory, relative to the working directory. | None. |
| S-014 | A reader of the freeze record looks for what changed in the persisted documents. | The record lists the six kinds, the counts and the one refusal of `[trust.sigstore]`. | `index` is stated as not comparable. |
| S-015 | A contributor deletes a property from a persisted golden and runs the lint. | The removal set changes and the lint fails. | A checkout without the tag `v0.6.8` fails with the `FETCH_TAGS` hint, never skips. |
| S-016 | The maintainer runs the rotation commit after the tag. | The lint is deleted with it. | None. |
| S-017 | The mirror's contract run reports nine distinct passed sites. | `satellite:contract:floor` exits 1 and says "below the floor of 10". | Ten sites pass. |
| S-018 | A lockstep change breaks the mirror build and the deep tier runs. | `satellite-verify` is red and so is the tier. | The mirror branch is missing: the job builds the default branch and reports it. |
| S-019 | The mirror reads a `package push` report of schema version 3. | It reads `digest`, `rolling_tags_written` and the layer counts; its run summary keeps its own names. | A report of version 99 is refused with "upgrade ocx-mirror". |
| S-020 | The mirror decides whether a signed catalog needs renewal. | A catalog that expires in one day is due. | An unreadable catalog is due. |
| S-021 | `package cascade repair --dry-run` finds planned work. | The mirror reads exit 88 as unrepaired and exits 65 as before. | A bad `OCX_OFFLINE` value fails the run with exit 78. |
| S-022 | An SDK user parses an ocx 0.7.0 report. | The parser returns the typed result. | A root of another `schema_version` raises `ValueError` naming command and versions. |
| S-023 | An SDK user calls `lock(check_only=True)` on a stale lock. | `PendingWorkError` (exit 88) is raised. | Exit 82 raises `UnsupportedError`. |
| S-024 | A rules_ocx user runs a build with a stale lock under ocx 0.7.0. | The failure names `ocx lock` for exit 88; the install hint prints the digest-pinned identifier. | A report of `schema_version` 1 fails and names the pin. |
| S-025 | A user of setup-ocx enables step debug. | The action exports `OCX_LOG_LEVEL=debug` and never `OCX_LOG`. | None. |
| S-026 | A www-setup maintainer reads the lock gate comment. | It says exit 88 for drift and 78 when the lock is absent. | None. |

## Interface changes

Each change below is observable by a consumer or a contributor. The changelog line of each user-facing
change is its commit subject. No change touches the CLI grammar.

::::interface-change[A managed config refuses a relative path and names the key]{#ic-managed-path-relative surface=managed-config kind=changed compat=breaking}
| Source | Before | After |
|---|---|---|
| a managed payload or chain layer, relative `[records] dir`, `[shell] profiles` entry | loaded; the value stayed as written and resolved against the working directory | exit 78, message names the key, slug `managed_path_relative` |
| a managed payload, relative `[blobs] dirs` or `cache_dir` | exit 78 with the slug `blob_path_relative`, no key in the message | exit 78 with the slug `managed_path_relative`, key named |
| a managed payload, relative `toolchain_dir` | exit 78, `toolchain_dir_relative` | unchanged |

The change is breaking for a managed config that carried a relative records or profile path, so the
commit subject says so. The slug `blob_path_relative` is new in 0.7.0, so replacing it breaks no
released slug.

:::example[A managed payload with a relative records directory]{#ex-managed-path-relative mode=pseudo shape=config}
```toml
# payload of a managed config
[records]
dir = "rel/records"      # before: loaded    after: exit 78, "records.dir ... must be absolute or begin with ~"
```
:::
::::

:::evidence[A relative records directory in a managed config exits 78]{#ev-managed-path-relative level=black-box source=planned result=not-run covers=ic-managed-path-relative step=PX.1}
Test: test_a_managed_config_with_a_relative_records_dir_exits_78_naming_the_key
Step PX.1 writes it in the new module `test/tests/test_config_managed_paths.py`, with a sibling for a relative `[shell] profiles` entry; the unit tests `a_relative_records_dir_in_a_payload_is_refused_where_it_loads` and `a_relative_shell_profile_in_a_payload_is_refused_where_it_loads` in the `config_path_rule` module of `crates/ocx_config/src/loader.rs` cover both callers of the payload resolver.
:::

::::interface-change[A leading ~ in a trust key of a project ocx.toml names the home directory]{#ic-project-trust-tilde surface=project-toml kind=changed compat=breaking}
| Key reference in `[[trust.policy]]` `signers.key` | Before | After |
|---|---|---|
| `~/keys/acme.pub` | joined onto the project directory (`<dir>/~/keys/acme.pub`) | the home directory joined with `keys/acme.pub` |
| `~nobody/acme.pub`, or `~` with no absolute home | joined onto the project directory | exit 78, slug `config_path_unexpandable`, message names the `ocx.toml` and the key |
| `acme.pub` | beside the `ocx.toml` | unchanged |

:::example[A project key in the home directory]{#ex-project-trust-tilde mode=pseudo shape=config}
```toml
# ocx.toml
[[trust.policy]]
# ...
key = "~/keys/acme.pub"   # before: <project dir>/~/keys/acme.pub   after: <home>/keys/acme.pub
```
:::
::::

:::evidence[A tilde key reference in a project ocx.toml names the home directory]{#ev-project-trust-tilde level=black-box source=planned result=not-run covers=ic-project-trust-tilde step=PX.3}
Test: test_a_project_key_reference_with_a_leading_tilde_names_the_home_directory
Step PX.3 writes it in `test/tests/test_trust_policy_signers.py`, with `test_a_project_key_reference_naming_another_user_is_refused_by_key_name` and `test_a_project_key_reference_resolves_beside_the_ocx_toml`; the unit tests of the helper sit beside it in `crates/ocx_cli/src/command/package_sign_common.rs`.
:::

::::interface-change[The sweep lint refuses a removed spelling in prose]{#ic-sweep-removed-prose surface=sweep-lint kind=added compat=compatible}
| Check | Runs in | Fails when |
|---|---|---|
| `test_removed_command_prose_is_swept` | `test/lint` (the lint session of `task ci:lint`) | a line outside the declaring files holds a removed command spelling in command position, backticks kept |
| `test_removed_environment_rows_are_swept` | `test/lint` | a retired environment name appears outside its declaring files |
| `test_no_removed_report_word_survives_outside_its_exemptions` | `test/lint` | a quoted or backticked report word that left the schema survives outside the exemption table |

:::example[A docstring that still says ocx run]{#ex-sweep-removed-prose mode=pseudo shape=code}
```python
def test_x():
    """Calls ocx run to start the tool."""   # before: silent   after: the lint names path:line
```
:::
::::

:::evidence[A removed command spelling in prose is named by the lint]{#ev-sweep-removed-prose level=contract source=planned result=not-run covers=ic-sweep-removed-prose step=SW.1}
Test: test_removed_command_prose_is_swept
Step SW.1 writes it in `test/lint/test_deprecated_spellings.py` with `test_the_removed_command_prose_rule_separates_a_use_from_a_neighbour` and `test_removed_environment_rows_are_swept`; step SW.3 writes `test_no_removed_report_word_survives_outside_its_exemptions` in `test/lint/test_removed_report_words.py`.
:::

::::interface-change[The satellite contract check floors on 10 sites]{#ic-satellite-floor surface=satellite-gate kind=changed compat=compatible}
| Item | Before | After |
|---|---|---|
| `CONTRACT_SITE_FLOOR` | 6 | 10 |
| `satellite-verify` in `deep-repo.yml` | `continue-on-error: true` | blocking, like `satellite-contract` |

:::example[A report with nine distinct sites]{#ex-satellite-floor mode=pseudo shape=cli}
```console
$ task satellite:contract:floor REPORT=junit-nine-sites.xml
9 distinct ocx spawn sites, below the floor of 10      # before: passes at floor 6
```
:::
::::

:::evidence[Nine sites are below the floor]{#ev-satellite-floor level=contract source=planned result=not-run covers=ic-satellite-floor step=SG.1}
Test: test_the_taskfile_floor_is_ten
Step SG.1 writes it in `scripts/tests/test_satellite_contract.py`; step SG.2 writes `test_both_mirror_jobs_are_blocking` in `test/lint/test_deep_satellite_lockstep_ref.py`.
:::

::::interface-change[A lint holds the persisted-document differences against v0.6.8]{#ic-persisted-lint surface=persisted-lint kind=added compat=compatible}
| Check | Runs in | Fails when |
|---|---|---|
| `test_only_the_recorded_removal_is_a_property_removal` | `test/lint`, until the rotation commit after the tag | a persisted golden loses a property other than the one the record names, or the tag is missing |

:::example[A second removed property]{#ex-persisted-lint mode=pseudo shape=code}
```text
removed: config.json #/$defs/BlobsConfig/properties/dirs   # not the recorded pointer: the lint fails
```
:::
::::

:::evidence[A new property removal fails the lint]{#ev-persisted-lint level=contract source=planned result=not-run covers=ic-persisted-lint step=PD.2}
Test: test_only_the_recorded_removal_is_a_property_removal
Step PD.2 writes it in `test/lint/test_persisted_vs_tag.py` with `test_the_run_reaches_all_six_kinds` and the mutation control.
:::

:::not-verified{#nv-1}
- No example above has run: every one is a sketch, and each named test is planned, not written. The steps write them.
- No explorer ran a build or a test; every "red today" reason, count and line anchor was read, or computed by a script over the committed files.
- Whether the repository's managed-config helpers can publish a chain layer for the acceptance module of PX.1 is not established; the unit tests cover the chain layer.
- Whether an error of `ocx_config` inside an `anyhow` chain reaches exit 78 through the chain walk (PX.3) is not established; the acceptance case asserts it and the step wraps the error if it does not.
- Whether the sample lint accepts the two new success documents of CY.2 is not established; the step drops a case the lint rejects.
- Whether `satellite-verify` is green on main and against this branch is not established; the mirror order and the integration gate measure it.
- The unit lanes of the consumer repositories (Starlark suites, the SDK's coverage gate, `bun test`) were not run; CI of each repository is the final gate.
- Windows and macOS behaviour of the new tests is proven by the pull request checks only.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| SW | C-001, C-002, C-003, C-004; S-001, S-002, S-003 | `test/lint/test_deprecated_spellings.py`, `test/lint/test_removed_report_words.py`, `.claude/rules/subsystem-cli-commands.md`, `crates/ocx_cli/src/api/data/signature.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/config_setup.rs`, `test/bench/shell_latency.py`, `test/manual/measure-index-clone.sh`, `test/recordings/setups.py`, `test/tests/test_auto_verify.py`, `test/tests/test_catalog_readme.py`, `test/tests/test_credential_helper_reentry.py`, `test/tests/test_describe.py`, `test/tests/test_env.py`, `test/tests/test_env_list.py`, `test/tests/test_frozen.py`, `test/tests/test_git_http_fixture.py`, `test/tests/test_global_toolchain.py`, `test/tests/test_index_ocx_sh.py`, `test/tests/test_index_servable_snapshot.py`, `test/tests/test_inspect.py`, `test/tests/test_lazy_loading.py`, `test/tests/test_lock.py`, `test/tests/test_offline_portability.py`, `test/tests/test_package_info.py`, `test/tests/test_patches.py`, `test/tests/test_project_env.py`, `test/tests/test_project_hooks.py`, `test/tests/test_project_run.py`, `test/tests/test_run_global_isolation.py`, `test/tests/test_shell_reconcile_edge_cases.py`, `test/tests/test_toolchain_env.py`, `test/tests/test_transport_git.py`, `test/tests/test_warm_resolve_no_network.py` | 1 | — | | merged |
| PX | C-005, C-006, C-007, C-008, C-009; S-004, S-005, S-006, S-007, S-008, S-009, S-010 | `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_config/src/records.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `test/tests/test_config_managed_paths.py`, `website/src/content/docs/guides/project-toolchain.mdx`, `crates/ocx_trust/src/lib.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`, `test/tests/test_trust_policy_signers.py`, `website/src/content/docs/reference/project-file.md`, `website/src/content/docs/guides/pin-signer-identity.mdx` | 1 | — | hard | merged |
| CY | C-010, C-011, C-012; S-011, S-012, S-013 | `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/receipt/hello-1.0.0-receipt.json`, `test/tests/test_blob_cache.py` | 1 | — | | merged |
| PD | C-013, C-014; S-014, S-015, S-016 | `.claude/artifacts/adr_interface_freeze.md`, `test/lint/test_persisted_vs_tag.py` | 1 | — | | merged |
| SG | C-015, C-016; S-017, S-018. Start condition: the consumer order MIR reports ready (MIR.4 committed and proven), because the floor of 10 counts the four sites that order adds. | `taskfiles/satellite.taskfile.yml`, `scripts/tests/test_satellite_contract.py`, `.claude/rules/subsystem-taskfiles.md`, `.github/workflows/deep-repo.yml`, `test/lint/test_deep_satellite_lockstep_ref.py`, `.claude/rules/subsystem-ci.md` | 1 | — | | merged |

```mermaid
graph TD
    accTitle: Pipelines and consumer orders of phase 5
    accDescr: SW, PX, CY, PD and SG are five pipelines of one wave, at most three chains at once with the consumer orders. SG starts after the order MIR reports ready. The pipelines and the orders meet at the integration step INT-5, then review and the push. MIR.5 follows the push.
    subgraph W1["Wave 1, three chains at once"]
        SW[SW sweep]
        PX[PX managed and project path rules]
        CY[CY carry-overs]
        PD[PD persisted-document record]
        SG[SG satellite floor and flip]
    end
    subgraph ORD["Consumer work orders"]
        MIR[MIR ocx-mirror]
        SDK[SDK ocx-sdk-python]
        BZL[BZL rules_ocx]
        SML[SML setup-ocx, www-setup]
    end
    INT[INT-5 regenerate, gate, push]
    PIN[MIR.5 pin, after the push]
    MIR -. ready .-> SG
    SW --> INT
    PX --> INT
    CY --> INT
    PD --> INT
    SG --> INT
    MIR --> INT
    SDK --> INT
    BZL --> INT
    SML --> INT
    INT --> PIN
```

**Critical path:** MIR (four steps) then SG (two steps), then INT-5 and the push, then MIR.5. PX is the
longest chain of this repository (four steps, one of them with a cold build of two crates). The other
chains are short; the plan runs at most three chains at once because of disk space, not file overlap.

**Shippable after wave:** 1. Each pipeline lands as one merge; the branch compiles after each merge.
The golden tests, the slug snapshot test, the compat gate, `test_json_cases.py` (it needs the lane
inputs INT-5 writes), the floors and the sweep exemption table stay red or unmeasured until INT-5
regenerates and re-measures.

**Parallelization justification:** The five pipelines are file-disjoint (the research file lists the
28 files of SW.1 so the check is possible), so all five sit in wave 1. PX is one chain because its two
packages edit the documentation of one rule. SG has no pipeline dependency; its start condition is a
consumer order, which the orchestrator tracks.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p5_steps.md`](./research_interface_freeze_p5_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change. Then
  write the change and see it pass. A test that is green from the start (a pin test) is proven able to
  go red by the mutation the step names: apply it, run, `git diff` to show it landed, revert. A doc-only
  step has a grep as its test: red before the edit, empty or present after, as the step says.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off. The first cargo step of a worktree
  runs `task git:submodules` before it. Use the worktree's own target directory.
- A step whose test reads a generated or hub file (a golden, the SDK golden, a reference page, a floor, a
  ratchet file, `detail_rows.txt`) regenerates or edits that file in its worktree, runs the test, and
  restores it with `git checkout -- <path>` before it commits (it deletes a file that does not exist
  yet). No step commits a hub or generated file.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on its files.
- A line number in a section is an anchor at the planning anchor. Search for the named symbol when it moved.
- The generated step brief derives its `Test:` line from the first crate path. The test command in the
  step's Details replaces it.
- Every commit uses the subject the step gives. Add no `Co-Authored-By` trailer.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

Phases 0 to 4 were the contract wave: they landed the identity type, the lints, the waiver areas, the
CLI stubs, exit code 88, the compat gate, the stability fields, the surface golden, the lint lane, the
document sweeps, the cases table and the config path rule. This plan adds no stub and no contract test
of its own: each pipeline writes its tests inside its steps.

Phase 5 execution starts after the phase 4 push is on the draft pull request. Before any worktree is
cut, one `chore:` commit on `hex/interface-freeze-0.7` holds this plan and the step-brief file. A
worktree cut from an earlier commit lacks every file a step reads first.

### Pipeline steps

#### SW: SWEEP: removed spellings in prose, the retired environment rows, removed report words

- [ ] **Step SW.1:** Sweep removed spellings in prose and the retired environment rows, and reword the 28 files
  - Files: `test/lint/test_deprecated_spellings.py`, the 28 files of the SW row of the Parallelization table (`test/bench/shell_latency.py`, `test/manual/measure-index-clone.sh`, `test/recordings/setups.py` and 25 modules under `test/tests/`)
  - Covers: C-001, C-002, S-001, S-002
  - Details: Read the research file: its "Orchestrator corrections" (1, 3, 4), then section "SWEEP" step 1. Red first: `test_removed_environment_rows_are_swept` (the two retired names are among `renamed_env_spellings()`; red because only `window` rows are kept), `test_removed_command_prose_is_swept` (no stray prose hit; red with the 156 lines of the brief) and the control `test_the_removed_command_prose_rule_separates_a_use_from_a_neighbour` (evidence `ev-sweep-removed-prose`); build the control strings from the `removed` rows so the module is not its own first hit. Then change `renamed_env_spellings`, add the two control entries to `ENV_IGNORED_PROOFS`, add the prose rule (scope: `test/`, `website/src`, `scripts`, `taskfiles`, `.github`, `README.md`, `AGENTS.md`; exempt `test/lint/` and `test_exit_codes.py`), and reword the 28 files. Read every one of the 156 lines (141 for the removed `run` spelling, the rest for the removed `package info` and `package describe` spellings): a seven-line English noun use ("an ocx run") becomes "an ocx invocation" or "one process"; a deliberate old-behaviour comparison keeps its meaning (`test_global_toolchain.py:223`). Comments, docstrings and messages only; no argv element, no module renamed. Test command: `cd test && uv run pytest lint/test_deprecated_spellings.py -q -p no:cacheprovider --basetemp=../.tmp/sw-basetemp`.
  - Commit subject: `test: the sweep refuses removed command spellings in prose and the retired environment names, and the acceptance modules name exec and package description`
- [ ] **Step SW.2:** Correct the five doc comment lines that quote an old wire word
  - Files: `crates/ocx_cli/src/api/data/signature.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/config_setup.rs`
  - Covers: C-004
  - Details: Read the research file: its "Orchestrator corrections" (3, 6), then section "SWEEP" step 3. A comment cannot fail a test; the check is a grep: `git grep -n -w -E "bundle_digest|no_op|already_adopted" -- <the three files>` finds five lines today (`signature.rs` twice, `self_setup.rs` twice, `config_setup.rs` once) and none afterwards; fix every line the grep prints, whatever their number. Change `bundle_digest` to `payload_digest`, `no_op` and `already_adopted` to `unchanged`; comment-only, no code line moves; check that the test name `unwritable_profile_serializes_and_counts_like_no_op` still reads true and rename it only if it names the wire word. If a line sits on a report type, its text feeds `reports.json`: regenerate that golden locally to read the diff and restore it. Test command: `cargo test -p ocx_cli --lib print_plain_smoke`.
  - Commit subject: `chore: the doc comments in the report data files name the final status and key words`
- [ ] **Step SW.3:** Add the removed-report-word lint and fix the one stale rule line
  - Files: `test/lint/test_removed_report_words.py`, `.claude/rules/subsystem-cli-commands.md`
  - Covers: C-003, C-004, S-003
  - Details: Read the research file: its "Orchestrator corrections" (3, 4, 5), then section "SWEEP" step 2. Red first: `test_no_removed_report_word_survives_outside_its_exemptions` (red because `companions_installed` at `subsystem-cli-commands.md:164` is a derived removed word in no exemption), then `test_the_derivation_reads_enough` (floor 25 words with `_` or `.`, 31 at the anchor) and `test_each_exemption_still_holds_its_word`, shown red once by emptying the baseline path in a scratch run. The module needs no `ocx` or registry fixture; it derives the words from the baseline `reports.json` minus the golden and reads at least 900 files (1032 at the anchor). The exemption table is shrink-only and takes its exact list from the first red run; add nothing else. This step runs last among the test edits of the chain; the other pipelines add files after it, so INT-5 re-measures. Test command: `cd test && uv run pytest lint/test_removed_report_words.py -q -p no:cacheprovider --basetemp=../.tmp/sw-basetemp`.
  - Commit subject: `chore: a lint holds the docs, tests and rules to the final report words`

#### PX: PAYLOAD-REL, PROJ-TILDE: the managed path rule and the project trust key

- [ ] **Step PX.1:** A managed config refuses a relative records, shell-profile and blob path and names the key
  - Files: `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_config/src/records.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `test/tests/test_config_managed_paths.py`
  - Covers: C-005, C-006, S-004, S-005, S-006
  - Details: Read the research file: its "Orchestrator corrections" (2, 6, 7, 8), then section "PAYLOAD-REL" step 1; O89 and O92 bind. Red first: in the `config_path_rule` module of `loader.rs`, `a_relative_records_dir_in_a_payload_is_refused_where_it_loads` and `a_relative_shell_profile_in_a_payload_is_refused_where_it_loads` over `SITES` (both callers of the payload resolver), and the renamed blob test; red because the load returns `Ok` and the new variant does not exist. In the new module `test/tests/test_config_managed_paths.py` (evidence `ev-managed-path-relative`), `test_a_managed_config_with_a_relative_records_dir_exits_78_naming_the_key` and a sibling for a profile entry, published with the repository's managed-config helpers (import them; do not edit `test_managed_config.py`); red because the command loads. Then replace `BlobPathRelative` by `ManagedPathRelative { key, path }` (slug `managed_path_relative`, exit 78), walk `records.dir`, `shell.profiles`, `blobs.dirs`, `blobs.cache_dir` in one list in `resolve_payload_paths`, leave `toolchain_dir` out, make the comments at the payload resolver and `PathRule.dir` agree, give `absolute_config_path` the key, and add one sentence to the three field comments. The snapshot `detail_rows.txt` and the config goldens are hub or generated files: edit the snapshot by hand (drop the old row, add the new one in sorted position, same summary string) to run `detail_rows_snapshot_matches_the_registry`, regenerate `config` and `config-v2` locally and run `cd website && node --test tests/schema-terms.test.mjs`, then restore all of them. Test commands, one filter each: `cargo test -p ocx_config --lib config_path_rule`, then `cargo test -p ocx_cli --lib detail_rows_snapshot_matches_the_registry`, then `cargo test -p ocx_cli --lib managed_relative_refused`, then `cd test && uv run pytest tests/test_config_managed_paths.py -q --basetemp=../.tmp/px-basetemp`.
  - Commit subject: `fix(config)!: a managed config refuses a relative records, shell profile or blob path and names the key`
- [ ] **Step PX.2:** Say the managed-path rule once in the toolchain guide
  - Files: `website/src/content/docs/guides/project-toolchain.mdx`
  - Covers: C-007
  - Details: Read the research file: its "Orchestrator corrections", then section "PAYLOAD-REL" step 2. A doc step has a grep as its test: `grep -c -F -e "[records] dir" -e "[shell] profiles" -e "every path key" website/src/content/docs/guides/project-toolchain.mdx` prints 0 before the edit (the guide names only `toolchain_dir` there) and at least 1 after it, when the guide holds the sentence that says a managed payload (legacy or chain layer) expands `~` and refuses any path key whose value is still relative (exit 78, naming the key), `toolchain_dir` included. No migration prose. Test command: `grep -n -F -e "[records] dir" -e "[shell] profiles" -e "every path key" website/src/content/docs/guides/project-toolchain.mdx` (it must print at least one line).
  - Commit subject: `docs(config): the toolchain guide states that a managed config refuses every relative path key`
- [ ] **Step PX.3:** A leading ~ in a trust key of a project ocx.toml names the home directory
  - Files: `crates/ocx_trust/src/lib.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`, `test/tests/test_trust_policy_signers.py`
  - Covers: C-008, S-007, S-008, S-009
  - Details: Read the research file: its "Orchestrator corrections" (2, 7, 8), then section "PROJ-TILDE" step 1; O90 binds. Red first: in `test_trust_policy_signers.py` (evidence `ev-project-trust-tilde`) `test_a_project_key_reference_naming_another_user_is_refused_by_key_name` (exit 78, slug `config_path_unexpandable`, the key in stderr), `test_a_project_key_reference_with_a_leading_tilde_names_the_home_directory` (a `HOME` of its own) and `test_a_project_key_reference_resolves_beside_the_ocx_toml` (run from another directory); red because the value is joined onto the project directory and verify exits 74. The unit tests of the new helper `resolve_project_key_paths` do not compile until it exists. Then delete `anchor_relative_keys` and its six tests, drop the directory parameter of `policies_from_ocx_toml` (nine in-file callers and the one in `exit/ocx_sign.rs`), and resolve each key in `project_trust_policies` through `ocx_config::loader::resolve_declared_path("trust.policy.signers.key", ...)`; map the error with `anyhow::Error::from`. If the acceptance case shows exit 1, wrap the error in a type the ladder already classifies and say so in the commit body. The acceptance cases need the signing stack; if the host lacks it they are proven by CI only, and the unit tests are the local proof. Test commands, one filter each: `cargo test -p ocx_trust policies_from_ocx_toml`, then `cargo test -p ocx_cli resolve_project_key_paths`, then `cd test && uv run pytest tests/test_trust_policy_signers.py -k project_key_reference -q --basetemp=../.tmp/px-basetemp`.
  - Commit subject: `fix(trust)!: a leading ~ in a trust key of a project ocx.toml names the home directory and ~user is refused`
- [ ] **Step PX.4:** Document the key rule for a project ocx.toml
  - Files: `website/src/content/docs/reference/project-file.md`, `website/src/content/docs/guides/pin-signer-identity.mdx`
  - Covers: C-009, S-010
  - Details: Read the research file: its "Orchestrator corrections", then section "PROJ-TILDE" step 2. The grep is the red and green pair: ``grep -n "leading `~`" website/src/content/docs/reference/project-file.md`` finds nothing today. Add one sentence under `trust.policy.signers.key` (a leading `~` is the home directory; `~user` and a host with no home directory exit 78; a relative path resolves beside the `ocx.toml`; an absolute one is used as written) and make the sentence at `pin-signer-identity.mdx:211` hold for `config.toml` and for a project `ocx.toml`. No migration prose. Then run `cd website && pnpm exec vitest run tests/schema-terms.test.mjs` once. Test command: ``grep -n "leading `~`" website/src/content/docs/reference/project-file.md``.
  - Commit subject: `docs(trust): a project ocx.toml key reference follows the config path rule`

#### CY: CARRY: the carried items that can be done now

- [ ] **Step CY.1:** Resolve a relative --bin in the case lane and sort its imports
  - Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
  - Covers: C-010, S-011
  - Details: Read the research file: its "Orchestrator corrections" (10), then section "CARRY" step 1. Red first: `test_samples_resolve_a_relative_bin_to_an_absolute_path` next to `test_samples_equal_sets_exit_zero`; red because `collect_samples` passes the path through unchanged. Then resolve it as the first statement of `collect_samples`, change the `--bin` help and the two doc lines from "absolute" to "path; resolved against the working directory", and sort the imports of the two files with `ruff check --fix --select I001` (the only findings to touch). Test commands: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -p no:cacheprovider --basetemp=.tmp/cy-basetemp`, then `uv run --offline --project test ruff check --config test/pyproject.toml scripts/contract_lane.py scripts/tests/test_contract_lane.py`.
  - Commit subject: `chore: the case lane resolves a relative --bin path before it runs the cases`
- [ ] **Step CY.2:** Close the config test and package receipt case findings
  - Files: `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/receipt/hello-1.0.0-receipt.json`
  - Covers: C-011, S-012
  - Details: Read the research file: its "Orchestrator corrections" (6, 10), then section "CARRY" step 2. Add the two `success` cases and the receipt fixture; then `samples` exits 1 and prints the two keys as listed findings no longer produced: that is the red, for that reason, and the commit body says the red is the intermediate state. To see green, write the 61-key set locally with `--emit-known`, run `test_json_cases.py`, then restore `known-case-findings.json` with `git checkout --`; INT-5 writes it and `test/CASE_FLOOR` (87). If the sample lint reports a finding on either new document, drop that case, leave its key listed and say so in the commit body; add no pin. Test command: `cd test && OCX_COMMAND=<built ocx of this worktree> uv run pytest tests/test_json_cases.py -q --basetemp=../.tmp/cy-basetemp`.
  - Commit subject: `test: the case table runs config test and package receipt to success and two known findings go`
- [ ] **Step CY.3:** Pin a relative OCX_BLOB_CACHE_DIR end to end
  - Files: `test/tests/test_blob_cache.py`
  - Covers: C-012, S-013
  - Details: Read the research file: its "Orchestrator corrections" (4, 10), then section "CARRY" step 3. Write `test_a_relative_ocx_blob_cache_dir_resolves_against_the_working_directory` after the last test of the module, building the locked project as `test_warm_cache_zero_registry_requests` does. It pins existing behaviour and is green from the start; prove it red by a scratch mutation in `crates/ocx_cli/src/app/blob_settings.rs` that makes the environment arm unreachable (rebuild, run, expect "holds no blob at all", `git diff` shows it landed, revert; the file is not in the commit, and PX.1 edits it in its own worktree). State the mutation and its result in the commit body. Test command: `cd test && OCX_COMMAND=<built ocx of this worktree> uv run pytest tests/test_blob_cache.py -k relative_ocx_blob_cache_dir -v --basetemp=../.tmp/cy-basetemp`.
  - Commit subject: `test: a relative OCX_BLOB_CACHE_DIR resolves against the working directory in a real pull`

#### PD: PERSIST: the persisted-document record and its lint

- [ ] **Step PD.1:** Record the persisted-document comparison in the freeze decision record
  - Files: `.claude/artifacts/adr_interface_freeze.md`
  - Covers: C-013, S-014
  - Details: Read the research file: its "Orchestrator corrections" (5), then section "PERSIST" step 1; O86 binds. A doc step has a grep as its red: ``grep -n "trust.sigstore" .claude/artifacts/adr_interface_freeze.md`` prints nothing today. Add the subsection "Persisted documents against v0.6.8" after the bullet "Persisted documents" in "Gates": the six kinds and their direction, the counts per classification, the rule "every difference is an addition or a post-pass effect" with the one exception (`[trust.sigstore]`, exit 78, slug `trust_sigstore_retired`; `ocx.toml` still loads), the three differ artifacts and the removal the differ misses, `index` as not comparable, the unreviewed `~` semantics of `extra_ca_certs` and `records.dir`, and the corrected deferral line (the input direction exists with codes `IN-01` to `IN-07`). This step owns the file; R38, R39, O89 and O90 are added by INT-5. Test command: `task claude:tests`.
  - Commit subject: `chore: the freeze record lists the persisted-document differences against v0.6.8`
- [ ] **Step PD.2:** Pin the persisted-document differences with a lint against the tag
  - Files: `test/lint/test_persisted_vs_tag.py`
  - Covers: C-014, S-015, S-016
  - Details: Read the research file: its "Orchestrator corrections", then section "PERSIST" step 2. Red first (evidence `ev-persisted-lint`): `test_only_the_recorded_removal_is_a_property_removal`, written first with an empty expected set, is red because the diff reports `#/$defs/TrustConfig/properties/sigstore` of `project.json`; adding the recorded row turns it green. Beside it `test_the_run_reaches_all_six_kinds` (the `verdicts:` lines name all six documents), the mutation control (delete one property from a temporary head copy of `config.json` and see the set change) and the missing-tag failure with the `FETCH_TAGS` hint (never a skip). The module builds its baseline in `tmp_path` from `git show` of the tag and a `contract.toml` made from the six matching rows. The docstring says the rotation commit after the tag deletes the file. Test command: `uv run --directory test pytest lint/test_persisted_vs_tag.py -q -p no:cacheprovider --basetemp=../.tmp/pd-basetemp`.
  - Commit subject: `chore: a lint holds the persisted-document differences against v0.6.8 until the tag`

#### SG: WS7: the satellite contract floor and the blocking job

- [ ] **Step SG.1:** Raise the contract-site floor from 6 to 10
  - Files: `taskfiles/satellite.taskfile.yml`, `scripts/tests/test_satellite_contract.py`, `.claude/rules/subsystem-taskfiles.md`
  - Covers: C-015, S-017
  - Details: Start only after MIR.4 is committed and proven. Read the research file: its "Orchestrator corrections" (9, 12), then section "WS7" step 1; O93 binds. Red first: `test_the_taskfile_floor_is_ten` (evidence `ev-satellite-floor`): read `CONTRACT_SITE_FLOOR` with `yaml.safe_load`, assert 10, then judge a nine-site and a ten-site report built with the file's own `_case` helper by the script's `check` function and that value; red because the variable is 6. Then set 10, replace the 6 in the three text places of the taskfile and in the rule line `subsystem-taskfiles.md:76`. The script default `FLOOR = 6` stays (its own tests pin it). Run `task satellite:contract:floor REPORT=<six-site junit>` once as the second check: it exits 0 today and 1 after. Test command: `uv run --project test pytest scripts/tests/test_satellite_contract.py -q --basetemp=.tmp/sg-basetemp`.
  - Commit subject: `chore(satellite): the contract gate floors on 10 distinct ocx spawn sites`
- [ ] **Step SG.2:** Make satellite-verify blocking
  - Files: `.github/workflows/deep-repo.yml`, `test/lint/test_deep_satellite_lockstep_ref.py`, `taskfiles/satellite.taskfile.yml`, `.claude/rules/subsystem-ci.md`, `.claude/rules/subsystem-taskfiles.md`
  - Covers: C-016, S-018
  - Details: Read the research file: its "Orchestrator corrections", then section "WS7" step 2; O83 binds. Red first: `test_both_mirror_jobs_are_blocking` (for each of `_mirror_jobs(workflow)` no `continue-on-error`); red because `satellite-verify` carries it. Then delete the line, rewrite the comment above the job and the one that says "expected red until the mirror re-points", change the header of the taskfile, and make the two rule files say both jobs run in `verify-deep.yml` and block and that the floor is 10. Run `task workflows:lint` and `task claude:tests` once before the commit. The proof that the flip works is a deep run on the pushed branch; it is not part of this step. Test command: `cd test && uv run pytest lint/test_deep_satellite_lockstep_ref.py -q --basetemp=../.tmp/sg-basetemp`.
  - Commit subject: `chore(ci): the satellite-verify job blocks the deep tier like satellite-contract`

### Consumer work orders

The orders are not rows of the Parallelization table and have no pipeline id. The orchestrator runs
them with its own agents beside the pipelines, under the same execution limits. Every order works in a
new git worktree under that repository's `.agents/worktrees/` (setup-ocx excepted, O88), on a local
branch; the worktree is removed when the branch is finished and the branch stays. Nothing is pushed.
A step has the same shape as a pipeline step. Each step reads the section of the research file named
in its Details, and its corrections, first.

#### Order MIR: ocx-mirror (blocks the tag)

- Repository: ocx-mirror. Branch: `hex/interface-freeze-0.7`, cut from its `origin/main` after
  `git fetch origin`. Where: a new worktree under the repository's `.agents/worktrees/`; its main
  checkout holds other work and is never touched. The worktree has its own cargo target directory and
  its own pytest `--basetemp`.
- Setup (done by the orchestrator before MIR.1): the directory `external/ocx` of the worktree receives a
  copy of the working tree of this branch, made the way `task satellite:verify` makes it (`rsync -a
  --delete` with the excludes of `taskfiles/satellite.taskfile.yml`). The directory is an unpopulated
  submodule, so git does not list the copy; no step stages `external/ocx`, and each commit lists its
  paths. Steps MIR.1 to MIR.4 are proven against that copy. The `announce` site needs a `__testing`
  build of ocx (research file, correction 16); the orchestrator hands its path to the steps.
- The mirror's `skipped_existing` branch is left alone (O80).

- [ ] **Step MIR.1:** Read every ocx report through one schema-version check, with wire types apart from persisted types
  - Files: `crates/ocx_mirror_pipeline/src/ocx_cli.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/push.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/inspect.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/announce.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/sign.rs`, `crates/ocx_mirror_pipeline/src/lock_derive.rs`, `crates/ocx_mirror_pipeline/src/python_push.rs`, `crates/ocx_mirror_report/src/run_summary.rs`, `crates/ocx_mirror_test_support/src/lib.rs`, `src/command/package/pipeline/sbom.rs`, `src/command/package/pipeline/push.rs`, `src/command/package/pipeline/push/alias.rs`, their `tests.rs` neighbours, `test/tests/test_mirror_pypi.py`
  - Covers: C-018, S-019
  - Details: Section "WC-MIR" step 1 of the research file. Red first: `ocx_cli::tests::decode_report_refuses_an_unknown_schema_version` (a version 99 error that names 99, the supported 3 and "upgrade ocx-mirror"; red because `decode_report` does not exist) and a version-3 push fixture that yields rolling tags `["1"]` and counts 1, 2, 3 (red because the old names default to empty). The persisted names of `run-summary.json` must not move: the unit and Python tests that pin them pass unmodified. Test command: `cargo test -p ocx_mirror_pipeline ocx_cli::tests` in the worktree, then `cargo test -p ocx_mirror_report` and `cargo test -p ocx_mirror_test_support`, then the root-package filters the worker names for the push and sbom modules.
  - Commit subject: `feat(ocx-cli)!: read ocx 0.7 reports through one schema-version check and refuse an unknown version`
- [ ] **Step MIR.2:** Follow the renamed flags, the removed environment variable and exit 88
  - Files: `crates/ocx_mirror_pipeline/src/ocx_cli/announce.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/index_sign.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/create.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli.rs`, `crates/ocx_mirror_pipeline/src/orchestrator.rs`, `src/command/package/pipeline/cascade.rs`, `src/tracing_init.rs`, `src/main.rs`, their `tests.rs` files, `test/src/signed_index.py`, `docs/reference/cli.md`, `docs/reference/registry-yml.md`, `docs/reference/mirror-yml.md`
  - Covers: C-018, S-021
  - Details: Section "WC-MIR" step 2. Red first: the announce argv case (`--output`, not `--out`), the index sign case (`--expires-in 30d` for `index_expires_in_days: 30`), `ocx_cli::tests::the_ocx_log_variable_never_reaches_a_child`, the create case (`OCX_OFFLINE=maybe` returns an error) and, in the root package, the cascade case (exit 88 reads as unrepaired); each red today as the brief states. Item 5 of the brief (propagate the invalid value) is a reading of one phrase of the inputs; keep it the narrowest. Test commands: `cargo test -p ocx_mirror_pipeline ocx_cli::`, then `cargo test -p ocx_mirror pipeline::cascade`.
  - Commit subject: `fix(ocx-cli)!: spawn ocx 0.7 with --output, --expires-in and OCX_LOG_LEVEL, and read its exit 88`
- [ ] **Step MIR.3:** Read the signed catalog's expiry under its 0.7 key
  - Files: `crates/ocx_mirror_pipeline/src/registry_sync/stage.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/stage/tests.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/index_check/tests/fixture.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/index_check/tests/judgement.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/serve/tests.rs`, `test/tests/test_registry_sync_signed_harness.py`, `test/src/signed_index.py`
  - Covers: C-018, S-020
  - Details: Section "WC-MIR" step 3. Red first: `registry_sync::stage::tests::renewal_is_due_inside_the_window` with its fixture changed to `expires_at`; red because `renewal_due` reads `expires` and never reports due. The unparseable-catalog test stays and must still report due. Test command: `cargo test -p ocx_mirror_pipeline registry_sync::`.
  - Commit subject: `fix(registry-sync): read the catalog expiry under its expires_at key so renewal is due again`
- [ ] **Step MIR.4a:** Keep the mirror's own `--format` flags apart from the root flag that ocx made global
  - Files: `src/main.rs`, `src/command.rs` and its tests file, and a `src/` file only where the root command is built
  - Covers: C-018
  - Details: Found by MIR.4 (O99). Since phase 1 the root `--format` and `--json` of `ocx_console::Format` are clap globals. The mirror flattens that group into its root and also gives seven commands a `--format` flag of their own type under the same clap id, so the built binary panics ("Mismatch between definition and access of `format`") on `registry sync`, `package sync`, `dist sync`, `plan --format json` and others. Red first: the five tests `command::tests::{no_root_flag_changes_nothing, root_format_decides_plan_when_plan_has_none, root_json_reaches_a_defaulted_command_format, root_json_reaches_registry_dist_sign_and_version, version_takes_no_format_flag}` fail today with that panic; add one test that parses, through the same command builder `main` uses, every command that has its own `--format` (with and without the flag, and with the root flag before the subcommand) and reads the parsed value. Change: build the root command in one function that `main` and the tests share and switch the two inherited flags back to root-only there (`mut_arg("format", |a| a.global(false))`, the same for `json`), so the mirror's command line is exactly what it was before; do not rename, add or drop a flag. If clap refuses that, give the report the facts and return `infeasible`. The uncommitted `test/tests/test_ocx_spawn_sites.py` and `Cargo.lock` in the worktree are not yours: leave both as they are and commit neither. Test command: `cargo test -p ocx_mirror --lib command::tests`.
  - Commit subject: `fix(cli): the mirror's own --format flags work again beside the root flag that ocx made global`
- [ ] **Step MIR.4:** Add four contract sites
  - Files: `test/tests/test_ocx_spawn_sites.py`, `docs/reference/environment.md` (only if a leg table names a changed spelling)
  - Covers: C-018
  - Details: Section "WC-MIR" step 4, items 1 and 3 only. Add the cases `inspect`, `index_sign`, `sbom` (pull) and `announce_dry_run`, each marked `@pytest.mark.ocx_contract_site("<id>")` beside the seven that exist, reusing the file's fixtures; each drives the leg the brief names and asserts that leg's own outcome. Red first: write the four cases and see them green with the binary of this worktree; then show each one red once by a mutation that restores the old behaviour of the leg it drives: check out that leg's source file from the branch base (`git checkout origin/main -- <file>`), rebuild, run the case, see it fail on the schema version or the argv, then restore the file (`git checkout HEAD -- <file>`) and rebuild. `git status` must be clean afterwards, and the note names the failure seen for each case. The step does not run the two satellite tasks: the orchestrator runs `task satellite:verify OCX_MIRROR_DIR=<the mirror worktree>` and `task satellite:contract OCX_MIRROR_DIR=<the mirror worktree>` from the main worktree of this repository after the step (they write below `.tmp/` of that worktree and use the shared Docker services), and they must pass and report at least 11 distinct sites; a skipped case is red for a contract site. When this step is committed and its own test command passes, the order reports ready. Test command: `cd test && task -- tests/test_ocx_spawn_sites.py -v` with `OCX_COMMAND` and `OCX_MIRROR_COMMAND` set.
  - Commit subject: `test(contract): drive inspect, index sign, sbom pull and announce --dry-run so the contract check counts eleven sites`
- [ ] **Step MIR.6:** Name the ocx 0.7 flag spellings in comments
  - Files: `crates/ocx_mirror_pipeline/src/registry_sync/serve.rs`, `crates/ocx_mirror_spec/src/registry.rs`, `src/command/package/pipeline/announce.rs`
  - Covers: C-018
  - Details: Left by MIR.2 as outside its file list. The check is the grep pair: `git grep -n -e '--expires-in-days' -e "announce.*--out\b" -- crates src` prints the stale comment lines today (two for `--expires-in-days`, five for `--out` in `announce.rs`) and none after. Comments and doc comments only; write `--expires-in <DURATION>` and `--output`. Read each line: a line that names the mirror's own spec key (`index_expires_in_days`) stays. Test command: `cargo build -p ocx_mirror_pipeline -p ocx_mirror_spec` and the grep.
  - Commit subject: `chore: comments name the --expires-in and --output flags of ocx 0.7`
- [ ] **Step MIR.5:** Move the submodule pin to the head of this branch (after the phase push)
  - Files: `external/ocx` (the gitlink), `Cargo.lock` only if the build says it is stale
  - Covers: C-018
  - Details: Runs after the phase push of this branch, because the pin names the head of this branch as pushed after phase 5; before the push there is no commit for it to name. The owner re-points it after the merge, because the finalize rewrites the commit hashes. Stage the gitlink, run `cargo build --workspace` in the worktree and `task satellite:verify OCX_MIRROR_DIR=<the mirror worktree>` (the `.lock` sub-task compares `Cargo.lock` freshness once the tree equals the pin). Test command: `cargo build --workspace`.
  - Commit subject: `chore(deps): bump external/ocx to the head of the ocx interface freeze branch`
- Done when: MIR.1 to MIR.4, MIR.4a and MIR.6 are committed and their cargo and acceptance commands pass; the two satellite tasks pass against the worktree with at least 11 distinct sites in the integration gate; MIR.5 is done after the push.
- Owner actions: push the mirror branch `hex/interface-freeze-0.7` before or with this branch and open its pull request; re-point `external/ocx` and merge it right after this series merges; after the tag bump the release pins (listed under "after the tag").

#### Order SDK: ocx-sdk-python

- Repository: ocx-sdk-python. Branch: `chore/ocx-0-7-0`, cut from its `origin/main` after `git fetch origin`
  (O97: the checkout exists beside this repository's main checkout and is clean on `main`; clone only if
  the directory is missing). Where: a new worktree under the repository's `.agents/worktrees/`. Tests
  run through `ocx exec -g test --`. The binary under test is the `__testing` build of this branch,
  named by `OCX_SDK_EXE`.
- No closed slug list (O81): `ErrorEnvelope.detail` stays `str | None`.

- [ ] **Step SDK.1:** Vendor the series reports schema and make every parser follow it
  - Files: `tests/fixtures/contract/reports.v1.json`, `tests/fixtures/contract/README.md`, `tests/unit/test_wire_contract.py`, `src/ocx_sdk/_results.py`, `src/ocx_sdk/_client.py` (parse call sites only), `src/ocx_sdk/__init__.py`, `tests/unit/test_results.py`, `tests/fixtures/results/**`, the `docs/` pages that name a renamed key, `docs/reference/compatibility-checklist.md`
  - Covers: C-019, S-022
  - Details: Section "WC-SDK" step 1. Red first: copy the head golden of this repository over the vendored fixture; `test_no_parser_reads_a_key_ocx_never_publishes[AboutInfo]` fails and 38 of 61 mapped structs fail, then the new `test_every_root_schema_version_is_pinned` and a `ValueError` test for a payload with `schema_version` 99. Then add the one root-decode helper, delete `_envelope`, update every renamed struct and the identity triple, map the `items` roots, add `UpdateReport`, re-point `_DEFS`, rewrite the result fixtures. Every new branch needs a test (the coverage gate is 100 percent). Test command: `ocx exec -g test -- uv run --extra dev pytest tests/unit/test_wire_contract.py tests/unit/test_results.py -q`.
  - Commit subject: `feat(results)!: read the ocx 0.7.0 report shapes and refuse a root of another schema_version`
- [ ] **Step SDK.2:** Follow the 0.7.0 exit codes, error document, `--check` verdict, login argv and floors
  - Files: `src/ocx_sdk/_errors.py`, `src/ocx_sdk/_types.py`, `src/ocx_sdk/_client.py`, `src/ocx_sdk/_results.py`, `src/ocx_sdk/_env.py`, `src/ocx_sdk/__init__.py`, `tests/unit/test_errors.py`, `test_types.py`, `test_client.py`, `test_env.py`, `test_public_surface.py`, `test_results.py`, `tests/fixtures/results/partial/error_envelope*.json`, `docs/reference/environment.md`, `docs/reference/command-map.md`, `docs/guide/concepts/errors-and-security.md`, `docs/guide/reproducible-ci.md`, `docs/guide/bootstrap.md`, `docs/guide/hermetic-ci.md`, `docs/guide/quickstart.md`, `docs/guide/vendoring.md`
  - Covers: C-019, S-023
  - Details: Section "WC-SDK" step 2. Red first: the two floor assertions at `0.7.0`, the exit-code table tests (82 `Unsupported`, 88 `PendingWork`, no 83 to 86), `login(probe=False)` asserting `--no-probe`, and `ErrorEnvelope.from_dict` on a version 2 fixture with `retryable`. Then raise the floors, replace the five retired exception classes, make `lock(check_only=True)` raise `PendingWorkError` and `update`/`config update` tolerate 88 through `ok_codes=(0, 88)`, rename `verify` to `probe` (no shim), and replace `OCX_NO_COMPLETIONS` by `OCX_NO_COMPLETION` in the neutralised keys. Test command: `ocx exec -g test -- uv run --extra dev pytest tests/unit/test_errors.py tests/unit/test_types.py tests/unit/test_client.py tests/unit/test_env.py tests/unit/test_public_surface.py tests/unit/test_results.py -q`.
  - Commit subject: `feat(errors)!: map the ocx 0.7.0 exit codes, read error.retryable and raise the floor to 0.7.0`
- [ ] **Step SDK.3:** Prove the contract tier against the locally built binary
  - Files: `tests/contract/test_exit_codes_contract.py`, `tests/contract/test_surface_contract.py`, `tests/contract/test_bootstrap_contract.py` (only to mark rows that need a published release), `tests/contract/test_env_contract.py` (two lines: the `env` report root carries `items`), `tests/acceptance/**` (only where a row names a renamed key or code), `taskfile.yml`, the `docs/` fences that run under `python-contract`, `docs/reference/compatibility-checklist.md`
  - Covers: C-019
  - Details: Section "WC-SDK" step 3. Red first, with SDK.1 and SDK.2 applied: `OCX_SDK_CONTRACT=1 OCX_SDK_EXE=<the __testing build> OCX_TEST_VERSIONS= uv run --extra dev pytest tests/contract -k "not bootstrap" -q` fails on the row `85-unsupported-key-backend` (the member is gone) and on the version row if the build prints another version; the run also proves the harness runs, which `task test:contract` never did with `OCX_SDK_EXE`. Then use `${OCX_TEST_VERSIONS-$pin}` in the taskfile and skip the install pin when `OCX_SDK_EXE` is set, rewrite the exit rows (85 becomes 82; add `lock --check` on a stale lock expecting 88 with empty stdout), walk the typed-call rows and mark the ones that call `bootstrap.ensure` for a published version. Test command: `OCX_SDK_CONTRACT=1 OCX_SDK_EXE=<the __testing build> OCX_TEST_VERSIONS= ocx exec -g test -- uv run --extra dev pytest tests/contract -k "not bootstrap" -q`.
  - Commit subject: `test(contract): drive the contract tier with a local ocx build and pin exit 88`
- Done when: SDK.1 to SDK.3 are committed, the three test commands pass, and the unit tier holds its 100 percent branch coverage.
- Owner actions: push the branch and open its pull request; merge only after the tag exists (its contract job downloads that release); release after the ocx tag.

#### Order BZL: rules_ocx

- Repository: rules_ocx. Branch: `chore/ocx-0-7-0`, cut from its `origin/main` after `git fetch origin`.
  Where: a new worktree under the repository's `.agents/worktrees/`; its main checkout holds many
  uncommitted files and the existing worktree of `hex/bazel-rbe-rules-ocx` is another job's: neither is
  touched. The branch is never mergeable before the tag (O82). Proof is the Starlark unit suites,
  which never start ocx, so every payload is derived from `reports.json` of this repository, not typed.

- [ ] **Step BZL.1:** Read the 0.7.0 report shapes and check schema_version
  - Files: `ocx/private/repo_utils.bzl`, `ocx/private/package.bzl`, `ocx/tests/launcher_test.bzl`
  - Covers: C-020, S-024
  - Details: Section "WC-RULES" step 1. Red first: rewrite the payloads of `_package_report_test_impl` and `_env_entries_test_impl` to the 0.7.0 shape and add `env_wrong_schema_version` and `package_report_old_map`; red because `package_report` demands a map and accepts any version. Derive the payloads with a one-off script that fills the required properties of `InstallsRoot`, `LocatedPathsRoot`, `EnvVarsRoot` and `InspectReportRoot` from `reports.json` and validates them with `jsonschema`; say in the commit body which source was used. Then add `check_schema_version`, make `env_entries` read `items` only, make `package_report` read the array, check the version in `closure_packages`, and print `pinned_identifier` in the install hint. Test command: `bazelisk test //ocx/tests:launcher_tests`.
  - Commit subject: `fix: read the ocx 0.7.0 install, which, env and inspect reports and refuse an unexpected schema_version`
- [ ] **Step BZL.2:** Map exit 88 (pending work) to a hint
  - Files: `ocx/private/repo_utils.bzl`, `ocx/private/project.bzl`, `ocx/tests/launcher_test.bzl`
  - Covers: C-020
  - Details: Section "WC-RULES" step 2. Red first: add 88 to `_DOCUMENTED_SYSEXITS` and `(88, "ocx lock")` to `_HINT_CAUSES`, a new `lock_check_hints_test` (key 88 names `ocx lock`, no key 65) and the guard `retry_88` (a pending verdict is never retried; green from the start, a regression guard); red because the table lacks 88 and `lock_check_hints` does not exist. Then add the 88 row, narrow the 65 row, add `lock_check_hints` and call it from `project.bzl`; leave `_RETRYABLE` and the two closure hints alone. Test command: `bazelisk test //ocx/tests:launcher_tests`.
  - Commit subject: `fix: a pending ocx lock --check (exit 88) is reported with the command that clears it`
- Done when: BZL.1 and BZL.2 are committed and `//ocx/tests:launcher_tests` passes. The pin step is not part of the order.
- Owner actions: after the tag, run the pin step listed under "after the tag"; push the branch, open its pull request and close or rebase the bot's `chore/update-dist` pull request so the pin never lands without the readers; release rules_ocx.

#### Order SML: setup-ocx and www-setup

- [ ] **Step SML.1:** Assert that the debug step never exports the removed OCX_LOG, and drop the removed spelling from the notes (setup-ocx)
  - Repository: setup-ocx. Where: its own checkout, which is clean and on the phase 0 branch `fix/ocx-log-level` (O88); the worker commits there.
  - Files: `tests/setup.test.ts`, `CLAUDE.md`, `.serena/memories/tech_stack.md`, and `dist/` only if the repository's build command changes it
  - Covers: C-021, S-025
  - Details: Section "WC-SMALL" step 1. Red first: a `not.toHaveBeenCalledWith("OCX_LOG", expect.anything())` assertion in the test "exports OCX_LOG_LEVEL=debug when debug mode is enabled"; it is green on the branch, so prove it red by setting `src/setup.ts:49` back to `"OCX_LOG"` for one run and restoring it (`git diff` shows the mutation landed). The prose check: ``git grep -nE 'ocx run' -- CLAUDE.md .serena`` prints two lines today and none after. Reword both notes to "no `ocx exec` wrapper". Then run the repository's build command (`bun scripts/build.ts`); if `dist/` differs from the committed file, commit the rebuilt file in the same commit and say so in the body; never edit it by hand (O88, O95). Test command: `bun test tests/setup.test.ts`.
  - Commit subject: `test: assert the debug step never exports the removed OCX_LOG`
- [ ] **Step SML.2:** Correct the exit code in the lock gate comment (www-setup)
  - Repository: www-setup. Branch: a NEW local branch `chore/ocx-0-7-lock-gate-exit` cut from `origin/chore/ocx-0-7-spellings` after `git fetch origin` (O88). Where: a new worktree under the repository's `.agents/worktrees/`. The pushed branch, its pull request and the local `fix/ocx-exec` are not touched.
  - Files: `.github/workflows/verify.yml`
  - Covers: C-021, S-026
  - Details: Section "WC-SMALL" step 2. The grep is the pair: ``git grep -n 'exits 65 on drift' -- .github/workflows/verify.yml`` prints line 25 today and nothing after. Write "ocx lock --check exits 88 on drift, 78 if absent". Leave `AUDIT-phase-a.md` and the docs-checker fixtures as written. Run `actionlint` through `ocx exec` if the repository's `ocx.toml` declares it; otherwise the grep alone is the check. Test command: ``git grep -n 'exits 65 on drift' -- .github/workflows/verify.yml``.
  - Commit subject: `chore: the lock gate comment names exit 88 for a stale ocx.lock`
- No step for ocx-mirror-sdk: its branch `chore/ocx-0-7-spellings` carries the whole change. The line `ocx install ocx-mirror` in its documentation was wrong before this series; it is reported to the owner and not changed (O87).
- Done when: SML.1 and SML.2 are committed and their commands pass.
- Owner actions: push `fix/ocx-log-level` of setup-ocx, merge it and release a fixed version (move the `v1` tag) before ocx 0.7.0 is the latest release; push the new www-setup branch and merge it with its pull request; merge the ocx-mirror-sdk pull request.

### Integration and review

- [ ] SW, PX, CY, PD and SG merged, each as one merge commit, after the order MIR is ready for SG. Expected
  textual conflicts: none, because the file sets are disjoint; a conflict is a bug of the plan and goes
  back to the orchestrator.
- [ ] INT-5, as one commit per item group below, in this order:
  1. Reader greps. `git grep -n -w -E "OCX_LOG|OCX_NO_COMPLETIONS"` and the removed command spellings show
     only declaring files. A hit in a template-owned file, such as `taskfiles/baseline.taskfile.yml`, is
     reported and never edited.
  2. Every schema golden: `cargo run -q -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json`
     for the 15 kinds the directory holds (`reports`, `errors`, `cli`, `cli-schema`, `metadata`,
     `vendor-manifest`, `execution-record`, `project`, `project-lock`, `patch`, `config`, `config-v2`,
     `patch-v2`, `index`, `surface`). `git status` then shows only changes a pipeline claims: PX.1 moves
     `config`, `config-v2` (description sentences) and `errors` (the slug); SW.2 may move `reports` by
     description text. A golden that moves with no claim stops the step and goes back to the orchestrator.
     Run `python3 -B -I scripts/contract_lane.py lint`: it exits 0 and the two findings files equal their
     `--emit-known` and `--emit-pinned` output.
  3. The slug registry. Edit `crates/ocx_cli/src/exit/detail_rows.txt` to the registry (drop
     `blob_path_relative`, add `managed_path_relative<TAB>ConfigError<TAB>` with the summary of
     `error.rs` in sorted position), then `cargo test -p ocx_cli --lib detail_rows_snapshot_matches_the_registry`
     must pass. The SDK golden follows: `cargo run -p ocx_sdkgen -- --lang rust --out
     crates/ocx_sdkgen/tests/golden/rust`; it moves by the slug member and nothing else. Reference pages:
     `task website:reference:generate`, then `task website:reference:check` and
     `task website:glossary:check`; `reference/configuration.md` and `reference/exit-codes.md` move, every
     other generated page stays. If the slug is regenerated, the errors golden of item 2, the registry,
     the SDK golden and the exit-code page are the four files that move together.
  4. Ledger and versions: `cargo test -p ocx_sdkgen --test compat_gate`. Expected: no stanza (the
     baseline holds neither the old nor the new slug and no report root moves); if the gate prints a
     stanza, paste it and check that it reports no stale or missing row. Check that the errors document is
     still at version 2 and that no report root is past baseline + 1.
  5. Lane inputs: build `test/bin/ocx` on the merged head (`task test:quick`), then `python3 -B -I
     scripts/contract_lane.py samples --bin <path of test/bin/ocx> --emit-known >
     crates/ocx_schema/contract/lane/known-case-findings.json` (61 keys); write `test/CASE_FLOOR` as 87,
     from `grep -c '^\[\[case\]\]' crates/ocx_schema/contract/lane/cases.toml`. Show the ratchet red
     once: delete one usage case in a copy and see `samples` exit 1. Then `task contract:lint` exits 0.
  6. Re-measure SW.3 and SW.1 on the merged head: run `test/lint/test_removed_report_words.py` and
     `test/lint/test_deprecated_spellings.py`. An exemption row is added only for a hit a merged
     pipeline introduced and only with its reason; a hit in new prose is reworded instead.
  7. Decision record rows, text given here: R38 (a managed config refuses a relative path in every path
     key, exit 78, key named; breaking against 0.6.8), R39 (a project trust key expands a leading `~`;
     `~user` and no home fail naming the key; breaking against 0.6.8), O89 (the variant and slug
     `managed_path_relative` replace the unreleased `blob_path_relative`), O90 (the project key is resolved
     by the CLI caller through the public path rule; slug `config_path_unexpandable`), each with a
     changelog row. Check that the record states "ruled by the owner" for R38 and R39 and nothing says
     `proposed`.
  8. `.agents/memory/hex.md`, Pointers, Federation: add one bullet for `ocx-sdk-python`: key
     `ocx-sdk-python`, trunk `main`, remote `ocx-sh/ocx-sdk-python`, grant from ruling 22 of the freeze
     record (2026-12-12, consumer grants), "normal satellite worktrees", branch `hex/interface-freeze-0.7`
     named in the grant. Write the path the way the existing bullets write theirs.
  9. Counts and floors, each from the command named here, run after the merges (O84).
     `test/CONFORMANCE_FLOOR`: 32, unchanged (O102). `test/SKIP_CEILING`: unchanged. `test/SUITE_FLOOR`: raise by the
     acceptance cases PX.1 (new module), PX.3 and CY.3 add, read from `uv run pytest --collect-only -q`.
     `test/LINT_FLOOR`: the count `cd test && uv run pytest lint --collect-only -q` prints after SW, PD and
     SG. `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py`: one new module
     (`test_config_managed_paths.py`), confirmed with `ls test/tests/test_*.py | wc -l`.
     `crates/NEXTEST_FLOOR` and the stale rows of `crates/TEST_TARGET_MAP.toml` (the
     `ocx_package_manager` row is known stale; the `ocx_config` and `ocx_trust` rows change with PX): from
     the Bazel unit lane of the gate, `task bazel:test:unit`, then `python3 -B -I scripts/bazel_test_floor.py
     --bep <file>`; the commit body says the counts come from that run. Fix the four prose lines that name
     the headroom of 10 only if the new floor leaves a different headroom. `Cargo.lock` should not change.
  10. `.claude/artifacts/plan_interface_freeze.md`: advance the Status to the end of phase 5.
- [ ] Integration gate: the seventeen lanes of the phase 4 plan: `task verify:scoped --force`;
  `cargo test -p ocx_test_support --test workspace_structure`; `cargo test -p ocx_schema --test
  golden_schemas`; `cargo test -p ocx_sdkgen --test conformance`; `cargo test -p ocx_config --test
  config_paths`; `task ci:lint` (which holds `task contract:lint`); `task lock:check`; `task
  baseline:check`; `task workflows:lint`; `task secrets`; `task website:test`; `task website:build`;
  `task website:check`; `task claude:tests`; `uv run --project test pytest scripts/tests -q`; `task
  test:rows:check`; `task verify:mark`. `task verify:scoped` and `task ci:lint` stop at their first
  failing step, so a failure leaves the steps behind it unproven: run the remaining steps one by one.
  Then `task satellite:verify OCX_MIRROR_DIR=<the ocx-mirror worktree of the order MIR>`. Note on the
  mirror's base: the mirror branch's submodule pin names the newest main commit of this repository that
  existed when it was cut, so fetch this repository's `origin/main`, compare, and do not blame this branch
  for a break that the base already carries; run the satellite check again after the finalize rebase.
  The checks that must be stated in the report: the errors document stays at version 2, no report root
  passes baseline + 1, `task contract:lint` exits 0 with `known-findings.json` unchanged, the compat gate
  reports no stale or missing row, both SW lints are green on the merged head, the floors of item 9, and
  the result of the satellite check.
- [ ] `/hex-review` over the landed range, one seat per pipeline (SW, PX, CY, PD, SG), one seat for the
  seams (generated files, ledger, floors, lane inputs, the exemption table against the merged head), and
  one seat per consumer order (MIR, SDK, BZL, SML) that reads that repository's branch diff against
  its `origin/main` (against `origin/chore/ocx-0-7-spellings` for www-setup). A security seat on `opus`
  reads the diff under `crates/ocx_config` and `crates/ocx_trust` (the refusal of a relative path, the
  expansion of `~`, a key file a project can now name through the home directory). Every other seat runs
  on `sonnet`.
- [ ] Push the branch to the draft pull request after the phase, once the gate and the review are clean,
  then watch the pull request checks. A red infrastructure job is rerun once. Then MIR.5.
- [ ] Worktrees and branches removed (the consumer branches stay); the parent plan Status advanced.

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Before the push, nothing is on the remote in any repository, so no remote state needs restoring. A
   consumer branch is deleted locally if it is abandoned; its worktree is removed.
3. After a revert, rerun INT-5 items 2 to 9 so the goldens, pages, counts and floors match the code. A
   revert of PX alone also reverts the INT-5 item 3 slug rows.
4. No data rollback exists: the phase changes no state file, report key or released slug. The managed
   path rule and the project trust key change how a value is read; a revert restores the old reading.

## Risks

| Risk | Mitigation |
|------|------------|
| The golden tests, the slug snapshot test, the compat gate and the floors are red on every pipeline head. | Expected: the committed generated files are stale until INT-5. A step proves its own red and green with a locally regenerated file. |
| Three cold builds at once exhaust disk or memory; the mirror and the `__testing` build of ocx are large. | At most three chains at once, consumer orders included; `CARGO_BUILD_JOBS=4`; one target directory per worktree; one shared executable, not one shared target directory. |
| The exemption table of SW.3 is measured before the other pipelines add files. | SW.3 is the last test edit of its chain and INT-5 item 6 re-measures it on the merged head. |
| Refusing a relative `[records] dir` or `[shell] profiles` breaks a managed config that carried one. | The commit subject says so (`!`); the owner ruled it (R38); the message names the key. |
| A trust key written `~/k.pub` in an `ocx.toml` reads the ambient home of whoever runs verify, so one file can name different keys on different hosts. | That is R39 as ruled; PX.4 states it in the page. A host with no home fails with exit 78 naming the key. |
| A bare `ocx_config` error inside an `anyhow` chain may exit 1, not 78. | The acceptance case asserts 78; PX.3 wraps the error in a classified type if it does not. |
| The sigstore stack that the PX.3 acceptance cases need may be missing on the host. | The unit tests are the local proof; CI proves the acceptance cases. |
| SG starts late if MIR is slow, and the floor of 10 is exact when `announce_dry_run` reuses an id. | MIR starts first; MIR.4 uses four new distinct ids, so the count is 11. |
| `satellite-verify` is blocking: any pull request without a same-named mirror branch builds the older mirror against the changed crates, and the nightly on main goes red between the ocx merge and the mirror re-pin. | The owner pushes the mirror branch before or with this branch and merges the mirror right after this series (Owner actions). |
| The mirror's pin in MIR.5 names a commit that finalize rewrites. | The owner re-points it after the merge; Notes says so. |
| The SDK's CI cannot be green before the tag (its contract job bootstraps 0.7.0). | The gate of this plan is the local run of SDK.3 against the built binary; the SDK pull request merges after the tag. |
| The rules_ocx unit suites never start ocx, so a reader fixed against a wrong payload stays green. | The payloads are derived from `reports.json` and validated with `jsonschema`; the real-binary run is by hand after the tag. |
| SW.1 edits assertion messages as well as comments; a crate-split guard admits only comment edits under `test/`. | The guard is not part of `task verify` and is not run (O98); the edits touch no argv element. |
| `update-ocx.mdx:61` says `self update` exits 75 when the hand-off cannot finish; it was not compared with the code. | Listed under "not checked" in Notes. |

## Notes

- Step ids are pipeline-based (SW, PX, CY, PD, SG) and order-based (MIR, SDK, BZL, SML), because the plan
  tool matches a step by its id alone. None of them is an id of an earlier phase (`CLI`, `EDGE`, `ENV`,
  `GATE`, `JA`, `JB`, `JC`, `JD`, `LINT`, `OCI`, `REC`, `TOOL`, `SX`, `CL`, `VAR`, `CHK`, `DOC`, `SF`, `GT`,
  `DW`, `RR`, `XC`, `TW`, `LN`, `RC`, `CV`, `CP`, `RL`, `ST`, `RO` are taken).
- The changelog line of each user-facing change is its commit subject; no step edits `CHANGELOG.md`.
- Not in this plan: CARRY items 1 to 4 are INT-5 items (O84). Item 5 leaves eleven of thirteen entries of
  `known-case-findings.json`: nine leaves whose report root has no `items` array can never get an `empty`
  case under the vendored rule, and `remove` and `index list` need a fixture that is not hermetic. Item 6
  leaves the two `semantic` ledger rows that share a key (`exec`, `package exec`): the gate accepts
  duplicates by design and each row records a different change. Item 7 leaves the 71 `subprocess` call
  sites that pass `--format json` (O85): a conversion would turn each into a blocking check, touch 34
  modules other work edits and cannot be proven here for the signing modules; the runner lacks a `cwd`
  keyword. Item 8 is done. Nine ruff findings in `scripts/` that predate the series stay.
- Not checked: that `satellite-verify` is green on main; that the two new success documents of CY.2 pass the
  sample lint; whether `0.6.8` expanded `~` for `extra_ca_certs` and `records.dir`; whether the differ's
  omission of the `config.json` removal has a cause beyond the `anyOf` wrapper; whether a user-set site
  variable of rules_ocx now exits 78; whether `setup-ocx` has a "dist is current" gate; the exit 75 claim
  of `update-ocx.mdx:61`.
- Open questions: none block execution. The briefs' questions that the rulings answer are closed. Stated
  assumptions: the two "JSON bundle_digest" messages in `test_sign.py` stay (O98); `skipped_existing` stays
  (O80); the SDK holds no slug list (O81); `announce_dry_run` is a new id, so the count is 11.
- What follows this plan (parent plan section 9, not steps here): `/hex-finalize` recomposes the series
  into about 25 commits (drop the `!` from the `package which` fix commit of phase 3; recompose `docs(plan):`
  subjects as `chore:`; keep the launcher blob commit at or after the last commit that touches
  `crates/ocx_shim/` or `crates/ocx_launch/`; keep the `!` on the first CP commit of phase 4 and on the two
  commits of PX); the pull request "the 0.7.0 interface freeze" leaves draft; `verify-deep.yml` and
  `deep-repo.yml` run on the head, with `Satellite Verify (ocx-mirror)` green and the contract check at 10
  sites or more, and the platform files under `test/limits/` are corrected from that deep run; consumer pull
  requests are green against the pull request build; `task release:prepare VERSION=0.7.0` judges the
  series against the v0.6.8 baseline with the ledger; the first commit after the tag is `task
  contract:rotate TAG=v0.7.0`, which also deletes `test/lint/test_persisted_vs_tag.py`.

### Owner actions

Before the tag:

- Push `hex/interface-freeze-0.7` of this repository (draft pull request) after phase 5.
- Push the ocx-mirror branch `hex/interface-freeze-0.7` before or with this branch, and open its pull request.
- After this series merges, re-point `external/ocx` of the ocx-mirror branch to the merged commit and merge it.
- Push `fix/ocx-log-level` of setup-ocx, open its pull request, merge it, release a fixed version and move the `v1` tag before ocx 0.7.0 is the latest release.
- Push the new www-setup branch cut from `chore/ocx-0-7-spellings` and merge it with pull request 46; then bump the six `setup-ocx` pins to the fixed release.
- Merge pull request 8 of ocx-mirror-sdk; delete the superseded local `fix/ocx-exec` branches of www-setup and ocx-mirror-sdk after their pull requests merge.
- Decide the correct command for `docs/getting-started/running-locally.md:12` of ocx-mirror-sdk (the line `ocx install ocx-mirror` was wrong before this series, O87).
- Push the ocx-sdk-python branch `chore/ocx-0-7-0` and open its pull request; merge it only after the tag exists.
- Move the check of `taskfiles/baseline.taskfile.yml` that greps ` cached$` in plain dry-run output to `--format json` in the template repository before this repository pins 0.7.0.
- e2e-index: use `--expires-in` in `scripts/sign-catalog.sh`, `scripts/test_build_index.py` and the README, confirm `--expires-in 0s` for the expired variant (`SIGN_EXPIRES_DAYS=0` in `pages.yml`), repoint `ocx.toml` and `scripts/ocx-sign.pin`, and dispatch `client-e2e.yml` with this branch as the ref.
- Propose the follow-up issue for the direct-subprocess call sites of the acceptance suite (O85) and file the feature-flag follow-up issue when the pull request leaves draft; close issue [#318](https://github.com/ocx-sh/ocx/issues/318).
- Review the persisted-document record that names the `[trust.sigstore]` refusal as a known difference (O86); order a tolerant read with a warning if the refusal is not accepted.

After the tag:

- Cut the 0.7.0 tag and its release assets; run the release steps of parent plan section 9.
- Run `task contract:rotate TAG=v0.7.0` as the first commit after the tag, deleting `test/lint/test_persisted_vs_tag.py` in it.
- rules_ocx: in the worktree of branch `chore/ocx-0-7-0`, run `python3 scripts/bump_ocx.py` (it moves `dist/dist.json`, `DEFAULT_OCX_VERSION` and the setup-ocx pin together), set `MIN_OCX_VERSION` to 0.7.0 and rewrite its message, update the floor assertions of `ocx/tests/manifest_test.bzl`, regenerate `docs/defs.md` and `docs/extensions.md`, update the contract notes of `AGENTS.md`, run `task ci:lint` and `bazelisk test --config=basic //ocx/tests:all`, commit as `feat!: require ocx 0.7.0 and pin it as the default`.
- rules_ocx: push the branch, open its pull request, close or rebase the bot's `chore/update-dist` pull request so the pin never lands without the readers, merge when `verify-basic` is green, and cut the next rules_ocx release.
- ocx-mirror: publish a 0.7.0 canary of merged ocx main, set `[tools].ocx` to it and re-run `ocx lock`; bump the release-group pin, `OCX_CONTAINER_CLI_TAG` and the `setup-ocx` versions; merge the mirror pull request.
- ocx-sdk-python: merge its pull request, then run `task release:prepare` there, review, tag and push to release the next SDK version.
- find_ocx: replace the legacy `entries`/`type` branch by the `items` readers, add the schema-version check, change the `--check` hint code to 88, bump the pin and the dist snapshot.
- e2e-mirror: bump the pins, regenerate the workflows (`generate-workflows.sh --check`), recheck the exit codes and keys of `expect-client.sh` against the new goldens.
- conventions: bump the setup-ocx SHA and version in the setup action, then run `task copier:update`.
- devcontainer-features: refresh the dist manifest, change the `--check` hint code in `hook.sh`, recheck `lock-glibc-only.sh`.
- vscode-ocx (named in the design text, not in the list of this phase): add the schema-version check to the env reader.
