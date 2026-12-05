#!/usr/bin/env python3
"""Fixture tool that exports only allow-listed attributes, gzip encoded."""

import gzip
import http.client
import json
import os
import sys
from urllib.parse import urlsplit


def main():
    endpoint = os.environ.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    if os.environ.get("TOOL_TELEMETRY") != "1" or not endpoint:
        return 0
    attrs = {"service.version": "1.0.0", "os.type": "linux", "example.command.name": "fetch"}
    body = gzip.compress(json.dumps({"attributes": attrs}).encode())
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    headers = {"Content-Type": "application/json", "Content-Encoding": "gzip"}
    conn.request("POST", "/v1/logs", body, headers)
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
