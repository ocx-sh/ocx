# shellcheck shell=sh
# Kind: LIB (sourced, POSIX sh: dash, busybox ash, bash 3.2+). No options set, no exit, failures return 0.
# Needs: curl, od (or hexdump, xxd, openssl), tr, sed, mktemp, date.
# Public: otel_begin, otel_end NAME STATUS [KEY=VALUE ...], otel_run NAME COMMAND [ARG ...], otel_emit,
#   otel_state_write FILE, otel_state_read FILE. Internal names start with _telspan_.
# Spec variables read: TRACEPARENT, OTEL_EXPORTER_OTLP_ENDPOINT, OTEL_EXPORTER_OTLP_TRACES_ENDPOINT,
#   OTEL_EXPORTER_OTLP_HEADERS, OTEL_EXPORTER_OTLP_TRACES_HEADERS, OTEL_SERVICE_NAME,
#   OTEL_RESOURCE_ATTRIBUTES, OTEL_SDK_DISABLED, OTEL_TRACES_EXPORTER.
# Own knobs: TELSPAN_MAX_TIME (whole seconds, 1 to 2, default 2), TELSPAN_CONNECT_TIME (1),
#   TELSPAN_IGNORE_ENV=1 (fresh root, the inherited TRACEPARENT is ignored).
# Off: OTEL_SDK_DISABLED equal to true in any letter case, or OTEL_TRACES_EXPORTER equal to none.

_telspan_lc() {
    printf '%s' "$1" | tr '[:upper:]' '[:lower:]'
}

# _telspan_off: succeeds when the kill switch or the exporter selection turns traces off.
_telspan_off() {
    [ "$(_telspan_lc "${OTEL_SDK_DISABLED:-}")" = true ] && return 0
    [ "$(_telspan_lc "${OTEL_TRACES_EXPORTER:-}")" = none ] && return 0
    return 1
}

# _telspan_cap VALUE CAP: VALUE when it is a whole number from 1 to CAP, else CAP.
_telspan_cap() {
    case $1 in
    '' | *[!0-9]*) printf '%s\n' "$2" ;;
    *)
        if [ "${#1}" -le 3 ] && [ "$1" -ge 1 ] && [ "$1" -le "$2" ]; then
            printf '%s\n' "$1"
        else
            printf '%s\n' "$2"
        fi
        ;;
    esac
}

# _telspan_rand_hex BYTES: lowercase hex of BYTES random bytes, no newline.
_telspan_rand_hex() {
    if command -v od >/dev/null 2>&1; then
        od -An -N "$1" -tx1 /dev/urandom | tr -d ' \n'
    elif command -v hexdump >/dev/null 2>&1; then
        hexdump -v -n "$1" -e '1/1 "%02x"' /dev/urandom
    elif command -v xxd >/dev/null 2>&1; then
        xxd -l "$1" -p /dev/urandom | tr -d '\n'
    elif command -v openssl >/dev/null 2>&1; then
        openssl rand -hex "$1" | tr -d '\n'
    else
        return 1
    fi
}

# _telspan_new_id BYTES: 16 for a trace id, 8 for a span id. Lowercase, never all zero.
_telspan_new_id() {
    _telspan_n=0
    while [ "$_telspan_n" -lt 5 ]; do
        _telspan_id=$(_telspan_rand_hex "$1")
        case $_telspan_id in
        '' | *[!0-9a-f]*) ;;
        *[1-9a-f]*)
            if [ "${#_telspan_id}" -eq $(($1 * 2)) ]; then
                printf '%s\n' "$_telspan_id"
                return 0
            fi
            ;;
        esac
        _telspan_n=$((_telspan_n + 1))
    done
    return 1
}

# _telspan_now_ns: Unix time in nanoseconds. busybox and BSD date print no digits for %N, so
# a result shorter than 19 digits means seconds only and is padded.
_telspan_now_ns() {
    _telspan_t=$(date +%s%N 2>/dev/null) || _telspan_t=''
    case $_telspan_t in
    '' | *[!0-9]*) _telspan_t='' ;;
    esac
    if [ "${#_telspan_t}" -lt 19 ]; then
        _telspan_t=$(date +%s)000000000
    fi
    printf '%s\n' "$_telspan_t"
}

# _telspan_tp_parse VALUE: on success sets _telspan_tp_trace, _telspan_tp_span, _telspan_tp_flags.
# Accepts version 00 only, lowercase hex only, and rejects an all-zero trace id or span id.
_telspan_tp_parse() {
    _telspan_tp_trace='' _telspan_tp_span='' _telspan_tp_flags=''
    case $1 in
    00-*-*-*) ;;
    *) return 1 ;;
    esac
    _telspan_v=${1#00-}
    _telspan_t=${_telspan_v%%-*}
    _telspan_v=${_telspan_v#*-}
    _telspan_s=${_telspan_v%%-*}
    _telspan_f=${_telspan_v#*-}
    case $_telspan_f in *-*) return 1 ;; esac
    [ "${#_telspan_t}" -eq 32 ] && [ "${#_telspan_s}" -eq 16 ] && [ "${#_telspan_f}" -eq 2 ] || return 1
    case $_telspan_t$_telspan_s$_telspan_f in *[!0-9a-f]*) return 1 ;; esac
    case $_telspan_t in *[1-9a-f]*) ;; *) return 1 ;; esac
    case $_telspan_s in *[1-9a-f]*) ;; *) return 1 ;; esac
    _telspan_tp_trace=$_telspan_t _telspan_tp_span=$_telspan_s _telspan_tp_flags=$_telspan_f
}

# _telspan_sampled FLAGS: succeeds when the sampled bit (the low bit of the second hex digit) is set.
_telspan_sampled() {
    case ${1#?} in 1 | 3 | 5 | 7 | 9 | b | d | f) return 0 ;; esac
    return 1
}

_telspan_json_str() {
    printf '%s' "$1" | tr -d '[:cntrl:]' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g'
}

# _telspan_kv_json: stdin is one key=value per line, stdout is the comma-joined OTLP attribute objects.
_telspan_kv_json() {
    _telspan_sep=''
    while IFS= read -r _telspan_kv; do
        case $_telspan_kv in
        ?*=*) ;;
        *) continue ;;
        esac
        printf '%s{"key":"%s","value":{"stringValue":"%s"}}' "$_telspan_sep" \
            "$(_telspan_json_str "${_telspan_kv%%=*}")" "$(_telspan_json_str "${_telspan_kv#*=}")"
        _telspan_sep=','
    done
}

# _telspan_curl_cfg: curl config lines on stdout (content type, then the OTLP headers). The config
# reaches curl through stdin (-K -), so no header and no credential is ever in argv.
_telspan_curl_cfg() {
    printf 'header = "Content-Type: application/json"\n'
    printf '%s\n' "${OTEL_EXPORTER_OTLP_TRACES_HEADERS:-${OTEL_EXPORTER_OTLP_HEADERS:-}}" | tr ',' '\n' |
        while IFS= read -r _telspan_h; do
            case $_telspan_h in
            *[\"\\]*) printf 'otel: header skipped, it holds a quote or backslash\n' >&2 ;;
            ?*=*) printf 'header = "%s: %s"\n' "${_telspan_h%%=*}" "${_telspan_h#*=}" ;;
            esac
        done
}

# otel_emit NAME TRACE SPAN PARENT START_NS END_NS STATUS [KEY=VALUE ...]
# STATUS is the OTLP code: 0 unset, 1 ok, 2 error. PARENT may be empty. Always returns 0.
otel_emit() {
    [ -n "${OTEL_EXPORTER_OTLP_TRACES_ENDPOINT:-}${OTEL_EXPORTER_OTLP_ENDPOINT:-}" ] || return 0
    ! _telspan_off || return 0
    command -v curl >/dev/null 2>&1 || {
        printf 'otel: curl not found, span dropped\n' >&2
        return 0
    }
    _telspan_url=${OTEL_EXPORTER_OTLP_TRACES_ENDPOINT:-${OTEL_EXPORTER_OTLP_ENDPOINT%/}/v1/traces}
    _telspan_name=$1 _telspan_tr=$2 _telspan_sp=$3 _telspan_pa=$4 _telspan_t0=$5 _telspan_t1=$6 _telspan_st=$7
    shift 7
    _telspan_parent=''
    [ -z "$_telspan_pa" ] || _telspan_parent=$(printf ',"parentSpanId":"%s"' "$_telspan_pa")
    _telspan_res=$(
        printf 'service.name=%s\n' "${OTEL_SERVICE_NAME:-unknown_service}"
        printf '%s' "${OTEL_RESOURCE_ATTRIBUTES:-}" | tr ',' '\n'
    ) || _telspan_res=''
    _telspan_res=$(printf '%s\n' "$_telspan_res" | _telspan_kv_json)
    _telspan_attrs=$(for _telspan_a in "$@"; do printf '%s\n' "$_telspan_a"; done | _telspan_kv_json)
    _telspan_body=$(printf '{"resourceSpans":[{"resource":{"attributes":[%s]},"scopeSpans":[{"scope":{"name":"telspan-shell"},"spans":[{"traceId":"%s","spanId":"%s"%s,"name":"%s","kind":1,"startTimeUnixNano":"%s","endTimeUnixNano":"%s","attributes":[%s],"status":{"code":%s}}]}]}]}' \
        "$_telspan_res" "$_telspan_tr" "$_telspan_sp" "$_telspan_parent" "$(_telspan_json_str "$_telspan_name")" "$_telspan_t0" "$_telspan_t1" "$_telspan_attrs" "$_telspan_st")
    _telspan_dir=$(mktemp -d "${TMPDIR:-/tmp}/telspan.XXXXXX") || {
        printf 'otel: mktemp failed, span dropped\n' >&2
        return 0
    }
    printf '%s' "$_telspan_body" >"$_telspan_dir/body.json"
    _telspan_rc=0
    _telspan_code=$(_telspan_curl_cfg | curl -s -o /dev/null -w '%{http_code}' -X POST \
        --max-time "$(_telspan_cap "${TELSPAN_MAX_TIME:-}" 2)" \
        --connect-timeout "$(_telspan_cap "${TELSPAN_CONNECT_TIME:-}" 1)" \
        -K - --data-binary @"$_telspan_dir/body.json" "$_telspan_url" 2>/dev/null) || _telspan_rc=$?
    rm -rf "$_telspan_dir"
    case $_telspan_code in
    2??) ;;
    *) printf 'otel: export failed (curl exit %s, http %s), span dropped\n' "$_telspan_rc" "$_telspan_code" >&2 ;;
    esac
    return 0
}

# otel_begin: adopt TRACEPARENT as the parent (or start a trace), mint this span's id, record the
# start, and export TRACEPARENT with this span's id so children parent to it. Off: leaves it alone.
otel_begin() {
    _telspan_parent_tp=${TRACEPARENT:-}
    _telspan_had_tp=${TRACEPARENT+set}
    _telspan_trace='' _telspan_span='' _telspan_parent_id='' _telspan_flags=03
    ! _telspan_off || return 0
    _telspan_in=$_telspan_parent_tp
    [ "${TELSPAN_IGNORE_ENV:-}" != 1 ] || _telspan_in=''
    if _telspan_tp_parse "$_telspan_in"; then
        _telspan_trace=$_telspan_tp_trace _telspan_parent_id=$_telspan_tp_span _telspan_flags=$_telspan_tp_flags
    else
        _telspan_trace=$(_telspan_new_id 16) || _telspan_trace='' # flags 03: sampled + random trace id (W3C Level 2)
    fi
    _telspan_span=$(_telspan_new_id 8) || _telspan_span=''
    _telspan_start_ns=$(_telspan_now_ns)
    if [ -n "$_telspan_trace" ] && [ -n "$_telspan_span" ]; then
        TRACEPARENT="00-$_telspan_trace-$_telspan_span-$_telspan_flags"
        export TRACEPARENT
    fi
    return 0
}

# otel_end NAME STATUS [KEY=VALUE ...]: emit the span begun by otel_begin, restore the caller's TRACEPARENT.
otel_end() {
    _telspan_nm=$1 _telspan_status=$2
    shift 2
    if [ -n "${_telspan_trace:-}" ] && [ -n "${_telspan_span:-}" ] && _telspan_sampled "${_telspan_flags:-}"; then
        otel_emit "$_telspan_nm" "$_telspan_trace" "$_telspan_span" "${_telspan_parent_id:-}" "${_telspan_start_ns:-}" "$(_telspan_now_ns)" "$_telspan_status" "$@"
    fi
    if [ -n "${_telspan_had_tp:-}" ]; then
        TRACEPARENT=${_telspan_parent_tp:-}
        export TRACEPARENT
    else
        unset TRACEPARENT
    fi
    return 0
}

# otel_run NAME COMMAND [ARG ...]: one span around a command, returns the command's status.
otel_run() {
    _telspan_rn=$1
    shift
    otel_begin
    _telspan_rrc=0
    "$@" || _telspan_rrc=$?
    if [ "$_telspan_rrc" -eq 0 ]; then
        otel_end "$_telspan_rn" 1
    else
        otel_end "$_telspan_rn" 2 "process.exit.code=$_telspan_rrc"
    fi
    return "$_telspan_rrc"
}

# otel_state_write FILE / otel_state_read FILE: carry an open span across commands or steps through
# a mode-0600 file (no credential belongs in it). The span is emitted by the process that calls
# otel_end, so an interrupted job leaves its children without a parent.
otel_state_write() {
    (
        umask 077
        rm -f "$1" 2>/dev/null # an existing file keeps its old mode
        printf 'trace=%s\nspan=%s\nparent=%s\nflags=%s\nstart=%s\n' \
            "$_telspan_trace" "$_telspan_span" "$_telspan_parent_id" "$_telspan_flags" "$_telspan_start_ns" >"$1"
    )
}
otel_state_read() {
    [ -r "$1" ] || return 0 # a no-op: the caller's state is left as it was
    while IFS='=' read -r _telspan_k _telspan_v; do
        case $_telspan_k in
        trace) _telspan_trace=$_telspan_v ;;
        span) _telspan_span=$_telspan_v ;;
        parent) _telspan_parent_id=$_telspan_v ;;
        flags) _telspan_flags=$_telspan_v ;;
        start) _telspan_start_ns=$_telspan_v ;;
        esac
    done <"$1"
    _telspan_had_tp=''
    return 0
}
