---
title: Crash Reporting Builds and Telemetry Governance
summary: The TEL-CRASH and TEL-GOV rows, owning path remapping, Sentry settings, the local crash file, minidumps, the public telemetry page, the controller, the schema version, the managed switch and deletion by id
---

# Crash Reporting Builds and Telemetry Governance

Owns how a crash report is built and what is disclosed about it, and the governance around every telemetry channel: the page, the controller, the version of the payload schema, the managed switch and deletion by id. Whether crash upload may happen at all is TEL-PRIV-12 (`privacy.md`). The off ladder is `consent.md`. The page template is [templates/TELEMETRY.md](templates/TELEMETRY.md).

Contents: [Dates and Versions](#dates-and-versions) · [Legal Frame](#legal-frame) · [Source Lists](#source-lists) · [Crash Rows](#crash-rows) · [Governance Rows](#governance-rows) · [Ask the Owner](#ask-the-owner) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

Engineering guidance, not legal advice. As of 2026-12-04.

## Dates and Versions

Read 2026-12-04. Sentry facts are version-specific: pin the SDK and re-read its options page on every major upgrade.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Sentry JS `dataCollection` (since 10.57.0) defaults `userInfo`, `cookies`, `httpHeaders`, `httpBodies`, `urlQueryParams`, `databaseQueryData` and `stackFrameVariables` on, `frameContextLines` 5. `sendDefaultPii` is deprecated. Version 10 applies the defaults only when `dataCollection` is set (else `sendDefaultPii` rules); version 11 always applies them | [JS options](https://docs.sentry.io/platforms/javascript/configuration/options/), fetched 2026-12-04 | CRASH-02 | each Sentry major |
| Sentry Python sets `server_name` to `socket.gethostname()` when unset; `include_local_variables` exists only before 3.0, and 3.x uses `data_collection` `stack_frame_variables` | [client.py](https://raw.githubusercontent.com/getsentry/sentry-python/master/sentry_sdk/client.py), master 2026-12-04; [Python options](https://docs.sentry.io/platforms/python/configuration/options/) | CRASH-02 | each Sentry major |
| Sentry Rust: `send_default_pii` false, `server_name` unsent, `max_breadcrumbs` 100 | [Rust options](https://docs.sentry.io/platforms/rust/configuration/options/), fetched 2026-12-04 | CRASH-02 | each Sentry major |
| Sentry native stores minidumps off by default | [native data](https://docs.sentry.io/platforms/native/data-management/data-collected/) | CRASH-04 | 12 months |
| Cargo `trim-paths` is unstable, tracking cargo#12137 | [Cargo unstable](https://doc.rust-lang.org/cargo/reference/unstable.html), fetched 2026-12-04 | CRASH-01 | each stable Cargo release |
| Measured on rustc 1.100.1: a plain build carries the builder's home path once and prints it in the panic line; remapped and stripped builds carry it 0 times | measured with a rustc 1.100.1 build and a planted home path, 2026-12-04 | CRASH-01 | each rustc minor |
| rustc ICE files and human-panic write a local report and do no automated collection | rustc and human-panic docs, 2026-12 | CRASH-03 | 12 months |
| VS Code `TelemetryLevel` policy since 1.99; levels `all`, `error`, `crash`, `off`; it covers first-party and participating third-party extensions | [enterprise telemetry](https://code.visualstudio.com/docs/enterprise/telemetry), fetched 2026-12-04 | GOV-04 | 12 months |
| Homebrew retains analytics 365 days | [docs.brew.sh/Analytics](https://docs.brew.sh/Analytics), fetched 2026-12-04 | GOV-02 | 12 months |
| EU-US Data Privacy Framework adopted 2023-07-10; General Court dismissed T-553/23 on 2025-09-03; appeal C-703/25 P filed 2025-10-31, notice in OJ C/2025/6610 (page body empty on re-fetch 2026-12-04) | [Commission](https://commission.europa.eu/law/law-topic/data-protection/international-dimension-data-protection/eu-us-data-transfers_en) | GOV-02 | 3 months |
| CCPA thresholds: gross annual revenue over $25 million (indexed) or 100,000 residents | [oag.ca.gov](https://oag.ca.gov/privacy/ccpa), fetched 2026-12-04 | GOV-01 | 12 months |

## Legal Frame

| Instrument | Text relied on | Consequence | Rows |
|---|---|---|---|
| ePrivacy Art. 5(3) | information "clear and comprehensive" at consent | The page lists what is sent, why, to whom and how to refuse | GOV-01 |
| CCPA as amended | Global Privacy Control "must be honored" for sale or sharing | The page says "not sold, not shared". GPC defines no CLI channel | GOV-01 |
| GDPR Art. 11(2) | where the controller "is not in a position to identify the data subject", Arts. 15 to 20 "shall not apply except where the data subject ... provides additional information enabling his or her identification" | The id is that information, so deletion by id is answerable | GOV-05 |
| GDPR Art. 30(5), Art. 28(3) | the small-organisation exemption is lost where processing is "not occasional"; a processor needs a contract | A maintainer collector keeps a record of processing and signs a processor agreement | GOV-02 |
| GDPR Art. 88 (employment) | not read | UNVERIFIED (2026-12-04): whether a managed arming key is employee monitoring | GOV-04 |

## Source Lists

Run each locator from the repository that owns the thing it finds (the Collector config, the installers, the release job). A pathspec that lists nothing prints nothing: the control line of a block says what it must print.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# TEL-CRASH-01 static locator: remap, trim-paths and strip settings; a strip or trim-paths line alone is no pass; the last line prints "missing: remap-path-prefix" only when a non-test, non-vendor Cargo.toml exists and no remap setting does, which is a finding for a Rust tool that ships a crash reporter; read whether each remap hit is on the release build path
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.toml' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/.bazelrc' ':(glob)**/Justfile' ':(glob)**/*.sh' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -H -n -s -E -e 'remap-path-prefix' -e 'trim-paths' -e '-C ?strip' -e '^strip *=' -- > "${TMPDIR:-/tmp}/crash01.out"
cat "${TMPDIR:-/tmp}/crash01.out"
if git ls-files -z --cached --others --exclude-standard -- ':(glob)**/Cargo.toml' ':(exclude,icase,glob)**/*test*/**' ':(exclude,glob)**/fixtures/**' ':(exclude,glob)**/vendor/**' | grep -q .; then
  grep -q -F 'remap-path-prefix' "${TMPDIR:-/tmp}/crash01.out" || echo 'missing: remap-path-prefix'
fi
# TEL-CRASH-01 release, decisive: BIN is the binary built by the release job; prints 0
grep -c -F -e "$HOME" -e "$PWD" "${BIN:?set BIN to the release binary}"
# TEL-CRASH-02: an init site that lacks each setting; each command prints nothing; HAS skips comment and docstring lines that only document an init call
export HAS='^[[:space:]]*([^[:space:]>#*/][^#]*)?(sentry::init|sentry_sdk[.]init|Sentry[.]init|SentrySdk[.]Init|SentrySDK[.]start|SentryAndroid[.]init)'
sentry_files() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.tsx' ':(glob)**/*.js' ':(glob)**/*.mjs' ':(glob)**/*.cjs' ':(glob)**/*.vue' ':(glob)**/*.cs' ':(glob)**/*.kt' ':(glob)**/*.java' ':(glob)**/*.swift' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**'; }
sentry_files | LACKS='server_name|[sS]erverName' xargs -0 -r awk -f "$CHECKS"/file_gate.awk
sentry_files | LACKS='before_send|beforeSend|BeforeSend' xargs -0 -r awk -f "$CHECKS"/file_gate.awk
sentry_files | LACKS='data_collection|dataCollection|send_default_pii|sendDefaultPii|SendDefaultPii' xargs -0 -r awk -f "$CHECKS"/file_gate.awk
# TEL-CRASH-04: dump tool near an upload verb; symbol-file format names (FileFormat::, DifFormat) dropped; every hit is reviewed for a default-off upload
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.go' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.cs' ':(glob)**/*.toml' ':(exclude,glob)**/*test*' ':(exclude,glob)**/*spec*' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -H -n -s -i -E -e '(crashpad|breakpad|minidump|core_?dump).{0,60}(upload|attach|send|post|submit|dsn)' -e '(upload|attach|send|post|submit|dsn).{0,60}(crashpad|breakpad|minidump|core_?dump)' -- \
  | grep -v -E -e 'FileFormat::' -e 'DifFormat'
# TEL-CRASH-05 locator: path-prefix flags in release builds; read whether each language that ships a crash reporter has its flag
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.sh' ':(glob)**/*.csproj' ':(glob)**/Directory.Build.props' ':(glob)**/Makefile' ':(glob)**/CMakeLists.txt' ':(glob)**/Taskfile*' ':(glob)**/.goreleaser*' ':(exclude,glob)**/vendor/**' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -H -n -s -E -e '-trimpath' -e 'PathMap' -e 'DeterministicSourcePaths' -e 'fdebug-prefix-map' -e '/pathmap' --
```

## Crash Rows

TEL-PRIV-12 sets consent and payload. These rows add the build and the SDK specifics. Crash reports follow the runtime rules unchanged: interactive and offline means drop, with no spool (TEL-RUN-13), and any stored report holds the payload only, never headers or tokens (TEL-RUN-14).

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-CRASH-01 | Build every release binary with `--remap-path-prefix` for the workspace, `$CARGO_HOME` and the toolchain directory (`RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=$HOME/.cargo=/cargo --remap-path-prefix=$HOME/.rustup=/rustup"`). Do not use Cargo `trim-paths` on stable (unstable as of 2026-12). Stripping (`-C strip=symbols`) is optional and not a privacy control: a stripped build that reports frames sends addresses plus a build id and keeps the symbol file per release. | Measured on rustc 1.100.1: a plain build carries the builder's home path once and prints it in the panic line, and remapped and stripped builds carry it 0 times. Registry dependencies build from `~/.cargo/registry`, so the workspace prefix alone is not enough. | Decisive, on the binary the release job built: the release command in block TEL-CRASH-01 prints 0. The static locator lists remap, trim-paths and strip settings and prints `missing: remap-path-prefix` when a non-test Cargo.toml exists and no remap setting does, which fails a Rust tool that ships a crash reporter; any `trim-paths` hit fails on a stable build. | MUST |
| TEL-CRASH-02 | If a Sentry or Sentry-compatible SDK is used, set `server_name` to a constant, set `max_breadcrumbs` to 0, set the SDK's data-collection option explicitly with every category off (JS `dataCollection`; Python 3.x `data_collection` with `stack_frame_variables=False`), and on SDKs that predate that option keep `sendDefaultPii` or `send_default_pii` false. Replace the event in `before_send` with a newly built fixed-schema event. Pin the SDK version and re-read its data-collection defaults on every major upgrade. | On JS v11, and on v10 with `dataCollection` set, the defaults collect user info, headers, bodies and frame variables, so `send_default_pii=False` alone is insufficient. Python sets `server_name` to the hostname when unset (both read 2026-12-04). | See block TEL-CRASH-02: each of the three commands prints nothing. The lockfile pins the SDK, and the option keys match the pinned version's options page. | MUST |
| TEL-CRASH-03 | When no written crash-rate question needs a backend, write the crash report to a local file, print its path on stderr, and send nothing. The file holds the TEL-PRIV-12 fields plus what the user already saw on stderr, never environment values or credentials, and the message says "review before attaching". | No upload means no consent, no collector and no retention duty. rustc and human-panic do no automated error collection. Argued, not measured, as the better default. | Runtime: a forced panic under `strace -f -e trace=connect` shows 0 connections, stderr names a report path, and the file holds no canary from the environment. | CONSIDER |
| TEL-CRASH-04 | Never attach a minidump, core file or memory snapshot to an uploaded report by default. If one is ever needed, it sits behind its own switch and is processed and dropped server-side. | Minidumps carry thread stacks, and Sentry native stores them off by default. | See block TEL-CRASH-04: every hit is reviewed for a default-off upload. | SHOULD |
| TEL-CRASH-05 | Build every release binary of a tool that ships a crash or panic reporter with the builder's paths removed: Go `-trimpath -buildvcs=false`; C# `<PathMap>` with `<DeterministicSourcePaths>`; C++ `/pathmap` (MSVC) or `-fdebug-prefix-map` (GCC, Clang). Rust is TEL-CRASH-01. | Go embeds module and GOPATH paths in panic traces and build info unless built with `-trimpath`, and the other toolchains embed source paths in debug info. A path carries the builder's user name. UNVERIFIED (2026-12-04): per-toolchain leak size was not measured here. | See block TEL-CRASH-04, the TEL-CRASH-05 locator: it lists the flags in workflows, goreleaser files and project files; each release build of a crash-reporting tool has a hit. Decisive, on the binary the release job built: the release command in block TEL-CRASH-01 prints 0. | SHOULD |

## Governance Rows

```sh
# TEL-GOV-01 locator: PAGE is the telemetry page; the first command names it
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -l -i -s -e 'never collected' --
# TEL-GOV-01 items: prints each page item with no hit, nothing when complete; a missing page file prints "missing: page file"
test -f "${PAGE:?set PAGE to the page path}" || echo 'missing: page file'
awk -v P='never collected|retention|IP address|DO_NOT_TRACK|reset|crash|update check|schema.version|contact|not legal advice|not sold' 'BEGIN { n = split(P, a, "|") } { for (i = 1; i <= n; i++) if (tolower($0) ~ tolower(a[i])) h[i] = 1 } END { for (i = 1; i <= n; i++) if (!h[i]) print "missing: " a[i] }' "$PAGE"
# TEL-GOV-02 locator: default-endpoint constants, collector-looking URLs and vendor ingest hosts; reserved test hosts, comment lines and doc hosts dropped; read each remaining hit (a hit on a non-telemetry service endpoint, such as a warehouse `FABRIC_DEFAULT_ENDPOINT`, is read and passed; a PostHog hit can be site analytics, not product telemetry; a client for a vendor's own API, such as sentry.io in sentry-cli, is read-and-pass)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).claude/**' ':(glob)**/*.rs' ':(glob)**/*.go' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.js' ':(glob)**/*.cs' ':(exclude,glob)**/*test*' ':(exclude,glob)**/*.spec.*' ':(exclude,glob)**/tests/**' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/node_modules/**' ':(exclude,glob)**/examples/**' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -H -n -s -E -e 'DEFAULT_(OTLP_|TELEMETRY_)?ENDPOINT([^A-Za-z0-9_]|$)' -e '[A-Za-z_]*(TELEMETRY|ANALYTICS|TRACK|SPARROW|SEGMENT|BEACON)[A-Za-z_]*(URL|ENDPOINT|HOST)[A-Za-z_]*.{0,80}https?://' -e 'https?://[^" ]*(otel|ingest|telemetry|collector)[^" ]*' -e 'InstrumentationKey=' -e 'applicationinsights' -e 'dc[.]services[.]visualstudio' -e 'posthog' -e 'sentry[.]io' -- \
  | grep -v -E -e '[.](example|test|invalid|internal)([:/"]|$)' -e 'example[.](com|org|net)([:/"]|$)' -e 'localhost' -e '127[.]0[.]0[.]1' -e '\[::1\]' -e ':[0-9]+:[[:space:]]*(//|#([^[]|$)|[*]|/[*])' -e '(github[.]com|opentelemetry[.]io|aka[.]ms|docs[.]sentry[.]io)/' -e 'href='
# TEL-GOV-03 anchor: must print the usage schema version; OTLP schema_url and proto or JSON files are not it
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*telemetry*' ':(glob)**/*telemetry*/**' ':(glob)**/otel*' ':(glob)**/otel*/**' ':(glob)**/*otlp*' ':(glob)**/*otlp*/**' ':(exclude,glob)**/*.md' ':(exclude,glob)**/*.proto' ':(exclude,glob)**/*.json' ':(exclude,icase,glob)**/*test*' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -H -n -s -i -E -e '[.]schema[.]version' -e 'schema[._]version *[:=]' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-GOV-01 | Publish one telemetry page per tool (the template) with: (1) the exact field table, generated from or CI-checked against the attribute constants module; (2) the purpose per field; (3) the never-collected list (TEL-PRIV-09); (4) who runs the collector, retention and recipient, or "no default endpoint" (TEL-GOV-02); (5) IP handling (TEL-PRIV-15); (6) every off switch, including `DO_NOT_TRACK` and the managed key; (7) inspect mode (TEL-USE-09); (8) the id file path and reset (TEL-PRIV-05); (9) crash reporting and its own switch, or "no crash reporting"; (10) update checks and installers (TEL-USE-12, TEL-USE-13); (11) page version, schema version and date; (12) a contact; (13) a legal-basis paragraph naming jurisdiction and date and saying "not legal advice"; (14) "not sold, not shared". Items 1 to 6 and 14 are MUST; items 7 to 13 are SHOULD. | Items 1 to 6: consent needs "clear and comprehensive information" about what is sent, why, to whom and how to refuse. Item 14: CCPA says GPC "must be honored" for sale or sharing. Items 7 to 13 rest on exemplar practice (Homebrew, Next.js, dotnet and Go each publish most of them), hence SHOULD. An unchecked field table drifts from the code. | See block TEL-GOV-01: the second command prints each item with no hit and prints nothing when complete. A CI test comparing the page's field rows with the constants module is the lasting check. | MUST (1-6, 14); SHOULD (7-13) |
| TEL-GOV-02 | Name the controller on the page. With no compiled-in endpoint, say "no default endpoint; the collector's operator decides retention and is responsible for the data". With a default or maintainer-run endpoint, before it ships: publish operator, region and retention; enforce retention with a deletion job; keep a GDPR Art. 30 record; sign an Art. 28(3) agreement with any processor; prefer an EU-hosted or self-hosted collector, and with a US vendor record DPF certification or SCCs. | Legal duties attach to whoever runs the collector. Art. 30's small-organisation exemption is lost when processing is "not occasional", and continuous telemetry is not occasional. DPF survived T-553/23 (2025-09-03) and the appeal is pending. Retention numbers are policy, not statute (Homebrew keeps 365 days). | See block TEL-GOV-02 (locator): with no production hit the page says "no default endpoint"; with a hit the page has operator, region and retention lines and the governance doc links the Art. 30 record. | SHOULD |
| TEL-GOV-03 | Carry one integer attribute `<reverse-domain>.schema.version` (TEL-ATTR-04) on every usage record, starting at 1, and print the same number on the page and in any stored interactive consent record. Bump it on a removed key, a rename whose window has closed, a changed type, unit or meaning, and on any change of purpose, recipient or retention (a new key that serves a new purpose is a purpose change). Adding a key for a purpose the page already lists needs no bump, and updates the page's field table in the same change. Keep one golden payload per released version in the tool's tests, and a contract test that parses each golden payload plus one with an extra unknown key. A stored interactive consent with an older version stops sending and prints one notice until re-confirmed. Env-variable and config arming are standing operator instructions: they are not paused, and the changelog entry is their notice. | Information is owed at collection (GDPR Art. 13). Mixed client versions are permanent in a CLI fleet: with `service.version` alone every cross-version query needs a version-range table. OTLP/JSON receivers must ignore unknown field names, so additions are free on the wire. dotnet lists fields per SDK version. A "keys can be renamed in any minor release" policy defeats any consent the user gave. | See block TEL-GOV-03: must print the schema version in the telemetry code. A CI test records a hash of the constants module next to the page's schema version and fails on a change without a bump. Unit test: stored consent version below the compiled version gives 0 connections and one notice. | SHOULD |
| TEL-GOV-04 | Provide a machine-wide or managed config key and document the org-wide environment off switch (`DO_NOT_TRACK=1` or `TOOL_TELEMETRY=off`, never `OTEL_SDK_DISABLED=1`, per TEL-CFG-04). A managed or system source may always disarm. It may arm only toward an operator-named destination, never toward a maintainer default endpoint, and every user-side off source in TEL-USE-03 still wins over it. | VS Code's `TelemetryLevel` policy lowers the level fleet-wide and covers first-party and participating extensions. A lower-only rule fits a vendor collector. An operator arming its own fleet toward its own collector is the operator's processing. Employee-monitoring law (GDPR Art. 88) is unread: UNVERIFIED (2026-12-04). | Runtime: `checks/optout_matrix.py` with `--off` rows: managed off plus the user's `TOOL_TELEMETRY=1` gives 0 connections; managed on plus the user's `DO_NOT_TRACK=1` gives 0 connections; managed on with no operator endpoint gives 0 connections. | SHOULD |
| TEL-GOV-05 | When a maintainer-run collector exists, make deletion answerable by id: `TOOL telemetry id` prints the id, the page names where to send it, and the operator deletes rows by id within the published period. Opting out also deletes the local file (TEL-PRIV-05). | Art. 11(2): without "additional information enabling his or her identification" the controller cannot act on Arts. 15 to 20, and the id is that information. Art. 17(1)(b) gives erasure on withdrawal of consent. | Integration test: write a row for id X, run the documented deletion, and the store returns 0 rows for X. | SHOULD |

TEL-GOV-06 is retired, not reused.

## Ask the Owner

- Whether a default endpoint will ever ship. Until it does, TEL-GOV-02 and TEL-GOV-05 describe duties that belong to the operator, and the page says so.
- Whether adding a key for an existing purpose should re-prompt interactive consent. Until answered, it needs no bump (TEL-GOV-03).
- Whether a crash backend is wanted at all. Until a written crash-rate question exists, use the local file (TEL-CRASH-03).

## What Agents Get Wrong Here

1. **Crash text and stale SDK beliefs.** `str(exception)` or `panic_info.to_string()` as the crash reason; `sentry_sdk.init(dsn, send_default_pii=False)` believed private under the 2026 `dataCollection` defaults; the hostname as `server_name`; `cargo-features = ["trim-paths"]` on stable; no path remap (TEL-CRASH-01, 02, TEL-PRIV-12).
2. **Governance drift.** A field added without updating the page or bumping the schema version; "keys can change in any minor release"; a managed key that arms a vendor endpoint; an update check missing from the page (TEL-GOV-01, 03, 04, TEL-USE-13).
3. **A page that promises what the code does not do.** "Not sold", "no IP stored" or "no crash reporting" written without the check (TEL-GOV-01, 02).
