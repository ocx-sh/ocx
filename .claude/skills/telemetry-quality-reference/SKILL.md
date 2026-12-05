---
name: telemetry-quality-reference
description: Depth files, checks scripts and templates behind the telemetry-quality rule, loaded on demand. Use when the telemetry-quality rule routes you to a depth file, a check or a template, or when a task cites a TEL-CORR, TEL-CI, TEL-USE, TEL-PRIV, TEL-CRASH, TEL-GOV, TEL-RUN, TEL-CFG, TEL-ATTR, TEL-SIG, TEL-TIME, TEL-PIPE, TEL-MET, build-tool, use-case or language TEL rule ID that the index only summarises. Not for dashboards, alerts or queries, which is telemetry-dashboards-reference.
license: Apache-2.0
metadata:
  keywords: telemetry,opentelemetry,otlp,tracing,metrics,traceparent,trace-context,ci,opt-out,do-not-track,consent,privacy,crash-reporting,collector,semantic-conventions,cardinality,bazel,gradle,maven,cmake,nix,cargo,reference
  summary: Depth files, checks scripts and templates behind the telemetry-quality rule
user-invocable: false
---

# telemetry-quality-reference

Depth for the `telemetry-quality` rule, installed with it. The rule index says which file fits the task. Read that one file; do not read the set.

| File | Holds |
|---|---|
| [use-cases.md](use-cases.md) | The use-case decision table (CLI, CI pipeline, build tool, batch job, service, library, desktop app, editor extension, AI agent, test run) and the test-run rows (TEL-TEST) |
| [correlation.md](correlation.md) | Env carrier, parent ladder, per-child env copy, key case, wrappers, headers, baggage, containers, sudo, ssh, services, usage boundary, hand-built traceparent, continuity test (TEL-CORR) |
| [ci-identity.md](ci-identity.md) | Provider table, one trace per attempt, derivation formulas, adopting injected context, `cicd.*` attributes, dispatch links, sampling across processes (TEL-CI) |
| [consent.md](consent.md) | Legal frame, default off, the off ladder, `DO_NOT_TRACK` and `OTEL_SDK_DISABLED` parsing, notice, `log` state, CI and agent tags, installers, update checks, usage fields in request headers, stored-consent failure modes, generated artifacts, build variants (TEL-USE) |
| [privacy.md](privacy.md) | Identifiers, the id file, salted hashes, the allow-list constants module, redaction, never-collected list, detectors, canary harness, IP handling, session ids in the environment, command-name allow-list, browser and shared ids, local trace files, property scans (TEL-PRIV) |
| [crash-and-governance.md](crash-and-governance.md) | Crash path remap, Sentry settings, local crash file, minidumps; the telemetry page, controller, schema version, managed switch, deletion (TEL-CRASH, TEL-GOV) |
| [runtime.md](runtime.md) | Outer deadline, budgets, dead-endpoint identity, processor choice, hard exit and panic, signals, short-process metrics, queue sizing, retries, spool, detached sender, background thread, hand-built wire body, persisted export (TEL-RUN) |
| [config.md](config.md) | URL construction, protocol, timeout units, kill switch, exporter `none`, resource attributes, precedence, `OTEL_CONFIG_FILE`, the cross-language matrix (TEL-CFG) |
| [vocabulary.md](vocabulary.md) | Pinned semconv tag, `service.*` keys, reverse-domain prefix, Weaver gate, error recording, renames (TEL-ATTR) |
| [signals.md](signals.md) | Primary signal per tool, cardinality, spanmetrics and count connectors, units, constant names, timestamps, exemplars (TEL-SIG) |
| [time.md](time.md) | Monotonic durations, converters take source times, one clock across machines, no local time (TEL-TIME) |
| [pipeline.md](pipeline.md) | Collector pin and ids, `memory_limiter`, persistent queue, batching, allow-list placement, canary, bind and auth, derived metrics, file hand-off, githubreceiver, closing job (TEL-PIPE) |
| [references/facts.md](references/facts.md) | Backend and CI-surface facts with refresh intervals (TEL-F01 to TEL-F79) |
| [build-tools.md](build-tools.md) | Common converter rules, per-build metric set, event-to-signal mapping for Bazel, Cargo, Gradle, Maven, CMake, CTest, Ninja and Nix (TEL-BUILD, TEL-BZL, TEL-CARGO, TEL-GRADLE, TEL-MVN, TEL-CMK, TEL-NIX) |
| [services-and-libraries.md](services-and-libraries.md) | Service identity, sampling, SIGTERM drain, delivery proof, Prometheus OTLP push, RED names; library API-only, scope triple, README, tests (TEL-SVC, TEL-LIB) |
| [desktop-and-agents.md](desktop-and-agents.md) | Host telemetry switch, handoff to a spawned CLI, write-only keys, main-process export; GenAI pin, span names, content capture, MCP `_meta` (TEL-DESK, TEL-AGENT) |
| [rust.md](rust.md) | Crate pins and pairing, exit call, retries off, panic hook, carrier snippet, async context, endpoint path (TEL-RS) |
| [python.md](python.md) | Packages, exporter defaults, timeout unit, carrier snippet, fork, logs, stdlib emitter (TEL-PY) |
| [typescript.md](typescript.md) | Init order, ESM preload, shutdown, carrier, Deno, exact pins (TEL-TS) |
| [shell.md](shell.md) | POSIX sh, Bash and PowerShell emitters, kill and ignore switches, bounded POST, strict `TRACEPARENT` parse, CSPRNG ids (TEL-SH, TEL-PSH) |
| [go-and-dotnet.md](go-and-dotnet.md) | Go module set, `run() error`, `envcar`, `otelslog`; .NET packages, `AddSource`, `AddMeter`, disposal, carrier (TEL-GO, TEL-CS) |
| [jvm.md](jvm.md) | Java SDK versus agent, shutdown, carrier, layered precedence; Kotlin context elements (TEL-JAVA, TEL-KT) |
| [swift-and-cpp.md](swift-and-cpp.md) | swift-otel bootstrap and shutdown, env precedence; C++ ABI, linkage, RAII flush, header-only carrier (TEL-SW, TEL-CPP) |
| [metrics.md](metrics.md) | Metric-set row before an instrument, one histogram per family, temporality, bucket sets, thresholds, CI measures, GenAI metric names (TEL-MET) |
| [metric-sets.md](metric-sets.md) | The nine per-use-case metric tables and which dashboard reads each |
| [verification.md](verification.md) | How to run the Gate, the portable dialect, positive controls, the local OTLP sink, `ran:` and `did not run:`, what was not measured |

## checks/

Scripts the rule's Gate and verification blocks run. Set `CHECKS=.claude/skills/telemetry-quality-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/telemetry-quality-reference/checks` when installed globally). Python scripts need Python 3.11 and the standard library, run as `python3 -I`, take `--help`, exit 0 clean, 1 on findings and 2 on bad usage, and carry `--self-test` over `checks/fixtures/`. Each script that receives OTLP carries its own local sink.

| Script | Rules | Reads or runs |
|---|---|---|
| [telemetry-lint.sh](checks/telemetry-lint.sh) | TEL-ATTR-01 to 06, 08, 09, 20, 21; TEL-SIG-02, 03, 05 to 08, 10; TEL-TIME-01, 04 | the repository, by `git ls-files`; Gate step 1 |
| [file_gate.awk](checks/file_gate.awk) | blocks in any depth file | a git-fed file list; `HAS`, `ALSO`, `LACKS` from the environment |
| [use-cases-lint.sh](checks/use-cases-lint.sh) | TEL-SVC, TEL-LIB, TEL-DESK, TEL-AGENT, TEL-TEST | the repository; `v_selftest` proves it |
| [exit_budget.py](checks/exit_budget.py) | TEL-RUN-01 to 03; TEL-RS-03, TEL-GO-02, TEL-PY-02, TEL-TS-02 | a command, off then armed at a dead endpoint; Gate step 2 |
| [optout_matrix.py](checks/optout_matrix.py) | TEL-USE-01, 03 to 07, 10, 14, 17; TEL-PRIV-03 | a command under every off source; Gate step 3 |
| [header_sink.py](checks/header_sink.py) | TEL-USE-15 | a command's product requests against a local HTTP sink; checks every `User-Agent` |
| [canary_payload.py](checks/canary_payload.py) | TEL-PRIV-07, 09, 11; TEL-PIPE-08; TEL-BUILD-04 | a command or exported files, with planted canaries; Gate step 4 |
| [carrier_continuity.py](checks/carrier_continuity.py) | TEL-CORR-03, 04, 05, 06, 09, 12 | a command that spawns a child; Gate step 5 |
| [count_check.py](checks/count_check.py) | TEL-RUN-09; TEL-QRY-05 duplicate view | OTLP JSON lines files; Gate step 6 |
| [emitter_check.py](checks/emitter_check.py) | TEL-SH-01 to 07, TEL-PSH-01 to 04 | the shipped `templates/otel-span.sh` and `.ps1` |

## templates/

Copy and adapt. Placeholders are `TOOL`, `TOOL_TELEMETRY` and the reverse domain `com.example.`.

| Template | Holds |
|---|---|
| [otel-span.sh](templates/otel-span.sh) | Sourced POSIX sh span emitter (`otel_begin`, `otel_end`, `otel_emit`) |
| [otel-span.ps1](templates/otel-span.ps1) | PowerShell 5.1-syntax emitter (`Send-OtelSpan`) |
| [otel-span.go](templates/otel-span.go) | Go single-span OTLP/HTTP JSON sender for a CLI with no SDK (`SendSpan`); not compiled when written |
| [TELEMETRY.md](templates/TELEMETRY.md) | The per-tool telemetry page (TEL-GOV-01) |
| [collector/gateway.yaml](templates/collector/gateway.yaml) | Pinned gateway: `memory_limiter` first, redaction before export, persistent queue, loopback self-metrics |
| [collector/derive-metrics.yaml](templates/collector/derive-metrics.yaml) | `span_metrics` and `count` with bounded dimensions and `delta_to_cumulative` |
| [collector/file-handoff.yaml](templates/collector/file-handoff.yaml) | OTLP JSON lines file exporter after redaction, rotation capped |
| [collector/canary-test.md](templates/collector/canary-test.md) | The canary file TEL-PIPE-08 looks for: names the gateway and derive-metrics configs and the planted values |
