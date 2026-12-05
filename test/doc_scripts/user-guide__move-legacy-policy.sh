#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/move-legacy-policy
# title: Add a trust policy for the successor to the legacy payload
# description: Write the legacy payload with a successor and a trust policy and check it as a legacy package.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >legacy-ber.toml <<'TOML'
# region cast
# legacy-ber.toml: the offer, and a policy for what it points at
[[successor]]
source = "registry.corp/ocx/config-v2/leaf-ber:1"

[[trust.policy]]
scope = "registry.corp/ocx/config-v2"
signers = [
  { kind = "keyless", identity = "https://github.com/corp/config/.github/workflows/publish.yml@refs/heads/main", oidc_issuer = "https://token.actions.githubusercontent.com" },
]
# endregion cast
TOML

report=$(ocx --format json config test --legacy-package legacy-ber.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
