#!/usr/bin/env bash
# state: setup:publisher
# doc: publishing/no-default-annotations
# title: Push without the default version annotation
# description: Push a package with --no-default-annotations and check that the platform manifest carries no version annotation.
set -euo pipefail
cd "$SCENARIO_TMP"

P="d$$r$RANDOM"
ocx() {
    local a=() x
    for x in "$@"; do a+=("${x//ghcr.io\/acme\/tools\//$REGISTRY/$P/}"); done
    command ocx "${a[@]}"
}
ocx package create build -m metadata.json -o widget-1.2.3-linux-amd64.tar.xz -p linux/amd64 >/dev/null

platform_manifest() {
    local index digest
    index=$(curl -fsS -H 'Accept: application/vnd.oci.image.index.v1+json' "http://$REGISTRY/v2/$P/widget/manifests/$1")
    digest=$(grep -o '"digest":"sha256:[0-9a-f]*"' <<<"$index" | head -n1 | cut -d'"' -f4)
    curl -fsS -H 'Accept: application/vnd.oci.image.manifest.v1+json' "http://$REGISTRY/v2/$P/widget/manifests/$digest"
}

# region cast
ocx package push --no-default-annotations -p linux/amd64 -i ghcr.io/acme/tools/widget:1.2.3 \
    widget-1.2.3-linux-amd64.tar.xz
# endregion cast

if platform_manifest 1.2.3 | grep -q 'org.opencontainers.image.version'; then exit 1; fi
ocx package push -p linux/amd64 -i ghcr.io/acme/tools/widget:1.2.4 widget-1.2.3-linux-amd64.tar.xz >/dev/null
platform_manifest 1.2.4 | grep -q '"org.opencontainers.image.version":"1.2.4"'
