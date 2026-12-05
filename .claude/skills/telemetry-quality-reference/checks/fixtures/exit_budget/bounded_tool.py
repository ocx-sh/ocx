"""Planted-good tool: telemetry bounded by one deadline, stdout and exit code unchanged."""

import os
import socket
import sys
import time

print("result: 42")
if os.environ.get("SAMPLE_TELEMETRY") == "1" and os.environ.get("OTEL_EXPORTER_OTLP_ENDPOINT"):
    host, _, port = os.environ["OTEL_EXPORTER_OTLP_ENDPOINT"].removeprefix("http://").partition(":")
    deadline = time.monotonic() + 0.1  # one deadline, computed once
    try:
        with socket.create_connection((host, int(port)), timeout=0.1) as conn:
            conn.settimeout(max(deadline - time.monotonic(), 0.001))
            conn.sendall(b"POST /v1/traces HTTP/1.1\r\n\r\n")
            conn.recv(1)
    except OSError:
        pass  # telemetry never changes the exit path
sys.exit(0)
