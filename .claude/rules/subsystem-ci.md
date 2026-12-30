---
paths:
  - .github/workflows/**
  - .github/actions/**
  - renovate.json
---

# CI Subsystem

GitHub Actions workflows for OCX build, test, lint, license, release.

## Verification tiers

Tier definitions, acceptance targets, `SUITE_FLOOR`, smoke tier → [subsystem-tests.md](./subsystem-tests.md) § Verification tiers, § Smoke Tier and Guards. This section = CI lane mapping only.

`verify-basic.yml`, `verify-deep.yml`, `claude.yml` belong to the conventions template ([ocx-sh/conventions](https://github.com/ocx-sh/conventions); first line of each says so; change via `task copier:update`, never hand edit). Their jobs run `ci:*` task aliases (`taskfiles/ci.taskfile.yml` holds each tier's membership); each has one `repo` job calling a workflow this repo owns, passing only `BAZEL_CACHE_WRITE_AUTH` by name. Everything below the template line is ours:

| Tier | Workflows | Fires on | Runs |
|---|---|---|---|
| **basic** | `verify-basic.yml` (`lint`, `test`, `build`, `docs`, `basic-gate`) → `basic-repo.yml` | every PR (drafts included), every push to `main`, `merge_group`, `workflow_dispatch` | `task ci:lint`, `ci:test`, `ci:build`, `ci:docs`; then `conventional-commits` (PRs), `scripts-tests` (decides inside whether `scripts/**` changed, never skipped), `sdk-floor` (`cargo +1.88 test -p ocx_sdk_consumer`: the generated Rust SDK compiled at the downstream SDK's declared `rust-version`), `unit-live-shells` (unit run again with nu, elvish, fish on PATH and `__OCX_TESTING_REQUIRE_LIVE_SHELLS` set, so parity arms cannot skip), `binaries`, `acceptance` (calls `acceptance.yml`), `smoke-acceptance`; then native smoke legs for Windows x64 and macOS arm64 only: `cross` (calls `cross.yml` for those two triples), `unit-native` (`needs: cross`, download and execute only), `acceptance-native` (calls `acceptance.yml` with `marker: smoke`, `shard-count: 1`, `no-docker: true`, `test/limits/<os>-smoke`). **Linux except those legs** (D5, split). `basic-gate` = the one required check |
| **deep** | `verify-deep.yml` (`deep`, `nightly-red`) → `deep-repo.yml` | nightly cron, `workflow_dispatch`, `workflow_call`, PR labelled `run-deep` | `task ci:deep`; then `cross` (`cross.yml`, all eight triples), `unit-native` (macOS, Windows; `needs: cross`; download and execute only), `acceptance-native` (`acceptance.yml` per OS: macOS arm64, Windows x64; `needs: cross`; `binary: artifact:test-bin-<target>`; 4 shards + merge against `test/limits/<os>/`; `no-docker: true`), `shell-activation-deep` (`shell-activation-deep.yml`), `launcher-blobs` (`launcher-blobs.yml`: each committed launcher blob started on its own runner), `satellite-verify`, `satellite-contract`, `index-conformance-drift`, `patch-latency` (builds the `dist` binary, runs `test/manual/patch-latency/` for the rule-set read rows; fails past the patch ADR's amended budget), `network-drives` (`needs: cross`; `test/manual/network-drive/run.py` as root on `ubuntu-24.04`: two clients on one NFS or SMB drive; result table in the job summary, a case that did not run reds) |
| **acceptance** | `acceptance.yml`, reusable | called by `basic-repo.yml` (Linux) and `deep-repo.yml` (macOS, Windows) | `plan` → `binary` (rebuilds `//crates/ocx_cli:ocx` for `binary: build`; only job holding the cache credential) → `shard` × `shard-count` (pytest on prebuilt binaries) → `merge` (`task test:accept:floor` over every shard's report, `LIMITS_DIR` from `limits-dir` input). `marker: smoke` selects smoke tier via `PYTEST_ADDOPTS=-m smoke` and needs its own `limits-dir` (full-suite floor would red it). `no-docker: true` starts no Docker service, exports `OCX_TEST_NO_DOCKER=1`, so `registry:2` and Sigstore tests skip with a `no docker:` reason; caller declares it, workflow never infers it from runner, Linux leaves it false. `toolchain-group: test` swaps the action's whole-project load for `pull -g` / `env -g` of that group (just `zot`): readiness legs whose `ocx.lock` lacks a default-tool leaf (macOS x64, Windows arm64) set it, because whole-project load exits 78 there |
| **cross** | `cross.yml`, reusable | called by `deep-repo.yml` (all eight triples) and `basic-repo.yml` with `targets: aarch64-apple-darwin x86_64-pc-windows-gnullvm`: variant S (split) of `plan_pr637_round2.md` D13, recorded as `CROSS_VARIANT` in the tests (B = deep only, A = all eight on every PR) | `plan` (`task cross:matrix`, matrix as JSON, narrowed to caller's `targets`) → one `cross` leg per triple |
| **readiness** | `release-readiness.yml`, `readiness-gate.yml` | `workflow_dispatch` of `release-readiness.yml` on the ref holding the `release: vX` commit; `readiness-gate.yml` is `workflow_call` from `release.yml` (dispatchable with a `sha`) | stamped `cross.yml` builds of all eight targets, `scan-binaries.yml`, `acceptance.yml` per platform on the release `ocx` (`release-binary: true`, `test/limits/<os>-release`), `shell-activation-deep.yml`, then GO/NO-GO verdict; gate asks `scripts/release_readiness_gate.py` for a green run of that exact SHA |
| **release** | `release.yml`, `backfill.yml`, `prune.yml`; actions `release-assets`, `release-ocx` | `workflow_dispatch` only, from `refs/heads/main` of ocx-sh/ocx (`release.yml` modes `release`, `candidate`, `dev`; `backfill.yml` signs and attests already published versions); `prune.yml` also runs daily (jobs `dev`, `canary`: prunes dev, pull request, canary builds of the CLI and the sdkgen package). Exception: `canary.yml` = `workflow_run` of a green `verify-basic` push run on main, dispatches `release.yml` with `mode=dev` on main | `plan` → `readiness` → `build` (`cross.yml` stamped) → `scan` → `publish` (sign, SBOM, cascade, self-verify) → `github-release` → `announce` → `prune` (release mode, candidates) → `post`; PR build adds `comment`; canary (dev on main) publishes to the release package, announces ephemeral rows, and also publishes and announces the sdkgen package under the same build tag (`post-sdkgen`, `announce-sdkgen`; `prune.yml:canary` has a leg per package); only `release.yml:publish`, `backfill.yml:backfill`, `sdkgen-publish.yml:sign` sign with `id-token: write` (`test_workflows.py`). Stamped builds get no remote-cache credential: `release.yml` and `release-readiness.yml` pass none; `cross.yml` passes write-auth only when not stamped |

- **Permission ceiling.** Template's `repo` job grants `contents: read`; a nested job asking for more fails the whole run at startup, checked statically (a job an `if:` would skip counts). Repo-owned workflows therefore publish test results as annotations + job summary (`mikepenz/action-junit-report`, `annotate_only: true`), never as check run or PR comment (one exception: `release.yml`'s `comment` job, top-level with `pull-requests: write`, not nested under a template job). `release-readiness.yml` grants each called job `contents: read` and passes `acceptance.yml` the cache secret by name (its `binary` job is skipped for `artifact:`). Nesting three deep at most (template's `verify-deep.yml` → `deep-repo.yml` → `cross.yml` or `acceptance.yml`; readiness calls `acceptance.yml` directly); GitHub allows ten on github.com, four on GitHub Enterprise Server ([reusing workflow configurations](https://docs.github.com/en/actions/sharing-automations/reusing-workflows)), so `deep-repo.yml` must not call a workflow that calls another.
- **Opt-in deep, accepted.** Push to `main` runs basic alone (D15); a PR runs deep only once someone adds `run-deep` or dispatches `verify-deep.yml --ref <branch>`. Until then a PR still compiles and runs `cfg(windows)` / `cfg(target_os = "macos")` arms for Windows x64 and macOS arm64 (basic tier's native unit and smoke legs) and nothing else off Linux: no other platform, no full multi-OS acceptance, no shell activation matrix. Nightly run and readiness gate (macOS and Windows suites on release bytes) are the safety net; red nightly opens the `nightly-red` issue. Agents and hex runs, `/hex-finalize` included, never dispatch it or add the label unprompted (owner, 2026-10-25): `verify-basic` is the PR gate; a `cfg(windows)` change gets the local Windows run instead (global CLAUDE.md § Windows checks). `.claude/tests/test_workflows.py` pins the trigger set, the `run-deep` guard on every deep job, `merge_group` on basic.
- **Observing it.** `gh run list --branch <branch>` on an unlabelled PR shows `verify-basic`, no `verify-deep`. After label or dispatch the run appears with event `pull_request` / `workflow_dispatch`.
- **Bazel gates.** `task verify` runs eight Bazel gates in two lanes. Seven sit in basic: `bazel:pin:check` → `bazel:build:nobuild` → `bazel:build:drift` → `bazel:tag:guard` → `bazel:lint` → `bazel:mod:check` in the template's `lint` job (through `ci:lint`), and `bazel:test:unit` (doctests included) in `test` (through `ci:test`). The eighth, `bazel:test:accept`, is `acceptance.yml`'s sharded run (`task test:accept:native`), replacing the cached `sh_test` fan-out in CI.
- **Cross is the one Linux compile.** `cross.yml` builds `ocx` for all eight triples (or caller's `targets`) on one Linux host; `unit-native` and `acceptance-native` shards, either tier, only download (`test_non_linux_jobs_only_download_and_execute`, `test_the_acceptance_shard_builds_nothing` reject a cargo, Bazel or Rust-toolchain step there). `needs:` names a whole matrix, so a native leg waits for the slowest cross leg. A leg with a unit-test bundle (macOS arm64, Windows x64, both tiers) builds binary, bundle and acceptance `test-bin/` in **one** `bazel build` (`task cross:build:bundle`, `scripts/test_bundle.py bundle --with-ocx --with-test-bin`): the crate chains overlap, where two steps ran serially. Same flags, same files at same paths (`target/cross/<t>/ocx*`, `unit-tests.tar.gz`, `test-bin/`).
- **`satellite-verify`** (`task satellite:verify --force`, ocx-mirror built against this tree) is **blocking**: no `continue-on-error`, so a red job reds the deep tier. Checks the mirror out on the branch named like this one, else its default branch. **`satellite-contract`** (`task satellite:contract --force`, ocx-mirror's acceptance suite against the ocx this tree builds, floored on 10 distinct passed `ocx_contract_site` site ids) is **blocking**.
- **`announce/**` branches (D10)**: a PR into `announce/**` gets basic like any other.
- **Claude responders.** Template's `claude.yml` reviews PRs and answers `@claude` comments on PRs read-only (`contents: read`); its issue handler (`contents: write`) takes only an `@claude` comment on an issue that is not a PR. `claude-write.yml` keeps the other write-capable responder (`contents: write`) for what the template does not take: an issue labelled `claude` or opened with `@claude`, and a comment holding `/claude-write` and no `@claude`. Only an org member or owner starts it. `test_claude_write_answers_only_what_the_template_responder_does_not` holds the split.
- **Hand-written workflows add no zizmor finding.** `.github/zizmor.yml` ignores no workflow; fix a finding in the file or ignore it inline with its reason (`notify-discord.yml`'s and `canary.yml`'s `workflow_run` triggers are the two).

### Release provenance scan (`adr_test_speed_tiers.md` C-PROV, D1)

A test build (`--features ocx/__testing` under cargo; `crates/ocx_cli/BUILD.bazel`'s `_TESTING_PROVENANCE` for the Bazel-built acceptance binary, since Bazel never runs `build.rs`) bakes fixed placeholder provenance into `ocx`; nothing carrying it may ship. `scripts/release_provenance_check.py` modes: `--scan --min-files <n>` byte-scans every downloaded binary for placeholder markers, floored on binary count so an empty download cannot pass; `--exec` runs the one binary native to the runner and asserts its `version` report carries release provenance; `--link` (run by `scan-binaries.yml`) runs `readelf` over every Linux binary, fails on a `GLIBC_` version above `GLIBC_FLOOR` or a `NEEDED` library off `NEEDED_ALLOWED`.

- **`scan-binaries.yml`** (reusable `workflow_call`) = the one implementation. `release.yml` calls it as `scan` over archives `release_assets.py` assembled; `publish` `needs` it, so a scan that never ran cannot publish. The job has no job-level `if:` and no `continue-on-error`, on purpose: a skip would be indistinguishable from a scan.
- **`cross.yml`** does not scan: its binaries are Bazel cross-builds carrying `__testing` placeholder provenance unless stamped, so an unstamped scan could only red, and a second release-profile compile to scan is the cost the restructure removed. `scan-binaries.yml` (every `release.yml` mode, and the readiness run) is the scan (ADR Amendment AM-2, superseded on this point).
- **`publish`** (`release.yml`) runs `--exec` on the musl `ocx` it installs as its own check, after `scan-binaries.yml`'s byte scan covered every target.
- **Schema artifact**: `acceptance.yml`'s `binary` job runs `task schema:generate`, uploads it beside the binaries; `shard` jobs download it into `website/src/public/schemas/metadata`.

## Design Principles

### 1. Taskfile is the single source of truth

Every check a dev runs locally MUST be a Taskfile task. CI calls the task, not the raw command. Kills drift between local + CI.

```yaml
# CORRECT
- name: Clippy
  run: task rust:clippy:check

# WRONG — will drift from taskfile
- name: Clippy
  run: cargo clippy --workspace --locked -- -D warnings
```

Raw commands in CI OK only for CI-only glue (artifact paths, GitHub annotations, `${{ steps.*.outcome }}`).

**Merge rule**: CI + Taskfile diverge → adopt stricter flags in Taskfile, CI calls task.

### 2. Minimize duplication via composite actions

| Scope | Mechanism | When |
|-------|-----------|------|
| Steps within a job | Taskfile task | Same steps used locally and in CI |
| Steps across jobs in one workflow | Composite action (`.github/actions/*/action.yml`) | Setup sequences (checkout + toolchain + cache) |
| Jobs across workflows | Reusable workflow (`workflow_call`) | Shared CI pipeline patterns |

### 3. Never let lint block test results

Test results > lint results. Pattern: `continue-on-error: true` on linters + final gate step.

```yaml
- name: Check formatting
  id: fmt
  run: task rust:format:check
  continue-on-error: true

- name: Clippy
  id: clippy
  run: task rust:clippy:check
  continue-on-error: true

- name: Build
  run: task rust:build

- name: Test
  run: task rust:test:unit -- --profile ci

- name: Publish Test Results
  if: ${{ !cancelled() }}
  uses: mikepenz/action-junit-report@SHA
  with:
    report_paths: target/reports/junit/*.xml
    annotate_only: true

- name: Check lint results
  if: ${{ !cancelled() }}
  run: |
    if [[ "${{ steps.fmt.outcome }}" == "failure" || "${{ steps.clippy.outcome }}" == "failure" ]]; then
      echo "::error::Lint checks failed"
      exit 1
    fi
```

### 4. Share artifacts, don't rebuild

Build binary **once** in smoke job, upload with `compression-level: 0` and `retention-days: 1`. Downstream jobs `download-artifact`, not rebuild.

A rerun repeats its job's uploads, and `upload-artifact` refuses a name the run already holds: every upload reachable from `release-readiness.yml` sets `overwrite: true` (`test_every_upload_the_readiness_run_reaches_replaces_its_own_earlier_copy`).

### 5. Security

- **SHA-pin every action** — `uses: owner/action@<full-sha>  # vX.Y.Z`. Includes first-party actions (`ocx-sh/setup-ocx`): no floating-major carve-out. `release.yml` is hand-written, pinned like the rest.
- **Keep pins fresh automatically** — **Renovate** (`renovate.json`, replaces Dependabot). (ocx-mirror pipeline templates and their customManager moved to ocx-sh/ocx-mirror.)
- **Minimal permissions** — declare at workflow level, elevate per-job
- **No secrets in `run:` steps** — use `env:` intermediary to block script injection
- **OIDC for cloud auth** — not static credentials
- **No self-hosted runners for public repos**

### 6. Concurrency

Every workflow:

```yaml
concurrency:
  group: ${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}
```

A workflow with a `merge_group` trigger prefixes `!startsWith(github.ref, 'refs/heads/gh-readonly-queue/') &&` (see `verify-basic.yml`, whose `cancel-in-progress` is `github.event_name == 'pull_request'`, same end): the queue treats a cancelled run as a failed check.

### 7. Lint workflows with actionlint

Workflow YAML linted by [actionlint](https://github.com/rhysd/actionlint) (toolchain via `ocx.toml`). Local + CI gate = `task ci:actionlint`; template's `lint` job runs it on push + PR through `task workflows:lint` (actionlint + zizmor, pinned in `taskfiles/baseline.taskfile.yml`). actionlint catches invalid contexts (e.g. `matrix` on a step's `shell:` key), unpinned/typo'd expressions, and runs shellcheck over `run:` scripts. Embedded shellcheck severity floor = `--severity=warning` (`SHELLCHECK_OPTS` in the task), matching `shell:shellcheck`; info/style findings not gated.

## Bazel remote cache

Decision: [`adr_bazel_build_adoption.md`](../artifacts/adr_bazel_build_adoption.md) § Cache staging rulings 5, 5a, 5b (amended 2026-10-22, [#638](https://github.com/ocx-sh/ocx/issues/638)).

- **Every lane holding secret `BAZEL_CACHE_WRITE_AUTH` writes**: same-repo PRs, merge queue, `main`, dispatch, schedule. A fork PR gets no secrets: holds none, writes no rc file, builds with `--disk_cache` only.
- **`.github/actions/bazel-cache-rc` has one mode.** With `write-auth` it writes `$RUNNER_TEMP/bazel-cache.rc` (0600: `--credential_helper` to the 0700 helper, plus `--remote_upload_local_results=true`); empty input writes no file. Callers pass `write-auth: ${{ secrets.BAZEL_CACHE_WRITE_AUTH }}` unconditionally: no event predicate, no step-level `if:` on the writer. Cleanup stays under `if: always()`. A job holding the credential fetches every `ocx package env|pull|install|exec` package as `<tag>@sha256:<index digest>`: what it fetches runs beside the rc.
- **The upload grant lives in that rc, never on a step.** `--bazelrc` loads after `.bazelrc`, whose `=false` stays the default. Root `taskfile.yml` holds the one `CACHE_RC` var; every `ocx exec bazel -- bazel` line passes it.
- **No CI read credential** (`BAZEL_CACHE_READ_AUTH` and `read-auth` retired). Reads are still 401 without a credential, so the developer-side read credential (`~/.bazelrc`, `task bazel:doctor`) stays.
- **A reusable workflow holding a cache step declares the secret `required: false`; its caller passes it by name** (`basic-repo.yml`, `deep-repo.yml`, `acceptance.yml`, `cross.yml`), never `secrets: inherit`. Template's `bazel-cache: trusted` setup step is the same writer under the name `cache-write-auth` and owns its credential's lifetime; the repo action's cleanup duty applies to `bazel-cache-rc` only. `.claude/tests/test_workflows.py` holds all of this.

## Test telemetry

Every unit and acceptance run, CI and developer machine, pushes its JUnit report to `https://otel.ocx.sh` as OTLP traces, so Grafana can name the tests accumulating the most wall clock. One converter, `junit2otlp` 0.1.2, on both routes: composite action `.github/actions/test-telemetry` in CI, `telemetry:push` task locally.

The Bazel build lane pushes to the same collector under its own service name and a different transport: § Build telemetry below. Everything from here to it is the JUnit half.

**What is pushed.** Resource `service.name=ocx-tests`. Span attributes on every span: `ocx.suite` (`unit` / `acceptance` / `smoke`), `ocx.source` (`ci` / `local`), `ocx.os`, `ocx.git.sha`, `ocx.git.branch`, `ocx.ci.run_id`, `ocx.ci.job` (CI only), `host.name` (runner name, or hostname locally). The tool adds `tests.case.duration` and `tests.suite.duration` in **milliseconds**, plus `code.function`, `tests.case.classname`, `tests.case.status`. `OTEL_RESOURCE_ATTRIBUTES` is not read, so none of these can move onto the resource without patching the tool.

**Three properties that decide how this is read and wired** (measured against a local collector):

- **Span's own duration is not the test's.** Each test span is created and ended in the same instant (under a microsecond); the real figure is the `tests.case.duration` attribute. A dashboard aggregating span duration reports nothing.
- **Exit status says nothing.** Export errors go through the OTel error handler, so a push landing nowhere still exits 0 (three `traces export: ... connection error` lines and `$? == 0`). Both routes grep the tool's output for `traces export:` and warn; neither trusts the status.
- **Endpoint must carry a scheme.** The tool builds `otlptracegrpc` (no HTTP exporter) and the Go SDK reads the endpoint as a URL: `https://otel.ocx.sh:443` selects TLS, `http://` plaintext, bare `host:port` fails with `dns resolver: missing address`. It also always builds a metric exporter (`OTEL_METRICS_EXPORTER` not read); with no metrics receiver that logs one `Unimplemented` per push, non-retryable, no measurable time.

**Two defaults would each lose data quietly, so neither route feeds the tool a report as written.** Both are handled in the same few lines of both routes; both were found by counting spans, since the tool reported success.

- **1 MB-per-line stdin scanner vs producers emitting one line.** The acceptance report is a single 545,175-byte line; past the ceiling junit2otlp exits 1 with `bufio.Scanner: token too long` and pushes nothing. Both routes re-emit the document with `xml.dom.minidom.toprettyxml` first, dropping the longest line under a kilobyte at any suite size. Whitespace between elements is ignorable in XML, so the parsed document is the same: measured, the 3,819-case acceptance report yields exactly 3,821 spans (one run, one suite, one per `<testcase>`), the 8,215-case unit report exactly 8,250.
- **2,048-span export queue vs reports an order of magnitude larger.** junit2otlp builds a `BatchSpanProcessor` and never sets a queue size, so the OTel SDK default applies; a span enqueued above it drops with no log line, no error, exit 0. At default the unit report landed **2,560 of 8,250 spans**; with `OTEL_BSP_MAX_QUEUE_SIZE` set, all 8,250. Both routes size it from the report being pushed (`cases + 1024`). `--batch-size 512` is set beside it: default 10 makes the unit report 825 gRPC round trips instead of 17, and one run at default lost a contiguous batch of exactly ten spans mid-report, unreproducibly, nothing logged.

Nextest's report needs neither (8,286 lines, 242-byte maximum) but takes both: routes do not branch on producer.

**No in-band way to notice the next such loss.** `tests.suite.total` looks like a count a query could check a run against; in v0.1.2 it is a metric name passed once to `createIntCounter`, never placed on a span (only `tests.suite.*` keys on any span: `duration`, `suitename`, `systemerr`, `systemout`). Nothing a span carries declares how many were meant to arrive, so a short run is a smaller believable number, not a gap. Check a count by holding Tempo's span count against the report's `<testcase>` count, from outside.

**Auth** = nginx basic auth. Header value (`Basic <base64 of ci:password>`) lives in org secret `OTEL_OTLP_AUTH`, reaches the tool as `OTEL_EXPORTER_OTLP_HEADERS`. Caller passes it as the action's `auth` input, never as a job `env:` (every other step of the job, the code under test included, would read it); `test_workflows.py` holds that. A step `if:` cannot read `secrets`, so no caller gates on it: the action pushes nothing on an empty value (fork PR, which gets no secrets). Every push step is `continue-on-error: true` with `timeout-minutes: 5`: telemetry never decides a job. They run under `if: ${{ !cancelled() }}`, so a red suite pushes its timings too.

Wired after the JUnit-producing step of `deep-repo.yml`'s `unit-native` job (macOS, Windows), `acceptance.yml`'s `merge` job and `basic-repo.yml`'s `smoke-acceptance` job, and by the template's setup action (`report:`, second run under `if: always()`) in its `test` and `deep` jobs.

**Which file each lane pushes** (the Bazel swap changed two). macOS and Windows push `target/cross/unit-junit.xml` (bundle runner's report). Linux unit lane (template's `test` job, through `ci:test`) pushes `target/reports/junit/unit.xml`, a copy of `target/bazel/junit.xml` that `task bazel:test:unit` writes off the same `test.log` files its floor reads. Acceptance lane pushes merged shard reports (`accept-junit/*.xml`). **Never `bazel-testlogs/**/test.xml` for the Rust half**: Bazel synthesises it with one `<testcase>` per *target*, so it cannot name a single `#[test]`; measured on a deliberately failed case, the failing fn appears only inside the testsuite-level `system-out`, which neither `publish-unit-test-result-action` nor `junit2otlp` reads. Acceptance targets are the opposite case, their `test.xml` published as written: their runner passes `--junit-xml=$XML_OUTPUT_FILE`, so pytest writes a real per-case report. Same asymmetry decides the annotations `mikepenz/action-junit-report` renders.

**Enabling it locally** (off by default, silently: no endpoint and no binary = no output, no failure):

1. Install `junit2otlp` 0.1.2 onto `PATH` from the [release tarball](https://github.com/mdelapenya/junit2otlp/releases/tag/v0.1.2) for your platform.
2. Write `~/.config/ocx-telemetry/env`, **mode 600** (holds a password), with `OTEL_EXPORTER_OTLP_ENDPOINT` and `OTEL_EXPORTER_OTLP_HEADERS`. `taskfiles/telemetry.taskfile.yml` sources it itself, so it works from a shell that has not loaded it.

`task verify` then pushes: `rust:test:unit` reads `target/nextest/default/junit.xml` (`[profile.default.junit]` in `.config/nextest.toml`); pytest legs read `test/results/junit.xml` / `junit-smoke.xml`, written on every run, not only when CI passes the flag (a report produced only under a CI-supplied argument is one no local run has).

### Build telemetry (the Bazel half)

Same collector, **different credential scope, service and transport** (plan_bazel_build_adoption.md C-019, S-013). Reader = `scripts/bep_to_otlp.py`; its tests (`scripts/tests/test_bep_to_otlp.py`) run under `task scripts:verify` and prove its red states. No check count quoted here: it moves with every proof added, and a number this file cannot re-measure goes stale silently.

- **What is pushed.** Resource `service.name=bazel-build`, not `ocx-tests`; the Grafana dashboard `bazel-build.json` in `server-hetzner1` (WP-27) filters on that string and blanks to *no data* if it changes. Per Bazel invocation: one `summary` span carrying the target count the reader actually read, plus one `target` span per `TargetComplete`, discriminated by `span.bazel.kind`. S-013 = divergence panel: **Tempo span count == BEP target count** (+1 for summary).
- **OTLP over HTTP/JSON, not gRPC.** nginx on otel.ocx.sh proxies `location /v1/` to `tempo:4318` and calls that the primary path; the gRPC location exists only because junit2otlp has no other transport. Serialiser = stdlib `json`, transport = stdlib `urllib`, and **the queue-drop budget dominating the JUnit half does not exist here**: the POST is synchronous, the response is read. The one surviving drop vector is the server's `partialSuccess.rejectedSpans`, checked on every request. One endpoint value serves both halves: reader appends `/v1/traces` to the same base.
- **Redirects refused, never followed.** `urlopen`'s default handler rebuilds a redirected request and strips only *content* headers, so `Authorization` would survive across origins (CWE-200). OTLP/HTTP defines no redirect, so refusing loses nothing.
- **Read surface = field allowlist, not event allowlist.** `BuildStarted` is the only carrier of the invocation id, and `BuildStarted.optionsDescription` holds the fully expanded option string, `--remote_cache=…` and all. `READ_FIELDS` is therefore per field; `prove_no_secret` asserts it against a credential planted in every committed fixture.
- **Where it runs, where the stream lives.** Inside `bazel:build:nobuild`, **the only one of the four BEP producers (with `bazel:test:unit`, `rust:clippy:check`, `rust:doc:ratchet`) whose stream is exported**, as the `task telemetry:bazel` item at its tail, CI and locally alike. No workflow has a push step for it; the task exports when `OTEL_EXPORTER_OTLP_ENDPOINT` and the headers are in its environment. Template's `lint` job (through `ci:lint`) passes the setup action no `otel-auth`, so CI exports nothing from this half until it does (a conventions-side change). `--nobuild` stops after analysis and still emits one `targetCompleted` per target. **The stream never touches the checkout.** Bazel serialises the whole client environment and every rc-file flag value into it: measured, 276 `--client_env` entries including `AWS_SECRET_ACCESS_KEY` with its value, plus nine `--remote_header=authorization=Basic …`. It was `target/bep.json`, mode 0644, inside the tree `Swatinem/rust-cache` saves on a push to `main`; it is now a `mktemp -d` removed by a `defer:` that runs whether build, floor or export failed. A scanner keyed on `--client_env=` finds none of it (BEP is proto3 JSON; the literal on disk is `--client_env=`); `bep_persistence_findings` and `prove_bep_not_persisted` are the reader and its red/green.
- **No composite action, no workflow step, deliberately.** Reader is python3 + stdlib: no binary to download, no digest to pin (the reason sibling `test-telemetry` is a composite action). A step of its own would need the BEP to outlive the build step that wrote it, which this half must not allow; the taskfile item runs the same two lines in both lanes.
- **Credential is process-scoped on this half.** The task reads `OTEL_EXPORTER_OTLP_HEADERS` from its own environment. Template's setup action exports it job-wide through `$GITHUB_ENV` when `otel-auth` is passed, so every process of such a job inherits it: how a credential first reached a BEP, and why the stream never touches the checkout.
- **Floor = `CRATES_RULE_TARGETS`, the script's default; no lane raises it.** It is a *reader* floor, separating "reader parsed nothing" from "build was clean"; The constants live in `scripts/bazel_gate_proofs.py` (re-asserted by `prove_counts`); a spelled count here would be a second copy that nothing re-measures. Tighter reads of the same graph block two steps away: `bazel:build:drift` floors at `DRIFT_TARGET_FLOOR`, `bazel:tag:guard` at the stage 4 entry of `STAGE_FLOORS` (its default stage).
- **What blocks, what does not.** `bazel:build:nobuild` floors on the BEP it writes and **blocks**: a dropped `--build_event_json_file` is a defect in this tree, and the failure mode prevented is an export reporting success while delivering nothing. The push itself never blocks (`continue-on-error: true`, `timeout-minutes: 5`, local task exits 0 after printing the failure): a collector outage is no defect in this tree. **The only sanctioned silent exit is an unset endpoint**; every other path = one line on stderr and, in CI, a red step.

## Cost Factors

| Factor | Impact | Guidance |
|--------|--------|----------|
| **Job count** | 1 min minimum per job + ~8s startup | Combine short steps; split only when parallelism saves wall-clock |
| **Runner OS** | Linux $0.006, Windows $0.010, macOS $0.062 per min | Linux default; gate macOS/Windows behind Linux passing |
| **Artifact retention** | $0.008/GB/day; default 90 days | `retention-days: 1` inter-job, `7` debugging |
| **Cache** | 10 GB free, $0.07/GiB/month overage | `Swatinem/rust-cache` + `save-if: github.ref == 'refs/heads/main'` |
| **Duplicate builds** | A full Rust release build = 5-15 min | Share binaries via upload/download-artifact |
| **Matrix breadth** | N entries = N x job cost | `fail-fast: true` default |

Rust env to cut build time:

```yaml
env:
  CARGO_INCREMENTAL: "0"
  CARGO_PROFILE_TEST_DEBUG: "0"
```

## Recommended Actions (2026)

| Action | Version | Purpose |
|--------|---------|---------|
| `actions/checkout` | v6 | Repository checkout |
| `actions/upload-artifact` | v7 | Share files between jobs |
| `actions/download-artifact` | v8 | Receive shared files |
| `actions/cache` | v4 | Dependency caching |
| `actions-rust-lang/setup-rust-toolchain` | v1 | Toolchain + cache + matchers |
| `Swatinem/rust-cache` | v2 | Cargo/target caching (standalone) |
| `taiki-e/install-action` | v2 | Install cargo tools (nextest, llvm-cov) |
| `mikepenz/action-junit-report` | v6 | JUnit → annotations and job summary (`annotate_only: true` needs no `checks: write`) |
| `github/codeql-action/upload-sarif` | v3 | SARIF → Security tab |
| `codecov/codecov-action` | v5 | Coverage reporting |
| `go-task/setup-task` | v2 | Install Taskfile runner |
| `astral-sh/setup-uv` | v8 | Install uv (Python) |
| `softprops/action-gh-release` | v2 | Create GitHub Releases |
| `aquasecurity/trivy-action` | v0.33 | Vulnerability scanning |
| `actions/attest-build-provenance` | v2 | SLSA Build Level 2 attestation |

No deprecated v3 artifact/cache actions. No `actions-rs/*`. Require Node 24+ runtime.

## Review Checklist

- [ ] Taskfile wrapping — every check callable via `task <name>`
- [ ] No command duplication — CI calls tasks, not raw commands
- [ ] Composite actions — repeated setup sequences extracted
- [ ] SHA pinning — every `uses:` has full commit SHA + version comment
- [ ] Permissions — explicit, minimal, at workflow and/or job level
- [ ] Concurrency — group + `cancel-in-progress` on non-main
- [ ] Cost check — no unnecessary `--release`; short artifact retention
- [ ] Annotations — problem matchers on; test results with `if: !cancelled()`
- [ ] Lint doesn't block tests — `continue-on-error` + final gate
- [ ] Artifact sharing — binary built once; downstream jobs skip rebuild
- [ ] Caching — `Swatinem/rust-cache` or equivalent; `CARGO_INCREMENTAL=0`
- [ ] No deprecated actions

## Authoring Workflow

Creating, modifying, auditing a GitHub Actions workflow:

1. **Research** — Glob `.github/workflows/*.yml`, read existing structure. Read Taskfile for checks already having task definitions. Check action versions for deprecation; verify Node 24+ runtime.
2. **Cost analysis** — Estimate per-run cost via Cost Factors table. Document estimate in PR description.
3. **Design** — Apply Design Principles.
4. **Review** — Walk Review Checklist before merge.

### Tool Preferences

- **GitHub MCP** — `mcp__github__list_workflow_runs`, `get_workflow_run`, `get_workflow_run_logs` for structured run inspection. Fallback: `gh run list`, `gh run view`, `gh run view --log`.
- **`gh workflow run <name>`** — manual dispatch (no MCP parity yet).
- **WebFetch** — GitHub Actions changelog and deprecation notices.

### Handoffs

- To Builder — Taskfile changes needed by CI (Taskfile = source of truth)
- To Security Auditor — supply chain or permission review on new workflows

## Launcher Build Workflow (`launcher-build.yml`, display name "Launcher Build")

Cross-builds the `ocx_shim` launcher for six targets (`{x86_64,aarch64}-{unknown-linux-musl,apple-darwin,pc-windows-gnullvm}`) on Linux runners via `cargo-zigbuild`: Zig bundles its own clang/lld/libc, so no Microsoft SDK manifest is fetched. The one launcher program starts every record kind (`direct`, `package`, `deferred`, `toolchain`; `NAME.launch`) on all six targets. Design authority: `.claude/artifacts/adr_shim_hermetic_zigbuild.md` (addendum 2), `adr_unified_launcher.md`.

### Structure

| Job | Runner | Purpose |
|-----|--------|---------|
| `gate` | `ubuntu-latest` | Host-runnable shim + launcher spec tests (`cargo nextest run -p ocx_shim -p ocx_store -p ocx_package_manager --locked`: `ocx_store` owns the committed blob, `ocx_package_manager` owns the launcher spec; nextest comes from `taiki-e/install-action`, the toolchain action does not ship it). Every other job carries `needs: gate`. |
| `build` (matrix) | `ubuntu-latest` | Per-target `task rust:shim:build TARGET=${{ matrix.target }}` (six legs), then blob validation (image magic per format, size budget of 640 KiB per blob (V-L57), `LC_CODE_SIGNATURE` on aarch64-apple-darwin), SLSA attestation, artifact upload. `fail-fast: false` so one target's status never masks another's. |
| `acceptance-windows` ("Windows Acceptance (launcher)") | `windows-latest` | Native `cargo build -p ocx_shim --locked`, then `uv run pytest tests/test_windows_shim.py tests/test_trampoline_exec.py` with `OCX_SHIM_BINARY` set (the only job that sets it; deep Windows acceptance shard has no `rustc`, which `build_recorder` needs, so the module skips there). A change to the launcher writer (`crates/ocx_package_manager/src/launcher*`) fires the workflow through its `paths:` lists; the recency gate's source list stays the launcher program inputs. Registry-independent (`OCX_TESTS_NO_REGISTRY=1`): `registry:2` fixture is Linux-only. Without this job the module is green-by-skip. |
| `native-blobs` | each blob's own runner | Calls `launcher-blobs.yml`: committed blobs, not a fresh build, started natively (below). |

### Key design points

- **Gate is provenance, not byte-equality.** The "Validate committed shim blob (provenance model)" step asserts three things about the committed blob under `crates/ocx_store/src/shims/`: image magic for the target (PE, ELF or Mach-O); size within the `SHIM_SIZE_BUDGET` it greps out of `crates/ocx_store/src/shim.rs`; `sha256` equal to that file's per-target `RECORDED_SHA256` row. This step compares no bytes against the fresh build: the gnullvm PE link embeds a per-link build id, so two runs of one pinned toolchain differ (ADR addendum 2). Drift control = SHA canary paired with the workflow's `paths:` filters, whose two lists in `launcher-build.yml` are the one home of the watched set. Freshness = two steps at the end of each `build` leg, after the refresh artifact uploads: a blob older than the last commit under `crates/ocx_shim/` or `crates/ocx_launch/`, or to `crates/ocx_store/src/shim_inputs.sha256`, reds unless this run's fresh build is byte-identical to the committed blob (a leg that links reproducibly, where git cannot record a no-change re-cut); and `task rust:shim:inputs:check` reds when the digest `scripts/shim_inputs.py` takes over every other input differs from that file. Its docstring lists the inputs; a path dependency or a `[patch]` entry in the launcher's closure is refused. Workspace-member versions are not inputs, so a release bump needs no re-cut.
- **Committed bytes run natively.** `native-blobs` (`needs: gate`) and deep `launcher-blobs` both call `launcher-blobs.yml`: one leg per blob on that blob's own runner (`ubuntu-24.04`, `ubuntu-24.04-arm`, `macos-15-intel`, `macos-latest`, `windows-latest`, `windows-11-arm`), installing and building nothing. `scripts/launcher_blob_check.sh` lays out a vendored directory by hand and runs, per record kind, `no_record`, `old_sidecar` (a first-run `.direct` file is no record), `malformed_record` (the refusals, 78), `direct_starts_child`, on POSIX `direct_args_env_exit` (baked arguments, expanded environment, exit status), and the home kinds `package`, `deferred`, `toolchain_project` (record names the stub `ocx`), `toolchain_global` (PATH walk finds it) against a stub `ocx` printing its argv. On `aarch64-apple-darwin` it adds `signature` (`codesign --verify` on the blob and on a one-byte-changed copy), `signed_copies_start` (V-L36), `quarantine_start` (reported only). Reds when fewer cases ran than the target owes (8, plus 1 on POSIX, plus 3 on Apple silicon; `quarantine_start` counts toward none). `task rust:shim:blob:check TARGET=<triple>` = local form.
- **SLSA attestation** via `actions/attest-build-provenance` signs the *committed* blob (Sigstore/Rekor). The fresh binary uploads as `ocx-shim-fresh-<target>` **before** the validation step and `if: !cancelled()`: that artifact is the refresh source.
- **Whole toolchain pinned.** `rust-toolchain.toml` pins rustc 1.95.0 and the gnullvm targets (matrix leg adds its own musl or darwin target); `install:cargo-zigbuild` pins cargo-zigbuild 0.22.3; the workflow pins `ZIG_VERSION: 0.16.0` with a `ZIG_SHA256` the download is checked against. Zig's version changes emitted bytes: bump it deliberately in a blob-refresh PR, never incidentally. The `shim` profile (`opt-level="z"`, `lto`, `codegen-units=1`, `panic="abort"`, `strip="symbols"`) is a size control, not a reproducibility one.
- **`RUSTFLAGS` goes on the command line, never in task `env:`.** go-task's task-level `env:` loses to an inherited variable and `setup-rust-toolchain` exports `RUSTFLAGS`, which left the former `-Clink-arg=/Brepro` inert in CI for every blob ever shipped while breaking clean dev shells (`zig cc` rejects the MSVC flag). `shim:build` prefixes `RUSTFLAGS=` on the `cargo zigbuild` line, carrying the `--remap-path-prefix` that keeps a dev box's rust-src `$HOME` paths out of the blob.
- **Gate-before-matrix** = Cost Factors rule ("gate macOS/Windows behind Linux passing"), not § "Never let lint block test results".
- **Signing is Phase 2.** The workflow does NOT sign. Authenticode signing via SignPath Foundation is a documented follow-on (ADR § Out of Implementation Scope, workflow header and trailing comments). Do not add a signing step without the Phase-2 prerequisites.

### Refresh flow (updating the committed blob)

Canonical procedure: `crates/ocx_store/src/shim.rs` module docs. In a dedicated PR:

1. `task rust:shim:build TARGET=<triple>` for each of six targets, or download the `ocx-shim-fresh-<target>` artifact from a CI run (a dev box may lack a usable Zig).
2. Copy each `target/<triple>/shim/ocx-shim[.exe]` to `crates/ocx_store/src/shims/ocx-shim-<triple>[.exe]`.
3. A refresh changes launcher generation `G` (blob hash is one input), so every home writes new launcher directories at next use. Record each blob's `sha256sum` in the matching per-target `RECORDED_SHA256` row in `crates/ocx_store/src/shim.rs` (in its tests module; blob and constant move together, or the canary reds), and write `python3 scripts/shim_inputs.py --print` to `crates/ocx_store/src/shim_inputs.sha256`.

## Windows & macOS Coverage — what each gate compiles

`cfg(windows)` and `cfg(target_os = "macos")` code is invisible to a host (Linux) build, so the coverage boundary is easy to overstate. Today:

| Gate | Platform scope |
|---|---|
| `task verify` (root) | **No Windows or macOS leg.** `.verify:lint` runs `rust:format:check` directly, not `rust:verify`, and `.verify:build-test`'s `rust:clippy:check` is a Linux-only Bazel pass (`platforms: [linux]`), so a macOS or Windows `task verify` runs no clippy. |
| `task rust:verify` → `check:windows-cfg` | `cargo check -p ocx_shim --locked --all-targets --target {x86_64,aarch64}-pc-windows-msvc`: **`ocx_shim` only**, deliberately scoped in `taskfiles/rust.taskfile.yml`. It type-checks none of the other crates' `cfg(windows)` arms (`ocx_config/src/env.rs::pathext`, `ocx_setup/src/session_path/windows.rs`, `ocx_package_manager/src/launcher/generate.rs`, `ocx_package_manager/src/tasks/render_toolchain.rs`). No equivalent check exists for `cfg(target_os = "macos")`. |
| `task rust:check:windows` | Whole-workspace `cargo xwin check` for both MSVC targets in Docker: covers those Windows arms, but opt-in: no task chain and no workflow invokes it. No macOS counterpart. |
| `verify-basic.yml` and `basic-repo.yml` | **Two native legs, nothing else off Linux** (D5, pinned by `test_basic_runs_on_linux_except_its_native_smoke_legs`): Windows x64 and macOS arm64 each run the cross-built unit bundle and the smoke acceptance tier. The only tier a PR fires without a label: holds for every unlabelled PR, draft or ready, into `main` or `announce/**`. |
| `basic-repo.yml` → `unit-native` (Windows x64, macOS arm64) | The same cross-built unit bundle as the deep legs, executed by `task cross:test:run` on `windows-latest` and `macos-latest` after the two-triple `cross` job, on every PR: `cfg(windows)` unit tests and the LaunchAgent session-PATH writer run here. Windows leg installs zsh from the image's MSYS2 and sets `__OCX_TESTING_REQUIRE_LIVE_SHELLS` to `bash,zsh,pwsh,powershell`, so a missing Git Bash or MSYS2 zsh is a red, not a skip. Fish (MSYS2, Cygwin), Cygwin bash, and native nushell and elvish on Windows run only in deep `shell-activation-deep.yml`, never on an unlabelled PR. |
| `basic-repo.yml` → `junction-proof` (`windows-latest`) | Proves the Windows `active` switch (V-L31, V-L32): 10 000 in-place junction retargets against a concurrent lookup loop with zero failures, and `retire_dir` on a directory holding a running `.exe` leaving it whole or gone, run once as the runner's user and once as a standard local user the job creates (`New-LocalUser`, `Start-Process -Credential`). Green → `retarget_link` in place (variant A); red → today's `symlink::replace_atomic` (variant B′) ships and the PR says so (DP-41). |
| `basic-repo.yml` → `acceptance-native` (Windows x64, macOS arm64) | Smoke tier (`-m smoke`, `acceptance.yml` with `marker: smoke`) against the `test-bin-<target>` artifact, one shard, `no-docker`, judged against `test/limits/windows-smoke/` (`SUITE_FLOOR` 24, `SKIP_CEILING` 3) or `test/limits/macos-smoke/` (`SUITE_FLOOR` 24, `SKIP_CEILING` 0). |
| `deep-repo.yml` → `unit-native` (Windows and macOS legs) | Same bundles and same `task cross:test:run` as basic's `unit-native`, repeated on the deep triggers (nightly, `workflow_dispatch` / `workflow_call`, PR labelled `run-deep`) after the full eight-triple `cross` run. |
| `deep-repo.yml` → `acceptance-native` (macOS, Windows) | Full suite (`acceptance.yml`, 4 shards + merge per OS) against the `test-bin-<target>` artifact `cross.yml` cross-built, on a `zot` the pytest session starts itself from the project toolchain (`test/src/zot.py`); no Bazel, cargo or Docker on the runner. `registry:2` mirror and Sigstore tests skip with a `no docker:` reason (`OCX_TEST_NO_DOCKER=1`) and run on Linux alone, as do the `workspace_structure` cargo cases. Merge job judges the run against `test/limits/windows/` or `test/limits/macos/`. Same triggers as deep `unit-native`; basic runs only its smoke subset. |
| Windows target identity | Every Windows binary the PR and nightly tiers build or test is `*-pc-windows-gnullvm` (hermetic `@llvm`, cross-built from Linux). Release builds the same gnullvm binary through stamped `cross.yml`; archives carry the same `*-pc-windows-gnullvm` name (`TARGETS` in `scripts/release_assets.py`). Before each release `release-readiness.yml` builds all eight targets stamped and executes the six platform archives. gnullvm choice: [`adr_bazel_rules_rs_migration.md`](../artifacts/adr_bazel_rules_rs_migration.md); `check:windows-cfg` and `rust:check:windows` remain the only MSVC type-checks. |

## Anti-Patterns

Beyond the Design Principles and Review Checklist above:

| Anti-Pattern | Fix |
|--------------|-----|
| Default 90-day artifact retention | `retention-days: 1` inter-job |
| Invalid context in a workflow (e.g. `matrix` on a step's `shell:` key) | Run `task ci:actionlint`; for matrixed shells use job-level `defaults.run.shell` |
| `fetch-depth: 0` when not needed | Default `fetch-depth: 1` |
| `pull_request_target` + checkout of PR head | Use `pull_request` trigger for untrusted code |
| `cargo test` instead of `cargo nextest` | nextest is ~40% faster in CI |
| `--release` for unit tests | Debug; reserve release for published binaries |
| Saving cache on failed builds | `cache-on-failure: false` |
| Hand-editing generated files | Edit the generator's source and regenerate. `release.yml` is hand-written; no workflow here is generated, and `.github/workflows/verify-basic.yml`, `verify-deep.yml`, `claude.yml` belong to the conventions template (`task copier:update`). |
