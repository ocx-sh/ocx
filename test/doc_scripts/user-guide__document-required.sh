#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/document-required
# title: Require signatures for a registry
# description: Write the signatures setting from the guide and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >required.toml <<'TOML'
# region cast
[registries."registry.corp"]
signatures = "required"
# endregion cast
TOML

report=$(ocx --format json config test required.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
