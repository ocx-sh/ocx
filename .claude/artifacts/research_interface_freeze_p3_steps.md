# Research: interface freeze, phase 3 step briefs

Step briefs for [`plan_interface_freeze_p3.md`](./plan_interface_freeze_p3.md): one brief per
package, taken from read-only explorers that read the tree at `278b43c22` (the head of
`hex/interface-freeze-0.7` after phase 2). No explorer ran a build or a test, so every "red
today" claim, every count and every line anchor comes from reading or from a script over the
committed files. The G-LANE counts of schema findings come from running the shipped lint script
at that head. The counts of surface findings are indicative only: no surface file exists yet. The lane section holds the dispositions of the owner rulings, not the first draft.

How a step uses this file: read "Orchestrator corrections" first, then the section of its
package. The corrections win over a brief wherever they differ. A line number is an anchor at
`278b43c22`; search for the named symbol when it moved. The briefs follow in pipeline order
(SF: CLI-PH, G-SURFACE, BOUNDS, HELP, G-LANE; then GT, DW, RR, XC, TW). The briefs of BOUNDS, HELP and TRUST-WARN were added after the owner rulings R29 to R31 and are written as the explorers returned them; section 7 of the corrections wins over each of them. Every step id in this file is a new id (section 1). A brief that names a "Step 1", "Step 2" or "Step 3" of its package is cut
into plan steps by section 1.

## Orchestrator corrections

### 1. Pipeline map and step ids

| Pipeline | Packages in order | Step ids |
|---|---|---|
| SF | CLI-PH, G-SURFACE, BOUNDS, HELP, G-LANE | SF.1 to SF.14 (CLI-PH: 1; G-SURFACE: 2 to 3, step 2 is its brief's Step 1, step 3 is its Step 2; BOUNDS: 4 to 7, its Steps 1 to 4 in order; HELP: 8 to 11, its Steps 1 to 4 in order; G-LANE: 12 to 14) |
| GT | D3, then the bundle version bound of BOUNDS | GT.1 to GT.5 (the four steps of the D3 brief, in order; GT.5 is the `bundle.rs` item of BOUNDS Step 2) |
| DW | D5, D6, then the guide sentence of TRUST-WARN | DW.1 to DW.5 (D5: 1 to 2, D6: 3 to 4, DW.5 is TRUST-WARN Step 4) |
| RR | G-RELRULE | RR.1 |
| XC | X-CAND, SIGN-CARRY | XC.1 to XC.3 (X-CAND: 1, SIGN-CARRY: 2 to 3) |
| TW | TRUST-WARN, then the `from` description of BOUNDS | TW.1 to TW.4 (TRUST-WARN Steps 1 to 3 in order; TW.4 is the `from` node item of BOUNDS Step 4) |

Every step id in this file and in the plan is a new id: BOUNDS is SF.4 to SF.7, HELP is SF.8 to
SF.11 and the lane is SF.12 (the wrapper), SF.13 (the registry and exemptions) and SF.14 (the wiring).
The brief of G-LANE names its steps "Step 1" to "Step 3" and needs no change.

The parent plan fixes G-LANE after G-SURFACE, and the surface file is built from the same
export value as `cli.json`, so SF runs CLI-PH first (it changes a value both documents carry),
then the surface exporter, then the lane that reads the surface file. Everything in one chain
shares `crates/ocx_schema/src/cli.rs`, `crates/ocx_schema/src/lib.rs` or the surface golden, so no
part of SF can run in parallel with another. BOUNDS and HELP sit inside the chain: BOUNDS edits
`lib.rs` after the surface steps, and HELP edits the body of `ocx_command()` in `cli.rs`. The plan
lint refuses two pipelines that share a file even when one depends on the other, so HELP cannot be
a pipeline of its own. Both come before G-LANE, so the lane is triaged on bounded goldens and on the
real help text.

### 2. Dependencies a brief states that this section changes

- G-RELRULE does not wait for G-LANE. The brief proposes landing it after the lane because its
  "Two lanes" text names files the lane creates. The plan fixes those names instead
  (`task contract:lint`, `scripts/contract_lane.py`, `crates/ocx_schema/contract/lane/vocabulary.toml`,
  `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/lane/known-findings.json`),
  and the integration step greps that every name the ADR writes exists. The step test checks
  headings only. RR is therefore a wave 1 pipeline with no dependency, and G-LANE cites no
  anchor of the contract ADR that RR adds (it cites only the heading `#waivers-and-exemptions`,
  which exists).
- G-SURFACE Step 1 (the `since` field) runs. The brief made it conditional on open question 1;
  decision O18 of the plan settles it.
- X-CAND and SIGN-CARRY share one chain although their file sets are disjoint. Both are small,
  and one chain keeps the number of worktrees low, of which at most three run at once.
- TW needs no other pipeline and runs in wave 1. The brief of TRUST-WARN chains its Step 4 behind
  DW.1 because both edit `pin-signer-identity.mdx`; section 4 moves that step into DW as DW.5, so
  TW does not wait. The `from` description of the BOUNDS brief edits
  `crates/ocx_project/src/config.rs`, which TW edits for the warning, so it is TW.4.
- BOUNDS and HELP wait for SF.3 (the surface exporter) by chain order, not by a pipeline edge.
- D3 has no dependency on another phase 3 package. Its test reads whatever goldens exist in the
  directory, so the surface golden, once created at integration, is read too.

### 3. Items a brief lists that this section moves to the integration step (INT-3)

| Item | Brief | Who applies it |
|---|---|---|
| `crates/ocx_schema/tests/golden/surface.json` and the row `surface_document_matches_golden => "surface"` in `crates/ocx_schema/tests/golden_schemas.rs` | G-SURFACE | INT-3 creates the file and adds the row in one commit; a row without its golden is red. The SF.3 tests read the exporter output and need no committed file. |
| `crates/ocx_schema/contract/lane/known-findings.json` | G-LANE | INT-3. The file is expected to be empty (R29, R30, correction 15): it may hold a finding only when its fix moves no gated golden and is not help text. `--emit-known` writes it; an entry is justified in the commit body. SF.13 lands the vocabulary and the exemptions only. A missing file reads as an empty set (step SF.12), so the lane runs without it. |
| 49 `doc` rows in `crates/ocx_schema/contract/ledger.toml` (reports 48, errors 1) | D3 | INT-3 pastes the stanzas the compat gate prints after the goldens are regenerated. The brief lists the pointers; the gate decides which roots each row names. |
| `test/LINT_FLOOR` | D5, D6 | INT-3 sets it from `cd test && uv run pytest lint --collect-only -q`. The D5 and D6 steps report the number of cases they added in their return note and commit no floor. |
| `crates/TEST_TARGET_MAP.toml` rows, `crates/NEXTEST_FLOOR`, `crates/ocx_project/BUILD.bazel` | X-CAND, SIGN-CARRY, CLI-PH, G-SURFACE | INT-3 adds the `rust_test` target for the new file `crates/ocx_project/tests/candidate_fetch.rs` (section 5) and its map row in one commit, copying the stanza of an existing integration-test target, and raises the rows whose libtest summary line changed (`ocx_sign_test`, the `ocx_schema` library row and `cli_fields`). The count comes from the summary line, not from a Bazel run, as in phase 2; INT-3 says so in the commit body. |
| The stale comment "added by a later package" at `test/lint/test_contract_baseline.py:37` | G-SURFACE | INT-3, in the same commit as the surface golden (a Python edit: `uv run ruff check` on the file). |
| Regenerated `cli.json`, `cli-schema.json` and the nine goldens D3 rewords, every other schema golden once more after the bounds pass (reports, errors, vendor-manifest, execution-record, index, metadata, patch-v2, config, config-v2, project, project-lock), the SDK golden, the generated command reference pages and the environment reference | CLI-PH, G-SURFACE, D3, BOUNDS, HELP | INT-3 regenerates once. A step regenerates what its test reads and restores it before it commits. |
| The `doc` ledger rows for the descriptions BOUNDS adds (about 51), the `B06` rows for `format: uri` (about 4) and for the 255 bound of the exit code and bundle metadata version (2) | BOUNDS | INT-3 pastes the stanzas the gate prints. No row for a bound equal to the type's own limit. |
| `test/SUITE_FLOOR` (five acceptance cases of TW.3), the rows `ocx_trust_test`, `ocx_project_test`, `ocx_package`, `ocx_sdkgen`, `schema_outputs` and `//crates/ocx_cli:help_surface` (4 cases to 13), `crates/NEXTEST_FLOOR` | BOUNDS, HELP, TRUST-WARN | INT-3, from summary lines. This replaces the sentence below that `test/SUITE_FLOOR` should not move: TRUST-WARN adds five acceptance cases to existing modules. |
| The phrase about `[env: ...]` tags in `plan_interface_freeze.md` section 3 | HELP | INT-3 (the parent plan). The same phrase in `adr_interface_freeze.md` is removed by SF.13 (R30). |

### 4. One owner per shared file

| File | Owner | Rule |
|---|---|---|
| `crates/ocx_schema/src/cli.rs` | SF | CLI-PH edits the key test and the field doc of `config_key` (one added sentence: a user-chosen segment is written in braces); SF.2 edits `Deprecation`. SF.8 (HELP) edits the body of `ocx_command()` only, one line. D3 does not touch this file. The brief's remark that D3 may reword the field doc is void: the sentence is SF's and the glossary test has no hit on it. |
| `.claude/artifacts/adr_interface_freeze.md` | SF (SF.13) | New pins K11 onward, the rulings R29 to R31, and the removal of the `[env: ...]` phrase from its 0.7.x list (R30). D7 (phase 4) edits the same file later, not in this phase. |
| `crates/ocx_schema/contract/contract.toml` | SF (SF.13) | One row only: the v1 patch descriptor is reclassed to direction `input`, class `input-fleet`. The class is already in the list of `test/lint/test_contract_baseline.py`, so that test is only run. |
| `crates/ocx_schema/src/lib.rs`, `reports.rs`, `errors.rs`, `crates/ocx_index/src/wire.rs`, `crates/ocx_sdkgen/src/compat.rs` and its corpus | SF (SF.4 to SF.7) | BOUNDS. Order inside the chain: SF.4 (gate), SF.5 (bounds), SF.6 (formats), SF.7 (descriptions); each reads the previous step's `lib.rs`. |
| `crates/ocx_package/src/metadata/bundle.rs` | GT (GT.5) | GT edits its doc comments in GT.2 and GT.3; the `json_schema!` body bound is GT.5, after both. |
| `crates/ocx_project/src/config.rs` | TW (TW.2, TW.4) | TW.2 adds one call at the end of `from_str_with_path`; TW.4 edits `group_tools_schema`. Two hunks, one chain. `crates/ocx_project/src/resolve.rs` stays XC's. |
| `website/src/content/docs/guides/pin-signer-identity.mdx` | DW (DW.1, DW.5) | DW.1 edits the `verified_by` line, DW.5 adds one sentence in Policy fields. |
| `crates/ocx_cli/src/app.rs`, `app/help_tags.rs`, `app/context_options.rs`, `options/verify.rs`, `options/group_selection.rs`, `options/vendor_output.rs`, `options/forge_write.rs`, `command/shell_completion.rs`, `command/self_group/activate.rs`, about 55 files of `command/*.rs` and `crates/ocx_cli/tests/help_surface.rs`, `.claude/rules/quality-cli-help.md` | SF (SF.8 to SF.11) | HELP. `command/launcher.rs` stays GT's (GT.3) and is not in this set. The three hand-written usage quotes (`explanation/local-index.mdx`, `guides/work-offline.mdx`, `guides/serve-an-index.mdx`) are SF.11, because DW's sweeps do not touch those three pages. |
| `crates/ocx_trust/src/{lib,unknown_keys}.rs`, `crates/ocx_project/src/{lib,trust_keys}.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, the three acceptance modules of the trust warning | TW | TRUST-WARN. XC owns other files of `ocx_project` and `ocx_sign`. |
| `.claude/rules/subsystem-taskfiles.md` | SF (SF.14) | SF.14 adds `contract:lint` and also corrects the sentence of the `contract:` row that says rotate copies three goldens (stale since rotate-all): the G-RELRULE brief proposed this. RR does not touch the file. |
| `.claude/tests/test_ai_config.py` | RR | SF runs it but does not edit it. |
| `.claude/tests/test_workflows.py` | SF (SF.14) | One new row. |
| `test/lint/test_stale_report_spellings.py` | DW | DW.1 creates it, DW.3 and DW.4 extend it. See section 5. |
| `website/package.json`, `website/tests/glossary.test.mjs` | GT | |
| `.claude/rules/subsystem-website.md`, `.claude/rules/docs-style.md`, `.claude/skills/docs/references/vocabulary.md` | GT (GT.4) | |
| `crates/ocx_cli/src/command/launcher.rs` | GT (GT.3) | One word of help text; the `semantic` ledger row for its pointer already exists. |
| `.claude/artifacts/plan_interface_freeze_p2.md` | SF (SF.1) | The closed phase 2 plan gets the one sentence of O15 rewritten and one dated line. After the edit both lints still run clean on it (the step runs them). |

Files that belong to no pipeline: every schema golden, the SDK golden, `ledger.toml`,
`detail_rows.txt`, the generated reference pages, `Cargo.lock`, `test/SUITE_FLOOR`,
`test/LINT_FLOOR`, `crates/TEST_TARGET_MAP.toml`, `crates/NEXTEST_FLOOR`,
`scripts/bazel_gate_proofs.py`, the launcher blobs, `known-findings.json` and `golden_schemas.rs`.
Phase 3 adds no slug and no acceptance module, so `detail_rows.txt` and
`ACCEPTANCE_MODULE_TARGETS` should not move; INT-3 confirms each. `test/SUITE_FLOOR` rises by the
five acceptance cases of TW.3.

### 5. Changes to a brief

- **G-SURFACE.** O18 to O20 answer its three open questions (`since` becomes a cli.json field;
  the output-mode collapse order; arg-level aliases listed as lost). The exporter commit subject
  stays `chore(schema):` because the surface document is contract tooling, not a user-facing
  change. SF.2 keeps `feat(cli):` with no `!`: a new key in the `deprecated` object is an addition.
- **G-LANE.** (a) Step 1 also adds `--emit-known`: it prints the `known-findings.json` content for
  the current findings and exits 0, so INT-3 seeds the file by a command and not by hand
  (test: `test_emit_known_prints_sorted_keys_and_exits_0`). (b) Step 2 triages by hand with a real
  surface file: SF.3 already landed in the same chain, so the worker generates `surface.json` with
  `cargo run -q -p ocx_schema -- surface` into a temporary directory beside a copy of the schema
  goldens, runs the lane over it, and leaves nothing in the tree. That run is not a test. The
  surface counts of the brief are indicative; the step records the real ones in its return note.
  (c) The triage policy is decision O23 as the owner rulings R29 to R31 shape it: a finding is fixed
  in 0.7.0 by BOUNDS, HELP or TW.4, or it is a lane row with a decision anchor, or it is a lane row
  with a new pin marked `proposed`. Every new pin (K11 onward) is written to the decision record
  with the marker `proposed` and keeps it until the owner rules. HELP's steps (SF.8 to SF.11) come
  before this step, so the surface it triages already has the generated tags, the value names and
  the summaries; the real counts of the surface rules are recorded in the return note. (d) No test under
  `scripts/tests` builds with cargo. The test of step 2 that runs the wrapper writes a small
  fixture surface file (one that passes `surface.schema.json`) and fixture schemas into a temporary
  directory and runs the wrapper over them with the committed lane files; the run over the real
  surface file is INT-3's `task contract:lint`, which is in the integration gate. (e)
  `known-findings.json` is not committed by the step (section 3). A test holds it free of help-text
  rules and of rules whose fix moves a gated golden (the fourth test of step 2). (f) The file
  `test_completeness.py` rejects the double-quoted literal for the self-test flag: the wrapper
  names it once in a constant spelled with single quotes.
- **D3.** `entrypoints_dir` goes to `ALLOWED` (O21). The 49 ledger rows are INT-3's. The step
  commits no golden. Step 1 leaves the real-golden case red on the pipeline head: it goes green
  only when INT-3 regenerates the goldens, and steps 2 and 3 prove it green on locally
  regenerated copies.
- **D5.** The plan's red `rg` is already green, so the red test is the new lint module. The step
  files list drops `test/LINT_FLOOR` (section 3). The module is built as one table of rows
  `(files, pattern, why)` so that D6 can add rows scoped to single files; the brief's constant
  `SWEPT` becomes the union of the row globs. It holds a positive control per row group and a
  reader floor (files read at least 30 for the guides).
- **D6.** The brief had no test. DW.3 and DW.4 each add rows to the D5 module, so the step has a
  red test and not only a grep. The rescan of the whole hand-written tree (section D6, Facts) added
  four pages to DW.3 (`explanation/signing.mdx`, `explanation/toolchain-render.mdx`,
  `explanation/toolchain-tree.mdx`, `publishing/snapshot-tracks.mdx`) and extra lines on two pages
  DW.4 already owns (`explanation/deferred-packages.mdx`, `explanation/toolchain-activation.mdx`). Rows of the invalid-variable step are scoped to the five files the
  brief names, so the config-value lines (`integration/proxy-and-ca.mdx:226` and
  `explanation/managed-configuration.md:231,235`) stay unmatched; a negative control proves that
  scoping. The grep of the brief remains as a second check. The two prose lines of
  `reference/env-composition.md` that call the integration key a namespace (lines 166 and 196) are
  taken: DW.3 adds two file-scoped rows for them (the patterns `declare the same namespace` and
  `namespaces within one package's contribution`), which makes 20 hit lines, and rewords both to
  say integration key. The word `namespace` stays where it means an OCI namespace. Where a brief asks for a claim about
  the prompt hook or the launcher shim process, the step states only what `reference/environment.md`
  and `test/tests/test_env_strict.py` prove.
- **G-RELRULE.** The ADR text uses the names fixed in section 2, says that persisted input
  documents are listed and rotated and that their breaks are not yet gated (the input-direction
  differ is not built), and uses the workflow dispatch, not "the owner tags".
- **X-CAND.** The step classifies through `classify_client_error` and the `ClientFailure` buckets;
  `project_err_from_client` only wraps the source into the kind a closure builds and carries no
  cause. The `ManifestMock` text of the section's step 1 is superseded by this entry: the tests
  go into the new file named below. O22: a not-found bucket on the candidate fetch stays 69, as O16 reads literally.
  The four new tests do not go into the unit-test module of `resolve.rs`. They go into a new
  file, `crates/ocx_project/tests/candidate_fetch.rs`, which calls only the public items
  (`resolve_lock`, `ResolveLockOptions`, `ProjectConfig`) over a small `IndexImpl` fake of its
  own: its digest request succeeds and its manifest request fails with the scripted
  `ClientError`. The brief's field on `ManifestMock` is dropped, so the change in `resolve.rs` is
  the production code and its doc comment only. The `ocx_project` dev-dependencies already carry
  the `__testing` features that expose `IndexImpl`. If a crate the file needs is not a dependency,
  the step returns `infeasible` (the manifest is outside its file set). The commit subject stays
  `fix(project): ...` without `!`, as the phase 2 commits of the same kind did; the finalize
  recomposition decides whether the combined subject carries `!`.
- **SIGN-CARRY.** The wrapper step is red by a compile error only, and that is accepted: the
  existing test of the classifier (`a_proxy_407_on_a_rekor_request_is_an_authentication_failure`)
  covers behaviour. The new test asserts the wrapper's result for a 407, so it can also fail on
  behaviour once it compiles; the step writes the wrapper first as a stub that maps every failure
  to `TransparencyLogUnreachable` and sees that assertion fail. The first step is a doc line, so its red check is a grep for the added sentence
  (empty before, one line after). The wrapper test builds its 407 request builder inside the test
  module; a shared helper in `sign/error.rs` is used only if the duplication passes four lines,
  and then `error.rs` joins the step's files (the plan lists it for that case).
- **CLI-PH.** O17 settles the form. The brief's optional doc sentence at `cli.rs:116` is taken.
  The red test moves from the inline module of `cli.rs` to `crates/ocx_schema/tests/cli_fields.rs`
  (`a_user_chosen_config_key_segment_is_spelled_with_braces`, reading `schema_for("cli")`); the
  key test inside `cli.rs` keeps its place and only gains the brace-to-heading mapping.
- **G-SURFACE Step 1.** Its red test moves to `crates/ocx_schema/tests/cli_fields.rs` as well
  (`a_flag_in_a_window_names_the_release_that_opened_it`, reading the `login --verify` row of
  `schema_for("cli")`), so the plan's evidence block names a test file and not an inline module.

### 6. Rules every brief now inherits

- A cargo test command has one filter before `--`; several filters go after it.
- A step that edits Python under `test/` or `scripts/` runs `uv run ruff check` on the files it
  edits.
- A step restores every generated file it regenerated to run its test
  (`git checkout -- <path>`; it deletes an untracked golden).
- A reference to another phase 3 package in a brief ("D7", "G-CASES", "SWEEP") is out of scope here.

### 7. The three packages added by the owner rulings

- **Where the briefs of BOUNDS, HELP and TRUST-WARN differ from the plan.** Where a brief proposes
  a pipeline of its own or a different step order, this section wins.
- **BOUNDS.** Four steps, SF.4 to SF.7. Step 2 loses its `bundle.rs` item: it is GT.5, an inline
  test `a_bundle_metadata_version_states_its_bounds`, because GT owns the file. Step 4 loses its
  `config.rs` item: it is TW.4, because TW owns the file. The tests of SF.5 and SF.7 skip the
  `BundleMetadataVersion` node and the project `from` node; INT-3 proves them with the schema lint.
  The brief follows O30 (255 on the exit code and bundle metadata version), which costs two `B06`
  ledger rows although R29 says a bound costs no row; the plan states the cost and keeps O30.
- **HELP.** Four steps, SF.8 to SF.11, inside the SF chain (section 1). Its brief says "HELP runs
  after SF"; here it runs after SF.7 in the same chain. Its step 1 relies on SF.1 (brace spelling)
  and its counting on SF.3 (the exporter). The brief's Step 4 (three hand-written pages) is SF.11:
  DW's sweeps do not touch those pages. `package test --script` takes `PATH` (O33), so the open
  question of the brief is answered. The brief asks that the line of the contract ADR that lists
  `[env: ...]` tags as 0.7.x work be removed: SF.13 does it for the decision record, INT-3 for the
  parent plan (R30).
- **TRUST-WARN.** Pipeline TW. The brief's Steps 1 to 3 are TW.1 to TW.3. Its Step 4 is DW.5 and
  its test is built on the table of required sentences of `test_stale_report_spellings.py`, with
  a negative control. `crates/ocx_project/Cargo.toml` lists `ocx_config` (line 18) and `ocx_util`
  (line 27) among its dependencies, so TW.2 needs no manifest edit. The brief's open question
  about the generated intro of `reference/project-file.md` (`crates/ocx_schema/src/docs/render.rs`,
  which says every unknown `ocx.toml` key exits 78) is answered: TW.1 corrects the intro, with a
  test in `crates/ocx_schema/tests/docs.rs`, and corrects the decision record `adr_trust_policy.md`
  beside it, because a false statement is rewritten at its site; INT-3 regenerates the page. The O34
  clause (debug level on the quiet commands) is tested by one acceptance case in TW.3. The limit of O26 holds: the user and system
  `config.toml` files do not warn, (O26); the managed fleet payload and a key under `claims` stay silent as well.
- **Wording the lints read.** The new sections hold large numbers written out (for example
  9007199254740991); `hex lint` accepts them.

## CLI-PH: One placeholder form in cli.json: braces in config_key

### Facts
- Four rows of `CONFIG_KEYS` spell the user-chosen segment with angle brackets: `crates/ocx_cli/src/app/config_keys.rs:23-26` (`--rekor-upload`, `--no-rekor-upload`, `--rekor-url`, `--sigstore-trusted-root`). They are the only rows with a placeholder; the other 13 rows are plain dotted keys.
- The table is read in one place: `crates/ocx_schema/src/cli.rs:261` (`Sources::ocx()`), consumed at `crates/ocx_schema/src/cli.rs:416-423`, which copies the key string unchanged into `ArgSpec.config_key` (`crates/ocx_schema/src/cli.rs:118`). No code rewrites the string, so changing the table changes the document.
- The released variable rows already use braces: `OCX_AUTH_{REGISTRY}_TYPE` at `crates/ocx_schema/tests/golden/cli.json:17913` (also `_USER` 17930, `_TOKEN` 17941) and in the 0.6.8 baseline `crates/ocx_schema/contract/baseline/cli.json:14835`. The baseline has no `config_key` field, so the rename is not observable by a released consumer and needs no ledger row.
- Golden `crates/ocx_schema/tests/golden/cli.json` holds 22 `config_key` values with `<name>` (3 distinct keys: `rekor_upload`, `rekor_url`, `trusted_root`; e.g. lines 1967, 2172, 10589). A script over the committed golden confirms all 22 have no `env` and no other row holds `<` in a `config_key`. All 22 turn into the brace form; the golden is regenerated at integration.
- The only test that resolves a key against the config reference is `every_config_key_names_a_documented_key_and_a_live_flag` at `crates/ocx_schema/src/cli.rs:2085-2127`. Line 2092-2095 does `keys.iter().any(|entry| entry.key == *key)`. The reference model gets `<name>` from `crates/ocx_schema/src/docs/read.rs:366` and `:370` (map keys are pushed as `<name>`). That is why the test must map the brace form back to the heading form; the docs reader itself stays unchanged (O17: the website reference keeps its `<name>` headings).
- `a_flag_name_shared_by_two_commands_...` (`crates/ocx_schema/src/cli.rs:2130`) and `crates/ocx_schema/tests/cli_fields.rs:75-135` assert only plain keys (`patches.registry`, `blobs.dirs`, `shell.modify_path`, `records.dir`); they need no change.
- `crates/ocx_cli/src/app/config_keys.rs:34-44` (`each_flag_is_spelled_long_and_listed_once`) only requires a dot in the key; it passes with braces.
- The field doc is `/// The dotted config key this flag also sets.` (`crates/ocx_schema/src/cli.rs:116`), copied into the schema golden `crates/ocx_schema/tests/golden/cli-schema.json:374-375`. It does not name the placeholder form.
- Readers checked and not affected: the SDK generator (`grep config_key crates/ocx_sdkgen/src` is empty; the SDK golden holds no `config_key`), the docs generator (`crates/ocx_schema/src/docs/render.rs` reads only `model.config_keys` from the config schema, not the cli.json field), the website (`grep config_key website/src` is empty; the command-line reference pages hold no `rekor_upload`), `test/` acceptance and lint (no `config_key`), the compat gate (new field, absent from the baseline).
- Lint script reader: `.claude/skills/cli-json-reference/checks/surface_lint.py:844` derives an env name from `config_key` only for a flag that has `env` (SEAM-01), and `:917` checks help text for `[config: <key>]` (SEAM-16). No OCX flag with a templated key has `env`, and `crates/*/src` has no `[config:` help text, so neither rule changes outcome. Not run (G-LANE owns the counts).
- Open plan sentence to rewrite: O15 at `.claude/artifacts/plan_interface_freeze_p2.md:211` says the document "holds two placeholder forms; phase 3 settles one form before the tag".

### Step 1: Spell a user-chosen config key segment with braces
- Files: `crates/ocx_cli/src/app/config_keys.rs`, `crates/ocx_schema/src/cli.rs`, `.claude/artifacts/plan_interface_freeze_p2.md`
- Red first: `crates/ocx_schema/src/cli.rs` test `a_user_chosen_config_key_segment_is_spelled_with_braces`: over every arg of the export, no `config_key` contains `<` or `>`, and `--rekor-url` on `package sign` has `config_key == Some("sigstore.{name}.rekor_url")`; red today because `config_keys.rs:25` holds `sigstore.<name>.rekor_url`.
- Change:
  1. `crates/ocx_cli/src/app/config_keys.rs:23-26`: replace `<name>` with `{name}` in the four rows. Add one doc line above the table (line 8-9 block) saying a user-chosen segment is written `{name}`, as the variable rows of `cli.json` write `{REGISTRY}`, and that the website reference headings write `<name>`.
  2. `crates/ocx_schema/src/cli.rs:2092-2095` (the key test): compare against `key.replace('{', "<").replace('}', ">")`, with a short why-comment (the reference headings write `<name>`; the document writes braces). Keep the message naming the mapped key.
  3. `crates/ocx_schema/src/cli.rs` same test module: add the red test above. Optional one-line extension of the field doc at `:116` to "A user-chosen segment is written in braces." (changes `cli-schema.json`; D3 may reword the same line, so propose D3 owns the final wording and skip it here if D3 lands first).
  4. `.claude/artifacts/plan_interface_freeze_p2.md:211` (O15): rewrite to state the settled rule: `cli.json` spells a user-chosen segment with braces in every field (`sigstore.{name}.rekor_upload`, `OCX_AUTH_{REGISTRY}_TYPE`); the website reference keeps `<name>`; decision O17 of phase 3.
  5. Do not commit regenerated goldens. Regenerate `crates/ocx_schema/tests/golden/cli.json` only locally to run `crates/ocx_schema/tests/golden*` checks, then restore it.
- Test: `cargo test -p ocx_schema --lib config_key`
- Commit subject: `chore(cli): spell a user-chosen config key segment with braces in cli.json`

### Already done in earlier phases
- `config_key` itself, the 17-row `CONFIG_KEYS` table, and the key test exist from phase 2 (`crates/ocx_cli/src/app/config_keys.rs:9-27`, `crates/ocx_schema/src/cli.rs:2085`). Nothing else on the package list is done; the placeholder form is the only open item.

### Outside the file set
- `crates/ocx_schema/tests/golden/cli.json` (22 values) and `crates/ocx_schema/tests/golden/cli-schema.json` (only if the field doc changes): generated, regenerated once at integration.
- `crates/ocx_schema/contract/ledger.toml` and `crates/ocx_schema/contract/baseline/cli.json`: no change; `config_key` is new in 0.7.0, so no ledger row.
- G-SURFACE: builds the surface file from the same export value, so it inherits the brace form; its byte test is created at integration after this step. No ordering dependency.
- D3: may reword the `config_key` field doc at `crates/ocx_schema/src/cli.rs:116`; whoever lands second rebases that one line.
- `website/src/content/docs/reference/configuration.md` keeps `<name>` headings (O17); no edit.

### Reversed decisions
- Site `.claude/artifacts/plan_interface_freeze_p2.md:211` (O15), plus the head commit subject of 278b43c22 which records the two forms. Old: `config_key` uses the config reference's `<name>`, so the document holds two placeholder forms. New: braces everywhere in `cli.json`, per O17. No test or help text pins `<name>` in `config_key` other than the key test mapping in step 1.

### Risks
- Not established: the exact diff of the regenerated golden (not run here; a worker regenerates it). Expected: 22 value changes only.
- Not established: whether a Bazel run of `ocx_schema_test` and `ocx_cli_test` is needed; no new test target is added, so `crates/TEST_TARGET_MAP.toml` rows (`:83`, `:236`) should stay unchanged but a new test function may move the counted floors; check `crates/NEXTEST_FLOOR` rules at integration.
- If D3 or G-SURFACE hold a literal `<name>` assertion for `config_key`, they conflict; none was found in the package inputs.
## G-SURFACE: surface.json exporter from the Cli model

### Facts
- Head is 278b43c22. None of `crates/ocx_schema/src/surface.rs` or `crates/ocx_schema/tests/golden/surface.json` exists. The other three listed files exist: `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/golden_schemas.rs`.
- Kind registry: `schema_for` in `crates/ocx_schema/src/lib.rs:94-158` (golden-only arms `cli`, `cli-schema`, `index` at lines 146-153). Its doc comment at lines 89-93 lists the kinds. The unknown-kind message with "Golden only: cli, cli-schema, index" is `crates/ocx_schema/src/main.rs:23`.
- Golden pins: one macro row per kind in `crates/ocx_schema/tests/golden_schemas.rs:82-100`. `assert_matches_golden` appends `\n` to `schema_for` output (lines 33-37).
- The value `cli.json` serializes is `export(ocx_command(), &Sources::ocx())` (`crates/ocx_schema/src/cli.rs:272-275`). `export`, `Sources`, `Cli` and every spec struct are `pub` (cli.rs:34-232, 295). So `surface` needs no edit in cli.rs.
- cli.json fields phase 2 added are all present: `value_name` (cli.rs:80), `aliases` (56), command and arg `stability` (54, 95), `deprecated` (58, 99), `config_key` (118), top-level `removed` (36-37). The golden has 88 commands (77 leaves), 506 args, 154 env rows (57 public, 93 foreign, 4 plumbing), 2 `retired` rows (both status `removed`), 12 `removed` rows.
- Target schema: `.claude/skills/cli-json-reference/checks/surface.schema.json`. Its facts that shape the mapping:
  - `stability` allows only `stable` and `experimental` (lines 143-150 of the schema's `$defs`); `internal` is absent. cli.json has 4 internal commands (`launcher`, `launcher exec`, `launcher shim`, `shell state`, the last two with `hidden: false`) and 8 internal args.
  - `output_mode` is ONE enum per command: `report`, `report_then_fail`, `empty`, `passthrough`, `stream`. cli.json holds a list and uses two names the enum lacks: `shell_stream` (3 leaves) and `raw_document` (1 leaf, with `report` and `empty`). Of 77 leaves, 38 hold more than one mode.
  - `value_type` has no `digest` (cli.json has none today), `position` is zero-based (cli.json is 1-based), `short` and `long` carry their dashes (cli.json holds a bare char and a bare name).
  - A `window` retirement row requires `since` and `removal`. cli.json's `Deprecation` (cli.rs:228-231) has `replacement` and `removal` only. The two windows (`login --verify`, `login --no-verify`) are the whole set.
  - `env_vars` rows hold only `name`, `flag`, `key`, `source`; `exit_codes` rows hold `code` and `name`.
  - `retirements.old` is "a command path, optionally followed by a flag". An env spelling does not fit, so the 2 `retired` rows have no home.
- Lint contract the document must meet (read from `.claude/skills/cli-json-reference/checks/surface_lint.py`): rule FAM-GATE-25 (line 1188) hits every field that is in `lost_fields` yet present, and every present field except `id`, `path`, `args`, `commands`, `help_probe`, `provenance` that lacks a `provenance` entry. So every command and arg object carries a `provenance` map with route `native` per field. `load_surface` validates the dump against the schema (`checks/_common.py:411`), so a schema miss exits 2 in G-LANE.
- Fields cli.json lacks that the surface schema names (go in `lost_fields`, never emitted): `exit_codes`, `negates`, `delimiter` (clap has `value_delimiter` on `update --group`, `crates/ocx_cli/src/command/update.rs:59`, so `delimiter` is a true gap), arg-level `aliases`. `tool_version` is also not emitted: the exporter is a pure function of `Cli`, and a version in the golden would redden the byte test at every version bump.
- cli.json fields with no surface home, dropped on purpose: `version`, `external_subcommands`, `groups`, `required_unless`, `stdin_secret`, `value_terminator`, per-choice `help`/`hidden`/`deprecated`, env `value`/`visibility`/`propagation`/`on_invalid`/`secret`/`accepts_reference`.
- Readers of the golden directory that a new file could disturb, all checked and none breaks: `crates/ocx_sdkgen/src/lib.rs:116-135` (`Documents::read_dir` reads four named files); `crates/ocx_schema/BUILD.bazel:27-34` (`golden` filegroup is `glob(["tests/golden/*.json"])`, so the file is covered); `test/lint/test_contract_baseline.py:37-38` (`UNCLASSED = {"cli", "cli-schema", "surface"}`, already names `surface`; its comment "added by a later package" is stale after this package); `crates/ocx_schema/contract/contract.toml:3` (does not list cli goldens, so surface needs no row); `taskfiles/contract.taskfile.yml:46-49` (rotation copies every golden, so the 0.7.0 rotation baselines `surface.json` with no edit).
- `schema_outputs.rs:627-628` lists only kinds that carry `$id`; surface has none (a data document like `cli`). `schema_outputs.rs:651-668` is the sibling check for `cli` (JSON, `schema_version` 1, no `$id`); a copy for `surface` is useful.
- Test targets: `cli_fields` already exists in `crates/TEST_TARGET_MAP.toml:216` and `crates/ocx_schema/BUILD.bazel`; a new integration file would need a new `rust_test` and map row, so put the tests in `cli_fields.rs`.

### Step 1: Record the window's opening release in cli.json (conditional on open question 1)
- Files: `crates/ocx_cli/src/command/deprecated.rs`, `crates/ocx_schema/src/cli.rs`
- Red first: `crates/ocx_schema/src/cli.rs` tests module, `a_flag_in_a_window_names_the_release_that_opened_it`: export a command carrying one `RenamedFlag` row (as the existing deprecation test does) and assert the serialized `deprecated` object has `"since": "0.7.0"`; red today because `Deprecation` has no `since` field (the assertion on the JSON text fails).
- Change: (1) `deprecated.rs:15-19`: add `pub const OPENED: Release` next to `REMOVAL`, value 0.7.0 (the ADR names `login --verify` as the 0.7.0 rename, `adr_interface_freeze.md:259`). (2) `cli.rs:228-231`: add `pub since: String` to `Deprecation`, fill it at `cli.rs:~482` from `deprecated::OPENED`. (3) Update the one comment that says the window renames flags only if it names fields.
- Test: `cargo test -p ocx_schema --lib cli::tests::a_flag_in_a_window_names_the_release_that_opened_it`
- Commit subject: `feat(cli)!: cli.json names the release that opened a flag deprecation window` (the `!` only if the owner counts a new field in `cli.json` as observable by a released consumer; additive, so `feat(cli):` is the default).

### Step 2: Export surface.json from the same Cli value
- Files: `crates/ocx_schema/src/surface.rs` (new), `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/src/main.rs`, `crates/ocx_schema/tests/cli_fields.rs`
- Red first: `crates/ocx_schema/tests/cli_fields.rs::the_surface_document_agrees_with_cli_json_command_for_command`: read `schema_for("surface")` with `.expect("`surface` is a known kind")` and cli.json; assert the surface command paths equal cli.json's and the arg ids match per command. Red today: `schema_for("surface")` returns `None`, so `expect` panics. Further red tests in the same file, each reading only built documents (no committed golden):
  - `the_surface_document_states_what_it_lost` : `extractor.lost_fields` equals `["delimiter","exit_codes","negates"]` plus arg `aliases` handling per open question 3, `extractor.kind == "clap"`, and no object holds a lost key.
  - `every_surface_field_has_a_provenance_entry`: for every command and arg, each key outside `id,path,args,commands,provenance` is a key of its `provenance`, with value `native` (the FAM-GATE-25 invariant).
  - `an_internal_command_or_flag_is_hidden_with_an_internal_retirement_row`: `launcher exec` and `login --auth-type` are `hidden: true`, carry no `stability`, and each has a `retirements` row with status `internal`; no surface node holds `stability: internal`.
  - `a_window_and_a_tombstone_become_retirement_rows`: `login --verify` is a `window` row with `new`, `since` and `removal`; `package push -c` is a `removed` row with `since` `0.7.0`; no `retirements` row names an env variable.
  - `a_value_maps_to_the_surface_grammar`: a `choice` arg gives `value_type: enum` with string `choices`; `short` reads `-o` style; `position` of the first operand is 0; a switch has no `value_name`; an optional-value arg (`num_args.min == 0` on a valued arg, 12 today) has `value_optional: true`.
  - `env_vars_hold_public_and_plumbing_rows_only`: no foreign or testing row, each row `source: native`, and a row backing a root flag names it in `flag`.
  - `the_surface_binary_output_is_json_without_an_id`: runs the kind through the binary, as `schema_outputs.rs:651` does for `cli`.
  - `an_unknown_kind_exits_1_and_the_message_lists_surface_among_the_golden_only_kinds`: runs the binary with a kind that does not exist, asserts exit 1 and that stderr names `surface` in the "Golden only" part of the message (`main.rs:23` lists `cli, cli-schema, index` today). This is the error case of scenario S-001. Red today because the message does not name `surface`. It lives in `cli_fields.rs` beside the binary-output test and uses the same way of running the binary.
- Change:
  1. `surface.rs`: `pub fn surface(cli: &Cli) -> serde_json::Value` (contract stub, `adr` design) and `pub fn surface_json() -> String` that calls `cli::export(cli::ocx_command(), &cli::Sources::ocx())` (the same call as `cli_json`, cli.rs:272) and pretty-prints. Doc comment states the mapping in the present tense and names `surface.schema.json` by file name only.
  2. Mapping, one rule per line in the module doc: `tool` is `ocx`; `extractor` is `{kind: clap, framework: clap, recovered_fields, lost_fields}` with `recovered_fields` listing exactly what is emitted; each command gives `path`, `aliases` (`{name}` objects), `hidden`, `summary`, `stability` (`experimental` only), `output_mode`, `args`, `commands`, `provenance`; `deprecated` on a command is never set (cli.rs:339 sets none). Each arg gives `id`, `long` and `short` with dashes, `value_name`, `value_type` (switch to `bool`, count, string, integer to `int`, path, choice to `enum`, identifier, platform; `digest` has no surface type and maps to `string`), `value_optional`, `repeatable`, `arity`, `required`, `default_values`, `choices` (values only), `env`, `config_key`, `hidden`, `global`, `deprecated` (true while a window row exists), `stability` (`experimental` never occurs on args today), `overrides`, `requirements` (from `requires`), `conflicts`, `equals_required` (from `require_equals`), `hyphen_values_allowed`, `passthrough` (from `last` or `trailing_var_arg`), `position` minus 1, `help`. Booleans that are false are omitted (the schema says absent means false when the field is in `recovered_fields`).
  3. `output_mode` rule: a single value is forced by the schema (see open question 2). `shell_stream` maps to `stream`, `raw_document` is ignored when a `report` is present, a command with no output row gets `empty` only if it is a leaf.
  4. Retirements: tombstones to `removed` rows (`old` is path plus spelling, `new` is the replacement; a flag replacement that starts with `-` is prefixed with the command path; prose such as `the <PACKAGE> positional` goes to `reason` with no `new`); deprecated args to `window` rows; internal commands and args to `internal` rows with `reason` `plumbing`. Env `retired` rows are not rows (no home in the schema).
  5. `lib.rs`: `pub mod surface;`, add `"surface" => Some(surface::surface_json())` beside `"cli"` (line 146), extend the doc comment at lines 89-93. `main.rs:23`: add `surface` to the "Golden only" list.
  6. Do NOT add `surface_document_matches_golden => "surface"` to `golden_schemas.rs` in this step: the row and `crates/ocx_schema/tests/golden/surface.json` land together at integration (a row without its golden is red). The step's own tests above need no committed file.
- Test: `cargo test -p ocx_schema --test cli_fields`
- Commit subject: `chore(schema): export the argument surface from the same command model as cli.json`

### Already done in earlier phases
- cli.json carries every field the surface mapping reads: `value_name`, `aliases`, `stability`, `deprecated`, `config_key`, `removed` (phase 2, `crates/ocx_schema/src/cli.rs:34-232`).
- `UNCLASSED` in `test/lint/test_contract_baseline.py:38` already names `surface`, and the rotation copies every golden (`taskfiles/contract.taskfile.yml:46-49`).
- Nothing else of this package (the exporter, kind, test, golden) exists.

### Outside the file set
- `crates/ocx_schema/tests/golden/surface.json` and the `surface_document_matches_golden` row in `golden_schemas.rs`: generated and added once at integration, after CLI-PH lands (its brace spelling of `config_key` flows into the golden). The Step 2 tests prove the generator without them.
- `crates/ocx_schema/tests/golden/cli.json` and `cli-schema.json`: change if Step 1 runs (a `since` field). Integration regenerates.
- `crates/ocx_schema/src/cli.rs`: shared with CLI-PH (test of `config_key`) and Step 1; propose one owner order: CLI-PH, then G-SURFACE Step 1. Edits touch different functions.
- `.claude/rules/subsystem-interface-contract.md` counterparts table: a row "a command, flag or env row, goldens `cli.json` and `surface.json`" belongs to D7 (P4), which reshapes that file.
- `test/lint/test_contract_baseline.py:37`: the comment "`surface` is added by a later package" turns stale; reword in the integration step or by G-LANE (a Python edit needs `uv run ruff check`).
- `crates/ocx_schema/contract/lane/vocabulary.toml` (an `ocx` `[[tool]]` row) and the lint wiring: G-LANE.

### Reversed decisions
- Design note "each output mode is kept per command" (design text for WP6): the surface schema holds one `output_mode` string per command (`surface.schema.json`, `command.output_mode`), so the modes cannot be kept. Rewritten at the site: the surface.rs module doc names the collapse rule (open question 2).
- Design note "Internal stability maps to hidden plus a retirements row with status internal": kept as written; no reversal.

### Risks
- A `window` row cannot be valid without `since`; without Step 1 the exporter must invent a value. Not established: whether the owner wants a field added to cli.json for this.
- Collapsing 38 multi-mode leaves into one `output_mode` can hide a `report` leaf from FAM-GATE-08 (`checks/json_sample_lint.py:136` reads only `report`, `report_then_fail`, `stream`). Not established which collapse rule the lane's later case table (G-CASES, P4) needs.
- Provenance on every field makes the golden large (about 506 args times about 20 fields). Size not measured.
- The surface is only as complete as cli.json: `delimiter`, `negates`, `exit_codes` and arg aliases are lost, so the rules that read them print "did not run" in G-LANE. No tool_version means ARGS-EVO-09 and 10 also print "did not run" (not verified by running the lint).
- Whether `serde_json` has `preserve_order` here is not established; the byte test is deterministic either way, but key order in the golden depends on it.
- `config_key` values are `sigstore.<name>...` today and become `{name}` forms with CLI-PH. Not established whether a surface lint rule reads the key path as a regex.
- Added tests raise the `ocx_schema` test count; `crates/NEXTEST_FLOOR` and the `TEST_TARGET_MAP.toml` row for `cli_fields` may need a bump (phase 2 left them lagging). Not established.

Open questions (answered by the plan: 1 by O18, 2 by O19, 3 by O20; see "Orchestrator corrections"):
1. Where does `since` of a window row come from: a new `since` field in cli.json (Step 1, recommended: still a pure function of `Cli`), or a constant inside surface.rs.
2. The `output_mode` collapse for a multi-mode command. Recommended order: `report_then_fail` over `report` over `stream` over `passthrough` over `empty`, so any command that can print a JSON document stays visible to FAM-GATE-08.
3. Arg-level `aliases`: cli.json has none, so list `aliases` as lost (it is a command field today). Recommended: recover it for commands only and say so in `recovered_fields`; the schema's `field_name` has one `aliases` entry for both.
## BOUNDS: schema text and the compatibility gate

Commit 278b43c22. Rulings R29 and O30, plus the Fix rows of the schema lint table. Nothing was built or run with cargo; every
Rust claim below comes from reading the source. The lint numbers come from a real run of the shipped lint on scratch copies.

### Facts

**What the lint run shows.** The lint (`python3 -B -I .claude/skills/cli-json-reference/checks/schema_lint.py`) reports 178
findings today. I applied the intended passes to scratch copies of every golden with a small script (kept outside the tree) and
ran the same lint with a scratch `contract.toml`. Result: 178 falls to 88. Exactly 90 findings go: JDOC-NAME-18 70 to 0,
JSCH-11 4 to 0, JDOC-NAME-13 2 to 0, JDOC-EVO-02 1 to 0, JSCH-14 8 to 0, FAM-VOC-20 9 to 4 (the four left are the config keys
`toolchain_dir` and `cache_dir`, a lane row). No finding appears that was not there before. The scratch script cannot tell a
`u32` from a `u64` once the format is gone, so it checks presence of a bound; step 2's test pins the per-type values.

**Correction to the NUM notes.** The lint wants both a `minimum >= -2^53+1` and a `maximum <= 2^53-1` (lines 984-1003 of
`schema_lint.py`). A hand-built node with only `maximum: 255` stayed flagged on scratch (3 findings: `ExitCode` in errors,
`BundleMetadataVersion` in reports and vendor-manifest). So those nodes get `minimum: 0` and `maximum: 255`.

**Generator sites** (`crates/ocx_schema/src/`):
- `reports.rs:195` `uint_to_minimum` strips `format: uint*` and sets `minimum: 0`; it never writes a maximum. Call sites: `reports.rs:157`
  (in `publish`), `reports.rs:278` (in `normalize`, the execution record) and `lib.rs:228` (the Toml post-pass).
- `lib.rs:100-103` (metadata) and `lib.rs:148-152` (index) are `Shape::Deserialized`: no post-pass at all. They keep `format: uint8`,
  `uint32` and `uint64` (the four JSCH-11 findings) and have no bound.
- `errors.rs:71` `exit_code_def` is hand-built and unbounded (the value is written as `code as u8`). `errors.rs:34` takes the
  `schema_version` node from schemars with no `const`.
- `crates/ocx_package/src/metadata/bundle.rs:23` hand-writes `BundleMetadataVersion` (`oneOf` of one const, repr u8);
  `reports.rs:207` `open_enum` turns it into `x-ocx-enum`, which the lint does not read as an enum.
- `document.rs` needs no edit: patch-v2 `/properties/api` (u32, minimum 1) is covered by the generic pass.
- Name-based format code exists only in the Toml pass (`lib.rs:229-237`, `url` and `_url` get `format: uri`). Reports have none.
- `open_union` (`reports.rs:240-263`) builds the catch-all arm; its `type` property has no description.
- The reports root is built in `reports_schema` (`reports.rs:122-131`): no `title`, no `description`.

**Where the 70 integer findings sit.** 24 nodes exist in the v0.6.8 baseline reports; `ExitCode` and the errors `schema_version`
exist in the baseline errors; the rest are new in 0.7.0 or have no baseline (index, patch-v2, vendor-manifest). The execution
record is skipped by the lint (`borrowed`), but the generic pass still gives its two `pid` nodes a maximum (see Shared files).

**The gate today** (`crates/ocx_sdkgen/src/compat.rs`). `constraint` (138-147) reads a `uint*` format as `minimum: 0` and nothing
else. An added `maximum` or `format` on a node present in both documents is B06 (`node`, line 297-301). The top-level
`schema_version` of a document is skipped (line 369), and `errors_schema_version` (1235) reads a `const` the v0.6.8 baseline
does not have, so a new `const` there raises no finding and no version check.

**Schema subset.** `crates/ocx_sdkgen/src/subset.rs:11-39` `ALLOWLIST` already holds `title`, `description`, `const`, `format`,
`minimum` and `maximum`. Nothing must change there. Lint rule L12 (`lint.rs:640-648`) reserves only `format: date-time` for the
`Timestamp` def; `date-time` goes only on the index and the lock, which the Rust lint does not read (input class, rule L06 only),
and every `_at` string in reports is a `$ref`. `format: uri` is free.

**SDK generator.** `ir.rs` and `rust.rs` read descriptions of defs, fields, variants and enum entries, plus `type`, `const`,
`properties`, `oneOf`; they never read `format`, `minimum`, `maximum` or root keys. A tag property's description is dropped by
`fields.retain(|field| field.name != "type")` (`ir.rs:476`). So the SDK golden (`crates/ocx_sdkgen/tests/golden/rust/`) should
not move; not established by a run. `subset::is_unknown_arm` (`subset.rs:111`) tolerates a description on the tag.

**Docs generator** (`crates/ocx_schema/src/docs/read.rs`) reads arm descriptions and `const`, not tag descriptions, `format`,
`minimum` or `maximum`: no generated reference page moves from this package (read, not run).

**Tests that pin today's output** (must change in the step named):
- `reports.rs:515` `uint_formats_become_a_zero_minimum`: pins the old function name and output (step 2).
- `reports.rs:728` `a_union_tagged_by_type_gains_one_unknown_arm_and_a_kind_union_does_not`: pins the exact catch-all arm at
  `arms[2]` and `wrapped.get(1)`; both gain a description on `properties.type` (step 4).
- `lib.rs:790` `published_kinds_hold_no_uint_format`: lists reports, errors, vendor-manifest, execution-record only; stays green;
  step 2's new test covers index and metadata, so leave it alone.
- `compat.rs:1314` `uint_format_and_minimum_zero_read_equal` and the helper `constraints_differ` (1305-1311): the helper calls
  `constraint` with one map; the new two-map signature changes it (step 1). The `uint32` row there still holds as written.
- `crates/ocx_schema/tests/golden_schemas.rs` and `crates/ocx_sdkgen/tests/compat_gate.rs` live-golden cases go red until
  integration regenerates; they belong to no step.

### Step 1: the gate reads a type-bound maximum as no change

**Files:** `crates/ocx_sdkgen/src/compat.rs`; new corpus cases `crates/ocx_sdkgen/tests/compat_corpus/type_bound_maximum_is_silent/`
and `crates/ocx_sdkgen/tests/compat_corpus/b06_maximum_tighter_than_type_bound/` (each `base.json`, `current.json`, `expect.json`).

**Red first:** a new unit test `a_type_bound_maximum_reads_as_no_change` in the `tests` module of `compat.rs` (the function under
test is private). It asserts `!constraints_differ(base, current)` for four pairs: `{"format":"uint32","minimum":0}` against
`{"minimum":0,"maximum":4294967295}`; `uint64` and `uint` against `{"minimum":0,"maximum":9007199254740991}`; and
`{"type":"integer"}` against `{"type":"integer","maximum":9007199254740991}`. Red today: `constraint` returns `None` for the
baseline maximum and `Some(...)` for the new one, so `constraints_differ` is true. Its pair test
`a_tighter_maximum_is_still_b06` asserts `constraints_differ` for `uint32` against maximum 255, `uint64` against maximum 4294967295
(the 32-bit limit is a type bound only beside a `uint32` baseline), `{}` against maximum 255, and maximum 255 against maximum
9007199254740991 (both sides state one); it is green today and must stay green.

**Change:**
1. `compat.rs:138` change `constraint(map, key)` to `constraint(map, other, key)`; `other` is the node on the other side. In the
   `"maximum"` arm return `None` when `map` states a maximum, `other` states none, and the value is `9007199254740991`, or is
   `4294967295` while `other`'s `format` is `uint32`; otherwise `map.get("maximum").cloned()`. Keep the `format` and `minimum`
   arms as they are. Rewrite the doc comment (lines 136-137) to say a maximum equal to the type's own bound is no constraint.
2. `compat.rs:299` pass both maps: `constraint(old_map, new_map, key) != constraint(new_map, old_map, key)`.
3. `compat.rs:1305-1311` update `constraints_differ` the same way and add the two unit tests above.
4. Corpus: copy `b06_uint_format_to_minimum` twice. In the first, change the `ByteSize` node of `current.json` to
   `{"type":"integer","minimum":0,"maximum":9007199254740991}`; `expect.json` is `kind: reports`, `verdict: non_break`, `findings: []`.
   In the second, give it `"maximum": 4294967295`; `expect.json` is `break` with one finding, code `B06`, pointer `/$defs/ByteSize`,
   subjects `["PushReport"]` (confirm the subject by running; only the push root reaches `ByteSize`).
   `compat_gate.rs:136` floors the case count at 61 (78 exist); `test/lint/test_compat_corpus.py` needs no registration.

**Test:** `cargo test -p ocx_sdkgen --lib maximum`. Also run once: `cargo test -p ocx_sdkgen --test compat_gate every_corpus_case`
and `cd test && uv run pytest lint/test_compat_corpus.py`.

**Commit subject:** `chore(contract): the compat gate reads a maximum equal to the type's own bound as no change`

### Step 2: integer bounds and the errors version constant

**Files:** `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/errors.rs`, `crates/ocx_schema/src/lib.rs`,
`crates/ocx_package/src/metadata/bundle.rs`, `crates/ocx_schema/tests/schema_outputs.rs`.

**Red first:** `published_bounds_every_integer_is_bounded` in `schema_outputs.rs`. For the kinds reports, errors, vendor-manifest,
index, metadata, patch-v2 and execution-record it walks `schema_for(kind)` and asserts that no `format` starts with `uint`, and
that every node of type integer without `const` or `enum` carries `minimum` and a `maximum <= 9007199254740991`. Plus
`published_bounds_hold_the_type_limit`: reports `/$defs/ContractVersions/properties/errors` maximum 4294967295,
`/$defs/AnnounceReport/properties/pull_request_number` 9007199254740991, errors `/$defs/ExitCode` minimum 0 and maximum 255,
`/$defs/BundleMetadataVersion` maximum 255, and errors `/properties/schema_version/const` equal to 2. Red today: the first node has
no `maximum` (`reports.rs:195` never writes one), and index still holds `format: uint64`.

**Change:**
1. `reports.rs:195` rename `uint_to_minimum` to `uint_to_bounds` and delete the old name (internal code, no alias). Before it removes the
   format, `uint32` gets `maximum` 4294967295 and `uint64` and `uint` get 9007199254740991 through `entry(...).or_insert(...)`;
   `uint8` and `uint16` already carry schemars' own maximum. Update the three call sites (`reports.rs:157`, `:278`, `lib.rs:228`).
2. `reports.rs:515` rewrite the unit test: `uint32` gives `{minimum 0, maximum 4294967295}`, `uint64` gives 9007199254740991, an
   existing maximum is kept, `int32` is untouched.
3. `reports.rs` add `pub(crate) fn finish_nodes(node: &mut Value)`, a recursive walk that calls `uint_to_bounds` on every object
   (the same recursion shape as `normalize`, `reports.rs:270`). `lib.rs:~214` in `generate_schema` call it for `Shape::Deserialized`.
   That closes index and metadata (JSCH-11) and gives `name_segments` its 4294967295 so the lint's 32-bit skip is not lost.
4. `errors.rs:71` `exit_code_def` gains `"minimum": 0, "maximum": 255`. After `publish`, `errors_schema` inserts
   `const: errors_version!()` at `/properties/schema_version` (the macro is already used for `ERRORS_ID`). Do not call the private
   `pin_const` in `lib.rs`.
5. `bundle.rs:23-27` the `json_schema!` body gains `"minimum": 0, "maximum": 255`; `open_enum` keeps sibling keys, so reports
   and vendor-manifest get the bound and the metadata golden gets it beside its `oneOf`.

**Test:** `cargo test -p ocx_schema --test schema_outputs published_bounds`. Also run the unit tests: `cargo test -p ocx_schema --lib uint`.

**Commit subject:** `feat(schema): integer fields state their lower and upper bound in the published schemas`

### Step 3: `format: uri` and `format: date-time`

**Files:** `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_schema/tests/schema_outputs.rs`.

**Red first:** `published_formats_url_and_timestamp_keys_state_their_format` in `schema_outputs.rs`: reports
`/$defs/CiInfo/properties/run_url`, `AnnounceReport` and `ClaimReport` `pull_request_url`, and `PruneIndexReport` `url` carry
`format: uri`; index `/$defs/CatalogDocument/properties/expires_at` and project-lock `/$defs/LockMetadata/properties/generated_at`
carry `format: date-time`; and a scan asserts these are the only string properties of reports, index and project-lock whose name is
`url`, ends `_url` or ends `_at` and that carry a format without a `$ref`, so the name rule cannot spread unseen. Red today: none of
the six reports nodes has a format.

**Change:**
1. `reports.rs` add `fn state_string_formats(map)`: for each property whose schema is a string (`type` is `string` or a list
   holding `string`), has no `$ref` and no `format`, set `format: uri` when the name is `url` or ends `_url`, `date-time` when it
   ends `_at`.
2. Call it from `publish` (reports, errors, vendor-manifest), `finish_nodes` (index, metadata) and the Toml pass. In `lib.rs:229-237`
   delete the inline `is_url` block and call the shared function instead. The index `expires_at` is `["string","null"]` and is
   covered by the list form; no `#[schemars(extend)]` on `ocx_index` is needed (`with` plus `extend` was never run).

**Test:** `cargo test -p ocx_schema --test schema_outputs published_formats`

**Commit subject:** `feat(schema): URL keys state format uri and timestamp keys state format date-time`

### Step 4: descriptions for union tags, index fields, the project `from` node and the reports root

**Files:** `crates/ocx_schema/src/reports.rs`, `crates/ocx_schema/src/lib.rs`, `crates/ocx_index/src/wire.rs`,
`crates/ocx_project/src/config.rs`, `crates/ocx_schema/tests/schema_outputs.rs`.

**Red first:** `published_descriptions_name_every_union_tag_and_root` in `schema_outputs.rs`: for config, config-v2, project,
metadata, index, reports, vendor-manifest it asserts every node `properties.type` or `properties.kind` that is a string `const`
or the `not.enum` of an unknown arm has a non-empty description; that the seven index nodes and the project `from` node have one;
and that the reports root has `title` and `description`. Red today: 98 of these nodes have none (the lint's 8 JSCH-14 findings).

**Change:**
1. `reports.rs` add `fn describe_union_tags(map)`: for each arm of `oneOf` whose `properties.<k>` is a string `const`, listed in the
   arm's `required` and without a description, set `"Names the variant of this object."` (wording is a draft; INT-3 proves it against the glossary, see "Glossary check for the new descriptions" below). Call it where `uint_to_bounds` is called and from `finish_nodes`. The generic rule also reaches the project
   `from` node, but item 4 gives that node its own text first, and the pass skips a node that has one.
2. `open_union` (`reports.rs:240-263`) writes the same description into the catch-all arm's `type` property.
3. `reports_schema` (`reports.rs:122-131`) inserts a root `title` and `description` beside `type` and `required`.
4. `wire.rs:53-57, 74-, 132-138, 146-150`: add `///` lines to `IndexFormatConfig.format_version`, `CatalogDocument.format_version`,
   `CatalogDocument.packages`, `IndexRoot.deprecated_message`, `IndexRoot.superseded_by`, `YankMarker.reason`, `YankMarker.at`.
   `config.rs:68-80`: a `description` on `"from"` in `group_tools_schema`. Texts state the user contract only (code-docs row 10).
5. `reports.rs:728` update the two exact arm literals to include the description.

**Test:** `cargo test -p ocx_schema --test schema_outputs published_descriptions`

**Commit subject:** `docs(schema): describe every union tag, the index fields and the report root`

### Glossary check for the new descriptions

SF.7 writes about 98 new description strings, and `website/tests/schema-terms.test.mjs` (GT.1) is not in its worktree. A Rust
test that reads `website/src/data/glossary.json` was considered and rejected. The file is a list of rows with the fields `id`,
`term`, `variants`, `definition`, `learnMore`, `category`, `avoid`, `except` and `excludePages`. The avoid-form match belongs to the
`matcher` of the website theme (word boundaries, case, `except`, masked code spans), so a Rust copy would be a second matcher that
drifts. The reading is also unsound for the crate under Bazel: the `schema_outputs` target declares `data` of `src/**` and
`tests/**` only (`crates/ocx_schema/BUILD.bazel`), the one test that reads the website tree, `docs.rs:346` through
`CARGO_MANIFEST_DIR`, has the extra data label `//website:docs_content` on its own target, and that build file is no pipeline's
(INT-3 owns build files). So the step writes its strings in the glossary terms by reading the rows, and INT-3 runs
`task website:test` over the regenerated goldens; a hit is fixed at its source.

### Shared files

- `crates/ocx_schema/src/lib.rs` (SF owns it). This package edits two hunks in `generate_schema` and `toml_post_pass` (steps 2 to 4),
  not the kind list or the export code. Proposal: this package runs after SF's last `lib.rs` step.
- `crates/ocx_schema/src/main.rs`: not touched.
- `crates/ocx_package/src/metadata/bundle.rs` (GT edits doc comments). This package edits only the `json_schema!` body at line 23.
  Proposal: this package runs after GT's `bundle.rs` step.
- No other file here is owned by a pipeline: `reports.rs`, `errors.rs`, `compat.rs`, `schema_outputs.rs`, `wire.rs`, `project/config.rs` and
  the corpus directories are free. XC owns `crates/ocx_project/src/resolve.rs`, not `config.rs`; no edit reaches it.

### Outside the file set

- Generated, regenerated once at integration (no step commits them): `crates/ocx_schema/tests/golden/{reports,errors,vendor-manifest,
  execution-record,index,metadata,patch-v2,config,config-v2,project,project-lock}.json` (config and project move only by the tag
  and `from` descriptions; `execution-record` also gains `pid` maximum 4294967295, assuming `pid: u32`, which the Rust source shows
  at `execution_record.rs:193`), `crates/ocx_schema/contract/ledger.toml`, `crates/TEST_TARGET_MAP.toml` (case counts of
  `schema_outputs` and `ocx_sdkgen_test`), `test/LINT_FLOOR` if a count moves. The SDK golden is expected not to move.
- Ledger rows integration pastes, `reports` unless stated (the gate prints the exact stanza and pointers):
  about 51 `doc` rows for the tag nodes `/$defs/<Union>/oneOf/<n>/properties/type` (65 baselined tag nodes minus 14 catch-all
  arms, which the gate never compares); 4 `B06` rows for `format: uri` (`CiInfo.run_url`, `AnnounceReport.pull_request_url`,
  `ClaimReport.pull_request_url`, `PruneIndexReport.url`, the first two pointers on the `Root` wrapper where one root reaches
  the payload); 1 `B06` row `/$defs/BundleMetadataVersion` (roots Installs, InspectReport); in `errors` one `B06` row, subjects
  `["*"]`, pointer `/$defs/ExitCode`. The 23 other baselined integer nodes need no row under the step 1 rule.
- Versions: no root moves. Every root those rows list (About, VersionData, VerboseVersionData, AnnounceReport, ClaimReport,
  PackagePrune, Installs, InspectReport) is already at baseline+1 with other non-doc rows; the errors `$id` stays at 2; `ScriptRunReport`
  stays at 1 because its `duration_ms`, `line` and `column` nodes are `uint64` and `uint` and read as no change. No root can reach
  baseline+2.
- Decision record: R29, O30 and the gate rule belong in `.claude/artifacts/adr_interface_freeze.md` (SF's file) as a pin marked
  `proposed`; not edited here.

### Risks

- Cargo was not run. The two-sided gate rule, the corpus subjects and every Rust edit are read, not executed.
- The conformance hook (`test/src/conformance.py:129`) validates real output with `jsonschema[format-nongpl]`, which checks
  `uri` and `date-time`. The values of `run_url`, `pull_request_url` and the prune `url` (`redacted_base_url`,
  `crates/ocx_package/src/prune.rs:517`) are not established as valid URIs for every input; an acceptance run decides.
- Name-based format rules (`url`, `_url`, `_at`) can hit a future property by accident; the step 3 scan test is the guard.
- The metadata schema is published at `ocx.sh/schemas/metadata/v1.json`: it loses `format: uint8` and gains bounds on
  `BundleMetadataVersion`. A validator that threw on the old format stops throwing; nothing that validated stops.
- The new descriptions must pass the `schema-terms` test of GT.1, which does not exist in the SF worktree: SF.7 runs no glossary check and INT-3 proves the words with `task website:test` over the regenerated goldens (wording is a draft).
- Tag text on the catch-all arm and 51 baselined tag nodes means 51 `doc` rows; the count depends on the merge of `Root` mirrors
  and is the gate's to state.

### Open questions

- O30 sets 255 for `ExitCode` and `BundleMetadataVersion`, but R29 says no ledger row comes from a bound. 255 is a real narrowing of
  a node with no baseline bound, so it costs two `B06` rows (errors `ExitCode`, reports `BundleMetadataVersion`) and no version
  move. Using 9007199254740991 on those two would cost zero rows. This brief follows O30; the owner may prefer zero rows.

## HELP: help-text lint findings fixed in the help, tags generated from the two tables

### Facts

- Head 278b43c22. Nothing post-processes the clap tree: `Cli::command()` is derive output. Production sites: `crates/ocx_cli/src/app.rs:118` (parse), `:183` (bare `ocx`), `:341`, `:372`; `crates/ocx_cli/src/command/shell_completion.rs:51`; `crates/ocx_cli/src/command/self_group/activate.rs:1174`; `crates/ocx_schema/src/cli.rs:267` (`ocx_command()`), which feeds cli.json (so the surface file), the docs reader (`crates/ocx_schema/src/docs/read.rs:19`) and `crates/ocx_schema/tests/docs.rs:357`.
- Joins today. The variable table is `crates/ocx_env/src/vars.rs` (`env_vars!`; an `EnvVar` has no flag field). The only flag-to-variable link is `ENV_FLAGS`, 11 root flags (`crates/ocx_cli/src/app/env_flags.rs:9-21`); cli.json carries it as arg `env` (root args only, `cli.rs:~402`) and as `flag` on 11 of 154 env rows (`cli.rs:632`). `export` panics for a row whose flag the root does not declare, so the table cannot grow past the root. The flag-to-key link is `CONFIG_KEYS`, 17 rows with a command scope (`crates/ocx_cli/src/app/config_keys.rs:9-27`), copied into `config_key` at `cli.rs:~418` (the key spelling is SF's: braces after SF.1).
- What the lint reads. `surface_lint.py:906` (SEAM-16): for every arg with `env` the `help` must contain `[env: NAME` (prefix), for every arg with `config_key` it must contain `[config: KEY]` exactly; the arg's `help` is the surface field copied from cli.json `help` (short help, else long). Its token check (`help names OCX_X that no row backs`) stays clean. `surface_lint.py:872-886` (SEAM-01, unlinked name): an env row named like a flag's derived name is silenced by `flag` on the row or by the name appearing in that flag's help. Surface arg `env` exists on the 11 root flags only, so SEAM-16 demands 11 env tags and 43 key tags (54 findings), and 7 names are unlinked (`OCX_LAZY_MODE`, `OCX_LAZY_REPORT`, `OCX_NO_CONSENT`, `OCX_NO_VERIFY`, `OCX_RECORDS_DIR`, `OCX_RECORDS_NAME`, `OCX_TOOLCHAIN_ACTIVATE`).
- The generated form satisfies the lint. Proof by simulation on the SURF stand-in surface (`surface_rust_like.json`, the indicative exporter output, not the real exporter): all edits below applied to a copy, lint rerun. Findings before to after: SEAM-16 54 to 0; ARGS-CMD-09 13 to 0; ARGS-VAL-19 4 to 0; ARGS-CMD-03 32 to 3; ARGS-CMD-02 6 to 2; FAM-VOC-12 6 to 2; SEAM-01 13 to 6 (the 7 unlinked names clear; left are the two P4 deviations and four `__OCX_*` plumbing names). No other rule moved. No hand-written tag is needed.
- Design O28. One pure function `apply(command, public_vars, config_keys) -> Command` walks the tree (`Command::mut_args`, `mut_subcommands`; clap 4.6.7 has both) before `build()`, so a global flag's propagated copies carry the tag. For each arg with a long name and each command path (space-joined, as `CONFIG_KEYS` scopes it): env tag when a `Visibility::Public` variable is named `OCX_` plus the long name upper-cased with `-` as `_` (all 11 `ENV_FLAGS` rows are such names; 12 more flags on non-root commands are too, 31 distinct flag rows with a key, a variable or both on 73 command instances); key tag from the `CONFIG_KEYS` row matching flag and path. Form: `[env: OCX_JOBS]`, `[config: records.dir]`, both as `[env: OCX_BLOB_DIR] [config: blobs.dirs]`, env first. Placement: after the first paragraph, in `help` and in `long_help`, trailing period of that paragraph dropped, so clap's "short help equals the first paragraph of long help" holds and the docs reader's dedupe (`read.rs` `split_help`) keeps working. `app::command()` = `apply(Cli::command(), ...)`; every production site and the schema call it. A variable with no flag gets no tag anywhere (`OCX_HOME`, `OCX_NO_CONFIG`). A flag with no variable gets only a key tag, or nothing. `--hook` has a key and no variable (`OCX_NO_HOOK` backs `--no-hook` only). `[default: v]` and `[merge: replace]` are not generated; R30 names env and config.
- cli.json gets no new field: arg `env` and env row `flag` stay at 11. The gate reads neither `help`, `summary` nor `value_name` (`crates/ocx_sdkgen/src/compat.rs` compares ids, spellings, types, arity, position, defaults, relations; `description` only on report documents): no ledger row, no version bump, no golden pin moves. A released operand keeps its id (O29): only displayed names change.

### Step 1: generate the `[env: ...]` and `[config: ...]` tags
Files: `crates/ocx_cli/src/app/help_tags.rs` (new), `crates/ocx_cli/src/app.rs`, `crates/ocx_cli/src/command/shell_completion.rs`, `crates/ocx_cli/src/command/self_group/activate.rs`, `crates/ocx_schema/src/cli.rs`, `crates/ocx_cli/src/app/context_options.rs`, `crates/ocx_cli/src/options/verify.rs`, `crates/ocx_cli/tests/help_surface.rs`, `crates/ocx_schema/tests/cli_fields.rs`, `.claude/rules/quality-cli-help.md`.
Red first: `crates/ocx_cli/tests/help_surface.rs`, three tests with prefix `tags_`. Add `pub fn command()` as an identity stub (`Cli::command()`) first, so the red is an assertion. (1) `tags_every_flag_bound_to_a_variable_carries_the_env_tag`: each `ENV_FLAGS` row's root flag help contains `[env: NAME]`, plus a table of non-root pairs (`exec --records-dir`, `package exec --lazy-mode`, `launcher shim --lazy-report`, `self setup --no-hook`, `exec --no-consent`, `index list --no-verify`, `self setup --toolchain-activate`, `config setup --managed-config`, `package verify --sigstore-trusted-root`); red: no help holds `[env:` today. (2) `tags_every_config_key_row_tags_each_flag_it_names`: for each `CONFIG_KEYS` row and each command that declares the flag within the row's scope, help contains `[config: KEY]`; a floor of at least 40 tagged instances. (3) `tags_a_flag_without_a_variable_or_key_carries_no_tag`: `--format` and `--platform` hold neither tag, `--hook` holds `[config: shell.hook]` and no `[env:`; and for every arg with both helps the first paragraph of long help equals the short help ignoring one trailing period (a guard that is green today and stays green).
Change:
1. `help_tags.rs`: `apply` as in Facts, with a private `derived_env_name(long)` and the paragraph insertion. Doc comment states the rule in the present tense.
2. `app.rs`: `mod help_tags;` beside the module list (~l.19-30); `pub fn command() -> clap::Command` after `Cli` (~l.72), passing `ocx_env::all()` filtered to public variables and `config_keys::CONFIG_KEYS`; replace `Cli::command()` at `:118`, `:183`, `:341`, `:372`; in the tests, `cli_definition_is_valid` (`:866`) and `collect_clap_help_texts` (`:940`) walk `super::command()` so the ASCII and no-internal-reference guards cover the tags. `:1440` only parses and stays.
3. `shell_completion.rs:51` and `activate.rs:1174`: `crate::app::command()`.
4. `cli.rs:267-269` body of `ocx_command()`: `ocx::app::command()`. Nothing else in the file. Its test is in `crates/ocx_schema/tests/cli_fields.rs` (an SF file), `the_exported_documents_carry_the_generated_help_tags`: `schema_for("cli")` (the accessor behind `cli_json()`, `cli.rs:272`) and `schema_for("surface")` (SF.3) give the root flag `--jobs` a `help` that holds `[env: OCX_JOBS]` and `package sign --rekor-url` a `help` that holds `[config: sigstore.{name}.rekor_url]`; red before the edit because `ocx_command()` calls the plain derive builder, green after.
5. Delete the prose a tag now states, keeping any clause that also states behaviour: `context_options.rs` l.30 (keep the `OCX_NO_PROJECT=1` clause), 60, 71, 84, 95, 120, 129 (keep the list-separator clause), 138 (drop "the config key is ..."), 146; `options/verify.rs` l.46 and l.79.
6. `quality-cli-help.md`: the "Flags state default and env-var equivalent" bullet says the variable and the key are generated tags, never typed; the 70-character limit counts the sentence before the tags; add the three `tags_` tests to "Automated Enforcement".
Test: `cargo test -p ocx --test help_surface tags_`. Then `cargo test -p ocx_schema --test cli_fields the_exported_documents`, then `cargo test -p ocx --lib app::tests::cli_help_text` stays green (last run, not the red).
Commit subject: `feat(cli): flag help names the environment variable and config key that set the flag`

### Step 2: one value name per role
Files (all under `crates/ocx_cli/src/`): `command/{add,remove,pull,vendor,index_catalog,index_regenerate,index_sync,index_list,index_update,deps,package_description_pull,package_description_push,deselect,env,package_export,package_import,package_inspect,select,uninstall,package_vendor,which,package_prune,package_attest,package_sign,package_sbom,package_verify,config_push,config_test,config_why,patch_push,patch_test,patch_publish,package_announce,package_create,package_test,shell_allow,shell_revoke,update,upgrade}.rs`, `options/{group_selection,vendor_output,forge_write}.rs`, `command/index.rs` (not in the first brief: it quotes the operand, see item 4 of the change), `crates/ocx_cli/tests/help_surface.rs`.
Red first: `help_surface.rs`, prefix `value_names_`. (1) `value_names_a_repeatable_operand_is_plural`: every positional with `num_args` above one, not `last`, has a value name ending in `S` (not `SS`, `US`, `IS`, `AS`); red: 21 offenders (`PACKAGE`, `NAME`, `REGISTRY`, `TAG`, `BINDING`, `[NAME=]IDENTIFIER`). (2) `value_names_no_operand_is_named_identifier`: red: 5 (`package attest/sign/sbom/verify`, `package description push`). (3) `value_names_a_flag_has_one_name_on_every_command`: per long flag the set of value names has one member, except a table `--output` (package test, pin P9) and `--registry` (two meanings, proposed pin); red: `--group`, `--tags`, `--descriptor`, `--script`, `--output`.
Also red first, `value_names_no_long_help_quotes_a_repeatable_operand_in_the_singular`: it reads `get_long_about()` and `get_about()` of every command of the built tree, and for each repeatable operand of a command path P it fails on a quote of the form `ocx P <NAME>` whose name does not end in `S`. Red today: the long help of `index update` says `ocx index sync <REGISTRY>` (`crates/ocx_cli/src/command/index.rs:47`, anchor `278b43c22`).
Change (file: attribute, old to new). Operands, no id changes:
1. Repeatable to plural: `add.rs:44` `[NAME=]IDENTIFIER` to `[NAME=]PACKAGES`; `remove.rs:30` `BINDING` to `BINDINGS`; `pull.rs:55`, `vendor.rs:28` `NAME` to `NAMES`; `index_catalog.rs:27`, `index_regenerate.rs:18`, `index_sync.rs:18` `REGISTRY` to `REGISTRIES`; `package_prune.rs:144` `TAG` to `TAGS` and its `override_usage` (`:29`) `[TAG]...` to `[TAGS]...`; `PACKAGE` to `PACKAGES` at `index_list.rs:35`, `index_update.rs:17`, `deps.rs:73`, `package_description_pull.rs:37`, `deselect.rs:17`, `env.rs:61`, `package_export.rs:35`, `package_import.rs:27`, `package_inspect.rs:51`, `select.rs:25`, `uninstall.rs:26`, `package_vendor.rs:22`, `which.rs:41`. The single-valued `PACKAGE` of `package announce/claim/prune` stays.
2. Id-derived names get an attribute: `identifier` to `value_name = "PACKAGE"` at `package_attest.rs:130`, `package_sign.rs:69`, `package_sbom.rs:150`, `package_verify.rs:137`, `package_description_push.rs:59`; `config` and `rules` to `FILE` at `config_push.rs:59`, `config_test.rs:21`, `patch_push.rs:125`; `shell_allow.rs:25`, `shell_revoke.rs:24` `path` to `DIRECTORY`; `config_why.rs:18` `KEY` to `CONFIG-KEY`.
3. Flags: `--group` to `GROUP` at `options/group_selection.rs:21`, `update.rs:59`, `upgrade.rs:58` (add the attribute) and `remove.rs:37` (`NAME`); `--tags` `TAGS` to `TAG` at `package_announce.rs:89`; `--descriptor` to `FILE` at `patch_publish.rs:19` (add); `--script` to `PATH` at `patch_test.rs:100` (add) and `package_test.rs:105` (`PATH|-`; the stdin sentence stays in its long help, `patch test` reads no stdin); `--output` to `PATH` at `options/vendor_output.rs:15` (`DIR`), `options/forge_write.rs:67` (`DIRECTORY`), `package_create.rs:44` (add). `package test --output OUTPUT` stays (pin P9); with every other use on `PATH` the single finding anchors on it.
4. `crates/ocx_cli/src/command/index.rs` (read at `278b43c22`, no other pipeline owns it): line 47, in the long help of `Update`, reads "`ocx index sync <REGISTRY>` is the same work over a registry's whole catalog" and becomes `ocx index sync <REGISTRIES>...`; line 79, in the long help of `Sync`, reads "Every `<REGISTRY>` is enumerated before any is refused" and becomes "Every registry named is enumerated before any is refused"; line 119, in the long help of `Regenerate`, reads "Each `<REGISTRY>` must be a published index source" and becomes "Each registry named must be a published index source". The doc comment of `index_regenerate.rs:58` that names `<REGISTRY>` is in the step's file set and is reworded the same way. The reference pages that carry this text are regenerated by INT-3.
Residue a value name cannot fix (SF's lane step, rows with proposed pins, anchors as the stand-in shows them): ARGS-CMD-02 `--registry` (on `index sign`) and `--tags` (on `package announce`): host versus patch-registry path, tag to apply versus tag to delete; FAM-VOC-12 `--registry` (`REGISTRY` versus `HOST/PATH`, same pin) and `--output` (P9); ARGS-CMD-03, one hit per concept, three left: `patch test BASE-ID` (optional on `patch publish`), `package announce PACKAGE` (single beside repeatable `PACKAGES`), `index sync REGISTRIES` (required beside optional `login REGISTRY`). Each would need a requiredness or repeat change on a released operand.
Test: `cargo test -p ocx --test help_surface value_names_`. Then, as a check and not a test, build the surface with `cargo run -q -p ocx_schema -- surface` into a scratch directory and run `surface_lint.py` over it: expect the residue above.
Commit subject: `fix(cli): name operands and flag values by one word per role in usage lines`

### Step 3: summaries and first-line help
Files (under `crates/ocx_cli/src/`): `command/config.rs`, `command/direnv.rs`, `command/package.rs`, `command/patch.rs`, `command/self_group.rs`, `command/package_cascade_check.rs`, `command/package_description_pull.rs`, `command/select.rs`, `command/deselect.rs`, `command/package_test.rs`, `command/config_update.rs`, `command/package_attest.rs`, `command/toolchain_exec.rs`, `app/context_options.rs`, `crates/ocx_cli/tests/help_surface.rs`.
Red first: `help_surface.rs`, prefix `help_text_`. (1) `help_text_a_summary_opens_with_its_command_verb`: a table of 13 `(path, allowed first words)` rows read from `get_about()` of the built tree; red: all 13. (2) `help_text_a_flag_that_names_a_bound_shows_its_default`: root `--jobs` first paragraph holds `(default: unbounded)`; `config update --pause` holds `(default: none`; `package attest --predicate` lacks `at most`; `exec` operand `argv` lacks `at least one`; red: all four.
Change. Each summary exists as the variant doc line and as the first line of `long_about`; edit both (and the orphaned struct doc where one exists, so rustdoc agrees). Allowed first words come from the template verb rows (own verb or gloss).
- `config push` (`config.rs:138,140`): `Push a config file as a `config.v2` document`. `package push` (`package.rs:264,266`): `Push a package's layers and metadata to a registry`. `patch push` (`patch.rs:79,81`): `Push a patch rule document to the patch registry`. `patch publish` stays `Publish`.
- `config test` (`config.rs:113,115`): `Test a config file and preview the configuration it would produce`. `direnv export` (`direnv.rs:32,34`): `Export the project toolchain as stateless shell exports (direnv entry point)`. `direnv init` (`direnv.rs:23`): `Create a `.envrc` wiring ...` (rest unchanged). `package cascade check` (`package_cascade_check.rs:12,15`): `Check where a package's rolling tags disagree with its versions`. `package description pull` (`package_description_pull.rs:14,18`): `Fetch description metadata ...`. `package deselect` (`package.rs:349`, `deselect.rs:9`): `Unmark the current version of one or more packages`. `package select` (`package.rs:341`, `select.rs:10`): `Mark the current version of one or more packages`. `package test` (`package.rs:390,392`, `package_test.rs:23`): `Test a package locally (no registry round-trip) by running a command in its env`. `patch sync` (`patch.rs:38,40`): `Sync patch rule sets ...`. `self setup` (`self_group.rs:47,49`): `Set up OCX shell integration (create or refresh it)`.
- `--jobs` (`context_options.rs:~99`): `Limit how many root packages are pulled at once (default: unbounded)`. `--pause` (`config_update.rs:56`): `(e.g. ...; max `7d`)` becomes `(default: none; e.g. ...; max `7d`)`. `--predicate` (`package_attest.rs:46`): `at most 15 MiB` becomes `no larger than 15 MiB` (a required flag has no default to show). `exec` operand (`toolchain_exec.rs:80`): `at least one argv token is required` becomes `one or more argv tokens are required`. No clap default is added (a default on a released flag is G09).
Test: `cargo test -p ocx --test help_surface help_text_`
Commit subject: `fix(cli): command summaries open with their own verb and bounded flags show their default`

### Step 4: hand-written usage quotes
Files: `website/src/content/docs/explanation/local-index.mdx` (l.174), `website/src/content/docs/guides/work-offline.mdx` (l.87), `website/src/content/docs/guides/serve-an-index.mdx` (l.80).
Red first: `rg -n 'ocx index (sync|regenerate) <REGISTRY>' website/src/content/docs --glob '!reference/**'` shows 3 lines; empty after.
Change: `<REGISTRY>` to `<REGISTRIES>...` in the three inline usage quotes; no other prose. No page in DW's file set is touched (`explanation/signing.mdx:91` quotes `index sign <DIR>`, whose operand is `INDEX_DIR` and does not move).
Test: the `rg` above. Commit subject: `docs: quote the repeatable registry operand in its plural form`

### Shared files
- `crates/ocx_schema/src/cli.rs` (SF): this package runs after SF and edits only the body of `ocx_command()` (`:267-269`); SF edits the `config_key` key test, `Deprecation` and the field doc.
- `crates/ocx_cli/src/app/config_keys.rs` (SF.1): read only; step 1 needs SF.1 first, so the tag shows `{name}` and not `<name>`. `crates/ocx_cli/src/command/deprecated.rs` and `command/launcher.rs` (GT.3): not touched.
- `.claude/artifacts/adr_interface_freeze.md:380` (SF.13) lists `[env: ...]` tags as additive 0.7.x work: the removal of that phrase moves into SF.13 (R30). `.claude/artifacts/plan_interface_freeze.md:91` says the same: the integration step edits it.
- What HELP needs from SF: SF.3 copies `help`, `env`, `config_key` from cli.json to the surface file unchanged (the G-SURFACE brief does); `cargo run -q -p ocx_schema -- surface` for the check runs. No field is added to cli.json or surface.rs. The lane rows and pins for the residue belong to SF's lane step.

### Outside the file set
- Generated, regenerated once by the integration step, restored by each step before its commit: `crates/ocx_schema/tests/golden/cli.json` (help on 73 arg instances, summaries on 13, value names on about 45), the SDK golden, the surface golden, the reference pages under `website/src/content/docs/reference/command-line/` (`commands.md`, `config.md`, `direnv.md`, `index-commands.md`, `package-consuming.md`, `package-publishing.md`, `patch.md`, `self.md`, `shell.md`, `index.md`). `reference/environment.md` does not change. `crates/TEST_TARGET_MAP.toml` row `//crates/ocx_cli:help_surface` (`cases = 4`, plus 9) and `crates/NEXTEST_FLOOR`: the integration step, from the libtest summary line. `test/SUITE_FLOOR`, `test/LINT_FLOOR`, `detail_rows.txt`, `ledger.toml`: no change.
- Readers checked, no edit needed: acceptance tests (`test/tests`, `test/lint`) assert no value name or summary; `test_verify.py:1390` reads `'--key <REF>'`, which does not move; `test_exit_codes.py:108` quotes a tombstone text, not help. Unit tests `package_claim.rs:577` and `package_announce.rs:343` assert `<PACKAGE>`, the single-valued name that stays. `test_completion_ascii.py` stays green (tags are ASCII). No completion output is committed. Hand-written pages quote only the three lines of step 4.

### Risks
- Counts and anchors come from the stand-in surface and the committed cli.json, not from a compiled tree or the real exporter; the walk order that picks a finding's anchor is not established for the real surface. No cargo was run.
- The global-flags reference page prints the flag summary (now with `[env: ...]`) and its own "Environment:" fact line: a visible repeat, not a break. Generated `.md` pages now hold `[config: sigstore.{name}.rekor_url]`: braces and brackets rendering and the markdown lint are not established; `docs --check` at integration shows it.
- zsh escapes brackets in descriptions (`clap_complete` 4.6.11 `zsh.rs:430`); fish, bash, pwsh and elvish paths were not read.
- The env tag is derived from names: a future `OCX_<FLAG>` variable that backs something else would tag the flag. `tags_every_flag_bound_to_a_variable_carries_the_env_tag` pins 20 of the 23 intended pairs (11 root, 12 other); the table must grow with a new pair.
- `package test --script` loses `|-` in its usage line (decision: one name per flag). The `--registry` and `--tags` residue keeps two meanings; its pin is the owner's to rule.
- Step 1 turns the golden-pinned tests red until the integration step regenerates; step 2 and 3 are first lines of their own commits and also change the same goldens.

## G-LANE: Script lint lane with the shrink-only ratchet

### Facts
- Nothing of the package exists at 278b43c22. `crates/ocx_schema/contract/` holds `baseline/`, `conformance/`, `contract.toml`, `exemptions.toml` (Rust lint only), `KNOWN-MISSES.md`, `ledger.toml`. There is no `lane/` directory, no `scripts/contract_lane.py`, no `scripts/tests/test_contract_lane.py`, no `lint` task in `taskfiles/contract.taskfile.yml` (its only task is `rotate`, line 20).
- `crates/ocx_schema/tests/golden/surface.json` does not exist and `crates/ocx_schema/src/surface.rs` does not exist (G-SURFACE has not landed). `contract.toml` lists 12 schema documents (reports, errors, vendor_manifest, execution_record, config, config_v2, patch_v2, metadata, project, project_lock, patch, index) and has no surface entry; `surface_lint.py` takes the dump as an operand, so none is needed.
- The shipped scripts are in `.claude/skills/cli-json-reference/checks/`: `surface_lint.py`, `schema_lint.py`, `json_sample_lint.py`, the two differs, `surface_dump.py`, `_common.py`, `vocabulary.toml` (template). Both lint scripts accept `--format json`, `--vocabulary`, `--exemptions`; `schema_lint.py` also takes `--contract` (`schema_lint.py:7`). Exit 0 clean, 1 findings, 2 usage or crash (`_common.py` `run`, line 860).
- `--self-test` of `surface_lint.py` and `schema_lint.py` exit 0 under `python3 -B -I` at the head, and leave the tree clean (`git status` empty).
- JSON finding shape: schema findings carry `path`, `tool`, `pointer`, `rule`, `severity`, `message`; surface findings carry `path`, `tool`, `command`, `flag`, `rule`, `severity`, `message`; a few findings (JSCH-12, JDOC-EVO-02 hits and FAM-GATE-05 rows) have no `pointer` key. `path` is absolute when the operand is outside the repo, so the ratchet key must be rule + tool + file basename + (`pointer` or `command` + `flag`), never `message` (messages hold counts, such as "3 of 98 describable nodes").
- Exemption format: `exemption` rows (`rule`, `tool`, `pointer`, `reason`, `decision`, optional `expires_on`) and `pin` rows (`rule`, `tool`, `scope`, `decision`, optional `reason`) (`_common.py:610-611`). The `decision` file must exist relative to the exemption file (`_common.py:637`); an anchor after `#` is not checked. From `crates/ocx_schema/contract/lane/` the repo root is `../../../../`. A pin with `scope = "all"` silences every present and future finding of that rule, so it weakens the ratchet for that rule. A row that matches nothing is itself a FAM-GATE-05 MUST finding (stale). Rows of FAM-GATE-05/16, ARGS-VAL-14, ARGS-EVO-05, JDOC-NAME-17/20/27 are refused.
- Schema lint at the head (`schema_lint.py --contract crates/ocx_schema/contract/contract.toml`): exit 1, 178 findings, 12 documents. By rule: JDOC-NAME-18 70 (64 reports, 2 errors, 2 index, 1 patch-v2, 1 vendor-manifest; integer without maximum), JDOC-NAME-06 41 (union arm without a const `type`: reports 20, vendor-manifest 8, metadata 4, config/config-v2/project 3 each), JSCH-08 18 (closed object in an input-fleet class: project 8, index 6, patch 2, config/config-v2 1 each), FAM-VOC-20 9 (bare string where a path $ref is wanted: reports 5, config 2, config-v2 2), JDOC-NAME-01 10 (project 6 `lazy-mode`, `lazy-report`, `no-patches`; reports and vendor-manifest 2 each `os.features`, `os.version`), JSCH-14 8 (description coverage under 100%), JDOC-NAME-10 6 (reports: `no_config`, `no_config_refresh`, `no_project`, `no_update_check`, `no_verify`, `no_patches` booleans with no matching flag), SEAM-03 6 (project `lazy-*`, `no-patches`), JSCH-11 4 (index 3, metadata 1; `format: uint32/uint64`), JDOC-NAME-13 2 (`expires_at` in index, `generated_at` in project-lock not `date-time`), JDOC-SHAPE-09 2 (`RootTag.ephemeral` in index, `PatchRule.required` in patch), JDOC-EVO-02 1 (errors `schema_version` is not `{"type":"integer","const":N}`), JSCH-12 1 (reports root keyword `reports`). JDOC-NAME-16 is 0 now; the design's 157 (06/16/18) is 111 (06 41 + 18 70).
- Surface lint: not establishable at the head, because no `surface.json` exists. Indicative only: a help-walk dump of the built `test/bin/ocx` (head currency of that binary not established) with the template vocabulary edited to `ocx` gave 110 findings: ARGS-CMD-03 29, FAM-VOC-04b 15, ARGS-CMD-09 13, ARGS-VAL-04 12, ARGS-CMD-12 8, ARGS-CMD-02 6, FAM-VOC-12 6, SEAM-01 4, ARGS-VAL-19 4, ARGS-CMD-01 3, ARGS-CMD-06 2, ARGS-CMD-16 2, one each of FAM-GATE-01, FAM-VOC-03, FAM-VOC-06, FAM-VOC-09, FAM-VOC-24, SEAM-24. A help walk loses `required`, `conflicts`, `hidden`, `deprecated`, `config_key`, `stability`, so rules such as ARGS-CMD-04/05/20 did not run; a surface from the Rust exporter will run more rules. The real count comes at integration.
- Rules that are fixed by lane files alone (no golden change): JDOC-NAME-10, SEAM-03 and JDOC-NAME-01 on the `os.*` and hyphen keys (exemptions), surface rules answered by a vocabulary row (short letters, env exceptions, `orphans_allow`, `local_verbs`, `aliases`, value names). Every other fix edits the generator or a help string and changes a gated golden (`tests/golden/*.json`; the tag baselines all of them, `taskfiles/contract.taskfile.yml:46` copies every golden at the tag). Under the owner rulings of this phase each is fixed in 0.7.0 (BOUNDS for the schema text, HELP for the help text, TW.4 for the `from` description) or answered by a lane row with a decision anchor, and `known-findings.json` starts empty. Readers of the input objects are tolerant: 16 of the 18 closed-object findings of JSCH-08 sit on objects that are open, so they are answered by the tolerant-reader rows of the dispositions table of the plan, not by closing anything.
- Existing decision anchors usable by pins: `adr_interface_freeze.md` Pin K3 (execution record, line 400), K4 (hyphen keys, 407), K5, K6, K7, K9, K10, P1 (`--threads`), P2 (short letters), P3 (`--frozen`), P4 (env names), P5 (`patch freeze`, `index catalog`), P6, P7 (orphan `--no-*`), P9. The Rust lint already waives `os.features` and `os.version` at `adr_ocx_interface_contract.md#waivers-and-exemptions` (`crates/ocx_schema/contract/exemptions.toml:15-28`); the lane copies those rows.
- No pin exists for: FAM-VOC-20, JDOC-EVO-02, JDOC-NAME-06, -13, -18, JDOC-SHAPE-09, JSCH-08, -11, -12, -14, JDOC-NAME-10, and the surface rules ARGS-CMD-01, -02, -03, -09, -12, -16, ARGS-VAL-19, FAM-VOC-24, SEAM-24. The package list names 157 seeded findings "pending the owner"; that seed contradicts correction 15. The plan's two disposition tables (schema lint, surface lint) give each rule its owner step or its lane row; the new pins are the rows marked "new pin (proposed)".
- Wiring sites: `taskfiles/ci.taskfile.yml:58-65` (`.lint:phase1` deps); `taskfile.yml:470-492` (`.verify:lint`) and the `verify` summary at `taskfile.yml:136-150`, which `TestVerifySummary` (`.claude/tests/test_ai_config.py:2367`) holds equal to the phase members in both directions; `.claude/rules/subsystem-taskfiles.md:23` (contract row) and `:48` (phase 1 list). `ci:lint` reaches phase 1 through `.lint:phase1`, so no workflow edit is needed (`.claude/tests/test_workflows.py:304` `_task_reach`).
- `scripts/tests/test_completeness.py` reds a gate script with no `test_<script>.py`, and reds any script whose text holds the double-quoted literal `"--self-test"` (line `test_no_homemade_self_test_harness`). The wrapper must spell that flag another way (a single-quoted or constant spelling the test does not match is a workaround; prefer building it from a tuple of vendored script names and the flag in one constant `SELF_TEST = '--self-test'`).
- Tests import the script by module name (`import contract_rotation_check as check`, `scripts/tests/test_contract_rotation_check.py:6`) and use scratch git repos; `scripts/tests/pytest.ini` is the suite's own ini. Run with `uv run --project test pytest scripts/tests/<module> -q`.
- `python3 -I` drops the script directory from `sys.path`; the vendored scripts re-insert it themselves (`schema_lint.py:48`). The wrapper only launches them as subprocesses, so it needs no imports from `checks/`.

### Step 1: Add the lane wrapper with the shrink-only ratchet
- Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
- Red first: `scripts/tests/test_contract_lane.py::test_a_finding_not_in_known_findings_exits_1`: with a stubbed runner returning one planted finding and an empty known list, `main(['lint', ...])` returns 1; red today because `contract_lane` does not import. Same file, same reason: `test_a_known_finding_no_longer_produced_exits_1`, `test_equal_sets_exit_0`, `test_exit_2_from_a_script_is_not_remapped_to_1`, `test_a_planted_camelcase_key_reds_through_the_real_schema_lint` (temp schema plus temp `contract.toml` with `lazy-Mode`; exit 1 naming JDOC-NAME-01), `test_the_ratchet_key_ignores_the_message`, `test_each_script_self_test_runs_first`, `test_every_script_runs_with_python3_dash_B_dash_I`.
- Change: (1) `scripts/contract_lane.py` with `CHECKS = '.claude/skills/cli-json-reference/checks'` as the only vendored path, subcommand `lint` with `--golden DIR` (default `crates/ocx_schema/tests/golden`), `--lane DIR` (default `crates/ocx_schema/contract/lane`), `--contract PATH`. (2) It runs each lint script's self-test first, then `surface_lint.py <golden>/surface.json --vocabulary lane/vocabulary.toml --exemptions lane/exemptions.toml --format json` and `schema_lint.py --contract contract.toml --vocabulary ... --exemptions ... --format json`, all as `python3 -B -I`, from the repository root, with relative paths. (3) The finding key is (rule, tool, file basename, pointer or command plus flag). (4) Exit 1 on an unlisted finding or a listed finding no longer produced (print both lists); listed findings print as warnings; exit 0 on equal sets; a script exit 2 or a crash exits 2. (5) Never run `surface_diff.py` or `schema_diff.py`. (6) A missing `known-findings.json` reads as an empty set, a malformed one exits 2. (7) `--help` text per `quality-cli-help.md`.
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py scripts/tests/test_completeness.py -q`
- Commit subject: `chore(contract): add the script lint lane wrapper with a shrink-only findings ratchet`

### Step 2: Seed the lane registry, exemptions and the triaged findings
- Files: `crates/ocx_schema/contract/lane/vocabulary.toml`, `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/contract.toml` (the patch descriptor row only), `.claude/artifacts/adr_interface_freeze.md` (new pin rows, section Pins after line 519; the rulings R29 to R31; the `[env: ...]` phrase removed), `scripts/tests/test_contract_lane.py`
- Red first: `scripts/tests/test_contract_lane.py::test_the_committed_lane_files_load_and_the_lane_exits_0_or_1`: writes a small fixture surface file (valid against `surface.schema.json`) and fixture schemas into a temporary directory, runs the wrapper over them with the committed lane files, and asserts the exit is 0 or 1, never 2. It never calls cargo and never reads the real surface file; the run over the real goldens is INT-3's `task contract:lint`. Red today because `lane/` does not exist (the scripts exit 2 on a missing `--vocabulary` path). Second: `test_every_exemption_decision_file_exists_and_cites_an_anchor_in_the_adr` (reads the TOML, asserts each `decision` resolves and each `#anchor` matches a heading of that file; a pin marked `proposed` is accepted). Third: `test_every_new_pin_is_marked_proposed_until_the_owner_rules` (collects every pin K11 onward that a lane file cites, asserts each carries the marker `proposed` or `ruled by the owner` in the ADR, and prints the list of proposed pins so none is forgotten; INT-3 runs it and gives the owner the list). Fourth: `test_the_known_findings_file_holds_no_help_text_finding_and_none_whose_fix_moves_a_golden` (two explicit rule sets, each rule with its reason: the help-text rules ARGS-CMD-02, -03, -09, ARGS-VAL-19, FAM-VOC-12, SEAM-01, SEAM-16, and the golden-moving rules JDOC-NAME-18, JSCH-11, JDOC-NAME-13, JDOC-EVO-02, JSCH-14, FAM-VOC-20; shown red on a planted key of each set and green on a missing or empty file), the executable form of correction 15.
- Change: (1) `vocabulary.toml` from the template: `[[tool]] ocx` (`owned = true`, `env_prefix = "OCX"`, `local_verbs`, `report_then_fail`), `[exit.usage]` (rust 64), flag rows and short letters for the released ones (pin P2 names `-f -i -l -g -r -p -m -s -d`; each short row needs a `why`), `foreign_env`, `orphans_allow` (8 orphan `--no-*`, pin P7), `[aliases]`, `[error_kinds]` (the 11 kinds; pin K2), `[json]` (`unitless_keys`, `map_paths`, `mirrors`), `key_order`. Header comment cites the ADR and says which rows are pins. (2) `exemptions.toml`: the two `os.*` rows for reports and vendor-manifest (JDOC-NAME-01, anchor `adr_ocx_interface_contract.md#waivers-and-exemptions`); `lazy-mode`, `lazy-report`, `no-patches` (JDOC-NAME-01, SEAM-03; Pin K4); the `no_*` policy booleans (JDOC-NAME-10) with a new pin; one `pin` row per rule where more than 3 rows would draw FAM-GATE-06. (3) Triage: for each schema rule above and each surface rule at integration, either the owning package fixes it, or a pin row cites a new `adr_interface_freeze.md` pin (K11 onward) written by this step with the marker `proposed`; it stays so until the owner rules, and the review or INT-3 flips it or removes it. The surface rules ARGS-CMD-01, -02, -03, -09, -12, -16, ARGS-VAL-19, FAM-VOC-24 and SEAM-24 have no pin and no count in the brief; the step records the real count of each (count at integration). `known-findings.json` is not seeded here: it starts empty and holds only a finding whose fix moves no gated golden and is not help text; INT-3 writes it by `--emit-known`. The v1 patch descriptor row of `contract.toml` is reclassed to direction `input`, class `input-fleet` (the class already exists in `test/lint/test_contract_baseline.py`, which the step runs). Every kept deviation is a lane row with a decision anchor, and every new pin is marked `proposed`. (4) Step 2 cannot finish the seed on its own branch: the surface golden and the renamed schema goldens exist only at integration; the worker triages by a hand run of `cargo run -q -p ocx_schema -- surface` into a temporary directory (not a test, nothing left in the tree), lands the files, and INT-3 runs the lane over the regenerated goldens and writes `known-findings.json` once.
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py -q`, then `uv run ruff check scripts/tests/test_contract_lane.py`
- Commit subject: `chore(contract): seed the script lint lane registry, exemptions and finding pins`

### Step 3: Wire `contract:lint` into the lint tier and the rules
- Files: `taskfiles/contract.taskfile.yml`, `taskfiles/ci.taskfile.yml`, `taskfile.yml`, `.claude/rules/subsystem-taskfiles.md`, `.claude/tests/test_workflows.py`
- Red first: `.claude/tests/test_workflows.py::test_the_task_reader_reaches_through_an_alias_and_stops_at_its_edge[lint-reaches-the-contract-lane]`: new `pytest.param("ci:lint", "contract:lint", True, ...)` beside line 337, asserting `"contract:lint" in _task_reach("ci:lint")`; red today because the task does not exist. After the change `TestVerifySummary::test_summary_names_every_task_the_phases_run` stays green only if the summary names it.
- Change: (1) `contract:lint` in `taskfiles/contract.taskfile.yml` (`desc`, `dir: '{{.ROOT_DIR}}'`, `cmd: python3 -B -I scripts/contract_lane.py lint`, no `sources:` cache for the reason `scripts.taskfile.yml` gives); update the file header comment. (2) `- task: :contract:lint` in `.lint:phase1` (`ci.taskfile.yml:58-65`). (3) `- task: contract:lint` in `.verify:lint` (`taskfile.yml:470-492`) and a clause in the `verify` summary (`taskfile.yml:136-150`). (4) `subsystem-taskfiles.md:23` gains `lint`, line 48 gains `contract:lint` in phase 1. (5) Demonstrate red once: plant a camelCase key in a golden copy and run `task contract:lint`; it exits 1.
- Test: `uv run --directory .claude/tests pytest test_workflows.py test_ai_config.py -k "contract or VerifySummary" -q`
- Commit subject: `chore(contract): run the script lint lane in ci:lint and task verify`

### Already done in earlier phases
- `contract.toml` with the 12-document class table exists (`crates/ocx_schema/contract/contract.toml`), as does `KNOWN-MISSES.md` and the baseline rotation task (`taskfiles/contract.taskfile.yml:20`). The `index` golden exists (phase 2). The rename passes cut schema findings from the design's 519 to 178, and JDOC-NAME-16 to 0.
- The pins K1 to K10 and P1 to P9 are written in `adr_interface_freeze.md` (lines 386-519). The lane only cites them.
- Nothing of the lane itself was started.

### Outside the file set
- `crates/ocx_schema/tests/golden/*.json` (schema and `surface.json`), `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_cli/src/exit/detail_rows.txt`, generated reference pages: regenerated once at integration (INT-3). The surface golden is created by G-SURFACE and consumed here.
- The fix of a golden-changing finding (integer `maximum`, `format`, descriptions, the errors version constant) is BOUNDS (SF.4 to SF.7, GT.5, TW.4). Help-text fixes (ARGS-CMD-02, -03, -09, ARGS-VAL-19, FAM-VOC-12, SEAM-01, SEAM-16) are HELP (SF.8 to SF.11). A union arm without a `type` constant, a bare string where a path is wanted outside the `_dir` and `_path` keys, `required` on `ephemeral` and an open object are lane rows.
- `adr_ocx_interface_contract.md` amendment (two lanes, rotate-all): G-RELRULE. G-LANE cites `#waivers-and-exemptions`, which exists now.
- `crates/ocx_schema/contract/lane/cases.toml`, `test/tests/test_json_cases.py`, `json_sample_lint.py` use: G-CASES (P4). The `samples` subcommand is not part of this package.
- `test/SUITE_FLOOR`, `ACCEPTANCE_MODULE_TARGETS`: this package adds no acceptance module.
- `.claude/tests/test_workflows.py` is not on the package list; step 3 adds one row there (extra file, no other package named).
- `.claude/artifacts/adr_interface_freeze.md` is not on the package list; step 2 appends pin rows (extra file; D7 and G-RELRULE may also touch the ADR family, propose G-LANE as the owner of the Pins section).

### Reversed decisions
- none. The design's "seed 157 naming findings into known-findings, pending the owner" is superseded by correction 15 and the count at the head (111 for those rules); it was a design note, not pinned in code.

### Risks
- Dependency: G-SURFACE (the exporter, for the hand triage run). Without it step 2's triage has no `surface.json`; the tests of steps 1 and 2 use fixtures and do not need it.
- Every new pin (K11 onward) is an orchestrator proposal and permanent once the tag baselines the goldens; each is written with the marker `proposed`, and the test named in step 2 lists them until the owner rules.
- `known-findings.json` cannot be finalized before the packages are integrated; a seed taken now would be stale. It is written at INT-3 and is expected to be empty.
- The rulings R29 to R31 decide the unpinned rules: JDOC-NAME-18, JSCH-11, JDOC-NAME-13, JDOC-EVO-02, JSCH-14 and FAM-VOC-20 are fixed by BOUNDS and TW.4; the others are lane rows.
- `scope = "all"` pins hide new findings of that rule; prefer per-pointer `exemption` rows where there are 3 or fewer, and say so in each `reason`.
- Surface counts are indicative: help-walk dump, template vocabulary, binary currency not established. A native dump runs more rules (`required`, `conflicts`, `hidden`).
- The wrapper must stay free of the literal `"--self-test"` or `test_completeness.py` reds it.
- Not established: whether `ci:lint`'s runner has a `python3` of 3.11 or newer on `PATH` for `tomllib` (precedent: `scripts:dead-path-sweep` in the same lane uses bare `python3`); how `scripts/scoped_gate.py` routes a change under `crates/ocx_schema/contract/lane/` or `golden/` (no row names it); whether the `scripts:self-test` CPU budget (90 s) absorbs the lane tests, which call the real `schema_lint.py` over fixtures but never cargo.
- Answered by decision O23 and the rulings R29 to R31: which of the unpinned findings listed in Facts are fixed in 0.7.0 and which get a lane row or a new pin (K11 onward) with an anchor.
## D3: Glossary tie: schema-terms test and description rewording

### Facts
- No `website/tests/schema-terms.test.mjs` exists at the head. The model is `website/tests/glossary.test.mjs`: it imports `matcher` from `@ocx-sh/theme/glossary` (:15), `maskProse` from `website/scripts/prose.mjs` (:17), builds `findAvoid = matcher(GLOSSARY, { match: 'avoid' })` (:56), keeps a reader floor (:25-26), an `ALLOWED` Map (:33, empty today) and a planted-string red/green case (:96-110). `website/package.json:9` lists the node tests one by one, so the new file must be added there.
- Header limitation to rewrite: `website/tests/glossary.test.mjs:4-6` ("Generated pages are skipped (their text comes from Rust help this lint cannot change)"). `website/tests/glossary.test.mjs:88` asserts "six generated single pages"; it needs no change.
- `website/src/data/glossary.json` has 179 rows, 36 of them with `avoid` forms (read with the real matcher, not a copy). Examples that matter here: `entry-point` (avoid `entrypoint`, `entrypoints`), `identifier` (`OCX identifier`, `OCI identifier`), `rolling-tag` (`floating tag`, `alias tag`), `deferred-package` (`deferred tool`), `integration-key` (`integration namespace`), `toolchain-tree` (`toolchain home`), `config-tier`/`global-toolchain`/`toolchain` (`global tier`, `toolchain tier`), `project-commands` (`OCI tier`), `object-store` (`content store`), `digest` (`content digest`), `root-document` (`index root`), `shell-hook` (`reconciler`), `image-index` (`Image Index`), `materialize` (`materialised`).
- Measured at 278b43c22 with the real matcher and `maskProse` over `crates/ocx_schema/tests/golden/*.json` (14 files): 3652 `description`/`summary` strings read; 92 hit occurrences in 49 distinct strings. By golden: reports 52, vendor-manifest 20, metadata 7, execution-record 6, project 3, cli 1 (`/root/commands/14/commands/0/summary`, the `launcher exec` about text), errors 1 (`/$defs/PackageRef/description`), patch 1, project-lock 1. No hit in cli-schema, config, config-v2, patch-v2, index. Forms by count: `entrypoint(s)` 41 (25 lowercase singular), `alias tag(s)` 11, `OCI identifier` 9, `OCX identifier` 3, `integration namespace` 6, `deferred tool(s)` 6, `toolchain tier` 3, `global tier` 2, `toolchain home` 2, `content store` 3, `content digest` 2, `Image Index` 2, `reconciler` 2, `materialised` 2, `OCI tier`, `floating tag`, `index root` 1 each.
- Keys: 1990 `properties` keys read over all goldens; 1625 in the OCX-written documents (reports 1424, errors 12, vendor-manifest 129, execution-record 60). Only one form hits: `entrypoints`. OCX-written keys that hold it: reports `/$defs/{EnvVars,Bundle,ClosureDepOut,SurfaceOut,ConflictsOut,EnvVarsRoot}/properties/entrypoints` (6); vendor-manifest `/$defs/{Bundle,ClosureDepOut,SurfaceOut,ConflictsOut}/properties/entrypoints` (4) and `/$defs/VendorPackage/properties/entrypoints_dir` (1). The metadata key `/$defs/AuthoringBundle/properties/entrypoints` belongs to an authored/published document and is not read. No key `toolchain_home` remains in any golden (renamed already).
- `entrypoints` is a published metadata key (R11, `adr_interface_freeze.md:152`), so the 10 `entrypoints` pointers go to `ALLOWED`. `entrypoints_dir` is a launch-record key (`crates/ocx_launch/src/launch.rs:82`, spelled in `crates/ocx_launch/tests/record.rs`); vendor-manifest has no v0.6.8 golden (`git ls-tree v0.6.8` lists none), so it is unreleased and the rename table does not name it (not found in `research_interface_freeze_renames.md`). It is an open question below.
- Rewording sites (doc comment feeding the description; the schema-only text is what changes, Rust identifiers stay). ocx_package: `crates/ocx_package/src/metadata/entrypoint.rs:12,93,95,104,132`; `metadata/bundle.rs:34,58`; `metadata/authoring.rs:59`; `metadata/dependency.rs:101,106`; `metadata/authoring/dependency.rs:26`; `report.rs:172,174,209,215,221,227-228,233,253,259,263`; `cascade/graph.rs:28,110,183,208,242,249,260,273,283,292,349`; `cascade/apply.rs:23,26`. ocx_oci: `crates/ocx_oci/src/package_ref.rs:406` and `pinned_package_ref.rs:106` (hand-written `json_schema!` description strings, not doc comments). ocx_launch: `crates/ocx_launch/src/launch.rs:125,140`. ocx_package_manager: `record/execution_record.rs:135,138,141,303,356,386,1647`. ocx_project: `crates/ocx_project/src/activate.rs:11,25`. ocx_config: `crates/ocx_config/src/exec_state/types.rs:254,286`. ocx_cli: `api/data/env.rs:36,42,102-107,113,117`, `api/data/package_cascade_repair.rs:47`, `api/data/path_kind.rs:17`, `api/data/pull_dry_run.rs:29,37`, `api/data/self_setup.rs:135,143,371`, `api/data/shell_state.rs:1359,1383,1393`, `api/data/warmed_paths.rs:41`, and the clap about text `command/launcher.rs:25` (the cli.json summary).
- Two hits come from a code span wrapped over a line break, which `maskProse` does not mask: `env.rs:102-103` (`{"items", ..., "entrypoints", ...}`) and `env.rs:42-43`/`117-118` (`**deferred**` newline `tool`). Reword so no hit span crosses a newline.
- Replacement terms (from glossary rows and `.claude/skills/docs/references/vocabulary.md` rows): entrypoint to entry point; OCI/OCX identifier to identifier; OCI tier to "the `ocx package` commands"; deferred tool to deferred package; floating/alias tag to rolling tag; integration namespace to integration key; toolchain home to toolchain tree; global tier to global toolchain; toolchain tier to toolchain; content store to object store; content digest to digest; index root to root document; reconciler to shell hook; Image Index to image index; materialised to materialized.
- Compat gate: a changed description at a node that exists in the v0.6.8 baseline (`crates/ocx_schema/contract/baseline/{cli,errors,reports}.json`) needs one `doc` row (`crates/ocx_sdkgen/src/compat.rs:38`, code D01; format at `crates/ocx_schema/contract/ledger.toml:13-14`). Computed: 49 nodes need a new row (reports 48, errors 1: `/$defs/PackageRef`). Already covered by a row: `/$defs/Entrypoints`, `/$defs/Bundle/properties/entrypoints`, `/$defs/DryRunEntry` (doc) and `/root/commands/14/commands/0` (semantic). One hit node has no baseline pointer (`/$defs/OriginReport/x-ocx-enum/0`), so it needs none. No row for metadata, project, project-lock, patch, execution-record, vendor-manifest (no baseline).
- `.claude/skills/docs` is a project skill: it has no `grimoire.toml` or `grimoire.lock` (those sit beside `docs-review`), and `grimoire.toml:7-8` vendors only `code-docs-essentials` and `docs-essentials`. Editing `vocabulary.md` is allowed.
- Readers that carry a reworded description: the SDK golden `crates/ocx_sdkgen/tests/golden/rust/types.rs` and `rust/commands.rs` (both hold "installed package entrypoint" and the PackageRef text); the byte test `crates/ocx_schema/tests/golden_schemas.rs`; published schemas under `website/src/public/schemas` (generated, gitignored); generated reference pages. No acceptance module under `test/` matches a changed description string (searched the PackageRef text and the launcher about text; found only the two goldens and the SDK golden).
- CI runs the test: `taskfiles/ci.taskfile.yml:82` calls `website:test`. `scripts/scoped_gate.py:1085-1094` routes `website/**` to the docs route but sends a `crates/**` doc-comment edit only to that crate's tests, so a worker's scoped gate does not run `schema-terms`. The scoped-gate route the plan calls optional is left out (reason under Risks).

### Step 1: Add the schema-terms test and fix the glossary test header
- Files: `website/tests/schema-terms.test.mjs`, `website/package.json`, `website/tests/glossary.test.mjs`
- Red first: `website/tests/schema-terms.test.mjs::no golden description or OCX-written key uses a form the glossary retired`: `assert.equal(hits.length, 0, report)` over every `description` and `summary` string in all `crates/ocx_schema/tests/golden/*.json` and every `properties` key (underscores turned into spaces) of the OCX-written documents (reports, errors, vendor-manifest, execution-record; the last has no hit today); red today because the 92 description hits listed above are in the committed goldens. The same file also holds green cases: a planted description and a planted key go red then green (copy `glossary.test.mjs:96-110`), and reader floors (descriptions read at least 3600, OCX-written keys read at least 1550, avoid forms at least 90, goldens read at least 14).
- Change: 1. Create the test with `matcher`, `maskProse`, an `ALLOWED` Map keyed `document:pointer` with a reason citing R11 and `adr_interface_freeze.md` (shape in the design: `["reports:/$defs/Bundle/properties/entrypoints", "R11 published metadata key; adr_interface_freeze.md#naming-rule"]`); fill the 10 `entrypoints` pointers listed in Facts (plus `entrypoints_dir` only if the owner answers so). 2. Add `tests/schema-terms.test.mjs` to the explicit list at `website/package.json:9`. 3. Rewrite the header of `website/tests/glossary.test.mjs:4-6`: generated pages stay skipped, and the Rust text that feeds the schema goldens is held by `schema-terms.test.mjs`. Keep `glossary.test.mjs:88` unchanged.
- Test: `cd website && node --test tests/schema-terms.test.mjs`
- Commit subject: `test(website): schema descriptions and OCX-written keys hold the glossary terms`

### Step 2: Reword the metadata, identity and launch descriptions
- Files: `crates/ocx_package/src/metadata/entrypoint.rs`, `crates/ocx_package/src/metadata/bundle.rs`, `crates/ocx_package/src/metadata/authoring.rs`, `crates/ocx_package/src/metadata/dependency.rs`, `crates/ocx_package/src/metadata/authoring/dependency.rs`, `crates/ocx_package/src/report.rs`, `crates/ocx_package/src/cascade/graph.rs`, `crates/ocx_package/src/cascade/apply.rs`, `crates/ocx_oci/src/package_ref.rs`, `crates/ocx_oci/src/pinned_package_ref.rs`, `crates/ocx_launch/src/launch.rs`
- Red first: the step 1 case `no golden description or OCX-written key uses a form the glossary retired`, run against goldens regenerated locally from the reworded sources; red until every comment listed in Facts for these files is reworded (the entrypoint, identifier, alias tag, integration namespace and Image Index forms of those files). It is also red on the committed goldens, which this step restores.
- Change: 1. Reword each listed doc comment or `json_schema!` description with the replacement terms; change doc text only, no identifier, no attribute, no serde name. 2. Regenerate locally the affected goldens (`cargo run -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json` for metadata, reports, vendor-manifest, errors, patch, project, project-lock) to run the test, then `git checkout` them before the commit. 3. Keep doc comments inside the `code-docs.md` caps.
- Test: `cd website && node --test tests/schema-terms.test.mjs` (after the local regeneration)
- Commit subject: `docs(schema): metadata, identity and cascade schema descriptions use the glossary terms`

### Step 3: Reword the report, record, config and CLI descriptions
- Files: `crates/ocx_package_manager/src/record/execution_record.rs`, `crates/ocx_project/src/activate.rs`, `crates/ocx_config/src/exec_state/types.rs`, `crates/ocx_cli/src/api/data/env.rs`, `crates/ocx_cli/src/api/data/package_cascade_repair.rs`, `crates/ocx_cli/src/api/data/path_kind.rs`, `crates/ocx_cli/src/api/data/pull_dry_run.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/shell_state.rs`, `crates/ocx_cli/src/api/data/warmed_paths.rs`, `crates/ocx_cli/src/command/launcher.rs`
- Red first: the same case, against locally regenerated goldens; red until the remaining hits are gone (OCI tier, deferred tool, floating tag, content digest, content store, toolchain home and tier, global tier, reconciler, materialised, index root, and the `launcher exec` about line `entrypoint`). Confirm with the step 2 result that the full count reaches 0.
- Change: 1. Reword each listed comment (anchors in Facts). 2. `command/launcher.rs:25` is clap help text that becomes the `cli.json` summary: change only `entrypoint` to `entry point`; no other help text moves. 3. Regenerate locally the goldens of cli, execution-record, project and reports, run the test and restore.
- Test: `cd website && node --test tests/schema-terms.test.mjs` (after the local regeneration)
- Commit subject: `docs(schema): report, record and config schema descriptions use the glossary terms`

### Step 4: Record the glossary tie in the website rules and the vocabulary page
- Files: `.claude/rules/subsystem-website.md`, `.claude/rules/docs-style.md`, `.claude/skills/docs/references/vocabulary.md`
- Red first: `.claude/tests/test_ai_config.py` has no case for this text (not established); the check is the grep `rg -n "schema-terms" .claude/rules/subsystem-website.md .claude/rules/docs-style.md .claude/skills/docs/references/vocabulary.md` printing three files, red (no output) today.
- Change: 1. `.claude/rules/subsystem-website.md:21`: the `tests/` row names `schema-terms` (and the already-running `stability-policy`) among the tests `website:test` runs. 2. `.claude/rules/docs-style.md` § Terms (:79-90): one bullet saying schema descriptions and OCX-written JSON keys hold the glossary, held by `website/tests/schema-terms.test.mjs`, published keys listed in its `ALLOWED` map. 3. `.claude/skills/docs/references/vocabulary.md`: a bullet under "The glossary" for the same rule, and fix row `render marker` (:10), which still says the file is `render_stamp.json` while phase 2 renamed it `render_marker.json`.
- Test: `task claude:tests`
- Commit subject: `chore: the website rules name the schema-terms test and the render marker file`

### Already done in earlier phases
- Key renames to glossary names landed: no `toolchain_home` key in any golden; the design count of 4 such keys is gone.
- The glossary row `stability-level` exists (`website/src/data/glossary.json`); not touched here.
- Nothing of the test, the `ALLOWED` map or the description rewording exists yet.

### Outside the file set
- `crates/ocx_schema/tests/golden/*.json` (nine kinds change), `crates/ocx_sdkgen/tests/golden/rust/types.rs` and `commands.rs`, the generated reference pages under `website/src/content/docs/reference/command-line/`: integration regenerates once; a step regenerates only to test and restores.
- `crates/ocx_schema/contract/ledger.toml`: 49 `doc` rows (reports 48, errors 1) are needed once the goldens are regenerated. The plan lists the file under D3; the phase 3 rule says it is regenerated at integration. Proposal: INT-3 appends the rows from the compat gate report. The file is hand-written, so the worker may hand it the row list: node pointer, `rule = "doc"`, reason "reworded to the glossary term; the meaning is unchanged".
- `scripts/scoped_gate.py`: not changed; see Risks.
- `crates/ocx_schema/tests/golden/surface.json` (G-SURFACE, new): if it carries summaries, the test reads it too because it globs the directory; G-SURFACE and D3 share no file.
- Files on the list that need no change: `crates/ocx_cli/src/api/data/` beyond the nine files named above; `crates/ocx_package/src/vendor.rs` (not found as a source of any hit; the vendor-manifest hits come from `report.rs`, `metadata/*` and `launch.rs`).

### Reversed decisions
- `website/tests/glossary.test.mjs:4-6`: old "Generated pages are skipped (their text comes from Rust help this lint cannot change)"; new: still skipped, and the Rust text that feeds the schema goldens is held by `schema-terms.test.mjs`.
- `.claude/skills/docs/references/vocabulary.md:10`: old "the file `render_stamp.json` ... keep their names"; new `render_marker.json`.
- `.claude/rules/subsystem-website.md:21` lists only `glossary`/`product-name`/`shell-session` as `website:test` members: new list adds `schema-terms` and `stability-policy`.

### Risks
- At the head of every step the committed goldens still hold the old text, so the real-golden case of `schema-terms` stays red in `task website:test` until integration regenerates the goldens. Proposal: accept it as the plan does for the compat gate (section 7), and have the worker prove each step green on regenerated goldens. The alternative, committing regenerated goldens in D3, collides with the rule that integration owns them.
- The 49 doc rows must name every root a pointer reaches (`ledger.toml:7-9`); not established which roots each of the 48 reports pointers reaches. The compat gate reports missing and stale rows.
- The scoped-gate route is left out: it needs a new branch in `scripts/scoped_gate.py` and a case in its self-test (`:1423-1455`), and CI already runs the test through `ci:lint`. Say so at integration.
- The theme matcher reads word boundaries and case; the counts above come from the real `matcher` run over `maskProse` output, but the worker should rerun the scan after each step because one reworded sentence can create a new hit (for example "entry point" next to a code span).
- `launcher exec` about text is clap help; STAB-HELP owned help text in phase 2 and is done. The word change moves `cli.json` and the SDK golden; a `semantic` row already covers the pointer.
- Not established: whether any unit test in the touched crates asserts the exact text of a reworded doc comment (searched the goldens and `test/`, not every `#[cfg(test)]` module).

Open question (answered by O21, which takes the `ALLOWED` option): the key `/$defs/VendorPackage/properties/entrypoints_dir` (vendor-manifest, unreleased, launch record read by `ocx_launch`) holds the avoid form. Options: add it to `ALLOWED` citing the on-disk directory name `entrypoints/`, or rename it (touches `launch.rs:82`, `record.rs`, the vendor writer, the golden, the launcher ABI). Recommendation: `ALLOWED`; a rename is a wire change outside this package.
## D5: Hand-written sweep: guides/

### Facts
- Scope is `website/src/content/docs/guides/` (32 `.mdx` files, all present at the head). The directory has no generated page. `vendor.mdx` and `move-to-config-v2.mdx` are NOT excluded any more: the exclusion in the package note applied only if F1 and F7 edited them. F7 did edit `move-to-config-v2.mdx` (many docs commits), but its `reason` key at `guides/move-to-config-v2.mdx:126` is still stale. F1 never touched the renamed words in `vendor.mdx`, so D5 owns `vendor.mdx:55`.
- Phases 1 and 2 already swept most of the directory. The consolidated rename table (old words from `research_interface_freeze_renames.md`) matched against the guides finds no hit for `cascade_tags_written`, `pinned_digest`, `already_present`, `would_fetch`, `requires_changed`, `aliases_written`, `tlog_index`, `rekor_log_index`, `bundle_digest`, `desc_status`, `render_stamp`, `toolchain_home`, `link_mode`, `written_size`, `paused_until`, `expires-in-days`, `login --no-verify`, any of the 24 old error slugs, or `pkg_root`. So the package's own red `rg` (plan section 6 D5 test_first) is already green; the real work is the residue below. `guides/update-tools.mdx:37,112,148` already say exit 88 for `--check`; `guides/roll-out-config-changes.mdx:76` already says `message`.
- `--no-verify` at `guides/verify-installs.mdx:115,152`, `declare-publishers.mdx:73`, `pin-signer-identity.mdx:141` is `package` verify's flag, which is not renamed (only `login --verify/--no-verify` became `--probe`). Not stale. No guide mentions `login --verify`.
- Stale report keys and statuses still in the guides (each checked against `crates/ocx_schema/tests/golden/reports.json` at the head):
  - `guides/verify-installs.mdx:143` writes `verified_by` twice. The key is now `signer_identities` (`reports.json` at `ConfigLayerOut`, `RuleSetOut`; row a159).
  - `guides/pin-signer-identity.mdx:119` writes `` `verified_by` ``. Same rename.
  - `guides/roll-out-config-changes.mdx:96` writes `deduplicated[]`. The key is `deduplicated_repositories` (`crates/ocx_cli/src/api/data/config_why.rs`, golden `ConfigWhyReport`; row a137). `pins[]` is still `pins`.
  - `guides/roll-out-config-changes.mdx:110` says each `config_layers[]` entry has a `drift` field that reads `unchanged`, `moved`, `unreachable` or `new`. The wire key is `status` (`crates/ocx_cli/src/api/data/config_update.rs:135` `#[serde(rename = "status")]`; row a122) and the values are `unchanged`, `moved`, `added` (`config_update.rs:111-118`; golden `LayerDrift`). `unreachable` is not a value of that enum at the head. The same sentence's "top-level `drift` flag" is correct (a plain boolean, `config_update.rs:65`).
  - `guides/move-to-config-v2.mdx:126` says a `blocked` successor has a `reason` key. `SuccessorOut` carries `status`, `source`, `message` (golden). Row a129.f7.
- Stale launch-record tag: `guides/vendor.mdx:55` ("JSON of kind `direct`") and `guides/stable-paths.mdx:70` ("JSON record of kind `package`"). The tag key is `type` (`crates/ocx_launch/src/launch.rs:47,165,175,186,411,419`). The glossary entry at `website/src/data/glossary.json` (`reference/glossary.md:71`) already says "the record's `type`". `guides/vendor.mdx:105` ("is of a kind the launcher does not run") is a plain-word use and can stay.
- Stale behaviour claims about an invalid `OCX_*` value (R28 and the env reference; every row below is `on_invalid = error` in `crates/ocx_schema/tests/golden/cli.json`, and `reference/environment.md:17` says "A public `OCX_*` boolean exits 78 naming the variable on any other value"):
  - `guides/install-options.mdx:66`: an unrecognized `OCX_NO_MODIFY_PATH` value "logs a warning and is read as `false`". `OCX_NO_MODIFY_PATH` is an `error` row, so it exits 78.
  - `guides/update-ocx.mdx:113`: "`[update]` never fails a command ... A bad value in an environment variable is logged at debug level." `OCX_NO_UPDATE_CHECK`, `OCX_UPDATE_CHECK_INTERVAL` (environment.md says "An invalid value exits 78"), `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE` are `error` rows. The config-file half of the sentence (warning that names the key) is not shown stale. Whether `config.toml` keys still never fail: not established.
  - Already correct: `guides/telemetry.mdx:97,99` (invalid `OCX_TELEMETRY` exits 78). `guides/telemetry.mdx:67` says "An invalid setting turns export off for that run"; it reads as about `[telemetry]` and the OTEL variables, not `OCX_TELEMETRY`. Not established as stale.
- Readers that already scan the guides: `test/lint/test_root_option_position.py` (all hand-written docs, floor `INVOCATION_FLOOR` 2400), `test/lint/test_deprecated_spellings.py` (reads the `removed` and `retired` rows of `cli.json`; it holds no renamed report key), `test/lint/test_doc_binding.py` (walkthrough pages only, none under guides), `test/lint/test_telemetry_docs.py` and `test/tests/test_telemetry_docs.py` (named guide telemetry pages), `test/lint/test_doc_project_toolchain.py` (`guides/project-toolchain.mdx`), `website/tests/glossary.test.mjs` (no `avoid` form in hand-written pages; guides pass today). None of them holds a renamed report key, so none can be red first. The guides carry no jq against a renamed key: the five `jq` lines (`project-toolchain.mdx:138-141`, `global-toolchain.mdx:168`, `install-options.mdx:237,411`) match the golden (`packages[].name`, `.candidates[].platform`, `.pinned_identifier`, `.closure.surface.interface.binaries`, `.toolchain_bin`, `.bootstrap.digest`, `.channel`).
- Checked and current: `update-tools.mdx:132,148` (`changes`, `unchanged`, `metadata_changed`; `upgrades`, `skipped`, `beyond_major`, `lock`; skip `reason` is kept on `SkippedBinding`), `clean-up.mdx:20` (kind `launcher`), `export-and-import.mdx:202-207` (`skipped_conflict`, `home_digest`), `patch-packages.mdx:82,89,120,122` (`ignored_statements[]`, `message`, `detail`, `unannotated_bases[]` at :91), `install-options.mdx:245` (`bootstrap.status`: `unchanged`, `pulled`, `would_pull`), `roll-out-config-changes.mdx:54` (`pause_ends_at`), `global-toolchain.mdx` and its script (`toolchain_tree`).
- Optional wording, not a stale key: `guides/export-and-import.mdx:207` says "the `tags` array of the report"; the golden has `ImportReport.items[]` rows holding `tags[]` with `home_digest`. Left to the worker's judgement.
- No red test exists today for any of this. The plan's red `rg` is green, so the red-first test is a new lint module (decided below) that bans the stale spellings found above.

### Step 1: Ban the stale report spellings in the guides and rewrite them
- Files: `test/lint/test_stale_report_spellings.py` (new), `website/src/content/docs/guides/verify-installs.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx`, `website/src/content/docs/guides/roll-out-config-changes.mdx`, `website/src/content/docs/guides/move-to-config-v2.mdx`
- Red first: `test/lint/test_stale_report_spellings.py::test_guides_hold_no_retired_report_spelling`: asserts the list of hits is empty. It reads every `*.mdx` under `website/src/content/docs/guides` (constant `SWEPT = ("guides",)`) and matches a table of regexes: `\bverified_by\b`, ``deduplicated\[\]``, `` `drift` field``, `` `reason` says``. Red today with five hit lines: `verify-installs.mdx:143`, `pin-signer-identity.mdx:119`, `roll-out-config-changes.mdx:96`, `roll-out-config-changes.mdx:110`, `move-to-config-v2.mdx:126`. The module also holds a positive control (the scanner run over a planted string must return a hit) and a reader floor (the scan must read at least 30 guide files), so a scanner that reads nothing cannot pass.
- Change:
  1. New lint module as above. It stays in `test/lint/` (no `ocx`, `registry` fixtures). Do not touch `test/LINT_FLOOR` (954 today): report the number of collected cases the module adds, measured with `uv run pytest lint/test_stale_report_spellings.py --collect-only -q`, in the return note; the integration step raises the floor (corrections, section 3).
  2. `verify-installs.mdx:143`: both `verified_by` become `signer_identities`.
  3. `pin-signer-identity.mdx:119`: `verified_by` becomes `signer_identities`.
  4. `roll-out-config-changes.mdx:96`: `deduplicated[]` becomes `deduplicated_repositories[]`.
  5. `roll-out-config-changes.mdx:110`: "Its `drift` field reads `unchanged`, `moved`, `unreachable` or `new`" becomes "Its `status` field reads `unchanged`, `moved` or `added`"; keep "a top-level `drift` flag".
  6. `move-to-config-v2.mdx:126`: `` `reason` says which version `` becomes `` `message` says which version ``.
- Test: `cd test && uv run pytest lint/test_stale_report_spellings.py -q` (then `uv run ruff check lint/test_stale_report_spellings.py`)
- Commit subject: `docs: the guides name signer_identities, deduplicated_repositories, the config layer status and the successor message`

### Step 2: Rewrite the launch-record tag and the invalid-variable statements
- Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/guides/vendor.mdx`, `website/src/content/docs/guides/stable-paths.mdx`, `website/src/content/docs/guides/install-options.mdx`, `website/src/content/docs/guides/update-ocx.mdx`
- Red first: `test/lint/test_stale_report_spellings.py::test_guides_hold_no_retired_report_spelling` (same test, regex table extended): adds `JSON (of|record of) kind`, `logs a warning and is read as` and `A bad value in an environment variable is logged at debug level`. Red today with four hit lines: `vendor.mdx:55`, `stable-paths.mdx:70`, `install-options.mdx:66`, `update-ocx.mdx:113`.
- Change:
  1. `vendor.mdx:55`: "JSON of kind `direct`" becomes "JSON whose `type` is `direct`".
  2. `stable-paths.mdx:70`: "JSON record of kind `package`" becomes "JSON record whose `type` is `package`".
  3. `install-options.mdx:66`: an unrecognized `OCX_NO_MODIFY_PATH` value exits 78 naming the variable (the sentence about "logs a warning and is read as `false`" goes; keep "An empty string is also `false`" only if `environment.md` still says an empty value is unset; read `reference/environment.md` at `OCX_NO_MODIFY_PATH` first, not read in full here).
  4. `update-ocx.mdx:113`: keep the config-file half (a bad key in `config.toml` warns and names the key, after the worker confirms it in `crates/ocx_config`); replace the environment half with "an invalid value in one of the `OCX_` variables exits 78 and names the variable", matching `reference/environment.md` at `OCX_UPDATE_CHECK_INTERVAL`. The bold lead "`[update]` never fails a command" is then wrong for variables; reword the lead to the config file only.
- Test: `cd test && uv run pytest lint/test_stale_report_spellings.py -q`, then `task website:test`
- Commit subject: `docs: the guides call the launch-record tag type and say an invalid OCX_ variable exits 78`

### Already done in earlier phases
- Phase 1 swept the renamed report keys and words in `install-options.mdx`, `project-toolchain.mdx`, `roll-out-config-changes.mdx`, `patch-packages.mdx`, `clean-up.mdx`, `export-and-import.mdx`, `update-tools.mdx`, `telemetry.mdx` (an invalid `OCX_TELEMETRY` exits 78).
- Exit 88 for a pending `--check` and the shell report key `toolchain_tree` are in `global-toolchain.mdx`, `roll-out-config-changes.mdx`, `update-ocx.mdx`, `move-to-config-v2.mdx`. The config upgrade statuses and the unreadable-successor cause exits are in `move-to-config-v2.mdx`.
- The Sigstore endpoint that does not resolve exits 75 in `self-hosted-sigstore.mdx`.
- `login --no-verify`, `--expires-in-days`, `pkg_root` and the 24 old slugs have no hit in the guides: nothing to do.

### Outside the file set
- `test/lint/test_stale_report_spellings.py` is shared with D6: D5 creates it with `SWEPT = ("guides",)`; D6 appends its directories (`explanation`, `integration`, `publishing`, `reference/env-composition.md`) and its own regexes. Proposed owner of the file: D5, D6 waits on D5's step 1 (or D6 creates it first and D5 extends it; one of the two must land first).
- `test/LINT_FLOOR`: both D5 and D6 raise it; the later commit rebases the number on the earlier one.
- D6 holds the same launch-record wording: `explanation/deferred-packages.mdx:29,70` ("of kind"), `explanation/toolchain-activation.mdx:112` ("of kind `toolchain`"), `explanation/toolchain-tree.mdx:44` ("kind `toolchain`"). Not touched here; DW.3 owns them.
- `reference/vendor-manifest.md` and every generated page under `reference/command-line/` and `reference/environment.md` belong to their code packages and to integration; D5 only reads `environment.md` for the wording of step 2.
- `crates/ocx_schema/tests/golden/*`, `crates/ocx_sdkgen/tests/golden`, `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_cli/src/exit/detail_rows.txt`: no D5 edit changes any of them. A new generated file: none.

### Reversed decisions
- none. (The package note's exclusion of `vendor.mdx` and `move-to-config-v2.mdx` is lifted only for the three lines named above; F1 and F7 left them stale.)

### Risks
- The carry-over names `test_doc_binding.py`, `test_deprecated_spellings.py` and `test_root_option_position.py` as gates for this package. They were not run in this brief (no pytest was run). They read the guides but hold no renamed report key, so they stay green unless a step edit adds a `ocx` invocation with a misplaced root flag; step 2 adds none.
- The new regex table can only catch spellings it lists. The ambiguous old names that still exist elsewhere in the surface (`package`, `status`, `paths`, `reason`, `error`, `detail`, `outcome`, `from`, `to`) were read by hand in the guides at the head; a later edit that reintroduces one is not caught.
- `unreachable` at `roll-out-config-changes.mdx:110` is not in the `LayerDrift` enum at the head. If an older host or another report still emits it, the worker should confirm with `crates/ocx_cli/src/api/data/config_update.rs` before deleting the word. Not established beyond that file.
- The `config.toml` half of `update-ocx.mdx:113` (bad key warns) was not checked in `crates/ocx_config`.
- `test/LINT_FLOOR` pins the lint case count; a miscount makes the floor test fail. The worker measures with `--collect-only`.
- The website docs have a prose lint (`task website:test`, `task website:check`); the gate needs `task website:build` first (carry-over lesson).
## D6: Hand-written sweep of explanation/, integration/, publishing/ and reference/env-composition.md

### Facts
- All four listed paths exist at commit 278b43c22: `website/src/content/docs/explanation/` (27 files), `integration/` (12), `publishing/` (18) and `website/src/content/docs/reference/env-composition.md` (372 lines). No file is missing.
- Method used to find stale text: (a) the old names of the consolidated rename table (`.claude/artifacts/research_interface_freeze_renames.md`, rows a000 to q14, s00 to s28); (b) every key or enum value present in `crates/ocx_schema/contract/baseline/*.json` and absent from `crates/ocx_schema/tests/golden/*.json` (57 names); (c) every backticked snake_case token and every quoted JSON key of the four paths checked against the goldens and the Rust sources; (d) the tombstones and `deprecated` rows of `crates/ocx_schema/tests/golden/cli.json` (`removed`, `retired`, `login --verify`, `login --no-verify`); (e) the exit-code and invalid-variable rulings (R7, R25 to R28, O5, O16).
- Rescan of every hand-written page (121 pages of `website/src/content/docs`, every subdirectory; `reference/command-line/` and `reference/environment.md` are generated and excluded) for 162 spellings: the old names of the rename table, the old status words and error slugs as backticked tokens, the old flag and variable names, `login --verify` and `--no-verify`, the old exit claims. The script's output is 268 hits: 46 are covered by a DW step, 222 are recorded below as correct. Hits that no step reached before the rescan are listed under "Found by the rescan".
- Result of (a) to (d): only the report-key, flag and slug hits listed under Step 1 (and "Found by the rescan") remain. No page in the four paths holds a removed command spelling (`ocx run`, `package describe`, `package info`), a renamed slug, `--expires-in-days`, `OCX_NO_COMPLETIONS`, `OCX_LOG`, or a root-flag position sentence that contradicts the seven global flags. `--global` stays root-only and `env-composition.md:86` is correct.
- Result of (e): six prose sites still say an invalid `OCX_*` value is ignored or warned about (Step 2). `reference/environment.md:17` and the rows at `:338`, `:370` say exit 78. `cli.json` `env` rows carry `on_invalid: error` for `OCX_OFFLINE`, `OCX_FROZEN`, `OCX_NO_VERIFY`, `OCX_JOBS`, `OCX_LAZY_MODE`, `OCX_LAZY_REPORT`, `OCX_TOOLCHAIN_ACTIVATE`, `OCX_TOOLCHAIN_PINNED`, `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE`, `OCX_UPDATE_CHECK_INTERVAL`. The source is `crates/ocx_env/src/vars.rs:45,266,275,284,295,310,369,389,399`. `test/tests/test_update_config.py:177` pins exit 78 for a bad `OCX_UPDATE_CHECK_INTERVAL`.
- Stale spellings found, each with the new spelling and its authority:
  - `publishing/build-and-push.mdx:162`: `aliases_written` becomes `default_tags_written` (`PushReport` in `crates/ocx_schema/tests/golden/reports.json`; rename row a205).
  - `explanation/cosign-parity.mdx:216`: `rekor_log_index` becomes `transparency_log_index` (`SignatureEntry`, rename row a224; golden key at `reports.json:9157`).
  - `publishing/attest-and-sbom.mdx:128`: `summary.verification` becomes `verification`. `SbomListingReport` now holds `status`, `verification`, `candidate_counts`, `attestations`, `refused` at its root (rename row c06_counts:x01; baseline held them under `summary`). The `summary` key of an entry is a different, unrelated object and stays.
  - `integration/registry-auth-recipes.mdx:109`: `ocx login ... unless you pass --no-verify` becomes `--no-probe`. `cli.json` marks `login --verify` and `--no-verify` hidden with a `deprecated` row (replacement `login --probe`, `login --no-probe`, removal 1.0.0). `crates/ocx_cli/src/command/login.rs:51` documents `--no-probe`. The `--verify` and `--no-verify` flags of `package sbom`, `package pull`, `package install` and the `index` commands are live and stay (`attest-and-sbom.mdx:112-118`, `cosign-parity.mdx:122-127`, `signing.mdx:140,144,463`, `launcher-forwarding.md:34`).
  - `explanation/integrations.md:81`: filter `.integrations[] | select(.namespace=="...")` becomes `.integration_key`; `:83` "same `namespace`" becomes "same `integration_key`". `IntegrationAttribution` now holds `integration_key`, `package`, `payload` (golden; the pass that renamed `reference/env-composition.md:181-192` left this page).
  - `publishing/announce.mdx:270` (exit table row 69): "dropped the connection after accepting it" is now exit 75 (O5, C-002 of the phase 2 plan; test `hangup_after_connect_transport_failure_maps_to_temp_fail` at `crates/ocx_cli/src/exit/ocx_announce.rs:637`). A proxy that refuses the tunnel with 407 is exit 80, slug `forge_proxy_auth_failed` (`ocx_announce.rs:660-675`, `reference/exit-codes.md:655`). Row 75 is at `:272`, row 80 at `:278`. A refused certificate and a 5xx other than 502, 503 and 504 stay at 69.
- Found by the rescan (an earlier pass missed them, and the claim that D6 had checked `signing.mdx`, `toolchain-tree.mdx` and `toolchain-render.mdx` was false). `verified_by` is a Rust field name only (`crates/ocx_config/src/chain_state.rs:60-61`, `#[serde(rename = "signer_identities")]`), so the persisted state key and the report keys are both `signer_identities` (rename rows a159.f7, a159.f8, a279; `reports.json` holds 7 `signer_identities` and no `verified_by`):
  - `explanation/signing.mdx:302,304,318`: `verified_by` becomes `signer_identities`. The page is new to DW.
  - `explanation/toolchain-render.mdx:65`: "present only on `cached` rows" becomes `unchanged`. `PullStatus` has `unchanged` and `would_pull` (`crates/ocx_cli/src/api/data/pull_dry_run.rs`; rename row a174). The page is new to DW.
  - `publishing/snapshot-tracks.mdx:155`: "Reported as `absent`" becomes `unchanged`. `PruneAction` has `Unchanged` (`crates/ocx_package/src/prune.rs`; rename row a169). The page is new to DW.
  - Launch-record wording "of kind" where the record key is `type` (`crates/ocx_launch/src/launch.rs`, `#[serde(rename = "type")]`): `explanation/deferred-packages.mdx:29,70`, `explanation/toolchain-activation.mdx:112`, `explanation/toolchain-tree.mdx:44` (the Description slot "its record: kind <code>toolchain</code>"). `toolchain-tree.mdx` is new to DW.
  - Clean report kind `launchers` where the kind is `launcher` (`CleanKind::Launcher` writes "launcher", `crates/ocx_cli/src/api/data/clean.rs:38`; `guides/clean-up.mdx:20` already says `launcher`): `explanation/toolchain-tree.mdx:94`, `explanation/deferred-packages.mdx:124`.
  - Outside every pipeline: `website/src/data/glossary.json` (row `shim`, "record kind `deferred`"); the generated `reference/glossary.md` follows it. This is INT-3 item 1, not a worker file.
- Recorded as correct by the rescan, with the reason and the anchor that proves the key still exists:
  - `format_version` in `explanation/local-index.mdx:58,94`, `explanation/public-index.mdx:50,69`, `guides/serve-an-index.mdx:22,26`: the key of the index `config.json` (a different document from any report). Anchor: `IndexFormatConfig` in `crates/ocx_index/src/wire.rs`.
  - `guides/update-tools.mdx:146` `up_to_date`: a skip reason value of the update report, still live (`crates/ocx_cli/src/command.rs:315`).
  - `explanation/signing.mdx:156,317` `expires`: names the old key on purpose.
  - `integration/proxy-and-ca.mdx:226`, `explanation/managed-configuration.md:231,235`, `guides/self-hosted-sigstore.mdx:132`, `reference/configuration.md:112,807`: config-file values, not variables; they are the controls that must stay unmatched.
  - `guides/export-and-import.mdx:153`: `OCX_BLOB_DIR` carries `on_invalid = default` in `cli.json`, so warn and skip is correct.
  - `explanation/signing.mdx:122`, `explanation/toolchain-activation.mdx:130`, `guides/update-ocx.mdx:71`: a log level or a rule about a failed check, no `OCX_*` value named.
  - `guides/self-hosted-sigstore.mdx:160`: the trusted-root ladder (absent file falls through, unreadable fails).
  - `explanation/project-toolchain.md:149`, `reference/env-composition.md:222`, `explanation/shell-consent.mdx:41`: the plain word "deduplicated".
  - `explanation/deferred-packages.mdx:31,86` `kind` of `package` or `shim`: the located-package row key `kind` (`PathKind`, `crates/ocx_cli/src/api/data/path_kind.rs`).
  - The generic backticked words (`current`, `pinned`, `index`, `registry`, `source`, `scope`, `version`, `root`, `present`, `packages`, `detail`, `error`, `outcome` and the rest of the list in the script): read by hand. Each names a key of another document (config, `ocx.toml`, a patch rule, the execution record, the launch record) or is a plain word; none is a renamed report key. Exit 69 for a dropped connection survives only at `publishing/announce.mdx:270` (DW.3).
  - The script and its output are scratch files, not in the tree. The check that keeps the result is the file-scoped rows of DW.1 to DW.4 in `test_stale_report_spellings.py`.
- Invalid-variable prose (Step 2): `explanation/configuration.mdx:137` (says only four variables are refused and "every other boolean variable logs a warning and uses its default"; `reference/environment.md:17` says a public `OCX_*` boolean exits 78 and only a foreign one such as `CI` warns); `explanation/toolchain-activation.mdx:27` (`OCX_TOOLCHAIN_ACTIVATE` "warns on stderr and falls through ... exit 0"), `:145` ("parse leniently, on purpose") and `:147` (unparseable value "warns and falls through"; the contrast with the `ocx.toml` keys is argued from that); `explanation/deferred-packages.mdx:56` and `:104` (`OCX_LAZY_MODE` and `OCX_LAZY_REPORT` "ignored with a warning"); `integration/github-actions.mdx:165` (`OCX_JOBS` negative or non-numeric "ignored with a warning"; `environment.md:338` says exit 78); `explanation/managed-configuration.md:156` (claims the three `[update]` variables never fail a command; only the config-file value is ignored, `test_update_config.py:278` section "A config value that cannot be honoured warns and never fails").
- Not stale, checked: `integration/proxy-and-ca.mdx:226` (managed-tier path-form `extra_ca_certs` is a config value, not a variable); `integration/unattended-ci.mdx:102` (`CI_PIPELINE_CREATED_AT` is a foreign variable, stays lenient); `explanation/signing.mdx:156,317` (names the old `expires` key on purpose); `integration/proxy-and-ca.mdx:27,125` (refused certificate stays 69); `integration/scripts-and-json.mdx:64` (already says an invalid `OCX_*` exits 78); jq paths at `github-actions.mdx:183`, `editors.mdx:38`, `scripts-and-json.mdx:21,52,91`, `cosign-parity.mdx:165`, `records-and-sbom.mdx:41` (all match the goldens).
- Optional wording only, no key is wrong: `reference/env-composition.md:166` ("declare the same namespace") and `:196` ("namespaces within one package's contribution") name the integration key as a "namespace" in prose. The same page's row-shape list uses `integration_key`. Change both for consistency; the word "namespace" is kept where it means an OCI namespace.
- Readers of these pages: `website/tests/glossary.test.mjs` (avoid forms in hand-written text), `website/tests/stability-policy.test.mjs`, `test/lint/test_docs_quality_gate.py` (declaration, page type, sentences of 25 words or fewer), `test/lint/test_deprecated_spellings.py` (only the `login --verify` and `login --no-verify` token pairs, and `removed` rows; it does not see "pass `--no-verify`" in prose, which is why the `registry-auth-recipes.mdx` hit survives), `test/lint/test_root_option_position.py` (reads `ocx ...` invocations in these pages; none changes), `task website:check` (links, needs a built site). `test/lint/test_doc_binding.py` covers only pages under `getting-started/` and pages with a `<<< @/_scripts/` transclusion; none of the four paths has one, so it does not read them. No acceptance module and no doc script reads these sentences.
- Code comments link to anchors in two edited pages: `crates/ocx_cli/src/options/pinned.rs:16,27` (`toolchain-activation/#pinned`), `lazy_mode.rs:18` (`deferred-packages/#deferred-tools-ladder`), `lazy_report.rs:19` (`deferred-packages/#deferred-tools-report`). Headings stay untouched.

### Step 1: Rename the stale report keys, the launch-record tag, the login flag and the announce exit rows
- Files: `test/lint/test_stale_report_spellings.py`, `website/src/content/docs/publishing/build-and-push.mdx`, `website/src/content/docs/explanation/cosign-parity.mdx`, `website/src/content/docs/publishing/attest-and-sbom.mdx`, `website/src/content/docs/integration/registry-auth-recipes.mdx`, `website/src/content/docs/explanation/integrations.md`, `website/src/content/docs/publishing/announce.mdx`, `website/src/content/docs/reference/env-composition.md`, `website/src/content/docs/explanation/signing.mdx`, `website/src/content/docs/explanation/toolchain-render.mdx`, `website/src/content/docs/explanation/toolchain-tree.mdx`, `website/src/content/docs/publishing/snapshot-tracks.mdx`, `website/src/content/docs/explanation/deferred-packages.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`
- Red first: `test/lint/test_stale_report_spellings.py` (created by DW.1) gets file-scoped rows `(file, pattern, why)` for the 18 hit lines below; each row names one page, so a control line on another page stays unmatched. Red because the pages carry the old spellings. The term search below stays as a second check. Run from the repository root: `grep -rnE -w -e 'aliases_written|rekor_log_index|summary\.verification' website/src/content/docs/{explanation,integration,publishing} website/src/content/docs/reference/env-composition.md` plus `grep -rnE 'select\(\.namespace|same `namespace`|dropped the connection after accepting|checks the credential against the registry first unless you pass `--no-verify`' website/src/content/docs/{explanation,integration,publishing}`. Today it prints 3 plus 4 lines (build-and-push:162, cosign-parity:216, attest-and-sbom:128, integrations:81 and :83, announce:270, registry-auth-recipes:109); red because the pages still carry the old spellings. Extend the first pattern with the other released old names of the rename table (for example `bundle_digest`, `pinned_digest`, `already_present`, `would_fetch`, `requires_changed`, `registry_default`, `with_names`, `toolchain_home`): today they print nothing, which is the expected green control.
- Change:
  1. `publishing/build-and-push.mdx:162`: `aliases_written` to `default_tags_written`.
  2. `explanation/cosign-parity.mdx:216`: `rekor_log_index` to `transparency_log_index`.
  3. `publishing/attest-and-sbom.mdx:128`: "The listing's own `summary.verification` field" to "The listing's own `verification` field".
  4. `integration/registry-auth-recipes.mdx:109`: `--no-verify` to `--no-probe`.
  5. `explanation/integrations.md:81` and `:83`: `namespace` to `integration_key`.
  6. `publishing/announce.mdx:270`: drop "dropped the connection after accepting it," from the 69 row; add "or the connection broke after it was established" to the 75 row at `:272`; add "or a proxy refused the request for want of credentials" to the 80 row at `:278`. Keep sentences at 25 words or fewer.
  7. `reference/env-composition.md:166` and `:196`: say "integration key" where the prose means the declared key (optional, see Facts).
  8. `explanation/signing.mdx:302,304,318`: `verified_by` to `signer_identities`.
  9. `explanation/toolchain-render.mdx:65`: `cached` to `unchanged`. `explanation/toolchain-render.mdx:60` already prints `would_pull`.
  10. `publishing/snapshot-tracks.mdx:155`: `absent` to `unchanged`.
  11. Launch record: `deferred-packages.mdx:29,70`, `toolchain-activation.mdx:112` and `toolchain-tree.mdx:44` say "whose `type` is" and not "of kind"; the HTML Description slot of `toolchain-tree.mdx:44` keeps its markup.
  12. Clean report kind: `toolchain-tree.mdx:94` and `deferred-packages.mdx:124` say `launcher`.
  The edits of `deferred-packages.mdx` and `toolchain-activation.mdx` come first in this chain; DW.4 then edits other lines of the same two pages.
- Test: `cd test && uv run pytest lint/test_stale_report_spellings.py lint/test_docs_quality_gate.py -q`, then `uv run ruff check lint/test_stale_report_spellings.py`, then `task website:test` once at the end of Step 2. Also rerun the two grep commands above: both must print nothing.
- Commit subject: `docs: the explanation, integration and publishing pages name the renamed report keys, the launch-record type, login --no-probe and exit 75 for a dropped forge connection`

### Step 2: Say that an invalid OCX_* value exits 78 on the pages that still say it is ignored
- Files: `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/explanation/toolchain-activation.mdx`, `website/src/content/docs/explanation/deferred-packages.mdx`, `website/src/content/docs/integration/github-actions.mdx`, `website/src/content/docs/explanation/managed-configuration.md`
- Red first: no test reads these sentences; the red check is `grep -rnE 'ignored with a warning|parse leniently|never fails a command either|logs a warning and uses its default|falls through to the next rung' website/src/content/docs/{explanation,integration}`. Today it prints `deferred-packages.mdx:56,104`, `configuration.mdx:137`, `toolchain-activation.mdx:145,147` (and `:27` for "falls through to the next rung, exit 0"), `github-actions.mdx:165`, `managed-configuration.md:156`, and also `proxy-and-ca.mdx:226` and `managed-configuration.md:231,235` (config values, not variables; they stay and are the control for what must keep printing). Red because the pages contradict `reference/environment.md:17`, `:338`, `:370` and `vars.rs`.
- Change:
  1. `configuration.mdx:137`: replace the "depends on the variable" paragraph with the rule of `environment.md:17`: a public `OCX_*` boolean outside both lists exits 78 and names the variable; a boolean owned by another tool such as `CI` logs a warning and uses its default. Keep the sentence on what the four named variables switch if it still adds meaning, and keep the anchor `\{#env-overrides\}`.
  2. `toolchain-activation.mdx:27`: `OCX_TOOLCHAIN_ACTIVATE` with an unrecognized value now exits 78 like the `ocx.toml` key (`environment.md:778`); remove "deliberately not symmetric".
  3. `toolchain-activation.mdx:145-147`: replace "parse leniently, on purpose" and the CI-image rationale with the new rule: case-insensitive, no trimming, an empty value reads as unset, an unparseable value exits 78 naming the variable (`OCX_TOOLCHAIN_PINNED` too, `environment.md` row "An unparseable value exits 78"). Keep the anchor `#pinned` of the page intact.
  4. `deferred-packages.mdx:56` and `:104`: "ignored with a warning" becomes "exits 78 naming the variable" (`environment.md:370` for `OCX_LAZY_MODE`). `OCX_LAZY_REPORT` is read inside the shim process: state only what a test or the variable row proves (see Risks).
  5. `github-actions.mdx:165`: a negative or non-numeric `OCX_JOBS` exits 78 naming the variable (`environment.md:338`).
  6. `managed-configuration.md:156`: keep "an invalid value in the `[update]` file section is ignored and the next source applies"; say that an invalid `OCX_SELF_UPDATE`, `OCX_TOOLCHAIN_UPDATE` or `OCX_UPDATE_CHECK_INTERVAL` exits 78 (`test_update_config.py:177`). Keep the closing reasoning only where it still holds.
- Test: `task website:test` (glossary and avoid forms, product name, stability policy) and `cd test && uv run pytest lint/test_docs_quality_gate.py -q`. The checks `task website:build` then `task website:check` (links and anchors) belong to the integration gate.
- Commit subject: `docs: the configuration, toolchain and deferred-package pages say an invalid OCX_* value exits 78`

### Already done in earlier phases
- `explanation/signing.mdx` and `explanation/storage.mdx` carry `expires_at`, `highest_expires_at` and `--expires-in`; `explanation/toolchain-tree.mdx` and `toolchain-render.mdx` carry `render_marker.json` and `toolchain_tree`. These keys are current. The pages are not clean: the rescan found other stale lines on `signing.mdx`, `toolchain-render.mdx` and `toolchain-tree.mdx` (see "Found by the rescan"), and DW.3 owns them.
- `explanation/cosign-parity.mdx:165,176` use `.packages[0].digest` and "`digest` reports the image index digest". The package list named these lines as red; they are green. `explanation/toolchain-render.mdx:60` prints `would_pull` (green), but `:65` still says `cached`. Only `registry-auth-recipes.mdx:109` of the four lines named in the package list is still red.
- `--check` exit 88 and "a check that cannot run fails by cause" in `integration/unattended-ci.mdx:48,59`, `integration/github-actions.mdx:141`, `explanation/project-toolchain.md`, `integration/editors.mdx`.
- `publishing/maintain-patches.mdx` (`unannotated_bases`, new report keys), `integration/scripts-and-json.mdx` (`retryable`), `reference/env-composition.md:181-192` (`integration_key`), launch-record pages `deferred-packages.mdx`, `entry-points.mdx`, `launcher-forwarding.md`, `toolchain-activation.mdx`, `shell-consent.mdx`, `shell-integration.mdx`, `publishing/attest-and-sbom.mdx` claimed-pin sentence.

### Outside the file set
- `website/src/content/docs/guides/**`: package D5 owns the same sweep for guides (including `guides/vendor.mdx` exception). The two packages share the term list in `.claude/artifacts/research_interface_freeze_renames.md` and no file.
- `website/src/data/glossary.json` (row `shim`) and the generated `website/src/content/docs/reference/glossary.md`: INT-3 item 1 rewords the row and regenerates the page.
- Generated files: none changes. All four paths are hand-written; `reference/environment.md` and `reference/exit-codes.md` are generated and already carry the new text.
- `website/src/content/docs/reference/exit-codes.md`, `reference/environment.md`, `reference/machine-interface.md`: generated or owned by D1/D2/D4; read-only authority for D6.
- Glossary avoid forms on these pages belong to D3 only where they sit in schema descriptions; `website/tests/glossary.test.mjs` already runs over hand-written pages in `task website:test`.

### Reversed decisions
- Site `explanation/toolchain-activation.mdx:27,145,147`: old "OCX_TOOLCHAIN_ACTIVATE and OCX_TOOLCHAIN_PINNED are lenient on purpose: an unparseable value warns and falls through, exit 0; a typo in an exported variable should not take every project down". New: an unparseable value exits 78 naming the variable (R7, R28; `OCX_TOOLCHAIN_ACTIVATE` and `OCX_TOOLCHAIN_PINNED` carry `on_invalid: error` in `cli.json`).
- Site `explanation/configuration.mdx:137`: old "only four variables are refused, every other boolean warns and uses its default". New: every public `OCX_*` boolean is refused with exit 78; only a variable owned by another tool is lenient.
- Site `publishing/announce.mdx:270`: old "a dropped connection after accept is exit 69". New: exit 75 (O5); proxy 407 is exit 80 (R26, O11).
- Site `integration/registry-auth-recipes.mdx:109`: old `--no-verify` on `login`; new `--no-probe` (hidden alias stays until 1.0).

### Risks
- Not established: whether `OCX_TOOLCHAIN_ACTIVATE` and `OCX_LAZY_REPORT` exit 78 in the per-prompt hook and in the launcher shim process. The carry-over notes say a bad `RUST_LOG` makes every command exit 78, "the prompt hook included", but no test for the other two variables was read. Word `toolchain-activation.mdx:37-39` (the hook reads `ocx.toml` leniently) and `deferred-packages.mdx:104` only as far as `environment.md` and `test/tests/test_env_strict.py` prove; do not add a claim about the hook or the shim.
- Not established: `test_env_strict.py` was not read in full; it lists `OCX_JOBS` (line 17) and a table of variables and commands. Check which variables it drives before citing it in a commit body.
- Not established: whether `integration/proxy-and-ca.mdx` should say a 407 from the proxy exits 80. No sentence there says otherwise today, so Step 1 adds nothing to that page.
- The stale-name search is a term list, not a test. A later rename can leave a new hit; the INT-3 gate "the D5 and D6 term search finds nothing" depends on running the search with the same list. No reader in `test/lint` would catch the survivors.
- `test_docs_quality_gate.py` fails any sentence over 25 words and any declaration finding on a changed page; the longer rewrites in Step 2 need that check before the commit.
- `website:check` link and anchor results were not run (needs `task website:build` first); Step 2 keeps every heading and anchor of the edited pages.
- Phase 3 package X-CAND changes the exit of a project candidate fetch; none of the four paths documents that exit today (`registry_unreachable` appears on none of them), so there is no dependency. No D6 step depends on G-SURFACE, G-LANE, D3, D5, G-RELRULE, CLI-PH or SIGN-CARRY.
## G-RELRULE: Contract ADR amendment and release rule

### Facts
- Both listed files exist at 278b43c22: `.claude/artifacts/adr_ocx_interface_contract.md` (600 lines) and `.claude/rules/workflow-release.md` (162 lines). Neither has been amended since the series began (last ADR commit is the 2026-11-23 env-meaning decision, line 343).
- ADR sites that change. Metadata block `:13-15` (Supersedes / Amends / Superseded By; no "Amended by" line). Contract-scope table `:259-264`: the row `metadata, config, project, project-lock, patch, execution-record | existing | unchanged | ... | no` is the row the design calls "line 264". Baseline rotation `:289-297`: line 293 already says rotate copies the tag's goldens, but the section names no rotate-all rule, no rotation-only check and no release sequence. Representation subset `:307-317`: says "Anything else | not allowed (lint L17)", states nothing about the reports root type, `format: uint*` or `x-extensible-enum`. Env contract "Retired names" sentence `:340`; Flag renames section text `:426` (heading `:424`).
- The freeze ADR already records the supersession of those two sites in its table `.claude/artifacts/adr_interface_freeze.md:358-359` (":340 exit 78 applies to every public variable with a grammar" and ":426 the removal release is 1.0.0"). It also states the second lane and the rotation rule at `:346-352` ("Gates") and the root type as plan correction 7 (`:244`). The contract ADR has no back reference to any of it.
- Release rule today: the only contract text is one sentence at `.claude/rules/workflow-release.md:145` ("After the tag exists, `task contract:rotate TAG=vX.Y.Z` rotates the contract baseline and clears the ledger."), after the "Workflow: Release Ceremony" section (`:119-143`). It states no five-step contract sequence. The rule's `paths:` frontmatter (`:1-8`) lists only release files; no change needed there.
- Five-step release sequence to write (design, element 8; plan section 9 steps 5-6): (1) `task release:prepare` judged against the v0.6.8 baseline with the ledger intact; (2) owner dispatches `release.yml` (tag v0.7.0); (3) `task contract:rotate TAG=v0.7.0` as its own commit; (4) `crates/ocx_schema/contract/KNOWN-MISSES.md` reviewed in the same pull request; (5) dispatch `verify-deep.yml` (it runs the deep cases of `test/lint/test_contract_baseline.py`). `.github/workflows/verify-deep.yml` exists (`workflow_dispatch` at `:8`), so `test_workflow_filenames_match_disk` (`.claude/tests/test_ai_config.py:1020-1052`) will resolve the name.
- Supporting facts the amendment cites, all landed in phase 0: rotate-all (`taskfiles/contract.taskfile.yml:44-52`, stages every `tests/golden/*.json` of the tag, writes `RELEASE`, truncates the ledger at `[[break]]`); rotation-only check (`scripts/contract_rotation_check.py`, wired at `.github/workflows/basic-repo.yml:47-51`; no `task contract:rotation:check` exists, the job calls the script); ledger union merge (`.gitattributes:25`); class table (`crates/ocx_schema/contract/contract.toml`, direction/class per document, `baseline/RELEASE` is v0.6.8); `KNOWN-MISSES.md` exists; uint equivalence (`crates/ocx_sdkgen/src/compat.rs:136-145`, tests `:1314-1332`); `x-extensible-enum` allowlisted (`crates/ocx_sdkgen/src/subset.rs:47`) and emitted (`crates/ocx_schema/src/reports.rs:189`); reports root `type: object` and `required: [schema_version]` (`reports.rs:124-125`, golden confirmed).
- Not landed, so the amendment must not state it as fact: the input-direction differ (codes B09, B10; `Direction` enum) has no code in `compat.rs`; design says it may land in 0.7.x. The second lane itself (`scripts/contract_lane.py`, `taskfiles/contract.taskfile.yml` task `lint`, `crates/ocx_schema/contract/lane/`) is G-LANE and does not exist yet (`contract/` holds baseline, conformance, contract.toml, exemptions.toml, KNOWN-MISSES.md, ledger.toml only).
- Readers: `.claude/tests/test_ai_config.py:1020` (only checks workflow names in the release rule); `.claude/artifacts/` is skipped by the stale-reference sweep (`:228-229`); `crates/ocx_schema/contract/exemptions.toml` cites `adr_ocx_interface_contract.md#open-questions` and `#waivers-and-exemptions` (`:7`, `:15`): keep those two headings unchanged. Later lane files will cite this ADR by anchor: the new headings below are those anchors.
- D7 owns `.claude/rules/subsystem-interface-contract.md` (IC-08 and the rest of the shrink); G-RELRULE does not touch it, although the design's WP11 listed it.

### Step 1: Amend the contract ADR and write the release rule
- Files: `.claude/artifacts/adr_ocx_interface_contract.md`, `.claude/rules/workflow-release.md`, `.claude/tests/test_ai_config.py`
- Red first: `.claude/tests/test_ai_config.py::TestContractReleaseRule::test_release_sequence_and_adr_amendment`: reads the rule and the ADR and asserts (a) the rule contains a section "Contract baseline at a release" naming, in order, `release:prepare`, `release.yml`, `contract:rotate TAG=v0.7.0`, `KNOWN-MISSES.md`, `verify-deep.yml`; (b) the ADR holds the headings `### Two lanes`, `### Rotate-all`, and the string `adr_interface_freeze.md` within the "Retired names" bullet and within the "Flag renames" section; (c) the contract-scope table has no row ending `| unchanged | existing ADR rules | no |`. Red today because none of those strings exist (rule `:145` is one sentence; ADR `:264` still says `no`).
- Change:
  1. ADR Metadata (`:13-15`): add `**Amended by:** adr_interface_freeze.md` naming the contract scope, rotation, subset and the two supersessions (keep `Superseded By: —`).
  2. ADR contract-scope row (`:264`): change the Gated cell to "from the v0.7.0 baseline, by class (`contract.toml`)" for `metadata`, `config`, `config-v2`, `project`, `project-lock`, `patch`, `patch-v2`, `execution-record`, `vendor-manifest`, `index`; add one line that state files under `OCX_HOME` are not an interface and carry no class.
  3. ADR "Baseline rotation" (`:289-297`): add `### Rotate-all` (rotation copies every `tests/golden/*.json` at the tag and inherits nothing from the old baseline; the baseline holds `RELEASE` plus the tag's goldens; only a commit with subject `chore(contract): rotate the baseline to <tag>` that touches only `baseline/**` and `ledger.toml` may change `baseline/`, enforced by `scripts/contract_rotation_check.py` in `basic-repo.yml`; ledger rows merge by union).
  4. ADR new `### Two lanes` after "Versioning and the bump rule": the Rust gate in `ocx_sdkgen` keeps break authority against the release baseline; the script lane (`task contract:lint`, `surface_lint.py` and `schema_lint.py` under `.claude/skills/cli-json-reference/checks`) lints naming and shape only, runs in ratchet mode through a shrink-only known-findings file, and never judges a break; document classes come from one file, `contract.toml`. Word it to match what G-LANE builds (see Risks).
  5. ADR "Representation subset" (`:307-317`): add rows or lines for the reports root (`type: object`, `required: [schema_version]`, never `anyOf`; the subset and the generator refuse `anyOf`), `format: uint*` read as `minimum: 0` by the differ, and `x-extensible-enum: true` beside `x-ocx-enum` as an allowlisted annotation.
  6. ADR supersede lines at the two sites: after the "Retired names" bullet (`:340`) add "Superseded in part by `adr_interface_freeze.md` § Supersedes and amends: exit 78 on an invalid value applies to every public variable with a grammar." After the "Flag renames" text (`:426`) add "Superseded in part by `adr_interface_freeze.md` § Supersedes and amends: the removal release is 1.0.0." Leave the original sentences standing.
  7. Release rule: replace the sentence at `:145` with a section "Contract baseline at a release" holding the five numbered steps from Facts, a line that step 3 is an owner act and its own commit, and a line that a rotation commit is the only one allowed to touch `baseline/` (the PR check enforces it).
  8. `.claude/tests/test_ai_config.py`: add `TestContractReleaseRule` after `TestReleaseImplementation` (`:1020`).
- Test: `uv run --directory .claude/tests pytest test_ai_config.py -k TestContractReleaseRule -q`
- Commit subject: `chore(contract): the interface-contract ADR records the two lanes and rotate-all, and the release rule holds the baseline sequence`

### Already done in earlier phases
- Rotate-all in `taskfiles/contract.taskfile.yml:44-52`, the rotation-only commit check (`scripts/contract_rotation_check.py`, `.github/workflows/basic-repo.yml:47-51`), the ledger union merge (`.gitattributes:25`), the class table `crates/ocx_schema/contract/contract.toml`, `KNOWN-MISSES.md`, the uint equivalence (`compat.rs:136-145`), the `x-extensible-enum` allowance (`subset.rs:47`) and the reports root type (`reports.rs:124-125`) are code; only their ADR and rule text is missing, so they get no code step.
- The freeze ADR already records the two supersessions and the gate rules (`adr_interface_freeze.md:346-359`); the contract ADR only gains the back references.

### Outside the file set
- `.claude/rules/subsystem-interface-contract.md`: D7 (IC-08 `_bytes`, rule shrink).
- `.claude/rules/subsystem-taskfiles.md:23`: the `contract:` row still says rotate copies three goldens plus `vendor-manifest.json` (stale since rotate-all). G-LANE edits this file for `contract:lint`; propose G-LANE as sole owner and also corrects that sentence.
- `crates/ocx_schema/contract/lane/exemptions.toml` (G-LANE, G-CASES): cites this ADR by the anchors added here (`#two-lanes`, `#rotate-all`) and the freeze ADR pins.
- `test/lint/test_contract_baseline.py:22-36` and `taskfiles/contract.taskfile.yml:1-7` comments: correct as they stand; no change.
- Generated files: none altered.

### Reversed decisions
- `.claude/artifacts/adr_ocx_interface_contract.md:340`: "Invalid values on hardening variables ... exit 78" becomes "every public variable with a grammar" (supersede line, original text kept).
- `.claude/artifacts/adr_ocx_interface_contract.md:426`: "removal release named" in the next minor window becomes removal release 1.0.0 (supersede line).
- `.claude/artifacts/adr_ocx_interface_contract.md:264`: the six persisted documents "no" gate becomes gated from the v0.7.0 baseline by class.
- `.claude/rules/workflow-release.md:145`: "rotates the contract baseline and clears the ledger" becomes the five-step sequence.

### Risks
- (Settled by "Orchestrator corrections", section 2: RR runs in wave 1 and uses the fixed names.) G-LANE is not landed: the "Two lanes" text names `task contract:lint`, `lane/known-findings.json` and the wrapper before they exist. Land G-RELRULE after G-LANE or write the text from the design and let G-LANE adjust it; the step's test does not check the file names, only the headings.
- Inserted ADR lines shift line numbers; the freeze ADR cites `:340`, `:426` and `:264` as pre-amendment lines (it also names the sections), so the citations stay readable but not exact. Not established whether any other file cites those line numbers (searched `.claude/artifacts`, `.claude/rules`, `crates/ocx_schema/contract`: only the freeze ADR).
- The input-direction differ (B09, B10) is not built; the amendment must say persisted input documents are listed and rotated, not that their breaks are gated, matching `KNOWN-MISSES.md` ("Persisted TOML documents in the Rust gate").
- The design's step 2 ("owner tags") differs from the real mechanism: release is a workflow dispatch (`workflow-release.md:121-129`); the sequence text uses the dispatch.
- Not established: whether `task claude:tests` has other assertions about ADR headings; only `test_ai_config.py` was read for them.
## X-CAND: The candidate fetch of the project resolver classifies a registry failure by cause

### Facts
- All three listed files exist. Only `crates/ocx_project/src/resolve.rs` must change; `error.rs` and `crates/ocx_cli/src/exit/ocx_project.rs` need no production change (see below).
- `candidate_fetch_error` is at `crates/ocx_project/src/resolve.rs:558`. After the policy-block check (`:559`) and the trust-refusal check (`:571`) it sends every other failure to `RegistryUnreachable` through `project_err_from_client` (`:574`). It has one caller: `fan_out_candidates` (`:542`), which has one caller: `resolve_to_platforms` (`:529`), after `retry_fetch` succeeded (`:527`). So the path is reachable only when the digest fetch worked and the manifest fetch then failed.
- `retry_fetch` (`:624`) already classifies through `classify_client_error` (`:757`) into `ClientFailure` buckets (`:719`): `Auth` gives `ProjectErrorKind::AuthFailure` (`:678`), `ProxyAuth` gives `ProxyAuthFailure` (`:686`), `NotFound` gives `TagNotFound` (`:694`), `Transient` and `Other` give `RegistryUnreachable` (`:664` to `:711`). `classify_client_error` also looks inside `SourceWalkFailed` and the `source()` chain, so it works on the `crate::Error` that `candidate_fetch_error` receives.
- Exit codes come from the kind, already pinned: `AuthFailure` is 80 `registry_auth_failed` (`crates/ocx_project/src/error.rs:550`), `ProxyAuthFailure` is 80 `registry_proxy_auth_failed` (`:565`), `RegistryUnreachable` is 69 `registry_unreachable`, except that a `ClientError::RegistryTransient` source delegates to 75 `registry_transient` (`registry_unreachable` fn, `:707`). The exit-chain block already asserts all four (`crates/ocx_cli/src/exit/ocx_project.rs:346` to `:384`, test `project_details_name_the_cause_that_decides_the_code`). So O16 needs no new kind, slug or row: the transient and "anything else" cases already give 75 and 69 once the error reaches `RegistryUnreachable`; only the auth and proxy cases are wrong today (69 instead of 80).
- No test drives a failing candidate fetch. `ManifestMock` (`resolve.rs:1393`) fails only `fetch_manifest_digest` (`with_transient_digest_failures`, `:1420`, used `:1453`); its `fetch_manifest` (`:1440`) always succeeds and counts calls in `manifest_calls` (no accessor today; `digest_call_count` at `:1427` is the model). `MockIndex` (`:1221`) scripts only the digest call, so it cannot reach the candidate path. The phase 2 pattern to copy: `resolve_lock_proxy_refusal_no_retry_is_a_proxy_auth_failure` (`:1732`) matches `ProjectErrorKind::ProxyAuthFailure` and asserts the call count is 1; `classify_tests` (`:843`) pins the buckets and already covers `ProxyAuthRefused` behind a mirror (`:921`).
- Readers of `candidate_fetch_error`: none outside `resolve.rs` (grep over `crates`, `test`, `website/src`, `.claude/rules` found no other mention). Acceptance coverage of 407 is `test/tests/test_proxy_registry.py` (pull path). An acceptance case that answers the digest request and then 407s the manifest request is not established and is not needed; the unit test covers the seam.
- Docs: `website/src/content/docs/reference/exit-codes.md:661` already lists `registry_proxy_auth_failed`; no page states the candidate fetch exits 69. No change.
- Open point in O16: it names auth, proxy, transient and "anything else stays 69". It does not say what a `NotFound` bucket does on the candidate fetch (the first fetch gives `TagNotFound`, 79). Following O16 literally, `NotFound` stays `RegistryUnreachable` (69) here: the digest fetch just succeeded, so a not-found manifest is a race, not a missing tag. See open question in Risks.

### Step 1: Classify the candidate fetch failure by cause
- Files: `crates/ocx_project/src/resolve.rs`
- Red first: `crates/ocx_project/src/resolve.rs` (test module) `resolve_lock_candidate_proxy_refusal_is_a_proxy_auth_failure`: `resolve_lock` over a `ManifestMock` whose `fetch_manifest` returns `ClientError::ProxyAuthRefused` must return `crate::Error::Project(pe)` with `pe.kind` matching `ProjectErrorKind::ProxyAuthFailure { .. }`, and `manifest_call_count()` is 1 and `digest_call_count()` is 1 (no retry). Red today because `candidate_fetch_error` returns `RegistryUnreachable`. Sibling `resolve_lock_candidate_auth_failure_is_an_auth_failure` (`ClientError::Authentication`, kind `AuthFailure`) is red for the same reason. Green guards written first and passing from the start: `resolve_lock_candidate_transient_fault_stays_registry_unreachable` (`ClientError::RegistryTransient`, kind `RegistryUnreachable` whose source downcasts to `RegistryTransient`, so the chain gives 75) and `resolve_lock_candidate_other_fault_stays_registry_unreachable` (`ClientError::InvalidManifest`, kind `RegistryUnreachable`, 69). Prove the guards can go red by temporarily mapping everything to `AuthFailure` before the fix; restore.
- Change:
  1. Test seam (superseded by the corrections section 5: the four tests live in the new `crates/ocx_project/tests/candidate_fetch.rs` over a small `IndexImpl` fake, and `resolve.rs` gets only the production change; the text below is the brief's original and stays for the reasoning): give `ManifestMock` (`:1393`) a field `candidate_failure: Option<Arc<dyn Fn() -> ClientError + Send + Sync>>` (a builder `with_candidate_failure`, and `manifest_call_count()` beside `digest_call_count` at `:1427`); `fetch_manifest` (`:1440`) returns `Err(f().into())` when set, after counting the call. `ClientError` is not `Clone`, hence the factory.
  2. Add the four tests above next to `resolve_lock_proxy_refusal_no_retry_is_a_proxy_auth_failure` (`:1732`) or in the V2 section near `:2869`.
  3. In `candidate_fetch_error` (`:558`), after the policy-block and trust-refusal checks, `match classify_client_error(&err)` (`:757`, the classifier `retry_fetch` uses; it also walks `SourceWalkFailed` and the `source()` chain). The `ClientFailure` buckets (`:719`: `Transient`, `Auth`, `ProxyAuth`, `NotFound`, `Other`) map as follows. `Auth` builds `ProjectErrorKind::AuthFailure` (`error.rs:550`, exit 80, `registry_auth_failed`). `ProxyAuth` builds `ProjectErrorKind::ProxyAuthFailure` (`error.rs:565`, exit 80, `registry_proxy_auth_failed`). `Transient`, `NotFound` (O22) and `Other` keep `ProjectErrorKind::RegistryUnreachable` (`error.rs:574`; a `RegistryTransient` source gives 75, anything else 69). `project_err_from_client` (`:1042`) is only the wrapper that takes a closure building the kind, so each arm still passes through it to wrap the source; it carries no classification. No retry loop (the candidate fetch is not retried today and O16 does not ask for it).
  4. Update the doc comment of `candidate_fetch_error` (`:556`): it now says the failure is classified by cause like `retry_fetch`, policy and trust refusals first. Update the comment in `retry_fetch` at `:703` only if it still reads as "the safest answer" for both sites (it does; leave it).
- Test: `cargo test -p ocx_project resolve_lock_candidate`
- Commit subject: `fix(project): a proxy refusal or rejected credentials on the candidate fetch exits 80, not 69`

### Already done in earlier phases
- The slugs and kinds: `registry_proxy_auth_failed` and `ProjectErrorKind::ProxyAuthFailure` (`crates/ocx_project/src/error.rs:565`), the exit-chain assertions (`crates/ocx_cli/src/exit/ocx_project.rs:346` to `:384`), the `ClientFailure::ProxyAuth` bucket and its `classify_tests` (`resolve.rs:686`, `:861`, `:921`), the first-fetch test (`:1732`), and the website exit-code row (`website/src/content/docs/reference/exit-codes.md:661`) all landed in phase 2 (R26). Nothing of that gets a step.

### Outside the file set
- `crates/ocx_project/src/error.rs`: no change; kinds and rows exist.
- `crates/ocx_cli/src/exit/ocx_project.rs`: no change; the exit-chain block already pins every kind this fix produces. A worker may add nothing there.
- Generated files: none altered. Slugs and exit rows exist, so `crates/ocx_cli/src/exit/detail_rows.txt`, the errors golden, the SDK golden and the ledger do not move.
- `crates/TEST_TARGET_MAP.toml` (`ocx_project_test`, `cases = 487`, `:199`): four new test functions raise the count to 491. The phase 2 note says these rows were raised by counting added tests, not read from a Bazel run; integration owns the row and should do the same and say so. `crates/NEXTEST_FLOOR` was not raised in phase 2 either; integration decides.
- Plan sentence for O16: the phase 3 plan records O16 (carry-over input); not a worker file.

### Reversed decisions
- Site: `crates/ocx_project/src/resolve.rs:556` doc comment and the body of `candidate_fetch_error`. Old statement: a `fetch_candidates` failure other than a policy or trust refusal is `RegistryUnreachable`. New statement: it is classified by cause like `retry_fetch` (O16): authentication 80, proxy refusal 80 under `registry_proxy_auth_failed`, transient 75, anything else 69. No test, rule file or ADR row pins the old behaviour (searched `crates`, `test`, `.claude/rules`).

### Risks
- Open question (answered by O22, which keeps 69): a `NotFound` bucket on the candidate fetch. Recommended: keep 69 as O16 literally says (race after a successful digest fetch). The alternative is `TagNotFound` (79) like the first fetch; it would need one more test.
- Not established: whether `Index::fetch_manifest` wraps a `ClientError` so that `classify_client_error` misses it on this path. The existing `retry_fetch` tests feed the same `ClientError.into()` shape through the same function, and the new tests exercise the candidate path with the same shape, so a miss would show as a red test.
- Not established: any registry-level acceptance case for a 407 on the manifest GET only.
- The `ManifestMock` change touches 12 existing uses (`grep` count in `resolve.rs`); the new field defaults to `None`, so they are unaffected.
## SIGN-CARRY: Two review carry-overs under the signing code

### Facts
- `crates/ocx_oci/src/endpoint.rs:231-233`: `resolve_sigstore_url_with_rules` is `pub` and carries a 3-line doc block: "[`resolve_sigstore_url`] with injected proxy rules, since a test cannot safely mutate `HTTPS_PROXY`." plus an `# Errors` section ("As [`resolve_sigstore_url`].").
- Its callers: `endpoint.rs:226` (`resolve_sigstore_url`, passes `&crate::ssrf::proxy_rules()`), test sites at `endpoint.rs:621,671,722,1294`, and one non-test caller `crates/ocx_sign/src/sign/oidc_ambient_inline.rs:94`, which passes a `rules` parameter handed down from its own caller.
- `crate::ssrf::proxy_rules()` is at `crates/ocx_oci/src/ssrf.rs:459` and returns `Arc<ProxyRules>`; `&proxy_rules()` derefs to the `&ProxyRules` the function takes.
- Doc caps (`.claude/rules/code-docs.md`, rule 13): 10 lines, or 15 on a public item in a library-kind package. The block is far under both; one added line is safe. Whether `ocx_oci` is classed library-kind is not established, and it does not matter at this length.
- `crates/ocx_sign/src/sign/rekor.rs`: `send_failure` is defined at line 269 and called at exactly two sites, `post_once` (line 199, a POST) and `existing_entry` (line 229, a GET). Both build the request from `ocx_oci::endpoint::sigstore_http_client()` and end in `.send().await.map_err(send_failure)?`. Dropping either `map_err` leaves the other, so the dead-code lint stays quiet.
- A loopback 407 proxy test for a real Rekor call is NOT feasible with the existing helpers. `RekorClient` (line 33, only field `url: Url`) always uses `sigstore_http_client()` (`endpoint.rs:56-70`), a process-wide `OnceLock` client built with `crate::ssrf::proxy_rules()` read from the environment. There is no injection seam, and `endpoint.rs:231` itself says a test cannot safely mutate `HTTPS_PROXY`. Adding a client seam to `RekorClient` is a larger change than the wrapper.
- The existing 407 helper is `refused_by_a_407_proxy` at `crates/ocx_sign/src/sign/error.rs:409` (`#[cfg(test)]`, built on `ocx_test_support::net::serve_canned`, `crates/ocx_test_support/src/net.rs:30`). It returns a `reqwest::Error` from a client built with `reqwest::Proxy::all`. The current test `a_proxy_407_on_a_rekor_request_is_an_authentication_failure` (`rekor.rs:338-342`) calls `send_failure` on that error directly, so it proves the classifier but not that a call site routes through it. Fulcio (`fulcio.rs:107,202,214-218`) and the ambient OIDC fetch (`oidc_ambient_inline.rs:146,182,198-202`) have the same shape; fulcio has one call site, and the OIDC file's one call site is guarded by its own name. Neither needs a change.
- Decision for the planner: take the wrapper (one call site), not the proxy test. A wrapper that takes the `reqwest::RequestBuilder` is testable with the existing helper: a test builds the request from a proxied client (as `error.rs:409-419` does, but returning the builder) and asserts the wrapper returns `SignErrorKind::ProxyAuthRefused`.

### Step 1: Say that a caller outside tests passes the process proxy rules
- Files: `crates/ocx_oci/src/endpoint.rs`
- Red first: none possible; a doc line has no failing test. The check is that the crate still builds and the existing endpoint tests stay green. Red today because: not applicable.
- Change:
  1. `endpoint.rs:231-233`: after the first doc line add one line: "Outside tests pass `crate::ssrf::proxy_rules()`, as [`resolve_sigstore_url`] does." Keep the `# Errors` section; the block stays under 6 lines.
- Test: `cargo test -p ocx_oci --lib endpoint::tests`
- Commit subject: `chore(oci): the proxy-rules variant of the Sigstore URL check says callers outside tests pass the process rules`

### Step 2: Route both Rekor requests through one sender
- Files: `crates/ocx_sign/src/sign/rekor.rs`
- Red first: `crates/ocx_sign/src/sign/rekor.rs`::`a_proxy_407_on_either_rekor_request_is_an_authentication_failure` (in `mod tests`, next to the test at line 338): build a request with a client that uses `reqwest::Proxy::all` to a `ocx_test_support::net::serve_canned(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")` address, `.get("https://sigstore.invalid/")` without sending, pass the builder to the new `send` and assert `matches!(result, Err(SignErrorKind::ProxyAuthRefused))`. Red today because `send` does not exist (compile error). The compile-red is accepted: the existing test at line 338 (`a_proxy_407_on_a_rekor_request_is_an_authentication_failure`, which calls `send_failure` on `refused_by_a_407_proxy()`) stays and covers the classifier's behaviour. So that the new test can also fail on behaviour once it compiles, it asserts on the wrapper's result for the 407 request (`matches!(result, Err(SignErrorKind::ProxyAuthRefused))`), and the step first writes `send` as a stub that returns `SignErrorKind::TransparencyLogUnreachable` for any failure, sees the assertion fail, and then classifies through `send_failure`. The 407 builder is test-local, since `refused_by_a_407_proxy` returns the error, not the builder; a small shared helper in `sign/error.rs` returning the builder is the alternative, and the planner may prefer it if the worker finds the duplication to be more than four lines.
- Change:
  1. Add `async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, SignErrorKind>` beside `send_failure` (line 269): `request.send().await.map_err(send_failure)`. One doc line: the one place a Rekor request is sent, so the failure classification cannot be dropped from one call site.
  2. `rekor.rs:193-199` (`post_once`): replace `.send().await.map_err(send_failure)?` by `send(<builder>).await?`.
  3. `rekor.rs:225-229` (`existing_entry`): same.
  4. `send_failure` stays a private function used once; its existing test stays.
- Test: `cargo test -p ocx_sign --lib sign::rekor::tests`
- Commit subject: `refactor(sign): both Rekor requests are classified by one sender, so a proxy 407 cannot lose its authentication exit at one of them`

### Already done in earlier phases
- The 407 classification itself: phase 2 added `ProxyAuthRefused`, `send_failure` in `rekor.rs:269-283` with the 407 branch, `sigstore_proxy_auth_failed` and the exit-80 test at `crates/ocx_cli/src/exit/ocx_sign.rs:92-94`. This package adds no classification.

### Outside the file set
- `crates/ocx_sign/src/sign/fulcio.rs`, `crates/ocx_sign/src/sign/oidc_ambient_inline.rs`: one call site each; no change.
- `crates/ocx_sign/src/sign/error.rs`: only if the planner picks the shared builder helper (Step 2 alternative).
- `crates/TEST_TARGET_MAP.toml` (`ocx_sign_test` row at line 313) and `crates/NEXTEST_FLOOR`: one test function added in `ocx_sign`; the phase 2 note says these counts were not read from a Bazel run. Integration owns any raise.
- No generated file changes: no schema golden, SDK golden, ledger, reference page or `detail_rows.txt` is touched.

### Reversed decisions
- None. The phase 2 pin, the 407 test calling `send_failure` directly (`rekor.rs:338`), stays valid.

### Risks
- Not established: whether the code-docs ratchet baseline counts the new doc line; the block stays well under every cap, so no rise is expected.
- The wrapper test proves the sender classifies, not that `post_once` and `existing_entry` call the sender; with one call site left, removing `send` leaves `send_failure` unused, which the dead-code lint then reports. That is the guard the carry-over asked for.
- Not established: `cargo test -p ocx_sign --lib` filter timing; no build was run for this brief.
- No dependency on other phase 3 packages; both files are touched by no other package.

## TRUST-WARN: warn on stderr about an unknown key in a `[trust]` table of `ocx.toml`

Anchors are at commit 278b43c22. Nothing was built or run; every claim about serde behavior comes from reading code and the vendored crate source. Anything not read is marked "not established".

### Facts

1. `ocx.toml` is read by two separate parses, not one.
   - The full parse is `ProjectConfig::from_str_with_path` (`crates/ocx_project/src/config.rs:480`). It reads into `RawProjectConfig` (`config.rs:261`, `deny_unknown_fields`), whose field `trust: Option<ocx_trust::TrustConfig>` (`config.rs:293`) is the one tolerant subtree. Every other table is strict, so only `[trust]` can hold an ignored key. All loaders reach it through `from_path` / `from_toml_bytes_with_path` / `from_toml_str`: `status`, `lock`, `exec`, `env`, `shell state`, `toolchain drift`, the launcher shim, the mutators (`mutate.rs:126`, `document.rs:42`) and others.
   - The trust-only parse is `ocx_trust::policies_from_ocx_toml` (`crates/ocx_trust/src/lib.rs:942`). Its one production caller is `project_trust_policies` (`crates/ocx_cli/src/command/package_sign_common.rs:502-526`), used by `ocx package verify` and `sign`. It never builds a `ProjectConfig`. This is the path where a misspelled `builder` or signer key actually weakens a policy, so a warning in `config.rs` alone would miss `package verify`.
2. The tolerant types (all in `crates/ocx_trust/src/lib.rs`) and the keys each reads:
   - `TrustConfig` (`:34`): `policy`.
   - `TrustPolicy` (`:266`): `scope`, `builder`, `signers`. `system_locked` is `serde(skip)`, so a written `system_locked` is an ignored key and must warn. That is correct, and it is the security boundary named at `:289`.
   - Scope table, `ScopeSpec` hand-written `visit_map` (`:114-160`): `include`, `exclude`. Other keys are dropped through `IgnoredAny` (`:150`). A scope given as a string has no keys.
   - `SignerSpec` (`:366`) is `#[serde(tag = "kind")]`. The `keyless` arm (`KeylessMatcher`, `:315`) reads `kind`, `identity`, `identity_regexp`, `oidc_issuer`, `claims`, `sigstore`. The `key` arm (`KeyMatcher`, `:390`) reads `kind`, `key`, `key_pem`, `sigstore` (the last only to be refused, `:440`, so it is known even though its schema node is skipped).
   - `claims` is `BTreeMap<String,String>`: its keys are user-chosen and must never warn.
   - There is no `[sigstore]` table below `[trust]`. `[sigstore."<host>"]` is a top-level `config.toml` table; in `ocx.toml` it is a strict-root error already.
3. An unknown `kind` today is `SignerSpec::Unknown` (`:380`, `#[serde(other)]`): it accepts nobody, a sibling signer keeps working, and a policy with only unknown signers fails closed with `TrustPolicyError::NoUsableSigner` (`:486-505`). Leave it. The detector must skip the keys of an unknown-kind entry, since they belong to a newer OCX. Limit to name: a misspelled `kind` beside valid siblings narrows silently and is not reported.
4. The published schema does not catch these typos. `project.json` carries no `additionalProperties: false` on `TrustConfig`, `TrustPolicy` or `KeyMatcher` (read from the golden). So the comment at `crates/ocx_trust/src/lib.rs:365` ("The `JsonSchema` derive carries signer typo detection into the published schema") is false. It is a `//` line comment, not a doc comment, so no schema text and no golden moves when it changes.
5. Other readers of the same types, none of which may warn in this phase:
   - User and system `config.toml` and the managed payload go through `ocx_config` (`loader.rs:1157,1727,1947`) into `TrustConfig`. They never call project code.
   - `ocx config test` previews a candidate payload with `serde_ignored` (`crates/ocx_package_manager/src/managed_config/preview.rs:45`) and already reports its own advisory `unknown_keys` field. It is untouched.
6. How OCX prints a warning today. A library crate calls `ocx_util::diagnostic_warn!` (`crates/ocx_util/src/diagnostics.rs:31`). The macro logs at WARN, or at DEBUG while `App::run` has set the quiet switch for an environment-evaluation command (`crates/ocx_cli/src/app.rs:151`, `is_env_evaluation_command` at `:516`: `exec`, `env`, `shell state`, `launcher shim`, `direnv export` and others). Rule: `.claude/rules/subsystem-cli.md` line 219 says a new static warning on those paths uses the macro, not `log::warn!`. That covers the per-prompt and per-tool-call hazard. Precedent in a library: `crates/ocx_config/src/loader.rs:559-580` (`[facts]` warnings) with `ocx_config::terminal::escape_for_terminal` on each name. `ocx_cli`'s `sanitize_for_terminal` is only a wrapper over that function (`api/data.rs:107`), and a `warn!` never passes the `main.rs` boundary, so the escape happens at the call site. The acceptance precedent for stderr text is `test/tests/test_config_v2.py:1403` (`stderr.count(...) == 1`).
7. "Once per process" has no helper for warnings. The one process-wide flag is `UNREADABLE_NOTICED` (`crates/ocx_cli/src/app/context.rs:1797`, an `AtomicBool` swap). `ProjectConfig` is parsed several times per process (a mutator parses, re-renders, then parses again at `document.rs:42`), so a process-wide `Mutex<BTreeSet<String>>` keyed by file, table path and key is needed.
8. Compare (a) walk the TOML against known-key lists with (b) `serde_ignored`.
   - `serde_ignored` 0.1.14 is already a workspace dependency (`Cargo.toml:113`, used only by `ocx_package_manager`), so the license and deps rules are already met. Its edge would only be new to `ocx_trust`/`ocx_project` and to `scripts/crate_map.toml` and Bazel (`all_crate_deps`) reading `Cargo.toml`.
   - It cannot see inside an internally tagged enum, which is exactly `SignerSpec`. serde buffers the map into `Content` before choosing the arm, and the `Content` re-read never calls the wrapper's `deserialize_ignored_any` (callback at `serde_ignored/src/lib.rs:447`). So a typo like `identiy` would not be reported. This is inferred from serde's design and the crate source, not run (no cargo build allowed here). Its own code comment at `Cargo.toml:107-112` also says the ordinary loader must never gain it.
   - It would also have to replace the loader's parse call, and it gives no path for `package verify`, which uses the trust-only parse. Pick (a).
9. Chosen design (a). Detector `ocx_trust::unknown_keys` works on a `toml::Value` of the `trust` node and returns `Vec<UnknownKey { table: String, key: String }>`; for example `table = "trust.policy[0].signers[1]"`. It is deterministic: `toml::Table` is a `BTreeMap` (no `preserve_order` in `Cargo.lock` or `Cargo.toml`). The reader and its types stay unchanged, so no schema golden, ledger row or reference page moves. Known lists live beside the types and are tied to them by a test that serializes a fully populated value of each type and compares field names, using an exhaustive struct literal so a new field is a compile error in the test (Step 1).
10. Where it runs. One function `ocx_project::warn_unknown_trust_keys(path, text)` does detect, escape, dedupe and `diagnostic_warn!`. Two call sites: the end of `ProjectConfig::from_str_with_path` (after every refusal, so a refused file does not warn too), and `project_trust_policies` after the file is read. Only a file that parses is reported. A file that fails to parse already exits 78. No new field on `ProjectConfig`, so `PartialEq`, `Clone`, the declaration hash and the schema are unchanged.
11. Message, one line per key, no value. Form: `<path>: unknown key `<key>` in `<table path>` is ignored`. An empty path (`from_toml_str`) reads `ocx.toml`. Path, table and key all go through `escape_for_terminal`. At most 10 lines per file, then one line `<path>: N more unknown keys in `trust` tables are ignored`, so a 64 KiB file of junk cannot flood stderr. Exit code, stdout and `--format json` are unchanged (logging is stderr only). The warning is plain text, not an interface.
12. Documentation. The hand-written page is `website/src/content/docs/guides/pin-signer-identity.mdx`, section "Policy fields", line ~161: "Unknown keys are ignored like everywhere else in `config.toml`." It is the page the generated reference (`reference/project-file.md`, `## trust`) links to as its "See". DW owns it (DW.1).

### Step 1: Detect unknown keys in the trust tables and correct the schema comment

- Files: `crates/ocx_trust/src/unknown_keys.rs` (new, with an inline `#[cfg(test)] mod tests`), `crates/ocx_trust/src/lib.rs`.
- Red first: `unknown_keys::tests::a_policy_key_outside_the_known_set_is_reported`. Assert `unknown_keys(&trust_value("[[trust.policy]]\nscope = \"a\"\nbuider = \"x\"\nsigners = []\n"))` equals `[UnknownKey { table: "trust.policy[0]", key: "buider" }]`. Red because the module does not exist (compile failure); the worker first adds a stub that returns an empty vector so the assertion is what fails. Same file, one test per table kind: `a_key_directly_under_trust_is_reported` (`polcy`), `a_scope_table_key_is_reported` (`trust.policy[0].scope`, `excludee`), `a_keyless_signer_key_is_reported` and `a_key_signer_key_is_reported` (`trust.policy[0].signers[1]`, `identiy` / `keypem`), `system_locked_is_reported`. Negative controls: `claims_keys_are_never_reported`, `known_keys_are_silent` (every known key at every level), `an_unknown_kind_entry_is_skipped`, `a_key_signer_may_carry_sigstore_to_be_refused`. Tie: `known_key_lists_match_the_serialized_fields`, which builds one of each of `TrustConfig`, `TrustPolicy`, `ScopeSpec::Set`, `KeylessMatcher` (non-empty `claims`, `sigstore` set), `KeyMatcher` with an exhaustive struct literal, serializes it, and asserts the sorted key set equals the detector's list. The `KeyMatcher` list adds `sigstore` (skip_serializing) and the signer lists add `kind`, with a one-line comment why.
- Change:
  1. Create `crates/ocx_trust/src/unknown_keys.rs`: `pub struct UnknownKey { pub table: String, pub key: String }` and `pub fn unknown_keys(trust: &toml::Value) -> Vec<UnknownKey>`. Walk `trust` → `policy[i]` → `scope` (table only) → `signers[j]`. Dispatch on the entry's string `kind`: `"keyless"` and `"key"` use their lists; any other or missing `kind` is skipped. A non-table node at any level is skipped silently (the reader reports it). `pub fn unknown_keys_in_ocx_toml(text: &str) -> Vec<UnknownKey>` parses the text into a table, takes `trust`, and returns empty on a parse error.
  2. `lib.rs` module list (`:17-21`): add `pub mod unknown_keys;`.
  3. `lib.rs:365`: replace the false comment with: the published schema is open (no trust node sets `additionalProperties: false`), so it flags no typo; the deserializer stays tolerant for fleet forward-compatibility and `unknown_keys` reports a project file's typos instead.
  4. `.claude/artifacts/adr_trust_policy.md`. Present text, lines 162 to 166 at `278b43c22`: "The **entry** carries `#[serde(deny_unknown_fields)]` (matches `PackageSettings` / `RegistryDefaults` precedent — typos fail fast). The **container** (`[trust]` table) does **not** `deny_unknown_fields` (forward-compat, mirrors `Config` root)." The shipped `TrustPolicy` (`crates/ocx_trust/src/lib.rs`, the struct with the comment "Every field is optional so an entry from a newer ocx degrades to its known parts") carries no such attribute, and line 29 of the same record already says so about the sketch. Rewrite the two sentences to say that neither the entry nor the container denies unknown fields (fleet forward compatibility), and that a typo in a project `ocx.toml` is reported by a stderr warning and not refused. A grep is the check: `rg -n 'typos fail fast' .claude/artifacts/adr_trust_policy.md` prints one line before and none after. The sketch at line 187 stays: line 29 marks it superseded.
  5. `crates/ocx_schema/src/docs/render.rs`. Present text, line 378 at `278b43c22`, the `intro` of the page `reference/project-file.md`: "Keys of `ocx.toml`, from the published project schema. An unknown key is a parse error (exit 78), so `config.toml`-only keys such as `[shell]`, `[update]` and `toolchain_dir` are refused here." Reword it so that the error holds except in a `[trust]` table, where OCX ignores the key and warns on stderr. The test that pins the intro: none exists (the intro text appears only in `render.rs` and in the generated `website/src/content/docs/reference/project-file.md`). Add `the_project_file_intro_names_the_trust_tables_as_the_exception` to `crates/ocx_schema/tests/docs.rs` (the file that already renders every page, `generated_texts_state_the_frozen_behaviour`), red because the intro names no exception. The generated page is INT-3's (`task website:reference:generate`). Both files join TW.1 and the TW row; no other pipeline owns either.
- Test: `cargo test -p ocx_trust --lib unknown_keys`, then `cargo test -p ocx_schema --test docs the_project_file_intro`
- Commit subject: `chore(trust): list the keys of each trust table and correct the statements that claimed schema typo detection`

### Step 2: Warn once per process about unknown trust keys when `ocx.toml` is loaded

- Files: `crates/ocx_project/src/trust_keys.rs` (new, inline tests), `crates/ocx_project/src/lib.rs` (`mod trust_keys;` and a `pub use` of `warn_unknown_trust_keys`, near `:19-51`), `crates/ocx_project/src/config.rs` (one call).
- Red first, in `trust_keys::tests`: `a_misspelled_builder_names_file_table_and_key` asserts `trust_key_notices(Path::new("proj/ocx.toml"), "<policy with buider>")` equals `["proj/ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored"]`. Also `the_notice_never_holds_a_value`, `an_escape_sequence_in_a_key_is_escaped` (key `"a\u{1b}[2Jb"` shows `\u{1b}`), `an_empty_path_reads_ocx_toml`, `more_than_ten_keys_end_in_one_summary_line`, `a_notice_already_seen_is_not_repeated` (drives the pure dedupe helper over a `BTreeSet<String>` passed in), `a_clean_trust_table_yields_no_notice`. Add to `config.rs` tests `a_misspelled_trust_key_still_parses` (`from_toml_str` is `Ok`, `trust_policies().len() == 1`, so the reader stays tolerant). Red because `trust_keys` does not exist (stub returns empty first).
- Change:
  1. `trust_keys.rs`: `pub fn trust_key_notices(path: &Path, text: &str) -> Vec<String>` (pure: detect via `ocx_trust::unknown_keys::unknown_keys_in_ocx_toml`, escape with `ocx_config::terminal::escape_for_terminal`, cap at 10 plus the summary). `pub fn warn_unknown_trust_keys(path: &Path, text: &str)`: filter through a process-wide `static SEEN: Mutex<BTreeSet<String>>` (key is the whole line), then `ocx_util::diagnostic_warn!("{line}")` per new line.
  2. `config.rs` `from_str_with_path`, directly before the final `Ok(Self { .. })` (`~:546`, the struct that ends with `trust: raw.trust` at `:554`): `super::trust_keys::warn_unknown_trust_keys(&path, s);`. `path` is only moved inside early-return error branches above and borrowed by `validate_package_keys`, so it is still available there.
- Test: `cargo test -p ocx_project --lib trust_keys`
- Commit subject: `feat(project): warn on stderr when a [trust] table of ocx.toml holds a key OCX ignores`

### Step 3: Warn on the verify path and prove it end to end

- Files: `crates/ocx_cli/src/command/package_sign_common.rs`, `test/tests/test_status.py`, `test/tests/test_trust_policy.py`, `test/tests/test_trust_policy_signers.py`.
- Red first: `test/tests/test_trust_policy.py::test_project_policy_with_a_misspelled_builder_warns_and_still_verifies`, beside `test_project_tier_ocx_toml_policy_match_passes` (`:173`): same signed package, `_policy_block(..., builder=...)` with the key text-replaced to `buider`. Assert exit 0, `stderr.count("unknown key `buider` in `trust.policy[0]`") == 1`, and stdout equal to a control run with `builder` spelled right (which has no such line). Red because the verify path reads the file through `policies_from_ocx_toml` and never calls the warning. The `test_status.py` case is written first as well: `test_status_warns_once_on_an_unknown_trust_key`: `ocx init` project, append the typo'd policy, run `--format json status` twice; exit 0, stdout equal to the control with `builder` spelled right, exactly one notice on stderr. It is green already after Step 2 (status loads through `ProjectConfig::from_path`, `command/status.rs:37`), so it guards stdout and exit code; say so in the commit body. The O34 case is `test_status.py::test_exec_logs_an_unknown_trust_key_at_debug_and_prints_nothing`: the quiet switch is a process-wide static (`crates/ocx_util/src/diagnostics.rs`), so a unit test that sets it would reach every other test of its binary, and no crate under `ocx_project` has a log-capturing helper; an acceptance case reads the real level decision. It builds a project with the typo through the module's own helper, runs `ocx exec` with `sys.executable -c "print('child')"` as the child, and asserts exit 0, stdout equal to the child output and no "unknown key" on stderr (the quiet list is `leaf_evaluates_environment` in `crates/ocx_cli/src/app.rs`, which holds `Exec`, `ShellState`, `LauncherExec`, `LauncherShim`, `Env`, `PackageEnv`, `PackageExec`, `DirenvExport`, `SelfActivate` and `ShellCompletion`). Its control runs the same project with the root `--log-level debug` and finds the notice there. It is green after Step 2 (the print function uses `diagnostic_warn!`); to see it red, swap that macro for `log::warn!` for one run and restore it. Negative controls: `test_status.py::test_a_trust_typo_in_config_toml_does_not_warn` (same text in `$OCX_HOME/config.toml`, clean project, no notice) and `test_trust_policy_signers.py::test_a_managed_payload_with_a_trust_typo_does_not_warn` (`_write_candidate` plus `ocx config test`, exit 0, no notice line on stderr; its own `unknown_keys` report field is untouched).
- Change: in `project_trust_policies` (`package_sign_common.rs:~520`), after the `read_to_string` and before `policies_from_ocx_toml`, call `ocx_project::warn_unknown_trust_keys(&config_path, &text);`. The `--format json` report and exit code do not move.
- Test: `cd test && uv run pytest tests/test_trust_policy.py::test_project_policy_with_a_misspelled_builder_warns_and_still_verifies -v` (needs the Sigstore stack the module already uses). Run the other four cases with `-k` before commit; the plan allows only one command per step, so the first is the step's command.
- Commit subject: `feat(trust): ocx package verify warns about an unknown key in a project trust table`

### Step 4: One sentence in the trust policy guide (chain after DW.1)

- Files: `website/src/content/docs/guides/pin-signer-identity.mdx`.
- Red first: `grep -c "warns on stderr" website/src/content/docs/guides/pin-signer-identity.mdx` is 0 today; it must be 1 after.
- Change: in "Policy fields" (`~:161`), after "A file written for a future OCX release still loads on a release that predates a key.", add two sentences, the one sentence of the ruling split only for the 25-word rule of the docs style: "In a project `ocx.toml`, OCX warns on stderr and names each unknown key under `[trust]`, so a misspelled `builder` or signer key shows. The key is still ignored, and the user and system `config.toml` files stay quiet." The phrase "warns on stderr" is the one the lint row requires.
- Test: `grep -c "warns on stderr" website/src/content/docs/guides/pin-signer-identity.mdx` (no test runner; plan allows a grep for doc-only steps).
- Commit subject: `docs: the trust policy guide says OCX warns about an unknown key in a project trust table`

### Shared files

Checked against the five Expected Files cells of the plan (`SF`, `GT`, `DW`, `RR`, `XC`). Only one overlap:

- `website/src/content/docs/guides/pin-signer-identity.mdx` is in DW's cell (DW.1 edits line ~119 for `verified_by`). Proposal: Step 4 runs after DW.1 (the edits are 40 lines apart and merge cleanly, but the pipelines must own disjoint sets); fallback is to hand the sentence to DW.1 as an extra edit.
- No overlap: `crates/ocx_trust/src/lib.rs`, `crates/ocx_trust/src/unknown_keys.rs`, `crates/ocx_project/src/{lib,config,trust_keys}.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `test/tests/test_status.py`, `test/tests/test_trust_policy.py`, `test/tests/test_trust_policy_signers.py`. The named neighbours `crates/ocx_project/src/resolve.rs` and `tests/candidate_fetch.rs` (XC) and `activate.rs` (GT) are not touched. `package_sign_common.rs` holds no `#[arg]` help text (grep), so the not-yet-listed HELP package should not need it; confirm when its file set exists.
- Not in the table, so not checked: BOUNDS, HELP.

### Outside the file set

- Generated files: none of mine alter one. No type, doc comment or schema text changes, so `crates/ocx_schema/tests/golden/*`, the SDK golden, `ledger.toml`, `detail_rows.txt` and the reference pages are unchanged. The new unit tests raise case counts of `ocx_trust_test` and `ocx_project_test` and the acceptance cases raise `test/SUITE_FLOOR`; both belong to the integration step (`crates/TEST_TARGET_MAP.toml` counts rise only).
- A new file under `crates/<crate>/tests/` would need a `rust_test` row in that crate's `BUILD.bazel` (see `crates/ocx_config/BUILD.bazel:49`) and a map row. For that reason the unit tests are inline in the new modules, which the existing `ocx_trust_test` and `ocx_project_test` targets already glob (`src/**`). This departs from the preference for a dedicated test file, with that reason.
- Corrected in TW.1, with the files added to its set and to the TW row: `crates/ocx_schema/src/docs/render.rs:378` (the generated `project-file.md` intro said every unknown key in `ocx.toml` is a parse error, wrong for `[trust]`), its test in `crates/ocx_schema/tests/docs.rs`, and `.claude/artifacts/adr_trust_policy.md:162` (said the entry has `deny_unknown_fields`). The generated page is INT-3's. `crates/ocx_schema/src/document.rs:16` and `render.rs:1111` speak about the `config.v2` schema, not about `[trust]`, and no step touches them.
- The shrink-only lane rows for the eight project trust nodes (JSCH-08) anchor on R31; their pin text can say the warning exists once Step 2 lands. That is SF's lane work and needs no ordering.

### Risks

- The `serde_ignored` limit on `SignerSpec` (Fact 8) is read from serde's design and the crate source, not run. If a worker finds it does see signer keys, (b) still loses on the verify path and on the loader replacement; the choice stands.
- A shell prompt or a launcher call re-reads `ocx.toml` on every run. The commands on the quiet list (`app.rs:523-535`, including `ShellState` and `LauncherShim`) log the notice at DEBUG. A command off that list that loads the file more than once per process prints once; a script that runs `ocx` in a loop on a typo'd project sees it on every run. Accepted; a per-file stamp on disk is not designed.
- `from_str_with_path` is also called with an empty path by tests and tools that parse text (`from_toml_str`), so the file name is only `ocx.toml` there. Acceptance never sees that form.
- On `package verify`, the notice runs after the file is read and before the trust-only parse, so a file that fails that parse (`TrustPolicyError::DocumentInvalid`, exit 78 path) may print a notice and then fail. Not exercised by a test; a worker may move the call after a successful parse. Not established which order is better.
- The acceptance cases in `test_trust_policy.py` need the Sigstore stack fixture and the signed package, so they cost more than the rest of the step. Not run here.
- Exact stderr framing (a log prefix before the notice line) was not run; tests assert the substring, as `test_config_v2.py:1403` does.

### Open question

None. The generated intro of `reference/project-file.md` (`crates/ocx_schema/src/docs/render.rs:378`) is corrected in TW.1 (see "Outside the file set").
- Neighbouring sentences on the same page, checked at their site (orchestrator correction): the sentence that unknown keys are ignored like everywhere else in `config.toml` stays as written; the sentence that an unknown key beside `include` or `exclude` is dropped as usual gains the clause "and a project `ocx.toml` names it in the warning".
- TW.1, the intro test (orchestrator correction): assert on the intro paragraph of the generated project-file page, not on the whole body, which already names `[trust]` in a field section; the red today comes from the bare parse-error sentence and the missing word "stderr".
