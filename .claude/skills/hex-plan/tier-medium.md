# Tier: medium

Minimal plan for **two-way-door** changes: a flag or option, a doc edit, a
fixture, a single-area tweak of at most 3 files. Fewer workers, less research;
the plan stays contract-first.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `medium`.

## Phase 1: Discover (single worker)

[phases.md § Discover](../hex-core/references/phases.md#discover), `medium` row: 1 `explorer`.

**Gate**: the code region is mapped and reusable utilities are identified.

## Phase 2: Research (skip)

[phases.md § Research](../hex-core/references/phases.md#research), `medium` row.

## Phase 3: Classify (inline)

[phases.md § Classify](../hex-core/references/phases.md#classify), `medium` row.

## Phase 4: Design (inline)

[phases.md § Design](../hex-core/references/phases.md#design), `medium` row. No `architect` worker.

## Phase 5: Decompose (inline)

One pipeline: a few ordered steps (possibly one for at most 3 files), each a
Stub → Specify → Implement brief; no contract wave, no marks
([`SKILL.md`](SKILL.md#the-plan-artifact)). The Parallelization section is
still required; the 3-file scope is its justification, and the "Shippable
after wave" line is exempt because the sole pipeline is the shippable unit.

**Federation.** When `hex.md › Pointers` carries `Federation:` bullets and the
target lies in a satellite, offer that satellite's key in the pipeline's
`Repo` column and add the mandatory integration pipeline row; the plan then
holds more than one pipeline and disjointness is keyed on `(Repo, path)`.
`/hex-plan` proposes the column only: it never runs the execution pre-flight
and never writes into a satellite.

**Gate**: `hex plan lint <plan> --json` reports no error.

## Phase 6: Review (single reviewer, single pass)

[phases.md § Review](../hex-core/references/phases.md#review), `medium` row.
The same reviewer applies the
[constitution gate](../hex-core/references/protocol.md#constitution-gate)
when project context names a constitution.

**Gate**: the plan is ready for `/hex-execute`.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff) with:

```
- Scope: small (two-way door)
- Tier: medium
- Overlays: (none)
```

The only required artifact is the plan. No ADR or research artifact at this
tier: if the work called for one, the classifier should have picked a higher
tier; re-run.
