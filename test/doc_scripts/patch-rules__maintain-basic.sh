#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/maintain-basic
# title: Evaluate the maintainer's first rule document
# description: Evaluate the rule against a base it does not match, then push the document to compile it.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >rules.toml <<'TOML'
# region cast
api = 1

[[rule]]
name = "temurin-cacerts"
mode = "strict"
packages = ["registry.corp/ocx/companions/temurin-cacerts:2"]

  [[rule.when]]
  on = "package:identifier"
  match = "glob"
  values = "*/temurin"

  [[rule.when]]
  on = "annotation:org.opencontainers.image.version"
  match = "version"
  values = ["17", ">=21 <25"]

  [[rule.when]]
  on = "fact:site"
  match = "present"

  [[rule.unless]]
  on = "fact:site"
  match = "literal"
  values = ["lab", "sandbox"]
# endregion cast
TOML

report=$(ocx --format json patch test --rules rules.toml --fact site=ber "$PKG_ASTRAL_SH_UV")
grep -q '"outcome": "not_matched"' <<<"$report"
ocx patch push -i "$REGISTRY/d$$r$RANDOM/rules:1.0.0" rules.toml >/dev/null
