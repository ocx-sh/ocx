#!/usr/bin/env bash
# state: after:corp-env/rules
# doc: corp-env/rules-test
# title: Test the rule against Node.js
# description: Evaluate the rule set against a package without publishing it.
set -euo pipefail

# region cast
ocx patch test --rules rules.toml $PKG_NODEJS_NODE
# endregion cast

report=$(ocx --format json patch test --rules rules.toml $PKG_NODEJS_NODE 2>&1)
grep -q '"corp-ca"' <<<"$report"
grep -q '"outcome": "matched"' <<<"$report"
