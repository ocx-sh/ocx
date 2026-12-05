#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/configure-sources
# title: Name the rule-set sources of a host
# description: Write a patches sources table and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >config.toml <<'TOML'
# region cast
[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
# endregion cast
TOML

report=$(ocx --format json config test config.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
