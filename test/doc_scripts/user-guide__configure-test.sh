#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/configure-test
# title: Check a config file before adopting it
# description: Write a config file with facts and run ocx config test on it.
set -euo pipefail
cd "$SCENARIO_TMP"
printf '[facts]\nsite = "ber"\n' >config.toml

# region cast
ocx config test ./config.toml
# endregion cast

report=$(ocx --format json config test ./config.toml)
grep -q '"valid": true' <<<"$report"
