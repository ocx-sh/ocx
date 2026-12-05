#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/config-v2-conflict
# title: Two units extending one base at different versions are refused
# description: Push a leaf whose units extend org:1 and org:2 and read the config_chain_conflict refusal.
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
ocx config push -i registry.corp/ocx/config-v2/org:2.0.0 --cascade org.toml >/dev/null
cat >unit-payments.toml <<'TOML'
# unit-payments.toml
extends = ["registry.corp/ocx/config-v2/org:1"]

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]
TOML
ocx config push -i registry.corp/ocx/config-v2/unit-payments:2.0.0 --cascade unit-payments.toml >/dev/null
printf 'extends = ["registry.corp/ocx/config-v2/org:2"]\n' >unit-risk.toml
ocx config push -i registry.corp/ocx/config-v2/unit-risk:1.0.0 --cascade unit-risk.toml >/dev/null
cat >leaf-ber.toml <<'TOML'
# region cast
# leaf-ber.toml: unit-payments extends org:1, unit-risk extends org:2
extends = [
  "registry.corp/ocx/config-v2/unit-payments:2",
  "registry.corp/ocx/config-v2/unit-risk:1",
]
# endregion cast
TOML

rc=0
out=$(ocx --format json config push -i registry.corp/ocx/config-v2/leaf-ber:1.0.0 --cascade leaf-ber.toml 2>&1) || rc=$?
[ "$rc" -eq 65 ]
grep -q config_chain_conflict <<<"$out"
