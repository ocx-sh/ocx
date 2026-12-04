---
paths:
  - Cargo.toml
  - crates/*/Cargo.toml
  - deny.toml
  - .licenserc.toml
---

# Dependencies Subsystem

Rust dep, license, audit config for OCX.

## Tooling

| Tool | Purpose | Config | Task |
|------|---------|--------|------|
| `cargo-deny` | License allowlist + ban dup versions + source audit | `deny.toml` | `task rust:license:deps` |
| `hawkeye` | SPDX header enforce on source files | `.licenserc.toml` | `task rust:license:check` |
| `cargo-about` | Generate `LICENSE-THIRD-PARTY.md` (notice text shipped with the binary) | `about.toml`, `about.hbs` | `task rust:license:notice` / `rust:license:notice:check` |
| `renovate` | Auto dep update PRs (cargo, npm, actions) + custom regex for baked-template action pins | `renovate.json` | (Renovate App) |

`cargo-deny`, `hawkeye`, `cargo-about` run in CI via `.github/workflows/verify-licenses.yml` (part of `task verify`); `renovate` = hosted GitHub App, weekly schedule, not a CI step.

`LICENSE-THIRD-PARTY.md` is **committed**. Ships in every release archive (`scripts/release_assets.py`) and in the OCX package (`scripts/publish_ocx_package.sh`). Any dependency-graph change makes it stale and reds `rust:license:notice:check`; fix with `task rust:license:notice`.
`about.toml`'s `accepted` list must stay a superset of the licenses cargo-deny allows, or generation fails on a crate cargo-deny already waved through.

## License Policy

### Allowed Licenses (`deny.toml`)

```
Apache-2.0, MIT, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0, CC0-1.0,
CDLA-Permissive-2.0, MIT-0, Zlib, EPL-2.0, MPL-2.0, BSL-1.0, bzip2-1.0.6
```

`MPL-2.0` (dirs-sys → option-ext), `BSL-1.0` + `BSD-2-Clause` (starlark family transitive), `bzip2-1.0.6` (libbz2-rs-sys) carry scoped REMOVE-condition comments in `deny.toml`.

Confidence threshold: 0.8. Unknown registries denied, unknown git allowed (needed for patched deps).

### Source File Headers (`.licenserc.toml`)

Every `.rs` file in `crates/` must have:

```rust
// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors
```

`external/` excluded (submodule, upstream own headers). Fix missing headers via `task rust:license:format`.

## Adding a Dependency

1. `cargo deny check licenses` — must be in allowlist
2. `cargo deny check advisories` — no known vulns
3. Existing crate or stdlib solution exist? Minimize deps.
4. Check maintenance (last release, open issues). Use Context7 MCP for current API shape.
5. Add to `Cargo.toml`. Use workspace deps when shared across crates.
6. `task rust:license:deps` to verify compliance
7. `task rust:clippy:check` to verify no new warnings

## Workspace Dependencies

Shared deps go in root `Cargo.toml` `[workspace.dependencies]`. Crates reference via `dep.workspace = true`:

```toml
# Root Cargo.toml
[workspace.dependencies]
tokio = { version = "1", features = ["full"] }

# Crate Cargo.toml
[dependencies]
tokio = { workspace = true }
```

## Manually-tracked exact pins

Most deps use caret (`"1.2"`) ranges. A small set is **exact-pinned** (`=X.Y.Z`) because upstream promises no API stability between releases. Treat any bump as a **breaking change**: manual review pass AND re-run the engine-isolation test (`crates/ocx_script/src` firewall) before merge.

| Crates | Pin | Reason / upgrade tripwire |
|--------|-----|---------------------------|
| `starlark`, `starlark_syntax`, `starlark_map`, `starlark_derive` | `=0.14.2` | No API-stability promise between releases. Family co-versioned, must move together. From crates.io. Any bump = breaking review + re-run `script/` engine-isolation test + re-confirm the starlark-transitive advisory skips in `deny.toml` — `derivative` (RUSTSEC-2024-0388), `paste` (RUSTSEC-2024-0436), `fxhash` (RUSTSEC-2025-0057), `atomic-polyfill` (RUSTSEC-2023-0089) — removing each whose `cargo tree -i <crate>` is then empty. |
| `allocative` | `=0.3.6` | Part of starlark's public API: `StarlarkValue` is a sealed trait with supertrait bound `allocative::Allocative`, so every host-allocated typed value (`script/*_value.rs`) implements it against the exact allocative version the starlark family links. Pin must track that version; bump only with the starlark family. Mismatch = sealed-trait bound stops resolving. |

## Updating

```bash
cargo update                    # Update Cargo.lock to latest compatible
cargo update -p crate_name      # Update specific crate
cargo deny check                # Verify licenses + advisories after update
task verify:scoped --force      # Scoped verification (never full `task verify` locally)
```

Renovate commit prefixes: `actions` group `ci(deps)`; `rust-deps` and `npm-deps` (website + `setup-ocx` action) `chore(deps)`.

## Bans + Sources Policy

- `multiple-versions = "warn"` — warn, not block; review to avoid bloat
- `unknown-registry = "deny"` — all crates from crates.io
- `unknown-git = "allow"` — git deps allowed (needed for patched deps)

## Patched Dependencies

Three deps are `[patch.crates-io]`'d to local git submodules under `external/`:

| Crate(s) | Submodule | Why |
|---|---|---|
| `oci-client` | `external/rust-oci-client` | OCX-specific fixes; changes need upstream PRs |
| `docker_credential` | `external/docker_credential` | Credential-helper fixes |
| `sigstore` | `external/sigstore-rs` | `SigstoreTrustRoot::new_with_client` — TUF fetch takes the shared Sigstore `reqwest::Client` so extra CA roots, proxy and timeouts reach it (ocx#470). Based on tag `v0.14.0`; one upstreamable, DCO-signed commit per change, formatted at `max_width=100` |

Each submodule is also in the root `[workspace] exclude` (cargo runs each fork's own test suite without the outer workspace claiming ownership) and registered in `.gitmodules`. Submodule git mechanics → `workflow-git.md` § Submodule Workflow.

Starlark family (`starlark`, `starlark_syntax`, `starlark_map`, `starlark_derive`, `allocative`) is crates.io, no fork. Embedded evaluator (`ocx package test --script`) uses stock starlark.

**Path-patch lint gotcha.** Cargo applies `--cap-lints allow` only to registry/git deps, **not path deps**. Blanket `RUSTFLAGS=-D warnings` (e.g. `actions-rust-lang/setup-rust-toolchain`'s default) promotes a vendored fork's upstream warnings to hard errors. OCX scopes warning-denial to `[workspace.lints.rust] warnings = "deny"` (members only) and sets `rustflags: ""` on the `setup-rust-toolchain` steps that compile path-vendored forks (`build-windows-shims.yml`, `deep-repo.yml`, `deploy-docs.yml`). Another path-patched fork with warnings = same fix.

## Detecting Unused Dependencies

```bash
cargo machete                   # Unused crate dependencies
cargo udeps                     # Alternative (requires nightly)
```

Review before remove — static analysis misses deps used via feature flags or proc macros.
