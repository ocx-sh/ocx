---
name: sweep-issues
description: Use when the owner wants many small open issues cleared in one go — "sweep issues", "triage and fix the small issues". Triage into done / easy / minor-decision / big / blocked, the owner's rulings, then one commit per issue on one branch and one pull request. Not for a single ticket (rca, fix) or a big fix (hex-plan).
user-invocable: true
disable-model-invocation: true
argument-hint: "[count=60] [--author <login>] [--label <label>]"
triggers:
  - "sweep issues"
  - "sweep my issues"
  - "issue sweep"
  - "triage my issues"
---

# Sweep issues — triage, rule, fix, one pull request

The owner decides; workers verify and fix. The main session never reads issue bodies or code in
bulk: it holds the verdict table, the rulings and the commit list. Every spawn sets `model`
explicitly (`sonnet`) and carries a `Model rationale:` line.

## 1. Collect

```sh
gh issue list --state open --author @me --limit <count> --json number,title,labels,createdAt
```

`$ARGUMENTS` overrides the count, the author and a label filter. Default count is 60.

## 2. Triage (read-only, parallel)

Ten issues per `general-purpose` worker, all workers in one message. Each worker reads the issue
with its comments and checks the claim against the tree — the issue text alone is not evidence.
It files every issue under exactly one verdict:

| Verdict | Meaning |
|---|---|
| `DONE` | Already fixed in the tree. Cites the commit or `file:line`. |
| `EASY` | Mechanical, shape obvious, no decision, about three files or fewer. |
| `MINOR-DECISION` | Small fix behind one or two owner decisions. Names each decision and a recommended answer. |
| `BIG` | Several subsystems, a design or an ADR, or an interface contract nobody has ruled on. |
| `BLOCKED` | Waits on another repository, a release or a CI run. Names it. |

Output contract, one line per issue, nothing else:
`#<n> | <VERDICT> | <evidence with file:line or commit, 25 words> | <fix sketch or decision, 20 words>`.
A multi-item issue takes the verdict of its hardest open item and says "k of n items done".

Report the table to the owner grouped by verdict, every issue a link. Merge issues that share one
root cause into one row: they become one commit that closes both.

## 3. Rulings

Ask about every `MINOR-DECISION` issue with `AskUserQuestion`, four questions per call. Each
question stands alone: the issue number, one sentence of rationale with the `file:line`, two to
four options with the recommended one first, and the impact of each option — what a user or a
script will observe, and whether it breaks an interface. When the issue carries its own option
list, read the issue and offer those options, not a paraphrase of the triage line.

A free-text answer is a ruling: follow what it says, do not re-ask. Three outcomes leave the sweep:

- "skip" or "keep as is" — no commit. Note the ruling for the pull request body.
- "defer" — no commit. The owner's added context goes into the pull request body.
- A ruling that makes the fix big — it is a `BIG` issue with a settled decision. Brief the worker
  with a stop rule (step 4) and let it report what the fix would take.

## 4. Fix (parallel pipelines, serial inside)

Create `sweep/issues-<yyyy>-<mm>` from `origin/main`. Group the `EASY` and ruled issues into four
to six pipelines by the files they touch, so no two pipelines edit the same file. One
`worker-builder` per pipeline with `isolation: "worktree"`; inside a pipeline the issues run in
order. Put the brief every pipeline shares in one scratchpad file and point each prompt at it:

- The issue is the spec; the owner's ruling in the prompt overrides the issue's option list.
- Regression test first for a bug. Smallest complete change.
- Narrowest real check per issue (`cargo test -p`, one pytest module, `task claude:tests`).
  Never the full `task verify`.
- Exactly one commit per issue. The subject is the changelog line; the body ends with `Closes #n`,
  or `Refs #n` when part of the issue stays open. A breaking interface change is `feat(x)!:` or
  `fix(x)!:` with its ledger entry (`subsystem-interface-contract.md`).
- Stop rule: more than about eight files, an unannounced wire-format change, or a host the worker
  lacks — restore, skip, report why. A skipped issue is a result, not a failure.
- No push, no issue comments, no closing.
- Final message: one line per issue, `COMMITTED <sha> <subject> | checks` or `SKIPPED | reason`,
  then the branch name and what could not be run.

A check that crosses every crate (a new clippy ban, a lint over the whole tree) runs last, on the
integrated branch, not in a pipeline.

## 5. Integrate

Cherry-pick each pipeline's commits onto the sweep branch, pipeline after pipeline, so the history
is linear and each commit still fixes one issue. A conflict in a generated file (`cli.json`,
schema goldens, the lock files) is resolved by regenerating it, never by hand. Then:

1. `task verify:scoped --force` on the integrated branch. A red result goes back to a worker with
   the failure attached, as a fixup squashed into the commit of the issue it belongs to.
2. Remove every pipeline worktree and its branch in the same turn (`git worktree remove --force`,
   `git branch -D`).

## 6. Land

Push the branch, open one pull request, dispatch `verify-deep.yml` on the pushed head, and see CI
through — rerun an infrastructure flake once, fix a real red in the commit it belongs to. The
pull request body lists, as links: the issues each commit closes, the `DONE` issues to close by
hand with their evidence, the rulings that produced no commit, the skipped issues with the
worker's reason, and what only CI can prove (Windows, macOS). The merge stays the owner's.

## Constraints

- Triage is read-only. Nothing is closed, commented on or labelled before the owner says so.
- An issue in another repository (`area/mirror`, the theme, an SDK) never enters this branch. List
  it in the report as its own follow-up.
- A verdict of `DONE` without a cited commit or `file:line` is not a verdict — send it back.
- No commit without a ruling for a `MINOR-DECISION` issue. A recommendation is not a ruling.
