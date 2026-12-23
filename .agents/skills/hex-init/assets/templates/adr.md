# ADR: [The decision, as a question or a short noun phrase]

<!--
slot-errors-from: 2026-12-06
Architecture Decision Record, guided form. File: this project's ADR
home, else `.agents/adrs/adr_NNNN_[topic].md`. Owner: /hex-architect or
a human. Handoff to: /hex-execute.

Every `##` heading below is a slot. Keep the slots, their names and their
order. The comment under each slot says whether it is required and gives
its bound; `hex lint` checks the same table (slot-missing, slot-empty,
slot-order, slot-long). Write "N/A" under an optional slot you weighed and
skipped; delete an optional slot you never needed. Any other `##` heading
is an extra slot.

Never write a Decisions section: the console builds it from this record.

Mark unresolved ambiguity as
`[NEEDS CLARIFICATION: <question>] Recommended: <answer> — <reason>`,
at most 3, under ## Open questions.
-->

## Metadata

<!-- slot: required · at most 15 lines · the first Status word is
Proposed, Accepted, Rejected, Deprecated or Superseded; anything more goes
on the Status note line -->

**Status:** Proposed
**Status note:** [optional, one sentence]
**Date:** [YYYY-MM-DD]
**Deciders:** [people]
**Tier:** [low | medium | high | xhigh | max]
**Conventions:** [follows | deviates]
**Domain Tags:** [security | data | integration | infrastructure | api | frontend | devops]
**Related:** `[adr_NNNN](adr_NNNN_topic.md)` · `[plan_x](../plans/plan_x.md)`
**Supersedes:** [adr_NNNN or none]
**Superseded By:** [adr_NNNN or N/A]

One-way door: [none | low | medium | high]

## Context

<!-- slot: required · at most 30 lines · what forces this decision now,
with sources; no option names · keep the diagram when the decision spans
more than one container, else delete it -->

[Context]

```mermaid
flowchart TB
  accTitle: [Name]
  accDescr: [One sentence: what to conclude]
  A["[Container] [type: technology]"] -->|"[what flows, how]"| B["[Container] [type: technology]"]
```

## Decision Drivers

<!-- slot: required · 3 to 7 bullets, each at most 2 lines · most
important first -->

- [Driver]
- [Driver]
- [Driver]

## Industry Context & Research

<!-- slot: optional · at most 20 lines · link the research note and state
the one finding that matters; write N/A if no research ran -->

**Research artifact:** [link]
**Key insight:** [one sentence]

## Considered Options

<!-- slot: required · one choice of 2 to 5 options with previews (2 to 9
without) · each option at most 40 lines · each option: one summary
sentence, at least one Effect item, Pro, Con and Cost items in the same
order in every option, a preview when the options differ in a config key,
file format, CLI call, wire message or file layout · mark at most one
recommended=true and give the reason in its summary · add a matrix for 3
or more criteria -->

::::choice[What should we decide?]{#decision}

:::option[First option]{#o1 value=o1}
[One summary sentence.]

- Effect: [what changes for a user of the tool]
- Pro: [gain]
- Con: [cost or loss]
- Cost: [effort or budget]
- Risk: [optional]
- Consequence: [optional: what follows if this is chosen]
- Touches: [optional: C-ids or paths]

```toml {title="[file › section]"}
[key] = "[value]"
```
:::

:::option[Second option]{#o2 value=o2 recommended=true}
[One summary sentence that says why it is recommended.]

- Effect: [what changes for a user of the tool]
- Pro: [gain]
- Con: [cost or loss]
- Cost: [effort or budget]

```toml {title="[file › section]"}
[key] = "[other value]"
```
:::

::::

## Decision Outcome

<!-- slot: required · at most 15 lines · Recommended Option while
Proposed, Chosen Option once Accepted; the value is an option value -->

**Recommended Option:** [o2]

**Rationale:** [why it beats the others, citing the drivers]

### Consequences

<!-- slot: required · at most 25 lines -->

**Positive:**
- [gain]

**Negative:**
- [cost]

**Risks:**
- [risk]. Mitigation: [how]

**Confirmation:** [how we will know it worked]
Reversibility: [two-way | one-way, and why]

## Sub-choices

<!-- slot: optional · at most 15 rows · smaller decisions you took; the
owner may overturn each with a comment -->

| Axis | Chosen | Alternatives | Why |
|---|---|---|---|
| [question] | [answer] | [others] | [reason] |

## Architectural deviations

<!-- slot: required when Conventions says deviates · at most 15 lines ·
which convention, why, and the simpler alternative rejected -->

N/A

## Interface changes

<!-- slot: required when any option has a preview · one interface-change
per changed surface, with examples and evidence (record-blocks.md) -->

No interface change.

:::not-verified{#nv-1}
- [What no run covers, or "No interface change to verify."]
:::

## Non-Functional Requirements

<!-- slot: required at tier medium and above · fill every axis or write
"not affected" -->

| Axis | Impact of this decision |
|---|---|
| Scalability | [or not affected] |
| Availability | |
| Latency | |
| Security | |
| Cost | |
| Operability | |

## Contracts

<!-- slot: required at tier high and above · group under ### headings ·
each contract at most 12 lines -->

### 1. [Group]

**C-[n] [Name].** [The contract, testable.]

## Scenarios

<!-- slot: required when Contracts exists · one row per scenario -->

| ID | Given | When | Then | Contracts | Test |
|---|---|---|---|---|---|
| S-[n] | [state] | [action] | [result] | C-[n] | `[test_name]` |

## Validation

<!-- slot: required · each item names a test, a command or a scenario -->

- [ ] [check]

## Open questions

<!-- slot: required · at most 3 markers, or the word None. -->

None.

## Links

<!-- slot: optional -->

- [Related record or research]

## Changelog

<!-- slot: required · the console shows it as the timeline -->

| Date | Author | Change |
|---|---|---|
| [YYYY-MM-DD] | [name] | Initial draft |
