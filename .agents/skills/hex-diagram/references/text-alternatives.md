# Text alternatives

Every diagram carries two lines inside its source: `accTitle` and `accDescr`.
They name the diagram and state what to conclude from it, for a reader who
cannot see the drawing and for a reader who only skims. Open this when you
write a diagram, whatever its type. Limits are in [`SKILL.md`](../SKILL.md).

Contents: [What each line holds](#what-each-line-holds) ·
[Where they go](#where-they-go) · [Good and bad](#good-and-bad)

## What each line holds

- **`accTitle`** is a short name, 2 to 6 words, as a figure caption would read:
  `Pairing handshake`, `Plan step lifecycle`. It is the console's caption and a forge's
  accessible name. Do not start it with "Diagram of".
- **`accDescr`** is one sentence, at most 200 characters, that says what the
  reader should conclude: the takeaway, not an inventory of boxes. The console
  shows it under the drawing, and a screen reader reads it first.

Both lines are required. A rendered diagram missing either one is a lint error
(`diagram-no-alt`). The console also builds a "Diagram as text" list from the
nodes and edges, in source order: it is exact, so `accDescr` does not repeat it.

## Where they go

Put both lines right after the header line, before the first node. That
holds for every type, state and ER diagrams included: the console reads them
from there and keeps them out of the drawing.

Write the pair, not the fence attributes `title` and `desc`: forges read the
`acc` lines, and the fence attributes are for backfilled records.

```mermaid
stateDiagram-v2
  accTitle: Connection lifecycle
  accDescr: A connection that fails to pair is closed, and only a paired one can answer.
  [*] --> open
  open --> paired: code accepted
  open --> closed: code rejected
  paired --> closed: session ends
  closed --> [*]
```

## Good and bad

```text
accTitle: Diagram of the boxes
accDescr: This diagram shows a box named Open, a box named Paired and a box named Closed.
```

The bad pair names the drawing and lists its contents. Write the conclusion:
which state is a dead end, which step runs in parallel, which call can fail.

```mermaid
flowchart LR
  accTitle: Retry path
  accDescr: Only a failed request is retried, and it is retried once before it stops.
  R["Request"] --> C{"Failed?"}
  C -->|no| D(["Done"])
  C -->|yes| T["Retry once"]
  T --> S(["Stop"])
```

Check the pair last: cover the drawing and read the two lines. If the reader
would still know what the diagram claims, the pair is done.
