#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-why
# title: See why a host got a value
# description: Seed a host on the leaf layer, then ask ocx config why for one key and for the whole report.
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
extends = ["registry.corp/ocx/config-v2/unit-payments:2"]

[facts]
business_unit = "payments"
site = "ber"
TOML
ocx config push -i registry.corp/ocx/config-v2/leaf-ber:1.0.0 --cascade leaf-ber.toml >/dev/null
export OCX_MANAGED_CONFIG=registry.corp/ocx/config-v2/leaf-ber:1
ocx config update >/dev/null

# region cast
ocx config why registry.default
ocx --format json config why
# endregion cast

report=$(ocx --format json config why)
grep -q '"manifest_digest"' <<<"$report"
grep -q '"business_unit"' <<<"$report"
