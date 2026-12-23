# Tier: high

Medium-scope, one-way-door-medium work: a new command, a new index or storage
layout, a change too wide for `medium`. The classifier lands here only when no
lower band fits ([`classify.md`](classify.md)).

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `high`, and `tier-xhigh.md` and `tier-max.md`
build on it.

## Phase 1: Discover (parallel)

[phases.md § Discover](../hex-core/references/phases.md#discover), `high` row:
1 `architecture-explorer` and 2–4 `explorer` in one batch.

**Gate**: worker reports are in; the architecture is mapped, reusable
components and prior artifacts are checked for overlap.

## Phase 2: Research (0–1 axis)

[phases.md § Research](../hex-core/references/phases.md#research), `high` row.
Override: `--research=3`, the user's to ask for, launches all three axes in
one concurrent batch.

## Phase 3: Classify (sequential)

[phases.md § Classify](../hex-core/references/phases.md#classify), `high` row.

## Phase 4: Design (delegated for a new one-way door, inline otherwise)

[phases.md § Design](../hex-core/references/phases.md#design), `high` row. A
plan built from an accepted ADR (or a discussion handed off with one) never
re-runs an architect on that ADR's decisions: design inline and cite the ADR.
Two-way-door scope also designs inline.

## Phase 5: Decompose (sequential)

Cut the design into **pipelines** and **steps**. The cutting rules are
[`decompose.md`](../hex-core/references/decompose.md#parallel-by-default-decomposition)'s,
the plan's shape [`SKILL.md`](SKILL.md#the-plan-artifact)'s; neither is
restated here.

- Write the contract wave: the stubs and contract tests every pipeline starts
  from.
- Fill the Parallelization table, the steps of each pipeline, the
  wave-grouped mermaid `graph TD`, the critical path and the "Shippable after
  wave: N — <what ships>" line
  ([`worktree.md`](../hex-core/references/worktree.md#pipeline-worktree-mechanics)).
- Marks only where the author knows better than the defaults.
- **Federation**: when `hex.md › Pointers` carries `Federation:` bullets,
  offer per-repo pipelines (a pipeline in a satellite gets its key in the
  `Repo` column) and add the mandatory integration pipeline that depends on
  every satellite pipeline it joins. Disjointness compares `(Repo, path)`.
  `/hex-plan` proposes the column only: it never runs the execution
  pre-flight and never writes into a satellite. Without the bullets: no
  offer, no column.

**Gate**: `hex plan lint <plan> --json` reports no error, and the
Parallelization section shows the widest wave structure the contracts permit.

## Phase 6: Review (one reviewer; panel only for a new one-way door)

[phases.md § Review](../hex-core/references/phases.md#review), `high` row.

**Gate**: the plan is ready for `/hex-execute`; deferred findings are
documented.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff).
