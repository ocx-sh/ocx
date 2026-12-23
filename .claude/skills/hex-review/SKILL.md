---
name: hex-review
description: Use when the user asks to review a working tree, branch diff, pull request, or plan, ADR or markdown artifact before it lands on main - a pre-merge check, code review, branch or PR review, diff review, plan or ADR review, adversarial review, root-cause analysis, or "review this before I merge". Optional tier low|medium|high|xhigh|max, auto by default.
license: Apache-2.0
metadata:
  summary: Tiered review - diff or artifact to verdict via a client finder, hex gates and a hex seat, or the reviewer panel
  keywords: review,swarm,multi-agent,adversarial,rca,pre-merge,verdict
  repository: https://github.com/michael-herwig/arcana
---

# hex-review - Adversarial Reviewer

A review finds, grades and reports; it fixes nothing
([`/hex-execute`](../hex-core/references/loop.md#the-review-fix-loop) applies
findings). One invocation resolves the range, classifies the tier, announces the
config, then runs one review call: with a configured **finder** (the client's
review skill), the finder, the adversary, the gates and one hex seat; without
one, the staged reviewer panel (`adr_0028`).

Mechanics run on the spine
([`protocol.md` § Calling the spine](../hex-core/references/protocol.md#calling-the-spine)):
`hex review anchor | partition | gates | add | dedup | ledger | verdict`
(contract: `hex review --help`).
If `hex-core` is missing:
`grim add ghcr.io/michael-herwig/arcana/hex-core:latest`.
A branch target also gets a review record, written per
[`record-blocks.md`](../hex-core/references/record-blocks.md#the-review-record).
A changed interface flow may get a sequence diagram ([`hex-diagram`](../hex-diagram/SKILL.md)).

**Loop mode** is a call from `/hex-execute` or `/hex-loop`: no gate prompt, no
question, no review record; the report goes to the caller.

## Caps and halts

Halts print one `Error:` and one `Fix:` line, before any seat or write:

- `hex status --json` shows `homes.federation_lead`: this repo is a
  federation satellite. Halt with the text of
  [`memory.md` § Location and resolution](../hex-core/references/memory.md#location-and-resolution).
- Federation refusal: the plan has a `Repo` column, but `hex.md` has no
  `Federation:` bullets or a `Repo` value is not a declared key. Same halt: no
  narrower union than the plan's is reviewed.
- Federation pre-flight: before any range, prove every distinct `Repo` value
  reachable with the read-only form of
  [`worktree.md` § Pipeline worktree mechanics](../hex-core/references/worktree.md#pipeline-worktree-mechanics)
  (no write probe). On a failure halt with its `--add-dir` relaunch line.
- The target is an issue: say so, stop.
- `hex review anchor` exits 1 (an unresolvable baseline, or a `--fix-round`
  base that is not an ancestor of the head): print its `Error:` and `Fix:`. A
  stale `Reviewed:` anchor is no halt: the branch range applies.
- `ocx` missing or the spine call failing: stop and say so; the spine has no prose
  fallback.

Caps:

- At most 3 review calls per run and 2 fix rounds per call
  ([`loop.md` § Review calls](../hex-core/references/loop.md#review-calls)).
  `review add` refuses one over the cap: escalate the outstanding findings.
- Every seat is `standard`. Tier scales the finder's argument string and the
  adversary count, not the class; `deep` seats only on request.
- `/hex-review` edits no code and makes no commit, so the diff stays what the
  reviewer read. Its only writes: the plan's Status block (State, `Next`,
  `Reviewed:`), append-only convergence rows, the one resolved spec file and
  its receipt ([Fold-Back](#fold-back)), the review record of a branch target,
  and the spine's run files in the git common directory. All land
  uncommitted, none pushed.
- No mid-flow question: the one gate (step 5) resolves ambiguity.
- Width comes from `hex width --kind free --items <n>`; a lower width
  batches seats, dropping none
  ([`protocol.md`](../hex-core/references/protocol.md#worker-coordination)).
- Do not wait on an adversary that cannot produce a review; quota may not
  return ([graceful skip](../hex-core/references/adversary.md#graceful-skip)).
- A seat is read-only: input by path, brief inline; it does not edit, write,
  stage or commit. The one exception: a `max` simulator's scratch worktree
  ([`tier-max.md`](tier-max.md)).

## Argument syntax

```
/hex-review [tier] <target> [flags]
```

- **tier**: `low | medium | high | xhigh | max | auto` (default `auto`: the
  classifier picks `low` to `xhigh`). **`max` is explicit only**
  ([`protocol.md`](../hex-core/references/protocol.md#tier-grammar)).
- **target**: empty (loop mode: `<baseline>..HEAD`; else the **working tree**
  against `HEAD`, or the branch diff when the tree is clean); a
  **branch name**; a **PR reference**
  ([`forge.md` § Reference forms](../hex-core/references/forge.md#reference-forms));
  or a **markdown plan, ADR or spec** path, reviewed with no diff
  ([`classify.md`](classify.md#plan-and-artifact-targets)).
- **flags**: `--base=<git-ref>` (the baseline, not an overlay);
  `--breadth=minimal|full|adversarial`, `--rca=on|off`,
  `--adversary` / `--no-adversary` ([`overlays.md`](overlays.md));
  `--dry-run` (block at the gate and stop);
  `--fix-round`: loop mode, a re-check round of a call already open, with
  `--base=<the SHA the previous round reviewed>`; the caller's brief carries
  the previous findings, the ledger key, the call number and the integration
  gate's result ([`loop.md` § The loop](../hex-core/references/loop.md#the-loop)).

## Dispatch

### 1. Parse and resolve memory

Run `hex status --json` and `hex config resolve --json`: `finder`,
`adversary`, `limits`, `tiers` and `perspectives`
([`config.md`](../hex-core/references/config.md)), the constitution pointer
([constitution gate](../hex-core/references/protocol.md#constitution-gate)), the
spec home and the active plan. A missing `hex.md` is normal. Check the
halts above here.

### 2. Resolve the range

An artifact target has no range; skip this step. A PR target first yields its
base and head by
[`forge.md` § Fetch ladder](../hex-core/references/forge.md#fetch-ladder), else
a branch name. Run `hex review anchor` and read
`kind`, `files`, `insertions`, `deletions`, `paths`, `empty` and `fallback_reason`:

| Target | Call |
|---|---|
| `--fix-round` | `--fix-round --base <sha> --ledger <key> --call <n>`; kind `fix-round`, or `full-reread` if the delta outgrew round 1's |
| plan with a `Reviewed:` anchor | `--anchor <sha> --fallback <PR base or main>`; kind `anchor`, else `branch` with the reason |
| `--base`, or a PR | `--base <ref>` (a PR's base ref) |
| working tree | `--worktree --base HEAD`; when `empty`, the branch range, announced |
| otherwise | no flags: merge-base with `main` to `HEAD` |

A named branch target adds `--head <branch>` to every row, so a review run from
another checkout reads that branch. Only a non-loop call over an `empty` range
reports "nothing to review" and exits clean. On a fix round, in loop mode and
over an empty `anchor..HEAD` delta the call proceeds
([`loop.md` § Delta round scope](../hex-core/references/loop.md#delta-round-scope)),
and records a verdict with the gate result: a red gate on an empty delta is
Needs Work, not a clean exit. Announce `kind` and `fallback_reason`.

**Federated target** (a `Repo` column): the scope is the union over the lead
and every distinct `Repo` value, each as
`git -C <repo> diff <base>...hex/<plan-slug>`, `<base>` the frozen SHA in the
plan's `Repos:` ledger, not re-resolved
([`worktree.md`](../hex-core/references/worktree.md#pipeline-worktree-mechanics)).
Hunks carry their repo. A finder reads one repository, so a
federated target takes the panel. The gates, the ledger and the verdict run per
repository, ledger key `<plan slug>/<repo key>`; the run's verdict is the worst
of the repositories' verdicts.

### 3. Classify (`tier` is `auto`)

Apply [`classify.md`](classify.md) to the counts and `paths` `review anchor`
returned: it emits the lowest fitting tier, a confidence flag and an overlay
set. Low confidence forces the gate.

### 4. Resolve overlays

Final config = [`overlays.md`](overlays.md) tier baseline + classifier overlays
+ `hex.md › Preferences` hints + user flags; later wins
([`protocol.md`](../hex-core/references/protocol.md#spawn-selection-precedence)).

### 5. Meta-plan gate (the single approval point)

One gate, before any seat
([`protocol.md`](../hex-core/references/protocol.md#the-meta-plan-approval-gate)).
Loop mode announces (step 6) and proceeds. Otherwise a confident
`low`, `medium` or `high` (an explicit tier counts) announces and proceeds;
`xhigh`, `max`, low confidence or `--dry-run` blocks for approval (the client's
plan-approval mechanism, or approve / adjust / cancel). On adjust, re-resolve
and present once.

### 6. Announce

Print the resolved config, each axis with its source (`tier baseline`,
`classifier`, `hex.md preference`, `user flag`), then the `Note:` and `Warning:`
lines of `hex config resolve --announce` verbatim:

```
hex-review
  Tier:      high              (auto: 6 files, 1 area)
  Range:     3f2a9c1d04ab..9be7710c2d3e (branch)
  Overlays:  breadth=full, rca=on, adversary=on                    (tier baseline)
  Engine:    finder code-review, args "high --max-findings all"    (hex.md preference)
  Seats:     reviewer:conformance (standard)
  Adversary: nox-review, code-diff scope                           (hex.md preference)
  Degraded:  no
```

`code-review` and `nox-review` are examples; the client names its own. The
engine line reads `panel (<reason>)` when there is no `finder` line, the
skill is absent, the finder failed, or the target is an artifact or federated;
the panel's spawn set follows, each spawn's literal model printed
([Models line](../hex-core/references/protocol.md#the-meta-plan-approval-gate)).
With no subagent spawning print `Degraded: inline workers` and run seats inline.

### 7. Dispatch to the tier file

A `workflows.hex-review.<tier>` fork that passes the
[seven checks](../hex-core/references/config.md#workflows) replaces
`tier-<tier>.md`; otherwise read the shipped file. Announce
`Workflow: shipped tier-<tier>.md` or `Workflow: <path> (forked from <shipped
file> @ <version>)`, then run its phases.

## The review call

Every tier runs these steps on a diff target; [`tier-low.md`](tier-low.md) runs
them inline, with no finder and no seat. Ledger key and call `N` come from the
caller's brief (default: the branch, call 1). Round `R` is 1 on a fresh call;
on `--fix-round` it is 1 plus the rounds `hex review ledger --ledger <key>
--json` lists for `N`, and at least 2. Every `review add` and `verdict` passes
`--ledger`, `--call` and `--round`; `add` also passes `--base` and `--head` (or
`--worktree`), so lines resolve against the reviewed head. `tiers` counts and
`breadth` bind the panel only.

1. **Inputs.** `hex review partition --base <sha> --head <sha>` (or
   `--worktree`) writes the diff and file list a seat reads by path; the
   panel adds one `--seat NAME=GLOB[,GLOB]` per pipeline slice. `hex review gates`
   takes the same range, except on a fix round: the call's full range (round
   1's base to the head), so the verdict can mark a gate finding fixed. It uses
   no model, runs at every tier and reports secrets, weakened or deleted
   tests, loosened pins and agent-configuration changes with their hunks, at
   the [fixed severities](../hex-core/references/severity.md#finding-severity).
2. **With a finder** (a `finder` line, the skill present, a diff target) one
   batch runs the finder seat and the adversary; the gates already ran.
   - The finder seat is `standard`. It invokes the finder skill (Skill tool)
     with the tier's argument string (the key's `high` string at `medium` and
     `high`, its `xhigh` string at `xhigh` and `max`) and the target in that
     skill's form. The review is read-only, so the seat passes no
     argument that edits the tree or posts to a forge (Claude Code's
     `code-review`: `--fix`, `--comment`, `--post`); a configured
     argument string holding one is dropped from the call and announced. It
     returns the findings verbatim, as the spine's records. Where
     a seat cannot run the skill, the orchestrator invokes it. On a fix round the target
     is the round's range; findings outside it are dropped before `review add`.
   - A `perspectives.always` rule or a required security perspective
     ([`classify.md`](classify.md#structural-marker-signals)) adds its panel seat
     to this batch.
   - The adversary runs where the tier runs it, last in the batch, under the
     [adversary contract](../hex-core/references/adversary.md#adversary-contract).
     No review from it is the
     [graceful skip](../hex-core/references/adversary.md#graceful-skip): the line
     `Cross-model review skipped: <reason>`.
   - Add the findings per source (`hex review add`: `finder`, `adversary`,
     `gate`), piped on stdin (`--findings -`).
   - Then **one hex seat**: `reviewer`, focus `conformance`
     ([`reviewer.md`](../hex-core/references/workers/reviewer.md)).
     Its inline brief carries the ledger's findings (the orchestrator runs
     `hex review ledger --json`; a seat does not), the paths of the diff and
     `gates.json`, the plan excerpt, the `spec` checklist section, the
     constitution gate and the integration gate's evidence. It checks the diff
     against the plan (ids, declared file sets) and returns a
     `<fingerprint>=<severity>` grade for every finding, with evidence for each
     raise, plus its own findings. Add those (`source: hex-seat`), apply the
     grades with `hex review ledger --grade FP=SEVERITY`, then triage the
     rest: `--defer FP` for deferred, `--drop FP` for a stated-convention or
     trivia finding. A gate finding cannot be dropped or graded below its fixed
     severity.
   - A finder that fails (absent, error, no result) prints one line,
     `Finder skipped: <reason>`, then the panel runs. An empty list is no
     clean pass: the verdict needs a completed source.
3. **Without a finder** the tier file's staged panel runs, its seats in one
   batch with the adversary last. Each seat returns graded records, and the
   orchestrator adds them (`source: seat:<name>`) with the
   gates' findings and triages 4-way as above.
4. **Grading.** Every finding carries a severity by
   [`severity.md`](../hex-core/references/severity.md#finding-severity); the
   report prints the tag at `high` and up.
5. **Root cause.** With `rca` on, apply the tier's Five Whys to the open
   findings in scope, inline.
6. **Convergence.** When the target traces to a plan and this round could be
   the exit round, run the
   [convergence check](../hex-core/references/loop.md#convergence-contract); only
   the orchestrator appends gap rows.
7. **Verdict.** `hex review verdict --ledger <key> --call <N> --round <R>
   --tier <tier>` with `--gate` (the integration gate's result from the brief:
   `green`, `red` or `none`), `--convergence` (`converged`, `unconverged` or
   `none`), `--sources-completed <n>` (how many sources completed a review,
   the adversary included), one `--adversary
   NAME=ran|skipped:<reason>` per configured adversary, `--finder
   NAME=ran|skipped:<reason>` and, for a plan target, `--plan <plan>`. The
   spine counts and writes, not prose. The verdict closes the round: a finding
   of an earlier round not re-reported in a fix round becomes fixed there.

**A fix round** (`--fix-round`) reports only findings in its range: the fix
delta (round 1's range for kind `full-reread`) plus the files the previous
round's findings named, read in full. On the panel it re-runs only the
perspectives with actionable findings. Re-reported, persistent and oscillating
findings, and those an earlier call left open, follow
[`loop.md` § The loop](../hex-core/references/loop.md#the-loop).

## Seats

- A target made of pipelines gets its Stage 1 seats once per pipeline, scoped
  by its `--seat`, plus one `spec` seat for the seams (contract-wave
  files and where pipelines meet). One pipeline, or no plan: one slice. Stage 2
  seats cover the whole range.
- A seat's brief carries the
  [`checklist.md`](../hex-core/references/checklist.md#composition) section of
  its focus and the integration gate's evidence; it runs at most one targeted
  test, not the suite.

## The review report

Each tier file lists its sections; an empty bucket prints `(none)`.

```markdown
## Code Review: <target>
### Summary                       <!-- the `review verdict` block verbatim, then tier, range, diff, engine -->
### Stage 1 - Correctness         <!-- panel path -->
### Stage 2 - <perspectives run>  <!-- panel path -->
### Findings                      <!-- finder path -->
### Convergence                   <!-- plan target: one line per unmet id, or `Converged` -->
### Fold-Back                     <!-- plan target; `not performed - <reason>` -->
### Cross-Model Adversarial
### Root-Cause Analysis
### Deferred Findings (human judgment required)
```

Every ledger finding is one line, as `review verdict` lists it, with its
remediation (a deferred one, the question for a human): one fingerprint a
line, so no merge by hand hides a gate finding.

**Verdict.** As `hex review verdict` returns it; unconverged gaps cap it at
Needs Work with `Next: /hex-execute <plan path>`.

**Plan writes**, only when the target traces to an active plan (`hex.md ›
Memory`, or a `## Status` block in the referenced file): `review verdict --plan
<plan>` (step 7) writes the State through `plan transition`, `Next:` and
`Reviewed:`, on every round, `--fix-round` included, and prints a `Plan:` line.
A plan in any other State is left as it is and the line says so. A non-empty
stranded set
([`decompose.md`](../hex-core/references/decompose.md#parallel-by-default-decomposition))
keeps State `review`. Only this verb writes the terminal review state, and
nothing it writes is committed: `/hex-execute`'s hand-off commits it, and on a
direct call the hand-off names the command.

### Fold-Back

When the plan carries a `## Spec Deltas` block **and** `hex.md › Pointers`
names a spec home, read [`fold-back.md`](fold-back.md) after the convergence
check and before Upkeep. Otherwise print `not performed - <reason>`.

### Upkeep

Last, run [`protocol.md` § Upkeep](../hex-core/references/protocol.md#upkeep-step).
After a terminal review state, also delete the plan's lines from
`hex.md › Memory` ([`memory.md` § What leaves Memory](../hex-core/references/memory.md#what-leaves-memory)).

## Handoff

The [handoff contract](../hex-core/references/protocol.md#handoff-contract)
applies: on a direct call this block is the final message. In loop mode it
returns to the caller without `Next step`, and the caller's flow goes on.

```markdown
## Review Complete: <target>
### Classification
- Scope: small | medium | large · Tier: <tier>
- Range: <base12>..<head12> (<kind>) · Engine: finder <name> | panel (<reason>)
- Overlays: breadth=<minimal|full|adversarial>, rca=<on|off>, adversary=<on|off>
### Verdict
- Approve | Needs Work | Request Changes
### Findings                  <!-- [severity] prefix only at tier high and above; `(none)` if empty -->
- Actionable: [severity] file:line - issue - remediation
- Deferred: [severity] file:line - issue - why human input is needed
### Cross-model review
- ran - <n> actionable, <n> deferred, <n> dropped  |  Cross-model review skipped: <reason>
### Fold-Back                  <!-- plan target -->
- <one-line result>   |   not performed - <reason>
### Next step
    /hex-execute <plan path> "apply review findings"    <!-- actionable findings -->
    /hex-finalize                                       <!-- clean Approve, branch or PR -->
    (none - approved)                                   <!-- clean verdict, other targets -->
    hex plan commit <plan path>              <!-- direct call on a plan: the Status write is uncommitted -->
```

$ARGUMENTS
