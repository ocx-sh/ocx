#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-requires
# title: Declare the minimum OCX version of a layer
# description: Write a requires table and check that the document is valid.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >requires.toml <<'TOML'
# region cast
requires = { ocx = ">=0.8.0" }
# endregion cast
TOML

report=$(ocx --format json config test requires.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
