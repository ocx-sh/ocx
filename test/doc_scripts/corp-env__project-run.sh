#!/usr/bin/env bash
# state: after:corp-env/project-file
# doc: corp-env/project-run
# title: Run Node.js from the project
# description: Run the locked Node.js with ocx exec.
set -euo pipefail

# region cast
ocx exec -- node --version
# endregion cast

[[ "$(ocx exec -- node --version)" == v24.* ]]
[[ -z "$(git status --porcelain)" ]]
