# Tier: xhigh

The full adversarial treatment for **one-way-door-high** diffs: more than 15
files, a new package or module, a breaking API, cross-area changes, a
security-sensitive path, or a `breaking-change` or `epic` label. It adds
`architect` and `researcher` to the panel, applies Five Whys above Suggest,
and surfaces a skipped adversary prominently.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The shared flow is [`SKILL.md` § The review call](SKILL.md#the-review-call).
Outside loop mode the gate of [`SKILL.md`](SKILL.md#5-meta-plan-gate-the-single-approval-point)
blocks for approval at this tier: the preview catches a misclassification
before an expensive launch.

**Engine.** With a finder, the call runs with the key's `xhigh` argument
string; the finder and the adversary take the place of Phases 2, 3 and 5, the
hex seat grades, and Phases 4 and 6 still apply. Without a finder
(or after `Finder skipped: <reason>`), run every phase below.

## Phase 1: Discover (inline, no worker)

Run `hex review gates`. Map **every** touched area, adjacent areas that a
cross-cutting change might affect included. Read the quality rules of each
area and language, and any ADR, plan or research record in the artifact home
that covers the diff's topic: a diff that contradicts a recorded decision is a
finding.

**Gate** - the area map is complete; relevant decision records are listed.

## Phase 2: Stage 1 — Correctness (parallel, 2 workers)

As [`tier-high.md` § Phase 2](tier-high.md#phase-2-stage-1--correctness-parallel-2-workers),
with the `quality` seat checking that Specify-phase tests cover edge cases,
boundaries, concurrent access and failure modes. Flag any implemented
behaviour with no test or design-record anchor.

**Gate** - both reviewers are done; findings and convergence gaps are classified.

## Phase 3: Stage 2 — Adversarial panel (parallel, up to 6 workers)

Launch in one batch, plus any role a `perspectives.always` rule adds:

- `reviewer` (focus `quality`; focus `user-feedback` instead when the diff
  touches a user-facing surface).
- `reviewer` (focus `security`), `reviewer` (focus `performance`) and
  `doc-reviewer`: always at this tier.
- `architect`: boundary respect, dependency direction, trade-off honesty;
  checks the diff against any ADR covering the area.
- `researcher` (focus `competitive-research`, grounded in the project's
  product knowledge): how do comparable tools solve this, is the algorithm
  current, is a known pitfall unaddressed? Skip it for a diff with no
  algorithmic change (a content judgement, not a cap accommodation).
- the **adversary**, last in the batch, triaged in Phase 5.

The `architect` brief carries the `architecture` checklist section, the
`researcher` the `pitfalls` section
([`checklist.md`](../hex-core/references/checklist.md#composition)). Peak
concurrency is 6; a lower `hex width` batches the stage, and a seat
displaced by merge rule 6 is named in the announce block
([`config.md` § Merge rules](../hex-core/references/config.md#merge-rules)).

**Gate** - every perspective is done.

## Phase 4: Root-cause analysis (`rca=on`, all findings above [Suggest](../hex-core/references/severity.md#finding-severity))

As [`tier-high.md` § Phase 4](tier-high.md#phase-4-root-cause-analysis-rcaon-blockhigh-findings),
for every open Block, High and Warn finding, adding `**Related findings**` for
those sharing a root. Cluster findings that trace to one cause (three findings
from a missing cancellation guard are one pattern).

**Gate** - RCA is complete above Suggest; clusters are noted.

## Phase 5: Cross-model pass

As [`tier-high.md` § Phase 5](tier-high.md#phase-5-cross-model-pass-adversary).
A skipped pass is surfaced in the Summary, not only logged: the reader must
know one review layer was missed
([graceful skip](../hex-core/references/adversary.md#graceful-skip)).

**Gate** - triage is complete, or the skip is surfaced.

## Phase 6: Verdict & Output

`hex review verdict`, then the report of
[`SKILL.md`](SKILL.md#the-review-report). Panel path: `### Stage 1` as at
`high`, and `### Stage 2 — Adversarial panel` with Quality, Security,
Performance, Documentation, Architecture and SOTA / technical soundness. Then
`### Convergence`, `### Fold-Back`, `### Cross-Model Adversarial`,
`### Root-Cause Analysis` (clusters with systemic fixes) and
`### Deferred Findings`. The Summary states whether the cross-model pass ran or
was skipped (with the reason), any architect-flagged boundary or ADR concern,
and any SOTA gap.

Severities follow [`severity.md`](../hex-core/references/severity.md#finding-severity),
which grades an architect-flagged boundary violation, a breaking change without
a migration note and a systemic cause behind 3 or more findings as Block.

**Gate** - the report is presented. No commits.

## Upkeep and handoff

Run upkeep ([`SKILL.md`](SKILL.md#upkeep)), then the handoff of
[`SKILL.md`](SKILL.md#handoff) with `Scope: large (one-way door, high)`,
`Tier: xhigh` and `Overlays: breadth=adversarial, rca=on, adversary=on`. For
actionable findings: `/hex-execute <plan path> "apply xhigh-tier review
findings"`, or without a tracked plan `/hex-execute "apply xhigh-tier review
findings"`. A SOTA gap or architectural concern that needs its own record:
`/hex-architect "propose an ADR for <concern>"`.
