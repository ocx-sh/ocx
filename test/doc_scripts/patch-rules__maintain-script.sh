#!/usr/bin/env bash
# state: setup:basic
# doc: patch-rules/maintain-script
# title: Evaluate a rule that delegates to a script
# description: Write the script beside the rule document and evaluate the rule against a base the script rejects.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >jdk_proxy.star <<'TOML'
def match(ctx):
    ver = parse_version(ctx.package.annotations.get("org.opencontainers.image.version", ""))
    if ver == None:
        return no("no version annotation")
    if ver.major >= 21 and ctx.facts.get("site") != "lab":
        return yes("JDK 21 or later outside a lab")
    return no("JDK older than 21, or a lab host")
TOML
cat >rules.toml <<'TOML'
# region cast
api = 1

[[rule]]
name = "jdk-proxy"
mode = "optional"
packages = ["registry.corp/ocx/companions/corp-proxy:1"]

  [[rule.when]]
  match = "script"
  script = "jdk_proxy.star"
# endregion cast
TOML

report=$(ocx --format json patch test --rules rules.toml --fact site=ber "$PKG_ASTRAL_SH_UV")
grep -q '"outcome": "not_matched"' <<<"$report"
ocx patch push -i "$REGISTRY/d$$r$RANDOM/rules:1.0.0" rules.toml >/dev/null
