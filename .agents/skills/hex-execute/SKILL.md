---
name: hex-execute
description: Use when the user asks to execute, implement, build or run an approved hex plan, to resume an interrupted execution, or to turn an approved plan into tested, reviewed, committed code on a feature branch.
license: Apache-2.0
metadata:
  summary: Swarm execution — approved plan to reviewed, gated branch
  keywords: execution,swarm,multi-agent,tdd,implementation,pipelines,worktrees,workflow
  repository: https://github.com/michael-herwig/arcana
---

# hex-execute — Execution Orchestrator

A plan is a few **pipelines** cut along contracts, each a chain of **steps**
in its own worktree; the **contract wave** is the first chain and every
pipeline runs after it. This skill starts the chains, merges them onto the
feature branch, runs the **integration gate** concurrent with one
**review call**, fixes, and hands to `/hex-finalize`.

Mechanics run on the spine, called as
[`protocol.md` § Calling the spine](../hex-core/references/protocol.md#calling-the-spine)
says; calls below read `hex <command> ... --json`. The spine derives
every state from the plan and git: which steps are committed, what is ready,
which branches are merged. Shared contracts:
[`protocol.md`](../hex-core/references/protocol.md) ·
[`loop.md`](../hex-core/references/loop.md) ·
[`verify.md`](../hex-core/references/verify.md) ·
[`worktree.md`](../hex-core/references/worktree.md) ·
[`models.md`](../hex-core/references/models.md). If `hex-core` is missing:
`grim add ghcr.io/michael-herwig/arcana/hex-core:latest`.
A finished step upgrades its pseudo example to an executed one with real
output and evidence: [`record-blocks.md`](../hex-core/references/record-blocks.md).
Update a diagram the code now contradicts: [`hex-diagram`](../hex-diagram/SKILL.md).

## Caps and halts

Halts, each before any branch, worktree or plan write:

- `hex status --json` shows `homes.federation_lead`: halt with the
  satellite text of
  [`memory.md` § Location and resolution](../hex-core/references/memory.md#location-and-resolution).
- `edit_lock.locked` is true: halt, name each discussion in `edit_lock.by`,
  and say it must be settled or parked first. A locking discussion means
  someone is still deciding what to build.
- The plan's State decides entry. `plan-approved` starts a run and
  `executing` resumes one. `landing` runs only the federation landing
  re-entry ([`federation.md`](federation.md#landing-re-entry-and-upkeep)).
  `planning`, `review` and `done` halt: name the State, say the plan is not
  approved for execution (`planning`: run `/hex-plan`; `review`, `done`: the
  human decides whether to re-execute).
- `hex plan lint <plan> --json` reports errors: halt and print them.
- No plan path and no single active-plan pointer in `status`: halt and ask
  which plan. A free-text task has no plan graph to brief from: route it to
  `/hex-plan low "<task>"`.
- `ocx` missing or the spine call failing: stop and say so. A mechanism the spine
  owns has no prose fallback.

Caps:

- Two full gates per run: the integration gate here and the release gate in
  `/hex-finalize` ([`verify.md` § The two gates](../hex-core/references/verify.md#the-two-gates)).
- One `/hex-review` call after all pipelines land, at most 3 per run, 2 fix
  rounds per call ([`loop.md` § Review calls](../hex-core/references/loop.md#review-calls)).
- A red integration gate: at most 2 fix passes, then the user. A gate that
  failed on infrastructure is rerun once.
- Retry ladder per step: once more at the same class with the failure note,
  then once one class up, then residue (its chain stops, its dependents are
  stranded). `infeasible` and `blocked` are not retried: no class fixes a
  wrong contract or a missing precondition. Only the orchestrator or the
  driver escalates.
- Every spawn passes `model` and `effort` from `next` or `--driver`. Without
  them every agent inherits the session model (one baseline run spawned 28
  sub-agents on it).
- Width comes from `hex width` inside `next` and `--driver`; do not start
  more agents at once than it says.
- Wait for notices; do not poll. A native run sends one completion notice;
  degraded spawns return in the foreground. Sleeping or re-reading output
  files only spends turns.
- Do not push, to any remote: publishing is `/hex-finalize`'s and the
  human's. Code lands as merge commits on the feature branch. At the
  hand-off `hex plan commit` commits the plan and `hex.md` by name when git
  already tracks them (a tracked plan is the human's ask), and
  `hex-archive.md`, new or changed, when git tracks `hex.md`. Anything else
  the review wrote (a fold's spec file) is committed, by name, only when the
  invoking brief or the human asks.
- No mid-flow questions. A step that returns `infeasible` because a contract
  is wrong is a scope surprise: stop after the running steps return and
  re-route to `/hex-plan`.

## Inside a goal loop

A run as a track orchestrator follows
[`tracks.md`](../hex-core/references/tracks.md); it does not restate it.

- Dispatch within the brief's `Width:` share
  ([§ Width](../hex-core/references/tracks.md#width)).
- The brief names the plan path. A `PLANS-AMBIGUOUS` token in a handoff is a
  report only.
- A step that rests on an undecided question is queued with `hex queue add`
  ([`queue.md`](../hex-core/references/queue.md)): it proceeds on the
  recommendation unless the record is a one-way door, which leaves the step
  parked until the human answers. Independent steps continue.
- A step that cannot run because a contract is wrong ends the track
  `blocked` with `Next action: meta: re-plan <step>`
  ([§ Track report](../hex-core/references/tracks.md#track-report)).
- Skip upkeep of `hex.md`, its archive and `INDEX.md`. Return the rows in the track report
  ([§ Shared files](../hex-core/references/tracks.md#shared-files)).
- Write the track report with `hex track report --generation <n>` before
  ending a turn, including `State: waiting` while workers are live
  ([§ Track report](../hex-core/references/tracks.md#track-report),
  [§ Waiting](../hex-core/references/tracks.md#waiting)).
- Gates and review calls count per track plan
  ([§ Gates](../hex-core/references/tracks.md#gates)).

## Argument syntax

```
/hex-execute [plan path] [--dry-run]
```

- **plan path** (optional): omitted means the single active-plan pointer
  `hex status` reports.
- `--dry-run`: print the announce block and stop; no worker, no write.

## The run

### 1. Preflight and announce

Run `hex status --json`, check the halts above, then `hex plan lint
<plan> --json`. Print `hex config resolve --announce --plan <plan>` line
for line: resolved config with sources, each class's model and effort, the
pipelines, the planned width, the branches and the runtime (native or
degraded). It is the run's only gate and asks nothing; the user can abort.
`--dry-run` stops here. Otherwise run `hex plan transition <plan>
executing` (a resumed plan already there is a no-op).

A plan with a `Repo` column is federated: the spine's `worktree`, `brief` and
`next` refuse it for now, so it runs the hand path of
[`federation.md`](federation.md) (pre-flight, the `Repos:` ledger, satellite
worktrees and the `Hex-Plan:` trailer) with briefs composed per
[`workers.md`](../hex-core/references/workers.md#universal-worker-protocol)
rules 8 and 10, through the degraded loop below. Its pre-flight runs before
the transition above. On this path the pipeline table's `Status` column is
the run's record, written by hand: `merged` after a pipeline merges, `failed`
for residue; federation's resume reads it. Before each merge,
`git diff --name-only <base>..<branch>` must list only the pipeline's
declared files; any other file blocks that merge until the plan's table
justifies it.

### 2. Worktrees

Run `hex worktree add <plan> <chain> --json` for each chain with no
dependency: the contract wave, or every wave-1 pipeline when the plan has no
wave. It creates the chain's branch and worktree. The feature branch is the
plan's recorded `- Feature-branch:` line, else the checked-out branch when it
is not the trunk, else `hex/<plan-slug>` created from HEAD; the first `add`
records it, so a goal loop or a contributor's branch keeps every plan on one
branch. A dependent chain needs no
call: its first step's brief builds its worktree from its producers' commits.

### 3. Steps: native or degraded

First settle every `unscoped` entry `next` reports: a commit of an older
version that names a step but no plan. Read the commit. When it is this plan's
work, tick the step's box in the plan.

Both paths run the same briefs: each step agent gets one line, with the
step's shell-quoted command from `next` (`batch[].brief`) or `--driver`
(`briefs`) pasted verbatim,

```
Run `<brief command>` as one plain Bash command and follow the brief it prints.
```

and returns `{status: done|failed|infeasible|blocked, sha, note}`. The brief
checks the step's preconditions from git, names the worktree, files, test
and commit command, and carries the worker rules. A step that is committed is
answered with its commit. When the attempt that committed it failed, add
`--retry` to the brief command: the agent then fixes that commit's work in a
second commit.

**Native**, when the client offers the Workflow tool and the announce says
`Runtime: native`: run `hex next <plan> --driver --json` and launch the
saved workflow `hex-drive` with that object as `args`. It runs the chains in
parallel up to the width, the steps of a chain in order, with the retry
ladder. Wait for its one completion notice. If the launch is refused (no
`Workflow(hex-drive)` permission, workflow not found), say so in one line and
take the degraded path; nothing has run.

**Degraded** otherwise: run `hex next <plan> --json`. While `state` is
`ready`, spawn every `batch` entry with the Agent tool in one message, each
with its `model` and `effort`, and its `agent`, when set, as the agent type, then apply the retry ladder to each return
and call `next` again. A client that cannot spawn sub-agents announces
`Degraded: inline workers` and works each brief itself, in order.

After either path, `hex next <plan> --json` is the truth, not the
driver's return. If it still reports `ready` after a native run, finish
those steps on the degraded path; do not launch the driver a second time.
For each chain that ended in residue, set its row's
`Status` to `failed` in the plan table, so `next` strands its dependents,
and keep its step ids and notes for the handoff. `state: merge` means every
other chain is committed.

### 4. Merge

Check out the feature branch in the main checkout. Run `hex worktree
merge-order <plan> --json` and merge each `ready` chain in its order, one at a
time, with `git merge --no-ff --no-verify <branch>`. A chain with
`out_of_set` files is not merged: justify the files in the plan's table or
re-scope the pipeline, then run `merge-order` again. A conflict follows the
playbook in
[`worktree.md`](../hex-core/references/worktree.md#pipeline-worktree-mechanics):
one fix pass, then the user. When the plan has a `## Spec Deltas` block,
append each merged pipeline's entries as
[`archive.md` § Delta grammar](../hex-core/references/archive.md#delta-grammar)
says. Then run `hex worktree reap <plan> --json`: it removes each merged,
clean worktree and its branch and marks those rows `merged`; it keeps and
reports anything else.

### 5. Integration gate with the review

When every chain is merged (or stranded), regenerate the hub and generated
files once, minimally (no dependency upgrade), as one commit. Then, at the
same time:

- **Integration gate**, in the background: the project's documented
  verification on the feature branch
  ([`verify.md`](../hex-core/references/verify.md#verification); with a
  `Full suite:` row in effect, the selective command locally and the full
  suite proven by CI,
  [`verify.md` § Full suite proven by CI](../hex-core/references/verify.md#full-suite-proven-by-ci)).
- **Review call**: one autonomous `/hex-review` over `anchor..HEAD`, seats
  split per pipeline plus one for the seams; the brief carries the plan path,
  the ledger key (the plan slug) and the call number. `/hex-review` owns seats, verdicts and
  the
  [last-reviewed anchor](../hex-core/references/loop.md#the-last-reviewed-anchor).
  This run starts each fix round as `/hex-review --fix-round --base=<the SHA
  the previous round reviewed>`, with the ledger key, the call number and the
  gate's result in the brief
  ([`loop.md` § The loop](../hex-core/references/loop.md#the-loop)).
  The review's report is not this run's end: go on with the fix pass, or
  with step 6.

One fix pass serves both: gate failures and actionable findings go to one
`standard` fixer per pipeline file set, in parallel, on the feature branch.
Pipelines that share a file get one fixer together. The fixers edit and
return, and this run commits their files by name with
`git commit --no-verify`, then runs the gate again.

### 6. Hand off

Run `hex plan transition <plan> review` only when this run recorded no
review verdict (the review was skipped): a verdict already wrote the State
(`review verdict --plan`), and that State stands, `executing` after Needs Work
included. Set the plan's `Next:` line and refresh `Updated`: `/hex-finalize`
only for a green gate with no blocking finding and no residue, else
`/hex-execute <plan path>` with the human deciding. Run the
[upkeep step](../hex-core/references/protocol.md#upkeep-step) and
`hex worktree reap <plan>` once more. A plan in flight keeps its one line in
`hex.md`; what goes, and what moves to `hex-archive.md`, is
[`memory.md` § What leaves Memory](../hex-core/references/memory.md#what-leaves-memory)'s.
Then run `hex plan commit <plan>`: it commits what changed of them and of the
plan file on the feature branch, so `/hex-finalize` finds a clean tree. An
untracked plan stays as it is. Emit the block, then the lines of
`hex handoff --mode execute`:

```markdown
## Execution Complete: <plan name>

- Steps: <n> committed, <n> residue · pipelines merged <n>/<n> · runtime native | degraded
- Integration gate: green | red after 2 fix passes (<cause>)
- Review calls: <n> (<r> rounds) · anchor <sha>
- Branch: <feature branch> at <sha> · plan State <state>

### Deferred (needs human judgment)
- Review: …
- Residue: <step> — <note> (stranded: <chains>)

### Next step
    /hex-finalize                  (green gate, no blocking finding, no residue)
    /hex-execute <plan path>       (otherwise; the human decides)
```

A federated plan adds the landing order and back-pointer list of
[`federation.md`](federation.md#handoff-addendum).

## Plan artifact

Co-owned with `/hex-plan` and `/hex-review`; no external state file. When
execution reveals a behaviour the plan did not specify, update the plan
first, then the test, then the code.

$ARGUMENTS
