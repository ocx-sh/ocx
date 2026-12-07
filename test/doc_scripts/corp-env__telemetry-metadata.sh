#!/usr/bin/env bash
# state: after:corp-env/wire-proof
# doc: corp-env/telemetry-metadata
# title: Describe the telemetry companion
# description: Write the metadata that turns on Deno's OpenTelemetry export and names the collector.
set -euo pipefail
cd "$SCENARIO_TMP"
mkdir -p otel-companion/deno-otel
cd otel-companion
cat >metadata.json <<'JSON'
# region cast
{
  "type": "bundle",
  "version": 1,
  "env": [
    { "key": "OTEL_DENO", "type": "constant", "value": "true", "visibility": "public" },
    { "key": "OTEL_EXPORTER_OTLP_ENDPOINT", "type": "constant", "value": "https://otel.corp.example.com", "visibility": "public" }
  ]
}
# endregion cast
JSON
grep -v -e '^# region cast$' -e '^# endregion cast$' metadata.json >metadata.json.tmp
mv -f metadata.json.tmp metadata.json
python3 -c 'import json; json.load(open("metadata.json"))'
