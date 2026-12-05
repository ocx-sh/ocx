# P3 latency measurements (ADR patch_config_v2 § 13.1)

Plan check P3 (`adr_patch_config_v2.md` Appendix A, row P3), step I1e-R. Measured 2026-12-04 on the feature branch
(`hex/patch-system-v2`, tip cf81d234, `ocx 0.7.0`) on a shared, heavily loaded development host.
This host is not a Linux CI runner: the § 13.1 budgets name one, so the CI re-measure (WP13) stays the authority.

The first measurement (step I1e) used the Bazel default acceptance binary, which is an unoptimised `fastbuild`
(161 MB). That is not a release; this file replaces it. Its numbers are kept under "Superseded" only to show the gap.

## Binary under test

`cargo build --release -p ocx --bin ocx` in the worktree, 13 min 18 s with `CARGO_BUILD_JOBS=6` on the loaded host.
`Cargo.toml` has no `[profile.release]` table, so this is Cargo's default release profile: `opt-level = 3`, no LTO,
`codegen-units = 16`, no debuginfo, no strip, `panic = "unwind"`. The shipped binary is the `dist` profile
(`inherits = "release"`, `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`), which was not built:
fat LTO would roughly double an already 13-minute build. `opt-level = "s"` trades some speed for size, so the shipped
binary can differ a little from these figures; the WP13 CI run on the real release artefact is the authority.

## Verdict

Added CPU p95 over the row's baseline, 250 runs per variant, release binary.

| Row of § 13.1 | Budget | Measured | Verdict |
|---|---|---|---|
| Config load, N = 4 x 8 KiB | 2 ms p95 | 1.33 ms CPU (wall p95 5.8 ms, load-inflated) | within on CPU; about 0.3 ms per 8 KiB document |
| Rule-set read, `launcher exec`, 4 x 64 KiB | 3 ms p95 | 26.1 ms; after PERF-MATCH 9.6 ms | over, about 3.2x (was 8.7x) |
| Rule-set read, `self activate --reconcile`, 4 x 64 KiB | 3 ms p95 | 24.4 ms; after PERF-MATCH 9.0 ms | over, about 3.0x (was 8.1x) |
| Declarative matching, 50 packages x 50 rules | 1 ms p95 | 15.9 ms; after PERF-MATCH 1.1 ms (p50 2.9 ms) | at the budget within noise (A/A 0.55 ms), was 16x over |
| Starlark matching, `launcher exec`, 10 rules with 2 scripts | 5 ms p95 | 1.03 ms | within; the scripts add nothing measurable |
| Annotation read | one file read per package | not timed | structural budget, no latency to measure |
| Cold start, `config update` (chain of N documents) | 2 x (documents + rule sets) + referrer lists | 2N + 4 requests | within after step PERF-FETCH: 2N requests (3 documents: 3 manifests + 3 blobs, measured by `test_config_update_fetches_each_document_once_and_reads_stored_blobs_when_warm`); before it, 2N + 4 (the leaf fetched three times) |
| Cold start, `patch sync` (4 rule sets) | same formula | 8 requests = 2 x 4 | within |
| Warm `config update` / `patch sync`, nothing changed | one manifest per document | N manifests, 0 blobs (`config update` 3 documents; `patch sync` 1 rule set, `test_patch_sync_warm_run_requests_manifests_and_no_blob`); before: 2N, 8 for 4 rule sets | within |

## Method

- "Added" is the p95 (or p50) of the variant's runs minus the p95 (or p50) of the baseline's runs. Variants run
  interleaved, one run of each per round in shuffled order, so slow load drift hits every variant alike.
  3 warm-up rounds are discarded; 250 measured rounds per latency row (250 runs per variant); every run exited 0.
- Each run is `fork`/`exec` of the binary under test with a minimal environment (`OCX_HOME`, `OCX_INSECURE_REGISTRIES`,
  `OCX_CONFIG` or `OCX_MANAGED_CONFIG`), stdout and stderr to `/dev/null`. Wall time is `perf_counter_ns` around spawn and
  `wait4`; CPU time is `ru_utime + ru_stime` from `wait4`. `hyperfine` is not in the toolchain.
- **Verdicts rest on added CPU time.** The host ran at load average 20 to 40 on 12 hardware threads, so wall p95 carries
  queueing noise: an A/A control (the baseline listed twice) shows a wall p95 difference of 0.65 to 17.8 ms against
  at most 0.17 ms for CPU time. Wall figures are in the table for completeness. The release binary is far cheaper than the
  fastbuild one (a base invocation is 15 to 16 ms of CPU, against 45 to 50 ms), so the noise floor is lower than in the first run.
- Fixtures are unchanged from step I1e, in a throwaway zot (toolchain zot, `zot_config()` of `test/src/zot.py`, free port,
  info log), reused as published:
  - Config chains: linear chains of 1, 4 and 16 `config.v2` documents, each about 8 KiB (15 `[facts]` keys of 500 bytes), each
    `extends` the previous one by tag. `config update` ran before timing. Command: `ocx --offline env` in a project with one
    locked tool. Baseline: a home with no managed tier.
  - Rule sets: declarative rules whose two `when` matchers are both evaluated and never match (a `version` match on the
    version annotation, then a `glob` on the identifier), so no companion is composed. 4 x 64 KiB is four distinct 256-rule
    documents of about 64.5 KiB each (1024 rules), named in a host config file (`OCX_CONFIG`) and pinned by one `patch sync`.
  - 50 packages: a project with 50 locked tools, `ocx --offline env`; rule set of 50 rules versus one of 1 rule.
  - Starlark: 10 rules, 2 of them script matchers (`match_version` on the annotation; a 1000-iteration loop then
    `match_version`), 8 declarative. Baselines: no rule set, and a 10-rule declarative set.
  - `launcher exec` runs against an installed package with an entry point; the per-prompt path is
    `ocx --offline self activate --reconcile --shell=bash --shell-pid 1` in a consented project directory.
  - Cold start: a fresh `OCX_HOME` per case; requests are the `HTTP API` lines of zot's access log between the start and the
    end of the command.
- Matcher-kind rows (new in this run, profile pointer below): three 50-rule sets, each rule holding one matcher that never
  matches (`version`, `glob`, `literal`), against the 1-rule set, same 50-package `ocx --offline env`, 250 runs.
- Harness (not committed): the scratchpad `p3/` of the run (`setup_reg.py`, `hosts.py`, `bench.py`, `coldstart.py`,
  `analyze.py`, `mk_diff.py`); only `BIN` in `lib.py` changed.

## Machine facts

- AMD Ryzen 5 3600 (6 cores, 12 threads, 2.2 to 4.2 GHz, `schedutil`), 62 GB RAM, Linux 6.8.0, WSL not involved.
- Shared with about five other agent sessions. `uptime` load average (1, 5, 15 min): 63.2 / 46.7 / 46.9 at 15:34 (start of the
  build); 32.2 / 40.3 / 44.9 at 15:49 (start of the latency rows); 29.0 / 30.4 / 37.5 at 15:57 (end).
  Per row (1-minute average, start to end of the row): config load 31.4 to 26.2, launcher 26.2 to 23.7, reconcile 23.7 to 26.1,
  matching 25.5 to 24.7, Starlark 23.9 to 21.8, 50-set stress 20.9 to 19.5, matcher kinds 22.8 to 36.4.
- Base cost of one `ocx` invocation on this host: 15 to 16 ms CPU (`launcher exec`, `env`, reconcile alike); 48 to 54 ms for
  `env` over 50 locked packages.

## Latency rows

Added time over the row's baseline, 250 runs per variant. Wall columns are load-inflated (see Method).

| Row | Setup | Baseline | Runs | Added CPU p50 / p95 (ms) | Added wall p50 / p95 (ms) | Budget | Verdict |
|---|---|---|---|---|---|---|---|
| Config load | `ocx env`, chain of 1 x 8 KiB | no managed tier | 250 | 0.52 / 0.55 | 0.44 / 2.27 | none for N = 1 | informational |
| Config load | `ocx env`, chain of 4 x 8 KiB | no managed tier | 250 | 1.27 / 1.33 | 1.37 / 5.78 | 2 ms p95 | within on CPU; wall p95 not resolvable |
| Config load | `ocx env`, chain of 16 x 8 KiB | no managed tier | 250 | 4.82 / 5.29 | 5.38 / 6.91 | none for N = 16 | informational |
| Rule-set read | `launcher exec`, 4 sources x 64 KiB (1024 rules, 1 package) | no rule sets | 250 | 24.35 / 26.07 | 29.02 / 55.47 | 3 ms p95 | OVER |
| Rule-set read | `self activate --reconcile`, 4 x 64 KiB | no rule sets | 250 | 21.90 / 24.41 | 28.69 / 89.04 | 3 ms p95 | OVER |
| Rule-set read, decomposition | `launcher exec`, 1 source with 1 rule | no rule sets | 250 | 0.99 / 1.02 | 1.67 / 5.84 | none | informational |
| Rule-set read, decomposition | `launcher exec`, 1 source with 50 rules | no rule sets | 250 | 1.96 / 2.13 | 2.48 / 9.20 | none | informational |
| Declarative matching | `ocx env`, 50 packages, 1 source with 50 rules | 1 source with 1 rule | 250 | 14.92 / 15.89 | 14.41 / 35.28 | 1 ms p95 | OVER |
| Matcher kinds | same, 50 rules of one `version` matcher | 1 source with 1 rule | 250 | 11.10 / 11.15 | not analysed | none | informational |
| Matcher kinds | same, 50 rules of one `glob` matcher | 1 source with 1 rule | 250 | 3.68 / 3.41 | not analysed | none | informational |
| Matcher kinds | same, 50 rules of one `literal` matcher | 1 source with 1 rule | 250 | 5.40 / 5.08 | not analysed | none | informational |
| Starlark matching | `launcher exec`, 10 rules, 2 scripts | no rule sets | 250 | 0.75 / 1.03 | 0.40 / -0.55 | 5 ms p95 | within |
| Starlark, decomposition | same 10 rules, 2 scripts | 10 declarative rules, no scripts | 250 | -0.20 / -0.02 | not resolvable | none | scripts cost nothing measurable |
| A/A control | baseline against itself (all rows) | n/a | 250 each | -0.08 to 0.21 / -0.10 to 0.17 | -0.58 to 0.86 / 0.65 to 17.8 | n/a | noise floor |

Absolute values (wall p50 / p95, CPU p50 / p95, ms): config-load base 16.8 / 28.3, 15.4 / 16.6; chain of 4 18.1 / 34.0, 16.6 / 17.9.
Launcher base 20.0 / 51.8, 15.6 / 16.8; with 4 x 64 KiB 49.0 / 107.3, 39.9 / 42.9. Reconcile base 20.7 / 88.6, 16.1 / 17.9; with 4 x 64 KiB
49.4 / 177.6, 38.0 / 42.3. 50-package `env` with one 1-rule set 36.5 / 79.7, 53.0 / 60.0; with the 50-rule set 50.9 / 115.0, 67.9 / 75.9.
Starlark base 16.0 / 28.5, 15.2 / 16.6; with the scripted set 16.4 / 27.9, 16.0 / 17.6.
(CPU p50 exceeds wall p50 on the 50-package rows because `env` composes on several threads.)

### Stress: 50 rule sets x 50 rules (no § 13.1 row)

50 sources of 50 declarative rules each (2500 rules), 50 packages, `ocx env`; 12 runs only (no budget applies).
Versus one 1-rule set: added CPU p50 869 ms, p95 912 ms; wall p50 1066 ms. About 7 us per rule evaluation over 125,000 evaluations.

## Cold start (request counts against zot)

Fresh `OCX_HOME` per case, one run each. "Requests" excludes the `GET /v2/` ping. Bound is
2 x (documents + rule sets) + one per referrer list; no referrer list was requested in any case (no trust policy), and every response was 200.
Counts are identical to the fastbuild run (they do not depend on the build profile).

| Case | Manifests | Blobs | Requests | Bound | Verdict |
|---|---|---|---|---|---|
| `config update`, chain of 1 document | 3 | 3 | 6 | 2 | over by 4 |
| `config update`, chain of 4 documents | 6 | 6 | 12 | 8 | over by 4 |
| `config update`, chain of 16 documents | 18 | 18 | 36 | 32 | over by 4 |
| `config update`, 4 documents + 4 rule sets of 64 KiB | 10 | 10 | 20 | 16 | over by 4 |
| `patch sync`, 4 rule sets (host config) | 4 | 4 | 8 | 8 | within |

(Fixed in step PERF-FETCH: the seed probe's document now feeds the graph fetch, so the leaf is requested once, and a stored config or rule-set blob is read from the store. `resolve_replaced_digests` adds one manifest HEAD per replaced tag entry, only when a pin replaces a tag; it is allowed on top of 2N and is zero in the measured cases.) The constant 4 was the leaf: its manifest and blob are fetched three times in a cold `config update`, every other document once
(defect: deduplicate; § 13.1 names no fallback for it). A second `patch sync` on the warm home again issues 8 requests, the same
as cold: stored blobs are downloaded again although § 7.9 says config blobs are fetched only when missing (defect, also a
`config update` observation in the first run). Bytes are far under the § 13.2 caps (4 x 66 KiB of rule sets).

## Over-budget rows: profile and fallback

No profiler is usable here: `perf` has no tools for kernel 6.8.0-149, `valgrind`, `gdb` and `samply` are not installed, and
`perf_event_paranoid` is 4 without sudo. `strace -ttt` of the launcher run showed the four rule-set blobs read in parallel over
about 10 ms of wall time, then allocation growth (`brk`) and no further resolvable gap. The attribution below is therefore
differential measurement plus reading the code, not a sampled profile: the function names are the cost sites the data
points to, not sampled hot frames. A `perf`-capable host (the CI runner) should confirm them before code moves.

- **Declarative matching, 16x over.** The matcher-kind rows split the 6.4 us per evaluation: a `version` matcher costs about
  4.5 us, `literal` 2.2 us, `glob` 1.5 us, and even the cheapest bounds the row at about 3.7 ms against a 1 ms budget, so a
  per-evaluation fixed cost dominates. Sites, all per evaluation and all allocating:
  - `crates/ocx_script/src/matching.rs:239` re-parses the `VersionSpec` from the string values on every call
    (`VersionSpec::parse`, `crates/ocx_script/src/version_spec.rs:66`), once per (rule, package) although it depends on the rule only.
  - `matching.rs:246` builds the field `label` string, and `matching.rs:201-212` formats the reason and escapes it through
    `render_reason` (`matching.rs:308`) for every verdict, including the vast majority that nobody reads.
  - `crates/ocx_package_manager/src/patch/evaluate.rs:249` clones the rule name and `evaluate.rs:259` builds and moves a
    `RuleReport` for every (subject, rule) pair in `collect_demands` (`evaluate.rs:219`).
  The § 13.1 fallback is per-rule-set field indexes (no format change). The data shows an index alone cannot reach 1 ms:
  the fixed per-evaluation allocations also have to go (compile the version spec once at load, build reasons lazily). A
  field index only removes evaluations, and the 50 x 50 budget row needs the evaluations themselves under 0.4 us.
- **Rule-set read on `launcher exec` and reconcile, about 8x over.** Cost is linear in rules, about 24 us per rule (1 ms fixed
  for one pin and one blob, 2.1 ms at 50 rules, 26.1 ms at 1024). Cost sites are the reader of a published document:
  `rule_set.rs:149` parses the whole document into a `toml::Table` DOM (`parse_table`), then `read_rule` (`rule_set.rs:299`) and
  `read_matcher` (`rule_set.rs:209`) copy every value into owned `String`s and parse each companion with `PackageRef::parse`
  (`rule_set.rs:335`). All of it is paid in every process. The § 13.1 fallback is the pre-parsed form
  `state/patch-rule-sets/parsed/<digest>.bin`, tagged with the matcher generation; it removes this whole share.
- **Config load** is within budget on CPU, so no fallback applies (§ 13.1's cache `state/config-chain/composed/<key>.toml`
  stays unneeded). Wall p95 of 5.8 ms is load noise (base wall p95 is 28 ms and the A/A wall difference reaches 17.8 ms on other
  rows) and should be re-read on the CI runner.
- Starlark matching is within budget by 4 ms; it includes about 1 ms of reading one rule set and will move when the rule-set
  read is optimised, so re-measure then.

## After PERF-MATCH (matcher compile, lazy reasons, stored typed form, shared rule set)

Same host, harness and method as above, 250 rounds per variant, `cargo build --release` of the branch tip against the
pre-change binary (`9a2127b4`), both run in the same session so load drifts alike. Load average 40 to 58 on 12 threads
(higher than the first run, so the "before" figures differ a little from the table above). Added CPU over the row baseline, ms:

| Row | Before p50 / p95 | After p50 / p95 | Budget | Verdict |
|---|---|---|---|---|
| Rule-set read, `launcher exec`, 4 x 64 KiB | 25.6 / 28.0 | 9.0 / 9.6 | 3 ms p95 | OVER, 3.2x |
| Rule-set read, reconcile, 4 x 64 KiB | 20.9 / 24.3 | 8.8 / 9.0 | 3 ms p95 | OVER, 3.0x |
| Declarative matching, 50 x 50 | 17.3 / 19.2 | 2.9 / 1.1 | 1 ms p95 | at budget within noise |
| Matcher kinds, 50 rules, `version` | 10.1 / 10.2 | 1.1 / 0.2 | none | informational |
| Matcher kinds, 50 rules, `glob` | 4.7 / 4.9 | -0.9 / -1.1 | none | indistinguishable from the baseline |
| Matcher kinds, 50 rules, `literal` | 5.4 / 5.3 | -1.3 / -2.5 | none | indistinguishable from the baseline |
| A/A controls (after) | n/a | launcher 0.1 / 0.3, matching -0.3 / 0.55 | n/a | noise floor |

In-process (release, thread CPU time, one 256-rule 66 KiB document): read from TOML 2.68 ms; stored typed form 0.85 ms
(a generic JSON parse of the same bytes alone takes about 1.06 ms); matching 50 subjects x 50 rules 13.5 ms with reasons, 1.0 ms verdict only.

What each change bought: matcher compile once per rule set and reasons only for `patch why` / `patch test` took the
matching row from 15.9 to about 1.1 ms; the stored form (`state/patch-rule-sets/parsed/<digest>.json`, written atomically on
the first read, rebuilt from the verified blob when missing, damaged, for another document or another reader generation, and
pruned once no pin names it) took the four-set read from 18.9 to 10.3 ms (measured at that commit); sharing the parsed set
instead of cloning it saves about 0.3 ms per set. The format is JSON, not the `.bin` of § 13.1: no binary serde crate is in
the workspace and the speed difference was not the limit.

What is left in the two read rows: roughly 0.85 ms of JSON decode per 64 KiB document (3.4 ms for four), about 1 ms of
fixed cost for the first set (pin, manifest and blob read, hash check) and a smaller fixed cost per further set, and the
config chain naming four sources. Getting under 3 ms needs the document not to be decoded in full: a per-rule-set field
index that decodes only the rules a subject can match (the second § 13.1 fallback), or a format that parses faster than JSON.
That is a larger mechanism than this step was scoped for and is left to the owner.

## Stored form as postcard (step PERF-READ)

The stored form is now `state/patch-rule-sets/parsed/<digest>.bin`: a SHA-256 of the payload followed by the `postcard`
payload, tagged with the matcher generation. Same harness and fixtures, Cargo default release build (not `dist`),
200 runs per variant, interleaved, host load average 20 to 50 (1 minute) during the runs.

| Row | Budget | Before (JSON, PERF-MATCH) | After (postcard) added CPU p50 / p95 |
|---|---|---|---|
| `launcher exec`, 4 x 64 KiB | 3 ms p95 | 9.6 ms | 5.5 / 6.6 ms |
| `self activate --reconcile`, 4 x 64 KiB | 3 ms p95 | 9.0 ms | 5.6 / 6.4 ms |

Still about 2x over. One 1-rule set adds about 0.9 ms and one 50-rule set about 0.8 ms (p50), so the fixed cost is
about 1 ms and the rest, about 1.1 ms per 64 KiB set, scales with the rule count (256 rules per set). Postcard decode is
cheap next to that; the remaining per-set cost is most likely rebuilding each rule from its stored form (reference
parse per package, matcher compile), which a flat decode does not remove. Not profiled further in this step.
A per-rule-set field index (the second fallback) would avoid building rules no subject can match.

## Superseded: fastbuild measurement (step I1e)

Same host and fixtures, Bazel `fastbuild` acceptance binary (161 MB, `ocx 0.7.0` of 9b5aca96); base invocation 45 to 50 ms CPU.
Added CPU p95: config load N = 4 15.0 ms; `launcher exec` 182.7 ms; reconcile 160.2 ms; 50 x 50 matching 164.2 ms; Starlark 4.77 ms;
stress 7035 ms. Cold-start counts were the same as above. The optimised build is 7x to 11x cheaper per row and puts config load,
Starlark and the cold-start `patch sync` within budget; three latency rows and the leaf-fetch count stay over.

## Open

- Over budget on an optimised build after PERF-MATCH: rule-set read (`launcher exec` 9.6 ms, reconcile 9.0 ms, budget 3 ms;
  was 26.1 and 24.4). Declarative matching is at its 1 ms budget within noise (1.1 ms, was 15.9). The remaining read cost is
  JSON decode of whole documents (see "After PERF-MATCH"); the next step is the per-rule-set field index.
- Cold-start leaf fetched three times in `config update` (over by a constant 4 requests) and warm `patch sync` re-downloading
  stored blobs: code defects, not budgets to relax.
- The measured binary is Cargo's `release` (opt-level 3, no LTO), not the shipped `dist` profile; confirm on the CI artefact.
- Wall-clock p95 cannot resolve the 1 to 5 ms budgets on this host; the WP13 CI-runner measurement is needed to confirm the
  within-budget verdicts on wall time and to sample a real profile of the two over-budget rows.

## Re-measure on the shipped `dist` build (step PERF-READ2, 2026-12-04)

Binary: `cargo build --profile dist -p ocx --bin ocx` of the feature head (`403976c3`), fat LTO, `opt-level = "s"`,
`codegen-units = 1`, stripped, 32.3 MB, SHA-256 `285c9dd51e187534725166cfbe9f197e5c80b00a5b097c18a85bf5f3ef921ef8`.
Harness, fixtures and method as above (250 interleaved runs per variant, 3 warm-up rounds, A/A control, every run exited 0),
fresh stored forms (`patch sync` of every rule set before the runs), registry not contacted during timing (`--offline`).
Every process ran with its own `OCX_HOME` in the scratchpad; `~/.ocx` was not touched.

Machine: the same 12-thread Ryzen 5 3600, now mostly idle. `uptime` load average (1, 5, 15 min) at the start of the first row:
5.16 / 8.42 / 18.86; row ends: config load 4.97, launcher 5.35, reconcile 5.37, matching 9.12 (my own harness included).
Not a Linux CI runner; the verdicts rest on added CPU, which the A/A control keeps within 0.12 ms.

| Row | Budget | Added CPU p50 / p95 (ms) | Added wall p50 / p95 (ms) | A/A CPU / wall p95 (ms) | Verdict |
|---|---|---|---|---|---|
| Config load, chain of 4 x 8 KiB | 2 ms p95 | 0.70 / 0.72 | 0.60 / 0.83 | -0.08 / 0.01 | within |
| Rule-set read, `launcher exec`, 4 x 64 KiB (1024 rules) | 3 ms p95 | 5.07 / 5.74 | 5.13 / 6.14 | 0.10 / 0.36 | over, 1.9x; accepted, DP-26 |
| Rule-set read, `self activate --reconcile`, 4 x 64 KiB | 3 ms p95 | 5.28 / 6.17 | 5.18 / 6.68 | 0.12 / 0.30 | over, 2.1x; accepted, DP-26 |
| Declarative matching, 50 packages x 50 rules | 1 ms p95 | 1.54 / 2.77 | 2.17 / 1.93 | 0.06 / 0.30 | over, 1.9 to 2.8x; accepted, DP-26 |

Absolute CPU p50 / p95 (ms): config load base 10.52 / 11.85, chain of 4 11.22 / 12.57; launcher base 10.39 / 11.63,
with 4 x 64 KiB 15.46 / 17.37, with 1 rule 10.96 / 12.08, with 50 rules 11.01 / 12.31; reconcile base 11.30 / 12.61, with 4 x 64 KiB
16.58 / 18.78; 50-package `env` with a 1-rule set 47.54 / 54.01, with the 50-rule set 49.08 / 56.78 (CPU exceeds wall:
`env` composes on several threads). Added per rule: (5.07 - 0.57) ms / 1023 rules = about 4.4 us at p50.

Where the per-set time goes (one 256-rule, 27.5 KB stored form, release test profile, thread-local, 300 repetitions, a
temporary timing test not committed): SHA-256 of the payload 0.02 to 0.04 ms, postcard decode into the stored types
0.18 to 0.22 ms, `PackageRef::parse` of the companions 0.17 ms, building the declared matchers (version spec parse, glob
scalar split) 0.4 to 0.5 ms; total `decode` 0.97 ms. Four sets: about 3.9 ms of the 5.1 ms; the rest is the pins and blob
reads, the hash of each blob and evaluating 1024 rules (about 0.4 us each, verdict only). `perf` is installed but
`perf_event_paranoid` is 4, so no sampled profile.

Change tried: compile each declared matcher on first use (`OnceLock`, equality ignoring build state) so a launch builds only
the matchers it evaluates. Built into a `dist` binary (SHA-256 `b8b27d72…78e5955`) and run against the head binary, interleaved by
alternating whole runs, 250 runs each at load 28 to 41 (other sessions): `launcher exec` added CPU p95 7.3 / 7.5 ms against
6.9 / 7.2 ms. No gain, because the fixture's matchers are all evaluated (the `version` one passes, then the `glob` one is
evaluated and fails). Reverted, not committed. A gain exists only where an early matcher rejects, and only a field index
(skip rules by field value before touching them) would cut the evaluated part too.

Verdict and decision: the rule-set read and the 50 x 50 matching rows stay over their design values; DP-26 restates the budgets
(3 ms for up to 512 rules across the sources, 3 ms for 50 x 50) and ADR § 13.1 carries the measured values. The cap-sized
fixture is the worst case the format allows; the field index remains the named next step if a real rule set shows the cost.
The WP13 CI-runner run on the release artefact still confirms wall time.

## 2026-12-05 re-measurement: stored compiled form and field index built

Build: `cargo build --profile dist -p ocx --bin ocx` (fat LTO, `opt-level = "s"`, stripped) of the feature head
`989c3970` (source identical to `1bbc9723` plus the harness), 6 m 22 s wall at `CARGO_BUILD_JOBS=8`, binary SHA-256
`3c1d005f49357a7522b816923217b92dbc6506f87e174e9f7a51d859a0fa7cf2`. Baseline for the comparison: the same head with the two
perf commits reverted (`eaaaff8b`, `42575e52`), SHA-256 `2416c37e849dd5d60770d9968147e541c14974852188ed0e5df074aa67d42dac`.

Host: AMD Ryzen 5 3600 (6 cores, 12 threads), Linux 6.8. Not a CI runner. Load average (1 minute) at the start and end of each
row, all rows timed below the 3.0 limit except where noted: config 2.88 / 3.14, `launcher exec` 2.74 / 2.72, reconcile
2.72 / 2.72, matching 2.77 / 3.27, Starlark 2.79 / 2.82. Baseline run: launcher 2.40 / 2.63, reconcile 2.63 / 3.10, matching
2.67 / 7.19 (another session started during the row, so its numbers are less reliable). In-process benchmarks: 2.78 before,
2.88 after.

Method: the harness `test/manual/patch-latency/run.py`, exactly the Method above: variants interleaved in shuffled order each
round, 3 warm-up rounds discarded, 250 measured rounds, CPU is `ru_utime + ru_stime` from `wait4`, A/A control, throwaway zot,
one `OCX_HOME` per variant under the work directory. The head and the baseline binaries ran in two separate harness runs
(not interleaved with each other), one after the other on the same host.

Fixtures are the harness's own and are not the 2026-12-04 fixtures (that harness was never committed), so absolute numbers do not
compare with the section above; only the baseline column of this section compares. Each rule has a `version` matcher that
admits the package, an identifier `glob` (`*/nomatch…`, no literal prefix, so the field index cannot skip it) that does not,
a `fact` unless-matcher and two companions, one of them digest-pinned.

Added CPU p50 / p95 (ms) over the row baseline, `dist` build:

| Row | Head | Baseline (perf commits reverted) | A/A p95 (head) |
|---|---|---|---|
| Config load, 1 x 8 KiB | 0.27 / 0.46 | not run | 0.15 |
| Config load, 4 x 8 KiB | 0.72 / 0.87 | not run | 0.15 |
| Config load, 16 x 8 KiB | 2.71 / 3.18 | not run | 0.15 |
| `launcher exec`, 2 x 256 rules | 3.52 / 3.84 | 3.75 / 4.22 | 0.12 |
| `launcher exec`, 4 x 128 rules | 3.62 / 3.95 | 4.00 / 4.54 | 0.12 |
| `launcher exec`, 4 x 256 rules (1024) | 6.67 / 7.26 | 7.49 / 8.84 | 0.12 |
| reconcile, 2 x 256 rules | 3.56 / 4.06 | 4.10 / 4.13 | -0.06 |
| reconcile, 4 x 128 rules | 3.60 / 4.16 | 4.18 / 4.47 | -0.06 |
| reconcile, 4 x 256 rules | 6.76 / 7.49 | 7.91 / 8.18 | -0.06 |
| Declarative matching, 50 x 50, process level | 4.76 / 1.53 | 4.18 / 3.75 | -0.39 |
| Declarative matching, 50 x 50, indexable globs, process level | 3.23 / 1.01 | 3.04 / 2.10 | -0.39 |
| Starlark, 10 declarative rules | 0.69 / 0.71 | not run | 0.15 |
| Starlark, 10 rules with 2 scripts | 4.29 / 4.57 | not run | 0.15 |

Added wall p50 / p95 (ms), head: config 4 x 8 KiB 0.68 / 0.56; `launcher exec` 2 x 256 3.53 / 3.86, 4 x 128 3.62 / 4.03,
4 x 256 6.66 / 7.56; reconcile 2 x 256 3.56 / 3.63, 4 x 128 3.60 / 3.96, 4 x 256 6.79 / 7.58; Starlark 2 scripts 4.27 / 4.22.
Absolute CPU p50 / p95: `launcher exec` base 9.15 / 10.27, reconcile base 10.25 / 11.58, 50-package `env` base 53.78 / 65.17.

The matching row at process level cannot resolve 1 ms: the 50-package `env` runs 54 ms of CPU with a 65 ms p95, p50 and p95
added values disagree (4.76 against 1.53), and the A/A wall p95 swings by 3.4 ms. The in-process benchmark is the measure.

In-process microbenchmarks, `cargo test --release -p ocx_package_manager --lib -- --ignored --nocapture`, single thread:

| Benchmark | Result |
|---|---|
| Rule-set read, 1 x 256 rules | stored form 0.78 ms, TOML 3.48 ms |
| Rule-set read, 2 x 256 rules | stored form 1.68 ms, TOML 6.75 ms |
| Rule-set read, 4 x 128 rules | stored form 1.62 ms, TOML 6.86 ms |
| Rule-set read, 4 x 256 rules | stored form 3.23 ms, TOML 13.52 ms |
| Matching, 50 packages x 50 rules, every rule evaluated | 218 us per run |
| Matching, 50 packages x 50 rules, field index | 21 us per run |

Reading. The stored compiled form cuts the in-process read to about a quarter of the TOML parse. At process level it removes
0.1 to 1.6 ms of added CPU p95 (4 x 256: 8.84 to 7.26 on `launcher exec`, 8.18 to 7.49 on reconcile; 2 x 256: 4.22 to 3.84
and 4.13 to 4.06). The process-level cost at 512 rules (3.8 to 4.2 ms) is above the in-process stored-form read (1.7 ms): about
2 ms is spent outside the stored-form read (pin and blob reads, digest checks, building the demand list) and is not
decomposed here, because `perf` sampling is unavailable (`perf_event_paranoid` 4). The field index acts only on rules whose
first identifier matcher has a literal prefix; the launcher fixtures use a prefix-free glob, so no launcher row measures it.
Only the in-process matching benchmark shows it; the process-level matching row shows a 1.5 ms lower p50 with indexable globs, inside that row's noise.

Not measured: the rule-set rows with prefix-bearing globs on `launcher exec`; a Linux CI runner (the `patch-latency` job in
`.github/workflows/deep-repo.yml` is the measurement and has not run).
