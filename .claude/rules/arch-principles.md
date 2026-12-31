---
paths:
  - crates/**/*.rs
  - external/**/*.rs
---

# OCX Architecture Principles

Auto-load on every Rust file edit. Stable architectural context: the "why" behind design. For current code state launch `worker-architecture-explorer`.

## Crate Layout

`scripts/crate_map.toml` is the machine-readable form and the only allowed-edge table; `deps_direction` reads it against `cargo metadata` every run, so this table describes and that one enforces. Tier in brackets; tiers defined in `AGENTS.md` § Stability tiers.

| Crate | Purpose | May depend on |
|-------|---------|---------------|
| `ocx_exit` [interface] | Exit codes, the `error.detail` slug vocabulary, the classification traits and `DetailEntry` | `ocx_exit_derive` (and `serde`) |
| `ocx_exit_derive` [internal] | `#[derive(Classify)]`: a variant declares its exit code and slug in the crate that owns the type | — |
| `ocx_env` [ecosystem] | The environment registry: every `OCX_*` / `__OCX_*` variable declared once (doc, value kind, visibility, secrecy, child propagation) and the one read seam | `ocx_exit` |
| `ocx_util` [ecosystem] | Domain-free primitives: fs, locking, singleflight, TLS roots, archive, compression | `ocx_exit` |
| `ocx_launch` [ecosystem] | The launcher's shared core: env apply functions (`move_to_front`, `remove_segment`, `append_unique`, `apply_one`, Windows key fold), the `NAME.launch` record (`launch` module: `LaunchRecord` types `direct`/`package`/`deferred`/`toolchain`, `validate`, `peek_kind`, `record_path_for`), command `lookup` (`resolve_command`), `template` core, `ApplyKind` (published as `ModifierKind`); std + `serde` + `serde_json` + `which`, `schemars` only behind feature `schema`; no `ocx_*` edge. See `subsystem-launcher.md` | — |
| `ocx_console` [ecosystem] | Rendering, printer, theme, styles, progress, data interface | `ocx_exit`, `ocx_util`, `ocx_env` |
| `ocx_oci` [ecosystem] | Distribution-spec-generic registry work, SSRF guard, registry auth | `ocx_util`, `ocx_console`, `ocx_exit`, `ocx_env` |
| `ocx_trust` [ecosystem] | Signer-identity policy and tiered resolution | `ocx_oci`, `ocx_util`, `ocx_env` |
| `ocx_sign` [ecosystem] | Sigstore sign, DSSE attest, verify, simplesigning, SBOM referrers | `ocx_trust`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_config` [ecosystem] | Config tiers, managed tier, settings validation | `ocx_trust`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_store` [internal] | Three-tier CAS, symlink namespace, materialisation, shim blobs | `ocx_launch`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_index` [ecosystem] | The resolution-index protocol and its local collection | `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_package` [ecosystem] | Package identity, metadata, versioning, cascade, authoring, publication | `ocx_index`, `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_python` [ecosystem] | PEP 751 lock → OCX package translation: lock parse, wheel selection/repack, env composition — `ocx` does not link it | `ocx_oci`, `ocx_package` |
| `ocx_shell` [internal] | Shell/CI export, per-prompt reconciliation, hook emission. Any output change: a new terminal prints nothing → `subsystem-cli.md` § Shell Startup and Prompt Output | `ocx_package`, `ocx_config`, `ocx_store`, `ocx_util`, `ocx_console`, `ocx_exit`, `ocx_env` |
| `ocx_project` [internal] | `ocx.toml`/`ocx.lock`, consent, mutation, activation | `ocx_shell`, `ocx_package`, `ocx_index`, `ocx_store`, `ocx_config`, `ocx_trust`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_package_manager` [internal] | Resolution, install, env composition, patches (rule sets), config chain and document trust, launch, records | `ocx_project`, `ocx_package`, `ocx_script`, `ocx_index`, `ocx_sign`, `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_console`, `ocx_exit`, `ocx_trust`, `ocx_shell`, `ocx_env` |
| `ocx_announce` [internal] | Announce pipeline, forge drivers, index claim | `ocx_index`, `ocx_package`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_env` |
| `ocx_telemetry` [internal] | Usage telemetry: the arming gate, destination selection, record builders and one OTLP/HTTP export per command | `ocx_config`, `ocx_env`, `ocx_oci`, `ocx_util` |
| `ocx_script` [internal] | The Starlark host API for `ocx package test --script`, plus the version spec, the matcher vocabulary and the Starlark `match(ctx)` matcher the rule sets use | `ocx_package`, `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_console`, `ocx_env` |
| `ocx_setup` [internal] | Bootstrap, env shim files, managed RC blocks, profile detection | `ocx_package_manager`, `ocx_shell`, `ocx_config`, `ocx_store`, `ocx_oci`, `ocx_util`, `ocx_exit`, `ocx_index`, `ocx_package`, `ocx_env` |
| `ocx_test_support` [internal] | Unit-test fixtures and the process-env override seam | — (dev-dependency only) |
| `ocx_cli` (pkg `ocx`) [interface] | Argv, context, commands, reports, subscriber setup, the error-to-exit-code chain walk and the foreign / CLI-local error types it classifies | every tier crate but `ocx_python` and `ocx_sdkgen` |
| `ocx_schema` [internal] | JSON schema gen (build-only) | `ocx`, `ocx_oci`, `ocx_config`, `ocx_index`, `ocx_package`, `ocx_project`, `ocx_package_manager`, `ocx_exit`, `ocx_env` |
| `ocx_sdkgen` [internal; the `ocx-sdkgen` CLI is an interface] | The published-document contract: the schema subset `reports`, `errors` and `cli.json` may use, and the lint that holds them to it, and the generator that turns them into the Rust and Python SDKs | — (links no `ocx_*` crate) |
| `ocx_shim` [interface] | The one native launcher program (every OS) and its wire ABI | — |
| (mirror tool) | Own repo [ocx-sh/ocx-mirror](https://github.com/ocx-sh/ocx-mirror) — vendors ocx as submodule | ecosystem-tier crates only |

Patched deps: `oci-client` at `external/rust-oci-client`, `docker_credential` at `external/docker_credential`, `sigstore` at `external/sigstore-rs` (local git submodules).

## Core vs Plugin Boundary (owner doctrine, 2026-07-16)

- **`ocx` core is self-contained**: complete primitive set (`ocx package *`, toolchain tier) stays in the one binary. No verb extraction to slim the binary.
- **Add-ons are `ocx-<name>` plugins** (git/cargo-style dispatch, shipped — `app/plugin_dispatch.rs`). No plugin ABI, ever.
- **Boundary is behavioral, not link-level**: package/store/registry *operations* go through the CLI surface (`ocx package create/push/test`, …) — CLI = the stable contract. Linking *vocabulary/utility* crates (version, identifier, slug, platform types) is fine.
- **Satellite linking rule** (`adr_crate_split_workspace.md`): a satellite links **ecosystem-tier** crates and drives every **operation** through the CLI surface. Linking an internal-tier crate (`ocx_store`, `ocx_project`, `ocx_package_manager`, `ocx_announce`, `ocx_shell`, `ocx_script`, `ocx_setup`) is drift, not a shortcut: those tiers carry no stability obligation. `task satellite:verify` (a `verify-deep.yml` job) builds `../ocx-mirror` at its submodule pointer against this workspace, which makes the ecosystem tier an obligation rather than a label.

## Design Principles

| Principle | Where | Why |
|-----------|-------|-----|
| **Facade** | `PackageManager`, `Index`, `Client` | Single coordination point hide subsystem complexity |
| **Strategy / trait dispatch** | `IndexImpl` (local/remote), `OciTransport` (native/test), archive backends (tar/zip) | Testability, swappable impls |
| **Composite root** | `FileStructure` wraps `BlobStore` + `LayerStore` + `PackageStore` + `IndexStore` (`index/`, the local index collection) + `SymlinkStore` + `StateStore` + `TempStore`; `--index`/`OCX_INDEX` construct a second `IndexStore` outside `FileStructure` instead of using its `index` field | Three-tier CAS: raw blobs → extracted layers → assembled packages; symlinks = mutable namespace on top |
| **Three-layer errors** | `Error` → `PackageError` → `PackageErrorKind` | Per-package diagnosis in batch ops |
| **Command pattern** | CLI: args → identifiers → manager task → report data → API output | Uniform flow input → output |
| **Ref separation for GC** | `refs/symlinks/` (install back-refs, GC roots), `refs/deps/`, `refs/layers/`, `refs/blobs/` (forward-refs) | One BFS across all three CAS tiers for reachability; lock-free |
| **Option-based results** | `IndexImpl` returns `Option` (None = not found) | Not-found not error at index layer |
| **Extension traits** | `StringExt` (slugify), `ResultExt`, `VecExt` in prelude | Ergonomic API surface no pollute core types |
| **Builder pattern** | `ClientBuilder`, `BundleBuilder` | Fluent construction with many optional params |
| **Singleton context** | CLI `Context` struct with lazy init | Avoid unused work; one init per invocation |

## End-to-End Command Flow

```
CLI command (clap parse)
  → Context::try_init() — FileStructure, Index, Client, PackageManager, Api
  → command/{name}.rs — transform identifiers → manager.task_all()
    → PackageManager — FileStructure + Index + Client coordination
      → Index (local/remote via IndexImpl) — resolve tag → digest
      → Client (OCI transport) — fetch manifest + layers
      → FileStructure — store object, create symlinks
    → Build report data from task results
  → Api.report() — Printable trait → stdout (plain/JSON)
```
## Key Concepts

Layout detail → `subsystem-file-structure.md`.

| Concept | Definition |
|---------|-----------|
| **Blob** | Raw OCI blob (manifests, image indexes, referrers) at `blobs/{registry}/{algorithm}/{2hex}/{remaining_hex}/` |
| **Layer** | Extracted OCI tar layer at `layers/{registry}/{algorithm}/{2hex}/{remaining_hex}/content/` |
| **Package** | Assembled package at `packages/{registry}/{algorithm}/{2hex}/{remaining_hex}/`; `content/` hardlinked from `layers/` |
| **Index** | One wire format (hosted `index.ocx.sh` grammar); copies differ only by location (hosted/mirrored/shipped/local), provenance (published vs OCX-derived), completeness (partial vs full-mirror). Local home = **collection** `index/{source}/`: dispatch objects only (`o/<algo>/<hex>.json`), never a leaf manifest. Resolves *version choice* offline; no part in `ocx.lock` resolution (locks are index-free). |
| **Candidate** | Symlink `symlinks/{registry}/{repo}/candidates/{tag}`, pinned at install time |
| **Current** | Floating symlink `symlinks/{registry}/{repo}/current`, set by `ocx select` |
| **Project ledger** | Flat symlink store `$OCX_HOME/projects/`: one symlink per registered project, name = 16-hex SHA-256 of canonical project dir, target = project dir; GC roots for multi-project clean. Self-link for the global toolchain is prohibited (its project dir is `$OCX_HOME`); `clean::collect_project_roots` adds an **implicit `$OCX_HOME/ocx.lock` root** instead. ADRs: `adr_project_gc_symlink_ledger.md`, `adr_global_toolchain_tier.md` D5. **Not `$OCX_HOME/state/projects/<key>/`**: same key derivation, but that holds per-project shell-activation consent stamps (deletable any time), not GC truth (`adr_shell_env_overhaul.md` Decision 2). |
| **Global toolchain** | `$OCX_HOME/ocx.toml` + `ocx.lock`, reachable only via the explicit root `--global` flag (before the subcommand); no env-var form; defined once on `ContextOptions` (peer of `--project`), never per command. Strict isolation: never composes into project resolution; `exec` reads the global file only under `--global`. Env resolution = **lock-pinned digests, offline** (`resolve_global_pinned_env`); the `current` symlink is NOT consulted, so `ocx --global update` takes effect with no select. Shell-exposed via `$OCX_HOME/env.sh` sourced from the login profile (managed block written by `ocx self setup`; runs `ocx self activate`, which applies the global tier and, in a hooked shell, records it for the prompts that follow). No static `$OCX_HOME/init.<shell>`, no PATH strip: isolation by PATH precedence. ADRs: `adr_global_toolchain_tier.md`, `handshake_toolchain_cli.md`, `adr_self_setup.md`. |
| **Digest** | SHA-256 content hash; immutable identity of a package version |
| **Tag** | Mutable alias to digest (e.g. `3.28`, `latest`) |
| **Cascade** | Publisher convention: push `3.28.1` and auto-update `3.28`, `3`, `latest` |
| **Platform** | OS/arch pair (e.g. `linux/amd64`), optionally refined by `variant` and ABI features (libc family on Linux via `os.features`, e.g. `libc.glibc`). Grammar: `os/arch[/variant][+feature[,feature...]]` \| `any`, one injective round-tripping string shared by `--platform`, `ocx.lock` keys and the build receipt `ocx package create` writes beside a bundle (`crates/ocx_cli/src/build_receipt.rs`: a build artifact with no schema, read back by `push`/`test`, never published; dependency pins carry a bare digest, no platform encoding). Resolution = directed relation `is_compatible(required, offered)` + lexicographic `select_best`, not strict equality; one shared helper across fresh-resolve, lock-read and authoring pinning. One platform per authoring invocation (no bundle-level target set); `patch sync`'s bare-invocation ship-matrix fan-out is the one sanctioned exception. Host libc detected per host by `HostCapabilities::detect` (system binary's `PT_INTERP` + arch-filtered loader scan + allowlist fallback, then `--version` banner). ADRs: `adr_platform_model_unification.md`, `adr_platform_libc_os_features.md`. |
| **Slug** | Filesystem-safe encoding: `to_relaxed_slug()` keeps `[a-zA-Z0-9._-]`, replaces the rest with `_` |
| **Identifier** | Two distinct types, no conversion either way (ocx#504). **`PackageRef`** — logical package identity a user/lock/metadata spells: `registry/repo:tag@digest` with default registry fallback; never dialled. **`OciIdentifier`** — the physical, dial-able reference `oci::Client` accepts; minted only by `Index::route*`, `OciIdentifier::parse_repository_pointer`, or `parse_target`/`as_target`/`passthrough`/`from_parts`, enforced by `oci_identifier_mint_ratchet` + compile_fail doctests. See `subsystem-oci.md` "Identifier" and `adr_index_indirection.md` C2 addendum. |
| **Manifest** | OCI image manifest or image index (multi-platform) |
| **Refs** | Sub-dirs of `packages/.../refs/`: `symlinks/` (GC roots from install symlinks), `deps/`, `layers/`, `blobs/` (forward-refs), `verified/` (publisher-check markers: regular files, outside the GC graph) |
| **Launch record** | `NAME.launch` beside a launcher: JSON, `type` first (`direct`, `package`, `deferred`, `toolchain`), at most 1 MiB, decoded and validated by `ocx_launch::launch::LaunchRecord`; the launcher reads no other file. Invariants → `subsystem-launcher.md` § Record invariants |
| **Launcher generation** | `LauncherGeneration` (`ocx_store`), 16 hex of SHA-256 over launcher blob, record schema version and `HOME_LAUNCHER_REVISION`; names `launchers/<G>/` and `deferred/<G>/`; a complete directory under the running `G` is current |
| **State** | Ephemeral registry- or subsystem-scoped runtime state at `state/{subsystem}/{key}.json`; TTL-bound; not GC-walked, with **one exception**: `state/projects/<key>/` (project-scoped), swept by `ocx clean` on the stamp's own recorded `project_dir` liveness. Examples: `state/referrers/<registry>.json` for OCI Referrers API capability cache (`adr_oci_referrers_signing_v1.md` Amendment 3); `state/trust_root/<rekor-authority>.json` (offline-verify trust root, `adr_offline_verify_trust_cache.md`); `state/projects/<key>/consent.json` (shell-activation consent stamp, `adr_shell_env_overhaul.md` Decision 2); `state/host/capabilities.json` (Linux-only libc-detection cache, `HostCapabilities::detect`, 24h TTL); `state/index_catalog/<sha256(namespace)>.json` (signed-index-catalog rollback high-water mark `{"highest_expires_at"}`, highest `expires_at` verified per source; reset by deleting the file or directory, which also clears a mark a far-future `expires_at` set); `state/telemetry/installation-id` (`adr_otel_telemetry.md`; not TTL-bound, never GC-walked). |
| **Config chain / rule set** | A `config.v2` document and the bases it `extends`, resolved on the machine and kept by digest in `$OCX_HOME/state/config-chain/`; a rule set is one `patch.v2` document (`when`/`unless` matchers, `mode`) pinned in the blob store. Patch world per invocation is v1 (descriptors) or v2 (rule sets), never mixed. `adr_patch_config_v2.md`. |

## ADR Index

Detail lives in the ADR; rows name the decision only.

| ADR | Decision |
|-----|----------|
| `adr_cascade_platform_aware_push.md` | Per-platform version filtering + index merging |
| `adr_platform_libc_os_features.md` | libc family via `os.features` + `libc.*` namespace; `can_run()` subset matcher (superseded by `adr_platform_model_unification.md` D1) |
| `adr_platform_model_unification.md` | Directed `is_compatible`/`compatibility_score`/`select_best`; canonical single-grammar platform string; `ocx.lock` V3 (only supported version, canonical-key validation, no digest-value uniqueness); single-platform resolution + authoring (`TargetPlatforms` deleted; `patch sync` keeps the one multi-platform fan-out) |
| `adr_codesign_inside_out_signing.md` | Recursive inside-out Mach-O signing |
| `adr_codesign_per_file_signing.md` | Per-file signing replaces bundle signing |
| `adr_custom_oci_identifier.md` | Custom identifier parser replaces `oci_spec::Reference` |
| `adr_mirror_source_generators.md` | Generator-based URL index for mirror sources |
| `adr_oci_artifact_enrichment.md` | Signatures, SBOMs, descriptive metadata on OCI artifacts |
| `adr_oci_referrers_discovery.md` | Referrers API for signature + SBOM discovery (superseded by v2) |
| `adr_oci_referrers_signing_v1.md` | Keyless Sigstore signing via Referrers (Slice 1: sign + verify) |
| `adr_trust_policy.md` | Identity-pinned verify via `[[trust.policy]]` in `config.toml` + `ocx.toml`; operator `config.toml` array-appends and is authoritative over project `ocx.toml` (`resolve_tiered`); most-specific-scope, ANY-of within a tier; `--certificate-identity`/`-oidc-issuer` optional when a policy matches (#98) |
| `adr_ocx_mirror.md` | Standalone mirroring binary |
| `adr_release_install_strategy.md` | Release + install phased strategy |
| `adr_sbom_attestations.md` | DSSE in-toto attestations as cosign v3 bundles over referrers; `attest`/`sbom` commands, `verify --attestation`; CycloneDX SBOM read + `--summary` |
| `adr_sbom_strategy.md` | SBOM generation approach |
| `adr_version_build_separator.md` | Underscore as build separator in version tags |
| `adr_variants.md` | Variant-prefix tags (`debug-3.12.5`), variant-scoped cascade, default-variant aliasing onto the bare track via `ocx package push --default` and `Client::merge_platform_into_index` |
| `adr_three_tier_cas_storage.md` | Blobs + layers + packages CAS |
| `adr_index_routing_semantics.md` | `IndexOperation::{Query, Resolve}`; pinned-id pulls skip tag commit |
| `adr_cli_high_low_layering.md` | High-level (project-tier) vs OCI-tier CLI split; `ocx run`; reserved `all` keyword |
| `adr_unified_launcher.md` | One launcher program + one record `NAME.launch` (tag `type`: `direct`, `package`, `deferred`, `toolchain`) on all OSes, vendored and home. Key `LauncherGeneration`; package launchers `<package dir>/launchers/<G>/` written on first use, deferred `deferred/<G>/…`, toolchain render `shells/default-<16 hex>/` behind a switched `active`, marker `render_marker.json`; every directory built in staging and published by one rename or link switch; `ocx clean` the only retirer of a superseded generation or render directory (first use may replace an incomplete directory of the running generation). Directories older releases wrote are never written, renamed or deleted |
| `adr_windows_exe_shim.md` | Native `.exe` shim replaces the `.cmd` launcher (no `.cmd` emitted, PATHEXT machinery removed, BatBadBut `%*` eliminated); committed-blob embed; `.shim` sidecar format superseded by `adr_unified_launcher.md` |
| `adr_project_gc_symlink_ledger.md` | `$OCX_HOME/projects/` as project GC ledger (supersedes `adr_clean_project_backlinks.md`) |
| `adr_global_toolchain_tier.md` | Explicit `--global` toolchain tier, strict isolation, no implicit home fallback (supersedes Amendment C of `adr_project_toolchain_config.md`) |
| `handshake_toolchain_cli.md` | **AUTHORITY for current CLI model**: `ocx package` group (OCI tier); root `ocx [--global] env [--shell]` (`--global` a root flag before the subcommand); `ocx shell` carries `{completion, state}`; root `install/uninstall/select/exec/deselect/which/deps/ci/shell hook/init/env` removed (exit 64); activation via `$OCX_HOME/env.sh` block-marker; no PATH strip. Decisions 3/4/6/7 of `adr_global_toolchain_tier.md` superseded here. Per-command `--global` and `with_command_global` deleted 2026-05-17 |
| `adr_progress_architecture.md` | Span-free progress: `ocx_console::progress::ProgressManager` owns `indicatif::MultiProgress`; RAII guards (`Spinner`/`BytesBar`); `tracing-indicatif` dropped; fmt logs route through `ProgressManager::writer()`. Kills the sharded-registry clone-after-close panic by construction |
| `adr_ci_env_export_flag.md` | CI export as `--ci[=provider]` on `ocx env`/`ocx package env`, not a command; GitHub autodetected two-file sink (no `--export-file`); GitLab JSON-lines, stdout default / `--export-file`; `--ci` ⟂ `--shell` |
| `adr_self_setup.md` | `ocx self setup`: bootstrap + env shim write + managed RC block (`# >>> ocx v1 <hash> >>>`); exit 81 (`PolicyBlocked`) for user-edited blocks (was `DirtyRcBlock` 82; amended by `adr_exit_code_taxonomy.md`). 4C's post-swap refresh deleted by `adr_self_update_handoff.md` |
| `adr_self_update_handoff.md` | **(Accepted)** `ocx self update` pulls with `select=false`, then spawns the new binary as `ocx self setup <tag>@sha256:<hex> --handoff`, whose phase 1 selects: an update applies version N's setup contract. Select-last = commit point (failed setup leaves the machine byte-identical). Verdict = **canonicalized `current` symlink**, never the child's exit code; `Pulled { handoff: Option<HandoffFailure> }` exits 75. Hidden `--handoff` threads to `apply_target`'s `heal_only`, passed unconditionally (heal, never introduce). `--no-modify-path` and `--profile`/`--no-profile` persist as `[shell] modify_path` / `[shell] profiles`, written only when explicitly given; `profiles` absent = auto-detect, `[]` = no blocks, a set list replaces detection, never unions. `toolchain-dir` → `toolchain_dir`. **The hand-off takes effect only from the update *after* the one installing it** |
| `adr_exit_code_taxonomy.md` | **(Accepted)** Exit codes and `error.kind` name the caller's next action, never a feature: 14 `ExitCode` / 11 `ErrorCategory`; 83–87 retired forever (`ocx_exit::RETIRED`), 82 reused once as `Unsupported` before the baseline; feature identity = `error.detail` slug, ≥3 distinct slugs per code. Enforced by IC-22 (`subsystem-interface-contract.md`) |
| `adr_cli_plugin_pattern.md` | Git-style `ocx <name>` → `ocx-<name>` PATH dispatch; plugins inherit parent env (trust boundary); built-ins always shadow |
| `adr_index_indirection.md` | One index format, many copies (location/provenance/completeness); `LocalIndex` owns the local **collection** (home `--index` ▸ `OCX_INDEX` ▸ `$OCX_HOME/index`, one subtree per source, outside GC graph); object store holds dispatch objects only, leaf manifests never copied, absence ⇒ image-index self-heal from blob store, digest-verified; crash-safe per-package updates; index resolves *version choice* only, `ocx.lock` is index-free; logical-identity keying with transport-only physical refs; keep tags (`__ocx.keep.<algorithm>-<hex>`) default-on at push; index.ocx.sh two-hop client (root→dispatch, yank/deprecation surfacing, authored `c/index.json`, no catalog sync) + `[registries."<ns>"] index` selector + `[mirrors]` registry/index split (F5); components `LocalIndex`/`OcxIndex`/`OciIndex`/`ChainedIndex`; `TagLock`/`TagStore`/`TagGuard` deleted, no migration |
| `adr_oci_index_only_dispatch.md` | `o/` holds OCI image indices verbatim, indices-only (no bare-manifest tags recorded); reserved tags (`__ocx*`, incl. keep tag, plus frozen legacy `sha256.<hex>`) never versions; supersedes `adr_index_indirection.md` A2/A3/C1/D/F1/F4 |
| `adr_managed_config_tier.md` | **(Amended by `adr_patch_config_v2.md`)** `[managed]` tier (One-Way-Door Medium): seed pointer in `config.toml` → operator-published `config.toml` package (config-as-package), identity-gated snapshot merged as a synthetic 5th precedence tier; `ocx config push`/`update` reuse ordinary package machinery |
| `adr_patch_config_v2.md` | **(Accepted)** Second-generation managed config and patches: `config.v2` layered documents (`requires`, `extends`, `[[successor]]`, `[facts]`, `patches.sources`; chain resolved on the machine, kept in `state/config-chain/`) and `patch.v2` rule sets (`when`/`unless` matchers `literal`/`glob`/`version`/`present`/`always`/`script`, `mode = strict\|required\|optional`) as zero-layer OCI image-manifest artifacts. Signatures are referrers, verified as a gate on what enters accepted state, never at load or compose. `OCX_PATCH_SNAPSHOT` v3 pins rule sets; one patch world per invocation. New edges `ocx_script → ocx_package`, `ocx_package_manager → ocx_script`. Adds `ocx config upgrade`, `ocx config why`, `ocx patch push`. **Amends** `adr_managed_config_tier.md` and `adr_infrastructure_patches.md` (descriptor stays the v1 format) per ADR § 3 |
| `adr_project_toolchain_links.md` | **(Proposed)** `.ocx/toolchain/<group>/<entry>` link tree beside `ocx.toml` (global: `$OCX_HOME/toolchain/`, outside GC graph); lock-entry links target the package root in both materialization states; per-site resolver `install_path` override; heal-before-emit; junctions on Windows; following/pinned as `EnvScope::Project` field (`--pinned` on `env`+`exec`). Amended by `adr_toolchain_activation.md` (`bin/` inside `toolchain/`; `[toolchain] dir`/`links` replaced by `config.toml` `toolchain_dir` + `ocx.toml` `pinned`) |
| `adr_toolchain_activation.md` | **(Accepted, amended — closed depth-1 tree)** Activation where the per-prompt hook cannot reach. `<home>/toolchain/` renders `shells/default-<16 hex>/bin/<name>` launcher **trampolines** (record type `toolchain`, baking tier, project root and `ocx` path) reached through `active/bin/<name>` (default group; per-package closure env; strict charset validator on group names and `[tools]` keys); links at `links/<group>/<entry>/`. `ToolchainStore` is the **global** `FileStructure` field; a project home is the `ToolchainHome` from `project::resolve_toolchain_home`. `ocx.toml` keys `activate = env\|bin\|none` (default `env`) and `pinned`, resolved by `Ladder<T>` (`OCX_TOOLCHAIN_ACTIVATE`/`OCX_TOOLCHAIN_PINNED` are the **weakest** tier, not overrides; `ocx self setup --toolchain-activate` persists the mode); `config.toml` `toolchain_dir` (project-only, keyed `<dir>/<project-key>/`, refused unless inside `$HOME`/`%USERPROFILE%` or `$OCX_HOME`, or if it names a filesystem/system prefix or is not owner-owned and non-world-writable). `ocx pull` always renders (`shells/<render_dir_name>/bin` = default group, `links/` = pulled groups: default on a bare pull, `-g` chooses others; `--dry-run` reports the delta, **no heal**); `add`/`remove`/`lock`/`update` re-render; consent is NOT materialization. Render writes a **stamp** under `state/` (names, bodies, link targets); the hook emits the project's `<home>/toolchain/active/bin` only in `bin` mode, only when the stamp matches and lock-only link heal passes; the global tier contributes `$OCX_HOME/toolchain/active/bin` in `bin` mode only, and `ocx_install_bin_path` is added in every mode when `PATH` lacks it (A-17). The entries `ocx self setup` registers belong to the host: the hook neither adds, moves nor deletes them. Name set = one shared algebra (consumers: `ocx env`, `inspect --closure`, `prepare_lazy`, rendered launcher dir) over `binaries` ∪ `entrypoints` claims of roots **and every interface-admitted dependency**: never a directory scan, no `bin_scan` fallback, **no denylist and no refusal**, `ocx` itself included (the shipped `ShimNameShadowsOcx` refusal is relaxed: a project may pin its own ocx); collisions last-walked-wins at debug plus `ocx inspect`, no WARN tier. `ocx self setup` registers `ocx_install_bin_path` then `$OCX_HOME/toolchain/active/bin` at session level per platform with per-format encoding refusals (Windows `HKCU\Environment` `REG_EXPAND_SZ` + idempotent merge + `SendMessageTimeoutW`, never `setx`, `%` refused; Linux `environment.d` co-primary with `~/.profile`, newline/`$` refused; macOS LaunchAgent `RunAtLoad` plist 0644 with a composed literal from `launchctl getenv PATH`, XML-escaped). Addendum C-071…C-084: depth 1 is a closed set `{.gitignore, active, links/, shells/}`, user names live under `links/<group>/<entry>`; `active` links to the current `shells/default-<16 hex>/`; `bin()` = PATH-facing `<root>/active/bin`, `shell_bin()` = physical render target; the `bin` name reservation is deleted; consumers read `toolchain_bin` from `ocx shell state` |
| `system_design_toolchain_activation.md` | **(Draft)** Companion design record: C4 levels, four flows, data contracts, type signatures, failure/self-heal table, NFRs; trade-offs live in the ADR |
| `adr_live_env_reload.md` | Superseded in full by `adr_shell_env_overhaul.md` (typed three-way reconciler proposal vs `OCX_PATH_BACKUP` stash/restore and direnv-style diff) |
| `adr_shell_env_overhaul.md` | Typed, provenance-tagged three-way per-prompt reconciler (desired D / current C / private `__OCX_ENV_STATE` ledger L) on `ocx self activate`'s hidden `--reconcile` arm; project-scoped consent stamps `state/projects/<key>/consent.json` gate activation (`paths`/`namespaces` grants, `ShellConsent` `deny_unknown_fields` carve-out); `[shell]` section (`hook`/`completions`); read-only `ocx shell state` (Decision 10). Amends `handshake_toolchain_cli.md` §2 + §7/§7a |
| `adr_interpolation_token_grammar.md` | Unified `${…}` grammar, one single-pass scanner (`metadata/template/scanner.rs`); recognised bodies `self.installPath` (+ `installPath` alias), `self.env.KEY`, `deps.NAME.installPath`, each with optional `:native`/`:posix`; `$${` the only escape; closed-world (D3): unrecognised token refused, never passed through; refusal scoped to resolution not reading (D14): `pull`/`install`/`inspect`/`deps`/`which` echo it verbatim, `env`/`exec`/`run`/compose/`package create`·`push` refuse (exit 65); three-branch diagnostic (D13); supersedes `adr_entrypoint_args_interpolation.md` D6's claim about the implementation, keeps its decision |
| `adr_index_sync_performance.md` | **(Proposed)** `ocx index sync`/`update` resilience without stored remote state: auth request-cache coalescing + host-level 401 purge (D-001–D-003a), per-package root-fetch coalescing (D-004/D-005), partial-commit by content digest (D-008), retry ladder with full-jitter backoff + clamped `Retry-After` (D-010), eviction-on-read for `ocx_util::singleflight::Group` (D-005a) |
| `adr_announce_diverged_branch_rebuild.md` | A `Diverged` announce branch under an open pull request is `BranchState::Stale`: root rebuilt on the index base with the branch's tag delta carried forward (base wins on shared key), ref repointed with `RefUpdate::Reset`; `Forge::pull_request_mergeability` is a tripwire on the unchanged path only, `Conflicting` → `PullRequestUnmergeable` (exit 65). Invariant (#228): no tag announced into an open pull request is lost, no committed row lacks its object (carried row's object copied from the stale head, digest-verified, else tag re-observed) |
| `adr_exec_resolution_record.md` | Pre-exec JSON record per launch frame (`ocx exec` / `package exec` / `launcher exec` / `launcher shim`): resolved closure + leaf executable, to an operator-designated `[records]` sink; `pkg:oci` purl + in-toto `ResourceDescriptor`; fail-closed under a SYSTEM-scope lock; two records per entrypoint/deferred invocation joined by content digest (#214) |
| `adr_crate_split_workspace.md` | **(Accepted; delivered)** `ocx_lib` dissolved into responsibility-derived `ocx_*` crates (`scripts/crate_map.toml`; `ocx_exit` = SDK seam); satellite linking rule; tiered verification (`task` / `verify:scoped` / `verify`; smoke tier, suite floors, test-diff guard) |
| `adr_index_claim_command.md` | **(Accepted)** `ocx package claim`: renders + writes the index entry ahead of `announce` (`--output` \| pull/merge request); owners forge-neutral (`LOGIN` or `LOGIN:ID`); `--transport git`/`api`; self-hosted host REQUIRES `--forge` (never probed). Amended: a re-claim, not a refusal: `ClaimError::PackageAlreadyClaimed` deleted; owners union by forge id, `desc` re-observed every claim, byte-identical output reports `Unchanged`, no request. Only `RootNameMismatch` / `RepositoryMismatch` refuse (exit 65) |
| `adr_project_toml_rename_publish.md` | **(Accepted)** `ocx.toml` published by atomic rename; content-keyed lock under `$OCX_HOME/locks` replaces a mutex on the data file, so a reader always sees one whole document and no `.ocx-lock`/`ocx.toml.lock` sidecar is written. Supersedes `adr_project_lock_inplace.md`; amends `adr_file_lock_unification.md` Decision 3 for `ocx.toml` only |
| `adr_bazel_build_adoption.md` | **(Proposed)** Bazel 9.2.0 under Taskfile (`task verify` stays the gate) across per-crate `rust_test`, CI unit-test lane, casts + website rule, acceptance as `local` `sh_test`s; toolchain choice moved to rules_rs (`adr_bazel_rules_rs_migration.md`). `ocx.lock` is the pin authority (Bazel from `ocx.sh/bazelbuild/bazel`, tools from `rules_ocx`); `.bazelversion` kept for BZL-FLAG-01 behind a drift check, a **named override** of `bazel-quality.md`'s "through `bazelisk`, never a `bazel` on `$PATH`". Cache: disk → read-only remote → main-lane-only writes, no RBE; `bazel-cache.ocx.sh` reads are **401, not anonymous**, so same-repo lanes and the local loop take a read-only credential, fork PRs disk cache only. Conditional: WP-0's `bazel-adopt` decision file keeps no-go authority. `plan_bazel_cargo_port.md` = follow-on port of doctests, clippy, rustdoc, schema generation |
| `adr_bazel_rules_rs_migration.md` | **(Accepted)** Bazel Rust graph moves from rules_rust + crate_universe to `rules_rs` (crates from `Cargo.lock`, no repin or `bazel:bootstrap`) + hermetic `llvm`; cross-build every platform from Linux. Supersedes the toolchain choice of `adr_bazel_build_adoption.md` |
| `adr_test_speed_tiers.md` | **(Accepted; AM-1…AM-8 binding)** Tiered cache-driven verification: placeholder provenance under `__testing` + release byte scan (C-PROV); lint tier `test/lint/` (uncached, floored, budgeted; C-LINT); inner loop = `bazel:test:unit` + per-crate clippy + lint tier + `test:smoke` + `test:scoped` over `test/scoped_rows.toml` rows and `command` markers, `ocx` off `TABLE_ESCALATES` (C-ROWS); full acceptance at WP merge and finalize enforced by `commit_gate.py`'s merge clause (C-TIER, C-AGENT); acceptance verdicts cache on local disk only, `UNCACHED_MODULES`/`external` for modules with unproven input closure (C-ESC, C-UNCACHED); port-down of acceptance cases to Rust = classification + pilot gated on GO/NO-GO (C-RUBRIC) |
| `adr_otel_telemetry.md` | **(Accepted)** Usage telemetry as an OBS-12 exemption, ten conditions: off by default, armed by `OCX_TELEMETRY` or `[telemetry] enabled`, one OTLP/HTTP logs request per command at its end (wire contract v1), never from the exec family or per-prompt commands. `OCX_TELEMETRY=log` prints the one record as a JSON line on stderr, opens no socket and writes no installation id. CI runs mint no id. `OCX_CONFIG` becomes a path list |
| `adr_package_export_import.md` | **(Accepted)** `ocx package export`/`import` and root `ocx export`/`import` over blob directories: export dir = `index/` + `blobs/` + `ocx-export.json`; read-only `--blob-dir` list + one writable `--cache-dir`; lookup order home → blob directories → blob cache → network; report roots `export`/`import`, slugs `blob_dir_not_found`, `export_not_found` (79), `export_dir_invalid` (65); `--archive` packs the same layout into one file, import reads a regular file as an archive |
| `adr_interface_freeze.md` | **(Accepted)** The 0.7.0 interface freeze: naming rule R1-R12, pins K1-K18 and P1-P9 (exit 88 and the script lane included), stable/experimental/internal levels, root `schema_version` bump per renamed root |
| `adr_ocx_version_selection.md` | **(Proposed)** A project (`use-version` in `ocx.toml`, `[self]` in `ocx.lock`) or a call (`--use-version`, `OCX_USE_VERSION`) chooses the OCX version that answers; the installed OCX proves it is a published `ocx.sh/ocx/cli`, then hands over once (marker `__OCX_HANDOVER`); a list of forms frozen from 0.7.0 on |

ADRs live in `.claude/artifacts/adr_*.md`. Read relevant ADRs before decisions in the same domain.

## Code Style Conventions

Enforced by reviewer:

| Convention | Rule | Deviation = Bug |
|------------|------|-----------------|
| **Type names** | Full descriptive names (`OperatingSystem`, `Architecture`), not `Os`, `Arch` | Abbreviated type names |
| **Fleet forward-compat on fleet-read config** | No `deny_unknown_fields` anywhere in the `Config` tree (root sections and every nested table: `[registry]`, `[registries.<name>]`, `[mirrors."<host>"]`, `[patches]`, `[managed]`): unknown fields are ignored. `[managed]` makes one `config.toml` fleet-wide, so a payload written for a newer ocx must degrade to its known parts, never fail the whole file on older binaries. Typo detection belongs to the published JSON schema, not the deserializer. A change tolerance cannot cover (a key's meaning or value shape) ships under a new tag, not a stricter parser. See the 2026-07-31 amendment in `adr_managed_config_tier.md`. **Carve-out (`adr_shell_env_overhaul.md` Decision 4):** a consent-bearing table is exempt, because dropping an unknown *narrowing* key **widens** trust: the one direction fleet forward-compat must not take. `ShellConsent` (reachable from `Config`) carries `deny_unknown_fields`, and its `namespaces` field deserializes through a strict `ConsentScopeSpec` wrapper that refuses unknown keys; `ShellConfig.hook`/`.completions` stay tolerant. Same reasoning as `trust.rs:252-257` for `[[trust.policy]]`'s `Set` variant. | `deny_unknown_fields` on any struct reachable from `Config`, **except** a consent-bearing table under the carve-out |
| **Module structure** | One concept per file, deep nested modules (`platform/operating_system.rs`); no `mod.rs`, use named module files | Monolithic files, `mod.rs` files |
| **Internal enum exhaustiveness** | Omit `#[non_exhaustive]` on internal non-error enums so matches stay total across the workspace; the binary is the only consumer. **The error-enum exemption holds only while no crate outside the declaring one matches the enum.** `#[non_exhaustive]` is inert in-crate; once a match crosses a crate boundary it forces a `_ =>` arm there, and a variant added later reaches it silently instead of failing the build. Exit-code classifiers live in `ocx_cli`, so every error enum they match (45) carries no attribute. Four keep it because their pre-split match was deliberately not total: `AnnounceError` and `ForgeError` (both `_ => None`, a documented "no code for this" default), plus two whose wildcard is over a *foreign* `#[non_exhaustive]` enum (`docker_credential::CredentialRetrievalError`, `std::io::ErrorKind`). An enum nothing outside its crate matches stays exempt. | `#[non_exhaustive]` on a closed internal enum, or on an error enum a downstream crate matches |
| **Test-only seams** | Force test state via the canonical seam pattern, never a bespoke override: gate `#[cfg(any(test, feature = "__testing"))]`, name env vars `__OCX_*` (double underscore), keep them out of user docs, give them no user-facing `Propagation` class. Convention + reference impl: [`subsystem-tests.md`](./subsystem-tests.md) "Test-Only Seams". | New `cfg(test)`-only override or a non-`__OCX_` env var for a test seam |

## Where Features Land

| Feature type | Location | Notes |
|--------------|----------|-------|
| New CLI command | `crates/ocx_cli/src/command/` | One file per command, command pattern |
| Project-tier env-composition command | `crates/ocx_cli/src/command/toolchain_exec.rs` | Mirror of OCI-tier `exec.rs`; `load_project_with_lock` from `app/project_context.rs`, then `compose_tool_set` + `expand_all_keyword`, then `child_process::exec` |
| Toolchain env exporter (project + global) | `crates/ocx_cli/src/command/toolchain_env.rs` | Root `ocx [--global] env [--shell[=NAME]]`; format = context concern (root `--format`, default plain; no subcommand `--format`); `--shell` is the eval-safe channel; reuses `resolve_env` → `composer::compose` |
| OCI-tier package primitives group | `crates/ocx_cli/src/command/package.rs` | `ocx package {install,uninstall,select,deselect,exec,env,which,deps}`; root forms removed (exit 64) |
| Shared shell emit helper | `crates/ocx_cli/src/app/conventions.rs` | `emit_lines(shell, &[Entry])` for `ocx env`, `ocx package env`, `ocx direnv export` |
| Shared project-resolve prologue | `crates/ocx_cli/src/app/project_context.rs` | `load_project_with_lock` for `pull.rs` and `toolchain_exec.rs`; returns owned `ProjectContext` (no borrow on `Context`) |
| New task method | `crates/ocx_package_manager/src/tasks/` | Add error variant to `error.rs` if needed |
| New output format | `crates/ocx_cli/src/api/data/` | Impl `Printable` |
| New storage path | `crates/ocx_store/src/file_structure/` | Add to appropriate store |
| New index operation | `crates/ocx_index/src/` | Impl on `IndexImpl` |
| New metadata field | `crates/ocx_package/src/metadata/` | Update types + schema + docs |
| New acceptance test | `test/tests/test_*.py` | Use fixtures, keep isolation |
| Project config mutation | `crates/ocx_project/src/mutate.rs` | `add_binding_in_memory` / `remove_binding_in_memory` under `MutationGuard`, and `init_project`; `ocx.toml` and `ocx.lock` published by tempfile + atomic rename (`publish_by_rename` → `replace_user_file`), serialized by a `lock_scoped` mutex under `$OCX_HOME/locks` via `acquire_project_lock`; never a lock on `ocx.toml` itself |
| Shell integration (env shims + RC blocks) | `crates/ocx_setup/src/` | `ocx self setup` orchestrator; modules `bootstrap`, `rc_block` (fence state machine + diff-gate), `shims` (env.* consts + atomic write), `profiles`, `error` |
| Per-prompt reconciliation, **pure** pieces | `crates/ocx_shell/src/shell/reconcile.rs` (+ `reconcile/{ledger,plan,fingerprint}.rs`) | Three-way planner (D / C / `__OCX_ENV_STATE` ledger L), carrier codec, fingerprint fold; each pure and testable alone (`adr_shell_env_overhaul.md`) |
| Per-prompt reconciliation, **sequencing** | `crates/ocx_package_manager/src/activation.rs` | Order binding the pure pieces: resolve global tier, evaluate consent over the walk's project, compose only what consent authorized, diff, record. Driven by `ocx self activate --reconcile` (applies) and `ocx shell state` (reports), one shared derivation. `Context`-free: every input a plain field on `SessionInput`. **Under `package_manager/`, never `shell/`**: `project::consent` reads `shell`, so sequencing under `shell/` closes a `use` cycle that does not compile across a crate boundary (addendum A-45) |
| Project activation consent | `crates/ocx_project/src/consent.rs` | `evaluate()`: stamp/paths/namespaces predicate gating whether a project's `ocx.toml` may compose; stamp at `state/projects/<key>/consent.json` |
| JUnit XML report writer | `crates/ocx_cli/src/api/junit.rs` | `ocx package test --junit` sidecar; `quick-junit` kept out of tier crates (application-layer reporting); output-channel exception in `subsystem-cli-api.md` Output architecture |
| TLS trust material (`extra_ca_certs`/`extra_ca_certs_pem`, Sigstore trust-services root view) | `crates/ocx_util/src/tls.rs` | `resolve_extra_roots`, `sigstore_extra_roots`/`install_sigstore_roots`, `ExtraRoots` parsing/probing (ocx#448). Distinct from `trust.rs`'s `[[trust.policy]]` signer-identity pinning |

## Cross-Cutting Modules

No dedicated subsystem rule; serve multiple subsystems. Each row names its crate:

| Module | Purpose | Used By |
|--------|---------|---------|
| `ocx_util::archive` | Tar/zip extraction + bundling, pluggable backends | Mirror pipeline, package creation |
| `auth/` | `AuthType` enum with env var + docker cred fallback | OCI Client |
| `ci/` | `CiFlavor` enum + `Flavor` trait; GitHub Actions (`$GITHUB_ENV`/`$GITHUB_PATH` two-file sink) and GitLab CI/CD (`gitlab_flavor.rs`, JSON-lines `{"name","value"}`, no path channel, stdout/`--export-file`); `detect()` autodetect. Both gate env-var keys via the shared `env::is_valid_env_key` (same validator as the shell emitters) and skip invalid keys; GitHub also rejects newline-bearing `$GITHUB_PATH` values (env-injection, CWE-77 / CWE-426). Path-prepend semantics in `ci::prepend_existing`. Wired via `--ci[=provider]` on `ocx env` / `ocx package env` (NOT the deleted `ocx ci`). ADR `adr_ci_env_export_flag.md`, `handshake_toolchain_cli.md` §6 | `ocx env`, `ocx package env` (via `conventions::export_ci`) |
| `shell/` (`shell.rs`, `shell/reconcile.rs`, `shell/hook.rs`, `shell/coexistence.rs`) | `Shell` export helpers (`export_path`/`export_constant`/`export_list`/`remove_list_element`/`unset`/`emit_message`) + `conventions::emit_lines`; key validation via shared `env::is_valid_env_key`; `reconcile.rs` three-way planner; `hook.rs` per-shell prompt-hook registration + `ocx` wrapper; `coexistence.rs` detects a live direnv/mise session to yield to. **`shell/` is pure and must not import `crate::project`**: sequencing lives at `crate::package_manager::activation`, and the `shell_does_not_import_project` directory-walk test in `package_manager/activation.rs` holds the boundary (A-45). Root `ocx shell hook`/`init`/`env` **commands** are removed; the per-prompt hook is not (it rides `ocx self activate`'s hidden `--reconcile` arm) | `ocx env`, `ocx package env`, `ocx direnv export`; `ocx self activate --reconcile` (applies), `ocx shell state` (reports) |
| `ocx_util` (whole crate) | Extension traits + async + fs helpers; see [Utility Catalog](#utility-catalog) | Everywhere (`ocx_util::prelude` for extension traits) |
| `ocx_util::compression` | Compression level config | Archive, OCI push |
| `codesign/` | macOS ad-hoc code signing for Mach-O | Package extraction |
| `shim.rs` | Arch-gated `include_bytes!` of the committed launcher blobs (six targets, each ≤ 640 KiB) + per-target `RECORDED_SHA256` canary; `host_blob()` is `None` on a host with no blob. `launcher_generation.rs` hashes blob + record schema + revision into `LauncherGeneration`. See `adr_unified_launcher.md` | Launcher generation (`launcher::generate`) |

## Utility Catalog

**Rule: before writing a small helper inside a module, check this table.** A reinvented helper = wasted effort + drift. If a new helper is broadly applicable, upstream it to `utility/` (or a crate-root module for linking/locking primitives) in the same change and re-export via `prelude` when universally useful.

| Need | Use | Where |
|---|---|---|
| Append extra extension (`foo.json` → `foo.json.lock`) | `Path::with_added_extension(..)` | std (stable) |
| Read / write JSON with path-context errors | `SerdeExt::read_json` / `write_json` | prelude |
| Slugify for filesystem | `StringExt::to_slug` / `to_relaxed_slug` | prelude |
| Sorted / dedup `Vec` | `VecExt::sorted` / `unique_clone` | prelude |
| Ignore `Result` deliberately | `ResultExt::ignore` | prelude |
| Cross-process advisory file lock, RAII, in-place I/O via the lock-owning handle | `ocx_util::fs::LockedFile` (+ `LockedJsonFile<T>` / `LockedTomlFile<T>`) | `crates/ocx_util/src/fs/locked_file.rs` |
| Advisory lock keyed by a guarded directory's file identity, homed in a central sharded `locks/` root (never a sidecar beside the data) | `ocx_util::fs::lock_scoped(locks_root, scope, guarded_dir, discriminator, timeout)` | `crates/ocx_util/src/fs/scoped_lock.rs` |
| Content-addressed blob write/read (tempfile + atomic rename + Windows retry-with-backoff) | `BlobStore::write_blob` / `read_blob` | `crates/ocx_store/src/file_structure/blob_store.rs` |
| Per-pull singleflight dedup of concurrent same-digest blob writes | `package_manager::tasks::pull_local::PullCoordinator` (wraps `singleflight::Group<oci::Digest, ()>`) | `crates/ocx_package_manager/src/tasks/pull_local.rs` |
| RAII delete-path-on-drop guard | `ocx_util::fs::DropFile` | `ocx_util/src/fs/drop_file.rs` |
| Watch-based async singleflight | `ocx_util::singleflight` | `ocx_util/src/singleflight.rs` |
| Blocking work that may never return (network drive): a thread that is never joined, optional deadline | `ocx_util::detached::{run, run_within}` | `ocx_util/src/detached.rs` |
| Duration, size and prune-interval spellings of config keys, flags and variables | `ocx_util::value_format::{DurationValue, SizeValue, PruneInterval}` | `ocx_util/src/value_format.rs` |
| Which entries an age and a size limit do not keep, oldest first (no file access) | `ocx_util::retention::select` (`RetentionPolicy`, `Candidate`) | `ocx_util/src/retention.rs` |
| Set a file's times to "now" as its file system sees it | `ocx_util::fs::touch_now` | `ocx_util/src/fs/touch.rs` |
| Parallel directory walk with pruning | `ocx_util::fs::{DirWalker, WalkDecision}` | `ocx_util/src/fs/dir_walker.rs` |
| Lexical path normalize / containment check (no FS I/O) | `ocx_util::fs::path::{lexical_normalize, escapes_root, validate_symlinks_in_dir}` | `ocx_util/src/fs/path.rs` |
| Join an untrusted relative path under a containment root (lexical, host-independent Windows drive/UNC/verbatim rejection); bounded non-escaping relative-path newtype for untrusted annotation input | `ocx_util::fs::path::join_under_root` + `RelativePath` | `ocx_util/src/fs/path.rs` |
| Move directory (same-filesystem rename, overwrite-safe) | `ocx_util::fs::move_dir` | `ocx_util/src/fs.rs` |
| Remove a package tree (read-only directories). Packages are removed **only** this way, never `remove_dir_all` | `ocx_util::fs::protected_tree::remove_tree` (`remove_tree_blocking`) | `ocx_util/src/fs/protected_tree.rs` |
| Rename with Windows transient access/lock retry (`ERROR_ACCESS_DENIED`/`ERROR_SHARING_VIOLATION` backoff; directory sibling of `persist_temp_file`; single rename off-Windows) | `ocx_util::fs::rename_with_windows_retry` | `ocx_util/src/fs.rs` (used by `move_dir`, `finalize_layer_dir`) |
| Atomically publish a written `NamedTempFile` (Windows transient-lock retry; blocking, wrap in `spawn_blocking`) | `ocx_util::fs::persist_temp_file` | `ocx_util/src/fs.rs` (the one atomic-publish primitive; used by `BlobStore::write_blob`) |
| Atomically write bytes to an ocx-owned state file: `0o600` on Unix, replaces whatever is at the path (temp-in-parent → `persist_temp_file`; parent must exist; blocking) | `ocx_util::fs::write_private_file_atomic` | `ocx_util/src/fs.rs` (used by referrers + trust-root caches, managed-config snapshot/pause, setup shims) |
| Replace a user-owned file: follows a symlink, keeps mode and owner, umask default for a new file (refuses a link not created by the current user or root, or not to an existing regular file; blocking) | `ocx_util::fs::replace_user_file` | `ocx_util/src/fs.rs` (used by `publish_by_rename`, setup profiles, `config.toml`, docker `config.json`) |
| Same for an append-only destination where a chosen name must never be replaced (`PersistOutcome::Occupied` hands the tempfile back for a retry under a fresh name; device+inode identity check against the occupant, not link count, resolves the NFS lost-reply `EEXIST`) | `ocx_util::fs::persist_temp_file_noclobber` | `ocx_util/src/fs.rs` (used by the execution-record sink) |
| Probe path existence, swallow I/O errors as `false` with debug log | `ocx_util::fs::path_exists_lossy` | `ocx_util/src/fs.rs` |
| Refuse a destination whose ancestor chain contains any symlink (security guard) | `ocx_util::fs::refuse_if_symlink_in_path` | `ocx_util/src/fs/symlink_walk.rs` |
| Same-filesystem check (Unix dev / Win32 GetVolumePathNameW) | `ocx_util::fs::same_filesystem` | `ocx_util/src/fs/same_filesystem.rs` |
| Verify path is absent or an empty directory | `ocx_util::fs::ensure_empty_or_absent` | `ocx_util/src/fs/empty_or_absent.rs` |
| Read a whole file under a byte ceiling, refusing non-regular files (blocking); separates over-cap / not-a-regular-file / I/O so each caller maps its own error | `ocx_util::fs::read_bounded(path, cap)` | `ocx_util/src/fs/bounded_read.rs` |
| Hardlink file (dedup layer into package) | `hardlink::create` / `update` | `crates/ocx_store/src/hardlink.rs` |
| Create / update / probe symlink (cross-platform, junction-aware) | `ocx_util::fs::symlink::create` / `update` / `remove` / `is_link` | `crates/ocx_util/src/fs/symlink.rs` |
| Assemble a layer's content tree into a package (hardlinks + symlinks); layout-aware entrypoint applies per-layer strip + output prefix before the overlap merge | `file_structure::assemble_from_layer(s)` / `assemble_from_layers_with_layouts` + `LayerPlacement` | `file_structure/assemble.rs` |
| Boolean-like env string (`true/1/yes/on`) | `ocx_env::BooleanString` | `ocx_env/src/boolean.rs` |
| Forward child `ExitStatus` to process `ExitCode` (Unix passthrough, Windows saturate) | `ocx_util::child_process::propagate_exit_code` | `ocx_util/src/child_process.rs` |
| Move-to-front dedup of a `PATH`-style value (drop empties + existing occurrence, prepend; `OsStr`-native via `std::env::split_paths`) | `ocx_launch::move_to_front` | `ocx_launch/src/lib.rs` |
| Remove one segment from a `PATH`-style value (inverse of `move_to_front`, same quote-strip/case-fold precondition as the emitted shell arms) | `ocx_launch::remove_segment` | `ocx_launch/src/lib.rs` |
| File error with path context | `ocx_util::error::FileError::new(path, io_err)` | `crates/ocx_util/src/error.rs` |
| Seed a hand-rolled `reqwest::ClientBuilder` with bundled Mozilla CA roots | `ocx_util::tls::seed_embedded_roots` | `ocx_util/src/tls.rs` |

## Locking Policy

| Data shape | Mechanism |
|---|---|
| Stable inode, edited in place | `LockedFile`: lock the data file itself |
| Atomic-rename-replaced data (inode rotates) | `lock_scoped` into `$OCX_HOME/locks`; never a persistent sidecar; sidecars outside `$OCX_HOME/locks` are a review Block-tier finding. `ocx.toml` is here (`acquire_project_lock{,_for_file}`, scope `project-mutate`): the mutation lock never sits on the manifest itself, since the rename it publishes through would strand the lock on the orphaned inode. |

**Check std first, then this catalog, then invent.** Most small-helper needs are covered by `std::path`, `tokio::fs` or an entry above. A new entry here stays one line; impl details go in the target module's doc comment.
