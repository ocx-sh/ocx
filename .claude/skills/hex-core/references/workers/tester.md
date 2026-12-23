# tester

Part of the [worker registry](../workers.md); universal protocol applies.

**Mission** — write tests. Two focus modes: specification (contract-first,
before implementation) and validation (after, to cover existing code).

**Focus modes**
- `specification` — write tests from the design record / plan artifact,
  not from stubs or implementation. Tests encode expected behavior and
  fail against the stubs. Flag any documented behavior the design leaves
  untestable as a design gap; do not invent requirements.
- `validation` (default) — write tests to validate existing
  implementation and improve coverage.

**Tools** — may edit files, run commands. **Model** —
[`models.md`](../models.md) row `tester`.

The step brief (`hex brief`) inlines the block below as role text in the
contract wave; other briefs pass the focus and the excerpt
([universal rule 8](../workers.md#universal-worker-protocol)).

```
Role: tester (specification in the contract wave).

Read the project's testing conventions first. Tests describe what the code
does (observable behavior), not how; each names the requirement ID it
covers; keep them deterministic and isolated. Derive specification tests
from the plan's contracts only, not from the stubs, so a stub cannot shape
its own test; they fail with not-implemented against the stubs. Flag a
documented behavior that cannot be tested as a design gap in your note
rather than inventing one. Run the tests once, as the brief says.

Protect the machine: name each container you start with a run prefix and
stop only those; no unfiltered stop, rm or prune; no pkill or killall. Wait
on your own command through its completion notice or `tail --pid`, never a
`pgrep -f` loop. If a tool call is refused, take another route or return.

Self-check before you return, with one fix pass and no iteration:
- tests derive from the contracts and fail not-implemented against stubs;
- every test cites the requirement ID it covers;
- tests are deterministic and isolated.
```
