# Overlay Axis Definitions

Overlays are single-axis adjustments layered on the tier
[`classify.md`](classify.md) chose. They let `auto` assemble a mixed config
(a `high` base that still delegates the architect for a weighty design)
without compound tier names. `classify.md` decides *when* an overlay fires;
this file defines *what each axis means*. The shared grammar is in
[`protocol.md`](../hex-core/references/protocol.md#overlay-grammar).

## Axis grammar (flag values)

Matches the [`SKILL.md`](SKILL.md) parser:

```
--architect=inline|on
--research=skip|1|3
--adversary / --no-adversary
```

## architect axis

Controls the Design phase.

| Value | Effect |
|---|---|
| `inline` | The orchestrator drafts the design in the plan artifact; no `architect` worker. Fine for two-way-door changes, and the only mode for a plan built from an accepted ADR. |
| `on` | An `architect` worker produces an ADR or system design. Its class is `deep` at every tier ([`models.md`](../hex-core/references/models.md)); a bump or a per-cell override in `hex.md › Preferences` is announced at the gate. Mandatory only for a new one-way-door decision no accepted ADR covers. |

| Tier | architect default |
|---|---|
| low, medium | `inline` |
| high, xhigh | `inline`; `on` for a new one-way-door decision no accepted ADR covers |
| max | as `xhigh` |

## research axis

Controls the Research phase worker count.

| Value | Effect |
|---|---|
| `skip` | No `researcher`. The orchestrator may check project context inline. |
| `1` | One `researcher` on the single most relevant axis (technology, patterns or domain). |
| `3` | Three `researcher` workers in parallel: technology, patterns, domain. |

Defaults: low and medium `skip`; high and xhigh `0–1`; max `5` (explicit tier,
one axis `competitive-research`). Research is never repeated: a plan built from
an accepted ADR, or whose topic already has a persisted research artifact,
runs `skip`. `3` is the user's to ask for (`--research=3`, or an explicit
`xhigh` tier). The researcher's class is `standard` at every tier; literal
models and per-role overrides live in `hex.md › Preferences`, never in a flag.

## adversary axis (plan-artifact scope)

Whether the configured cross-model adversary reviews the plan file, once, in
`plan-artifact` scope, launched last in the Round 1 batch. The skill name, the
scopes, the one-shot rule, the 4-way triage and the skip behaviour are the
[adversary contract's](../hex-core/references/adversary.md#adversary-contract);
`/hex-execute` runs the same skill in `code-diff` scope later. It runs only
when the plan carries a new one-way-door decision no accepted ADR covers, or
the user asks.

| Tier | adversary default |
|---|---|
| low | `off`; an explicit `--adversary` runs it alone |
| medium | `off` |
| high | `off`; auto-on when `classify.md` fires `adversary=on`; explicit via `--adversary` |
| xhigh | as `high`; `on` too when the user named the tier |
| max | `on`, **every** entry of a list-valued `adversary` key in the Round 1 batch; below `max` the first entry only |

## Precedence

User flags override classifier-inferred overlays, which fold in `hex.md ›
Preferences` hints on top of the tier baseline; later wins
([spawn-selection precedence](../hex-core/references/protocol.md#spawn-selection-precedence)).
When `classify.md` infers `architect=on` and the user passes
`--architect=inline`, the user wins. `tiers.hex-plan.<tier>.overlays` sets a
per-project default for an axis: it rewrites the axis's tier baseline (a
layer-1 rewrite, not a hint,
[`config.md` § tiers](../hex-core/references/config.md#tiers)), below any user
flag. [`SKILL.md`](SKILL.md) step 6 prints the resolved config with each
axis's source.
