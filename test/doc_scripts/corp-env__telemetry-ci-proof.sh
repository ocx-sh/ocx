#!/usr/bin/env bash
# state: after:corp-env/telemetry-ci
# doc: corp-env/telemetry-ci-proof
# title: Check Deno on a CI runner
# description: Read the telemetry variable through ocx exec and list what patches Deno on the runner.
set -euo pipefail
cd "$SCENARIO_TMP/oss-app"

# region cast
ocx exec -- printenv OTEL_DENO
ocx patch why $PKG_DENOLAND_DENO
# endregion cast

report=$(ocx --format json patch why $PKG_DENOLAND_DENO 2>&1)
grep -q 'OTEL_DENO' <<<"$report"
grep -q 'OTEL_EXPORTER_OTLP_ENDPOINT' <<<"$report"
grep -q '"deno-otel"' <<<"$report"
grep -q 'DENO_CERT' <<<"$report"

unset OCX_MANAGED_CONFIG
export OCX_HOME="$HOST_OCX_HOME"
unset HOST_OCX_HOME
