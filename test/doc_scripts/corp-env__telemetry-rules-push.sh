#!/usr/bin/env bash
# state: after:corp-env/telemetry-rules
# doc: corp-env/telemetry-rules-push
# title: Push the extended rule set
# description: Push rules.toml as the rule set corp:1.1.0 with the rolling tags.
set -euo pipefail

# region cast
ocx patch push -i registry.corp/ocx/patches/corp:1.1.0 --cascade rules.toml
# endregion cast
