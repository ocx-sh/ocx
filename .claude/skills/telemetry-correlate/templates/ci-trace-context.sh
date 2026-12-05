#!/usr/bin/env bash
# First step of every traced GitHub Actions job (TEL-CI-02, TEL-CI-06, TEL-CI-11).
# Derives the receiver-compatible trace id of this run attempt and publishes
# TRACEPARENT, OTEL_RESOURCE_ATTRIBUTES and OTEL_TRACES_SAMPLER to $GITHUB_ENV.
# Later steps see the values, never this step. Never writes an exporter header.
#
# Workflow wiring (the check run id is not a default environment variable):
#   - run: bash .github/scripts/ci-trace-context.sh
#     shell: bash
#     env:
#       CI_JOB_CHECK_RUN_ID: ${{ job.check_run_id }}
#
# Parent span: the job span when CI_JOB_CHECK_RUN_ID is set, else the run attempt's root span.
# Telemetry never fails the job: bad input prints a warning and exits 0.
set -eu

DOMAIN="com.example"   # set once to your reverse domain; names the <domain>.ci.run.attempt attribute

warn() { printf '::warning::ci-trace-context: %s\n' "$1"; exit 0; }

# sha256 hex of a string; GitHub-hosted Linux and Windows runners have sha256sum, macOS has shasum.
sha() {
  if command -v sha256sum >/dev/null 2>&1; then printf '%s' "$1" | sha256sum | cut -d' ' -f1
  else printf '%s' "$1" | shasum -a 256 | cut -d' ' -f1; fi
}

run_id="${GITHUB_RUN_ID:-}"
attempt="${GITHUB_RUN_ATTEMPT:-}"
check_run_id="${CI_JOB_CHECK_RUN_ID:-}"

# Digits only: the values go into a line-based file, so a newline would inject a variable.
case "$run_id" in ''|*[!0-9]*) warn "GITHUB_RUN_ID is not numeric, no trace context written" ;; esac
case "$attempt" in ''|*[!0-9]*) warn "GITHUB_RUN_ATTEMPT is not numeric, no trace context written" ;; esac
case "$check_run_id" in *[!0-9]*) warn "CI_JOB_CHECK_RUN_ID is not numeric, no trace context written" ;; esac
[ -n "${GITHUB_ENV:-}" ] || warn "GITHUB_ENV is not set, no trace context written"

# The receiver's formula, exactly: decimal run id and attempt, no separator.
trace_id=$(sha "${run_id}${attempt}t" | cut -c1-32)
root_span_id=$(sha "${run_id}${attempt}s" | cut -c17-32)
parent_span_id="$root_span_id"
[ -z "$check_run_id" ] || parent_span_id=$(sha "${check_run_id}-j" | cut -c17-32)

# Resource attributes: strings only (an env var cannot type them). Keep what the job already set.
attrs="cicd.pipeline.run.id=${run_id},${DOMAIN}.ci.run.attempt=${attempt}"
[ -z "${GITHUB_JOB:-}" ] || attrs="${attrs},cicd.pipeline.task.name=${GITHUB_JOB}"
[ -z "$check_run_id" ] || attrs="${attrs},cicd.pipeline.task.run.id=${check_run_id}"
[ -z "${OTEL_RESOURCE_ATTRIBUTES:-}" ] || attrs="${OTEL_RESOURCE_ATTRIBUTES},${attrs}"

{
  printf 'TRACEPARENT=00-%s-%s-03\n' "$trace_id" "$parent_span_id"
  printf 'OTEL_RESOURCE_ATTRIBUTES=%s\n' "$attrs"
  printf 'OTEL_TRACES_SAMPLER=parentbased_always_on\n'
} >> "$GITHUB_ENV"

printf 'trace_id=%s parent_span_id=%s\n' "$trace_id" "$parent_span_id"
