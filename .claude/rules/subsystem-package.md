---
paths:
  - crates/ocx_package/src/**
---

# Package Subsystem

Package metadata, env resolution, bundling, cascade publishing, version semantics at `crates/ocx_package/src/`.

## Design Rationale

Tagged enum metadata (`Metadata::Bundle`) supports future format versions, no break existing packages. Cascade = publisher convention (tag naming), not registry-enforced — keeps registry layer generic, enables rich version semantics. Env var templates use `${self.installPath}` substitution so packages declare env needs declaratively. See `arch-principles.md` for full pattern catalog.

## Module Map

| Path | Purpose |
|------|---------|
| `metadata.rs` | Root `Metadata` enum (tagged: currently `Bundle` only); re-exports `Entrypoint`, `EntrypointName`, `Entrypoints`, `ValidMetadata`, `validate_for_publish` — the strict publish-time gate `ocx package create`/`push` call (D14) |
| `metadata/bundle.rs` | `Version` enum (single variant `V1`; `serde_repr` rejects unknown on deser); `Bundle` struct (version + strip_components + env + dependencies + entrypoints + binaries + integrations) |
| `metadata/dependency.rs` | `Dependency` (`identifier: oci::PinnedIdentifier` + `visibility` + `name`); `DependencyName` newtype; `Dependencies` validated collection — `MAX_DEPENDENCIES = 256` lives here (`ocx package push`'s pre-push gate fans one registry GET per dependency — SSRF/DoS bound); `DependencyError` |
| `metadata/authoring.rs` | `AuthoringMetadata`/`AuthoringBundle` — sidecar (authoring) superset of `Metadata`. Sole delta: a dependency identifier's digest is optional (`AuthoringDependency`); all else, platform included, is byte-identical, so a published `metadata.json` is valid authoring input. `to_published()` projects straight through — no platform field, no per-dependency pin map, nothing else stripped. `AuthoringError` (65). ADR `adr_dependency_manifest_pinning.md`, `adr_platform_model_unification.md` (D5). Platform a bundle targets is not metadata: it lives in the OCI image index and, between `create` and `push`/`test`, in the build receipt `crates/ocx_cli/src/build_receipt.rs` writes beside the bundle (build artifact, no schema, never published; `create` writes it with or without `-m`, recording declared `--platform` and `--identifier`; `push`/`test` read it lazily as silent fallback for a flag not given) |
| `metadata/authoring/dependency.rs` | `AuthoringDependency { identifier: oci::Identifier (digest optional), visibility, name }` — no `platforms` map, no `pin_for`; `is_pinned()` / `pinned() -> Option<PinnedIdentifier>` read the identifier's own digest, `to_published()` straight pass-through once pinned (`AuthoringError::UnpinnedDependency` otherwise); `AuthoringDependencies` validated collection, same `MAX_DEPENDENCIES` cap and duplicate-repository/duplicate-name checks as `Dependencies` |
| `dependency_pinning.rs` | `pin_dependencies(metadata, index, declared_platform)` — the `ocx package create` compile step: resolves tag-only deps to platform MANIFEST digests via `Index::fetch_candidates(Resolve)` (never index digests — GC hazard) for the single declared platform (D5 — no bundle-level target set) via `select_best`, then `pin()` collapses the winner to a single digest bare on the identifier — the one pin shape, every `declared_platform` including `any`; `reject_digest_pins_in_any_target` runs a separate pass over already-pinned deps (an `any`-target bundle prohibits a pre-existing direct digest pin — create has no registry evidence for one it did not resolve); `DependencyPinningError` (NotFound 79 / DataError 65 / transparent index cause → 81) |
| `metadata/entrypoint.rs` | `Entrypoint` value struct — optional `command: Option<EntrypointName>` (dispatch target when ≠ invocable name; absent = name dispatched directly); `args: Vec<String>` (fixed leading args prepended before user args, `${self.installPath}` only, `${deps.*}` rejected); `args()` returns `&[String]`; `Entrypoints::dispatch_command(name)` resolves command, consumed by `ocx launcher exec`; `Entrypoints::get(name) -> Option<&Entrypoint>`; `EntrypointName` slug newtype; `Entrypoints` wraps `BTreeMap<EntrypointName, Entrypoint>` with custom `MapAccess` `Deserialize` rejecting duplicate keys (overrides `serde_json` last-wins); iter yields `(&EntrypointName, &Entrypoint)`; `EntrypointError` |
| `metadata/binary.rs` | `BinaryName` newtype (bare, case-preserving, looser grammar than `EntrypointName` — admits `python3.13`, `c++`, `MSBuild`; `TryFrom<String>`/`TryFrom<&str>`, `MAX_LEN = slug::SLUG_MAX_LEN`); `Binaries` — sorted/unique `BTreeSet<BinaryName>` wrapper, derived `Serialize` (bare-string array), custom `Deserialize` (untagged `string \| object` element union → `TryFrom<BTreeSet<BinaryName>>`, case-fold-collision check), manual `impl schemars::JsonSchema` (write-contract-only: plain string array); `BinaryError` (`thiserror`, `#[non_exhaustive]`) — `Empty`, `InvalidCharacter`, `Whitespace`, `LeadingDash`, `LeadingOrTrailingDot`, `TooLong`, `ReservedWindowsDeviceName`, `CaseFoldCollision`. `Bundle.binaries: Option<Binaries>` — `Option`, not the `Entrypoints`/`Dependencies` `#[serde(default)]` + `X::is_empty` pattern: `None` (undeclared) and `Some(empty)` (publisher asserts zero interface executables) are deliberately distinct wire states. ADR `adr_declared_binaries_metadata.md`. |
| `metadata/integrations.rs` | `Integrations` newtype (`BTreeMap<String, serde_json::Value>` — namespace → opaque payload, lexicographic iteration); namespace-key grammar (non-empty, ≤128 bytes, no control/bidi/whitespace characters — Unicode-scoped, refused at `ValidMetadata`, never by serde) + size caps (`MAX_INTEGRATION_NAMESPACE_BYTES` 8 KiB, `MAX_INTEGRATIONS_BYTES` 32 KiB, both raise-only — read path can only loosen); `resolve(resolver)` walks every string LEAF through `TemplateResolver` (object keys, numbers, booleans, null pass through verbatim) into `IntegrationEntry { namespace, payload }`. `Bundle.integrations: Integrations` — `#[serde(default)]` + `is_empty` skip: absent and empty are the same wire state (unlike `binaries`' `Option` tri-state). OCX never merges, validates, or interprets payload contents — only the container (key grammar, size, its own `${...}` tokens: an unrecognized one is refused, exit 65, as on every other metadata surface; `$${` escapes a literal `${`). Cross-package composition/attribution is `composer.rs`'s concern — see `subsystem-package-manager.md`. ADR `adr_package_integrations.md`. |
| `bin_scan.rs` | `scan_directory_files(dir)` — the one content-tree directory walk (regular files + followed metadata; missing dir and dangling symlink yield nothing; every other I/O failure propagates), shared with `libc_lint.rs`; each caller applies its own filter over it, never a flag passed into it. `scan_interface_binaries(content_root, metadata, platform)` — the `ocx package create` compile step (sibling of `dependency_pinning.rs`) scanning target directories of install-path-rooted (`${self.installPath}` and its `${installPath}` alias — one referent, not two spellings), interface-visible `PATH`-keyed env vars (`Path` also on a Windows target; every other key, e.g. `LD_LIBRARY_PATH`, skipped) for executables (Unix exec-bit vs. Windows extension allowlist `BIN_SCAN_WINDOWS_EXTENSIONS`); an exec-bit file is then header-sniffed by `bin_scan/program.rs` `is_program` (ELF in `eu-elfclassify --executable` order, Mach-O `MH_EXECUTE` only, anything unparseable or unrecognized kept); result is a plain `BTreeSet<BinaryName>`, a 0755 shared library is never in it; `verify_declared_binaries` — one-directional diff against a declared `Binaries` claim; `ScanMode` (`Auto`/`Verify`/`Off` — lib-local mirror of `ocx_cli::options::BinScanMode`, duplicated per lib-hosts-substance/CLI-thin convention); `resolve_binaries(content_root, metadata, platform, mode)` — full fill/verify/pass-through orchestration; `BinScanError` (`ClassifyExitCode` → `DataError` 65) — `UndeclaredBinary`, `DeclaredNotExecutable`, `Binary(#[from] BinaryError)`, `Scan(#[from] crate::Error)`. ADR `adr_declared_binaries_metadata.md` §2. |
| `libc_lint.rs` | `checks_declared_libc(platform)` — the ONE implementation of the lint's scope rule (Linux + `any`; every other concrete target out of scope). `check_declared_libc` early-returns on it and the CLI gates its `--no-libc-lint` bypass warning on it, so a bypass never claims something went unverified on a platform never checked. `check_declared_libc(content_root, metadata, platform)` — third `ocx package create` compile step (sibling of `bin_scan.rs` / `dependency_pinning.rs`): reads the ELF `PT_INTERP` of every file on an interface `PATH` dir (walked by `bin_scan::scan_directory_files`, no filter — the binaries scan's exec-bit/name-grammar predicates would hide files whose loader still matters). Scope resolution stays this module's own (`resolve_scan_scope`), deliberately NOT `bin_scan`'s: the two ask different questions of the same metadata; refuses a Linux `--platform` whose `os.features` do not cover the libc family the binaries need. Linux targets only (macOS has one libc; OCX defines no `libc.*` tag for Windows CRTs). Fail-closed: absent ELF magic is a positive "not in scope", but an ELF that will not parse or names an unattributable loader errors rather than passing as "needs nothing". `LibcLintError` (`ClassifyExitCode` → `DataError` 65, same code as resolve-time mirror `SelectResult::FeatureMismatch`; `Read` → `IoError` 74). ELF parsing delegates to the `elf` crate, same reader behind `oci::host_capabilities`. |
| `metadata/env.rs` | `Env` struct (array of Var); `EnvBuilder` |
| `metadata/env/var.rs` | `Var` with flattened modifier (key + Path, Constant, List or Default) |
| `metadata/env/path.rs` | Path modifier: prepended to existing values, `${self.installPath}` template |
| `metadata/env/constant.rs` | Constant modifier: replaces existing values, `${self.installPath}` template |
| `metadata/env/list.rs` | List modifier: appended to existing values with earlier occurrences removed, `${self.installPath}` template; `separator` REQUIRED on the wire (refused at `ValidMetadata`, not by serde, so the message names the var), defaulted to `" "` (`DEFAULT_SEPARATOR`) on `ocx.toml` / `--env`. `separator_is_valid` (non-empty, no `=`, `\n`, `\r`) + `is_separator_edged` are the shared predicates each surface folds into its own typed error (65 / 78 / 64) |
| `metadata/env/entry.rs` | `Entry { key, value, kind, separator }`: resolved env-var binding produced by `EnvResolver`; `separator` plain field, no invariant (`pub` fields, many struct-literal sites), settled at compose time by `env::reconcile_list_separators` |
| `metadata/env/apply.rs` | `EnvEntriesExt::apply_entries` folds resolved `Entry` vectors onto an `Env`; `reconcile_list_separators` |
| `metadata/env/modifier.rs` | `Modifier` enum (Path/Constant/List/Default + read-only `Unknown` fallback); `ModifierKind` = re-export of `ocx_launch::ApplyKind` (one type with the launch record's kind; derives `JsonSchema` under the `schema` feature so schemas `$ref` one vocabulary) |
| `metadata/env/dep_context.rs` | `DependencyContext` enum (`Full(Arc<InstallInfo>)` / `PathOnly`) for `${deps.NAME.*}` interpolation |
| `metadata/env/resolver.rs` | `EnvResolver`: per-var resolver — `resolve(&Var, self_env: &SelfEnvScope<Entry>) → crate::Result<Option<Entry>>` runs every filesystem/shape assertion; `resolve_without_emit_assertions(&Var, self_env: &SelfEnvScope<Entry>) → crate::Result<Option<Entry>>` resolves the identical value with those assertions suppressed (D8); surface gating happens upstream at `composer.rs` (see Environment Variable Types) |
| `metadata/slug.rs` | `SLUG_PATTERN_STR` (compiled as `SLUG_PATTERN`) regex + `SLUG_MAX_LEN` constant shared by `DependencyName` and `EntrypointName` validation |
| `metadata/template.rs` | `TemplateResolver` — resolves the four-body token grammar (`${self.installPath}`/`${installPath}` alias, `${self.env.KEY}`, `${deps.NAME.installPath}`, each optional `:native`/`:posix`) via the `scanner`/`render` submodules below; scan-then-gate (ADR `adr_interpolation_token_grammar.md` D9) |
| `metadata/template/gate.rs` | `Usage` enum (`Environment`/`EntryPointArgs`) + `AllowedTokens { deps: bool, self_env: bool }` capability gate; `first_disallowed_token` identifies the first token a `Usage` does not permit |
| `metadata/template/error.rs` | `TemplateError` variants — `UnknownToken { token, hint: UnknownTokenHint }`, `UnknownField`, `UnknownModifier`, `UndefinedSelfEnvRef`, `AmbiguousSelfEnvRef`, `DisallowedToken`, etc. — carry the D13 three-branch diagnostic (`UnknownTokenHint::{SuggestedRoot, Escape, SupportedBodies}`) |
| `metadata/template/scope.rs` | `SelfEnvScope<T>`: vars declared strictly earlier than the one resolving; shared by resolver and publish gate so both agree on legal `${self.env.KEY}` references |
| `metadata/template/scanner.rs` | `scan()` — the one recogniser for `${…}` tokens: single-pass, left-to-right, first-match-wins (R1 escape `$${` → literal `${`, R2 token, R3 literal fallback); `Segment`/`Token`/`TokenShape` types; the closed four-body set, each fully validated by the time it exists |
| `metadata/template/render.rs` | `RenderModifier` (`Native`/`Posix`) + `Host` (`Windows`/`Unix`, `Host::current()`); pure `render(value, modifier, host) -> Cow<'_, str>` — the `:native`/`:posix` rendering axis, distinct from the wire `type` axis (`env::modifier::Modifier`) |
| `metadata/validation.rs` | Two-layer split (D14): `ValidMetadata::try_from` runs on every ingress path and only asserts structural readability (`validate_env_modifier_types`, `validate_env_list_entries`); `validate_for_publish(metadata)` is the strict gate `ocx package create`/`push` call on top — `ValidMetadata::try_from` then `validate_env_tokens` (every `${deps.NAME.installPath}` resolves to a declared, non-ambiguous dep) and `validate_entrypoint_args` (refuses token classes `Usage::EntryPointArgs` does not permit) |
| `metadata/visibility.rs` | `Visibility` two-axis struct (`private` + `interface` booleans); four constants `SEALED`/`PRIVATE`/`INTERFACE`/`PUBLIC`; `through_edge`, `merge` algebra; `has_interface()` / `has_private()` accessors; `deserialize_entry_visibility` + `entry_visibility_schema` for `Var.visibility` field restriction |
| `bundle.rs` | `BundleBuilder`: tar archive creation with configurable compression |
| `cascade.rs` | Cascade algebra: `decompose()`, `cascade()`, `resolve_cascade_tags()`, `push_with_cascade()` |
| `cascade/graph.rs` | `ocx package cascade check`/`repair` pure fold + diff core — folds published versions into expected alias state, diffs against observed tags, plans registry rewrites; no I/O |
| `cascade/gather.rs` | Concurrent, bounded registry tag fetch (plus, for a logical identifier, the live index root) feeding the fold above |
| `cascade/apply.rs` | Batched, concurrent index PUTs applying a computed repair plan to the registry |
| `tag.rs` | `Tag` enum: Latest, Internal(InternalTag), Version, LegacyKeep, Other |
| `version.rs` | `Version` struct: semver-inspired with build + prerelease, rolling tag support |
| `version/identifier_order.rs` | `cmp_identifiers`: the one order of pre-release and build ids |
| `install_info.rs` | `InstallInfo`: identifier + metadata + content path |
| `description.rs` | Package description metadata (title, description, keywords, README, logo) |

## Metadata Schema

Rust types = **single source of truth**. JSON Schema generated by `ocx_schema` crate. Every `Serialize`/`Deserialize` struct needs `#[derive(schemars::JsonSchema)]` — see `subsystem-metadata-schema.md` § When Modifying Metadata Types.

```
Metadata (tagged enum: "type" = "bundle")
  └─ Bundle { version: V1, strip_components: Option<u8>, env: Env, dependencies: Dependencies, entrypoints: Entrypoints, binaries: Option<Binaries>, integrations: Integrations }
       └─ Env { variables: Vec<Var> }
            └─ Var { key: String, visibility: Visibility, modifier: Modifier (flattened) }
                 ├─ Path { required: bool, value: String }
                 ├─ Constant { value: String }
                 ├─ List { separator: Option<String>, value: String }
                 └─ Default { value: String }
```

`Visibility` = struct of two named booleans — `private` (self-axis), `interface` (consumer-axis) — with constants `Visibility::SEALED` (`{false, false}`), `PRIVATE`, `INTERFACE`, `PUBLIC` (`{true, true}`). Custom serde keeps wire format byte-identical with the four named strings.

Two accessors drive surface emission: `has_interface()` (`PUBLIC`, `INTERFACE`) gates TC entries and env-var entries for the interface surface (`--self` off, default exec); `has_private()` (`PUBLIC`, `PRIVATE`) gates the private surface (`--self`).

Inductive TC composition uses `through_edge(child_eff: Visibility)`: `child_eff.interface` false → `SEALED`; otherwise edge passes through unchanged. Diamond dedup uses `merge` (OR per axis). No `intersects` method exists.

`Var.visibility` uses `Visibility` directly but restricts valid wire values to `["private", "public", "interface"]` via `#[serde(deserialize_with = "deserialize_entry_visibility")]` and `#[schemars(schema_with = "entry_visibility_schema")]`. `"sealed"` rejected at parse (dead config — ADR Tension 4). Default `Visibility::PRIVATE`.

The canonical — and only — runtime surface build is `compose(roots, store, self_view)` in `crates/ocx_package_manager/src/composer.rs`: iterates each root's pre-built TC flat, gates by surface, emits only a dep's interface-tagged vars when that dep crosses an edge. Entries reach the process env through `EnvEntriesExt::apply_entries` (`metadata/env/apply.rs`); deliberately no second, ungated fold path on `Env` itself.

## Environment Variable Types

| Type | Behavior | Template | Example |
|------|----------|----------|---------|
| `path` | Prepended to existing value (like PATH) | `${self.installPath}` | `PATH=${self.installPath}/bin` |
| `constant` | Replaces existing value | `${self.installPath}` | `JAVA_HOME=${self.installPath}` |
| `list` | Appended to existing value, joined by `separator`, earlier occurrences of the same contribution removed | `${self.installPath}` | `GODEBUG=gctrace=1` with `separator: ","` |
| `default` | Sets the value only when the caller has not set the variable; a `constant` for the same key always wins; no `separator` | `${self.installPath}` | `ACME_LICENSE_FILE=${self.installPath}/license/site.lic` |

The `list` fold is pinned by `adr_env_modifier_types.md` D1 and implemented once in `ocx_launch::append_unique` (wrap in separator → replace every `sep+value+sep` with `sep` to a fixpoint → strip wrapper → append). Every shell snippet must implement the same algorithm, or the in-process env and exported text disagree on separator-bearing values.

The `default` decision is made once per boundary by `ocx_launch::settle_defaults` (`adr_env_modifier_types.md` D5); a settled list holds no `default` kind.

Resolution flow: `EnvResolver::new(content_path, &dep_contexts).resolve(var, self_env) → Option<Entry>` resolves a single `Var` to `Entry { key, value, kind, separator }`. For a `list` var it re-checks the separator edge on the *resolved* value — a parse gate only sees the authored template. The composer resolves **every** declared var in declaration order, crossing or not (D8, resolve-then-gate) — crossing through `resolve`, non-crossing through `resolve_without_emit_assertions` — so a crossing var can reference an earlier non-crossing one via `${self.env.KEY}`. Surface gating (`Visibility` against `has_interface()` / `has_private()`) decides only whether the resolved entry is pushed onto the emitted surface, not whether resolution runs; it is the composer's responsibility, not the resolver's.

## BundleBuilder

```rust
BundleBuilder::from_path(path)
    .with_compression(CompressionOptions)  // inferred from extension
    .create(output_path)                   // async, atomic (temp + rename)
```

Source = directory: adds all files to archive root (no top-level dir). `BundleBuilder` emits no progress; caller wraps `create()` in a `ProgressManager` spinner (e.g. `package create`). ADR: `adr_progress_architecture.md`.

## Cascade Logic

Cascade = **publisher convention** (not registry-enforced). `--cascade` automates derived tag updates.

- `cascade(version, others)` → returns versions to cascade to + `latest` eligibility
- Pre-releases without build: no cascade, never eligible for `latest`
- Pre-releases with build: cascade only to parent pre-release
- Regular versions: cascade up to major, eligible for `latest` if no blockers above
- `resolve_cascade_tags()`: platform-aware; checks each level's blockers for platform membership
- `push_with_cascade()`: pushes primary tag, then merges platform into cascade tags sequentially

## Version & Tag Parsing

`Version` struct: major (required), optional minor, patch, prerelease, build.

- `is_rolling()` — true if no build tag (all rolling: major, minor, patch, prerelease)
- `parent()` — version without innermost component (build→prerelease→patch→minor→major)
- Ordering: major.minor.patch by component; prerelease < release; pre-release and build ids through `version/identifier_order.rs` only, the one comparison (version ranges use it too); dots order, only `_` and the numeric components make rolling tags
- Build separator: `+` parses but normalizes to `_` in output (OCI forbids `+`)

`Tag` enum: `Latest`, `Internal(InternalTag)`, `Version(Version)`, `LegacyKeep { algorithm, hex }`, `Other(String)`. GC-safety keep tag is `InternalTag::Keep { algorithm, hex }` (`__ocx.keep.<alg>-<hex>`); `LegacyKeep` is the frozen `<alg>.<hex>` read arm, classified but never written.

## Quality Gate

Per task / review-fix iteration: `task verify:scoped --force`. No local full `task verify`, finalize included — CI is the full gate; `task verify:mark` always allowed (`subsystem-taskfiles.md` § Verify Tiers and the Verify Mark; `workflow-git.md` § Verification Levels).
