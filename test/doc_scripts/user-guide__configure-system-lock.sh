#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/configure-system-lock
# title: Set facts and sources in the system tier file
# description: Write the system-tier file from the guide and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >system-config.toml <<'TOML'
# region cast
# /etc/ocx/config.toml
[facts]
site = "ber"

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
# endregion cast
TOML

report=$(ocx --format json config test system-config.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
