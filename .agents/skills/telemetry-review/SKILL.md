---
name: telemetry-review
description: On-demand review of telemetry and observability changes against the telemetry-quality and telemetry-dashboards rule sets, covering consent and opt-out, payload privacy, crash reporting, exit and flush behaviour, OTEL_* configuration, trace context across processes and CI runs, attribute and metric naming, cardinality, Collector configs, build-tool traces, dashboards, alerts and queries, with every finding citing a TEL rule ID, file and line and a concrete failure scenario. Use when someone asks to review or audit telemetry, OpenTelemetry instrumentation, usage analytics or DO_NOT_TRACK handling, the privacy of a telemetry payload, a Collector config, or a pull request that touches tracing, metrics, exporters, CI trace context or dashboards. Not for writing new instrumentation unless asked (telemetry-instrument), nor for web, docs-site or campaign analytics, consent banners or tracking pixels (marketing-measurement).
license: Apache-2.0
metadata:
  summary: Reviews a diff or named paths against the telemetry rules with static scans, runtime checks and a code read, and reports findings with rule ID, failure scenario and evidence class
  keywords: telemetry,review,audit,opentelemetry,otlp,privacy,consent,do-not-track,collector,trace-context,dashboards,alerts,cardinality,telemetry-review,telemetry-quality
  grim.requires.skills.telemetry-quality-reference: "./telemetry-quality-reference:0"
  grim.requires.skills.telemetry-dashboards-reference: "./telemetry-dashboards-reference:0"
---

# telemetry-review

Contents: [Stop condition](#stop-condition) · [Before you start](#before-you-start) ·
[1 Scope](#1-scope) · [2 Load](#2-load-the-rules) · [3 Static scans](#3-run-the-static-scans) ·
[4 Runtime checks](#4-run-the-runtime-checks) · [5 Code read](#5-read-the-code-in-dimensions) ·
[6 Checklist](#6-the-consent-and-privacy-checklist) · [7 Refute](#7-try-to-refute-each-finding) ·
[8 Report](#8-report) · [Non-Negotiables](#non-negotiables-copy) ·
[Dashboard Non-Negotiables](#dashboard-non-negotiables-copy) ·
[What agents get wrong](#what-agents-get-wrong-here) · [Dates and versions](#dates-and-versions) ·
[Siblings](#siblings)

The `telemetry-quality` and `telemetry-dashboards` rules load when an agent edits a file under
their paths. This skill is the explicit trigger: grade a pull request, a branch, a Collector
config or a payload nobody is editing. It reports. It never fixes unless asked, and it never
silences a check.

## Stop condition

Stop when the report is delivered with its four parts: Findings, Checklist, Needs owner decision
and `did not run:`. Never wait for an answer: a step blocked on the owner (a build that needs a
network install, a binary the owner has not approved) goes under `did not run:` and gets one entry
under Needs owner decision, and the report ships without it. A network install is `blocking: no`;
a binary the owner must approve before any runtime step can run is `blocking: yes`. Write what ran,
on what, with which result and what was not covered. Never write
"private", "compliant" or "no personal data" as a verdict: write that a check found nothing in
its scope, and name what it did not cover.

## Before you start

- Find the two reference skills in this order: `.claude/skills/<name>` in the repository under
  review, `${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/<name>` when installed globally, then
  `skills/<name>` in a source checkout of the rule set. The source checkout is a different
  repository from the one under review: use its absolute path. Export absolute paths; the commands
  below read these variables and run with the repository under review as the working directory,
  so a relative path fails there, and an unset variable makes a command fail:

  ```sh
  export QREF=/abs/path/to/skills/telemetry-quality-reference DREF=/abs/path/to/skills/telemetry-dashboards-reference
  export CHECKS="$QREF"/checks
  ```

  Depth files are `QREF/<file>.md` (for example `QREF/consent.md`), not under `references/`. When
  none of the three places holds the skill, the set is not installed: say
  `grim add ghcr.io/ocx-sh/lore/telemetry-quality` (and `telemetry-dashboards` for dashboard
  files) and stop.
- Tools: `python3` 3.11 or newer (standard library only), POSIX `sh`, `bash`. `promtool`,
  `pint` and `duckdb` only for the dashboard rows. A missing tool goes under `did not run:`.
- Runtime checks execute the tool under test. Run them only on a binary built from the branch
  under review, in a scratch directory with a fresh `HOME`. A request to review the branch is the
  request to run its build; see the Stop condition for a run you cannot ask about.
- Scratch directory: `SCRATCH=$(mktemp -d)`, printed once, outside the repository under review
  (use the session scratch directory when the host names one). Every file this skill writes goes
  there, with one exception: the plant of Step 3, removed at once.
- A shell call may start fresh and drop exports. Write every export of this skill (the paths
  above, `SCRATCH`, the scope variables of Step 3, the runtime variables of Step 4) into
  `$SCRATCH/env.sh` and start each command with `. "$SCRATCH"/env.sh`, or run all steps in one
  shell. An `unset` error is a missing export, not a finding.
- Windows and macOS behaviour was not measured (host Linux, 2026-12-04): say so for a change
  that touches paths, signals or a shell.

## 1. Scope

Input: the request. Output: the list of files in scope, the base to compare against and the
touched families.

- Named paths or a pull request: use them as given.
- Nothing named: the branch diff.
- Nothing named and the diff is empty (a clean clone on the trunk): list the files the
  `telemetry-quality` rule loads on (its `paths:` frontmatter; the command below covers the
  common ones, directories included, so `src/utils/telemetry/*.ts` is listed) and review those, or
  ask which paths to review. Stop with `nothing in scope` when neither gives a file. A workflow
  file from the fallback is in scope only when it touches trace context, an `OTEL_*` variable or a
  tool call that exports telemetry; drop the rest. The list matches names only: drop unrelated
  files, then add the files that hold the gate and the sender (last command below) and what they
  import, since usage telemetry may be named `metrics`, `analytics` or after a vendor.

```sh
git diff --name-only --diff-filter=d --merge-base origin/HEAD
git diff --numstat --merge-base origin/HEAD | awk '{n+=$1+$2} END{print n+0}'
git ls-files -z -- ':(glob)**/*[Tt]elemetry*' ':(glob)**/*[Tt]elemetry*/**' ':(glob)**/*[Oo][Tt][Ee][Ll]*' ':(glob)**/*[Oo][Tt][Ee][Ll]*/**' ':(glob)**/*[Oo][Tt][Ll][Pp]*' ':(glob)**/*[Oo][Tt][Ll][Pp]*/**' ':(glob)**/*[Oo]bservability*' ':(glob)**/*[Oo]bservability*/**' ':(glob).github/workflows/*' | tr '\0' '\n'   # the empty-diff fallback
git ls-files -z | xargs -0 -r grep -l -I -E 'DO_NOT_TRACK|OTEL_SDK_DISABLED|https?://[^"'"'"' ]*(telemetry|metrics|analytics|ingest|otlp)'   # the gate and the sender
```

Drop agent config (`CLAUDE.md`, `AGENTS.md`, `SKILL.md`, `.claude/`), vendored copies and
generated output. Split a diff over 2,000 changed lines into units by family (consent and privacy,
runtime, correlation, pipeline, dashboards), say the split in the report and review each unit
completely. Done: every file has a family; a file in none is out of scope.

## 2. Load the rules

The 20 Non-Negotiables below are a copy of `rules/telemetry-quality.md`; when the installed rule
differs, the installed rule wins. When dashboard, alert or query files are in scope, also load
the dashboard list below, copied from `rules/telemetry-dashboards.md`. Then read only the depth
files the rule's routing table names for the touched files, plus the language file for each
language touched. Done: you hold the rule IDs that apply to each file.

## 3. Run the static scans

Run from the repository root. Each Python script prints `--help`, exits 0 clean, 1 on findings and
2 on a bad call. The shell scripts have no `--help`: self-test with
`sh "$CHECKS"/telemetry-lint.sh --self-test` and `bash "$CHECKS"/use-cases-lint.sh v_selftest`.
Gate on output, never on the exit code alone. A zero counts only because the self-test shows the
script printing on a planted violation; run the self-test first when you have not seen the script
red. A stderr line ending `unset` (exit 2) means the scan did not run: file it under `did not run:`.
A block that hunts an SDK (`TEL-TS`, and the SDK-keyed rows of other languages) on a tree with no
SDK dependency (`git ls-files -z -- ':(glob)**/package.json' | xargs -0 -r grep -l '@opentelemetry'`
prints nothing) is not a zero: list it under `did not run: tool has no SDK` and read the
hand-rolled telemetry code instead.

Set the scope variables of `telemetry-lint.sh` first (table: `QREF/verification.md`, Setup).
`LIB_PATHS`, `CLI_PATHS`, `REGISTRY_PATHS` and `TEL_DOCS` are space-separated git pathspec lists
(a `:!` exclusion goes in the same string); `PREFIX` and `APPS` are EREs, single-quoted. They
default to a Rust layout (`crates/*`, `com.example`); on another layout the default run reads
almost nothing and looks clean. The lint puts a leading `*` on each plain pathspec (git 2.43 lists
nothing for `dir/*.ts` beside a `:!` exclusion), so write the plain form. `PAGE`, used by the
governance blocks below, is the first file of `TEL_DOCS`. A TypeScript example:

```sh
export LIB_PATHS='src/utils/*.ts :!src/utils/telemetry/*' CLI_PATHS='src/utils/telemetry/*.ts' \
  REGISTRY_PATHS='registry/*.yaml' PREFIX='com\.example\.' APPS='example|cli' TEL_DOCS='docs/telemetry.md' PAGE=docs/telemetry.md
```

- No such code (no library part, no Weaver registry): set the variable to a path that matches
  nothing, for example `LIB_PATHS='.none'`, never leave the Rust default and never guess a scope.
  The lint then prints `canary: LIB_PATHS lists nothing` and exits 1 even with no finding: that is
  the expected message, and the check is `did not run: no such code`. Ignore that line and that
  exit code in the findings count; every other line still counts. The same message on a tree that
  has such code means the variable is wrong; fix it.
- A project with no reverse-domain prefix sets `PREFIX` to the nearest name it ships and lists
  that under `did not run:` as a limit on `TEL-ATTR-04`.
- `TEL_DOCS` takes files. When the telemetry page is a section of a larger document, point it at
  that file and say in the report that the per-page checks read a whole document, not a page.

Before you trust a zero, plant a positive control. The scans read tracked and untracked files of
the repository, so the plant is the one permitted write inside it: an untracked file at a path
the check scans (the checks key on the file path: a name or directory containing `telemetry`,
`otlp` or `otel` for the `TEL` set, a `LIB_PATHS` match for the library checks). Copy the lines
of `QREF/checks/fixtures/lint/bad/src/telemetry/emit.ts` (or `emit.rs`, `emit.py`, `emit.go`
there): they trip `v_attr_08`, `v_sig_08`, `v_time_01` and `v_time_04`. Confirm the scan prints
it, then `rm` the file. On a read-only repository, scan a copy in `$SCRATCH`, or list the control
under `did not run:`. A scan silent on the plant did not read the target tree.

```sh
sh "$CHECKS"/telemetry-lint.sh                    # TEL-ATTR, TEL-SIG, TEL-TIME
bash "$CHECKS"/use-cases-lint.sh v_test_01 v_test_02   # name the checks for the use case, table below
python3 -I "$DREF"/checks/dashboard_lint.py "$DASH_DIR"    # TEL-DASH-02 to 04, dashboards in scope only
python3 -I "$DREF"/checks/burn_lint.py "$RULES_DIR"        # TEL-DASH-08, 09, 11, alert rules in scope only
```

`DASH_DIR` is the directory of rendered dashboard JSON in scope (files with a top-level `panels`),
`RULES_DIR` the Prometheus rule files (YAML with `groups:`); take both from the scoped file list.
Run `use-cases-lint.sh` with check names, never bare: unscoped it runs every desktop, agent and
library check on a tree that is none of those and prints false positives. Pick by use case:

| Use case | Checks and scope variables |
|---|---|
| CLI | none from this script; `telemetry-lint.sh` is its static step. Add `v_test_01 v_test_02` with `TOOL_RE` set when the repository ships a test-run exporter |
| Service | `v_svc_01` to `v_svc_13`; `v_svc_07_lead` needs `SVC_SRC` |
| Library | `v_lib_01` to `v_lib_06` with `LIB_SRC` set to the library's directories |
| Desktop app or extension | `v_desk_01` to `v_desk_06`; `v_desk_04` needs `RENDERER_SRC`, `v_desk_05` needs `APP_STATE_DIR` |
| AI agent | `v_agent_01` to `v_agent_07_lead`; `AGENT_TURN_SRC` for the turn-link check |

For each language touched, copy each fenced `sh` block of the language file's verification
section verbatim into a shell with `CHECKS` exported, run from the repository root, and file
the output per row. Do the same for the blocks of `QREF/pipeline.md` on a Collector config. The
blocks are not rows of the table above them; never feed table text to the shell. A script
whose input is absent goes under `did not run:`.

Also run the blocks of `QREF/crash-and-governance.md` on a tree that collects usage data: the
`TEL-GOV-01` items block with `PAGE` set (each `missing:` line is a missing page item, for checklist
items 12 to 14), the `TEL-GOV-02` locator, the `TEL-GOV-03` anchor, and the crash blocks when the
tool reports crashes. File their output by the table below.

Some checks scan the whole repository. A hit outside the Step 1 scope (a unit string in an
unrelated UI package) is dropped, or filed under Needs owner decision as `out of scope` when it
may matter. A hit in scope takes the severity of its row (Step 7.2); an unknown row goes to Needs
owner decision.

How to file each result:

| Output | Goes to | Evidence class |
|---|---|---|
| a lint line with `path:line:text` | Findings | `ran` |
| a hit that needs context to be a defect | Needs owner decision, until the code is read | `read` |
| a lint that scanned no files | `did not run:` with the reason | none |
| a line that is not `path:line:text`: a scope-level message (`no weaver live-check step`, `skipped (no BASE_REGISTRY)`), a `== name` header, a `checked ...` self-test line | the message after a `==` header is a finding about the tree as a whole (cite the check's row, no `file:line`, evidence `ran`) only when the tree has what the check guards (a Weaver registry for `no weaver live-check step`); on a tree without it file `did not run: not applicable`; a `skipped` or `unset` line is `did not run:` with the message as the reason; a `checked` line is self-test output, file nothing | `ran` or none |

Done: each script has an exit code and its output under `ran:` or a reason under `did not run:`.

## 4. Run the runtime checks

When a binary builds from the branch, run the Gate of the `telemetry-quality` rule. Set `BIN`,
`CMD`, `TOOL_VAR`, `ARM` (the value that arms it; `enabled` and `on` are common, an unrecognised value is off) and `SPAWN_CMD` for the tool; a bulk exporter also sets `N` and `EXPORT_DIR`.
Build with the project's own toolchain; when it is absent on the host, or present but the
project's dependencies are not installed and installing them needs the network (`npm ci`,
`pip install`, `cargo fetch`), put every step under `did not run:` with that reason, add one
`blocking: no` owner decision (approve the install and rerun) and never install from the network.
The commands arm the tool: a compliant tool is off by default, so an unarmed run never connects,
and the check then reports a failed positive control or `VACUOUS`. Never file that output against
the tool until the arming flag is on the command line.

A default-on tool has no arming variable, so `TOOL_VAR` is undefined and the commands above do
not apply as written (never pass the off switch as `TOOL_VAR`). A tool that sends with no switch
set is a `TEL-USE-01` read finding (MUST), whatever the runtime shows. A tool that honours
`OTEL_EXPORTER_OTLP_ENDPOINT` runs these shapes (`OFF_VAR` is its own off switch):

```sh
python3 -I "$CHECKS"/optout_matrix.py --var UNUSED_NAME --off OFF_VAR=1 -- "$BIN" "$CMD"
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --off-env OFF_VAR=1 -- "$BIN" "$CMD"
python3 -I "$CHECKS"/canary_payload.py -- "$BIN" "$CMD"
```

The matrix's "unarmed" rows then fail on a default-on tool, and that output is the evidence
(UNVERIFIED (2026-12-04): none of the three was run on a default-on tool). A tool that posts to a
fixed URL with no override cannot reach these sinks: list the runtime steps under
`did not run: no endpoint override` and cover the off switches and the payload by the code read.

```sh
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --tool-var "$TOOL_VAR" -- "$BIN" "$CMD"   # TEL-RUN-01 to 03
python3 -I "$CHECKS"/optout_matrix.py --var "$TOOL_VAR" --arm-value "$ARM" -- "$BIN" "$CMD"                         # TEL-USE, TEL-PRIV-03
python3 -I "$CHECKS"/canary_payload.py --arm "$TOOL_VAR=$ARM" -- "$BIN" "$CMD"                      # TEL-PRIV-07, 09, 11
python3 -I "$CHECKS"/carrier_continuity.py --env "$TOOL_VAR=$ARM" -- "$BIN" "$SPAWN_CMD"            # TEL-CORR-12, a tool that spawns
python3 -I "$CHECKS"/count_check.py --expected "$N" "$EXPORT_DIR"                                # TEL-RUN-09, a bulk exporter
```

These sinks speak OTLP. A tool with its own endpoint and wire format (a detached child that posts
protobuf to a tool-specific URL) runs them only when it has an endpoint override variable. The
scripts pass `--arm-env KEY=VALUE` and `--arm KEY=VALUE` as fixed values, so start your own
listener and pass its URL, for example
`python3 -I "$CHECKS"/canary_payload.py --arm "$TOOL_VAR=1" --arm "TOOL_ENDPOINT_VAR=http://127.0.0.1:PORT/" -- "$BIN" "$CMD"`
(then read the bytes your listener received). `optout_matrix.py` has no such flag. Without a
listener, list the steps under `did not run:` and cover the payload by the code read.

A binary that does not build, a tool that spawns nothing and a tool with no bulk export put the
matching step under `did not run:` with that reason. A failing run is a finding with the output
as evidence: quote the shortest decisive line. Never report a static pass as a runtime pass.
Done: each step has an exit code or a named `did not run:`.

## 5. Read the code in dimensions

Evidence class `read`. One pass per dimension, so a pass looks for one kind of defect. Skip a
dimension the diff does not touch and say so.

1. **Consent and privacy**: the arming gate, the off ladder, ids, the exported field list, the
   never-collected list, crash reporting, the page. Use [the checklist](#6-the-consent-and-privacy-checklist).
2. **Runtime and config**: the exit deadline, processor and flush on every exit path, retries,
   queue size, the `OTEL_*` reads, URL construction, init failure.
3. **Correlation and CI**: how context enters and leaves, the parent ladder, wrappers, headers,
   CI identity, reruns, dispatch hops, metric dimensions.
4. **Vocabulary and signals**: names and prefixes, the primary signal, cardinality, units,
   clocks, renames.
5. **Pipeline**: Collector pin, processor order, queue, redaction placement, bind and auth, derived
   metrics, the shipped canary test.
6. **Build tools**: cache-key inputs, converter parent, field allow-list, timestamps, cache truth.
7. **Dashboards and queries**: generator and render, units and descriptions, quantile shape,
   burn windows, staleness, recipes with goldens.

Done: each dimension in scope has findings, `clean` or, when every step that would grade it was
under `did not run:` and no code was read, `not graded`.

## 6. The consent and privacy checklist

Each item is yes, no or `not decided`; the answers go into the report's Checklist section. A
"no" is a finding and names the rule to fix. Items 1, 2,
5 and 6 need a run; when the binary did not build, answer `not decided (did not run)` and list the
step under `did not run:`. Items 1 and 6 may instead be answered from the code when it decides
them (no arming gate anywhere on the path to the send is a "no" for item 1, evidence `read`); an
id created in a dependency that is not in the tree (for example a package the tool imports and
did not vendor) is `not decided`, naming the package. Items 12 to 14 read the telemetry page. A
tool with no page, or one whose documentation sits only in help text, answers "no" at the
severity of the `TEL-GOV-01` item it lacks (MUST for items 1 to 6 and 14, SHOULD for 7 to 13)
when the tool collects usage data, and `not in scope` when it sends nothing. Report that as one
`TEL-GOV-01` finding at MUST that lists the missing items, not one finding per item; a page that
exists as a section of a larger document is a page, and its missing items are graded as written.

1. No byte, no id file and no marker before arming; the positive control row connects (TEL-USE-01).
2. Any off source beats any on source, `OTEL_<SIGNAL>_EXPORTER=none` included; one matrix row per
   source plus a positive control (TEL-USE-03, TEL-USE-14).
3. `DO_NOT_TRACK` and the tool variable parse toward off; an invalid value warns by name only
   (TEL-USE-04, TEL-USE-05).
4. `OTEL_*` alone never arms; CI and agent detection are tags only (TEL-USE-07, TEL-USE-10).
5. `log` mode prints the byte-exact payload and opens no socket (TEL-USE-09).
6. The id is a UUID v4, created only on an armed run with a destination, no-clobber, never in CI,
   deleted on opt-out (TEL-PRIV-02, TEL-PRIV-03, TEL-PRIV-05, TEL-PRIV-14).
7. The usage record has no trace context; the invocation id is `service.instance.id` and the
   dedup key (TEL-CORR-11, TEL-ATTR-03, TEL-RUN-12).
8. An attribute allow-list from one constants module; the never-collected list matches the
   schema (TEL-PRIV-07, TEL-PRIV-09); a canary harness runs in CI (TEL-PRIV-11, SHOULD).
9. No document calls an id-carrying payload "anonymous" (TEL-PRIV-16).
10. Crash upload sits behind its own switch, with a fixed schema, no message text, Sentry-class
    overrides in place and no minidump (TEL-PRIV-12, TEL-CRASH-02, TEL-CRASH-04).
11. A release build remaps three path prefixes, and `strings` finds no build path (TEL-CRASH-01).
12. The telemetry page has items 1 to 6 and 14 (MUST) and 7 to 13 (SHOULD); its field table is
    checked in CI (TEL-GOV-01).
13. The page names the controller; with a maintainer collector it also names the retention job,
    the Art. 30 record, the Art. 28 agreement, the transfer basis, the IP drop and deletion by id
    (TEL-GOV-02, TEL-GOV-05, TEL-PRIV-15).
14. A field change bumps `schema_version` and the page in one change (TEL-GOV-03).
15. A managed switch disarms everywhere, arms only toward an operator destination and loses to a
    user off (TEL-GOV-04).
16. An installer sends nothing unless armed; an update check is listed with its own switch
    (TEL-USE-12, TEL-USE-13).
17. Every legal statement names its jurisdiction and date and says "not legal advice"
    (TEL-GOV-01 item 13); the Omnibus is written as a proposal; EDPB 2/2023 is cited as
    Version 2.0, never "draft" (TEL-USE-01, TEL-PRIV-16).

Done: every item has yes, a finding, `not decided (did not run)` or `not in scope`.

## 7. Try to refute each finding

Before you report, try to show the code is safe. This is where false positives die.

1. Quote check: `git -C REPO grep -qF -- "QUOTE" -- FILE` succeeds (REPO is the repository under
   review; the quote is a fragment of one physical line, at most 120 characters, so cut a long
   line to a distinctive fragment), or the finding is invented. The quote must sit on the cited
   line. A finding about a whole page or tree (`TEL-GOV-01`, a missing gate) cites the file with
   no line and quotes the page's first heading, or names the tree and omits the quote. A multi-line call such as `track("e", {` with the sensitive key on the next
   line cites the key's line and quotes the key, not the call.
2. Rule check: the cited ID exists in the installed rule set and its severity is the row's. Look
   it up: `grep -h "^| TEL-USE-05 " "$QREF"/*.md "$DREF"/*.md | awk -F'|' '{n = NF - 1; print $n}'`
   prints the last column, the severity; a row whose cells contain a pipe is read from the file.
3. One defect, one finding: deduplicate by `file:line` and quote.
4. Hedged wording ("may", "might", "potentially", "could") means the finding is not established:
   move it to Needs owner decision.
5. A finding with no failure scenario (the input, the state and the wrong outcome) is a style
   opinion: drop it.
6. A finding that the code contradicts on a second read, or that a pinned decision of the rule
   covers, is dropped. Re-arguing a pinned decision is not a finding. A behaviour the tool's own
   page documents is not a pinned decision: when it violates a MUST row (a project file that
   overrides a stored user opt-out, say) it stays a finding, and the scenario cites the page text.

## 8. Report

One document, written to `$SCRATCH/telemetry-review-report.md` and given to the owner in chat as
the same text; the claim scan below reads that file by absolute path. Order Findings by severity,
then by file.

```
# Telemetry review: TARGET
scope: 14 files, 2 units (consent and privacy, runtime)
ran: telemetry-lint.sh (clean), exit_budget.py (500 ms, 5 runs), optout_matrix.py (14 rows + control)
not touched: build tools, dashboards and queries (the diff has none)
did not run: carrier_continuity.py (tool spawns no children), Windows (not measured)

## Findings
- file: src/telemetry/gate.rs:42
  quote: if env::var("DO_NOT_TRACK").as_deref() == Ok("1")
  rule: TEL-USE-05
  evidence: read
  severity: MUST
  scenario: DO_NOT_TRACK=true is set; the gate does not match, the run is sent
  fix: parse 1, true, yes and on case-insensitively

## Checklist
1 yes; 2 not decided (did not run); 3 yes; 4 yes; 5 no (TEL-USE-09); 6 yes; 7 yes; 8 yes; 9 yes
10 not in scope; 11 not in scope; 12 no (TEL-GOV-01); 13 to 17 yes

## Needs owner decision
- topic: consent default
  observed: the gate defaults on when the config file is absent
  decision: TEL-USE-02 (SHOULD) needs the owner's recorded decision on the page
  blocking: no

## Counts
1 Finding (1 MUST), 1 Needs owner decision, 5 dimensions clean, 1 not graded
```

Counts: count Findings by severity, Needs owner decision entries, the dimensions with `clean` and
the dimensions `not graded`; write `0 dimensions clean` when none is. A dimension skipped as
untouched is on the `not touched:` line and in no count. A code-read-only
review has no run counts: its `ran:` line names the scripts that ran, or reads `ran: none`.

`blocking: yes` means the decision gates the merge: the row is MUST, or a MUST row cannot be
graded until the owner answers. `blocking: no` means the owner may answer after the merge.

Per finding: `file:line` (the file alone for a whole-page or whole-tree finding), a verbatim
`quote` of at most 120 characters, `rule` (a TEL ID),
`evidence` (`ran` for a script or runtime result, `read` for the code), `severity` inherited from
the row (a row that splits severity by item, such as `TEL-GOV-01`, gives the severity of the item
the finding names), a `scenario` with the input and the wrong outcome, and a one-line `fix`. Code-read
findings use "the source shows". A `ran` finding names the script and the line of output.

Run the claim scan on your own report before you hand it over; it prints nothing on a pass:

```sh
grep -nEi 'is (fully )?(private|compliant|gdpr[- ]compliant|anonymous)|no personal data|privacy[- ]safe|complies with' "$SCRATCH"/telemetry-review-report.md
```

## Non-Negotiables (copy)

A copy of the table in `rules/telemetry-quality.md`, so this skill works when the rule is not
loaded. The installed rule wins on any difference.

| # | Rule | ID |
|---|---|---|
| 1 | Usage telemetry is off until a user, operator or committed config arms it. An `OTEL_*` endpoint, header or protocol never arms it. An installer or postinstall hook sends nothing and writes no id. A server response never arms it or sets its destination. A committed config never overrides a user's stored off, and an unreadable or outdated consent record means off. | TEL-USE-01, TEL-USE-07, TEL-USE-12, TEL-USE-16, TEL-USE-18, TEL-USE-21, TEL-USE-22 |
| 2 | Keep one off ladder in the tool's own gate, and any off beats any on: never-send commands, `DO_NOT_TRACK` (1, true, yes, on), `OTEL_SDK_DISABLED` (case-insensitive true), `OTEL_<SIGNAL>_EXPORTER=none`, the tool variable. An unrecognised tool value is off with one warning. CI and agent detection are tags, never consent. | TEL-USE-03, TEL-USE-04, TEL-USE-05, TEL-USE-06, TEL-USE-10, TEL-CFG-05 |
| 3 | Export only keys from one checked-in constants module with literal keys and bounded values. Never export argv, flag or env values, paths, user or host names, error text or URLs with userinfo. Never call a payload that carries an id "anonymous". A request the user asked for carries no usage field in its `User-Agent` or headers unless armed. GenAI prompt and completion content capture is off unless its switch is set. | TEL-PRIV-07, TEL-PRIV-09, TEL-PRIV-16, TEL-USE-15, TEL-AGENT-03 |
| 4 | The only stable id is a CSPRNG UUID v4, created only on an armed run that has a destination, no-clobber, read defensively. A hash is `H(salt, value)` with a never-sent per-installation salt. | TEL-PRIV-02, TEL-PRIV-03, TEL-PRIV-04, TEL-PRIV-06 |
| 5 | Remote crash reporting is off, with zero network calls, until its own switch is on. A crash record carries no message, payload, arguments or environment. A Sentry-class SDK runs with every collection category off. | TEL-PRIV-12, TEL-CRASH-02, TEL-ATTR-08 |
| 6 | Run every telemetry exit path under one absolute deadline enforced outside the SDK. With the endpoint dead, exit code and stdout are byte-identical to a telemetry-off run. An SDK init failure warns and never aborts. | TEL-RUN-01, TEL-RUN-03, TEL-CFG-09 |
| 7 | Never pair a simple processor with a network exporter in a CLI, CI step, test run or batch job. Flush explicitly before every hard exit. A panic hook never opens a connection. | TEL-RUN-04, TEL-RUN-06, TEL-RS-05 |
| 8 | An interactive tool sends one attempt with SDK retries off. Nothing retries a partial success, or a 4xx or 5xx outside the spec's retryable set (408, 429, 502, 503, 504). A spool or mirror never stores headers, tokens or URLs with userinfo. | TEL-RUN-11, TEL-RUN-14 |
| 9 | Pair every bulk export with an expected count from the source of truth. Size SDK queues from that count, never the 2048 default. | TEL-RUN-09, TEL-RUN-10 |
| 10 | A hand-built exporter builds the URL like the spec: a generic endpoint gets `/v1/<signal>`, a per-signal endpoint is used as-is. `OTEL_*` timeouts are milliseconds in your parser and never exported across languages. Never rely on `OTEL_SDK_DISABLED` to silence a child. | TEL-CFG-01..04 |
| 11 | No SDK reads `TRACEPARENT` by itself (probed in eleven runtimes). Extract it once at startup through the propagator. Pass context to a child only in a per-child copy of the environment, never by writing the process's own environment. Keys are upper case. | TEL-CORR-01, TEL-CORR-03, TEL-CORR-04 |
| 12 | A wrapper inherits context by default and never scrubs `TRACEPARENT`, `TRACESTATE`, `BAGGAGE` or `OTEL_RESOURCE_ATTRIBUTES`. It never forwards OTLP exporter headers to a child, `$GITHUB_ENV`, a dotenv, `docker run -e` or meta-data. Baggage keys come from an allow-list. | TEL-CORR-05, TEL-CORR-06, TEL-CORR-07 |
| 13 | Usage telemetry never reads trace context and never carries a trace or span id. Context never crosses containers, `sudo` or ssh unless passed by name. | TEL-CORR-11, TEL-CORR-10 |
| 14 | In CI one trace is one run attempt. On GitHub derive ids with the receiver formula and re-derive in every job, never carry them through job outputs. Adopt a CI-injected context unchanged. Derive an id only as a hash prefix. | TEL-CI-01..05 |
| 15 | Every CI process carries the run id, task name and task run id, and the attempt under your reverse-domain prefix. Run id, attempt, commit and trace id never become metric dimensions or metric resource attributes. | TEL-CI-06, TEL-CI-09 |
| 16 | Mint a random UUID v4 `service.instance.id` per process (the invocation id), never derived from the installation id, host or pid. Never hard-rename, delete or retype a shipped name: rename in the four steps. | TEL-ATTR-03, TEL-ATTR-09 |
| 17 | Declare one primary signal per tool; without an SDK trace pipeline that is one event record per invocation. Never put an identifier or free value on any metric dimension, including View attributes and `spanmetrics` or `count` dimensions. After a `spanmetrics` or `count` connector, drop `service.instance.id` and every per-process identity. | TEL-SIG-01, TEL-SIG-03, TEL-PIPE-12 |
| 18 | Resolve the parent with the five-step ladder: ignore switch, valid inherited `TRACEPARENT`, valid provider-named context such as `CI_TRACEPARENT`, CI derivation, random root. A derived id never overrides a valid carrier. | TEL-CORR-02 |
| 19 | In a Collector config: `memory_limiter` first, receivers on loopback unless auth and TLS are set, an allow-list before every exporter that leaves the trust boundary. | TEL-PIPE-03, TEL-PIPE-07, TEL-PIPE-09 |
| 20 | Never put a per-run value into a build cache-key input. | TEL-BUILD-01 |

## Dashboard Non-Negotiables (copy)

A copy of the Non-Negotiables of `rules/telemetry-dashboards.md`, for dashboard, alert and query
files only. The installed rule wins on any difference.

| # | Rule | ID |
|---|---|---|
| 1 | Ship dashboards as Classic JSON rendered from a committed data spec. Never hand-edit the JSON, and never author in Jsonnet or grafonnet. | TEL-DASH-01 |
| 2 | Make the data source a `$ds` variable. Never write a data source uid or leave an exported `DS_` input. | TEL-DASH-02 |
| 3 | Give every panel a unit (`percentunit` for a ratio) and a description that is the one question it answers. | TEL-DASH-03 |
| 4 | Take quantiles only as `histogram_quantile(q, sum by (le, ...) (rate(...)))`. Never average or sum quantiles. | TEL-DASH-04 |
| 5 | A burn-rate alert joins a long and a short window with `and` and sets no `for:`. | TEL-DASH-08 |
| 6 | Read last-success staleness through `last_over_time(...[7d])`, never on the raw gauge. | TEL-DASH-10 |
| 7 | Pass promtool and pint with the policy config, and prove pint on the seeded negative, which must fail. | TEL-DASH-12 |
| 8 | Read Collector JSON with an explicit schema and `$.` paths. Dedup spans on `(trace_id, span_id)` and group reruns by run id. | TEL-QRY-02, TEL-QRY-03, TEL-QRY-05, TEL-QRY-06 |
| 9 | Never use a bare instant selector on a metric from a short-lived process. Promote `service.version` and the environment instead of joining `target_info`. | TEL-QRY-08, TEL-QRY-09 |
| 10 | Ship a recipe only with its fixture, command, engine version and golden output. Use the DuckDB `otlp` extension only on files under 100 MB. Use a Foundation SDK only pinned. | TEL-QRY-11, TEL-QRY-04, TEL-DASH-07 |

## What agents get wrong here

A review trusts a green script, reports the first plausible reading, or restates a row instead
of citing it. These are the defects a diff most often carries; look for each by ID and cite the
row, not this list.

- **Consent**: the majority design, a narrow `DO_NOT_TRACK` parse, an arming endpoint, a debug
  or notice path that sends, CI counted as installations, an undated legal claim, an off ladder
  nothing exercises (TEL-USE-01, 03 to 07, 10, 14, TEL-PRIV-16).
- **Privacy**: `record_exception(err)`, raw `url.full`, `sys.argv`, all detectors, a regex
  redactor in place of an allow-list, a salt in the payload, an eager id file, a crash reason
  from `str(exception)` (TEL-PRIV-02, 03, 04, 07, 09, 10, 11, 12).
- **Runtime**: trusting `shutdown()` to bound exit, a simple processor "so no span is lost", a
  flush only in `Drop`, `defer` or `atexit`, unbounded retry, headers in a debug spool, a
  pipeline built for one ping (TEL-RUN-01, 04, 05, 06, 11, 14).
- **Config**: `OTEL_SDK_DISABLED=1` as a kill switch, wrong timeout unit, appended `/v1/traces`
  on a per-signal endpoint, one language's behaviour read as universal, init failure that aborts
  the host (TEL-CFG-01 to 05, TEL-CFG-09).
- **Correlation**: expecting an SDK, `docker run`, `sudo` or ssh to carry `TRACEPARENT`, writing
  the process's own environment, forwarding OTLP headers, a wrapper that scrubs context, usage
  telemetry stamped with a trace id (TEL-CORR-01, 03, 05, 06, 10, 11).
- **CI identity**: the run id alone as identity, job outputs carried across reruns, an attempt
  taken from a retry counter, a run id or attempt on a metric dimension (TEL-CI-01 to 04, 09).
- **Vocabulary and signals**: a bare application prefix, a hard rename, an identifier on a
  metric or in a span name, `spanmetrics` left unlimited, milliseconds beside seconds, an
  interpolated span name (TEL-ATTR-03, 04, 09, TEL-SIG-03, 04, 05, 07, 08).
- **Pipeline**: an in-memory queue called persistent, a stale processor id or order, an
  allow-list without `service.name`, a file exporter before redaction, per-process identity in a
  derived metric, a receiver and a closing job both emitting the root (TEL-PIPE-04, 07, 08, 12,
  16, 18).
- **Build tools**: a per-run value in a cache key, the tool's own id as the trace id, whole
  events as attributes, `now()` on a post-hoc span, fields whose names lie about cache
  (TEL-BUILD-01, 02, 04, 05, 06).
- **Dashboards and queries**: a hand-edited render, a missing unit, a quantile over a sum that
  dropped `le`, an alert with no volume guard, a recipe with no golden (TEL-DASH-01, 03, 04, 08,
  TEL-QRY-11).
- **The review itself**: reporting a lint that scanned nothing as clean, and a runtime check as
  run when the binary did not build (`QREF/verification.md`: positive control; a Weaver run on
  zero input is the same defect, TEL-ATTR-06).

## Dates and versions

Read 2026-12-04. The Non-Negotiables above are a copy as of that date, checked against the rule
at each release of this skill. Each depth file dates its own version-specific facts. Claims marked
UNVERIFIED (2026-12-04) never support a Finding at MUST. Not studied: Windows and macOS behaviour,
PowerShell 5.1, profiles, zero-code agents for CLIs.

## Siblings

- `telemetry-instrument`: add or extend telemetry; this skill grades the result.
- `telemetry-correlate`: fix a finding about identity across processes and CI runs.
- `telemetry-analyze`: write a dashboard, alert or query this skill flags.
- `ux-review` (login forms, pages, CLIs), `marketing-review` (marketing claims) and the language
  sets (logging and stream discipline) are not graded here.
