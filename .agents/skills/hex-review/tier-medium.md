# Tier: medium

Minimal review for **two-way-door** diffs: a flag or option change, a doc
edit, a fixture, a single-area tweak of at most 3 files. One finder pass or
one reviewer, plus the adversary; no Stage 2 and no root-cause analysis.

`Read` this file from [`SKILL.md`](SKILL.md) after the config is announced.
The shared flow is [`SKILL.md` § The review call](SKILL.md#the-review-call).

**Engine.** With a finder, the call runs with the key's `high` argument
string; its hex seat and the adversary take the place of Phases 2 and 5
below, and the report prints `### Findings`. Without one (or after
`Finder skipped: <reason>`), run the phases below.

## Phase 1: Discover (inline, no worker)

Run `hex review gates`. Match the changed paths against the project's own
area boundaries (`hex.md › Pointers`,
[`memory.md`](../hex-core/references/memory.md#the-three-sections)) and read
that area's quality rules directly.

**Gate** - the gate findings are in hand and the area's rules are loaded.

## Phase 2: Stage 1 — Correctness (single reviewer)

Launch **1** `reviewer` (focus `spec`, phase `post-implementation`) on the
diff, `standard`. Its brief carries the composed `spec` and `quality` sections
of [`checklist.md`](../hex-core/references/checklist.md#composition), so one
seat does both jobs a larger tier splits: contract compliance, and quality
(naming, style, tests, duplication). When the target traces to a plan it also
runs the [convergence check](../hex-core/references/loop.md#convergence-contract)
against the plan's ids. One pass covers the Stub, Specify and Implement
trajectory at this size.

**Gate** - the reviewer is done; every finding is classified.

## Phase 3: Stage 2 — skipped

`breadth=minimal`: no security, performance, docs, architect or researcher
perspective. A signal the classifier missed (a dependency manifest hidden in a
doc-looking diff) stops the run: re-run as `/hex-review high <target>`, because
a silent upgrade skips the gate.

## Phase 4: Root-cause analysis — skipped

`rca: off`. A systemic-smelling finding is deferred with a reason; a human can
escalate to `/hex-review high`.

## Phase 5: Cross-model

`adversary: on`, scope `code-diff` or `plan-artifact`, in the same batch as
Phase 2 ([`SKILL.md`](SKILL.md#the-review-call), step 3). A skip is the
[graceful skip](../hex-core/references/adversary.md#graceful-skip).

## Phase 6: Verdict & Output

`hex review verdict`, then the report of
[`SKILL.md`](SKILL.md#the-review-report) with `### Stage 1 - Correctness`
(or `### Findings`), `### Convergence` and `### Fold-Back` for a plan
target, `### Cross-Model Adversarial` and `### Deferred Findings`. No Stage 2
or root-cause section; no severity tags.

**Gate** - the report is presented. No commits.

## Upkeep and handoff

Run upkeep ([`SKILL.md`](SKILL.md#upkeep)), then the handoff of
[`SKILL.md`](SKILL.md#handoff) with `Scope: small (two-way door)`,
`Tier: medium` and `Overlays: breadth=minimal, rca=off, adversary=on`. For
actionable findings: `/hex-execute "apply medium-tier review findings"`.
