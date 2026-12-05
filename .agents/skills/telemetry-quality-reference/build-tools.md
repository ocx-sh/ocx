---
title: Telemetry for Build Tools
summary: The TEL-BUILD, TEL-BZL, TEL-CARGO, TEL-GRADLE, TEL-MVN, TEL-CMK and TEL-NIX rows for turning Bazel, Cargo, Gradle, Maven, CMake/CTest/Ninja and Nix build events into spans on the CI run trace, with the cache-truth rules, the per-build metric set and one event-to-signal table per tool
---

# Telemetry for Build Tools

Owns how a build becomes telemetry: the converter that reads a build tool's own event stream, the parent it joins, the fields it may export, the cache-hit truth, the per-build metric set, and the tool-specific traps of six tools. The CI run trace, the parent ladder and the carrier rules are `correlation.md` and `ci-identity.md` (TEL-CORR, TEL-CI). Attribute and metric naming is `vocabulary.md` and `signals.md`. Exit deadlines, counts and retries are `runtime.md`. Metric buckets and temporality are `metrics.md`. Which metric table a use case gets is `metric-sets.md`. Time handling is `time.md`.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Common to Every Build Tool](#common-to-every-build-tool) · [Bazel](#bazel) · [Cargo](#cargo) ·
[Gradle](#gradle) · [Maven](#maven) · [CMake, CTest and Ninja](#cmake-ctest-and-ninja) · [Nix](#nix) ·
[Per-Build Metric Set](#per-build-metric-set) · [Event-to-Signal Mapping](#event-to-signal-mapping) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

Position: none of the six tools emits OTLP that joins a CI trace on its own. A converter step reads the tool's event stream after, or beside, the build and exports spans. The one in-process exporter worth using is the Maven extension, and it is configured, not written. A converter is a short-lived process, so it puts run aggregates on the invocation root span and the Collector derives metrics (TEL-SIG-02, TEL-SIG-06). A tool's own id (Bazel invocation UUID, Cargo `run_id`, a Gradle or Nix build id) is an attribute, never a trace id. Names in this file use `com.example.` for the reverse domain (TEL-ATTR-04); `CONV` is the converter's path in your repository.

## Dates and Versions

Read 2026-12-04, on a Linux host. Windows and macOS behaviour of every converter and tool here was not measured. "Source date" is the date the page states about itself, or "read" when it states none. Every tool in the table moves: re-check on a release of that tool, or at the interval shown.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Bazel 9.3.3 stable (2026-11-19); BEP and `runnerCount` behaviour measured on 9.3.3 | [Bazel releases](https://github.com/bazelbuild/bazel/releases) | BZL-01, 03, 05, 06 | each Bazel major |
| Bazel upstream declines native OTel; the maintainer prefers a wrapper; issue open, P3 | [bazel#19158](https://github.com/bazelbuild/bazel/issues/19158), 2026-10-19 | position | 12 months |
| `critical_path_time` is a `google.protobuf.Duration` | [build_event_stream.proto](https://raw.githubusercontent.com/bazelbuild/bazel/master/src/main/java/com/google/devtools/build/lib/buildeventstream/proto/build_event_stream.proto), read 2026-12-04 | BZL-03 | each Bazel major |
| `besreceiver` v0.2.0, 2 stars; parent `TRACEPARENT` adoption UNVERIFIED (2026-12-04) | [besreceiver](https://github.com/chagui/besreceiver), 2026-04-24 | position | 6 months |
| Cargo 1.100.1: `--timings=json` is rejected; `-Z build-analysis` is unstable, schema evolution unresolved | [releases.rs](https://releases.rs/docs/1.100.1/) 2026-11-27; [cargo#15844](https://github.com/rust-lang/cargo/issues/15844), last comment 2026-01-19 | BUILD-08, CARGO-01 | 6 months |
| sccache 0.20.1: `--stats-format json` works and is undocumented in its README | [sccache releases](https://github.com/mozilla/sccache/releases), 2026-11-24 | CARGO-02 | 6 months |
| nextest libtest-json is experimental with a TODO spec; JUnit is the documented route | [nextest](https://nexte.st/docs/machine-readable/libtest-json/), read 2026-12-04 | CARGO-03 | 12 months |
| Gradle 9.9.3: configuration-cache listener ban; an eager environment read is a recorded configuration input | [requirements](https://docs.gradle.org/current/userguide/configuration_cache_requirements.html), read 2026-12-04 | BUILD-01, GRADLE-01, 02 | each Gradle major |
| `com.atkinsondev.opentelemetry-build` 4.8.0 (Java 21+, Gradle 8.4+), configuration-cache support "experimental", single maintainer | [plugin page](https://plugins.gradle.org/plugin/com.atkinsondev.opentelemetry-build), 2026-08-22; [README](https://github.com/craigatk/opentelemetry-gradle-plugin), read 2026-12-04 | GRADLE-03 | 6 months |
| Develocity Gradle plugin 4.6.1; free scans publish user, host, IPs, logs and file fingerprints | [Develocity manual](https://docs.develocity.ai/gradle-plugin/current/), read 2026-12-04 | GRADLE-04 | 12 months |
| `opentelemetry-maven-extension` 1.63.0-alpha (contrib stability `alpha`); source forces exporters to `none` only when no generic endpoint is set | [CHANGELOG](https://github.com/open-telemetry/opentelemetry-java-contrib/blob/v1.63.0/CHANGELOG.md), 2026-12-01; [README](https://github.com/open-telemetry/opentelemetry-java-contrib/blob/v1.63.0/README.md), read 2026-12-04 | MVN-01, 02 | 6 months |
| Maven 3.10.2 stable; 4.0.0-rc-7 is marked not safe for production | [Maven download](https://maven.apache.org/download.cgi), 2026-12-03 | MVN | 6 months |
| CMake 4.5.1 latest; `cmake_instrumentation()` since 4.3.0, data version 1.2; `version` changed from an int to `{major, minor}` in 4.3.4 | [release notes](https://cmake.org/cmake/help/latest/release/4.5.html), 2026-11-19 | CMK-01, 02 | each CMake minor |
| Ninja 1.13.2 writes log v7; master reads v7 only (`kOldestSupportedVersion = 7`) | [build_log.cc](https://raw.githubusercontent.com/ninja-build/ninja/master/src/build_log.cc), read 2026-12-04 | CMK-03, BUILD-08 | each Ninja release |
| Nix 2.36.0: activity types 0 and 100 to 113; `internal-json` has no documented schema | [logging.hh](https://raw.githubusercontent.com/NixOS/nix/master/src/libutil/include/nix/util/logging.hh), read 2026-12-04 | NIX-02 | each Nix release |
| Determinate Nix telemetry is on by default (`DETSYS_IDS_TELEMETRY=disabled`); nix-installer diagnostics are on by default (`NIX_INSTALLER_DIAGNOSTIC_ENDPOINT=""`) | [Determinate](https://docs.determinate.systems/guides/telemetry/), 2026-12-04; [nix-installer](https://github.com/DeterminateSystems/nix-installer), read 2026-12-04 | NIX-03 | 6 months |
| ccache 4.11.3 and sccache counters are cumulative per cache directory or server | [ccache manual](https://ccache.dev/manual/latest.html), read 2026-12-04 | BUILD-06 | 12 months |
| Semantic conventions `cicd.*` are Release Candidate, `test.*` Development; none defines build-tool metrics | [cicd metrics](https://opentelemetry.io/docs/specs/semconv/cicd/cicd-metrics/), 2026-12-04 | BUILD-07 | each semconv release |
| The metric dimension sets, the 72-series bound and the omit-instead-of-marker choice | **pinned** project decisions, not measured thresholds | BUILD-05, 07 | an adopter overrides once |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Set the variables, run the canary, then the blocks. A block passes when it prints nothing, unless its comment says what a hit means. Gate on output, never on the exit code: `xargs` exits 123 when one batch matches nothing. `"$CONV"` is the converter's repository path (list candidates with `git ls-files -z -- ':(glob)**/*to_otlp*'`). `NC` filters `#` and `//` comment lines out of `grep -n` output. A hit inside a docstring or block comment still prints: dismiss it by reading.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# set CONV to the converter path before the converter checks, e.g. CONV=path/to/converter.py
: "${CONV:?set CONV to the converter path}"
NC='^[^:]+:[0-9]+:[[:space:]]*(#|//)'
# canary: any output means the converter path lists nothing
git ls-files -z -- "$CONV" | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no converter at CONV" }'
```

## Common to Every Build Tool

```sh
# TEL-BUILD-01: a per-run value in Bazel action env, a Nix file, or a Gradle -P or -D flag
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.bazelrc' ':(glob)**/*.bazelrc' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | xargs -0 -r grep -H -n -s -E -e '(action_env|repo_env|host_action_env)[= ](TRACEPARENT|TRACESTATE|BAGGAGE|OTEL_|GITHUB_RUN_)' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.nix' \
  | xargs -0 -r grep -H -n -s -E -e 'TRACEPARENT|TRACESTATE|BAGGAGE|OTEL_|GITHUB_RUN_' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.kts' ':(glob)**/*.properties' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | xargs -0 -r grep -H -n -s -E -e '(^|[ "])-[PD](TRACEPARENT|TRACESTATE|BAGGAGE|OTEL_|GITHUB_RUN_)' --
# TEL-BUILD-02: every trace-id assignment in the converter, then read each (reading heuristic)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -i -E -e 'trace_?id *[=:]' -- | grep -v -E -e "$NC"
# TEL-BUILD-04: Collector configs (found by content, any file name) that mention Maven or Gradle and neither delete a key nor name the stack-trace attribute
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yaml' ':(glob)**/*.yml' \
  | HAS='^receivers:' ALSO='^exporters:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' \
  | HAS='maven|gradle' LACKS='delete_key|exception[.]stacktrace' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-BUILD-05: clock reads in the converter; each hit is the wrapper anchor or a live receipt stamper (reading heuristic)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e 'time[.]time[(]' -e 'datetime[.]now' -e 'Date[.]now[(]' -e 'Instant::now' -- | grep -v -E -e "$NC"
# TEL-BUILD-06: fields whose names lie about cache; each hit is a documented exclusion (reading heuristic)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e 'cachedLocally|cachedRemotely|remote_cache_hits|"fresh"|compile_requests' -- | grep -v -E -e "$NC"
# TEL-BUILD-07: a bare build instrument name in any source or Collector file
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.rs' ':(glob)**/*.go' ':(glob)**/*.ts' ':(glob)**/*.java' ':(glob)**/*.kt' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -H -n -s -E -e '["'"'"']build[.](duration|critical_path|cache|actions|parallelism|memory|network)[a-z_.]*["'"'"']' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-BUILD-01 | Never put a per-run value (`TRACEPARENT`, `TRACESTATE`, `BAGGAGE`, `OTEL_*`, `GITHUB_RUN_*`) into an input the build tool hashes into a cache key. That covers Bazel `--action_env`, `--repo_env` and `--host_action_env` (both `=` and space forms), Nix derivation attributes, and Gradle configuration-time reads, `-P` and `-D`. Pass context to the converter, never into the build graph. | Gradle (9.9.3, measured): an eager configuration-time `System.getenv('TRACEPARENT')` is a recorded configuration input, so every new value invalidated the configuration-cache entry and re-ran configuration, and a `-P` flip did the same. A lazy `providers.environmentVariable` read invalidates only the consuming task. Bazel: only `--action_env` variables enter the action definition ([remote caching](https://bazel.build/remote/caching)). Nix: every derivation attribute becomes builder environment ([derivations](https://nix.dev/manual/nix/latest/language/derivations.html)). | See block TEL-BUILD-01; a fixture with `=` and space forms must hit both. Gradle reads: the carrier grep of TEL-GRADLE-01. Runtime: two `--configuration-cache` runs with different `TRACEPARENT` both print `Configuration cache entry reused`. | MUST |
| TEL-BUILD-02 | Resolve the converter's parent in this order: (1) a carrier the build recorded (Bazel `buildMetadata.TRACEPARENT`); (2) its own `TRACEPARENT`, read once at startup (TEL-CORR-01); (3) the TEL-CI-02 derivation; (4) a random root. Copy the TEL-CI-06 run attributes from `OTEL_RESOURCE_ATTRIBUTES` onto the resource. Never derive a trace id from the tool's own id (Bazel invocation UUID, Cargo `run_id`, a Gradle or Nix build id). | A tool-minted trace id makes one orphan trace per invocation: 3 invocations gave 3 unrelated traces. The ladder put 80 spans from 3 Bazel invocations, 1 Cargo build and 3 nextest tests into one trace. The recorded carrier is what was true when the build ran, and it survives conversion in another step or job. Cargo's `run_id` hash identified the workspace, not the build. | Fixture test `test_parent_ladder` in the converter's test module: run the converter on a captured stream with `TRACEPARENT=00-` plus 32 hex, 16 hex and `-01`. Every exported `traceId` equals characters 4 to 35 and every root's `parentSpanId` equals characters 37 to 52. A second case with only `GITHUB_RUN_ID` and `GITHUB_RUN_ATTEMPT` yields the TEL-CI-02 id. Then read block TEL-BUILD-02. | MUST |
| TEL-BUILD-03 | Derive each span id from the trace id, the tool's invocation key and a stable event key (`sha256` of the three, first 16 hex). Run the converter on failed builds too (`if: always()`, `defer`, `trap`). Pair the export with the source count of TEL-RUN-09. | A retried telemetry step must not double-count: TEL-QRY-05 dedups on `(trace_id, span_id)`, so random ids make dedup impossible (measured: 73 stored, 54 distinct after three resends). Failed builds are the ones people open. | Fixture tests in the converter's test module: two runs over one fixture give identical `(traceId, spanId)` sets. A failing-build fixture gives a root with `status.code` 2 and converter exit 0. A converter that raises leaves the wrapper's exit code equal to the build's. The CI step that converts carries `if: always()` or sits under a `defer`. | MUST |
| TEL-BUILD-04 | Read each event through an explicit per-field allow-list. Never export command lines, argv, `cwd`, environment dumps (Bazel `--client_env`, `structuredCommandLine`), build-log lines, test `system-out` or `system-err`, exception messages or stack traces, host names, absolute paths, or full URLs (host only). | Measured: the Bazel BEP held 55 distinct `--client_env` names; Cargo `build-started` carries argv and a home path; CMake snippets carry `command`, `workingDir` and `hostname`; Maven failure spans carry `exception.stacktrace`; Nix file transfers carry URLs that can hold tokens. TEL-PRIV-09 is the usage-side twin. | Gate: plant `CANARY` in the environment, the checkout path and a failing test's output; build; convert to a file exporter; `canary_payload.py --files` over the export prints nothing. Then block TEL-BUILD-04 prints nothing. | MUST |
| TEL-BUILD-05 | Give every span a real wall-clock start and end. Use the source's epoch field where it has one. Anchor relative or monotonic times (`.ninja_log`, CMake `--profiling-format` `ts`, Cargo `--timings` `UNIT_DATA`) to an epoch the wrapper records right before launch. Stamp a stream without timestamps (Nix) only in a reader attached live; never stamp a file read afterwards. Give a zone-less local time (CTest JUnit `timestamp`) an explicit zone. Never emit a zero-width span that carries its duration in an attribute. Where the source has no timing, omit the span. | TEL-SIG-09 forbids the zero-width span with a duration attribute and allows a marker where the source has no timing; this set omits such markers so every build span feeds a duration (a pinned choice, stricter than TEL-SIG-09). Measured: CMake profile `ts` about 1.4e12 microseconds, monotonic and not epoch; CTest JUnit `02:13:33` local with no offset against 01:13 UTC; Ninja times in ms from that run's start; Nix 5,599 lines with no timestamp key; `--message-format=json` has no timestamps (28 lines). | Fixture test: every emitted span has `end > start`, and `start` lies inside the wrapper's recorded window. Then read block TEL-BUILD-05. | MUST |
| TEL-BUILD-06 | Compute cache truth per kind from the tool's executor record (per-tool rows below). Classify each unit as `hit`, `miss` or `uncacheable` in kind `incremental`, `local`, `remote` or `compiler`. Take cumulative counters (sccache, ccache) as a before and after delta. The ratio is hit over (hit plus miss) per kind. Exclude units that are neither (Bazel `internal`, Gradle `NO-SOURCE`, lifecycle tasks). Never publish one build-wide ratio across kinds. | Measured lies: Bazel warm state `cachedLocally: true` with no strategy; Cargo `fresh:false` on 19 of 19 cache-served units; sccache warm ratio 0.5 raw against 1.0 as a delta; Gradle `upToDate=true` on `FROM-CACHE`. `uncacheable` stays out of the denominator because sccache refused 13 of 25 requests, which would deflate the ratio. `BZL-CI-32` already bans the deprecated Bazel remote figure. | Per-tool fixtures: Bazel cold, warm and remote give 0, 0.5 and 0.9 on the 8-target workspace; the sccache two-build delta gives 1.0. Then read block TEL-BUILD-06 (each hit is a documented exclusion). | MUST |
| TEL-BUILD-07 | Feed the per-build metric set BLD-1 to BLD-7 (table below) from root-span attributes, derived in the Collector, named `com.example.build.*`. Dimensions come only from: tool (6), command (2), result (3), warmth (2), cache kind (4), cache result (3), action state (2). Target labels, task paths, modules, `package@version`, test names, derivation names and step kinds stay on spans. | TEL-SIG-02 (no metric pipeline in a short-lived process), TEL-SIG-03 and TEL-CI-09 (no ids on metrics), TEL-SIG-04 (at most 100 series per instrument). Cache requests are 4 kinds by 3 results by 6 tools, 72 series, within that bound. No semantic convention defines build metrics: the five `cicd.*` metrics are pipeline-level. | Run Gate step 1 (TEL-SIG-02) with the converter in the path set; see block TEL-BUILD-07 (fixture flags only the bare name). A `cicd.*` name is checked against the semconv registry, not by grep. TEL-CI-09's smoke test runs over the derived build metrics. | SHOULD |
| TEL-BUILD-08 | Pin the producing tool's version or data version next to the converter's event table. Treat an unknown event, reason or type value as skip-and-count. Fail closed, with one logged line, on an unknown major schema version. | Every source here moves: Cargo `-Z build-analysis` (schema evolution unresolved); the Nix activity enum grew to 113; CMake changed `version` from an int to `{major, minor}` in 4.3.4; Ninja master reads log v7 only. `nix-output-monitor` passes through what it does not understand. | Converter tests: a `type: 999` or unknown `reason` event leaves exit code 0 and increments `skipped`. A `version.major: 2` index, or a `# ninja log v6` or `v8` header, gives a logged skip and no spans. | SHOULD |

## Bazel

```sh
# TEL-BZL-01: a Bazel workspace exists, the repository mentions TRACEPARENT (it traces builds), and no file passes build_metadata=TRACEPARENT (prints MISSING; silent otherwise)
{ git ls-files -z --cached --others --exclude-standard -- ':(glob)**/MODULE.bazel' ':(glob)**/WORKSPACE' ':(glob)**/WORKSPACE.bazel' | tr '\0' '\n' | awk '{ print "W" }'
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.bazelrc' ':(glob)**/*.bazelrc' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
    | xargs -0 -r grep -l -s -F -e 'build_metadata=TRACEPARENT' -- | awk '{ print "M" }'
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.bazelrc' ':(glob)**/*.bazelrc' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
    | xargs -0 -r grep -l -s -F -e 'TRACEPARENT' -- | awk '{ print "T" }'
} | awk '/W/ { w = 1 } /M/ { m = 1 } /T/ { t = 1 } END { if (w && t && !m) print "MISSING build_metadata=TRACEPARENT" }'
# TEL-BZL-01: the converter reads the env dump; each hit must be a drop list (reading heuristic)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -w -E -e 'client_env|structuredCommandLine' -- | grep -v -E -e "$NC"
# TEL-BZL-02: a constant --invocation_id (a uuid generator on the line passes)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.bazelrc' ':(glob)**/*.bazelrc' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.toml' \
  | xargs -0 -r grep -H -n -s -E -e '--invocation_id[= ]' -- | grep -v -E -e 'uuidgen|uuid4|/proc/sys/kernel/random/uuid'
# TEL-BZL-03: sole-signal cache fields in the converter (reading heuristic: none stands alone)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e 'cachedLocally|cachedRemotely|remote_cache_hits' -- | grep -v -E -e "$NC"
# TEL-BZL-04: files that name a BEP or execution-log path but never call mktemp -d, then BEP-like uploads
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | HAS='build_event_(json|binary)_file|execution_log_(json|binary|compact)_file' LACKS='mktemp -d' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | HAS='upload-artifact' ALSO='(bep|BEP|execution_log)' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-BZL-05: boolean spelling (a self-test's deliberate red arm is the only allowed hit)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e '[.]get[(].(success|overallSuccess).[)] is not False' -- | grep -v -E -e "$NC"
# TEL-BZL-06: every test_env carrier names its tests in a comment (reading heuristic)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.bazelrc' ':(glob)**/*.bazelrc' | xargs -0 -r grep -H -n -s -F -e 'test_env=TRACEPARENT' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-BZL-01 | The wrapper passes `--build_metadata=TRACEPARENT=` plus the carrier, and `--tool_tag=` with the CI system. The converter allow-lists exactly that `buildMetadata` key and the run keys it needs. It never reads `TRACEPARENT` out of `--client_env` or `structuredCommandLine`. | `buildMetadata` is explicit and small; the environment dump is a credential surface (14 `TRACEPARENT` hits inside 55 `--client_env` names). Round trip measured on 9.3.3: `started.uuid`, `buildMetadata.metadata` and `optionsParsed.toolTag` all come back. UNVERIFIED (2026-12-04): whether a per-run `--build_metadata` value discards the analysis cache of a persistent server, since the Bazel caching page covers only `--action_env`; that is the tension with TEL-BUILD-01, hence SHOULD. | See block TEL-BZL-01: the second list is non-empty wherever the first is; the converter hits are drop lists. Cache check: two `bazel build` calls on one server with different metadata; the second prints no `discarding analysis cache` and the same action-cache hit count. | SHOULD |
| TEL-BZL-02 | Leave `--invocation_id` unset unless the wrapper must know it before the build. Then generate a fresh UUID per call. Never set a constant or a per-run value. | Bazel's help says "uniqueness must be ensured by the caller" ([CommonCommandOptions.java](https://raw.githubusercontent.com/bazelbuild/bazel/master/src/main/java/com/google/devtools/build/lib/runtime/CommonCommandOptions.java)). A shared id collides across retries and several calls in one job. Whether Bazel rejects reuse is UNVERIFIED (2026-12-04). Span ids already hash the trace id with the UUID (TEL-BUILD-03), so nothing needs a predictable id. | See block TEL-BZL-02 (fixture: constant `=` and space forms both hit, `uuidgen` passes). | SHOULD |
| TEL-BZL-03 | Compute the Bazel ratio from `BuildMetrics.actionSummary.runnerCount`. Hits are runners named `remote cache hit` (kind `remote`) and `disk cache hit` (kind `local`). The denominator is runners with `execKind` `Local` or `Remote`. Exclude `internal`. Report the in-memory state (empty `executionInfo`, `cachedLocally: true`) as kind `incremental`. Never use `cachedLocally` or `cachedRemotely` alone, nor `remote_cache_hits` (`BZL-CI-32`). Parse `critical_path_time` as a protobuf Duration string (`"14.17s"`). | Three-state matrix measured on 9.3.3 with `bazel-remote` 2.6.2: ratios 0, 0.5 and 0.9; 11 of 19 actions `internal`; the warm in-memory hit is absent from `runnerCount`. The Duration type was corrected by a spot check. | Fixture test `test_runner_ratio` over the three captured BEPs gives 0, 0.5 and 0.9. See block TEL-BZL-03. | MUST |
| TEL-BZL-04 | Write BEP and execution-log files under `mktemp -d` outside the checkout and every cache directory, with mode 0700 or 0600. Delete them in a `defer`, `trap` or `if: always()` armed before the build. Never upload them as an artifact. | The file holds the client environment and rc flags on every invocation, failed ones included, and lands at the umask (0644 measured). | See block TEL-BZL-04: both gates print nothing (file-level: a path held in a template variable is resolved by reading the file; read each upload hit). | MUST |
| TEL-BZL-05 | Parse `--execution_log_json_file` with `JSONDecoder.raw_decode`, not line by line. Read BEP booleans as `value is True`, never `.get(...) is not False`. | The execution log is concatenated pretty-printed objects: per-line `json.loads` fails with `Extra data` (measured). Proto3 JSON omits `false`, so an absent `success` must read as failure. | Fixture test: parsing the captured execution log yields the independently counted object count; a fixture with absent `success` yields failure. See block TEL-BZL-05. | SHOULD |
| TEL-BZL-06 | Expect actions not to see `TRACEPARENT`. A tool run by a test joins the trace only through `--test_env=TRACEPARENT` on the named tests that need it. | Measured with a genrule probe: 0 `TRACEPARENT` lines by default, 1 with `--action_env`. The cache cost of `--test_env` is UNVERIFIED (2026-12-04), hence CONSIDER. | Reading heuristic: block TEL-BZL-06; each hit names its tests in a comment. | CONSIDER |

## Cargo

```sh
# TEL-CARGO-01: the unsupported timings flag
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.rs' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -H -n -s -F -e 'timings=json' --
# TEL-CARGO-02: files that read sccache stats without zeroing them, then the converter's use of fresh
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | HAS='show-stats' LACKS='zero-stats' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e 'compiler-artifact|"fresh"' -- | grep -v -E -e "$NC"
# TEL-CARGO-03: flaky-fail-status success hides flaky tests, then nextest configs with no retries (fixture and test-data trees excluded)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*nextest.toml' ':(exclude,glob)**/fixtures/**' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -s -E -e 'flaky-fail-status *= *"success"' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*nextest.toml' ':(exclude,glob)**/fixtures/**' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -L -s -E -e '^retries *= *([1-9]|[{].*count *= *[1-9])' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-CARGO-01 | Take Cargo unit timing from `-Z build-analysis` JSONL in `$CARGO_HOME/log/`. Enable it through config (`[unstable] build-analysis = true` plus `[build.analysis] enabled = true`) on a pinned nightly. The `--timings` HTML `UNIT_DATA` is the stable fallback. Never use `--timings=json`, and never treat `--message-format=json` as a timing source. Assert that a new log file appeared after the build. | `--timings=json` is rejected on 1.100.1 (`unexpected value 'json'`). `--message-format=json` has no timestamps. A mistyped flag printed `ignoring 'build.analysis' config` and wrote no log (measured). The config route is the documented one. | See block TEL-CARGO-01. Fixture test of the telemetry step: touch a start mark before the build, then `find "$CARGO_HOME/log" -name '*.jsonl' -newer "$START_MARK"` lists at least one file. | SHOULD |
| TEL-CARGO-02 | Cargo's own incremental truth is `unit-fingerprint.status` (`fresh` is kind `incremental`, hit). Compile-cache truth is the sccache delta of `--show-stats --stats-format json` around the build (or `--zero-stats` first). The ratio is over `cache_hits` plus `cache_misses`, with `requests_not_cacheable` as `uncacheable`. Never use `compiler-artifact.fresh`. | `fresh` means "rustc did not run", and with sccache as the wrapper rustc always runs: `fresh:false` on 19 of 19 while sccache served 11 of 11. Counters are server-lifetime (25 then 50 requests). | See block TEL-CARGO-02: each listed file must take a before and after pair (fixture: two stats reads around one build); the converter reads `fresh` only from `unit-fingerprint` (reading heuristic). | MUST |
| TEL-CARGO-03 | Count flaky tests from nextest JUnit `<flakyFailure>` and `<flakyError>`, with `retries` above 0 in the CI profile and `flaky-fail-status` left at its default `failure`. Do not use libtest-json for counts. | JUnit is documented; libtest-json is experimental with a TODO spec. With `flaky-fail-status = "success"` flaky tests report as passes with no flaky element (spot check). | See block TEL-CARGO-03: the first grep prints nothing; the second lists configs that lack retries (fix each). Profile-level placement (`[profile.ci]`) is a reading heuristic. | SHOULD |

## Gradle

```sh
# TEL-GRADLE-01: banned listener types, then carrier reads (each must sit inside a BuildService or ValueSource; reading heuristic)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.gradle.kts' ':(glob)**/*.groovy' ':(glob)**/buildSrc/**/*.kt' ':(glob)**/build-logic/**/*.kt' \
  | xargs -0 -r grep -H -n -s -E -e '(^|[^.[:alnum:]_])gradle[.]buildFinished|getGradle[(][)][.]buildFinished|taskGraph[.](afterTask|beforeTask)|gradle[.]addListener[(]|TaskExecutionListener|BuildListener' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.gradle.kts' ':(glob)**/*.groovy' ':(glob)**/buildSrc/**/*.kt' ':(glob)**/build-logic/**/*.kt' \
  | xargs -0 -r grep -H -n -s -E -e 'getenv|environmentVariable' -- | grep -E -e 'TRACEPARENT|TRACESTATE|BAGGAGE|OTEL_'
# TEL-GRADLE-02: per file, the first isFromCache line must come before the first isUpToDate line (reading heuristic)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.kt' ':(glob)**/*.java' ':(glob)**/*.groovy' ':(glob)**/*.gradle*' \
  | xargs -0 -r grep -H -n -s -E -e 'isFromCache|isUpToDate' --
# TEL-GRADLE-03: an invented io.opentelemetry plugin id, then the community plugin with an inexact pin
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.gradle.kts' ':(glob)**/*.toml' \
  | xargs -0 -r grep -H -n -s -E -e 'id[ (]+.io[.]opentelemetry' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.gradle.kts' ':(glob)**/*.toml' \
  | xargs -0 -r grep -H -n -s -F -e 'atkinsondev.opentelemetry-build' -- | grep -v -E -e '[0-9]+[.][0-9]+[.][0-9]+([^0-9.]|$)'
# TEL-GRADLE-04: a committed terms agreement, then files that run a Gradle build, test, check, assemble or publish task without --no-scan
git ls-files -z --cached --others --exclude-standard | xargs -0 -r grep -H -n -s -F -e 'termsOfUseAgree' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | HAS='(^|[^A-Za-z0-9_-])gradlew?[[:space:]]+(-[^[:space:]]+[[:space:]]+)*(build|test|check|assemble|publish|[A-Za-z]*[Tt]est)([[:space:]]|$)' LACKS='--no-scan' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-GRADLE-05: build scripts that read working-tree diffs or post to a paste service (read each hit: a count of changed files is allowed)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.gradle' ':(glob)**/*.gradle.kts' ':(glob)**/*.groovy' ':(glob)**/buildSrc/**/*.kt' ':(glob)**/build-logic/**/*.kt' \
  | xargs -0 -r grep -H -n -s -E -e '"git", *"(diff|show)"|git (diff|show|format-patch)|createGist|api[.]github[.]com/gists|pastebin|hastebin' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-GRADLE-01 | Observe tasks with a `BuildService` that implements `OperationCompletionListener`, registered via `BuildEventsListenerRegistry.onTaskCompletion`. Read the carrier only inside that service (`onFinish`, `close`) or a `ValueSource`. Never use `gradle.buildFinished`, `taskGraph.afterTask`, `TaskExecutionListener` or `BuildListener`, nor register them through `gradle.addListener(`. Never read carrier keys (`System.getenv`, `providers.environmentVariable`) in a script body or a plugin `apply`. | The configuration-cache docs ban the four named listener types because they do not fire on a cache hit (Gradle 9.9.3). `gradle.addListener(` is not named there; it is banned because it registers those types (inferred). An eager configuration-time read is a recorded input and re-runs configuration on each new value. Probed: an execution-time read kept `Configuration cache entry reused` across new `TRACEPARENT` values. | See block TEL-GRADLE-01 (fixture: `System.getenv(`, `System.getenv().get(` and `providers.environmentVariable(` all hit). Gate: TEL-BUILD-01's two-run test. | MUST |
| TEL-GRADLE-02 | Classify a task in this order: `NO-SOURCE` or skipped (excluded), then `isFromCache()` (kind `local` or `remote`, hit), then `isUpToDate()` (kind `incremental`, hit), then executed (miss). Exclude action-less lifecycle tasks from the denominator. | A `FROM-CACHE` task reported `upToDate=true` and `fromCache=true` (probe on 9.9.3; the Javadoc is silent, so SHOULD). `:classes` reported `upToDate=true` on a cold build. | Listener unit test: a `FROM-CACHE` fixture classifies as a cache hit, not `incremental`. See block TEL-GRADLE-02. | SHOULD |
| TEL-GRADLE-03 | No first-party Gradle OTel plugin exists. Use `com.atkinsondev.opentelemetry-build` pinned exactly (4.8.0 as of 2026-12). The CI wrapper splits `TRACEPARENT` into `TRACE_ID` and `SPAN_ID` for the Gradle child only (TEL-CORR-03). Never invent an `io.opentelemetry.*` Gradle plugin id. With the configuration cache on, use the plugin only after the two-run check passes on the pinned version; if it fails, use it only with the configuration cache off. | The plugin reads `TRACE_ID` and `SPAN_ID`, not `TRACEPARENT`. Its `TRACEPARENT` output to `Exec` tasks "does not work when the configuration cache is enabled", and its configuration-cache support is "experimental". Whether its own environment reads are configuration inputs is UNVERIFIED (2026-12-04): if they are, every new `TRACE_ID` re-runs configuration, which TEL-BUILD-01 bans. Single maintainer, bot-only recent commits. | See block TEL-GRADLE-03 (fixture flags `4.+`). Configuration cache: two `--configuration-cache` runs on the pinned plugin with different `TRACE_ID` both print `Configuration cache entry reused`. | SHOULD |
| TEL-GRADLE-04 | Never commit `termsOfUseAgree`. CI build invocations pass `--no-scan` unless a team Develocity server is configured. Scan gating and obfuscation stay with `GRADLE-CI-05` and `GRADLE-CI-06`. | Free scans publish username, host name, IP addresses, logs and file fingerprints to Gradle's hosted service. The manual warns against committing the agreement. | See block TEL-GRADLE-04: both print nothing unless a team server is configured. | SHOULD |
| TEL-GRADLE-05 | Never put source content into a build scan value, link or tag, a span or a log line, and never post it to an external paste service. That covers `git diff` output, a patch and file text. Export only counts (files changed, lines added). | A build-data sample runs `git diff`, creates a public-service gist with the output and links it from the scan. The diff leaves the repository and the organisation, and the link makes it part of the telemetry record. TEL-PRIV-09 lists argv, environment, paths and git identity, not file content, and TEL-GRADLE-04 covers only free scan terms. | See block TEL-GRADLE-05: prints nothing (fixture: `execAndGetStdout("git", "diff")` and a `gists` URL both hit; a `git rev-parse` line does not). | MUST |

## Maven

```sh
# TEL-MVN-01: CI files that run Maven with a generic OTLP endpoint but miss one of the three companion variables (each hit prints the variable and the file; silent otherwise)
for v in OTEL_METRICS_EXPORTER OTEL_LOGS_EXPORTER OTEL_EXPORTER_OTLP_TIMEOUT; do
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
    | HAS='mvnw?([[:space:]]|$)' ALSO='OTEL_EXPORTER_OTLP_(TRACES_)?ENDPOINT' LACKS="$v" xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- \
    | awk -v v="$v" '{ print v " missing in " $0 }'
done
# TEL-MVN-02: an unpinned opentelemetry-maven-extension version (the version must sit within two lines after the artifact id; check by eye if the file nests it deeper)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.mvn/extensions.xml' \
  | xargs -0 -r grep -H -n -s -A2 -E -e 'opentelemetry-maven-extension' -- | grep -E -e '<version>(LATEST|RELEASE|[[(])'
# TEL-MVN-03: transfer spans switched on in CI
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' ':(glob)**/*.properties' \
  | xargs -0 -r grep -H -n -s -i -E -e '(MAVEN_TRANSFER_ENABLED|maven[.]transfer[.]enabled)[=: ]+.?true' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-MVN-01 | When tracing Maven with `opentelemetry-maven-extension`, set together: `OTEL_TRACES_EXPORTER=otlp`, the endpoint, `OTEL_EXPORTER_OTLP_PROTOCOL`, `OTEL_METRICS_EXPORTER=none`, `OTEL_LOGS_EXPORTER=none`, and `OTEL_EXPORTER_OTLP_TIMEOUT` of 2000 or less. Know that any generic `OTEL_EXPORTER_OTLP_ENDPOINT` in the job arms all three signals. | The README's "MUST define the exporter" is wrong: source v1.63.0 forces `none` only when no generic endpoint is set (probed). An endpoint alone exported 10 spans and 4 SDK self-metrics. Shutdown waits up to 10 s against a dead Collector, against the CI budget of TEL-RUN-02. | See block TEL-MVN-01: each printed line names a variable and a file that lacks it; no output is a pass. | MUST |
| TEL-MVN-02 | Pin `io.opentelemetry.contrib:opentelemetry-maven-extension` exactly (`1.63.0-alpha` as of 2026-12) in `.mvn/extensions.xml`. | Contrib stability is `alpha`, and the README and the source disagree on defaults. | See block TEL-MVN-02 (fixture flags `LATEST`). | SHOULD |
| TEL-MVN-03 | Derive the Maven build outcome from project spans (any `ERROR`), never from the session span. Keep transfer spans off in CI. Expect no per-test spans: ingest Surefire XML instead. | The session span's status is never set (source `sessionEnded`). Transfer spans gave 196 spans and 83 orphan root traces for one small build (probed). `surefire:test` is one mojo span. | See block TEL-MVN-03 (fixture: YAML `KEY: true` and `key=true` both hit). Reading heuristic: no query filters `Build:` spans on status. | SHOULD |

## CMake, CTest and Ninja

```sh
# TEL-CMK-01: the experimental gate that no longer exists, then files that call cmake_instrumentation without a 4.3 or newer minimum
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/CMakeLists.txt' ':(glob)**/*.cmake' ':(glob)**/CMakePresets.json' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | xargs -0 -r grep -H -n -s -F -e 'CMAKE_EXPERIMENTAL_INSTRUMENTATION' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/CMakeLists.txt' ':(glob)**/*.cmake' \
  | HAS='cmake_instrumentation[(]' LACKS='cmake_minimum_required[(]VERSION 4[.]([3-9]|[1-9][0-9])' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-CMK-02: the converter reads the index path from its last argument (prints the converter when it does not)
git ls-files -z -- "$CONV" | xargs -0 -r grep -L -s -F -e 'argv[-1]' --
# TEL-CMK-03: a Ninja log header other than v7 accepted in the converter (fixture flags v5, v6 and a range)
git ls-files -z -- "$CONV" | xargs -0 -r grep -H -n -s -E -e 'ninja log v([[]|[0-689])' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-CMK-01 | Require CMake 4.3 or newer for `cmake_instrumentation()` and query files. Never call the feature experimental, and never set a `CMAKE_EXPERIMENTAL_*` gate for it. | Added in 4.3.0. The 4.3 to 4.5 release notes and the manual never say "experimental"; 4.5.1 produced data with no gate set (spot check). | See block TEL-CMK-01: the first grep prints nothing; the second lists files that lack a 4.3 minimum (a CI pin instead of `cmake_minimum_required` is a reading heuristic). | MUST |
| TEL-CMK-02 | Convert in the `callbacks` command, from the index path passed as its last argument. Accept `version` as an int or as `{major: 1, minor: *}`. | CMake deletes consumed snippets after indexing: only `trace/` stayed (observed). A later read of `data/` finds nothing. | See block TEL-CMK-02 for Python converters. Gate: tests with an int `version` and with `{"major":1,"minor":2}`. | MUST |
| TEL-CMK-03 | Convert `.ninja_log` right after its build. Accept header v7 only (`^# ninja log v7$`); any other header is a logged skip (TEL-BUILD-08). Anchor to the wrapper's start epoch, drop the CMake `start_instrument` edge, and set no error status from log content. A pinned Ninja older than the one that wrote v7 needs its own version note beside the event table. | Ninja master reads v7 only, and v5 and v6 logs are rejected (read 2026-12-04). Times are ms relative to that run. Failed edges are not logged. CMake instrumentation adds `start_instrument`, which the count check exposed (8 spans for 7 real lines). | See block TEL-CMK-03. Converter test over the captured log gives 6 `ninja.edge` spans out of 7 lines, and a `# ninja log v6` header gives a logged skip. | SHOULD |

## Nix

```sh
# TEL-NIX-01: a Nix file that mentions telemetry, then any exporter name inside a derivation (TEL-BUILD-01's Nix grep is the first check)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.nix' \
  | xargs -0 -r grep -H -n -s -E -e 'OTEL_|:4318|/v1/traces|opentelemetry' --
# TEL-NIX-02: files with a nix build command (line start, run: or sudo; prose and data values do not count) and no log channel
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | HAS='(^[[:space:]]*|run:[[:space:]]*|sudo[[:space:]]+(-[^[:space:]]+[[:space:]]+)*)nix[[:space:]]+build([[:space:]]|$)' LACKS='json-log-path|internal-json' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-NIX-03: Determinate installer and action steps without the switches (a plain nix command is not a trigger: upstream Nix needs no variable)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.github/**' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | HAS='nix-installer|install[.]determinate[.]systems' LACKS='NIX_INSTALLER_DIAGNOSTIC_ENDPOINT' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/.github/**' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' \
  | HAS='nix-installer|install[.]determinate[.]systems|determinate-nix-action' LACKS='DETSYS_IDS_TELEMETRY.*disabled' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-NIX-01 | Never instrument or export from inside a derivation. Instrument the process that runs `nix build`. | Observed on Nix 2.36.0: no `TRACEPARENT`, `OTEL_*` or client variable reached the builder, with the sandbox on or off. With the sandbox on: `Network is unreachable`. | TEL-BUILD-01's `*.nix` grep and block TEL-NIX-01 both print nothing. | MUST |
| TEL-NIX-02 | Read `--json-log-path` (a file or socket), not `@nix `-prefixed stderr. Keep activity types 100, 101, 102, 105, 108 and 112. Drop 113 `fetchToStore`, `resProgress` (105) and build-log lines. Count `substitute` (108) as a kind `remote` hit and `build` (105) as a miss. Never count 109 query-path-info as a hit. Pin the Nix version beside the type table. | 148 type-113 starts and 4,804 progress results made up most of 5,599 lines in one `nixpkgs#hello` run. The enum is source-only (an "internal" format). | Converter count test: spans equal the independent start and stop count (4 and 25 measured). See block TEL-NIX-02. | SHOULD |
| TEL-NIX-03 | A step that runs the Determinate nix-installer sets `NIX_INSTALLER_DIAGNOSTIC_ENDPOINT=""`. A step that runs Determinate Nix sets `DETSYS_IDS_TELEMETRY=disabled`. Each carries a dated comment. `flake-checker --no-telemetry` stays with `NIX-INP-06`. | Both default on. The installer variable is documented only in the nix-installer README ("set the diagnostics URL to an empty string"); the Nix variable only on the Determinate telemetry page. Both checked 2026-12-04. | See block TEL-NIX-03: both gates print nothing. A file that installs Determinate Nix by another route is outside the gate (reading heuristic). | SHOULD |

## Per-Build Metric Set

`BLD-1` to `BLD-7` are the build rows of the metric tables in `metric-sets.md` (bucket set `B_long`, TEL-MET-04). This table adds the source per tool. All are derived from root-span attributes in the Collector. A dash means the tool has no source. `BLD-3` carries three result values, `hit`, `miss` and `uncacheable`: 4 kinds by 3 results by 6 tools is 72 series (TEL-SIG-04 allows 100). The ratio's denominator is hit plus miss.

| BLD | Metric | Bazel | Cargo | Gradle | Maven | CMake/Ninja | Nix |
|---|---|---|---|---|---|---|---|
| 1 | `com.example.build.duration` | `started` to `finished` | `build-started` to last `unit-finished` | root span | session span | `cmakeBuild` snippet or Ninja min and max | `nix.run` span |
| 2 | `com.example.build.critical_path.duration` | `timing_metrics.critical_path_time` (Duration) | derivable from `unblocked` edges (not measured) | none | none | none | none |
| 3 | `com.example.build.cache.requests` (kind by result) | `runnerCount` (TEL-BZL-03) | `unit-fingerprint` plus sccache delta | task classification (TEL-GRADLE-02) | build-cache extension report (UNVERIFIED (2026-12-04)) | ccache or sccache delta | 108 against 105 |
| 4 | `com.example.build.actions` | `runnerCount` executed against created | `unit-started` against `unit-registered` | executed tasks against all | mojo spans | compile and link snippets | none |
| 5 | `com.example.build.parallelism` | `cpu_time_in_ms` over `wall_time_in_ms` | none | none | none | none | none |
| 6 | `com.example.build.memory.peak` | none | none | none | none | `processMetrics` (data 1.2, not exercised) | none |
| 7 | `com.example.build.network.io` | `network_metrics` is host-wide, not per build: do not use | none | none | none | none | none |

Result values for BLD-1 (TEL-BUILD-07): `success`, `build_failure`, `test_failure`. Bazel exit 1 is `build_failure` and 3 is `test_failure`; nextest exit 100 and CTest `result: 8` are `test_failure`; Maven any project `ERROR` is `build_failure` (a `surefire` or `failsafe` mojo gives `test_failure`).

## Event-to-Signal Mapping

"Root" is the tool span, child of the parent TEL-BUILD-02 resolved. "Keep" is the allow-list (TEL-BUILD-04); everything not named is dropped. Converter-defined attributes take the reverse-domain prefix (TEL-ATTR-04). Semantic-convention names (`url.host`, `error.type`, `process.exit.code`, `test.case.name`) and names a third-party producer emits (Maven `maven.*`, the Gradle plugin's `test.*`) stay as emitted. Span names keep their tool prefix. Where a stream has no timing the span is omitted (TEL-BUILD-05). Step kind (mnemonic, `plugin:goal`, task type, CMake role) is never a metric dimension: derive step durations with `spanmetrics`, an explicit `dimensions` allow-list and `aggregation_cardinality_limit` (TEL-SIG-05).

**Bazel** (BEP JSON; the execution log only on diagnostic lanes, being costly per [spawn.proto](https://github.com/bazelbuild/bazel/blob/master/src/main/protobuf/spawn.proto))

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| `started` plus `finished` | root `bazel <command>` | BLD-1 | `com.example.bazel.invocation_id`, `com.example.bazel.command`, exit code name, `com.example.bazel.tool_tag` | `optionsDescription` |
| `buildMetadata` | sets the parent | none | `TRACEPARENT` and the run keys only | any other key |
| `completed` | target span, window is its timed actions | none | label, success | a zero-width marker when no action ran: omit the span |
| `action` (with `--build_event_publish_all_actions`) | span named by mnemonic | BLD-4 | label, mnemonic, success; execution log `runner`, `cacheHit` | `commandLine` |
| `testResult` | `bazel.test` | BLD-3 per test | status, strategy mapped to kind | test log URIs |
| `buildMetrics` | none: attributes on the root | BLD-1 to 5 | runner counts, critical path, cpu and wall | `network_metrics` |
| `progress`, `fetch`, `structuredCommandLine`, `workspaceStatus`, `configured` | none | none | none | all (credential surface) |

**Cargo** (`-Z build-analysis` JSONL, sccache stats, nextest JUnit)

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| `build-started` to last `unit-finished` | root `cargo build` | BLD-1 | `com.example.cargo.run_id` (Cargo's own id, attribute only; not the CI run id), unit count | `command`, `cwd` |
| `unit-registered`, `unit-started`, `unit-finished` | `<mode> <target>` per unit | BLD-4 | `com.example.cargo.package` (span only), target kind, mode | none |
| `unit-fingerprint` | attributes on the unit span | BLD-3 `incremental` | status, dirty reason | none |
| sccache stats delta | none: attributes on the root | BLD-3 `compiler` | hits, misses, not cacheable | cumulative values |
| nextest JUnit `testcase` | `nextest.test` (needs `timestamp` and `time`) | test counters | suite, case, flaky attempts | `system-out`, `system-err`, failure text |
| `--message-format=json` | none | none | artifact paths, `build-finished.success` | any timing use |

**Gradle** (in-build `BuildService`, or the community plugin)

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| service creation to `close()` | root build span | BLD-1 | Gradle version, requested task names (bounded) | build-script environment reads |
| `TaskFinishEvent` | task span named by task path | BLD-3, BLD-4 | task type, outcome per TEL-GRADLE-02 | none |
| plugin test spans | per-test spans | test counters | `test.result` | `test.failure.message`, `test.failure.stacktrace` |
| Develocity scan | none | none | none | the scan is a vendor upload, not telemetry (TEL-GRADLE-04) |

**Maven** (`opentelemetry-maven-extension` 1.63.0-alpha, in-process)

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| session | `Build: g:a:v` (SERVER), parent from upper-case `TRACEPARENT` | BLD-1 | `maven.project.*` | status (never set) |
| project | `g:a` | outcome (TEL-MVN-03) | status | none |
| mojo | `plugin:goal` | BLD-4 | `maven.plugin.*`, `maven.execution.*` | `exception.message`, `exception.stacktrace` (drop at the Collector) |
| transfer (opt-in) | CLIENT `GET` spans | none | none | off in CI |

**CMake, CTest, Ninja** (instrumentation callback; `.ninja_log`)

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| `cmakeBuild` snippet (or the `postBuild` index window) | root `cmake.cmakeBuild` | BLD-1 | role, `process.exit.code` | `cmakeContent` |
| `configure`, `generate` | siblings under the parent | none | role, exit code | profiling `args.location`, `functionArgs` |
| `compile`, `link`, `custom` | child by time containment | BLD-4 | target (span only), language, output size sum | `command`, `source`, `workingDir`, `outputs` paths |
| `ctest`, `test` | `cmake.ctest`, `cmake.test` | test counters | `test.case.name` (Development), result | JUnit `timestamp` without a zone |
| `staticSystemInformation` | none | none | CPU count | `hostname` |
| `.ninja_log` line group | `ninja.edge` under `ninja.build` | BLD-4 | first output (span only), output count | `start_instrument`, error status |

**Nix** (`--json-log-path`, stamped live)

| Event | Span | Feeds | Keep | Never |
|---|---|---|---|---|
| reader start to last `stop` | root `nix.run` | BLD-1 | line and skipped counts | none |
| `start` and `stop` 105 `build` | `nix.build` | BLD-3 miss | derivation name without the store hash (span only) | store path hash |
| `start` and `stop` 108 `substitute` | `nix.substitute` | BLD-3 `remote` hit | substituter host | store path |
| 101 `fileTransfer`; 100, 102, 112 | one span each | none | `url.host` only | full URL |
| 113, `resProgress`, `resBuildLogLine` | none | none | none | log text |
| `msg` level 0 | `error.type` on the open span | none | closed error type | message text |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Invented or stale tool surfaces.** `cargo build --timings=json`, `CMAKE_EXPERIMENTAL_INSTRUMENTATION`, an `io.opentelemetry.*` Gradle plugin, "the Maven exporter MUST be set", `NIX_TELEMETRY`, "Maven 4 is GA", Ninja log v5 or v6 as supported (TEL-CARGO-01, TEL-CMK-01, TEL-CMK-03, TEL-GRADLE-03, TEL-MVN-01, TEL-BUILD-08, TEL-CI-06). Old docs and blogs sound authoritative and the error shows only at run time.
2. **Fields whose names lie about cache.** `cachedLocally`, `compiler-artifact.fresh`, `isUpToDate()` before `isFromCache()`, raw `ccache -s` or sccache counters, `compile_requests` as denominator, Nix 109 as a hit (TEL-BUILD-06, TEL-BZL-03, TEL-CARGO-02, TEL-GRADLE-02, TEL-NIX-02).
3. **The tool's own id as trace identity.** Bazel UUID as trace id, Cargo's own `run_id` as idempotency key (it is not the CI run id), a new trace per invocation (TEL-BUILD-02, TEL-BUILD-03).
4. **Copying whole events.** Snippet, BEP or JUnit objects passed through as attributes leak paths, argv, `client_env`, stack traces and host names (TEL-BUILD-04).
5. **Assumed inheritance into sandboxes, actions, daemons and plugins.** Expecting actions or derivations to see `TRACEPARENT`; lowercase `traceparent` for Maven; expecting the Gradle plugin to read `TRACEPARENT`; reading the carrier in daemon static init. A daemon whose requests bring their own environment (Gradle client to daemon, measured on 9.9.3) parents each build on that build's carrier (TEL-BZL-06, TEL-NIX-01, TEL-GRADLE-01, TEL-GRADLE-03, TEL-CORR-08).
6. **Context pushed into cache keys.** `--action_env=TRACEPARENT` in either form, `TRACEPARENT` as a derivation attribute, a top-level `System.getenv` in `build.gradle`, `-P` carriers (TEL-BUILD-01).
7. **Fabricated time.** `now()` stamped on post-hoc reads, monotonic `ts` used as epoch, JUnit local time read as UTC, zero-width spans with the duration in an attribute (TEL-BUILD-05, TEL-SIG-09).
8. **Parser shape errors.** `.get("success") is not False`, per-line parse of the execution log, Duration read as integer ms, parsing mixed `@nix ` stderr (TEL-BZL-05, TEL-BZL-03, TEL-NIX-02).
9. **A metric pipeline inside the converter.** A per-process cumulative stream breaks the single-writer rule; aggregates go on the root span (TEL-BUILD-07, TEL-SIG-02).
