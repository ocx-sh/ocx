#!/usr/bin/env bash
# state: after:corp-env/rotate-push
# doc: corp-env/rotate-sync
# title: Move the host to the rotated CA
# description: Sync the workstation and read the CA path again; the repository stays clean.
set -euo pipefail
cd "$SCENARIO_TMP/oss-app"
before=$(ocx exec -- printenv NODE_EXTRA_CA_CERTS)

# region cast
ocx patch sync
ocx exec -- printenv NODE_EXTRA_CA_CERTS
git status
# endregion cast

after=$(ocx exec -- printenv NODE_EXTRA_CA_CERTS)
[[ "$before" != "$after" ]]
[[ -z "$(git status --porcelain)" ]]
