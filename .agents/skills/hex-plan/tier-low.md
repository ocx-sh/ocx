# Tier: low

Inline plan for **trivial two-way-door** changes: one file, at most 30 lines
([`classify.md`](classify.md#tier-signal-table)). **Zero spawns: the
orchestrator writes the one-pipeline plan itself.** Anything Discover shows to
be larger stops and re-runs as `/hex-plan medium <target>`.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The phase text is in [`phases.md`](../hex-core/references/phases.md); this
file keeps only what differs at `low`.

## Phase 1: Discover (inline)

[phases.md § Discover](../hex-core/references/phases.md#discover), `low` row. No explorer.

**Gate**: the one file is identified and the change fits the `low` row.

## Phase 2: Research (skip)

[phases.md § Research](../hex-core/references/phases.md#research).

## Phase 3: Classify (inline)

[phases.md § Classify](../hex-core/references/phases.md#classify), `low` row.

## Phase 4: Design (inline)

[phases.md § Design](../hex-core/references/phases.md#design), `low` row.

## Phase 5: Decompose (inline)

One pipeline of one step, filled from the template: the one expected file, no
contract wave, no marks. The Status block carries `Tier: low` and
`- Tier-grammar: 5` ([`SKILL.md`](SKILL.md#the-plan-artifact)).

**Gate**: `hex plan lint <plan> --json` reports no error.

## Phase 6: Review (inline self-check)

[phases.md § Review](../hex-core/references/phases.md#review), `low` row. No
reviewer. When project context names a constitution, apply the
[constitution gate](../hex-core/references/protocol.md#constitution-gate)
inline.

**Gate**: the plan is ready for `/hex-execute`.

## Upkeep and handoff

[phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff),
then the handoff block of [`SKILL.md`](SKILL.md#handoff) with:

```
- Scope: trivial (one file)
- Tier: low
- Overlays: (none)
- Spawns: 0
```

The only artifact is the plan.
