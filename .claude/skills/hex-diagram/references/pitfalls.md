# Pitfalls

Each source here is wrong on purpose, so it carries `render=false`. Mermaid
12.4.1 and `hex lint` were run on each; the claims are measured.

## Rejected by Mermaid

```mermaid {render=false}
flowchart LR
  A[start] --> end
```
```mermaid {render=false}
flowchart LR
  A[Run (fast)] --> B[Done]
```
```mermaid {render=false}
flowchart LR
  A -> B
```
```mermaid {render=false}
sequenceDiagram
  participant A
  participant end
  A->>end: ping
```
```mermaid {render=false}
erDiagram
  CUSTOMER ||--o{ ORDER
```

- `end` is a keyword: name the node `done` and keep the word in its label.
- Quote a label with parentheses: `A["Run (fast)"]`.
- A flowchart edge is `-->`, never `->`. `participant end` fails once a message names it.
- Give every ER relation a verb: `CUSTOMER ||--o{ ORDER : places`.

## Accepted by Mermaid, wrong anyway

```mermaid {render=false}
flowchart LR
  A---oB
  C["<img src=x onerror=alert(1)>"] --> D
```
```mermaid {render=false}
gantt
  dateFormat YYYY-MM-DD
  Build :b1, 2027-01-04, 3d
  Test :after nowhere, 2d
```

- `A---oB` reads as a circle end and a node `B`: space the arrow, or start no id with `o` or `x`.
- `after` an unknown id gives no error and no dependency: check every id.
- Markup in a label is shown as text by the console.

## Refused by the console, rendered by forges

```mermaid {render=false}
flowchart LR
  A --> B
  click A "https://example.com"
  style A fill:#f9f
  classDef warm fill:#f96
  fork1@{ shape: fork }
```
```mermaid {render=false}
%%{init: {"theme": "dark"}}%%
flowchart LR
  A --> B
```
```mermaid {render=false}
---
title: Styled
---
flowchart LR
  A --> B
```

- `click`, `style`, `classDef`, `linkStyle`, `class`: use `:::human` and `:::agent` only.
- Init directives and front matter: configure nothing in the source.
- `@{ shape: ... }`: the fork and join ids of the activity pattern replace it.
