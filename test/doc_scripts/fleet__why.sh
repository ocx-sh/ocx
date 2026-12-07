#!/usr/bin/env bash
# state: after:fleet/adopt
# doc: fleet/why
# title: See which layer decided a key
# description: Ask ocx config why where each key of the adopted host came from.
set -euo pipefail

# region cast
ocx config why telemetry.endpoint
# endregion cast

report=$(ocx --format json config why 2>&1)
grep -q '"environment"' <<<"$report"
grep -q '"workstation"' <<<"$report"
