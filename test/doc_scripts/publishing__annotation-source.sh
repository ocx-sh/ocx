#!/usr/bin/env bash
# state: setup:publisher
# doc: publishing/annotation-source
# title: Link the source repository with an annotation
# description: Push a package with the source annotation and read it back from the index and the platform manifest.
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
ocx package push --cascade -p linux/amd64 -i ghcr.io/acme/tools/widget:1.2.3 \
    --annotation org.opencontainers.image.source=https://github.com/acme/widget \
    widget-1.2.3-linux-amd64.tar.xz
# endregion cast

index=$(curl -fsS -H 'Accept: application/vnd.oci.image.index.v1+json' "http://$REGISTRY/v2/$P/widget/manifests/1.2.3")
grep -q '"org.opencontainers.image.source":"https://github.com/acme/widget"' <<<"$index"
platform_manifest 1.2.3 | grep -q '"org.opencontainers.image.source":"https://github.com/acme/widget"'
