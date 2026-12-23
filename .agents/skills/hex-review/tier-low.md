# Tier: low

Inline review for **trivial** diffs: one file, at most 30 lines, no structural
marker, or a docs-only delta of any size
([`classify.md`](classify.md#tier-metric-table)). **Zero spawns and no finder:
the orchestrator reads the diff itself** (`adr_0017`). The adversarial stance
stays; the seat count is none. Anything the read reveals to be larger stops and
re-runs as `/hex-review medium <target>`.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.

## Phase 1: Discover (inline, no worker)

Run `hex review gates` over the range
([`SKILL.md` § The review call](SKILL.md#the-review-call), step 1): the gates
run at every tier. Read the diff and the one area's quality rules (project
context, cached in `hex.md › Pointers`).

**Gate** - the gate findings, the diff and its rules are loaded.

## Phase 2: Stage 1 — Correctness (inline)

Review the diff against the `spec` and `quality` sections of
[`checklist.md`](../hex-core/references/checklist.md#composition): every item
answered, verified or not applicable with the reason. Record each finding,
the gates' included, with `hex review add` (`source: seat:inline`, passing
`--ledger`, `--call` and `--round` as the other tiers do), graded and classified
actionable or deferred, with a `file:line` and a remediation.

**Gate** - every checklist item is answered.

## Phase 3: Stage 2 — skipped

## Phase 4: Root-cause analysis — skipped

## Phase 5: Cross-model — skipped

`adversary: off`. An explicit `--adversary` runs the configured skill once,
alone, read-only, under the
[adversary contract](../hex-core/references/adversary.md#adversary-contract); its
findings are triaged and reported, not fixed. A skip is the
[graceful skip](../hex-core/references/adversary.md#graceful-skip). Otherwise log
`Cross-model review skipped: tier=low default`.

## Phase 6: Verdict & Output

Run `hex review verdict` with `--ledger`, `--call` and `--round`
([`SKILL.md`](SKILL.md#the-review-call), step 7) and print the report of [`SKILL.md`](SKILL.md#the-review-report) with
`### Stage 1 - Correctness`, `### Convergence` and `### Fold-Back` when the
target traces to a plan, and `### Deferred Findings`. No severity tags.

**Gate** - the report is presented. No commits.

## Upkeep and handoff

Run upkeep ([`SKILL.md`](SKILL.md#upkeep)) and emit the handoff of
[`SKILL.md`](SKILL.md#handoff) with `Scope: trivial (one file, or docs-only)`,
`Tier: low` and `Overlays: breadth=minimal, rca=off, adversary=off`. For
actionable findings: `/hex-execute low "apply low-tier review findings"`.
