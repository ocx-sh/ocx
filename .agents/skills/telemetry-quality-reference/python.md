---
title: Python OpenTelemetry Rules
summary: The TEL-PY rows for a Python tool that exports telemetry, owning package pins, provider shutdown, the timeout unit, exporter protocol, the env carrier, fork safety, logs and the stdlib emitter
---

# Python OpenTelemetry Rules

Owns what a Python tool does when it imports the OpenTelemetry SDK or hand-builds an OTLP request: package lines, the exit call, the exporter timeout and protocol, the parent carrier, fork, logs and the stdlib emitter. The outer deadline and exit identity are `TEL-RUN-01` to `-03`. The off sources and the env table across languages are `TEL-USE` and `TEL-CFG`. Carrier rules across languages are `TEL-CORR`. The shell emitters are `TEL-SH`.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Pins and Protocol](#pins-and-protocol) · [Exit, Timeout and Fork](#exit-timeout-and-fork) ·
[Carrier, Logs and Transport](#carrier-logs-and-transport) · [The Stdlib Emitter](#the-stdlib-emitter) ·
[What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Re-check a row on the event or interval in its last column.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Python SDK 1.45.3, contrib and semconv 0.66b3 (pairing `0.(N+21)bX`) | [CHANGELOG](https://raw.githubusercontent.com/open-telemetry/opentelemetry-python/main/CHANGELOG.md), 2026-12-01 | 01 | each SDK minor |
| 1.45.0 switched to a urllib3 transport that ignored `HTTPS_PROXY`; restored in 1.45.1 (probed) | probe 2026-12 | 01, 08 | each SDK minor |
| Exporter timeout is read as seconds (`float(raw)`), default 10; `=2000` blocked past 25 s, `=2` took 2.01 s | [exporter source v1.45.3](https://raw.githubusercontent.com/open-telemetry/opentelemetry-python/v1.45.3/exporter/opentelemetry-exporter-otlp-proto-http/src/opentelemetry/exporter/otlp/proto/http/_common/__init__.py), 2026-12-01 | 03 | each SDK minor |
| `OTEL_BSP_EXPORT_TIMEOUT` and `OTEL_BLRP_EXPORT_TIMEOUT` are stored and never enforced; `BatchSpanProcessor.shutdown()` takes no timeout | [issue 4555](https://github.com/open-telemetry/opentelemetry-python/issues/4555), 2026-10-11 | 03 | each SDK minor |
| `otel-cli` reads a bare integer timeout as seconds, default `1s`; Rust and JavaScript read milliseconds | [config.go](https://raw.githubusercontent.com/tobert/otel-cli/main/otelcli/config.go), read 2026-12-04 | 03 | 6 months |
| The configurator maps exporter `otlp` with no protocol variable to `otlp_proto_grpc`; the exporter classes default to HTTP 4318 (proto-http) and gRPC 4317 (proto-grpc) | [configurator v1.45.3](https://raw.githubusercontent.com/open-telemetry/opentelemetry-python/v1.45.3/opentelemetry-sdk/src/opentelemetry/sdk/_configuration/__init__.py), 2026-12-01 | 04 | each SDK minor |
| `opentelemetry-distro` calls `setdefault(OTEL_EXPORTER_OTLP_PROTOCOL, "grpc")` | [distro source](https://raw.githubusercontent.com/open-telemetry/opentelemetry-python-contrib/main/opentelemetry-distro/src/opentelemetry/distro/__init__.py), read 2026-12-04 | 04 | each contrib minor |
| Env carrier is the private module `opentelemetry.propagators._envcarrier`; 1.44.0 removed snapshot caching, so the getter takes the mapping (issue 5366). No SDK path auto-reads `TRACEPARENT` | [source](https://raw.githubusercontent.com/open-telemetry/opentelemetry-python/main/opentelemetry-api/src/opentelemetry/propagators/_envcarrier.py), 2026-12-01 | 05 | each SDK minor |
| 1.45.3 re-creates batch and metric-reader threads after fork and clears the child queue; the `requests` socket and cumulative metric state stay shared (issue 2767, open) | probe 2026-12 | 06 | each SDK minor |
| Python logs status Development; the SDK's own `LoggingHandler` is deprecated | [status page](https://opentelemetry.io/docs/languages/python/), read 2026-12-04 | 07 | 6 months |
| `OTEL_SDK_DISABLED` is true on case-insensitive `true` only | [spec](https://raw.githubusercontent.com/open-telemetry/opentelemetry-specification/main/specification/configuration/sdk-environment-variables.md), read 2026-12-04 | 09 | spec release |
| `opentelemetry-exporter-otlp-json-http` 0.66b3, Beta, is the official JSON exporter | [PyPI](https://pypi.org/project/opentelemetry-exporter-otlp-json-http/), read 2026-12-04 | 09 | 6 months |
| The 5 s ceiling on a hand-rolled emitter's timeout, the 500 ms exit budget | **pinned** house conventions, not measured thresholds | 02, 09 | an adopter overrides once |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canary first. `CHECKS` is the `checks/` directory of this skill.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# canary: any output means the source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(exclude,glob)**/tests/**' ':(exclude,glob)**/test_*.py' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Python source" }'
```

## Pins and Protocol

```sh
# TEL-PY-01: (1) the 1.45.0 line in manifests; (2) in uv.lock; (3) split minors in uv.lock; (4) every spec that is not an exact `==1.N.M` pin
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pyproject.toml' ':(glob)**/*requirements*.txt' \
  | xargs -0 -r grep -H -n -E -e 'opentelemetry-(api|sdk|exporter-otlp-proto-(http|grpc))[^0-9]*1\.45\.0([^0-9.]|$)' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/uv.lock' \
  | xargs -0 -r grep -H -A1 -E -e '^name = "opentelemetry-(api|sdk|exporter-otlp-proto-(http|grpc))"' -- | grep -E -e 'version = "1\.45\.0"'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/uv.lock' \
  | xargs -0 -r awk 'function rep() { n = 0; for (k in v) n++; if (n > 1) print f ": split minors"; split("", v) } FNR == 1 { rep(); f = FILENAME } /^name = "opentelemetry-(api|sdk|exporter-otlp-proto-(http|grpc))"/ { w = 1; next } w && /^version = / { x = $3; gsub(/"/, "", x); split(x, p, "."); v[p[1] "." p[2]] = 1; w = 0 } END { rep() }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pyproject.toml' ':(glob)**/*requirements*.txt' \
  | xargs -0 -r grep -H -n -E -e '^[^#]*opentelemetry-(api|sdk|exporter-otlp-proto-(http|grpc))([^-a-z]|$)' -- | grep -v -E -e '==[[:space:]]*1\.[0-9]+\.[0-9]+'
# TEL-PY-04: (a) review list, distro and gRPC exporter; (b) a file that selects the otlp exporter and never sets the protocol
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pyproject.toml' ':(glob)**/*.py' ':(exclude,glob)**/test_*.py' ':(exclude,glob)**/*_test.py' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'opentelemetry-distro|opentelemetry-instrument([^a-z]|$)|otlp-proto-grpc' -- | grep -v -E -e '^[^:]*:[0-9]+:[[:space:]]*#'
git ls-files -z --cached --others --exclude-standard -- . ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/*.go' ':(exclude,glob)**/*.cs' ':(exclude,glob)**/*.rs' \
  | HAS='OTEL_TRACES_EXPORTER[^[:alnum:]_]+otlp([^_[:alnum:]]|$)' LACKS='OTEL_EXPORTER_OTLP_PROTOCOL' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- 2>/dev/null
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PY-01 | Pin `opentelemetry-api`, `opentelemetry-sdk` and every `opentelemetry-exporter-otlp-proto-*` to one `1.N.x` (1.45.3 as of 2026-12), and contrib, distro and semconv to the paired `0.(N+21)bX` (0.66b3). Never 1.45.0. Scope: CLIs, steps and services use exact `==` pins. A published library package (`TEL-LIB`) declares a lower bound on the API and is reviewed, not failed. | Split minors fail at import. 1.45.0 switched to a urllib3 transport that ignores `HTTPS_PROXY`, restored in 1.45.1 (probed). | See block TEL-PY-01; all four commands print nothing for a CLI, step or service. Command (4) lists every non-`==` spec (range, `~=`, unpinned); on a library each hit is a review item. In `uv.lock` the version is on the line after the name, which is why the second command uses `-A1`. | MUST |
| TEL-PY-04 | Build the exporter from the HTTP class in code for CLIs, steps and scripts. Wherever the env configurator runs (`OTEL_TRACES_EXPORTER=otlp`, `opentelemetry-instrument`, the distro), set `OTEL_EXPORTER_OTLP_PROTOCOL=http/protobuf` beside the endpoint. Keep `opentelemetry-distro` and `opentelemetry-instrument` out of CLIs and scripts. | The configurator maps `otlp` with no protocol to gRPC 4317 and the distro forces `grpc`, so an HTTP endpoint on 4318 gets a gRPC client. The uv bootstrap must be redone after every `uv sync`. | See block TEL-PY-04. (a) is a review list: hits belong only in service directories; it skips test files and comment lines. (b) prints nothing; it is file-level, skips Go, C# and Rust sources, and matches env, JSON and dict forms but not `otlp_proto_http`. Red on `app.py` with `os.environ["OTEL_TRACES_EXPORTER"] = "otlp"` and on a `conf.json` with the same key. | MUST |

## Exit, Timeout and Fork

```sh
# TEL-PY-02: (1) a file that builds a TracerProvider and never shuts down or flushes a provider; (2) an OTel file with os._exit and no force_flush. Placement in `finally` is review.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | HAS='TracerProvider\(' LACKS='[Pp]rovider[A-Za-z_]*(\(\))?\.(shutdown|force_flush)\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | HAS='opentelemetry' ALSO='os\._exit\(' LACKS='force_flush\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PY-02, TEL-PY-03: gate, runtime. A non-answering listener: exit within the budget, same code and stdout. BIN is the tool under test, CMD a representative command, TOOL_VAR the tool's own telemetry variable.
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --tool-var "$TOOL_VAR" -- "$BIN" "$CMD"
# TEL-PY-03: the timeout variables in any file that can set an inherited environment; a hit needs a unit word in a trailing comment
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(glob)**/*.sh' ':(glob)**/*.ps1' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*Taskfile*' ':(glob)**/*.toml' ':(glob)**/*.json' ':(glob)**/*.env' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e 'OTEL_(EXPORTER_OTLP_((TRACES|METRICS|LOGS)_)?TIMEOUT|B(SP|LRP)_EXPORT_TIMEOUT)' -- | grep -v -E -e '#.*(^|[^A-Za-z])(ms|milliseconds|seconds?)([^A-Za-z]|$)'
# TEL-PY-06: review list. Files that import OpenTelemetry and fork; read each hit for an SDK built before the fork
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | HAS='opentelemetry' ALSO='os\.fork\(|get_context\(.fork.\)' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' \
  | xargs -0 -r grep -H -n -E -e 'os\.fork\(' -e 'get_context\(.fork.\)' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PY-02 | Build an explicit `TracerProvider` with a span processor in a short-lived process, and call `provider.shutdown()` in `finally`. Any path that ends in `os._exit` (a `multiprocessing` child included) calls `provider.force_flush()` first. | The atexit hook flushes a normal exit and `os._exit` skips it: a forked child lost its span. | See block TEL-PY-02. Both commands print nothing; the call must be on a provider (a file with only `executor.shutdown()` is listed). Hits in server entry points (uvicorn, gunicorn, locust) are out of scope; read each. Gate: the exit-budget run against a non-answering listener. | MUST |
| TEL-PY-03 | Bound a Python exporter in code: `OTLPSpanExporter(timeout=<seconds>)` with a unit comment. Never set `OTEL_EXPORTER_OTLP_TIMEOUT` or its per-signal forms in an environment that other languages or `otel-cli` inherit, and never rely on `OTEL_BSP_EXPORT_TIMEOUT` or `OTEL_BLRP_EXPORT_TIMEOUT`. | Python reads the variable as seconds (`=2000` blocked past 25 s) while Rust and JavaScript read milliseconds, and `otel-cli` also reads seconds. The batch timeouts are stored and never enforced, and `BatchSpanProcessor.shutdown()` takes no timeout. | See block TEL-PY-03; it prints nothing. The unit must be a whole word in the comment: `=2000 # items per batch` in a `.toml` and `"OTEL_EXPORTER_OTLP_TIMEOUT": "2000"` in a `.json` hit, `=2000 # ms` does not. Scope: files that can set an inherited environment; docs, Rust readers and goldens are out. A `Dockerfile` and `.cmd` stay unscanned. | MUST |
| TEL-PY-06 | Initialise the SDK in the process that uses it: a pre-fork server's post-fork worker hook, or `multiprocessing` with the `spawn` context. | 1.45.3 re-creates threads after fork, but the `requests` socket is shared (same client port in parent and child) and the metric reader re-exports the parent's cumulative datapoints. | Review list, see block TEL-PY-06. Files that do not import OpenTelemetry are out of scope. | SHOULD |

## Carrier, Logs and Transport

```sh
# TEL-PY-05: the carrier module is imported in exactly one helper; this prints when two or more files import it
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | xargs -0 -r grep -l -E -e '_envcarrier' -- | awk 'NR > 1 { print "carrier imported again: " $0 }'
# TEL-PY-07: a file that imports from the SDK log module and uses LoggingHandler without the instrumentation handler
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' \
  | HAS='opentelemetry\.sdk\._logs' ALSO='LoggingHandler' LACKS='instrumentation\.logging\.handler' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PY-08: a urllib3 transport outside tests
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.py' ':(exclude,glob)**/test_*.py' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -H -n -E -e '_urllib3|_load_http_transport_factory|_transport=' --
```

The carrier of `TEL-PY-05`:

```python
from opentelemetry.propagators._envcarrier import (
    EnvironmentGetter,
    EnvironmentSetter,
)  # private in 1.45.3
from opentelemetry.trace.propagation.tracecontext import TraceContextTextMapPropagator

prop = TraceContextTextMapPropagator()
parent_ctx = prop.extract(
    os.environ, getter=EnvironmentGetter()
)  # since 1.44.0 the mapping is passed explicitly
env = os.environ.copy()
prop.inject(env, setter=EnvironmentSetter())  # current span -> env["TRACEPARENT"]
subprocess.run(argv, env=env, check=True)
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PY-05 | Extract once at startup with `EnvironmentGetter` over the mapping passed explicitly, and inject into a copy passed as `env=`. Import the private module in exactly one helper module. This is `TEL-CORR-01`, `-03` and `-13` in Python; the snippet above is the shape. | No Python SDK path auto-reads `TRACEPARENT` (probed: a new trace id). Since 1.44.0 the getter no longer snapshots, so it takes the mapping. | See block TEL-PY-05; it prints nothing. A test sets `TRACEPARENT` and asserts the parent span id. | MUST |
| TEL-PY-07 | Treat Python logs as Development (as of 2026-12). Attach `opentelemetry.instrumentation.logging.handler.LoggingHandler` only in application entry points, never in a library, and import nothing else from `opentelemetry.sdk._logs` beyond provider and processor types. | The SDK's own `LoggingHandler` is deprecated and warns. The changelog banner announces breaking changes for logs. | See block TEL-PY-07; it prints nothing. The file-level gate sees a parenthesised multi-line import. The "nothing else" clause is review. | SHOULD |
| TEL-PY-08 | Keep the default `requests` HTTP transport. Never pass a urllib3 transport where `HTTPS_PROXY` matters. | The urllib3 transport sent nothing through a configured proxy (probed). | See block TEL-PY-08; it prints nothing. | SHOULD |

## The Stdlib Emitter

A hand-rolled emitter is a single-span step emitter in a tool that may not depend on the SDK. It is checked per file, not repo-wide. `EMITTER` is the emitter file.

```sh
EMITTER=path/to/emitter.py
# TEL-PY-09: the file exists
test -f "$EMITTER" || echo "no such file: $EMITTER"
# TEL-PY-09: each of these four prints a line (a redirect guard, a timeout from 1 to 5 s, the kill switch, a case fold on the same line)
grep -n -E -e 'HTTPRedirectHandler|redirect_request' -- "$EMITTER"
awk '/^def (prove|test)_/ { s = 1; next } /^(def|class) / { s = 0 } !s' "$EMITTER" | grep -n -E -e 'timeout *= *([1-4](\.[0-9]+)?|5(\.0+)?)([^0-9._]|$)'
grep -n -F -e 'OTEL_SDK_DISABLED' -- "$EMITTER"
grep -n -i -E -e 'OTEL_SDK_DISABLED.*(lower|casefold)|(lower|casefold)\(\).*OTEL_SDK_DISABLED' -- "$EMITTER"
# TEL-PY-09: this prints nothing (a timeout of 0, 5.5, two digits or more, or 6 and up)
awk '/^def (prove|test)_/ { s = 1; next } /^(def|class) / { s = 0 } !s' "$EMITTER" | grep -n -E -e 'timeout *= *(0+(\.0*)?([^0-9._]|$)|[0-9]{2,}|[0-9]_|[6-9]|5\.[0-9]*[1-9])'
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PY-09 | Use a hand-rolled stdlib OTLP/HTTP JSON emitter only for a single-span step emitter in a tool that may not depend on the SDK. Then: hex ids, decimal-string nanosecond fields and lowerCamelCase keys; a no-redirect opener; a timeout above 0 and at most 5 s, never raising; an early return when `OTEL_SDK_DISABLED` is case-insensitive `true` (`.strip().lower() == "true"`); endpoint resolution like the spec (per-signal as is, generic plus `/v1/traces`); strict `TRACEPARENT` parsing with a stale `TRACESTATE` dropped; a test against a local receiver. | `urllib.request` replays `Authorization` on a redirect. An emitter that ignores protocol, timeout, compression and the kill switch fails `TEL-USE-06`. Base64 ids from a protobuf-to-JSON converter are invalid OTLP/JSON. A 45-line emitter met every condition against a contrib Collector 0.166.0. The official alternative is `opentelemetry-exporter-otlp-json-http` (Beta). | See block TEL-PY-09, on the one emitter file. The timeout greps read the file with its self-test functions stripped, so a control such as `timeout=10` inside a `prove_` function does not trip them. A timeout held in a named constant fails the must-print and is a review item. Fixture: hits `0`, `5.5`, `30`, `1_000`; misses `5`, ` = 2`. Runtime: with `OTEL_SDK_DISABLED=TRUE` a local listener receives 0 requests, and a test mentions `traceId`. | MUST |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Training-era imports and split minors.** `opentelemetry.sdk._logs.LoggingHandler`, caret pins, contrib at a different minor than the SDK, 1.45.0 (TEL-PY-01, 07).
2. **Assuming exit flushes.** A `multiprocessing` child with `os._exit`, no `shutdown()` in `finally`, `force_flush(); shutdown()` as "belt and braces" (TEL-PY-02).
3. **`OTEL_EXPORTER_OTLP_TIMEOUT=10000` for "10 s".** That is 10,000 s in Python and `otel-cli`. Also trusting `OTEL_BSP_EXPORT_TIMEOUT` to bound the exit (TEL-PY-03).
4. **Assuming HTTP 4318 in a distro or env configured process.** It is gRPC 4317 unless the protocol is set (TEL-PY-04).
5. **Expecting auto-pickup of `TRACEPARENT`** (TEL-PY-05).
6. **Initialising before a fork** (TEL-PY-06). **A urllib3 transport "for speed"** (TEL-PY-08).
7. **A hand-built emitter with a literal `== "true"` kill switch**, no timeout, or a default opener that follows redirects (TEL-PY-09).
