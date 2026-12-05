---
title: Shell and PowerShell Telemetry
summary: The TEL-SH and TEL-PSH rows for steps and scripts that emit spans themselves, owning the sourced emitters, kill and ignore switches, the bounded POST, strict TRACEPARENT parsing, CSPRNG ids, credentials per step, and the otel-cli alternative
---

# Shell and PowerShell Telemetry

Owns scripts that emit a span themselves: a CI step, an installer, a wrapper, a batch script. They source `templates/otel-span.sh` (POSIX sh, also bash) or `templates/otel-span.ps1` (Windows PowerShell 5.1 and pwsh 7 syntax) and post OTLP/HTTP JSON with `curl` or `Invoke-RestMethod`. The consent and off-source order is TEL-USE-06 and TEL-CFG-04. Carrying `TRACEPARENT` across processes and CI steps is TEL-CORR-12 and TEL-CI-03. Credentials in `GITHUB_ENV` are TEL-CORR-06. A tool written in a compiled language uses its own SDK rows, not these.

Contents: [Dates and Versions](#dates-and-versions) · [Source Lists](#source-lists) · [The Emitters](#the-emitters) · [Emitter Behaviour](#emitter-behaviour) · [Static Checks](#static-checks) · [PowerShell](#powershell) · [Tools and Receipts](#tools-and-receipts) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04. `$CHECKS` is `.claude/skills/telemetry-quality-reference/checks` (`${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/telemetry-quality-reference/checks` when installed globally). Measured on Linux only: dash 0.5.12, bash 5.2.15, BusyBox ash 1.37, curl 7.88.1, pwsh 7.4.2 and 7.5.0. Not measured: bash 3.2, macOS, Windows, Windows PowerShell 5.1.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| `OTEL_SDK_DISABLED` is a boolean that disables on case-insensitive `true` only | [SDK environment variables](https://raw.githubusercontent.com/open-telemetry/opentelemetry-specification/main/specification/configuration/sdk-environment-variables.md), read 2026-12-04 | 01, PSH-02 | 12 months |
| W3C Trace Context Level 2 is a Candidate Recommendation Draft; the random flag is `0x02`, a SHOULD when the right-most 7 bytes are random | [W3C](https://www.w3.org/TR/trace-context-2/), 2024-03-28 | 06, PSH-03 | at Recommendation status |
| `tobert/otel-cli` v0.6.1 is the live line; `equinix-labs/otel-cli` last release v0.4.5 (2024-04-01; its CHANGELOG lists 0.4.6, dated 2024-05-13, with no release; the last commit, 2025-04-21, reverted a fork move to `tobert`, so the two lines are not cleanly split); `krzko/opentelemetry-shell` last release v0.0.9 (2022-10-13), last push 2023-11-11; `serkan-ozal/otel-bash` v0.0.2, last push 2023-09-19 | [tobert changelog](https://github.com/tobert/otel-cli/blob/main/CHANGELOG.md), 2026-11-09; the other three via the GitHub releases API, 2026-12-04 | 08 | 6 months (one maintainer) |
| Thoth v5.68.0 added 3.2 to 4.1 s per script; a raw curl emitter 5 ms | [Thoth](https://github.com/plengauer/Thoth), 2026-12-03; measured | 08 | 6 months |
| PowerShell 7.6 LTS is supported to 2028-11-14; 7.4 and 7.5 ended 2026-11-10 | [support lifecycle](https://learn.microsoft.com/en-us/powershell/scripting/install/powershell-support-lifecycle), 2026-09-09 | PSH-06 | 2027-11, or at a release |
| On pwsh 7.4 and later `-TimeoutSec` aliases `-ConnectionTimeoutSeconds`, whose default 0 waits forever; `-TimeoutSec 2` bounded a stalled collector at 2010 ms | measured on 7.4.2 and 7.5.0, 2026-12-04 | PSH-02 | each pwsh major |
| `potel` 0.3.2.12629 (2024-12-24) needs pwsh 7.4; `OtelCollector` 1.0.0 (2026-02-19) throws on a down collector; neither reads `TRACEPARENT` | [PowerShell Gallery](https://www.powershellgallery.com/packages/potel), read 2026-12-04 | PSH-05 | 12 months |
| Collector unset 0 ms, refused 31 ms, stalled 2036 ms at `--max-time 2` (1031 ms at 1) | measured, dash | 01 | not repeated |

## Source Lists

A grep over a pathspec that lists nothing prints nothing, which reads as a pass. Run the canary first. The blocks feed from git-fed lists of `.sh`, `.yml` and `.yaml` files, or `.ps1` and `.psm1` files. `file_gate.awk` in `$CHECKS` is the "file has `HAS` and lacks `LACKS`" helper: it prints each file that matches, and every listed file is a finding to read.

```sh
# canary: any output means the source list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: nothing listed" }'
```

## The Emitters

Copy `templates/otel-span.sh` or `templates/otel-span.ps1` into the repository and source it; do not rewrite it. It is a library (no `exit`, no options set, every failure returns 0). Use `otel_run NAME COMMAND [ARG ...]` for one span around a command, `otel_begin` and `otel_end NAME STATUS [KEY=VALUE ...]` around a block, `otel_state_write FILE` and `otel_state_read FILE` for a span that outlives one process. PowerShell: `Invoke-OtelStep -Name N -Script { ... }`, or `Start-OtelSpan` and `Stop-OtelSpan`.

It reads only these spec variables: `TRACEPARENT`, `OTEL_EXPORTER_OTLP_ENDPOINT`, `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`, `OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_EXPORTER_OTLP_TRACES_HEADERS`, `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES`, `OTEL_SDK_DISABLED`, `OTEL_TRACES_EXPORTER`. Its own knobs: `TELSPAN_IGNORE_ENV=1` (start a fresh root and ignore the inherited `TRACEPARENT`), `TELSPAN_MAX_TIME` and `TELSPAN_CONNECT_TIME` (whole seconds, capped at 2 and 1; the PowerShell emitter fixes 2 seconds). Its internal variables start with `_telspan_`. Limits: string attributes only, JSON only (a backend that insists on protobuf needs otel-cli), no retry, header values cannot hold a double quote or backslash.

## Emitter Behaviour

`python3 -I "$CHECKS"/emitter_check.py` sources the shipped `.sh` under every one of sh, bash, dash and busybox sh on `PATH`, always under `set -eu`, against an inline OTLP sink, a black-hole socket and a closed port. It points at a project's own emitter with `--sh FILE` and `--ps1 FILE`; an emitter must define `otel_begin` and `otel_end NAME STATUS` to be driven. It prints `ran:` with the shells it used. With no `pwsh` on `PATH` it prints `did not run: pwsh absent` for the PowerShell runtime rows (the PowerShell static rows still run), exits 0 when clean, 1 on findings. Put its output in the receipt (TEL-SH-09). `python3 -I "$CHECKS"/emitter_check.py --self-test` proves it still separates the planted `fixtures/emitter_check/bad-otel-span.sh` from the template.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-SH-01 | A shell step emits through a sourced POSIX-sh emitter that is a no-op when no endpoint is set, when `OTEL_SDK_DISABLED` is `true` in any letter case, or when `OTEL_TRACES_EXPORTER` is `none`; bounds the POST (`curl --max-time` at most 2, `--connect-timeout` at most 1); and survives a `set -eu` caller (every failure returns 0). Read only spec `OTEL_` names; name the emitter's own knobs and variables `TELSPAN_*` and `_telspan_*`. | A stalled collector cost 2036 ms per span. An unguarded `x=$(cmd)` killed a `set -eu` caller with exit 7. A literal `= "true"` test exported under `OTEL_SDK_DISABLED=TRUE` (kill switch: TEL-USE-06, TEL-CFG-04). A variable named `OTEL_*` that is not a spec name is read by every child SDK. | Run `emitter_check.py`: rows `armed` (positive control), `killswitch-*`, `no-endpoint`, `refused`, `blackhole`, and the static `internal-name`. Then see block TEL-SH-01 for a project's own scripts. | MUST |
| TEL-SH-05 | Parse an inherited `TRACEPARENT` strictly (`00`, four fields, lowercase hex of 32, 16 and 2 digits, non-zero ids) and start a new root on any failure or when `TELSPAN_IGNORE_ENV=1`. Export the span's own `TRACEPARENT` while it runs and restore the caller's value, or the unset state, afterwards. | W3C says to ignore a malformed header. Restoring makes sequential spans siblings. The ignore switch is the off path of the continuity test (TEL-CORR-12). | Run `emitter_check.py`: rows `inherit`, `ignore`, `malformed0` to `malformed5` (uppercase, all-zero trace id, all-zero span id, version `ff`, five fields, garbage) and `unsampled`, each also asserting the restore. | MUST |
| TEL-SH-03 | Mint ids from `/dev/urandom` with `od -An -N16 -tx1`, spaces and newlines stripped by `tr -d` (fallbacks `hexdump -v -n 16 -e '1/1 "%02x"'`, `xxd -l 16 -p`, `openssl rand -hex 16`), check the result against the W3C id grammar (length 32 or 16, `[0-9a-f]`, not all zero) and mint a fresh span id for every span. Never `$RANDOM`, `$$`, `date` or `uuidgen`. | The four commands produced 2000 of 2000 valid unique ids on dash, bash and BusyBox. A missing tool yields an empty or short id, which the grammar check catches. | Run `emitter_check.py`: row `ids` (100 ids per shell, valid and unique). See block TEL-SH-03 for weak sources in a project's scripts. | MUST |
| TEL-SH-04 | Accept `date +%s%N` only when the result is at least 19 digits; otherwise use `$(date +%s)000000000`. | BusyBox prints 10 digits with exit 0, which passes a digits-only test and yields timestamps at the wrong scale. | Run `emitter_check.py`: the `armed` row asserts 19-digit start and end timestamps, end not before start, under every shell found (BusyBox is the one that trips). See block TEL-SH-04. | MUST |
| TEL-SH-06 | A root minted from `/dev/urandom` writes flags `03`. A propagated parent keeps its flags. A parent with the sampled bit clear exports nothing. A trace id from a CSPRNG (`/dev/urandom`, .NET `RandomNumberGenerator`) counts as SDK-random under TEL-CI-03. | W3C Level 2 sets the random flag `0x02` as a SHOULD when the right-most 7 bytes are random (a Candidate Recommendation Draft); all 16 bytes here are CSPRNG output. | `emitter_check.py` rows `ids` (flags `03`) and `unsampled`. See block TEL-SH-06 for hardcoded flags, a review list. | SHOULD |
| TEL-SH-07 | Model a long span as one span emitted at the end: reserve its span id and export it as `TRACEPARENT` at the start, save the start time (`otel_state_write`, a mode-0600 file or a non-secret `GITHUB_ENV` line) and emit from a closing step that runs with `if: always()`. | OTLP has no open span. A background process killed with SIGKILL exported nothing. | `emitter_check.py` rows `state` (the span id survives the state file) and `closing` (under `set -eu`, `otel_state_read` of a missing file then `otel_end` returns 0). See block TEL-SH-07. | MUST |

```sh
# TEL-SH-01: a file that posts to v1/traces without --max-time, without OTEL_SDK_DISABLED, or whose OTEL_SDK_DISABLED test has no case fold (no :upper:, ,,, TRUE, True or [Tt] in the file); any listing fails
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' \
  | HAS='v1/traces' LACKS='--max-time' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' \
  | HAS='v1/traces' LACKS='OTEL_SDK_DISABLED' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' \
  | HAS='OTEL_SDK_DISABLED' LACKS=':upper:|,,|TRUE|True|[[]Tt[]]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-SH-03: an id line that takes its value from $RANDOM, uuidgen or $$ ($${ is an escaped $ in Grafana and Compose files, not a hit)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -n -H -E -e 'RANDOM|uuidgen|[$][$]([^{]|$)' -- \
  | grep -i -E -e '(trace|span)[-_ ]?id'
# TEL-SH-04: in a file that talks OTLP or trace context, a date +%s%N call that is not a heredoc delimiter (EOF, DELIM); read each line for a length test on the result
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -l -E -e 'v1/traces|traceparent|TRACEPARENT|OTEL_|otlp' -- | tr '\n' '\0' \
  | xargs -0 -r grep -s -n -H -E -e 'date [^|]*%s%N' -- | grep -v -E -e 'EOF|DELIM'
# TEL-SH-06: a hardcoded traceparent flag; a hit on a minted root must read -03, a propagated-parent fixture is fine
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -n -H -E -e 'TRACEPARENT=.?00-[^ "]*-0[0-9a-f]' --
# TEL-SH-07: a workflow that opens a span with no always() closing step
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/**/*.yml' ':(glob).github/**/*.yaml' \
  | HAS='otel_begin|otel_state_write' LACKS='always[(][)]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
```

## Static Checks

```sh
# canary for the block below: any output means the OTLP file list is empty
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -l -E -e 'v1/(traces|logs|metrics)' -e 'OTEL_EXPORTER_OTLP' -- | awk 'END { if (NR == 0) print "canary: no file talks OTLP" }'
# TEL-SH-02: in a file that talks OTLP, a -H or --header flag whose value is a variable or a credential header; any hit fails
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.sh' ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | xargs -0 -r grep -s -l -E -e 'v1/(traces|logs|metrics)' -e 'OTEL_EXPORTER_OTLP' -- | tr '\n' '\0' \
  | xargs -0 -r grep -s -n -H -E -e '(-H|--header)[ =]+.?([$]|[^ ]*([Aa]uthorization|[Xx]-[Aa][Pp][Ii]-[Kk][Ee][Yy]|[Aa][Pp][Ii]-[Kk][Ee][Yy]))' --
# TEL-SH-02: an OTLP header secret at workflow or job level (indent 2 or 6) instead of the emitting step's own env:; any hit fails
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/**/*.yml' ':(glob).github/**/*.yaml' \
  | xargs -0 -r grep -s -n -H -E -e '^( {2}| {6})OTEL_EXPORTER_OTLP_([A-Z]+_)?HEADERS: *[$][{][{] *secrets' --
# TEL-SH-08: a rejected tool anywhere outside Markdown, .agents and .claude
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*.md' ':(exclude).agents' ':(exclude).claude' \
  | xargs -0 -r grep -s -n -H -E -e 'equinix-labs/otel-cli|krzko/opentelemetry-shell|serkan-ozal/(otel-bash|otel-cli)|plengauer/Thoth' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-SH-02 | Feed OTLP headers to curl through `-K -` from `printf` (a builtin) or a mode-0600 file. Never `-H "Authorization: ..."` with a credential, never a header held whole in a variable. The credential reaches only the emitting step's own `env:` (step level, never workflow or job level). | A `/proc/*/cmdline` scan during a stalled call found the secret once with `curl -H` and 0 times with `-K -`. The shipped emitter writes every header, including the content type, into the `-K -` config. The `GITHUB_ENV` ban is TEL-CORR-06. | Run `emitter_check.py`: static row `argv-header`, and the `armed` row proves the credential still reaches the sink as a header. See block TEL-SH-02: the scan sees continuation lines and a header passed whole as a variable (`-H "$AUTH_HEADER"`). The workflow-level scan lists an `OTEL_EXPORTER_OTLP_*HEADERS` secret set above step level, where every step inherits it. Scope is files that talk OTLP; a leak in a non-OTLP script is out of scope for TEL-SH-02, report it under the project's own shell-security rule. | MUST |
| TEL-SH-08 | When a binary is wanted, pin `tobert/otel-cli` (v0.6.1 or newer) by version and checksum. Never reference `equinix-labs/otel-cli`, `krzko/opentelemetry-shell` or `serkan-ozal/otel-bash`, and never source Thoth's `otel.sh` in a step expected to run under a few seconds. | The rejected three are dormant (last releases 2024-04-01, 2022-10-13 and 2023-09-19). Thoth added 3.2 to 4.1 s per script against 5 ms for the raw emitter. | See block TEL-SH-08: any hit fails, or links a recorded decision. Research notes that name a tool to reject it are Markdown and out of scope, and so are hits inside the rejected tool's own repository. | SHOULD |

## PowerShell

```sh
# TEL-PSH-01: -match, -imatch or -notmatch on a lowercase hex class (no A-F) with a {16} or {32} count; any hit fails, -cmatch does not hit
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | xargs -0 -r awk '/(^|[[:space:]])-(i|not|inot)?match[[:space:]]/ && /0-9a-f|a-f0-9/ && !/A-F/ && /[{](16|32)[}]/ { print FILENAME ":" FNR ": " $0 }'
# TEL-PSH-02: an emitter file (one that posts to v1/traces; installers are out of scope) with no literal -TimeoutSec 1 to 5; any listing fails
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | HAS='Invoke-(RestMethod|WebRequest)' ALSO='v1/traces' LACKS='-TimeoutSec +[1-5]([^0-9]|$)' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PSH-02: an emitter file with -TimeoutSec 0 (waits forever) or a variable timeout (review: is it ever 0?)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | HAS='-TimeoutSec +(0([^0-9]|$)|[$])' ALSO='v1/traces' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PSH-02: an emitter file with no OTEL_SDK_DISABLED test, then a case-sensitive one
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | HAS='v1/traces' LACKS='OTEL_SDK_DISABLED' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | xargs -0 -r grep -s -n -H -E -e 'OTEL_SDK_DISABLED.*-ceq|-ceq.*OTEL_SDK_DISABLED' --
# TEL-PSH-03: an id line that uses Get-Random or a GUID
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | xargs -0 -r grep -s -n -H -E -e 'Get-Random|NewGuid[(][)]' -- \
  | grep -i -E -e '(trace|span)[-_ ]?id'   # an id built on a line without the word id needs a read
# TEL-PSH-04: a listener file whose listener is disposed after, or never before, the first in-process export; any listing fails
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psm1' \
  | xargs -0 -r awk -- 'function fin() { if (f != "" && v != "" && i && (!d || d > i)) print f } FNR == 1 { fin(); f = FILENAME; v = ""; d = i = 0 } /AddActivityListener\(\$[A-Za-z_]+\)/ { match($0, /AddActivityListener\(\$[A-Za-z_]+\)/); v = substr($0, RSTART + 20, RLENGTH - 21) } v != "" && !d && index($0, v ".Dispose()") { d = FNR } /Invoke-(RestMethod|WebRequest)/ && !i { i = FNR } END { fin() }'
# TEL-PSH-05: the two modules, or the .NET auto-instrumentation entry point, for step context
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.ps1' ':(glob)**/*.psd1' ':(glob)**/*.yml' \
  | xargs -0 -r grep -s -n -H -E -e 'Import-Module +(potel|OtelCollector)|Register-OpenTelemetryForCurrentSession' --
```

`emitter_check.py` also runs the PowerShell rows (`armed`, `inherit`, `ignore`, `malformed*`, `unsampled`, `killswitch-*`, `no-endpoint`, `refused`, `blackhole`) when `pwsh` is on `PATH`, and its static rows (`ceq`, `match-id`, `timeout`, `no-killswitch`, `internal-name`) always.

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PSH-01 | Validate id and traceparent text with `-cmatch` or `-cnotmatch` (or `[regex]` without `IgnoreCase`). Never `-match`, `-imatch` or `-notmatch` for the lowercase grammar. Honour `TELSPAN_IGNORE_ENV=1` as TEL-SH-05 does. This rule covers the id grammar only; the `OTEL_SDK_DISABLED` comparison stays case-insensitive (TEL-PSH-02). | `-match` accepted an uppercase 32-hex id; .NET `Activity` then rejected that parent and started a new trace. | See block TEL-PSH-01: any hit fails. A class built from a variable is not seen. `emitter_check.py` rows `malformed*` under pwsh. | MUST |
| TEL-PSH-02 | Every export call is `Invoke-RestMethod` (or `Invoke-WebRequest`) with a literal finite `-TimeoutSec`, a `[byte[]]` UTF-8 body, inside try/catch that writes one line to `[Console]::Error` and returns. The emitter is a no-op when `OTEL_SDK_DISABLED` is `true` in any letter case (`-eq 'true'`, never `-ceq`), when `OTEL_TRACES_EXPORTER` is `none`, or when no endpoint is set. | On pwsh 7.4 and later `-TimeoutSec` aliases `-ConnectionTimeoutSeconds` with default 0, which waits forever; `-TimeoutSec 2` bounded a stalled collector at 2010 ms. `OtelCollector` blocked past 15 s. | `emitter_check.py` rows `killswitch-*`, `refused`, `blackhole` under pwsh; static `timeout`, `ceq`, `no-killswitch`. See block TEL-PSH-02: a variable timeout is printed and read, because `$t = 0` is an infinite wait. | MUST |
| TEL-PSH-03 | Generate ids with `[System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b)` rendered as lowercase hex. Never `Get-Random`, and never cut a span id from `[guid]::NewGuid()`. Such a root counts as random under TEL-CI-03 and TEL-SH-06 (flags `03`). | A GUID fixes its version nibble, leaving 60 random bits in a 16-hex cut. `Create()` avoids the static `GetBytes`, which exists on .NET Core only (5.1: UNVERIFIED (2026-12-04)). | See block TEL-PSH-03: any hit fails. | SHOULD |
| TEL-PSH-04 | When a script uses a .NET `ActivityListener`, dispose it before any in-process HTTP export. | `HttpClient` is itself an `ActivitySource` and re-entered the script block: every export failed with `TypeInitializationException` until `Dispose()` (pwsh 7.5.0). | See block TEL-PSH-04: any listed file fails. Runtime: an export test under pwsh 7.5 with a listener. | SHOULD |
| TEL-PSH-05 | Do not use `potel` or `OtelCollector` for step context, and do not propose the .NET auto-instrumentation module for pwsh or for tracing script statements. | Neither module reads `TRACEPARENT`. `potel` needs pwsh 7.4. `OtelCollector` throws on a down collector and has no timeout. The auto-instrumentation module supports Windows PowerShell 5.1 only and instruments .NET apps. | See block TEL-PSH-05: any hit fails, or links a recorded decision. | SHOULD |

## Tools and Receipts

```sh
# TEL-SH-09: the receipt names the shells that ran; any output means dash, busybox or bash is missing
python3 -I "$CHECKS"/emitter_check.py | awk '/^ran:/ { ok = ($0 ~ /dash/ && $0 ~ /busybox/ && $0 ~ /bash/) } END { if (!ok) print "a shell is missing from the ran line" }'
# TEL-PSH-06: set RECEIPT to the file that reports the run; a receipt with no pwsh or powershell.exe version, then one that claims 5.1 without its version
printf '%s\0' "$RECEIPT" | xargs -0 -r grep -L -E -e 'pwsh +7[.][0-9]+[.][0-9]+|powershell[.]exe +5[.]1[.][0-9]+' --
printf '%s\0' "$RECEIPT" | HAS='5[.]1' LACKS='powershell[.]exe +5[.]1[.][0-9]+' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-SH-09 | Run the emitter's continuity test on dash, BusyBox ash and bash and record the three results with versions. | The BusyBox `date` trap and the `set -e` defect showed on specific shells only. | See block TEL-SH-09: no output. The receipt carries `emitter_check.py` output and each shell's version (`dash`, `bash --version`, the BusyBox banner). | SHOULD |
| TEL-PSH-06 | A PowerShell telemetry receipt names the versions run (`pwsh` 7.x, `powershell.exe` 5.1.x) and never claims 5.1 coverage from a pwsh run. New code targets pwsh 7.6 LTS or 5.1. A PowerShell row that did not run says `did not run: pwsh absent`. | 7.4 and 7.5 left support on 2026-11-10 (as of 2026-12). 5.1 differs in body encoding, `>>` encoding and DiagnosticSource availability. The reference run covered 7.4.2 and 7.5.0 only. | See block TEL-PSH-06: no output. Per receipt, not repo-wide. | SHOULD |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement.

1. **`date +%s%N`, `$RANDOM` or `uuidgen` ids, `[[ =~ ]]` or `local` in `#!/bin/sh`**: GNU bash and pwsh 7 hide the failure (TEL-SH-03, TEL-SH-04).
2. **An unguarded `x=$(cmd)` under `set -e`, or a curl with no `--max-time`**, so a stalled or refused collector fails or stalls the job (TEL-SH-01).
3. **A literal `= "true"` kill-switch test**, which exports under `OTEL_SDK_DISABLED=TRUE` (TEL-SH-01, TEL-PSH-02).
4. **A credential in `curl -H` or in `GITHUB_ENV`**, visible in argv or to every later step (TEL-SH-02).
5. **Internal helper variables named `OTEL_*`**, which a child SDK reads as configuration (TEL-SH-01).
6. **Trusting an upstream `TRACEPARENT` without parsing it**, or hardcoding `-01` or `-03` on a root (TEL-SH-05, TEL-SH-06).
7. **`-match` for lowercase hex, `Invoke-RestMethod` with no `-TimeoutSec`, or `-ceq` on the kill switch** (TEL-PSH-01, TEL-PSH-02).
8. **A long span emitted as start and end events, or closed by a step that is not `if: always()`** (TEL-SH-07).
9. **A stale tool from training data**: `equinix-labs/otel-cli`, `krzko/opentelemetry-shell`, `serkan-ozal/otel-bash`, Thoth in a short step, `potel` for step context (TEL-SH-08, TEL-PSH-05).
10. **A PowerShell receipt that claims 5.1 from a pwsh run** (TEL-PSH-06).
