#!/usr/bin/env bash
# state: after:corp-env/rules
# doc: corp-env/rules-test
# title: Test the rule against Node.js
# description: Evaluate the rule set against a package without publishing it.
set -euo pipefail

# region cast
ocx patch test --base $PKG_NODEJS_NODE rules.toml
# endregion cast

report=$(ocx --format json patch test --base $PKG_NODEJS_NODE rules.toml 2>&1)
grep -q '"corp-ca"' <<<"$report"
grep -q '"status": "matched"' <<<"$report"
