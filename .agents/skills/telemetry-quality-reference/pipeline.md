---
title: Collector Pipeline, Gateway Safety and CI-Native Tracing
summary: The TEL-PIPE rows for Collector operations, owning version pins and component ids, the memory limiter, persistent queues and sizing, batching, allow-list redaction, bind and auth, self-metrics, derived metrics, file hand-off, the githubreceiver, the closing job and the backend protocol choice
---

# Collector Pipeline, Gateway Safety and CI-Native Tracing

Owns what a Collector between the tool and the backend must configure: the pin, component ids, `memory_limiter`, the persistent queue and its sizing, batching, the export allow-list, bind and auth, self-metrics, derived metrics, the file hand-off, the githubreceiver and the closing job. SDK queues and delivery checks are TEL-RUN rows. The allow-list at the first hop and the IP drop are TEL-PRIV-08 and TEL-PRIV-15. Span-metric limits and units are TEL-SIG-05 and TEL-SIG-06. CI identity and the single root source are TEL-CI rows. Backend limits, prices and defaults live only in `references/facts.md`, cited as `TEL-F` rows.

Contents: [Dates and Versions](#dates-and-versions) · [How to Run the Checks](#how-to-run-the-checks) ·
[Pin, Ids and Safe Pipeline](#pin-ids-and-safe-pipeline) · [Queue and Batching](#queue-and-batching) ·
[Allow-List, Bind and Auth](#allow-list-bind-and-auth) · [Self-Metrics and Derived Metrics](#self-metrics-and-derived-metrics) ·
[Hand-Off and CI-Native Tracing](#hand-off-and-ci-native-tracing) · [Backend Protocol and Facts](#backend-protocol-and-facts) ·
[Templates](#templates) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

## Dates and Versions

Read 2026-12-04, against Collector contrib v0.166.0 (published 2026-11-24). "Measured" means run on that binary on 2026-12-04 and not stated by its documentation. The startup log and `otelcol-contrib featuregate` are the authority, not memory.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Current release v0.166.0; core v0.166.0 | TEL-F66, 2026-11-24 | 01 | each release |
| Component ids are renaming: `span_metrics`, `delta_to_cumulative`, `otlp_http`, `otlp_grpc`; the old ids warn `alias is deprecated` (measured) | TEL-F70, TEL-F71, TEL-F76 | 02 | each release |
| Batch processor deprecated; queue batching default in v0.171.0 (Feb 2027), processor removed in v0.177.0 (May 2027); gate `pkg.exporterhelper.queueBatchEnabled` Alpha and off in 0.166.0 | TEL-F67, TEL-F75 | 05, 06 | at v0.171.0 |
| A persistent queue held 2,000 of 2,000 spans across SIGKILL, an in-memory queue 0 of 2,000 (measured) | this file | 04 | each release |
| The default queue is 1,000 requests: 1,000 one-span requests accepted, 9,000 refused with 503 (measured) | this file | 05 | each release |
| `redaction` `allowed_keys` also strips RESOURCE attributes, so `service.name` vanishes unless listed (measured, not documented) | this file | 07 | each release |
| `max_elapsed_time` below `max_interval` and `min_size` above `queue_size` fail `validate` (measured, not documented) | this file | 04, 05 | each release |
| `spanmetrics` default unit is `ms`; the gate that flips it has been Alpha since v0.137.0 | TEL-F72 | 12 | each release |
| `count` connector is stateless per batch: one delta monotonic sum per batch, full resource copied (measured; the README says otherwise) | TEL-F74 | 12 | each release |
| githubreceiver is alpha; `UseCheckRunID` is on by default (Beta, measured from `featuregate`); the run id is written as an INT; committer name and email are exported | TEL-F68, TEL-F78 | 15, 16 | each release |
| Internal metric names carry no `_total` suffix on the 0.166.0 Prometheus pull endpoint (measured); on an OTLP push into Prometheus monotonic sums get `_total` (TEL-F07) | TEL-F79, TEL-F07 | 11 | each release |
| GitLab built-in export is Beta and unauthenticated by default; it exports user names and the commit message | TEL-F59, TEL-F60, TEL-F62 | 09, 16 | 30 days |
| Datadog metrics intake accepts only delta; its traces intake refuses gRPC; Sentry drops span events | TEL-F40, TEL-F41, TEL-F46 | 19 | 30 days |
| Derived-metric run: 30 one-span processes gave 30 `span_metrics` streams of 1 by default, and 1 stream of 30 with `resource_metrics_key_attributes`, still stamped with the first process's `service.instance.id` until a `transform` deleted it (measured) | this file | 12 | each release |

## How to Run the Checks

A check passes when stdout is empty. Never judge by exit status: `xargs` exits 123 when `grep` finds nothing in a batch, which is every no-hit command here and is not an error. Run from the repository root. Set `CHECKS=.claude/skills/telemetry-quality-reference/checks` and define `live` (below) first; the plain `awk` commands pipe through `live`. Every list skips `testdata/`: a parser fixture is not a production config, so a fixture that a test rig actually runs (a rig collector config) is reviewed by hand. The `.github/workflows` list hides the git warning about a missing directory with `2>/dev/null`; that warning is not output. Blocks use `"$CHECKS"/file_gate.awk` (`HAS`, `ALSO`, `LACKS` as POSIX ERE in the environment; it prints each file that has `HAS` and `ALSO` and lacks `LACKS`). Patterns are POSIX ERE with `[[:space:]]` and explicit boundary classes, never `\s` or `\b`. An empty population is a pass by absence: run the canary first. A config whose receivers bind only `127.0.0.1` is a test sink and is exempt from TEL-PIPE-03, 04, 05 and 08. "CI-only" marks a part that needs the binary or a running Collector.

```sh
CHECKS=.claude/skills/telemetry-quality-reference/checks
# live: keeps only files that exist (git lists a tracked dangling symlink, and awk aborts the whole batch on it)
live() { xargs -0 -r sh -c 'for f; do if [ -f "$f" ]; then printf "%s\0" "$f"; fi; done' sh; }
# canary: any output means the config list is empty or the gate script is missing
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' \
  | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: no YAML listed" }'
test -f "$CHECKS"/file_gate.awk || echo "canary: $CHECKS/file_gate.awk not found"
```

## Pin, Ids and Safe Pipeline

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-01 | Pin the Collector by exact version: `otel/opentelemetry-collector-contrib:0.166.0`, an OCB manifest with explicit versions, or a tool pin. Never use `latest` or an untagged image. Use contrib or OCB whenever the config names `file_storage`, `redaction`, `tail_sampling`, an auth extension or the `github` or `gitlab` receiver; core is a forwarder or a test sink. | Component ids, defaults and gate stages change per release in this era. The core manifest omits the components a safe gateway needs, so the config fails to start or silently runs without persistence. | See block TEL-PIPE-01. The second command catches a core image in the same file as a contrib-only component; a config and its image in different files are reviewed by hand. | MUST |
| TEL-PIPE-02 | Write current component ids (`otlp_http`, `otlp_grpc`, `span_metrics`, `delta_to_cumulative`, `basic_auth`, as of 2026-12) and treat any `alias is deprecated` startup warning as a failing check. | Deprecated aliases are removed in a later release, and then the gateway refuses to start on upgrade. Measured on 0.166.0: warnings for `spanmetrics` and `deltatocumulative` (TEL-F70, TEL-F71, TEL-F76). Whether `basicauth` still loads as an alias was not measured. | See block TEL-PIPE-02: read the pin with its first command and run the second only when the pinned Collector (image tag, go.mod otelcol line, builder manifest) is v0.166.0 or newer. Below that the old ids are current and a hit is not a finding. The definitions, block-list items and flow-list uses are matched. CI-only: start the pinned image with the config; the container log holds no line `alias is deprecated`. | SHOULD |
| TEL-PIPE-03 | Put `memory_limiter` first in every pipeline's processor list, and accept data only from senders that retry refused data. A sender that cannot retry (a one-shot CLI with retries off, TEL-RUN-11) gets a gateway sized so the limiter does not trip, plus a TEL-RUN-09 count check. | The Collector README says to add the limiter as the first processor. A one-shot CLI sends once, so every refusal is a permanent loss that only the count check sees. | See block TEL-PIPE-03: files with pipelines and no limiter, flow lists, then block lists, first entry. A test sink on loopback is exempt. | MUST |

## Queue and Batching

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-04 | Give every exporter that leaves the host a `sending_queue` with `storage:` naming a `file_storage` extension on a persistent volume (never tmpfs or an ephemeral container layer), and `retry_on_failure` with `max_elapsed_time` either `0` or at least `max_interval`. Run `validate` in CI. | Measured on 0.166.0: SIGKILL with the backend down recovered 2,000 of 2,000 spans with storage and 0 of 2,000 without. `max_elapsed_time: 1s` with `max_interval: 5s` fails `validate`; the exporter README defines both fields with no cross-check. | See block TEL-PIPE-04 (a queue without storage). An exporter with no `sending_queue:` at all is not caught by grep; review it. CI-only: `otelcol-contrib validate --config` exits 0, and a kill test lands N of N unique span ids. | MUST |
| TEL-PIPE-05 | Declare `sizer` and `queue_size` in every `sending_queue`. Use `sizer: items` (or `bytes` when the backend limit is in bytes) with a number sized for the outage to ride out; the blog example is `100_000` items. Keep `min_size` at or below `queue_size`. Budget disk as `queue_size` times typical item size. | The default is 1,000 requests, so one-span requests overflow at 1,000 spans (measured: 1,000 accepted, 9,000 refused). After the v0.171.0 flip, requests are unbatched and smaller, so a `requests` sizer holds less (TEL-F67). `min_size` above `queue_size` fails `validate`; the README says only "should be". 2,000 spans took 524,288 bytes of disk (an upper bound). | See block TEL-PIPE-05. Only a `sizer:` or `queue_size:` that is a direct child of `sending_queue` counts; one under `sending_queue.batch` does not. A flow-style `sending_queue: {...}` is not read. CI-only: `validate` rejects `min_size` above `queue_size`. | MUST |
| TEL-PIPE-06 | Add no `batch` processor to a new or edited config. Batch with `sending_queue.batch` (`flush_timeout`, `min_size`, `max_size`), and never both in one pipeline. | The processor is deprecated; queue batching becomes the default in v0.171.0 (Feb 2027) and the processor is removed in v0.177.0 (May 2027) (TEL-F67). The Collector warns when both are present. | See block TEL-PIPE-06: the definition, block-list and flow-list uses, in files that have a `pipelines:` key. It assumes the config's top level at column 0 with a 2-space indent, so the deeper `sending_queue.batch` is not flagged. | SHOULD |
| TEL-PIPE-10 | Make any per-tenant decision keyed on request metadata (routing to a tenant's exporter, `batch.partition.metadata_keys`) before the persistent queue. Exporter credentials come from the exporter's own auth extension, never from the incoming request. | Auth-extension context is not propagated through a persistent queue, so routing after it mixes tenants or loses the key. Stored data never carries credentials (TEL-RUN-14). | See block TEL-PIPE-10. It is a review list, not a pass or fail: in each file printed, the routing connector or partition key sits upstream of the queued exporter. | SHOULD |

## Allow-List, Bind and Auth

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-07 | Place the export allow-list after `memory_limiter` and before every exporter that leaves the trust boundary, including a `file` exporter. First a `transform` resource `keep_matching_keys` with the OTTL regex escaped as `\\.`; then `redaction` with `allow_all_keys: false`, an `allowed_keys` list that names `service.name`, `service.namespace` and the run-identity keys (TEL-CI-06), and `summary: silent`. This extends TEL-PRIV-08 to every shared-backend pipeline. | Measured: `allowed_keys` also filtered the resource and dropped `service.name` (the backend shows `unknown_service`). `summary: info` stamps `redaction.*.count` onto every span. A single `\.` in the OTTL string makes the Collector refuse to start. A file exporter before redaction writes raw canaries to disk. | See block TEL-PIPE-07 (five commands, each printing nothing). Ordering, with no `file` exporter before redaction, is not greppable; TEL-PIPE-08 proves it. | MUST |
| TEL-PIPE-08 | Ship a canary test with every Collector config that exports to a shared backend, and let the test name the config file it loads. Send one request with planted values: an email, a `ghp_`-shaped token, a home-directory path, a committer email as a RESOURCE attribute, an allowed key whose value holds an email. Assert that no canary byte appears in the `file` exporter output and that `service.name` and `cicd.pipeline.run.id` (as a string) do appear. | Processor semantics (resource filtering, value masking only on allowed keys, regex escaping) are misread from the docs; only the output proves the config. The measured canary run caught all three. It is the gateway sibling of TEL-PRIV-11. | See block TEL-PIPE-08: a config with an exporter is listed unless a canary file names it. A comment in the config never satisfies it. The `canary_payload.py` check with `--files` reads the exported file. Inside the test, the canary count is 0, `service.name` appears, and the run id is a `stringValue`. | MUST |
| TEL-PIPE-09 | Bind OTLP receivers to loopback unless an `auth:` extension and TLS are configured on that protocol. A gateway shared across repositories or CI tenants uses `oidc` (the CI provider's issuer, an `audience`). A single-tenant gateway uses `bearertokenauth` with `filename:` from a mounted secret. Never commit an inline `token:` or `tokens:` value. For GitLab's built-in export, turn on bearer enforcement. | Alloy's `otelcol.receiver.otlp` defaults to `0.0.0.0:4317` and `0.0.0.0:4318` with no auth, the Collector documentation's own examples use `0.0.0.0`, and GitLab's endpoint accepts telemetry without authentication by default (TEL-F30, TEL-F60). A shared runner network counts as exposed. | See block TEL-PIPE-09. The match is per file, not per receiver, and Alloy's implicit `0.0.0.0` (a `grpc` or `http` block with no `endpoint`) is invisible to grep: review every `otelcol.receiver.otlp` block. | MUST |

## Self-Metrics and Derived Metrics

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-11 | Scrape the Collector's own metrics from outside the pipeline they describe (`service.telemetry.metrics.readers` with a `pull` reader on `127.0.0.1` or a private address, not a `periodic` reader that exports through the Collector's own pipeline). Alert on `otelcol_receiver_refused_*`, `otelcol_exporter_send_failed_*`, `otelcol_exporter_enqueue_failed_*`, and `otelcol_exporter_queue_size` over `otelcol_exporter_queue_capacity` above 0.8, with series names read from the metrics the backend actually stores. | A failing pipeline cannot report its own failure. Measured on 0.166.0: the pull endpoint serves the counters with no `_total` suffix, while an OTLP push into Prometheus adds `_total` to monotonic sums (TEL-F79, TEL-F07). The suffix depends on the ingestion path, so queries copied from another path return nothing. The alert list itself is TEL-RUN-10's. | See block TEL-PIPE-11: a `periodic` reader (self-reporting through its own pipeline), a `pull` reader with no loopback host, and a `_total` series name as a review list tied to the ingestion path. CI-only: the metrics endpoint on port 8888 lists each alerted name at least once. | SHOULD |
| TEL-PIPE-12 | When a Collector derives metrics from short-lived producers (`count`, `span_metrics`, `signal_to_metrics`), remove per-process and per-person resource identity in the METRICS pipeline after the connector: `delete_key` for `service.instance.id`, installation ids and CI run ids, or `keep_matching_keys` for a bounded set. Set `resource_metrics_key_attributes` on `span_metrics`. Feed a cumulative backend through `delta_to_cumulative` placed after that drop, on one instance. | Measured: default `span_metrics` made 30 streams of 1 for 30 processes. Keyed, it made 1 stream of 30 stamped with the first process's id. `count` emitted delta points that copied each process's resource. With the drop, both gave one `service.name` stream of 30. This is the mechanism behind the resource clause of TEL-SIG-03; TEL-SIG-06 keeps the dimension and `default_value` parts. | See block TEL-PIPE-12. CI-only: send N single-span requests with distinct `service.instance.id`; the derived-metrics file holds one resource per `service.name` with calls equal to N. Other per-process keys and the `context: resource` placement are reviewed by hand. | MUST |

## Hand-Off and CI-Native Tracing

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-14 | Hand off for analysis through a `file` exporter that writes OTLP JSON lines after redaction, with `rotation` (no `append`) and no `compression` when the reader is `otlpjsonfile`. Upload the file as the run's artifact. Convert to Parquet downstream; claim no Parquet exporter. | The `file` exporter is alpha. `append` cannot be combined with `rotation`, and the `otlpjsonfile` receiver reads only uncompressed JSON. No Parquet component exists in the contrib manifest at 0.166.0. | See block TEL-PIPE-14. `compression` on a file read by `otlpjsonfile` spans two configs and is reviewed. | SHOULD |
| TEL-PIPE-15 | Run the githubreceiver webhook only behind a `secret:` read from the environment, plus a WAF or authenticating proxy (`required_headers` when the proxy adds one). Subscribe the GitHub App to `workflow_run` and `workflow_job` only. | The README asks for exactly this; without the secret the endpoint accepts forged events. The receiver is alpha (TEL-F68). | See block TEL-PIPE-15. The proxy and the App subscription live outside the config and are reviewed. | MUST |
| TEL-PIPE-16 | Wherever the githubreceiver is deployed, add a resource `transform` before export: `cicd.pipeline.run.id` as a string (`String(...)`; OTTL has no `Str`), and delete `vcs.ref.head.revision.author.name`, `vcs.ref.head.revision.author.email` and `cicd.pipeline.run.sender.login`. For GitLab's built-in export, drop `pipeline.user.*`, `job.user.*`, `gitlab.cicd.*.user.*` and `pipeline.commit.message` the same way. | At v0.166.0 the receiver writes the run id as an INT, while the registry, GitLab and TEL-CI-06 use a string, so joins break on type. It also exports the committer's identity (TEL-F78, TEL-F62). Measured on 0.166.0: `String(...)` passes `validate`; `Str(...)` fails with `undefined function "Str"`. | See block TEL-PIPE-16 (four commands, each printing nothing). The TEL-PIPE-08 canary carries an author email and an int run id. | MUST |
| TEL-PIPE-18 | Without a receiver, end the workflow with a closing job whose job id is `otel-close-run` (the marker the checks grep), never alongside the githubreceiver (TEL-CI-12). The job lists every job inside the span in `needs:` and runs under `if: ${{ always() }}`. It reads `run_started_at` from the runs API (the `github` context has no start time, TEL-F58) and maps `needs.*.result` to the status. It posts once with `curl --retry 2 --max-time 10` to a gateway URL from a variable, never a vendor key. On failure it prints a `::warning::` line and exits 0. | Telemetry must never change the build outcome, and vendor keys in job env leak to every step (TEL-CORR-06). The shell part was run locally against contrib 0.166.0: HTTP 200, ids equal to the receiver's code, the attempt-2 link pointing at attempt 1. | See block TEL-PIPE-18 (two commands, each printing nothing; a script the job calls is grepped the same way). CI-only: running the script with a gateway URL on a closed port exits 0 and prints `::warning::`. | MUST |

## Backend Protocol and Facts

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PIPE-19 | Choose each backend's protocol and temporality from the facts table, never by symmetry. `http/protobuf` is the portable default. Datadog's metrics intake gets delta (SDK preference or `cumulativetodelta`). Prometheus and Mimir stay cumulative. When Sentry is a target, never store a fact only as a span event or rely on link search. | Datadog's traces intake refuses gRPC and its metrics intake rejects cumulative. Sentry drops span events. Prometheus delta is experimental (TEL-F26, TEL-F40, TEL-F41, TEL-F46, TEL-F47). | See block TEL-PIPE-19 (delta outside a Datadog profile). The per-profile protocol is reviewed against the facts row. | SHOULD |
| TEL-PIPE-20 | Cite every backend limit, price, default, stability level or gate stage as a `TEL-F` row in `references/facts.md` in the catalog grammar: `refresh_days` 30 for pricing, quotas, Beta features and gate stages, 90 for limits, 180 for endpoint shapes; `source_date` a full date or `none`; an `expect` regex. Never copy a value into a rule or skill body. | These values moved within months during the research: batching, renames, gate stages, the GitLab Beta, Buildkite plans. The checker rejects other intervals and month-only dates. | An authoring-time rule for this catalog's own `references/facts.md`, not for an adopter repository. See block TEL-PIPE-20: the facts checker prints nothing. It runs only where `skills/channel-publishing/checks/facts_check.py` exists (this catalog's source repository); elsewhere it prints nothing and the row is not enforced. | SHOULD |

### Check blocks

Every command prints nothing when the rule holds. Each command spells out its own `git ls-files` list.

```sh
# TEL-PIPE-01: a floating or missing tag on a Collector image or tool pin
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.toml' ':(glob)**/*Dockerfile*' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -E -e '(image:|FROM )[[:space:]]*"?[^[:space:]]*(opentelemetry-collector(-contrib)?|otelcol(-contrib)?)"?[[:space:]]*$' -e '(opentelemetry-collector(-contrib)?|otelcol(-contrib)?):latest' --
# TEL-PIPE-01: the core image in a file that names a contrib-only component
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+(file_storage|redaction|tail_sampling|bearertokenauth|oidc)(/[A-Za-z0-9_-]+)?:' ALSO='otel/opentelemetry-collector:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-02: read the pin first; run the command below only when it is v0.166.0 or newer (below that the old ids are current)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/go.mod' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*Dockerfile*' ':(glob)**/*.toml' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -E -e 'collector/otelcol[[:space:]]+v[0-9]' -e '(opentelemetry-collector(-contrib)?|otelcol(-contrib)?):[0-9]' -e 'otelcol_version:' --
# TEL-PIPE-02: deprecated component ids as definitions, list items and flow-list uses
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -E -e '^[[:space:]]+(-[[:space:]]+)?(otlphttp|spanmetrics|deltatocumulative|basicauth)(/[A-Za-z0-9_-]+)?:?[[:space:]]*$' -e '(receivers|processors|exporters|connectors|extensions):[[:space:]]*[[]([^]]*[[,[:space:]])?(otlphttp|spanmetrics|deltatocumulative|basicauth)(/[A-Za-z0-9_-]+)?[],[:space:]]' -e 'authenticator:[[:space:]]*basicauth' --
# TEL-PIPE-03: files with pipelines and no memory_limiter first entry
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+pipelines:' ALSO='^(receivers|exporters|connectors):' LACKS='processors[:][[:space:]]*[[][[:space:]]*memory_limiter|^[[:space:]]+-[[:space:]]+memory_limiter[[:space:]]*$' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-03: flow lists whose first entry is not memory_limiter (only files with a pipelines key; a Tempo metrics_generator list is not a pipeline)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+pipelines:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' | xargs -0 -r grep -H -n -E -e 'processors[:][[:space:]]*[[]' -- | grep -v -E -e 'processors[:][[:space:]]*[[][[:space:]]*memory_limiter'
# TEL-PIPE-03: block lists whose first entry is not memory_limiter
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | live | xargs -0 -r awk -- 'FNR == 1 { p = 0 } p && $0 !~ /memory_limiter/ && $0 !~ /^[[:space:]]+-[[:space:]]+[A-Za-z_0-9-]+(\/[A-Za-z_0-9-]+)?:/ { print FILENAME ":" FNR ": " $0 } { p = ($0 ~ /^[[:space:]]+processors[:][[:space:]]*$/) }'
# TEL-PIPE-04: a file with more sending_queue blocks than file_storage references
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | live | xargs -0 -r awk -- 'FNR == 1 { if (f != "" && q > s) print f; f = FILENAME; q = s = 0 } /sending_queue:/ { q++ } /storage:[[:space:]]*file_storage/ { s++ } END { if (f != "" && q > s) print f }'
# TEL-PIPE-05: a file with more sending_queue blocks than direct-child sizer or queue_size lines (a sizer under sending_queue.batch is not counted)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | live | xargs -0 -r awk -- 'function ind(s) { match(s, /^[ ]*/); return RLENGTH } FNR == 1 { if (f != "" && (z < q || n < q)) print f; f = FILENAME; q = z = n = 0; qi = -1 } qi >= 0 && $0 !~ /^[[:space:]]*(#|$)/ { i = ind($0); if (i <= qi) qi = -1; else if (ci < 0) ci = i } /sending_queue:/ { q++; qi = ind($0); ci = -1; next } qi >= 0 && i == ci && /^[[:space:]]+sizer:/ { z++ } qi >= 0 && i == ci && /^[[:space:]]+queue_size:/ { n++ } END { if (f != "" && (z < q || n < q)) print f }'
# TEL-PIPE-06: a batch processor definition, block-list use or flow-list use (only files with a pipelines key; an OpenAPI enum named batch is not a processor)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+pipelines:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk -- | tr '\n' '\0' | xargs -0 -r grep -H -n -E -e '^[[:space:]]{1,3}batch(/[A-Za-z0-9_-]+)?:[[:space:]]*([{][}])?[[:space:]]*(#.*)?$' -e '^[[:space:]]+-[[:space:]]+batch(/[A-Za-z0-9_-]+)?[[:space:]]*$' -e 'processors[:][[:space:]]*[[]([^]]*[[:space:],])?batch(/[A-Za-z0-9_-]+)?[[:space:]]*[],]' --
# TEL-PIPE-07: a redaction processor without allow_all_keys false, silent summary, service.name or the resource keep-list
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+redaction(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='allow_all_keys:[[:space:]]*false' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+redaction(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='summary:[[:space:]]*silent' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+redaction(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='allowed_keys:.*service[.]name|^[[:space:]]+-[[:space:]]+service[.]name[[:space:]]*$' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+redaction(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='keep_matching_keys' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-07: an OTTL regex with a single backslash before the dot
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -E -e 'keep_matching_keys[(].*[^\\][\\][.]' --
# TEL-PIPE-08: an exporting config that no canary file names
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*canary*' ':(exclude,glob)**/testdata/**' \
  | live | xargs -0 -r awk -- 'FILENAME ~ /canary/ { c = c "\n" $0; next } /^[[:space:]]+(otlp_http|otlphttp|otlp_grpc)(\/[A-Za-z0-9_-]+)?:[[:space:]]*$/ { cfg[FILENAME] = 1 } END { for (f in cfg) { n = split(f, p, "/"); if (index(c, p[n]) == 0) print f } }'
# TEL-PIPE-09: OTLP bound on all interfaces with no auth line, then with no tls line (this skill's own text is excluded)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.alloy' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/telemetry-quality-reference/**' ':(exclude,glob)**/testdata/**' \
  | HAS='(0[.]0[.]0[.]0|[[]::[]]|endpoint:[[:space:]]*"?):?(4317|4318)' LACKS='^[[:space:]]+auth[[:space:]]*[:={]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.alloy' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/telemetry-quality-reference/**' ':(exclude,glob)**/testdata/**' \
  | HAS='(0[.]0[.]0[.]0|[[]::[]]|endpoint:[[:space:]]*"?):?(4317|4318)' LACKS='^[[:space:]]+tls[[:space:]]*[:{]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-09: an inline token value inside a bearertokenauth section
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.alloy' ':(glob)**/*.toml' ':(glob)**/*.env' ':(exclude,glob)**/testdata/**' \
  | live | xargs -0 -r awk -- 'FNR == 1 { b = 0 } /bearertokenauth/ { b = 1 } b && /^[[:space:]]+tokens?[[:space:]]*[:=][[:space:]]*"?[A-Za-z0-9_-]{16,}"?[[:space:]]*$/ { print FILENAME ":" FNR ": " $0 }'
# TEL-PIPE-10: files that route on request metadata and also use a persistent queue (a review list)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='include_metadata:[[:space:]]*true|metadata_keys' ALSO='storage:[[:space:]]*file_storage' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-11: a Collector that reports through its own pipeline (a periodic reader), then a pull reader with no loopback host
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+-[[:space:]]+periodic:' ALSO='^[[:space:]]*readers:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+-[[:space:]]+pull:' ALSO='^[[:space:]]*readers:' LACKS='host:[[:space:]]*"?(127[.]0[.]0[.]1|localhost|[[]::1[]]|10[.]|192[.]168[.]|172[.](1[6-9]|2[0-9]|3[01])[.])' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-11: a _total suffix on an otelcol_ series name (a review list: correct on an OTLP-to-Prometheus path, wrong on the pull endpoint)
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.json' ':(glob)**/*.rules' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -E -e 'otelcol_[a-z_]+_total' --
# TEL-PIPE-12: a connector file with no identity drop, then a span_metrics file with no key attributes
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^connectors:' ALSO='^[[:space:]]+(count|span_metrics|spanmetrics|signal_to_metrics)(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='delete_key[(]attributes,[[:space:]]*"service[.]instance[.]id"[)]|keep_matching_keys' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+(span_metrics|spanmetrics)(/[A-Za-z0-9_-]+)?:[[:space:]]*$' LACKS='resource_metrics_key_attributes' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-14: append together with rotation, then a Parquet exporter claim
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | HAS='append:[[:space:]]*true' ALSO='^[[:space:]]+rotation:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.toml' ':(glob)**/*.md' ':(glob)**/*.mdx' ':(exclude,glob)**/testdata/**' \
  | xargs -0 -r grep -H -n -i -E -e '^[[:space:]]+(-[[:space:]]+)?parquet(/[A-Za-z0-9_-]+)?:?[[:space:]]*$' -e 'parquet_?exporter' --
# TEL-PIPE-15: a github receiver webhook with no secret read from the environment
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+github(/[A-Za-z0-9_-]+)?:[[:space:]]*$' ALSO='^[[:space:]]+webhook:' LACKS='secret:[[:space:]]*"?[$][{]env:' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-16: a github receiver with no string run id, then no delete_key for each personal attribute
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+github(/[A-Za-z0-9_-]+)?:[[:space:]]*$' ALSO='^[[:space:]]+webhook:' LACKS='cicd[.]pipeline[.]run[.]id"[]],[[:space:]]*String[(]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+github(/[A-Za-z0-9_-]+)?:[[:space:]]*$' ALSO='^[[:space:]]+webhook:' LACKS='delete_key[(]attributes,[[:space:]]*"vcs[.]ref[.]head[.]revision[.]author[.]name"[)]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+github(/[A-Za-z0-9_-]+)?:[[:space:]]*$' ALSO='^[[:space:]]+webhook:' LACKS='delete_key[(]attributes,[[:space:]]*"vcs[.]ref[.]head[.]revision[.]author[.]email"[)]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(exclude,glob)**/testdata/**' \
  | HAS='^[[:space:]]+github(/[A-Za-z0-9_-]+)?:[[:space:]]*$' ALSO='^[[:space:]]+webhook:' LACKS='delete_key[(]attributes,[[:space:]]*"cicd[.]pipeline[.]run[.]sender[.]login"[)]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-18: a closing job with no always() condition, then with no bounded curl
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/workflows/*.yml' ':(glob).github/workflows/*.yaml' 2>/dev/null \
  | HAS='^[[:space:]]+otel-close-run:' LACKS='if:[[:space:]]*([$][{][{][[:space:]]*)?always[(][)]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
git ls-files -z --cached --others --exclude-standard -- ':(glob).github/workflows/*.yml' ':(glob).github/workflows/*.yaml' 2>/dev/null \
  | HAS='^[[:space:]]+otel-close-run:' LACKS='curl .*--max-time' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-19: delta temporality outside a Datadog profile
git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.env' ':(glob)**/*.yml' ':(glob)**/*.yaml' ':(glob)**/*.toml' ':(glob)**/*.sh' ':(exclude,glob)**/testdata/**' \
  | HAS='OTEL_EXPORTER_OTLP_METRICS_TEMPORALITY_PREFERENCE[=:][[:space:]]*"?delta' LACKS='[Dd][Aa][Tt][Aa][Dd][Oo][Gg]' xargs -0 -r awk -f "$CHECKS"/file_gate.awk --
# TEL-PIPE-20: the facts grammar and refresh dates
F=skills/channel-publishing/checks/facts_check.py
test ! -f "$F" || python3 -I "$F" "$CHECKS"/../references/facts.md
```

## Templates

Each template is a starting point, not a drop-in. Swap the `com.example.` keys, the hosts and the volume paths. Run every TEL-PIPE block over a template after editing it. The templates carry no canary marker: [canary-test.md](templates/collector/canary-test.md) names them for TEL-PIPE-08. Add a canary file that names your copy before you rely on the check.

TEL-PIPE-13 is retired, not reused. TEL-PIPE-17 is retired, not reused.

| Template | Use |
|---|---|
| [gateway.yaml](templates/collector/gateway.yaml) | Contrib gateway: authenticated TLS receiver, `memory_limiter` first, resource keep-list then `redaction`, a persistent items-sized queue with exporter batching, self-metrics on loopback (TEL-PIPE-03 to 09, 11) |
| [derive-metrics.yaml](templates/collector/derive-metrics.yaml) | `span_metrics` and `count` with bounded dimensions, a cardinality limit and unit `s`; per-process identity deleted in the metrics pipeline; `delta_to_cumulative` after the drop (TEL-PIPE-12) |
| [file-handoff.yaml](templates/collector/file-handoff.yaml) | OTLP JSON lines after redaction, rotation at 64 MB, no append, no compression (TEL-PIPE-14) |

## What Agents Get Wrong Here

Ranked by judgement; no frequency measurement. Grouped by mechanism.

1. **Era-stale Collector config**: a `batch` entry beside `memory_limiter`; the ids `otlphttp`, `spanmetrics` and `deltatocumulative`; `_total` series names; trusting that `span_metrics` already reports seconds; "queue batching is default" (TEL-PIPE-02, 06, 11, TEL-SIG-05). Old posts dominate the corpus and each rename still works with only a warning.
2. **Durability and safety assumed from defaults**: an in-memory queue called persistent; the 1,000-request default left alone; `0.0.0.0:4317` copied from documentation; per-tenant routing after the persistent queue; `max_elapsed_time` below `max_interval` (TEL-PIPE-04, 05, 09, 10).
3. **Misread redaction semantics**: an allow-list without `service.name`; `summary: info` in production; OTTL `"\."`; a file exporter placed before redaction; trusting a blocklist (TEL-PIPE-07, 08).
4. **Per-process identity leaking into derived metrics**: `span_metrics` without `resource_metrics_key_attributes`; an installation id riding along on the resource; `delta_to_cumulative` on several instances (TEL-PIPE-12).
5. **CI identity mismatches at the gateway**: an int `cicd.pipeline.run.id`; the committer email exported; a receiver and a closing job both emitting the root; deriving a GitLab id from `CI_PIPELINE_ID` (TEL-PIPE-16, 18, TEL-CI-02, TEL-CI-12).
6. **Vendor behaviour by symmetry**: gRPC to Datadog's traces intake; cumulative metrics to Datadog; span events as the only exception record in Sentry; claiming a Parquet exporter (TEL-PIPE-14, 19, 20).
