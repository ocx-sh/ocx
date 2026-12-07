#!/usr/bin/env bash
# state: after:fleet/ci-run
# doc: corp-env/project-file
# title: Write the project file of an open-source repository
# description: A public repository whose ocx.toml names Node.js and Deno, locked and committed.
set -euo pipefail
cd "$SCENARIO_TMP"
mkdir oss-app
cd oss-app
cat >ocx.toml <<TOML
# region cast
[tools]
node = "ocx.sh/$PKG_NODEJS_NODE"
deno = "ocx.sh/$PKG_DENOLAND_DENO"
# endregion cast
TOML

# The stand-ins live on the test registry: point the displayed public registry at it.
sed "s#\"ocx.sh/#\"$REGISTRY/#" ocx.toml >ocx.toml.tmp
mv -f ocx.toml.tmp ocx.toml
ocx lock >/dev/null
ocx pull >/dev/null
git init -q -b main
git add ocx.toml ocx.lock
git -c user.name=Dev -c user.email=dev@example.com commit -qm "Pin Node.js and Deno"
report=$(ocx --format json lock --check 2>&1) || {
    echo "$report"
    false
}
