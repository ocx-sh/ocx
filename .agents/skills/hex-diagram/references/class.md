# Class diagram

Open this when the question is "what types, interfaces and relations exist in
the code" (UML). If the question is about stored data, draw an ER diagram
instead; see [`er.md`](er.md). Limits are in [`SKILL.md`](../SKILL.md).

Contents: [Classes and members](#classes-and-members) · [Relations](#relations)
· [Multiplicity](#multiplicity)

## Classes and members

Start with `classDiagram`. Declare a class with `class Name { ... }` and list
only the members the decision needs: at most 5 per box, and at most 8 classes.
A visibility sign opens each member: `+` public, `-` private, `#` protected.
A field reads `+path: String`; a method reads `+blocks() Vec~Block~`. A generic
type uses `~` where code uses angle brackets. An annotation such as
`<<interface>>` goes on the first line of the body.

```mermaid
classDiagram
  accTitle: Record model
  accDescr: A record holds blocks; a decision is one kind of block.
  class Record {
    +path: String
    +blocks() Vec~Block~
  }
  class Block {
    <<interface>>
    +id() String
  }
  class Decision {
    +options: Vec~Option~
  }
  Record "1" *-- "many" Block
  Block <|.. Decision
```

## Relations

Pick the relation that states the truth about ownership and lifetime.

| Write | Means |
|---|---|
| `A <\|-- B` | B inherits from A |
| `A <\|.. B` | B implements A |
| `A *-- B` | A owns B; B ends with A |
| `A o-- B` | A holds B; B outlives A |
| `A --> B` | A uses B, kept as a field |
| `A ..> B` | A depends on B for a call |

A label after a colon names the relation: `Record --> Store: reads from`.

## Multiplicity

Put the count in quotes beside the end it describes: `"1"`, `"0..1"`, `"many"`,
`"1..*"`. Say it on every ownership edge, so the reader sees how many of the
part a whole may hold.

```mermaid
classDiagram
  accTitle: Console pieces
  accDescr: One server owns many sessions; each session reads one store.
  class Server {
    +start()
  }
  class Session {
    +id: String
  }
  class Store
  Server "1" *-- "0..*" Session
  Session --> Store: reads from
```

Show a class with no members as a bare name, as `Store` above, when its members
do not matter to the decision.
