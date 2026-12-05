#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/move-system-sources
# title: Name rule-set sources in the system tier file
# description: Write the system-tier sources from the guide and check them with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >system-config.toml <<'TOML'
# /etc/ocx/config.toml
# region cast
[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
# endregion cast
TOML

report=$(ocx --format json config test system-config.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
