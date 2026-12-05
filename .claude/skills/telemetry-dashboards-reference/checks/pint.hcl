# pint policy (TEL-DASH-08, 11, 12), offline: pint --offline --config pint.hcl lint alerting/
rule {
  match { kind = "alerting" }
  label "severity" {
    value    = "(page|ticket)"
    required = true
    severity = "bug"
  }
  annotation "summary" {
    required = true
    severity = "bug"
  }
  annotation "runbook_question" {
    required = true
    severity = "bug"
    comment  = "Every alert states the question its runbook answers"
  }
}
# Burn-rate alerts must not use `for`. max = "1s", not "0s": pint v0.90.0 gave no finding for "0s" (2026-12-04).
rule {
  match {
    kind = "alerting"
    name = ".*Burn.*"
  }
  for {
    severity = "bug"
    max      = "1s"
    comment  = "Burn-rate alerts must not set `for`"
  }
}
