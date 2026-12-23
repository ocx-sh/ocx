# Tier: xhigh

The full treatment for **one-way-door-high** work: a new module or package, a
breaking API, a protocol or storage-layout change. When the plan carries a new
one-way-door decision no accepted ADR covers, it adds an architect with an ADR,
the review panel and the cross-model plan review. Three-axis research runs only
when the user asks (this tier named explicitly, or `--research=3`). A plan
built from an accepted ADR never re-runs research or an architect on that
ADR's decisions.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `xhigh`. The meta-plan gate always blocks at
this tier ([`SKILL.md`](SKILL.md#5-meta-plan-gate-the-single-approval-point)).

## Phase 1: Discover (parallel, full)

[phases.md § Discover](../hex-core/references/phases.md#discover), `xhigh` row; the
shape of `high`, in one concurrent batch.

**Gate**: a full architecture map is produced; every prior decision record in
the domain is enumerated.

## Phase 2: Research (0 or 1 axis; 3 when asked)

[phases.md § Research](../hex-core/references/phases.md#research), `xhigh` row.
The three axes are technology and tools, design patterns, domain knowledge.

## Phase 3: Classify (sequential)

[phases.md § Classify](../hex-core/references/phases.md#classify), `xhigh` row.

## Phase 4: Design (architect only for a new one-way door)

[phases.md § Design](../hex-core/references/phases.md#design), `xhigh` row:
1 `architect` only for a new one-way-door decision no accepted ADR covers; it
produces an ADR and, when scope warrants, a system-design doc. A plan built
from an accepted ADR designs inline and cites it.

## Phase 5: Decompose (sequential)

As [`tier-high.md` § Phase 5](tier-high.md#phase-5-decompose-sequential). At
this tier the pipeline cut is itself a design output: a cross-area change that
decomposes into one pipeline usually means the boundaries were cut as feature
slices, or no contract was fixed up front. Re-cut before shipping the plan.

**Gate**: as `high`.

## Phase 6: Review (one reviewer; panel + cross-model for a new one-way door or when asked)

[phases.md § Review](../hex-core/references/phases.md#review), `xhigh` row. The
mechanical `C-`/`S-` coverage check has no exceptions at this tier. If the
adversary produces no review, take the
[graceful skip](../hex-core/references/adversary.md#graceful-skip) and surface
it in the handoff.

**Gate**: the plan is ready for `/hex-execute`; panel and cross-model deferred
findings, when they ran, are documented.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff).
