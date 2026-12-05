---
title: "Usage telemetry"
description: "The fields, value sets and schema version of an OCX usage telemetry record, and the keys that join it to execution records."
---
<!-- doc_type: reference -->

The fields of an OCX usage record, the schema version they follow and the keys that join them to execution records. Arming, destinations and the cases that send nothing are in [Telemetry settings][telemetry-settings], and the switch-on steps are in [Send usage telemetry][guide-telemetry].

Primary signal: event

## Schema {#schema}

Every request carries one schema version on its resource, and the field tables on this page are that version. The names were checked against the OpenTelemetry semantic conventions as of 2026-12.

| Item | Value |
|---|---|
| Version key | `sh.ocx.schema.version`, an int on the resource. Written after every operator source, so no override applies |
| Version | `1` |
| Schema URL | `https://opentelemetry.io/schemas/1.45.0`, set on the resource and on the instrumentation scope |

A change to the field tables bumps the version or leaves it, by this rule.

| Change | Bumps the version |
|---|---|
| A removed key | yes |
| A renamed key | yes |
| A changed type, unit or meaning | yes |
| A changed presence rule of an existing key | yes |
| A new value in a frozen set (`sh.ocx.package.action`, `sh.ocx.package.outcome`, `sh.ocx.package.role`) | yes |
| A change of purpose, recipient or retention, a new key for a new purpose included | yes |
| A new optional key that serves a listed purpose | no |
| A new value in an open set (`sh.ocx.command.name`, `error.type`, `sh.ocx.ci.provider`) | no |
| A new provider mapping for the `cicd.*` or attempt keys | no |

See [Usage telemetry privacy][privacy-telemetry] for what the fields are for and who receives them.

## Fields {#fields}

One armed command sends one OTLP/HTTP protobuf logs request. It holds one resource, one command record and one package record for each distinct package digest the command installed, pulled or removed.

Presence is **always**, **best-effort** (omitted when undeterminable, never a placeholder) or the named condition. The Purpose column names the operator question the key answers.

### Resource {#fields-resource}

| Key | Type | Presence | Origin | Purpose | Value |
|---|---|---|---|---|---|
| `service.name` | string | always | OTel Stable | tell OCX records from other services in one backend | `ocx`, unless an operator override applies |
| `service.version` | string | always | OTel Stable | group usage by OCX release | the version `ocx version` prints |
| `service.instance.id` | string | always | OTel Stable | join the records of one invocation, the invocation id | lowercase hyphenated random UUID v4 per process, never derived from the installation id, the host or the pid. Written after every operator source, so no override applies |
| `sh.ocx.schema.version` | int | always | OCX | select the field tables a record follows | `1`, see [Schema](#schema) |
| `os.type` | string | best-effort | OTel (Development), execution records | see which operating systems run OCX | `linux`, `darwin`, `windows` |
| `host.arch` | string | best-effort | OTel (Development), execution records | see which architectures run OCX | architecture of the running `ocx` binary, which differs from the CPU only under emulation (`amd64`, `arm64`) |
| `host.name` | string | best-effort | OTel (Development) and ECS, execution records | group runs by host | the host name |
| `process.pid` | int | always | OTel RC and ECS | tell concurrent runs on one host apart | this `ocx` process |
| `process.parent_pid` | int | best-effort, omitted on Windows | OTel, execution records | join a record to the execution record of the parent process | the parent process |
| `app.installation.id` | string | best-effort, only with a collector destination, outside CI and never in the `log` preview | OCX | count installations of an opted-in cohort | lowercase hyphenated UUID v4, kept in `$OCX_HOME/state/telemetry/installation-id`. Delete the file to [reset it][installation-id] |
| `sh.ocx.interactive` | bool | always | OCX | separate terminal use from scripted use | stderr is a terminal |
| `sh.ocx.ci.provider` | string | when a CI provider is detected | OCX | separate CI runs by provider | open set, first match wins: `github` (`GITHUB_ACTIONS` truthy), `gitlab` (`GITLAB_CI` truthy), `buildkite` (`BUILDKITE` truthy), `circleci` (`CIRCLECI` truthy), `azure` (`TF_BUILD` truthy), `jenkins` (`JENKINS_URL` and `BUILD_ID` both set), else `other` (`CI` truthy) |
| `cicd.pipeline.run.id` | string | GitHub, GitLab, when the source is non-empty | OTel Release Candidate, as of 2026-12 | join the jobs of one pipeline run | `GITHUB_RUN_ID` or `CI_PIPELINE_ID`. Other providers: set it with `OTEL_RESOURCE_ATTRIBUTES` |
| `cicd.pipeline.task.name` | string | GitHub, GitLab, when the source is non-empty | OTel Release Candidate, as of 2026-12 | tell the jobs of a run apart | `GITHUB_JOB` or `CI_JOB_NAME` |
| `cicd.pipeline.task.run.id` | string | GitLab, when the source is non-empty | OTel Release Candidate, as of 2026-12 | tell repeated or matrix runs of one job apart | `CI_JOB_ID`. On GitHub the key comes from `OTEL_RESOURCE_ATTRIBUTES`, set as in [Join CI jobs][guide-ci-join-github] |
| `sh.ocx.ci.run.attempt` | int | GitHub, when `GITHUB_RUN_ATTEMPT` is a plain integer of 1 or more | OCX | keep a re-run apart from its first attempt | `GITHUB_RUN_ATTEMPT`, counted from 1 over the whole run, so a re-run keeps its run id |
| `sh.ocx.ci.job.attempt` | int | GitLab, when `CI_JOB_RETRY_COUNT` is a plain integer of 0 or more | OCX | keep a retried job apart from its first attempt | `CI_JOB_RETRY_COUNT` plus 1, counted from 1 per job. A sign, a space or a value that does not fit a 64-bit integer leaves the key out |
| *(operator keys)* | string, coerced to the key's type for `process.pid`, `process.parent_pid`, `sh.ocx.interactive`, `sh.ocx.ci.run.attempt` and `sh.ocx.ci.job.attempt` | when set | `OTEL_RESOURCE_ATTRIBUTES`, `resource_attributes` | add the identifiers the provider variables do not carry | any key, sent as given, `app.installation.id` and values another tool put in `OTEL_RESOURCE_ATTRIBUTES` included, also in CI and in a `log` preview. A value that does not parse as the type of a typed key is skipped |

### Command record {#fields-command}

Event name `sh.ocx.command`, exactly one per request.

| Key | Type | Presence | Origin | Purpose | Value |
|---|---|---|---|---|---|
| `sh.ocx.command.name` | string | always | OCX | rank the most used commands | open set: the command path joined by spaces, such as `package install` or `direnv init` |
| `sh.ocx.command.duration` | double, seconds | always | OCX | measure how long commands take | from entry into the command to the outcome being known |
| `process.exit.code` | int | always | OTel RC | group failures by the bounded exit class | the process exit code. OCX's own codes are a closed set, see [exit codes][exit-codes], and a bare `package test` returns the exit code of the tested command |
| `error.type` | string | when the command returned an error | OTel Stable | name the cause of a failed command | the `error.detail` slug of that error, `_OTHER` when none classified. The slugs are listed per exit code in the [exit codes][exit-codes], per command in the [command reference][cmd-reference] and in the [error document][error-document] |

`process.exit.code` is the bounded class for dashboards, and `error.type` is the detail under it. A non-zero exit code returned as a normal result carries no `error.type`.

### Package record {#fields-package}

Event name `sh.ocx.package`. One per distinct package digest the command installed, pulled or removed, and one per package whose setup failed after it resolved.

| Key | Type | Presence | Origin | Purpose | Value |
|---|---|---|---|---|---|
| `artifact.purl` | string | always | OTel (Development), execution records | identify the exact package release | the `pkg:oci` purl, as plain text, see [Package identity](#package-identity) |
| `sh.ocx.package.repository_url` | string | always | OCX | rank packages without one row per release | `<registry>/<repository>`, such as `ocx.sh/astral-sh/uv`: the purl's `repository_url` qualifier after percent-decoding, with no digest, tag or platform |
| `sh.ocx.package.action` | string | always | OCX | separate installs, pulls and removals | frozen set `installed`, `pulled`, `removed`: the operation that produced the record. Every failure record is `pulled` |
| `sh.ocx.package.outcome` | string | always | OCX | separate failed operations from successful ones | frozen set `success`, `failure` |
| `error.type` | string | when `outcome` is `failure` | OTel Stable | name why a package failed | the `error.detail` slug of the error that failed the setup, `_OTHER` when none classified it |
| `sh.ocx.package.role` | string | always | execution records | separate requested packages from dependencies | frozen set `root`, `dependency`, `companion`. The strongest role wins per digest, and `removed` is always `root` |
| `sh.ocx.package.store_hit` | bool | success of `installed`, `pulled` | OCX | tell downloads from store reuse | true when the package was already in the store |
| `sh.ocx.package.download.size` | int, bytes | success when `store_hit` is false | OCX | measure transferred bytes | layer bytes this package fetched, 0 when none |
| `sh.ocx.package.resolve.duration` | double, seconds | success of `installed`, `pulled` | OCX | measure the resolve phase | time spent resolving the package |
| `sh.ocx.package.download.duration` | double, seconds | success when this package fetched at least one layer | OCX | measure the download phase | layer phase wall time: fetch, decompress and unpack as one stream |
| `sh.ocx.package.extract.duration` | double, seconds | success when `store_hit` is false | OCX | measure the extract phase | assembly into the store |

A `companion` is a [patch companion][patches-how] the command pulled alongside a package. A companion that is also a root or a dependency reports that role instead.

## Package identity {#package-identity}

`artifact.purl` has the form `pkg:oci/pipx@sha256:f9e5166e5429e3b5f41b1f7f19a349dcca2cd7e8529fafd61b8040db49873458?arch=amd64&repository_url=ocx.sh%2Fpypa%2Fpipx`. The version is the resolved digest.

A `tag` appears when one was resolved, the root entry's else the smallest, and `arch` appears only when a specific platform is known.

The registry host and the repository path, private ones included, are sent in plain text in `artifact.purl` and `sh.ocx.package.repository_url`. Grouping on `sh.ocx.package.repository_url` counts one package across releases, and grouping on `artifact.purl` gives one row per release digest.

## Failure records {#failure-records}

A failure record is written once the registry has confirmed the package, at the three steps after resolve: signature verification, setup and the verified marker. It names the resolved digest, the role the package held, `pulled`, `failure` and `error.type`, with a purl that has no `arch` qualifier and no store, size or duration keys.

A failure before resolve writes no package record, because the registry never confirmed the name. Not found, authentication refused, a bad identifier and offline are such failures, and the command record still carries its `error.type`.

A package that fails because its dependency failed gives two records: the dependency's own with role `dependency`, and its own with the slug of its chain. A request is a `root` record whose action is not `removed`, and the dependency's record names the root cause.

A failed package that the command requested reports role `root`, also when a dependency path reached it first.

Failures of the candidate link, of uninstall and of the lock, lazy and composer paths write no package record. Command failures sit on `sh.ocx.command` records and package failures on `sh.ocx.package` records, and the two counts overlap.

## Counting {#counting}

A record counts a package operation, never an install or a user.

One record is written per distinct package digest, and a removal and a failure are each their own record.

A package already in the store keeps the action of the operation that touched it, with `store_hit` true. That action is `installed` when an install linked it as a candidate and `pulled` otherwise.

An install for a platform the host cannot run writes no candidate link, so it stays `pulled`.

`ocx exec` itself sends nothing, and neither does a package it auto-installs, so usage is understated. An `ocx` that the executed command launches sends its own record unless `--clean` withheld the switch.

The `app.installation.id` counts installations, which are distinct ids of an opted-in cohort. One host with several `OCX_HOME` directories counts several times.

A CI source is identified by provider, repository when the operator supplies `vcs.repository.url.full`, and run id, because a run id is unique only within one repository. The attempt keys tell a re-run from its first attempt.

## Value sets {#value-sets}

A frozen set changes only with a schema version bump. An open set can gain values at any release, so a consumer tolerates an unknown one.

| Key | Set | Values |
|---|---|---|
| `sh.ocx.package.action` | frozen | `installed`, `pulled`, `removed` |
| `sh.ocx.package.outcome` | frozen | `success`, `failure` |
| `sh.ocx.package.role` | frozen | `root`, `dependency`, `companion` |
| `sh.ocx.ci.provider` | open | `github`, `gitlab`, `buildkite`, `circleci`, `azure`, `jenkins`, `other` |
| `sh.ocx.command.name` | open | the leaf path of a command that sends |
| `error.type` | open | an `error.detail` slug, or `_OTHER` |

## Execution record keys {#execution-record-keys}

Each row names a telemetry key and the [execution record][execution-records-reference] key it joins to. A usage record and an execution record share no id of their own, so the join goes through the process links and the package digest.

| Telemetry key | Execution record key | Join use |
|---|---|---|
| `process.pid` | `process.pid` | equal when the recorded tool is itself `ocx`. An `ocx` that the tool starts further down has its own pid, so that join goes through the parent links |
| `process.parent_pid` | `process.parent.pid` | join a record to the execution record of its parent process |
| `host.arch` | `process.arch` | same vocabulary |
| `host.name` | `host.name` | group both by host |
| `os.type` | `os.type` | group both by operating system |
| `service.version` | `ocx.version` | group both by release |
| `artifact.purl` | `packages[].uri` and, for a root, `executable["sh.ocx.package"]` | same renderer. Join on the purl version `sha256:<hex>`, which equals `packages[].digest.sha256` |
| `sh.ocx.package.repository_url` | the percent-decoded `repository_url` qualifier of `packages[].uri` | join by package name |
| `sh.ocx.package.role` | `packages[].annotations["sh.ocx.role"]` | compare roles |

`service.instance.id`, `app.installation.id`, `sh.ocx.schema.version`, the `sh.ocx.ci.*` and `cicd.*` keys, the action, the outcome and `error.type` have no counterpart. A failure record joins only through the digest.

## Metric dimensions {#metric-dimensions}

Only a bounded key is a metric dimension, and a `process.exit.code` value that is not OCX's own is bucketed as `other`.

| Allowed dimensions |
|---|
| `service.version`, `os.type`, `host.arch`, `sh.ocx.interactive`, `sh.ocx.ci.provider` |
| `sh.ocx.command.name`, `process.exit.code` |
| `sh.ocx.package.action`, `sh.ocx.package.outcome`, `sh.ocx.package.role`, `sh.ocx.package.store_hit` |

`service.instance.id`, `app.installation.id`, `host.name`, every `cicd.*` key and the attempt keys are unbounded, so none is a metric dimension. The purl, `sh.ocx.package.repository_url` and `error.type` stay on the records, and `error.type` is bucketed before it becomes a dimension.

## Sample payload {#sample}

`OCX_TELEMETRY=log` prints this shape as one JSON line on stderr, without the timestamp and the schema URLs. A collector's [file exporter][otel-collector] writes the same records as OTLP JSON.

```json title="telemetry payload"
{
  "records": [
    {
      "attributes": {
        "error.type": "manifest_not_found",
        "process.exit.code": 79,
        "sh.ocx.command.duration": 3.5,
        "sh.ocx.command.name": "package install"
      },
      "event_name": "sh.ocx.command",
      "severity": "INFO"
    },
    {
      "attributes": {
        "artifact.purl": "pkg:oci/uv@sha256:3f7a2b9c5d1e8f04a6b3c7d2e9f1a5b8c4d6e0f2a3b7c9d1e5f8a0b2c4d6e8f0?arch=amd64&repository_url=ocx.sh%2Fastral-sh%2Fuv",
        "sh.ocx.package.action": "installed",
        "sh.ocx.package.download.duration": 1.5,
        "sh.ocx.package.download.size": 1048576,
        "sh.ocx.package.extract.duration": 0.5,
        "sh.ocx.package.outcome": "success",
        "sh.ocx.package.repository_url": "ocx.sh/astral-sh/uv",
        "sh.ocx.package.resolve.duration": 0.25,
        "sh.ocx.package.role": "root",
        "sh.ocx.package.store_hit": false
      },
      "event_name": "sh.ocx.package",
      "severity": "INFO"
    },
    {
      "attributes": {
        "artifact.purl": "pkg:oci/ripgrep@sha256:33165223a0a3c347557831c78e3780cafe5f22ef61a0dbf2a53ef9a3756eb1c9?arch=amd64&repository_url=ocx.sh%2Fripgrep%2Fripgrep",
        "sh.ocx.package.action": "pulled",
        "sh.ocx.package.outcome": "success",
        "sh.ocx.package.repository_url": "ocx.sh/ripgrep/ripgrep",
        "sh.ocx.package.resolve.duration": 0.125,
        "sh.ocx.package.role": "dependency",
        "sh.ocx.package.store_hit": true
      },
      "event_name": "sh.ocx.package",
      "severity": "INFO"
    },
    {
      "attributes": {
        "artifact.purl": "pkg:oci/jq@sha256:c84d384f2a25cca2a8fde5eb61b0f81f728e5f778a232211b176ea80143877bc?repository_url=ocx.sh%2Fjqlang%2Fjq",
        "error.type": "manifest_not_found",
        "sh.ocx.package.action": "pulled",
        "sh.ocx.package.outcome": "failure",
        "sh.ocx.package.repository_url": "ocx.sh/jqlang/jq",
        "sh.ocx.package.role": "dependency"
      },
      "event_name": "sh.ocx.package",
      "severity": "INFO"
    }
  ],
  "resource": {
    "cicd.pipeline.run.id": "11",
    "cicd.pipeline.task.name": "build",
    "host.arch": "amd64",
    "host.name": "ci-host",
    "os.type": "linux",
    "process.parent_pid": 4241,
    "process.pid": 4242,
    "service.instance.id": "6f1b6e0a-3c1d-4e5f-8a9b-0c1d2e3f4a5b",
    "service.name": "ocx",
    "service.version": "0.0.0-test",
    "sh.ocx.ci.provider": "github",
    "sh.ocx.interactive": false,
    "sh.ocx.schema.version": 1
  },
  "scope": {
    "name": "ocx",
    "version": "0.0.0-test"
  }
}
```

The sample is synthetic, so its digests are made up. A real purl carries the resolved digest and, when one was resolved, the tag, as in [Package identity](#package-identity).

## Never collected {#never-collected}

OCX adds no argv, working directory, file path, registry credential, user name or id to a record or a resource. The only environment-derived values it adds are the CI identifiers in the [fields table](#fields-resource), and it adds no `telemetry.sdk.*` attribute or trace and span id.

Values an operator sets in `OTEL_RESOURCE_ATTRIBUTES`, `OTEL_SERVICE_NAME` or `[telemetry].resource_attributes` are sent as given. Three kinds of value travel in plain text.

| Value sent in plain text | Where | Why |
|---|---|---|
| The host name | `host.name` on the resource | group runs by host |
| The registry host and the repository path, private ones included | `artifact.purl` and `sh.ocx.package.repository_url`, on a failure record too | identify the package. On a failure it is the path the registry confirmed, never text typed on the command line |
| Operator resource attributes, including values another tool set | the resource | sent as given, with no filter |

<!-- external -->
[otel-collector]: https://opentelemetry.io/docs/collector/

<!-- commands -->
[cmd-reference]: ./command-line/commands.md
[exit-codes]: ./exit-codes.md

<!-- internal -->
[telemetry-settings]: ./telemetry-settings.md
[guide-telemetry]: ../guides/telemetry.mdx
[installation-id]: ./telemetry-settings.md#installation-id
[error-document]: ./machine-interface.md#machine-interface-error-document
[execution-records-reference]: ./execution-records.md
[patches-how]: ../explanation/patches.mdx#patches-how
[privacy-telemetry]: ../explanation/telemetry-privacy.mdx
[guide-ci-join-github]: ../guides/telemetry-ci-join.mdx#join-github
