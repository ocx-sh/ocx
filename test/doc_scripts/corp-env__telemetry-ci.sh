#!/usr/bin/env bash
# state: after:corp-env/telemetry-workstation
# doc: corp-env/telemetry-ci
# title: Set up the CI runner
# description: Sync the CI layer on a fresh runner and fetch the locked tools with their companions.
set -euo pipefail
cd "$SCENARIO_TMP/oss-app"

# A fresh runner: its own OCX_HOME with the registry stand-in, no seed.
# Exported for the next step, which restores the host home from it.
export HOST_OCX_HOME="$OCX_HOME"
runner_home="$SCENARIO_TMP/runner-home-ci"
mkdir -p "$runner_home"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >"$runner_home/config.toml"
export OCX_HOME="$runner_home"

# region cast
export OCX_MANAGED_CONFIG=registry.corp/ocx/config/ci:1
ocx config update
ocx pull
# endregion cast
