# Research: history of the patch system and the managed config tier

## Metadata

**Date:** 2026-11-30
**Domain:** packaging
**Triggered by:** redesign discussion `.agents/discussions/patch-system-v2.md` (patch selection, fleet variation, wire-format evolution)
**Expires:** 2027-05-30 (history is stable; open-issue states and branch contents decay)

Facts only, no recommendation. Commit links: `https://github.com/ocx-sh/ocx/commit/<sha>`. `gh` searches ran against `ocx-sh/ocx`; every issue author association below is "maintainer" (MEMBER) unless stated "external" (NONE). Complements `.agents/research/patch-system-v2-codebase-recon.md` (current code) and does not repeat it.

## 1. Timeline

Patches, design:
- 2026-03-22 first ADR draft on branch `feature/patches` (modelled patches as `EdgeKind`/Kahn graph edges); committed 2026-03-28 as [0ccde04e](https://github.com/ocx-sh/ocx/commit/0ccde04e), PR [#21](https://github.com/ocx-sh/ocx/pull/21) (closed unmerged 2026-07-05). Its `match` was "Glob pattern matched against the package tag" (`git show 0ccde04e:.claude/artifacts/adr_infrastructure_patches.md:261`).
- 2026-05-14 milestone [#111](https://github.com/ocx-sh/ocx/issues/111) and phase issues [#112](https://github.com/ocx-sh/ocx/issues/112) to [#117](https://github.com/ocx-sh/ocx/issues/117) (config tier, descriptor, companion install, overlay, sync/GC, acceptance).
- 2026-06-19/20 ADR rebased onto two-env composition, site-tier model, ledger dropped, unified match: [d02de4d2](https://github.com/ocx-sh/ocx/commit/d02de4d2), [5a84851c](https://github.com/ocx-sh/ocx/commit/5a84851c).
- 2026-06-21 global descriptor moves from registry root to reserved repo `global`: [158f319b](https://github.com/ocx-sh/ocx/commit/158f319b).

Patches, code:
- 2026-07-02 [e78e1948](https://github.com/ocx-sh/ocx/commit/e78e1948) the `ocx patch` group (freeze, sync, publish, test, why), `[patches]` tier, `OCX_PATCHES`, descriptor, `PatchScope`, `no-patches`. First release v0.4.0 (2026-07-03). Umbrella PR [#172](https://github.com/ocx-sh/ocx/pull/172) closed unmerged; [#181](https://github.com/ocx-sh/ocx/pull/181) merged.
- 2026-07-03 [42e7de03](https://github.com/ocx-sh/ocx/commit/42e7de03), [3302ffde](https://github.com/ocx-sh/ocx/commit/3302ffde) (`--registry` override), [9badd3c8](https://github.com/ocx-sh/ocx/commit/9badd3c8) (`any` companions in sync).
- 2026-07-26 [41a8963b](https://github.com/ocx-sh/ocx/commit/41a8963b) `PatchScope` becomes `EnvScope`.
- 2026-08-05/06 [76f0b682](https://github.com/ocx-sh/ocx/commit/76f0b682) companion applied once per compose; [70d4d96c](https://github.com/ocx-sh/ocx/commit/70d4d96c) overlay for the requested platform, not the host.
- 2026-08-07 [d4aa71d3](https://github.com/ocx-sh/ocx/commit/d4aa71d3) companion pins move from the shared local index to `state/patch-companions/`; [5c0b8112](https://github.com/ocx-sh/ocx/commit/5c0b8112) `--frozen` scopes to the package tier ([#293](https://github.com/ocx-sh/ocx/issues/293)); [c5582f19](https://github.com/ocx-sh/ocx/commit/c5582f19) snapshot V1 to V2 (breaking, v0.5.7).
- 2026-09-04 [52d029df](https://github.com/ocx-sh/ocx/commit/52d029df) JSON key `no-patches` becomes `no_patches`.
- 2026-09-30 [f402b39a](https://github.com/ocx-sh/ocx/commit/f402b39a) tag-scoped rules match tools resolved from `ocx.lock` (PR [#552](https://github.com/ocx-sh/ocx/pull/552)).
- 2026-10-01 PR [#566](https://github.com/ocx-sh/ocx/pull/566) (fixes #550, #551, #560, #563, #564, #565): [e8cf5c02](https://github.com/ocx-sh/ocx/commit/e8cf5c02) multi-form matching (v0.6.4); PR [#568](https://github.com/ocx-sh/ocx/pull/568): [b9e305a9](https://github.com/ocx-sh/ocx/commit/b9e305a9) companion composes as part of its target, [48f6b3d6](https://github.com/ocx-sh/ocx/commit/48f6b3d6) conflicting companion closure refused, [dd7e916c](https://github.com/ocx-sh/ocx/commit/dd7e916c) + [adcb46c1](https://github.com/ocx-sh/ocx/commit/adcb46c1) `OCX_LAUNCH_IDENTITIES` so rules reach launchers.
- 2026-10-20 [56155691](https://github.com/ocx-sh/ocx/commit/56155691) sync fetches once (PR [#629](https://github.com/ocx-sh/ocx/pull/629)).
- 2026-10-25 [a4c8ef1c](https://github.com/ocx-sh/ocx/commit/a4c8ef1c) rename to `__OCX_LAUNCH_IDENTITIES` (PR [#659](https://github.com/ocx-sh/ocx/pull/659)); 2026-11-03 [833e8cb5](https://github.com/ocx-sh/ocx/commit/833e8cb5) `ocx clean` keeps dependency-matched companions (PR [#677](https://github.com/ocx-sh/ocx/pull/677)).
- 2026-11-08 [cf9fa347](https://github.com/ocx-sh/ocx/commit/cf9fa347) `__OCX_ENV_STATE` replaces the identity variable as the carrier (PR [#688](https://github.com/ocx-sh/ocx/pull/688), v0.6.6).
- 2026-11-23 [19f2fa9f](https://github.com/ocx-sh/ocx/commit/19f2fa9f) open shells pick up patch changes, republished patch found (PR [#770](https://github.com/ocx-sh/ocx/pull/770), issue [#745](https://github.com/ocx-sh/ocx/issues/745)); not in any tag (`git tag --contains` empty; v0.6.8 is 2026-11-15). 2026-11-24 [2f4ef0f2](https://github.com/ocx-sh/ocx/commit/2f4ef0f2) damaged descriptor layer in an import is a data error.

Managed config:
- 2026-07-05 [2ed7b5d2](https://github.com/ocx-sh/ocx/commit/2ed7b5d2) the tier as config-as-package (`ocx config push`, `config update`, `self setup --managed-config`); first tag v0.4.2 (2026-07-06). PR [#185](https://github.com/ocx-sh/ocx/pull/185) closed 2026-07-05.
- 2026-07-09 [e31f4f89](https://github.com/ocx-sh/ocx/commit/e31f4f89) snapshot split in two files (v0.4.3); [90d3fe58](https://github.com/ocx-sh/ocx/commit/90d3fe58) patches auto-sync after a config update; 2026-07-10 [64759478](https://github.com/ocx-sh/ocx/commit/64759478) `ocx config setup`.
- 2026-07-31 [ae37ddfa](https://github.com/ocx-sh/ocx/commit/ae37ddfa) `deny_unknown_fields` dropped across `Config`, `required` gate consumes snapshot state (v0.5.0).
- 2026-08-05 [516c8521](https://github.com/ocx-sh/ocx/commit/516c8521) `ocx config test`; 2026-08-07 [4d5ab170](https://github.com/ocx-sh/ocx/commit/4d5ab170) setup re-syncs on every run (PR [#296](https://github.com/ocx-sh/ocx/pull/296)).
- 2026-08-19 [86eecbac](https://github.com/ocx-sh/ocx/commit/86eecbac) Sigstore trusted root rides in the payload; 2026-09-15 [c9a0dfb6](https://github.com/ocx-sh/ocx/commit/c9a0dfb6) extra CA roots.
- 2026-11-19 [f905733b](https://github.com/ocx-sh/ocx/commit/f905733b) `OCX_CONFIG` takes a list; [1a22c8e1](https://github.com/ocx-sh/ocx/commit/1a22c8e1) parse errors no longer quote source.
- 0.6.8 to branch: patch revalidation on the managed tick, plan `.claude/artifacts/plan_patch_refresh_745.md` (the recon covers the code).

Release dates: v0.4.0 2026-07-03, v0.4.2 07-06, v0.5.0 07-31, v0.6.0 08-31, v0.6.4 (contains e8cf5c02, b9e305a9, 48f6b3d6, adcb46c1), v0.6.6 2026-11-12, v0.6.8 2026-11-15 (`git tag --contains`).

## 2. Why the flat glob

Three eras (all quotes from design records):
1. March draft: glob against the **tag only**. "`match` | string | Glob pattern matched against the package tag. `*` matches all tags." (`0ccde04e:.claude/artifacts/adr_infrastructure_patches.md:261`).
2. June rework: glob over the **full canonical string** `registry/repository:tag[@digest]`. Reason recorded: "There is **no** path-glob-for-global vs tag-glob-for-package split — that was the drift to avoid." (`.claude/artifacts/adr_infrastructure_patches.md:264`). Engine: "flat matcher (not `glob::Pattern`, which is path-aware and stops `*` at `/`) ... ~20 lines, no `**`, no new dep" (`:266`). Changelog row: "kills the global/package match drift" (`:443`). The original edge-case rule, "An **untagged** identifier ... will *not* match `*:*` by design — explicitness over silent match" (`:276`), was reversed by #565.
3. 2026-09-30 to 10-01, [#565](https://github.com/ocx-sh/ocx/issues/565) (maintainer, 1 line, closed next day): "there should be a simple way to match a package for a patch no matter if or not tag or digest, further `:*` should match no tag (imho) because its the same as `:latest`". Result e8cf5c02: bare repository rule matches every tag and digest; untagged counts as `:latest` (ADR amendment `:278-289`, `:447`). The matcher file itself was left unchanged; candidate forms are chosen in `collect_companions`.

Alternatives on record for the matcher itself: none. Searched `regex`, `semver range`, `version range`, `annotation`, `label`, `platform` in the ADR, `impl_map_patches*.md`, the plans and the launcher design: no record weighs version ranges, annotations, labels or regex as match inputs. The only "version" mention is the March draft's "version-matched patch rules" for the rejected same-repository `__ocx.patch` tag (`0ccde04e:...:71`). Adjacent alternatives that WERE weighed, about where descriptors live, in the March ADR (lines 58-110): Referrers API ("Version/platform-specific by design (subject = digest)" but "Same-registry constraint", GHCR lacks Referrers), well-known tag in the source registry ("Requires push access to source registry"), client-configured patch registry (chosen), metadata embedded in the package ("Publisher must anticipate all enterprise needs"). The June ADR keeps the choice: "Options 1/2/4 ... all require push access to registries the operator doesn't control, or publisher cooperation — rejected as before" (`adr_infrastructure_patches.md:85`).

Composition-model alternatives (June ADR `:83-116`): Option A, install-time TC injection, rejected on "Fatal flaw vs C4" (patch update would rewrite a content-addressed `resolve.json`); Option B compose-time overlay chosen.

Tag is advisory because the lock stores bare repository plus leaf digests: `plan_patch_lock_advisory_tag.md:31`; fix re-joins the `ocx.toml` tag (PR [#552](https://github.com/ocx-sh/ocx/pull/552)). Digest-only input and launcher re-entry have no tag: `design_launcher_patch_identity.md` (Status: proposed), issue [#69](https://github.com/ocx-sh/ocx/issues/69).

## 3. Tried, then reverted, replaced or abandoned

| What | When | Recorded reason |
|---|---|---|
| Graph-edge patch model (`EdgeKind`, Kahn) | draft 03-28, dropped 06-19 | "never landed on `sion` — it was overtaken by the **two-env composition** refactor" (`adr_infrastructure_patches.md:14`) |
| Install-time TC injection (Option A) | rejected 06-19 | violates C4 independent update; rewrites CAS object (`:93`) |
| `artifacts/` store, then `state/patches.json` ledger | dropped 06-19 | "a companion *is* a package"; "Drop the ledger too — derive, don't cache" (`:442-443`) |
| `global = [...]` config list; global descriptor at registry root | list dropped 06-19; root moved 06-21 | an empty repository path is invalid OCI (`NAME_INVALID` on registry:2/Harbor/GHCR) (`:15`) |
| `ocx patch update <pkg>` | replaced 06-19 | host-level `ocx patch sync`, whole tier (`:441`) |
| Managed config as custom artifact (`application/vnd.sh.ocx.config.v1` + `+toml`, oras push recipe, "Decision H") | designed in the ADR and `research_oci_config_artifact.md`; superseded 07-05 before any release | "reuse the existing package machinery instead of growing a parallel artifact subsystem; the feature was unreleased, so the flag-day rewrite carried no migration burden" (`adr_managed_config_tier.md:5-13`). No tag contains the media type (recon). |
| Managed config single-file snapshot (config inlined as escaped string) | 07-09 | "unreadable and ungreppable"; two atomic renames, cross-file pairing best-effort, "no migration: a stale-format file is treated as absent" ([e31f4f89](https://github.com/ocx-sh/ocx/commit/e31f4f89)); [#187](https://github.com/ocx-sh/ocx/issues/187) "format of toml in json is akward" |
| `deny_unknown_fields` on `[managed]` and the whole `Config` tree | 07-05 (managed), 07-31 (tree) | one added key bricked older binaries: "a failed parse costs the *whole* payload, not the one key" ([ae37ddfa](https://github.com/ocx-sh/ocx/commit/ae37ddfa)) |
| Companion pins in the shared local index | 08-07 | broke "a pin moves only when named"; `match: "*"` leaked companions into git-tracked `OCX_INDEX` ([d4aa71d3](https://github.com/ocx-sh/ocx/commit/d4aa71d3)); "owner-chosen clean break" |
| Interface-only companion projection | 10-01 | replaced by "a patch composes as part of its target" (breaking; b9e305a9 body, ADR row 2026-10-01) |
| Digest-keyed patch opt-out (`PatchScope` era) | 07-01 ADR, replaced by name-based by 10-01 | accepted limitation F1 "digest matching over-suppresses" (`adr_patch_env_resolution_uniformity.md:168`); launcher design: "`OCX_PATCHES` no longer carries digest opt-out keys. A launcher from an older ocx nested under a newer parent loses that leg. Accepted pre-1.0" (`design_launcher_patch_identity.md:200`) |
| Launcher identity channel `OCX_LAUNCH_IDENTITIES` | shipped in v0.6.4 and v0.6.5 (plain name); renamed 10-25 (the `__` form never released); gone from v0.6.6 | replaced by `__OCX_ENV_STATE` (cf9fa347); the design record still names `__OCX_LAUNCH_IDENTITIES` |
| Launcher identity from `refs/origins`, baked into the launcher body, project-lock lookup from CWD, inside `OCX_PATCHES`, fail-closed when absent | rejected at design time | `design_launcher_patch_identity.md:171-192` ("Origins carry no tag, so `repo:*` still fails"; "one launcher serves N repositories") |
| Global patches on an empty toolchain | decided No 2026-07-08 ([#188](https://github.com/ocx-sh/ocx/issues/188)) | "Model integrity ... `match: "*"` means 'any base,' not 'ambient env with no base.'" |
| Rootless install identity (remove synthetic `file-url-mode/<hex>` id) | open, not started ([#69](https://github.com/ocx-sh/ocx/issues/69), 2026-09-04 comment: "NOT_STARTED ... ADR-class and still undecided") | design doc: "orthogonal and ADR-class" (`design_launcher_patch_identity.md:187`) |

## 4. Wire-format changes and compatibility handling

- **Patch descriptor and manifest.** Unchanged since v0.4.0: `version:1`, `rules[].match|packages|required`, `artifactType` `application/vnd.sh.ocx.patch.v1`, layer `...patch.descriptor.v1+json`, limits 256/64/512 (`git show v0.4.0:crates/ocx_lib/src/patch/descriptor.rs`, current `crates/ocx_package_manager/src/patch/descriptor.rs`; only e78e1948 and e8cf5c02 touch the file). No version bump ever; no compatibility handling needed or built.
- **Semantic change, same bytes.** e8cf5c02 (v0.6.4) changed what a stored `match` string selects (bare repo now matches all tags, untagged is `:latest`). Binaries before v0.6.4 and from v0.6.4 read one descriptor differently. Marked `!` (changelog line is the commit subject); no gate, no migration.
- **Patch snapshot.** V1 (v0.4.0, v0.5.0 to v0.5.6) to V2 in v0.5.7. Companions re-keyed `reg/repo` to `reg/repo:tag`. "there is deliberately no reader for the version 1 key scheme, since a second parse path could disagree with a fresh freeze"; old file refused (exit 65) naming `ocx patch freeze` (c5582f19 body). Newer binaries refuse V1; older binaries (<0.5.7) given a V2 file: not recorded.
- **Managed payload.** Custom media type never shipped (see 3). Package form since v0.4.2. Tolerance rule added v0.5.0: added keys ignored fleet-wide; "Tolerance covers added keys only. A key whose meaning or value shape changes ships under a new tag family, with fleets migrating as they upgrade" (ae37ddfa body; user docs `guides/manage-config-centrally.mdx:126-130`). Binaries before v0.5.0 still `deny_unknown_fields` on `[registry]`, `[registries.*]`, `[mirrors]`, `[managed]`: a newer payload with a new key there fails their parse. No server-side or version-gate mechanism exists.
- **Managed snapshot.** v1 (embedded string) to v2 (adds `tag`) to two-file (e31f4f89). All handled by "stale-format file is treated as absent and re-synced"; v1 readable with `tag=None` (ADR `:30`).
- **Identity variable.** `OCX_LAUNCH_IDENTITIES` (v0.6.4/0.6.5) is read by those binaries only; v0.6.6 carries identity in `__OCX_ENV_STATE`. No alias or shim. Mixed nested versions lose the leg (launcher design `:198-200`).
- **JSON status key.** `no-patches` to `no_patches` (52d029df), breaking, no alias.
- **Pattern in all cases:** pre-1.0 clean break, announced by the `!` commit subject; AGENTS.md "Even interfaces break pre-1.0 ... except already-published packages must keep resolving".

## 5. Issues and PRs

Searches run: "patch" (50 hits, mostly keyword noise), "managed config" (30), "patches", "descriptor". Relevant open items first.

Requested items:
- [#483](https://github.com/ocx-sh/ocx/issues/483) open, maintainer, 2026-09-16: title `ocx package patch`; body one line, "need some way to patch/update the manifest of a package, ie. binary missing". No comments. Not about the site-patch system; a metadata-fix verb.
- [#444](https://github.com/ocx-sh/ocx/issues/444) open, maintainer, 2026-09-09: title only, "stable links for patches"; empty body, no comments. Need undefined on record.
- [#191](https://github.com/ocx-sh/ocx/issues/191) open, maintainer: carry managed config and patch settings into build-rule wrappers. Comment 2026-08-29: Bazel half shipped (rules_rs `config`, `no_config`, `patch_snapshot` attributes, v0.2.0 2026-08-03); CMake half (`find_ocx`) not started. 2026-09-04 re-verify: PARTIAL, size S, gate = satellite repo.
- [#674](https://github.com/ocx-sh/ocx/issues/674) open, maintainer, 2026-11-02: follow-up to [#666](https://github.com/ocx-sh/ocx/issues/666) (closed). Two deferrals: heal an optional companion whose pin survives but files are gone (compose silently skips); GC cannot root a companion matched only through a launcher alias name.
- [#690](https://github.com/ocx-sh/ocx/issues/690) open, maintainer, 2026-11-10: a `default` env modifier ("set only when the caller has not"); motivating case licensed tools where CI patch, developer default and named-user license must coexist. Proposes a fourth modifier type because older ocx parses an unknown `type` into `Modifier::Unknown` and refuses, whereas a flag on `constant` "could be ignored by an older client, which would then clobber the user's value". Related #265, #326.
- [#69](https://github.com/ocx-sh/ocx/issues/69) open, maintainer, 2026-04-29: remove the identifier requirement for launcher-exec root package. Comment 2026-09-04 requires "Preserve the patch opt-out behaviour ... The synthetic `file-url-mode/<digest>` repo name is relied upon never to match a real repo-key".
- [#480](https://github.com/ocx-sh/ocx/issues/480) open, external author, 2026-09-16: GitLab registry rejects unknown `artifactType`/`config.mediaType` (`MANIFEST_INVALID ... unknown media type: application/vnd.sh.ocx.package.v1`). Maintainer re-measure 2026-11-13: unchanged for `package copy`; GitLab-compatible push shape deferred. External comment 2026-11-13: `REGISTRY_FF_DYNAMIC_MEDIA_TYPES` feature flag lets self-hosted GitLab accept new media types; reports hosting "a large number of OCX packages". Patch descriptors use a custom `artifactType` too (not tested on GitLab in the issue).

Other patch/managed issues (need, raiser):
- [#565](https://github.com/ocx-sh/ocx/issues/565) closed, maintainer: simpler matching (see 2).
- [#550](https://github.com/ocx-sh/ocx/issues/550) closed, [#551](https://github.com/ocx-sh/ocx/issues/551) closed (cached "no global descriptor" never expires), [#563](https://github.com/ocx-sh/ocx/issues/563), [#564](https://github.com/ocx-sh/ocx/issues/564) (unpinned companion fails live), [#560](https://github.com/ocx-sh/ocx/issues/560) (package test composes companions), [#620](https://github.com/ocx-sh/ocx/issues/620) (sync only named packages), [#306](https://github.com/ocx-sh/ocx/issues/306), [#286](https://github.com/ocx-sh/ocx/issues/286) (testing patches, maintainer, field use against an internal registry), [#188](https://github.com/ocx-sh/ocx/issues/188): all maintainer, all closed.
- [#745](https://github.com/ocx-sh/ocx/issues/745) closed, maintainer: config update does not auto-load new patches; sync prints duplicate installs; shell hook does not reload.
- Managed config: [#187](https://github.com/ocx-sh/ocx/issues/187), [#478](https://github.com/ocx-sh/ocx/issues/478) (managed config vanished after upgrade to 0.6.2, needed `config update`), [#562](https://github.com/ocx-sh/ocx/issues/562), [#293](https://github.com/ocx-sh/ocx/issues/293): maintainer, closed. [#214](https://github.com/ocx-sh/ocx/issues/214) closed, **external**: a managed-tier option to log a package digest on every invocation, to show outputs came from an approved version.
- [#164](https://github.com/ocx-sh/ocx/issues/164) closed: "Metadata-only patching for published versions" is a mirror/republish topic, unrelated to the site patch system. [#455](https://github.com/ocx-sh/ocx/issues/455), [#333](https://github.com/ocx-sh/ocx/issues/333), [#781](https://github.com/ocx-sh/ocx/issues/781) open, config-adjacent, not patch design.

External-user signals total: [#480](https://github.com/ocx-sh/ocx/issues/480) and [#214](https://github.com/ocx-sh/ocx/issues/214). No issue by an external user about matching, tags, versions or fleet variation was found.

## 6. Recorded weaknesses, deferrals, revisit conditions

- `.claude/artifacts/adr_infrastructure_patches.md:165` "No per-entry-point patch config is introduced ... If future need arises, it is additive."
- `adr_infrastructure_patches.md:156` metadata-only paths (`inspect --closure`, lazy prepare) do not model companions.
- `adr_managed_config_tier.md:297` "unsigned-but-digest-verified v1 = deliberate deferral to `[trust.policy]` #98 / auto-verify #99 (both `[patches]` + `[managed]` become consumers when those land)"; "No downgrade monotonicity ... documented known limitation". [#98](https://github.com/ocx-sh/ocx/issues/98) and [#99](https://github.com/ocx-sh/ocx/issues/99) are now closed; recon found no signature check of descriptors or payload, so the "when those land" condition is met on paper and the consumer wiring is absent from the code read.
- `adr_managed_config_tier.md:441` system-scope lock for the CA pair "is a candidate follow-up if a fleet asks for it".
- `adr_managed_config_tier.md:63`-region (v2 amendment): trust-boundary note, identity gate "is not a defense against an attacker who already has local write access".
- `website/src/content/docs/guides/manage-config-centrally.mdx:115` and `:130`: a synced config accepts any digest including rollback; a key whose meaning changes "is a silent misconfiguration ... Nothing in the file format can prevent this" (`:130`).
- `design_launcher_patch_identity.md:111`, `:164` lazy-mode shim second hop; status still "proposed" (`:3`).
- `plan_patch_lock_advisory_tag.md:221`, `:225`: shim matching uses the first-baked tag across the whole home; launcher re-entry identity (AF1) "only catch-all rules re-derive" for a launcher run by absolute path.
- `plan_patch_refresh_745.md:102-111` out of scope: platform in download-bar label; `ocx direnv` reload ("`.envrc` is a static `watch_file ocx.toml ocx.lock` ... already misses the managed snapshot and every config tier"); frozen snapshot file as watch member; Elvish and nushell.
- `adr_patch_env_resolution_uniformity.md:168` F1 digest over-suppression (since replaced by name-based opt-out; text not amended).
- `.agents/discussions/patch-system-v2.md` Threads: silent-skip policy, shape of fleet nuance, who owns "do not overwrite", compatibility route, annotation coverage.
- Retro: `.agents/retro/reports/*` and `ledger/*` hold no patch or managed-config friction entry (grep). `.agents/retro/inbox/` does not exist.

## 7. Deprecations, ledger, retired

- `crates/ocx_schema/contract/ledger.toml`: no entry concerns patches. Managed-adjacent entries only: `OCX_CONFIG` becomes a path list (G14, `:276-281`) and `policy.config_path` becomes `policy.config_paths` (B02, `:268-273`), both from f905733b. The `no_patches` JSON key rename (52d029df, 2026-09-04) predates the ledger (machine-interface contract commit [6daf9a16](https://github.com/ocx-sh/ocx/commit/6daf9a16), 2026-10-07).
- `crates/ocx_cli/src/command/deprecated.rs`: one managed-config row, `CONFIG_PUSH_C` (`ocx config push -c` becomes `--cascade`, `:96`, deprecated 0.6, removal 0.7 per AGENTS.md). No patch row.
- `crates/ocx_env/src/retired.rs` `RETIRED`: `OCX_NO_COMPLETIONS`, `OCX_LOG`, `OCX_GLOBAL`; no patch or managed variable. `OCX_LAUNCH_IDENTITIES` was never listed as retired.
- Gap note: no deprecation window was opened for any patch or managed-config wire change; all were hard breaks.

## negative:

- Recon says "Config-as-package managed tier: types present from v0.5.0"; `git tag --contains 2ed7b5d2` gives v0.4.2 (2026-07-06). Recon says `research_ocx-patches-dist-shim.md` "not found"; it exists at `.agents/research/research_ocx-patches-dist-shim.md` (not read: outside the question set).
- Recon cites a `resolve.rs` comment "no signature check"; `grep -rn 'no signature check' crates` finds nothing in the current tree.
- `adr_infrastructure_patches.md` Status stays "Proposed" and `design_launcher_patch_identity.md` "proposed" though both are implemented; ADR line 276 untagged-reference rule is superseded by the 2026-09-30 amendment (kept in text, marked "superseded").
- ADR metadata says the first draft was 2026-03-22 on `feature/patches`; git has it from 2026-03-28.
- No record weighs version ranges, annotations, labels or regex for patch matching. "The alternatives considered" for those do not exist in the repo; the owner's ideas first appear in `.agents/discussions/patch-system-v2.md`.
- Issue bodies for #444 and #483 carry no stated use case; summaries above are the whole record.
- GitHub MCP server failed to connect; all issue data came from `gh api`. PR #172 and #185 "closed" status read from `gh pr list`; their merge route not traced.
- `git log -S` for `MANAGED_CONFIG_ARTIFACT_TYPE` and `vnd.sh.ocx.config` finds only the design-era strings in artifacts; the v1 custom-type code never entered git history of `crates/`.

## leads:

- `git show 0ccde04e:.claude/artifacts/adr_infrastructure_patches.md` lines 230-270: the original per-tag descriptor shape, the only record of "version-matched" rules.
- `.claude/artifacts/research_oci_config_artifact.md`: the abandoned custom-media-type design plus its Quay/Helm allow-list trap analysis, relevant to #480.
- `.claude/artifacts/adr_trust_policy.md:39-63`: how `[trust]` is treated when it arrives through the untrusted managed payload; bears on "machine owns do-not-overwrite".
- Issue [#666](https://github.com/ocx-sh/ocx/issues/666) and PR [#677](https://github.com/ocx-sh/ocx/pull/677): GC rooting of companions, parent of #674.
- `test/tests/test_patches.py` fixtures `--allow ...:144/:1140/:1168` (48f6b3d6 body): the acceptance tests that encode current semantics, the first to change under a redesign.
- v0.5.0..v0.5.6 binaries: confirm what they do with a V2 snapshot or a payload key they do not know (not tested; no record).
