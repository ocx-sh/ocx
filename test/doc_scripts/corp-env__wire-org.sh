#!/usr/bin/env bash
# state: after:corp-env/rules-push
# doc: corp-env/wire-org
# title: Name the rule set in the organization layer
# description: Add a patches section with the rule set as a source to org.toml.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >org.toml <<'TOML'
# region cast
extra_ca_certs = "corp-ca.pem"

[requires]
ocx = ">=0.7.0"

[patches]
sources = ["registry.corp/ocx/patches/corp:1"]

[telemetry]
enabled = true
endpoint = "https://otel.corp.example.com"
# endregion cast
TOML

report=$(ocx --format json config test org.toml 2>&1)
grep -q '"valid": true' <<<"$report"
