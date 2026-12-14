---
title: "Telemetry settings"
description: "The inputs that arm OCX usage telemetry, choose its destination and stop it, and every case where no record is sent."
---
<!-- doc_type: reference -->

The inputs that arm an OCX command, choose where its record goes and stop it. The records themselves are in [Usage telemetry][telemetry-fields], and the switch-on steps are in [Send usage telemetry][guide-telemetry].

## Arming {#arming}

The first matching row decides. Rows 2 to 7 beat every config file, and rows 8 and 9 beat an on switch.

| # | Condition | Result |
|---|---|---|
| 1 | The command is in the [never-send set](#never-send), is a plugin, or runs in a test harness that calls `ocx` in-process, which no shipped command does | never, nothing is read |
| 2 | [`DO_NOT_TRACK`][env-do-not-track] is set to a value that is not empty after trimming and not a false spelling | off. One warning names the variable when the value is not a boolean and the run asked for export |
| 3 | `OTEL_SDK_DISABLED` truthy | off. A value that is not a boolean is ignored |
| 4 | `OTEL_LOGS_EXPORTER` is `none`, any case | off |
| 5 | `--offline` or [`OCX_OFFLINE`][env-ocx-offline] | off |
| 6 | [`OCX_TELEMETRY`][env-ocx-telemetry] falsy | off |
| 7 | `OCX_TELEMETRY` unrecognized, or not UTF-8 | exit 78 naming the variable, no value echoed and no request sent |
| 8 | The merged `[telemetry]` section is unusable | off. One warning names the origin and the key when the run asked for export or the `enabled` value cannot be read, else the run is silent |
| 9 | The merged section is system-locked with `enabled = false` | off, `OCX_TELEMETRY=log` included |
| 10 | `OCX_TELEMETRY=log` | armed as a preview: the payload prints on stderr, no destination is read, no socket opens and no installation id is written |
| 11 | `OCX_TELEMETRY` truthy | armed |
| 12 | `OCX_TELEMETRY` unset or empty and merged `enabled = true` | armed |
| 13 | otherwise | off |

Truthy is `1`, `y`, `yes`, `on` or `true`, and falsy is `0`, `n`, `no`, `off` or `false`, both ASCII case-insensitive. `log` is also case-insensitive, and neither it nor a boolean spelling is trimmed.

`DO_NOT_TRACK` is trimmed first, and a non-boolean value is read as an opt-out. A run asks for export when `OCX_TELEMETRY` is truthy or `log`, or when it is unset or empty and the merged section has `enabled = true`.

An `enabled` value that cannot be read also counts as a request, for row 8.

A `log` preview turned off by rows 2 to 5 or row 9 prints one warning that names the source and no payload. An unrecognized `DO_NOT_TRACK` keeps its own single warning there.

An empty `OCX_TELEMETRY` defers to the config files. A managed payload or an `OCX_CONFIG` file can arm over a user-tier `enabled = false`, because the higher tier wins field by field.

## Installation id {#installation-id}

The installation id is the `app.installation.id` resource key. It is created on an armed run that has a collector destination and no CI provider detected, and never under `OCX_TELEMETRY=log`.

| Item | Value |
|---|---|
| Path | `$OCX_HOME/state/telemetry/installation-id` |
| Content | a lowercase hyphenated UUID v4 |
| Creation | no-clobber, so two first runs agree on one value |
| Unreadable file | a symlink, a file that is not regular, one over 128 bytes or one that is not a lowercase hyphenated v4 UUID, one trailing newline allowed, is left untouched and the key is omitted |
| Reset | delete the file. An opt-out does not delete it |
| In CI | OCX reads, creates and sends no id. An id the operator sets is sent as given |

## Destination {#destination}

An armed run picks one destination, and endpoint, headers, timeout and protocol never mix between rows. The default timeout is 500 ms and the only protocol is `http/protobuf`.

| # | Condition | Endpoint | Headers sent |
|---|---|---|---|
| D1 | merged `[telemetry].endpoint` set | the endpoint path plus `/v1/logs` | merged `[telemetry].headers`, then `OCX_TELEMETRY_HEADERS` per name, except a name a system-locked section set |
| D2 | else `OTEL_EXPORTER_OTLP_LOGS_ENDPOINT` set | used as given | `OTEL_EXPORTER_OTLP_LOGS_HEADERS` |
| D3 | else `OTEL_EXPORTER_OTLP_ENDPOINT` set | the endpoint path plus `/v1/logs` | `OTEL_EXPORTER_OTLP_LOGS_HEADERS` if set, else `OTEL_EXPORTER_OTLP_HEADERS` |
| D4 | else | none: nothing sent and no installation id written | none |

| Setting | Rule |
|---|---|
| Endpoint | `http` or `https`, a host, no user information and no link-local literal. Otherwise one warning names the source and nothing is sent |
| Timeout | whole milliseconds from 1 to 10000, default 500. An out-of-range `OTEL_EXPORTER_OTLP_*` timeout falls back to 500 with one warning, and a bad `[telemetry].timeout` makes the section unusable |
| Protocol | `http/protobuf`. Any other value turns export off for the run with one warning naming the variable, and in `[telemetry]` it makes the section unusable |
| Refused header names | `host`, `content-length`, `content-type`, `content-encoding`, `user-agent`, `transfer-encoding`, `connection`, `keep-alive`, `proxy-connection`, `te`, `trailer` and `upgrade`. In `OCX_TELEMETRY_HEADERS` and the `OTEL_EXPORTER_OTLP_*` headers variables, a refused name is reported as a header OCX sets itself, never as a malformed one. One refused name in `[telemetry].headers` makes the whole section invalid, with the same `invalid headers value` warning as a malformed pair |
| Link-local | a link-local address is never dialled. An endpoint written as one is unusable, and a name's link-local answers are dropped, so the export is blocked only when every answer is refused. The cloud metadata addresses `fd00:ec2::254` and `100.100.100.200` are refused the same way |
| Proxy | behind an HTTP proxy the proxy resolves the endpoint name, so only a literal address is refused, never a resolved one |
| Redirect | not followed |
| Non-2xx answer | the record is dropped, with one attempt and no retry |

D1 reads no `OTEL_EXPORTER_OTLP_*` variable, while D2 and D3 take timeout and protocol from them. The `[telemetry]` keys `timeout` and `protocol` apply only under D1.

Under D2 and D3 neither `[telemetry].headers` nor `OCX_TELEMETRY_HEADERS` is sent, and one warning names both when either is set.

`OTEL_EXPORTER_OTLP_HEADERS` is read only under D3 with no `OTEL_EXPORTER_OTLP_LOGS_HEADERS` set. Under D2, and under D3 with the logs variable set, it is ignored and one warning names `OTEL_EXPORTER_OTLP_LOGS_HEADERS` as the place to move the headers.

Under D1 and D4 `OTEL_EXPORTER_OTLP_HEADERS` is ignored without a warning.

Headers on an `http://` endpoint warn once unless the host is spelled as loopback and the connection stays on this host. A warning names the input family and never a value.

See the [`[telemetry]` section][config-telemetry] for the config keys.

## Resource precedence {#resource-precedence}

Per key, a later row replaces an earlier one, so an operator value overrides a detected one. `service.instance.id` and `sh.ocx.schema.version` are written last and no row overrides them.

| # | Source |
|---|---|
| R1 | the derived keys in [Resource][telemetry-fields-resource] |
| R2 | `OTEL_RESOURCE_ATTRIBUTES`, `k=v` pairs, percent-decoded, malformed pairs skipped |
| R3 | `OTEL_SERVICE_NAME`, when non-empty, as `service.name` |
| R4 | merged `[telemetry].resource_attributes` |
| R5 | merged `[telemetry].service_name`, as `service.name` |

An operator value for a typed key is coerced to the key's type, and it is skipped when it does not parse. Every other operator value is sent as given, an operator-set `app.installation.id` included.

## Variables {#variables}

Each variable is declared in the [environment reference][environment-reference], and the [`[telemetry]`][config-telemetry] section carries the same inputs. None of the `OTEL_EXPORTER_OTLP_*` variables arms export on its own.

### Honoured {#variables-honoured}

| Variable | Role |
|---|---|
| [`OCX_TELEMETRY`][env-ocx-telemetry] | The switch. Arms on a truthy value, previews on `log`, disables on a falsy one, exits 78 on an unrecognized one |
| [`OCX_TELEMETRY_HEADERS`][env-ocx-telemetry-headers] | `name=value` pairs for the OCX destination. A secret, inherited by child processes and never written to execution state |
| [`OTEL_EXPORTER_OTLP_ENDPOINT`][env-otlp-endpoint], [`OTEL_EXPORTER_OTLP_LOGS_ENDPOINT`][env-otlp-logs-endpoint] | The destination when no `[telemetry].endpoint` is set |
| [`OTEL_EXPORTER_OTLP_HEADERS`][env-otlp-headers], [`OTEL_EXPORTER_OTLP_LOGS_HEADERS`][env-otlp-logs-headers] | Headers for those destinations |
| [`OTEL_EXPORTER_OTLP_TIMEOUT`][env-otlp-timeout], [`OTEL_EXPORTER_OTLP_LOGS_TIMEOUT`][env-otlp-logs-timeout] | Timeout in whole milliseconds from 1 to 10000. Any other value falls back to 500 ms with one warning on an armed run |
| [`OTEL_EXPORTER_OTLP_PROTOCOL`][env-otlp-protocol], [`OTEL_EXPORTER_OTLP_LOGS_PROTOCOL`][env-otlp-logs-protocol] | Only `http/protobuf` is accepted. Any other value turns export off for the run with one warning naming the variable |
| `OTEL_SERVICE_NAME`, `OTEL_RESOURCE_ATTRIBUTES` | Resource overrides, see [Resource precedence](#resource-precedence) |
| `GITHUB_ACTIONS`, `GITHUB_RUN_ID`, `GITHUB_JOB`, `GITHUB_RUN_ATTEMPT`, `GITLAB_CI`, `CI_PIPELINE_ID`, `CI_JOB_ID`, `CI_JOB_NAME`, `CI_JOB_RETRY_COUNT`, `BUILDKITE`, `CIRCLECI`, `TF_BUILD`, `JENKINS_URL`, `BUILD_ID`, `CI` | Read to fill the CI keys in [Resource][telemetry-fields-resource], as of 2026-12. Only the detected provider's variables are read |

The export runs after the command returns, under one deadline, the timeout. A `log` preview has no destination, so its deadline is the fixed 500 ms default.

The resource probe, the installation id and the proxy host lookup run inside it. Whatever stalls, the export adds at most the timeout to a command.

### Opt-out {#variables-opt-out}

| Variable | Effect |
|---|---|
| [`DO_NOT_TRACK`][env-do-not-track] | The cross-tool opt-out convention. Off unless unset, empty after trimming or a false spelling |
| `OTEL_SDK_DISABLED` | Off when truthy. An unrecognized value is ignored: silent on a run that does not export, one warning on a run that does |
| `OTEL_LOGS_EXPORTER` | Off when `none`. Any other value is ignored with a debug line |
| [`OCX_OFFLINE`][env-ocx-offline] and `--offline` | Off |
| `OCX_TELEMETRY` | Off when falsy; an unrecognized value exits 78 |

### Unsupported {#variables-unsupported}

OCX never compresses the request, and TLS client authentication is not available.

| Variable | Treatment |
|---|---|
| `OTEL_EXPORTER_OTLP_CERTIFICATE`, `OTEL_EXPORTER_OTLP_LOGS_CERTIFICATE` | Not honoured. Extra trust roots come from [`OCX_EXTRA_CA_CERTS`][env-ocx-extra-ca-certs] |
| `OTEL_EXPORTER_OTLP_CLIENT_KEY`, `OTEL_EXPORTER_OTLP_CLIENT_CERTIFICATE` and the `_LOGS_` forms | Not honoured |
| `OTEL_EXPORTER_OTLP_COMPRESSION`, `OTEL_EXPORTER_OTLP_LOGS_COMPRESSION` | Not honoured, the request is never compressed |
| `OTEL_CONFIG_FILE` | Not read. OCX reads only the variables under Honoured and the `[telemetry]` section |
| `OTEL_EXPORTER_OTLP_INSECURE` | Not honoured. Plaintext follows the endpoint scheme, with a warning when headers go over `http://` |

## Commands that send nothing {#never-send}

These commands never read the telemetry variables, never touch `state/telemetry/` and never open a connection.

| Commands | Reason |
|---|---|
| `exec`, `package exec`, `launcher exec`, `launcher shim` | A launch is covered by [execution records][execution-records-reference], an auto-install included |
| `shell`, `shell state`, `direnv export` | Interactive or per-prompt |
| `self activate`, `shell completion`, `version` | Shell startup and static paths |
| `env --shell`, `package env --shell` | A login shell runs them at every start |
| `status`, `config test` | Their contracts promise no network |
| `package test --keep`, `package test --output` | They replace the process with the tested command, so no record can follow, even when they fail before that step. With `--script` they send |

Help, usage errors and `ocx-<name>` plugins send nothing either. Every other command sends, `direnv init` and a bare `package test` included.

## When no record is sent {#no-record}

An armed run sends one attempt with no retry, and the export runs only after the command returns. Severity is INFO on every record.

| Case | Result | Use instead |
|---|---|---|
| A never-send command | nothing is read or sent | execution records for a launch |
| An opt-out source | no connection, no installation id. A `log` preview prints one warning naming the source | `OCX_TELEMETRY=log` shows what would be sent once the opt-out is lifted |
| No destination | nothing is built or sent and no id is written | `OCX_TELEMETRY=log` needs no destination |
| SIGINT or SIGTERM before the export | no record, because there is no flush on a signal | rerun the command |
| A command panic | no record, because there is no flush on a panic | rerun the command |
| The export runs over the timeout | the attempt is abandoned at the deadline and the record is lost | raise `timeout`, up to 10000 ms |
| A non-2xx answer | the record is dropped | read the collector log |
| A redirect | not followed, the record is dropped | name the final URL as the endpoint |
| A failure before resolve | the command record is sent, and no package record is | the command record's `error.type` |
| A `log` preview over 500 ms | nothing is printed and no warning | none, the preview has a fixed deadline |

`--log-level debug` prints a `telemetry:` line that says `off (<reason>)` or `armed by <source>`, the destination without its query string and the header names, and one line for a failed export.

With a collector destination it also prints the payload as one `telemetry payload` JSON line, installation id included. The wording of debug lines can change between releases, so they are for reading and not for scripts.

See [Telemetry problems][troubleshooting-telemetry] to find the cause of a missing record.

<!-- environment -->
[environment-reference]: ./environment.md
[env-do-not-track]: ./environment.md#external-do-not-track
[env-ocx-telemetry]: ./environment.md#ocx-telemetry
[env-ocx-telemetry-headers]: ./environment.md#ocx-telemetry-headers
[env-ocx-offline]: ./environment.md#ocx-offline
[env-ocx-extra-ca-certs]: ./environment.md#ocx-extra-ca-certs
[env-otlp-endpoint]: ./environment.md#external-otel-exporter-otlp-endpoint
[env-otlp-logs-endpoint]: ./environment.md#external-otel-exporter-otlp-logs-endpoint
[env-otlp-headers]: ./environment.md#external-otel-exporter-otlp-headers
[env-otlp-logs-headers]: ./environment.md#external-otel-exporter-otlp-logs-headers
[env-otlp-timeout]: ./environment.md#external-otel-exporter-otlp-timeout
[env-otlp-logs-timeout]: ./environment.md#external-otel-exporter-otlp-logs-timeout
[env-otlp-protocol]: ./environment.md#external-otel-exporter-otlp-protocol
[env-otlp-logs-protocol]: ./environment.md#external-otel-exporter-otlp-logs-protocol

<!-- configuration -->
[config-telemetry]: ./configuration.md#keys-telemetry

<!-- internal -->
[telemetry-fields]: ./telemetry.md#fields
[telemetry-fields-resource]: ./telemetry.md#fields-resource
[guide-telemetry]: ../guides/telemetry.mdx
[execution-records-reference]: ./execution-records.md
[troubleshooting-telemetry]: ../troubleshooting/telemetry.mdx
