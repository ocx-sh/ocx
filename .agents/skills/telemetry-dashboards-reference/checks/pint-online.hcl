# pint.hcl plus a live Prometheus, so pint checks that metrics and labels exist (set uri to one that holds the series)
prometheus "local" {
  uri      = "http://127.0.0.1:9090"
  timeout  = "30s"
  required = true
}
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
# max = "1s", not "0s": on pint v0.90.0 (measured 2026-12-04) "0s" produced no finding.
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
