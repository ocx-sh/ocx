# Discussion: [Topic]

<!--
Pre-plan discussion artifact: an interactive elaboration phase before
/hex-plan or /hex-architect. Location: this project's documented
discussions convention, else `.agents/discussions/<slug>.md`. One file per
discussion; the slug derives from the topic and stays stable for its life.
Owner: /hex-discuss. Handoff: /hex-plan; /hex-architect (fast-path input
only at `handed-off → architect`); a spec is never written here directly
(reached via /hex-review's Fold-Back on the converged plan); /hex-loop (at
`handed-off → loop` this artifact is its source and is always kept);
project context via the next /hex-init re-audit.

Every path this artifact names is repo-root-relative (`.agents/adrs/…`,
`hex/hex-core/…`), because the fast path's claim diff resolves paths
mechanically. The artifact is self-contained: a consumer needs no access to
the source conversation, and every file or interface it touches is named.
-->

<!--
Header contract: no schema-version marker (house rule).
State ∈ active | parked | handed-off → plan | handed-off → architect |
handed-off → loop | handed-off → context | handed-off → dropped. The
vocabulary stays in this comment: a literal option list on the State line
reads as a malformed state to every consumer that scans the discussions home.
The shipped value is `parked`, not `active`: /hex-init seeds this file into
the live discussions home, and the always-on hex-state rule fires on
`State: active` there, so an `active` template would arm a repo-wide no-edit
freeze. Entry writes its own `State: active` stub; this value is not copied
into a real artifact.
-->
State: parked · Updated: [YYYY-MM-DD]
<!-- Optional: Participants: [who; turn count; date range] -->
<!-- Written by the drain itself, not by hand: Ratified: [YYYY-MM-DD] → [plan | architect | loop | context | dropped] -->
<!-- Written by the drain with Ratified: Settled: [N] settled, [M] tentative, [K] open (its own line: Ratified: is parsed and carries nothing after the target) -->
<!-- Optional: Confidence: [who ratified; research vintages backing the decisions] -->

<!--
Lazy materialization: each section below appears on its first content (a
research result landing, a captured item, or an explicit user request to
capture). Entry writes the header and nothing else. Section order is fixed
and presence is not: an empty section is not scaffolded.
-->

<!--
Item format, the single home. A bullet in Requirements, Decisions,
Assumptions or Success criteria starts with its status and origin in square
brackets, status first:
- [settled · human] <text>
- [tentative · agent] <text>
- [open · recon] <text>
Status ∈ settled | tentative | open. Origin ∈ human (said by the human) |
agent (proposed by the agent) | recon (found by research or repo reading).
Capture writes `tentative`, or `open` for an unresolved question. Only the
drain's restate gate writes `settled`. An untagged bullet (an artifact from
before item status) reads as `tentative`.
-->

## Intent

<!-- The problem in the user's words; why now. -->

## Non-goals

<!-- What this deliberately will not do. -->

## Requirements

<!-- Provisional prose, tagged per the item format. No C-/S- ids: those originate downstream. -->

## Decisions

<!--
Working positions taken with the user, tagged per the item format.

A design question put to the owner is a `choice`, with a preview on every
option when the options differ in a config key, file format, CLI call, wire
message or file layout (authoring rules and examples: hex-core
references/record-blocks.md). The example stays in this comment:

::::choice[Which format does the config use?]{#config-format}

:::option[TOML]{#o-toml value=toml recommended=true}
TOML fits the other config files in this repository.

- Effect: users edit one new key in the existing file.
- Pro: comments and a typed syntax.
- Con: one more parser in the reader path.
- Cost: half a day.

```toml {title="hex.md config"}
[console]
idle_rung = "wait_call"
wait_ms = 500
```
:::

:::option[JSON]{#o-json value=json}
JSON needs no parser beyond the one already linked.

- Effect: users edit a new file next to the old one.
- Pro: one parser for all config.
- Con: no comments.
- Cost: one day.

```json {title="hex.json"}
{
  "console": {
    "idle_rung": "wait_call"
  }
}
```
:::

::::
-->

## Assumptions

<!-- What is taken as true without being checked, and a hunch or conditional lean with its doubt in the human's words; each tentative until settled. -->

## Success criteria

<!-- How the outcome is judged, stated so it can be observed. -->

## Threads

<!-- Open and closed discussion threads. -->

## Research

<!-- One entry per landed research artifact, by path. -->

## Related

<!-- Links to other ADRs, plans, discussions and resources. -->

## Open questions

<!--
Carried, not blocking: the receiving orchestrator's docket. Entries may
carry the house marker:
`- [NEEDS CLARIFICATION: <question>] Recommended: <answer> — <reason>`
The example stays in this comment: the section is materialized on its first
real entry, with no placeholder one.
-->

## Verification

<!-- How the eventual work is checked, once drained. -->
