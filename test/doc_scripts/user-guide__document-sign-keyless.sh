#!/usr/bin/env bash
# state: setup:signing
# doc: user-guide/document-sign-keyless
# title: Sign a pushed document keylessly
# description: Push a config document and a rule document with --sign against the local Sigstore stack.
set -euo pipefail
cd "$SCENARIO_TMP"

# The example host stands in for the test registry: reads follow [mirrors], pushes go through the wrapper,
# which also points keyless signing at the local Sigstore stack.
P="d$$r$RANDOM"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >>"$OCX_HOME/config.toml"
ocx() {
    local a=() x sign=0 key=0
    for x in "$@"; do
        a+=("${x//registry.corp\//$REGISTRY/$P/}")
        if [ "$x" = --sign ]; then sign=1; fi
        if [ "$x" = --key ]; then key=1; fi
    done
    if [ "$sign" = 1 ] && [ "$key" = 0 ]; then a+=(--fulcio-url "$FULCIO" --rekor-url "$REKOR"); fi
    command ocx "${a[@]}"
}
cat >org.toml <<'TOML'
# org.toml
requires = { ocx = ">=0.7.0" }

[registry]
default = "registry.corp"

[mirrors]
"ghcr.io" = "https://ghcr.corp.example.com"
TOML
cat >jdk-rules.toml <<'TOML'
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
TOML

# region cast
ocx config push -i registry.corp/ocx/config-v2/org:1.0.0 --cascade --sign org.toml
ocx patch push -i registry.corp/ocx/patches/jdk:1.0.0 --cascade --sign jdk-rules.toml
# endregion cast

digest=$(curl -fsSI -H 'Accept: application/vnd.oci.image.manifest.v1+json' "http://$REGISTRY/v2/$P/ocx/config-v2/org/manifests/1.0.0" | tr -d '\r' | awk -F': ' 'tolower($1)=="docker-content-digest"{print $2}')
referrers=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/config-v2/org/referrers/$digest")
grep -q 'sigstore' <<<"$referrers"
