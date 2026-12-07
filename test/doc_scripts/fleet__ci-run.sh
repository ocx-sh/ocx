#!/usr/bin/env bash
# state: after:fleet/why
# doc: fleet/ci-run
# title: Sync the CI layer on a runner
# description: Point a runner with no seed at the CI layer through OCX_MANAGED_CONFIG and sync once.
set -euo pipefail

# A runner is another host: its own OCX_HOME, the same registry stand-in, no seed.
runner_home="$SCENARIO_TMP/runner-home"
mkdir -p "$runner_home"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >"$runner_home/config.toml"
# Saved and restored instead of a subshell: shfmt indents a subshell body, and a published region keeps its indentation.
host_home=$OCX_HOME
export OCX_HOME="$runner_home"
# region cast
export OCX_MANAGED_CONFIG=registry.corp/ocx/config/ci:1
ocx config update
# endregion cast
report=$(ocx --format json config update 2>&1)
grep -q '"already_current"' <<<"$report"
report=$(ocx --format json config why 2>&1)
grep -q '"ci"' <<<"$report"
export OCX_HOME=$host_home
unset OCX_MANAGED_CONFIG
if grep -q "\[managed\]" "$runner_home/config.toml"; then false; fi
