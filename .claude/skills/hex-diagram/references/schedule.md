# Schedule, timeline and dependency graph

Open this when the question is "what is the schedule", "what happened when" or
"what does this plan depend on". `gantt` and `timeline` are release 2 of the
console: until they ship, the console shows such a block as source with a
`diagram-unsupported-type` warning that names the interim. The dependency graph
of a plan is drawn today. Limits are in [`SKILL.md`](../SKILL.md).

Contents: [Dependency graph](#dependency-graph) · [Gantt](#gantt) ·
[Timeline](#timeline)

## Dependency graph

Use the plan `dag` directive when the plan file is the source of truth: it draws
the step graph from the plan, so it cannot drift. Its form is in
[`record-blocks.md`](../../hex-core/references/record-blocks.md#directives).
Use a `graph TD` with one `subgraph` per wave when the graph sits in a template
or a record with no plan behind it. Give it `accTitle` and `accDescr`, as the
plan template does.

```mermaid
graph TD
  accTitle: Pipeline waves
  accDescr: P1 and P2 run in parallel in wave 1; P3 waits for both.
  subgraph W1["Wave 1 - parallel"]
    P1[P1]
    P2[P2]
  end
  subgraph W2["Wave 2"]
    P3[P3]
  end
  P1 --> P3
  P2 --> P3
```

## Gantt

Draw a gantt only when the dates are known; unknown dates make a table of steps
and owners the better answer. Release 1 does not draw it. A gantt that serves a
forge reader is written as source only with `render=false`, so lint stays quiet.
Every `after` names an id that exists: Mermaid accepts an unknown one and draws
nothing useful. Keep to 60 tasks. The example is syntax only: the reader
refuses `gantt` until release 2, so no test runs it.

````markdown
```mermaid {render=false}
gantt
  accTitle: Release schedule
  accDescr: Build runs for three days, then testing for two.
  dateFormat YYYY-MM-DD
  section Release
  Build :build, 2027-01-04, 3d
  Test  :after build, 2d
```
````

## Timeline

A timeline answers "what happened when". With fewer than 4 events a sentence or
a table is shorter. Until release 2 write a two-column table: date, event. When
the console draws timelines, the block will take `timeline` with `title`, then
one `period : event` line each.

## Choosing

| You have | Draw |
|---|---|
| A plan file and its steps | the `dag` directive |
| Pipelines and waves in a template | `graph TD` with wave subgraphs |
| Known dates and durations | a table now; `gantt` in release 2 |
| Events in time order | a table now; `timeline` in release 2 |
