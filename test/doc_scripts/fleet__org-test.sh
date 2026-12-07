#!/usr/bin/env bash
# state: after:fleet/org
# doc: fleet/org-test
# title: Check the organization layer
# description: Validate org.toml locally before it is pushed.
set -euo pipefail

# org.toml names no registry, so a plain home shows the command as a reader's host sees it.
# The harness home carries the registry stand-in and its plain-HTTP allowance, which the report would list.
# Saved and restored instead of a subshell: shfmt indents a subshell body, and a published region keeps its indentation.
host_home=$OCX_HOME host_insecure=$OCX_INSECURE_REGISTRIES
export OCX_HOME="$SCENARIO_TMP/plain-home"
unset OCX_INSECURE_REGISTRIES
# region cast
ocx config test org.toml
# endregion cast
export OCX_HOME=$host_home OCX_INSECURE_REGISTRIES=$host_insecure

report=$(ocx --format json config test org.toml 2>&1)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
