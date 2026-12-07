#!/usr/bin/env bash
# state: after:corp-env/companion-metadata
# doc: corp-env/companion-push
# title: Package and push the CA companion
# description: Create the companion for every platform and push it with rolling tags.
set -euo pipefail

# region cast
ocx package create -m metadata.json -p any -o corp-ca.tar.xz corp-ca
ocx package push -p any --cascade -i registry.corp/ocx/companions/corp-ca:1.0.0 corp-ca.tar.xz
# endregion cast

tags=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/companions/corp-ca/tags/list")
grep -q '"1"' <<<"$tags"
