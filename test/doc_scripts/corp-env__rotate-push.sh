#!/usr/bin/env bash
# state: after:corp-env/telemetry-ci-proof
# doc: corp-env/rotate-push
# title: Push the rotated CA
# description: Replace the CA file in the companion and push it as corp-ca:1.0.1.
set -euo pipefail
cd "$SCENARIO_TMP/ca-companion"
# The new certificate of the proxy team. A self-signed test certificate: its key was discarded.
cat >new-ca.pem <<'PEM'
-----BEGIN CERTIFICATE-----
MIIB2TCCAX+gAwIBAgIUPXAYjR7SpNqf3Qb08Gh9KiESTjcwCgYIKoZIzj0EAwIw
OTEVMBMGA1UECgwMRXhhbXBsZSBDb3JwMSAwHgYDVQQDDBdFeGFtcGxlIENvcnAg
UHJveHkgQ0EgMjAgFw0yNjEyMDYyMzI1NTRaGA8yMTI2MTExMjIzMjU1NFowOTEV
MBMGA1UECgwMRXhhbXBsZSBDb3JwMSAwHgYDVQQDDBdFeGFtcGxlIENvcnAgUHJv
eHkgQ0EgMjBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABOuvEPsscXEWxavIzSEl
X1AvWT14Yhbl6vRfqCRi9+1FUMjQjw6Bg3Mlry30FW7Nh/BaeTlGnRc0R1IucsPg
wMSjYzBhMB0GA1UdDgQWBBRABXKqqcSeP3qBFBVa47QHasTB7jAfBgNVHSMEGDAW
gBRABXKqqcSeP3qBFBVa47QHasTB7jAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB
/wQEAwIBBjAKBggqhkjOPQQDAgNIADBFAiA9KEJm+8Ej9pqPBMtx3kGrlVPiKKPZ
QKiNzQgtXNzawgIhAP6UJZh+v7HOY4yeRrA+g3rdoUAMMYntXkVqWQziQ+jG
-----END CERTIFICATE-----
PEM

# region cast
cp -f new-ca.pem corp-ca/corp-ca.pem
ocx package create -m metadata.json -p any -o corp-ca-1.0.1.tar.xz corp-ca
ocx package push -p any --cascade -i registry.corp/ocx/companions/corp-ca:1.0.1 corp-ca-1.0.1.tar.xz
# endregion cast

tags=$(curl -fsS "http://$REGISTRY/v2/$P/ocx/companions/corp-ca/tags/list")
grep -q '"1.0.1"' <<<"$tags"
