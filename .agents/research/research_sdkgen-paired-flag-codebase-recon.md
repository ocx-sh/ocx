# Research: sdkgen paired-switch handling (codebase recon)

## Metadata

**Date:** 2026-12-21
**Domain:** cli
**Triggered by:** discussion `.agents/discussions/sdkgen-paired-flag-tristate.md`
**Expires:** 2027-03-21 (repo facts; re-read the cited lines before relying on them)

## Direct Answer

sdkgen has no pair concept. `cli.json` publishes the pairing through a
symmetric `overrides` field that sdkgen's IR never reads. Each side of a pair
becomes an independent `bool` defaulting to false in Java, Python and Rust.

## Findings

### 1. Pipeline

- `ArgNode` (`crates/ocx_sdkgen/src/ir.rs:709-738`) reads `id`, `long`,
  `position`, `value`, `required`, `num_args`, `repeatable`, `global`,
  `hidden`, `deprecated`, `allow_hyphen_values`, `last`, `value_terminator`,
  `stdin_secret`, `help`. It has no field for `overrides`, `conflicts`,
  `requires`, `default` or `env`; serde drops them.
- The IR `Arg` (`crates/ocx_sdkgen/src/ir.rs:143-163`) has no pair concept.
  Hidden and deprecated arguments are filtered at `ir.rs:813`.
- `crates/ocx_sdkgen/src/compat.rs:960-964` gates added `requires` and
  `conflicts` (G10). `overrides` is not gated.
- The CLI export fills `overrides` symmetrically
  (`crates/ocx_schema/src/cli.rs:737-739`, test at `:1330`). Surface lint rule
  ARGS-VAL-02 (`surface_lint.py:295-301`) checks that a pair names each other
  both ways.
- `.claude/artifacts/adr_ocx_interface_contract.md:321`: "`overrides` lists the
  override pair of a `--no-X` switch on both sides: each names the other."
  Line 329: "`delimiter`, `exit_codes` and `negates` are not in `cli.json` and
  are lost."

### 2. Emitters

| Language | Field | Setter | Argv push |
|---|---|---|---|
| Java | `private final boolean pull; … noPull;` | `withPull(boolean)`, `withNoPull(boolean)` | `argv.switchFlag("pull", this.pull); argv.switchFlag("no-pull", this.noPull);` |
| Python | `pull: bool = False`, `no_pull: bool = False` | dataclass fields | `argv.switch("pull", self.pull)` then `argv.switch("no-pull", self.no_pull)` |
| Rust | `bool` (`crates/ocx_sdkgen/src/rust.rs:1548`) | `with_pull(bool)`, `with_no_pull(bool)` | `switch` push (`rust.rs:1583-1584`) |

Push order is declaration order, positive then negative. Both true gives
`--pull --no-pull`, which clap's last-wins resolves to the negative.
An explicit `false` on either side emits nothing, so today `false` means
unset, not "no".

### 3. What "neither given" means per pair

| Pair | Commands | Unset resolves to | Env |
|---|---|---|---|
| pull | add, lock, update, env, direnv export | fixed: on | none |
| dependencies | package sbom | fixed: off | none |
| purge | add, lock, update, remove, uninstall, upgrade | fixed: off | none |
| keep-tag | package push, package copy | fixed: on | none |
| referrers | package copy, export, package export | fixed: on | none |
| probe | login | fixed: on | none |
| bin-scan | package create | own state `BinScanMode::Auto` | none |
| pinned | exec, env, shell | ladder: `ocx.toml`, env, follow links | `OCX_TOOLCHAIN_PINNED` |
| consent | init, pull, exec, shell | filled from env at the write seam | `OCX_NO_CONSENT` |
| hook | self activate, self setup | ladder: flag, env, `[shell] hook`, interactivity | `OCX_NO_HOOK` |
| completion | self activate, self setup, shell completion | same ladder | `OCX_NO_COMPLETION` |
| rekor-upload | sign, attest, push, patch push, sbom | keyless: on; key mode: config key, else off | none |
| verify (signature) | package install, package pull | applies when publishers or a policy cover the package | `OCX_NO_VERIFY` |
| verify (catalog) | index catalog, list, sync, update | env decides | `OCX_NO_VERIFY` |
| verify (sbom) | package sbom | identity sources decide | none |
| interactive | self activate, shell completion | terminal probe | none; **hidden**, absent from the IR |
| profile | self setup | auto-detect; `--profile` takes PATHs, `--no-profile` is the empty list | none |

Sources are under `crates/ocx_cli/src/options/`. The commands column comes
from `options::X` grep hits; a command importing a pair another way is
missing. `.claude/rules/subsystem-cli.md` § Paired Boolean Toggles is the
house rule on the CLI side.

### 4. Mutual-`overrides` sets that are not a clean `X` / `no-X` switch pair

- `json` ⇄ `format`: a global switch against a global choice flag.
- `profile` ⇄ `no_profile`: the positive side takes a repeatable PATH value.
- login `probe`, `no_probe`, `deprecated_verify`, `deprecated_no-verify`: a
  four-way set. The two deprecated ids are hidden, so the IR sees a clean pair.

Every other mutual set is a symmetric two-switch pair named `X` / `no-X`.

### 5. Consumers and stability

- In this repository only the goldens under
  `crates/ocx_sdkgen/tests/golden/{java,python,rust}/` name the paired
  setters.
- Sibling checkouts (read by the orchestrator, 2026-12-21): `ocx-sdk-python`
  uses `LockArgs(no_pull=True)` in four doc and example files, `no_probe=True`
  in one integration test, and documents `verify` / `no_verify` in
  `docs/guide/concepts/security.md`; `ocx-sdk-rust` uses
  `.with_no_verify(true)` and `.with_no_probe(true)` in tests and names
  `no_verify: false` in a doc comment at `src/surface.rs:281`; `ocx-sdk-java`
  carries the setters in generated API data only.
- `website/src/content/docs/stability.md` has no SDK entry. `AGENTS.md`
  names "the `ocx-sdkgen` CLI with its output layout" as an interface; whether
  "output layout" covers the generated argument-class shape is not stated.

### 6. Prior records

No record rules on tri-state generation. `adr_interface_freeze.md:539` (pin
P7) keeps the orphan `--no-*` switches without a positive form.

## Negative

- The discussion's first list of 13 pairs came from
  `crates/ocx_schema/contract/baseline/cli.json` and missed `dependencies` and
  `probe`, which the live golden `crates/ocx_schema/tests/golden/cli.json`
  carries. Baseline and golden disagree on login (`verify` versus `probe` plus
  hidden deprecated `verify`).
- `verify` is three unrelated semantics under one pair name.
- Unset is not one thing: fixed default, ladder, own enum state, or
  context-dependent rule, by pair.

## Leads

- `default` and `env` never reach the IR; `cli.json` carries
  `default: ["false"]` on both sides, which says nothing about CLI semantics.
- `json` ⇄ `format` shows up as two independent arguments in the SDKs today.
- Whether `Argv.switchFlag` and the Python and Rust spawn templates dedupe or
  reject duplicate flags was not read.
