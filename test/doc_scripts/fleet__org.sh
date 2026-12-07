#!/usr/bin/env bash
# state: setup:corp-fleet
# doc: fleet/org
# title: Write the organization layer
# description: Write the organization config layer of the corp fleet, the root of the fleet doc-script chain.
set -euo pipefail
cd "$SCENARIO_TMP"

# Chain root. Every later fleet step runs in this shell, so the definitions below carry over:
# the example host stands in for the test registry (reads follow [mirrors], pushes go through
# the wrapper), and corp-ca.pem is the public certificate of the proxy's CA (no private key).
# DO_NOT_TRACK is the documented export-off switch: test hosts never send telemetry.
export DO_NOT_TRACK=1
P="d$$r$RANDOM"
printf '[mirrors]\n"registry.corp" = "http://%s/%s"\n' "$REGISTRY" "$P" >>"$OCX_HOME/config.toml"
ocx() {
    local a=() x rewrite=0
    for x in "$@"; do [ "$x" = push ] && rewrite=1; done
    for x in "$@"; do
        if [ "$rewrite" = 1 ]; then a+=("${x//registry.corp\//$REGISTRY/$P/}"); else a+=("$x"); fi
    done
    command ocx "${a[@]}"
}
cat >corp-ca.pem <<'PEM'
-----BEGIN CERTIFICATE-----
MIIB1DCCAXugAwIBAgIUAc2tv+lrmwqO07UiUTHLg2oj96UwCgYIKoZIzj0EAwIw
NzEVMBMGA1UECgwMRXhhbXBsZSBDb3JwMR4wHAYDVQQDDBVFeGFtcGxlIENvcnAg
UHJveHkgQ0EwIBcNMjYxMjA2MjIxMjIwWhgPMjEyNjExMTIyMjEyMjBaMDcxFTAT
BgNVBAoMDEV4YW1wbGUgQ29ycDEeMBwGA1UEAwwVRXhhbXBsZSBDb3JwIFByb3h5
IENBMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEXeRnay6/RCjvy6IMpRHSZQu0
alZXjNicP3X0NbnO1s7dwKm13aytyKDGJt+yKIWJE725nfr0F4SF7Lti0laHOqNj
MGEwHQYDVR0OBBYEFDPptthq5fiLjRBtuqKudkxnGGANMB8GA1UdIwQYMBaAFDPp
tthq5fiLjRBtuqKudkxnGGANMA8GA1UdEwEB/wQFMAMBAf8wDgYDVR0PAQH/BAQD
AgEGMAoGCCqGSM49BAMCA0cAMEQCIB977SMH8GuThal+CQPQNHB7RxYXNW+cVACX
6/a0PbUJAiAMAM7JkAQKZPKwq3vczOdYPnv+nTPHh1WzJEpSXnj7ow==
-----END CERTIFICATE-----
PEM
cat >org.toml <<'TOML'
# region cast
extra_ca_certs = "corp-ca.pem"

[requires]
ocx = ">=0.7.0"

[telemetry]
enabled = true
endpoint = "https://otel.corp.example.com"
# endregion cast
TOML

report=$(ocx --format json config test org.toml 2>&1)
grep -q '"valid": true' <<<"$report"
