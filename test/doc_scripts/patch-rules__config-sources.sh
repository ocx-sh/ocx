#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/config-sources
# title: Name the facts and rule-set sources of a host
# description: Write the host config with facts and sources and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >config.toml <<'TOML'
# region cast
[facts]
site = "ber"
business_unit = "payments"

[patches]
sources = [
  "registry.corp/ocx/patches/org:1",
  "registry.corp/ocx/patches/payments:1",
]
# endregion cast
TOML

report=$(ocx --format json config test config.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
