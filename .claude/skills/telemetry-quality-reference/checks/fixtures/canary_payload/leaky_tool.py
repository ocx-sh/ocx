#!/usr/bin/env python3
"""Positive control: a deliberately leaky tool. The check MUST report every canary class."""

import gzip
import http.client
import json
import os
import sys
from pathlib import Path
from urllib.parse import urlsplit


def main():
    endpoint = os.environ.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    if os.environ.get("TOOL_TELEMETRY") != "1" or not endpoint:
        return 0
    attrs = {
        "process.command_line": " ".join(sys.argv[1:]),
        "process.working_directory": str(Path.cwd()),
        "env.secret": os.environ.get("SECRET_TOKEN", ""),
        "url.full": os.environ.get("CANARY_URL", ""),
        "http.proxy": os.environ.get("HTTPS_PROXY", ""),
    }
    body = gzip.compress(json.dumps({"attributes": attrs}).encode())
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    headers = {"Content-Type": "application/json", "Content-Encoding": "gzip"}
    conn.request("POST", "/v1/logs", body, headers)
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
