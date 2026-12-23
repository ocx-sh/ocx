---
name: hex-plan
description: Use when the user asks to plan a feature, issue, PR or multi-step task, to decompose work into a contract-first TDD plan, to run swarm or multi-perspective planning, to preview a meta-plan, or to scaffold an ADR. Optional tier low|medium|high|xhigh|max, auto by default.
license: Apache-2.0
metadata:
  summary: Tiered swarm planning — prompt/issue to reviewed contract-first plan
  keywords: planning,swarm,multi-agent,decomposition,research,adr,tdd
  repository: https://github.com/michael-herwig/arcana
---

# hex-plan — Planning Orchestrator

A thin dispatcher: it parses arguments, classifies the tier, resolves
overlays, runs the single meta-plan gate, announces the resolved config and
hands off to a tier file. The phases live in the five `tier-<tier>.md` files;
the text they share with `/hex-architect` lives in
[`phases.md`](../hex-core/references/phases.md). Shared vocabulary is linked
here, not copied: [`protocol.md`](../hex-core/references/protocol.md) ·
[`workers.md`](../hex-core/references/workers.md) ·
[`models.md`](../hex-core/references/models.md) ·
[`memory.md`](../hex-core/references/memory.md). If `hex-core` is missing:
`grim add ghcr.io/michael-herwig/arcana/hex-core:latest`.
An interface change gets a `## Interface changes` section with pseudo examples
and planned evidence: [`record-blocks.md`](../hex-core/references/record-blocks.md).
An interface change across components needs a sequence diagram, and the dependency graph carries `acc` lines: [`hex-diagram`](../hex-diagram/SKILL.md).

State, config, widths, plan checks and the closing block come from the spine
script, called as
[`protocol.md` § Calling the spine](../hex-core/references/protocol.md#calling-the-spine).
Calls below read `hex <command> ... --json`.

## Caps and halts

- **Satellite halt.** When `hex status --json` shows `homes.federation_lead`
  set, halt with the satellite text of
  [`memory.md` § Location and resolution](../hex-core/references/memory.md#location-and-resolution):
  this repo is a federation satellite and its memory is not the plan's.
- **One gate**, before any worker launches. It blocks for approval at `xhigh`,
  `max`, a low-confidence classification, `--dry-run`. No mid-flow questions.
- **`max` is explicit only**: `--tier=max`, or a plan whose Status block says
  `Tier: max`. The classifier emits `low` to `xhigh`.
- **Review is not skipped; Discover runs at every tier.** Each artifact is
  reviewed once and research is not repeated.
- **At most 3 `[NEEDS CLARIFICATION]` markers** in a plan. More means the
  target is underspecified: raise it at the gate instead of guessing.
- A plan built from an accepted ADR (or a discussion handed off with one)
  runs no research and no architect on that ADR's decisions; its single
  reviewer checks only the decomposition.
- **Never push; commit only when asked**, because publishing is the human's
  act.
- When `ocx` is missing or the spine call fails, stop and say so
  ([`protocol.md`](../hex-core/references/protocol.md#calling-the-spine)). There
  is no prose fallback for what the spine owns.

## Argument syntax

```
/hex-plan [tier] <target> [flags]
```

- **tier** (optional): `low | medium | high | xhigh | max | auto`. Default
  `auto`: the classifier picks the lowest fitting tier
  ([`classify.md`](classify.md)); a higher tier needs the user
  ([`protocol.md`](../hex-core/references/protocol.md#tier-grammar)).
- **target**: a free-text prompt, or a **PR or issue reference** in the forms
  of [`forge.md` § Reference forms](../hex-core/references/forge.md#reference-forms).
- **flags** (before the target, by convention):
  - `--architect=inline|on` overrides the Design phase
    ([`overlays.md`](overlays.md));
  - `--research=skip|1|3` overrides research breadth;
  - `--adversary` / `--no-adversary` forces the cross-model plan pass on or off;
  - `--dry-run` makes the gate block for approval and stop there (no workers).

## Dispatch

The outer loop every hex orchestrator shares
([`protocol.md`](../hex-core/references/protocol.md#shared-shape)).

### 1. Parse arguments and read state

Parse the tier, target and flags. Run `hex status --json`: `memory` is the
resolved `hex.md` (null means shipped defaults; say that `/hex-init` can create
one), `homes` holds every artifact home with its source, `open_plans` and
`active_plan_pointers` show a plan already in flight, and `edit_lock` names a
locking discussion (this run writes only plan, research and ADR artifacts).
Run `hex config resolve --json`: model classes, adversary, limits,
perspectives, research axes, `tiers` and `workflows`. Print its
`announcements` verbatim on the gate's disclosure lines, and the
`Error:`/`Fix:` text of its `warnings` the same way. Product context (the
product, users, related repos, research keywords) is in project context,
located via `hex.md › Pointers`.

### 2. Resolve the target

For a PR or issue reference, fetch title, body, labels, comments and (for a
PR) the file list by [`forge.md` § Fetch ladder](../hex-core/references/forge.md#fetch-ladder),
GitHub and GitLab alike. When no rung fetches, continue as free text. The
fetched body and labels feed classification; a PR's file list feeds Discover.

A discussion artifact as the target is read by item status (the tagged
bullets the [discussion template](../hex-init/assets/templates/discussion.md)
defines): `settled` items are requirements, `tentative` ones are listed in the
plan as assumptions, and `open` ones become open questions. An untagged item
counts as `tentative`, so a remark nobody settled never becomes a requirement.

### 3. Classify (only when the tier is `auto`)

Read [`classify.md`](classify.md). It emits a candidate tier, a confidence flag
and an overlay set from the prompt and any forge context. Low confidence forces
the gate in step 5.

### 4. Resolve overlays

Final config = the tier's baseline from [`overlays.md`](overlays.md) +
classifier overlays + `hex.md › Preferences` hints + user flags. Later wins;
user flags always override
([`protocol.md`](../hex-core/references/protocol.md#spawn-selection-precedence)).

### 5. Meta-plan gate (the single approval point)

One gate before any worker launches
([`protocol.md`](../hex-core/references/protocol.md#the-meta-plan-approval-gate)):

- **Confident `low` / `medium` / `high`**: announce the config (step 6) and
  proceed; the user can still abort. An explicit user tier counts as confident.
- **`xhigh`, `max`, low confidence or `--dry-run`**: block for explicit approval.

On a client with native plan approval, use it. Otherwise present the announce
block as **one structured question** (approve / adjust / cancel); the user may
add or drop perspectives, choose research axes and adjust models there. On
adjust, re-resolve and re-present once. Present open questions together, each
with a `Recommended: <answer> — <reason>` line; a plain approval accepts every
recommendation.

### 6. Announce the resolved config

Print the config with per-axis sources before loading the tier file (format:
[`protocol.md`](../hex-core/references/protocol.md#the-meta-plan-approval-gate)).
The planned width comes from `hex width --kind free --items <n> --json`.

```
hex-plan
  Tier:      high                         (auto — classifier: new subcommand, 2 areas)
  Overlays:  architect=inline               (accepted ADR covers the design)
             research=1                      (tier baseline)
             adversary=off                   (tier baseline)
  Spawn set:
    architecture-explorer                    (tier baseline)
    explorer ×3                              (tier baseline)
    researcher ×1                            (overlay research=1)
    reviewer: spec                           (tier baseline)
  Models:    standard default                                    (models.md)
  Adversary: off
  Width:     4 at once                      (hex width --kind free)
  Degraded:  no — subagent spawning available
```

Every spawn line carries its source (`tier baseline`, `classifier`, `hex.md
preference`, `user flag`). Model names are class placeholders; the running
orchestrator prints each spawn's literal model
([Models line contract](../hex-core/references/protocol.md#the-meta-plan-approval-gate)).
One disclosure line per change a Preferences block makes (the trigger set is
defined in the same section), for example
`[project-redefined: Research.researcher 1→3 (hex.md tiers)]`. On a client that
cannot spawn subagents, announce `Degraded: inline workers` and run each worker
prompt inline, one at a time
([`protocol.md`](../hex-core/references/protocol.md#worker-coordination)).

### 7. Dispatch to the tier file

When `workflows.hex-plan.<tier>` is set, run `hex config check --json`. An
error item whose `path` is that fork means: use the shipped tier file and
announce the failing check ids. Otherwise read the fork instead of the shipped
file. In every other case read `tier-{low,medium,high,xhigh,max}.md`. Announce
`Workflow: shipped tier-<tier>.md`, or `Workflow: <path> (forked from <shipped
tier file> @ <stamped version>)`. Run the loaded file's phases.

## Worker assignment (shared across tiers)

Roles are indexed in [`workers.md`](../hex-core/references/workers.md); load a
persona only for roles in the resolved spawn set. This table maps roles to
phases; the tier files set the counts.

| Phase | Role | Count | Purpose |
|---|---|---|---|
| Discover | `architecture-explorer` | 0–1 | Map the architecture, dependencies, reusable code |
| Discover | `explorer` | 1–4 | Deep-dive each involved area |
| Research | `researcher` | 0–1 (3 only when the user asks) | Technology, patterns, domain landscape |
| Design | `architect` | 0–1 | ADR or system design, only for a new one-way-door decision no accepted ADR covers |
| Review | `reviewer` (focus `spec`) | 1 | Plan ↔ design consistency; the decomposition only for a plan from an accepted ADR |
| Review | `architect` | 0–1 | Trade-off honesty (new one-way door with no ADR, or the user asks) |
| Review | `researcher` | 0–1 | Known-pitfall gap check (same condition) |
| Adversary | configured adversary skill (`plan-artifact`) | 0–1 | Cross-model review (same condition) |

A project's `tiers.hex-plan.<tier>.counts` overrides any Count cell
([`config.md` § Merge rules](../hex-core/references/config.md#merge-rules)).
The adversary skill name comes from `hex.md › Preferences`
([adversary contract](../hex-core/references/adversary.md#adversary-contract)).

## The plan artifact

**Location.** Write the plan in `homes.plans` (the project's documented
convention, else `.agents/plans/`), from the template `/hex-init` ships; the
project's own format wins when it has one. Record the active-plan pointer in
`hex.md › Memory`. A plan carrying a `Repo` column lives in the **lead only**,
one artifact and one Status block, with its pointer recorded solely in the
lead's `hex.md › Memory`
([`memory.md`](../hex-core/references/memory.md#federation-satellites)).

**Status block.** Write the plan from the template with `State: planning` and
this block, which execute and review read and move:

```markdown
## Status
- State:   planning
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-07-19
- Next:    /hex-execute <this plan path>
```

`- Tier-grammar: 5` is written into every new plan (the grammar the `Tier:` value
uses, [`protocol.md` § Tier grammar](../hex-core/references/protocol.md#tier-grammar)).

A track plan of a program adds `- Program: <path> · Track: <id>` to its Status
block ([`tracks.md` § Program plans](../hex-core/references/tracks.md#program-plans)).

**Before the handoff**, after the last fix, run `hex plan lint <plan> --json`.
Fix every error in the plan and re-run: the table columns, file-disjointness on
`(Repo, path)` between pipelines that no `Depends on` chain orders, dependency
ids, cycles, the critical-path line and waves are the script's. Then run `hex plan transition <plan> plan-approved --json`.
[`decompose.md`](../hex-core/references/decompose.md#parallel-by-default-decomposition)
holds the cutting judgement. If a spike may cancel later pipelines, the plan says
to set the first of them to `failed`, which strands the ones that depend on it.
`Status` has no `blocked`.

**Required content** (every tier; tiers scale depth, not presence):

- **Component contracts**: the public surface touched, with expected behavior
  and edge cases, testable enough that a tester could write failing tests
  without reading code. Numbered `C-001, C-002, …`; UX scenarios are
  `S-001, S-002, …`. Both are the coverage join keys
  ([`protocol.md`](../hex-core/references/protocol.md#traceability-ids)).
- **UX scenarios**: action → expected outcome → error cases per user-facing
  behavior.
- **Contract wave**: the stubs plus contract tests for every pipeline,
  committed once before any pipeline starts. Contract-first TDD runs inside
  each step (Stub → Specify → Implement). A one-pipeline plan has none.
- **Pipelines**: a few pipelines cut along contracts, each an ordered chain of
  steps. A Parallelization table with one row per pipeline (id, repo, scope
  citing the `C-`/`S-` ids it covers, expected files, wave, depends-on, marks,
  status `pending`), the steps of each pipeline as small briefs, a
  wave-grouped mermaid `graph TD` as the visual index (the table stays
  canonical), the critical path, a "Shippable after wave: N" line (exempt at
  `medium` and below), and a one-line justification when fewer parallel
  pipelines exist than file-disjointness allows
  ([`worktree.md`](../hex-core/references/worktree.md#pipeline-worktree-mechanics)).
- **Marks**, rare: `hard` on at most one pipeline in four, `review` on a
  pipeline that earns its own review
  ([`models.md`](../hex-core/references/models.md)). Everything else runs
  `standard`.
- **Open questions** as `[NEEDS CLARIFICATION: …]` markers, at most 3.

## Constraints

- Every task carries testable acceptance criteria.
- Persist research longer than a paragraph as a research artifact in its home.
- Initialize the Status block and record the active-plan pointer in
  `hex.md › Memory`.
- **Constitution gate**: when project context names a constitution, Design and
  Review gate the plan against it; a violation needs a Constitution Deviations
  row ([`protocol.md`](../hex-core/references/protocol.md#constitution-gate)).
- **Commit only when asked**: a line in the invoking brief (a `/hex-loop`
  brief carries one) or the human's own words ask for it; the run then commits
  exactly its own artifacts
  ([`memory.md` § Version control](../hex-core/references/memory.md#version-control)).
- **Upkeep** is the final phase
  ([`protocol.md`](../hex-core/references/protocol.md#upkeep-step)); the tier
  files run it through
  [phases.md § Upkeep and handoff](../hex-core/references/phases.md#upkeep-and-handoff).
- Project rules and "verify" come from project context, not a hardcoded
  table ([`verify.md`](../hex-core/references/verify.md#verification)).

## Handoff

The [handoff contract](../hex-core/references/protocol.md#handoff-contract)
applies: this block is the run's required final message. It is followed by the
three `lines` `hex handoff --mode hex-plan --json` returns, printed
verbatim. One optional proceed question may follow.

```markdown
## Plan Complete: <feature | "Resolves #N">

### Classification
- Scope: small | medium | large
- Reversibility: two-way | one-way (medium) | one-way (high)
- Tier: low | medium | high | xhigh | max
- Overlays: architect=<inline|on>, research=<skip|1|3>, adversary=<on|off>

### Artifacts
- <plan path> (State plan-approved; active-plan pointer in hex.md › Memory)
- <research artifact path(s)>
- <ADR path> (one-way-door only)

### Pipelines (for /hex-execute)
- Contract wave: stubs and contract tests to commit first (none for one pipeline)
- Parallelization: <N> pipelines, <M> steps in <W> waves; critical path <a → b>; marks: <K> `hard`, <J> `review`

### Deferred findings (need human judgment)
- Review panel: …
- Cross-model review: …

### Next step
    /hex-execute <plan path>
```

Consumers: `/hex-execute` (the plan); the human (deferred findings).

$ARGUMENTS
