#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/configure-facts
# title: Describe a host with facts
# description: Write a facts table and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >config.toml <<'TOML'
# region cast
[facts]
business_unit = "payments"
site = "ber"
# endregion cast
TOML

report=$(ocx --format json config test config.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
