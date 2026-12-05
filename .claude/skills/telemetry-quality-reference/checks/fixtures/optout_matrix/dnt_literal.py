#!/usr/bin/env python3
"""Fixture tool that reads DO_NOT_TRACK as the literal 1 only (violates TEL-USE-05)."""

import http.client
import os
import sys
from urllib.parse import urlsplit


def main():
    env = os.environ
    if env.get("DO_NOT_TRACK") == "1" or env.get("TOOL_TELEMETRY") != "1":
        return 0
    endpoint = env.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    if not endpoint:
        return 0
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    conn.request("POST", "/v1/logs", "{}", {"Content-Type": "application/json"})
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
