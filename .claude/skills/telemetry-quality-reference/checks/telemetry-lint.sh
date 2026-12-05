#!/bin/sh
# telemetry-lint: run from a repo root with `sh telemetry-lint.sh [check...]` or `sh telemetry-lint.sh --self-test`.
# Each check prints offending lines as path:line:text; empty output is a pass. Gate on output, never on
# the exit code: xargs exits 123 whenever any grep batch matched nothing. A zero only counts if the same
# check prints on a planted violation (--self-test does that). Exit: 0 clean, 1 findings, 2 usage.
# Dialect: POSIX sh and grep plus xargs -r and grep -A/-B (GNU, BSD and busybox). File lists stay
# NUL-separated; per-file loops read one path per line, so a path with a newline is not supported.
# Per-repo variables (ERE or git pathspec lists): LIB_PATHS CLI_PATHS REGISTRY_PATHS PREFIX APPS TEL_DOCS;
# OLD_KEYS (comma list, during a rename) for v_attr_09; WEAVER BASE_REGISTRY REGISTRY for v_attr_21 (needs jq).
set -f  # pathspecs below are git globs, not shell globs
case ${1:-} in -h|--help) sed -n '2,9p' "$0"; exit 0;; --self-test) unset LIB_PATHS CLI_PATHS REGISTRY_PATHS PREFIX APPS TEL_DOCS OLD_KEYS WEAVER BASE_REGISTRY REGISTRY;; esac
Q="[\"']"
QT="[\"'\`]"  # quote class plus backtick, for JS template literals
LIB_PATHS=${LIB_PATHS:-crates/*/src/*.rs :!crates/*telemetry* :!crates/*[-_]cli/* :!crates/*[-_]otel*/*}  # library code only; the defaults are Rust-only, set LIB_PATHS for other languages
CLI_PATHS=${CLI_PATHS:-crates/*_cli/*.rs crates/*telemetry*/*.rs :!*test*}         # short-lived binaries; Rust-only default, set CLI_PATHS for other languages
REGISTRY_PATHS=${REGISTRY_PATHS:-registry/*.y*ml semconv/*.y*ml}                 # the project's own Weaver registry, never a vendored copy
PREFIX=${PREFIX:-com\\.example\\.}                                                 # reverse-domain prefix as an ERE
APPS=${APPS:-example|sample}                                                     # bare application prefixes that must not start an exported name
TEL_DOCS=${TEL_DOCS:-*TELEMETRY.md *TELEMETRY.mdx :!*CHANGELOG* :!.agents :!.claude :!.opencode}  # each tool's telemetry doc
COLLECTOR="*collector*.y*ml *otelcol*.y*ml"
SRC="*.rs *.py *.ts *.tsx *.js *.jsx *.mjs *.cjs *.go *.cs *.java *.kt"
TEL=":(icase)*telemetry* :(icase)*otlp* :(icase)*[-_/.]otel[-_.]* :(icase)*/otel/*"
SKIP=':[0-9]+:[[:space:]]*(///?|#) |lint-allow'  # comment lines and documented exemptions in path:line:text output
SEMNAME="gen_ai|invoke_agent|execute_tool|${QT}(chat|embeddings|text_completion|create_agent|generate_content) |http\.(request\.method|route)|\{method\} \{route\}|mcp\.method\.name|McpMethodName|tools/call|lint-allow"
g() { for a_ in "$@"; do case $a_ in :*|\**) set -- "$@" "$a_";; *) set -- "$@" "*$a_";; esac; shift; done  # git 2.43 returns nothing for a literal-prefix pathspec ('dir/*.ts') beside any ':!' exclusion: a leading * avoids it
  git ls-files -z --cached --others --exclude-standard -- "$@" ':!*skills/telemetry-*' ':!*/vendor/*' ':!vendor/*' ':!*/node_modules/*' ':!node_modules/*'; }  # never lint this skill's own fixtures and scripts

v_attr_01() {  # registry manifest: exactly one tagged semconv per file, never a branch
  g '*manifest.y*ml' | xargs -0 -r grep -s -l 'semantic-conventions' | tr '\n' '\0' | xargs -0 -r grep -H -s -c -E 'semantic-conventions.*archive/refs/tags/v[0-9]+\.[0-9]+\.[0-9]+' | grep -v -E ':1$'
  g '*manifest.y*ml' | xargs -0 -r grep -H -s -n -E 'semantic-conventions.*(refs/heads|/main|branch)'
  g '*.md' '*.mdx' ':!.agents' ':!.claude' ':!.opencode' | xargs -0 -r grep -H -s -n -E '(process|cicd|vcs)\.[a-z_.]+.*(Release Candidate|Development)' | grep -v -E 'semconv 1\.[0-9]+'
}
v_attr_02() {  # library code builds no Resource and sets no service.name
  g $LIB_PATHS | xargs -0 -r grep -H -s -n -E '(^|[^A-Za-z0-9_])(Resource::(new\((vec!|&?\[)|builder(_empty)?\()|with_service_name\(|Resource\.(create|Create)\(|resourceFromAttributes|new Resource\(|=> *[a-z]+\.AddService\(|ResourceBuilder[^;]*\.AddService\()|resource\.NewWithAttributes\(|ServiceNameKey\.String\(|(^|[^A-Za-z0-9_])semconv[A-Za-z0-9_]*\.ServiceName\(|(KeyValue::new|attribute\.String|Attribute::new)\( *"service\.name"' | grep -v -E '\.get\(|lint-allow'
}
v_attr_03() {  # invocation id: never derived from machine/host/install/device/user; minted as a random v4
  g $SRC | xargs -0 -r grep -H -s -n -i -E 'instance\.id[^;]*(machine|host[^a-z]|install|device|user)|(machine|host[^a-z]|install|device|user)[^;]*instance\.id'
  g $SRC ':!*test*' | xargs -0 -r grep -H -s -n -E '(KeyValue::new|attribute\.String|Attribute::new|PutStr|put_str|setAttribute|with_attribute)\( *[A-Za-z:._]*"service\.instance\.id"|ServiceInstanceID\(|SERVICE_INSTANCE_ID *[:=]|ServiceInstanceId *[:=(]' | grep -v -E "$SKIP" | cut -d: -f1 | sort -u | tr '\n' '\0' \
    | xargs -0 -r grep -L -E 'new_v4|uuid4\(|randomUUID|uuid\.New|Guid\.NewGuid|crypto/rand|rand\.Read'  # a const holding the key is not a setter; the id may be minted in another file, so mark that site lint-allow | while IFS= read -r f; do echo "$f: sets service.instance.id without a v4 call"; done
}
v_attr_04() {  # registry: no semconv namespace or bare app prefix, only [a-z0-9_.], ids under PREFIX; code: no bare app keys
  g $REGISTRY_PATHS ':!*manifest.y*ml' | xargs -0 -r grep -H -s -n -E "^( *- key:| {4,}- id:) *(otel|process|service|cicd|vcs|host|${APPS})\."
  g $REGISTRY_PATHS ':!*manifest.y*ml' | xargs -0 -r grep -H -s -n -E "^ *-? *(id|key): *[^#[:space:]]*[^a-z0-9_.#[:space:]\"']"
  g $REGISTRY_PATHS | xargs -0 -r grep -H -s -n -E '^( *- key:| {4,}- id:) *[a-z]' | grep -v -E "(id|key): *(${PREFIX}|registry\.|metric\.|span\.|event\.)"
  g $TEL ':!*.md' ':!*.mdx' ':!*golden*' | xargs -0 -r grep -H -s -n -E "${Q}((${APPS})\.[a-z_]+(\.[a-z_]+)*|ci\.run_url)${Q}|(${Q}|,)(${APPS})\.[a-z_]+(\.[a-z_]+)*=" \
    | grep -v -E "(${APPS})\.(toml|lock|json|ya?ml|com|org|net|io|dev)${Q}" | grep -v -E "$SKIP"  # file names are not keys
  { g '*.go' ':!*_test.go' | xargs -0 -r grep -H -s -n -E 'attribute\.(String|Int|Int64|Bool|Float64|StringSlice|Key)\("[a-z0-9_]+"'  # a key without a dot has no prefix and is no semconv name
    g '*.ts' '*.tsx' '*.js' '*.mjs' ':!*test*' ':!*spec*' ':!*/dist/*' ':!dist/*' ':!*.min.js' | xargs -0 -r grep -s -l -E '@opentelemetry|opentelemetry-js' | tr '\n' '\0' | xargs -0 -r grep -H -s -n -E "setAttribute\(${Q}[a-z0-9_]+${Q}"  # setAttribute is also the DOM API: only files that import OTel
    g '*.rs' ':!*test*' | xargs -0 -r grep -H -s -n -E 'KeyValue::new\( *"[a-z0-9_]+"'
    g '*.py' ':!*test*' | xargs -0 -r grep -H -s -n -E "set_attribute\(${Q}[a-z0-9_]+${Q}"
  } | grep -v -E "$SKIP"
}
v_attr_05() {  # stale or near-synonym registry names in telemetry code
  g $TEL ':!*.md' ':!*.mdx' ':!*golden*' | xargs -0 -r grep -H -s -n -E '(^|[^A-Za-z0-9_.])process\.parent\.pid|'"${QT}"'process\.arch([^a-z_(]|$)|(^|[^.A-Za-z_])deployment\.environment([^.A-Za-z_]|$)' | grep -v -E 'github\.event\.' | grep -v -E "$SKIP"
}
v_attr_06() {  # Weaver live-check step exists and reports JSON or sets --fail-on; the Weaver exporter disables compression
  [ -n "$(g $TEL ':!*.md' ':!*.mdx' | xargs -0 -r grep -s -l -i -E 'opentelemetry|otlp|OTEL_' | head -n 1)" ] || [ -n "$(g $REGISTRY_PATHS | tr -d '\0')" ] || return 0  # no telemetry sources and no registry: nothing to gate
  test -n "$(g '.github/*' | xargs -0 -r grep -s -l 'registry live-check')" || echo "no weaver live-check step"
  g '.github/*' | xargs -0 -r grep -s -l 'registry live-check' | tr '\n' '\0' | xargs -0 -r grep -L -E -e '--fail-on|--format[ =]json' | while IFS= read -r f; do echo "$f: live-check without --fail-on or --format json"; done
  g $COLLECTOR | xargs -0 -r grep -s -n -B6 -E 'compression: *none' | grep -E 'endpoint:.*(4317|weaver)' >/dev/null || [ -z "$(g $COLLECTOR)" ] || [ -z "$(g '.github/*' | xargs -0 -r grep -s -l 'registry live-check')" ] || echo "no compression: none near a Weaver endpoint"
}
v_attr_08() {  # error.message (MUST), span-event API (SHOULD), dynamic error.type (MUST), exception text in the status description (MUST)
  g $SRC | xargs -0 -r grep -H -s -n -E "${Q}error\.message${Q}" | grep -v -E '\.(get|expect|remove|contains_key)\('  # reads of a wire key and panic texts
  g $SRC | xargs -0 -r grep -H -s -n -E '[.](record_exception|recordException|RecordException|AddException|addEvent|AddEvent|add_event)\(|[.]RecordError\([a-z]*[eE]rr[a-zA-Z]*[,)]'
  g $SRC | xargs -0 -r grep -H -s -n -E "error\.type${Q}?[^#]*(format!|[\$]\"|[^A-Za-z0-9_]f\"|\.format\(|\" *\+ |[\$]\{)"
  g $SRC | xargs -0 -r grep -H -s -n -E '[.]SetStatus\([^)]*(\.Message|\.Error\(\)|[$]")'
  g $SRC ':!*test*' | xargs -0 -r grep -H -s -n -E 'ActivityStatusCode\.Ok|(^|[^A-Za-z])(otel)?codes\.Ok|SpanStatusCode\.OK|trace::Status::Ok' | grep -v -E "$SKIP"  # explicit Ok (SHOULD): success stays unset; never a bare Status::Ok
}
v_attr_09() {  # semconv opt-in env vars only in deployment config; schema processor only with migration; old-key sites
  g ':!external' ':!.agents' ':!.claude' ':!.opencode' ':!*compose*.y*ml' ':!*values*.y*ml' ':!*.env' ':!*Dockerfile*' ':!*[Vv]endor*' ':!*.min.js' ':!*bundle*.js' | xargs -0 -r grep -H -s -n 'OTEL_SEMCONV_'
  g $COLLECTOR | xargs -0 -r grep -s -l -E '^ *schema(/[A-Za-z0-9_-]+)? *:' | while IFS= read -r f; do
    grep -q -E '^ *(receivers|exporters) *:' "$f" || continue  # not a Collector config (vendored semconv YAML)
    grep -q -E '^ *migration *:' "$f" || echo "$f: schema processor without migration"
  done
  if [ -z "${OLD_KEYS:-}" ]; then  # reminder only (stderr): deprecated entries stay forever, so this must not fail the gate
    g $REGISTRY_PATHS | xargs -0 -r grep -s -l -E '^ *deprecated *:' | while IFS= read -r f; do echo "v_attr_09: OLD_KEYS unset; $f has deprecated entries" >&2; done
  fi
  for k in $(echo "${OLD_KEYS:-}" | tr ',' ' '); do  # during a rename: every remaining site of the old key, for review
    g ':!.agents' | xargs -0 -r grep -H -s -n -F "$k" | grep -v -E 'coalesce|renamed_to|deprecated|CHANGELOG'
  done
}
v_attr_20() {  # pre-rename semconv names (the rename table in vocabulary.md)
  L='(^|[^A-Za-z0-9_.])'; B='([^A-Za-z0-9_.(]|$)'
  g ':!.agents' ':!.claude' ':!.opencode' ':!external' ':!*CHANGELOG*' ':!*[Vv]endor*' ':!*node_modules*' ':!*.min.js' ':!*bundle*.js' ':!*.map' ':!*.pb.go' ':!*corpus*' ':!*[Ff]ixture*' ':!*testdata*' ':!*test-data*' ':!*sampleData*' ':!*golden*' ':!*spec*' ':!*test*' | xargs -0 -r grep -I -H -s -n -E "${L}(http\.(method|status_code|url|target|user_agent|flavor)|http\.(client|server)\.duration|net\.(peer|host)\.(name|port)|vcs\.repository\.(ref|change)\.[a-z_]+|process\.cpu\.state|peer\.service|service\.peer\.(name|namespace))${B}" | grep -v -E "$SKIP"
}
v_attr_21() {  # registry release: no removal, no type/unit change, version bumped; fails closed once BASE_REGISTRY is set
  [ -n "${BASE_REGISTRY:-}" ] || { echo "v_attr_21: skipped (no BASE_REGISTRY)" >&2; return 0; }
  W=${WEAVER:-weaver}
  command -v "$W" >/dev/null 2>&1 || { echo "v_attr_21: $W missing"; return 0; }
  command -v jq >/dev/null 2>&1 || { echo "v_attr_21: jq missing"; return 0; }
  t=$(mktemp -d)
  for r in base:"$BASE_REGISTRY" head:"$REGISTRY"; do
    n=${r%%:*}
    "$W" registry resolve -r "${r#*:}" --format json > "$t/$n.raw" 2> "$t/$n.err" && [ -s "$t/$n.raw" ] || { echo "v_attr_21: resolve failed for ${r#*:}"; cat "$t/$n.err"; }
    jq -c '[.. | objects | select(has("name") and (has("type") or has("unit"))) | {name, type, unit}] | unique' "$t/$n.raw" > "$t/$n.json"
  done
  jq -r -n --slurpfile a "$t/base.json" --slurpfile b "$t/head.json" '($b[0] | map({(.name): [.type, .unit]}) | add) as $h | $a[0][] | select($h[.name] != null and $h[.name] != [.type, .unit]) | "type or unit changed: \(.name)"'
  "$W" registry diff -r "$REGISTRY" --baseline-registry "$BASE_REGISTRY" --format json > "$t/diff.json" 2> "$t/diff.err" && [ -s "$t/diff.json" ] || { echo "v_attr_21: diff failed"; cat "$t/diff.err"; }
  jq -r '(.changes[][] | select(.type == "removed") | "removed: \(.name)"), (select(([.changes[][]] | length) > 0 and .head.semconv_version == .baseline.semconv_version) | "registry changed without a version bump")' "$t/diff.json"
  rm -rf "$t"
}
v_sig_01() {  # not in GATES until a doc adopts the marker: exactly one primary-signal declaration per tool doc
  g $TEL_DOCS | xargs -0 -r grep -H -s -c -E '^Primary signal: (event|span)$' | grep -v -E ':1$'
}
v_sig_02() {  # no in-process metric pipeline in short-lived binaries
  g $CLI_PATHS | xargs -0 -r grep -H -s -n -E 'SdkMeterProvider|(^|[^A-Za-z])MeterProvider(Builder)?(\(|::)|PeriodicExportingMetricReader|PeriodicReader|CreateMeterProviderBuilder|(^|[^A-Za-z])(sdk)?metric\.NewMeterProvider\('
}
v_sig_03() {  # id-like keys in Collector connector dimension/attribute lists (processors may delete them, so they are skipped)
  g '*.y*ml' | xargs -0 -r grep -s -l -E '^connectors *:' | tr '\n' '\0' | xargs -0 -r awk 'FNR==1{top="";inb=0} /^[a-z]/{top=$1} top=="connectors:" && /^ *(dimensions|attributes):/{inb=1;ind=match($0,/[^ ]/);next} inb&&/[^ ]/&&match($0,/[^ ]/)<=ind{inb=0} inb&&/(name|key): *"?[A-Za-z0-9_.]*(run[._]?id|attempt|[._]sha|digest|session|instance\.id|installation|user\.|[._]url|[._]path)/{print FILENAME":"FNR":"$0}'
}
v_sig_05() {  # every spanmetrics block has a limit, unit s and resource key attributes (per-file counts)
  g '*.y*ml' '*.md' '*.mdx' | xargs -0 -r grep -s -l -E '^ *span_?metrics(/[A-Za-z0-9_-]+)? *:' | while IFS= read -r f; do
    case $f in *.y*ml) grep -q -E '^connectors *:' "$f" || continue;; esac  # Tempo's processor.span_metrics is not the Collector connector
    n=$(grep -c -E '^ *span_?metrics(/[A-Za-z0-9_-]+)? *:' "$f")
    [ "$(grep -c aggregation_cardinality_limit "$f")" -ge "$n" ] || echo "$f: spanmetrics without aggregation_cardinality_limit"
    [ "$(grep -c -E '^ *unit: *s *$' "$f")" -ge "$n" ] || echo "$f: spanmetrics without unit: s"
    [ "$(grep -c resource_metrics_key_attributes "$f")" -ge "$n" ] || echo "$f: spanmetrics without resource_metrics_key_attributes"
  done
}
v_sig_06() {  # every count/signal_to_metrics attribute has a default_value (per-file counts; coarse)
  g '*.y*ml' '*.md' '*.mdx' | xargs -0 -r grep -s -l -E 'signal_to_metrics|^ *count(/[A-Za-z0-9_-]+)? *:' | while IFS= read -r f; do
    [ "$(grep -c default_value "$f")" -ge "$(grep -c -E '^ *- key:' "$f")" ] || echo "$f: - key: without default_value"
  done
}
v_sig_07() {  # ms-style units on instruments and on telemetry attribute keys
  g $SRC ':!*test*' ':!*bench*' ':!*spec*' | xargs -0 -r grep -H -s -n -i -E "with_?unit\(${Q}(ms|us|ns|milliseconds)${Q}\)|(histogram|counter|gauge|create_[a-z_]+)[A-Za-z0-9]*\(.*unit *[=:] *${Q}(ms|us|ns|milliseconds)${Q}|(histogram|counter|gauge|create_[a-z_]+)\(.*${Q}[a-z0-9_.]*(_ms|_seconds|_milliseconds)${Q}" | grep -v -E 'UnitStep'  # a bare unit: "ms" is a UI or numpy unit, so an instrument call must be on the line
  { g $TEL ':!*.md' ':!*.mdx' ':!*test*' ':!*/gen/*' ':!*.pb.*' ':!*generated*'; g $SRC ':!*test*' ':!*/gen/*' ':!*.pb.*' ':!*generated*' | xargs -0 -r grep -s -l -E 'opentelemetry|OpenTelemetry|otlp|ActivitySource' | tr '\n' '\0'; } | xargs -0 -r grep -H -s -n -E "${Q}([a-z0-9_.]+(_ms|_millis|_milliseconds|_us|_ns|_seconds)|[a-z][A-Za-z0-9]*(Ms|Millis|Milliseconds))${Q}" | grep -v -E 'unix_(ns|nano|us)|json:|ch:"|db:"|yaml:"|zap\.[A-Za-z0-9]+\(|[Ll]ogger\.|(log|slog)\.(Debug|Info|Warn|Error)' | sort -u  # files by name or by import: the OTel code of buildkite-agent sits in internal/artifact, not in a telemetry-named file
}
v_sig_08() {  # interpolated span names; a name a pinned semconv builds from low-cardinality attributes is exempt (SEMNAME)
  { g '*.py' | xargs -0 -r grep -H -s -n -E "start_(as_current_)?span\((f${Q}|[^)]*(\+ |%|\.format\())"
    g '*.ts' '*.tsx' '*.js' '*.jsx' '*.mjs' '*.cjs' | xargs -0 -r grep -H -s -n -E 'start(Active)?Span\((`|[^)]*\+ )'
    g '*.rs' | xargs -0 -r grep -H -s -n -A3 -E '_span!\(|[^_a-z]span!\(|tracer\.start\(|span_builder\(' | grep -E 'format!'
    g '*.go' | xargs -0 -r grep -H -s -n -E '[tT]racer[A-Za-z]*(\([^)]*\))?\.Start\([^,]+, *(fmt\.Sprintf\(|[^")]*[^" ] \+ )'
    g '*.go' ':!*_test.go' | xargs -0 -r grep -H -s -n -B4 -E '[tT]racer[A-Za-z]*(\([^)]*\))?\.Start\([^,]+, *[a-z][A-Za-z0-9]*[,)]' | grep -E 'Sprintf|\+ '  # locator: prints the line that builds the variable name
    g '*.go' ':!*_test.go' | xargs -0 -r grep -H -s -n -E '[sS]pan_?[nN]ame[[:space:]]*:?=[[:space:]]*(fmt\.Sprintf\(|[^=]*" *\+ )'  # name built a statement before Start
    g '*.cs' | xargs -0 -r grep -H -s -n -E 'StartActivity\(\$"|StartActivity\("[^"]*" *\+'
    g '*.java' '*.kt' | xargs -0 -r grep -H -s -n -E 'spanBuilder\(("[^"]*" *\+|String\.format|"[^"]*"\.formatted)'
    g '*telemetry*.py' '*otlp*.py' '*telemetry*.[tj]s' '*otlp*.[tj]s' ':!*test*' ':!*spec*' | xargs -0 -r grep -H -s -n -E "${Q}name${Q} *: *[A-Za-z_][A-Za-z0-9_.]*(\[[^]]*\])? *(,|}|\$)" | grep -v -E ': *[A-Z][A-Z0-9_]+ *[,}]'  # hand-built OTLP JSON: name from a variable; an upper-case constant is a fixed name
  } | grep -v -E "$SEMNAME"
}
v_sig_10() {  # phase duration as a *_seconds attribute, formatted string as an attribute value (Go, in files that import OTel)
  g $SRC ':!*test*' | xargs -0 -r grep -s -l -E 'opentelemetry|OpenTelemetry|otlp|ActivitySource' | tr '\n' '\0' | xargs -0 -r grep -H -s -n -E 'attribute\.(String|Key)\([^)]*Sprintf\([^)]*%[0-9.]*[fd] *[A-Za-z/]+"|attribute\.[A-Za-z0-9]+\([^)]*time\.Since\(.*\)\.Seconds\(\)' | grep -v -E 'lint-allow'
}
v_time_01() {  # telemetry durations from wall-clock subtraction (same line only)
  g ':(icase)*telemetry*.py' ':(icase)*otlp*.py' ':(icase)*[-_/.]otel[-_.]*.py' ':!*test*' | xargs -0 -r grep -H -s -n -E 'time\.time(_ns)?\(\) *-|- *[A-Za-z_.]*time\.time(_ns)?\(\)|datetime\.(now|utcnow)\([^)]*\) *-'
  g ':(icase)*telemetry*.[tj]s' ':(icase)*otlp*.[tj]s' ':(icase)*telemetry*.mjs' ':(icase)*otlp*.mjs' ':(icase)*metrics*.[tj]s' ':(icase)*analytics*.[tj]s' ':!*test*' ':!*spec*' | xargs -0 -r grep -H -s -n -E 'Date\.now\(\) *-|new Date\(\) *-|- *[A-Za-z_.]*Date\.now\(\)'
  g ':(icase)*telemetry*.rs' ':(icase)*otlp*.rs' | xargs -0 -r grep -H -s -n -E 'SystemTime[^;]*(\.elapsed\(|duration_since\()' | grep -v -E 'UNIX_EPOCH'
  g ':(icase)*telemetry*.go' ':(icase)*otlp*.go' ':!*_test.go' | xargs -0 -r grep -H -s -n -E 'Unix(Nano|Milli|Micro)?\(\) *-|\.(Round\(0\)|UTC\(\))\.Sub\('
  g ':(icase)*telemetry*.cs' ':(icase)*otlp*.cs' ':!*Test*' | xargs -0 -r grep -H -s -n -E 'DateTime(Offset)?\.(Utc)?Now *-|\(DateTime(Offset)?\.(Utc)?Now *-|- *[A-Za-z_.]*DateTime(Offset)?\.(Utc)?Now([^A-Za-z]|$)'
}
v_time_02() {  # locator, not in GATES: a converter that sets a start time but never an end time
  g $TEL ':!*.md' ':!*.mdx' ':!*[Mm]etric*' | xargs -0 -r grep -s -l -E '(^|[^A-Za-z_])start_time([^_]|$)|startTimeUnixNano' | tr '\n' '\0' | xargs -0 -r grep -L -E 'end_time|endTimeUnixNano'
}
v_time_04() {  # local time in telemetry construction code
  g $TEL ':!*.md' ':!*.mdx' ':!*test*' | xargs -0 -r grep -H -s -n -E 'Local::now|chrono::Local|datetime\.now\(\)|DateTime\.Now([^U]|$)|toLocale[A-Za-z]*String|time\.Local'
}

GATES="v_attr_01 v_attr_02 v_attr_03 v_attr_04 v_attr_05 v_attr_06 v_attr_08 v_attr_09 v_attr_20 v_attr_21 v_sig_02 v_sig_03 v_sig_05 v_sig_06 v_sig_07 v_sig_08 v_sig_10 v_time_01 v_time_04"
# Not in GATES, run by name: v_sig_01 (until a doc adopts the marker) and v_time_02 (locator, each hit is reviewed).

if [ "${1:-}" = --self-test ]; then  # every check prints on fixtures/lint/bad and stays silent on fixtures/lint/good
  here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 2
  root=$(mktemp -d) || exit 2
  trap 'rm -rf "$root"' EXIT
  bad=0
  for kind in bad good; do  # a throwaway repo per tree: fixtures need not be tracked, and a hidden dir ships as a plain one
    mkdir "$root/$kind" && cp -R "$here/fixtures/lint/$kind/." "$root/$kind/" || exit 2
    [ ! -d "$root/$kind/github" ] || mv "$root/$kind/github" "$root/$kind/.github"
    chmod +x "$root/$kind/bin/weaver"
    git -C "$root/$kind" init -q || exit 2
  done
  for c in $GATES v_sig_01 v_time_02; do
    for kind in bad good; do
      if [ "$c" = v_attr_21 ] && ! command -v jq >/dev/null 2>&1; then echo "did not run: $c (jq absent)"; continue 2; fi
      out=$(cd "$root/$kind" && WEAVER=$PWD/bin/weaver BASE_REGISTRY=baseline REGISTRY=registry && $c 2>/dev/null)
      if [ "$kind" = bad ] && [ -z "$out" ]; then echo "FAIL $c: silent on fixtures/lint/bad"; bad=1
      elif [ "$kind" = good ] && [ -n "$out" ]; then echo "FAIL $c: prints on fixtures/lint/good"; echo "$out"; bad=1; fi
    done
    echo "checked $c"
  done
  [ "$bad" -eq 0 ] && echo "self-test ok" || echo "self-test FAILED"
  exit "$bad"
fi

rc=0
canary() {  # a scope that lists no file makes every check on it silent, which reads as clean
  n=$1; eval "set -- \$$n"
  [ -n "$(g "$@" | tr -d '\0' | head -c 1)" ] || { echo "canary: $n lists nothing; set $n for this layout (the defaults are Rust-only)"; return 1; }
}
canary LIB_PATHS || rc=1
canary CLI_PATHS || rc=1
for c in ${*:-$GATES}; do
  case $c in v_*) command -v "$c" >/dev/null 2>&1 || { echo "unknown check: $c" >&2; exit 2; };; *) echo "usage: sh telemetry-lint.sh [--self-test | v_check...]" >&2; exit 2;; esac
  out=$($c)
  [ -z "$out" ] || { printf '== %s\n%s\n' "$c" "$out"; rc=1; }
done
exit $rc
