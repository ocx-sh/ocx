#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-org
# title: Validate the organization config layer
# description: Write the organization layer from the guide and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >org.toml <<'TOML'
# org.toml
# region cast
requires = { ocx = ">=0.7.0" }

[registry]
default = "registry.corp"

[mirrors]
"ghcr.io" = "https://ghcr.corp.example.com"
# endregion cast
TOML

report=$(ocx --format json config test org.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
