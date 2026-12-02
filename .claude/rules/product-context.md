---
paths:
  - website/**
  - .claude/artifacts/**
  - .claude/agents/worker-researcher.md
  - .claude/agents/worker-architect.md
  - .claude/agents/worker-doc-writer.md
  - .claude/skills/hex-architect/**
  - .claude/skills/builder/**
  - .claude/skills/code-check/**
  - .claude/skills/qa-engineer/**
  - .claude/skills/security-auditor/**
  - .claude/skills/hex-execute/**
  - .claude/skills/hex-plan/**
  - .claude/skills/hex-review/**
  - .claude/skills/docs/**
  - .claude/skills/deps/**
---

# OCX Product Context

> First general-purpose binary package manager built on OCI distribution spec.

OCX turn any Docker/OCI registry — Docker Hub, GHCR, ECR, ACR, Harbor, or private instance — into cross-platform binary distribution platform. Every org already run OCI registries for container images; OCX add package manager UX on top of existing infra at zero extra cost.

This rule = canonical product identity. Read when reasoning about project direction, trade-offs, ADR motivation, research framing, doc narratives, competitive positioning.

## The Problem

Distributing pre-built binaries across platforms and teams fragmented:

- **System PMs** (apt, dnf, pacman) — OS-locked, need root, separate packaging per distro
- **Language PMs** (cargo, npm, pip) — only own ecosystem
- **Homebrew** — no private binaries, bottles tied to specific OS versions
- **GitHub Releases** — file hosting only; no install, no version switching, no env management
- **Version managers** (mise, asdf) — consume binaries but can't publish; each tool need plugin
- **Nix** — content-addressed storage, but demand learning functional language
- **Enterprise servers** (Artifactory, Nexus) — thousands per year, still lack client-side tooling
- **Raw OCI tools** (ORAS, docker pull) — move blobs but no package management UX

## Why OCI

- **Zero infrastructure cost** — reuse registry already run for containers
- **Auth/RBAC/TLS for free** — inherit registry security model
- **Ecosystem tooling** — vulnerability scanning, geo-replication, GC built-in
- **Multi-platform manifests** — OCI image indexes give native OS/arch resolution
- **Standards-based** — stable, widely adopted, vendor-neutral

**Security positioning note (Windows launchers).** OCX's Windows entrypoint launchers use the one native launcher program (its command line read from the beside-file `NAME.launch`) that spawns `ocx launcher exec` via `CreateProcessW` directly, bypassing `cmd.exe`. This closes the BatBadBut / CVE-2024-24576 `%*` argument-injection class for default resolution — a surface that tools like Scoop and Chocolatey still expose. Directly reinforces Differentiator #5 (backend-first) and Principle #3 (keep it safe): OCX is designed for CI pipelines and automation that may interpolate untrusted strings into tool invocations. See `adr_windows_exe_shim.md`.

## Target Users

- **Primary**: Automation tools — GitHub Actions, Bazel rules, devcontainer features, CI scripts
- **Secondary**: Platform/infra engineers managing internal tool distribution
- **Non-target**: End users typing interactive commands — OCX = backend tool, not user-facing PM

## Product Principles

1. **Backend-first** — JSON output, composable commands, clean exit codes, made for machine consumption
2. **Offline-first** — local index never auto-update; populated index + cached object = zero network
3. **Content-addressed** — Nix-like dedup and immutability without Nix-like complexity
4. **Composable execution** — `ocx exec` layers package-declared vars over the caller's environment; `--clean` runs with package-declared vars only.
5. **Zero infrastructure cost** — BYO OCI registry; no Homebrew tap, no Artifactory license
6. **Language-agnostic** — single standalone binary, no runtime deps, distribute any pre-built binary
7. **Private-first** — registry auth first-class, internal tools easy as public ones

## Key Differentiators

| # | Differentiator | Why It Matters |
|---|---|---|
| 1 | Built on OCI — zero infra cost | Reuse existing registry, no new servers |
| 2 | Content-addressed with dedup | Nix-like efficiency without Nix complexity |
| 3 | Composable environment execution | Layered over the caller's environment by default, so tools compose; `--clean` gives CI/CD reproducibility, no "works on my machine" |
| 4 | Offline-first indexing | Deterministic builds without network fragility |
| 5 | Backend-first design | Machine-consumable output for Actions/Bazel/scripts |
| 6 | Language-agnostic, toolchain-free | One binary install any binary |
| 7 | Private distribution first-class | Internal tools simple as `docker push` |
| 8 | Declarative env + tool-config metadata | Multi-package env composition without shell scripts; a `integrations` block on any dependency also composes vendor-namespaced, non-env configuration (editor extensions, devcontainer blocks, language-server settings) across the whole dependency closure, each row attributed to its declaring package, concatenated never merged — the deliberate point of divergence from devcontainer's `customizations` key, which merges within one file and has no closure to walk |
| 9 | First-class corporate / air-gapped mirror support | Explicit `[mirrors]` config routes OCI read traffic to Artifactory/Nexus/Harbor with host+repo-key path-prefix rewrite, replace semantics (no egress fallback), content-address verified; a gap mise/asdf/ORAS do not close. Reinforces Principle #7 (Private-first). |
| 10 | Automatic libc/ABI resolution | glibc vs musl selected per-host from one OCI index; no `-musl` tag suffixes, no separate repos |
| 11 | Centrally managed corporate config as ordinary OCX package | `[managed]` config tier syncs mirrors/patches-pointer/default-registry settings from one operator-published `config.toml` package per fleet (`ocx config push` — versioned tags, cascades, per-host pins/rollbacks/pause reuse the package machinery); identity-gated local snapshot means config resolution stays network-free on every ordinary command, refresh never blocks, required-but-absent snapshot fails closed. Deliberately pull-based and console-free: fleet visibility is `ocx config update --check --format json` in existing inventory tooling. Rolls out a fleet-wide config change without re-provisioning every host — a gap mise/asdf/ORAS do not close either. Reinforces Principle #7 (Private-first). |
| 12 | Keyless Sigstore signing (v1 scope) | Sign + verify via OCI Referrers, identity-pinned `[[trust.policy]]`, offline/auto-verify. Real Sigstore throughout: public-good trust root over TUF, standard Rekor SET + Merkle proof (verification delegated to `sigstore-rs`), cosign 3.x bundle interop, and a self-hostable stack (Fulcio/Rekor/TesseraCT/dex) the acceptance suite runs against, selected per `[sigstore."<fulcio host>"]` instance table (a keyless signer names its table with `sigstore`). Index catalogs are signed too (`ocx index sign`, DSSE bundle `c/index.json.sigstore.json`, `expires` inside the signed bytes), checked on the remote-to-local path under `index_signature = off | warn | enforce` (`warn` for `ocx.sh`). Rekor v2 and DSSE attestations deferred — see the Current Limitations section of `website/src/content/docs/explanation/signing.mdx` |

## Competitive Positioning

| Dimension | Homebrew | apt/dnf | GH Releases | mise/asdf | Nix | ORAS | **OCX** |
|---|---|---|---|---|---|---|---|
| Cross-platform | macOS+Linux | Linux only | Manual | Plugin-based | Linux+macOS | Any | **Any** |
| Private binaries | Workaround | Own repo | Tokens | No | Binary cache | Registry auth | **Any OCI registry** |
| Version switching | Partial | No | No | Yes | Yes | No | **Yes** |
| Composable / clean env exec | No | No | No | PATH only | Shell | No | **Yes (layered by default, clean on request)** |
| Content-addressed | No | No | No | No | Yes | Registry-side | **Yes (local + remote)** |
| Publish workflow | Formula PR | Package build | Upload | N/A | Derivation | oras push | **ocx package push** |
| Learning curve | Low | Low | Low | Low | Very High | Low | **Low** |
| Infra cost | GitHub | Mirrors | GitHub | None | Cache server | Registry | **None (BYO registry)** |
| Automation-ready | Limited | Limited | API only | Limited | Possible | Yes | **Designed for it** |

### "Why Not Just..." Rebuttals

- **"Why not Homebrew?"** — macOS-only bottles, no private binary support, need maintain formulas
- **"Why not just `docker pull`?"** — no version management, no env composition, no install store, no offline mode
- **"Why not Nix?"** — need learn functional language; OCX work with any binary, flat learning curve
- **"Why not mise/asdf?"** — consume binaries but can't publish; each tool need maintained plugin
- **"Why not ORAS?"** — push/pull only; no install, no version switching, no env management
- **"Why not `curl | sh`?"** — security-conscious CI personas refuse to pipe network shell into an interpreter. OCX ships a self-contained binary on GitHub Releases; download it, run `ocx self setup`, and reach identical state to the install script without any shell script involved. The loose binary bootstraps the managed copy, writes env shims, and wires shell profiles atomically. This is the direct answer to the "I won't curl-pipe" objection: one binary, one command, verified.
- **"Why not just `-musl`-suffixed tags?"** — separate tags or repos require manual selection per host; no two-libc host support; N repos to maintain per tool. OCX uses one OCI index for all variants; host-side subset match on `os.features` selects automatically; a dual-libc host (e.g. Ubuntu + `musl-tools`) resolves either variant without any tag disambiguation

## Use Cases

1. **CI/CD tool setup** — pinned index snapshots guarantee deterministic tool versions across runners
2. **GitHub Actions** — action bundle index snapshot; `ocx install` resolve right binary per runner
3. **Bazel rules** — one rule version = fixed binary; no URL matrix maintenance per platform; `ocx vendor` writes a relocatable directory a remote executor runs with no OCX installed
4. **Devcontainer features** — tools resolved at build time without per-arch conditionals
5. **Polyglot teams** — install Go, Python, Node, Rust, CMake, etc. with one tool, one command pattern
6. **Internal tool distribution** — push proprietary CLI tools to private registry; `ocx install` from any team
7. **Air-gapped machines** — `ocx package export` / `ocx export` write a directory, or one archive file with `--archive`; `ocx package import` / `ocx import` load either, or `--blob-dir` reads it in place, with no registry reachable; `ocx vendor` writes the unpacked tools themselves

## CLI at a Glance

```bash
ocx package install nodejs/node:24            # Fetch + install (auto-detect platform)
ocx package install nodejs/node:24 --select   # Also set as "current"
ocx package exec nodejs/node:24 -- node --version   # Layer onto the caller's environment (--clean: package vars only)
ocx package env nodejs/node:24                # Print resolved environment variables
ocx package select nodejs/node:24             # Set "current" to this version
ocx vendor -o ./tools -p linux/amd64 cmake    # Relocatable directory: manifest, packages, launchers
ocx package push -p linux/amd64 -i acme/mytool:1.0.0 --cascade mytool.tar.xz  # Publish
ocx package sign acme/mytool:1.0.0            # Keyless Sigstore sign via OCI Referrers
ocx package verify acme/mytool:1.0.0 \        # Keyless verify (self-hosted stack: --sigstore-trusted-root or a [sigstore."<fulcio host>"] table)
  --certificate-identity you@example.com \
  --certificate-oidc-issuer https://github.com/login/oauth
ocx clean                           # GC all unreferenced objects
ocx index catalog                   # List known repositories
ocx index sign --registry ocx.sh ./site  # Sign the catalog c/index.json (keyless, or --key)
```

Global flags: `--offline`, `--remote`, `--format json`, `--blob-dir`, `--blob-cache-dir`.

## Storage Layout

```
~/.ocx/
├── blobs/{registry}/                     # Raw OCI blobs (manifests, referrers, image indexes)
├── layers/{registry}/                    # Extracted OCI tar layers (content-addressed, shared across packages)
├── packages/{registry}/                  # Assembled packages (content/ hardlinked from layers/; launchers/<G>/ entry-point launchers)
├── deferred/{G}/{registry}/              # Launchers of deferred tools, written before their content exists
├── toolchain/                            # Rendered global toolchain: active -> shells/default-<hex>, links/
├── index/{source}/                       # Local index collection — one dispatch-object-only copy per source
├── symlinks/{registry}/                  # Install symlinks (candidates + current)
└── temp/                                 # Download staging directories
```

An export directory (`ocx package export`) holds `index/` + `blobs/` in the same home layouts, plus an `ocx-export.json` marker; a root `ocx export` writes `blobs/` and the marker only. `--archive` packs the same layout into one file at the `-o` path. Blob lookup order: home → blob directories (`--blob-dir`, `OCX_BLOB_DIR`, `[blobs] dirs`, read-only) → optional blob cache (`--blob-cache-dir`, the one writable directory) → network.

## Technical Overview

- **Language**: Rust 2024 (async-native with Tokio)
- **Workspace**: 23 `ocx_*` tier crates + `crates/ocx_cli` (CLI); the mirror tool lives in its own repo ([ocx-sh/ocx-mirror](https://github.com/ocx-sh/ocx-mirror))
- **Default registry**: `ocx.sh` (configurable via `OCX_DEFAULT_REGISTRY`)
- **Platform support**: linux/amd64, linux/arm64, darwin/amd64, darwin/arm64, windows/amd64, windows/arm64 (native); wasip1/wasm, wasip2/wasm (WebAssembly, explicit `--platform` only). `SUPPORTED_PAIRS` in `crates/ocx_oci/src/platform.rs` is the source of truth — a pairing outside it is refused at parse
- **Testing**: pytest acceptance tests against real OCI registries via docker-compose — zot (OCI 1.1 Referrers API primary) + registry:2 (mirror / referrers-negative fixture)

## Update Protocol

This file = single source of truth for OCX product identity. Stale positioning degrade every downstream decision (ADRs, research framing, doc narratives, competitive rebuttals). Keep current.

**When to update** — any of these trigger edit in same commit:

1. New differentiator found (add row to Key Differentiators)
2. Competitive landscape shift (matrix row change, "why not" rebuttal stale)
3. Target user shift (primary/secondary/non-target list change)
4. Product principle added, dropped, or reworded
5. Scope decision reframe positioning (ADR or plan imply different product story)
6. CLI-level UX change visible to positioning (new flagship command, removed subcommand)
7. Use case validated or invalidated

**Who must check** — every agent at product level re-read this file when work could shift positioning: `worker-researcher` after evaluating library/tool/competitor; `worker-architect` after ADR or design spec; `worker-doc-writer` after user-guide / getting-started edits; `worker-builder` / `worker-reviewer` if implementation expose capability gap or break stated principle.

**Validation** — `/meta-maintain-config refresh` spot-check this file against current CLI help, source code, recent ADRs. Run quarterly or after any scope-shifting merge.