# Research: interface freeze, phase 4 step briefs

This file holds the step briefs of phase 4 of the 0.7.0 interface freeze. The plan
[`plan_interface_freeze_p4.md`](./plan_interface_freeze_p4.md) points at it. Every step of that
plan reads "Orchestrator corrections" first, then its own section here. The briefs were written by
read-only explorers against the planning anchor, the head `4206727d8` of the branch
`hex/interface-freeze-0.7`. No explorer ran a build or a test, so every "red today" statement and
every line anchor comes from reading the tree. A line number is an anchor: search for the named
symbol when it moved.

Where a brief and the owner rulings of 2026-12-14 differ, the rulings win (R33 to R37; the plan
records them). Where a brief and "Orchestrator corrections" differ, the corrections win.

Sections, in pipeline order: PINS and G-CASES (pipeline LN), RECAPTURE (RC), COV-CARRY (CV),
CFG-PATH (CP, with its step cut at the end of its section), D7 (RO and ST).

## Orchestrator corrections

1. **Pipeline cut.** Six pipelines: LN (PINS, then G-CASES), RC (RECAPTURE), CV (COV-CARRY), CP
   (CFG-PATH) and ST in wave 1, and RO in wave 2. D7 is split in two: its step 3 (state-file rows
   and the launch-record wording in `arch-principles.md` and `subsystem-file-structure.md`) needs
   neither the pin table nor the case files and runs as pipeline ST in wave 1; its steps 1 and 2
   (the rule overlay, AGENTS.md, the catalog) quote the pin statuses, the case files and the config
   path rule as they end up, so they run as pipeline RO behind LN and CP. The id `RL` of the
   proposed cut appears as a pipeline id in two older plan files in the same folder, so the
   rule-overlay pipeline is `RO`.
2. **Step ids.** `LN.1` is PINS step 1 and `LN.2` is PINS step 2. `LN.3`, `LN.4` and `LN.5` are
   G-CASES steps 1, 2 and 3, in that order (the floor, the `samples` mode, the cases table).
   `RC.1` and `RC.2` are RECAPTURE steps 1 and 2. COV-CARRY step 1 holds two items in two modules
   and is cut in two: `CV.1` is its bare-help assertion, `CV.2` its nested-query case; `CV.3` is
   COV-CARRY step 2, `CV.4` step 3, `CV.5` step 4, `CV.6` step 5, `CV.7` step 6. `CP.1` to `CP.5`
   are the cut at the end of the CFG-PATH section. `RO.1` and `RO.2` are D7 steps 1 and 2; `ST.1`
   is D7 step 3.
3. **No CLI grammar change (R33).** Every alternative the PINS brief documents (an operand for
   `index sign`, a renamed flag with a hidden alias, an operand for `package test`) is not done, and
   no step of this phase edits a command file, a flag, an operand or a command. The "Rulings of
   2026-12-14" block at the end of the PINS section overrides its steps where they differ. The
   corrected reason of `index sign --registry` says the command is new in 0.7.0, its operand is the
   index directory it signs, and the registry is written into the signed statement; the reason of
   `package announce PACKAGE` says the operand is required only since 0.7.0 (O46).
4. **PINS step 2 and the K11 entry.** Step 2 writes `Status: ruled by the owner on 2026-12-14.` on
   K12, K14, K15, K16 and K17 (R33, R36) and on K13 (R34). K11 is replaced by the config path rule
   (R37): its entry becomes a pointer that states the rule in two sentences (a leading `~` expands,
   a relative value resolves against the declaring file; the environment and flags keep their own
   rules) and carries the marker `Status: ruled by the owner on 2026-12-14 (R37), replaced by one
   config path rule.` The marker test reads the first of `proposed` and `ruled by the owner`, so
   the K11 section must not contain the word `proposed` anywhere. The two K11 exemption rows stay in
   `exemptions.toml` until INT-4 deletes them with the regeneration of the config goldens (O47): a
   row that matches no finding is itself a lint finding, and the finding still exists until then.
   The reason text of the eight K13 rows is rewritten by step 2: five of them (`package create`,
   `direnv export`, `config push`, `patch push`, top-level `pull`) say an opposite command makes no
   technical sense; the row of `index sign` names the follow-up request for `ocx index verify`,
   [ocx-sh/ocx#853](https://github.com/ocx-sh/ocx/issues/853); the rows of `package export` and
   `package import` keep the experimental note of step 1. No row says "may follow in 0.7.x". A test
   holds that last sentence.
5. **One owner per shared file.** The decision record `adr_interface_freeze.md` belongs to LN.
   The D7 step 4 edits (`:14`, `:375`, one changelog row) are not a step: INT-4 makes them after
   RO has merged, because they say the rule amendments are made. `exemptions.toml` and
   `vocabulary.toml` belong to LN; CP does not edit them, and INT-4 deletes the two `pin-k11` rows.
   `test/scoped_rows.toml`, `test/BUILD.bazel`, the root `BUILD.bazel`,
   `crates/ocx_schema/BUILD.bazel`, `.claude/rules/subsystem-tests.md` and `scripts/bazel_tag_guard.py`
   belong to LN (LN.5 and LN.3). The new acceptance module of CP, `test/tests/test_config_paths.py`,
   matches the glob `tests/test_config*.py` of the `ocx_config` row, so CP edits no row file.
   The acceptance modules edited by CV (`test_plugin_dispatch.py`, `test_config_test.py`,
   `test_self_setup.py`, `test_trust_policy.py`) are owned by CV alone; the modules CP may edit
   (`test_toolchain_render.py`, `test_blob_cache.py`) are owned by CP alone; `test_json_cases.py` is
   LN's. `crates/ocx_config/src/chain_state.rs` (CV.5) and the other files of `crates/ocx_config`
   (CP) are different files, so the two pipelines are disjoint although they share a crate.
6. **Hub and generated files.** No pipeline commits a golden, the SDK golden, `ledger.toml`,
   `detail_rows.txt`, a generated reference page, `Cargo.lock`, a floor file, `TEST_TARGET_MAP.toml`,
   the module list of `scripts/bazel_gate_proofs.py`, a lane ratchet file or a Bazel target for a new
   Rust test file. LN.5 needs `known-case-findings.json` and `test/CASE_FLOOR` to run its test: it
   creates both locally (`samples --emit-known`, the case count), runs, and deletes them before the
   commit. CP.4 regenerates `config.json` and `config-v2.json` locally and restores them. INT-4
   writes all of these once. The new Rust test file of CP, `crates/ocx_config/tests/config_paths.rs`,
   needs a `rust_test` target in `crates/ocx_config/BUILD.bazel` and a row in
   `crates/TEST_TARGET_MAP.toml`; INT-4 adds both in one commit, as INT-3 did for
   `candidate_fetch`.
7. **G-CASES floor and case floor (O43, O44).** The missing-case residue lives in
   `crates/ocx_schema/contract/lane/known-case-findings.json`, read by `samples`, shrink-only; a
   missing or malformed file is exit 2, like the other ratchet. `test/CASE_FLOOR` holds the number
   of `[[case]]` entries of `cases.toml`; `test_json_cases.py` fails when the table holds fewer, so
   a deleted case turns it red. LN.5 states the count in its commit body; INT-4 commits the file.
   The "usage case for every leaf" test is structural (the set of usage cases equals the set of
   leaves the case rule reads, 66 at the head), so no `[[pin]]` is added for it.
8. **Corpus counts.** The conformance directory holds 36 entries: 34 case directories (25 `captured_*`,
   9 `synthetic_*`), `spawn/` and `README.md`. The `CASE_FLOOR` constant of
   `crates/ocx_sdkgen/tests/conformance.rs` goes from 30 to 35 (34 plus the no-match sibling). The
   sibling stays synthetic (O45). `test/CONFORMANCE_FLOOR` counts roots seen by the acceptance hook,
   not corpus cases; RC does not move it.
9. **The success floor is measured, not assumed.** Whether the acceptance suite already runs every
   one of the 63 report leaves to an exit-0 document is not established. LN.3 builds the mechanism
   and proves it on fixtures. INT-4 runs the acceptance suite once on the merged head and reads the
   floor script's verdict; a leaf with no recorded success stops INT-4 and goes back to the
   orchestrator, who adds a step (a success case for that leaf in a new module of LN) before the
   push. A named exemption list is not added.
10. **CFG-PATH decisions the cut records.** The seam of `ConfigLoader::anchor_relative_paths` becomes
    one fallible function that expands a leading `~`, then joins a still-relative value onto the
    declaring file's directory, for every path key it handles and for `toolchain_dir`. The trust
    types sit in `ocx_trust`, which `ocx_config` links and not the other way round, so the shared
    schema marker type lives in `ocx_util`, which both link; if the step finds a reason it cannot,
    it returns `infeasible`. `ToolchainRoot::resolve` is not edited, and the slug
    `toolchain_dir_relative` stays for the environment tier, a received policy and a managed payload.
    The failure for `~user` or a missing home reuses a loader error that names key and file when one
    exists; a new slug is allowed and then INT-4 regenerates the slug registry and the errors golden
    (and checks that the errors document stays at version 2). The step records its choice in the
    commit body. The entries of `[shell.consent] paths` are grant patterns that already expand `~`
    when they are matched and are refused when they are relative; they are not file paths of a key
    and stay outside the rule (a stated assumption of the plan). Tests read no environment variable they
    change: the home they expect is `ocx_env::home_dir()` read-only, as the existing tests of
    `crates/ocx_config/src/lib.rs` do, and each test builds its files in its own temporary directory.
11. **D7 corrections.** RO.1 may name `cases.toml`, `known-case-findings.json`, `test/CASE_FLOOR` and
    the `samples` mode, because RO runs behind LN; it names the shared `ConfigPath` definition as a
    counterpart row (a path-valued config key follows the one rule and references one definition;
    `crates/ocx_schema/tests/schema_outputs.rs` holds the guard). K11 to K17 in the pin table copy
    the statuses LN.2 wrote. No new IC id is added and none is renumbered.
12. **Items COV-CARRY establishes without a step.** Item 8: the wire shape of `ClosureDepOut`
    follows the package identity rule (`identifier`, `pinned_identifier`, `digest`), guarded by
    `identity_rows.rs`; no open question. Item 9: the nine arms of the 0.6.8 reports baseline that
    the golden lacks (eight arms of `SkippedReason`, one `Reason` arm) all have ledger rows. Both are
    listed once in the plan under "already done".
13. **INT-4 owns:** the floors (`test/SUITE_FLOOR`, `test/CONFORMANCE_FLOOR`, the new
    `test/CASE_FLOOR`, `test/LINT_FLOOR`, `crates/NEXTEST_FLOOR`), `crates/TEST_TARGET_MAP.toml`, the
    module list of `scripts/bazel_gate_proofs.py` (two new modules: `test_json_cases.py` and
    `test_config_paths.py`), the two goldens of the config documents, the deletion of the two
    `pin-k11` rows, `known-case-findings.json`, the decision-record edits of item 5, and the
    status block of the parent plan.
14. **Plan review decisions O51 and O52, and the test seams of CFG-PATH.** O51: `[shell] profiles` joins
    the one config path rule and the shared `ConfigPath` definition; `ocx self setup` writes the key
    itself, so CP.3 proves by an acceptance case that setup never writes an expanded or anchored value
    back, and if that cannot hold the key goes on the excuse list of the CP.4 guard and the commit body
    says so. O52: the redaction case of `ocx config test` (CV.2) asserts absence only, because the
    success output prints no URL value and `why.rs` is not on its path; its red proof is a mutation that
    makes the report echo a candidate value. CFG-PATH tests follow what they can reach:
    `crates/ocx_config/tests/config_paths.rs` drives the public loader entries only, and every control
    that needs a private seam (a missing home, a managed payload, a received policy, the containment
    anchors) sits in the unit-test modules of `crates/ocx_config/src/loader.rs` and `lib.rs`. The tests of
    CP.1 and CP.2 share the module name `config_path_rule`, those of the CP.4 guard `config_path_guard`,
    so each step has one test filter. INT-4 order for a new slug: errors golden, then the registry
    snapshot, then the SDK golden, then the reference pages; `exit-codes.md` and the SDK golden move
    with the slug and the errors document stays at version 2.

## PINS: Pin record: owner rulings on K11 to K17 and two false reasons

### Facts
- The ADR holds the seven pins as `### Pin K11` to `### Pin K17` in `.claude/artifacts/adr_interface_freeze.md`: K11 line 522, K12 line 530, K13 line 538 (Why at 542), K14 line 546, K15 line 554, K16 line 562, K17 line 570. Each ends with the line `- Status: proposed until the owner rules.` The changelog table of the ADR ends at line 602 (the row that proposed K11 to K17).
- Pin texts: K11 path-valued config keys `toolchain_dir`, `cache_dir` stay bare strings (FAM-VOC-20, 4 findings). K12 the `--registry` value name `REGISTRY` on `index sign` against `HOST/PATH` on `patch publish` and `patch test`, `--tags` on `package announce`, operands `BASE-ID`, `PACKAGE`, `REGISTRIES` (ARGS-CMD-02, ARGS-CMD-03, FAM-VOC-12; Why says "on released spellings, so a rename would break a script"). K13 eight commands without an inverse (ARGS-CMD-12); Why line 542 ends "For export and import the released operand grammar stays, as in K12." K14 `self setup --profile` (FAM-VOC-24). K15 `package install --select` (SEAM-24). K16 `package test --identifier` required (ARGS-CMD-04). K17 hidden `launcher exec` without the `x` alias (ARGS-CMD-13).
- Rows that cite a pin, all in `crates/ocx_schema/contract/lane/exemptions.toml` (20 `decision` lines: 111, 118, 127, 134, 141, 148, 155, 162, 176, 183, 204, 211, 218, 225, 232, 239, 246, 253, 260, 267): K11 two exemptions (FAM-VOC-20 `/properties/toolchain_dir`, `/$defs/BlobsConfig/properties/cache_dir`); K12 six exemptions (`index sign --registry` line 125, `package announce --tags`, `patch test BASE-ID`, `package announce PACKAGE` line 146, `index sync REGISTRIES`, `patch publish --registry`); K13 eight `[[pin]]` rows of ARGS-CMD-12, one per command (`package create`, `direnv export`, `config push`, `patch push`, `pull`, `index sign`, `package export` line 258, `package import` line 265); K14, K15, K16, K17 one exemption each.
- Truth of each reason at the head, from `crates/ocx_schema/contract/baseline/cli.json` (the 0.6.8 command tree, 81 commands) against `crates/ocx_schema/tests/golden/cli.json` (88 commands):
  - FALSE: `index sign --registry` (line 126, "released"). `index sign` is absent from the baseline; head has `--registry` required, type string, value name `REGISTRY` (`crates/ocx_cli/src/command/index_sign.rs:70`). `patch publish` and `patch test` are in the baseline with `--registry` optional (`patch_publish.rs:39`, value name `HOST/PATH`). The "3 other commands" count is the lint's own message (surface lint: "--registry is an operand on another command (on 3 commands)").
  - FALSE: both `package export` and `package import` pin reasons (lines 259 and 266, "the released operand grammar stays"). Both commands are absent from the baseline and carry stability `experimental` in the head golden. Head grammar: `export` has required `--output` and required repeatable `PACKAGES`; `import` has optional repeatable `PACKAGES`. ADR K13 Why (line 542) repeats the false claim.
  - PARTLY FALSE, not on the package list: `package announce PACKAGE` (line 147, "released grammar"). In the baseline `package` is optional (`required_unless` the `package_flag` flag, group `package_selector`); at the head it is required and the flag is gone. The operand name is released, the requiredness is a 0.7.0 change.
  - TRUE: `package announce --tags` (in the baseline); `patch test BASE-ID` (required in both; `patch publish` takes it unless `--global`, both in the baseline); `index sync REGISTRIES` (required, repeatable in both); `patch publish --registry` (released side); `package test --identifier` (required in both); `self setup --profile`; `package install --select` (switch, in both); `launcher exec` and the hidden `launcher` group (in the baseline). `patch push`, `package export`, `package import`, `index sign` ARGS-CMD-12 reasons claim only "no inverse", so they stay true. K11 keys exist in 0.6.8 sources (`toolchain_dir` in `crates/ocx_cli/src/command/toolchain_exec.rs` at tag v0.6.8); the baseline directory has no config schema, so "released" for K11 is not checked against a baseline file.
- `scripts/contract_lane.py lint` exits 0 at the head. `--emit-pinned [RULE ...]` (`scripts/contract_lane.py:165`, `:174-177`, `collect_pinned` at `:114`) reruns both lints on a copy of `exemptions.toml` without the `[[pin]]` rows of the named rules and prints the findings. `crates/ocx_schema/contract/lane/pinned-findings.json` holds only JDOC-NAME-01 (6), JDOC-NAME-10 (5), JSCH-08 (14) and SEAM-03 (6). No K11 to K17 rule is in it (K11 to K16 are per-place exemptions, K13 is per-command pins with no list; the header of `exemptions.toml` says so at lines 7 to 10). So the file changes in no base or alternative case in this brief.
- Tests in `scripts/tests/test_contract_lane.py` that read the pins: `test_every_exemption_decision_file_exists_and_cites_an_anchor_in_the_adr` (line 487, asserts a `#pin-k13` anchor exists and every `decision` anchor is an ADR heading, via `missing_anchors` line 385); `test_every_new_pin_is_marked_proposed_until_the_owner_rules` (line 504, uses `cited_pins` line 397, `pin_status` line 404 whose regex finds the FIRST of `proposed` or `ruled by the owner` inside the pin section, asserts K11 to K15 are cited and every cited pin has one marker, prints the proposed list); `test_a_pin_without_the_marker_is_refused` (line 514, already proves the "ruled by the owner" form). No test reads a `reason` text. `test_every_scope_all_pin_is_listed_in_the_pinned_file_or_named_without_a_list` (line 475) and `test_every_committed_schema_row_matches_a_finding_of_the_real_goldens` (line 459) read `pinned-findings.json`; neither is touched by this package.
- Prose that says "proposed" and must be reworded once the pins are ruled: `crates/ocx_schema/contract/lane/exemptions.toml:15-17` ("A pin `K11` or later is marked `proposed` in the decision record until the owner rules; the test ... lists them") and `crates/ocx_schema/contract/lane/vocabulary.toml:10-11` ("Rows that rest on a pin still marked `proposed` in the record (K11 onward) are in exemptions.toml"). `vocabulary.toml` is not on the package list.
- Records that repeat "proposed" or the pin texts and are history, not edited: `.claude/artifacts/plan_interface_freeze_p3.md` (lines 254, 282-283, 294-295, 976, 1081), `.claude/artifacts/research_interface_freeze_p3_steps.md`. `.claude/artifacts/plan_interface_freeze.md:11` says "the proposed pins K11 to K17"; the plan owner updates its status block.
- `package export` and `package import` are experimental, so the K13 export/import part becomes a note ("grammar may still change"), not a freeze. The two lane rows stay (the lint still finds the missing prefix relation), only their reason and the ADR text change.

### Step 1: Correct the false reason texts and make a lane test refuse "released" for a new command
- Files: `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/exemptions.toml`, `.claude/artifacts/adr_interface_freeze.md`
- Red first: `scripts/tests/test_contract_lane.py::test_a_reason_that_says_released_names_a_spelling_the_baseline_has` (new): for every exemption `pointer` and pin `scope` that is a command path (words before the first token that starts with `-` or is an upper-case operand) in `exemptions.toml`, whose `reason` contains the word "released", the command path must exist in `crates/ocx_schema/contract/baseline/cli.json` (walk `root.commands` by `path`) and, where the pointer ends in a `--flag`, that flag must be an arg of that command in the baseline; assert the list of violations is `[]`. Red today because the rows `index sign --registry` (line 126), `package export` (259) and `package import` (266) say "released" and the baseline lacks those commands. Add a control in the same file: a planted row text for an absent command is flagged and one for `patch publish --registry` is not (the vendored style of `test_an_anchor_that_is_not_a_heading_is_refused`, line 497). Also assert the walk read at least 75 commands, so a reader that read nothing cannot pass. The walker is a recursive walk over `root.commands` of `crates/ocx_schema/contract/baseline/cli.json` that visits every node (groups included, the root excluded); it counts 80 at the head, 70 of them leaves. The floor is that measured number less a margin of 5.
- Change: (1) `exemptions.toml:126` reason: "--registry is a flag here and an operand name on 3 other commands; `index sign` is new in 0.7.0, so only the released `patch publish` and `patch test` side fixes the name (`HOST/PATH`)." Keep it one sentence, no "released" for `index sign`. (2) `exemptions.toml:259` and `:266`: reason "the operands of `package export` and `package import` are not a prefix of each other; both commands are new in 0.7.0 and experimental, so their grammar may still change." (3) `exemptions.toml:147` ("released grammar"): reword to say the operand is required since 0.7.0 and the same role is optional or repeatable elsewhere; the test of the first change passes either way because `package announce` is in the baseline, so this is a correctness edit, take it unless the planner rules it out of scope. (4) ADR K12 (line 530): in Why, say the value names are fixed wherever a name alone differs, that `--registry` of `patch publish` and `patch test` is released and `index sign` is new in 0.7.0. (5) ADR K13 (line 542): replace the last sentence with "`package export` and `package import` are new in 0.7.0 and experimental: this pin is a note that their operand grammar may still change, not a freeze." Do not touch the Status lines in this step. (6) Add one ADR changelog row (after line 602) stating the two corrections.
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -k "released or anchor"`
- Commit subject: `chore(contract): the lane reasons no longer call a new 0.7.0 command released`

### Step 2: Record the owner rulings on K11 to K17
- Files: `.claude/artifacts/adr_interface_freeze.md`, `scripts/tests/test_contract_lane.py`, `crates/ocx_schema/contract/lane/exemptions.toml`, `crates/ocx_schema/contract/lane/vocabulary.toml`
- Red first: `scripts/tests/test_contract_lane.py::test_a_ruled_pin_is_not_marked_proposed` (new, replaces the proposed-list print of `test_every_new_pin_is_marked_proposed_until_the_owner_rules`, line 504, which keeps its marker check): every cited pin K11 to K17 has status `ruled by the owner`, and `cited_pins` finds all of K11 to K17 (the existing test only asserts 11 to 15; K16 and K17 are cited by `#pin-k16` and `#pin-k17`). Red today because all seven sections say `proposed`. If the owner rules only some pins, the test lists the ruled ones and the planner narrows the assertion; the answer decides.
- Change: (1) ADR lines 528, 536, 544, 552, 560, 568, 576 (each `- Status: proposed until the owner rules.`): replace by `- Status: ruled by the owner on <date of the answer>.` The marker must be the first of the two marker words in the section, because `pin_status` takes the first match; do not write the word "proposed" elsewhere in the section. (2) ADR changelog row: "Owner ruled K11 to K17 as written" or the exact answer. (3) `exemptions.toml:15-17`: reword to say a pin `K11` or later is `ruled by the owner` in the decision record and the test lists them; no "proposed". (4) `vocabulary.toml:10-11`: reword the same way. (5) Rename the test to `test_every_new_pin_is_ruled_by_the_owner` and drop the "awaiting" print.
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -k "pin"`
- Commit subject: `chore(contract): the owner rules pins K11 to K17 for the script lint lane`

If the answer asks for an alternative, the planner adds a step per item (each is its own commit; the lane rows named below leave the lane in the same commit, since a row that matches no finding is a finding, FAM-GATE-05):
- K12 alternative, `index sign` takes the registry as an operand: change `crates/ocx_cli/src/command/index_sign.rs:70` (flag to operand, so `ocx index sign REGISTRY INDEX_DIR` or the order the owner names), the help and the doc comment, `crates/ocx_cli/tests/help_surface.rs` if it names it, `crates/ocx_cli/src/app/context.rs` and `crates/ocx_cli/src/app/config_keys.rs` if they read the `--registry` flag of `index sign` (both mention `index sign`; not read in detail), `crates/ocx_schema/src/cli.rs:2179-2192` (a doc comment and test `key_on("index sign")` that say `--registry` names another registry on `index sign`), regenerate `crates/ocx_schema/tests/golden/cli.json` and `surface.json`, the command reference page, `.claude/rules/subsystem-cli-commands.md:212`, acceptance tests that call `index sign --registry` (not enumerated: grep `test/tests` for `"sign"` before the step), the ledger needs no row (the command is new). Remove the `index sign --registry` row (ARGS-CMD-02) and the `patch publish --registry` row (FAM-VOC-12, its only partner is `index sign`); whether the new operand draws a new ARGS-CMD-03 finding is not established, run `python3 -B -I scripts/contract_lane.py lint` after the regeneration. Red first: a `help_surface.rs` or `cli.rs` assertion that `index sign` has no `--registry` flag.
- K14, K15, K16, K17 alternative of a renamed flag with a hidden alias until 1.0: `crates/ocx_cli/src/command/deprecated.rs` holds the open 0.7.0 window (`SINCE` line 15, `REMOVAL` 1.0.0 line 23, rows `LOGIN_VERIFY`, `LOGIN_NO_VERIFY` lines 99-105, table `FLAGS`). A new row uses `renamed_flag!(<Leaf>, Long("old") => Long("new"))` and needs a `Leaf` variant for the command (`crates/ocx_cli/src/command/leaf.rs`, not read), the hidden clap argument whose id is `deprecated_<old>` on that command, and a unit test beside the existing ones. The row is published through `cli.json` `deprecated` on the arg, which `test/lint/test_deprecated_spellings.py` reads (lines 133-156); that file maps every spelling to its own positive acceptance test (`login --verify` at line 69 to `test/tests/test_login_deprecated_probe.py`), so each new row needs one more acceptance module and one entry in that map, and the new module goes on the acceptance module list in `scripts/bazel_gate_proofs.py` (integration owns that list). The sweep then rejects the old spelling in docs, `test/doc_scripts` and rule files, so every old invocation is rewritten in the same commit: `--profile` appears in `.claude/rules/subsystem-cli.md`, `subsystem-cli-commands.md`, `arch-principles.md`, `crates/ocx_cli/src/options/profiles.rs`, `crates/ocx_cli/src/command/self_group/setup.rs`; `--select` in `crates/ocx_cli/src/command/install.rs`, `select.rs` and about eight `test/doc_scripts/*.sh` files (the `select` command and `--select` flag share the word, count only the flag); `--identifier` in `test/tests/test_config_v2.py`, `test_doc_scripts.py`, `test_package_copy.py`, `test_package_push_gate.py`, `test_package_receipt.py` and three `website/src/content/docs/publishing/*.mdx` pages (also the other commands named `--identifier`, so grep per command). The new flag name is the owner's. The lane row of that pin leaves in the same commit: `FAM-VOC-24` (K14), `SEAM-24` (K15), `ARGS-CMD-04` (K16; a rename keeps the flag required, so the finding stays unless the subject becomes an operand, and the row then stays with a new reason). K17 alternative (add the `x` alias to `launcher exec`) is not a rename; it changes `crates/ocx_cli/src/command/launcher.rs` (alias attribute), the goldens, and removes the `launcher exec` row. Generated launchers call `launcher exec`, so also check `crates/ocx_launch` and `crates/ocx_shim` callers (not read).

### Already done in earlier phases
- The seven pin sections, the 20 lane rows with their `#pin-k..` anchors, the anchor test and the `proposed` marker test exist from phase 3 (`.claude/artifacts/adr_interface_freeze.md:522-576`, `crates/ocx_schema/contract/lane/exemptions.toml`, `scripts/tests/test_contract_lane.py:397-516`).
- `pinned-findings.json` is produced and compared by `scripts/contract_lane.py` and is current: the lane exits 0 at the head.
- `test_a_pin_without_the_marker_is_refused` already proves the "ruled by the owner" form is accepted (`scripts/tests/test_contract_lane.py:514-520`).

### Outside the file set
- `crates/ocx_schema/contract/lane/pinned-findings.json` (on the list): no change in the base case or in any alternative above; leave it unedited. Reason: no K11 to K17 rule is in it.
- `crates/ocx_schema/contract/lane/vocabulary.toml`: needed in Step 2 (comment at lines 10-11). Not on the list; no other package edits it that I know of (not established).
- `.claude/artifacts/adr_interface_freeze.md` is also edited by D7 (the project rule and `AGENTS.md` policy). Propose PINS as the owner of the K11 to K17 sections and the changelog table; D7 owns the other sections; both go through one pipeline (carry-over), PINS lands first.
- `.claude/artifacts/plan_interface_freeze.md` status block (line 11 "the proposed pins K11 to K17"): the plan owner updates it after the answer.
- Generated and hub files: none changes in the base case. The alternatives change `crates/ocx_schema/tests/golden/cli.json`, `surface.json`, the command reference pages and `scripts/bazel_gate_proofs.py`; integration regenerates them once.
- `known-findings.json`: not read in detail; the lint exits 0, so it holds exactly today's findings. Not affected by the base case.

### Reversed decisions
- ADR K13 Why (`.claude/artifacts/adr_interface_freeze.md:542`): old "For export and import the released operand grammar stays, as in K12." New: a note that both commands are new and experimental and the grammar may still change.
- `crates/ocx_schema/contract/lane/exemptions.toml:126`, `:259`, `:266` (and `:147`, see Facts): old "released" claims for commands absent from 0.6.8. New: the 0.7.0-new status stated.
- ADR K12 Why (line 534-536 area): old "on released spellings, so a rename would break a script". New: true for `patch publish` and `patch test` only.
- All seven `Status: proposed until the owner rules.` lines become `ruled by the owner`, and the two header comments (`exemptions.toml:15-17`, `vocabulary.toml:10-11`) and the test name stop saying "proposed".

### Risks
- The answer is not known. Steps 2 and the alternatives are written for "ruled as written"; a partial or alternative answer changes Step 2's assertion and adds the alternative steps above. The first Step 1 is independent of the answer.
- The new Step 1 test parses a pointer into a command path by a word rule; a pointer of the form `--frozen` (global flag, K-unrelated) or a `/$defs/...` schema pointer must be skipped, not looked up. The reasons of those rows contain "released" for `package create --force` and the FAM-VOC-09 row only if worded so; check the rule against all 41 rows before the commit (not run).
- `pin_status` takes the first of "proposed" and "ruled by the owner" in a section; a sentence in a pin that contains "proposed" before the marker would read wrong. Today no pin section contains the word except in the Status line.
- Whether the `package announce PACKAGE` correction (Step 1 edit 3) is wanted is not decided by the inputs; if the owner wants the grammar changed in 0.7.0 instead, that is outside this package.
- Not established: that the acceptance suite calls `index sign --registry` (alternative K12), the callers of `launcher exec` outside the list, the contents of `leaf.rs`.
- Cargo, Bazel and the lane run were not run beyond `python3 -B -I scripts/contract_lane.py lint` (exit 0) and the surface lint with an empty exemptions file (used for the finding messages).

### Rulings of 2026-12-14 that bind this package (they override anything above that differs)

- No CLI grammar change in 0.7.0 (R33). Every alternative this brief documents (the `index sign` operand, a renamed
  flag with a hidden alias, an operand for `package test`) is NOT done. Step 2 records K12, K14, K15 and K16 as ruled
  by the owner on 2026-12-14: accepted.
- K13 (R34): accepted. The reason text says that for `package create`, `direnv export`, `config push`, `patch push`
  and top-level `pull` an opposite command makes no technical sense, and that `index sign` has a follow-up request
  for `ocx index verify` (issue 853 in ocx-sh/ocx). It does not say "may follow in 0.7.x".
- K17 (R36): accepted, no `x` alias on the hidden `launcher exec`.
- K11 (R37): replaced by the package CFG-PATH. This package does not rule it; it rewrites the K11 entry of the
  decision record as a pointer to R37 and leaves the two exemption rows to the commit that regenerates the config
  goldens.
- The corrected reason of `index sign --registry`: the command is new in 0.7.0; its operand is the index directory it
  signs, and the registry is context that is written into the signed statement. The reason of `package announce
  PACKAGE` is corrected too (required only since 0.7.0).

## G-CASES: Cases table and the success-coverage floor

### Facts
- Listed files at the planning anchor. Missing, to create: `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/` (fixture directories), `test/tests/test_json_cases.py`. Present, to change: `test/src/conformance.py`, `scripts/conformance_floor.py`, `scripts/tests/test_conformance_floor.py`, `scripts/bazel_gate_proofs.py` (INT-4 owns it, see below), `BUILD.bazel` (root, only `exports_files` and `filegroup` today). `test/SUITE_FLOOR` is 5621, `test/CONFORMANCE_FLOOR` is 32; `test/CASE_FLOOR` does not exist. `crates/ocx_sdkgen/tests/conformance.rs:38` holds `CASE_FLOOR = 30` (a Rust const, the RECAPTURE package's concern, not this one).
- Rule text. `.claude/skills/cli-json-reference/checks.md:84` FAM-GATE-08 (SHOULD): every JSON-emitting leaf needs `success` and `usage` cases always, `not_found` when the leaf has a required operand, else `empty`; run with `--surface`; a leaf without its cases and a case naming a removed command both fail. File format: `checks.md:53-62` and `json_sample_lint.py:695-708`: `schema_version = 1`, optional `tool` and `timeout`, `[[case]]` with exactly `command`, `type` (success|empty|not_found|usage), `argv`, optional `cwd` (relative to `cases.toml`) and `timeout`; any other key exits 2.
- The shipped reader is `.claude/skills/cli-json-reference/checks/json_sample_lint.py --cases PATH --surface DUMP [--vocabulary] [--exemptions] [--format json] -- BIN` (`lint_cases`, line 748; `required_cases`, line 740). It runs `BIN` plus each `argv`, once, with an environment of only PATH, SYSTEMROOT, HOME, USERPROFILE and fixed terminal settings (`child_env`, line 154; no `OCX_HOME`, HOME is a fresh temporary directory) and a fresh empty temporary cwd unless `cwd` is set. `BIN` must be an absolute path because the cwd is not the repository. A `--surface` run needs `output_mode` in the dump.
- What a case must satisfy (`json_sample_lint.py:760-805`): `usage` exits in the vocabulary usage class with `error.kind == "usage_error"`; `not_found` exits non-zero with an error document (only a zero exit is a finding, so 81 passes the script although it is not the intended not_found); `empty` must exit 0 with `items == []`.
- Report leaves at the head: `crates/ocx_schema/tests/golden/cli.json` has 77 leaf commands, 63 of which have a `report` mode (40 report only, 16 report plus report_then_fail, 2 empty plus report, 2 passthrough plus report plus report_then_fail, 2 report plus shell_stream, 1 empty plus raw_document plus report). `crates/ocx_schema/tests/golden/surface.json` collapses output modes (`crates/ocx_schema/src/surface.rs:141`, `ShellStream` becomes `stream`): 45 report, 18 report_then_fail, 3 stream, 7 empty, 4 passthrough. FAM-GATE-08 reads `report`, `report_then_fail` and `stream` (`json_sample_lint.py:136`), so it demands cases for 66 leaves, not 63: the three extra are `direnv export`, `shell completion`, `self activate`, whose stdout is shell text, never a JSON document. The 63: env, add, clean, config setup, config update, config upgrade, config why, config test, config push, index catalog, index list, index sync, index regenerate, index sign, about, lock, login, logout, update, upgrade, vendor, package announce, package attest, package cascade check, package cascade repair, package claim, package copy, package description pull, package deps, package env, package export, package import, package inspect, package install, package prune, package pull, package push, package receipt, package sbom, package select, package deselect, package sign, package test, package vendor, package verify, package uninstall, package which, patch freeze, patch sync, patch publish, patch push, patch test, patch why, pull, remove, export, import, self setup, self update, shell state (hidden), status, inspect, version.
- Required case type per leaf, from `required_cases` over the surface: `not_found` for 36 leaves with a required operand (add, config test, config push, index list, index sync, index regenerate, index sign, package announce, attest, cascade check, cascade repair, claim, copy, description pull, deps, env, export, import, inspect, install, prune, pull, receipt, sbom, select, deselect, sign, vendor, verify, uninstall, which, patch push, patch test, patch why, remove, import); `empty` for the other 30, including `package push` and `package test` (operand `layers` not required) and the three stream leaves.
- Hermetic probe (the built `test/bin/ocx`, `--format json --offline`, a temporary `OCX_HOME` and cwd; not a unit test, the build is newer than the planning anchor by two minutes). Usage: `<path> --not-a-flag` exits 64 with an `usage_error` document on all 66 leaves. Success (exit 0, one document): clean, about, version, logout, config update, config upgrade, config why, shell state, index catalog; with a cwd holding an empty `ocx.toml` also lock, status, update; `package deselect` and `package uninstall` of an unknown package exit 0 with one item. Not_found at exit 79 hermetically: `index list nosuch/pkg`, `config test <missing file>`, `package receipt <missing file>`, and `remove nosuch/pkg:1` in a project cwd. Every other registry-shaped operand fails offline with 81 (`index_resolution_blocked`), 65, 78 or 64, never 79. Empty (`items == []`, exit 0): clean, index catalog, lock (project cwd). Seven non-list leaves (about, config update, config upgrade, config why, logout, shell state, version) have no `items` key, so the rule's `empty` case can never pass on them.
- A first cases file with all 66 usage cases, 9 success, 3 not_found and 2 empty cases (the probe above) gave 64 findings, all FAM-GATE-08 ("no success, not_found case" 33, "no success, empty case" 21, "no empty case" 7, "no success case" 3), and no other rule fired on the live documents (cases run against `exemptions.toml` and `vocabulary.toml` of the lane).
- The design's "one `[[pin]]`, scope success" cannot be written: `Exemptions._match` (`_common.py:688-690`) compares `scope` only with `all` or a command path, and the finding carries no case type. A pin at `all` would blind the rule; a pin per leaf blinds that leaf's usage case too. `lane/exemptions.toml` and the lane pins are otherwise unchanged by this need. FAM-GATE-05 (stale row) only fires for rules a script ran, so a FAM-GATE-08 pin is not stale in `contract_lane.py lint`.
- `scripts/contract_lane.py` has the single subcommand `lint` (`main`, line 155) and its docstring says nothing of `samples`; the phase 3 notes in `.claude/artifacts/research_interface_freeze_p3_steps.md:714` say the `samples` subcommand was left to this package. Its helpers `run`, `_script`, `key`, `load_known` and the 4-element key form `[rule, tool, file, where]` are reusable. `known-findings.json` is `[]` and `lint` fails on a listed finding it does not produce, so case findings need their own ratchet file, not this one.
- Conformance hook today: `test/src/conformance.py` `OcxRunner.run` (`test/src/runner.py:149`) passes every `--format json` stdout to `observe`; `Contract.judge` resolves the leaf by argv (`resolve`, line 150), validates against a closed copy of the schema root and records `conformance_root` per root and `conformance_finding` per failure (properties on the JUnit case via `pytest_runtest_makereport`, line 233). `judge` already picks mode `report` at exit 0 and `report_then_fail` otherwise (line 195); no per-leaf property exists, `Verdict` has no `command`. `scripts/conformance_floor.py` reads every `*.xml` under `--junit`, takes the distinct roots, fails on findings, and compares the root count with `test/CONFORMANCE_FLOOR` only on a run with at least `SUITE_FLOOR` cases (`run`, line 79). Tests: `scripts/tests/test_conformance_floor.py` (329 lines, fixtures build JUnit with roots only; they must grow commands once the floor reads them). Callers of the floor: `taskfiles/bazel.taskfile.yml:610`, `test/taskfile.yml:304` and `:355`.
- `crates/ocx_schema/contract/conformance/` holds 35 directories (25 `captured_*`, 9 `synthetic_*`, `spawn/` with `cases.json`) plus `README.md`. `crates/ocx_sdkgen/tests/conformance.rs` decodes each with the generated SDK; `spawn_conformance.rs` reads `spawn/cases.json`. Neither reads the cases table or the JUnit hook. The corpus is RECAPTURE's; this package changes none of it.
- JUnit under `target/bazel/accept/`: absent at the head. A stale `test/results/junit.xml` exists but predates the hook change. Which of the 63 leaves the acceptance suite already runs at exit 0 under `--format json` is not established; the first full run with the new floor answers it.
- Bazel. `test/BUILD.bazel` makes one `sh_test` per `tests/test_*.py` through `glob`; extra reads go in `module_data`. `//crates/ocx_schema:golden` is in `:suite_inputs` (`test/BUILD.bazel:146`); `//crates/ocx_schema:contract` (`glob(["contract/**"])`, `crates/ocx_schema/BUILD.bazel:39`) has no `visibility` and so is not readable from `//test`. `scripts/` and `.claude/skills/` hold no BUILD file, so a root `filegroup` in `BUILD.bazel` (not a new package) exports `scripts/contract_lane.py` and the vendored `.claude/skills/cli-json-reference/checks/**` (`.py`, `.toml`, `.json`; exclude `__pycache__`); `.bazelignore` hides only `.claude/state` and `.claude/worktrees`. `scripts/bazel_tag_guard.py:1350` `HAND_DECLARED_READS` needs an entry when a module names a path the AST cannot follow; whether this module needs one is not established without running the guard.
- `scripts/bazel_gate_proofs.py`: `ACCEPTANCE_MODULE_TARGETS = 244` at line 253, `ACCEPTANCE_RULE_TARGETS` (line 273, comment `# 253`), the expectations at lines 1683-1690 (244, 253, stage-4 floor 461, stage-3 floor 200 derived through `STAGE_FLOORS`, line 471). One new module raises the module count to 245; INT-4 owns every one of these numbers.
- `test/tests/test_json_cases.py` is reached by `task test:rows:check` only through a glob in `test/scoped_rows.toml` (`[crates] ocx_schema`, line 179, lists three modules) or a `command` marker; `command` markers name command files, so the glob is the right fit.

### Step 1: Record an exit-0 command per leaf in the conformance hook and floor it
- Files: `test/src/conformance.py`, `scripts/conformance_floor.py`, `scripts/tests/test_conformance_floor.py`, `.claude/rules/subsystem-tests.md`
- Red first: `scripts/tests/test_conformance_floor.py::test_floor_red_when_a_report_leaf_has_no_success`: build a JUnit file that carries a `conformance_command` property for 62 of the 63 report leaves of `crates/ocx_schema/tests/golden/cli.json` and at least `SUITE_FLOOR` cases, call `run(...)`, assert the exit code is 1 and stderr names the missing leaf; red today because `run` ignores the property and returns 0 once roots reach 32. Second red: `test_a_report_at_exit_zero_records_its_command` (same module, uses `conformance.observe` with the `version` argv, as `test_observe_records_roots_and_findings_as_properties` does at line 216): `drain()` holds `("conformance_command", "version")`; red today, no such property.
- Change: 1. In `test/src/conformance.py` add `COMMAND_PROPERTY = "conformance_command"` and a `command` field on `Verdict`; `judge` sets it when it validates a document under mode `report` at exit 0 (the branch at line 195-199); `observe` records `(COMMAND_PROPERTY, verdict.command)` next to the root. Update the module docstring (line 1-12). 2. In `scripts/conformance_floor.py` read the property into `Census.commands`; add a `leaves(cli_json)` reader that yields the space-joined path of each leaf whose `output` holds a `report` mode (63 at the head); inside the existing full-run branch (cases at least `SUITE_FLOOR`) fail with exit 1 and list every leaf with no recorded command; add `--cli-json` (default the golden) beside the other path flags. Floor the reader: fail if the golden yields no leaves. A partial run stays unfloored, as for the roots. 3. Update the existing green fixtures of `test_conformance_floor.py` (`test_floor_green_at_the_floor`, `test_floor_reads_a_directory_of_per_module_reports`) to carry all leaves through a helper that reads the golden. 4. `.claude/rules/subsystem-tests.md` lines 25 and 175-178: add that the hook also records `conformance_command` and the floor requires one observed exit-0 document per report leaf.
- Test: `uv run --project test pytest scripts/tests/test_conformance_floor.py -q`
- Commit subject: `test(contract): the conformance floor requires an observed success for every report leaf`

### Step 2: Add the `samples` mode to the lane wrapper with its own shrink-only ratchet
- Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
- Red first: `scripts/tests/test_contract_lane.py::test_samples_fail_on_a_finding_not_listed` and `::test_samples_fail_on_a_listed_finding_no_longer_produced`: replace the module's `run` with a canned `json_sample_lint.py --format json` document (the way the existing tests plant findings for `lint`) and call `main(["samples", "--bin", ...])`; first expects exit 1 with a printed new-finding line, second exit 1 with the stale line; a third (`..._equal_sets_exit_zero`) expects 0. Red today: `samples` is not a subcommand, argparse exits 2.
- Change: 1. Add the `samples` subparser (`--bin PATH` absolute, `--golden`, `--lane`, defaults as `lint`, `--emit-known`). 2. It runs `json_sample_lint.py --cases <lane>/cases.toml --surface <golden>/surface.json --vocabulary <lane>/vocabulary.toml --exemptions <lane>/exemptions.toml --format json -- <bin>` through `_script` and `run`, exit codes 0 and 1 accepted, 2 or no findings document is an exit 2 for the wrapper (as `collect` does, line 100-107); it first runs `json_sample_lint.py --self-test` once. 3. Compare finding keys (`key`) with `<lane>/known-case-findings.json` using the same new/gone printing as `lint`. 4. Update the module docstring (usage line and the sentence "Never runs the differs"). Also add the red demo: a planted missing usage case.
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py -q`
- Commit subject: `chore(contract): the lane wrapper gains a samples mode over the cases table`

### Step 3: Write the cases table, its fixtures and the acceptance module
- Files: `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/cases/` (an empty-project fixture and a project fixture, each with at least one file because Bazel globs ignore empty directories), `crates/ocx_schema/contract/lane/known-case-findings.json`, `test/tests/test_json_cases.py`, `test/scoped_rows.toml`, `test/BUILD.bazel`, `BUILD.bazel`, `crates/ocx_schema/BUILD.bazel`, `scripts/bazel_tag_guard.py` (only if the guard demands a `HAND_DECLARED_READS` row)
- Red first: `test/tests/test_json_cases.py::test_every_json_leaf_has_a_usage_case`: read the `cases.toml` and `surface.json` of the lane, collect the leaves with output mode `report`, `report_then_fail` or `stream` (66), assert the set of `usage` cases equals it; red today because `cases.toml` does not exist. Second: `::test_the_cases_run_clean_against_the_built_binary` runs `python3 -B -I scripts/contract_lane.py samples --bin <ocx binary>` and asserts exit 0; red today for the same reason. A reader floor: the test asserts the case count it ran equals the count in the file and is at least 66 plus the hermetic ones.
- Change: 1. `cases.toml`: `schema_version = 1`, `tool = "ocx"`; 66 `usage` cases (`--format json --offline <path> --not-a-flag`); hermetic `success` cases for the leaves the probe found (clean, about, version, logout, config update, config upgrade, config why, shell state, index catalog, and with the project fixture lock, status, update); `not_found` for index list, config test, package receipt and remove (project fixture); `empty` for clean, index catalog and lock. Keep `--offline`, an empty fixture home is the temporary HOME the script makes. 2. `known-case-findings.json`: the residual FAM-GATE-08 findings (about 55; the exact set comes from `samples --emit-known`), each leaf there awaiting a registry or a non-list document; the registry-backed success of those leaves is the Step 1 floor's job. 3. `test_json_cases.py` with the licence header, the two tests above plus the usage assertion, no registry fixture; mark it with nothing special; add `"tests/test_json_cases.py"` to the `ocx_schema` row of `test/scoped_rows.toml`. 4. Bazel: root `BUILD.bazel` gains a `filegroup` exporting `scripts/contract_lane.py` and the vendored checks (visibility `//test:__pkg__`); `crates/ocx_schema/BUILD.bazel` gives `:contract` visibility to `//test:__pkg__`; `test/BUILD.bazel` `module_data` gets `"tests/test_json_cases.py": ["CASE_FLOOR", "//:<that filegroup>", "//crates/ocx_schema:contract"]`. The module reads the floor as `PROJECT_ROOT / "test" / "CASE_FLOOR"`, which the tag guard derives from the syntax (the pattern of `taskfile.yml` for `test_doc_scripts_publish.py`), so the file is declared on this one module and not in `:suite_inputs`; `known-case-findings.json` rides in the `:contract` glob. Until INT-4 creates `CASE_FLOOR` the label does not resolve and `bazel:build:nobuild` is red.
- Test: `cd test && uv run pytest tests/test_json_cases.py -q` (reads `test/bin/ocx`, refreshed by `task test:quick`), then `task test:rows:check`
- Commit subject: `test(contract): every JSON-emitting leaf has a usage case and the hermetic ones run in the acceptance suite`

### Already done in earlier phases
- Behaviour the design wanted "red until the behaviour pass lands" is already in place: `index list nosuch/pkg` exits 79 with a `not_found` document, a bare group exits 64 with `usage_error` under `--format json`, and every leaf's `--not-a-flag` exits 64 with one error document (probed above). The red-first tests are red only because the table does not exist.
- The surface exporter, the lane wrapper `lint`, `lane/vocabulary.toml`, `lane/exemptions.toml`, `known-findings.json` (`[]`) and `pinned-findings.json` exist (phase 3); the vendored `json_sample_lint.py` already implements FAM-GATE-08.
- `scripts/conformance_floor.py`, `test/src/conformance.py` and `test/CONFORMANCE_FLOOR` (32) exist; this package extends them, it does not create them.

### Outside the file set
- `test/SUITE_FLOOR` (5621): INT-4 raises it once, from a measured run; the new module adds tests.
- `test/CONFORMANCE_FLOOR` and a possible `test/CASE_FLOOR`: INT-4. Step 3's tests derive their reader floor from the golden and the file, so no new floor file is needed to be green; INT-4 decides whether to add one.
- `scripts/bazel_gate_proofs.py` lines 253, 273, 1683-1690 and `STAGE_FLOORS` (module count 244 to 245, rule count 253 to 254, stage-4 floor 461 to 462, with the stage-3 expectation): INT-4. Any step test that runs the gate proofs reds on these until INT-4 lands them.
- `crates/TEST_TARGET_MAP.toml`: INT-4 if a test target row changes; this package adds only a Python module.
- `crates/ocx_schema/contract/lane/exemptions.toml`: shared with PINS (it corrects two reason texts there). This package adds no row to it; if the owner instead chooses per-leaf FAM-GATE-08 pins (see Risks), PINS and G-CASES both edit the file and should run in one pipeline, PINS first.
- `crates/ocx_schema/contract/conformance/**` and `crates/ocx_sdkgen/tests/conformance.rs`: RECAPTURE.
- `crates/ocx_schema/contract/lane/known-findings.json` and `pinned-findings.json`, the schema and SDK goldens, `ledger.toml`, generated reference pages: unchanged by this package.

### Reversed decisions
- Site: the design text of WP8 ("one scoped `[[pin]]` plus the success floor", scope `success`). Old: a pin silences only success cases. New: the vendored pin has no case-type scope, so the missing-case residue is held by a separate shrink-only file (`known-case-findings.json`) and the usage case is asserted structurally. No ADR row or test pins the old wording in code; the plan and design text are inputs, not edited here.
- Site: `.claude/rules/subsystem-tests.md` lines 175-178 describe the hook as recording roots only; Step 1 rewrites it.

### Risks
- Open choice (no input decides it): how the missing-case residue is held. Recommended here: a separate ratchet file read by `samples`, plus the in-module usage assertion. The alternative, about 55 per-leaf `[[pin]]` rows, silences each pinned leaf's usage case too and adds rows to a file PINS also edits.
- The three stream-only leaves are in FAM-GATE-08's set because the surface collapses `shell_stream` to `stream`; their success output is shell text and no JSON case can pass, so they stay in the residue. Changing `surface.rs` would move the surface golden and is out of this package.
- Seven operandless leaves can never satisfy the script's `empty` case (no `items` key); they stay in the residue too. Whether the owner wants the script rule narrowed is not for this package.
- Whether all 63 leaves are observed at exit 0 by the acceptance suite today is not established. If the first full run lists missing leaves, either tests are added (INT-4 or a follow-up) or the floor needs a named small exemption list; the step 1 test fixes the mechanism, not the data.
- `not_found` hermetically reaches 79 for four leaves only; others offline give 81. The script accepts 81 but the intent is not met, so those leaves are left in the residue rather than faked.
- The probe used a build two minutes newer than the head commit, not a gated build; Step 3's second test is the proof on the real binary.
- Under Bazel the test runs `python3` and reads `scripts/` and `.claude/skills/` through a root `filegroup`; that this resolves in the sandbox, and whether the tag guard asks for a `HAND_DECLARED_READS` row, is not established.
- `test/src/**` is a member of `:suite_inputs`, so Step 1 re-runs every acceptance target on its first Bazel run.

## RECAPTURE: Conformance capture script and full recapture

### Facts
- The corpus holds 34 case directories with an `expect.json` (25 `captured_*`, 9 `synthetic_*`), plus `spawn/cases.json` (no `expect.json`, read only by `crates/ocx_sdkgen/tests/spawn_conformance.rs:38`) and `README.md`. That is the "36 directories" of the inputs: 34 cases + `spawn` + the README file.
- No capture tool exists. `scripts/capture_conformance.py` and `scripts/tests/test_capture_conformance.py` are absent (`ls scripts`). The README (`crates/ocx_schema/contract/conformance/README.md:5-8`) gives only prose: real output of a `--features ocx/__testing` build (placeholder provenance from `crates/ocx_cli/build.rs:24-34`), empty `OCX_HOME`, offline, machine paths rewritten to the conformance home and `/work/project`. Commit bodies of the earlier hand recaptures (phase 1 to 3 commits) are empty, so the argv of each case is NOT recorded anywhere. The script table must reconstruct it from the instance and `command` field; a reconstruction is proven only by a run that reproduces the committed bytes apart from the named redactions (not established, no binary run here).
- Files per case: `instance.json` (stdout document) and `expect.json` with keys `root`, `exit_code`, `decode`, `outcome`, `unknown`, and optionally `error`, `fields`, `absent` (README.md:12-24). The argv, env and stdout of the captured run are not stored; only stdout and the exit code (in `expect.json`).
- Reader `crates/ocx_sdkgen/tests/conformance.rs`: `CASE_FLOOR = 30` at line 38 (actual 34); `fields` pointers compared at 115-120, `absent` pointers checked at 122-126 against the decoded model re-serialized (`again.pointer(..).is_some()`), so a pointer naming a renamed key passes vacuously. Bazel target `crates/ocx_sdkgen/BUILD.bazel:110-125` reads the corpus through `//crates/ocx_schema:contract`; no change needed there.
- `test/CONFORMANCE_FLOOR` (32) is NOT the corpus count. It is the distinct-root count the acceptance hook records (`scripts/conformance_floor.py:94-103`, `test/src/conformance.py`). A recapture or a new corpus case does not move it. The plan gives it to INT-4 (phase gate); RECAPTURE changes nothing there.
- Readers of the corpus: `crates/ocx_sdkgen/tests/conformance.rs`, `spawn_conformance.rs` (spawn file only), `crates/ocx_package_manager/src/launch.rs:825,833` (names the two test files in the spawn firewall list), `test/lint/test_deprecated_spellings.py:193` (spawn cases only). The ledger, `TEST_TARGET_MAP.toml` (rows at 267, 282) and Bazel need no edit for a corpus change.
- Phases 1 to 3 already hand-recaptured the corpus. At the head every non-mutated instance validates against the committed goldens with the acceptance hook's closed schema (checked with `test/src/conformance._closed` over `reports.json` and `errors.json`: 30 of 34 validate; the 4 that do not are the deliberate mutations `synthetic_schema_version_mismatch`, `synthetic_unknown_enum_value`, `synthetic_unknown_union_tag` and `synthetic_unknown_error_detail`).
- Stale at the head (found by comparing instances to the code and goldens):
  1. `captured_version` and `captured_version_verbose` carry `contract.errors = 1`; the head prints 2 (`crates/ocx_cli/src/error_document.rs:30`, copied at `crates/ocx_cli/src/api/data/version.rs:57`). Their `contract.reports` (62 roots) and `contract.commands` (78 leaves) match `reports.json` and `cli.json` exactly (the nine group nodes at version 0 are not in `CONTRACT`). The two instances are byte-identical in `contract`.
  2. `synthetic_report_then_fail/expect.json` says `exit_code` 65 and the README row (README.md:37) says "exit 65 (a data-error exit with a report on stdout)". The freeze says a pending `--check` exits 88 (plan correction 12, input note). The captured parent `captured_update_check_drift` is already 88.
  3. The README says `captured_update_check_drift` shows exit 88 (line 8) correctly; no change there.
  4. `modified_at` and `generated_at` values in `captured_shell_state`, `captured_shell_state_verbose`, `synthetic_size_max_safe_integer` (`2026-12-12T19:19:..Z`) and `captured_status` (`lock.generated_at`) are real clock times, and `project_key` (`f7402b70dc87a620`) is a hash of the real project path. A script cannot reproduce them; it redacts them to fixed values by pointer (the README says only paths are rewritten, so the README line must be extended).
- `index_list_unknown_package` is already an `ErrorDocument` at exit 79 (instance: `command` "index list", kind `not_found`, detail `package_not_found`, `retryable` false, `schema_version` 2; `expect.json` root `ErrorDocument`, exit 79). Phase 1 did this (phase 1 commits). The flip is NOT a step.
- `absent` pointer review (every `absent` pointer in the corpus, all live at the head):
  - `synthetic_error_without_detail`: `/error/detail`. `errors.json` `error.properties` are `kind`, `detail`, `message`, `retryable`, `context`; `detail` is optional (required: kind, message, retryable, context). Live, not vacuous.
  - `synthetic_omitted_optional`: `/build`, `/channel`, `/ci`, `/commit`, `/shell`. `AboutRoot` properties include all five and its `required` list omits them. Live, not vacuous. Still true only while those names stay; a rename would pass silently.
  - Other `fields` pointers also live: `/commit/committed_at` (`VersionData`), `/watch_set/0/size` (`VerboseShellState`), `/status` (`ConfigUpdateData`, `SelfUpdateData`), `/default_registry` (`About`).
  - No other `absent` pointer exists. The risk is future, not present: the Rust test cannot tell a live pointer from a dead one.
- Verbosity of the `unknown` lists: `synthetic_unknown_error_detail` expects `/error/detail` and `/error/kind`; `synthetic_unknown_union_tag` expects `/handoff` (parent is "an `ocx self update` that installed", no captured parent exists; `self update` offline exits 81 since phase 1, so it cannot be captured hermetically; the instance stays hand-derived).
- Case origin: `captured_*` (25) are real output; the 9 `synthetic_*` are a captured instance with a mutation (README.md:27-39). Hermetic capture of `captured_package_receipt` and `captured_shell_state*`/`captured_status`/`captured_env_empty`/`captured_lock_empty`/`captured_pull*`/`captured_clean_empty`/`captured_update_*` needs a project directory (`ocx.toml`, `ocx.lock`, consent file) as fixture; their fixture content is not stored (not established: the `ocx.toml` of 8 bytes and `ocx.lock` of 226 bytes seen in `watch_set` sizes; `declaration_hash` `sha256:3110f8...` in `captured_status` identifies the toml).
- Where the existing gate vocabulary lives: gate scripts under `scripts/` need `scripts/tests/test_<name>.py` (`scripts/tests/test_completeness.py:34-39`), no `--self-test` flag (line 43), and licence header plus stdlib-only style as in `scripts/conformance_floor.py:1-37`. Python edits run `uv run ruff check` on their files before commit (carry-over lesson). The scripts session runs as `uv run --project test pytest scripts/tests -q`.
- The no-match sibling (`ocx index list pkg:no-such-tag`, exit 0, `Tags` root version 2, one `items` row with `identifier` and `tags: []`; `crates/ocx_cli/src/command/index_list.rs` `resolve_tags` keeps an empty tag list) needs an index that knows the package. An empty `OCX_HOME` offline answers 79 for any package, so a captured sibling is not hermetic. The accepted behaviour is already pinned by `test/tests/test_index_list.py:57-65`. The design text says "items []"; the real shape is one row with `tags: []` (golden `TagsEntry`: required `identifier`, optional `tags`).

### Step 1: Add the capture script and its test
- Files: `scripts/capture_conformance.py`, `scripts/tests/test_capture_conformance.py`
- Red first: `scripts/tests/test_capture_conformance.py::test_an_argv_without_offline_is_refused`: `capture_conformance.build_argv(["version"])` raises a usage error naming `--offline`; red today because the module does not exist (import error). Companion tests in the same file, each shown red against a planted copy before it is trusted: `test_a_planted_tmp_home_is_rewritten_to_the_conformance_home` (a document holding a tmp-dir home path comes out with the conformance home prefix; a second tmp dir gives identical bytes, which proves determinism), `test_clock_values_and_project_key_are_redacted_by_pointer` (`/watch_set/*/modified_at`, `/lock/generated_at`, `/project_key` set to fixed values), `test_the_table_names_every_committed_captured_case` (the table keys equal the `captured_*` directory names, floor 25 so an empty table cannot pass), `test_every_expect_pointer_names_a_property_of_its_root_schema` (walks `fields` and `absent` pointers through `reports.json` or `errors.json`, resolving `$ref`; red on a tmp corpus whose `absent` pointer is a renamed key; green on the committed corpus; the walk asserts how many pointers it read, floor 7).
- Change:
  1. New `scripts/capture_conformance.py`, stdlib only, licence header, docstring stating it is run by hand once, never from CI or a gate (design item 7; FAM-GATE-19). One table row per captured case: case name, argv, cwd fixture (none, empty dir, project dir), redaction pointers. Runs an `--ocx PATH` binary (a `__testing` build; the script does not build) with an empty `OCX_HOME`, `--offline` and `--format json` in the argv, writes only `instance.json`, never `expect.json` (hand-reviewed). Refuses an argv lacking `--offline`. Exit codes per the cli-contract table: 0 done, 2 usage.
  2. Redaction: string-prefix rewrite of the run's tmp home to the conformance home and of the tmp project to `/work/project`, then pointer rules for clock values and the project key (for the key, and for any path holding it, a fixed replacement).
  3. New test file as above; it imports the script the way `scripts/tests/test_conformance_floor.py:16` imports its own.
  4. The script does not run a binary in its tests; the table runner takes the binary as a parameter, tested with a fake script that prints a fixed document.
- Test: `uv run --project test pytest scripts/tests/test_capture_conformance.py -q`
- Commit subject: `chore(contract): add the conformance corpus capture script and its redaction tests`

### Step 2: Recapture the 25 captured cases and fix what is stale
- Files: `crates/ocx_schema/contract/conformance/captured_*/instance.json` (all 25 are rewritten by the run; only changed bytes appear in the diff), `crates/ocx_schema/contract/conformance/synthetic_report_then_fail/expect.json`, `crates/ocx_schema/contract/conformance/README.md`, `crates/ocx_sdkgen/tests/conformance.rs`, `scripts/tests/test_capture_conformance.py`
- Red first: `scripts/tests/test_capture_conformance.py::test_the_version_cases_carry_the_current_contract_versions`: for `captured_version` and `captured_version_verbose`, `contract.errors` equals the `errors.json` `schema_version` const (2) and every `contract.reports` entry equals the matching root const in `reports.json`; red today because both instances carry `errors` 1. Second test `test_the_report_then_fail_case_exits_with_the_pending_work_code`: `synthetic_report_then_fail/expect.json` `exit_code` is 88; red today (65). Third `test_a_filter_with_no_match_case_exists`: a `Tags` case with exit 0 and an `items` row with empty `tags`; red today (no such case).
- Change:
  1. Run the script once against a `__testing` build (`task rust:build` output or the acceptance binary) and commit the resulting `instance.json` changes. Review each diff by hand: only `contract.errors`, redacted clock values and the project key should move; anything else is a behaviour change to explain in the commit body.
  2. `synthetic_report_then_fail/expect.json`: `exit_code` 65 to 88 (`outcome` `failed_with_report` stays); README.md:37 row text changed to exit 88, a pending `--check`.
  3. Add `synthetic_index_list_no_match` (`Tags`, exit 0, `outcome` success, one row, `tags: []`), derived by hand from `captured_index_list_unknown_package`'s command and the golden `TagsEntry` shape; README table gets a row. It is synthetic, not captured, for the hermetic reason above (the owner may rule otherwise, see Risks).
  4. README.md:8: add that clock values and the project key are redacted by the script, and name `scripts/capture_conformance.py` as the way to recapture; keep "nothing regenerates them" (no gate runs it).
  5. `crates/ocx_sdkgen/tests/conformance.rs:38`: `CASE_FLOOR` from 30 to 35 (34 existing plus the sibling); the const is the only edit.
  6. The `unknown`/`fields`/`absent` pointer lists are reviewed by hand and left as listed in Facts; no `expect.json` other than `synthetic_report_then_fail` changes.
- Test: `cargo test -p ocx_sdkgen --test conformance` (the pytest file above is the red-first check: `uv run --project test pytest scripts/tests/test_capture_conformance.py -q`)
- Commit subject: `test(contract): recapture the conformance corpus at the frozen output, with the pending-work exit and a no-match listing case`

### Already done in earlier phases
- `captured_index_list_unknown_package` is an `ErrorDocument` at exit 79 with `retryable` and error document version 2 (`crates/ocx_schema/contract/conformance/captured_index_list_unknown_package/`, phase 1 commits).
- Every other captured instance already carries the frozen report versions and keys (clean 2, lock 2, pull 2, update `changes` and exit 88 for `captured_update_check_drift`, shell state `toolchain_tree`); they validate against the goldens.
- `test/tests/test_index_list.py:57-65` covers the no-match filter in the acceptance suite.

### Outside the file set
- `test/CONFORMANCE_FLOOR`, `test/SUITE_FLOOR`, a future `test/CASE_FLOOR`, `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py`: owned by INT-4. RECAPTURE changes none; `CONFORMANCE_FLOOR` counts acceptance roots, not corpus cases.
- Schema goldens, the SDK golden, `ledger.toml`, `crates/TEST_TARGET_MAP.toml`, the lane `known-findings.json`: no change by this package (no wire change). A step that regenerates one to run a check restores it before the commit.
- `crates/ocx_package_manager/src/launch.rs:825,833` lists the two sdkgen test files by name; unchanged because no file is added under `crates/ocx_sdkgen/tests/`.
- `website` pages and rule files: none cite the corpus case list; `crates/ocx_schema/contract/KNOWN-MISSES.md` not touched.
- `test/lint/test_stale_report_spellings.py` sweeps hand-written docs; whether it reads the corpus README is not established.
- Shared with G-CASES: nothing; G-CASES owns the `lane/cases.toml` fixtures and `test_json_cases.py`. Shared with D7: none.

### Reversed decisions
- Site `crates/ocx_schema/contract/conformance/synthetic_report_then_fail/expect.json` and README.md:37: old "exit 65 (a data-error exit with a report on stdout)"; new "exit 88, a pending `--check` that printed its report".
- Site `captured_index_list_unknown_package` (plan section 7 known pin): already reversed in phase 1; nothing to rewrite.
- `crates/ocx_sdkgen/tests/conformance.rs:38` `CASE_FLOOR` 30 to 35.

### Risks
- The argv and fixture of each of the 25 captured cases are not recorded; the first script run may print documents that differ from the committed ones in ways the table cannot explain (message wording, `command` field). The step 2 diff review is the only check. Not established: no binary was run.
- A captured no-match sibling would need a seeded local index; whether a hermetic seed (file-transport index in the empty home) exists was not established. The brief uses a synthetic case and states that choice.
- `synthetic_unknown_union_tag` has no capturable parent (`self update` exits 81 offline); it stays hand-derived, so it can still go stale unnoticed. Its `SelfUpdateData` root validates today.
- `captured_status` and the shell-state cases depend on `ocx.toml` and `ocx.lock` fixtures whose exact bytes are inferred, not stored. The `declaration_hash` is the only anchor.
- The version cases print a 62-root, 78-command table; any later version bump in phase 4 or 5 makes `test_the_version_cases_carry_the_current_contract_versions` red again until the cases are recaptured. The new test is the guard that catches it.
- The Rust conformance test cannot show a dead `absent` pointer; the new Python pointer-walk test is the only guard and checks pointers against the committed goldens, not against decoded output.
- Depends on no other phase 4 package. G-CASES, D7, COV-CARRY and PINS do not touch the corpus. Run after all behaviour-changing work of phase 4 (none planned there) and before INT-4.

## COV-CARRY: Coverage carry-overs from the reviews of phases 1 to 3

### Facts
- Package list: the input names no files, only nine items (carry-over.md). Seven are tests (items 1 to 7), two are facts (8, 9). All paths below were confirmed at the planning anchor. Nothing here is built or run; every "red today" below is a mutation proof or a missing helper, not an observed run.
- Item 1 gap exists. `test/tests/test_plugin_dispatch.py:563` `test_bare_help_prints_top_level` asserts only `"package" in combined` and "no install hint". The bare-help branch is `crates/ocx_cli/src/app/plugin_dispatch.rs:45` (`crate::app::command().print_help()`), the tagged tree. The unit test `help_prints_the_tagged_tree` (plugin_dispatch.rs:393) checks `command().render_help()` and `builtin_help`, never the printing branch, so swapping line 45 to `crate::app::Cli::command()` (untagged) leaves every test green. Fix is one more assertion in the existing acceptance case; hermetic.
- Item 2 gap exists. `test/tests/test_self_setup.py:990` `test_setup_bootstrap_failure_writes_nothing` only asserts `returncode != 0` against a missing repo on the test registry; `:1811` pins exit 79 for a missing tag. No case pins 69 (unreachable), 75 (transient) or 80 (auth); the cause table is the rustdoc at `crates/ocx_cli/src/command/self_group/setup.rs:30-53`. Unreachable is hermetic: `__OCX_TESTING_SELF_IMAGE` (same seam as test_self_setup.py:1014) pointed at a closed loopback port. Transient (503) and auth (401) need a fault-injecting registry; `test/tests/fake_registry.py` is a stdlib fake with an HTML-portal handler only, so those two are not hermetic without new shared infrastructure and get no step. That a closed port yields exactly 69 on this path is not established (read from the rustdoc table only).
- Item 3 gap exists. `test/tests/test_config_test.py:73` `test_config_test_never_prints_url_credentials` uses a flat query (`?sig=abc123#frag9`). The nested-query case exists only for `config why` (`test/tests/test_config_v2.py:970`) and as unit tests of `redact_text` (`crates/ocx_config/src/why.rs:787`, `:837`). `crates/ocx_cli/src/command/config_test.rs` and `crates/ocx_cli/src/api/data/config_test.rs` have no `redact`/`explain` call, and `ConfigTestData` holds only key names, registry and mirror host keys, plain-HTTP hosts, the patches and managed views and the config layers, so the success output prints no URL value of the candidate and the redactor of `why.rs` is not on its path (decision O52). The case therefore asserts absence only, and a mutation of `why.rs` cannot turn it red. Hermetic (local file candidate, no registry).
- Item 4 gap exists. `ChainUnusable::PointerUnreadable` is raised at `crates/ocx_config/src/chain_state.rs:247` (`read_pointer`, any io error other than NotFound, TooLarge, NotRegularFile) and at `crates/ocx_config/src/loader.rs:610,736`. No test names it (grep over `crates` and `test/tests`: only production sites). The existing unix permission test is `remove_chain_leaves_no_live_pointer_even_when_documents_cannot_go` (chain_state.rs:742); it shows the pattern (`PermissionsExt`, probe that the mode takes effect, restore the mode). Helpers `paths_in` (:492) and `publish_chain` (:476). A unit test beside the code is the right place; hermetic.
- Item 5 gap exists. `test/tests/test_trust_policy.py:197` `test_project_policy_with_a_misspelled_builder_warns_and_still_verifies` runs signature mode only and says so in its docstring ("the pin matters in attestation mode, which this case does not run"). `_verify(..., attestation=True, predicate_type=...)` (:73), `_attest` (:48), `_V1_BUILDER_PROVENANCE` and the pin cases (:596 onward) already exist. The warning comes from `project_trust_policies` (`crates/ocx_cli/src/command/package_sign_common.rs:519`). Needs the sigstore stack fixture like its neighbours; no extra infrastructure.
- Item 6 gap exists. `warn_unknown_trust_keys` (`crates/ocx_project/src/trust_keys.rs:49`) feeds the static `SEEN` (:16) to `warn_once` (:55); the test `a_notice_already_seen_is_not_repeated` (:109) uses its own `Mutex`. Nothing proves the public function uses `SEEN`. Output goes through `diagnostic_warn!`, so assert on `SEEN` itself (same module, private access), with a path unique to the test.
- Item 7 gap exists. `crates/ocx_cli/src/app/config_keys.rs:10` rows all use `&[]` except `--registry` (:24, `["patch publish", "patch test"]`). The table test `every_config_key_names_a_documented_key_and_a_live_flag` (`crates/ocx_schema/src/cli.rs:2146`) computes `listed` from the row and expects the exported `config_key` to match, so a misspelled command name only flips `listed` to false for a flag that the export labels by the same rule; it never asserts that a listed command exists. Only `a_flag_name_shared_by_two_commands_is_labelled_only_where_its_row_names_the_command` (cli.rs:2181) names the two `--registry` commands. `crates/ocx_cli/tests/help_surface.rs:243` (`tags_every_config_key_row_tags_each_flag_it_names`) has the same blind spot. Hermetic; no row but `--registry` has a command list today, so the guard protects future rows.
- Item 8, wire shape follows the rule; no step. `ClosureDepOut` (`crates/ocx_package/src/report.rs:153`) serializes `name`, `identifier` (a `PackageRef`), `pinned_identifier` (`PinnedPackageRef`), `digest`, then the rest. `closure_dep_out` (`crates/ocx_package_manager/src/report.rs:106`) sets `identifier` to `without_digest()` of the node and `pinned_identifier`/`digest` from the same node, so `pinned_identifier == identifier + "@" + digest` holds. The shared `PinnedIdentity` (`crates/ocx_oci/src/package_identity.rs:36`) flattens exactly `identifier`, `pinned_identifier`, `digest`, all required. The golden (`crates/ocx_schema/tests/golden/reports.json:4513`) lists `identifier`, `pinned_identifier`, `digest` as required, same keys and order. The decision record states the rule at `.claude/artifacts/adr_interface_freeze.md:151` (R7) and `:172`. The only difference is by construction (caller-built, not type-built); the row is already guarded by `crates/ocx_cli/src/api/data/identity_rows.rs:275` (`ClosureDepOut`, `Pin::Always`). Side note: `ClosureEdgeOut` (report.rs:171) writes only `pinned_identifier` (renamed from `identifier`), no `identifier` or `digest`; that is decision 10 of the decision record (`adr_interface_freeze.md:250`, edge decoupled from the launch record), already ruled, so not an open question.
- Item 9, all covered by ledger rows; no step. Root names of `crates/ocx_schema/contract/baseline/reports.json` (56) are all present in `crates/ocx_schema/tests/golden/reports.json` (62; six new: `ConfigUpgradeReport`, `ConfigWhyReport`, `ExportReport`, `ImportReport`, `IndexSignReport`, `VendorReport`). The nine missing arms are tagged `oneOf` arms: the eight tagged arms of `SkippedReason` (`bootstrap`, `offline`, `throttled`, `registry_probe_failed`, `not_found`, `unparseable_current`, `unparseable_latest`, `no_release_tag`; the def is gone from the golden) and `Reason/uncorroborated_namespace` (baseline `Reason/oneOf/2`). Ledger rows (`crates/ocx_schema/contract/ledger.toml`): `skipped_reason` removed from `SelfUpdateDataRoot` and `UpdateCheckDataRoot` (rule B02, reason "a self update that could not run now fails with an error document"), `SelfUpdateStatus/x-ocx-enum/1` skipped status (B05), `Reason/oneOf/2` (B05, line 497). The other baseline defs the golden lacks also have rows: `BlobSummary` (`CopyReportRoot/properties/blobs`, B02), `ListingSummary` (`SbomListingReportRoot/properties/summary`, B02), `SourceReport` (`AppliedReport/properties/source`, B02). The `$defs` of the baseline missing in the golden are exactly those four: `BlobSummary`, `ListingSummary`, `SkippedReason`, `SourceReport`.
- Readers and floors: the new cases land in existing modules, so no new acceptance module and no entry in the module list. Acceptance modules read: `test/tests/test_plugin_dispatch.py`, `test_config_test.py`, `test_self_setup.py`, `test_trust_policy.py`. Whether `scripts/bazel_gate_proofs.py` lists modules by name was not established by grep (no match for these four names), so it needs no change as long as no module is added.

### Step 1: Pin the tagged bare help and that `config test` prints no URL value
- Files: `test/tests/test_plugin_dispatch.py`, `test/tests/test_config_test.py`
- Red first: `test/tests/test_plugin_dispatch.py::test_bare_help_prints_top_level`: `assert "[env: OCX_" in combined`; green today, red under the mutation `plugin_dispatch.rs:45` to `crate::app::Cli::command().print_help()` (apply, run, revert; the worker proves the mutation landed with `git diff` before trusting the red). Second case `test/tests/test_config_test.py::test_config_test_never_prints_a_url_nested_in_a_query_value`: for plain and `--format json` output no `NESTEDSECRET`, no `tok3n`, no `other.example` and no `mirror.example` (absence only; nothing is asserted to stay visible, decision O52); green today (coverage gap), proven red by a mutation that makes the report echo a candidate value: in `crates/ocx_cli/src/command/config_test.rs`, push the raw candidate text into `report.unknown_keys` after the report is built (apply in a scratch copy of the file, show with `git diff` that it landed, run, see red, revert). Mutating `crates/ocx_config/src/why.rs` does not turn the case red, because that redactor is not on the path of `config test`.
- Change: 1. Add the `[env: OCX_` assertion (and a one-line why) to `test_bare_help_prints_top_level` (line 563), after the existing assertions; update its docstring to name the tagged tree. 2. Add the nested case after `test_config_test_never_prints_url_credentials` (line 73), same helpers (`_write_candidate`, `ocx.run("config","test",...)`), with `url = "https://mirror.example/p?next=https://u:tok3n@other.example/x?sig=NESTEDSECRET#frag9"` in `[custom] urls` and `[facts] endpoint` like the flat case.
- Test: `cd test && uv run pytest tests/test_plugin_dispatch.py tests/test_config_test.py -k "bare_help_prints_top_level or nested_in_a_query_value" -q`
- Commit subject: `test: bare ocx help shows the generated env tags and config test never prints a URL nested in a query value`

### Step 2: Pin the exit code of a refused connection in `ocx self setup`
- Files: `test/tests/test_self_setup.py`
- Red first: `test/tests/test_self_setup.py::test_setup_refused_connection_exits_75_and_writes_nothing` (new, beside line 990, `requires_testing_build`): `result.returncode == 75`, no `env.*` shim in `OCX_HOME`, profile still `# pristine\n`; red today because the case does not exist; proven non-vacuous by a mutation of the probe's cause mapping (not located; worker finds it from the rustdoc at setup.rs:49) or, failing that, by the control that the same run against the test registry with a missing repo exits 79, not 69.
- Change: 1. New test copying `test_setup_bootstrap_failure_writes_nothing` (line 990) with `env["__OCX_TESTING_SELF_IMAGE"] = "127.0.0.1:1/ocx"`. 2. Keep the existing case unchanged. 3. The first run measured exit 75 for a refused connection, so the case pins 75. If the exit is not 75 when run, report the observed code to the planner; do not weaken the assertion.
- Test: `cd test && uv run pytest tests/test_self_setup.py -k refused_connection -q`
- Commit subject: `test: ocx self setup exits 75 and writes nothing when the registry refuses the connection`

### Step 3: Pin the unknown trust-key warning in attestation mode
- Files: `test/tests/test_trust_policy.py`
- Red first: `test/tests/test_trust_policy.py::test_project_policy_with_a_misspelled_builder_warns_in_attestation_mode` (new, after line 197 or in the builder-pin section from line 596): `typo.stderr.count("unknown key `buider` in `trust.policy[0]`") == 1`, `notice not in control.stderr`, `control.returncode == 65` (pin names the wrong builder, detail `builder_mismatch`) and `typo.returncode == 0` (the typo dropped the pin). Red today because the case does not exist; proven red by deleting the `warn_unknown_trust_keys` call at `package_sign_common.rs:519` (mutation, then revert).
- Change: 1. Sign and attest as in `test_builder_pin_different_builder_refuses` (line 631), write the policy to a project file `ocx.toml` selected by `OCX_PROJECT` (as at line 197) with `builder="https://evil.example/other-builder"`; run `_verify(..., attestation=True, predicate_type="slsaprovenance1")`; rewrite `builder =` to `buider =` and run again. 2. Update the docstring of the line-197 case only if it claims attestation mode is untested.
- Test: `cd test && uv run pytest tests/test_trust_policy.py -k misspelled_builder -q`
- Commit subject: `test: a misspelled builder key in a project trust policy warns once in attestation mode`

### Step 4: Pin the unreadable chain pointer
- Files: `crates/ocx_config/src/chain_state.rs`
- Red first: `crates/ocx_config/src/chain_state.rs` test `an_unreadable_pointer_is_unusable_not_absent` (new, `#[cfg(unix)]`, in `mod tests`, line 377): `assert!(matches!(read_pointer(&paths), Err(ChainUnusable::PointerUnreadable)))` and the same for `read_chain`, after `publish_chain` and `set_permissions(pointer, 0o000)`; skip the assertion when the probe shows the file is still readable (root), as `remove_chain_leaves_no_live_pointer...` (line 742) does. Red today only by mutation: change line 247 `Err(_) => return Err(ChainUnusable::PointerUnreadable)` to `Err(_) => return Ok(None)`; the test then fails because a half-readable chain would read as "no chain".
- Change: 1. Add the test; restore the mode (`0o600`) before the assertions that can panic so the tempdir drops cleanly. 2. No production change.
- Test: `cargo test -p ocx_config an_unreadable_pointer`
- Commit subject: `test: a chain pointer that exists and cannot be read is reported unusable, never absent`

### Step 5: Pin that `warn_unknown_trust_keys` uses the process-wide set
- Files: `crates/ocx_project/src/trust_keys.rs`
- Red first: `crates/ocx_project/src/trust_keys.rs` test `the_public_warning_records_its_notice_in_the_process_wide_set` (new in `mod tests`, line 59): with `Path::new("pass-through-unique/ocx.toml")` and `TYPO`, call `warn_unknown_trust_keys` twice, then `SEEN` must hold the one line `pass-through-unique/ocx.toml: unknown key `buider` in `trust.policy[0]` is ignored` (assert `contains`, never a count, so no other test can disturb it). Green today; proven red by mutating line 50 to pass a fresh `Mutex::new(BTreeSet::new())` instead of `&SEEN`.
- Change: 1. Add the test; the path is unique to it so it reads no state another test changes. 2. No production change.
- Test: `cargo test -p ocx_project the_public_warning_records`
- Commit subject: `test: the unknown trust-key warning is printed once per process through the shared set`

### Step 6: Guard the command list of every `CONFIG_KEYS` row
- Files: `crates/ocx_schema/src/cli.rs`
- Red first: `crates/ocx_schema/src/cli.rs` tests `a_config_key_row_naming_a_missing_command_is_reported` (new) and `every_config_key_command_exists_and_declares_the_flag` (new). A test-only helper `rows_naming_no_declaring_command(table, args) -> Vec<String>` is called on `CONFIG_KEYS` (expects empty) and on a synthetic row `("--registry", "patches.registry", &["patch pubish"])` (expects one entry). Red today because the helper does not exist (compile error), and the synthetic row proves the check can fail.
- Change: 1. In the tests module near line 2146 add the helper: for each row, each listed command path must match some `spec.path.join(" ")` whose arg has `long == flag`. 2. Add the two tests using `export(ocx_command(), &Sources::ocx())` and `all_args` as the neighbours do. 3. Leave `crates/ocx_cli/tests/help_surface.rs:243` unchanged (same table; one guard is enough).
- Test: `cargo test -p ocx_schema config_key_row`
- Commit subject: `test: every command a CONFIG_KEYS row names exists and declares the flag`

### Already done in earlier phases
- Item 8 and item 9 need no step: see Facts. Phase 1 already added the `ClosureDepOut` identity-row guard (`crates/ocx_cli/src/api/data/identity_rows.rs:275`) and the ledger rows for the removed arms.
- The `--registry` row guard (`crates/ocx_schema/src/cli.rs:2181`) and the flat-query `config test` case (`test/tests/test_config_test.py:73`) exist already; steps 1 and 6 extend, not replace them.

### Outside the file set
- `test/SUITE_FLOOR` (three new acceptance cases in steps 1 to 3; step 1 adds one new case and one assertion), `crates/NEXTEST_FLOOR` (steps 4 to 6 add four Rust tests), `crates/TEST_TARGET_MAP.toml` rows for `ocx_config`, `ocx_project`, `ocx_schema`: integration regenerates or raises them once; G-CASES also adds acceptance cases to the same floors, so integration owns them.
- `scripts/bazel_gate_proofs.py` module list and `test/CONFORMANCE_FLOOR`: unchanged, no new module and no conformance case.
- `crates/ocx_schema/tests/golden/*`, `ledger.toml`, SDK golden: unchanged by this package (tests only).
- `test/tests/test_plugin_dispatch.py` may also be edited by G-CASES or D7 if they add help or dispatch cases; not established; propose COV-CARRY as owner of the file's `test_bare_help_prints_top_level` case only.

### Reversed decisions
- none

### Risks
- Steps 4 to 6 are green today; their "red first" is a mutation or a missing helper, not an observed failing run. Workers must prove the mutation landed (`git diff`) before trusting the red, then revert it before the commit.
- Step 2: a closed loopback port may map to 69 or to another code; not established. Transient (75) and auth (80) causes of the probe stay untested because they need a fault-injecting registry, shared infrastructure outside this package. Report to the planner if wanted as a follow-up.
- Step 3 needs the sigstore stack fixture; time and flake behaviour as for the neighbouring cases.
- Step 4 is unix-only and skips under root; Windows is proven in CI only (no Windows host here).
- Step 6: the cli.rs test module counts rows (`assert_eq!(table.len(), 17)` at line 2151); the new tests must not change that count.
- Items 8 and 9 hold no open question: no wire shape needs an owner choice.

## CFG-PATH: one rule and one schema definition for every path in a config file

Source: owner ruling R37 of 2026-12-14 ("One rule for all config paths"). It replaces pin K11.

### The rule (decided; do not re-open)

In a config file, for every key whose value is a filesystem path:

1. A leading `~` component expands to the home directory. `~user` and a missing home are refused.
2. A value that is still relative resolves against the directory of the config file that declares it.
3. Environment variables and flags keep their own rules. Nothing changes for `OCX_TOOLCHAIN_DIR` (a relative
   value is refused), `OCX_BLOB_CACHE_DIR` and `--blob-cache-dir` (resolved against the current directory).
4. A managed payload has no directory: `~` expands there, and a value that is still relative stays refused
   as it is today.
5. The containment, ownership and writability checks of the toolchain root stay exactly as they are.

All such keys reference one shared schema definition, in both config documents (`config.json` and
`config-v2.json`).

### Facts at the planning anchor (verified by reading the code and by one lint run)

- `toolchain_dir`: `Config.toolchain_dir: Option<PathBuf>` in `crates/ocx_config/src/lib.rs`.
  `ToolchainRoot::resolve` (same file) expands a leading `~` with `shell::expand_against`, then refuses a
  value that is not absolute (`ToolchainRootError::Relative`, exit 78, slug `toolchain_dir_relative`), then
  refuses a `..` component, then runs the containment checks. No relative `toolchain_dir` is anchored
  anywhere today.
- `shell::expand_against` (`crates/ocx_config/src/shell.rs`, `pub(crate)`): only a leading `~` component
  expands; `~user` gives `EntryDefect::UnsupportedTildeUser`; no home gives `EntryDefect::UnresolvableHome`.
- `ConfigLoader::anchor_relative_paths` (`crates/ocx_config/src/loader.rs`) is the one seam that anchors a
  relative path to the declaring file's directory. It covers `records.dir`, `extra_ca_certs`, `[blobs] dirs`
  and `[blobs] cache_dir`, the Sigstore trusted roots (`sigstore.anchor_relative_roots`) and the key paths
  of trust policies (`policy.anchor_relative_keys`). It expands no `~`, it returns nothing (it cannot fail),
  and it does not touch `toolchain_dir`. Its doc comment says "All four keys anchor in this one seam, or
  they drift".
- A managed payload with a relative blob path is refused in the loader (`Error::BlobPathRelative`).
- `absolute_config_path` in `crates/ocx_cli/src/app/blob_settings.rs` errors on a config path that is still
  relative at run time.
- Schema today: `toolchain_dir` and `cache_dir` are bare strings in both config goldens. The schema lint
  reports four FAM-VOC-20 findings without the exemption rows (two keys in each of `config.json` and
  `config-v2.json`). The lint stops flagging a key that carries a `$ref` (or a `format` or a `pattern`); the
  target of the `$ref` needs no registration in `lane/vocabulary.toml`.
- `[shell] profiles` (`ShellConfig.profiles: Option<Vec<PathBuf>>` in `crates/ocx_config/src/shell.rs`) is a list
  of file paths in a config file. Today no code anchors or expands it. It joins the rule and the shared definition
  (decision O51). `ocx self setup` writes this key itself: `shell_writes` in
  `crates/ocx_cli/src/command/self_group/setup.rs` builds the write from the `--profile` and `--no-profile` flags
  only, and the loaded value reaches setup only as the lowest rung of the target ladder. Those files and
  `crates/ocx_setup/src/shell_config.rs` are read only for this package. The entries of `[shell.consent] paths`
  are grant patterns, outside the rule (O49).
- The only shared path definition in any golden is `RelativePath` (vendor manifest, reports, metadata). It
  means "relative under a root" and is not a config path.
- Two exemption rows cite `pin-k11` in `crates/ocx_schema/contract/lane/exemptions.toml`. The reason of the
  `toolchain_dir` row is false (it says the key accepts relative paths). Pin K11 sits in
  `.claude/artifacts/adr_interface_freeze.md`.
- Tests that pin today's behaviour: `test/tests/test_toolchain_render.py`
  (`test_each_toolchain_dir_refusal_exits_78_and_names_its_failing_property`,
  `test_a_refused_toolchain_dir_also_stops_a_pull_and_names_the_environment_tier`),
  `test/tests/test_env_received_policy.py` (the received value), `test/tests/test_blob_cache.py`, unit tests
  of `ToolchainRoot` in `crates/ocx_config/src/lib.rs` and of the loader in `loader.rs`. Not established:
  which tier (config file or environment) the relative-refusal case of the acceptance test uses, and whether
  a test pins the config-directory anchoring of `cache_dir`.
- Documentation that states the old rules: `website/src/content/docs/guides/project-toolchain.mdx` (the
  `~` sentence, and the refusal list entry "A relative value, tested after `~` expansion, because a relative
  root would resolve a different home from every working directory"), `reference/configuration.md` (the
  `toolchain_dir` and `blobs.cache_dir` entries), `guides/export-and-import.mdx`.

### Design (decided shape; the step may adjust names)

- One seam does both operations, in this order, for every path it handles and for `toolchain_dir`: expand a
  leading `~`, then join a still-relative value onto the declaring file's directory. The seam becomes
  fallible: a `~user` value or a missing home is a configuration error (exit 78) that names the key and the
  file.
- `ToolchainRoot::resolve` is NOT changed. It receives an absolute path from a config file and still refuses
  a relative value from the environment tier, from a received policy and from a managed payload. The slug
  `toolchain_dir_relative` stays.
- Schema: one definition (proposed name `ConfigPath`, type string, a description that states rules 1 and 2)
  referenced by every config path key in both config documents. Keep the Rust field types; attach the
  definition with a schemars attribute or a marker type, so no call site changes.
- The two `pin-k11` exemption rows are deleted in the commit that regenerates the config goldens (a row that
  matches no finding is itself a lint finding). Pin K11 in the decision record is replaced by a pointer to
  R37.
- The compat gate reads the config goldens: check whether a `$ref` in place of `type: string` needs a ledger
  row, and of which kind.
- Tests first, red for the stated reason: `~/x` in `cache_dir`, `[blobs] dirs`, `records.dir`,
  `extra_ca_certs`, `[shell] profiles` and a Sigstore trusted root expands to the home directory (today it resolves to
  `<config dir>/~/x`); a relative `toolchain_dir` in a config file resolves against that file's directory
  and then passes or fails containment (today exit 78 `toolchain_dir_relative`); `~user` in any of them
  exits 78; a relative `OCX_TOOLCHAIN_DIR` still exits 78; a managed payload with a relative path is still
  refused. One acceptance case for `toolchain_dir` and one for `cache_dir`.
- Documentation: the two guide passages and the reference entries state the one rule; the refusal list says
  the relative refusal applies to the environment variable.
- Commit subject marks the change as breaking (`!`): a value that starts with `~` changes meaning for the
  five keys that did not expand it.
- The diff is under `crates/ocx_config`: the review gives it the security seat.

### Open points for the step (decide by reading the code, record the choice)

- Whether the key paths of trust policies are filesystem paths in every form the key reference takes; apply
  the rule only to the forms that are paths.
- How the loader reports the new failure (an existing loader error variant with the key and the file, or a
  new one with its own `error.detail` slug; a new slug needs its row in the slug registry and the errors
  golden, which the integration step regenerates).

### Step cut

The five steps below are the plan's cut of the decided rule. Each starts with a test, shown red for the
stated reason, then the change. A step that finds the code differs from a fact above says so in its commit
body and does not weaken a test. Facts hold at the planning anchor; search for the symbol when a line moved.

#### Step 1: A leading `~` in a config path key expands, and a value that cannot expand is an error
- Files: `crates/ocx_config/tests/config_paths.rs` (new), `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_trust/src/instance.rs`, `crates/ocx_trust/src/lib.rs`, `crates/ocx_cli/src/exit/ocx_config.rs`
- Where a test lives follows what it can reach. `crates/ocx_config/tests/config_paths.rs` is an integration test: it drives only public entry points (`ConfigLoader::load`, `ConfigLoader::load_and_merge`) with an explicit config file in a temporary directory, and cannot reach a private or `cfg(test)` seam. A test that needs a private seam (a home that cannot be resolved, a managed payload, a received policy) goes into the existing unit-test modules of `crates/ocx_config/src/loader.rs` and `lib.rs`, which are in this file set. Every new test of steps 1 and 2, in either place, sits in a module named `config_path_rule`, so the single filter `config_path_rule` runs them all.
- Red first, in `config_paths.rs` (public loader only): `a_leading_tilde_in_blobs_cache_dir_expands_to_the_home_directory`, and the same for `blobs.dirs`, `records.dir`, `extra_ca_certs`, `[shell] profiles` (O51), a Sigstore `trusted_root` and a trust policy key path that is a file path. Each expects the home reported by `ocx_env::home_dir()` (read, never changed) joined with the rest; red because the seam does not expand and the value comes out as `<config dir>/~/x` (for `profiles`, as written). Red too: `a_tilde_user_path_is_a_configuration_error_that_names_key_and_file` (red because the seam cannot fail). Red in the unit-test module of `loader.rs`, where the seam takes its home as a parameter: `a_missing_home_is_a_configuration_error_that_names_key_and_file`; the public entries read the real home and a test must not unset it. Controls that are green from the start and must stay green, in `config_paths.rs`: `a_relative_path_still_resolves_against_the_declaring_file`, `an_absolute_path_is_left_alone`, `a_tilde_in_a_later_component_is_a_literal_name`; in `loader.rs` (the managed payload has no public entry): `a_managed_payload_with_a_relative_path_is_still_refused` and `a_tilde_path_in_a_managed_payload_expands`. Prove one control can go red by turning the join into a no-op for a moment.
- Change: make `anchor_relative_paths` return a `Result`, expand a leading `~` with `shell::expand_against` (already `pub(crate)`) before it joins a still-relative value, and carry the key name and the file in the error. The Sigstore roots and the trust key paths are reached through accessors on the `ocx_trust` types, so the one seam does the work and the two `anchor_relative_*` methods of `ocx_trust` stop doing their own join (one seam, or they drift: update the doc comment that says so). Add `[shell] profiles` to the keys the seam handles (O51). Decide by reading the code which forms of a trust policy key reference are file paths and apply the rule to those only. Read `shell_writes` in `setup.rs` and `shell_config.rs` of `ocx_setup` (read only) and record in the commit body that the value setup writes to `profiles` comes from its flags and never from the loaded config. Map the new failure to exit 78 in `crates/ocx_cli/src/exit/ocx_config.rs`; reuse a loader error that can name key and file, or add one with its own slug (record the choice in the commit body).
- Test: `cargo test -p ocx_config config_path_rule` (one filter; it runs the integration tests and the unit tests of this step)
- Commit subject: `feat(config)!: a leading ~ in a config path key expands to the home directory, and ~user or a missing home is an error`

#### Step 2: `toolchain_dir` joins the seam
- Files: `crates/ocx_config/tests/config_paths.rs`, `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/lib.rs`
- Red first, in `config_paths.rs` (public loader only; the test reads `Config::toolchain_dir()` after `load_and_merge`): `a_relative_toolchain_dir_in_a_config_file_resolves_against_that_files_directory` (today the value reaches `ToolchainRoot::resolve` relative and is refused, `toolchain_dir_relative`) and `a_tilde_toolchain_dir_in_a_config_file_expands_before_the_checks`. In the unit-test module of `crates/ocx_config/src/lib.rs`, which reaches the private anchors (`resolve_with_anchors`) and the received policy (`resolve_received`): `a_resolved_toolchain_dir_still_faces_the_containment_checks` (a relative value that resolves into a refused location is refused with the existing error, so the containment, ownership and writability checks stay), `a_relative_value_from_the_environment_tier_is_still_refused` (beside the existing `refuses_a_relative_root_from_the_environment_tier_too`) and `a_relative_toolchain_dir_in_a_received_policy_is_still_refused`. In the unit-test module of `loader.rs`, beside `managed_payload_toolchain_dir_faces_the_identical_refusal`: `a_managed_payload_with_a_relative_toolchain_dir_is_still_refused`. All in a module named `config_path_rule`. The controls are green from the start; prove one red by calling the new join from the environment path for a moment.
- Change: include `toolchain_dir` in the seam; do not edit `ToolchainRoot::resolve`. Update the doc comment of `Config::toolchain_dir` only as far as step 4 does not (step 4 owns the description text).
- Test: `cargo test -p ocx_config config_path_rule`
- Commit subject: `feat(config): a relative toolchain_dir in a config file resolves against that file's directory`

#### Step 3: Prove the rule end to end through the binary
- Files: `test/tests/test_config_paths.py` (new), `test/tests/test_toolchain_render.py`, `test/tests/test_blob_cache.py`
- Red first: run `test_toolchain_render.py` and `test_blob_cache.py` against a binary built from steps 1 and 2; any case that pinned a relative `toolchain_dir` refusal from a config file, or the `<config dir>/~` anchoring of `cache_dir`, goes red and is rewritten to the new rule (a case that is about the environment tier stays as it is). New module, one case per claim: `test_a_tilde_cache_dir_in_a_config_file_expands_to_the_home_directory` (the child runs with a `HOME` of its own temporary directory), `test_a_relative_toolchain_dir_in_a_config_file_renders_under_that_files_directory`, `test_a_relative_ocx_toolchain_dir_is_still_refused_with_exit_78` (slug `toolchain_dir_relative`), `test_tilde_user_in_a_config_path_exits_78_and_names_key_and_file`. The first two are green only with the new binary and red with the binary of the previous commit; the step shows that once with the binary of the branch point. A fifth case proves O51: `test_self_setup_never_writes_an_expanded_profiles_value_back_into_the_config_file` puts `profiles = ["~/p"]` in the home config of a child with a `HOME` of its own, runs a setup that writes another key (`--hook`, modelled on `test_setup_persisted_modify_path_is_honoured_on_a_later_run` in `test_self_setup.py`) and asserts the `profiles` line is byte-identical and that `hook = true` was written, so a run that wrote nothing cannot pass. It is green from the start; prove it red by a mutation in a scratch copy of `crates/ocx_cli/src/command/self_group/setup.rs` (read only for the pipeline, never committed): make `shell_writes` also return the loaded `[shell] profiles` as a `Paths` write. If the case cannot be made green without editing a file outside the file set, `profiles` goes on the excuse list of the step 4 guard with that reason, its lines leave the seam, and the commit body says so.
- Change: tests only; the new module's name matches the `ocx_config` glob of the scoped-rows table, so no row is edited.
- Test: `cd test && uv run pytest tests/test_config_paths.py tests/test_toolchain_render.py tests/test_blob_cache.py -q`, then `uv run ruff check` on the three files
- Commit subject: `test(config): a config file path with ~ or a relative value follows the one rule through the binary`

#### Step 4: One shared schema definition for every config path key
- Files: `crates/ocx_schema/tests/schema_outputs.rs`, `crates/ocx_util/src/config_path.rs` (new), `crates/ocx_util/src/lib.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_config/src/blobs.rs`, `crates/ocx_config/src/records.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_trust/src/instance.rs`, `crates/ocx_trust/src/lib.rs`
- Red first, in `schema_outputs.rs`: `config_path_keys_reference_one_shared_definition`: for `schema_for("config")` and `schema_for("config-v2")`, each of `toolchain_dir`, `extra_ca_certs`, `blobs.cache_dir`, the items of `blobs.dirs` and of `shell.profiles`, `records.dir`, a Sigstore `trusted_root` and the trust key path (if step 1 found it a path) has `$ref: "#/$defs/ConfigPath"`, there is exactly one `ConfigPath` definition per document, its type is `string` and its description states the two rules; red because the keys are bare strings. The guard `every_path_valued_config_field_is_listed_or_excused` cannot live in `schema_outputs.rs`: a `PathBuf` renders as `{"type": "string"}`, so the schema cannot tell a path from any other string, and a key-name pattern (`*_dir`, `*_root`, `extra_ca_certs`, `dirs`) misses `profiles`. It is a unit test in `crates/ocx_config/src/lib.rs` and in `crates/ocx_trust/src/lib.rs`, in a module named `config_path_guard`, that reads the config source files of its own crate with `include_str!` (`lib.rs`, `blobs.rs`, `records.rs`, `shell.rs`; `instance.rs` and `lib.rs` in `ocx_trust`; a file of the crate's own `srcs` needs no Bazel change) and matches every field declaration typed `PathBuf`, `Option<PathBuf>`, `Vec<PathBuf>` or `Option<Vec<PathBuf>>`, within this reach: The guard reads only `pub` fields of structs whose derive list names `JsonSchema`, and skips a field that carries `#[serde(skip)]` or `#[schemars(skip)]`; fields of error types and private fields are outside it, because they are not config keys. Each crate's guard reads its own source files, so no crate reads another crate's sources. Each match must carry the `ConfigPath` schema attribute or sit on an explicit excuse list of file, field and reason (`consent` `paths` in `shell.rs`: grant patterns, O49). A path held in a `String` (the signer `key` of a trust policy) cannot be found by type; it is on a second named list and the guard asserts the named field still exists in the source. The reader floor, measured at the planning anchor with this rule: 7 fields in `ocx_config` (`BlobsConfig.dirs`, `BlobsConfig.cache_dir`, `Config.toolchain_dir`, `Config.extra_ca_certs`, `RecordsOptions.dir`, `ShellConfig.profiles`, `ShellConsent.paths`) and 1 in `ocx_trust` (`SigstoreInstance.trusted_root`); the floors stay 7 and 1, and `ShellConsent.paths` is the one excused field (O49). Red first because no field carries the attribute; a planted field `pub scratch: Option<PathBuf>` in a copy, planted inside a struct that derives `JsonSchema`, is found and refused. As a second control, the same field planted in a struct that does not derive `JsonSchema` leaves the guard green, which shows the scope rule is what the guard applies.
- Change: a marker type with `JsonSchema` named `ConfigPath` (schema name fixed, never inlined) in `ocx_util`, attached to the fields with a schemars attribute so no Rust field type and no call site changes. Rewrite the field doc comments so each description states the one rule in the glossary's words (they feed the generated reference pages). Regenerate `config.json` and `config-v2.json` locally, run `python3 -B -I scripts/contract_lane.py lint` and read that the only new findings are the two stale `pin-k11` rows (FAM-GATE-05) and no FAM-VOC-20 finding is left for these keys, then restore both goldens with `git checkout -- <path>`. Note in the commit body whether the compat gate asks for a row for the `$ref` (the baseline directory holds no config schema, so none is expected).
- Test: `cargo test -p ocx_schema -p ocx_config -p ocx_trust config_path` (one filter, three packages: the schema test, the guards and the tests of steps 1 and 2)
- Commit subject: `feat(schema): every path key of config.toml and config.v2 references one ConfigPath definition`

#### Step 5: State the one rule in the guides
- Files: `website/src/content/docs/guides/project-toolchain.mdx`, `website/src/content/docs/guides/export-and-import.mdx`, `website/src/content/docs/explanation/configuration.mdx`, `website/src/content/docs/integration/proxy-and-ca.mdx`, `website/src/content/docs/guides/self-hosted-sigstore.mdx`, `website/src/content/docs/guides/pin-signer-identity.mdx`
- Red first (a grep, written before the edit): `rg -n "tested after .~. expansion|relative root would resolve a different home" website/src/content/docs/guides/project-toolchain.mdx` prints the refusal-list entry today and must print nothing; `rg -c "one rule" website/src/content/docs/guides/project-toolchain.mdx` prints 0 today and at least 1 after. In every listed page search `rg -n "relative to (this|the) (config|file)|directory of the" <page>` and edit only a sentence that states a path rule the new rule changes.
- Change: the `toolchain_dir` guide section states that in a config file a leading `~` expands and a relative value resolves against the declaring file, that `~user` and a missing home are refused, that the refusal of a relative value applies to `OCX_TOOLCHAIN_DIR` (and to a received policy and a managed payload), and that the containment checks are unchanged; its refusal list loses the "relative value tested after expansion" entry for the config file. The other pages say the same in one sentence or link to the guide. The generated key reference pages are not edited: INT-4 regenerates them from the step 4 descriptions.
- Test: the two greps above, plus `rg -n "the config.toml.s directory|<config dir>/~" website/src/content/docs` printing nothing
- Commit subject: `docs(config): the guides state the one rule for a path in a config file`

## D7: Interface rule reshape, AGENTS.md stability tiers, catalog, product context, arch rows

### Facts
- All six listed files exist at the planning anchor. `.claude/rules/subsystem-interface-contract.md` has 90 lines; IC-01 to IC-22 are rows at lines 28-49 (all 22 present). `AGENTS.md` has 165 lines (cap 200, `.claude/tests/test_ai_config.py:555`). The ADR `.claude/artifacts/adr_interface_freeze.md` has 602 lines.
- The rule frontmatter (`paths:` lines 2-15) stays unchanged. No new rule file, so no catalog, overlap or global-count churn (`test_ai_config.py:829`, `:1247`, `:1285`).
- IC ids are cited by code and records and are never renumbered: `crates/ocx_cli/src/api/data/export.rs:208`, `import.rs:180`, `crates/ocx_schema/src/lib.rs:428`, `crates/ocx_cli/src/exit/ocx_config.rs:14`, `.claude/agents/worker-reviewer.md:53`, `.claude/rules/arch-principles.md:144`. The line numbers in the package note (`export.rs:204`, `import.rs:173`) are stale. No test, script, website page or taskfile cites an IC id (grep over `crates/ocx_sdkgen`, `scripts`, `test`, `website`, `.claude/tests`: no hit).
- Rows whose text phases 1 to 3 made untrue or incomplete, each against the head:
  - IC-01 (`:28`): `OutputMode::report_then_fail` exists (`crates/ocx_cli/src/command/contract.rs:60`); a bare command group exits 64 with an error document (ADR C3, `adr_interface_freeze.md:220`).
  - IC-04 (`:31`): booleans and counts are always emitted, other unset keys omitted (ADR "Always rules" table, `:158-168`); lint `L23` enforces it (`crates/ocx_sdkgen/src/lint.rs:87`).
  - IC-07 (`:34`): identity rows follow lint `L19` (`lint.rs:84`).
  - IC-08 (`:35`): says "sizes end `size`". Now `_bytes` everywhere except OCI blob or layer rows (ADR `:170`), lint `L21`; instants end `_at`, whole seconds, UTC, lint `L22`; digest values end `_digest`.
  - IC-09 (`:36`): status vocabulary R5, lint `L24`.
  - IC-13 (`:40`): a renamed spelling keeps a hidden warning alias until 1.0.0.
  - IC-15 (`:42`): every `x-ocx-enum` carries `x-extensible-enum: true`, lint `L25` (`lint.rs:89`, `:612`).
  - IC-19 (`:46`): the error document carries `error.retryable` (`crates/ocx_cli/src/error_document.rs:15`, `:27`).
  - IC-20 (`:47`): an invalid public `OCX_*` value exits 78 (ADR `:318`, rulings 11 and 23).
  - IC-21 (`:48`): every command also carries a stability level in `cli.json` (`crates/ocx_cli/src/command/stability.rs:10`).
  - IC-22 (`:49`): already names 88 as a slug-free exempt code. Exact missing name on a list command exits 79 is not yet stated (ADR `:319`).
- Counterpart table (`:53-63`) gaps: row `:63` and the Authorities line `:67` name `waivers/<area>.toml`; no such directory or reader exists (`ls crates/ocx_schema/contract`: `exemptions.toml`, `lane/`, `baseline/`, `contract.toml`, `ledger.toml`, `KNOWN-MISSES.md`). Missing rows: the script lane (`task contract:lint`, `scripts/contract_lane.py`, `crates/ocx_schema/contract/lane/{vocabulary,exemptions}.toml`, `known-findings.json`, `pinned-findings.json`), the `surface` golden (`crates/ocx_schema/tests/golden/surface.json`, golden-only, built from the `cli.json` export), `website/tests/schema-terms.test.mjs` (a description or key change), a stability level change (`crates/ocx_schema/tests/docs.rs:698`), a removed spelling (`crates/ocx_cli/src/command/removed.rs`, `test/lint/test_deprecated_spellings.py`, `test/lint/test_stale_report_spellings.py`), and a renamed report root (exactly baseline + 1 with one ledger row).
- Checklist bullet `:74` is false after the freeze: it says `command/deprecated.rs` "exists only while a window is open" and a retired env name becomes `Removed` once the window closes. At the head `crates/ocx_cli/src/command/deprecated.rs` holds `SINCE` 0.7.0 and `REMOVAL` 1.0.0 (`:18-32`), `removed.rs` holds the permanent tombstones (`:29-40`), and the one alias is `login --verify`. Window: 0.7.0 to 1.0.0 (ADR `:298-309`).
- The ADR holds the anchors the rule must cite: `#release-line`, `#naming-rule`, `#stability-levels`, `#adopted-json-items`, `#adopted-cli-items`, `#plan-corrections`, `#deprecation`, `#exit-codes`, `#gates`, `#pin-k1` to `#pin-k17`, `#pin-p1` to `#pin-p9`, and the heading "Recorded decision: `--json` with `--format`" (`:578`, C8). Pins K11 to K17 carry "Status: proposed until the owner rules" (`:522-577`).
- K3 (execution record, `adr_interface_freeze.md:403`) has no lane row. The Rust lint reads that golden as `borrowed = "camelCase launcher envelope"` (`crates/ocx_schema/contract/contract.toml:31-38`); neither exemptions file carries K3. The pin goes in the rule file's pin table only.
- Pin and exemption citations already in use: `crates/ocx_schema/contract/lane/exemptions.toml` cites `#pin-k4`, `#pin-k11` to `#pin-k17`, `#pin-p2`, `#pin-p3`, `#pin-p9`, `#naming-rule`, `#rulings`; `crates/ocx_schema/contract/exemptions.toml` cites `#naming-rule`, `#decided-to-stay` (`:107-163`).
- `website/src/content/docs/stability.md` exists (release line, levels, never-an-interface sections), and `website/tests/stability-policy.test.mjs` plus `website/tests/schema-terms.test.mjs` exist and run from `website/package.json:9`. The rule and AGENTS.md may name them.
- AGENTS.md sentences untrue after the freeze: `:21` "Even interfaces break pre-1.0 ... no dual-form parsing, no warning schedule" (an alias warns and parses a second form until 1.0; a stable item breaks only at 1.0, ADR `:132-139`); `:25` "One window per release pair ... `deprecated.rs` ... deleted whole when it closes" (one window 0.7.0 to 1.0.0; tombstones stay); `:27` "weigh it, then still just make it" (for a stable item after the freeze a break waits for 1.0). `:19` lists the interfaces and has no stability levels. `:23` ("Once the baseline exists") stays true; no edit. ADR C16 (`:233`) asks for tombstone, registry row and repository sweep wording (ARGS-EVO-09 conditions, `.claude/skills/cli-json-reference/surface-evolution.md:52`).
- Not-yet-correct rows outside the interface rule: `.claude/rules/arch-principles.md:167` says "pins K1-K10 and P1-P9" (pins run to K17); `:134` names `ocx run`, now a tombstone for `exec`. Launch records carry the tag `type` (`arch-principles.md:104` correct), but prose still says "kind `package`/`toolchain`/`deferred`" at `.claude/rules/arch-principles.md:151` and `.claude/rules/subsystem-file-structure.md:135`, `:148`, `:157`.
- State-file rows: render marker (`subsystem-file-structure.md:90-91`, keys `toolchain_tree`, `render_dir_name`) and catalog high-water key `highest_expires_at` (`:87`, `arch-principles.md:106`) are already correct. Missing: the pause file `state/managed-config/pause.json` (key `pause_ends_at`, `crates/ocx_config/src/managed_config/pause.rs:17`, path `paths.rs:68`), the chain pointer `state/config-chain/current.toml` (keys `schema_version`, `ocx_version`, `resolved_at`, `config_layer`, ...; `crates/ocx_config/src/chain_state.rs:16-65`), and the host capability record keys (`schema_version`, `loaders`, `detected_at`, `ttl_seconds`; `crates/ocx_oci/src/host_capabilities.rs:590-600`; `:179` names the file only). ADR on-disk notes (`:284-296`) give each old-file behaviour.
- `task claude:tests` runs `test_ai_config.py`, `test_hooks.py`, `test_workflows.py` (`.claude/taskfile.yml:35-45`). It checks AGENTS.md at most 200 lines (`:555`), catalog coverage and references (`:829`, `:842`), backticked `*.md` references resolve (`:866`; `adr_`, `plan_`, `research_` names are skipped, anchors are never checked), global rule count 4 (`:1247`). A precedent class for rule-and-ADR text exists: `TestContractReleaseRule` (`:1055`). No rule-file line cap is tested (the meta rule says under 200 lines; `arch-principles.md` 270 and `subsystem-file-structure.md` 295 already exceed it).

### Step 1: Reshape the interface rule as an overlay, with a guard test
- Files: `.claude/rules/subsystem-interface-contract.md`, `.claude/tests/test_ai_config.py`
- Red first: `.claude/tests/test_ai_config.py::TestInterfaceContractRule::test_naming_rule_and_pins_are_in_the_rule`: for each of R1..R12, K1..K17, P1..P9 a table row starting `| <id> |` exists in the rule; red today because the rule has no naming section and no pin table (`grep -c 'pin-k3' .claude/rules/subsystem-interface-contract.md` prints 0). Second test `test_cited_adr_anchors_resolve`: every `adr_interface_freeze.md#slug` cited in the rule matches a heading slug of the ADR (lowercase, punctuation dropped, spaces to hyphens), with a reader floor of at least 27 citations; red today (0 citations). Third test `test_ic_ids_are_all_kept_and_no_dead_waivers`: 22 `| IC-NN |` rows and no `waivers/` text; red today on `waivers/`. Show each red once, then green.
- Change:
  1. Authority line (`:20`): add `adr_interface_freeze.md`; keep IC-22's authority.
  2. New `## Naming rule` section: R1 to R12 one line each from the ADR (`:141-175`) as table rows `| R1 | ... |`, plus the "Always rules" table pointer and one line: glossary `website/src/data/glossary.json`, avoid forms banned in descriptions and OCX-written keys, held by `website/tests/schema-terms.test.mjs`.
  3. Style guide: keep all 22 ids and numbers. Reword in place: IC-01 (+ `report_then_fail`, bare group exits 64 with a document), IC-04 (+ booleans and counts always emitted, L23), IC-07 (+ L19), IC-08 (instants `_at`, whole-second UTC `Z`; bytes `_bytes`, `size` only on OCI blob or layer rows; digest `_digest`; type words only to disambiguate; existing accurate `_dir`/`_file`/`_path` stay; L21, L22), IC-09 (R5 vocabulary, L24), IC-13 (+ alias removed at 1.0), IC-15 (+ `x-extensible-enum: true`, L25), IC-19 (+ `error.retryable`), IC-20 (+ invalid public `OCX_*` exits 78), IC-21 (+ stability level), IC-22 (+ exact missing name exits 79; keep the 88 exemption). Rows that restate a skill rule become one-line pointers that keep the OCX lint id: IC-02 (JDOC-EVO-01), IC-03 (JDOC-SHAPE-02), IC-05 (JDOC-NAME-06), IC-06 (JDOC-NAME-01), IC-10 (JSCH-14), IC-11 (FAM-VOC-04b), IC-12 (FAM-VOC-02, SEAM-22), IC-16 (JDOC-EVO-06), IC-18 (JSCH-08). All these ids exist in `.claude/skills/cli-json-reference/`.
  4. New `## Pins and exemptions` table: one row per K1 to K17, P1 to P9 and C8 (what is kept, rule deviated from, `adr_interface_freeze.md#pin-*` anchor; K3 here, K11 to K17 marked "proposed" or "ruled" as PINS leaves them; K12 and K13 reason text as PINS corrects it).
  5. Counterparts: add the rows listed in Facts; fix `:63` and `:67` (Rust gate exemptions, script-lane exemptions with a decision anchor, no `waivers`); Authorities line names the script lane and `known-findings.json` shrink-only rule.
  6. Checklist `:74`: a spelling kept for a window lives in `command/deprecated.rs` from 0.7.0 until 1.0.0; a removed spelling gets a row in `command/removed.rs` (tombstone, kept at least two releases, never reused), a registry row and a repository sweep (ARGS-EVO-09); a retired env name stays in `RETIRED`. Add one bullet for a stability demotion.
  7. Stay under 200 lines. Do not name `cases.toml` or `test/CASE_FLOOR` unless G-CASES has landed.
- Test: `uv run --directory .claude/tests pytest test_ai_config.py -k TestInterfaceContractRule -q`
- Commit subject: `chore: the interface rule becomes an overlay with the naming rule, the pin table and the lane counterparts`

### Step 2: State the frozen policy in AGENTS.md, the catalog and the product context
- Files: `AGENTS.md`, `.claude/rules.md`, `.claude/rules/product-context.md`, `.claude/tests/test_ai_config.py`
- Red first: `.claude/tests/test_ai_config.py::TestAgentsMd::test_stability_tiers_state_the_freeze`: AGENTS.md does not contain "Even interfaces break pre-1.0" or "One window per release pair", and contains "stability.md", "tombstone" and "1.0.0"; red today because `AGENTS.md:21` and `:25` hold the old sentences (`grep -c 'Even interfaces break pre-1.0' AGENTS.md` prints 1).
- Change:
  1. `AGENTS.md:21`: replace the heading sentence with the release line (0.7.0 freezes, 0.7.x adds only, 0.8 fixes only, a stable item breaks next at 1.0) and a pointer to `website/src/content/docs/stability.md`; keep "announced by the commit subject, no migration prose" (changelog is generated), the published-packages read-path exception and the `guides/move-to-config-v2.mdx` exception; drop "no dual-form parsing, no warning schedule".
  2. `AGENTS.md:25`: one window, 0.7.0 to 1.0.0; the old spelling warns on stderr and is removed at 1.0.0; `deprecated.rs` lives until 1.0.0; a removed spelling gets a tombstone (`removed.rs`), a registry row and a repository sweep, and the tombstone persists. Keep the `RenamedFlag` and `cli.json` `deprecated`/`retired` sentences (the sweep test is `test/lint/test_deprecated_spellings.py`).
  3. `AGENTS.md:19` or `:27`: one sentence naming the three levels (stable, experimental, internal) and that a stable break waits for 1.0. Net growth under 6 lines (165 now).
  4. `.claude/rules.md:30`: add the naming rule R1 to R12, the pin table, `adr_interface_freeze.md`, `website/tests/schema-terms.test.mjs` and `stability.md` to the row's contents.
  5. `.claude/rules/product-context.md:59`: Principle 1 gains "machine interface frozen since 0.7.0".
- Test: `uv run --directory .claude/tests pytest test_ai_config.py -k "TestAgentsMd or catalog" -q`
- Commit subject: `chore: AGENTS.md states the 0.7.0 release line, the window to 1.0 and the three stability levels`

### Step 3: Correct the state-file and launch-record rows
- Files: `.claude/rules/arch-principles.md`, `.claude/rules/subsystem-file-structure.md`
- Red first: no executable test exists; the failing check is `grep -n -E 'K1-K10|kind `(package|toolchain|deferred)`|\(kind `' .claude/rules/arch-principles.md .claude/rules/subsystem-file-structure.md`, which prints `arch-principles.md:151`, `:167` and `subsystem-file-structure.md:135`, `:148`, `:157` today and must print nothing. A second grep, `grep -c 'pause_ends_at' .claude/rules/subsystem-file-structure.md`, prints 0 today and must print at least 1.
- Change:
  1. `arch-principles.md:167`: pins K1 to K17 and P1 to P9; mention exit 88 and the script lane.
  2. `arch-principles.md:151`, `subsystem-file-structure.md:135`, `:148`, `:157`: "kind" becomes "type" for the launch record tag (record type `package`, `toolchain`, `deferred`).
  3. `subsystem-file-structure.md`: add rows for `state/managed-config/pause.json` (`pause_ends_at`), `state/config-chain/current.toml` (final keys, read `chain_state.rs:16-65`), and extend `:179` with the host capability record keys; each says "not an interface (R12); an old-key file is discarded and rebuilt" per ADR `:284-296`. Keep each row to one line.
  4. Optional: `arch-principles.md:134` notes `ocx run` is now a tombstone for `exec`.
- Test: `uv run --directory .claude/tests pytest test_ai_config.py -q`
- Commit subject: `chore: the file-structure and architecture rules name the frozen state keys and the launch record type`

### Step 4: Mark the ADR amendments as made (not a step: INT-4 makes these edits after RO merges, see correction 5)
- Files: `.claude/artifacts/adr_interface_freeze.md`
- Red first: no executable test; `grep -n 'stated, not made here\|Stated, not made here' .claude/artifacts/adr_interface_freeze.md` prints `:14` and `:375` today and must print nothing.
- Change: `:14` and `:375` say the AGENTS.md section and IC-04, IC-08, IC-15 amendments are made (name the three commits' scope); add one changelog row at the end of the table. Do not touch pin text (PINS owns it).
- Test: `uv run --directory .claude/tests pytest test_ai_config.py -k "references or catalog" -q`
- Commit subject: `chore: the freeze record says the stability tiers and the interface rule amendments are made`

### Already done in earlier phases
- IC-22 exemption for 88 (`subsystem-interface-contract.md:49`) and the EXIT-06 override (`:81-83`).
- Release sequence with `contract:rotate TAG=v0.7.0` in `workflow-release.md` (checked by `test_ai_config.py:1055-1085`); the contract ADR amendment for two lanes, rotate-all, surface mapping.
- `website/src/content/docs/stability.md`, glossary row, schema-terms and stability-policy tests.
- Render marker and catalog high-water rows (`subsystem-file-structure.md:87`, `:90-91`), launch-record glossary row (`arch-principles.md:104`), toolchain and launcher ADR index rows.
- Rule text for exit 78, global root options, exit 88 (phase 1 to 3 commits).

### Outside the file set
- `.claude/artifacts/adr_interface_freeze.md` pin text (K11 to K17 status, K12 and K13 reasons): PINS owns it; D7 step 1 quotes it, so D7 runs after PINS; step 4 here edits only `:14`, `:375` and the changelog row, in PINS's pipeline.
- `crates/ocx_schema/contract/lane/exemptions.toml`, `pinned-findings.json`: PINS.
- `lane/cases.toml`, `test/CASE_FLOOR`, `scripts/conformance_floor.py`: G-CASES. D7 names them only if G-CASES is merged first.
- Generated and hub files: none changed by D7 (no golden, ledger, floor, `TEST_TARGET_MAP.toml`, `scripts/bazel_gate_proofs.py`, lane JSON). Integration regenerates nothing for D7.
- Rule files with "kind `package`/`deferred`/`direct`/`toolchain`" prose that D7 does not own: `.claude/rules/subsystem-launcher.md:49`, `subsystem-package-manager.md:44`, `:47`, `:48`, `:205`, `subsystem-ci.md:280`, `:294`, `subsystem-cli-commands.md:70`. Propose SWEEP (phase 5); "record kind" is still the concept name of `LaunchKind`, so not established as wrong.
- `.claude/rules/subsystem-cli-commands.md`, `subsystem-cli.md`, `subsystem-cli-api.md`, `quality-cli-help.md` (the design's D8 rows): not a phase 4 package; not established whether earlier chore commits covered them.

### Reversed decisions
- `AGENTS.md:21`: "Even interfaces break pre-1.0 ... no dual-form parsing, no warning schedule" becomes the release line (stable breaks only at 1.0; one warning window 0.7.0 to 1.0.0).
- `AGENTS.md:25`: "One window per release pair; `deprecated.rs` deleted whole when it closes" becomes one window to 1.0.0, tombstones persist.
- `subsystem-interface-contract.md:35`: "sizes end `size`" becomes `_bytes` with `size` only on OCI rows.
- `subsystem-interface-contract.md:63`, `:67`: `waivers/<area>.toml` is removed from the text.
- `subsystem-interface-contract.md:74`: `deprecated.rs` "exists only while a window is open" becomes "until 1.0.0".
- `arch-principles.md:167`: "pins K1-K10" becomes K1 to K17.

### Risks
- PINS result not known: K11 to K17 may be ruled, changed or dropped; rows must copy the ADR status at merge time. The pin test only checks ids and anchors, not status words.
- The ADR itself links C8 as `#recorded-decision---json-with---format` (`:225`); the test slug rule must produce exactly that.
- The rule file may pass 200 lines with 26 pin rows plus R1 to R12; keep each pin to one line. Not established: the exact final length.
- `test_all_markdown_refs_resolve` (`:866`) never checks anchors, so a dead anchor is caught only by the new test.
- A prose assertion in `TestAgentsMd` couples the test to wording; keep it to the three phrases named above.
- Rule rows must not state behaviour before it exists: the surface golden, lane, tombstones, 88, 79 and 78 exist at the head (anchors above); `cases.toml` does not.
- Whether `ClosureDepOut` and the nine baseline arms (COV-CARRY items 8 and 9) change any IC row is not established; they belong to COV-CARRY.
