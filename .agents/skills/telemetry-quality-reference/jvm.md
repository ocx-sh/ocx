---
title: Telemetry on the JVM, Java and Kotlin
summary: The TEL-JAVA and TEL-KT rows, owning BOM and artifact pins, SDK versus agent, the shutdown path, the context carrier, thread hand-off, the Java precedence hooks and the Kotlin context elements
---

# Telemetry on the JVM, Java and Kotlin

Owns what is specific to the OpenTelemetry Java SDK, the Java agent and Kotlin on the JVM: artifact and version pins, the exit sequence, the extract and inject code, context across threads and coroutines. No Java or Kotlin code existed in the surveyed codebases when this was written, so every row binds new code. Cross-language rules stay with their owners: the exit deadline (TEL-RUN-01), the kill switch and the `none` exporter (TEL-CFG-04, -05), precedence (TEL-CFG-07), the experimental config-file name (TEL-CFG-08), carrier and trust (TEL-CORR), consent (TEL-USE). `System.exit` stays out of libraries (JAVA-ERR-07). Every TEL-JAVA row applies to JVM Kotlin; the TEL-KT rows are the additions.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) · [Java](#java) · [Kotlin](#kotlin) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Behaviour marked "measured" was run on the versions named, 2026-12 (JDK 21.0.13, kotlinx-coroutines 1.10.2); Windows and macOS were not measured.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| `opentelemetry-bom` 1.68.0 (2026-11-06); javaagent and instrumentation BOM 2.34.0 (2026-11-19) | [Maven metadata](https://repo1.maven.org/maven2/io/opentelemetry/opentelemetry-sdk/maven-metadata.xml), 2026-11-19 | JAVA-01 | each release |
| Defaults: SDK protocol gRPC, agent `http/protobuf`; timeout in milliseconds, default 10000; BSP queue 2048, batch 512, delay 5000 ms; builder exporter timeout 30 s | [Java configuration](https://opentelemetry.io/docs/languages/java/configuration/) and [BatchSpanProcessorBuilder v1.68.0](https://raw.githubusercontent.com/open-telemetry/opentelemetry-java/v1.68.0/sdk/trace/src/main/java/io/opentelemetry/sdk/trace/export/BatchSpanProcessorBuilder.java), read 2026-12-04 | JAVA-03 | each release |
| The autoconfigure shutdown hook is on by default and runs `close()`, which is `shutdown().join(10, SECONDS)` with the result discarded | [builder v1.68.0](https://github.com/open-telemetry/opentelemetry-java/blob/v1.68.0/sdk-extensions/autoconfigure/src/main/java/io/opentelemetry/sdk/autoconfigure/AutoConfiguredOpenTelemetrySdkBuilder.java), 2026-11-06 | JAVA-03 | each release |
| Code reads `otel.config.file`; the docs still print `otel.experimental.config.file`; `file_format` 1.2 expected at 1.68.0 | same builder and the configuration docs, read 2026-12-04 | (TEL-CFG-08) | each release |
| Removed or frozen artifacts: Zipkin exporter deleted in 1.65.0; Jaeger exporter 1.34.1 (2024-01); extension-annotations 1.18.0 (2022-09); `io.opentelemetry:opentelemetry-semconv` 1.30.1-alpha (2023-09) | [CHANGELOG](https://raw.githubusercontent.com/open-telemetry/opentelemetry-java/main/CHANGELOG.md), read 2026-12-04 | JAVA-01 | 6 months |
| Semconv lives at `io.opentelemetry.semconv:opentelemetry-semconv` 1.45.0 (`ServiceAttributes`) | Maven Central, read 2026-12-04 | JAVA-01 | 6 months |
| `opentelemetry-extension-kotlin` 1.68.0 carries Kotlin metadata 2.4.0 | [Maven metadata](https://repo1.maven.org/maven2/io/opentelemetry/opentelemetry-extension-kotlin/maven-metadata.xml), 2026-11-06 | KT-02 | each release |
| KMP `opentelemetry-kotlin` 0.11.0, pre-1.0; Tier 1 JVM and Android | [releases](https://github.com/open-telemetry/opentelemetry-kotlin/releases), 2026-11-27 | KT-03 | 3 months |
| Kotlin status on opentelemetry.io: all signals Development for the KMP project | [Kotlin page](https://opentelemetry.io/docs/languages/kotlin/), read 2026-12-04 | KT-03 | 6 months |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canary first. Every block below feeds its search from git-fed lists: Java and Kotlin source (tests excluded where the row says so) and the build files (`pom.xml`, `build.gradle*`, `*.toml`, `*.kts`). `$CHECKS` is `.claude/skills/telemetry-quality-reference/checks`; `file_gate.awk` prints the files that have `HAS` (and `ALSO`) and lack `LACKS`. Besides the portable options, a few blocks use `-A` and `-B` (context lines) and `-h`; these work on GNU, BSD and busybox grep and are accepted as a documented extension.

```sh
# canary: any output means the source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no Java or Kotlin source listed" }'
```

## Java

`OTEL_SDK_DISABLED` accepts only `true` or `TRUE` in Java (`1` and `yes` still export). A tool on `OTEL_TRACES_EXPORTER=none` honours it: the operator wins, and TEL-JAVA-07 keeps the all-zero trace id out of output.

```sh
# TEL-JAVA-01: removed or renamed artifacts print nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pom.xml' ':(glob)**/build.gradle*' ':(glob)**/*.toml' \
  | xargs -0 -r grep -s -H -n -E 'opentelemetry-exporter-(jaeger|zipkin)|opentelemetry-extension-annotations|io\.opentelemetry:opentelemetry-semconv' --
# TEL-JAVA-01: the old semconv coordinate in a pom prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pom.xml' \
  | xargs -0 -r grep -s -B2 '<artifactId>opentelemetry-semconv</artifactId>' -- | grep -F '<groupId>io.opentelemetry</groupId>'
# TEL-JAVA-01: alpha artifacts: each hit shows a literal -alpha version or the alpha BOM, and a comment (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/pom.xml' ':(glob)**/build.gradle*' ':(glob)**/*.toml' \
  | xargs -0 -r grep -s -H -n -B1 -E 'opentelemetry-(api-incubator|sdk-extension-declarative-config)' --
# TEL-JAVA-02: the agent attached (review list: only service run files)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob)**/*_test.go' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -s -H -n -E -e '-javaagent:[^ ]*opentelemetry-javaagent' -e 'JAVA_TOOL_OPTIONS.*javaagent' --
# TEL-JAVA-03: Runtime.halt prints nothing (comments dropped; a hit counts only in a process that builds an OTel SDK, so AND it with an `opentelemetry` match in the file or module)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' ':(exclude,glob)**/test/**' \
  | xargs -0 -r grep -s -H -n -E '(Runtime\.getRuntime\(\)|Runtime)\.halt\(' -- | grep -v -E ':[0-9]+:[[:space:]]*(//|\*|/\*)'
# TEL-JAVA-03: a disabled hook with no close or shutdown in the file prints the file
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' \
  | HAS='disableShutdownHook' LACKS='\.(close|shutdown)\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-JAVA-03: more than one addShutdownHook in a file is a review item
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' \
  | xargs -0 -r grep -s -H -c 'addShutdownHook' -- | grep -v -E ':(0|1)$'
# TEL-JAVA-04: extract sites, startup only (review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' \
  | xargs -0 -r grep -s -H -n 'EnvironmentGetter' --
# TEL-JAVA-04: an EnvironmentSetter in a file that never touches ProcessBuilder.environment() prints the file
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' \
  | HAS='EnvironmentSetter' LACKS='\.environment\(\)' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-JAVA-05: a raw thread or executor hand-off with no wrap on the line (approximate: a wrap on the next line is a false positive; a same-line shutdown hook is dropped, a hook split over lines still prints: ignore it, a hook thread carries no span context)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(exclude,glob)**/test/**' ':(exclude,glob)**/src/test*/**' \
  | xargs -0 -r grep -s -H -n -E 'newVirtualThreadPerTaskExecutor|Thread\.ofVirtual|new Thread\(|newFixedThreadPool|newCachedThreadPool|CompletableFuture\.(supply|run)Async' -- \
  | grep -v -E 'taskWrapping|\.wrap\(|addShutdownHook|shutdownHook'
# TEL-JAVA-07: a file that reads a trace id and never calls isValid() prints the file (test sources excluded)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.java' ':(glob)**/*.kt' ':(exclude,glob)**/test/**' ':(exclude,glob)**/src/test*/**' \
  | HAS='getTraceId\(\)' LACKS='isValid\(\)' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-JAVA-01 | Import `io.opentelemetry:opentelemetry-bom` (1.68.0 as of 2026-12) and, for appenders and bridges, `opentelemetry-instrumentation-bom-alpha` (2.34.0-alpha). Pin every `-alpha` artifact the BOM does not manage (`opentelemetry-api-incubator`, `opentelemetry-sdk-extension-declarative-config`) at the matching alpha version, with a reason comment. Reference none of `opentelemetry-exporter-jaeger`, `opentelemetry-exporter-zipkin`, `opentelemetry-extension-annotations` or the coordinate `io.opentelemetry:opentelemetry-semconv`. | The Zipkin exporter was deleted in 1.65.0; the Jaeger exporter stopped at 1.34.1 (2024-01), extension-annotations at 1.18.0 (2022-09) and the old semconv coordinate at 1.30.1-alpha (2023-09). Semconv now lives at `io.opentelemetry.semconv:opentelemetry-semconv` with `ServiceAttributes`. The carrier is alpha and outside the BOM (TEL-CORR-13). | See block TEL-JAVA-01: the first two print nothing, the third shows a literal `-alpha` version or the alpha BOM and a comment at each hit (review). | MUST |
| TEL-JAVA-02 | Initialise the SDK of a CLI, build step or batch job in code (`AutoConfiguredOpenTelemetrySdk.initialize()` once in `main`). Never attach `opentelemetry-javaagent` to it. Never run the agent and an in-code SDK in one process. | Best-of-8 start was about 3.4 s with the agent, 0.57 s with autoconfigure and 50 ms plain, on a heavily loaded host (read the ratios). `OTEL_SDK_DISABLED=true` kept the agent's cost; only `OTEL_JAVAAGENT_ENABLED=false` removed it. Agent plus in-code SDK delivered 0 spans on `System.exit` (cause not investigated). | See block TEL-JAVA-02: review list that may hit only service run files. | SHOULD |
| TEL-JAVA-03 | End a process that emitted telemetry by returning from `main`, or by `System.exit`, after `sdk.shutdown().join(ms, TimeUnit.MILLISECONDS)` with `ms` from the TEL-RUN-01 deadline and an exporter timeout set in milliseconds. Never `Runtime.halt`. Keep the autoconfigure shutdown hook unless exactly one application hook replaces it (`disableShutdownHook()`); that hook ends open spans, then closes the SDK. | `Runtime.halt` delivered 0 of 50; `disableShutdownHook()` without a close delivered 0 of 50; a span ended in a second hook was lost in 8 of 8 runs because JVM hooks run concurrently. `close()` is `shutdown().join(10 s)` and discards the result, so it is neither the budget nor a delivery signal. A dead collector held exit 27.3 s at defaults (loaded host, cause unexplained). | See block TEL-JAVA-03: each of the three prints nothing, but a `Runtime.halt` hit is a violation only in a process that built an OTel SDK (AND with an `opentelemetry` match in the file or module); a file with more than one hook is a review item. | MUST |
| TEL-JAVA-04 | Extract once at startup from `System.getenv()` with `EnvironmentGetter` through `sdk.getPropagators()`. Inject per child only into `ProcessBuilder.environment()` with `EnvironmentSetter` (snippet below). Implements TEL-CORR-01, -03, -13. | Neither the SDK nor the agent reads `TRACEPARENT` (the agent's trace id differed from the env value). Extract plus inject joined one trace; no extract split it; an outer `-00` exported 0 spans under the default `parentbased_always_on`; lowercase `traceparent` and garbage were ignored (measured 2026-12). `System.getenv()` is immutable, so the builder's map is the supported copy. | See block TEL-JAVA-04: the first lists startup sites only (review list), the second prints nothing. The TEL-CORR-12 stub-child test passes. | MUST |
| TEL-JAVA-05 | Hand work to another thread only through `Context.current().wrap(...)` or `Context.taskWrapping(executor)`, virtual threads and `newVirtualThreadPerTaskExecutor()` included. | A raw platform thread, a raw virtual thread, and raw virtual and fixed-pool executors each started a new trace; the wrapped forms kept it (measured 2026-12, JDK 21.0.13). | See block TEL-JAVA-05: prints nothing in modules that depend on `opentelemetry-api`. Gate: an in-memory exporter test asserts the parent. | MUST |
| TEL-JAVA-06 | Name the hook behind each code-set value on a Java tool's precedence page (TEL-CFG-07): `addPropertiesSupplier` (env and system properties beat it), `addPropertiesCustomizer` or `addResourceCustomizer` (they beat env), or a manual `OpenTelemetrySdk.builder()` (reads no env). Never write "env overrides code", or the reverse, for Java without naming the hook. | Measured on 1.68.0: env beat the supplier, both customizers beat env, `-D` beat env, and the manual builder never reads `ConfigProperties`. This refines the one-line Java exception of TEL-CFG-07. | Reading heuristic on the precedence page. A test sets env and the code value and asserts the documented winner. | SHOULD |
| TEL-JAVA-07 | Never log, stamp or export a trace id from `getSpanContext().getTraceId()` without `isValid()`. | With `OTEL_TRACES_EXPORTER=none` (an off source, TEL-CFG-05) SDK 1.68.0 returns all-zero ids: every `getTraceId()` read `00000000000000000000000000000000` (measured 2026-12). An all-zero id is invalid W3C ([W3C](https://www.w3.org/TR/trace-context-2/)). | See block TEL-JAVA-07: prints nothing (file level: the file calls `isValid()` somewhere; that every read is guarded is review). A run with `OTEL_TRACES_EXPORTER=none` prints no 32-zero id. | SHOULD |

### Java carrier snippet (TEL-JAVA-04)

```java
TextMapPropagator prop = sdk.getPropagators().getTextMapPropagator();   // honours OTEL_PROPAGATORS under autoconfigure
Context parent = prop.extract(Context.root(), System.getenv(), EnvironmentGetter.getInstance());
Span s = tracer.spanBuilder("run").setParent(parent).startSpan();
try (Scope sc = s.makeCurrent()) {
  ProcessBuilder pb = new ProcessBuilder(cmd);
  prop.inject(Context.current(), pb.environment(), EnvironmentSetter.getInstance()); // this builder's copy
  pb.inheritIO().start().waitFor();
} finally { s.end(); }
```

## Kotlin

```sh
# TEL-KT-01: a launch, async or withContext on a dispatcher with no context element prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.kt' \
  | xargs -0 -r grep -s -H -n -E '(launch|async|withContext)\(.*Dispatchers\.' -- | grep -v 'asContextElement'
# TEL-KT-02: a Kotlin plugin or dependency below 2.4 in a repo that names opentelemetry-extension-kotlin (repo-wide guard; per-module is review)
git grep -q -F opentelemetry-extension-kotlin && git ls-files -z --cached --others --exclude-standard -- ':(glob)**/build.gradle.kts' ':(glob)**/libs.versions.toml' ':(glob)**/pom.xml' \
  | xargs -0 -r grep -s -H -n -E 'kotlin[^ ]*\)? +version +"(1\.[0-9]+|2\.[0-3])\.[0-9]+|^[[:space:]]*kotlin[-_a-z]* *= *"(1\.[0-9]+|2\.[0-3])\.[0-9]+|org\.jetbrains\.kotlin[^ ]*:(1\.[0-9]+|2\.[0-3])\.[0-9]+' --
# TEL-KT-03: the KMP project (review list: each hit has an exact version and a comment)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.kts' ':(glob)**/*.toml' \
  | xargs -0 -r grep -s -H -n -E 'io\.opentelemetry\.kotlin' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-KT-01 | Add `Context.current().asContextElement()` (`opentelemetry-extension-kotlin`) to every `launch`, `async` and `withContext` that switches dispatcher. Never hold a `Scope` from `makeCurrent()` across a suspension point. | `launch(Dispatchers.Default)` and `withContext(Dispatchers.IO)` each started a new trace; with the element both kept it, also across `delay` (measured 2026-12, kotlinx-coroutines 1.10.2). | See block TEL-KT-01: prints nothing. It sees `launch(CoroutineName("x") + Dispatchers.IO)`; a dispatcher held in a variable is not seen. Gate: an in-memory exporter test asserts the parent. | MUST |
| TEL-KT-02 | Build with Kotlin 2.4 or newer when depending on `opentelemetry-extension-kotlin` 1.68.0. Never downgrade the extension to suit an older compiler. | The 1.68.0 jar carries Kotlin metadata 2.4.0 and pulls `kotlin-stdlib` 2.4.21. kotlinc 2.2.20 failed ("incompatible version of Kotlin", then `unresolved reference 'asContextElement'`); 2.5.0 compiled (observed once, not re-checked). | See block TEL-KT-02: no hit in a build that uses the extension (the block runs only when the repo names the extension; per-module is review). A `pom.xml` `<kotlin.version>` property is not seen: review. | SHOULD |
| TEL-KT-03 | Use the Java SDK in a JVM-only Kotlin tool or service. Adopt the KMP project `opentelemetry-kotlin` (0.11.0, pre-1.0, as of 2026-12) only for a non-JVM target, pinned exactly with an upgrade budget, and in production only on its Tier 1 targets (JVM, Android). | Each 0.x release broke the API (0.11.0 removed `ContextFactory`, renamed `Baggage.set()` to `put()` and dropped `core`). The README's Tier 2 targets (iOS, JS, Linux) read "Compiles". The opentelemetry.io Kotlin page marks all signals Development. Its exit behaviour is UNVERIFIED (2026-12-04). | See block TEL-KT-03: review list. | SHOULD |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Training-era artifacts**: `opentelemetry-exporter-jaeger` or `-zipkin`, `io.opentelemetry:opentelemetry-semconv` with `ResourceAttributes`, `@WithSpan` from `extension.annotations`, `otel.experimental.config.file` (the docs still print it), the KMP project sold as "the Kotlin SDK" (TEL-JAVA-01, TEL-KT-03, TEL-CFG-08). The model "fixes" a compile error by downgrading (TEL-KT-02).
2. **`Runtime.halt`, `disableShutdownHook()` with no close, a span ended in a second shutdown hook** (TEL-JAVA-03). Each runs clean on the happy path and loses data on exit.
3. **The javaagent for a CLI "for free instrumentation"**, about 3 s per start (TEL-JAVA-02).
4. **Expecting the agent or SDK to read `TRACEPARENT`.** Neither does (TEL-JAVA-04).
5. **`OTEL_EXPORTER_OTLP_TIMEOUT=10` meant as seconds** (10 ms in Java, TEL-CFG-03 owns the unit). **"Env overrides code" for every Java setup**, and the SDK and agent protocol defaults mixed up (TEL-JAVA-06, TEL-CFG-02).
6. **Raw threads, executors and virtual threads, and Kotlin dispatchers, with no context wrap** (TEL-JAVA-05, TEL-KT-01).
7. **An unchecked `getTraceId()` written to a log or payload** (TEL-JAVA-07).
