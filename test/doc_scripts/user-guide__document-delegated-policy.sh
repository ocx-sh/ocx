#!/usr/bin/env bash
# state: setup:basic
# doc: user-guide/document-delegated-policy
# title: Delegate the unit signer policy from the organization layer
# description: Write the delegating organization layer and check it with ocx config test.
set -euo pipefail
cd "$SCENARIO_TMP"
cat >org.toml <<'TOML'
# region cast
# org.toml: the organization layer says units must be signed by the platform team
[[trust.policy]]
scope = "registry.corp/ocx/config-v2/unit-*"

signers = [
  { kind = "keyless", identity = "platform@corp.example",
                      oidc_issuer = "https://accounts.example" },
]
# endregion cast
TOML

report=$(ocx --format json config test org.toml)
grep -q '"valid": true' <<<"$report"
grep -q '"unknown_keys": \[\]' <<<"$report"
