# Plan: Pass credentials and the binary pin to child processes

## Status
- State:   review         <!-- planning → plan-approved → executing → review → done -->
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-03
- Next:    /hex-finalize
- Reviewed: 6860202b <!-- review call 1; the fix-pass commits after it were gated, not re-reviewed -->
- Repos:   <!-- frozen at execution start; bases are never re-resolved -->
  - `.`          /home/mherwig/.herdr/worktrees/ocx/tri/.agents/worktrees/exec-child-env-removals  trunk `main` base `94d619687c7fba41c4a92d5a076e31388cdddda1`  landed: no
  - `ocx-mirror` /home/mherwig/dev/ocx-sh/ocx-mirror  trunk `main` base `e8657d2a62d0993494d7dc4ab72f3beba8769178`  landed: no

## Overview

- Source: `.agents/discussions/exec-child-env-removals.md`, ratified by the owner on 2026-12-03. Resolves [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801). Follows [ocx-sh/ocx#784](https://github.com/ocx-sh/ocx/pull/784), merged 2026-12-02.
- Scope: small (1–3 days). Reversibility: two-way door. It is a breaking change of an interface (the child environment), announced by the commit subject.
- Base: `origin/main` at or after `94d61968`. Do not start from the `tri` worktree while its rebase is open.
- Research, not repeated: `.agents/research/research_exec-child-env-removals-codebase.md`, `.agents/research/research_exec-child-env-removals-prior-art.md` (both 2026-12-03, gitignored; copy into `.claude/artifacts/` before an ADR cites them).

## Objective

A process started by `ocx` keeps the caller's credential variables. The vendored launcher keeps the caller's `OCX_BINARY_PIN`. The set of variables `ocx` removes at a spawn shrinks to its own plumbing.

| Variable | Before | After |
|---|---|---|
| `OCX_SIGNING_KEY`, `OCX_KEY_PASSWORD`, `OCX_IDENTITY_TOKEN`, `OCX_TELEMETRY_HEADERS`, `OCX_ANNOUNCE_GIT_TOKEN` ("the five") | removed from every child | passed, except under `--clean` |
| `OCX_BINARY_PIN` | set by `ocx exec`; removed by the vendored launcher | set by `ocx exec`; passed by the vendored launcher |
| `__OCX_ENV_STATE` | replaced by `ocx exec`; removed by the vendored launcher | unchanged |
| `__OCX_ENV_PWD`, `__OCX_ENV_STOOD_DOWN` | removed | unchanged |

## Scope

### In scope
- The projection every spawn shares (`ocx exec`, `ocx package exec`, `ocx launcher exec`, plugin dispatch) and the vendored launcher's `unset` list.
- Unit tests, acceptance tests, `--help` text, the generated environment reference, hand-written docs, agent rules and ADR amendments that state the old rule.
- `ocx-mirror`, which has a test and a validation rule built on plugin dispatch removing three of the five.

### Out of scope
- What `__OCX_ENV_STATE` carries, and its format.
- Folding `__OCX_ENV_PWD` into the state.
- A new flag. `--clean` already starts the child from an empty environment; `ocx exec -- env -u NAME <cmd>` removes one name.
- Which binary a bare nested `ocx` resolves to.
- `OCX_AUTH_*` and `OCX_ANNOUNCE_TOKEN`, which already pass.
- Vendored directories already on disk. They keep their recorded `unset` list until regenerated.
- `e2e-index/scripts/sign-catalog.sh:42`, whose workaround comment goes stale. Follow-up there, not in this series.
- `crates/ocx_schema/contract/baseline/**`. Only `task contract:rotate` writes it.

## Technical Approach

### Key decisions

| ID | Decision | Reason |
|---|---|---|
| D1 | `unforwarded_keys()` drops `Propagation::Credential`. | Owner ruling, 2026-12-03. |
| D2 | `unset_keys()` drops the chained `OCX_BINARY_PIN`. It becomes `unforwarded_keys()`, sorted. | Owner ruling, 2026-12-03. |
| D3 | `Propagation::Credential` stays as a class, with a new meaning: a secret that is never recorded in `__OCX_ENV_STATE` in any form. | The discussion recommended merging it into `SecretInput`. Discovery found one remaining difference: `is_never_recorded` (`crates/ocx_package_manager/src/exec_env.rs:326-336`, duplicated at `crates/ocx_package_manager/src/activation.rs:1477-1482`) forbids any record for a `Credential` or an `OCX_AUTH_*` name. A `SecretInput` outside `OCX_AUTH_*`, such as `OCX_ANNOUNCE_TOKEN`, is recorded with its value as a prior when a package `env` row sets it. A merge would start recording the five. Keeping the class changes no state record, no `cli.json` label and no `ocx_env` API; `registry_tests.rs:163` stays green. Open question 2. |
| D4 | Plugin dispatch passes the five, because it uses the same projection (`crates/ocx_cli/src/app/plugin_dispatch.rs:127-143`). | One projection at every spawn (`adr_exec_env_model.md` D1). Not ruled on by the owner. Open question 1. |
| D5 | The script host of `ocx package test --script` is one more spawn path: a child started by `ocx.run` inherits the five. The script itself cannot read them with `ocx.env` or set them in an `ocx.run` overlay; the five join the reserved names beside `OCX_AUTH_*`. | `spawn_capture` (`crates/ocx_script/src/ocx_module.rs:87-89`) builds the child from the projected environment, so D1 reaches it. Reserving a name gates only the overlay (`:330`) and the read (`:381`); it does not filter the child, and `OCX_AUTH_*` already reaches `ocx.run` children today. Not ruled on by the owner; part of open question 1. |
| D6 | The hand-written record fixtures (`GOLDEN_DIRECT`, `cmake_example`) take the writer's three-name list. | They show 7 names today, a list the writer never produced. |

### Options considered

| Option | Rule count | Mirror work | Risk | Verdict |
|---|---|---|---|---|
| A. One rule: the five pass at every spawn path | lowest | flip one test, drop one validation rule, 3 doc lines | a plugin on `PATH` sees the credentials | chosen (D4) |
| B. Pass for `ocx exec` and launchers, keep the removal for plugins | one extra rule, in `plugin_dispatch.rs` | none | the two paths drift again, the state that opened #801 | fallback if open question 1 is answered "keep" |
| C. Merge `Credential` into `SecretInput` as well | lowest | also delete `credential_keys()` callers | changes state records and a `cli.json` label | rejected (D3) |

Reversibility: restoring the removal is one line in `unforwarded_keys()`; vendored directories written in between keep the shorter list until regenerated.

### Error taxonomy

No new error, exit code or slug. Two existing refusals must keep holding:

| Case | Behaviour | Remediation shown |
|---|---|---|
| A package `env` row names one of the five | The direct record is not written. Today this refusal comes from the `unset` collision (`crates/ocx_launch/src/launch.rs:600-603`); after D1 it must come from an explicit rule (C-006). | existing reserved-key message |
| A script calls `ocx.env("OCX_SIGNING_KEY")` or sets it in an `ocx.run` overlay | Treated exactly as an `OCX_AUTH_*` name is (C-007). A child of `ocx.run` still inherits the caller's value. | existing reserved-key behaviour |

### Edge cases

- `--clean`: the child starts empty, so the five stay absent. This is the documented way to withhold them.
- A vendored directory written before this change still removes its nine recorded names. `ocx_shim` applies `unset` as data (`crates/ocx_shim/src/direct.rs:880-882`); the existing test `an_unset_key_is_gone_from_the_child` covers it.
- A caller with no pin set: the vendored child has no `OCX_BINARY_PIN`, as today.
- A value of the form `env://NAME`: the variable and its target both reach the child now.
- Windows: environment keys compare case-insensitively; `is_never_recorded` already folds case.

## Component Contracts

Testable without reading the code. "Layer" and "Isolate" are the default and `--isolate` modes; "Clean" is `--clean`.

- **C-001** `exec_env::unforwarded_keys()` yields exactly `__OCX_ENV_PWD`, `__OCX_ENV_STATE`, `__OCX_ENV_STOOD_DOWN`. It yields none of the five and not `OCX_BINARY_PIN`.
- **C-002** For each of the five: when the caller's environment holds `NAME=v`, the projected child environment holds `NAME=v` under Layer and Isolate, and has no `NAME` under Clean. When the caller did not set it, the child has no `NAME` in any mode.
- **C-003** None of the five appears in an encoded `__OCX_ENV_STATE`: not as an applied value, a replay entry or a prior, in any mode. `is_never_recorded(NAME)` is true for each, in any letter case.
- **C-004** `launcher::direct::unset_keys()` equals `unforwarded_keys()` sorted and deduplicated: exactly the three names of C-001. Every `direct` record `ocx vendor` writes has `unset` equal to that list.
- **C-005** `ocx_env::credential_keys()` still returns exactly the five. Its doc and the `Propagation::Credential` doc say "never recorded in state" and no longer say "removed at spawn". The `cli.json` propagation label of the five stays `credential`.
- **C-006** Writing a direct record whose `env` holds a key equal to one of the five (compared ASCII-case-insensitively) fails with the existing reserved-key error. So does a key equal to `OCX_BINARY_PIN` or starting with `__OCX_`, as today. Today the credential refusal exists only because the key collides with `unset`; after D1 the writer refuses it itself.
- **C-007** In the script host, `is_reserved_env_key(NAME)` is true for each of the five, in any letter case. `ocx.env(NAME)` and an `ocx.run` overlay naming it behave exactly as they do for `OCX_AUTH_X`. A child started by `ocx.run` without an overlay sees each of the five the caller set.
- **C-008** The plugin child environment built by plugin dispatch holds each of the five the caller set, with the caller's value.
- **C-009** (checked by `cli_help_text_has_no_internal_references`, the `cli.json` golden diff read in I1, and a new assertion that the `--key` help holds neither "strip" nor "scrub") `ocx <cmd> --help` for the `--key` option no longer says ocx strips the variable from child processes. The doc text of the five in `crates/ocx_env/src/vars.rs` says the variable is inherited by child processes and never written into the state; the text for `OCX_TELEMETRY_HEADERS` no longer says a nested `ocx` does not see it.
- **C-010** (`ocx-mirror`) A `sign:` reference `env://OCX_SIGNING_KEY`, `env://OCX_KEY_PASSWORD` or `env://OCX_IDENTITY_TOKEN` is accepted by spec validation; `is_dispatch_scrubbed` is gone. A plugin started by `ocx` sees the three variables the operator exported.

## User-Experience Scenarios

- **S-001** Action: `OCX_SIGNING_KEY=k OCX_KEY_PASSWORD=p OCX_IDENTITY_TOKEN=t OCX_TELEMETRY_HEADERS=h OCX_ANNOUNCE_GIT_TOKEN=g ocx exec -- <env probe>`. Outcome: the probe prints all five with those values. Error case: the same call with `--clean` prints none of them and exits 0.
- **S-002** Action: the same five set, then run a vendored launcher for the env-probe package. Outcome: the probe prints all five. Error case: none; a launcher takes no flags.
- **S-003** Action: `OCX_BINARY_PIN=/some/ocx <vendored launcher>` for the env-probe package. Outcome: the child sees `OCX_BINARY_PIN=/some/ocx` and no `__OCX_ENV_STATE`. Error case: with no pin set by the caller, the child has no `OCX_BINARY_PIN`.
- **S-004** Action: telemetry armed with `OCX_TELEMETRY=1`, the destination in `[telemetry].endpoint` of the config file (the only destination that honours the header variable; an `OTEL_EXPORTER_OTLP_ENDPOINT` destination drops it with a warning), and `OCX_TELEMETRY_HEADERS=x-ocx=secret` in the environment; run `ocx exec -- ocx package pull <pkg>`. Outcome: the inner command's one export carries the header `x-ocx: secret`. Error case: with the header variable unset the export still arrives, without the header.
- **S-005** Action: the five set, then `ocx <plugin>` with a plugin that reports its environment. Outcome: the plugin reports all five.
- **S-006** Action: the five set, then `ocx exec -- ocx shell state --format json`. Outcome: no credential value appears in the report or on stderr, and none of the five is in `applied`. Error case: none.
- **S-007** Action: `ocx package test --script` with a script that calls `ocx.env("OCX_IDENTITY_TOKEN")`. Outcome: the script gets what `ocx.env("OCX_AUTH_X")` gives, never the value. Error case: an `ocx.run` overlay that sets `OCX_IDENTITY_TOKEN` is refused or inert, as for `OCX_AUTH_X`. Third case: `ocx.run("probe", "OCX_IDENTITY_TOKEN")` with no overlay prints the caller's value.

## Contract wave

Committed once on the feature branch before any pipeline starts. No stubs: no new type or function. The wave is the acceptance tests, red until P1 merges.

| File | Change | Covers |
|---|---|---|
| `test/tests/test_vendor_parity.py` | Turn `test_caller_credential_variable_is_absent_in_the_child_as_under_ocx_exec` (`:936`) into the positive case for all five on both spawn paths; rename it. Add the pin case: caller pin visible behind the vendored launcher, no `__OCX_ENV_STATE`. Remove the unused `_EXEC_ONLY` (`:156`) if still unused. | S-001, S-002, S-003 |
| `test/tests/test_exec_layering.py` | Beside `:419`: under `--clean` none of the five reaches the child. | S-001 error case |
| `test/tests/test_vendor_launcher.py` | In `test_vendored_record_has_the_package_table_shape` (`:224`): `document["unset"]` equals the three names. | C-004 |
| `test/tests/test_telemetry_precedence.py` | In the "nested ocx" section (`:442`): the inner export carries the header; use the idiom at `:219`. | S-004 |
| `test/tests/test_plugin_dispatch.py` | Flip `test_plugin_never_inherits_a_credential_variable` (`:547`) and `test_plugin_receives_ambient_input_but_no_credentials` (`~:605`); rename both. | S-005 |
| `test/tests/test_hardening_integrations.py` | Flip `test_plugin_never_receives_a_bearer_credential` (`:447`). Split `test_script_child_never_sees_an_ambient_bearer_credential` (`:585`): its `ocx.run` half (`:592-594`, `stdout == ""`) flips to "the child prints the caller's value"; its `ocx.env` half (`:595`) stays; rename both. Add one of the five to the overlay parametrisation of `test_script_env_overlay_of_an_ocx_control_variable_is_refused_or_inert` (`:604`). Keep `test_shell_state_report_shows_the_composed_literal_and_no_credential_value` (`:190`) unchanged. | S-005, S-006, S-007 |
| `test/tests/test_sign.py` | `test_sign_does_not_forward_identity_token_to_children` (`:812`): it asserts output streams only. Rename and reword the docstring to what it checks: the token is not printed. | S-006 |

Corrected during execution: `test/tests/test_hardening_input.py` held two tests asserting the removal (`…isolate_child…`, `…makes_the_payload_unreadable…`); the fix pass flipped both to the inherited value and kept the never-recorded check (C-003 evidence). Left unchanged and still valid, not edited by any pipeline: the reporter script at `test/tests/test_plugin_dispatch.py:81` (a probe), `test/tests/test_telemetry_transport.py:284,357,510`, and `crates/ocx_package_manager/src/activation.rs:1477` (`is_never_recorded`, read only). In `test/tests/test_sign.py` also reword the section header at `:807` ("Credential exemption").

Each new or renamed test is shown red on the pre-change binary before the wave is committed. A flipped test that is green before P1 is a wrong test.

## Parallelization

| Pipeline | Repo | Scope | Expected Files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|---|
| CW | . | S-001…S-007, C-004 (acceptance tests, red) | `test/tests/test_vendor_parity.py`, `test_exec_layering.py`, `test_vendor_launcher.py`, `test_telemetry_precedence.py`, `test_plugin_dispatch.py`, `test_hardening_integrations.py`, `test_sign.py` | 0 | — | | merged |
| P1 | . | C-001…C-009 | `crates/ocx_env/src/{lib.rs,vars.rs,tests.rs,vars/tests.rs}`, `crates/ocx_config/src/env.rs`, `crates/ocx_package_manager/src/exec_env.rs`, `crates/ocx_package_manager/src/exec_env/{compose_tests.rs,registry_tests.rs}`, `crates/ocx_package_manager/src/launcher/direct.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_launch/src/launch.rs`, `crates/ocx_launch/tests/record.rs`, `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_cli/src/options/key.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_announce/src/forge/credentials.rs`, `crates/ocx_script/src/ocx_module.rs` | 1 | CW | | merged |
| P2 | . | C-009 (prose), records | `website/src/content/docs/{explanation/launcher-forwarding.md,explanation/signing.mdx,publishing/sign-a-release.mdx,publishing/announce-from-ci.md,reference/telemetry.md,guides/telemetry.mdx,guides/vendor.mdx}`, `.claude/rules/subsystem-cli.md`, `.claude/artifacts/{adr_exec_env_model.md,adr_otel_telemetry.md,adr_unified_launcher.md,adr_vendor_rules_ocx_remote_execution.md,system_design_vendor_rules_ocx.md}` | 1 | CW | | merged |
| P3 | ocx-mirror | C-010 (starts once P1 is committed on the ocx feature branch: the `external/ocx` pin points at it) | `crates/ocx_mirror_spec/src/validate.rs`, `crates/ocx_mirror_spec/src/sign_config/tests.rs`, `test/tests/test_signing_dispatch.py`, `docs/reference/environment.md`, `docs/reference/mirror-yml.md`, `external/ocx` (pin) | 2 | P1 | | merged |
| I1 | . | hub files, gates, all IDs end to end | `crates/ocx_schema/tests/golden/{cli.json,cli-schema.json}`, `website/src/content/docs/reference/environment.md`, `test/SUITE_FLOOR` | 3 | P1, P2, P3 | | merged |

```mermaid
graph TD
  subgraph W0[Wave 0]
    CW[CW contract tests]
  end
  subgraph W1[Wave 1]
    P1[P1 projection, launcher, plugin, script host]
    P2[P2 docs and records]
  end
  subgraph W2[Wave 2]
    P3[P3 ocx-mirror]
  end
  subgraph W3[Wave 3]
    I1[I1 hub files and gates]
  end
  CW --> P1
  CW --> P2
  P1 --> P3
  P1 --> I1
  P2 --> I1
  P3 --> I1
```

- Critical path: CW → P1 → P3 → I1.
- Shippable after wave: 3 — ocx and ocx-mirror land together. Wave 1 alone leaves `task satellite:contract` red, because the mirror's dispatch test asserts the removal.
- P1 is one pipeline, not three: every Rust change reads or tests the same `Propagation` class and `unforwarded_keys()`, so no contract separates them.
- Hub files belong to no pipeline: the two schema goldens, the generated `reference/environment.md` and `test/SUITE_FLOOR` are regenerated once in I1.

## Pipeline steps

Each step is a brief for a fresh agent. Read `.agents/discussions/exec-child-env-removals.md` and this plan's contracts first. Run the narrowest test the step touches; no `task verify`.

### P1 — projection, launcher, plugin, script host

1. **Projection.** In `crates/ocx_package_manager/src/exec_env.rs`: remove `Propagation::Credential` from `unforwarded_keys()` (`:258-262`); fix the doc of `remove_unforwarded` (`:249-256`). Leave `is_never_recorded` (`:329`) and `set_binary_pin` alone. Tests: in `exec_env/compose_tests.rs` split `credentials_and_hook_local_variables_are_removed_in_every_mode` (`:260-276`) into a hook-local removal test and a credential test for C-002; in `exec_env/registry_tests.rs:96` move the `Credential` arm to the inherited arm (`:84`). Add a unit test for C-001. Keep `state_tests.rs:429,454` and `compose_tests.rs:558` green untouched: they are C-003. Check: `cargo test -p ocx_package_manager exec_env`.
2. **Vendored launcher and record fixtures.** In `crates/ocx_package_manager/src/launcher/direct.rs`: drop the `OCX_BINARY_PIN` chain from `unset_keys()` (`:78-85`); fix the comment at `:34`. C-006: the refusal of a credential `env` key comes only from the `unset` collision in `DirectRecord::validate` (`crates/ocx_launch/src/launch.rs:600-603`), so it disappears with D1. Add the check in `write_direct_launcher_for`, before the record is validated: refuse an `env` key that matches `ocx_env::credential_keys()` under `eq_ignore_ascii_case`, with the existing reserved-key error. `ocx_launch` links no `ocx_*` crate, so the check cannot live in `validate`. Keep the loop of `reserved_env_key_is_refused` (`:159-190`); replace the assertions at `:187-188` with the exact three-name list. In `crates/ocx_package_manager/src/tasks/vendor.rs` extend `every_written_record_unsets_the_writers_keys` (`:2057-2085`) with the exact three names (C-004). Update `GOLDEN_DIRECT` and `golden_direct()` in `crates/ocx_launch/src/launch.rs` (`:1144`, `:1172-1180`) and `cmake_example` in `crates/ocx_launch/tests/record.rs:21` to the three names (D6). Do not change `DirectRecord::validate`. Check: `cargo test -p ocx_package_manager launcher vendor` and `cargo test -p ocx_launch`.
3. **Plugin dispatch.** In `crates/ocx_cli/src/app/plugin_dispatch.rs`: fix the doc at `:111-112` and the comment at `:144`; turn `plugin_command_carries_no_credential_key` (`:213-246`) into the positive test for C-008. Check: `cargo test -p ocx plugin_dispatch`.
4. **Script host.** In `crates/ocx_script/src/ocx_module.rs`: make `is_reserved_env_key` (`:50-57`) true for `ocx_env::credential_keys()`, case-insensitively; `ocx_script` already depends on `ocx_env`. Do not filter `base_env` in `spawn_capture` (`:87-89`). Add a unit test for C-007 that compares the outcome with `OCX_AUTH_X`. Check: `cargo test -p ocx_script`.
5. **Declarations, help and comments.** Add a unit test that the `--key` help text holds neither "strip" nor "scrub" (C-009). In `crates/ocx_env/src/lib.rs`: reword the `Propagation::Credential` doc (`:98`) and the `credential_keys()` doc (`:529-542`) per C-005. In `crates/ocx_env/src/vars.rs`: reword the doc text of the five (`:434`, `:445`, `:453`, `:464`, `:482`) and of `OCX_ANNOUNCE_GIT_USERNAME` (`:485`) per C-009; keep each first line a complete summary, because it becomes `summary` in `cli.json`. Rename the tests whose names state the removal, assertions unchanged: `credential_class_is_exactly_the_scrubbed_secrets`, `removed_at_spawn_classes_hold_no_pattern` and its comment (`crates/ocx_env/src/vars/tests.rs:231-241`, `:303-308`), `credential_keys_are_exactly_the_five_scrubbed_credentials` (`crates/ocx_env/src/tests.rs:194-207`); reword the messages at `crates/ocx_config/src/env.rs:762-773,800-808`. Reword the `--key` help in `crates/ocx_cli/src/options/key.rs:16-18` and the comments at `crates/ocx_cli/src/command/package_sign_common.rs:170` and `crates/ocx_announce/src/forge/credentials.rs:89`. Follow `.claude/rules/quality-cli-help.md` and `.claude/rules/code-docs.md`. Check: `cargo test -p ocx_env` and `cargo test -p ocx_config env`.

### P2 — docs and records

1. **Website prose.** Rewrite each sentence that states the removal: `explanation/launcher-forwarding.md:50`, `explanation/signing.mdx:242`, `publishing/sign-a-release.mdx:112,121`, `publishing/announce-from-ci.md:292`, `reference/telemetry.md:147`, `guides/telemetry.mdx:124,128`, `guides/vendor.mdx:96`. State the new rule once per page: child processes inherit the variable; `--clean` starts a child without it. No migration prose. Do not edit `reference/environment.md`; it is generated in I1. Follow `.claude/rules/docs-style.md` and `docs-quality.md`.
2. **Rules and ADRs.** Rewrite `.claude/rules/subsystem-cli.md` § "Credential exemption" and every line from the plugin-dispatch paragraph (`~:392`, `:405`) through `~:447` ("`Command::envs` only adds", "`app/plugin_dispatch.rs` … removes explicitly") to the new rule: the five are inherited at every spawn, never recorded in state, and reserved in the script host. Amend the records in each file's own convention: `adr_exec_env_model.md` inline with `(amended 2026-12-03, #801)` at `:56`, `:229`, `:293`, `:305`, `:622`; `adr_otel_telemetry.md` with a new `## Amendment 2026-12-03` covering D-3 (`:184`), `:365`, `:435`, R-13 (`:555`); `adr_unified_launcher.md` and `adr_vendor_rules_ocx_remote_execution.md` with an appended `## Amendment 2026-12-03` covering the example record (`:359`), R-3 (`:224`) and OQ-27 (`:263`); `system_design_vendor_rules_ocx.md` at `:283`, `:289`, `:474`. Each amendment cites the discussion file and [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801). Run `task claude:tests`.

### P3 — ocx-mirror

Checkout `/home/mherwig/dev/ocx-sh/ocx-mirror`, in its own worktree from `origin/main`. Read that repo's `CLAUDE.md` first.

1. **Validation.** Remove `is_dispatch_scrubbed` and its refusal (`crates/ocx_mirror_spec/src/validate.rs:640-646`, `:777`); turn the cases at `crates/ocx_mirror_spec/src/sign_config/tests.rs:532,555` into acceptance cases (C-010). Leave `crates/ocx_mirror_pipeline/src/ocx_cli.rs:52-58`: passing the two secrets per child still works.
2. **Dispatch test and docs.** Flip `test/tests/test_signing_dispatch.py:155-204` to assert the plugin sees the three variables. Rewrite `docs/reference/environment.md:114,159,173` and `docs/reference/mirror-yml.md:1203,1205`. Move the `external/ocx` pin to the ocx feature branch head.

### I1 — hub files and gates

1. Regenerate `crates/ocx_schema/tests/golden/cli.json` and `cli-schema.json` (`cargo run -p ocx_schema -- cli > …`, same for `cli-schema`; see `crates/ocx_schema/tests/golden_schemas.rs:24`). Run `task website:reference:generate`. Read each diff: only the reworded help and doc text may change; a changed `propagation` value is a defect (C-005).
2. Update `test/SUITE_FLOOR` only if the wave added or removed test cases.
3. Run `task verify:scoped --force`, then `OCX_MIRROR_DIR=/home/mherwig/dev/ocx-sh/ocx-mirror task satellite:verify` and `task satellite:contract`.
4. Check the two points [ocx-sh/ocx#801](https://github.com/ocx-sh/ocx/issues/801) lists as unchecked against the codebase research file and write the result into the issue: tasks reached through `ocx exec -- task` (none found in this repo), and the flags that travel in `__OCX_ENV_STATE` (seven root flags plus `--no-consent`, `--records-dir`, `--records-name`).

## Files to modify

The Parallelization table is the list. Read but not modified: `crates/ocx_shim/src/direct.rs`, `crates/ocx_config/src/exec_state/decode.rs`, `crates/ocx_sdkgen/**`, `crates/ocx_schema/contract/**`.

## Testing strategy

- Unit, from the contracts: C-001 and C-002 in `exec_env/compose_tests.rs` and `registry_tests.rs`; C-003 by the existing `state_tests.rs:429,454`; C-004 and C-006 in `launcher/direct.rs` and `tasks/vendor.rs`; C-005 by the existing `ocx_env` tests after rename; C-007 in `ocx_module.rs`; C-008 in `plugin_dispatch.rs`.
- Acceptance, from the scenarios: the contract wave table.
- Contract ledger: no entry. `crates/ocx_schema/contract/ledger.toml:24-28` says a change in a variable's meaning is recorded by its `cli.json` fields and the `!` commit subject.
- Commit subject for the squashed series: `feat(exec)!: child processes inherit the signing, identity, telemetry and git announce credentials`. Body lists the breaks: the five are no longer removed by `ocx exec`, launchers and plugin dispatch; the vendored launcher no longer removes `OCX_BINARY_PIN`.
- Not covered by any step: Windows and macOS runs. CI is the gate for both.

## Rollback

Revert the series in ocx and in ocx-mirror together. Vendored directories written in between keep the three-name list until regenerated.

## Risks

| Risk | Mitigation |
|---|---|
| A third-party tool under `ocx exec` now receives a signing key the caller exported. | Intended by the owner's ruling. The docs state it and name `--clean`. |
| A test flipped in the wave was already green and proves nothing. | The wave shows each one red on the pre-change binary. |
| `ocx-mirror` lands late and `satellite:contract` is red on main. | P3 is on the critical path and I1 runs both satellite tasks before finalize. |
| C-006 loses its refusal silently when the `unset` collision goes. | P1 step 2 pins it with the existing test loop. |

## Open questions

- [NEEDS CLARIFICATION: do plugins (`ocx-<name>`) and children of a test script's `ocx.run` also inherit the five? The owner ruled for "child processes"; neither path was named, and both have a test today that asserts the removal.]
  Recommended: yes — one projection for every spawn; a plugin is a binary the caller put on `PATH`, and a test script is the package author's own. If the answer is no for plugins, drop P3, C-008, C-010 and S-005 and keep an explicit removal in `plugin_dispatch.rs` (option B). If no for scripts, filter `credential_keys()` out of `base_env` in `spawn_capture` and keep `test_hardening_integrations.py:585` as it is.
- [NEEDS CLARIFICATION: keep `Propagation::Credential` as a class (D3), or merge it into `SecretInput` as the discussion recommended?]
  Recommended: keep — a merge changes what the state records for the five and the `cli.json` label, for no user-visible gain.
- [NEEDS CLARIFICATION: `ocx-mirror` has no `Federation:` bullet in `.agents/memory/hex.md`, so `/hex-execute` has no grant to write there.]
  Recommended: add the key `ocx-mirror` → `/home/mherwig/dev/ocx-sh/ocx-mirror` (trunk `main`) before P3 starts; until then P3 is reported as blocked, never skipped.

## Schedule log

- 2026-12-03T13:37:02Z · merged CW @ e0f6f81a · ready: P1, P2 · blocked: P3 (P1), I1 (P1, P2, P3)
- 2026-12-03T13:37:02Z · merged P2 @ 64c25697 · ready: — · blocked: P3 (P1), I1 (P1, P3)
- 2026-12-03T13:48:46Z · merged P1 @ ea58b047 · ready: P3 · blocked: I1 (P3)
- 2026-12-03 · merged P3 @ ocx-mirror 7badbcb · ready: I1 · blocked: —
- 2026-12-03 · I1: hub files regenerated @ 6860202b; first gate red at `test:lint:structure` (code-docs ratchet) plus two stale tests in `test_hardening_input.py`; review call 1 verdict Needs Work, no security Block
- 2026-12-03 · fix pass 1 merged: tests aaa15cc6, docs ab27a97a, Rust 2e0690a1 (ocx); ef7b20d merged @ c4b2691 (ocx-mirror); the `external/ocx` pin moves at finalize, once the ocx branch is pushed and the commit is fetchable
- 2026-12-03 · I1 gate green @ 0434c312: `task verify:scoped --force` exit 0 (Bazel unit 82/82 targets, scoped acceptance 1410 passed, lint 820 passed); `task satellite:verify` exit 0 against the ocx-mirror feature branch; ocx-mirror `test_signing_dispatch.py` + `test_signing.py` 13 passed with `external/ocx` checked out at 0434c312 (checkout only, pin not committed)
- 2026-12-03 · I1 step 4, the two unchecked points of ocx-sh/ocx#801, not posted to the issue (outward-facing, the owner's call): no `ocx exec -- task` nested signing exists in this repository; the flags that travel in `__OCX_ENV_STATE` are `--config`, `--remote`, `--offline`, `--frozen`, `--index`, `--blob-dir`, `--blob-cache-dir`, `--no-consent`, `--records-dir`, `--records-name`
