#!/usr/bin/env bash
# state: after:corp-env/wire-org
# doc: corp-env/wire-push
# title: Push the new organization layer
# description: Push org.toml as org:1.1.0 with the rolling tags.
set -euo pipefail

# region cast
ocx config push -i registry.corp/ocx/config/org:1.1.0 --cascade org.toml
# endregion cast

report=$(ocx --format json config push -i registry.corp/ocx/config/org:1.1.0 --cascade org.toml 2>&1)
grep -q '"config_v2"' <<<"$report"
