# Research: interface freeze, phase 0 step briefs

## Metadata

**Date:** 2026-12-12
**Domain:** cli
**Triggered by:** phase 0 of the 0.7.0 interface freeze ([`plan_interface_freeze_p0.md`](./plan_interface_freeze_p0.md))
**Expires:** when phase 0 is merged

Read-only explorers checked every phase 0 package against the tree at `dcb7aa446`: file
sets, line anchors, the failing test to write first, the narrowest command and acceptance
criteria. A step of the phase 0 plan names one section of this file as its brief. Line
numbers are anchors at that commit; search for the named symbol when a number moved.

No explorer ran a build or a test. Every "expected" result below is a prediction.

## Orchestrator corrections

These win over the explorer text below.

1. **Generated files.** Pipeline G commits the schema goldens its steps regenerate and the
   SDK golden when its test reds. Pipeline C commits no golden, no SDK golden and no
   generated website page; it does commit `crates/ocx_cli/src/exit/detail_rows.txt`, which
   has no generator. Integration regenerates everything once.
2. **Red on the C branch until integration, by design:** `golden_schemas` (errors, cli),
   `the_sdk_written_to_disk_is_the_committed_golden`, the reference page drift check
   (`task website:reference:check`, run at integration only), and the
   `exit_codes.len() == 13` assertion at `crates/ocx_sdkgen/src/ir.rs:963`. A C step never
   runs them and never edits those files.
3. **S6.7 is not part of phase 0.** `format: uri` on report pointers needs six roots at
   baseline + 1, so the phase 1 families that bump those roots carry it (F10b, F9, F11).
4. **S6.1 deletes the test** that pins which roots are at 2. The live compat gate test
   already enforces baseline + 1 per root.
5. **`contract.toml`** leaves `published` out and lists `vendor_manifest` as output only.
6. **No task `contract:rotation:check`.** The workflow step calls the script directly.
7. **Every cargo step** runs with `CARGO_BUILD_JOBS=4`. The first cargo step of a worktree
   runs `task git:submodules` first: a fresh worktree has empty `external/` submodules.
8. **No step runs** `task verify`, `task verify:scoped` or a full `cargo test --workspace`.
9. **Rule ids:** the extensible-enum lint is L25; L20 does not exist.
10. **Test counts** in `crates/TEST_TARGET_MAP.toml` are bumped at integration, by no step.
11. **Step numbering** in the plan merges some explorer steps; the plan's step text names the
    explorer steps it covers.
12. **The `patch` v1 descriptor keeps `null`.** The null strip and the `default: null` removal
    apply to five kinds: `config`, `config-v2`, `project`, `project-lock`, `patch-v2`. Section
    "G / P0.6" step 5 says six. `patch` still gets `minimum: 0` and the release comment.
14. **No step regenerates a reference page** under `website/src/content/docs/reference/`.
    `crates/ocx_schema/tests/docs.rs` does not compare pages with the tree; integration runs
    the generator and the drift check.
15. **`cargo test -p ocx_sdkgen` without a filter** ends with `-- --skip real_binary`: that
    test needs a binary only Bazel provides.
13. **The generated step brief** derives its `Test:` line from the first crate path. The test
    command of the plan step replaces it.

## R / P0.10

```text
id: P0.10
files: [
 {
  "path": ".claude/artifacts/adr_interface_freeze.md",
  "action": "create",
  "note": "absent at HEAD; Status Accepted; adr.template.md headings"
 },
 {
  "path": ".claude/artifacts/research_interface_freeze_alignment.md",
  "action": "edit",
  "note": "EXISTS at HEAD, untracked, 309 lines, precedence header present, 0 '/home/' hits. Commit as is."
 },
 {
  "path": ".claude/artifacts/research_interface_freeze_renames.md",
  "action": "edit",
  "note": "EXISTS at HEAD, untracked, 719 lines, 0 '/home/' hits. Add consolidated table after Metadata (before '## Rescan result', line 15); its lines 12-13 already promise it."
 },
 {
  "path": ".claude/artifacts/plan_interface_freeze.md",
  "action": "edit",
  "note": "EXISTS, tracked, already has a Status block; only Status lines advance. No copy step."
 },
 {
  "path": ".claude/rules/arch-principles.md",
  "action": "edit",
  "note": "optional: one row in '## ADR Index' (line 109). No test requires it."
 }
]

--- step 1: Step 1: write adr_interface_freeze.md with the anchors
  files: [".claude/artifacts/adr_interface_freeze.md"]
  brief: Create from adr.template.md (headings: Metadata, Context, Decision Drivers, Industry Context & Research, Considered Options, Decision Outcome, Technical Details, Links, Changelog). Anchored headings so GitHub slugs match: '## Release line' (release-line), '## Naming rule' (naming-rule; R1-R12 one line each from agreed-rule.md lines 7-62), '### Pin K1'..'### Pin K10' (pin-k1..pin-k10; alignment-report section 3 rows), '### Pin P1'..'### Pin P9' (pin-p1..pin-p9; section 5 rows). Also record: D1-D7 (levels stable/experimental/internal; experimental set at 0.7.0 = vendor, export, import; NO runtime opt-in, no OCX_EXPERIMENTAL); rulings of 2026-12-11/12 (alias removed at 1.0.0; invalid OCX_* exits 78; exact missing name exits 79; pending-work is exit 88 PendingWork per correction 12; size on OCI rows, _bytes elsewhere; Rust gate stays authority); 'Rulings on the plan' (pause_ends_at old file discarded; #569 and #276 settled); J1-J16 and C1-C16 (C8 recorded as a pin per correction 5); the 16 plan corrections as a table; Decided renames/Decided to stay lists; an on-disk note per released state file (chain pointer, pause file, render marker, index catalog high-water, host capability record: discarded and rebuilt); and the Supersedes/Amends table (see contracts).
  test_first: Loop: for id in R{1..12} K{1..10} P{1..9} J{1..16} C{1..16}; do grep -q -w "$id" .claude/artifacts/adr_interface_freeze.md || echo missing $id; done  prints every ID today (file absent). Plus a python3 heading-slugifier asserting 21 anchors: release-line, naming-rule, pin-k1..k10, pin-p1..p9.
  test_command: for id in R{1..12} K{1..10} P{1..9} J{1..16} C{1..16}; do grep -q -w "$id" .claude/artifacts/adr_interface_freeze.md || echo missing $id; done; grep -c '/home/' .claude/artifacts/adr_interface_freeze.md
  acceptance: ["Loop prints nothing and grep -c prints 0", "Headings slugify to release-line, naming-rule, pin-k1..pin-k10, pin-p1..pin-p9 (21 anchors)", "Supersedes/Amends table lists each source in contracts with file and anchor", "Alias life reads 1.0.0 (never 0.8.0); pending-work code reads 88; no OCX_EXPERIMENTAL or experimental_not_enabled as live decisions"]

--- step 2: Step 2: consolidated rename table in research_interface_freeze_renames.md
  files: [".claude/artifacts/research_interface_freeze_renames.md"]
  brief: Insert '## Consolidated table' after Metadata. One row per TSV row (192 data rows; TSV has 193 lines incl header) merged with the matching final-rename-list row. Columns: uid | where | released | old | final (one name; split free-text finals such as a052, a053, a055 into one row per type) | package | root(s) | note (correction #). Apply plan section 4: #6 drop a243 (self_view, released positional id), keep a242 package_root and c11_cli_env:m01; #8 a044 and a251 final toolchain_tree, a274 link_target, a059 and c02_from_to_source:m01 keep 'successor' (rows move to kept), a053 PruneOutcome.package kept as package (RefusedEntry, SbomEntry become identifier); #14 add row for config update status checked -> would_update, a219 stands; #2 c10 rows package S1; #9 booleans per J2; #11 wire renames via serde(rename)/wire_words!. Package map: c01/c02/c03 by report type per plan section 6 P1 table (inspect/closure/candidate/vendor -> F1; cascade -> F2; install/pull/which/warm/describe -> F3; deps/lock/update/upgrade -> F4; push/copy/patch publish/tag/layer counts -> F5; signing/attestation/sweep/SBOM/verification -> F6; config chain reports -> F7; patch/script -> F8; announce/claim/forge/index/catalog/export/import -> F9; shell state/env/status -> F10a; self setup/self update/about/version -> F10b; clean/removed/prune/receipt -> F11); c09 state files -> WS1/WS2/WS4/WS6, launch record -> WS3; c10 -> S1; c11 -> C-POS/C-DEPR/C-TOMB.
  test_first: Inline python3 check (not committed): parse table rows, assert count = stated count, package cell in allowed set, no '(' in final column. Red now: section absent.
  test_command: python3 - <<'E'
import re;t=open('.claude/artifacts/research_interface_freeze_renames.md').read()
s=t.split('## Consolidated table')[1].split('\n## ')[0]
print(len([l for l in s.splitlines() if re.match(r'\| [a-z]',l)]))
E
  acceptance: ["Row count equals 192 minus rows dropped by corrections plus rows added, and the intro states the number", "Every row has exactly one package id from {F1..F9,F10a,F10b,F11,S1,WS1,WS2,WS3,WS4,WS6,C-POS,C-DEPR,C-TOMB}", "Rows a059, a243, a053 (PruneOutcome), a044/a251, a274 carry their correction number in the note", "grep -c '/home/' on the file returns 0"]

--- step 3: Step 3: root-version table, arch-principles row, commit
  files: [".claude/artifacts/research_interface_freeze_renames.md", ".claude/rules/arch-principles.md"]
  brief: Add '## Root versions': 62 golden roots (crates/ocx_schema/tests/golden/reports.json 'reports' keys). Columns root | baseline v0.6.8 | expected | package. Derivation: baseline = const of $defs/<Root>/properties/schema_version in crates/ocx_schema/contract/baseline/reports.json (56 roots: 49 at 1, 7 at 2); expected = baseline+1 for each root a ledger break lists (ledger.toml header lines 17-19; gate equality check at compat.rs:1238), else baseline; the 6 roots absent from baseline (ConfigUpgradeReport, ConfigWhyReport, ExportReport, ImportReport, IndexSignReport, VendorReport) stay 1. Correction 1: the 7 baseline-2 roots (PushReport, SignatureReport, AttestationReport, VerificationReport, SbomListingReport, SweepReport<SignatureReport>, SweepReport<AttestationReport>) go to 3; SelfSetupData, ShellStateReport, VerboseShellState are baseline 1, golden already 2, stay 2. Every other baseline-1 root renamed by a package gets 2: derive from the consolidated table's root column. Errors document row: baseline 1 -> 2 (correction 2). Add one ADR Index row to arch-principles.md. Commit the ADR and both research files in one docs commit.
  test_first: python3 check that all 62 golden roots appear with expected = baseline (+1 if renamed). Red now: section absent.
  test_command: task claude:tests
  acceptance: ["62 rows (56 baseline + 6 new); the 7 baseline-2 roots read 3", "SelfSetupData, ShellStateReport, VerboseShellState read 2 with note 'baseline 1 +1'", "Each root with expected > baseline names the causing package", "task claude:tests passes"]
contracts: [
 "Anchors that must resolve in adr_interface_freeze.md: #release-line, #naming-rule, #pin-k1..#pin-k10, #pin-p1..#pin-p9 (21).",
 "ADR Supersedes in part: adr_ocx_interface_contract.md section 'Env contract' (line 336, strict only for hardening variables) and section 'Flag renames - the batched window' (line 424, removal in the next minor); adr_cli_plugin_pattern.md line 38 (Pre-1.0 no stability promise), line 185 (not-found hint) and line 248 (open question 1, Resolved); adr_package_integrations.md D5 (line 85, map vs flat rows) and D16 (line 96, closure envelope); adr_exit_code_taxonomy.md (Amends: gains row for 88 PendingWork; line 128 'error document stays v1' is superseded by errors v2).",
 "ADR Supersedes (plan rows): plan_ocx_interface_contract.md D-43 (line 88: persisted pause file keeps paused_until) and D-44 (line 89: IC-09 root without status keeps dry_run bool), both by the freeze.",
 "adr_patch_config_v2.md: Status line 5 is 'Accepted 2026-12-04 ...'; lines 668 and 522-578 carry 0.7/0.8 version words in examples. Plan section 7 says 'status words' are rewritten at their site: ADR must list which words (grep 'needs ocx >=0.8.0', 'line admits only its own versions') once the owner names them.",
 "Amends AGENTS.md section Stability tiers (made in D7, not here) and .claude/rules/subsystem-interface-contract.md IC-08, IC-13, IC-20, IC-22 (rows listed in design item 5).",
 "Rows in the consolidated table are testable: count, one package id per row, no '+' in final except the identifier triple (identifier + pinned_identifier + digest).",
 "Root version contract: expected = baseline + 1 iff a ledger break lists the root; 62 roots, 7 at 3, 3 at 2 (already), 6 new at 1."
]
generated_files_moved: []
collisions: [
 "Anchors #pin-k*, #pin-p*, #naming-rule, #release-line are cited by P0.5 (exemptions.toml adr field, vocabulary.toml) and D1/D3/D4; P0.10 lands first.",
 "Root versions and errors v2 are consumed by P0.6 (ledger.toml, goldens) and S1; P0.10 only records them.",
 "arch-principles.md ADR Index row may also be wanted by later docs packages."
]
corrections: [
 "The two research copies already exist at HEAD as untracked files with the precedence header and 0 '/home/' hits; the design's copy-and-strip step is done, only a commit remains.",
 "plan_interface_freeze.md is tracked with a Status block already; 'this plan copied' is satisfied.",
 "The consolidated table does not exist yet (renames.md lines 12-13 promise it).",
 "Template says adr_NNNN_topic.md; repo practice is adr_<topic>.md (137 files). Use adr_interface_freeze.md.",
 "alignment-report section 6 question 1 text still says alias 'removed in 0.8.0'; the owner ruling is 1.0.0. ADR must say 1.0.0 and note the research copy is out of date on this point.",
 "D-43 and D-44 live in plan_ocx_interface_contract.md lines 88-89, not in adr_ocx_interface_contract.md (which only mentions D-43 at line 377).",
 "Alignment J15 reverts toolchain_tree to toolchain_dir; plan correction 8 keeps toolchain_tree. Correction wins.",
 "Error slug counts disagree: TSV has 25 c10 rows (22 released, 3 unreleased), correction 2 says 21 released, S1 says 24 renames. Table states its own count.",
 "Correction 1: SelfSetupData, ShellStateReport, VerboseShellState are baseline 1 (not 2); golden is already 2."
]
risks: [
 "Correction 1 lists 7 roots only; any other baseline-1 root with a renamed field also needs baseline+1 under the gate. Derive from the table, or P0.6 reds the compat gate.",
 "Free-text final cells in the TSV (a052, a053, a055, multi-type rows) must be split by hand; ambiguity there flows into F-packages.",
 "Heading text must slugify exactly (pin-k1 etc.); .claude/artifacts is skipped by test_all_markdown_refs_resolve, so a wrong anchor is caught only by the later exemption checks.",
 "Do not write a number of users or a rollout size anywhere."
]
```

## T / P0.1 and P0.2

### P0.1 files
- edit `crates/ocx_schema/contract/contract.toml`: **create**, not edit. Absent at HEAD. It holds the class table.
- create `crates/ocx_schema/contract/KNOWN-MISSES.md`: what neither lane models, namely the index wire, OCI manifests and annotations, state files under OCX_HOME, env meaning, and behaviour at an unchanged spelling. Its path is printed by the gate's red message, which is a later package.
- edit `.gitattributes`: add one line after the `ocx.lock merge=union` line.
- edit `taskfiles/contract.taskfile.yml`: replace the 4-name vendor loop with a copy of every `*.json` golden at the tag.
- edit `test/lint/test_contract_baseline.py`: the exact-set rule becomes a subset rule, and the class table gets a test.

### P0.1 steps
**Step 1. Class table and KNOWN-MISSES.**
- Files: `crates/ocx_schema/contract/contract.toml`, `KNOWN-MISSES.md`, test in `test/lint/test_contract_baseline.py`.
- Change: write the file from the content below. Add `CLASS_TABLE = CONTRACT_DIR/contract.toml`, `UNCLASSED = {"cli", "cli-schema", "surface"}` (`surface` is added by a later package) and a helper `class_problems(repo)`.
- Helper rules:
  - Every `tests/golden/*.json` stem not in `UNCLASSED` must have a `[[schema]]` row whose `path` is `../tests/golden/<stem>.json`.
  - Every row's path must exist.
  - Every row's `direction` and `class` must be in the allowed sets.
  - No row may use `class = "state"` or a `state` document.
  - The problem text for a missing row names the file to edit.
- Design wants fail loudly. A kind added later (for example the index golden) fails the test until the adding package appends its row to `contract.toml`. That is the same file the package already owns, so no edit elsewhere.
- Failing test first (non-deep, in `test/lint/test_contract_baseline.py`):
  - `test_every_golden_has_a_class_row`: green on the real repo.
  - `test_a_golden_without_a_class_row_is_red`: scratch repo with an extra `golden/index.json`.
  - `test_the_class_table_parses_and_carries_no_state_class`.
  - Two of the three are scratch-repo cases and pass or fail in memory, so they fail until `class_problems` and `contract.toml` exist.
- Narrowest command: `cd test && uv run pytest lint/test_contract_baseline.py -k class -q`.
- Acceptance:
  - `tomllib.load` parses `contract.toml`.
  - Each of the 11 non-cli goldens appears exactly once.
  - `cli` and `cli-schema` are absent from the table.
  - No row has `state`.
  - `KNOWN-MISSES.md` names the five classes of miss.

**Step 2. rotate-all, in the taskfile and the baseline lint.**
- Files: `taskfiles/contract.taskfile.yml`, `test/lint/test_contract_baseline.py`.
- Taskfile, in the `rotate` task `cmds[0]` (HEAD lines 18-55):
  - Keep the `REQUIRED` precheck loop over `cli.json errors.json reports.json`.
  - Replace the `for name in cli.json errors.json reports.json vendor-manifest.json` loop.
  - First `rm -f -- "{{.BASELINE}}"/*.json`, so no previous copy outlives a tag that lacks it.
  - Then `git ls-tree --name-only "refs/tags/$TAG" -- "{{.GOLDEN}}/" | grep '\.json$'`.
  - For each name, `git cat-file blob "refs/tags/$TAG:$f" > "{{.BASELINE}}/$(basename "$f")"`.
  - Keep the `RELEASE` write and the `sed '/^\[\[break\]\]/,$d'` ledger truncation unchanged.
  - Keep `cmds[0]` as the script: `rotation_script()` in the test reads `cmds[0]` and asserts `refs/tags/$TAG` is in it.
- Test:
  - Replace `BASELINE_FILES` with `golden_names(repo, tag)`, which lists `*.json` in the tag's golden dir.
  - Subset rule: each baseline `*.json` must equal the tag's blob. The three `REQUIRED_FILES` must be present. Any extra file must be a tag golden. `RELEASE` must be present.
  - Update `rotate()`, the scratch-repo helper, to copy every golden at the tag.
- Failing tests first, in `test/lint/test_contract_baseline.py`:
  - (a) A tag holding `config.json`, rotated with `run_rotation`, gives a baseline with `config.json`. Today it does not.
  - (b) A baseline file differing from the tag's blob is red.
  - (c) A baseline lacking a non-required tag golden is green (subset).
  - Rewrite `test_a_baseline_missing_the_vendor_manifest_its_release_has_is_red` (HEAD about line 215). Under the subset rule it becomes green, so rename it to the (c) case.
  - Keep `test_an_extra_baseline_file_is_red`, where `ledger.toml` is not a tag golden.
  - Keep `test_rotating_to_a_tag_without_the_vendor_manifest_drops_the_old_copy`.
- Narrowest command: `cd test && uv run pytest lint/test_contract_baseline.py -q -m "deep or not deep"`.
- Acceptance:
  - A rotation at a tag with 11 or 13 goldens writes all of them plus `RELEASE`.
  - The old `vendor-manifest.json` copy is dropped when the tag lacks it.
  - The ledger is truncated to its header.
  - A baseline file that differs from the tag blob is still red.
  - The `bash -n` parse test still passes.

**Step 3. Ledger union merge.**
- File: `.gitattributes`.
- Change: after `ocx.lock merge=union` add `crates/ocx_schema/contract/ledger.toml merge=union`.
- Failing test first: put it in `test/lint/test_contract_baseline.py` as `test_the_ledger_merges_by_union`. Run `git check-attr merge crates/ocx_schema/contract/ledger.toml` against `PROJECT_ROOT` and require `union`.
- Narrowest command: `cd test && uv run pytest lint/test_contract_baseline.py -k union -q`.
- Acceptance:
  - The diff is one line.
  - The line is not under the Bazel `MODULE.bazel.lock` comment block.
  - `git check-attr` reports `merge: union`.

### P0.1 contract.toml
```toml
# The document class table: direction, class and reader of every persisted or published document.
# Read by the Rust gate and by schema_lint.py. The cli and cli-schema goldens are not listed (the Rust gate owns cli.json); state files are not an interface and have no class.
schema_version = 1

[[schema]]
path = "../tests/golden/reports.json"
document = "reports"
tool = "ocx"
direction = "output"
class = "output"
role = "report"

[[schema]]
path = "../tests/golden/errors.json"
document = "errors"
tool = "ocx"
direction = "output"
class = "output"
role = "error"

[[schema]]
path = "../tests/golden/vendor-manifest.json"
document = "vendor_manifest"
tool = "ocx"
direction = "output"
class = "output"
role = "bundle"

[[schema]]
path = "../tests/golden/execution-record.json"
document = "execution_record"
tool = "ocx"
direction = "output"
class = "output"
role = "provenance"
borrowed = "camelCase launcher envelope"

[[schema]]
path = "../tests/golden/config.json"
document = "config"
tool = "ocx"
direction = "input"
class = "input-fleet"
role = "config"
reader = "tolerant"
source_format = "toml"

[[schema]]
path = "../tests/golden/config-v2.json"
document = "config_v2"
tool = "ocx"
direction = "input"
class = "input-fleet"
role = "config"
reader = "tolerant"
source_format = "toml"

[[schema]]
path = "../tests/golden/patch-v2.json"
document = "patch_v2"
tool = "ocx"
direction = "input"
class = "input-fleet"
role = "config"
reader = "tolerant"
source_format = "toml"

[[schema]]
path = "../tests/golden/metadata.json"
document = "metadata"
tool = "ocx"
direction = "input"
class = "input-fleet"
role = "other"
reader = "tolerant"

[[schema]]
path = "../tests/golden/project.json"
document = "project"
tool = "ocx"
direction = "input"
class = "input-strict"
role = "config"
reader = "strict"
source_format = "toml"

[[schema]]
path = "../tests/golden/project-lock.json"
document = "project_lock"
tool = "ocx"
direction = "both"
class = "lock"
role = "other"
source_format = "toml"

[[schema]]
path = "../tests/golden/patch.json"
document = "patch"
tool = "ocx"
direction = "both"
class = "wire"
role = "other"
reader = "tolerant"
```
- `published` is deliberately left out. The design's stub shows it, but the `$id` major differs per kind, so the table's author should fill it in. `project-lock` is v4, so a guessed URL would be wrong. Leaving it out is safe because the script requires only five keys, and `published` becomes a "contract key unset" finding only when a lint lane runs.
- `borrowed = "..."` on `execution-record` is my reading of design item K3. Its exact value is a text, but the key is in the script's allowed set.
- `vendor_manifest` is output only. I did not verify whether `ocx import` reads it back; the design says to verify.

### P0.2 files
- create `scripts/contract_rotation_check.py`
- create `scripts/tests/test_contract_rotation_check.py`
- edit `.github/workflows/basic-repo.yml`: new step in the `conventional-commits` job, after "Check conventional commits" (line 42-46).
- edit `.claude/tests/test_workflows.py`: one new test that pins the step.

### P0.2 steps
**Step 1. Script and its test.**
- Interface: `contract_rotation_check.py BASE_SHA HEAD_SHA`. Exit 0 clean, 1 a non-rotation commit touched the baseline, 2 usage or a git failure.
- Module constants:
  - `BASELINE = "crates/ocx_schema/contract/baseline/"`
  - `LEDGER = "crates/ocx_schema/contract/ledger.toml"`
  - `ROTATION_SUBJECT = re.compile(r"^chore\(contract\): rotate the baseline to v\d+\.\d+\.\d+$")`
- Rule:
  - `git rev-list --no-merges BASE..HEAD` gives the commits. Merge commits are skipped.
  - Per commit, `git diff-tree --no-commit-id --name-only -r --root <sha>` gives its files.
  - A commit touching no `BASELINE` path is ignored.
  - A commit touching `BASELINE` counts as a rotation only if its subject matches `ROTATION_SUBJECT` and every touched path starts with `BASELINE` or equals `LEDGER`.
  - Anything else is a finding, printed as `sha subject: path`.
- The existing `scripts/_git.py::git(repo, *args)` raises a loud SystemExit on a git failure. Reuse it, and map its exit to 2.
- Failing tests first, in `scripts/tests/test_contract_rotation_check.py`. They use a scratch git repo and call `main([base, head])`:
  - `feat: x` editing `baseline/reports.json` gives 1.
  - The exact rotate subject touching only `baseline/` and `ledger.toml` gives 0.
  - That subject also touching `src/` gives 1.
  - A commit that does not touch `baseline/` gives 0.
  - A baseline file deleted by a non-rotation commit gives 1.
  - A bad SHA gives 2.
- Pattern to copy: `scripts/dead_path_sweep.py` (small, `ROOT = Path(__file__).resolve().parents[1]`). `scripts/tests/conftest.py` already puts `scripts/` on `sys.path`.
- Narrowest command: `uv run --project test pytest scripts/tests/test_contract_rotation_check.py -q`.
- Registration: nothing by hand.
  - `test_completeness.py` reds a `scripts/*.py` with no `scripts/tests/test_<stem>.py`, so the test file is the registration.
  - `task scripts:lint` runs the pinned ruff over `scripts`.
  - No Bazel target and no taskfile list name scripts.
- Acceptance:
  - The six cases above pass.
  - `test_completeness` is green.
  - `task scripts:lint` is clean.
  - There is no `--self-test` flag, because `test_no_homemade_self_test_harness` forbids it.

**Step 2. Workflow step and its test.**
- Workflow: in the `conventional-commits` job add this step after the cocogitto step.
  - `name: Only a rotation commit touches the contract baseline`
  - `env: BASE_SHA: ${{ github.event.pull_request.base.sha }}` and `HEAD_SHA: ${{ github.event.pull_request.head.sha }}`
  - `run: python3 scripts/contract_rotation_check.py "$BASE_SHA" "$HEAD_SHA"`
  - The job already has `fetch-depth: 0`, `ref: head.sha`, `persist-credentials: false` and `contents: read`. It needs nothing more. The job is `if: pull_request`, so base and head are always set.
  - No `${{ }}` goes inside the `run` line. This matches the `scripts-tests` job, which also routes SHAs through `env`.
- Test: in `.claude/tests/test_workflows.py` add `test_the_rotation_check_runs_on_every_pull_request`. It requires the step in `conventional-commits`, with a run string containing `contract_rotation_check.py`, no `if:`, no `continue-on-error`, and no `${{` inside the `run` value.
- Existing helpers to reuse for step shape: `_load` and `_disarmed` (the latter is used around line 367).
- `BASIC_REPO_JOBS` (line 2889) names jobs only, so adding a step does not change it.
- Narrowest command: `task claude:tests`, or `uv run pytest .claude/tests/test_workflows.py -k rotation_check`. I did not confirm the exact invocation of the second form.
- Acceptance:
  - The step sits in an existing job.
  - Its env inputs are the two SHAs.
  - It cannot be skipped or tolerated.
  - The `scripts-tests` change filter already covers `scripts/**` and `basic-repo.yml`.

### Contracts
- The rotate task at a tag with N goldens writes N `*.json` baseline files plus `RELEASE`. It drops any previous baseline `*.json` the tag lacks, and truncates the ledger to its header.
- `test_contract_baseline` is green when every baseline `*.json` equals the tag blob, the three required files are present, and each extra file is a tag golden.
- Every golden stem not in `UNCLASSED` has exactly one class row in `contract.toml`. A new golden without a row fails with a message naming `contract.toml`.
- `contract.toml` has no `state` class or document.
- `git check-attr merge crates/ocx_schema/contract/ledger.toml` returns `union`.
- `contract_rotation_check.py BASE HEAD` exits 0 when no non-merge commit in `BASE..HEAD` touches `crates/ocx_schema/contract/baseline/` except a commit with the exact rotation subject touching only `baseline/**` and `ledger.toml`.
- It exits 1 on any other commit that touches the baseline, and 2 on an unresolvable SHA.

### Generated or hub files moved
- `test/LINT_FLOOR` is 890 and is a minimum ("fails below"). Adding tests does not require an edit; bump it in the same commit only if the project convention is to ratchet.
- `test/LINT_DEEP_FLOOR` is 2. P0.1 adds only non-deep tests, but the two `@pytest.mark.deep` tests stay.
- No golden changes. No Bazel file changes: `//crates/ocx_schema:contract` globs `contract/**` (BUILD.bazel lines 37-41), so the new files are seen already.
- `baseline/` is not touched by P0.1 (no rotation runs here).

### Collisions
- `taskfiles/contract.taskfile.yml`: the design's WP5 adds a `contract:rotation:check` task here, but P0.2's file list omits it. I recommend no task, because the workflow calls python3 directly. That avoids a second package editing this file.
- `crates/ocx_schema/contract/ledger.toml` is read by the new `merge=union` rule and rewritten by rotate. P0.1 does not edit its content.
- `exemptions.toml` and `waivers/`: no `waivers/` directory exists at HEAD. P0.1 and P0.2 do not touch `exemptions.toml`.
- `.github/workflows/basic-repo.yml` and `.claude/tests/test_workflows.py` are likely touched by other phase-0 packages. The new step goes in a distinct job position (after cocogitto).
- `test/lint/test_contract_baseline.py` is touched by P0.1 only.
- The later index-golden package and a later surface-golden package both edit `contract.toml` or the `UNCLASSED` set.

### Corrections
- The design says `contract:rotate` copies a golden list. At HEAD the loop is a hardcoded 4 names (`cli`, `errors`, `reports`, `vendor-manifest`) and the test pins the same list as `BASELINE_FILES`. Both must change together.
- The design says `execution_record` is `output/output/provenance` with `borrowed`. The research draft file in the input dir has `both/lock`. I followed the design, which says the draft is wrong.
- `crates/ocx_schema/contract/README.md` is not present, and `lane/` does not exist. Both are outside these packages.
- The contract dir also has a `conformance/` tree with `captured_*` and `synthetic_*` cases. Rotation does not touch it.
- The design puts the task `contract:lint` nowhere in these packages, so I left it out.
- `baseline/` at HEAD holds `RELEASE` (`v0.6.8`), `cli.json`, `errors.json` and `reports.json`. It has no `vendor-manifest.json`. Do not re-rotate to pick up the other goldens (design risk 1).

### Risks
- The subset rule lets a deleted non-required baseline file pass. P0.2 is the only guard, and it runs in the PR lane only. A direct push to main or a merge-commit edit bypasses it.
- The rotation check skips merge commits. A baseline edit hidden in a merge commit passes.
- A rotation commit that also edits an unrelated file fails by design, since the allowed set is `baseline/**` and `ledger.toml` only. That follows the design's rule ("also touching src/ must exit 1").
- With `merge=union`, `rotate`'s `sed` truncation is a whole-file rewrite, so a ledger merge conflict with a rotate commit could reintroduce rows. Union merges lines, not tables.
- The `UNCLASSED` set in the test duplicates a fact that lives in the design. If a golden is added and not listed, the test reds. This is intended, per the design.

### Not checked
- I did not confirm whether `ocx import` reads `vendor-manifest.json` back, so its direction in `contract.toml` follows the design's default (output).
- I did not run any test, so no proposed test was shown red and then green.
- I did not read `schema_lint.py` in full. The `published`, `reader` and `borrowed` handling comes from its constants and one grep.
- I did not check `test_lint_tier_guards.py` for an equality check on `LINT_FLOOR`.
- I did not check how `.claude/tests/test_ai_config.py` (lines 2554-2600) treats a new step in `conventional-commits`. It only names `scripts-tests`.
- The `contract.toml` `published` URLs are not filled in.

## G / P0.4

```text
CONTRACTS:
  - compat::diff of base {format:uint8|uint16|uint32|uint64|uint, minimum:0} against current {minimum:0} reports no finding; against {minimum:1} reports B06
  - subset::ALLOWLIST contains x-extensible-enum and compat::diff reports no finding when only that keyword is added or removed
  - a format other than uint* (int32, date-time, uri) added or removed still reports B06

--- step 1: S4.1 differ reads format uint* and minimum:0 as equal
  files: crates/ocx_sdkgen/src/compat.rs, crates/ocx_sdkgen/tests/compat_corpus/b06_uint_format_to_minimum/
  brief: In Schemas::node (compat.rs:283) replace `old_map.get(key) != new_map.get(key)` over CONSTRAINTS by a helper `constraint(map, key) -> Option<Value>`: for key `format` return None when the value starts with `uint`; for key `minimum` return Some(0) when the map has a `format` starting with `uint` and no `minimum`. Everything else unchanged. int32/date-time stay constraints. Corpus dirs are registered by existing on disk (compat_gate.rs cases() read_dir); the keyword-count equality (run.keywords == raw_keys(base)+raw_keys(current)) is unaffected because shallow() counts keys, not values. Add unit tests in compat.rs mod tests: format uint64+minimum 0 vs minimum 0 -> no finding; vs minimum 1 -> one B06 (this is the red demonstration); format uint dropped AND minimum dropped -> B06; format int32 removed -> B06.
  test_first: Add corpus b06_uint_format_to_minimum (red: differ emits B06 at /$defs/ByteSize) plus unit tests uint_format_and_minimum_zero_read_equal, a_changed_minimum_under_a_uint_format_is_b06 in crates/ocx_sdkgen/src/compat.rs mod tests.
  test_command: cargo test -p ocx_sdkgen --test compat_gate every_corpus_case_matches_exactly_and_the_differ_read_every_keyword && cargo test -p ocx_sdkgen --lib compat::tests
  acc: corpus case reports zero findings and the keyword-count equality still holds
  acc: minimum:1 against format uint64 still yields B06 (unit test)
  acc: no other corpus case changes expectation
  acc: cd test && uv run pytest lint/test_compat_corpus.py is green

--- step 2: S4.2 subset allows x-extensible-enum, differ ignores it
  files: crates/ocx_sdkgen/src/subset.rs, crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/compat_corpus/x_extensible_enum_added/
  brief: subset.rs: add `pub const X_EXTENSIBLE_ENUM: &str = "x-extensible-enum";` beside X_ENUM and put it in ALLOWLIST; extend the allowlist unit test. compat::modelled() then accepts it (ALLOWLIST-based), so no U01; node() compares no key it does not name, so no finding. lint.rs DATA_KEYWORDS: add the constant. Do NOT add L25 here (that is P0.6).
  test_first: Corpus case x_extensible_enum_added (red today: U01 `unmodelled keyword x-extensible-enum` on current); subset.rs test asserts ALLOWLIST contains the keyword.
  test_command: cargo test -p ocx_sdkgen --test compat_gate every_corpus_case_matches_exactly_and_the_differ_read_every_keyword && cargo test -p ocx_sdkgen --lib subset::tests && cargo test -p ocx_sdkgen --test contract_lint the_lint_reads_every_node_of_every_document
  acc: x_extensible_enum_added expects findings [] and passes
  acc: reverting the ALLOWLIST line reds the corpus case with U01
  acc: contract_lint reader-floor test stays green
  acc: python corpus lint test_compat_corpus.py green
```

## G / P0.5

```text
CONTRACTS:
  - Rule::ALL contains L19, L21, L22, L23, L24 and not L20; ids sort by string
  - L19-L24 never fire for Kind::Errors, Kind::Cli or Kind::Input
  - vocabulary_for("identifier") == [PackageRef]; vocabulary_for("pinned_identifier") == [PinnedPackageRef]; vocabulary_for("x_bytes") == [ByteSize]
  - a waiver file whose stem is not in AREAS panics; a waiver row with no live finding reds; a row count above its CEILING reds
  - every exemption row carries a non-empty adr

--- step 1: S5.0 areas, vendor-manifest in the live run, ceiling instead of empty-waivers
  files: crates/ocx_sdkgen/tests/contract_lint.rs
  brief: Replace AREAS (:16-24) by F1..F9, F10a, F10b, F11, errors, cli. In live_findings (:80) add ("vendor-manifest", &golden("vendor-manifest"), Kind::VendorManifest); add the same row to the_lint_reads_every_node (:285, minimum 1) so the reader floor covers it; if the new row reds the live test, seed it (vendor-manifest findings today are expected to be zero). Replace no_waiver_remains (:144) with `waivers_never_exceed_their_seeded_ceiling`: a const CEILING: &[(&str, usize)] (area, seeded row count; start at 0 for all) and an assert per area via file stem; an area absent from CEILING is a compile-time-visible omission via a test that every AREAS entry has a CEILING row. Each later step raises its own area ceilings to the seeded count in the same commit. Add a test that a waiver file stem outside AREAS panics (existing behaviour, make it a test).
  test_first: Test `waivers_never_exceed_their_seeded_ceiling` plus `every_area_has_a_ceiling_row` in contract_lint.rs; red demo: plant one waiver row in waivers/F3.toml with ceiling 0 -> red (delete after).
  test_command: cargo test -p ocx_sdkgen --test contract_lint
  acc: AREAS lists exactly F1..F9,F10a,F10b,F11,errors,cli
  acc: vendor-manifest findings are linted and floor-counted
  acc: no_waiver_remains is gone and the ceiling test reds on an unseeded extra row
  acc: the_published_documents_hold_to_the_contract still green

--- step 2: S5.1 L19 identity naming + vocabulary_for identifier split
  files: crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/contract_lint.rs, crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json, crates/ocx_schema/contract/waivers/
  brief: Add `L19 "an identity property is identifier/pinned_identifier/<role>_identifier with its one type"` after L18 in id_enum; applies() to Reports and VendorManifest only (add L19 to the Errors arm exclusion list). Factor the referenced-defs collection from vocabulary_by_name (:363: ref, items, oneOf/anyOf arms) into a helper. vocabulary_for (:709): `pinned_identifier` / `*_pinned_identifier` -> [PinnedPackageRef]; other `identifier` / `*_identifier` -> [PackageRef] only (this makes existing L11 fire on identifier typed PinnedPackageRef: seed those as L11 rows). L19 in properties(): (a) property typed PackageRef/PinnedPackageRef whose name is not identifier|pinned_identifier|<role>_identifier|<role>_pinned_identifier; (b) name ends _pinned_identifier but typed PackageRef, or ends _identifier (not pinned) but typed PinnedPackageRef. Order matters: check the pinned suffix first. Update unit test vocabulary_is_chosen_by_name (:1160). Fixture: add Thing.package typed PackageRef (fires L19 once) and give the fixture a PackageRef def; keep each new property otherwise clean (description, required). Seed: run the live test, map unwaived rows to families, write waivers (expect about 13 reports + 6 vendor-manifest L19 rows, plus L11 rows), raise CEILING.
  test_first: lint.rs unit tests: `package` typed PackageRef fires L19; `identifier` typed PackageRef does not; `identifier` typed PinnedPackageRef fires L11; `from_identifier` typed PinnedPackageRef fires L19. Red fixture pair added to the_red_fixtures_fire_exactly_every_rule.
  test_command: cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint
  acc: L19 exists in Rule::ALL and fires exactly once in the red fixture at the new property
  acc: deleting any one seeded L19 waiver row reds the live test with `unwaived`
  acc: errors red fixture still yields only L16
  acc: every seeded row lives in the file of the family that owns the def

--- step 3: S5.2 L21 bytes and L22 reverse vocabulary, size exemptions
  files: crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/contract_lint.rs, crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json, crates/ocx_schema/contract/exemptions.toml, crates/ocx_schema/contract/waivers/
  brief: Add L21 `a ByteSize property ends _bytes` and L22 `a Digest property is digest/*_digest(s); a Timestamp property ends _at` (reports + vendor-manifest only). vocabulary_for: add `name.ends_with("_bytes")` -> [ByteSize] beside the existing `size` suffix. L21 fires on a property referencing ByteSize whose name does not end `_bytes`; L22 on Digest-typed (direct, items, arms) not named digest|digests|*_digest|*_digests, and Timestamp-typed not ending _at. Permanent exemptions (L21, document reports and vendor-manifest) for `size` on Layer, CandidateOut, ChainOut (both documents) and WatchMember (reports): pointer /$defs/<Def>/properties/size, adr = .claude/artifacts/adr_interface_freeze.md#naming-rule. Everything else seeded (expect ExportReport.written_size and about 6 L22 digest rows). Fixture: Thing.byte_total typed ByteSize (L21) and Thing.committed typed Digest (L22); a Timestamp-typed `created` would collide with existing L11 fixture row, so L22's Timestamp half is covered by a lint.rs unit test only.
  test_first: lint.rs unit tests per rule (fires / does not fire): `written_bytes` as plain integer reds L11; `written_size` typed ByteSize fires L21; `size` typed ByteSize on a def named Layer is exempted only via exemptions.toml; digest typed property named `committed` fires L22.
  test_command: cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint
  acc: the 7 size exemption rows each match a live finding (stale exemption would red)
  acc: deleting one exemption reds with `unwaived`
  acc: L21 and L22 fire once each in the red fixture
  acc: ceilings raised to seeded counts

--- step 4: S5.3 L23 always-emitted booleans and counts
  files: crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/contract_lint.rs, crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json, crates/ocx_schema/contract/waivers/
  brief: Add L23 `booleans, _count integers and _counts objects are required`. Thread the parent's `required` list into properties() (caller :253 has the map; pass `map.get("required")`). Fire when a property is `type: boolean`, or is named *_count / *_counts, or $refs a def whose name ends `Counts`, and is absent from required. required is exactly what serde always emits (reports::settings for_serialize), so Option<bool>/skip_serializing_if show up here. Reports + VendorManifest only. Seed (expect about 24 reports rows: ConfigUpdateData.drift/blocked, ConfigWhyReport.moved, AttestationOutcome.signed ...). Fixture: add Thing.flag boolean NOT in required, and keep dry_run and the other boolean properties in required.
  test_first: lint.rs unit tests: boolean outside required fires, inside does not; `layer_count` absent from required fires; `$ref` to FooCounts absent fires.
  test_command: cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint
  acc: L23 fires once in the red fixture
  acc: every seeded L23 row reds when deleted
  acc: no existing red-fixture pair moved
  acc: errors document unaffected

--- step 5: S5.4 L24 status words and L18 extension
  files: crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/contract_lint.rs, crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json, crates/ocx_schema/contract/waivers/
  brief: L24: for each `status` property that $refs a def with x-ocx-enum, flag each entry whose value is in BANNED_STATUS or starts `already_` or contains `dry`, at pointer /$defs/<Def>/x-ocx-enum/<i>/value, deduplicated per def. BANNED_STATUS is NOT in agreed-rule.md (R5 states the allowed vocabulary only): derive it from final-rename-list.md rows 122-131, 297, 592 and write it as a const with that source named: ok, none, success, completed, planned, no_op, cached, checked, plus prefix already_. Seeds: about 14 values (BootstrapStatus.already_present, ConfigUpdateStatus.already_current/checked, ConfigUpgradeStatus.none, CopyStatus.planned, LegacyRefreshStatus.ok, ListingStatus.success, ManagedConfigStatusKind.already_adopted, PullStatus.cached, SelfSetupStatus.completed/no_op, SlotStatus.ok, SuccessorStatus.none, SweptStatus.completed). L18 extension: ban property names dry_run (anywhere, today only beside status), outcome, disposition, desc_status in every report object (about 12 seeds). Existing dry_run fixture pointer stays the same. Fixture: a `status` property of a def with value `completed`. Raise ceilings, update README :17 to L01-L25 wording (L25 lands in P0.6; write `L01-L24 except L20` now and amend in P0.6).
  test_first: lint.rs unit tests: status enum containing `completed` fires L24; containing `succeeded` and `would_pull` does not; `dry_run` with no `status` beside it fires L18; `outcome` property fires L18.
  test_command: cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint
  acc: BANNED_STATUS cites its source rows in a comment
  acc: L24 fires once at the red-fixture def, L18 fixture pairs unchanged plus none new
  acc: seeded rows go to the family owning the enum def
  acc: all seeded L24 and L18 rows are deletable only together with the value rename (stale row reds)
```

## G / P0.6

```text
CONTRACTS:
  - schema_for(config|config-v2|project|project-lock|patch|patch-v2) contains no `null` type, no `default: null`, no `format: uint*`
  - schema_for(reports|errors|vendor-manifest|execution-record) contains no `format: uint*`; every integer that had one has minimum 0
  - every node holding x-ocx-enum in reports, errors and vendor-manifest also holds x-extensible-enum:true
  - reports golden validates null, {} and a string as invalid, and {"schema_version":1} as valid
  - schema_for("config-v2") $id is https://ocx.sh/schemas/config/v2.json; patch-v2 is .../patch/v2.json; vendor-manifest is .../vendor-manifest/v1.json; every served path equals its $id path

--- step 1: S6.1 delete the pinned-at-two version-list test
  files: crates/ocx_schema/src/reports.rs
  brief: Delete roots_start_at_one_except_those_with_a_recorded_break_at_two (reports.rs:493-516). Reason: it pins the exact list at 2 and forbids 3, and the live compat_gate test (the_live_goldens_hold_against_the_baseline_and_the_ledger, compat_gate.rs:693) already enforces baseline+1 per root. compat::version_violations is private and ocx_sdkgen is not a dependency of ocx_schema, and the Bazel ocx_schema_test target carries no contract/ data, so a rewritten baseline read is not available. Keep every_root_is_a_top_level_wrapper_over_its_payload (62-root count) untouched.
  test_first: Characterisation: run the live gate test before deleting to show it is green and covers versions; then temporarily set one root literal to 3 and show compat_gate reds with a Version violation (do not commit the mutation).
  test_command: cargo test -p ocx_sdkgen --test compat_gate the_live_goldens_hold_against_the_baseline_and_the_ledger && cargo test -p ocx_schema --lib reports::tests
  acc: the test is gone from reports.rs
  acc: compat_gate live test still green
  acc: a root at version 3 reds compat_gate (shown once)
  acc: P1 families can set any root to baseline+1 without touching reports.rs

--- step 2: S6.2 uint format becomes minimum:0
  files: crates/ocx_schema/src/reports.rs, crates/ocx_schema/src/lib.rs, crates/ocx_schema/tests/golden/reports.json, crates/ocx_schema/tests/golden/errors.json, crates/ocx_schema/tests/golden/vendor-manifest.json, crates/ocx_schema/tests/golden/execution-record.json
  brief: Add `pub(crate) fn uint_to_minimum(map)` in reports.rs: when `format` is a string starting `uint`, remove it and `entry(minimum).or_insert(0)`. Call it per node inside publish (after ANNOTATIONS removal, before the opaque guard is passed: opaque nodes untouched) and inside normalize's object arm (execution record). int32 stays. Regenerate the four goldens (cargo run -q -p ocx_schema -- <kind> > golden). Zero ledger rows: P0.4 normalisation. Metadata and cli-schema keep format uint (metadata is not in the design list; cli-schema unpublished).
  test_first: reports.rs unit test: publish of a schema with an integer property {format: uint64, minimum: 0} gives {type:integer, minimum:0} with no format, and {format: int32} keeps it; ocx_schema lib test: no `"format": "uint` in reports, errors, vendor-manifest, execution-record schema_for output (red before).
  test_command: cargo test -p ocx_schema --lib && cargo test -p ocx_schema --test golden_schemas && cargo test -p ocx_sdkgen --test compat_gate --test contract_lint
  acc: the four goldens contain no format uint*
  acc: compat_gate live test green with NO new ledger row
  acc: shared_defs test (vendor-manifest vs reports defs identical) green
  acc: contract_lint floor test green

--- step 3: S6.3 x-extensible-enum plus L25
  files: crates/ocx_schema/src/reports.rs, crates/ocx_sdkgen/src/lint.rs, crates/ocx_sdkgen/tests/contract_lint.rs, crates/ocx_sdkgen/tests/fixtures/contract_lint_red.json, crates/ocx_sdkgen/README.md, crates/ocx_schema/tests/golden/reports.json, crates/ocx_schema/tests/golden/errors.json, crates/ocx_schema/tests/golden/vendor-manifest.json
  brief: publish(): after open_enum, if the node holds X_ENUM insert `x-extensible-enum: true` (covers open_enum output and errors.rs hand-built enums, no errors.rs edit). Update reports.rs tests that assert exact open_enum output (:693 and :713 json! literals). lint.rs: add `L25 "x-extensible-enum is present exactly when x-ocx-enum is"` (applies to Reports, Errors, VendorManifest); check in node_rules: flag present-without-x-ocx-enum and x-ocx-enum-without-flag(value true). Same commit: red fixture pairs (Thing.mode fires; add Thing.stray with the flag only), contract_lint DATA_KEYWORDS (:157), README :17 -> L01-L25 minus L20. Regenerate reports, errors, vendor-manifest. L25 must not land before the post-pass or the live test reds on every x-ocx-enum node.
  test_first: lint.rs unit tests: x-ocx-enum without flag fires L25; flag without x-ocx-enum fires L25; both present is clean. reports.rs: a documented const oneOf publishes with x-extensible-enum true.
  test_command: cargo test -p ocx_schema --lib reports::tests && cargo test -p ocx_schema --test golden_schemas && cargo test -p ocx_sdkgen --lib lint::tests && cargo test -p ocx_sdkgen --test contract_lint --test compat_gate
  acc: every x-ocx-enum node in the three goldens carries the flag (68 + 5 + 3)
  acc: L25 fires exactly twice in the red fixture (mode and stray)
  acc: no waiver row for L25 exists
  acc: compat_gate green with no ledger row

--- step 4: S6.4 reports root constrains a bare instance
  files: crates/ocx_schema/src/reports.rs, test/lint/test_reports_root_constrains.py, crates/ocx_schema/tests/golden/reports.json
  brief: In reports_schema (:116-126) insert `type: object` and `required: [schema_version]` into the document map after `$id` (not anyOf: L01, ALLOWLIST and ADR V17 refuse it). Both keywords are in ALLOWLIST; compat reports() charges root keys wholesale (compat.rs:547-550) so no finding and no ledger row. New python test loads the golden, validates null, {}, "x", [] and expects each to raise; {"schema_version":1} validates (positive control). Regenerate reports.json. If the SDK ir/golden test reds on the new root keys, regenerate the SDK golden.
  test_first: test/lint/test_reports_root_constrains.py (red today: golden has no root type/required, so null validates).
  test_command: cd test && uv run pytest lint/test_reports_root_constrains.py && cd .. && cargo test -p ocx_schema --test golden_schemas reports_schema_matches_golden && cargo test -p ocx_sdkgen --test contract_lint --test compat_gate --test sdk_rust
  acc: null, {} and "x" fail validation against the golden and the control passes
  acc: reports.json root has type object and required [schema_version], no anyOf
  acc: contract_lint L09/L17 stay clean
  acc: compat_gate green with no new row

--- step 5: S6.5 TOML kinds: null strip, default:null, uint, uri, tool-releases comment
  files: crates/ocx_schema/src/lib.rs, crates/ocx_schema/src/reports.rs, crates/ocx_schema/tests/schema_outputs.rs, crates/ocx_schema/tests/golden/config.json, crates/ocx_schema/tests/golden/config-v2.json, crates/ocx_schema/tests/golden/project.json, crates/ocx_schema/tests/golden/project-lock.json, crates/ocx_schema/tests/golden/patch.json, crates/ocx_schema/tests/golden/patch-v2.json
  brief: lib.rs: add Shape::Toml; schema_for maps config, config-v2, project, project-lock, patch, patch-v2 to it (metadata stays Deserialized). generate_schema Toml arm: one recursive walk that (1) strips null from type arrays and anyOf/oneOf using reports::strip_null/is_null_branch (make pub(crate)), applied to every node; (2) removes `default` when it is null (other defaults stay: docs/read.rs:368 prints them); (3) uint_to_minimum; (4) adds format:uri to a string-typed property named `url` or ending `_url` (config, config-v2: fulcio_url, rekor_url; run after the null strip so the type is plain string); (5) the five editor kinds config, config-v2, project, patch, patch-v2 get root $comment `tool-releases: >=0.7.0` through the existing comment parameter (project-lock keeps its own comment). Fix schema_outputs.rs:603 expectation to ["string"]. optional_ref_target (lib.rs:541) already falls back to a bare $ref. Check the docs generator test; if tests/docs.rs reds run `task website:reference:generate` and commit the pages. Regenerate the six goldens.
  test_first: lib.rs unit test: `"null"` and `"default": null` and `"format": "uint` do not occur in the six kinds' schema_for output (red today: config 67 null, project 16); schema_outputs.rs toolchain_dir assertion changed to ["string"] first (red).
  test_command: cargo test -p ocx_schema --lib && cargo test -p ocx_schema --test schema_outputs --test golden_schemas --test docs_generator
  acc: six goldens hold no null type, no default:null, no format uint*
  acc: config and config-v2 fulcio_url and rekor_url are {type:string, format:uri}
  acc: five editor kinds carry the $comment, project-lock unchanged
  acc: existing schema_outputs and lib.rs schema tests pass unmodified apart from the toolchain_dir assertion

--- step 6: S6.6 id moves and the vendor-manifest served path
  files: crates/ocx_schema/src/lib.rs, crates/ocx_schema/tests/schema_outputs.rs, crates/ocx_schema/BUILD.bazel, website/schema.taskfile.yml, website/tests/schemas-index.test.mjs, website/src/content/docs/reference/machine-interface.md, .claude/artifacts/adr_patch_config_v2.md, test/lint/test_schema_served_paths.py, crates/ocx_schema/tests/golden/config-v2.json, crates/ocx_schema/tests/golden/patch-v2.json
  brief: lib.rs: config-v2 $id -> https://ocx.sh/schemas/config/v2.json (:107), patch-v2 -> .../patch/v2.json (:112); kind strings and golden file names unchanged; update tests :233 and :254. schema_outputs.rs id table (~:612-625): add rows config-v2, patch-v2, patch and vendor-manifest (v1). BUILD.bazel genrule: outs and cmds config-v2/v1.json -> config/v2.json, patch-v2/v1.json -> patch/v2.json, vendor-manifest/v2.json -> v1.json (genrule comment 'eleven' stays 11). schema.taskfile.yml expected list: config/v1, config/v2, errors/v1, execution-record/v1, metadata/v1, patch/v1, patch/v2, project-lock/v4, project/v1, reports/v1, vendor-manifest/v1 (C-locale sort, as today: hyphen before slash). schemas-index.test.mjs PUBLISHED same list. machine-interface.md:148 -> v1 (vendor-manifest.md:136 is already v1). adr_patch_config_v2.md:1878 -> `config/v2.json` and `patch/v2.json`; sections 7.8.4 and 7.12.2 are WS1 phase 1. New lint test derives paths from each golden's $id (schemas/<kind>/vN.json from the URL) and asserts BUILD.bazel outs, taskfile expected and PUBLISHED equal that set, red against HEAD (vendor v2, config-v2 paths).
  test_first: lib.rs id asserts and schema_outputs.rs id-table rows edited first (red); test/lint/test_schema_served_paths.py (red against HEAD files).
  test_command: cargo test -p ocx_schema --lib && cargo test -p ocx_schema --test schema_outputs --test golden_schemas && cd test && uv run pytest lint/test_schema_served_paths.py && cd ../website && node --test tests/schemas-index.test.mjs
  acc: rg 'config-v2/v1|patch-v2/v1|vendor-manifest/v2' crates website returns nothing (outside .claude plan/system_design history)
  acc: the served-path lint test is green and was red before the edit
  acc: goldens differ from HEAD only in the $id line (given S6.2-S6.5 already applied)
  acc: no ledger row added (documents are not in the baseline)

--- step 7: S6.7 (HOLD) format:uri on report pointers, with ledger rows
  files: crates/ocx_schema/src/reports.rs, crates/ocx_schema/tests/golden/reports.json, crates/ocx_schema/contract/ledger.toml
  brief: Run only when About, VersionData, VerboseVersionData, AnnounceReport, ClaimReport and PackagePrune are already at schema version 2 (phase-1 families F10b, F9, F11 bump them via their renames) or after bumping their six `SCHEMA_VERSION` literals (about.rs:74, version.rs:86 and :101, announce.rs, claim.rs, package_prune.rs). publish(): format:uri for a plain string property named url or ending _url. Append one ledger block: four B06 rows at /$defs/CiInfo/properties/run_url, /$defs/AnnounceReport/properties/pull_request_url, /$defs/ClaimReport/properties/pull_request_url, /$defs/PruneIndexReport/properties/url with the subjects the gate prints; paste the stanzas the gate prints. Regenerate reports.json (and vendor-manifest if any url exists: none today).
  test_first: reports.rs unit test: string property `run_url` publishes with format uri; compat_gate live test reds first with 4 Unacknowledged B06 findings and 6 Version violations, then green after rows and bumps.
  test_command: cargo test -p ocx_schema --lib reports::tests && cargo test -p ocx_schema --test golden_schemas reports_schema_matches_golden && cargo test -p ocx_sdkgen --test compat_gate the_live_goldens_hold_against_the_baseline_and_the_ledger
  acc: exactly the four pointers carry format uri and four B06 rows match them (no stale row)
  acc: each of the six roots is baseline+1
  acc: lint L12 stays clean (only date-time is vocabulary-owned)
```

## C / P0.7

```text
CONTRACTS:
  - config_why.rs tests no longer import push or config_upgrade types (grep-checkable)
  - PushReport omits kind, tags_written, superseded_bases, requires_changed, lints when unset; kind serializes config_v2 (asserted in push.rs)
  - ConfigUpgradeReport{status:not_moved,to} serializes exactly {status,to} (asserted in config_upgrade.rs)

--- step 1: Copy the ConfigUpgradeReport assertion into config_upgrade.rs
  files: crates/ocx_cli/src/api/data/config_upgrade.rs
  brief: In `mod tests` add `a_status_with_a_successor_serializes_status_and_to`: body = config_why.rs :470-479 verbatim (report with status NotMoved, to Some("corp/cfg:2"); assert_eq! to json!({"status":"not_moved","to":"corp/cfg:2"})). Leave config_why.rs untouched.
  test_first: The new test itself, characterization. Show red once by editing the expected "not_moved" to "moved" locally, then revert (do not commit).
  test_command: cargo test -p ocx --lib api::data::config_upgrade::tests
  acc: new test passes in config_upgrade.rs
  acc: assertion text byte-identical to config_why.rs :470-479 except the `ConfigUpgradeReport`/`ConfigUpgradeStatus` imports now come from `super::*`
  acc: config_why.rs not in the diff of this step

--- step 2: Copy the PushReport assertion into push.rs
  files: crates/ocx_cli/src/api/data/push.rs
  brief: In `mod tests` (:357) add `push_report_omits_unset_keys_and_serializes_kind`: body = config_why.rs :481-497 verbatim; `PushKind` import `use super::PushKind` (PushReport already imported :362); parse via existing `pkg()` is optional, keep the original parse_with_default_registry call to stay byte-identical.
  test_first: The new test itself. Show red once by changing the expected "config_v2" to "config" locally, revert.
  test_command: cargo test -p ocx --lib api::data::push::tests::push_report_omits_unset_keys_and_serializes_kind
  acc: test passes in push.rs
  acc: assertions byte-identical to the source block
  acc: no other test in push.rs modified

--- step 3: Delete the moved halves from config_why.rs
  files: crates/ocx_cli/src/api/data/config_why.rs
  brief: Remove `use ...config_upgrade::{...}` (:449), `use ...push::{PushKind, PushReport}` (:451) and the blocks :469-497. The test keeps its name and the RuleOut half. Then `grep -n 'PushReport\|ConfigUpgradeReport' config_why.rs` must hit zero lines inside the tests module (ConfigWhyReport non-test code may keep ConfigLayerOut etc.).
  test_first: Steps 1 and 2 are the safety net: both new tests already green before this deletion.
  test_command: cargo test -p ocx --lib api::data::config_why::tests::report_types_serialize_snake_case_and_omit_unset
  acc: grep PushReport in config_why.rs: 0 hits
  acc: grep ConfigUpgradeReport in config_why.rs: 0 hits
  acc: the RuleOut assertions are unchanged and green
  acc: test count net +2 (floor note in risks)
```

## C / P0.9

```text
CONTRACTS:
  - ExitCode::PendingWork as u8 == 88; ExitCode::ALL.len()==14 with 88 last
  - PendingWork.category()==Internal, kind not published (docs page and error document never carry it)
  - no detail slug exits 88; no command returns it yet (phase 1)
  - 3-slug rule applies to every code except Success and PendingWork
  - CONTRACT rows: config update and config upgrade and self update declare report_then_fail; lock declares [report, Empty]

--- step 1: Variant 88 PendingWork in ocx_exit
  files: crates/ocx_exit/src/exit_code.rs, crates/ocx_exit/src/error_category.rs
  brief: Add `/// A --check found work pending; never an error, never in an error document.\n PendingWork = 88 => Internal, "A --check found work pending; run the command without --check to apply it";` after Unsupported (exit_code.rs :67). Summary must pass every_code_has_a_one_line_summary (no trailing period, no `[` or `::`). Add pinned_value arm `ExitCode::PendingWork => 88` (:209), extend all_lists_every_code list with 88 (:222), add exit_code_pending_work_is_88 test. Add the (PendingWork, Internal) row and count 14 in error_category.rs. Success is modelled today as an ordinary variant: category Internal, no detail rows, skipped by the 3-slug test and by docs read.rs kind; PendingWork copies exactly that.
  test_first: exit_code_pending_work_is_88 in exit_code.rs tests: `assert_eq!(ExitCode::PendingWork as u8, 88)`; does not compile until the variant exists. Also pinned_value is wildcard-free so the missing arm is an E0004 red.
  test_command: cargo test -p ocx_exit
  acc: ExitCode::ALL ends with PendingWork, 14 entries; test lists 88 last
  acc: retired_numbers_are_never_reused green (88 not in RETIRED)
  acc: error_category_total_over_exit_codes lists 14 rows incl. (PendingWork, Internal)
  acc: every_code_has_a_one_line_summary green

--- step 2: IC-22 exemption and the no-slug guard in ocx_cli exit.rs
  files: crates/ocx_cli/src/exit.rs
  brief: Change the filter at :312 to `!matches!(code, ExitCode::Success | ExitCode::PendingWork)`. Add `no_detail_row_exits_pending_work`: registry non-empty assert, then no row with exit_code == ExitCode::PendingWork. Update the doc comment of the 3-slug test ('any ExitCode but Success and PendingWork').
  test_first: Red check: before the filter edit, with the variant from step 1 present, every_exit_code_carries_at_least_three_distinct_detail_slugs fails naming `PendingWork (88): 0 distinct slugs`. Commit the filter edit after seeing that red. no_detail_row_exits_pending_work is green by construction; prove it red by temporarily adding a detail row with code PendingWork locally.
  test_command: cargo test -p ocx --lib exit::tests::every_exit_code_carries_at_least_three_distinct_detail_slugs exit::tests::no_detail_row_exits_pending_work
  acc: removing the exemption turns the 3-slug test red on PendingWork (shown once)
  acc: no registry row exits 88
  acc: detail_rows_snapshot_matches_the_registry is not touched and stays green (no slug added here)

--- step 3: Docs model: PendingWork has no error kind, count 14
  files: crates/ocx_schema/src/docs/read.rs, crates/ocx_schema/tests/docs.rs
  brief: read.rs :254 match arm becomes `ExitCode::Success | ExitCode::PendingWork => String::new()`. docs.rs EXIT_CODE_COUNT 14. New test pending_work_has_no_kind_and_no_slugs: find code 88 in model().exit_codes; assert kind empty, slugs empty, name PendingWork, summary equals ExitCode::PendingWork.summary().
  test_first: pending_work_has_no_kind_and_no_slugs: red before the read.rs arm (kind would be `internal`). model_holds_every_exit_code_in_declaration_order is red on count until step 1+constant land.
  test_command: cargo test -p ocx_schema --test docs
  acc: kind is empty for 88 (page prints no `Error kind` line)
  acc: EXIT_CODE_COUNT == ExitCode::ALL.len() == 14
  acc: exit_codes_page_names_every_code_and_meaning green

--- step 4: Output-mode rows in leaf.rs (declarations only)
  files: crates/ocx_cli/src/command/leaf.rs, crates/ocx_cli/src/command/contract.rs
  brief: ConfigUpdate :211 -> [report::<ConfigUpdateData>(), report_then_fail::<ConfigUpdateData>()]. ConfigUpgrade :215 -> [report::<ConfigUpgradeReport>(), report_then_fail::<ConfigUpgradeReport>()]. SelfUpdate :433 gains report_then_fail::<SelfUpdateData>() and report_then_fail::<UpdateCheckData>() after the two report rows. Lock :254 -> [report::<LockReport>(), Empty]. Add `use` nothing new (Empty already imported). Add a unit test (contract.rs tests mod or leaf.rs) `pending_work_leaves_declare_their_failing_modes`: look up CONTRACT rows by path ["config","update"],["config","upgrade"],["self","update"],["lock"] and assert each declared mode list.
  test_first: pending_work_leaves_declare_their_failing_modes red before the row edits.
  test_command: cargo test -p ocx --lib command::contract
  acc: 4 rows changed exactly as listed, no other Leaf row in the diff
  acc: no execute() or Printable code changed (modes are declarations: only cli.json, version.rs commands map keys and sdkgen read them)
  acc: ocx_schema cli.rs contract_findings still clean (roots already registered)
  acc: Lock first mode is still Report, so existing consumers of CONTRACT[..].2[0] are unchanged

--- step 5: ADR, IC-22 row and exit-code rule text
  files: .claude/artifacts/adr_exit_code_taxonomy.md, .claude/rules/quality-rust-exit_codes.md, .claude/rules/subsystem-interface-contract.md
  brief: ADR: add row 88 to the code table :55-63 plus a short 'Verdict code' section (success-class, no error.kind, no slug, never in an error document; first use in phase 1 for --check). quality-rust-exit_codes.md: enum block + one bullet in Choosing a code + case-statement line. IC-22 row only in the interface rule. Docs only, one chore/docs commit.
  test_first: Docs: task claude:tests is the check (catalog and ADR anchor links). No code test.
  test_command: task claude:tests
  acc: IC-22 row names Success and PendingWork as slug-exempt
  acc: ADR table lists 88 and states 83-87 remain retired
  acc: rule enum lists 88; no other IC row edited
```

## C / P0.8

```text
CONTRACTS:
  - removed::find(argv) returns None for every argv while REMOVED is empty
  - deprecated::warn_used writes nothing while FLAGS is empty; its line format is `warning: {old} is deprecated and will be removed in 1.0.0; use {new}`
  - deprecated::REMOVAL displays as 1.0.0
  - Leaf::stability() is Stable for every leaf
  - CliRefusal::RemovedSpelling exits 64 with detail slug removed_spelling
  - ocx_env::check_declared() returns Ok(()) on every environment; apply_env calls it first
  - stability.rs holds no gate and reads no variable

--- step 1: CliRefusal::RemovedSpelling (slug removed_spelling, UsageError 64)
  files: crates/ocx_cli/src/app/refusal.rs
  brief: Add variant `#[error("{0}")] #[exit(UsageError, slug = "removed_spelling", summary = "The command or flag spelling was removed; the replacement is named")] RemovedSpelling(String)`. Summary: one line, no trailing period (detail summaries are shared across the registry; mirror the neighbours). No ExperimentalNotEnabled. The families! row for CliRefusal (exit.rs :145 rows_only) picks it up automatically. Add `#[cfg(test)] mod tests` in refusal.rs.
  test_first: refusal.rs test removed_spelling_exits_64_under_its_slug: `crate::exit::tests::assert_detail(&CliRefusal::RemovedSpelling("x".into()), "removed_spelling")` and `assert_eq!(crate::exit::classify_error(&e), ocx_exit::ExitCode::UsageError)`. Red: variant missing (compile error).
  test_command: cargo test -p ocx --lib app::refusal
  acc: slug removed_spelling is registered under UsageError (assert_detail passes)
  acc: one_slug_carries_one_exit_code and every_exit_code_carries_at_least_three_distinct_detail_slugs still green
  acc: no ExperimentalNotEnabled anywhere (grep)

--- step 2: removed.rs tombstone stub
  files: crates/ocx_cli/src/command/removed.rs, crates/ocx_cli/src/command.rs
  brief: Minimal contents: `pub enum Removed { Command { parent: &'static [&'static str], name: &'static str }, Flag { path: Leaf, old: Spelling } }` (Spelling from deprecated.rs, so step 3 comes first or create both in one commit); `pub struct Tombstone { pub spelling: Removed, pub release: ocx_env::Release, pub replacement: &'static str }`; `pub static REMOVED: &[Tombstone] = &[];` `pub fn find(argv: &[std::ffi::OsString]) -> Option<&'static Tombstone> { REMOVED.iter().find(|_| false) }` simplest: body `let _ = argv; None`; `impl Tombstone { pub fn old(&self) -> String; pub fn help(&self) -> String }` (old = `ocx run` / `--flag` text from Leaf path join, help = `use {replacement}`). Mod line in command.rs.
  test_first: unit test in removed.rs: find_matches_nothing_while_the_table_is_empty: find on ["ocx","run","x"], ["ocx","package","push","-c","x"], ["ocx"] all None; and REMOVED.is_empty(). Red: file missing.
  test_command: cargo test -p ocx --lib command::removed
  acc: module compiles with no warnings under clippy (types pub, used by app.rs)
  acc: find() has exactly the design signature
  acc: REMOVED empty

--- step 3: deprecated.rs restored, empty FLAGS, REMOVAL 1.0.0
  files: crates/ocx_cli/src/command/deprecated.rs, crates/ocx_cli/src/command.rs
  brief: Restore from `git show a801397cf^:crates/ocx_cli/src/command/deprecated.rs`: keep Spelling (+Display, is_spelled), RenamedFlag, renamed_flag! macro (arg_id `deprecated_<old>`), renamed_flags_used (try_contains_id before value_source). Drop RenamedCommand/COMMANDS and the 3 command rows (ruling: command renames become tombstones; hidden-variant windows are not in this plan; keep types only if the design WP5 needs commands: it does not). Drop all 8 old rows; `pub static FLAGS: &[RenamedFlag] = &[];`. Replace REMOVAL_RELEASE use with `pub const REMOVAL: ocx_env::Release = ocx_env::Release { major:1, minor:0, patch:0 };`. notice(): `warning: {old} is deprecated and will be removed in {REMOVAL}; use {new}` with old/new = path text + Spelling (`login --verify`? design says the flag form; use old_text/new_text of the old file: `ocx login --no-verify` is NOT used; use bare spellings `--no-verify`/`--no-probe` as in the ruling). `pub fn warn_used(matches: &ArgMatches)` loops renamed_flags_used and eprintln!s notice (direct stderr, not ui().warn, which is a log line off a TTY). Delete the old tests that name removed rows; keep none that reference deleted leaves (Leaf::Run etc. no longer exist).
  test_first: unit tests: (a) notice_names_old_new_and_1_0_0: build a local test-only RenamedFlag via renamed_flag!(Login, Long("no-verify") => Long("no-probe")) and assert exact string `warning: --no-verify is deprecated and will be removed in 1.0.0; use --no-probe`; Leaf::Login must exist at HEAD (check). (b) renamed_flags_used_is_empty_for_every_leaf_while_flags_is_empty with a parsed `about` ArgMatches. Red: file missing.
  test_command: cargo test -p ocx --lib command::deprecated
  acc: REMOVAL displays as 1.0.0 (quoted as literal in test, not read from the constant)
  acc: FLAGS is empty; warn_used prints nothing for any argv
  acc: no RenamedCommand and no references to deleted Leaf variants

--- step 4: stability.rs level table and config_keys.rs
  files: crates/ocx_cli/src/command/stability.rs, crates/ocx_cli/src/app/config_keys.rs, crates/ocx_cli/src/command.rs, crates/ocx_cli/src/app.rs
  brief: stability.rs: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Stability { Stable, Experimental, Internal }`, `pub const fn as_str(self) -> &'static str` ("stable","experimental","internal"), `impl Leaf { pub const fn stability(self) -> Stability { let _ = self; Stability::Stable } }` (one row function; phase 1 replaces body with a match). NO gate(), NO env read, NO refusal. config_keys.rs: `pub static CONFIG_KEYS: &[(&str, &str)] = &[];` ((flag, dotted config key)). Mod lines in command.rs and app.rs.
  test_first: stability.rs test: as_str words are the three published spellings, and every Leaf::ALL entry reports Stable (phase 1 edits this assertion). config_keys.rs test: CONFIG_KEYS is empty (placeholder; skip if clippy objects, then rely on compilation). Red: module missing.
  test_command: cargo test -p ocx --lib command::stability
  acc: no ExperimentalNotEnabled, OCX_EXPERIMENTAL or gate symbol exists (grep)
  acc: Leaf::stability is the only row function
  acc: cargo check -p ocx clean

--- step 5: ocx_env::check_declared() stub and its call in apply_env
  files: crates/ocx_env/src/lib.rs, crates/ocx_env/src/tests.rs, crates/ocx_cli/src/app/context_options.rs
  brief: lib.rs: `/// Refuses a declared variable whose value is outside its grammar (filled in phase 1). pub fn check_declared() -> Result<(), InvalidEnv> { Ok(()) }`. context_options.rs apply_env :176: first statement `ocx_env::check_declared()?;` before the `typed` capture. Do NOT touch context.rs check_hardening_env (:261, :1891), seam.rs or vars.rs.
  test_first: ocx_env tests.rs: check_declared_accepts_a_clean_environment using overrides::lock() and env.set(&OCX_REMOTE, "banana") then Ok(()) (documents that the stub is lenient; WP-E flips it). Red: fn missing. Call-site proof: existing apply_env_refuses_an_unparsable_refusing_variable (context_options.rs :368) and apply_env_turns_on_the_switches... :258 stay green unchanged.
  test_command: cargo test -p ocx_env check_declared
  acc: check_declared returns Ok for every environment
  acc: apply_env's first call is check_declared()? (diff)
  acc: existing apply_env tests and seam tests unchanged and green

--- step 6: No-op hook calls in run_from
  files: crates/ocx_cli/src/app.rs
  brief: Three call sites, nothing for stability (ruling 1). (1) before `parse(...)` at :89: `if let Some(tombstone) = removed::find(&argv) { return Err(CliRefusal::RemovedSpelling(tombstone.help()).into()); }` one site covers both 'before parse' and 'before plugin dispatch' because find reads argv and runs ahead of the External arm (:136); WP3 owns the two-line stderr and JSON rendering, so this arm stays crude and unreachable (REMOVED empty). (2) after `Cli::from_arg_matches(&matches)?` at :102: `deprecated::warn_used(&matches);`. (3) none. Add `use crate::command::{deprecated, removed};`.
  test_first: No new unit test can reach the arm (REMOVED empty). Proof of no-op is the acceptance spot check named in the phase gate: `cd test && uv run pytest tests/test_exit_codes.py tests/test_plugin_dispatch.py tests/test_login.py` unchanged-green. Also cargo test -p ocx --lib seam still green.
  test_command: cargo test -p ocx --lib app::seam
  acc: diff in app.rs is: 2 use/mod lines, 1 if-let before parse, 1 call after from_arg_matches
  acc: no `stability` call and no OCX_EXPERIMENTAL anywhere
  acc: acceptance trio test_exit_codes, test_plugin_dispatch, test_login unchanged green (needs refreshed test/bin/ocx; not run by this pipeline)
```

## I / P0.3

```text
CONTRACTS:
  - PackageIdentity::unpinned(id).serialize == {"identifier": <id string>} (one key, no null pin keys)
  - PackageIdentity::pinned(id, p).serialize == {identifier, pinned_identifier: p string, digest: p.digest() string}, always all three
  - Pin::new(pinned).digest == pinned.digest(); Pin is built only by Pin::new, so pinned_identifier and digest cannot disagree
  - field_count() == 1 unpinned, 3 pinned; serialize_fields emits in order identifier, pinned_identifier, digest
  - schema_properties() keys == {identifier, pinned_identifier, digest}; a struct flattening PackageIdentity gets required containing identifier and not the other two
  - JSON Schema for a flattening struct has no PackageIdentity or Pin definition (inlined)
  - additive: no existing ocx_oci symbol changes

--- step 1: Red: flatten schema test and serialise tests
  files: crates/ocx_oci/src/package_identity.rs, crates/ocx_oci/src/lib.rs
  brief: Create package_identity.rs with the type stubs (todo!() bodies, derives as in contracts) and `#[cfg(test)] mod tests`. Register in lib.rs. Write 4 tests: (1) unpinned_serialises_identifier_only: serde_json::to_value == {"identifier":"ocx.sh/cmake:3.28"}. (2) pinned_serialises_three_keys: keys identifier, pinned_identifier, digest; digest string == pinned.digest().to_string(). (3) flattened_option_pin_inlines_three_optional_properties: local `#[derive(Serialize, JsonSchema)] struct Row { #[serde(flatten)] id: PackageIdentity, other: u32 }`; `schemars::SchemaGenerator::default().into_root_schema_for::<Row>()` (or `generator.subschema_for` plus `definitions`); assert properties keys == {identifier, pinned_identifier, digest, other}, `required` contains identifier and other but not pinned_identifier or digest, and `$defs` has no `PackageIdentity` or `Pin` key. (4) serialize_fields_matches_derive: a hand `Serialize` struct `Hand{id: PackageIdentity, extra: u8}` calling `serialize_struct("Hand", id.field_count()+1)` then `id.serialize_fields(&mut s)?`, equals bytes of the derive Row for both unpinned and pinned. Fixtures: PackageRef::new_registry("cmake","example.com").clone_with_tag("3.28"); Digest::Sha256("a".repeat(64)); PinnedPackageRef::pin(&id, digest). Tests must fail (todo!() panic) before step 2.
  test_first: crates/ocx_oci/src/package_identity.rs tests::{unpinned_serialises_identifier_only, pinned_serialises_three_keys, flattened_option_pin_inlines_three_optional_properties, serialize_fields_matches_derive}
  test_command: cargo test -p ocx_oci --lib package_identity
  acc: 4 tests exist and fail on the stubs, not on a compile error
  acc: schema test asserts both the property set and the required list, and the absence of PackageIdentity/Pin defs
  acc: serialize_fields test covers unpinned and pinned
  acc: no caller outside ocx_oci touched

--- step 2: Green: implement, decide derive vs hand impl on the schema test
  files: crates/ocx_oci/src/package_identity.rs
  brief: Implement constructors, Pin::new (digest = pinned.digest()), field_count (1 or 3), serialize_fields (identifier; if Some(pin): pinned_identifier, digest), schema_properties (call `<Self as JsonSchema>::json_schema(generator)`, take its `properties` object into a serde_json::Map; return empty map if absent). Run the 4 tests. DECISION RULE, same step: if test (3) passes with the derive, keep derive (schemars 1.2.3 `_private::json_schema_for_flatten` removes `required` for Option and inlines Pin, per source src/_private/mod.rs:50-100, so pass is expected). If (3) fails on required, anyOf-with-null, or a `Pin` def, delete `schemars::JsonSchema` from both derives and write hand impls: PackageIdentity::json_schema returns json_schema!({type:object, properties:{identifier: generator.subschema_for::<PackageRef>() + description, pinned_identifier: subschema_for::<PinnedPackageRef>(), digest: subschema_for::<Digest>()}, required:["identifier"]}); Pin gets a matching impl or `#[schemars(skip)]`-free minimal one; schema_name "PackageIdentity". Precedent: crates/ocx_package/src/report.rs L487-540 (InspectReport/PackageInspect). Tests stay unchanged either way; so no second step. Doc comments on each public item (rendered into schema descriptions: keep two-register wording, no process IDs).
  test_first: the 4 tests from step 1 (already red)
  test_command: cargo test -p ocx_oci --lib package_identity
  acc: all 4 tests green with no test edited in this step
  acc: Pin has no public constructor except Pin::new and no public fields; PackageIdentity.pin private
  acc: schema_properties returns exactly identifier, pinned_identifier, digest for a pinned-capable identity
  acc: each public item has a doc comment; derive or hand impl chosen by the test result, stated in the commit body

--- step 3: Lint and doc gate check
  files: crates/ocx_oci/src/package_identity.rs, crates/ocx_oci/src/lib.rs
  brief: Run clippy for the crate and the ocx_oci doctests; confirm no structural test in ocx_oci or ocx_test_support enumerates lib.rs modules. No new code expected; fix only warnings.
  test_first: none (verification step)
  test_command: cargo clippy -p ocx_oci --all-targets -- -D warnings && cargo test -p ocx_oci --doc
  acc: clippy clean
  acc: doctests green
  acc: git diff touches only the files listed
```

## Build, regeneration and gate facts

### generated_files

- {"path": "crates/ocx_schema/tests/golden/{cli,cli-schema,config,config-v2,errors,execution-record,metadata,patch,patch-v2,project,project-lock,reports,vendor-manifest}.json (13 files)", "regenerate_command": "cargo run -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json (documented in crates/ocx_schema/tests/golden_schemas.rs lines 13-22; main.rs prints with println! so the file ends in a newline). Kind is the file stem. No task wraps it. `task schema:generate` (website/schema.taskfile.yml) is Bazel and writes only the gitignored website/src/public/schemas/<kind>/vN.json (website/.gitignore:10), nothing committed.", "check_test": "cargo test -p ocx_schema --test golden_schemas (byte compare, panics with the regen line). Readers of the goldens: cargo test -p ocx_sdkgen --test contract_lint --test compat_gate (compat_gate.rs:693 `the_live_goldens_hold_against_the_baseline_and_the_ledger`)."}
- {"path": "crates/ocx_sdkgen/tests/golden/rust/{commands,contract,env,exit,lib,runtime,spawn,types,wire}.rs (9 files)", "regenerate_command": "cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust (main.rs include_str!s reports/errors/cli.json from the schema goldens at COMPILE time, so regenerate the schema goldens FIRST, then this). Not a task; the command is inferred from src/main.rs and the test at src/lib.rs:211, I did not run it.", "check_test": "cargo test -p ocx_sdkgen (lib test `the_sdk_written_to_disk_is_the_committed_golden`, src/lib.rs:211; rust.rs unit tests read golden_dir()). The goldens are also compiled in via #[path] by tests sdk_rust, conformance, spawn_conformance. crates/ocx_package_manager/src/launch.rs:725 and crates/ocx_test_support/tests/workspace_structure.rs:1137 name golden/rust/spawn.rs."}
- {"path": "crates/ocx_cli/src/exit/detail_rows.txt", "regenerate_command": "No generator exists. Format is tab-separated `slug<TAB>ExitCode<TAB>summary`, sorted, NOT deduplicated, family omitted (rendered_detail_rows at crates/ocx_cli/src/exit.rs:390). Edit by hand or temporarily print rendered_detail_rows() from the test. An exit code or slug change also moves errors.json and sdkgen golden exit.rs/types.rs.", "check_test": "cargo test -p ocx exit:: (the unit test `detail_rows_snapshot_matches_the_registry`, exit.rs:402; same module holds one_slug_carries_one_exit_code, every_exit_code_carries_at_least_three_distinct_detail_slugs and the retired-number check)."}
- {"path": "website/src/content/docs/reference/{command-line/*.md, environment.md, configuration.md, project-file.md, config-document.md, rule-document.md, exit-codes.md} (generated by ocx_schema docs)", "regenerate_command": "task website:reference:generate (Bazel genrule //crates/ocx_schema:docs; it rm -rf's reference/command-line first, so removed commands leave no page). Cargo equivalent without the rm: cargo run -p ocx_schema -- docs --out website/src/content/docs (add --check for drift only). Pages come from the CLI tree, ocx_env registry, config/project schemas and ExitCode::ALL, so any exit, env var or CLI change moves them.", "check_test": "task website:reference:check (Bazel-built binary runs `docs --check`, exit 1 on drift); cargo test -p ocx_schema --test docs (floors, determinism, page shape); test/lint/test_reference_shape.py and test_doc_command_reference.py."}
- {"path": "crates/ocx_schema/contract/baseline/{cli,errors,reports}.json + RELEASE; contract/ledger.toml; contract/exemptions.toml; contract/conformance/*", "regenerate_command": "Baseline: `task contract:rotate TAG=vX.Y.Z` (owner act, after a release tag exists; also truncates the ledger at the first [[break]]). Never regenerate in a pipeline. Ledger is append-only, hand-written from the compat gate's report. Conformance cases are hand/captured fixtures.", "check_test": "uv run --project test pytest test/lint/test_contract_baseline.py (needs release tags and an ancestor tag in the checkout); cargo test -p ocx_sdkgen --test compat_gate; test/lint/test_compat_corpus.py."}
- {"path": "crates/ocx_config/src/exec_state/types/field_names.golden.json", "regenerate_command": "Hand edit (sorted field-name list); only moves if an exec-state type gains or loses a field. No generator.", "check_test": "cargo test -p ocx_config (exec_state/types/tests.rs:151)."}
- {"path": "Cargo.lock, launcher blobs under crates/ocx_store/src/shims (RECORDED_SHA256, shim_inputs.sha256), crates/ocx_telemetry/tests/golden/payload.json", "regenerate_command": "Cargo.lock: only cargo regenerates it (taskfile.yml `check` runs cargo check --workspace --locked). Launcher blobs: launcher-build.yml dispatch (plan WS3). Telemetry payload: hand edit; only a telemetry change moves it.", "check_test": "task check (--locked); scripts/tests/test_shim_inputs.py and test_launcher_blob_check.py; cargo test -p ocx_telemetry."}

### worktree_build

No shared target dir. .cargo/config.toml sets only [build] jobs = 12 (raised 4 -> 12 on 2026-09-06; workflow-workers.md:176 and :182 still say jobs = 4, stale text). No CARGO_TARGET_DIR, no sccache, no RUSTC_WRAPPER, no .envrc in the tree (grep over taskfiles, .cargo, rules found CARGO_TARGET_DIR only in satellite.taskfile.yml:188,200 and xwin.taskfile.yml:52). So each worktree has its own cold target/ (this checkout: 3.3 GB). A first `cargo test -p ocx_sdkgen` compiles the dependency graph from scratch; `-p ocx` is the whole workspace (about 25 crates, plus the three patched forks) and is much heavier. I did not run either, so there is no timing; expect minutes for sdkgen and a full cold workspace build for ocx. Rules (workflow-workers.md:164-186): keep worktrees parallel, cap is per build (N worktrees cost 12N rustc at the current setting, the rule's own advice is to lower jobs again if more than 3 build at once), stagger cold builds, never raise caps, nextest test-threads = 8 (.config/nextest.toml); five concurrent cold builds is above the file's own comment threshold (more than three), so use CARGO_BUILD_JOBS=4 to 6 env override per pipeline (env wins over the file) and stagger starts. Run cargo check after every merge. Submodules: needed. external/{rust-oci-client,docker_credential,sigstore-rs} are [patch.crates-io] and every cargo/bazel resolve needs them. `git worktree add` leaves them empty (git config shows submodule.*.active true but the dirs are uninitialised). Init in each worktree: `task git:submodules` (idempotent, `git submodule update --init --recursive`, taskfiles/git.taskfile.yml:89-93). It clones from github over the network into the worktree's own git dir (no --reference), and the pinned SHAs here are on odd refs (docker_credential heads/ocx/issue-763, rust-oci-client remotes/origin/ocx/snapshot-delete-2-..., sigstore-rs origin/ocx/tuf-http-client), so a SHA not pushed to origin fails the init. Cheaper: pipelines that only touch scripts/, taskfiles/, workflows or .claude/artifacts need no submodules and no cargo.

### narrow_test_commands

- Contract lint: cargo test -p ocx_sdkgen --test contract_lint (reads goldens as data, plain cargo OK). `task contract:lint` does NOT exist yet (taskfiles/contract.taskfile.yml has only `rotate`); plan P0.1 must add it.
- Compat gate: cargo test -p ocx_sdkgen --test compat_gate (plain cargo OK; uses crates/ocx_schema/contract/{baseline,ledger.toml}); python mirror: uv run --project test pytest test/lint/test_compat_corpus.py
- Golden schema test: cargo test -p ocx_schema --test golden_schemas ; also --test schema_outputs (spawns CARGO_BIN_EXE_ocx_schema) and --test shared_defs, --test borrowed_vocabulary_matches_spec
- Exit-code and slug registry: cargo test -p ocx exit:: (package name is `ocx`, crates/ocx_cli; heavy compile) and cargo test -p ocx_exit (unit + tests/derive.rs); the slug-to-code tests live in crates/ocx_cli/src/exit.rs (one_slug_carries_one_exit_code, every_exit_code_carries_at_least_three_distinct_detail_slugs, detail_rows_snapshot_matches_the_registry, retired-number check). Env registry: cargo test -p ocx_env. Interface-contract style (IC-22) checks run in these.
- Docs generator: cargo test -p ocx_schema --test docs ; drift: task website:reference:check (Bazel) or cargo run -p ocx_schema -- docs --out website/src/content/docs --check
- SDK generator: cargo test -p ocx_sdkgen --lib ; cargo test -p ocx_sdkgen --test sdk_rust -- --skip real_binary (the real_binary module, sdk_rust.rs:885, needs SDK_TEST_OCX_BINARY which only the Bazel target sets, sdk_rust.rs:44; without --skip it fails loudly). conformance and spawn_conformance run under cargo.
- scripts self-tests: uv run --project test pytest scripts/tests/test_<name>.py -q (e.g. test_commit_gate.py, test_scoped_gate.py). `task scripts:self-test` wraps the whole dir in `ocx exec bazel prek uv --` with -n auto; test_commit_gate drives real git hooks via prek, and some graph tests need bazel on PATH. Add ruff: task scripts:lint.
- test/lint: cd test && OCX_TESTS_NO_REGISTRY=1 uv run pytest lint/test_<name>.py -q (conftest refuses a registry); whole tier: task test:lint:structure (floor test/LINT_FLOOR, ceilings LINT_SKIP_CEILING and LINT_XFAIL_CEILING; uncached; 140 CPU-s budget). Adding or removing a lint module may need LINT_FLOOR bumped.
- .claude/tests: cd .claude/tests && uv run pytest test_ai_config.py test_hooks.py test_workflows.py -q -k <expr> (task claude:tests runs all three with -n auto). test_workflows.py reads .github/workflows, so any basic-repo.yml edit is covered there; actionlint via task ci:actionlint.
- Cargo versus Bazel: everything above runs under plain cargo except sdk_rust real_binary and the website tasks (schema:generate, reference:generate/check, which are Bazel genrules); Bazel is the official lane (bazel:test:unit runs every crate test target; BUILD.bazel lists golden/contract data globs, so a NEW file under tests/golden or contract/ needs a BUILD.bazel data entry or Bazel fails while cargo passes, and bazel:build:drift compares Cargo and BUILD dep sets, so a new dep needs both). Bazel goes only through `ocx exec bazel -- bazel ...`.

### integration_gate

- Rule source: .agents/memory/hex.md Pointers 'Verification', workflow-git.md 'Verification Levels' (lines 76-90), subsystem-taskfiles.md 'Verify Tiers'. No local full `task verify`, finalize and integration included; CI is the full gate.
- Per merge (workflow-workers.md:158-162): `git merge --no-ff <wp-branch>` in DAG order, then `task verify:mark` (or a scoped run) so the merge commit passes the commit-msg gate, then `cargo check --workspace --locked`.
- After each merge, regenerate in this order (never hand-merge): 1) cargo run -p ocx_schema -- <kind> > crates/ocx_schema/tests/golden/<kind>.json for each moved kind; 2) cargo run -p ocx_sdkgen -- --lang rust --out crates/ocx_sdkgen/tests/golden/rust; 3) detail_rows.txt by hand if slugs moved; 4) task website:reference:generate; 5) Cargo.lock via cargo only.
- Narrow checks after each merge: cargo test -p ocx_schema --test golden_schemas; cargo test -p ocx_sdkgen --test contract_lint --test compat_gate; cargo test -p ocx_sdkgen --lib; cargo test -p ocx_exit; cargo test -p ocx exit:: (then workspace_structure if crate edges moved: task rust:deps:direction).
- Once per phase (plan section 10): `task verify:scoped --force`. WARNING: it escalates to a FULL `task verify` for any path under crates/ocx_cli/ (permit-list default), an ecosystem or hub crate, a [security] glob (ocx_oci, ocx_sign, ocx_trust, ocx_config, ocx_store), a taskfile/workflow/BUILD change or scripts/**, which phase 0 touches throughout; that contradicts the no-local-full-verify rule. workflow-git.md:85 says for a small escalating edit run what it touches then `task verify:mark`. Check `python3 scripts/scoped_gate.py --plan` output before running. Touched-area lanes to run instead: task claude:tests; task scripts:self-test and task scripts:lint; task test:lint:structure; uv run --project test pytest test/lint/test_contract_baseline.py; task ci:actionlint; task website:reference:check; task website:test and task website:check (plan section 10); task rust:format:check or cargo fmt.
- Then `task verify:mark` immediately before the commit: scoped, never full, 5-minute TTL, valid for one HEAD and one working tree (scripts/commit_gate.py rule 5, `toplevel` compared), so run it in the integration worktree itself, right before `git commit`/merge-commit, after the last HEAD move; a mark written in a sibling worktree or before a rebase/amend reads as unverified. It writes .claude/hooks/.state/commit-verified via scripts/scoped_gate.py --mark scoped and never refuses. Name the CI deferral in the commit body.
- Not local: verify-deep.yml, deep-repo.yml (satellite-verify, satellite-contract), launcher-build.yml dispatch (WS3). CI is the gate after push.

### hooks_and_commit_gate

Hooks live in the shared git common dir and arm every worktree: pre-commit, commit-msg, pre-push, plus git-lfs post-checkout/post-commit/post-merge. prek config (.pre-commit-config.yaml): pre-commit runs gitleaks on staged files (`ocx exec -g lint -- gitleaks git --staged`) and `task hooks:repo-pre-commit` (undefined on purpose, taskfile.yml:97); commit-msg runs `task hooks:commit-msg` which defers to hooks:repo-commit-msg -> `python3 scripts/commit_gate.py --check-message <file>` (taskfile.yml:98-102). commit_gate.py --check-message rules: (1) a rebase is fully exempt, a merge/cherry-pick/revert exempts the subject only, never the mark; (2) subject `Checkpoint` is allowed with no mark; (3) subject must be Conventional Commits or `release:`; (4) every commit needs a fresh verify mark, full or scoped; (5) mark fresh within 300 s, written at the current HEAD, written by this working tree (`toplevel` equals realpath of the tree, else unverified), scope at least what is required. Merge subjects like `Merge WP-41 ...` are refused under rule 3 unless git prepared them in MERGE_MSG. `--no-verify` skips pre-commit and commit-msg entirely, so gitleaks and the mark and subject checks are all bypassed (the AGENTS.md Principle 2 allows it on hex-owned branches). Other guards that still apply: pre-push (scripts/pre-push.sh -> commit_gate.py --check-push, trunk gate, only on push, workers never push); Claude PreToolUse hook .claude/hooks/pre_tool_use_validator.py acts only on Write/Edit/MultiEdit (file locks via state.check_lock, not git); the hex-state rule: an armed backup/<branch>-pre-finalize ref for the checked-out branch forbids commit/rewrite/merge (check `git for-each-ref refs/heads/backup/` first) and an untracked or modified State: active discussion forbids code edits; the CI secret scan reads every remote branch anyway. Nothing else inspects a --no-verify commit locally. Commit subject is the changelog line (cliff.toml, subject only, `!` = BREAKING); no Co-Authored-By; never edit CHANGELOG.md.

### plan_conventions

A new file under .claude/artifacts/ has no structural test. test_ai_config.py skips `artifacts` paths in its reference and dead-path sweeps (lines 213, 228, 478, 948; TestCrateSplitSweep excludes `/artifacts/` and uses `git ls-files`, so untracked files are not read), the example_prefixes list (adr_, plan_, research_, system_design_, design_spec_, security_audit_ at test_ai_config.py:906-917) exempts such names from the dangling-file-reference check when other docs cite them, and lychee in `task claude:lint:links` has `--exclude-path artifacts`. The Status-block test (test_ai_config.py:1914-1981) covers only .claude/state/plans/plan_*.md, not artifacts; plan_interface_freeze.md already carries `## Status` anyway (meta-ai-config.md Plan Status Protocol). ADR index: arch-principles.md `## ADR Index` (line 109) is convention only, no test enforces it: 108 adr_*.md files exist and only 50 index rows, 60 ADRs have none. Add a row for adr_interface_freeze.md in the same commit as a courtesy; editing arch-principles.md fires auto-load rule checks but needs no catalog change (rules.md catalog only drifts on .claude/rules/ adds, deletes, paths changes or new skills; test_ai_config.py fails on that drift). Docs-only/AI-config commit level: `task verify:mark`, run `task claude:tests` if arch-principles.md or rules.md is edited. Filenames already present on the branch: plan_interface_freeze.md, research_interface_freeze_alignment.md, research_interface_freeze_renames.md (P0.10 adds adr_interface_freeze.md). Commit type `chore(plan):` or `docs`, not `docs(changelog):`.

### surprises

- workflow-workers.md:176,182 say .cargo/config.toml jobs = 4; the file says 12 (raised 2026-09-06). Five parallel pipelines at 12 jobs each is up to 60 rustc, the exact OOM shape the rule documents (2 kills on 31 GB). Set CARGO_BUILD_JOBS (env wins) to about 4 per pipeline and stagger cold builds.
- `task verify:scoped --force` will escalate to full `task verify` for nearly every phase-0 pipeline (crates/ocx_cli, ocx_oci, ocx_exit/ocx_env hub or ecosystem crates, scripts/**, taskfiles, workflows). Plan section 10 'once per phase verify:scoped --force' therefore means a 20-30 min full verify unless the orchestrator follows workflow-git.md:85 (run what the edit touches, then verify:mark). Inspect `python3 scripts/scoped_gate.py --plan` first.
- The verify mark is per working tree and per HEAD with a 300 s TTL (commit_gate.py rule 5). INT-n merging several branches must write the mark in the integration worktree after the last HEAD move and immediately before each merge/commit; a mark from another worktree, or older than 5 min, makes a hook-enabled commit fail. Pipeline commits with --no-verify skip this and gitleaks.
- No generator for detail_rows.txt and none documented for the sdkgen golden (the cargo command above is inferred from src/main.rs, unrun). The sdkgen golden embeds the schema goldens at compile time, so order matters: regenerate schema goldens, then rebuild and regenerate the SDK. Two pipelines that both change reports/errors will both rewrite types.rs, so INT-n must regenerate, not merge.
- `task contract:lint` and the rotate-all task do not exist yet (contract.taskfile.yml has only `rotate`); the plan lists them as phase-0 stubs, so pipelines cannot call them until P0.1 lands. test_contract_baseline.py needs release tags and ancestor history in each worktree (tags are shared via the common git dir, but a shallow or tag-less clone would red it).
- The Bazel target data globs (crates/ocx_schema/BUILD.bazel, crates/ocx_sdkgen/BUILD.bazel) list golden and contract paths; a new file under tests/golden/, contract/ or tests/golden/rust/ passes cargo but can fail Bazel. bazel:build:drift also compares Cargo.toml and BUILD.bazel dep sets (new ocx_oci package_identity needs no dep, but ocx_sdkgen/ocx_schema edits might). Cargo.lock is only ever written by cargo; concurrent pipelines adding deps conflict there (plan says regenerate, never merge).
- A fresh `git worktree add` has empty external/ submodules; cargo, bazel and `cargo metadata` all fail until `task git:submodules` runs (network clone, per-worktree modules dir, pinned SHAs on non-main fork refs must exist on origin). Pipelines touching only scripts/, taskfiles/, workflows, .claude/artifacts avoid it.
- scripts/windows_local.sh and the local Windows suite are not part of this gate; Windows is CI-only per plan. Docs generator via Bazel removes reference/command-line before extracting; the cargo equivalent does not, so a removed command leaves a stale page that `docs --check` should flag.
- The hex-state rule: confirm no armed backup/hex/interface-freeze-0.7-pre-finalize ref and no active untracked discussion before pipelines commit.

### not_checked

- No cargo, bazel, task or pytest ran, so no build-time number and no proof the inferred `cargo run -p ocx_sdkgen -- --lang rust --out ...` reproduces the committed golden byte-for-byte (it may need rustfmt or differ in newline handling).
- Did not read scripts/scoped_gate.py or test/scoped_rows.toml to confirm what `--plan` returns for the exact phase-0 path set, only the rule text.
- Did not verify the pre-push trunk gate, other worktrees' armed backup refs, or whether `ocx exec`/prek are installed on PATH for hook runs.
- Did not open every golden-consuming test in crates/ocx_cli (e.g. api/data report tests, config_why.rs) or test/tests acceptance modules that pin slugs and env vars (test_exit_codes.py, test_env_contract.py); those are named in plan section 7 and not mapped here.
- Did not confirm whether hooks:repo-pre-commit is truly undefined in the active prek run, nor that test/LINT_FLOOR needs bumping for new lint modules.

