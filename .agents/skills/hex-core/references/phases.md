# Shared phases of /hex-plan and /hex-architect

The one source for the phase text `/hex-plan` and `/hex-architect` share.
Each of their `tier-<tier>.md` files keeps its `## Phase N:` headings (the
config reader names workers by those identifiers) and, under each, links one
section here plus what differs at that tier. A workflow fork is a copy of a
tier file placed elsewhere, so every link there names its section
("phases.md § Discover"): a fork still says which section to follow.

In the tables, **plan** is `/hex-plan` and **architect** is `/hex-architect`.
A project's `tiers.<skill>.<tier>.counts` overrides any count below
([`config.md` § Merge rules](config.md#merge-rules)).

## Running a phase

- Run the workers of a phase at once, up to the width
  `hex width --kind free --items <n> --json` returns; run the rest in
  announced batches in declaration order, and hold the phase gate until the
  last batch returns. The announce block prints the planned width.
  ([`protocol.md` § Calling the spine](protocol.md#calling-the-spine)
  says how to call it.)
- Roles are indexed in [`workers.md`](workers.md); model classes are in
  [`models.md`](models.md) (`researcher` and `reviewer` run `standard`,
  `architect` runs `deep`). Load a persona only for a role in the resolved
  spawn set.
- A phase marked inline runs in the orchestrator, with no worker.
- A scope surprise (the work is larger than the tier) stops the run and
  re-runs it at the higher tier. A tier is never upgraded silently inside a
  run.
- Project rules, verification and artifact homes come from project context,
  cached in `hex.md › Pointers`; the homes are in `hex status --json`.
  Never assume a rule table.

## Discover

Discover runs at every tier. Identify the involved areas from the project's
own rules and structure. In parallel with the workers, read directly the
project rules for those areas and the prior plans, ADRs and research in their
homes, for overlap or conflict.

| Tier | plan | architect |
|---|---|---|
| low | inline: read the named file and its area's rules; a PR's file list is the scope | inline: read the file and the area's conventions; grep the nearest precedent (the same choice made elsewhere decides by itself) |
| medium | 1 `explorer` on the single area, no `architecture-explorer`; read the named code region | 1 `explorer` on the single area, no `architecture-explorer`; read any prior decision on similar ground |
| high | one batch: 1 `architecture-explorer` plus 2–4 `explorer`, one per involved area | 1 `architecture-explorer` on the area or areas the decision touches (module map, dependency graph, active patterns, reusable code) |
| xhigh, max | as high, with the rules of every area and every prior record in the domain | 1 `architecture-explorer` on every area touched (its dependency-graph step covers cross-module reach), plus all prior ADRs, plans and research of the domain |

- plan, forge: when the target is a PR or issue, its fetched context replaces
  a broad scan and a PR's file list is the explicit scope
  ([`forge.md`](forge.md#fetch-ladder)).
- plan, federation (medium and above): read any `Federation:` bullets under
  `hex.md › Pointers` with every other pointer. An `explorer` scoped to a
  satellite's area reads that repo's rules by explicit `Read`: ambient
  context covers the lead only, and `--add-dir` does not load a satellite's
  `CLAUDE.md`. Without the bullets nothing changes.
- architect, optional tools (detect them once, at the start of Discover;
  none is required): a structured-reasoning tool for the trade-off matrix, a
  library-docs tool when a decision hinges on a dependency's current shape,
  the forge's lookup for a named issue or PR ([`forge.md`](forge.md#fetch-ladder)).
  Fall back to plain reasoning, the official docs site, or asking the user to
  paste the text.

Gate: the area is mapped, reusable code is identified, prior artifacts are
checked. At low, the file is identified and the change fits the `low` row
(plan) or the precedent is found or its absence noted (architect).

## Research

Research is never repeated. When an accepted ADR settles the topic, or an
unexpired research artifact covers the axis, launch no `researcher` for it
and cite the artifact. Findings longer than a paragraph persist as a research
artifact in the research home.

| Tier | plan | architect |
|---|---|---|
| low | skip | skip |
| medium | skip; log `Research: skipped — two-way door` in the plan header; the orchestrator may check project context inline | skip; log `Research: skipped — two-way door` in the record header; the orchestrator may check a docs tool inline when an option involves an external library or API |
| high | 0–1 `researcher` on the one most relevant axis (technology, patterns or domain), paired with an explorer's output | 0–1 `researcher` on the axis chosen at the gate (plain approval takes the top-ranked candidate), paired with the `architecture-explorer`'s output |
| xhigh | as high; 3 axes (technology and tools, design patterns, domain, grounded in project context, not assumed) only when the user asked, by naming the tier or `--research=3` | as high; 3 gate-chosen axes (default: the top 3 candidates) only when the user asked, by naming the tier or `--research=3` |
| max | 5: four axes plus one `competitive-research` | 5: four gate-ranked axes plus one `competitive-research` |

- An inline check that shows the work is not a two-way door stops the run and
  re-runs it higher.
- The product knowledge named in `hex.md › Pointers` (research keywords,
  comparable tools) seeds axis choice and search terms. A researcher on the
  product or competitive axis runs focus `competitive-research`
  ([`workers/researcher.md`](workers/researcher.md)).
- Each researcher returns an opinionated recommendation with trend analysis,
  adoption signals and citations; from xhigh up, persist each as an artifact.
- `--research=3` at `high` widens research alone; the rest of the tier stays.
- architect, dossier: the per-axis skip rules are in
  [`tier-high.md` § Phase 2](../../hex-architect/tier-high.md#phase-2-research-1-axis-gate-selected).

Gate: findings persisted, or a note `skipped — covered by <artifact>` or `no
new signals`; adoption trends and recent work are checked, at 0–1 axis as
well as three; at three axes, state of the art and adoption are checked on
all. The architect gate also records each axis with its source (classifier
default or user pick).

## Classify

Record scope and reversibility in the plan or record header. If Discover
shows a larger scope, stop and re-run at the higher tier. If the tier's
classification fails (a medium change at xhigh), downgrade and re-run (architect at xhigh: as `/hex-architect high`). Formats
follow the project's documented conventions; the `/hex-init` templates are the
fallback.

| Tier | plan | architect |
|---|---|---|
| low | one line: two-way, one file, why `low` holds | one line: two-way, one file, no contract, why `low` holds |
| medium | confirm two-way scope inline; a public surface, stored format or protocol means re-run as `high` | confirm two-way and single-area inline; an external contract, stored format or cross-area reach means re-run as `high` |
| high | small (1–3 days) / two-way: plan. medium (1–2 weeks) / one-way (medium): plan plus ADR, only for a boundary decision no accepted ADR covers. large (2+ weeks) / one-way (high): re-run as `xhigh`; the bands define the handoff's `Scope: small|medium|large` | small / two-way: inline note only (should have been `medium`). medium / one-way (medium): ADR. large / one-way (high): re-run as `xhigh` |
| xhigh, max | confirm one-way-door high; artifacts: the plan, an ADR when a new one-way door has no accepted ADR (else cite it), persisted research | confirm one-way-door high; artifacts: the ADR (mandatory), a system-design doc when blast radius is cross-area or an external contract, persisted research |

Gate: scope, reversibility and the required artifacts are listed in the
header.

## Design

| Tier | plan | architect |
|---|---|---|
| who | inline, citing the accepted ADR when there is one; a `deep` `architect` worker only for a new one-way door no accepted ADR covers (high, xhigh) | inline at low and medium; from high, 1 `architect` worker (`deep`), always, producing the ADR |
| low | one paragraph: what changes, the requirement ID, the acceptance criterion each test asserts | two options, one weighted criterion each way, a recommendation, the precedent it follows; grep any claim about existing code before asserting it |
| medium | component contracts, one action → outcome scenario, error taxonomy, edge cases; a trade-off is one sentence | component sketch, one-line NFR touch, trade-off table of at least 2 options, how to undo it and at what cost |
| high | contracts, scenarios with error cases, error taxonomy with remediation guidance, edge cases, a trade-off analysis of at least 2 options (weighted criteria, risks, reversibility, a recommendation with rationale) | the contents [SKILL.md § The design artifact](../../hex-architect/SKILL.md#the-design-artifact) lists, plus a C4 sketch (Context, Container, Component) |
| xhigh | high, plus at least 3 options (an inline design cites the ADR's analysis) and a migration or rollout plan (existing code, data and users move without breakage, or with explicit breakage communicated) | high, plus at least 3 options, a migration or rollout plan, and full C4 where the decision warrants it |
| max | as xhigh | as xhigh; the system-design doc is mandatory |

- A downward override of the `architect` row is honored and announced loudly
  ("a new one-way door recommends a delegated architect — running inline per
  user flag").
- When project context names a constitution, check the design against it and
  record every deviation ([constitution gate](protocol.md#constitution-gate)):
  in the plan's Constitution Deviations table (plan), or in the ADR's
  Architectural Conventions entry (architect). At xhigh and above an ADR that
  violates it without a recorded row is incomplete.
- Write design artifacts to their convention-resolved homes.

Gate: the contracts are testable, so a tester could write failing tests from
them without reading any code. xhigh adds: the design artifact is written
and, where due, the migration plan is present.

## Review

Run the [Review-Fix Loop](loop.md#the-review-fix-loop) in plan-artifact
scope: one round. Fix application, re-validation (only after a fixed Block
finding) and escalation follow that contract. Each artifact is reviewed once
across the chain.

| Tier | plan | architect |
|---|---|---|
| low | inline: answer the `spec` section of [`checklist.md`](checklist.md#composition) as your own reviewer (every requirement has an ID, every ID has a test, nothing unrequested; the template's sections present or deleted) | inline: challenge the recommendation as your own reviewer (is the rejected option dismissed fairly or only less familiar; does the choice contradict a rule of the area's conventions); fix inline |
| medium | 1 `reviewer` (focus `spec`, phase `post-stub`), one round, no panel, no adversary; the orchestrator edits the plan on actionable findings; only a Block finding earns one re-run | 1 `reviewer` (focus `quality`), one round: is the rejected option dismissed fairly; no panel, no adversary; same edit and re-run rule |
| high | 1 `reviewer` (focus `spec`, phase `post-stub`, `standard`); panel and adversary only for a new one-way door no accepted ADR covers, or when the user asks | two-way ADR: 1 `reviewer` (focus `spec`). One-way ADR, Round 1 together: `reviewer` `spec` (contracts testable, consistent), `reviewer` `quality` prompted adversarially (steelman each rejected option, NFR coverage complete), `reviewer` `security` only when the classifier fired the compliance or security signal or the Preferences name the area |
| xhigh | as high; panel and adversary also when the user named the tier | Round 1 as high's one-way case, plus a `researcher` gap check (missed pattern, known pitfall, state-of-the-art), `security` mandatory on the same condition; the adversary runs by default |
| max | as xhigh; panel and adversary always run | as xhigh |

- plan, panel (when it runs): `architect` (are the trade-offs honest, any
  boundary violated), `researcher` (a missed pattern, pitfall or
  state-of-the-art approach), beside the `reviewer`.
- plan, mechanical check by the `reviewer`: every `C-` and `S-` ID maps to at
  least one pipeline Scope cell and at least one test step; an uncovered ID
  is an actionable finding ([traceability IDs](protocol.md#traceability-ids)).
  For a plan built from an accepted ADR the reviewer checks the decomposition
  only (contracts testable, pipelines cut cleanly along contracts, steps sized
  for a fresh agent), never the ADR's decisions.
- architect, with a dossier: the `quality` reviewer's duty to steelman
  against the dossier's own `## Decisions` is mandatory (two-party agreement
  is unexamined, not evidence), and review is weighted up as
  [`tier-high.md` § Phase 5](../../hex-architect/tier-high.md#phase-5-review-adversarial-design-panel-bounded-loop)
  says.
- The cross-model adversary (when `adversary=on`, per `overlays.md`) launches
  last in the Round 1 batch, never after the panel, once, in `plan-artifact`
  scope on the artifact. Its findings are triaged and join the same fix
  application; the skip (its line labelled `Cross-model plan review skipped:
  <reason>`) is the [graceful skip](adversary.md#graceful-skip).
- max adds, to the Round 1 batch: every configured adversary (one call per
  entry of a list-valued `adversary` key, findings union-triaged), and 4
  `simulator` workers in design mode, one per shipped pattern plus one per
  project `.agents/workers/simulator-<pattern>.md`
  ([`workers/simulator.md`](workers/simulator.md)). Simulator findings that are
  actionable become proposed requirement IDs (plan) or proposed changes
  (architect), presented at the review gate and accepted or dropped by the orchestrator in the same single fix
  application; deferred ones are product questions in the handoff. The handoff
  carries `Tier: max`, the axes that ran and the adversary count.
- An unjustified constitution violation is an actionable finding, never waved
  through ([constitution gate](protocol.md#constitution-gate)).

Gate: the artifact is ready for handoff; panel and cross-model deferred
findings, where they ran, are documented.

## Upkeep and handoff

Run the [upkeep step](protocol.md#upkeep-step). plan: re-point any drifted
`hex.md › Pointers` entry and update `hex.md › Memory`; a perspective gap goes
to `hex.md › Memory` as a note for the next `/hex-init` run, never into
`hex.md › Preferences`. architect: re-point a drifted ADR location, and note in
`hex.md › Memory` any research axis that mattered enough to propose as a
Preferences hint at the next `/hex-init` run. Then emit the skill's handoff
block, filled with the tier's lines; the run ends with the three lines
`hex handoff --mode <skill> --json` returns.
