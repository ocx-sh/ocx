---
title: Telemetry in Swift and C++
summary: The TEL-SW and TEL-CPP rows, owning the Swift package choice, bootstrap and graceful shutdown, integer-millisecond durations and the dictionary carrier, and the C++ ABI and linkage, RAII flush, sampler, propagator and header-only environment carrier
---

# Telemetry in Swift and C++

Owns what is specific to the OpenTelemetry packages of Swift and C++: which package to pick, the exact exit sequence, the extract and inject code, linkage and fork hazards. No Swift or C++ code existed in the surveyed codebases when this was written, so every row binds new code. Cross-language rules stay with their owners: the exit deadline (TEL-RUN-01, -03), the upload transport (TLS floor, no redirect: TEL-RUN-17), the kill switch (TEL-USE-06, TEL-CFG-04), precedence (TEL-CFG-07), carrier and trust (TEL-CORR), the CI sampling flag (TEL-CI-08). Swift logging and bootstrap rows stay in `swift-quality` (SW-CLI-15, SW-API-07). Tracing a CMake build is TEL-CMK.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) · [Swift](#swift) · [C++](#c) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Behaviour marked "measured" was run on the versions named, 2026-12; Windows and macOS were not measured, so every Windows linkage row (TEL-CPP-07) is source-read only.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| `swift-otel` 1.6.1, tools 6.2; integer-millisecond durations; env overrides code; `OTEL_SDK_DISABLED=false` re-enables signals the code turned off | [release 1.6.1](https://github.com/swift-otel/swift-otel/releases/tag/1.6.1), 2026-11-19 | SW-01 to 05 | each release |
| `opentelemetry-swift` 3.0.0 pre-release (2026-11-27); 2.6.0 latest release (2026-10-01); the core repo is deprecated and folded back, integrations sit behind package traits | [release 3.0.0](https://github.com/open-telemetry/opentelemetry-swift/releases/tag/3.0.0), 2026-11-27 | SW-01 | at 3.0.0 final |
| `opentelemetry-swift` reads only `OTEL_RESOURCE_ATTRIBUTES` and `OTEL_EXPORTER_OTLP_HEADERS`; it ignores `OTEL_SDK_DISABLED` (0 code hits) | source read 2026-12-04 | SW-01, TEL-CFG-04 | at 3.0.0 final |
| Swift status page: Traces Stable, Metrics and Logs Development (the README claims all stable) | [Swift page](https://opentelemetry.io/docs/languages/swift/), read 2026-12-04 | SW-01 | 6 months |
| `opentelemetry-cpp` 1.30.0; vcpkg and the Bazel Central Registry 1.30.0; ConanCenter 1.26.0 | [release v1.30.0](https://github.com/open-telemetry/opentelemetry-cpp/releases/tag/v1.30.0) 2026-10-22; [Conan recipe](https://conan.io/center/recipes/opentelemetry-cpp) read 2026-12-04 | CPP-04 | each release |
| C++ timeout unit: unitless means milliseconds after 1.26.0 (seconds up to 1.26.0); suffixes `ns us ms s m h`; `0` rejected | [env_variables.cc v1.30.0](https://raw.githubusercontent.com/open-telemetry/opentelemetry-cpp/v1.30.0/sdk/src/common/env_variables.cc), 2026-10-22 | CPP-04 | each release |
| C++ defaults: sampler `AlwaysOn`; `OTEL_TRACES_SAMPLER`, `OTEL_PROPAGATORS`, `OTEL_TRACES_EXPORTER` are not read; `Shutdown` and `ForceFlush` timeout `microseconds::max()` | [tracer_provider_factory.cc v1.30.0](https://raw.githubusercontent.com/open-telemetry/opentelemetry-cpp/v1.30.0/sdk/src/trace/tracer_provider_factory.cc), 2026-10-22 | CPP-01, 03 | each release |
| C++ `OTEL_SDK_DISABLED` is honoured only through the SDK-level `Provider::SetTracerProvider`; the API setter bypasses it | source and probe, 2026-12 | CPP-02 | each release |
| Header-only `EnvironmentCarrier`, `ParentBasedSamplerFactory`, `CompositePropagator`, `BaggagePropagator` and `GlobalLogHandler::SetLogHandler` exist at v1.30.0 (calls not all run) | headers at tag v1.30.0 (`parent_factory.h`, `composite_propagator.h`, `baggage_propagator.h`, `global_log_handler.h`), read 2026-12-04 | CPP-03, 05, 09 | each release |
| 1.30.0 notes: applications must recompile for the header-only baggage fix; `WITH_OTLP_RETRY_PREVIEW` and `WITH_OTLP_GRPC_SSL_MTLS_PREVIEW` removed; bare `WITH_*` names are legacy aliases of `OTELCPP_WITH_*` | [release v1.30.0](https://github.com/open-telemetry/opentelemetry-cpp/releases/tag/v1.30.0), 2026-10-22 | CPP-08 | each release |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canaries first. Every block below feeds its search from git-fed lists: Swift source (`.swift`), C++ source (`.cc .cpp .cxx .h .hpp`), `Package.swift`, `CMakeLists.txt` and the dependency manifests. `$CHECKS` is `.claude/skills/telemetry-quality-reference/checks`; `file_gate.awk` prints the files that have `HAS` (and `ALSO`) and lack `LACKS`. Besides the portable options, a block may use `-A` (context lines); it works on GNU, BSD and busybox grep and is accepted as a documented extension.

```sh
# canary: any output means the source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Swift source listed" }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no C++ source listed" }'
```

## Swift

`opentelemetry-swift` reads almost no `OTEL_*` variable, so a tool on it sets endpoint, timeout, sampler and kill switch in code. The kill switch is the tool gate's job anyway (TEL-USE-06, TEL-CFG-04).

```sh
# TEL-SW-01: a file importing both packages prints its name
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' \
  | HAS='^import OpenTelemetry(Sdk|Api)' ALSO='^import OTel *$' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-SW-01: the retired core package (read: a hit is a violation where opentelemetry-swift is 3.x)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Package.swift' ':(glob)**/Package.resolved' \
  | xargs -0 -r grep -s -H -n 'opentelemetry-swift-core' --
# TEL-SW-02: a file that bootstraps and never runs or shuts down the service prints its name
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' \
  | HAS='OTel\.bootstrap' LACKS='triggerGracefulShutdown|ServiceGroup' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-SW-03: a unit suffix on an OTEL duration prints nothing (quoted-key JSON form included)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' ':(glob)**/*.env' ':(glob)**/*.json' \
  | xargs -0 -r grep -s -H -n -E 'OTEL_[A-Z_]*(TIMEOUT|DELAY|INTERVAL)[^[:alnum:]]{1,5}[0-9]+[a-z]+' --
# TEL-SW-04: bootstrap sites, executable target entry files only (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' ':(exclude,glob)**/Tests/**' ':(exclude,glob)**/*Tests*/**' \
  | xargs -0 -r grep -s -H -n -E '(LoggingSystem|MetricsSystem|InstrumentationSystem|OTel)\.bootstrap([[:space:]]*[({]|[[:space:]]*$)' --
# TEL-SW-04: the live-environment form in a CLI that bootstraps LoggingSystem prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' \
  | xargs -0 -r grep -s -H -n -E 'OTel\.bootstrap\((configuration: *[A-Za-z_.]+)? *\)' --
# TEL-SW-06: setenv, putenv or a lowercase environment key prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.swift' \
  | xargs -0 -r grep -s -H -n -E '(setenv|putenv)\(|env\["traceparent"\]' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-SW-01 | Pick one OTel package per binary: `swift-otel` (product `OTel`, `exact: "1.6.1"` in a CLI) for server-side and Linux Swift; `opentelemetry-swift` only when the OTel API itself or Apple-platform instrumentation is required. Never import both. Never add `opentelemetry-swift-core` beside `opentelemetry-swift` 3.x. While 3.0.0 is a pre-release, production uses 2.6.0 (as of 2026-12). | `swift-otel` "does not provide an OTel instrumentation API, or general-purpose OTel SDK" and installs the swift-log, swift-metrics and swift-distributed-tracing backends, so the two compete for the same globals. 3.0.0 (pre-release, 2026-11-27) folded the core repo back and moved integrations behind package traits, none on by default. | See block TEL-SW-01: the first prints nothing, the second is a violation wherever `opentelemetry-swift` is 3.x. Target-level mixing is a `Package.swift` review item. | MUST |
| TEL-SW-02 | Run the service that `OTel.bootstrap` returns (in the application's `ServiceGroup`; in a CLI as a task-group child). Before the process exits, call `triggerGracefulShutdown()` and await the group, inside the TEL-RUN-01 deadline. Never `exit()`, `fatalError()` or cancel that task between the work and the await. | `exit(0)` and task cancellation delivered 0 of 20 spans, also with a 100 ms batch delay; the graceful path delivered 20 of 20 in 151 ms (measured 2026-12). The flush runs only in the graceful-shutdown handler, with no `atexit` path. Against a dead endpoint the graceful path blocked 10.1 s, so the bound sits outside it. | See block TEL-SW-02: prints nothing. Gates: a file-collector smoke test asserts landed count equals emitted count (TEL-RUN-09); the TEL-RUN-03 black-hole run. | MUST |
| TEL-SW-03 | Write every `OTEL_*` duration a Swift process reads as an integer count of milliseconds (`OTEL_EXPORTER_OTLP_TIMEOUT=2000`), never with a suffix. Expect the environment to override code. | `swift-otel` parses an `Int` and applies `.milliseconds`: `2s` was rejected with a warning and the 10 s default applied (10,137 ms measured). `bootstrap` applies environment overrides after the code configuration (log line `previous_value=... new_value=...`). Env-wins is the second exception of TEL-CFG-07. | See block TEL-SW-03: prints nothing in a repository with Swift tools. | MUST |
| TEL-SW-04 | Call `OTel.bootstrap` once, only in the executable target, after the TEL-USE gate has armed telemetry. A CLI that owns `LoggingSystem` (SW-CLI-15) sets `config.logs.enabled = false` and calls `OTel.bootstrap(configuration:environment:)` with a copy of the environment that has no `OTEL_SDK_DISABLED` key (the gate has already read it). | A second `LoggingSystem.bootstrap` traps (exit 132, SW-CLI-15), and the doc comment says bootstrapping twice "will result in a fatal error". `swift-otel` 1.6.1 applies `OTEL_SDK_DISABLED` to each signal's `disabled` flag after the code configuration and parses `false` and the empty string as `false`, so `OTEL_SDK_DISABLED=false` re-enables the logs signal the code turned off and bootstraps `LoggingSystem` a second time. Source-read at tag 1.6.1; the end-to-end trap is not probed, hence SHOULD. Libraries never bootstrap (SW-API-07). | See block TEL-SW-04: the first hits only the executable target's entry files, the second prints nothing in a CLI that bootstraps `LoggingSystem` (that form reads the live environment). Runtime: `OTEL_SDK_DISABLED=false BIN --version` exits with the tool's normal code, never 132. | SHOULD |
| TEL-SW-05 | Set `config.diagnosticLogLevel = .error` (or `OTEL_LOG_LEVEL=error` in the tool's own launcher) in a Swift CLI, so a successful run writes nothing to stderr. | The default `.info` diagnostic logger wrote bootstrap lines to stderr on every run (measured 2026-12). TEL-RUN-03 allows telemetry output on stderr only under the debug switch. | Gate, runtime: with a live collector, `BIN >out.txt 2>err.txt; test ! -s err.txt` succeeds. | SHOULD |
| TEL-SW-06 | Read `TRACEPARENT`, `TRACESTATE` and `BAGGAGE` once at startup, after `OTel.bootstrap`, and extract them through `InstrumentationSystem.instrument` with a dictionary keyed by the lowercase header names. Inject per child into a dictionary, upper-case its keys into a copy of the environment, and assign that copy to `Process.environment` (snippet below). Never `setenv` or `putenv`. Implements TEL-CORR-01, -03, -04. | Neither Swift package ships an env carrier; the `swift-otel` propagator reads the lowercase header key. The one-key form of the snippet joined parent, child and grandchild on one trace with correct parents (measured 2026-12); the `TRACESTATE` and `BAGGAGE` lines extend the probed form and are not probed. `ServiceContext` is task-local: spans inside `withValue` keep the parent across `await` and child tasks, `Task.detached` loses it. | See block TEL-SW-06: prints nothing. The TEL-CORR-12 stub-child test passes. | MUST |

### Swift carrier snippet (TEL-SW-06)

```swift
struct DictExtractor: Extractor { func extract(key: String, from c: [String: String]) -> String? { c[key] } }
struct DictInjector: Injector { func inject(_ v: String, forKey k: String, into c: inout [String: String]) { c[k] = v } }
let env = ProcessInfo.processInfo.environment                       // read once
var inbound: [String: String] = [:]
for k in ["TRACEPARENT", "TRACESTATE", "BAGGAGE"] { if let v = env[k] { inbound[k.lowercased()] = v } }
var ctx = ServiceContext.topLevel
InstrumentationSystem.instrument.extract(inbound, into: &ctx, using: DictExtractor())
try await ServiceContext.withValue(ctx) { try await withSpan("run") { _ in
    var out: [String: String] = [:]
    InstrumentationSystem.instrument.inject(ServiceContext.current ?? .topLevel, into: &out, using: DictInjector())
    var childEnv = env
    for (k, v) in out { childEnv[k.uppercased()] = v }              // env keys are upper case (TEL-CORR-04)
    let p = Process(); p.executableURL = exe; p.environment = childEnv; try p.run(); p.waitUntilExit()
} }
```

## C++

`opentelemetry-cpp` reads no `OTEL_PROPAGATORS`, `OTEL_TRACES_SAMPLER` or `OTEL_TRACES_EXPORTER`, so a C++ tool builds sampler and propagator in code (the stated exception to TEL-CORR-01's "through the propagator `OTEL_PROPAGATORS` configures").

```sh
# TEL-CPP-01: files that include OpenTelemetry headers and call Shutdown() or ForceFlush() with no timeout (another object's call is also listed: review)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | HAS='(->|\.)(Shutdown|ForceFlush)\(\)' ALSO='opentelemetry/' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-CPP-01: a hard exit in a traced tool prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -H -n -E '(_Exit|quick_exit)\(' --
# TEL-CPP-02: the API-level provider setter prints nothing (an alias of `opentelemetry::sdk::*`, for example `namespace metric_sdk = opentelemetry::sdk::metrics`, is a false positive; an alias of `opentelemetry::metrics` is a hit)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -H -n -E 'Provider::Set(Tracer|Meter|Logger)Provider' -- | grep -v -E 'sdk::(trace|metrics|logs)::Provider'
# TEL-CPP-03: each call passes a sampler (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -H -n -E 'TracerProviderFactory::Create\(' --
# TEL-CPP-04: a version at or below 1.26 prints nothing; any conanfile hit is a review item
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*conanfile*' ':(glob)**/MODULE.bazel' ':(glob)**/vcpkg.json' \
  | xargs -0 -r grep -s -H -n -E 'opentelemetry-cpp' -- | grep -E '(/|version[^0-9]*)1\.(1?[0-9]|2[0-6])\.'
# TEL-CPP-05: propagating through setenv or putenv prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -H -n -E '(setenv|putenv|_putenv)\(.*(TRACEPARENT|TRACESTATE|BAGGAGE|traceparent)' --
# TEL-CPP-06: every fork() with five lines of context (review list: each child branch reaches exec before any telemetry call)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.cxx' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -H -n -A5 -E '(^|[^_[:alnum:]])fork\(\)' --
# TEL-CPP-07: SDK targets linked from non-executable targets (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/CMakeLists.txt' ':(glob)**/*.cmake' \
  | xargs -0 -r grep -s -H -n -E 'opentelemetry-cpp::(trace|metrics|logs|otlp|sdk|ext)|opentelemetry_(trace|exporter)' --
# TEL-CPP-07: provider setup outside the application's setup files (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cc' ':(glob)**/*.cpp' ':(glob)**/*.h' ':(glob)**/*.hpp' \
  | xargs -0 -r grep -s -l -E 'SetTracerProvider|TracerProviderFactory' --
# TEL-CPP-08: bare WITH_ option names print nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/CMakeLists.txt' ':(glob)**/*.cmake' ':(glob)**/CMakePresets.json' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -H -n -E -e '-DWITH_(OTLP|ABI|STL)' -e '"WITH_(OTLP|ABI|STL)' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-CPP-01 | Build the providers inside a `try` in `main` and construct one RAII guard right after, whose `noexcept` destructor calls `ForceFlush(t)` then `Shutdown(t)` on each provider, with `t` from the TEL-RUN-01 deadline. Never call `Shutdown()` or `ForceFlush()` without a timeout. Never `std::_Exit` or `std::quick_exit` in a traced tool. | The default timeout is `microseconds::max()`. `std::_Exit(0)` delivered 0 of 20 spans, while `return` and `std::exit` delivered 20 only through static destruction, whose order across translation units is unspecified. 1.30.0 removed `noexcept` from provider constructors, so construction can throw. | See block TEL-CPP-01: both print nothing. `clang-tidy -checks='-*,bugprone-exception-escape'` on the file with `main` and the guard is clean. | MUST |
| TEL-CPP-02 | Install providers with `opentelemetry::sdk::trace::Provider::SetTracerProvider` (and the `sdk::metrics` and `sdk::logs` setters), never the API-level `opentelemetry::trace::Provider::SetTracerProvider`. The tool still gates first (TEL-USE-06). | Only the SDK-level setter checks `OTEL_SDK_DISABLED` (0 of 20 delivered through it; the API setter bypasses it, source). The official exporters page shows the API setter, so tutorials teach the bypass. | See block TEL-CPP-02: prints nothing. | SHOULD |
| TEL-CPP-03 | Build the sampler and propagator in code. A CI tool passes `ParentBasedSamplerFactory::Create(AlwaysOnSamplerFactory::Create())` to `TracerProviderFactory::Create`, and extracts through a `CompositePropagator` of `HttpTraceContext` and `baggage::propagation::BaggagePropagator`. Never document `OTEL_TRACES_SAMPLER`, `OTEL_PROPAGATORS` or `OTEL_TRACES_EXPORTER` as working for a C++ tool. | The one-argument `TracerProviderFactory::Create(processor)` installs `AlwaysOn`, which ignores an inherited unsampled flag and breaks TEL-CI-08. The SDK reads none of the three variables (source). The factory, composite and baggage types exist at v1.30.0; neither call was run. | See block TEL-CPP-03: review list, each call passes a sampler. Test: an inherited `TRACEPARENT` ending `-00` exports 0 spans. | MUST |
| TEL-CPP-04 | Consume opentelemetry-cpp 1.27 or newer (1.30.0 as of 2026-12, from vcpkg, the Bazel Central Registry or a CMake source build). Never the ConanCenter recipe while it is at 1.26.0 or older. | Up to 1.26.0 a unitless `OTEL_EXPORTER_OTLP_TIMEOUT` meant seconds, afterwards milliseconds, so a shared `2000` waits 2000 s on 1.26.0. ConanCenter sits four minors behind. | See block TEL-CPP-04: prints nothing; any `opentelemetry-cpp` hit in a conanfile is a review item. | MUST |
| TEL-CPP-05 | Extract once at startup with a default-constructed `opentelemetry::context::propagation::EnvironmentCarrier`. Inject through a carrier built on a `std::shared_ptr<std::map<std::string, std::string>>`, merge the map over a copy of `environ`, and pass that block to `posix_spawn`, `execve` or `CreateProcess` (snippet below). Never `setenv`, `putenv` or `_putenv` to propagate. Implements TEL-CORR-01, -03. | The header-only carrier is in the 1.30.0 API (first release not established) and nothing calls it for you. The probe's child shared the parent's trace id with the parent's span as parent (measured 2026-12). A default-constructed carrier's `Set()` is a no-op, hence the map form for injection. | See block TEL-CPP-05: prints nothing. The TEL-CORR-12 stub-child test passes. | MUST |
| TEL-CPP-06 | Never `fork()` a process that holds a live provider and then trace in the child. Spawn with `posix_spawn`, or `fork` followed at once by `exec*`, and let the new program set up its own telemetry. | Spans created in the child through the inherited provider never arrived. Building a new provider in the child hung until a 20 s `timeout` killed it. The SDK's only `pthread_atfork` handler reseeds the random generator, and the batch worker thread does not exist in the child (measured 2026-12, Linux). | See block TEL-CPP-06: review list, each child branch reaches `exec*` before any telemetry call. Gate: a fork test under `timeout 10` finishes. | MUST |
| TEL-CPP-07 | A library links only `opentelemetry-cpp::api` and never calls a provider setter or a `*Factory::Create`, nor reads `OTEL_*`. On Windows the SDK is one DLL (`OTELCPP_BUILD_DLL`; consumers define `OPENTELEMETRY_BUILD_IMPORT_DLL`). | API singletons carry default visibility (`OPENTELEMETRY_API_SINGLETON`), so an API-only shared library built even with `-fvisibility=hidden` used the application's provider (measured, Linux and GCC). ABI stability covers the API, not SDK interfaces. Two static SDK copies in two DLLs would give two providers (Windows not run). | See block TEL-CPP-07: both are review lists that must name only executable targets and the application's setup files. | SHOULD |
| TEL-CPP-08 | Rebuild every API-consuming target when bumping opentelemetry-cpp (the SDK version is part of the CI cache key). Write the `OTELCPP_WITH_*` option names in build files. | 1.30.0 says "Applications must recompile to receive the header-only baggage fix", and the NoopTracer parent fix is header-only too. Bare `WITH_*` names are legacy aliases, and 1.30.0 removed `WITH_OTLP_RETRY_PREVIEW` and `WITH_OTLP_GRPC_SSL_MTLS_PREVIEW`. | See block TEL-CPP-08: prints nothing. Reading heuristic: a version-bump change also changes the cache key. | SHOULD |
| TEL-CPP-09 | Install a handler with `opentelemetry::sdk::common::internal_log::GlobalLogHandler::SetLogHandler` in a CLI with a stderr contract, forwarding SDK diagnostics to the tool's logger at debug level. | A failed export printed `[Error] File: ...otlp_http_exporter.cc:349 [OTLP TRACE HTTP Exporter] ERROR: Export 20 trace span(s) error: 1` on stderr with exit 0 (measured 2026-12). TEL-RUN-03 allows stderr output only under the debug switch. The setter exists at v1.30.0; a handler's effect was not exercised. | Gate, runtime: dead-endpoint run, `BIN >/dev/null 2>err.txt; grep -c -F '[Error] File:' err.txt` prints 0. | SHOULD |

### C++ carrier snippet (TEL-CPP-05)

```cpp
opentelemetry::context::propagation::EnvironmentCarrier in;          // Get() reads getenv once per key and caches
auto parent_ctx = prop.Extract(in, opentelemetry::context::RuntimeContext::GetCurrent());
opentelemetry::trace::StartSpanOptions so; so.parent = parent_ctx;
auto span = tracer->StartSpan("run", {}, so);                       // prop: the composite of TEL-CPP-03
auto m = std::make_shared<std::map<std::string, std::string>>();
opentelemetry::context::propagation::EnvironmentCarrier out(m);     // Set() writes normalised keys into *m
prop.Inject(out, opentelemetry::trace::SetSpan(parent_ctx, span));
// copy environ into a map, overlay *m, build envp, posix_spawn(..., envp)
```

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **`exit(0)` after `OTel.bootstrap`, a bare `Shutdown()`, or `std::_Exit`** (TEL-SW-02, TEL-CPP-01). Each runs clean on the happy path and loses data on exit.
2. **`OTel.bootstrap` whose returned service never runs** (TEL-SW-02). **The API-level C++ setter, which ignores `OTEL_SDK_DISABLED`** (TEL-CPP-02). Setup compiles, and nothing is exported or the switch does nothing.
3. **`OTEL_SDK_DISABLED=true` expected to silence `opentelemetry-swift`** (TEL-CFG-04). **`OTEL_SDK_DISABLED=false` re-enabling signals the code disabled** (TEL-SW-04).
4. **`2s` for a Swift duration** (rejected, 10 s used, TEL-SW-03). **A unitless timeout on C++ 1.26.0 from ConanCenter** (seconds, TEL-CPP-04).
5. **`opentelemetry-swift-core` with 3.x, a 3.0.0 dependency without `traits:`, both Swift packages in one binary** (TEL-SW-01). **`-DWITH_OTLP_RETRY_PREVIEW`** (TEL-CPP-08).
6. **A one-argument `TracerProviderFactory::Create`** (AlwaysOn, TEL-CPP-03). **`OTEL_TRACES_SAMPLER` or `OTEL_PROPAGATORS` documented for a C++ tool** (TEL-CPP-03).
7. **Expecting the SDK to read `TRACEPARENT`** (TEL-SW-06, TEL-CPP-05). **`Task.detached`, and tracing in a forked C++ child** (TEL-SW-06, TEL-CPP-06).
8. **swift-otel `info` bootstrap lines and C++ `[Error] File:` export errors on stderr** (TEL-SW-05, TEL-CPP-09).
