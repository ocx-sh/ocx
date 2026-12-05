---
title: TypeScript and JavaScript OpenTelemetry Rules
summary: The TEL-TS rows for a Node or Deno tool that exports telemetry, owning package lines, the shutdown path, SDK diagnostics on stdout, lazy loading, init order, the env carrier, the Logs API and Deno
---

# TypeScript and JavaScript OpenTelemetry Rules

Owns what a Node or Deno tool does when it imports `@opentelemetry/*`: matched package lines, shutdown on every exit path, SDK diagnostics, load order, the parent carrier, the Logs API and Deno. The outer deadline and exit identity are `TEL-RUN-01` to `-03`. The off sources and the env table across languages are `TEL-USE` and `TEL-CFG`. Carrier rules across languages are `TEL-CORR`. A VS Code extension host is `TEL-DESK`. Logging libraries are the TypeScript quality set's (TS-OBS-02).

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) ·
[Packages and Imports](#packages-and-imports) · [Shutdown and Diagnostics](#shutdown-and-diagnostics) ·
[Carrier and Deno](#carrier-and-deno) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. "Source date" is the date the page states about itself, or the date of its last source commit. Re-check a row on the event or interval in its last column.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Stable line 3.1.2, Node >=22.15.0; the 3.1.0 peer floor on `api` is 1.10.0; 3.0.0 removed `sdk-trace-base`, `sdk-trace-node`, `sdk-trace-web` and the Jaeger packages | [CHANGELOG](https://raw.githubusercontent.com/open-telemetry/opentelemetry-js/main/CHANGELOG.md), 2026-12-02 | 01 | each minor |
| Experimental line `sdk-node` 0.302.0; `propagator-env-carrier` 0.302.0 peers `^1.10.0`; the last 2.x `sdk-trace-base` 2.12.0 (deprecated) peers `api >=1.3.0 <1.10.0`, so mixing it with 3.x is an ERESOLVE | `npm view @opentelemetry/sdk-node version`, run 2026-12-04; [experimental CHANGELOG](https://raw.githubusercontent.com/open-telemetry/opentelemetry-js/main/experimental/CHANGELOG.md) | 01, 06 | each minor |
| `@opentelemetry/api` latest 1.10.0; Logs API in it since 1.10.0 (published 2026-10-20T18:23Z) | `npm view @opentelemetry/api time`, run 2026-12-04 | 01, 07 | each minor |
| `sdk-logs` stable since 3.0.0; 3.1.2 peers `@opentelemetry/api >=1.10.0 <1.11.0`; `api-logs` 0.223.0 is outside the 3.x graph | `npm view @opentelemetry/sdk-logs@3.1.2 peerDependencies`, run 2026-12-04 | 07 | each minor |
| The opentelemetry.io status row for JS Logs still reads Development; its data file was last rewritten for JS on 2026-02-28. The package facts above win | [status](https://opentelemetry.io/status/) (data `data/instrumentation.yaml`), file last changed 2026-11-30 | 07 | 6 months |
| The README compatibility table stops at 2.0.x and 0.200.x | [README](https://github.com/open-telemetry/opentelemetry-js/blob/main/README.md), read 2026-12-04 | 01 | each minor |
| `startNodeSdk()` honours `OTEL_CONFIG_FILE`; `new NodeSDK()` does not | [sdk-node README](https://github.com/open-telemetry/opentelemetry-js/tree/main/experimental/packages/opentelemetry-sdk-node), read 2026-12-04 | 05 | each minor |
| Neither Node nor Deno reads `TRACEPARENT` on its own (probed) | probe 2026-12 | 06 | each minor |
| Deno 2.9.6 has built-in OpenTelemetry, labelled "in development" | [Deno docs](https://docs.deno.com/runtime/fundamentals/open_telemetry/), read 2026-12-04 | 08 | each Deno minor |
| Measured: `startNodeSdk` logs SDK diagnostics at INFO to stdout (80 bytes on an error-free run); importing the SDK costs about 0.4 s against 44 ms for an empty Node start; no shutdown, or `beforeExit` followed by `process.exit`, delivered 0 requests; an uncaught `shutdown()` rejection turned the exit code into 1 | measured 2026-12 | 02, 03, 04 | each minor |
| The 4-line and 5-line windows in the shutdown lint and the `.agents/telemetry-allow.txt` allow-list path | **pinned** house conventions, not measured thresholds | 02, 05, 08 | an adopter overrides once |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canary first. `CHECKS` is the `checks/` directory of this skill. Script source is `.ts .mts .cts .tsx .mjs .cjs .js`, tests excluded where a block says so.

The blocks below look for the OpenTelemetry SDK. A tool with a hand-rolled telemetry client (a detached child, a `fetch` to a fixed URL) prints nothing from all of them, and that is not a pass. Detect it first: `git ls-files -z -- ':(glob)**/package.json' | xargs -0 -r grep -l '@opentelemetry'` prints nothing means list every TEL-TS block under `did not run: tool has no OpenTelemetry SDK` and cover the payload by the code read.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# canary: any output means a source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/package.json' | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no package.json" }'
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ts' ':(glob)**/*.mts' ':(glob)**/*.mjs' ':(glob)**/*.js' | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no script source" }'
```

## Packages and Imports

```sh
# TEL-TS-01: the removed packages; then one api version (gate, needs npm)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/package.json' \
  | xargs -0 -r grep -H -n -E -e '@opentelemetry/(sdk-trace-base|sdk-trace-node|sdk-trace-web|exporter-jaeger|propagator-jaeger)' --
npm ls @opentelemetry/api
# TEL-TS-04: a static import or require of the SDK or an exporter; hits in CLI entry modules fail (which modules are entries is review)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ts' ':(glob)**/*.mts' ':(glob)**/*.cts' ':(glob)**/*.tsx' ':(glob)**/*.mjs' ':(glob)**/*.cjs' ':(glob)**/*.js' \
  | xargs -0 -r grep -H -n -E -e '(^[[:space:]]*(import|\}).* from +|^import +|^[^[:space:]].*require\().@opentelemetry/(sdk-node|exporter-)' --
# TEL-TS-05: files that call new NodeSDK, minus the allow-list of files marked for migration (an absent list is empty)
A=.agents/telemetry-allow.txt; [ -f "$A" ] || A=/dev/null
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ts' ':(glob)**/*.mts' ':(glob)**/*.mjs' ':(glob)**/*.js' \
  | HAS='new NodeSDK\(' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | awk 'FILENAME == ARGV[1] { a[$0]; next } !($0 in a)' "$A" -
# TEL-TS-07: the retired logs package
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/package.json' \
  | xargs -0 -r grep -H -n -F -e '@opentelemetry/api-logs' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-TS-01 | Use matching lines: `@opentelemetry/sdk-node` 0.30N.x with the stable 3.N.x packages and exactly one `@opentelemetry/api` 1.10.x (as of 2026-12: 0.302.0, 3.1.2, 1.10.0; Node >=22.15.0). Import providers from `@opentelemetry/sdk-trace`. On the 3.x line never use `sdk-trace-base`, `sdk-trace-node`, `sdk-trace-web`, the Jaeger packages or deep `build/` imports. A tree still on the 2.x line lists them legitimately; any `package.json` that lists them next to `sdk-node` 0.30N or `sdk-trace` 3.x is the ERESOLVE case. Pin experimental 0.x packages exactly. | 3.0.0 removed those packages. The last 2.x `sdk-trace-base` peers on `api <1.10.0`, so mixing it with the 3.x line is an ERESOLVE, while the matched line has no conflict. The README compatibility table stops at 2.0.x and is no guide. | See block TEL-TS-01; the grep prints nothing and `npm ls` shows one `api` version. Review each hit's version line: a 2.x-pinned `package.json` that lists no `sdk-node` 0.30N and no `sdk-trace` 3.x is listed and is not a finding; one that does is. | MUST |
| TEL-TS-04 | In a CLI, load the SDK with `await import('@opentelemetry/sdk-node')` only after the consent and kill-switch gate passes (`TEL-USE-01`, `-03`). In CommonJS a `require` inside the consent and kill-switch branch is the same lazy load; a module-level `require` is not. | The import costs about 0.4 s against 44 ms for an empty Node start, paid even by a user who opted out. | See block TEL-TS-04; no hit in a CLI entry module. It catches named, side-effect and multi-line static imports and a CommonJS `require` at column 0 (red on `const { NodeSDK } = require('@opentelemetry/sdk-node')`); an indented `require` inside the gate branch and `await import(...)` are not listed. Which modules are CLI entries is review. | SHOULD |
| TEL-TS-05 | Start the SDK with `startNodeSdk()` in new code. A service preloads it with `node --import ./telemetry.mjs` (ESM, plus `--experimental-loader=@opentelemetry/instrumentation/hook.mjs`) or `--require` (CJS), from a preload file that imports no application module. | Only `startNodeSdk()` honours `OTEL_CONFIG_FILE`, and instrumentation patches only the modules loaded after the SDK starts. | See block TEL-TS-05; it prints nothing. The allow-list names files marked for migration. | SHOULD |
| TEL-TS-07 | Take the Logs API from `@opentelemetry/api` 1.10 or later (`import { logs } from '@opentelemetry/api'`). Never add `@opentelemetry/api-logs`. An OTel logs pipeline is not a CLI logging library: `console.*` is not routed into it (TS-OBS-02). | As of `@opentelemetry/api` 1.10.0 (2026-10-20) the Logs API lives in the stable API package, and `sdk-logs` 3.1.2 peers only on it. The status page lags the packages. | See block TEL-TS-07; it prints nothing. | SHOULD |

## Shutdown and Diagnostics

```sh
# TEL-TS-02: files that start the SDK. Prints (1) a shutdown call within 5 lines after process.on exit or beforeExit; (2) a process.exit with no shutdown call in the 4 lines before it
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ts' ':(glob)**/*.mts' ':(glob)**/*.mjs' ':(glob)**/*.js' \
  | HAS='startNodeSdk|new NodeSDK' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' \
  | xargs -0 -r awk 'FNR == 1 { s = 0; w = 0 } /process\.on\(.(exit|beforeExit)./ { w = FNR } /shutdown\(/ { if (w && FNR - w <= 5) print FILENAME ":" FNR ": shutdown inside an exit hook"; s = FNR } /process\.exit\(/ { if (!(s && FNR - s <= 4)) print FILENAME ":" FNR ": exit with no shutdown before it" }'
# TEL-TS-02: gate, runtime. A failing exporter: same exit code, one request arrived. BIN is the tool under test, CMD a representative command, TOOL_VAR the tool's own telemetry variable.
python3 -I "$CHECKS"/exit_budget.py --budget-ms 500 --tool-var "$TOOL_VAR" -- "$BIN" "$CMD"
# TEL-TS-03: a file that starts the SDK and names no log level (a launcher may set it: read)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ts' ':(glob)**/*.mts' ':(glob)**/*.mjs' ':(glob)**/*.js' \
  | HAS='startNodeSdk|new NodeSDK' LACKS='OTEL_LOG_LEVEL|logLevel' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-TS-03: gate, runtime. Armed and off runs of the same command print the same stdout (CMD is the command line; arm the tool through its own variable, TOOL_VAR=1)
env "$TOOL_VAR=1" $CMD >out.txt 2>err.txt
OTEL_SDK_DISABLED=true $CMD >out.off.txt 2>/dev/null
cmp out.txt out.off.txt
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-TS-02 | On every exit path of a process that started the SDK, run `await sdk.shutdown()` inside try/catch before `process.exit()`. A SIGTERM handler does the same and exits 143. Never shut down from `process.on('exit')` and never rely on `beforeExit` when `process.exit` may run. | No shutdown, or `beforeExit` followed by `process.exit`, delivered 0 requests. `shutdown()` rejects on a failed export and, uncaught, turned the exit code into 1 (measured). | See block TEL-TS-02; it prints nothing. A child's `.on('exit')` is not a hit. Red on a shutdown inside an exit hook; green on `await sdk.shutdown()` then `process.exit(0)`. Gate: a test with a failing exporter asserts the exit code is unchanged and one request arrived. | MUST |
| TEL-TS-03 | A CLI sets `OTEL_LOG_LEVEL=none` (or `error`, or the `logLevel` option) before `startNodeSdk()`. | `startNodeSdk` logs SDK diagnostics at INFO to stdout (80 bytes on an error-free run), which breaks a CLI whose stdout is data. UNVERIFIED (2026-12-04): whether `new NodeSDK()` prints the same; the locator covers both starters because real trees mostly use `new NodeSDK(`. | See block TEL-TS-03. The locator prints nothing, or names a file whose launcher sets the variable. Gate: `cmp` succeeds; for a CLI with no stdout of its own, `test ! -s out.txt`. | MUST |

## Carrier and Deno

```sh
# TEL-TS-06: the carrier package at any spec but an exact version (assumes one dependency per line, as npm writes it)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/package.json' \
  | xargs -0 -r grep -H -n -E -e '"@opentelemetry/propagator-env-carrier" *: *"' -- | grep -v -E -e '": *"[0-9]+\.[0-9]+\.[0-9]+"'
# TEL-TS-08: the exact OTEL_DENO variable (not OTEL_DENO_METRICS and the like) outside the allow-list of service task files; test trees are excluded (an absent list is empty)
A=.agents/telemetry-allow.txt; [ -f "$A" ] || A=/dev/null
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/deno.json*' ':(glob)**/*.json' ':(glob)**/*.jsonc' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' ':(glob)**/*.toml' ':(glob)**/*.env' ':(glob)**/.env*' ':(glob)**/env_file' ':(glob)**/Dockerfile*' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/tests/**' \
  | xargs -0 -r grep -s -l -E -e 'OTEL_DENO([^_[:alnum:]]|$)' -- | awk 'FILENAME == ARGV[1] { a[$0]; next } !($0 in a)' "$A" -
```

The carrier of `TEL-TS-06`:

```js
const prop = new W3CTraceContextPropagator();
const parent = prop.extract(ROOT_CONTEXT, undefined, new EnvironmentGetter());   // reads live process.env once, at startup
const env = { ...process.env };
prop.inject(context.active(), undefined, new EnvironmentSetter(env));           // writes only into env, never process.env
spawnSync(cmd, args, { env, stdio: 'inherit' });
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-TS-06 | Read the carrier with `@opentelemetry/propagator-env-carrier` (`EnvironmentGetter`, carrier `undefined`). Write with `EnvironmentSetter(copy)` into `{ ...process.env }` passed as `env` to `spawn` or `execFile`. Pin the package exactly. This is `TEL-CORR-01`, `-03` and `-13` in JavaScript; the snippet above is the shape. | Neither Node nor Deno reads `TRACEPARENT` (probed). The package is experimental (0.302.0), so a caret range takes a breaking minor. | See block TEL-TS-06; it prints nothing for an exact version. Any non-exact spec (`^`, `~`, `latest`, `>=`, `*`, `x`) is listed. A test sets `TRACEPARENT` and asserts the parent span id. | MUST |
| TEL-TS-08 | Under Deno, set `OTEL_DENO=true` only for services. A CLI step reads the carrier explicitly, sets `OTEL_EXPORTER_OTLP_PROTOCOL`, and expects `console.*` to be exported as logs. | Probed on Deno 2.9.6. Deno labels its integration "in development", and the features move per minor. | See block TEL-TS-08; it prints nothing. The allow-list names the service task files. | CONSIDER |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Training-era packages.** `@opentelemetry/sdk-trace-base`, `sdk-trace-node`, `new NodeSDK()` with `OTEL_CONFIG_FILE`, `new SimpleSpanProcessor(exporter)` (3.x wants `{ exporter }`), `@opentelemetry/api-logs`, caret pins (TEL-TS-01, 05, 07).
2. **`process.on('exit', () => sdk.shutdown())`**, or `beforeExit` with `process.exit`, or an uncaught `shutdown()` rejection that changes the exit code (TEL-TS-02).
3. **SDK diagnostics on a CLI's stdout** (TEL-TS-03). **A static SDK import that taxes opted-out users** (TEL-TS-04).
4. **Expecting auto-pickup of `TRACEPARENT`**, in Node or Deno (TEL-TS-06).
5. **Treating JavaScript logs as Development** because the status page says so (TEL-TS-07).
6. **`OTEL_DENO=true` in a CLI** (TEL-TS-08).
