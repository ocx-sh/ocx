#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/maintain-script-body
# title: Run the matcher script body
# description: Evaluate a rule whose script is the body from the guide and read the script's reason from the report.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >jdk_proxy.star <<'TOML'
# region cast
def match(ctx):
    ver = parse_version(ctx.package.annotations.get("org.opencontainers.image.version", ""))
    if ver == None:
        return no("no version annotation")
    if ver.major >= 21 and ctx.facts.get("site") != "lab":
        return yes("JDK 21 or later outside a lab")
    return no("JDK older than 21, or a lab host")
# endregion cast
TOML
cat >rules.toml <<'TOML'
api = 1

[[rule]]
name = "jdk-proxy"
mode = "optional"
packages = ["registry.corp/ocx/companions/corp-proxy:1"]

  [[rule.when]]
  match = "script"
  script = "jdk_proxy.star"
TOML
report=$(ocx --format json patch test --rules rules.toml --fact site=ber "$PKG_ASTRAL_SH_UV")
grep -q '"outcome": "not_matched"' <<<"$report"
grep -q 'JDK older than 21' <<<"$report"
