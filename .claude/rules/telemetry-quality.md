---
paths:
  - "**/*telemetry*"
  - "**/*telemetry*/**"
  - "**/otel*"
  - "**/otel*/**"
  - "**/*_otel*"
  - "**/*_otel*/**"
  - "**/*-otel*"
  - "**/*-otel*/**"
  - "**/Otel*"
  - "**/Otel*/**"
  - "**/*otlp*"
  - "**/*otlp*/**"
  - "**/*Telemetry*"
  - "**/*Telemetry*/**"
  - "**/*Otlp*"
  - "**/*Otlp*/**"
  - "**/*OTLP*"
  - "**/*OTLP*/**"
  - "**/*OTel*"
  - "**/*OTel*/**"
  - "**/*Observability*"
  - "**/analytics/**"
  - "**/analytics.*"
  - "**/*otel_tracing*"
  - "**/*otel_tracing*/**"
  - "**/*otel-tracing*"
  - "**/*otel-tracing*/**"
  - "**/observability*"
  - "**/TELEMETRY.md"
  - "**/instrumentation.ts"
  - "**/instrumentation.js"
  - "**/registry_manifest.yaml"
  - "**/*collector*.yaml"
  - "**/*collector*.yml"
  - "**/.github/workflows/*.yml"
  - "**/.github/workflows/*.yaml"
  - "**/action.yml"
  - "**/action.yaml"
  - "**/.gitlab-ci.yml"
  - "**/.buildkite/**"
  - "**/Jenkinsfile"
  - "**/azure-pipelines.yml"
  - "**/.circleci/config.yml"
  - "**/.bazelrc"
  - "**/.mvn/extensions.xml"
summary: The telemetry quality index for instrumentation, usage telemetry, trace context across processes and CI runs, Collector configs and build-tool traces - the gate, the non-negotiables, and where the consent, privacy, runtime, configuration, vocabulary, pipeline, use-case and per-language depth lives
keywords: telemetry,opentelemetry,otel,otlp,tracing,metrics,logs,traceparent,trace-context,baggage,ci,github-actions,gitlab,opt-out,do-not-track,consent,privacy,crash-reporting,collector,semantic-conventions,cardinality,exit-flush,sampling,bazel,gradle,maven,cmake,nix,cargo,usage-analytics
license: Apache-2.0
repository: https://github.com/ocx-sh/grimoire-lore
metadata:
  grim.requires.skills.telemetry-quality-reference: "./telemetry-quality-reference:0"
---

# Telemetry Quality

Traps, not a tutorial. Every line names a mistake generated telemetry code makes by default: an `OTEL_*` endpoint that arms usage reporting, a simple processor that blocks exit on a dead collector, a wrapper that scrubs `TRACEPARENT`, a run id used as a metric label. Scope: instrumentation code in any language the catalog covers, usage telemetry (consent, payload, crash reports), trace and run identity across processes and CI, Collector configs and build-tool traces. Logging and stream discipline stay with the language sets; tracing-crate log setup with no exporter is `rust-quality`, not this set. Dashboards, alerts and queries are `telemetry-dashboards`.

This rule loads by file name. Keep instrumentation, the attribute constants module and the gate under a path containing `telemetry`, `otel`, `otlp` or `observability`; an adopter overrides that once, in its own layout note.

Terms, used identically in every file: **run id** is the CI run (`cicd.pipeline.run.id`). **Attempt** is the CI run attempt. **Invocation id** is one per process, `service.instance.id`. **Installation id** is the optional stable random id of TEL-PRIV-02. Never call the per-process id a run id.

Contents: [The Gate](#the-gate) · [Non-Negotiables](#non-negotiables) ·
[Where the Depth Is](#where-the-depth-is) · [Severity](#severity) ·
[Siblings](#siblings)

## The Gate

Run it after every change to instrumentation, an exporter, a Collector config or a CI file that carries trace context. The scripts ship in the `telemetry-quality-reference` skill: `CHECKS=.claude/skills/telemetry-quality-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/` when installed globally, `skills/telemetry-quality-reference/checks` in a source checkout). `BIN` is the tool under test and `CMD` a representative command. `TOOL_VAR` is the tool's own telemetry variable and `ARM` the value that arms it (`enabled` and `on` are common; an unrecognised value is off, so a wrong `ARM` makes steps 3 to 5 vacuous). Step 1 reads `LIB_PATHS`, `CLI_PATHS`, `REGISTRY_PATHS`, `PREFIX`, `APPS` and `TEL_DOCS`; the defaults fit a Rust `crates/*` layout only, so set each for any other layout. A `canary:` line in step 1's output, or a scope variable left unset on a non-Rust layout, means step 1 did not run. `SPAWN_CMD` is a command that spawns a child. `N` and `EXPORT_DIR` are the expected count and the export directory of a bulk exporter.

```sh
sh "$CHECKS"/telemetry-lint.sh                                                  # 1 names, signals, cardinality, units, clocks (TEL-ATTR, TEL-SIG, TEL-TIME)
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --tool-var "$TOOL_VAR" -- "$BIN" "$CMD"   # 2 dead endpoint: same exit code and stdout, bounded wall time (TEL-RUN-01 to 03)
python3 -I "$CHECKS"/optout_matrix.py --var "$TOOL_VAR" --arm-value "$ARM" -- "$BIN" "$CMD"                         # 3 every off source opens no connection and writes no id (TEL-USE, TEL-PRIV-03)
python3 -I "$CHECKS"/canary_payload.py --arm "$TOOL_VAR=$ARM" -- "$BIN" "$CMD"                      # 4 planted secrets absent from every exported byte (TEL-PRIV-07, 09, 11)
python3 -I "$CHECKS"/carrier_continuity.py --env "$TOOL_VAR=$ARM" -- "$BIN" "$SPAWN_CMD"            # 5 a tool that spawns children: context in, credentials out (TEL-CORR-12)
python3 -I "$CHECKS"/count_check.py --expected "$N" "$EXPORT_DIR"               # 6 a bulk exporter: landed equals expected (TEL-RUN-09)
```

Steps 2 to 6 apply by use case; `verification.md` says which steps apply to each use case. Run the language file's blocks for each language touched. A Collector config runs the blocks of `pipeline.md`. List every step under `ran:` or `did not run:` with the reason, and fix and re-run until the first run's findings are gone. A green gate proves the six contracts above on the commands run, nothing about a field nobody planted a canary in. Windows and macOS behaviour was not measured (host Linux, 2026-12-04). `verification.md` says how to run each step and what counts as a pass.

## Non-Negotiables

Every line below blocks a merge within the scope it names. IDs resolve through [Where the Depth Is](#where-the-depth-is), where each rule carries its rationale and verification.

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

## Where the Depth Is

Read the file for the work you are about to do, not for the topic it is filed under. One level deep. Depth files, checks scripts and templates ship in the `telemetry-quality-reference` skill this rule requires; load it, or read `.claude/skills/telemetry-quality-reference/<file>` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/` when installed globally).

| Doing… | Read |
|---|---|
| Starting telemetry in a tool, or deciding what a CLI, CI step, build, batch job, service, library, desktop app, editor extension, AI agent or test run emits (use-case table; TEL-TEST) | [telemetry-quality-reference/use-cases.md](../skills/telemetry-quality-reference/use-cases.md) |
| Writing the arming gate, opt-out handling, `DO_NOT_TRACK`, a first-run notice, a payload preview, CI or agent caller tags, an installer, an update check, the off-source test (TEL-USE) | [telemetry-quality-reference/consent.md](../skills/telemetry-quality-reference/consent.md) |
| Choosing an identifier, hashing a value, writing the exported field list, the never-collected list, resource detectors, a canary test, IP handling, the command dimension, request headers (TEL-PRIV) | [telemetry-quality-reference/privacy.md](../skills/telemetry-quality-reference/privacy.md) |
| Adding a crash reporter or Sentry, writing `TELEMETRY.md`, a schema version, a managed off switch, deletion by id (TEL-CRASH, TEL-GOV) | [telemetry-quality-reference/crash-and-governance.md](../skills/telemetry-quality-reference/crash-and-governance.md) |
| Ending a process that exports: exit deadline, flush, processor choice, signals, hard exit, panic hooks, retries, queue size, spool, detached sender, background thread, count check (TEL-RUN) | [telemetry-quality-reference/runtime.md](../skills/telemetry-quality-reference/runtime.md) |
| Reading or writing an `OTEL_*` variable: endpoint URL, protocol, timeout unit, the kill switch, exporter `none`, resource attributes, precedence, `OTEL_CONFIG_FILE`; the per-language behaviour matrix (TEL-CFG) | [telemetry-quality-reference/config.md](../skills/telemetry-quality-reference/config.md) |
| Passing `TRACEPARENT` or `BAGGAGE` to or from a child, wrapper, container or service; an ignore switch; untrusted parents (TEL-CORR) | [telemetry-quality-reference/correlation.md](../skills/telemetry-quality-reference/correlation.md) |
| Run, attempt and job ids; deriving trace ids; GitHub, GitLab, Buildkite, CircleCI, Azure or Jenkins; dispatch hops; a batch job's run id and attempt across scheduler retries (Kubernetes Job, systemd, Airflow, TEL-CI-15); sampling across processes (TEL-CI) | [telemetry-quality-reference/ci-identity.md](../skills/telemetry-quality-reference/ci-identity.md) |
| Naming an attribute, metric or event; `service.*` resource keys; a Weaver registry; renaming; recording an error (TEL-ATTR) | [telemetry-quality-reference/vocabulary.md](../skills/telemetry-quality-reference/vocabulary.md) |
| Choosing spans, records or metrics; metric dimensions and cardinality; `spanmetrics` and `count` connectors; units; span names (TEL-SIG) | [telemetry-quality-reference/signals.md](../skills/telemetry-quality-reference/signals.md) |
| Timing a duration, converting a report into spans after the fact, a cross-machine interval, time zones (TEL-TIME) | [telemetry-quality-reference/time.md](../skills/telemetry-quality-reference/time.md) |
| Writing a Collector config: pin, processor order, persistent `sending_queue` on a durable volume (TEL-PIPE-04), queues, redaction, bind and auth, self-metrics, derived metrics, file hand-off, githubreceiver, the closing job, a backend's protocol (TEL-PIPE; backend facts TEL-F01 to TEL-F79) | [telemetry-quality-reference/pipeline.md](../skills/telemetry-quality-reference/pipeline.md), [telemetry-quality-reference/references/facts.md](../skills/telemetry-quality-reference/references/facts.md), canary template [templates/collector/canary-test.md](../skills/telemetry-quality-reference/templates/collector/canary-test.md) |
| Tracing a build: Bazel, Cargo, Gradle, Maven, CMake/CTest/Ninja, Nix (never instrument inside a Nix derivation, TEL-NIX-01); cache-hit metrics (TEL-BUILD, TEL-BZL, TEL-CARGO, TEL-GRADLE, TEL-MVN, TEL-CMK, TEL-NIX) | [telemetry-quality-reference/build-tools.md](../skills/telemetry-quality-reference/build-tools.md) |
| A long-running service or a library (a library depends on the API only, TEL-LIB-01; TEL-SVC, TEL-LIB) | [telemetry-quality-reference/services-and-libraries.md](../skills/telemetry-quality-reference/services-and-libraries.md) |
| A desktop app, an editor extension (obeys the host's telemetry switch, TEL-DESK-01), an AI agent, an LLM call or an MCP server (TEL-DESK, TEL-AGENT) | [telemetry-quality-reference/desktop-and-agents.md](../skills/telemetry-quality-reference/desktop-and-agents.md) |
| Rust (TEL-RS) | [telemetry-quality-reference/rust.md](../skills/telemetry-quality-reference/rust.md) |
| Python (TEL-PY) | [telemetry-quality-reference/python.md](../skills/telemetry-quality-reference/python.md) |
| TypeScript or JavaScript (TEL-TS) | [telemetry-quality-reference/typescript.md](../skills/telemetry-quality-reference/typescript.md) |
| POSIX sh, Bash or PowerShell, including the shipped emitters (TEL-SH, TEL-PSH) | [telemetry-quality-reference/shell.md](../skills/telemetry-quality-reference/shell.md) |
| Go or C# (TEL-GO, TEL-CS) | [telemetry-quality-reference/go-and-dotnet.md](../skills/telemetry-quality-reference/go-and-dotnet.md) |
| Java or Kotlin (TEL-JAVA, TEL-KT) | [telemetry-quality-reference/jvm.md](../skills/telemetry-quality-reference/jvm.md) |
| Swift or C++ (TEL-SW, TEL-CPP) | [telemetry-quality-reference/swift-and-cpp.md](../skills/telemetry-quality-reference/swift-and-cpp.md) |
| Adding a metric instrument, temporality, histogram buckets, CI rates, a batch job's last success, GenAI metric names, a claim from usage data (TEL-MET) | [telemetry-quality-reference/metrics.md](../skills/telemetry-quality-reference/metrics.md) |
| Picking the metric set for a use case | [telemetry-quality-reference/metric-sets.md](../skills/telemetry-quality-reference/metric-sets.md) |
| Running the Gate, writing a verification command, fixtures, what was not measured | [telemetry-quality-reference/verification.md](../skills/telemetry-quality-reference/verification.md) |
| Dashboards, alert rules, SLOs, SQL, PromQL, LogQL or TraceQL queries | `telemetry-dashboards` (sibling rule) |
| Adding telemetry from scratch, carrying identity across steps and runs, analysis, a review | `telemetry-instrument`, `telemetry-correlate`, `telemetry-analyze`, `telemetry-review` (skills) |

## Severity

MUST = Block: fix before it lands. SHOULD = Warn: fix, or state why not in the commit body. CONSIDER = Suggest: never blocks, never re-raised after a decline.

Rules marked **pinned** encode an agreed decision rather than a derivable fact. Each is a default an adopter overrides once, with its reason recorded, never per call site: default off (TEL-USE-01; an opt-out default needs the owner decision of TEL-USE-02), exit budgets 500 ms interactive, 2000 ms CI, cap 5000 ms (TEL-RUN-02), the `off`, `log`, `on` switch (TEL-USE-09), the reverse-domain prefix (TEL-ATTR-04), seconds for durations (TEL-SIG-07), at most 100 series per instrument by design (TEL-SIG-04), bucket sets `B_fast`, `B_long`, `B_queue` (TEL-MET-04), the 1 KiB baggage cap (TEL-CORR-07), the `parent_traceparent` dispatch input (TEL-CI-07), the `otel-close-run` job id (TEL-PIPE-18), and the layout convention this rule loads by. Ignoring a pinned decision is a violation; re-arguing one in a pull request is not a review comment.

A claim marked **UNVERIFIED (2026-12-04)** never carries a MUST. Not studied: Windows and macOS behaviour, PowerShell 5.1, real backend pricing beyond the facts rows, profiles (Alpha), zero-code agents for CLIs. Keep the Block list short enough that a blocked change is unusual.

## Siblings

- **`rust-quality`**: OBS-03 to 26 own tracing mechanics. OBS-12 admits the OpenTelemetry crates only through this gate.
- **`java-quality`, `kotlin-quality`, `swift-quality`, `shell-quality` and `powershell-quality`**: each carries a one-line pointer to this set. No C++ source rule exists, so a C++ source edit loads nothing here unless its path matches the globs.
- **`python-quality`** (PY-OBS) and **`go-quality`** (GO-OBS): logging and metric naming. Exporting telemetry is this set.
- **`typescript-quality`**: TS-OBS-02 keeps logging libraries out of CLIs. An OpenTelemetry SDK is a TEL-RUN decision.
- **`csharp-quality`**: CS-OBS-13, 17 to 24 and 29.
- **`shell-quality` and `powershell-quality`**: co-load on workflow files and scripts, and own the shell dialect the emitters follow.
- **`bazel-quality`** (BZL-CI-32, 33), **`gradle-build`** (GRADLE-CI-05, 06), **`nix-quality`** (NIX-INP-06) and **`cmake-build`**: the build files; this set owns what a build trace carries.
- **`marketing-measurement`**: site analytics, and MKT-MEAS-14 for public adoption claims. **`docs-instrument`**: docs-site analytics.
- **`telemetry-dashboards`**: dashboards, alerts and queries over the signals this rule shapes.
- **The four `telemetry-*` skills**: the instrument, correlate, analyze and review procedures over the same rule IDs. They cite these IDs and never restate them.
