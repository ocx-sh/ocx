#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/document-trust-policy
# title: Pin the signer of config documents
# description: Write the trust policy from the guide and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >policy.toml <<'TOML'
# region cast
[[trust.policy]]
scope = "registry.corp/ocx/config-v2/*"

signers = [
  { kind = "keyless", identity = "https://github.com/corp/ocx-config/.github/workflows/publish.yml@refs/heads/main",
                      oidc_issuer = "https://token.actions.githubusercontent.com" },
]
# endregion cast
TOML

report=$(ocx --format json config test policy.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
