---
name: hex-discuss
description: Use when the user says "let's just discuss this, don't edit anything yet", wants to think a fuzzy problem out loud, or asks to talk something through before a plan or ADR starts.
license: Apache-2.0
metadata:
  keywords: discuss,discussion,clarify,elicit,interview,pre-plan,grill,research
  repository: https://github.com/michael-herwig/arcana
  summary: Pre-plan discussion mode — talk a problem through before deciding
user-invocable: true
---

# hex-discuss — Pre-Plan Discussion Mode

`hex-discuss` talks a problem through before anything is decided. It elaborates
the ask, argues with the answers, checks disputed facts in the background while
the conversation continues, and keeps what was settled in a discussion
artifact. It builds nothing and writes no plan, ADR or spec. The run ends at a
drain, the handoff that closes the discussion and names the next command.
There are no tiers and one gate, at the drain.

Entry is explicit invocation or a user's discuss request. It is not entered
from another hex skill's flow, because only a human can open a discussion.
The run exits only by a drain or a user abort, with no turn budget, idle
timeout or self-exit, and an abort parks the discussion for a later resume.

State and homes come from the spine, called as
[`protocol.md` § Calling the spine](../hex-core/references/protocol.md#calling-the-spine).
Entry runs `hex status --json` once and reads `homes.discussions`,
`homes.research` and `edit_lock` from it. Shared contracts:
[`protocol.md`](../hex-core/references/protocol.md) ·
[`workers.md`](../hex-core/references/workers.md) ·
[`models.md`](../hex-core/references/models.md) ·
[`memory.md`](../hex-core/references/memory.md). If `hex-core` is missing:
`grim add ghcr.io/michael-herwig/arcana/hex-core:latest`.
Draw a diagram in the thread when a process flow or lifecycle is under discussion; name its forks `fork1`, `fork2` and joins `join1`: [`hex-diagram`](../hex-diagram/SKILL.md).

`/hex-discuss <topic | path | slug>`. Free text is intake slot 1. A path into
the discussions home, or the slug of an existing artifact, resumes that
artifact.

## Caps and halts

- Question budget: at most 10 questions per discussion, asked in
  dependency-ordered batches of at most 3, and only when the answer changes
  the outcome. The human can ask for more; the budget is then lifted and the
  restate says so. A spent budget sends the remaining questions to the
  restate as `open` items. The number is a default set on 2026-11-27 without
  a measured run.
- One approval gate, the [restate gate](#the-restate-gate), before any drain.
  Inline drains pass it too. The lane offer is a spend confirmation, not a
  second gate.
- Consent is typed. Only a message the human typed in this conversation
  ratifies; an answer the human gave in the console counts as typed. A failed,
  empty, synthetic or timed-out question result is not
  consent, because clients have returned the recommended option with no human
  present. A soft confirmation ("sounds good") and an answer to a
  clarifying question are not consent either.
- Without a human in the session (a sub-agent, a headless or scheduled run, or
  a question prompt that is absent or fails) nothing is ratified. Items stay
  tentative and the only drain is `parked`. The final message says the
  discussion was parked because no typed consent was possible.
- Spend: at most 3 concurrent researchers in the default gear, announced;
  anything above it is the human's choice. A lane expansion is capped at 12
  researchers; demand above that truncates to 12, announced once.
- An inline drain is for a short question only. The `→ loop` target keeps its
  artifact, so it does not drain inline.
- When `ocx` is missing or the spine call fails, stop and say so
  ([`protocol.md`](../hex-core/references/protocol.md#calling-the-spine)
  has the rule).

## Conversation

### Intake

The opening turn asks once, as one composite ask with three slots: (1) the
problem in the human's own words; (2) source material, "dump anything":
tickets, example apps, references, code; (3) the outcome shape: plan, ADR,
spec, goal loop, or just clarity. Any subset is enough and the run proceeds
with what arrives. Slot 3 pre-sets the drain target. Slot 2 seeds `## Related`
and grounds every researcher prompt. A gap a skipped slot leaves resurfaces
later as one design question with a recommendation, not as a second ask.

### Entry wave

The opening turn answers first: it engages with slot 1 before anything
dispatches, and reading the shared contracts gates the dispatch, not the
reply. With slot 1 present, the wave fires in the same turn, right after the
answer: a codebase recon lane and a prior-art web scan lane, both seeded from
slot 1, inside the default gear with one slot free (degraded: inline, per
[`protocol.md` § Worker coordination](../hex-core/references/protocol.md#worker-coordination)).
On a bare entry or a vague request the intake ask is the answer, and the wave waits until slot 1
lands. A resume does not re-fire a dispatched wave, but a discussion parked
before slot 1 landed still gets it then. Say once, at entry, that the
discussion ends when the human asks to drain or abort and that the skill will
not offer to end it.

### Question cadence

Inventory questions, facts the human simply has, batch into one ask. Design
questions, anything whose answer is a choice, go in batches of at most 3, each
option with its own recommendation. Before you offer a recommendation, check it
against accepted ADRs, the project's rules for that surface and recorded
rulings, and name a conflict in the question. With more than 3 pending, the 3 of
highest priority ship and the rest carry to the next batch. Spend no question on
what the artifact or the repo already answers.

A design question ships as chips: a `choice` with option previews plus a
free-text escape, written and routed per
[`record-blocks.md`](../hex-core/references/record-blocks.md#asking-the-owner)
(console first, then the client prompt, then a numbered list). A console shows
each reference as its link. Open prose is for the case where options would
prejudge the answer.

```
Where should the session cache live?
  1. Redis — recommended: the ops runbook covers it, TTL eviction is free.
  2. A Postgres table — one less service to run, but you own the sweeper.
  3. Something else (say what).
— checked that: Redis TTL eviction is amortized O(1) [redis.io/docs/expire]
```

### Grill ruleset

All four rules apply.

- (a) Rebuttal gate. Sort every pushback before answering it. New evidence (a
  benchmark, a constraint, a fact not yet on the table) updates the position,
  and the update says what changed. A repeated opinion holds, and the answer
  restates the evidence the position rests on. A hunch or a conditional lean
  ("not sure", "only if Y") is neither: answer the doubt or the condition from
  the human's recorded words, not from your own proposal.
- (b) Anti-theater. Object only to a real flaw. When the human agrees on a
  decision-relevant point, name the strongest remaining counter-argument once
  and move on, without a second invented objection or a later re-raise.
- (c) Scoped elicitation. Pick at most two techniques per thread from
  premortem, inversion, first-principles and force-rank, and apply them
  inline. Do not present the list. Prefer force-rank to a red-team debate.
- (d) Researcher blindness. A research prompt states the question neutrally,
  as the evidence for and against each option on the named axis. It does not
  reveal which side the human or this skill favors, even when the human has
  stated a preference. This binds every research prompt, the entry wave
  included.

### Research

Research runs in the background and no turn waits on it. Spawn a recon or
disputed-fact researcher only for a fact, not an opinion, and not for what the
repo answers, which is read instead. Researchers are the `researcher` role
([`workers.md`](../hex-core/references/workers.md#role-index)) at the
`standard` class ([`models.md`](../hex-core/references/models.md#the-matrix)),
without self-escalation, under
[`protocol.md` § Worker coordination](../hex-core/references/protocol.md#worker-coordination).
[`references/research-lanes.md`](references/research-lanes.md) owns the lane
menu and the spawn contract.

Once, right after the entry wave dispatches, offer a multi-select over the
default lanes with the running spend in each chip. A skip is not re-offered
until the human asks. A landed result surfaces at the next turn boundary as a
one-line aside flagged as new. A result that changes a live thread feeds the
next question, and its `leads:` entries join the offerable lanes, first seen wins. A researcher
that returned nothing useful folds in without an aside. One that failed to
return is reported once as a transport note, not as "no result found".
Findings longer than a paragraph persist per lane as a research artifact
written against
[`research.md`](../hex-init/assets/templates/research.md).

### Stop rule

The interview ends when the [restate](#the-restate-gate) can be filled with no
gap and the human has no design point left, not at a question count. Before the
first restate, list the questions that would carry as open and let the human
pick which to discuss. A short question may drain inline: the stub is
deleted, and the research artifacts persist and are listed in the final report.

## The discussion artifact

The home is `homes.discussions`, one file per discussion, its slug derived from
the topic and stable for the discussion's life. Every write to it and to a
research home stays inside that resolved home, because a path with `..` could
overwrite any file
([`archive.md` § Containment](../hex-core/references/archive.md#containment-the-resolved-path-never-leaves-the-spec-home)).
A slug already present at `State: active` or `parked` is resumed and not
overwritten, because it holds another conversation's decisions. A slug that
collides with a drained artifact takes a date suffix.

Entry on a new slug writes a stub: the header only, `State: active` and
`Updated:`. Resuming refreshes `Updated:` and sets `parked` back to `active`,
which re-arms the edit lock. Everything below the
header is lazy: a section appears on its first content. The section menu and
the format of a tagged item live only in the template
[`discussion.md`](../hex-init/assets/templates/discussion.md). Where `/hex-init`
has not run and no template exists, the header alone is enough: `State:` and
`Updated:` on one line.

Every captured item carries an origin and a status. Origin is `human` (said by
the human), `agent` (proposed by the agent) or `recon` (found by research or
repo reading). Status is `settled`, `tentative` or `open`. Capture everything
as `tentative`, or `open` for an unresolved question. A hunch or a conditional
lean stays under `## Assumptions`, doubt included, until the human confirms it
as a Decision. Only the restate gate moves an item to `settled`.

Requirements stay provisional prose without `C-` or `S-` ids: ids originate in
the spec, and a second origin would collide with the fold-back join key
([`protocol.md` § Traceability IDs](../hex-core/references/protocol.md#traceability-ids)).

Drain-readiness bar, checked at the gate. The artifact is self-contained, so a
fresh session needs no access to this conversation. It names the files and
interfaces it touches, states what is out of scope, and ends with a
`## Verification` section. Every path in it is repo-root-relative and exists,
test fixtures included, or is marked as new; check this on a park too. Open
questions carry forward as `[NEEDS CLARIFICATION: <question>]` with a
`Recommended: <answer> — <reason>` line beneath. They become the receiving
orchestrator's docket. An artifact that fails the bar returns to the
conversation with the gap named, not drained with a warning.

## The restate gate

The gate sits at the exit, before any drain, because the irreversible act is
handing a downstream orchestrator a mandate.

In a turn of its own, emit a six-part restate: Outcome (what will be built or
decided) · User (who it is for) · Why now (the trigger) · Success (how it is
judged) · Constraint (what bounds it) · Out of scope (what it deliberately is
not). In the same message:

- list, by number, each item the yes would settle, with its origin;
- name what is already written: the artifact, each research artifact by path,
  and any `hex.md › Pointers` re-point made this run;
- name what the drain will touch: the proposed artifacts, the header update,
  the `hex.md` writes from [Constraints](#constraints), the stub deletion for
  an inline drain, and for a drain that [commits](#handoff) the files it stages
  and the checked-out branch it lands on;
- say that the question budget was lifted, when it was;
- add a one-line staleness note when a resumed artifact's `Updated:` predates
  this session, since recorded decisions may have drifted.

A short inline drain collapses each part to a clause on one line. Then ask for
a separate, explicit yes, and word the ask in your own words each time. A typed
yes settles exactly the listed items. A partial yes ("settle 1 and 3") settles
only those, and the rest stay tentative. A yes that carries a new question,
proposal or condition is not consent to drain: settle that point, restate what
changed and ask again. On a soft confirmation, name that you are asking for the
explicit yes. The human typing the drain's `Next:` command after the restate is
that yes: drain first, then run it. A "no" returns to the conversation with the
disputed part named, without a re-ask of the whole restate.

A drain that keeps its artifact appends the `Ratified: <date> → <target>` line,
a `Settled:` line with the counts of the tagged items
(`Settled: 5 settled, 2 tentative, 1 open`), and `Confidence:` where the
provenance exists: who ratified and which research vintages back the
decisions. An inline drain leaves no artifact and no `Ratified:` line, so its
outcome cannot enter `/hex-architect`'s fast path.

## Handoff

The [handoff contract](../hex-core/references/protocol.md#handoff-contract)
applies in substance: the run ends with the closing block below, followed by
the three `lines` that `hex handoff --mode hex-discuss --json` returns,
printed verbatim and run after the header update. The orchestrator-only fields
(classification, tier, overlays) do not apply. A drain writes nothing beyond
the destinations in [Constraints](#constraints).

Five drain targets, each after the yes:

- `→ plan`: `Next: /hex-plan "<title>, per <artifact path>"`.
- `→ ADR`: `Next: /hex-architect <artifact path>`. The fast path refuses the
  two lowest tiers, so the restate states the `high` floor in place of a
  command that would dead-end.
- `→ spec`: emit the plan command above and a line saying the spec is reached
  only by `/hex-review`'s Fold-Back on the converged plan
  ([`archive.md`](../hex-core/references/archive.md#safety-envelope)).
- `→ loop`: `Next: /hex-loop <artifact path>` alone, and a sentence that any
  permission or limit after the path must be the human's own words. Work that
  needs several loops drains as one artifact per loop. The restate names the
  branch `/hex-loop` will use, normally `hex/<slug>`, derived as
  [`/hex-loop` § The prompt](../hex-loop/SKILL.md#the-prompt) says, not
  assumed from the checked-out branch. The drain sets
  `State: handed-off → loop`. The artifact is kept.
- `→ project context`: a durable convention the discussion surfaced is
  recorded as a promotion candidate in `hex.md › Memory`, where the next
  `/hex-init` re-audit proposes it, with consent
  ([`audit.md`](../hex-init/references/audit.md)). The drain sets
  `State: handed-off → context` and the next step is `/hex-init`. A preference
  goes to `hex.md › Preferences` by [`protocol.md` § Upkeep step](../hex-core/references/protocol.md#upkeep-step),
  which is a different route.

`dropped` is a valid success: a discussion that concludes the thing should not
be built reports as a successful outcome with its reasoning preserved, and
carries no `Next:` line.

The commit. A drain that keeps its artifact (`handed-off`, whichever target)
commits it with the research artifacts this discussion persisted and their
index rows, staged by name on the checked-out branch, and does not push
([`memory.md` § Version control](../hex-core/references/memory.md#version-control)).
The yes at the gate is the ask, and a yes that leaves the commit out leaves
the files uncommitted. For `→ loop` the commit is made only when the
checked-out branch is the trunk, since the loop branch starts from the trunk;
otherwise the artifact stays uncommitted for the human and the report says so.
The restate says which case applies. An inline drain and a parked or aborted
discussion commit nothing.

No downstream command carries a tier unless the human named one at the
restate. Terminal states are `parked` and
`handed-off → plan | architect | loop | context | dropped`; the `State:`
vocabulary lives in the template. Every drain closes on:

```markdown
## Discussion Complete: <topic>

- State: `handed-off → plan | architect | loop | context | dropped`, or `parked`
- Written: <discussion artifact>, <research artifacts>, `hex.md` Memory and
  Pointers rows; the commit when one was made, or why none was
- Next: `/hex-plan "<title>, per <path>"` · `/hex-architect <path>` ·
  `/hex-loop <path>` · `/hex-init` (→ context); no `Next:` line for
  `dropped` or `parked`
```

## Disclosures

Each is one line, printed once:

- a research aside: `— checked that: <one-line finding> [<source>]`;
- at entry, `— discussion notes: <path> · recon: N dispatched`;
- a lane expansion's batch split, with the cap's source;
- each `Degraded:` line, at the first degraded spawn, one line per axis:
  `Degraded: inline workers — no subagent spawning`, and
  `Degraded: single session model — no per-spawn override; matrix advisory`;
- the resolved literal model at a role's first spawn
  ([`models.md`](../hex-core/references/models.md#rules) rule 1);
- a `Limits:` line when a `hex.md › Preferences` limit is in force;
- the transport note for a researcher that failed to return.

Print no phase announcements, board recital or config table unless asked.

## Constraints

Before the gate, write only the discussion artifact, the research artifacts and
their index rows in the resolved research home, and a `hex.md › Pointers` row
found drifted on consumption, re-pointed in the same run per
[`memory.md` § Staleness](../hex-core/references/memory.md#staleness) and named
at the restate. After the gate, at the drain, write only the artifact's header
update (`State:`, `Ratified:`, `Settled:`, `Confidence:`), one
`hex.md › Memory` hand-off line, promotion candidates, and the
`hex.md › Pointers` discussions-home row. This skill writes no code, config,
plan, ADR, spec, CLAUDE.md, AGENTS.md or `hex.md › Preferences`, which is user-owned. It commits
only as [Handoff](#handoff) says and does not push.

Undoing an abandoned discussion means deleting the discussion file and the
research artifacts it lists under `## Research`, not the shared research home.

The edit lock is the always-on `hex-state` rule plus the `edit_lock` field of
`hex status --json`. This skill is complete without the rule;
[`references/reach.md`](references/reach.md) lists where it lands per client.
This skill sits outside the federation satellite halt of
[`memory.md`](../hex-core/references/memory.md#federation-satellites), since it
resolves no plan.

After a compaction, re-read the discussion artifact and this file, or start
a fresh session. Do not re-invoke the skill, because it returns "already loaded" and not a fresh copy.

$ARGUMENTS
