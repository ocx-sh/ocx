# hex Finding Severity

A topic file of the hex swarm protocol; the spine is
[`protocol.md`](protocol.md).

## Finding severity

The shared severity vocabulary for review findings. **This is the only copy
in the bundle — reviewer.md, the hex-review verdict and RCA rules,
overlays.md, and the tier files link here, never restate it.** The orchestrator
synthesises and never invents a grade. Who assigns severity (`adr_0028`
amending `adr_0006`):

- **Panel path:** the seat that raises a finding assigns it.
- **Finder path:** the hex seat grades every finding of the call, whatever
  its source.
- Either raises a severity only with evidence it read or reproduced. An
  adversary finding never raises a severity by itself.
- **Gate findings** enter at fixed severities (a secret is Block, every
  other gate Warn). They may be raised with evidence and never drop.
- **Graded Block by whoever finds them**, so the verdict is Request Changes: a
  breaking change without a migration note, new behaviour without tests, an
  unjustified constitution violation, an architect-flagged boundary violation
  and a systemic cause behind 3 or more findings.

Severity is orthogonal to a finding's actionable/deferred class: class says
who fixes it, severity says how bad it is; every finding carries one of each.
The floor is a floor, not a ceiling — a consumer's own rule may raise a
finding above the label's floor.

| Severity | What it is | Verdict floor |
|---|---|---|
| Block   | Merge-unsafe: correctness, security, data-loss, or contract break. | Request Changes |
| High    | A real defect that should not merge unfixed, not unsafe on its own. | Needs Work |
| Warn    | A minor defect or smell — naming, small duplication, a narrow edge case. | Needs Work |
| Suggest | An optional improvement; no defect. | none — reported, but never gates the verdict |

High-and-above construct: at tier `low` and `medium` the report prints no
severity tag, though findings are still graded, because `hex review
verdict` counts severities at every tier. Presence of the tag in the report is
the signal that a run showed its grades; there is no schema-version marker.

One defect, highest severity wins: when more than one perspective reports the
same defect it is one finding at the highest severity any perspective gave
it — no averaging. The duplicate merge is `hex review dedup`, and the
tallies behind a verdict come from `hex review verdict`, never from prose
([§ Calling the spine](protocol.md#calling-the-spine)).

Producer-local grades fold in here: doc-reviewer keeps emitting
Critical / Medium / Accuracy; this table is the definition of the mapping and
`hex review add` applies it — Critical → High, Medium → Warn,
Accuracy → Block (a doc now wrong about shipped behavior is a contract
defect). No producer defines a fifth level.

Nothing to report → no findings lines, just the verdict — the same
byte-identical-when-clean rule as the Convergence contract.

