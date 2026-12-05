#!/bin/bash
# use-cases-lint: run from a repo root with `bash use-cases-lint.sh [check...]`.
# No argument runs every check, each line prefixed with the check name. Each check prints
# offending lines; empty output is a pass. Gate on output, never on exit code (xargs exits 123
# whenever a grep batch matched nothing). Exit 2 = a scope variable is unset. A zero proves
# something only because `v_selftest` shows the same check printing on a seeded violating
# fixture and staying silent on its clean twin (checks/fixtures/use-cases/{bad,good}).
# Scope variables (space-separated tracked dirs): LIB_SRC, RENDERER_SRC, SVC_SRC, AGENT_TURN_SRC;
# APP_STATE_DIR for v_desk_05. TOOL_RE is the regex (no anchors) of the tool's own key prefixes
# for v_test_01, for example 'acme|acme_ci'. Needs GNU or BSD grep and xargs.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"  # bash-only syntax below; `sh use-cases-lint.sh` re-runs under bash
set -f  # pathspecs are git globs, not shell globs
TOOL_RE="${TOOL_RE:-example}"
q="'"                                  # a single quote, for patterns
tf()  { git ls-files -z --cached --others --exclude-standard -- "$@"; }  # tracked and new untracked files, NUL-separated
tfx() { tf "${@:-.}" ':!*CHANGELOG*' ':!*MIGRATION*'; }  # minus dated notes
gz()  { xargs -0 -r grep -I -s -H "$@"; } # -I skips binaries, -s hides gitlink errors, -H names the file
need() { [ -n "${!1:-}" ] || { echo "$1 unset: set it to the tracked source dirs" >&2; return 2; }; }
in_dirs() { local v=$1; shift; local d p; for d in ${!v}; do for p in "$@"; do printf '%s\0' "$d/$p"; done; done; }
tfd() { local v=$1; shift; need "$v" || return 2; in_dirs "$v" "$@" | xargs -0 git ls-files -z --cached --others --exclude-standard --; }

v_svc_01() {
  tfx | gz -n -E 'deployment\.environment([^.]|$)' | grep -v -E 'github\.event\.deployment'
  tfx | gz -n -E "(OTEL_SERVICE_NAME|service[._]name)[\"$q]? *[=:] *[\"$q]?[A-Za-z0-9_.-]+-(prod|production|staging|stage|dev)([^A-Za-z0-9]|\$)"
}
v_svc_02() {
  local t; t=$(tf '*.yaml' '*.yml' | gz -l -E '^ *tail_sampling(/[A-Za-z0-9_-]+)?:')
  [ -n "$t" ] || return 0
  tf '*.yaml' '*.yml' | gz -l -E '^ *loadbalancing(/[A-Za-z0-9_-]+)?:' | grep -q . || printf 'tail_sampling with no loadbalancing tier: %s\n' $t
  tf '*.yaml' '*.yml' | gz -n -E "routing_key: *[\"$q]?(service|resource|metric|streamID|attributes)"  # lead: fine only on a non-trace exporter
}
v_svc_03() {
  tf '*.yaml' '*.yml' | gz -l --null -E '^ *tail_sampling(/[A-Za-z0-9_-]+)?:' |
  while IFS= read -r -d '' f; do
    for k in decision_wait num_traces decision_cache block_on_overflow; do
      grep -q -E "^ *$k:" "$f" || printf '%s missing %s\n' "$f" "$k"
    done
  done
}
v_svc_04() {
  tfx | gz -n -E "OTEL_TRACES_SAMPLER[\"$q]?[=:] *[\"$q]?traceidratio"
  tfx | gz -n -A1 -E "name: *[\"$q]?OTEL_TRACES_SAMPLER" | grep -E "value: *[\"$q]?traceidratio"
  tfx | gz -n -i -E 'traceid_?ratio_?based(_?sampler)?[(.]' | grep -v -i -E 'parent_?based[a-z_]*[(].*traceid_?ratio'  # lead: confirm a multi-line ParentBased root
}
v_svc_05() { tf '*.go' | gz -n -E 'Shutdown[(]context\.(Background|TODO)[(][)][)]'; }
v_svc_06() {
  local r; r=$(tf '*.yaml' '*.yml' | gz -l -E '^ *- *alert: ')
  [ -n "$r" ] || return 0
  printf '%s\0' $r | gz -l -E 'absent(_over_time)?[(]' | grep -q . || printf 'no absent() canary alert in: %s\n' $r
}
v_svc_07_lead() { need SVC_SRC || return 2; tfd SVC_SRC '*' | gz -l --null -E 'OTEL_RESOURCE_ATTRIBUTES' | gz -L -E 'cicd\.'; }
v_svc_08() {
  tf '*.yaml' '*.yml' | gz -l --null -E "image: *[\"$q]?([a-z.]+/)?prom(etheus)?/prometheus" | gz -l --null -E 'otlp' | gz -L -E 'enable-otlp-receiver'
  tf '*dashboard*.json' '*grafana*.json' | gz -l --null -E 'http\.server\.request\.duration' | gz -l -E 'http_server_request_duration'
}
v_svc_09() { tfx | gz -n -E 'http[._](server|client)[._]duration([^_.a-z]|$)|http_(server|client)_duration_(milliseconds|bucket|sum|count)'; }
v_svc_11() {  # sanitiser switched off, or a statement attribute built from interpolated text
  tfx | gz -n -i -E "(sanitize_sql_query_text|db[-_.]statement[-_.]sanitizer[-_.]enabled)[\"$q]? *[=:] *[\"$q]?(false|0|no|off)([^A-Za-z0-9]|\$)"
  tfx | gz -n -E "(db\.statement|db\.query\.text)[\"$q]?, *(f[\"$q][^\"$q]*[{]|[^,)]*[.]format[(]|[\"$q][^\"$q]*[\"$q] *[+])"
}
v_svc_12() {  # exporter classes that never name a suppression token
  tfx '*.rs' '*.py' '*.java' '*.kt' '*.go' '*.ts' '*.js' ':!*test*' | gz -l --null -E 'impl[^{]*SpanExporter for |class [A-Za-z_]+[(]([A-Za-z_.]*)SpanExporter[)]|(extends|implements) [A-Za-z_.]*SpanExporter|[)] ExportSpans[(]|implements SpanExporter' |
  gz -L -E 'NoSubscriber|SUPPRESS_INSTRUMENTATION|suppress_instrumentation|suppressInstrumentation|SuppressInstrumentation|suppress_tracing'
}
v_svc_13() {  # Go provider field assigned in a file with no atomic or mutex
  tf '*.go' ':!*_test.go' | gz -l --null -E '[a-z]+\.[A-Za-z]*([pP]rovider|tp) *= *[A-Za-z]' | gz -L -E 'sync/atomic|atomic\.(Pointer|Value)|sync\.(RW)?Mutex'
}
v_svc_10() { tfx '*.md' | gz -l --null -E '(^|[^A-Za-z])OBI([^A-Za-z]|$)' | gz -L -E 'Linux 5\.8|BTF|CAP_'; }  # reviewer check; services only

v_lib_01() { need LIB_SRC || return 2;
  tfd LIB_SRC '*pyproject.toml' '*Cargo.toml' '*package.json' '*go.mod' '*requirements*.txt' '*.csproj' '*pom.xml' '*build.gradle*' |
  xargs -0 -r awk -v re='opentelemetry[-_]sdk|opentelemetry-(otlp|stdout|exporter)|@opentelemetry/(sdk-|exporter-)|OpenTelemetry[.](Sdk|Exporter)|go[.]opentelemetry[.]io/otel/(sdk|exporters)' \
    'FNR==1{s="";k=""} /^\[/{s=$0;k=""} /^[A-Za-z_-]+ *=/{k=$0} $0~re && s!~/dev|test|dependency-groups/ && k!~/dev|test|dependency-groups/{print FILENAME":"FNR":"$0}'  # non-TOML hits: lead
  tfd LIB_SRC '*' | tr '\0' '\n' | grep -v -i test | tr '\n' '\0' |
  gz -n -E 'set_(tracer|meter|logger)_provider|Set(Tracer|Meter)Provider|GlobalOpenTelemetry\.set|setGlobal(Tracer|Meter)Provider|provider\.register[(]|new NodeSDK|sdk\.start[(]'
}
v_lib_02() { need LIB_SRC || return 2;
  tfd LIB_SRC '*' | tr '\0' '\n' | grep -v -i test | tr '\n' '\0' |
  gz -n -E '(get_tracer|get_meter|getTracer|getMeter)[(][^,)]*([)]|, *schema_url)|otel\.(Tracer|Meter)[(]"[^"]*"[)]|global::(tracer|meter)[(]'
}
v_lib_04_lead() { need LIB_SRC || return 2; tfd LIB_SRC '*CHANGELOG*' | gz -L -E 'OTEL_SEMCONV_STABILITY_OPT_IN'; }
v_lib_06() {
  need LIB_SRC || return 2; local d
  for d in $LIB_SRC; do
    tf "$d/*test*" | gz -l -E 'InMemorySpanExporter|InMemoryExporter|tracetest|InMemoryMetricReader' | grep -q . || echo "$d: no in-memory exporter test"
  done
}

v_desk_01() {  # senders and spawners with no host gate
  tf '*.ts' '*.js' '*.mjs' ':!*test*' ':!*fixture*' ':!*.d.ts' |
  gz -l --null -E 'child_process|execFile[(]|spawn(Sync)?[(]|TelemetryReporter|sendTelemetry|otlp|posthog|applicationinsights' |
  gz -L -E 'isTelemetryEnabled|createTelemetryLogger'
  tf '*.ts' '*.js' '*.mjs' | gz -n -E "telemetry\.telemetryLevel|get(<[^>]*>)?[(][\"$q]telemetryLevel"
}
v_desk_02() {  # spawners that never read the host switch (a logger does not reach a child env)
  tf '*.ts' '*.js' '*.mjs' ':!*test*' ':!*fixture*' ':!*.d.ts' |
  gz -l --null -E 'child_process|execFile[(]|spawn(Sync)?[(]' | gz -L -E 'isTelemetryEnabled'
}
v_desk_03() {
  tf '*.ts' '*.tsx' '*.js' '*.mjs' '*.rs' '*.py' '*.go' ':!*test*' ':!*.min.js' |
  gz -n -i -E "(api|read|query|admin|personal)[_-]?(key|token)[\"$q]? *[:=] *[\"$q][A-Za-z0-9_+/=.-]{16,}[\"$q]"  # compare with the write-only allow-list
}
v_desk_04() { need RENDERER_SRC || return 2; tfd RENDERER_SRC '*' | gz -n -i -E 'opentelemetry|posthog|sentry|applicationinsights'; }
v_desk_05() {  # usage: v_desk_05 COMMAND...  (runs the app offline with telemetry armed, then quits)
  need APP_STATE_DIR || return 2; local m; m=$(mktemp)
  "$@"; find "$APP_STATE_DIR" -newer "$m" -type f | grep -i -E 'telemetry|spool|queue|outbox'; rm -f "$m"
}
v_desk_06() {
  tfx | LC_ALL=C xargs -0 -r grep -I -s -H -n -i -E 'session.{0,30}(sha|hash|digest).{0,30}install|install.{0,30}(sha|hash|digest).{0,30}session'
}
v_desk_06_lead() {  # session-id assignments with no CSPRNG call on the line
  tfx | gz -n -i -E 'session[._]?id *[:=]' | grep -v -i -E 'randomUUID|randomBytes|uuid4|new_v4|OsRng|getrandom|rand\.Read|secrets\.'
}

v_agent_01() { tfx | gz -n -E 'gen_ai\.system([^_.a-z]|$)|gen_ai\.usage\.cache_creation|gen_ai\.workflow\.name|rpc\.response\.status_code|opentelemetry\.io/docs/specs/semconv/gen-ai'; }
v_agent_02() {  # convention-named spans in files that never set gen_ai.operation.name
  tfx | gz -l --null -E "start_(as_current_)?span[(]f?[\"$q](invoke_agent|chat |execute_tool )|start(Active)?Span[(][\`\"$q](invoke_agent|chat |execute_tool )" |
  gz -L 'gen_ai\.operation\.name'
}
v_agent_03() {  # content keys in code that never reads the capture switch (a central gate helper must be named capture_content); Collector YAML that deletes the keys is exempt
  tfx . ':!*.yaml' ':!*.yml' | gz -l --null -E 'gen_ai\.(input|output)\.messages|gen_ai\.tool\.call\.(arguments|result)|gen_ai\.system_instructions|gen_ai\.tool\.definitions' |
  gz -L -E 'OTEL_INSTRUMENTATION_GENAI_CAPTURE_CONTENT|capture_content|captureContent'
}
v_agent_04_lead() {  # only when capture is on: Collector configs that never name a content key
  tf '*.yaml' '*.yml' | gz -l --null -E '^ *receivers:' | gz -l --null -E '^ *exporters:' | gz -L -E 'gen_ai\.(input|output)\.messages'
}
v_agent_05() {
  tfx | gz -n -i -E 'gen_ai\.conversation\.id.{0,60}(uuid|trace_?id|hash)'
  [ -z "${AGENT_TURN_SRC:-}" ] || tfd AGENT_TURN_SRC '*' | gz -n -E 'add_link[(]|addLink[(]'
}
v_agent_07_lead() { tfx | gz -n -E 'params\._meta|_meta.{0,40}traceparent'; }

v_test_01() {  # private suite keys (TOOL_RE prefix) in attribute strings
  tfx . ':!*.html' | gz -n -E "(^|[\"$q,=])($TOOL_RE)\.suite([\"$q]? *[=:]|[\"$q])" | grep -v -E '(self|this|cls)\.suite'
}
v_test_02() {
  tf '*.py' '*.rs' '*.ts' '*.go' '*.java' | gz -n -E 'test[._]case[._]name' |
  grep -E '^[^:]*:[0-9]+:.*(dimensions|attribute_keys|Counter|Histogram|record[(]|\.add[(])'
  tf '*.yaml' '*.yml' | gz -n -B3 -E "name: *[\"$q]?test\.case\.name" | grep -E 'dimensions:'
}

# Checks that run unattended: every v_<family>_<nn> and v_<family>_<nn>_lead except v_desk_05.
v_names() { declare -F | awk '{print $3}' | grep -E '^v_[a-z]+_[0-9]+(_lead)?$' | grep -v '^v_desk_05$'; }
v_all() { local c; for c in $(v_names); do "$c" | sed "s/^/$c: /"; done; }

# Copy a fixture tree into a fresh git repo, run every check there, report by role.
# bad: every check must print. good: no check may print.
v_selftest_tree() {
  local role=$1 src=$2 t c n=0; t=$(mktemp -d)
  cp -R "$src/." "$t/" && ( cd "$t" && git init -q . && export LIB_SRC=lib RENDERER_SRC=ui SVC_SRC=. AGENT_TURN_SRC=agent
    for c in $(v_names); do
      out=$("$c" 2>&1)
      if [ "$role" = bad ] && [ -z "$out" ]; then echo "silent on bad fixture: $c"; fi
      if [ "$role" = good ] && [ -n "$out" ]; then echo "noisy on good fixture: $c"; fi
    done ) | tee "$t.log"; n=$(wc -l < "$t.log"); rm -rf "$t" "$t.log"; return "$n"
}
v_selftest() {
  local here f=0; here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/fixtures/use-cases
  [ -d "$here/bad" ] && [ -d "$here/good" ] || { echo "fixtures missing: $here" >&2; return 2; }
  v_selftest_tree bad "$here/bad" || f=1
  v_selftest_tree good "$here/good" || f=1
  [ "$f" = 0 ] && echo "selftest: ok"
  return "$f"
}

v_help() { sed -n '2,/^set -f/p' "${BASH_SOURCE[0]}" | grep '^#' | sed 's/^# \{0,1\}//'; }
if [ "${1:-}" = v_desk_05 ]; then shift; v_desk_05 "$@"
elif [ "${1:-}" = --help ] || [ "${1:-}" = -h ]; then v_help
elif [ "${1:-}" = --self-test ]; then v_selftest
elif [ $# -gt 0 ]; then for c in "$@"; do "$c"; done
else v_all; fi
