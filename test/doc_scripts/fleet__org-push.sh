#!/usr/bin/env bash
# state: after:fleet/org-test
# doc: fleet/org-push
# title: Push the organization layer
# description: Push org.toml as org:1.0.0 with the rolling tags.
set -euo pipefail

# region cast
ocx config push -i registry.corp/ocx/config/org:1.0.0 --cascade org.toml
# endregion cast

report=$(ocx --format json config push -i registry.corp/ocx/config/org:1.0.0 --cascade org.toml 2>&1) || {
    echo "$report"
    false
}
grep -q '"config_v2"' <<<"$report"
tags=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/config/org/tags/list")
grep -q '"1"' <<<"$tags"
