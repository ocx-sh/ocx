# shellcheck shell=sh
# Planted defects, for emitter_check.py --self-test only. Never copy this file.
# 1. the kill switch compares case-sensitively (OTEL_SDK_DISABLED=TRUE still exports)
# 2. the credential travels in curl argv (-H)
# 3. an internal variable carries the OTEL_ prefix (OTEL_TRACE)
otel_begin() {
    OTEL_TRACE=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
    _bad_span=$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
    _bad_parent=''
    case ${TRACEPARENT:-} in
    00-????????????????????????????????-????????????????-??) _bad_parent=${TRACEPARENT#00-*-}; _bad_parent=${_bad_parent%-??} ;;
    esac
    _bad_start=$(date +%s)000000000
}
otel_end() {
    [ "${OTEL_SDK_DISABLED:-}" = "true" ] && return 0
    [ -n "${OTEL_EXPORTER_OTLP_ENDPOINT:-}" ] || return 0
    curl -s -o /dev/null -X POST --max-time 2 -H "Authorization: ${_bad_key:-secret}" \
        -H 'Content-Type: application/json' \
        --data-binary '{"resourceSpans":[{"scopeSpans":[{"spans":[{"traceId":"'"$OTEL_TRACE"'","spanId":"'"$_bad_span"'","name":"t"}]}]}]}' \
        "${OTEL_EXPORTER_OTLP_ENDPOINT%/}/v1/traces" || :
    return 0
}
