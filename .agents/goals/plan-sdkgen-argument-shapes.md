# Goal: "sdkgen argument shapes (one optional boolean per flag pair, typed choice values, a bare form)"

Source: .claude/artifacts/plan_sdkgen_argument_shapes.md · Written: 2026-12-21 by /hex-loop

## Definition of done

- [x] every pipeline landed — evidence: the merge commit of each pipeline of the plan (JV, PY, RS) on the
  goal branch, the integration commit that regenerates the three goldens, and the plan's Parallelization
  table with every Status `merged`.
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
- Granted acts (authority: the pasted prompt): only inside /hex-finalize run in this session: force-push
  with lease to "hex/plan-sdkgen-argument-shapes"; create or update that branch's one PR; flip it
  draft → ready; dispatch documented release-grade workflows. Session grant: open issues on this repo
  for deferrals and follow-ups. Also granted: CI changes allowed at .github/workflows/, as the human
  chose.
  - Where these come from: the owner answered the permission question with "1-14" on 2026-12-21. That
    selects the four finalize acts, issues on this repository, CI edits under `.github/workflows/`, and
    the eight pre-authorised path classes (dependency manifests, lock files, build config, CI config,
    gate files, agent config, interface schemas, licence files).
- Forbidden or narrowed acts: "inline without settings changes or env to set" (the owner's extras).
  Change no settings file, of the project or of the user, and set no environment variable for the
  client. No act in `ocx-sh/ocx-sdk-java`, `ocx-sh/ocx-sdk-python` or `ocx-sh/ocx-sdk-rust` is granted:
  no issue, no commit, no push there. The paste withholds CI configuration outside
  `.github/workflows/`. The run stops and asks at: running the hex spine; `git add` and `git commit`;
  starting `Workflow(hex-drive)`.

## Issue resolution

Every doubt — an ambiguous requirement, a design question, a failure
with an unclear cause — runs this protocol:

1. Delegate the research to a sub-orchestrator.
2. Record question → research → decision in this file or in the PR.
3. Defer only in hard cases — the research ends with no decision, or the
   decision needs an act outside the grants. Defer to an issue when I9
   grants opening issues, else to a § Would-be issues entry; the issue
   link or the entry is the recorded decision.
4. Every doubt not deferred ends in an action.
5. A pre-existing failure that blocks done is in scope and runs this
   protocol.
6. Findings outside this goal's scope become follow-up issues when I9
   grants opening issues, else § Would-be issues entries.
7. Secrets and credential-bearing logs are never written to any committed
   file, commit message, PR text, PR comment or review comment, or issue.
   Security findings are never filed as issues or would-be issues:
   this file records them by reference only — location and class, no
   secret value or exploit detail — and only the DONE block reports them
   in full.

### Would-be issues

None.

## Loop shape

- Entry point: Run the /hex-execute skill on .claude/artifacts/plan_sdkgen_argument_shapes.md.
- Refinement rounds: 2 — counts outer cycles: each review ⇄ execute
  pass is one, and so is every failed repair or retry cycle — a red
  gate's fix pass, an execute or finalize retry, a post-finalize CI fix ⇄
  re-finalize pass. Inner review-fix rounds do not count, and their limit
  is untouched.
  Past `2`, the DONE block reports every remaining criterion `not met`
  and the run stops.
- Inner loop: "inline without settings changes or env to set" (the owner's extras). Run each hex mode in
  the pasted session itself, as a two-level run of orchestrator and leaf workers. Start no track
  orchestrator, so the run needs neither the spawn-depth nor the stall-timeout setting.
- Ticks: /hex-loop commits nothing. The session creates or switches to
  the branch the pasted prompt's I9 names and commits this file first on
  it. A box is ticked only between hex-mode runs, never during one, and
  each tick is committed at once; every tick lands before the final
  /hex-finalize, none after it. The `(DONE block only)` criteria are
  evidenced only in the closing DONE block, never ticked.

## Rules

- Run rules:
  - None.

## Emphasis

None from the extras. Two facts of the source the run must not miss:

- The plan holds three open questions, each with a recommendation, and says an approval takes the
  recommendations: the value type is named `<FlagId>Choice`, the Rust bare setter `with_<id>_bare()`,
  and the compat gate does not change.
- Step ISS.1 and the three consumer work orders of the plan act in the three SDK repositories. This
  run holds no grant there, so each is deferred as § Issue resolution says: one issue on this
  repository per SDK repository, holding the issue text of ISS.1 and that repository's order, ready
  to move. The in-repository pipelines, the integration step and the pull request of this repository
  do not wait for them.

## Context

- Plan: `.claude/artifacts/plan_sdkgen_argument_shapes.md` (State plan-approved, three pipelines).
- Discussion: `.agents/discussions/sdkgen-paired-flag-tristate.md`.
- Research: `.agents/research/research_sdkgen-double-check.md`, which overrides the other five
  `research_sdkgen-*.md` notes where they disagree.
- When this file was written, the plan, its row in `.agents/memory/hex.md` and one corrected line of
  the double-check note were uncommitted in the working tree of branch `qui`. `qui` was one commit
  ahead of `origin/main` (the discussion and its research notes) and five behind. The goal branch
  needs that commit and those files; this file and the other notes under `.agents/` are ignored by
  `.gitignore` and tracked by convention, so they are staged by name with `git add -f`.
