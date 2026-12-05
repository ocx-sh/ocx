#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-push
# title: Push a chain of config layers, bases first
# description: Push the organization, unit and leaf layers with --cascade and read their rolling tags back.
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
cat >unit-payments.toml <<'TOML'
# unit-payments.toml
extends = ["registry.corp/ocx/config-v2/org:1"]

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
TOML
cat >leaf-ber.toml <<'TOML'
# leaf-ber.toml
extends = ["registry.corp/ocx/config-v2/unit-payments:2"]

[facts]
business_unit = "payments"
site = "ber"
TOML

# region cast
ocx config push -i registry.corp/ocx/config-v2/org:1.0.0 --cascade org.toml
ocx config push -i registry.corp/ocx/config-v2/unit-payments:2.0.0 --cascade unit-payments.toml
ocx config push -i registry.corp/ocx/config-v2/leaf-ber:1.0.0 --cascade leaf-ber.toml
# endregion cast

tags() { curl -fsS "http://$REGISTRY/v2/$P/ocx/config-v2/$1/tags/list"; }
grep -q '"1"' <<<"$(tags org)"
grep -q '"2"' <<<"$(tags unit-payments)"
grep -q '"1"' <<<"$(tags leaf-ber)"
