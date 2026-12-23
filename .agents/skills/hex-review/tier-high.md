# Tier: high

The **default** review tier for one-way-door-medium diffs: at most 15 files,
500 lines, 1 or 2 areas, no one-way-door-high signal. The baseline any caller
gets without an explicit tier.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The shared flow is [`SKILL.md` § The review call](SKILL.md#the-review-call).

**Engine.** With a finder, the call runs with the key's `high` argument
string: the finder and the adversary take the place of Phases 2, 3 and 5
below, the hex seat grades, and Phases 4 and 6 still apply. Without one (or
after `Finder skipped: <reason>`), run every phase below.

## Phase 1: Discover (inline, no worker)

Run `hex review gates`. Map the changed paths to areas by the project's own
boundaries (`hex.md › Pointers`) and read the quality rules of every touched
area and language directly.

**Gate** - the gate findings are in hand; every touched area's rules are loaded.

## Phase 2: Stage 1 — Correctness (parallel, 2 workers)

Per pipeline slice ([`SKILL.md` § Seats](SKILL.md#seats)), launch in one
batch:

- **1** `reviewer` (focus `spec`, phase `post-implementation`): the
  Stub, Specify and Implement trajectory against the design record, focused on
  Implement output, anchored in the project's own stated patterns, never from
  memory. When the target traces to a plan it also runs the
  [convergence check](../hex-core/references/loop.md#convergence-contract).
- **1** `reviewer` (focus `quality`, test-coverage emphasis): new code has
  tests, bug fixes have regression tests, edge cases are covered.

With 2 or more pipelines add **1** seams `reviewer` (focus `spec`). Stage 1's
actionable findings dominate the verdict; Stage 2 still runs in parallel.

**Gate** - both reviewers are done; findings and convergence gaps are classified.

## Phase 3: Stage 2 — Quality / Security / Performance / Docs (parallel)

Launch in one batch; a perspective fires only on its trigger, or when a
`perspectives.always` rule matches:

- `reviewer` (focus `quality`): naming, pattern compliance, duplication.
- `reviewer` (focus `security`): the diff touches an auth, crypto or signing
  path, input handling or archive extraction
  ([`classify.md`](classify.md#structural-marker-signals)).
- `reviewer` (focus `performance`): a hot path or async code.
- `reviewer` (focus `user-feedback`): a user-facing surface (CLI flags and
  messages, public API names, docs UX), grounded in the project's product
  knowledge.
- `doc-reviewer`: the documentation-trigger matrix matches a changed file
  ([`doc-reviewer`](../hex-core/references/workers/doc-reviewer.md)).
- the **adversary**, last in the batch; it takes no worker slot and is
  triaged in Phase 5.

Peak concurrency is up to 4 Stage 2 seats, within the width `hex width`
returns; a lower width batches them
([`protocol.md`](../hex-core/references/protocol.md#worker-coordination)).

**Gate** - every applicable perspective is done.

## Phase 4: Root-cause analysis (`rca=on`, [Block/High](../hex-core/references/severity.md#finding-severity) findings)

Apply Five Whys to every open Block or High finding, inline:

```
**Issue**: <problem>
**Why 1** ... **Why 5**: <causal chain>
**Systemic Fix**: <what prevents recurrence across the codebase>
```

Stop when the chain ends before five; note findings that share a root. Warn
findings skip RCA at this tier.

**Gate** - RCA is complete for every Block and High finding.

## Phase 5: Cross-model pass (`adversary`)

The adversary was launched in the batch of Phase 3 (or the finder batch);
this phase triages its return 4-way: actionable, deferred, stated-convention
(`hex review ledger --drop`), trivia (`--drop`). A pass that produced no
review is the
[graceful skip](../hex-core/references/adversary.md#graceful-skip).

**Gate** - triage is complete, or the skip is logged.

## Phase 6: Verdict & Output

`hex review verdict`, then the report of
[`SKILL.md`](SKILL.md#the-review-report): panel path `### Stage 1 —
Correctness` (spec compliance, test coverage) and `### Stage 2 — Quality /
Security / Performance / Documentation` (only fired perspectives); finder path
`### Findings`; both then `### Convergence` and `### Fold-Back` for a plan
target, `### Cross-Model Adversarial`, `### Root-Cause Analysis` and
`### Deferred Findings`. Severity tags are printed.

**Gate** - the report is presented. No commits.

## Upkeep and handoff

Run upkeep ([`SKILL.md`](SKILL.md#upkeep)), then the handoff of
[`SKILL.md`](SKILL.md#handoff) with `Scope: medium (one-way door, where
signals fire)`, `Tier: high` and `Overlays: breadth=full, rca=on,
adversary=on`. For actionable findings: `/hex-execute <plan path> "apply
review findings"`, or `/hex-execute "apply high-tier review findings"` with no
tracked plan.
