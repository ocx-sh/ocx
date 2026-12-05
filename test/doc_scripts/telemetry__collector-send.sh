#!/usr/bin/env bash
# state: setup:basic
# doc: telemetry/collector-send
# title: Send the first usage record to a local collector
# description: Arm one command with the collector's loopback address.
set -euo pipefail

# region cast
OCX_TELEMETRY=1 OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318 ocx package pull "$PKG_ASTRAL_SH_UV"
# endregion cast
