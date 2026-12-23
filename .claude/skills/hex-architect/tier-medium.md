# Tier: medium

Minimal inline trade-off for **two-way-door** decisions: a builder-vs-
constructor call, sync-vs-async for an internal helper, a naming convention.
Nothing is delegated, but the decision stays defensible: a component sketch,
an NFR touch note and a real (if small) trade-off table. Five phases, not six:
hex-architect never decomposes into executable tasks; that is `/hex-plan`'s
job downstream.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `medium`.

## Phase 1: Discover (single worker)

[phases.md § Discover](../hex-core/references/phases.md#discover), `medium` row: 1 `explorer`.

**Gate**: the area is mapped; precedent for a similar decision is identified,
or its absence noted.

## Phase 2: Research (skip)

[phases.md § Research](../hex-core/references/phases.md#research), `medium` row.
A surprise that makes this not a two-way door stops the run: re-run as
`/hex-architect high "…"`.

## Phase 3: Classify (inline)

[phases.md § Classify](../hex-core/references/phases.md#classify), `medium` row.

## Phase 4: Reason & Design (inline)

[phases.md § Design](../hex-core/references/phases.md#design), `medium` row.
Draft in the conversation and the handoff: no `architect` worker and no file
(an ADR is written only when the user asked via `--artifact=adr`,
[`overlays.md`](overlays.md)).

## Phase 5: Review (single reviewer, single pass)

[phases.md § Review](../hex-core/references/phases.md#review), `medium` row.

**Gate**: the decision record is ready for handoff.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff) with:

```
- Blast radius: single area
- Reversibility: two-way
- Tier: medium
- Overlays: research=skip, adversary=off, artifact=inline (or adr, if asked)
```

The only required artifact is the trade-off table in the handoff itself: no
ADR and no research artifact unless the user asked. If the signals called for
more, the classifier should have picked a higher tier; re-run.
