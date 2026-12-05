# User wave 2 (requirement 14)

- Personas: 7 (`sonnet`), plan personas 9–15, on the 9a2127b4 binary (all FX1 fixes merged).
- Persona 10 (GC breaker) stalled inside the harness after about 40 minutes and produced no report; its zot was
  stopped by the orchestrator. Its area is re-targeted in wave 3.
- Fix steps: FX2-A (launcher compose, `OCX_PATCHES` read), FX2-B (document tag writer, `patch sync` platforms),
  FX2-C (document parse classification, managed fetch refusals, `--check` blocked chain, `--resume`), FX2-D (plain
  output escaping), FX2-E (docs and glossary), FX2-F (torn state readers); P11-W2 was an ADR inconsistency corrected
  by the orchestrator.
- Severity counts as reported: Block 3 (all output safety), Warn 20, Suggest about 25.
- Incidents: one persona again ran a few commands against the operator's real home after a shell lost `OCX_HOME`
  (cleaned up by the persona).
- Outcome: new confirmed Block and Warn findings, so a third wave runs (plan stop condition).

## Block and Warn findings

| Id | Finding | Disposition | Commit |
|---|---|---|---|
| P15-B1 | Version annotation with terminal escapes printed raw in plain `config why` / `patch sync` | fixed: every cell of the new plain reports goes through `sanitize_for_terminal`; acceptance red→green | c2cda94b |
| P15-B2 | Registry, mirror and unknown key names printed raw in plain `config why` / `config test` | fixed, acceptance red→green | c2cda94b |
| P15-B3 | Rule name printed raw in plain `patch why`; rule-name grammar not enforced on read | renderer fixed (c2cda94b); read-side grammar check follows PERF-MATCH | c2cda94b, pending |
| P15-W1 | `config upgrade --check` reason printed raw | fixed | c2cda94b |
| P15-W2 | Over-cap or invalid `config.v2` seed reported as "no tar+gzip layer" | fixed: a `config.v2` artifact reports its own refusal | e59670fc |
| P13-W1 | Launcher run by absolute path does not apply a `package:identifier` rule | by design: `explanation/patches.mdx` states a launcher run by path has no names, so only rules matching every identifier apply; routed launches are covered by an existing test | — |
| P9-W1 | Concurrent cascade pushes race on rolling tags | same last-writer race as `package push --cascade`; documented | b2d2e096 |
| P9-W2 | Registry refusing tag overwrites: cascade push exits 69, retry cannot finish | 81 `document_push_tag_overwrite_refused`, message names written and unwritten tags, identical retry counts as written; acceptance red→green | 996dfd87 |
| P9-W3 | `patch sync` fails 79 when a companion lacks one ship platform | multi-platform sync skips that platform with a warning naming it and the `-p` workaround; `-p` stays strict; acceptance red→green | 30fb7820 |
| P11-W1 | Invalid TOML / non-UTF-8 document exits 78 `managed_config_payload_invalid_toml` | 65 `config_document_invalid` in document mode; legacy payload unchanged | e59670fc, 36737b39 |
| P11-W2 | ADR § 9.7 lists 79 for an absent successor; § 7.8.3 says `unreadable`, exit 0 | ADR row corrected (binary follows § 7.8.3) | 06ce0240 |
| P12-W1 | `config update --check` loses all layers when a moved chain is blocked by `requires` | fixed: the moved layer carries `blocked`; acceptance red→green | 36737b39 |
| P12-W2 | Move guide's "Offer the move" push lacks `--cascade` | fixed (page and script) | 83fd73d7 |
| P12-W3 | Temurin rule prose disagrees with the rule | fixed | 83fd73d7 |
| P12-W4 | Guides say `config test` each file first; a leaf fails 79 before its bases exist | fixed (bases first) | 83fd73d7 |
| P12-W5 | `temurin-cacerts` example triggers the lint the pages teach | fixed (present guard), script updated | 83fd73d7 |
| P12-W6 | `printenv` example shows nothing: default visibility is private | fixed (visibility shown and explained) | 83fd73d7 |
| P14-W1 | Torn `current.toml` silent in `config why` / `upgrade --check` | fixed: readers name the file and `ocx config update`; unit tests | 48269788 |
| P14-W2 | Torn rule-set pin: 74, no remedy, printed twice | fixed: 78 with `ocx patch sync`; unit test | 48269788 |
| P14-W3 | Torn snapshot: bare JSON error | fixed: names the file and `ocx patch freeze`; unit test | 48269788 |

Suggest-level items fixed: `--fact` name rule (bca77973), `--resume` lifts the pause before the sync (36737b39),
rule-set tag moved down warns (30fb7820), glossary terms and two-sense terms (83fd73d7), `OCX_PATCHES` read only when
no tier decides (dd897585). Not fixed, recorded: `config why` `value` stays a TOML rendering (schema subset), JSON passes
bidi/C1 characters (outside the new reports), orphan temp files after a kill, a stopped lock holder blocks
`config update` silently.
