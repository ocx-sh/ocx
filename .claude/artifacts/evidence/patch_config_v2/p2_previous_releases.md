# P2 evidence: released 0.6.x against the v2 compatibility fixtures

Run 2026-12-04 on Linux x86_64 (no repository file touched). Releases fetched with
`gh release download v0.6.N -R ocx-sh/ocx -p 'ocx-x86_64-unknown-linux-gnu.tar.gz*'`
(N = 0, 2, 3, 5, 8), each `.sha256` verified (`sha256sum -c`: OK), unpacked to
`<scratchpad>/releases/0.6.N/ocx`. Nothing pulled from `ocx.sh`.
Registry: zot 2.1.21 (`test` toolchain group), `zot_config()` shape, kernel-chosen port, `OCX_INSECURE_REGISTRIES=localhost:<port>`.
One throwaway `OCX_HOME` per release and per run. zot stopped afterwards.

## Fixtures (built with 0.6.8)
1. `ocx config push -i $REG/cfg/legacy:1 legacy.toml` (exit 0). `legacy.toml`:
   `[[successor]] source = "$REG/cfg-v2/leaf:1"` plus `[[trust.policy]] scope = "$REG/cfg-v2"`,
   `signers = [{ kind = "keyless", identity = ..., oidc_issuer = ... }]`.
2. `ocx package push -p linux/amd64 -m meta.json -i $REG/spk/tool2:1 pkg.tar.xz` (metadata PATH entry needs
   `"visibility":"public"` for `package exec` to find `hello`). Then raw HTTP PUT (urllib): platform manifest rewritten with
   `annotations {org.opencontainers.image.version:"2", org.opencontainers.image.created:...}` (new digest),
   index re-pointed at it as tag `2`; tag `3` = the same annotated manifest as a bare image manifest (no index).
   Tag `1` = unannotated control. `$REG/cfg-v2/pkg:1` = a plain package inside the policy scope.

## Results
`config list` does not exist in any of the five releases (`config` has setup, update, test, push). Substitutes:
`config test legacy.toml` (parses the payload) and the policy probe below.
Policy probe: `package verify -p linux/amd64 $REG/cfg-v2/pkg:1` on an unsigned package. Without a matching policy it
fails 64 `no trusted identity: ... add a matching [trust.policy]`; with the policy applied it gets past identity resolution
and fails 79 `no signatures found for target`. Control `$REG/spk/tool:1` (outside the scope) stays 64 `no trusted identity`.

| Release | `config setup --managed-config` | `config update` | `config test` | snapshot keeps `[[successor]]` | policy applied | verify in scope / control | install tool2:1 / :2 (index, annotated) / :3 (bare, annotated) | exec hello (all three) |
|---|---|---|---|---|---|---|---|---|
| 0.6.0 | 0 adopted, stderr empty | 0 already_current | 0 | yes | yes | 79 / 64 | 0 / 0 / 0 | 0 "hello-from-spk" x3 |
| 0.6.2 | 0 adopted, stderr empty | 0 already_current | 0 | yes | yes | 79 / 64 | 0 / 0 / 0 | 0 x3 |
| 0.6.3 | 0 adopted, stderr empty | 0 already_current | 0 | yes | yes | 79 / 64 | 0 / 0 / 0 | 0 x3 |
| 0.6.5 | 0 adopted, stderr empty | 0 already_current | 0 | yes | yes | 79 / 64 | 0 / 0 / 0 | 0 x3 |
| 0.6.8 | 0 adopted, stderr empty | 0 already_current | 0 | yes | yes | 79 / 64 | 0 / 0 / 0 | 0 x3 |

No stderr line on any config command in any release (the unknown `[[successor]]` array is ignored silently).
Raw logs: `run3.log` (config + verify), `run5.log` (install/exec), alongside this file in the scratchpad.

## Verdict: holds
All five releases accept the legacy payload with `[[successor]]` plus a successor-scoped `[[trust.policy]]` with `kind`,
apply the policy, and install and run a package whose platform manifest (via index or bare) carries
`org.opencontainers.image.version`. ADR section 11.1 rows hold for 0.6.0 to 0.6.8; no P2 fallback needed.

## Corrections for the plan text (not compatibility failures)
- Plan SPK-COMPAT step 2 names `config list`; no release has it. Use `config test`/`package verify` as above.
- Plan step 3 says `install` and `exec`; the 0.6.x spelling is `ocx package install` / `ocx package exec -p <platform> <ref> -- <cmd>`
  (top-level `ocx exec` is the project-toolchain command; top-level `ocx install` does not exist). Packages need `visibility: public` on the PATH entry.
- 0.6.0 and 0.6.2/0.6.3 log with a timestamp prefix (`ERROR`), 0.6.5 and later with `error:`; only matters for stderr-string tests.
- `ocx package push` in 0.6.8 refreshes the local index: runs used `OCX_FROZEN` unset; irrelevant to results.
