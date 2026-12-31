# Plan: Select the OCX version per project and per call

## Status

- State:   done
- Feature-branch: feat/use-version
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-31
- Next:    the owner merges [ocx-sh/ocx#905](https://github.com/ocx-sh/ocx/pull/905)
- Finalize: 2026-12-31, result in the pull request
- **Plan:** plan_ocx_version_selection
- **Active phase:** 1 - integration, all steps are done
- **Step:** /hex-review → round 3, approve
- **Last update:** 2026-12-31 (three reviews and two CI runs answered, rebased onto main, two Windows failures fixed)

---

## Overview

**Status:** Draft
**Author:** hex-plan
**Date:** 2026-12-30
**Issue/Ticket:** closes [ocx-sh/ocx#897](https://github.com/ocx-sh/ocx/issues/897)
**Related ADR:** [`adr_ocx_version_selection.md`](./adr_ocx_version_selection.md), called "the ADR" below. It holds the full text of every contract (C-), scenario (S-), test row (E-, F-), the error table and the freeze list. This plan does not repeat them.
**Related Spec:** [`system_design_ocx_version_selection.md`](./system_design_ocx_version_selection.md), called "the design" below: decision function (section 6), argument grammar (7), termination proof (9), files in the home (11).

## Objective

```text
today   $ cat ocx.toml                      use-version = "0.9"
        $ ocx pull                          error: unknown field `use-version`

after   $ ocx version                       0.9.1, the version that the project locked
        $ ocx --use-version 0.8.3 exec -- cmake .     this call runs with 0.8.3
        $ OCX_USE_VERSION=none ocx version  the installed OCX, whatever the project says
        $ ocx update --self                 moves [self] in ocx.lock, and nothing else

who     teams that need one OCX version on every machine and in CI. A project without the key
        sees one difference: `ocx` reads the head of two more files before it starts
```

## Scope

### In Scope

All of the ADR: C-001 to C-026, S-001 to S-052, rows E-01 to E-13 and F-01 to F-11, and its validation list.

### Out of Scope

- What the ADR lists under "Later, and additive".
- The signature check of locked installs, [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902).
- Changes in other repositories. INT.4 only runs their present state against a project with the key.
- Edits under `.github/`.
- Preparing a release (owner, 2026-12-31).

## Research

None for this plan. The ADR rests on
[prior art](./research_ocx_version_selection_prior_art.md) and the
[codebase recon](./research_ocx_version_selection_codebase_recon.md). Planning added a trial of the second
build of `ocx` (result in TM.1) and a reading of the code at `185812d9b`.

## Run rules

They come from the owner and bind every step. A step brief copies the paragraph that its step names with
`RULES`.

1. **Code and test together.** Code that starts another OCX version, or that passes arguments on, reaches the
   feature branch only together with its acceptance tests. That is why such code stands in pipeline SW and in
   the pipelines after it, and why SW is merged as a whole.
2. **Red first.** Each of these tests is seen failing first, against a build without the behaviour or with the
   behaviour broken on purpose. The step report shows the failing run: command, test, first failing
   assertion. "It would fail" is not a report.
3. **A limit for everything that could hang.** Every started process gets 30 s through `run_limited` (TM.3).
   Reaching the limit is a failure. It is never a skip and never a retry.
4. **Count.** Each test of list E compares the number of OCX starts and the version that ran with the
   expected ones.
5. **Rows are added, never dropped.** A row that cannot be built as written ends the step as `infeasible`
   with the evidence. Nobody changes an expected value to match the code.

`RULES` at the end of a `Test:` line below means: rules 1 to 5 apply, and the step report holds the red run.

## Technical Approach

The code comes in three layers. First the parts that no command calls: grammar, tolerant read, argument
reading, decision, download, marker. Then the tests of the whole behaviour, red. Then one pipeline that
connects the parts, makes the tests green and proves each of them by breaking the code. Update, clean and the
prompt hook follow at the same time as each other.

```mermaid
sequenceDiagram
    accTitle: One call that is handed over
    accDescr: The installed OCX takes the marker, reads the command line and the project files, decides, makes sure that the locked version is there, and replaces itself. The started version sees its own marker and runs the command.
    actor U as User or CI
    participant I as Installed OCX
    participant F as ocx.toml, ocx.lock
    participant S as Store and record
    participant R as Index and registry
    participant V as Started version
    U->>I: ocx exec -- cmake .
    I->>I: take marker (none), read --use-version, project, word
    I->>F: tolerant read of the key and [self]
    I->>I: decide: version, source, why
    alt record and program are there
        I->>S: one read, one stat
    else not installed
        I->>R: prove the digest belongs to ocx.sh/ocx/cli
        I->>S: install, ask the program for its version, write the record
    end
    I->>V: replace this process: same arguments without --use-version, marker, depth + 1
    V->>V: take marker: it names this file, so no second decision
    V-->>U: output and exit code of the command
```

### Key Decisions

| Decision | Reason |
|---|---|
| Strict readers, option, variable, `hand_over`, child environment and `[self]` in the lock writers are switched on in one pipeline (SW) | Before SW, `ocx` refuses the key and the option as it does today. No state exists on the feature branch in which it accepts one of them and ignores it |
| `[self]` in the lock writers moves from the ADR's P3.1 into SW.5 | With the key accepted and no command that writes `[self]`, every project with the key would be stuck with a stale lock |
| The argument reading, the decision and the download are separate pipelines with unit tests of their own | They share only types, which the contract wave fixes |
| The tests of lists E and F are written against today's build, before SW | They are seen red by themselves, and SW cannot write a test that fits its own mistake |
| Three test files for forwarding, three steps, no shared assertion code | The owner asked for a triple check. A mistake in one reading must not hide in the others |
| Build B is a second Bazel target of the same sources with one test-only cargo feature | The trial shows that it works. The local pytest path builds it with Bazel too, so no second way to build exists |
| `run_limited` in the test helpers instead of a new dependency | There is no `pytest-timeout` in the suite, and the helper has to end a whole process tree anyway |
| Generated files have one owner step in each wave | See [Generated files](#generated-files) |

## Component Contracts

The ADR, section "API Contract", holds C-001 to C-026 with signatures, rules and edge cases, and the error
table in C-024. Planning found nothing that cannot be built as written. These points of the code are not in
the ADR and the steps depend on them:

- Two functions decide whether a lock is stale (`ProjectLock::is_current` and `declarations`). `[self]` has to
  enter both (SW.1).
- The parser of `ocx.toml` does not know the home. The refusal of the key in `$OCX_HOME/ocx.toml` stands in the
  caller (SW.1).
- `resolve.rs` builds a new lock from nothing. It has to carry `[self]` over (SW.1).
- `ProjectLock` derives `Eq` and its schema. The field for unknown keys needs care with both (CW.2).
- A change under `crates/ocx_shim` or `crates/ocx_launch` makes the six committed launcher binaries stale.
  C-016 asks for such a change, so they are built again (INT.2).

## User Experience Scenarios

The ADR, section "Scenarios", holds S-001 to S-052 with action, expected result and test name. The table in
[Traceability](#traceability) names the step that writes each test and the step that makes it green.

## Interface changes

The ADR, section "Interface changes", holds the full blocks: `ocx.toml`, `ocx.lock`, option, variable, reports,
errors, `ocx update`. Evidence that this plan produces for them:

| Surface | Before | After | Evidence |
|---|---|---|---|
| `ocx.toml` | `use-version` is refused as unknown | accepted at the top of the file | `use_version_key_is_validated`, golden `project.json`, SW.1 |
| `ocx.lock` | `[self]` is refused as unknown | written and read, unknown fields kept | `unknown_self_fields_survive_a_rewrite`, golden `project-lock.json`, SW.1, SW.5 |
| Root option | none | `--use-version VERSION` ahead of the command word | goldens `cli.json`, `surface.json`, F-06, SW.2 |
| Environment | none | `OCX_USE_VERSION`; two internal variables | golden `cli.json`, page `environment.md`, CW.4, SW.8 |
| `ocx update` | tools only | moves OCX as well; `--self`, `--no-self` | golden `cli.json`, S-023, UPD.1 |
| Reports of `update`, `lock`, `add`, `remove` | none | optional object `ocx` | golden `reports.json`, S-026, UPD.3 |
| Error document | none | eleven new values of `error.detail` | golden `errors.json`, `detail_rows.txt`, S-032, CW.4 |

All of it is an addition. `ledger.toml` gets a row only when the text of an existing help entry changes
(UPD.3).

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| PRJ | C-003, C-004, C-022, C-026; S-005, S-034, S-043 | `crates/ocx_project/src/use_version.rs`, `crates/ocx_project/tests/frozen.rs`, `crates/ocx_project/tests/frozen/**`, `test/lint/frozen_checksums/ocx_project.json`, `crates/ocx_project/src/consent.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/init.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/shell_allow.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs` | 1 | — |  | merged |
| ARG | C-005, C-026; S-007, S-008, S-034 | `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/arguments.json`, `test/lint/frozen_checksums/ocx_cli.json` | 1 | — |  | merged |
| DEC | C-006, C-010, C-017; S-009 | `crates/ocx_cli/src/app/use_version.rs` | 1 | — |  | merged |
| ENS | C-008, C-009, C-014, C-018, C-024 | `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_util/src/fs.rs`, `crates/ocx_util/src/fs/same_dir.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_index/src/local_index.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_package_manager/src/launch.rs`, `agentic/rules/subsystem-package-manager.md`, `test/tests/test_self_update.py` | 1 | — | review | merged |
| LCH | C-011, C-013, C-014, C-015, C-016; S-015 | `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/launcher/generate.rs`, `crates/ocx_launch/src/lib.rs`, `crates/ocx_launch/src/depth.rs`, `crates/ocx_shim/src/core.rs`, `crates/ocx_shim/src/direct.rs` | 1 | — |  | merged |
| TM | C-009, C-011; S-001, S-012, S-037 | `crates/ocx_cli/BUILD.bazel`, `crates/ocx_cli/Cargo.toml`, `bazel/release/features.bzl`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_schema/BUILD.bazel`, `scripts/bazel_build_drift.py`, `scripts/bazel_label_map.toml`, `scripts/test_bundle.py`, `test/BUILD.bazel`, `test/bazel.bzl`, `test/conftest.py`, `test/src/use_version.py`, `test/tests/test_use_version_tools.py`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/command/removed.rs`, `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_cli/src/main.rs`, `crates/ocx_cli/src/app/start_log.rs`, `test/src/launcher_fixtures.py`, `test/src/previous_release.py`, `ocx.toml`, `ocx.lock` | 1 | — |  | merged |
| TE | C-006, C-009, C-010, C-011, C-012, C-013, C-014, C-016; S-009, S-014, S-016, S-019, S-021 | `test/tests/test_use_version_endless.py` | 2 | TM |  | merged |
| TS | C-002, C-004, C-006, C-007, C-008, C-009, C-010, C-012, C-013, C-024; S-001, S-003, S-006, S-010, S-011, S-012, S-013, S-017, S-018, S-032, S-035, S-036, S-037, S-038, S-039, S-040, S-041, S-047, S-051 | `test/tests/test_use_version.py`, `test/BUILD.bazel` | 2 | TM |  | merged |
| TF | C-005, C-006, C-011, C-013, C-025; S-033 | `test/tests/test_use_version_arrival.py`, `test/tests/test_use_version_result.py`, `test/tests/test_use_version_generated.py`, `test/lint/test_deprecated_spellings.py` | 2 | TM, ARG |  | merged |
| SW | C-002, C-003, C-005, C-006, C-007, C-009, C-010, C-011, C-012, C-013, C-014, C-016, C-017, C-018, C-024, C-025, C-026; S-003, S-004, S-022, S-032, S-033, S-034, S-042, S-049 | `crates/ocx_project/src/config.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/resolve.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_project/src/mutate.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_project/src/hook.rs`, `crates/ocx_package_manager/src/tasks/toolchain_drift.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/command/toolchain_env.rs`, `crates/ocx_cli/src/command/status.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/app/env_flags.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/exec_env/registry_tests.rs`, `crates/ocx_package_manager/src/exec_env/compose_tests.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/launch/child_process.rs`, `crates/ocx_package_manager/src/launch.rs`, `crates/ocx_package_manager/Cargo.toml`, `crates/ocx_package_manager/BUILD.bazel`, `Cargo.toml`, `Cargo.lock`, `crates/ocx_cli/src/main.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/seam.rs`, `crates/ocx_console/src/options/color_mode.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_package_manager/src/mutate.rs`, `test/tests/test_use_version_lock.py`, `test/tests/test_use_version.py`, `test/tests/test_use_version_endless.py`, `test/src/use_version.py`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/marker.json`, `crates/ocx_cli/tests/frozen/version.json`, `test/lint/frozen_checksums/ocx_cli.json`, `test/tests/test_use_version_arrival.py`, `test/tests/test_use_version_result.py`, `test/tests/test_use_version_generated.py`, `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/src/app/refusal.rs`, `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**`, `crates/ocx_sdkgen/tests/golden/**`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/exit-codes.md`, `website/src/content/docs/reference/project-file.md`, `website/src/content/docs/reference/command-line/**`, `.claude/artifacts/adr_ocx_version_selection.md`, `crates/ocx_cli/src/command/exec.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_cli/src/command/launcher/exec.rs`, `crates/ocx_cli/src/command/launcher/shim.rs`, `crates/ocx_package_manager/src/exec_env/adapter_tests.rs`, `crates/ocx_cli/src/app/boundary.rs`, `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/src/java/tables.rs` | 3 | PRJ, ARG, DEC, ENS, LCH, TE, TS, TF | hard | merged |
| UPD | C-014, C-018, C-019, C-024; S-023, S-024, S-025, S-026, S-032, S-050 | `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/project_context.rs`, `test/tests/test_use_version_lock.py`, `test/tests/test_use_version.py`, `crates/ocx_cli/src/api/data/update.rs`, `crates/ocx_cli/src/api/data/lock.rs`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/clean.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**`, `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_sdkgen/tests/golden/**`, `website/src/content/docs/reference/command-line/**`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_cli/src/api/data/upgrade.rs`, `crates/ocx_sdkgen/src/ir.rs`, `crates/ocx_sdkgen/src/lib.rs`, `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/src/java.rs`, `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/java/types.rs`, `test/tests/test_exec_forwarding.py`, `website/src/content/docs/guides/choose-ocx-version.mdx`, `website/src/content/docs/guides/update-tools.mdx`, `website/src/content/docs/explanation/shell-consent.mdx` | 6 | SW, HK, DOC |  | merged |
| CLN | C-020, C-023; S-027, S-031, S-048 | `crates/ocx_package_manager/src/tasks/clean.rs`, `test/tests/test_use_version_clean.py`, `crates/ocx_package/src/resolved_package.rs`, `.claude/artifacts/system_design_ocx_version_selection.md`, `crates/ocx_package_manager/src/tasks/garbage_collection.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/composer.rs` | 4 | SW |  | merged |
| HK | C-008, C-021, C-022, C-026; S-028, S-029, S-030, S-044, S-045, S-046, S-052 | `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_project/src/consent.rs`, `test/tests/test_use_version_hook.py`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_package_manager/src/launch.rs`, `crates/ocx_shell/src/shell/reconcile/fingerprint.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/env.json`, `test/lint/frozen_checksums/ocx_cli.json`, `test/tests/test_use_version_endless.py`, `crates/ocx_config/src/shell.rs`, `crates/ocx_shell/src/shell/hook.rs`, `crates/ocx_setup/src/shims.rs`, `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/composer.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_config/src/exec_state/types/tests.rs`, `crates/ocx_config/src/exec_state/types/field_names.golden.json` | 5 | SW, CLN | review | merged |
| DOC | C-002, C-005, C-007, C-013, C-015, C-016, C-018, C-021, C-023 | `website/src/content/docs/guides/choose-ocx-version.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/guides/lock-and-reproduce.mdx`, `website/src/content/docs/guides/update-tools.mdx`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/clean-up.mdx`, `website/src/content/docs/guides/work-offline.mdx`, `website/src/content/docs/guides/corporate-mirror.mdx`, `website/src/content/docs/explanation/project-toolchain.md`, `website/src/content/docs/explanation/shell-consent.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`, `website/src/content/docs/explanation/launcher-forwarding.md`, `website/src/content/docs/explanation/managed-configuration.md`, `website/src/content/docs/integration/unattended-ci.mdx`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/troubleshooting/shell.mdx`, `website/src/content/docs/stability.md`, `agentic/rules/arch-principles.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-package-manager.md`, `agentic/rules/subsystem-file-structure.md`, `agentic/rules/subsystem-interface-contract.md`, `agentic/rules/subsystem-launcher.md`, `agentic/rules/subsystem-tests.md`, `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/adr_exec_env_model.md`, `.claude/artifacts/adr_unified_launcher.md`, `.claude/artifacts/adr_self_update_handoff.md`, `website/src/content/docs/guides/vendor.mdx` | 4 | SW |  | merged |

```mermaid
graph TD
    accTitle: Contract wave, fourteen pipelines, integration
    accDescr: After the contract wave six pipelines run in parallel: PRJ, ARG, DEC, ENS, LCH and TM. The test pipelines TE, TS and TF need TM, TF also ARG. SW needs all of them. CLN and DOC follow SW, HK follows CLN, UPD follows HK, because they change the same files. Integration follows everything. One owner step stands beside the graph.
    CW[Contract wave: grammar, types, names, generated files]
    subgraph W1["Wave 1, parallel"]
        PRJ[PRJ project files, consent]
        ARG[ARG command line]
        DEC[DEC decision]
        ENS[ENS prove, download, record]
        LCH[LCH marker, launcher, depth]
        TM[TM test means]
    end
    subgraph W2["Wave 2, parallel, tests are red"]
        TE[TE no endless handover]
        TS[TS scenarios]
        TF[TF forwarding, three checks]
    end
    subgraph W3["Wave 3"]
        SW[SW the handover is switched on]
    end
    subgraph W4["Wave 4 to 6"]
        UPD[UPD ocx update]
        CLN[CLN clean, shared home]
        HK[HK prompt hook]
        DOC[DOC pages, rules]
    end
    INT[Integration: counts, launchers, gate, review]
    OWN[OWN allowed by the owner]
    CW --> PRJ & ARG & DEC & ENS & LCH & TM
    TM --> TE & TS & TF
    ARG --> TF
    PRJ & ARG & DEC & ENS & LCH & TE & TS & TF --> SW
    SW --> CLN & DOC
    CLN --> HK
    HK --> UPD
    UPD & CLN & HK & DOC --> INT
    TM -.-> OWN
```

**Critical path:** TM → TF → SW → CLN → HK → UPD. CLN and HK were written ahead on the commits of SW, so only their merge is in a row

**Shippable after wave:** 4 — after wave 3 the feature works, but `ocx clean` does not protect the locked OCX, the prompt shows the tools as the installed OCX sees them, and `ocx update` does not move OCX. Release only after wave 4.

**Parallelization justification:** SW is alone in wave 3 because the handover is switched on in one step: its parts change the same start code, and none of them may reach the feature branch without the others.

### What each merge does for a user

| Merge | What a user of that state notices |
|---|---|
| Contract wave | Nothing in any command. The schema of the error document lists eleven values that no command returns yet, and `environment.md` lists two internal variables without effect. Both are true once SW is merged |
| PRJ | The consent file of a project gets two more fields. An `ocx` 0.6.x that shares the home does not accept the new file and asks for consent again (ADR, C-022). `use-version` is still refused as unknown |
| ARG, DEC | Nothing. No command calls this code |
| ENS | `ocx self update` and the update hint ask the installed file itself for its version. The question has a time limit. No command calls the download |
| LCH | A newly written launcher records `current` when it exists. This is already the case for an installed OCX |
| TM, TE, TS, TF | Nothing. The new acceptance modules are red on the feature branch until SW is merged. No pull request is opened before that |
| SW | The feature is on: key, option, variable, `[self]` in the lock. Not yet: `ocx update` keeps the locked OCX; `ocx clean` may remove the OCX of a project, which is then downloaded again, and, in a home that holds two OCX versions, the launchers that the other version wrote, which are then written again; the prompt composes the project with the installed OCX |
| UPD, CLN, HK | Each closes one of these three gaps |
| DOC | Pages and rules describe the result |

### Generated files

One owner step in each wave regenerates them. Nobody edits them by hand, and a conflict is solved by
regenerating, never by merging text.

| Files | Contract wave | Wave 3 | Wave 4 | At the end |
|---|---|---|---|---|
| `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**` | CW.4 | SW.8 | UPD.3 | INT.1, no difference expected |
| `crates/ocx_sdkgen/tests/golden/**` | CW.4 | SW.8 | UPD.3 | INT.1, no difference expected |
| `website/src/content/docs/reference/{environment,exit-codes,project-file}.md`, `reference/command-line/**` | CW.4 | SW.8 | UPD.3 | INT.1, no difference expected |
| `crates/ocx_schema/contract/ledger.toml` | — | — | UPD.3, only for a reworded help text | — |
| `crates/ocx_cli/src/exit/detail_rows.txt` (by hand, sorted) | CW.1, CW.3 | SW.4 | — | — |
| `test/SUITE_FLOOR`, `test/CASE_FLOOR`, `test/limits/**`, `test/scoped_rows.toml`, the counts in `scripts/bazel_gate_proofs.py` | — | — | — | INT.1 only |
| `test/LINT_FLOOR` | CW.4 | — | — | INT.1 |
| Renders of `agentic/**`, `grimoire.lock` | — | — | — | INT.1 only |
| Six launcher binaries with checksums | — | — | — | INT.2 only |

Commands: `cargo run -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json`,
`cargo run -p ocx_sdkgen -- --lang <rust|python|java> --out crates/ocx_sdkgen/tests/golden/<lang>`,
`task website:reference:generate`, `task contract:lint`.

A new acceptance module needs a row in `test/scoped_rows.toml` or its own command marker. The modules of this
plan carry the marker, so that a pipeline does not need the shared file. The checks that compare counts
(`bazel:tag:guard`, floors) are red on the feature branch until INT.1.

## Implementation Steps

A step brief gets: the step, the run rules when the step says `RULES`, the contracts it covers from the ADR,
and the rules under `.claude/rules/` for its files. Every step runs the narrowest tests it touched. No step
runs the full `task verify`.

### Contract wave

One chain, `wave`. It fixes what two or more pipelines share. Nothing here is called by a command.

- [x] **Step CW.1:** Move the grammar of a version value to `ocx_oci`
  - Files: `crates/ocx_oci/src/lib.rs`, `crates/ocx_oci/src/ocx_version_spec.rs`, `crates/ocx_setup/src/lib.rs`, `crates/ocx_setup/src/bootstrap.rs`, `crates/ocx_setup/src/error.rs`, `crates/ocx_setup/src/version_spec.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/contract.rs`, `crates/ocx_cli/src/command/self_group/setup.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/classify.rs`, `crates/ocx_cli/src/exit/ocx_setup.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `.code-docs-linkage.json`
  - Covers: C-001, S-002
  - Details: `VersionSpec` becomes `OcxVersionSpec`, with its own `OcxVersionSpecError` (slug `invalid_version_spec`, 64) and the new `exact_version`. The old file goes, no alias stays. `TagAndDigest` keeps its two named fields. The new error type joins `families!` in `exit.rs`, or it would exit 1. `none` stays a legal tag here.
  - Test: `version_spec_round_trip` (four forms, `_` equals `+`, `0.8` has no exact version); the existing tests of `ocx self setup VERSION` stay green unchanged.
  - Commit subject: `refactor(oci): one type for the value of an OCX version`
- [x] **Step CW.2:** Types of the project files, with two fields that stay empty
  - Files: `crates/ocx_project/src/lib.rs`, `crates/ocx_project/src/use_version.rs`, `crates/ocx_project/src/config.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_project/src/resolve.rs`, `crates/ocx_project/src/mutate.rs`, `crates/ocx_project/src/compose.rs`, `crates/ocx_project/src/consent.rs`, `crates/ocx_cli/src/api/data/update.rs`, `crates/ocx_cli/src/command/toolchain_env.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/options/with.rs`, `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_package_manager/src/composer.rs`, `crates/ocx_package_manager/src/mutate.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`
  - Covers: C-002, C-003, C-004
  - Details: `Found`, `DamagedFile`, `LockedSelf`, the signatures of `declared_text`, `locked_self` and `activate_mode`, and the two new `ProjectErrorKind` variants. `ProjectConfig` gets `use_version`, `ProjectLock` gets the `[self]` value. Both fields are skipped by serde and by the schema and are always empty, so both strict readers refuse the key and the table exactly as today. The point of doing it here: about 44 struct literals in three crates change once. `toml::Table` has no `Eq`; drop `Eq` from `ProjectLock` only if nothing needs it, else compare `other` by its text.
  - Test: one test per file that `use-version` and `[self]` are still refused as unknown fields. SW.1 turns these two tests around.
  - Commit subject: `refactor(project): types for the OCX version of a project`
- [x] **Step CW.3:** Types and names between the crates
  - Files: `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_package_manager/src/lib.rs`, `crates/ocx_package_manager/src/launch.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/tasks.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_package_manager/src/exec_env/registry_tests.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/start_log.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_test_support/tests/workspace_structure.rs`, `crates/ocx_package_manager/src/exec_env/compose_tests.rs`, `crates/ocx_package_manager/src/launcher/direct.rs`, `test/tests/test_vendor_launcher.py`
  - Covers: C-005, C-006, C-009, C-011, C-012, C-014, C-024
  - Details: The last three files pin the exact list of variables that a projected spawn removes; the marker joins it. Signatures with `unimplemented!()` bodies: `PreRead`, `CallChoice`, `PreReadError`; `Decision`, `Running`, `Resolved`, `Target`, `Why`, `Inputs`, `DecisionError`; `Marker`, `MarkerState`, `MarkerRead`; `SelectedOcx`, `Lookup`, `UseVersionError`, `known_ocx`, `ensure_ocx`. Both take the version that `[self]` names as an optional argument; it is there for a project choice only, and they raise `use_version_too_old` and `use_version_mismatch` themselves. `PackageManager` holds only the chained index, so it gets a field and a builder for the configured index sources; SW.4 fills them. Two things are complete here and not a stub, because ENS and LCH both need them: writing the marker text and `exact_start`. The modules are `pub mod`, so nothing counts as dead code. Three rows in `vars.rs`: `__OCX_HANDOVER` (`HookLocal`), `__OCX_INSTALLED` (`Path`, `Plumbing`, `UserInput`), `__OCX_TESTING_START_LOG` (`Testing`), plus the function that reads the marker once and removes it. That removal is a fourth raw access to the environment in `ocx_env/src/lib.rs`; the row that pins three in `workspace_structure.rs` changes with it. `OCX_USE_VERSION` is not declared here (SW.2). The check that no release build carries `__testing` learns `__next` too (TM.1). The eleven slugs of the table in C-024 get their types, `families!` rows and rows in `detail_rows.txt`, by hand and sorted. No contract ID goes into a source comment.
  - Test: `marker_text_form`, the writing half; the exact list of `HookLocal` rows; the snapshot of `detail_rows.txt`; `cargo check --workspace --all-targets`.
  - Commit subject: `refactor(cli): types for choosing the OCX version`
- [x] **Step CW.4:** Generated files, and a place for the fixtures that are never edited
  - Files: `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**`, `crates/ocx_sdkgen/tests/golden/**`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/exit-codes.md`, `crates/ocx_project/BUILD.bazel`, `crates/ocx_project/tests/frozen.rs`, `crates/ocx_project/tests/frozen/README.md`, `crates/ocx_cli/BUILD.bazel`, `crates/TEST_TARGET_MAP.toml`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/README.md`, `test/lint/test_frozen_version_fixtures.py`, `test/lint/frozen_checksums/ocx_project.json`, `test/lint/frozen_checksums/ocx_cli.json`, `test/LINT_FLOOR`
  - Covers: C-024, C-026
  - Details: Regenerate with the commands in [Generated files](#generated-files). The fixtures of `ocx_cli` are a named Bazel target that `//test` may read (TF.1). Two new test targets need two rows in `TEST_TARGET_MAP.toml`. One integration test per crate reads its directory; it lists the directory and fails on a file it does not know. The lint test compares every file in both directories with the recorded checksum, both ways, and asserts that it read at least one file.
  - Test: `frozen_fixtures_are_read`; the lint test, seen red once by an edited README.
  - Commit subject: `chore: generated documents for the errors of version selection`

Check of the wave: `cargo check --workspace --all-targets` and the golden tests of `ocx_schema`, `ocx_sdkgen` and `ocx`.

### Pipeline steps

#### PRJ: project files and consent

- [x] **Step PRJ.1:** Read the key and `[self]` from files that this OCX cannot parse
  - Files: `crates/ocx_project/src/use_version.rs`
  - Covers: C-003, C-004, S-005, S-043
  - Details: `DeTable::parse_recoverable`, then only the named keys. The three rules for `Damaged`, the rules for `Malformed`, the size limit of 4 MiB, and the check that `declared` with a digest names the same digest. `activate_mode` reads `activate` in the same way, for the prompt hook (HK.1). Every text of the file that leaves this module goes through `escape_for_terminal`.
  - Test: `tolerant_read_finds_the_version`, `self_digest_must_match_the_declared_one`, one table with the 19 inputs of C-004 whose row count is asserted, and `activate_mode_reads_a_later_file`. Seen red against the stub.
  - Commit subject: `feat(project): read the OCX version from project files of any later version`
- [x] **Step PRJ.2:** Fixtures for freeze items 1, 2, 3 and 9
  - Files: `crates/ocx_project/tests/frozen.rs`, `crates/ocx_project/tests/frozen/**`, `test/lint/frozen_checksums/ocx_project.json`
  - Covers: C-026, S-034
  - Details: `ocx.toml` and `ocx.lock` files, one for each form that must stay readable; `discovery.json` with directory trees and the project file each one gives, run through `ConfigLoader::project_path`; `consent.json` with the two new fields. `consent.json` is read as text here and by the reader in PRJ.3.
  - Test: `frozen_fixtures_are_read`; change one byte, the lint test is red.
  - Commit subject: `test(project): fixtures of the files that every later OCX must read`
- [x] **Step PRJ.3:** The consent stamp knows the lock bytes and the OCX version
  - Files: `crates/ocx_project/src/consent.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_project/tests/frozen.rs`, `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/init.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/shell_allow.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs`
  - Covers: C-022
  - Details: `lock_digest` and `self_digest`, both optional. Unknown fields are ignored, `v` stays 1, another `v` gives no consent and the file stays. Callers hold a parsed lock and not its bytes today: the function that saves the lock returns the digest of the bytes it wrote, and the function that loads it returns the parsed lock and both digests from one buffer. Nobody reads the file a second time for the hash. The evaluation gets an entry point that takes the bytes and needs no parsed lock; the prompt hook uses it in HK.1. A stamp without `self_digest` covers no other OCX version. `tasks/clean.rs` reads the same struct and needs no edit.
  - Test: unit tests for equal bytes with a lock that does not parse, other bytes, a missing field, an unknown field, `v = 2` with the file still there. The existing consent tests stay green.
  - Commit subject: `feat(project): consent names the lock and the OCX version it was given for`

#### ARG: reading the command line

- [x] **Step ARG.1:** Find `--use-version`, the project, the global tier and the command word
  - Files: `crates/ocx_cli/src/app/pre_read.rs`
  - Covers: C-005
  - Details: Rules R1 to R6 and the closed table of design section 7, as data in this file. It works on `OsStr` bytes and never allocates a `String` from an argument. `without_use_version` removes the option and its value ahead of the command word and copies the rest.
  - Test: the example table of design section 7.3, and `generated_lines_lose_only_use_version`: a small fixed-seed generator in the test module (no new dependency) that also draws tokens that are not UTF-8, 20,000 lines, the seed printed on failure. RULES
  - Commit subject: `feat(cli): read the OCX version ahead of the command word`
- [x] **Step ARG.2:** Prove that this reading and the normal parser agree, now and later
  - Files: `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/arguments.json`, `test/lint/frozen_checksums/ocx_cli.json`
  - Covers: C-005, C-026, S-007, S-008, S-034
  - Details: `arguments.json` holds the examples of section 7.3, the 36 cases of row F-05 with version, forwarded list and exit code, and the order flag, variable, lock. Python reads the same file in TF.1. The parser under test is the command tree after `without_use_version`, as OCX will call it.
  - Test: `pre_read_agrees_with_clap` over all lists up to length 5, with the number of accepted lists asserted; `new_root_values_need_an_equals_sign`, seen red with a dummy option `--dummy VALUE`.
  - Commit subject: `test(cli): the early reading of the command line equals the parser`

#### DEC: the decision

- [x] **Step DEC.1:** Decide which version runs
  - Files: `crates/ocx_cli/src/app/use_version.rs`
  - Covers: C-006, C-010, S-009
  - Details: The pure function of design section 6, with file identity passed in as an answer and not looked up here. The marker comes first. Every `Run` carries the same facts as a handover would. Errors name the source: flag, variable or file path.
  - Test: `decide_matches_the_table`: 120 combinations times five kinds of command word against the table of section 9.3 and 9.4, with the count of cases asserted; one test per row of section 9.5 that this function decides; both marker rules (unreadable, foreign file). RULES
  - Commit subject: `feat(cli): decide which OCX version runs a command line`
- [x] **Step DEC.2:** Decide what a command writes into `[self]`
  - Files: `crates/ocx_cli/src/app/use_version.rs`
  - Covers: C-017
  - Details: `self_entry` as a pure function with four answers: none, keep, take the running version, ask for a version. SW.5 calls it.
  - Test: one test per line of the pseudocode in C-017, and the pair "key text of now, digest of before", which must give "ask for a version".
  - Commit subject: `feat(cli): decide what the lock says about OCX`

#### ENS: find, prove, download

- [x] **Step ENS.1:** The record of a checked version, and two file helpers
  - Files: `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_util/src/fs.rs`, `crates/ocx_util/src/fs/same_dir.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`
  - Covers: C-008
  - Details: The path has one accessor, as `index_catalog` has. A second accessor lists the records, for CLN.1. The record is written last and atomically, and other users of the home can read it. Missing, unreadable, or another `v` reads as "no record". The identity check of `same_dir` already works for files; it gets a name that says so.
  - Test: round trip; another `v`; an unknown field; a cut file; mode bits on Unix; identity of a hard link and of a copy.
  - Commit subject: `feat(store): remember which OCX versions were checked`
- [x] **Step ENS.2:** From a value to a digest that is proven to be an OCX
  - Files: `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_index/src/local_index.rs`
  - Covers: C-009, C-024
  - Details: What this step has to guarantee, with the code as it is today:
    1. Exactly two proofs count (C-009). The root document comes from the configured index source and is fetched again for this call. The chained index does not forward that fetch, so the task asks the source itself and never the chain. No source for `ocx.sh` means no proof: 79 with a message that names the mirror or index entry that removed it, and no question to the chain or to a registry instead.
    2. A digest is not read, found, resolved or installed before its proof. Reads by digest are answered from the store first, so an answer there is no proof.
    3. The registry is asked with `ReadAddressing::Canonical`, through a client without overlay, at the repository that the fetched document names (after the existing address check), and the answer is compared with the wanted digest here, because the probe does not compare. Checked while planning: `ghcr.io` answers 404 for a digest that exists only in another repository of the same owner, and 200 for one of this repository. A test registry has to behave the same way, or the test proves nothing.
    4. Nothing from an import, from a local copy of the index, or from the directory of `--index` or `OCX_INDEX` counts, also when a parent OCX passed it down.
    5. The publisher check of a tag stays what it is for every package tag today: it uses the entries that the saved list and the fetched list share, and refuses when none is left. When no list was saved, the fetched one counts. Saving works as for a package tag: only the row of the chosen tag, only after the check has passed, never under `--frozen`, and nothing for a locked digest. A saved publisher list is never replaced. `refresh_tags` fetches a second time, so `local_index.rs` gets a function that saves this row from the document that was proven.
    6. Which index and which mirrors are asked comes only from flags, variables and config files of the user, the system or the managed config. Nothing in the project directory changes it. An index mirror from there is the configured index. A registry mirror is never a proof.
    7. The digest of one platform is refused (65).
  - Test: one unit test for each of the seven guarantees, with the stub transport, each seen red with that guard removed. Among them: a swapped publisher list is refused and the saved one stays, an added publisher does not reach the saved list, local tags are unchanged under `--frozen`, no index source.
  - Commit subject: `feat(package-manager): prove that a digest is a published OCX`
- [x] **Step ENS.3:** Install the version, ask it, write the record
  - Files: `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_package_manager/src/launch.rs`
  - Covers: C-008, C-009, C-014, C-018, C-024
  - Details: `install_all` without candidate link and without select, with the publisher check attached. A request that holds a digest reads only the saved publisher list, and a fresh home has none. So for a tag choice the check is asked with the tag, and an installed digest that is not the proven one is an error. Then the version query: exactly `content/bin/ocx` (`ocx.exe`) of the package, never a name looked up on `PATH`; the environment holds the marker and on Windows `SystemRoot`; the directory is the package's; ended after 30 s. The three rows of `--frozen` and `--offline` in C-009. The lower limit 0.7.0 on three numbers only, for a project choice only, and the comparison with the version in `[self]`: before any download, on the record, and on the answer of the program. `known_ocx` is one read and one stat. A locked digest that is gone gives 79 with the way out that C-018 words, and with the other text when the declared text itself names the lost version. The managed config's `required` and `requires.ocx` do not stop this download.
  - Test: a stand-in program per case: answers, answers another version, answers an old version, does not start, hangs (with a limit of milliseconds passed in; the process is gone afterwards). `--offline` with a transport that fails on any request, where 81 wins over the missing index source (79). A tag choice in a fresh home and in one with a saved list both run the publisher check. RULES
  - Commit subject: `feat(package-manager): download an OCX version and check what it reports`
- [x] **Step ENS.4:** The query of today becomes an exact start too
  - Files: `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_package_manager/src/launch.rs`, `agentic/rules/subsystem-package-manager.md`, `test/tests/test_self_update.py`
  - Covers: C-014
  - Details: `query_installed_version` starts exactly the file in the package that `current` points to, with the environment of ENS.3, and ends the process at its limit. Without that file there is no answer. The comments and the rule text about this query say the same. `run_handoff` is not touched here (SW.4). The branch in flight changes the interval code of this file; do not touch those lines.
  - Test: the query gets the two variables and nothing else; exactly the installed file is started; a hanging program is ended; `test_self_update.py` stays green. Then once by hand, read only, against the real registry: the answer for a digest that no tag has, recorded in the step report. RULES
  - Commit subject: `fix(package-manager): ask only the installed ocx for its version`

#### LCH: marker, recorded program, depth

- [x] **Step LCH.1:** Reading the marker, and which file is the installed OCX
  - Files: `crates/ocx_package_manager/src/launch/handover.rs`
  - Covers: C-011, C-013, C-014, S-015
  - Details: Read `1 <starter> <state> <choice or -> <path>`; the path may hold spaces and bytes that are not UTF-8. CW.3 has the writing half. `starter` is read as a version; anything else makes the marker unreadable, because the note of C-025 prints it. One function answers "which file is the installed OCX" by the rule of C-013: `__OCX_INSTALLED` counts only as an absolute path to an existing file, and only when the running file lies in the package store. `hand_over` is not here (SW.3).
  - Test: `marker_text_form` complete; control characters in `starter`; the rule for the installed OCX as a table with at least these cases: `current`, outside the store, a valid variable, a file that is gone, a relative path, a variable set from outside (it counts when it is absolute, exists and the running file is in the store, as C-013 says).
  - Commit subject: `feat(package-manager): the marker that names the started OCX`
- [x] **Step LCH.2:** Launchers record the installed OCX
  - Files: `crates/ocx_package_manager/src/launcher/generate.rs`
  - Covers: C-015
  - Details: The first that exists: `current`, the file from LCH.1, the running file.
  - Test: three cases, and one where the inherited variable names a file that is gone; `test_trampoline_exec.py` and `test_toolchain_render.py` stay green.
  - Commit subject: `feat(package-manager): a launcher never records the OCX of one project`
- [x] **Step LCH.3:** One depth limit for launchers and handovers
  - Files: `crates/ocx_launch/src/lib.rs`, `crates/ocx_launch/src/depth.rs`, `crates/ocx_shim/src/core.rs`, `crates/ocx_shim/src/direct.rs`, `crates/ocx_test_support/tests/workspace_structure.rs`
  - Covers: C-016
  - Details: The limit, the name of the variable and "next depth" move, with an error type of their own that the launcher maps to its present text and exit code. No new dependency. Any change under these two crates makes the six committed launcher binaries stale; INT.2 builds them again. `workspace_structure.rs` scans the launcher's sources for names of variables; the name moves with the rule, so the new file joins the scanned list.
  - Test: the existing depth tests of `ocx_shim` stay green unchanged; the table (absent, number, not a number, over the range, 31, 32) moves with the code.
  - Commit subject: `refactor(launch): one rule for the depth of nested starts`

#### TM: the test means

- [x] **Step TM.1:** A second real build of `ocx`, in Bazel and in the local pytest path
  - Files: `crates/ocx_cli/BUILD.bazel`, `crates/ocx_cli/Cargo.toml`, `bazel/release/features.bzl`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_schema/BUILD.bazel`, `scripts/bazel_build_drift.py`, `scripts/bazel_label_map.toml`, `scripts/test_bundle.py`, `scripts/tests/test_test_bundle.py`, `test/BUILD.bazel`, `test/bazel.bzl`, `test/conftest.py`, `test/src/use_version.py`, `test/tests/test_use_version_tools.py`
  - Covers: S-001
  - Details: A trial of 2026-12-30 on this host proved both ways, with one command and one switch behind a test-only cargo feature `__next`:

    ```text
    measured   one `bazel build` of A and B, then       ocx --format json version       "0.7.0"
                                                        ocx_next --format json version  "0.7.99"
               B when A is built                         27 s; after an edit 6 s; nothing to do 1 s
               a throwaway module as a Bazel target      passed, both programs reached
               the same module with `uv run pytest`      passed, alone and with four workers
               bazel:build:drift, bazel:lint, structure tests   green after the edits named below
    ```

    1. Two more targets in `crates/ocx_cli`: the library with `testing_features("__next")` and `__OCX_BUILD_VERSION`, and the program `ocx_next`. `crates/ocx_schema` gets the same pair, because B's `cli.json` comes from the generator built against B. A library also needs its doc test target, or the graph checks are red. `__next` joins `TEST_ONLY_FEATURES`. The other crates are shared, so the few places outside `ocx_cli` that read the build version still say A's number in B: a fallback in `ocx_setup/src/lib.rs` and the crate version in an execution record. No test may take the number from there.
    2. The drift check knows one library per crate: one line in `bazel_build_drift.py`, one row in `bazel_label_map.toml`.
    3. Bazel hands over two paths, `OCX_NEXT_COMMAND` for the program and `OCX_NEXT_SCHEMA_BINARY` for the generator that prints B's `cli.json`, and the fixtures of `ocx_cli` from CW.4, for every module that a glob over `tests/test_use_version*.py` finds, so later pipelines do not touch `test/BUILD.bazel`. In a local pytest run a session fixture builds the target with Bazel and copies both to `test/bin/ocx-next` and `test/bin/schema/ocx_schema_next` with a rename. When `CI` is set the fixture builds nothing: it takes the files from `test/bin` or fails and names the missing one.
    4. `scripts/test_bundle.py` stages both for macOS and Windows beside `ocx`. No workflow changes for that. The Linux job gets both from OWN.2.

    `test_test_bundle.py` pins the files that the bundle stages, so it lists the two of B.

    This step adds one command to B. TM.2 adds the rest. Fallback, should Bazel refuse B on a later base: `cargo build -p ocx --features ocx/__testing,ocx/__next` with its own `--target-dir` and `__OCX_BUILD_VERSION` gives the same program (measured: 191 s from nothing, 7.3 GB). The local path would then use it, and the Bazel targets would skip nothing but take the file as an input.
  - Test: `test_use_version_tools.py::test_two_builds_differ`: versions, the added command in B and "unrecognized" in A. It runs once through Bazel and once through `uv run pytest`.
  - Commit subject: `test: a second build of ocx with another version`
- [x] **Step TM.2:** What build B has and build A lacks
  - Files: `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_cli/src/command/removed.rs`, `crates/ocx_cli/src/command/deprecated.rs`, `test/tests/test_use_version_tools.py`, `test/lint/test_deprecated_spellings.py`
  - Covers: S-001
  - Details: All behind `__next`, beside the command of TM.1: one more switch, one more root option with `=`, one command that A lists as removed, one that A lists as renamed, one option in an older form. A tree built without `__next` shows nothing of it: the goldens do not change. `test_deprecated_spellings.py` sweeps the repository for spellings that A retires; it gets one pair of exact spelling and exact module for each that B's tests type, with the positive control that the other exempted spellings have. No pattern of file names, and later chains add their own pairs.
  - Test: `test_two_builds_differ` complete: each of the six exists in B's `cli.json` and runs in B, and A answers each with its own error.
  - Commit subject: `test: the second build has commands and options that the first one lacks`
- [x] **Step TM.3:** Count starts, and end what hangs
  - Files: `crates/ocx_cli/src/main.rs`, `crates/ocx_cli/src/app/start_log.rs`, `test/src/use_version.py`, `test/tests/test_use_version_tools.py`
  - Covers: S-037
  - Details: `main` appends one line for each start before anything else, with one write call, only in `__testing` builds: process id, version, program, marker text, first words of the command line. `test/src/use_version.py` gets the reader, which counts version queries apart, and `run_limited`: 30 s for each process, then the whole process group (a job object on Windows) is ended and the test fails by name. There is no `pytest-timeout` here and none is added. A small starter, a script on POSIX and a compiled program on Windows, writes the same line for programs that do not know the log.
  - Test: two starts give two lines; twenty at once give twenty whole lines; a sleeping program gives a failure and no process is left; the file is not written by a build without `__testing`.
  - Commit subject: `test: count the starts of ocx and end a start that hangs`
- [x] **Step TM.4:** A stand-in OCX that records everything, on POSIX and Windows
  - Files: `test/src/launcher_fixtures.py`, `test/src/use_version.py`, `test/tests/test_use_version_tools.py`
  - Covers: C-011
  - Details: Extend the two stand-ins that exist: `write_stub_ocx` records the arguments and three variables, `build_recorder` the arguments and every `OCX_` and `__OCX_` variable. Both now also record the working directory, the full environment and standard input, both answer `--format json version` with a version the test sets, and both exit with a code the test sets. Bytes that are not UTF-8 are recorded as hex. The present users of both keep their results. A third program removes the marker from its environment and calls the installed OCX: a script on POSIX, compiled on Windows. TE.2 uses it for the forced loop.
  - Test: call each directly with an empty argument, a quote, a line break, input from a pipe; compare byte for byte.
  - Commit subject: `test: a stand-in ocx records arguments, directory, environment and input`
- [x] **Step TM.5:** Serve all of them as `ocx.sh/ocx/cli`, and write projects
  - Files: `test/src/use_version.py`, `test/src/previous_release.py`, `test/tests/test_use_version_tools.py`, `ocx.toml`, `ocx.lock`
  - Covers: C-009, S-012
  - Details: One helper publishes a program as a version (tags, a second digest for one number, a floating tag that moves) to the registry of the session through `__OCX_TESTING_SELF_IMAGE`, as `test_self_update.py` does. It lists the tags in a static index (`test/src/static_index.py`), and a second form has no index, because the two proofs of C-009 need both. One helper writes `ocx.toml` and `ocx.lock` with `[self]` by hand, one builds the 120 starting points of row E-02 from one prepared home. The pin `ocx-previous` moves from 0.6.6 to `0.6.8_20261115222333`; if a nesting test turns red with it, keep 0.6.6 and say so. `OCX_NO_PROJECT` or the working directory keeps this repository's own `ocx.toml` out.
  - Test: publish A and B, install each by tag and by digest with today's commands; the previous release reports its number and its tag does not.
  - Commit subject: `test: publish test builds as versions of ocx`

#### TE: list E, no endless handover

TE, TS and TF write tests before the behaviour exists. They are red until SW, and only in the modules
they add. The step report shows the red run and, for each test, the line that failed. A test that is green
before SW is wrong or has nothing to prove; the report names it.

- [x] **Step TE.1:** Rows E-01 to E-05
  - Files: `test/tests/test_use_version_endless.py`
  - Covers: C-006, C-010, C-011, C-013, S-009, S-014
  - Details: `test_flag_beats_variable`, `test_use_version_matrix` (120 cases, expected version and count from the table in design section 9.3, computed in the test from the table and not by asking OCX), `test_tag_reports_another_number`, `test_two_builds_one_number`, `test_value_forms` (8 cases), `test_nested_projects`. Every test compares the number of starts and the version that ran. E-01 carries the `smoke` marker and starts stand-ins, never build B.
  - Test: red against today's build. RULES
  - Commit subject: `test: which ocx version runs, and how many start`
- [x] **Step TE.2:** Rows E-06, E-07 without the hook, E-08, E-10 to E-13
  - Files: `test/tests/test_use_version_endless.py`
  - Covers: C-009, C-011, C-012, C-014, C-016, S-016, S-019, S-021
  - Details: `test_version_before_the_handover_exists`, `test_entry_points_with_variable` (three of its four cases), `test_broken_version_is_one_error` (5 cases), `test_self_update_inside_a_project`, `test_depth_ends_a_forced_loop`, `test_marker_for_this_file_runs`, `test_unknown_marker_format_runs`. The forced loop uses the program of TM.4 that removes the marker.
  - Test: red against today's build. The loop test must also be red when the depth is not raised, by its count and not only by its time limit. RULES
  - Commit subject: `test: a handover never leads to another one without end`

#### TS: scenarios of the choice

- [x] **Step TS.1:** Choice, versions, children
  - Files: `test/tests/test_use_version.py`
  - Covers: C-002, C-004, C-006, C-007, C-010, C-012, C-013, S-001, S-003, S-006, S-010, S-013, S-017, S-018, S-037, S-041, S-047
  - Details: The tests that the scenario table of the ADR names for these rows, plus `test_use_version_file_forms`, `test_future_files_hand_over`, `test_inner_ocx_runs_the_call_choice`. `test_child_environment` covers Layer, Isolate and Clean. S-001 and S-006 carry the `smoke` marker and start stand-ins, never build B.
  - Test: red against today's build. RULES
  - Commit subject: `test: the ocx version of a project, a call and its children`
- [x] **Step TS.2:** Finding a version, and every error
  - Files: `test/tests/test_use_version.py`, `test/BUILD.bazel`
  - Covers: C-008, C-009, C-024, S-011, S-012, S-032, S-035, S-036, S-038, S-039, S-040, S-051
  - Details: `test_foreign_package_is_never_started` has one case for each source that C-009 lists as no proof, among them an import, a local index directory, one passed down by a parent, and a mirror. A registry mirror and an index mirror are two cases with different results. The foreign program writes a file when it runs, and the test asserts that the file is not there. Added by this plan: `test_credential_helper_does_not_download_again` (the helper is a launcher of a project whose version is missing; the count of starts is compared), `test_swapped_publisher_list_is_refused`, `test_frozen_leaves_local_tags_unchanged`, `test_no_index_source_is_an_error`. `test_publisher_check_applies` runs in a fresh home and in one with a saved list. `test_use_version_error_table` reaches each row of C-024 once as text and once as JSON; the rows of `ocx update --self` and of the stale `[self]` join in SW.5 and UPD.1. The Bazel file gets one line: the signed versions need the project's `cosign`, so the modules get the toolchain files as input, like the other modules that sign.
  - Test: red against today's build. RULES
  - Commit subject: `test: only a published ocx is started, and each refusal has one message`

#### TF: list F, forwarding, three independent checks

Three files with no shared assertion code, so that a mistake in one cannot hide in another. Each has its
own step.

- [x] **Step TF.1:** Check 1, what arrives
  - Files: `test/tests/test_use_version_arrival.py`
  - Covers: C-005, C-011, C-013
  - Details: The stand-in is the started version. Rows F-01 `test_arrival_is_unchanged`, F-05 `test_unknown_options` (36 cases, read from `arguments.json` of ARG.2), F-06 `test_use_version_after_the_word_is_forwarded`, F-07 `test_odd_arguments`, F-11 `test_streams_and_interrupts` (5 cases; `pty_session` of `shell_matrix.py` for the terminal; Ctrl-Break and "end the installed OCX" on Windows). Expected environment: the inherited one plus exactly the rows of C-013. F-01 and F-11 carry the `smoke` marker.
  - Test: red against today's build. RULES
  - Commit subject: `test: a started ocx gets the command line as it was typed`
- [x] **Step TF.2:** Check 2, what comes back
  - Files: `test/tests/test_use_version_result.py`, `test/lint/test_deprecated_spellings.py`
  - Covers: C-006, C-025, S-033
  - Details: Two real builds. F-02 `test_result_equals_a_direct_start`: for each command in B's `cli.json` (from the generator of B, TM.1) its help, one unknown option and one valid call; the valid calls stand in a table, and a command without a row fails. F-04 `test_unknown_words_reach_the_started_version`, F-08 `test_older_spellings_reach_the_started_version` (3 cases), F-09 `test_informational_calls` (7 cases), F-10 `test_json_usage_error_is_the_started_versions`, and `test_usage_error_names_both_versions`. Compared are stdout, stderr and exit code with a direct start of B; only the one note line of C-025 is removed, by exact match. Both runs use a fresh copy of one home. The second file gets one pair, the older spelling of `index catalog` in exactly this module, because the check types it to compare both builds.
  - Test: red against today's build. RULES
  - Commit subject: `test: a command answers as if the chosen ocx had been started directly`
- [x] **Step TF.3:** Check 3, any input
  - Files: `test/tests/test_use_version_generated.py`
  - Covers: C-005
  - Details: F-03 `test_generated_lines_arrive`: lists from a fixed seed over known options, unknown options in four spellings, both forms of `--use-version`, `--`, odd values and command words. The expected list is computed by a second, independent reading in Python, not by calling OCX. The installed OCX never reports a usage error about the rest; lines with the word `self` or with `--global` are the one exception and are asserted as such. At least 300 lines, the seed in the failure text.
  - Test: red against today's build. RULES
  - Commit subject: `test: generated command lines lose only --use-version`

#### SW: the handover is switched on

One pipeline, merged as a whole. Between its steps the branch is allowed to be half done; the feature
branch never sees that state. The golden tests of the schema and of the SDKs are red from SW.1 to SW.8, which
regenerates them; each other step is green on its own tests. If SW ends `failed`, nothing of it is merged and `ocx` behaves as before.

- [x] **Step SW.1:** The strict readers accept the key and the table
  - Files: `crates/ocx_project/src/config.rs`, `crates/ocx_project/src/lock.rs`, `crates/ocx_project/src/resolve.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_project/src/mutate.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_project/src/hook.rs`, `crates/ocx_package_manager/src/tasks/toolchain_drift.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/command/toolchain_env.rs`, `crates/ocx_cli/src/command/status.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`
  - Covers: C-002, C-003, S-003, S-004
  - Details: Four places decide together and change together, or a command would accept the key and drop or ignore it: the raw twin of the config (as a free value, so that a number gets the slug `use_version_invalid`), the raw twin and the writer of the lock, both tests for a stale lock (`is_current`, and `declarations` behind `bind`, which `pull`, `upgrade`, the composer and the drift check use), and the "nothing changed" test of `save`. `build_lock` carries `[self]` over. The parser knows no home, so every caller that loads `$OCX_HOME/ocx.toml` refuses the key there (the listed files under `ocx_cli`), through one function of the config type. The line below `[tools]` keeps its error plus one sentence. `declaration_hash` does not change.
  - Test: `use_version_key_is_validated`, `unknown_self_fields_survive_a_rewrite` (through every path that saves a lock, `ocx pull` included), a stale `[self]` seen by both tests; the two CW.2 tests turned around.
  - Commit subject: `feat(project): use-version in ocx.toml and the self table in ocx.lock`
- [x] **Step SW.2:** The option, the variable, and what children inherit
  - Files: `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/app/env_flags.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/exec_env/registry_tests.rs`, `crates/ocx_package_manager/src/exec_env/compose_tests.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/src/app/seam.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/command/exec.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_cli/src/command/launcher/exec.rs`, `crates/ocx_cli/src/command/launcher/shim.rs`, `crates/ocx_package_manager/src/exec_env/adapter_tests.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`
  - Covers: C-005, C-007, C-013
  - Details: `--use-version` in the command tree for help, completion and `cli.json`; `OCX_USE_VERSION` with its own text for accepted values and its row in `env_flags.rs`, which joins it to the option in `cli.json`. `Spawn` gets one field with three values; four places build a `Spawn`. The table of C-013 for Layer, Isolate and Clean, with the three texts of a call choice (tag with the digest that was looked up, a typed digest as typed, a bare tag that needed no lookup), the `PATH` row of the running version below every composed directory, recorded like the others. The six command files are the other callers that start a child; each names the new field. Two tests pin lists that the option and the variable extend: the argument agreement (more lines are refused as typed, because the option now stands in the command tree) and the variables that are refused where they are read.
  - Test: `ocx_writes_no_public_variable_but_the_pin_into_a_child` keeps its meaning and gets a twin with a call choice; `--isolate` removes the `PATH` row again in two levels of nesting; the row never appears in `ocx env`.
  - Commit subject: `feat(cli): --use-version and OCX_USE_VERSION`
- [x] **Step SW.3:** Replace this process with another OCX
  - Files: `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/launch/child_process.rs`, `crates/ocx_package_manager/src/launch.rs`, `crates/ocx_package_manager/Cargo.toml`, `crates/ocx_package_manager/BUILD.bazel`, `Cargo.toml`, `Cargo.lock`
  - Covers: C-011, C-013, C-016
  - Details: `hand_over`. It takes `OsStr` arguments, inherits the environment, changes only the rows of C-013, raises the depth and writes no launch record. Unix: exec, `ETXTBSY` again for at most 1 s. Windows: create the program inside a job object that ends it with the waiting OCX, pass on only the standard handles, ignore every console event, exit with the code of the program. The launcher does all of this in `crates/ocx_shim/src/main.rs`; today's `child_process.rs` handles only Ctrl-C. Failure is 74 with path and version. The message at depth 32 names the last two versions.
  - Test: from a small helper process, because exec replaces the test: arguments that are not UTF-8, 74 for a missing and for a not executable file, 78 at depth 32. `task cross:build` for `x86_64-pc-windows-gnullvm` compiles the Windows half; that it works is proven only in CI. RULES
  - Commit subject: `feat(package-manager): hand a command line over to another ocx`
- [x] **Step SW.4:** Decide before anything is parsed
  - Files: `crates/ocx_cli/src/main.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/seam.rs`, `crates/ocx_cli/src/command/toolchain_env.rs`, `crates/ocx_console/src/options/color_mode.rs`, `crates/ocx_package_manager/src/tasks/update_check.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_cli/src/command/exec.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_cli/src/command/launcher/exec.rs`, `crates/ocx_cli/src/command/launcher/shim.rs`, `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`
  - Covers: C-006, C-009, C-010, C-012, C-014, C-024
  - Details: `main` becomes synchronous: take the marker, build the runtime, run. There is still exactly one `app::finish(` and one `.finish(`. The decision stands at the top of `App::run`, ahead of the colour mode, the removed spellings and the plugins. What it decided has to reach the commands (SW.5, UPD.2): `run_from` takes it as a value, the seam passes "nothing chosen", and `Context` keeps it together with the arguments as they were typed. The state of a parent OCX is taken over first, with the functions that `try_init` uses (`narrowing()` and `with_policy_inputs`); installing it twice is safe, the first call wins. Below a credential helper that state means offline, as today. So a version that is missing gives 81 there and is never downloaded: otherwise a download that asks the helper for credentials would start the next download. The project is found with `ConfigLoader::project_path`. The context for a download holds the configured index sources (CW.3, from `index_sources()`, the list that `ocx pull` uses), runs no update check, no refresh, no drift hint, and does not enforce `required` and `requires.ocx` of the managed config. One debug line names version, reason and path. Exit 74, 78 and 81 name the source of the choice and the version. `run_handoff` sets the marker. The colour mode reads `args_os`. Errors that stop here use the same boundary as every other error. The version query after a download carries the state `installed`, because the start log counts queries by it. A number that contradicts the lock is reported as that (65) before the lower limit (78): S-039 says so, and the limit was already checked on the locked number.
  - Test: the smoke rows S-001, E-01, F-01, F-11 and S-006 turn green. RULES
  - Commit subject: `feat(cli): a project and a call can choose the ocx version`
- [x] **Step SW.5:** Commands that write the lock write `[self]`
  - Files: `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/app/project_context.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_project/src/mutation.rs`, `crates/ocx_project/src/resolve.rs`, `crates/ocx_package_manager/src/mutate.rs`, `test/tests/test_use_version_lock.py`, `test/tests/test_use_version.py`
  - Covers: C-003, C-017, C-018, S-022, S-032, S-042, S-049
  - Details: This moved here from the ADR's step P3.1: without it a project with the key could never get a usable lock. All five commands use `self_entry`. The key is read again under the lock on the project files; the check in `MutationGuard::commit` compares only the hash of the tools today and has to compare the key too. `ocx add` and `ocx upgrade` return early when no tool changes; they must not skip a drifted `[self]` silently. `ocx update NAME` with only `[self]` drifted exits 65. A plain `ocx update` keeps the locked OCX until UPD is merged.
  - Test: `test_lock_follows_the_key`, `test_key_edited_during_the_handover`, `test_reading_commands_refuse_a_stale_self`, `test_lock_without_use_version_is_read_by_previous_release`. RULES
  - Commit subject: `feat(cli): ocx lock records the ocx version of the project`
- [x] **Step SW.6:** List E and the scenarios are green, and each was red for its own reason
  - Files: `test/tests/test_use_version_endless.py`, `test/tests/test_use_version.py`, `test/src/use_version.py`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/marker.json`, `crates/ocx_cli/tests/frozen/version.json`, `test/lint/frozen_checksums/ocx_cli.json`, `crates/ocx_package_manager/src/tasks/update_check.rs`
  - Covers: C-006, C-009, C-010, C-011, C-013, C-016, C-026, S-034
  - Details: Fix the code until both modules are green. E-07 lacks its hook case and S-032 the rows of `ocx update --self`; both are named in the test as missing and join in wave 4. Then break the code once for each row of list E as its column "Seen red by" says, and for the two proofs of C-009, and show that the row turns red. To save builds: one uncommitted patch with all of them, chosen by a variable, one build, `OCX_COMMAND` pointed at it. The report has one line for each row: mutation, test, first failing assertion. The patch is not committed. Assertions of TE and TS change only when the ADR says otherwise, and the report names each change. One row stays red until wave 4: `--global update --self` of the error table, because UPD.1 adds the flag. The four error cases of E-08 also compare that the message names the source and the version, as C-024 demands. `ocx self update` does not ask the running file for its own version: E-10 counts every start.
  - Test: `uv run pytest tests/test_use_version_endless.py tests/test_use_version.py`. RULES
  - Commit subject: `test: every rule against an endless handover was seen to fail`
- [x] **Step SW.7:** List F is green, and each row was red for its own reason
  - Files: `test/tests/test_use_version_arrival.py`, `test/tests/test_use_version_result.py`, `test/tests/test_use_version_generated.py`, `test/src/use_version.py`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/pre_read.rs`, `crates/ocx_cli/src/app/refusal.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_cli/src/app/boundary.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`
  - Covers: C-005, C-011, C-025, S-033
  - Details: The note of C-025 and the help line for `--use-version` behind the command word. Then the same proof as in SW.6 for each row of list F, separately for each of the three files: a mutation that only one check sees is wanted, not a fault. Assertions of TF change only when the ADR says otherwise, and the report names each change. The line is printed at the one place where every exit code of the process passes, after the error line.
  - Test: `uv run pytest` over the three files, each reported on its own. RULES
  - Commit subject: `feat(cli): a rejected command line names the ocx that ran and why`
- [x] **Step SW.8:** Generated files, and the time of a handover
  - Files: `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**`, `crates/ocx_sdkgen/tests/golden/**`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/exit-codes.md`, `website/src/content/docs/reference/project-file.md`, `website/src/content/docs/reference/command-line/**`, `test/tests/test_use_version.py`, `.claude/artifacts/adr_ocx_version_selection.md`, `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/src/java/tables.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_project/src/lock.rs`, `crates/ocx_schema/tests/schema_outputs.rs`
  - Covers: C-005, C-007, C-024
  - Details: Regenerate. `ledger.toml` stays as it is: everything here is an addition. The measurement: 50 alternating calls with and without a handover, medians written as a property of the test report, so that CI answers for macOS and Windows. The test asserts only that both run; the budget of the ADR is judged by a person from the numbers. The Linux numbers go into the ADR. Two tests of the generator hold the number of public variables, which grows by one. One message of the error table is reworded so that the page passes the check of the product name. The `[self]` table is the one open object of the lock: its schema declares the later fields, and the lane names it as an exemption of its own.
  - Test: golden tests, `task contract:lint`, `task website:reference:check`.
  - Commit subject: `chore: generated documents for the choice of the ocx version`

#### UPD: `ocx update` moves OCX

- [x] **Step UPD.1:** `--self` and `--no-self`, and which entries move
  - Files: `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/project_context.rs`, `test/tests/test_use_version_lock.py`, `test/tests/test_use_version.py`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command.rs`
  - Covers: C-018, C-024, S-023, S-032
  - Details: Both tables of C-018. The two new errors (64). `--check` answers for OCX as well: 88 when it would move, nothing installed, no handover. The row `--global update --self` of the error table turns green here. The commands that write the lock pass on whether they move OCX.
  - Test: `test_update_moves_exactly_the_named_entries`, `test_update_check` without its report rows. RULES
  - Commit subject: `feat(cli): ocx update moves the ocx version of the project`
- [x] **Step UPD.2:** The second handover
  - Files: `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/app/use_version.rs`, `test/tests/test_use_version_lock.py`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_cli/src/app/project_context.rs`
  - Covers: C-014, C-018, S-024, S-025
  - Details: Row E-09. The newer version is started with state `resolved` and writes the lock. With that state, and with any call choice, there is no further handover. The start of another version is code of `choose.rs`, so the second handover is written there. The marker keeps the version of the installed OCX as the starter, so a rejected command line names it and not the version in between. The lookup of the digest without an install, and the answer 79 for a digest that left the registry, are in the package manager.
  - Test: `test_update_starts_three_versions_at_most`, with a registry that gives the tag another digest at every second question; seen red with the state ignored, by its count. `test_pruned_version_has_a_way_out`. RULES
  - Commit subject: `feat(cli): the newer ocx writes the lock when it moves`
- [x] **Step UPD.3:** Reports and generated files
  - Files: `crates/ocx_cli/src/api/data/update.rs`, `crates/ocx_cli/src/api/data/lock.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/clean.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_schema/tests/golden/**`, `crates/ocx_schema/contract/lane/**`, `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_sdkgen/tests/golden/**`, `website/src/content/docs/reference/command-line/**`, `test/tests/test_use_version_lock.py`, `crates/ocx_cli/src/api/data/upgrade.rs`, `crates/ocx_sdkgen/src/ir.rs`, `crates/ocx_sdkgen/src/lib.rs`, `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/src/python.rs`, `crates/ocx_sdkgen/src/java.rs`, `crates/ocx_sdkgen/src/java/args.rs`, `crates/ocx_sdkgen/src/java/types.rs`, `crates/ocx_cli/src/command.rs`, `test/tests/test_exec_forwarding.py`, `website/src/content/docs/guides/choose-ocx-version.mdx`, `website/src/content/docs/guides/update-tools.mdx`, `website/src/content/docs/explanation/shell-consent.mdx`
  - Covers: C-019, S-026, S-050
  - Details: The object `ocx` with the names of `BindingChange`, omitted when it does not apply, by the table of C-019. The `--check` verdict counts it. `ocx add` returns early when nothing changes and still has to report the object. `UpgradeReport` holds an update report, so its schema changes although the object is never there. This step owns the help texts of `update`, `lock` and `clean` for this wave; a reworded text needs its row in `ledger.toml`. The generator's own tests hold the number of option pairs, help sentences, files and types of the documents; the flag pair and the two report types raise them. One test of `ocx exec` holds the list of variables that OCX writes into a child; C-013 adds the path of the installed OCX to it. Two pages say what the commands do.
  - Test: `test_update_report_ocx_object`, `test_update_check` complete; golden tests, `task contract:lint`, `task website:reference:check`. RULES
  - Commit subject: `feat(cli): update and lock report the ocx version`

#### CLN: clean and the shared home

- [x] **Step CLN.1:** Keep the OCX of every registered project
  - Files: `crates/ocx_package_manager/src/tasks/clean.rs`, `test/tests/test_use_version_clean.py`, `crates/ocx_package_manager/src/tasks/garbage_collection.rs`, `crates/ocx_package_manager/src/tasks/use_version.rs`, `crates/ocx_package_manager/src/launch/handover.rs`
  - Covers: C-020, S-027
  - Details: Read `[self]` with the tolerant read, also from a lock that the strict reader refuses. `Damaged`, `Malformed` or unreadable keeps everything. Roots: the package of `[self]` and the package of the running OCX. Records without a package go. Another launcher generation stays while the home holds another OCX version. No help text changes here. The collector gets the way to keep one more package; the other two files only open a name to the crate.
  - Test: `test_clean_keeps_the_locked_ocx`, seen red without the new root. RULES
  - Commit subject: `feat(package-manager): ocx clean keeps the ocx version of each project`
- [x] **Step CLN.2:** Two versions share one home
  - Files: `crates/ocx_package/src/resolved_package.rs`, `crates/ocx_package_manager/src/tasks/clean.rs`, `test/tests/test_use_version_clean.py`, `.claude/artifacts/system_design_ocx_version_selection.md`, `crates/ocx_package_manager/src/composer.rs`
  - Covers: C-023, S-031, S-048
  - Details: First read the code behind every row marked "not checked" in design section 11 and write the answer into the row. `resolve.json` ignores unknown fields. A reader that turns out to delete or refuse what a later version wrote is reported before it is changed. One unit test of the composer pinned that `resolve.json` refuses unknown fields; it now says that the field is read past and not written back (C-023, rule 1). The three files of the home that another version may write over stay as they are, because a later form gets a new name.
  - Test: `test_two_versions_share_one_home` with builds A and B, each installing, selecting, rendering and cleaning after the other; `test_launchers_of_a_newer_version_start`. RULES
  - Commit subject: `feat(package): a package file of a later ocx stays readable`

#### HK: the prompt hook

- [x] **Step HK.1:** Consent before anything is read or started
  - Files: `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_project/src/consent.rs`, `test/tests/test_use_version_hook.py`
  - Covers: C-021, C-022, S-030, S-045, S-046
  - Details: The order of C-021, steps 1 to 4. Consent is checked over the bytes of the lock with the entry point of PRJ.3, and `[self]` is read from the same buffer. `OCX_USE_VERSION` replaces only the consent for the version. The project itself still needs its stamp or its grant. A launcher directory counts only when it passes the check of today against the stamp in the home. The hook never downloads.
  - Test: `test_consent_follows_the_lock_bytes`, `test_consent_covers_the_ocx_version` (its last sentence, the project part after `ocx pull`, joins in HK.2), `test_launcher_directory_from_a_clone_is_not_used`, and added by this plan `test_variable_does_not_replace_project_consent`, each with a start log that must stay empty where nothing may start. RULES
  - Commit subject: `feat(package-manager): the prompt asks for consent to another ocx version`
- [x] **Step HK.2:** Take the project part from the version of the project
  - Files: `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_package_manager/src/activation.rs`, `crates/ocx_package_manager/src/launch.rs`, `crates/ocx_shell/src/shell/reconcile/fingerprint.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_cli/tests/frozen.rs`, `crates/ocx_cli/tests/frozen/env.json`, `test/lint/frozen_checksums/ocx_cli.json`, `test/tests/test_use_version_hook.py`, `test/tests/test_use_version_endless.py`, `crates/ocx_config/src/shell.rs`, `crates/ocx_shell/src/shell/hook.rs`, `crates/ocx_setup/src/shims.rs`, `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/launch/handover.rs`, `crates/ocx_package_manager/src/composer.rs`, `crates/ocx_cli/src/app/use_version.rs`, `crates/ocx_cli/src/app/use_version/choose.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_config/src/exec_state/types/tests.rs`, `crates/ocx_config/src/exec_state/types/field_names.golden.json`
  - Covers: C-008, C-021, C-026, S-028, S-029, S-044, S-046, S-052
  - Details: Steps 5 to 7 of C-021: `known_ocx` with the version that `[self]` names; exact start with state `locked`, in the environment of the hook with only the marker changed, captured, ended after 5 s; the lock read again afterwards; one hint, once for each state of the files. The filter: rows without `package` only when `authorizes_project_env()` is true, and every name through `is_reserved_ocx_key` and `is_valid_env_key`. The watch set gets the record file and `OCX_USE_VERSION`; `ocx shell state` reads the same set. The identities for the patch rules come from a lock that parses; without one a debug line says so. The new start site needs its row in the firewall table of `launch.rs`. The hook case of E-07 joins its test. The hook and the command line share the rule for the same version, and a test in `ocx` runs one table through both. The variable joins the values that wake the hook; the shell texts and the nushell gate name them. The row of a lazily loaded tool names its package, so the filter does not take it for a project variable. The recorded shell state keeps the hint of a query without an answer, so a version that hangs is not asked again at every prompt.
  - Test: `hook_report_is_filtered` with one case for each part of the filter, among them a project variable under a `namespaces` grant; added by this plan `test_record_of_another_version_at_the_prompt` (S-039 through the hook, the start log stays empty); a home that is not the default one reaches the query; the rest of `test_consent_covers_the_ocx_version`, `test_hook_takes_the_project_part`, `test_hook_hints_once_without_a_request`, `test_lock_changed_during_the_query`, the fourth case of `test_entry_points_with_variable`. The time of the query is a property of the test report, as in SW.8. RULES
  - Commit subject: `feat(cli): the prompt shows the tools of the project's ocx version`

#### DOC: pages, rules, records

- [x] **Step DOC.1:** Tell users
  - Files: `website/src/content/docs/guides/choose-ocx-version.mdx`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/guides/lock-and-reproduce.mdx`, `website/src/content/docs/guides/update-tools.mdx`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/clean-up.mdx`, `website/src/content/docs/guides/work-offline.mdx`, `website/src/content/docs/guides/corporate-mirror.mdx`, `website/src/content/docs/explanation/project-toolchain.md`, `website/src/content/docs/explanation/shell-consent.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`, `website/src/content/docs/explanation/launcher-forwarding.md`, `website/src/content/docs/explanation/managed-configuration.md`, `website/src/content/docs/integration/unattended-ci.mdx`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/troubleshooting/shell.mdx`, `website/src/content/docs/stability.md`, `website/src/content/docs/guides/vendor.mdx`
  - Covers: C-002, C-007, C-018, C-021, C-023
  - Details: One new how-to page "Choose the OCX version", linked from the others. It says: how to set and update it, `none`, that `ocx version` and help answer with the project's version, that reports follow that version, what a machine without a network needs, `OCX_USE_VERSION=none` for shell start files and for CI jobs that check out code of strangers, that a canary can vanish, that the home belongs outside the checkout, because OCX trusts what is in it, and that a registry mirror for `ocx.sh` also needs a mirror of the index. The managed config page: `required = true` together with `requires.ocx`, and what happens without it. `stability.md`: the nine frozen items in the words of a reader, the rule for one home and several versions. No migration text, no version history. The vendor guide lists the variables that a vendored launcher unsets; the marker joins it.
  - Test: `task website:build`, `task website:check`. The commands of the new page run in INT.4, because UPD, CLN and HK are built at the same time.
  - Commit subject: `docs(website): choose the ocx version of a project or a call`
- [x] **Step DOC.2:** Agent rules and decision records
  - Files: `agentic/rules/arch-principles.md`, `agentic/rules/subsystem-cli.md`, `agentic/rules/subsystem-cli-commands.md`, `agentic/rules/subsystem-package-manager.md`, `agentic/rules/subsystem-file-structure.md`, `agentic/rules/subsystem-interface-contract.md`, `agentic/rules/subsystem-launcher.md`, `agentic/rules/subsystem-tests.md`, `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/adr_exec_env_model.md`, `.claude/artifacts/adr_unified_launcher.md`, `.claude/artifacts/adr_self_update_handoff.md`
  - Covers: C-005, C-013, C-015, C-016, C-023
  - Details: The rule for new root options (`--name=value`, no short letter with a value), the rule for files in the home, the start log and the second build for test authors. Pins K4 (one more key) and K18 in the interface freeze record, one dated note in each of the three amended records. The renders are made in INT.1.
  - Test: none, INT.1 runs `task agentic:check` and `task claude:tests`.
  - Commit subject: `chore: agent rules and records for the choice of the ocx version`

### Integration and review

Not in the table. The orchestrator runs these steps on the feature branch after wave 4.

- [x] **Step INT.1:** One test over two pipelines, counts, generated files, renders
  - Files: `test/tests/test_use_version_clean.py`, `test/SUITE_FLOOR`, `test/CASE_FLOOR`, `test/LINT_FLOOR`, `test/limits/**`, `test/scoped_rows.toml`, `scripts/bazel_gate_proofs.py`, `.claude/rules/**`, `.opencode/**`, `.codex/**`, `.agents/skills/**`, `grimoire.lock`, and the files of [Generated files](#generated-files), `scripts/suite_census.py` (its count of skip markers rises by one: `test_streams_and_interrupts` has one case for Unix only and one for Windows only, so each system runs its own; ruled by the coordinator)
  - Covers: S-020, C-015, C-020
  - Details: `test_launchers_survive_update_and_clean` needs UPD and CLN. The number of acceptance modules rises by nine: `endless`, `use_version`, `arrival`, `result`, `generated`, `lock`, `clean`, `hook`, `tools`. It stands as a constant and in two literals of `bazel_gate_proofs.py`. The same file counts libraries, programs, tests, doc tests and file groups under `crates/`; two test targets come from CW.4 and the pairs of build B from TM.1. Floors are raised to the measured counts. Run every generator again and expect no difference.
  - Commit subject: `chore: counts and generated files for the choice of the ocx version`
- [x] **Step INT.2:** Build the six launcher binaries again
  - Files: `crates/ocx_store/src/shims/**`, `crates/ocx_store/src/shim.rs`
  - Covers: C-016
  - Details: With `task rust:shim:build TARGET=<triple>` for each target, or from the artifacts of `launcher-build.yml` once the branch is pushed. `zig` is not on this host's `PATH`; the task names the version it needs. The binaries are not the same byte for byte on every build; the recorded checksums are those of the committed files. The largest is 592.5 KiB today, the budget is 640 KiB.
  - Test: `cargo test -p ocx_store`, `scripts/launcher_blob_check.sh`, one launcher of each kind started on Linux.
  - Commit subject: `chore: launchers built with the shared depth rule`
- [x] **Step INT.3:** Gate of the series
  - Covers: every contract
  - Details: `task verify:scoped --force`; the nine new modules once through Bazel and once through pytest, then `test_self_update.py`, `test_self_activate.py`, `test_shell_activation.py`, `test_shell_reconcile*.py`, `test_clean*.py`, `test_plugin_dispatch.py`; the five parts of the lint job (`task ci:lint`, lock, baseline, secrets, `workflows:lint`); `task contract:lint`; `task claude:tests`; `task website:build` and `website:check`; `task satellite:verify` after a fetch. No full `task verify`: CI is the full gate.
- [x] **Step INT.4:** Other tools against a project with the key
  - Covers: the last line of the ADR's validation list
  - Details: By hand with local copies, nothing is changed there: `setup-ocx`, `rules_ocx`, `find_ocx`, the dev container feature. For each: does it start `ocx`, which version answers, does it read a report that now holds the object `ocx`. The results go into the ADR. Then every command of the new documentation page is run once against the build.
- [x] **Step INT.5:** Review
  - Covers: C-009, C-011, C-021, C-022
  - Details: `/hex-review` over the series, with a security seat for the four contracts named here (validation list of the ADR). ENS and HK are reviewed on their own before they land.

### Refinement round 1

After the closing review: one blocking finding, eleven warnings, nine suggestions, eight behaviours without an acceptance test. Five packages with disjoint files; every fix has a test that was red before it. The contracts are in the ADR, scenarios S-053 to S-070.

| Package | Content | Files beside the plan's |
|---|---|---|
| Choosing and fetching | Unreadable variables in the download, a form of the key from a later release, no home directory, the way out in the message, warnings once, the lower limit for a pre-release with a dot | `crates/ocx_env/src/{left_out,lib,vars}.rs`: the row of a variable says whether the download needs its value. `agentic/rules/subsystem-{cli,cli-commands,interface-contract}.md` and their renders name the new property |
| Prompt | Consent before any read of `[self]`, unknown value of `activate`, later form of the key, `ocx lock` as the hint for a stale lock of another version | `crates/ocx_package_manager/src/launch.rs`: the error keeps the exit status of the asked version |
| Frozen part | A reader for every recorded result, the two command lines between versions | `crates/ocx_package_manager/src/lib.rs`: one more name in an existing `pub use` |
| Update, status, clean | A row for OCX in the plain output, the text of the lock verdict, the record of a version that is installed again during `ocx clean` | none |
| Documents | Six corrected statements, the new behaviours | `crates/ocx_env/src/vars.rs`: the text of `OCX_BINARY_PIN` |

Changed expected values, each because a ruling changes the behaviour: `hook_and_command_line_choose_the_same_version` counts one more lock and two agreements more (a damaged lock is reported ahead of a text that cannot be read), `activate_mode_reads_a_later_file` tells an unknown value from an absent key.

Left as it is: `0.8@sha256:A` changed to `0.8` between the choice and the write of the lock can keep digest A. The started version cannot tell a typed digest from a looked-up one, and one more field in the handover marker would be frozen for it. `ocx update` mends it.

### Refinement round 2

After the second review: no blocking finding, eight warnings, five suggestions, and three decisions without a complete test. Three packages with disjoint files; every fix has a test that was red before it. The contracts are in the ADR, scenarios S-071 to S-083.

| Package | Content | Files beside the plan's |
|---|---|---|
| Choosing and fetching | A row of the variable table says what an unreadable value does, the test over all public variables, a managed config that is left out, kept-back warnings, the way out for each choice, a cut long text | `crates/ocx_util/src/diagnostics.rs`: warnings can be held; `crates/ocx_config/src/lib.rs`: a warning that is printed once does not count while it is held |
| Prompt | A digest pin with a typing error, the raw text of the key, `ocx lock` only for `lock_stale` | `crates/ocx_package_manager/src/launch.rs`: the error keeps the output of the asked version |
| Update and clean | The closing line of a real update, the marker of a release candidate, the window in `ocx clean`, one note about a missing trust policy | `crates/ocx_package_manager/src/tasks/auto_verify.rs`: the note about a missing trust policy stood twice when `ocx update` moves OCX. On `origin/main` it stands once for a tool |

Decided here:

- The published field `on_invalid` stays as it is. A path or a free text has no value outside its grammar, so its row says `default` as before.
- The managed config that is left out stands in the error itself, so `--format json` has it. Warnings that are kept back go to stderr.
- The unreadable `OCX_AUTH_<registry>_TYPE` stays anonymous with a warning. It can only lose a credential, and every command reads it that way.

Changed expected value, because ruling 7 changes the behaviour: `a_program_that_cannot_be_started_is_one_error` expects the way out for the variable.

### After the first CI run

macOS and Windows ran the acceptance suite for the first time. No fault of the handover itself; one product line and five faults of the harness.

| Cause | Fix |
|---|---|
| macOS and Windows report the running file as it was started, for example through `current`. Linux reports the real file | Every comparison of the running file was read: all but one compare the file, not the text. The fallback of `OCX_BINARY_PIN` named the path of the start and now names the real file. The start log of the testing build writes the real path, in one place |
| A copy of a prepared home made a junction before its target existed | Directories first, then links, then the rights of the directories |
| The compiled stand-in wrote its record beside itself, and an installed copy lies in the store | The settings file names the record always |
| `ocx.toml` and `ocx.lock` of a test had the line ends of Windows, so a replaced table was not found | Written with the line ends of OCX, and the test says that the lock really changed |
| Two expectations took a line end or a path as Linux writes it | One pattern takes both line ends; paths are compared as JSON text and as Git Bash write them |

Proof on Linux, thrown away afterwards: a small library that lets the test binaries see their own path as it was started, and a pytest plugin with compiled stand-ins, Windows line ends and links that need an existing target. Both were red with the former state.

One Windows shard did not end. `test_two_versions_share_one_home` lists every file of the home, and `os.walk` goes into a junction, so it went round `package -> refs/symlinks -> current -> package`. With links entered, the same line does not end on Linux either. The list now keeps a link as an entry and does not go into it.

| Cause | Fix |
|---|---|
| A hang did not become a failure: starts through `OcxRunner` had no limit, and the suite's deadline did not end the process on Windows | In the `test_use_version*` modules every start through `OcxRunner` ends after 120 s with its command in the message, setup included. A test that runs for 80 % of the deadline fails with the stack of every thread, and the next test runs. At 95 % the process is ended in a way that does not depend on the exit code of its libraries |
| Each compiled helper had a lock of its own, so two first compiles could install the Rust toolchain at once and break each other | One lock for every compiled helper |

Files outside the lists of the plan: `test/src/runner.py` (the limit), `test/tests/fixtures/cosign.py` (a limit for its one start of OCX), `test/lint/test_conftest_hooks.py` (tests of the deadline).

### The step that needed the owner

It stands outside the table and no other step needs it.

- [x] **Step OWN.2:** Build B in the Linux job of a pull request. The owner allowed the edit of this one file on 2026-12-31
  - Files: `test/taskfile.yml`
  - Covers: list F, list E
  - Details: `.build-binaries` builds and publishes two more labels, `//crates/ocx_cli:ocx_next` to `test/bin/ocx-next` and `//crates/ocx_schema:ocx_schema_bin_next` to `test/bin/schema/ocx_schema_next`, the paths that `second_build()` reads when `CI` is set. `acceptance.yml` uploads the whole directory `test/bin` and each shard sets the executable bit of every file in it, so no workflow changes. With a warm cache the task takes about 3 s longer (median of four runs in turns: 8.2 s against 6.1 s, on a busy machine). The smoke job of a pull request receives the file `ocx` only and builds nothing.

No other step needs `.github/`, `taskfiles/`, `Taskfile.yml`, `taskfile.yml`, `build.rs`,
`.cargo/config.toml`, licence files or `*.schema.json`.

### What only CI can prove

This host is plain Linux. The step reports say "not proven here" for:

| Claim | Where it is proven |
|---|---|
| Windows: `hand_over`, job object, Ctrl-C, Ctrl-Break, exit code, "end the installed OCX" (F-11) | Windows leg of the pull request (`smoke`), deep run for the rest |
| Windows: compiled stand-in, starter and marker remover (TM.3, TM.4, S-021) | the same |
| macOS: replacing the process, quarantine of a downloaded program | macOS leg, deep run |
| Lists E and F complete on macOS and Windows | deep run |
| Windows: a word that is no text is refused and causes no panic, the output of a batch file plugin, a program with a denied execute right | deep run |
| Time of a handover on macOS and Windows, prompt query under 5 s on Windows | test report of the deep run, read by a person, written into the ADR |
| Six launcher binaries equal their source | `launcher-build.yml` |
| Skip counts and floors for macOS, Windows and the release binaries | `test/limits/**` after the first run. Counted here: 1 new skip on Linux and on macOS, 3 on Windows, 1 in the `smoke` selection of macOS and of Windows each, 564 in each release set. `test_use_version_release.py` runs with a release binary |

The five smoke rows of the ADR start only the stand-in or the build under test, never build B, because the
Linux smoke job of a pull request receives the file `ocx` and nothing else.

## Traceability

### Contracts

| Contract | Steps |
|---|---|
| C-001 | CW.1 |
| C-002 | CW.2, TS.1, SW.1, DOC.1 |
| C-003 | CW.2, PRJ.1, SW.1, SW.5 |
| C-004 | CW.2, PRJ.1, TS.1 |
| C-005 | CW.3, ARG.1, ARG.2, TF.1, TF.3, SW.2, SW.7, SW.8, DOC.2 |
| C-006 | CW.3, DEC.1, TE.1, TS.1, TF.2, SW.4, SW.6 |
| C-007 | TS.1, SW.2, SW.8, DOC.1 |
| C-008 | ENS.1, ENS.3, TS.2, HK.2 |
| C-009 | CW.3, ENS.2, ENS.3, TM.5, TE.2, TS.2, SW.4, SW.6, INT.5 |
| C-010 | DEC.1, TE.1, TS.1, SW.4, SW.6 |
| C-011 | CW.3, LCH.1, TM.4, TE.1, TE.2, TF.1, SW.3, SW.6, SW.7, INT.5 |
| C-012 | CW.3, TE.2, TS.1, SW.4 |
| C-013 | LCH.1, TE.1, TS.1, TF.1, SW.2, SW.3, SW.6, DOC.2 |
| C-014 | CW.3, ENS.3, ENS.4, LCH.1, TE.2, SW.4, UPD.2 |
| C-015 | LCH.2, DOC.2, INT.1 |
| C-016 | LCH.3, TE.2, SW.3, SW.6, DOC.2, INT.2 |
| C-017 | DEC.2, SW.5 |
| C-018 | ENS.3, SW.5, UPD.1, UPD.2, DOC.1 |
| C-019 | UPD.3 |
| C-020 | CLN.1, INT.1 |
| C-021 | HK.1, HK.2, DOC.1, INT.5 |
| C-022 | PRJ.3, HK.1, INT.5 |
| C-023 | CLN.2, DOC.1, DOC.2 |
| C-024 | CW.3, CW.4, ENS.2, ENS.3, TS.2, SW.4, SW.8, UPD.1 |
| C-025 | TF.2, SW.7 |
| C-026 | CW.4, PRJ.2, ARG.2, SW.6, HK.2 |

### Scenarios

`UV`, `UE`, `UF`, `UL`, `UH` and `UC` are the test files as the ADR names them. A test written in TS, TE or TF is red until SW.

| Scenario | Test | Written in | Green in |
|---|---|---|---|
| S-001 | `UV::test_project_version_answers` | TS.1 | SW.6 |
| S-002 | `version_spec_round_trip` | CW.1 | CW.1 |
| S-003 | `use_version_key_is_validated` | SW.1 | SW.1 |
| S-004 | `unknown_self_fields_survive_a_rewrite` | SW.1 | SW.1 |
| S-005 | `tolerant_read_finds_the_version` | PRJ.1 | PRJ.1 |
| S-006 | `UV::test_conflict_is_refused` | TS.1 | SW.6 |
| S-007 | `pre_read_agrees_with_clap` | ARG.2 | ARG.2 |
| S-008 | `new_root_values_need_an_equals_sign` | ARG.2 | ARG.2 |
| S-009 | `decide_matches_the_table` | DEC.1 | DEC.1 |
| S-010 | `UV::test_bad_variable` | TS.1 | SW.6 |
| S-011 | `UV::test_record_is_only_a_cache` | TS.2 | SW.6 |
| S-012 | `UV::test_foreign_package_is_never_started` | TS.2 | SW.6 |
| S-013 | `UV::test_same_number_outside_the_store_runs` | TS.1 | SW.6 |
| S-014 | `UE::test_two_builds_one_number` | TE.1 | SW.6 |
| S-015 | `marker_text_form` | LCH.1 | LCH.1 |
| S-016 | `UE::test_marker_for_this_file_runs` | TE.2 | SW.6 |
| S-017 | `UV::test_child_environment` | TS.1 | SW.6 |
| S-018 | `UV::test_bare_ocx_below_a_tool` | TS.1 | SW.6 |
| S-019 | `UE::test_self_update_inside_a_project` | TE.2 | SW.6 |
| S-020 | `UC::test_launchers_survive_update_and_clean` | INT.1 | INT.1 |
| S-021 | `UE::test_depth_ends_a_forced_loop` | TE.2 | SW.6 |
| S-022 | `UL::test_lock_follows_the_key` | SW.5 | SW.5 |
| S-023 | `UL::test_update_moves_exactly_the_named_entries` | UPD.1 | UPD.1 |
| S-024 | `UL::test_update_starts_three_versions_at_most` | UPD.2 | UPD.2 |
| S-025 | `UL::test_pruned_version_has_a_way_out` | UPD.2 | UPD.2 |
| S-026 | `UL::test_update_report_ocx_object` | UPD.3 | UPD.3 |
| S-027 | `UC::test_clean_keeps_the_locked_ocx` | CLN.1 | CLN.1 |
| S-028 | `UH::test_hook_takes_the_project_part` | HK.2 | HK.2 |
| S-029 | `UH::test_hook_hints_once_without_a_request` | HK.2 | HK.2 |
| S-030 | `UH::test_consent_follows_the_lock_bytes` | HK.1 | HK.1 |
| S-031 | `UC::test_two_versions_share_one_home` | CLN.2 | CLN.2 |
| S-032 | `UV::test_use_version_error_table` | TS.2 | SW.6; the rows of `ocx update --self` in UPD.1 |
| S-033 | `UF::test_usage_error_names_both_versions` | TF.2 | SW.7 |
| S-034 | `frozen_fixtures_are_read`, `test/lint/test_frozen_version_fixtures.py` | PRJ.2 | PRJ.2, ARG.2, SW.6 |
| S-035 | `UV::test_lower_limit_ignores_the_suffix` | TS.2 | SW.6 |
| S-036 | `UV::test_offline_and_frozen` | TS.2 | SW.6 |
| S-037 | `UV::test_handover_prints_nothing` | TS.1 | SW.6 |
| S-038 | `UV::test_parent_policy_reaches_the_decision` | TS.2 | SW.6 |
| S-039 | `UV::test_record_does_not_skip_the_checks` | TS.2 | SW.6 |
| S-040 | `UV::test_required_config_does_not_block_the_download` | TS.2 | SW.6 |
| S-041 | `UV::test_other_build_is_not_replaced` | TS.1 | SW.6 |
| S-042 | `UL::test_key_edited_during_the_handover` | SW.5 | SW.5 |
| S-043 | `self_digest_must_match_the_declared_one` | PRJ.1 | PRJ.1 |
| S-044 | `UH::test_lock_changed_during_the_query` | HK.2 | HK.2 |
| S-045 | `UH::test_launcher_directory_from_a_clone_is_not_used` | HK.1 | HK.1 |
| S-046 | `UH::test_consent_covers_the_ocx_version` | HK.1 | HK.1, HK.2 |
| S-047 | `UV::test_launchers_below_a_tool` | TS.1 | SW.6 |
| S-048 | `UC::test_launchers_of_a_newer_version_start` | CLN.2 | CLN.2 |
| S-049 | `UL::test_reading_commands_refuse_a_stale_self` | SW.5 | SW.5 |
| S-050 | `UL::test_update_check` | UPD.3 | UPD.3 |
| S-051 | `UV::test_publisher_check_applies` | TS.2 | SW.6 |
| S-052 | `hook_report_is_filtered` | HK.2 | HK.2 |

### Rows of lists E and F

"Red" names both red runs: against today's build when the test is written, and against its own mutation
(column "Seen red by" of the ADR).

| Row | Written in | Green in | Red |
|---|---|---|---|
| E-01, E-02, E-03, E-04, E-05 | TE.1 | SW.6 | TE.1, SW.6 |
| E-06, E-08, E-10, E-11, E-12, E-13 | TE.2 | SW.6 | TE.2, SW.6 |
| E-07, three cases | TE.2 | SW.6 | TE.2, SW.6 |
| E-07, hook case | HK.2 | HK.2 | HK.2 |
| E-09 | UPD.2 | UPD.2 | UPD.2 |
| F-01, F-05, F-06, F-07, F-11 | TF.1 | SW.7 | TF.1, SW.7 |
| F-02, F-04, F-08, F-09, F-10 | TF.2 | SW.7 | TF.2, SW.7 |
| F-03, unit half | ARG.1 | ARG.1 | ARG.1 |
| F-03, generated lines | TF.3 | SW.7 | TF.3, SW.7 |


### The owner's demands

| Demand | Rows | Test file |
|---|---|---|
| Flag and variable together | E-01 | `test_use_version_endless.py` |
| Every combination of flag, variable, project, installed | E-02, S-009 | `test_use_version_endless.py`, unit test in `app/use_version.rs` |
| Tag that is not the reported version, two builds with one version | E-03, S-014 | `test_use_version_endless.py` |
| Each value form, in flag and variable | E-04 | `test_use_version_endless.py` |
| Tool that calls `ocx`: same project, second project, back | E-05, S-047 | `test_use_version_endless.py`, `test_use_version.py` |
| Started version older than 0.7.0 | E-06 | `test_use_version_endless.py` |
| Project launcher, package launcher, plugin, shell hook | E-07 | `test_use_version_endless.py`, hook case in HK.2 |
| Missing, damaged, not executable | E-08 | `test_use_version_endless.py` |
| Check 1, what arrives | F-01, F-05, F-06, F-07, F-11 | `test_use_version_arrival.py` |
| Check 2, what comes back | F-02, F-04, F-08, F-09, F-10 | `test_use_version_result.py` |
| Check 3, any input | F-03 | `test_use_version_generated.py`, unit test in `app/pre_read.rs` |
| Unknown command, subcommand, value | F-04 | `test_use_version_result.py` |
| Unknown option in four spellings, two places, with companions | F-05 | `test_use_version_arrival.py`, `frozen/arguments.json` |
| `--use-version` after the command word or `--` | F-06 | `test_use_version_arrival.py` |
| Empty arguments, spaces, quotes, line breaks, `--`, not UTF-8 | F-07 | `test_use_version_arrival.py` |
| Removed, renamed, older form | F-08 | `test_use_version_result.py` |
| `ocx` alone, help, version, completion, plugin | F-09 | `test_use_version_result.py` |
| `--format json` with a usage error | F-10 | `test_use_version_result.py` |
| Input from a pipe, terminal, Ctrl-C, signal to the installed OCX alone | F-11 | `test_use_version_arrival.py` |
| A handover prints nothing | S-037 | `test_use_version.py` |
| Shape of the key and `[self]` never changes after 0.7.0 | S-034 | `tests/frozen/**`, `test_frozen_version_fixtures.py` |

### Rows that this plan adds

They come from the security review of the plan.

| Test | Step | Proves |
|---|---|---|
| `test_credential_helper_does_not_download_again` | TS.2, SW.6 | A credential helper that is itself a launcher of the project cannot start a chain of downloads |
| `test_swapped_publisher_list_is_refused` | TS.2, SW.6 | An index that replaces the publisher list does not pass the check, and one that adds a publisher does not change the saved list |
| `test_frozen_leaves_local_tags_unchanged` | TS.2, SW.6 | `--frozen` moves no tag, also when it downloads the locked version |
| `test_no_index_source_is_an_error` | TS.2, SW.6 | Without a configured index there is no proof and no other way in |
| `test_variable_does_not_replace_project_consent` | HK.1 | `OCX_USE_VERSION` does not open a project without consent |
| `test_record_of_another_version_at_the_prompt` | HK.2 | A record made by a call does not start another version at the prompt |

## Follow-ups

- What the ADR lists under "Later, and additive".
- [ocx-sh/ocx#902](https://github.com/ocx-sh/ocx/issues/902): the publisher check of a locked install.
- After 0.7.0 is published: `ocx-previous` moves to it and becomes the installed OCX of the shared-home test.

## Dependencies

No new crate, no new edge between crates, no new Python package. `ocx-previous` stays at 0.6.6 in
`ocx.toml` and `ocx.lock`, because a test in `test_publisher_trust_previous.py` fails with 0.6.8.

### Branches in flight

Two local branches change the same files. The first one is expected to land before this plan runs; then CW.1
starts from the new `main`. Edits in these files stay small.

| File | `hex/adr-runner-cache-and-package-data` | This plan | Merge |
|---|---|---|---|
| `crates/ocx_cli/src/app.rs` | runs a prune after a command, table of leaf commands | decision at the top of `App::run`, two module lines | think: the prune must not run in a process that hands over. It cannot, because the handover comes before `run_from`; keep it that way |
| `crates/ocx_cli/src/app/context.rs` | `Context` becomes a box with `Deref`, lookup returns a tuple | context for a download (SW.4) | think: build the download context from the new type |
| `crates/ocx_cli/src/{command.rs,command/config_update.rs,command/contract.rs}` | new command, durations | grammar type moves | easy |
| `crates/ocx_cli/src/exit.rs`, `exit/detail_rows.txt` | new rows | eleven new rows | easy, keep sorted |
| `crates/ocx_env/src/{lib,vars}.rs` | text for accepted values, three `Testing` rows | four rows, one removal | easy, exact lists in the tests |
| `crates/ocx_index/src/chained_index.rs`, `crates/ocx_oci/src/client.rs` | read-only cache, lookup | not edited, but ENS.2 depends on how they answer | think: run the tests of ENS.2 again after the merge |
| `crates/ocx_package_manager/src/tasks/update_check.rs` | interval of the check | version query, marker | easy, other functions |
| `crates/ocx_setup/src/lib.rs`, `crates/ocx_util/src/fs.rs` | small additions | grammar type, atomic write | easy |
| `crates/ocx_test_support/tests/workspace_structure.rs` | counts | counts | take both, then run the test |
| Goldens, SDK goldens, reference pages, `contract/lane/**`, `ledger.toml` | regenerated | regenerated | regenerate |
| `scripts/bazel_gate_proofs.py`, `test/SUITE_FLOOR`, `test/limits/**`, `test/scoped_rows.toml` | counts | counts, INT.1 only | add both, then measure |
| `agentic/rules/**`, `clean-up.mdx`, `update-ocx.mdx`, `stability.md` | text | text | easy |

The second branch, `hex/plan-publisher-trust-pinned-installs`, touches `app/context.rs`, two package commands,
`scripts/bazel_gate_proofs.py` and `test/BUILD.bazel`. If it lands first, ENS.3 checks whether an install by
digest now runs the publisher check by itself, and S-051 gets a case for it.

## Rollback

- Before the release: revert the merge commit of SW and of the pipelines after it. The parts of waves 1 and 2
  can stay, no command calls them; the red test modules of wave 2 are reverted with SW.
- If SW ends `failed`, nothing of it is merged. UPD, CLN, HK and DOC are then stranded, and the feature branch
  is not shippable because of the red modules: revert the merges of TE, TS and TF as well.
- After the release: a user sets `OCX_USE_VERSION=none`; a fix ships in the installed OCX (ADR, "Way back").

## Risks

| Risk | Likelihood, effect | Answer |
|---|---|---|
| A handover that never ends on some path nobody tested | low, very high | The marker, the state `resolved` and the depth limit are three separate guards. Each is broken on purpose in SW.6, and the count of starts has to show it |
| SW is large: eight steps in one worktree | high, medium | Its parts are finished and tested before it starts. In the order SW.1 to SW.5 each step is green on its own tests; only the golden tests wait for SW.8. `hard` from the start |
| Windows behaviour is written without a Windows host | high, high | `task cross:build` compiles it here. The smoke rows run on Windows in the first pull request run; plan one round of fixes |
| A test in lists E or F passes for a wrong reason | medium, high | Written before the code, seen red against today's build, and again red against its own mutation |
| A digest counts as proven although it only is in the store | medium, very high | Seven guarantees in ENS.2, one test each, a review of its own, S-012 with one case for each source |
| Behind a registry mirror for `ocx.sh` without an index mirror, no version can be proven, so none is downloaded | medium, medium | Follows from C-009. The message names the entry, DOC.1 says what to configure. An owner who wants more has to change C-009 |
| A project whose credential helper for the OCX registry is a tool of the same project cannot fetch its first version | low, low | 81 with a message instead of a chain. `ocx.sh/ocx/cli` is public and needs no credentials |
| The launcher binaries cannot be built on this host | medium, medium | INT.2 can take them from CI. Until then `launcher-build.yml` is red, nothing else |
| The branch in flight lands in the middle of the run | medium, medium | Table above; merge `main` between waves only, then run the tests of ENS.2 again |
| Build B doubles the link and compile time of `ocx` in some CI jobs | medium, low | Measured: 27 s for B when A is built, 6 s after an edit. Accepted |

## Checklist

### Before the start

- [x] ADR and design committed on the feature branch
- [x] The branch in flight has landed, or CW.1 starts knowing that it has not
- [x] The step briefs carry the run rules

### Before the review

- [x] Every row of lists E and F has a red run in a step report
- [x] INT.1 to INT.4 done, generated files without difference
- [x] The list "What only CI can prove" is in the review target

### Before the merge

- [ ] Deep run green on macOS and Windows (the times are in the ADR; the run on the finalized commit decides)
- [x] The validation list of the ADR is ticked

---

## Progress Log

| Date | Update |
|------|--------|
| 2026-12-30 | Plan written, trial of the second build done |
| 2026-12-30 | All pipelines merged. Each guard against an endless handover and each part of the forwarding was broken on purpose by a worker that had not written the code: 44 changes, 42 turned a test red |
| 2026-12-31 | The two changes that no test saw: a typed digest ignored for a copy with the same number has rows of its own now; a started version that still looks for files is not visible from outside, because the decision ends at the marker before a file is read, and stays without a row. One more row: a package launcher inside a project that names another version |
| 2026-12-31 | A `[self]` table left behind when `use-version` is deleted is a stale lock now, as C-018 asks |
| 2026-12-31 | Five cases of `test_update_moves_exactly_the_named_entries` reached the 30 s limit while other builds ran. Not a wait inside OCX: such an update unpacks the locked and, when it moves OCX, the newer version, each a debug build of 167 MB that takes 4.6 s of processor time. The rest of the 30 s went into the queue for a core and for the disk; with a disk writer beside it, one unpacking alone reached the limit. The locked version is installed by a process of its own now; limit and assertions are the same |
| 2026-12-31 | `test_vl07_a_toolchain_launcher_without_a_pin_starts_the_record_ocx_not_the_path` is red through Bazel and green through pytest, on `main` in the same way: Linux resolves the link in the runfiles directory and the test compares with the link. Older than this work, not changed here |
| 2026-12-31 | `origin/main` at f03611c25 merged (one `--legacy` flag, `patch publish` removed). The generated goldens and SDK files, written again, equal the merged text. The table of one valid call per command in `test_use_version_result.py` follows the new grammar: `config test --legacy`, `patch test --legacy --base`, and no row for `patch publish`, which is no command any more |
| 2026-12-31 | Release binaries lack the testing variables, so the other modules skip there. `test_use_version_release.py` has five rows that need none: project, option and variable start a stand-in once with the line as typed, a copy of the running OCX starts no second one, an unknown version is refused. Each row was red with its part broken. The image helper `ServedImage` was split from `OcxImage`, so that the marker guard sees no testing variable |
| 2026-12-31 | Two more acceptance cases are red through Bazel in a worktree with a long name, on `main` in the same way. `test_an_unsigned_catalog_warns_on_index_update_and_not_on_an_environment_command` counts lines that contain `index_signature`, and the always printed line "Downloading layer" contains the test directory, which carries the module name. `test_a_missing_token_file_fails_the_pull_instead_of_going_anonymous` looks for a path that OCX cuts when it is long. Older than this work, not changed here |
| 2026-12-31 | Closing review answered, see [Refinement round 1](#refinement-round-1) |
| 2026-12-31 | Second review answered, see [Refinement round 2](#refinement-round-2) |
| 2026-12-31 | Gates on the head after the round: `verify:scoped --force` (13265 unit cases, 4889 acceptance cases passed), the static gates, all `test_use_version*` modules with the touched ones (765 passed), `satellite:verify`, website build. Two new cases skip on Windows, which keeps the directory of a running process and has no pseudo terminal for the tests, so `suite_census.py` allows 196 skip markers instead of 194. Three assertions that left Windows out run there now. `SUITE_FLOOR` is 6427, no skip limit moved |
| 2026-12-31 | First CI run on macOS and Windows answered, see [After the first CI run](#after-the-first-ci-run). OWN.2 done: without `test/bin/ocx-next` the Linux shard names the missing file, after `task rust:build` the same module passes and calls no Bazel. Gates: `verify:scoped --force` before OWN.2 (4915 acceptance cases passed), after it all `test_use_version*` modules with the touched ones (698 passed), `test:smoke`, `test:shells`, `test:lint:structure`, `ci:lint`, `claude:tests`, `scripts:self-test`. `SUITE_FLOOR` is 6463, `LINT_FLOOR` 1025, `suite_census.py` allows 197 skip markers; the skip limits in `test/limits` did not move |
| 2026-12-31 | Rebased onto main with its cache limits: one commit for the series, then the tests for both features together (contract C-009). By the owner's word nothing prepares a release: the pipeline REL and step OWN.1 are gone, with their script and its tests |
