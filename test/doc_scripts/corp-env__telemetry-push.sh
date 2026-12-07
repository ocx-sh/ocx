#!/usr/bin/env bash
# state: after:corp-env/telemetry-metadata
# doc: corp-env/telemetry-push
# title: Package and push the telemetry companion
# description: Create the telemetry companion for every platform and push it with rolling tags.
set -euo pipefail

# region cast
ocx package create -m metadata.json -p any -o deno-otel.tar.xz deno-otel
ocx package push -p any --cascade -i registry.corp/ocx/companions/deno-otel:1.0.0 deno-otel.tar.xz
# endregion cast

tags=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/companions/deno-otel/tags/list")
grep -q '"1"' <<<"$tags"
