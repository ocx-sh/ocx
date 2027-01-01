---
paths:
  - crates/ocx_env/**
  - crates/ocx_config/src/**
  - crates/ocx_project/src/config.rs
  - crates/ocx_project/src/lock.rs
  - crates/ocx_cli/src/api/data/**
  - crates/ocx_cli/src/command/**
  - crates/ocx_cli/src/options/**
  - crates/ocx_cli/src/app/context_options.rs
  - crates/ocx_cli/src/error_document.rs
  - crates/ocx_cli/src/exit/**
  - crates/ocx_exit/**
  - crates/ocx_exit_derive/**
  - crates/ocx_schema/**
  - crates/ocx_sdkgen/**
  - website/src/content/docs/reference/environment.md
  - website/src/content/docs/reference/command-line/**
---

# Machine-Interface Contract: Sync Rule

Authority: [`adr_ocx_interface_contract.md`](../artifacts/adr_ocx_interface_contract.md) and [`system_design_ocx_interface_contract.md`](../artifacts/system_design_ocx_interface_contract.md) (SD § 3.13 and § 5); [`adr_interface_freeze.md`](../artifacts/adr_interface_freeze.md) (release line, naming rule, pins); IC-22 is authorised by [`adr_exit_code_taxonomy.md`](../artifacts/adr_exit_code_taxonomy.md). Overlay on the installed `cli-essentials` rule sets: a row here adds the OCX lint id or a deviation, and defers the wording to the skill rule it names. Loads on every program-observable surface: `--format json` reports, error document, exit codes, `OCX_*` environment, clap grammar. A change to one is a contract change; its counterpart below moves in the same commit. Release line and stability levels: [release line](../artifacts/adr_interface_freeze.md#release-line), [stability levels](../artifacts/adr_interface_freeze.md#stability-levels), `website/src/content/docs/stability.md`.

## Naming rule

Scope: names OCX writes or accepts on machine-facing surfaces. Record: [naming rule](../artifacts/adr_interface_freeze.md#naming-rule). Glossary: `website/src/data/glossary.json`; avoid forms are banned in descriptions and in OCX-written keys, held by `website/tests/schema-terms.test.mjs`. The record's "Always rules" table (`_count`, `_at`, `_digest`, `type`, `would_<verb>`) is part of R4.

| ID | Rule |
|---|---|
| R1 | Thing first: the glossary term or the domain's word; a well-known spelling stays |
| R2 | One concept, one name; one name, one value type |
| R3 | Type words (`dir`, `file`, `path`, `url`) only to disambiguate; the widest true word; none on a multi-form reference |
| R4 | Always on JSON OCX writes: `_at`, units on durations, `_bytes`, `_count`, plural lists, adjective booleans, `would_<verb>`, omit unset keys, tag `type` |
| R5 | Status vocabulary: `status`, `unchanged`, past participle or `succeeded`/`failed`, `skipped_<reason>`, `refused`, `would_<verb>`, `message`, `detail`, `reason` |
| R6 | A released name changes only when false, against R2, a glossary avoid form, or a count without `_count` |
| R7 | Package identity: `identifier`, plus `pinned_identifier` and bare `digest` when known; one shared type; no `tag` key |
| R8 | JSON breaks hard: no old and new key side by side |
| R9 | Flags and variables keep their own convention; no rename for style; env = `OCX_` + flag; a renamed spelling keeps a warning alias until 1.0 |
| R10 | Authored documents (`patch.v2`, `config.v2`, `ocx.toml`) keep their keys; a report echoing one keeps its spelling |
| R11 | Published keys stay: package metadata (incl. `entrypoints`), `ocx.lock`, `ocx.toml`, the v0.6.8 index wire, OCI annotations |
| R12 | State files: renamed freely when unreleased; when released only if wrong, with a note on state already on disk |

## Style guide

Each rule names its enforcing lint. A rule with no lint is held by the semantic-break checklist. A row that names a skill rule defers its wording to it (`.claude/skills/cli-json-reference/`).

| ID | Rule | Lint |
|---|---|---|
| IC-01 | One pretty JSON document per invocation under `--format json`, usage and init errors included; a bare command group exits 64 with an error document; a failing report uses `OutputMode::report_then_fail` | conformance hook |
| IC-02 | Report roots lead with `schema_version` (JDOC-EVO-01) and publish as a top-level wrapper | L09, L14 |
| IC-03 | List roots are `{schema_version, items}` (JDOC-SHAPE-02); `entries` is retired | L13 |
| IC-04 | Unset optionals are omitted and `null` is never emitted outside opaque payloads; booleans and counts are always emitted | L03, L23, conformance hook |
| IC-05 | Unions are internally tagged with `type` and carry an unknown arm (JDOC-NAME-06); no payload field named `type` | L05 |
| IC-06 | Keys and enum values are snake_case on every surface: JSON, `config.toml`, `ocx.lock`, flag choices, env values (JDOC-NAME-01). One exception: a key of `ocx.toml` uses hyphens, also a new one, and is spelled like its flag when it has one (`use-version`, `--use-version`; K4). Its values stay snake_case, and so do the keys of a block it shares with `config.toml` (`[[trust.policy]]`) | L06, L07, C03 |
| IC-07 | Shared concepts use the vocabulary types and their `$def`; package identity follows R7 | L11, L12, L19 |
| IC-08 | Instants end `_at` (whole seconds, UTC, `Z`); byte counts end `_bytes`, `size` only on an OCI blob or layer row; digest values end `_digest`; type words only to disambiguate, existing accurate `_dir`/`_file`/`_path` stay; a home directory is `home` / `_home` | L11, L21, L22 |
| IC-09 | `status` is a named open enum on the R5 vocabulary; a dry run is a `would_<verb>` value | L18, L24 |
| IC-10 | Everything carries a description or help text (JSCH-14) | L08, C01 |
| IC-11 | One meaning per short letter (FAM-VOC-04b) | C02 |
| IC-12 | One value type per flag name (FAM-VOC-02, SEAM-22); output destination is `--output` / `-o` | C04, C06 |
| IC-13 | Env name = `OCX_` + SCREAMING(long flag that departs from the default); positive `OCX_X`, negative `OCX_NO_X`; a renamed spelling keeps a warning alias until it is removed at 1.0 | C05 |
| IC-14 | Internal variables are `__OCX_TESTING_*` (tests) or `__OCX_*` (plumbing), never `OCX_TEST_*` | registry test |
| IC-15 | Enum values and union variants are open: every `x-ocx-enum` carries `x-extensible-enum: true`; adding one is additive; success checks fail closed | L04, L05, L25, compat classification |
| IC-16 | A value's meaning never changes under the same name (JDOC-EVO-06); if it must, record a `semantic` break; for an `OCX_*` variable, a moved `cli.json` field and a `!` subject instead | checklist |
| IC-17 | Publisher-supplied JSON is `OpaqueJson`, passed through unchanged | L03 exemption |
| IC-18 | Never `additionalProperties: false` in an output schema (JSCH-08) | L15 |
| IC-19 | `error.context` holds vocabulary types only; URLs are `RedactedUrl`; the error document carries `error.retryable` | L16 |
| IC-20 | Defaults are literals; env applies in `ContextOptions`, not in clap; an invalid public `OCX_*` value exits 78 | C07 |
| IC-21 | Every command declares its output modes, version and stability level | C09 |
| IC-22 | Exit code and `error.kind` name a caller's next action, never a feature; feature identity is an `error.detail` slug; ≥3 distinct slugs per code (`Success` and `PendingWork` 88, a slug-free verdict, are exempt); an exact missing name on a list command exits 79; 83–87 retired | `every_exit_code_carries_at_least_three_distinct_detail_slugs`, `retired_numbers_are_never_reused` |

## Pins and exemptions

A pin keeps a deviation from the installed rule sets; the lint lane cites its anchor. K11 to K17 carry the status of the record.

| Pin | Kept | Record |
|---|---|---|
| K1 | one-pass hard rename of released report fields, no dual emission; against JDOC-EVO-08 | [K1](../artifacts/adr_interface_freeze.md#pin-k1) |
| K2 | the 11 `error.kind` values and the exit codes; against JDOC-SHAPE-26 | [K2](../artifacts/adr_interface_freeze.md#pin-k2) |
| K3 | the execution record: camelCase envelope, string `schemaVersion`, millisecond `recordedAt`; against JDOC-NAME-01, JDOC-NAME-12, JDOC-EVO-01 | [K3](../artifacts/adr_interface_freeze.md#pin-k3) |
| K4 | `ocx.toml` hyphen keys: `lazy-mode`, `lazy-report`, `no-patches`, `required-platforms`, `use-version`, and every new one, which joins this list and the lane's `pinned-findings.json`; against JDOC-NAME-01, SEAM-03 | [K4](../artifacts/adr_interface_freeze.md#pin-k4) |
| K5 | `kind` as a category field in 12 report types; `type` stays the union tag; against FAM-VOC-16 | [K5](../artifacts/adr_interface_freeze.md#pin-k5) |
| K6 | `package` and `reference` as provenance fields; against the FAM-VOC-14 term row | [K6](../artifacts/adr_interface_freeze.md#pin-k6) |
| K7 | `LockStatus.declaration_hash` and `ShellStateReport.pinned`; against the FAM-VOC-03 term row | [K7](../artifacts/adr_interface_freeze.md#pin-k7) |
| K8 | `advisories` as the warnings list; against JDOC-SHAPE-13 | [K8](../artifacts/adr_interface_freeze.md#pin-k8) |
| K9 | `x-ocx-enum` and `x-ocx-unknown-variant`; against JSCH-12 | [K9](../artifacts/adr_interface_freeze.md#pin-k9) |
| K10 | `would_<verb>` statuses, no root `dry_run` boolean; against JDOC-SHAPE-02 | [K10](../artifacts/adr_interface_freeze.md#pin-k10) |
| K11 | replaced by one config path rule (a leading `~` expands, a relative value resolves against the declaring file); status: ruled by the owner on 2026-12-14 (R37), replaced by one config path rule | [K11](../artifacts/adr_interface_freeze.md#pin-k11) |
| K12 | one operand or value name per role, the residue (`--registry`, `--tags`, `PACKAGE`, `REGISTRIES`); against ARGS-CMD-02, ARGS-CMD-03, FAM-VOC-12; status: ruled by the owner on 2026-12-14 | [K12](../artifacts/adr_interface_freeze.md#pin-k12) |
| K13 | commands without an inverse (`package create`, `direnv export`, `config push`, `patch push`, `pull`, `index sign`, `package export`, `package import`); against ARGS-CMD-12; status: ruled by the owner on 2026-12-14 | [K13](../artifacts/adr_interface_freeze.md#pin-k13) |
| K14 | `self setup --profile` names a shell profile file; against FAM-VOC-24; status: ruled by the owner on 2026-12-14 | [K14](../artifacts/adr_interface_freeze.md#pin-k14) |
| K15 | `package install --select`; against SEAM-24; status: ruled by the owner on 2026-12-14 | [K15](../artifacts/adr_interface_freeze.md#pin-k15) |
| K16 | `package test --identifier` is required; against ARGS-CMD-04; status: ruled by the owner on 2026-12-14 | [K16](../artifacts/adr_interface_freeze.md#pin-k16) |
| K17 | hidden `launcher exec` has no `x` alias; against ARGS-CMD-13; status: ruled by the owner on 2026-12-14 | [K17](../artifacts/adr_interface_freeze.md#pin-k17) |
| K18 | `ocx update --self` and `ocx upgrade --self` as a switch that adds the project's OCX, while `--self` elsewhere is a package's private view; against FAM-VOC-02; status: the owner may overturn it before 0.7.0 | [K18](../artifacts/adr_interface_freeze.md#pin-k18) |
| P1 | `package create --threads`; against FAM-VOC-03 | [P1](../artifacts/adr_interface_freeze.md#pin-p1) |
| P2 | released short letters `-f -i -l -g -r -p -m -s -d`; against FAM-VOC-04b, FAM-VOC-06, FAM-VOC-25 | [P2](../artifacts/adr_interface_freeze.md#pin-p2) |
| P3 | `--frozen` and `OCX_FROZEN` with OCX's meaning; against FAM-VOC-09 | [P3](../artifacts/adr_interface_freeze.md#pin-p3) |
| P4 | env names derived from the flag; against SEAM-01, SEAM-02 | [P4](../artifacts/adr_interface_freeze.md#pin-p4) |
| P5 | `patch freeze` and `index catalog`; against ARGS-CMD-06 | [P5](../artifacts/adr_interface_freeze.md#pin-p5) |
| P6 | switch sets, optional-value flags, comma lists; against ARGS-VAL-07, ARGS-VAL-11, ARGS-VAL-13 | [P6](../artifacts/adr_interface_freeze.md#pin-p6) |
| P7 | `--no-tty` and four more `--no-*` switches without a positive form; against FAM-VOC-23, ARGS-VAL-04 | [P7](../artifacts/adr_interface_freeze.md#pin-p7) |
| P8 | `deprecated.rs` plus `cli.json` `deprecated` and `retired`, no `retirements.toml`; against ARGS-EVO-07 | [P8](../artifacts/adr_interface_freeze.md#pin-p8) |
| P9 | names the owner kept (`--export-file`, `--index`, `--index-repo`, `--junit`, `OCX_TOOLCHAIN_PINNED`, `OCX_AUTH_{{REGISTRY}}_USER`); against FAM-VOC-12, SEAM-01 | [P9](../artifacts/adr_interface_freeze.md#pin-p9) |
| C8 | `--json --format plain` keeps last-wins, so a wrapper that injects `--json` stays overridable; against SEAM-20 | [C8](../artifacts/adr_interface_freeze.md#recorded-decision---json-with---format) |

## Counterparts — change both in one commit

| You change | Also change | Held by |
|---|---|---|
| An env declaration in `ocx_env` | regenerate `reference/environment.md` (`task website:reference:generate`) | `task website:reference:check`, `crates/ocx_schema/tests/docs.rs` |
| A flag, argument or command | regenerate `reference/command-line/**` (`task website:reference:generate`) | `task website:reference:check`, `crates/ocx_schema/tests/docs.rs` |
| A report field or root | the schema golden under `crates/ocx_schema/tests/golden/` | golden byte test |
| A renamed report root | the baseline gains exactly one entry and the ledger one row | the compat gate |
| A command, flag or operand | the `surface` golden `crates/ocx_schema/tests/golden/surface.json` (golden-only, built from the `cli.json` export) | golden byte test, `task contract:lint` |
| A description, a key, a glossary term | `website/src/data/glossary.json` and the pages that use it | `website/tests/schema-terms.test.mjs` |
| A stability level of a command | the level in `cli.json`; a demotion is a break; `website/src/content/docs/stability.md` | `crates/ocx_schema/tests/docs.rs`, `website/tests/stability-policy.test.mjs` |
| A removed spelling | a tombstone row in `crates/ocx_cli/src/command/removed.rs`, a registry row and a repository sweep | `test/lint/test_deprecated_spellings.py`, `test/lint/test_stale_report_spellings.py` |
| A path-valued config key | reference the one `ConfigPath` definition (`crates/ocx_util/src/config_path.rs`); no key states its own path rule | `crates/ocx_schema/tests/schema_outputs.rs` |
| The index wire types (`crates/ocx_index/src/wire.rs`) | `crates/ocx_schema/tests/golden/index.json` (golden-only kind, no served `$id`) | golden byte test |
| An error slug or exit code | the `error.detail` docs and the registry | registry tests, `ocx_exit` tests |
| A command's stdout | its `CONTRACT` entry (`command/contract.rs`) | the `CONTRACT` consistency test |
| A form that several OCX versions write or read (`use-version`, `[self]`, the root argument table, `OCX_USE_VERSION`, the handover marker, `version` and `env` answers, `consent.json`) | frozen from 0.7.0 on ([`adr_ocx_version_selection.md`](../artifacts/adr_ocx_version_selection.md) § Frozen): add a new fixture file, its reader and checksum; never edit a file under `crates/{ocx_cli,ocx_project}/tests/frozen/` | `tests/frozen.rs`, `test/lint/test_frozen_version_fixtures.py` |
| The script lint lane | `scripts/contract_lane.py`, `crates/ocx_schema/contract/lane/{vocabulary,exemptions}.toml`, `known-findings.json`, `pinned-findings.json` | `task contract:lint` |
| A usage sample of a leaf command | `crates/ocx_schema/contract/lane/cases.toml`, `known-case-findings.json` and `test/CASE_FLOOR` (the `samples` mode of `scripts/contract_lane.py`) | `task contract:lint`, `test/tests/test_json_cases.py` |
| The `vendor-manifest` document (`crates/ocx_package/src/vendor.rs`), fourth gated document beside `reports`, `errors`, `cli.json`; it flattens the inspect report, so a `$def` shared with `reports` stays identical | `crates/ocx_schema/tests/golden/vendor-manifest.json`, its baseline, `reference/vendor-manifest.md`, `guides/vendor.mdx`; a break needs a ledger entry and bumped `schema_version`; a version above 1 on an item the baseline lacks needs a ledger entry listing it | the compat gate, golden byte test |
| `VendorReport` or the slugs `vendor_output_not_empty`, `vendor_path_unrepresentable`, or the `--link-mode`, `--symlink-mode`, `--hardlink-mode` flags of `ocx vendor` and `ocx package vendor` | the `reports` golden and the slug registry | golden byte test, registry tests |
| A deliberate exception | Rust gate: `crates/ocx_schema/contract/exemptions.toml`; script lane: `lane/exemptions.toml` citing a pin anchor of the freeze record | the ratchet: a stale entry reds |

## Authorities

`contract_lint` (lint walker over the exported documents, with exemptions), the script lane (`task contract:lint`; `known-findings.json` and `known-case-findings.json` only shrink), the compat gate (baseline comparison, ledger, version bump), the runtime conformance hook (`test/src/conformance.py`, floored by `test/CONFORMANCE_FLOOR`) and the T0 tests above. Green on one is not green on the others. Ledger and stability-tier policy: AGENTS.md § Stability tiers.

## Semantic-break checklist

- Does it change what an existing value, field or description *means* under the same name? Then it is a `semantic` ledger entry and bumped version, not an edit. A version above 1 on an item the baseline lacks needs a ledger entry listing it. Exception: an `OCX_*` variable (next item).
- Does it change what an `OCX_*` variable's value means? Move the `cli.json` field carrying the change (`value`, `choices`, `on_invalid`, `secret`, `accepts_reference`, `propagation`, or a reworded `summary` (ungated)); write a `!` commit subject naming the variable and the new reading. No ledger entry: a variable has no version, and the gate sees only G13 and G14. No field moves: stop; that is the ADR § Env contract revisit condition.
- Does it give an existing config key, or a variable whose row is not `on_invalid = ErrorInCommand`, a new value? An installed 0.7.0 cannot read it and then fetches no OCX at all: allowed only when no OCX needs the value to be fetched ([`adr_ocx_version_selection.md`](../artifacts/adr_ocx_version_selection.md#frozen-from-070-on)). A new config key (outside `[shell.consent]`) and a new value of an `ErrorInCommand` variable are free.
- Does it add an enum value or union variant? Additive; every success check on it must still fail closed.
- Does it rename or remove a flag, env name, slug or field? Break: a spelling kept for the window lives in `command/deprecated.rs` from 0.7.0 until its removal at 1.0.0 (hidden when renamed, visible as an `EndingFlag` when it ends with the older format it selects); a removed spelling gets a row in `command/removed.rs` (tombstone, kept at least two releases, never reused), a registry row and a repository sweep (ARGS-EVO-09); a retired env name stays in `RETIRED`.
- Does it demote a stable item to experimental or internal? Break: a `!` subject and a stability row change; a stable item breaks only at 1.0.
- Does it add an exit code or `error.kind`? Cite the `adr_exit_code_taxonomy.md` row for its new next action; a feature is a slug, not a code. Design: [`quality-rust-exit-codes.md`](./quality-rust-exit-codes.md) § Choosing a code.

## Override of the vendored exit-code rows

Vendored `rust-quality/cli-contract.md` carries a generic exit table. Where it conflicts with IC-22, **IC-22 wins** ([`adr_exit_code_taxonomy.md`](../artifacts/adr_exit_code_taxonomy.md)). Never edit the vendored file; these three rows are overridden:

- **EXIT-06** ("a shipped number and its meaning are never reassigned") holds, with one exception: 82 changes from `DirtyRcBlock` to `Unsupported` once, before any contract baseline exists. The error document is at version 2 for 0.7.0; the commit subject names the break. No other number is reassigned.
- **Row-82 text** (`DirtyRcBlock`, "Refused to rewrite a shell-RC block carrying user edits") is void. 82 is `Unsupported`; the dirty-profile refusal exits 81 `PolicyBlocked`.
- **"83–99 unassigned"** ("allocate upward from 83") is void. 83–87 are retired forever (`ocx_exit::RETIRED`); a new number needs a next action no existing code has (IC-22).

## Environment reads

- Every read goes through `ocx_env`; root `clippy.toml` bans `std::env::{var, var_os, vars, vars_os, set_var, remove_var}`, tests included. Tests set variables through `ocx_env::overrides`.
- **Never add a crate-local `clippy.toml`.** It shadows the root file and silently drops the ban.
- The ban does not see reads inside dependencies (proxy, TLS or credential variable read by a library). Re-audit those on each bump; declare any the product depends on.
- `env!` and `option_env!` are build inputs, not reads.
