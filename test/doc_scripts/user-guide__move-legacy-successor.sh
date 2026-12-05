#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/move-legacy-successor
# title: Offer a successor from the legacy flat payload
# description: Write the legacy payload with a successor entry and check it as a legacy package.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >legacy-ber.toml <<'TOML'
# region cast
# legacy-ber.toml: the old flat payload, plus the offer
[registry]
default = "registry.corp"

[[successor]]
source = "registry.corp/ocx/config-v2/leaf-ber:1"
# endregion cast
TOML

report=$(ocx --format json config test --legacy-package legacy-ber.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
