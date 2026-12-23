# State diagram

Open this when the question is "what states does one thing pass through, and on
which events": a plan step, a connection, a record's status. If the "states" are
steps of a process, draw an activity instead; see
[`flow-activity.md`](flow-activity.md). Limits are in [`SKILL.md`](../SKILL.md).

Contents: [States and events](#states-and-events) · [Fork and join](#fork-and-join)
· [Composite states](#composite-states)

## States and events

Start with `stateDiagram-v2`. A state is a noun or an adjective: `pending`,
`active`, `done`. Put the event on the transition, after a colon: `pending -->
active: claimed`. Mark the start and the end with `[*]`. Keep to 10 states. A
dead end that has no way out is a finding: leave it visible.

```mermaid
stateDiagram-v2
  accTitle: Plan step lifecycle
  accDescr: A step waits, runs, and ends done or failed; a failed step can retry.
  [*] --> pending
  pending --> active: claimed
  active --> done: tests pass
  active --> failed: tests fail
  failed --> active: retry
  done --> [*]
```

## Fork and join

`<<fork>>` splits one state into parallel ones and `<<join>>` waits for all of
them. Use `<<choice>>` for a branch decided by a condition: label each outgoing
transition with the guard. Give the pseudo-states short ids such as `split` and
`merge`.

```mermaid
stateDiagram-v2
  accTitle: Verify in parallel
  accDescr: Build and test run side by side; the step is done when both pass.
  state split <<fork>>
  state merge <<join>>
  [*] --> split
  split --> building
  split --> testing
  building --> merge: built
  testing --> merge: passed
  merge --> [*]
```

## Composite states

A state may hold a nested machine: `state active { ... }` with its own `[*]`.
Use one level only, and only when several outer transitions share one inner
behaviour. `note right of active: text` adds a remark; keep it to a rule the
arrows cannot carry.

Do not give `accTitle` or `accDescr` inside a composite block: write them once,
at the top, before the first state.
