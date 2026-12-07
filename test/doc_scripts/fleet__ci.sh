#!/usr/bin/env bash
# state: after:fleet/org-push
# doc: fleet/ci
# title: Write the CI layer
# description: Write ci.toml, which extends the organization layer and sets one fact.
set -euo pipefail
cat >ci.toml <<'TOML'
# region cast
extends = ["registry.corp/ocx/config/org:1"]

[facts]
environment = "ci"
# endregion cast
TOML

report=$(ocx --format json config test ci.toml 2>&1) || {
    echo "$report"
    false
}
grep -q '"valid": true' <<<"$report"
