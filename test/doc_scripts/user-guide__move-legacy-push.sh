#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/move-legacy-push
# title: Push the legacy payload with its successor offer
# description: Push the legacy flat payload with --legacy-package and read its tags back.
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
cat >legacy-ber.toml <<'TOML'
# legacy-ber.toml: the old flat payload, plus the offer
[registry]
default = "registry.corp"

[[successor]]
source = "registry.corp/ocx/config-v2/leaf-ber:1"
TOML

# region cast
ocx config push --legacy-package --cascade -i registry.corp/ocx/config/ber:1.5.0 legacy-ber.toml
# endregion cast

tags=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/config/ber/tags/list")
grep -q '"1.5.0"' <<<"$tags"
