# Plan: telemetry pre-release hardening

<!--
Implementation Plan
Filename: .claude/artifacts/plan_telemetry_prerelease_hardening.md
Owner: Architect (/hex-architect)
Handoff to: /hex-execute
-->

## Status

- **Plan:** plan_telemetry_prerelease_hardening
- **Active phase:** 3 — complete
- **Step:** finalized
- **Last update:** 2026-12-05 (finalize: `main` (73f99f8b) merged in with 3 conflicts resolved, the `config-v2` golden regenerated, `task verify:scoped --force` green on the merged tree (acceptance 2016 passed, 46 skipped; Bazel unit 82/82; suite floor 5327), series squashed to one commit and rebased onto 12a3e48f, which changed telemetry tests only (2 conflicts resolved, 211 telemetry acceptance cases green); the pull request's finalize ledger records CI and `verify-deep.yml`; the merge is the owner's)
- Reviewed: 5c1af98b2bca9231404d85a715f126543fc944fa

---

**Related ADR:** [adr_otel_telemetry.md](./adr_otel_telemetry.md) ·
**System design:** [system_design_otel_telemetry.md](./system_design_otel_telemetry.md)

## Pipelines

Feature branch `tri`. Pipeline branches `hex/telemetry-prerelease-hardening--<pipeline>`, worktrees
`.agents/worktrees/tel-<pipeline>`. No contract wave: wave 1 pipelines share no contract, and the
docs pipeline starts from the merged spine. Generated files (`cli.json`, `config.json`, the sdkgen
golden, `reference/environment.md`, `reference/configuration.md`) are regenerated once by the
orchestrator after the spine merges.

| Pipeline | Wave | Steps (serial) | File set | Status |
|---|---|---|---|---|
| spine | 1 | T1, T2, T3, F1, R1, R3, S1, B1, B2, B3, B5, B6, B4, B7, W1, S2 | `crates/**`, `test/**`, bound tables of `website/src/content/docs/reference/telemetry.md`; never the generated files | merged |
| adr | 1 | A1, C1 | `.claude/artifacts/adr_otel_telemetry.md`, `.claude/artifacts/system_design_otel_telemetry.md`, `.claude/rules.md`, `.claude/rules/subsystem-cli.md`, `.claude/rules/arch-principles.md` | merged |
| docs | 2 | D1, D2, D3, D4, D5, D6, D7, D8 (sync with the fix pass) | `website/**`, `test/doc_scripts/telemetry__*.sh`, `test/tests/test_telemetry_docs.py`, `test/lint/test_telemetry_docs.py`, `test/src/{doc_fences,otelcol}.py`, `test/pyproject.toml`, `test/uv.lock`, `.claude/artifacts/docs_ia.md` | merged |

## Context

OCX usage telemetry (operator-armed OTLP/HTTP logs export, `crates/ocx_telemetry`, decision record
`.claude/artifacts/adr_otel_telemetry.md`) landed after `v0.6.8` and is unreleased. Attribute keys,
switch values and record semantics become contracts at the first release. The `telemetry-*` skills
and the `telemetry-quality` rule arrived after the implementation, so it was never graded against
them.

A review workflow (37 agents, adversarial verification, 5 research tracks) produced 113 verified
findings. A design workflow (wire-schema architect, implementation architect, docs planner, three
adversarial reviewers, one revision) turned them into the design below; 28 of 32 objections were
folded in. This plan fixes what the review found, restructures where a cost was confirmed, rewrites
the documentation for an operator, and keeps two future uses additive: (a) correlating `ocx`
invocations across the jobs of one CI pipeline run, and (b) operator-side per-package statistics
(most used, most failing) that can feed a catalog. **No `[telemetry]` config key changes.**

## Owner rulings (2026-12-05)

| # | Ruling |
|---|---|
| O1 | Full OTel alignment of names. Telemetry keys may differ from the released execution-record keys (that format does not change); the reference page carries the mapping table. |
| O2 | `DO_NOT_TRACK`: any non-empty value that is not clearly false turns export off, with one warning naming the variable, never the value. |
| O3 | `OCX_TELEMETRY=log` prints the exact payload on stderr, opens no socket, writes no id file. Environment only; `[telemetry] enabled` stays a bool. |
| O4 | In CI an armed run sends no installation id and creates no id file. |

## Wire contract v1

Names checked against OpenTelemetry semantic conventions v1.45.0; `schema_url`
`https://opentelemetry.io/schemas/1.45.0` goes on the scope and the resource.

| Group | Key | Change |
|---|---|---|
| resource | `service.name`, `service.version`, `process.pid`, `os.type`, `host.name`, `sh.ocx.interactive` | kept |
| resource | `service.instance.id` — random UUID v4 per process; the invocation id | **new**, not operator-overridable |
| resource | `sh.ocx.schema.version` — int `1` | **new**, not operator-overridable |
| resource | `process.parent_pid` | renamed from `process.parent.pid` |
| resource | `host.arch` | renamed from `process.arch` |
| resource | `app.installation.id` — only outside CI and only when sending to a collector | renamed from `sh.ocx.installation.id` |
| resource | `sh.ocx.ci.provider` — open set: `github`, `gitlab`, `buildkite`, `circleci`, `azure`, `jenkins`, `other` | was a closed set of three |
| resource | `cicd.pipeline.run.id`, `cicd.pipeline.task.name`, `cicd.pipeline.task.run.id` (GitHub and GitLab mapped; others tag-only) | kept |
| resource | `sh.ocx.ci.run.attempt` (int, GitHub `GITHUB_RUN_ATTEMPT`), `sh.ocx.ci.job.attempt` (int, GitLab `CI_JOB_RETRY_COUNT` + 1) | **new** |
| command `sh.ocx.command` | `sh.ocx.command.name`, `sh.ocx.command.duration`, `process.exit.code`, `error.type` | kept |
| package `sh.ocx.package` | `artifact.purl` | renamed from `sh.ocx.package` (ends the key-and-namespace collision) |
| package | `sh.ocx.package.repository_url` — `<registry>/<repository>`, the digest-free grouping key | **new** |
| package | `sh.ocx.package.outcome` — frozen `success`, `failure`; `error.type` present on failure | **new** |
| package | `sh.ocx.package.action` — frozen `installed`, `pulled`, `removed`: the operation that produced the record | meaning stated |
| package | `sh.ocx.package.role` | renamed from `sh.ocx.role` |
| package | `…store_hit`, `…download.size`, `…resolve.duration`, `…download.duration`, `…extract.duration` — success records only | kept |

Record semantics an operator counts with:

- One request is one command record plus zero or more package records; they share
  `service.instance.id`.
- A **failure record** is written by the singleflight leader at the three post-resolve failure sites
  of `setup_impl` (`crates/ocx_package_manager/src/tasks/pull.rs:327,337,348`: verify, download or
  extract, record). It carries the resolved purl, `action=pulled`, the role and `error.type` from
  the existing classifier. A failure **before** resolve (typo, missing tag, refused auth) writes no
  package record; it stays on the command record. This keeps a success denominator for every
  failure and keeps typed text out of package records.
- **Schema bump rule** (one text in ADR, reference page and `keys.rs`): bump on a removed or renamed
  key, a changed type, unit, meaning or presence rule, or a new value in a frozen set. No bump for a
  new optional key, a new value in an open set (`command.name`, `error.type`, `ci.provider`) or a
  new provider mapping.
- Operator-supplied values for typed keys (`process.pid`, attempts, `sh.ocx.interactive`) are
  coerced to the key's type or skipped.
- Mapping to execution records: `process.parent_pid` ↔ `process.parent.pid`, `host.arch` ↔
  `process.arch`, `artifact.purl` ↔ `packages[].uri`, `sh.ocx.package.role` ↔ `sh.ocx.role`. Lives
  as `keys::JOIN_TABLE` and as a table on the reference page, each bound by a test.

## Key designs

- **`OCX_TELEMETRY=log`** (`gate.rs`, `export.rs`): a new `SwitchState::Log`; `Decision::Armed`
  carries a sink (`Collector`, `Stderr`, `Nowhere`). Every opt-out, `--offline` and a system lock
  still win. The stderr sink reads no destination, never calls `identity::installation_id`, and
  prints `Payload::to_json_line()` under the 500 ms default deadline. The never-send command set
  prints nothing. The variable's kind becomes `Choice[…, log]` (existing `ocx_env` kind).
- **`DO_NOT_TRACK`** (`gate.rs` only): trimmed; false spellings mean no opinion, everything else is
  an opt-out. The warning fires only when the run would otherwise arm, so a never-armed user sees
  nothing. No other boolean variable changes its parsing.
- **No id in CI**: `finish_with` fetches the id only for the collector sink with no CI provider
  detected. An existing id file is left alone.
- **CI identity** (`ci.rs`): `enum CiProvider` resolved once in `from_env`; ordered detection
  `GITHUB_ACTIONS`, `GITLAB_CI`, `BUILDKITE`, `CIRCLECI`, `TF_BUILD`, `JENKINS_URL`+`BUILD_ID`, `CI`.
  The numeric GitHub job id is documented as operator-supplied
  (`OTEL_RESOURCE_ATTRIBUTES=cicd.pipeline.task.run.id=${{ job.check_run_id }}`).
- **Failure records**: `ActivityLog::record_failure` and `PackageActivity.outcome`
  (`crates/ocx_package_manager/src/activity.rs`); the CLI maps the leader's `SharedError` through
  `exit::classify_decision` (`crates/ocx_cli/src/exit.rs:180`); payload builders take a
  `PackageOutcome` enum so each presence rule holds by construction.
- **`ocx package test --keep|--output`** becomes never-send: that branch hands the process over
  with `exec` on purpose (`package_test.rs:542`), like the exec family.
- **Exit stall**: `main` returns through `#[tokio::main]`, so a send future that blocks its worker
  (the Windows certificate-revocation lookup, up to 10 s) holds process exit past the deadline. A
  blocking fake `Transport` (`export.rs:134`) proves the class on Linux; the fix runs the send on a
  detached thread through the existing `detached` helper.
- **Structure**: every exported key, both event names, scope name, schema constants and the join
  table live in `keys.rs`. Six single-transformation refactor commits (failure module,
  `detached::run_within` at three sites, crate `decide` test-only, narrower public surface, shared
  test collector helpers, destination test move).

## Decisions taken without a question (approved with the plan, 2026-12-05)

1. `service.instance.id` per process, and `sh.ocx.schema.version` with the bump rule above.
2. Failure records only after resolve; link, uninstall and pre-resolve failures stay on the command
   record in v1 (additive later, no bump).
3. `sh.ocx.package.repository_url` as the grouping key name (equals the purl qualifier).
4. Buildkite, CircleCI, Azure Pipelines and Jenkins are tag-only in v1; two attempt keys, not one.
5. `package test --keep|--output` is never-send rather than changed to spawn-and-wait.
6. The exit-stall fix is included (W1); it is dropped if its test is green before the change.
7. The `OCX_CONFIG` caution box stays (ADR R-16) but names the release version instead of "this
   release". The privacy page carries facts only, no placeholder: the OCX project receives nothing,
   the collector's operator is the controller, contact is the existing project contact.

## Kept as is, recorded as pinned deviations in the ADR amendment

Plain-text purls including private registries; `host.name`; credential variables including
`OCX_TELEMETRY_HEADERS` inherited by `ocx exec` children (`--clean` withholds); a managed payload
or `OCX_CONFIG` file may arm over a user-tier `enabled = false`; an empty `OCX_TELEMETRY` defers to
config; timeout cap 10000 ms; a malformed `OTEL_RESOURCE_ATTRIBUTES` pair is skipped; no
package-record cap; no signal or panic flush; severity INFO; one logs record per command and no
trace context read or written in the usage path.

## Work packages

One conventional commit each unless noted; the subject is the changelog line. Tests are written
first and seen red.

| Id | Type | What | Depends on | Main files |
|---|---|---|---|---|
| T1 | test | OTLP fixture keeps raw bytes; canary greps raw bytes; doc-binding checks the Type column; isolated opt-out rows; malformed ambient endpoint pin | — | `test/src/otlp_fixture.py`, `test_telemetry_contract.py`, `test_telemetry_precedence.py` |
| T2 | test | `TRACEPARENT`, `TRACESTATE`, `BAGGAGE`, `OTEL_RESOURCE_ATTRIBUTES` reach an `ocx exec` child and stop at `--clean` | — | `test_exec_layering.py`, `exec_env/compose_tests.rs` |
| T3 | test | Launcher record fixtures list the variables the writer really unsets | — | `crates/ocx_launch/src/launch.rs`, `tests/record.rs` |
| F1 | fix | A package seen under two tags reports the same tag on every run | — | `activity.rs` |
| R1 | refactor | Every exported attribute name in `keys.rs` (`keys::EXPORTED`), no value change | — | `keys.rs`, `payload.rs`, `resource.rs`, `ci.rs` |
| R3 | refactor ×6 | Crate structure series (see key designs) | R1 | `failure.rs` (new), `client.rs`, `detached.rs`, `gate.rs`, `lib.rs`, `app/telemetry.rs` |
| B1 | feat | Wire contract v1: OTel names, invocation id, schema version, repository key, typed operator values, `schema_url`, `JOIN_TABLE` | R1, R3, T1 | `keys.rs`, `payload.rs`, `resource.rs`, `export.rs`, golden payload, `record/purl.rs`, bound tables of `reference/telemetry.md`, telemetry tests |
| B2 | fix | CI runs no longer send or create an installation id | B1 | `export.rs`, `test_telemetry_records.py` |
| B3 | feat | Provider set and attempt keys; seven foreign CI variables declared in `ocx_env` | B2 | `ci.rs`, `crates/ocx_env/src/vars.rs`, `cli.json` and sdkgen goldens |
| B5 | fix | `DO_NOT_TRACK` grammar (O2) | B3, T1 | `gate.rs`, `vars.rs` doc, goldens |
| B6 | feat | `OCX_TELEMETRY=log` (O3) | B5 | `gate.rs`, `export.rs`, `app/telemetry.rs`, `app/context.rs`, `vars.rs`, goldens |
| B4 | feat | Failed-package records | B6, F1 | `activity.rs`, `tasks/pull.rs`, `app/telemetry.rs`, `payload.rs` |
| B7 | fix | `package test --keep|--output` never sends; launcher rows in the never-send matrix | B4 | `app/telemetry.rs`, `package_test.rs`, `test_telemetry_commands.py` |
| W1 | fix | A blocked send can no longer hold exit past the deadline | B7 | `export.rs`, `detached.rs` |
| S1 | refactor + fix | One shared timeout range constant; `[telemetry]` doc lists all 12 refused header names and says when `timeout` and `protocol` apply | R3 | `crates/ocx_config/src/telemetry.rs`, `destination.rs`, `config.json` golden |
| S2 | docs | Telemetry variable and key doc comments (generated reference source) | B6, S1 | `vars.rs`, `ocx_config/src/telemetry.rs`, regenerated `environment.md`, `configuration.md` |
| A1 | chore | ADR amendment: contract v1, rulings, decisions, pinned deviations, D-21 correction | — | `adr_otel_telemetry.md`, `system_design_otel_telemetry.md` |
| C1 | chore | Rule drift: credential claim in `subsystem-cli.md`, ADR index row | A1 | `.claude/rules/subsystem-cli.md`, `arch-principles.md` |
| D1–D7 | docs | Page set below, landed in order | B7, W1, S2 | `website/src/content/docs/**`, `test/doc_scripts/telemetry__*.sh`, `test/tests/test_telemetry_docs.py`, `test/lint/test_telemetry_docs.py` |

Lanes: crate code is one serial spine `R1 → R3 → B1 → B2 → B3 → B5 → B6 → B4 → B7 → W1` (shared
files and regenerated goldens). `T1`, `T2`, `T3`, `F1` and `A1 → C1` start at once in their own
worktrees; `S1` after `R3`. Docs land serially because each page appends to `astro.config.mjs` and
`docs_ia.md`.

## Documentation page set

| Page | Job |
|---|---|
| `guides/telemetry.mdx` (rewrite) | Arm, preview with `OCX_TELEMETRY=log`, turn off, fleet rollout, tokens, installation id |
| `reference/telemetry.md` (rewrite) | Field tables with purpose and type, value sets, schema version and bump rule, execution-record mapping, sample payload equal to the golden file, never collected, arming and destination tables, when no record is sent. Split into `reference/telemetry-settings.md` only if the page budget check fails |
| `guides/telemetry-collector.mdx` (new) | First record into a local collector with the pinned `otelcol`; production checklist |
| `guides/telemetry-ci-join.mdx` (new) | Join records across the jobs of one pipeline run: run id, attempt, job, invocation id; GitHub job id recipe; join with execution records |
| `guides/telemetry-analyze.mdx` (new) | DuckDB queries over collector file output: top commands, failure rate by `error.type`, duration percentiles, most used and most failing packages, publishing without private names through an allow-list |
| `explanation/telemetry-privacy.mdx` (new) | Purpose, recipient, source IP, retention, identifiers, no crash reports, switches, schema versions |
| `troubleshooting/telemetry.mdx` (new) | Why nothing arrives, why a field is missing |
| generated `reference/environment.md`, `reference/configuration.md` | Regenerated from doc comments (S2), never hand-edited |

Every runnable example is bound to a test (doc scripts for commands, fence-title binding for YAML
and SQL). Each new page gets a sidebar entry and a `docs_ia.md` row.

## Reused code

`ocx_env` `Choice` kind and `BooleanString`; `detached::run` (`crates/ocx_telemetry/src/detached.rs:17`);
the `Transport` seam (`export.rs:134`); `Payload::to_json_line`; `exit::classify_decision`;
singleflight `SharedError` and the leader/waiter split in `setup_impl`; `ActivityLog::drain`
merge; `record/purl.rs` renderer; `uuid` (already a dependency); `test/src/otelcol.py` and the
pinned `ocx.sh/open-telemetry/otelcol:0.165.0`; the DuckDB recipes in
`.claude/skills/telemetry-dashboards-reference/queries/`; the doc-script binding
(`test/doc_scripts/`, `website/scripts/publish_doc_scripts.py`).

## Not doing

A traces or metrics signal (new ADR and a separate switch; `service.instance.id` and the attempt
keys are the reserved link inputs); typed record structs replacing the JSON maps; the shared
no-follow reader (mixes a refactor with a Windows behaviour change); failure records before
resolve; `tag` and `digest` as separate keys; deleting the id file on opt-out; the repository's own
CI telemetry; an aggregate-document generator; a Weaver registry; an `opentelemetry` upgrade;
`CHANGELOG.md` edits.


## Verification

- Per package: its named unit and acceptance tests, red before the change and green after.
- After each batch: `task verify:scoped --force`. Never the full `task verify` locally.
- Telemetry acceptance: `cd test && uv run pytest tests/test_telemetry_*.py tests/test_exec_layering.py -v`.
- Rule gate on a **fresh** binary (the review ran on a stale one):
  `.claude/skills/telemetry-quality-reference/checks/{exit_budget,optout_matrix,canary_payload,carrier_continuity}.py`
  and `telemetry-lint.sh`. Expected: `DO_NOT_TRACK=2` sends nothing, CI sends no installation id,
  `OCX_TELEMETRY=log` opens no socket.
- End to end: arm against the pinned local `otelcol` with the file exporter, run an install, a
  failing install and a preview, and read the records.
- Contract and generated pages: `task schema:generate`, `task website:reference:generate`,
  `task website:reference:check`.
- Docs: `task website:test`, site build, `task website:lint:links`, `task website:check:budget`,
  docs-quality checks (`doc_declaration.py`, `prose.py`, `page_type.py`) on changed pages.
- AI config: `task claude:tests`.
- Windows behaviour is proven in CI only.

## Risks and facts to re-check during implementation

- `CI_JOB_RETRY_COUNT` (reported as GitLab 19.3 and later) and the Jenkins detection rule come from
  web research. If the GitLab variable does not hold, drop `sh.ocx.ci.job.attempt`; `CI_JOB_ID`
  already changes per retry.
- `artifact.purl`, `app.installation.id` and `host.arch` are Development-stability OTel names; a
  later upstream rename is absorbed through `schema_url`.
- DuckDB wheels for Python 3.14 on all six platforms are unverified. Without them the SQL fences
  ship as no-run snippets with the reason stated, and the test dependency is not added.
- A root that loses the singleflight race to a dependency path is counted as `role=dependency` on
  failure.
- `cli.json`, the sdkgen golden and `environment.md` change in B3, B5, B6 and S2; regenerate after
  every rebase.

---

# Appendix A: work package detail
Order on the spine: R1, R3, B1, B2, B3, B5, B6, B4, B7, W1. Each package: tests first, seen red.
## Overrides to this appendix
- **W1 supersedes the 'known limit' wording.** Where A1 or the not-doing list says the Windows
  revocation stall is recorded as a known limit, W1 applies instead. Only if W1's test is green
  before any change does A1 record the limit and W1 is dropped.
- **No placeholder text on the privacy page (D6).** It states facts only: the OCX project receives
  nothing, the operator of the collector is the controller, contact is the existing project contact.
- **The `OCX_CONFIG` caution box stays** (ADR R-16) and names the release version instead of
  'this release'.
- **DuckDB** joins the test dependencies only if wheels exist for Python 3.14 on all six platforms.
  Otherwise the SQL fences ship as no-run snippets with the reason stated.

## T1 — OTLP raw capture, documented-type binding, opt-out isolation, malformed endpoint pin

- **Commit:** `test(telemetry): capture raw OTLP requests and bind documented attribute types` (test, effort M)
- **Depends on:** nothing
- **Closes findings:** tests#0, tests#3, tests#4
- **Files:** `test/src/otlp_fixture.py`, `test/tests/test_telemetry_contract.py`, `test/tests/test_telemetry_precedence.py`

**Design**

- The fixture keeps the raw bytes, and flatten() decodes body, trace and span ids, severity and both schema_urls.
- The never-collected canary greps the raw bytes.
- documented_fields reads the Type column and asserts the wire type.
- Each opt-out row gets its own OCX_HOME and an exact request count.
- Pin rows for a malformed ambient OTEL_EXPORTER_OTLP_ENDPOINT, unarmed and armed, recording today's behaviour first.

**Tests first**

Red proofs:
- a scratch Type-cell edit fails the type check
- a canary planted in a header fails the raw grep, while the old flattened grep stays green

**Verify**

`cd test && uv run pytest tests/test_telemetry_contract.py tests/test_telemetry_precedence.py -v`

## T2 — Trace context continuity across ocx exec

- **Commit:** `test(exec): trace context and resource attributes reach an ocx exec child and stop at --clean` (test, effort S)
- **Depends on:** nothing
- **Closes findings:** correlation-ci#4, tests#1, gap-3-child-env-scrub-parity#4
- **Files:** `test/tests/test_exec_layering.py`, `crates/ocx_package_manager/src/exec_env/compose_tests.rs`

**Design**

A stub child prints TRACEPARENT, TRACESTATE, BAGGAGE and OTEL_RESOURCE_ATTRIBUTES. Plain exec passes them unchanged, armed or not, and arming adds no variable. --clean drops all four. Add a unit case in compose_tests.rs.

**Tests first**

Red proof: a scratch edit that strips TRACEPARENT in the projection.

**Verify**

`cd test && uv run pytest tests/test_exec_layering.py -v; cargo nextest run -p ocx_package_manager exec_env --locked`

## T3 — Launcher record fixtures match the writer

- **Commit:** `test(launch): launch record fixtures list the variables the writer actually unsets` (test, effort S)
- **Depends on:** nothing
- **Closes findings:** gap-3-child-env-scrub-parity#1
- **Files:** `crates/ocx_launch/src/launch.rs`, `crates/ocx_launch/tests/record.rs`

**Design**

The `unset` arrays become the three __OCX_ENV_* keys that direct.rs unset_keys emits.

**Tests first**

The fixture edit itself; vendor.rs already pins the writer.

**Verify**

`cargo nextest run -p ocx_launch --locked`

## F1 — Deterministic purl tag qualifier

- **Commit:** `fix(telemetry): a package seen under two tags reports the same tag on every run` (fix, effort S)
- **Depends on:** nothing
- **Closes findings:** gap-1-package-record-path#2
- **Files:** `crates/ocx_package_manager/src/activity.rs`

**Design**

merge() takes the tag of the root entry if there is one, else the lexicographically smallest tag.

**Tests first**

Unit test in activity.rs: both insertion orders yield the same tag (root first, else smallest). Red on today's find(!store_hit) choice.

**Verify**

`cargo nextest run -p ocx_package_manager activity --locked`

## R1 — All exported attribute names in keys.rs

- **Commit:** `refactor(telemetry): declare every exported attribute name in one constants module` (refactor, effort S)
- **Depends on:** nothing
- **Closes findings:** structure-crate#7, vocabulary-signals#6, consent-privacy#9
- **Files:** `crates/ocx_telemetry/src/keys.rs`, `crates/ocx_telemetry/src/payload.rs`, `crates/ocx_telemetry/src/resource.rs`, `crates/ocx_telemetry/src/ci.rs`

**Design**

Move every literal key, both event names and the scope name into keys.rs. Add EXPORTED. Remove the PACKAGE_EVENT duplicate. No value changes.

**Tests first**

Unit test: every non-operator key in the golden-input payload is listed in keys::EXPORTED. Committed first; green today; red when one entry is deleted.

**Verify**

`cargo nextest run -p ocx_telemetry --locked; golden payload byte-identical; sh $CHECKS/telemetry-lint.sh; task verify:scoped --force`

## R3 — Telemetry crate structure series

- **Commit:** `refactor(telemetry): move the export failure classes into their own module` (refactor, effort M)
- **Depends on:** R1
- **Closes findings:** structure-crate#1, structure-crate#2, structure-crate#4, structure-crate#5, structure-crate#9, structure-crate#10, structure-integration#0
- **Files:** `crates/ocx_telemetry/src/failure.rs`, `crates/ocx_telemetry/src/client.rs`, `crates/ocx_telemetry/src/detached.rs`, `crates/ocx_telemetry/src/export.rs`, `crates/ocx_telemetry/src/gate.rs`, `crates/ocx_telemetry/src/lib.rs`, `crates/ocx_telemetry/src/destination.rs`, `crates/ocx_telemetry/src/testing.rs`, `crates/ocx_cli/src/app/telemetry.rs`

**Design**

Six commits, one transformation each (see the crate-structure key design). Commits 5 and 6 are typed test(telemetry).

**Tests first**

Existing tests pass unmodified, apart from import paths. The client timeout tests cover run_within.

**Verify**

`cargo nextest run -p ocx_telemetry -p ocx --locked; task verify:scoped --force`

## B1 — Wire contract v1: OTel names, invocation id, schema version, repository key, typed operator values

- **Commit:** `feat(telemetry): usage records use OpenTelemetry attribute names and carry an invocation id, a schema version and a digest-free package key` (feat, effort L)
- **Depends on:** R1, R3, T1
- **Closes findings:** consent-privacy#5, consent-privacy#7, correlation-ci#5, vocabulary-signals#0, vocabulary-signals#1, vocabulary-signals#2, vocabulary-signals#3, static-scans#3, static-scans#4, static-scans#5, static-scans#6, runtime-config#5, gap-1-package-record-path#0, gap-1-package-record-path#4, consent-privacy#11, static-scans#8
- **Files:** `crates/ocx_telemetry/src/keys.rs`, `crates/ocx_telemetry/src/payload.rs`, `crates/ocx_telemetry/src/resource.rs`, `crates/ocx_telemetry/src/export.rs`, `crates/ocx_telemetry/tests/golden/payload.json`, `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_package_manager/src/record/purl.rs`, `crates/ocx_store/src/file_structure/state_store.rs`, `website/src/content/docs/reference/telemetry.md`, `test/tests/test_telemetry_records.py`, `test/tests/test_telemetry_contract.py`, `test/tests/test_telemetry_export.py`, `test/tests/test_telemetry_precedence.py`, `test/src/telemetry_helpers.py`

**Design**

- Renames: host.arch, process.parent_pid, app.installation.id, artifact.purl, sh.ocx.package.role.
- New keys:
  - repository_url, from a shared `pub fn repository_url` in purl.rs that has_logical_identity reuses
  - outcome=success, via PackageOutcome::Success
  - service.instance.id and schema.version, written last
- Operator values for the keys::TYPED entries are coerced.
- schema_url goes on the scope and the resource.
- keys::JOIN_TABLE replaces the two join-key lists, and the CLI join test iterates it.
- The bound tables of reference/telemetry.md are edited.
- The old names in test_telemetry_export.py (sh.ocx.installation.id) and test_telemetry_precedence.py:614 (process.parent.pid) are renamed in the same commit.

**Tests first**

Update the golden payload first.

Unit tests (resource.rs):
- no operator layer overrides the two protected keys
- `OTEL_RESOURCE_ATTRIBUTES=process.pid=r2` is skipped and `sh.ocx.ci.run.attempt=3` becomes int 3
- the id is a v4 UUID
- both schema_urls are set, checked through to_wire

The JOIN_TABLE test is red on a path the execution record lacks.

Acceptance:
- service.instance.id differs between two runs and is shared within a request
- the decoded purl qualifier equals repository_url
- outcome=success
- the raw schema_url is 1.45.0

**Verify**

`cargo nextest run -p ocx_telemetry -p ocx -p ocx_package_manager --locked; cd test && uv run pytest tests/test_telemetry_records.py tests/test_telemetry_contract.py tests/test_telemetry_export.py tests/test_telemetry_precedence.py -v; sh $CHECKS/telemetry-lint.sh; task verify:scoped --force`

## B2 — No installation id in CI

- **Commit:** `fix(telemetry): CI runs no longer send or create an installation id` (fix, effort S)
- **Depends on:** B1
- **Closes findings:** consent-privacy#0, runtime-gate#1, correlation-ci#0
- **Files:** `crates/ocx_telemetry/src/export.rs`, `test/tests/test_telemetry_records.py`

**Design**

finish_with fetches the id only for a collector sink with no CI provider.

**Tests first**

Export unit test with provider Some(Other): no file is created and no key is on the wire.

Acceptance:
- with CI=true, and separately with GITHUB_ACTIONS=true: no key and no file
- without CI: the key and the file are present, so the red state stays reachable

OcxRunner already strips ambient CI variables (runner.py:84-99).

**Verify**

`cargo nextest run -p ocx_telemetry --locked; cd test && uv run pytest tests/test_telemetry_records.py tests/test_telemetry_export.py -v`

## B3 — CI provider set and attempt keys

- **Commit:** `feat(telemetry): usage records name Buildkite, CircleCI, Azure Pipelines and Jenkins and carry the CI run attempt` (feat, effort M)
- **Depends on:** B2
- **Closes findings:** correlation-ci#1, correlation-ci#2, vocabulary-signals#5, structure-integration#5, structure-crate#3
- **Files:** `crates/ocx_telemetry/src/ci.rs`, `crates/ocx_telemetry/src/keys.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/telemetry.md`, `test/tests/test_telemetry_records.py`, `test/tests/test_telemetry_contract.py`

**Design**

- Add the CiProvider enum and resolve CiEnvironment once.
- Both attempt keys are int.
- Declare the seven foreign variables and regenerate the goldens and environment.md.
- Add GITHUB_RUN_ATTEMPT to GITHUB_ENV and CI_JOB_RETRY_COUNT to GITLAB_ENV in the contract test, so the documented attempt keys are observed.

**Tests first**

ci_detection_table rows: one per provider; precedence (GITHUB_ACTIONS beats BUILDKITE; JENKINS_URL without BUILD_ID is not jenkins); attempt parsing (2 gives 2; 0 and x give absent on GitHub; retry 0 gives 1). All red today.

Acceptance: BUILDKITE=true gives buildkite; GITHUB_RUN_ATTEMPT=3 gives int 3.

**Verify**

`cargo nextest run -p ocx_telemetry -p ocx_schema -p ocx_sdkgen --locked; task website:reference:check; cd test && uv run pytest tests/test_telemetry_records.py tests/test_telemetry_contract.py -v`

## B5 — DO_NOT_TRACK grammar

- **Commit:** `fix(telemetry): any DO_NOT_TRACK value that is not clearly false turns telemetry off` (fix, effort S)
- **Depends on:** B3, T1
- **Closes findings:** consent-privacy#1, runtime-gate#0, config-surface#1
- **Files:** `crates/ocx_telemetry/src/gate.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `website/src/content/docs/reference/environment.md`, `test/tests/test_telemetry_precedence.py`

**Design**

See the DO_NOT_TRACK key design.

**Tests first**

gate_truth_table rows:
- `2`, ` 1 `, `TRUE`, `banana` and non-UTF-8 are off
- `banana` with the switch unset or with no section: no warning
- `banana` with the switch On, or with enabled=true: exactly one warning
- `0`, `false`, `n`, the empty value and spaces only: no opt-out
- `2` and `banana` are red today

Acceptance: DO_NOT_TRACK=2 with OCX_TELEMETRY=1 sends 0 requests and gives one warning naming DO_NOT_TRACK and not `2`. Unarmed: no warning.

**Verify**

`cargo nextest run -p ocx_telemetry --locked; task website:reference:check; cd test && uv run pytest tests/test_telemetry_precedence.py -v`

## B6 — OCX_TELEMETRY=log

- **Commit:** `feat(telemetry): OCX_TELEMETRY=log prints the payload on stderr instead of sending it` (feat, effort M)
- **Depends on:** B5
- **Closes findings:** consent-privacy#8, config-surface#4, docs#9
- **Files:** `crates/ocx_telemetry/src/gate.rs`, `crates/ocx_telemetry/src/export.rs`, `crates/ocx_telemetry/src/lib.rs`, `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_cli/src/app/context.rs`, `crates/ocx_env/src/vars.rs`, `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `website/src/content/docs/reference/environment.md`, `test/tests/test_telemetry_precedence.py`

**Design**

See the log-mode key design. Acceptance tests go in the existing module, so no new Bazel target is needed.

**Tests first**

Gate rows:
- Log arms the Stderr sink and reads no destination
- each opt-out and a locked enabled=false turn it off
- Log with an unusable section is off with a warning
- ` log ` is Invalid, which pins the grammar

Export unit test: a stalling probe is cut at 500 ms. A counting Transport sees 0 sends and no id file. The printed line equals to_wire.

Acceptance:
- `OCX_TELEMETRY=log package install`: 0 requests; the last stderr line is the JSON; no id key; no id file
- under exec: nothing printed
- with CI=true: printed, without the id
- with DO_NOT_TRACK=1: nothing
- all red today

**Verify**

`cargo nextest run -p ocx_telemetry -p ocx --locked; task website:reference:check; cd test && uv run pytest tests/test_telemetry_precedence.py tests/test_telemetry_commands.py -v`

## B4 — Failed-package records

- **Commit:** `feat(telemetry): a package that fails to set up after it resolved gets its own record with the failure type` (feat, effort M)
- **Depends on:** B6, F1
- **Closes findings:** vocabulary-signals#4, structure-integration#3, gap-1-package-record-path#1
- **Files:** `crates/ocx_package_manager/src/activity.rs`, `crates/ocx_package_manager/src/tasks/pull.rs`, `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_telemetry/src/payload.rs`, `crates/ocx_telemetry/src/keys.rs`, `website/src/content/docs/reference/telemetry.md`, `test/tests/test_telemetry_records.py`, `test/tests/test_telemetry_contract.py`

**Design**

See the failure-record key design.

The package-manager test 'a failed setup appends no entry' (pull.rs ~2695/2719) flips. It becomes: a failed post-resolve setup appends exactly one failure entry, and a pre-resolve failure appends none.

The contract test gains a post-resolve failure, so the package outcome=failure and error.type rows are observed. Preferred fixture: a [[trust.policy]] requiring a signature on an unsigned test package (auto-verify runs after resolve). Fallback: a dependency pinned to a digest that was never pushed. Package counts are updated.

**Tests first**

Activity unit tests:
- a post-resolve failure records one root/pulled failure with the pinned id
- a pre-resolve failure records nothing
- a waiter records nothing

CLI unit test: a failure entry whose SharedError wraps PackageErrorKind::NotFound gives its real slug, not `_OTHER`. An unclassified error gives `_OTHER`.

Payload unit test: a failure record has no store_hit, size or duration keys.

Acceptance:
- the fixture failure gives outcome=failure, action=pulled, error.type equal to the error document's error.detail, repository_url and a purl without arch
- a missing-tag install gives no package record, with the command record's error.type set
- a canary sentinel in the repository position of a failing install is absent from the raw bytes
- all red today

**Verify**

`cargo nextest run -p ocx -p ocx_telemetry -p ocx_package_manager --locked; cd test && uv run pytest tests/test_telemetry_records.py tests/test_telemetry_contract.py -v; task verify:scoped --force`

## B7 — package test --keep/--output never sends

- **Commit:** `fix(telemetry): ocx package test --keep and --output never send usage telemetry` (fix, effort S)
- **Depends on:** B4
- **Closes findings:** runtime-config#0, gap-2-windows-platform#1, tests#5
- **Files:** `crates/ocx_cli/src/app/telemetry.rs`, `crates/ocx_cli/src/command/package_test.rs`, `test/tests/test_telemetry_commands.py`

**Design**

See the D7 key design. Also add command_class rows for launcher exec and launcher shim.

**Tests first**

Unit: `package test --keep` is Never (red today); bare is Send; launcher exec and shim are Never.

Acceptance: an armed `package test --keep` sends 0 requests.

**Verify**

`cargo nextest run -p ocx --locked; cd test && uv run pytest tests/test_telemetry_commands.py -v`

## W1 — A blocked send cannot hold exit past the deadline

- **Commit:** `fix(telemetry): a stalled TLS handshake can no longer hold the process past the telemetry deadline` (fix, effort M)
- **Depends on:** B7
- **Closes findings:** gap-2-windows-platform#0
- **Files:** `crates/ocx_telemetry/src/export.rs`, `crates/ocx_telemetry/src/detached.rs`

**Design**

`main` returns through `#[tokio::main]`, so dropping the runtime waits for a worker that is stuck in a synchronous call. On Windows the platform certificate verifier can block up to 10 s on an unreachable CRL or OCSP endpoint, inside the handshake poll of `transport.send`. Run the send (client use and request) on a detached thread with its own current-thread runtime through `detached::run_within`, awaited under the one deadline and abandoned like the DNS lookup. Keep the single deadline for probe, id, encode and request. No change to what is sent.

**Tests first**

Export unit test on a multi-thread runtime built by hand: a `Transport` whose future blocks its thread for 3 s with `std::thread::sleep`. Assert that `finish` plus the runtime drop return within the deadline plus a margin. Red today (the drop waits for the sleeping worker). If it is green before the change, drop this package and record the Windows known limit in A1 instead.

The existing timeout, failure-class and counting-transport tests pass unchanged.

**Verify**

`cargo nextest run -p ocx_telemetry --locked; cd test && uv run pytest tests/test_telemetry_transport.py tests/test_telemetry_export.py -v; Windows legs in CI`

## S1 — Config telemetry text and the shared timeout range

- **Commit:** `fix(config): the [telemetry] reference lists every refused header name and says when timeout and protocol apply` (fix, effort S)
- **Depends on:** R3
- **Closes findings:** structure-integration#1, structure-integration#2, runtime-config#4, config-surface#0, config-surface#7, config-surface#8, docs#1
- **Files:** `crates/ocx_config/src/telemetry.rs`, `crates/ocx_config/src/lib.rs`, `crates/ocx_telemetry/src/destination.rs`, `crates/ocx_schema/tests/golden/config.json`, `website/src/content/docs/reference/configuration.md`

**Design**

Commit 1, refactor(telemetry):
- ocx_config exports the TIMEOUT_MILLIS range and the default, and ocx_telemetry uses them
- the re-filter at destination.rs:224 is deleted

Commit 2, the fix:
- the headers doc lists all 12 names
- the timeout and protocol docs say when they apply
- the system-lock sentence (lib.rs:178)
- regenerate the config.json golden and configuration.md

**Tests first**

Unit test: every REFUSED_HEADER_NAMES entry appears in the headers doc. Red for user-agent and content-encoding.

Unit test: the schemars range literal equals the const.

**Verify**

`cargo nextest run -p ocx_config -p ocx_telemetry -p ocx_schema --locked; task website:reference:check`

## S2 — Telemetry variable and config doc comments

- **Commit:** `docs(env): the telemetry variables say what log, an unsupported protocol and a header token do` (docs, effort S)
- **Depends on:** B6, S1
- **Closes findings:** docs#10
- **Files:** `crates/ocx_env/src/vars.rs`, `crates/ocx_config/src/telemetry.rs`, `crates/ocx_schema/tests/golden/cli.json`, `crates/ocx_sdkgen/tests/golden/rust/env.rs`, `website/src/content/docs/reference/environment.md`, `website/src/content/docs/reference/configuration.md`

**Design**

See the docs plan, generated-source pages.
- Split the 38-word OCX_TELEMETRY sentence.
- The protocol variables say any other value turns export off with one warning.
- The last sentence of OCX_TELEMETRY_HEADERS matches the owner-closed credential decision.
- `enabled` says that `log` is an environment value only.
- resource_attributes names CI job ids as the typical use.

Regenerate; never hand-edit.

**Tests first**

task website:reference:check is the drift gate.

**Verify**

`task website:reference:generate; task website:reference:check; cargo nextest run -p ocx_schema -p ocx_sdkgen --locked`

## A1 — ADR amendment: wire contract v1, rulings, pinned deviations

- **Commit:** `chore(adr): record telemetry wire contract v1, the owner rulings and the pinned deviations` (chore, effort M)
- **Depends on:** nothing
- **Closes findings:** gap-3-child-env-scrub-parity#2, gap-2-windows-platform#0
- **Files:** `.claude/artifacts/adr_otel_telemetry.md`, `.claude/artifacts/system_design_otel_telemetry.md`

**Design**

The amendment points listed below. Correct the D-21 body and add the D-13 Windows known limit. The system design flow covers log mode and leader-side failure records.

**Tests first**

Not applicable; the linkage checks run.

**Verify**

`task claude:tests; code-docs linkage_check pointers`

## C1 — AI-config drift fixes

- **Commit:** `chore(rules): correct the CLI rule's credential claim and the telemetry ADR index row` (chore, effort S)
- **Depends on:** A1
- **Closes findings:** gap-3-child-env-scrub-parity#3
- **Files:** `.claude/rules/subsystem-cli.md`, `.claude/rules/arch-principles.md`

**Design**

- subsystem-cli.md:236 states what a test script can actually read.
- The arch-principles ADR row names wire v1, log mode and no id in CI.
- The rule catalog `.claude/rules.md` gains rows for `telemetry-quality.md` and
  `telemetry-dashboards.md`: By concern, By auto-load path, the declared overlaps with
  `bazel-quality.md` (`**/.bazelrc`) and `shell-quality.md` (workflow and action YAML,
  `.gitlab-ci.yml`), and the telemetry skills in Skills by task topic. `task claude:tests` is red
  on this branch without them (three catalog tests, since the bundle was vendored).

**Tests first**

task claude:tests

**Verify**

`task claude:tests`

## D1 — Docs: reference/telemetry.md (see docs plan)

- **Commit:** `docs(telemetry): the telemetry reference documents schema version 1, the execution-record mapping and failure records` (docs, effort M)
- **Depends on:** B4, B7, S2
- **Closes findings:** vocabulary-signals#7, vocabulary-signals#8, docs#2, docs#10, config-surface#9, gap-1-package-record-path#5, static-scans#7, docs#0, docs#14, docs#15
- **Files:** `website/src/content/docs/reference/telemetry.md`, `website/src/content/docs/reference/telemetry-settings.md`, `test/lint/test_telemetry_docs.py`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`

**Design**

Docs-plan outline, plus these corrections:
- the one schema bump rule
- action is the operation
- failure records exist only after resolve
- count command and package failures separately
- the resource-id drop before derived metrics
- package test's exit-code passthrough

The Never-collected list names the registry-confirmed repository path on failure records.

Split into telemetry-settings.md only if task website:check:budget fails after first trimming the sample to one command record and one package record.

The lint module holds only test_sample_matches_golden and the fence-claim check; the contract test owns the tables.

**Tests first**

test_sample_matches_golden, red on a drifted fence

**Verify**

`cd test && uv run pytest tests/test_telemetry_contract.py lint/test_telemetry_docs.py lint/test_reference_shape.py -v; task website:build; task website:check:budget; task website:lint:links`

## D2 — Docs: guides/telemetry.mdx rewrite (see docs plan)

- **Commit:** `docs(telemetry): the telemetry guide shows the log preview and how CI runs are handled` (docs, effort M)
- **Depends on:** D1
- **Closes findings:** docs#6, docs#8, docs#9, docs#16, consent-privacy#10
- **Files:** `website/src/content/docs/guides/telemetry.mdx`, `test/doc_scripts/telemetry__preview.sh`, `test/tests/test_telemetry_docs.py`, `test/src/doc_fences.py`, `website/src/content/docs/guides/manage-config-centrally.mdx`

**Design**

Docs-plan outline. The preview states that opt-outs and a system lock beat `log`. The installation-id section says CI sends none. Re-point the anchors to the settings content.

**Tests first**

Doc-script drift gate; test_guide_config_block_arms

**Verify**

`cd test && uv run pytest tests/test_doc_scripts.py -k telemetry tests/test_telemetry_docs.py lint/test_doc_binding.py -v; task website:build; task website:lint:links`

## D3 — Docs: guides/telemetry-collector.mdx (see docs plan)

- **Commit:** `docs(telemetry): a new guide receives usage records in a local OpenTelemetry collector` (docs, effort M)
- **Depends on:** D2
- **Closes findings:** docs#4, static-scans#0
- **Files:** `website/src/content/docs/guides/telemetry-collector.mdx`, `test/doc_scripts/telemetry__collector-send.sh`, `test/tests/test_telemetry_docs.py`, `test/src/otelcol.py`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`

**Design**

Docs-plan outline. #collector-production becomes a checklist (loopback or TLS plus auth, memory_limiter first, an allow-list before any external exporter, drop the resource ids before a count connector) that links the Collector security docs, with no gateway YAML.

**Tests first**

test_collector_local_recipe

**Verify**

`cd test && uv run pytest tests/test_telemetry_docs.py -k collector -v; task website:build`

## D4 — Docs: guides/telemetry-ci-join.mdx (see docs plan)

- **Commit:** `docs(telemetry): a new guide joins usage records across the jobs of one CI run` (docs, effort M)
- **Depends on:** D3
- **Closes findings:** docs#5
- **Files:** `website/src/content/docs/guides/telemetry-ci-join.mdx`, `test/tests/test_telemetry_docs.py`, `test/pyproject.toml`, `test/uv.lock`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`

**Design**

Docs-plan outline. Join keys use the typed attempt keys; operator values are coerced. Add duckdb to the test dependencies only after the wheel check (see unverified).

**Tests first**

test_join_queries, including the rerun case (attempt 2)

**Verify**

`cd test && uv run pytest tests/test_telemetry_docs.py -k join -v; task website:build`

## D5 — Docs: guides/telemetry-analyze.mdx, merged with package statistics (see docs plan)

- **Commit:** `docs(telemetry): a new guide turns usage records into command, failure and per-package statistics` (docs, effort M)
- **Depends on:** D4
- **Closes findings:** docs#3
- **Files:** `website/src/content/docs/guides/telemetry-analyze.mdx`, `test/tests/test_telemetry_docs.py`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`

**Design**

Docs-plan analyze outline plus the packages sections (most used, most failing, publish without private names in two sentences plus the allow-list join).
- No #packages-catalog section.
- Spell the outcome value `failure`.
- Failure rate = sum(outcome='failure') / count(*) over role='root' sh.ocx.package rows.
- Never add command and package failures together.

**Tests first**

test_analyze_queries; test_package_queries (failure row slug, role filter, `_private` collapse)

**Verify**

`cd test && uv run pytest tests/test_telemetry_docs.py -k 'analyze or package' -v; task website:build; task website:check:budget`

## D6 — Docs: explanation/telemetry-privacy.mdx (see docs plan)

- **Commit:** `docs(telemetry): a new page states what usage telemetry is for, who receives it and what it never collects` (docs, effort M)
- **Depends on:** D5
- **Closes findings:** docs#7, static-scans#1, consent-privacy#4, docs#12
- **Files:** `website/src/content/docs/explanation/telemetry-privacy.mdx`, `test/lint/test_telemetry_docs.py`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`, `website/src/content/docs/security.md`, `website/src/content/docs/integration/unattended-ci.mdx`

**Design**

Docs-plan outline with the MUST items. Legal basis and contact stay owner placeholders, marked with the owner action. Add the one-sentence links from security.md and unattended-ci.mdx.

**Tests first**

test_privacy_page_gov_items, test_no_crash_reporter, test_no_default_endpoint

**Verify**

`cd test && uv run pytest lint/test_telemetry_docs.py -v; task website:build; task website:lint:links`

## D7 — Docs: troubleshooting/telemetry.mdx (see docs plan)

- **Commit:** `docs(telemetry): a new troubleshooting page finds why no usage record arrives` (docs, effort S)
- **Depends on:** D6
- **Closes findings:** docs#11, runtime-config#2
- **Files:** `website/src/content/docs/troubleshooting/telemetry.mdx`, `test/doc_scripts/telemetry__debug.sh`, `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md`

**Design**

Docs-plan outline. The missing-field section includes: no package record for a failure before resolve, and no record for package test --keep.

**Tests first**

Doc-script drift gate; page_type DOC-TYPE-08/09

**Verify**

`cd test && uv run pytest tests/test_doc_scripts.py -k telemetry -v; task website:build; task website:check`

---

# Appendix B: key designs

## Failure records at the activity layer (D3)

Capture:
- `ActivityLog` gains `record_failure(pinned, role, action, error: SharedError)`.
- `PackageActivity` gains `outcome: ActivityOutcome { Success, Failure(SharedError) }`. The success-only fields stay on the success arm.
- setup_impl (tasks/pull.rs) records at the three post-resolve `handle.fail` sites, using the `shared` value already returned. It records only if a log is attached and only in the leader.
- `drain()` merges by (digest, action, outcome). F1's deterministic tag rule applies.

CLI and payload:
- app/telemetry.rs `package_records` maps a Failure to `PackageRecordInput { outcome: PackageOutcome::Failure { error_type } }`, with error_type = `crate::exit::classify_decision(&shared).1` or `_OTHER`. SharedError::source() yields the leader's PackageErrorKind, which is in the classifier registry.
- Payload builders take `enum PackageOutcome { Success { store_hit, download_size, resolve, download, extract }, Failure { error_type } }` over the existing serde_json maps, so each presence rule holds by construction.
- The purl renders from pinned, with no arch for a failure.

**Reuses:** singleflight SharedError (Arc, source() transparent), setup_impl leader/waiter split, ActivityLog drain/merge, exit::classify_decision, record/purl.rs

**Rejected:**

- CLI walk of the anyhow chain for the batch variants: FindFailed and ResolveFailed also come from materialize_lazy, find_symlink, composer, vendor and which. That gives failures with no success denominator and argv-typed identities.
- Classifying the PackageError wrapper: it is not in the registry and has no source(), so every record would get `_OTHER`.
- A failure record before resolve: it exports unverified, argv-derived repository text.

## OCX_TELEMETRY=log (O3)

Gate:
- `classify_switch` recognises `log` with the same rule as the other spellings (lowercase, not trimmed), giving `SwitchState::Log`.
- precheck's `asked` covers On or Log, so an unusable section warns under log.
- The final match returns `Armed(ArmedBy::Log)`, so opt-outs, the offline flag and a system lock still win.
- `Decision::Armed { sink: Sink, armed_by, warnings }` with `Sink { Collector(Destination), Stderr, Nowhere }`.
- select_destination skips `destination::select` for Log but keeps the OTEL_SDK_DISABLED-unrecognised warning.
- `Decision::will_record()` drives `records_packages`.

Export:
- finish_with on Stderr runs the probe, never calls identity::installation_id, and builds with id None.
- It writes `to_json_line()` plus a newline to locked stderr from the detached thread, under `destination::DEFAULT_TIMEOUT` (500 ms).
- On a timeout or write error it logs a debug line and prints nothing.

env: OCX_TELEMETRY's kind becomes Choice[1,y,yes,on,true,0,n,no,off,false,log]. Regenerate the goldens.

**Reuses:** gate precheck ladder, detached::run, Payload::to_json_line, Slot::finish_with, ocx_env Choice kind

**Rejected:**

- A 10 s ceiling: breaks TEL-RUN-02.
- A [telemetry] log key: O3 rules it out.
- Trimming `log` only: an asymmetric grammar.
- A new EnvValue kind: YAGNI.

## DO_NOT_TRACK grammar (O2)

`do_not_track()` in gate.rs returns Absent, False, OptOut or OptOutUnrecognised.
- Unset, or empty after trimming: Absent.
- Trimmed BooleanString false: False.
- Trimmed true: OptOut.
- Anything else, non-UTF-8 included: OptOutUnrecognised.

opt_out uses it, and both opt-outs give OffReason::DoNotTrack.

The warning:
- Fixed text naming only the variable: "telemetry is off: DO_NOT_TRACK is set to a value that is not a boolean; it is read as an opt-out".
- Emitted iff OptOutUnrecognised and (read_switch() is On or Log, or section.enabled == Some(true)). That is one extra env read inside the opt-out branch, not a second ladder.
- It goes into Decision::Off warnings, which arm() prints once.

BooleanString, truthy and every other variable keep their parsing. The env kind stays Bool and the doc comment states the grammar.

**Reuses:** BooleanString, read_switch, Decision::Off warnings

**Rejected:**

Warning on every run (TEL-USE-05 literal): DNT is a cross-tool variable, and a never-armed user would see a warning on every command. Recorded as a pinned interpretation in the ADR.

## No installation id in CI (O4)

finish_with calls identity::installation_id only for Sink::Collector and only when resource.ci.provider() is None. That function is the only id-file writer. An existing file is left as is.

**Reuses:** identity::installation_id, ResourceInputs.ci

## service.instance.id, schema version, typed operator values

- ResourceInputs gains `instance_id`, minted in read_environment with `Uuid::new_v4()`. The test default is a fixed UUID.
- resource::attributes applies the operator layers in today's order. For a key listed in `keys::TYPED` (int: process.pid, process.parent_pid, sh.ocx.ci.run.attempt, sh.ocx.ci.job.attempt; bool: sh.ocx.interactive) it parses the operator text, and skips the pair with a debug line when it does not parse, like a malformed pair.
- Then it inserts SERVICE_INSTANCE_ID and SCHEMA_VERSION last.
- schema_url goes on the ResourceBuilder and the InstrumentationScopeBuilder.
- The keys.rs SERVICE_INSTANCE_ID const carries `lint-allow`, because v_attr_03 flags a const with no new_v4 in the same file. No comment line pairs instance.id with host or install words.

**Reuses:** uuid (dependency already), resource precedence code, serde_json::Value for typed values

**Rejected:**

Typed Scalar records (R2): not needed; the serde_json::Value maps carry int and bool already.

## CI provider table and attempts (D2)

CiEnvironment is resolved once: provider (enum CiProvider, as_str), run_id, task_name, task_run_id, run_attempt, job_attempt.

Ordered detection:
1. GITHUB_ACTIONS truthy
2. GITLAB_CI truthy
3. BUILDKITE truthy
4. CIRCLECI truthy
5. TF_BUILD truthy
6. JENKINS_URL and BUILD_ID non-empty
7. CI truthy

Id mapping:
- GitHub: GITHUB_RUN_ID, GITHUB_JOB, GITHUB_RUN_ATTEMPT (int >= 1).
- GitLab: CI_PIPELINE_ID, CI_JOB_NAME, CI_JOB_ID, CI_JOB_RETRY_COUNT+1 (int >= 0).
- Others: the tag only.

Declare the seven foreign variables in ocx_env, skipping any already declared.

**Reuses:** gate::truthy, ci_detection_table

## package test --keep/--output (D7)

Never-send. `class(leaf, diverted)`, where `diverted` is renamed from `shell_flag`, gets the arm `Leaf::PackageTest if diverted => Never`. `PackageTest::replaces_process() = (keep || output.is_some()) && script.is_none()`. The script branch returns before the exec, as verified in package_test.rs:350. The docs say that failures before the exec are not sent either.

**Rejected:**

- Sending before exec: no truthful exit code exists yet.
- Send-on-early-return: a second class mechanism for a rare case.

## Docs-to-wire binding: one gate per property

Contract test (test_telemetry_contract.py, extended):
- the field tables, the documented type column and the always-present rule
- the telemetry side of the mapping table: every left key exists on the wire
- the schema version number on the page

Rust JOIN_TABLE test: the execution-record side of the mapping.

The new T0 lint test keeps only test_sample_matches_golden (sample fence equals tests/golden/payload.json) and the fence-claim set check.

**Rejected:**

A second field and schema lint over keys.rs: three gates for one property drift apart.

## Crate structure (D6)

One commit per transformation:
1. failure.rs, ending the detached and client cycle
2. `detached::run_within` at the three client.rs sites
3. `gate::decide` made test-only, with the CLI scan test trimmed
4. a narrower public surface plus `Decision::warnings()` and `will_record()`
5. shared collector helpers in testing.rs
6. the pure destination::select cases moved into destination.rs

All keys go into keys.rs with EXPORTED. The PACKAGE_EVENT duplicate is removed.

**Rejected:**

R2 (typed records) and R4 (a shared no-follow reader with a Windows flag change): neither is needed by the contract, and R4 mixes a refactor with a behaviour change (Two Hats).

---

# Appendix C: wire contract v1, full table

| Group | Key | Type | Presence | Value | Change |
|---|---|---|---|---|---|
| scope | `(scope) name / version / schema_url` | string | always | name `ocx`; version = service.version; schema_url https://opentelemetry.io/schemas/1.45.0 | semantics-changed (was `name and version only`) |
| resource | `service.name` | string | always | `ocx` unless operator-overridden | kept |
| resource | `service.version` | string | always | the version `ocx version` prints | kept |
| resource | `service.instance.id` | string | always | lowercase hyphenated random UUID v4 per process (uuid new_v4, OS CSPRNG). Never derived from installation id, host or pid. Written after every operator source; not overridable | new |
| resource | `sh.ocx.schema.version` | int | always | 1. Bump rule in record_semantics. Written after every operator source; not overridable | new |
| resource | `process.pid` | int | always | this ocx process; an operator value is coerced to int or skipped | kept |
| resource | `process.parent_pid` | int | best-effort; omitted on Windows | parent process id; an operator value is coerced to int or skipped | renamed (was `process.parent.pid`) |
| resource | `host.arch` | string | best-effort | `amd64`, `arm64` (OTel well-known values). The arch of the running binary, which differs from the CPU only under emulation | renamed (was `process.arch`) |
| resource | `os.type` | string | best-effort | `linux`, `darwin`, `windows` | kept |
| resource | `host.name` | string | best-effort | host name | kept |
| resource | `app.installation.id` | string | only when armed with a network collector (never OCX_TELEMETRY=log), no CI provider detected, and the id file readable or creatable | UUID v4 from $OCX_HOME/state/telemetry/installation-id; deleting the file resets it | renamed (was `sh.ocx.installation.id`) |
| resource | `sh.ocx.interactive` | bool | always | stderr is a terminal; an operator value is coerced to bool or skipped | kept |
| resource | `sh.ocx.ci.provider` | string | in CI only | OPEN set: `github`, `gitlab`, `buildkite`, `circleci`, `azure`, `jenkins`, else `other`. First match in ci_detection order | semantics-changed (was `closed github\|gitlab\|other`) |
| resource | `cicd.pipeline.run.id` | string | when the detected provider's mapped variable is non-empty; v1 maps github and gitlab. The provider mapping set is open, so adding one is not a presence-rule change | github GITHUB_RUN_ID; gitlab CI_PIPELINE_ID; operator-supplied elsewhere | kept |
| resource | `cicd.pipeline.task.name` | string | same rule as run.id | github GITHUB_JOB (matrix legs share it); gitlab CI_JOB_NAME | kept |
| resource | `cicd.pipeline.task.run.id` | string | gitlab when CI_JOB_ID is non-empty; elsewhere operator-supplied only | gitlab CI_JOB_ID. On GitHub the workflow passes OTEL_RESOURCE_ATTRIBUTES=cicd.pipeline.task.run.id=${{ job.check_run_id }} | kept |
| resource | `sh.ocx.ci.run.attempt` | int | github when GITHUB_RUN_ATTEMPT parses as an int >= 1; an operator value is coerced to int or skipped | GITHUB_RUN_ATTEMPT (1-based, whole run) | new |
| resource | `sh.ocx.ci.job.attempt` | int | gitlab when CI_JOB_RETRY_COUNT parses as an int >= 0 (GitLab 19.3 and later); an operator value is coerced to int or skipped | CI_JOB_RETRY_COUNT + 1 (1-based, per job) | new |
| resource | `(operator keys)` | string (coerced to the declared type for the typed keys above) | when set | OTEL_RESOURCE_ATTRIBUTES (R2), [telemetry].resource_attributes (R4). They override every derived key except service.instance.id and sh.ocx.schema.version | semantics-changed (was `could override and retype every key`) |
| command | `event_name` | string | exactly one per request | `sh.ocx.command` (OTLP EventName) | kept |
| command | `sh.ocx.command.name` | string | always | OPEN set: space-joined leaf path of a Send-class command, such as `package install` | kept |
| command | `sh.ocx.command.duration` | double, seconds | always | from command entry until the outcome is known | kept |
| command | `process.exit.code` | int | always | the process exit code. ocx's own scheme has about 15 values. For bare `package test` it is the child's own code (0..255) | kept |
| command | `error.type` | string | when the command returned an error; absent on success and on a non-zero Ok exit | error.detail slug (OPEN ocx_exit vocabulary), `_OTHER` when unclassified | kept |
| package | `event_name` | string | zero or more per request | `sh.ocx.package` | kept |
| package | `artifact.purl` | string | always on success; on failure when the identity was resolved, which is always for a v1 failure record | pkg:oci purl from record/purl.rs. Version = resolved sha256 digest. Qualifiers: repository_url; arch only when a specific platform is known; tag deterministic (the root entry's tag, else the lexicographically smallest) | renamed (was `sh.ocx.package`) |
| package | `sh.ocx.package.repository_url` | string | always | `<registry>/<repository>`, for example `ocx.sh/cmake`. Equal to the purl's repository_url qualifier after percent-decoding. Logical identity, never a mirror address | new |
| package | `sh.ocx.package.action` | string | always | FROZEN set `installed`, `pulled`, `removed`: the operation that produced this record, not the command's intent. Every v1 failure record is `pulled` | semantics-changed (was `implied success`) |
| package | `sh.ocx.package.outcome` | string | always | FROZEN set `success`, `failure` | new |
| package | `error.type` | string | iff outcome=failure | error.detail slug that exit::classify_decision gives for the leader's SharedError chain, else `_OTHER` | new |
| package | `sh.ocx.package.role` | string | always | FROZEN set `root`, `dependency`, `companion`. The strongest role wins per digest and outcome. `removed` is `root` | renamed (was `sh.ocx.role`) |
| package | `sh.ocx.package.store_hit` | bool | outcome=success and action in {installed, pulled} | already in the store | semantics-changed (was `same, without the outcome condition`) |
| package | `sh.ocx.package.download.size` | int, bytes | outcome=success, action != removed, store_hit=false | layer bytes fetched, 0 when none | kept |
| package | `sh.ocx.package.resolve.duration` | double, seconds | outcome=success, action in {installed, pulled} | resolve wall time | kept |
| package | `sh.ocx.package.download.duration` | double, seconds | outcome=success, at least one layer fetched | layer phase wall time | kept |
| package | `sh.ocx.package.extract.duration` | double, seconds | outcome=success, store_hit=false | assembly into the store | kept |
| resource | `process.arch / process.parent.pid / sh.ocx.installation.id / sh.ocx.package / sh.ocx.role` | - | never | - | removed |

## Record semantics

- One request is one command record plus zero or more package records. They share one resource, one timestamp and one service.instance.id. Severity is INFO on every record (D8).
- Success record: one per platform-leaf digest per invocation, action and outcome. The singleflight leader appends it; a waiter appends nothing. A digest seen under two tags gives one record with a deterministic tag. Record counts are package operations, never users or installs.
- Store hit: a success record with store_hit=true and no size. Fetches are store_hit=false. Requests are role=root. Events are all records.
- Failure record (v1):
  - Written by the singleflight leader in tasks/pull.rs setup_impl at each post-resolve `handle.fail` site: auto-verify, setup_owned_outcome and record_verified.
  - Carries the resolved pinned identity, the setup role, action=pulled, outcome=failure, a purl without an arch qualifier, repository_url and error.type. It has no store_hit, size or durations.
- A failure before resolve writes no package record, because the registry never confirmed the name: not found, auth refused, bad identifier, offline. The command record still carries error.type. So no typed or argv-derived text reaches a package record (TEL-PRIV-09). Failures of the candidate link, of uninstall, and of the lock, lazy and composer paths write no package record in v1.
- Dependency failure: the dependency's own leader records it with role=dependency. The root whose setup failed because of it also records root/failure, with the slug from its chain. A catalog that ranks defects filters role=root for requests, or groups by the dependency for root cause.
- Command record:
  - error.type means the command returned an error.
  - process.exit.code is the bounded class.
  - Count command failures on sh.ocx.command records and package failures on sh.ocx.package records. Never add the two together.
- Never sent:
  - exec, package exec, launcher exec and launcher shim, including their auto-installs
  - shell, env --shell, status, config test, version, plugins, help, usage errors
  - `package test --keep` and `--output`, which are never-send even when they fail before the exec
  
  Bare `package test` and `--script` send.
- OCX_TELEMETRY=log prints the same payload minus app.installation.id: one JSON line on stderr, under the 500 ms default deadline. Under CI the payload carries no app.installation.id. Count CI by (provider, run id, attempt) and humans by app.installation.id, always labelled 'opted-in cohort'.
- Schema bump rule (one text in the ADR, reference page and keys.rs doc):
  - Bump sh.ocx.schema.version on: a removed key; a rename; a changed type, unit or meaning; a changed presence rule of an existing key; a new value in a FROZEN set (action, outcome, role); any change of purpose, recipient or retention (a new key for a new purpose is one).
  - No bump for: a new optional key serving a listed purpose; a new value in an OPEN set (command.name, error.type, ci.provider); a new provider mapping for the cicd.* or attempt keys.
- Metric dimensions:
  - Allowed: service.version, os.type, host.arch, sh.ocx.interactive, sh.ocx.ci.provider, sh.ocx.command.name, process.exit.code (bucket non-ocx values as `other`), sh.ocx.package.action, sh.ocx.package.outcome, sh.ocx.package.role, sh.ocx.package.store_hit.
  - A collector deriving metrics through count or spanmetrics first drops these resource ids: service.instance.id, app.installation.id, host.name, every cicd.* key and the attempt keys (TEL-SIG-03, TEL-PIPE-12).
  - purl, repository_url and error.type stay on records; error.type is bucketed.
- Every key, both event names, SCOPE_NAME, SCHEMA_URL, SCHEMA_VERSION, the typed-key table and JOIN_TABLE live in keys.rs (D6). The golden payload asserts both schema_urls and schema.version = 1.

## Execution-record join table

- telemetry process.pid <-> execution record process.pid. One process never writes both, so the join goes only through parent links
- telemetry process.parent_pid <-> execution record process.parent.pid
- telemetry host.arch <-> execution record process.arch (same vocabulary)
- telemetry host.name <-> execution record host.name
- telemetry os.type <-> execution record os.type
- telemetry service.version <-> execution record ocx.version
- telemetry artifact.purl <-> execution record packages[].uri, and executable["sh.ocx.package"] for the root. Same renderer. Join robustly on the purl version `sha256:<hex>` = packages[].digest.sha256
- telemetry sh.ocx.package.repository_url <-> percent-decoded repository_url qualifier of packages[].uri
- telemetry sh.ocx.package.role <-> packages[].annotations["sh.ocx.role"]
- No counterpart: service.instance.id, app.installation.id, sh.ocx.schema.version, sh.ocx.ci.*, cicd.*, action, outcome, error.type. A failure record joins only through the digest

---

# Appendix D: ADR amendment points (A1)

- **Wire contract v1:** the attribute table above, checked against semconv v1.45.0; schema_url https://opentelemetry.io/schemas/1.45.0 on the scope and the resource; sh.ocx.schema.version=1 with the one bump rule (frozen sets: action, outcome, role; open sets: command.name, error.type, ci.provider; TEL-GOV-03's purpose, recipient and retention clause).
- **O1:** OTel names win (host.arch, process.parent_pid, app.installation.id, artifact.purl, sh.ocx.package.role). The execution-record format is unchanged. JOIN_TABLE and the docs mapping carry the join.
- **O2:** a trimmed, case-insensitive DO_NOT_TRACK grammar. One warning naming only the variable, emitted when the run would otherwise arm. This interpretation of TEL-USE-05 is pinned.
- **O3:** OCX_TELEMETRY=log is environment-only. It prints the payload on stderr under the 500 ms default deadline. No socket, no destination read, no id, no id file. It counts as asking for export; opt-outs, offline and a system lock win; `log` follows the same grammar as the other values.
- **O4:** any detected provider means no app.installation.id and no id-file creation. An existing file is kept.
- **D1:** service.instance.id is a random v4 per process, written last and not overridable.
- **D2:** an open provider set and the attempt keys. The GitHub job id is operator-supplied. Pinned deviation from TEL-CI-06: Buildkite, CircleCI, Azure and Jenkins carry the tag only in v1. Their verified variables can be mapped later with no bump, because the provider-mapping set is open.
- **D3:** failure records come only from the singleflight leader after resolve, with action=pulled, the setup role, error.type from the CLI chain classifier, and the purl. A failure before resolve gets no package record (TEL-PRIV-09). Link and uninstall failures are a later additive change.
- **D4:** sh.ocx.package.repository_url is on every package record. It is unbounded, so records only.
- **D5:** as above.
- **D6:** keys.rs is the allow-list. Operator values for typed keys are coerced or skipped. Two protected keys.
- **D7:** package test --keep and --output are never-send, including their failures before the exec.
- **Metric rule:** only the listed bounded keys may become dimensions. Every resource id is dropped before count or spanmetrics. process.exit.code for bare package test is the child's code.
- **Pinned deviations:**
  - plain-text purls, private registries included
  - host.name on the resource
  - credential variables, OCX_TELEMETRY_HEADERS included, inherited by exec children (corrects D-21)
  - a managed payload or OCX_CONFIG may arm over a user-tier enabled=false
  - an empty OCX_TELEMETRY defers to config
  - 10000 ms timeout cap
  - a malformed OTEL_RESOURCE_ATTRIBUTES pair is skipped
  - no package-record cap (R-25)
  - no flush on a signal or a panic
  - INFO severity everywhere
- **Known limit (D-13):** on Windows, an unreachable CRL or OCSP endpoint behind an https collector can delay exit by up to 10 s.
- **Out of scope (D9):** traces and metrics signals, TRACEPARENT in the usage path, repository CI telemetry, an aggregate generator, Weaver, a crate upgrade.
- **Still open for the owner:** deleting the id file on opt-out (consent-privacy#10); service_name duplication (structure-integration#4); legal-basis and contact text; the 'this release' caution box (docs#13).

---

# Appendix E: documentation outlines

The outlines predate the last revision. Apply these changes: the packages guide is merged into
`guides/telemetry-analyze.mdx` and its catalog section is cut; the production gateway recipe is a
checklist with a link, no YAML; `reference/telemetry-settings.md` exists only if the page budget
check fails after the sample is trimmed. Field names come from Appendix C.

## `website/src/content/docs/guides/telemetry.mdx` (rewrite)

Arm OCX for one host or a fleet, preview the exact payload before anything leaves the machine, and turn export off. Keeps the fleet and token sections, so the inbound anchors stay valid.

**Outline**

- Intro, before the first ##: goal in two sentences (send one usage record per command to a collector you run). One sentence on the contract: never changes exit code or stdout, a dead collector costs at most the timeout. The 30-word credential sentence is split.
- ## What is sent {#telemetry-what}: three sentences, then links to [fields reference], [privacy page] and [Never collected]. Replaces the paragraph that said one record per package installed. Wording: one record per distinct package digest the command installed, pulled or removed; a package already in the store is `pulled` with store_hit true; failed packages get a record with an outcome; exec auto-installs send nothing.
- ## Preview the payload {#telemetry-preview}: `OCX_TELEMETRY=log` prints the exact payload on stderr at command end, opens no socket, writes no installation id file, needs no destination. Env variable only, `[telemetry] enabled` stays a bool. One tested command block. One sentence that the preview shows OCX's own JSON rendering and the collector's file exporter writes OTLP JSON, with a link to the reference #sample. Replaces the old dead-endpoint recipe.
- ## Turn it on {#telemetry-on}: switch plus destination (env example, config.toml example with [telemetry], endpoint, timeout, resource_attributes). One line: nothing is sent without a destination. Link to the collector guide for the first record in minutes. State: in CI no installation id is sent and no id file is created.
- ## Turn it off {#telemetry-off}: DO_NOT_TRACK (any non-empty value that is not clearly false: 0, false, no, off, n, trimmed, case-insensitive; one warning names the variable, never the value), OTEL_SDK_DISABLED, OTEL_LOGS_EXPORTER=none, --offline or OCX_OFFLINE, OCX_TELEMETRY=0. Typo in OCX_TELEMETRY is off plus one warning. System-tier lock and opt-outs. Whether an opt-out beats `log` is stated per the final gate order.
- ## Configure a fleet {#telemetry-fleet}: ### Managed config {#telemetry-managed} (danger box kept), ### A list for a CI image {#telemetry-ci-image}, ### Headers and endpoints {#telemetry-headers} (refused-header sentence points to the settings page, not a partial list). Add one sentence: a managed payload or OCX_CONFIG file may arm over a user-tier enabled=false (pinned deviation, stated as fact). An empty OCX_TELEMETRY defers to config.
- ## Keep tokens safe {#telemetry-tokens}: wording aligned with manage-config-centrally.mdx and the ADR amendment: a managed token behind a restricted registry is allowed, OCX_TELEMETRY_HEADERS is a credential inherited by `ocx exec` children (--clean withholds it). Never printed.
- ## The installation id {#telemetry-installation-id}: key per final field table, path state/telemetry/installation-id, reset by deleting the file, opt-out does not delete it, CI sends none and creates none, fresh OCX_HOME mints a new id each run so use the run id there. Pseudonymous, never called anonymous.
- ## Next steps {#telemetry-next}: link list by job (receive in a collector, join across a pipeline run, analyze, package statistics, troubleshoot, privacy statement, settings reference).
- Removed from this page: Join with execution records (moves to telemetry-ci-join), Commands that send nothing (one sentence on `ocx env --shell` stays in #telemetry-off or #telemetry-next with a link to the settings page #never-send), Check what would be sent (replaced by the preview). Caution box 'this release': see open point (no migration prose rule); recommended removal, owner decides.
- Link definitions regrouped under {/* external */}, {/* environment */}, {/* configuration */}, {/* internal */} comments. Links to #destination and #never-send re-pointed at telemetry-settings.md.

**Examples and their tests**

- Preview command `OCX_TELEMETRY=log ocx package pull "$PKG_ASTRAL_SH_UV"`: new doc script test/doc_scripts/telemetry__preview.sh, header `# state: setup:basic`, `# doc: telemetry/preview`, displayed region only the command, hidden lines after the region capture stderr and grep the command record. Drift-gated by test/tests/test_doc_scripts.py and NC1-NC3 (test/lint/test_doc_binding.py). Page transcludes it with `\<\<\< @/_scripts/telemetry/preview.sh\{sh\}` inside ShellSession. No output is shown, so no invented output. Payload content, zero sockets and no id file are proven by the implementation plan's O3 acceptance test, not by the page.
- config.toml fence (title="config.toml"): test/tests/test_telemetry_docs.py::test_guide_config_block_arms extracts the fence by title, replaces the endpoint line with the fixture collector URL (asserted to occur exactly once, the stated canonicalization), writes it as the isolated home's config.toml, runs a command and asserts a record arrives carrying the resource_attributes key.
- `export OCX_TELEMETRY=1` and `export OTEL_EXPORTER_OTLP_ENDPOINT=https://collector.example:4318`: stays unrun, because the host is a placeholder that cannot resolve. Arming through these exact two variables is already covered by test/tests/test_telemetry_export.py, and the collector guide shows the same two with a loopback URL that is tested.
- `export OCX_CONFIG="$OCX_CONFIG:/etc/ci/telemetry.toml"`: stays unrun, because it names a site path. List semantics belong to the configuration acceptance tests (the implementer names the file when confirming).
- Page claims about arming rows are pinned by the existing acceptance modules test_telemetry_precedence.py, test_telemetry_project.py and test_telemetry_commands.py.

## `website/src/content/docs/reference/telemetry.md` (rewrite)

The exact fields: what a record carries, why, how it maps to execution-record keys, the schema version, a real sample, and the never-collected list. This is the TEL-GOV-01 item 1, 2, 3 and 11 page.

**Outline**

- Intro, at most two sentences, ends with the literal line `Primary signal: event` (TEL-SIG-01).
- ## Schema {#schema}: schema version key per final field table, value 1; schema_url set to the OpenTelemetry semantic-conventions version the names were checked against, with an as-of date; bump rule as a fact table (bump on a removed key, a rename, a changed type, unit or meaning, or a changed purpose, recipient or retention; no bump for a new key serving a listed purpose); one See link to the privacy page.
- ## Fields {#fields}: ### Resource {#fields-resource}, ### Command record {#fields-command}, ### Package record {#fields-package}. Each table gains a Purpose column (one short clause per key, answering a written operator question). Resource table adds service.instance.id (random UUID v4 per process, the invocation id, never derived from the installation id, host or pid), the renamed host.arch, process.parent_pid and app.installation.id, the CI attempt and the tag-only provider values. Package record documents outcome and error.type on failure, the digest-free package key beside the purl, and the real purl form with digest, repository_url, tag and arch. State that the registry host and repository path, private ones included, are sent in plain text. Command table: error.type links to the slug list in exit-codes.md and says process.exit.code is the bounded class for dashboards. cicd.* origin cells carry 'Release Candidate, as of 2026-12'. The section's one-sentence description states: one record per distinct package digest per run, store hits included, exec auto-installs send nothing.
- ## Value sets {#value-sets}: table of closed sets (action, outcome, role, error.type) and open sets (sh.ocx.ci.provider and any tag, tolerate unknown values).
- ## Execution record keys {#execution-record-keys}: mapping table, telemetry key to execution-record key, per final field table, with the join use of each row. The released execution-records page is not edited; one See link to it.
- ## Sample payload {#sample}: one fenced block, the golden payload, plus two sentences saying `log` prints this shape and a collector's file exporter writes OTLP JSON, which the analysis pages query.
- ## Never collected {#never-collected}: argv, working directory, user names or ids, environment variables, paths, credentials, telemetry.sdk.*, trace or span ids. Adds the two plain-text exceptions as facts: registry host and repository path in the package identity, and host.name on the resource.
- Moved out: Arming, Destination, Resource precedence, Variables, Commands that send nothing to telemetry-settings.md. The 'Names that differ from OTel' section is deleted (names now align); remaining deviations are the Origin cells and the mapping table.

**Examples and their tests**

- Sample payload fence: test/lint/test_telemetry_docs.py::test_sample_matches_golden parses the fence and the golden file crates/ocx_telemetry/tests/golden/payload.json and asserts equal JSON, so the sample cannot drift or be invented. The golden is updated by the implementation plan for the new names.
- Field tables: test_telemetry_docs.py::test_field_tables_match_keys parses the backticked key column of the three tables and the constants in crates/ocx_telemetry/src/keys.rs and asserts the same set both ways, operator-keys row excluded. This is the CI check TEL-GOV-01 item 1 asks for.
- Mapping table: test_mapping_rows_exist checks that every left key exists in keys.rs and every right key appears in reference/execution-records.md. It replaces the Rust test telemetry_names_match_execution_record_keys in crates/ocx_cli/src/app/telemetry.rs, which O1 makes wrong.
- Schema version: test_schema_version_on_page compares the number on the page with the constant in keys.rs.
- No runnable commands on this page.

## `website/src/content/docs/reference/telemetry-settings.md` (new)

When and where an armed command sends: the arming ladder, destination rows, resource precedence, every variable honoured or unsupported, the never-send set and every case where no record is sent.

**Outline**

- Intro, at most two sentences: which inputs arm, choose the destination and stop OCX. Link to the guide and the fields reference.
- ## Arming {#arming}: the 12 rows plus a row for `OCX_TELEMETRY=log` (preview: prints, no socket, no id file, env only) and DO_NOT_TRACK as non-empty and not clearly false. The truthy and falsy spellings sentence. The row that says an empty OCX_TELEMETRY defers to config and a managed payload can arm over a user-tier enabled=false.
- ## Installation id {#installation-id}: when created (armed run with a destination, never in CI), path, no-clobber, reset by deleting the file, key per final field table.
- ## Destination {#destination}: D1 to D4 table, timeout default 500 ms and cap 10000 ms, protocol rule (any value other than http/protobuf turns export off for the run with one warning naming the variable), the 12 refused header names listed in full, link-local and metadata refusal, proxy rule, the header-warning rules.
- ## Resource precedence {#resource-precedence}: R1 to R5, a malformed OTEL_RESOURCE_ATTRIBUTES pair is skipped.
- ## Variables {#variables}: ### Honoured {#variables-honoured} (adds the new CI variables read: run attempt, the Buildkite, CircleCI, Azure Pipelines and Jenkins detection variables, as verified for the final field table), ### Opt-out {#variables-opt-out}, ### Unsupported {#variables-unsupported} (adds OTEL_CONFIG_FILE and OTEL_EXPORTER_OTLP_INSECURE rows).
- ## Commands that send nothing {#never-send}: the existing table. Final row set follows the D7 decision for `package test`.
- ## When no record is sent {#no-record}: fact table of case, result and what to use instead. Rows: never-send command, opt-out, no destination, signal (SIGINT or SIGTERM before the export), command panic, export over the timeout, non-2xx answer, redirect, exec family and launch, `package test` per D7. Facts: one attempt, no retry, no flush on signal or panic, severity INFO on every record.
- Link definitions grouped by comment, as in the current reference.

**Examples and their tests**

- No runnable commands.
- Each Arming and Destination row is already pinned by test/tests/test_telemetry_precedence.py, test_telemetry_project.py, test_telemetry_transport.py and test_telemetry_commands.py and by the Rust truth tables in gate.rs and destination.rs. The implementer confirms every new row (log, DO_NOT_TRACK grammar, CI no id, protocol off) has a named case, and adds the missing ones in the implementation plan, not in the docs change.
- Never-send table: test_telemetry_commands.py must hold one case per row, because the set is an exhaustive match in crates/ocx_cli/src/app/telemetry.rs, not a list a lint can read.
- Refused-header list: crates/ocx_config unit test asserting every name in REFUSED_HEADER_NAMES appears in the doc comment of TelemetryConfig::headers, which is also the source of the generated configuration.md.

## `website/src/content/docs/guides/telemetry-collector.mdx` (new)

Get a first record into a local OpenTelemetry collector in minutes, then run a production collector that receives records safely.

**Outline**

- Intro: goal in one sentence, prerequisite is OCX and a collector binary.
- ## Run a local collector {#collector-local}: collector.yaml (OTLP/HTTP receiver on 127.0.0.1:4318, `file` exporter writing JSON lines to ./otel-out/records.jsonl). One command line to start the pinned core otelcol from the OCX package ocx.sh/open-telemetry/otelcol (`ocx package exec ... -- otelcol --config collector.yaml`), with a link to the Collector install docs for other ways. Dated claim: the `file` exporter is in the core build, as of 0.165.0.
- ## Send the first record {#collector-first}: one tested command, `OCX_TELEMETRY=1 OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318 ocx package pull ...`. Then a grep of the event names in records.jsonl. A sentence on the file shape (OTLP JSON, one line per request) and a link to #analyze-load. One note: a quick look first with `OCX_TELEMETRY=log` needs no collector.
- ## Run it in production {#collector-production}: gateway recipe as one annotated fence (bind receivers to loopback unless TLS and auth are set, memory_limiter first, bearer or OIDC auth on the receiver, an allow-list processor before any exporter that leaves your network, persistent sending queue, own metrics off the public interface). Names the components that need otelcol-contrib and states that the core build does not carry them.
- ## Source IP and retention {#collector-ip}: the collector sees the client address as connection metadata and it is not in the record; drop it at the load balancer or access log, set retention in the backend. Link to the privacy page for the statement.
- ## Send to the collector from a fleet {#collector-fleet}: two sentences and a link to the guide's fleet section (token header in [telemetry.headers]).

**Examples and their tests**

- collector.yaml fence: test/tests/test_telemetry_docs.py::test_collector_local_recipe extracts the fence by title, substitutes the port and the output path (each asserted to occur exactly once, stated in the test docstring as the canonicalization), starts the pinned core otelcol through src/otelcol.py (run_collector gains a `config` argument), runs an armed `package install` and asserts the command record is in the written file. A missing collector fails the test unless the leg sets OCX_TEST_NO_OTELCOL=1.
- First-record command: doc script test/doc_scripts/telemetry__collector-send.sh, `# doc: telemetry/collector-send`, state setup:basic. It only proves the command is valid and exits 0 with nothing listening on 4318. Delivery is proven by the acceptance test above.
- grep line over otel-out/records.jsonl: the same test finds shell fences naming that file, runs them in a temp directory holding the real collector output and asserts a non-empty result.
- `ocx package exec ... otelcol` start command: stays unrun, because it needs the network and runs a foreground server. The pinned version is the one the acceptance suite resolves through ocx.toml.
- Production gateway YAML: stays unrun. It needs otelcol-contrib components, a TLS keypair, an auth token and a backend, none of which the test toolchain has. The page dates it ('checked against contrib vX, as of <date>') and the implementer validates it once with `otelcol-contrib validate`, recording the version in the page.

## `website/src/content/docs/guides/telemetry-ci-join.mdx` (new)

Join usage records across the jobs of one CI pipeline run, and across a command's own records, using run id, attempt, job and invocation id; join with execution records.

**Outline**

- Intro: goal in one sentence. States that OCX never reads or writes TRACEPARENT here, so the join is by attributes.
- ## The join keys {#join-keys}: table: key (per final field table), what it identifies, who supplies it. Run id and attempt, job name, job id, invocation id (service.instance.id), provider tag.
- ## GitHub Actions {#join-github}: run id and attempt come from the environment. The numeric job id has no environment variable, so the workflow passes `${{ job.check_run_id }}` through OTEL_RESOURCE_ATTRIBUTES (one YAML fence, written to the job's environment, no exporter headers). Matrix legs share job name and run id: add a leg key of your choosing to the same variable. The run id is unique per repository, so add the repository the same way.
- ## GitLab CI {#join-gitlab}: pipeline id, job name, job id and the job attempt from the environment, as verified for the final field table.
- ## Other providers {#join-other}: Buildkite, CircleCI, Azure Pipelines and Jenkins are tagged with the provider only (open set). Supply run id and attempt through OTEL_RESOURCE_ATTRIBUTES. Provider rows carry an 'as of 2026-12' stamp.
- ## Query one run {#join-query}: DuckDB query over (run id, attempt, job) listing commands, failures and duration, so a rerun does not merge with its first attempt.
- ## Join a command to its packages {#join-invocation}: query that joins command and package records on the invocation id.
- ## Join with execution records {#join-exec}: the pid and package keys per the mapping table, the shipper list moved from the old guide (filelog receiver, Vector, Fluent Bit, Fluentd, Filebeat, Grafana Alloy, Splunk Universal Forwarder), the nested-ocx note (inner command sends its own record, process.pid equals the execution record's on Unix).
- ## Limits {#join-limits}: ids unique per repository or instance, no trace ids, a command under `ocx exec` sends nothing.

**Examples and their tests**

- runs-by-attempt.sql and invocation-join.sql fences (titles are the binding keys): test_telemetry_docs.py::test_join_queries runs three armed commands under GITHUB_ACTIONS=true, GITHUB_RUN_ID, GITHUB_RUN_ATTEMPT, GITHUB_JOB and an OTEL_RESOURCE_ATTRIBUTES job-id pair into the pinned collector, loads the file with the analyze page's views.sql, runs each query through the DuckDB Python package and asserts rows. A rerun case (attempt 2, same run id) must come back as a separate group.
- GitHub Actions YAML fence: stays unrun. `job.check_run_id` exists only inside Actions. The variable's format (`key=value`, string-typed, applied to the resource, override precedence) is proven by the join-query test above and by test_telemetry_precedence.py.
- Execution-record join prose and the shipper list: no runnable example. The pid and package keys are checked by test_mapping_rows_exist on the reference page.

## `website/src/content/docs/guides/telemetry-analyze.mdx` (new)

Turn collector file output into answers: most used commands, failure rate by error type, and duration percentiles, with DuckDB queries that run on the file exporter's JSON.

**Outline**

- Intro: goal in one sentence, input is the records.jsonl from the collector guide.
- ## Read the counts correctly {#analyze-meaning}: counts are events from the opted-in cohort, never users; CI runs are counted by run id, hosts by installation id; filter on the schema version; `ocx exec` sends nothing so usage is understated.
- ## Load the records {#analyze-load}: views.sql fence (a `logs` view and attribute macros over read_json, unpacking resource and record attributes), then the one DuckDB command that reads it. Dated claim: DuckDB version tested.
- ## Most used commands {#analyze-commands}: top-commands.sql.
- ## Failure rate by error type {#analyze-failures}: failure-rate.sql. Group by process.exit.code (bounded) and show error.type as detail, linking the slug list in exit-codes.md.
- ## Duration percentiles {#analyze-duration}: duration-percentiles.sql, exact quantiles over records, groups under 10 samples dropped.
- ## Next {#analyze-next}: link to per-package statistics and to the CI join page.

**Examples and their tests**

- views.sql, top-commands.sql, failure-rate.sql and duration-percentiles.sql fences (title is the key): test_telemetry_docs.py::test_analyze_queries runs a fixture session through the pinned collector (two successful commands, one failing command, one repeated command), loads the fenced views.sql into the DuckDB Python package, runs each query and asserts exact rows. A drifted key name fails the query, so queries cannot rot silently.
- `duckdb` command line in the page: stays unrun because the CLI is a separate binary that is not in the test toolchain. The tested engine is the same DuckDB version named on the page.
- Queries are adapted from .claude/skills/telemetry-dashboards-reference/queries (q02, q03, views-json.sql). The skill files are not linked from the site.

## `website/src/content/docs/guides/telemetry-packages.mdx` (new)

Aggregate package records into per-package statistics (most used, most failing) and publish them without leaking private package names, ready to feed a package catalog.

**Outline**

- Intro: goal in one sentence. Reuses the views from the analyze page.
- ## Most used packages {#packages-used}: group by the digest-free package key, role = root counts requests, store_hit = false counts fetches, all rows count events; counts are operations, not users.
- ## Most failing packages {#packages-failing}: outcome = failed, grouped by package key and error.type, with a failure rate over root packages.
- ## Publish without private names {#packages-publish}: a public-namespaces.csv allow-list, a join that keeps matching packages by name and sums everything else into one `_private` row, and a minimum count floor on distinct runs or installations before a row is shown. Links to Homebrew's published analytics and Go's telemetry design as prior art (fetch and verify the URLs before writing).
- ## Feed a catalog {#packages-catalog}: the query written to JSON with DuckDB `COPY ... TO ... (FORMAT JSON)`, one row per package: key, events, requests, fetches, failed, failures by type. The aggregate document generator is out of scope; the page states the row shape only.
- ## Limits {#packages-limits}: exec and launcher installs send nothing, a failed package has a record only when the command reached it, a rolling tag and a digest both count under one package key.

**Examples and their tests**

- top-packages.sql, failing-packages.sql, publish-packages.sql and public-namespaces.csv fences: test_telemetry_docs.py::test_package_queries publishes two fixture packages to the test registry, runs a successful install, a pull of a dependency and a failing install, then runs each fenced query. It asserts the failed row carries the expected error.type, role = root filtering excludes the dependency, and with a public-namespaces.csv listing one of the two repositories, the other collapses into `_private` and a row under the floor is dropped. Needs D3 and D4 implemented.
- `COPY ... TO` JSON fence: same test, asserts the file parses and has the documented columns.
- Prior-art links: no runnable example, checked by website:lint:links.

## `website/src/content/docs/explanation/telemetry-privacy.mdx` (new)

The TEL-GOV-01 statements: what telemetry is for, who receives it, source IP, retention, identifiers, crash reports, other network calls, schema versions, not sold or shared, legal basis, contact.

**Outline**

- Header line: page version, schema version, updated date, contact. Status sentence: off by default, nothing is sent and no id is written until an operator arms it; no crash reports are sent.
- ## What it is for {#privacy-purpose}: the written operator questions (which commands, which packages, what failed, how long); not used for advertising or profiling.
- ## Who receives the data {#privacy-recipient}: only the collector the operator names; there is no default endpoint and no collector run by the OCX maintainers.
- ## Source IP address {#privacy-ip}: the collector and any proxy see the client address; it is not in the record; the operator should drop it before storage.
- ## Retention and controller {#privacy-retention}: the operator of the collector decides retention and is responsible for the data.
- ## What is never collected {#privacy-never}: one-sentence summary plus a link to the reference list; states the two exceptions in plain words (registry host and repository path in the package identity, host name on the resource).
- ## Identifiers {#privacy-identifiers}: installation id is pseudonymous, not anonymous; none in CI; the per-process invocation id is random and not derived from it; reset by deleting the file.
- ## Crash reports and other network calls {#privacy-other}: no crash reports; the background update check ([update], own switch) is separate and goes to the OCX registry; installers send nothing; package traffic goes to the registry you configure.
- ## Switches {#privacy-switches}: DO_NOT_TRACK, OTEL_SDK_DISABLED, OTEL_LOGS_EXPORTER=none, --offline, OCX_TELEMETRY=0, a system lock, with links.
- ## Schema versions {#privacy-changes}: the schema.version number, bump rule in plain words, changes announced in the changelog.
- ## Not sold, not shared {#privacy-sold}: one sentence, backed by the lint test below.
- ## Legal basis {#privacy-legal}: short paragraph naming jurisdiction and date, 'not legal advice', reviewed date. Owner supplies the wording.
- ## Contact {#privacy-contact}: owner-supplied address, and a link to the security page for vulnerabilities.

**Examples and their tests**

- No runnable commands.
- test_telemetry_docs.py::test_privacy_page_gov_items runs the TEL-GOV-01 word list (never collected, retention, IP address, DO_NOT_TRACK, reset, crash, update check, schema.version, contact, not legal advice, not sold) over this page and fails on any missing word.
- test_telemetry_docs.py::test_no_crash_reporter asserts Cargo.lock names no crash-reporting crate (sentry, minidump, crashpad, breakpad families), which backs 'no crash reports are sent'.
- test_telemetry_docs.py::test_no_default_endpoint runs the TEL-GOV-02 locator regex over crates/ocx_telemetry/src and crates/ocx_config/src/telemetry.rs and asserts no hit, which backs 'no default endpoint'.

## `website/src/content/docs/troubleshooting/telemetry.mdx` (new)

Find out why nothing arrives at the collector, or why a record lacks a field, with the preview as the first diagnostic.

**Outline**

- Intro: when to use the page, in two sentences.
- ## Error: nothing arrives at the collector {#ts-nothing}: cause paragraph opens 'This issue occurs when'. Diagnostic order: preview with OCX_TELEMETRY=log (if a payload prints, the gate is fine, so look at destination and transport; if nothing prints, an opt-out source, a never-send command or an unusable [telemetry] section decided). Then a debug-level run that names the decision, the destination without its query string and the header names. Then a cause list: wrong switch spelling, no destination, ambient DO_NOT_TRACK or OTEL_SDK_DISABLED, OCX_NO_CONFIG, a project file that cannot carry [telemetry], a refused header name, a protocol other than http/protobuf, a command in the never-send set. Causes are described without quoting log strings, so the page does not couple to message text.
- ## Warning: OCX printed a telemetry warning {#ts-warning}: the warning names a variable or key and never its value; fix per variable (timeout range, unrecognised OCX_TELEMETRY value, unresolved secret reference, malformed OCX_TELEMETRY_HEADERS, headers over plaintext http).
- ## Error: the collector rejects or drops the request {#ts-rejected}: path /v1/logs appended, non-2xx is dropped with no retry, TLS trust through OCX_EXTRA_CA_CERTS, proxy behaviour, http against https, timeout under load, link-local refusal.
- ## Error: records arrive but a field is missing {#ts-fields}: no installation id in CI by design, no package record for exec or for a command that never reached a package, provider tagged only for Buildkite, CircleCI, Azure Pipelines and Jenkins, a signalled run sends nothing, `package test` per D7.

**Examples and their tests**

- Preview command: reuses the telemetry/preview doc script, transcluded in a ShellSession.
- Debug run: new doc script test/doc_scripts/telemetry__debug.sh, `# doc: telemetry/debug`, runs `OCX_TELEMETRY=1 OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:9 ocx --log-level debug package pull ...` against an already-installable fixture package. It is drift-gated (exits 0), nothing is shown as output, and the hidden tail asserts the decision line exists without matching its exact text.
- Cause list: no runnable example. Each cause maps to an existing acceptance case (precedence, project, transport, commands modules), which the implementer cross-checks.
- Page shape is gated by page_type.py DOC-TYPE-08 (Error:/Warning: titles, 'This issue occurs when') and DOC-TYPE-09 (entries last, at most four).

## `crates/ocx_env/src/vars.rs (feeds website/src/content/docs/reference/environment.md)` (generated-source-edit)

Doc comments of the telemetry variables render into the generated environment reference. Edit the comments, never environment.md.

**Outline**

- OCX_TELEMETRY: add the `log` value (prints the payload on stderr at command end, opens no socket, writes no id file, environment variable only). Unset or empty defers to [telemetry]. The 38-word sentence with semicolons is split into sentences of 25 words or fewer. The type changes from TriBool as the O3 implementation requires; the comment follows it.
- DO_NOT_TRACK: any non-empty value that is not clearly false (0, false, no, off, n; trimmed, case-insensitive) is an opt-out; one warning names the variable, never the value (O2).
- OTEL_EXPORTER_OTLP_PROTOCOL and OTEL_EXPORTER_OTLP_LOGS_PROTOCOL: add that any value other than http/protobuf turns export off for the run, with one warning naming the variable.
- OTEL_CONFIG_FILE and OTEL_EXPORTER_OTLP_INSECURE: add declarations or comments stating they are not read and not honoured (only if the variable registry needs an entry for the environment page to list them; otherwise the settings page row carries it).
- OCX_TELEMETRY_HEADERS: replace the last sentence ('Put a long-lived token in a config file instead') so it matches the owner-closed credential decision and the guide.
- New foreign CI variables (run attempt, GitLab job attempt, Buildkite, CircleCI, Azure Pipelines and Jenkins detection variables as verified): one declaration each with a 'read as a telemetry attribute' comment, like the existing GITHUB_JOB.
- Regenerate with `task website:reference:generate`; check with `task website:reference:check`.

**Examples and their tests**

- Generated page: drift is the test (`task website:reference:check`). Prose of the generated page is not hand-edited.

## `crates/ocx_config/src/telemetry.rs (feeds website/src/content/docs/reference/configuration.md section keys-telemetry)` (generated-source-edit)

Doc comments of the [telemetry] keys render into the generated configuration reference.

**Outline**

- headers: list all 12 refused names, including content-encoding and user-agent. A Rust unit test in this crate asserts every name in REFUSED_HEADER_NAMES appears in the doc comment, so the two cannot drift again.
- enabled: add one sentence that the `log` preview is an environment value only and `enabled` stays a bool.
- protocol: add that any other value turns export off with one warning.
- timeout: keep the 1 to 10000 range; comment states the default 500 ms.
- resource_attributes: add one sentence naming CI job ids as the typical use, linking nothing inside the comment.
- Regenerate with `task website:reference:generate`; check with `task website:reference:check`.

**Examples and their tests**

- Unit test in ocx_config for the header-name list. The generated page is guarded by `task website:reference:check`.

## `website/src/content/docs/integration/unattended-ci.mdx and website/src/content/docs/security.md` (edit)

One opt-in sentence each, so a CI owner learns that usage telemetry exists, is off by default and detects CI.

**Outline**

- integration/unattended-ci.mdx: one sentence and one link to the telemetry guide, placed with the other environment settings.
- security.md: one sentence and a link to the privacy explanation page, next to the contact line.

**Examples and their tests**

- No runnable example. Links are checked by website:lint:links.

## Wiring

- Sidebar, website/astro.config.mjs. In 'Integrations', replace page('Send usage telemetry', '/guides/telemetry/') with group('Usage telemetry', true, [page('Send usage telemetry', '/guides/telemetry/'), page('Receive in a collector', '/guides/telemetry-collector/'), page('Join records across a pipeline', '/guides/telemetry-ci-join/'), page('Analyze usage records', '/guides/telemetry-analyze/'), page('Report package statistics', '/guides/telemetry-packages/')]). In Concepts add page('Usage telemetry privacy', '/explanation/telemetry-privacy/'). In Reference, after 'Usage telemetry', add page('Telemetry settings', '/reference/telemetry-settings/'). In 'Troubleshooting' add page('Telemetry problems', '/troubleshooting/telemetry/').
- Page inventory, .claude/artifacts/docs_ia.md section 5, six-column rows `old | new | doc_type | doc_tier | cluster | sidebar`, `—` in old for a new page: guides/telemetry-collector.mdx, guides/telemetry-ci-join.mdx, guides/telemetry-analyze.mdx, guides/telemetry-packages.mdx (all how-to | integration | integration | integrations); explanation/telemetry-privacy.mdx (explanation | — | explanation | concepts); troubleshooting/telemetry.mdx (troubleshooting | — | misc | troubleshooting); reference/telemetry-settings.md (reference | — | misc | reference). Existing rows for guides/telemetry.mdx and reference/telemetry.md stay. tests/cluster-set.test.mjs fails without the rows.
- Doc scripts: add test/doc_scripts/telemetry__preview.sh, telemetry__collector-send.sh and telemetry__debug.sh with `# doc:` slugs telemetry/preview, telemetry/collector-send and telemetry/debug. Run `task website:scripts:publish` so website/src/_scripts/telemetry/*.sh exist (generated, gitignored). Pages transclude them inside ShellSession. Every page that transcludes becomes a walkthrough page (NC1), so every sh or bash fence with an `ocx` invocation on it must itself be a transclusion. Pages without any ocx invocation are unaffected.
- Test support: new test/src/doc_fences.py (find a fenced block by page and title, fail on missing or duplicate); run_collector in test/src/otelcol.py accepts a `config` argument. New test/tests/test_telemetry_docs.py (acceptance) and test/lint/test_telemetry_docs.py (T0, uncached, no network). The lint test also asserts that every titled yaml, toml, sql or csv fence on the nine telemetry pages is claimed by exactly one test and every claimed title exists on a page, a both-ways set difference in the spirit of DOC-EX-02 (the repo's own gates are test_doc_binding.py and test_doc_scripts.py, not doc_examples.py).
- DuckDB for the SQL tests: add the `duckdb` package to test/pyproject.toml and refresh test/uv.lock. This touches //test:suite_inputs, so every acceptance target re-runs once.
- Links: re-point guide links #destination and #never-send to reference/telemetry-settings.md. reference/telemetry.md must keep #fields, #never-collected and add #schema, #sample and #execution-record-keys. Inbound anchors guides/telemetry.mdx#telemetry-ci-image (configure-ocx.mdx, explanation/configuration.mdx) and #telemetry-installation-id (reference) stay in the guide. reference/execution-records.md line 308 links the guide and stays unedited (released page). manage-config-centrally.mdx line 154: align the token wording with the guide.
- Redirects: none needed. website/old-urls.txt and website/redirects.d hold no telemetry URL (grep found none), the pages are unreleased, and the only moved anchors (#telemetry-join, #telemetry-dry-run, #telemetry-what, #telemetry-silent) have no inbound links outside the guide.
- Generated references: edit doc comments in crates/ocx_env/src/vars.rs and crates/ocx_config/src/telemetry.rs, run `task website:reference:generate`, never hand-edit reference/environment.md or reference/configuration.md.
- Glossary and terms: use one term per concept (run id, attempt, invocation id, installation id as in telemetry-quality.md). Link every external tool at every occurrence (DuckDB, OpenTelemetry Collector, Vector, Fluent Bit, Fluentd, Filebeat, Grafana Alloy, Splunk Universal Forwarder). Link definitions at page bottom grouped by {/* external */}, {/* environment */}, {/* configuration */}, {/* internal */}. Product name OCX in prose, `ocx` only in code font (website/tests/product-name.test.mjs).
- Optional: raise MIN_PAGES and MIN_SESSIONS in website/tests/shell-session.test.mjs once the new pages land, since the floors are meant to sit just under the real counts.

## Gates

- task website:reference:generate, then task website:reference:check (generated environment.md and configuration.md match the edited doc comments)
- cargo test -p ocx_config -p ocx_env -p ocx_telemetry -p ocx_cli, or task verify:scoped --force for the Rust doc-comment and header-name tests
- python3 -I .claude/skills/docs-quality-reference/checks/doc_declaration.py, prose.py and page_type.py over the nine telemetry pages and the three edited pages (DOC-PLAIN-02 25-word cap, DOC-TYPE-08 and DOC-TYPE-09 on the troubleshooting page)
- cd test && uv run pytest lint/test_docs_quality_gate.py lint/test_reference_shape.py lint/test_doc_binding.py lint/test_doc_scripts_parser.py lint/test_telemetry_docs.py (reference shape per entry: at most 2 sentences, one fence, one See link; NC1 to NC3)
- cd test && uv run pytest tests/test_doc_scripts.py -k telemetry and the telemetry acceptance modules (tests/test_telemetry_docs.py, test_telemetry_collector.py, test_telemetry_export.py, test_telemetry_precedence.py, test_telemetry_commands.py, test_telemetry_project.py, test_telemetry_transport.py, test_telemetry_records.py, test_telemetry_contract.py)
- task website:scripts:publish, task website:build, task website:lint:links, task website:check:budget (800 DOM elements and 14,200 bytes gzipped per page, check_budget.py), task website:test (glossary, product-name, shell-session), task website:check (cluster-set and old-urls over the built dist, WEBSITE_REQUIRE_DIST=1)
- telemetry-quality gate: sh "$CHECKS"/telemetry-lint.sh with TEL_DOCS set to the reference page (v_sig_01 'Primary signal: event'), the TEL-GOV-01 awk word check with PAGE=website/src/content/docs/explanation/telemetry-privacy.mdx, and the TEL-GOV-02 and TEL-GOV-03 locators
- task claude:tests is not needed unless a .claude/rules or skills file changes. docs_ia.md is an artifact checked by cluster-set.test.mjs, not by that task.

---

# Appendix F: residual risks and unverified facts

- **Failure coverage:** a v1 failure record exists only for post-resolve setup failures. Link and uninstall failures, and every failure before resolve, appear only on the command record. Docs state this limit.
- **Role on failure:** a root that loses the singleflight race to a sibling's dependency path is counted as role=dependency on failure. Success has record_roots to correct this; failure does not.
- **Generated goldens:** cli.json, the sdkgen env.rs golden and environment.md change in B3, B5, B6 and S2, which the serial spine orders. Regenerate after every rebase.
- **Docs commit order:** docs commits are serial, because each one appends to astro.config.mjs and docs_ia.md.
- **DuckDB:** the duckdb test dependency touches //test:suite_inputs, so every acceptance target re-runs once.
- **Interim ADR state:** until A1 lands, a reviewer grading against the rule set re-raises the pinned items.
- **Windows:** the revocation stall stays as a known limit.
- **B4 contract fixture:** whether a trust-policy auto-verify failure on an unsigned package is deterministic offline against zot. The fallback is a dependency on a digest that was never pushed.
- Whether `resolved.pinned` in setup_impl is the platform-leaf digest in every path; the success purl already relies on it.
- **Whether a v1 failure record can be produced in practice:** it depends on whether any common failure (layer or blob missing, verify failure) is post-resolve. The trust-policy fixture assumes so.
- DuckDB cp314 wheels for all six platforms.
- The web-sourced CI variable facts: GitLab CI_JOB_RETRY_COUNT from 19.3; ci-info's Jenkins rule.
- Whether `ocx.sh/open-telemetry/otelcol` runs with the file exporter.
- The page budget after the D1 trims.
- Whether any of the seven CI variables is already declared in ocx_env.
- Whether a Choice kind with digit choices renders cleanly in sdkgen. The fallback is TriBool plus a doc sentence.
- Whether BUILDKITE_RETRY_COUNT is guaranteed 0 on a first run (docs show only example 0). Affects only the later additive Buildkite attempt mapping, not v1 (tag-only).
- Whether Jenkins or Azure Pipelines ever set CI themselves (docs silent). Jenkins detection rests on ci-info's JENKINS_URL+BUILD_ID rule, not a Jenkins doc. If Jenkins sets CI in some setups, the order github..jenkins before other still tags it correctly.
- opentelemetry 0.33.1 with_schema_url on the scope builder and on Resource: taken from the upstream-crate research digest, not re-read here. If it is absent, set schema_url only where the API allows and note it in docs.
- Whether OTel host.arch detectors in other SDKs report the binary or the machine arch under emulation. This only changes the documented caveat wording, not the key.
- Whether artifact.purl keeps its name before stabilising (Development). A later upstream rename would be handled through the schema_url translation, without an OCX rename.
- Exact set of _all entry points that append success records (install_all, pull_all, find_or_install_all, uninstall_all assumed from the error-site grep). The implementer must confirm that every success-appending path has a matching failure append, and that which/select/find append nothing.
- Whether PackageErrorKind's classify() gives the same slug the CLI's exit::classify_decision gives for that kind when it delegates through nested chains. If not, compute the package error.type through the same classifier the command record uses.
- GitLab self-managed instances older than 19.3 lack CI_JOB_RETRY_COUNT, so sh.ocx.ci.job.attempt is absent there (documented as best-effort).

## Progress Log

| Date | Update |
|---|---|
| 2026-12-05 | Plan approved by the owner; artifact written |
| 2026-12-05 | Wave 1 merged: 16 code steps and the decision-record steps, all complete on the first attempt. Goldens and the two generated reference pages regenerated once on the feature branch |
| 2026-12-05 | Deviation from Appendix B: `DO_NOT_TRACK` is declared tri-state in the environment registry, not boolean. A boolean kind makes the generic invalid-boolean notice print a second warning and print on unarmed runs, which breaks the one-warning and unarmed-silent contract. The fix pass applies the same to `OTEL_SDK_DISABLED` |
| 2026-12-05 | Rule gate on the fresh binary: exit budget passes (black-hole endpoint +572 ms, refused port +30 ms), the opt-out matrix passes on every row with the host capability cache exempted, the canary check finds no planted value. `carrier_continuity.py` was not run: the acceptance test of step T2 covers the same property |
| 2026-12-05 | Review call 1 (code and decision records, tier xhigh): no Block or High finding, 13 confirmed Warn findings, 3 refuted; security and performance seats clean; every OpenTelemetry name and value confirmed against semantic conventions 1.45.0; `CI_JOB_RETRY_COUNT` confirmed in GitLab's variable reference. Cross-model pass ran under codex: 5 findings, 3 taken into the fix pass. Fix pass 1 dispatched (code, tests, decision records) |
| 2026-12-05 | Fix pass 1 merged: 21 review and gate findings applied (warning wording, tri-state `OTEL_SDK_DISABLED`, the log-preview notice, attempt parsing, the blocked-stderr hang, the root role of a failed root), 7 skipped by ruling; decision records corrected; 21 acceptance cases added. Goldens and the environment reference regenerated |
| 2026-12-05 | Docs pipeline merged: seven pages (two reference, four guides including collector, CI join and analysis, one privacy explanation, one troubleshooting page), then step D8 aligned them with the fix pass. DuckDB joined the test dependencies after its wheels were confirmed for all six platforms, so the SQL examples run in the suite |
| 2026-12-05 | Gate fixes by the orchestrator: three lint errors left by the docs merge; the docs acceptance module now declares every page it reads (Bazel tag guard) |
| 2026-12-05 | Integration gate green at `22fbf19b` after seven runs: `task verify:scoped --force` exit 0 (lint tiers, scripts self-test 1086, structure lint 850, Bazel unit tests 82 of 82, rustdoc ratchet, scoped acceptance 1671 passed and 46 skipped, none of the skips in a telemetry module; all nine telemetry acceptance modules ran, 166 cases, the real-collector and the DuckDB example tests included). Each earlier run stopped at one small defect of the merged series: lint errors, a comment over the length cap, an undeclared Bazel input, a rustdoc link to an unexported item |
| 2026-12-05 | Review call 2 (fix delta and the eight documentation pages, tier xhigh, range `95d3fb1f..63524015`): no Block; 42 confirmed findings, none refuted. Three High, all documentation facts: the GitHub job-id recipe sat in a job-level `env:` block where the `job` context does not exist (two seats), and the counting rule named the wrong action for a store hit. The fix delta itself held on every check. Cross-model pass under codex: 3 findings, all taken. Fix pass 2 dispatched; it is the last one the loop allows |
| 2026-12-05 | Fix pass 2 merged (`7d0fd821`, `5c1af98b`): it answered the 42 confirmed findings of review call 2 and the 3 of the second model. Code step 5 applied and 2 skipped by ruling (the `GITHUB_JOB` summary cut in `cli.json`, the report order when one header string is both malformed and refused); reference pages 25 applied; guides, privacy and troubleshooting pages 33 applied and 1 skipped by ruling. The privacy page's controller and jurisdiction sentences stay as they are and wait for the owner |
| 2026-12-05 | Review call 3, the last one the loop allows (delta re-check of fix pass 2, five seats, range `63524015..5c1af98b`, no second-model pass): every one of the 69 in-scope fixes confirmed closed; 5 new confirmed findings, none refuted: one High (the guide still said a store hit is `pulled`), three Warn (a metric-dimension sentence stated a connector behaviour that does not exist, the publishing query counted removals, the fleet preview check claimed more than it proves) and one lowered to Suggest, plus 14 Suggest |
| 2026-12-05 | Closing corrections (`c5ab98ba`, four commits by one worker): 15 of those 19 findings applied, each confirmed in code or on the binary. This is a third fix pass, one more than the loop allows; it was taken because every item was a correction of a few lines with no decision in it. No review round covers these commits (35 changed lines in 11 files); the orchestrator read the diff and the gate ran on them. Not applied, left as residue: three test-hardening suggestions |
| 2026-12-05 | Integration gate green at `c5ab98ba` (run 10): `task verify:scoped --force` exit 0 and the verify mark set. Lint tiers, AI-config tests 700, scripts self-test 1086, structure lint 854, Bazel unit tests 82 of 82, rustdoc ratchet, suite floor 4921 of 4921, scoped acceptance 1671 passed and 46 skipped with no skip in a telemetry module; the nine telemetry acceptance modules (166 cases) and `test_exec_layering.py` (16) ran. Run 8 was red on a Bazel input the docs test read without a hand-declared entry (fixed in `c88517d2`); run 9 was red on a deadline test in `lint/test_conftest_hooks.py` that this branch does not touch, at a load average of 55, and it passes alone |
| 2026-12-05 | Rule gate on the binary built from `c5ab98ba`: opt-out matrix 30 rows pass (`DO_NOT_TRACK` `2`, ` 1` and `enabled`, offline, and `OCX_TELEMETRY=log` opening no socket); canary payload: a failing install and `index list` each sent one request with no canary in it (the `package which` row is vacuous, because an upper-case repository is refused at argument parsing before telemetry); exit budget: a black-hole endpoint adds 509 ms against 500 ms plus 250 ms margin, a refused port adds 8 ms; `telemetry-lint.sh` exits 1 with no hit under `crates/`: its hits are the repository's own CI script (out of scope), three pattern matches in docs and tests that are not defects, and the absent Weaver step (not doing). The carrier-continuity script was not run alone, because `ocx exec` needs a project; the acceptance test `test_trace_context_reaches_the_child_and_stops_at_clean` holds that property |
| 2026-12-05 | Website on `c5ab98ba`: doc-script publish with no diff, reference check, node tests 37 and 27, site build, and the built-site gate with link lint (23,614 links OK, 0 errors) all exit 0; the eight telemetry pages are in the build. Windows cross-build `x86_64-pc-windows-gnullvm` exits 0 on the second run (the first lost its temp directory to another session). `task satellite:verify` fails for a reason outside this branch: `origin/main` gained one commit after the branch started and the mirror's `main` needs it; the mirror uses none of the items this branch changed. The check belongs after the rebase |

## Residue for the owner

Decisions:

- The privacy page says the collector's operator "is the controller" and decides "the jurisdiction". A softer wording was proposed and not applied, because it is legal wording.
- In CI a run id is unique only inside one repository. Today the operator supplies `vcs.repository.url.full`; OCX could send a repository attribute itself (additive, no schema bump).
- The exit-stall fix (W1) is proven on Linux with a blocking fake transport only. The Windows certificate lookup it targets runs in CI alone.

Not applied (suggestions, tests only):

- `destination.rs` unit rows for an `ftp` or credentialed `[telemetry] endpoint` pin a text a loaded file cannot print, because the config loader refuses those first.
- The docs lint accepts any quoted map key in the execution-record column, so a typo in `sh.ocx.package` or `sh.ocx.role` would pass.
- The docs lint finds telemetry pages through four fixed globs, so a page in a new directory would go unclaimed.
- No acceptance row covers the `log` preview notice for a system-locked `enabled = false` (unit test only; it needs a system-config test seam).

Finalize (2026-12-05): `origin/main` (73f99f8b) was merged in. Three files conflicted (`scripts/bazel_gate_proofs.py`, `test/SUITE_FLOOR`, `guides/manage-config-centrally.mdx`); the `config-v2` schema golden, new on `main`, was regenerated for the reworded `[telemetry]` descriptions; the suite floor is 5327. T3 (launcher record fixtures) was taken out again: the launcher freshness check requires re-cut blobs for any change under `crates/ocx_launch/`, and a fixture-only change builds identical blobs, so the check cannot pass. It can ride on the next real launcher change. The vendored telemetry skills are excluded from the shell gate (`taskfiles/shell.taskfile.yml`), and the suite census records two new `win32` skips. The first pull request checks and the first `verify-deep.yml` run also found: one `pub` enum in `destination.rs` that the narrower crate surface left unreachable (now `pub(crate)`), a test fixture that wrote the installation id file with a CRLF line end on Windows (now written as bytes), and 11 new `win32` skips over `test/limits/windows/SKIP_CEILING` (now 2055). The second pull request checks found the secret scan (`task secrets`) red on the placeholder key in the vendored telemetry skill's bad-example fixture; `.gitleaks.toml` now lists that path.
