# Plan: interface freeze, phase 1 (renames, exit codes, CLI edges, state keys)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-13
- Next:     none
- Reviewed: 68be54c8f27f688ef26ec391635618022eba01bf
- **Plan:** plan_interface_freeze_p1
- **Parent plan:** plan_interface_freeze (resume after Step: finalized)
- **Active phase:** 1 - Renames, exit codes, CLI edges, state keys
- **Step:** /hex-plan → plan-approved
- **Last update:** 2026-12-12 (after e84b7b6e1: refactor(launcher): launch records carry the frozen key names)

---

## Overview

**Status:** Draft
**Date:** 2026-12-12
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P1"
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md)
**Step briefs:** [`research_interface_freeze_p1_steps.md`](./research_interface_freeze_p1_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Make the 0.7.0 machine interface the one the freeze ADR names, in every place a package can
do it alone: rename the released report keys of every family F1 to F11 to their final
names, turn identifier maps into `items` arrays, give every `--check` the exit code 88,
move the CLI edges (global flags, tombstones, plugin lookup, the `--probe` alias), refuse an
invalid `OCX_*` value with exit 78, add `error.retryable`, and rename the released state-file
keys.

After this phase the pipelines have changed behaviour on purpose: a script that reads an old
key, an old exit code or an old flag position sees the break the ADR announces. The commit
subjects carry the changelog lines. Generated files and the ledger are regenerated once, by
the integration step, because no pipeline owns them.

## Scope

### In Scope

The 24 packages of parent plan section 6 "P1", cut into six pipelines (JA, JC, JD, EDGE and ENV in wave 1,
JB in wave 2), plus LINT (one contract-wave step) and the integration step INT-1:

- LINT: the identity lint accepts a plural name on an array of identities (C-019).
- JA: F1 (inspect, closure, env attribution, vendor), F3 (install, pull, which, description
  reports), F11 (clean, removed, prune).
- JB: F2 (cascade check and repair), F4 (deps, lock, update, upgrade), F10a (shell state,
  status).
- JC: F5 (push, copy, patch publish, tags), F6 (signing, attestation, SBOM, verification,
  SDK success words), F9 (announce, claim, export, import, regenerate, index sign), N1 (exit
  79 for `index list`).
- JD: F7 (config reports), F10b (self setup, self update, about, version), F8 (patch reports).
- EDGE: C-PARSE, C-TOMB, C-PLUGIN, C-DEPR, C-POS, R1.
- ENV: ENV-STRICT, C-GLOBAL, WS1, WS4, WS6.
- INT-1: the one integration step (regeneration, ledger, ceilings, exemptions, reader edits).


### Out of Scope

- WS3 (launch record keys): handled outside this plan.
- Every package of phases 2 to 5 (help text, `cli.json` fields, REPORT-INT, ENV-CLEANUP,
  STAB-HELP, S1, docs, the sweep) and the consumer repositories.
- Five variables of ENV-STRICT: `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE`, `OCX_MIRRORS`,
  `OCX_PATCHES` and `OCX_AUTH_<REGISTRY>_TYPE` need readers outside this phase; ENV-CLEANUP
  flips them.
- Help sentences in hub files (`command.rs`, `command/config.rs`, `command/patch.rs`,
  `command/self_group.rs`, `command/package.rs`): STAB-HELP. Hand-written pages no brief
  names (`install-options.mdx`, `move-to-config-v2.mdx`, `roll-out-config-changes.mdx`,
  `configuration.mdx`): D5 and D6.
- Any push. The owner pushes the branch after this phase.

## Research

**Research artifacts:**
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md)
(naming rule, rulings, alignment),
[`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md) (rename list,
root versions),
[`research_interface_freeze_p1_steps.md`](./research_interface_freeze_p1_steps.md) (step
briefs and orchestrator corrections).

Read-only explorers checked every package against the tree at `38b3bc04d`. No explorer ran a
build or a test, so every "red today" statement and every line anchor comes from reading. The
step-brief file opens with the corrections this plan applies: one owner per shared file, the
order inside a pipeline, and the names a brief left open.

## Technical Approach

### Architecture Changes

No new crate. New files:

```tree
crates/
  ocx_config/tests/state_keys.rs       # old-key state files are discarded (WS1)
test/tests/
  test_cli_parse_edges.py              # --version, bare group (C-PARSE)
  test_root_flag_position.py           # seven global flags (C-GLOBAL)
  test_login_deprecated_probe.py       # --no-verify alias (C-DEPR)
  test_env_strict.py                   # exit 78 (ENV-STRICT)
  test_patch_reports.py                # patch report keys (F8)
  test_deps_identity.py                # deps identity triple (F4)
  test_index_list.py                   # exit 79 (N1)
```

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Seven pipelines, each a chain in one worktree: LINT, JA, JC, JD, EDGE and ENV in wave 1, JB in wave 2 behind LINT. | Phase 0 landed every shared stub, lint and hook. One lint change was ruled after it (R6), so LINT owns `lint.rs` and merges before JB starts. |
| N1 runs in JC and C-GLOBAL in ENV, not in CLI. | N1 and F5 both edit `command/index_list.rs`, and N1 and F9 both edit `test_index_servable_snapshot.py`. C-GLOBAL and ENV-STRICT both edit `app/context_options.rs`. A shared file stays in one chain. |
| F10a runs in JB and F10b in JD. | F4 and F10a edit `api/data/status.rs`; F7 and F10b edit `api/data/self_setup.rs`. Each pair now shares a chain. |
| No pipeline owns a hub or generated file. | `ledger.toml`, the goldens, the SDK golden, reference pages, `Cargo.lock`, the floor and target-map files, the acceptance module list and the ceilings would conflict in every merge. A step regenerates what its test reads, runs it, then restores the file with `git checkout -- <path>` before it commits. INT-1 regenerates once, after the merges. No pipeline head passes `contract_lint` or the compat gate before INT-1. A reversed pin in a file another pipeline owns is rewritten there by INT-1. |
| A family empties its waiver file as `waiver = []`; INT-1 lowers the ceilings. | REPORT-INT (phase 2) deletes the empty files. `contract_lint` is red on the pipeline head until INT-1 regenerates the goldens. That is expected. |
| `Dependency.identifier` keeps its name; INT-1 moves its two L11 rows to `exemptions.toml`, citing `adr_interface_freeze.md#decided-to-stay`. | It is a published package-metadata key, and published keys stay. |
| `waiver = []` and ceilings differ from phase 0's "commit the goldens it regenerates". | Phase 0 had one writer per golden at a time. Six pipelines would each rewrite the same files. |
| Reader edits in a module another pipeline owns go to INT-1. | A key read in an acceptance module is one line. A module has one owner per phase, so a second pipeline never edits it. |
| WS1 gets a crate integration test, not an acceptance module. | `read_pause` and `read_pointer` are public, so a seeded old-key file proves the discard without a binary. |

### Execution limits

- At most 3 chains run at once (disk space). Run LINT first (one step, merged before JB starts),
  start JA, JC and JD, then JB, ENV and EDGE as chains finish.
- Each worktree has its own cargo target directory. Never share one `CARGO_TARGET_DIR`
  between worktrees: a shared directory links the wrong crate.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off (`CARGO_PROFILE_DEV_DEBUG=0`).
- No step runs `task verify`, `task verify:scoped` or a workspace-wide `cargo test`.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Root versions and semantic pointers

INT-1 works from this table. A root ends at the v0.6.8 baseline plus 1 exactly when a pointer
the baseline has is renamed, removed or retyped by a planned row. Otherwise it stays at its
baseline version. A root absent from the baseline stays 1. The gate prints the
ledger stanzas; INT-1 changes `doc` to `semantic` for the pointers listed here.

| Family | Roots and their end version | Pointers that become `semantic` |
|--------|-----------------------------|---------------------------------|
| F1 | `InspectReport`, `EnvVars` 1 to 2; `VendorReport`, vendor manifest absent from baseline, 1 | reports `/$defs/ClosureDepOut/properties/identifier`; reports `/$defs/ChainOut/properties/role` (value `index` becomes `image_index`) |
| F2 | `PackageCascadeCheck`, `PackageCascadeRepair` 1 to 2 | none (the gate decides); `SlotStatus` value `ok` becomes `unchanged` |
| F3 | `Installs`, `Paths`, `LocatedPaths`, `WarmedPaths`, `PackageDescriptions`, `PullDryRun` 1 to 2 | reports `/$defs/InstallEntry/properties/identifier`; the `identifier` key of the `WarmedPath` rows |
| F4 | `LockReport`, `UpdateReport`, `VerboseUpdateReport`, `UpgradeReport`, `VerboseUpgradeReport`, `Dependencies`, `FlatDependencies` 1 to 2; `DependenciesTrace` 1 to 2 (row q03: list root `items`); cli `lock`, `update`, `upgrade` 1 to 2 | reports `/$defs/DependencyNode/properties/identifier`, `/$defs/FlatDependency/properties/identifier`, `/$defs/BindingChange/properties/from` and `/to` (they become `from_pinned_identifier` and `to_pinned_identifier`), `/$defs/BindingState/properties/identifier`, `/$defs/DependenciesTraceRoot/properties/paths`; cli `--check` of `lock`, `update`, `upgrade` (exit 65 becomes 88) |
| F5 | `PushReport` 2 to 3 (set once, with F6); `CopyReport`, `PatchPublishReport`, `Tags` 1 to 2 | reports `/$defs/TagsRoot/properties/items` (entry key `identifier`) |
| F6 | `PushReport`, `SignatureReport`, `AttestationReport`, `VerificationReport`, `SbomListingReport`, both `SweepReport` 2 to 3 | `SweptTag.kind` (attestation and signature sweeps) now a category; `SignedPlatformReport.kind`; `SbomListingReport` `summary` replaced by `candidate_counts` |
| F7 | `ConfigUpdateData`, `ConfigSetupData`, `ConfigTestData` 1 to 2; `ConfigUpgradeReport`, `ConfigWhyReport` stay 1 | `ConfigUpdateData` `/properties/status`, `/policy`, `/pinned`, `/drift`; layer `drift` and `blocked`; `chain_unusable`; `ConfigSetupData` `/properties/managed_config`; `ConfigTestData` `/properties/registry_default` |
| F8 | `PatchFreezeReport`, `PatchSyncReport`, `PatchWhyReport` 1 to 2; `PatchTestReport` stays 1 (no baseline pointer of `base`, `companions`, `items` or `PatchTestEntry` is renamed, removed or retyped; `rules` and `unannotated_bases` are additions); `ScriptRunReport` 1 | none established |
| F9 | `AnnounceReport` (`desc_status` becomes `description_status`), `ClaimReport`, `RegenerateReport` 1 to 2; `ExportReport`, `ImportReport`, `IndexSignReport` absent, 1; `Catalog`, `CatalogPreview` 1 | reports `/$defs/AnnounceReport/properties/status` if the gate lists it |
| F10a | `StatusReport` 1 to 2; `ShellStateReport`, `VerboseShellState` stay 2 (no edit of the constant) | `EnvStateReport` `relaxing_policy` (value `home` becomes `ocx_home`); `HookStatus.enabled`; `ShellStateReport.fingerprint_current`; `LockStatus.current`; `toolchain_tree` |
| F10b | `About`, `VersionData`, `VerboseVersionData`, `SelfUpdateData`, `UpdateCheckData` 1 to 2; `SelfSetupData` ends 2; cli `self update` 1 to 2 | cli `self update` (`--check` exits 88, offline exits 81); `SelfSetupData` `extra_ca_certs.certificate_count`; whole-second `built_at` and `committed_at` |
| F11 | `Clean`, `Removed`, `PackagePrune` 1 to 2; `PackageReceipt` stays 1 | reports `/$defs/CleanEntry/properties/status` (a held entry on a dry run is `skipped_held`); `/$defs/RemovedEntry/properties/identifier` if the gate lists it |
| C-POS | cli `launcher exec` ends 2 (the committed golden already shows 2) | none; the gate prints one G07 row and one G04 row |
| N1 | cli `index list` 1 to 2 | cli `index list` packages positional (released exit 0 with an empty list becomes 79) |
| C-GLOBAL | cli `package exec` stays 2 | none; the gate prints one G07 row for `command` (last) |
| ENV-STRICT | no report root | none; the gate prints 19 G14 rows (invalid value exits 78); `OCX_TELEMETRY` has no baseline row, so its flip needs no gate row |
| R1, WS1, WS4, WS6, C-PARSE | `ErrorDocument` stays 1; `IndexSignReport` stays 1 | none |
| LINT | no report root | none |

### Orchestrator rulings

Each ruling of 2026-12-12 wins over a brief that says otherwise. The step-brief file records
each one in its corrections block.

- R1: Pipelines commit no generated or hub file; INT-1 regenerates them once after the merges.
- R1: A reversed pin in a file another pipeline owns is rewritten there by INT-1.
- R1: No pipeline head passes `contract_lint` or the compat gate before INT-1.
- R2: Decided by the owner on 2026-12-12: an invalid `OCX_TELEMETRY` value exits 78, like every other public `OCX_*` variable with a closed grammar. There is no exception. An unset or empty value stays ignored and defers to config; the valid values do not change.
- R2: ENV.1 flips the `OCX_TELEMETRY` row and removes the warn-and-continue arm of the telemetry gate. It also amends `adr_otel_telemetry.md` D-2, which pinned the old behaviour, with a dated amendment line.
- R2: ENV.3 flips the two precedence cases and the three hand-written telemetry pages that state the old behaviour. The generated `reference/environment.md` is regenerated at INT-1.
- R3: `AnnounceReport.desc_status` is renamed `description_status`, with the same type and values.
- R3: The three announce acceptance modules assert it under the new key.
- R3: The lint ban list matches exact names, so `description_status` passes L18.
- R4: `PushReport.annotations_written` becomes `annotations`, a list of `{key, value}` rows.
- R5: `BindingChange` carries the flat keys `from_pinned_identifier` and `to_pinned_identifier`.
- R5: `tag` stays on `BindingChange`, and `LockEntry` gains no identity keys.
- R6: `DependenciesTrace` becomes a list root: `items`, each item `{identifiers: [...]}`, root first.
- R6: `message` stays, plain output is unchanged, and `DependenciesTraceRoot` ends at version 2.
- R6: Both L19 waiver rows on the trace `paths` key end in F4.
- R6: Step LINT.1 teaches the identity lint to accept a plural name on an array of identities.
- R7: The F2 names stand: `logical_identifier`, `committed_digest`, `live_digest`, `unchanged`, `result`.
- R7: `RepairEntry.status` is `repaired`, `would_repair` or `unchanged`.
- R7: An entry whose writes were all refused, raced or failed stays `unchanged`, with the detail in its outcomes, and the exit is 65.
- R8: The F10a enum names and values stand.
- R9: A held entry on a clean dry run carries status `skipped_held`, never `would_delete`; `held_by` stays.
- R10: The positional of `index sign` is `index_dir`, with value name `INDEX_DIR`.
- R11: The JSON identifier of an F3 row is the registry-qualified `PackageRef`; plain output keeps the caller's spelling.
- R11: `locate_all` is not widened; a `which` row carries `pinned_identifier` and `digest` only where the pin is known.
- R12: INT-1 writes the L11 exemptions for `Dependency.identifier`, citing `adr_interface_freeze.md#decided-to-stay`.
- R13: `taskfiles/baseline.taskfile.yml` is template-owned and is not edited; the parent plan section 8 names it.
- R14: The launch record change has landed on the feature branch; line anchors in the files it touched have moved.
- R15: Names these rulings add to the rename table are rows q01 to q14 at its end.
- R16: The pipeline for the CLI edge steps is named EDGE, not CLI. Phase 0 committed steps CLI.1 to CLI.10 on this branch, and the plan tool matches a step by its id alone, so it read ten phase 1 steps as done.
- R17: The LINT step sits under "Pipeline steps", not under "Contract wave". A step under that heading made the plan tool run it twice, once as the wave and once as pipeline LINT.

Rulings of 2026-12-13, decided by the owner after the first review round. They win over any contract, scenario or step text above that says otherwise.

- R18: One rule for every `--check`: exit 0 when there is nothing to do, 88 when the plain run would do work, and otherwise the code the plain run would fail with. A check that could not be made is an error with the code of its cause and an error document, never a status with exit 0. This reverses parent correction 13 for the could-not-check case. "Nothing configured" (`config update --check`) and "no successor" (`config upgrade --check`) are verdicts and stay exit 0.
- R18: `self update` and `self update --check` fail by cause when the probe or the comparison could not run: offline 81, registry failure by its own classification, repository or release not found 79, an unreadable or unparsable version 65. The `skipped` status and `skipped_reason` leave the self update reports. `pulled` keeps exit 75. The background update notice keeps swallowing every failure.
- R18: `config update --check` fails by cause where it printed `check_unavailable`; that status value leaves the report.
- R19: `config update --check` with a moved layer that needs a newer ocx prints its report and exits 82. `config upgrade --check` with a blocked successor does the same.
- R20: `index list` with several packages fails whole on any failure and prints no rows. When every failure is a missing name it exits 79, and its message names every missing package in request order.
- R21: The refusal of a digest reference by a tag-only command (`symlink_requires_tag`) exits 64. Whether such a command can accept a digest is recorded as a follow-up, not built here.
- R22: `subject_digest` leaves the signature, attestation, verification and SBOM rows; `digest` is the one key.
- R23: A row whose digest is always known declares `pinned_identifier` and `digest` as required; a row that never has one declares `identifier` only. `pinned_identifier` is always built from the row's `identifier` and `digest`.
- R18, detail settled in execution: `config upgrade --check` and the plain `config upgrade` read a damaged or newer stored pointer as no pointer and evaluate the seed, so the check answers `would_move` 88, `no_successor` 0, `blocked` 82 or offline 81 as the plain run does. The status `unreadable` stays at exit 0 only for a successor candidate that could not be read, which the plain run reports the same way. `self setup` fails by cause when its bootstrap probe fails (80, 75, 69, 79, 65). A missing repository is `repository_not_found` on every path; the slug `self_update_repository_not_found` is removed. `not_configured` and `no_successor` stay exit 0. An own version that cannot be read or parsed exits 65. A layer the registry no longer serves exits 79, as the plain update does. A legacy root whose payload cannot be fetched or read fails by cause on `config upgrade`, `config upgrade --check` and `config update` (65 for a damaged payload, else the registry's code); `unreadable` is printed only when the root was read and no successor it names could be read or verified.
  - Amended 2026-12-13 (owner rulings R24 and R27): that last clause no longer holds. A successor that cannot be read or verified fails `config upgrade` and `config update`, plain and `--check`, with the code of the first failing candidate's cause; `unreadable` leaves both reports.
- R19, limit: the check reads the header of a moved layer and of its bases, for the `requires` gate only. A missing base, a base that is not a config document and a malformed header fail with the plain update's error. The check does not repeat the body parse, signature verification, the mirror gate or the size bounds, and it stops at the walk bound of 32 documents; a failure only those steps find is seen by the plain run alone. The guides say so.
- C13, detail settled in execution: `config why` and `config test` print a URL value as scheme, host and path only. Userinfo, the query and the fragment are dropped whole, a URL written inside them included. One wrapping pair around a URL (quotes, backticks, angle, round or square brackets) is kept in the output. Stated limits, in the `redact_text` doc comment: prose before a URL that holds a space, a scheme-less `user:token@host/path`, a token glued before a scheme, and a token that is part of the path.
- R20, detail: several missing packages are one `ResolveFailed` batch (exit 79, `package_not_found`), the same error the install family raises. A failure that is not a missing package wins over missing names, the first one in request order; the batch is reported only when every failure is a missing package.
- R21, consequence: the changed exit code of a released slug moved the errors document to v2 in this phase. The slug-rename package of phase 2 keeps v2.
- R23, sorting as landed: required pin on PushReport, SignatureReport, AttestationReport, VerificationReport, SbomEntry, InstallEntry, DryRunEntry, WarmedPath, VendoredPackageRow, PathEntry, VendorPackage, ClosureDepOut, DependencyNode, FlatDependency, LocatedPath; optional pin on TagsEntry, RemovedEntry (an uninstall without a readable digest file and every deselect report the identifier alone), ExportedPackageRow, ImportedItem, PackageInspect (the list `OPTIONAL_PIN_ROWS` of lint L19); `identifier` only on AnnounceReport, ClaimReport, CascadeReport, Dependency, PackageDescription, PackageReceipt, RefusedEntry, UpdateCheckData.

## Component Contracts

- **C-001** Rename recipe. For every report root a family renames, the JSON the command prints holds the final names of `research_interface_freeze_renames.md` and none of the old ones; its `schema_version` is the v0.6.8 baseline plus 1 when a baseline pointer of the root is renamed, removed or retyped (a root absent from the baseline stays 1, the seven roots at baseline 2 end at 3, `PatchTestReport` stays 1); the family waiver file ends as `waiver = []`, except F1.toml and F4.toml, which each keep the one L11 row on `Dependency.identifier` until INT-1 moves it to `exemptions.toml`. The two L19 rows on the `DependenciesTrace` paths end in F4. Integration checks the versions against the table in Technical Approach.
- **C-002** Identity triple. A row that names a package carries `identifier` (registry-qualified, never digest-bearing); a pinned row carries `pinned_identifier` and `digest` too, always all three together; an unpinned row carries `identifier` only. No row keeps `package`, `pinned_digest`, `pinned` or a digest-bearing `identifier`. The key `identifier` has one meaning in every report. In JSON the identifier is the registry-qualified package reference; plain output keeps the caller's spelling. A `which` row carries `pinned_identifier` and `digest` only where the pin is known. A binding change carries the flat keys `from_pinned_identifier` and `to_pinned_identifier`; `tag` stays.
- **C-003** Map turned into items. `Installs`, `Paths`, `LocatedPaths`, `WarmedPaths`, `PackageDescriptions` and the tags report print `items`, an array of rows in request order, each row with its `identifier`. A repeated argument gives a repeated row. No root keeps a map keyed by an identifier. The `deps --why` trace is a list root too: `items`, each item `{identifiers: [...]}` with the root first; `message` stays and plain output is unchanged.
- **C-004** Status words. A dry run says so with a status word, never with a `dry_run` boolean: `would_delete`, `would_repair`, `would_pull`, `would_copy`; a held entry on a clean dry run says `skipped_held`; an unchanged entry says `unchanged` (a repair entry whose writes were all refused, raced or failed stays `unchanged` and the exit is 65); a landed copy says `added`; a finished sweep leg says `succeeded`. `SweptStatus` and `SUCCESS_STATUSES` agree, so the generated `is_success` is true for `succeeded`.
- **C-005** Plain booleans and enums. A count or flag that was omitted when false or zero is always emitted (`reload_hint`, `pre_existing`, `replay_counts`, `certificate_count`, the seven policy flags); a third state is an enum, never an absent key (`HookStatus.enabled`, `fingerprint_current`, `LockStatus.current`); `candidate_counts` replaces `summary` in the SBOM listing.
- **C-006** Exit 88 for pending work. Every `--check` of `lock`, `update`, `upgrade`, `config update`, `config upgrade`, `self update` and the cascade `check` and `repair` dry run exits 88 when work is pending and 0 when none is. In `--format json` mode stdout holds the report and no error document is printed. `lock --check` has no report: its stdout is empty in both modes (declared output mode `Empty`) and the verdict line goes to stderr. A cascade check whose only finding is unrepairable keeps exit 65. Amended 2026-12-13 (R18, R19): a check that could not be made fails with the code of its cause, and a blocked config move exits 82 after its report.
- **C-007** Exit 81 offline. `ocx self update` run offline exits 81 (policy blocked), not 75, and its report names the offline reason. Amended 2026-12-13 (R18): the offline run prints an error document, not a report.
- **C-008** Exit 79 for an unknown package. `ocx index list <name>` for a package the index does not know exits 79 with an error document of kind `not_found` and detail `package_not_found`, offline and online; a digest-bearing identifier exits 64.
- **C-009** Seven global flags. `--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet` and `--color` parse after any subcommand with the same effect as before it; `--config`, `--log-level` and `--global` stay root-only; `--json` and `--format` keep last-wins; `package exec` ends its own flags at `--`, so `-q`, `--json` and `--format` after it reach the child.
- **C-010** No colour in JSON. A `--format json` report holds no ANSI escape byte unless `--color always` is given, whatever `CLICOLOR_FORCE` or the terminal says.
- **C-011** Parse edges. `ocx --version` and `ocx -V` print one line `ocx <version>` and exit 0; a bare command group (`ocx package`, `ocx index`, and the others) prints its help on stderr, leaves stdout empty and exits 64; under `--format json` it prints one usage error document.
- **C-012** Tombstones. Each of the twelve spellings removed in 0.7.0 is refused with exit 64, an empty stdout, first stderr line `error: <old> was removed in 0.7.0` and last stderr line `help: <replacement>`, before plugin lookup; a live spelling of the same words (`index catalog --with-tags`, `ocx exec -- run`) is never refused.
- **C-013** Plugin lookup. `ocx <name>` finds `ocx-<name>` only in absolute entries of `PATH`; a relative or empty entry is ignored; an unknown subcommand within edit distance of a built-in names it as `did you mean '<built-in>'?` before the plugin hint.
- **C-014** Probe alias. `ocx login --probe` and `--no-probe` are the live spellings; `--verify` and `--no-verify` still work, are hidden from help, behave the same, and print exactly one stderr line `warning: <old> is deprecated and will be removed in 1.0.0; use <new>`; the line never reaches stdout.
- **C-015** Positional rename. The first positional of `ocx launcher exec` is named `package_root` in `cli.json` and in the generated SDK.
- **C-016** Invalid environment values. A `Bool`, `Choice` or `Integer` `OCX_*` variable with a closed grammar and an invalid value exits 78 with the variable named in the error; an empty or unset value is ignored; `OCX_UPDATE_CHECK_INTERVAL` is checked the same way; the five variables of correction 5 stay lenient; `OCX_TELEMETRY` is checked like the rest.
- **C-017** Retryable. Every error document carries the required key `error.retryable`, `true` for kind `transient` (exit 75) and `false` for every other kind; the errors schema keeps `schema_version` 1. Amended 2026-12-13 (R21): the errors schema is at `schema_version` 2.
- **C-018** State files. Each released state file takes its final key names and an old-key file is discarded and rebuilt, never read as an alias and never an error: the chain pointer (`format` to `schema_version`, `verified_by` to `signer_identities`), the pause file (`paused_until` to `pause_ends_at`, whole seconds, `pinned_version`), the host capability record (`version` to `schema_version`), the signed catalog (`expires` to `expires_at`) and its high-water record (`expires_high_water` to `highest_expires_at`); `ocx index sign --expires-in <DURATION>` needs a suffix (`s`, `m`, `h`, `d`) and caps at 366 days.
- **C-019** Identity plural. The identity lint accepts `identifiers` and `<role>_identifiers` on a property that is an array of identities, however deeply nested; the same name on a scalar still fires L19, and the singular names are unchanged.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A script runs `ocx install cmake:3.28 --format json` and reads the result. | stdout holds `items`, an array with one row per argument in request order; each row has `identifier`, `pinned_identifier` and `digest`. | A script that reads `packages` finds no key: that is the announced break. |
| S-002 | A CI job runs `ocx lock --check --format json` (or `update`, `upgrade`, `config update`) on a drifted tree. | Exit 88; stdout holds the report (`lock --check` has none, so its stdout is empty); no error document is printed. | A tree with no drift exits 0. An unreadable lock still exits with its own error code, not 88. |
| S-003 | A script runs `ocx version --offline` or `ocx package exec cmake -- sh -c 'echo $1' _ -q`. | The first behaves as `ocx --offline version`; the second prints `-q`, so the flag reaches the child. | `ocx about --config c.toml` is still refused (exit 64): `--config` stays root-only. |
| S-004 | A user runs `ocx run -- true`. | stderr is `error: 'run' was removed in 0.7.0` then `help: use 'exec'`; stdout is empty; exit 64; no `ocx-run` plugin is looked up. | Under `--format json` one usage error document is printed to stdout as well. |
| S-005 | A user runs `ocx pul` in a directory whose `PATH` holds `.` and an executable `./ocx-pul`. | The relative entry is ignored; the error names `did you mean 'pull'?` before the plugin hint; the marker script never runs. | A plugin on an absolute `PATH` entry still runs. |
| S-006 | A script runs `ocx login --no-verify ghcr.io`. | It behaves as `--no-probe`, and stderr holds one deprecation line naming 1.0.0. | `ocx login --no-probe ghcr.io` prints no warning. |
| S-007 | A shell session sets `OCX_QUIET=banana` and runs `ocx version`. | Exit 78; the error names `OCX_QUIET`. | An empty `OCX_QUIET` is ignored and the command runs. |
| S-008 | A script runs `ocx --offline index list no-such/pkg`. | Exit 79; stdout holds an error document of kind `not_found`, detail `package_not_found`, `retryable` false. | A known package with no tags exits 0 with an empty list. |
| S-009 | A user runs `ocx --version`, then `ocx package` with no subcommand. | The first prints one line and exits 0; the second prints help on stderr and exits 64. | A bare group in `--format json` mode prints one usage error document. |
| S-010 | A client reads the error document of a failed `ocx pull` that hit a registry timeout. | `error.retryable` is `true` beside exit 75. | A refusal such as exit 78 or 79 reports `retryable` false; a client decoding the old shape without the key fails: that is the announced break. |
| S-011 | A host that ran 0.6.8 starts 0.7.0 with an old pause file, chain pointer, capability record and signed catalog still on disk. | Each old-key file is discarded and rebuilt on the next write or read; no command fails; no old key is read. | A host that alternates 0.6.8 and 0.7.0 binaries re-detects libc once per switch and re-pauses; both are fail-open. |

## Interface changes

Every change below breaks a released spelling on purpose, except the global flags, the
tombstone text and the new error key. The changelog line of each is the commit subject.

::::interface-change[Report key renames]{#ic-rename-keys surface=report-json kind=changed compat=breaking}
| Before | After |
|---|---|
| `pinned_digest` on an inspect entry | `pinned_identifier` and `digest` |
| `package` on a report row | `identifier` |
| `dry_run`, `outcome`, `mark`, `reason` on assorted rows | status words and `message` |
| `desc_status` on the announce report | `description_status` |
| `annotations_written` on the push report | `annotations`, a list of `{key, value}` rows |
| `from`, `to` on a lock binding change | `from_pinned_identifier`, `to_pinned_identifier` |
| `paths` of `deps --why`, a list of lists | `items`, each `{identifiers: [...]}` |
| a held entry in `clean --dry-run` | status `skipped_held` |

:::example[Inspect entry before and after]{#ex-rename-keys mode=pseudo shape=cli}
```console
$ ocx package inspect cmake:3.28 --format json
before: {"pinned_digest": "sha256:ab12..."}
after:  {"identifier": "ocx.sh/cmake:3.28", "pinned_identifier": "ocx.sh/cmake:3.28@sha256:ab12...", "digest": "sha256:ab12..."}
```
:::
::::

:::evidence[Inspect uses the frozen identity keys]{#ev-rename-keys level=black-box source=planned result=not-run covers=ic-rename-keys step=JA.1}
Test: test_inspect_report_uses_the_frozen_identity_keys
Step JA.1 writes it in `test/tests/test_package_inspect.py`.
:::

::::interface-change[Identifier maps become items]{#ic-items-rows surface=report-json kind=changed compat=breaking}
| Before | After |
|---|---|
| `packages`, `paths`, `descriptions` maps keyed by identifier | `items`, an array of rows with `identifier` |

:::example[Install report]{#ex-items-rows mode=pseudo shape=cli}
```console
$ ocx install cmake:3.28 --format json
before: {"packages": {"cmake:3.28": {"path": "..."}}}
after:  {"items": [{"identifier": "ocx.sh/cmake:3.28", "pinned_identifier": "...", "digest": "...", "path": "..."}]}
```
:::
::::

:::evidence[Install prints an items array]{#ev-items-rows level=black-box source=planned result=not-run covers=ic-items-rows step=JA.4}
Test: test_install_report_is_an_items_array
Step JA.4 writes it in `test/tests/test_install.py`.
:::

::::interface-change[Exit 88 for every --check]{#ic-exit-88 surface=exit-codes kind=changed compat=breaking}
| Command | Before | After |
|---|---|---|
| `lock --check`, `update --check`, `upgrade --check` on drift | 65 | 88 |
| `config update --check`, `config upgrade --check`, `package cascade check` | 65 or 0 | 88 |
| `self update --check`, update available | 0 | 88 |

:::example[Lock check on a drifted tree]{#ex-exit-88 mode=pseudo shape=cli}
```console
$ ocx lock --check --format json
<empty stdout, no error document; the verdict line is on stderr>
$ echo $?
88
```
:::
::::

:::evidence[Lock check exits 88]{#ev-exit-88 level=black-box source=planned result=not-run covers=ic-exit-88 step=JB.5}
Test: test_lock_check_exits_88_on_drift
Step JB.5 renames and flips `test_lock_check_exits_65_on_drift` in `test/tests/test_lock.py`.
:::

::::interface-change[Root flags after the subcommand]{#ic-global-flags surface=cli-flags kind=changed compat=compatible}
| Flag | Before | After |
|---|---|---|
| `--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet`, `--color` | before the subcommand only | before or after it |

:::example[A global flag after the subcommand]{#ex-global-flags mode=pseudo shape=cli}
```console
$ ocx version --offline
<same output and exit code as: ocx --offline version>
```
:::
::::

:::evidence[Every root flag parses after the subcommand]{#ev-global-flags level=black-box source=planned result=not-run covers=ic-global-flags step=ENV.4}
Test: test_global_flag_after_subcommand
Step ENV.4 writes it in `test/tests/test_root_flag_position.py`.
:::

::::interface-change[Tombstones for removed spellings]{#ic-tombstone surface=cli-flags kind=changed compat=compatible}
| Spelling | Before | After |
|---|---|---|
| the twelve spellings removed in 0.7.0 | clap's own refusal, or a plugin lookup for `run` | a two-line refusal naming the replacement, exit 64 |

:::example[A removed command]{#ex-tombstone mode=pseudo shape=cli}
```console
$ ocx run -- true
error: 'run' was removed in 0.7.0
help: use 'exec'
$ echo $?
64
```
:::
::::

:::evidence[A removed spelling is refused with its replacement]{#ev-tombstone level=black-box source=planned result=not-run covers=ic-tombstone step=EDGE.4}
Test: test_a_removed_spelling_is_refused_with_its_replacement
Step EDGE.4 renames and rewrites the old pin in `test/tests/test_exit_codes.py`.
:::

::::interface-change[login --no-verify becomes --no-probe]{#ic-probe-alias surface=cli-flags kind=deprecated compat=compatible}
| Spelling | Status |
|---|---|
| `--probe`, `--no-probe` | live |
| `--verify`, `--no-verify` | hidden alias, warns once, removed in 1.0.0 |

:::example[The deprecated spelling]{#ex-probe-alias mode=pseudo shape=cli}
```console
$ ocx login --no-verify ghcr.io
warning: --no-verify is deprecated and will be removed in 1.0.0; use --no-probe
```
:::
::::

:::evidence[Both spellings agree, only the old one warns]{#ev-probe-alias level=black-box source=planned result=not-run covers=ic-probe-alias step=EDGE.8}
Test: test_no_probe_and_no_verify_agree_and_only_the_old_one_warns
Step EDGE.8 writes it in `test/tests/test_login_deprecated_probe.py`.
:::

::::interface-change[Invalid OCX_* values exit 78]{#ic-exit-78 surface=env-vars kind=changed compat=breaking}
| Value | Before | After |
|---|---|---|
| `OCX_QUIET=banana` (any closed-grammar variable) | warn or ignore, exit 0 | exit 78, the variable named |
| `OCX_TELEMETRY=banana` | warn, telemetry off | exit 78, the variable named in the error |

:::example[A bad boolean]{#ex-exit-78 mode=pseudo shape=cli}
```console
$ OCX_QUIET=banana ocx version
error: invalid value for OCX_QUIET
$ echo $?
78
```
:::
::::

:::evidence[An invalid closed-grammar value exits 78]{#ev-exit-78 level=black-box source=planned result=not-run covers=ic-exit-78 step=ENV.3}
Test: test_an_invalid_closed_grammar_value_exits_78
Step ENV.3 writes it in `test/tests/test_env_strict.py`.
:::

::::interface-change[index list exits 79 for an unknown package]{#ic-exit-79 surface=exit-codes kind=changed compat=breaking}
| Input | Before | After |
|---|---|---|
| `ocx index list no-such/pkg` | exit 0, empty list, a warning | exit 79, error document `not_found` / `package_not_found` |

:::example[An unknown package]{#ex-exit-79 mode=pseudo shape=cli}
```console
$ ocx --offline index list no-such/pkg --format json
{"error": {"kind": "not_found", "detail": "package_not_found", "retryable": false, ...}}
$ echo $?
79
```
:::
::::

:::evidence[An unknown package exits 79 with a not_found document]{#ev-exit-79 level=black-box source=planned result=not-run covers=ic-exit-79 step=JC.9}
Test: test_unknown_package_exits_79_with_a_not_found_document
Step JC.9 writes it in `test/tests/test_index_list.py`.
:::

::::interface-change[error.retryable in the error document]{#ic-retryable surface=error-document kind=added compat=compatible}
| Key | Type | Value |
|---|---|---|
| `error.retryable` | boolean, required | `true` for exit 75, `false` for every other kind |

:::example[A transient failure]{#ex-retryable mode=pseudo shape=code}
```json
{"error": {"kind": "transient", "retryable": true, "message": "..."}}
```
:::
::::

:::evidence[The error document carries retryable]{#ev-retryable level=black-box source=planned result=not-run covers=ic-retryable step=EDGE.10}
Test: test_error_document_carries_retryable
Step EDGE.10 writes it in `test/tests/test_error_document.py`.
:::

::::interface-change[State-file keys]{#ic-state-keys surface=state-files kind=changed compat=breaking}
| File | Before | After |
|---|---|---|
| pause file | `paused_until` | `pause_ends_at` (whole seconds) |
| chain pointer | `format`, `verified_by` | `schema_version`, `signer_identities` |
| host capability record | `version` | `schema_version` |
| signed catalog, high-water record | `expires`, `expires_high_water` | `expires_at`, `highest_expires_at` |

:::example[An old pause file]{#ex-state-keys mode=pseudo shape=config}
```text
read_pause(<file holding {"paused_until": "2030-01-01T00:00:00Z"}>) -> None
the old file is discarded; no error is raised
```
:::
::::

:::evidence[An old-key pause file reads as absent]{#ev-state-keys level=contract source=planned result=not-run covers=ic-state-keys step=ENV.7}
Test: an_old_key_pause_file_reads_as_absent
Step ENV.7 writes it in `crates/ocx_config/tests/state_keys.rs`; step ENV.6 adds the chain-pointer case beside it.
:::

:::not-verified{#nv-1}
- No example above has run: every one is a sketch, and each named test is planned, not written. The steps write them.
- No explorer ran a build or a test; every "red today" reason and line anchor was read, not observed.
- Windows and macOS behaviour (the absolute-`PATH` filter, colour, state files) is proven by the pull request checks only.
- Whether each ledger row is `semantic` or `doc` is the gate's verdict; INT-1 reads it after regeneration.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| LINT | C-019 | `crates/ocx_sdkgen/src/lint.rs` | 1 | — | | merged |
| JA | C-001, C-002, C-003, C-004; S-001 | `crates/ocx_package/src/report.rs`, `crates/ocx_package_manager/src/report.rs`, `crates/ocx_package_manager/src/tasks/resolve.rs`, `crates/ocx_cli/src/api/data/package_inspect.rs`, `crates/ocx_cli/src/command/inspect.rs`, `crates/ocx_package/tests/dependency_row.rs`, `test/tests/test_package_inspect.py`, `test/tests/test_inspect.py`, `test/tests/test_package_inspect_closure.py`, `test/tests/test_vendor_parity.py`, `test/tests/test_package_vendor.py`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_cli/src/api/data/env.rs`, `test/tests/test_env.py`, `website/src/content/docs/reference/env-composition.md`, `crates/ocx_package/src/vendor.rs`, `crates/ocx_package/src/vendor/example.json`, `crates/ocx_package/tests/vendor_example.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_cli/src/api/data/vendor.rs`, `test/fixtures/vendor/windows_amd64.manifest.json`, `test/src/vendor_fixtures.py`, `test/tests/test_vendor.py`, `website/src/content/docs/reference/vendor-manifest.md`, `website/src/content/docs/guides/vendor.mdx`, `crates/ocx_cli/src/api/data/install.rs`, `crates/ocx_cli/src/command/install.rs`, `crates/ocx_cli/src/command/select.rs`, `test/tests/test_install.py`, `test/tests/test_select.py`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_cli/src/api/data/paths.rs`, `crates/ocx_cli/src/api/data/warmed_paths.rs`, `crates/ocx_cli/src/api/data/package_description.rs`, `crates/ocx_cli/src/command/package_pull.rs`, `crates/ocx_cli/src/command/which.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/package_description_pull.rs`, `test/tests/test_which.py`, `test/tests/test_package_pull.py`, `test/tests/test_project_pull.py`, `test/tests/test_package_info.py`, `crates/ocx_cli/src/api/data/pull_dry_run.rs`, `test/tests/test_cross_platform_materialize.py`, `crates/ocx_package/src/prune.rs`, `crates/ocx_package/src/prune/tests.rs`, `crates/ocx_cli/src/api/data/package_prune.rs`, `crates/ocx_cli/src/command/package_prune.rs`, `test/tests/test_package_prune.py`, `crates/ocx_schema/contract/waivers/F11.toml`, `.claude/artifacts/adr_snapshot_lifecycle.md`, `crates/ocx_cli/src/api/data/clean.rs`, `test/tests/test_clean.py`, `website/src/content/docs/guides/clean-up.mdx`, `.claude/artifacts/adr_unified_launcher.md`, `crates/ocx_schema/contract/conformance/captured_clean_empty/instance.json`, `crates/ocx_cli/src/api/data/removed.rs`, `crates/ocx_cli/src/command/uninstall.rs`, `crates/ocx_cli/src/command/deselect.rs` | 1 | — | | merged |
| JB | C-001, C-002, C-003, C-004, C-005, C-006; S-002 | `crates/ocx_package/src/cascade/graph.rs`, `crates/ocx_package/src/cascade/apply.rs`, `crates/ocx_cli/src/api/data/package_cascade_check.rs`, `crates/ocx_cli/src/api/data/package_cascade_repair.rs`, `crates/ocx_cli/src/command/package_cascade_repair.rs`, `test/tests/test_package_cascade.py`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_cli/src/conventions.rs`, `crates/ocx_cli/src/command/package_cascade_check.rs`, `crates/ocx_cli/src/api/data/deps.rs`, `crates/ocx_cli/src/command/deps.rs`, `test/tests/test_deps_identity.py`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_cli/src/api/data/lock.rs`, `crates/ocx_cli/src/api/data/update.rs`, `crates/ocx_cli/src/api/data/upgrade.rs`, `test/tests/test_update_report.py`, `test/tests/test_lock.py`, `test/tests/test_update.py`, `test/tests/test_upgrade.py`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_schema/contract/waivers/F10a.toml`, `test/tests/test_shell_state_report.py`, `test/tests/test_hardening_input.py`, `test/src/toolchain_fixtures.py`, `test/tests/test_env_contract.py`, `test/tests/test_project_config_home_walk.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_toolchain_cli.py`, `test/bench/shell_latency.py`, `test/doc_scripts/user-guide__toolchain-home-query.sh`, `test/tests/test_shell_reconcile.py`, `crates/ocx_cli/src/api/data/status.rs`, `test/tests/test_status.py` | 2 | LINT | | merged |
| JC | C-001, C-002, C-003, C-004, C-005, C-008; S-008 | `crates/ocx_oci/src/client.rs`, `crates/ocx_cli/src/api/data/push.rs`, `crates/ocx_cli/src/command/patch_push.rs`, `test/tests/test_package_push.py`, `test/tests/test_package_push_mount.py`, `test/tests/test_package_push_annotations.py`, `test/tests/test_config_push.py`, `crates/ocx_cli/src/api/data/package_copy.rs`, `crates/ocx_cli/src/command/package_copy.rs`, `crates/ocx_schema/contract/waivers/F5.toml`, `test/tests/test_package_copy.py`, `test/doc_scripts/promote__dev-to-staging-to-prod.sh`, `crates/ocx_cli/src/api/data/patch_publish.rs`, `crates/ocx_cli/src/api/data/tag.rs`, `crates/ocx_cli/src/command/index_list.rs`, `test/tests/test_multi_layer.py`, `crates/ocx_cli/src/api/data/sweep.rs`, `crates/ocx_cli/src/api/data/signature.rs`, `crates/ocx_cli/src/api/data/attestation.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_cli/src/command/package_sign.rs`, `crates/ocx_cli/src/command/package_attest.rs`, `crates/ocx_cli/src/api/data/sbom.rs`, `crates/ocx_cli/src/api/data/verification.rs`, `crates/ocx_cli/src/command/package_sbom.rs`, `crates/ocx_cli/src/command/package_verify.rs`, `test/tests/test_sbom.py`, `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_cli/src/api/data/announce.rs`, `crates/ocx_cli/src/api/data/claim.rs`, `crates/ocx_cli/src/api/data/forge_report.rs`, `crates/ocx_cli/src/command/package_announce.rs`, `crates/ocx_cli/src/command/package_claim.rs`, `crates/ocx_schema/contract/waivers/F9.toml`, `test/tests/test_package_claim.py`, `test/tests/test_announce.py`, `test/tests/test_announce_orphans.py`, `test/tests/test_announce_refresh_and_name.py`, `crates/ocx_cli/src/api/data/export.rs`, `crates/ocx_cli/src/api/data/import.rs`, `crates/ocx_cli/src/api/data/index.rs`, `crates/ocx_cli/src/api/data/index_sign.rs`, `test/tests/test_package_export.py`, `test/tests/test_package_import.py`, `test/tests/test_index_servable_snapshot.py`, `website/src/content/docs/guides/export-and-import.mdx`, `test/tests/test_index_list.py`, `crates/ocx_schema/contract/conformance/captured_index_list_unknown_package/instance.json`, `crates/ocx_schema/contract/conformance/captured_index_list_unknown_package/expect.json`, `test/tests/test_index_signature_posture.py`, `test/tests/test_index_selfcontained.py`, `test/tests/test_index.py` | 1 | — | | merged |
| JD | C-001, C-005, C-006, C-007; S-002 | `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/api/data/config_why.rs`, `crates/ocx_cli/src/api/data/config_test.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/command/config_why.rs`, `crates/ocx_cli/src/command/config_test.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `test/tests/test_config_v2.py`, `test/tests/test_config_v2_signing.py`, `test/tests/test_config_upgrade.py`, `test/tests/test_managed_config.py`, `test/tests/test_config_setup.py`, `crates/ocx_schema/contract/waivers/F7.toml`, `test/doc_scripts/user-guide__move-upgrade-check.sh`, `test/doc_scripts/fleet__ci-run.sh`, `test/doc_scripts/fleet__adopt.sh`, `test/doc_scripts/user-guide__managed-config-rollout.sh`, `crates/ocx_cli/src/api/data/config_setup.rs`, `crates/ocx_config/src/why.rs`, `crates/ocx_schema/contract/conformance/captured_config_update_not_configured/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_unknown_enum_value/instance.json`, `crates/ocx_cli/src/app/build_info.rs`, `crates/ocx_cli/src/api/data/about.rs`, `crates/ocx_cli/src/api/data/version.rs`, `scripts/release_provenance_check.py`, `scripts/tests/test_release_provenance_check.py`, `test/tests/test_self_update.py`, `test/tests/test_self_setup.py`, `test/tests/test_session_path.py`, `test/tests/test_user_file_publish.py`, `crates/ocx_schema/contract/waivers/F10b.toml`, `crates/ocx_cli/src/api/data/self_update.rs`, `crates/ocx_cli/src/command/self_group/update.rs`, `crates/ocx_cli/src/api/data/patch_freeze.rs`, `crates/ocx_cli/src/api/data/patch_sync.rs`, `crates/ocx_cli/src/api/data/patch_test.rs`, `crates/ocx_cli/src/api/data/patch_why.rs`, `crates/ocx_schema/contract/waivers/F8.toml`, `test/tests/test_patch_reports.py`, `test/tests/test_patch_rule_sets.py`, `test/tests/test_patch_matcher_script.py`, `test/tests/test_patch_rule_sets_signing.py`, `test/tests/test_patch_v2_gc_freeze.py`, `test/tests/test_patches.py`, `test/tests/test_compat_v06_patches.py`, `test/doc_scripts/patch-rules__maintain-basic.sh`, `test/doc_scripts/patch-rules__maintain-present.sh`, `test/doc_scripts/patch-rules__maintain-script.sh`, `test/doc_scripts/patch-rules__maintain-script-body.sh`, `test/doc_scripts/patch-rules__present-guard.sh`, `test/doc_scripts/patch-rules__temurin-cacerts.sh`, `test/doc_scripts/corp-env__rules.sh`, `test/doc_scripts/corp-env__rules-test.sh`, `website/src/content/docs/guides/patch-packages.mdx`, `website/src/content/docs/publishing/maintain-patches.mdx` | 1 | — | | merged |
| EDGE | C-011, C-012, C-013, C-014, C-015, C-017; S-004, S-005, S-006, S-009, S-010 | `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/seam.rs`, `test/tests/test_cli_parse_edges.py`, `test/tests/test_telemetry_commands.py`, `crates/ocx_cli/src/clap_parse.rs`, `crates/ocx_cli/src/command/launcher/shim.rs`, `crates/ocx_cli/src/command/removed.rs`, `test/tests/test_exit_codes.py`, `crates/ocx_cli/src/app/plugin_dispatch.rs`, `test/tests/test_plugin_dispatch.py`, `.claude/artifacts/adr_cli_plugin_pattern.md`, `crates/ocx_cli/Cargo.toml`, `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_cli/src/options/verify.rs`, `crates/ocx_cli/src/options.rs`, `crates/ocx_cli/src/command/login.rs`, `test/tests/test_login_deprecated_probe.py`, `test/tests/test_login.py`, `test/lint/test_deprecated_spellings.py`, `crates/ocx_cli/src/command/launcher/exec.rs`, `crates/ocx_cli/src/error_document.rs`, `test/tests/test_error_document.py`, `crates/ocx_schema/contract/conformance/captured_error_context_identifier/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_invalid_command_line/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_lock_stale/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_no_project/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_not_found/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_offline_index_blocked/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_unknown_subcommand/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_error_without_detail/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_unknown_error_detail/instance.json`, `website/src/content/docs/reference/machine-interface.md`, `website/src/content/docs/integration/scripts-and-json.mdx` | 1 | — | | merged |
| ENV | C-009, C-010, C-016, C-018; S-003, S-007, S-011 | `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/tests.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_config/src/update.rs`, `test/tests/test_env_strict.py`, `test/tests/test_update_config.py`, `crates/ocx_console/src/options/format.rs`, `crates/ocx_cli/src/command/exec.rs`, `test/tests/test_root_flag_position.py`, `test/tests/test_toolchain_env.py`, `test/lint/test_root_option_position.py`, `crates/ocx_console/src/options/color_mode.rs`, `test/tests/test_color.py`, `crates/ocx_config/src/chain_state.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/tests/state_keys.rs`, `.claude/artifacts/adr_patch_config_v2.md`, `crates/ocx_config/src/managed_config/pause.rs`, `.claude/artifacts/plan_ocx_interface_contract.md`, `crates/ocx_index/src/wire.rs`, `crates/ocx_index/src/wire_writer.rs`, `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_sign/src/detached.rs`, `crates/ocx_package_manager/src/index_trust.rs`, `crates/ocx_cli/src/command/index_sign.rs`, `test/src/index_signing.py`, `test/src/static_index.py`, `test/tests/test_index_sign.py`, `test/tests/test_index_signature.py`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/storage.mdx`, `test/e2e/test_index_signature_public.py`, `crates/ocx_oci/src/host_capabilities.rs`, `crates/ocx_telemetry/src/gate.rs`, `.claude/artifacts/adr_otel_telemetry.md`, `test/tests/test_telemetry_precedence.py`, `website/src/content/docs/reference/telemetry-settings.md`, `website/src/content/docs/guides/telemetry.mdx`, `website/src/content/docs/troubleshooting/telemetry.mdx` | 1 | — | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves of phase 1
    accDescr: LINT, JA, JC, JD, EDGE and ENV run in wave 1, at most three at a time. JB runs in wave 2 after LINT. All meet at the integration step.
    subgraph W1["Wave 1, at most three chains at once"]
        LINT[LINT identity lint plural]
        JA[JA inspect, install, store]
        JC[JC publish, signing, announce]
        JD[JD config, self, patch]
        EDGE[CLI parse, tombstone, plugin, probe]
        ENV[ENV strict env, flags, state]
    end
    subgraph W2["Wave 2"]
        JB[JB cascade, deps, lock, status]
    end
    INT[INT-1 regenerate, ledger, gate, review]
    LINT --> JB
    JA --> INT
    JB --> INT
    JC --> INT
    JD --> INT
    EDGE --> INT
    ENV --> INT
```

**Critical path:** LINT (1 step) then JB (8 steps) is the longest dependent chain; EDGE has 11 steps, but each is small. The heaviest build chains are JA, JC and JD
with 9 steps each. Disk space, not file overlap, limits the width to three chains.

**Shippable after wave:** 2. Each pipeline lands as one merge; the branch compiles after each
merge, and `contract_lint` and the compat gate stay red until INT-1 regenerates the goldens.
LINT lands first and leaves every gate as it was; JB waits for it.

**Parallelization justification:** LINT owns `lint.rs`, which no other pipeline edits, so it runs alone and first. Six chains are file-disjoint, but the plan runs at most three
at once. Packages that share a file sit in one chain (see Key Decisions), so a chain is long
rather than the plan being narrower.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p1_steps.md`](./research_interface_freeze_p1_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change. Then
  write the change and see it pass.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off. The first cargo step of a worktree
  runs `task git:submodules` before it. Use the worktree's own target directory.
- A step whose test reads a generated file (`contract_lint`, `compat_gate`, a golden test)
  regenerates that file in its worktree, runs the test, and restores it with
  `git checkout -- <path>` before it commits. No step commits a hub or generated file.
- An acceptance command needs a binary built from the worktree (`cargo build -p ocx`); follow
  `.claude/rules/subsystem-tests.md` for how the suite finds it. Run a module with `-n 0`.
- A line number in a section is an anchor at `38b3bc04d`. Search for the named symbol when it
  moved.
- The generated step brief derives its `Test:` line from the first crate path. The test
  command in the step's Details replaces it.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

Phase 0 was the contract wave: it landed `PackageIdentity`, the lints, the waiver areas, the
CLI stubs, exit code 88 and the compat gate. This plan adds no stub. It adds one lint change,
ruled after phase 0 (R6), as step LINT.1 of pipeline LINT. LINT is an ordinary wave 1
pipeline, and JB waits for it.

Phase 1 execution starts only after the phase 0 pull request checks are green. Before any
worktree is cut, one `chore(plan):` commit on `hex/interface-freeze-0.7` holds this plan and
the step-brief file. A worktree cut from an earlier commit lacks every file a step reads
first.

### Pipeline steps

#### LINT: identity lint accepts a plural on an array

- [ ] **Step LINT.1:** Accept `identifiers` and `<role>_identifiers` on an array of identities
  - Files: `crates/ocx_sdkgen/src/lint.rs`
  - Covers: C-019
  - Details: Red first: add a unit test beside `an_identity_nested_in_arrays_is_named_for_its_type`
    in `lint.rs` that asserts `rules_for_schema("identifiers", nested(1))`,
    `rules_for_schema("from_identifiers", nested(2))` and the same name at three levels are
    empty, and that `rules_for_schema("identifiers", nested(0))` (a scalar) still gives
    `[Rule::L19]`. It is red today because only `identifier` and `*_identifier` pass. Then
    change `identity_naming`: the plural names pass when the property is an array of
    identities. `vocabulary_for` constrains only names ending `identifier`, so `identifiers`
    stays free of L11. The singular names on a scalar are unchanged. Test command (it replaces
    the generated Test line): `cargo test -p ocx_sdkgen --lib lint::tests`.

#### JA: identity, inspect, install and store reports

- [ ] **Step JA.1:** Put the identity triple, pinned_identifier and image_index on the inspect report
  - Files: `crates/ocx_package/src/report.rs`, `crates/ocx_package_manager/src/report.rs`, `crates/ocx_package_manager/src/tasks/resolve.rs`, `crates/ocx_cli/src/api/data/package_inspect.rs`, `crates/ocx_cli/src/command/inspect.rs`, `crates/ocx_package/tests/dependency_row.rs`, `test/tests/test_package_inspect.py`, `test/tests/test_inspect.py`, `test/tests/test_package_inspect_closure.py`, `test/tests/test_vendor_parity.py`, `test/tests/test_package_vendor.py`, `crates/ocx_schema/contract/waivers/F1.toml`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F1" step 1. Also write the acceptance function
    `test_inspect_report_uses_the_frozen_identity_keys` in `test/tests/test_package_inspect.py`
    (evidence `ev-rename-keys`). Empty `F1.toml` of its L19 rows on `CandidateOut.pinned` and
    `Resolution.pinned` and its L11 rows on `ClosureDepOut.identifier` and
    `ClosureEdgeOut.identifier` first, regenerate the reports and vendor-manifest goldens
    locally, and see `contract_lint` red for those findings; then rename. The L11 row on
    `Dependency.identifier` stays. `dependency_row.rs` already compares values across the launch
    row and the closure row, so this step changes only the closure side (R14). Test command (it replaces the generated Test line): `cargo test
    -p ocx api::data::package_inspect && cargo test -p ocx_package --test dependency_row &&
    cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step JA.2:** Rename the integration namespace key to integration_key
  - Files: `crates/ocx_package/src/report.rs`, `crates/ocx_cli/src/api/data/package_inspect.rs`, `crates/ocx_cli/src/api/data/env.rs`, `test/tests/test_package_inspect_closure.py`, `test/tests/test_env.py`, `website/src/content/docs/reference/env-composition.md`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F1" step 2. This step sets `EnvVars` to version 2 once (correction 7). The
    reads of `namespace` in `test_toolchain_env.py` and `test_patches.py` belong to INT-1. Test
    command (it replaces the generated Test line): `cargo test -p ocx
    api::data::package_inspect::tests::json_closure_surface_integrations && cargo test -p ocx
    api::data::env`.
- [ ] **Step JA.3:** Rename the vendor manifest and vendor report keys and type its paths
  - Files: `crates/ocx_package/src/vendor.rs`, `crates/ocx_package/src/vendor/example.json`, `crates/ocx_package/tests/vendor_example.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_cli/src/api/data/vendor.rs`, `test/fixtures/vendor/windows_amd64.manifest.json`, `test/src/vendor_fixtures.py`, `test/tests/test_vendor.py`, `test/tests/test_vendor_parity.py`, `test/tests/test_package_vendor.py`, `website/src/content/docs/reference/vendor-manifest.md`, `website/src/content/docs/guides/vendor.mdx`, `crates/ocx_schema/contract/waivers/F1.toml`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F1" step 3. F1.toml ends holding only the L11 row on `Dependency.identifier`
    (correction 4); INT-1 moves that row to `exemptions.toml`. Test command (it replaces the generated Test line): `cargo test -p
    ocx_package --test vendor_example && cargo test -p ocx_package_manager tasks::vendor &&
    cargo test -p ocx api::data::vendor`.
- [ ] **Step JA.4:** Installs and select become items rows
  - Files: `crates/ocx_cli/src/api/data/install.rs`, `crates/ocx_cli/src/command/install.rs`, `crates/ocx_cli/src/command/select.rs`, `test/tests/test_install.py`, `test/tests/test_select.py`, `crates/ocx_schema/contract/waivers/F3.toml`
  - Covers: C-001, C-002, C-003, S-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F3" step 1. Also write `test_install_report_is_an_items_array` in
    `test/tests/test_install.py` (evidence `ev-items-rows`). The JSON identifier is the
    registry-qualified package reference; plain output keeps the caller's spelling (R11). Test command (it replaces the
    generated Test line): `cargo test -p ocx --lib api::data::install && cd test && uv run
    pytest tests/test_install.py tests/test_select.py -q`.
- [ ] **Step JA.5:** Paths, LocatedPaths, WarmedPaths and PackageDescriptions become items rows
  - Files: `crates/ocx_cli/src/api/data/paths.rs`, `crates/ocx_cli/src/api/data/warmed_paths.rs`, `crates/ocx_cli/src/api/data/package_description.rs`, `crates/ocx_cli/src/command/package_pull.rs`, `crates/ocx_cli/src/command/which.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/package_description_pull.rs`, `test/tests/test_which.py`, `test/tests/test_package_pull.py`, `test/tests/test_project_pull.py`, `test/tests/test_package_info.py`
  - Covers: C-001, C-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F3" step 2. `locate_all` is not widened: a `which` row carries
    `pinned_identifier` and `digest` only where the pin is known (R11). Test command (it
    replaces the generated Test line): `cargo test -p
    ocx --lib -- api::data::paths api::data::warmed_paths api::data::package_description && cd
    test && uv run pytest tests/test_which.py tests/test_package_pull.py
    tests/test_project_pull.py tests/test_package_info.py -q`.
- [ ] **Step JA.6:** Pull dry-run identity triple and status words
  - Files: `crates/ocx_cli/src/api/data/pull_dry_run.rs`, `crates/ocx_cli/src/command/pull.rs`, `test/tests/test_project_pull.py`, `test/tests/test_cross_platform_materialize.py`, `crates/ocx_schema/contract/waivers/F3.toml`
  - Covers: C-001, C-002, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F3" step 3. Empty the F3.toml rows on `DryRunEntry.package` (L19) and the
    `PullStatus` value (L24) first, regenerate the reports golden locally and see `contract_lint`
    red for those two findings; then rename. F3.toml ends as `waiver = []`. Test command (it replaces the
    generated Test line): `cargo test -p ocx --lib api::data::pull_dry_run && cargo test -p
    ocx_sdkgen --test contract_lint && cd test && uv run pytest tests/test_project_pull.py
    tests/test_cross_platform_materialize.py -q`.
- [ ] **Step JA.7:** Rename the prune report keys and drop its dry_run boolean
  - Files: `crates/ocx_package/src/prune.rs`, `crates/ocx_package/src/prune/tests.rs`, `crates/ocx_cli/src/api/data/package_prune.rs`, `crates/ocx_cli/src/command/package_prune.rs`, `test/tests/test_package_prune.py`, `crates/ocx_schema/contract/waivers/F11.toml`, `.claude/artifacts/adr_snapshot_lifecycle.md`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F11" step 1. Test command (it replaces the generated Test line): `cargo test
    -p ocx_package --lib prune:: && cd test && uv run pytest tests/test_package_prune.py`.
- [ ] **Step JA.8:** Replace the clean dry_run boolean with a status and rename the launcher kind
  - Files: `crates/ocx_cli/src/api/data/clean.rs`, `test/tests/test_clean.py`, `website/src/content/docs/guides/clean-up.mdx`, `.claude/artifacts/adr_unified_launcher.md`, `crates/ocx_schema/contract/waivers/F11.toml`, `crates/ocx_schema/contract/conformance/captured_clean_empty/instance.json`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F11" step 2. A held entry on a clean dry run carries status `skipped_held`,
    never `would_delete`, and `held_by` stays; the status set is `deleted`, `would_delete`,
    `skipped_held` (R9). The sentence in `.claude/rules/subsystem-file-structure.md` that
    names the old kind belongs to INT-1. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib api::data::clean && cd test && uv run pytest tests/test_clean.py`.
- [ ] **Step JA.9:** Retype the removed report identity and rename its absent status
  - Files: `crates/ocx_cli/src/api/data/removed.rs`, `crates/ocx_cli/src/command/uninstall.rs`, `crates/ocx_cli/src/command/deselect.rs`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F11" step 3. F11.toml ends as `waiver = []` after this step. Test command (it
    replaces the generated Test line): `cargo test -p ocx --lib api::data::removed`.

#### JB: cascade, dependency, lock and status reports

- [ ] **Step JB.1:** Rename the cascade report keys and replace dry_run with a repair status
  - Files: `crates/ocx_package/src/cascade/graph.rs`, `crates/ocx_package/src/cascade/apply.rs`, `crates/ocx_cli/src/api/data/package_cascade_check.rs`, `crates/ocx_cli/src/api/data/package_cascade_repair.rs`, `crates/ocx_cli/src/command/package_cascade_repair.rs`, `test/tests/test_package_cascade.py`, `crates/ocx_schema/contract/waivers/F2.toml`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F2" step 1. The final names are ruled in correction 5 and R7:
    `logical_identifier`, `committed_digest`, `live_digest`, `observed_digest` for `expected`,
    `SlotStatus` value `unchanged`, `RepairOutcome.result`; `RepairEntry.status` is `repaired`,
    `would_repair` or `unchanged`. An entry whose writes were all refused, raced or failed stays
    `unchanged`, with the detail in its outcomes, and the exit is 65. Empty `F2.toml` first,
    regenerate the reports golden locally and see `contract_lint` red for the L19 row on
    `CascadeReport.logical`, the L22 digest rows, the L24 row on `SlotStatus` and the L18 rows
    on `dry_run` and `RepairOutcome.outcome`; then rename. Test command (it
    replaces the generated Test line): `cargo test -p ocx package_cascade && cargo test -p
    ocx_package cascade && cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step JB.2:** Exit 88 for pending cascade work
  - Files: `crates/ocx_cli/src/conventions.rs`, `crates/ocx_cli/src/command/package_cascade_check.rs`, `crates/ocx_cli/src/command/package_cascade_repair.rs`, `test/tests/test_package_cascade.py`
  - Covers: C-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F2" step 2. The help sentences that name exit 65 sit in the two command files;
    rewrite them here. `conventions.rs` has no other owner. Test command (it replaces the
    generated Test line): `cargo test -p ocx cascade && cd test && uv run pytest
    tests/test_package_cascade.py -v`.
- [ ] **Step JB.3:** Put the identity triple on the deps tree and flat view, and make the trace a list root
  - Files: `crates/ocx_cli/src/api/data/deps.rs`, `crates/ocx_cli/src/command/deps.rs`, `test/tests/test_deps_identity.py`, `crates/ocx_schema/contract/waivers/F4.toml`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F4" step 1. The `deps --why` report becomes a list root: `items`, each item
    `{identifiers: [...]}` with the root first; `message` stays and plain output is unchanged
    (R6). `DependenciesTraceRoot` ends at version 2; its ledger row is INT-1's. Empty the two L19
    rows on the trace `paths` keys in `F4.toml` first, regenerate the reports golden locally and
    see `contract_lint` red for them; then reshape. It is green only with LINT.1 merged. The
    readers of `result["paths"]` in `test_dependencies.py` belong to INT-1. Test command (it
    replaces the generated Test line): `cargo test -p ocx api::data::deps && cargo test -p
    ocx_sdkgen --test contract_lint && cd test && uv run pytest tests/test_deps_identity.py -v`.
- [ ] **Step JB.4:** Reshape the lock, update and upgrade reports
  - Files: `crates/ocx_cli/src/api/data/lock.rs`, `crates/ocx_cli/src/api/data/update.rs`, `crates/ocx_cli/src/api/data/upgrade.rs`, `test/tests/test_update_report.py`, `test/tests/test_lock.py`, `test/tests/test_update.py`, `test/tests/test_upgrade.py`, `crates/ocx_schema/contract/waivers/F4.toml`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F4" step 2. A binding change carries the flat keys `from_pinned_identifier` and `to_pinned_identifier`; `tag` stays and `LockEntry` gains no identity keys (R5). The two L19 rows on `BindingChange.from` and `.to` end in `F4.toml` here. Test command (it
    replaces the generated Test line): `cargo test -p ocx --lib -- api::data::lock
    api::data::update api::data::upgrade && cd test && uv run pytest tests/test_update_report.py
    tests/test_lock.py -v`.
- [ ] **Step JB.5:** Make every --check of lock, update and upgrade exit 88
  - Files: `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/lock.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `test/tests/test_lock.py`, `test/tests/test_update_report.py`, `test/tests/test_upgrade.py`, `test/tests/test_update.py`
  - Covers: C-006, S-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F4" step 3. Rename `test_lock_check_exits_65_on_drift` to
    `test_lock_check_exits_88_on_drift` and flip it (evidence `ev-exit-88`). In JSON mode stdout
    holds the report and no error document is printed; `lock --check` prints no report, so its
    stdout is empty in both modes. Test command (it replaces the generated
    Test line): `cd test && uv run pytest tests/test_lock.py tests/test_update_report.py
    tests/test_upgrade.py tests/test_update.py -k check -v`.
- [ ] **Step JB.6:** Rename the shell state keys
  - Files: `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_schema/contract/waivers/F10a.toml`, `test/tests/test_shell_state_report.py`, `test/tests/test_hardening_input.py`, `test/src/toolchain_fixtures.py`, `test/tests/test_env_contract.py`, `test/tests/test_project_config_home_walk.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_toolchain_cli.py`, `test/bench/shell_latency.py`, `test/doc_scripts/user-guide__toolchain-home-query.sh`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10a" step 1. The launch record commit already changed `test_toolchain_cli.py` and
    `shell_latency.py`; line anchors in them have moved (R14). Test
    command (it replaces the generated Test line): `cargo test -p ocx --lib
    api::data::shell_state && cargo test -p ocx --lib command::shell_state && cd test && uv run
    pytest tests/test_shell_state_report.py tests/test_env_contract.py
    tests/test_project_config_home_walk.py -q`.
- [ ] **Step JB.7:** Emit booleans and counts always, give the third states their enums
  - Files: `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/command/shell_state.rs`, `crates/ocx_schema/contract/waivers/F10a.toml`, `test/tests/test_shell_state_report.py`, `test/tests/test_shell_reconcile.py`
  - Covers: C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10a" step 2. The enum names are ruled in correction 5 and R8. Empty the L23
    rows of `F10a.toml` first, regenerate the reports golden locally and see `contract_lint` red
    for the always-emitted booleans (`HookStatus.enabled`, `fingerprint_current`,
    `LockStatus.current`, the policy flags); then change them. F10a.toml ends as `waiver = []`. Test command (it replaces the generated Test line): `cargo test -p ocx --lib
    api::data::shell_state && cargo test -p ocx --lib command::shell_state && cargo test -p
    ocx_sdkgen --test contract_lint && cd test && uv run pytest tests/test_shell_state_report.py
    -q`.
- [ ] **Step JB.8:** Status report lock verdict enum and message key
  - Files: `crates/ocx_cli/src/api/data/status.rs`, `test/tests/test_status.py`
  - Covers: C-001, C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10a" step 3. This step also applies row a123.f4 (`LockStatus.error` to
    `message`) and sets `StatusReport` to version 2. Test command (it replaces the generated
    Test line): `cargo test -p ocx --lib api::data::status && cd test && uv run pytest
    tests/test_status.py -q`.

#### JC: publish, signing, announce and index list reports

- [ ] **Step JC.1:** Rename the push report keys and the layer counts
  - Files: `crates/ocx_oci/src/client.rs`, `crates/ocx_cli/src/api/data/push.rs`, `crates/ocx_cli/src/command/patch_push.rs`, `test/tests/test_package_push.py`, `test/tests/test_package_push_mount.py`, `test/tests/test_package_push_annotations.py`, `test/tests/test_config_push.py`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F5" step 1. This step sets `PushReport` to version 3 once (correction 7).
    `annotations_written` becomes `annotations`, a list of `{key, value}` rows (R4). Test command (it replaces the
    generated Test line): `cargo test -p ocx_oci --lib layer_counts && cargo test -p ocx
    api::data::push && cargo test -p ocx command::patch_push`.
- [ ] **Step JC.2:** Rename the copy report keys, status words and the a121 pair
  - Files: `crates/ocx_cli/src/api/data/package_copy.rs`, `crates/ocx_cli/src/command/package_copy.rs`, `crates/ocx_schema/contract/waivers/F5.toml`, `test/tests/test_package_copy.py`, `test/doc_scripts/promote__dev-to-staging-to-prod.sh`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F5" step 2. Test command (it replaces the generated Test line): `cargo test -p
    ocx api::data::package_copy && cd test && uv run pytest tests/test_package_copy.py -x`.
- [ ] **Step JC.3:** Rename the patch publish count and the tags identifier
  - Files: `crates/ocx_cli/src/api/data/patch_publish.rs`, `crates/ocx_cli/src/api/data/tag.rs`, `crates/ocx_cli/src/command/index_list.rs`, `crates/ocx_cli/src/command/patch_push.rs`, `test/tests/test_multi_layer.py`
  - Covers: C-001, C-002, C-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F5" step 3. The `rules` read at `test_patches.py:2579` belongs to INT-1. Test
    command (it replaces the generated Test line): `cargo test -p ocx --lib --
    api::data::patch_publish api::data::tag command::patch_push command::index_list && cd test
    && uv run pytest tests/test_multi_layer.py -k cascade -x`.
- [ ] **Step JC.4:** Sweeps, signing legs and attestation keys
  - Files: `crates/ocx_cli/src/api/data/sweep.rs`, `crates/ocx_cli/src/api/data/signature.rs`, `crates/ocx_cli/src/api/data/attestation.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_cli/src/command/package_sign.rs`, `crates/ocx_cli/src/command/package_attest.rs`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F6" step 1. Test command (it replaces the generated Test line): `cargo test -p
    ocx --lib -- api::data::sweep api::data::signature api::data::attestation`.
- [ ] **Step JC.5:** SBOM listing and verification keys
  - Files: `crates/ocx_cli/src/api/data/sbom.rs`, `crates/ocx_cli/src/api/data/verification.rs`, `crates/ocx_cli/src/command/package_sbom.rs`, `crates/ocx_cli/src/command/package_verify.rs`, `test/tests/test_sbom.py`
  - Covers: C-001, C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F6" step 2. Test command (it replaces the generated Test line): `cargo test -p
    ocx --lib -- api::data::sbom api::data::verification command::package_sbom
    command::package_verify && cd test && uv run pytest tests/test_sbom.py -k candidate_counts`.
- [ ] **Step JC.6:** SDK success words and the F6 waiver
  - Files: `crates/ocx_sdkgen/src/rust.rs`, `crates/ocx_sdkgen/tests/sdk_rust.rs`, `crates/ocx_cli/src/api/data/push.rs`, `crates/ocx_schema/contract/waivers/F6.toml`
  - Covers: C-001, C-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F6" step 3. Update `SUCCESS_STATUSES` with the new word, or the generated
    `is_success` is silently false. Empty `F6.toml` first and regenerate the reports golden locally: `contract_lint` then reds only
    for a finding the earlier JC steps left live (the L19 `package` rows, the L23 row on
    `AttestationOutcome.signed`, the L24 rows on `SweptStatus` and `ListingStatus`). Fix that
    finding and see it green. F6.toml ends as `waiver = []`. Test command (it replaces the
    generated Test line): `cargo test -p ocx_sdkgen --lib rust::tests::every_success_status &&
    cargo test -p ocx_sdkgen --test contract_lint`.
- [ ] **Step JC.7:** Announce and claim reports carry identifier, lose name and rename desc_status to description_status
  - Files: `crates/ocx_cli/src/api/data/announce.rs`, `crates/ocx_cli/src/api/data/claim.rs`, `crates/ocx_cli/src/api/data/forge_report.rs`, `crates/ocx_cli/src/command/package_announce.rs`, `crates/ocx_cli/src/command/package_claim.rs`, `crates/ocx_schema/contract/waivers/F9.toml`, `test/tests/test_package_claim.py`, `test/tests/test_announce.py`, `test/tests/test_announce_orphans.py`, `test/tests/test_announce_refresh_and_name.py`
  - Covers: C-001, C-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F9" step 1. `AnnounceReport.desc_status` becomes `description_status`, with the
    same `WriteStatus` type and values; the three announce acceptance modules assert it under the
    new key, and the help sentence in `command/package_announce.rs` names the new key (R3). The
    lint ban list matches exact names, so the new name passes L18. The two L18 rows on
    `desc_status` end in `F9.toml` here. Test command (it replaces the generated Test line):
    `cargo test -p
    ocx --lib -- api::data::announce api::data::claim api::data::forge_report && cd test && uv
    run pytest tests/test_package_claim.py tests/test_announce.py tests/test_announce_orphans.py
    tests/test_announce_refresh_and_name.py -v`.
- [ ] **Step JC.8:** Export, import, regenerate and index-sign reports use the final names
  - Files: `crates/ocx_cli/src/api/data/export.rs`, `crates/ocx_cli/src/api/data/import.rs`, `crates/ocx_cli/src/api/data/index.rs`, `crates/ocx_cli/src/api/data/index_sign.rs`, `crates/ocx_schema/contract/waivers/F9.toml`, `test/tests/test_package_export.py`, `test/tests/test_package_import.py`, `test/tests/test_index_servable_snapshot.py`, `website/src/content/docs/guides/export-and-import.mdx`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F9" step 2. This step also rewrites the doc comment of `index_sign.rs` that
    names `expires` and `tlog_index` (correction 2). F9.toml ends as `waiver = []`. Test command
    (it replaces the generated Test line): `cargo test -p ocx --lib -- api::data::export
    api::data::import api::data::index && cd test && uv run pytest tests/test_package_export.py
    tests/test_package_import.py tests/test_index_servable_snapshot.py -v`.
- [ ] **Step JC.9:** A package the index does not know exits 79
  - Files: `crates/ocx_cli/src/command/index_list.rs`, `test/tests/test_index_list.py`, `crates/ocx_schema/contract/conformance/captured_index_list_unknown_package/instance.json`, `crates/ocx_schema/contract/conformance/captured_index_list_unknown_package/expect.json`, `test/tests/test_index_signature_posture.py`, `test/tests/test_index_servable_snapshot.py`, `test/tests/test_index_selfcontained.py`, `test/tests/test_index.py`
  - Covers: C-008, S-008
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "N1" step 1. The command version of `index list` (1 to 2) and its ledger row
    belong to INT-1. Test command (it replaces the generated Test line): `cd test && uv run
    pytest tests/test_index_list.py
    tests/test_index.py::test_index_list_rejects_digest_bearing_identifier
    tests/test_index_signature_posture.py tests/test_index_servable_snapshot.py
    tests/test_index_selfcontained.py -k 'index_list or rejects_digest or offline or broken or
    scheme or unknown' -v`.

#### JD: config, self and patch reports

- [ ] **Step JD.1:** Config reports: rename keys and emit plain booleans
  - Files: `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/api/data/config_why.rs`, `crates/ocx_cli/src/api/data/config_test.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/command/config_why.rs`, `crates/ocx_cli/src/command/config_test.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `test/tests/test_config_v2.py`, `test/tests/test_config_v2_signing.py`, `test/tests/test_config_upgrade.py`, `test/tests/test_managed_config.py`, `test/tests/test_config_setup.py`, `crates/ocx_schema/contract/waivers/F7.toml`
  - Covers: C-001, C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F7" step 1. This step also applies the `PatchSourceOut` renames of F8 in
    `config_why.rs` (correction 5). Test command (it replaces the generated Test line): `cargo
    test -p ocx --lib api::data::config_ && cargo test -p ocx --lib command::config_ &&
    cd test && uv run pytest tests/test_config_v2.py tests/test_config_v2_signing.py -n 0`.
- [ ] **Step JD.2:** Config status words, and exit 88 for a --check that finds work
  - Files: `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `test/tests/test_managed_config.py`, `test/tests/test_config_upgrade.py`, `test/tests/test_config_setup.py`, `test/tests/test_config_v2.py`, `test/tests/test_config_v2_signing.py`, `test/doc_scripts/user-guide__move-upgrade-check.sh`, `test/doc_scripts/fleet__ci-run.sh`, `test/doc_scripts/fleet__adopt.sh`, `test/doc_scripts/user-guide__managed-config-rollout.sh`, `crates/ocx_schema/contract/waivers/F7.toml`
  - Covers: C-001, C-006, S-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F7" step 2. The help sentences in `command/config.rs` belong to STAB-HELP. The
    `already_current` assertion at `test_config_push.py:395` belongs to INT-1. Test command (it
    replaces the generated Test line): `cargo test -p ocx --lib command::config_update &&
    cargo test -p ocx --lib command::config_upgrade && cd test && uv run pytest
    tests/test_config_upgrade.py tests/test_managed_config.py tests/test_config_setup.py -n 0 &&
    uv run pytest lint/test_doc_binding.py`.
- [ ] **Step JD.3:** Bump the three config roots, empty the waiver file, redact config dumps
  - Files: `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/api/data/config_setup.rs`, `crates/ocx_cli/src/api/data/config_test.rs`, `crates/ocx_config/src/why.rs`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/conformance/captured_config_update_not_configured/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_unknown_enum_value/instance.json`
  - Covers: C-001, C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F7" step 3. Empty `F7.toml` first and regenerate the reports golden locally: `contract_lint` then reds only
    for a finding the earlier JD steps left live (the L23 rows on `drift`, `blocked` and `moved`,
    the five L24 status-value rows). Fix that finding and see it green. F7.toml ends as
    `waiver = []`; the ceiling row is INT-1's. Test
    command (it replaces the generated Test line): `cargo test -p ocx_config why && cargo test
    -p ocx_sdkgen --test contract_lint`.
- [ ] **Step JD.4:** Rename build provenance and about keys as whole-second timestamps
  - Files: `crates/ocx_cli/src/app/build_info.rs`, `crates/ocx_cli/src/api/data/about.rs`, `crates/ocx_cli/src/api/data/version.rs`, `scripts/release_provenance_check.py`, `scripts/tests/test_release_provenance_check.py`, `test/tests/test_self_update.py`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10b" step 1. The `home` read of `about` in `test_env_contract.py` belongs to
    INT-1. Test command (it replaces the generated Test line): `cargo test -p ocx --lib
    build_info && cargo test -p ocx --lib data::about && cargo test -p ocx --lib data::version
    && python3 -m pytest scripts/tests/test_release_provenance_check.py`.
- [ ] **Step JD.5:** Rename self setup keys and values, always emit reload_hint
  - Files: `crates/ocx_cli/src/api/data/self_setup.rs`, `test/tests/test_self_setup.py`, `test/tests/test_session_path.py`, `test/tests/test_user_file_publish.py`, `crates/ocx_schema/contract/waivers/F10b.toml`
  - Covers: C-001, C-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10b" step 2. This step is the single editor of `self_setup.rs` after JD.1 and
    JD.2, and applies rows a170, a185 and a129.f7 (correction 2). F10b.toml ends as `waiver =
    []`. Test command (it replaces the generated Test line): `cargo test -p ocx --lib
    data::self_setup && cd test && uv run pytest tests/test_self_setup.py
    tests/test_session_path.py tests/test_user_file_publish.py -x`.
- [ ] **Step JD.6:** Self update: exit 88 when an update is available, exit 81 offline
  - Files: `crates/ocx_cli/src/api/data/self_update.rs`, `crates/ocx_cli/src/command/self_group/update.rs`, `test/tests/test_self_update.py`
  - Covers: C-006, C-007
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F10b" step 3. The help text of `self_group.rs` belongs to STAB-HELP; the
    command version belongs to INT-1. Test command (it replaces the generated Test line): `cargo
    test -p ocx --lib self_group::update && cargo test -p ocx --lib data::self_update && cd test
    && uv run pytest tests/test_self_update.py -k 'offline or provenance' -x`.
- [ ] **Step JD.7:** Rename the wire keys of the four patch reports
  - Files: `crates/ocx_cli/src/api/data/patch_freeze.rs`, `crates/ocx_cli/src/api/data/patch_sync.rs`, `crates/ocx_cli/src/api/data/patch_test.rs`, `crates/ocx_cli/src/api/data/patch_why.rs`, `crates/ocx_schema/contract/waivers/F8.toml`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F8" step 1. Use `serde(rename)` and keep the Rust field names where the brief
    says so. F8.toml ends as `waiver = []`. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib patch_`.
- [ ] **Step JD.8:** Flip the acceptance readers and doc scripts, add one new module
  - Files: `test/tests/test_patch_reports.py`, `test/tests/test_patch_rule_sets.py`, `test/tests/test_patch_matcher_script.py`, `test/tests/test_patch_rule_sets_signing.py`, `test/tests/test_patch_v2_gc_freeze.py`, `test/tests/test_patches.py`, `test/tests/test_compat_v06_patches.py`, `test/doc_scripts/patch-rules__maintain-basic.sh`, `test/doc_scripts/patch-rules__maintain-present.sh`, `test/doc_scripts/patch-rules__maintain-script.sh`, `test/doc_scripts/patch-rules__maintain-script-body.sh`, `test/doc_scripts/patch-rules__present-guard.sh`, `test/doc_scripts/patch-rules__temurin-cacerts.sh`, `test/doc_scripts/corp-env__rules.sh`, `test/doc_scripts/corp-env__rules-test.sh`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F8" step 2. This step owns `test_patches.py`; the `namespace` and `rules`
    reads in it are INT-1's. Test command (it replaces the generated Test line): `cd test && uv
    run pytest tests/test_patch_reports.py tests/test_patch_rule_sets.py
    tests/test_patch_matcher_script.py tests/test_patch_rule_sets_signing.py
    tests/test_patch_v2_gc_freeze.py tests/test_compat_v06_patches.py -v`.
- [ ] **Step JD.9:** Rewrite the hand-written pages that name the old patch keys
  - Files: `website/src/content/docs/guides/patch-packages.mdx`, `website/src/content/docs/publishing/maintain-patches.mdx`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "F8" step 3. No code test pins these pages. The grep is red before the edit and
    prints no old report key after it. Test command (it replaces the generated Test line): `grep
    -nE 'outcome|unannotated|format_version|\bignored\b'
    website/src/content/docs/guides/patch-packages.mdx
    website/src/content/docs/publishing/maintain-patches.mdx`.

#### EDGE: CLI parse edges, tombstones, plugin lookup, deprecation, retryable

- [ ] **Step EDGE.1:** Add the version flag
  - Files: `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/seam.rs`, `test/tests/test_cli_parse_edges.py`, `test/tests/test_telemetry_commands.py`
  - Covers: C-011, S-009
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-PARSE" step 1. `cargo test -p ocx_schema --test golden_schemas` must stay
    green: `cli.json` does not change. Test command (it replaces the generated Test line):
    `cargo test -p ocx --lib app::seam::tests::seam_version_flag && cd test && uv run pytest
    tests/test_cli_parse_edges.py -k version -v`.
- [ ] **Step EDGE.2:** Exit 64 for a bare command group, with the usage document in JSON mode
  - Files: `crates/ocx_cli/src/clap_parse.rs`, `crates/ocx_cli/src/app/seam.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/command/launcher/shim.rs`, `test/tests/test_cli_parse_edges.py`
  - Covers: C-011, S-009
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-PARSE" step 2. Test command (it replaces the generated Test line): `cargo
    test -p ocx --lib app::seam && cd test && uv run pytest tests/test_cli_parse_edges.py -v`.
- [ ] **Step EDGE.3:** Fill the tombstone table, implement find, render and wire the refusal
  - Files: `crates/ocx_cli/src/command/removed.rs`, `crates/ocx_cli/src/app.rs`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-TOMB" step 1. The hook prints its two stderr lines directly and returns the
    usage exit code (correction 5). Test command (it replaces the generated Test line): `cargo
    test -p ocx --lib removed`.
- [ ] **Step EDGE.4:** Rewrite the acceptance pin to the tombstone contract
  - Files: `test/tests/test_exit_codes.py`
  - Covers: C-012, S-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-TOMB" step 2. The flipped function is
    `test_a_removed_spelling_is_refused_with_its_replacement` (evidence `ev-tombstone`). Test
    command (it replaces the generated Test line): `cd test && uv run pytest
    tests/test_exit_codes.py -k removed -v`.
- [ ] **Step EDGE.5:** Look the plugin up in absolute PATH entries only
  - Files: `crates/ocx_cli/src/app/plugin_dispatch.rs`, `test/tests/test_plugin_dispatch.py`, `.claude/artifacts/adr_cli_plugin_pattern.md`
  - Covers: C-013, S-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-PLUGIN" step 1. Test command (it replaces the generated Test line): `cd test
    && uv run pytest tests/test_plugin_dispatch.py -v && cargo test -p ocx --lib
    plugin_dispatch`.
- [ ] **Step EDGE.6:** Suggest the nearest built-in before the plugin hint
  - Files: `crates/ocx_cli/src/app/plugin_dispatch.rs`, `crates/ocx_cli/Cargo.toml`, `test/tests/test_plugin_dispatch.py`
  - Covers: C-013, S-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-PLUGIN" step 2. Commit `Cargo.toml` only. `Cargo.lock` changes locally for
    the build; restore it with `git checkout -- Cargo.lock` before the commit. Test command (it
    replaces the generated Test line): `cd test && uv run pytest tests/test_plugin_dispatch.py
    -v && cargo test -p ocx --lib plugin_dispatch`.
- [ ] **Step EDGE.7:** Fill the deprecation table and make login take --probe and --no-probe
  - Files: `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_cli/src/options/verify.rs`, `crates/ocx_cli/src/options.rs`, `crates/ocx_cli/src/command/login.rs`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-DEPR" step 1. The hidden argument ids keep the hyphen
    (`deprecated_no-verify`), or the warning never fires. Test command (it replaces the
    generated Test line): `cargo test -p ocx --lib -- command::login command::deprecated
    options::verify`.
- [ ] **Step EDGE.8:** Add the old-spelling acceptance module and arm the sweep
  - Files: `test/tests/test_login_deprecated_probe.py`, `test/tests/test_login.py`, `test/lint/test_deprecated_spellings.py`
  - Covers: C-014, S-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-DEPR" step 2. The one `login --no-verify` line in
    `test_user_file_publish.py` belongs to INT-1. Evidence `ev-probe-alias` is
    `test_no_probe_and_no_verify_agree_and_only_the_old_one_warns`. Test command (it replaces
    the generated Test line): `cd test && uv run pytest tests/test_login_deprecated_probe.py
    tests/test_login.py lint/test_deprecated_spellings.py -v`.
- [ ] **Step EDGE.9:** Rename the launcher exec positional to package_root
  - Files: `crates/ocx_cli/src/command/launcher/exec.rs`
  - Covers: C-015
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-POS" step 1. The ledger rows (G07, G04) of the old step 2 belong to INT-1.
    Test command (it replaces the generated Test line): `cargo test -p ocx --lib
    launcher::exec`.
- [ ] **Step EDGE.10:** Add the required error.retryable computed from the kind
  - Files: `crates/ocx_cli/src/error_document.rs`, `test/tests/test_error_document.py`, `crates/ocx_schema/contract/conformance/captured_error_context_identifier/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_invalid_command_line/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_lock_stale/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_no_project/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_not_found/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_offline_index_blocked/instance.json`, `crates/ocx_schema/contract/conformance/captured_error_unknown_subcommand/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_error_without_detail/instance.json`, `crates/ocx_schema/contract/conformance/synthetic_unknown_error_detail/instance.json`
  - Covers: C-017, S-010
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "R1" step 1. Also write `test_error_document_carries_retryable` in
    `test/tests/test_error_document.py` (evidence `ev-retryable`). The three `json!` literals of
    `sdk_rust.rs` belong to INT-1. Test command (it replaces the generated Test line): `cargo
    test -p ocx --lib error_document && cd test && uv run pytest tests/test_error_document.py
    -v`.
- [ ] **Step EDGE.11:** Document error.retryable in the hand-written pages
  - Files: `website/src/content/docs/reference/machine-interface.md`, `website/src/content/docs/integration/scripts-and-json.mdx`
  - Covers: C-017
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "R1" step 2. The grep is empty before the edit and names both pages after it.
    Test command (it replaces the generated Test line): `grep -n retryable
    website/src/content/docs/reference/machine-interface.md
    website/src/content/docs/integration/scripts-and-json.mdx`.

#### ENV: environment strictness, global flags, state-file keys

- [ ] **Step ENV.1:** Flip the closed-grammar rows and make check_declared refuse
  - Files: `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/tests.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_telemetry/src/gate.rs`, `.claude/artifacts/adr_otel_telemetry.md`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "ENV-STRICT" step 1. Do not edit `seam.rs`: C-PARSE owns it. The five variables
    that stay `Default` are listed in correction 5. `OCX_TELEMETRY` flips with the other rows
    (R2): its `vars.rs` row takes `on_invalid = Error`, and the guard test exempts no row for it.
    Behind `check_declared` the telemetry gate can no longer see an invalid switch, so in
    `crates/ocx_telemetry/src/gate.rs` delete the `SwitchState::Invalid` variant and its warning
    arm (near line 316), read an unmatched value as off with a one-line comment that
    `check_declared` refuses it earlier, and rewrite the unit cases that pin the warning (the
    `maybe`, `logs`, `2`, `enable`, `" log "` and non-UTF-8 cases, `SWITCH_WARNING`, the
    `Switch::Invalid` rows and `every_declared_ocx_telemetry_choice_is_a_valid_switch`).
    In `.claude/artifacts/adr_otel_telemetry.md` rewrite, with a dated amendment line, the D-2 table
    row "anything else, non-UTF-8 included" and the sentence under it that says the switch never
    fails a command, plus the words "or unrecognized" in the precedence row 3: an invalid
    value exits 78 before any command runs, so a typo still never arms export. Reword the
    `OCX_TELEMETRY` doc comment in `vars.rs`. Test command (it replaces the generated Test
    line): `cargo test -p ocx_env && cargo test -p ocx --lib -- app::seam app::context_options
    app::context::tests::an_invalid_hardening_value`.
- [ ] **Step ENV.2:** Refuse an invalid OCX_UPDATE_CHECK_INTERVAL
  - Files: `crates/ocx_config/src/update.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_cli/src/app/context_options.rs`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "ENV-STRICT" step 2. Test command (it replaces the generated Test line): `cargo
    test -p ocx_config update:: && cargo test -p ocx --lib -- app::context_options app::seam`.
- [ ] **Step ENV.3:** Add the strictness acceptance module and flip the acceptance cases
  - Files: `test/tests/test_env_strict.py`, `test/tests/test_update_config.py`, `test/tests/test_telemetry_precedence.py`, `website/src/content/docs/reference/telemetry-settings.md`, `website/src/content/docs/guides/telemetry.mdx`, `website/src/content/docs/troubleshooting/telemetry.mdx`
  - Covers: C-016, S-007
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "ENV-STRICT" step 3. The 19 G14 ledger rows belong to INT-1. The two flips in
    `test_shell_reconcile.py` and `test_toolchain_activate.py` also belong to INT-1.
    `OCX_TELEMETRY` is flipped too (R2). Flip the two cases of `test/tests/test_telemetry_precedence.py` that
    pin the warning: `test_log_is_not_trimmed` and the `maybe` half of
    `test_switch_off_or_invalid_beats_config_arming` now expect exit 78, the variable named,
    no value echoed and no request sent. In `website/src/content/docs/reference/telemetry-settings.md`
    (table row 7 and the two variable rows), `guides/telemetry.mdx` (the unrecognized-value
    paragraph and the padding sentence) and `troubleshooting/telemetry.mdx` (the wrong-spelling
    bullet and the `OCX_TELEMETRY` warning bullet) say that an invalid value exits 78. Test
    command (it replaces the generated Test line): `cd test && uv run pytest
    tests/test_env_strict.py tests/test_update_config.py -k 'env or interval or invalid' -v`.
- [ ] **Step ENV.4:** Make the seven root flags global and end package exec at last
  - Files: `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_console/src/options/format.rs`, `crates/ocx_cli/src/command/exec.rs`, `test/tests/test_root_flag_position.py`, `test/tests/test_toolchain_env.py`, `test/lint/test_root_option_position.py`
  - Covers: C-009, S-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-GLOBAL" step 1. `last = true` lands in the same commit as the globals.
    Cross-position amendment: clap applies `overrides_with` and `conflicts_with` inside one
    command level only, so it does not reconcile a global flag typed before the subcommand with
    its partner typed after it. This step therefore also lands two methods in its own files,
    each with a unit test seen red first. `Format` takes from its caller which of `--format`
    and `--json` came last on the command line, and `requested()` honours that when both were
    typed. `ContextOptions` refuses a typed `--frozen` together with a typed `--remote` as a
    usage error (exit 64). Neither method is called from `app.rs` in this step, and this step
    writes no acceptance case for the two cross-position behaviours: `app.rs` belongs to EDGE,
    so the two calls and the two cases are INT-1 item 1a. Name both methods in the step note.
    Evidence `ev-global-flags` is `test_global_flag_after_subcommand`. Test command (it replaces
    the generated Test line): `cargo test -p ocx --lib context_options && cargo test -p ocx
    --lib command::exec && cd test && uv run pytest tests/test_root_flag_position.py
    tests/test_toolchain_env.py lint/test_root_option_position.py -v`.
- [ ] **Step ENV.5:** Keep ANSI colour out of JSON unless --color always
  - Files: `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_console/src/options/color_mode.rs`, `test/tests/test_color.py`
  - Covers: C-010
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "C-GLOBAL" step 2. Test command (it replaces the generated Test line): `cargo
    test -p ocx_console --lib color_mode && cd test && uv run pytest tests/test_color.py -v`.
- [ ] **Step ENV.6:** Rename the chain pointer keys and the header lookup
  - Files: `crates/ocx_config/src/chain_state.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/tests/state_keys.rs`, `.claude/artifacts/adr_patch_config_v2.md`
  - Covers: C-018, S-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "WS1" step 1. New test file `state_keys.rs` seeds a v0.6.8 pointer and asserts
    it is torn. The two `config_v2` acceptance files are not edited here (correction 2). Test
    command (it replaces the generated Test line): `cargo test -p ocx_config --lib chain_state::
    && cargo test -p ocx_config --lib loader_unknown_pointer_format && cargo test -p ocx_config
    --test state_keys`.
- [ ] **Step ENV.7:** Rename the pause file key and write whole seconds
  - Files: `crates/ocx_config/src/managed_config/pause.rs`, `crates/ocx_config/tests/state_keys.rs`, `.claude/artifacts/plan_ocx_interface_contract.md`
  - Covers: C-018, S-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "WS1" step 2. Evidence `ev-state-keys` is
    `an_old_key_pause_file_reads_as_absent` in `state_keys.rs`. Test command (it replaces the
    generated Test line): `cargo test -p ocx_config --lib managed_config::pause:: && cargo test
    -p ocx_config --test state_keys`.
- [ ] **Step ENV.8:** Rename the catalog member and the high-water key
  - Files: `crates/ocx_index/src/wire.rs`, `crates/ocx_index/src/wire_writer.rs`, `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_sign/src/detached.rs`, `crates/ocx_package_manager/src/index_trust.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/command/index_sign.rs`, `test/src/index_signing.py`, `test/src/static_index.py`, `test/tests/test_index_sign.py`, `test/tests/test_index_signature.py`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/storage.mdx`
  - Covers: C-018, S-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "WS4" step 1. Do not change the `CATALOG` constant in `detached.rs`: a golden
    key bundle signs it. The `tlog_index` reads in `test_index_sign.py` belong to INT-1. Test
    command (it replaces the generated Test line): `cargo test -p ocx_index -- wire
    catalog_verifier && cargo test -p ocx_sign detached && cargo test -p ocx_package_manager
    index_trust && cargo test -p ocx command::index_sign && cd test && uv run pytest
    tests/test_index_sign.py -x`.
- [ ] **Step ENV.9:** Take --expires-in with a suffixed duration and rename the positional
  - Files: `crates/ocx_cli/src/command/index_sign.rs`, `test/src/index_signing.py`, `test/tests/test_index_sign.py`, `test/tests/test_index_signature.py`, `test/e2e/test_index_signature_public.py`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/storage.mdx`
  - Covers: C-018
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "WS4" step 2. The positional of `index sign` is `index_dir`, with value name
    `INDEX_DIR` (R10). The two rules sentences that name `--expires-in-days` and
    `expires_high_water` belong to INT-1. Test command (it replaces the generated Test line):
    `cargo test -p ocx command::index_sign && cd test && uv run pytest tests/test_index_sign.py
    tests/test_index_signature.py -x`.
- [ ] **Step ENV.10:** Rename the host capability record key to schema_version
  - Files: `crates/ocx_oci/src/host_capabilities.rs`
  - Covers: C-018, S-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p1_steps.md`: its "Orchestrator corrections",
    then section "WS6" step 1. The tests run on Linux only. The commit body carries the
    discard-and-rebuild sentence of the brief. Test command (it replaces the generated Test
    line): `cargo test -p ocx_oci host_capabilities::`.

### Integration and review

- [ ] LINT merged first, before JB starts. Then all six pipelines merged, in the order JA, JB,
  JC, JD, EDGE, ENV. The expected textual
  conflicts are in the files a brief names as shared between pipelines; the launch record
  commit already sits on the branch, so line anchors in the files it touched have moved.
- [ ] INT-1, as one commit per item group below, in this order:
  1. Reader edits (one line each, key reads in a module another pipeline owns):
     `test_patches.py` (`namespace` read, `rules` read near line 2579), `test_toolchain_env.py`
     (`namespace` read), `test_env_contract.py` (`home` of `about`), `test_user_file_publish.py`
     (`login --no-verify` to `--no-probe`), `test_config_v2.py` and `test_config_v2_signing.py`
     (the `format = 1` replace at line 1311 with an assertion that the text changed; the pointer
     `verified_by` read at line 357), `test_config_push.py` (`already_current` at line 395),
     `test_index_sign.py` (`tlog_index` reads at lines 74 and 100), `test_shell_reconcile.py`
     and `test_toolchain_activate.py` (the two flips to exit 78), `crates/ocx_sdkgen/tests/sdk_rust.rs`
     (three `"retryable": false` literals), `test_dependencies.py` (the `--why` reads of `paths` at
     lines 491 and 504 become `items`, each with `identifiers`).
     Then sweep the readers, in exactly these places: `test/tests`, `test/src`, `test/lint`,
     `crates/*/tests`, `scripts`, `taskfiles` and the hand-written pages under
     `website/src/content/docs`. The sweep greps the `Old` column of the rename-table rows of
     this phase: the rows of packages F1 to F11, C-POS, C-DEPR, WS1, WS4 and WS6, and rows q01
     to q14. A hit in a file no pipeline owned is fixed here. A hit in a template-owned file,
     such as `taskfiles/baseline.taskfile.yml`, is reported and never edited. The rest goes to
     the phase 5 sweep.
  1a. Root-flag seam, in `crates/ocx_cli/src/app.rs` after the parse in `run_from`: tell
     `Format` which spelling came last, taken from `json_requested(&argv)`, the one argument
     scan the error document already uses, so a report and an error document never disagree;
     and call the typed `--frozen` with `--remote` refusal of `ContextOptions`. Regression
     cases first, in `test/tests/test_root_flag_position.py`, seen red before the two calls:
     `ocx --format plain about --json` prints JSON, `ocx --json about --format plain` prints
     plain, and `ocx --frozen version --remote` exits 64. One sentence at the last-wins pin
     of `adr_interface_freeze.md`: the pin holds across positions and is resolved from the
     argument order.
  2. Every schema golden the tests red: `cargo run -q -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json`
     (`reports`, `errors`, `cli`, `cli-schema`, `vendor-manifest`).
  3. The SDK golden: `cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust`.
  4. Reference pages: `task website:reference:generate`.
  5. `Cargo.lock` (the `strsim` line of C-PLUGIN), then the floors and counts. Each comes from
     the command named here, run after the merges. The seven new modules are
     `test_cli_parse_edges.py`, `test_root_flag_position.py`,
     `test_login_deprecated_probe.py`, `test_env_strict.py`, `test_patch_reports.py`,
     `test_deps_identity.py` and `test_index_list.py`.
     - `crates/TEST_TARGET_MAP.toml`: add the row of `crates/ocx_config/tests/state_keys.rs`.
       Its `cases` come from the libtest summary line of `cargo test -p ocx_config --test
       state_keys`. Change another row only when that target's summary line changed.
     - `test/SUITE_FLOOR`: the count that `cd test && uv run pytest tests --collect-only -q`
       prints.
     - `test/LINT_FLOOR`: the count that `cd test && uv run pytest lint --collect-only -q`
       prints, when the lint tier guard asks for it.
     - `scripts/bazel_gate_proofs.py`: `ACCEPTANCE_MODULE_TARGETS` takes the count that
       `ls test/tests/test_*.py | wc -l` prints. Its dependent constants and the line that
       asserts the count follow.
     - `test/BUILD.bazel`: the module targets come from a glob, so a new module needs no row.
       Add a `module_data` entry only for a new module that reads a file outside
       `//test:suite_inputs`; the hand-declared-reads guard names it.
  6. Waivers and ceilings: move the two L11 rows (`Dependency.identifier`, in F1.toml and
     F4.toml) to `exemptions.toml` as permanent entries with the `adr` field `adr_interface_freeze.md#decided-to-stay`;
     lower every `CEILING` row of `contract_lint.rs` to the live count; a stale row is deleted.
  7. Command versions in `crates/ocx_cli/src/command/leaf.rs` the gate asks for (`lock`,
     `update`, `upgrade`, `self update`, `index list`, the cascade commands, the config
     commands).
  8. Ledger: run `cargo test -p ocx_sdkgen --test compat_gate`, paste the stanzas it prints into
     `crates/ocx_schema/contract/ledger.toml`, change `doc` to `semantic` for the pointers of the
     table in Technical Approach, add the 19 G14 rows (ENV-STRICT), the break row of `DependenciesTraceRoot` (1 to 2), the G07 row of `package exec`
     (C-GLOBAL), the G07 and G04 rows of `launcher exec` (C-POS) and the `index list` and
     `--check` exit rows. Check every root ends at the version of the table.
  9. Conformance: `"retryable": false` in `captured_index_list_unknown_package/instance.json`;
     hand-bump `schema_version` in the instances the conformance test reds (phase 4 recaptures).
  10. Rule text of the reversed decisions: `.claude/rules/subsystem-cli-commands.md` (root-only
      format, exit 65 for cascade, `--expires-in-days`, the login flag row, "none is in flight"),
      `.claude/rules/subsystem-file-structure.md` (kind `launchers`, `expires_high_water`),
      `.claude/rules/arch-principles.md` (the host capability TTL is 24 hours, not 1).
- [ ] Integration gate, run what the series touched:
  `cargo test -p ocx_exit -p ocx_env -p ocx_oci -p ocx_config -p ocx_schema`,
  `cargo test -p ocx_sdkgen -- --skip real_binary`,
  `cargo test -p ocx --lib`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --check`, `task test:lint:structure`, `task scripts:self-test`,
  `task claude:tests`, `task website:reference:check`, the website schema index test, and the
  acceptance modules this phase touched, on a fresh binary: the seven new modules, `test_lock.py`,
  `test_update_report.py`, `test_upgrade.py`, `test_install.py`, `test_exit_codes.py`,
  `test_plugin_dispatch.py`, `test_login.py`, `test_error_document.py`, `test_index_sign.py`; then
  `task verify:mark`.
- [ ] `/hex-review` over the landed range
- [ ] The owner pushes the branch. Nothing in this plan pushes.
- [ ] `plan_interface_freeze.md` Status advanced; worktrees and branches removed

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Nothing is pushed by this plan, so no remote state needs restoring.
3. After a revert, rerun items 2 to 4 of INT-1 so the goldens and pages match the code.
4. A state-file key rename needs no data rollback: an old-key file is discarded and rebuilt, in
   either direction.

## Risks

| Risk | Mitigation |
|------|------------|
| Three cold cargo builds at once exhaust disk or memory. | At most three chains run at once; `CARGO_BUILD_JOBS=4`; one target directory per worktree. |
| `contract_lint` and the compat gate are red on every pipeline head. | Expected: the committed goldens are stale until INT-1 item 2. A step proves its own red and green with a locally regenerated golden. |
| A brief lists a file this plan moved to INT-1 or another pipeline. | Correction 2 of the step-brief file is the table; a step that still needs the file returns `infeasible`. |
| The launch record commit moved line anchors in the files it touched (`dependency_row.rs`, `test_package_vendor.py`, `test_toolchain_cli.py`, `shell_latency.py`, `arch-principles.md`). | The worktrees are cut from the committed branch; a step searches for the named symbol. |
| Row identifiers become registry-qualified; every reader that looked rows up by the short spelling breaks (about 40 acceptance modules index the old F3 keys; `taskfiles/baseline.taskfile.yml` greps ` cached$`). | INT-1 item 1 greps the readers and fixes those it finds; the rest is the phase 5 sweep. The break is announced. The taskfile is template-owned and not edited; parent plan section 8 names it. |
| Strict `OCX_*` values exit 78 on every prompt hook (`self activate`), so a typo breaks a shell. | Accepted by the ruling; `test_env_strict.py` proves the message names the variable. |
| A new `tests/*.rs` file in `ocx_config` needs a Bazel target. | INT-1 item 5 adds it to the target map; `bazel:build:nobuild` runs in CI. |
| Hosts that alternate 0.6.8 and 0.7.0 binaries re-detect libc and re-pause once per switch. | Fail-open by design; stated in the commit body of ENV.10. |

## Notes

- The launch record change has landed on the feature branch. Line anchors in the files it
  touched have moved. `crates/ocx_package/tests/dependency_row.rs` already compares values
  across the two row types, so F1 changes only its own rows there.
- The orchestrator rulings of 2026-12-12 settle the open points of the first draft: the
  `annotations` rows, `description_status`, the `DependenciesTrace` list root and the F2 and F10a
  names. Technical Approach lists them.
- Row a261 (`pinned_path` to `digest_pinned`) is void: no field exists. No step adds one.
- After this plan: phase 2 (help, `cli.json` fields, REPORT-INT, ENV-CLEANUP, STAB-HELP), the
  owner's push, then WS3 and the consumer repositories.
