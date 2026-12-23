# Tier: max

**Everything in [`tier-xhigh.md`](tier-xhigh.md), plus three additions**
(`adr_0017`): every configured adversary, one more researcher in the Stage 2
batch, and usage simulation in its own report section. Explicit only:
`--tier=max`, or a plan whose Status says `Tier: max`; the classifier never
lands here. Phases are `xhigh`'s, linked and not restated; the headings exist
so `tiers.hex-review.max.counts` has identifiers to name.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
With a finder, the call uses the key's `xhigh` argument string, as at `xhigh`,
and runs **every** configured adversary in the batch.

## Phase 1: Discover (inline, no worker)

As [`tier-xhigh.md` § Phase 1](tier-xhigh.md#phase-1-discover-inline-no-worker).

## Phase 2: Stage 1 — Correctness (parallel, 2 workers)

As [`tier-xhigh.md` § Phase 2](tier-xhigh.md#phase-2-stage-1--correctness-parallel-2-workers).

## Phase 3: Stage 2 — Adversarial panel (parallel, every adversary + simulators)

As [`tier-xhigh.md` § Phase 3](tier-xhigh.md#phase-3-stage-2--adversarial-panel-parallel-up-to-6-workers),
widened:

- **every configured adversary** launches last in the batch, one call per
  entry of a list-valued `adversary` key, each under its own bound
  ([adversary contract](../hex-core/references/adversary.md#adversary-contract)); one
  configured entry announces `max: 1 adversary configured`;
- **one more `researcher`** (focus `ecosystem`, known-pitfall framing), input
  to the `pitfalls` section;
- **4 `simulator` workers** in artifact mode, one per shipped pattern plus one
  per project `.agents/workers/simulator-<pattern>.md`, each in its own
  scratch worktree off the target
  ([`simulator.md`](../hex-core/references/workers/simulator.md)). The scratch
  worktrees lie outside the reviewed tree and are the only exception to
  read-only seats. Simulators run on the finder path too; their findings enter
  the ledger as `seat:simulator`.

## Phase 4: Root-cause analysis (`rca=on`, all findings above Suggest)

As [`tier-xhigh.md` § Phase 4](tier-xhigh.md#phase-4-root-cause-analysis-rcaon-all-findings-above-suggest).

## Phase 5: Cross-model pass (every adversary)

As [`tier-xhigh.md` § Phase 5](tier-xhigh.md#phase-5-cross-model-pass), triaging
the **union** of every adversary's return; a finding two adversaries raise is
one finding with two sources (`hex review dedup`).

## Phase 6: Verdict & Output

As [`tier-xhigh.md` § Phase 6](tier-xhigh.md#phase-6-verdict--output), the
report gaining one section after Stage 2:

```markdown
### Usage simulation
[per pattern: succeeds unaided | with friction | fails, then the findings
with repro; reported, never fixed]
```

## Upkeep and handoff

As [`tier-xhigh.md` § Upkeep and handoff](tier-xhigh.md#upkeep-and-handoff),
with `Tier: max` and the number of adversaries that ran.
