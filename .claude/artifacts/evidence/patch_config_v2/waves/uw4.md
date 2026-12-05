# User wave 4 (requirement 14)

- Personas: 7 (`sonnet`) on the 6c98112f binary (FX3 and PERF-MATCH merged): 10c GC breaker, 11c CI pipeline author,
  12c docs follower, 14c crash and torn state, 15c output safety, 16b mirror admin, and a fresh area, 17 security
  operator rolling out signed config and patches (key mode and keyless).
- Fix steps: FX4-A (stderr line forging, usage-error escaping), FX4-B (`config why` trust attribution), FX4-C
  (patch snapshot and clean warnings, import), FX4-D (push retry, torn chain in `--check`, directory squatting),
  FX4-E (required tier with absent state, keep-tag retry), FX4-F (docs), PERF-READ (stored form checksum).
- Severity counts as reported: Block 0, Warn 24 (10 of them documentation), Suggest about 25.
- Held under load: 0 exit-78 reads in about 1,000 reads racing back-to-back refreshes; 450 kill -9 iterations over
  `patch sync`, `config update`, `ocx clean` and `config upgrade` with no failing reader or stray temp file; the host
  never used unverified content in any signing case.
- Incidents: one persona again ran three pushes against the operator's real home after a `$(...)` subshell dropped
  `OCX_HOME` (it deleted what it wrote); two personas' broad `pkill`/`pgrep -f` patterns stopped other personas' zot
  instances, which were restarted.
- Plan cap: four waves. The wave found no Block; its Warn findings are fixed in FX4 below, and anything still open goes
  to the review R as a finding (plan § User waves, stop condition).

## Warn findings

| Id | Finding | Disposition | Commit |
|---|---|---|---|
| P15c-W1 | A registry error body with a line break forged whole stderr lines | every message line break becomes an indented continuation; unit and acceptance tests | 81ea11aa, 3dacd913 |
| P15c-W2 | Usage errors echoed bidi and zero-width characters | clap errors rendered through the shared escaper | f3e0e6cb |
| P17-W1 | `config why` showed a lowered `signatures` from a chain layer as effective | reports the host-local value; the layer's value is a dropped entry; unit red→green | bedda8e0 |
| P10c-W1 | `OCX_PATCH_SNAPSHOT` naming a missing file read as "no snapshot", so `ocx clean` unrooted pins | fails closed (65), names path and variable; acceptance red→green | 562676a9 |
| P10c-W2 | Offline remedy on an imported host without the variable said "run `ocx patch sync` while online" | names the snapshot variable and `ocx import` when digest pins exist | 562676a9 |
| P10c-W3 | `ocx clean` without the variable silently removed imported rule sets | warns about unrooted digest-pinned rule sets, also under `--dry-run` | 562676a9 |
| P10c-W4 | `ocx clean` malformed-pin warning named only the file | names the source first | 562676a9 |
| P11c-W1 | `package push --cascade` retry on a tag-immutable registry contradicted its own 81 message | a tag or keep tag already holding the content counts as written; acceptance red→green | 1f2d1b99, 61041fc8 |
| P11c-W2 | `config update --check` called a torn chain drift | `check_unavailable` with `chain_unusable`; acceptance | 25769c85 |
| P14c-W1 | `config why` silent when a required tier's pointer or legacy snapshot is gone or of an unknown format | `source_kind: unusable` and a warning; `--check` likewise; acceptance red→green | b7f15e90 |
| P14c-W2 | A directory squatting on a state file made `config update` exit 74 | the atomic state write replaces it | e61edc83 |
| P12c-W1…W10 | Documentation: signature requirement blocking package installs on the same registry, the required-seed fail-closed case, companion visibility, maintain-patches order and archive names, `patch freeze` prerequisites, rule-document lower bounds, "descriptor" in a rule-set error, glossary root/anchor/descriptor links | FX4-F | see FX4-F |

Suggest-level items fixed: `[facts]` warning once per command (645936ab), missing `[sigstore]` table named (a2ce39da),
`patch why` says a rule set's signature does not cover companions (0812883c), import warns when patch objects stay
unrooted and the export guide names the variable (807ffd1c), `patch sync` summary wording (e5147598), `config test`
says "your draft" (16b65095), `--check` statuses documented (25769c85), stored rule-set form bound to a checksum and a
squatting directory replaced (5ffdb0fc). Not fixed, recorded: two escape spellings on stderr (`\x1b` from the logging
library's own escaping), a typed SGR sequence passes through usage errors when colour is on, no rolling-tag audit
command for documents, `config upgrade --check` exits 75 where `config update --check` reports `check_unavailable`.
