# ER diagram

Open this when the question is "what entities, keys and cardinalities": a data
model, a schema decision, a storage layout. If the question is about code types,
draw a class diagram instead; see [`class.md`](class.md). Limits are in
[`SKILL.md`](../SKILL.md).

Contents: [Entities](#entities) · [Relations and cardinality](#relations-and-cardinality)
· [Keys](#keys)

## Entities

Start with `erDiagram`. Name an entity in upper case and singular: `RECORD`,
`THREAD`. Draw at most 8 entities, and show at most 5 attributes per box: keys
first, then the attributes the decision turns on. Write each attribute as a type
and a name, `string path`. Leave out audit columns nobody argues about.

## Relations and cardinality

A relation reads `LEFT <marker>--<marker> RIGHT : verb`. The verb label is
required: a relation without one is rejected. The markers say how many of the
entity on that side take part.

| Marker, left side | Marker, right side | Means |
|---|---|---|
| `\|\|` | `\|\|` | exactly one |
| `\|o` | `o\|` | zero or one |
| `}o` | `o{` | zero or more |
| `}\|` | `\|{` | one or more |

`--` draws a solid line for an identifying relation (the part cannot exist
without the whole); `..` draws a dashed one for a non-identifying relation.
Read each edge aloud: "RECORD has zero or more THREAD".

```mermaid
erDiagram
  accTitle: Comment store
  accDescr: A record has many threads, and a thread has many comments.
  RECORD ||--o{ THREAD : has
  THREAD ||--|{ COMMENT : holds
  RECORD {
    string path PK
    int proj_version
  }
  THREAD {
    string id PK
    string record_path FK
  }
  COMMENT {
    string id PK
    string thread_id FK
    string body
  }
```

## Keys

Mark `PK` for the primary key, `FK` for a foreign key and `UK` for a unique key
after the attribute name. Every `FK` points at a relation drawn on the diagram.
A many-to-many relation gets its own entity between the two, with two `FK`s.

```mermaid
erDiagram
  accTitle: Tags on records
  accDescr: A record and a tag meet in a join entity that holds both keys.
  RECORD ||--o{ RECORD_TAG : carries
  TAG ||--o{ RECORD_TAG : labels
  RECORD_TAG {
    string record_path FK
    string tag_name FK
  }
```
