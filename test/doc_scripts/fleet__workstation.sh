#!/usr/bin/env bash
# state: after:fleet/ci
# doc: fleet/workstation
# title: Write the workstation layer
# description: Write workstation.toml, which extends the organization layer and sets one fact.
set -euo pipefail
cat >workstation.toml <<'TOML'
# region cast
extends = ["registry.corp/ocx/config/org:1"]

[facts]
environment = "workstation"
# endregion cast
TOML

report=$(ocx --format json config test workstation.toml 2>&1)
grep -q '"valid": true' <<<"$report"
