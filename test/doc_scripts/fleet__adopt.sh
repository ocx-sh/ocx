#!/usr/bin/env bash
# state: after:fleet/workstation-push
# doc: fleet/adopt
# title: Adopt the workstation layer
# description: Adopt the workstation layer on this host with ocx config setup.
set -euo pipefail

# region cast
ocx config setup --managed-config registry.corp/ocx/config/workstation:1
# endregion cast

grep -q '\[managed\]' "$OCX_HOME/config.toml"
report=$(ocx --format json config setup 2>&1)
grep -q 'already_adopted' <<<"$report"
