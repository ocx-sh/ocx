---
title: Telemetry in Go and C# and .NET
summary: The TEL-GO and TEL-CS rows, owning the Go module set, the exit path, the context carrier and the library import rule, and the .NET package pins, source registration, disposal, exporter protocol and carrier
---

# Telemetry in Go and C# and .NET

Owns what is specific to the OpenTelemetry SDKs of Go and .NET: package and version choices, the exact exit call, the extract and inject code, and the traps of each language. No code in these languages existed in the surveyed codebases when this was written, so every row binds new code. Cross-language rules stay with their owners: the carrier and trust (TEL-CORR), the exit deadline and queue sizing (TEL-RUN-01, TEL-RUN-10), the `OTEL_*` contract and the kill switch (TEL-CFG-02, -04, -07), consent (TEL-USE). C# logging and listener-test rows stay in `csharp-quality` (CS-OBS-13, 17, 19, 20, 24, 29); the Java and Kotlin rows are TEL-JAVA and TEL-KT.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) · [Go](#go) · [C# and .NET](#c-and-net) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Behaviour marked "measured" was run on the versions named, 2026-12; Windows and macOS were not measured.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Go `otel` core v1.48.0; 1.48.0 moved `log/global` to a deprecated module, froze the opentracing and opencensus bridges, and made an `http`/`https` endpoint scheme override `OTEL_EXPORTER_OTLP_INSECURE` (breaking) | [releases](https://api.github.com/repos/open-telemetry/opentelemetry-go/releases/latest), 2026-12-03 | GO-01 | each minor |
| Go contrib 0.x modules: `envcar` and `otelhttp` v0.72.0, `otelslog` v0.21.0, `otlploghttp` v0.24.0; pkg.go.dev says none is the latest of its module | [pkg.go.dev envcar](https://pkg.go.dev/go.opentelemetry.io/contrib/propagators/envcar), 2026-10-02; [otlploghttp](https://pkg.go.dev/go.opentelemetry.io/otel/exporters/otlp/otlplog/otlploghttp), 2026-12-03 | GO-01, 03, 04 | each contrib release |
| The Go SDK ignores `OTEL_SDK_DISABLED` (1 span exported with `true`; matrix entry `-`); go-critic `exitAfterDefer` is enabled by default | measured; [compliance matrix](https://github.com/open-telemetry/opentelemetry-specification/blob/main/spec-compliance-matrix.md) and [go-critic](https://go-critic.com/overview.html#exitafterdefer), read 2026-12-04 | GO-02 | 6 months |
| .NET `OpenTelemetry` 1.21.0 (2026-11-11); 1.22.0-rc.1 pre-release (2026-12-02), pending: the `Simple` processor exports on a processor thread (only `ForceFlush()` waits); baggage is isolated per execution context (`AllowUnsafeLegacyFlow` restores the old flow) | [releases](https://api.github.com/repos/open-telemetry/opentelemetry-dotnet/releases?per_page=6), 2026-12-02 | CS-01, 03 | each release |
| The OTLP exporter defaults to gRPC; code setters beat env; the README gives no unit for `OTEL_EXPORTER_OTLP_TIMEOUT` (the spec says milliseconds, default 10000) | [exporter README](https://github.com/open-telemetry/opentelemetry-dotnet/blob/main/src/OpenTelemetry.Exporter.OpenTelemetryProtocol/README.md), read 2026-12-04 | CS-04 | each release |
| `EnvironmentVariableCarrier` is in `OpenTelemetry.Api` 1.21.0; `CurrentProcess` is a snapshot taken on first access | [source](https://raw.githubusercontent.com/open-telemetry/opentelemetry-dotnet/main/src/OpenTelemetry.Api/Context/Propagation/EnvironmentVariableCarrier.cs), read 2026-12-04 | CS-05 | each release |
| Disk retry (`OTEL_DOTNET_EXPERIMENTAL_OTLP_RETRY=disk`) is experimental; its permission model changed in 1.21.0 and again in 1.22.0-rc.1 | exporter README and release notes above, 2026-12-04 | CS-06 | each release |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canaries first. Every block below feeds its search from git-fed lists: Go source (`.go`, tests excluded), `go.mod`, C# source (`.cs`), and the project files (`.csproj`, `.props`, `.targets`). Run the canary of the language you touch: the other one prints on a repo without that language and is not a failure. Every `grep` carries `-s`, because `git ls-files` lists symlinks to directories and a bare `grep` would exit 123 on them. `$CHECKS` is `.claude/skills/telemetry-quality-reference/checks`; `file_gate.awk` prints the files that have `HAS` (and `ALSO`) and lack `LACKS`. Besides the portable options, the C# source-name blocks use `-h` (no file name); it works on GNU, BSD and busybox grep and is accepted as a documented extension.

```sh
# Go only: any output means the Go source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Go source listed" }'
# C# only: any output means the C# source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no C# source listed" }'
```

## Go

The kill switch is not a Go row: the SDK ignores `OTEL_SDK_DISABLED`, so the tool's own gate decides before any provider exists (TEL-USE-06, TEL-CFG-04). Queue sizing is TEL-RUN-10. In this section "provider" means a tracer, meter or logger provider. A CLI that sends one span with no SDK copies `templates/otel-span.go` (`SendSpan`: URL per TEL-CFG-01, one 500 ms deadline, no retry, errors swallowed, JSON from `encoding/json`; not compiled when written, UNVERIFIED (2026-12-04)); the SDK rows below do not apply to it.

```sh
# TEL-GO-01: a go.mod whose direct core requires sit on more than one v1 minor prints its name (testdata and vendor excluded; // indirect lines are out of scope)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/go.mod' ':(exclude,glob)**/testdata/**' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -E 'go\.opentelemetry\.io/otel(/sdk|/trace|/metric|/exporters/otlp/otlp(trace|metric)/otlp(trace|metric)http)?[[:space:]]+v1\.[0-9]+' -- \
  | grep -v -F '// indirect' \
  | awk '{ split($1, p, ":"); split($3, v, "."); if (!((p[1], v[2]) in s)) { s[p[1], v[2]] = 1; c[p[1]]++ } } END { for (f in c) if (c[f] > 1) print f }'
# TEL-GO-01: banned imports
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -n -E '"go\.opentelemetry\.io/otel/(log/global|bridge/(opentracing|opencensus))"' --
# TEL-GO-02: directories that build a provider and also call os.Exit or log.Fatal (review list: setup and exit sit in different files of one package)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r awk 'FNR == 1 { d = FILENAME; sub(/[^\/]*$/, "", d) } /New(Tracer|Meter|Logger)Provider\(/ && !/noop\.New/ { p[d] = 1 } /(os\.Exit|log\.Fatal(f|ln)?)\(/ { e[d] = e[d] " " FILENAME ":" FNR } END { for (d in e) if (d in p) print d ":" e[d] }'
# TEL-GO-02: a shutdown with no deadline (provider receivers and shutdown helpers; a throwaway in-memory provider is a review item)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -n -E -e '(^|[^[:alnum:]_])([a-z]*(tp|mp|lp)|[[:alnum:]_.]*([Pp]rovider|[Ee]xporter))\.Shutdown\(context\.(Background|TODO)\(\)\)' -e 'shutdown[A-Za-z]+\(context\.(Background|TODO)\(\)\)' --
# TEL-GO-02: files that import the SDK and call any Shutdown with context.Background or TODO (any receiver name; a non-provider receiver such as http.Server is a review item)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | HAS='\.Shutdown\(context\.(Background|TODO)\(\)\)' ALSO='"go\.opentelemetry\.io/otel/sdk' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-GO-02: where each provider or shutdown-helper context came from (review list; http.Server.Shutdown and other receivers are not listed)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -n -E -e '(^|[^[:alnum:]_])([a-z]*(tp|mp|lp)|[[:alnum:]_.]*([Pp]rovider|[Ee]xporter))\.Shutdown\([a-zA-Z_]+\)' -e 'shutdown[A-Za-z]+\([a-zA-Z_]+\)' --
# TEL-GO-03: banned carrier writes print nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/*.gen.go' ':(exclude,glob)**/generated_*.go' ':(exclude,glob)**/testdata/**' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/e2e/**' \
  | xargs -0 -r grep -s -H -n -E 'SetEnvFunc *:.*os\.Setenv|os\.Setenv\("(TRACEPARENT|TRACESTATE|BAGGAGE)"|(^|[^[:alnum:]_.])(cmd|command|c)\.Env *= *\[\]string\{' --
# TEL-GO-03: extract sites, one startup site per binary (review list: envcar or a hand-built MapCarrier; a MapCarrier fed from a resource's status or annotation is the TEL-CORR-01 untrusted-input case, not a startup site)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/*.gen.go' ':(exclude,glob)**/generated_*.go' ':(exclude,glob)**/testdata/**' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -n -E -e '\.Extract\([^)]*[Cc]arrier' -e 'Getenv\((strings\.ToUpper|"(TRACEPARENT|TRACESTATE|BAGGAGE)")' --
# TEL-GO-04: files that import otelslog and still call the context-less log methods (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | HAS='\.(Debug|Info|Warn|Error)\("' ALSO='bridges/otelslog' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-GO-05: files that import the SDK or set a provider (review list: only setup files)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/*.gen.go' ':(exclude,glob)**/generated_*.go' ':(exclude,glob)**/testdata/**' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -l -E '"go\.opentelemetry\.io/otel/(sdk|exporters)|otel\.Set(Tracer|Meter|Logger)Provider\(' --
# TEL-GO-06: more than one versioned semconv import version prints a line (compare the one version with the TEL-ATTR-01 tag by eye)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/*.gen.go' ':(exclude,glob)**/generated_*.go' ':(exclude,glob)**/testdata/**' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -h -o -E 'otel/semconv/v[0-9]+\.[0-9]+\.[0-9]+' -- \
  | sort -u | awk '{ print; n++ } END { if (n > 1) print "more than one semconv import version" }'
# TEL-GO-07: files that import autoexport and read no environment variable or consent (review list: the gate sits in the same file or its caller)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | HAS='contrib/exporters/autoexport' LACKS='os\.(Getenv|LookupEnv)|[Cc]onsent' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-GO-08: a sampler pinned to always-on in code prints nothing (a tool that extracts an inbound context needs ParentBased)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.go' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' \
  | xargs -0 -r grep -s -H -n -E 'WithSampler\([A-Za-z_]+\.AlwaysSample\(' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-GO-01 | Keep `go.opentelemetry.io/otel`, `/sdk`, `/trace`, `/metric` and the `otlp*http` trace and metric exporters on one `v1.N.x` (v1.48.0 as of 2026-12). Bump each 0.x module (`otlploghttp` v0.24.0, `contrib/propagators/envcar` v0.72.0, `contrib/bridges/otelslog` v0.21.0, `otelhttp` v0.72.0) on its own, and re-run the carrier and black-hole tests after each bump. Import none of `otel/log/global`, `otel/bridge/opentracing`, `otel/bridge/opencensus`. | 1.48.0 moved `log/global` into a deprecated compatibility module, froze both bridges, and made an `http` or `https` endpoint scheme override `OTEL_EXPORTER_OTLP_INSECURE`. The log exporter and bridges stay 0.x under a Stable status label, so a blanket bump breaks them. | See block TEL-GO-01. Both prints must be empty. The first compares minors of direct requires only: `v1.48.0` beside `v1.48.1` passes, `v1.47.0` beside `v1.48.0` is listed. `// indirect` requires (chosen by minimal version selection, not by the author) and vendored trees are out of scope: review them with `go mod graph`. | MUST |
| TEL-GO-02 | Make `main` call `run() error` and exit only after it returns. No function that built a provider, or defers its shutdown, calls `os.Exit` or `log.Fatal*`. With the batch processor, give every provider's `Shutdown` one shared `context.WithTimeout` derived from the TEL-RUN-01 deadline, never `context.Background()`. A `NewSimpleSpanProcessor` exports on `End`: the exit path must end every span before `os.Exit`, it then needs no `Shutdown`, but each span end blocks on the exporter timeout (TEL-RUN-04, TEL-RUN-10). | A deferred `tp.Shutdown` followed by `os.Exit(0)` or `log.Fatal` delivered 0 of 200 spans, a return with the defer delivered 200 (measured 2026-12). `context.Background()` waited 2 x 10 s on a dead endpoint, while a shared 1 s context returned in 1.07 s: in Go the context is the bound. | Enable the go-critic `exitAfterDefer` checker in golangci-lint (on by default). See block TEL-GO-02 (vendored trees excluded): the first list names directories to read for exits after `run()` returned (noisy in a large repo), the second prints nothing for a provider receiver or a `shutdown*` helper called with `context.Background()` (a throwaway in-memory provider is a review item), the third lists, per file, any SDK-importing file that calls any `Shutdown(context.Background())` or `TODO()`, because the receiver-name list of the second misses short receivers such as `p` from a type assertion (a non-provider receiver such as `http.Server` is a review item), the fourth shows where each provider or helper context came from (`ctx := context.Background(); tp.Shutdown(ctx)` passes the second; `http.Server.Shutdown` is not listed). The first list skips a directory whose only provider is `noop.New*Provider`. Gate: the TEL-RUN-03 black-hole run. | MUST |
| TEL-GO-03 | Extract the caller's context once at startup with `envcar.Carrier{}`. Inject per child into a copy of `os.Environ()` assigned to `cmd.Env` (snippet below). Never pass `os.Setenv` as `SetEnvFunc`, and never assign a `cmd.Env` literal that drops the inherited environment. Implements TEL-CORR-01, -03, -05, -13. | With `TRACEPARENT` set and no extract the span got a new trace id. With the snippet, parent and child shared one trace id and the child's parent was the parent's span (measured 2026-12). The envcar docs discourage `os.Setenv`; the ban rests on the TEL-CORR-03 race. `exec.Cmd.Env` keeps the last value of a duplicate key, so the appended value wins. A controller that restores context per object from a resource's status or annotation (`MapCarrier`, seen in `tektoncd/pipeline`) is outside the startup-extract rule: treat that value as untrusted input (TEL-CORR-01). | See block TEL-GO-03: the first prints nothing (tests, generated files, `testdata`, `vendor` and `e2e` launcher directories excluded; `img.Config.Env` is not a child environment and does not match), the second lists one startup site per binary, `envcar` or a hand-built `MapCarrier` (review list). The TEL-CORR-12 stub-child test passes. | MUST |
| TEL-GO-04 | Bridge `slog` to OTel with `otelslog` beside the stderr handler (GO-OBS-01, GO-CLI-03). Log with the `*Context` methods (`InfoContext(ctx, ...)`) wherever a span is active. Shut the `LoggerProvider` down in the same bounded exit path as the tracer provider. | An `InfoContext` record carried the active span's trace id (measured 2026-12). The handler takes its correlation from the `context.Context`, so a context-less call has nothing to correlate (not probed separately). | See block TEL-GO-04: review list, only in modules that import `otelslog`. Each hit in code that runs inside a span becomes a `*Context` call. | SHOULD |
| TEL-GO-05 | Implements TEL-LIB-01 for Go. A library imports only the `go.opentelemetry.io/otel`, `/trace` and `/metric` API packages. It gets its tracer from `otel.Tracer("<import path>")` or an injected `trace.TracerProvider`, never imports `/sdk` or `/exporters`, and never calls `otel.Set*Provider`. The application sets providers once, in one setup function. | The official guidance for a library is to install only the API package. A library-side provider duplicates the pipeline and owns a lifecycle it cannot end. The severity is TEL-LIB-01's. GO-OBS-02 and GO-OBS-03 are the logging half. | See block TEL-GO-05: review list that must name only the application's setup files (tests, generated files and `testdata` excluded). | MUST |
| TEL-GO-06 | Import one `go.opentelemetry.io/otel/semconv/vX.Y.Z` package per module, equal to the tag pinned for TEL-ATTR-01 or a documented older one, never a second version. Stamp the resource `schema_url` from that package only. | Real Go tools import `semconv/v1.4.0`, `v1.17.0`, `v1.40.0` and `v1.43.0` side by side and stamp `semconv.SchemaURL` from whichever file built the resource, while TEL-ATTR-01 pins the registry manifest and not the SDK import. Merging resources with different schema URLs is a known SDK failure mode (UNVERIFIED (2026-12-04)). | See block TEL-GO-06: prints one version and nothing else. Compare that version with the TEL-ATTR-01 tag by eye. | MUST |
| TEL-GO-07 | In a CLI, never call `autoexport.NewSpanExporter`, `NewMetricReader` or `NewLogExporter` (`contrib/exporters/autoexport`) before the consent and kill-switch gate (TEL-USE-01, -03) has passed. Test the gate once with the exporter variables unset. | With no environment the helper builds an OTLP exporter to `localhost:4317` or `:4318`, so an ungated call exports for every user who has not opted in. Its own documentation says exporting is assumed always on. | See block TEL-GO-07: review list; a hit needs an `os.Getenv`, a consent call or an early return before the `autoexport.New` line, in the file or its caller. Runtime: with no environment, 0 requests reach a listener on 4317 and 4318. | MUST |
| TEL-GO-08 | In a tool that extracts an inbound context (TEL-GO-03), never pass `sdktrace.WithSampler(sdktrace.AlwaysSample())`. Use `sdktrace.WithSampler(sdktrace.ParentBased(sdktrace.AlwaysSample()))`. Sibling of TEL-CS-07 and TEL-CPP-03. | `AlwaysSample` ignores the inherited sampled flag, so a CI parent that sampled the run out (`-00`) still gets exported spans from the child, which breaks TEL-CI-08. The TEL-CI-08 gate reads only `OTEL_TRACES_SAMPLER` in yml, yaml and sh files, so a sampler set in code is invisible to it. The Go constructors were not run (UNVERIFIED (2026-12-04)). | See block TEL-GO-08: prints nothing. Test: an inbound `TRACEPARENT` ending `-00` exports 0 spans. | MUST |

### Go carrier snippet (TEL-GO-03)

```go
prop := propagation.NewCompositeTextMapPropagator(propagation.TraceContext{}, propagation.Baggage{})
base := prop.Extract(context.Background(), &envcar.Carrier{})   // once; an absent or invalid value yields a root
ctx, span := tracer.Start(base, "run")
defer span.End()
cmd := exec.CommandContext(ctx, tool, args...)
env := os.Environ()                                              // inherit by default (TEL-CORR-05)
prop.Inject(ctx, &envcar.Carrier{SetEnvFunc: func(k, v string) { env = append(env, k+"="+v) }})
cmd.Env = env                                                    // os/exec keeps the last value of a duplicate key
```

## C# and .NET

```sh
# TEL-CS-01: a floating or ranged version on the three core packages prints nothing (a $(property) or versionless reference is not flagged)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.csproj' ':(glob)**/*.props' ':(glob)**/*.targets' \
  | xargs -0 -r grep -s -H -n -E 'Include="OpenTelemetry(\.Api|\.Exporter\.OpenTelemetryProtocol)?"[^>]*Version="[^"$]*[*,()][^"]*"' --
# TEL-CS-01: more than one literal version across the three packages prints a line
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.csproj' ':(glob)**/*.props' ':(glob)**/*.targets' \
  | xargs -0 -r grep -s -H -n -E 'Include="OpenTelemetry(\.Api|\.Exporter\.OpenTelemetryProtocol)?"' -- \
  | grep -o -E 'Version="\[?[0-9][^"]*"' | tr -d '[]' | sort -u | awk 'END { if (NR > 1) print "more than one OpenTelemetry version" }'
# TEL-CS-01: with a Directory.Packages.props, a project that still carries a literal Version prints (central package management override)
if [ -n "$(git ls-files -- ':(glob)**/Directory.Packages.props')" ]; then
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.csproj' \
    | xargs -0 -r grep -s -H -n -E '<PackageReference[^>]*Include="OpenTelemetry[^"]*"[^>]*Version="[[0-9]' --
fi
# TEL-CS-02: a created ActivitySource (field, local or property) or Meter name with no exact or Prefix.* registration is printed (code and OTEL_DOTNET_AUTO_*_ADDITIONAL_* registrations; test paths skipped)
{ git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' \
    | xargs -0 -r grep -s -h -o -E 'Add(Source|Meter)\("[^"]+"' -- | awk -F'"' '{ print "R", $2 }'
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Dockerfile*' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.env' \
    | xargs -0 -r grep -s -h -o -E 'OTEL_DOTNET_AUTO_(TRACES|METRICS)_ADDITIONAL_(SOURCES|METERS)=[^ "]+' -- \
    | awk -F= '{ n = split($2, a, ","); for (i = 1; i <= n; i++) print "R", a[i] }'
  git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' ':(exclude,glob)**/*[Tt]ests.cs' \
    | xargs -0 -r grep -s -h -o -E '(new (ActivitySource|Meter)|(ActivitySource|Meter)\??[[:space:]]+[A-Za-z_]+[[:space:]]*(\{[^}]*\})?[[:space:]]*=[[:space:]]*new)\("[^"]+"' -- | awk -F'"' '{ print "N", $2 }'
} | awk '$1 == "R" { r[$2] = 1; next } { ok = 0; for (p in r) if (p == $2 || (p ~ /\*$/ && index($2, substr(p, 1, length(p) - 1)) == 1)) ok = 1; if (!ok) print $2 }' | sort -u
# TEL-CS-02: a non-literal AddSource or AddMeter argument (review list: every name printed above is then a review item, not a finding)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | xargs -0 -r grep -s -H -n -E 'Add(Source|Meter)\([A-Za-z_]' --
# TEL-CS-03: files that call Environment.Exit, build a provider and never call ForceFlush (tests excluded; per file, so an exit path in another file is a review item, as is an exit before any provider exists)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | HAS='Environment\.Exit\(' ALSO='Create(Tracer|Meter)ProviderBuilder|AddOpenTelemetry' LACKS='ForceFlush\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-CS-03: files that build a provider with Sdk.Create*ProviderBuilder and have no using and no Shutdown or Dispose call (tests excluded; a provider ended in another file is a review item)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | HAS='Sdk\.Create(Tracer|Meter)ProviderBuilder\(' LACKS='using |\.(Shutdown|Dispose)\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-CS-04: files that set an exporter Endpoint in code and never set Protocol
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' \
  | HAS='\.Endpoint *=' ALSO='AddOtlpExporter' LACKS='\.Protocol *=' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-CS-05: extract sites, one startup site per binary (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' \
  | xargs -0 -r grep -s -H -n -E 'EnvironmentVariableCarrier\.(CurrentProcess|Capture)' --
# TEL-CS-05: banned child-environment forms print nothing (tests excluded; case-sensitive, so the lowercase `traceparent` header key of a carrier is not a hit)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | xargs -0 -r grep -s -H -n -E -e '"(TRACEPARENT|TRACESTATE|BAGGAGE)"' -e 'Environment\.Clear\(\)' -e 'SetEnvironmentVariable[[:space:]]*\([[:space:]]*"(TRACEPARENT|TRACESTATE|BAGGAGE|OTEL_EXPORTER_OTLP_[A-Za-z0-9_]*HEADERS)' --
# TEL-CS-05: hand-rolled injection (review list: compare each hit with Propagators.DefaultTextMapPropagator.Inject)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | xargs -0 -r grep -s -H -n -i -E 'Environment\[[^]]*(traceparent|tracestate|baggage|otel_service_name)' --
# TEL-CS-07: a sampler pinned to always-on in code prints nothing (a tool that extracts an inbound context needs ParentBased)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.cs' ':(exclude,glob)**/*[Tt]est*/**' \
  | xargs -0 -r grep -s -H -n -E 'SetSampler\(new AlwaysOnSampler' --
# TEL-CS-06: disk retry permission check disabled prints nothing (also matches the JSON form)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -s -H -n -i -E 'DISK_RETRY_CHECK_PERMISSIONS[^[:alnum:]]{1,5}false' --
# TEL-CS-06: disk retry switched on (review list: only service deployment files)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -s -H -n -i -E 'OTEL_DOTNET_EXPERIMENTAL_OTLP_RETRY[^[:alnum:]_]{1,5}disk' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-CS-01 | Pin `OpenTelemetry`, `OpenTelemetry.Api` and `OpenTelemetry.Exporter.OpenTelemetryProtocol` to one exact version (1.21.0 as of 2026-12). Never use a floating `*` or a range. Use a `-rc` (1.22.0-rc.1) only on an evaluation branch. | The three version together. 1.22.0-rc.1 changes what a CLI relies on: `ExportProcessorType.Simple` exports on a processor thread so only `ForceFlush()` waits, and ambient baggage no longer flows out of awaited methods. | See block TEL-CS-01: the first prints nothing, the second prints nothing when the three packages share one literal version. Only the three named packages are checked; NuGet's exact `[1.21.0]` form passes, and `$(property)` or template tokens count as no version. Under central package management project files carry no version, so the third command prints any project that still sets one; a version in a child `<Version>` element is a review item. | MUST |
| TEL-CS-02 | Register every `ActivitySource` and `Meter` the application means to export with `AddSource(name)` or `AddMeter(name)` (the exact literal, or a documented `Prefix.*` wildcard), or through `OTEL_DOTNET_AUTO_{TRACES,METRICS}_ADDITIONAL_{SOURCES,METERS}` when the .NET automatic instrumentation is the host. Add a test that one activity from each source reaches an in-memory exporter. | An unregistered source returns `null` from `StartActivity` and exports nothing, with no error (0 spans measured 2026-12): the top silent failure of .NET setups. It is the application side of CS-OBS-17. | See block TEL-CS-02: it prints each created source or meter name with no registration (code, or the auto-instrumentation variable in a Dockerfile, YAML or `.env` file; test paths skipped) and prints nothing when all are registered. It sees C# 9 target-typed `ActivitySource S = new("x")`. It sees fields, locals and `Source { get; } = new("x")` properties. A name held in a constant is not seen (CS-OBS-20 already requires literal names). A registration through a non-literal argument (`AddSource(Activities.Source.Name)`) defeats the literal match: the last command lists such calls, and then every printed name is a review item. Gate: the in-memory-exporter test. | MUST |
| TEL-CS-03 | Hold the `TracerProvider`, the `MeterProvider` and the OTel `LoggerFactory` in `using`, or in a static field that gets `ForceFlush(ms)` and `Shutdown(ms)` on every exit path, and return the exit code from `Main`. Before any `Environment.Exit`, call `ForceFlush(ms)` with `ms` from the TEL-RUN-01 deadline, and treat `false` as lost data, never as a reason to change the exit code. Keep `BatchExportProcessorOptions.MaxQueueSize` at or above `MaxExportBatchSize` (512 by default). | .NET has no implicit flush at process end: `Environment.Exit(0)` without a flush, and a plain return without `Dispose`, each delivered 0 of 200; `Dispose()` and `ForceFlush(5000)` delivered 200; a queue below the batch size threw at `Build()` (measured 2026-12). The SDK's flush default is `Timeout.Infinite`. Log records are lost the same way (not probed for logs). | See block TEL-CS-03 (tests excluded): the first prints nothing, the second is a per-file gate and prints nothing when the file has a `using`, `Shutdown(` or `Dispose(` (a provider ended in another file is a review item; a cross-file exit path is likewise a review item for the first). A `Program.cs` that exits on a config check before any provider is built is an expected false positive of the first. Gate: the TEL-RUN-03 black-hole run. | MUST |
| TEL-CS-04 | Set `Protocol` on every `AddOtlpExporter` that sets `Endpoint` in code (`OtlpExportProtocol.HttpProtobuf` for a `:4318` endpoint). Env-configured runs follow TEL-CFG-02. | The exporter defaults to gRPC. With no protocol, an HTTP-port endpoint received 0 spans while the gRPC port received 1 (measured 2026-12; the README states the gRPC default). | See block TEL-CS-04: prints nothing. | MUST |
| TEL-CS-05 | Extract once at startup from `EnvironmentVariableCarrier.CurrentProcess` through `Propagators.DefaultTextMapPropagator`. Start the root `Activity` with the extracted `ActivityContext`. Inject per child into a dictionary copied into `ProcessStartInfo.Environment` (snippet below). Implements TEL-CORR-01, -03, -13; CS-OBS-29 owns the child-environment bans. | No .NET 10 runtime component or OpenTelemetry package reads `TRACEPARENT` (the .NET SDK CLI reads it by hand): `Activity.Current` stayed null and the span got a new trace id. With the snippet, parent and child shared the caller's trace id (measured 2026-12). `CurrentProcess` is a snapshot taken on first access, and `Set` writes only normalised keys. A tool that builds no SDK before extracting may find the default propagator unset (the .NET SDK CLI sets it by hand with a comment saying so; not re-probed here, UNVERIFIED (2026-12-04)), so the snippet sets it first. | See block TEL-CS-05: the first lists one startup site per binary (review list), the second prints nothing (case-sensitive: a lowercase `traceparent` header key is not a hit), the third lists hand-written trace keys to compare with the propagator (review list; a plain `environment["OTEL_SERVICE_NAME"]` in an injection dictionary is expected). The TEL-CORR-12 stub-child test passes. | MUST |
| TEL-CS-06 | Never set `OTEL_DOTNET_EXPERIMENTAL_OTLP_RETRY=disk` for a CLI or CI step. A service that sets it names a dedicated `OTEL_DOTNET_EXPERIMENTAL_OTLP_DISK_RETRY_DIRECTORY_PATH` and never sets `OTEL_DOTNET_EXPERIMENTAL_OTLP_DISK_RETRY_CHECK_PERMISSIONS=false`. | The feature is experimental, stored files are resent with the exporter's credentials, and its permission model changed in 1.21.0 and again in 1.22.0-rc.1. Interactive telemetry keeps no spool (TEL-RUN-13); spools follow TEL-RUN-14 and -15. | See block TEL-CS-06: the first prints nothing, the second hits only service deployment files (review list). | SHOULD |
| TEL-CS-07 | In a tool that extracts an inbound context (TEL-CS-05), never call `SetSampler(new AlwaysOnSampler())`. Use `SetSampler(new ParentBasedSampler(new AlwaysOnSampler()))`. Sibling of TEL-GO-08 and TEL-CPP-03. | `AlwaysOnSampler` ignores the inherited sampled flag, so a CI parent that sampled the run out (`-00`) still gets exported spans from the child, which breaks TEL-CI-08. The TEL-CI-08 gate reads only `OTEL_TRACES_SAMPLER` in yml, yaml and sh files, so a sampler set in code is invisible to it. Seen in `dotnet/sdk` `TelemetryClient.cs`, which pins `AlwaysOnSampler` and extracts the caller's `TRACEPARENT` in the same file. The `ParentBasedSampler` form was not run (UNVERIFIED (2026-12-04)). | See block TEL-CS-07: prints nothing. Test: an inbound `TRACEPARENT` ending `-00` exports 0 spans. | MUST |

### C# carrier snippet (TEL-CS-05)

```csharp
Sdk.SetDefaultTextMapPropagator(new CompositeTextMapPropagator(new TraceContextPropagator(), new BaggagePropagator())); // harmless if already set
var pc = Propagators.DefaultTextMapPropagator.Extract(default,
    EnvironmentVariableCarrier.CurrentProcess, (c, k) => EnvironmentVariableCarrier.Get(c, k));
using var run = Source.StartActivity("run", ActivityKind.Internal, pc.ActivityContext); // default context: new root
var env = new Dictionary<string, string?>();
Propagators.DefaultTextMapPropagator.Inject(new PropagationContext(run?.Context ?? default, Baggage.Current), env,
    (c, k, v) => EnvironmentVariableCarrier.Set(c, k, v));
foreach (var kv in env) psi.Environment[kv.Key] = kv.Value;                             // the child's copy only
```

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **`defer tp.Shutdown(ctx)` followed by `log.Fatal` or `os.Exit`, or a .NET `Environment.Exit` with an undisposed provider** (TEL-GO-02, TEL-CS-03). Both run clean on the happy path and lose data only on exit.
2. **`new ActivitySource("x")` with no `AddSource("x")`** (TEL-CS-02). Setup compiles and nothing is exported. **`AddOtlpExporter` with an HTTP endpoint and the gRPC default** (TEL-CS-04). **`OTEL_EXPORTER_OTLP_TIMEOUT=10` meant as seconds**: Go and .NET read milliseconds (TEL-CFG-03 owns the unit).
3. **Expecting `OTEL_SDK_DISABLED=true` to silence a Go process** (TEL-CFG-04; the tool gate decides). **Assuming the SDK reads `TRACEPARENT`**: neither does (TEL-GO-03, TEL-CS-05).
4. **Training-era imports and bumps**: `otel/log/global`, the opentracing and opencensus bridges, one `v1` minor beside another, a floating `*` or an `-rc` package (TEL-GO-01, TEL-CS-01).
5. **An always-on sampler pinned in code beside an inbound extract** (TEL-GO-08, TEL-CS-07). **Disk retry for a CLI** (TEL-CS-06). **A library that creates its own provider** (TEL-GO-05). **An `autoexport` call with no gate** (TEL-GO-07).
