#!/usr/bin/env bash
# state: after:corp-env/telemetry-rules-push
# doc: corp-env/telemetry-workstation
# title: Check Deno on the workstation
# description: Pin the new rule set on the workstation and list what patches Deno there.
set -euo pipefail

# region cast
ocx patch sync
ocx patch why $PKG_DENOLAND_DENO
# endregion cast

report=$(ocx --format json patch why $PKG_DENOLAND_DENO 2>&1)
grep -q 'DENO_CERT' <<<"$report"
if grep -q 'OTEL_DENO' <<<"$report"; then false; fi
