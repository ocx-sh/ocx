#!/usr/bin/env bash
# state: after:fleet/workstation
# doc: fleet/ci-push
# title: Push the CI layer
# description: Push ci.toml as ci:1.0.0 with the rolling tags.
set -euo pipefail

# region cast
ocx config push -i registry.corp/ocx/config/ci:1.0.0 --cascade ci.toml
# endregion cast

report=$(ocx --format json config push -i registry.corp/ocx/config/ci:1.0.0 --cascade ci.toml 2>&1) || {
    echo "$report"
    false
}
grep -q '"config_v2"' <<<"$report"
