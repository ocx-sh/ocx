# Plan: interface freeze, phase 2 (cross-cutting second wave)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-13
- Next:     none
- Reviewed: 8b5d7d209545f1d01692e6b5ba8d30e7d3a2b55e
- **Plan:** plan_interface_freeze_p2
- **Parent plan:** plan_interface_freeze (resume after Step: finalized)
- **Active phase:** 2 - Cross-cutting second wave
- **Step:** /hex-review → approved (one review call, three rounds, green gate)
- **Last update:** 2026-12-13 (executed, integrated, reviewed and approved; pushed with the phase 2 push)

---

## Overview

**Status:** Draft
**Date:** 2026-12-13
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P2"
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md)
**Step briefs:** [`research_interface_freeze_p2_steps.md`](./research_interface_freeze_p2_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Finish the 0.7.0 interface in the places that cut across the report families of phase 1:
rename the 24 error slugs the freeze names, settle the two exit classifications the issues
[#276](https://github.com/ocx-sh/ocx/issues/276) and [#569](https://github.com/ocx-sh/ocx/issues/569)
left open, label the commands by stability level in help, `cli.json` and the documentation,
make `ocx config upgrade` and `ocx config update` fail by cause when no named successor can be
read, let a Sigstore endpoint that does not resolve exit 75 and a proxy answer 407 exit 80 on every
transport (owner rulings of 2026-12-13), rename the render marker file, make an invalid log filter
exit 78 for every command, label five more environment variables `on_invalid = error`, and bring
the gates that hold the freeze up to date (the index wire golden, the semantic-row guard).

After this phase a script that reads an old slug, a reset-connection exit code or the status
word `unreadable` of `config upgrade` or `config update` sees the break the ADR announces. The commit subjects carry
the changelog lines. Generated files and the ledger are regenerated once, by the integration
step INT-2, because no pipeline owns them.

## Scope

### In Scope

The 14 packages of parent plan section 6 "P2", cut into five pipelines (SX, CL, VAR and CHK in
wave 1, DOC in wave 2) plus the integration step INT-2:

- SX: S1 (24 slug renames, the acceptance cases, the exit-code ADR rows) then X-TRIAGE (a
  connection that died after it was established exits 75; a proxy 407 exits 80 on the registry,
  index and forge; a Sigstore endpoint that does not resolve exits 75; a proxy 407 exits 80 on the
  Sigstore, OIDC and TUF clients too).
- CL: STAB-HELP (stability rows, the `(experimental)` prefix, the help sweep), SUCC
  (`config upgrade` and `config update` fail by cause, owner rulings R24 and R27), CLI-JSON (new
  `cli.json` fields), D2 (generated texts and the stability table), D1 (policy page, glossary row).
- VAR: TEST-ISO (environment lock in test builders), ENV-CLEANUP (an invalid log filter exits 78
  for every command, five variables get the label `on_invalid = error`, drop
  `check_hardening_env`), WS2 (render marker file and keys).
- CHK: IDX-GOLDEN (index wire golden kind), REPORT-INT (semantic-row guard, empty waiver
  files deleted).
- DOC: D4 (`machine-interface.md`), D8 (CLI subsystem rules).
- INT-2: regeneration, ledger, counts, the integration gate.

Already done in phase 1, so no step here: the errors document is at version 2
(`ERRORS_SCHEMA_VERSION`), and the `symlink_requires_tag` row already supplies the bump;
`error.retryable`; exit 88 and the `--check` rule; the 12 tombstones in `removed.rs`, the
restored `deprecated.rs` with the login rows, the stability stub and the empty `config_keys.rs`;
the seven global root flags; `ocx_env::check_declared`; `ShellStateReport.toolchain_tree`; the
rule that a damaged pointer or an unreadable legacy root fails by cause in `config upgrade`,
`--check` and `config update`; `ocx self setup` failing by cause. What is left for this phase is
the unreadable successor (R24, R27).

### Out of Scope

- Every package of phases 3 to 5 (G-SURFACE, G-LANE, D3, D5, D6, G-RELRULE, G-CASES,
  RECAPTURE, D7, SWEEP, the consumer packages, WS7) and the consumer repositories.
- Any runtime opt-in for experimental commands. The level is a label.
- A change of the behaviour of `OCX_MIRRORS`, `OCX_PATCHES` and `OCX_AUTH_<REGISTRY>_TYPE`: they
  get the label `on_invalid = error` (R28), and the command that reads the variable keeps
  refusing it at exit 78 as it does today. `OCX_PATCHES` keeps its recorded exception.
- The root version bumps of report roots: phase 2 changes no report key. The `unreadable` value
  that leaves the `config update` successor object is a released value and needs a ledger row, not
  a new root version (the root was bumped in phase 1 and stays at baseline + 1).
- Any push beyond the one the Integration section names.

## Research

**Research artifacts:**
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md)
(naming rule, rulings, alignment),
[`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md) (rename list,
root versions),
[`research_interface_freeze_p2_steps.md`](./research_interface_freeze_p2_steps.md) (step briefs
and orchestrator corrections).

Read-only explorers checked every package against the tree at `7508900e3`. No explorer ran a
build or a test, so every "red today" statement and every line anchor comes from reading. The
step-brief file opens with the corrections this plan applies: one owner per shared file, the
order inside a pipeline, the names a brief left open, and the steps and files that move to INT-2.

## Technical Approach

### Architecture Changes

No new crate. New files:

```tree
crates/
  ocx_schema/tests/cli_fields.rs       # cli.json entry fields, no golden read (CL.7, CL.8)
  ocx_schema/tests/index_wire.rs       # the index schema generator, no golden read (CHK.1)
  ocx_schema/tests/golden/index.json   # created by INT-2 only
test/lint/
  test_machine_interface_page.py       # always-emitted booleans, stability link (DOC.1)
website/
  src/content/docs/stability.md        # the policy page (CL.12)
  tests/stability-policy.test.mjs      # page, sidebar, inventory row, glossary row (CL.12, CL.13)
```

Acceptance cases for the reset and 407 exits, the log filter, the render marker and `config
upgrade` and `config update` go into existing modules their pipeline owns, so no acceptance
module is added.

**Bazel test targets.** Every file under `crates/<crate>/tests/*.rs` has an explicit `rust_test`
target in that crate's `BUILD.bazel`, and `crates/TEST_TARGET_MAP.toml` holds one row per target
(`crates/ocx_schema/BUILD.bazel` shows the stanza for `golden_schemas`; the map header explains the
rows). Two new test files need a target: `cli_fields.rs` (CL) and `index_wire.rs` (CHK). Both
land in `crates/ocx_schema/BUILD.bazel`, which no pipeline owns, because two pipelines editing one
build file would conflict. INT-2 item 6 therefore adds the two `rust_test` targets, `cli_fields`
and `index_wire`, copied from the `golden_schemas` stanza, and the two map rows
(`//crates/ocx_schema:cli_fields`, `//crates/ocx_schema:index_wire`) in the same commit. No other
new file needs a target: `help_surface.rs` already has one, its map row only changes its case
count; the new acceptance cases go into existing modules, so `ACCEPTANCE_MODULE_TARGETS` in
`scripts/bazel_gate_proofs.py` does not change; `test/lint/test_machine_interface_page.py` is
collected by pytest and needs only the `test/LINT_FLOOR` count; `website/tests/stability-policy.test.mjs`
is listed in `website/package.json` and has no Bazel target.

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Five pipelines, each a chain in one worktree: SX, CL, VAR and CHK in wave 1, DOC in wave 2 behind CL. | The files of the 14 packages are disjoint except where a brief shares a file; those packages share a chain. D4 links a page D1 creates, and D8 states rules for what SUCC, CLI-JSON and STAB-HELP land, so DOC waits for CL. |
| SUCC rides in CL, after STAB-HELP. | The help text of `config upgrade` lives in `command/config.rs`, which only the help pipeline edits. |
| S1 and X-TRIAGE share SX, S1 first. | Both edit `crates/ocx_cli/src/exit/` and, through the registry, `detail_rows.txt`. |
| TEST-ISO runs before ENV-CLEANUP. | Both edit tests in `app/context.rs`; the race is fixed before the test that sets an invalid value under the lock is deleted. |
| No pipeline owns a hub or generated file. | `ledger.toml`, the goldens (the new `index.json` included), the SDK golden, `detail_rows.txt`, the generated reference pages, `Cargo.lock`, the floor and target-map files and the acceptance module list would conflict in every merge. A step regenerates what its test reads, runs it, then restores the file with `git checkout -- <path>` (deletes an untracked golden) before it commits. INT-2 regenerates once. No pipeline head passes `contract_lint`, the compat gate or a golden test before INT-2. |
| S1 step 3 of its brief (21 R03 ledger rows replacing 8 stale `doc` rows) moves to INT-2. | `ledger.toml` is a hub file; the gate prints the stanzas after the regeneration. |
| X-TRIAGE changes three classifications. | The ADR gives each issue one classification change, the owner added a third: the reset (75), the proxy 407 on every transport (80, R26) and a Sigstore endpoint that does not resolve (75, R25). |
| The typed cause of an unreadable successor is classified through its `source()`, with no registry row. | The exit classifier walks the source chain, so a wrapper whose `source()` returns the inner error needs no row in `exit/ocx_package_manager.rs`, which is SX's file. If a row is needed after all, CL.4 says so in its return note without editing the file, and the orchestrator orders CL.5 after SX.1. |
| Unreadable successor fails both `config upgrade` and `config update`. | R24 and R27: a scripted fleet reads one rule for both commands. The layer error is decided first and the successor after it; the background refresh is not a command and keeps throttling. |
| Evidence tests live in dedicated test files. | The Interface changes section names tests in `crates/*/tests/*.rs`, `test/tests` and `test/lint`, so the new cases are not inline unit tests under `src/`. |
| The index kind is golden-only, and its generator is proven without the golden. | The golden file is created by INT-2. `index_wire.rs` reads `schema_for("index")` and needs no committed file. |
| D2 lands before D1. | The parent plan fixes the order. Links to `stability.md` in the generated pages are dead until CL.12; the website link check at INT-2 sees it. |

### Execution limits

- At most 3 chains run at once (disk space). Start CL, SX and VAR, then CHK when one of them
  finishes, then DOC once CL is merged.
- Each worktree has its own cargo target directory. Never share one `CARGO_TARGET_DIR` between
  worktrees: a shared directory links the wrong crate.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off (`CARGO_PROFILE_DEV_DEBUG=0`).
- No step runs `task verify`, `task verify:scoped` or a workspace-wide `cargo test`.
- A step that needs a file outside its pipeline's file set returns `infeasible`.
- Every step commit has a Conventional Commit subject; the step gives it. A commit written by the
  plan tool as `docs(plan):` is recomposed as `chore:` at finalize.
- Before execution, register the plan: `ln -s ../../artifacts/plan_interface_freeze_p2.md
  .claude/state/plans/plan_interface_freeze_p2.md`. The step commit command looks there.

### Effects on versions and generated documents

INT-2 works from this table. Phase 2 changes no report key, so no report root moves.

| Package | Effect | What INT-2 checks |
|---------|--------|-------------------|
| S1 | The errors document stays at version 2. 21 released slugs leave the registry. | One R03 row per released old slug (21), and the 8 stale `doc` rows deleted. The version row of `symlink_requires_tag` already supplies the bump. |
| X-TRIAGE | Two new slugs, `index_proxy_auth_failed` and `sigstore_proxy_auth_failed` (both 80). The slug `endpoint_unresolvable` moves from code 69 to code 75; code 69 keeps well over three slugs, so the three-slug rule holds. | `detail_rows.txt`, `errors.json` and the SDK golden hold them. Whether the compat gate asks for a ledger row for the moved slug is its verdict; INT-2 pastes what it prints. |
| SUCC | `ConfigUpgradeStatus` loses `unreadable` (the report root is new in 0.7.0). `SuccessorStatus` of `config update` loses `unreadable`, a released value. | `reports.json` regenerated; no baseline row for `config upgrade`; one ledger row for the `config update` value, pasted from the gate; both roots stay at baseline + 1. |
| ENV-CLEANUP | Five declarations gain `on_invalid = error`; the `on_invalid` field description of `cli.json` changes. | `cli.json` regenerated; the gate (G14) asks one row per variable and INT-2 pastes them. |
| CLI-JSON, STAB-HELP | `cli.json` gains fields and rows; help text changes. | `cli.json` regenerated; the gate counts the new `removed` key and asks for no row. |
| IDX-GOLDEN | New golden kind `index`. | `index.json` created; contract class row present; no baseline row until the rotation. |
| REPORT-INT | A new guard. | It holds on the live goldens; if a kept-name pointer was renamed away, INT-2 edits the one-line list. |
| Every root | None moves. | No report root is past baseline + 1, and `ErrorDocument` is at 2. |

### Orchestrator rulings

Rulings win over a brief that says otherwise. The step-brief file records each one in its
corrections block.

- R24: Decided by the owner on 2026-12-13: `ocx config upgrade`, plain and `--check`, fails with the code of the cause (69, 75, 79, 80 or 65) and an error document when the root was read and no named successor could be read or verified. The status word `unreadable` leaves `ConfigUpgradeStatus`. A blocked successor keeps exit 82; `would_move` stays 88 and `no_successor` stays 0. This narrows the R18 detail of phase 1, which left `unreadable` at exit 0 for an unreadable successor candidate.
- R25: Decided by the owner on 2026-12-13: a Sigstore endpoint (Fulcio, Rekor, OIDC issuer) whose host does not resolve exits 75, like a registry host. The slug `endpoint_unresolvable` moves from 69 to 75.
- R26: Decided by the owner on 2026-12-13: a proxy that answers 407 exits 80 on every transport: registry, index, forge, and the Sigstore, OIDC and TUF clients.
- R27: Decided by the owner on 2026-12-13: an unreadable successor fails `ocx config update` and `ocx config update --check` by cause too, and the value `unreadable` leaves the `config update` successor object. The accepted consequence is that a broken or unreachable successor stops a host from updating its current line, and the guide says so in one sentence.
- R28: Decided by the owner on 2026-12-13: `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_<REGISTRY>_TYPE`, `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` are labelled `on_invalid = error`. The behaviour of the first three does not change; the command that reads the variable exits 78. The `on_invalid` field description says `error` refuses at startup for simple values and otherwise when the variable is read. `OCX_PATCHES` keeps its recorded exception (a config tier that decides the patch setup).
- O1: The background config refresh keeps throttling on a legacy root it cannot read, transient causes included. No step edits that path.
- O2: The test-isolation race on `OCX_ALLOW_YANKED` (index-source builders read the seam without the environment lock while a test sets an invalid value under it) is fixed in the builders. `EnvLock` is not re-entrant, so a builder takes the lock and no caller may hold it.
- O3: Pipelines commit no generated or hub file; INT-2 regenerates them once after the merges. This settles the question S1 raised about `detail_rows.txt`. No pipeline head passes `contract_lint` or the compat gate before INT-2.
- O4: Three leaves are internal (`launcher exec`, `launcher shim`, `shell state`; orchestrator decision of 2026-12-13, it replaces the earlier two-leaf reading). Six leaves are experimental. Only an experimental leaf takes the `(experimental)` prefix.
- O5: A connection that died after it was established is transient: a reset and a plain hang-up both exit 75 (issue 276), and SX.3 rewrites the pinned "hang-up stays 69" tests at their sites. A proxy 407 exits 80 and is never transient. A Sigstore endpoint that does not resolve exits 75 (R25).
- O6: The failing successor that decides the exit code is the first one in the root's list order, for `config upgrade` and `config update` alike. The layer error is decided first and the successor is evaluated after it. The background refresh keeps logging and throttling and never fails a command.
- O7: An invalid log filter is refused by a new check in `apply_env`, which runs before the static bypass, so static-bypass commands (`version`, `completion`, `self activate`, plugin dispatch) exit 78 as well. ENV-CLEANUP checks `git show v0.6.8:<path>` for the old behaviour and keeps `!` in the subject only if v0.6.8 did not already exit 78 (the finding is recorded in VAR.2).
- O10: The 0.7.0 tombstones stay until 1.0. D1 states it on the stability page.
- O8: The `index` kind is golden-only. The guard of REPORT-INT reads a hand-kept list of kept-name pointers.
- O9: A step whose reversed pin sits in a file another pipeline owns leaves it to INT-2.
- O11: A proxy refusal has its own slug on every transport (orchestrator decision of 2026-12-13, after review call 1): `registry_proxy_auth_failed` and `forge_proxy_auth_failed` join `index_proxy_auth_failed` and `sigstore_proxy_auth_failed`. A slug names the failure, and a proxy refusal is not the registry's refusal. `ocx login` reports it as a probe failure, exit 80.
- O12: R25 covers the GitHub Actions OIDC token endpoint: a host that does not resolve exits 75 with `endpoint_unresolvable`, and a refused address keeps its pre-check refusal. The TUF leg already exits 75 for a host that does not resolve, under its own slug `trust_root_fetch_failed`.
- O13: An unparsable `RUST_LOG` keeps exit 78 (before this release a full-context command already failed on it, with the generic exit 1). `cli.json` labels the row `error` and the environment reference says when it is read.
- O14: A log filter is refused when it is read: an explicit `--log-level` outranks the environment filter, so a bad `OCX_LOG_LEVEL` is then neither read nor refused.
- O15: `cli.json` spells a user-chosen segment of a `config_key` with braces, as it spells a templated variable name (`sigstore.{name}.rekor_upload`, `OCX_AUTH_{REGISTRY}_TYPE`); the website reference keeps `<name>` headings. Settled by O17 of phase 3 (2026-12-13). `--fulcio-url` gets no label: its host selects the `sigstore.{name}` table and overrides no key.

## Component Contracts

- **C-001** Slug renames. The errors document carries `error.detail` under the new name of each of the 24 old slugs: 19 renamed to their glossary names and 5 merged onto 4 existing slugs, 23 distinct new names (`target_not_an_index` becomes `target_not_an_image_index`, `index_root_not_found` becomes `root_document_not_found`, `no_host_leaf` becomes `no_host_platform_manifest`; the full list is in the S1 brief). The detail registry holds none of the 24 old names. A merged row carries the surviving row's summary verbatim. Every slug keeps its exit code. The errors document stays at `schema_version` 2. After INT-2 the ledger holds one R03 row per released old slug (21).
- **C-002** Connection that died after it was established. A request whose connection was established and then reset, closed or broken fails as a transient registry, index or forge error: exit 75, `error.retryable` true, and the blob push retry attempts again. A plain hang-up after connect is transient too (issue 276), so the tests that pinned "hang-up stays 69" change at their sites. A refused certificate, a builder error and a refused redirect still exit 69. The four Sigstore sites that read the same predicate take their transient kinds (75), and the TUF fetch counts a connect error, a timeout or a failure the shared predicate names, so a refused certificate stays a fetch failure there and key-only verification carries on. A response body that ends early is not covered by this predicate; a pull detects it as a short read.
- **C-003** Proxy 407. A proxy that answers the CONNECT tunnel with 407 fails as an authentication error: exit 80, `error.retryable` false, on the registry (the new slug `registry_proxy_auth_failed`), the forge (the new slug `forge_proxy_auth_failed`), the index (the new slug `index_proxy_auth_failed`), and the Sigstore, OIDC and TUF clients (the new slug `sigstore_proxy_auth_failed`). It is never transient. A project resolution (`ocx lock`, `ocx add`) reports the registry slug through a project error of its own, not through the project's authentication failure. One helper, `is_proxy_auth_refusal` in `transport_policy.rs`, holds the tunnel error text; its test names the library version the text was read from, so a bump that changes the text turns the test red.
- **C-004** Stability rows. `Leaf::stability()` returns experimental for exactly six leaves (`vendor`, `export`, `import`, `package vendor`, `package export`, `package import`), internal for exactly `launcher exec`, `launcher shim` and `shell state`, and stable for every other leaf.
- **C-005** Help prefix. The about and the long about of each experimental leaf open with `(experimental)`; no other leaf's help does. A test reads the leaf table and the rendered help and fails when the prefix and the table differ in either direction.
- **C-006** Help names current words. No help text of `clean`, `about`, `status`, `package attest`, `package import`, `package push`, `package sbom`, `package verify`, `which`, `config setup`, `config test`, `self setup`, `patch sync` or `patch why` names a retired report key or status (for example `dry_run`, `bundle_digest`, `conflict`, `aliases_written`, `rekor_log_index`, `already_adopted`, `dirty`, `registry_default`, `outcome`, `no_op`); a table test lists each pair.
- **C-007** Unreadable successor fails by cause. `ocx config upgrade`, `ocx config upgrade --check`, `ocx config update` and `ocx config update --check`, when the root was read and no named successor could be read or verified, exit with the code of the first failing candidate's cause in list order (79 for an absent candidate, 65 for a legacy package, 75 for an unreachable registry, 81 for an unsigned successor under policy) and print an error document; all four agree; neither report has an `unreadable` status (`ConfigUpgradeStatus` and the `config update` successor status both lose it); a layer error of `config update` is decided before the successor is evaluated; a blocked successor still exits 82; a movable successor still exits 88 under `--check` and a root with no successor exits 0. The background refresh (`tick_chain`) is no command: it keeps logging and throttling and never fails the command it rides on.
- **C-008** `cli.json` fields. The `cli.json` document built from the live command tree carries `value_name` on every argument that takes a value, `aliases` on every command that has visible aliases, `stability` (`stable`, `experimental` or `internal`) on every command, `config_key` on every flag that binds a config key (seventeen rows: the nine the CLI-JSON brief found, and `--profile`, `--no-profile`, `--managed-config`, `--rekor-upload`, `--no-rekor-upload`, `--rekor-url`, `--sigstore-trusted-root` and the patch `--registry`, found in the fix passes; a row may name the commands it holds on, so `--registry` is labelled on `patch publish` and `patch test` and not on `index sign`), `stability` (`stable` or `internal`) on every argument and every environment variable row (an argument hidden outside a deprecation window and a plumbing variable are `internal`), a `deprecated` row for `login --verify` and `login --no-verify` (hidden, replacement `--probe` or `--no-probe`, removal `1.0.0`), and a `removed` list holding the twelve tombstones with their replacement text, written without quotes around the replacement spelling. A `value_name` that clap leaves unset falls back to the upper-cased argument id. The description of the `on_invalid` field says `error` refuses at startup for simple values and otherwise when the variable is read. A test reads these from `schema_for("cli")` and no golden.
- **C-009** Removed rows and freed letters. A test fails when `--config` or `--log-level` becomes global (a freed short letter is not rebound). The deprecated-spelling sweep reads the `removed` rows, each with a positive control; the control for both old login spellings finds them in the probe module.
- **C-010** Generated texts. The generated environment page says an invalid public `OCX_*` value exits 78 and no longer says "Strict:" or "Lenient:"; the generated exit-codes intro links `../stability.md#release-line`; the command index intro says options before the command name apply to every command and those marked also work after it, and the seven global flags carry that mark.
- **C-011** Stability table. The generated command index holds `## Stability levels {#stability-levels}` with one row per experimental or internal command; the count equals the non-stable visible leaves of the table; the experimental summaries start with `(experimental)`; the index stays at 20 entries or fewer.
- **C-012** Policy page and glossary. `website/src/content/docs/stability.md` exists once, with the anchors `#release-line`, `#interfaces` and `#levels`, a sidebar entry, a row in the docs inventory and the roadmap line "Stable CLI semver" marked shipped; the glossary has one `stability level` row and no `experimental` variant.
- **C-013** Invalid log filter. Every command, static-bypass commands (`version`, `completion`, `self activate`, plugin dispatch) included, with an invalid directive in `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE` or `RUST_LOG` exits 78; stderr names the variable and never its value; the error is a typed `InvalidEnv` raised by `apply_env`, before the static bypass. A filter is refused when it is read: with an explicit `--log-level` the environment filter is not read and a bad one is not refused, and an empty or unset variable is ignored. `cli.json` labels `RUST_LOG` `on_invalid: error`, like the two `OCX_LOG_*` rows.
- **C-014** One environment check. `check_hardening_env` no longer exists and `apply_env` refuses every invalid strict value through `check_declared` alone; the unit tests that build index sources hold the environment lock, so a test that sets an invalid value cannot make a builder fail. The behaviour `check_hardening_env` had stays: `seam_an_invalid_strict_value_exits_78_naming_the_key_and_never_the_value` is the test that proves it, and it goes red when the `check_declared` call leaves `apply_env`.
- **C-015** Render marker. The render marker file is `render_marker.json` with exactly the keys `schema_version` (value 2), `toolchain_tree`, `scope`, `render_dir_name`, `previous_render_dir_name`, `fingerprint`, `generation`, `names`, `bin_fingerprint` and `link_fingerprint`. A host that holds an old `render_stamp.v2.json` has it ignored (it stays on disk, byte-identical), and the next render writes the new file; a marker written with the old keys at the new path reads as absent.
- **C-016** Index wire golden. `schema_for("index")` returns a schema for the index wire (root document, tag document, catalog, format config) that keeps the v0.6.8 wire keys and names the catalog expiry `expires_at`; the kind is golden-only; `contract.toml` classes the golden; the baseline and served-path sweeps count it; the crate-edge tables agree.
- **C-017** Semantic-row guard. A kept report key whose meaning or type changed needs a `semantic` or B-code ledger row; a `doc` row on `InstallEntry.identifier` makes the guard fail, and a `semantic` row makes it pass.
- **C-018** Waiver files. No empty waiver file remains under `crates/ocx_schema/contract/waivers/`, and a test fails when a waiver file holds no row.
- **C-019** Machine-interface page. The roots table says booleans and counts are always emitted and that an unset optional field of another kind is omitted; the Versions section links `../stability.md#release-line`.
- **C-020** CLI rules. The command and API rules state the global root flags with the reason `--config`, `--log-level` and `--global` stay root-only, the permanent tombstones, that `deprecated.rs` stays until 1.0.0, and the `--check` exit rule; the CLI rule states tombstones before plugin lookup, absolute `PATH` entries only, and the strict environment text; the help rule states the `(experimental)` prefix.
- **C-021** Sigstore endpoint that does not resolve. A `--fulcio-url`, `--rekor-url` or OIDC issuer URL, or the GitHub Actions OIDC token endpoint, whose host does not resolve fails with exit 75 and `error.retryable` true, slug `endpoint_unresolvable` (it moves from 69 to 75; the token endpoint moves from its pre-check refusal). A malformed URL or a refused address still exits 64; a refused address of the token endpoint keeps its pre-check refusal.
- **C-022** Environment labels. `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_{REGISTRY}_TYPE`, `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` are declared `on_invalid = Error`, and `cli.json` publishes `error` for each. The behaviour of the first three does not change. The seam test that sets every `error` row to an invalid value names its exemptions, each with a reason: the rows refused only when the variable is read are not driven through `status`.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A script runs `ocx package sign <single-manifest reference> --platform linux/amd64 --format json` and reads `error.detail`. | The detail is `target_not_an_image_index`. | A client that matches the old `target_not_an_index` finds no match: that is the announced break. |
| S-002 | A CI job runs `ocx package pull` against a registry that accepts the connection and resets it. | Exit 75 with `error.retryable` true, so a retry loop retries. | A refused certificate still exits 69 and is not retried. |
| S-003 | A CI job runs a pull, a sign or a verify through a proxy that answers 407 to CONNECT. | Exit 80 with `error.retryable` false, so the loop stops, on the registry, index, forge, Sigstore, OIDC and TUF clients alike. | A DNS failure on the registry host still exits 75. |
| S-004 | A user runs `ocx vendor --help`, then `ocx pull --help`. | The first opens with `(experimental)`; the second does not. | `ocx launcher exec --help` and `ocx shell state --help` have no prefix; both are internal. |
| S-005 | A user runs `ocx config upgrade --check` (then the plain command, then `ocx config update --check` and the plain `config update`) while the registry that holds the successor is unreachable. | All four exit 75 with an error document and no `status` key. | A signed-policy host with an unsigned successor exits 81; a blocked successor exits 82 after its report. |
| S-006 | A tool reads `cli.json` for `vendor`, `login` and the removed spellings. | `vendor` has `stability: experimental`; `login --verify` is hidden with a `deprecated` row; `removed` lists `run` with its replacement. | A tool that ignores unknown keys is unaffected: the fields are additions. |
| S-007 | A reader opens the command-line reference index. | A "Stability levels" table lists every experimental and internal command and links the policy page. | The page is dead-linked until the policy page lands; INT-2 checks both. |
| S-008 | A shell sets `OCX_LOG_LEVEL='[[bad'` and runs a command that starts logging, then `ocx version`. | Both exit 78; stderr names `OCX_LOG_LEVEL` and not the value. | An unset or empty variable is ignored and the command runs. |
| S-009 | A host that ran 0.6.8 starts this binary with `render_stamp.v2.json` on disk. | The old file is ignored and left untouched; the next render writes `render_marker.json`; no command fails. | A host that alternates binaries re-renders once per switch, fail-open. |
| S-010 | A reader of `machine-interface.md` looks for the rule on absent keys. | The page says booleans and counts are always emitted and other unset optional fields are omitted, and links the stability policy. | None. |
| S-011 | A signing job runs `ocx package sign --rekor-url https://<unresolvable host>` with a retry loop on 75. | Exit 75 with `error.retryable` true; the loop retries. | A malformed URL exits 64 and is not retried. |
| S-012 | A fleet host runs `ocx config update` while a named successor cannot be read. | The command exits with the code of the cause and an error document; the guide says that `config update` fails while a named successor cannot be read. | The background refresh on a command of that host logs, sets its throttle and does not fail the command. |

## Interface changes

Every change below breaks a released spelling on purpose, except the help prefix, the new
`cli.json` fields and the config upgrade rule. The changelog line of each is the commit subject.

::::interface-change[Error slugs renamed in the error document]{#ic-slug-rename surface=error-document kind=changed compat=breaking}
| Before | After |
|---|---|
| `target_not_an_index` | `target_not_an_image_index` |
| `index_root_not_found`, `index_root_digest_mismatch` | `root_document_not_found`, `root_document_digest_mismatch` |
| `no_host_leaf` | `no_host_platform_manifest` |
| `tlog_binding_mismatch` | `transparency_log_binding_mismatch` |

:::example[Signing a platform of a single manifest]{#ex-slug-rename mode=pseudo shape=cli}
```console
$ ocx package sign <single-manifest reference> --platform linux/amd64 --format json
before: {"error": {"kind": "usage", "detail": "target_not_an_index", "retryable": false}}
after:  {"error": {"kind": "usage", "detail": "target_not_an_image_index", "retryable": false}}
```
:::
::::

:::evidence[Sign on a bare manifest reports the new slug]{#ev-slug-rename level=black-box source=planned result=not-run covers=ic-slug-rename step=SX.2}
Test: test_sign_with_platform_against_a_bare_manifest_is_refused
Step SX.2 changes its assertion in `test/tests/test_sign.py`.
:::

::::interface-change[Exit codes of three transport faults]{#ic-exit-transport surface=exit-codes kind=changed compat=breaking}
| Fault | Before | After |
|---|---|---|
| Connection reset after it was established | 69, not retryable | 75, `retryable` true |
| Proxy answers 407 to CONNECT (registry, index, forge) | 75, `retryable` true | 80, `retryable` false |
| Proxy answers 407 to CONNECT (Sigstore, OIDC, TUF clients) | 75 or 69, by the site | 80, `retryable` false |
| Sigstore endpoint host does not resolve | 69, `retryable` false | 75, `retryable` true |

:::example[A proxy that refuses the tunnel]{#ex-exit-transport mode=pseudo shape=cli}
```console
$ HTTPS_PROXY=<proxy that answers 407> ocx pull cmake:3.28 --format json
before: exit 75, {"error": {"kind": "transient", "retryable": true}}
after:  exit 80, {"error": {"kind": "auth", "retryable": false}}
```
:::
::::

:::evidence[A reset connection exits 75]{#ev-exit-transport-reset level=black-box source=planned result=not-run covers=ic-exit-transport step=SX.3}
Test: test_a_registry_that_resets_the_connection_exits_75
Step SX.3 writes it in `test/tests/test_exit_codes.py`.
:::

:::evidence[A proxy 407 exits 80]{#ev-exit-transport-407 level=black-box source=planned result=not-run covers=ic-exit-transport step=SX.4}
Test: test_a_proxy_that_refuses_the_tunnel_exits_80
Step SX.4 writes it in `test/tests/test_proxy_registry.py`.
:::

:::evidence[A Sigstore endpoint that does not resolve exits 75]{#ev-exit-transport-dns level=contract source=planned result=not-run covers=ic-exit-transport step=SX.5}
Test: a_url_rejection_carrying_a_resolution_failure_classifies_as_temp_fail
Step SX.5 renames the existing test in `crates/ocx_cli/src/exit/ocx_oci.rs` and turns its assertions to 75.
:::

:::evidence[A proxy 407 on the Sigstore, OIDC and TUF clients exits 80]{#ev-exit-transport-sigstore-407 level=contract source=planned result=not-run covers=ic-exit-transport step=SX.6}
Test: a_proxy_407_on_a_sigstore_request_is_an_authentication_failure
Step SX.6 writes it in `crates/ocx_cli/src/exit/ocx_sign.rs`, with one case per site.
:::

::::interface-change[Experimental commands open their help with a prefix]{#ic-help-prefix surface=cli-help kind=changed compat=compatible}
| Command | Before | After |
|---|---|---|
| `vendor`, `export`, `import`, `package vendor`, `package export`, `package import` | about starts with the verb | about starts with `(experimental)` |

:::example[Help of an experimental command]{#ex-help-prefix mode=pseudo shape=cli}
```console
$ ocx vendor --help
(experimental) <the unchanged about sentence>
```
:::
::::

:::evidence[Prefix and table agree]{#ev-help-prefix level=contract source=planned result=not-run covers=ic-help-prefix step=CL.1}
Test: an_experimental_leaf_opens_its_help_with_the_prefix_and_no_other_leaf_does
Step CL.1 writes it in `crates/ocx_cli/tests/help_surface.rs`.
:::

::::interface-change[cli.json gains stability, aliases, value names, config keys and removed rows]{#ic-cli-json-fields surface=cli-json kind=added compat=compatible}
| Field | Where | Value |
|---|---|---|
| `stability` | command entry | `stable`, `experimental` or `internal` |
| `aliases` | command entry | visible aliases |
| `value_name` | argument entry | the value name shown in help |
| `config_key` | flag entry | the dotted config key it binds |
| `stability` | argument entry, environment variable entry | `stable` or `internal` |
| `removed` | document | one row per tombstone, with its replacement |

:::example[A command entry]{#ex-cli-json-fields mode=pseudo shape=code}
```json
{"path": ["vendor"], "stability": "experimental"}
```
:::
::::

:::evidence[A command entry carries its stability level]{#ev-cli-json-fields level=contract source=planned result=not-run covers=ic-cli-json-fields step=CL.8}
Test: a_command_entry_carries_its_stability_level_and_a_flag_its_config_key
Step CL.8 writes it in `crates/ocx_schema/tests/cli_fields.rs`.
:::

::::interface-change[config upgrade and config update fail by cause]{#ic-config-upgrade-cause surface=exit-codes kind=changed compat=breaking}
| Situation | Before | After |
|---|---|---|
| `config upgrade` (plain or `--check`): root read, no named successor can be read | status `unreadable`, exit 0 | exit of the cause (69, 75, 79, 80 or 65), error document, no status |
| `config update` (plain or `--check`): root read, no named successor can be read | successor status `unreadable`, exit 0 | exit of the cause, error document, no status |

The `config upgrade` report is new in 0.7.0, so no 0.6.8 reader sees its earlier behaviour. The successor object of the `config update` report is new after 0.6.8 as well (the 0.6.8 baseline holds no such node), so the gate asks for no ledger row and none is owed.

:::example[An unreachable successor]{#ex-config-upgrade-cause mode=pseudo shape=cli}
```console
$ ocx config upgrade --check --format json     # and the same for ocx config update --check
before: {"status": "unreadable"}   (exit 0)
after:  {"error": {"kind": "transient", "retryable": true}}   (exit 75)
```
:::
::::

:::evidence[Check and plain run fail alike]{#ev-config-upgrade-cause level=black-box source=planned result=not-run covers=ic-config-upgrade-cause step=CL.6}
Test: test_upgrade_check_unreachable_successor_fails_with_the_cause_like_the_plain_run
Step CL.6 writes it in `test/tests/test_config_upgrade.py`.
:::

:::evidence[config update fails by cause too]{#ev-config-update-cause level=black-box source=planned result=not-run covers=ic-config-upgrade-cause step=CL.6}
Test: test_update_with_an_unreachable_successor_fails_with_the_cause_in_both_modes
Step CL.6 writes it in `test/tests/test_config_upgrade.py`.
:::

:::evidence[The background refresh keeps throttling]{#ev-config-tick level=contract source=planned result=not-run covers=ic-config-upgrade-cause step=CL.4}
Test: the_tick_with_an_unreadable_successor_logs_throttles_and_reports_no_failure
Step CL.4 writes it in `crates/ocx_package_manager/src/tasks/config_chain.rs`.
:::

::::interface-change[An invalid log filter exits 78]{#ic-log-filter-78 surface=exit-codes kind=changed compat=breaking}
| Value | Before | After |
|---|---|---|
| `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE` or `RUST_LOG` with an invalid directive, on a command that starts logging | exit 1, empty stderr | exit 78, stderr names the variable |
| the same value on a static-bypass command (`version`, `completion`, `self activate`, plugin dispatch) | the value is ignored, exit 0 | exit 78, stderr names the variable |

:::example[A bad filter]{#ex-log-filter-78 mode=pseudo shape=cli}
```console
$ OCX_LOG_LEVEL='[[bad' ocx index list cmake
before: exit 1, stderr empty
after:  exit 78, stderr names OCX_LOG_LEVEL
```
:::
::::

:::evidence[A bad filter exits 78]{#ev-log-filter-78 level=black-box source=planned result=not-run covers=ic-log-filter-78 step=VAR.2}
Test: test_an_invalid_log_filter_exits_78
Step VAR.2 writes it in `test/tests/test_env_strict.py`, with one case for a command that logs and one for a static-bypass command.
:::

::::interface-change[Five more variables carry the label on_invalid = error]{#ic-env-labels surface=environment kind=changed compat=breaking}
| Variable | Before | After |
|---|---|---|
| `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_{REGISTRY}_TYPE`, `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE` | `on_invalid` is `default` in `cli.json` | `on_invalid` is `error` |

The behaviour of `OCX_MIRRORS`, `OCX_PATCHES` and `OCX_AUTH_{REGISTRY}_TYPE` does not change: the command that reads the variable exits 78. The change is breaking for the machine document only: a program that reads `on_invalid` from `cli.json` sees another value, so the commit subject carries `!` and the compatibility gate asks for one ledger row per variable.

:::example[A label in cli.json]{#ex-env-labels mode=pseudo shape=code}
```json
{"name": "OCX_MIRRORS", "on_invalid": "error"}
```
:::
::::

:::evidence[The five rows are labelled and the label description is exact]{#ev-env-labels level=contract source=planned result=not-run covers=ic-env-labels step=VAR.7}
Test: every_public_closed_grammar_row_refuses_invalid
Step VAR.7 changes `STAYS_DEFAULT` in `crates/ocx_env/src/vars/tests.rs`; CL.8 writes the description test in `crates/ocx_schema/src/cli.rs`.
:::

::::interface-change[Render marker file and keys]{#ic-render-marker surface=state-files kind=changed compat=compatible}
| File | Before | After |
|---|---|---|
| marker file | `render_stamp.v2.json` | `render_marker.json` |
| keys | `v`, `home`, `shell_dir`, `previous_shell_dir` | `schema_version`, `toolchain_tree`, `render_dir_name`, `previous_render_dir_name` |

An old file is never read: it stays on disk and the next render writes the new one.

:::example[An old marker on disk]{#ex-render-marker mode=pseudo shape=config}
```text
state/projects/<key>/render_stamp.v2.json   present, ignored, left byte-identical
state/projects/<key>/render_marker.json     written by the next render
```
:::
::::

:::evidence[An old marker is ignored and a new one written]{#ev-render-marker level=black-box source=planned result=not-run covers=ic-render-marker step=VAR.4}
Test: test_an_old_keyed_marker_is_ignored_and_the_next_render_writes_a_new_one
Step VAR.4 writes it in `test/tests/test_toolchain_render.py`.
:::

::::interface-change[Index wire schema kind]{#ic-index-wire surface=schema-golden kind=added compat=compatible}
| Kind | Served | Golden |
|---|---|---|
| `index` | no (golden-only, like `cli-schema`) | `crates/ocx_schema/tests/golden/index.json`, created at INT-2 |

:::example[The generator without a golden]{#ex-index-wire mode=pseudo shape=cli}
```console
$ cargo run -q -p ocx_schema -- index
<the schema of the index wire, with the v0.6.8 wire keys>
```
:::
::::

:::evidence[The index schema keeps the wire keys]{#ev-index-wire level=contract source=planned result=not-run covers=ic-index-wire step=CHK.1}
Test: index_schema_keeps_the_v0_6_8_wire_keys
Step CHK.1 writes it in `crates/ocx_schema/tests/index_wire.rs`.
:::

:::not-verified{#nv-1}
- No example above has run: every one is a sketch, and each named test is planned, not written. The steps write them.
- No explorer ran a build or a test; every "red today" reason and line anchor was read, not observed.
- The error kind words in the pseudo examples (`usage`, `auth`, `transient`) are sketches; the steps read the real kind from the classifier.
- Windows and macOS behaviour (the reset case, the render marker path) is proven by the pull request checks only.
- The exit of an unsigned successor under policy (81) and of an unreachable one (75) are the brief's expectation, not an observation.
- Whether a plain hang-up carries a reset-like io error in the chain is not established; SX.3 reads the chain first.
- The tunnel error text of a proxy 407 was read from the hyper-util 0.1.21 source, not observed in a run; SX.4 pins it with a test that names the version.
- Whether the compat gate asks for a ledger row for the moved slug `endpoint_unresolvable` and for the five label changes is the gate's verdict; INT-2 reads it.
- Whether each ledger row is `semantic` or `doc` is the gate's verdict; INT-2 reads it after regeneration.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| SX | C-001, C-002, C-003, C-021; S-001, S-002, S-003, S-011 | `website/src/content/docs/guides/self-hosted-sigstore.mdx`, `crates/ocx_package/src/error.rs`, `crates/ocx_package/src/libc_lint.rs`, `crates/ocx_package/src/publisher/publish_gate.rs`, `crates/ocx_package/src/publisher/copy.rs`, `crates/ocx_package_manager/src/error.rs`, `crates/ocx_package_manager/src/managed_config/publish.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_index/src/trust_error.rs`, `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_announce/src/announce/error.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_shell/src/ci/error.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_store/src/file_structure/error.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`, `crates/ocx_cli/src/exit/ocx_package_manager.rs`, `crates/ocx_cli/src/exit/ocx_shell.rs`, `crates/ocx_cli/src/exit/ocx_store.rs`, `crates/ocx_cli/src/exit/ocx_package.rs`, `crates/ocx_cli/src/error_document.rs`, `test/tests/test_index_signature.py`, `test/e2e/test_index_signature_public.py`, `test/tests/test_sign.py`, `test/tests/test_attest.py`, `test/tests/test_sign_platforms.py`, `test/tests/fixtures/cosign.py`, `test/tests/fixtures/cosign_matrix.py`, `.claude/artifacts/adr_exit_code_taxonomy.md`, `crates/ocx_oci/src/transport_policy.rs`, `crates/ocx_oci/src/client/native_transport.rs`, `crates/ocx_test_support/src/net.rs`, `crates/ocx_cli/src/exit/ocx_announce.rs`, `crates/ocx_index/src/error.rs`, `crates/ocx_announce/src/forge/error.rs`, `test/tests/test_exit_codes.py`, `crates/ocx_cli/src/exit/ocx_oci.rs`, `test/tests/test_proxy_registry.py`, `crates/ocx_oci/src/endpoint.rs`, `crates/ocx_sign/src/sign/rekor.rs`, `crates/ocx_sign/src/sign/fulcio.rs`, `crates/ocx_sign/src/sign/oidc_ambient_inline.rs`, `crates/ocx_sign/src/verify/pipeline.rs`, `crates/ocx_sign/src/verify/trust_root.rs` | 1 | — | | merged |
| CL | C-004, C-005, C-006, C-007, C-008, C-009, C-010, C-011, C-012; S-004, S-005, S-006, S-007, S-012 | `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/tests/help_surface.rs`, `crates/ocx_cli/src/command/which.rs`, `crates/ocx_cli/src/command/config.rs`, `crates/ocx_cli/src/command/self_group.rs`, `crates/ocx_cli/src/command/patch.rs`, `crates/ocx_cli/src/command/launcher.rs`, `crates/ocx_package_manager/src/tasks/config_chain.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `test/tests/test_config_upgrade.py`, `test/tests/test_config_v2_signing.py`, `website/src/content/docs/guides/move-to-config-v2.mdx`, `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/plan_interface_freeze_p1.md`, `.claude/artifacts/adr_patch_config_v2.md`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/tests/cli_fields.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `test/lint/test_deprecated_spellings.py`, `test/tests/test_login_deprecated_probe.py`, `crates/ocx_schema/src/docs.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`, `website/src/content/docs/stability.md`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/roadmap.md`, `website/tests/stability-policy.test.mjs`, `website/package.json`, `website/src/data/glossary.json`, `website/src/content/docs/reference/glossary.md` | 1 | — | | merged |
| VAR | C-013, C-014, C-015, C-022; S-008, S-009 | `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/tracing_init/log_settings.rs`, `test/tests/test_env_strict.py`, `crates/ocx_cli/src/app/seam.rs`, `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_package_manager/src/activation.rs`, `test/src/toolchain_fixtures.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_clean.py`, `test/tests/test_self_update.py`, `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`, `.claude/rules/subsystem-file-structure.md`, `.claude/rules/subsystem-package-manager.md`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/vars/tests.rs` | 1 | — | | merged |
| CHK | C-016, C-017, C-018 | `crates/ocx_index/Cargo.toml`, `crates/ocx_index/src/wire.rs`, `crates/ocx_schema/Cargo.toml`, `crates/ocx_schema/src/document.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/golden_schemas.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/tests/index_wire.rs`, `scripts/crate_map.toml`, `crates/ocx_test_support/tests/workspace_structure.rs`, `.claude/rules/arch-principles.md`, `crates/ocx_schema/contract/contract.toml`, `crates/ocx_schema/contract/KNOWN-MISSES.md`, `test/lint/test_contract_baseline.py`, `test/lint/test_schema_served_paths.py`, `.claude/rules/subsystem-interface-contract.md`, `crates/ocx_sdkgen/tests/compat_gate.rs`, `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F8.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`, `crates/ocx_schema/contract/waivers/F11.toml` | 1 | — | | pending |
| DOC | C-019, C-020; S-010 | `website/src/content/docs/reference/machine-interface.md`, `test/lint/test_machine_interface_page.py`, `.claude/rules/subsystem-cli-commands.md`, `.claude/rules/subsystem-cli-api.md`, `.claude/rules/subsystem-cli.md`, `.claude/rules/quality-cli-help.md` | 2 | CL | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves of phase 2
    accDescr: SX, CL, VAR and CHK run in wave 1, at most three at a time. DOC runs in wave 2 after CL. All meet at the integration step.
    subgraph W1["Wave 1, at most three chains at once"]
        SX[SX slug renames, exit classifications]
        CL[CL help, successor, cli.json]
        VAR[VAR log filter, labels, render marker]
        CHK[CHK index golden, semantic-row guard]
    end
    subgraph W2["Wave 2"]
        DOC[DOC machine-interface page, CLI rules]
    end
    INT[INT-2 regenerate, ledger, gate, review]
    CL --> DOC
    SX --> INT
    CL --> INT
    VAR --> INT
    CHK --> INT
    DOC --> INT
```

**Critical path:** CL (13 steps) then DOC (3 steps) is the longest dependent chain. SX has 6
steps, VAR 7 and CHK 4, so wave 1 ends when CL does and DOC is the only wave 2 work. Disk space,
not file overlap, limits the width to three chains.

**Shippable after wave:** 2. Each pipeline lands as one merge; the branch compiles after each
merge, and `contract_lint`, the compat gate, the golden tests and the lint tests that read a
golden stay red until INT-2 regenerates the generated files.

**Parallelization justification:** Five pipelines are file-disjoint, and the plan runs at most
three at once. Packages that share a file sit in one chain (see Key Decisions), so CL is long
rather than the plan being narrower; DOC waits for CL because D4 links a page CL creates and D8
states rules for what CL lands.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p2_steps.md`](./research_interface_freeze_p2_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change. Then
  write the change and see it pass. A doc-only step has a grep as its test: red before the edit,
  empty after.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off. The first cargo step of a worktree
  runs `task git:submodules` before it. Use the worktree's own target directory.
- A step whose test reads a generated file (`contract_lint`, `compat_gate`, a golden test, a lint
  test that reads `cli.json`) regenerates that file in its worktree, runs the test, and restores
  it with `git checkout -- <path>` before it commits (it deletes a golden that does not exist
  yet). No step commits a hub or generated file; the glossary page of CL.13 is the one
  exception, because its test compares it with its source.
- An acceptance command needs a binary built from the worktree (`cargo build -p ocx`); follow
  `.claude/rules/subsystem-tests.md` for how the suite finds it. Run a module with `-n 0`.
- A line number in a section is an anchor at `7508900e3`. Search for the named symbol when it
  moved.
- The generated step brief derives its `Test:` line from the first crate path. The test command
  in the step's Details replaces it.
- Every commit uses the subject the step gives. Add no `Co-Authored-By` trailer.
- A step that needs a file outside its pipeline's file set returns `infeasible`.
- `detail_rows_snapshot_matches_the_registry` is red by design from SX.1 until INT-2 regenerates
  `detail_rows.txt`. A step that changes the registry (SX.1) regenerates the file locally, shows the
  snapshot test green, and restores it with `git checkout -- crates/ocx_cli/src/exit/detail_rows.txt`
  before it commits. Every other SX step uses a narrower filter, named in its test command, that
  leaves the snapshot test out, and names the registry tests it keeps.

### Contract wave

Phases 0 and 1 were the contract wave: they landed `PackageIdentity`, the lints, the waiver areas,
the CLI stubs (`removed.rs`, `deprecated.rs`, `stability.rs`, `config_keys.rs`), exit code 88 and
the compat gate. This plan adds no stub and no contract test of its own: each pipeline writes its
tests inside its steps.

Phase 2 execution starts only after the phase 1 pull request checks are green (they are). Before
any worktree is cut, one `chore(plan):` commit on `hex/interface-freeze-0.7` holds this plan and
the step-brief file. A worktree cut from an earlier commit lacks every file a step reads first.

### Pipeline steps


#### SX: S1 and X-TRIAGE: error slug renames, two exit classifications

- [ ] **Step SX.1:** Rename the 24 error slugs where they are declared and in their unit tests
  - Files: `crates/ocx_package/src/error.rs`, `crates/ocx_package/src/libc_lint.rs`, `crates/ocx_package/src/publisher/publish_gate.rs`, `crates/ocx_package/src/publisher/copy.rs`, `crates/ocx_package_manager/src/error.rs`, `crates/ocx_package_manager/src/managed_config/publish.rs`, `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_index/src/trust_error.rs`, `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_announce/src/announce/error.rs`, `crates/ocx_project/src/error.rs`, `crates/ocx_shell/src/ci/error.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_store/src/file_structure/error.rs`, `crates/ocx_cli/src/exit.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`, `crates/ocx_cli/src/exit/ocx_package_manager.rs`, `crates/ocx_cli/src/exit/ocx_shell.rs`, `crates/ocx_cli/src/exit/ocx_store.rs`, `crates/ocx_cli/src/exit/ocx_package.rs`, `crates/ocx_cli/src/error_document.rs`
  - Covers: C-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "S1" step 1. Red first: add `renamed_detail_slugs_are_registered_under_the_new_name` beside `a_shared_slug_carries_one_description` in `crates/ocx_cli/src/exit.rs`, and flip the five existing slug assertions the brief lists; all are red because the 24 old slugs are registered. Then rename the slug at each declaring site. A merged row takes the surviving row's summary verbatim, and `ToolchainHomeNotAbsolute` takes the project-directory wording. The errors document stays at version 2. `detail_rows_snapshot_matches_the_registry` stays red until INT-2: regenerate `detail_rows.txt` locally to see it green, then `git checkout -- crates/ocx_cli/src/exit/detail_rows.txt`. Test command (it replaces the generated Test line): `cargo test -p ocx --lib exit:: error_document:: && cargo test -p ocx_index --lib catalog_verifier && cargo test -p ocx_package_manager --lib error`.
  - Commit subject: `feat(errors)!: rename 19 error slugs to the glossary names and merge five duplicate slugs into four`
- [ ] **Step SX.2:** Move the acceptance tests and the exit-code ADR rows to the new slugs
  - Files: `test/tests/test_index_signature.py`, `test/e2e/test_index_signature_public.py`, `test/tests/test_sign.py`, `test/tests/test_attest.py`, `test/tests/test_sign_platforms.py`, `test/tests/fixtures/cosign.py`, `test/tests/fixtures/cosign_matrix.py`, `.claude/artifacts/adr_exit_code_taxonomy.md`
  - Covers: C-001, S-001
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "S1" step 2. Build a fresh binary from SX.1 first. Red first: the existing assertions of `test_sign.py::test_sign_with_platform_against_a_bare_manifest_is_refused` (evidence `ev-slug-rename`), `test_attest.py`, `test_sign_platforms.py` and `test_index_signature.py` name the old slugs and fail against that binary. Change them to the new slugs; the line that asserts an old slug is absent from stdout takes the new slug too, or the check turns vacuous. `test/e2e/test_index_signature_public.py` is an owner-run lane: edit the literal and run nothing. The ledger rows of the brief's step 3 belong to INT-2. Test command (it replaces the generated Test line): `cd test && uv run pytest tests/test_sign.py tests/test_attest.py tests/test_sign_platforms.py tests/test_index_signature.py -n 0`.
  - Commit subject: `test: acceptance cases read the renamed error slugs`
- [ ] **Step SX.3:** Classify a connection that died after it was established as retryable (issue 276)
  - Files: `crates/ocx_oci/src/transport_policy.rs`, `crates/ocx_oci/src/client/native_transport.rs`, `crates/ocx_test_support/src/net.rs`, `crates/ocx_cli/src/exit/ocx_announce.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`, `crates/ocx_index/src/error.rs`, `crates/ocx_announce/src/forge/error.rs`, `test/tests/test_exit_codes.py`
  - Covers: C-002, S-002
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "X-TRIAGE" step 1. Red first: `a_connection_reset_after_connect_is_a_transient_registry_fault` and the second case for the push retry in `native_transport.rs`, with the new `serve_reset` helper in `ocx_test_support::net`; print the error chain first and pick the predicate from what it shows. Both a reset and a plain hang-up become transient (a plain hang-up after connect exits 75 too, issue 276), so rewrite the pinned "hang-up stays 69" tests at their sites: `hangup_after_connect` and the table that uses it in `crates/ocx_cli/src/exit/ocx_index.rs`, the `hang-up after connect` row of the table test in `transport_policy.rs`, and `hangup_after_connect_transport_failure_maps_to_unavailable` in `crates/ocx_cli/src/exit/ocx_announce.rs` (renamed `..._maps_to_temp_fail`), and the doc text the brief lists. Keep the refused certificate, the builder error and the redirect refusal at 69. Before the commit grep `crates/ocx_sign` tests for `serve_hangup`. Also write the black-box case `test_a_registry_that_resets_the_connection_exits_75` in `test/tests/test_exit_codes.py` (evidence `ev-exit-transport-reset`), with a raw socket server inside the test module. Test command (it replaces the generated Test line): `cargo test -p ocx_oci transport_policy && cargo test -p ocx_oci native_transport::tests::a_connection_reset && cargo test -p ocx exit::ocx_announce exit::ocx_index && cd test && uv run pytest tests/test_exit_codes.py -k reset -n 0` (the filters leave `detail_rows_snapshot_matches_the_registry` out; this step adds no slug).
  - Commit subject: `fix(exit)!: a connection reset after connect exits 75 instead of 69 so a retrying CI loop and the push retry both fire`
- [ ] **Step SX.4:** A proxy that refuses the tunnel with 407 is an authentication failure (issue 569)
  - Files: `crates/ocx_oci/src/transport_policy.rs`, `crates/ocx_oci/src/client/native_transport.rs`, `crates/ocx_announce/src/forge/error.rs`, `crates/ocx_index/src/error.rs`, `crates/ocx_cli/src/exit/ocx_oci.rs`, `crates/ocx_cli/src/exit/ocx_announce.rs`, `crates/ocx_cli/src/exit/ocx_index.rs`, `test/tests/test_proxy_registry.py`
  - Covers: C-003, S-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "X-TRIAGE" step 2. Red first: `a_proxy_407_is_neither_transient_nor_retryable_by_exit` in `transport_policy.rs` and `a_proxy_407_maps_to_authentication` in `native_transport.rs`. The index gets the new slug `index_proxy_auth_failed` (80). The tunnel error text is pinned in one helper, `is_proxy_auth_refusal`: its test `the_proxy_407_text_is_the_one_hyper_util_0_1_21_writes` names the library version the text was read from (hyper-util 0.1.21 in `Cargo.lock`, `ProxyAuthRequired` in its `tunnel.rs`) in its doc comment and in its failure message, so a bump that changes the text shows up there. The Sigstore sites only lose the transient reading in this step; SX.6 gives them the authentication row. Also write `test_a_proxy_that_refuses_the_tunnel_exits_80` in `test/tests/test_proxy_registry.py` (evidence `ev-exit-transport-407`), with a proxy that answers 407 to CONNECT built inside the test module. Test command (it replaces the generated Test line): `cargo test -p ocx_oci transport_policy::tests::a_proxy_407 native_transport::tests::a_proxy_407 && cargo test -p ocx_announce forge::error && cargo test -p ocx_index error && cargo test -p ocx exit::ocx_oci exit::ocx_announce exit::ocx_index a_shared_slug_carries_one_description every_exit_code_carries_at_least_three_distinct_detail_slugs && cd test && uv run pytest tests/test_proxy_registry.py -k 407 -n 0` (it leaves `detail_rows_snapshot_matches_the_registry` out: the new slug makes it red until INT-2, and the two registry tests it names hold the slug rules).
  - Commit subject: `fix(exit)!: a proxy that refuses the tunnel with 407 exits 80 instead of 75 so a retrying CI loop stops`
- [ ] **Step SX.5:** A Sigstore endpoint whose host does not resolve is retryable like a registry host (issue 569, R25)
  - Files: `crates/ocx_oci/src/endpoint.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_cli/src/exit/ocx_oci.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`, `website/src/content/docs/guides/self-hosted-sigstore.mdx`
  - Covers: C-021, S-011
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "X-TRIAGE" step 3. Red first: rename the test at `crates/ocx_cli/src/exit/ocx_oci.rs` to `a_url_rejection_carrying_a_resolution_failure_classifies_as_temp_fail` and turn its two `Unavailable` assertions into `TempFail` (evidence `ev-exit-transport-dns`); in `exit/ocx_sign.rs` rename `an_endpoint_url_that_does_not_resolve_maps_to_unavailable` to `..._maps_to_temp_fail` and expect `TempFail`. Both are red because `UrlRejectionKind::Unresolvable` is `Unavailable`. Then change the code in `endpoint.rs` to `TempFail`, keep the slug `endpoint_unresolvable`, and fix the doc comments in `sign/error.rs` and `verify/error.rs` that say "Exit 64, or 69 when the host does not resolve" to 75. The slug moves from code 69 to code 75, so the registry rules still hold (code 69 keeps well over three slugs); `detail_rows.txt`, `errors.json` and the SDK golden change at INT-2. The sentence that states the old code is in the guide `website/src/content/docs/guides/self-hosted-sigstore.mdx` ("An endpoint that does not resolve at all exits 69 (`Unavailable`). A rerun changes nothing until the host or the network is fixed."): rewrite it to say that such an endpoint exits 75 (`TempFail`), as an unresolvable registry host does, and that a rerun is the right move when the resolver was the cause. `explanation/signing.mdx` has no such sentence and is not edited. Test command (it replaces the generated Test line): `cargo test -p ocx exit::ocx_oci exit::ocx_sign a_shared_slug_carries_one_description every_exit_code_carries_at_least_three_distinct_detail_slugs && cargo test -p ocx_oci endpoint` (it leaves `detail_rows_snapshot_matches_the_registry` out).
  - Commit subject: `fix(exit)!: a Sigstore endpoint whose host does not resolve exits 75 instead of 69, as an unresolvable registry host already does`
- [ ] **Step SX.6:** A proxy that refuses the tunnel is an authentication failure on the Sigstore, OIDC and TUF clients too (R26)
  - Files: `crates/ocx_sign/src/sign/rekor.rs`, `crates/ocx_sign/src/sign/fulcio.rs`, `crates/ocx_sign/src/sign/oidc_ambient_inline.rs`, `crates/ocx_sign/src/verify/pipeline.rs`, `crates/ocx_sign/src/verify/trust_root.rs`, `crates/ocx_sign/src/sign/error.rs`, `crates/ocx_sign/src/verify/error.rs`, `crates/ocx_cli/src/exit/ocx_sign.rs`
  - Covers: C-003, S-003
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "X-TRIAGE" step 2, item 5. The helper `is_proxy_auth_refusal` of SX.4 is the only place that reads the tunnel text. Red first: `a_proxy_407_on_a_sigstore_request_is_an_authentication_failure` in `crates/ocx_cli/src/exit/ocx_sign.rs` (evidence `ev-exit-transport-sigstore-407`), one case per site: the two Rekor uploads, the Fulcio request, the OIDC identity-token request, the Rekor public-key request of the verify pipeline, and the TUF fetch in `trust_root.rs`; each builds the error the site returns for a request that failed with that text and expects 80. Red because each site maps the failure to a transport kind. Add one kind per family (`ProxyAuthRefused` in `sign/error.rs` and in `verify/error.rs`, classified `AuthError`, slug `sigstore_proxy_auth_failed`) and one arm before the existing transient arm at each site; code 80 has more than three slugs, so the three-slug rule holds. The TUF site reads the error chain through `tuf_fetch_failed`, which already walks `source()`. Test command (it replaces the generated Test line): `cargo test -p ocx exit::ocx_sign a_proxy_407 a_shared_slug_carries_one_description every_exit_code_carries_at_least_three_distinct_detail_slugs && cargo test -p ocx_sign a_proxy_407` (it leaves `detail_rows_snapshot_matches_the_registry` out).
  - Commit subject: `fix(exit)!: a proxy that refuses the tunnel with 407 exits 80 on the Sigstore, OIDC and TUF clients too`

#### CL: STAB-HELP, SUCC, CLI-JSON, D2, D1: stability levels, help text, config upgrade by cause, cli.json fields, generated texts, policy page

- [ ] **Step CL.1:** Fill the stability rows and label the six experimental commands
  - Files: `crates/ocx_cli/src/command/stability.rs`, `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/tests/help_surface.rs`
  - Covers: C-004, C-005, S-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "STAB-HELP" step 1. Red first: `the_levels_are_six_experimental_three_internal_rest_stable` in `stability.rs` (replacing `every_leaf_is_stable`), and in `crates/ocx_cli/tests/help_surface.rs` `an_experimental_leaf_opens_its_help_with_the_prefix_and_no_other_leaf_does` (evidence `ev-help-prefix`), which reads the rendered help and the leaf table and fails in both directions. The three internal leaves are `Leaf::LauncherExec`, `Leaf::LauncherShim` and `Leaf::ShellState` (`crates/ocx_cli/src/command/leaf.rs`). Prefix the about and the long about of the six experimental leaves; internal leaves get no prefix. Add no help link to `reference/command-line/#stability-levels`. Test command (it replaces the generated Test line): `cargo test -p ocx --lib command::stability && cargo test -p ocx --test help_surface`.
  - Commit subject: `feat(cli): vendor, export, import and their package forms are labelled experimental in help, and the launcher and shell state commands internal`
- [ ] **Step CL.2:** Sweep stale key and status words out of command.rs, package.rs and the package which doc
  - Files: `crates/ocx_cli/src/command.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/src/command/which.rs`
  - Covers: C-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "STAB-HELP" step 2. Red first: the table test `help_names_no_retired_report_word` in `command.rs` with the rows of this step; each retired token is present at the brief's anchors. Then rewrite each sentence to the current key or status. Test command (it replaces the generated Test line): `cargo test -p ocx --lib command::tests::help_names_no_retired_report_word`.
  - Commit subject: `docs(cli): help for clean, about, status, package attest, import, push, sbom, verify and which names the current report keys and statuses`
- [ ] **Step CL.3:** Sweep config.rs, self_group.rs, patch.rs and the hidden launcher doc
  - Files: `crates/ocx_cli/src/command/config.rs`, `crates/ocx_cli/src/command/self_group.rs`, `crates/ocx_cli/src/command/patch.rs`, `crates/ocx_cli/src/command/launcher.rs`, `crates/ocx_cli/src/command.rs`
  - Covers: C-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "STAB-HELP" step 3. Add the rows of this step to `help_names_no_retired_report_word` and see them red, then rewrite the sentences. The `unreadable` sentences of `config upgrade` and `config update` are SUCC's (CL.5), not this step's. Test command (it replaces the generated Test line): `cargo test -p ocx --lib command::tests::help_names_no_retired_report_word`.
  - Commit subject: `docs(cli): help for config setup, config test, self setup, patch sync and patch why names the current report keys and statuses`
- [ ] **Step CL.4:** Carry the typed cause of an unreadable successor out of the offer
  - Files: `crates/ocx_package_manager/src/tasks/config_chain.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/command/config_upgrade.rs`
  - Covers: C-007
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "SUCC" step 1. Red first: `an_unreadable_successor_carries_the_cause_of_its_first_failed_candidate` in `config_chain.rs`; it is red because `Unreadable` has no cause field. The cause of the first failed candidate in list order is kept. The two readers of the variant gain `..` here; CL.5 turns them into errors. The exit classifier walks `source()` (`classify_error` in `crates/ocx_cli/src/exit.rs`) and classifies the first registered error it finds, so the wrapper needs no registry row as long as its `source()` returns the inner error: build it that way. If a row in `crates/ocx_cli/src/exit/ocx_package_manager.rs` still turns out to be needed, do not return `infeasible` and do not edit that file: finish the step, state the missing row in the return note, and the orchestrator adds a depends-on entry on SX.1 before CL.5 starts. Also pin the background refresh with `the_tick_with_an_unreadable_successor_logs_throttles_and_reports_no_failure` in `config_chain.rs` (evidence `ev-config-tick`): it drives `tick_chain` (`crates/ocx_package_manager/src/tasks/managed_config.rs`) over a root whose successor cannot be read and asserts the tick reports no failure and sets its throttle. The conversion into an error lives in the commands, so the tick stays green; show the test red once by returning the cause from the Apply branch of the tick, then restore it. If the typed cause needs a registry row in `crates/ocx_cli/src/exit/ocx_package_manager.rs` (SX owns the file), return `infeasible` for that one edit: INT-2 item 1 makes it. Test command (it replaces the generated Test line): `cargo test -p ocx_package_manager config_chain`.
  - Commit subject: `refactor(config): an unreadable successor offer carries the typed cause of its first failed candidate`
- [ ] **Step CL.5:** Fail config upgrade and config update by cause when no named successor can be read
  - Files: `crates/ocx_cli/src/command/config_upgrade.rs`, `crates/ocx_cli/src/api/data/config_upgrade.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/api/data/config_update.rs`, `crates/ocx_cli/src/command/config.rs`
  - Covers: C-007, S-005, S-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "SUCC" step 2. Red first, in two groups. `config upgrade`: `an_unreadable_successor_fails_by_cause_in_both_modes` in `config_upgrade.rs`: `check_report` and `move_report` return an error classified 79 and 75 for the two causes of the brief. `config update`: `an_unreadable_successor_fails_config_update_by_cause_in_both_modes` in `config_update.rs`, which drives `successor_out` (plain run) and `execute_check` (the `--check` run) with the same offer and expects the same classes. Remove `unreadable` from `ConfigUpgradeStatus` and from `SuccessorStatus` of `config update` (and its `successor_notice` arm and the doc comments of `SuccessorOut`), rewrite the `config.rs` help sentences of both commands and the code comments that state the old rule, and make sure the error reaches the classifier through `source()`. Order of evaluation in `config update`: the layer error (`refresh_chain`, `check_chain`) is decided first, as it is today; the successor is evaluated after it, and when several candidates failed the first in list order decides the exit code. Do not move the refresh: the step reads whether `refresh_chain` has published the chain when the offer fails, and records the answer in the test name or a doc comment. The background refresh is not touched. Regenerate `reports.json` locally only if a test reads it, then restore it. Test command (it replaces the generated Test line): `cargo test -p ocx config_upgrade config_update`.
  - Commit subject: `fix(config)!: config upgrade and config update fail with the exit code of the cause when no named successor can be read`
- [ ] **Step CL.6:** Move the acceptance cases, the guide and the records to the new rule, for both commands
  - Files: `test/tests/test_config_upgrade.py`, `test/tests/test_config_v2_signing.py`, `website/src/content/docs/guides/move-to-config-v2.mdx`, `.claude/artifacts/adr_interface_freeze.md`, `.claude/artifacts/plan_interface_freeze_p1.md`, `.claude/artifacts/adr_patch_config_v2.md`
  - Covers: C-007, S-005
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "SUCC" step 3. Build a fresh binary from CL.5 first. Red first: `test_upgrade_check_unreachable_successor_fails_with_the_cause_like_the_plain_run` in `test_config_upgrade.py` (evidence `ev-config-upgrade-cause`): both modes exit 75 with equal detail and no status key. Add `test_update_with_an_unreachable_successor_fails_with_the_cause_in_both_modes` for `config update` and `config update --check` (evidence `ev-config-update-cause`). Flip the cases that pin `unreadable` at exit 0 (the unsigned-successor case of `test_config_v2_signing.py` expects 81; `test_upgrade_check_unreachable_successor_is_unreadable_but_unreachable_root_exits_75` in `test_config_upgrade.py` is renamed). Rewrite the guide's exit row and status table and add one sentence to the guide: while a named successor cannot be read, `config update` fails. Update the ADR check rule (the rulings paragraph R24 to R27 already stands; make the check-rule paragraph agree with it) and the status lists of `adr_patch_config_v2.md`; the closed phase 1 plan gets one dated amendment line under R18, not a rewrite. The parent plan row belongs to INT-2. Test command (it replaces the generated Test line): `cd test && uv run pytest tests/test_config_upgrade.py tests/test_config_v2_signing.py -n 0`.
  - Commit subject: `test: config upgrade and config update acceptance cases and the move guide state that an unreadable successor fails by cause`
- [ ] **Step CL.7:** Publish the login deprecation window, value names and command aliases
  - Files: `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/tests/cli_fields.rs`
  - Covers: C-008
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "CLI-JSON" step 1. Red first: `every_renamed_flag_exports_its_window`, `every_value_taking_argument_exports_a_value_name` and `visible_aliases_reach_the_export` in `cli.rs` (the last two fail to compile until the fields exist), plus the new dedicated file `crates/ocx_schema/tests/cli_fields.rs` with `an_argument_that_takes_a_value_names_it_and_a_command_lists_its_aliases`, which reads `schema_for("cli")` and no golden. A `value_name` that clap leaves unset falls back to the upper-cased argument id. The new test file needs a Bazel target and a map row; INT-2 item 6 adds both (see "Bazel test targets" above). Test command (it replaces the generated Test line): `cargo test -p ocx_schema --lib cli:: && cargo test -p ocx_schema --test cli_fields`.
  - Commit subject: `feat(cli): cli.json publishes the login deprecation window, every value name and the command aliases`
- [ ] **Step CL.8:** Publish stability levels, flag config keys and the removed spellings
  - Files: `crates/ocx_schema/src/cli.rs`, `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_schema/tests/cli_fields.rs`
  - Covers: C-008, C-009, S-006
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "CLI-JSON" step 2. Red first: `removed_rows_reach_the_export`, `a_freed_short_letter_is_not_rebound` (show it red by making `--config` global), `every_config_key_names_a_documented_key_and_a_live_flag` and `stability_follows_the_leaf_table_then_hidden` in `cli.rs`, and in `cli_fields.rs` `a_command_entry_carries_its_stability_level_and_a_flag_its_config_key` (evidence `ev-cli-json-fields`). The stability assertions need the rows of CL.1 and expect `launcher exec`, `launcher shim` and `shell state` internal. The config key rows of this step (C-008 names the rows the fix passes added) are `--blob-dir`, `--blob-cache-dir`, `--records-dir`, `--records-name`, `--hook`, `--no-hook`, `--completion`, `--no-completion`, `--no-modify-path` and the one more the brief names; read the brief's list and fill `CONFIG_KEYS` with exactly those. The `replacement` of a `removed` row is published without quotes (`exec`, not `'exec'`): strip the quotes of the tombstone text in the export and assert it. Add `the_on_invalid_description_says_when_a_refusal_happens` in `cli.rs`: the `on_invalid` field description reads that `error` refuses at startup for simple values and otherwise when the variable is read (the doc comment of `EnvSpec.on_invalid`, evidence `ev-env-labels`). Test command (it replaces the generated Test line): `cargo test -p ocx_schema --lib cli:: && cargo test -p ocx_schema --test cli_fields`.
  - Commit subject: `feat(cli): cli.json publishes stability levels, config keys of flags and the removed spellings`
- [ ] **Step CL.9:** The deprecated-spelling sweep reads the removed rows
  - Files: `test/lint/test_deprecated_spellings.py`, `test/tests/test_login_deprecated_probe.py`
  - Covers: C-009
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "CLI-JSON" step 3. Red first: `test_the_removed_rows_are_swept_and_each_has_a_control` against the committed `cli.json`, which has no `removed` key; then regenerate `cli.json` locally (`cargo run -q -p ocx_schema -- cli > crates/ocx_schema/tests/golden/cli.json`) and see the login control red until the probe module renders one argv line per old spelling. Restore the golden with `git checkout -- crates/ocx_schema/tests/golden/cli.json` before the commit. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_deprecated_spellings.py tests/test_login_deprecated_probe.py -n 0`.
  - Commit subject: `test: the deprecated-spelling sweep reads the removed spellings of cli.json`
- [ ] **Step CL.10:** Fix the three stale generated texts and mark which root flags also work after the command
  - Files: `crates/ocx_schema/src/docs.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`
  - Covers: C-010
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D2" step 1. Red first: `generated_texts_state_the_frozen_behaviour` in `tests/docs.rs`; it is red because the old texts remain and `FlagEntry.global` does not exist. The generated pages are not committed here: INT-2 regenerates them. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test docs generated_texts_state_the_frozen_behaviour`.
  - Commit subject: `docs: the command-line index, the truthy-values note and the exit-codes intro match the frozen behaviour`
- [ ] **Step CL.11:** Add the stability level to the docs model and the stability-levels index entry
  - Files: `crates/ocx_schema/src/docs.rs`, `crates/ocx_schema/src/docs/read.rs`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`
  - Covers: C-011, S-007
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D2" step 2. Red first: `experimental_commands_carry_the_prefix_and_the_index_lists_them`; it is red because the model has no stability field and every leaf is stable until CL.1. The model field is a `String` taken from `Leaf::stability().as_str()`. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test docs experimental_commands_carry_the_prefix_and_the_index_lists_them`.
  - Commit subject: `docs: the command-line reference lists every experimental and internal command in a stability table`
- [ ] **Step CL.12:** Add the stability policy page with its sidebar entry, inventory row and roadmap status
  - Files: `website/src/content/docs/stability.md`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/roadmap.md`, `website/tests/stability-policy.test.mjs`, `website/package.json`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D1" step 1. Red first: `website/tests/stability-policy.test.mjs`, which asserts the only `stability.md`, its three patterns, the sidebar entry and the inventory row; add the file to the `test` script of `website/package.json`. The page states that the 0.7.0 tombstones stay until 1.0. The page links `reference/command-line/#stability-levels`, which exists after CL.11. Test command (it replaces the generated Test line): `cd website && ocx exec -- node --test tests/stability-policy.test.mjs tests/cluster-set.test.mjs tests/product-name.test.mjs`.
  - Commit subject: `docs(stability): publish the 0.7.0 stability policy page and mark stable CLI semver shipped`
- [ ] **Step CL.13:** Add the stability level glossary row
  - Files: `website/src/data/glossary.json`, `website/src/content/docs/reference/glossary.md`, `website/tests/stability-policy.test.mjs`
  - Covers: C-012
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D1" step 2. Red first: the glossary case of `stability-policy.test.mjs` (one `stability-level` row, no `experimental` variant). Regenerate `reference/glossary.md` with `task website:glossary:generate`; this pair is the one generated page that commits with its step. Test command (it replaces the generated Test line): `cd website && ocx exec -- node --test tests/glossary.test.mjs tests/stability-policy.test.mjs`.
  - Commit subject: `docs(glossary): add the stability level term`

#### VAR: TEST-ISO, ENV-CLEANUP, WS2: environment lock in tests, log filter exit 78, render marker file

- [ ] **Step VAR.1:** Make the index-source test builders hold the environment lock
  - Files: `crates/ocx_cli/src/app/context.rs`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "TEST-ISO" step 1. Red first: `building_index_sources_waits_for_the_environment_lock`; a setter thread holds the lock with an invalid `OCX_ALLOW_YANKED`, and the builder must not answer within 200 ms. The lock goes into the helpers (about nine edits), and the doc sentence on each helper says no caller may hold the lock. Then run the whole `context` test module once. Test command (it replaces the generated Test line): `cargo test -p ocx --lib app::context::tests`.
  - Commit subject: `test(cli): hold the environment lock in the tests that build index sources`
- [ ] **Step VAR.2:** Map an invalid log filter to InvalidEnv so it exits 78 with the variable on stderr
  - Files: `crates/ocx_cli/src/tracing_init/log_settings.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/context_options.rs`, `test/tests/test_env_strict.py`
  - Covers: C-013, S-008
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "ENV-CLEANUP" step 1. Red first: `an_invalid_directive_in_the_log_env_is_an_invalid_env_naming_the_key` in `log_settings.rs`, and `test_an_invalid_log_filter_exits_78` in `test/tests/test_env_strict.py` (evidence `ev-log-filter-78`) with two cases: a command that logs, and a static-bypass command (`version`). The refusal is a `LogSettings::check_env` beside `ocx_config::update::check_env`, called from `apply_env` in `context_options.rs`, which runs before the static bypass, so static-bypass commands exit 78 too (the old `.ok()` callers in `app.rs` and `plugin_dispatch.rs` keep working because the check has refused first). `LogSettings` installs a level-only fallback subscriber before it returns the error, so stderr is not empty. Before the commit run `git show v0.6.8:crates/ocx_cli/src/tracing_init/log_settings.rs` and `git show v0.6.8:crates/ocx_cli/src/app.rs`: the commit subject keeps `!` only if a v0.6.8 binary did not already exit 78 for an invalid log filter; state in the commit body what was found. Planned finding (read, not run): v0.6.8 returned the filter error as a boxed error from `build_env_filter`, which exits 1, and swallowed it with `.ok()` for static-bypass commands, so `!` stays. Do not change any declaration label in this step (VAR.7 does). Test command (it replaces the generated Test line): `cargo test -p ocx tracing_init::log_settings && cd test && uv run pytest tests/test_env_strict.py -n 0`.
  - Commit subject: `fix(cli)!: an invalid OCX_LOG_LEVEL, OCX_LOG_CONSOLE or RUST_LOG filter exits 78 and names the variable`
- [ ] **Step VAR.3:** Delete check_hardening_env and the prose that names it
  - Files: `crates/ocx_cli/src/app/context.rs`, `crates/ocx_cli/src/app/seam.rs`
  - Covers: C-014
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "ENV-CLEANUP" step 2. No new test: this is a deletion of code `check_declared` already covers, and the existing test that proves the behaviour stays is `seam_an_invalid_strict_value_exits_78_naming_the_key_and_never_the_value` in `crates/ocx_cli/src/app/seam.rs`, which sets every `error` row to an invalid value and expects 78 from `status`. The mutation that turns it red is removing the `ocx_env::check_declared()?` call from `ContextOptions::apply_env`; run it once with that call removed, see it red, restore the call. The two unit tests of `check_hardening_env` in `context.rs` are deleted with the function. Test command (it replaces the generated Test line): `cargo test -p ocx --lib app::context::tests && cargo test -p ocx --lib app::seam`.
  - Commit subject: `chore(cli): drop check_hardening_env, apply_env refuses every invalid strict value`
- [ ] **Step VAR.4:** Rename the render marker file and its keys, with the tests that read them
  - Files: `crates/ocx_store/src/file_structure/state_store.rs`, `crates/ocx_package_manager/src/tasks/render_toolchain.rs`, `crates/ocx_package_manager/src/activation.rs`, `test/src/toolchain_fixtures.py`, `test/tests/test_toolchain_render.py`, `test/tests/test_toolchain_activate.py`, `test/tests/test_clean.py`, `test/tests/test_self_update.py`
  - Covers: C-015, S-009
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "WS2" step 1. Red first: `a_v2_stamp_serialises_exactly_the_ruled_key_set` and `a_marker_written_with_the_old_keys_at_the_new_path_reads_as_absent` in `state_store.rs`, and `test_an_old_keyed_marker_is_ignored_and_the_next_render_writes_a_new_one` in `test_toolchain_render.py` (evidence `ev-render-marker`), which seeds the old file and asserts it stays byte-identical. Rust and Python key reads ship in one commit. Run the four Python modules whole once before the commit. Test command (it replaces the generated Test line): `cargo test -p ocx_store state_store:: && cargo test -p ocx_package_manager render_toolchain::a_render_touches_nothing activation::v2_stamp && cd test && uv run pytest tests/test_toolchain_render.py tests/test_clean.py tests/test_toolchain_activate.py tests/test_self_update.py -n 0`.
  - Commit subject: `refactor(state): the render marker file is render_marker.json with schema_version, toolchain_tree, render_dir_name and previous_render_dir_name keys`
- [ ] **Step VAR.5:** Name the new file in the explanation pages
  - Files: `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`
  - Covers: C-015
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "WS2" step 2. The check is a grep: `rg -n 'render_stamp\.v2' website/src/content/docs` finds two pages before the edit and nothing after. Test command (it replaces the generated Test line): `rg -n 'render_stamp\.v2' website/src/content/docs; cd website && ocx exec -- node --test tests/glossary.test.mjs`.
  - Commit subject: `docs: the render marker pages name render_marker.json`
- [ ] **Step VAR.6:** Bring the rule files to the new names
  - Files: `.claude/rules/subsystem-file-structure.md`, `.claude/rules/subsystem-package-manager.md`
  - Covers: C-015
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "WS2" step 3. The check is a grep for `render_stamp.v2`, `shell_dir` and `previous_shell_dir` in `.claude/rules`, found today and absent after. Test command (it replaces the generated Test line): `task claude:tests`.
  - Commit subject: `chore: the file-structure and package-manager rules name the render marker file and its keys`
- [ ] **Step VAR.7:** Label OCX_MIRRORS, OCX_PATCHES, OCX_AUTH_<REGISTRY>_TYPE, OCX_LOG_LEVEL and OCX_LOG_CONSOLE on_invalid = error (R28)
  - Files: `crates/ocx_env/src/vars.rs`, `crates/ocx_env/src/lib.rs`, `crates/ocx_env/src/vars/tests.rs`, `crates/ocx_cli/src/app/seam.rs`
  - Covers: C-022
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "ENV-CLEANUP" (the flip the brief shows as unsafe is made safe here by the exemption list below). Red first: in `crates/ocx_env/src/vars/tests.rs` replace `STAYS_DEFAULT` (it names `OCX_LOG_LEVEL`, `OCX_LOG_CONSOLE`, `OCX_MIRRORS`, `OCX_PATCHES` and asserts `Default`) with a list of the five labelled rows (the four plus `OCX_AUTH_{REGISTRY}_TYPE`, found by `var.name`) that asserts `Error`; red because the declarations carry no token. Then add `, on_invalid = Error` to the five declarations (the log variables are `String` rows, the first three are `Json` and a pattern `Choice`). `check_declared` skips string and JSON rows and patterns, so the flip is a label only; the behaviour of the first three does not change. Edit the doc comments of `OnInvalid` in `crates/ocx_env/src/lib.rs`: `Error` refuses at startup for simple values and otherwise when the variable is read. In `seam.rs` the seam test would now drive five more rows: give the two log rows their own invalid value (`[[bad`, refused by `check_env` of VAR.2) and exempt three rows by name, each with a reason in the test: `OCX_MIRRORS` (refused by `MirrorConfigError` when the mirror table is read), `OCX_PATCHES` (refused by `PatchConfigError`, and swallowed when a config tier decides the patch setup, the recorded exception) and `OCX_AUTH_{REGISTRY}_TYPE` (a name pattern with no concrete key; refused by `AuthError::InvalidType` when a registry credential is read). An exemption list is an explicit constant; the test asserts every name on it is still an `error` row, so a stale entry fails. INT-2 pastes the five ledger rows (G14) the gate asks for. Test command (it replaces the generated Test line): `cargo test -p ocx_env vars && cargo test -p ocx --lib app::seam`.
  - Commit subject: `feat(env)!: OCX_MIRRORS, OCX_PATCHES, OCX_AUTH_<REGISTRY>_TYPE, OCX_LOG_LEVEL and OCX_LOG_CONSOLE are labelled on_invalid error in cli.json`

#### CHK: IDX-GOLDEN and REPORT-INT: the index wire golden, the semantic-row guard

- [ ] **Step CHK.1:** Derive JsonSchema on the index wire and add the index kind
  - Files: `crates/ocx_index/Cargo.toml`, `crates/ocx_index/src/wire.rs`, `crates/ocx_schema/Cargo.toml`, `crates/ocx_schema/src/document.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/golden_schemas.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_schema/tests/index_wire.rs`, `scripts/crate_map.toml`, `crates/ocx_test_support/tests/workspace_structure.rs`, `.claude/rules/arch-principles.md`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "IDX-GOLDEN" step 1. The generator is proven without the committed golden: write `index_schema_keeps_the_v0_6_8_wire_keys` in the new `crates/ocx_schema/tests/index_wire.rs` (evidence `ev-index-wire`) and the `schema_outputs.rs` row first; both are red because `schema_for("index")` is `None`. The row in `golden_schemas.rs` reads `tests/golden/index.json`, which INT-2 creates, so it is red on the pipeline head; generate the file locally to see it green and delete it before the commit. The four crate-edge tables (the two `Cargo.toml`, `crate_map.toml`, `ADR_MAP`, `arch-principles.md`) must agree. Restore `Cargo.lock` with `git checkout -- Cargo.lock`. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test index_wire --test schema_outputs && cargo test -p ocx_test_support --test workspace_structure crate_map`.
  - Commit subject: `feat(schema): the index wire gets a JSON Schema golden, so the tag baselines it`
- [ ] **Step CHK.2:** Classify the index golden and fix the sweeps that read the golden directory
  - Files: `crates/ocx_schema/contract/contract.toml`, `crates/ocx_schema/contract/KNOWN-MISSES.md`, `test/lint/test_contract_baseline.py`, `test/lint/test_schema_served_paths.py`, `.claude/rules/subsystem-interface-contract.md`
  - Covers: C-016
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "IDX-GOLDEN" step 2. Generate `index.json` locally first. Red first: `test_every_golden_has_a_class_row` in `test_contract_baseline.py` and the served-path count in `test_schema_served_paths.py`; then add the class row and fix the sweeps. Delete the generated golden before the commit. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_contract_baseline.py lint/test_schema_served_paths.py -q -p no:cacheprovider`.
  - Commit subject: `chore(contract): classify the index wire golden and state it in the known misses`
- [ ] **Step CHK.3:** Guard that a kept report key with another meaning or type carries a semantic or B-code row
  - Files: `crates/ocx_sdkgen/tests/compat_gate.rs`
  - Covers: C-017
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "REPORT-INT" step 1. Red first: `a_kept_name_with_another_meaning_needs_a_semantic_row`; the helper does not exist, then the planted fixtures show it red (a `doc` row on `InstallEntry.identifier`) and green (a `semantic` row). The guard reads a hand-kept list of kept-name pointers. Whether it holds on the live goldens is INT-2's check. Test command (it replaces the generated Test line): `cargo test -p ocx_sdkgen --test compat_gate a_kept_name`.
  - Commit subject: `test(contract): a kept report key with another meaning or type needs a semantic or B-code ledger row`
- [ ] **Step CHK.4:** Delete the empty waiver files
  - Files: `crates/ocx_sdkgen/tests/contract_lint.rs`, `crates/ocx_schema/contract/waivers/F1.toml`, `crates/ocx_schema/contract/waivers/F2.toml`, `crates/ocx_schema/contract/waivers/F3.toml`, `crates/ocx_schema/contract/waivers/F4.toml`, `crates/ocx_schema/contract/waivers/F5.toml`, `crates/ocx_schema/contract/waivers/F6.toml`, `crates/ocx_schema/contract/waivers/F7.toml`, `crates/ocx_schema/contract/waivers/F8.toml`, `crates/ocx_schema/contract/waivers/F9.toml`, `crates/ocx_schema/contract/waivers/F10a.toml`, `crates/ocx_schema/contract/waivers/F10b.toml`, `crates/ocx_schema/contract/waivers/F11.toml`
  - Covers: C-018
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "REPORT-INT" step 2. Red first: `a_waiver_file_holds_at_least_one_row` in `contract_lint.rs`; the 12 files are `waiver = []` today. Then delete the files with `git rm`. Test command (it replaces the generated Test line): `cargo test -p ocx_sdkgen --test contract_lint a_waiver_file`.
  - Commit subject: `chore(contract): delete the twelve empty waiver files`

#### DOC: D4 and D8: the machine-interface page and the CLI rules

- [ ] **Step DOC.1:** State that booleans and counts are always emitted and link the stability policy
  - Files: `website/src/content/docs/reference/machine-interface.md`, `test/lint/test_machine_interface_page.py`
  - Covers: C-019, S-010
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D4" step 1. Red first: the two functions of the new `test/lint/test_machine_interface_page.py`; the page has no such row and no stability link. The target page exists since CL.12. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_machine_interface_page.py lint/test_schema_served_paths.py::test_machine_interface_page_links_equal_id_paths lint/test_docs_quality_gate.py::test_the_docs_tree_holds_no_finding -q`.
  - Commit subject: `docs(machine-interface): booleans and counts are always emitted and the page links the stability policy`
- [ ] **Step DOC.2:** State the root flags, tombstones, deprecated.rs life and the check rule in the command and API rules
  - Files: `.claude/rules/subsystem-cli-commands.md`, `.claude/rules/subsystem-cli-api.md`
  - Covers: C-020
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D8" step 1. The check is a grep: `plain usage errors` and `deleted whole when it closes` are found in `subsystem-cli-commands.md` today and absent after; `ARGS-EVO-05` appears. The `unreadable` rule text states what CL.5 landed. Test command (it replaces the generated Test line): `task claude:tests`.
  - Commit subject: `chore: the CLI command and API rules state the global root flags, tombstones, the life of deprecated.rs and the --check exit rule`
- [ ] **Step DOC.3:** State plugin dispatch order, strict env text and the help prefixes in the CLI and help rules
  - Files: `.claude/rules/subsystem-cli.md`, `.claude/rules/quality-cli-help.md`
  - Covers: C-020
  - Details: Read `.claude/artifacts/research_interface_freeze_p2_steps.md`: its "Orchestrator corrections", then section "D8" step 2. The check is a grep: `lenient` is found in `subsystem-cli.md` today and absent after; `(experimental)` appears in `quality-cli-help.md`. The help rule says only an experimental leaf takes the prefix and an internal leaf is labelled in `cli.json`. Test command (it replaces the generated Test line): `task claude:tests`.
  - Commit subject: `chore: the CLI rules state tombstones before plugin lookup, absolute PATH entries, strict env text and the help prefixes`

### Integration and review

- [ ] SX, CL, VAR and CHK merged in that order, then DOC once CL is merged. The expected textual
  conflicts are in files a brief names as shared between pipelines; none is expected, because
  the file sets are disjoint.
- [ ] INT-2, as one commit per item group below, in this order:
  1. Reader edits and reversed pins in files no pipeline owned. Grep the 24 old slugs, the word
     `unreadable` for `config upgrade` and `config update`, `render_stamp.v2` and `shell_dir` in `test`, `crates`,
     `scripts`, `taskfiles`, `.claude/rules` and the hand-written pages under
     `website/src/content/docs`. A hit in a file no pipeline owned is fixed here. A hit in a
     template-owned file, such as `taskfiles/baseline.taskfile.yml`, is reported and never edited.
     If CL.4 reported that the typed cause of an unreadable successor needs a registry row in
     `crates/ocx_cli/src/exit/ocx_package_manager.rs` and that row is still missing, make that one
     edit here, with its unit test.
  2. Every schema golden the tests red: `cargo run -q -p ocx_schema -- <kind> >
     crates/ocx_schema/tests/golden/<kind>.json` for `reports`, `errors`, `cli`, `cli-schema`, and
     the new `index` (created here, once).
  3. The SDK golden: `cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust`.
  4. `crates/ocx_cli/src/exit/detail_rows.txt`: write `rendered_detail_rows()` of
     `crates/ocx_cli/src/exit.rs` into the file by a temporary edit of the snapshot test, then
     revert the edit; `detail_rows_snapshot_matches_the_registry` must pass.
  5. Reference pages: `task website:reference:generate`, then `task website:reference:check` and
     `task website:glossary:check`.
  6. `Cargo.lock` (`ocx_index` gains `schemars`, `ocx_schema` gains `ocx_index`), then the floors
     and counts. Each comes from the command named here, run after the merges.
     - `crates/ocx_schema/BUILD.bazel`: add the two `rust_test` targets `cli_fields`
       (`srcs = ["tests/cli_fields.rs"]`) and `index_wire` (`srcs = ["tests/index_wire.rs"]`), each a
       copy of the `golden_schemas` stanza with its source file changed. Then
       `crates/TEST_TARGET_MAP.toml`: add the rows `//crates/ocx_schema:cli_fields` and
       `//crates/ocx_schema:index_wire` (`crate = "ocx_schema"`); their `cases` come from the
       libtest summary line. Target and rows go in one commit, because `bazel:build:drift` holds the
       row count equal to the target count. Change `help_surface` and any other row only when its
       summary line changed (CL.1 adds a case to `help_surface`).
     - `test/SUITE_FLOOR`: the count that `cd test && uv run pytest tests --collect-only -q`
       prints. `test/LINT_FLOOR`: the count that `cd test && uv run pytest lint --collect-only -q`
       prints (`test_machine_interface_page.py` is new).
     - `scripts/bazel_gate_proofs.py`: phase 2 adds no acceptance module, so
       `ACCEPTANCE_MODULE_TARGETS` should not change; confirm with `ls test/tests/test_*.py | wc -l`.
  7. Ledger: run `cargo test -p ocx_sdkgen --test compat_gate`, paste the stanzas it prints into
     `crates/ocx_schema/contract/ledger.toml`, delete the 8 stale `doc` tables of the S1 brief
     (baseline indexes 105, 165, 166, 167, 172, 462, 472, 503) and append the 21 R03 tables with
     the pointers of that brief. Check that the errors document is still at version 2, that no
     report root is past baseline + 1 (the table in "Effects on versions and generated
     documents"), and that the REPORT-INT guard holds on the live goldens; if a kept-name pointer
     was renamed away, edit the one-line list. The gate is also expected to ask for: one ledger row
     for the removed `unreadable` value of the `config update` successor object (a released
     value, root version unchanged), one G14 row per variable of VAR.7 (five), and possibly one
     row for the slug `endpoint_unresolvable`, which moves from code 69 to code 75. Paste what it
     prints; where it asks for nothing, say so in the commit body.
  8. `.claude/artifacts/plan_interface_freeze.md`: the dated lines for correction 13, the P2 table
     (three internal leaves, the SUCC row) and the glossary exception of section 7 already stand;
     advance the Status.
- [ ] Integration gate: `task verify:scoped --force`; the workspace structure test, `cargo test -p
  ocx_test_support --test workspace_structure`; and the five parts of the pull request lint job:
  `task ci:lint`, `task lock:check`, `task baseline:check`, `task workflows:lint`, `task secrets`.
  Then the acceptance modules this phase touched on a fresh binary (`test_sign.py`, `test_attest.py`,
  `test_sign_platforms.py`, `test_index_signature.py`, `test_exit_codes.py`,
  `test_proxy_registry.py`, `test_config_upgrade.py`, `test_config_v2_signing.py`,
  `test_login_deprecated_probe.py`, `test_env_strict.py`, `test_toolchain_render.py`,
  `test_clean.py`, `test_toolchain_activate.py`, `test_self_update.py`), `task website:test`,
  `task website:check`, `task claude:tests`; then `task verify:mark`.
- [ ] `/hex-review` over the landed range, one seat per pipeline (SX, CL, VAR, CHK, DOC) plus
  one seat for the seams (generated files, ledger, counts, cross-pipeline pins). A security seat on
  `opus` reads only the diffs under `crates/ocx_oci`, `crates/ocx_sign`, `crates/ocx_trust`,
  `crates/ocx_config` and `crates/ocx_store`; SX and VAR reach them. Every other seat runs on
  `sonnet`.
- [ ] Push the branch to the draft pull request after the phase, once the gate and the review are
  clean, then watch the pull request checks. A red infrastructure job is rerun once.
- [ ] Worktrees and branches removed; the parent plan Status advanced.

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Before the push, nothing is on the remote, so no remote state needs restoring.
3. After a revert, rerun items 2 to 7 of INT-2 so the goldens, pages, counts and ledger match
   the code.
4. The render marker needs no data rollback: an old-key file is ignored and a new one is written,
   in either direction. The 21 R03 ledger rows go with the revert of INT-2.

## Risks

| Risk | Mitigation |
|------|------------|
| `contract_lint`, the compat gate, the golden tests and the lint tests that read `cli.json` are red on every pipeline head. | Expected: the committed generated files are stale until INT-2. A step proves its own red and green with a locally regenerated file. |
| Three cold cargo builds at once exhaust disk or memory. | At most three chains run at once; `CARGO_BUILD_JOBS=4`; one target directory per worktree. |
| The reset predicate also reaches the four Sigstore sites and the index, announce and prune readers. | SX.3 greps the sign tests for `serve_hangup` first and flips every pin it finds; the change is announced with `!`. |
| The 407 match reads hyper-util's error text, which a version bump can change. | One helper holds the text; `the_proxy_407_text_is_the_one_hyper_util_0_1_21_writes` names the version it was read from, and `a_proxy_407_is_neither_transient_nor_retryable_by_exit` is the guard. |
| The first failing successor decides the exit code of both config commands, and the owner did not rule on the order. | Recorded as O6, an orchestrator decision; the code of every cause is covered by the unit tests, and the order is the root's list order. |
| A named successor that cannot be read now stops `config update` for a host, the consequence the owner accepted (R27). | The guide says it in one sentence (CL.6); the background refresh keeps throttling, pinned by `the_tick_with_an_unreadable_successor_logs_throttles_and_reports_no_failure`. |
| The seam test drives five more `error` rows after VAR.7, three of which are refused only when read. | The exemption list names each row with its reason, and the test fails when an exempt name is no longer an `error` row. |
| `test/src/toolchain_fixtures.py` is a suite input: its edit re-runs every Bazel acceptance target. | Accepted; VAR.4 is the only step that edits it. |
| The 21 ledger pointers are baseline positions. A baseline rotation before the merge makes them stale. | Rotation is the first commit after the tag, so none lands in this series. |
| The SDK golden renames enum members derived from slugs; consumer SDKs outside the repository read them. | The consumer packages of phase 5 move the readers; the break is announced by the SX.1 subject. |
| A link to `stability.md` in a generated page is dead between CL.10 and CL.12. | Narrow tests do not check it; `task website:check` at INT-2 does. |
| A new `crates/*/tests/*.rs` file needs an explicit `rust_test` target in its crate's `BUILD.bazel` and a row in `crates/TEST_TARGET_MAP.toml`, and two pipelines would edit the same build file. | INT-2 item 6 adds the targets `cli_fields` and `index_wire` to `crates/ocx_schema/BUILD.bazel` and the two map rows in one commit; `bazel:build:drift` and `bazel:build:nobuild` run in CI. No other new test file needs one (see "Bazel test targets"). |

## Notes

- Phase 1 left the unreadable-successor status at exit 0 for a candidate that could not be read.
  R24 reverses that for `config upgrade` and R27 for `config update`; both commands fail by the
  cause, and the status word `unreadable` leaves both reports.
- Step ids are pipeline-based (SX, CL, VAR, CHK, DOC), because the plan tool matches a step by
  its id alone. For the same reason no pipeline reuses an id of phase 0 or phase 1
  (`ENV`, `GATE`, `CLI` and the others are taken on this branch): the environment pipeline is
  `VAR` and the gate pipeline is `CHK`.
- The Sigstore endpoint DNS point of issue 569 is answered by R25: the endpoint exits 75 like a
  registry host; the pull request text closes it that way.
- Open questions: none is left open by the planner. R24 to R28 and the orchestrator decisions O4
  to O10 answer every one. The one thing the plan leaves to the executing step is whether
  `refresh_chain` has published the chain when a successor fails (CL.5 records the answer).
- After this plan: phase 3 (gates on the final surface, documentation sweeps), then phases 4
  and 5, and the consumer repositories.
