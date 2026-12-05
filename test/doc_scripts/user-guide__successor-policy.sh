#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/successor-policy
# title: Pin the signer of the successor line
# description: Write the successor trust policy from the guide and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >policy.toml <<'TOML'
# region cast
[[trust.policy]]
scope = "registry.corp/ocx/config-v2/org"

signers = [
  { kind = "keyless", identity = "platform@corp.example",
                      oidc_issuer = "https://accounts.example" },
]
# endregion cast
TOML

report=$(ocx --format json config test policy.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
