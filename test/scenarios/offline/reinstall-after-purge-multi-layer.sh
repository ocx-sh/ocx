#!/usr/bin/env bash
# scenario: MultiLayer
# title: --offline exec re-assembles 3-layer package after rm packages/
set -euo pipefail

ocx package install --select "$PKG_PKG"

# Installed packages are read-only.
find "$OCX_HOME/packages" -type d -exec chmod u+w {} +
rm -rf "$OCX_HOME/packages"

out="$(ocx --offline package exec "$PKG_PKG" -- myapp)"
if [[ "$out" != *"$MARKER_PKG"* ]]; then
    echo "expected marker '$MARKER_PKG' in offline-rebuilt multi-layer exec, got: $out" >&2
    exit 1
fi
