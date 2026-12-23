# Tier: max

**Everything in [`tier-xhigh.md`](tier-xhigh.md), plus three additions**: five
research axes with `competitive-research` mandatory, every configured
adversary in the review batch, and usage simulation of the plan's
user-facing section. Explicit only (`--tier=max`); the classifier never lands
here. Phases are `xhigh`'s, linked, never restated; the headings exist so
`tiers.hex-plan.max.counts` has identifiers to name.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.

## Phase 1: Discover (parallel, full)

As [`tier-xhigh.md` § Phase 1](tier-xhigh.md#phase-1-discover-parallel-full).

## Phase 2: Research (parallel, 5 axes — mandatory, one `competitive-research`)

As [`tier-xhigh.md` § Phase 2](tier-xhigh.md#phase-2-research-0-or-1-axis-3-when-asked),
with the `max` row of
[phases.md § Research](../hex-core/references/phases.md#research): 5
`researcher` workers; the gate's ranked candidates fill four axes, the fifth is
always focus `competitive-research`.

## Phase 3: Classify (sequential)

As [`tier-xhigh.md` § Phase 3](tier-xhigh.md#phase-3-classify-sequential).

## Phase 4: Design (architect only for a new one-way door)

As [`tier-xhigh.md` § Phase 4](tier-xhigh.md#phase-4-design-architect-only-for-a-new-one-way-door).

## Phase 5: Decompose (sequential)

As [`tier-xhigh.md` § Phase 5](tier-xhigh.md#phase-5-decompose-sequential).

## Phase 6: Review (parallel panel + every adversary + simulators)

As [`tier-xhigh.md` § Phase 6](tier-xhigh.md#phase-6-review-one-reviewer-panel--cross-model-for-a-new-one-way-door-or-when-asked),
with the `max` row of
[phases.md § Review](../hex-core/references/phases.md#review): naming `max` is
the user's ask, so the panel and cross-model review always run, with every
configured adversary and 4 `simulator` workers added to the Round 1 batch.
The handoff carries `Tier: max`, the axes that ran and the adversary count.
