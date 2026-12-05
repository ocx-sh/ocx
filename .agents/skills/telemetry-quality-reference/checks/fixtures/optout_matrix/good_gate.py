#!/usr/bin/env python3
"""Fixture tool with a correct consent gate: off sources win, nothing arms without a switch."""

import http.client
import json
import os
import sys
import uuid
from pathlib import Path
from urllib.parse import urlsplit

NO_OPINION = {"", "0", "false", "no", "off"}


def is_off(env):
    dnt = env.get("DO_NOT_TRACK", "").strip().lower()
    if dnt not in NO_OPINION:
        return True
    if env.get("OTEL_SDK_DISABLED", "").strip().lower() in {"true", "1", "yes", "on"}:
        return True
    return any(
        env.get(f"OTEL_{s}_EXPORTER", "").strip().lower() == "none"
        for s in ("LOGS", "TRACES", "METRICS")
    )


def main():
    env = os.environ
    if is_off(env):
        return 0
    value = env.get("TOOL_TELEMETRY")
    if value is None:
        return 0
    if value.strip().lower() not in {"1", "on", "true", "log"}:
        if value.strip():
            print("warning: TOOL_TELEMETRY has an unrecognised value", file=sys.stderr)
        return 0
    payload = {"service.instance.id": str(uuid.uuid4()), "ci": bool(env.get("CI"))}
    if value.strip().lower() == "log":
        print(json.dumps(payload), file=sys.stderr)
        return 0
    endpoint = env.get("OTEL_EXPORTER_OTLP_ENDPOINT")
    if not endpoint:
        return 0
    if not env.get("CI"):
        id_file = Path(env["HOME"]) / ".local" / "state" / "tool" / "installation-id"
        id_file.parent.mkdir(parents=True, exist_ok=True)
        id_file.write_text(str(uuid.uuid4()))
    parts = urlsplit(endpoint)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=2)
    conn.request("POST", "/v1/logs", json.dumps(payload), {"Content-Type": "application/json"})
    conn.getresponse().read()
    return 0


if __name__ == "__main__":
    sys.exit(main())
