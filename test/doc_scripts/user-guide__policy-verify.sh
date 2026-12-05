#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/policy-verify
# title: Verify a package against a pinned trusted root
# description: Run the verify command from the guide offline and check that its flags parse.
set -euo pipefail
cd "$SCENARIO_TMP"
# The registry, the package and /etc/ocx/trusted_root.json are the page's example values and do not
# exist here, so the command fails after parsing; a usage error (64) would mean a flag is wrong.
set +e
# region cast
ocx package verify -p linux/amd64 --sigstore-trusted-root /etc/ocx/trusted_root.json ghcr.io/acme/tool:1.0
# endregion cast
rc=$?
set -e
[ "$rc" -ne 0 ] && [ "$rc" -ne 64 ]
