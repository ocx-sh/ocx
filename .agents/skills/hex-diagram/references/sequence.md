# Sequence diagram

Open this when the question is "who calls whom, in what order": an interface
change that crosses components, a protocol, a handshake. One caller, one callee
and one call is a sentence, not a diagram. Limits and id rules are in
[`SKILL.md`](../SKILL.md).

Contents: [Participants](#participants) · [Calls and replies](#calls-and-replies)
· [Branches](#branches) · [Loops and notes](#loops-and-notes)

## Participants

Declare each participant first, in the order the reader should scan, with a
short id and the real name after `as`. Keep to 6 participants. Use `actor` for
a person. The id `end` is reserved: a message that names it fails to parse.

## Calls and replies

Use `->>` for a call and `-->>` for its reply. Put `autonumber` first so a
comment can name "step 3". Every message carries a label: the method and path,
or the event. Keep to 15 messages; past that, split the flow by phase.

```mermaid
sequenceDiagram
  accTitle: Pairing handshake
  accDescr: The browser pairs once, then every call carries the cookie.
  autonumber
  participant B as Browser
  participant G as Gate
  B->>G: GET /pair?code
  G-->>B: Set-Cookie
  B->>G: POST /answer
  G-->>B: 204
```

## Branches

Add an `alt` for each error branch that matters, and only those: the diagram
shows the contract, not every failure. `opt` is one optional step; `par` is
work that runs side by side.

```mermaid
sequenceDiagram
  accTitle: Answer check
  accDescr: The gate accepts a signed answer and rejects an unsigned one.
  autonumber
  participant B as Browser
  participant G as Gate
  participant S as Store
  B->>G: POST /answer
  alt signature valid
    G->>S: save answer
    S-->>G: ok
    G-->>B: 204
  else invalid
    G-->>B: 403
  end
```

## Loops and notes

`loop` repeats a block while a condition holds; name the condition. A `Note`
adds one short remark; use it for a rule the arrows cannot carry, and write
nothing a label already says. Use `activate` and `deactivate` only when
the lifetime of a call is the point.

A reply the caller does not need (a fire-and-forget event) takes no `-->>`;
leave it out rather than draw an empty arrow.
