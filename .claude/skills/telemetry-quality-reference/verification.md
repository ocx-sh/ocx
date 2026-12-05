---
title: How to Run the Telemetry Gate, and What a Green Run Proves
summary: How to run the six-step telemetry Gate and the depth-file verification blocks, the portable command dialect, positive controls, the local OTLP sink, the ran and did-not-run report, and what was not measured
---

# How to Run the Telemetry Gate, and What a Green Run Proves

Owns the run order of the Gate, the command dialect every verification block uses, the positive-control rule, the local OTLP sink the Python checks carry, and the wording of the report an agent writes after a run. It defines no rows. The rows are the `TEL-*` families in the other depth files; this file says how to run their checks and how to report the result. The step map per use case lives in this file's "What Runs and in What Order".

Contents: [Dates and Versions](#dates-and-versions) · [Setup](#setup) ·
[What Runs and in What Order](#what-runs-and-in-what-order) ·
[The Portable Dialect](#the-portable-dialect) ·
[Positive Controls](#positive-controls) · [The Local OTLP Sink](#the-local-otlp-sink) ·
[The Report](#the-report) · [Not Measured](#not-measured) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Measured 2026-12-04 on a Linux host. Rows: none. Every fact below is a property of the shipped scripts or of the host they were run on; re-check each when the script changes, and when a host or tool version in the table changes.

| Fact | Source and date | Re-check |
|---|---|---|
| The Python checks run on Python 3.11 with the standard library only, as `python3 -I`; `-I` drops the script directory from `sys.path`, so no check imports a sibling module | the scripts, 2026-12-04 | each new check |
| `xargs` exits 123 whenever one grep batch matches nothing, so a `git ls-files ... \| xargs -0 -r grep` block passes on empty stdout, never on exit status | measured on GNU findutils, 2026-12-04; busybox and BSD `xargs` were not re-measured here | each new `xargs` form |
| `pwsh` was absent on the authoring host; the PowerShell rows of `emitter_check.py` print `did not run: pwsh absent` there and the PowerShell static rows still run | `emitter_check.py --self-test`, 2026-12-04 | the first run on a host with `pwsh` |
| Windows, macOS and PowerShell 5.1 behaviour is not measured: the stub child of `carrier_continuity.py` is a POSIX shebang script and the sink ports are POSIX sockets | this set, 2026-12-04 | when a Windows or macOS run exists |
| OpenTelemetry names, versions and stability levels change faster than this file; every pin lives in the depth file that owns the row, with its own date | the depth files | their re-check column |

## Setup

`CHECKS` is `.claude/skills/telemetry-quality-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/telemetry-quality-reference/checks` when installed globally). Run every command from the repository root. Python 3.11 is the only requirement for steps 2 to 6; step 1 needs POSIX `sh`, `git`, `grep`, `xargs`, and `jq` only for the Weaver rows.

Set the scope variables of `telemetry-lint.sh` before step 1. They default to a Rust layout, so a repository with another layout must set them or the lint reads nothing.

| Variable | Holds |
|---|---|
| `LIB_PATHS` | git pathspecs of library code, which builds no Resource and sets no `service.name` |
| `CLI_PATHS` | git pathspecs of short-lived binaries |
| `REGISTRY_PATHS` | the project's own Weaver registry, never a vendored copy |
| `PREFIX` | the reverse-domain prefix as an ERE, for example `com\.example\.`; set it in single quotes: `PREFIX='com\.example\.'` |
| `TEL_DOCS` | each tool's telemetry page |
| `OLD_KEYS` | comma list of old names, only during a rename (`TEL-ATTR-09`) |
| `WEAVER`, `BASE_REGISTRY`, `REGISTRY` | the Weaver binary and the two registries for `TEL-ATTR-21`; skipped while `BASE_REGISTRY` is unset, and then listed under `did not run:` |

`BIN` is the tool under test, `CMD` a representative command that touches the network path. `TOOL_VAR` is the tool's own telemetry variable. `SPAWN_CMD` is a command that spawns a child. `N` and `EXPORT_DIR` are the expected count and the directory of a bulk exporter. The scripts that arm the tool need to know how. Arming flag per script: exit_budget `--tool-var NAME` or `--arm-env KEY=VALUE`, optout_matrix `--var NAME`, canary_payload `--arm KEY=VALUE`, carrier_continuity `--env NAME=VALUE`. Without it the run is unarmed and proves nothing.

## What Runs and in What Order

Run in the order of the rule's Gate block. Step 1 is static and cheap; steps 2 to 6 start the tool. A step that fails is fixed and the run restarts from step 1, because a fix to an exit path can break a name.

| Step | Script | Passes when |
|---|---|---|
| 1 | `telemetry-lint.sh` | prints nothing. It prints offending lines as `path:line:text` |
| 2 | `exit_budget.py` | the armed run at a black-hole listener and at a refused port matches the off run on exit code and stdout, adds no stderr, and stays within budget plus margin of median wall time |
| 3 | `optout_matrix.py` | every off source opens zero connections and writes no id file, and the armed positive control does connect |
| 4 | `canary_payload.py` | no planted canary appears in any byte the sink received, or in any exported file with `--files` |
| 5 | `carrier_continuity.py` | the child sees the known trace id, keeps baggage, and carries no exporter header or canary; under the ignore switch the child does not carry the known trace id |
| 6 | `count_check.py` | the distinct span or log count equals `--expected` and no duplicate key is reported |

Which steps apply follows the use case. The map:

| Use case | Steps |
|---|---|
| CLI | 1, 2, 3, 4, and 5 when it spawns a child |
| CI step, test run, batch job | 1, 2, 6 for a bulk export; 5 when it spawns a child |
| Build converter | 1, 4 with `--files`, 5, 6 |
| Service | 1, 4 |
| Library | 1 only: it emits nothing without a host SDK |
| Desktop app, editor extension, AI agent | 1, 3, 4; 2 on the quit path (desktop app) and for a task-scoped agent run, which obeys the CLI exit rules; 5 when it spawns a child. A service-style agent skips 2 |

A CLI that only exports operator traces still runs step 3: pass its trace switch as `--var` and `--signals traces` (`TEL-USE-17`). No matrix row is skipped.

For the language touched, run the verification blocks of that language's file. For a Collector config, run the blocks of `pipeline.md`. A block labelled `# TEL-XXX-NN` under a row table is that row's check.

## The Portable Dialect

A verification block that is a file search runs on GNU, BSD and busybox. Write it this way or rewrite it.

- File lists come from `git ls-files -z --cached --others --exclude-standard -- ':(glob)...'`, then `xargs -0 -r grep` with `-E -F -e -H -n -l -L -c -o -q -s -v -w -x -i --` only.
- No `-r`, `-P` or `--include`, no `rg`, no `\b`, no `$(...)` or backticks, and no angle-bracket placeholder inside a command.
- A first-stage grep whose output a later stage parses as `file:line:` carries `-H`, because `grep` drops the file name when `xargs` hands it exactly one file. File lists use `grep -l`, never `cut -d:`.
- `-s` hides the `Is a directory` errors that submodule gitlinks cause.
- Test exclusions come in pairs, `':!:*/tests/*' ':!:tests/*'`, because `*/tests/*` does not match a root-level `tests/`.
- A key pattern before `[=:]` allows `["']?` before the separator, so JSON and dict forms match.
- Pass is empty stdout. Never gate on exit status. A block that may legitimately scan an empty scope also prints a canary.
- A command containing `|` never sits in a table cell. It goes in a fenced `sh` block labelled `# TEL-XXX-NN` right under the table, and the cell says `see block TEL-XXX-NN`.
- Logic of the form "file has A and lacks B", and any multi-line match, runs through `checks/file_gate.awk` with `HAS`, `ALSO`, `LACKS` and `FOLD` in the environment, or through a named function of `telemetry-lint.sh`. A gate must exit 0: `git ls-files` lists tracked symlinks whose target is missing, and `file_gate.awk` skips any file it cannot open instead of aborting.

```sh
# file_gate.awk: list files that mention a shutdown call and lack a flush
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*telemetry*/**' \
  | HAS='shutdown\(' LACKS='force_flush|ForceFlush' xargs -0 -r awk -f "$CHECKS"/file_gate.awk
```

A check marked **review list** emits the same lines for compliant and violating code and has no machine pass condition; a reviewer reads the hits. A check marked **gate, runtime** needs a build, a container or a Collector and is not a grep; list it under `did not run:` when the environment is missing.

## Positive Controls

A check that prints nothing proves nothing alone: a scope that is empty, a pathspec that matches no file or a pattern that matches no spelling all print nothing. Every check needs a violating fixture and a compliant twin. The check must print on the first and stay silent on the second.

- The shipped scripts carry their own: `telemetry-lint.sh --self-test` runs every gated check over `fixtures/lint/bad` (must print) and `fixtures/lint/good` (must print nothing). `use-cases-lint.sh v_selftest` does the same for its functions. Each Python check runs `--self-test` over `checks/fixtures/<script stem>/`.
- A new verification block is run on a planted file in a scratch directory, and on its clean twin, before it ships. Watching only the green run is not a test.
- Where a runtime check has an armed run, that run is the positive control: `optout_matrix.py` must see a connection from the armed row, `emitter_check.py` must reach its sink in the armed row. A matrix that never connected reports a finding, not a pass.
- A zero hit count on the target repository counts only after the control hit. State both in the report.

## The Local OTLP Sink

Each Python check that receives OTLP carries its own sink, about 25 lines, because a shared helper cannot be imported under `python3 -I`.

- Receiver: `http.server.ThreadingHTTPServer` on `127.0.0.1`, port 0. The handler counts connections, stores each request body (gzip decoded when `Content-Encoding: gzip`) and answers `200` with `{}`.
- Black hole: a plain `socket` that accepts and never reads, for the dead-endpoint rows (`TEL-RUN-01`, `TEL-RUN-02`). A refused port is the second dead-endpoint shape: bind, read the port, close.
- The bound port is passed to the tool as `OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:PORT`. Never assume a fixed port; a fixed port collides in parallel runs.
- Protobuf bodies are searched raw for canary bytes; JSON bodies are parsed. Neither decodes protobuf, so a canary that the tool encodes (base64, hashing) is not found: the check proves the plain-text and URL-encoded leak, nothing more.

## The Report

An instrumentation change is done when the report names each command, its exit status, the host (operating system and Python version), the use case and the steps it applies to, and what no step decides. List every step of the Gate under `ran:` or `did not run:` with the reason. Narration is not evidence.

An example report (the numbers are illustrative):

```text
ran: telemetry-lint.sh (exit 0, empty output; --self-test printed on bad, silent on good)
ran: exit_budget.py --budget-ms 500 (exit 0; off 41 ms, armed black hole 44 ms, refused 40 ms)
did not run: optout_matrix.py: the tool has no own switch yet (TEL-USE-01 open)
did not run: emitter_check.py PowerShell rows: pwsh absent
not measured: Windows, macOS, PowerShell 5.1
```

A claim marked **UNVERIFIED (2026-12-04)** in a depth file is carried into the report as UNVERIFIED and is never the support of a MUST. A finding the checks cannot decide goes under "needs human review", never under "passed". Never write "telemetry is private", "anonymous" or "compliant" after a green gate: the canary check proves only the fields a canary was planted in, and the opt-out matrix proves only the off sources it lists.

## Not Measured

Host: Linux, 2026-12-04. Not measured: Windows and macOS behaviour (path handling, signal delivery, `TRACEPARENT` key case, file locking), PowerShell 5.1, a real hosted backend's accept and reject behaviour beyond the facts rows, Collector versions other than the pinned contrib build, and any SDK version a depth file does not pin. When the work depends on one of these, say so in the report and mark the dependent claim UNVERIFIED instead of extrapolating from the Linux run.

## What Agents Get Wrong Here

1. **Reading a silent block as a pass.** An empty scope or a mistyped pathspec prints nothing; without the planted-file control the gate is decoration (the dialect rules above).
2. **Gating on exit status.** `xargs` exits 123 for any empty batch (`telemetry-lint.sh` header).
3. **Running the gate against the tool with telemetry off.** Steps 2 to 4 need the armed run and the black-hole listener; an unarmed run proves only that nothing was sent (`TEL-RUN-01`, `TEL-USE-01`).
4. **Pointing the sink at a fixed port, or at a real backend.** A canary check against a real backend leaks the canary (`TEL-PRIV-11`).
5. **Writing "ran" for a step that exited 0 because a prerequisite was missing.** `pwsh` absent, `BASE_REGISTRY` unset (`TEL-ATTR-21`) and an absent tool binary are `did not run:`.
6. **Claiming privacy from a green canary run.** The check covers planted fields only (`TEL-PRIV-07`, `TEL-PRIV-09`).
7. **Extending a Linux result to Windows or macOS.** Not measured, and the report says so.
