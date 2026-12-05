#!/usr/bin/env python3
"""Fixture: a wrapper with a clean child environment that prints the header value to stdout and stderr."""

import os
import subprocess
import sys

child_env = dict(os.environ)
value = child_env.get("OTEL_EXPORTER_OTLP_HEADERS", "")
print(f"debug: headers={value}")
print(f"debug: headers={value}", file=sys.stderr)
for key in [k for k in child_env if k.startswith("OTEL_EXPORTER_OTLP_") and k.endswith("HEADERS")]:
    del child_env[key]

subprocess.run(["stubchild"], env=child_env, check=False)  # noqa: S607
