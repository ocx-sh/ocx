#!/usr/bin/env bash
# state: after:corp-env/wire-sync
# doc: corp-env/wire-proof
# title: See the CA reach Node.js
# description: Read the CA variable through ocx exec, ask why it is there, and check the repository is clean.
set -euo pipefail
cd "$SCENARIO_TMP/oss-app"

# region cast
ocx exec -- printenv NODE_EXTRA_CA_CERTS
ocx patch why $PKG_NODEJS_NODE
git status
# endregion cast

[[ "$(ocx exec -- printenv NODE_EXTRA_CA_CERTS)" == *corp-ca.pem ]]
report=$(ocx --format json patch why $PKG_NODEJS_NODE 2>&1)
grep -q '"corp-ca"' <<<"$report"
grep -q 'NODE_EXTRA_CA_CERTS' <<<"$report"
grep -q 'DENO_CERT' <<<"$report"
[[ -z "$(git status --porcelain)" ]]
