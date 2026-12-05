#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-unit
# title: Validate a unit layer that extends the organization
# description: Publish the organization layer, then check the unit layer that extends it.
set -euo pipefail
cd "$SCENARIO_TMP"

# The example host stands in for the test registry: reads follow [mirrors], pushes go through the wrapper.
P="d$$r$RANDOM"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >>"$OCX_HOME/config.toml"
ocx() {
    local a=() x
    for x in "$@"; do a+=("${x//registry.corp\//$REGISTRY/$P/}"); done
    command ocx "${a[@]}"
}
cat >org.toml <<'TOML'
# org.toml
requires = { ocx = ">=0.7.0" }

[registry]
default = "registry.corp"

[mirrors]
"ghcr.io" = "https://ghcr.corp.example.com"
TOML
ocx config push -i registry.corp/ocx/config-v2/org:1.0.0 --cascade org.toml >/dev/null
cat >unit-payments.toml <<'TOML'
# unit-payments.toml
# region cast
extends = ["registry.corp/ocx/config-v2/org:1"]

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
# endregion cast
TOML

report=$(ocx --format json config test unit-payments.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
