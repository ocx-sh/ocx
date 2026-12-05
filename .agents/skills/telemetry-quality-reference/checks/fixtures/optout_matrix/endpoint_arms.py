#!/usr/bin/env python3
"""Fixture tool that arms on an endpoint variable alone (violates TEL-USE-07)."""

import http.client
import os
import sys
from urllib.parse import urlsplit


def main():
    env = os.environ
    off = env.get("DO_NOT_TRACK", "").strip().lower() in {"1", "true", "yes", "on"}
    off = off or env.get("OTEL_SDK_DISABLED", "").lower() == "true"
    value = env.get("TOOL_TELEMETRY", "")
    endpoint = env.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    if off or value in {"0", "off"} or not endpoint:
        return 0
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    conn.request("POST", "/v1/logs", "{}", {"Content-Type": "application/json"})
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
