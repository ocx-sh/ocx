#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/explain-basic
# title: Compile the explanation's two-rule document
# description: Push the two-rule document to compile it; the strict rule matches every base, so it is not evaluated here.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >rules.toml <<'TOML'
# region cast
api = 1

[[rule]]
name = "ca-bundle"
mode = "strict"
packages = ["registry.corp.example/infra/ca-bundle:latest"]

  [[rule.when]]
  on = "package:identifier"
  match = "glob"
  values = "*"

[[rule]]
name = "jdk-truststore"
packages = ["registry.corp.example/infra/jdk-truststore:1.0"]

  [[rule.when]]
  on = "package:identifier"
  match = "glob"
  values = "ocx.sh/adoptium/temurin"

  [[rule.when]]
  on = "annotation:org.opencontainers.image.version"
  match = "version"
  values = ">=17"
# endregion cast
TOML
ocx patch push -i "$REGISTRY/d$$r$RANDOM/rules:1.0.0" rules.toml >/dev/null
