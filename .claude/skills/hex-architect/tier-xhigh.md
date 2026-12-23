# Tier: xhigh

The full treatment for **one-way-door-high** decisions: a public API shape, a
wire protocol, an auth-boundary redesign, a data-model migration with no
rollback. A mandatory architect, 0–1 research axis by default (3 user-selected
axes when the user named this tier), an adversarial design panel and a
cross-model design review as a default gate before handoff. Five phases, not
six: hex-architect never decomposes into executable tasks.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `xhigh`. The meta-plan gate always blocks at
this tier ([`SKILL.md`](SKILL.md#4-meta-plan-gate-the-single-approval-point)),
which confirms the research-axis selection before workers launch.

## Phase 1: Discover (single worker, full)

[phases.md § Discover](../hex-core/references/phases.md#discover), `xhigh` row:
1 `architecture-explorer` on every area the decision touches.

**With a dossier**, Phase 1 shrinks to the claim diff exactly as
[`tier-high.md` § Phase 1](tier-high.md#phase-1-discover-single-worker) defines
it. The delta is the residual ground: what the dossier does not cover is larger
here (every area touched, plus the whole domain's prior records), so the
shrink is marginal. The fast path's real saving at this tier is Phase 2's
skipped researchers; never promise a cheap Discover at `xhigh`.

**Gate**: a full architecture map is produced, or, with a dossier, the claim
diff covers every path the dossier names and the residual ground is explored;
every prior decision record in the domain is enumerated.

## Phase 2: Research (0-1 axis; 3 when the user asked)

[phases.md § Research](../hex-core/references/phases.md#research), `xhigh` row.
Default: 0–1 axis, as
[`tier-high.md` § Phase 2](tier-high.md#phase-2-research-1-axis-gate-selected).
**3** axes run only when the user asked (this tier named, or `--research=3`).
[`classify.md`](classify.md) proposes at least 3 ranked candidates; at the gate
the user **selects 3** (plain approval takes the top 3). Launch **3**
`researcher` workers in one batch and persist each result.

**With a dossier**, the per-axis skip of `tier-high.md` Phase 2 applies
unchanged; with 3 axes up to 3 independent skip announcements are possible, and
zero researchers is a legitimate outcome.

**Gate**: every selected axis either persisted an artifact or was announced
skipped with its cited dossier source; axis choices are recorded with their
source.

## Phase 3: Classify (sequential)

[phases.md § Classify](../hex-core/references/phases.md#classify), `xhigh` row.

## Phase 4: Reason & Design (architect mandatory, ADR + system-design)

[phases.md § Design](../hex-core/references/phases.md#design), `xhigh` row.
Launch **1** `architect` (`deep`); a downward override is honored and
announced. Produce the ADR and, when scope warrants, the system-design doc.

**Gate**: the ADR (and system-design doc, when produced) is written, the
migration plan is present, and the contracts are testable.

## Phase 5: Review (adversarial design panel + mandatory cross-model)

[phases.md § Review](../hex-core/references/phases.md#review), `xhigh` row. The
cross-model design review is a default part of this tier's flow; a skip is
the [graceful skip](../hex-core/references/adversary.md#graceful-skip), its
line labelled `Cross-model design review skipped: <reason>`, surfaced in the
handoff.

**Gate**: the design artifact is ready for handoff; panel and cross-model
deferred findings are documented.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff).
