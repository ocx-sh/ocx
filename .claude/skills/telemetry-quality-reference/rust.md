---
title: Rust OpenTelemetry Rules
summary: The TEL-RS rows for a Rust tool that exports telemetry, owning crate pins and pairing, the exit and panic path, retries and processors, the env carrier, async context, the log bridge filter and endpoint paths
---

# Rust OpenTelemetry Rules

Owns what a Rust tool does when it links `opentelemetry*` crates: pins and pairing, the exit call on every path, retries and the processor, the panic hook, the parent carrier, spawned work, the log bridge and the endpoint URL. The outer deadline, exit identity and panic policy are `TEL-RUN-01`, `-02`, `-06`. The off sources and the env table across languages are `TEL-USE` and `TEL-CFG`. Carrier rules across languages are `TEL-CORR`. Signal choice is `TEL-SIG-01`, `-02`. The Rust quality set's OBS-12 points here: it gates the crates, it no longer bans them.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Pins and Manifests](#pins-and-manifests) · [Exit, Retries and Panics](#exit-retries-and-panics) ·
[Context, Logs and Endpoints](#context-logs-and-endpoints) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Re-check a row on the event or interval in its last column.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| `opentelemetry` family latest 0.33.1; 0.33.0 made the retry modules private | [crates.io](https://crates.io/api/v1/crates/opentelemetry), 2026-10-09 | 01 | each 0.x minor |
| `tracing-opentelemetry` 0.34.0 requires `opentelemetry ^0.33.0` (one minor ahead) | [crates.io dependencies](https://crates.io/api/v1/crates/tracing-opentelemetry/0.34.0/dependencies), 2026-09-23 | 02 | each release of either crate |
| Signal stability: Logs and Metrics Stable, Traces Beta | [README](https://raw.githubusercontent.com/open-telemetry/opentelemetry-rust/main/README.md), read 2026-12-04 | 11 | 6 months |
| OTLP retry on by default since 0.33.0 (3 retries on 429, 502, 503, 504); exporter timeout default 10 s | [CHANGELOG](https://raw.githubusercontent.com/open-telemetry/opentelemetry-rust/main/opentelemetry-otlp/CHANGELOG.md), 2026-09-18 | 04 | each 0.x minor |
| `shutdown_with_timeout` returns `Ok(())` after a failed final export in 0.33.1; fixed in unreleased vNext | [issue 3793](https://github.com/open-telemetry/opentelemetry-rust/issues/3793), 2026-10-22 | 03 | each release |
| `force_flush` has a hardcoded 5 s timeout (`span_processor.rs:693`); the 0.33.1 meter provider ignores the shutdown timeout | source at tag 0.33.1, read 2026-12-04 | 03 | each 0.x minor |
| Async-runtime processors ignore the shutdown timeout (`span_processor_with_async_runtime.rs:139`); issue 3589 closed 2026-07-10 with no linked fix; async periodic reader binds the wrong runtime (issue 3601, open) | source at tag `opentelemetry_sdk-0.33.1`, read 2026-12-04 | 09 | each 0.x minor |
| No Rust SDK or `tracing` layer reads `TRACEPARENT`; PR 3574 open, PR 3839 closed unmerged | [PR 3574](https://github.com/open-telemetry/opentelemetry-rust/pull/3574), 2026-11-24 | 08 | monthly until merged |
| `with_endpoint` is used as given (`exporter/http/mod.rs:762-787`) | source at tag 0.33.1, read 2026-12-04 | 10 | each 0.x minor |
| Measured on 0.33.1: happy path 7 to 11 ms and 3.2 to 3.7 MB; failure path 7 s (batch) to 20 s (simple processor) against a black hole; `Drop`, `process::exit`, an unwinding panic and default SIGINT each delivered 0 spans | measured 2026-12 | 03, 04, 11 | each 0.x minor |
| The 6-line window of the exit lint and the 250 ms margin over the budget | **pinned** house conventions, not measured thresholds | 03 | an adopter overrides once |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canary first. `CHECKS` is the `checks/` directory of this skill. Rust source excludes `tests/` directories.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# canary: any output means a source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Cargo.toml" }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Rust source" }'
```

## Pins and Manifests

```sh
# TEL-RS-01: (1) an SDK-family version that is not exact, inline or table form; (2) features, every manifest. Member `opentelemetry*.workspace = true` lines inherit the root pin and are exempt. Contrib crates (`-instrumentation-*`, `-resource-detectors`) are not in the family; they pin exactly on their own version.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -H -n -E -e '^opentelemetry(_sdk|-(otlp|stdout|appender-tracing|semantic-conventions|http|proto))? *= *("[^=]|\{.*version *= *"[^=])' -e '^\[(workspace\.)?dependencies\.opentelemetry(_sdk|-(otlp|stdout|appender-tracing|semantic-conventions|http|proto))?\]' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -H -n -E -e '^opentelemetry[-_a-z]* *= *\{' -- | grep -v -E -e 'default-features *= *false' -e 'workspace *= *true'
# TEL-RS-02: gate, needs cargo and a lock file: no opentelemetry crate resolves twice
o=$(cargo tree --locked --offline --workspace -d -e normal 2>&1) || { echo "gate did not run: cargo tree failed: $(printf '%s\n' "$o" | head -1)"; exit 2; }; printf '%s\n' "$o" | grep -E -e '^(tracing-)?opentelemetry[-_a-z]* v'
# TEL-RS-02: portable proxy, a crate name listed twice in one lock file
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.lock' \
  | xargs -0 -r awk 'FNR == 1 { split("", seen) } /^name = "(tracing-)?opentelemetry[-_a-z]*"/ { if (seen[$0]++) print FILENAME ": " $0 }'
# TEL-RS-09: the async-runtime features, only on an opentelemetry dependency (a table header or an inline entry); other crates' `rt-tokio` (AWS SDK) is not a hit
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r awk '/^\[/ { t = o = ($0 ~ /^\[(workspace\.)?dependencies\.opentelemetry/) } !t && /^[A-Za-z0-9_-]+ *=/ { o = ($0 ~ /^opentelemetry/) } o && /rt-tokio|async_runtime/ { print FILENAME ":" FNR ": " $0 }'
# TEL-RS-11: review list. An opentelemetry line with no comment line directly above its run. Each listed manifest: does it belong to a short-lived CLI? Services are out of scope. For a CLI, the comment must give the reason.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r awk 'FNR == 1 { c = 0 } /^opentelemetry.*workspace *= *true/ { next } /^[[:space:]]*#/ { c = 1; next } /^opentelemetry/ { if (!c) print FILENAME ":" FNR; next } { c = 0 }'
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-RS-01 | Pin the SDK family (`opentelemetry`, `opentelemetry_sdk`, `opentelemetry-otlp`, `-stdout`, `-appender-tracing`, `-semantic-conventions`, `-http`, `-proto`) with `=X.Y.Z`, the same X.Y.Z for all (`=0.33.1` as of 2026-12). Pin contrib crates (`-instrumentation-*`, `-resource-detectors`) exactly too, on their own version. Use `default-features = false` and named features. Enforce it with a manifest test and re-run the black-hole exit test on every bump. | 0.x minors break the API (0.33.0 made the retry modules private). The `opentelemetry-otlp` defaults add `metrics`, `internal-logs` and a blocking client. | See block TEL-RS-01; both commands print nothing. Known gap: a partial pin `"= 0.33"` passes (1). Read the manifests once for one shared X.Y.Z across the family; contrib lines are not listed. Red on `"0.33"`, `^0.33.1`, an inline table with `version = "0.33.1"` after `features`, and a `[dependencies.opentelemetry-stdout]` table. | MUST |
| TEL-RS-02 | Pin `tracing-opentelemetry` to the release whose `opentelemetry` requirement matches the pinned minor (0.34.0 for 0.33.x, 0.33.0 for 0.32.x, as of 2026-12). | A mismatch compiles, links two `Context` types, and spans never export. | See block TEL-RS-02. The cargo form is the gate; the lock-file proxy needs no toolchain. Both print nothing. | MUST |
| TEL-RS-09 | Use the default thread-based batch processors and `PeriodicReader`. Never enable `rt-tokio` or an `experimental_*async_runtime` feature, and never add `#[tokio::main]` only because OTLP is used. | The async-runtime processors ignore the shutdown timeout, so a hung export holds the exit. The default `reqwest-blocking-client` ran with no runtime. | See block TEL-RS-09; it prints nothing. A multi-line inline table of another crate that follows an `opentelemetry` entry is not tracked (UNVERIFIED (2026-12-04)). | SHOULD |
| TEL-RS-11 | Gate the dependency, do not ban it: a new `opentelemetry*` line in a short-lived CLI manifest needs a one-line reason in a comment above it, `TEL-RS-01`'s pin test and a black-hole exit-budget test. A usage ping uses the single-export pattern (one `LogExporter::export`, its own HTTP client, retries off, one outer deadline) and never a `BatchSpanProcessor`. | The happy path costs 7 to 11 ms and 3.2 to 3.7 MB; the unbounded failure path costs 7 to 20 s. The single-export pattern stays under its 500 ms cap by construction. | Review list, see block TEL-RS-11: keep only manifests of a short-lived CLI; each kept line needs a reason comment, and a comment that gives no reason fails on reading. | SHOULD |

## Exit, Retries and Panics

```sh
# TEL-RS-03: lint aids, each prints nothing. (1) force_flush outside a trailing #[cfg(test)] module (test code first in a file needs a read); (2) in files that build a provider, a process::exit with no shutdown_with_timeout in the 6 lines before it, in the same function; (3) a file that calls a bare .shutdown() on a provider, processor or exporter and never calls shutdown_with_timeout; (4) a tree that builds an SDK provider and calls shutdown_with_timeout in no file. A `fn force_flush` that delegates (a processor wrapper) is skipped by (1).
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r awk 'FNR == 1 { t = 0; d = -9 } /^#\[cfg\(test\)\]/ { t = 1 } /fn force_flush[ (<]/ { d = FNR } !t && /\.force_flush\(\)/ && FNR - d > 2 { print FILENAME ":" FNR }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | HAS='opentelemetry_sdk' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' \
  | xargs -0 -r awk 'FNR == 1 { s = 0 } /^[[:space:]]*(pub(\([a-z]+\))? )?(async )?fn / { s = 0 } /shutdown_with_timeout/ { s = FNR } /process::exit\(/ { if (!(s && FNR - s <= 6)) print FILENAME ":" FNR }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | HAS='(provider|processor|spans|logs|meter_provider|exporter)[a-z_]*\.shutdown\(\)' LACKS='\.shutdown_with_timeout\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r awk '/Sdk(Tracer|Logger|Meter)Provider::builder/ { b[FILENAME] = 1 } /shutdown_with_timeout/ { s = 1 } END { if (!s) for (f in b) print f ": provider built, no shutdown_with_timeout in any file" }'
# TEL-RS-03: gate, runtime. A non-answering listener: exit within the budget, same code and stdout. Run once per exit path. BIN is the tool under test, CMD a representative command, TOOL_VAR the tool's own telemetry variable.
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --tool-var "$TOOL_VAR" -- "$BIN" "$CMD"
# TEL-RS-04: (1) the simple processor outside a trailing #[cfg(test)] module; (2) and (3) only in crates whose manifest pins opentelemetry-otlp >= 0.33 (RetryPolicy does not exist before; an older pin is a TEL-RS-01 bump finding): a file that builds an exporter and lacks (2) the retry policy, (3) a timeout
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r awk 'FNR == 1 { t = 0 } /^#\[cfg\(test\)\]/ { t = 1 } !t && /with_simple_exporter|SimpleSpanProcessor/ { print FILENAME ":" FNR }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -l -E -e '^opentelemetry-otlp *=.*"[=^~]?0\.(3[3-9]|[4-9][0-9])' -- | while read -r m; do
  d=$(dirname "$m"); p=":(glob)$d/**/*.rs"; [ "$d" = . ] && p=':(glob)**/*.rs'
  for L in '\.with_retry_policy\(RetryPolicy::disabled\(\)\)' '\.with_timeout\('; do
    git ls-files -z --cached --others --exclude-standard -- "$p" ':(exclude,glob)**/tests/**' \
      | HAS='with_http\(\)|with_tonic\(\)' LACKS="$L" xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
  done
done
# TEL-RS-12: an exporter build that panics on a bad value: .build().unwrap() or .expect( on the same or the next line
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(exclude,glob)**/tests/**' ':(exclude,glob)**/tests.rs' \
  | xargs -0 -r awk 'FNR == 1 { t = 0; w = b = -99 } /^#\[cfg\(test\)\]/ { t = 1 } t { next } /(Span|Log|Metric)Exporter::builder\(\)/ { w = FNR } FNR - w <= 8 && /\.build\(\)/ { b = FNR; if (/\.build\(\)\.(unwrap|expect)\(/) print FILENAME ":" FNR; next } FNR - b == 1 && FNR - w <= 9 && /^[[:space:]]*\.(unwrap|expect)\(/ { print FILENAME ":" FNR }'
# TEL-RS-05: review list. (1) abort profiles, only in a tree that lists an opentelemetry crate; (2) files holding a panic hook and a flush or export call (read the hook closure)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -q -E -e '^opentelemetry' -- && git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -H -n -E -e '^[[:space:]]*panic *= *"abort"' --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | HAS='panic::set_hook' ALSO='shutdown_with_timeout|force_flush|\.export\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-RS-03 | On every exit path the program owns (normal return, error return, before each `std::process::exit`, in the signal handler), call `shutdown_with_timeout(d)` on each provider, traces before logs, with `d` taken from one total budget. The whole sequence runs inside the outer deadline of `TEL-RUN-01`: `d` is a request to the SDK, never the bound. Never call `force_flush()` on the exit path, never rely on `Drop` or a global shutdown, and never read `Ok(())` as delivered. | Measured: `Drop`, `process::exit`, an unwinding panic and default SIGINT delivered 0 spans. `force_flush` has a hardcoded 5 s timeout. Budgets add across providers. The 0.33.1 meter provider ignores `d`, and 0.33.1 returns `Ok(())` after a failed final export. | See block TEL-RS-03. The gate is a test against a non-answering listener that asserts exit within budget plus 250 ms, once per exit path; the lint aids print nothing (a `force_flush` inside a trailing `#[cfg(test)]` module is skipped). Lint (4) is crate-wide, so it cannot say which exit path lacks the call; the runtime gate does. Lint (2) sees only a `process::exit` in the same file as the SDK; an exit through a before-exit hook registry is covered by lint (3) plus the runtime gate. `gate did not run` from the cargo form of `TEL-RS-02` means fall back to the lock-file proxy. A fixture with an exit in a second function is listed; an exit right after the shutdown is not. | MUST |
| TEL-RS-04 | Set `.with_retry_policy(RetryPolicy::disabled())` and `.with_timeout(budget)` on a CLI's OTLP exporter in code. Never use `SimpleSpanProcessor` or `with_simple_exporter` over the network. | Retries are on by default since `opentelemetry-otlp` 0.33.0 (3 retries). The default exporter timeout is 10 s. The simple processor exports per span end: 2 spans took 20 s measured. | See block TEL-RS-04. Each command prints nothing. Commands (2) and (3) see only crates pinning `opentelemetry-otlp` 0.33 or later; an older pin is a `TEL-RS-01` bump finding, not a finding here. | MUST |
| TEL-RS-05 | A panic hook never opens a connection and never calls `shutdown_with_timeout`, `force_flush` or an exporter, so a binary built with `panic = "abort"` sends nothing on panic. An unwinding binary catches the panic at the top of `main` (`catch_unwind`, or a task's `JoinError`), runs the normal exit path's bounded flush (`TEL-RS-03`, inside the `TEL-RUN-01` deadline) with allow-listed fields only (`TEL-PRIV-07`), then resumes the unwind or exits. | A hook that calls `shutdown_with_timeout` delivered in both modes in a probe, and an uncaught unwinding panic delivered 0. A hook doing network I/O can deadlock when the exporter thread itself panicked (`TEL-RUN-06`, `TEL-PRIV-12`). Loss under abort is accepted. | Review list, see block TEL-RS-05. A reviewer reads the hook closure in each file of the second command and finds no flush, export or socket call. Gate: the abort check of `TEL-RUN-06`. | MUST |
| TEL-RS-12 | Build the exporter without `unwrap()` or `expect(`. Propagate with `?` or fall back to a no-op provider, so a bad endpoint or TLS value never panics the host tool. This is `TEL-CFG-09` in Rust. | `SpanExporter::builder()...build().unwrap()` turns a bad `OTEL_*` value into a panic and a changed exit code. | See block TEL-RS-12; it prints nothing. It sees `.build()` within 8 lines of the builder call and an `unwrap` or `expect` on the same or next line; a longer chain is not seen. | MUST |

## Context, Logs and Endpoints

```sh
# TEL-RS-06: locator, approximate. Spawn sites with no instrument call on the line, only under a crate directory whose manifest lists the bridge, minus every nested manifest directory and the test modules `tests.rs`, `*_test.rs`, `*_tests.rs`. A manifest directory with a space breaks the `for o` loop.
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' \
  | xargs -0 -r grep -l -E -e '^tracing-opentelemetry' -- | xargs -r grep -l -E -e '^\[package\]' -- | while read -r m; do
  d=$(dirname "$m"); set -- ":(glob)$d/**/*.rs"; [ "$d" = . ] && set -- ':(glob)**/*.rs'
  for o in $(git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' | xargs -0 -n1 dirname); do
    case $d in .) [ "$o" != . ] && set -- "$@" ":(exclude,glob)$o/**" ;; *) case $o in "$d"/*) set -- "$@" ":(exclude,glob)$o/**" ;; esac ;; esac
  done
  git ls-files -z --cached --others --exclude-standard -- "$@" ':(exclude,glob)**/tests/**' ':(exclude,glob)**/tests.rs' ':(exclude,glob)**/*_test.rs' ':(exclude,glob)**/*_tests.rs' \
    | xargs -0 -r grep -H -n -E -e '(tokio::spawn|spawn_blocking|thread::spawn)\(' -- | grep -v -E -e 'instrument|in_current_span|in_scope'
done
# TEL-RS-07: the seven targets must each appear in the file that builds the bridge
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | xargs -0 -r awk 'function chk(  i, n, a) { if (!b) return; n = split("hyper hyper_util reqwest h2 tonic tower opentelemetry", a, " "); for (i = 1; i <= n; i++) if (!(a[i] in s)) print f " missing " a[i] } FNR == 1 { chk(); b = 0; split("", s); f = FILENAME } /OpenTelemetryTracingBridge/ { b = 1 } { m = split("hyper hyper_util reqwest h2 tonic tower opentelemetry", t, " "); for (i = 1; i <= m; i++) if (index($0, "\"" t[i] "\"")) s[t[i]] = 1 } END { chk() }'
# TEL-RS-10: review list, every endpoint call site in a file that names the OTLP crate (object-store builders also have with_endpoint)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' \
  | HAS='opentelemetry_otlp|opentelemetry-otlp' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' \
  | xargs -0 -r grep -H -n -E -e '\.with_endpoint\(' --
```

The carrier of `TEL-RS-08`, the whole of it. `from_process` keeps env names as they are and only the lookup key is upper-cased, so an inherited lower-case `traceparent` is never read (`TEL-CORR-04`):

```rust
pub struct EnvCarrier(pub HashMap<String, String>);
impl EnvCarrier {
    pub fn from_process() -> Self { Self(std::env::vars().collect()) }
}
impl Extractor for EnvCarrier {
    fn get(&self, key: &str) -> Option<&str> { self.0.get(&key.to_ascii_uppercase()).map(String::as_str) }
    fn keys(&self) -> Vec<&str> { self.0.keys().map(String::as_str).collect() }
}
impl Injector for EnvCarrier {
    fn set(&mut self, key: &str, value: String) { self.0.insert(key.to_ascii_uppercase(), value); }
}
// extract once at startup
let parent = TraceContextPropagator::new().extract(&EnvCarrier::from_process());
let root = tracing::info_span!("cli.run");
let _ = root.set_parent(parent);                 // before root.enter() and before any child span
// inject per child; the env_remove calls drop an inherited lower-case spelling (TEL-CORR-04)
let mut c = EnvCarrier(HashMap::new());
TraceContextPropagator::new().inject_context(&tracing::Span::current().context(), &mut c);
Command::new(exe).env_remove("traceparent").env_remove("tracestate").env_remove("baggage").envs(c.0.iter()).status()?;
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-RS-06 | Carry the span into every `tokio::spawn`, `spawn_blocking` and `std::thread::spawn` started inside one: `.instrument(Span::current())`, `.in_current_span()`, or `span.in_scope(..)` inside the closure. | All three were measured to orphan the child span into a new trace. | Gate: an in-memory exporter test asserts the child's parent for each of the three kinds. Block TEL-RS-06 joins on the crates whose manifest lists `tracing-opentelemetry` (elsewhere spans are not exported) and prints nothing on a repo with none; a workspace-root manifest without `[package]` is skipped, while a member that inherits the dependency with `workspace = true` still matches. It is a locator: a multi-line `.instrument` after the closing brace is a false positive, `rt.spawn` and `JoinSet::spawn` are not seen. | MUST |
| TEL-RS-07 | Give the `opentelemetry-appender-tracing` layer a filter that drops the targets `hyper`, `hyper_util`, `reqwest`, `h2`, `tonic`, `tower` and `opentelemetry`. | Unfiltered, the bridge exported the HTTP stack's own events, the export path's included, as log records that carried the endpoint host. | See block TEL-RS-07; it prints nothing (each of the seven must sit in the bridge's file, as a constant or inline; a file naming only `"hyper"` reports 6 missing). An idle-run test counts only application records. | MUST |
| TEL-RS-08 | Read the parent with an env-snapshot `Extractor` and `TraceContextPropagator`, and call `set_parent` on the root span before it is entered. Inject children only through `Command::envs`. This is `TEL-CORR-01`, `-03` and `-13` in Rust; the snippet above is the shape. | No Rust SDK or `tracing` layer reads the carrier as of 0.33.1; the snippet was verified end to end through four binaries. If the `Cow` change of the closed PR 3839 lands, `Extractor::get` changes signature. | A test sets `TRACEPARENT=00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01` and asserts the exported root `parentSpanId` is `b7ad6b7169203331`. | MUST |
| TEL-RS-10 | Pass the full signal URL (`.../v1/traces`, `.../v1/logs`) to `with_endpoint`. Only the generic `OTEL_EXPORTER_OTLP_ENDPOINT` env value gets the path appended. | `with_endpoint` is used as given; an agent expects the append and the exporter posts to `/`. | Review list, see block TEL-RS-10 (only files naming the OTLP crate): each argument ends in `/v1/<signal>` or comes from one function that appends it (a variable argument prints the same either way). Gate: a test asserts the exporter posts to `/v1/<signal>` on a local listener. | SHOULD |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Training-era shapes that still compile.** `new_pipeline().tracing().install_batch(runtime::Tokio)`, `global::shutdown_tracer_provider()`, caret pins, `tracing-opentelemetry` at the same minor as `opentelemetry`. After a compile error the model downgrades instead of pairing (TEL-RS-01, 02).
2. **Assuming the runtime flushes on exit.** `Drop`, `process::exit`, `force_flush()` as "belt and braces", `Ok(())` read as delivered (TEL-RS-03).
3. **A panic hook that flushes.** It looks like the only way to get a crash span and it can deadlock (TEL-RS-05).
4. **Default retries and the simple processor kept** because pre-0.33 Rust had no retry (TEL-RS-04). **`rt-tokio` added** for "async export" (TEL-RS-09).
5. **Expecting auto-pickup of `TRACEPARENT`** and **expecting `with_endpoint` to append `/v1/traces`** (TEL-RS-08, 10).
6. **Spawned work with no span** and **an unfiltered log bridge** (TEL-RS-06, 07).
7. **Banning or adding the crates by reflex** instead of gating them (TEL-RS-11).
