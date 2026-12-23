# Flowchart and activity

Open this when the question is "what steps, branches or parallel work happen",
or "how do these options differ in structure". The activity diagram is a
flowchart with a few conventions, so one file holds both. Limits and id rules
are in [`SKILL.md`](../SKILL.md); what Mermaid rejects is in
[`pitfalls.md`](pitfalls.md).

Contents: [Flowchart](#flowchart) · [Activity](#activity) ·
[Swimlanes](#swimlanes) · [Options](#options)

## Flowchart

Start with `flowchart` and a direction: `TD` or `TB` for steps read downward,
`LR` for a pipeline. Put prose in the label and keep the id short. A decision is
a `{ }` node whose label is a question ending in `?`; its edges carry `|yes|`
and `|no|`, or the answer values. A dotted edge `-.->` is a wait or a return.

```mermaid
flowchart TD
  accTitle: Review decision
  accDescr: A change needs review unless it only touches docs, and a fix loops back.
  S(["Change ready"]) --> D{"Only docs?"}
  D -->|yes| M["Merge"]
  D -->|no| R["Review"]
  R --> Q{"Approved?"}
  Q -->|yes| M
  Q -.->|no| F["Fix"]
  F -.-> R
```

## Activity

A branch the owner has yet to choose among three or more options is a `fork<n>` node whose edges carry the option names, and parallel work uses `fork<n>` and `join<n>` too; a yes or no question stays a `{ }` node ending in `?`.
Bars are `fork1`, `fork2`, ... and fan in at `join1`, `join2`, ... A bar's
label is not drawn: write `"fork"`. Start and end are stadiums `([ ])`. Never
use `@{ shape: fork }`: the console refuses `@{`.

```mermaid
flowchart TD
  accTitle: Release activity
  accDescr: Build and test run in parallel; the release waits for both.
  S(["Start"]) --> fork1["fork"]
  fork1 --> B["Build"]
  fork1 --> T["Test"]
  B --> join1["join"]
  T --> join1
  join1 --> R{"All green?"}
  R -->|yes| P["Publish"]
  R -->|no| X(["Stop"])
```

## Swimlanes

One `subgraph` per actor makes a swimlane. Mark a person's step `:::human` and
an agent's step `:::agent`; use the classes for nothing else. Keep to one
subgraph level.

```mermaid
flowchart LR
  accTitle: Approval lanes
  accDescr: The agent drafts and asks; the owner answers; the agent then acts.
  subgraph agent["Agent"]
    D["Draft plan"]:::agent
    A["Apply plan"]:::agent
  end
  subgraph owner["Owner"]
    Q{"Approve?"}:::human
  end
  D --> Q
  Q -->|yes| A
  Q -.->|no| D
```

## Options

When options differ in structure, draw one small flowchart per option. Reuse the
same ids for the parts they share, so the eye finds the difference and nothing
else. Options that differ only in values belong in a table.
