# Plan: interface freeze, phase 0 (record, stubs, groundwork)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-12
- Next:     none
- Reviewed: 0cdead143af9eed4c3c48221bf1f7ec2180fa821

---

## Overview

**Status:** Draft
**Date:** 2026-12-12
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P0"
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md)
**Step briefs:** [`research_interface_freeze_p0_steps.md`](./research_interface_freeze_p0_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Land every shared type, lint, hook and tool the later phases of the 0.7.0 interface freeze
build on, as compiling stubs with their tests. After this phase a phase 1 package edits only
its own files: no two packages meet in a hub file.

No command changes its behaviour in this phase. The only observable changes are in the
published JSON Schemas and in the declared, not yet used, exit code 88.

## Scope

### In Scope

Packages P0.1 to P0.10 of the parent plan:

- P0.10: the consolidated rename table and the root-version table (the ADR itself is
  written before execution, see Key Decisions).
- P0.1, P0.2: contract layout, class table, rotate-all, ledger union merge, rotation check.
- P0.3: `PackageIdentity` and `Pin`.
- P0.4, P0.5, P0.6: differ and subset changes, lints L19 to L25 with waiver areas, schema
  post-passes and schema id moves.
- P0.7, P0.8, P0.9: report assertion move, CLI stubs and hooks, exit code 88 and output-mode
  rows.

### Out of Scope

- P0.C (setup-ocx, www-setup, ocx-mirror-sdk): other repositories, after this plan.
- WS3 (launch record keys): needs the phase push and a `launcher-build.yml` run.
- `format: uri` on report pointers (explorer step S6.7): six roots must be at baseline + 1
  first, so phase 1 families F10b, F9 and F11 carry it.
- The description coverage ratchet of parent section 5: phase 3 package D3 rewords the
  schema descriptions, and a ratchet set before that pass would pin today's gaps.
- Any rename of a report field, slug, flag or state key: phase 1 and later.
- Any push. The owner pushes the branch after the phase.

## Research

**Research artifacts:**
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md)
(naming rule, rulings, alignment),
[`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md) (rename list),
[`research_interface_freeze_p0_steps.md`](./research_interface_freeze_p0_steps.md) (verified
step briefs).

Six read-only explorers checked every package against the tree at `dcb7aa446`. Their
corrections are applied here and listed in the step-brief file under "Orchestrator
corrections". No explorer ran a build or a test.

## Technical Approach

### Architecture Changes

No architecture change. New files and their crates:

```tree
crates/
  ocx_oci/src/package_identity.rs        # PackageIdentity, Pin (shared by report types)
  ocx_cli/src/command/removed.rs         # tombstone table, empty
  ocx_cli/src/command/deprecated.rs      # renamed-flag table, empty
  ocx_cli/src/command/stability.rs       # level per leaf, all stable
  ocx_cli/src/app/config_keys.rs         # flag to config key table, empty
  ocx_schema/contract/contract.toml      # document class table
  ocx_schema/contract/KNOWN-MISSES.md    # what no gate models
  ocx_schema/contract/waivers/           # one file per report family, shrink-only
scripts/contract_rotation_check.py       # only a rotation commit touches baseline/
```

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| The freeze ADR is written before execution by an `opus` architect, not by a step. | The project model table puts ADR authoring on `opus`; a step runs on `sonnet`. Step REC.1 checks the ADR against its contract. |
| Pipeline GATE commits the schema goldens it regenerates (and the SDK golden when its test reds). | Its lint and gate tests read the committed goldens: L25 reds on every enum node until the golden carries the new keyword. This deviates from "generated files only at integration". |
| Pipeline CLI commits no golden, no SDK golden and no generated page. It does commit `detail_rows.txt`. | Both GATE and CLI would rewrite `errors.json`; integration regenerates it once. `detail_rows.txt` has no generator and only CLI touches it. |
| P0.7, P0.9 and P0.8 stay one chain (CLI) although their files are disjoint. | Each chain is a cold build of `ocx_cli`. GATE bounds the wall clock anyway. |
| The `patch` v1 descriptor schema gets no null strip. | Ruling J10 names the five TOML kinds. The v1 descriptor is JSON, where `null` is legal and the reader accepts it. |
| The test that pins which roots are at version 2 is deleted, not rewritten. | `ocx_schema` cannot depend on `ocx_sdkgen`; the live compat gate test already enforces baseline + 1 per root. |
| No `contract:rotation:check` task. | The workflow step calls the script directly, so no second package edits the contract taskfile. |

## Component Contracts

- **C-001** `adr_interface_freeze.md` anchors: the headings slugify to `release-line`,
  `naming-rule`, `pin-k1` to `pin-k10`, `pin-p1` to `pin-p9` (21). Each id R1 to R12, K1 to
  K10, P1 to P9, J1 to J16, C1 to C16 occurs as a whole word. The alias removal release reads
  1.0.0. The file holds no private path.
- **C-002** Consolidated rename table in `research_interface_freeze_renames.md`: columns
  `uid | where | released | old | final | package | root(s) | note`; one final name per row;
  exactly one package id per row from {F1 to F9, F10a, F10b, F11, S1, WS1, WS2, WS3, WS4,
  WS6, C-POS, C-DEPR, C-TOMB}; the intro states the row count; a row changed by a plan
  correction names the correction number.
- **C-003** Root-version table: one row per report root of the `reports` golden (62);
  `expected` is the v0.6.8 baseline plus 1 exactly when a package renames a field of that
  root, else the baseline; a root absent from the baseline stays 1; the errors document goes
  from 1 to 2.
- **C-004** `contract.toml`: every `tests/golden/*.json` stem outside {`cli`, `cli-schema`,
  `surface`} has exactly one `[[schema]]` row; a golden without a row fails the lint test
  with a message naming `contract.toml`; no row has a `state` class.
- **C-005** `task contract:rotate TAG=<tag>`: writes every `*.json` golden of the tag plus
  `RELEASE` into `baseline/`, drops a previous copy the tag lacks, truncates the ledger to its
  header. The three required files (`cli`, `errors`, `reports`) must exist at the tag.
- **C-006** `git check-attr merge crates/ocx_schema/contract/ledger.toml` reports `union`.
- **C-007** `scripts/contract_rotation_check.py BASE HEAD`: exit 0 when no commit in the
  range touches `crates/ocx_schema/contract/baseline/`, except a commit whose subject is
  `chore(contract): rotate the baseline to vX.Y.Z` and whose paths are all under `baseline/`
  or equal `ledger.toml`; exit 1 otherwise, printing `sha subject: path`; exit 2 on a usage
  error or an unresolvable SHA. A merge commit counts only for the paths its own resolution
  changed, so a clean merge that carries a rotation passes and a hand-edited resolution fails.
- **C-008** `compat::diff`: base `{format: uint*, minimum: 0}` against current
  `{minimum: 0}` reports nothing; against `{minimum: 1}` reports B06; any other format added
  or removed still reports B06.
- **C-009** `subset::ALLOWLIST` contains `x-extensible-enum`; adding or removing only that
  keyword is no finding.
- **C-010** Lints: `Rule::ALL` holds L19, L21, L22, L23, L24, L25 and no L20. L19 to L24
  never fire for the errors, cli or input kinds. `vocabulary_for("identifier")` is
  `[PackageRef]`, `vocabulary_for("pinned_identifier")` is `[PinnedPackageRef]`,
  `vocabulary_for("x_bytes")` is `[ByteSize]`. L25: `x-extensible-enum` is present exactly
  when `x-ocx-enum` is.
- **C-011** Waivers: `AREAS` is F1 to F9, F10a, F10b, F11, `errors`, `cli`. A waiver file
  whose stem is outside `AREAS` panics; a waiver row with no live finding reds; a row count
  above the area's ceiling reds; every exemption row carries a non-empty `adr`.
- **C-012** Schema post-passes: the five TOML kinds (`config`, `config-v2`, `project`,
  `project-lock`, `patch-v2`) hold no `null` type and no `default: null`; no published kind
  except `metadata` holds `format: uint*`, and each such integer has `minimum: 0`; every node
  with `x-ocx-enum` in `reports`, `errors` and `vendor-manifest` has `x-extensible-enum:
  true`; the `reports` schema rejects `null`, `{}` and a string, and accepts
  `{"schema_version": 1}`; `fulcio_url` and `rekor_url` in `config` and `config-v2` are
  `{type: string, format: uri}`; the five editor kinds (`config`, `config-v2`, `project`,
  `patch`, `patch-v2`) carry the root `$comment` `tool-releases: >=0.7.0`.
- **C-013** Schema ids: `config-v2` is `https://ocx.sh/schemas/config/v2.json`, `patch-v2` is
  `.../patch/v2.json`, `vendor-manifest` is `.../vendor-manifest/v1.json`. Every served path
  (Bazel outs, the website schema taskfile, the website index test) equals its `$id` path.
- **C-014** `ExitCode::PendingWork as u8 == 88`; `ExitCode::ALL` has 14 entries, 88 last; its
  category is `Internal`; the docs model gives it no error kind and no slug; no detail row
  exits 88; the three-slug rule exempts `Success` and `PendingWork` only.
- **C-015** Output-mode rows: `config update`, `config upgrade` and `self update` declare a
  `report_then_fail` mode; `lock` declares `[report, Empty]`. No `execute()` code changes.
- **C-016** CLI stubs: `removed::find(argv)` is `None` for every argv while `REMOVED` is
  empty; `deprecated::warn_used` writes nothing while `FLAGS` is empty and its line is
  `warning: {old} is deprecated and will be removed in 1.0.0; use {new}`; `Leaf::stability()`
  is `Stable` for every leaf; `CliRefusal::RemovedSpelling` exits 64 under the slug
  `removed_spelling`; no gate and no `OCX_EXPERIMENTAL` exist.
- **C-017** `ocx_env::check_declared()` returns `Ok(())` on every environment and is the
  first call of `ContextOptions::apply_env`.
- **C-018** The tests of `config_why.rs` import no `push` or `config_upgrade` type; the moved
  assertions pass unchanged in `push.rs` and `config_upgrade.rs`.
- **C-019** `PackageIdentity`: unpinned serialises to `{"identifier"}` only; pinned to
  `identifier`, `pinned_identifier`, `digest`, always all three; `Pin` is built only by
  `Pin::new(pinned)`, so the two cannot disagree; a struct that flattens it gets three inlined
  properties with only `identifier` required and no `PackageIdentity` or `Pin` definition;
  `serialize_fields()` writes the same bytes as the derive.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A maintainer runs `task contract:rotate TAG=v0.7.0` after the tag. | `baseline/` holds every golden of the tag and `RELEASE`; the ledger is back to its header. | A tag without one of the three required goldens fails before any file is written. |
| S-002 | A pull request holds a commit that edits `contract/baseline/` outside a rotation commit. | The `conventional-commits` job fails and names the commit and the path. | An unresolvable SHA exits 2, which also fails the job. |
| S-003 | An editor loads `https://ocx.sh/schemas/config/v2.json`. | The schema is served at the path its `$id` names. | A served path that differs from an `$id` fails `test_schema_served_paths.py`. |
| S-004 | A user runs any `ocx` command on the phase 0 build. | Same output and exit code as before: no hook fires, `ocx lock --check` still exits 65. | A changed acceptance result in `test_exit_codes.py`, `test_plugin_dispatch.py` or `test_login.py` is a defect of this phase. |

## Interface changes

Phase 0 declares surfaces that later phases use. No command changes its behaviour.

::::interface-change[Exit code 88 PendingWork]{#ic-exit-88 surface=exit-codes kind=added compat=compatible}
| Code | Name | Error kind | Returned by |
|---|---|---|---|
| 88 | `PendingWork` | none | no command in phase 0 |

:::example[The exit code table gains one row]{#ex-exit-88 mode=executed shape=code exit=0 at=0cdead1 ev=ev-exit-88}
```text
$ grep -n "PendingWork = 88" crates/ocx_exit/src/exit_code.rs
80:    PendingWork = 88 => Internal, "A --check found work pending; run the command without --check to apply it";
$ cargo test -q -p ocx_schema --test docs exit_codes_header_names_the_live_ocx_codes_and_no_retired_one
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 25 filtered out; finished in 0.10s
```
:::
::::

:::evidence[88 is declared and carries no slug]{#ev-exit-88 level=contract source=ran result=pass covers=ic-exit-88 at=0cdead1}
Cmd: cargo test -q -p ocx_schema --test docs exit_codes_header_names_the_live_ocx_codes_and_no_retired_one
Test: exit_codes_header_names_the_live_ocx_codes_and_no_retired_one
The unit tests `exit_code_pending_work_is_88` (package `ocx_exit`) and `no_detail_row_exits_pending_work` (package `ocx`) passed in the same tree.
:::

::::interface-change[Error slug removed_spelling]{#ic-slug-removed surface=error-document kind=added compat=compatible}
| Slug | Exit code | Reachable |
|---|---|---|
| `removed_spelling` | 64 | no, the tombstone table is empty |

:::example[The error document enum gains one slug]{#ex-slug-removed mode=executed shape=code exit=0 at=0cdead1 ev=ev-slug-removed}
```text
$ grep -n "removed_spelling" crates/ocx_cli/src/exit/detail_rows.txt
469:removed_spelling	UsageError	The command or flag spelling was removed; the replacement is named
$ cargo test -q -p ocx_schema --test golden_schemas errors_schema_matches_golden
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 0.01s
```
:::
::::

:::evidence[The slug is registered under exit 64]{#ev-slug-removed level=contract source=ran result=pass covers=ic-slug-removed at=0cdead1}
Cmd: cargo test -q -p ocx_schema --test golden_schemas errors_schema_matches_golden
Test: errors_schema_matches_golden
The `errors` golden lists the slug. The unit test `removed_spelling_exits_64_under_its_slug` (package `ocx`) passed in the same tree.
:::

::::interface-change[Published JSON Schemas]{#ic-schemas surface=json-schemas kind=changed compat=unknown}
| Change | Kinds |
|---|---|
| `format: uint*` becomes `minimum: 0` | every kind except `metadata` |
| `x-extensible-enum: true` beside `x-ocx-enum` | `reports`, `errors`, `vendor-manifest` |
| root `type: object`, `required: [schema_version]` | `reports` |
| no `null` type, no `default: null` | `config`, `config-v2`, `project`, `project-lock`, `patch-v2` |
| `format: uri` on `fulcio_url`, `rekor_url` | `config`, `config-v2` |

:::example[One integer property before]{#ex-schemas-before mode=executed shape=config side=before exit=0 at=d175884 ev=ev-schemas}
```json
{
  "type": "integer",
  "format": "uint64",
  "minimum": 0,
  "description": "The opened or updated pull request's number; absent under the same\nconditions as `pull_request_url`."
}
```
:::

:::example[The same property after]{#ex-schemas-after mode=executed shape=config side=after exit=0 at=0cdead1 ev=ev-schemas}
```json
{
  "type": "integer",
  "description": "The opened or updated pull request's number; absent under the same\nconditions as `pull_request_url`.",
  "minimum": 0
}
```
:::
::::

:::evidence[The goldens hold the post-pass result]{#ev-schemas level=contract source=ran result=pass covers=ic-schemas at=0cdead1}
Cmd: cargo test -q -p ocx_schema --test golden_schemas reports_schema_matches_golden
Test: reports_schema_matches_golden
Both examples print `$defs.AnnounceReport.properties.pull_request_number` of the `reports` golden: before at the review base, after at the head.
:::

::::interface-change[Schema ids and served paths]{#ic-schema-ids surface=json-schemas kind=changed compat=compatible}
| Kind | Before | After |
|---|---|---|
| `config-v2` | `schemas/config-v2/v1.json` | `schemas/config/v2.json` |
| `patch-v2` | `schemas/patch-v2/v1.json` | `schemas/patch/v2.json` |
| `vendor-manifest` | served at `vendor-manifest/v2.json` | served at `vendor-manifest/v1.json` |

:::example[The id of the config.v2 schema]{#ex-schema-ids mode=executed shape=config exit=0 at=0cdead1 ev=ev-schema-ids}
```text
$ grep -n '"$id"' crates/ocx_schema/tests/golden/config-v2.json
734:  "$id": "https://ocx.sh/schemas/config/v2.json",
$ uv run --directory test pytest lint/test_schema_served_paths.py -q
6 passed in 0.07s
```
:::
::::

:::evidence[Every served path equals its id]{#ev-schema-ids level=contract source=ran result=pass covers=ic-schema-ids at=0cdead1}
Cmd: uv run --directory test pytest lint/test_schema_served_paths.py -q
Test: test_bazel_outs_equal_id_paths
The module also holds the website taskfile, the website index test and the machine interface page to the same ids.
:::

::::interface-change[Output modes in cli.json]{#ic-cli-modes surface=cli-json kind=changed compat=compatible}
| Command | Declared modes after |
|---|---|
| `config update`, `config upgrade`, `self update` | report, report then fail |
| `lock` | report, empty |

The generated SDK follows the rows: `config_update` and `config_upgrade` return `Outcome<T>`
in place of `T`, and `lock` returns `Raw` in place of `LockReport`. No command produces the
second mode before phase 1 (F4, F7, F10b).

:::example[One leaf row]{#ex-cli-modes mode=executed shape=code exit=0 at=0cdead1 ev=ev-cli-modes}
```text
config update | [{"type": "report", "root": "ConfigUpdateData"}, {"type": "report_then_fail", "root": "ConfigUpdateData"}]
lock | [{"type": "report", "root": "LockReport"}, {"type": "empty"}]
$ cargo test -q -p ocx_schema --test golden_schemas cli_document_matches_golden
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 12 filtered out; finished in 0.42s
```
:::
::::

:::evidence[The four leaves declare their failing modes]{#ev-cli-modes level=contract source=ran result=pass covers=ic-cli-modes at=0cdead1}
Cmd: cargo test -q -p ocx_schema --test golden_schemas cli_document_matches_golden
Test: cli_document_matches_golden
The first two example lines are the `output` field of the `config update` and `lock` commands in the `cli.json` golden. The unit test `pending_work_leaves_declare_their_failing_modes` (package `ocx`) passed in the same tree.
:::

:::not-verified{#nv-1}
- The Bazel lanes and the full acceptance suite did not run locally; the pull request checks run them after the push.
- Windows and macOS behaviour is proven by the pull request checks only.
- Whether the three schema kinds new in 0.7.0 were ever fetched from their old paths.
- Whether an external validator reads `format: uint64`; the compat verdict of the schema changes is unknown.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| REC | C-001, C-002, C-003 | `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/research_interface_freeze_renames.md`, `.claude/artifacts/research_interface_freeze_renames.tsv`, `.claude/rules/arch-principles.md` | 1 | — | hard | merged |
| TOOL | C-004, C-005, C-006, C-007; S-001, S-002 | `crates/ocx_schema/contract/contract.toml`, `crates/ocx_schema/contract/KNOWN-MISSES.md`, `.gitattributes`, `taskfiles/contract.taskfile.yml`, `test/lint/test_contract_baseline.py`, `scripts/contract_rotation_check.py`, `scripts/tests/test_contract_rotation_check.py`, `.github/workflows/basic-repo.yml`, `.claude/tests/test_workflows.py` | 1 | — | | merged |
| GATE | C-008, C-009, C-010, C-011, C-012, C-013; S-003 | `crates/ocx_sdkgen/src/compat.rs`, `crates/ocx_sdkgen/src/subset.rs`, `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/README.md`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/expect.json`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/expect.json`, `crates/ocx_sdkgen/tests/golden/rust/commands.rs`, `crates/ocx_sdkgen/tests/golden/rust/contract.rs`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `crates/ocx_sdkgen/tests/golden/rust/exit.rs`, `crates/ocx_sdkgen/tests/golden/rust/lib.rs`, `crates/ocx_sdkgen/tests/golden/rust/runtime.rs`, `crates/ocx_sdkgen/tests/golden/rust/spawn.rs`, `crates/ocx_sdkgen/tests/golden/rust/types.rs`, `crates/ocx_sdkgen/tests/golden/rust/wire.rs`, `crates/ocx_schema/contract/exemptions.toml`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F8.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`, `crates/ocx_schema/contract/waivers/F11.toml`, `crates/ocx_schema/contract/waivers/errors.toml`, `crates/ocx_schema/contract/waivers/cli.toml`, `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/errors.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/BUILD.bazel`, `crates/ocx_schema/tests/golden/reports.json`, `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_schema/tests/golden/vendor-manifest.json`, `crates/ocx_schema/tests/golden/execution-record.json`, `crates/ocx_schema/tests/golden/config.json`, `crates/ocx_schema/tests/golden/config-v2.json`, `crates/ocx_schema/tests/golden/project.json`, `crates/ocx_schema/tests/golden/project-lock.json`, `crates/ocx_schema/tests/golden/patch.json`, `crates/ocx_schema/tests/golden/patch-v2.json`, `website/schema.taskfile.yml`, `website/tests/schemas-index.test.mjs`, `website/src/content/docs/reference/machine-interface.md`, `.claude/artifacts/adr_patch_config_v2.md`, `test/lint/test_reports_root_constrains.py`, `test/lint/test_schema_served_paths.py` | 1 | — | | merged |
| CLI | C-014, C-015, C-016, C-017, C-018; S-004 | `crates/ocx_cli/src/api/data/config_why.rs`, `crates/ocx_cli/src/api/data/push.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_exit/src/exit_code.rs`, `crates/ocx_exit/src/error_category.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/tests/docs.rs`, `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_cli/src/command/contract.rs`, `crates/ocx_cli/src/command/removed.rs`, `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_cli/src/app/refusal.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/tests.rs`, `.claude/artifacts/adr_exit_code_taxonomy.md`, `.claude/rules/quality-rust-exit_codes.md`, `.claude/rules/subsystem-interface-contract.md` | 1 | — | | merged |
| OCI | C-019 | `crates/ocx_oci/src/package_identity.rs`, `crates/ocx_oci/src/lib.rs`, `crates/ocx_oci/README.md` | 1 | — | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves of phase 0
    accDescr: Five pipelines run in parallel in one wave and meet at the integration step.
    subgraph W1["Wave 1, parallel"]
        REC[REC record tables]
        TOOL[TOOL contract tooling]
        GATE[GATE differ, lints, schemas]
        CLI[CLI stubs, exit 88]
        OCI[OCI package identity]
    end
    INT[INT-0 regenerate, gate, review]
    REC --> INT
    TOOL --> INT
    GATE --> INT
    CLI --> INT
    OCI --> INT
```

**Critical path:** GATE (bounds wall-clock time)

**Shippable after wave:** 1. Every pipeline is additive; the branch builds after each merge
once integration has regenerated the goldens.

**Parallelization justification:** CLI keeps P0.7, P0.9 and P0.8 in one chain although their
files are disjoint: each chain is a cold `ocx_cli` build, and GATE bounds the wall clock.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p0_steps.md`](./research_interface_freeze_p0_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4`. The first cargo step of a worktree runs
  `task git:submodules` before it.
- A line number in a section is an anchor at `dcb7aa446`. Search for the named symbol when
  it moved.
- The generated step brief derives its `Test:` line from the first crate path. The test
  command in the step's Details replaces it.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

No stub is shared between the pipelines of this plan. The contracts they cite are the
anchors of the accepted ADR (C-001).

Before any worktree is cut, one `chore(plan):` commit on `hex/interface-freeze-0.7` holds the
ADR, this plan, the step-brief file, both research files and the rename `.tsv`. A worktree
cut from an earlier commit lacks every file a step reads first.

### Pipeline steps

#### REC: record tables

- [ ] **Step REC.1:** Check the freeze ADR against its contract and fix what fails
  - Files: `.claude/artifacts/adr_interface_freeze.md`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "R / P0.10" step 1. Run its id loop and a heading slugifier for the 21
    anchors. Compare each ruling with plan section 2 and each correction with plan section 4
    of `plan_interface_freeze.md`. Verify every line number in the Supersedes/Amends table by
    reading the cited file. Fix a wrong statement in place; add nothing that is not ruled.
    Test: the id loop prints nothing; `grep -c '/home/'` prints 0; no `0.8.0` as alias
    removal release. Run no cargo command; ignore the generated Test line.
- [ ] **Step REC.2:** Write the consolidated rename table
  - Files: `.claude/artifacts/research_interface_freeze_renames.md`, `.claude/artifacts/research_interface_freeze_renames.tsv`
  - Covers: C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "R / P0.10" step 2. Source rows: the `.tsv` beside the file (192 rows).
    Insert `## Consolidated table` after Metadata with the columns of C-002. Apply plan
    section 4 corrections 2, 6, 8, 9, 11 and 14 as that section lists them. Split a free-text
    final cell into one row per type. State the row count and the slug-rename count in the
    intro. Delete the `.tsv` in the same commit. Test: the inline python check of that section
    (row count, one package id per row, no `(` in the final column). Run no cargo command; ignore the generated Test line.
- [ ] **Step REC.3:** Write the root-version table and the ADR index row
  - Files: `.claude/artifacts/research_interface_freeze_renames.md`, `.claude/rules/arch-principles.md`
  - Covers: C-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "R / P0.10" step 3. Add `## Root versions` with columns
    `root | baseline v0.6.8 | expected | package`. Read baselines from
    `crates/ocx_schema/contract/baseline/reports.json` and roots from the `reports` golden.
    Derive "renamed" from the consolidated table's root column. Add one row for
    `adr_interface_freeze.md` to `## ADR Index`. Test: a python check that all 62 roots
    appear and the 7 baseline-2 roots read 3; then `task claude:tests`. Run no cargo command; ignore the generated Test line.

#### TOOL: contract tooling

- [ ] **Step TOOL.1:** Class table, known misses and the ledger union merge
  - Files: `crates/ocx_schema/contract/contract.toml`, `crates/ocx_schema/contract/KNOWN-MISSES.md`, `.gitattributes`, `test/lint/test_contract_baseline.py`
  - Covers: C-004, C-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "T / P0.1 and P0.2", P0.1 steps 1 and 3 and the proposed `contract.toml`.
    Tests first: `test_every_golden_has_a_class_row`,
    `test_a_golden_without_a_class_row_is_red`,
    `test_the_class_table_parses_and_carries_no_state_class`,
    `test_the_ledger_merges_by_union`. Test command (it replaces the generated Test line):
    `cd test && OCX_TESTS_NO_REGISTRY=1 uv run pytest lint/test_contract_baseline.py -k "class or union" -q`.
- [ ] **Step TOOL.2:** Rotate-all in the taskfile and the baseline lint
  - Files: `taskfiles/contract.taskfile.yml`, `test/lint/test_contract_baseline.py`
  - Covers: C-005, S-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section P0.1 step 2. Keep the required-file precheck, the `RELEASE` write and the
    ledger truncation; replace the four-name loop by a copy of every `*.json` golden at the
    tag, after removing the old copies. The exact-set rule of the test becomes the subset
    rule. Do not run a rotation on the real tree. Test command (it replaces the generated Test line):
    `cd test && OCX_TESTS_NO_REGISTRY=1 uv run pytest lint/test_contract_baseline.py -q -m "deep or not deep"`.
- [ ] **Step TOOL.3:** Rotation check script and its tests
  - Files: `scripts/contract_rotation_check.py`, `scripts/tests/test_contract_rotation_check.py`
  - Covers: C-007
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section P0.2 step 1: the six scratch-repository cases first, then the script.
    Reuse `scripts/_git.py`. No `--self-test` flag. Test command (it replaces the generated Test line):
    `uv run --project test pytest scripts/tests/test_contract_rotation_check.py -q`.
- [ ] **Step TOOL.4:** Workflow step and its pin
  - Files: `.github/workflows/basic-repo.yml`, `.claude/tests/test_workflows.py`
  - Covers: C-007, S-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section P0.2 step 2. One step in the `conventional-commits` job after the
    cocogitto step; both SHAs reach the script through `env`, never through an expression in
    `run`. Test first: `test_the_rotation_check_runs_on_every_pull_request`. Test command (it replaces the generated Test line):
    `task claude:tests`.

#### GATE: differ, lints, schema post-passes

- [ ] **Step GATE.1:** The differ reads `format: uint*` and `minimum: 0` as equal
  - Files: `crates/ocx_sdkgen/src/compat.rs`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/expect.json`
  - Covers: C-008
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.4" step 1 (S4.1). Test command (it replaces the generated Test line):
    `cargo test -p ocx_sdkgen --test compat_gate every_corpus_case_matches_exactly_and_the_differ_read_every_keyword && cargo test -p ocx_sdkgen --lib compat::tests`.
- [ ] **Step GATE.2:** The subset allows `x-extensible-enum`
  - Files: `crates/ocx_sdkgen/src/subset.rs`, `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/expect.json`
  - Covers: C-009
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.4" step 2 (S4.2). No L25 here. Test command as that section gives it (it replaces the generated Test line).
- [ ] **Step GATE.3:** Waiver areas, vendor manifest in the live run, ceiling test
  - Files: `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_schema/contract/waivers/F1.toml`
  - Covers: C-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.5" step 1 (S5.0). `no_waiver_remains` becomes
    `waivers_never_exceed_their_seeded_ceiling`. When the new vendor manifest row adds live
    findings, seed them in `waivers/F1.toml` and raise the F1 ceiling to that count. Test command (it replaces the generated Test line):
    `cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step GATE.4:** L19 identity naming and the identifier vocabulary split
  - Files: `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F8.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`, `crates/ocx_schema/contract/waivers/F11.toml`
  - Covers: C-010, C-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.5" step 2 (S5.1). The split makes the existing L11 fire: seed
    those rows too. A seeded row goes into the file of the family that owns the definition
    (family map: plan section 6 "P1" of `plan_interface_freeze.md`). Raise each ceiling to
    its seeded count. Test command (it replaces the generated Test line):
    `cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step GATE.5:** L21 byte sizes, L22 digest and timestamp names, `size` exemptions
  - Files: `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_schema/contract/exemptions.toml`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F11.toml`
  - Covers: C-010, C-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.5" step 3 (S5.2). Permanent L21 exemptions for `size` on the OCI
    rows cite `.claude/artifacts/adr_interface_freeze.md#naming-rule`. Any family file may
    gain a row; use the file the definition belongs to. Test command (it replaces the generated Test line): `cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step GATE.6:** L23 booleans and counts are always emitted
  - Files: `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F8.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`
  - Covers: C-010, C-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.5" step 4 (S5.3). Test command (it replaces the generated Test line): `cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step GATE.7:** L24 status words and the L18 extension
  - Files: `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_sdkgen/README.md`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`
  - Covers: C-010, C-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.5" step 5 (S5.4). The banned status words are exactly: `ok`, `none`,
    `success`, `completed`, `planned`, `no_op`, `cached`, `checked`, any value that starts
    with `already_`, any value that contains `dry`. Read no other file for them; the comment
    names the freeze rename list as the source. Command
    as in step GATE.4.
- [ ] **Step GATE.8:** Delete the pinned-at-two test; `format: uint*` becomes `minimum: 0`
  - Files: `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/golden/reports.json`, `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_schema/tests/golden/vendor-manifest.json`, `crates/ocx_schema/tests/golden/execution-record.json`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.6" steps 1 and 2 (S6.1, S6.2). Show once that the live compat
    gate reds on a root at version 3, without committing the mutation. Regenerate the four
    goldens with `cargo run -q -p ocx_schema -- <kind>`. No ledger row is expected. Test command (it replaces the generated Test line):
    `cargo test -p ocx_schema --lib && cargo test -p ocx_schema --test golden_schemas && cargo test -p ocx_sdkgen --test compat_gate --test contract_lint`.
- [ ] **Step GATE.9:** `x-extensible-enum` post-pass and lint L25
  - Files: `crates/ocx_schema/src/reports.rs`, `crates/ocx_sdkgen/src/lint.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json`, `crates/ocx_sdkgen/README.md`, `crates/ocx_schema/tests/golden/reports.json`, `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_schema/tests/golden/vendor-manifest.json`, `crates/ocx_schema/src/errors.rs`
  - Covers: C-010, C-012
  - Details: The errors document builds its three enum nodes after the publish pass (`errors.rs`), so each gets the flag there. Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.6" step 3 (S6.3). L25 and the post-pass land in one commit. No
    waiver row for L25. Test command as that section gives it (it replaces the generated Test line).
- [ ] **Step GATE.10:** The `reports` schema root constrains a bare instance
  - Files: `crates/ocx_schema/src/reports.rs`, `test/lint/test_reports_root_constrains.py`, `crates/ocx_schema/tests/golden/reports.json`, `crates/ocx_sdkgen/tests/golden/rust/commands.rs`, `crates/ocx_sdkgen/tests/golden/rust/contract.rs`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `crates/ocx_sdkgen/tests/golden/rust/exit.rs`, `crates/ocx_sdkgen/tests/golden/rust/lib.rs`, `crates/ocx_sdkgen/tests/golden/rust/runtime.rs`, `crates/ocx_sdkgen/tests/golden/rust/spawn.rs`, `crates/ocx_sdkgen/tests/golden/rust/types.rs`, `crates/ocx_sdkgen/tests/golden/rust/wire.rs`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.6" step 4 (S6.4). `type: object` plus `required:
    [schema_version]`, never `anyOf`. Regenerate the SDK golden only when its test reds. Where
    that section's command names `--test sdk_rust`, end the command with
    `-- --skip real_binary`: that test needs a binary only Bazel provides.
    Test command as that section gives it, with `OCX_TESTS_NO_REGISTRY=1` on the pytest call (it replaces the generated Test line).
- [ ] **Step GATE.11:** TOML kinds: null strip, `default: null`, unsigned, uri, release comment
  - Files: `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/tests/golden/config.json`, `crates/ocx_schema/tests/golden/config-v2.json`, `crates/ocx_schema/tests/golden/project.json`, `crates/ocx_schema/tests/golden/project-lock.json`, `crates/ocx_schema/tests/golden/patch.json`, `crates/ocx_schema/tests/golden/patch-v2.json`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.6" step 5 (S6.5), with one change: the null strip and the
    `default: null` removal apply to the five TOML kinds of C-012, not to `patch`. `patch`
    still gets `minimum: 0` and the release comment. Do not regenerate a reference page:
    integration does. Test command (it replaces the generated Test line):
    `cargo test -p ocx_schema --lib && cargo test -p ocx_schema --test schema_outputs --test golden_schemas --test docs`.
- [ ] **Step GATE.12:** Schema id moves and the vendor manifest served path
  - Files: `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/BUILD.bazel`, `website/schema.taskfile.yml`, `website/tests/schemas-index.test.mjs`, `website/src/content/docs/reference/machine-interface.md`, `.claude/artifacts/adr_patch_config_v2.md`, `test/lint/test_schema_served_paths.py`, `crates/ocx_schema/tests/golden/config-v2.json`, `crates/ocx_schema/tests/golden/patch-v2.json`
  - Covers: C-013, S-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "G / P0.6" step 6 (S6.6). Test command as that section gives it, with
    `OCX_TESTS_NO_REGISTRY=1` on the pytest call (it replaces the generated Test line). Run
    the website index test only when `website/node_modules` exists in the worktree; else say
    so in the note and leave it to integration.

#### CLI: assertion move, exit 88, stubs and hooks

- [ ] **Step CLI.1:** Move the push and config upgrade assertions out of `config_why.rs`
  - Files: `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/api/data/push.rs`, `crates/ocx_cli/src/api/data/config_why.rs`
  - Covers: C-018
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.7", all three steps in order: copy, copy, then delete the moved
    halves. A pure move. Test command (it replaces the generated Test line): `cargo test -p ocx --lib api::data::`.
- [ ] **Step CLI.2:** `ExitCode::PendingWork = 88`
  - Files: `crates/ocx_exit/src/exit_code.rs`, `crates/ocx_exit/src/error_category.rs`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.9" step 1. Test command (it replaces the generated Test line): `cargo test -p ocx_exit`.
- [ ] **Step CLI.3:** No slug exits 88; the docs model gives it no error kind
  - Files: `crates/ocx_cli/src/exit.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/tests/docs.rs`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.9" steps 2 and 3. See the three-slug test red on `PendingWork`
    before the filter edit. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib exit::tests && cargo test -p ocx_schema --test docs`. Do not
    regenerate a reference page: integration does.
- [ ] **Step CLI.4:** Output-mode rows for the four leaves
  - Files: `crates/ocx_cli/src/command/leaf.rs`, `crates/ocx_cli/src/command/contract.rs`
  - Covers: C-015
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.9" step 4. Declarations only. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib command::contract`.
- [ ] **Step CLI.5:** Exit code record, IC-22 row and the exit-code rule text
  - Files: `.claude/artifacts/adr_exit_code_taxonomy.md`, `.claude/rules/quality-rust-exit_codes.md`, `.claude/rules/subsystem-interface-contract.md`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.9" step 5. Edit the IC-22 row only. Test command (it replaces the generated Test line): `task claude:tests`.
- [ ] **Step CLI.6:** `CliRefusal::RemovedSpelling` and its registry row
  - Files: `crates/ocx_cli/src/app/refusal.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.8" step 1. Add the `removed_spelling` row to `detail_rows.txt`
    in sorted position (tab-separated `slug`, `ExitCode`, summary). Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib app::refusal && cargo test -p ocx --lib exit::`.
- [ ] **Step CLI.7:** `deprecated.rs` and `removed.rs`
  - Files: `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_cli/src/command/removed.rs`, `crates/ocx_cli/src/command.rs`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.8" steps 3 and 2, in that order (`removed.rs` uses `Spelling`).
    Restore only the listed parts from
    `git show a801397cf^:crates/ocx_cli/src/command/deprecated.rs`. Both tables stay empty. Declare both modules `pub mod`.
    Test command (it replaces the generated Test line): `cargo test -p ocx --lib -- command::deprecated command::removed`.
- [ ] **Step CLI.8:** `stability.rs` and `config_keys.rs`
  - Files: `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/app.rs`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.8" step 4. No gate, no variable read, no refusal. Declare each new
    module `pub mod`, as `pub mod plugin_dispatch;` is, so an unused public item is no
    dead-code warning. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib command::stability`.
- [ ] **Step CLI.9:** `ocx_env::check_declared()` stub and its call
  - Files: `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/tests.rs`, `crates/ocx_cli/src/app/context_options.rs`
  - Covers: C-017
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.8" step 5. Test command (it replaces the generated Test line):
    `cargo test -p ocx_env check_declared && cargo test -p ocx --lib app::context_options`.
- [ ] **Step CLI.10:** Hook calls in `run_from`
  - Files: `crates/ocx_cli/src/app.rs`
  - Covers: C-016, S-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "C / P0.8" step 6: the tombstone lookup before the parse and the
    deprecation warning after it. Then `cargo clippy -p ocx --all-targets -- -D warnings`
    for the whole chain. Test command (it replaces the generated Test line): `cargo test -p ocx --lib app::`.

#### OCI: package identity

- [ ] **Step OCI.1:** Type shells and four failing tests
  - Files: `crates/ocx_oci/src/package_identity.rs`, `crates/ocx_oci/src/lib.rs`
  - Covers: C-019
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "I / P0.3" step 1. The tests fail on `todo!()`, not on a compile error.
    Test command (it replaces the generated Test line): `cargo test -p ocx_oci --lib package_identity`.
- [ ] **Step OCI.2:** Implementation, schema decision, clippy and doctests
  - Files: `crates/ocx_oci/src/package_identity.rs`, `crates/ocx_oci/src/lib.rs`, `crates/ocx_oci/README.md`
  - Covers: C-019
  - Details: Read `.claude/artifacts/research_interface_freeze_p0_steps.md`: its "Orchestrator corrections", then section "I / P0.3" steps 2 and 3. Keep the derive when the flatten schema test
    passes, else write the hand `JsonSchema` impl; no test changes in this step. State the
    choice in the commit body. Test command (it replaces the generated Test line):
    `cargo test -p ocx_oci --lib package_identity && cargo clippy -p ocx_oci --all-targets -- -D warnings && cargo test -p ocx_oci --doc`.

### Integration and review

- [ ] All pipelines merged
- [ ] Regenerate once, as one commit (INT-0), in this order:
  1. Every schema golden: `cargo run -q -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json`.
  2. `crates/ocx_sdkgen/src/ir.rs`: the exit code count assertion, 13 to 14.
  3. The SDK golden: `cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust`.
  4. Reference pages: `task website:reference:generate`.
  5. `crates/TEST_TARGET_MAP.toml` case counts; `test/LINT_FLOOR` when the lint tier guard asks for it.
  6. Waivers: re-seed only rows the merged goldens add; a stale row is deleted.
  7. `ledger.toml`: paste the stanzas the compat gate prints, if any.
- [ ] Integration gate, run what the series touched:
  `cargo test -p ocx_exit -p ocx_env -p ocx_oci -p ocx_schema`,
  `cargo test -p ocx_sdkgen -- --skip real_binary`,
  `cargo test -p ocx --lib`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --check`, `task test:lint:structure`, `task scripts:self-test`,
  `task claude:tests`, `task website:reference:check`, the website schema index test, the acceptance trio
  `test_exit_codes.py`, `test_plugin_dispatch.py`, `test_login.py` on a fresh binary; then
  `task verify:mark`.
- [ ] `/hex-review` over the landed range
- [ ] `plan_interface_freeze.md` Status advanced; worktrees and branches removed

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Nothing is pushed by this plan, so no remote state needs restoring.
3. After a revert, rerun step 1 of the integration list so the goldens match the code.

## Risks

| Risk | Mitigation |
|------|------------|
| Three cold cargo builds at once exhaust memory. | `CARGO_BUILD_JOBS=4` per chain; the width is 5 with two chains that never call cargo. |
| The flatten schema of `PackageIdentity` differs from the prediction. | Step OCI.1 writes the schema test first; OCI.2 falls back to a hand impl. |
| A seeded waiver lands in the wrong family file. | Phase 1 families empty their own file; a row left in another file reds as stale and is moved. |
| The null strip changes a generated reference page. | Integration regenerates the reference pages once and runs `task website:reference:check`. |
| The schema changes need ledger rows after all. | Steps GATE.8 to GATE.10 run the live compat gate; integration pastes what it prints. |
| The merged goldens differ from what GATE committed, because CLI adds a code and a slug. | Integration regenerates every golden once and reruns the lint and the gate. |
| A step brief cites a line that moved. | Briefs name the symbol; the step searches for it. |

## Notes

- Findings for the owner at the phase hand-off: `format: uri` on report pointers moved to
  phase 1 (S6.7); the description coverage ratchet moved to phase 3 (D3); the slug-rename
  counts of the research files disagree and the consolidated table states its own.
- After this plan: P0.C in the consumer repositories, then the phase push by the owner, then
  WS3 with a `launcher-build.yml` run on the pushed branch.
