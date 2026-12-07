#!/usr/bin/env bash
# state: after:corp-env/companion-push
# doc: corp-env/rules
# title: Write the rule that applies the CA
# description: One strict rule that applies the CA companion to every package.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >rules.toml <<'TOML'
# region cast
api = 1

[[rule]]
name = "corp-ca"
mode = "strict"
packages = ["registry.corp/ocx/companions/corp-ca:1"]
when = [
  { on = "package:identifier", match = "glob", values = "*" },
]
# endregion cast
TOML

report=$(ocx --format json patch test --rules rules.toml $PKG_NODEJS_NODE 2>&1)
grep -q '"outcome": "matched"' <<<"$report"
