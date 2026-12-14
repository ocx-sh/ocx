# Plan: OCX 0.7.0 interface freeze

## Status

- **Plan:** plan_interface_freeze
- **Active phase:** 5 — Sweep and consumers (to plan)
- **Step:** /hex-plan → phase 5 to plan (phases 0 to 3 are executed, reviewed and approved; phase 4 is executed and integrated on the branch, its review and push follow; phase 3 is pushed and its pull request checks decide)
- **Phase plan:** [`plan_interface_freeze_p4.md`](./plan_interface_freeze_p4.md), executed (each phase runs through its own hex plan; phase 0: [`plan_interface_freeze_p0.md`](./plan_interface_freeze_p0.md), phase 1: [`plan_interface_freeze_p1.md`](./plan_interface_freeze_p1.md), phase 2: [`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md), phase 3: [`plan_interface_freeze_p3.md`](./plan_interface_freeze_p3.md))
- **Last update:** 2026-12-14 (phase 4 executed and integrated)
- **Phase 2:** 2026-12-13 executed, reviewed in one call over three rounds and approved; rulings R24 to R28 and decisions O1 to O15 are in [`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md)
- **Phase 3:** 2026-12-13 executed, reviewed in one call over three rounds and approved; rulings R29 to R31, decisions O18 to O42 and the proposed pins K11 to K17 are in [`plan_interface_freeze_p3.md`](./plan_interface_freeze_p3.md)
- **Phase 4:** 2026-12-14 executed and integrated (six pipelines and the integration step INT-4); rulings R33 to R37 and decisions O43 to O57 are in [`plan_interface_freeze_p4.md`](./plan_interface_freeze_p4.md)

Built from a read-only design run (18 code maps, 6 designs, 2 work-package graphs) and
checked by a 5-dimension review whose confirmed findings are applied here.

## 1. Context

OCX 0.7.0 is the last feature batch. From 0.7.0 the machine interface is frozen: 0.7.x
only adds, 0.8 takes fixes only, then 1.0. The interface is the `--format json` reports,
the error document, the CLI grammar, exit codes, `OCX_*` variables, persisted files and the
index and OCI wire. Plain text and the disk layout under `OCX_HOME` are not an interface.

Because nothing may break after the tag, 0.7.0 carries one last breaking pass and the
gates that hold the freeze:

1. **JSON pass**: one name per concept and one shape for shared things (package identity,
   status, counts, lists), tied to the glossary. About 215 renames, 130 of them on names
   released in v0.6.8, across about 40 report roots.
2. **CLI pass**: edge behaviour (root flags after the subcommand, `--version`, tombstones
   for removed spellings, no colour in JSON), tightenings that turn a silent success into
   a failure, and the deprecation machinery.
3. **Stability levels** (stable, experimental, internal) with a policy page and a
   reference table generated from the command tree.
4. **Rules**: the project's interface rules become an overlay on the installed
   `cli-essentials` and `ux-essentials` rule sets, plus the naming rule and the glossary link.
5. **Gates**: the Rust compatibility gate stays the authority for break detection; the rule
   sets' scripts run as a second lint lane; every schema golden is baselined at the tag.
6. **Consumers** are upgraded in the same series.

## 2. Decisions that bind the plan

Three records hold the owner rulings. Phase 0 copied them into the repository:

- [`adr_interface_freeze.md`](./adr_interface_freeze.md): naming rule R1 to R12 and every ruling.
- [`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md): adopted
  items J1 to J16 (JSON) and C1 to C16 (CLI), kept deviations K1 to K10 and P1 to P9.
- [`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md): the planned
  renames, follow-up groups, consumer impact.

Rulings in one line each:

- Exit freeze: the meaning of every exit code and of the 11 error kinds never changes;
  additions are allowed; a failure may move from exit 1 to a specific code.
- JSON breaks hard in 0.7.0: no old and new key side by side; each touched root ends at
  exactly baseline + 1 with a ledger row.
- Glossary wins where a name is renameable. Published keys stay (package metadata,
  `ocx.lock`, `ocx.toml`, the index wire as of v0.6.8, OCI annotations, the execution record).
- Package identity: `identifier`, plus `pinned_identifier` and `digest` when the digest is
  known; one shared type; on every report that carries a package.
- Always on JSON that OCX writes: counts end `_count`, instants end `_at` (whole seconds,
  UTC), digest values end `_digest`, the union tag is `type`, booleans and counts are
  always emitted, other unset keys are omitted, a dry run is a `would_<verb>` status.
- Byte sizes: `size` only on OCI blob or layer rows, `_bytes` otherwise.
- A renamed flag or variable keeps a hidden alias that warns and is removed at 1.0.
  Only flag rename: `login --verify` to `--probe`.
- An invalid `OCX_*` value exits 78; an exact missing name on a list command exits 79;
  every `--check` gets one dedicated pending-work exit code.
- Stability levels: stable, experimental, internal; a default per command family with
  exceptions; experimental in 0.7.0: `vendor`, `export`, `import` and their `package` variants.
- Gate: Rust gate plus the shipped lint lane with a `vocabulary.toml` registry.

Rulings of 2026-12-12 on this plan:

- **No runtime opt-in** for experimental commands. The level is a label in help, `cli.json`
  and the documentation. A follow-up issue proposes a feature-flag system.
- **Pause file**: the key becomes `pause_ends_at`; an old file is discarded, so an upgrade
  lifts a pause that is active on that host.
- **Exit issues** [#569](https://github.com/ocx-sh/ocx/issues/569) and
  [#276](https://github.com/ocx-sh/ocx/issues/276) are settled in this series.
- **Commits**: about 25, one per user-facing change (an exception to the squash preference).
- **Pushes**: the integration branch is pushed as a draft pull request after each phase.
- **Consumer grants**: setup-ocx, www-setup, ocx-mirror-sdk, ocx-sdk-python (ocx-mirror and
  rules_ocx already granted). e2e-index and the pinned fleet stay with the owner.

## 3. Not in this plan

- Renames the owner rejected: `--index`, `--index-repo`, `--export-file`, `--junit`,
  `package test --output`, `OCX_TOOLCHAIN_PINNED`, `OCX_TOOLCHAIN_DIR`, `OCX_CONSENT_PATHS`,
  every key of the patch.v2 and config.v2 documents, the metadata key `entrypoints`.
- The 8 low-confidence renames and the 45 rows moved back to "kept".
- Any experimental gate (`OCX_EXPERIMENTAL`, a flag or a config key).
- Additive work that may follow in 0.7.x: `--no-offline` and its siblings, countable `-v`, `--limit` and `--cursor` on list commands.
- `CHANGELOG.md` is generated from commit subjects and is never edited.

## 4. Corrections from the design run

These override the research files where they differ. The freeze ADR (P0.10) records each.

| # | Correction | Reason |
|---|---|---|
| 1 | Root versions: 7 roots with a v0.6.8 baseline of 2 go to 3 (`PushReport`, `SignatureReport`, `AttestationReport`, `VerificationReport`, `SbomListingReport`, both `SweepReport`). `SelfSetupData`, `ShellStateReport`, `VerboseShellState` stay at 2. Roots absent from the baseline stay at 1. | The gate checks equality with baseline + 1 (`crates/ocx_sdkgen/src/compat.rs:1238`). |
| 2 | The errors document goes from v1 to v2 once. It is at v2 since phase 1 (the exit code move of `symlink_requires_tag`); the slug-rename package keeps v2. | A released slug changed its code; 21 released slugs are renamed. |
| 3 | The shared identity type lives in `crates/ocx_oci`, not `ocx_cli`. | `ocx_package` report types need it. |
| 4 | Root flags: 7 become global (`--format`, `--json`, `--offline`, `--remote`, `--frozen`, `--quiet`, `--color`). `--config`, `--log-level`, `--global` stay root-only. | clap copies a global flag's short letter: `-c` and `-l` were released as `--cascade` and `--compression-level`; `-g` is `--group`. |
| 5 | `--json --format plain` keeps last-wins (alignment C8 dropped, recorded as a pin). | Recorded decision at `crates/ocx_console/src/options/format.rs:6`: a wrapper that injects `--json` must stay overridable. |
| 6 | Positional ids: only unreleased ids and `launcher exec` `pkg_root` to `package_root` are renamed. | The gate reads a released id rename as a removed positional; R9 forbids style-only renames. |
| 7 | `reports.json` root: `type: object` plus `required: [schema_version]`, not `anyOf`. | The schema subset refuses `anyOf`. |
| 8 | Names: `toolchain_tree` (not `toolchain_dir`), `link_target` (not `link_target_path`), `first_path` stays, `StatusReport.package_settings` stays a keyed object, `relaxing_policy` and `SupersededBase.successor` stay, `PruneOutcome.package` stays. | `toolchain_dir` already names the relocation root; the others echo authored keys (R10), hold one value, or are not a package identifier type. |
| 9 | Booleans: a field whose absence meant false or default is emitted as a plain boolean. A field whose absence carried a third state becomes an enum (`HookStatus.enabled`, `LockStatus.current`; each family checks its own). Empty lists stay omitted. | J2; the ruling covers booleans and counts only. |
| 10 | `ClosureEdgeOut` is decoupled from the persisted launch record row. | The launch record keeps its own shape (`crates/ocx_package/tests/dependency_row.rs`). |
| 11 | Wire renames use `#[serde(rename)]` or `wire_words!`; Rust identifiers stay unless local to the package. | Keeps packages file-disjoint and ocx-mirror compiling. |
| 12 | Pending work is exit 88 `PendingWork`: no `error.kind`, never in an error document. `self update` offline exits 81, not 75. | 66 to 76 carry sysexits meanings; 81 is the code of every other `--offline` refusal. |
| 13 | `cascade check` and `cascade repair` exit 65 when a finding is unrepairable, otherwise 88. `index list pkg:tag` with no matching tag stays exit 0 (a filter). A `--check` that could not check keeps exit 0 with its status. Amended 2026-12-13: a check that could not be made fails with the code of its cause and an error document, for every `--check`, and an unreadable successor fails `config upgrade` and `config update` by cause. | Data errors keep the data code; the tag narrows a list. |
| 14 | `config update --check` status `checked` becomes `would_update`; `a219` `integration_key` stands. | The dry-run rule (R5); the glossary wins (R1). |
| 15 | Lint lane: every script finding is fixed in 0.7.0 or pinned with a decision anchor before the tag. `known-findings.json` may hold only findings whose fix changes no gated golden. | After the tag a name or constraint fix is a break. |
| 16 | The vendor-manifest schema is served at `vendor-manifest/v1.json` (Bazel and website say v2 today). Issue [#318](https://github.com/ocx-sh/ocx/issues/318) is stale and gets closed; no `remediation` field. | Rust and the golden say v1; the field no longer exists. |

## 5. Contract stubs (phase 0)

Phase 0 lands every shared type, lint and hook as a compiling stub, so later packages never
edit the same hub file.

- `crates/ocx_oci/src/package_identity.rs`: `PackageIdentity { identifier, #[serde(flatten)] pin: Option<Pin> }`,
  `Pin { pinned_identifier, digest }` built only by `Pin::new(pinned)`, plus `serialize_fields()`
  and `schema_properties()` for hand serialisers (`crates/ocx_package/src/report.rs`).
  Its schema test runs first; fallback is a hand `JsonSchema` impl.
- `crates/ocx_sdkgen/src/lint.rs`: L19 identity, L21 `_bytes`, L22 digest and timestamp types,
  L23 booleans and counts in `required`, L24 status words, L18 extension; `vocabulary_for()`
  updated. One waiver file per family (`AREAS` in `crates/ocx_sdkgen/tests/contract_lint.rs`),
  seeded with today's findings, shrink-only. An `_at` value is `ocx_util::time::Timestamp`,
  which writes whole seconds with `Z`.
- `crates/ocx_exit/src/exit_code.rs`: `PendingWork = 88`. `crates/ocx_cli/src/command/leaf.rs`:
  every output-mode change of the release (`report_then_fail` for self update, config update,
  config upgrade; `Lock` gets `[report, Empty]`).
- `crates/ocx_cli/src/command/{removed.rs, deprecated.rs, stability.rs}`, `app/config_keys.rs`,
  `CliRefusal::RemovedSpelling`, the hooks in `run_from`, and the `ocx_env::check_declared()`
  call in `ContextOptions::apply_env` (stub returns `Ok`). `deprecated.rs` is restored from
  `git show a801397cf^:crates/ocx_cli/src/command/deprecated.rs`.
- `crates/ocx_schema`: schema post-passes (null strip for TOML kinds, `minimum: 0` for
  unsigned, `x-extensible-enum`, `format: uri`, the `tool-releases` comment, a description
  coverage ratchet), ids `config/v2.json` and `patch/v2.json`.
- `crates/ocx_schema/contract/contract.toml` (document class table), `KNOWN-MISSES.md`,
  `ledger.toml merge=union` in `.gitattributes`, rotate-all in `taskfiles/contract.taskfile.yml`.

## 6. Work packages

One integration branch `hex/interface-freeze-0.7`, cut from `tri` after a rebase on
`origin/main` (13 commits behind today). Each package runs in `.agents/worktrees/<id>` and
is file-disjoint from its phase siblings. After each phase an integration step `INT-n`
merges serially, regenerates generated files, leaves one green commit, removes the merged
worktrees and branches, and the branch is pushed. Execution runs through `/hex-execute` on
the repository copy of this plan. Models: `sonnet` for every package and review; `opus`
for P0.10 and for the security review seat on diffs under `crates/ocx_{oci,sign,trust,config,store}`.

### P0. Record, stubs, groundwork (no behaviour change except schema post-passes)

| Id | Scope | Key files |
|---|---|---|
| P0.10 | Freeze ADR (rulings, pins with anchors, superseded decisions, the on-disk note for each released state file); research copied in; the rename table consolidated to one final name per row with section 4 applied, plus a "package" column and each root's expected version; this plan copied with a Status block | `.claude/artifacts/adr_interface_freeze.md`, `research_interface_freeze_{alignment,renames}.md`, `plan_interface_freeze.md` |
| P0.1 | Contract layout, class table, rotate-all, ledger union merge | `crates/ocx_schema/contract/`, `taskfiles/contract.taskfile.yml`, `test/lint/test_contract_baseline.py` |
| P0.2 | Check that only a rotation commit touches `baseline/` | `scripts/contract_rotation_check.py`, `.github/workflows/basic-repo.yml` |
| P0.3 | `PackageIdentity`, `Pin` | `crates/ocx_oci/src/package_identity.rs` |
| P0.4 | Differ reads `format: uint*` and `minimum: 0` as equal; subset allows `x-extensible-enum` | `crates/ocx_sdkgen/src/{compat,subset}.rs` |
| P0.5 | Lints and waiver areas (after P0.4) | `crates/ocx_sdkgen/src/lint.rs`, `tests/contract_lint.rs` |
| P0.6 | Post-passes, id moves, vendor-manifest v1 path, rewrite of the test that pins which roots are at 2 (after P0.4, P0.5) | `crates/ocx_schema/src/{lib,reports}.rs`, `BUILD.bazel`, `website/schema.taskfile.yml` |
| P0.7 | Move `PushReport` and `ConfigUpgradeReport` assertions out of `config_why.rs` | `crates/ocx_cli/src/api/data/config_why.rs` |
| P0.8 | CLI stubs and hook wiring | see section 5 |
| P0.9 | Exit 88, output-mode rows, IC-22 exemption for codes that never reach an error document (the three-slug registry test names 0 and 88) | `crates/ocx_exit/`, `command/leaf.rs`, `crates/ocx_cli/src/exit.rs`, `adr_exit_code_taxonomy.md` |
| P0.C | setup-ocx (`OCX_LOG_LEVEL`), www-setup and ocx-mirror-sdk (`ocx exec`) | other repositories |
| WS3 | Launch record keys, tag `type` (the record is unreleased). Lands alone on top of `INT-0` and rides the phase-0 push: source commit, push, `launcher-build.yml` dispatched on the branch, generated blobs with `RECORDED_SHA256` and `shim_inputs.sha256` committed and squashed in. The blob validation job is red on that one push by design. Amended 2026-12-12: the blobs were re-cut on the development host with `task rust:shim:build` and the Zig tarball the workflow pins, and committed before the push, so no push is red by design | `crates/ocx_launch/src/launch.rs`, `crates/ocx_store/src/shims` |

### P1. Parallel pass

JSON families. Each follows one recipe: (1) on a populated fixture assert the new key
with a value and the old key absent, red before the change; (2) apply its rows from the
rename table, flatten `PackageIdentity`, convert maps to `items`; (3) empty its waiver
file; (4) regenerate `reports.json` and the SDK golden, paste the gate's ledger stanzas
(`compat.rs:1101`), change `doc` to `semantic` where meaning moved, set each root to the
version the table lists; (5) rewrite code comments that state the old decision. Unreleased
positional ids are renamed by the package that owns the command file.

| Id | Reports | Representative files |
|---|---|---|
| F1 | inspect, closure, candidate, vendor manifest keys; owns the wire names of the shared env attribution types | `crates/ocx_package/src/{report,vendor}.rs` |
| F2 | cascade check and repair, incl. exit 88 | `api/data/package_cascade_repair.rs` |
| F3 | install, pull, which, warm, describe: maps become `items` | `api/data/{install,paths,warmed_paths}.rs` |
| F4 | deps, lock, update, upgrade, incl. exit 88 | `api/data/update.rs`, `command/{lock,update}.rs` |
| F5 | push, copy, patch publish, tag, layer counts | `api/data/push.rs`, `crates/ocx_oci` counts |
| F6 | signing, attestation, sweeps, SBOM, verification; SDK success words | `api/data/{sweep,attestation}.rs`, `crates/ocx_sdkgen/src/rust.rs:33` |
| F7 | config chain reports, incl. `--check` exit 88; config dumps: reproduce a printed URL userinfo or query value, then redact both (alignment C13) | `api/data/config_{update,upgrade,why}.rs` |
| F8 | patch reports, script run | `api/data/patch_*.rs` |
| F9 | announce, claim, forge, index, catalog, export, import | `api/data/{export,import,forge_report}.rs` |
| F10a | shell state, env, status | `api/data/{shell_state,status}.rs` |
| F10b | self setup, self update (88, offline 81), about, version (`built_at`, `committed_at` as whole-second `Timestamp`) | `api/data/self_setup.rs`, `scripts/release_provenance_check.py` |
| F11 | clean, removed, prune, receipt | `api/data/prune.rs`, `crates/ocx_package/src/prune.rs` |

CLI, environment, state:

| Id | Scope | Key files |
|---|---|---|
| C-PARSE | `--version`, `-V`; a bare group exits 64 with an error document in JSON mode | `clap_parse.rs`, `app/seam.rs`, `app.rs` |
| C-GLOBAL | 7 global flags; `package exec` gets `last = true` in the same commit; no colour in JSON unless `--color always` | `app/context_options.rs`, `crates/ocx_console/src/options/format.rs`, `command/exec.rs` |
| C-TOMB | 12 tombstones for the 0.7.0 removals, checked before clap and before plugin lookup | `command/removed.rs`, `test/tests/test_exit_codes.py` |
| C-PLUGIN | Plugin lookup from absolute `PATH` entries; nearest built-in name first | `app/plugin_dispatch.rs` |
| C-DEPR | `login --verify` to `--probe`, hidden alias, fixed warning line on stderr, removal 1.0.0 | `command/deprecated.rs`, `options/verify.rs` |
| C-POS | `launcher exec` `package_root` with its ledger rows | `command/launcher/exec.rs` |
| ENV-STRICT | `on_invalid = Error` on every public variable with a grammar; `check_declared()`; `OCX_UPDATE_CHECK_INTERVAL` | `crates/ocx_env/src/{lib,vars}.rs`, `crates/ocx_config/src/update.rs` |
| N1 | `index list` with an unknown package exits 79 | `command/index_list.rs` |
| R1 | `error.retryable` (true only for `temp_fail`) | `error_document.rs` |
| WS1 | Chain pointer keys and the pause file key (`pause_ends_at`, old file discarded), one commit | `crates/ocx_config/src/**/{chain_state,pause}.rs` |
| WS4 | Catalog `expires_at`, high-water key, `index sign --expires-in <DURATION>` | `crates/ocx_index`, `command/index_sign.rs`, `app/context.rs` fixture |
| WS6 | Host capability record key | `crates/ocx_oci/src/host_capabilities.rs` |

Each state package (WS1, WS2, WS4, WS6) seeds the file a v0.6.8 binary wrote and asserts
the behaviour the ADR states for it (discarded and rebuilt).

### P2. Cross-cutting second wave (after INT-1; order: S1, X-TRIAGE; STAB-HELP, CLI-JSON, D2, D1)

| Id | Scope |
|---|---|
| S1 | 24 slug renames, the errors document stays at v2 (bumped in phase 1), R03 ledger rows replacing 8 stale `doc` rows, in one commit |
| X-TRIAGE | Issues [#569](https://github.com/ocx-sh/ocx/issues/569) and [#276](https://github.com/ocx-sh/ocx/issues/276): root cause, regression test first, one classification change each (`crates/ocx_cli/src/exit/`); amended 2026-12-13: a Sigstore endpoint that does not resolve exits 75 (R25) and a proxy 407 exits 80 on every transport (R26) |
| SUCC | Amended 2026-12-13 (owner rulings R24, R27): an unreadable successor fails `config upgrade` and `config update`, plain and `--check`, by cause; the status word `unreadable` leaves both reports; the background refresh keeps throttling |
| STAB-HELP | `Leaf::stability()` rows (6 experimental, 2 internal; amended 2026-12-13 to 6 experimental, 3 internal, because `shell state` is internal too), `(experimental)` help prefix with a test that keeps prefix and table equal, every help sentence that names a renamed key (`command.rs`, `command/{package,config,self_group,patch}.rs`) |
| CLI-JSON | `cli.json` gains `value_name`, `aliases`, `stability`, `deprecated`, `removed`, `config_key`; test that a freed short letter is not rebound |
| WS2 | Render marker file and keys |
| ENV-CLEANUP | Remove `check_hardening_env`; an invalid log filter exits 78 for every command, static-bypass commands included; `OCX_MIRRORS`, `OCX_PATCHES`, `OCX_AUTH_<REGISTRY>_TYPE`, `OCX_LOG_LEVEL` and `OCX_LOG_CONSOLE` are labelled `on_invalid = error` (amended 2026-12-13, R28) |
| IDX-GOLDEN | `JsonSchema` derives on the index wire types (`crates/ocx_index/src/wire.rs`: root, tag, catalog, format config) and a new golden kind `index`, so the tag baselines the index wire |
| D1, D2, D4 | `website/src/content/docs/stability.md` (the only `stability.md`; sidebar entry in `website/astro.config.mjs`, row in `.claude/artifacts/docs_ia.md` § 5, `doc_type` comment); generated level table on the command index (`crates/ocx_schema/src/docs/`); `machine-interface.md` |
| D8 | `subsystem-cli*.md` follow the CLI and environment fixes |
| REPORT-INT | Tests: a type change at one pointer needs a `semantic` or B-code row; no final key equals a key the same root had at v0.6.8 with another meaning (J7). Delete empty waiver files |

### P3. Gates on the final surface, glossary tie, document sweeps (after INT-2)

| Id | Scope |
|---|---|
| G-SURFACE | `surface.json` built from the same `Cli` value as `cli.json` (`crates/ocx_schema/src/surface.rs`), byte-pinned |
| G-LANE | New task `contract:lint` (in `ci:lint`): `scripts/contract_lane.py` runs the shipped `surface_lint.py` and `schema_lint.py` with `lane/vocabulary.toml` and `lane/exemptions.toml`; full triage per correction 15 |
| D3 | `website/tests/schema-terms.test.mjs`: glossary avoid forms banned in schema descriptions and OCX-written keys; published keys in an `ALLOWED` map; descriptions reworded |
| D5, D6 | Hand-written documentation sweep for renamed keys, exit codes and flags |
| G-RELRULE | `adr_ocx_interface_contract.md` amendment: two lanes, rotate-all, release sequence |

### P4. Coverage, recapture, rules (after INT-3)

| Id | Scope |
|---|---|
| G-CASES | `lane/cases.toml`: usage for every report leaf, `not_found` or `empty` where hermetic; `test/tests/test_json_cases.py`; success floor from the acceptance suite |
| RECAPTURE | `scripts/capture_conformance.py`; recapture the 25 captured cases; hand review of `absent` pointers |
| D7 | `subsystem-interface-contract.md` reshaped as an overlay: IC ids kept; IC-04, IC-08, IC-15 amended; R1 to R12; pins for `--check` exit 88, plugin lookup and tombstones citing ADR anchors. `AGENTS.md` stability tiers, release line and deprecation wording; catalog |

### P5. Sweep and consumers (after INT-4)

SWEEP (stale-spelling grep over code, help strings, tests and documentation, driven from the
rename table and `cli.json` tombstones), then the consumer packages of section 8, then WS7
(satellite contract floor 6 to 10; `satellite-verify` becomes blocking).

## 7. Shared files and worker rules

- **Generated files are never hand-merged**: `crates/ocx_schema/tests/golden/*.json`, the SDK
  golden, `crates/ocx_cli/src/exit/detail_rows.txt`, generated website reference pages,
  `Cargo.lock`, launcher blobs. Each package regenerates and commits them; on conflict
  `INT-n` takes either side and reruns the generators (`cargo run -p ocx_schema -- <kind>`,
  `task website:reference:generate`).
  Amended 2026-12-12: as in phase 0, a pipeline commits no generated or hub file. The
  integration step regenerates them once after the merges, and no pipeline head passes
  `contract_lint` or the compat gate before that step.
  Amended 2026-12-13: one exception, the generated glossary page committed by step CL.13,
  because the website test compares that page with its source file in the same commit.
- **`ledger.toml` is append-only** with a union merge. `INT-n` reruns the compat gate after
  every merge; it reports stale, missing and duplicate rows.
- **Hubs**: `command.rs` and the other help files are edited only by STAB-HELP;
  `conventions.rs` is split by function in the family briefs and merged by `INT-1`;
  `test/SUITE_FLOOR` and `ACCEPTANCE_MODULE_TARGETS` belong to `INT-n`.
- **Acceptance modules have one owner per phase.** New cases go into a new module of the
  package. A shared module is edited by its listed owner or by SWEEP.
- **A reversed decision is rewritten at its site** by the package that changes the
  behaviour: ADR rows, code comments, help text and tests that pin the old behaviour. Known
  pins: `test_root_option_position.py`, `test_toolchain_env.py:165`, `test_exit_codes.py:78`,
  `test_update_report.py:35`, `test_update_config.py:162`, `test_lock.py`, `test_upgrade.py`,
  `test_env_contract.py`, the conformance case `captured_index_list_unknown_package`,
  `adr_patch_config_v2.md` status words, D-43, D-44, `adr_cli_plugin_pattern.md`,
  `adr_package_integrations.md` D5 and D16. Each flipped test asserts the new behaviour.
  Amended 2026-12-12: a reversed pin that sits in a file another pipeline owns is rewritten
  there by the integration step, never by the pipeline that reverses it.

## 8. Consumers

| Repository | Work | When |
|---|---|---|
| ocx-mirror | Same-named branch; wire types for renamed reports; `schema_version` check; 4 new contract sites | Green before the ocx pull request merges; re-pin and merge before the tag |
| setup-ocx | Export `OCX_LOG_LEVEL`, not the removed `OCX_LOG` | Released before 0.7.0 is the latest release |
| www-setup, ocx-mirror-sdk | `ocx run` to `ocx exec` (valid on 0.6.8 today) | Merged before the tag |
| ocx-sdk-python | Parsers, exit 88, `retryable`, slug enum, floors at 0.7.0; tested against a pull request build; needs a clone and a `hex.md` Pointers entry | Green before the tag, released with it |
| rules_ocx | Pins, `items` readers, exit 88 | After the tag (it pins an ocx version) |
| e2e-index, find_ocx, e2e-mirror, conventions, devcontainer-features | `--expires-in`, pins, readers; the template-owned `taskfiles/baseline.taskfile.yml` greps plain dry-run output for ` cached$` and is not edited here, so the template moves that check to `--format json` before this repository's toolchain pins 0.7.0 | Owner |

Sibling tools keep their own exit 65 for `--check`; only readers of OCX's code change.

## 9. Landing and release

1. All phases merged and pushed; SWEEP finds nothing; `KNOWN-MISSES.md` reviewed.
2. Persisted-document check: the shipped `schema_diff.py` compares each persisted golden at
   `v0.6.8` with the head (`config`, `project`, `project-lock`, `metadata`, `patch`,
   `execution-record`). Every difference is an addition or a listed post-pass effect.
3. `/hex-finalize` recomposes the series into about 25 commits; the pull request "the 0.7.0
   interface freeze" leaves draft. `verify-deep.yml` and `deep-repo.yml` run on the head.
4. Consumer pull requests are green against the pull request build.
5. `task release:prepare VERSION=0.7.0` (judged against the v0.6.8 baseline with the ledger).
6. The first commit after the tag is `task contract:rotate TAG=v0.7.0`. Rotate-all then
   baselines every golden, persisted documents and the index wire included.

Each breaking change is announced by its commit subject (`!`); `CHANGELOG.md` is not edited.

Owner actions: merge the pull request; release setup-ocx before the tag; push and merge the
consumer branches; tag; handle e2e-index and the pinned fleet. The series closes
[#318](https://github.com/ocx-sh/ocx/issues/318) and files the feature-flag follow-up issue when the pull request leaves draft.

## 10. Verification

Every check below is shown red once before it is trusted.

- **Per package**: its narrowest tests, written first. Families: `cargo test -p ocx_sdkgen
  --test contract_lint --test compat_gate`, `cargo test -p ocx_schema --test golden_schemas`.
- **Red demonstrations**: delete one seeded waiver row (lint reds); plant a `doc` row on
  `InstallEntry.identifier` (REPORT-INT reds); remove one ledger row (compat gate reds);
  plant a camelCase key (`task contract:lint` reds); the populated-fixture assertion of each
  family; a seeded v0.6.8 state file per state package.
- **After each merge**: the compat gate, the golden tests and the narrow tests. **Once per
  phase**: `task verify:scoped --force`, then `task verify:mark` with the CI deferral in the
  commit body, then the push. No local full `task verify`.
- **New acceptance modules**: root flag position, parse edges, tombstones, the probe alias,
  `test_json_cases.py`.
- **Probes on the built binary**: `ocx version --format json` and `ocx version --offline`
  exit 0; `ocx --version` prints the version; `ocx package` exits 64; `ocx run x` prints
  `error: 'run' was removed in 0.7.0`; `OCX_QUIET=banana ocx version` exits 78; `ocx index
  list nosuch/pkg` exits 79; `--format json` on a terminal has no escape bytes; `ocx lock
  --check` on a stale lock exits 88; `ocx --offline self update` exits 81; an error document
  carries `retryable`; `ocx login --verify` warns on stderr only; `ocx vendor --help` starts
  with `(experimental)`.
- **Other lanes**: `task contract:lint`, `task website:test` and `task website:check`,
  `task claude:tests`.
- **CI, after each push**: the pull request checks. **At finalize**: `verify-deep.yml` on the
  head (issue [#851](https://github.com/ocx-sh/ocx/issues/851) triaged first);
  `deep-repo.yml` with the `satellite-verify` job's own conclusion green and
  `satellite-contract` at 10 sites or more. Windows is proven by the CI legs.

## 11. Deferred to 0.7.x

- The input-direction differ for persisted documents (codes B09, B10): required before the
  0.7.1 tag. It judges the v0.7.0 baseline after the fact; step 2 of section 9 covers 0.7.0.
- Differ codes for a stability demotion and an early tombstone removal.
- Rust identifier renames behind the wire-only renames (an optional `chore:`).
- A feature-flag system for experimental features (follow-up issue), `OCX_DEPRECATIONS`,
  an error `hint` field.
