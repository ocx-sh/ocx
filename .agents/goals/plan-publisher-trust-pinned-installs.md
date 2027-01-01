# Goal: "Check the signer list on every install, online and offline"

Source: .claude/state/plans/plan_publisher_trust_pinned_installs.md · Written: 2026-12-30 by /hex-loop

## Definition of done

- [x] every pipeline landed — evidence: the merge commit of each pipeline of the plan (P1, P4, I1, P2, P3,
  I2) on the goal branch, and the plan's Parallelization table with every Status `merged`.
  P1 `693d8b1c4`, P4 `15b8df1b5`, I1 `0148bccd0`, P2 `e3f328042`, P3 `a8c1c59c8`, I2 `e12eaff82`; every row is `merged`.
- [ ] PR merge-ready (DONE block only) — evidence: the PR URL, and the
  PR is not a draft.
- [ ] CI green per job (DONE block only) — evidence: every check run on
  the PR head SHA with its conclusion; every skipped job states its
  skip reason (its `if:` or path filter).
  A skip with no reason is not green.
- [ ] Documented verification passed (DONE block only) — evidence: the full
  documented verification result.

## Permissions

Allowed:

- `force-push`: force-push the goal branch, with a lease
- `pr`: create and update its one pull request
- `ready`: mark that pull request ready for review
- `dispatch`: run the documented release-grade workflows

Stops for the owner:

- merge, trunk push, release, publish, tag
- one-way doors: dependencies, build, CI and gate files, agent config, schemas, licence

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer only in hard cases — the research ends with no decision, or the
   decision needs an act § Permissions does not allow. Defer to an issue
   when it allows `issues`, else to a § Would-be issues entry; the issue
   link or the entry is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues when
   § Permissions allows `issues`, else § Would-be issues entries.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues or would-be issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

### Would-be issues

- **The unit test target of `ocx_package_manager` runs close to its time limit.** The target
  `//crates/ocx_package_manager:ocx_package_manager_test` runs about 2,000 cases one at a time, with a limit of
  300 s. On a 12-core machine it took 164 s when idle and 258 s to 285 s under load, and it timed out twice
  with other builds running. Split the target into shards, or give it a longer timeout.

## Loop shape

- Entry point: Run the /hex-execute skill on .claude/state/plans/plan_publisher_trust_pinned_installs.md.
- Refinement rounds: 2 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `2`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Ticks: /hex-loop commits nothing. The run creates or switches to
  the branch the pasted prompt names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

- Run rules:
  - None.

## Emphasis

None from the extras. Three facts of the source the run must not miss:

- The plan holds three open questions, each with a recommendation. The owner was told on 2026-12-30 that
  starting the plan accepts the recommendations: warn and install when the signer list is unknown;
  installs that pass today may fail in 0.7.x; a lock install may read the index entry once.
- The plan cuts its work into two pull requests, with I1 as the boundary. § Permissions allows one. The
  online part (P1, P4, I1) and the offline part (P2, P3, I2) therefore land in one pull request as two
  commits, online first.
- Step P2.3 and its contract C-009 may be dropped on the condition the step names. A dropped step is
  recorded in the plan and does not leave P2 unlanded.

## Context

- Plan: `.claude/state/plans/plan_publisher_trust_pinned_installs.md` (State plan-approved, six pipelines).
- Issue: https://github.com/ocx-sh/ocx/issues/902
- Decision records the plan amends: `.claude/artifacts/adr_publisher_trust_distribution.md`,
  `.claude/artifacts/adr_package_export_import.md`.
- When this file was written, `qui` was level with `origin/main` at `185812d9b`. The plan file is ignored
  by `.gitignore` (`.claude/state/`), and its row in `.agents/memory/hex.md` was uncommitted. This file is
  ignored too (`.agents/*`) and tracked by convention, so it is staged by name with `git add -f`.
- Another loop, `.agents/goals/adr-runner-cache-and-package-data.md` (worktree `duo`), was paused on its
  own workers. Its branches change files this plan also changes: `crates/ocx_index/src/chained_index.rs`,
  `crates/ocx_oci/src/blob_lookup.rs`, `crates/ocx_oci/src/client.rs`,
  `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_cli/src/app/context.rs`,
  `test/tests/test_blob_cache.py`.
