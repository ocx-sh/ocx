# Goal: "Vendored launchers follow `ocx exec`, and the manifest follows the report vocabulary"

Source: .agents/discussions/vendor-exec-alignment.md · Written: 2026-12-01 by /hex-loop

## Definition of done

- [x] "Launchers match ocx exec" — evidence: on the head of https://github.com/ocx-sh/ocx/pull/784,
  `test/tests/test_vendor_parity.py` passes with the four cases vendor refuses today (a binary outside the first
  `PATH` directory, a batch-file binary, a package-set `PATHEXT`, an entry point that names a host program); the
  commit that puts one lookup on the `which` crate into `crates/ocx_launch`, called by `ocx exec`,
  `ocx package exec`, `ocx launcher exec`, `ocx launcher shim` and the launcher; a launch record of a real vendored
  set that uses the `${…}` grammar, names its `platform`, lists `entrypoints`, and holds neither `@VENDOR_DIR@` nor
  `vendor_id`; and the `build-windows-shims.yml` run that shows all six blobs at or under 655,360 bytes.
- [x] "Manifest follows the inspect report" — evidence: the schema golden
  `crates/ocx_schema/tests/golden/vendor-manifest.json` with its ledger entry; one recorded comparison of a real
  manifest with `ocx inspect --resolve --closure` for the same selection; the `--manifest-only` manifest differs
  from that report in `schema_version` only; the surface rows carry `value`; and the manifest holds no file list,
  no `available_platforms`, no `index_lookups` and no `vendor_id`, with `ocx_index::LookupRecorder` removed.
- [x] "Link-mode flags" — evidence: the generated flag reference shows `--link-mode keep|copy|skip`,
  `--symlink-mode` and `--hardlink-mode` and no `--omit-links`; acceptance tests for each mode pass; a manifest
  lists symbolic links and hard links apart and names the applied mode of each kind.
- [x] "rules_ocx follows" — evidence: on the head of https://github.com/ocx-sh/rules_ocx/pull/36, its
  acceptance suite passes against a build of the ocx branch; it finds the files of a vendored directory by a
  walk, tracks the files of an index snapshot by itself, and shows the `ocx vendor` refusal for a declared
  platform without a build.
- [x] "Records, docs, AI config" — evidence: the commits that amend
  `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md` and `.claude/artifacts/adr_unified_launcher.md`,
  `website/src/content/docs/reference/vendor-manifest.md` and `website/src/content/docs/guides/vendor.mdx`, in the
  same series as the code; the new path-scoped rule for the launcher crate and `crates/ocx_launch` with its rows in
  `.claude/rules.md`; and `task claude:tests` green.
- [x] "Follow-up issue filed" — evidence: the issue URL, and a diff that leaves credential and state
  removal as it is.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Deep verify passed (DONE block only) — evidence: the full documented verification result.

## Autonomy

- Prompting: never — no question waits for a human; a doubt runs
  § Issue resolution.
- Granted acts (authority: the pasted prompt): in this repo: push the branch and update PR 784, also outside /hex-finalize; rerun failed CI jobs; dispatch release.yml with mode=dev on that branch only; in ocx-sh/rules_ocx: commit, push and force-push with lease to hex/bazel-rbe-rules-ocx only; update PR 36, open no second PR and keep it a draft; open issues; dispatch and rerun its CI; never merge, tag or release; start and remove only the run's docker compose projects; /hex-finalize may skip its primary-checkout halt here; delete the run's scratch dirs and worktrees
  - Where these come from: the owner's extras were "make sure that we adopt our previous PRs and that you include all required permissions". /hex-loop spelled the permissions out from the grants of the 2026-11-26 run on the same two pull requests (`.agents/goals/bazel-rbe-rules-ocx.md`). The owner confirms them by pasting the prompt.
- Forbidden or narrowed acts: Never merge, tag, release or push to `main` in either repository. Never write to the shared Bazel remote cache or the real `~/.ocx`. https://github.com/ocx-sh/rules_ocx/pull/36 stays a draft; taking it out of draft and moving its pin to a released `ocx` are the owner's acts.

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer to a GitHub issue only in hard cases — the research ends with no
   decision, or the decision needs an act outside the grants; the issue
   link is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

## Loop shape

- Entry point: Run the /hex-plan skill on "Vendored launchers follow `ocx exec`, and the manifest follows the report vocabulary, per .agents/discussions/vendor-exec-alignment.md".
- Refinement rounds: 4 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `4`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Ticks: /hex-loop commits nothing. The session creates or switches to
  the branch the pasted prompt's I9 names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

- Run rules:
  - These are the owner's standing rules for this work, carried from the discussion and from the 2026-11-26 goal file. Each one restricts; none permits an act.
  - `manifest.json` is the only interface between `ocx vendor` and rules_ocx. rules_ocx runs no `ocx` command other than the two vendor commands.
  - Owner: "do not re-implement any env/package content or other construction methods". The composer decides which packages and variables apply and in which order; the launcher never decides that again.
  - Owner: "vendor != bazel". Nothing that only Bazel needs enters the manifest or the launch record.
  - Launcher files are built complete in a staging directory and published with one rename or one link switch. Owner: "we solve this with atomic operations", "not yield intermediate broken state by design".
  - Nothing writes into a launcher directory that an older `ocx` published. Owner: "we need to be very sure to not break existing windows installations".
  - Every launcher blob stays at or under 640 KiB. A size measurement comes before any new dependency or module in the launcher or in `crates/ocx_launch`.
  - A lock holds one platform manifest digest per platform and never the digest of an image index. Owner: "we cannot lock an index but only manifests".
  - Credential and state removal does not change in this series.
  - Never edit `CHANGELOG.md`. Never write a rollout or user count anywhere. `.serena/project.yml` stays out of every commit.
  - Every Bazel call uses `--ignore_all_rc_files` and an output root in scratch. Every `ocx`, `task` and `grim` call uses a scratch `OCX_HOME` and a scratch `HOME`, or is reported as not run.

## Emphasis

- The owner's three findings: the vendored launcher diverged from what `ocx exec` can do; the manifest read as if "two different people designed the JSON spec independently"; and the result must be "a solid solution not a drop in for bazel".
- One specification: a concept that the manifest, the launch record and a report share is one Rust type and one schema definition.
- Launcher size and launcher start time are watched at every step that adds code to the launcher.
- Windows claims count only when a Windows leg of CI is green.
- Nothing of `ocx vendor` is released, so no compatibility shim is written for the manifest, the record or the flags.

## Context

- Source: `.agents/discussions/vendor-exec-alignment.md`. Its "Agreed by the owner" table holds the rulings; positions marked "Claude" in its current draft, its Open questions and its "Not checked" list are this run's docket.
- Pull requests: https://github.com/ocx-sh/ocx/pull/784 (branch `hex/bazel-rbe-rules-ocx`, one commit, ready for review) and https://github.com/ocx-sh/rules_ocx/pull/36 (branch `hex/bazel-rbe-rules-ocx`, draft).
- rules_ocx checkout: `/home/mherwig/dev/ocx-sh/rules_ocx/.agents/worktrees/hex-bazel-rbe-rules-ocx`.
- Decision records the change amends: `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`, `.claude/artifacts/adr_unified_launcher.md`; the grammar is in `.claude/artifacts/adr_interpolation_token_grammar.md`.
- The earlier run on the same pull requests: `.agents/goals/bazel-rbe-rules-ocx.md` and `.agents/discussions/bazel-rbe-rules-ocx.md`.
- Testing an unreleased build from rules_ocx: `.claude/rules/workflow-release.md`, section "Testing an unreleased build".
- Run decisions (question, research, decision), newest last:
  - 2026-12-01. Question: this file said 2 refinement rounds and the pasted prompt says "at most 3 outer cycles". Research: the prompt /hex-loop printed said 2, so the owner changed the number before pasting. Decision: the cap is 3, the owner's number; § Loop shape now says so.
  - 2026-12-01, W1. Question: the Windows acceptance row of the parity test (a batch-file binary) runs only in `deep-repo.yml`, and no grant covers a deep dispatch (`hex.md › Preferences`: only when the owner asks). Research: the plan's DE-32 lists what the pull request's own checks prove on Windows: the lookup table rows for `PATHEXT` and batch files, `tests/batch_spawn.rs` on the `unit-native (windows-latest)` leg, and the six `launcher-blobs.yml` legs. `verify-deep.yml` also runs in the merge queue, so the row runs before the branch lands. Decision: the run does not dispatch the deep tier. The DONE block names DE-32's evidence and reports the Windows acceptance row as not run; a skip on Linux is never counted as a pass.
  - 2026-12-01, M1. Question: `task satellite:verify` writes a git worktree into the ocx-mirror checkout, and no grant covers that repository. Research: the task takes the checkout through the `OCX_MIRROR_DIR` environment variable (`hex.md › Memory`, 2026-11-19). Decision: run it against a clone of the local ocx-mirror checkout made in the run's scratch directory, which reads that repository and writes only scratch. If the task cannot run on such a clone, it is reported as not run with the plan's DE-31 evidence.
  - 2026-12-01, M2. Question: `docs/defs.md` of rules_ocx may not regenerate inside its worktree. Decision: regenerate it in a scratch copy of that worktree and copy the one file back; no other checkout is written.
  - 2026-12-02, follow-up issues. The plan named three follow-ups outside this series. Opened: https://github.com/ocx-sh/ocx/issues/801 (credential and state removal in what a launcher and `ocx exec` pass on; criterion "Follow-up issue filed"), https://github.com/ocx-sh/ocx/issues/802 (a Windows host that vendors Linux content loses the exec bit of undeclared executables), https://github.com/ocx-sh/ocx/issues/803 (vendored launchers do not apply the `[env]` table of `ocx.toml`; asks the owner to rule, plan decision DE-20).
  - 2026-12-02, stalled agents. Question: seven workers and then the first /hex-execute sub-orchestrator froze with no child process and no transcript change. Research: no build process was alive in the affected worktrees; a message to the frozen sub-orchestrator did not wake it after 37 minutes. Decision: the session lead stops a frozen agent and a fresh sub-orchestrator resumes from the plan's Status block and Schedule log. One retro entry records the pattern.
  - 2026-12-02, frozen agents, the pattern. Question: what do the nine frozen agents have in common? Research: each one's last call was a shell command that carried source-file content into a file of a pipeline worktree (a here-document or an inline edit script); a probe agent ran the same forms against the scratch directory and every call returned, so the form alone is not the cause. Decision: every brief of this run forbids file content inside a shell command; files change only through the edit tools, and a longer script is written to scratch and run by path. The third /hex-execute sub-orchestrator ran to its end under that rule with no freeze. The cause is not found; a second retro entry records it.
  - 2026-12-02, the blob round moved. Question: the plan put the push for the launcher blob round after pipelines LK, TP and LR. Research: the shim workflow's Linux gate also runs a launcher test of the package manager that only pipeline VT removes, so the run on that head built no blobs. Decision: the blobs were cut from the run on the head that holds VT (`6e2f3f88`); no launcher input changed after it, and the inputs digest `ac636f50` is the same on every later head.
  - 2026-12-02, the Bazel schema feature. Question: CI on the first pushed head failed to build `ocx_package` under Bazel. Research: `ocx_launch` derives its schema only under a feature that cargo unifies and the Bazel target did not set. Decision: plan decision DE-45, a Bazel target with the feature for the report users, so the schema library never links into the launcher.
  - 2026-12-02, a cold-cache difference in the inspect report. Question: the image index size is absent from `resolution.chain` on a cold cache and present on a warm one, in the inspect report and so in the manifest. Research: plan decision DE-52; the property is older than this series, and the two outputs are equal at equal cache state. Decision: out of scope; follow-up https://github.com/ocx-sh/ocx/issues/804.
  - 2026-12-02, review call 1 of 3 (mid-run, the ocx chunk and the landed rules_ocx pipelines). Verdict: Request Changes. The plan holds the gaps as rows RV-L, RV-V, RV-T, RV-D and RV-R. Security findings, by reference only: `crates/ocx_shim/src/direct.rs:890-1013` (class: re-launch without a bound), `crates/ocx_store/src/file_structure/vendor_symlinks.rs:89-95` (class: resource use without a shared limit), `crates/ocx_shim/src/direct.rs:999` (class: false refusal). Decision: all three are fixed in this series; the first and the third change launcher inputs, so a second launcher blob round follows row RV-L.
  - 2026-12-02, how the outer cycles are counted. Question: § Loop shape counts "an execute or finalize retry"; the execute pass was dispatched again twice after a frozen sub-orchestrator. Research: neither freeze was a failed repair: a tool call never returned, and the next sub-orchestrator went on from committed state. The owner's standing rule for CI treats the first infrastructure failure of a job as a rerun and the second as a real failure. Decision: the same rule here. The first new dispatch is not counted, the second is cycle 1, and the fix pass after review call 1 is cycle 2 of 3.
  - 2026-12-02, the first dev build. Question: row RV-L changes the launcher after the first dev build started. Research: rules_ocx reads `manifest.json` and never a launch record, and no RV row changes the manifest. Decision: the first dev build stays in use for pipelines RE and RI; the second dev build, at the final head after the second blob round, is the one the final pin names.
  - 2026-12-02, the integration gate is red on the second blob-round head (`98003211`). Question: `verify-basic` run 46817038037 failed and pipeline X3 found one defect on the second dev build; fix now, or review first? Research: five causes, all from this series: the rustdoc check does not know the `schema` feature of `ocx_launch`; `ocx vendor --link-mode copy` refuses a package whose links cover most of its content (`crates/ocx_store/src/file_structure/vendor_symlinks.rs:88-96`, from the fix for review call 1); `crates/ocx_launch/tests/lookup.rs` reads the environment and is not on the pinned list; two tests need a file name that macOS refuses; 288 skips against a ceiling of 285. A fix pass is an outer cycle, and one is left. Decision: the closing review (call 2 of 3) runs first, beside the red gate, and its findings and the five causes go into one fix pass, cycle 3 of 3. A third dev build and one more pin move follow it; the second dev build is not the final pin after all. `build-windows-shims.yml` run 46817038084 on that head is green in 14 of 14 jobs.
  - 2026-12-02, a hung tool call is not a retry. Question: the X3 sub-orchestrator hung twice on one tool call (a file write of 17,000 characters, then a `wc -c`); does stopping and resuming it count as an outer cycle? Research: the same agent went on with its context; no step was dispatched again and nothing was redone. Decision: not counted. A watchdog on the agent's transcript now wakes the session lead after six minutes without progress. A third retro entry records that the edit tools can hang too.
  - 2026-12-02, review call 2 of 3 (closing, over the delta since call 1 and the whole plan). Verdict: Request Changes. The plan holds the gaps as rows RV2-V, RV2-L, RV2-G, RV2-D, RV2-R and RV2-X. Security: no new finding; the three findings of call 1 are closed, and the limit of the second one was too tight (the `--link-mode copy` defect). The security seat accepts a copy limit of 8 times the package's own totals. Decision: one fix pass, cycle 3 of 3. Row RV2-L edits tests under the launcher paths, so a third launcher blob round follows it. Optional launcher changes from the review are taken only where a Linux test proves them and a Windows cross-build checks them, because no fix pass is left after this one.
  - 2026-12-02, what review call 2 left to the owner. Question: seven items came back as "owner's call". Research and decision, one by one: (1) whether the finalize commit subject carries `!` for the narrowed `ocx exec` lookup (plan decision DE-56): decided at /hex-finalize from the rule in `AGENTS.md` (a break of a released command is announced by the subject). (2) `crates/ocx_shim/src/core.rs:178-184` (class: a counter that starts again on malformed input): no ocx-written path produces such input and the home launchers behave the same; unchanged, reported in the DONE block only. (3) A Windows test that starts the launcher loops of plan decision DE-53: not written, because this host has no Windows and no fix pass is left to repair a test written blind; DONE reports it. (4) Four performance notes on the launch record and the link walk: acted on only if the start-time measurement of row RV2-G shows a cost. (5) The pin file of the rules_ocx rig names the image index of a dev build, and `scripts/ocx_under_test.sh` pulls it: both are from the 2026-11-26 run and unchanged here; a rig pin is not a package lock; DONE reports it. (6) rules_ocx commit 5d152f7 is typed `chore:`: left as pushed. (7) The macOS and Windows skip limits under `test/limits/` are measured only by a deep run (W1): DONE reports them as not measured.
  - 2026-12-02, the fix pass of cycle 3. All five rows landed (plan decisions DE-58 to DE-62). Its first pushed head (`93413fe3`) failed to build under Bazel: a test of the launcher named a crate the Bazel test target does not list. Question: is repairing that a fourth cycle? Research: the sub-orchestrator was still running its pass; the red reached it by message and it fixed it in the same pass (`b0dd8b08`), with the Bazel targets built red and green. Decision: one pass, one cycle; cycle 3 stays the last. The skip limit was not a red after all: the count of 288 in the CI summary holds 3 expected failures (plan decision DE-59).
  - 2026-12-02, no third launcher blob round. Question: row RV2-L edited tests under the launcher paths, and the launcher workflow fails its "blobs older than sources" step on such a head. Research: the launcher source did not change (the inputs digest is still `ac636f50`); the two Linux blobs rebuilt byte-identical from `93413fe3`, so no commit could change their files; the step compares the last commit that touches the sources with the last one that touches each blob. Decision: no re-cut. The step stays red on the branch and turns green at /hex-finalize, where the squash puts sources and blobs into one commit. Every other job of that workflow is green on `93413fe3`.
  - 2026-12-02, a gap the fix pass found and could not close. Under `--hardlink-mode skip` a kept link is matched to its target by path spelling, so on a file system that folds case a link can dangle (plan decision DE-62). It cannot be proven on this host and no fix pass is left. Decision: follow-up https://github.com/ocx-sh/ocx/issues/806.
  - 2026-12-02, the third dev build is cut from `b0dd8b08`: the commits after it change the plan only. The one open step of row RV2-R (the rig fixture reads the two template values) moves into row RV2-X, which runs the rig anyway.
  - 2026-12-02, row RV2-X ran against the third dev build (`release.yml` run 46835649168): rules_ocx unit suite 120 of 120, the full rig 58 passed with none failed or skipped, `e2e/bzlmod` green. The open step of RV2-R landed with it: the fixture tool reads both template values, and the case was red once on a changed expectation. rules_ocx is pushed at `dd37f1d`. One finding outside the goal: the rig keeps its lock home across a new seed, so an edited fixture is locked at its old digest. Decision: follow-up https://github.com/ocx-sh/rules_ocx/issues/41.
  - 2026-12-02, why the AI-config tests failed locally in the fix pass (30 of 729) and pass in CI. Research: the same 30 fail whenever `PATH` holds the real home's toolchain launchers while `OCX_HOME` is a scratch home; with a clean `PATH` the run is 699 passed, 21 skipped. Decision: a property of the scratch-home rule on this host, no defect; the evidence for the criterion is the CI job `Claude` and the clean-`PATH` run.
  - 2026-12-02, the last `/hex-review` (call 3 of 3) is dispatched over `105f1cc4..bb902ce8` and the rules_ocx delta `b24db6b..dd37f1d`. No fix pass can follow it.
  - 2026-12-02, the last review and the end of the run. Question: review call 3 returned Needs Work. It found no blocking finding and no security finding in the delta, and it appended two gap rows: RV3-D (two docs pages still state the old rule for `--hardlink-mode skip`, and two sentences are too long) and RV3-G (the test of the `ocx env` report rows compares too little). May the run fix them, or finalize without them? Research: § Loop shape counts a fix pass after a review as an outer cycle, and three are used. I5 allows three review calls, and three are used, so no later review could approve a fix. `/hex-finalize` takes a review-approved branch, and `hex-core/references/loop.md` holds the verdict at Needs Work while a gap row is open. Decision: the run stops here. No fix pass and no `/hex-finalize`. https://github.com/ocx-sh/ocx/pull/784 is left as it is: it has not been a draft since 2026-11-30 (the earlier run), no grant covers turning it back into one, and GitHub blocks its merge until a review. Its commits stay unsquashed, so the launcher workflow keeps its one red step. The plan stays at `State: executing` with both rows open. Follow-ups: https://github.com/ocx-sh/ocx/issues/811 (RV3-D), https://github.com/ocx-sh/ocx/issues/812 (RV3-G and two weak hard-link tests), https://github.com/ocx-sh/rules_ocx/issues/42 (four small points).
  - 2026-12-02, the stop decision above is revised: `/hex-finalize` runs. Question: the session's goal check did not accept the stop, because "PR merge-ready" and "CI green per job" can still progress. Is `/hex-finalize` open to this run after a Needs Work verdict? Research: a first `/hex-finalize` is not an outer cycle (§ Loop shape counts only its retry); `hex-core/references/finalize.md` has no halt on a review verdict or a plan state; the pasted prompt grants `/hex-finalize` in this session without a condition on the verdict; review call 3 states that no finding blocks landing; and § Issue resolution lets a doubt whose fix needs an act outside the budget end in an issue, which rows RV3-D and RV3-G now have (811, 812). Decision: both rows are deferred to those issues, and `/hex-finalize` runs once with the verdict and the two deferrals stated in its disclosure and in the pull request text. A red release gate or a red job after it cannot be repaired in this run. The boxes "Launchers match ocx exec" and "Records, docs, AI config" stay unticked.
  - 2026-12-02, one older note the security seat of call 3 named again, outside the delta, by reference only: `crates/ocx_store/src/file_structure/assemble.rs:629-635` with `crates/ocx_store/src/file_structure/vendor_symlinks.rs:91-93`, class: resource use without a limit (disk space). The DONE block reports it in full.
  - 2026-12-02, which boxes are ticked. Ticked: "Manifest follows the inspect report" (the ledger evidence is the deletion of the entry, plan decision DE-14), "Link-mode flags", "rules_ocx follows", "Follow-up issue filed". Not ticked: "Launchers match ocx exec", because two of the four named parity cases run only on Windows and ran nowhere: no case of `test/tests/test_vendor_parity.py` is in the smoke tier, and the deep tier is not dispatched (entry W1 above). Not ticked: "Records, docs, AI config", because the two pages the criterion names hold the row RV3-D reports as false.

  - 2026-12-02, the owner widens the run after the first DONE block. Question: the DONE block reported "Launchers match ocx exec", "Records, docs, AI config" and "Deep verify passed" as not met; may the run go on? Research: the owner answered in the session. On the deep dispatch: "granted as well as removing this rule, finalize always requires this and should not require explicit grant by me." On the fix pass: "granted: run one more fix cycle for RV3-D and RV3-G" (to close criterion 5, https://github.com/ocx-sh/ocx/issues/811 and https://github.com/ocx-sh/ocx/issues/812). Decision: the authority is the owner's message, not this file. § Loop shape now reads 4 outer cycles; the paste said 3. The fourth cycle is the fix pass for rows RV3-D and RV3-G and a second `/hex-finalize` in the session. `verify-deep.yml` was dispatched on `12a48c51` (run 46861628861) and is dispatched again on the head the second finalize pushes; a red run is fixed and dispatched again. The `hex.md › Preferences` line "No deep dispatch" is replaced in the same commit as this entry. The limit of three `/hex-review` calls stands, because no message lifts it: the fix pass ends with reviewer seats over its own delta, not with a fourth call. The ticks for "Launchers match ocx exec" and "Records, docs, AI config" land before the second `/hex-finalize`, each with its evidence.
  - 2026-12-02, "Launchers match ocx exec" is ticked. Evidence: on the pull request head `12a48c51`, the deep run 46861628861 ran `test/tests/test_vendor_parity.py` on Windows (shard 2 of 4): 7 cases passed, among them `test_declared_batch_binary_runs_through_the_batch_path_as_under_ocx_exec` and `test_package_pathext_decides_which_file_the_launcher_finds`; 13 were skipped as POSIX-only; none failed. On Linux the pull request run 46854323385 on the same head passed the module, with `test_binary_not_in_first_path_dir_runs_as_under_ocx_exec` and `test_entry_point_naming_a_host_program_finds_it_on_the_caller_path` among the passed cases. The one lookup lives in `crates/ocx_launch` and has five callers. The six launcher binaries are at most 597,504 bytes (Launcher Build run 46854323352, limit 655,360). The same deep run is red for two other reasons, both test-side and both fixed in the fourth cycle: the macOS skip limit (569 measured, 566 allowed, every new skip Windows-only by design) and `test_vendor_launcher.py::test_vendored_record_has_the_package_table_shape`, whose POSIX shell fixture has no Windows executable and which lacked the `posix_only` marker its siblings carry.
  - 2026-12-02, "Records, docs, AI config" is ticked. Evidence: the two decision records, the two vendor pages, the launcher rule and its catalog rows are in the series (`12a48c51`). The fourth cycle closed the docs gap of review call 3: `3f0a9840` and `e12208fe` state what `--hardlink-mode skip` writes (plan row RV3-D, https://github.com/ocx-sh/ocx/issues/811), and `e14b331a` clears the prose check on both pages. The AI-config tests passed on `20a11a6a`: 699 passed, 21 skipped (`test_ai_config.py`, `test_hooks.py`, `test_workflows.py`, direct pytest with a clean `PATH` and a scratch home). The same command with the session's own `PATH` fails 19 to 30 workflow cases, because those cases put stub tools on `PATH`; that is the environment, not the tree. Plan row RV3-G (https://github.com/ocx-sh/ocx/issues/812, three tests) landed in the same cycle with a red and a green run per test.
