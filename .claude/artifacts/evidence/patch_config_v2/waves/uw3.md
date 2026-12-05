# User wave 3 (requirement 14)

- Personas: 7 (`sonnet`) on the e343c373 binary (all FX2 fixes merged): 9b rolling tags, 10b GC breaker (re-run of the
  wave-2 persona that stalled), 11b CI contract, 12b docs follower, 14b crash and torn state, 15b output safety, and a
  fresh area, 16 enterprise registry and mirror admin.
- The stalled wave-2 GC persona reported late (binary 9a2127b4); its findings are folded in below.
- Fix steps: FX3-A (GC roots and recovery remedies), FX3-B (chain mirror validation, document digest mismatch), FX3-C
  (config reports), FX3-D (tag-immutable registries, companion platform message), FX3-E (docs, `config test` chain),
  FX3-F (one terminal escaper, seed re-sync), FX3-G (torn blob and pin repair, legacy snapshot), FX3-H (chain read
  race, env cells), PERF-MATCH (rule-name grammar on read).
- Severity counts as reported: Block 5, Warn 28, Suggest about 25.
- Outcome: new Block and Warn findings, so a fourth wave runs (plan stop condition).

## Block and Warn findings

| Id | Finding | Disposition | Commit |
|---|---|---|---|
| P15b-B1 | `package env --show-patches` printed a raw-pushed rule name unescaped | Source column escaped; acceptance red→green | b40a5a36 |
| P15b-B2 | Rule-name grammar not enforced on read | a published document whose rule name breaks the grammar is `rule_set_invalid` | 1973f22c |
| P14b-B1 | Torn rule-set blob: `patch sync` reported `unchanged` and never repaired it | sync hash-checks and replaces the blob; acceptance red→green | 12d8e1d4 |
| P14b-B2 | Torn `digest.*` pin: `patch freeze` stuck, sync did not rewrite it | sync re-admits unreadable digest pins; acceptance red→green | 12d8e1d4 |
| P16-W1 | A chain layer with a plain-HTTP mirror the host forbids bricked every command, `config update` included | refresh and adoption refuse such a chain (78, previous chain kept); a stored one is unusable and falls back, so recovery commands run; acceptance red→green | b9a2d362 |
| P16-W2 | Tampered document blob: 65 `managed_config_no_gzip_layer` / 74 `client_io` | 65 `digest_mismatch` on both paths; acceptance red→green | 0e657433 |
| P10b-W4 | `ocx clean` refused (78) when a required chain is unusable | `clean` runs as a recovery command; acceptance red→green | 5053b6d7 |
| P10b-W1, W3 | "run `ocx patch sync`" under a snapshot or offline, where sync is refused | remedy names `ocx import` under a snapshot and "while online" offline; acceptance (offline case did not go red) | 64a1be9f |
| P10b-W2, P14b-W3 | Pin errors named the pin file as the rule source | source reference named, file separately | 64a1be9f |
| P10 (late) W1–W3 | `ocx clean` collected a rule set behind an unknown-format pin, a directory pin, or a corrupt companion pin | all keep everything; sync replaces a directory pin; acceptance red→green | d3418591 |
| P11b-W1 | Failed `config update --resume` (82) dropped the pause | pause kept on every failure; acceptance red→green | d9e9cc84 |
| P11b-W2 | `reference/exit-codes.md` missing `document_push_tag_overwrite_refused` | page regenerated | dbcfdeac |
| P11b-W3 | `config why` `keys[].value` is TOML text | by design (ADR § 7.14, schema subset); documented in field, help and reference | ce79c94d |
| P11b-W4 | `config why` on a torn required chain said `source_kind: none` | new value `unusable`; acceptance red→green | ce79c94d |
| P11b-W5 | `config upgrade --help` claimed 75 for an unreachable successor | help and page say `unreadable`, exit 0 (§ 7.8.3) | 97b755b5 |
| P9b-W1 | 81 on a refused version tag gave the rolling-tag remedy | names "publish a new version" for the primary tag | 35da925d |
| P9b-W2 | `patch sync -p <platform>` said "package not found" | names the missing platform (sync and discovery; `package env -p` resolve path unchanged) | cce74cb3 |
| P9b-W3 | `--check` showed a deleted base as `unreachable`, exit 0 | drift `not_found` counts as drift; top-level `blocked`; acceptance red→green | 496862a2 |
| P9b-W4 | `package push --cascade` on a tag-immutable registry exited 69 raw | 81 with written and unwritten tags, one shared error with documents (tests written with the fix) | 35da925d |
| P12b-W1 | Docs said a host "keeps its accepted state" under `signatures = "required"` | pages state the fallback and the remedy | 26003fc0 |
| P12b-W2 | `config test` accepted a chain `config push` refuses | `config test` runs the push's chain resolution; acceptance red→green | 9b9197c8 |
| P12b-W3 | A policy-refused successor shows `unreadable` without explanation | status table explains it and points at `reason` | 26003fc0 |
| P14b-W1 | Torn legacy `snapshot.json` silent in read-only commands | loader warns with the `config update` remedy; acceptance red→green | 449502ca |
| P14b-W2 | Emptied legacy `config.toml` accepted | snapshot records `payload_digest`; a mismatch is reported (hosts with an older snapshot are covered after their next update) | 449502ca |
| P15b-W1, W2 | Notice and registry-error escaping left CR, bidi and zero-width raw | one shared escaper covering C0, DEL, C1 and `Cf`; the warning formatter uses it | c43d583b |
| P15b-W3 | `config setup` re-run over a `config.v2` seed re-synced every time; intermittent 78 after refreshes | re-run reports `already_adopted` (acceptance red→green); the chain reader follows back-to-back refreshes (unit red→green; loop reproduction not run) | 5a27b263, f96bfed7 |

Suggest-level items fixed: distinct companion count in `patch sync` (3173d4c1), unreadable pin names the file
(64a1be9f), leading slash in the duplicate-`extends` refusal (776d302d), control characters shown as visible escapes
instead of stripped (69db12d1), plain `env` Key and Value cells escaped (212969aa), maintain-patches examples, glossary
terms and the "config line" sense (26003fc0), `config update` no longer warns about itself (449502ca). Not fixed,
recorded: one skip line per (companion, platform) and repeated trust notices in `patch sync`, no skipped-platform list
in the sync report, `error.context` empty for the new 81/82/79 errors, a partly failed `patch sync` reports only the
error document, plain-HTTP refusal stays 75 (parity with package pulls), `--fact a=1 --fact a=2` accepted.
