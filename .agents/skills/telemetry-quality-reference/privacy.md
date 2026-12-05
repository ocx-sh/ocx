---
title: Identifiers, Payload and Privacy for Usage Telemetry
summary: The TEL-PRIV rows, owning the installation id, the salted hash, the exported attribute allow-list, first-hop redaction, the never-collected list, destination, credential and sender rules, the canary harness, ambient request headers, the command-name allow-list, crash consent, sampling by invocation id, CI, IP handling and the word anonymous, browser and shared ids, local trace files and property scans
---

# Identifiers, Payload and Privacy for Usage Telemetry

Owns what an exported usage record may contain and how the one stable identifier is made, stored and reset. Whether the tool may send at all, and the off ladder, is `consent.md`. Crash build settings, the telemetry page and deletion by id are `crash-and-governance.md`. The `service.instance.id` attribute and the attribute-constants module are `vocabulary.md`.

Contents: [Dates and Versions](#dates-and-versions) · [Legal Frame](#legal-frame) · [Source Lists](#source-lists) · [Identity Rows](#identity-rows) · [Payload Rows](#payload-rows) · [Crash Consent, Sampling, CI and IP Rows](#crash-consent-sampling-ci-and-ip-rows) · [Calibration Instances](#calibration-instances) · [Ask the Owner](#ask-the-owner) · [What Agents Get Wrong Here](#what-agents-get-wrong-here)

Terms: the **invocation id** is the per-process `service.instance.id`. The **installation id** is the stable per-device value. A **run id** is a CI run and never means the per-process value.

## Dates and Versions

Read 2026-12-04.

| Fact | Source and source date | Rows | Re-check |
|---|---|---|---|
| Collector `redaction` processor: alpha for logs and metrics, beta for traces, fails closed for attributes (contrib 0.166.0) | [README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/redactionprocessor/README.md), 2026-12-04 | 08 | each contrib minor |
| Semantic-convention stability of the privacy-relevant keys: `process.*` RC, `host.*` Development; `command_args` "SHOULD NOT be collected by default" | [process registry](https://opentelemetry.io/docs/specs/semconv/registry/attributes/process/), 2026-12-04 | 09 | each semconv minor |
| Unsalted hashes of small domains "are reversible in practice" | [OTel handling sensitive data](https://opentelemetry.io/docs/security/handling-sensitive-data/), 2026-12-04 | 06 | 12 months |
| Python's process resource detector adds `process.owner` and `process.executable.path` | opentelemetry-sdk Python process resource detector output, read 2026-12 | 10 | each SDK minor |
| Measured: a blocklist redactor leaked 7 of 7 planted canaries, an allow-list 0 of 5 | measured with `checks/canary_payload.py` fixtures, 2026-12-04 | 07 | when the redactor changes |
| gh samples on a hash of the invocation id and records the rate | [telemetry.go](https://github.com/cli/cli/blob/trunk/internal/telemetry/telemetry.go) L161-166, 2026-12 | 13 | 12 months |
| Go answers adoption questions with counters and no id of any kind | [design post](https://research.swtch.com/telemetry-design) | 01 | 12 months |
| gh does not report aliases or third-party extensions, because the name can be an organisation or project name | [alias.go](https://github.com/cli/cli/blob/trunk/pkg/cmd/root/alias.go) and its extension tests, read 2026-12 | 19 | 12 months |
| Nx sets `NX_ANALYTICS_SESSION_ID` in its own process environment | [service.rs](https://github.com/nrwl/nx/blob/master/packages/nx/src/native/telemetry/service.rs) L216, read 2026-12 | 17 | 12 months |
| huggingface_hub adds `torch/` and `agent/` tokens to the User-Agent when its telemetry switch is on, and gates only the upload otherwise | [_headers.py](https://github.com/huggingface/huggingface_hub/blob/main/src/huggingface_hub/utils/_headers.py) L157-190, read 2026-12 | USE-15 | 12 months |

## Legal Frame

Engineering guidance, not legal advice. As of 2026-12-04.

| Instrument | Text relied on | Consequence | Rows |
|---|---|---|---|
| GDPR Recital 30 | "Natural persons may be associated with online identifiers provided by their devices, applications, tools and protocols" | An id seen with a source IP is personal data for whoever runs the collector | 05, 15, 16 |
| Breyer, C-582/14 (2016-10-19) | a dynamic IP is personal data for a provider with "legal means which enable it to identify the data subject" | The collector operator holds id plus IP | 15, 16 |
| EDPS v SRB, C-413/23 P (2025-09-04) | UNVERIFIED (2026-12-04): the judgment text returned an empty body twice, so paragraph numbers are not confirmed. Commentary reads it as holding that pseudonymised data is not automatically personal data for every recipient | At most it says an id held by a recipient with no IP or other linkable data may not be personal data for that recipient. It is never cited as support for a MUST | 16 |
| GDPR Art. 17(1)(b) | erasure on withdrawal of consent | Opt-out deletes the id (TEL-PRIV-05) | 05 |

## Source Lists

Run the canary first: a pathspec that lists nothing prints nothing. Define the two lists once per shell; every block below calls them. `tel_src` is the telemetry code list: a path whose name contains `telemetry`, `otel` (left-bounded, never `hotel`), `otlp`, `analytics`, `metrics` or `segment`, matched case-insensitively (`:(icase,glob)`), so `Telemetry.cs` and `segment_analytics.rs` are found. `code_src` is the whole-tree code list. Both drop docs, `vendor` and `node_modules`, generated and `gen/` files, `*.proto` and `proto/`, `*.d.ts`, `*.toml`, and tests by name or by directory (`*test*`, `*test*/**`, `*.spec.*`). Extra pathspecs go after the call. A firing canary on a tool known to have telemetry means widen the path set. Never read it as a pass. Identity code can live outside these names (an update notifier, a `pkg/notification` module), so when the canary fires on a tool that has telemetry, run the `code_src` patterns over the whole tree.

```sh
tel_src() { git ls-files -z --cached --others --exclude-standard -- ':(icase,glob)**/*telemetry*' ':(icase,glob)**/*telemetry*/**' ':(icase,glob)**/otel*' ':(icase,glob)**/otel*/**' ':(icase,glob)**/*otlp*' ':(icase,glob)**/*otlp*/**' ':(icase,glob)**/*analytics*' ':(icase,glob)**/*analytics*/**' ':(icase,glob)**/*metrics*' ':(icase,glob)**/*metrics*/**' ':(icase,glob)**/*segment*' ':(icase,glob)**/*segment*/**' ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/node_modules/**' ':(exclude,glob)**/go.sum' ':(exclude,glob)**/go.mod' ':(exclude,glob)**/*.lock' ':(exclude,icase,glob)**/*test*' ':(exclude,icase,glob)**/*test*/**' ':(exclude,glob)**/*.spec.*' ':(exclude,glob)**/*.proto' ':(exclude,glob)**/*.toml' ':(exclude,glob)**/gen/**' ':(exclude,glob)**/*.d.ts' ':(exclude,glob)**/proto/**' "$@"; }
code_src() { git ls-files -z --cached --others --exclude-standard -- ':(glob)**/*.rs' ':(glob)**/*.go' ':(glob)**/*.py' ':(glob)**/*.ts' ':(glob)**/*.tsx' ':(glob)**/*.js' ':(glob)**/*.cs' ':(glob)**/*.vue' ':(exclude,glob)**/*.md' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/node_modules/**' ':(exclude,glob)**/go.sum' ':(exclude,glob)**/go.mod' ':(exclude,glob)**/*.lock' ':(exclude,icase,glob)**/*test*' ':(exclude,icase,glob)**/*test*/**' ':(exclude,glob)**/*.spec.*' ':(exclude,glob)**/*.proto' ':(exclude,glob)**/*.toml' ':(exclude,glob)**/gen/**' ':(exclude,glob)**/*.d.ts' ':(exclude,glob)**/proto/**' "$@"; }
# canary: the telemetry code list must not be empty
tel_src | tr '\0' '\n' | awk 'END { if (NR == 0) print "canary: nothing listed" }'
```

## Identity Rows

```sh
# TEL-PRIV-02: prints nothing. Telemetry paths first, then the hardware patterns over the whole tree
HW='HardwareAddr|net[.]Interfaces[(]|getmac|get_mac_address|uuid[.]getnode|machine-id'
tel_src | xargs -0 -r grep -H -n -s -I -E -e 'machine[-_]?id' -e 'MachineId' -e 'getmac' -e 'GetMACAddress' -e 'uuid[.]getnode' -e 'ProtectedID' -e 'node-machine-id' -e 'mac_hash' -e 'user_mac' -e 'mac_address' -e 'DeviceId' --
code_src | xargs -0 -r grep -H -n -s -I -E -e "$HW" --
# TEL-PRIV-02 control: prints the id module
tel_src | xargs -0 -r grep -l -I -i -s -e uuid --
# TEL-PRIV-03 anchor: prints each id module that lacks a no-clobber creation call (empty control: no id, nothing to check)
tel_src | xargs -0 -r grep -l --null -I -i -s -e uuid -- | xargs -0 -r grep -L -s -E -e 'create_new' -e 'O_EXCL' -e 'noclobber' -e 'RENAME_NOREPLACE' -e 'os[.]Link' --
# TEL-PRIV-03 cache check: prints nothing (a hit in an id module is read)
tel_src ':(exclude,glob)**/*_spec.rb' | xargs -0 -r grep -H -n -s -I -E -e 'TryDeriveFromCache' -e 'cache_dir' -e 'XDG_CACHE_HOME' --
# TEL-PRIV-04: prints nothing ([|][|] is a literal "||"; comment lines are dropped). First id lines with a placeholder, then `return ""` in a hardware-id module
tel_src | xargs -0 -r grep -H -n -s -I -i -E -e '(device|installation|instance|user|machine)[_-]?id|uuid' -- | grep -E '"(<unknown>|unknown|null)"' | grep -v -E ':[0-9]+:[[:space:]]*(//|#|[*])'
code_src | xargs -0 -r grep -l --null -s -I -E -e "$HW" -- | xargs -0 -r grep -H -n -s -I -E -e 'return ""[[:space:]]*;?$' -- | grep -v -E ':[0-9]+:[[:space:]]*(//|#|[*])'
# TEL-PRIV-05: PAGE is the telemetry page; its reset or delete lines must name the id path
test -f "${PAGE:?set PAGE to the page path}" || echo 'missing: page file'
grep -n -i -E -e 'reset' -e 'delete' "$PAGE"
# TEL-PRIV-06: each hash call must take the stored salt; read each hit
tel_src ':(exclude,glob)**/*.yml' ':(exclude,glob)**/*.yaml' ':(exclude,glob)**/Dockerfile*' ':(exclude,glob)**/requirements*.txt' ':(exclude,glob)**/*.json' ':(exclude,glob)**/*.mdx' ':(exclude,glob)**/*.svg' \
  | xargs -0 -r grep -H -n -s -I -i -E -e 'sha-?(1|256|512)' -e 'md5' -e 'blake' -e 'createHash' -e 'base64' -e 'b64encode' -e 'btoa' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PRIV-01 | Send no identifier unless a written question (installs, retention) needs one. Prefer aggregate counters, which need none. | Go answers adoption questions with counters and no id of any kind. Argued, not measured, for small tools. | Manual: the payload schema has no `*.installation.id`, or the id links to the recorded question. | CONSIDER |
| TEL-PRIV-02 | Make the only stable id a random 128-bit value from the OS CSPRNG (UUID v4). Never derive it from hardware, machine id, user, repository or path. | Argued from reset and linkability, not from a regulator text: a derived id survives deletion of the id file, so opt-out (TEL-PRIV-05) cannot reset it, and the same source gives the same value in other products. Exemplars differ (Go sends no id, dotnet and vcpkg hash a MAC address, and VS Code extension telemetry inherits `common.vscodemachineid` from the host). Kept MUST as a program decision. | See block TEL-PRIV-02: prints nothing in the telemetry paths and, for the hardware patterns, over the whole tree; its control prints the id module. | MUST |
| TEL-PRIV-03 | Create the id file only on an armed run that has a destination. Create it no-clobber (temp file then link or rename-noreplace, or `O_EXCL` or `create_new`). Keep it in the platform state directory or under the tool's own home directory, never a cache directory. | Consent precedes identity (TEL-USE-01). Parallel CI first runs fork the id. A cache wipe re-registers the installation. | Runtime: `checks/optout_matrix.py` rows unarmed and armed-without-endpoint leave the fresh `HOME` with no new file. Static: block TEL-PRIV-03 anchor prints nothing (every id module the control lists holds a creation call; with no id module the row is vacuous), and its cache check prints nothing for a stored id. | MUST |
| TEL-PRIV-04 | When reading the id or any other telemetry state file (salt, consent, local log, session), refuse a symlink, a non-regular file, an oversize file or a malformed value, check the size before reading, and never let a failed read fail the user's command. If the id cannot be read or created, omit the attribute. Never send `""`, `"<unknown>"`, `"unknown"` or `"null"`. | A placeholder pools every failing machine into one fake device. trivy's id function returns `""` on failure and the value goes out as an empty header. A whole-file read of a grown or corrupted state file exhausts memory: dart-lang `unified_analytics` guards its local log against "abnormally large (or corrupted)" files and reads its consent config with no cap. | See block TEL-PRIV-04: prints nothing; the first command matches the three placeholders on id lines, the second lists `return ""` in hardware-id modules. Unit tests with a symlink and a 1 MiB file assert no id. | MUST |
| TEL-PRIV-05 | Opting out deletes the id and the salt. The telemetry page names the file and says that deleting it resets the id. | The id is pseudonymous personal data, and Art. 17(1)(b) gives erasure on withdrawal of consent. | Runtime: run the opt-out command, then check the file is gone. See block TEL-PRIV-05: the page's reset lines name the path. | SHOULD |
| TEL-PRIV-06 | Hash only as `H(salt, value)` (salt concatenated before the value) with a random per-installation salt that is never serialised. If the salt cannot be loaded, use a fresh salt per call or drop the field. Never hash a low-entropy value unsalted. Never treat base64, hex or URL-encoding as anonymisation. | Unsalted hashes of small domains are reversible in practice. | See block TEL-PRIV-06 (locator): read each hit for the stored salt. A test with an unreadable salt asserts that two hashes of one input differ. | MUST |

## Payload Rows

```sh
# TEL-PRIV-07: USAGE_DIR is the usage-payload module directory; prints nothing
git ls-files -z --cached --others --exclude-standard -- "${USAGE_DIR:?set USAGE_DIR to the usage-payload module directory}" ':(exclude,glob)**/*.md' ':(exclude,glob)**/*test*' \
  | xargs -0 -r grep -H -n -s -I -E -e 'record_exception' -e 'recordException' -e 'AddException' -e '[.]RecordError[(]' -e 'set_status[(].*format!' -e '[.]SetStatus[(].*Error[(][)]' --
# TEL-PRIV-07 operator traces: read each hit against TEL-PRIV-08
tel_src | xargs -0 -r grep -H -n -s -I -E -e 'record_exception' -e 'recordException' -e 'AddException' -e '[.]RecordError[(]' -e 'set_status[(].*format!' -e '[.]SetStatus[(].*Error[(][)]' --
# TEL-PRIV-08: prints nothing
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).claude/**' ':(glob)**/*.yaml' ':(glob)**/*.yml' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -H -n -s -E -e 'allow_all_keys: *true' --
# TEL-PRIV-08 control: the Collector configs that carry a redaction processor (empty: the rule is checked where the Collector config lives)
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).claude/**' ':(glob)**/*.yaml' ':(glob)**/*.yml' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -l -s -E -e '^[[:space:]]*redaction(/[A-Za-z0-9_-]+)?:' --
# TEL-PRIV-09: prints nothing; a generated bundle is skipped only after reading its header
code_src ':(glob)**/*.json' ':(exclude,glob)**/Vendoring/**' ':(exclude,glob)**/dashboards/**' \
  | xargs -0 -r grep -H -n -s -I -E -e "[\"'\`](process[.](command_line|command_args|executable[.]path|working_directory|owner|environment_variable)|host[.](name|ip|mac|id|cpu[.]model))[\"'\`]" -e '"git[.](remote|author|committer|branch|title|ref)([.](url|name|email))?"|vcs[.]repository' -e 'cpuModel' -e 'memoryInMb' --
# TEL-PRIV-09 browser context: prints nothing (files that name telemetry, analytics or metrics)
code_src | xargs -0 -r grep -l --null -s -I -i -E -e 'telemetry|analytics|metrics' -- | xargs -0 -r grep -H -n -s -I -E -e 'context(Page(Url|Title|Referrer|Search)|UserAgent)|document[.]referrer' --
# TEL-PRIV-10: prints nothing, then the detector setup sites to read (files that mention opentelemetry or otel only)
code_src | xargs -0 -r grep -H -n -s -E -e 'OTEL_EXPERIMENTAL_RESOURCE_DETECTORS.{0,4}(all|[*])' --
code_src | xargs -0 -r grep -l --null -s -I -i -E -e 'opentelemetry|otel' -- | xargs -0 -r grep -H -n -s -E -e 'OTEL_EXPERIMENTAL_RESOURCE_DETECTORS' -e 'Resource::default[(]' -e 'Resource[.]detect' -e 'detectResources' -e 'resource[.]With(Host|Process|OS|OSType|OSDescription|Container|ProcessOwner|ProcessExecutablePath|ProcessCommandArgs)[(]' -e 'resource[.](Default|Environment)[(]' --
# TEL-PRIV-11: workflows that run the harness; must print the harness job
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(glob).github/workflows/*' \
  | xargs -0 -r grep -l -s -e canary_payload -e 'canary-payload' --
# TEL-PRIV-11 runtime: plant canaries in argv, env, proxy, cwd name and URL, run the tool armed at the sink; fails on any canary byte or an empty capture
CHECKS=.claude/skills/telemetry-quality-reference/checks
python3 -I "$CHECKS"/canary_payload.py --arm TOOL_TELEMETRY=1 --git-remote -- ./tool fetch CANARY_ARGV
# TEL-PRIV-17: prints nothing
code_src | xargs -0 -r grep -H -n -s -I -E -e 'set_var[ (]*"[A-Z_]*(SESSION|INSTALL|DEVICE|ANALYTICS)[A-Z_]*"' -e 'os[.]Setenv[(]"[A-Z_]*(SESSION|INSTALL|DEVICE|ANALYTICS)' -e 'process[.]env[.][A-Z_]*(SESSION|INSTALL|DEVICE|ANALYTICS)[A-Z_]* *=[^=]' -e 'os[.]environ\[[^]]*(SESSION|INSTALL|DEVICE|ANALYTICS)[^]]*\] *=[^=]' --
# TEL-PRIV-19: every hit is read; a recorded command name must come from the built-in list
tel_src | xargs -0 -r grep -H -n -s -I -i -E -e 'alias' -e 'extension' -e 'plugin' -e 'subcommand' --
# TEL-PRIV-24: spawns in the telemetry module; read each hit
tel_src | xargs -0 -r grep -H -n -s -I -E -e 'exec[.]Command|Command::new|subprocess|child_process|Process[.]Start|Popen|spawn|execa' --
# TEL-PRIV-25: browser or webview id keys and storage writes, in files that name telemetry, analytics or metrics; read each hit
code_src | xargs -0 -r grep -l --null -s -I -i -E -e 'telemetry|analytics|metrics' -- | xargs -0 -r grep -H -n -s -I -E -e 'ajs_anonymous_id|['"'"']_ga['"'"']|amplitude_id|mp_[a-z0-9]+_mixpanel|ph_[a-z0-9_]+_posthog|(document[.]cookie|localStorage[.]setItem)[^;]*([Aa]nonymous|[Vv]isitor|[Dd]evice|[Cc]lient|[Uu]ser)_?[Ii]d' --
# TEL-PRIV-26: shared-id wording in telemetry code; read each hit
tel_src | xargs -0 -r grep -H -n -s -I -i -E -e 'shared (id|identifier|client)|across (tools|products)|sibling tool' --
# TEL-PRIV-27: file-name options bound to a trace or telemetry sink; then the files among them with no size cap constant
code_src | xargs -0 -r grep -H -n -s -I -i -E -e '(otel|trace|telemetry)[-_]?(parquet[-_])?file[-_]?name' --
code_src | xargs -0 -r grep -l --null -s -I -i -E -e '(otel|trace|telemetry)[-_]?(parquet[-_])?file[-_]?name' -- | xargs -0 -r grep -L -s -I -i -E -e 'max[-_]?(file[-_]?)?(bytes|size)|rotat' --
# TEL-PRIV-28: scans and network calls in telemetry code; read each hit against the gate order
tel_src | xargs -0 -r grep -H -n -s -I -E -e 'readdir|readdirSync|existsSync|walkdir|glob[.]sync|fetch[(]|https?[.]get|requests[.]get|reqwest' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PRIV-07 | Define exported attribute keys as an allow-list in one checked-in constants module, with literal keys and closed-set or bounded values. Never export free text in usage telemetry. Use a redactor only for text that stays local and for URL values an operator's own traces must carry. | Measured: a blocklist config leaked 7 of 7 canaries and an allow-list 0 of 5. Free text and redactors apply per channel: usage records get the allow-list, operator traces may carry a redacted URL. | A unit test enumerates payload keys against the documented table. See block TEL-PRIV-07: the usage-module command prints nothing; the operator-trace command lists hits to read, and a hit there passes only when TEL-PRIV-08 redacts it at the first hop. Runtime: `checks/canary_payload.py` finds no canary. | MUST |
| TEL-PRIV-08 | Where usage data passes a shared Collector or vendor gateway, enforce the allow-list again at the first hop (`redaction` processor, `allow_all_keys: false`, explicit `allowed_keys`). | Defence in depth. The processor fails closed for attributes; it is alpha for logs and metrics and beta for traces, as of 2026-12. | See block TEL-PRIV-08: prints nothing; its control lists the Collector configs with a `redaction` processor key. An empty control means the repository holds no such config. | SHOULD |
| TEL-PRIV-09 | Never collect, and publish as a "never collected" list that matches the schema: argv and flag values; environment-variable values; cwd, paths, home, user name or uid; `host.name`, `host.ip`, `host.mac`, `host.id`, CPU model or speed, exact memory, kernel or libc strings; git remote, branch, author or commit; source file text, diffs and patches (`TEL-GRADLE-05`); credentials, headers, URL userinfo or query; private registry, repository or package names; installed software, extensions, detected agents or their installed skills, or the presence of other tools; browser page URL, title, referrer, search string and user agent; error and panic text. A listed field ships only behind its own documented switch, and then salted when private. | These fields identify a person or customer, or fingerprint a device. Semantic conventions say `command_args` SHOULD NOT be collected by default, and `host.name` may be the FQDN (as of 2026-12). | See block TEL-PRIV-09: prints nothing (quoted attribute keys in code and JSON; docs, tests, vendored code and dashboards excluded). A hit in an execution-record module that never reaches a usage payload is reviewed, not deleted. Git remote, author and branch keys are matched by the same block. A second command lists browser context keys (`contextPageUrl`, `document.referrer`) in files that name telemetry, analytics or metrics, and `*.tsx` and `*.vue` are searched. | MUST |
| TEL-PRIV-10 | List SDK resource detectors explicitly. Never enable all detectors or merge an unfiltered `Resource.detect()` or `Resource::default()` into a usage payload. | Python's process detector adds `process.owner` and `process.executable.path`. | See block TEL-PRIV-10: the first command prints nothing; the second lists the detector setup sites to read, in files that mention `opentelemetry` or `otel` only, vendored code skipped. | SHOULD |
| TEL-PRIV-11 | Run a canary harness in CI for every CLI that carries telemetry. Plant unique canaries in argv, env, the cwd name, URL userinfo and query, `*_PROXY`, the git remote and the crash path. Export to a Collector `debug` plus `file` exporter, or to the local sink. Fail on any canary byte or an empty capture. Keep a leaky positive control. | Reading code cannot prove a leak is absent. The harness design is this program's own and no external source requires it, hence SHOULD. TEL-PRIV-07 and TEL-PRIV-09 (MUST) carry the requirement it tests. | See block TEL-PRIV-11: a workflow runs the `canary_payload` harness, and `checks/canary_payload.py` exits 0 on the tool and 1 on its leaky fixture. Removing one field filter turns the job red. | SHOULD |
| TEL-PRIV-17 | Never write the installation, session or invocation id into the process environment or a child's environment. Pass an id to a child only as a per-child copy, and only when the child is the same product. | An exported id is inherited by every child process (user task, build script) and becomes a stable analytics id there. Argued from source reading of one tool (a session id set with `set_var` on each session expiry); TEL-CORR-03 covers only the trace carrier. UNVERIFIED (2026-12-04): no runtime test across tools. | See block TEL-PRIV-17: prints nothing. Runtime: run a child that dumps its environment, armed, and assert no id value appears. | SHOULD |
| TEL-PRIV-19 | Make the command and subcommand dimension an allow-list of built-in names. Record aliases, plugins, third-party extensions, npm scripts and task names as a fixed `other`, or not at all. | A user-authored name can be an organisation or project name. gh skips telemetry for aliases and for third-party extensions for that reason. | An acceptance test registers an alias and an extension and asserts the sink receives no event or only `other`. See block TEL-PRIV-19: each hit read for a name that reaches the payload. | MUST |
| TEL-PRIV-24 | A telemetry module spawns no process. Take OS and arch from language runtime constants, and only after the TEL-USE-03 ladder passes. | A PATH-resolved probe (`uname -sr`, `cmd /c ver`) runs before the off ladder, adds startup cost, and executes whatever precedes the system directory in PATH. Observed in astro-cli. | See block TEL-PRIV-24: read each spawn hit in the telemetry file list. | SHOULD |
| TEL-PRIV-25 | A browser or webview id lives under a key unique to the tool. Create it only after the TEL-USE-03 ladder passes, never read an id another product wrote (`ajs_anonymous_id`, `_ga`, `amplitude_id` or any SDK-default cookie or storage key), and delete it on opt-out. | A well-known key is shared by every product on that origin that uses the same SDK, so the id joins events across products. An id minted before consent also breaks TEL-PRIV-03. Found in streamlit's frontend: `ajs_anonymous_id` is read from the cookie and local storage and otherwise written to both, right after the send flag is computed and with no consent condition; apps on one host share the cookie jar. One tool, UNVERIFIED (2026-12-04): no browser test across products. | See block TEL-PRIV-25: read each key and storage write in files that name telemetry, analytics or metrics. Runtime: with the gate off, a browser run leaves the cookie jar and local storage with no new key. | SHOULD |
| TEL-PRIV-26 | A package that several tools of one vendor share (one id file, one consent file) names every tool that may create or read the id on the telemetry page. Any tool's opt-out deletes the shared id (TEL-PRIV-05) and stops all of them. Each tool sends its own product tag, and none creates the id before the shared consent is read. | One id joins one device across every product, one decision binds all of them, and any tool may mint it. Found in dart-lang `unified_analytics` ("the shared identifier for Flutter and Dart related tooling"): a plain write creates the id when absent, with no no-clobber and no consent read. workers-sdk keeps separate consent records but copies one id helper into two tools. One tool, UNVERIFIED (2026-12-04). | See block TEL-PRIV-26: locator for shared-id wording. Runtime: tool A opts out, then tool B with its arming variable set leaves 0 connections and no new id file. | SHOULD |
| TEL-PRIV-27 | A flag or variable that writes the tool's own telemetry or trace to a file puts it in a user-state or cache directory, never the working tree. The file has mode 0600, a size cap with rotation, and the same allow-list as export (TEL-PRIV-07). Name it on the telemetry page. | A dump of spans and statement text under `target/` can be committed, shared or uploaded as a CI artifact, and it grows without bound. Found in dbt-core: `--otel-file-name` writes under the log path, `--otel-parquet-file-name` under the target path, and `DBT_LOG_FILE_MAX_BYTES` documents "0 means no limit". dart-lang `unified_analytics` caps its local log at 25 MiB (the counter-example). UNVERIFIED (2026-12-04): two tools. TEL-CRASH-03 covers a crash file and `templates/collector/file-handoff.yaml` a Collector file exporter. | See block TEL-PRIV-27: lists file-name options bound to a trace or telemetry sink, then the files among them with no size cap constant. Runtime: set the flag, run, and assert the file is outside the working tree, mode 0600 and below the cap. | SHOULD |
| TEL-PRIV-28 | Computing a telemetry property scans no filesystem path outside the tool's own state and makes no network call beyond the single telemetry send. It runs only after the consent and kill-switch gate (TEL-USE-01, TEL-USE-03). | An installed-software inventory is a fingerprint, and a lookup that "can hit the GitHub API" sends the user's IP to a second host only because telemetry asked. Found in workers-sdk: `currentAgentSkillsInstalled` lists the AI agents detected on the machine and their installed skills on every command. The code gates it on opt-out, and nothing in the catalog required that. One tool, UNVERIFIED (2026-12-04). | See block TEL-PRIV-28: lists directory scans, existence probes and fetch calls in telemetry code; read each against the gate order. Runtime: with the gate off, the TEL-USE-01 matrix shows 0 connections. | SHOULD |

Retired, never reused: privacy numbers 18 and 22 (now TEL-USE-15), 20 and 21 (now TEL-USE-16), 23 (now TEL-RUN-18).

## Crash Consent, Sampling, CI and IP Rows

```sh
# TEL-PRIV-12: SDK init sites, comment and docstring lines dropped; read each for the crash-consent guard
code_src | xargs -0 -r grep -H -n -s -E -e 'sentry::init' -e 'sentry_sdk[.]init' -e 'Sentry[.]init' -e 'SentrySdk[.]Init' -- | grep -v -E ':[0-9]+:[[:space:]]*(>>>|//|#|[*])'
# TEL-PRIV-13: where each id is minted; read each hit
git ls-files -z --cached --others --exclude-standard -- ':(icase,glob)**/*telemetry*' ':(icase,glob)**/*telemetry*/**' ':(icase,glob)**/otel*' ':(icase,glob)**/otel*/**' ':(icase,glob)**/*otlp*' ':(icase,glob)**/*otlp*/**' ':(icase,glob)**/*analytics*' ':(icase,glob)**/*analytics*/**' ':(exclude,glob)**/*test*' ':(exclude,glob)**/*.md' ':(exclude,glob)**/*.json' ':(exclude,glob)**/dashboards/**' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/go.sum' ':(exclude,glob)**/go.mod' ':(exclude,glob)**/*.lock' \
  | xargs -0 -r grep -H -n -s -E -e 'instance[._]id' -e 'installation[._]id' --
# TEL-PRIV-15: in the repository that holds the Collector config, then the page
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob).claude/**' ':(glob)**/*.yaml' ':(glob)**/*.yml' ':(exclude,glob).agents/**' \
  | xargs -0 -r grep -H -n -s -F -e client.address --
test -f "${PAGE:?set PAGE to the page path}" || echo 'missing: page file'
grep -n -i -e 'IP address' "$PAGE"
# TEL-PRIV-16: prints nothing when the schema carries an id
git ls-files -z --cached --others --exclude-standard -- ':(exclude,glob)**/*lock*' ':(exclude,glob)**/versioned_docs/**' ':(exclude,glob)**/*.snap' ':(exclude,glob)**/vendor/**' ':(exclude,glob)**/node_modules/**' ':(exclude,glob).agents/**' ':(exclude,glob).claude/**' \
  | xargs -0 -r grep -H -n -s -I -i -E -e 'anonym(ous(ly)?|i[sz]ed?) +([a-z-]+ +){0,2}(usage|telemetry|analytics|data|statistics|metrics|stats|information|ids?|arguments|reports?)' --
```

| ID | Rule | Rationale | Verification | Severity |
|---|---|---|---|---|
| TEL-PRIV-12 | Keep remote crash reporting off with zero network calls unless its own consent switch is on. Usage consent never implies it, and every TEL-USE-03 off source and the usage opt-out override it. Send a fixed schema only: error type, own-code frames with remapped paths, version, os, arch, invocation id (`service.instance.id`, TEL-ATTR-03). Never send the message, arguments, environment, breadcrumbs, locals or log tail. Build per TEL-CRASH-01. | Crash text is the highest-risk payload. VS Code ships a separate `crash` level, and EDPB para. 33 covers any proactive upload. | See block TEL-PRIV-12 (locator): read that each init site is guarded by the crash-consent read (comment and docstring lines are dropped). Runtime: usage on, crash off, fresh `HOME`, forced panic: 0 connections. A crash canary test with canaries in argv, env and the panic message finds none in the payload. | MUST |
| TEL-PRIV-13 | Sample on a hash of the invocation id (`service.instance.id`, TEL-ATTR-03), record `sample_rate` in the payload, and never sample crash reports or sample by installation id. | Sampling by invocation id keeps whole invocations in or out. Sampling by installation id drops entire users, and crash reports are rare events. | See block TEL-PRIV-13 (locator): the sampling function's input is the invocation id, and the schema has `sample_rate`. | SHOULD |
| TEL-PRIV-14 | In CI, send no installation id and create no id file. Tag `ci`, and count CI usage by pipeline run id. Where the record carries `cicd.pipeline.run.id`, TEL-CORR-11 (MUST) makes dropping the id mandatory; this row covers the remaining CI records. | Ephemeral runners make installs equal runs. A persistent id next to a public CI run id links the installation to a GitHub actor. | Runtime: `checks/optout_matrix.py` row `CI=true` armed leaves no new file, and the `log` payload carries no id attribute. | SHOULD |
| TEL-PRIV-15 | Make the receiving collector drop the client address (`client.address`, `net.peer.*`, source IP in access logs) before storage. State IP handling on the telemetry page, and say so when geography is derived from the IP before it is dropped. | An IP is personal data (Breyer, "legal means"; EDPB para. 55). Go does not record it with the report, and Sentry still derives geography with IP storage off. | See block TEL-PRIV-15: the Collector config deletes `client.address` (run where that config lives), and the page has an "IP address" line, with geography if derived. | SHOULD |
| TEL-PRIV-16 | Never describe a payload that carries an installation id, an invocation id or any per-device value as "anonymous" or "anonymised": in docs, help text, changelogs, prompts and config descriptions. Say "pseudonymous" or describe the fields. | Recital 30 says persons "may be associated with online identifiers provided by their devices, applications, tools and protocols". Whoever runs the collector holds the id with the source IP, so for them the id is personal data (Breyer). The MUST rests on that pairing. UNVERIFIED (2026-12-04): EDPS v SRB may let a recipient with no IP or other linkable data treat the id as non-personal. This is read through commentary only and is not support for the rule. A tool cannot know who receives its records, so its docs never say "anonymous". | See block TEL-PRIV-16: with an id in the schema it prints nothing (the noun set covers `anonymous information`, `anonymised arguments`; a flag name such as `--send-anonymous-usage-stats` is read by hand). A negated or removal sentence ("removing anonymous telemetry") is read, not counted. | MUST |

## Calibration Instances

Known answers to check a procedure against.

- TEL-PRIV-07: a blocklist redactor leaked 7 of 7 planted canaries and an allow-list 0 of 5 (measured with `checks/canary_payload.py` fixtures, 2026-12-04), so a regex redactor is never the pass.
- TEL-PRIV-03 no-clobber creation: look for `create_new` in a Rust id module and `O_EXCL` in a C one. An id module written with a plain write (`fs::write`) is listed by the anchor and fails.
- A leaky tool that posts `process.command_line`, the working directory and a body built from an env secret is the positive control for TEL-PRIV-11 (`checks/fixtures/canary_payload/leaky_tool.py`).

## Ask the Owner

- Which written question needs an installation id (TEL-PRIV-01). Until one is written down, send no id.
- Whether a `host.*` or path field is needed behind its own switch (TEL-PRIV-09). Until answered, the field stays out.
- Who runs the collector. TEL-PRIV-15 binds that operator; with no default endpoint it is the adopter's.

## What Agents Get Wrong Here

1. **"Hashing anonymises" and derived ids.** `sha256(email)`, `uuid.getnode()`, base64 as obfuscation, a salt sent in the payload (TEL-PRIV-02, 06).
2. **Free text into exported telemetry.** `record_exception(err)`, raw `url.full`, `sys.argv`, all detectors enabled, a regex redactor in place of an allow-list (TEL-PRIV-07, 09, 10, 11).
3. **Eager or placeholder state.** The id file at first run or at arming before a destination exists, a racy write, `unwrap_or("unknown")`, a cache directory (TEL-PRIV-03, 04).
4. **Population pollution.** CI counted as installations, a CI run id next to an installation id, the invocation id derived from the installation id (TEL-PRIV-13, 14).
5. **Legal overconfidence on the word "anonymous"** (TEL-PRIV-16).
6. **Crash text.** `str(exception)` or a panic message as the crash reason (TEL-PRIV-12).
7. **Side channels.** A session id exported into the environment, a User-Agent token outside the gate, an alias or plugin name as the command dimension, a destination read from the environment, a bearer token on the upload, a payload in argv (TEL-PRIV-17, 19, 24, TEL-USE-15, TEL-USE-16, TEL-RUN-18).
8. **State outside the id file.** A cookie or storage key another product wrote, one id file shared by sibling tools, a trace file dumped into the working tree (`--otel-file-name` under `target/`), a property built from a scan of the machine or a third-party lookup (TEL-PRIV-25 to 28).
