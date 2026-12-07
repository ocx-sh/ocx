#!/usr/bin/env bash
# state: after:corp-env/telemetry-push
# doc: corp-env/telemetry-rules
# title: Add the telemetry rule
# description: Add a second rule that applies the telemetry companion to Deno on CI runners only.
set -euo pipefail
cd "$SCENARIO_TMP"
# Unquoted: the Deno glob carries the per-test repository prefix. Nothing else in the file holds a dollar sign.
cat >rules.toml <<TOML
# region cast
api = 1

[[rule]]
name = "corp-ca"
mode = "strict"
packages = ["registry.corp/ocx/companions/corp-ca:1"]
when = [
  { on = "package:identifier", match = "glob", values = "*" },
]

[[rule]]
name = "deno-otel"
mode = "optional"
packages = ["registry.corp/ocx/companions/deno-otel:1"]
when = [
  { on = "package:identifier", match = "glob", values = "*/$REPO_DENOLAND_DENO" },
  { on = "fact:environment", match = "literal", values = "ci" },
]
# endregion cast
TOML

report=$(ocx --format json patch test --rules rules.toml --fact environment=ci $PKG_DENOLAND_DENO 2>&1)
grep -q '"deno-otel"' <<<"$report"
report=$(ocx --format json patch test --rules rules.toml --fact environment=workstation $PKG_DENOLAND_DENO 2>&1)
grep -q '"not_matched"' <<<"$report"
