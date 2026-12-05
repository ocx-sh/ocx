# Canary test for the Collector templates (TEL-PIPE-08)

Covers `gateway.yaml` and `derive-metrics.yaml`. Copy it next to your own copy of each config and rename the config in the list below, so the TEL-PIPE-08 check finds a file that names it.

Run, with the pinned contrib image loading the config and a `file` exporter after redaction:

1. Send one OTLP request with planted values: an email, a `ghp_`-shaped token, a home-directory path, a committer email as a RESOURCE attribute, and an allowed key whose value holds an email.
2. Search the exported file: `python3 -I "$CHECKS"/canary_payload.py --files <exported-file> --canaries <canary-list>`. The count must be 0.
3. Assert that `service.name` appears and `cicd.pipeline.run.id` is a `stringValue`.

Configs this test covers: gateway.yaml, derive-metrics.yaml
