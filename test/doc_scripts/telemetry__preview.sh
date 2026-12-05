#!/usr/bin/env bash
# state: setup:basic
# doc: telemetry/preview
# title: Preview the telemetry payload
# description: Print the usage payload of a command on stderr without opening a socket.
set -euo pipefail

# region cast
OCX_TELEMETRY=log ocx package pull "$PKG_ASTRAL_SH_UV"
# endregion cast

# The package is in the store now, so this run is a store hit. The payload is
# one JSON line on stderr and holds the command record.
payload=$(OCX_TELEMETRY=log ocx package pull "$PKG_ASTRAL_SH_UV" 2>&1 >/dev/null)
grep -q '"sh.ocx.command"' <<<"$payload"
