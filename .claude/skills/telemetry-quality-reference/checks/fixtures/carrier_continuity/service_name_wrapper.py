#!/usr/bin/env python3
"""Fixture: a wrapper that forwards its own OTEL_SERVICE_NAME into the child."""

import os
import subprocess

child_env = dict(os.environ)
for key in [k for k in child_env if k.startswith("OTEL_EXPORTER_OTLP_") and k.endswith("HEADERS")]:
    del child_env[key]
child_env["OTEL_SERVICE_NAME"] = "wrapper-svc"

subprocess.run(["stubchild"], env=child_env, check=False)  # noqa: S607
