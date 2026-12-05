#!/usr/bin/env python3
"""Fixture: a wrapper that forwards an exporter header key with a value that is not the canary."""

import os
import subprocess

child_env = dict(os.environ)
for key in [k for k in child_env if k.startswith("OTEL_EXPORTER_OTLP_") and k.endswith("HEADERS")]:
    del child_env[key]
child_env["OTEL_EXPORTER_OTLP_HEADERS"] = "x-other=value"

subprocess.run(["stubchild"], env=child_env, check=False)  # noqa: S607
