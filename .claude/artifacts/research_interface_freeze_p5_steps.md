# Research: interface freeze, phase 5 step briefs

This file holds the step briefs of phase 5 of the 0.7.0 interface freeze, the last phase before
`/hex-finalize`. The plan [`plan_interface_freeze_p5.md`](./plan_interface_freeze_p5.md) points at
it. Every step of that plan reads "Orchestrator corrections" first, then its own section here. The
briefs were written by read-only explorers against the planning anchor, the commit `e9df72eb3` of the
branch `hex/interface-freeze-0.7`. No explorer ran a build or a test, so every "red today" statement
and every line anchor comes from reading the tree. A line number is an anchor: search for the named
symbol when it moved.

Where a brief and the owner rulings R38 and R39 or the decisions O79 to O90 differ, the rulings win.
Where a brief and "Orchestrator corrections" differ, the corrections win. A brief names its steps
"Step 1", "Step 2" and so on; the plan names them `<pipeline>.<n>`, and the corrections below give the
map.

Sections, in order: the six packages of this repository in pipeline order, SWEEP (SW), PAYLOAD-REL
and PROJ-TILDE (PX), CARRY (CY), PERSIST (PD) and WS7 (SG); then the four consumer packages, which
the plan runs as consumer work orders: WC-MIR (order MIR), WC-SDK (SDK), WC-RULES (BZL) and WC-SMALL
(SML). A brief of a consumer package keeps the field "Repository:" with the name of that repository.

## Orchestrator corrections

1. **Pipeline cut and step ids.** Five pipelines of this repository, all in wave 1, and four consumer
   work orders that are not pipelines. The briefs number their steps from 1; the plan uses these ids.

   | Plan id | Brief and step | Subject |
   |---|---|---|
   | SW.1 | SWEEP step 1 | removed spellings in prose and the retired environment rows |
   | SW.2 | SWEEP step 3 | four doc comments (moved before the lint, see item 3) |
   | SW.3 | SWEEP step 2 | the removed-report-word lint and the one stale rule line |
   | PX.1 | PAYLOAD-REL step 1 | a managed config refuses a relative path by key |
   | PX.2 | PAYLOAD-REL step 2 | the toolchain guide |
   | PX.3 | PROJ-TILDE step 1 | a project trust key expands `~` |
   | PX.4 | PROJ-TILDE step 2 | the two documentation pages |
   | CY.1 | CARRY step 1 | the case lane resolves a relative `--bin` |
   | CY.2 | CARRY step 2 | two success cases |
   | CY.3 | CARRY step 3 | a relative `OCX_BLOB_CACHE_DIR` end to end |
   | PD.1 | PERSIST step 1 | the record in the decision record |
   | PD.2 | PERSIST step 2 | the lint against the tag |
   | SG.1 | WS7 step 1 | the floor of 10 |
   | SG.2 | WS7 step 2 | the blocking job |
   | MIR.1 to MIR.4 | WC-MIR steps 1 to 3, and step 4 without its pin | ocx-mirror order |
   | MIR.5 | WC-MIR step 4, the pin part | the submodule pin, after the phase push |
   | SDK.1 to SDK.3 | WC-SDK steps 1 to 3 | ocx-sdk-python order |
   | BZL.1, BZL.2 | WC-RULES steps 1 and 2 | rules_ocx order; its step 3 is an owner action (O82) |
   | SML.1, SML.2 | WC-SMALL steps 1 and 2 | setup-ocx and www-setup |

   The ids SW, PX, CY, PD, SG, MIR, SDK, BZL and SML appear in no earlier plan of this series.
2. **PX is one chain** in the order PAYLOAD-REL, then PROJ-TILDE. Both change how a path in a config
   or project file is read and both edit the documentation of that rule. Their code files are disjoint
   (`ocx_config` and `app/blob_settings.rs` against `ocx_trust`, `command/package_sign_common.rs` and
   `exit/ocx_sign.rs`), so no step needs a file of the other. PX carries the mark `hard`: PROJ-TILDE
   leaves one design choice to its step (the brief's first risk: if a bare `ocx_config` error does not
   reach exit 78 through the chain walk, the helper wraps it in a type the ladder classifies) and both
   packages change what a trust anchor path means.
3. **SW order.** The removed-report-word lint (brief step 2) runs last, as the brief asks: its
   exemption table is measured at the head. The four doc comments (brief step 3) move before it, so
   the lint is the last test edit of the chain. Other pipelines add files after SW has measured, so
   the integration step re-runs both lints on the merged head and adjusts the exemption table only by
   what a merged pipeline added (INT-5 item 6).
4. **The 28 files SW.1 edits (acceptance modules and two others).** No other pipeline edits any of
   them. The list, for the disjointness check: `test/bench/shell_latency.py`,
   `test/manual/measure-index-clone.sh`, `test/recordings/setups.py`, and under `test/tests/`:
   `test_auto_verify.py`, `test_catalog_readme.py`, `test_credential_helper_reentry.py`,
   `test_describe.py`, `test_env.py`, `test_env_list.py`, `test_frozen.py`, `test_git_http_fixture.py`,
   `test_global_toolchain.py`, `test_index_ocx_sh.py`, `test_index_servable_snapshot.py`,
   `test_inspect.py`, `test_lazy_loading.py`, `test_lock.py`, `test_offline_portability.py`,
   `test_package_info.py`, `test_patches.py`, `test_project_env.py`, `test_project_hooks.py`,
   `test_project_run.py`, `test_run_global_isolation.py`, `test_shell_reconcile_edge_cases.py`,
   `test_toolchain_env.py`, `test_transport_git.py`, `test_warm_resolve_no_network.py`. The modules the
   other pipelines touch are `test_trust_policy_signers.py` (PX.3) and `test_blob_cache.py` (CY.3);
   neither is in the list. CY.2 edits no module (it only runs `test_json_cases.py`). New text of every
   other pipeline, in a test, a page or a script, must not contain a removed command spelling
   (`ocx run`, `package info`, `package describe`) or a retired environment name: SW.1 sweeps `test/`,
   `website/src`, `scripts`, `taskfiles`, `.github`, `README.md` and `AGENTS.md`.
5. **One owner per shared file.**
   - `.claude/artifacts/adr_interface_freeze.md`: PD alone (PD.1). Any other package that needs a line
     there hands the text to INT-5 item 7: one row each for R38, R39, O89 and O90, whose text the plan gives.
   - `.claude/rules/subsystem-cli-commands.md`: SW alone. `.claude/rules/subsystem-taskfiles.md` and
     `.claude/rules/subsystem-ci.md`: SG alone.
   - `test/lint/`: SW adds `test_removed_report_words.py` and edits `test_deprecated_spellings.py`; PD
     adds `test_persisted_vs_tag.py`; SG edits `test_deep_satellite_lockstep_ref.py`. CY adds no file
     there (the brief's overlap question is closed: it does not).
   - `scripts/`: CY edits `contract_lane.py` and `tests/test_contract_lane.py`; SG edits
     `tests/test_satellite_contract.py`; nobody else edits a script.
   - The path rule and its pages: PX alone. `website/src/content/docs/guides/project-toolchain.mdx`
     (PX.2), `reference/project-file.md` and `guides/pin-signer-identity.mdx` (PX.4).
   - `crates/ocx_cli/src/`: SW.2 (`api/data/signature.rs`, `self_setup.rs`, `config_setup.rs`), PX.1
     (`app/blob_settings.rs`), PX.3 (`command/package_sign_common.rs`, `exit/ocx_sign.rs`).
6. **Hub and generated files belong to no pipeline.** PAYLOAD-REL step 1 lists
   `crates/ocx_cli/src/exit/detail_rows.txt` among its files, and CARRY step 2 edits
   `known-case-findings.json`: both are hub files. PX.1 and CY.2 regenerate or edit them locally to run
   their test and restore them with `git checkout -- <path>` before the commit; INT-5 writes them.
   Other files that move and that no step commits: the config goldens, the errors golden, the SDK
   golden and `reference/configuration.md` and `reference/exit-codes.md` (PX.1), and `reports.json`
   and the SDK golden if the four doc comments of SW.2 sit on report types (INT-5 item 2 reads the
   diff and accepts only description text; item 2). `test/CASE_FLOOR` rises from 85 to 87 with CY.2.
7. **Slug.** PX.1 replaces the slug `blob_path_relative` (new in 0.7.0, absent from the baseline) with
   `managed_path_relative` (O89). The error document stays at version 2. The new slug moves four
   files, which INT-5 regenerates together: `detail_rows.txt`, the errors golden, the SDK golden and
   `reference/exit-codes.md`. PX.3 adds no slug: it reuses `config_path_unexpandable` (O90).
8. **Test paths.** The brief of PROJ-TILDE names a `--basetemp` under the host temporary directory;
   every pytest run of a step passes a `--basetemp` below its own worktree (`.tmp/<pipeline>-basetemp`)
   instead, because the shared temporary directory of the host was deleted during two gate runs. The
   steps never name a path outside their worktree.
9. **SG test shape.** The brief's new test runs `task satellite:contract:floor` as a subprocess and
   needs `task` on the `PATH` of the `scripts-tests` job, which the brief did not establish. SG.1 reads
   the variable from `taskfiles/satellite.taskfile.yml` with `yaml.safe_load` (`pyyaml` is in the test
   project) and judges a nine-site and a ten-site report with the module's own `check` function and
   that value. The manual `task satellite:contract:floor` run stays in the step's Details as the second
   check, not in the test. SG starts only after the order MIR reports ready (item 12).
10. **CARRY items.** Item 1 (conformance floor), item 2 (skip ceiling), item 3 (nextest floor) and
    item 4 (target map rows) go to INT-5 with the values of O84: `test/CONFORMANCE_FLOOR` 57,
    `test/SKIP_CEILING` unchanged at 248, `crates/NEXTEST_FLOOR` and the stale rows of
    `crates/TEST_TARGET_MAP.toml` from the Bazel unit lane of the integration gate. The brief's advice
    to measure on a full local run and on a deep run is replaced by O84, which gives the measured
    values of the last green run of this branch. The platform files under `test/limits/` are not
    touched. Items 5 (partly), 9, 10 and 11 (two findings) are steps CY.2, CY.1, CY.3 and CY.1. Items 5
    (the other eleven entries), 6 and 7 are left, with the reasons in the brief; the plan's Notes carry
    them. Item 8 is already done. The nine remaining ruff findings of `scripts/` stay: `task ci:lint`
    reports none.
11. **WC-MIR cut.** The brief's step 4 holds three things: the four contract sites, the move of the
    submodule pin and the two satellite runs. The plan cuts it: MIR.4 adds the four sites; MIR.5 moves
    the pin. The pin names the head of this branch as pushed after phase 5, so MIR.5 runs after the
    push of the phase; the owner re-points it after the merge, because the finalize rewrites commit
    hashes. Until then the worker proves MIR.1 to MIR.4 against this branch's working tree: it fetches
    this branch from the worktree of this repository into the submodule checkout `external/ocx` of the
    mirror worktree, checks it out detached, and leaves that gitlink change unstaged. Every mirror step
    commits by explicit path, never `git add -A`. The mirror's own `skipped_existing` branch stays as
    it is (O80): it is not edited, deleted or renamed in any step.
12. **When the order MIR is "done" for SG.** SG needs the four new sites to exist so the floor of 10
    can be proven. The order MIR reports ready after MIR.4 is committed and proven (its cargo and
    acceptance tests, and `task satellite:verify` and `task satellite:contract` against the mirror
    worktree). MIR.5 is not a condition: it follows the phase push. The order starts first so SG is
    not delayed.
13. **WC-SDK.** O81 applies: no closed list of error slugs; `ErrorEnvelope.detail` stays `str | None`
    and the 0.7.0 slugs are not listed in the SDK. The checkout of the SDK exists beside the main
    checkout of this repository, clean on `main` at the anchor of the brief; the brief's "clone first"
    step becomes `git fetch origin` and a check that `main` equals `origin/main`; a clone only if the
    directory is missing. The line for `.agents/memory/hex.md` is written by INT-5 (item 8), not by a
    step of the order. The three other satellites need no entry (the owner asked for the SDK's only).
14. **WC-RULES.** O82 applies: BZL.1 and BZL.2 only. The brief's step 3 (pin, floor, `dist/dist.json`,
    setup-ocx pin, `docs/*.md`, `AGENTS.md`) is an owner action after the tag, listed under "after the
    tag". The branch is never mergeable before the tag.
15. **WC-SMALL.** O88 applies. www-setup: the brief commits on the local branch
    `chore/ocx-0-7-spellings`; the plan cuts a NEW local branch from `origin/chore/ocx-0-7-spellings`
    in a new worktree under the repository's `.agents/worktrees/`, and no worker touches the pushed
    branch, its pull request or the superseded local `fix/ocx-exec`. setup-ocx: the checkout is clean
    and on `fix/ocx-log-level`; the worker commits there. Its built `dist/` file is never edited by
    hand: SML.1 runs the repository's build command and commits the rebuilt file in the same commit
    only if it differs. ocx-mirror-sdk gets no step. The line `ocx install ocx-mirror` in its
    documentation was wrong before this series and is reported to the owner, not changed (O87).
16. **The binary the consumer orders run against.** MIR (the `announce` site needs a `__testing`
    build), SDK step 3 and BZL read a binary built from the head of this branch. One build serves all
    three: the orchestrator builds `ocx` with the `__testing` feature once, in a worktree of its own
    (a binary worktree, not a chain, with its own target directory), and hands the path to the orders
    as an input. No order builds ocx in its own target directory except where its brief says it must; no
    two worktrees share a target directory.
18. **Review corrections.** The SWEEP brief counts four stale doc comment lines; the tree has five
    (`crates/ocx_cli/src/api/data/self_setup.rs` holds `no_op` in two comments, at lines 640 and 708).
    SW.2 fixes every line its grep prints. The grep of PX.2 names text that is absent today
    (`[records] dir`, `[shell] profiles`, "every path key"), so it is red before the edit. MIR.4 shows
    its four cases red against a mirror binary built from the mirror's `origin/main` in a scratch
    worktree, because the chain has already applied MIR.1 to MIR.3 when the step runs.
19. **Mirror order, as run.** Corrections 11, 12 and 16 are amended by the plan: the mirror worktree's
    `external/ocx` is a copy of this branch's working tree made by the orchestrator (the overlay of
    `task satellite:verify`), not a fetched submodule checkout; the `__testing` binary is built once by
    the orchestrator and handed over as a copied file; MIR.4 shows its cases red by a mutation in its
    own worktree; the two satellite tasks run in the integration gate. The order reports ready when
    MIR.4 is committed and its own test command passes.
20. **Found during the run.** The mirror binary panicked on every command with its own `--format`
    flag, because the shared console crate's root `--format` and `--json` are clap globals since phase 1
    and share the clap id `format` with the mirror's own flags of another type. Step MIR.4a, placed
    before MIR.4, switches the two inherited flags back to root-only in the mirror. MIR.6 corrects the
    stale flag names in comments that MIR.2 left. SDK.3 also edits `tests/contract/test_env_contract.py`.
17. **Not a step.** No step edits `CHANGELOG.md`, `crates/ocx_shim/` or `crates/ocx_launch/`, any CLI
    grammar (R33), `taskfiles/baseline.taskfile.yml` (template-owned) or a file under `test/limits/`.
    The two assertion messages that still say "JSON bundle_digest" in `test/tests/test_sign.py` stay
    (the module needs the signing stack that the host may lack, and CARRY item 7 leaves it).
    `scripts/test_diff_guard.py` is not run (the brief's risk 1 stands).

## SWEEP: One-shot stale-spelling sweep, repository side

### Facts

Search list (built at commit e9df72eb3).
- Rename table `.claude/artifacts/research_interface_freeze_renames.md` lines 15-243: 212 rows (198 rows plus q01 to q14), 158 distinct old names. 68 of them are searchable (contain `_`, `.` or `-`, flag spellings aside; 24 of the 68 are `error.detail` slugs). 88 are too generic to search as a bare word (`package`, `from`, `to`, `source`, `target`, `status`-like words, `name`, `paths`, `version`, `kind`, `timestamp`, `reference`, `index`, `home`, `scope`, `ok`, `format`, `digest`, `identifier`, and so on). The plan calls those tier B: human review only.
- `crates/ocx_schema/tests/golden/cli.json`: `deprecated` has 2 rows (`login --verify`, `login --no-verify`, on arguments of `login`, removal 1.0.0). `removed` has 12 rows (`run`, `package describe`, `package info`, `config push -c`, `package copy -c`, `package push -c`, `package create -l`, `index catalog --tags`, `package copy --description`, `package announce --out`, `package claim --out`, `package announce --package`). `retired` has 2 rows, both `status: removed` (`OCX_NO_COMPLETIONS`, `OCX_LOG`); no row is in a window.
- Old slugs: 21 released slugs renamed in phase 2 (one `R03` ledger row each in `crates/ocx_schema/contract/ledger.toml`, reason "X is now Y; the old slug is gone"), plus 3 unreleased ones (`index_root_not_found`, `index_root_digest_mismatch`, `lookup_io`). They are tombstoned in `crates/ocx_cli/src/exit.rs:396-432` (test `renamed_detail_slugs_are_registered_under_the_new_name`, 24 old names).

What the existing sweeps already cover (both pass at the head; I ran them: 41 passed).
- `test/lint/test_deprecated_spellings.py` (813 lines): files from `git ls-files` minus `CHANGELOG.md`, `.claude/artifacts`, `.agents`, `.serena` (line 42). It reads `cli.json` and sweeps rendered invocations only: a line that starts a command (shell, `run:` step, markdown fence; backtick spans removed first) or an argv list under `test/`. Rows: the open `login` window and the 12 `removed` rows, each multi-word one allowed in one test (`SOLE_ALLOWED_HIT`, line 65). Env sweep (line 173, `renamed_env_spellings`) reads only `retired` rows whose status is `window`. There are none, so the env test (line 765) loops over nothing. It does not read report keys, slugs, exit codes in prose, or prose that names a command inside backticks or mid-sentence.
- `test/lint/test_stale_report_spellings.py` (297 lines): a hand table of 32 regex rows over hand-written pages under `website/src/content/docs`, each with a planted sample and a files-read floor. Docs only.
- `crates/ocx_cli/src/command.rs:598-630`: Rust test `help_names_no_retired_report_word` (25 rows) over help text.
- `crates/ocx_cli/src/exit.rs:396`: slug tombstone test. Ledger and compat gate own the machine-readable breaks.

Search run (`git grep -n -w -F`, 68 names, over `crates`, `test`, `website/src`, `scripts`, `taskfiles`, `.github`, `.claude/rules`, the 17 project-owned skills (the other 46 are installed by the grim client and carry a never-edit header), `AGENTS.md`, `README.md`). The repository has no install script of its own; the doc scripts are under `test/doc_scripts` and are in the `test` tree. Raw hits: crates 1620, test 235, website/src 10, scripts 7, .claude/rules 9, .github 4, owned skills 0, taskfiles 0, AGENTS.md 0, README.md 0. Total 1885.

Triage of the raw hits (true hits, with the reason the rest is not stale).
- crates, 1620 raw. Wire renames were done with `#[serde(rename)]` or `wire_words!` (plan correction 11), so Rust identifiers keep the old words: `pkg_root` 227, `dry_run` 395, `format_version` 210, `verified_by`, `project_root` and so on are code, not stale. Quoted or backticked forms: 414 lines, 149 in contract, golden and baseline files (declaring), 265 elsewhere. Those 265 are the slug tombstone list (`crates/ocx_cli/src/exit.rs:409-432`), the retired-word help test (`crates/ocx_cli/src/command.rs:603-626`), `is_none()` asserts that the old key is gone (for example `crates/ocx_cli/src/api/data/push.rs:706`, `export.rs:243`, `index_sign.rs:84`, `vendor.rs:152`), state-file wire pairs (`crates/ocx_store/src/file_structure/state_store.rs:1502`, `crates/ocx_index/src/catalog_verifier.rs:1824` seeds the old key to prove it is discarded), lint banned-word lists (`crates/ocx_sdkgen/src/lint.rs:210`), and names that mean something else (exec-state `with_names` in `crates/ocx_config/src/exec_state/types.rs:363`, `format_version` of the index `config.json`, the `up_to_date` upgrade reason in `crates/ocx_package/src/upgrade_target.rs:25`).
- crates, true stale: 4 doc-comment lines quote an old wire word: `crates/ocx_cli/src/api/data/signature.rs:348` and `:360` (`bundle_digest`, now `payload_digest`), `crates/ocx_cli/src/api/data/self_setup.rs:708` (`no_op`, now `unchanged`), `crates/ocx_cli/src/api/data/config_setup.rs:85` (`already_adopted`, now `unchanged`). Comment-only. Further doc comments name Rust fields that kept the old word (`package_sbom.rs:154` `reason_kind`); they are not stale and I leave them.
- test, 235 raw. Different or declaring: negative asserts (`test_inspect.py:100`, `test_package_inspect.py:100`, `:665`, `test_package_vendor.py:581`, `test_vendor.py:339`, `test_patch_reports.py:67`, `:81`, `test_package_cascade.py:206`, `test_package_prune.py:198`), the old-state seed (`test_toolchain_render.py:1752-1768`), the exec-state `with_names` (6 files; same Rust field as above), the Rekor API fixture (`test/tests/fixtures/public_leaf/github_actions_leaf.json:4`), `up_to_date` as the upgrade skip reason (`test_upgrade.py:218`, `:378`), `would_delete` for non-held clean rows (`test_clean.py:313`; correct), local variables. Stale: only two assertion messages that still say "JSON bundle_digest" (`test/tests/test_sign.py:258` and `:289`); the variable is a local name. I leave them (see Risks).
- website/src, 10 raw: all different (`format_version` of the index `config.json`, 6 lines; `up_to_date` upgrade reason, 2; `would_delete`, 2, still valid). 0 stale. I also grepped hand-written pages for the generic old keys in quoted `"key":` form (33 keys, 19 lines): all are keys that stayed (metadata `identifier` and `name`, execution record, vendor manifest rows which already carry `identifier`, `pinned_identifier`, `digest`, the integration row `package` of `IntegrationAttribution`). 0 old report keys in JSON examples.
- scripts 7 and .github 4: `dry_run` is the input of `backfill.yml` and `scripts/backfill_release.py`; `pkg_root` is a launcher comment. 0 stale.
- `.claude/rules`, 9 raw: 1 stale, `.claude/rules/subsystem-cli-commands.md:164` names `companions_installed` for `patch sync` (wire key is `installed_companion_count`, `crates/ocx_cli/src/api/data/patch_sync.rs:26`). The other 8 are Rust parameters, a pin row (`subsystem-interface-contract.md:85`), a workflow input, or the upgrade reason.

Removed spellings in prose (the existing sweep cannot see them: it needs a command position and strips backticks).
- `ocx run` (and `ocx --global run`, `ocx --frozen run`): 141 lines in `test/` outside the three declaring files. `ocx run` whole word 126 lines in 15 files, 15 lines of the flag forms in 3 files. 7 of them use "an ocx run" as an English noun (`test/bench/shell_latency.py:812`, `test/manual/measure-index-clone.sh:14`, `test_credential_helper_reentry.py:41` and `:69`, `test_git_http_fixture.py:710` and `:2006`, `test_index_servable_snapshot.py:231`). 0 in website/src, scripts, taskfiles, .github, README.md, AGENTS.md, crates.
- `package info` and `package describe`: 17 lines in 7 files in `test/` (`test_package_info.py` 7, `test_frozen.py` 4, `test_env.py` 2, and one each in `test_describe.py`, `test_catalog_readme.py`, `test_index_ocx_sh.py`, `test/recordings/setups.py`). The invocations already use `package description pull` and `push`; only docstrings, comments and messages are old.
- Together: 156 lines in 28 files, all under `test/`. Declaring and exempt: `test/tests/test_exit_codes.py:87,88,146` (the tombstone cases), `test/lint/test_doc_command_reference.py:95`, `test/lint/test_deprecated_spellings.py`.
- Removed env spellings `OCX_LOG` and `OCX_NO_COMPLETIONS`: whole-token hits only in `crates/ocx_env/src/retired.rs:87,93`, the two `cli.json` files and `test/tests/test_env_contract.py:33,37`. Clean, but unswept (see above).

Exit-code prose: no stale line found. Every `65` near `--check` is a drift refusal (`crates/ocx_cli/src/command.rs:155,286,321`, `website/src/content/docs/guides/update-tools.mdx:31,90`), and the `--check` texts say 88 (`crates/ocx_cli/src/command.rs:320`, `website/src/content/docs/integration/unattended-ci.mdx:48`, `.../command-line/package-publishing.md:148`). `self update` offline is 81 (`website/src/content/docs/guides/update-ocx.mdx:39`, `.../command-line/self.md:154,168`). `index list` with a missing package is 79 (`.claude/rules/subsystem-cli-commands.md:208`). `update-ocx.mdx:61` says `self update` exits 75 when the hand-off cannot finish; that is a different condition and I did not check it against code (not established).

Template-owned, never edited: `taskfiles/baseline.taskfile.yml:18` greps ` cached$` in plain `pull --dry-run` output (the status word is now `unchanged`; plan section 8 already makes this an owner action).

Mechanism for keeping it true. Not a lane that derives every old report key: deriving removed words from `crates/ocx_schema/contract/baseline/reports.json` minus `crates/ocx_schema/tests/golden/reports.json` gives 61 words (53 properties, 9 enum words with overlap), 31 of them with `_` or `.`. In quoted or backticked form they hit 90 lines in 35 files under the sweep trees, and most hits are other things (`not_found` 13, `config_path` 9, `subject_digest` about 40, `with_names` 6, negative asserts). So the lint needs a shrink-only exemption table with a control per entry. That is Step 2.

Shared and hub files my steps alter (these belong to no package; integration raises them once): `test/LINT_FLOOR` (989 today; the floor only reds on a decrease, so new tests need no edit to pass, but the integration step should raise it to the measured count).

### Step 1 (plan id SW.1): Sweep removed spellings in prose and the retired env rows

- Repository: this repository
- Files: `test/lint/test_deprecated_spellings.py`; the 28 files that hold stale prose: `test/bench/shell_latency.py`, `test/manual/measure-index-clone.sh`, `test/recordings/setups.py`, and under `test/tests/`: `test_auto_verify.py`, `test_catalog_readme.py`, `test_credential_helper_reentry.py`, `test_describe.py`, `test_env.py`, `test_env_list.py`, `test_frozen.py`, `test_git_http_fixture.py`, `test_global_toolchain.py`, `test_index_ocx_sh.py`, `test_index_servable_snapshot.py`, `test_inspect.py`, `test_lazy_loading.py`, `test_lock.py`, `test_offline_portability.py`, `test_package_info.py`, `test_patches.py`, `test_project_env.py`, `test_project_hooks.py`, `test_project_run.py`, `test_run_global_isolation.py`, `test_shell_reconcile_edge_cases.py`, `test_toolchain_env.py`, `test_transport_git.py`, `test_warm_resolve_no_network.py`
- Red first: `test/lint/test_deprecated_spellings.py::test_removed_environment_rows_are_swept` and `::test_removed_command_prose_is_swept` (both new). First: `assert {"OCX_LOG", "OCX_NO_COMPLETIONS"} <= dict(renamed_env_spellings()).keys()`; red today because line 181 keeps only rows with `status == "window"` and both rows are `removed`. Second: the list of stray prose hits is empty; red today with 156 lines (126 of `ocx run`, 15 of `ocx --global run`/`--frozen run`, 17 of `package info`/`package describe`, minus the exempt file) reported as `path:line`. Third, an authored-text control `test_the_removed_command_prose_rule_separates_a_use_from_a_neighbour`: `ocx --global run -- x` hits; `ocx exec`, `an ocx-run plugin` and `ocx runs` do not; red until the rule exists.
- Change:
  1. `renamed_env_spellings` (line 173): return the rows whose status is `window` or `removed`; update the docstring that says a removed row is not swept. Keep the `value_rename` assertion. Add `ENV_IGNORED_PROOFS` (line 209) entries `"OCX_NO_COMPLETIONS"` and `"OCX_LOG"`, each `(PROJECT_ROOT / "test" / "tests" / "test_env_contract.py",)`; that file is the control (lines 33 and 37 set both). The declaring files are already in `ENV_DECLARATIONS` (line 187).
  2. Add a prose rule for the removed rows whose spelling is a command (no leading `-`: `run`, `package describe`, `package info`; read from `removed`, not typed). Pattern: `ocx` + `_ROOT_OPTIONS` (line 289) + whitespace + the spelling + `(?![\w-])`, applied to every line with backticks kept (the point is prose and docstrings). Scope: `test/`, `website/src`, `scripts`, `taskfiles`, `.github`, `README.md`, `AGENTS.md`. Exempt: `test/lint/` (declaring) and `test/tests/test_exit_codes.py` (the tombstone cases; its hit is the positive control per spelling). `.claude/rules` and `crates` stay out of scope on purpose: they name the tombstones by design (`.claude/rules/subsystem-cli-commands.md:122,218,233`, `arch-principles.md:134`, `crates/ocx_cli/src/command/removed.rs`). Build the sample strings in the authored-text test from `removed` rows, as the existing controls do, so this module does not become its own first hit.
  3. Rewrite the 28 files: `ocx run` to `ocx exec`, `ocx --global run` to `ocx --global exec`, `ocx --frozen run` to `ocx --frozen exec`, `package info` to `package description pull`, `package describe` to `package description push`. Reword the 7 English noun uses ("an ocx run") to "an ocx invocation" or "one process". Comments, docstrings and assertion messages only; do not rename modules (`test_project_run.py`, `test_run_global_isolation.py`, `test_package_info.py`, `test_describe.py` are counted in `ACCEPTANCE_MODULE_TARGETS` at `scripts/bazel_gate_proofs.py:253`, which integration owns). Do not touch an argv element or a `"run"` string.
- Test: `cd test && uv run pytest lint/test_deprecated_spellings.py -q -p no:cacheprovider --basetemp=../.tmp/sweep-basetemp`
- Commit subject: `test: the sweep refuses removed command spellings in prose and the retired environment names, and the acceptance modules name exec and package description`

### Step 2 (plan id SW.3): Add the removed-report-word lint and fix the one stale rule line

- Repository: this repository
- Files: `test/lint/test_removed_report_words.py` (new), `.claude/rules/subsystem-cli-commands.md`
- Red first: `test/lint/test_removed_report_words.py::test_no_removed_report_word_survives_outside_its_exemptions`: the stray list is empty; red today because `.claude/rules/subsystem-cli-commands.md:164` holds `` `companions_installed` `` (a derived removed word) and is in no exemption. Also `::test_the_derivation_reads_enough` (floor: at least 25 words with `_` or `.`; 31 today) and `::test_each_exemption_still_holds_its_word` (per entry, the file still contains the word, so a deleted file cannot leave a green exemption); both are green once written, shown red by emptying the baseline path in a scratch run.
- Change:
  1. New module under `test/lint/`, no `ocx` or registry fixture. Words: every key under a `properties` object and every string under `enum`, `x-ocx-enum` or `const` in `crates/ocx_schema/contract/baseline/reports.json` that is absent from the same sets of `crates/ocx_schema/tests/golden/reports.json`, keeping only words that contain `_` or `.`. Floor on the count read.
  2. Scope: `git ls-files` under `test/`, `website/src/content/docs` (minus `reference/command-line/`, `reference/environment.md`, `changelog.md`: generated or release history), `scripts`, `.claude/rules`, `AGENTS.md`, `README.md`; skip `test/lint/` and binary files; floor on files read (1032 measured, floor 900). Match only a word enclosed by `"`, `'` or a backtick, so a Rust or Python identifier does not match.
  3. Exemption table `EXEMPT: dict[word, dict[path, reason]]`, shrink-only, measured today: negative asserts (`bundle_digest` in `test_sign.py`; `pinned_digest` in `test_inspect.py`, `test_package_inspect.py`, `test_package_vendor.py`; `dry_run` in `test_package_cascade.py`, `test_package_prune.py`), words kept with another meaning (`not_found` 8 test files and 2 pages; `config_path`, `with_names` and `toolchain_home` in the exec-state and old-recipe tests; `subject_digest` in the attestation fixtures; `skipped_reason` in `test_self_update.py:268`; `rekor_log_index` in the Rekor fixture; `dry_run` in `subsystem-interface-contract.md:85`, `subsystem-package-manager.md:57` and `workflow-release.md:34`). The worker takes the exact list from the first red run and adds nothing else.
  4. `.claude/rules/subsystem-cli-commands.md:164`: `companions_installed` to `installed_companion_count`.
- Test: `cd test && uv run pytest lint/test_removed_report_words.py -q -p no:cacheprovider --basetemp=../.tmp/sweep-basetemp`
- Commit subject: `chore: a lint holds the docs, tests and rules to the final report words`

### Step 3 (plan id SW.2): Correct four doc comments that quote an old wire word

- Repository: this repository
- Files: `crates/ocx_cli/src/api/data/signature.rs`, `crates/ocx_cli/src/api/data/self_setup.rs`, `crates/ocx_cli/src/api/data/config_setup.rs`
- Red first: `git grep -n -w -E "bundle_digest|no_op|already_adopted" -- crates/ocx_cli/src/api/data/signature.rs crates/ocx_cli/src/api/data/self_setup.rs crates/ocx_cli/src/api/data/config_setup.rs` finds the 4 comment lines (`signature.rs:348`, `:360`, `self_setup.rs:708`, `config_setup.rs:85`) and must find none of them afterwards. No test can fail on a comment; this grep is the check and goes green when the four lines name `payload_digest` and `unchanged`.
- Change: `signature.rs:348` and `:360` `bundle_digest` to `payload_digest`; `self_setup.rs:708` `no_op` to `unchanged` (also check the test name `unwritable_profile_serializes_and_counts_like_no_op` still reads true; rename only if it names the wire word); `config_setup.rs:85` `already_adopted` to `unchanged`. Comment-only; no code line moves.
- Test: `cargo test -p ocx_cli --lib print_plain_smoke`
- Commit subject: `chore: four doc comments in the report data files name the final status and key words`

### Already done in earlier phases

- Website pages: 0 old report keys in JSON examples and 0 old slugs; the hand-written docs sweep (`test/lint/test_stale_report_spellings.py`) and the generated reference pages already carry the final names.
- Old slugs in code: gone except the tombstone list `crates/ocx_cli/src/exit.rs:396-432` and the ledger rows; the SDK golden carries the renamed members.
- Removed and deprecated invocations: swept and green (`test/lint/test_deprecated_spellings.py`, 41 tests pass with `test_stale_report_spellings.py`).
- Help text: `crates/ocx_cli/src/command.rs:598-630` holds 25 retired-word rows.
- Exit-code prose for the three moved conditions is already updated (see Facts).
- State-file key renames are done by serde rename (`crates/ocx_config/src/chain_state.rs:22,74`, `crates/ocx_store/src/file_structure/state_store.rs:175`); the old keys in `crates/ocx_config/tests/state_keys.rs` are seeds.

### Outside the file set

- `test/LINT_FLOOR`, `test/SUITE_FLOOR` and `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py`: hubs, integration owns them. Step 1 renames no module, so the count stays; integration raises `test/LINT_FLOOR` once to the measured count after Steps 1 and 2.
- `taskfiles/baseline.taskfile.yml:18` (template-owned): stale ` cached$` grep; the template moves it to `--format json` (plan section 8, owner).
- `.claude/rules/subsystem-cli-commands.md:122,218,233`, `.claude/rules/arch-principles.md:134`, `.claude/rules/subsystem-cli.md:10` name `ocx run`, `package describe`, `package info` as tombstones or ADR history: declaring, left as written.
- `CHANGELOG.md`, `.claude/artifacts`, `.agents`: never edited.
- Consumer-side spellings (`setup-ocx` exports `OCX_LOG`; `www-setup` and `ocx-mirror-sdk` use `ocx run`) belong to WC-SMALL.
- Tier B (generic old names: `package`, `from`, `to`, `source`, `target`, `paths`, `kind`, `version` ...): human review only, per the plan note; no step.
- CARRY item 7 (a `subprocess.run` of the binary with `--format json`, for example `test/tests/test_sign.py:244`) edits some of the same acceptance modules as Step 1.

### Owner actions

- Decide whether sweeping the two `removed` env rows (Step 1) is wanted; the module docstring said a removed row is not swept, the phase gate says retired spellings must be swept. I followed the gate.
- Move the ` cached$` check of `taskfiles/baseline.taskfile.yml` to `--format json` in the template repository before this repository pins 0.7.0.

### Risks

- Step 1 edits assertion messages (f-strings) as well as comments, for example `test/tests/test_project_env.py:189`. `scripts/test_diff_guard.py` (crate-split guard, not part of `task verify`) admits only comment and docstring edits under `test/`; run it only if the owner wants it, and expect `--allow` lines. I did not run it.
- I did not edit the two "JSON bundle_digest" messages in `test/tests/test_sign.py:258,289` for the same reason; say so if the owner wants them in Step 1.
- Plan section P1 left a semantic class to this phase: readers that index report rows by the old short F3 identifier. Not established: no grep can find them, and the phase 4 local gate (a full acceptance run) was green according to the carry-over; no run was made here.
- `ocx run` in a test docstring may sit next to a deliberate comparison with the old behaviour (`test/tests/test_global_toolchain.py:223`, "NEW CONTRACT"). The worker reads each of the 141 lines; a sed over all of them is not enough.
- Step 3 needs a cargo build; I ran none. Comment-only, but the file is in `ocx_cli`, so a compile of that one crate is the only proof.
- The Step 2 exemption list is measured by me with a regex over the trees as of the head; later phase 5 packages that add tests may add hits. Run Step 2 last among the test edits.
- The `update-ocx.mdx:61` exit 75 claim for a failed `self update` hand-off was not compared with code.

## PAYLOAD-REL: A managed config refuses a relative path in every path key

### Facts
- Ruling R38: a relative `[records] dir` or `[shell] profiles` entry in a managed config (legacy payload and chain layer) exits 78 and the error names the key. One rule: a path is absolute or starts with `~`.
- Two callers run `ConfigLoader::resolve_payload_paths`: the legacy payload at `crates/ocx_config/src/loader.rs:1082-1087` and the chain layer at `loader.rs:922-928` (a failure there is `ChainFailure::Hard`, so it is not hidden by a fallback). Both call `guard_managed_sigstore_trust` first (`loader.rs:1082`, `loader.rs:922`).
- `resolve_payload_paths` is at `loader.rs:2000-2020`. It calls `resolve_paths` with `PathRule { dir: None }`, then refuses only a relative `blobs.dirs` or `blobs.cache_dir` entry with `Error::BlobPathRelative` (`loader.rs:2010-2018`). Its doc comment (`loader.rs:1999`) says "a value that stays relative is refused", which is false today for `records.dir` and `shell.profiles`. `PathRule.dir` (`loader.rs:145`) says a rootless payload value "stays as written"; this stays true of `resolve` itself, so the comment must say the payload caller refuses it afterwards.
- `guard_managed_sigstore_trust` (`loader.rs:1207-1255`) removes `extra_ca_certs`, every Sigstore `trusted_root` and every file-form trust key. `resolve_paths` (`loader.rs:2022-2068`) resolves nine keys. Path keys that can still hold a relative value after the guard are exactly `records.dir`, each entry of `shell.profiles`, `blobs.dirs`, `blobs.cache_dir` and `toolchain_dir`. Confirmed by `ConfigPath` uses (`lib.rs:208`, `lib.rs:220`, `blobs.rs:23,31`, `records.rs:20`, `shell.rs:64`, `ocx_trust/src/instance.rs:170`).
- `toolchain_dir`: a relative payload value is not refused at load. It stays relative and `ToolchainRoot::resolve_received` refuses it later with slug `toolchain_dir_relative` (exit 78; `lib.rs:518`, row at `crates/ocx_cli/src/exit/detail_rows.txt:569`; test `a_managed_payload_with_a_relative_toolchain_dir_is_still_refused`, `loader.rs:9988`). R38 names records and profiles; this brief leaves `toolchain_dir` as is (already refused, exit 78, named key).
- `Error::BlobPathRelative { path }` is at `crates/ocx_config/src/error.rs:245-254`: message "[blobs] path {} is relative; a managed config has no declaring file...", exit `ConfigError` (78), slug `blob_path_relative`. It names no key. Second producer: `absolute_config_path` in `crates/ocx_cli/src/app/blob_settings.rs:133-141` (callers at lines 111 and 124-127: `blobs.dirs` and `blobs.cache_dir`), reached only if a relative path survives the loader (test `managed_relative_refused`, `blob_settings.rs:315`).
- The slug `blob_path_relative` is new in 0.7.0: it is absent from `crates/ocx_schema/contract/baseline/errors.json` (0 hits), the baseline is `v0.6.8` (`baseline/RELEASE`), and `git grep blob_path_relative v0.6.8` is empty. Replacing it is therefore not a break of a released slug.
- Slug rows: `crates/ocx_cli/src/exit/detail_rows.txt:41`. Tested by `detail_rows_snapshot_matches_the_registry` (`crates/ocx_cli/src/exit.rs:479`). Also in generated files: `crates/ocx_schema/tests/golden/errors.json:434`, `website/src/public/schemas/errors/v2.json:434`, `crates/ocx_sdkgen/tests/golden/rust/types.rs:3523,4678,5271`, `.../rust/exit.rs:80`, `website/src/content/docs/reference/exit-codes.md:496`.
- Decision (smallest shape that names the key): one general variant `Error::ManagedPathRelative { key: String, path: PathBuf }`, exit `ConfigError`, slug `managed_path_relative`, summary "A path key of a managed config is relative where only an absolute one is accepted". It replaces `BlobPathRelative` and its slug (unreleased, so no baseline break, error document stays at version 2, one new slug row). Rejected: a second variant beside the blob one (two slugs for one rule). The message must carry the key, the path, and the rule "absolute or begins with ~".
- Publish side: `validate_managed_config_payload` (`crates/ocx_package_manager/src/managed_config/publish.rs:527-577`) never reads `blobs`, `records` or `shell` paths, so it accepts a relative `[blobs]` path today. Mirror that: no change to `ocx config push`.
- Existing tests that load a payload with a relative `records.dir` or `[shell] profiles` entry and expect success: none. Searched `crates` and `test` for relative `dir =` and `profiles =`; the only payload-site tests are in module `config_path_rule` (`loader.rs:9950-10160`) and use `~`, relative blob or `~alice` values. Test `a_relative_blob_path_in_a_payload_is_refused_where_it_loads` (`loader.rs:10138-10145`) asserts `Error::BlobPathRelative` and must be rewritten to the new variant. `load_payload(site, payload)` with `SITES` (`loader.rs:10090-10130`) drives both callers.
- Project tests at `loader.rs:6358` (`audit/records` in a config file) and `loader.rs:7171` (project tier strip) are not payloads and need no change.
- Doc text that states the rule: `crates/ocx_config/src/records.rs:15-17` (`dir`), `crates/ocx_config/src/shell.rs:59-63` (`profiles`) and `crates/ocx_config/src/blobs.rs:28-29` (`cache_dir`) say "resolves against the declaring `config.toml`" with no managed sentence; `blobs.rs:19-22` (`dirs`) already says a `[managed]` payload refuses a relative path. These doc comments generate the schema descriptions and `website/src/content/docs/reference/configuration.md` (lines 36, 46, 57, 259, 514, 559).
- Guides: `website/src/content/docs/guides/project-toolchain.mdx:185` says the refusal covers a relative value in a managed payload but is written around `toolchain_dir`; `website/src/content/docs/guides/export-and-import.mdx:151` covers `[blobs] dirs` only and stays correct. `website/src/content/docs/guides/move-to-config-v2.mdx` has no path text (grep for relative/absolute/`~`/records/profiles: 0 hits); it needs no change and the no-migration-prose rule argues against adding any.
- History that stays: `.claude/artifacts/plan_interface_freeze_p4.md:351` and `:417`, `.claude/artifacts/research_interface_freeze_p4_steps.md:479`, `.claude/artifacts/system_design_package_export_import.md:510` (names `blob_path_relative`; a record, not edited by this package; add an owner-free note only if integration chooses).

### Step 1 (plan id PX.1): Refuse a relative records, shell-profile and blob path in a managed payload by key
- Repository: this repository
- Files: `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/error.rs`, `crates/ocx_cli/src/app/blob_settings.rs`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_config/src/records.rs`, `crates/ocx_config/src/shell.rs`, `crates/ocx_config/src/blobs.rs`
- Red first: `crates/ocx_config/src/loader.rs` module `config_path_rule`, two new tests `a_relative_records_dir_in_a_payload_is_refused_where_it_loads` (payload `[records]\ndir = "rel/records"\n`) and `a_relative_shell_profile_in_a_payload_is_refused_where_it_loads` (payload `[shell]\nprofiles = ["rel/profile"]\n`), each over `SITES`: `load_payload(site, ...).await.expect_err(..)`, then `matches!(error, Error::ManagedPathRelative { .. })`, the message contains `records.dir` or `shell.profiles`, and `ClassifyExitCode::classify(&error) == Some(ConfigError)`; red today because the load returns `Ok` (the value stays relative, `resolve_payload_paths` checks blobs only), so `expect_err` panics. The renamed blob test is red until the variant exists (it does not compile today).
- Change:
  1. `error.rs:245-254`: replace `BlobPathRelative { path }` with `ManagedPathRelative { key: String, path: PathBuf }`, slug `managed_path_relative`, ConfigError, message naming `{key}`, the path, and "must be absolute or begin with ~; a managed config has no declaring file".
  2. `loader.rs:2000-2020`: after `resolve_paths`, walk the keys in a fixed order (`records.dir`, `shell.profiles`, `blobs.dirs`, `blobs.cache_dir`) and return `ManagedPathRelative` for the first `is_relative()` value, with its key spelled as `resolve_paths` spells it. Keep the blob keys in the same walk (one list, no second loop). Leave `toolchain_dir` out.
  3. `loader.rs:1999` and `loader.rs:145`: make the comments agree: `PathRule.dir = None` leaves a rootless value as written, and `resolve_payload_paths` refuses what stays relative, for every key it lists.
  4. `blob_settings.rs:133-141`: `absolute_config_path` takes the key (`blobs.dirs`, `blobs.cache_dir`) and builds `ManagedPathRelative`.
  5. `detail_rows.txt:41`: remove the `blob_path_relative` row; add `managed_path_relative<TAB>ConfigError<TAB>A path key of a managed config is relative where only an absolute one is accepted` in sorted position (after the `managed_config_*` rows near line 299). The summary string must equal the one in `error.rs`.
  6. Rewrite `a_relative_blob_path_in_a_payload_is_refused_where_it_loads` (`loader.rs:10138`) to the new variant and assert the key; add the two red tests above.
  7. Add one sentence to the doc comments of `records.rs` `dir`, `shell.rs` `profiles`, `blobs.rs` `cache_dir`: "a `[managed]` payload expands `~` too but refuses a relative value, which has no declaring file."
- Test: `cargo test -p ocx_config --lib config_path_rule`. Also run `cargo test -p ocx_cli --lib detail_rows_snapshot_matches_the_registry` and `cargo test -p ocx_cli --lib managed_relative_refused` as separate single-filter calls.
- Commit subject: `fix(config): a managed config refuses a relative records, shell profile and blob path by key`

### Step 2 (plan id PX.2): Say the managed-path rule once in the toolchain guide
- Repository: this repository
- Files: `website/src/content/docs/guides/project-toolchain.mdx`
- Red first: no executable test. The check that fails today: `grep -n "records" website/src/content/docs/guides/project-toolchain.mdx` finds no managed-payload sentence naming the other path keys; the docs prose gate is `task website:lint` style checks owned by the website rule, not a red/green pair. Not established which lane would go red; this step is prose.
- Change:
  1. `project-toolchain.mdx:185`: replace the last sentence by one that says a managed payload (legacy or chain layer) expands `~` and refuses any path key whose value is still relative (exit 78, naming the key), `toolchain_dir` included. No migration prose.
- Test: `grep -n "managed" website/src/content/docs/guides/project-toolchain.mdx` shows the new sentence. Prose lint not established.
- Commit subject: `docs(config): the toolchain guide states that a managed config refuses every relative path key`

### Already done in earlier phases
- Phase 4 made `~` expand and made a config file's rootless value resolve against the declaring file for every path key (`resolve_paths`, `PathRule`, `loader.rs:142-190, 2022`), and refused a relative `[blobs]` path and `toolchain_dir` in a payload. The `records.dir` and `shell.profiles` payload case was left as an owner question (`.claude/artifacts/plan_interface_freeze_p4.md:351`); R38 answers it.
- `ocx config push` already ignores blob paths; nothing to do there.

### Outside the file set
- Generated, belong to no package, regenerated by integration after this change: `crates/ocx_schema/tests/golden/errors.json`, `website/src/public/schemas/errors/v2.json`, `crates/ocx_sdkgen/tests/golden/rust/types.rs`, `crates/ocx_sdkgen/tests/golden/rust/exit.rs`, `website/src/content/docs/reference/exit-codes.md` (slug row), `crates/ocx_schema/tests/golden/config.json`, `config-v2.json`, `website/src/public/schemas/config/v1.json`, `v2.json` and `website/src/content/docs/reference/configuration.md` (description sentences from step 1 item 7).
- `website/src/content/docs/guides/move-to-config-v2.mdx` is on the package list but needs no change (see Facts).
- `crates/ocx_package_manager/src/managed_config/publish.rs`: no change; it does not refuse a relative blob path.
- `crates/ocx_config/src/loader.rs` is shared with PROJ-TILDE only if that package edits path code in the loader; not established. PROJ-TILDE concerns project `ocx.toml` trust key references. Propose this package owns `loader.rs` `resolve_payload_paths` and `error.rs`.

### Owner actions
- Run the security review seat over the `crates/ocx_config` diff before finalize.
- Regenerate the schema, SDK and exit-code goldens once at integration after this step lands.

### Risks
- Windows: `is_relative()` on a driveless `\x` value is true on Windows while `PathRule::resolve` uses `has_root`; a payload value `\ocx` would be refused by the new check but the existing blob check has the same behaviour. Not measured on Windows here.
- The replacement of `blob_path_relative` assumes the slug is unreleased. Established from the `v0.6.8` baseline and git; if an intermediate release shipped it, keep the old slug and add a new one instead. No tag newer than `v0.6.8` exists locally.
- Not established: whether any acceptance test under `test/` publishes a managed config with a relative records or profiles path; grep of `test/tests` found none.
- A hostile managed config can no longer point `records.dir` at the working directory; that closes a write sink redirect through a payload. The refusal runs after `guard_managed_sigstore_trust`, so a path the guard drops never fails a layer.

## PROJ-TILDE: A trust key reference in a project ocx.toml expands a leading ~

### Facts
- Ruling R39: a leading `~` in a trust key reference of a project `ocx.toml` names the home directory; `~user`, or a host with no absolute home directory, fails with an error that names the key; a relative reference still resolves beside the `ocx.toml`; an absolute one is unchanged.
- Today `TrustPolicy::anchor_relative_keys(config_dir)` (crates/ocx_trust/src/lib.rs:539) walks `key_files_mut()` (lib.rs:518) and rewrites each file-form key with `FileReference::bare(&written).anchored_at(config_dir)`. It has no `~` logic, so `~/k.pub` becomes `<dir>/~/k.pub`. Its doc comment (lib.rs:535-538) says the project tier skips `~` ("a `config.toml` key goes through the loader's path seam, which also expands `~`").
- Reference kinds in `key_files_mut` (lib.rs:518-532): only a file-form key is yielded (bare path or `file://`, written value without the scheme). Env, KMS and unparseable references (including the removed `file:x` spelling) and inline `key_pem` are skipped, so they pass through untouched.
- `policies_from_ocx_toml(toml_str, config_dir)` (lib.rs:953-967) parses only `[trust]` and calls `anchor_relative_keys` per policy. Production callers: one, `project_trust_policies` in crates/ocx_cli/src/command/package_sign_common.rs:502-526 (call at :523, config_dir is the parent of the resolved project path). Test callers: lib.rs:1280, 1306, 1512, 1524, 1549, 1562, 1584, 1605, 1615 and crates/ocx_cli/src/exit/ocx_sign.rs:878. `anchor_relative_keys` has no caller outside lib.rs besides `policies_from_ocx_toml`; its six tests are lib.rs:2843 (resolves against dir), 2869 (removed `file:` spelling), 2892 (absolute), 2913 (non-file scheme), 2934 (inline key), 2953 (keyless). No other crate in the workspace calls either function. The only copies elsewhere are vendored submodule checkouts inside ocx-mirror worktrees; ocx-mirror needs no change in this package.
- Config tier expansion: `PathRule::resolve` (crates/ocx_config/src/loader.rs:155-168) filters a non-absolute home, calls `crate::shell::expand_against` (crates/ocx_config/src/shell.rs:635-648; only a leading `~` component expands, `~user` gives `EntryDefect::UnsupportedTildeUser`, no home gives `UnresolvableHome`), maps the defect to `Error::PathUnexpandable { origin, key, declared, defect }` (error.rs:265), then joins a rootless result onto the declaring directory (`has_root` test). The config tier already applies it to `trust.policy.signers.key` via `key_files_mut` (loader.rs:2058-2063). The public entry is `ocx_config::loader::resolve_declared_path(key, declared, config_path)` (loader.rs:197-206; reads `ocx_env::home_dir()`, makes the config path absolute, also drops `file://`). Its only other caller is ocx_package_manager/src/managed_config/publish.rs:685.
- Error and exit: `Error::PathUnexpandable` is `#[exit(ConfigError, slug = "config_path_unexpandable")]` (error.rs:259-264) and its message names origin file and key: "{origin} sets {key} to {declared}, whose leading '~' cannot be expanded: {defect}". Exit 78. Project-file failures use the same code: every ocx_project error is `ConfigError` (crates/ocx_project/src/error.rs, e.g. :46, :55, :134) and a malformed `[[trust.policy]]` in `ocx.toml` is `trust_policy_invalid`, exit 78 (exit/ocx_sign.rs:861-895). So the new failure exits 78 with the existing slug `config_path_unexpandable`: no new slug, no ledger or errors-document change (version 2 stays). The published exit-code table already lists the slug (website/src/content/docs/reference/exit-codes.md:503).
- Dependency edges (scripts/crate_map.toml:31,33): `ocx_trust = [ocx_oci, ocx_util, ocx_env]`; `ocx_config` depends on `ocx_trust`. So `ocx_trust` must not call `ocx_config`. `ocx_cli` already depends on both (crates/ocx_cli/Cargo.toml:52,92), so the CLI caller may call `ocx_config::loader::resolve_declared_path` with no new edge. `expand_against` is `pub(crate)` in ocx_config and returns an ocx_config-owned `EntryDefect`; moving it to `ocx_util` is not needed and is not proposed.
- Chosen design (reuse, no new tilde code): `ocx_trust` stops anchoring. `policies_from_ocx_toml` loses its `config_dir` parameter and `anchor_relative_keys` is deleted (internal API, no shim). The CLI caller resolves each key through the same seam the config tier uses (`key_files_mut` + `resolve_declared_path("trust.policy.signers.key", written, config_path)`), so the key name in the error is the one the config tier already reports.
- Other path-valued keys of `ocx.toml`: only `[env]` entries of type `path`; they resolve a relative value against the project root and do not expand `~` (website/src/content/docs/reference/project-file.md:63, 114). Left unchanged, report only. `extra_ca_certs` and `toolchain_dir` are refused in `ocx.toml`.
- Reader of the typed project config: `ocx_project::ProjectConfig::trust_policies()` (crates/ocx_project/src/config.rs:356) holds raw, unanchored policies; it has no caller outside tests and the declaration-hash test, so it needs no change.
- Docs: website/src/content/docs/reference/project-file.md:356-363 (`trust.policy.signers.key`) says nothing on relative or `~`. website/src/content/docs/guides/pin-signer-identity.mdx:211 says a leading `~` expands and a relative key resolves against "the `config.toml` that declared it", which is silent on `ocx.toml`. website/src/content/docs/reference/environment.md has no text on this key: the package list names it but it needs no change. The schema description of `key` (crates/ocx_schema/tests/golden/project.json:396, from the `KeyMatcher` doc in ocx_trust) says nothing on paths, so no golden changes.
- Acceptance: project-tier policy cases live in test/tests/test_trust_policy.py:173 (project `ocx.toml` via `OCX_PROJECT`, identity only) and key signers in test/tests/test_trust_policy_signers.py (config-tier only today; helpers `_key_signer_policy`, `_sign`, `_verify`, fixtures `published_package`, `sigstore_stack`, `identity_token`). No test today reads a relative or `~` key from a project `ocx.toml`.

### Step 1 (plan id PX.3): Resolve a project trust key through the config path rule, refuse `~user` and a missing home
- Repository: this repository
- Files: crates/ocx_trust/src/lib.rs, crates/ocx_cli/src/command/package_sign_common.rs, crates/ocx_cli/src/exit/ocx_sign.rs, test/tests/test_trust_policy_signers.py
- Red first: test/tests/test_trust_policy_signers.py, new case `test_a_project_key_reference_naming_another_user_is_refused_by_key_name` (published package, `OCX_PROJECT` pointing at a temp `ocx.toml` with a key signer `key = "~nobody/acme.pub"`, `ocx package verify`): asserts exit 78, `error.detail` `config_path_unexpandable` (via `--format json` as test/tests/test_config_paths.py:163 does) and `trust.policy.signers.key` in stderr; red today because the value is joined onto the project directory and verify exits 74 `key_unreadable`. Second case `test_a_project_key_reference_with_a_leading_tilde_names_the_home_directory`: `HOME` set to a temp dir holding the PEM, key `~/acme.pub`, verify exits 0; red today for the same reason. Unit red: new `package_sign_common.rs` tests (see Change 2) do not compile until the helper exists.
- Change:
  1. crates/ocx_trust/src/lib.rs: delete `anchor_relative_keys` (:539) and its six tests (:2843-2953); drop the `config_dir` parameter and the anchoring loop from `policies_from_ocx_toml` (:953-967) and fix its doc comment (:942-946) to say the keys come back as written; update the nine in-file callers (:1280, 1306, 1512, 1524, 1549, 1562, 1584, 1605, 1615). Drop the `config_dir` assertions those callers make, if any. Update the `key_files_mut` doc (:515-517) so it no longer points at `anchor_relative_keys`.
  2. crates/ocx_cli/src/command/package_sign_common.rs: in `project_trust_policies` (:502), after `policies_from_ocx_toml(&text)`, call a new sync helper `resolve_project_key_paths(&mut policies, &config_path) -> Result<(), ocx_config::error::Error>` that loops `policy.key_files_mut()` and stores `ocx_config::loader::resolve_declared_path("trust.policy.signers.key", Path::new(&written), config_path)?.display().to_string()`, as loader.rs:2058-2063 does. Map the error with `anyhow::Error::from` (not into `VerifyError`): it is a config-path failure and keeps slug `config_path_unexpandable`. Remove the now-stale "Anchored on the project file's directory" comment (:520). Unit tests beside the helper: relative key joins beside the file; absolute unchanged; `~/x` joins the home (use the `ocx_env` testing home override the config tests use); `~user/x` returns `PathUnexpandable` naming the key and file; KMS and inline keys untouched; `file://` spelling dropped.
  3. crates/ocx_cli/src/exit/ocx_sign.rs:878: call `policies_from_ocx_toml` with one argument. Add a classification case that a `PathUnexpandable` error routed through the ladder gives `ExitCode::ConfigError` and slug `config_path_unexpandable` if exit/ocx_config.rs does not already cover it for this error (it covers `ocx_config::error::Error` rows; check first and add only if absent).
  4. test/tests/test_trust_policy_signers.py: add the two cases above plus `test_a_project_key_reference_resolves_beside_the_ocx_toml` (relative key, file beside the `ocx.toml`, run from a different cwd, exit 0). Pass `--basetemp` when running.
- Test: `cargo test -p ocx_trust policies_from_ocx_toml` then `cargo test -p ocx_cli resolve_project_key_paths` then `cd test && uv run pytest tests/test_trust_policy_signers.py -k "project_key_reference" --basetemp=.tmp/px-basetemp -v`
- Commit subject: `fix(trust): a leading ~ in a trust key of a project ocx.toml names the home directory`

### Step 2 (plan id PX.4): Document the key rule for a project ocx.toml
- Repository: this repository
- Files: website/src/content/docs/reference/project-file.md, website/src/content/docs/guides/pin-signer-identity.mdx
- Red first: `grep -n "leading \`~\`" website/src/content/docs/reference/project-file.md` finds nothing today, and the sentence at pin-signer-identity.mdx:211 names only `config.toml`; the check is the grep plus `cd website && pnpm exec vitest run tests/schema-terms.test.mjs` staying green after the edit (it cannot go red on this text alone, so the grep is the red/green pair).
- Change:
  1. project-file.md `trust.policy.signers.key` section (:356-363): add one sentence: a leading `~` is the home directory (`~user` and a host with no home directory exit 78), a relative path resolves beside the `ocx.toml`, an absolute one is used as written.
  2. pin-signer-identity.mdx:211: say the rule holds for `config.toml` and for a project `ocx.toml`, each resolving a relative key beside its own file. No migration prose.
- Test: `grep -n "leading \`~\`" website/src/content/docs/reference/project-file.md`
- Commit subject: `docs(trust): a project ocx.toml key reference follows the config path rule`

### Already done in earlier phases
- The config tier already expands `~` and refuses `~user` for this key (crates/ocx_config/src/loader.rs:2058-2063, error.rs:259-269); managed-config publish uses the same seam (ocx_package_manager/src/managed_config/publish.rs:685). Nothing of R39 for the project tier is done.

### Outside the file set
- crates/ocx_config/src/loader.rs and crates/ocx_config/src/shell.rs (on the package list): no change needed; the public `resolve_declared_path` is reused as is. website/src/content/docs/reference/environment.md (on the list): no text on this key, no change.
- PAYLOAD-REL touches the same loader path rules for managed configs (R38) in crates/ocx_config/src/loader.rs; this package does not edit that file, so no clash.
- No generated or hub file changes: no schema golden (no doc comment of a schema type changes), no `ledger.toml`, no new slug, no `SUITE_FLOOR`/`CASE_FLOOR` change expected (new acceptance cases in an existing module may raise `CASE_FLOOR`; integration regenerates it once).

### Owner actions
- none (security review seat applies to the crates/ocx_trust diff: a key reference is a trust anchor, and the change widens which file a project can name via `~`).

### Risks
- Not established: that a bare `ocx_config::error::Error` inside an `anyhow` chain from `project_trust_policies` reaches exit 78 through the CLI chain walk. The acceptance case asserts it; if it exits 1, the helper must wrap it in a type the ladder already classifies.
- Not established: the acceptance case needs the sigstore stack and published package fixtures; I did not run it. A `~` home test needs `HOME` (Unix) or `USERPROFILE` (Windows) overridden in the runner env.
- `resolve_declared_path` also strips `file://` and makes the config path absolute against the cwd; both are idempotent on the already-stripped value `key_files_mut` yields.
- `~` in a project `ocx.toml` is read from the ambient home of whoever runs verify, so the same file can name different keys on different hosts. That is R39 as ruled; the docs sentence states it.
- Deleting `anchor_relative_keys` removes the "cannot forget to anchor" property of the `config_dir` parameter; the single production caller now owns resolution. The unit tests of the CLI helper and the relative-key acceptance case are the guard.

## CARRY: Floors, ceilings and gaps carried from phase 4

### Facts

Verdict per item (all anchors at commit e9df72eb3):

| # | Item | Verdict |
|---|---|---|
| 1 | `CONFORMANCE_FLOOR` 32 | integration |
| 2 | `SKIP_CEILING` 248 | integration |
| 3 | `NEXTEST_FLOOR` 8342 | integration |
| 4 | `TEST_TARGET_MAP.toml` rows | integration |
| 5 | `known-case-findings.json` | do now for 2 of 13 entries, leave 11 |
| 6 | duplicate `semantic` rows | leave (accepted by design) |
| 7 | raw `subprocess` JSON sites | leave (counted below) |
| 8 | bare `ocx help` env tags | already done |
| 9 | `samples --bin <relative>` exits 2 | do now |
| 10 | relative `OCX_BLOB_CACHE_DIR` end to end | do now |
| 11 | ruff findings | do now for 2 in-series; leave 9 pre-existing |

Item 1, conformance floor.
- `test/CONFORMANCE_FLOOR:1` is 32. Reader: `scripts/conformance_floor.py:107-115` (distinct roots below floor fails), called from `test/taskfile.yml:304` and `:356` and `taskfiles/bazel.taskfile.yml:610`. The same file serves every platform profile (no per-profile floor file); a platform merge passes `--limits-dir` and only the per-leaf check is relaxed (`conformance_floor.py:136-146`).
- The local report `test/results/junit.xml` (gitignored) holds 5599 cases, 57 distinct roots and 63 observed report commands. `python3 -B -I scripts/conformance_floor.py --junit test/results/junit.xml` prints "partial run: 5599 cases, test/SUITE_FLOOR is 5632 - floor not checked (57 distinct roots validated)". So that report is a partial run by the script's own rule, and 57 is not a measured full-run value.
- Not established: the value of a full run. The host lacks fish, elvish and ash, so CI may validate more roots, never fewer, than this host. Measure on the final head after all phase 5 test edits: `task test` locally or the `bazel:test:accept` lane, then the `conformance floor:` line it prints. Set the file to that number. Integration step, once.

Item 2, skip ceiling.
- `test/SKIP_CEILING:1` is 248. Readers: `scripts/suite_ceilings.py:85` and `scripts/accept_floor.py`, called from `test/taskfile.yml:287-294` and `taskfiles/bazel.taskfile.yml` (accept lane).
- No margin is documented for the default profile. `test/limits/README.md:3` says a ceiling is "the count the merged acceptance job measured", with no margin. So the rule is: set it to the measured count, no addition.
- The local report skips 195 cases (summing `skipped` elements), mostly host gaps: 49 fish, 35 elvish, 30 ash, 16 and 6 Windows-only, 5 need sudo, 4 taplo, 3 pwsh. A CI Linux job skips a different set, so a local number could sit below the CI number and red CI. Measure on CI Linux: dispatch `verify-deep.yml` on the pushed head, read the `accept floor:` line of the Linux acceptance job. Integration step.
- The platform ceilings (`test/limits/macos`, `windows`, and the `*-release` sets) also follow from that deep run, per the phase 4 decision that `test_config_paths.py` skips on Windows. Not a worker task. The platform `SUITE_FLOOR` files (3952 to 3959) sit far under the default 5632; not part of CARRY, noted as a risk.

Item 3, nextest floor.
- `crates/NEXTEST_FLOOR:1` is 8342, unchanged since 2026-10-07. Readers: `taskfiles/rust.taskfile.yml:783-806` (`rust:test:floor`, `cargo nextest list` count), `scripts/unit_test_duration_gate.py:85` (result lines of a run), `scripts/bazel_floor_proofs.py:165` and `:1079-1087` (`--prove-s011` deletes `headroom + 1` tests), `scripts/scoped_gate.py:1538` (input list only), `crates/ocx_test_support/tests/workspace_structure.rs:61` (prose: "directional").
- It still holds as a floor: the map rows sum to 11580 executed cases plus 10 ignored and 49 skipped (computed from `crates/TEST_TARGET_MAP.toml`, 63 rows), far above 8342. It is stale as a ratchet: the headroom is about 3300 tests instead of the 10 that `scripts/bazel_floor_proofs.py:93`, `scripts/bazel_test_floor.py:44` and `:885`, and `taskfiles/bazel.taskfile.yml:310` describe, and `--prove-s011` would need to delete about 3300 tests to go red.
- Not established: the listed count. It needs `cargo nextest list --workspace --release --locked --message-format json` (a full release build), which a worker must not run. Integration: measure once, set the floor to the listed count minus the headroom the proofs assume (10, and never above the nextest result-line count of a full run, which excludes ignored tests), and fix the four prose lines that name 10 only if the number differs. `NEXTEST_SKIP_CEILING` is 12 against 10 ignored rows; no change.

Item 4, test target map.
- `crates/TEST_TARGET_MAP.toml` has 63 `[[target]]` rows (55 `rust_test` + 8 `sh_test` twins, `scripts/bazel_gate_proofs.py:146` and `:166`) and 2 `[[excluded_suite]]` rows. No script writes it: header lines 9-12 say rows are "hand-derived" from each target's `test.log`; `scripts/bazel_test_floor.py` only reads (`--bep`, `--junit`, `:1215-1219`).
- Regenerating command: `ocx exec bazel -- test //crates/... --build_event_json_file=<file>`, then `python3 -B -I scripts/bazel_test_floor.py --bep <file>` (red names every row whose executed count fell), then copy `P passed; F failed; I ignored; S filtered out` from each `test.log` (`cases = P + F`). Only a Bazel run proves a row.
- Stale rows by evidence: the only row set without a Bazel run is `ocx_package_manager_test` (1603 to 1606, commit a278d9818). Since the last Bazel-measured row commit (0690f35a0) the crate gained 5 `#[test]` fns (`git diff 0690f35a0..HEAD -- crates/ocx_package_manager`) against a +3 row change, so that row is at least 2 low (a low row never reds the gate; a high row does). The other touched rows (`ocx_config`, `ocx_test_support`, `ocx_trust`, `ocx_util`) agree with the attribute counts of the diff; not proven by a run.
- The header comment (lines 21-30) still says "35 rust_test targets, 8246 executed, 37 suites, 8295 testcases"; it predates the 63 rows. Rewrite those numbers from the measured listing of item 3 in the same integration commit. Integration step.

Item 5, known case findings.
- `crates/ocx_schema/contract/lane/known-case-findings.json` holds 63 keys, one per leaf, all `FAM-GATE-08`. The rule (vendored lint, `.claude/skills/cli-json-reference/checks/json_sample_lint.py:740-745`, `:772-780`) requires `success` and `usage` plus `not_found` for a leaf with a required operand, otherwise `empty`. An `empty` case must exit 0 with `items == []` (`:792-798`).
- The thirteen entries of the carry-over are the leaves that already have a case in `cases.toml` (85 rows, 66 `usage`, 12 `success`, 4 `not_found`, 3 `empty`) yet stay listed:
  - Nine lack only `empty` (success exists): `about`, `config update`, `config upgrade`, `config why`, `logout`, `shell state`, `status`, `update`, `version`. Cannot close: none of their report roots (About, ConfigUpdateData, ConfigUpgradeReport, ConfigWhyReport, LogoutResult, ShellStateReport, StatusReport, UpdateReport, VersionData in `crates/ocx_schema/tests/golden/reports.json`) has an `items` array, and the vendored lint (not this repository's to edit) tests exactly `items == []`. A case that would close them does not exist; only a change to the vendored rule would.
  - Four lack only `success` (a `not_found` case exists):
    - `config test`: closable. Probed with the built binary: `--format json --offline config test <empty toml file>` exits 0 with `valid: true`. The fixture `cases/project/ocx.toml` is an empty tracked file, so the case needs no new file: `cwd = "cases/project"`, argv `... config test ocx.toml`.
    - `package receipt`: closable. Probed: a file `hello-1.0.0-receipt.json` holding `{"version":1,"platform":"linux/amd64","identifier":"example.com/hello:1.0.0"}` makes `package receipt hello-1.0.0.tar.xz` exit 0. Needs one new tracked fixture file and a `cwd` for it. (The receipt document needs a `version` key; `platform` alone exits 65.)
    - `remove`: leave. A success needs a project whose `ocx.toml` and `ocx.lock` agree on a tool; the fixture lock is empty (`tool = []`) and a toml with a tool and the empty lock exits 65 `lock_stale`. A hand-made lock with a fake digest is not established to survive an offline `remove`.
    - `index list`: leave. A success needs a local index that already lists a tag, which no offline fixture provides.
- The other 50 keys are leaves outside the thirteen with no hermetic case at all (registry, network or installed state); leave.
- Closing two entries removes two keys (63 to 61) and adds two cases (85 to 87). `test/CASE_FLOOR` (85, read by `test/tests/test_json_cases.py:81`) is a hub file: integration raises it to 87.

Item 6, duplicate ledger rows.
- `crates/ocx_schema/contract/ledger.toml` rows 52 and 59 (`exec`, pointer `/root/commands/19`) and rows 53 and 60 (`package exec`, pointer `/root/commands/15/commands/24`) share document, subjects, pointer and rule `semantic`, with different reasons (checked by a script over the 404 rows). 10 more pairs share document, subjects and pointer under different rules (for example B04 plus `semantic`).
- The gate accepts them. `crates/ocx_sdkgen/src/compat.rs:1138` parses a plain `Vec<LedgerEntry>`; `gate` (`:1231-1270`) matches every entry to every finding with no key uniqueness, so duplicates are neither merged nor an error. A `semantic` row is never stale (`:1262`) and the version bump uses `.any` over entries (`:1292-1300`), so two rows bump once. No test pins duplicates. Leave: each row records a different change, and the format has no uniqueness rule to enforce.

Item 7, acceptance JSON calls outside the runner.
- `test/src/runner.py:141-151`: only `OcxRunner.run` calls `conformance.observe`, and only when `format == "json"` (the default). A raw `subprocess` call is never judged.
- Counted with an AST scan of `test/tests` and `test/src` (excluding `runner.py`): 579 `subprocess` call sites in 145 files; 71 pass a literal `--format json` or `--json` in the call (70 `run`, 1 `Popen`), in 34 files, and about 20 more build the argv in a variable in the same function. Per module: `test_sign.py` 18, `test_verify.py` 7, `test_toolchain_env.py` 7, `test_self_update.py` 3, and 1 or 2 each in 30 more (`test_self_setup`, `test_patches`, `test_patch_v2_gc_freeze`, `test_shell_reconcile`, `test_install_libc`, `test_extra_ca_certs`, `test_tag_fallback`, `test_trust_policy`, `test_offline_verify`, `test_package_import_verify`, `test_package_copy`, `test_config_paths`, `test_config_push`, `test_config_setup`, `test_env_contract`, `test_exit_codes`, `test_lazy_loading`, `test_managed_config`, `test_proxy_registry`, `test_resolution_chain_refs`, `test_sbom`, `test_shell_reconcile_edge_cases`, `test_shell_state_report`, `test_telemetry_contract`, `test_vendor_launcher`, `test_announce`, `test_auto_verify`, `fixtures/cosign.py`, `src/previous_release.py`, `src/shell_matrix.py`).
- Can the runner take them? Of the 71: at least 32 pass `env=ocx.env`, `dict(ocx.env)` or `{**ocx.env, ...}`, which `run(env_overlay=...)` and `stdin=` already express; 16 also pass `cwd=`, which `OcxRunner.run` lacks (a `cwd` keyword is the one missing parameter); 6 pass `timeout=` (the `Popen` one is in a fifo test); the rest replace the environment (`env={"HOME": ...}`, `env_clear` tests, `arena.env()`, `moved_env`) and cannot go through the runner. The sign and verify sites (25) need the Docker `sigstore_stack`, which this host can skip, so a conversion there is only provable in CI.
- Leave for 0.7.0: converting turns each site into a blocking conformance check (`conformance.py:235`), changes 34 modules other packages also edit, and cannot be proven locally for the sign modules. The finding is the count above plus the one runner gap (`cwd`).

Item 8, bare `ocx help` tags: already done (see below).

Item 9, relative `--bin`.
- Measured: `python3 -B -I scripts/contract_lane.py samples --bin target/debug/ocx` exits 2 with "json_sample_lint.py: error: case env usage: [Errno 2] No such file or directory: 'target/debug/ocx'"; the same call with an absolute path exits 0 and prints `cases run: 85`.
- Cause: `scripts/contract_lane.py:140` and `:154` pass `str(binary)` unchanged, while the vendored lint and `run_case` run it from the case directory (a temporary copy), where a relative path does not resolve. The `--bin` help (`:239`) and the module text (`:8`, `:30`) say "absolute".

Item 10, relative `OCX_BLOB_CACHE_DIR`.
- Read side: `crates/ocx_config/src/exec_state/policy.rs:138` anchors the env value with `anchored` (`:62`); `crates/ocx_cli/src/app/blob_settings.rs:121-125` picks flag, then env, then config. No acceptance test sets the variable: `grep OCX_BLOB_CACHE_DIR test/tests test/src` finds nothing; `test/tests/test_blob_cache.py` only uses the `--blob-cache-dir` flag (lines 131-292).

Item 11, ruff.
- `task ci:lint` (`taskfiles/ci.taskfile.yml:58-66`, phase 1 runs `test:lint`) reports nothing: `uv run --offline ruff check .` in `test/` prints "All checks passed!".
- `scripts:lint` (`taskfiles/scripts.taskfile.yml:34`, part of `scripts:verify`, `taskfile.yml:478`) reports 11: `uv run --offline --project test ruff check --config test/pyproject.toml scripts`. Two are in this series' own files (I001 in `scripts/contract_lane.py:38` and `scripts/tests/test_contract_lane.py:3`). Nine exist unchanged on `origin/main`: EXE001 (shebang, mode 100644) in `scripts/backfill_release.py`, `cross_matrix.py`, `local_publish.py`, `release_assets.py`, `release_readiness_gate.py`; I001 and RUF100 in `scripts/local_publish.py` (lines 24, 154); RUF100 in `scripts/tests/test_local_publish.py:234`; PLW1510 in `scripts/tests/test_shim_recency_gate.py:36`.
- The instruction is to fix only what `task ci:lint` reports: that is nothing. The two in-series files are edited by step 1 anyway, so their I001 goes with it. Leave the nine.

### Step 1 (plan id CY.1): Resolve a relative --bin in the case lane and sort its imports
- Repository: this repository
- Files: `scripts/contract_lane.py`, `scripts/tests/test_contract_lane.py`
- Red first: `scripts/tests/test_contract_lane.py::test_samples_resolve_a_relative_bin_to_an_absolute_path` (new): call `lane.main(["samples", "--bin", "bin/ocx", "--golden", ..., "--lane", ...])` through the existing `_samples` helper pattern (copy it, take the bin argument) and assert `Path(case_runner.calls[0][0][0]).is_absolute()` and that the lint argv ends with an absolute path; red today because `collect_samples` passes `str(binary)` unchanged (`scripts/contract_lane.py:140`, `:154`). End-to-end symptom: exit 2 shown in Facts, item 9.
- Change:
  1. In `collect_samples` (`scripts/contract_lane.py:121`) add `binary = binary.resolve()` as the first statement; keep the callers as they are.
  2. Change the `--bin` help (`:239`) and the two doc lines (`:8`, `:30`) from "absolute" to "path; resolved against the working directory".
  3. Sort the imports of `scripts/contract_lane.py` and `scripts/tests/test_contract_lane.py` with `ruff check --fix --select I001` (two I001 findings); touch no other finding.
  4. Add the test above next to `test_samples_equal_sets_exit_zero` (`scripts/tests/test_contract_lane.py:721`).
- Test: `uv run --project test pytest scripts/tests/test_contract_lane.py -q -p no:cacheprovider --basetemp=<own dir>`, then `uv run --offline --project test ruff check --config test/pyproject.toml scripts/contract_lane.py scripts/tests/test_contract_lane.py`
- Commit subject: `chore: the case lane resolves a relative --bin path before it runs the cases`

### Step 2 (plan id CY.2): Close the config test and package receipt case findings
- Repository: this repository
- Files: `crates/ocx_schema/contract/lane/cases.toml`, `crates/ocx_schema/contract/lane/known-case-findings.json`, `crates/ocx_schema/contract/lane/cases/receipt/hello-1.0.0-receipt.json` (new)
- Red first: `test/tests/test_json_cases.py::test_the_cases_run_clean_against_the_built_binary`: after adding the two `success` cases and before editing the known file, `contract_lane.py samples` prints "listed finding no longer produced, remove it from known-case-findings.json: FAM-GATE-08 ocx surface.json config test" (and `package receipt`) and exits 1, so the assertion `done.returncode == 0` fails. Green after the two keys are removed. Before the edit the test is green, so the red is the intermediate state; say so in the commit body.
- Change:
  1. Append to `cases.toml` (after the `not_found` rows, `:404-423`): `config test` success, `cwd = "cases/project"`, argv `["--format","json","--offline","config","test","ocx.toml"]`; `package receipt` success, `cwd = "cases/receipt"`, argv `["--format","json","--offline","package","receipt","hello-1.0.0.tar.xz"]`.
  2. Add the receipt fixture file with `{"version":1,"platform":"linux/amd64","identifier":"example.com/hello:1.0.0"}`.
  3. Delete the keys `["FAM-GATE-08","ocx","surface.json","config test"]` and `[...,"package receipt"]` from `known-case-findings.json` (63 to 61).
  4. If the sample lint reports a finding on either new document, do not add a pin: drop that case and leave its key listed, and say so in the commit body. Not established whether the two documents lint clean.
  5. Update the header sentence of `cases.toml:3-5` only if it names a count.
- Test: `cd test && OCX_COMMAND=<absolute path of the worker's built ocx> uv run pytest tests/test_json_cases.py -v --basetemp=<own dir>`
- Commit subject: `test: the case table runs config test and package receipt to success and two known findings go`

### Step 3 (plan id CY.3): Pin a relative OCX_BLOB_CACHE_DIR end to end
- Repository: this repository
- Files: `test/tests/test_blob_cache.py`
- Red first: `test_a_relative_ocx_blob_cache_dir_resolves_against_the_working_directory` (new): build the locked project with `make_package` and `_project` as `test_warm_cache_zero_registry_requests` does (`:140-160`), run `subprocess.run([binary, "pull"], cwd=project, env={**ocx.env, "OCX_BLOB_CACHE_DIR": "relcache"})`, assert exit 0, `len(blob_data_files(project / "relcache")) >= 3` and `_assert_every_blob_verifies(project / "relcache")`. This pins existing behaviour, so it is green today. It goes red when the env branch is removed: in `crates/ocx_cli/src/app/blob_settings.rs:123` make the `else if let Some(path) = &env.policy.blob_cache_dir` arm unreachable, rebuild, run the test, expect "holds no blob at all"; restore the arm. State that mutation and its result in the commit body.
- Change: add the one test at the end of the file (after `test_guard_counts_an_install_an_import_cannot_serve`, `:420`); no helper changes.
- Test: `cd test && OCX_COMMAND=<absolute path of the worker's built ocx> uv run pytest tests/test_blob_cache.py -k relative_ocx_blob_cache_dir -v --basetemp=<own dir>`
- Commit subject: `test: a relative OCX_BLOB_CACHE_DIR resolves against the working directory in a real pull`

### Already done in earlier phases
- Item 8: `test/tests/test_plugin_dispatch.py:563-592` (`test_bare_help_prints_top_level`) asserts that bare `ocx help` prints `[env: OCX_JOBS]` on the `--jobs` line; commit 2daf6f935 made it name the tag. The Rust side `crates/ocx_cli/tests/help_surface.rs:172-300` pins the tags of every flag. Checked with the built binary: `ocx help` and `ocx --help` both print 11 `[env: ...]` tags and differ in one byte range at line 34 (not established what; not an env tag). No step.
- Item 6 needs no step: duplicates are accepted by design (see Facts).

### Outside the file set
- `test/CONFORMANCE_FLOOR`, `test/SKIP_CEILING`, `test/CASE_FLOOR` (to 87 after step 2), `crates/NEXTEST_FLOOR`, `crates/TEST_TARGET_MAP.toml` (rows and header numbers), `test/limits/*` and `test/limits/README.md`: hub files. The integration step measures once on the final head, after SWEEP, WC-* and WS7 edit tests, and writes them. Items 1 to 4 are measured there.
- `.claude/rules/subsystem-tests.md:170-176` and `test/limits/README.md` mention the floor files; edit only if a number named there changes.
- `test/src/runner.py` (on the package list): no change; a `cwd` keyword is the one gap, left for after 0.7.0 with item 7.
- `scripts/bazel_floor_proofs.py:93`, `scripts/bazel_test_floor.py:44` and `:885`, `taskfiles/bazel.taskfile.yml:310`: prose claims "10 cases of headroom" of `NEXTEST_FLOOR`; integration edits them only if the new floor leaves a different headroom.
- `scripts/` ruff findings other than the two in-series I001: nine pre-existing, leave.
- Possible overlap: SWEEP may read `crates/ocx_schema/contract/lane/cases.toml` (argv spellings) and `test/tests/test_blob_cache.py`. CARRY adds rows and one test only; SWEEP owns any spelling edit in them, CARRY rebases after.

### Owner actions
- Push the branch after phase 5 so a `verify-deep.yml` run on the head can measure the Linux skip ceiling and the platform ceilings (macOS, Windows, release profiles).
- Decide whether the platform `SUITE_FLOOR` files under `test/limits/` (3952 to 3959 against 5632 for the default) should be raised at the deep run; they are not touched by this package.

### Risks
- Items 1 and 2 are not measured on a full run: the local report is a partial run (5599 of 5632 cases), the host lacks fish, elvish, ash and pwsh, and the default skip ceiling has no documented margin. A number copied from this host could red CI or leave slack.
- Item 3 depends on a `cargo nextest list` build; the 3300 headroom is computed from the map, not listed. If the integration step skips it, `--prove-s011` stays unusable.
- Item 4: only a Bazel run proves a row; the `ocx_package_manager_test` row is likely 2 or more low.
- Step 2: the two new documents are not established to pass the sample lint (they were probed for exit code and shape only, with a binary built before the last commits; head currency of `target/debug/ocx` is not established).
- Step 3 is a pin test; its red state is a mutation of production code, not a failing check today.
- A conformance `BLOCKING` finding is possible in step 2 if either new success document breaks a schema; the case run goes through `contract_lane.py`, not the hook, so only the lint judges it.
- `crates/ocx_schema/contract/lane/cases/` is read through the `//crates/ocx_schema:contract` glob (`crates/ocx_schema/BUILD.bazel:39-41`), so the new fixture file needs no Bazel edit; not proven by a Bazel run.

## PERSIST: Persisted-document check against the v0.6.8 tag

### Facts
- Method I ran (python only): for each of the six kinds I wrote `crates/ocx_schema/tests/golden/<kind>.json` from `v0.6.8` into a scratch baseline directory with a `contract.toml` copied from `crates/ocx_schema/contract/contract.toml` (same direction and class rows, paths rewritten), and ran `python3 -B -I .claude/skills/cli-json-reference/checks/schema_diff.py --contract <cur>/contract.toml --baseline <base> --format plain`. Arguments are in `schema_diff.py:952-966`: `--contract`, `--baseline`, optional `--ledger`; the direction comes from each `contract.toml` row. Exit 1, 228 findings, 0 crashes. A plain per-pointer tree walk of old against new JSON (my own script) confirmed each classification below.
- Goldens at the tag: `cli`, `config`, `errors`, `execution-record`, `metadata`, `patch`, `project-lock`, `project`, `reports`. Absent at the tag, so new in 0.7.0: `cli-schema`, `config-v2`, `patch-v2`, `index`, `vendor-manifest`, `surface`. `cli`, `errors`, `reports` are already judged by the Rust gate against `crates/ocx_schema/contract/baseline/` (that holds the v0.6.8 copies, `baseline/RELEASE`). So the persisted kinds are the only ones with no v0.6.8 comparison today.
- `index` is a persisted/wire document that exists in v0.6.8 as code, but there is no golden or schema root at the tag (`git grep -n "golden/index" v0.6.8 -- crates/ocx_schema` finds nothing; the golden's first commit is after the tag). `schema_diff.py` cannot compare it; the v0.6.8 index wire is pinned by R11 in `.claude/artifacts/adr_interface_freeze.md:155`, and the check is "not established" for it.
- Findings per kind (new against old):
  - `patch`: one D01 description change (`PackageRef`) and the `$comment` addition. No schema change. (a)/(b).
  - `execution-record` (output, OCX writes it): 4 description rewordings; U03 on `ParentProcess.pid` and `Process.pid` (`format: uint32` dropped, `maximum: 4294967295` added). (b) integer bounds. Not a tightening: the Rust type is unsigned 32-bit either way.
  - `metadata` (input, tolerant): U05 `Var/oneOf/2` arm added = the new `default` modifier with `DefaultValue` (`crates/ocx_package/src/metadata/env/modifier.rs:10`; v0.6.8 had only path, constant, list). (a) addition. IN-05 `BundleMetadataVersion` minimum/maximum added: (b), the only arm is `const 1`, so no accepted file changes. IN-05 `EntrypointName/pattern added`: a differ artifact; my walk shows the same pattern and `maxLength 64` in both goldens, and the reader check is the same at both revisions (`crates/ocx_package/src/metadata/entrypoint.rs:30`, `v0.6.8:` same line). U03 `strip_components` `format: uint8` dropped, `minimum 0`/`maximum 255` kept: (b). 15 D01 rewordings (entrypoint spelling, `PackageRef`). No read-path break of package metadata found.
  - `project-lock` (both directions, OCX rewrites it): U03 `generated_at` gained `format: date-time` and `declaration_hash_version` lost `format: uint8`: (b). `generated_at` is still a plain `String` in the reader (`crates/ocx_project/src/lock.rs:102`, same at the tag), so no lock file is rejected. B11 `LockedTool.declared` `["string","null"]` to `"string"`: (b) null strip, TOML has no null. Class (d): the lock is rewritten by OCX; no key was removed or renamed.
  - `project` (`ocx.toml`, strict reader): 7 B11/IN-03, 16 IN-04 arm removed, 6 IN-04 enum added, 7 IN-06 default removed: all (b) null strip (every old arm was `anyOf [X, null]`, `default: null` or `type [T,null]`). 18 D01. One real removal: IN-02 `/$defs/TrustConfig/properties/sigstore`, together with the removed `$defs/SigstoreTrust`. New `sigstore` on `KeylessMatcher`, `lazy-mode`/`lazy-report` re-ref, `ScopeSpec` re-ref: additions.
  - `config` (`config.toml`, tolerant, fleet-written): 31 B11, 11 IN-03, 28 IN-04 arm removed, 3 IN-04 enum added, 10 IN-06: all (b) null strip. IN-05 `ShellConfig.consent` "additionalProperties closed": differ artifact of the `$ref` flattening; `ShellConsent` itself has the same closed shape in both goldens. 33 IN-07 "optional property added": new top-level `blobs`, `facts`, `sigstore`, `telemetry`, `PatchConfig.sources`, `RegistryConfig.index_expiry`/`index_publishers`/`index_signature`, `KeylessMatcher.sigstore` are (a); the rest of the IN-07 names (`consent`, `profiles`, `dir`, `required`, `source`, ...) exist at the tag and are flattening artifacts of the removed `anyOf` wrappers. Path fields moved to the shared `ConfigPath` `$ref` (`extra_ca_certs`, `toolchain_dir`, `records.dir`, `shell.profiles` items): (b). 15 D01.
- (c) findings, named first because they are the only reader-visible ones:
  1. **`[trust.sigstore]` is retired and the reader refuses it.** A v0.6.8 `config.toml` that sets `[trust.sigstore]` now fails: `Error::TrustSigstoreRetired`, slug `trust_sigstore_retired`, config error exit (`crates/ocx_config/src/loader.rs:1039` and `:1640` for files, `:836` for a stored chain layer, test at `:8646`; detection `loader.rs:1115-1124`; slug row `crates/ocx_cli/src/exit/detail_rows.txt:592`). The schema side: `$defs/SigstoreTrust` and `TrustConfig.properties.sigstore` are gone from both `config.json` and `project.json` (`v0.6.8:crates/ocx_trust/src/lib.rs:28-40` had the field; head `crates/ocx_trust/src/lib.rs:35` does not). Origin: commit `d11efad62` (`feat(index)!:`), after the tag and in no tag; decided in `.claude/artifacts/adr_publisher_trust_distribution.md:185` and `:202` ("refused by name, exit 78"). It is not recorded in `adr_interface_freeze.md` (no `trust.sigstore` hit). This is a read-path break of a persisted input that is owner-decided and announced by its commit subject; the freeze record should name it. It is not package metadata.
  2. In `ocx.toml` the same `[trust.sigstore]` is not refused: `crates/ocx_project/src/config.rs` has `deny_unknown_fields` on its own structs (`:27`, `:97`, `:133`) but `TrustConfig` (`crates/ocx_trust/src/lib.rs:34`) has no such attribute and the v0.6.8 reader already ignored the table for projects (its doc comment says so). So a 0.6.8 `ocx.toml` still loads; the schema lost a property the reader never read. Established by reading the serde types, not by running a parse.
  3. The differ does not report the removal in `config.json` at all (`TrustConfig.sigstore` removed, `SigstoreTrust` removed): the old `trust` property was `anyOf [$ref, null]`, so the pair is not walked. Only `project.json` shows IN-02. Not established why beyond that wrapper; it is a gap to name in `KNOWN-MISSES.md` terms.
  4. Semantic change at an unchanged type: path-valued keys now say "a leading `~` expands". `toolchain_dir` expanded `~` at the tag (`v0.6.8:crates/ocx_config/src/lib.rs:2356` test); for `extra_ca_certs` and `records.dir` whether 0.6.8 expanded is not established. The differ cannot see this (JDOC-EVO-06).
- Nothing in (c) touches package metadata, so the forbidden read-path break did not occur. The metadata `default` modifier is an addition; old packages still parse.
- Where the record goes: `.claude/artifacts/adr_interface_freeze.md`, "### Gates", bullet "Persisted documents" at `:354`; add a subsection `### Persisted documents against v0.6.8` after it (before "### Supersedes and amends" at `:357`). Plan section 9 step 2 is at `.claude/artifacts/plan_interface_freeze.md:303`. The ADR defers "the input-direction differ for persisted documents (codes B09, B10)" at `:379`, but the shipped `schema_diff.py` already has input codes `IN-01..IN-07` (`schema_diff.py:14`); the deferral line is stale and should say so.
- A test can hold this until the tag: `test/lint/test_contract_baseline.py` already shows the pattern (git tag access, `FETCH_TAGS` hint at line 41, run by `taskfiles/contract.taskfile.yml:71`). After `task contract:rotate TAG=v0.7.0` the baseline holds these kinds and the lint is redundant, so it is a pre-tag lint only.

### Step 1 (plan id PD.1): Record the persisted-document comparison in the freeze decision record
- Repository: this repository
- Files: `.claude/artifacts/adr_interface_freeze.md`
- Red first: grep `trust.sigstore` and `0.6.8` in the ADR's Gates region: `grep -n "trust.sigstore" .claude/artifacts/adr_interface_freeze.md` prints nothing; red today because the retired table, the only reader-visible persisted break, is not recorded. No executable test exists for prose; the Step 2 lint is the executable check.
- Change:
  1. Add `### Persisted documents against v0.6.8` after the bullet at `adr_interface_freeze.md:354`: the six kinds, their direction (from `contract.toml`), the counts per classification above, and the rule "every difference is an addition or a post-pass effect, except the one row below".
  2. List the one exception: `[trust.sigstore]` retired (reader refuses, exit 78, slug `trust_sigstore_retired`, commit `d11efad62`, decided in `adr_publisher_trust_distribution.md:185`); note `ocx.toml` still loads.
  3. List the three non-findings the differ prints (IN-05 `EntrypointName.pattern`, IN-05 `ShellConfig.consent`, IN-07 on pre-existing names) as differ artifacts, and the config-side removal the differ misses.
  4. Name `index` as not comparable (no golden at the tag) and the unreviewed `~` semantic on `extra_ca_certs` and `records.dir`.
  5. Fix `:379`: the input direction exists (`IN-01..IN-07`); keep only what is still missing, if anything.
- Test: `task claude:tests`
- Commit subject: `chore: the freeze record lists the persisted-document differences against v0.6.8`

### Step 2 (plan id PD.2): Pin the persisted-document differences with a lint against the tag
- Repository: this repository
- Files: `test/lint/test_persisted_vs_tag.py`
- Red first: `test/lint/test_persisted_vs_tag.py::test_only_the_recorded_removal_is_a_property_removal`: assert the set of findings whose message names a removed property (`IN-02`, or a `removed` message of any code), as `(file, pointer)`, equals `{("project.json", "#/$defs/TrustConfig/properties/sigstore")}`. Written first with an empty expected set it is red, because the diff reports that pointer today; adding the recorded row turns it green. Second case `test_the_run_reaches_all_six_kinds`: the plain output's `verdicts:` lines name all six `document=` values (a reader that stopped would otherwise look clean).
- Change:
  1. Build a temp baseline: for each of the six kinds `git show v0.6.8:crates/ocx_schema/tests/golden/<kind>.json`, a `contract.toml` made from the six matching rows of `crates/ocx_schema/contract/contract.toml` with paths pointing at the temp copies of the head goldens. Run `schema_diff.py --format json`.
  2. Assert the removal pin above and the floor of six documents; fail with the `FETCH_TAGS` hint when the `v0.6.8` tag is absent (do not skip: a skip would hide that it never ran).
  3. Prove the red: mutate a temp head copy (delete one property from `config.json`) and assert the removal set changes.
  4. State in the module docstring that the file is deleted in the rotation commit after the tag.
- Test: `uv run --directory test pytest lint/test_persisted_vs_tag.py -q -p no:cacheprovider`
- Commit subject: `chore: a lint holds the persisted-document differences against v0.6.8 until the tag`

### Already done in earlier phases
- The post-passes whose effects fill the findings are already in the goldens (null strip, unsigned bounds, `ConfigPath` `$ref`, description changes): the head goldens carry them, nothing left to implement.
- `crates/ocx_schema/contract/contract.toml` already classes all six kinds with direction, class and reader (rows for `config`, `project`, `project-lock`, `metadata`, `patch`, `execution_record`), so the comparison needs no new contract rows.
- `schema_diff.py` input direction exists already; the package list entry for it needs no code change.

### Outside the file set
- The six goldens and `schema_diff.py` need no change; the package list names them as inputs only.
- `crates/ocx_schema/contract/ledger.toml` and `baseline/`: only the rotation commit touches `baseline/` (ADR `:355`); the ledger holds no persisted-document rows and gets none, because the Rust gate does not judge these kinds before rotation.
- `test/lint/test_contract_baseline.py`: unchanged; its `REQUIRED_FILES` stay `cli`, `errors`, `reports`. After rotation, a decision whether `COMPAT_READ_FILES` should grow is the rotation's, not this package's.
- `.claude/artifacts/adr_interface_freeze.md` is also on the CARRY list if it edits the same file (not established); one owner for the ADR edit in this package, sections do not overlap.
- Generated and hub files: none altered (no golden, no `cli.json`, no rule catalog change).

### Owner actions
- Confirm the `[trust.sigstore]` refusal is the accepted outcome for 0.6.8 `config.toml` files, or order a tolerant read with a warning.
- After the v0.7.0 tag run `task contract:rotate TAG=v0.7.0` and drop `test/lint/test_persisted_vs_tag.py` in that commit.

### Risks
- The differ prints 228 findings for a run that is almost all null strip; without the pin in Step 2 a future real removal hides in the noise.
- Differ artifacts (IN-05 pattern, IN-05 consent, IN-07 names) come from the pairing of old `anyOf [$ref, null]` wrappers; I classified them by a separate walk, not by reading the differ's source.
- I did not run any Rust parse: the readers' verdicts rest on reading serde types and loader code at the cited lines.
- Not established: whether 0.6.8 expanded `~` for `extra_ca_certs` and `records.dir`; why the differ omits the `config.json` removal; whether `test/lint/` has a per-file floor that a new test file must update.
- `index` and the v0.6.8 index wire have no schema at the tag; their compatibility is held only by R11 and tests outside this package.

## WS7: Satellite contract floor 6 to 10 and a blocking satellite-verify

### Facts
- The floor is written once as a task var: `taskfiles/satellite.taskfile.yml:40` (`CONTRACT_SITE_FLOOR: 6`). `contract:floor` (`:114-120`) passes it as `--floor` to `scripts/satellite_contract.py`, so the script default (`scripts/satellite_contract.py:25`, `FLOOR = 6`) is never used by the task. The script default stays 6: `scripts/tests/test_satellite_contract.py:34-92` pin six-site cases against it.
- Sites are counted as distinct `ocx_contract_site` property values among passed testcases (`scripts/satellite_contract.py:50-56`); any failed, errored or skipped testcase is red (`:63-65`). The floor is applied only inside `.contract:run` (`taskfiles/satellite.taskfile.yml:229-231`), after the mirror's `-m ocx_contract_site` run.
- Text that restates the floor of 6: `taskfiles/satellite.taskfile.yml:81` (task desc), `:92` (summary, "fewer than 6"), `:115` (desc of `contract:floor`); `.claude/rules/subsystem-taskfiles.md:76` ("< 6 distinct passed site ids"); `.claude/rules/subsystem-ci.md:32` ("floored on 6 distinct"). `scripts/satellite_contract.py:6` shows `[--floor 6]` as a usage example only; leave it.
- Mirror side, read at its `origin/main` (56c22b99): seven distinct site ids exist: `push` (`test/tests/test_mirror_e2e.py:139`), `create` (`test_mirror_pipeline.py:332`), `lock_derive` (`test_mirror_pypi.py:498`), `cascade` (`test_ocx_spawn_sites.py:56`), `describe` (`:89`), `announce` (`:138`), `sign` (`test_signing.py:433`). The marker is declared at `test/pyproject.toml:16`. The local branch `chore/ocx-0-7-spellings` carries the same seven. No branch named like this one exists in the mirror, locally or on the remote (`git ls-remote --heads` returned nothing for `hex/interface-freeze-0.7`).
- Floor 10 needs at least three new distinct ids on top of the seven. The plan names four new sites (inspect, index_sign, sbom pull, announce --dry-run), giving 11 if all four ids are new. If the announce dry-run site reuses the id `announce`, the count is exactly 10 and still passes (the floor is `<`).
- The `satellite-verify` job is `.github/workflows/deep-repo.yml:163-241`. Job-level `continue-on-error: true` is `:175`. The comment above it (`:165-174`) says the flip is "deleting the `continue-on-error` line below and nothing else" and that the mirror PR carries it. The comment at `:230-233` ("the job is expected red until the mirror re-points") goes stale with the flip. `satellite-contract` (`:243-308`) has no `continue-on-error` and is already blocking. The only other `continue-on-error` in the file is `:92`, a different job.
- Both mirror jobs resolve a mirror branch named like the ocx branch (`github.head_ref || github.ref_name`) through `git ls-remote` (`deep-repo.yml:195-210` and `:256-271`); no branch means the mirror default branch. `test/lint/test_deep_satellite_lockstep_ref.py:59-75` pins that, and nothing pins the `continue-on-error` state of either job. No test in `.claude/tests/test_workflows.py` reads it either: `_runs` (`:1086-1090`) skips a job with `continue-on-error`, but only for gate tasks, not satellite ones.
- `deep-repo.yml` has only `workflow_call`. It runs through `verify-deep.yml` (`workflow_dispatch` at `:8`, job `repo` at `:65-69`, `nightly-red` at `:76` reads `needs.repo.result`). A dispatch of `verify-deep.yml --ref <branch>` is the dispatch the phase gate means. A job whose `continue-on-error` is removed turns the `repo` result and the nightly red when it fails; that is the point of the flip.
- Owner question 24 (flip yes or no) is not answered in the files. The plan (section 6 "P5", section 10) and `carry-over.md` both say "`satellite-verify` becomes blocking", and carry-over says this is decided. Step 2 follows that text. The brief for the flip is a single deleted line plus comments.
- Not established: whether `satellite-verify` is green on ocx `main` today (the design text flags it unchecked); I ran no build.
- Local proof: the floor is provable without the mirror. `task satellite:contract:floor REPORT=<junit>` on a hand-built six-site report exits 0 today (measured: "6 distinct ... (floor 6)", rc 0). Setting 10 makes it exit 1. The mirror arm (`task satellite:contract`) needs a mirror checkout on the same-named branch, docker, `uv`, `zot` and two cargo builds; the mirror's own checkout holds other work, so `OCX_MIRROR_DIR` must name a worktree cut from the mirror branch (task `.worktree:add` runs `git worktree add --detach ... HEAD`, `:155`, so the branch must be that checkout's HEAD). `task satellite:verify OCX_MIRROR_DIR=<that worktree>` also proves compile and closure locally. The `continue-on-error` flip itself is provable only by dispatching `verify-deep.yml` on the pushed branch.
- Order: WC-MIR first (the same-named mirror branch with the four sites, pushed by the owner), then WS7. Locally the two commits are independent, nothing is red between them because no CI runs on unpushed commits. On the remote, the mirror branch must be pushed before or with this branch, otherwise `satellite-contract` resolves the mirror default branch (7 ids) and reds on floor 10, and `satellite-verify` (now blocking) builds the old mirror against the new crates and reds.

### Step 1 (plan id SG.1): Raise the contract-site floor from 6 to 10
- Repository: this repository
- Files: `taskfiles/satellite.taskfile.yml`, `scripts/tests/test_satellite_contract.py`, `.claude/rules/subsystem-taskfiles.md`
- Red first: `scripts/tests/test_satellite_contract.py::test_the_taskfile_floor_is_ten` (new): load `taskfiles/satellite.taskfile.yml` with `yaml.safe_load`, assert `vars["CONTRACT_SITE_FLOOR"] == 10`, then run `task satellite:contract:floor REPORT=<nine-site report>` (rc 1, stderr names "below the floor of 10") and with a ten-site report (rc 0). Red today because the var is 6 (a nine-site report passes). Also the manual check: `task satellite:contract:floor REPORT=<six-site junit>` exits 0 today and must exit 1.
- Change:
  1. `taskfiles/satellite.taskfile.yml:40` set `CONTRACT_SITE_FLOOR: 10`.
  2. Same file `:81`, `:92`, `:115`: replace "6" by "10" in the desc and summary text.
  3. `scripts/tests/test_satellite_contract.py`: add the new test above, using `shutil.which("task")` and `pytest.fail` if missing (the pattern of `.claude/tests/test_ai_config.py:1240-1260`; a skip would count against the skip ceiling). Build reports with the file's own `_case` helper (`:21-24`).
  4. `.claude/rules/subsystem-taskfiles.md:76`: "< 6 distinct" becomes "< 10 distinct".
- Test: `uv run --project test pytest scripts/tests/test_satellite_contract.py -q --basetemp=<scratch dir>`
- Commit subject: `chore(satellite): the contract gate floors on 10 distinct ocx spawn sites`

### Step 2 (plan id SG.2): Make satellite-verify blocking
- Repository: this repository
- Files: `.github/workflows/deep-repo.yml`, `test/lint/test_deep_satellite_lockstep_ref.py`, `taskfiles/satellite.taskfile.yml`, `.claude/rules/subsystem-ci.md`, `.claude/rules/subsystem-taskfiles.md`
- Red first: `test/lint/test_deep_satellite_lockstep_ref.py::test_both_mirror_jobs_are_blocking` (new): for each of `_mirror_jobs(workflow)` assert `"continue-on-error" not in workflow["jobs"][name]`. Red today because `satellite-verify` carries `continue-on-error: true` (`deep-repo.yml:175`). Reuse the `workflow` fixture (`:54-56`).
- Change:
  1. `deep-repo.yml:175` delete the `continue-on-error: true` line. Rewrite the comment at `:164-174` to say the job blocks and that a lockstep change upgrades the mirror on a same-named branch (the next step in the job already says so at `:187-188`); drop the "never a required check while set" warning. Fix `:230-233` to drop "expected red until the mirror re-points".
  2. `taskfiles/satellite.taskfile.yml:9-12` header: replace "each `continue-on-error: true` until the mirror side lands" with a sentence that `verify-deep.yml` runs both and both block.
  3. `.claude/rules/subsystem-ci.md:32`: `satellite-verify` is blocking; remove the "non-blocking" text, the DEC-4 flip sentence and the "never required" warning; in the same line change "floored on 6" to "floored on 10".
  4. `.claude/rules/subsystem-taskfiles.md:75` and `:76`: remove "`continue-on-error: true` until the mirror re-points" and "`continue-on-error: true` until the mirror marks its sites"; say both run in `verify-deep.yml` and block.
  5. Add the new test in `test/lint/test_deep_satellite_lockstep_ref.py`.
- Test: `cd test && uv run pytest lint/test_deep_satellite_lockstep_ref.py -q --basetemp=<scratch dir>`. Also run once before the commit: `task workflows:lint` and `task claude:tests` (the workflow tests read the job set at `.claude/tests/test_workflows.py:2893-2901`; the rule files are read by `test_ai_config.py`).
- Commit subject: `chore(ci): the satellite-verify job blocks the deep tier like satellite-contract`

### Already done in earlier phases
- Nothing. No earlier phase touched the floor, `deep-repo.yml:175` or the satellite rule text (the last commits on the two package files are older: `73f99f8b8`, `805dda909`, `4e231bc2d`).

### Outside the file set
- `scripts/satellite_contract.py` (default `FLOOR = 6`, usage line `:6`): no change; the task always passes `--floor`, and its tests rely on the default.
- `.github/workflows/verify-deep.yml`: template-owned (first line says so); no change needed, `nightly-red` already reads `needs.repo.result`.
- `AGENTS.md:17` calls `satellite:verify` "an obligation"; true after the flip, no change.
- `test/LINT_FLOOR` (989 today): one new lint test raises the count by one; hub file, the integration step raises it once (not required for green: it is a floor, not an equality).
- The mirror branch and its four sites: package WC-MIR.
- Dispatching `verify-deep.yml` on the pushed head and reading `satellite-verify` and `satellite-contract` (10 distinct sites): finalize, owner push first.

### Owner actions
- Push the mirror branch named `hex/interface-freeze-0.7` (package WC-MIR) before or together with this branch.
- Confirm owner question 24 (the flip) if "decided" in `carry-over.md` is not binding; step 2 is separable and can be dropped.
- After the push, dispatch `verify-deep.yml` on the branch (or label the pull request `run-deep`) and check `Satellite Verify (ocx-mirror)` is green and `Satellite Contract (ocx-mirror)` reports at least 10 sites.
- Re-point the mirror `external/ocx` and merge the mirror branch right after this series merges, or the next nightly on `main` reds `satellite-verify`.

### Risks
- Not established: that `satellite-verify` is green against the series. It needs the WC-MIR branch to compile against the changed error types and `PushReport.digest`; I ran no cargo build.
- Not established: that the four new mirror sites have distinct ids and all pass; the mirror branch does not exist yet. With the announce dry-run reusing `announce`, the count is exactly 10 and a single skip reds.
- After the flip, any ocx pull request without a same-named mirror branch builds the mirror default branch (pinned to an older ocx) against the changed crates; an ecosystem-crate break then reds the deep tier. That is the lockstep rule the job was written for, but it makes the nightly on `main` red between the ocx merge and the mirror re-pin.
- `satellite-contract` installs ocx 0.6.2 through `setup-ocx` for tooling (`deep-repo.yml:296-302`); unrelated to the floor, not changed.
- The new `scripts/tests` case needs `task` on PATH in the `scripts-tests` job; I did not establish that the job has it. If it lacks `task`, replace the subprocess part with the `yaml.safe_load` value check plus `contract.check(report, floor)` on nine and ten sites.

## WC-MIR: ocx-mirror lockstep branch (blocks the tag)

### Facts
- Consumer: repository `ocx-mirror`, `origin/main` at its tip. It pins ocx as the submodule `external/ocx` (url `https://github.com/ocx-sh/ocx.git`) at the ocx main commit that precedes this branch (an ancestor of it). Its workspace path-depends on eleven ocx crates: ocx_config, ocx_console, ocx_env, ocx_exit, ocx_index, ocx_oci, ocx_package, ocx_sign, ocx_trust, ocx_util, ocx_python (`Cargo.toml:58-72`). It never links `ocx_cli`; it spawns the `ocx` binary and parses its JSON. It keeps a verbatim copy of ocx's tracing init in `src/tracing_init.rs`.
- No branch `hex/interface-freeze-0.7` exists in `ocx-mirror`, locally or on its remote (`git branch -a` and `git ls-remote --heads origin` show none). The worker creates it from `origin/main`. The mirror checkout is on another branch with uncommitted files, so the worker makes a mirror worktree under the mirror's `.agents/worktrees/` for it, never touching the main checkout.
- `task satellite:verify` takes the mirror's HEAD: `git -C $OCX_MIRROR_DIR worktree add --detach .tmp/satellite-verify/mirror HEAD` (`taskfiles/satellite.taskfile.yml`, task `verify`). It then rsyncs this tree over that worktree's `external/ocx`, runs `cargo build --workspace` and the operations-tier closure check. To compile the prepared branch the worker runs `OCX_MIRROR_DIR=<mirror worktree on the branch> task satellite:verify`, so the branch is that worktree's HEAD. The `.lock` sub-task compares `Cargo.lock` freshness only when the ocx tree equals the pinned gitlink tree; otherwise it prints "freshness not checked".
- CI resolves the same-named mirror branch with `git ls-remote --exit-code --heads` in `.github/workflows/deep-repo.yml` (`satellite-verify` at line 163 with `continue-on-error: true` at line 175; `satellite-contract` at line 243; guarded by `test/lint/test_deep_satellite_lockstep_ref.py`). The branch must be pushed by the owner for those jobs to see it.
- Contract sites: a site is a distinct `ocx_contract_site("<id>")` marker on a mirror pytest case. `scripts/satellite_contract.py --floor` counts the distinct ids of passed cases; failed, errored or skipped cases make it red. `CONTRACT_SITE_FLOOR: 6` is at `taskfiles/satellite.taskfile.yml:40`; `scripts/tests/test_satellite_contract.py` asserts the text "below the floor of 6 distinct". WS7 owns raising the floor to 10.
- The mirror has 7 distinct sites at `origin/main`, not 6 (6 is the floor): `push` (`test/tests/test_mirror_e2e.py:139`), `create` (`test_mirror_pipeline.py:332`), `lock_derive` (`test_mirror_pypi.py:498`), `cascade`, `describe`, `announce` (`test_ocx_spawn_sites.py:56`, `:89`, `:138`), `sign` (`test_signing.py:433`). The marker is declared at `test/pyproject.toml:16`. The `announce` case skips unless the ocx channel is `test` (a `__testing` build), and a skip counts as red.
- Four new sites are wanted: `inspect`, `index_sign`, `sbom` (pull), `announce_dry_run`. That makes 11 ids against floor 10. They belong in `test/tests/test_ocx_spawn_sites.py`, whose docstring says the sites live beside their legs. Vehicles: `package pipeline prepare` calls `inspect_candidates` (`src/command/package/pipeline/prepare.rs:728`); the `registry sync` cases with an `index_sign:` spec (`test_registry_sync_index.py`, `test_signing.py`); `package pipeline sbom --pull-only --content-dir` (`sbom.rs`, `pull_one`); `package pipeline announce --dry-run`.
- Mirror's own checks: `task rust:format:check`, `task rust:clippy:check`, `ci:lint`, `ci:test` (Bazel unit), `verify:scoped`. Per-crate `cargo test -p ocx_mirror_pipeline <filter>` works. Acceptance: `cd test && task -- tests/<file>::<name> -v` (rebuilds; needs `OCX_COMMAND`, `OCX_MIRROR_COMMAND`, zot on `PATH` or `OCX_TEST_ZOT`; Sigstore cases need Docker unless `OCX_TEST_NO_DOCKER=1`). `test/conftest.py:248` asserts `OCX_COMMAND` exists.
- Commit convention in the mirror: Conventional Commits with scope (`fix(plan):`, `feat(push):`, `chore(deps): bump external/ocx to <sha>`). Its workflow rule names `build:` for the pointer commit, but its log uses `chore(deps):`. Its `AGENTS.md` says the submodule is read-only and a pointer bump is its own commit.
- Wire at this branch head (goldens `crates/ocx_schema/tests/golden/reports.json`, `cli.json`):
  - `package push` root `PushReport`, schema_version 3: `identifier`, `pinned_identifier`, `digest` replace `manifest_digest`; `cascade_tags_written` is `rolling_tags_written`; `layers` is `layer_counts` with `mounted_count`, `uploaded_count`, `verified_count` (`crates/ocx_oci/src/client.rs:56`, `crates/ocx_cli/src/api/data/push.rs`). `status` is the single value `pushed`.
  - `package inspect`, schema_version 2: `packages[].candidates[].pinned` is `pinned_identifier`; candidates carry `digest` (`crates/ocx_package/src/report.rs`).
  - `package pull` root `Paths`, schema_version 2: the `paths` map is an `items` array of rows (`identifier`, `pinned_identifier`, `digest`, `path`) (`crates/ocx_cli/src/api/data/paths.rs`).
  - `package announce`, schema_version 2; `package sign --tags-file` sweep, schema_version 3, flat `{schema_version, items:[{tag,status,...}]}` with status `succeeded` instead of `completed` (`crates/ocx_cli/src/api/data/sweep.rs`); `index sign`, schema_version 1.
  - Error document `ERRORS_SCHEMA_VERSION=2` adds `error.retryable`; the mirror's `ErrorDocument` ignores unknown fields.
  - `package announce --out` is removed (tombstone `crates/ocx_cli/src/command/removed.rs:47`); `--output` replaces it and excludes `--fork` and `--transport`. `OCX_LOG` is `Removed` and exits 78; the cascade is `OCX_LOG_CONSOLE`, `OCX_LOG_LEVEL`, `RUST_LOG` (`crates/ocx_cli/src/tracing_init/log_settings.rs:131`). `index sign` takes `--expires-in <DURATION>` (s/m/h/d, at most `366d`); `--expires-in-days` is gone. The catalog key is `expires_at` (`crates/ocx_index/src/wire.rs`; Rust field stays `expires`). `package cascade repair --dry-run` with planned work exits 88 (`PendingWork`); a finding left after repair exits 65 (`crates/ocx_cli/src/conventions.rs:452`). An invalid public `OCX_*` value exits 78; `ocx_env::EnvVar::bool_or` returns `Err(InvalidEnv)` for `OCX_OFFLINE` and `OCX_FROZEN`.
- Mirror readers of changed wire, all at `origin/main`:
  - `crates/ocx_mirror_pipeline/src/ocx_cli.rs`: `FORWARDED_OCX_VARS`; `forward_ocx_env` (about line 70), the one choke point for every ocx child; `ErrorDocument` and `failure_detail` (lines 91-130). Tests in `ocx_cli/tests.rs` (forwarded names, line 1-40).
  - `ocx_cli/push.rs:28-45` `PushReport` (`manifest_digest`, `cascade_tags_written`, `status`, `layers: LayerReuse`, all `serde(default)`); parse at `:267`. `python_push.rs:56-65` `EnvPushReport`, built at `:252-255`, tests `:824-847`. Callers `src/command/package/pipeline/push.rs:387,871` and `push/alias.rs:383`. The test stub `crates/ocx_mirror_test_support/src/lib.rs:120` echoes `{"cascade_tags_written":[...],"status":"pushed"}`.
  - `crates/ocx_mirror_report/src/run_summary.rs:97` `LayerReuse {mounted, uploaded, verified}` is one type serving two purposes: it deserializes the ocx wire and it is the persisted `run-summary.json` shape (`VersionSummary.layer_reuse`, `cascade_tags_written`). Mirror tests that pin the persisted names: `test_mirror_cargo.py:317,640`, `test_mirror_e2e.py:228-233`, `test_mirror_mount.py:241-270`, `test_mirror_pipeline.py:476`, notify and test_support fixtures.
  - `ocx_cli/inspect.rs:38` `Candidate.pinned: String` (required, no default), parse `:92`, fixtures `:134-170`.
  - `lock_derive.rs:41-56` `PullReport` (untagged `Wrapped{paths}` or `Bare(map)`), parse `:95`, lookup by the requested package string; stubs at `:541,615,642` and `test/tests/test_mirror_pypi.py:194` use `{"schema_version":1,"paths":{...}}`.
  - `src/command/package/pipeline/sbom.rs:505-540` `pull_one` reads raw `report["paths"]` as an object (`:526-527`); tests `sbom/tests.rs:366`.
  - `ocx_cli/announce.rs:136` pushes `--out`; `AnnounceReport` (about `:246-270`) is a subset parse; parse at `:224`. Argv assertions in `announce/tests.rs` and `src/command/package/pipeline/push/tests/announce*.rs`; caller `src/command/package/pipeline/announce.rs:62-100`.
  - `ocx_cli/index_sign.rs:32-137` passes `--expires-in-days <n>`; test `index_sign/tests.rs:78`; harness `test/src/signed_index.py:466`; docs `docs/reference/registry-yml.md:455`; comment `serve.rs:441`. The spec key `index_expires_in_days` is the mirror's own interface and stays.
  - `registry_sync/stage.rs:837-862` `renewal_due` reads the raw `catalog.get("expires")`. After the rename that returns nothing, so renewal is never reported due. `index_check.rs` and `cache.rs` already go through the library types.
  - `ocx_cli/sign.rs:419-480,660-700` `SweepEnvelope` and `SweptOutcome` read `{data:{tags:[...]}}` with status `completed`. It is narration only, so the mismatch is silent today. Fixture `sign/tests.rs:502`.
  - `ocx_cli/create.rs:59-65` `resolves_tags_remotely()` reads `OCX_OFFLINE` and `OCX_FROZEN` with `.bool_or(false).unwrap_or(false)`, which swallows `InvalidEnv`. Caller `orchestrator.rs:1039`. Tests `create/tests.rs:100-230`.
  - `src/command/package/pipeline/cascade.rs:72` `OCX_FINDINGS_REMAIN: i32 = 65`, `:99` `unrepaired = status.code() == Some(...)`, `:105` hint for code 64, argv builder `:188-196`, tests `:293-335`, doc comment `:20-45`.
  - `src/tracing_init.rs:110,174-194` reads `OCX_LOG_CONSOLE`, `OCX_LOG`, `RUST_LOG`; comment `src/main.rs:57`; docs `docs/reference/cli.md:18`.
  - Docs naming the floor: `docs/reference/mirror-yml.md:973-975` ("co-located ocx must be 0.5.5 or newer"), `docs/reference/registry-yml.md:842-844`.
- Spawned subcommands that need no change: `--format json package inspect --`, `package pull --`, `package attest`, `package sign`, `package description push` (`describe.rs:244`), `package create` (already `--output`), `index sync`, `package verify`.
- `ocx.toml` pins `[tools].ocx` to a 0.6.8 canary and `[group.release.tools].ocx` to 0.6.8; `ocx.lock` follows. Moving them to a 0.7.0 build needs a published canary of merged ocx main. That cannot exist before the merge.

### Step 1 (plan id MIR.1): Read every ocx report through one schema-version check, with wire types apart from persisted types
- Repository: ocx-mirror
- Files: `crates/ocx_mirror_pipeline/src/ocx_cli.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/push.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/inspect.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/announce.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/sign.rs`, `crates/ocx_mirror_pipeline/src/lock_derive.rs`, `crates/ocx_mirror_pipeline/src/python_push.rs`, `crates/ocx_mirror_report/src/run_summary.rs`, `crates/ocx_mirror_test_support/src/lib.rs`, `src/command/package/pipeline/sbom.rs`, `src/command/package/pipeline/push.rs`, `src/command/package/pipeline/push/alias.rs`, their `tests.rs` neighbours, `test/tests/test_mirror_pypi.py`
- Red first: `cargo test -p ocx_mirror_pipeline ocx_cli::tests::decode_report_refuses_an_unknown_schema_version`: `decode_report::<T>("{\"schema_version\":99}", "package push", 3)` is an error whose text contains `99`, the supported version `3` and "upgrade ocx-mirror"; red today because `decode_report` does not exist (compile error). Second case in `ocx_cli/push/tests.rs`: a version-3 fixture `{"schema_version":3,"identifier":"r/t:1","pinned_identifier":"r/t@sha256:..","digest":"sha256:..","rolling_tags_written":["1"],"layer_counts":{"mounted_count":1,"uploaded_count":2,"verified_count":3},"status":"pushed"}` yields `rolling` tags `["1"]` and counts `1,2,3`; red today because `cascade_tags_written` and `layers` are absent so both default empty and the assertion on `["1"]` fails with no parse error.
- Change:
  1. In `ocx_cli.rs` add `pub(crate) fn decode_report<T: DeserializeOwned>(stdout: &str, command: &str, expected: u32) -> Result<T, ReportError>`: read a `{schema_version}` head, refuse any other value with "ocx '{command}' printed schema_version {found}; this ocx-mirror reads [{expected}]. Install the ocx pinned in ocx.toml, or upgrade ocx-mirror.", then decode `T`. Constants per site: push 3, inspect 2, pull 2, announce 2, sweep 3.
  2. `ocx_cli/push.rs:28-45,267`: replace the deserialized struct by a wire DTO with the new names (`digest`, `rolling_tags_written`, `layer_counts`, `*_count`) and convert it to the existing `PushReport` values. Keep the rest of the pipeline on the mirror's own names.
  3. `run_summary.rs:97`: stop deserializing the ocx wire through `LayerReuse`. The persisted `run-summary.json` keeps `cascade_tags_written` and `layer_reuse.{mounted,uploaded,verified}`; add the wire counts type beside the push DTO. `python_push.rs:56-65,252-255` follows the same DTO.
  4. `ocx_cli/inspect.rs:38,92`: the wire key is `pinned_identifier` (the Rust field may stay `pinned`, with a serde rename); decode through `decode_report` with version 2.
  5. `lock_derive.rs:41-95`: drop the untagged `Wrapped`/`Bare` enum; decode `{schema_version:2, items:[{identifier, path, ...}]}` and look the interpreter up by the row's `identifier`. Update the stubs at `:541,615,642` and `test_mirror_pypi.py:194`.
  6. `sbom.rs:505-540` `pull_one`: decode through `decode_report` (version 2) and read `items[0].path`; update `sbom/tests.rs:366`.
  7. `ocx_cli/sign.rs:419-480,660-700`: flat `items`, status `succeeded`, version 3 check via `decode_report`; update `sign/tests.rs:502`. A failed decode still narrates only.
  8. `ocx_cli/announce.rs:224`: add the version 2 check on the subset parse.
  9. `ocx_mirror_test_support/src/lib.rs:120`: the stub prints the new push report with `schema_version`.
- Test: `cargo test -p ocx_mirror_pipeline -p ocx_mirror_report -p ocx_mirror_test_support` (the two crates and the root `ocx_mirror` package's affected filters `cargo test -p ocx_mirror pipeline::sbom pipeline::push` are added by the worker)
- Commit subject: `feat(ocx-cli)!: read ocx 0.7 reports through one schema-version check and refuse an unknown version`

### Step 2 (plan id MIR.2): Follow the renamed flags, env variable and exit codes of ocx 0.7
- Repository: ocx-mirror
- Files: `crates/ocx_mirror_pipeline/src/ocx_cli/announce.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/index_sign.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli/create.rs`, `crates/ocx_mirror_pipeline/src/ocx_cli.rs`, `crates/ocx_mirror_pipeline/src/orchestrator.rs`, `src/command/package/pipeline/cascade.rs`, `src/tracing_init.rs`, `src/main.rs`, their `tests.rs` files, `test/src/signed_index.py`, `docs/reference/cli.md`, `docs/reference/registry-yml.md`, `docs/reference/mirror-yml.md`
- Red first: `cargo test -p ocx_mirror_pipeline ocx_cli::announce` (argv case asserts `--output`, not `--out`), `ocx_cli::index_sign` (asserts `--expires-in 30d` for `index_expires_in_days: 30`), `ocx_cli::tests::the_ocx_log_variable_never_reaches_a_child` (spawns `sh` through `forward_ocx_env` with `OCX_LOG=debug` set and expects it empty), `ocx_cli::create` (with `OCX_OFFLINE=maybe` `resolves_tags_remotely()` returns `Err`), and in the root crate `cargo test -p ocx_mirror pipeline::cascade` (exit 88 reads as unrepaired). Each is red today: `--out` and `--expires-in-days` are the current argv, `OCX_LOG` is not removed, the invalid value reads as unset, and 88 is neither 65 nor 64.
- Change:
  1. `announce.rs:136`: `--out` becomes `--output`; fix the doc comment at about `:97-103`; update the argv assertions in `announce/tests.rs` and `push/tests/announce*.rs`.
  2. `index_sign.rs:32-137`: pass `--expires-in <n>d`; update `index_sign/tests.rs:78`, `test/src/signed_index.py:466`, `docs/reference/registry-yml.md:455` and the `serve.rs:441` comment.
  3. `ocx_cli.rs` `forward_ocx_env`: add `cmd.env_remove("OCX_LOG")` so a stale operator variable does not make every ocx child exit 78.
  4. `tracing_init.rs:110,174-194` and `main.rs:57`: read `OCX_LOG_CONSOLE`, then `OCX_LOG_LEVEL`, then `RUST_LOG`; `docs/reference/cli.md:18` names the same three.
  5. `create.rs:59-65`: `resolves_tags_remotely` returns `Result<bool, ocx_env::InvalidEnv>`; propagate it at `orchestrator.rs:1039` so a bad value fails the run as ocx would (exit 78). Scope of this item is one phrase in the inputs ("MIR-10"); this reading is the narrowest that removes the swallowed error.
  6. `cascade.rs:72,99,105`: treat 88 (dry-run found planned work) and 65 as unrepaired; the mirror's own exit stays 65 (`CascadeUnrepaired`). Update the doc comment `:20-45` and the `--dry-run` help text. The `cascade` contract site (`test_ocx_spawn_sites.py:56`) already asserts the mirror returns 65.
  7. `docs/reference/mirror-yml.md:973-975`: the co-located ocx floor is 0.7.0 because of the schema-version check.
- Test: `cargo test -p ocx_mirror_pipeline ocx_cli:: && cargo test -p ocx_mirror pipeline::cascade`
- Commit subject: `fix(ocx-cli)!: spawn ocx 0.7 with --output, --expires-in and OCX_LOG_LEVEL, and read its exit 88`

### Step 3 (plan id MIR.3): Read the signed catalog's expiry under its 0.7 key
- Repository: ocx-mirror
- Files: `crates/ocx_mirror_pipeline/src/registry_sync/stage.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/stage/tests.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/index_check/tests/fixture.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/index_check/tests/judgement.rs`, `crates/ocx_mirror_pipeline/src/registry_sync/serve/tests.rs`, `test/tests/test_registry_sync_signed_harness.py`, `test/src/signed_index.py`
- Red first: `cargo test -p ocx_mirror_pipeline registry_sync::stage::tests::renewal_is_due_inside_the_window` (the existing renewal tests with their fixture changed to `"expires_at"`): a catalog expiring in one day is due; red today because `renewal_due` reads `catalog.get("expires")`, finds nothing, and so reports a fresh catalog as never due. The test at `stage/tests.rs:719` with an unparseable catalog stays and must still report due.
- Change:
  1. `stage.rs:837-862`: replace the raw lookup with `ocx_index::CatalogDocument` and its `expires` field; an unreadable or unparseable catalog means renewal is due.
  2. Rename the key `expires` to `expires_at` in the fixtures at `stage/tests.rs:69,719`, `index_check/tests/fixture.rs:81`, `index_check/tests/judgement.rs:263`, `serve/tests.rs:638`, `test_registry_sync_signed_harness.py:59,114` and the comment at `signed_index.py:458`.
- Test: `cargo test -p ocx_mirror_pipeline registry_sync::`
- Commit subject: `fix(registry-sync): read the catalog expiry under its expires_at key so renewal is due again`

### Step 4 (plan id MIR.4 and MIR.5): Add four contract sites and move the pin to this branch
- Repository: ocx-mirror
- Files: `test/tests/test_ocx_spawn_sites.py`, `external/ocx` (gitlink), `Cargo.lock` if it changes, `docs/reference/environment.md` only if a leg table names a changed spelling
- Red first: `ocx_contract_site` cases `inspect`, `index_sign`, `sbom`, `announce_dry_run` in `test_ocx_spawn_sites.py`, run with `OCX_COMMAND` set to a build of this ocx branch: each drives the leg named in Facts and asserts the leg's own outcome (for example `package pipeline announce --dry-run` exits 0 and its log names the planned tags; `package pipeline sbom --pull-only --content-dir` leaves the content dir populated from the `items[0].path` row). Red until steps 1 and 2 are present, since the same cases fail on the unmodified parsers with a schema-version or argv error. Then `OCX_MIRROR_DIR=<mirror worktree> task satellite:contract` reports at least 11 distinct sites.
- Change:
  1. Add the four tests beside their legs in `test_ocx_spawn_sites.py`, each marked `@pytest.mark.ocx_contract_site("<id>")` as the existing seven are; reuse the fixtures the file already uses (registry, `ocx_binary`, `mirror_binary`).
  2. Point `external/ocx` at this ocx branch head so `cargo build --workspace` and `.lock` see the candidate (own commit, `chore(deps)` as the mirror's log does). `Cargo.lock` is regenerated only if the build says it is stale.
  3. Run `OCX_MIRROR_DIR=<mirror worktree on hex/interface-freeze-0.7> task satellite:verify` and `task satellite:contract` from this repository; both are the phase gate.
- Test: `cd test && task -- tests/test_ocx_spawn_sites.py -v` (with `OCX_COMMAND` and `OCX_MIRROR_COMMAND` set; the `announce` case needs a `__testing` ocx)
- Commit subject: `test(contract): drive inspect, index sign, sbom pull and announce --dry-run so the contract check counts eleven sites`

### Already done in earlier phases
- The ocx side of every wire change above (reports at head, `--output`, `--expires-in`, `expires_at`, exit 88, `OCX_LOG` retirement, `InvalidEnv`) landed in phases 0 to 4; the goldens in `crates/ocx_schema/tests/golden/` are the record. Nothing on the mirror side is done: `origin/main` carries no change for them.
- `package create --output`, `package description push` and `package inspect`/`pull` argv already match head, so no step touches them.

### Outside the file set
- `taskfiles/satellite.taskfile.yml` (`CONTRACT_SITE_FLOOR`, comment text) and `scripts/tests/test_satellite_contract.py` ("floor of 6" string): owned by WS7, which raises the floor to 10 once Step 4 exists. This package only supplies the four sites.
- `.github/workflows/deep-repo.yml` (`continue-on-error` on `satellite-verify`): an owner decision, not a worker step.
- Generated and hub files stay with no package: schema goldens, `ledger.toml`, `test/SUITE_FLOOR` and the other floors, `crates/TEST_TARGET_MAP.toml`. None changes in this repository from this package.
- Mirror `ocx.toml`/`ocx.lock` re-pin to a 0.7.0 build, `release-group`, `OCX_CONTAINER_CLI_TAG` (`src/command/package/pipeline/generate/ci/matrix.rs`) and the `setup-ocx` versions in `.github`: follow the tag, after the merge.
- Mirror docs outside the lines named above (`docs/reference/environment.md` leg table naming floors): one worker pass in Step 4 only if a changed spelling appears; not established that any does.

### Owner actions
- Push the mirror branch `hex/interface-freeze-0.7` so the deep jobs resolve it by name.
- Decide whether `satellite-verify` stops being `continue-on-error` before the tag.
- After the ocx PR merges, re-point `external/ocx` to the merged commit (finalize rewrites ocx commit hashes, so the branch head pin is stale).
- After merge, publish a 0.7.0 canary, set `[tools].ocx` to it and re-run `ocx lock` in the mirror.
- After the tag, bump the release-group pin, `OCX_CONTAINER_CLI_TAG` and the `setup-ocx` versions, then merge the mirror pull request.

### Risks
- Not established: the full set of Rust compile breaks of the mirror against this head (cargo is not run here). Spot checks found no removed symbol the mirror uses, and none of `VerifyErrorKind::TargetNotFound` (new `available`) or `TufFetchFailed` (now holds `detail`) matches in the mirror, but only `cargo build --workspace` in the satellite worktree settles it. If it breaks, add a step 0 fixing the compile first.
- Not established: whether `satellite-verify` is green on ocx main today, and whether the mirror's `Cargo.lock` or Bazel files need regeneration after the re-pin.
- Not established: the exact scope of MIR-2 (`skipped_existing`). The mirror only uses it as its own `VersionStatus` and as a `status` string compared at `src/command/package/pipeline/push.rs:388,872`; ocx head's push `status` has the single value `pushed`, so that branch is dead code against ocx 0.7. Deleting it changes the persisted status table and the notify tests, so this brief leaves it out of the steps. Decide before the worker starts.
- MIR-10 is one phrase in the inputs; Step 2 item 5 is a reading, not a decided shape.
- The `announce` site skips on a release ocx and a skip is red; the worker needs a `__testing` build of this ocx branch for `OCX_COMMAND`.
- `lock_derive` looks the row up by comparing the requested string with the row `identifier`; ocx may normalise that identifier (registry, default tag). The worker verifies with a real pull before trusting equality.
- Splitting `LayerReuse` changes no persisted name only if the unit and Python tests named in Facts keep passing unmodified; any edit to them means the persisted format moved.
- Two mirror worktrees must not share a `CARGO_TARGET_DIR`; each takes its own and its own pytest `--basetemp`.
- Acceptance tests need Docker for the Sigstore cases and zot on `PATH`; without them those cases skip and a skip is red for contract sites.

## WC-SDK: ocx-sdk-python follows the 0.7.0 interface (ready before the tag, released after)

### Facts

Anchors: `ocx-sdk-python` at origin/main `48f9af3` (version 0.2.0); this repository at `e9df72eb3`.

What the SDK is
- It wraps the `ocx` binary; it never links it. Discovery order is `exe=`, `OCX_SDK_EXE`, `PATH`, then ocx's install symlink (`ocx-sdk-python` `tests/contract/test_bootstrap_contract.py:80`; the variable is declared at `src/ocx_sdk/_bootstrap.py:68`). `OCX_SDK_EXE` is the binary-under-test variable the design names. Confirmed.
- Parsers are hand-written: `src/ocx_sdk/_results.py` (3039 lines, 25 `_object(raw` sites, about 58 structs with `from_dict`/`from_json`). Nothing in the repository mentions `ocx-sdkgen`. There is no generator, no generated directory and no pinned generator input.
- The only vendored input is `tests/fixtures/contract/reports.v1.json` (a copy of the reports schema, produced by `cargo run -p ocx_schema -- reports`, per `tests/fixtures/contract/README.md:11`). Its `reports` map holds 53 roots and `$defs` 192 entries. The golden in this repository (`crates/ocx_schema/tests/golden/reports.json`) holds 62 roots and 358 `$defs`, and is pinned byte for byte to that command by `crates/ocx_schema/tests/golden_schemas.rs`. Refreshing the fixture is therefore a file copy; no cargo run is needed.
- `errors.json` and `cli.json` are not vendored. The SDK has no slug list and no command table; `ErrorEnvelope.detail` is a plain `str | None` (`src/ocx_sdk/_results.py:355-377`).

Version floors
- `TESTED_OCX_VERSION = "0.6.2"` at `src/ocx_sdk/_types.py:30`, `MIN_SUPPORTED = "0.6.2"` at `_types.py:33`. The compat gate is `_client.py:845-857` (it probes plain `ocx version`, compares the dotted head, ignores a pre-release tail). Pinned again in `tests/unit/test_types.py:398-399`, `docs/guide/reproducible-ci.md:24`, `docs/reference/compatibility-checklist.md:31`, `tests/fixtures/contract/README.md:17`. The workspace version here is 0.7.0 (`Cargo.toml:13`), so a dev build passes a 0.7.0 floor.
- `taskfile.yml:120-127` (`test:contract`) always sets `OCX_TEST_VERSIONS` (`${OCX_TEST_VERSIONS:-$pin}` turns an empty value into the pin) and `OCX_INSTALL_VERSION`. `tests/conftest.py:29-60` then makes `ocx_exe` call `bootstrap.ensure(version=pin)`, a download of a 0.7.0 release that does not exist before the tag. The design's `OCX_SDK_EXE=<build> task test:contract` therefore does not test the built binary today. `OCX_SDK_EXE` only takes effect when `OCX_TEST_VERSIONS` is empty (`tests/conftest.py:38`, empty means "discovered").

Test tiers and commands (all through `ocx exec -g test --`, per `AGENTS.md`)
- Unit, with 100 percent branch coverage (`pyproject.toml:97`): `task test`, or `uv run --extra dev pytest tests/unit`. Its `testpaths` also run the plain doc fences in `docs` and `README.md` (`pyproject.toml:84`).
- Contract, against a binary: `task test:contract` (`OCX_SDK_CONTRACT=1`, `tests/contract/`, and the `python-contract` doc fences). Several rows call `bootstrap.ensure(version=TESTED_OCX_VERSION)` and fail before the tag (`tests/contract/test_bootstrap_contract.py`).
- Acceptance, against a compose stack: `task test:acceptance`. `tests/acceptance/test_schema_drift.py:33-34` compares the vendored schema with the published `https://ocx.sh/schemas/reports/v1.json` (nightly canary, `OCX_TEST_VERSIONS=latest`). Before the tag the published copy differs from the vendored one.
- Whole gate: `task verify`. CI: `verify-basic.yml` and `verify-deep.yml` (both template-owned).

Repository conventions
- `AGENTS.md` (also `CLAUDE.md`) governs; `.agents/memory/hex.md` exists and carries no federation entry. Conventional Commits with a scope, squash merged with a pull request number: for example `fix(ci): pin the contract tier's bootstrap to the tested ocx (#38)`. A break is marked `!` and renders **BREAKING** (`cliff.toml:29`; the 0.2.0 section of `CHANGELOG.md` shows it). `CHANGELOG.md` is generated by git-cliff and never edited. No `Co-Authored-By`. Stability text: "Pre-1.0. Breaking changes ship without migration shims" (`AGENTS.md`), so a renamed parameter or removed class needs no alias.
- Worktrees go under `.agents/worktrees/` (ignored, `.gitignore:45`; the directory does not exist yet). The checkout is clean on `main`; no local branch other than `main`.

Federation entries in the parent hex memory (`.agents/memory/hex.md`, Pointers, lines 43-44), quoted so a third can follow their shape
- "`rules_ocx` -> `<parent dir>/rules_ocx` (trunk `main`; remote ocx-sh/rules_ocx). Grant for `plan_vendor_exec_alignment.md` (goal ...): one branch, `hex/bazel-rbe-rules-ocx`, checked out in the worktree `.agents/worktrees/hex-bazel-rbe-rules-ocx` there; the rules_ocx pipelines of one wave are file-disjoint and share that worktree, workers make no git write there, and the meta-orchestrator commits and pushes (recorded decision; plan DP-43; re-pointed 2026-12-01)."
- "`ocx-mirror` -> `<parent dir>/ocx-mirror` (trunk `main`; remote ocx-sh/ocx-mirror). Added 2026-12-03 for `plan_exec_child_env_removals.md` (its open question 3; the owner started `/hex-execute` on the plan with that recommendation standing). Normal satellite worktrees."
- The existing lines write the absolute host path of the checkout; the third entry does the same: key `ocx-sdk-python`, trunk `main`, remote ocx-sh/ocx-sdk-python, grant source `adr_interface_freeze.md` ruling 22 (2026-12-12, consumer grants incl. ocx-sdk-python), "normal satellite worktrees", branch `hex/interface-freeze-0.7`.

What the series changed that the SDK reads (measured with a throwaway script that replays `tests/unit/test_wire_contract.py` against the head golden: it reads every `_need`/`.get` key of every struct from the SDK source and checks it against the golden)
- Against the vendored fixture the script reproduces the suite's own waivers exactly (three `lossy`/`unsafe` waivers, nothing else), so it is a faithful replay. Against the head golden, 38 of the 61 mapped structs disagree (phantom, unsafe or lossy keys) and 5 mapped definitions no longer exist: `BlobSummary`, `ListingSummary`, `Inner` (PackageDescription), `SweepReport`, `SweptTagReport`.
- Every root is now `{schema_version, ...fields}` flat, with a per-root `const` (for example `InstallsRoot` is 2, `SignatureReportRoot` is 3). The `data` envelope that `_envelope` unwraps (`_results.py:295-316`; callers at 1645, 1733, 1817, 1913, 2201) is already absent from sign, attest, verify, sbom and sweeps at v0.6.8 and at the head; `crates/ocx_cli/src/api/data/signature.rs` asserts `data` never appears. The SDK's 0.6.2 parser for those five reads a shape that no longer exists.
- Map or bare-array roots became `{schema_version, items}`: `Installs`, `Paths`, `WarmedPaths` (also `advisories`), `LocatedPaths`, `Removed`, `Clean`, `PullDryRun`, `PackageDescriptions`, `LockReport`, `EnvVars` (`entries` became `items`), `PackageCascadeCheck` (`reports` became `items`), `PackageCascadeRepair`. Parsers at `_results.py:2972-3040` (`parse_which`, `parse_description_pull`, `parse_package_pull`, `parse_removals`, `parse_clean`, `parse_pull_dry_run`, `parse_tool_rows`) read the old map or array shapes.
- Identity triple `identifier`, `pinned_identifier`, `digest` replaces `package`, `pinned`, `pinned_digest`, `subject_digest`; `path` is optional on `InstallEntry`, `DryRunEntry` and `RemovedEntry`.
- Field renames the SDK reads (from `research_interface_freeze_renames.md`, confirmed by the replay): `About.home` -> `ocx_home`, `About.registry` -> `default_registry`, `ConfigUpdateData.pinned` -> `pinned_version`, `.policy` -> `refresh`, `paused_until` -> `pause_ends_at`, `CopyReport.blobs/referrers_copied/sidecars_copied/cascade_tags_written/description` -> `blob_counts/copied_referrer_count/copied_sidecar_count/rolling_tags_written/description_status`, `PushReport.layers/cascade_tags_written/manifest_digest` -> `layer_counts/rolling_tags_written/digest`, `CascadeReport.aliases/logical` -> `rolling_tags/logical_identifier`, `SlotRow.source` -> `source_version`, `SignatureLegReport.format/error` -> `signature_format/message`, `SignatureEntry.rekor_log_index` -> `transparency_log_index`, `RefusedEntry.reason/reason_kind` -> `message/detail`, `SbomListingReport.entries/summary` -> `attestations/candidate_counts`, `LockEntry.binding` -> `name`, `ToolStatus.platforms` and `LockEntry.platforms` -> `platform_digests`, `LockStatus.error` -> `message`, `CapabilityCheckEntry.detail` -> `message`, `CopiedPlatformRow.disposition` -> `status`, `CleanEntry.dry_run` -> `status`, `EnvEntry.type` -> `kind`, `IntegrationAttribution.namespace` -> `integration_key`, `RepairOutcome.outcome` -> `result`, `AnnounceReport.desc_status` -> `description_status`, `AttestationReport.bundle_digest` -> `payload_digest`.
- The command `update` now returns a report (`UpdateReport`: `changes`, `unchanged`, `metadata_changed`), not lock rows (`cli.json`: `update` -> `UpdateReport`, `VerboseUpdateReport`). The SDK parses it as rows (`_client.py:1080`, `_results.py:3031`). `lock` and `add`/`remove` return `LockReport` (`items`).
- Exit codes (`crates/ocx_exit/src/exit_code.rs:55-89`): 82 is now `Unsupported` (was DirtyRcBlock); 83 to 87 are retired forever; 81 now also covers a managed profile block with user edits; 88 is `PendingWork`, a `--check` verdict that is never an error. SDK `ExitCode` has 82 `DIRTY_RC_BLOCK` and 83 to 86 (`src/ocx_sdk/_errors.py:28-52`), classes at `_errors.py:187-300`, map at `_errors.py:372-391`, exports at `__init__.py:54-72` and `:222-302`.
- `--check` at the head (`lock.rs`, `update.rs`, `config_update.rs`, `self_group/update.rs`): drift exits 88. `lock --check` drift writes no stdout; `update`, `upgrade`, `config update`, `config upgrade`, `self update` print their report and exit 88 (output kind `report_then_fail`). The SDK documents drift as `DataError` 65 (`_client.py:1022-1024`, `:1059-1061`) and reads a `config update --check` as exit 0 with status `checked` (`_client.py:3418-3452`; the status is now `would_update`). `package cascade check` still exits 65.
- Error document is version 2 (`errors.json`: `schema_version` const 2, `$id` `errors/v2.json`) and `error.retryable` is required, true only for `temp_fail`. `ErrorEnvelope` (`_results.py:328-377`) knows neither; its docstring says "`1` for every 0.6 binary". `OcxProcessError.retryable` (`_errors.py:159`) already means exit 75 and needs no change. `ErrorDetail` has 586 slugs and is marked `x-extensible-enum`; `ErrorCategory` has 11 kinds.
- `login --verify` is renamed `--probe`; the head lists `--probe` and `--no-probe` visible and `--verify`/`--no-verify` hidden aliases that warn (`cli.json`). The SDK emits `--no-verify` (`_client.py:476`) from `login(verify=True)` (`_client.py:442`). The other `--verify` uses (`package pull`, `install`, `_client.py:1528`, `:2022`, `:2940`) are signature verification and are not renamed.
- Removed env spelling: `OCX_NO_COMPLETIONS` is removed (`cli.json` `removed`; head has `OCX_NO_COMPLETION`). The SDK drops it from every spawn (`_env.py:53-60`, docstring `:67`, `docs/reference/environment.md:26`, `tests/unit/test_env.py:120`). `OCX_LOG`, `run`, `describe`, `info` and `OCX_TELEMETRY` do not occur in `src`; the SDK passes `--log-level` (`_client.py:695`), and only reserves `run` as a hint text (`_client.py:135-150`, accurate: `ocx run` is gone). The values the SDK writes (`OCX_NO_UPDATE_CHECK`, `OCX_NO_CONSENT`, `OCX_NO_CONFIG_REFRESH` as 0 or 1) are valid booleans for variables that exit 78 on a bad value (`crates/ocx_env/src/boolean.rs`).
- `tests/fixtures/cli/` (70 files: 0.5.8 help captures and JSON captures plus `author_flow.sh`) is read by no test; only a docstring points at it (`tests/unit/test_results.py:13`). The fixtures the parsers actually read are `tests/fixtures/results/*.json` (48 files) and `tests/fixtures/results/partial/*.json` (4 files, including `error_envelope.json`).

### Step 1 (plan id SDK.1): Vendor the series reports schema and make every parser follow it
- Repository: ocx-sdk-python
- Files: `tests/fixtures/contract/reports.v1.json`, `tests/fixtures/contract/README.md`, `tests/unit/test_wire_contract.py`, `src/ocx_sdk/_results.py`, `src/ocx_sdk/_client.py` (parse call sites only), `src/ocx_sdk/__init__.py` (new result export), `tests/unit/test_results.py`, `tests/fixtures/results/**`, `docs/` pages that name a renamed key or shape (grep `docs` for the keys of the Facts list), `docs/reference/compatibility-checklist.md`.
- Red first: `tests/unit/test_wire_contract.py` after copying the head golden over the fixture: `test_no_parser_reads_a_key_ocx_never_publishes[AboutInfo]` fails on `assert reads - published - waived == set()` with `{'home', 'registry'}`; 38 of 61 mapped structs fail one of the three per-struct tests, and `_published` raises `KeyError` for the five removed definitions. Red because the parsers still read the 0.6.2 names. A second red test is new: `test_every_root_schema_version_is_pinned`, which reads each root's `schema_version.const` from the fixture and asserts the parser table has the same number; it fails with a missing table. A third, in `test_results.py`: a payload `{"schema_version": 99, ...}` for any root raises `ValueError` naming the command and the expected set; it fails today because no parser reads `schema_version`.
- Change:
  1. Copy the head golden over `tests/fixtures/contract/reports.v1.json` unedited; rewrite the provenance paragraph in the README (source commit of the ocx branch, the 0.7.0 release content, and that the published URL still serves the previous copy until the tag).
  2. In `_results.py` add one root-decode helper beside `_object` (`:185`) that reads `schema_version`, checks it against a module table `root name -> expected version`, and raises `ValueError` in the shape the design fixes: tool, command, version printed, set read, and "install the ocx version pinned in the SDK (`TESTED_OCX_VERSION`), or upgrade ocx-sdk". Route the 25 `_object(raw, ...)` root sites and the `_array` sites (`:194`, `:3013-3039`) through it; the five `_envelope` callers (`:1645`, `:1733`, `:1817`, `:1913`, `:2201`) read the flat root, so delete `_envelope` (`:295`). Keep the error envelope helpers (`_is_envelope`, `:319`) as they are.
  3. The wheel packages `src/ocx_sdk` only (`pyproject.toml:47`), so the runtime cannot read the fixture. The table is a literal in `_results.py`; the new unit test derives the expected table from the fixture and asserts equality, which is what removes a hand-kept second source: a root whose version moves makes the test red.
  4. Update every struct in the Facts rename list and the identity triple; map `items` roots to tuples (`parse_which`, `parse_package_pull`, `parse_description_pull`, `parse_removals`, `parse_clean`, `parse_pull_dry_run`, `parse_tool_rows` now read `items`, and the map-shaped results become row sequences or are re-keyed by `identifier`; keep the public return type where it survives, otherwise change it: no shim).
  5. Add `UpdateReport` (`changes`, `unchanged`, `metadata_changed`) and make `Project.update` return it (`_client.py:1044-1080`); `Project.lock` keeps returning rows from `LockReport.items`; `_rows_or_none` (`_client.py:3725`) goes with the empty-body rule that step 2 settles.
  6. Re-point `_DEFS` in `test_wire_contract.py` (`:49-134`) at the head definition names (`PackageDescription`, the sweep types, and the `*Root` definitions where a struct reads the root); drop waivers that no longer apply (`test_every_waiver_names_a_real_disagreement`).
  7. Rewrite `tests/fixtures/results/*.json` to the head shapes (hand edits in the shape of the golden, or captures from the locally built binary); keep `tests/fixtures/cli/` as it is (provenance only).
- Test: `ocx exec -g test -- uv run --extra dev pytest tests/unit/test_wire_contract.py tests/unit/test_results.py -q`
- Commit subject: `feat(results)!: read the ocx 0.7.0 report shapes and refuse a root of another schema_version`

### Step 2 (plan id SDK.2): Follow the 0.7.0 exit codes, error document, `--check` verdict, login argv and floors
- Repository: ocx-sdk-python
- Files: `src/ocx_sdk/_errors.py`, `src/ocx_sdk/_types.py`, `src/ocx_sdk/_client.py`, `src/ocx_sdk/_results.py` (`ErrorEnvelope`, `tolerated_report`), `src/ocx_sdk/_env.py`, `src/ocx_sdk/__init__.py`, `tests/unit/test_errors.py`, `test_types.py`, `test_client.py`, `test_env.py`, `test_public_surface.py`, `test_results.py`, `tests/fixtures/results/partial/error_envelope*.json`, `docs/reference/environment.md`, `docs/reference/command-map.md`, `docs/guide/concepts/errors-and-security.md`, `docs/guide/reproducible-ci.md`, `docs/guide/bootstrap.md`, `docs/guide/hermetic-ci.md`, `docs/guide/quickstart.md`, `docs/guide/vendoring.md`.
- Red first: `tests/unit/test_types.py:398-399` asserts both floors equal `0.6.2`; edit it to `0.7.0` and it fails on the constants. `tests/unit/test_errors.py:125` (`test_exit_code_has_no_members_beyond_the_documented_table`) and `:149` fail once the table lists 82 `Unsupported`, 88 `PendingWork` and no 83 to 86. `tests/unit/test_client.py:683` (`login(..., verify=False)`) asserts `--no-verify` in argv; changed to `--no-probe` it fails. `error_envelope.json` with `schema_version` 2 and `retryable` fails `ErrorEnvelope.from_dict` on the missing field.
- Change:
  1. `_types.py:30,33` to `"0.7.0"`; update the version prose listed in the Facts (`reproducible-ci.md:24`, checklist, README of the fixture).
  2. `ExitCode`: remove `DIRTY_RC_BLOCK` and 83 to 86; add `UNSUPPORTED = 82` and `PENDING_WORK = 88`. Replace the five dead exception classes with `UnsupportedError` (82) and `PendingWorkError` (88); a dirty managed profile block is now `PolicyBlockedError` (81), so move its `force=True` hint there. Update `_EXIT_CODE_ERRORS`, `__init__.py` exports and `test_public_surface.py`. The retired numbers must not come back as members.
  3. `ErrorEnvelope`: require `retryable: bool`, accept `schema_version` 2 only, update the docstring ("`2` for every 0.7 binary"); `detail` stays an open `str` (see open questions).
  4. `--check`: `Project.lock(check_only=True)` raises `PendingWorkError` on drift (exit 88, empty stdout) and returns `None` on 0; `Project.update(check_only=True)` and `Config.update(check_only=True)` tolerate exit 88 through `ok_codes=(0, 88)` plus `tolerated_report` and return the report; fix the docstrings that say `DataError` (`_client.py:1022-1024`, `:1059-1061`) and `status` `checked` (`:3418-3452`, `_results.py:2908`). `lock --check` no longer needs an empty-body special case beyond the exit code.
  5. `login`: emit `--no-probe`; rename the parameter `verify` to `probe` (pre-1.0, no shim) with the docstring at `_client.py:462`.
  6. `_env.py:53-60`: replace `OCX_NO_COMPLETIONS` with `OCX_NO_COMPLETION` in the neutralized keys, test and `docs/reference/environment.md:26`.
- Test: `ocx exec -g test -- uv run --extra dev pytest tests/unit/test_errors.py tests/unit/test_types.py tests/unit/test_client.py tests/unit/test_env.py tests/unit/test_public_surface.py tests/unit/test_results.py -q`
- Commit subject: `feat(errors)!: map the ocx 0.7.0 exit codes, read error.retryable and raise the floor to 0.7.0`

### Step 3 (plan id SDK.3): Prove the contract tier against the locally built binary
- Repository: ocx-sdk-python
- Files: `tests/contract/test_exit_codes_contract.py`, `tests/contract/test_surface_contract.py`, `tests/contract/test_bootstrap_contract.py` (only to mark the rows that need a published release), `tests/acceptance/**` (only where a row names a renamed key or code), `taskfile.yml`, `docs/**` fences that run under `python-contract`, `docs/reference/compatibility-checklist.md`.
- Red first: with steps 1 and 2 applied, run the contract tier against the build: `OCX_SDK_CONTRACT=1 OCX_SDK_EXE=<target/debug/ocx of the ocx worktree> OCX_TEST_VERSIONS= uv run --extra dev pytest tests/contract -k "not bootstrap" -q`. Row `85-unsupported-key-backend` (`test_exit_codes_contract.py:114`) fails at import (member gone) and, once rewritten, must expect 82. `test_version_matches_the_tested_pin` (`test_surface_contract.py:94`) fails unless the build reports `0.7.0` (not established what a dev build prints; see Risks). Red also proves the harness runs: today `task test:contract` never uses `OCX_SDK_EXE`.
- Change:
  1. `taskfile.yml:127`: use `${OCX_TEST_VERSIONS-$pin}` (no colon) so an explicitly empty value selects the discovered binary, and skip the `OCX_INSTALL_VERSION` pin when `OCX_SDK_EXE` is set. This makes the design's verification command real: `OCX_SDK_EXE=<build> OCX_TEST_VERSIONS= task test:contract`.
  2. Rewrite the exit-code rows: 85 becomes 82 (`UnsupportedError`); add a row for `lock --check` on a stale lock expecting 88 and empty stdout; keep the 65 rows (`inspect` on a stale lock still exits 65 at the head; `test/tests/test_inspect.py:314`).
  3. Walk the typed-call smoke rows (`test_surface_contract.py:108-260`) against the build and fix whatever the new shapes break; mark the rows that call `bootstrap.ensure` for a published version so the tier is not red before the tag (they run in CI after the tag).
  4. Refresh the checklist rows (`compatibility-checklist.md:20-31`): new schema row, the 88 row, `retryable` row, re-verified-against line.
- Test: `OCX_SDK_CONTRACT=1 OCX_SDK_EXE=<target/debug/ocx of the ocx worktree> OCX_TEST_VERSIONS= ocx exec -g test -- uv run --extra dev pytest tests/contract -k "not bootstrap" -q`
- Commit subject: `test(contract): drive the contract tier with a local ocx build and pin exit 88`

### Already done in earlier phases
- The ocx side of every change above: goldens, exit codes, `error.retryable`, the `--probe` spelling and the `removed` spelling table landed in phases 0 to 4 (`crates/ocx_schema/tests/golden/{reports,errors,cli}.json`, `crates/ocx_exit/src/exit_code.rs:81`). Nothing in the consumer was done: the clone is at origin/main with no branch, so every step is new.
- `OcxProcessError.retryable` (`_errors.py:159`) already equals "exit 75", which is what `error.retryable` means (`adr_interface_freeze.md:197`); no change.

### Outside the file set
- `.agents/memory/hex.md` of this repository: the third Federation bullet for `ocx-sdk-python`. A shared hub file; WC-SMALL needs bullets for setup-ocx, www-setup and ocx-mirror-sdk in the same list. Propose one owner (the integration step) writes all four at once; WC-SDK supplies its line (Facts, last Federation bullet). Without the entry a hex worker has no declared satellite path.
- `tests/fixtures/cli/**` (list asked for it): needs no change. Optional provenance recapture only.
- `src/ocx_sdk/_bootstrap.py`, `_config.py`, `_process.py`, `_retry.py`, `_dist.py`, `_envmodel.py`: no key, code or command of the series appears there; no change expected.
- `agent-config/architecture.md` and `.opencode/rules/architecture.md` mention 0.6.2 in prose (lines 27 and 24); template or tooling copies, not part of this package. `CHANGELOG.md`: never edited.
- No other phase 5 package edits this repository. Generated or hub files in this repository altered by this package: none.

### Owner actions
- Push the SDK branch `hex/interface-freeze-0.7` from the satellite worktree and open its pull request after review.
- Merge the SDK pull request only after the ocx 0.7.0 tag exists; its contract job downloads that release.
- Run `task release:prepare` in the SDK, review, tag and push to release the next SDK version after the ocx tag (this plan changes no version, tag or PyPI state).
- Confirm the issue the design cites for the SDK upgrade is the one to close (the design text names it; it was not checked).

### Risks
- Not established: what `ocx version` prints for the local dev build (`test_version_matches_the_tested_pin`, `_client.py:845-857` compares the dotted head only, so a `0.7.0-...` tail passes the gate but could fail the equality row).
- Not established: whether `docs/` code fences that call `bootstrap.ensure()` in the unit tier (plain fences) or the contract tier pass offline; they pin `OCX_INSTALL_VERSION` to the tested version, a download of an unpublished release. The worker finds them by running the docs path of pytest.
- No SDK run was made here. The replay script reproduces `test_wire_contract.py` only; it does not run any other test, so the count of red tests in `test_results.py` (110 tests, a 2715-line file) and the 100 percent coverage gate (`pyproject.toml:97`) are unmeasured. Every new branch (88 tolerance, version refusal, retired codes) needs a test or the gate fails.
- The nightly canary (`test_schema_drift.py`) compares the vendored schema with the published URL and stays red until the 0.7.0 schemas are published; not a defect of this package.
- The CI of the SDK pull request cannot be green before the tag: `test:contract` bootstraps 0.7.0. The gate text of phase 5 asks for the contract tests passing against a build; that is the local run of step 3, not CI.
- The renamed `verify` parameter on `login`, the removed exit classes and the changed return types are public SDK API breaks. Pre-1.0 policy allows it; the release is `feat!`.
- The design asked for a "slug enum". The SDK holds no slug list today and `error.detail` is an extensible enumeration; see open questions.

### Open questions
- Should the SDK ship a closed enum of the 586 `error.detail` slugs? `AGENTS.md` of the SDK does not ask for it and the golden marks the set `x-extensible-enum` (an unknown slug must not fail a parse). The brief assumes no enum (detail stays `str | None`, and the 0.7.0 slugs get documented in the docs only). A different answer adds a generated-constants file and a test that diffs it against `errors.json`; no input decides it.

## WC-RULES: rules_ocx reads the 0.7.0 reports, treats exit 88 as pending work, and pins 0.7.0

Scope in one line: steps 1 and 2 can be written and unit-proven now. Step 3 (pin, floor, dist snapshot) cannot be done or proven before the 0.7.0 tag. The branch is never mergeable before the tag.

### Facts

Consumer state (repository rules_ocx, read at origin/main 9648f93, never from the working tree):
- The pin is `DEFAULT_OCX_VERSION = "0.6.6"` at ocx/private/versions.bzl:15. The floor is `MIN_OCX_VERSION = "0.6.1"` at versions.bzl:18. `ocx.download(version=)` defaults to the pin at ocx/extensions.bzl:214. A second pin, `version: "0.6.6"` for setup-ocx, is at .github/workflows/release.yml:24. `scripts/bump_ocx.py` moves all three together; `PIN_RE` is at bump_ocx.py:55.
- `dist/dist.json` holds 288 stable rows (schema 1, keys `schema`, `latest`, `latest_next`, `releases`). Its newest version is 0.6.6. `bump_ocx.py` refuses any non-stable row (bump_ocx.py:174-199) and any URL off github.com/ocx-sh/ocx/releases/download (bump_ocx.py:48-53), so it cannot produce a 0.7.0 snapshot before the tag.
- `.github/workflows/update-dist.yml` (cron Monday 04:17, plus `repository_dispatch` type `ocx-released`) runs `bump_ocx.py` and opens a PR on branch `chore/update-dist`. After the tag it will open a pin-to-0.7.0 PR with the old readers. That PR is red or green by chance; the readers and the pin must land together.
- A local branch for this work does not exist. rules_ocx has only `hex/bazel-rbe-rules-ocx` (other work) and a worktree for it under .agents/worktrees/.
- Commit convention: Conventional Commits with a PR number suffix, for example `fix: package roots resolve with ocx 0.6.6 (#33)` and `chore(dist): refresh dist.json and bump the ocx pin (#34)` (git log at origin/main). CHANGELOG.md is generated by cliff.toml; do not edit it.

Readers of what 0.7.0 changed (all in rules_ocx, anchors at origin/main):
- `env_entries` (ocx/private/repo_utils.bzl:873-895) reads `items`, falls back to `entries`, and maps row `kind` to `type`. 0.7.0 still emits `items` and `kind` (EnvEntry required key/value/kind, reports.json) and adds `schema_version: 2` (measured: `ocx --format json env --pinned` on an empty project printed `{"schema_version": 2, "items": [], "binaries": [], ...}`). The `entries`/`type` fallback is dead code once the floor is 0.7.0. Callers: project.bzl:237, package.bzl:251.
- `package_report` (repo_utils.bzl:897-921) reads a `{ref: row}` map under `packages` or `paths`, or a bare map. In 0.7.0 `Installs` and `LocatedPaths` are `items` arrays of rows with `identifier`, `pinned_identifier`, `digest` (`InstallsRoot`, `LocatedPathsRoot`, schema_version const 2 in crates/ocx_schema/tests/golden/reports.json). The old shape fails its own guard ("reported neither a `paths` map ..."). Callers: package.bzl:197 (`...values()[0]["identifier"]`) and package.bzl:215 (`...values()[0]`). Row `path` and `kind` keep their names (LocatedPath).
- The install resolved-digest hint (package.bzl:197-206) prints `identifier`. In 0.7.0 `identifier` is the package as the caller addressed it, and the digest-pinned form is `pinned_identifier` (research_interface_freeze_renames.md, section rules_ocx). The hint says "copy the digest into pins", so it must print `pinned_identifier`.
- `closure_packages` (repo_utils.bzl:925-1000) reads `packages[].identifier` and `closure.surface.interface.{binaries,entrypoints,binaries_complete}`. All of these are unchanged in 0.7.0 (`PackageInspect.identifier` required; `SurfaceOut` required keys unchanged). Only the root gains `schema_version: 2` (`InspectReportRoot` const 2). No reader change is needed beyond the new version check.
- `lock --check` hint (project.bzl:184): `65: "run 'ocx lock' next to ..."`. In 0.7.0 a stale lock under `--check` exits 88 (measured: `ocx lock --check` on a changed ocx.toml printed "ocx.lock would change ... run `ocx lock` to apply", exit 88; test/tests/test_lock.py:1060-1120 pin 88; a missing lock is still 78, test_lock.py:1144). A stale lock on `pull` still exits 65 (conformance case captured_error_lock_stale, exit_code 65). The hint is therefore dead at 65 and missing at 88.
- `SYSEXIT_HINTS` (repo_utils.bzl:156-232) has no 88 row, so a pending `--check` falls through to a hintless failure. `_RETRYABLE = [69, 74, 75]` (repo_utils.bzl:245) must not grow. ExitCode::PendingWork = 88 is at crates/ocx_exit/src/exit_code.rs:81.
- The 65 row text (repo_utils.bzl:170-174) names "a lockfile out of date with ocx.toml ('ocx lock', then commit)". Still true for commands other than `--check`, but rules_ocx runs `lock --check` first, so the clause now misleads on the one path rules_ocx takes. Narrow it to say only what other 65 causes remain (malformed reference, refused layer, stale patch snapshot, CA file).
- Phase 0-4 spellings not used by rules_ocx (grep at origin/main over ocx/, scripts/, e2e/, examples/, taskfile.yml, README.md, AGENTS.md): `OCX_LOG`, `OCX_NO_COMPLETIONS`, `ocx run` (only a comment at project.bzl:77), `ocx vendor`, vendor-manifest keys such as `link_mode`, `--no-verify` (named only in comments; OCX_NO_VERIFY is the real route). No change needed.
- `OCX_*` values the repository rules pin (repo_utils.bzl:OCX_ENV_CLASSES, pinned rows "0", "1", ""): measured with the local build, a version call under `OCX_PROJECT=`, `OCX_GLOBAL=0`, `OCX_QUIET=0`, `OCX_NO_PROJECT=1`, `OCX_NO_CONFIG_REFRESH=1`, `OCX_NO_CONSENT=1`, `OCX_TOOLCHAIN_DIR=`, `OCX_NO_VERIFY=0`, `OCX_ALLOW_YANKED=0` exited 0, and each of `OCX_PROJECT`, `OCX_TOOLCHAIN_DIR`, `OCX_NO_CONSENT`, `OCX_NO_CONFIG_REFRESH` set empty alone also exited 0. Nothing pinned here exits 78 now. Site rows forwarded from the user's environment (`OCX_OFFLINE`, `OCX_JOBS`, ...) are the user's values; not established whether any common user value is now invalid.

How tests run and what a local binary can reach:
- `ocx/tests/BUILD.bazel` registers unit and analysis suites (`launcher_tests`, `manifest_tests`, `package_tests`, `platforms_tests`, `policy_tests`) built from hand JSON strings in `ocx/tests/*.bzl`. They never start ocx, so they cannot go red against a wrong shape on their own: that is why the plan asks for payloads derived from the 0.7.0 schema.
- `ocx_tool_test` (BUILD.bazel:26-31) runs `@ocx_tool//:ocx version` and only checks "digits.digits". `@ocx_tool` is the `ocx_download` repository rule (ocx/private/download.bzl:29-64).
- The only hook for a non-release binary is `OCX_INSTALL_DIST_URL` (download.bzl:36-40) plus `OCX_INSTALL_MIRROR_URL` (manifest.bzl artifact_url). A manifest URL named `<sha256>.json` is verified, any other name is fetched unverified (manifest.bzl manifest_sha256). There is no variable that names a binary path directly. A hand-made manifest with a row `version: "0.7.0"`, the host triple, and a `file://` artifact URL plus its sha256 would make the rule extract a locally built binary. Bazel accepts `file:` URLs in `ctx.download`; not run here, so not established for this repository rule.
- The local build reports `0.7.0` (`ocx version` on the debug binary), so a row version of 0.7.0 matches it. `DEFAULT_OCX_VERSION` must already be 0.7.0 for the rule to ask for that row, so even the pre-tag proof needs step 3's versions.bzl edit, but not its dist.json edit.
- Examples (`examples/project`, `examples/package`, `examples/cross_platform`) run only in the nightly tier against the live ocx.sh registry (taskfile.yml deep:examples). The basic gate is `task ci:test` = `bazelisk test --config=basic //...`.

Verification split:
- Now: steps 1 and 2, proven by the Starlark unit suites. Real-shape proof is available only through the hand manifest above plus an example, run by hand, and has not been run.
- After the tag: step 3 and the full gate (`task ci:lint`, `task ci:test`, then the deep tier). CI of the pull request is the final proof. If the owner does not want a partly proven branch before the tag, WC-RULES is an owner action after the tag instead; steps 1 and 2 are small enough for that (about one hour).

### Step 1 (plan id BZL.1): Read the 0.7.0 report shapes and check schema_version
- Repository: rules_ocx
- Files: ocx/private/repo_utils.bzl, ocx/private/package.bzl, ocx/tests/launcher_test.bzl
- Red first: ocx/tests/launcher_test.bzl, `_package_report_test_impl` and `_env_entries_test_impl`: rewrite the payloads to the 0.7.0 shape before touching the readers: `{"schema_version": 2, "items": [{"identifier": "ocx.sh/a/a:1", "pinned_identifier": "ocx.sh/a/a:1@sha256:<64 hex>", "digest": "sha256:<64 hex>", "path": "/store/aa", "kind": "package"}]}` for which, the same without `path`/`kind` plus `metadata` for install, `{"schema_version": 2, "items": [...], "binaries": [], ...}` for env. Add guard cases `env_wrong_schema_version` (payload `{"schema_version": 1, ...}`, fragment "schema_version") and `package_report_old_map` (the 0.6.6 map shape, fragment "items"). Assert: `package_report(...)[0]["pinned_identifier"]` equals the digest-pinned string. Red today because `package_report` demands a dict under `paths`/`packages`, and accepts any `schema_version`, so the new payload hits "reported neither a `paths` map" and the wrong-version payload does not fail.
- Derive the payloads, do not type them: a one-off script under the scratchpad fills the required properties of `InstallsRoot`, `LocatedPathsRoot`, `EnvVarsRoot` and `InspectReportRoot` from crates/ocx_schema/tests/golden/reports.json, validates each against that schema with `jsonschema`, and prints the Starlark strings. Alternatively capture them from `test/bin/ocx` run against the acceptance registry. Say in the commit body which one was used.
- Change:
  1. repo_utils.bzl, beside `decode_json` (:867): add `REPORT_SCHEMA_VERSION = 2` and `check_schema_version(doc, what, expected)`. It fails with a message naming `what`, the found and the expected version, and the pin to move ("the pinned ocx and rules_ocx disagree on the report version"). A missing key fails too.
  2. `env_entries` (:873): call `check_schema_version`; read only `items`; drop the `entries` fallback; keep `type = r["kind"]` so downstream `e["type"]` readers (repo_utils.bzl:1109 and others) stay as they are. Update the docstring and the guard message (the fragment "neither `items` nor `entries`" in `_GUARD_CASES` becomes "`items`").
  3. `package_report` (:897): replace the map reader with a reader of the `items` array. Return the list of rows, each a dict carrying `field`; fail on a non-list, an empty list, or a row without a string `field`. Drop the bare-map and `packages`/`paths` branches. The `key` argument goes away; keep `what` and `field`. Update the guard fragments at launcher_test.bzl:1216-1217 ("neither a `paths` map").
  4. `closure_packages` (:925): call `check_schema_version` on the decoded root before the `packages` checks. Every `json.encode({"packages": ...})` fixture in launcher_test.bzl (14 occurrences of `"packages":`; `_MALFORMED_CLOSURE_REPORTS` at :1073, `_closure_packages_test_impl` at :1050) needs `"schema_version": 2` added; do it through one helper, not 14 edits.
  5. package.bzl:197: `identifier = package_report(stdout, "ocx package install", "identifier")[0]["pinned_identifier"]`, so the printed hint carries the digest. package.bzl:215: `answer = package_report(stdout, "ocx package which", "path")[0]`.
- Test: `bazelisk test //ocx/tests:launcher_tests`
- Commit subject: `fix: read the ocx 0.7.0 install, which, env and inspect reports and refuse an unexpected schema_version`

### Step 2 (plan id BZL.2): Map exit 88 (pending work) to a hint
- Repository: rules_ocx
- Files: ocx/private/repo_utils.bzl, ocx/private/project.bzl, ocx/tests/launcher_test.bzl
- Red first: ocx/tests/launcher_test.bzl, `_sysexit_hints_test_impl` (:1602): add 88 to `_DOCUMENTED_SYSEXITS` (:1590) and `(88, "ocx lock")` to `_HINT_CAUSES` (:1593); add a new unit test `lock_check_hints_test` asserting that `lock_check_hints("ocx.toml")` has key 88 naming "ocx lock" and has no key 65; add `_GUARD_CASES["retry_88"] = "exit 88"` (a pending verdict is never retried). Red today because `sorted(SYSEXIT_HINTS.keys())` lacks 88 (assert_equals fails), `lock_check_hints` does not exist (load error). `retry_88` is green today (88 is not in `_RETRYABLE`); it is a regression guard, not a red check.
- Change:
  1. repo_utils.bzl: add `88:` to `SYSEXIT_HINTS` (after 85, :229): "pending work: a `--check` found ocx.lock out of date with ocx.toml; run 'ocx lock' and commit the result". Narrow the 65 row (:170-174) to the causes that remain (malformed reference or digest, refused layer, stale patch snapshot, CA file); delete the "lockfile out of date" clause or keep it for commands other than `--check` and say so. Leave `_RETRYABLE` alone.
  2. repo_utils.bzl: add `lock_check_hints(ocx_toml)` returning the `{88: ..., 78: ...}` dict now inline at project.bzl:183-190 (the 78 text moves unchanged; the 65 entry becomes 88). project.bzl:179-191 calls it.
  3. Do not touch the other two 65 closure hints (project.bzl:250, package.bzl:265): `inspect --closure` still exits 65 on a conflict (test/tests/test_package_inspect_closure.py:543).
- Test: `bazelisk test //ocx/tests:launcher_tests`
- Commit subject: `fix: a pending ocx lock --check (exit 88) is reported with the command that clears it`

### Step 3 (plan id owner action after the tag): Pin ocx 0.7.0 and raise the floor (after the tag only)
- Repository: rules_ocx
- Files: ocx/private/versions.bzl, dist/dist.json, .github/workflows/release.yml, ocx/tests/manifest_test.bzl, docs/defs.md, docs/extensions.md, AGENTS.md
- Red first: ocx/tests/manifest_test.bzl:118 asserts `MIN_OCX_VERSION == "0.6.1"`; change it to "0.7.0" first. Red against the old floor. Also `task dist:check` (taskfile.yml:314) goes red once `DEFAULT_OCX_VERSION` is 0.7.0 and the snapshot has no 0.7.0 rows (pinned version must cover 8 targets, bump_ocx.py). Both stay red until the snapshot is refreshed, which is why this step waits for the tag.
- Change:
  1. After the tag exists, on the step 1-2 branch run `python3 scripts/bump_ocx.py` (not `--snapshot-only`). It rewrites dist/dist.json, `DEFAULT_OCX_VERSION` (versions.bzl:15) and the setup-ocx pin (release.yml:24) in lockstep, and refuses a non-stable row. If the bot's `chore/update-dist` PR already exists, rebase this branch on it or close the bot PR in favour of this one; never merge the bot PR alone.
  2. versions.bzl:18: `MIN_OCX_VERSION = "0.7.0"`. Rewrite `MIN_OCX_VERSION_MSG` (:20-26) so it names `items` readers and exit 88 as the reason, not `--pinned` and `OCX_NO_CONSENT`, and names the last rules_ocx release before this one (v0.5.1 is the newest tag) as the last supporting ocx 0.6.x.
  3. manifest_test.bzl:118 and the floor fragments in `_min_version_error_test_impl` (about :112-160): update to 0.7.0; keep the invariant "the shipped pin satisfies the floor" (:160).
  4. Regenerate docs/defs.md:64,76 and docs/extensions.md:47 (they print "Must be 0.6.1 or newer"; the `//docs` freshness diff test fails otherwise). Run the regeneration target the repository documents; not established which target it is.
  5. AGENTS.md: update the CLI contract section (:99-161, "verified against 0.6.2") for `items`/`schema_version: 2`/`pinned_identifier`, the floor line (:15), invariant 2 and the sysexit lines (:161 "65 stale" becomes "88 stale under --check", :163 table gets 88).
- Test: `task ci:lint && bazelisk test --config=basic //ocx/tests:all`
- Commit subject: `feat!: require ocx 0.7.0 and pin it as the default (the report shapes of 0.6.x are no longer read)`

### Already done in earlier phases
- Nothing in this package was done by phases 0 to 4: they changed no rules_ocx file. The 0.7.0 side of each shape is in place and was only read here: crates/ocx_schema/tests/golden/reports.json (`InstallsRoot`, `LocatedPathsRoot`, `EnvVarsRoot`, `InspectReportRoot`, all `schema_version` const 2), `ExitCode::PendingWork = 88` (crates/ocx_exit/src/exit_code.rs:81), and `ocx lock --check` exiting 88 (test/tests/test_lock.py:1060-1120).
- The `items`/`kind` env reader and the schema-version-1 wrapper reader landed in rules_ocx for 0.6.6 (rules_ocx #32, #33). Their legacy branches are what step 1 removes.

### Outside the file set
- ocx/private/project.bzl is on the package list; it changes only in step 2 (the hint call). The package.bzl line 197 and 215 edits are in step 1.
- ocx/tests/policy_test.bzl: no change. It reads `OCX_ENV_CLASSES` only (policy_test.bzl:40) and holds no report shape, version or exit code.
- ocx/tests/manifest_test.bzl, docs/defs.md, docs/extensions.md, AGENTS.md, .github/workflows/release.yml: not on the package list, needed by step 3 (floor assertion, generated stardoc text, contract notes, setup-ocx pin). One owner, this package.
- ocx.lock (`generated_by = "ocx 0.6.5"`) and ocx.toml are the repository's own dev toolchain, not the CLI pin; not touched.
- find_ocx and the other pinned consumers are owner work per the parent plan section 8; no shared file with this package.
- Generated and hub files in the ocx repository: none altered by this package.

### Owner actions
- Cut the 0.7.0 tag and its GitHub release assets; step 3 needs stable rows at setup.ocx.sh/dist.json.
- Push the rules_ocx branch and open the pull request after the tag; merge it only when `verify-basic` is green, and close or rebase the bot PR on `chore/update-dist` so the pin does not land without the readers.
- Decide whether steps 1 and 2 are prepared before the tag (local branch, unit-proven only) or the whole package waits for the tag as an owner action.
- Cut the next rules_ocx release (the floor change is breaking); consumers of ocx 0.6.x stay on the current release.

### Risks
- The unit suites never start ocx. A reader fixed against a wrongly derived payload stays green. The mitigation is deriving payloads from reports.json (or a real capture) and the by-hand example run through the hand-made manifest; neither the manifest run nor any bazel target was executed for this brief.
- Bazel was not run; `file://` artifact URLs in a hand-made `dist.json` are not verified for this rule, and a debug build of 845 MB (target/debug/ocx) is too large for a comfortable fixture; test/bin/ocx is 171 MB.
- The bot PR (`update-dist.yml`, cron plus `ocx-released` dispatch) can bump the pin as soon as the tag publishes; a merge of that PR alone breaks every `ocx.package` and `ocx.project` repository because the old readers fail on the new shapes.
- Not established: which command regenerates docs/*.md, whether the `//docs` freshness test is part of `task ci:test` (taskfile.yml sets `DOCS_EXCLUDE` only for non-9 Bazel), and whether any user-set site variable (`OCX_JOBS`, `OCX_REMOTE`, `OCX_OFFLINE`, ...) now exits 78 for a value rules_ocx documents.
- The `install` row count: `package_report(...)[0]` assumes one requested package, as today (`.values()[0]`). rules_ocx installs one package per call, so no change in behaviour, but a second row is silently ignored.
- Examples run against the live ocx.sh registry; a registry outage reads as a red step 3.

## WC-SMALL: setup-ocx, www-setup and ocx-mirror-sdk: check the local branches of phase 0 against the final surface

### Facts

Surface used as the reference (this repository at e9df72eb3):
- `crates/ocx_schema/tests/golden/cli.json` has the keys `schema_version`, `root`, `env`, `retired`, `removed`. It has no `deprecated` key. `retired` (line 19041) holds `OCX_NO_COMPLETIONS` (19043) and `OCX_LOG` (19049), both `status: removed`. `removed` (19055) holds the command `run` (19058), `package describe`, `package info`, and the flag spellings `-c`, `-l`, `--tags`, `--description`, `--out`, `--package`.
- `crates/ocx_env/src/retired.rs:86-98` is the source of the two retired rows. A set retired name exits 78.
- `crates/ocx_env/src/vars.rs:198`, `:337`, `:354`: `OCX_NO_MODIFY_PATH`, `OCX_NO_COMPLETION` and `OCX_LOG_LEVEL` have `on_invalid = Error` (exit 78 on a bad value). Booleans accept only `1 y yes on true 0 n no off false` in any case (`crates/ocx_env/src/boolean.rs:73-90`). `OCX_HOME`, `OCX_MANAGED_CONFIG`, `OCX_INDEX`, `OCX_EXTRA_CA_CERTS`, `OCX_INSECURE_REGISTRIES` and `OCX_AUTH_{REGISTRY}_USER|TOKEN` are `default` (no exit 78).
- `crates/ocx_cli/src/command/lock.rs:147-153`: `ocx lock --check` exits 88 on a stale lock and 78 on a missing lock.
- `exec` exists as a command since v0.6.4 (`DeprecatedRun` is its alias there), so the `ocx run` to `ocx exec` change works with every ocx 0.6.x these repositories pin (0.5.x has no `exec`).
- `ocx.lock` `lock_version = 3` in all three repositories is still accepted (`crates/ocx_schema/tests/golden/project-lock.json:4`: versions 3 and 4).
- No repository reads a JSON key of an ocx report: `git grep` for `--format json`, `--json`, `jq`, `JSON.parse`, `schema_version` in scripts, workflows, action files and docs found nothing that consumes ocx output (ocx-mirror-sdk `src/ocx_mirror_sdk/http.py:83,147` parse HTTP responses, not ocx).

setup-ocx (origin/main = release v1.4.1):
- Local branch `fix/ocx-log-level`, one commit over origin/main: `fix: export OCX_LOG_LEVEL instead of removed OCX_LOG in debug mode`. It changes `src/setup.ts:49` (`OCX_LOG` to `OCX_LOG_LEVEL`), the bundle `dist/setup/index.js:108315` (hand-edited one line, not rebuilt) and `tests/setup.test.ts:206-210`. Not pushed (`git branch -r --contains` is empty); no pull request exists.
- On origin/main the action exports `OCX_LOG=debug` under step debug: with ocx 0.7.0 that exits 78. The action defaults `version` to the latest release, so every consumer on `setup-ocx@v1` or the v1.4.1 pin breaks under step debug the moment 0.7.0 is latest. A new setup-ocx release is required first.
- Variables the action exports: `OCX_NO_UPDATE_CHECK=1` (`src/setup.ts:46`), `OCX_LOG_LEVEL=debug` (`:49`, a valid choice), `OCX_HOME` (absolute path, `src/project.ts:111`, `src/managed-config.ts:50`, a `default` variable). It reads `OCX_MANAGED_CONFIG` and passes it through. None can exit 78 after the branch.
- Commands the action runs: `ocx --project <file> pull`, `ocx --project <file> env --ci=github`, `ocx config setup [--managed-config ref]` (`src/project.ts:132,144`, `src/managed-config.ts:53`). All exist at head with those flags (`cli.json`: `env --ci` is `github|gitlab`; `--project` is a root flag; `config setup --managed-config`). Workflows only call `ocx version`.
- Remaining stale prose after the branch: `CLAUDE.md:13` and `.serena/memories/tech_stack.md:32` say "no `ocx exec` / `ocx run` wrapper". `ocx run` is a removed spelling; a sweep finds it. No other `OCX_LOG`, `OCX_NO_COMPLETIONS` or removed spelling in the repository (search: `git grep -nE 'OCX_LOG\b|OCX_NO_COMPLETIONS|ocx run|package (describe|info)' fix/ocx-log-level`).
- The existing test (`tests/setup.test.ts:210`) asserts `OCX_LOG_LEVEL` is exported but never that `OCX_LOG` is not.

www-setup (origin/main = release v0.4.0):
- `fix/ocx-exec` (1 commit, 17 files, `fix: call ocx exec instead of the removed ocx run`) and `chore/ocx-0-7-spellings` (1 commit, 18 files, `chore: use the ocx 0.7 command spellings`) both sit directly on origin/main. The chore branch is a strict superset: it adds `.claude/rules/testing-bash.md` (two lines) and the same two `OCX_VERSION` default and comment lines in `tests/ci/install-ocx.sh:23` (0.5.0 to 0.6.5, because 0.5.0 has no `exec`). Neither contains the other as an ancestor; the chore tree equals the fix tree plus those lines.
- `chore/ocx-0-7-spellings` is pushed (same commit on origin) and has open pull request 46. `fix/ocx-exec` is local only and superseded; both merge cleanly into origin/main (`git merge-tree`).
- At the chore branch no `ocx run`, `ocx package info|describe`, `OCX_LOG`, `OCX_NO_COMPLETIONS`, removed flag or `login --verify` remains in scripts, workflows, taskfiles or docs. The only hits are the historical `AUDIT-phase-a.md` (lines 55, 84, 137-143, 193, 206-216, 304-339: a dated audit record that the fix commit left as written), `.claude/rules/docs-quality/checks/fixtures/doc_examples/*.md` (`ocx push`, `ocx login`: invented fixtures for a docs checker, not invocations) and `git rev-parse --verify`.
- `OCX_RUN` in `tests/docker/smoke.sh` and `OCX_COMPLETION` in `tests/docker/activate.sh` are local variables of the test scripts, not ocx variables.
- Variables the installers export to ocx: `OCX_HOME` (`src/install.sh:1007`), `OCX_EXTRA_CA_CERTS` (`src/install.sh:985`, `src/install.elv:519`, `src/install.ps1:873`): both `default`. Every committed value of `OCX_NO_MODIFY_PATH` is `1` (workflows `test-installers.yml:209,244,289,384,548,582`, `tests/docker/Dockerfile.*:40-42`). The installers read `OCX_NO_MODIFY_PATH` themselves and pass `--no-modify-path` to `ocx self setup`; a user value outside the boolean list would exit 78 only if ocx itself read it. No committed value can exit 78.
- Commands used (`ocx self setup` with `--managed-config`, `--no-modify-path`, `--offline`; `ocx exec -g`; `ocx pull`; `ocx lock --check`; `ocx about`; `ocx version`; `ocx env`; `ocx direnv export`) all exist at head.
- One stale statement: `.github/workflows/verify.yml:25` (chore branch) says "ocx lock --check exits 65 on drift, 78 if absent". At head drift exits 88 (see `lock.rs:147-153`). The job at `verify.yml:37` and `taskfile.yml:53` only need a non-zero exit, so behaviour is unchanged; only the comment is wrong.
- All six `ocx-sh/setup-ocx` uses are pinned to the v1.4.1 SHA (`verify.yml:120`, `test-installers.yml:48,88,147,195`, `site.yml:45,66`). Under step debug each exports `OCX_LOG` once 0.7.0 is latest.

ocx-mirror-sdk (origin/main at the commit after the SBOM work):
- `fix/ocx-exec` (1 commit, `ci: run tools through ocx exec, ocx 0.7.0 removes ocx run`) and `chore/ocx-0-7-spellings` (1 commit, `chore(ocx): use ocx exec, the spelling that replaces ocx run in 0.7`) change the same 15 files with the same 38 changed lines; `diff` of the added and removed lines is empty. The chore branch is based four commits behind origin/main; `git merge-tree` of either branch gives the same tree. So the two branches are one change, two copies.
- `chore/ocx-0-7-spellings` is pushed (same commit on origin), open pull request 8. `fix/ocx-exec` is local only and redundant.
- The change covers `.github/workflows/{ci,release,docs}.yml`, `README.md`, `CLAUDE.md`, `docs/`, `.claude/`, `.serena/`. After it no `ocx run`, `OCX_LOG`, `OCX_NO_COMPLETIONS` or removed spelling remains (search: `git grep -nE 'ocx +(-[-a-z]+ +)*run\b|OCX_LOG\b|OCX_NO_COMPLETIONS|package (describe|info)' chore/ocx-0-7-spellings` gives no line).
- No variable is exported by this repository. `OCX_HOME`, `OCX_INSECURE_REGISTRIES`, `OCX_AUTH_*` appear only in `.claude/rules/quality-security.md:69-79` as prose.
- Commands used: `ocx exec`, `ocx env --shell=sh`, `ocx direnv export` (`.envrc:4`). All exist at head. Workflows use `ocx-sh/setup-ocx@v1` (floating), so they pick up the setup-ocx fix as soon as the `v1` tag moves.
- One stale command that predates the series and is not a rename: `docs/getting-started/running-locally.md:12` says `ocx install ocx-mirror`. There is no root `install` command at head (`cli.json`) and none at v0.6.8 (`command.rs` there lists `Package`, `Exec`, `Env` and so on); the verb is `ocx package install`. The identifier to install is not established from any input (the line says "or whichever bootstrap your env uses"). Not changed by this package; see Risks.

### Step 1 (plan id SML.1): Add a regression assertion and drop the removed spelling from the notes in setup-ocx
- Repository: setup-ocx (commit on the existing local branch `fix/ocx-log-level`)
- Files: `tests/setup.test.ts`, `CLAUDE.md`, `.serena/memories/tech_stack.md`
- Red first: `tests/setup.test.ts`, test "exports OCX_LOG_LEVEL=debug when debug mode is enabled": a new assertion `expect(coreMocks.exportVariable).not.toHaveBeenCalledWith("OCX_LOG", expect.anything())`. It is green on the branch, so prove it can go red: with the `src/setup.ts:49` line temporarily set back to `"OCX_LOG"` the test fails on both the old assertion and the new one; restore the line before the commit. The prose check: `git grep -nE 'ocx run' -- CLAUDE.md .serena` prints two lines today (`CLAUDE.md:13`, `.serena/memories/tech_stack.md:32`) and must print none after.
- Change:
  1. `tests/setup.test.ts:210`: add the `not.toHaveBeenCalledWith("OCX_LOG", ...)` line after the existing assertion.
  2. `CLAUDE.md:13`: reword to "no `ocx exec` wrapper".
  3. `.serena/memories/tech_stack.md:32`: same rewording.
  4. Do not rebuild `dist/`; `dist/setup/index.js:108315` already has the new name. Confirm with `git grep -n OCX_LOG fix/ocx-log-level -- dist` that only `OCX_LOG_LEVEL` appears.
- Test: `bun test tests/setup.test.ts`
- Commit subject: `test: assert the debug step never exports the removed OCX_LOG` (setup-ocx writes lower-case Conventional Commits with `fix:`, `test:`, `ci:`, `build:`, `docs:`; `release:` commits are made by its own release flow).

### Step 2 (plan id SML.2): Correct the exit code in the lock gate comment in www-setup
- Repository: www-setup (commit on the existing local branch `chore/ocx-0-7-spellings`, which carries pull request 46)
- Files: `.github/workflows/verify.yml`
- Red first: `git grep -n 'exits 65 on drift' -- .github/workflows/verify.yml` prints line 25 today (the comment names the 0.6 code); it must print nothing after the change.
- Change:
  1. `.github/workflows/verify.yml:25`: write "ocx lock --check exits 88 on drift, 78 if absent".
  2. Leave `AUDIT-phase-a.md` and the docs-checker fixtures as they are (dated record and invented samples). Leave `fix/ocx-exec` unmerged and delete it after the owner merges pull request 46.
- Test: `git grep -n 'exits 65 on drift' -- .github/workflows/verify.yml` (empty) and `ocx exec -- actionlint .github/workflows/verify.yml` using the project toolchain, if `actionlint` is declared in the repository `ocx.toml` (not established; fall back to the grep alone)
- Commit subject: `chore: the lock gate comment names exit 88 for a stale ocx.lock`

(ocx-mirror-sdk gets no step: its two branches carry the whole needed change, and the one stale command found there is not a rename; see Risks.)

### Already done in earlier phases
- setup-ocx: `OCX_LOG` to `OCX_LOG_LEVEL` in the source, the bundle and the test is done on local `fix/ocx-log-level` (`src/setup.ts:49`, `dist/setup/index.js:108315`, `tests/setup.test.ts:206-210`). Only the release and push remain, and they are the owner's.
- www-setup: every `ocx run` to `ocx exec` in `taskfile.yml`, `taskfiles/*.taskfile.yml`, `.github/workflows/{test-installers,verify-distros,verify}.yml`, `ocx.toml`, `tests/ci/*.sh`, `CLAUDE.md`, `.claude/rules/testing-bash.md` is done on `chore/ocx-0-7-spellings` (pushed, pull request 46). `fix/ocx-exec` is a subset.
- ocx-mirror-sdk: every `ocx run` to `ocx exec` in the three workflows, `README.md`, `CLAUDE.md`, `docs/`, `.claude/`, `.serena/` is done on `chore/ocx-0-7-spellings` (pushed, pull request 8). `fix/ocx-exec` is the same change.
- Nothing else in the three repositories names a removed, retired or renamed spelling: checked for `ocx run`, `package describe|info`, `index catalog --tags`, `--description`, `--out`, `--package`, `-c`, `-l`, `login --verify`, `OCX_LOG`, `OCX_NO_COMPLETIONS`.

### Outside the file set
- The package list names no files. All files above live in consumer repositories; none belongs to this repository, and no generated or hub file of this repository changes.
- setup-ocx `dist/` is a build output of `bun scripts/build.ts`. Step 1 does not touch it; a release build in setup-ocx will regenerate it and the owner's release flow owns that.
- The `setup-ocx` pins in www-setup (six SHA pins at v1.4.1) and the floating `@v1` in ocx-mirror-sdk: bumping them to the fixed setup-ocx release belongs to a later change after that release exists. SWEEP, WC-MIR, WC-SDK, WC-RULES, WS7, PERSIST and CARRY own nothing here.

### Owner actions
- Push `fix/ocx-log-level` in setup-ocx and open its pull request; merge it.
- Release a fixed setup-ocx version (and move the `v1` tag) before ocx 0.7.0 becomes the latest release.
- Push the new commit of step 2 to `chore/ocx-0-7-spellings` in www-setup and merge pull request 46; then bump the six `setup-ocx` pins to the fixed release.
- Merge pull request 8 in ocx-mirror-sdk.
- Delete the local `fix/ocx-exec` branches in www-setup and ocx-mirror-sdk once those pull requests are merged (they are copies of the chore branches).
- Decide the correct command in `docs/getting-started/running-locally.md:12` of ocx-mirror-sdk (the line `ocx install ocx-mirror`), or tell the worker the identifier to use.

### Risks
- No dependency on another phase 5 package. It runs before the ocx 0.7.0 release and independent of SWEEP; if SWEEP later scans consumer repositories, `AUDIT-phase-a.md` in www-setup will hit `ocx run` and `OCX_NO_COMPLETIONS` by design.
- Not established: whether setup-ocx CI has a "dist is current" gate. `dist/setup/index.js` was edited by hand on the branch; if a rebuild changes the bundle for other reasons, the release build rewrites it.
- Not established: that `bun test` passes on the branch (no test was run: the task forbids builds and tests).
- Not established: the first line of the setup-ocx release number and whether the `v1` tag is moved by that release flow; it decides when ocx-mirror-sdk's `@v1` workflows stop exporting `OCX_LOG` under step debug.
- www-setup `OCX_NO_MODIFY_PATH` is read by the installers with their own truthy test; whether that test accepts exactly the boolean list of `boolean.rs` was not compared (the installer function `truthy01` could not be extracted in this check). Committed values are all `1`, so nothing in the repository can exit 78 today.
- The two `fix/ocx-exec` branches sit unpushed; if the owner merges them instead of the chore branches, www-setup loses `testing-bash.md` and the `OCX_VERSION` bootstrap default 0.6.5 (0.5.0 has no `exec`, so the distro bootstrap breaks).
- ocx-mirror-sdk `running-locally.md:12` `ocx install ocx-mirror` is wrong at 0.6.8 and at head; no input says which package identifier replaces it, so it is left for the owner.

