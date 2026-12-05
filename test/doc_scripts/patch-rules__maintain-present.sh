#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/maintain-present
# title: Evaluate the optional present-guard rule
# description: Evaluate the rule against a base without the annotation, then push the document to compile it.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >rules.toml <<'TOML'
# region cast
api = 1

[[rule]]
name = "corp-proxy"
mode = "optional"
packages = ["registry.corp/ocx/companions/corp-proxy:1"]

  [[rule.when]]
  on = "annotation:com.corp.flavor"
  match = "present"

  [[rule.unless]]
  on = "annotation:com.corp.flavor"
  match = "literal"
  values = "airgapped"
# endregion cast
TOML

report=$(ocx --format json patch test --rules rules.toml --fact site=ber "$PKG_ASTRAL_SH_UV")
grep -q '"outcome": "not_matched"' <<<"$report"
ocx patch push -i "$REGISTRY/d$$r$RANDOM/rules:1.0.0" rules.toml >/dev/null
