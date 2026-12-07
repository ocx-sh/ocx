#!/usr/bin/env bash
# state: after:corp-env/project-run
# doc: corp-env/companion-metadata
# title: Describe the CA companion
# description: Write the metadata that points NODE_EXTRA_CA_CERTS and DENO_CERT at the CA file.
set -euo pipefail
cd "$SCENARIO_TMP"
mkdir -p ca-companion/corp-ca
cd ca-companion
cp -f ../corp-ca.pem corp-ca/corp-ca.pem
cat >metadata.json <<'JSON'
# region cast
{
  "type": "bundle",
  "version": 1,
  "env": [
    {
      "key": "NODE_EXTRA_CA_CERTS",
      "type": "path",
      "value": "${installPath}/corp-ca.pem",
      "visibility": "public"
    },
    {
      "key": "DENO_CERT",
      "type": "path",
      "value": "${installPath}/corp-ca.pem",
      "visibility": "public"
    }
  ]
}
# endregion cast
JSON
grep -v -e '^# region cast$' -e '^# endregion cast$' metadata.json >metadata.json.tmp
mv -f metadata.json.tmp metadata.json
python3 -c 'import json; json.load(open("metadata.json"))'
