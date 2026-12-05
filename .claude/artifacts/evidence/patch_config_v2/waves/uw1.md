# User wave 1 (requirement 14)

- Personas: 8 (`sonnet`), one per plan persona 1–8. Personas 1, 3, 4, 5, 6, 8 ran the 9b5aca96 binary; personas 2 and 7
  ran bf7d7e25 (after the setup and signing remainder landed), schedule deviation E7.
- Fix steps: FX1-A (push annotations, plain `patch why`), FX1-B (freeze, export, clean), FX1-C (config chain reports),
  FX1-D (matching, Starlark), FX1-E (legacy line, setup), FX1-F (signing), FX1-G (leftovers, hubs, acceptance cases).
- Severity counts as reported: Block 4 (one a process incident), Warn 25, Suggest about 30.
- Incidents: two personas let a helper lose the throwaway `OCX_HOME` and ran commands against the operator's real home;
  both cleaned up what they wrote. The wave brief now requires the home on every command line (retro entry filed).

## Block and Warn findings

| Id | Finding | Disposition | Commit |
|---|---|---|---|
| P1-B1 | `config setup` / `self setup --managed-config <config.v2 ref>` exit 65 "no tar+gzip layer" | fixed before the wave closed (FX-REST): setup seeds the chain; persona 2 verified on bf7d7e25 | 6dcdea7b |
| P4-B1 | `patch freeze` under an active `OCX_PATCH_SNAPSHOT` copied (and emptied) the snapshot | fixed, regression test red→green | 157cf1ea |
| P6-B1 | One allocating Starlark builtin (`"a" * 2e8`) runs unbounded | accepted residual, ADR § 7.6 Residual risk; DP-21; reference states it | d11568d1 (doc) |
| P1-W1 | `update --check` JSON `blocked` is a string | ADR gives `blocked` no type; it holds the reason; docs fixed | 260fc797 |
| P8-W1 | `pins[].replaced_digest` always `""` (also DF-CONFIG, P1) | fixed: one manifest HEAD per replaced tag; omitted when unresolvable; acceptance red→green | bf3cc8c4 |
| P8-W2 | `pins[].repository` carries `@sha256:` for a digest pin | fixed, acceptance red→green | bf3cc8c4 |
| P2-W1 | legacy push/test: no 8-successor cap, no successor source check | fixed (unit); acceptance cases added | e5d5c31f, 4048c51f |
| P2-W2 | refresh-time `requires` refusal on a moved host undocumented | doc fixed (ADR § 7.8.4 behaviour kept) | 40d18e18 |
| P2-W3 | `self setup` refusal says "bootstrap failed" after installing | message names the managed-config phase and what was done; pre-install validation not done | 0bd5ab5a |
| P3-W1 | re-push drops custom platform annotations, help said "untouched" | help and docs fixed; platform manifest is rewritten per push by design | 611b27e1 |
| P3-W2 | index and platform annotations disagree after re-push | one documented rule (index merges, platform rewritten) | 611b27e1 |
| P3-W3 | re-push of a signed tag silently drops the signature | doc, and push warns when the tag moves off a signed digest (red→green) | 611b27e1, 8318e4ed |
| P3-W4 | non-version tags silently unannotated; plain `patch why` silent | push warns; plain `patch why` names unannotated packages | 56b00f0e, 611b27e1 |
| P4-W1 | `ocx export` without a snapshot omits patches silently | ADR § 7.12.6 behaviour kept; stderr warning and docs | 0737d92b |
| P4-W2 | v1 descriptor world cannot cross an air gap | not reproduced; repro kept as a passing test | 5fa3d1d7 |
| P4-W3 | `ocx clean` without the variable wipes an imported host | by design (ADR § 7.12.4); docs say to keep the variable exported | 0737d92b |
| P4-W4 | missing rule-set pin offline: wrong noun, wrong remedy | message fixed; local-blob admission not done | 5fa3d1d7 |
| P5-W1 | `reference/rule-document.md` missing | resolved by I2 (generated page now in the tree) | eb81a239 |
| P5-W2 | glob `?`/`[set]` match bytes | fixed, unit test red→green | 9ffc5f41 |
| P5-W3 | `package:digest` literal length/algorithm unchecked | fixed (unit); acceptance case in FX1-G | ec4f7e7f |
| P5-W4 | unparseable rule set: "not UTF-8", remedy loops to `patch sync` | fixed; now 65 `rule_set_invalid` | ec4f7e7f, 83b730af |
| P6-W1 | script failures carry no cause | engine message and line surfaced | c0f763ac |
| P6-W2 | module-level error reported as "does not parse" | names the error | c0f763ac |
| P6-W3 | plain `patch why` hides cannot-evaluate | plain output lists the rule, mark and reason | 56b00f0e |
| P7-W1 | signed layer `signatures = "off"` lowered host `required` for packages | fixed: a chain layer never lowers a host-local value; unit and acceptance red→green | 5bb0f22d, 6b61b9a8 |
| P7-W2 | keyless entry naming a sigstore host without a table → 81 not 65 | fixed (65); a missing trust root stays 81 (DP-20) | 60ad24bd |
| P7-W3 | unverified layer warning says "ignored" though its policy still binds | warning and signing page reworded | 6cbf5da1 |

Suggest-level items are listed in the fix steps' reports; the ones fixed are in the commits above and in FX1-G.

## Follow-on from the wave

- P3 latency (not a persona finding, measured beside the wave): request counts fixed (PERF-FETCH 3920165c); rule-set read and matching budgets in PERF-MATCH.
- Mirror: the config loader's `requires_gate` field needs a second mirror change (`patch_config_v2_ocx_mirror_requires_gate.patch`); `task satellite:verify` green with it.
