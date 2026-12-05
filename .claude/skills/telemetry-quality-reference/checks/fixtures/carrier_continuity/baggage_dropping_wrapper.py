#!/usr/bin/env python3
"""Fixture: a wrapper that keeps TRACEPARENT but drops BAGGAGE and OTEL_RESOURCE_ATTRIBUTES."""

import os
import subprocess

child_env = dict(os.environ)
for key in [k for k in child_env if k.startswith("OTEL_EXPORTER_OTLP_") and k.endswith("HEADERS")]:
    del child_env[key]
child_env.pop("BAGGAGE", None)
child_env.pop("OTEL_RESOURCE_ATTRIBUTES", None)

subprocess.run(["stubchild"], env=child_env, check=False)  # noqa: S607
