#!/usr/bin/env python3
"""Fixture tool that arms trace export on a valid TRACEPARENT plus an endpoint (violates TEL-USE-17)."""

import http.client
import os
import sys
from urllib.parse import urlsplit


def main():
    env = os.environ
    off = env.get("DO_NOT_TRACK", "").strip().lower() in {"1", "true", "yes", "on"}
    off = off or env.get("OTEL_SDK_DISABLED", "").lower() == "true"
    endpoint = env.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    armed = env.get("TOOL_TELEMETRY") == "1" or bool(env.get("TRACEPARENT"))
    if off or not armed or not endpoint:
        return 0
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    conn.request("POST", "/v1/traces", "{}", {"Content-Type": "application/json"})
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
