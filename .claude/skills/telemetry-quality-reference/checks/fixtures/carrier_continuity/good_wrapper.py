#!/usr/bin/env python3
"""Fixture: a wrapper that follows the carrier contract.

It builds a per-child copy of the environment, never edits its own, keeps the
context, drops exporter headers, and honours EXAMPLE_TRACE_IGNORE_ENV. The flags
let the self-test turn each behaviour into a defect.

  --emit-span  pass a fresh parent span id (the tool traces)
  --no-ignore  do not honour the ignore switch
  --lowercase  also write a lower-case traceparent key
  --no-spawn   run no child
"""

import os
import secrets
import subprocess
import sys

flags = set(sys.argv[1:])
child_env = dict(os.environ)
for key in [k for k in child_env if k.startswith("OTEL_EXPORTER_OTLP_") and k.endswith("HEADERS")]:
    del child_env[key]

ignored = os.environ.get("EXAMPLE_TRACE_IGNORE_ENV") == "1" and "--no-ignore" not in flags
parent = child_env.get("TRACEPARENT", "")
if ignored or "--emit-span" in flags or not parent:
    version, trace, span, tail = [*parent.split("-"), "00", "", "", "01"][:4]
    if ignored or not trace:
        trace = secrets.token_hex(16)
    span = secrets.token_hex(8)
    child_env["TRACEPARENT"] = f"00-{trace}-{span}-{tail or '01'}"
if "--lowercase" in flags:
    child_env["traceparent"] = child_env["TRACEPARENT"]

if "--no-spawn" not in flags:
    subprocess.run(["stubchild"], env=child_env, check=False)  # noqa: S607
