---
paths:
  - crates/ocx_store/src/**
  - crates/ocx_util/src/fs/symlink.rs
---

# File Structure Subsystem

## Design Rationale

Old `objects/` tree mixed raw OCI blobs, extracted layers, assembled packages: broke cross-repo dedup (repo in CAS path), blocked shared layers, no home for non-extracted blobs (signatures, SBOMs). Three tiers, one lifecycle each:

- **`blobs/`** — raw OCI content (manifests, compressed layer archives); key registry + digest; never extracted
- **`layers/`** — extracted layer trees shared across packages; key registry + digest; dedup unit for multi-layer packages
- **`packages/`** — assembled packages; key registry + digest only (no repo in path → cross-repo dedup); hardlinked content from one or more layers

`refs/` split into `symlinks/`, `deps/`, `layers/`, `blobs/` → GC does one BFS pass over all tiers. Only packages are roots or have outgoing edges; layers and blobs are reachable only via package `refs/layers/` and `refs/blobs/`.

`FileStructure` owns no index. The local index is `ocx_index::IndexStore` (`ocx_index/src/store.rs`); `IndexStore::machine_local(&fs)` builds the default at `<root>/index` with locks in `fs.locks`. `--index` PATH / `OCX_INDEX` build a separate `IndexStore` elsewhere in `context.rs`; home resolution `--index` ▸ `OCX_INDEX` ▸ `$OCX_HOME/index`. ADR: `adr_index_indirection.md` Decision A, B1, H.

Fourth tier `state/`: **ephemeral, non-content-addressed runtime state** (TTL-bound, per-subsystem/per-registry, not GC-walked). No digest, no `refs/` linkage, deletable any time without integrity loss. Contract: `adr_oci_referrers_signing_v1.md` Amendment 3.

## Module Map

`ocx_store/src/`; `file_structure/` entries live under `file_structure/`.

| File | Purpose | Key Types |
|------|---------|-----------|
| `file_structure.rs` | Composite root; `slugify()`, `repository_path()` | `FileStructure` |
| `file_structure/blob_store.rs` | Raw OCI blob storage; stateless `write_blob` / `read_blob` (tempfile + atomic persist with Windows retry) | `BlobStore`, `BlobDir` |
| `file_structure/layer_store.rs` | Extracted layer storage | `LayerStore`, `LayerDir` |
| `file_structure/package_store.rs` | Assembled package storage | `PackageStore`, `PackageDir` |
| `file_structure/symlink_store.rs` | Install symlinks (candidate/current) | `SymlinkStore`, `SymlinkKind` |
| `file_structure/temp_store.rs` | Temp dirs for in-progress downloads; `scratch(prefix)` locked scratch dirs | `TempStore`, `TempDir`, `LockedScratch`, `TempAcquireResult`, `StaleEntry`, `TempEntry` |
| `file_structure/state_store.rs` | Persistent + ephemeral runtime state per subsystem — named per-subsystem accessors, no generic `StateKey`; toolchain **render stamps** (C-003) | `StateStore`, `RenderStamp`, `RenderStampV2`, `RenderStampScope`, `RenderStampTarget`, `BinEntryStamp` |
| `file_structure/cas_path.rs` | `CasTier`, `cas_ref_name`, digest-file IO, shard validation (sharding itself is `ocx_oci::cas_path::cas_shard_path`) | `is_valid_cas_path()`, `write_digest_file()` |
| `file_structure/shim_store.rs` | Generated launcher directories — on-disk form of a **deferred** tool (`deferred/<G>/…`; older releases' `shims/…` only read, by GC) | `ShimStore`, `ShimDir` |
| `file_structure/toolchain_store.rs` | Rendered toolchain home — one grammar, two tiers: store wraps the **global** home, home is the value type a project tier reuses | `ToolchainStore`, `ToolchainHome`, `ToolchainPathComponent`, `ToolchainPathError` |
| `file_structure/assemble.rs` | Layer → package assembly walker | `assemble_from_layer` |
| `file_structure/vendor_layout.rs` | Path math of an `ocx vendor` directory | `StagedTree` |
| `launcher_generation.rs` | Launcher generation key `G` (blob + record schema + revision), toolchain render fingerprint | `LauncherGeneration`, `render_fingerprint`, `HOME_LAUNCHER_REVISION` |
| `reference_manager.rs` | Forward symlinks + back-references for GC | `ReferenceManager` |
| `hardlink.rs` | Hardlink create, THE ONE place `std::fs::hard_link` lives | `create`, `LinkMode` |
| `ocx_index/src/store.rs` (other crate) | Local index collection — wire-grammar store | `IndexStore`, `CatalogEntryStatus`, `CatalogTransaction`, `RootReadResult` |

### Cross-cutting link primitives (`ocx_util::fs`)

| Module | Purpose | Used by |
|--------|---------|---------|
| `symlink` | Symlink create/update/remove/is_link/`replace_atomic`; Windows junction aware | ReferenceManager, pull, assemble walker, archive extractor |
| `publish` | `publish_dir` (one rename of a staged directory; `New` or `AlreadyThere`), `retarget_link` (switch a link or Windows junction in place), `retire_dir` (rename aside, then remove; `ocx clean` alone retires a superseded generation or render directory; first use may replace an incomplete directory of the running generation) | launcher writers, toolchain render, `ocx clean` |
| `path` | Lexical path helpers: `lexical_normalize`, `escapes_root`, `validate_symlinks_in_dir` | symlink, archive extractor, assemble walker |

## FileStructure (composite root)

```rust
pub struct FileStructure {
    pub blobs: BlobStore,
    pub layers: LayerStore,
    pub packages: PackageStore,
    pub symlinks: SymlinkStore,
    pub state: StateStore,   // see adr_oci_referrers_signing_v1.md Amendment 3
    pub temp: TempStore,
    pub shims: ShimStore,           // older releases' `shims/…`, read by GC; deferred trees: `deferred(&G)`
    pub toolchain: ToolchainStore,  // the GLOBAL rendered home; a project home is a value, not a field (C-002)
    pub locks: PathBuf,
    // root: private; `root()` returns it
}
```

One instance per session; sub-stores public fields. `locks` = non-store field: machine-global cross-process lock directory (`$OCX_HOME/locks`), never in the GC graph, outside the index home so a redirected or read-only index gathers no lock files. Locking policy (lock the data file in place vs. `lock_scoped` into `locks/`): `arch-principles.md` "Locking Policy".

### Never Re-Construct a Store (Block-tier)

Never `<Store>::new(root.join("blobs"))` etc. to reach a store `FileStructure` already owns. Reach stores through the constructed `FileStructure` (`FileStructure::with_root(root)` builds all eight in one place): `fs.blobs`, `fs.layers`, `fs.packages`, `fs.symlinks`, `fs.state`, `fs.temp`, `fs.shims`, `fs.toolchain`, plus `fs.deferred(&G)` for the deferred trees of one generation. A literal `.join(...)` is fine for a genuine SUB-PATH under an already-correct store root (e.g. scratch subdir under `fs.temp.root()`); the rule is against RE-CONSTRUCTING a store. Sanctioned exception: the `--index`/`OCX_INDEX` seam in `context.rs`, building a second `IndexStore` elsewhere. The default index comes from `IndexStore::machine_local(&fs)`, never a literal `<root>/index` join.

**Root-level state files under `$OCX_HOME`:**

| Path | Purpose |
|------|---------|
| `projects/` | Project GC ledger — flat directory, one symlink per registered project. Name = first 16 hex chars of `SHA-256(canonical_abs_project_dir)`; target = the project directory. Written by `ProjectRegistry::register` (`ocx_project/src/registry.rs`) after every `ocx lock` save; read by `ocx clean` via `ProjectRegistry::live_projects()` to retain cross-project packages. ADR: `adr_project_gc_symlink_ledger.md`. **Two directories share the name `projects`:** this one is the GC ledger (symlinks, lifetime tied to installs, read by `ocx clean`); `state/projects/<key>/` is the per-project stamp root (deletable any time, read only by its own sweep). Both key off `name_for_path(canonical_project_dir)` but have opposite lifetimes and failure modes (`adr_shell_env_overhaul.md` Decision 2). |
| `state/` | Persistent runtime state. Distinct from `cache/` (regenerable bulk). Entries are small files whose existence or mtime IS the data. Never regenerated; persisted across sessions. |
| `state/update-check/<slug>` | Update-check throttle. `<slug>` = `to_slug(identifier)` — strict no-dot slug, e.g. `ocx_sh_ocx_cli` for `ocx.sh/ocx/cli`. Always zero-byte; mtime = time of last registry probe. Touched after every probe (success or error); NOT touched on throttle short-circuit. Parent dir created lazily. Written atomically via PID-suffixed temp file + `std::fs::rename`. |
| `state/ocx/<algorithm>-<hex>.<os>-<arch>.json` | Record of a fetched OCX version (`StateStore::ocx_version_record`), written last and atomically, readable by other users of the home. A cache: missing, unreadable or another `v` = slow path again |
| `state/patch-descriptors/<registry-slug>/<repo>.json` | Patch-descriptor discovery record — three-state `__ocx.patch` key in a `BTreeMap<String,String>` tag→digest map (`FileStructure::patch_descriptor_path`). |
| `state/patch-companions/<registry-slug>/<repo>.json` | **Patch-tier companion pins** — same map shape, one ordinary tag key per pinned companion tag, holding the TOP (image-index) manifest digest (`FileStructure::patch_companion_path`). A companion is a package the user never named, so its binding lives here and NEVER in the local index (`subsystem-oci`: a pin moves only when named). Written by `install_companion` after the pinned pull succeeds; advanced only by `ocx patch sync`. Both patch state paths key off the `FileStructure` root and never follow `--index` / `OCX_INDEX` — `ocx patch test` pins into its scratch root, where its compose reads back. |
| `state/patch-rule-sets/parsed/<algorithm>-<hex>.bin` | **Pre-parsed rule-set forms** (`FileStructure::patch_rule_set_parsed_root`) — one postcard-encoded typed form per admitted rule-set manifest digest, tagged with the document digest and a matcher generation. Derived: deletable any time, written atomically (temp in parent + rename), rebuilt from the verified blob when missing, stale or undecodable (never an error), pruned with its pin. |
| `state/index_catalog/<sha256(namespace)>.json` | **Signed index catalog rollback high-water mark** (`StateStore::index_catalog(namespace)`). One file per index source, keyed by sha256 of the namespace (a lossy slug would let two registries share a record). Holds `{"highest_expires_at": <RFC 3339, whole seconds>}` — highest catalog `expires_at` this host verified. Written by `catalog_verifier` after a verified online check, atomically via `write_private_file_atomic`; a skipped check (`--no-verify`, `OCX_NO_VERIFY`) leaves it untouched. A catalog with lower `expires_at` is refused as rollback. Deletable any time: restarts protection from the next verified catalog; the recovery for a mark a far-future `expires_at` set. Not walked by `ocx clean`. |
| `state/patch-state.stamp` | Zero-byte; mtime is the datum. Touched after any patch record write that changes a descriptor record or companion pin (`StateStore::patch_state_stamp()`). Member of the prompt hook's watch set, so an open shell reconciles at its next prompt. Not walked by `ocx clean`. Keyed off the `FileStructure` root, never `--index` / `OCX_INDEX`. |
| `state/packages.stamp` | Zero-byte; mtime is the datum. Touched after a package is published into `packages/` (after the rename, `tasks/pull.rs`; not with `dest_override`; a failed touch never fails the install) (`StateStore::packages_stamp()`). Member of the prompt hook's watch set, directly after the patch stamp, so an open bash, zsh, fish or PowerShell shell reconciles once after an install. Not walked by `ocx clean`. |
| `state/projects/<key>/consent.json` | **Per-project shell-activation consent stamp** (`adr_shell_env_overhaul.md` Decision 2). `<key>` = same `name_for_path(dunce::canonicalize(canonicalize(<project file>).parent()))` derivation as the `projects/` ledger. `StateStore::project_state_dir(key)` / `consent_stamp_file(key)` / `project_state_root()`. Written by the consent-stamp allowlist — toolchain-tier mutation commands (`add`/`remove`/`lock`/`update`/`run`/`pull`), `ocx init` for the project it creates, and explicit `ocx shell allow` — never by `ocx shell state` or `ocx self activate` (read-only). Membership is **suppressible, not conditional**: `OCX_NO_CONSENT` (and `--no-consent` on `init`/`pull`/`exec`, which outranks it) makes an allowlist member write nothing on that invocation, resolved once in `app::project_context::record_activation_consent_over` and nowhere else — the set of commands that *may* write is unchanged, which is what A-29 constrains. `ocx shell allow` is outside that resolution by construction: it calls `project::consent::record` directly, so the explicit human gesture is never suppressible. Replaced atomically via `write_private_file_atomic`, never edited in place. **GC is the one exception to "`state/` is not walked by `ocx clean`" below**: swept iff the stamp deserializes at an understood `v` AND a pre-removal re-probe proves its own recorded `project_dir` definitively absent — never derived from the `projects/` ledger. See `arch-principles.md` **State** glossary entry. |
| `state/projects/<key>/render_marker.json` | **Per-project toolchain render marker** (C-003, D-V13; `RenderStampV2`) — beside the consent stamp, same `<key>`, same deletable-any-time lifetime, swept by the same `state/projects/<key>/` sweep. Carries `schema_version` (2), `toolchain_tree`, tagged `scope` (`project` with canonical project dir, or `global`), `render_dir_name` and `previous_render_dir_name` (the two render dirs `ocx clean` keeps), `fingerprint` (`render_fingerprint`, 64 hex), `generation`, exposed name set, bin fingerprint over `shells/<render_dir_name>/bin` (records included). No field is `Option`-shaped, none covers mtime — a dropped key is a deserialize error, which reads as absent. A v1 `render_stamp.json` from an older release is read by the prompt gate, never written. |
| `state/render_marker.json` | **Global toolchain render marker** — `StateStore::global_render_stamp_v2_file()`, directly under `state/`, never under `projects/<key>/`: `consent::record_in` refuses to stamp `$OCX_HOME` at all (A-44), and `ocx clean` classifies a `state/projects/<key>/` whose stamp records `$OCX_HOME` as `SweepReason::OcxHome` and removes the whole directory, which would delete the global stamp every sweep. |

`$OCX_HOME/projects.json` and `$OCX_HOME/.projects.lock` from the prior JSON ledger are obsolete — safe to delete by hand; `ocx clean` leaves them alone.

## A home is shared by several OCX versions

A project or a call chooses the OCX version, so older and newer ones read one `$OCX_HOME` (from 0.7.0 on). Changing a file there:

- Add a file, use a new file name, or add a field to a file whose 0.7.0 reader ignores unknown fields. A strict file changes only under a new name.
- "Not understood = absent" only when that costs repeated work. Where absence loses consent, a project registration or a GC root: leave the file, treat as "unknown, keep". `ocx clean` never deletes what it does not know.
- A new kind of GC root must also take a form 0.7.0 follows: registered project, `[self]` in its lock, install link, or reference inside a package.

Inventory per file: [`system_design_ocx_version_selection.md`](../artifacts/system_design_ocx_version_selection.md) § 11.

## Stores

### BlobStore — Raw OCI blobs

Layout: `{root}/blobs/{registry_slug}/{algorithm}/{2hex}/{30hex}/data`

Blob dir: `data` (raw bytes), `digest` (full digest string for recovery).

Key methods: `path(registry, digest)`, `data(registry, digest)`, `digest_file(registry, digest)`, `list_all() → Vec<BlobDir>`. `BlobDir` accessors: `data()`, `digest_file()`.

The blob cache (`--cache-dir`, `OCX_CACHE_DIR`, `[cache] dir`) is outside the home: `<dir>/ocx-cache.json` marks it, blobs sit under `<dir>/blobs/` in the layout above.

Config keys: `[cache] max_age`, `max_size`, `prune_interval`, `read_only` (`read_only = true`: nothing below `<dir>` is written, no prune).

`ocx-cache.json` is also the prune lock and holds the time of the last prune (`last_pruned_at`). It is locked in place, not under `locks/` (machines sharing a cache have only this directory in common): opened for writing (NFS grants the lock only then), never created by a prune, read and written through the locking handle, never replaced by a rename. A prune refuses a directory with `blobs/` but no such file.

### LayerStore — Extracted layers

Layout: `{root}/layers/{registry_slug}/{algorithm}/{2hex}/{30hex}/content/`

Layer dir: `content/` (extracted files), `digest`, `symlinks.json` (Windows only, beside `content/`; written only when the layer has links).

Key methods: `path(registry, digest)`, `content(registry, digest)`, `digest_file(registry, digest)`, `list_all() → Vec<LayerDir>`. `LayerDir` accessors: `content()`, `digest_file()`, `symlinks_file()`.

### PackageStore — Assembled packages

Layout: `{root}/packages/{registry_slug}/{algorithm}/{2hex}/{30hex}/`

**Repository NOT in path.** Only registry + digest set location → cross-repo dedup.

After an install, files and directories below `content/` have no write bit (Windows: files only, read-only attribute). Remove a package only through `ocx_util::fs::protected_tree::remove_tree`.

Package dir: `content/`, `metadata.json`, `manifest.json`, `resolve.json`, `install.json`, `digest`, `writable` (empty marker, only in a package installed as writable), `refs/symlinks/`, `refs/deps/`, `refs/layers/`, `refs/blobs/`.

Key store methods: `path(pinned_id)`, `content(pinned_id)`, `metadata(pinned_id)`, `manifest(pinned_id)`, `resolve(pinned_id)`, `install_status(pinned_id)`, `digest_file(pinned_id)`, `metadata_for_content(content_path)`, `refs_symlinks_dir_for_content(content_path)`, `refs_deps_dir_for_content(content_path)`, `refs_layers_dir_for_content(content_path)`, `refs_blobs_dir_for_content(content_path)`, `resolve_for_content(content_path)`, `list_all() → Vec<PackageDir>`.

`PackageDir` accessors: `content()`, `metadata()`, `manifest()`, `resolve()`, `install_status()`, `digest_file()`, `refs_symlinks_dir()`, `refs_deps_dir()`, `refs_layers_dir()`, `refs_blobs_dir()`.

`*_for_content()` canonicalize the path (follow install symlinks), navigate to sibling file/dir.

### IndexStore — Local index collection (`ocx_index`, not a `FileStructure` field)

Layout: `{root}/index/<source_slug>/{config.json, c/index.json, p/<ns>/<pkg>.json, p/<ns>/<pkg>/o/<algo>/<hex>.json}` — the `index.ocx.sh` wire grammar verbatim, one subtree per source (A2). Pure wire grammar: no flat blob CAS; config blobs and managed-config payloads go through the machine-global `BlobStore`. Semantics (`LocalIndex`, `ChainedIndex` verification, heal-on-corrupt) → `subsystem-oci.md` § LocalIndex. `ChainedIndex` recompute-verifies both directions (cache-read, post-source-fetch; CWE-345); a present-but-corrupt entry is removed (`BlobStore::remove_blob`) before the source walk so the write-through heals it.

Outside the GC reachability graph — no `CasTier` variant, never walked by `ocx clean`. ADR: `adr_index_indirection.md` Decision A2–A4, B1.

### ShimStore — Generated launcher directories (deferred tools, package entry points)

Deferred tool layout: `{root}/deferred/<G>/{registry_slug}/{repo_path}/{algorithm}/{2hex}/{30hex}/` (`G` = `LauncherGeneration`, 16 hex; `fs.deferred(&G)`), then the `PackageDir` shape inside: `l/` (one native launcher `NAME[.exe]` plus its record `NAME.launch` of type `deferred` per declared interface name), `digest`, `refs/blobs/` (forward-refs keeping the closure's config blobs reachable). Trees an older release wrote at `{root}/shims/…` (marker `bin/`, `.shimref`) are read by GC, never written.

A deferred directory exists exactly when a tool is composed onto `PATH` **without** its content materialized. Two load-bearing divergences from neighbours:

- **The repository IS in the path**, unlike `PackageStore`. A record names a *pinned identifier* carrying the repository, so two repositories resolving to one digest do not share a tree. Build with `repository_path()`, never a literal `/` join.
- **Launchers nest under `l/`, never at the tree root.** `binaries = ["digest", "refs"]` is a legal claim, so flat launchers would overwrite the CAS marker and refs directory and GC would mis-classify liveness.

`l/` is also the **completeness marker**: the producer stages the tree in `fs.temp.scratch("deferred")` (its lock file exists before the directory, so `ocx clean` skips it), writes `l/` last, publishes the whole tree by `ocx_util::fs::publish_dir`; a published tree is never edited. Complete = a real directory holding every expected `NAME[.exe]` and `NAME.launch` as regular files. A name ending `.launch` would collide with a record and gets no launcher. `ShimStore::list_all()` classifies on `l/` (or `bin/` under `shims/`); its walk is **unbounded in depth** — repository segment count is variable and GC collects whatever the walk fails to report, so a depth bound would silently delete live tools. No child may be pruned by name either (`org/refs` and `org/l` are legal repositories).

Key methods: `path(pinned_id)`, `shim_dir(pinned_id) → ShimDir`, `list_all() → Vec<ShimDir>`. `ShimDir` accessors: `root()`, `bin()` (the marker directory), `digest_file()`, `refs_blobs_dir()`.

In the GC graph as `CasTier::Shim`, but **rooted directly in the lock pins**, not reachable from a package: a deferred tree exists exactly when the package directory does not, so no package carries an edge to it. `ocx clean` retains a tree any registered project's `ocx.lock` pins; `--force` drops those roots and collects it, and the next compose regenerates it. `deferred/<G'>` of another generation is retired whole through `ocx_util::fs::retire_dir` (`CleanKind::Launchers`). Producer: `package_manager::tasks::prepare_lazy` (see `subsystem-package-manager.md`).

**Package entry points** live in the package directory: `PackageDir::launchers(&G)` = `<package dir>/launchers/<G>/` holding `NAME[.exe]` + `NAME.launch` (type `package`), written whole into the temp package directory on pull or, when absent, staged in `fs.temp.scratch("launchers")` and published by `publish_dir` on first use; `launchers_root()` is the parent. The directory an older release wrote (`entrypoints/`) is composed only as the read-only-home fallback, never written.

### ToolchainStore — The rendered toolchain home

Layout: `{root}/toolchain/` — depth 1 is a **closed, tree-owned set** (C-071):

- `.gitignore` — bytes `*\n` (C-004)
- `active` — symlink (junction on Windows) to the current render directory `shells/default-<16 random hex>/`, the **PATH-facing** prefix (C-078/C-079); switched by `retarget_link`, never edited in place
- `links/` — one `<group>/<entry>/` directory link (junction on Windows) to a package root per selected group; every user-supplied name lives one level below `links/`, never at depth 1 (C-072)
- `shells/` — the **physical render target** `shells/default-<16 hex>/bin/`: per exposed name a native launcher `NAME[.exe]` **plus** its `NAME.launch` (type `toolchain`), on every OS (DEFAULT group only)

A render with new content publishes a new directory and switches `active`; it deletes nothing. `ocx clean` retires every `default-*`, `.staging-*` and `.gc-*` child that is neither the marker's `render_dir_name` nor its `previous_render_dir_name`. Closed depth 1 retires the old `bin`/`.gitignore` reservation (C-073) by construction — `[group.bin]` renders at `links/bin/<entry>` and collides with nothing. Multi-shell selection is out of scope ([#363](https://github.com/ocx-sh/ocx/issues/363), [#189](https://github.com/ocx-sh/ocx/issues/189) stay open and undesigned); `shells/` holds the render directories (`default` from older releases is never written, renamed or deleted).

**One grammar, two tiers.** `ToolchainStore` wraps the **global** home (`$OCX_HOME/toolchain`) and forwards every accessor to a `ToolchainHome`, the value type that owns the shape — store and project home cannot drift into two layouts. A project's home is the same tree at a different root and deliberately NOT a `FileStructure` field: it depends on the project in scope, so `project::resolve_toolchain_home` (C-002) resolves it per call, which is also where the `toolchain-dir` config root applies. The global home ignores that key entirely (C-016).

Key methods: `home()`, `root()`, `bin()`, `shell_bin(shell)`, `gitignore()`, `ensure_gitignore()`, `entry(group, entry)`, `links_group(group)`, `render_dir(name)`, `active_target_name()`. **Never join a group or entry name onto `root()`** — `entry()` renders `<root>/links/<group>/<entry>`, `links_group()` renders `<root>/links/<group>`; each validates every component and returns `ToolchainPathError` naming the refused `ToolchainPathComponent`. Neither `bin` nor `.gitignore` is reserved as a group or tool name; `links`, `shells`, `active` are not either — a group name sits one level below every tree-owned name and cannot collide. `bin()` is the **PATH-facing** accessor (`<root>/active/bin`, through the `active` link); C-010's lookup-PATH exclusion derives from it, never a literal join. `shell_bin(shell)` is the **render-target** accessor (`<root>/shells/<render_dir_name>/bin`) the renderer writes, prunes, fingerprints and guards through exclusively; the two are equal only through the `active` link, never by string equality (C-078).

Outside the three GC tiers — `ocx clean` retires only the superseded render directories above, under the home's `toolchain-render` lock. The tree is **derived state, not reference-counted**: a stale home is rebuilt by the next render. Freshness is decided by the render stamp (`StateStore::render_stamp_v2`), never by a `refs/` walk — see the ARCH-4b sibling under "symlink Module".

### SymlinkStore — Install symlinks

Layout: `{root}/symlinks/{registry_slug}/{repo_path}/candidates/{tag}` + `current`

```rust
pub enum SymlinkKind { Candidate, Current }
```

Key methods: `candidate(identifier)`, `current(identifier)`, `candidates(identifier)`, `symlink(identifier, kind)`. `candidate()` uses `identifier.tag_or_latest()` (`"latest"` if no tag).

### StateStore — Persistent runtime state

Layout: `{root}/state/` — fixed root-level entries in "Root-level state files under `$OCX_HOME`" above; per-subsystem caches follow `state/{subsystem}/{key}.json` (e.g. `state/referrers/<registry-slug>.json`, `state/trust_root/<rekor-authority-slug>.json`, `state/host/capabilities.json` — Linux-only host libc-detection cache, one flat file, keyed on the local machine not a registry).

Key methods: `root()`, `update_check_dir()`, `update_check_file(identifier)`; `index_catalog(namespace)`; signing/trust caches `referrers_capability_file(registry)` and `trust_root_file(rekor_authority)` (defined in `ocx_sign/src/sign/state.rs`; slug via `to_relaxed_slug`, dots preserved); `patch_state_stamp()`, `packages_stamp()`. The managed-config tier (`state/managed-config/`: `snapshot.json`, `config.toml`, `.last-refresh-check`, `pause.json`, `.patch-revalidation-timeout`) has its layout owner in `ocx_config/src/managed_config/paths.rs`, not `StateStore`; the snapshot persists as **two** files (payload written first, metadata last, each its own atomic temp+rename; metadata absent ⟹ whole snapshot reads absent). Generic throttle primitives, path-agnostic: `StateStore::is_throttled(path, interval) -> bool` (sync, blocking I/O) and `StateStore::touch(path)` (async, atomic temp+rename, logs failure at debug, never propagates); callers own the path (e.g. via `update_check_file`). Frozen state keys, none an interface (R12): an old-key file is discarded and rebuilt. `state/managed-config/pause.json` keys `pause_ends_at`, `pinned_version`; `state/config-chain/current.toml` keys `schema_version`, `ocx_version`, `resolved_at`, `seed`, `seed_digest`, `root`, `root_version`, `moved`, `seed_config_digest`, `config_layer` (layer keys `reference`, `manifest_digest`, `config_digest`, `version`, `signer_identities`, `first_path`, `pinned_by`, `pin_entry`, `replaced_digest`, `replaced_in`, `other_paths`); `state/host/capabilities.json` keys `schema_version`, `loaders`, `detected_at`, `ttl_seconds`. Toolchain render stamps (C-003): `render_stamp_v2(target)` / `set_render_stamp_v2(target, stamp)` take a `RenderStampTarget` so a tier cannot be stamped at the other tier's path, over the ungated accessors `render_stamp_v2_file(key)` (`state/projects/<key>/render_marker.json`) and `global_render_stamp_v2_file()` (`state/render_marker.json`). An unusable stamp — absent, corrupt, unknown `v` — reads as absent at debug level; the caller's answer is "re-render".

**Definitional contract** (every `state/{subsystem}/...` entry; originates in `adr_oci_referrers_signing_v1.md` Amendment 3):

- **Purpose:** ephemeral, non-content-addressed, registry- or subsystem-scoped runtime state. NOT for content (`blobs/`), extracted files (`layers/`), assembled packages (`packages/`), or install pointers (`symlinks/`).
- **Lifetime:** TTL-bound per subsystem (Referrers capability cache: flat 6h, ADR Amendment 6). Stale entries safe to delete any time.
- **GC:** **not walked** by `ocx clean`, with exactly **one exception**: `state/projects/<key>/` (consent stamp and project render stamp) is swept on the stamp's own recorded `project_dir` liveness, one call site in `ocx_package_manager/src/tasks/clean.rs` — never on `refs/` reachability, never on the `projects/` ledger (`adr_shell_env_overhaul.md` Decision 2). Every other `state/{subsystem}/...` entry has no refs, no digest, no GC role. v2 may add `ocx clean --state`.
- **Atomicity:** `tempfile::NamedTempFile` + `std::fs::rename` (Windows-safe across existing targets). `tempfile::persist` alone does **not** replace-existing on Windows.
- **Concurrency:** advisory file lock optional per subsystem. Capability cache reads fail open ("file missing → unknown, reprobe").
- **Schema:** each subsystem owns its JSON schema; no registry-wide invariants beyond filename layout.

### TempStore — Download staging

Layout: `{root}/temp/{32-hex-hash}/` — deterministic SHA-256 hash of the full identifier string.

Lock file is a sibling: `{32-hex-hash}.lock`. `try_acquire()` non-blocking; stale artifacts cleaned on acquire. Temp dir atomically renamed into `packages/` on completion.

Export and import archive staging also live under `temp/`, in uniquely named directories whose lock file is held exclusively for the run, so `ocx clean` leaves them alone.

## Path Construction

### Slugification

OCI identifier parts slugified via `to_relaxed_slug()`: keep `[a-zA-Z0-9._-]`, replace the rest with `_`. Example: `localhost:5000` → `localhost_5000`.

### Repository Path Splitting

**Never `.join("org/project/tool")`** — literal `/` gives mixed separators on Windows. Use `repository_path()` (splits on `/`):

```rust
pub fn repository_path(repository: &str) -> PathBuf {
    repository.split('/').collect()
}
```

### Digest Sharding (`ocx_oci::cas_path`)

`cas_shard_path(digest)` yields `{algorithm}/{hex[0..2]}/{hex[2..32]}` — 2-level shard, 32 hex chars total. Full digest NOT recoverable from path; `write_digest_file()` writes it to the sibling `digest` file.

`CAS_SHARD_DEPTH = 3` (algorithm + prefix + suffix). Store walkers set `max_depth` to `1 + CAS_SHARD_DEPTH` (extra 1 = registry slug level).

`CasTier` enum: `Package`, `Layer`, `Blob`, `Shim` — used by GC and reporting.

## ReferenceManager

Manages install symlinks and cross-tier forward-refs for safe GC. **Always use it for install symlinks, never raw `symlink::update/create`.**

```rust
pub fn link(&self, forward_path: &Path, content_path: &Path) -> Result<(), PackageDirError>
pub fn unlink(&self, forward_path: &Path) -> Result<()>
pub fn link_dependency(&self, dependent_content: &Path, dependency_content: &Path, dependency_digest: &oci::Digest) -> Result<()>
pub fn unlink_dependency(&self, dependent_content: &Path, dependency_digest: &oci::Digest) -> Result<()>
pub async fn broken_refs(&self) -> Result<Vec<PathBuf>>
```

**Arg order for `link()` is `(link, target)` — opposite of `symlink::update(target, link)`.** Common confusion.

Install back-reference: `packages/.../refs/symlinks/{16_hex}` → forward symlink path. Name = `ReferenceManager::name_for_path(forward_path)` = first 16 hex chars of SHA-256(path bytes).

Dependency forward-ref: `packages/.../refs/deps/{algorithm}_{32_hex}` → dependency's `content/`. Name = `cas_ref_name(digest)` (`file_structure::cas_path`, re-exported from `file_structure`) = `"{algorithm}_{first_32_hex}"`. No back-ref in the dependency's `refs/symlinks/`.

Layer forward-ref: created by `pull` directly (not via `ReferenceManager`). Symlink in `refs/layers/` → `layers/.../content/`. GC recovers the layer entry dir via `.parent()` on the target.

Blob forward-ref: created by `pull` directly. Symlink in `refs/blobs/` → `blobs/.../data`. GC recovers the blob entry dir via `.parent()` on the target.

No check record: the package directory records nothing about signature checks, which run only when a package is unpacked. `refs/verified/` and `refs/origins/` directories an older release wrote are never read or walked.

Referrer lists: `referrers.json` beside the subject's `data`, an OCI image index with one descriptor per referrer or cosign tag, same form in the home, an export and the blob cache. A referrer's own entry may hold one. Owner: `ocx_oci::blob_lookup::referrers` (file name, annotations, read, merge); no other production code spells the name. Writers store data, manifest, then list, and merge under a lock in `$OCX_HOME/locks`; a merge only adds. Annotations, none of which decides a verdict: `org.opencontainers.image.ref.name` = `<alg>-<hex>.{sig,att,sbom}` (believed everywhere, for this subject's tags only), `sh.ocx.referrers.accepted` (home only, orders the rounds), `sh.ocx.referrers.complete` (on the file, believed only in an export). GC edges: a list names its manifests, a manifest its config and layers; an unreadable list or manifest makes `ocx clean` keep every blob. The cache prune follows no edges.

`broken_refs()` checks only `refs/symlinks/` — not `refs/deps/`, `refs/layers/`, `refs/blobs/`.

**Idempotent**: `link()` no-op if forward already points to content; `unlink()` no-op if forward absent.

## GC Safety

GC (`ocx_package_manager/src/tasks/garbage_collection/reachability_graph.rs`) builds `ReachabilityGraph` over all CAS tiers in one BFS pass. Roots: packages with live `refs/symlinks/` entries, or digests pinned by any registered project's `ocx.lock`. BFS follows three edge types from each package: `refs/deps/` (dependent packages), `refs/layers/` (extracted layers), `refs/blobs/` (raw blobs). Layers and blobs have no outgoing edges — reachable only via package refs. Unreachable = collected.

Project-registry roots come from `ProjectRegistry::live_projects()` at the start of `ocx clean`; the ledger is the flat symlink store `$OCX_HOME/projects/` (ADR: `adr_project_gc_symlink_ledger.md`). Each link's liveness is a three-state probe (`Live`/`Dead`/`Unknown`): a broken or lock-absent link is pruned silently at debug; a transiently unreachable link (`Unknown` — NFS/automount) is retained with one WARN and excluded as a root this run. No parse surface to corrupt — the prior `projects.json` ledger and its corrupt-registry exit-78 branch are gone. `ocx clean --force` ignores the registry and collects all packages not held by live symlinks.

Blobs are first-class BFS entries: every `CasTier` variant (`Package`, `Layer`, `Blob`, `Shim`) is in the walk; a blob is retained only when a live `refs/blobs/` symlink points to it.

Shims register with the **package** shape — entry *and* outgoing edges (`refs/blobs/`) — but their liveness has no package edge to inherit: a shim exists exactly when the package directory does not, so a lock pin roots the shim directory directly. Lock-pin presence is satisfied by *either* tier, `packages/` or `deferred/<G>/` (or an older release's `shims/`); a package-only presence gate silently drops a deferred tool from the root set and collects a live shim on the next sweep.

`BlobStore::write_blob` / `read_blob` (stateless) are the only blob-IO entry points. Writes: `tempfile::NamedTempFile::new_in(parent)` + `sync_data` + `ocx_util::fs::persist_temp_file` (atomic rename to the CAS path; on Windows retries `ERROR_SHARING_VIOLATION` (32) / `ERROR_ACCESS_DENIED` (5), 3 retries at 100/400/800 ms ±25 % jitter — Defender scanning on `windows-latest` runners is the dominant source). `write_blob` skips when a non-empty `data` exists (zero-byte = kill-9 artifact); `replace_blob` skips that fast path to heal a corrupt entry. After a failed persist the write succeeds only if the target byte-equals the bytes written — valid only because the path is content-addressed (same digest ⟹ same bytes, concurrent writers byte-equivalent); never move that compare into `persist_temp_file`.

Same-process dedup of concurrent same-digest writes lives in `package_manager::tasks::pull_local::PullCoordinator` (a `singleflight::Group<oci::Digest, ()>` per pull). Only the OCI manifest layer-download path has concurrent same-digest writes; index-layer callers (`write_manifest_blob`, `ChainedIndex::fetch_blob` write-through) call `write_blob` directly — sequential, and the content-addressed invariant covers any rare cross-process race.

No `LockFileEx` on blob `data` files: the F1 class (cross-process raw reader of a locked range → `ERROR_LOCK_VIOLATION`) is structurally impossible — `adr_file_lock_unification.md` §Decision 2.

## symlink Module

`ocx_util::fs::symlink`, low-level. Use only for non-package symlinks or inside `ReferenceManager`:
- `create(target, link)` — create symlink + parent dirs
- `update(target, link)` — create or replace
- `replace_atomic(...)` — staged rename, never remove-then-create
- `remove(link)` — no-op if absent
- `is_link(path)` — use instead of `is_symlink()`; handles Windows NTFS junctions

Windows: NTFS junction points (no privilege escalation). `retarget_link` switches `toolchain/active` by one rename of a staged link on Unix and an in-place junction retarget on Windows (variant A, proven by the `junction-proof` CI job; variant B′ keeps `symlink::replace_atomic`).

**ARCH-4b — sanctioned exception for `$OCX_HOME/projects/`:** `ProjectRegistry` calls `symlink::replace_atomic` / `create` directly, bypassing `ReferenceManager`. Intentional; must not be "fixed":

- `projects/` links target an absolute path **outside** `$OCX_HOME` (the project directory), and `ReferenceManager::link()` has **no containment check**: it derives the back-ref path through `PackageStore::refs_symlinks_dir_for_content` (canonicalize, strip trailing `content`, join `refs/symlinks` — pure sibling navigation, nothing asserts the result is under `$OCX_HOME/packages`). Routing a `projects/` link through it would write a `refs/symlinks/` directory into the user's own tree.
- `projects/` links are categorically not install back-refs: GC-root registrations with a flat-symlink liveness model (ADR: `adr_project_gc_symlink_ledger.md`).
- A reviewer who sees raw `symlink::` calls in `ocx_project/src/registry.rs` must recognise this carve-out, not re-flag it against "always use `ReferenceManager`".

**ARCH-4b sibling — no back-reference for a toolchain link (C-052):** the `links/<group>/<entry>` links a render writes into a toolchain home also bypass `ReferenceManager` (`tasks/render_toolchain.rs` publishes them via `retarget_link` / `publish_dir`), for the *opposite* reason to `projects/`. Their targets ARE package roots, so `ReferenceManager::link()` would navigate cleanly to that package's live `refs/symlinks/` — and a back-reference is a GC root, so the link would pin the package forever on every project that ever rendered a tree. The toolchain home is derived state rebuilt by the next render, never a reference-counted install (see `ToolchainStore`): no forward-ref, no back-ref, no `refs/` edge of any kind. `ReferenceManager` in `render_toolchain.rs` is the right rule against the wrong tree (it is used there only for `name_for_path` stamp keys).

## hardlink Module

`ocx_store::hardlink::create(source, link)` — hardlink; creates parent dirs; fails if link exists or cross-device. No `update`.

Cross-device hardlinks fail with `io::ErrorKind::CrossesDevices`. `$OCX_HOME` must sit on a single volume — required by the `temp → packages/` atomic rename.

**Vendor layout**: `file_structure::vendor_layout` owns the path math of an `ocx vendor` directory and `StagedTree` (`mkdtemp` 0700 directory beside `DIR`, renamed into place). The assembly walker takes `LinkMode::{Hardlink, Copy}`; vendoring uses `Copy`, writing data and the masked mode only and keeping the file mtime.

**Assembly walker**: `file_structure::assemble_from_layer(source_content, dest_content)` mirrors a layer's `content/` tree into the package's `content/` dir — hardlinks regular files via `hardlink::create`, creates real subdirs, recreates intra-layer symlinks verbatim. `packages/{P}/content/` is a real dir, not a symlink into `layers/`. Fans out dir-level tasks through a semaphore-bounded `JoinSet`; per-task stats are returned and summed (no shared mutex). Windows: extraction records each symlink entry in `symlinks.json` (`{version: 1, links: [{path, target}]}`, sorted) instead of creating a junction; assembly resolves the records on the finished package tree after all layers are placed (a link may point into another layer) — file link → hard link to the resolved file, private copy if the hard link fails; directory link → real directory of hard links. No junctions (they bake the absolute package path in). Always on, no metadata field. Refusals: `AssemblyError::LinkUnresolved` (dangling, loop, absolute target, directory link containing itself, link cycle, directory copy over 8× package size; exit 74); root escape exits 65 as on Unix; `LegacyLayerLinks` (junction on disk, no sidecar, extracted by an older ocx; message names `ocx clean`); `WindowsSymlinksUnsupported` (`ocx vendor` only).
