---
name: telemetry-correlate
description: Carry trace and run identity across processes, CI steps, jobs, reruns, dispatch hops, containers and machines with OpenTelemetry - TRACEPARENT and BAGGAGE through a per-child environment copy, the parent ladder, CI run, attempt and job ids, derived GitHub Actions trace ids, adopting GitLab, Buildkite and Jenkins context and the continuity test. Use when someone asks to link CI steps or jobs into one trace, fix traces broken or disconnected between CI jobs, trace a GitHub Actions or GitLab pipeline, keep the pipeline id across reruns, propagate TRACEPARENT to a subprocess, container or child tool, keep one run identity across a Kubernetes Job retry, an Airflow task retry or a systemd restart, link workflow_dispatch hops, tag telemetry with the CI run id, or asks why a child process starts a new trace. Not for adding telemetry to a tool that emits none (telemetry-instrument), not for HTTP or queue propagation between services (SDK instrumentation), and not for querying the result (telemetry-analyze).
license: Apache-2.0
metadata:
  summary: Maps every process and CI hop of a run, resolves each tool's parent, installs the derived-id step or the adopt step, picks one root emitter, and proves continuity with a stub child and a recomputed id
  keywords: telemetry,opentelemetry,traceparent,baggage,trace-context,propagation,ci,github-actions,gitlab,buildkite,jenkins,rerun,workflow-dispatch,closing-job,sampling,continuity,telemetry-correlate
  grim.requires.skills.telemetry-quality-reference: "./telemetry-quality-reference:0"
---

# telemetry-correlate

Contents: [Stop condition](#stop-condition) · [Before you start](#before-you-start) ·
[1 Map the hops](#1-map-the-hops) · [2 Resolve the parent](#2-resolve-each-tools-parent) ·
[3 CI identity](#3-ci-identity) · [4 Dispatch hops](#4-dispatch-and-trigger-hops) ·
[5 Trust](#5-trust) · [6 Sampling](#6-sampling) · [7 Prove it](#7-prove-it) ·
[8 Report](#8-report) · [Shipped files](#shipped-files) · [Ask the owner](#ask-the-owner) ·
[What agents get wrong here](#what-agents-get-wrong-here) · [Dates and versions](#dates-and-versions) ·
[Siblings](#siblings)

The `telemetry-quality` rule loads when an agent edits telemetry code or CI files. This skill is
the explicit trigger: link the processes and CI jobs of a run into traces that join, and show
that they joined. It cites rows (`TEL-CORR`, `TEL-CI`, `TEL-PIPE`) and never restates them. The
rows and their checks live in the `telemetry-quality-reference` skill.

## Stop condition

Stop for the owner on fork-pull-request and untrusted-parent trust, on any hop that would need a
secret to cross, and on the choice of root emitter (step 3). Done when every hop of the map has
one status from [step 8](#8-report) and the continuity check of [step 7](#7-prove-it) passes for
every tool that spawns a child. A check that did not execute goes under `did not run:` with the
reason. Never report a derivation as proven because the script ran: report what it was compared
with (the case names `--check-script` prints). While the root-source question of step 3 is open,
install the derive step anyway (it does not depend on the answer), report the root source as
`pending owner: root source`, and close step 8 with that line: an unattended run ends there, not
stuck.

## Before you start

- `HERE` is this skill's directory. `QUALITY` is `$(dirname "$HERE")/telemetry-quality-reference`
  when that directory exists (it is a sibling of this skill: use it, and use no other copy). Else
  use `.claude/skills/telemetry-quality-reference` in the target repository, or under a global
  install `${CLAUDE_CONFIG_DIR:-$HOME/.claude}/skills/telemetry-quality-reference`. If none exists,
  stop and ask for the path. Export all three as absolute paths
  (`export HERE=... QUALITY=... CHECKS="$QUALITY"/checks`) before any later command; shell
  state does not persist between calls, so repeat the export in each command. The gate blocks
  in the quality files use `CHECKS`. Tools: `python3` 3.11
  or newer (standard library only) and `bash`.
- Read `QUALITY/correlation.md` (boundary decision table, parent ladder) and
  `QUALITY/ci-identity.md` (provider table, TEL-CI rows). Read `QUALITY/pipeline.md` only when a
  Collector or the closing job is in play, and the language file of each tool that spawns.
- The language file owns the extract and per-child inject snippet. This skill never writes one
  from memory: there is no SDK auto-pickup (TEL-CORR-01).

## 1. Map the hops

Input: the repository, its CI files and the tools that run in them. Output: one line per hop,
with the matching row of the decision table in `QUALITY/correlation.md`.

List every boundary a trace could cross: parent and child process, step to step, job to job,
matrix legs, reusable workflows, reruns, `workflow_dispatch`, `schedule`, `repository_dispatch` and
`workflow_run` triggers, calls to reusable workflows in this or another repository, containers, `sudo`, `env -i`, ssh, services started from CI, and the usage
telemetry module (which crosses nothing, TEL-CORR-11). Run from the repository root. Write one
line per hop: `<from> -> <to> | <boundary> | <TEL-CORR row>`. Find the CI sites:

```sh
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/workflows/*.yml' ':(glob).github/actions/*/action.yml' '.gitlab-ci.yml' 'Jenkinsfile*' ':(glob).buildkite/*' ':(glob).circleci/*' 'azure-pipelines*.yml' | xargs -0 -r grep -H -n -E -e 'docker run' -e '(^|[^A-Za-z])sudo ' -e '(^|[^A-Za-z-])ssh ' -e 'workflow run' -e 'repository_dispatch' -e 'workflow_run' -e 'workflow_dispatch' -e 'schedule:' -e '^[[:space:]]+(- )?run:' -- | grep -v -E -e 'sudo (-[A-Za-z-]+ )*(apt|apt-get|dpkg|dnf|yum|brew|snap|chown|chmod|mkdir|tee|rm|mv|cp|ln|systemctl|sysctl|install|mount|tar|make|cat|sed|touch|apk|pacman)'
```

The pattern finds `run:` lines and container, sudo, ssh and trigger sites, and drops package-manager and file-system
`sudo` lines. A `sudo`, `docker` or `ssh` site that runs no tool from the map is not a hop, and a
hit inside a comment is not a site. A `workflow_dispatch:` or `schedule:` trigger with no
dispatching workflow is `not crossed: no dispatcher` (TEL-CORR-10 and step 4 for the rest). Read
the `on:` block and the steps of each hit;
spawn sites (`script/release`, `go run`,
`gh release create`, a tool run in a `run:` step) come from reading the steps. Plain parent-child
process hops are TEL-CORR-03. Write one hop line per tool that a step invokes, not one per call. A
tool is in the map when it emits spans or starts children that the repository's own code or tests
build; a build tool whose children are only its own toolchain (compiler, linker) is not. A hop
inside a tool the repository does not instrument is listed once for that tool. List the `run:` and
`uses:` lines of the steps with the first locator below, then the structural edges with the second:

```sh
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/workflows/*.yml' ':(glob).github/actions/*/action.yml' | xargs -0 -r grep -H -n -E -e 'workflow_call' -e 'uses: \./' -e 'uses: [^./][^ ]*/[^ ]*/\.github/workflows/' -e '^[[:space:]]+needs:' -e 'matrix:' --
```

A generated file (a `*.lock.yml` compiled from a markdown source) is a finding against its
generator: record the hop, report the fix against the source, never hand-edit the output.

Done: every `run:` line from the locator that invokes a tool in the map has a hop line, and no
container or dispatch site is missing.

## 2. Resolve each tool's parent

Input: the map. Output: per tool, the ladder outcome and the language snippet in use.

Apply the five-step ladder of TEL-CORR-02: ignore switch, then a valid inherited `TRACEPARENT`,
then a valid provider-named context (`CI_TRACEPARENT` on GitLab, as of 2026-12;
`BUILDKITE_TRACING_TRACEPARENT` on Buildkite, UNVERIFIED (2026-12-04) for the agent version), then CI derivation
(TEL-CI-02, TEL-CI-13), then a random root. A derived id never overrides a valid carrier.

- Extract once at startup, treat the value as untrusted (TEL-CORR-01); give the tool a documented
  ignore switch (TEL-CORR-09).
- Pass context to a child only through a per-child copy of the environment, with a fresh span
  context. Never write the carrier into the process's own environment (TEL-CORR-03). Keys are
  upper case (TEL-CORR-04). A wrapper never scrubs `TRACEPARENT`, `TRACESTATE`, `BAGGAGE` or
  `OTEL_RESOURCE_ATTRIBUTES` and never forwards its own `OTEL_SERVICE_NAME` (TEL-CORR-05).
- A long-running service links to its startup context and never parents to it (TEL-CORR-08).
- Pin the env-carrier package exactly, or write the carrier by hand in Rust (TEL-CORR-13).

A tool that emits no spans and has no SDK wired in (an `// indirect` dependency does not count)
has no extract or inject site: status `no extract or inject: emits no spans`. Only the CI steps of
step 3 apply to it; step 7 item 3 goes under `did not run:` with that reason, and adding spans is a
hand-off to `telemetry-instrument`.

Done: each tool has an extract site and an inject site, or a reason it has neither.

## 3. CI identity

Input: the provider of each CI file. Output: the derive or adopt step in each traced job.

Take the provider row from `QUALITY/ci-identity.md`, then:

- **GitHub: derive.** A traced job is every job that has a checkout and runs a tool that is in
  the map (step 1), including a tool that emits no spans (a test runner that spawns repository
  binaries): install the step there too and report the hop `derived, child not instrumented`.
  A job that runs only build, lint, doc or publish commands with no mapped tool is not traced:
  list its key under `untraced jobs:` in the report. List every traced job key in the report as
  well. If no tool in the map emits spans, install the steps anyway and hand off adding spans to
  `telemetry-instrument`. Copy
  `HERE/templates/ci-trace-context.sh` to `.github/scripts/ci-trace-context.sh` and add this step
  to each traced job, matrix jobs and reusable workflows included (the step is per job; the
  GitHub check run id differs per matrix leg), as the first step after `actions/checkout`:

  ```yaml
  - name: Derive trace context
    shell: bash
    run: bash .github/scripts/ci-trace-context.sh
    env:
      CI_JOB_CHECK_RUN_ID: ${{ job.check_run_id }}
  ```

  `shell: bash` is required (the default on Windows is pwsh). Repeated checkout blocks are
  identical, so anchor each edit on the unique text of the step that follows the checkout (its
  `name:` or first `run:` line) and insert the derive step before it. Keep a comment with the
  step it describes: insert above that comment, never between the comment and its step. A step
  before the checkout (a Windows temp-dir step) is no problem: the derive step goes after the
  checkout, not first in the job. Re-read the job after each edit; an earlier edit may have
  changed the text an anchor used. A job without a checkout has no repository file: inline the script body in a `run:` step instead
  (TEL-CI-02, 06, 11). It writes
  `TRACEPARENT`, `OTEL_RESOURCE_ATTRIBUTES` and `OTEL_TRACES_SAMPLER` to `$GITHUB_ENV`; the values
  are visible from the next step on, never in the writing step. Every job re-derives from the run
  id and attempt and never reads a minted id from job `outputs:` (TEL-CI-04).
- **GitLab: adopt.** Source `HERE/templates/gitlab-trace-context.sh` in each traced job. It copies
  `CI_TRACEPARENT` and `CI_TRACESTATE` unchanged (TEL-CI-05, as of 2026-12). Never re-derive or pad that id.
- **Jenkins: adopt.** The plugin injects `TRACEPARENT` already. Add only the run attributes of
  TEL-CI-06.
- **Buildkite: adopt, with a caveat.** The agent (v3.100 or later, tracing on) injects
  `TRACEPARENT`, but by default it descends from the agent's own root span and joins the agent's
  trace only. To join Buildkite's own trace, read `BUILDKITE_TRACING_TRACEPARENT` and
  `BUILDKITE_TRACING_TRACESTATE` as the provider-named context (step 3 of the ladder); they need
  the opt-in `tracing-propagate-traceparent`, and the agent version for that is UNVERIFIED
  (2026-12-04). Report `adopted` only when the exported trace id equals that variable; else
  report `deliberate new root` with the reason. Add the run attributes of TEL-CI-06.
- **CircleCI and Azure: derive from a seed** (TEL-CI-13). Print ids with
  `python3 -I HERE/checks/derive_ids.py circleci WORKFLOW_ID` or `azure COLLECTION_URI BUILD_ID`;
  the formula is a project choice, not an interop formula.
- Every CI process carries run id, task name, task run id and, where the provider has one, the
  attempt (TEL-CI-06). Key scratch files, caches and idempotency keys by attempt: find them with the TEL-CI-10 locator (step 7 item 5).
- Run and attempt ids never become metric dimensions (TEL-CI-09).

Choose exactly one source for the spans that carry derived GitHub ids (TEL-CI-12):
the githubreceiver, or `HERE/templates/otel-close-run.yml` when no receiver exists (TEL-PIPE-18).
With the receiver, add the Collector transform of TEL-PIPE-16 and its webhook secret
(TEL-PIPE-15). Never both. In-step tools use a derived id only as a parent reference and never
export a span carrying it.

Windows jobs get the same step with `shell: bash`; add the suffix `, not measured (Windows)` to
the status of their hop lines, since the templates are measured on Linux only. `DOMAIN` is the reverse domain of the
repository owner (for `github.com/acme/tool`, `com.acme`). When the owner name is not a domain
label (`github.com/some-org/tool` gives `com.some-org`, a hyphenated name that is not a real
domain), the script accepts `com.<owner>` literally and the attribute keys stay valid strings.
Until the owner answers, write the provisional value (`com.<owner>`, or `com.example` when no
owner name exists) into the script, never leave the template's `com.example` where an owner name
exists, and list it under `owner decisions` in step 8 as `DOMAIN <value> (unconfirmed)`. Do not
hold the derive step for the answer.

Done: each traced job has its step, and one root source is named by the owner or reported as
`pending owner: root source`. The derive step does not wait for that answer.

## 4. Dispatch and trigger hops

A dispatch or trigger hop passes the dispatcher's `TRACEPARENT` as one input, payload field or
trigger variable named `parent_traceparent`. The child derives or adopts its own trace and puts a
**link** to that value on the first span it emits. It never exports the value as `TRACEPARENT`
(TEL-CI-07). The link goes on the first span the receiving workflow emits: the closing job's root
span or the receiver's root span when one of them is the root source. Add `parent_traceparent` as
an optional input to a receiving workflow only when some workflow in the map dispatches it. A
workflow with a `workflow_dispatch` or `schedule` trigger that no workflow in the repository
dispatches has no dispatcher, whatever other triggers it has (push, pull request): add no input,
and report that hop `not crossed: no dispatcher`. A `gh workflow run` in a comment or a document
is a manual use, not a dispatcher. For `workflow_run`, build the target from `github.event.workflow_run.id` and
`github.event.workflow_run.run_attempt`. GitLab parent-child pipelines share one trace: adopt, no
link. A rerun starts a new trace whose root links to the previous attempt's trace id, with no span
id on the link (TEL-CI-01). After "re-run failed jobs", a job that did not run again has no
attempt-N span; that is normal (TEL-CI-14).

Done: every site that dispatches another workflow passes `parent_traceparent`, a workflow with no dispatching workflow has no input, and no hop parents across a dispatch.

A batch job under a scheduler (Kubernetes Job or CronJob, Airflow, systemd timer or `Restart=`)
follows TEL-CI-15. Take the run id from the one value that stays the same across retries, pass
it in as one variable, and never use a per-attempt id (systemd `INVOCATION_ID`, a pod UID) as the
pipeline run id. Which Kubernetes, Airflow, Argo or Tekton value stays stable is UNVERIFIED (2026-12-04):
name the value the operator picked, or report `pending owner: stable run id`. Print the attempt's
trace id with `python3 -I HERE/checks/derive_ids.py batch RUN_ID ATTEMPT` (attempt 1-based). The
root span of attempt N links to the id of attempt N-1, trace id only. The formula is a project
proposal: no receiver joins it.

## 5. Trust

- Exporter headers never cross a hop: not into a child in another trust domain, `$GITHUB_ENV`, a
  dotenv, meta-data, an Azure output variable, `docker run -e`, or a log (TEL-CORR-06).
- Find header sites with
  `git ls-files -z | xargs -0 -r grep -s -H -n -E 'OTEL_EXPORTER_OTLP[A-Z_]*HEADERS'` (`-s`: a submodule
  path in the list is not a failure). A sidecar or
  gateway container is another trust domain unless it is the exporter itself: a header passed to
  it by `docker run -e` is a finding. In a generated file, report it against the generator source.
- Baggage uses a fixed key allow-list and stays under 1 KiB (TEL-CORR-07).
- Crossing containers, ssh, `sudo` and `env -i` is explicit, and each crossing is tested
  (TEL-CORR-10).
- Usage telemetry never carries a trace id, a span id or a carrier (TEL-CORR-11).
- Fork pull requests and an untrusted inbound parent: ask the owner. Default: ignore the inbound
  value and start a new root.

## 6. Sampling

`parentbased_always_on` in every CI process, and one downsample at a Collector keyed by trace id
(TEL-CI-08). Never mix `TraceIdRatioBased` with a composite sampler across the processes of one
run. A derived id is a hash prefix with the random flag `-03` (TEL-CI-03); an adopted id keeps its
own flags.

## 7. Prove it

Run each, from the repository root. `TOOL_VAR` is the tool's own telemetry variable and `ARM` the value that arms it (an unrecognised value is off); the third
command arms the tool with it, because a tool that is off by default never emits otherwise. A
tool that cannot run here goes under `did not run:`.

```sh
python3 -I "$HERE"/checks/derive_ids.py --self-test
python3 -I "$HERE"/checks/derive_ids.py --check-script .github/scripts/ci-trace-context.sh
python3 -I "$QUALITY"/checks/carrier_continuity.py --emits-span --env "$TOOL_VAR=$ARM" -- TOOL ARGS
```

1. `--self-test` checks the formulas against the receiver's own test ids (see
   [Shipped files](#shipped-files)). It proves the checker, not your workflow.
2. `--check-script` runs the installed step with three environments and compares its
   `$GITHUB_ENV` output with expected values: job span parent, root span parent, and a non-numeric
   GitHub run id that must write nothing. It also fails on any exporter header in the output. On
   success it prints `ok:` and the case names it compared; quote them in `ran:`. Run it on the copy
   in the repository, not on the template.
3. `carrier_continuity.py` runs once per tool that spawns children. Pass a TOOL ARGS that makes the
   tool spawn a child, and the tool's ignore switch with `--ignore-env` or `--ignore-arg`
   (TEL-CORR-09, 12). A tool that is not built, is a stub, or does not trace makes the harness
   print a TEL-CORR-12 finding and exit 1: that is not a finding about your code. Record
   `did not run: carrier_continuity <tool>: <reason>`. A tool with the status `no extract or
   inject: emits no spans` (step 2) is skipped: report `did not run: carrier_continuity <tool>:
   emits no spans`, and set no `TOOL_VAR` or `ARM` for it.
4. One real run read back from the backend: one trace per attempt, one root per trace, a link from
   attempt N to attempt N-1, and the in-step spans under the job span. Without a CI run, name it
   under `did not run:`. A recompute settles a doubt about the id; run it in a later step of the
   same job as the derive step (locally, see the recipe below):

```sh
test "$(printf %s "${TRACEPARENT}" | cut -c4-35)" = "$(printf %s "${GITHUB_RUN_ID}${GITHUB_RUN_ATTEMPT}t" | sha256sum | cut -c1-32)"
```

   Local recipe, from the repository root: `GITHUB_ENV` must be a writable file, so create one, run
   the installed script with the three variables, read the value back, then recompute:

```sh
E=$(mktemp); export GITHUB_RUN_ID=9876543210 GITHUB_RUN_ATTEMPT=1
GITHUB_JOB=test GITHUB_ENV=$E bash .github/scripts/ci-trace-context.sh
TRACEPARENT=$(grep '^TRACEPARENT=' "$E" | cut -d= -f2); export TRACEPARENT
test "$(printf %s "${TRACEPARENT}" | cut -c4-35)" = "$(printf %s "${GITHUB_RUN_ID}${GITHUB_RUN_ATTEMPT}t" | sha256sum | cut -c1-32)" || echo MISMATCH
printf %s "$TRACEPARENT" | cut -c4-35
```

   Expected for run `9876543210`, attempt `1`: `MISMATCH` is not printed, the last line is
   `416fc0ce6d61cb128b288e983f594864`, and `grep '^OTEL_RESOURCE_ATTRIBUTES=' "$E"` shows
   `cicd.pipeline.task.name=test` (TEL-CI-06). `--self-test` prints only `ok`: report it as
   `ran: derive_ids --self-test (ok)`.
5. Run the gate blocks the changed files must pass, with `CHECKS` set (Before you start): TEL-CI-04
   gate, TEL-CI-07 locators, TEL-CI-10 locator, TEL-CI-11 locator and gate in `QUALITY/ci-identity.md`,
   and TEL-CORR-06 gates and the TEL-CORR-10 locator and gate in `QUALITY/correlation.md`. A gate
   prints nothing on pass; read each locator hit. Name any block you skip under `did not run:`.

6. Parse every edited workflow file with `actionlint` or `yamllint` when installed, else with any
   YAML parser on the machine, and check that the derive step precedes every other step that reads
   `TRACEPARENT` in each traced job. Name it under `did not run:` when no parser exists.

Done: items 2, 3, 5 and 6 pass, and item 4 ran or is named under `did not run:`.

## 8. Report

One line per hop, with exactly one status: **linked** (parent), **adopted** (CI context taken
unchanged), **linked by span link** (dispatch, service, rerun), **deliberate new root** (with the
reason and the row), or **not crossed** (with the reason). Two more statuses: **derived, child
not instrumented** (the CI step sets the context, the tool emits no spans) and **pending owner**
(with the open question). A status takes the suffix `, not measured (Windows)` where it applies.
The grain is one line per job key: matrix legs are folded into the line of their job. End with `ran:` and `did not run:` lines, the `untraced jobs:` list and the owner decisions taken.
Print the report in the reply; write it to a file or the pull request description only when the
task names one. Order: hop lines, then `ran:`, `did not run:`, `untraced jobs:`, `owner decisions:`, and last the
`pending owner: root source` line when that question is open. Example:

```text
ci.yml:test (matrix) -> cargo nextest | child process | TEL-CORR-03 | derived, child not instrumented
release.yml (workflow_dispatch) -> release | manual trigger | TEL-CI-07 | not crossed: no dispatcher
ran: derive_ids --self-test (ok); --check-script (ok: <case names>)
did not run: carrier_continuity cargo-nextest: emits no spans
untraced jobs: lint, build-docs
owner decisions: DOMAIN com.acme (unconfirmed)
pending owner: root source
```

## Shipped files

| File | What it is |
|---|---|
| [templates/ci-trace-context.sh](templates/ci-trace-context.sh) | GitHub first-step: derive trace id, parent span, run attributes, sampler; writes `$GITHUB_ENV`; exits 0 on bad input |
| [templates/gitlab-trace-context.sh](templates/gitlab-trace-context.sh) | GitLab (as of 2026-12): adopt `CI_TRACEPARENT` and `CI_TRACESTATE`, add run and job-attempt attributes; source it |
| [templates/otel-close-run.yml](templates/otel-close-run.yml) | Closing job `otel-close-run`: one root span per attempt, attempt link, never fails the workflow |
| [checks/derive_ids.py](checks/derive_ids.py) | Derives GitHub, CircleCI, Azure and scheduler-attempt (TEL-CI-15) ids; `--self-test`; `--check-script FILE` |
| [checks/fixtures/derive_ids/vectors.json](checks/fixtures/derive_ids/vectors.json) | Expected ids from the githubreceiver's golden files, plus the project vectors and script cases |

Set `DOMAIN` at the top of each shell template once, to your reverse domain; it names
`<domain>.ci.run.attempt` and `<domain>.ci.job.attempt`. The closing job writes the attempt as an
integer, `OTEL_RESOURCE_ATTRIBUTES` can only carry strings: a tool that needs the typed attribute
sets it in code. The shell templates use `sha256sum`, or `shasum -a 256` on macOS; the closing job
uses GNU `date -d` and runs on a Linux runner. Windows and macOS runs are not measured.

## Ask the owner

Do not decide these. State the safe default.

- Which root source: the githubreceiver or the closing job (TEL-CI-12). No default: ask.
- Trust of an inbound `TRACEPARENT` from a fork pull request or an unknown caller. Default: ignore.
- A hop that needs a secret to cross. Default: do not cross, start a new root, say so.
- Whether a cancelled run maps to span status ERROR in the closing job. Default: ERROR.
- One backend tenant per GitHub instance: the formula has no separator, so two instances can
  collide (TEL-CI-02).

## What agents get wrong here

1. **Assumed pickup**: expecting the SDK to read `TRACEPARENT`, expecting `docker run`, `sudo` or
   ssh to pass it, reading `$GITHUB_ENV` in the step that wrote it, expecting GitLab to set
   `TRACEPARENT` (TEL-CORR-01, 10, TEL-CI-05, 11).
2. **Carrying a minted id through job `outputs:`**, which re-run-failed-jobs then reuses
   (TEL-CI-04).
3. **Deriving where a CI context exists**: re-padding `CI_PIPELINE_ID`, or computing a GitLab id
   by the GitHub formula (TEL-CI-05, TEL-CI-02).
4. **Two root emitters**, or an in-step tool exporting the derived job span (TEL-CI-12).
5. **Parenting a dispatched run to its dispatcher**, or exporting `parent_traceparent` as
   `TRACEPARENT` (TEL-CI-07).
6. **A pasted formula**: hashing the job name, the GitHub check-run id for the trace, or inserting a
   separator. Run `derive_ids.py` and compare (TEL-CI-02).
7. **Headers in the carrier path**: `OTEL_EXPORTER_OTLP_HEADERS` in `$GITHUB_ENV`, dotenv or
   `docker run -e` (TEL-CORR-06).
8. **Run id as a metric label** or as the per-process id (TEL-CI-09, TEL-CORR-11).
9. **A green step with no read-back**: the script ran, but no trace was compared (step 7).

## Dates and versions

Read 2026-12-04. Re-check a row on the event named.

| Fact | Value | Source and date | Re-check when |
|---|---|---|---|
| githubreceiver id formula | trace `sha256("<run><attempt>t")[0:32]`, root `sha256("<run><attempt>s")[16:32]`, job `sha256("<check_run_id>-j")[16:32]` | contrib v0.166.0 `trace_event_handling.go` and golden files, fetched 2026-12-04 | the receiver version in use moves: re-fetch the golden files and update `vectors.json` |
| `UseCheckRunID` gate | on by default, beta since v0.151.0 | receiver README and `metadata.yaml` at v0.166.0 | the gate changes stage |
| GitLab `CI_TRACEPARENT` | set when the pipeline trace export is on (job span id once the `ci_traceparent_export_span_id` flag is on, fully enabled on gitlab.com 2026-10-19) | GitLab work item 631980 | each GitLab minor release |
| `CI_JOB_RETRY_COUNT` | variable from GitLab 19.3, 0 on the first run | GitLab docs, 2026-12-04 | each GitLab minor release |
| Buildkite and Jenkins context | agent v3.100 or later with tracing on injects `TRACEPARENT` from the agent's own root span; `BUILDKITE_TRACING_TRACEPARENT` joins Buildkite's trace and needs the opt-in `tracing-propagate-traceparent` (agent version UNVERIFIED (2026-12-04)); Jenkins plugin, sh, bat and powershell steps only | provider docs, 2026-12-04 | each agent or plugin release |

## Siblings

- `telemetry-quality` (rule) and `telemetry-quality-reference` own the rows, the language
  snippets and `carrier_continuity.py`.
- `telemetry-instrument` adds telemetry to a tool that emits none. `telemetry-analyze` queries
  the result. `telemetry-review` grades a change against the whole rule.
