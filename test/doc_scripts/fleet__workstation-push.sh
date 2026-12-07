#!/usr/bin/env bash
# state: after:fleet/ci-push
# doc: fleet/workstation-push
# title: Push the workstation layer
# description: Push workstation.toml as workstation:1.0.0 with the rolling tags.
set -euo pipefail

# region cast
ocx config push -i registry.corp/ocx/config/workstation:1.0.0 --cascade workstation.toml
# endregion cast

report=$(ocx --format json config push -i registry.corp/ocx/config/workstation:1.0.0 --cascade workstation.toml 2>&1) || {
    echo "$report"
    false
}
grep -q '"config_v2"' <<<"$report"
