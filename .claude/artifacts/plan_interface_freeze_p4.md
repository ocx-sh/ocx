# Plan: interface freeze, phase 4 (coverage, recapture, the config path rule, rules)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-14
- Next:     none
- Reviewed: bfe2565b88c15fd3853d875214edf253c48061b4
- **Plan:** plan_interface_freeze_p4
- **Parent plan:** plan_interface_freeze (resume after Step: finalized)
- **Active phase:** 4 - Coverage, recapture, the config path rule, rules
- **Step:** /hex-execute → executed in six pipelines, reviewed in two calls over five rounds and approved; pushed to the draft pull request
- **Last update:** 2026-12-14 (planned from the phase 3 head; six pipelines, 22 steps; no step has run)

---

## Overview

**Status:** Draft
**Date:** 2026-12-14
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P4"
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md), [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md)
**Step briefs:** [`research_interface_freeze_p4_steps.md`](./research_interface_freeze_p4_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Close the 0.7.0 interface freeze with the coverage, the corpus, the path rule and the rule text that
the earlier phases left open. After this phase every report leaf has the cases the lint lane asks
for (a usage case always, a hermetic success, `not_found` or `empty` case where one exists) in a
cases table that a new `samples` mode of the lane wrapper runs against the built binary, with its own
shrink-only ratchet and a case floor; the acceptance suite must show a success for every report leaf
or the conformance floor fails; the conformance corpus is recaptured by a script at the frozen
output; the nine coverage carry-overs of the phase 1 to 3 reviews are closed; the pin record is
true (two reason texts no longer call a new command "released", and the owner's rulings on pins K11
to K17 are written down); one rule governs every path in a config file, with one shared schema
definition; and the interface rule, `AGENTS.md` and the catalog state the frozen policy.

After this phase a contributor who deletes a usage case sees `samples` exit 1, a contributor who
writes a reason that calls a new command "released" sees the lane test name it, an operator who
writes `cache_dir = "~/blobs"` in a config file gets the home directory and not `<config dir>/~/blobs`,
and an operator who writes a relative `toolchain_dir` in a config file gets a directory beside that
file instead of exit 78. No CLI grammar changes (R33): no flag, operand or command is renamed, added
or reshaped. The commit subjects carry the changelog lines; the two breaking ones say so. Generated
files, floors and counts are regenerated once, by the integration step INT-4, because no pipeline
owns them.

## Scope

### In Scope

The packages of parent plan section 6 "P4" (G-CASES, RECAPTURE, D7), the three packages the phase 3
carry-over adds (COV-CARRY, PINS) and the owner ruling R37 adds (CFG-PATH), cut into six pipelines
in two waves, plus the integration step INT-4:

- LN: PINS (the two false reason texts and a lane test that refuses "released" for a spelling the
  baseline lacks; the owner's rulings on K11 to K17 written down), then G-CASES (the success floor
  of the conformance hook, the `samples` mode, the cases table and its acceptance module). Covers
  C-001 to C-007; S-001 to S-005.
- RC: RECAPTURE (the capture script with its redaction tests, then the recaptured corpus at the
  frozen output). Covers C-008 to C-010; S-006, S-007.
- CV: COV-CARRY (seven tests in seven steps; items 8 and 9 are established facts, see below).
  Covers C-011 to C-019; S-008 to S-014.
- CP: CFG-PATH (the one path rule: the expanding seam, `toolchain_dir` in the seam, the acceptance
  proof, the shared schema definition, the guides). Covers C-020 to C-025; S-015 to S-020.
- ST: the state-file and launch-record rows of the architecture and file-structure rules (D7 step 3).
  Covers C-028; S-023.
- RO: the rule overlay, `AGENTS.md`, the catalog and the product context (D7 steps 1 and 2), in
  wave 2 behind LN and CP. Covers C-026, C-027; S-021, S-022.
- INT-4: the regeneration, the floors, the two config goldens with the deletion of the two `pin-k11`
  rows, the lane inputs, the checks of COV-CARRY items 8 and 9, and the integration gate.

Already done in earlier phases or established by reading, so no step here:

- `index_list_unknown_package` is already an error document at exit 79 (phase 1); the flip the design
  run asked for is not a step. `ocx index list` with a filter that matches no tag already exits 0
  and is pinned by `test/tests/test_index_list.py`.
- The surface exporter, the lane wrapper `lint`, `vocabulary.toml`, `exemptions.toml`, `known-findings.json`
  and `pinned-findings.json` exist (phase 3); the vendored sample lint already implements the case rule
  (FAM-GATE-08). `scripts/conformance_floor.py`, `test/src/conformance.py` and `test/CONFORMANCE_FLOOR`
  exist; LN.3 extends them.
- COV-CARRY item 8: the wire shape of `ClosureDepOut` follows the package identity rule (`identifier`,
  `pinned_identifier`, `digest`, guarded by `crates/ocx_cli/src/api/data/identity_rows.rs`). No open
  question. Item 9: the nine arms of the 0.6.8 reports baseline that the golden lacks (eight tagged arms
  of `SkippedReason`, one `Reason` arm) all carry a ledger row. INT-4 re-checks both (C-018, C-019).
- The `--registry`, `--tags` and operand pins (K12, K14 to K16) and the `x` alias (K17) are ruled
  accepted (R33, R36): no command file changes.

### Out of Scope

- Every package of phase 5 (SWEEP, the consumer repositories, WS7).
- Any runtime opt-in for experimental commands. The level is a label.
- Any change to the CLI grammar (R33). Every alternative the PINS brief documents (an operand for
  `index sign`, a renamed flag with a hidden alias, an operand for `package test`) is not done.
- A follow-up for `ocx index verify` (filed as
  [ocx-sh/ocx#853](https://github.com/ocx-sh/ocx/issues/853)).
- Fault-injecting registry infrastructure for the transient (75) and authentication (80) causes of
  the `self setup` probe; only the unreachable case (69) is hermetic.
- A change to `ToolchainRoot::resolve` and its containment, ownership and writability checks.
- Path values of the environment and the flags: `OCX_TOOLCHAIN_DIR`, `OCX_BLOB_CACHE_DIR` and
  `--blob-cache-dir` keep their own rules.
- Any edit under `crates/ocx_shim/` or `crates/ocx_launch/` (a change there obliges a launcher re-cut).
- The template-owned `taskfiles/baseline.taskfile.yml`.

## Research

**Research artifacts:**
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md) (naming rule,
rulings, kept deviations),
[`research_interface_freeze_p3_steps.md`](./research_interface_freeze_p3_steps.md) (the phase 3 lane
and its notes),
[`research_interface_freeze_p4_steps.md`](./research_interface_freeze_p4_steps.md) (step briefs, the
cut of CFG-PATH and the orchestrator corrections).

Read-only explorers checked every package against the tree at the phase 3 head. No explorer ran a
build or a test, so every "red today" statement and every line anchor comes from reading or from a
script over the committed files. One probe of the built binary gave the hermetic case set of
G-CASES (usage exits 64 on all 66 leaves; nine leaves succeed offline in an empty home; four reach
`not_found` exit 79 hermetically). The step-brief file opens with the corrections this plan applies:
one owner per shared file, the order inside a pipeline, the step cut of CFG-PATH and the items that
move to INT-4.

## Technical Approach

### Architecture Changes

No new crate. New files:

```tree
scripts/
  capture_conformance.py                        # the corpus capture script (RC.1)
  tests/test_capture_conformance.py             # its redaction tests and the pointer walk (RC.1, RC.2)
crates/
  ocx_schema/contract/lane/cases.toml           # the cases table (LN.5)
  ocx_schema/contract/lane/cases/               # two fixture directories, each with a file (LN.5)
  ocx_schema/contract/lane/known-case-findings.json  # the shrink-only residue, created by INT-4 only
  ocx_schema/contract/conformance/synthetic_index_list_no_match/  # the no-match sibling (RC.2)
  ocx_config/tests/config_paths.rs              # the path rule through the public loader entries only (CP.1, CP.2)
  ocx_util/src/config_path.rs                   # the shared schema marker type ConfigPath (CP.4)
test/
  tests/test_json_cases.py                      # the cases run on the built binary (LN.5)
  tests/test_config_paths.py                    # the path rule through the binary (CP.3)
  CASE_FLOOR                                    # the count of cases, created by INT-4 only
```

**Bazel targets.** `crates/ocx_config/tests/config_paths.rs` is a new Rust test file. Every file under
`crates/<crate>/tests/*.rs` has an explicit `rust_test` target in that crate's `BUILD.bazel` and one
row in `crates/TEST_TARGET_MAP.toml`. No pipeline owns either file, so INT-4 adds the target (copied
from the stanza of an existing integration-test target) and the row in one commit; `bazel:build:drift`
holds the row count equal to the target count. The two new acceptance modules need no target: the
glob of `test/BUILD.bazel` makes one `sh_test` per module. `test_json_cases.py` reads the lane files,
the vendored checks and `scripts/contract_lane.py` through a root `filegroup` that LN.5 adds, and
the `:contract` target of `crates/ocx_schema/BUILD.bazel` gets visibility for `//test`.
`test_config_paths.py` matches the glob `tests/test_config*.py` of the `ocx_config` row of
`test/scoped_rows.toml`; `test_json_cases.py` is added to the `ocx_schema` row by LN.5, which
`task test:rows:check` reads.

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Six pipelines, in two waves: LN, RC, CV, CP and ST in wave 1, RO in wave 2 behind LN and CP. | The file sets are disjoint. RO quotes the pin statuses (LN), the case files (LN) and the config path rule (CP) as they end up, so it cannot start earlier; everything else needs no other pipeline's commits. ST is the one part of D7 that needs none of them. |
| LN is one chain: PINS first, then G-CASES in the order floor, `samples` mode, cases table. | PINS and G-CASES both edit `scripts/tests/test_contract_lane.py` and the lane files. The decision record belongs to LN alone: the edits D7 wanted in it (the two "stated, not made here" lines and a changelog row) move to INT-4, because they say the rule amendments are made. |
| The cases-table residue is a separate shrink-only file read by `samples` (O43), and the case floor is a file owned by INT-4 (O44). | The vendored pin has no case-type scope, so a pin would blind the usage case of the leaf it names; a missing case is a coverage gap whose fix changes no gated golden, which correction 15 of the parent plan allows a ratchet file to hold. The "usage case for every leaf" claim is asserted structurally, not pinned. |
| The success floor reads a per-leaf `conformance_command` property of the acceptance hook (LN.3). | The root floor counts distinct roots and cannot see a leaf. A leaf with no recorded exit-0 document is named by the floor script on a full run. Whether the suite already covers all 63 leaves is measured by INT-4, not assumed. |
| The capture script writes `instance.json` only, refuses an argv without `--offline`, and is never run by a gate (RC.1). | Hand review of `expect.json` stays; a capture from CI would make the corpus follow the code instead of pinning it. The no-match sibling stays synthetic (O45): a captured one would need a seeded local index that is not established as hermetic. |
| One fallible seam does `~` expansion and the join onto the declaring file's directory, for every config path key and for `toolchain_dir` (CP.1, CP.2). | The seam is the one place that already anchors four keys ("all keys anchor in this one seam, or they drift"). `ToolchainRoot::resolve` is not edited: it still refuses a relative value from the environment, a received policy and a managed payload. |
| The shared `ConfigPath` marker type lives in `ocx_util` (CP.4). | `ocx_config` links `ocx_trust`, not the reverse, and the trust types hold two path keys; `ocx_util` is the crate both already link. The step returns `infeasible` if a dependency rule forbids it. |
| CFG-PATH is marked `hard`; no other pipeline is. | It is the only pipeline whose brief leaves a design choice to the step (the failure type, which trust key forms are paths) and it changes a loader read by every command. |
| No pipeline owns a hub or generated file. | The goldens, the SDK golden, the ledger, the slug registry rows, the reference pages, `Cargo.lock`, the floors, the target map, the module list of the gate proofs, the lane ratchet files and the Bazel target of a new Rust test file would conflict in every merge. A step regenerates what its test reads, runs it, then restores the file with `git checkout -- <path>` (it deletes a file that does not exist yet) before it commits. INT-4 regenerates once. |

### Execution limits

- At most 3 chains run at once (disk space). Start CP, LN and ST (ST is one short step), then RC and
  CV as slots free; RO starts as soon as LN and CP have merged.
- Each worktree has its own cargo target directory. Never share one `CARGO_TARGET_DIR` between
  worktrees: a shared directory links the wrong crate.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off (`CARGO_PROFILE_DEV_DEBUG=0`).
- No step runs `task verify`, `task verify:scoped` or a workspace-wide `cargo test`.
- A step that needs a file outside its pipeline's file set returns `infeasible`. No step edits a file
  under `crates/ocx_shim/` or `crates/ocx_launch/`; a step that would need to returns `infeasible`.
- Every step commit has a Conventional Commit subject; the step gives it. A commit written by the plan
  tool as `docs(plan):` is recomposed as `chore:` at finalize.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on the files it edits
  before it commits.
- A cargo test command has one filter before `--`; several filters go after it.
- A new test shares no process-wide state with another test: no shared temporary directory, no static,
  no environment variable it sets. A test that needs a home reads `ocx_env::home_dir()` and never
  changes it; an acceptance case gives its child process a `HOME` of its own.
- A new `pub` item must be reachable from outside its crate and a doc link must not point at a private
  item (`unreachable_pub` and `private_intra_doc_links` are at zero). A new test file carries the licence header.
- Every step runs on the standard model class. The wide steps run at high effort: LN.5, RC.2, CP.1,
  CP.2 and RO.1. The mark `hard` on CP starts its steps at standard-high. A harder model is chosen by
  counter only: the same step failed twice on the standard class.
- Before execution, register the plan: `ln -s ../../artifacts/plan_interface_freeze_p4.md
  .claude/state/plans/plan_interface_freeze_p4.md`. The step commit command looks there.

### Effects on versions and generated documents

INT-4 works from this table. Phase 4 changes no report key, so no report root moves.

| Package | Effect | What INT-4 checks |
|---------|--------|-------------------|
| PINS, G-CASES | Lane files, the decision record and test files only. `cases.toml` and its fixtures are new; `known-case-findings.json` and `test/CASE_FLOOR` are created by INT-4. | `known-findings.json` and `pinned-findings.json` do not move: no pinned rule changes. The lane exits 0. |
| RECAPTURE | Corpus data and one Rust constant. No golden, no wire change. | `cargo test -p ocx_sdkgen --test conformance` green with the new floor of 35. |
| COV-CARRY | Tests only, plus one test-only helper in `crates/ocx_schema/src/cli.rs`. | No generated file moves. |
| CFG-PATH | `config.json` and `config-v2.json` gain a `ConfigPath` definition and a `$ref` on each path key; their description text changes (it feeds `reference/configuration.md` and `reference/config-document.md`). Possibly one error slug (CP.1 records the choice). | The diff of both goldens holds only those changes; no other golden moves. The two `pin-k11` exemption rows are deleted in the same commit. The compat gate asks for no row (the baseline holds no config schema); if it does, INT-4 pastes the stanza. A new slug moves four files, `detail_rows.txt`, the errors golden, the SDK golden and `reference/exit-codes.md`, and the errors document stays at version 2 (an added slug is an addition, not a bump). |
| D7 (ST, RO) | AI configuration only. | `task claude:tests` green. |
| Every root | None moves. | The errors document is still at version 2 and no report root is past baseline + 1. |

### Orchestrator rulings

Rulings win over a brief that says otherwise. The step-brief file records each one in its
corrections block. The rulings and decisions of the phase 1 to 3 plans stay in force: R18 to R31 and
O1 to O42 ([`plan_interface_freeze_p1.md`](./plan_interface_freeze_p1.md),
[`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md),
[`plan_interface_freeze_p3.md`](./plan_interface_freeze_p3.md)), and correction 15 of the parent plan
still binds the lint lane: a finding is fixed in 0.7.0 or pinned with a decision anchor before the
tag. R33 to R37 are owner rulings of 2026-12-14; O43 to O47 are orchestrator decisions open to the
owner's overruling; O48 to O78 are this plan's own and open as well.

**Owner rulings of 2026-12-14**

- **R33 (no CLI grammar change in 0.7.0).** It replaces R32 (`index sign` registry as an operand) and
  the first answers on `self setup --profile`, `package test --identifier`, `package announce --tags`
  and `index sync REGISTRIES`: all stay as they are. The only CLI rename of the release stays
  `login --verify` to `--probe`. Pins K12, K14, K15 and K16 are therefore accepted. No phase 4
  package changes a command file for them. The false reason texts are still corrected: `index sign`
  is new in 0.7.0, its operand is the index directory it signs and the registry is written into the
  signed statement; `package export` and `package import` are experimental, so their grammar may
  still change; `package announce PACKAGE` is required only since 0.7.0.
- **R34 (K13 accepted).** For five of the six commands an opposite command makes no technical sense
  (`package create`, `direnv export`, `config push`, `patch push`, `pull`). The reason text says that,
  not "may follow in 0.7.x". The sixth, `index sign`, gets a follow-up: issue
  [ocx-sh/ocx#853](https://github.com/ocx-sh/ocx/issues/853) asks for `ocx index verify`.
- **R35 (K11).** The owner asked whether one shared path definition can work for `toolchain_dir` and
  `cache_dir`. Answered by R37.
- **R36 (K17 accepted).** The hidden `launcher exec` gets no `x` alias.
- **R37 (one rule for all config paths; replaces pin K11).** In a config file a leading `~` expands
  to the home directory and a relative path resolves against the file that declares it, for every
  config path key; all of them reference one schema definition. `toolchain_dir` then accepts a
  relative value from a config file (its containment checks stay); the keys that did not expand `~`
  gain it. Environment variables and flags keep their own rules. A managed payload has no directory:
  `~` expands there and a value that is still relative stays refused.

**Orchestrator decisions carried from the design run**

- O43: the leaves with no hermetic success, `not_found` or `empty` case are held in the shrink-only
  file `crates/ocx_schema/contract/lane/known-case-findings.json`, read by the `samples` mode of
  `scripts/contract_lane.py`. They are not pinned per leaf.
- O44: the case floor is a file, `test/CASE_FLOOR`, owned by INT-4 like `test/SUITE_FLOOR`.
- O45: the no-match sibling case of the corpus stays synthetic.
- O46: the reason of `package announce PACKAGE` (required only since 0.7.0) is corrected with the
  other false reasons.
- O47: PINS step 2 writes the status of K12 to K17 as ruled on 2026-12-14. K11 is replaced by R37:
  its two exemption rows are deleted by INT-4 in the commit that regenerates the config goldens, and
  its entry in the decision record becomes a pointer that states the rule.

**This plan's own decisions**

- O48: D7 is split. Its step 3 runs as pipeline ST in wave 1; its steps 1 and 2 run as pipeline RO in
  wave 2; its step 4 is an INT-4 item. The rule-overlay pipeline is `RO` and not `RL` because `RL`
  is a pipeline id in two older plan files of the same folder.
- O49: the entries of `[shell.consent] paths` are grant patterns that already expand `~` when they are
  matched and are refused when relative. They are not file paths of a key and stay outside R37.
- O50: the success floor of G-CASES is measured by INT-4 on the merged head. A report leaf with no
  recorded exit-0 document stops INT-4 and goes back to the orchestrator; no exemption list is added.
- O51: `[shell] profiles` is a list of file paths in a config file, so it joins the one config path rule
  and the shared `ConfigPath` definition (R37 says every config path key). `ocx self setup` writes this
  key itself, so CP.3 proves by an acceptance case that setup never writes an expanded or anchored value
  back into the file. If that cannot hold, the key goes on the excuse list of the CP.4 guard with that
  reason, and the commit body and this plan say so. Open to the owner's overruling.
- O52: the redaction case of `ocx config test` (coverage item 3, CV.2) asserts absence only: the success
  output of `config test` prints no URL value at all, and the redactor of `why.rs` is not on its path.
  Its red proof is a mutation that makes the report echo a candidate value. The contract no longer claims
  that the visible host and path stay in the output. Open to the owner's overruling.
- O53: `ocx self setup` against a registry that refuses the connection exits 75, not 69. The first run of
  CV.3 measured it and stopped. 75 is the code of a transient cause and matches the rulings on a connection
  that cannot be established, so CV.3 pins 75 and the contract C-012 says so. The same run saw exit 1 for a
  registry host that does not resolve. That is not a classification gap: the testing override of the probe
  target accepts only a loopback registry and panics on any other host, so the case cannot be driven through
  `self setup`. A host that does not resolve exits 75 on the same client path (`ocx --remote index list` against
  such a host, measured).
- O54: the sample lint flags the two lock hash keys of `ocx status` (`/lock/declaration_hash` and
  `/lock/declaration_hash_expected`) under the digest value rule FAM-VOC-15. Pin K7 of the decision record
  already keeps `LockStatus.declaration_hash`, because it mirrors the `declaration_hash` key of `ocx.lock`, a
  published file. INT-4 adds the two exemption rows under that pin and names the rule in its "Against" line;
  no key is renamed.
- O55: `reference/config-document.md` is hand-written, not generated, and states no path rule, so it does not
  move with the config goldens. The generated pages that move are `reference/configuration.md` and, for the
  new slug, `reference/exit-codes.md`. `test/LINT_FLOOR` follows the count the floor task reads
  (`pytest lint/ -m "not deep"`), not an unfiltered collection.
- O56: the first full run under the success floor (5437 passed, 192 skipped) named 11 of 63 report leaves
  with no observed exit-0 document: `add`, `export`, `import`, `inspect`, `login`, `logout`, `package vendor`,
  `remove`, `self update`, `status` and `vendor`. Cause: the acceptance tests of these commands start the binary
  with their own `subprocess.run` helper (they need a working directory or a private environment), so the
  conformance hook in `test/src/runner.py` never saw their documents. No exemption list is added (O50). INT-4
  gains item 8a: for each of the eleven leaves, the existing helper that runs its `--format json` success path
  hands argv, stdout and exit code to `conformance.observe`, so the document is validated against its report
  root and the leaf is recorded. A document that does not validate is a defect of the product or of the schema
  and goes back to the orchestrator; no test is weakened. The other direct `subprocess.run` calls of the suite
  stay unobserved and are listed for the owner as a follow-up.
- O57: the success floor fails a run only on the default limits profile (`test/`), the Linux full suite.
  A platform profile under `test/limits/` runs the same cases but skips those its host cannot run (the Windows
  profile skips more than two thousand), so a leaf can go unobserved there for a reason that is no defect. On
  such a profile `conformance_floor.py` prints the unobserved leaves and does not fail; the distinct-root floor
  and the findings check stay in force on every profile. `task test:accept:floor` hands the limits directory
  to the script. INT-4 item 8b makes the change, test first.
- O58 (review call 1, amends C-021): the declaring directory is absolute. A config file reached through a
  relative path (`--config c.toml`, a relative `OCX_CONFIG` entry, a relative `OCX_HOME`) declares its paths
  against its absolute directory: the loader joins the current directory onto a relative declaring path before
  the rule runs, and resolves no symlink. `toolchain_dir = "tc"` in `./c.toml` is `<current directory>/tc`.
- O59 (review call 1): a home directory that is not an absolute path is no home. A `~` value is then refused
  with `config_path_unexpandable` (exit 78, the existing unresolvable-home defect) and is never joined onto the
  declaring directory.
- O60 (review call 1): in a managed payload and in a chain layer the trust guard runs before the path rule, so
  a path the guard removes with its warning (`extra_ca_certs`, a Sigstore `trusted_root`, a file-form trust
  key) cannot fail the document.
- O61 (review call 1, amends C-020): `ocx config push` reads the path keys of the file it publishes
  (`extra_ca_certs`, a Sigstore `trusted_root`) through the loader's rule: one function exported by
  `ocx_config`, no second implementation in `ocx_package_manager`.
- O62 (review call 1): the `file://` spelling of a path value follows the rule after the prefix:
  `file://~/ca.pem` names the home path and `file://ca.pem` a path beside the declaring file. A test pins both.
- O63 (review call 1, amends C-024): the config path guard reads every Rust source file of `ocx_config` and
  `ocx_trust`, floors the number of files it read, and lives in
  `crates/ocx_test_support/tests/workspace_structure.rs` with its scanner in `ocx_test_support`. `ocx_util`
  exports the `ConfigPath` marker only. The two `config_path_guard` test modules are removed.
- O64 (integration gate): `ocx_trust` exports no `pub fn` whose error type is a type parameter. The gate lane
  `workspace_structure` was red on `try_map_trusted_roots` and `try_map_key_files`
  (`every_utility_error_reaching_the_cli_is_armed`); both are replaced by a form that returns no `Result`
  (mutable access to the path values), and the boundary harness and its exemptions stay untouched.
- O65 (review call 1, amends C-005 to C-007): `scripts/contract_lane.py samples` fails a `success` case whose
  command exits non-zero, because the vendored sample lint has no such rule. The case run works on a copy of
  the fixture project, so the committed fixture stays untouched. The inner lints run under the interpreter that
  runs the wrapper. A crash of the `samples` branch exits 2, never 1. `test_json_cases.py` asserts that the
  number of cases run equals the number in `cases.toml`.
- O66 (review call 1, amends C-008): `scripts/capture_conformance.py` publishes atomically. Every selected case
  is captured into a staging directory and the corpus is replaced only when all of them succeeded. A case the
  script cannot reproduce is marked so in its table and skipped by a default run. A captured exit code that
  differs from the committed `expect.json` fails the run.
- O67 (integration gate): two more reds fixed in the same pass. The secret scan flagged the placeholder
  project key of the redaction test in `scripts/tests/test_capture_conformance.py`: a path row in
  `.gitleaks.toml`, as the file's header prescribes. The smoke coverage lint lost `remove` when its smoke case
  moved to a helper call: the case invokes the verb in a form the lint reads.
- O68 (review call 1, kept as decided and reported to the owner): `test/CONFORMANCE_FLOOR` stays 32, since the
  per-leaf floor is the stronger check on the default profile; `crates/NEXTEST_FLOOR` is not measured in this
  phase; an unexpandable config-file `toolchain_dir` now reports the slug `config_path_unexpandable` (exit 78
  unchanged); a relative `records.dir` or `[shell] profiles` entry in a managed payload still resolves against
  the current directory (an owner question before the tag); the cases of `test_config_paths.py` skip on
  Windows, so the platform skip ceilings follow at the deep run.
- O69 (review call 1, round 2; amends O58): the absolute declaring directory comes from
  `std::path::absolute`, which resolves no symlink, keeps a `..` component on Unix and resolves `..` lexically
  on Windows. So a relative `toolchain_dir` in a config file reached through a path with `..`
  (`--config ../c.toml`) is refused on Unix by the toolchain root's parent-component check (exit 78) and
  accepted on Windows. The difference stands for 0.7.0 and the doc comment of the function states it: accepting
  the Unix case later is an addition, while a lexical normalisation chosen now would be frozen.
- O70 (round 2; amends O65): the number `samples` prints as `cases run` counts the cases the loop executed, so
  the equality the acceptance test asserts fails on a loop that stops or skips. A case without `cwd` runs in a
  fresh empty directory, as the vendored lint runs it.
- O71 (round 2; amends O66): the capture script publishes in two phases: every instance is written to a
  temporary file beside its target, and only when all were written is each moved onto its target. An I/O error
  ends the run with exit 1 and leaves no temporary file. A failure between two moves can still leave a mixed
  corpus; the script's docstring says so, and `git checkout` restores it. The exit code check reads the
  committed `expect.json` when the output directory holds none.
- O72 (round 2): `ocx config push` has one test per path key that drives the payload preparation with a `~`
  value, and the error for an unresolvable `trusted_root` names its authority table.
- O73 (execution, this host): the acceptance run's temporary directory `~/.cache/ocx-test-tmp` is shared by
  every worktree on the host, and it was deleted twice during this phase's gates (registry data lost mid-run
  in the first gate; `mktemp` failed after a green acceptance run in the second). What deleted it is not
  identified: no repository script removes it, and a third gate that recorded the directory's birth time
  after each lane saw no deletion. The gate runner of this plan sets `TEST_TMPDIR` to a directory of its own.
  No repository file changes for it.
- O74 (round 3, amends O70): the loop counter of `collect_samples` stays. It differs from the table length
  only when the loop skips a case, so the test that owns it stubs every case to return normally and compares
  the printed count with the number of calls the stub recorded and with the rows of the table. A test that
  asserts an absent line after a crash is removed. Replacing the counter by the table length, with no skip in
  the loop, is an equivalent change that no test can see.
- O75 (round 3, amends O71): a failed publish of the capture script leaves no trace of its own. A failure
  while moving removes every temporary file not yet moved. A failure while staging also removes each case
  directory that the run created. The cleanup ignores an I/O error of its own, so the reported error is the
  first one. The tests that need a directory the user cannot write to are skipped on Windows and for root.
- O76 (convergence, amends C-024): a trust policy key reference stays a plain string in both config schemas,
  because it is a path only in its file form. The loader applies the path rule to that form. The schema test
  pins the plain string, and the guard lists the field by name with that reason.
- O77 (convergence, amends C-028): `subsystem-file-structure.md` names the pause file, the chain pointer and
  the host capability record as three clauses of one sentence in its state paragraph, in the prose style of
  that file, not as three rows. No test reads the prose of a rule file.
- O78 (second review call, amends O75): an output directory that the capture run itself created stays,
  empty, after a failed staging. Only case directories are removed, and the docstring says so.

## Component Contracts

- **C-001** Corrected reasons. No exemption or pin reason in `crates/ocx_schema/contract/lane/exemptions.toml` calls "released" a command or flag that the 0.6.8 baseline (`crates/ocx_schema/contract/baseline/cli.json`) lacks. The `index sign --registry` reason says the command is new in 0.7.0, that its operand is the index directory it signs and that the registry is written into the signed statement. The `package export` and `package import` reasons say both commands are new in 0.7.0 and experimental, so their grammar may still change. The `package announce PACKAGE` reason says the operand is required only since 0.7.0. The decision record says the same in K12 and K13.
- **C-002** Lane test against a false "released". `test_a_reason_that_says_released_names_a_spelling_the_baseline_has` reads every exemption pointer and pin scope that is a command path, and for each whose reason holds the word "released" asserts that the command (and, for a flag pointer, the flag) is in the baseline. A planted reason for an absent command is flagged and one for `patch publish --registry` is not. The walk visits every node under `root.commands` of the baseline, groups included and the root excluded, which gives 80 commands at the head (counted with a recursive walk over `commands`; 70 of them are leaves). It asserts that it read at least 75, the measured 80 less a margin of 5, so a reader that read nothing cannot pass and one that stops early is caught.
- **C-003** Pin statuses. K12, K14, K15, K16 and K17 read `Status: ruled by the owner on 2026-12-14.` (R33, R36). K13 reads the same (R34) and its reasons say that for `package create`, `direnv export`, `config push`, `patch push` and `pull` an opposite command makes no technical sense, while `index sign` names the follow-up issue 853; no K13 reason says "may follow in 0.7.x". K11 is a pointer that states R37 in two sentences and carries the ruled marker; no section of K11 to K17 holds the word `proposed`. The header comments of `exemptions.toml` and `vocabulary.toml` say "ruled by the owner". No file under `crates/ocx_cli/src/command/` changes (R33). The lane still exits 0 and `pinned-findings.json` does not move.
- **C-004** Success floor. The acceptance hook records a `conformance_command` property for every `--format json` document it validates as a report at exit 0. On a full run (at least `SUITE_FLOOR` cases) `scripts/conformance_floor.py` exits 1 and names each report leaf of `cli.json` (63 at the head) that has no recorded command; a partial run stays unfloored; a golden that yields no leaves is an error, so a reader that stopped cannot pass. The leaf check fails a run on the default limits profile only; on a platform profile of `test/limits/` it prints the unobserved leaves and passes (O57).
- **C-005** Samples mode. `python3 -B -I scripts/contract_lane.py samples --bin <absolute path>` runs the self-test of the vendored sample lint once, then the lint over `cases.toml` and the surface file with the lane vocabulary and exemptions. It exits 1 when a finding is not in `known-case-findings.json` and when a listed finding is no longer produced (both printed), 0 when the sets are equal, and 2 when the script crashes, prints no findings document or the known file is missing or malformed. `--emit-known` writes the current set. The ratchet key is the finding's rule, tool, file and place, never its message.
- **C-006** Cases table. `crates/ocx_schema/contract/lane/cases.toml` holds a `usage` case (`--format json --offline <path> --not-a-flag`) for every leaf the case rule reads (66 at the head: the 63 report leaves and the three stream leaves), a `success` case for each hermetic leaf the probe found, a `not_found` case for `index list`, `config test`, `package receipt` and `remove` (the last in the project fixture), and an `empty` case for `clean`, `index catalog` and `lock`. Every other leaf's missing case sits in `known-case-findings.json`, and no `[[pin]]` is added for it. `test/CASE_FLOOR` holds the number of `[[case]]` entries, and the module fails when the table holds fewer.
- **C-007** Cases run in the acceptance suite. `test/tests/test_json_cases.py` asserts that the set of usage cases equals the leaves the case rule reads, that the count it ran equals the count in the file and meets the floor, and that `samples` on the built binary exits 0. The module is reached by the scoped-rows table and reads its inputs through Bazel `module_data`; `task test:rows:check` is green.
- **C-008** Capture script. `scripts/capture_conformance.py` runs a `--features ocx/__testing` binary given with `--ocx` in an empty `OCX_HOME` with `--offline` and `--format json`, and refuses an argv without `--offline` with a usage error. It rewrites the run's temporary home to the conformance home and the temporary project to `/work/project`, redacts clock values and the project key by pointer to fixed values, and writes `instance.json` only, never `expect.json`. Two runs in two temporary directories give identical bytes. Its table names every committed `captured_*` case (at least 25). It states in its docstring that it is run by hand and never from CI or a gate.
- **C-009** Pointer guard. `test_every_expect_pointer_names_a_property_of_its_root_schema` walks every `fields` and `absent` pointer of the corpus through `reports.json` or `errors.json` (resolving `$ref`) and asserts it names a property; it reads at least 7 pointers and goes red on a corpus whose `absent` pointer names a renamed key.
- **C-010** Recaptured corpus. After the recapture the 25 captured instances match the frozen output: `captured_version` and `captured_version_verbose` carry `contract.errors` 2 and every `contract.reports` entry equal to its root constant in `reports.json`; `synthetic_report_then_fail` expects exit 88 with outcome `failed_with_report`; a synthetic `Tags` case `synthetic_index_list_no_match` has exit 0 and one `items` row with `tags` empty; the `CASE_FLOOR` constant of `crates/ocx_sdkgen/tests/conformance.rs` is 35; the README names the script, the redactions and the exit-88 row. `cargo test -p ocx_sdkgen --test conformance` is green. The diff of the recapture moves only `contract.errors`, redacted clock values and the project key; anything else is explained in the commit body.
- **C-011** Bare help (carry-over 1). A bare `ocx help` prints the tagged tree: `test_bare_help_prints_top_level` asserts `[env: OCX_` is in its output, and goes red when the bare-help branch of `plugin_dispatch.rs` prints the untagged tree.
- **C-012** Failing probe through `self setup` (carry-over 2). With the registry refusing the connection (`__OCX_TESTING_SELF_IMAGE` on a closed loopback port) `ocx self setup` exits 75, writes no shim and leaves the profile untouched. A refused connection is a transient cause: a retry can succeed, as the rulings on the two exit code issues say for every connection that cannot be established. The first run of this step measured 75; the plan had assumed 69 (O53). The unavailable (69) and authentication (80) causes are not hermetic and are out of scope.
- **C-013** Nested query (carry-over 3). The success output of `ocx config test` prints no URL value at all: it reports key names, registry and mirror host keys, plain-HTTP hosts and the patches and managed tiers, never a value of the candidate's `[custom]` or `[facts]` tables, and the redactor of `crates/ocx_config/src/why.rs` is not on its path (`config_test.rs` does not call it). A candidate whose URL holds a URL in a query value, with a credential in the nested part, therefore prints neither the credential, nor the nested host, nor the outer host, in plain and `--format json` output. The case asserts absence only; no claim says that a host or a path stays visible.
- **C-014** Unreadable chain pointer (carry-over 4). A chain pointer that exists and cannot be read is `ChainUnusable::PointerUnreadable` from `read_pointer` and `read_chain`, never absent; the test skips its assertion when the process can read a mode 000 file (root) and restores the mode before it can panic.
- **C-015** Attestation mode (carry-over 5). `ocx package verify` in attestation mode with a project policy that misspells `builder` as `buider` prints the unknown-key notice once, the control with the right spelling prints none and exits 65 (`builder_mismatch`), and the typo run exits 0 because the typo dropped the pin.
- **C-016** Process-wide set (carry-over 6). `warn_unknown_trust_keys` records its notice in the process-wide set `SEEN`: after two calls with a path unique to the test, `SEEN` holds the one line. The test asserts `contains`, never a count.
- **C-017** `CONFIG_KEYS` command lists (carry-over 7). Every command a row of the `CONFIG_KEYS` table names exists in the command tree and declares the flag; a synthetic row naming `patch pubish` is reported. The row count assertion of the neighbouring test is unchanged.
- **C-018** `ClosureDepOut` wire shape (carry-over 8). The closure dependency row writes `identifier`, `pinned_identifier` and `digest` with `pinned_identifier` equal to `identifier` joined to `digest`, as the shared identity rule says; the existing guard in `identity_rows.rs` covers it. No shape changes.
- **C-019** Baseline arms (carry-over 9). Every root and definition of the 0.6.8 reports baseline that the current golden lacks has a ledger row: the eight tagged arms of `SkippedReason` and `Reason/oneOf/2`, and the definitions `BlobSummary`, `ListingSummary`, `SkippedReason` and `SourceReport`. No row is missing and no row is stale.
- **C-020** One path rule in a config file. In a config file, for `blobs.cache_dir`, every entry of `blobs.dirs`, `records.dir`, `extra_ca_certs`, a Sigstore `trusted_root`, each trust policy key reference that is a file path and every entry of `[shell] profiles` (O51), a leading `~` component expands to the home directory and a value that is still relative resolves against the directory of the file that declares it. A `~` in a later component is a literal name; an absolute path is left alone. One seam does both, for every tier that has a file; a managed payload expands `~` and still refuses a relative value. `ocx self setup` writes `[shell] profiles` itself, from its `--profile` and `--no-profile` flags only, and never writes an expanded or anchored value back into the file: a file that holds `profiles = ["~/p"]` still holds exactly that after a setup run that writes another key. If that cannot hold, `profiles` goes on the excuse list of the guard of C-024 with that reason and the commit body says so.
- **C-021** `toolchain_dir` from a config file. A relative `toolchain_dir` in a config file resolves against that file's directory and then faces the unchanged containment, ownership and writability checks, so a value that resolves into a refused location is refused with the existing error. A leading `~` expands before the checks. `ToolchainRoot::resolve` is not edited. Proof: the resolved value is read through the public loader in `crates/ocx_config/tests/config_paths.rs`; the containment checks need the private anchors of `ToolchainRoot`, so their control sits in the unit-test module of `crates/ocx_config/src/lib.rs`.
- **C-022** What stays refused. A relative `OCX_TOOLCHAIN_DIR` exits 78 with slug `toolchain_dir_relative`; a relative `toolchain_dir` in a received policy and in a managed payload is still refused. `OCX_BLOB_CACHE_DIR` and `--blob-cache-dir` keep resolving against the current directory. Proof: the controls on a received policy and on a managed payload need private seams (`resolve_received`, the managed payload path of the loader), so they sit in the unit-test modules of `crates/ocx_config/src/lib.rs` and `loader.rs`; the environment tier has its control in `lib.rs` and the binary case of CP.3.
- **C-023** Values that cannot expand. `~user` in any of those keys, and a `~` with no resolvable home, is a configuration error, exit 78, that names the key and the file. The step records whether it reuses a loader error or adds a slug. Proof: `~user` runs through the public loader in `config_paths.rs`; a missing home needs a home seam that the public entries do not offer, so that case sits in the unit-test module of `loader.rs`.
- **C-024** Shared definition. In `config.json` and `config-v2.json` every path key of C-020 (the items of the list keys included) and `toolchain_dir` references one `$defs/ConfigPath` (type string, a description that states the two rules). No Rust field type changes. A guard finds every config field whose Rust type is a path or a list of paths and demands that it references the definition or sits on an explicit excuse list with a reason; the type cannot be read from the schema (a `PathBuf` renders as a bare string), so the guard reads the field declarations of the config source files. The guard reads only `pub` fields of structs whose derive list names `JsonSchema`, and skips a field that carries `#[serde(skip)]` or `#[schemars(skip)]`; fields of error types and private fields are outside it, because they are not config keys. Each crate's guard reads its own source files, so no crate reads another crate's sources. With the goldens regenerated, the lane reports no FAM-VOC-20 finding for these keys and the two `pin-k11` rows are the only stale rows, which INT-4 deletes.
- **C-025** Guides. `guides/project-toolchain.mdx` states the one rule, says the refusal of a relative value applies to `OCX_TOOLCHAIN_DIR` (and to a received policy and a managed payload), and no longer lists "a relative value, tested after `~` expansion" as a refusal of the config key. The other listed pages agree or link to it.
- **C-026** Rule overlay. `.claude/rules/subsystem-interface-contract.md` has a section "Naming rule" with one row per R1 to R12, a table with one row per pin K1 to K17, P1 to P9 and C8 (K11 to K17 carry the statuses LN.2 wrote), every cited anchor of the freeze decision record resolves to a heading (at least 27 citations read), all 22 `IC-` ids are present and none renumbered, and no text names `waivers/`. IC-01, IC-04, IC-07, IC-08, IC-09, IC-13, IC-15, IC-19, IC-20, IC-21 and IC-22 are reworded in place; rows that restate a skill rule point at it and keep the OCX lint id. The counterpart table names the script lane (`task contract:lint`, `scripts/contract_lane.py`, its files), the `samples` mode with `cases.toml`, `known-case-findings.json` and `test/CASE_FLOOR`, the `surface` golden, `schema-terms`, a stability change, a removed spelling, a renamed report root and the shared `ConfigPath` definition. The file stays under 200 lines.
- **C-027** AGENTS.md, catalog, product context. `AGENTS.md` no longer says "Even interfaces break pre-1.0" or "One window per release pair"; it states the release line (0.7.0 freezes, 0.7.x adds only, 0.8 fixes only, a stable item breaks next at 1.0), one warning window from 0.7.0 to 1.0.0 with tombstones that persist, the three stability levels, and names `stability.md`. It has at most 200 lines (about 170). `.claude/rules.md` names the naming rule, the pin table, the decision record, `schema-terms` and `stability.md` in the interface-contract row; `product-context.md` Principle 1 says the machine interface is frozen since 0.7.0.
- **C-028** State rows. `arch-principles.md` says pins K1 to K17 and P1 to P9 and mentions exit 88 and the script lane; the launch record tag reads `type` (not `kind`) in `arch-principles.md` and `subsystem-file-structure.md`; `subsystem-file-structure.md` has one row each for the pause file (`state/managed-config/pause.json`, key `pause_ends_at`), the chain pointer (`state/config-chain/current.toml`) and the host capability record keys, each saying it is not an interface and an old-key file is discarded and rebuilt.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A contributor writes "released" in the reason of a lane row for a command that is new in 0.7.0 and runs the lane tests. | `test_a_reason_that_says_released_names_a_spelling_the_baseline_has` fails and names the row. | A row about `patch publish --registry` keeps its word. |
| S-002 | A reader opens pins K11 to K17 in the decision record. | Each reads ruled on 2026-12-14; K11 states the config path rule; K13 gives the technical reason and the follow-up issue. | A pin that says `proposed` fails the pin test. |
| S-003 | CI runs the full acceptance suite and a report leaf has no recorded exit-0 document. | `conformance_floor.py` exits 1 and names the leaf. | A partial run is reported as not floored. |
| S-004 | A contributor deletes the usage case of one leaf from `cases.toml` and runs `test_json_cases.py`. | The usage test fails and names the leaf; `samples` also exits 1 for a finding that is not listed. | Fixing a listed finding without removing it from the known file exits 1 until the entry is removed. |
| S-005 | A contributor adds a `success` case for a leaf and runs the module. | The case runs against the built binary; its leaf leaves the known file via `--emit-known`, and the case floor rises. | A case that exits with the wrong code is a finding. |
| S-006 | A contributor recaptures the corpus with the script. | The instance files differ only by redacted values; a second run gives the same bytes. | An argv without `--offline` exits with a usage error. |
| S-007 | A reader opens the version case of the corpus. | `contract.errors` is 2 and the report roots equal the golden. | A later version bump turns the test red until the case is recaptured. |
| S-008 | A user runs a bare `ocx help`. | The tree shows `[env: OCX_JOBS]` beside `--jobs`. | An untagged tree fails the acceptance case. |
| S-009 | A user runs `ocx config test` on a file whose URL nests another URL with a token in its query. | Neither the token nor the nested host is printed; the report holds no URL value of the candidate. | A future change that makes the report echo a candidate value turns the case red. |
| S-010 | An installer runs `ocx self setup` while the registry refuses the connection. | Exit 75; no shim is written; the profile is unchanged. | A missing tag still exits 79. |
| S-011 | A user misspells `builder` in a project trust policy and runs `ocx package verify` in attestation mode. | One notice on stderr; exit 0 because the pin was dropped. | The correctly spelt file exits 65 and prints no notice. |
| S-012 | A chain pointer exists but its mode is 000. | The loader reports the chain unusable and rebuilds it; it never treats it as absent. | Run as root, the test skips its assertion. |
| S-013 | Two commands of one process load the same project file with a typo. | One notice, once per process. | None. |
| S-014 | A contributor misspells a command in a `CONFIG_KEYS` row. | The schema test names the row. | None. |
| S-015 | An operator writes `[blobs] cache_dir = "~/blobs"` in a config file. | Blobs go to the home directory's `blobs`, not to `<config dir>/~/blobs`. | A `~alice/blobs` value exits 78 and names the key and the file. |
| S-016 | An operator writes a relative `toolchain_dir = "tc"` in a config file. | The toolchain tree renders under `tc` beside that file, if the containment checks pass. | A value that resolves into a refused location is refused as before. |
| S-017 | A CI job sets `OCX_TOOLCHAIN_DIR=rel`. | Exit 78, `toolchain_dir_relative`. | The same relative value in a managed payload is refused. |
| S-018 | A user writes `extra_ca_certs = "~bob/ca.pem"`. | Exit 78 naming the key and the file. | A missing home gives the same exit. |
| S-019 | A schema author reads `config.json`. | One `ConfigPath` definition, referenced by every path key. | The string keys that are not paths stay bare. |
| S-020 | A reader of the toolchain guide looks up where a relative `toolchain_dir` resolves. | The guide states the one rule and says the refusal applies to the environment variable. | None. |
| S-021 | A contributor opens the interface rule to learn why a key is named as it is. | The naming rule and the pin table answer it, each with a link to the record. | A dead anchor fails the anchor test. |
| S-022 | An agent reads the stability tiers in `AGENTS.md`. | It finds the release line, the one window to 1.0.0 and the three levels. | A file over 200 lines fails `task claude:tests`. |
| S-023 | A contributor reads the file-structure rule for a state file. | The pause file, the chain pointer and the host record are listed with their keys. | None. |

## Interface changes

Each change below is observable by a consumer or a contributor. The changelog line of each is the
commit subject, except the lane, the cases table and the corpus, which are `chore:` or `test:` and
carry none. No change touches the CLI grammar.

::::interface-change[A leading ~ in a config path key expands to the home directory]{#ic-config-path-tilde surface=config-toml kind=changed compat=breaking}
| Key | Before | After |
|---|---|---|
| `[blobs] cache_dir`, `[blobs] dirs`, `[records] dir`, `extra_ca_certs`, a Sigstore `trusted_root`, `[shell] profiles` | `~/x` resolved to `<config dir>/~/x` (`profiles`: left as written) | `~/x` resolves to the home directory joined with `x` |
| the same keys with `~alice/x` or with no resolvable home | resolved to `<config dir>/~alice/x` | a configuration error, exit 78, naming the key and the file |

The change is breaking for a config file that has a directory literally named `~` beside it, so the
commit subject says so. `toolchain_dir` already expanded `~`; its change is in the next block.

:::example[A tilde in a cache directory]{#ex-config-path-tilde mode=pseudo shape=config}
```toml
# <home>/.ocx/config.toml
[blobs]
cache_dir = "~/blobs"      # before: <home>/.ocx/~/blobs   after: <home>/blobs
```
:::
::::

:::evidence[A tilde cache directory expands to the home directory]{#ev-config-path-tilde level=contract source=planned result=not-run covers=ic-config-path-tilde step=CP.1}
Test: a_leading_tilde_in_blobs_cache_dir_expands_to_the_home_directory
Step CP.1 writes it in `crates/ocx_config/tests/config_paths.rs`, which drives the public loader entries only, with one sibling per key and the `~user` case; the missing-home case needs a home seam and is written in the unit-test module of `crates/ocx_config/src/loader.rs`; step CP.3 writes `test_a_tilde_cache_dir_in_a_config_file_expands_to_the_home_directory` in `test/tests/test_config_paths.py` for the binary.
:::

::::interface-change[A relative toolchain_dir in a config file resolves against that file]{#ic-config-path-relative-toolchain surface=config-toml kind=changed compat=compatible}
| Source of the value | Before | After |
|---|---|---|
| a config file, relative value | exit 78, `toolchain_dir_relative` | resolved against the file's directory, then the unchanged checks |
| `OCX_TOOLCHAIN_DIR`, relative value | exit 78, `toolchain_dir_relative` | unchanged, exit 78 |
| a received policy or a managed payload, relative value | refused | unchanged, refused |

:::example[A relative toolchain root in a project's config file]{#ex-config-path-relative-toolchain mode=pseudo shape=config}
```toml
# /work/ocx.config.toml, passed with --config
toolchain_dir = "tc"        # before: exit 78   after: /work/tc
```
:::

:::example[A relative root in the environment stays refused]{#ex-config-path-relative-env mode=pseudo shape=cli}
```console
$ OCX_TOOLCHAIN_DIR=tc ocx exec -- true
exit 78, {"error": {"detail": "toolchain_dir_relative"}}
```
:::
::::

:::evidence[A relative toolchain_dir resolves against the declaring file]{#ev-config-path-relative-toolchain level=contract source=planned result=not-run covers=ic-config-path-relative-toolchain step=CP.2}
Test: a_relative_toolchain_dir_in_a_config_file_resolves_against_that_files_directory
Step CP.2 writes it in `crates/ocx_config/tests/config_paths.rs`, which reads the resolved value through the public loader; `a_resolved_toolchain_dir_still_faces_the_containment_checks` needs the private anchors of `ToolchainRoot` and is written in the unit-test module of `crates/ocx_config/src/lib.rs`.
:::

:::evidence[A relative OCX_TOOLCHAIN_DIR is still refused]{#ev-config-path-relative-env level=black-box source=planned result=not-run covers=ic-config-path-relative-toolchain step=CP.3}
Test: test_a_relative_ocx_toolchain_dir_is_still_refused_with_exit_78
Step CP.3 writes it in `test/tests/test_config_paths.py`; the loader-level control `a_relative_value_from_the_environment_tier_is_still_refused` is written by step CP.2 in the unit-test module of `crates/ocx_config/src/lib.rs`, beside the existing `refuses_a_relative_root_from_the_environment_tier_too`.
:::

::::interface-change[Every config path key references one ConfigPath definition]{#ic-config-path-definition surface=schema-golden kind=changed compat=compatible}
| Pointer in `config.json` and `config-v2.json` | Before | After |
|---|---|---|
| `/properties/toolchain_dir`, `/properties/extra_ca_certs`, `/$defs/BlobsConfig/properties/cache_dir`, `/$defs/RecordsOptions/properties/dir`, a Sigstore `trusted_root` | `{"type": "string", "description": ...}` | `{"$ref": "#/$defs/ConfigPath"}` with its own description |
| the items of `/$defs/BlobsConfig/properties/dirs` and `/$defs/ShellConfig/properties/profiles` | `{"type": "array", "items": {"type": "string"}}` | the same array with `items` as `{"$ref": "#/$defs/ConfigPath"}` |

The baseline holds no config schema, so the compat gate reads no change.

:::example[A path key and the shared definition]{#ex-config-path-definition mode=pseudo shape=code}
```json
{"toolchain_dir": {"$ref": "#/$defs/ConfigPath"},
 "$defs": {"ConfigPath": {"type": "string", "description": "<states: a leading ~ expands; a relative value resolves against the declaring file>"}}}
```
:::
::::

:::evidence[One shared definition for every config path key]{#ev-config-path-definition level=contract source=planned result=not-run covers=ic-config-path-definition step=CP.4}
Test: config_path_keys_reference_one_shared_definition
Step CP.4 writes it in `crates/ocx_schema/tests/schema_outputs.rs`; the guard `every_path_valued_config_field_is_listed_or_excused` is written in the unit-test modules of `crates/ocx_config/src/lib.rs` and `crates/ocx_trust/src/lib.rs`, where the field declarations are readable. The guard reads only `pub` fields of structs whose derive list names `JsonSchema`, and skips a field that carries `#[serde(skip)]` or `#[schemars(skip)]`; fields of error types and private fields are outside it, because they are not config keys. Each crate's guard reads its own source files.
:::

::::interface-change[A cases table entry and its acceptance run]{#ic-cases-table surface=contract-lane kind=added compat=compatible}
| File | Part of | Exit of `samples` |
|---|---|---|
| `crates/ocx_schema/contract/lane/cases.toml` | `test/tests/test_json_cases.py` in the acceptance suite | 0 equal to the known file, 1 an unlisted or a gone finding, 2 a crashed script |

:::example[A usage case and a not_found case]{#ex-cases-table mode=pseudo shape=config}
```toml
[[case]]
command = "index list"
type = "usage"
argv = ["--format", "json", "--offline", "index", "list", "--not-a-flag"]

[[case]]
command = "index list"
type = "not_found"
argv = ["--format", "json", "--offline", "index", "list", "nosuch/pkg"]    # exit 79
```
:::
::::

:::evidence[Every JSON-emitting leaf has a usage case]{#ev-cases-table level=black-box source=planned result=not-run covers=ic-cases-table step=LN.5}
Test: test_every_json_leaf_has_a_usage_case
Step LN.5 writes it in `test/tests/test_json_cases.py`; step LN.4 writes `test_samples_fail_on_a_finding_not_listed` and its two siblings in `scripts/tests/test_contract_lane.py`.
:::

::::interface-change[The lane refuses a reason that calls a new command released]{#ic-lane-released-reason surface=contract-lane kind=added compat=compatible}
| Check | Runs in | Fails when |
|---|---|---|
| `test_a_reason_that_says_released_names_a_spelling_the_baseline_has` | `scripts/tests` (the scripts session of `task ci:lint`) | a lane row says "released" for a command or flag the 0.6.8 baseline lacks |

:::example[A lane row with a false reason]{#ex-lane-released-reason mode=pseudo shape=config}
```toml
[[exemption]]
pointer = "index sign --registry"
reason = "... released ..."        # index sign is not in the baseline
# the test names the row and fails
```
:::
::::

:::evidence[A false released is refused]{#ev-lane-released-reason level=contract source=planned result=not-run covers=ic-lane-released-reason step=LN.1}
Test: test_a_reason_that_says_released_names_a_spelling_the_baseline_has
Step LN.1 writes it in `scripts/tests/test_contract_lane.py` with a control for an absent command and one for `patch publish --registry`, and a floor of 75 baseline commands read (80 counted at the head, margin 5).
:::

::::interface-change[A recaptured corpus case at the frozen exit]{#ic-conformance-corpus surface=conformance-corpus kind=changed compat=compatible}
| Case | Before | After |
|---|---|---|
| `synthetic_report_then_fail` | `exit_code` 65 | `exit_code` 88 (a pending `--check` that printed its report) |
| `captured_version` | `contract.errors` 1 | `contract.errors` 2 |

:::example[The expectation of the report-then-fail case]{#ex-conformance-corpus mode=pseudo shape=code}
```json
{"root": "UpdateReport", "exit_code": 88, "outcome": "failed_with_report"}
```
:::
::::

:::evidence[The corpus carries the pending-work exit]{#ev-conformance-corpus level=contract source=planned result=not-run covers=ic-conformance-corpus step=RC.2}
Test: test_the_report_then_fail_case_exits_with_the_pending_work_code
Step RC.2 writes it in `scripts/tests/test_capture_conformance.py`, with `test_the_version_cases_carry_the_current_contract_versions` and `test_a_filter_with_no_match_case_exists`.
:::

:::not-verified{#nv-1}
- No example above has run: every one is a sketch, and each named test is planned, not written. The steps write them.
- No explorer ran a build or a test; every "red today" reason, count and line anchor was read, or computed by a script over the committed files. Several coverage steps of CV are green from the start; their red is a mutation, as the steps say.
- Which trust policy key reference forms are file paths, and whether the failure for `~user` reuses a loader error or adds a slug, are the CP.1 step's decisions by reading the code.
- Whether the acceptance suite already records an exit-0 document for all 63 report leaves is not established; INT-4 measures it.
- Whether the Bazel sandbox resolves the root `filegroup` of LN.5 and whether the tag guard asks for a `HAND_DECLARED_READS` row are not established; CI is the check.
- Windows and macOS behaviour of the new tests (home directory, mode 000 files, `python3 -I`) is proven by the pull request checks only; the unreadable-pointer test is unix-only and skips under root.
- The recapture reconstructs the argv of the 25 captured cases from their instances; a reconstruction is proven only by a run that reproduces the committed bytes apart from the named redactions.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| LN | C-001, C-002, C-003, C-004, C-005, C-006, C-007; S-001, S-002, S-003, S-004, S-005 | `scripts/tests/test_contract_lane.py`, `scripts/contract_lane.py`, `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/lane/vocabulary.toml`, `.claude/artifacts/adr_interface_freeze.md`, `test/src/conformance.py`, `scripts/conformance_floor.py`, `scripts/tests/test_conformance_floor.py`, `.claude/rules/subsystem-tests.md`, `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/empty/ocx.toml`, `crates/ocx_schema/contract/lane/cases/project/ocx.toml`, `crates/ocx_schema/contract/lane/cases/project/ocx.lock`, `test/tests/test_json_cases.py`, `test/scoped_rows.toml`, `test/BUILD.bazel`, `BUILD.bazel`, `crates/ocx_schema/BUILD.bazel`, `scripts/bazel_tag_guard.py` | 1 | — | | merged |
| RC | C-008, C-009, C-010; S-006, S-007 | `scripts/capture_conformance.py`, `scripts/tests/test_capture_conformance.py`, `crates/ocx_schema/contract/conformance`, `crates/ocx_sdkgen/tests/conformance.rs` | 1 | — | | merged |
| CV | C-011, C-012, C-013, C-014, C-015, C-016, C-017, C-018, C-019; S-008, S-009, S-010, S-011, S-012, S-013, S-014 | `test/tests/test_plugin_dispatch.py`, `test/tests/test_config_test.py`, `test/tests/test_self_setup.py`, `test/tests/test_trust_policy.py`, `crates/ocx_config/src/chain_state.rs`, `crates/ocx_project/src/trust_keys.rs`, `crates/ocx_schema/src/cli.rs` | 1 | — | | merged |
| CP | C-020, C-021, C-022, C-023, C-024, C-025; S-015, S-016, S-017, S-018, S-019, S-020 | `crates/ocx_config/tests/config_paths.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_config/src/records.rs`, `crates/ocx_trust/src/instance.rs`, `crates/ocx_trust/src/lib.rs`, `crates/ocx_util/src/config_path.rs`, `crates/ocx_util/src/lib.rs`, `crates/ocx_cli/src/exit/ocx_config.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `test/tests/test_config_paths.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_blob_cache.py`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/export-and-import.mdx`, `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/integration/proxy-and-ca.mdx`, `website/src/content/docs/guides/self-hosted-sigstore.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx` | 1 | — | hard | merged |
| ST | C-028; S-023 | `.claude/rules/arch-principles.md`, `.claude/rules/subsystem-file-structure.md` | 1 | — | | merged |
| RO | C-026, C-027; S-021, S-022 | `.claude/rules/subsystem-interface-contract.md`, `.claude/tests/test_ai_config.py`, `AGENTS.md`, `.claude/rules.md`, `.claude/rules/product-context.md` | 2 | LN, CP | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves of phase 4
    accDescr: LN, RC, CV, CP and ST run in wave 1, at most three at a time. RO runs in wave 2 after LN and CP. All meet at the integration step.
    subgraph W1["Wave 1, at most three chains at once"]
        LN[LN pin record, cases, floor]
        RC[RC capture script, recapture]
        CV[CV coverage carry-overs]
        CP[CP config path rule]
        ST[ST state-file rows]
    end
    subgraph W2["Wave 2"]
        RO[RO rule overlay, AGENTS.md, catalog]
    end
    INT[INT-4 regenerate, floors, gate, review]
    LN --> RO
    CP --> RO
    RC --> INT
    CV --> INT
    ST --> INT
    RO --> INT
```

**Critical path:** LN or CP (5 steps each) then RO (2 steps) is the longest dependent chain, 7 steps.
CV has 7 steps of its own but nothing waits for it. RC has 2 steps and ST 1, so CP, LN and ST start
first, RC and CV fill the slots as chains finish, and RO starts the moment LN and CP have merged.

**Shippable after wave:** 2. Each pipeline lands as one merge; the branch compiles after each merge,
and the golden tests, the lane's `pin-k11` rows, `test_json_cases.py` (it needs the two files INT-4
creates), `bazel:build:nobuild` (it cannot resolve the `CASE_FLOOR` label), the floors and `task contract:lint` with its stale rows stay red until INT-4 regenerates
the generated files and writes the lane inputs.

**Parallelization justification:** The five wave-1 pipelines are file-disjoint, so all five sit in
wave 1; the plan runs at most three at once because of disk space, not file overlap. LN is one chain
because its two packages share `scripts/tests/test_contract_lane.py` and the lane files, and the
decision record belongs to it alone. CV and CP both change `crates/ocx_config`, in different files
(`chain_state.rs` against the loader, `lib.rs` and `shell.rs`). RO is the only dependent: its
pin table copies the statuses of LN and its counterpart rows name the case files of LN and the shared
definition of CP.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p4_steps.md`](./research_interface_freeze_p4_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change. Then
  write the change and see it pass. A test that is green from the start (a coverage step) is proven
  able to go red by the mutation the step names: apply it, run, `git diff` to show it landed, revert.
  A doc-only step has a grep as its test: red before the edit, empty or present after, as the step says.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off. The first cargo step of a worktree
  runs `task git:submodules` before it. Use the worktree's own target directory.
- A step whose test reads a generated file (a golden, the SDK golden, a reference page, a floor, a
  ratchet file) regenerates that file in its worktree, runs the test, and restores it with
  `git checkout -- <path>` before it commits (it deletes a file that does not exist yet). No step
  commits a hub or generated file.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on its files.
- A line number in a section is an anchor at the planning anchor. Search for the named symbol when it moved.
- The generated step brief derives its `Test:` line from the first crate path. The test command in
  the step's Details replaces it.
- Every commit uses the subject the step gives. Add no `Co-Authored-By` trailer.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

Phases 0 to 3 were the contract wave: they landed `PackageIdentity`, the lints, the waiver areas, the
CLI stubs, exit code 88, the compat gate, the stability fields of `cli.json`, the surface golden, the
lint lane and the document sweeps. This plan adds no stub and no contract test of its own: each
pipeline writes its tests inside its steps.

Phase 4 execution starts only after the phase 3 pull request checks are green; the three local commits
that fix the launcher recency step are pushed with them. Before any worktree is cut, one `chore(plan):`
commit on `hex/interface-freeze-0.7` holds this plan and the step-brief file. A worktree cut from an
earlier commit lacks every file a step reads first.

### Pipeline steps

#### LN: PINS, G-CASES: the pin record, the success floor, the samples mode, the cases table

- [ ] **Step LN.1:** Correct the false reason texts and refuse a false "released" in the lane tests
  - Files: `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/exemptions.toml`, `.claude/artifacts/adr_interface_freeze.md`
  - Covers: C-001, C-002, S-001
  - Details: Read the research file: its "Orchestrator corrections", then section "PINS" step 1 and its closing block of rulings. Red first: `test_a_reason_that_says_released_names_a_spelling_the_baseline_has` (evidence `ev-lane-released-reason`), with the planted-row controls and the reader floor of 75 baseline commands (the recursive walk of `root.commands`, root excluded, counts 80 at the head; the floor is that number less a margin of 5); red because the rows of `index sign --registry`, `package export` and `package import` say "released" for commands the baseline lacks. Then rewrite those three reasons and the reason of `package announce PACKAGE` (O46) as the corrections say, rewrite K12 and K13 "Why" in the decision record, and add one changelog row; leave every Status line to LN.2. Check the word rule against all 41 rows before the commit. Test command (it replaces the generated Test line): `uv run --project test pytest scripts/tests/test_contract_lane.py -q -k "released or anchor"`.
  - Commit subject: `chore(contract): the lane reasons no longer call a command that is new in 0.7.0 released`
- [ ] **Step LN.2:** Record the owner rulings on pins K11 to K17
  - Files: `.claude/artifacts/adr_interface_freeze.md`, `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/lane/vocabulary.toml`
  - Covers: C-003, S-002
  - Details: Read the research file: its "Orchestrator corrections" (4 and 3), then section "PINS" step 2 and its closing block of rulings; the alternatives of the brief are not done (R33). Red first: `test_a_ruled_pin_is_not_marked_proposed` (every cited pin K11 to K17 is ruled and `cited_pins` finds all seven) and `test_no_k13_reason_promises_an_inverse_in_0_7_x` (the eight K13 rows name the technical reason or issue 853; none says "0.7.x"); red because all seven sections say `proposed` and the rows promise an inverse. Then write the Status lines, rewrite K11 as a pointer that states R37, rewrite the eight K13 reasons and the two header comments, rename the old proposed-list test, and add a changelog row. The two `pin-k11` exemption rows stay (INT-4 deletes them). Test command: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -k pin`.
  - Commit subject: `chore(contract): the owner rules pins K12 to K17 and replaces K11 by one config path rule`
- [ ] **Step LN.3:** Require an observed success for every report leaf in the conformance floor
  - Files: `test/src/conformance.py`, `scripts/conformance_floor.py`, `scripts/tests/test_conformance_floor.py`, `.claude/rules/subsystem-tests.md`
  - Covers: C-004, S-003
  - Details: Read the research file: its "Orchestrator corrections" (9), then section "G-CASES" step 1. Red first: `test_floor_red_when_a_report_leaf_has_no_success` (a JUnit fixture with the property for 62 of the 63 leaves and at least `SUITE_FLOOR` cases; exit 1, stderr names the leaf) and `test_a_report_at_exit_zero_records_its_command`; both red because the property does not exist. Then add the property to the hook, read it in the floor script, add `--cli-json`, floor the reader on the golden, update the existing green fixtures and the two lines of `subsystem-tests.md`. Test command: `uv run --project test pytest scripts/tests/test_conformance_floor.py -q`.
  - Commit subject: `test(contract): the conformance floor requires an observed success for every report leaf`
- [ ] **Step LN.4:** Add the samples mode to the lane wrapper with its own shrink-only ratchet
  - Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
  - Covers: C-005, S-004
  - Details: Read the research file: its "Orchestrator corrections" (7), then section "G-CASES" step 2. Red first: `test_samples_fail_on_a_finding_not_listed`, `test_samples_fail_on_a_listed_finding_no_longer_produced` and `test_samples_equal_sets_exit_zero` (evidence `ev-cases-table`), with the sample lint replaced by a canned findings document as the `lint` tests do; red because `samples` is not a subcommand (argparse exits 2). Add the test of exit 2 for a crashed script, a document-less output and a missing known file. Then add the subparser, the run of the vendored script through `_script` and `run`, the comparison with `known-case-findings.json` using the printing of `lint`, `--emit-known`, and the docstring. Test command: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -k samples`.
  - Commit subject: `chore(contract): the lane wrapper gains a samples mode over the cases table`
- [ ] **Step LN.5:** Write the cases table, its fixtures and the acceptance module
  - Files: `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/empty/ocx.toml`, `crates/ocx_schema/contract/lane/cases/project/ocx.toml`, `crates/ocx_schema/contract/lane/cases/project/ocx.lock`, `test/tests/test_json_cases.py`, `test/scoped_rows.toml`, `test/BUILD.bazel`, `BUILD.bazel`, `crates/ocx_schema/BUILD.bazel`, `scripts/bazel_tag_guard.py`
  - Covers: C-006, C-007, S-005
  - Details: Read the research file: its "Orchestrator corrections" (6, 7, 9), then section "G-CASES" step 3. Red first: `test_every_json_leaf_has_a_usage_case` (evidence `ev-cases-table`), `test_the_cases_run_clean_against_the_built_binary` and `test_the_case_count_meets_the_floor` in `test/tests/test_json_cases.py`; red because `cases.toml` does not exist. Then write the table (66 usage cases, the hermetic success, `not_found` and `empty` cases, `--offline` throughout), the two fixture directories, the module, the `ocx_schema` row entry, the root `filegroup`, the visibility of `:contract` and the `module_data` entry. The module reads `test/CASE_FLOOR` as `PROJECT_ROOT / "test" / "CASE_FLOOR"`, a path the tag guard derives from the syntax, so the `module_data` entry of `tests/test_json_cases.py` lists `CASE_FLOOR`, the root `filegroup` and `//crates/ocx_schema:contract` (which holds `known-case-findings.json`), the way `test_doc_scripts_publish.py` lists `taskfile.yml`; the file is not added to `:suite_inputs`, because only this module reads it. Add a `HAND_DECLARED_READS` row only if the tag guard asks. Until INT-4 creates `CASE_FLOOR`, that label does not resolve, so `bazel:build:nobuild` stays red on this head. The test reads `known-case-findings.json` and `test/CASE_FLOOR`, so the step creates both locally (`samples --emit-known`, the count of `[[case]]` entries), runs, and deletes both before the commit; the commit body states the count. Run `task test:rows:check` once. Test command: `cd test && uv run pytest tests/test_json_cases.py -q` (it reads the binary `test/bin/ocx`, refreshed by `task test:quick`).
  - Commit subject: `test(contract): every JSON-emitting leaf has a usage case, and the hermetic ones run in the acceptance suite`

#### RC: RECAPTURE: the conformance capture script and the recaptured corpus

- [ ] **Step RC.1:** Add the capture script, its redaction tests and the pointer guard
  - Files: `scripts/capture_conformance.py`, `scripts/tests/test_capture_conformance.py`
  - Covers: C-008, C-009, S-006
  - Details: Read the research file: its "Orchestrator corrections" (8), then section "RECAPTURE" step 1. Red first: `test_an_argv_without_offline_is_refused` (import error today), then `test_a_planted_tmp_home_is_rewritten_to_the_conformance_home`, `test_clock_values_and_project_key_are_redacted_by_pointer`, `test_the_table_names_every_committed_captured_case` (floor 25) and `test_every_expect_pointer_names_a_property_of_its_root_schema` (floor 7, red on a temporary corpus with a renamed `absent` key), each shown red on a planted copy before it is trusted. The runner takes the binary as a parameter and is tested with a fake script that prints a fixed document; no test runs `ocx`. Test command: `uv run --project test pytest scripts/tests/test_capture_conformance.py -q`.
  - Commit subject: `chore(contract): add the conformance corpus capture script and its redaction tests`
- [ ] **Step RC.2:** Recapture the 25 captured cases and fix what is stale
  - Files: `crates/ocx_schema/contract/conformance`, `crates/ocx_sdkgen/tests/conformance.rs`, `scripts/tests/test_capture_conformance.py`
  - Covers: C-010, S-007
  - Details: Read the research file: its "Orchestrator corrections" (8), then section "RECAPTURE" step 2. Red first, in the test file of RC.1: `test_the_version_cases_carry_the_current_contract_versions`, `test_the_report_then_fail_case_exits_with_the_pending_work_code` (evidence `ev-conformance-corpus`) and `test_a_filter_with_no_match_case_exists`; red because the version cases carry 1, the case expects 65 and no sibling exists. Then build the `__testing` binary, run the script once, review every diff by hand (only `contract.errors`, redacted clock values and the project key may move; anything else is explained in the commit body), set the exit to 88, add the synthetic sibling (O45), set the floor constant to 35 and update the README. Test command: `cargo test -p ocx_sdkgen --test conformance`; the pytest file above is the red-first check.
  - Commit subject: `test(contract): recapture the conformance corpus at the frozen output, with the pending-work exit and a no-match listing case`

#### CV: COV-CARRY: the coverage carry-overs of the phase 1 to 3 reviews

- [ ] **Step CV.1:** Pin the tagged tree of a bare help
  - Files: `test/tests/test_plugin_dispatch.py`
  - Covers: C-011, S-008
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 1, first half. The case is green today; add `assert "[env: OCX_" in combined` to `test_bare_help_prints_top_level` and update its docstring. Prove it red by the mutation of the brief (the bare-help branch printing the untagged tree), with `git diff` showing it landed, then revert. Test command: `cd test && uv run pytest tests/test_plugin_dispatch.py -k bare_help_prints_top_level -q`.
  - Commit subject: `test: bare ocx help shows the generated env tags`
- [ ] **Step CV.2:** Pin that `config test` prints no URL value, a URL nested in a query value included
  - Files: `test/tests/test_config_test.py`
  - Covers: C-013, S-009
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 1, second half. Write `test_config_test_never_prints_a_url_nested_in_a_query_value` beside the flat-query case, in plain and `--format json` output; it asserts the absence of the credential, of the nested host and of the outer host, and nothing about what stays visible (decision O52). The success output of `config test` prints no URL value and the redactor of `crates/ocx_config/src/why.rs` is not on its path, so the case is green today and mutating that file leaves it green. Prove it red by a mutation that makes the report echo a candidate value: in `crates/ocx_cli/src/command/config_test.rs`, push the raw candidate text into `report.unknown_keys` after the report is built (apply it in a scratch copy of the file, show with `git diff` that it landed, run, see red, revert; that file is not in the commit). Test command: `cd test && uv run pytest tests/test_config_test.py -k nested_in_a_query_value -q`.
  - Commit subject: `test: ocx config test never prints a URL nested in a query value`
- [ ] **Step CV.3:** Pin the exit code of an unreachable registry in `ocx self setup`
  - Files: `test/tests/test_self_setup.py`
  - Covers: C-012, S-010
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 2. Write `test_setup_refused_connection_exits_75_and_writes_nothing` beside the neighbouring case (exit 75, no shim, profile unchanged). If the observed code is not 75 the step reports it to the orchestrator and does not weaken the assertion. Non-vacuous by the control that the same run against the test registry with a missing repository exits 79. Test command: `cd test && uv run pytest tests/test_self_setup.py -k refused_connection -q`.
  - Commit subject: `test: ocx self setup exits 75 and writes nothing when the registry refuses the connection`
- [ ] **Step CV.4:** Pin the unknown trust-key warning in attestation mode
  - Files: `test/tests/test_trust_policy.py`
  - Covers: C-015, S-011
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 3. Write `test_project_policy_with_a_misspelled_builder_warns_in_attestation_mode` with the signing and attestation setup of its neighbours (one notice, none in the control, control exits 65, typo run exits 0). Prove it red by deleting the `warn_unknown_trust_keys` call in `package_sign_common.rs` (apply, show, run, revert; that file is not in the commit). Test command: `cd test && uv run pytest tests/test_trust_policy.py -k misspelled_builder -q`.
  - Commit subject: `test: a misspelled builder key in a project trust policy warns once in attestation mode`
- [ ] **Step CV.5:** Pin the unreadable chain pointer
  - Files: `crates/ocx_config/src/chain_state.rs`
  - Covers: C-014, S-012
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 4. Write `an_unreadable_pointer_is_unusable_not_absent` (unix only, in the `tests` module, skipped when a mode 000 file is still readable) for `read_pointer` and `read_chain`. Green today; prove it red by changing the mapping of an unreadable pointer to `Ok(None)` (apply, show, run, revert). Test command: `cargo test -p ocx_config an_unreadable_pointer`.
  - Commit subject: `test: a chain pointer that exists and cannot be read is reported unusable, never absent`
- [ ] **Step CV.6:** Pin that the public warning uses the process-wide set
  - Files: `crates/ocx_project/src/trust_keys.rs`
  - Covers: C-016, S-013
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 5. Write `the_public_warning_records_its_notice_in_the_process_wide_set` with a path unique to the test and a `contains` assertion on `SEEN`. Green today; prove it red by passing a fresh set instead of `&SEEN` (apply, show, run, revert). Test command: `cargo test -p ocx_project the_public_warning_records`.
  - Commit subject: `test: the unknown trust-key warning is printed once per process through the shared set`
- [ ] **Step CV.7:** Guard the command list of every `CONFIG_KEYS` row
  - Files: `crates/ocx_schema/src/cli.rs`
  - Covers: C-017, S-014
  - Details: Read the research file: its "Orchestrator corrections", then section "COV-CARRY" step 6. Red first: `a_config_key_row_naming_a_missing_command_is_reported` and `every_config_key_command_exists_and_declares_the_flag`, with a test-only helper `rows_naming_no_declaring_command`; red because the helper does not exist (compile error) and the synthetic row `patch pubish` proves the check can fail. The row count assertion of the neighbour stays at its value. The test helper is private to the test module, so no `pub` item is added. Test command: `cargo test -p ocx_schema config_key_row`.
  - Commit subject: `test: every command a CONFIG_KEYS row names exists and declares the flag`

#### CP: CFG-PATH: one rule and one schema definition for every path in a config file

- [ ] **Step CP.1:** Expand a leading `~` in a config path key, and refuse a value that cannot expand
  - Files: `crates/ocx_config/tests/config_paths.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_trust/src/instance.rs`, `crates/ocx_trust/src/lib.rs`, `crates/ocx_cli/src/exit/ocx_config.rs`
  - Covers: C-020, C-023, S-015, S-018
  - Details: Read the research file: its "Orchestrator corrections" (10, 14), then section "CFG-PATH", its rule, facts and open points, then "Step cut" step 1. The new file `crates/ocx_config/tests/config_paths.rs` is an integration test: it can drive only public entry points (`ConfigLoader::load`, `ConfigLoader::load_and_merge`) and cannot reach a private or `cfg(test)` seam. Tests that need one go into the existing unit-test modules of `crates/ocx_config/src/loader.rs` and `lib.rs`, which are in this file set. Every new test of CP.1 and CP.2, in either place, sits in a module named `config_path_rule`, so one filter runs them all. Red first, in the new file (public loader only): `a_leading_tilde_in_blobs_cache_dir_expands_to_the_home_directory` (evidence `ev-config-path-tilde`) and its siblings for each key, `[shell] profiles` included (O51), and `a_tilde_user_path_is_a_configuration_error_that_names_key_and_file`; in the unit-test module of `loader.rs` (a home seam): `a_missing_home_is_a_configuration_error_that_names_key_and_file`, and the managed-payload controls `a_managed_payload_with_a_relative_path_is_still_refused` and `a_tilde_path_in_a_managed_payload_expands`; red because the seam does not expand and cannot fail. The green controls of the cut stay green. Then make the one seam fallible and expanding, route the Sigstore roots, the trust key paths and `[shell] profiles` through it, map the failure to exit 78 and record in the commit body whether a loader error is reused or a slug is added. `crates/ocx_cli/src/command/self_group/setup.rs` and `crates/ocx_setup/src/shell_config.rs` are read only: record in the commit body that the value `ocx self setup` writes to `profiles` comes from its flags and never from the loaded config (CP.3 proves it by test). Test command: `cargo test -p ocx_config config_path_rule`.
  - Commit subject: `feat(config)!: a leading ~ in a config path key expands to the home directory, and ~user or a missing home is an error`
- [ ] **Step CP.2:** Let `toolchain_dir` join the seam
  - Files: `crates/ocx_config/tests/config_paths.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/lib.rs`
  - Covers: C-021, C-022, S-016, S-017
  - Details: Read the research file: its "Orchestrator corrections" (10, 14), then section "CFG-PATH" step cut step 2. Where each test lives follows what it can reach. In `config_paths.rs` (public loader only; it reads `Config::toolchain_dir()` after `load_and_merge`): `a_relative_toolchain_dir_in_a_config_file_resolves_against_that_files_directory` (evidence `ev-config-path-relative-toolchain`) and `a_tilde_toolchain_dir_in_a_config_file_expands_before_the_checks`. In the unit-test module of `crates/ocx_config/src/lib.rs`, whose tests reach the private anchors and the received policy of `ToolchainRoot`: `a_resolved_toolchain_dir_still_faces_the_containment_checks`, `a_relative_value_from_the_environment_tier_is_still_refused` (beside the existing `refuses_a_relative_root_from_the_environment_tier_too`) and `a_relative_toolchain_dir_in_a_received_policy_is_still_refused`. In the unit-test module of `loader.rs` (next to `managed_payload_toolchain_dir_faces_the_identical_refusal`): `a_managed_payload_with_a_relative_toolchain_dir_is_still_refused`. All sit in a module named `config_path_rule`. The first two are red because a relative value from a config file reaches `ToolchainRoot::resolve` and is refused; the controls are green from the start; prove one red by calling the join from the environment path (apply, show, run, revert). Then add the key to the seam; `ToolchainRoot::resolve` is not edited. Test command: `cargo test -p ocx_config config_path_rule` (one filter, runs the integration and the unit tests of CP.1 and CP.2).
  - Commit subject: `feat(config): a relative toolchain_dir in a config file resolves against that file's directory`
- [ ] **Step CP.3:** Prove the rule through the binary and rewrite the cases that pinned the old behaviour
  - Files: `test/tests/test_config_paths.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_blob_cache.py`
  - Covers: C-020, C-021, C-022, C-023, S-015, S-016, S-017, S-018
  - Details: Read the research file: its "Orchestrator corrections" (14), then section "CFG-PATH" step cut step 3. Red first: build the binary from the branch, run `test_toolchain_render.py` and `test_blob_cache.py`; a case that pinned the relative refusal from a config file or the `<config dir>/~` anchoring goes red and is rewritten to the new rule (an environment-tier case stays). Write the new module: the four cases of the cut, among them `test_a_relative_ocx_toolchain_dir_is_still_refused_with_exit_78` (evidence `ev-config-path-relative-env`); show once, with the binary of the branch point, that the first two are red there. Add the proof of O51 to the same module, `test_self_setup_never_writes_an_expanded_profiles_value_back_into_the_config_file`: with `profiles = ["~/p"]` in the home config and a `HOME` of its own, a setup run that writes another key (`--hook`, modelled on `test_setup_persisted_modify_path_is_honoured_on_a_later_run`) leaves the `profiles` line byte-identical, and the same run proves it wrote the other key (`hook = true` is in the file), so the check cannot pass on a run that wrote nothing. The case is green from the start; prove it red by a mutation in a scratch copy of `crates/ocx_cli/src/command/self_group/setup.rs` (read only for the pipeline, never committed): make `shell_writes` also return the loaded `[shell] profiles` as a `Paths` write, apply, show with `git diff`, run, see red, revert. If it cannot be made green without editing a file outside the file set, the step stops and reports to the orchestrator: `profiles` then goes on the excuse list of the CP.4 guard with that reason, its lines leave the seam in a follow-up commit of CP.1's files, and the commit body and the plan say so. Test command: `cd test && uv run pytest tests/test_config_paths.py tests/test_toolchain_render.py tests/test_blob_cache.py -q`.
  - Commit subject: `test(config): a config file path with ~ or a relative value follows the one rule through the binary`
- [ ] **Step CP.4:** Give every config path key one shared schema definition
  - Files: `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_util/src/config_path.rs`, `crates/ocx_util/src/lib.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_config/src/records.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_trust/src/instance.rs`, `crates/ocx_trust/src/lib.rs`
  - Covers: C-024, S-019
  - Details: Read the research file: its "Orchestrator corrections" (6, 10, 14), then section "CFG-PATH" step cut step 4. Red first: `config_path_keys_reference_one_shared_definition` (evidence `ev-config-path-definition`) in `schema_outputs.rs`, for `config` and `config-v2`, covering `[shell] profiles` and `blobs.dirs` through their `items`; red because the keys are bare strings. The guard `every_path_valued_config_field_is_listed_or_excused` is written as a unit test in `crates/ocx_config/src/lib.rs` and in `crates/ocx_trust/src/lib.rs`, each in a module named `config_path_guard`. It finds every config field by its Rust type, not by its key name (a name pattern such as `*_dir` misses `profiles`): it reads the config source files of its own crate with `include_str!` (`lib.rs`, `blobs.rs`, `records.rs`, `shell.rs`; `instance.rs` and `lib.rs` in `ocx_trust`) and matches every field declaration whose type is `PathBuf`, `Option<PathBuf>`, `Vec<PathBuf>` or `Option<Vec<PathBuf>>`, within this reach: The guard reads only `pub` fields of structs whose derive list names `JsonSchema`, and skips a field that carries `#[serde(skip)]` or `#[schemars(skip)]`; fields of error types and private fields are outside it, because they are not config keys. Each crate's guard reads its own source files, so no crate reads another crate's sources. Each match must carry the `ConfigPath` schema attribute or sit on an explicit excuse list of file, field and reason (`consent` `paths` in `shell.rs` is excused: grant patterns with wildcards, O49). A path held in a `String`, the signer `key` of a trust policy, cannot be found by type; it is named on a second list, and the guard asserts that the named field still exists in the source, so a rename turns it red. The guard floors its reader: at the planning anchor this rule finds 7 fields in `ocx_config` (`BlobsConfig.dirs`, `BlobsConfig.cache_dir`, `Config.toolchain_dir`, `Config.extra_ca_certs`, `RecordsOptions.dir`, `ShellConfig.profiles`, `ShellConsent.paths`) and 1 in `ocx_trust` (`SigstoreInstance.trusted_root`), and the floors stay 7 and 1; `ShellConsent.paths` is the one excused field (O49). It is red first because no field carries the attribute yet; a planted field `pub scratch: Option<PathBuf>` in a copy, planted inside a struct that derives `JsonSchema`, is found and refused. As a second control, the same field planted in a struct that does not derive `JsonSchema` leaves the guard green, which shows the scope rule is what the guard applies. Then add the marker type in `ocx_util`, attach it with a schemars attribute so no field type changes (a list key attaches it to its items), and rewrite the field doc comments to state the one rule. Regenerate the two goldens locally, run the lane and read that only the two `pin-k11` rows are stale, then restore both goldens. Test command: `cargo test -p ocx_schema -p ocx_config -p ocx_trust config_path` (one filter, three packages: it runs the schema test, the guards and the tests of CP.1 and CP.2).
  - Commit subject: `feat(schema): every path key of config.toml and config.v2 references one ConfigPath definition`
- [ ] **Step CP.5:** State the one rule in the guides
  - Files: `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/export-and-import.mdx`, `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/integration/proxy-and-ca.mdx`, `website/src/content/docs/guides/self-hosted-sigstore.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx`
  - Covers: C-025, S-020
  - Details: Read the research file: its "Orchestrator corrections", then section "CFG-PATH" step cut step 5. A doc step has a grep as its test, written before the edit: the refusal-list entry "tested after `~` expansion" is found today and must be gone, and the words "one rule" must be present in the toolchain guide. Edit a page only where a sentence states a path rule the new rule changes. The generated key reference pages are not edited; INT-4 regenerates them. Test command: `rg -n "tested after .~. expansion" website/src/content/docs/guides/project-toolchain.mdx` (prints one line before, nothing after).
  - Commit subject: `docs(config): the guides state the one rule for a path in a config file`

#### ST: D7 step 3: the state-file and launch-record rows

- [ ] **Step ST.1:** Name the frozen state keys and the launch record type in the architecture and file-structure rules
  - Files: `.claude/rules/arch-principles.md`, `.claude/rules/subsystem-file-structure.md`
  - Covers: C-028, S-023
  - Details: Read the research file: its "Orchestrator corrections" (1, 2), then section "D7" step 3. A doc step has a grep as its test: the grep of the brief for `K1-K10` and for the launch record tag written as a kind prints five lines today and nothing after, and `grep -c pause_ends_at .claude/rules/subsystem-file-structure.md` prints 0 today and at least 1 after. Keep each new row to one line. Then run `uv run --directory .claude/tests pytest test_ai_config.py -q` once. Test command: `grep -n 'K1-K10' .claude/rules/arch-principles.md` (one line before, nothing after).
  - Commit subject: `chore: the file-structure and architecture rules name the frozen state keys and the launch record type`

#### RO: D7 steps 1 and 2: the interface rule overlay, AGENTS.md, the catalog and the product context

- [ ] **Step RO.1:** Reshape the interface rule as an overlay, with guard tests
  - Files: `.claude/rules/subsystem-interface-contract.md`, `.claude/tests/test_ai_config.py`
  - Covers: C-026, S-021
  - Details: Read the research file: its "Orchestrator corrections" (5, 11), then section "D7" step 1. Red first: `TestInterfaceContractRule::test_naming_rule_and_pins_are_in_the_rule`, `::test_cited_adr_anchors_resolve` (floor of 27 citations) and `::test_ic_ids_are_all_kept_and_no_dead_waivers`, each shown red once; red because the rule has no naming section, no pin table, no citations and still names `waivers/`. Then write the sections of the brief, copying the pin statuses from the merged decision record, and add the counterpart rows for the case table (`cases.toml`, `known-case-findings.json`, `test/CASE_FLOOR`, the `samples` mode) and for the shared `ConfigPath` definition. Keep the file under 200 lines and renumber nothing. Test command: `uv run --directory .claude/tests pytest test_ai_config.py -k TestInterfaceContractRule -q`.
  - Commit subject: `chore: the interface rule becomes an overlay with the naming rule, the pin table and the lane counterparts`
- [ ] **Step RO.2:** State the frozen policy in AGENTS.md, the catalog and the product context
  - Files: `AGENTS.md`, `.claude/rules.md`, `.claude/rules/product-context.md`, `.claude/tests/test_ai_config.py`
  - Covers: C-027, S-022
  - Details: Read the research file: its "Orchestrator corrections", then section "D7" step 2. Red first: `TestAgentsMd::test_stability_tiers_state_the_freeze`: `AGENTS.md` holds neither "Even interfaces break pre-1.0" nor "One window per release pair" and holds "stability.md", "tombstone" and "1.0.0"; red because lines 21 and 25 hold the old sentences. Then make the five edits of the brief; `AGENTS.md` grows by fewer than 6 lines and stays at most 200. Test command: `uv run --directory .claude/tests pytest test_ai_config.py -k "TestAgentsMd or catalog" -q`.
  - Commit subject: `chore: AGENTS.md states the 0.7.0 release line, the window to 1.0 and the three stability levels`

### Integration and review

- [ ] LN, RC, CV, CP and ST merged, then RO, each as one merge commit. Expected textual conflicts:
  none, because the file sets are disjoint; a conflict is a bug of the plan and goes back to the
  orchestrator.
- [ ] INT-4, as one commit per item group below, in this order:
  1. Reader edits in files whose owners have merged. In `adr_interface_freeze.md` the two places that
     say the `AGENTS.md` section and the IC-04, IC-08 and IC-15 amendments are "stated, not made here"
     say they are made (name the scope of the two RO commits), and one changelog row records it
     (`grep -n -i 'stated, not made here' .claude/artifacts/adr_interface_freeze.md` prints two lines
     before and none after). Grep `pin-k11` and `proposed` in `crates/ocx_schema/contract` and
     `.claude`: only the two rows of item 2 may remain. A hit in a template-owned file, such as
     `taskfiles/baseline.taskfile.yml`, is reported and never edited.
  2. Every schema golden: `cargo run -q -p ocx_schema -- <kind> >
     crates/ocx_schema/tests/golden/<kind>.json` for all 15 kinds the directory holds, `reports`,
     `errors`, `cli`, `cli-schema`, `metadata`, `vendor-manifest`, `execution-record`, `project`,
     `project-lock`, `patch`, `config`, `config-v2`, `patch-v2`, `index` and `surface`. `git status`
     then shows only changes a pipeline claims: CP.4 moves `config` and `config-v2` (the `ConfigPath`
     definition, the `$ref` on each path key and the reworded descriptions) and, if CP.1 added a
     slug, `errors`; nothing else moves. A golden that moves with no claim stops the step and goes
     back to the orchestrator. In the same commit delete the two exemption rows of
     `crates/ocx_schema/contract/lane/exemptions.toml` that cite `pin-k11`, and run
     `python3 -B -I scripts/contract_lane.py lint`: it exits 0, and `known-findings.json` and
     `pinned-findings.json` equal their `--emit-known` and `--emit-pinned` output.
  3. The slug registry, only when CP.1 added a slug. A new slug moves four files together: the registry
     snapshot `crates/ocx_cli/src/exit/detail_rows.txt` (this item), the errors golden (item 2), the SDK
     golden (item 4) and `website/src/content/docs/reference/exit-codes.md` (item 5). Regenerate the
     registry rows (the command in the file's header), then `cargo test -p ocx
     detail_rows_snapshot_matches_the_registry` must pass. Check that the errors document is still at
     version 2 (an added slug is an addition, not a bump) and that the compat gate asks for no version
     move; if it asks, the step stops and goes back to the orchestrator. If CP.1 reused a loader error,
     the snapshot test must pass without a rewrite and no generated file of the four moves; say so in the
     commit body.
  4. The SDK golden, after items 2 and 3: `cargo run -p ocx_sdkgen -- --lang rust --out
     crates/ocx_sdkgen/tests/golden/rust`. Without a new slug it is expected not to move. With one, it
     moves by that slug and nothing else (the slug enum of `types.rs`); read the diff before it is kept.
     Any other move is reported and read before it is kept.
  5. Reference pages: `task website:reference:generate`, then `task website:reference:check` and
     `task website:glossary:check`. `reference/configuration.md` and `reference/config-document.md`
     change (the path key descriptions); if CP.1 added a slug, `reference/exit-codes.md` also gains its
     row; every other generated page stays. Read the pages that now hold the `ConfigPath` rule for
     rendering.
  6. Ledger: run `cargo test -p ocx_sdkgen --test compat_gate`. Expected: no stanza, because the
     baseline holds no config schema and no report root moves; say so in the commit body. If the gate
     prints a stanza, paste it and check that it reports no stale or missing row (`Stale` and `Unacknowledged` violations; the gate has no duplicate check). Check
     that the errors document is still at version 2 and that no report root is past baseline + 1.
  7. The lane inputs and the checks of COV-CARRY items 8 and 9. Build the acceptance binary on the
     merged head (`task test:quick` refreshes `test/bin/ocx`), then write
     `python3 -B -I scripts/contract_lane.py samples --bin <absolute path of test/bin/ocx> --emit-known >
     crates/ocx_schema/contract/lane/known-case-findings.json`. Each residual finding is a leaf with no
     hermetic case (a registry-backed leaf, a stream leaf, an operandless leaf); a finding that is a
     missing usage case stops the step. Write `test/CASE_FLOOR` from
     `grep -c '^\[\[case\]\]' crates/ocx_schema/contract/lane/cases.toml`. Show the ratchet red once:
     delete one usage case in a copy and see `samples` exit 1. Re-check COV-CARRY item 8 (C-018) with
     `cargo test -p ocx identity_rows`: the identity rows live in the unit tests of
     `crates/ocx_cli/src/api/data/identity_rows.rs`, in package `ocx`, and the test that holds the
     `ClosureDepOut` row is `every_identity_row_holds_the_pin_invariant` (it reads at least 30 rows);
     `the_table_covers_every_schema_def_that_carries_an_identifier` runs under the same filter. Re-check
     COV-CARRY item 9 (C-019) with `cargo test -p ocx_sdkgen --test compat_gate the_live`, which runs
     `the_live_goldens_hold_against_the_baseline_and_the_ledger` (every break of the 0.6.8 baseline has a
     ledger row, so none is missing, and no row is stale, because the gate returns a `Stale` violation for
     an entry that matches no finding) and `the_live_ledger_names_every_kept_name_meaning_change`. The gate
     has no violation for a duplicate row, so INT-4 claims stale and missing rows only (two `semantic`
     rows share a key at the head, `exec` and `package exec`, each with its own reason: two meaning
     changes, not a duplicate). Then `task contract:lint` exits 0.
  8. The success floor, measured: run the acceptance suite once on the merged head (`task test:parallel`
     writes `test/results/junit.xml`; the floor script reads it) and read the verdict of
     `python3 scripts/conformance_floor.py --junit test/results/junit.xml`. A report leaf with no
     recorded exit-0 document stops the step and goes back to the orchestrator (O50). Red state of the
     floor script on a fixture that lacks one leaf is the unit test of LN.3; run it.
  8a. Observed success for every report leaf (O56). When item 8 names unobserved leaves, route the JSON
     success path of each through the conformance hook: in the module that already tests the command, the
     helper that starts the binary calls `conformance.observe(args, result.stdout, result.returncode)` for a
     `--format json` run, or the case uses `OcxRunner.json`. Test first: the floor verdict on the run of item 8
     is the red state; after the change, rerun the touched modules, then the suite once, and the floor exits 0.
     A finding the hook now raises on a document is reported, never silenced.
  8b. The leaf check and the platform profiles (O57). `scripts/conformance_floor.py` takes `--limits-dir`;
     when it names a directory other than `test/`, an unobserved leaf is printed and the run passes.
     `task test:accept:floor` passes its `LIMITS_DIR`. Test first in `scripts/tests/test_conformance_floor.py`:
     a full run that lacks one leaf exits 1 with no limits directory and with `test/`, and exits 0 naming the
     leaf with a profile directory. `test/limits/README.md` and the floor paragraph of
     `.claude/rules/subsystem-tests.md` say so in one sentence each.
  9. Counts and floors, each from the command named here, run after the merges. Add the `rust_test`
     target `config_paths` to `crates/ocx_config/BUILD.bazel` and its row to
     `crates/TEST_TARGET_MAP.toml` in one commit (copy the stanza of an existing integration-test
     target; the row rules are in the map header). Raise a row only where its libtest summary line
     changed: the `ocx_config` library row, the `ocx_trust` library row and the `ocx_util` library row
     (CP), the `ocx_project` library row (CV.6), the `ocx_schema` library row (CV.7) and
     `schema_outputs` (CP.4); say in the commit body that the counts come from summary lines, not from a
     Bazel run. `test/SUITE_FLOOR`: raise it by the acceptance cases of CV.2, CV.3, CV.4, CP.3 and
     `test_json_cases.py`, read from `uv run pytest --collect-only -q`. `test/CONFORMANCE_FLOOR`:
     the distinct-root count of the run of item 8 (RC changes no count). `test/LINT_FLOOR`: the count
     that `cd test && uv run pytest lint --collect-only -q` prints. `ACCEPTANCE_MODULE_TARGETS` and the
     rule-target count and stage floors that `scripts/bazel_gate_proofs.py` derives from it: two new
     modules (`test_json_cases.py`, `test_config_paths.py`), confirmed with
     `ls test/tests/test_*.py | wc -l`. `test/CASE_FLOOR` is read by `test_json_cases.py` through
     `PROJECT_ROOT / "test" / "CASE_FLOOR"`, a path the tag guard derives from the module's syntax, so
     LN.5 declares it in that module's `module_data` entry of `test/BUILD.bazel` (the pattern of
     `taskfile.yml` for `test_doc_scripts_publish.py`), not in `:suite_inputs`, which leaves
     `SUITE_FLOOR` and the other task-read floors undeclared as they are. INT-4 creates the file, which
     is what makes `bazel:build:nobuild` resolve that label; no `HAND_DECLARED_READS` row is expected, and
     `task bazel:tag:guard` run after the file exists is the check. If the guard asks for a row, INT-4
     adds it to `scripts/bazel_tag_guard.py` and says so. `known-case-findings.json` needs no entry: it
     sits under the `:contract` glob the module already declares. `Cargo.lock` should not change. Decide `crates/NEXTEST_FLOOR`
     as phases 2 and 3 did and say so.
  10. `.claude/artifacts/plan_interface_freeze.md`: advance the Status to phase 5 to plan.
- [ ] Integration gate: `task verify:scoped --force`; the workspace structure test, `cargo test -p
  ocx_test_support --test workspace_structure`; `cargo test -p ocx_schema --test golden_schemas`;
  `cargo test -p ocx_sdkgen --test conformance`; `cargo test -p ocx_config --test config_paths`;
  `task ci:lint` (which holds `task contract:lint`), then the other parts of the pull request lint
  job, `task lock:check`, `task baseline:check`, `task workflows:lint` and `task secrets`; the
  website lanes in order, `task website:test`, `task website:build`, `task website:check`;
  `task claude:tests` (`AGENTS.md` at most 200 lines, the catalog, the references, all 22 IC ids);
  `uv run --project test pytest scripts/tests -q`; `task test:rows:check`; then `task verify:mark`.
  `task verify:scoped` and `task ci:lint` stop at their first failing step, so a failure leaves the
  steps behind it unproven: run the remaining steps one by one. The checks that must be stated in the
  report: the errors document stays at version 2, no report root passes baseline + 1,
  `task contract:lint` exits 0 with `known-findings.json` unchanged, the compat gate reports no stale or
  missing row, the sdkgen conformance test is green with `index_list_unknown_package` an
  error document at exit 79, and the success floor of item 8.
- [ ] `/hex-review` over the landed range, one seat per pipeline (LN, RC, CV, CP, ST, RO) plus one seat
  for the seams (generated files, ledger, floors, the lane inputs, the pin statuses against the rule
  table). A security seat on `opus` reads the diff under `crates/ocx_config` and the diffs CP makes
  under `crates/ocx_trust` and `crates/ocx_util` (the seam that expands `~`, resolves a relative path
  and refuses `~user` and a missing home). Every other seat runs on `sonnet`.
- [ ] Push the branch to the draft pull request after the phase, once the gate and the review are
  clean, then watch the pull request checks. A red infrastructure job is rerun once.
- [ ] Worktrees and branches removed; the parent plan Status advanced.

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Before the push, nothing is on the remote, so no remote state needs restoring.
3. After a revert, rerun items 2 to 9 of INT-4 so the goldens, pages, counts, floors and lane inputs
   match the code. The two deleted `pin-k11` rows come back with the revert of INT-4 item 2, so a
   revert of CP alone also needs that item reverted.
4. No data rollback exists: the phase changes no state file, report key or slug of a released
   document. The config path rule changes how a config file value is read; a revert restores the old
   reading.

## Risks

| Risk | Mitigation |
|------|------------|
| The golden tests, the compat gate, the lane's `pin-k11` rows, `test_json_cases.py` and the floors are red on every pipeline head. | Expected: the committed generated files are stale and the lane inputs do not exist until INT-4. A step proves its own red and green with a locally regenerated file. |
| Three cold cargo builds at once exhaust disk or memory. | At most three chains run at once; `CARGO_BUILD_JOBS=4`; one target directory per worktree. |
| The acceptance suite may not record an exit-0 document for every one of the 63 report leaves, so the new floor is red on the first full run. | INT-4 item 8 measures it on the merged head before the push; a missing leaf stops the integration and the orchestrator adds a step (O50). The pull request checks are the second look. |
| `~` expansion changes the meaning of a config value for five keys that did not expand it. | The commit subject says so (`!`); the owner's ruling R37 names it; the acceptance cases prove both readings. A `~` in a later component stays a literal name. |
| `ocx self setup` writes `[shell] profiles` itself, so putting the key in the seam could make setup write an expanded or anchored value back (O51). | CP.1 reads the writer and records that its value comes from the flags only; CP.3 proves it by an acceptance case and shows it red by a mutation. If it cannot hold, the key goes on the excuse list of the guard and the commit body says so. |
| The seam becomes fallible, so a config file that loaded before can now fail with exit 78 (`~user`, a missing home). | Only a value that starts with `~` can fail; the error names the key and the file; CP.1 tests the missing-home case. |
| `ocx_trust` and `ocx_util` change in a security-sensitive path (a key file path is trusted material). | CP.1 applies the rule to the key forms that are file paths only and leaves inline keys and the removed `file:` spelling alone; the security seat reads the diff. |
| The marker type in `ocx_util` may break a crate-edge rule or a lint ratchet (`unreachable_pub`). | The step returns `infeasible` on a forbidden edge; the marker is re-exported from the crate root. |
| The recapture may print documents that differ from the committed ones in ways the script table cannot explain (message wording, a `command` field). | RC.2 reviews every diff by hand and explains an unexpected one in the commit body; no `expect.json` changes except the report-then-fail case. |
| `synthetic_unknown_union_tag` has no capturable parent (`self update` offline exits 81) and can go stale unnoticed. | It stays hand-derived and its root validates today; the pointer guard of RC.1 reads its pointers. |
| The `self setup` probe with a closed loopback port did not exit 69: the first run measured 75. | The plan was amended before the test (O53): CV.3 pins 75, the code of a transient cause. |
| Mutation proofs are manual: a mutation that did not land would make a green test look sound. | Each such step shows `git diff` of the mutation before it trusts the red. |
| The root `filegroup` of LN.5 may not resolve in the Bazel sandbox, and the tag guard may ask for a `HAND_DECLARED_READS` row. | Not established; the step adds the row if the guard asks, and the pull request checks are the proof. |
| The unreadable-pointer test is unix only and skips under root. | Accepted; Windows is proven by the pull request checks. |
| Two new acceptance modules raise the module counts of the gate proofs; a step test that runs the proofs reds until INT-4. | INT-4 item 9 owns the numbers; no step runs the proofs. |
| The decision record and the rule overlay quote the pin statuses; a status that changes after RO merges leaves the rule stale. | RO starts only after LN merged; the INT-4 grep of item 1 reads both. |

## Notes

- Step ids are pipeline-based (LN, RC, CV, CP, ST, RO), because the plan tool matches a step by its id
  alone. For the same reason no pipeline reuses an id of an earlier phase (`CLI`, `EDGE`, `ENV`,
  `GATE`, `JA`, `JB`, `JC`, `JD`, `LINT`, `OCI`, `REC`, `TOOL`, `SX`, `CL`, `VAR`, `CHK`, `DOC`, `SF`,
  `GT`, `DW`, `RR`, `XC`, `TW` are taken on this branch); `RL` is also taken in two older plan files,
  so the rule-overlay pipeline is `RO`.
- Package metadata did not change in this series. A structural diff of `metadata.json` between the
  branch point and the phase 3 head, with descriptions stripped, shows no key, type or required list
  changed: only the `format: uint8` annotation on `strip_components` left (it still states minimum 0
  and maximum 255) and the metadata version gained minimum 0 and maximum 255. The changes under
  `crates/ocx_package/src/metadata` are comments, schema description strings, that bound and one test.
- Outside this series and to be reported to the owner, not fixed here: the template-owned
  `taskfiles/baseline.taskfile.yml` greps ` cached$`; `task scripts:lint` reports ruff errors in files
  this series does not touch; about 20 rows of `crates/TEST_TARGET_MAP.toml` sit far below the real
  counts on the main branch too and the header prose of that file is stale; an unreachable-host error
  prints one sentence twice in `error.message`.
- Known flakes under load: the test registry answers a blob upload with 500; `test_patch_reports`
  under 12 workers; an SDK generator timing test. Rerun a red infrastructure job once.
- Finalize notes: drop the `!` from the `package which` fix commit of phase 3; recompose `docs(plan):`
  subjects as `chore:`; the mirror tool must read `PushReport.digest` and be compiled against the
  changed error enums; the recomposed series must keep the launcher blob commit at or after the last
  commit that touches `crates/ocx_shim/` or `crates/ocx_launch/` (the four non-reproducible legs still
  need recency). The `!` on the first CP commit stays: a value that starts with `~` changes meaning
  for five keys.
- The changelog line of each user-facing change is its commit subject; no step edits `CHANGELOG.md`.
- No open question blocks execution. O43 to O52 are listed for the owner; O49 (the consent grant
  entries stay outside the path rule) and O51 (`[shell] profiles` joins the path rule) are the two the
  owner may want to overrule.
- After this plan: phase 5 (SWEEP, the consumer packages, WS7).
