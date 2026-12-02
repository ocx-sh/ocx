Golden inputs for the `ocx vendor` acceptance modules.

`windows_amd64.manifest.json` is the manifest `ocx vendor -p windows/amd64` writes on Linux for
`windows_only_package`, in the vendor manifest shape: the `ocx inspect --resolve --closure` report, plus
`schema_version` and the `vendor` object. The registry, repository name, digests and `p/<HEX16>`
keys are masked (`@REGISTRY@`, `@REPO@`, `@REPO_UPPER@`, `@DIGEST64@`, `@HEX16@`).
Per-package `layers` and `resolution` hold byte sizes that follow the packed archive, so the
golden omits them; `vendor_fixtures.stable_manifest` drops the same keys from a live manifest
before `test_vendor_parity.py` compares the two.
