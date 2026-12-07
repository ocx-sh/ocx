#!/usr/bin/env bash
# state: after:corp-env/rules-test
# doc: corp-env/rules-push
# title: Push the rule set
# description: Push rules.toml as the rule set corp:1.0.0 with the rolling tags.
set -euo pipefail

# region cast
ocx patch push -i registry.corp/ocx/patches/corp:1.0.0 --cascade rules.toml
# endregion cast

report=$(ocx --format json patch push -i registry.corp/ocx/patches/corp:1.0.0 --cascade rules.toml 2>&1)
grep -q 'corp:1.0.0' <<<"$report"
