# Research: managed config tier and patch system, as shipped (0.6.x) and on branch `quo`

## Metadata

**Date:** 2026-11-30
**Domain:** packaging
**Triggered by:** redesign discussion on patch selection, fleet variation, wire-format evolution
**Expires:** 2027-05-30 (code moves fast; re-verify against HEAD)

Facts only, no recommendation. Baseline tag: `v0.6.8` (latest 0.6; `git tag --list 'v0.6*'` ends at v0.6.8). Branch HEAD is 47 commits past it. `ocx-mirror` read at `/home/mherwig/dev/ocx-sh/ocx-mirror` (read-only).

## 1. Managed config tier

**Seed.** `[managed]` table in a `config.toml`: `source` (full OCI reference), `required` (default true), `refresh` (`apply|notify|manual`, default notify), `interval` (`\d+[smhd]?`, default 1d), loader-set `system_locked` (`crates/ocx_config/src/managed.rs:17-56`). `OCX_MANAGED_CONFIG` env overrides `source` for one invocation, never written (`.claude/artifacts/adr_managed_config_tier.md:128-131`). Unknown keys in `[managed]` ignored (`managed.rs:11`, no `deny_unknown_fields`). Unknown `refresh` value ignored with a warning (`managed.rs:40-43`).

**Commands.** `ocx config setup` (adopt/clear/re-sync; fetch first, fence written only on success) `crates/ocx_cli/src/command/config.rs:25-46`; `ocx config update [VERSION] [--pause <dur>|--resume|--check]` (VERSION = tag | digest | tag@digest; pause cap 7d) `config.rs:48-65`; `ocx config push` (publish payload), `ocx config test` (`crates/ocx_cli/src/command/config_push.rs`, `config_test.rs`); `ocx self setup --managed-config` is the other writer (ADR `:131`, `:190`).

**Fetch.** Payload is an ordinary ocx package: top manifest (its digest = drift identity), image index -> entry with no platform or `any/any` -> image manifest -> layer with media type `MEDIA_TYPE_TAR_GZ`; flat image manifest accepted (`crates/ocx_config/src/managed_config/persistence.rs:236-296`). Three 64 KiB caps (declared, streamed, decompressed; `MAX_MANAGED_CONFIG_BYTES` `managed_config.rs:25`), layer digest re-verified (`persistence.rs:291-297`), tar scanned for `config.toml`. No `artifactType` check on this fetch (the v1 artifact type was superseded, ADR `:5-13`). Fetch client is built from the local-only mirror view so a payload cannot redirect its own refresh (`loader.rs:36-52`, ADR `:184-186`).

**Verify.** Digest only. No signature check of the payload: ADR `:297` "unsigned-but-digest-verified v1 = deliberate deferral". Identity gate: snapshot is merged only if `registry/repository` of the snapshot source equals the effective source and any seed digest pin equals the snapshot digest; tags float within a repo (ADR `:25-28`). A tag-pinned seed vs digest-pinned seed changes what a payload may carry (`trusted_root_json` only behind a digest pin, ADR `:323-327`; managed CA pem honoured unpinned except for the Sigstore client, `:416-424`).

**Store.** `$OCX_HOME/state/managed-config/`: `snapshot.json` (metadata: source, tag, digest, fetched_at) plus sibling `config.toml` (raw payload), `.last-refresh-check`, `pause.json`, `.patch-revalidation-timeout` (`managed_config/paths.rs:11-17`, ADR `:225-229`). Persist strips `[managed]` (warn) and `[update]` (debug) before writing (`persistence.rs:408-428`); write is two atomic renames, cross-file pairing best-effort (`persistence.rs:485-490`).

**Refresh.** Loader never touches the network. Background tick: gated on TTY stderr, non-CI, online, unpaused, past `interval`; `manual` skips it (ADR `:51-54`, `:166-169`). Drift detected by manifest-digest probe; `notify` prints an advisory, `apply` swaps silently. `ocx config update` always full, bypasses throttle. Since 0.6.8 the tick also revalidates patch descriptors on the payload's own `[patches]` tier only (`crates/ocx_package_manager/src/tasks/managed_config.rs:270-310`; `.claude/artifacts/plan_patch_refresh_745.md:75-92`, D-4, D-8, D-9).

**Contents.** Any `Config` section: `[registry]`, `[registries.*]`, `[mirrors.*]`, `[patches]`, `[trust]`, `[sigstore.*]`, `[shell]`, `[records]`, `extra_ca_certs_pem`, ... (`crates/ocx_config/src/lib.rs:85-170`). Excluded: `[managed]` (stripped), `[update]` (personal, ignored), path-form `extra_ca_certs` and `trusted_root` (stripped with warning; ADR `:329-331`). Cap 64 KiB.

## 2. Patch model

**Config tier.** `[patches]`: `registry`, `path` template (default `{registry}/{repository}`), `required` (default true), loader-set `system_locked` (`crates/ocx_config/src/patch.rs:14-45`). A system-scope tier with effective `required=true` locks: no lower tier (user, home, managed payload, explicit) can change it (`patch.rs:107-132`).

**Descriptor.** `PatchDescriptor { version, rules: Vec<PatchRule> }`; `PatchRule { match: String, packages: Vec<PackageRef>, required: Option<bool> }` (`crates/ocx_package_manager/src/patch/descriptor.rs:100-152`). Limits: 256 rules, 64 packages/rule, 512-byte pattern (`descriptor.rs:21-29`). Located by well-known tag `__ocx.patch` at `<patches.registry>/<expanded path>` per base package, plus the reserved repo `<registry>/global` for the global descriptor (`crates/ocx_package_manager/src/tasks/patch_discovery.rs:438-486`).

**Matcher kinds.** One kind only: a flat glob (`*` spans `/ : @`, `?`, `[set]`, `[!set]`, case-sensitive; `patch/matcher.rs:1-12`) matched against the forms of the base reference: `registry/repo`, canonical string, `registry/repo:tag` (untagged+undigested counts as `:latest`), `registry/repo@digest` (`descriptor.rs:226-246`). No platform, version-range, label, annotation, host, user or env matcher exists in code. Matches union, dedupe by companion identifier, first rule wins `required` (`descriptor.rs:248-262`).

**What a patch changes.** A companion is an ordinary ocx package; its `env` vars (and `integrations`) compose "as part of" the target on the target's surface (`ADR adr_infrastructure_patches.md:147`, `website/.../env-composition.md:117`, `:188-195`). Companion `entrypoints`/`files`: not found as a patch-specific path; it is a normal package, so only what composition reads (env, integrations) crosses. Companion that pulls a second digest of a repository the target closure already carries is refused (required: exit 65; optional: skipped) (ADR `:451`).

**Pipeline position.** Resolution/install: lazy descriptor discovery + companion install on base install (`patch_discovery.rs:145-175`, modes `Lazy|Revalidate|Sync`). Env composition: `PackageManager::resolve_env` -> `build_site_patch_set` (`tasks/resolve.rs:771`), overlay emitted globally after all publisher env, before project `[env]` (ADR `:126-147`; precedence table `env-composition.md:112-119`). Launch: launchers re-compose with `self_view=true`; names forwarded in exec state (`crates/ocx_package/src/launch.rs:14-60`). Metadata-only paths (`inspect --closure`, lazy prepare) do not model companions (ADR `:156`).

**Commands.** `ocx patch sync|freeze|publish|test|why` (`crates/ocx_cli/src/command/patch.rs`, `patch_*.rs`). `sync` scope = installed packages + every registered project lock + global descriptor (`patch.rs:34-49`).

**Opt-out.** `ocx.toml` `[package."<repo>"] no-patches = true` (`crates/ocx_project/src/config.rs:85-98`). Honoured by `ocx exec`, `ocx env`, direnv, and launchers reached from them; system-required tier ignores it (`env-composition.md:50-60`, `resolve.rs:846-850`).

## 3. Wire and persisted formats

| Format | String / name | Reader behaviour on unknown | Cite |
|---|---|---|---|
| Patch manifest | `artifactType` `application/vnd.sh.ocx.patch.v1`, tag `__ocx.patch` | other artifactType: `PatchError::UnexpectedArtifactType` (hard) | `patch/descriptor.rs:32`, `patch/persistence.rs:119-134` |
| Patch layer | `application/vnd.sh.ocx.patch.descriptor.v1+json`, exactly 1 layer, <= 1 MiB declared | wrong media type / layer count / size: typed hard errors | `descriptor.rs:35`, `persistence.rs:27`, `:124-130` |
| Descriptor JSON | `{"version":1,"rules":[...]}` | `version` != 1: `UnsupportedVersion` (hard); missing version: serde error; unknown fields in descriptor or rule: ignored (no `deny_unknown_fields` in `patch/`; rule keys `match`, `packages`, `required`); unparseable package ref: whole descriptor `InvalidDescriptorJson`; over limits: `DescriptorTooLarge` | `descriptor.rs:70-77`, `:174-216` |
| Descriptor-state / pin records | `state/patch-descriptors/<registry>/<repo>.json`, `state/patch-companions/<registry>/<repo>.json`: JSON `BTreeMap<String,String>` tag -> digest; stamp `state/patch-state.stamp` | not versioned; `__ocx.patch` key present/absent = three-state | `ocx_store/src/file_structure.rs:88-109`, `patch_discovery.rs:46-135`, `state_store.rs:331-334` |
| Patch snapshot | `patches.snapshot.json` `{version:2, companions{"reg/repo:tag":digest}, descriptors{"reg/repo":digest}}`, selected by `OCX_PATCH_SNAPSHOT` | version != 2: `UnsupportedSnapshotVersion` hard error; serde repr enum | `patch/snapshot.rs:14-32`, `:90-109` |
| `OCX_PATCHES` | JSON `{registry, path, required, system_required, no_patches[]}` forwarded to children | absent `no_patches` = empty (older writer); non-JSON / no string `registry`: error | `ocx_config/src/patch.rs:179-262` |
| Launch identities | digest -> {names, no_patches}, in exec state `__OCX_ENV_STATE`; header `major*(;seg)`, unknown header segments ignored | invalid major: whole state degrades to absent | `ocx_package/src/launch.rs:14-60`, `ocx_config/src/exec_state/header.rs:23-60`, `modifier.rs:61-65` |
| Managed config package | ordinary package; payload `config.toml` in tar+gzip layer; no ocx-specific `artifactType`/media type | see below | `persistence.rs:236-296` |
| Managed `config.toml` | root `Config` | no `deny_unknown_fields` anywhere in the tree: unknown sections and keys ignored; a parse failure of an identity-matching snapshot = `SnapshotUnusable` (exit 78) under `required`, warn otherwise | `ocx_config/src/lib.rs:75-84`, ADR `:65-95` |
| Managed snapshot | `snapshot.json` `{source, tag?, digest, fetched_at}` + `config.toml` | v1 snapshots readable (`tag=None`); old/unreadable = treated absent and re-synced | ADR `:30-31`, `:288-293` |
| Package metadata (env) | `type: bundle`, `version` repr enum, `env[]` `{key, type: path|constant|list, value, visibility}` | unknown `Metadata.type`: serde error; unknown bundle `version`: rejected (`serde_repr`); unknown env `type`: parses to `Modifier::Unknown`, refused at validation naming package+var; unknown bundle fields: ignored (no `deny_unknown_fields`) | `ocx_package/src/metadata.rs:27-30`, `metadata/bundle.rs:9-41`, `env/modifier.rs:12-60`, `metadata/validation.rs:121-137` |
| `ocx.lock` | stores no patch data | `deny_unknown_fields` on locked tools | `ocx_project/src/lock.rs:88`; patch lock-advisory plan `plan_patch_lock_advisory_tag.md:20-24` |
| Execution record | JSON `schemaVersion:"1"`; `patchSnapshot` digest; companions listed with role `companion` | n/a (writer) | `record/execution_record.rs:30`, `:93-96`, `:417-418` |
| OCI annotations | `org.opencontainers.image.{title,version,source,created,description,url,revision,vendor,authors,licenses}`, `sh.ocx.keywords`, `sh.ocx.layer.{strip-components,prefix}`, `sh.ocx.platform` (record-side) | not used by patch matching | `ocx_oci/src/annotations.rs:8-23`, `execution_record.rs:1053` |
| Other media types | `application/vnd.sh.ocx.package.v1`, `...package.v1+json`, `...description.v1` | | `ocx_oci/src/media_type.rs:9-15` |

## 4. 0.6.x versus this branch

- Patch tier first shipped in `v0.4.0` (artifact type string present in tree from v0.4.0; absent in v0.3.12). Config-as-package managed tier: types present from `v0.5.0`; the custom `application/vnd.sh.ocx.config.v1` media type appears in no tag (grep over every tag: 0 hits), so it never shipped. Patch snapshot `SnapshotVersion` was V1 at v0.4.0 and v0.5.0, V2 at v0.6.0 (and later), only V2 read now (`snapshot.rs:90-109`). Exec state (`__OCX_ENV_STATE`, carrying launch identities) is absent in v0.6.4 and present in v0.6.8; `__OCX_LAUNCH_IDENTITIES` appears in no 0.6 tag.
- Diff `v0.6.8..HEAD`: unchanged files: `crates/ocx_config/src/patch.rs`, `managed.rs`, all of `crates/ocx_package_manager/src/patch/` (descriptor, matcher, snapshot, persistence). Changed: `managed_config/persistence.rs` (parse errors no longer quote source line; private-file atomic write; +38/-), `managed_config/paths.rs` (+`.patch-revalidation-timeout`), `tasks/managed_config.rs` (+535, patch revalidation on tick, see 745), `managed_config/publish.rs` (+372), env modifier files (2-line each). `git diff --stat v0.6.8 HEAD` limited to these paths shows 9 files, +861/-108. So every patch wire format in section 3 is byte-compatible between v0.6.8 and HEAD.
- Not checked: wire format of docs/JSON-schema artifacts under `crates/ocx_schema` for these types.

## 5. Package identity at match time

- Matcher input is a `PackageRef` only: registry, repository, tag, digest (`descriptor.rs:226-246`). Nothing else (annotations, metadata, version) is passed.
- `ocx.lock` keeps bare repository + per-platform leaf digests; the `ocx.toml` tag is re-joined as an "advisory tag" at lock->identifier sites (`plan_patch_lock_advisory_tag.md:20-24`, C-003/C-004 `:84-90`).
- Digest-only user input: package dir is keyed by registry+digest and shared across repositories; a launcher re-entry mints `<default-registry>/file-url-mode/<hex>@digest` unless the composing parent forwarded names (`design_launcher_patch_identity.md:8-21`); forwarding is implemented (`ocx_package/src/launch.rs`).
- Version recorded other than the tag: OCI annotation `org.opencontainers.image.version`, written on the published image index only when `--ci-annotations` or `--annotation` is used; variant prefix stripped; no annotation if the tag is not a version (`ocx_cli/src/command/package_push.rs:99-125`, `ocx_shell/src/ci/annotations.rs:14-39`). Package metadata (`Bundle`) has no version field of the package (only the metadata format `version`) (`metadata/bundle.rs:38-85`). Whether a pulled index annotation is readable offline at match time: not wired; not found.
- Mirror tool (`/home/mherwig/dev/ocx-sh/ocx-mirror`, HEAD `0cb959a`): spec `annotations:` block rides as `--annotation KEY=VALUE`, merged over auto-detected; GitHub run pins `image.created`; `image.version` is left to `ocx package push --ci-annotations` per push (`crates/ocx_mirror_spec/src/annotations.rs:1-60`, `crates/ocx_mirror_pipeline/src/python_push.rs:198`).

## 6. Env composition operators

- Three modifiers: `constant` (replaces), `path` (prepends, move-to-front, optional `required` = path must exist else composition fails exit 65), `list` (appends, move-to-back, `separator` required; two different explicit separators for one key = exit 65) (`metadata/env/modifier.rs:12-40`, `path.rs:11-22`, `list.rs:22-42`; `env-composition.md:152-170`). Each var carries `visibility` (private default, public, interface) (`env/var.rs:26-42`).
- Idempotent: `path` and `list` re-application never grows the value; `constant` is trivially idempotent (`env-composition.md:25-29`, `:160-165`). Conditional-on-env-state operator: none. `required` on `path` is a failure check, not a conditional apply. `${self.env.KEY}` interpolation reads this package's earlier-declared key (`env-composition.md:176-184`). Open issue [#690](https://github.com/ocx-sh/ocx/issues/690) asks for a `default` modifier.
- Precedence (ambient low to high): ambient env, package env, patch-companion overlay (after all package env), project `[env]`, group `[env]`, `--env` (`env-composition.md:112-119`). Patch order: global descriptor first, then per-package (ADR `:300`); targets in visit order, then rule order, then companion order (ADR `:146`).

## 7. Determinism

- `ocx.lock` records no patch state (ADR C4 `:58`; grep of `ocx_project/src/lock.rs`: no patch hits).
- Float by default: companion tag -> digest pin recorded under `state/patch-companions/` at first resolve; `ocx patch sync` is the one command advancing pins; explicit network commands (`install`, `pull`, `lock`, `add`, `update`, `package test`) revalidate descriptors by digest probe (ADR amendments `:152`, `:199`).
- Freeze: `ocx patch freeze` writes `patches.snapshot.json` (companions keyed `reg/repo:tag`, descriptors keyed `reg/repo`); `OCX_PATCH_SNAPSHOT` makes every command but `sync`/`freeze` use only it, `sync` refused exit 78 (ADR S1 `:193`, `patch/snapshot.rs:60-70`, `patch_discovery.rs`).
- `--frozen` freezes package tier only, not patches (`record/execution_record.rs:401-405`).
- Records: execution record lists companions with role `companion` and the snapshot file digest in `patchSnapshot` (`execution_record.rs:93-96`, `:408-418`).
- Update reach: `ocx patch sync`; `ocx config update` and `self setup` re-sync patches from a changed managed payload (`tasks/managed_config.rs:270-296`); background tick revalidates descriptors only for the payload's `[patches]` tier and never installs from a local or env tier (`:298-304`, 745 D-8); open shells recompose via `state/patch-state.stamp` watch member (745 D-1..D-3).

## 8. Precedence today

- Config merge low to high: compiled defaults, system, user, `$OCX_HOME`, managed payload, `OCX_CONFIG` list, `--config`, env vars (except 5 ladder vars), CLI flags (`website/.../explanation/configuration.mdx:113-121`). Project `ocx.toml` is a separate tier; `[patches]`/`[managed]`/`[shell]` are read from `config.toml` tiers only.
- System locks: system-scope `[patches]` with effective `required=true`, `[managed] required=true`, `[registry]`, `[mirrors]`, extra-CA pair cannot be changed by any lower tier including the managed payload (`patch.rs:107-132`, ADR `:171-173`, `:459-471`). `OCX_NO_CONFIG=1` drops the discovered chain and managed snapshot but keeps system-locked sections (`configuration.mdx:158`).
- Env for patches: `OCX_PATCHES` (JSON, forwarded; read when no config declares a tier, `app/context.rs`), `OCX_PATCH_SNAPSHOT`, `OCX_MANAGED_CONFIG`, `OCX_NO_CONFIG_REFRESH` (`ocx_env/src/vars.rs:173-195`, ADR `:249`).
- Machine-level opt-out/override of a patch: per-package `no-patches` is project-file only (not machine); no env var, CLI flag or user-config key disables patches or one companion on a host (grep of `no_patches|no-patches` in CLI/env: none outside `ocx.toml`). A non-system-locked `[patches]` can be redirected or removed by a higher tier (`PatchConfig::merge`, `patch.rs:117-132`); a system-required one cannot.

## 9. Design records

- `adr_infrastructure_patches.md` (Proposed 2026-06-19, amended to 2026-10-01). Decides: compose-time site overlay (Option B), companions are ordinary packages, no ledger/store, flat glob match, `global` reserved repo, whole-tier `sync`/`freeze`, `required` default fail-closed, system-scope lock. Rejected: install-time TC injection (violates C4). Deferred: per-entrypoint patch config; signature check of descriptors (resolve.rs comment "no signature check").
- `adr_patch_env_resolution_uniformity.md` (Accepted 2026-07-01). `PatchScope` required argument, delete silent default; launcher forwards opt-out. Accepted limitation F1: digest-match over-suppression (since replaced by name-based, see negative).
- `design_launcher_patch_identity.md` (Status: proposed). Composing process forwards digest-keyed name map so tag-scoped rules match at launcher; retire digest leg of `no_patches`. Non-goal: launcher recovering identity alone. Deferred: lazy-mode shim hop noted `:111`, `:164`.
- `plan_patch_lock_advisory_tag.md` (review, 2026-09-29). Tag from `ocx.toml` re-joined to lock-built identifiers; lock format unchanged; tag stays advisory, digest wins. Deferred: launcher synthetic id (AF1), install-time discovery for project tools (#550).
- `plan_patch_refresh_745.md` (done 2026-11-23). Stamp file as watch member; tick revalidates not syncs; tier authority = managed payload only. Out of scope: platform in download-bar label, `ocx direnv` reload (`:102-111`).
- `adr_managed_config_tier.md` (Accepted; amended 07-05 v2, 07-31, 08-06, 08-19, 08-23, 09-13, 09-15). Config-as-package; tolerance of unknown fields is a tier requirement; incompatible change ships under a new tag family; pull-based, no downgrade monotonicity; unsigned deferred to trust-policy [#98]/[#99] (`:297`); no console/fleet visibility beyond `config update --check`.
- `impl_map_patches.md`, `impl_map_patches_phase6.md` (grounding maps for the ADR phases; no independent decisions).
- `research_patch_global_slot_isolation.md` (2026-09-24). Test-scaffolding finding: shared global descriptor slot; `patches.registry` accepts a path prefix so each test can own a slot.
- `research_ocx-patches-dist-shim.md`: not found in `.claude/artifacts` or `.agents/research`.

## 10. Open GitHub issues (via `gh`, worked)

Patch search: [#483 ocx package patch](https://github.com/ocx-sh/ocx/issues/483); [#444 stable links for patches](https://github.com/ocx-sh/ocx/issues/444); [#191 support of patches and managed config in rules](https://github.com/ocx-sh/ocx/issues/191); [#674 Patch companions: heal an optional companion whose pin survives but files are gone; GC roots for launcher alias names](https://github.com/ocx-sh/ocx/issues/674); [#690 feat(env): a `default` modifier that keeps a value the caller already set](https://github.com/ocx-sh/ocx/issues/690); [#69 remove identifier requirement for launcher-exec root package](https://github.com/ocx-sh/ocx/issues/69). Rest of the 14 results are keyword noise (PATCH HTTP verb, test lint).
Managed config search: [#191](https://github.com/ocx-sh/ocx/issues/191); [#480 GitLab's container registry cannot host ocx packages (`artifactType` allowlist)](https://github.com/ocx-sh/ocx/issues/480); [#455 [registries.<name>] trusted_host inconsistent between claim and announce](https://github.com/ocx-sh/ocx/issues/455); [#333 make index/registry timeouts, retries and fan-out configurable](https://github.com/ocx-sh/ocx/issues/333); [#781 non-blocking review findings of the index catalog check](https://github.com/ocx-sh/ocx/issues/781).

## negative:

- ADR file path mismatch: `adr_infrastructure_patches.md:304-312` says discovery state is the tag store `tags/{patch_registry}/{repo}.json`; code keeps it under `state/patch-descriptors/` and `state/patch-companions/` (`ocx_store/src/file_structure.rs:88-109`).
- `adr_infrastructure_patches.md` Status is "Proposed" and `design_launcher_patch_identity.md` is "proposed"; both are implemented (patches shipped since v0.4.0; `LaunchIdentities` in `ocx_package/src/launch.rs`).
- Digest-match opt-out (`adr_patch_env_resolution_uniformity.md` "Resolution") is replaced in code by identity-name opt-out only (`tasks/resolve.rs:846-848`); the uniformity ADR text was not amended. The launch-identity design says the key is `__OCX_LAUNCH_IDENTITIES`; at v0.6.8 and HEAD names ride in exec state instead (no tag contains the key).
- `adr_managed_config_tier.md` body still lists `MANAGED_CONFIG_ARTIFACT_TYPE`/layer media consts (`:221-223`); they do not exist in code (grep 0 in v0.6.8). In-record v2 amendment (`:5-13`) supersedes. Likewise "single file snapshot" (`:154`) vs two-file (`:225-229`, code).
- ADR C4 says patches are not lock content; `plan_patch_lock_advisory_tag.md` shows tag-scoped rules still need the `ocx.toml` tag at match time, so the lock's lack of tag is a live defect source.
- `research_ocx-patches-dist-shim.md` does not exist.
- No version-range, platform, annotation, or labeled-group matcher anywhere; no machine-level opt-out; descriptors and managed payload unsigned.

## leads:

- `crates/ocx_config/src/exec_state/**` is the in-flight evolution channel (versioned header, golden field names `exec_state/types/field_names.golden.json`); worth reading before proposing any new forwarded patch field.
- `OCX_PATCHES` JSON is a second, unversioned forwarding channel (`ocx_config/src/patch.rs:179`) next to exec state.
- `crates/ocx_cli/src/command/patch_why.rs` and `api/data/patch_why.rs` give per-var provenance; useful for a "which rule won" UX.
- GitLab registries reject unknown `artifactType` ([#480](https://github.com/ocx-sh/ocx/issues/480)): bears on `application/vnd.sh.ocx.patch.v1`.
- `PatchTagMap` JSON files are unversioned `BTreeMap<String,String>` (`patch_discovery.rs:63`); a format change there has no version gate.
- `crates/ocx_schema/tests/golden/execution-record.json` is the golden for the record schema.
