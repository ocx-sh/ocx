"""Planted-bad tool: waits for the endpoint's answer with a 2 s read (a simple-processor shape)."""

import os
import socket
import sys

print("result: 42")
if os.environ.get("SAMPLE_TELEMETRY") == "1" and os.environ.get("OTEL_EXPORTER_OTLP_ENDPOINT"):
    host, _, port = os.environ["OTEL_EXPORTER_OTLP_ENDPOINT"].removeprefix("http://").partition(":")
    try:
        with socket.create_connection((host, int(port)), timeout=5) as conn:
            conn.settimeout(2)
            conn.sendall(b"POST /v1/traces HTTP/1.1\r\n\r\n")
            conn.recv(1)
    except OSError:
        pass
sys.exit(0)
