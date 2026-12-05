#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-leaf
# title: Validate a leaf layer that extends a unit
# description: Publish the organization and unit layers, then check the leaf layer that extends them.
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
extends = ["registry.corp/ocx/config-v2/org:1"]

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
TOML
ocx config push -i registry.corp/ocx/config-v2/unit-payments:2.0.0 --cascade unit-payments.toml >/dev/null
cat >leaf-ber.toml <<'TOML'
# leaf-ber.toml
# region cast
extends = ["registry.corp/ocx/config-v2/unit-payments:2"]

[facts]
business_unit = "payments"
site = "ber"
# endregion cast
TOML

report=$(ocx --format json config test leaf-ber.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
