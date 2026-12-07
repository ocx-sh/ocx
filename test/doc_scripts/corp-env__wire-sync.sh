#!/usr/bin/env bash
# state: after:corp-env/wire-push
# doc: corp-env/wire-sync
# title: Pick up the new layer
# description: Update the managed config on the workstation, which also pins the rule set the layer names.
set -euo pipefail

# region cast
ocx config update
# endregion cast

# config update already admitted the rule set: a following sync finds nothing to move.
report=$(ocx --format json patch sync 2>&1)
grep -q 'ocx/patches/corp:1' <<<"$report"
grep -q '"unchanged"' <<<"$report"
