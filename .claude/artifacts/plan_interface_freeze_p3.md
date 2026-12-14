# Plan: interface freeze, phase 3 (gates on the final surface, glossary tie, document sweeps)

## Status

- State:   done
- Feature-branch: hex/interface-freeze-0.7
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-13
- Next:     none
- Reviewed: bf6102cce608e798d65ea534cf10492294af3c38
- **Plan:** plan_interface_freeze_p3
- **Parent plan:** plan_interface_freeze (resume after Step: finalized)
- **Active phase:** 3 - Gates on the final surface, glossary tie, document sweeps
- **Step:** /hex-execute → executed, reviewed in one call over three rounds and approved; pushed to the draft pull request
- **Last update:** 2026-12-13 (planned from the phase 2 head; six pipelines, 32 steps; no step has run)

---

## Overview

**Status:** Draft
**Date:** 2026-12-13
**Parent plan:** [`plan_interface_freeze.md`](./plan_interface_freeze.md), section 6 "P3"
**Related ADR:** [`adr_interface_freeze.md`](./adr_interface_freeze.md), [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md)
**Step briefs:** [`research_interface_freeze_p3_steps.md`](./research_interface_freeze_p3_steps.md)
**Feature branch:** `hex/interface-freeze-0.7`

## Objective

Hold the 0.7.0 interface with the gates that read the final surface, and bring every text that
describes it up to date. After this phase the argument surface is a committed, byte-pinned
document built from the same export value as `cli.json`; a second lint lane (`task contract:lint`,
part of `task ci:lint`) runs the shipped surface and schema lint scripts over the frozen
documents in ratchet mode, so a new finding fails the build and a fixed one must leave its list;
schema descriptions and OCX-written JSON keys hold the glossary terms, held by a test; the
hand-written documentation carries no stale key, flag, exit code or invalid-value statement; the
contract ADR records the two lanes and the release sequence; the candidate fetch of the project
resolver classifies a registry failure by cause; `cli.json` spells a user-chosen segment with
braces in every field; two signing carry-overs from phase 2 are closed; and the owner rulings R29
to R31 add three packages. Every integer in a published schema states both bounds, URL and
timestamp keys state their format, and every union tag, index field and report root carries a
description (BOUNDS). Help text satisfies the surface lint: one value name per role, a summary
that opens with the command's own verb, and `[env: ...]` and `[config: ...]` tags generated from
the variable table and the config key table (HELP). OCX warns on stderr when a `[trust]` table
of `ocx.toml` holds a key it ignores (TRUST-WARN).

After this phase a contributor who plants a camelCase key in a frozen document sees
`task contract:lint` exit 1, a reader of a guide finds the key names the reports carry, a script
that locks a project behind a proxy that refuses the manifest request sees exit 80 and not 69, a
user who misspells `builder` in a project trust policy sees one line on stderr that names the
file, the table and the key, and `ocx --help` shows `[env: OCX_JOBS]` beside `--jobs`. The
commit subjects carry the changelog lines. Generated files, the ledger and the counts are
regenerated once, by the integration step INT-3, because no pipeline owns them.


## Scope

### In Scope

The nine packages of parent plan section 6 "P3" and of the phase 3 carry-over, plus the three
packages that the owner rulings R29, R30 and R31 add (BOUNDS, HELP, TRUST-WARN), cut into six
pipelines, all in wave 1, plus the integration step INT-3:

- SF: CLI-PH (braces in `config_key`), then G-SURFACE (the `since` field of a deprecation
  row, then the surface exporter), then BOUNDS (the gate equivalence, the integer bounds, the
  string formats, the descriptions), then HELP (the generated `[env: ...]` and `[config: ...]`
  tags, one value name per role, summaries and first-line help, three hand-written usage
  quotes), then G-LANE (the lane wrapper, its registry and exemptions, its wiring). Covers
  C-001 to C-006, C-015 to C-018, C-020 to C-022; S-001 to S-004, S-012 to S-017, S-020.
- GT: D3 (the schema-terms test, the reworded descriptions, the website rules), then the bound of
  the bundle metadata version. Covers C-007 to C-009, C-019; S-005, S-006.
- DW: D5 (guides), then D6 (explanation, integration, publishing, `reference/env-composition.md`),
  then one sentence in the trust policy guide. Covers C-010, C-011, C-026; S-007, S-008, S-021.
- RR: G-RELRULE (the contract ADR amendment and the release rule). Covers C-012; S-009.
- XC: X-CAND (the candidate fetch classified by cause), then SIGN-CARRY (two carry-overs under the
  signing code). Covers C-013, C-014; S-010, S-011.
- TW: TRUST-WARN (the unknown-key detector, the warning when `ocx.toml` is loaded, the warning on
  the verify path, the description of the project `from` node). Covers C-023 to C-025, C-027;
  S-018, S-019.
- INT-3: the regeneration, the surface golden, the lane's known-findings file, the ledger, the
  counts and the integration gate.

Already done in earlier phases, so no step here:

- `cli.json` carries `value_name`, `aliases`, `stability`, `deprecated`, `config_key` and `removed`
  (phase 2); the surface exporter reads them. The test class table already names `surface`
  (`test/lint/test_contract_baseline.py`), and rotation copies every golden.
- Rotate-all, the rotation-only commit check, the ledger union merge, the class table and
  `KNOWN-MISSES.md` are code and exist; G-RELRULE only writes their ADR and rule text.
- The proxy 407 classification, its kinds, slugs, exit rows and the first-fetch test landed in
  phase 2; X-CAND covers the one path they missed. The signing 407 classification landed too.
- The rename passes of phases 1 and 2 swept most of the guides and pages: D5 and D6 touch only the
  residue their briefs list. The glossary row `stability level` and the renamed key `toolchain_tree`
  exist; no `toolchain_home` key remains in any golden.

### Out of Scope

- Every package of phases 4 and 5 (G-CASES, RECAPTURE, D7, SWEEP, the consumer packages, WS7) and
  the consumer repositories.
- Any runtime opt-in for experimental commands. The level is a label.
- A warning for an unknown key in the user and system `config.toml` files (the limit of O26). The
  managed fleet payload never warns, because an older OCX must read a newer payload quietly. There
  is no opt-in switch for the warning.
- Closing the tolerant input objects (the project trust nodes, the index wire, the v1 patch
  descriptor): the readers stay tolerant and the schemas stay open (R31, R11).
- `.claude/rules/subsystem-interface-contract.md` (D7, phase 4), the case table of the lane
  (G-CASES), and the template-owned `taskfiles/baseline.taskfile.yml`.
- Any push beyond the one the Integration section names.

## Research

**Research artifacts:**
[`research_interface_freeze_alignment.md`](./research_interface_freeze_alignment.md) (naming rule,
rulings, kept deviations K1 to K10 and P1 to P9),
[`research_interface_freeze_renames.md`](./research_interface_freeze_renames.md) (the term list D5
and D6 search with),
[`research_interface_freeze_p3_steps.md`](./research_interface_freeze_p3_steps.md) (step briefs and
orchestrator corrections).

Read-only explorers checked every package against the tree at `278b43c22`. No explorer ran a build
or a test, so every "red today" statement and every line anchor comes from reading or from a
script over the committed files. The count of schema findings (178) comes from running the shipped
lint script at that head; the count of surface findings does not exist yet, because no surface file
does. The step-brief file opens with the corrections this plan applies: one owner per shared file,
the order inside a pipeline, the names a brief left open, and the items that move to INT-3. It also holds the briefs of BOUNDS, HELP and TRUST-WARN and the lane section corrected to the owner rulings of this phase.

## Technical Approach

### Architecture Changes

No new crate. New files:

```tree
crates/
  ocx_schema/src/surface.rs                    # the surface exporter (SF.3)
  ocx_schema/tests/golden/surface.json         # created by INT-3 only
  ocx_schema/contract/lane/vocabulary.toml     # the lane registry (SF.13)
  ocx_schema/contract/lane/exemptions.toml     # per-pointer exemptions and pins (SF.13)
  ocx_schema/contract/lane/known-findings.json # the shrink-only list, created by INT-3
  ocx_project/tests/candidate_fetch.rs         # the candidate fetch cases, public API only (XC.1)
  ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/   # corpus case (SF.4)
  ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/ # corpus case (SF.4)
  ocx_cli/src/app/help_tags.rs                 # the generated flag help tags (SF.8)
  ocx_trust/src/unknown_keys.rs                # the unknown-key detector (TW.1)
  ocx_project/src/trust_keys.rs                # the warning text, dedupe and notice (TW.2)
scripts/
  contract_lane.py                             # the lane wrapper (SF.12)
  tests/test_contract_lane.py                  # its tests (SF.12, SF.13)
test/lint/
  test_stale_report_spellings.py               # retired spellings in hand-written pages (DW.1)
website/tests/
  schema-terms.test.mjs                        # glossary terms in schemas (GT.1)
```

The new tests of CLI-PH and G-SURFACE go into `crates/ocx_schema/tests/cli_fields.rs`, which exists
and has its `rust_test` target, so no build file changes for them. The tests of BOUNDS go into
`crates/ocx_schema/tests/schema_outputs.rs`, the `tests` module of `crates/ocx_sdkgen/src/compat.rs`
and the compat corpus; the tests of HELP go into `crates/ocx_cli/tests/help_surface.rs`; the unit
tests of TRUST-WARN are inline in the two new modules, and its five acceptance cases go into three
existing modules. None of them needs a new build file or a new map row.

**Bazel test target.** Every file under `crates/<crate>/tests/*.rs` has an explicit `rust_test`
target in that crate's `BUILD.bazel` and one row in `crates/TEST_TARGET_MAP.toml`. The one new test
file, `crates/ocx_project/tests/candidate_fetch.rs`, needs both. No pipeline owns the build file, so
INT-3 adds the target (copied from the stanza of an existing integration-test target) and the row
in one commit; `bazel:build:drift` holds the row count equal to the target count. The new lint
module is collected by pytest and needs only the `test/LINT_FLOOR` count; the website test is listed
in `website/package.json` (GT.1) and has no Bazel target; the lane tests live in `scripts/tests`.

### Key Decisions

| Decision | Rationale |
|----------|-----------|
| Six pipelines, each a chain in one worktree, all in wave 1. | The file sets are disjoint and no pipeline needs another's commits. Packages that share a file or an order sit in one chain. |
| SF is one chain: CLI-PH, G-SURFACE, BOUNDS, HELP, G-LANE. | The surface file is built from the same export value as `cli.json`, so CLI-PH (which changes a value of it) and the `since` field come first. BOUNDS edits `crates/ocx_schema/src/lib.rs`, which SF owns, so it follows the surface steps. HELP edits the body of `ocx_command()` in `crates/ocx_schema/src/cli.rs`, which SF owns, and it checks its work with the surface exporter. Both precede the lane, so the lane is triaged on bounded goldens and on the real help text. The lane reads the surface file, so G-LANE comes last (parent plan). |
| RR runs in wave 1, not behind SF. | The ADR text names files the lane creates; this plan fixes those names, INT-3 greps them, and the step test reads headings only. G-LANE cites no anchor that RR adds. |
| XC chains X-CAND and SIGN-CARRY although their files are disjoint. | Both are small. One chain keeps the number of worktrees low, of which three run at once. |
| No pipeline owns a hub or generated file. | The goldens (the surface golden included), the SDK golden, `ledger.toml`, `known-findings.json`, `detail_rows.txt`, generated reference pages, `Cargo.lock`, the floors, the target map and `crates/ocx_project/BUILD.bazel` would conflict in every merge. A step regenerates what its test reads, runs it, then restores the file with `git checkout -- <path>` before it commits. INT-3 regenerates once. No pipeline head passes `contract_lint`, the compat gate, a golden test or the real-golden case of `schema-terms`. |
| The lane wrapper never imports the vendored scripts. | It runs each as `python3 -B -I`, so a change of a vendored script cannot break an import, and its exit 2 is passed through, not mapped to 1. |
| The ratchet key is (rule, tool, file name, pointer or command and flag), never the message. | Messages hold counts that change when a finding is fixed elsewhere. |
| `known-findings.json` starts empty and holds no help-text finding and no finding whose fix moves a gated golden. | Correction 15 and R30: such a finding is fixed in 0.7.0 or kept as a lane row with a decision anchor, never listed. A test holds the file to that. |
| The candidate-fetch cases live in a new integration-test file over the public API. | The phase 2 pattern used the inline mock, but the plan's evidence must name a dedicated test file, and `resolve_lock`, `ResolveLockOptions`, `ProjectConfig` and `Index::from_impl` are public. |
| D6 reuses the D5 lint module for its red test. | The brief had only a grep. One table of rows (files, pattern, why) gives D6 a test, and file-scoped rows keep the config-value sentences that must stay unmatched. |
| The bundle metadata version bound is a GT step (GT.5). The `from` description of the project schema is a TW step (TW.4). The trust guide sentence is a DW step (DW.5). | BOUNDS would edit `bundle.rs` and `crates/ocx_project/src/config.rs`, files that GT and TW edit for other reasons, and `pin-signer-identity.mdx`, which DW owns. One owner per file keeps TW and GT in wave 1; each moved edit carries its own inline or lint test. |
| The tags are generated by one pure function over the command tree, not typed into help strings. | One source, the variable table and the config key table (O28). A hand-typed tag drifts from the table. |
| The unknown-key detector walks the parsed TOML against known-key lists beside the types. | `serde_ignored` cannot see inside the internally tagged signer type and gives no path for `package verify`, which reads `ocx.toml` through a trust-only parse. A test ties each list to the serialized field names of its type. |

### Execution limits

- At most 3 chains run at once (disk space). Start SF (critical path), GT and XC, then DW, RR and
  TW as chains finish.
- Each worktree has its own cargo target directory. Never share one `CARGO_TARGET_DIR` between
  worktrees: a shared directory links the wrong crate.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off (`CARGO_PROFILE_DEV_DEBUG=0`).
- No step runs `task verify`, `task verify:scoped` or a workspace-wide `cargo test`.
- A step that needs a file outside its pipeline's file set returns `infeasible`.
- Every step commit has a Conventional Commit subject; the step gives it. A commit written by the
  plan tool as `docs(plan):` is recomposed as `chore:` at finalize.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on the files it
  edits before it commits.
- A cargo test command has one filter before `--`; several filters go after it.
- Every step runs on the standard model class. The wide steps run at high effort: SF.3, SF.5,
  SF.8, SF.9 and SF.13. A harder model is chosen by counter only: the same step failed twice on the
  standard class.
- Before execution, register the plan: `ln -s ../../artifacts/plan_interface_freeze_p3.md
  .claude/state/plans/plan_interface_freeze_p3.md`. The step commit command looks there.

### Effects on versions and generated documents

INT-3 works from this table. Phase 3 changes no report key, so no report root moves.

| Package | Effect | What INT-3 checks |
|---------|--------|-------------------|
| CLI-PH | 22 `config_key` values in `cli.json` change from `<name>` to `{name}`; the field doc gains a sentence (`cli-schema.json`). | The diff of both goldens holds only those changes. No ledger row: `config_key` is new in 0.7.0 and absent from the baseline. |
| G-SURFACE step 1 | The `deprecated` object of `cli.json` gains `since`. | An added key; the gate asks for no row. `cli-schema.json` changes with it. |
| G-SURFACE step 2 | A new golden kind `surface`, golden-only. | `surface.json` created with its `golden_schemas.rs` row; no baseline row until the rotation, which copies it. |
| D3 | 49 baseline pointers get a reworded description (reports 48, errors 1); nine golden kinds and the SDK golden change; the `launcher exec` summary changes with one word. | One `doc` row per reworded pointer that survives from the baseline, pasted from the gate; the existing `semantic` row of the launcher pointer stands. A pointer with no baseline node needs none. |
| G-LANE | Lane files only. | `known-findings.json` created from the lane run on the merged goldens. |
| X-CAND, SIGN-CARRY, RR, DW | None. | No slug is added, so `detail_rows.txt` stays. |
| BOUNDS (SF.4 to SF.7) | Every integer node of the published schemas gains its upper bound; `format: uint*` leaves the index and metadata kinds; the errors `schema_version` becomes the constant 2; six URL keys of `reports` gain `format: uri` and two timestamp keys gain `format: date-time`; 98 tag and field nodes gain a description; the reports root gains a title and a description. The goldens of reports, errors, vendor-manifest, execution-record, index, metadata, patch-v2, config, config-v2, project and project-lock change; the SDK golden is expected not to move. | One `doc` row per baselined described node (about 51 tag nodes of `reports`); about four `B06` rows for `format: uri`; no row for a bound equal to the type's own limit, which the gate reads as no change. The two `B06` rows of the 255 bound are in the next row. |
| GT.5 and the `ExitCode` bound of SF.5 | `BundleMetadataVersion` and the errors `ExitCode` state 0 and 255 (O30). | The 255 narrows two nodes that have no baseline bound, so the gate asks for one `B06` row at `/$defs/BundleMetadataVersion` and one at `/$defs/ExitCode` of the errors document. No version moves: every root that reaches them is already at baseline + 1. INT-3 pastes both. |
| HELP (SF.8 to SF.10) | The `help`, `long_help`, `summary` and `value_name` text of `cli.json` changes on many rows; the surface golden and the command reference pages follow. The gate reads none of these keys. | No ledger row and no version move. INT-3 regenerates the golden, the SDK golden and the pages; the environment reference is expected to stay as it is. |
| TRUST-WARN | None: no type, doc comment or published schema text changes except the `from` description of TW.4, in the project kind, which is an input document the gate does not read. | No row. The unit and acceptance counts rise (INT-3). |
| Every root | None moves. | The errors document is still at version 2 and no report root is past baseline + 1. |

### Lane findings at the head

Parent plan correction 15 holds: every finding of the shipped lint scripts is fixed in 0.7.0 or
kept as a lane row with a decision anchor before the tag. `known-findings.json` starts empty. It
may hold only a finding whose fix moves no gated golden and is not help text (R30). The design
note that seeded 157 naming findings predates the rename passes. At the head the schema lint
reports 178 findings over 12 documents and JDOC-NAME-16 is 0. A scratch run of the intended
passes (BOUNDS and TW.4) over copies of the goldens removes 90 of them and adds none: 88 are
left, and the table below answers each. The surface lint has no count at the head, because no
surface file exists. A help-walk dump gave about 110 findings and a stand-in built from `cli.json`
gave about 200; SF.13 records the real counts after HELP, and INT-3 the counts on the merged head.

"Fix" names the pipeline and step that does the work. "Lane row" means a row in
`lane/vocabulary.toml`, `lane/exemptions.toml` or the class table that moves no golden; the lane
files are written by SF.13 and the class table row by SF.13 too. A kept deviation is written to the
decision record as a pin marked `proposed`; an existing anchor needs no new pin.

Schema lint (178 findings: 90 fixed, 88 answered by lane rows):

| Rule | Count | Disposition | Anchor or work | Done by |
|---|---|---|---|---|
| JDOC-NAME-18 | 70 | Fix (R29) | Bounds pass in the generator, run for every kind including index and metadata; gate equivalence in `compat.rs`; hand-built nodes get their type's bound | SF.4 (gate), SF.5 (pass and `ExitCode`), GT.5 (`BundleMetadataVersion`) |
| JSCH-11 | 4 | Fix | The same pass: the `uint*` format is replaced by `minimum` and the bound on index and metadata (an adopted item, J14, that missed two kinds) | SF.5 |
| JDOC-NAME-13 | 2 | Fix | `format: date-time` on the index catalog `expires_at` and the lock `generated_at`; schema text only | SF.6 |
| JDOC-EVO-02 | 1 | Fix | The errors document `schema_version` becomes an integer constant 2 | SF.5 |
| JSCH-14 | 8 | Fix | Descriptions for the union tag nodes (one post-pass), the index nodes, the project `from` node, and a root title and description; `doc` ledger rows pasted at INT-3 | SF.7 (tags, index nodes, reports root), TW.4 (`from` node) |
| FAM-VOC-20 | 5 of 9 | Fix | `format: uri` on the `_url` report keys and on the prune index report `url` (adopted item J14, never landed); about four `B06` ledger rows at INT-3, no version bump expected | SF.6 |
| FAM-VOC-20 | 4 of 9 | Lane row, new pin (proposed) | The config keys `toolchain_dir` and `cache_dir` stay bare strings: they accept `~` and relative paths, which no shared path definition describes | `exemptions.toml`, SF.13 (pin K11) |
| JDOC-NAME-06 | 41 | Lane row (one pin row) | Existing anchor: the contract decision record's "Representation subset" (a tagged union is constant arms plus one unknown-variant arm) and R6, R10, R11 for the published `kind` key; no schema form clears it. A schema-lint pin has no narrower scope than `all`, so the pin states the loss: a new union without a constant tag goes unseen by this rule | `exemptions.toml`, SF.13 |
| JSCH-12 | 1 | Lane row (one exemption at `/reports`) | Existing anchor: the contract decision record says the reports root convention is one-way once published | `exemptions.toml`, SF.13 |
| JSCH-08 | 2 (ShellConsent) | Lane row | Existing anchor: the consent carve-out (closed by ruling, reader and schema agree) | `exemptions.toml`, SF.13 |
| JSCH-08 | 8 (project trust nodes) | Lane row | Anchor: R31 and the fleet forward-compatibility decision; the reader has accepted unknown keys there since 0.6.8 | `exemptions.toml`, SF.13 |
| JSCH-08 | 6 (index) | Lane row | Anchor: R11 (the index wire as published); the schema is derived from the tolerant reader and does not model keys outside writers emit | `exemptions.toml`, SF.13 |
| JSCH-08 | 2 (patch) and JDOC-SHAPE-09 (patch) | Class table row | The v1 patch descriptor is reclassed as an input document read by many versions (direction `input`, class `input-fleet`), which is what the Rust gate already assumes; clears three findings. `input-fleet` is already in the class set of `test/lint/test_contract_baseline.py`, so that test needs no edit | `contract.toml`, SF.13 |
| JDOC-SHAPE-09 | 1 (index `ephemeral`) | Lane row | Anchor: R11; 0.6.8 writers omit the key and the byte-exact fixtures pin it | `exemptions.toml`, SF.13 |
| JDOC-NAME-01, SEAM-03, SEAM-04 | 10, 6, 1 | Lane rows | Existing anchors: pin K4 (the hyphen keys of `ocx.toml`; SEAM-04 is the same key `no-patches`) and the waiver for `os.features` and `os.version` | `exemptions.toml`, SF.13 |
| JDOC-NAME-10 | 6 | Lane rows | A vocabulary flag row for `--no-verify`, the orphan list (pin P7), and exemptions anchored on R6 and R10: the keys are released and echo the policy variables | `vocabulary.toml` and `exemptions.toml`, SF.13 |

The 88 left after the two fixes are 41 (JDOC-NAME-06), 18 (JSCH-08), 10 (JDOC-NAME-01), 6
(JDOC-NAME-10), 6 (SEAM-03), 4 (FAM-VOC-20), 2 (JDOC-SHAPE-09) and 1 (JSCH-12). The schema lint
has no row-count rule: only the surface lint draws one (FAM-GATE-06), so a schema rule with many
pointers takes one exemption per pointer, and the reclassed patch row and the JDOC-NAME-06 pin are
the only other lane rows of the schema side.

Surface lint (counts are indicative, from a stand-in built from `cli.json`; the real counts come
from the surface file):

| Rule | Count | Disposition | Anchor or work | Done by |
|---|---|---|---|---|
| ARGS-CMD-02, ARGS-CMD-03, FAM-VOC-12 | 6, 32, 6 | Fix (R30): value names | One value name per role, plural for a repeatable operand. Residue that needs a grammar change on a released spelling (two meanings of `--registry` and `--tags`; four operands that differ in requiredness or repetition) is a lane row with a new pin (proposed); `--output` is covered by pin P9 | SF.9 (names); `exemptions.toml`, SF.13 (residue, pin K12) |
| ARGS-CMD-09 | 13 | Fix (R30): summaries | A summary uses its command's own verb; the three "Publish" summaries of the push commands first | SF.10 |
| ARGS-VAL-19 | 4 | Fix (R30) | Four first-line help edits | SF.10 |
| SEAM-16, SEAM-01 (unlinked names) | 54, 13 | Fix (R30, O28) | `[env: ...]` and `[config: ...]` tags; the variable row or the flag help links each bound variable | SF.8 |
| FAM-VOC-04b, FAM-VOC-03, FAM-VOC-06, FAM-VOC-09, ARGS-VAL-04, ARGS-CMD-06, ARGS-EVO-07 | 15, 1, 1, 1, 12, 2, 14 | Lane rows | Existing pins P1, P2, P3, P5, P7, P8 (each row cites the pin that names its flag or command) | `vocabulary.toml` (short letters, orphan flags, local verbs) and `exemptions.toml`, SF.13 |
| ARGS-CMD-01 | 2 | Lane rows | The rule's own registry of operand pairs: `package prune` (released operand) and `package import` | `vocabulary.toml`, SF.13 |
| ARGS-CMD-12 | 8 | Lane rows, new pin (proposed) | Commands without an inverse; an inverse may be added in 0.7.x as an addition | `exemptions.toml`, SF.13 (pin K13) |
| FAM-VOC-24, SEAM-24 | 1, 1 | Lane rows, new pins (proposed) | `self setup --profile` names a shell profile file; `package install --select` is a switch | `exemptions.toml`, SF.13 (pins K14, K15) |
| ARGS-CMD-16, FAM-GATE-01 | 0 | None expected | Artefacts of a help-walk dump; recount on the real surface file and add no row unless a finding appears | INT-3 recount |
| Any other rule the real surface file shows (for example ARGS-VAL-10, ARGS-VAL-02, ARGS-VAL-06, ARGS-CMD-13, ARGS-CMD-04) | 5, 5, 3, 3, 1 | By policy | Help text: fix. A lane row with an existing pin: row. A grammar change on a spelling new in 0.7.0: fix it now, it is free before the tag. A grammar change on a released spelling: lane row with a new pin (proposed). An artefact of the exporter: fix the exporter | SF.13 for rows, INT-3 stops on a finding no row answers |

The HELP steps (SF.8 to SF.11) come before the lane steps in the same chain, so SF.13 triages the
surface after the help text is fixed: it writes the rows for what stays and no row for a help-text
finding. A row that matches nothing is a FAM-GATE-05 finding and a finding with no row draws the
lane red; INT-3 item 7 runs the lane over the merged surface and corrects both lane files before it
writes `known-findings.json`.

The proposed pins, listed once, are the rows marked "new pin (proposed)" and the residue of the
value-name row: K11 (FAM-VOC-20 for `toolchain_dir` and `cache_dir`), K12 (the residue of
ARGS-CMD-02, ARGS-CMD-03 and FAM-VOC-12), K13 (ARGS-CMD-12), K14 (FAM-VOC-24) and K15 (SEAM-24).
SF.13 writes each to `adr_interface_freeze.md` with the marker `proposed`, its rule and its count;
a test lists them; the phase report gives the owner the list; the review or INT-3 flips each to
ruled or removes it once the owner rules.

### Orchestrator rulings

Rulings win over a brief that says otherwise. The step-brief file records each one in its
corrections block. R24 to R28 and O1 to O15 of the phase 2 plan
([`plan_interface_freeze_p2.md`](./plan_interface_freeze_p2.md)) stay in force. O16 and O17 come
from the phase 2 hand-over; O18 to O25 are this plan's first draft and O23 is rewritten below; R29
to R31 are the owner's rulings of this phase; O26 to O30 follow from them and O31 to O34 are this
plan's own. Every O ruling is an orchestrator decision open to the owner's overruling.

**Owner rulings of this phase**

- **R29 (integer bounds).** All 70 integer nodes the schema lint flags (JDOC-NAME-18) get an upper
  bound from one generator pass. The compatibility gate treats a bound equal to the type's own limit
  (4294967295 on a former `uint32`) or the JSON-safe limit (9007199254740991 on a former `uint64` or
  `uint`) as no change, as it already does for `minimum: 0`. No ledger row and no version bump come
  from the bound, except the two hand-built nodes of O30, which get their real bound 255 and cost
  two `B06` rows and no version move. No written byte changes.
- **R30 (help text).** Every lint finding whose fix is help text is fixed in 0.7.0: value names,
  summary wording, and the `[env: ...]` and `[config: ...]` tags in flag help. This supersedes the
  parent plan line that left `[env: ...]` tags to 0.7.x. The shrink-only known-findings file does
  not hold help-text findings; correction 15 of the parent plan stays as written.
- **R31 (unknown keys in trust tables).** In 0.7.0, OCX warns on stderr when a `[trust]` table of
  `ocx.toml` holds a key it does not know. The reader stays tolerant and the published schema stays
  open. The false code comment that says the published schema catches such typos is corrected.

R30 supersedes the line of the parent plan, [`plan_interface_freeze.md`](./plan_interface_freeze.md)
section 3, that left the `[env: ...]` tags to 0.7.x, and the matching phrase of the decision
record. SF.13 removes the phrase from [`adr_interface_freeze.md`](./adr_interface_freeze.md) and
INT-3 removes it from the parent plan. Correction 15 of the parent plan stays as written.

**Orchestrator decisions on R29 to R31**

- O26: The R31 warning covers the project file `ocx.toml` only, as the ruling names it. The managed
  fleet payload never warns (an older ocx must read a newer payload quietly). The user and system
  config files are not covered in this phase; the plan names that as a limit.
- O27: The R31 warning is plain text on stderr, once per process and file, never on stdout, never
  an error, and does not change an exit code. It names the file, the table path and the key, and says
  the key is ignored. It prints no value.
- O28: The R30 tags are generated from one source, the variable table and the config key table, and
  appended to the flag help when the command tree is built; they are not typed by hand into each
  help string, unless discovery shows the generated form cannot satisfy the lint.
- O29: A released operand keeps its id (parent plan correction 6). R30 changes value names only.
- O30: The integer bound on a node that holds an exit code is 255, and on the bundle metadata
  version 255; the errors document `schema_version` is closed by a constant (see the table). Open to
  the owner's overruling: the JSON-safe limit on both nodes would cost no row.

**Orchestrator rulings carried from the first draft**

- O16: The candidate fetch of the project resolver classifies a registry client failure by cause,
  like the first fetch: an authentication failure exits 80, a proxy refusal exits 80 with
  `registry_proxy_auth_failed`, a transient failure exits 75, anything else stays 69.
- O17: `cli.json` spells a user-chosen segment with braces in every field, as the released variable
  rows do: `config_key` becomes `sigstore.{name}.rekor_upload`, `sigstore.{name}.rekor_url` and
  `sigstore.{name}.trusted_root`. The website reference keeps its `<name>` headings. This settles
  the two placeholder forms that O15 of the phase 2 plan left open.
- O18: The release that opened a deprecation window is a field of `cli.json` (`since` in the
  `deprecated` object, value 0.7.0, from a constant beside the removal release). The surface
  exporter stays a pure function of the export value.
- O19: A command with several output modes is collapsed to one in the surface file, in the order
  `report_then_fail`, `report`, `stream`, `passthrough`, `empty`; `shell_stream` reads as `stream`
  and `raw_document` is ignored when a `report` exists. Any command that can print a JSON document
  stays visible to the sample lint. The exporter's module doc states the rule.
- O20: Arg-level aliases are not in `cli.json`: they are listed as lost fields. Command aliases are
  recovered and named in `recovered_fields`.
- O21: `entrypoints_dir` of the vendor manifest (an unreleased launch-record key, read by
  `ocx_launch`) goes to the `ALLOWED` map of the schema-terms test, with the reason that it names the
  on-disk directory `entrypoints/`. A rename would be a wire change outside this phase.
- O22: A not-found bucket on the candidate fetch stays `registry_unreachable` (69), as O16 reads
  literally: the digest fetch just succeeded, so a missing manifest is a race, not a missing tag.
- O23: Triage policy of the lane. The known-findings file starts empty or holds only a finding whose
  fix moves no gated golden and is not help text. A kept deviation is a lane row with a decision
  anchor, never a known finding. More than three exemption rows for one rule and tool draw the
  lane's own row-count finding: use a pin row scoped as narrowly as the script allows (a document or
  a command path), not `scope = "all"` where a narrower scope exists. Every new pin is marked
  `proposed` in the decision record until the owner rules. The phase report lists them. The plan's
  two earlier open questions are answered by R29 and R30 and by the tables of "Lane findings at the
  head"; the plan carries no open question on the lane.
- O24: RR runs in wave 1, not behind SF, and its ADR text names the lane by the names this plan
  fixes: `task contract:lint`, `scripts/contract_lane.py`, and `vocabulary.toml`, `exemptions.toml` and
  `known-findings.json` under `crates/ocx_schema/contract/lane/`; INT-3 greps that each exists.
- O25: INT-3 owns `known-findings.json` and the surface golden, and seeds the first by
  `scripts/contract_lane.py lint --emit-known` after the merges.
- O31: Files that change owner so that the pipelines stay disjoint. The bound of the bundle metadata
  version edits the `json_schema!` body in `bundle.rs`, a file GT edits for descriptions, so it is
  GT.5 with an inline test. The description of the project `from` node edits
  `crates/ocx_project/src/config.rs`, a file TW edits for the warning, so it is TW.4 with an
  inline test. The trust guide sentence edits `pin-signer-identity.mdx`, a page DW owns, so it is
  DW.5. The tests of SF.5 and SF.7 leave those two nodes out; the schema lint run at INT-3 proves
  them.
- O32: HELP is four steps of the SF chain (SF.8 to SF.11), not a pipeline of its own. The plan
  lint refuses two pipelines that share a file even when one depends on the other, and HELP edits
  the body of `ocx_command()` in `crates/ocx_schema/src/cli.rs`, a file SF owns. In the chain it
  also runs after the surface exporter (SF.3), which it needs to count its findings, and before the
  lane steps (SF.12 to SF.14), so that the lane is triaged on the real help text. HELP does not take the `launcher exec` about text from GT: `launcher.rs`
  is not in its file set, and GT.3 changes one word of it. TW needs nothing and runs in wave 1; it
  does not wait for DW, because its guide sentence is DW.5.
- O33: `package test --script` takes the value name `PATH`, like every other use of the flag, so
  its usage line loses the `|-` hint; the long help keeps the sentence about standard input.
  `package test --output` keeps `OUTPUT` (pin P9).
- O34: The trust-key notice goes through the existing `ocx_util::diagnostic_warn!` path, like every
  other project-file notice: on the commands that evaluate an environment for a child process or a
  prompt (the quiet list in `crates/ocx_cli/src/app.rs`: `exec`, `shell state`, the launcher and the
  rest of that list) it is logged at debug level and not printed, so a shell prompt or a launcher
  call does not repeat it. Open to the owner's overruling.
- O35 (integration, 2026-12-13): the vendored schema lint offers no pin scope narrower than `all`, so a pin for a rule with more than three kept places stops the lane from seeing a new violation of that rule anywhere. For the rules whose kept places are a finite released set (`JDOC-NAME-01`, `SEAM-03`, `JDOC-NAME-10` and, by O37, `JSCH-08`), the wrapper `scripts/contract_lane.py` therefore runs the lints a second time without the pins and compares the findings of those rules with the committed list `lane/pinned-findings.json`: a finding that is not listed fails the lane and names its rule, and a listed finding that is gone fails as stale. A pin for a systematic deviation (`JDOC-NAME-06`) has no list. Where the vendored grammar does offer a narrower scope, the narrower scope is used and no list is needed: the surface lint scopes a pin to a command, so `ARGS-CMD-12` is eight command-scoped pins. Integration also removed two pins that were artefacts of the surface exporter (`ARGS-VAL-10`: an operand was marked as a flag with an optional value; `ARGS-VAL-02`: the override pair of a `--no-X` switch was not exported), so the proposed pins are K11 to K17, seven in all. Open to the owner's overruling.
- O36 (integration, 2026-12-13): the compat gate reads an added bound as no change for every integer format of the baseline node, not only `uint32`: 255 beside `uint8`, 65535 beside `uint16`, and both limits of `int32`. Step SF.5 bounds those nodes, and R29 names the type's own limit. The JSON-safe limit (2^53-1) reads as no change only where the baseline node has no narrower limit of its own (no format, or a 64-bit format): beside `uint8`, `uint16`, `uint32` or `int32` it is a widening and a finding.
- O37 (integration, 2026-12-13): `JSCH-08` (the closure rule for a document read by many versions) joins the pinned list of O35. Its kept places are a finite released set (objects of `ocx.toml` and of the index wire that stay open), and the closure of an object in such a document is a decision per place: a new object that the rule flags fails the lane, and closing a listed one fails as stale until the list is regenerated.
- O38 (review call 1, 2026-12-13): the surface file marks every internal command `hidden`, also `shell state`, which the help of its parent lists. The surface lint then does not judge plumbing that carries no stability promise. The section "Surface file mapping" of the contract decision record states the difference from `cli.json`, which keeps `hidden` and `stability` apart.
- O39 (review call 1, 2026-12-13): `PruneIndexReport.url` keeps `format: uri` (C-017), and the report writes a valid URI: a `file:` index base whose path holds a space or a non-ASCII character is written percent-encoded. Every other value is unchanged, so no report key and no released value of an `https` index moves. The alternative, dropping the format and its ledger row, would leave the one URL key of the reports without a format.
- O40 (review call 1, 2026-12-13): C-020 reads "every repeatable operand except the trailing command" (`ARGV`, `COMMAND`), which is what the guard tests; the quote check also reads argument help.
- O41 (review call 1, fix round, 2026-12-13): the surface file keeps leaving out conditional requirements and required groups. Its schema has no field for them, and `required: true` on an argument that is required only without another one would be a false statement. Two lint results rest on this and the contract decision record names them: `ARGS-CMD-01` stays silent on `package prune TAGS`, and the `ARGS-CMD-03` exemption for `patch test BASE-ID` states the conditional requirement in its reason.
- O42 (review call 1, fix round, 2026-12-13): the path of a `file:` index base in the prune report is escaped only where a byte is not legal in a URI (control bytes, space, quotes, brackets, braces, `%` and non-ASCII), so the redaction marks `***@` and `?***` stay readable. This narrows O39; the value is a valid URI either way.

## Component Contracts

- **C-001** Surface document. `schema_for("surface")` returns one document built from the same export value as `cli.json` (a pure function of it: no version, no clock, no host). Its command paths equal the paths of `cli.json` and each command's argument ids match. Every command and argument carries a provenance entry for every field it holds, all `native`, and the extractor block names the fields it lost (`delimiter`, `exit_codes`, `negates`, arg aliases) and recovered. An internal command or flag is hidden with an `internal` retirement row, never `stability: internal`; the experimental ones carry `stability: experimental`. `login --verify` is a `window` retirement row with `since` and `removal`; a tombstone is a `removed` row; no row names an environment variable. Values map to the surface grammar (dashes on `short` and `long`, zero-based `position`, `value_type` words, `value_optional`). A multi-mode command collapses by O19. The binary prints it as JSON with no `$id`. At INT-3 a golden row pins its bytes.
- **C-002** One placeholder form and a window release. No `config_key` of `cli.json` contains `<` or `>`: a user-chosen segment is written `{name}` (`package sign --rekor-url` has `sigstore.{name}.rekor_url`), as the variable rows write `OCX_AUTH_{REGISTRY}_TYPE`. The key test maps braces back to the heading form the config reference uses. The `deprecated` object of a flag in a window carries `since` (`0.7.0`) beside `replacement` and `removal`.
- **C-003** Lane wrapper and ratchet. `python3 -B -I scripts/contract_lane.py lint` runs each vendored lint script's self-test first, then the surface lint over the surface golden and the schema lint over the class table, each with the lane vocabulary and exemptions. It exits 1 when a finding is not in `known-findings.json` and when a listed finding is no longer produced (both lists printed), 0 when the sets are equal, and 2 when a script exits 2 or crashes or the known file is malformed. A missing known file reads as an empty set. The key ignores the message. `--emit-known` prints the known-findings content for the current findings and exits 0. A planted camelCase key in a schema fixture exits 1 naming JDOC-NAME-01.
- **C-004** Lane registry. `vocabulary.toml` registers `ocx` with its env prefix, short letters (each with a reason), the orphan `--no-*` flags (pin P7), a flag row for `--no-verify`, local verbs, aliases, operand pairs, the 11 error kinds and the JSON vocabulary. `exemptions.toml` holds the `os.*` waiver rows, the hyphen keys under pin K4, the `no_*` booleans under R6 and R10, the consent, trust, index and `ephemeral` rows and the reports root row named in "Lane findings at the head", the one JDOC-NAME-06 pin with its loss stated, and one row per kept surface deviation with its anchor. The class table row of the v1 patch descriptor is reclassed to direction `input`, class `input-fleet`. Every exemption's decision file exists and every `#anchor` it cites is a heading of that file. Every new pin is marked `proposed`. The wrapper run against the committed lane files, a fixture surface file and fixture schemas in a temporary directory exits 0 or 1, never 2; the run on the real goldens is INT-3's `task contract:lint`.
- **C-005** Lane wiring. `task contract:lint` exists, is reachable from `task ci:lint` through the phase 1 group, is named in the `task verify` summary and the lint phase of `taskfile.yml`, and appears in the taskfile rule (phase 1 list and the `contract:` row, whose stale rotate sentence is corrected). A planted camelCase key in a golden copy makes it exit 1.
- **C-006** Correction 15 holds for every finding class. Each finding of the schema lint and the surface lint at the merged head is fixed by a pipeline (BOUNDS, HELP, TW.4), answered by a lane row with an existing anchor, or answered by a lane row with a new pin marked `proposed`. `known-findings.json` starts empty. A test holds it free of every help-text rule and of every rule whose fix moves a gated golden, each rule in an explicit set with its reason. The two tables of "Lane findings at the head" are the plan's record of the classes.
- **C-007** Schema terms. `website/tests/schema-terms.test.mjs` reads every `description` and `summary` string of every golden and every `properties` key of the OCX-written documents (reports, errors, vendor manifest, execution record) and fails on a glossary avoid form. Published keys sit in an `ALLOWED` map keyed `document:pointer`, each with a reason that cites R11 or O21; the ten `entrypoints` pointers and `entrypoints_dir` are in it. A planted description and a planted key go red then green; reader floors (descriptions at least 3600, keys at least 1550, avoid forms at least 90, goldens at least 14) fail a reader that stopped. The test is in the `website:test` list.
- **C-008** Reworded descriptions. After regeneration no golden description holds an avoid form (92 hits in 49 distinct strings at the head reach 0). Only doc text and `json_schema!` description strings change: no identifier, attribute or serde name moves, and no span of a code mark crosses a line. The compat gate asks for exactly one `doc` row per reworded pointer that survives from the baseline, and the `launcher exec` summary says entry point.
- **C-009** Glossary tie in the rules. `subsystem-website.md`, `docs-style.md` and the vocabulary page name `schema-terms` and its `ALLOWED` map, and the vocabulary page names the render marker file `render_marker.json`.
- **C-010** Guides. No guide holds `verified_by`, `deduplicated[]`, a `drift` field of a layer entry, a `reason` key of a blocked successor, a launch record "of kind", the claim that an unrecognized `OCX_NO_MODIFY_PATH` value is read as false, or the claim that a bad `OCX_` variable of the update section is logged at debug level; they say `signer_identities`, `deduplicated_repositories[]`, a `status` field, `message`, a `type` tag and exit 78. `test_stale_report_spellings.py` holds the list with a positive control and a reader floor.
- **C-011** Other pages. No page of `explanation`, `integration`, `publishing` or `reference/env-composition.md` holds `aliases_written`, `rekor_log_index`, `summary.verification`, `login --no-verify`, `select(.namespace`, the exit 69 for a dropped forge connection, `verified_by`, the status `cached` of a pull dry run, the status `absent` of a pruned tag, a launch record "of kind" or the clean report kind `launchers`; they say `default_tags_written`, `transparency_log_index`, `verification`, `--no-probe`, `integration_key`, exit 75 (a proxy refusal is 80), `signer_identities`, `unchanged`, a record whose `type` is, and the kind `launcher`. No page says an invalid public `OCX_*` value is ignored or warned about; the five pages say it exits 78. The config-value sentences that stay (`proxy-and-ca.mdx`, the `[update]` file section) remain.
- **C-012** Contract ADR and release rule. The ADR has an "Amended by" line, the contract-scope table gates the persisted documents from the 0.7.0 baseline by class, `### Rotate-all` and `### Two lanes` headings, the representation-subset lines for the reports root, `format: uint*` and `x-extensible-enum`, and a supersede line after the "Retired names" bullet and after the flag-rename text. It does not claim input documents are break-gated. The release rule has a section "Contract baseline at a release" with the five steps in order: `release:prepare`, the `release.yml` dispatch, `contract:rotate TAG=v0.7.0` as its own commit, the review of `KNOWN-MISSES.md`, the `verify-deep.yml` dispatch.
- **C-013** Candidate fetch by cause. When the digest fetch of a tool succeeds and the candidate manifest fetch then fails, `resolve_lock` returns an authentication failure for a rejected credential and a proxy-auth failure (slug `registry_proxy_auth_failed`, exit 80) for a refused tunnel, each after exactly one manifest call and no retry; a transient failure and any other failure stay `registry_unreachable`, so the exit chain gives 75 and 69. Policy and trust refusals are decided first, as before.
- **C-014** Signing carry-overs. The doc of `resolve_sigstore_url_with_rules` says a caller outside tests passes the process proxy rules. Both Rekor requests go through one `send` that classifies the failure, so a proxy 407 on either returns `ProxyAuthRefused`; the test builds a request behind a loopback 407 proxy and passes it to `send`.
- **C-015** Integer bounds. For every published kind that holds integers (reports, errors, vendor-manifest, index, metadata, patch-v2, execution-record), `schema_for(kind)` has no `format` that starts with `uint`, and every integer node with no `const` and no `enum` states a `minimum` and a `maximum` of at most 9007199254740991. A former 32-bit node states 4294967295; a former 64-bit or size node states 9007199254740991; the exit code definition states 0 and 255. One generator pass serves every shape, `Deserialized` kinds (index, metadata) included. The errors `schema_version` is the integer constant 2, and the errors document stays at version 2. No byte OCX writes changes. The bundle metadata version is C-019.
- **C-016** Gate equivalence. The compatibility gate reads a `maximum` equal to the type's own limit as no change: 4294967295 against a former `uint32`, and 9007199254740991 against a former `uint64`, `uint` or a bare integer. It still reads a tighter maximum as `B06`: 255 against `uint32`, `uint64` or nothing, and 4294967295 against `uint64`. The compat corpus holds one case of each verdict (`non_break` and one `B06` finding).
- **C-017** String formats. The reports keys `url`, `*_url` that are strings without a `$ref` carry `format: uri` (`CiInfo.run_url`, `AnnounceReport.pull_request_url`, `ClaimReport.pull_request_url`, `PruneIndexReport.url`), and the strings named `*_at` without a `$ref` in the index and lock kinds carry `format: date-time` (`CatalogDocument.expires_at`, `LockMetadata.generated_at`). A scan test shows that no other property is matched by the name rule. The `Timestamp` fields of reports, which are a `$ref`, do not change.
- **C-018** Descriptions. In config, config-v2, project, metadata, index, reports and vendor-manifest, every string-constant tag property of a union arm and every unknown-variant arm has a non-empty description; the seven index nodes (`format_version` twice, `packages`, `deprecated_message`, `superseded_by`, `YankMarker.reason` and `.at`) have one; the reports root has a title and a description. With C-027 the description coverage of the schema lint is 100 percent in every kind it reads. The text uses the glossary terms; INT-3 proves it with `task website:test` (the `schema-terms` test) over the regenerated goldens, and no SF step runs that test.
- **C-019** Bundle metadata version. `BundleMetadataVersion` states `minimum` 0 and `maximum` 255 beside its constant; reading is unchanged.
- **C-020** Value names. In the built command tree every repeatable operand except the trailing command (`ARGV`, `COMMAND`; O40) has a value name that ends in `S`, no operand is named `IDENTIFIER`, and every long flag has one value name on every command that declares it, except `package test --output` (pin P9) and `--registry` (two meanings, pin K12). `package test --script` takes `PATH` (O33). No operand id and no flag spelling changes (O29). No long help, about text or argument help quotes a repeatable operand in the singular (`index update` quotes `ocx index sync <REGISTRIES>...`). The three hand-written pages that quote `ocx index sync` or `ocx index regenerate` spell the operand `<REGISTRIES>...`.
- **C-021** Help tags. The tree built by `app::command()` appends `[env: NAME]` to the first paragraph of the help and the long help of every flag that has a public variable named `OCX_` plus its upper-cased long name, and `[config: KEY]` to every flag that a row of the config key table names for that command path, the env tag first. The trailing period of that paragraph is dropped, so the short help still equals the first paragraph of the long help. A flag with neither has no tag. Every site that builds the tree (parse, completion, activate, `ocx_command()`) calls the function, so `cli.json`, the surface file and the reference pages carry the tags; the key tag shows the brace form (`sigstore.{name}.rekor_url`). Prose that only restates a tag is deleted; prose that states behaviour stays.
- **C-022** Summaries and first-line help. The summary of each of 13 commands opens with a word of its own verb row: the push commands open with "Push" and only `patch publish` keeps "Publish". `--jobs` and `config update --pause` show `(default: ...)`; `--predicate` and the `exec` operand state their bound without "at most" and "at least one". No default is added to a clap argument.
- **C-023** Trust key detector. `ocx_trust::unknown_keys::unknown_keys` returns the table path and the key of every key outside the known set of `trust`, `trust.policy[i]`, its scope table, and its keyless and key signers. Keys under `claims`, and the keys of a signer whose `kind` is unknown or missing, are never reported. A test serializes a fully populated value of each type and ties each known list to its field names. The comment that said the derive carries signer typo detection into the published schema says that the schema is open. The decision record `adr_trust_policy.md` no longer says the entry denies unknown fields, and the intro of the generated `reference/project-file.md` says an unknown key is a parse error except in a `[trust]` table, where it is ignored with a warning on stderr.
- **C-024** Warning on load. `ProjectConfig::from_str_with_path` prints, for each unknown key in a `[trust]` table, one line on stderr of the form `<file>: unknown key `<key>` in `<table path>` is ignored`. File, table and key are escaped for the terminal and no value is printed. At most 10 lines are printed per file, then one summary line, and each line is printed once per process. The parse result is unchanged: the file still loads, the exit code and stdout do not move, and the published schema stays open.
- **C-025** Warning on the verify path, and where it stays silent. `ocx package verify` reads `ocx.toml` through the trust-only parse and prints the same notice once; `ocx status` prints it once; stdout and exit code equal those of a file that spells the key right. The same text in the user or system `config.toml` (O26), in a managed fleet payload and under `claims` prints nothing. On the commands that evaluate an environment the notice is logged at debug level and not printed (O34): `ocx exec` on a project with a misspelled trust key prints nothing on stderr and its child output is unchanged.
- **C-026** Trust guide. `guides/pin-signer-identity.mdx` says that OCX warns on stderr about an unknown key under `[trust]` of a project `ocx.toml`, that the key is still ignored and that the user and system `config.toml` files stay quiet.
- **C-027** Project `from` node. The `from` node of a group tool in the project schema has a description.

## User-Experience Scenarios

| ID | Action | Expected outcome | Error cases |
|---|---|---|---|
| S-001 | A contributor runs `cargo run -q -p ocx_schema -- surface`. | One JSON document: every command path of `cli.json`, each argument with its provenance, the lost fields named. | An unknown kind still exits 1 and the message lists `surface` among the golden-only kinds. |
| S-002 | A contributor plants `"lazyMode"` as a property of a frozen schema and runs `task contract:lint`. | Exit 1, the finding names JDOC-NAME-01 and the file; the same task is part of `task ci:lint`. | On a clean tree the task exits 0. A vendored script that crashes makes the task exit 2, not 1. |
| S-003 | A contributor fixes a finding that sits in `known-findings.json` and runs the lane. | Exit 1 until the entry is removed, so the file only shrinks. | A new finding with no entry exits 1 as well. |
| S-004 | A tool reads `cli.json` for `package sign --rekor-url` and for `login --verify`. | `config_key` is `sigstore.{name}.rekor_url`; the `deprecated` row names `since` 0.7.0 and the removal release 1.0.0. | A tool that ignores unknown keys is unaffected: both are additions. |
| S-005 | A contributor writes "OCI identifier" in a doc comment that feeds a schema description. | `schema-terms` fails and names the document and pointer; "entrypoints" as a published metadata key stays allowed. | A test that read no description fails on its floor. |
| S-006 | A reader of `reports.json` or an SDK doc comment reads a description of an entry point or a rolling tag. | The words are the glossary's. | The word survives only as a published key, listed with its reason. |
| S-007 | A script author copies a `jq` filter from a guide or a publishing page. | The key names are the ones the reports carry (`signer_identities`, `default_tags_written`, `transparency_log_index`). | None. |
| S-008 | An operator reads the pages that describe an invalid `OCX_JOBS`, `OCX_LAZY_MODE` or `OCX_TOOLCHAIN_ACTIVATE` value. | Each says the command exits 78 and names the variable. | A config-file value that cannot be honoured still warns and the page says so. |
| S-009 | A release engineer follows the release rule. | Five steps in order; the rotation is its own commit and the only one that may touch `baseline/`. | Releases are workflow dispatches, never "the owner tags". |
| S-010 | A CI job runs `ocx lock` behind a proxy that answers the digest request and refuses the manifest request with 407. | Exit 80, `registry_proxy_auth_failed`, one manifest request, no retry. | A transient fault on that request still exits 75 and any other fault 69. |
| S-011 | A signing job runs behind a proxy that answers 407 to the Rekor upload or to the Rekor lookup. | Exit 80 with `sigstore_proxy_auth_failed` at either request. | A DNS failure of the Rekor host still exits 75. |
| S-012 | A schema author runs `cargo run -q -p ocx_schema -- index` and the same for `reports`. | Every integer node states a minimum and a maximum; no `format: uint*` is left; a 32-bit field states 4294967295 and a count states 9007199254740991. | The errors document states `schema_version` as the constant 2. |
| S-013 | A release engineer runs the compat gate after the bounds pass. | A bound equal to the type's own limit raises no finding and no ledger row. | A maximum of 255 on a `uint32` baseline, or of 4294967295 on a `uint64` baseline, is still a `B06` finding. |
| S-014 | A script author validates `ocx package announce --format json` with a strict validator. | `pull_request_url` and `run_url` are `format: uri`; `expires_at` of the index and `generated_at` of the lock are `format: date-time`. | A timestamp key that is a `$ref` to `Timestamp` keeps its own definition. |
| S-015 | A contributor runs `python3 -B -I scripts/contract_lane.py lint` on the merged goldens. | JSCH-14 and the other fixed rules produce nothing; every union tag and index field has a description. | A tag property with no description fails `published_descriptions_name_every_union_tag_and_root`. |
| S-016 | A user runs `ocx --help` and `ocx exec --help`. | `--jobs` shows `[env: OCX_JOBS]` and `--records-dir` shows `[env: OCX_RECORDS_DIR]` and `[config: records.dir]`; `cli.json` and the surface file hold the same text. | `--format` and `--platform` carry no tag. |
| S-017 | A user reads the usage line of `ocx pull`, `ocx index sync` and `ocx package sign`. | Repeatable operands read `NAMES` and `REGISTRIES`; the single operand of `package sign` reads `PACKAGE`; `--group` has one value name everywhere. | A single-valued operand such as `package announce PACKAGE` keeps its singular name. |
| S-018 | A user misspells `builder` as `buider` in `[[trust.policy]]` of a project `ocx.toml` and runs `ocx status` twice. | Exit code and stdout equal those of a correct file; one line on stderr names the file, `trust.policy[0]` and `buider`, and says the key is ignored. | The same typo in `config.toml`, in a managed payload, or a user-chosen key under `claims` prints nothing; `ocx exec` on the project prints nothing either (O34). |
| S-019 | The same user runs `ocx package verify` on a signed package. | The verification result and exit code do not change; the same line is printed once on stderr. | An unknown signer `kind` beside valid signers stays silent, as before. |
| S-020 | A user reads `ocx --help` for `config push`, `package push` and `patch push`. | Each summary starts with "Push"; `patch publish` still starts with "Publish". | None. |
| S-021 | A platform engineer reads "Policy fields" of the trust policy guide. | The page says that a project `ocx.toml` warns on stderr about an unknown key under `[trust]` and that `config.toml` stays quiet. | None. |

## Interface changes

Each change below is observable by a consumer or a contributor. The changelog line of each is the
commit subject, except the lane and the surface, which are `chore:` and carry none.

::::interface-change[A surface document built from the same value as cli.json]{#ic-surface-file surface=schema-golden kind=added compat=compatible}
| Kind | Served | Golden |
|---|---|---|
| `surface` | no (golden-only, like `cli` and `cli-schema`) | `crates/ocx_schema/tests/golden/surface.json`, created at INT-3 |

:::example[One entry of the surface file]{#ex-surface-file mode=pseudo shape=code}
```json
{"path": ["package", "sign"], "args": [{"id": "rekor_url", "long": "--rekor-url", "config_key": "sigstore.{name}.rekor_url", "provenance": {"long": "native", "config_key": "native"}}]}
```
:::
::::

:::evidence[The surface agrees with cli.json command for command]{#ev-surface-file level=contract source=planned result=not-run covers=ic-surface-file step=SF.3}
Test: the_surface_document_agrees_with_cli_json_command_for_command
Step SF.3 writes it in `crates/ocx_schema/tests/cli_fields.rs`. Its siblings in the same file prove the provenance, the lost fields, the retirement rows, the value grammar and the unknown-kind message of S-001.
:::

::::interface-change[task contract:lint fails on a planted key]{#ic-contract-lint surface=contract-lane kind=added compat=compatible}
| Task | Part of | Exit |
|---|---|---|
| `task contract:lint` | `task ci:lint`, `task verify` | 0 clean, 1 an unlisted finding or a listed finding that is gone, 2 a crashed script |

:::example[A camelCase key in a frozen document]{#ex-contract-lint mode=pseudo shape=cli}
```console
$ task contract:lint        # a golden holds the property "lazyMode"
JDOC-NAME-01 reports.json <pointer>: the key "lazyMode" is not snake_case
exit 1
```
:::
::::

:::evidence[A planted camelCase key reds the real schema lint]{#ev-contract-lint level=contract source=planned result=not-run covers=ic-contract-lint step=SF.12}
Test: test_a_planted_camelcase_key_reds_through_the_real_schema_lint
Step SF.12 writes it in `scripts/tests/test_contract_lane.py`; step SF.14 shows the task itself red once on a planted key.
:::

::::interface-change[cli.json spells a user-chosen segment with braces and names the release of a window]{#ic-cli-json-braces surface=cli-json kind=changed compat=compatible}
| Field | Before | After |
|---|---|---|
| `config_key` of `--rekor-url`, `--rekor-upload`, `--no-rekor-upload`, `--sigstore-trusted-root` | `sigstore.<name>.rekor_url` | `sigstore.{name}.rekor_url` |
| `deprecated` of `login --verify` | `replacement`, `removal` | adds `since` |

Both fields are new in 0.7.0 and absent from the 0.6.8 baseline, so no released reader sees a change.

:::example[A flag row with a templated key]{#ex-cli-json-braces mode=pseudo shape=code}
```json
{"name": "--rekor-url", "config_key": "sigstore.{name}.rekor_url"}
```
:::
::::

:::evidence[No config_key holds an angle bracket]{#ev-cli-json-braces level=contract source=planned result=not-run covers=ic-cli-json-braces step=SF.1}
Test: a_user_chosen_config_key_segment_is_spelled_with_braces
Step SF.1 writes it in `crates/ocx_schema/tests/cli_fields.rs`; step SF.2 writes `a_flag_in_a_window_names_the_release_that_opened_it` beside it.
:::

::::interface-change[The candidate fetch exits 80 behind a refusing proxy]{#ic-candidate-fetch-80 surface=exit-codes kind=changed compat=breaking}
| Fault on the candidate manifest request | Before | After |
|---|---|---|
| Proxy refuses the request with 407 | 69, `registry_unreachable` | 80, `registry_proxy_auth_failed` |
| The registry rejects the credentials | 69, `registry_unreachable` | 80, `registry_auth_failed` |
| A transient fault, or any other fault | 75 or 69 | unchanged |

The change is breaking for a script that reads exit 69 or the slug for these two faults, so the
commit subject says what moved and the exit freeze allows a failure to move to a specific code.

:::example[A lock behind a proxy that refuses the manifest request]{#ex-candidate-fetch-80 mode=pseudo shape=cli}
```console
$ HTTPS_PROXY=<proxy that passes the digest request and answers 407 to the manifest request> ocx lock --format json
before: exit 69, {"error": {"detail": "registry_unreachable"}}
after:  exit 80, {"error": {"detail": "registry_proxy_auth_failed"}}
```
:::
::::

:::evidence[A refused candidate manifest request is a proxy-auth failure]{#ev-candidate-fetch-80 level=contract source=planned result=not-run covers=ic-candidate-fetch-80 step=XC.1}
Test: resolve_lock_candidate_proxy_refusal_is_a_proxy_auth_failure
Step XC.1 writes it in `crates/ocx_project/tests/candidate_fetch.rs`; the exit chain that maps the kind to 80 was pinned in phase 2.
:::

::::interface-change[Schema descriptions use the glossary terms]{#ic-descriptions surface=schema-golden kind=changed compat=compatible}
| Pointer | Before | After |
|---|---|---|
| `/$defs/PackageRef/description` of `errors.json` | OCI identifier text | identifier text |
| 48 pointers of `reports.json` | avoid forms such as alias tag or entrypoint | rolling tag, entry point |

Meaning does not change; each surviving baseline pointer takes one `doc` ledger row.

:::example[A reworded description]{#ex-descriptions mode=pseudo shape=code}
```json
{"description": "<the same sentence with entry point in place of entrypoint>"}
```
:::
::::

:::evidence[No description or OCX-written key holds a retired form]{#ev-descriptions level=contract source=planned result=not-run covers=ic-descriptions step=GT.3}
Test: no golden description or OCX-written key uses a form the glossary retired
Step GT.1 writes it in `website/tests/schema-terms.test.mjs`; it stays red on the committed goldens until INT-3 regenerates them, and steps GT.2 and GT.3 show it green on regenerated copies.
:::

::::interface-change[Every integer in a published schema states its upper bound]{#ic-integer-bounds surface=schema-golden kind=changed compat=compatible}
| Pointer | Before | After |
|---|---|---|
| `/$defs/ContractVersions/properties/errors` of `reports.json` | `{"type": "integer", "minimum": 0}` | adds `"maximum": 4294967295` |
| `/$defs/CatalogDocument/properties/format_version` of `index.json` | `"format": "uint64"` | `"minimum": 0`, `"maximum": 9007199254740991` |
| `/properties/schema_version` of `errors.json` | `{"type": "integer", "minimum": 0}` | `{"type": "integer", "const": 2}` |

A bound equal to the type's own limit is no change to the compat gate, so these rows take no ledger
entry; the 255 of the exit code and bundle metadata version nodes does (see "Effects on versions").

:::example[A bounded integer node]{#ex-integer-bounds mode=pseudo shape=code}
```json
{"type": "integer", "minimum": 0, "maximum": 4294967295}
```
:::
::::

:::evidence[Every integer node of the published kinds is bounded]{#ev-integer-bounds level=contract source=planned result=not-run covers=ic-integer-bounds step=SF.5}
Test: published_bounds_every_integer_is_bounded
Step SF.5 writes it in `crates/ocx_schema/tests/schema_outputs.rs`; step SF.4 writes `a_type_bound_maximum_reads_as_no_change` and its pair beside the gate.
:::

::::interface-change[Flag help names the variable and the config key that set the flag]{#ic-env-tag surface=cli-json kind=changed compat=compatible}
| Flag | Before | After |
|---|---|---|
| `--jobs` | help without a variable | help ends its first paragraph with `[env: OCX_JOBS]` |
| `exec --records-dir` | prose "Equivalent env var ..." | `[env: OCX_RECORDS_DIR] [config: records.dir]` |

The tag is generated; the gate reads no help text, so no ledger row and no version move.

:::example[A help line with an env tag]{#ex-env-tag mode=pseudo shape=cli}
```console
$ ocx --help
      --jobs <N>  Limit how many root packages are pulled at once (default: unbounded) [env: OCX_JOBS]
```
:::
::::

:::evidence[A flag bound to a variable shows the env tag]{#ev-env-tag level=contract source=planned result=not-run covers=ic-env-tag step=SF.8}
Test: tags_every_flag_bound_to_a_variable_carries_the_env_tag
Step SF.8 writes it in `crates/ocx_cli/tests/help_surface.rs`; its siblings prove the config key tag and the absence of a tag, and `the_exported_documents_carry_the_generated_help_tags` in `crates/ocx_schema/tests/cli_fields.rs` proves that `cli.json` and the surface document hold the tags.
:::

::::interface-change[A project trust table with an unknown key warns on stderr]{#ic-trust-warning surface=trust-policy kind=added compat=compatible}
| Where the key sits | Before | After |
|---|---|---|
| `[[trust.policy]]` of a project `ocx.toml` | silent | one stderr line, exit code and stdout unchanged |
| user or system `config.toml`, managed payload, `claims` map | silent | silent |

The warning is plain text, not an interface: no tool should parse it.

:::example[A misspelled builder in a project trust policy]{#ex-trust-warning mode=pseudo shape=cli}
```console
$ ocx status          # ocx.toml holds [[trust.policy]] with the key "buider"
ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored
exit 0, stdout as for a correct file
```
:::
::::

:::evidence[A misspelled builder warns once and still verifies]{#ev-trust-warning level=black-box source=planned result=not-run covers=ic-trust-warning step=TW.3}
Test: test_project_policy_with_a_misspelled_builder_warns_and_still_verifies
Step TW.3 writes it in `test/tests/test_trust_policy.py`; the detector and the notice text are covered by unit tests of steps TW.1 and TW.2.
:::

:::not-verified{#nv-1}
- No example above has run: every one is a sketch, and each named test is planned, not written. The steps write them.
- No explorer ran a build or a test; every "red today" reason, count and line anchor was read, or computed by a script over the committed files.
- The surface file does not exist, so the count of surface findings and the size of the golden are unknown; the 110 findings of the brief come from a help-walk dump of a binary whose head currency was not established.
- Whether the proxy fake of the candidate-fetch file can sit on public items alone is the brief's expectation; the step returns `infeasible` if a crate it needs is not a dependency.
- Whether the compat gate asks for a `doc` row at each of the 49 pointers, and for which roots, is the gate's verdict; INT-3 reads it.
- Whether the lane's tests fit the `scripts:self-test` time budget is not measured; none of them builds the surface file through cargo.
- Windows and macOS behaviour of the lane wrapper (`python3 -I`, relative paths) is proven by the pull request checks only.
- No example of the three changes added for BOUNDS, HELP and TRUST-WARN has run: each is a sketch, and each named test is planned.
- No cargo build or test ran for the three added packages either. The gate rule of SF.4, the corpus subjects, the counts of tag nodes (98), ledger rows (about 51 doc, about 4 and 2 `B06`), tags (23 flag and variable pairs, 17 config key rows) and value names (32 operand edits) come from reading the source and from scripts over the committed goldens and a stand-in surface.
- The conformance validator checks `format: uri` and `format: date-time`; whether every real value of `run_url`, `pull_request_url` and the prune `url` is a valid URI is not established.
- Whether brackets and braces in the generated help render in the reference pages and in every shell's completion is not established (only zsh escaping was read).
- That `serde_ignored` cannot see inside the internally tagged signer type is inferred from serde's design and the crate source, not run; the detector is chosen for the verify path regardless.
- The stderr framing of the notice (a log prefix before the line) was not run; the acceptance tests assert a substring.
:::

## Parallelization

| Pipeline | Scope | Expected Files | Wave | Depends on | Marks | Status |
|----------|-------|----------------|------|------------|-------|--------|
| SF | C-001, C-002, C-003, C-004, C-005, C-006, C-015, C-016, C-017, C-018, C-020, C-021, C-022; S-001, S-002, S-003, S-004, S-012, S-013, S-014, S-015, S-016, S-017, S-020 | `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/tests/cli_fields.rs`, `.claude/artifacts/plan_interface_freeze_p2.md`, `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_schema/src/surface.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/vocabulary.toml`, `crates/ocx_schema/contract/lane/exemptions.toml`, `.claude/artifacts/adr_interface_freeze.md`, `taskfiles/contract.taskfile.yml`, `taskfiles/ci.taskfile.yml`, `taskfile.yml`, `.claude/rules/subsystem-taskfiles.md`, `.claude/tests/test_workflows.py`, `crates/ocx_sdkgen/src/compat.rs`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/expect.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/expect.json`, `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/errors.rs`, `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_index/src/wire.rs`, `crates/ocx_schema/contract/contract.toml`, `crates/ocx_cli/src/app/help_tags.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/options/verify.rs`, `crates/ocx_cli/src/command/shell_completion.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_cli/tests/help_surface.rs`, `.claude/rules/quality-cli-help.md`, `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/vendor.rs`, `crates/ocx_cli/src/command/index_catalog.rs`, `crates/ocx_cli/src/command/index_regenerate.rs`, `crates/ocx_cli/src/command/index_sync.rs`, `crates/ocx_cli/src/command/index_list.rs`, `crates/ocx_cli/src/command/index_update.rs`, `crates/ocx_cli/src/command/index.rs`, `crates/ocx_cli/src/command/deps.rs`, `crates/ocx_cli/src/command/package_description_pull.rs`, `crates/ocx_cli/src/command/package_description_push.rs`, `crates/ocx_cli/src/command/deselect.rs`, `crates/ocx_cli/src/command/env.rs`, `crates/ocx_cli/src/command/package_export.rs`, `crates/ocx_cli/src/command/package_import.rs`, `crates/ocx_cli/src/command/package_inspect.rs`, `crates/ocx_cli/src/command/select.rs`, `crates/ocx_cli/src/command/uninstall.rs`, `crates/ocx_cli/src/command/package_vendor.rs`, `crates/ocx_cli/src/command/which.rs`, `crates/ocx_cli/src/command/package_prune.rs`, `crates/ocx_cli/src/command/package_attest.rs`, `crates/ocx_cli/src/command/package_sign.rs`, `crates/ocx_cli/src/command/package_sbom.rs`, `crates/ocx_cli/src/command/package_verify.rs`, `crates/ocx_cli/src/command/config_push.rs`, `crates/ocx_cli/src/command/config_test.rs`, `crates/ocx_cli/src/command/config_why.rs`, `crates/ocx_cli/src/command/patch_push.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_cli/src/command/patch_publish.rs`, `crates/ocx_cli/src/command/package_announce.rs`, `crates/ocx_cli/src/command/package_create.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/shell_allow.rs`, `crates/ocx_cli/src/command/shell_revoke.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_cli/src/options/group_selection.rs`, `crates/ocx_cli/src/options/vendor_output.rs`, `crates/ocx_cli/src/options/forge_write.rs`, `crates/ocx_cli/src/command/config.rs`, `crates/ocx_cli/src/command/direnv.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/src/command/patch.rs`, `crates/ocx_cli/src/command/self_group.rs`, `crates/ocx_cli/src/command/package_cascade_check.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/command/config_update.rs`, `website/src/content/docs/explanation/local-index.mdx`, `website/src/content/docs/guides/work-offline.mdx`, `website/src/content/docs/guides/serve-an-index.mdx` | 1 | — | | merged |
| GT | C-007, C-008, C-009, C-019; S-005, S-006 | `website/tests/schema-terms.test.mjs`, `website/package.json`, `website/tests/glossary.test.mjs`, `crates/ocx_package/src/metadata/entrypoint.rs`, `crates/ocx_package/src/metadata/bundle.rs`, `crates/ocx_package/src/metadata/authoring.rs`, `crates/ocx_package/src/metadata/dependency.rs`, `crates/ocx_package/src/metadata/authoring/dependency.rs`, `crates/ocx_package/src/report.rs`, `crates/ocx_package/src/cascade/graph.rs`, `crates/ocx_package/src/cascade/apply.rs`, `crates/ocx_oci/src/package_ref.rs`, `crates/ocx_oci/src/pinned_package_ref.rs`, `crates/ocx_launch/src/launch.rs`, `crates/ocx_package_manager/src/record/execution_record.rs`, `crates/ocx_project/src/activate.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_cli/src/api/data/env.rs`, `crates/ocx_cli/src/api/data/package_cascade_repair.rs`, `crates/ocx_cli/src/api/data/path_kind.rs`, `crates/ocx_cli/src/api/data/pull_dry_run.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/api/data/warmed_paths.rs`, `crates/ocx_cli/src/command/launcher.rs`, `.claude/rules/subsystem-website.md`, `.claude/rules/docs-style.md`, `.claude/skills/docs/references/vocabulary.md` | 1 | — | | merged |
| DW | C-010, C-011, C-026; S-007, S-008, S-021 | `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/guides/verify-installs.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx`, `website/src/content/docs/guides/roll-out-config-changes.mdx`, `website/src/content/docs/guides/move-to-config-v2.mdx`, `website/src/content/docs/guides/vendor.mdx`, `website/src/content/docs/guides/stable-paths.mdx`, `website/src/content/docs/guides/install-options.mdx`, `website/src/content/docs/guides/update-ocx.mdx`, `website/src/content/docs/publishing/build-and-push.mdx`, `website/src/content/docs/explanation/cosign-parity.mdx`, `website/src/content/docs/publishing/attest-and-sbom.mdx`, `website/src/content/docs/integration/registry-auth-recipes.mdx`, `website/src/content/docs/explanation/integrations.md`, `website/src/content/docs/publishing/announce.mdx`, `website/src/content/docs/reference/env-composition.md`, `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`, `website/src/content/docs/explanation/deferred-packages.mdx`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/explanation/managed-configuration.md`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`, `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/publishing/snapshot-tracks.mdx` | 1 | — | | merged |
| RR | C-012; S-009 | `.claude/artifacts/adr_ocx_interface_contract.md`, `.claude/rules/workflow-release.md`, `.claude/tests/test_ai_config.py` | 1 | — | | merged |
| XC | C-013, C-014; S-010, S-011 | `crates/ocx_project/src/resolve.rs`, `crates/ocx_project/tests/candidate_fetch.rs`, `crates/ocx_oci/src/endpoint.rs`, `crates/ocx_sign/src/sign/rekor.rs`, `crates/ocx_sign/src/sign/error.rs` | 1 | — | | merged |
| TW | C-023, C-024, C-025, C-027; S-018, S-019 | `crates/ocx_trust/src/unknown_keys.rs`, `crates/ocx_trust/src/lib.rs`, `.claude/artifacts/adr_trust_policy.md`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`, `crates/ocx_project/src/trust_keys.rs`, `crates/ocx_project/src/lib.rs`, `crates/ocx_project/src/config.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `test/tests/test_status.py`, `test/tests/test_trust_policy.py`, `test/tests/test_trust_policy_signers.py` | 1 | — | | merged |

```mermaid
graph TD
    accTitle: Pipeline waves of phase 3
    accDescr: SF, GT, DW, RR, XC and TW run in wave 1, at most three at a time. All six meet at the integration step.
    subgraph W1["Wave 1, at most three chains at once"]
        SF[SF surface, bounds, help, lane]
        GT[GT glossary tie, schema terms]
        DW[DW guides and page sweeps]
        RR[RR contract ADR and release rule]
        XC[XC candidate fetch, signing carry-overs]
        TW[TW trust key warning]
    end
    INT[INT-3 regenerate, ledger, gate, review]
    SF --> INT
    GT --> INT
    DW --> INT
    RR --> INT
    XC --> INT
    TW --> INT
```

**Critical path:** SF is the longest chain, 14 steps. GT and DW have 5 steps each, TW 4, XC 3 and RR 1,
so SF, GT and XC start first, and DW, RR and TW fill the slots when a chain finishes.

**Shippable after wave:** 1. Each pipeline lands as one merge; the branch compiles after each
merge, and `contract_lint`, the compat gate, the golden tests, the real-golden case of
`schema-terms` and `task contract:lint` stay red until INT-3 regenerates the generated files and
creates the two lane inputs.

**Parallelization justification:** All six pipelines are file-disjoint and none needs another's
commits, so every one of them sits in wave 1; the plan runs at most three at once because of disk
space, not file overlap. SF is one long chain because its five packages share the export value,
`crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/cli.rs`, the exporter and the document the
lane reads. HELP is part of that chain (steps SF.8 to SF.11), because the plan lint refuses two
pipelines that share `cli.rs` even when one depends on the other. Three edits that a brief placed
in BOUNDS moved to the owner of their file (O31), so GT and TW stay in wave 1.

## Implementation Steps

Every step reads its section of
[`research_interface_freeze_p3_steps.md`](./research_interface_freeze_p3_steps.md) first,
"Orchestrator corrections" included. Rules for every step:

- Write the named test first and see it fail for the stated reason before the change. Then
  write the change and see it pass. A doc-only step has a grep as its test: red before the edit,
  empty or present after, as the step says.
- Run only the step's own test command. Never run `task verify`, `task verify:scoped` or
  `cargo test --workspace`.
- Run cargo with `CARGO_BUILD_JOBS=4` and debug info off. The first cargo step of a worktree
  runs `task git:submodules` before it. Use the worktree's own target directory.
- A step whose test reads a generated file (a golden, the SDK golden, a reference page) regenerates
  that file in its worktree, runs the test, and restores it with `git checkout -- <path>` before it
  commits (it deletes a golden that does not exist yet). No step commits a hub or generated file.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on its files.
- A line number in a section is an anchor at `278b43c22`. Search for the named symbol when it moved.
- The generated step brief derives its `Test:` line from the first crate path. The test command in
  the step's Details replaces it.
- Every commit uses the subject the step gives. Add no `Co-Authored-By` trailer.
- A step that needs a file outside its pipeline's file set returns `infeasible`.

### Contract wave

Phases 0 to 2 were the contract wave: they landed `PackageIdentity`, the lints, the waiver areas,
the CLI stubs (`removed.rs`, `deprecated.rs`, `stability.rs`, `config_keys.rs`), exit code 88, the
compat gate, the stability fields of `cli.json`, the index golden and the 24 slug renames. This plan
adds no stub and no contract test of its own: each pipeline writes its tests inside its steps.

Phase 3 execution starts only after the phase 2 pull request checks are green. Before any worktree
is cut, one `chore(plan):` commit on `hex/interface-freeze-0.7` holds this plan and the step-brief
file. A worktree cut from an earlier commit lacks every file a step reads first.

### Pipeline steps

#### SF: CLI-PH, G-SURFACE, BOUNDS, HELP, G-LANE: braces in config_key, the surface file, the schema text, the help text, the script lint lane

- [ ] **Step SF.1:** Spell a user-chosen config key segment with braces
  - Files: `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/tests/cli_fields.rs`, `.claude/artifacts/plan_interface_freeze_p2.md`
  - Covers: C-002, S-004
  - Details: Read `.claude/artifacts/research_interface_freeze_p3_steps.md`: its "Orchestrator corrections", then section "CLI-PH" step 1. Red first: `a_user_chosen_config_key_segment_is_spelled_with_braces` in `crates/ocx_schema/tests/cli_fields.rs` (evidence `ev-cli-json-braces`): no `config_key` of `schema_for("cli")` holds `<` or `>`, and `package sign --rekor-url` has `sigstore.{name}.rekor_url`; red because `config_keys.rs` spells `sigstore.<name>.rekor_url`. Then change the four rows, map braces back to headings in the key test of `cli.rs` (`every_config_key_names_a_documented_key_and_a_live_flag`), add the field-doc sentence, and rewrite O15 of the closed phase 2 plan to the settled rule with one dated line; run both lints on that plan afterwards. Regenerate no golden to commit. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test cli_fields a_user_chosen_config_key && cargo test -p ocx_schema --lib config_key`.
  - Commit subject: `chore(cli): spell a user-chosen config key segment with braces in cli.json`
- [ ] **Step SF.2:** Record the release that opened a deprecation window in cli.json
  - Files: `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/tests/cli_fields.rs`
  - Covers: C-002, S-004
  - Details: Read the research file: its "Orchestrator corrections", then section "G-SURFACE" step 1. Red first: `a_flag_in_a_window_names_the_release_that_opened_it` in `cli_fields.rs` (evidence `ev-cli-json-braces`): the `deprecated` object of `login --verify` in `schema_for("cli")` has `since` `0.7.0`; red because `Deprecation` has no such field. Then add the constant beside the removal release (O18), the field, and fill it where the row is built. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test cli_fields a_flag_in_a_window`.
  - Commit subject: `feat(cli): cli.json names the release that opened a flag deprecation window`
- [ ] **Step SF.3:** Export the argument surface from the same command model as cli.json
  - Files: `crates/ocx_schema/src/surface.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/cli_fields.rs`
  - Covers: C-001, S-001
  - Details: Read the research file: its "Orchestrator corrections", then section "G-SURFACE" step 2. Red first, all in `cli_fields.rs` and all reading built documents or the binary, no committed golden: `the_surface_document_agrees_with_cli_json_command_for_command` (evidence `ev-surface-file`), `the_surface_document_states_what_it_lost`, `every_surface_field_has_a_provenance_entry`, `an_internal_command_or_flag_is_hidden_with_an_internal_retirement_row`, `a_window_and_a_tombstone_become_retirement_rows`, `a_value_maps_to_the_surface_grammar`, `env_vars_hold_public_and_plumbing_rows_only`, `the_surface_binary_output_is_json_without_an_id`, and `an_unknown_kind_exits_1_and_the_message_lists_surface_among_the_golden_only_kinds` (runs the binary with a kind that does not exist, asserts exit 1 and `surface` in the message; the error case of S-001); red because `schema_for("surface")` is `None`, and the last one because the message of `main.rs` lists only `cli, cli-schema, index`. Then write the exporter with the mapping and the collapse rule of the brief (O19, O20), the kind in `lib.rs` and the message of `main.rs`. Add no `golden_schemas.rs` row: INT-3 adds it with the golden. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test cli_fields`.
  - Commit subject: `chore(schema): export the argument surface from the same command model as cli.json`
- [ ] **Step SF.4:** Read a maximum equal to the type's own bound as no change in the compat gate
  - Files: `crates/ocx_sdkgen/src/compat.rs`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/expect.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/base.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/current.json`, `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/expect.json`
  - Covers: C-016, S-013
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 1. Red first: `a_type_bound_maximum_reads_as_no_change` in the `tests` module of `compat.rs` (the function under test is private). It asserts that `constraints_differ` is false for a `uint32` baseline against `{minimum 0, maximum 4294967295}`, for `uint64` and `uint` baselines against `{minimum 0, maximum 9007199254740991}`, and for a bare integer against a maximum of 9007199254740991; red because `constraint` returns nothing for a baseline that states no maximum and the maximum for the new node. Its pair `a_tighter_maximum_is_still_b06` (`uint32` against 255, `uint64` against 4294967295, an empty node against 255, 255 against 9007199254740991) is green today and must stay green, which shows the rule is two-sided and cannot hide a real tightening. Then give `constraint` the node of the other side and silence a maximum only when that side states none and the value is the type's own limit. Pass both maps at its call sites, update the helper of the existing test, rewrite the doc comment, and add the two corpus cases (`non_break` with no finding, and `break` with one `B06` finding at `/$defs/ByteSize`; run the case to confirm its subject). Test command (it replaces the generated Test line): `cargo test -p ocx_sdkgen --lib maximum`, then `cargo test -p ocx_sdkgen --test compat_gate every_corpus_case`.
  - Commit subject: `chore(contract): the compat gate reads a maximum equal to the type's own bound as no change`
- [ ] **Step SF.5:** State the lower and upper bound of every integer in the published schemas
  - Files: `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/errors.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/schema_outputs.rs`
  - Covers: C-015, S-012
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 2 (its `bundle.rs` item is GT.5, not this step). Red first: `published_bounds_every_integer_is_bounded` in `schema_outputs.rs` (evidence `ev-integer-bounds`): for reports, errors, vendor-manifest, index, metadata, patch-v2 and execution-record it walks `schema_for(kind)` and asserts no `format` starts with `uint` and every integer node with no `const`, no `enum` and no `x-ocx-enum` has a `minimum` and a `maximum` of at most 9007199254740991 (the `x-ocx-enum` node is `BundleMetadataVersion`, bounded by GT.5). Beside it `published_bounds_hold_the_type_limit`: `ContractVersions.errors` 4294967295, `AnnounceReport.pull_request_number` 9007199254740991, errors `ExitCode` 0 and 255, and the errors `schema_version` constant 2. Red because `uint_to_minimum` writes no maximum and the index keeps `format: uint64`. Then rename `uint_to_minimum` to `uint_to_bounds` in place (no alias), write the type limit before the format is removed, add one recursive pass for the `Deserialized` kinds in `generate_schema`, bound `exit_code_def` with 0 and 255 (O30), insert the errors constant with `errors_version!()` in `errors_schema`, and rewrite the unit test `uint_formats_become_a_zero_minimum`. Regenerate the kinds locally to read them, then restore the goldens. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test schema_outputs published_bounds`, then `cargo test -p ocx_schema --lib uint`.
  - Commit subject: `feat(schema): integer fields state their lower and upper bound in the published schemas`
- [ ] **Step SF.6:** State format uri on URL keys and format date-time on timestamp keys
  - Files: `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/schema_outputs.rs`
  - Covers: C-017, S-014
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 3. Red first: `published_formats_url_and_timestamp_keys_state_their_format` in `schema_outputs.rs`: `CiInfo.run_url`, `AnnounceReport.pull_request_url`, `ClaimReport.pull_request_url` and `PruneIndexReport.url` carry `format: uri`, the index `CatalogDocument.expires_at` and the lock `LockMetadata.generated_at` carry `format: date-time`, and a scan shows that those are the only string properties named `url`, `*_url` or `*_at` without a `$ref` in reports, index and project-lock that carry a format. Red because `publish` has no URL step. Then add one name-based function in `reports.rs`, call it from `publish`, the pass of SF.5 and the Toml pass, and delete the inline URL block of `lib.rs` in favour of the call. Regenerate to read, restore the goldens. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test schema_outputs published_formats`.
  - Commit subject: `feat(schema): URL keys state format uri and timestamp keys state format date-time`
- [ ] **Step SF.7:** Describe every union tag, the index fields and the report root
  - Files: `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_index/src/wire.rs`, `crates/ocx_schema/tests/schema_outputs.rs`
  - Covers: C-018, S-015
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 4 (its `config.rs` item is TW.4, not this step). Red first: `published_descriptions_name_every_union_tag_and_root` in `schema_outputs.rs`: in config, config-v2, project, metadata, index, reports and vendor-manifest every string-constant tag property and every unknown-variant arm has a non-empty description, the seven index nodes have one, and the reports root has a title and a description; red because 98 nodes have none today. Then add the one generic tag pass and the literal in `open_union`, the root title and description in `reports_schema`, and the `///` lines of the seven index fields in `wire.rs` (user contract only), and update the two exact arm literals of the test `a_union_tagged_by_type_gains_one_unknown_arm_and_a_kind_union_does_not`. The glossary check is not run in this step: `website/tests/schema-terms.test.mjs` is GT.1's file and is absent from this worktree, and a Rust test cannot read the glossary soundly here (the avoid-form matcher, with its word boundaries and exceptions, lives in the website theme, and the `schema_outputs` Bazel target declares no website data, a build file that no pipeline owns). So write each new string in the glossary terms by reading the `term` and `avoid` fields of `website/src/data/glossary.json`; INT-3 proves the words with `task website:test` over the regenerated goldens. Test command (it replaces the generated Test line): `cargo test -p ocx_schema --test schema_outputs published_descriptions`, then `cargo test -p ocx_schema --lib union`.
  - Commit subject: `docs(schema): describe every union tag, the index fields and the report root`
- [ ] **Step SF.8:** Generate the `[env: ...]` and `[config: ...]` tags from the variable table and the config key table
  - Files: `crates/ocx_cli/src/app/help_tags.rs`, `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/command/shell_completion.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/options/verify.rs`, `crates/ocx_cli/tests/help_surface.rs`, `crates/ocx_schema/tests/cli_fields.rs`, `.claude/rules/quality-cli-help.md`
  - Covers: C-021, S-016
  - Details: Read the research file: its "Orchestrator corrections", then section "HELP" step 1. Add `pub fn command()` to `app.rs` as an identity stub first, so the red is an assertion and not a compile error. Red first, in `help_surface.rs` (evidence `ev-env-tag`): `tags_every_flag_bound_to_a_variable_carries_the_env_tag` (the help of every `ENV_FLAGS` row's root flag and of the table of non-root pairs holds `[env: NAME]`), `tags_every_config_key_row_tags_each_flag_it_names` (at least 40 tagged instances) and `tags_a_flag_without_a_variable_or_key_carries_no_tag` (`--format`, `--platform`; `--hook` holds the key tag and no env tag; plus the guard that the first paragraph of the long help equals the short help, green today). Also red first, in `crates/ocx_schema/tests/cli_fields.rs`: `the_exported_documents_carry_the_generated_help_tags` reads `schema_for("cli")` (the accessor behind `cli_json()`, which exports `ocx_command()`) and `schema_for("surface")` (SF.3's accessor) and asserts, in each document, that the `help` of the root flag `--jobs` holds `[env: OCX_JOBS]` and that the `help` of `--rekor-url` on `package sign` holds `[config: sigstore.{name}.rekor_url]` in the brace form (the pair is the `CONFIG_KEYS` row of `config_keys.rs`; `--jobs` is the `ENV_FLAGS` row of `env_flags.rs`); red because `ocx_command()` still builds the plain derive tree, and it goes green with the one-line edit of `ocx_command()`, so it is the test of that edit, which the `help_surface.rs` tests over `app::command()` cannot see. All red because no flag help holds a tag. Then write `apply` in `help_tags.rs`, make `app::command()` the one builder that parse, bare `ocx`, completion, activate and the body of `ocx_command()` call, point the two help walks of `app.rs` tests at it, delete the prose clauses that only restate a tag (keep the ones that state behaviour), and rewrite the "Flags state default and env-var equivalent" bullet of the help rule. The key tag shows the brace form because SF.1 is merged. The help goldens stay red until INT-3; regenerate to read and restore. Test command (it replaces the generated Test line): `cargo test -p ocx --test help_surface tags_`, then `cargo test -p ocx_schema --test cli_fields the_exported_documents`, then `cargo test -p ocx --lib app::tests::cli_help_text`.
  - Commit subject: `feat(cli): flag help names the environment variable and config key that set the flag`
- [ ] **Step SF.9:** Name operands and flag values by one word per role
  - Files: `crates/ocx_cli/src/command/add.rs`, `crates/ocx_cli/src/command/remove.rs`, `crates/ocx_cli/src/command/pull.rs`, `crates/ocx_cli/src/command/vendor.rs`, `crates/ocx_cli/src/command/index_catalog.rs`, `crates/ocx_cli/src/command/index_regenerate.rs`, `crates/ocx_cli/src/command/index_sync.rs`, `crates/ocx_cli/src/command/index_list.rs`, `crates/ocx_cli/src/command/index_update.rs`, `crates/ocx_cli/src/command/index.rs`, `crates/ocx_cli/src/command/deps.rs`, `crates/ocx_cli/src/command/package_description_pull.rs`, `crates/ocx_cli/src/command/package_description_push.rs`, `crates/ocx_cli/src/command/deselect.rs`, `crates/ocx_cli/src/command/env.rs`, `crates/ocx_cli/src/command/package_export.rs`, `crates/ocx_cli/src/command/package_import.rs`, `crates/ocx_cli/src/command/package_inspect.rs`, `crates/ocx_cli/src/command/select.rs`, `crates/ocx_cli/src/command/uninstall.rs`, `crates/ocx_cli/src/command/package_vendor.rs`, `crates/ocx_cli/src/command/which.rs`, `crates/ocx_cli/src/command/package_prune.rs`, `crates/ocx_cli/src/command/package_attest.rs`, `crates/ocx_cli/src/command/package_sign.rs`, `crates/ocx_cli/src/command/package_sbom.rs`, `crates/ocx_cli/src/command/package_verify.rs`, `crates/ocx_cli/src/command/config_push.rs`, `crates/ocx_cli/src/command/config_test.rs`, `crates/ocx_cli/src/command/config_why.rs`, `crates/ocx_cli/src/command/patch_push.rs`, `crates/ocx_cli/src/command/patch_test.rs`, `crates/ocx_cli/src/command/patch_publish.rs`, `crates/ocx_cli/src/command/package_announce.rs`, `crates/ocx_cli/src/command/package_create.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/shell_allow.rs`, `crates/ocx_cli/src/command/shell_revoke.rs`, `crates/ocx_cli/src/command/update.rs`, `crates/ocx_cli/src/command/upgrade.rs`, `crates/ocx_cli/src/options/group_selection.rs`, `crates/ocx_cli/src/options/vendor_output.rs`, `crates/ocx_cli/src/options/forge_write.rs`, `crates/ocx_cli/tests/help_surface.rs`
  - Covers: C-020, S-017
  - Details: Read the research file: its "Orchestrator corrections", then section "HELP" step 2. Red first, in `help_surface.rs`: `value_names_a_repeatable_operand_is_plural`, `value_names_no_operand_is_named_identifier`, `value_names_a_flag_has_one_name_on_every_command` (the two documented exceptions are `package test --output`, pin P9, and `--registry`, pin K12) and `value_names_no_long_help_quotes_a_repeatable_operand_in_the_singular` (it reads the long help and the about text of every command of the built tree, and for each repeatable operand of a command path P it fails on a quote of the form `ocx P <NAME>` whose name does not end in `S`); red by 21 singular repeatable names, 5 operands named `IDENTIFIER`, five flags with several names, and the quote `ocx index sync <REGISTRY>` in the long help of `index update` (`index.rs:47` at the anchor commit). Then apply the edits of the brief per file: plural names for repeatable operands (21), a `value_name` for the id-derived names (the `IDENTIFIER` operands become `PACKAGE`, the config and rules operands `FILE`, the shell path operands `DIRECTORY`, `config why` `CONFIG-KEY`), one name for `--group`, `--tags`, `--descriptor`, `--script` (O33) and `--output`, and the `override_usage` string of `package prune`. In `index.rs` the usage quote of `index update` becomes `ocx index sync <REGISTRIES>...` (line 47), and the two prose placeholders of the `index sync` and `index regenerate` long help (`Every <REGISTRY>` at line 79, `Each <REGISTRY>` at line 119) become "Every registry named" and "Each registry named", because no operand is named `REGISTRY` after this step. No operand id and no flag spelling changes (O29). As a check, not a test, build the surface into a scratch directory with `cargo run -q -p ocx_schema -- surface` and run `surface_lint.py` over it; the residue of the brief is what SF.13 records as lane rows. Test command (it replaces the generated Test line): `cargo test -p ocx --test help_surface value_names_`.
  - Commit subject: `fix(cli): name operands and flag values by one word per role in usage lines`
- [ ] **Step SF.10:** Open each summary with its command's own verb and show the default of bounded flags
  - Files: `crates/ocx_cli/src/command/config.rs`, `crates/ocx_cli/src/command/direnv.rs`, `crates/ocx_cli/src/command/package.rs`, `crates/ocx_cli/src/command/patch.rs`, `crates/ocx_cli/src/command/self_group.rs`, `crates/ocx_cli/src/command/package_cascade_check.rs`, `crates/ocx_cli/src/command/package_description_pull.rs`, `crates/ocx_cli/src/command/select.rs`, `crates/ocx_cli/src/command/deselect.rs`, `crates/ocx_cli/src/command/package_test.rs`, `crates/ocx_cli/src/command/config_update.rs`, `crates/ocx_cli/src/command/package_attest.rs`, `crates/ocx_cli/src/command/toolchain_exec.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/tests/help_surface.rs`
  - Covers: C-022, S-020
  - Details: Read the research file: its "Orchestrator corrections", then section "HELP" step 3. Red first, in `help_surface.rs`: `help_text_a_summary_opens_with_its_command_verb` (a table of 13 `(path, allowed first words)` rows read from `get_about()` of the built tree) and `help_text_a_flag_that_names_a_bound_shows_its_default` (`--jobs` holds `(default: unbounded)`, `config update --pause` holds `(default: none`, `--predicate` lacks "at most", the `exec` operand lacks "at least one"); red on all 13 summaries and all four help lines. Then reword each summary in both places it lives (the variant doc line and the first line of `long_about`) with a word from the template verb rows, and the four help lines; add no clap default (a default on a released flag is a gate finding). Test command (it replaces the generated Test line): `cargo test -p ocx --test help_surface help_text_`.
  - Commit subject: `fix(cli): command summaries open with their own verb and bounded flags show their default`
- [ ] **Step SF.11:** Quote the repeatable registry operand in its plural form in three pages
  - Files: `website/src/content/docs/explanation/local-index.mdx`, `website/src/content/docs/guides/work-offline.mdx`, `website/src/content/docs/guides/serve-an-index.mdx`
  - Covers: C-020
  - Details: Read the research file: its "Orchestrator corrections", then section "HELP" step 4. The check is a grep: `rg -n 'ocx index (sync|regenerate) <REGISTRY>' website/src/content/docs --glob '!reference/**'` prints three lines today and nothing after the edit. Change `<REGISTRY>` to `<REGISTRIES>...` in the three inline usage quotes and nothing else. No page of DW is touched. Test command (it replaces the generated Test line): the `rg` above.
  - Commit subject: `docs: quote the repeatable registry operand in its plural form`

- [ ] **Step SF.12:** Add the lane wrapper with the shrink-only ratchet
  - Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
  - Covers: C-003, S-002, S-003
  - Details: Read the research file: its "Orchestrator corrections" (the `--emit-known` addition included), then section "G-LANE" step 1. Red first, all in `test_contract_lane.py`: `test_a_finding_not_in_known_findings_exits_1`, `test_a_known_finding_no_longer_produced_exits_1`, `test_equal_sets_exit_0`, `test_exit_2_from_a_script_is_not_remapped_to_1`, `test_a_planted_camelcase_key_reds_through_the_real_schema_lint` (evidence `ev-contract-lint`), `test_the_ratchet_key_ignores_the_message`, `test_each_script_self_test_runs_first`, `test_every_script_runs_with_python3_dash_B_dash_I`, `test_emit_known_prints_sorted_keys_and_exits_0`; red because `contract_lane` does not import. Then write the wrapper; name the self-test flag once in a single-quoted constant (`test_completeness.py` rejects the double-quoted literal). Test command (it replaces the generated Test line): `uv run --project test pytest scripts/tests/test_contract_lane.py scripts/tests/test_completeness.py -q`, then `uv run ruff check scripts/contract_lane.py scripts/tests/test_contract_lane.py`.
  - Commit subject: `chore(contract): add the script lint lane wrapper with a shrink-only findings ratchet`
- [ ] **Step SF.13:** Seed the lane registry, the exemptions, the class table row and the finding pins
  - Files: `crates/ocx_schema/contract/lane/vocabulary.toml`, `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/contract.toml`, `.claude/artifacts/adr_interface_freeze.md`, `scripts/tests/test_contract_lane.py`
  - Covers: C-004, C-006
  - Details: Read the research file: its "Orchestrator corrections", then section "G-LANE" step 2 (corrected to the rulings of this phase). Red first, in `test_contract_lane.py`: `test_the_committed_lane_files_load_and_the_lane_exits_0_or_1` (the test writes a small fixture surface file that passes `surface.schema.json`, and fixture schemas, into a temporary directory and runs the wrapper over them with the committed lane files; it never calls cargo and never reads the real surface file, whose run is INT-3's `task contract:lint`), `test_every_exemption_decision_file_exists_and_cites_an_anchor_in_the_adr` (accepts a pin marked `proposed`), `test_every_new_pin_is_marked_proposed_until_the_owner_rules` (collects each pin K11 onward that a lane file cites, asserts it carries the marker `proposed` or `ruled by the owner`, and prints the list of proposed pins so none is forgotten), and `test_the_known_findings_file_holds_no_help_text_finding_and_none_whose_fix_moves_a_golden` (two explicit rule sets, each rule with its reason: the help-text rules ARGS-CMD-02, ARGS-CMD-03, ARGS-CMD-09, ARGS-VAL-19, FAM-VOC-12, SEAM-01 and SEAM-16, and the golden-moving rules JDOC-NAME-18, JSCH-11, JDOC-NAME-13, JDOC-EVO-02, JSCH-14 and FAM-VOC-20; it is shown red on a planted key of each set and green on a missing or empty file); red because `lane/` does not exist. Then write the registry and the exemptions from the two tables of "Lane findings at the head", one lane row per kept deviation with its decision anchor and no row for a finding that HELP or BOUNDS fixes; write pins K11 to K15 to the Pins section of the decision record with the marker `proposed`, their rule and their count; reclass the v1 patch descriptor row of `contract.toml` to direction `input` and class `input-fleet`; record R29, R30 and R31 beside the other owner rulings of the decision record; and remove the phrase about `[env: ...]` tags in help from its 0.7.x list (R30). To triage, run `cargo run -q -p ocx_schema -- surface` by hand into a temporary directory beside a copy of the schema goldens and run the lane over it; record the real counts, the surface rules without a pin included, in the return note. That run is not a test and leaves nothing in the tree. Commit no `known-findings.json`. Test command (it replaces the generated Test line): `uv run --project test pytest scripts/tests/test_contract_lane.py -q`, then `uv run ruff check scripts/tests/test_contract_lane.py`, then `cd test && uv run pytest lint/test_contract_baseline.py -q`.
  - Commit subject: `chore(contract): seed the script lint lane registry, exemptions and finding pins`
- [ ] **Step SF.14:** Wire contract:lint into the lint tier and the rules
  - Files: `taskfiles/contract.taskfile.yml`, `taskfiles/ci.taskfile.yml`, `taskfile.yml`, `.claude/rules/subsystem-taskfiles.md`, `.claude/tests/test_workflows.py`
  - Covers: C-005, S-002
  - Details: Read the research file: its "Orchestrator corrections", then section "G-LANE" step 3. Red first: the new row `lint-reaches-the-contract-lane` of `test_the_task_reader_reaches_through_an_alias_and_stops_at_its_edge` in `.claude/tests/test_workflows.py` asserts `contract:lint` is in `_task_reach("ci:lint")`; red because the task does not exist. Then add the task, the phase 1 dependency, the verify entries and the summary clause, update the taskfile rule (and its stale rotate sentence). Show the task red once: plant a camelCase key in a golden copy, run it, see exit 1, restore. Test command (it replaces the generated Test line): `uv run --directory .claude/tests pytest test_workflows.py test_ai_config.py -k "contract or VerifySummary" -q`.
  - Commit subject: `chore(contract): run the script lint lane in ci:lint and task verify`

#### GT: D3, then the bundle version bound: the glossary tie for schema descriptions and OCX-written keys

- [ ] **Step GT.1:** Add the schema-terms test and fix the glossary test header
  - Files: `website/tests/schema-terms.test.mjs`, `website/package.json`, `website/tests/glossary.test.mjs`
  - Covers: C-007, S-005
  - Details: Read the research file: its "Orchestrator corrections", then section "D3" step 1. Red first: `no golden description or OCX-written key uses a form the glossary retired` (evidence `ev-descriptions`), red on the committed goldens by the 92 hits; the planted-description, planted-key and floor cases are green from the start. Then write the `ALLOWED` map (the ten `entrypoints` pointers and `entrypoints_dir`, O21), list the file in `website/package.json`, and rewrite the header of `glossary.test.mjs`. The real-golden case stays red on this head by design: GT.2 and GT.3 show it green on regenerated copies, INT-3 on the merged goldens. Test command (it replaces the generated Test line): `cd website && node --test tests/schema-terms.test.mjs`.
  - Commit subject: `test(website): schema descriptions and OCX-written keys hold the glossary terms`
- [ ] **Step GT.2:** Reword the metadata, identity and launch descriptions
  - Files: `crates/ocx_package/src/metadata/entrypoint.rs`, `crates/ocx_package/src/metadata/bundle.rs`, `crates/ocx_package/src/metadata/authoring.rs`, `crates/ocx_package/src/metadata/dependency.rs`, `crates/ocx_package/src/metadata/authoring/dependency.rs`, `crates/ocx_package/src/report.rs`, `crates/ocx_package/src/cascade/graph.rs`, `crates/ocx_package/src/cascade/apply.rs`, `crates/ocx_oci/src/package_ref.rs`, `crates/ocx_oci/src/pinned_package_ref.rs`, `crates/ocx_launch/src/launch.rs`
  - Covers: C-008, S-006
  - Details: Read the research file: its "Orchestrator corrections", then section "D3" step 2. Red first: the step 1 case on goldens regenerated from the unedited sources (the metadata, reports, vendor-manifest, errors, patch, project and project-lock kinds), red by the hits of these files. Then reword each listed doc comment or `json_schema!` string: doc text only, no identifier, attribute or serde name, no code span across a line. Regenerate the kinds locally after the edit, run the case, restore the goldens. Test command (it replaces the generated Test line): `cargo run -q -p ocx_schema -- reports > crates/ocx_schema/tests/golden/reports.json` (and the other kinds named above), then `cd website && node --test tests/schema-terms.test.mjs`, then `git checkout -- crates/ocx_schema/tests/golden`.
  - Commit subject: `docs(schema): metadata, identity and cascade schema descriptions use the glossary terms`
- [ ] **Step GT.3:** Reword the report, record, config and CLI descriptions
  - Files: `crates/ocx_package_manager/src/record/execution_record.rs`, `crates/ocx_project/src/activate.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_cli/src/api/data/env.rs`, `crates/ocx_cli/src/api/data/package_cascade_repair.rs`, `crates/ocx_cli/src/api/data/path_kind.rs`, `crates/ocx_cli/src/api/data/pull_dry_run.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/api/data/warmed_paths.rs`, `crates/ocx_cli/src/command/launcher.rs`
  - Covers: C-008, S-006
  - Details: Read the research file: its "Orchestrator corrections", then section "D3" step 3. Red first: the step 1 case on locally regenerated goldens of the cli, execution-record, project and reports kinds, red by the remaining hits. Then reword each comment; `launcher.rs` changes only `entrypoint` to `entry point`; reword the multi-line spans of `env.rs` so no hit crosses a newline. Regenerate, run the case until the total reaches 0, restore. Test command (it replaces the generated Test line): the regeneration of the four kinds named above, then `cd website && node --test tests/schema-terms.test.mjs`, then `git checkout -- crates/ocx_schema/tests/golden`.
  - Commit subject: `docs(schema): report, record and config schema descriptions use the glossary terms`
- [ ] **Step GT.4:** Record the glossary tie in the website rules and the vocabulary page
  - Files: `.claude/rules/subsystem-website.md`, `.claude/rules/docs-style.md`, `.claude/skills/docs/references/vocabulary.md`
  - Covers: C-009
  - Details: Read the research file: its "Orchestrator corrections", then section "D3" step 4. The check is a grep: `rg -n "schema-terms" .claude/rules/subsystem-website.md .claude/rules/docs-style.md .claude/skills/docs/references/vocabulary.md` prints nothing today and three files after; the vocabulary page says `render_marker.json`, not `render_stamp.json`. Test command (it replaces the generated Test line): `task claude:tests`.
  - Commit subject: `chore: the website rules name the schema-terms test and the render marker file`

- [ ] **Step GT.5:** Bound the bundle metadata version
  - Files: `crates/ocx_package/src/metadata/bundle.rs`
  - Covers: C-019
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 2, item 5, and its file-owner row for `bundle.rs`. Red first: `a_bundle_metadata_version_states_its_bounds` in the `tests` module of `bundle.rs`: the schema of `BundleMetadataVersion` has `minimum` 0 and `maximum` 255 beside its single constant; red because the `json_schema!` body states neither. Then add the two keys to the body (the type is a `u8` representation; the `oneOf` of constants stays). Regenerate no golden to commit: INT-3's reports, vendor-manifest and metadata goldens carry the change. Test command (it replaces the generated Test line): `cargo test -p ocx_package --lib bundle`.
  - Commit subject: `feat(schema): the bundle metadata version states its lower and upper bound`

#### DW: D5, D6 and the trust guide sentence: the hand-written documentation sweep

- [ ] **Step DW.1:** Ban the stale report spellings in the guides and rewrite them
  - Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/guides/verify-installs.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx`, `website/src/content/docs/guides/roll-out-config-changes.mdx`, `website/src/content/docs/guides/move-to-config-v2.mdx`
  - Covers: C-010, S-007
  - Details: Read the research file: its "Orchestrator corrections", then section "D5" step 1. Red first: `test_guides_hold_no_retired_report_spelling` in the new module, built as one table of rows `(files, pattern, why)` with a positive control per row group and a reader floor of 30 guide files; red by five hits (`verified_by` twice, `deduplicated[]`, the `drift` field, the `reason` key). Then rewrite the five sentences; the guides and `explanation/signing.mdx` (DW.3) use one spelling, `signer_identities`. Report the number of collected cases in the return note; commit no floor. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_stale_report_spellings.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`.
  - Commit subject: `docs: the guides name signer_identities, deduplicated_repositories, the config layer status and the successor message`
- [ ] **Step DW.2:** Rewrite the launch-record tag and the invalid-variable statements in the guides
  - Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/guides/vendor.mdx`, `website/src/content/docs/guides/stable-paths.mdx`, `website/src/content/docs/guides/install-options.mdx`, `website/src/content/docs/guides/update-ocx.mdx`
  - Covers: C-010, S-008
  - Details: Read the research file: its "Orchestrator corrections", then section "D5" step 2. Red first: the same test with the rows for "JSON (of|record of) kind", "logs a warning and is read as" and the debug-level sentence; red by four hits. Read `reference/environment.md` at `OCX_NO_MODIFY_PATH` and `OCX_UPDATE_CHECK_INTERVAL` before rewording, and confirm the config-file half of `update-ocx.mdx` in `crates/ocx_config` before keeping it. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_stale_report_spellings.py lint/test_docs_quality_gate.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`.
  - Commit subject: `docs: the guides call the launch-record tag type and say an invalid OCX_ variable exits 78`
- [ ] **Step DW.3:** Rename the stale report keys, the launch-record tag, the login flag and the announce exit rows in the other pages
  - Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/publishing/build-and-push.mdx`, `website/src/content/docs/explanation/cosign-parity.mdx`, `website/src/content/docs/publishing/attest-and-sbom.mdx`, `website/src/content/docs/integration/registry-auth-recipes.mdx`, `website/src/content/docs/explanation/integrations.md`, `website/src/content/docs/publishing/announce.mdx`, `website/src/content/docs/reference/env-composition.md`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`, `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/publishing/snapshot-tracks.mdx`, `website/src/content/docs/explanation/deferred-packages.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`
  - Covers: C-011, S-007
  - Details: Read the research file: its "Orchestrator corrections", then section "D6" step 1. Red first: file-scoped rows in `test_stale_report_spellings.py` for the 20 hit lines: `aliases_written`, `rekor_log_index`, `summary.verification`, the `--no-verify` of `login`, `select(.namespace` and the same-`namespace` sentence, the exit 69 sentence of the announce table, `verified_by` three times in `signing.mdx`, the status `cached` in `toolchain-render.mdx`, the status `absent` in `snapshot-tracks.mdx`, the launch record worded "of kind" (`deferred-packages.mdx` twice, `toolchain-activation.mdx`, `toolchain-tree.mdx`) and the clean report kind `launchers` (`toolchain-tree.mdx` and `deferred-packages.mdx`), and the two prose lines of `reference/env-composition.md` that call the integration key a namespace (`declare the same namespace` and `namespaces within one package's contribution`, both reworded to say integration key; the word stays where it means an OCI namespace); red by 20 lines. A row is scoped to its file, so the same page can carry another row in DW.4. The grep of the brief stays as a second check and must print nothing. Keep each sentence at 25 words or fewer. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_stale_report_spellings.py lint/test_docs_quality_gate.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`.
  - Commit subject: `docs: the explanation, integration and publishing pages name the renamed report keys, the launch-record type, login --no-probe and exit 75 for a dropped forge connection`
- [ ] **Step DW.4:** Say that an invalid OCX_* value exits 78 on the pages that still say it is ignored
  - Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`, `website/src/content/docs/explanation/deferred-packages.mdx`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/explanation/managed-configuration.md`
  - Covers: C-011, S-008
  - Details: Read the research file: its "Orchestrator corrections", then section "D6" step 2. Red first: rows scoped to these five files for "ignored with a warning", "parse leniently", "never fails a command either", "logs a warning and uses its default" and "falls through to the next rung", plus a negative control that the config-value lines (`proxy-and-ca.mdx:226`, `managed-configuration.md:231,235`) stay unmatched; red by the brief's hit lines. State only what `reference/environment.md` and `test/tests/test_env_strict.py` prove about the prompt hook and the launcher shim; keep every heading and anchor. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_stale_report_spellings.py lint/test_docs_quality_gate.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`; `task website:test` once at the end.
  - Commit subject: `docs: the configuration, toolchain and deferred-package pages say an invalid OCX_* value exits 78`

- [ ] **Step DW.5:** Say in the trust policy guide that OCX warns about an unknown key
  - Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/guides/pin-signer-identity.mdx`
  - Covers: C-026, S-021
  - Details: Read the research file: its "Orchestrator corrections", then section "TRUST-WARN" step 4 (moved here from the TW pipeline, because DW owns the page). Red first: `test_the_trust_guide_says_ocx_warns_about_an_unknown_trust_key` in the module of DW.1, built on one small table of required sentences `(file, pattern, why)` with a negative control (the same pattern is absent from another guide, so the check can go red); red because the page does not hold the words "warns on stderr". Then add the text in "Policy fields", after the sentence that a file written for a future OCX release still loads: "In a project `ocx.toml`, OCX warns on stderr and names each unknown key under `[trust]`, so a misspelled `builder` or signer key shows. The key is still ignored, and the user and system `config.toml` files stay quiet." It is the one sentence the ruling names, written as two only for the 25-word rule of the docs style (DOC-PLAIN-02); the required phrase "warns on stderr" stays. Each sentence stays at 25 words or fewer. Two neighbouring sentences of the page are checked at their site: "Unknown keys are ignored like everywhere else in `config.toml`" stays as written, because it stays true and the new text follows it; "An unknown key beside `include` or `exclude` is dropped as usual" gains the clause "and a project `ocx.toml` names it in the warning", because the scope table is one of the tables the warning covers. Report the number of cases the module now collects; commit no floor. Test command (it replaces the generated Test line): `cd test && uv run pytest lint/test_stale_report_spellings.py lint/test_docs_quality_gate.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`.
  - Commit subject: `docs: the trust policy guide says OCX warns on stderr about an unknown key in a project trust table`

#### RR: G-RELRULE: the contract ADR amendment and the release rule

- [ ] **Step RR.1:** Amend the contract ADR and write the release rule
  - Files: `.claude/artifacts/adr_ocx_interface_contract.md`, `.claude/rules/workflow-release.md`, `.claude/tests/test_ai_config.py`
  - Covers: C-012, S-009
  - Details: Read the research file: its "Orchestrator corrections", then section "G-RELRULE" step 1. Red first: `TestContractReleaseRule::test_release_sequence_and_adr_amendment` in `test_ai_config.py`, which reads the rule and the ADR for the five steps in order, the two headings, both supersede lines and the contract-scope row; red because none exist. Then write the ADR amendment with the lane names the plan fixes, the three supersede lines of the brief, and the release section with the workflow dispatches; keep the headings `#open-questions` and `#waivers-and-exemptions` unchanged. Test command (it replaces the generated Test line): `uv run --directory .claude/tests pytest test_ai_config.py -k TestContractReleaseRule -q`.
  - Commit subject: `chore(contract): the interface-contract ADR records the two lanes and rotate-all, and the release rule holds the baseline sequence`

#### XC: X-CAND and SIGN-CARRY: the candidate fetch by cause, two signing carry-overs

- [ ] **Step XC.1:** Classify the candidate fetch failure by cause
  - Files: `crates/ocx_project/src/resolve.rs`, `crates/ocx_project/tests/candidate_fetch.rs`
  - Covers: C-013, S-010
  - Details: Read the research file: its "Orchestrator corrections", then section "X-CAND" step 1. Red first, in the new file over a small `IndexImpl` fake whose digest request succeeds and whose manifest request fails with the scripted error: `resolve_lock_candidate_proxy_refusal_is_a_proxy_auth_failure` (evidence `ev-candidate-fetch-80`) and `resolve_lock_candidate_auth_failure_is_an_auth_failure` are red because `candidate_fetch_error` returns `RegistryUnreachable`; `resolve_lock_candidate_transient_fault_stays_registry_unreachable` and `resolve_lock_candidate_other_fault_stays_registry_unreachable` are green from the start, and a temporary map of everything to the authentication kind shows them able to go red. Then classify by cause in `candidate_fetch_error` (`resolve.rs:558`) after the policy and trust checks: call `classify_client_error(&err)` (`resolve.rs:757`, the classifier `retry_fetch` uses, which also walks the `source()` chain) and match its `ClientFailure` buckets. `Auth` builds `ProjectErrorKind::AuthFailure` (`error.rs:550`, exit 80, `registry_auth_failed`), `ProxyAuth` builds `ProjectErrorKind::ProxyAuthFailure` (`error.rs:565`, exit 80, `registry_proxy_auth_failed`), and `Transient`, `NotFound` and `Other` keep `ProjectErrorKind::RegistryUnreachable` (`error.rs:574`; a `RegistryTransient` source gives 75, anything else 69). `project_err_from_client` (`resolve.rs:1042`) only wraps the source into the kind a closure builds, so it carries no cause. Update the doc comment; no retry. The subject carries no `!`, as the phase 2 commits of the same kind did. The finalize recomposition decides whether the combined subject carries `!`. Test command (it replaces the generated Test line): `cargo test -p ocx_project --test candidate_fetch`.
  - Commit subject: `fix(project): a proxy refusal or rejected credentials on the candidate fetch exits 80, not 69`
- [ ] **Step XC.2:** Say that a caller outside tests passes the process proxy rules
  - Files: `crates/ocx_oci/src/endpoint.rs`
  - Covers: C-014
  - Details: Read the research file: its "Orchestrator corrections", then section "SIGN-CARRY" step 1. A doc line has no failing test; the check is the grep `rg -n "Outside tests pass" crates/ocx_oci/src/endpoint.rs`, empty before and one line after, and the crate's endpoint tests stay green. Test command (it replaces the generated Test line): `cargo test -p ocx_oci --lib endpoint::tests`.
  - Commit subject: `chore(oci): the proxy-rules variant of the Sigstore URL check says callers outside tests pass the process rules`
- [ ] **Step XC.3:** Route both Rekor requests through one sender
  - Files: `crates/ocx_sign/src/sign/rekor.rs`, `crates/ocx_sign/src/sign/error.rs`
  - Covers: C-014, S-011
  - Details: Read the research file: its "Orchestrator corrections", then section "SIGN-CARRY" step 2. Red first: `a_proxy_407_on_either_rekor_request_is_an_authentication_failure` in the test module of `rekor.rs`: a request built behind a loopback 407 proxy is passed to the new `send` and returns `SignErrorKind::ProxyAuthRefused`; red because `send` does not exist (compile error). The compile-red is accepted: the existing test of the classifier in the same module (`a_proxy_407_on_a_rekor_request_is_an_authentication_failure`, which calls `send_failure`) covers behaviour. So that the new test can also fail on behaviour once it compiles, it asserts on the result of `send` for the 407 request, and the step first writes `send` as a stub that returns `SignErrorKind::TransparencyLogUnreachable` for any failure and sees that assertion fail before it classifies through `send_failure`. Then add `send` beside `send_failure`, call it from `post_once` and `existing_entry`, leave the phase 2 classifier test standing. The builder is test-local; `error.rs` joins the step only if the duplication passes four lines. Test command (it replaces the generated Test line): `cargo test -p ocx_sign --lib sign::rekor::tests`.
  - Commit subject: `refactor(sign): both Rekor requests are classified by one sender, so a proxy 407 cannot lose its authentication exit at one of them`

#### TW: TRUST-WARN: a warning for an unknown key in a trust table of ocx.toml

- [ ] **Step TW.1:** Detect unknown keys in the trust tables and correct the three statements that said a typo is caught
  - Files: `crates/ocx_trust/src/unknown_keys.rs`, `crates/ocx_trust/src/lib.rs`, `.claude/artifacts/adr_trust_policy.md`, `crates/ocx_schema/src/docs/render.rs`, `crates/ocx_schema/tests/docs.rs`
  - Covers: C-023
  - Details: Read the research file: its "Orchestrator corrections", then section "TRUST-WARN" step 1. Write a stub that returns an empty list first, so the red is an assertion. Red first, inline in the new module: `a_policy_key_outside_the_known_set_is_reported` (`buider` in `trust.policy[0]`), with one test per table kind (`trust`, the scope table, the keyless signer, the key signer, and `system_locked`), the negative controls `claims_keys_are_never_reported`, `known_keys_are_silent`, `an_unknown_kind_entry_is_skipped` and `a_key_signer_may_carry_sigstore_to_be_refused`, and the tie `known_key_lists_match_the_serialized_fields` (a fully populated value of each type, built with an exhaustive struct literal so a new field breaks the test at compile time); red because the module does not exist. Then write `unknown_keys` and `unknown_keys_in_ocx_toml`, register the module in `lib.rs`, and replace the false `//` comment near the signer type with the true one: the published schema is open, so it flags no typo; the reader stays tolerant for fleet forward compatibility and `unknown_keys` reports a project file's typos. Two more statements say the opposite of the code and are rewritten at their site, as section 7 of the parent plan requires. First, the prose of `adr_trust_policy.md` (lines 162 to 166 at the anchor commit) says the entry carries `#[serde(deny_unknown_fields)]` so that typos fail fast; it becomes a statement that neither the entry nor the `[trust]` table denies unknown fields (fleet forward compatibility), that a typo in a project `ocx.toml` is reported by a stderr warning, and that the sketch below it is the superseded form already noted in the same record. Its check is a grep: `rg -n 'typos fail fast' .claude/artifacts/adr_trust_policy.md` prints one line today and nothing after. Second, the intro of the generated page `reference/project-file.md`, a string in `render.rs` (line 378), says every unknown `ocx.toml` key is a parse error with exit 78; that is untrue for `[trust]`. Red first, in `crates/ocx_schema/tests/docs.rs` beside `generated_texts_state_the_frozen_behaviour`: `the_project_file_intro_names_the_trust_tables_as_the_exception` renders the pages, reads the body of `reference/project-file.md` and asserts that the intro paragraph (the text before the first heading, not the whole body, which already names `[trust]` in a field section) holds no "An unknown key is a parse error" sentence without the exception and does hold the word "stderr"; red because the intro has the bare sentence and no "stderr". No test pins the old intro text (searched the tests and the website tests). Then reword the intro: an unknown key is a parse error (exit 78) except in a `[trust]` table, where OCX ignores it and warns on stderr, so `config.toml`-only keys such as `[shell]` stay refused. The step touches no doc comment, so no schema golden moves; the generated page changes and INT-3 regenerates it. Test command (it replaces the generated Test line): `cargo test -p ocx_trust --lib unknown_keys`, then `cargo test -p ocx_schema --test docs the_project_file_intro`.
  - Commit subject: `chore(trust): list the keys of each trust table and correct the statements that claimed schema typo detection`
- [ ] **Step TW.2:** Warn once per process about unknown trust keys when ocx.toml is loaded
  - Files: `crates/ocx_project/src/trust_keys.rs`, `crates/ocx_project/src/lib.rs`, `crates/ocx_project/src/config.rs`
  - Covers: C-024
  - Details: Read the research file: its "Orchestrator corrections", then section "TRUST-WARN" step 2. Write a stub that returns nothing first. Red first, inline in the new module: `a_misspelled_builder_names_file_table_and_key` (the pure function returns exactly one line, "proj/ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored"), `the_notice_never_holds_a_value`, `an_escape_sequence_in_a_key_is_escaped`, `an_empty_path_reads_ocx_toml`, `more_than_ten_keys_end_in_one_summary_line`, `a_notice_already_seen_is_not_repeated`, `a_clean_trust_table_yields_no_notice`; and in the tests of `config.rs`, `a_misspelled_trust_key_still_parses` (the file loads and its policy count is 1, so the reader stays tolerant); red because `trust_keys` does not exist. Then write the pure function and the printing function (a process-wide set keyed on the whole line, `ocx_util::diagnostic_warn!`, `ocx_config::terminal::escape_for_terminal`), and call it at the end of `from_str_with_path`, after every refusal. `crates/ocx_project/Cargo.toml` lists `ocx_config` (line 18) and `ocx_util` (line 27) among its dependencies, so no manifest edit is needed. Only this call touches `config.rs`; TW.4 edits another hunk of it. Test command (it replaces the generated Test line): `cargo test -p ocx_project --lib trust_keys`.
  - Commit subject: `feat(project): warn on stderr when a [trust] table of ocx.toml holds a key OCX ignores`
- [ ] **Step TW.3:** Warn on the verify path and prove the behaviour end to end
  - Files: `crates/ocx_cli/src/command/package_sign_common.rs`, `test/tests/test_status.py`, `test/tests/test_trust_policy.py`, `test/tests/test_trust_policy_signers.py`
  - Covers: C-025, S-018, S-019
  - Details: Read the research file: its "Orchestrator corrections", then section "TRUST-WARN" step 3. Red first (evidence `ev-trust-warning`): `test_project_policy_with_a_misspelled_builder_warns_and_still_verifies` in `test_trust_policy.py`, beside `test_project_tier_ocx_toml_policy_match_passes`: exit 0, exactly one line with "unknown key `buider` in `trust.policy[0]`" on stderr, stdout equal to a control run with `builder` spelled right; red because `package verify` reads `ocx.toml` through `policies_from_ocx_toml` and never warns. Written first as well: `test_status_warns_once_on_an_unknown_trust_key` (green already after TW.2: it guards stdout and exit code, the commit body says so), and the negative controls `test_a_trust_typo_in_config_toml_does_not_warn` and `test_a_managed_payload_with_a_trust_typo_does_not_warn`. The quiet clause of O34 is tested by acceptance and not by a unit test, because the quiet switch is one process-wide static that every other test of a unit-test binary would share, and the repository has no log-capturing helper in `ocx_project`: `test_exec_logs_an_unknown_trust_key_at_debug_and_prints_nothing` in `test_status.py` builds a project with a misspelled trust key through the module's own project helper (the lock run of the fixture may print the notice and is not asserted), runs `ocx exec` with the Python interpreter as the child, and asserts exit 0, a stdout equal to the child's output and no "unknown key" on stderr; its control runs `ocx exec` with the root `--log-level debug` on the same project and finds the notice, so the silence is a level decision and not a missing notice. It is green already after TW.2, which prints through `ocx_util::diagnostic_warn!`; it can go red, shown once in this step by swapping that macro for `log::warn!` in `trust_keys.rs` for one run (the stderr assertion fails) and restoring it. Then call `ocx_project::warn_unknown_trust_keys` in `project_trust_policies` after the file is read and before the trust-only parse; the report and exit code do not move. Report the number of acceptance cases added (five); commit no floor. Test command (it replaces the generated Test line): `cd test && uv run pytest tests/test_trust_policy.py::test_project_policy_with_a_misspelled_builder_warns_and_still_verifies -v`; run the other four cases with `-k` before the commit. The module needs the Sigstore stack its fixtures already start.
  - Commit subject: `feat(trust): ocx package verify warns about an unknown key in a project trust table`
- [ ] **Step TW.4:** Describe the from node of a group tool in the project schema
  - Files: `crates/ocx_project/src/config.rs`
  - Covers: C-027
  - Details: Read the research file: its "Orchestrator corrections", then section "BOUNDS" step 4, item 4, and its file-owner row for `crates/ocx_project/src/config.rs` (this edit moved here from the BOUNDS steps). Red first: `a_group_tool_from_node_states_its_description` in the tests of `config.rs`, which calls `group_tools_schema` and reads the `description` of `from` in its second `oneOf` arm; red because the node has none. Then add the description to the `json_schema!` body in `group_tools_schema`: it states the user contract only, in glossary terms. Test command (it replaces the generated Test line): `cargo test -p ocx_project --lib from_node`.
  - Commit subject: `docs(schema): the project schema describes the from node of a group tool`

### Integration and review

- [ ] SF, GT, XC, RR, DW and TW merged, each as one merge commit. Expected textual conflicts:
  none, because the file sets are disjoint; a conflict is a bug of the plan and goes back to the orchestrator.
- [ ] INT-3, as one commit per item group below, in this order:
  1. Reader edits and reversed pins in files no pipeline owned. Reword the stale comment "added by a
     later package" at `test/lint/test_contract_baseline.py:37` (then `uv run ruff check` on it).
     Reword the row `shim` of `website/src/data/glossary.json` ("record kind `deferred`" becomes a record whose `type` is `deferred`); item 5 regenerates the glossary page from it. Grep `sigstore.<name>` in `crates`, `test` and `.claude/rules` (the website reference keeps its
     `<name>` headings); grep the D5 and D6 term list of `research_interface_freeze_renames.md` over
     the hand-written pages under `website/src/content/docs`; grep the names the contract ADR writes
     (`contract:lint`, `scripts/contract_lane.py`, the three lane files) against the files on disk.
     A hit in a file no pipeline owned is fixed here; a hit in a template-owned file, such as
     `taskfiles/baseline.taskfile.yml`, is reported and never edited.
  2. Every schema golden: `cargo run -q -p ocx_schema -- <kind> >
     crates/ocx_schema/tests/golden/<kind>.json` for all 14 kinds the directory holds at the head,
     `reports`, `errors`, `cli`, `cli-schema`, `metadata`, `vendor-manifest`, `execution-record`,
     `project`, `project-lock`, `patch`, `config`, `config-v2`, `patch-v2` and `index`, and for the
     new `surface` (created here, once). They are regenerated after every pipeline is merged, so
     the bounds, formats and descriptions of BOUNDS reach every kind. `git status`
     then shows only changes a pipeline claims: BOUNDS and GT.5 move reports, errors,
     vendor-manifest, execution-record, index, metadata, patch-v2, config, config-v2, project and
     project-lock; CLI-PH, `since`, D3 and HELP move `cli` (and `cli-schema` for the first two);
     D3 moves the kinds of its brief; `surface` is new. A golden that moves with no claim stops the
     step and goes back to the orchestrator; a kind with a claim and no diff is reported. Add the
     row `surface_document_matches_golden => "surface"` to
     `crates/ocx_schema/tests/golden_schemas.rs` in the same commit.
  3. The SDK golden: `cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust`.
     BOUNDS and HELP are expected not to move it; a move is reported and read before it is kept.
  4. `crates/ocx_cli/src/exit/detail_rows.txt`: phase 3 adds no slug, so `cargo test -p ocx
     detail_rows_snapshot_matches_the_registry` must pass without a rewrite. Say so in the commit
     body of item 3.
  5. Reference pages: `task website:reference:generate`, then `task website:reference:check` and
     `task website:glossary:check`. The generated command reference pages change after HELP (the
     tags, the value names and the summaries) and the intro of `reference/project-file.md` changes
     after TW.1; the environment reference is checked and expected to stay as it is. Read the pages that now hold `[config: sigstore.{name}.rekor_url]` for
     rendering of the braces and brackets.
  6. Ledger: run `cargo test -p ocx_sdkgen --test compat_gate`, paste the stanzas it prints into
     `crates/ocx_schema/contract/ledger.toml`, and check that the gate reports no stale, missing or
     duplicate row. Expected: one `doc` row per reworded surviving pointer (49 from D3: reports 48,
     errors 1; the `launcher exec` pointer keeps its `semantic` row), about 51 `doc` rows for the
     union tag descriptions that BOUNDS adds, about four `B06` rows for `format: uri`, and two `B06`
     rows for the 255 bound (`/$defs/BundleMetadataVersion` in reports, `/$defs/ExitCode` in
     errors). No row for a bound equal to the type's own limit. Check that the errors document is
     still at version 2 and that no report root is past baseline + 1. Where the gate asks for
     nothing, say so in the commit body.
  7. The lane inputs: with no known file, `python3 -B -I scripts/contract_lane.py lint` lists the
     findings left on the merged goldens and the merged surface file. Each must be answered by a
     lane row. Correct the two lane files for a row that matches nothing (a FAM-GATE-05 finding,
     for example after HELP changed a name) and for a residue finding whose anchor moved. A finding
     that no row answers and that is a help-text rule or a fixable golden rule stops the step and
     goes back to the orchestrator: it is never listed. A rule with no pin that the real surface
     shows is answered by the policy of the surface table. Write `python3 -B -I
     scripts/contract_lane.py lint --emit-known >
     crates/ocx_schema/contract/lane/known-findings.json`; the file is expected to be empty, and an
     entry is named in the commit body with the reason that its fix moves no gated golden and is
     not help text. Run `test_every_new_pin_is_marked_proposed_until_the_owner_rules` and give the
     owner its list of proposed pins (K11 to K17 after integration) in the report; the review flips each to ruled or
     removes it. Then `task contract:lint` exits 0, and a planted camelCase key in a golden copy
     makes it exit 1 (restore it).
  8. Counts and floors, each from the command named here, run after the merges. Add the `rust_test`
     target `candidate_fetch` to `crates/ocx_project/BUILD.bazel` and its row to
     `crates/TEST_TARGET_MAP.toml` in one commit (copy the stanza of an existing integration-test
     target; the row rules are in the map header). Raise a row only where its libtest summary line
     changed: `ocx_sign_test`, `ocx_trust_test`, `ocx_project_test`, the `ocx_package` library row
     (GT.5), the `ocx_sdkgen` library row, the `ocx_schema` library row, `cli_fields`,
     `schema_outputs` and `//crates/ocx_cli:help_surface` (4 cases, plus the nine of HELP). Say in
     the commit body that the counts come from summary lines, not from a Bazel run. `test/LINT_FLOOR`:
     the count that `cd test && uv run pytest lint --collect-only -q` prints. `test/SUITE_FLOOR`:
     raise it by the five acceptance cases of TW.3, read from `uv run pytest --collect-only -q`.
     `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py` should not change (no
     acceptance module is added); confirm with `ls test/tests/test_*.py | wc -l`. `Cargo.lock`
     should not change. Decide `crates/NEXTEST_FLOOR` as phase 2 did and say so.
  9. `.claude/artifacts/plan_interface_freeze.md`: remove the phrase about `[env: ...]` tags from its
     section 3 list of 0.7.x work (R30), and advance the Status to phase 4 to plan.
- [ ] Integration gate: `task verify:scoped --force`; the workspace structure test, `cargo test -p
  ocx_test_support --test workspace_structure`; the surface golden byte test, `cargo test -p
  ocx_schema --test golden_schemas`; `task ci:lint`, which now holds `task contract:lint`, then the
  other parts of the pull request lint job, `task lock:check`, `task baseline:check`,
  `task workflows:lint` and `task secrets`; the website lanes in order, `task website:test` (the
  schema-terms test with its floors met), `task website:build`, `task website:check`; `task
  claude:tests`; the term search of D5 and D6 finds nothing; the lint modules
  `test_doc_binding.py`, `test_deprecated_spellings.py`, `test_root_option_position.py` and
  `test_stale_report_spellings.py` pass; then `task verify:mark`. The checks that must be stated in
  the report: the errors document stays at version 2, no report root passes baseline + 1,
  `task contract:lint` exits 0 with a `known-findings.json` that is empty or holds only what the
  rulings allow, and the compat gate reports no stale, missing or duplicate row. Show the red state
  of the ratchet once (item 7) and read the gate summary before recording a verdict.
- [ ] `/hex-review` over the landed range, one seat per pipeline (SF, GT, DW, RR, XC, TW) plus
  one seat for the seams (generated files, ledger, counts, the lane inputs, cross-pipeline pins). A
  security seat on `opus` reads only the diffs under `crates/ocx_oci`, `crates/ocx_sign`,
  `crates/ocx_trust`, `crates/ocx_config` and `crates/ocx_store`; XC, the description rewording of
  GT and TW.1 (the trust detector) reach them. Every other seat runs on `sonnet`.
- [ ] Push the branch to the draft pull request after the phase, once the gate and the review are
  clean, then watch the pull request checks. A red infrastructure job is rerun once.
- [ ] Worktrees and branches removed; the parent plan Status advanced.

## Rollback Plan

1. Every pipeline lands as one merge commit on `hex/interface-freeze-0.7`: revert the merge.
2. Before the push, nothing is on the remote, so no remote state needs restoring.
3. After a revert, rerun items 2 to 8 of INT-3 so the goldens, pages, counts, ledger and lane
   inputs match the code. The `doc` and `B06` ledger rows and `known-findings.json` go with the
   revert of INT-3.
4. No data rollback exists: the phase changes no state file, report key or slug. The warning of
   TW is stderr text only.

## Risks

| Risk | Mitigation |
|------|------------|
| `contract_lint`, the compat gate, the golden tests, the real-golden case of `schema-terms` and `task contract:lint` are red on every pipeline head. | Expected: the committed generated files are stale and the two lane inputs do not exist until INT-3. A step proves its own red and green with a locally regenerated file. |
| Three cold cargo builds at once exhaust disk or memory. | At most three chains run at once; `CARGO_BUILD_JOBS=4`; one target directory per worktree. |
| SF is fourteen steps long and the critical path. | It starts first; its five packages cannot be split without a shared file (`lib.rs`, `cli.rs`, the surface document). |
| The surface counts are unknown, so SF.13 may find more rules than the table lists, and the pins grow. | The step records the real counts; a rule with no pin and no lane fix is a new pin by O23; INT-3 stops on a finding that no row answers. |
| A scope-wide pin hides new findings of its rule. | O23 prefers per-pointer exemptions up to three rows; each pin states the loss in its reason. |
| New pins are permanent once the tag baselines the goldens. | Each is marked `proposed`, a test lists them, and the phase report gives the owner the list before the tag; the review or INT-3 flips each to ruled or removes it. |
| The lane tests may exceed the `scripts:self-test` budget. | No test under `scripts/tests` builds with cargo: SF.13 runs the wrapper over a fixture surface file and fixture schemas in a temporary directory, and the real surface file is run only by INT-3's `task contract:lint`, which is in the integration gate. The budget itself is not measured. |
| `ci:lint` may run a `python3` older than 3.11 (no `tomllib`). | The lane tests fail visibly; `scripts:dead-path-sweep` in the same lane already uses bare `python3`. Not established for the runner. |
| `scoped_gate.py` routes a change under the lane directory or the golden directory to no row. | CI runs the lane through `ci:lint`; INT-3 runs it by hand. Not established. |
| The `doc` and `B06` rows must name every root a pointer reaches. | The gate prints the stanzas with the roots; INT-3 pastes and the gate re-run reports stale or missing rows. |
| `schema-terms` reads the surface golden too; its summaries come from `cli.json` and may hold a new hit. | INT-3 runs the test after item 2; a hit is fixed at its source. |
| A reworded doc comment may be asserted by an inline test. | Not established; a red test in the touched crate names it and the step rewrites the assertion at its site. |
| The new `candidate_fetch.rs` needs a Bazel target and a crate the manifest may lack. | INT-3 adds the target and row in one commit; the step returns `infeasible` when a dependency is missing. |
| The D6 hits come from a term list, not a type check. | The lint module holds the list; the INT-3 term search uses the same list and finds nothing. |
| The ADR text names lane files before they merge. | The names are fixed in this plan and INT-3 greps them. |
| Line numbers of the contract ADR move when RR inserts text; the freeze ADR cites three of them. | The freeze ADR also names the sections, so the citations stay readable. |
| A lane row can match nothing, or a residue anchor can move, after the merges. | SF.13 triages after the HELP steps and writes no row for a help-text finding. INT-3 item 7 runs the lane over the merged surface, corrects both lane files and stops on a finding that is help text. |
| `format: uri` and `format: date-time` are checked by the conformance hook's validator; a value of `run_url`, `pull_request_url` or the prune `url` that is not a valid URI for some input would fail an acceptance run. | Not established; the acceptance suite is the check. A real value that is not a URI is fixed at its writer, not by dropping the format. |
| The 255 bound of O30 narrows two nodes with no baseline bound and costs two `B06` rows, the one exception R29 names to its rule that a bound costs no row. | The two rows are named in "Effects on versions" and INT-3 item 6; the owner may prefer 9007199254740991 on those two nodes, which costs no row. |
| The name-based format rule could match a future property by accident. | The scan test of SF.6 lists the only matched properties; a new match fails it. |
| The tags show brackets and braces in generated markdown and in shell completion (only zsh escaping was read). | `task website:reference:check` and the markdown lint at INT-3; the completion tests stay green because the tags are ASCII. |
| A name-derived env tag could tag a flag for an unrelated future variable. | `tags_every_flag_bound_to_a_variable_carries_the_env_tag` pins the pair table; a new pair adds a row. |
| A script that runs `ocx` in a loop over a project with a misspelled trust key sees the warning on every run. | Accepted: the notice is once per process and debug level on the environment-evaluation commands; a per-file stamp is not designed. |
| On `package verify` the notice is printed before the trust-only parse, so a file that then fails that parse can print a notice and fail. | Not established which order is better; the step may move the call after a successful parse. |

## Notes

- Step ids are pipeline-based (SF, GT, DW, RR, XC, TW), because the plan tool matches a step by its id
  alone. For the same reason no pipeline reuses an id of an earlier phase (`CLI`, `EDGE`, `ENV`,
  `GATE`, `JA`, `JB`, `JC`, `JD`, `LINT`, `OCI`, `REC`, `TOOL`, `SX`, `CL`, `VAR`, `CHK`, `DOC` are
  taken on this branch; `TW` is new here).
- Hand-over notes that stay open and are not fixed here: the review notes of phases 1 and 2
  (`ClosureDepOut` outside `PinnedIdentity`, digest tests coupled to the shard layout, no
  acceptance case for a failing probe through `ocx self setup`, a `CONFIG_KEYS` row typo caught only
  for the `--registry` row, the unverified `TEST_TARGET_MAP` counts). Outside this series and to be
  reported to the owner: the template-owned baseline task greps ` cached$`, `task scripts:lint` reports
  ruff errors in files this series does not touch, and the suite census pins lag the live counts.
- Finalize notes: drop the `!` from the `package which` fix commit; recompose `docs(plan):` subjects
  as `chore:`; the mirror tool must read `PushReport.digest` and be compiled against the changed
  error enums.
- No open question blocks execution; O30 and O34 are listed for the owner. O30 puts 255 on the exit
  code and bundle metadata version nodes, which costs two `B06` ledger rows, while 9007199254740991
  on those two nodes would cost none. O34 keeps the trust-key notice at debug level on the commands
  that evaluate an environment. O26 to O33 stay open to the owner's overruling as well.
- Outcome (2026-12-13): executed, reviewed in one call over three rounds and approved on a green local
  gate (thirteen lanes). Round 1 found one contract not met (`ocx help <command>` printed help without
  the generated tags) and 22 warnings; two fix passes closed them. O38 to O42 come from the review.
- Carried into phase 4: the acceptance case for a bare `ocx help` asserts no generated tag yet; about
  20 rows of `crates/TEST_TARGET_MAP.toml` sit far below the real counts, on the main branch too, and
  the header prose of that file is stale; the trust-key notice has no acceptance case in attestation
  mode; the pass-through of the process-wide set in `warn_unknown_trust_keys` has no test.
- For the owner: pins K11 to K17 stay proposed until ruled.
- After this plan: phase 4 (coverage, recapture, rules), then phase 5 and the consumer repositories.
