---
name: hex-diagram
description: Use when a record, plan, ADR, discussion, review or answer explains flow, order, lifecycle, structure, a data model or an architecture in prose or ASCII art; when the user asks to draw, sketch or diagram something (flowchart, activity, sequence, state, class, UML, ER, data model, C4, architecture, gantt, timeline); or when a Mermaid block fails `hex lint`.
license: Apache-2.0
metadata:
  summary: Draw Mermaid diagrams in hex records - type choice, limits, lint loop
  keywords: diagram,mermaid,flowchart,sequence,state,class,er,c4,uml,architecture,data-model
  repository: https://github.com/michael-herwig/arcana
---

# hex-diagram — draw what prose cannot hold

A library skill of the **hex** bundle: no tier, no phases, no gate, no
spawning. It tells any mode when to draw, which diagram to draw, how big, and
how to check it. Every diagram is Mermaid in a `mermaid` fence. The console
draws it with a text alternative beside it; GitHub and GitLab draw it too.

## When a diagram beats prose

A reader traces a picture with the eye and a paragraph with memory. Draw when
the content has a shape, and say the conclusion once in `accDescr`.

- **Order, branches or parallel work.** Four steps with a branch read slowly
  as prose and at a glance as a flowchart.
- **Who calls whom.** Three messages between two components read as a ladder
  in a sequence diagram and as a tangle in a paragraph.
- **A lifecycle.** States and the events between them: a state diagram shows
  the dead end that a sentence hides.
- **A data model.** Entities, keys and cardinality: an ER diagram is shorter
  than the table definitions and answers "what points at what".
- **Architecture.** Systems, containers and who uses them: a C4-style
  flowchart. Draw it when a decision spans more than one container.
- **Options that differ in structure.** One small diagram per option, shared
  ids for shared parts, so the difference is the only thing that moves.

Two signs to draw: you are about to write "then ... which then ... unless",
or you are about to build boxes and arrows from characters. Use Mermaid, not
ASCII art: it lints, it renders, and a reader can comment on one node.

## When no diagram earns its place

- A one-file change gets no diagram, unless its options differ in structure:
  options that differ in structure get one small flowchart each, even when the
  change touches one file.
- Fewer than 4 steps or items: a numbered list or a sentence.
- Exact values or a comparison: a table.
- Options that differ only in values: a table.
- The picture would repeat the prose next to it: keep one.
- It needs more than one idea: split it, or write prose.

## Pick the type

| The question the reader has | Diagram type | Key | Console renders | Not when | Open |
|---|---|---|---|---|---|
| What steps, branches or parallel work happen? | flowchart as activity | `flowchart` | release 1 | fewer than 4 steps: a numbered list | [flow-activity](references/flow-activity.md) |
| Who calls whom, in what order? | `sequenceDiagram` | `sequence` | release 1 | one caller, one callee, one call: a sentence | [sequence](references/sequence.md) |
| What states does one thing pass through, on which events? | `stateDiagram-v2` | `state` | release 1 | the "states" are steps of a process: activity | [state](references/state.md) |
| What entities, keys and cardinalities? (data model, "DMR") | `erDiagram` | `er` | release 1 | the question is about code types: class | [er](references/er.md) |
| What types, interfaces and relations in code? (UML) | `classDiagram` | `class` | release 1 | the question is about stored data: ER | [class](references/class.md) |
| What systems and containers exist, and who uses them? | C4-style flowchart with boundary subgraphs | `flowchart` | release 1 | the change stays inside one container | [c4](references/c4.md) |
| How do options differ structurally? | one small flowchart per option, shared ids for shared parts | `flowchart` | release 1 | options differ only in values: a table | [flow-activity](references/flow-activity.md) |
| What is the schedule? | `gantt` | — | release 2 (meanwhile the plan `dag` directive or a table) | dates are unknown | [schedule](references/schedule.md) |
| What happened when? | `timeline` | — | release 2 (meanwhile a table) | fewer than 4 events | [schedule](references/schedule.md) |
| What is the plan's dependency graph? | the plan `dag` directive, or the template's `graph TD` with wave subgraphs | — | yes (directive or flowchart) | — | [schedule](references/schedule.md) |
| Exact values, a comparison, fewer than 4 items | a table or a list, no diagram | — | n/a | — | — |

Open the reference for the type you draw, and only that one. Two more apply to
every diagram: [pitfalls](references/pitfalls.md) (what Mermaid or the console
rejects) and [text-alternatives](references/text-alternatives.md) (`accTitle`
and `accDescr`).

## Write it

The fence takes `#id`, `title`, `desc` and `render=false` after the language:
`` ```mermaid {#path title="…" desc="…"} `` or `` ```mermaid {render=false} ``
(source only, no lint; for teaching or forge-only sources). New blocks use
`accTitle` and `accDescr` inside the source, which forges read too; leave
`title` and `desc` to backfilled records. `%% link <id> <target>` makes a node a link: `#<anchor>` in the same
record, or a relative record path. `:::human` marks a person's action and
`:::agent` an agent's, nothing else.

```mermaid
flowchart LR
  accTitle: Answer path
  accDescr: The owner's answer reaches the agent through the gate; an unsigned card is reissued.
  Q["Decision card"]:::human --> G{"Signed?"}
  G -->|yes| A["Agent resumes"]:::agent
  G -->|no| N["Card reissued"]:::agent
  N --> Q
```

Block syntax lives in [`record-blocks.md`](../hex-core/references/record-blocks.md):
choices, option previews, interface changes (`choice`, `option`,
`interface-change`) and the console link sentence. Read it before you
write one; this skill copies none of them.

## Limits and per-type rules

One idea per diagram. Prefer 12 nodes or fewer; over 20 warns (`diagram-size`).
Labels hold at most 40 columns per line. A sequence has at most 6 participants
and 15 messages. Keep to 10 states, 8 classes or 8 entities, and show at most
5 members or attributes per box. Use one subgraph level unless the levels are
the point. `accTitle` and `accDescr` always.

- **Ids** are short, `[A-Za-z][A-Za-z0-9_]*`, never `end`; no id may start with `__`, and a source holding `__` in any form, entity forms such as `#95;` or `#lowbar;` included, is refused.
- **Labels** hold prose, not code; quote every label holding anything beyond letters, digits and spaces.
- **Flowchart:** a decision is a question ending in `?`; its edges carry `|yes|` and `|no|` or the answer values. A branch the owner has yet to choose among three or more options is a `fork<n>` node whose edges carry the option names, and parallel work uses `fork<n>` and `join<n>` too (`fork1`, `join1`); a yes or no question stays a `{ }` node ending in `?`. No `@{ shape }`: the console refuses it.
- **Sequence:** `->>` for calls, `-->>` for replies, `autonumber`, and an `alt` for each error branch that matters.
- **State:** events on transitions, `[*]` at start and end, never process steps as states.
- **Class:** only the members the decision needs; relations with multiplicity.
- **ER:** a verb label on every relation; mark `PK` and `FK`.
- **C4-style:** labels read name [type: technology]; every edge says what flows and how.

## Check it

After writing a record that holds a diagram, run `hex lint <file>` (or call
`hex_record_check`) and fix every `diagram-*` error before reporting done. Where
the Mermaid oracle is present (this repository: `crates/hex-ui/oracle`, run
`node parse.mjs <diagram.mmd>` there), run it too: it is Mermaid's own parser.
Where neither exists, check the diagram against the limits above and
[pitfalls](references/pitfalls.md) yourself, and say in the report that
no Mermaid parser checked the diagram and that the console shows a parse error
when the record is viewed.

## Mode hooks

Each mode links this skill in one or two lines. A "must" applies only on its
trigger.

| Mode | Must, on its trigger | Should |
|---|---|---|
| `/hex-discuss` | — | an activity or sequence diagram of the current flow when the topic is a process; a state diagram when a lifecycle is argued about |
| `/hex-architect` | a C4-style diagram when the decision spans more than one container or component | one diagram per option's structural difference; an ER diagram for a data decision; a sequence diagram for a protocol decision |
| `/hex-plan` | a sequence diagram when an interface change crosses components; `acc` lines on the template's dependency graph | a state diagram for a changed lifecycle |
| `/hex-review` | — | in a review record, a sequence diagram of each changed interface flow; a state diagram of a changed lifecycle |
| `/hex-execute` | — | update a diagram the code now contradicts |

`/hex-finalize`, `/hex-loop`, `/hex-retro` and `/hex-init` draw nothing on
their own.

## Links

[`hex-core`](../hex-core/SKILL.md) indexes this skill. Missing it:
`grim add ghcr.io/michael-herwig/arcana/hex-diagram:latest`.
