---
paths:
  - crates/ocx_env/**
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

Authority: [`adr_ocx_interface_contract.md`](../artifacts/adr_ocx_interface_contract.md) and [`system_design_ocx_interface_contract.md`](../artifacts/system_design_ocx_interface_contract.md) (SD § 3.13 and § 5); IC-22 is authorised by [`adr_exit_code_taxonomy.md`](../artifacts/adr_exit_code_taxonomy.md). Loads on every program-observable surface: `--format json` reports, error document, exit codes, `OCX_*` environment, clap grammar. A change to one is a contract change; its counterpart below moves in the same commit.

## Style guide

Each rule names its enforcing lint. A rule with no lint is held by the semantic-break checklist.

| ID | Rule | Lint |
|---|---|---|
| IC-01 | One pretty JSON document per invocation under `--format json`, usage and init errors included | conformance hook |
| IC-02 | Every report root is an object led by `schema_version`, published as a top-level wrapper | L09, L14 |
| IC-03 | A list root is `{schema_version, items}`; `entries` is retired; nested collections use a plural noun | L13 |
| IC-04 | Unset optionals are omitted; `null` is never emitted outside opaque payloads | L03, conformance hook |
| IC-05 | Unions are internally tagged with `type`, with an unknown arm; no payload field named `type` | L05 |
| IC-06 | Keys and enum values are snake_case on every surface (JSON, flag choices, env values) | L06, L07, C03 |
| IC-07 | Shared concepts use the vocabulary types and their `$def` | L11, L12 |
| IC-08 | Timestamps end `_at`, sizes end `size`, paths end `_path` / `_dir`, a home directory is `home` / `_home` | L11 |
| IC-09 | `status` is a named open enum; a dry run is a status value | L18 |
| IC-10 | Everything carries a description or help text | L08, C01 |
| IC-11 | One meaning per short letter | C02 |
| IC-12 | One value type per flag name; output destination is `--output` / `-o` | C04, C06 |
| IC-13 | Env name = `OCX_` + SCREAMING(long flag that departs from the default); positive `OCX_X`, negative `OCX_NO_X` | C05 |
| IC-14 | Internal variables are `__OCX_TESTING_*` (tests) or `__OCX_*` (plumbing), never `OCX_TEST_*` | registry test |
| IC-15 | Enum values and union variants are open in the schema; adding one is additive; success checks fail closed | L04, L05, compat classification |
| IC-16 | A value's meaning never changes under the same name; if it must, record a `semantic` break — for an `OCX_*` variable, a moved `cli.json` field and a `!` subject instead | checklist |
| IC-17 | Publisher-supplied JSON is `OpaqueJson`, passed through unchanged | L03 exemption |
| IC-18 | Never `additionalProperties: false` in an output schema | L15 |
| IC-19 | `error.context` holds vocabulary types only; URLs are `RedactedUrl` | L16 |
| IC-20 | Defaults are literals; env applies in `ContextOptions`, not in clap | C07 |
| IC-21 | Every command declares its output modes and version | C09 |
| IC-22 | Exit code and `error.kind` name a caller's next action, never a feature; feature identity is an `error.detail` slug; ≥3 distinct slugs per code (`Success` and `PendingWork` 88, a slug-free verdict, are exempt); 83–87 retired | `every_exit_code_carries_at_least_three_distinct_detail_slugs`, `retired_numbers_are_never_reused` |

## Counterparts — change both in one commit

| You change | Also change | Held by |
|---|---|---|
| An env declaration in `ocx_env` | regenerate `reference/environment.md` (`task website:reference:generate`) | `task website:reference:check`, `crates/ocx_schema/tests/docs.rs` |
| A flag, argument or command | regenerate `reference/command-line/**` (`task website:reference:generate`) | `task website:reference:check`, `crates/ocx_schema/tests/docs.rs` |
| A report field or root | the schema golden under `crates/ocx_schema/tests/golden/` | golden byte test |
| The index wire types (`crates/ocx_index/src/wire.rs`) | `crates/ocx_schema/tests/golden/index.json` (golden-only kind, no served `$id`) | golden byte test |
| An error slug or exit code | the `error.detail` docs and the registry | registry tests, `ocx_exit` tests |
| A command's stdout | its `CONTRACT` entry (`command/contract.rs`) | the `CONTRACT` consistency test |
| The `vendor-manifest` document (`crates/ocx_package/src/vendor.rs`), fourth gated document beside `reports`, `errors`, `cli.json`; it flattens the inspect report, so a `$def` shared with `reports` stays identical | `crates/ocx_schema/tests/golden/vendor-manifest.json`, its baseline, `reference/vendor-manifest.md`, `guides/vendor.mdx`; a break needs a ledger entry and bumped `schema_version`; a version above 1 on an item the baseline lacks needs a ledger entry listing it | the compat gate, golden byte test |
| `VendorReport` or the slugs `vendor_output_not_empty`, `vendor_path_unrepresentable`, or the `--link-mode`, `--symlink-mode`, `--hardlink-mode` flags of `ocx vendor` and `ocx package vendor` | the `reports` golden and the slug registry | golden byte test, registry tests |
| A deliberate exception | `crates/ocx_schema/contract/exemptions.toml` (cites a decision record) or a `waivers/<area>.toml` entry | the ratchet: a stale entry reds |

## Authorities

`contract_lint` (lint walker over the exported documents, with waivers and exemptions), the compat gate (baseline comparison, ledger, version bump), the runtime conformance hook (`test/src/conformance.py`, floored by `test/CONFORMANCE_FLOOR`) and the T0 tests above. Green on one is not green on the others. Ledger and stability-tier policy: AGENTS.md § Stability tiers.

## Semantic-break checklist

- Does it change what an existing value, field or description *means* under the same name? Then it is a `semantic` ledger entry and bumped version, not an edit. A version above 1 on an item the baseline lacks needs a ledger entry listing it. Exception: an `OCX_*` variable (next item).
- Does it change what an `OCX_*` variable's value means? Move the `cli.json` field carrying the change (`value`, `choices`, `on_invalid`, `secret`, `accepts_reference`, `propagation`, or a reworded `summary` (ungated)); write a `!` commit subject naming the variable and the new reading. No ledger entry: a variable has no version, and the gate sees only G13 and G14. No field moves: stop; that is the ADR § Env contract revisit condition.
- Does it add an enum value or union variant? Additive; every success check on it must still fail closed.
- Does it rename or remove a flag, env name, slug or field? Break: retired name goes into the registry; a spelling kept for a window goes into `command/deprecated.rs` (exists only while a window is open; window rules: AGENTS.md § Stability tiers). A retired env name stays in `RETIRED` permanently, as `Removed` once its window closes.
- Does it add an exit code or `error.kind`? Cite the `adr_exit_code_taxonomy.md` row for its new next action; a feature is a slug, not a code. Design: [`quality-rust-exit_codes.md`](./quality-rust-exit_codes.md) § Choosing a code.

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
