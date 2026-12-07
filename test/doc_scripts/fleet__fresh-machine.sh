#!/usr/bin/env bash
# state: after:fleet/workstation-push
# doc: fleet/fresh-machine
# title: Adopt the workstation layer on a fresh machine
# description: Seed the workstation layer from ocx self setup, right after the binary download.
set -euo pipefail

# A fresh machine is another host: its own OCX_HOME and HOME, the same registry stand-in, no seed.
fresh=$SCENARIO_TMP/fresh-machine
mkdir -p "$fresh/ocx" "$fresh/home"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >"$fresh/ocx/config.toml"
# Saved and restored instead of a subshell: shfmt indents a subshell body, and a published region keeps its indentation.
host_home=$OCX_HOME
host_user_home=$HOME
export OCX_HOME="$fresh/ocx" HOME="$fresh/home"
# The setup:corp-fleet provider published a stand-in ocx/cli release for the bootstrap seam.
export __OCX_TESTING_SELF_IMAGE="$REGISTRY/$REPO_SELF"

# region cast
ocx self setup --managed-config registry.corp/ocx/config/workstation:1 --no-modify-path
# endregion cast

grep -q '\[managed\]' "$OCX_HOME/config.toml"
report=$(ocx --format json config why 2>&1)
grep -q '"workstation"' <<<"$report"
unset __OCX_TESTING_SELF_IMAGE
export OCX_HOME=$host_home HOME=$host_user_home
if grep -q "\[managed\]" "$OCX_HOME/config.toml"; then false; fi
