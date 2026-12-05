#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/document-sign-key
# title: Sign a pushed document with a key pair
# description: Push a config document and a rule document with --sign --key and find the signature referrer.
set -euo pipefail
cd "$SCENARIO_TMP"

# The example host stands in for the test registry: reads follow [mirrors], pushes go through the wrapper.
P="d$$r$RANDOM"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >>"$OCX_HOME/config.toml"
ocx() {
    local a=() x
    for x in "$@"; do a+=("${x//registry.corp\//$REGISTRY/$P/}"); done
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
openssl ecparam -genkey -name prime256v1 | openssl pkcs8 -topk8 -nocrypt -out cosign.key

# region cast
ocx config push -i registry.corp/ocx/config-v2/org:1.0.0 --cascade --sign --key cosign.key org.toml
ocx patch push -i registry.corp/ocx/patches/jdk:1.0.0 --cascade --sign --key cosign.key jdk-rules.toml
# endregion cast

digest=$(curl -fsSI -H 'Accept: application/vnd.oci.image.manifest.v1+json' "http://$REGISTRY/v2/$P/ocx/config-v2/org/manifests/1.0.0" | tr -d '\r' | awk -F': ' 'tolower($1)=="docker-content-digest"{print $2}')
referrers=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/config-v2/org/referrers/$digest")
grep -q 'sigstore' <<<"$referrers"
