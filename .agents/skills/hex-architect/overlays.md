# Overlay Axis Definitions

Overlays are single-axis adjustments layered on the tier
[`classify.md`](classify.md) chose. `classify.md` decides *when* an overlay
fires from signals; this file defines *what each axis means* and how it
changes the pipeline. The shared grammar is in
[`protocol.md`](../hex-core/references/protocol.md#overlay-grammar).

## Axis grammar (flag values)

Matches the [`SKILL.md`](SKILL.md) parser:

```
--research=skip|1|3
--axes=<comma-separated>
--adversary / --no-adversary
--artifact=inline|adr|system-design
```

## research axis

Controls the Research phase worker count. The count is set here; **which**
axes run is a gate interaction, not a flag default
([`SKILL.md`](SKILL.md) step 4).

| Value | Effect |
|---|---|
| `skip` | No `researcher`. The orchestrator may check project context or a docs tool inline. |
| `1` | One `researcher` on the axis picked at the gate from [`classify.md`](classify.md)'s ranked candidates (plain approval: the top-ranked one). |
| `3` | Three `researcher` workers in parallel, one per axis picked at the gate (plain approval: the top 3). Only when the user asks. |

Defaults: low and medium `skip`; high `1`; xhigh `1`, or `3` when the user
named the tier; max `5` (mandatory, one axis `competitive-research`). Research
is never repeated: an axis an unexpired research artifact covers, or whose
decision an accepted ADR settles, counts as run and launches no `researcher`.
`--research=3` at `high` widens research alone; the rest of the tier stays.
`--axes=<a,b,c>` names the axes and bypasses the picker; the gate still shows
them for confirmation. Names beyond the resolved count are dropped with a
note; fewer fall back to classifier candidates. The researcher's class is
`standard` at every tier ([`models.md`](../hex-core/references/models.md));
literal models live in `hex.md › Preferences`, never in a flag.

## adversary axis (plan-artifact scope)

Whether the configured cross-model adversary reviews the **design artifact**
(the ADR, or the ADR and system-design doc), once, in `plan-artifact` scope,
launched last in the Round 1 panel batch. It is distinct from the adversarial
design panel (in-harness `reviewer` seats, a tier baseline). The skill name,
the scopes, the one-shot rule, the 4-way triage and the skip behaviour are the
[adversary contract's](../hex-core/references/adversary.md#adversary-contract);
`/hex-execute` runs the same skill in `code-diff` scope later.

| Tier | adversary default |
|---|---|
| low | `off`; an explicit `--adversary` runs it alone |
| medium | `off` (two-way door: cost outweighs value) |
| high | `off`; auto-on when [`classify.md`](classify.md) fires `adversary=on` for one-way-door signals; explicit via `--adversary` |
| xhigh | `on`: a default part of the flow; a skip is surfaced prominently |
| max | `on`, **every** entry of a list-valued `adversary` key in the Round 1 batch; below `max` the first entry only |

A discussion dossier does not turn the adversary on by itself; the signals in
this table do.

## artifact axis

| Value | Effect |
|---|---|
| `inline` | Trade-off table and recommendation in the conversation and the handoff block; no file. |
| `adr` | An ADR at the convention-resolved location ([`SKILL.md`](SKILL.md#the-design-artifact)). |
| `system-design` | A fuller section (C4 levels, NFR detail, migration plan) **in addition to** the ADR, for high-blast-radius or new-module decisions. |

| Tier | artifact default |
|---|---|
| low | `inline` (a decision note in the handoff; never an ADR) |
| medium | `inline`; an ADR only when the user asks (`--artifact=adr`) |
| high | `adr` |
| xhigh | `adr`, plus `system-design` when `classify.md`'s cross-area, external-contract or new-module signal fires |
| max | `adr` and `system-design`, both mandatory |

## Precedence

User flags override classifier-inferred overlays, which fold in `hex.md ›
Preferences` hints on top of the tier baseline; later wins
([spawn-selection precedence](../hex-core/references/protocol.md#spawn-selection-precedence)).
When `classify.md` infers `adversary=on` and the user passes `--no-adversary`,
the user wins. `tiers.hex-architect.<tier>.overlays` sets a per-project default
for an axis: it rewrites the axis's tier baseline (a layer-1 rewrite, not a
hint, [`config.md` § tiers](../hex-core/references/config.md#tiers)), below any
user flag. [`SKILL.md`](SKILL.md) step 5 prints the resolved config with each
axis's source.
