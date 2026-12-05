#!/bin/sh
# Adopt GitLab's own trace context in a job (TEL-CI-05, TEL-CI-06).
# Source it at the top of the job script, before the traced tool runs:
#   . ./gitlab-trace-context.sh
# It copies CI_TRACEPARENT and CI_TRACESTATE into TRACEPARENT and TRACESTATE, byte for byte.
# Never re-derive, pad or reformat the value. A valid TRACEPARENT already set wins.
# Without CI_TRACEPARENT (older or self-managed GitLab) it sets nothing, and the tool mints its own root.

DOMAIN="com.example"   # set once to your reverse domain; names the <domain>.ci.job.attempt attribute

# W3C traceparent: version 00, 32 hex trace id, 16 hex span id, 2 hex flags, neither id all zero.
tc_valid() {
  printf '%s' "$1" | grep -Eq '^00-[0-9a-f]{32}-[0-9a-f]{16}-[0-9a-f]{2}$' || return 1
  printf '%s' "$1" | grep -Eq '^00-0{32}-|^00-[0-9a-f]{32}-0{16}-' && return 1
  return 0
}

if ! tc_valid "${TRACEPARENT:-}"; then
  if tc_valid "${CI_TRACEPARENT:-}"; then
    export TRACEPARENT="$CI_TRACEPARENT"
    if [ -n "${CI_TRACESTATE:-}" ]; then export TRACESTATE="$CI_TRACESTATE"; fi
  else
    echo "gitlab-trace-context: no valid CI_TRACEPARENT, the tool starts its own root" >&2
  fi
fi

# CI_JOB_RETRY_COUNT counts from 0 (GitLab 19.3 and later); the attribute is 1-based.
attrs="${DOMAIN}.ci.job.attempt=$(( ${CI_JOB_RETRY_COUNT:-0} + 1 ))"
if [ -n "${CI_PIPELINE_ID:-}" ]; then attrs="cicd.pipeline.run.id=${CI_PIPELINE_ID},${attrs}"; fi
if [ -n "${CI_JOB_ID:-}" ]; then attrs="cicd.pipeline.task.run.id=${CI_JOB_ID},${attrs}"; fi
export OTEL_RESOURCE_ATTRIBUTES="${OTEL_RESOURCE_ATTRIBUTES:+${OTEL_RESOURCE_ATTRIBUTES},}${attrs}"
export OTEL_TRACES_SAMPLER=parentbased_always_on
