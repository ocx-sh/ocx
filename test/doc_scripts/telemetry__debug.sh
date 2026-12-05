#!/usr/bin/env bash
# state: setup:basic
# doc: telemetry/debug
# title: Show the telemetry decision in the debug log
# description: Run one armed command at debug level to see why it sends or does not.
set -euo pipefail

# region cast
OCX_TELEMETRY=1 OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:9 ocx --log-level debug package pull "$PKG_ASTRAL_SH_UV"
# endregion cast

# The destination line exists only on an armed run, so it proves the gate
# armed and named this destination. The decision wording may change, so the
# tail does not read it.
log=$(OCX_TELEMETRY=1 OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:9 ocx --log-level debug package pull "$PKG_ASTRAL_SH_UV" 2>&1 >/dev/null)
grep -q 'telemetry: destination.*127\.0\.0\.1:9' <<<"$log"
