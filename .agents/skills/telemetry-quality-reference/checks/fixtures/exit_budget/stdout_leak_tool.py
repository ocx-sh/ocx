"""Planted-bad tool: fast, but writes a telemetry status line to stdout when armed."""

import os
import sys

print("result: 42")
if os.environ.get("SAMPLE_TELEMETRY") == "1" and os.environ.get("OTEL_EXPORTER_OTLP_ENDPOINT"):
    print("telemetry: export failed")
sys.exit(0)
