# ADR: Patch and managed-config system, second generation (`config.v2`, `patch.v2`)

## Metadata

**Status:** Accepted 2026-12-04 under goal-loop authority (`.agents/goals/patch-system-v2.md`), after the architecture review of Appendix A; plan-time corrections in Appendix A, last table
**Date:** 2026-12-04
**Deciders:** the owner (decisions recorded in `.agents/discussions/patch-system-v2.md`), architect worker of `/hex-architect` (xhigh), architecture review before planning (2026-12-04, Appendix A)
**Beads Issue:** N/A
**Related PRD:** N/A (discussion record `.agents/discussions/patch-system-v2.md`, ratified 2026-12-04)
**Classification:** one-way door, **high**. Blast radius: **external contract** — two new OCI artifact types (`config.v2`, `patch.v2`) with their media types, the config document, the rule document, the host chain state, patch snapshot format version 3, default annotations on the platform manifest, and new `ocx config` / `ocx patch` / `ocx package push` CLI surface.
**Tech Strategy Alignment:**
- [x] Decision follows Golden Path in `.claude/rules/product-tech-strategy.md` (Rust 2024, Tokio, no new runtime dependency; the pinned `starlark` 0.14.2 is reused)
- [x] No deviation
**Domain Tags:** security, data, integration, api
**Supersedes / amends:** see [§ 3 Records superseded or amended](#3-records-superseded-or-amended)
**Superseded By:** N/A

## Contents

1. Context · 2. Decision summary · 3. Records superseded or amended · 4. Decision drivers · 5. Industry context and research · 6. Considered options and trade-off matrices · 7. Decision outcome (7.1–7.14) · 8. System design (C4, data flow) · 9. Component contracts · 10. Crate placement and new edges · 11. 0.6.x compatibility · 12. Security · 13. Non-functional requirements · 14. Migration, rollout and rollback · 15. Test strategy · 16. Documentation · 17. Interface-contract obligations · 18. Parallel execution · 19. Traceability and decision ledger · 20. Resolved questions and plan-time checks · 21. Consequences · 22. Open questions · 23. Links · Appendix A. Review record · Changelog

**Evidence labels.** `[E]` marks a claim checked by running the released 0.6.8 binary (and, for registries, zot 2.1.21 and 2.1.23 and `registry:2` 2.8.3) during the architecture review; `[S]` marks a claim checked by reading the source at the named tag or at `HEAD`. A claim with neither label is a design value, and where it must be confirmed before it is relied on it is listed in § 20.2 as a plan-time check with both outcomes decided.

**Terminology used in this record.** A *matcher* is one entry of a rule's `when` or `unless` list (a field, a kind and values, or a script); the prose below also calls it a *condition*, and code and user docs use only "matcher". A *config layer* is one `config.v2` document in a host's resolved chain; the bare word "layer" means an OCI layer.

---

## 1. Context

The managed-config tier and the patch system shipped in 0.4 and are in use on released 0.6.x. Their design does not fit enterprise use:

- A patch rule matches a glob over `registry/repository[:tag][@digest]`. Tags are advisory, digests cannot be maintained by hand, and a package installed by digest has no tag.
- Patches differ mostly by the version of the package they patch, and that version exists only in a tag.
- Each environment's managed config is a full copy; nuances per environment or per machine multiply the copies.
- Some machines carry settings a patch must not overwrite. The owner placed this in patch content, not in layering: the env `default` operator of https://github.com/ocx-sh/ocx/issues/690, which is its own change and not part of this record (§ 19.3).
- The OCI shapes are ad hoc: the managed config is a package holding one `config.toml`, and the patch descriptor is a one-layer JSON artifact at a reserved tag.

Released 0.6.0 to 0.6.8 must keep working against today's managed config package and today's patch descriptors, and a new binary that meets only those formats must behave as today.

The owner chose the outcome shape: a new managed-config artifact type `config.v2` that layers (`extends`), a new rule-set artifact type `patch.v2` with declarative and Starlark matchers over the resolved platform manifest's annotations, a successor pointer on the old line, an explicit `ocx config upgrade`, optional signature verification, and default annotations at `ocx package push`.

## 2. Decision summary

| # | Decision | Section |
|---|---|---|
| D1 | Two new image-manifest artifact types. `config.v2`: `artifactType` `application/vnd.sh.ocx.config.v2`, config blob `application/vnd.sh.ocx.config.v2+toml`. `patch.v2`: `application/vnd.sh.ocx.patch.v2`, config blob `application/vnd.sh.ocx.patch.v2+toml`. Writers emit **zero layers** (`"layers": []`, the key always present); readers accept zero layers or exactly one empty-descriptor layer. No image index. | 7.1 |
| D2 | Both types are versioned, pushed with rolling tags through the existing pure `cascade()` algebra, and written by a tag writer that never builds an image index. A manifest pushed under a version tag carries `org.opencontainers.image.version`, as a package does. | 7.1, 7.10 |
| D3 | The config document is today's `Config` TOML plus three frozen header keys (`requires`, `extends`, `[[successor]]`) and two new keys (`[facts]`, `patches.sources`). Today's keys keep their names. `patches.sources` appends across layers and tiers, one entry per repository, the nearer reference winning; facts set by the system tier are locked. | 7.2 |
| D4 | `extends` resolves on the machine: each source loads once, bases before extenders, first-seen position. A version mismatch between two paths is refused; an ancestor that names the repository in its own `extends` pins it for its whole subtree, the outermost pin winning. A repository on the current path, the document's own included, is a cycle. Pure function, table-tested. | 7.7 |
| D5 | The old package line names its successor with `[[successor]]` (a `config.v2` reference). A new binary offers it at `ocx config update`; `ocx config upgrade` moves the host by recording the move in host state; the seed is never rewritten. `requires = { ocx = "<range>" }` anywhere in the successor's chain gates the offer and every load. | 7.8 |
| D6 | A rule set is one rule document in the config blob. Rules hold `when` matchers (all must hold) and `unless` matchers (any removes the package). Matcher kinds: `literal`, `glob`, `version`, `present`, `always`, `script`. Fields: `package:identifier`, `package:digest`, `annotation:<key>`, `fact:<name>`. | 7.3, 7.4 |
| D7 | A matcher answers yes or no with a reason. A missing value on a readable subject, or an unparseable value, is an ordinary no. A matcher the binary cannot evaluate, or a subject it cannot read whole, is a no carrying a *cannot-evaluate* mark; only `mode = "strict"` turns that into an error, each mark mapped to one slug. | 7.4 |
| D8 | The version matcher compares on the components the bound states, in its own order (prerelease before release, bare release before its builds, natural order for prerelease and build text). The `requires` gate uses the same comparison. Raw `Version::Ord` is never used for either. | 7.5 |
| D9 | The Starlark matcher ships: inline `script_source`, entry point `match(ctx)`, pure globals only, a deterministic tick budget plus heap and call-stack caps per call, builtins that call the same Rust functions as the declarative kinds. Commands that recover a host never compose patches. | 7.6 |
| D10 | `ocx package push` writes `org.opencontainers.image.version` on the platform manifest by default, from the primary tag, variant stripped; `--no-default-annotations` opts out; `--annotation` now reaches the platform manifest too. The default lives in `ocx_package::Publisher`. | 7.10 |
| D11 | Signatures on documents are referrers on the document manifest digest. Verification is a gate on what enters a host's accepted state: it runs at refresh, sync, discovery, the successor offer and import, from a host-local-only verification view, and its result is recorded with the accepted state (`verified_by`). A load or a compose never verifies and evaluates no policy: it reads the recorded result, and where signatures are `required` it does not use a layer or rule set that has none. Every other policy change takes effect at the next refresh or sync, as an operator policy does for installed packages. Host-local policy governs every document; a document may add policy for the names it references, which counts as coverage only when that document is an anchor or is **verified** (one definition, § 7.11.3). A document never vouches for itself. A non-root document that is not verified cannot add package trust policy or lower a verification setting. On a moved host the seed document's policy keeps applying to the root at every refresh. | 7.11 |
| D12 | Config documents live in `$OCX_HOME/state/config-chain/` (outside `blobs/`) as immutable files named by digest; one pointer file, replaced atomically, says which chain is live. Rule documents live in the blob store, rooted for `ocx clean` by rule-set pins and the active snapshot; a pin is one file with its own atomic write. One lock serialises refreshes, and nothing else needs one. | 7.9, 7.12 |
| D13 | `OCX_PATCH_SNAPSHOT` format version 3 pins rule sets as an ordered list of source and digest; a new binary writes version 2 whenever no rule set is pinned. `ocx export` carries pinned rule sets with their signature referrers; `ocx import` admits them under the receiving host's policy. | 7.12 |
| D14 | One patch world per invocation. An active snapshot decides by its version. Otherwise the nearest tier that names a patch source decides, as for any other key: a rule source or a `config.v2` chain selects rule sets, a version 1 registry or `OCX_PATCHES` selects descriptors, exactly as today; a locked system tier decides alone. `OCX_PATCHES` stays a v1-only variable. | 7.13 |
| D15 | New CLI: `ocx config upgrade`, `ocx config why`, `ocx patch push`; new flags on `config push`, `config test`, `patch test`, `package push`. | 7.14 |
| D16 | The version spec and the matcher vocabulary live in the internal crate `ocx_script` beside the Starlark matcher, not in the ecosystem crate `ocx_package`. | 10 |

## 3. Records superseded or amended

| Record | Statement | Effect of this ADR |
|---|---|---|
| `adr_managed_config_tier.md`, v2 amendment (2026-07-05) | Managed config is an ordinary OCX package (config-as-package). | **Amended.** The package shape stays as the *legacy line* that 0.6.x reads and that `ocx config push --legacy` still writes. The second-generation managed config is the `config.v2` artifact (D1). A new binary reads both. |
| `adr_managed_config_tier.md`, Decision D (snapshot storage) | "managed config = singleton, wholesale-replaced"; CAS blobs + GC roots rejected. | **Superseded for the `config.v2` path.** A host holds a chain of documents. They are kept by digest in `state/config-chain/documents/`, not in the CAS (D12, reason in § 6.5), and the chain is replaced wholesale by one pointer write. The legacy snapshot (`state/managed-config/`) keeps its two-file shape. |
| `adr_managed_config_tier.md`, § Security posture | Unsigned-but-digest-verified v1 is a deliberate deferral to `[trust.policy]` (#98) and auto-verify (#99); no downgrade monotonicity. | **Superseded for `config.v2` and `patch.v2`** on signatures: verification is supported and tested, not required by default (D11). **Unchanged** on monotonicity: a rolling tag that moves to a lower version is followed, with a warning (§ 12.3). The legacy line stays unsigned. |
| `adr_managed_config_tier.md`, Decision C6 / persistence strip text | "a remote payload can never redirect the tier that fetched it" | **Amended.** A payload may *offer* a successor and may *name* bases and rule sources. It never redirects a host without an explicit `ocx config upgrade`, and `extends` resolution is defined by D4. The `[managed]` strip stays. |
| `adr_infrastructure_patches.md`, § Patch descriptor | `PatchDescriptor { version, rules: [{ match, packages, required }] }`, JSON, one layer, empty config. | **Amended.** The descriptor stays unchanged as the 0.6.x-compatible format and is read only in the v1 patch world (D14). The second-generation rule document replaces it for v2 (D6). |
| `adr_infrastructure_patches.md`, § One match semantic | One flat glob over the identifier's forms. | **Superseded for v2.** `glob` is one of five condition kinds, applied to `registry/repository` only, never a tag or digest (D6). The glob dialect is kept verbatim and moves to `ocx_util`. |
| `adr_infrastructure_patches.md`, § Patch scope (reserved `__ocx.patch` location) | Global and package-specific descriptors live at `__ocx.patch` by convention. | **Superseded for v2.** No reserved location: a config layer or a local tier names its rule sources explicitly (D3, D14). `ocx patch push` refuses any `__ocx.*` tag. |
| `adr_infrastructure_patches.md`, § Fail posture `required` | Per-rule `required: bool`, default `true`; within a descriptor first wins, across descriptors last wins. | **Superseded for v2** by `mode = "strict" \| "required" \| "optional"`, default `required`. Across rules naming one companion the strictest mode wins (§ 7.4.6). v1 keeps its rule. |
| `https://github.com/ocx-sh/ocx/issues/224` | "Every annotation is optional and stays optional." | **Superseded** for `org.opencontainers.image.version`, which `ocx package push` now writes by default (opt-out exists). The issue's second statement, that OCX never derives an annotation from the ambient environment inside the client, **still holds**: the value comes from the pushed tag. |
| `adr_patch_env_resolution_uniformity.md`, `design_launcher_patch_identity.md` | Patch env resolution is uniform across `ocx env`, `exec`, launchers; launcher identities carry aliases. | **Unchanged, extended.** v2 matching runs at the same seam (`build_site_patch_set`) on every composition path, once per identity. |
| `adr_oci_referrers_signing_v1.md` | Signatures are referrers on a manifest digest. | **Unchanged, reused** for documents (D11). |
| `adr_crate_split_workspace.md` | `ocx_script` is its own crate so the Starlark family reaches exactly one crate, which nothing else depends on. | **Amended.** `ocx_script` also hosts the matcher vocabulary and the Starlark matcher, gains the edge `ocx_script → ocx_package` and becomes a dependency of `ocx_package_manager` (§ 10). The firewall (Starlark imports only under `ocx_script/src/`) is unchanged. |
| `AGENTS.md` § Stability tiers ("no migration prose in user docs") | Breaks are announced in the changelog only. | **Amended by owner exception** for this change only: the guide `guides/move-to-config-v2.mdx` exists. The `AGENTS.md` line gains the exception in the same change series (WP14a). |

## 4. Decision drivers

| ID | Driver |
|---|---|
| C1 | 0.6.0–0.6.8 keep working on today's formats and on a shared `$OCX_HOME` for the state this record adds; a new binary with only old config behaves as today. Package launchers a new binary installs are governed by `adr_unified_launcher.md`, not by this record (§ 11.2). |
| C2 | A binary that cannot use a successor must not see it, and must not apply part of a chain it cannot read. |
| C3 | Match on stable facts: the resolved platform manifest, the identifier's registry and repository, and host facts. Never a tag or an index. |
| C4 | Deterministic, offline composition on every command, launcher path included; network only on explicit refresh. |
| C5 | No sub-language grows inside the config; the declarative set is closed and flat; Starlark is the escape hatch. |
| C6 | Explicit over convention; own OCI types in moderation; GitLab's allowlist incompatibility is accepted. |
| C7 | Security: fetched content is bounded; delegated signature policy only adds requirements unless its delegator is an anchor or verified (§ 7.11.3); a document never vouches for itself. Every chain document carries the seed's power over the keys it sets, except trust-class keys, which an unverified non-root document cannot widen (§ 7.2.3). **[Superseded 2026-12-10: see the closing amendment.]** |
| C8 | Testability: chain resolution and matching are pure functions with table-driven unit tests. |
| C9 | Parallel delivery: contract seams let file-disjoint work packages proceed at once. |
| C10 | House rules: state the binary generates on disk is staged complete and published by one atomic step, with no design that relies on a mix of old and new files; no dated or forced behaviour; a frozen state need not stay backward compatible; no mechanism without a requirement behind it. |

## 5. Industry context and research

| Research artifact | Finding used here |
|---|---|
| [`research_patch_system_v2_oci_artifacts.md`](./research_patch_system_v2_oci_artifacts.md) | Image spec: `layers` "SHOULD have at least one entry"; distribution spec: blob list "MAY be empty"; empty descriptor `application/vnd.oci.empty.v1+json` is the portable filler. Custom config media type is the most registry-hostile element; readers check `artifactType`, fall back to `config.mediaType`. |
| [`research_patch_system_v2_layering_versions.md`](./research_patch_system_v2_layering_versions.md) | No ecosystem lets a non-root node override a transitive version; a top-down pin environment from strict ancestors is a pure terminating formulation. `17` including prereleases is an outlier; test the `<17` boundary. Version gates are a frozen key read before the full parse, hard error. Spack `config blame` is the model for the why view. |
| [`research_patch_system_v2_starlark_matcher.md`](./research_patch_system_v2_starlark_matcher.md) | starlark-rust 0.14.2 has `set_max_tick_count` (deterministic), `set_max_heap_size`, `set_max_callstack_size`; ticks and heap are checked every 1000 ticks and at the end of a call, and a single builtin allocation is not bounded `[S]` (`starlark-0.14.2/src/eval/runtime/evaluator.rs`). Exhaustion maps to a no with a cannot-evaluate mark. |
| [`research_patch_system_v2_security.md`](./research_patch_system_v2_security.md) | TUF threat classes; caps on size, documents and fan-out; delegation is attenuated (names referenced, tighten only, AND); the seed is trust on first use; annotation text never flows into names, env values or unescaped reasons. Its per-source high-water mark and `expires` key are not adopted (§ 12.3). |
| [`research_patch_system_v2_prior_art.md`](./research_patch_system_v2_prior_art.md) | Kubernetes `failurePolicy`: a clean false is always enforced, an evaluation error obeys an explicit policy. Label selectors: no OR across keys. Renovate: AND inside a rule. |
| [`research_patch_system_v2_competitive.md`](./research_patch_system_v2_competitive.md) | No surveyed tool has a central layer a local administrator cannot override; mise resolves OCI includes at run time. |
| [`research_patch_system_v2_community.md`](./research_patch_system_v2_community.md) | Base changes collide silently with overlays at scale; deep hierarchies fail; a why view is the defence. |
| [`research_patch_system_v2_repo_archaeology.md`](./research_patch_system_v2_repo_archaeology.md) | Matching meaning already changed inside 0.6 (PR 566, v0.6.4); the snapshot format moved V1→V2 as a break; managed config moved from a custom artifact to a package while unreleased. |
| [`research_patch_system_v2_codebase_recon.md`](./research_patch_system_v2_codebase_recon.md) | Current managed-config and patch implementation, unknown-input handling, env operators. |

**Key insight:** the pieces that must never change meaning (header keys, matcher semantics, document media types) are read first and frozen; everything else grows additively under a declared generation (`api`, `requires`), and a binary that cannot read a generation degrades to a visible no, never to a wider match.

## 6. Considered options and trade-off matrices

Weights: 1 (minor) to 5 (critical). Scores: 1 (poor) to 5 (good). Reversibility: R = reversible inside the binary, P = partly (state or docs change), O = one-way (wire format).

### 6.1 Chain resolution and the override of a parent's version

| Criterion | W | A. Top-down pin environment, refuse unresolved conflicts (chosen) | B. Maximal version selection (highest digest wins) | C. Each `extends` entry applied as its full effective config (no "once") | D. Flatten at `ocx config push` |
|---|---|---|---|---|---|
| Matches owner decisions ("once", refuse mismatch, common-parent override) | 5 | 5 | 1 (never refuses) | 1 (breaks "once") | 2 (layers lost on host) |
| Deterministic, order-independent | 4 | 5 | 4 (needs total order on digests: none exists) | 3 | 5 |
| Pure, unit-testable | 4 | 5 | 4 | 4 | 3 |
| Base change reaches units without their push | 3 | 5 | 5 | 5 | 1 |
| Explainability (`config why`) | 3 | 5 (pins and dedups are by-products) | 2 | 2 | 1 |
| **Weighted** | | **95** | 58 | 54 | 48 |
| Reversibility | | P (meaning of `extends` becomes contract) | P | P | P |
| Risk | | Error text must name both paths and the fix site | Silent upgrade of a unit's base | Shared base re-applied over siblings | 0.6.x-style staleness everywhere |

Options C and D are excluded by owner decisions ("once"; layers resolved on the machine). They are scored only to show the margin does not depend on them; the real comparison is A against B.

### 6.2 Where verification runs and how trust attenuates

| Criterion | W | A. Verify at the boundary (refresh, sync, discovery, offer, import) from a host-local view and record the result with the accepted state; delegation from documents to names they reference, coverage only from an anchor or a verified delegator; at use only the recorded result is read (chosen) | B. Verify at every load, offline, against signature bundles stored beside the documents | C. As A, plus a verdict record per (document, effective policy digest) that every load and compose checks, repaired offline from stored evidence before the command runs | D. Only host-local policy; documents may not declare document policy | E. A verified document's policy replaces host policy for its subtree |
|---|---|---|---|---|---|---|
| Owner: trust policy lives in the managed config | 5 | 5 | 5 | 5 | 1 | 5 |
| Never widens trust | 5 | 5 | 5 | 5 | 5 | 1 |
| Offline loads, launcher latency | 4 | 5 | 2 (signature and log-proof checks per document on every command) | 4 | 5 | 5 |
| Seed rule (no self-vouching) | 4 | 5 | 5 | 5 | 5 | 3 |
| A policy edit takes effect without a refresh | 2 | 3 (`signatures = "required"` at once, other edits at the next refresh) | 5 | 5 | 3 | 3 |
| Simplicity; no host state tied to one binary's encoding of policy | 4 | 5 | 3 | 1 | 5 | 3 |
| **Weighted** | | **116** | 100 | 100 | 96 | 80 |
| Reversibility | | O for delegation semantics (published documents carry policy), R for verifier internals | O / R as A | O / P (verdict and evidence files read by later binaries) | R | O |
| Risk | | A policy edit other than `signatures = "required"` does not re-judge what the host already accepted until the next refresh or sync (§ 7.11.5) | Latency and trust-root availability on every command | Two binaries on one home, or one upgrade that changes the policy encoding, compute different digests and fail every command until a refresh; every command's start-up path gains a repair step | Owner requirement unmet | Delegated widening |

Option C was the previous revision of this record. It is rejected for three reasons. It protects against no party that option A does not: the only actor who can change host-local policy is the host's own admin, who can also run a refresh. It couples host state to the exact bytes one binary hashes as "the policy", which a later release cannot keep stable. And it adds a verdict store, an evidence store, a repair step before every command and a third managed-tier state, none of which a requirement asks for (owner: signing is supported and tested, not required, "I don't want to widen the topic too much"). Packages already behave as option A: the verification hook runs in the pull, before download, and records a marker; when a package is used, the only check is whether that marker exists for a package whose index declares publishers, and an operator policy added later does not re-judge installed content `[S]` (`crates/ocx_package_manager/src/tasks/pull.rs` `setup_impl`, `tasks/auto_verify.rs` `origin_gate_open`).

The real gap between A and D is one owner requirement (policy in the managed config); A costs a second policy source and the delegation rules of § 12.2.

### 6.3 How `mode` maps a rule that cannot be evaluated

| Criterion | W | A. Only `strict` fails; `required` warns and skips; `optional` skips quietly (chosen) | B. `strict` and `required` fail | C. Always a visible skip, `mode` affects only companion availability | D. Separate `on_unknown` key |
|---|---|---|---|---|---|
| Publishing a newer matcher kind does not break older binaries by default | 5 | 5 | 1 (default `required` fails every older binary) | 5 | 4 |
| An author can demand fail-closed for security rules | 5 | 5 | 5 | 1 | 5 |
| Owner decision ("`mode` decides whether that is an error") | 5 | 5 | 5 | 1 | 2 (a second key) |
| No sub-language / one setting | 3 | 5 | 5 | 5 | 2 |
| **Weighted** | | **90** | 70 | 50 | 61 |
| Reversibility | | O (meaning of `mode` values is frozen per `api`) | O | O | O |

### 6.4 OCI layer shape of the documents

| Criterion | W | A. Zero layers written; reader accepts zero or one empty descriptor (chosen) | B. One empty-descriptor layer written | C. Empty config, TOML as one layer |
|---|---|---|---|---|
| Owner decision "no layers" | 5 | 5 | 2 | 1 |
| Spec portability ("SHOULD have at least one") | 3 | 3 | 5 | 5 |
| Accepted by zot 2.1.21 and 2.1.23 and `registry:2` 2.8.3 `[E]` | 3 | 5 (with `"layers": []`; zot answers 400 `MANIFEST_INVALID` when the key is omitted) | 5 | 5 |
| Allowlist and hosted registries (Quay, GitLab, Docker Hub, Harbor, Artifactory, ECR, ACR, GHCR), not checked | 3 | 2 | 3 | 3 |
| Reversible without a reader change | 4 | 5 (switch writer to B) | 5 (switch writer to A) | 1 |
| **Weighted** | | **75** | 69 | 48 |
| Reversibility | | P: a writer switch gives documents published after it new digests (re-sign those); published documents, their pins and signatures are untouched | P | O |

### 6.5 Host storage of fetched documents

| Criterion | W | A. Config documents in `state/config-chain/`, rule documents in the blob store (chosen) | B. Everything in the blob store (owner lean) | C. Everything in state directories |
|---|---|---|---|---|
| Survives a 0.6.x `ocx clean` on a shared home (0.6.8 deletes an unreferenced blob and leaves `state/config-chain/`, `state/patch-rule-sets/` and `locks/` untouched `[E]`) | 5 | 4 (config immune; rule sets refetchable) | 2 (the whole managed tier vanishes: 78 on a `required` host, silently no fleet settings on any other) | 5 |
| Frozen snapshots, export/import use the CAS (owner requirement) | 5 | 5 | 5 | 2 |
| Loader reads without an `ocx_config → ocx_store` edge (crate map forbids it) | 4 | 5 | 3 (path math via `ocx_oci::blob_lookup` only) | 5 |
| One GC model | 2 | 3 | 5 | 2 |
| **Weighted** | | **71** | 57 | 59 |
| Reversibility | | P (state layout read by later binaries) | P | P |

Rule sets stay in the blob store although a 0.6.x `ocx clean` can delete them (R1): a missing rule set breaks composition only, and an online composing command, `ocx patch sync` and `ocx import` restore it by its pinned digest; a missing config document takes the whole managed tier with it, so a `required` host fails every gated command (78) and any other host silently runs without the fleet's settings until someone runs `ocx config update`. The companions a 0.6.x clean deletes (R1) would be lost under any storage option.

### 6.6 How a host moves to a successor

| Criterion | W | A. Record the move in host state bound to the seed; never rewrite the seed (chosen) | B. Rewrite the seed fence to the successor | C. Automatic follow at update |
|---|---|---|---|---|
| Owner: explicit move, no forced move | 5 | 5 | 5 | 1 |
| Rollback to 0.6.x needs no reseed | 4 | 5 | 1 | 1 |
| Works with a system-locked or env seed (`OCX_MANAGED_CONFIG`) | 4 | 5 | 2 | 5 |
| A 0.6.x binary on the same home keeps working | 4 | 5 | 1 | 1 |
| **Weighted** | | **85** | 41 | 33 |
| Reversibility | | P (move record in host state) | O (seed files rewritten on hosts) | P |

Option C is excluded by owner decision (no forced move); it is scored only for completeness.

### 6.7 Version matcher comparison

| Criterion | W | A. Compare on the components the bound states, matcher-owned order (chosen) | B. Raw `Version::Ord` | C. Pad bounds with `.0`, semver ordering | D. Line as an interval, bounds padded with a minimum prerelease (`>=17` = `>=17.0.0-0`) |
|---|---|---|---|---|---|
| Owner: a line covers prereleases | 5 | 5 | 1 (`17.0.9-rc1 < 17` fails `>=17`) | 2 (`<17` matches `17.0.0-rc1`) | 5 |
| Line and range agree (`>=17` ≡ "line 17 or later") | 4 | 5 | 1 | 2 | 5 |
| Natural prerelease order (`rc2 < rc10`) | 3 | 5 | 1 | 2 | 5 |
| Independent of cascade's rolling-parent order | 3 | 5 | 1 | 5 | 5 |
| Closed over OCX's grammar | 3 | 5 | 5 | 4 | 1 (OCX prereleases are `[0-9a-zA-Z]+` with no defined minimum; builds attach to prereleases, so `-0` padding has no grammar meaning) |
| **Weighted** | | **90** | 30 | 51 | 78 |
| Reversibility | | O (meaning frozen per `api`) | O | O | O |

### 6.8 Starlark placement

| Criterion | W | A. Edge `ocx_package_manager → ocx_script`; matcher vocabulary, version spec and Starlark evaluator in `ocx_script` (chosen) | B. Trait in `ocx_package_manager`, implemented in `ocx_script`, injected from `ocx_cli` | C. Evaluator in `ocx_package_manager` | D. As A, but vocabulary and version spec in the ecosystem crate `ocx_package` |
|---|---|---|---|---|---|
| Firewall test (`no_starlark_import_outside_firewall`) | 5 | 5 | 5 | 1 | 5 |
| GC and sync paths (no `ocx_cli` in the call chain) | 4 | 5 | 2 (needs injection everywhere) | 5 | 5 |
| Fewest moving parts | 3 | 5 | 2 | 5 | 5 |
| No growth of an ecosystem crate's lockstep surface | 3 | 5 | 5 | 5 | 1 |
| **Weighted** | | **75** | 54 | 55 | 63 |
| Reversibility | | R (internal crates) | R | R | P (mirror links the API) |

### 6.9 Compact matrices for the remaining frozen choices

Weights as above; each row's winner is chosen. Reversibility is O for the first four rows (published documents and a released command carry the meaning) and R for the last two (host behaviour only: no document and no state file changes when the choice is revisited).

| Axis | Options (weighted on owner fit 5, safety 4, simplicity 3) | Chosen and reason |
|---|---|---|
| Fact precedence | A. config layers are defaults, host-local tiers win, system-tier facts locked (**50**); B. managed wins like other keys (41: a fact describes the machine, the fleet cannot know it); C. host-local wins with no lock (44: a user tier can switch off an `unless fact:` security rule) | A — the machine is the authority on facts; the system lock mirrors `PatchConfig::system_locked`. |
| `patches.sources` merge | A. append, one entry per repository, nearer reference wins, system-tier repositories locked (**50**); B. arrays replace like other keys (32: a unit drops the organisation's sources); C. append with duplicates kept (34: two digests of one rule set apply) | A — owner "nearer wins" per repository; append keeps organisation sources. |
| Successor shape | A. ordered `[[successor]]` table list (**50**); B. one string (46: no fallback candidate for an older binary); C. list of strings (48: no room for per-entry keys) | A — the list is a gate ladder: newest candidate first, a candidate an older binary passes next; unknown keys inside an entry are ignored, so the entry can grow. |
| `ocx config push` default | A. `config.v2` by default, `--legacy` for the old line (**53**); B. old format by default, `--config-v2` opt-in (42: the new system is not the default case); C. two commands (32: two names for one action) | A — explicit flag, loud failure (81 with a hint) on a legacy line; break recorded in the ledger (§ 17). |
| A rolling tag moved to a lower version | A. follow it and warn (**48**); B. a high-water mark per reference that refuses a lower version, with a reset flag (29: it blocks every host after an admin's own mistake, the reset is a per-host act, and it protects little while signatures are optional); C. an `expires` key in documents (30: owner "logic bomb and yagni") | A — no requirement asks for rollback protection, the legacy line has none, and B can be added later without a wire change (§ 12.3). |
| Which patch world applies | A. the nearest tier that makes a patch statement decides, a locked system tier decides alone (**53**); B. any rule source anywhere selects v2 (38: a user file would switch off the descriptors a managed legacy line serves); C. both worlds apply together (20: owner "everything moves at once"; two matching meanings for one package) | A — the precedence every other key already has, so no rule of its own (§ 7.13). |

## 7. Decision outcome

### 7.1 OCI model

#### 7.1.1 Artifact types

| Artifact | `mediaType` | `artifactType` | `config.mediaType` | Config blob | Layers | Tags |
|---|---|---|---|---|---|---|
| Package (unchanged) | OCI image index → image manifest | `application/vnd.sh.ocx.package.v1` | `application/vnd.sh.ocx.package.v1+json` | metadata JSON | tar archives | versions, cascade |
| Legacy managed config (unchanged) | package as above, platform `any` | as package | as package | metadata | one tar+gzip holding `config.toml` | versions, cascade |
| Legacy patch descriptor (unchanged) | image manifest | `application/vnd.sh.ocx.patch.v1` | `application/vnd.oci.empty.v1+json` (`{}`) | empty | one `application/vnd.sh.ocx.patch.descriptor.v1+json` | `__ocx.patch` only |
| **Config document** | image manifest | `application/vnd.sh.ocx.config.v2` | `application/vnd.sh.ocx.config.v2+toml` | the config document, UTF-8 TOML, ≤ 64 KiB | **none** written (`"layers": []`); reader accepts one empty descriptor | versions, cascade |
| **Rule set** | image manifest | `application/vnd.sh.ocx.patch.v2` | `application/vnd.sh.ocx.patch.v2+toml` | the published rule document, UTF-8 TOML, ≤ 1 MiB | **none** written (`"layers": []`); reader accepts one empty descriptor | versions, cascade; never `__ocx.*` |

Media type reasons: `artifactType` names the product major version (`v2`), so a future meaning change is `v3` and readers refuse it. The `+toml` suffix states the real content; `+json` would mislead suffix-sniffing tools (oci_artifacts research, Recommendation 2). `application/vnd.sh.ocx.config.v1(+toml)` was the unreleased first design and is never reused.

#### 7.1.2 Manifest rules

| Rule | Writer | Reader |
|---|---|---|
| Manifest kind | OCI image manifest, never an index | An index → `document_artifact_unexpected` (65) |
| `artifactType` | always set | Must equal the expected type; if absent, `config.mediaType` must equal the expected document type; otherwise refused (65) |
| Layers | zero, written as `"layers": []`; the key is never omitted (zot answers 400 `MANIFEST_INVALID` to a manifest without it `[E]`) | Zero, or exactly one layer with `mediaType` `application/vnd.oci.empty.v1+json` and `size` 2; its blob is never fetched; anything else refused (65) |
| Config size | ≤ cap (64 KiB config, 1 MiB rule set) | Declared size checked before fetch, streamed fetch capped, digest re-verified |
| Manifest size | — | Read through the capped manifest read the index path has today (`fetch_manifest_raw_bytes_capped`), with a 64 KiB cap; ≤ 64 annotations, else refused (65). The cap is enforced while the body is read (the native transport's capped manifest pull refuses a declared or streamed body past the ceiling) `[S]` |
| Annotations | `org.opencontainers.image.version` = the primary tag's version when the tag is one (the rule of § 7.10.4), nothing otherwise | Ignored except `org.opencontainers.image.version`, which is recorded with the accepted state, shown by `ocx config why` and `ocx patch why`, and compared for the downgrade warning (§ 12.3) |
| `subject` | never set | ignored |
| Digest | — | Computed from the received manifest bytes; `Docker-Content-Digest` is never trusted; verification uses that digest without re-resolving the tag |

**Layer decision.** Writers emit zero layers (owner decision). The empty-descriptor layer is accepted on read, so switching the writer later is not a wire break for readers. A switch gives every document published after it a new digest (re-sign those); documents already published keep their digests, pins and signatures. zot 2.1.21 and 2.1.23 and `registry:2` 2.8.3 accept the zero-layer manifest with the `+toml` config media type, the one-empty-layer manifest and the version annotation, and serve the same bytes back by tag and by digest `[E]`; both stay in the acceptance suite. Hosted registries (GHCR, ECR, ACR, GAR, Harbor, Artifactory, Quay, Docker Hub, GitLab) were not checked: § 20.2 lists the check with both outcomes decided, and untested registries are a residual risk (§ 11.4, R6).

#### 7.1.3 Tags and repositories

- Every push writes its primary tag (the tag of `-i`). As for `ocx package push`, any tag is accepted without `--cascade`, and `--cascade` needs a primary tag that is an OCX version (`version_invalid`, 65, the existing slug `[S]`). A document push checks this before it uploads anything. A tag starting `__ocx.` is always refused (`document_push_tag_invalid`, 64): a `patch.v2` manifest at `__ocx.patch` would fail a 0.6.x install with `UnexpectedArtifactType` (65) under a required patch tier `[S]`.
- `--cascade` writes rolling tags with `ocx_package::cascade::cascade()` over versions listed from the repository; a blocker is any higher version tag in range (no platform dimension).
- The tag writer pushes the same manifest bytes under each tag (`push_manifest_raw`), never through `merge_platform_into_index`. It writes the primary tag first; when a rolling tag write fails (a registry with immutable tags, for example), the push exits with the registry error and the report lists `tags_written[]`. Re-running the push is idempotent.
- **Kind guard.** Before writing, `ocx config push` and `ocx patch push` fetch every tag they will write. If one exists and holds a different artifact kind, the push is refused with `document_push_tag_kind_conflict` (81). `ocx config push --legacy` applies the mirror-image guard. Reason: a `config.v2` manifest on a tag a 0.6.x host follows fails that host's refresh with exit 65 `[E]`. The supported layout is a separate repository per line, write-protected from legacy pipelines by registry permissions (R8: a 0.6.x or unguarded publisher can still wrap a document in an index).

#### 7.1.4 How the artifacts reference each other

```
seed ([managed] source / OCX_MANAGED_CONFIG)
  ├─ legacy package line (0.6.x and unmoved new binaries)
  │     config.toml: flat keys + [[successor]] ──────────┐  (new binaries only)
  └─ config.v2 root (seed itself, or the accepted successor) ◄┘
        requires, extends ─► config.v2 bases ─► … (by reference, resolved to digests on the host)
        patches.sources ─► patch.v2 rule sets (by reference)
                              rule.packages ─► companion packages (package.v1)
        [[successor]] ─► next config.v2 line
signatures: referrer manifests whose subject is each document manifest digest
```

Every reference is a string `registry/repository[:tag][@digest]` written in a document. The host resolves each to a digest at refresh and records it.

### 7.2 Config document (`config.v2`)

#### 7.2.1 Example

```toml
requires = { ocx = ">=0.7.0" }

extends = [
  "registry.corp/ocx/config-v2/org:1",
  "registry.corp/ocx/config-v2/unit-payments:2",
]

[[successor]]
source = "registry.corp/ocx/config-v3/leaf-ber:1"

[facts]
business_unit = "payments"
site = "ber"

[patches]
sources = ["registry.corp/ocx/patches/payments:1"]

[registries."registry.corp"]
signatures = "required"

[[trust.policy]]
scope = "registry.corp/ocx/patches"
signers = [{ kind = "keyless", identity = "patch-ci@corp.example", oidc_issuer = "https://token.corp.example" }]

[mirrors."docker.io"]
# today's keys, unchanged names and meaning
```

#### 7.2.2 Field table

| Key | Type | Read | Meaning | Merge across layers and tiers |
|---|---|---|---|---|
| `requires` | table | **raw pre-pass, frozen** | Gate. `ocx` = a version spec (§ 7.5) the running OCX version must satisfy. Any other key inside `requires` fails the gate ("requirement '<key>' is unknown to this ocx"). | All documents in the chain must pass (AND). |
| `extends` | array of reference strings | **raw pre-pass, frozen** | Bases, in order. One entry per repository: naming one repository twice in one list is `config_document_invalid` (65). Only meaningful in `config.v2` documents; ignored in local `config.toml` and in a legacy payload (debug log at run time, listed by `ocx config test` and `ocx config why`). | Resolution, § 7.7. |
| `[[successor]]` | array of tables `{ source = "<reference>" }`, ≤ 8 entries (`ocx config push` refuses more; a reader uses the first 8 and warns) | **raw pre-pass, frozen** | Ordered successor candidates; each names a `config.v2` document. Read from the host's own root (legacy flat payload or `config.v2` root) only; in a base it is a push-time notice (§ 7.8.5). Unknown keys inside an entry are ignored. | Not merged. |
| `[facts]` | table string → string | typed | Host facts for `fact:<name>` matchers. Name `[a-z][a-z0-9_]{0,63}`, value ≤ 1 KiB, ≤ 256 facts. Invalid entries are dropped with a warning. | Per key; config layers in load order, then **host-local tiers win** (system < user < `$OCX_HOME` < `OCX_CONFIG` < `--config`). A fact the **system** tier sets is locked: no other tier overrides it (the `PatchConfig::system_locked` rule). |
| `patches.sources` | array of reference strings, ≤ 64 after the fold | typed (field on `PatchConfig`) | Rule set sources, in order. Honoured in a `config.v2` document and in every local tier. | **Append** across layers and tiers in fold order, one entry per repository key: a later (nearer) reference for a repository already listed replaces the earlier reference at the earlier position. A repository the system tier names is locked. A source is removed only by not naming it; a rule's effect is excluded with `unless`. |
| every key of today's `Config` | as today | typed | as today | as today (`Config::merge`: scalars nearer-wins, arrays replace, `[[trust.policy]]` appends, consent unions) |

Rules for a `config.v2` document (same guards as today's managed payload, applied to each document of the chain):

- `[managed]` is stripped with today's warning; `[update]` is stripped silently.
- `patches.registry`, `patches.path` and `patches.required` are refused by `ocx config push` in a `config.v2` document and ignored at load (a `config.v2` document names no legacy descriptors, § 7.13).
- Relative `[blobs]` paths are refused; path-form `extra_ca_certs`, `trusted_root` and key-by-path are refused at publish and neutralised at load, as today.
- Settings that today require a digest-pinned source (`trusted_root_json`, `fulcio_url`, `rekor_url`, `rekor_upload = false`, index-signing loosening, consent grants) are honoured only when the document sits on a **pinned path**: the host-local seed is digest-pinned and every edge from the seed to the document (the successor entry, each `extends` entry) names a digest. A digest written by a parent that itself sits behind a movable tag does not count. The edges counted are those that *determined* the digest: for a document whose digest an ancestor's pin overrode (§ 7.7.2), the pinning ancestor's own entry and the path to that ancestor, not the overridden entry. A document reached by several paths is on a pinned path when any determining path is pinned. The loader's existing guards (`guard_managed_sigstore_trust`, `guard_managed_index_signing`, `guard_managed_shell_consent`) take a `pinned: bool` computed this way instead of reading `source.digest()` of the document's own reference, which today is the seed's. **[Superseded 2026-12-10: see the closing amendment.]**
- Unknown keys are ignored (fleet forward-compat, `arch-principles.md`); typo detection is the published JSON schema's job.

A legacy payload (package line) read by a new binary ignores `extends`, `requires`, `[facts]` and `patches.sources`, as 0.6.x does `[S]` `[E]`, with no new output (debug log only). `ocx config push --legacy` refuses them. Reason: requirement 1, a new binary with old config behaves as today. A local `config.toml` (system, user, `$OCX_HOME`, `OCX_CONFIG`, `--config`) ignores the three header keys the same way and honours `[facts]` and `patches.sources`, which are ordinary new keys of the config.

**Fact precedence reason.** A fact describes the machine; the machine is its authority. A config layer may supply a default (`business_unit`), and every host-local tier overrides it. Every other key keeps today's precedence (managed above local files), because those keys are policy.

**Source order reason.** Append, not replace: a unit that adds its own rule source must not drop the organisation's, and an organisation's new source must reach units without their push. One entry per repository with the nearer reference winning applies the owner's "nearer wins" and the `extends` rule that one repository is one source. Overriding an organisation rule's effect stays possible: a later source's companion wins for a constant variable.

#### 7.2.3 Power of a chain document

Every chain document folds at the managed-tier slot, so each one carries the seed's power over the keys it sets: mirrors, registries, CA settings, patch sources, default registry. An author who extends a base delegates that power to whoever can move the base's tag; signing bases and declaring a policy for them (§ 7.11) is how an author narrows that. Two key classes are restricted further:

| Key class | From the root, or from a verified non-root document (§ 7.11.3) | From a non-root document that is not verified |
|---|---|---|
| `[[trust.policy]]` (package verification) | folds into `Config.trust` as today | dropped, one warning per refresh, marked in `ocx config why` |
| Verification settings that can be lowered (`[registries.*] signatures`, `index_signature`) | folds as today | honoured only when the value raises the effective setting, measured against the host-local tiers plus every config layer loaded before it (today's `lower: &Config` argument), so a later unverified sibling cannot undo a verified base's raise |
| Pinned-path settings (list above) | need a pinned path | need a pinned path | **[Superseded 2026-12-10: see the closing amendment.]**
| `[mirrors]`, CA settings, `trusted_hosts`, `insecure` | fold as today and apply to package traffic, companions included | same |

Fetches of config documents and rule sets (manifest, config blob, referrers) and every verification input read only the host-local view (§ 7.9, § 7.11.2), whatever the chain folds. A companion is an ordinary package pull and routes as packages do today; this record does not change package routing.

"Verified" is the one definition of § 7.11.3. A load reads it from the accepted state: `verified_by` on the layer's entry in `current.toml`, written by the refresh that accepted the layer (§ 7.11.5). Reason for the restriction: `resolve_tiered` keeps only the most specific matching scope, so an added package policy can replace a host-local one for that scope — a widening, not an addition. The root keeps today's seed power (owner: trust on first use); on a moved host the root is the accepted successor, which inherits that power, and `ocx config upgrade` is the consent point (§ 7.8.3). `ocx config why` marks every key an unverified non-root layer set.

### 7.3 Rule document (`patch.v2`)

#### 7.3.1 Example (authored)

```toml
api = 1

[[rule]]
name = "temurin-cacerts"
mode = "strict"
packages = ["registry.corp/ocx/companions/temurin-cacerts:2"]
when = [
  { on = "package:identifier", match = "glob", values = "*/temurin" }, # every `when` must hold (AND)
  { on = "annotation:org.opencontainers.image.version", match = "version", values = ["17", ">=21 <25"] }, # a list means any of
]
unless = [
  { on = "fact:site", match = "literal", values = ["lab", "sandbox"] }, # any `unless` hit removes the package
]

[[rule]]
name = "jdk-proxy"
mode = "optional"
packages = ["registry.corp/ocx/companions/corp-proxy:1"]
when = [
  { match = "script", script = "jdk_proxy.star" }, # authored; publish inlines `script_source`
]
```

`ocx patch push` reads `jdk_proxy.star` beside the document and writes `script_source = """…"""` in its place, keeping `script` as a display name. The stored document is the published TOML (not byte-identical to the authored file).

#### 7.3.2 Field table

| Key | Level | Type | Required | Meaning |
|---|---|---|---|---|
| `api` | document | integer ≥ 1 | yes | **Frozen, raw pre-pass.** Matcher-interface generation the document needs (matcher kinds, parameters, script builtins, `ctx` fields). This release supports `api = 1`. `ocx patch push` sets it to the lowest generation covering what the document uses and refuses a declared value below that. It is the rule document's only gate: an author knows which matcher features a document uses, not which OCX release introduced them, and tools other than the binary (linters, the mirror) read the generation. A config layer that names the source can state `requires` for the whole chain (§ 7.2.2). |
| `[[rule]]` | document | array | ≥ 1 | Rules in order; ≤ 256. |
| `name` | rule | string `[a-z0-9][a-z0-9_-]{0,63}` | yes | Unique within the document; shown in reasons and `ocx patch why`. |
| `mode` | rule | `"strict"` \| `"required"` \| `"optional"` | no (default `required`) | **Frozen, read in the raw pre-pass** so it applies even when the rest of the rule is unreadable. |
| `packages` | rule | array of companion references | yes, 1–64 | Companions applied when the rule matches. Literal; never computed. |
| `[[rule.when]]` | rule | array of conditions | ≥ 1 | All must hold. ≤ 32. |
| `[[rule.unless]]` | rule | array of conditions | no | Any hit removes the package. ≤ 32. |
| `on` | condition | `package:identifier` \| `package:digest` \| `annotation:<key>` \| `fact:<name>` | yes except `always`, `script` | The field. `<key>` 1–256 bytes. |
| `match` | condition | `literal` \| `glob` \| `version` \| `present` \| `always` \| `script` | yes | The kind. |
| `values` | condition | string or array of strings | yes for `literal`, `glob`, `version`; forbidden for `present`, `always`, `script` | A list means any of. Empty list invalid. ≤ 256 entries; each ≤ 512 bytes. |
| `script` | condition (`script`) | plain file name: no `/`, `\`, `:`, NUL or `..`; not a symlink; resolved inside the document's directory | authored form | The file the publish step inlines. |
| `script_source` | condition (`script`) | string ≤ 16 KiB UTF-8 | published form | The script text evaluated. |

Additional rules:

- `package:digest` accepts only `literal`, with entries `<algorithm>:<lowercase hex>`; `ocx patch push` refuses other spellings, and at compose they are ordinary byte comparisons.
- `package:identifier` is `registry/repository` of the logical identifier: no tag, no digest, no mirror rewrite.
- `present` and `version` accept only `annotation:*` and `fact:*`; `on` on a `script` matcher is invalid. An `always` matcher takes no other key.
- ≤ 32 `script` matchers per document.
- **Unknown input never widens a rule.** An unknown key, field, kind or a malformed value makes the smallest enclosing unit *cannot-evaluate*: a matcher's unknown key → that matcher; an unknown rule-level key → that rule; an unknown top-level key → every rule. `ocx patch push` refuses all of them.
- Undefined inputs, each cannot-evaluate (`invalid_value` unless stated): `api` missing, zero or not an integer (every rule); an unknown `mode` string (`unknown_parameter`; the rule takes the default `required` — an author who needs older binaries to fail uses `strict` with a known kind); any combination refused in the bullets above.
- A published document whose script matcher carries `script` but no `script_source` is cannot-evaluate for that matcher.
- **Publish-time lint (warning, never a refusal):** an `unless` matcher on an `annotation:*` or `fact:*` field with no `present` matcher on the same field in `when` — "subjects without this value receive the companion". Every package published before default annotations lacks the version annotation (§ 7.4.2).

### 7.4 Matching semantics

#### 7.4.1 Subject

The subject of matching is one admitted package under one identity (the admitted identifier and each launcher alias, as today):

| Field | Source | Absent when |
|---|---|---|
| `package:identifier` | identity's `registry/repository` | never |
| `package:digest` | digest of the resolved platform manifest (the leaf manifest pulled for the platform; never an index): the pinned identifier's digest, which the package directory also records in its `digest` file `[S]` | never |
| `annotation:<key>` | annotations of that platform manifest, from `<package>/manifest.json` (the parsed leaf manifest, written re-serialised by every release since 0.3.0, so packages a 0.6.x binary installed have it `[S]`), or for a deferred tool from the staged leaf manifest blob | key missing from a readable manifest |
| `fact:<name>` | folded `[facts]` (§ 7.2.2) | name not set |

Only "readable manifest, key not present" is an absent value, which every kind answers with an ordinary no (owner decision). A subject the binary cannot read whole is not absent: when the manifest is unavailable, the referenced value exceeds 4 KiB, or a `script` matcher meets a manifest with more than 256 annotation keys, the matcher is cannot-evaluate with the mark `subject_incomplete`. Declarative matchers read only the keys they reference, so padding a manifest with keys cannot push a referenced key out. Reason: in `unless`, treating an unreadable value as absent would apply the companion (fail open); row 3 of § 7.4.4 routes cannot-evaluate safely.

Nothing is carried over from an image index. A rule matches if it matches under any identity; companions are unioned.

#### 7.4.2 Condition kinds

| Kind | Fields | Yes when | No reasons (examples) |
|---|---|---|---|
| `literal` | all | value equals any entry (byte equality, case-sensitive) | `fact site is "muc", not one of ["lab","sandbox"]` |
| `glob` | all except `package:digest` | value matches any entry under today's dialect (`*` spans any run incl. `/ : @`, `?`, `[set]`, `[!set]`, case-sensitive, `**` = `*`) | `identifier "ocx.sh/java" does not match "*/temurin"` |
| `version` | `annotation:*`, `fact:*` | value parses as an OCX version and any entry admits it (§ 7.5) | `annotation org.opencontainers.image.version absent`; `"8u412-b08" is not an OCX version` |
| `present` | `annotation:*`, `fact:*` | key exists (any value, empty included) | `annotation com.corp.flavor absent` |
| `always` | — | always; no field, no values; valid in `when` and `unless` | — |
| `script` | — | script returns `yes(...)` | the script's reason |

A missing value on a readable subject, or an unparseable value, is an ordinary no (owner decision). Reasons quote observed values escaped per § 12.6, truncated on a character boundary to 128 bytes after escaping.

#### 7.4.3 Cannot-evaluate

A matcher is *cannot-evaluate* when the binary cannot decide it: unknown kind, field, key or parameter; an `api` above this binary; a malformed entry (`values = []`, `">>17"`, `digest` with `glob`); a subject it cannot read whole; a script error, budget exhaustion, or a non-outcome return. It reports `matched = false` plus one mark from this closed set (grows only with `api`), each mapped to one error under `strict`:

| Mark | Raised when | Under `strict` |
|---|---|---|
| `unknown_kind`, `unknown_field`, `unknown_parameter` | input this binary does not know | `patch_rule_unsupported` (82) |
| `unsupported_api` | document generation above this binary | `patch_rule_unsupported` (82) |
| `invalid_value` | malformed input inside a known shape | `rule_set_invalid` (65) |
| `subject_incomplete` | manifest unavailable, oversize value, over-cap key set (§ 7.4.1) | `patch_subject_incomplete` (65) |
| `script_error`, `script_budget`, `script_return` | script failed, ran out of budget, returned a non-outcome | `patch_rule_script_failed` (65) |

#### 7.4.4 Rule outcome (order-independent)

| Precedence | Condition | Rule outcome |
|---|---|---|
| 1 | any `when` condition is a definite no | `not_matched` (deciding condition = first such in document order) |
| 2 | any `unless` condition is a definite yes | `excluded` |
| 3 | any condition is cannot-evaluate | `cannot_evaluate` |
| 4 | otherwise | `matched` |

Reason for this precedence: a rule that clearly does not target a package (its identifier glob says no) must not fail a `strict` command because an unrelated condition is unreadable; and an unknown condition inside `unless` never widens the rule (rows 3 beats 4). Implementations may short-circuit, but the outcome must equal this table. Declarative conditions are evaluated before scripts.

#### 7.4.5 `mode`

| Situation | `strict` | `required` (default) | `optional` |
|---|---|---|---|
| Rule `cannot_evaluate` | command fails with the mark's error (§ 7.4.3) | skipped; one warning per invocation per rule set; shown in `ocx patch why`; reported for fleet inventory (below) | skipped; debug log; shown in `ocx patch why` |
| Rule `matched`, companion unavailable | command fails (today's `required` path) | command fails | warning, companion skipped |
| Rule `not_matched` / `excluded` | nothing | nothing | nothing |

Several `strict` rules failing in one command: every failing rule is listed in the error (`error.context.rules[]`), and the exit code is the one of the first failure in compose order (source order, then rule order).

**Resolved: only `strict`.** If `required` failed too, publishing a rule set that uses a newer kind would fail every older binary on every command, because `required` is the default. Mitigation for the silent skip: document-level marks (`unknown_*`, `unsupported_api`, `invalid_value`) are known without a subject, so `ocx patch sync` computes them from the rule set it pins and reports them (`unsupported_rules[]` in its `--format json` report), and `ocx patch why` lists them, where fleet inventory reads them.

#### 7.4.6 Several rules and several sources

- Order: sources in fold order (§ 7.2.2), rules in document order, companions in `packages` order. Per admitted package, a companion is applied once, at the position (source index, rule index, entry index) of the **last** rule that matched it; companions apply in ascending position, so the nearer source wins for constant variables (owner: nearer wins). Reason for last, not first: a nearer source that re-matches a companion must be able to place it after an intermediate companion.
- Two matching rules naming one companion with different modes: the **strictest** wins (`strict` > `required` > `optional`). Reason: order-independent and fail-closed; an override of the companion's *effect* remains possible through a later companion. This replaces v1's first-wins-inside / last-wins-across.
- A source with no pin that counts (§ 7.12.3; under a v3 snapshot, an entry that is not admitted): an online composing or installing command admits it first, as v1 probes a descriptor it never looked for. Offline, or when admission fails, the command fails closed with `patch_source_unsynced` (78), remedy `ocx patch sync`. This is stricter than v1, where a base nobody looked at composes without patches: a source is named explicitly, so its absence is an error.
- A pinned source whose blob is missing or does not parse (a 0.6.x `ocx clean` removed it, or corruption: admission validated it): an online command fetches it again by the pinned digest, with no tag resolve and no pin change; otherwise `patch_source_unsynced` (78), whatever the rules' modes, which are inside the unreadable document.
- `no_patches` (project opt-out) skips v2 rules too, except rules from sources named by the system tier (parity with `system_required`).
- Recovery commands never compose patches: `ocx config update`, `ocx config upgrade` (all forms), `ocx config setup`, `ocx patch sync`, `ocx patch freeze`, `ocx import`, `ocx clean`. A broken or hostile rule set can therefore never block its own replacement. `ocx patch sync` needs rule outcomes to pick the companions it fetches: it evaluates declarative matchers only and counts a `script` matcher as yes, so it fetches more, never less, and runs no script. `ocx clean` needs none (§ 7.12.4).

### 7.5 Version matcher

#### 7.5.1 Grammar of an entry (`values` item, and `requires.ocx`)

```
entry       = line | range
line        = version                              ; e.g. "17", "17.0.9", "debug-17"
range       = comparator *( 1*SP comparator )      ; space means AND
comparator  = op version                           ; no space between op and version
op          = ">=" | ">" | "<=" | "<"
version     = OCX version grammar: [variant-]major[.minor[.patch[-prerelease][_build]]]
```

`Version::parse` is the one parser `[S]` (`crates/ocx_package/src/version.rs`): a prerelease is one `[0-9a-zA-Z]+` run and exists only after a patch; the build separator is `_`, and `+` is read as the same thing.

Nothing else: no `~`, `^`, `!=`, `||`, `,`, `*`, `=`. A list of entries is OR. The grammar is frozen for `api = 1`; growth goes to a higher `api`.

#### 7.5.2 Comparison

1. Parse the candidate with `Version::parse`. Failure → no (`"<text>" is not an OCX version`). A major, minor or patch beyond `u32` is a failure too: `Version::parse` drops such a minor or patch and returns the shorter version `[S]`, so the spec checks those three digit runs itself before it calls the parser. Prerelease and build text are never read as integers (rule 4), so a build such as `20261112175442` is valid. Entries are not trimmed: leading or trailing whitespace makes the entry `invalid_value`.
2. **Variant**: the candidate's variant must equal the entry's variant (both absent, or the same name). Otherwise no (`variant "debug" differs`). Every comparator of one range entry must state the same variant, else the entry is `invalid_value`. Comparison then ignores the variant. `ocx package push` writes the version annotation without the variant, so variant-specific rules use the identifier or another annotation.
3. **Candidate padding**: a missing minor or patch reads as `0` (`"3.28"` ≡ `3.28.0`).
4. **Component keys**, in order: `major`, `minor`, `patch` (numeric), `prerelease`, `build`. Order inside a triple: a prerelease sorts before the release; a bare release sorts before its builds (`17.0.9-rc1 < 17.0.9-rc1_5 < 17.0.9 < 17.0.9_1`). Prerelease and build ids compare in the shared identifier order (amended 2027-01-02, `adr_version_build_separator.md` § Identifier order): dotted parts left to right, an all-digit part before any other; within other parts, split into digit and non-digit runs; digit runs compare numerically at any length (leading zeros stripped, then by length, then by bytes; never through a fixed-width integer), other runs by ASCII bytes; a digit run sorts before a text run; a shorter run sequence with an equal prefix sorts first (`rc2 < rc10`, `alpha < beta < rc`).
5. **Stated components**: a bound or line states its numeric components as written. If it states `patch`, it also states `prerelease` when written; if it states a `build`, it also states `prerelease` (absent = release).
6. **Line** `L` admits `C` when `C` equals `L` on every component `L` states (unstated components are wildcards).
7. **Comparator** `op B` compares `C` with `B` on the components `B` states only, in key order: `>=` ≥, `>` >, `<=` ≤, `<` <.

Consequence, stated once: a bound denotes its whole line. `>=17` admits `17.0.0-rc1`; `<17` excludes every `17.x` including prereleases. This is the owner's line notion applied to bounds.

**The `requires` gate** (§ 7.8.4) uses this comparison unchanged, with the running version as the candidate. A bound therefore denotes its whole line here too: `>=0.7.0` admits `0.7.0-rc1` and a development build of 0.7.0. Reason for one comparison, not a second "release order": the gate asks whether a binary carries a feature, and a prerelease or development build is cut from the release line it names; an admin who must exclude one writes the next version. The running version is `ocx_cli`'s `app::version()` (`__OCX_BUILD_VERSION` when a build sets it, for example `0.7.0-dev+20261204120000`, else `CARGO_PKG_VERSION`) `[S]`; a value `Version::parse` cannot read fails the gate closed with the reason "running version unparseable".

#### 7.5.3 Test vectors (normative)

| Entry | Candidate | Result | Note |
|---|---|---|---|
| `17` | `17.0.9-rc1` | yes | line covers prereleases (owner decision) |
| `17` | `17` | yes | |
| `17.0` | `17.1.0` | no | |
| `17.0` | `17` | yes | candidate padded to `17.0.0` |
| `17.0.9` | `17.0.9_9` | yes | |
| `17.0.9_9` | `17.0.9_10` | no | point |
| `17.0.9-rc1` | `17.0.9-rc1_5` | yes | |
| `>=17` | `17.0.0-rc1` | yes | |
| `>=17` | `16.0.2` | no | |
| `<17` | `17.0.0-rc1` | no | the `<17` boundary |
| `<17` | `16.99.99_5` | yes | |
| `>17` | `17.9.9` | no | |
| `>17` | `18.0.0-rc1` | yes | |
| `<=17` | `17.9.9_9` | yes | |
| `>=17.0.9` | `17.0.9-rc1` | yes | compared on (17,0,9) only |
| `>=17.0.9-rc2` | `17.0.9-rc10` | yes | natural order |
| `>=17.0.9-rc2` | `17.0.9-rc1` | no | |
| `<17.0.9_9` | `17.0.9` | yes | bare release before builds |
| `<17.0.9_9` | `17.0.9_10` | no | |
| `>=21 <25` | `24.0.1` | yes | AND |
| `>=21 <25` | `25.0.0-rc1` | no | |
| `["17", ">=21 <25"]` | `21.0.1` | yes | list OR |
| `17` | `debug-17.0.1` | no | variant differs |
| `debug-17` | `debug-17.0.1` | yes | |
| `17` | `8u412-b08` | no | unparseable → ordinary no |
| `17` | *(annotation absent)* | no | ordinary no |
| `>>17` | any | cannot-evaluate (`invalid_value`) | refused at publish |
| `!=17.0.1` | any | cannot-evaluate (`invalid_value`) | not in `api = 1` |
| `>=17.0.1` | `17` | no | candidate padded to `17.0.0` |
| `<17.0.1` | `17` | yes | |
| `17.0.9-rc1` | `17.0.9` | no | line states the prerelease |
| `17.0.9_9` | `17.0.9-rc1_9` | no | a stated build also states "no prerelease" |
| `<=17.0.9-rc2` | `17.0.9-rc2_5` | yes | compared on (17,0,9,rc2) |
| `<=17.0.9-rc2` | `17.0.9-rc3` | no | |
| `>17.0.9-rc2` | `17.0.9-rc2_5` | no | equal on stated components |
| `debug-17` | `debug-17.0.1_3` | yes | variant and build |
| `>=debug-17` | `debug-17.0.1` | yes | |
| `<18` | `debug-17.0.1` | no | variant differs |
| `>=debug-17 <18` | any | cannot-evaluate (`invalid_value`) | mixed variants in one range |
| `" 17"` | `17` | cannot-evaluate (`invalid_value`) | no trimming |
| `17` | `17.0.0-alpha.1` | yes | a prerelease may have dotted parts |
| `>=17.0.9-rc.2` | `17.0.9-rc.10` | yes | dotted parts compare one by one |
| `>=17.0.9_9` | `17.0.9_9.1` | yes | equal start, so the longer build is newer |
| `>=17.0.9_1a` | `17.0.9_9` | no | a number is lower than text |
| `17.0.9_9` | `17.0.9+9` | yes | `+` reads as the build separator |
| `17` | `17.99999999999` | no | a component beyond `u32` is not a version |
| `>=0.6.6_20261112175442` | `0.6.6_20261112175443` | yes | a build's digit run is compared numerically at any length |
| `0.6.6_20261112175442` | `0.6.6_20261112175442` | yes | a timestamp build is a valid version |
| `>=0.7.0` (`requires.ocx`) | OCX `0.7.0-rc1` | yes | compared on (0,7,0): a prerelease of the line passes its gate |
| `>=0.7.0` (`requires.ocx`) | OCX `0.7.0-dev+20261204120000` | yes | a development build |
| `>=0.7.0` (`requires.ocx`) | OCX `0.6.9` | no | |
| `>=0.7.0-rc2` (`requires.ocx`) | OCX `0.7.0-rc1` | no | a stated prerelease is compared |
| `>=0.7` (`requires.ocx`) | OCX `0.7.1` | yes | |
| `0.7` (`requires.ocx`, line) | OCX `0.8.0` | no | a line admits only its own versions |

### 7.6 Starlark matcher kind

| Aspect | Decision |
|---|---|
| Shipping | Inline `script_source` in the rule document (owner names). No `load`, no remote fetch, no layers. |
| Entry point | `def match(ctx)`, exactly one parameter, checked at publish and at compile. |
| Return | A `MatchOutcome` from `yes(reason="")` or `no(reason="")` or a `match_*` builtin. Any other return value → cannot-evaluate (`script_return`). |
| `ctx` (`api = 1`, frozen, grows only) | `ctx.package.identifier: str`, `ctx.package.digest: str`, `ctx.package.annotations: dict[str, str]`, `ctx.facts: dict[str, str]`. Frozen values; dicts in sorted key order; the same caps as § 7.4.1. Accessing an unknown attribute is an error (cannot-evaluate), never an empty value. No OCX version, time, host or environment data. |
| Builtins (pure) | `yes`, `no`; `match_literal(value, values)`, `match_glob(value, values)`, `match_version(value, values)` — each calls the same Rust function as the declarative kind and returns the same outcome and reason; `value` may be `None` (→ no, "value absent"); `parse_version(text) -> Version \| None` with attributes `variant`, `major`, `minor`, `patch`, `prerelease`, `build` (`None` when absent). `MatchOutcome` has `.matched` and `.reason`. |
| Globals | `GlobalsBuilder::standard()` plus `LibraryExtension::{Map, Filter, StructType}`, plus the builtins. `standard()` carries no `print`, `pprint`, `debug`, `json` or `breakpoint` (they are `LibraryExtension` values `[S]`), and the matcher adds none of them and no `ocx` host module. The dialect is the engine's (`Dialect::Standard` with `enable_load = false`; `engine::dialect()` becomes visible inside the crate); the globals set is the matcher's own, distinct from the test-script extensions. |
| Budget | Per call of `match`: `set_max_tick_count(100_000)`, `set_max_callstack_size(16)`, `set_max_heap_size(8 MiB)`, set on a fresh `Evaluator` (all three exist in starlark 0.14.2; a tick is one function call or one loop back edge, counted without a clock and checked every 1000 ticks and at the end of the call, so overshoot is below 1000 `[S]`). The three numbers are design values: § 20.2 calibrates them before the first release, after which they are part of the matcher generation. Source ≤ 16 KiB; ≤ 32 script matchers per document; reason ≤ 256 bytes after escaping. `fail()`, parse errors, tick, heap or stack exhaustion → cannot-evaluate (`script_error` / `script_budget`), never a match. No budget spans calls: a cumulative budget would make one package's outcome depend on how many other packages the same invocation composes, which breaks the determinism row below. |
| Budget stability | The `starlark` pin stays exact (`=0.14.2`). A golden table of tick counts for reference scripts sits in the matcher test suite, so a pin bump that changes tick accounting fails CI. The per-call budget keeps at least 10× headroom over the largest reference script. |
| Determinism | The module is evaluated and frozen once per script per invocation; `match` is called per subject through `eval_function` in a fresh module with a fresh `Evaluator` (the engine's own test `test_frozen_lambda_nest` shows the pattern `[S]`); same script and same subject give the same outcome on the same `api` and evaluator generation, whatever else the invocation composes. |
| Caching | In-process memo per invocation keyed by (rule set digest, rule index, matcher index, subject digest of identity+digest+annotations+facts). A persisted cache is a measured fallback only (§ 13.1); its key adds the matcher generation (OCX matcher-semantics revision, `starlark` version, `api`, `MatcherLimits`). |
| Residual risk | Denial of service only. The heap cap is checked between ticks, not on allocation, and does not count Rust-heap storage of dicts and structs (the engine's own documentation), so one builtin call (`"x" * 10**9`) can exhaust memory or hit a capacity panic inside the engine, and a rule set with many expensive scripts multiplies the per-call budget by its script count and the packages composed. This reaches every command that composes, the launcher path included, and the composing diagnostics `ocx patch why` and `ocx patch test`. Accepted: scripts come only from rule sources the configuration names, and such an author can already break every launch through a companion (`PATH = ""`). Recovery commands never compose (§ 7.4.6), so the remedy (fix the source, `ocx patch sync`) always runs. Requiring signatures for script rule sets was rejected: signatures are not required by default (owner decision); a host that wants it sets `signatures = "required"` for the rule-set registry. |

### 7.7 Chain resolution

#### 7.7.1 Definitions

- **Repository key**: `registry/repository` of a reference (`without_specifiers`).
- **Source identity**: the resolved digest. Two tags with one digest are one source.
- **Pin environment** `P`: map repository key → (digest, pinning document), built only from strict ancestors.

#### 7.7.2 Algorithm (pure)

```
visit(doc, P, path):
    if doc.repository in path.repositories: refuse Cycle(path + doc)
    for entry in doc.extends (in order):
        r = repository(entry)
        child = P[r].digest if r in P else resolved_digest(entry)
    P' = P ∪ { repository(e) → (resolved_digest(e), doc) | e in doc.extends, repository(e) ∉ P }   # outermost wins
    for each child (in extends order): visit(child, P', path + doc)
    record (doc.repository, doc.digest, path)

load order: post-order DFS from the root, bases in `extends` order, each digest at its first-seen position.
after traversal: any repository with two digests → refuse VersionConflict(repo, first path, second path,
                 fix_site = nearest common ancestor of the two paths)
```

- An entry that names a repository already in `P` uses the pinned digest, even when the entry itself names another digest (`@sha256:…`): this is the common-parent override, written as a plain `extends` entry (no separate key). `ocx config why` marks every entry that acted as a pin.
- **Cycle by repository.** A document whose repository is already on the current path is a cycle, the root's own repository included. `org:2` extending `org:1` is therefore refused; a line extends other repositories, never an older version of itself.
- One `extends` list naming one repository twice is refused at parse (`config_document_invalid`), so `P'` never receives two digests from one document.
- Memoisation on (digest, `P`) keeps a ladder of diamonds linear; a memo hit counts as one visit toward `max_visits`; caps (§ 13.2) stop pathological graphs. `GraphNode` carries the document's byte length so the resolver enforces the total-bytes cap itself.
- The function is pure over a lookup of already-fetched documents. It returns `NeedFetch(references)` when a reference has no digest or a digest has no document; the refresh loop fetches and calls again. References only grow and are capped, so the loop terminates.
- Output order depends only on document contents and `extends` order, never on fetch order.
- A refresh that runs while a cascade push moves the rolling tags of one repository can resolve two of its tags to different digests and refuse with `VersionConflict`. The previous chain stays, and the next refresh succeeds (§ 7.9); the window is as long as the push.

#### 7.7.3 Worked cases

| Case | Graph | Result |
|---|---|---|
| Owner example | E→[A,B,C], A→D, C→D (one digest) | load D, A, B, C, E; B's values stand over D's |
| Diamond, two tags one digest | A→D:1, C→D:latest, same digest | one source D |
| Mismatch | E→[A,C], A→D@x, C→D@y | refused; paths E→A→D@x, E→C→D@y; fix: add `D` to E's `extends` |
| Common-parent override | E→[A,C,D@y], A→D@x, C→D@y | D@y everywhere below E; `config why` shows A's D@x replaced |
| Pin on one path only | E→[A,C], A→[B,D@y], B→D@x, C→D@z | A pins D@y for A's subtree; C still reaches D@z → refused, fix site E |
| Two ancestors pin | R→[A,D@1], A→[B,D@2], B→D@3 | R's pin (outermost) wins: D@1 |
| Pinned version brings other bases | pinned D@y extends F, replaced D@x extended G | F loads, G does not |
| Pin creates a cycle | pinned D@y extends A, A is on the path | refused `Cycle` |
| Shared base under two pin environments | R→[A,C], A→[B,D@1], C→[B,D@2], B→D@3 | B visited under two pins; D resolves to @1 and @2 → refused, fix site R |
| Same repository, older version | org:2 extends org:1 | refused `Cycle` (repository on the path) |
| Duplicate repository in one list | E→[D:1, D:2] | refused at parse (`config_document_invalid`) |

#### 7.7.4 Merge

Documents fold with `Config::merge` in load order, inserted at today's managed-tier slot (above `$OCX_HOME/config.toml`, below `OCX_CONFIG` and `--config`). `[facts]` and `patches.sources` follow § 7.2.2.

### 7.8 Successor, gate and the move

#### 7.8.1 Where the successor is read

| Host state | Successor read from | Offered by |
|---|---|---|
| Unmoved, seed is a legacy package | the flat payload's `[[successor]]`, from the bytes a refresh fetched | new binaries only (0.6.x ignores the key `[S]` `[E]`) |
| Moved, or seeded directly with `config.v2` | the root document's `[[successor]]` | — |
| Any | a base's `[[successor]]` | never offered to hosts; notice at `ocx config push` of the extending document (§ 7.8.5) |

The key is read from the bytes a refresh fetched, never from the persisted legacy snapshot: the offer needs the network in any case, and a stored snapshot can be older than the line. After a move the seed's `[[successor]]` is no longer read (only its policy for the root is, § 7.11.2): an admin who wants moved hosts on another line names it in the line those hosts are on, and the moving guide says so.

#### 7.8.2 Offer

The offer is evaluated whenever a refresh fetched the document that names the successor: every `ocx config update`, an `apply` tick that fetched on drift, and `ocx config upgrade` in every form. For each `[[successor]]` entry in order: fetch the candidate's manifest. A candidate that is not a `config.v2` document (a legacy package, an unknown kind) is skipped with reason "not a config.v2 document". Resolve the candidate's whole chain without persisting, verify it (§ 7.11), and evaluate `requires` across it. The first candidate that passes is **offered**. The offer does not follow a candidate's own `[[successor]]`: a host that moved sees its new root's successor at its next refresh, and an admin who wants one step lists the newest line first. One offer fetches at most 64 documents across all candidates, and inside a tick it shares the tick's deadline (a timeout reads as `unreadable`). Document fetches follow § 7.9.

| Outcome | Human output (stderr) | `--format json` (`successor` object) |
|---|---|---|
| offered | `A successor configuration is available: <ref>. Run 'ocx config upgrade' to move.` | `{status: "offered", source, reason}` |
| all candidates fail `requires` | nothing | `{status: "blocked", source, reason: "needs ocx >=0.8.0"}` |
| none readable / none named | nothing | none readable: the command fails with the exit code of the cause (amended 2026-12-13); none named: `{status: "none"}` |

Reason for silence below the gate: the owner does not want older binaries to "see" a successor. The JSON field lets fleet inventory find hosts that need a newer binary.

#### 7.8.3 `ocx config upgrade`

- Without flags: perform the offer above; if offered, refresh the full chain of the target through the ordinary refresh (§ 7.9), writing `current.toml` with `seed` = the effective seed and `moved = true`. The seed fence and `OCX_MANAGED_CONFIG` are never rewritten. The accepted successor becomes the root and inherits the seed's power over the keys it sets (§ 7.2.3); this command is the consent point for that. While the seed document keeps a policy for the successor, every later refresh verifies the root under it (§ 7.11.2).
- `--check`: report the offer status and who signed the candidate root (`verified_by`, absent when unverified); never persists.
- `--revert`: forget the recorded move. On a legacy-seeded host: under the chain lock, remove `current.toml` (the one step that makes the legacy snapshot live again), then `documents/`; no network. A crash between the two leaves files no pointer names, which the next refresh or `--revert` removes. On a directly seeded host: refresh the seed's own chain through the ordinary refresh (network), which replaces the pointer atomically; a failure changes nothing. Rule-set pins stay (§ 7.12.4). Reason for the flag: a move is recorded only in host state, so without it the way back is deleting state by hand.
- When the system tier locks a version 1 patch registry, the command and `--check` print a notice: the host keeps the descriptor world after the move, and rule sources apply only once the system tier names them (§ 7.13).

| Host state | `upgrade` | `upgrade --check` | `upgrade --revert` |
|---|---|---|---|
| No managed seed | `none`, 0 | `none`, 0 | `not_moved`, 0 |
| Legacy seed, unmoved; a candidate offerable | `moved`, 0 | `offered`, 0 | `not_moved`, 0 |
| Legacy seed, unmoved; only blocked candidates | `blocked`, 82 `config_requires_newer_ocx` | `blocked`, 0 | `not_moved`, 0 |
| Legacy seed, unmoved; none named, or none readable | `none`, 0 / none readable: the exit code of the cause (amended 2026-12-13) | same | `not_moved`, 0 |
| Moved; the root names an offerable successor | `moved` (to the newer root), 0 | `offered`, 0 | `reverted`, 0 |
| Moved; nothing further | `none`, 0 | `none`, 0 | `reverted`, 0 |
| Seeded directly with `config.v2` | follows the root's `[[successor]]` as a moved host does (`moved = true`, bound to the seed) | as left | `reverted` when a move is recorded, else `not_moved`; never reseeds |

#### 7.8.4 The gate at load

The loader evaluates `requires` from the header of every stored document of the chain (the raw pre-pass, never a copy in the pointer, so an older binary also sees a requirement key it does not know) through an injected `RequiresGate` (§ 9.4). Reason: a newer binary may have written the chain, and an older second-generation binary must not apply it.

A chain is **usable** when `current.toml` parses with a `schema_version` this binary knows, its seed matches the effective seed (§ 7.12.2), every document it names is present and hashes to its name, the gate passes for every document, and every layer for which signatures are `required` carries `signer_identities` (§ 7.11.5). A pointer or document torn by a power loss fails one of these checks and is repaired by the next refresh.

| Chain at load | Moved host (seed is legacy) | Host seeded directly with `config.v2` |
|---|---|---|
| usable | apply chain | apply chain |
| not usable | ignore the chain; apply the seed's legacy snapshot (`state/managed-config/`) as today | no managed tier: with `[managed] required = true`, exit 82 `config_requires_newer_ocx` when the gate is the reason, else today's required-snapshot refusal (78); with `required = false`, a warning and no managed tier |

On a moved host, every refresh also refreshes the seed's legacy snapshot through today's code path, so this fallback and `--revert` stay current, and a 0.6.x binary on the same home stays current. The legacy snapshot is its own unit: its failure never fails the chain refresh; it is reported (`legacy_refresh` in the update report) and warned once.

The fallback is never silent: once per invocation the loader warns with the reason and the remedy, for example "configuration chain needs ocx X; using the legacy configuration", or "config layer <reference> is not verified and signatures are required; run 'ocx config update'". The patch world follows the configuration actually applied (§ 7.13), so a moved host on an older second-generation binary also returns to descriptors; `ocx config why` and `ocx patch why` name the fallback.

#### 7.8.5 Successor on a base, `requires` drift at push

`ocx config push` of a `config.v2` document resolves its chain and prints two kinds of notice, exit 0:

| Notice | Fires when | Report field |
|---|---|---|
| superseded base | a base names a successor | `superseded_bases[] {base, successor}` |
| requires changed | the pushed document's `requires.ocx` text differs from that of the document it replaces at the most specific rolling tag the push moves; the text says "hosts whose ocx does not meet the new requirement keep their current configuration", and for a base "every host whose chain includes this document" | `requires_changed {from?, to?}` |

`--deny-notices` turns any notice into exit 81 `config_push_notice_denied`: the owner asked whether a scripted push should be able to fail on a superseded base. Behaviour does not depend on terminal detection. On hosts, a refresh whose new chain fails the gate keeps the last good chain, exits 82 `config_requires_newer_ocx` and reports `config_layers[].blocked = true`. Two bases that set one key differently are not a push notice: `ocx config why KEY` shows which config layer shadowed which.

#### 7.8.6 A break that `requires` cannot express

`requires` gates on the OCX version only. When the old binary fails against a new service, the successor line sets `requires = { ocx = ">=<first version that works>" }` and older binaries never get an offer. When the machine setup fails (route, credentials), the admin names the successor only on the legacy lines (one per environment) whose machines are ready. Neither case needs a further mechanism.

### 7.9 Refresh and update

| Command | Behaviour |
|---|---|
| `ocx config update` (legacy seed, unmoved) | today's legacy fetch and persist, byte for byte; plus the successor offer (§ 7.8.2) |
| `ocx config update` (chain host) | the refresh sequence below |
| `ocx config update VERSION` | as today: one sync of the root at that version (a tag, a digest or `tag@digest`; an older version included); the next plain update follows the root's tag again. `current.toml` records `root_version` |
| `ocx config update --check` | reads every config layer's manifest (no config blob) and reports drift and reachability per layer and `last_refreshed_at`; never writes |
| `--pause`, `--resume` | as today: they hold or release the background tick only |
| Background tick | gated as today (never in CI, offline, or without a terminal on stderr `[S]`). `notify`: probes the digest of every config layer's reference, so a moved base is seen without a leaf push, and prints today's drift notice. `apply`: on drift, or when the stored chain is not usable (as a snapshot that does not match its seed counts as drift today), runs the refresh sequence; otherwise it revalidates rule sources within the tick's deadline, as it revalidates descriptors today `[S]` |
| Failure | `current.toml` is not rewritten, so the previous chain stays whole. The exit code names the next action: an unreachable source exits as the client classifies it today (75 for a refused connection, a DNS failure or a timeout; 69 for a certificate refusal `[S]`), a reference the registry does not serve 79 (`document_not_found`), a gate unmet 82, a refused document 65 or 81, a chain conflict 65; `--format json` names the failing layer |

**The chain lock.** One lock in the central lock directory (`lock_scoped`, scope `config-chain`, keyed on `state/config-chain/`) serialises refreshes: `config update`, the `apply` tick, and `config upgrade` with or without `--revert` hold it from start to commit. A second refresh waits; a tick waits no longer than its remaining deadline and then skips. Nothing else takes it: a load reads the pointer without a lock, the `--check` forms write nothing, and a rule-set pin is one file written atomically (§ 7.12.3; § 7.11.5 says why a refresh and a sync need no lock between them). There is no `locks/patch-state` today `[S]` and none is added, and `ocx clean` stays unserialised against pin writers as it is against descriptor writers today `[S]` (§ 7.12.4 says what a lost race costs).

**Refresh sequence (chain host).** Nothing is written to `state/config-chain/` before step 5; the only earlier write is the legacy snapshot of step 2, which is its own unit.

1. Take the chain lock. Read the current pointer. Build the host-local verification view (§ 7.11.2).
2. Seed. On a moved host fetch the seed document: a legacy seed is refreshed and persisted exactly as an unmoved host does it (its own unit, § 7.8.4); a `config.v2` seed document is fetched and verified like any document. When the fetch fails, the stored copy is used (§ 7.11.2).
3. Fetch and resolve. Each reference is resolved once per refresh: GET its manifest (≤ 64 KiB) and compute its digest from the received bytes; `Docker-Content-Digest` is never consulted. Fetch the config blob only when `documents/<config digest>` is absent or does not hash to its name. Resolve (§ 7.7), fetching what the resolver reports missing, until it answers; apply the caps and the `requires` gate.
4. Verify every layer top-down, root first, so a delegator's verified status is known before its children (§ 7.11.3); signature referrers are read from the registry (≤ 32 per document). Any failure in steps 2 to 4 ends the refresh with nothing written to `state/config-chain/`.
5. **Commit.** Write the documents the new chain names and the host lacks into `documents/` (each file named by its digest and written by temporary file and rename), then replace `current.toml` with `write_private_file_atomic`: the one publish. A warning is printed for a layer whose version annotation is lower than the one the previous pointer recorded for the same reference (§ 12.3).
6. Prune `documents/` to the digests the new and the previous `current.toml` name (best effort; a file that cannot be removed now is removed by a later prune). Release the lock.
7. Sync rule sources and their companions, as today's update syncs descriptors after it persisted `[S]`: skipped offline and under an active snapshot, best effort, never rolling the commit back. A failure is a warning, as today, and new here an entry in the report's `rule_sets[]`; the last pin stays.

**One commit point.** Every file except the pointer is immutable and named by its content digest, so writing it cannot change what a reader of the old pointer sees; the pointer rename is the only step that changes what is live, and no state of the directory is a mix of two chains. A crash before the rename leaves the old chain live, plus documents no pointer names (removed by the next prune). A crash after it leaves the new chain live. A reader reads `current.toml` once, then each document by digest, hashing it (≤ 64 KiB each); when a document is missing or does not hash to its name it reads the pointer once more and retries, and a second failure makes the chain not usable (§ 7.8.4). The prune keeps the previous generation, so a reader that still holds the old pointer finds its documents. `write_private_file_atomic` renames without `fsync` `[S]`; a file torn by a power loss fails the parse or the hash, never passes as a chain.

**Rule sets are not part of that commit, by decision.** A rule-set pin is its own unit with its own commit point (§ 7.12.3), written by the sync of step 7 and by every later sync. A refresh therefore never has to hold a new chain back for a rule source, and never leaves a chain and a pin written by one half-finished step. The price is stated in § 7.11.5: a rule set pinned under the previous chain stays pinned until a sync verifies its source under the new one; a source the new chain names for the first time has no pin, so a composing command admits it first when it is online and fails closed when it is not (§ 7.4.6).

**Fetch routing.** Fetches of config layers, successors and rule sets (manifest, config blob, referrers) take their mirrors, CA roots and plain-HTTP allowance (`insecure`) from the host-local tiers only, as today's managed fetch does `[S]`: no document routes or downgrades the fetch of another document. A document may name any registry (owner decision), and the fetch dials it as a registry the managed tier names is dialled today. An SSRF guard on registries only a document names was considered and not adopted (§ 12.1). Companions are ordinary package pulls and are not changed.

### 7.10 Publishing

#### 7.10.1 `ocx config push`

```
ocx config push -i <ID> [--cascade] [--legacy [-p <PLATFORM>]] [--deny-notices]
                [--sign [--key <KEY>] [--rekor-upload|--no-rekor-upload] [--signature-format <F>] …] <FILE>
```

- Default: publishes a `config.v2` document. Validates (existing payload validation plus the header keys; `patches.registry`, `patches.path` and `patches.required` are refused, 65 `config_document_invalid`), inlines path-form values as today, resolves the chain (fetching bases) and refuses `config_chain_conflict` (65), prints the notices of § 7.8.5, runs the kind guard, pushes the config blob and manifest by digest, signs when `--sign`, then writes tags (only after signing succeeds, as `package push --sign`).
- `--legacy`: today's package push, unchanged, plus refusal of `extends`, `requires`, `[facts]`, `patches.sources` (65 `config_document_invalid`); `[[successor]]` allowed.
- `-p/--platform` (today default `any` `[S]`) is valid only with `--legacy`; without it, a usage error (64), because a document has no platform. This is a flag-grammar change in `cli.json` (§ 17).
- Reason for a flag rather than two commands or content detection: explicit over convention, and the new system is the default case. An admin pipeline that runs today's command against the legacy line fails loudly on the kind guard (81) with a hint naming `--legacy`.

#### 7.10.2 `ocx patch push`

```
ocx patch push -i <ID> [--cascade] [--sign …] <FILE>
ocx patch push --legacy (--global | --base <BASE-ID>) [--registry <HOST/PATH>] <FILE>
```

The second form publishes a version 1 descriptor and is removed in 1.0.0 (Amendment 2026-12-29); the rest of this section is about the first.

Validates the authored document (all of § 7.3, every script compiled), sets `api`, prints the lints of § 7.3.2, inlines scripts, refuses a tag starting `__ocx.` (§ 7.1.3), then kind guard, push, sign, tags. It resolves every companion reference and warns for one that does not resolve (a mistyped companion fails every host whose `required` or `strict` rule names it); `--offline` skips the check.

Script inlining reads only a plain file name beside the document: the name has no `/`, `\`, `:`, NUL or `..`; the resolved path must stay inside the document's directory and must not be a symlink. A compile error names the file and line, never echoes file bytes.

#### 7.10.3 Copying a document

`ocx package copy` refuses a document artifact with a hint (`artifact_not_a_package`, 65): it always writes an image index `[S]`, which would break the single-manifest shape. No `ocx config copy` or `ocx patch copy` is added. A document is a plain OCI artifact, so an OCI tool that copies referrers (`oras cp -r`) moves it with its signatures, and the publisher can push the file to the second registry with `--sign`. The moving guide shows both (§ 16).

#### 7.10.4 Default annotations on the platform manifest

| Item | Decision |
|---|---|
| Where | `ocx_package::Publisher` (`stage`, `push`, `push_cascade`, `publish_cascade`), through a new `PublishOptions { manifest_annotations: ManifestAnnotations }`; `Info::manifest_builder` takes the annotation map (today annotations reach only the image index `[S]`). The mirror's library path gets it on its next submodule bump; `ocx_package` is an ecosystem crate, so the mirror is upgraded in the same change series (`task satellite:verify`). |
| Default set | `org.opencontainers.image.version` = canonical text of the primary tag's `Version` (the tag given by `-i`) after any `--build-timestamp` build is applied, variant stripped. Examples: `-i x:1.2.3_4` → `1.2.3_4`; `-i x:debug-1.2.3` → `1.2.3`; `-i x:1.2.3 --build-timestamp` → `1.2.3_<YYYYMMDDhhmmss>`; `-i x:nightly` → not written. `ocx config push` and `ocx patch push` apply the same rule to the document manifest. One key by decision: the version is the only well-known annotation a push can take from its own arguments. `source`, `revision` and `created` come from the CI environment and stay behind `--ci-annotations` (https://github.com/ocx-sh/ocx/issues/224: nothing is derived from the ambient environment without a flag), and which further keys a push writes is https://github.com/ocx-sh/ocx/issues/821 (owner: a follow-up). |
| Opt-out | `ocx package push --no-default-annotations` → `ManifestAnnotations::Off`. |
| `--annotation K=V` | written on the index (as today) **and** on every platform manifest of the push, so a rule can match it. Help text changes (contract § 17). |
| `--ci-annotations` | unchanged: index only (its `created` value would make platform digests nondeterministic); its version value is already the default. |
| Read by 0.6.x | A 0.6.8 binary installs and runs a package whose platform manifest carries annotations, behind an index and as a bare manifest, on zot 2.1.21 and `registry:2` 2.8.3; its `manifest.json` keeps the annotations and its `digest` file holds the platform manifest digest `[E]`. |
| Consequence | Platform manifest digests change for new pushes; `default_publish_manifest_matches_byte_digest_golden` is re-captured. Identical content under two versions no longer shares a platform manifest (blobs stay shared). Re-pushing a version an earlier release published gives its platform manifest a new digest: signatures and digest pins made before stay on the old digest, so the publisher re-signs, or passes `--no-default-annotations` to keep the old bytes (publishing guide, § 16). Versions already published are backfilled by https://github.com/ocx-sh/ocx-mirror/issues/130 (out of scope). |

### 7.11 Signing and trust

#### 7.11.1 Sign

`--sign` on `config push` / `patch push` signs the document manifest digest with the existing sign pipeline and a single-manifest subject resolver (`SignTarget { subject_digest, enclosing_index: None }`, physical = routed `ref@digest`). Signature formats and flags match `package push --sign`.

#### 7.11.2 Verification inputs and who supplies policy

**Host-local verification view.** Refresh, sync, discovery, the successor offer and import build one view, `TrustInputs::host_local`, from the host-local tiers only (system, user, `$OCX_HOME/config.toml`, `OCX_CONFIG`, `--config`; today's `LoadedConfig::local_only`) — never from the legacy snapshot, a chain document or the project tier. It supplies the policies, the signature requirements, the `[sigstore.*]` instances and trust roots, key material, CA roots, `trusted_hosts`, `insecure` and the mirrors used for document fetches. Reason: a chain that supplied the roots or the requirement for its own next refresh would vouch for itself, or lock itself out (a chain setting `signatures = "required"` on its own registry would refuse its own root).

| Source of policy | Applies to | Combination |
|---|---|---|
| The host-local view: `[[trust.policy]]` and `[registries.*] signatures` | every document | `resolve_tiered` as today (most specific scope; a system-locked match governs alone) |
| A document D's `[[trust.policy]]` and `[registries.*] signatures` (delegated) | only documents D names directly (`extends`, `patches.sources`, `[[successor]]`), and only when the policy scope matches that name | **added**: every applicable policy must pass (AND); `signatures = "required"` from D raises the requirement for those names only. A delegated policy is **anchored** when D is an anchor or D is verified (§ 7.11.3); only an anchored policy counts as coverage, on every registry. An unanchored policy is still checked (a missing or wrong signature refuses), but it never counts as coverage and its pass never makes a document verified. |
| A document's policy for itself | never | the seed rule: a document never vouches for itself |

**Anchors.** The anchors are the documents whose authority the host accepted without a signature: the seed (the legacy flat payload on a legacy-seeded host, moved or not; the `config.v2` seed document on a directly seeded host, moved or not) and, on a moved host, the accepted successor root (accepted at `ocx config upgrade`, the consent point). An anchor is verified only when an anchored policy covers it; otherwise it is the trust-on-first-use anchor, shown as unverified (the owner put installer-borne signer identity out of scope). Verification runs top-down, so a delegator's verified status is known before its children.

**The seed keeps guarding the moved root.** A seed document's `[[trust.policy]]` delegates to the successor it names by the same rule, so an admin can require the next line to be signed from the seed. On any moved host the seed still counts as naming the current root: each refresh fetches the seed document first and applies its policy to the root whenever the policy's scope matches the root's reference; when that fetch fails, the last stored copy is used (the legacy snapshot; for a `config.v2` seed, the copy in `documents/` that `current.toml` names as `seed_config_digest`). Only the seed's policy for the root is read from that copy, none of its other keys. That policy is anchored (the seed is the anchor), so a root that fails it is refused and the last accepted chain stays; without such a policy the moved root is its own trust-on-first-use anchor. Reason: the admin's "the next line must be signed" must outlive the first fetch on both host kinds.

**A policy in the legacy payload is read by every 0.6.x host too.** A legacy seed delegates in today's `[[trust.policy]]` shape, so no new carrier is needed, and a 0.6.x host keeps the entry and folds it into its own package trust set `[S]`. Two rules follow for the admin, and the moving guide states both. The entry is scoped to the successor's repository, where no package lives, so it changes nothing a 0.6.x host verifies. And the entry must parse on 0.6.x: every signer carries `kind` (a signer without it fails the whole payload on every 0.6.x host with exit 65 `[S]`; `ocx config push` and `ocx config test` refuse it today, 78 `[E]`), and key material is inline (`key_pem`), because a key named by path is neutralised in a managed payload, as today.

Policies in chain documents fold into `Config.trust` for **package** verification only as § 7.2.3 allows: from the root and from verified documents. **[Superseded 2026-12-10: see the closing amendment.]**

#### 7.11.3 Decision per document (operator round only)

**One definition, used everywhere.** This record, the trust-class filter (§ 7.2.3), the coverage rule for `signatures = "required"` (below) and `LayerRole` (§ 9.4) use these three terms and no other:

- A policy is **applicable** to a document when it is a host-local policy or a delegated policy from a document that names this one directly (§ 7.11.2), and its scope matches the document's reference.
- A policy is **anchored** when it is a host-local policy, or a delegated policy whose declaring document is an anchor (§ 7.11.2) or is itself verified. "Covering policy" means an applicable, anchored policy.
- A document is **verified** when at least one covering policy exists and every applicable policy, anchored or not, passed for the digest computed from the received manifest bytes. Verification is a chain property: the authority that makes a document verified reaches it from the host-local tiers or an anchor through documents that are themselves verified, with no unverified link. A policy declared by an unverified non-anchor document can therefore never make anything verified, on any registry, however many hops down.

`verified_by` is recorded only for a verified document. The decision per document:

| Requirement for the document's registry | Covering policy | Unanchored applicable policy | Signature | Result |
|---|---|---|---|---|
| any | yes | any | valid for every applicable policy | accept, verified; record `verified_by` |
| any | yes | any | missing | refuse `document_signature_required` (81) |
| any | yes | any | present but invalid, or a wrong signer for an applicable policy | refuse `signature_invalid` (65) |
| `required` (host-local, or raised by any document naming it) | no | any | any | refuse `document_signature_required` (81) (owner decision) |
| `if_declared` (default) or `off` | no | yes | valid for every unanchored policy | accept **unverified** (no `verified_by`); `ocx config why` / `ocx patch why` show "unverified" |
| `if_declared` (default) or `off` | no | yes | missing | refuse `document_signature_required` (81): an added requirement still binds |
| `if_declared` (default) or `off` | no | yes | invalid, or a wrong signer | refuse `signature_invalid` (65) |
| `if_declared` (default) or `off` | no | no | any | accept unverified; shown as "unverified" |

Reason for the unverified row: an unverified base U (anyone who can move U's tag) could otherwise name a base V with `[[trust.policy]] scope = V, signers = [attacker]`, sign V and have V recorded verified, which would let V's package trust policy fold into `Config.trust` and replace a host-local policy for that scope (`resolve` keeps only the most specific scope). The bypass is a named unit test (§ 15.7).

A covering policy is the admin's explicit opt-in to require that signer for that scope, exactly as `if_declared` already means for packages; with no policy declared, nothing is required (owner: not required by default). Documents never take the index publisher round (they are in no index). `off` only disables the publisher round for packages, so for documents it behaves as `if_declared`. `--no-verify` and `OCX_NO_VERIFY` never apply to documents on a `required` registry (as `refuse_locked_opt_out` for packages). Verification binds the digest computed from the received manifest bytes; the digest recorded is the one verified. Verification examines at most 32 referrers per document digest.

#### 7.11.4 Companions

A companion is a package and keeps package semantics; this record changes none of them. It is verified by the pull hook when it is fetched `[S]` (`fetch_companion` → `pull_as` → `maybe_auto_verify_requested`) and a compose neither fetches nor verifies it again while a recorded pin and a local copy exist; an install or a pull revalidates it `[S]`. Two consequences for an admin, read from the code: on a registry with `signatures = "required"`, a companion for which no index declares publishers is refused with `publishers_required` (81) before any operator policy is consulted `[S]` (`decide_rounds`), so such a companion needs an index entry with publishers or a repository on a registry without the requirement; on an `if_declared` registry an operator `[[trust.policy]]` whose scope matches the companion enforces its signature. The owner's decision that `required` binds directly addressed artifacts is met for documents by § 7.11.3 and for companions by the refusal above.

#### 7.11.5 When verification runs, and what a policy edit does

Verification is a gate on what enters the host's accepted state, as package verification is a gate on install. It runs in exactly these places, each with the registry reachable or with the referrers an import carries:

| Where | What is verified | Recorded as |
|---|---|---|
| refresh (`config update`, the `apply` tick, `config upgrade`) | every config layer of the chain it resolves, changed or not, top-down | `verified_by` on the layer's entry in `current.toml` |
| `ocx patch sync`, the sync that follows a refresh, discovery at compose or install, a snapshot fetch by digest | every rule set they resolve, changed or not | `verified_by` in the pin |
| the successor offer, `config upgrade --check` | the candidate's chain | nothing (never persists) |
| `ocx import` | every carried rule set, from the carried referrers | `verified_by` in the pin |

A load reads each layer's role (§ 7.2.3) from `current.toml`, and a compose reads the pins. Neither verifies, and neither evaluates a policy. One rule covers every gate: **what passes is recorded, and what is refused changes nothing** — the command exits 81 or 65 and the accepted state stays as it was.

**One check at use.** Where signatures are `required` for a document's registry, a config layer or a rule-set pin without `verified_by` is not used. "Required" is the requirement § 7.11.3 computes: the invocation's host-local view sets it, or a document that names the target raises it. A chain with such a layer is not usable (§ 7.8.4). Such a pin does not count, so a composing command admits the source again when it may fetch and fails closed otherwise (§ 7.4.6). The check reads one setting and one recorded field; it evaluates no policy, verifies nothing and needs no network. It is the counterpart of the marker a package needs before installed content is served under a name whose index declares publishers `[S]` (`origin_gate_open`). Reason: the owner's rule is that `required` means a signature is required, and without the check a document accepted before the requirement existed would stay in use for as long as its refresh kept being refused.

Four consequences are decided, not accidental:

- **Every other host-local policy edit takes effect at the next refresh or sync.** A changed `[[trust.policy]]` or trust root does not re-judge documents the host already accepted; the next `ocx config update` verifies every layer again and then syncs every rule source (§ 7.9 step 7), and `ocx patch sync` does the second half alone. Reason: an operator policy added after a package was installed does not re-judge it either `[S]`, and a comparison of whole policies at load would tie host state to one binary's encoding of policy: two second-generation binaries on one home, or one upgrade that changes the encoding, would fail every command until a refresh.
- **A refused refresh or sync keeps the accepted state.** A new policy the accepted chain or an accepted rule set cannot satisfy therefore shows as a failing refresh or sync, never as a silently dropped managed tier or a silently missing patch; where signatures are `required`, what is kept without a recorded pass is not used. Dropping accepted state is explicit: `ocx config upgrade --revert` on a moved host, a reseed on a directly seeded one, and for a rule set removing its source or deleting its pin file (host state is derived, § 7.12.3).
- **A chain move does not re-judge pinned rule sets.** A rule set pinned under the previous chain's delegations stays pinned until a sync verifies its source under the new chain's; when that sync refuses it, the pin stays and the sync fails. When the new chain raises `required` for the source's registry, a pin without a recorded pass stops counting at once. A refresh and a sync therefore need no lock between them: every state their interleaving can leave is one a sync followed by a refresh leaves too.
- **Every invocation on one home shares the accepted state**, whatever its `--config` or `OCX_CONFIG` adds: a stricter per-invocation policy governs what that invocation fetches, a per-invocation `required` also stops that invocation from using what has no recorded pass, and a looser view admits what it accepts into the shared state (as for packages an invocation installs). A fleet puts document trust policy in a tier every invocation shares; the system tier is the one no other tier relaxes.

Residual, documented (§ 12.1): a signer or trust root revoked after acceptance stops new documents at the next refresh or sync; it does not evict accepted ones.

### 7.12 Host state

#### 7.12.1 Layout

| Path | Owner | Content | GC |
|---|---|---|---|
| `state/managed-config/{config.toml,snapshot.json,…}` | legacy path, unchanged | legacy snapshot | not walked (unchanged) |
| `state/config-chain/current.toml` | new | the pointer: the one file that says which chain is live (schema below) | not walked |
| `state/config-chain/documents/<algorithm>-<hex>.toml` | new | config document bytes as fetched, immutable, named by the **config-blob** digest; includes the last `config.v2` seed document on a moved, directly seeded host (§ 7.11.2) | pruned by refresh: keep digests named by the new or previous `current.toml` |
| a `lock_scoped` entry under `locks/`, scope `config-chain` | new | serialises refreshes (§ 7.9) | — |
| `blobs/<registry>/…` | existing | rule-set manifests and config blobs | rooted (below) |
| `state/patch-rule-sets/pins/<registry-slug>/<repository-path>/{tag.<tag>,digest.<algorithm>-<hex>}.json` | new | one rule-set pin per file (schema below) | not walked; a pin roots its blobs (below) |
| `state/patch-descriptors/**`, `state/patch-companions/**` | existing, **shape unchanged** (string → string) | version 1 descriptor state; companion pins, v1 and v2 | not walked |

Every state path is built from a parsed `Digest` (closed algorithm set, lowercase hex) and a parsed `OciIdentifier` (slug, repository path, tag), never from a raw string read from `current.toml` or a document. The pin directory of a repository comes from an `ocx_store::FileStructure` accessor beside `patch_descriptor_path` and `patch_companion_path`, with the same `slugify` and `repository_path` helpers `[S]`. No state lives outside these paths: a config layer's verification result is a field of its pointer entry, a rule set's a field of its pin. A 0.6.8 `ocx clean` leaves `state/config-chain/`, `state/patch-rule-sets/` and `locks/` alone `[E]`.

#### 7.12.2 `state/config-chain/current.toml`

```toml
schema_version = 1
ocx_version = "0.7.0"
resolved_at = "2026-12-04T10:00:00Z"
seed = "registry.corp/ocx/config:1"                  # effective seed this chain is bound to
seed_digest = "sha256:…"                             # omitted unless the seed reference is digest-pinned
root = "registry.corp/ocx/config-v2/leaf-ber:2"      # seed itself, or the accepted successor
root_version = "2.1.0"                               # omitted unless `ocx config update VERSION` chose it
moved = true
seed_config_digest = "sha256:…"                      # moved, directly seeded host only: the config.v2 seed document in documents/

[[config_layer]]                                     # load order: bases first, root last
reference = "registry.corp/ocx/config-v2/org:1"
manifest_digest = "sha256:…"                         # signature subject, source identity
config_digest = "sha256:…"                           # names the file in documents/
version = "1.4.0"                                    # manifest version annotation, omitted when absent
signer_identities = ["org-ci@corp.example"]          # omitted when the layer was accepted unverified (§ 7.11.3)
first_path = ["registry.corp/ocx/config-v2/leaf-ber:2", "registry.corp/ocx/config-v2/org:1"]
pinned_by = "registry.corp/ocx/config-v2/leaf-ber:2" # omitted unless an override acted
```

| Key | Meaning |
|---|---|
| `schema_version` | file format version; an unknown value reads as "no chain" (host state is derived and is not kept backward compatible) |
| `ocx_version` | OCX version that wrote it (diagnostics only) |
| `seed`, `seed_digest` | identity gate: the chain applies only while the effective seed has the same `registry/repository` and, when the seed is digest-pinned, the same digest (today's `snapshot_matches_source` rule) |
| `root`, `root_version`, `moved` | the chain root, an explicit version sync, and whether `ocx config upgrade` chose the root |
| `seed_config_digest` | on a moved, directly seeded host: the last stored `config.v2` seed document, whose policy for the root applies at every refresh (§ 7.11.2); kept by prune |
| `[[config_layer]]` | per config layer, in load order. `signer_identities` (the signer identities that satisfied the covering policies) decides the layer's role at load (§ 7.2.3). `requires` is not copied here: the loader reads it from each document's header (§ 7.8.4) |

#### 7.12.3 Rule-set pins and admission

One pin is one file, written by temporary file and rename, so it has its own commit point and needs no lock:

```json
{ "format": 1,
  "reference": "registry.corp/ocx/patches/org:1",
  "digest": "sha256:…",
  "version": "1.2.0",
  "verified_by": ["patch-ci@corp.example"] }
```

The file is `tag.<tag>.json` for a source written with a tag, and `digest.<algorithm>-<hex>.json` for a rule set admitted by digest (a source written with a digest, a version 3 snapshot entry, an import) or recorded by `ocx patch freeze` (§ 7.12.5). A reader accepts a pin only when its `format` is known and the file is the one it asked for: a tag pin's `reference` equals the reference looked up (two tags that differ only in case share a file name on some file systems), and a digest pin's `digest` equals the digest in its file name. Anything else reads as no pin. `version` and `verified_by` are omitted when absent, and `ocx patch why` shows both.

A rule set is **admitted** when a pin of its repository names its manifest digest. A pin counts for a compose unless signatures are `required` for the rule set's registry and the pin has no `verified_by` (§ 7.11.5). One function, `admit_rule_set`, fetches, verifies and pins a rule set, and is the only path that does: `ocx patch sync`, the sync that follows a refresh, discovery at compose or install, a snapshot fetch by digest and `ocx import` all call it. It runs, in order:

1. Resolve: GET the manifest by the written reference (≤ 64 KiB) and compute its digest from the received bytes. A digest lookup (snapshot, import, a digest-written source) reads through the blob lookup order instead (home, blob directories, blob cache, network).
2. Check the manifest shape (§ 7.1.2).
3. Verify under the host-local view plus the live chain's delegations (§ 7.11), with referrers from the registry, or from the blob lookup when nothing may be fetched (`ocx import`, or an offline command that finds a snapshot's rule set in a blob directory).
4. Fetch the config blob (declared size ≤ 1 MiB checked first, digest checked after) and read it: a blob that is not UTF-8 TOML or exceeds a cap of § 7.3.2 is refused (`rule_set_invalid`, 65). Everything else a reader does not understand becomes a cannot-evaluate mark (§ 7.4.3), so a pinned rule set always reads.
5. Write the two blobs, then the pin: the commit point. A rule set that is refused at any step is never pinned.

`ocx patch sync` in the v2 world runs this for every source of the folded configuration, changed or not, then resolves companions as today. It attempts every source, keeps the last pin of a source that fails, reports each source in `--format json` (with `unsupported_rules[]`, § 7.4.5; a failed source's row carries `reason`, the rendered error chain, and `detail`, the `error.detail` slug of § 9.7 that an error document would give for the same failure, so a program branches on the slug and not on the text) and exits with the code of the first failure: 75 or 69 when the registry cannot be reached, 79 when it does not serve the reference, 81 or 65 when the rule set is refused. `--offline` is refused as today (81 `offline_mode` `[S]`). The syncs that run without being asked (after a refresh, in the tick) only warn.

Discovery at compose or install, as v1 probes a descriptor it never looked for `[S]`: a source without a pin that counts is admitted first when the command may use the network; a source with one is never re-resolved by a compose. A pin whose blob is missing or does not hash to its name is repaired by fetching that digest again, without resolving the tag and without verifying again (the digest was verified when it was pinned); offline, compose fails closed (§ 7.4.6).

Pin files are never removed automatically; version 1 state files are not deleted either `[S]`. Unlike a version 1 entry on a tier that is not required, a pin also stays when its registry stops serving the reference: a named source that vanished is an error (79 `document_not_found` at sync), not a reason to compose without it. Removing one by hand is the supported way to drop an accepted rule set (§ 7.11.5); the next sync or compose admits the source again under the policy then in force.

#### 7.12.4 Garbage collection

- Roots added by `ocx clean`: the manifest digest of every `tag.*` pin, of every `digest.*` pin the cleaning invocation's folded configuration or active snapshot names, and of every version 3 snapshot entry; with each manifest, the config blob it references.
- Companions: every companion that any rule of a rooted rule set names, at the digest its companion pin records, plus the active snapshot's `companions`, as today. This over-roots on purpose: clean then needs no matcher, no facts and no Starlark, and it can never collect a companion an installed base still needs. A rooted rule set that cannot be read (its blob is missing or does not hash) → `CollectedRoots::RetainAll` with a warning that names `ocx patch sync`.
- An unreadable pin file → `CollectedRoots::RetainAll` (fail closed, as for an unreadable lock).
- A `digest.*` pin that nothing names roots nothing; its blobs are collected, and a later use fetches them again by digest. This matches descriptors only a snapshot names today.
- Every `tag.*` pin roots, whether or not the cleaning invocation's configuration names its source. Reason: the configuration a clean sees can be narrower than the home's (a `--config` overlay, an older second-generation binary that falls back to the legacy snapshot, a chain that is not usable at that moment), and a clean must not collect what another invocation composes offline. The price: a source that is no longer named keeps its rule set and the companions it names on disk until its pin file is deleted (§ 7.12.3); the storage page says so.
- Config documents are outside `blobs/` and are never collected by `ocx clean`.
- `ocx clean` takes no lock against pin writers, as its object collection takes none against descriptor writers or package installs today `[S]` (it locks only stale staging directories and the toolchain render). One window exists: a writer stored a rule set's blobs and has not yet written its pin. A clean in that window removes the blobs; the pin then names a missing blob, which is repaired as § 7.12.3 says. A 0.6.x `ocx clean` on the same home removes rule-set blobs the same way (no 0.6.x binary knows the pins `[E]`), with the same repair.

#### 7.12.5 `OCX_PATCH_SNAPSHOT` (`ocx patch freeze`)

| World at freeze | Written format | Content |
|---|---|---|
| v1 (descriptors) | **version 2**, as every 0.6.x reads it `[S]` | `companions`, `descriptors` (today) |
| v2 with no rule source | **version 2** with both maps empty and both keys written (0.6.x requires both `[S]`) | read back as a v1 world with no descriptors, which composes the same nothing |
| v2 with ≥ 1 pinned rule set | **version 3** | `companions`, `rule_sets` (ordered list, below) |
| v2 with a named rule source that has no pin | — | freeze fails `patch_source_unsynced` (78), remedy `ocx patch sync`; nothing is written |

```json
{ "version": 3,
  "companions": { "registry.corp/ocx/companions/temurin-cacerts:2": "sha256:…" },
  "rule_sets": [ { "source": "registry.corp/ocx/patches/org:1", "digest": "sha256:…" },
                 { "source": "registry.corp/ocx/patches/payments:1", "digest": "sha256:…" } ] }
```

The rule: version 3 if and only if at least one rule set is pinned. `rule_sets` keeps the full written source and the compose order, one entry per repository key (§ 7.2.2), so it can always represent the folded sources. `ocx patch freeze` prints the version and world it wrote, and its report carries `format_version`. A new binary reads 2 and 3, and the version decides the world while the snapshot is active (§ 7.13). A 0.6.x binary exits 65 on a version 3 file in every command that initialises a context `[E]`, so an environment that sets `OCX_PATCH_SNAPSHOT` to one is for new binaries only (R2).

`ocx patch freeze` also records every rule set it lists under a `digest.*` pin: a copy of the pin it froze, written through the `patch::admit` module with no fetch and no second verification. A later sync that moves the tag pin therefore leaves the frozen project's rule sets admitted.

Under a version 3 snapshot a compose uses exactly the listed rule sets, each of which must be admitted: a pin of the entry's repository names the entry's digest, either its `digest.*` pin or the `tag.*` pin of the entry's source. Blob presence alone is not admission, so a rule set an import refused cannot apply. A rule set that is not admitted is fetched by digest and admitted by an installing command (`ocx pull`, `ocx package install`), `ocx patch sync` or `ocx import`, as descriptors are today; when it is neither admitted nor fetchable, compose fails with `PatchError::SnapshotDescriptorMissing` (79, the existing slug, generalised to rule sets). A source the system tier names that is missing from `rule_sets` is refused (`patch_source_unsynced`, 78, "re-run `ocx patch freeze`"), mirroring the `no_patches` carve-out. Facts and outcomes are not pinned (owner decision; https://github.com/ocx-sh/ocx/issues/822). An unknown version exits 65 (`patch_snapshot_unsupported_version`), as today. The doc of `OCX_PATCH_SNAPSHOT` in `crates/ocx_env/src/vars.rs` names both versions.

#### 7.12.6 Export and import

`ocx export` walks the active snapshot: companions as packages (today), descriptors as blobs (today), and version 3 `rule_sets` as blobs (manifest and config blob), each with its signature referrers copied by the existing referrer export under the `--referrers` default (listed from the registry when the export runs and recorded as markers `[S]`). `ocx import` admits each rule set through `admit_rule_set` under the **receiving** host's policy, verifying from the carried referrers through the existing lookup-only source (`ReferrerSource::LookupOnly` `[S]`), so it needs no registry. A rule set the receiving policy refuses is not pinned: import fails with `document_signature_required` (81) or `signature_invalid` (65), and compose under that snapshot fails closed until the rule set is admitted. No config is exported (owner decision). `ocx vendor` is unchanged (https://github.com/ocx-sh/ocx/issues/822).

### 7.13 The patch world

Exactly one world applies per invocation: descriptors (v1) or rule sets (v2). The first row that holds decides:

| # | Condition | World | Reads |
|---|---|---|---|
| 1 | an active snapshot | version 2 → v1, version 3 → v2 | the snapshot only (exclusive, as today) |
| 2 | the system tier makes a locked patch statement: it names a rule source, or a version 1 registry with `required` not `false` (today's `system_locked`) | v2 when it names a rule source, else v1 | v2: the system tier's sources plus every source other tiers add. v1: the system tier's descriptors, exactly as today |
| 3 | otherwise the **nearest** tier that makes a patch statement decides, as for any other key | a `config.v2` chain, or a tier naming `patches.sources` → v2; a tier naming `patches.registry` → v1; a tier naming both → v2 | v2: the folded `patches.sources`. v1: the folded `[patches]` registry, exactly as today |

"Nearest" is today's fold order, read from the end: `--config`, `OCX_CONFIG`, the managed tier, `$OCX_HOME/config.toml`, user, system. `OCX_PATCHES` (the variable, or the value a parent passed down) is the farthest statement of all and is a v1 statement, as today: it is consulted only when no config tier makes one `[S]` (`Context::try_init`). When nothing makes a statement the world is v1 with nothing configured, which is today's behaviour. A `config.v2` chain always makes a statement, with an empty source list too: its documents cannot name a version 1 registry (§ 7.2.2), so a chain without sources is a v2 world with no rules.

The statements of the other world are ignored with one warning per invocation, and `ocx patch why` lists them with the tier that decided (`world`, `decided_by`, `ignored[]`). The decision is one fold over the tiers (`PatchConfig::merge` records the world beside the fields it already merges, § 9.4), so it has no second code path and is table-tested.

Reasons. Row 2 keeps today's promise that no other tier removes, relaxes or redirects a system-locked patch tier: without it, a user who runs `ocx config upgrade` would drop the locked descriptors. A machine admin moves such a host by naming `patches.sources` in the system tier, where a source is locked the same way (§ 7.2.2); a system tier that names both serves 0.6.x binaries (registry) and new ones (sources) on one machine. Row 3 is the precedence every other key already has, so it needs no rule of its own: a managed legacy line keeps its descriptors although a user file names a rule source (the managed tier is nearer), a `config.v2` chain replaces them when the host moves (owner: everything moves at once), and `--config` overrides either for one invocation, as it can redirect the managed `[patches]` registry today `[S]`. A moved host whose chain is not usable applies its legacy snapshot as the managed tier and is in the world that tier selects (§ 7.8.4).

**Children.** `OCX_PATCHES` stays a v1-only, caller-set variable: the exec-state policy carries the caller's value verbatim `[S]`, and both 0.6.x and the new binary require a string `registry` in it (`patches_from_env_in`; a copy without one in the exec state makes a 0.6.6 or later child drop the whole state). A new binary never writes `sources` or any v2 state into it. The v2 world reaches a child through the config tiers themselves: `--config` travels as `policy.config_path`, `OCX_CONFIG` and `$OCX_HOME` are inherited, so the child folds the same `patches.sources` and `[facts]` as its parent; the project opt-out and the package names a launcher matches on travel in the exec state's identity records, as today `[S]`. Two mixed-version cases are decided:

- A 0.6.x child of a new parent reads the same tiers, ignores `patches.sources` and `[facts]`, and composes only the descriptors its own tiers name (on a moved host, those of the legacy snapshot; otherwise usually none).
- A new child of a 0.6.0–0.6.5 parent receives an `OCX_PATCHES` that parent wrote from its own config `[S]`. By row 3 the child's own tiers decide first, so a host whose tiers select v2 composes rule sets in the child and descriptors in the parent.

Both give a parent and its child different patches on one host. The moving guide names them, and a test pins each (§ 15.9). They end when the 0.6.x binary leaves the host.

### 7.14 CLI surface

| Command | Grammar | Report (`schema_version` 1 unless noted) |
|---|---|---|
| `ocx config upgrade` | `[--check] [--revert]` | `ConfigUpgradeReport { schema_version, status: moved\|offered\|none\|blocked\|reverted\|not_moved, from?, to?, verified_by?[], reason?, config_layers?: [ConfigLayerOut] }` |
| `ocx config why` | `[KEY]` (dotted config key) | `ConfigWhyReport` below |
| `ocx config update` | unchanged: `[VERSION] [--check] [--pause <DURATION>] [--resume]` `[S]` | `ConfigUpdateData` gains optional `successor {status: offered\|blocked\|none, source?, reason?}`, `config_layers[] {reference, manifest_digest, version?, previous_version?, drift: unchanged\|moved\|unreachable\|new, blocked?}`, `rule_sets[]` (the `patch sync` shape), `legacy_refresh? {status: ok\|failed, reason?}`, `last_refreshed_at?` (additive) |
| `ocx config push` | adds `--legacy`, `--deny-notices` and the sign flags; `-p` only with `--legacy` | `PushReport` gains optional `kind: package\|config_v2\|patch_v2`, `tags_written[]`, `superseded_bases[] {base, successor}`, `requires_changed? {from?, to?}` (additive) |
| `ocx config test` | adds `--legacy` | gains `config_layers[] {reference, manifest_digest}`, `ignored_keys[] {key, reason}` (additive) |
| `ocx patch push` | `-i <ID> [--cascade] [sign flags] <FILE>`, or `--legacy (--global \| --base <BASE-ID>) [--registry <HOST/PATH>] <FILE>` | `PushReport` (shared shape) plus `lints[] {rule, message}`; `kind` is `patch_descriptor` for the second form |
| `ocx patch sync` | unchanged; `--offline` stays refused (81 `offline_mode` `[S]`) | gains `rule_sets[] {source, digest?, version?, status: pinned\|unchanged\|failed, verified_by?[], unsupported_rules[] {name, mark}, reason?, detail?}` (additive) |
| `ocx patch test` | `--base <BASE-ID> [--fact NAME=VALUE]… <FILE>`, or `--legacy --base <BASE-ID> [--registry <HOST/PATH>] <FILE>` (Amendment 2026-12-29) | gains `rules[]` (`RuleOut`, below) and `unannotated[]` (base identities with no version annotation) (additive) |
| `ocx patch why` | unchanged | gains `world: v1\|v2`, `decided_by` (a tier name or `snapshot`), `ignored[] {key, from}` (statements of the other world, § 7.13), `fallback?` (reason the configuration fell back, § 7.8.4), `rule_sets[] {source, digest, version?, verified_by?[], rules[]: RuleOut}`, `unannotated[]` (additive) |
| `ocx patch freeze` | unchanged | `format_version` reports 2 or 3; `world: v1\|v2` (additive) |
| `ocx package push` | adds `--no-default-annotations`; `--annotation` help changes | unchanged |
| `ocx package copy`, `ocx package install`, `ocx pull` on a document | — | refused `artifact_not_a_package` (65) |

Element shapes, all fields snake_case, unset optionals omitted (IC-04), enums open (IC-15):

- `ConfigLayerOut {reference, manifest_digest, version?, verified_by?[], pinned_by?, first_path[], unverified_keys[]}`.
- `ConfigWhyReport {schema_version, source_kind: legacy\|chain\|none, seed?, root?, moved?, fallback?, config_layers[]: ConfigLayerOut, deduplicated[] {repository, digest, paths[][]}, pins[] {repository, pinned_by, replaced_digest, replaced_in}, keys[] {key, value, from, shadowed[] {value, from}}, facts[] {name, value, from}, patch_sources[] {reference, from}, dropped_policies[] {scope, from}}`. `value` is the TOML inline rendering of the value as a string, so the schema stays inside the `ocx_sdkgen` subset; `from` is a config-layer reference or a tier name.
- `RuleOut {name, mode, outcome: matched\|not_matched\|excluded\|cannot_evaluate, deciding?: {list: when\|unless, index}, mark?, reason, packages[]}`. `outcome` and `mark` are the stable machine contract; `reason` is free text for humans, excluded from the contract.

The managed required gate (`enforce_required_snapshot` in `Context::try_init` `[S]`) already exempts every `Command::Config(_)`, so the new `config` sub-commands need no exemption change. `Command::Patch(_)` is not exempt: `ocx patch push` stays gated, for rule sets and descriptors alike (admin commands on a configured host). The gate keeps its place and its condition, with one addition: on a directly seeded host whose chain is not usable because `requires` is unmet, it exits 82 `config_requires_newer_ocx` instead of 78 (§ 7.8.4). A chain is either usable or not; there is no third state, and nothing runs between the load and the gate.

## 8. System design

### 8.1 C4 context

```
 ┌──────────────┐   push config.v2 / patch.v2 / packages / signatures   ┌───────────────────────┐
 │ Admin / CI    │ ─────────────────────────────────────────────────────► │ OCI registries (any)  │
 │ (org, unit)   │                                                       │  config lines, rule   │
 └──────────────┘                                                       │  sets, companions,    │
 ┌──────────────┐  installer sets OCX_MANAGED_CONFIG / config.toml seed  │  packages, referrers  │
 │ Provisioning │ ──────────────────────────┐                           └───────────▲───────────┘
 └──────────────┘                          ▼                                       │ refresh / sync / install
                                   ┌──────────────┐  exec / env / launchers        │ (explicit, network)
 ┌──────────────┐  ocx …           │  ocx (host)  │ ───────────────────────────────┘
 │ User / tool  │ ───────────────► │ $OCX_HOME    │
 └──────────────┘                  └──────────────┘
 ┌──────────────┐ mirror publishes packages through ocx_package::Publisher (default annotations)
 │ ocx-mirror   │ ──────────────────────────────────────────────────────────────► registries
 └──────────────┘
```

### 8.2 C4 containers (inside the `ocx` binary and `$OCX_HOME`)

| Container | Crates | Responsibility |
|---|---|---|
| CLI | `ocx_cli` | grammar, reports, exit codes, gate wiring (`RequiresGate` with the binary's version) |
| Config loader | `ocx_config` | fold tiers and decide the patch world; read `state/config-chain/` offline; legacy snapshot; facts; sources; header parse; pure chain resolver |
| Refresh and trust | `ocx_package_manager` (`tasks/config_chain.rs`, `tasks/document_trust.rs`) | fetch, resolve, gate, verify, persist, upgrade, offer |
| Patch engine | `ocx_package_manager` (`patch/rule_set.rs`, `patch/evaluate.rs`, `tasks/resolve.rs`, `tasks/patch_*`) | rule sets, admission and pins, matching, compose, sync, GC roots, snapshot, export/import |
| Matcher primitives | `ocx_script` (`version_spec.rs`, `matching.rs`) | version spec, matcher kinds, subject, outcome |
| Script matcher | `ocx_script` (`matcher.rs`) | Starlark predicate under budget |
| OCI documents | `ocx_oci` | media types, kind detection, document fetch, push, tag writer |
| Publisher | `ocx_package` (`publisher/`) | default annotations; document cascade publish |
| Host state | `$OCX_HOME/state/config-chain/`, `state/patch-rule-sets/`, `blobs/` | § 7.12 |

### 8.3 Components and data flow

**Refresh (`ocx config update` on a chain host)**

```
lock config-chain ─► read current.toml ─► TrustInputs::host_local ─► seed document (moved host)
  ─► GET root manifest, digest from bytes ─► fetch_document(config.v2) ─► parse header ─► loop:
     resolve_chain(root, lookup) ─ NeedFetch(refs) ─► fetch_document(ref) ─► lookup += …
     └─ Resolved(layers) ─► caps ─► RequiresGate over all layers
        ─► DocumentTrust per layer, top-down (host-local + delegated policy)
        ─► write documents (digest-named) ─► write current.toml (the one publish) ─► prune ─► unlock
        ─► sync rule sources (admit_rule_set per source, best effort)
```

**Command load (every command, offline, no lock)**

```
discover tiers ─► effective seed ─► read current.toml ─► identity gate (seed, seed_digest)
  ─► read documents by config digest, hash ─► header: RequiresGate per layer ─► parse
  ─► LayerRole from verified_by ─► required-signature check (§ 7.11.5) ─► trust-class filter (§ 7.2.3) ─► Config::merge in load order
  ─► fold overlay ─► facts (host-local last) ─► patches.sources (append) ─► patch world (§ 7.13)
  (chain not usable ─► moved host: legacy snapshot and a warning; direct seed: no managed tier ─► required gate)
```

**Compose (`ocx env`, `exec`, `launcher exec`, shim, activation)**

```
admitted packages ─► world? ─► v2: for each source: pin (or snapshot entry) ─► admitted?
      (no: admit when the command may fetch, else fail closed) ─► blob by digest, hashed ─► RuleSet (parsed once per invocation)
  ─► for each package × identity: MatchSubject{identifier, digest, annotations(manifest.json), facts}
  ─► evaluate rules (declarative, then scripts via MatcherScript) ─► RuleOutcome[]
  ─► companions (union, last-match position, strictest mode) ─► compose_companion (unchanged)
```

**Publish (`ocx patch push`)**: read authored TOML → validate → lints → set `api` → inline scripts (path-safe) → compile scripts → companion check → kind guard → `push_document` (blob + manifest by digest, version annotation) → sign (optional) → `cascade()` tags → `tag_manifest`.

**Sync (`ocx patch sync`)**: for each source in the folded config: `admit_rule_set` (resolve → shape → verify → read → blobs → pin) → then companions for matched installed bases (declarative matchers, script = yes; today's flow).

**Import (`ocx import`)**: `admit_rule_set` per carried rule set, from the export's blobs and referrers, under the receiving host's policy.

**Clean**: roots += `tag.*` pins + named `digest.*` pins + snapshot `rule_sets` + their config blobs + every companion a rooted rule set names; `RetainAll` on an unreadable pin or rooted rule set.

## 9. Component contracts

Signatures are contracts for stubs; names may be refined by the plan without changing behaviour. Every function listed is unit-testable without a registry unless marked async.

### 9.1 `ocx_util`

```rust
pub mod glob {
    /// Today's flat glob dialect, moved verbatim from `ocx_package_manager::patch::matcher`.
    pub fn glob_match(pattern: &str, text: &str) -> bool;
}
```

Contract: identical results to today's `glob_match` on its existing test table and on the PR-566 identifier forms (bare repository, `registry/repository`, with tag, with digest); `ocx_package_manager::patch::matcher` re-exports nothing (internal tier: rename in place). The dialect is non-standard (`*` spans `/`), so no glob library replaces it; it moves verbatim.

### 9.2 `ocx_oci`

```rust
pub const MEDIA_TYPE_CONFIG_V2: &str = "application/vnd.sh.ocx.config.v2";
pub const MEDIA_TYPE_CONFIG_V2_DOCUMENT: &str = "application/vnd.sh.ocx.config.v2+toml";
pub const MEDIA_TYPE_PATCH_V2: &str = "application/vnd.sh.ocx.patch.v2";
pub const MEDIA_TYPE_PATCH_V2_DOCUMENT: &str = "application/vnd.sh.ocx.patch.v2+toml";
// The empty descriptor reuses the existing `MEDIA_TYPE_OCI_EMPTY_CONFIG` (same string).
// `PATCH_MANIFEST_ARTIFACT_TYPE` and `PATCH_DESCRIPTOR_LAYER_MEDIA_TYPE` move here from
// `ocx_package_manager::patch::descriptor` (rename in place), so kind detection needs no upward edge.

pub enum DocumentKind { Config, Patch }
impl DocumentKind {
    pub fn artifact_type(self) -> &'static str;
    pub fn document_media_type(self) -> &'static str;
}
pub enum ArtifactKind { Package, Document(DocumentKind), LegacyPatchDescriptor, Other(String) }
pub fn artifact_kind(manifest: &Manifest) -> ArtifactKind;

pub struct FetchedDocument {
    pub manifest_digest: Digest,   // computed from the received bytes
    pub manifest_bytes: Vec<u8>,
    pub document_digest: Digest,   // the config-blob digest
    pub document_bytes: Vec<u8>,
    pub annotations: BTreeMap<String, String>,
}
pub struct DocumentLimits { pub max_manifest_bytes: u64, pub max_document_bytes: u64, pub max_annotations: usize }
impl Client {
    /// Size caps are product policy and come from the caller (`ocx_config` / `ocx_package_manager`).
    pub async fn fetch_document(&self, id: &OciIdentifier, kind: DocumentKind, addressing: ReadAddressing,
        limits: &DocumentLimits) -> Result<Option<FetchedDocument>, ClientError>; // None = tag or digest absent
    pub async fn push_document(&self, id: &OciIdentifier, kind: DocumentKind, document: &[u8],
        annotations: &BTreeMap<String, String>) -> Result<Digest, ClientError>; // by digest, no tag
    pub async fn tag_manifest(&self, id: &OciIdentifier, manifest_bytes: &[u8], tags: &[String])
        -> Result<(), ClientError>; // push_manifest_raw per tag, never an index
}
```

| Input | `fetch_document` result |
|---|---|
| image manifest, matching `artifactType`, 0 layers | `Ok(Some)` |
| as above, 1 empty-descriptor layer of size 2 | `Ok(Some)`; layer blob not fetched |
| `artifactType` absent, `config.mediaType` matching | `Ok(Some)` |
| image index | `Err(UnexpectedManifestType)` (existing) → `document_artifact_unexpected` |
| other `artifactType` | `Err(UnexpectedArtifactType)` (existing) |
| 1 layer of another media type | `Err(UnexpectedLayerMediaType)` (existing) |
| ≥ 2 layers | `Err(WrongLayerCount { count })` (existing) |
| manifest above `max_manifest_bytes`, config above `max_document_bytes` (declared or streamed), more than `max_annotations` | `Err(DocumentTooLarge)` (new) |
| config digest mismatch | `Err(DigestMismatch)` (existing, slug `digest_mismatch`, 65) |

### 9.3 `ocx_package`

```rust
pub mod publisher {
    pub enum ManifestAnnotations { Default, Off }
    pub struct PublishOptions { pub manifest_annotations: ManifestAnnotations, pub extra_manifest_annotations: BTreeMap<String, String> }
    pub fn default_manifest_annotations(primary_tag: &str) -> BTreeMap<String, String>;
    // Publisher::{stage, push, push_cascade, publish_cascade} take `&PublishOptions`.
    pub async fn publish_document_cascade(client: &Client, id: &OciIdentifier, kind: DocumentKind,
        document: &[u8], cascade: bool) -> Result<DocumentPublishOutcome, PublishError>; // tags_written in the outcome
}
```

`ocx_package` gains only the publisher items above (ecosystem tier: the mirror links them; `task satellite:verify`).

### 9.4 `ocx_config`

```rust
pub struct ConfigDocument { pub header: DocumentHeader, pub config: Config }
pub struct DocumentHeader {
    pub requires: Option<Requires>,
    pub extends: Vec<String>,
    pub successors: Vec<String>,
}
pub struct Requires { pub ocx: Option<String>, pub unknown_keys: Vec<String> }
/// Raw pre-pass for the frozen keys, then the typed `Config` parse with today's guards.
pub fn parse_config_document(bytes: &[u8], origin: DocumentOrigin) -> Result<ConfigDocument, ConfigDocumentError>;

pub trait RequiresGate {
    /// `Ok` when the running binary satisfies `requires`; unknown keys always refuse.
    fn check(&self, requires: &Requires) -> Result<(), GateRefusal>;
}

pub mod chain {
    pub struct GraphNode { pub repository: RepositoryKey, pub digest: Digest, pub extends: Vec<String>, pub bytes: u64 }
    pub trait ChainLookup {
        fn digest_of(&self, reference: &str) -> Option<Digest>;
        fn node(&self, digest: &Digest) -> Option<&GraphNode>;
    }
    pub struct ChainCaps { pub max_documents: usize, pub max_visits: usize, pub max_total_bytes: u64 }
    pub enum ChainOutcome { Resolved(ChainResolution), NeedFetch(BTreeSet<String>), Refused(ChainRefusal) }
    pub struct ChainResolution {
        pub layers: Vec<ResolvedLayer>,     // load order
        pub pins: Vec<PinRecord>,           // entries that acted as overrides
        pub deduplicated: Vec<DiamondRecord>,
    }
    pub struct ResolvedLayer { pub reference: String, pub digest: Digest, pub first_path: Vec<String>, pub pinned_by: Option<String> }
    pub enum ChainRefusal {
        VersionConflict { repository: RepositoryKey, first: (Digest, Vec<String>), second: (Digest, Vec<String>), fix_site: String },
        Cycle { path: Vec<String> },
        TooManyDocuments { limit: usize },
        TooManyVisits { limit: usize },
        TooManyBytes { limit: u64 },
    }
    pub fn resolve_chain(root: &str, lookup: &impl ChainLookup, caps: &ChainCaps) -> ChainOutcome;
}

pub struct ChainState { /* current.toml, § 7.12.2 */ }
/// The one definition of the layout; `ocx_package_manager` (refresh) uses it too. No `ocx_store` accessor:
/// `ocx_config` cannot depend on `ocx_store`, and today's `state/managed-config/` path is owned here the same way.
pub struct ChainPaths { /* state/config-chain/{current.toml,documents/} */ }
impl ChainPaths {
    pub fn for_home(ocx_home: &Path) -> Self;
    pub fn root(&self) -> &Path;                 // the directory the refresh lock is keyed on
    pub fn pointer(&self) -> PathBuf;
    pub fn document(&self, config_digest: &Digest) -> PathBuf;
}
pub struct StoredChain { pub state: ChainState, pub documents: Vec<(Digest, Vec<u8>)> } // load order, each hashed
/// Lock-free read with the one retry of § 7.9. `Ok(None)` when no pointer exists.
pub fn read_chain(paths: &ChainPaths) -> Result<Option<StoredChain>, ChainUnusable>;
/// Refresh side (blocking; callers wrap in `spawn_blocking`). `write_document` and `write_pointer` each publish by
/// temporary file and rename; `write_pointer` is the commit point. `prune` is best effort.
pub fn write_document(paths: &ChainPaths, config_digest: &Digest, bytes: &[u8]) -> Result<(), ChainStateError>;
pub fn write_pointer(paths: &ChainPaths, state: &ChainState) -> Result<(), ChainStateError>;
pub fn prune_documents(paths: &ChainPaths, keep: &BTreeSet<Digest>);
pub fn remove_chain(paths: &ChainPaths) -> Result<(), ChainStateError>; // `upgrade --revert`: pointer first, then documents

/// Why a stored chain does not apply (§ 7.8.4). `SeedMismatch` reads as today's `ManagedSnapshotState::Unmatched`.
pub enum ChainUnusable {
    PointerUnreadable, UnknownFormat { format: u32 }, SeedMismatch,
    DocumentUnreadable { config_digest: Digest },
    RequiresUnmet { reference: String, refusal: GateRefusal },
    SignatureRequired { reference: String },   // a layer without `verified_by` where signatures are `required` (§ 7.11.5)
}
/// § 7.11.3 and § 7.11.5, pure: signatures are `required` for `registry` by the host-local view, or by a document
/// that names the target. One function for the refresh, the load and the compose.
pub fn signature_required(registry: &str, host_local: &Config, namers: &[&Config]) -> bool;

/// Pure: given a layer's document and its role, applies § 7.2.3 before the merge. `lower` is the host-local
/// tiers plus every layer folded before this one (the measure for "raises the effective setting").
pub fn filter_trust_class(layer: ConfigDocument, role: LayerRole, lower: &Config) -> (Config, Vec<DroppedKey>);
/// `Root` is the anchor (seed or accepted successor); the other two follow `verified_by` on the layer's entry in
/// `current.toml`, under the one definition of "verified" (§ 7.11.3).
pub enum LayerRole { Root, VerifiedBase, UnverifiedBase }

pub mod patch {
    pub enum PatchWorld { V1, V2 }
    pub struct PatchWorldDecision { pub world: PatchWorld, pub decided_by: String, pub ignored: Vec<IgnoredPatchStatement> }
    /// § 7.13, pure. `PatchConfig` gains `sources: Vec<String>` and, set only by the fold (`#[serde(skip)]`), the
    /// world its nearest statement selected; `PatchConfig::merge` implements rows 2 and 3 and the loader marks a
    /// `config.v2` chain as a v2 statement before folding it. `env_statement` is `OCX_PATCHES` or the value a
    /// parent passed down; `snapshot_version` is row 1.
    pub fn patch_world(folded: Option<&PatchConfig>, env_statement: bool, snapshot_version: Option<u32>) -> PatchWorldDecision;
}

pub mod terminal { pub fn escape_for_terminal(raw: &str) -> Cow<'_, str>; } // today `pub(crate)` in a private module
// Loader: `ConfigInputs` gains `requires_gate: &dyn RequiresGate` (no default, so every caller states one).
// `LoadedConfig` gains `chain: Option<LoadedChain>` (config layers with their origins for `config why`) and
// `chain_unusable: Option<ChainUnusable>` (the fallback reason, read by the warning, the required gate and
// `config why`). Today's `LoadedConfig::local_only` is the host-local view `TrustInputs::host_local` is built from.
// The managed guards `guard_managed_sigstore_trust`, `guard_managed_index_signing` and `guard_managed_shell_consent` **[Superseded 2026-12-10: see the closing amendment.]**
// take `pinned: bool` (the layer's `pinned_path`, § 7.2.2) instead of reading `source.digest()`; for the legacy
// payload the flag is `seed.digest().is_some()`, which keeps today's behaviour.
```

Load decision for the managed-tier slot, in order: a usable chain applies; otherwise the seed's legacy snapshot applies when the host holds one that matches the seed (today's identity gate), with the fallback warning when a chain was stored; otherwise there is no managed tier. The rule needs no field of an unreadable pointer: a legacy-seeded host holds a legacy snapshot, and a directly seeded host cannot (a 0.6.x or legacy fetch of a `config.v2` seed writes none `[E]`).

### 9.5 `ocx_script`

```rust
pub mod version_spec {
    pub struct VersionSpec { /* entries */ }
    pub enum SpecError { Empty, InvalidEntry { entry: String, reason: String } }
    impl VersionSpec {
        pub fn parse<'a>(entries: impl IntoIterator<Item = &'a str>) -> Result<Self, SpecError>;
        /// § 7.5.2. The one comparison: version matchers and the `requires` gate both call it.
        pub fn admits(&self, candidate: &ocx_package::Version) -> SpecVerdict;
    }
    pub struct SpecVerdict { pub admitted: bool, pub reason: String }
    /// The matcher-owned order on stated components (§ 7.5.2 step 4); never `Version::cmp`.
    pub fn compare_stated(candidate: &ocx_package::Version, bound: &ocx_package::Version) -> std::cmp::Ordering;
    /// § 7.5.2 step 1: `Version::parse` plus the refusal of a major, minor or patch beyond `u32`.
    pub fn parse_candidate(text: &str) -> Option<ocx_package::Version>;
}

pub mod matching {
    pub struct MatchSubject {
        pub identifier: String,                    // registry/repository
        pub digest: Digest,                        // platform manifest digest
        pub annotations: AnnotationView,           // § 7.4.1: readable / unavailable; per-key oversize marked
        pub facts: BTreeMap<String, String>,
    }
    pub enum Field { PackageIdentifier, PackageDigest, Annotation(String), Fact(String) }
    pub enum Kind { Literal, Glob, Version, Present }
    pub enum Unevaluable { UnknownKind, UnknownField, UnknownParameter, UnsupportedApi,
                           InvalidValue, SubjectIncomplete, ScriptError, ScriptBudget, ScriptReturn }
    pub struct Verdict { pub matched: bool, pub reason: String, pub unevaluable: Option<Unevaluable> }
    pub fn parse_field(text: &str) -> Result<Field, Unevaluable>;
    pub fn evaluate_matcher(field: &Field, kind: Kind, values: &[String], subject: &MatchSubject) -> Verdict;
    /// Escape per § 12.6 (`ocx_config::terminal::escape_for_terminal`), then truncate on a char boundary.
    pub fn render_reason(raw: &str, max_bytes: usize) -> String;
}

pub struct MatcherLimits { pub max_ticks: u64, pub max_callstack: usize, pub max_heap_bytes: usize }
impl Default for MatcherLimits { /* 100_000, 16, 8 MiB: design values, § 20.2 */ }
pub struct MatcherScript { /* frozen module */ }
pub enum MatcherCompileError { TooLarge, Parse(String), MissingMatch, WrongArity }
impl MatcherScript {
    pub fn compile(display_name: &str, source: &str) -> Result<Self, MatcherCompileError>;
    /// A fresh evaluator and the full limits for every call (§ 7.6); every failure the engine reports is a
    /// `Verdict` with an `Unevaluable` mark.
    pub fn evaluate(&self, subject: &matching::MatchSubject, limits: &MatcherLimits) -> matching::Verdict;
}
```

No `starlark` type crosses this API (the existing firewall test `no_starlark_import_outside_firewall` holds it `[S]`). The builtins `match_literal`, `match_glob`, `match_version` call `matching::evaluate_matcher` and `version_spec` in the same crate (parity by construction). `MatcherScript` uses `engine::dialect()`.

### 9.6 `ocx_package_manager`

```rust
pub mod patch::rule_set {
    pub enum Mode { Strict, Required, Optional }      // Ord: Optional < Required < Strict
    pub struct RuleSet { pub api: u32, pub rules: Vec<Rule> }
    pub struct Rule { pub name: String, pub mode: Mode, pub packages: Vec<PackageRef>, pub when: Vec<Matcher>, pub unless: Vec<Matcher> }
    pub enum Matcher {
        Declared { field: Field, kind: Kind, values: Vec<String> },
        Script { display_name: String, source: String },
        Invalid { mark: Unevaluable, detail: String },
    }
    /// Lenient read of a published document: unknown input becomes `Invalid`; only bytes that are not UTF-8 TOML
    /// or that exceed a cap of § 7.3.2 are an error.
    pub fn read_published(bytes: &[u8], supported_api: u32) -> Result<RuleSet, RuleSetError>;
    /// Strict authoring validation; returns published TOML bytes with scripts inlined and `api` set, plus lints.
    pub fn publish(authored: &[u8], base_dir: &Path) -> Result<(Vec<u8>, Vec<Lint>), RuleSetError>;
    /// Document-level marks, known without a subject (reported by `patch sync` and `patch why`).
    pub fn unsupported_rules(set: &RuleSet) -> Vec<(String, Unevaluable)>;
    /// Every companion any rule names (GC roots, § 7.12.4).
    pub fn named_companions(set: &RuleSet) -> BTreeSet<PackageRef>;
}
pub mod patch::evaluate {
    pub enum RuleOutcome { Matched, NotMatched { deciding: MatcherRef, reason: String }, Excluded { deciding: MatcherRef, reason: String },
                           CannotEvaluate { matcher: MatcherRef, mark: Unevaluable, reason: String } }
    pub enum ScriptPolicy { Run, CountAsYes } // compose runs scripts; the companion fetch of `patch sync` counts them as yes
    pub fn evaluate_rule(rule: &Rule, subject: &MatchSubject, scripts: &mut ScriptCache, policy: ScriptPolicy) -> RuleOutcome; // § 7.4.4
    pub struct CompanionDemand { pub companion: PackageRef, pub mode: Mode, pub position: (usize, usize, usize) }
    pub fn collect_demands(sets: &[LoadedRuleSet], subjects: &[MatchSubject], scripts: &mut ScriptCache, policy: ScriptPolicy)
        -> (Vec<CompanionDemand>, Vec<RuleReport>); // union, last-match position, strictest mode
}
pub mod patch::admit {
    // Paths: `ocx_store::FileStructure` gains `patch_rule_set_pins(&PackageRef) -> PathBuf`
    // (`state/patch-rule-sets/pins/<registry-slug>/<repository-path>/`) and `patch_rule_set_pins_root()` for the
    // GC walk, beside `patch_descriptor_path` and `patch_companion_path`.
    pub enum PinKey { Tag(String), Digest(Digest) }                       // the file name inside the repository's directory
    pub struct Pin { pub reference: String, pub digest: Digest, pub version: Option<String>, pub verified_by: Vec<String> }
    /// `None`: no file, an unknown `format`, or a file whose `reference` (tag key) or `digest` (digest key) is not the one asked for (§ 7.12.3).
    pub fn read_pin(store: &FileStructure, repository: &PackageRef, key: &PinKey) -> Result<Option<Pin>, PinError>;
    /// Every pin, for GC roots; an unreadable file is an error (the caller retains everything).
    pub fn all_pins(store: &FileStructure) -> Result<Vec<(PackageRef, PinKey, Pin)>, PinError>;
    /// Fetches, verifies and pins one rule set (§ 7.12.3). Takes no lock: the pin write is its commit point.
    pub async fn admit_rule_set(&self, source: AdmitSource /* Reference(String) | Digest { repository, digest } */,
        trust: &TrustInputs, delegations: &Delegations, referrers: ReferrerSource) -> Result<Pin, Error>;
    /// `ocx patch freeze` (§ 7.12.5): records an admitted rule set under its `digest.*` key. No fetch, no verification.
    pub fn pin_admitted_digest(store: &FileStructure, repository: &PackageRef, pin: &Pin) -> Result<(), PinError>;
    /// The repair of § 7.12.3: fetch a pinned digest whose blob is missing. No tag resolve, no verification, no pin write.
    pub async fn restore_pinned(&self, pin: &Pin) -> Result<(), Error>;
    // No other module writes a pin file (structural test, § 15.8).
}
pub mod patch::snapshot {
    // `PatchSnapshot` gains the version 3 form (`rule_sets: Vec<SnapshotRuleSet { source, digest }>`). The reader
    // accepts 2 and 3; `freeze` picks the version by § 7.12.5.
}
pub mod tasks::patch_sync {
    /// § 7.12.3 in the v2 world; the v1 world keeps today's body.
    pub async fn sync(&self, request: &SyncRequest) -> Result<SyncOutcome, Error>;
}
pub mod tasks::config_chain {
    /// `refresh_chain` and `upgrade` each take the refresh lock themselves (`ocx_util::fs::lock_scoped`, scope
    /// `config-chain`, keyed on `ChainPaths::root`), and neither calls the other. The tick passes its remaining
    /// deadline as the lock timeout and skips when the lock is not acquired.
    pub async fn refresh_chain(&self, request: RefreshRequest) -> Result<RefreshOutcome, Error>;
    pub async fn upgrade(&self, mode: UpgradeMode /* Move | Revert */) -> Result<UpgradeOutcome, Error>;
    /// Takes no lock and writes nothing: `config update --check`, `config upgrade --check`.
    pub async fn check_chain(&self) -> Result<CheckOutcome, Error>;
    /// Inner: the body of § 7.9 under a held lock. `refresh_chain` and `upgrade` call it.
    async fn refresh_locked(&self, lock: &LockedFile, request: &RefreshRequest) -> Result<RefreshOutcome, Error>;
    /// Inner, read-only (§ 7.8.2): called by the refresh body, `upgrade` and `check_chain`.
    async fn evaluate_successor(&self, root: &ChainRoot, deadline: Option<Instant>) -> Result<SuccessorOffer, Error>;
}
pub mod tasks::document_trust {
    /// Built from `LoadedConfig::local_only` only; a chain-provided `[sigstore]`, key, CA or mirror never reaches it.
    pub struct TrustInputs { /* policies, requirements, sigstore instances, keys, CA roots, insecure, mirrors */ }
    impl TrustInputs { pub fn host_local(config: &LoadedConfig) -> Self; }
    /// What the documents that name a target declare for it. `anchored`: the delegator is an anchor or verified
    /// (§ 7.11.3). `required`: one of them sets `signatures = "required"` for the target's registry.
    pub struct DelegatedPolicy { pub policy: CompiledPolicy, pub delegator: Digest, pub anchored: bool }
    pub struct Delegations { pub policies: Vec<DelegatedPolicy>, pub required: bool }
    pub enum DocumentTrustDecision {
        /// At least one covering (applicable, anchored) policy; every applicable policy listed, anchored or not.
        Covered { applicable: Vec<CompiledPolicy> },
        /// No covering policy; unanchored applicable policies still bind (§ 7.11.3 rows 5–7).
        Uncovered { unanchored: Vec<CompiledPolicy> },
        Refused(RefusalReason),
    }
    pub fn decide(target: &RepositoryKey, host_local: &TrustInputs, delegations: &Delegations) -> DocumentTrustDecision; // pure, § 7.11.3
    /// `Some` only for `Covered` with every policy passing; `Uncovered` never yields `Some`. `ReferrerSource` is
    /// the existing type of `tasks::auto_verify` (`Registry`, or `LookupOnly` for an import).
    pub async fn verify_document(&self, subject: &PinnedReference, decision: &DocumentTrustDecision, referrers: ReferrerSource)
        -> Result<Option<VerifiedBy>, Error>;
    pub async fn sign_document(&self, subject: &PinnedReference, options: &SignOptions) -> Result<SignReport, Error>;
}
// `requires_gate.rs`: built by `ocx_cli` from `app::version()` and passed to the loader as `&dyn RequiresGate`.
pub struct OcxRequiresGate { /* running version */ } // implements ocx_config::RequiresGate with VersionSpec::admits
```

`tasks::clean` gains the root walk of § 7.12.4. It runs whether or not a version 1 `[patches]` registry is configured: today `resolve_site_patch_roots` returns early without one `[S]`, and the new walk must not sit behind that return.

### 9.7 Error slugs and exit codes

| Slug | Code | Owning enum (file) | Raised when |
|---|---|---|---|
| `document_push_tag_invalid` | 64 | `DocumentPublishError` (`ocx_package/src/publisher/document.rs`) | a tag starting `__ocx.` |
| `config_push_platform_requires_legacy` | 64 | `DocumentPublishError` | a platform given to a config document push; drop it or push with `--legacy` |
| `version_invalid` (existing) | 65 | existing | `--cascade` with a primary tag that is not a version |
| `config_document_invalid` | 65 | `ConfigDocumentError` (`ocx_config/src/document.rs`) | not UTF-8 TOML; a legacy push with header keys; a `config.v2` push with a version 1 `[patches]` key; invalid header types (non-table `requires`, non-array `extends`); one repository twice in one `extends` |
| `config_chain_conflict` | 65 | `ChainRefusal` (`ocx_config/src/chain.rs`) | `VersionConflict`, `Cycle`, `TooMany*` (push and refresh) |
| `rule_set_invalid` | 65 | `RuleSetError` (`ocx_package_manager/src/patch/rule_set.rs`) | publish-time validation failure; at admission, a blob that is not UTF-8 TOML or exceeds a cap; a `strict` rule with `invalid_value` at compose |
| `document_artifact_unexpected` | 65 | `DocumentError` (`ocx_package_manager/src/tasks/config_chain.rs`) | wrong manifest kind, type or layers; a seed whose artifact kind changed (`config.v2` ↔ package) — "run `ocx config setup`" |
| `document_too_large` | 65 | `ClientError::DocumentTooLarge` (`ocx_oci/src/client/error.rs`) | manifest, document, annotation-count caps |
| `digest_mismatch` (existing) | 65 | `ClientError::DigestMismatch` | a config blob does not hash to its digest |
| `artifact_not_a_package` | 65 | `PackageErrorKind` (`ocx_package_manager/src/error.rs`) | `install`, `pull` or `package copy` of a document: raised where the pull path checks the artifact type today (`check_package_artifact_type` `[S]`, today `UnexpectedArtifactType`, 65), and by the `package copy` command before it calls the copier |
| `patch_rule_script_failed` | 65 | `PatchError` (`ocx_package_manager/src/patch/error.rs`) | `strict` rule cannot-evaluate with a script mark |
| `patch_subject_incomplete` | 65 | `PatchError` | `strict` rule cannot-evaluate with `subject_incomplete` |
| `signature_invalid` (existing) | 65 | existing | a signature that is present but invalid, or from a signer an applicable policy does not allow |
| `patch_snapshot_malformed` | 65 | `PatchError` | the patch snapshot file is truncated or malformed; re-run `ocx patch freeze` |
| `patch_source_unsynced` | 78 | `PatchError` | a source with no pin that counts (§ 7.12.3) that cannot be admitted now; a pinned rule set whose blob is missing and cannot be fetched; a version 3 snapshot that lacks a system-tier source; `ocx patch freeze` with a named source that has no pin |
| `document_not_found` | 79 | `DocumentError` | a config layer or a rule source whose tag or digest the registry does not serve (refresh, sync; a successor candidate the registry does not serve fails the command with exit 79, amended 2026-12-13); the seed keeps its existing slug `managed_config_source_not_found` |
| `patch_snapshot_descriptor_missing` (existing slug of `SnapshotDescriptorMissing`) | 79 | `PatchError` | a snapshot-pinned descriptor or rule set that is neither admitted nor fetchable |
| `document_signature_required` | 81 | `DocumentTrustError` (`ocx_package_manager/src/tasks/document_trust.rs`) | a `required` registry with no covering policy; an applicable policy and no signature |
| `document_push_tag_kind_conflict` | 81 | `DocumentPublishError` | kind guard |
| `document_push_tag_overwrite_refused` | 81 | `DocumentPublishError` | the registry refuses to overwrite an existing tag; push a new version, or move the rolling tags with the registry's own tooling and re-run the same push |
| `config_push_notice_denied` | 81 | `DocumentPublishError` | `--deny-notices` with a notice present |
| `config_requires_newer_ocx` | 82 | `ManagedConfigError` (`ocx_config/src/managed.rs`) | gate unmet at refresh; at load on a directly seeded host with a required managed tier; `config upgrade` with only blocked candidates |
| `patch_rule_unsupported` | 82 | `PatchError` | `strict` rule cannot-evaluate with an `unknown_*` or `unsupported_api` mark |

`ocx config upgrade` outcomes `none` and `not_moved` are report statuses with exit 0, not errors (§ 7.8.3); a successor that cannot be read or verified fails with the exit code of its cause (amended 2026-12-13). An unreachable registry keeps today's classification (75, or 69 for a certificate refusal `[S]`).

No new exit code (IC-22): every slug sits under an existing next-action code, and each slug's `summary` names the next action (for example "run `ocx patch sync`"). New variants are added only in the stub packages WP0a–WP0f (§ 18); a later work package that needs one re-opens the freeze as a named serial step.

## 10. Crate placement and new edges

| Change | Crate | Edge |
|---|---|---|
| `glob_match` moves | `ocx_util` (ecosystem) | none (domain-free primitive) |
| media types, `DocumentKind`, `ArtifactKind`, `fetch_document`, `push_document`, `tag_manifest`, `DocumentTooLarge`; the v1 patch constants moved in | `ocx_oci` (ecosystem) | none |
| default annotations, document cascade publish, `document_push_tag_invalid` | `ocx_package` (ecosystem) | none (already depends on `ocx_oci`) |
| config document, header pre-pass, chain resolver, chain state and `ChainPaths`, the lock-free chain read, trust-class filter, loader fold, facts, `patches.sources`, the patch-world fold, `RequiresGate`, the managed guards' `pinned` flag; `terminal::escape_for_terminal` becomes `pub` | `ocx_config` (ecosystem) | none (`ocx_trust` is already an allowed edge); reads `state/config-chain/` by path (no `ocx_store` edge, which the map forbids) |
| version spec, matcher kinds, subject, verdict, reason rendering, Starlark matcher | `ocx_script` (internal) | **new `ocx_script → ocx_package`** (for `Version`). Acyclic: `ocx_package` may depend on `ocx_launch`, `ocx_index`, `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_exit` and `ocx_env` only, none of which reaches `ocx_script` `[S]` (`scripts/crate_map.toml`). Placing the vocabulary here keeps it off the ecosystem surface (§ 6.8 D) and keeps parity by construction. |
| rule sets, evaluation, admission and pins, refresh, document trust, sync, GC, snapshot, export/import, `OcxRequiresGate` | `ocx_package_manager` (internal) | **new `ocx_package_manager → ocx_script`**: compose and sync evaluate matchers without `ocx_cli` in the call chain (§ 6.8). Acyclic: `ocx_script` may depend on `ocx_store`, `ocx_config`, `ocx_oci`, `ocx_util`, `ocx_console`, `ocx_env` and now `ocx_package`, none of which reaches `ocx_package_manager` `[S]`. |
| the pin path accessors (`patch_rule_set_pins`, `patch_rule_set_pins_root`) | `ocx_store` (internal) | none |
| commands, reports, exit registry | `ocx_cli` | none |
| document and rule-document schemas, reference page renderers | `ocx_schema` | none |

Both new edges change in the same commit in four places that a test compares: `scripts/crate_map.toml` (`ocx_package_manager += "ocx_script"`, `ocx_script += "ocx_package"`), the hand-kept `ADR_MAP` table in `crates/ocx_test_support/tests/workspace_structure.rs` (`crate_map_toml_matches_rust_table`), the "May depend on" rows of `crates/ocx_script/README.md` and `crates/ocx_package_manager/README.md` (compared against `ADR_MAP` by the same test file), and the `Cargo.toml` of both crates plus `Cargo.lock` and `MODULE.bazel.lock`. Both `BUILD.bazel` files take their dependencies from `all_crate_deps(...)` `[S]`, so they carry no list to edit (`bazel:build:drift` still compares). `ocx_config` gains no edge, and the version comparison it needs for `requires` arrives through the injected `RequiresGate`, because `ocx_script` already depends on `ocx_config`. Signing stays in `ocx_package_manager`.

Tier check. Both edges run from an internal crate to a crate of the same or a more stable tier, the direction the tier table allows. No ecosystem crate gains a dependency on an internal one, so the mirror, which links ecosystem crates only, never links `ocx_script` (`task satellite:verify` fails if it does). The Starlark family stays behind the existing firewall in `ocx_script`. One cost: `ocx_package_manager` now builds after the Starlark crates.

**Ecosystem lockstep.** `ocx_util`, `ocx_oci`, `ocx_config` and `ocx_package` change their public API, so `task satellite:verify` gates the whole change series, not only the publisher work package. The mirror (repository ocx-sh/ocx-mirror) gets **one** lockstep branch for the whole series, owned by the integration package WP13, after WP9, when every ecosystem change (WP0, WP1, WP3, WP4) has landed. `crates/ocx_config/src/ecosystem_api_pin.rs`, the compile-time pin of what the mirror links, is owned by WP3.

## 11. 0.6.x compatibility

Evidence. `[S]` rows were read in the source at the tags v0.6.0 to v0.6.8: the managed-config fetch, the snapshot reader and the config parser behave the same in the parts cited on all nine tags (their code text differs between tags), and the remaining rows were read at v0.6.0 and v0.6.8. `[E]` rows were run with the released 0.6.8 binary against zot and `registry:2`. No other 0.6.x binary was run during design; § 20.2 lists that as a plan-time check, and the acceptance tests of § 15.9 run a previous release.

### 11.1 Wire formats

| Format | What a 0.6.x binary reads | What it does | Why unaffected |
|---|---|---|---|
| Legacy managed-config package with `[[successor]]` | the flat `config.toml` from the first tar+gzip layer | parses it and ignores the unknown top-level array, with no log line `[S]` `[E]` | no `deny_unknown_fields` on `Config` at any tag (only on `[shell.consent]`) `[S]`; a legacy push refuses `extends` and `requires`, so a 0.6.x host never applies half a chain |
| Legacy payload with `[[trust.policy]]` for the successor | the same file | keeps the policy and applies it to package verification `[S]` | today's shape; the admin scopes it to the successor's repository (§ 7.11.2, R4) |
| `config.v2` artifact | only if a seed points at it | exit 65 "no tar+gzip layer", no seed written; a fresh host with `required = true` fails with 78 `[E]`; a host with a matching snapshot keeps working | separate tag line in a separate repository; the kind guard refuses a push onto a tag that holds a package; guide (R3) |
| `config.v2` at a tag a 0.6.x host already follows | the manifest at each refresh | `ocx config update` exits 65 and the snapshot stays `[E]`; the `notify` tick prints a drift notice, the `apply` tick logs the fetch error at debug level and keeps the snapshot `[S]` | kind guard, separate repository, guide (R8 covers a publisher that bypasses the guard) |
| v1 patch descriptor | `<registry>/global:__ocx.patch`, `<registry>/<path>:__ocx.patch` | as today | format and location unchanged; a new binary reads it only in the v1 world |
| `patch.v2` artifact | never: 0.6.x reads only `__ocx.patch` `[S]` | — | `ocx patch push` refuses `__ocx.*` tags; at `__ocx.patch` it would be 65 `UnexpectedArtifactType` under a `required` patch tier, the default, and a warning with no companions under `required = false` `[S]` |
| Platform manifest annotations | the manifest | installs and runs the package; nothing reads the annotations `[E]` (0.6.8; index and bare manifest) | the annotated push is a new digest; lock files pin digests |
| Signatures as referrers on document digests | never (documents are never fetched) | — | package referrers unchanged |
| Export directory with rule-set blobs | never | — | no `ocx export` or `ocx import` in 0.6.x `[S]` |
| `OCX_PATCHES` | the caller-set variable, or the exec-state `policy.patches` copy of it | as today | a new binary never writes v2 state into it; a value without a string `registry` fails a 0.6.x command that reads the variable with 78, and as the exec-state copy it makes a 0.6.6 or later child drop its whole exec state `[S]`, so the v2 world travels through the config tiers (§ 7.13) |
| `__OCX_ENV_STATE` written by a new parent (0.6.6 and later read it) | the exec-state payload | as today | this record adds no field and no enum variant to it; an unknown variant would make a 0.6.x child drop the whole payload `[S]` |
| `ocx.lock` | lock file | unchanged | no lock field is added |

### 11.2 Host state files

| File | 0.6.x reads | 0.6.x does | Why unaffected |
|---|---|---|---|
| `state/managed-config/config.toml`, `snapshot.json` | yes | as today | a new binary writes them exactly as today for a legacy seed, and keeps refreshing them on a moved host (§ 7.8.4) |
| `state/config-chain/**` | no | `ocx clean` leaves it alone `[E]` | 0.6.x removes only `state/projects/<key>/` `[S]` |
| `state/patch-rule-sets/**` | no | as above `[E]` | as above |
| the refresh lock under `locks/` | no | as above `[E]` | 0.6.x never writes the files it guards |
| `state/patch-companions/*.json` | yes (string → string) | reads pins | shape unchanged; v2 companion pins use the same files and shape. 0.6.0 to 0.6.3 compose only from the descriptor cache (`state/patch-descriptors/`), which a rule-set world does not write, so they compose nothing from a pin alone until `ocx patch sync`; 0.6.4 onward fetch an uncached descriptor on exec (`fetch_companion`, `498387fa`) `[S]`: read at `v0.6.3` and `v0.6.4`, not run; `test_previous_reads_companion_pins_written_by_new_binary` executes 0.6.5 and 0.6.8 only |
| `blobs/` rule-set manifests and config blobs | `ocx clean` lists them | **deletes them** (no 0.6.x root) `[E]` | residual risk R1 |
| Companion packages installed by v2 rules | `ocx clean` | **deletes them**: 0.6.x roots companions from its stored v1 descriptors, the recorded companion pins and the active snapshot, and with no `[patches]` registry it roots none `[S]` | residual risk R1 |
| `OCX_PATCH_SNAPSHOT` file, or the exec-state `policy.patch_snapshot_path` | when either names it | version 2: as today; version 3: exit 65 in every command that initialises a context `[E]` `[S]` | a new binary writes version 2 unless rule sets are pinned; the version 3 refusal is explicit, never a silent ignore (R2) |
| seed fence `[managed]` in `config.toml` | yes | as today | `ocx config upgrade` never rewrites it |
| `[facts]`, `patches.sources` in a shared local `config.toml` | the file | ignores both `[S]` | unknown keys; the 0.6.x binary stays in its v1 world (R5) |
| Package launchers a new binary installed (`launchers/<G>/`) | a 0.6.x `exec` of such a package | not changed by this record; governed by `adr_unified_launcher.md` | out of scope here; C1 is narrowed accordingly |

### 11.3 A new binary with only old configuration

| Surface | Behaviour |
|---|---|
| managed fetch and persist | identical code path and files |
| `[[successor]]` in the flat payload | the only addition: an offer notice and the `successor` JSON field |
| `extends`, `requires`, `[facts]`, `patches.sources` inside a legacy payload; `extends`, `requires`, `[[successor]]` inside a local `config.toml` | ignored, as 0.6.x does; no new stderr output (debug log; listed by `ocx config test`) |
| `[facts]`, `patches.sources` in a local `config.toml` | new keys; a host that sets neither behaves as today |
| patch world | v1 while no tier names a rule source and the managed tier is not a chain (§ 7.13): descriptors, glob, `required`, three-state discovery unchanged; `glob_match` moved verbatim and pinned by the PR-566 form table (§ 9.1) |
| `OCX_PATCHES` and the exec-state `policy.patches` | read and passed on exactly as today |
| `ocx patch freeze` | writes version 2 |
| `ocx config push` | **publishing changes**: default is `config.v2`; against a legacy line it fails loudly on the kind guard with a hint for `--legacy`. Consumption is unchanged. |
| `ocx package push` | writes the version annotation on the platform manifest (publishing behaviour; opt-out exists) |

### 11.4 Residual risks

| ID | Risk | Mitigation decided |
|---|---|---|
| R1 | A 0.6.x `ocx clean` on a home a new binary also uses deletes rule-set blobs and the companion packages v2 rules installed. | Config documents live outside `blobs/` and survive `[E]`. A pin whose blob is gone is repaired by digest when the next composing or installing command may fetch; otherwise compose fails closed (`patch_source_unsynced`, 78). A missing companion takes today's companion-unavailable path. Remedy `ocx patch sync` (online) or `ocx import` (air-gapped); both run, because recovery commands never compose. The moving guide says not to run a 0.6.x `ocx clean` on a shared home. Acceptance tests pin both halves. |
| R2 | A version 3 snapshot reaches a 0.6.x binary (a team with mixed binaries; a nested 0.6.x child under a new `ocx exec`, which inherits the variable or the exec-state path). | The child fails every context-initialising command with 65 and "re-run `ocx patch freeze`" `[E]`; version 3 is written only when rule sets are pinned; guide: freeze rule sets only when every binary in the process tree is new, and a project that wraps a 0.6.x tool keeps a v1 world. The new binary does not strip the variable for children (a new child must see the same pins). A test pins the nested failure. |
| R3 | An admin seeds a 0.6.x host with a `config.v2` reference. | 65 at fetch, no seed written; a fresh required host fails with 78 `[E]`; kind guard and guide. |
| R4 | The signer policy a legacy payload carries for its successor is read by every 0.6.x host: a signer without `kind` fails the whole payload there (65 `[S]`), and a scope wider than the successor's repository makes those hosts require that signer for packages. | `ocx config push --legacy` validates with the same parser, which refuses a signer without `kind` (78 `[E]`); the guide gives the scoped form; a previous-release test applies such a payload on a 0.6.x host. |
| R5 | A parent and a child of different generations compose different patches on one host (§ 7.13): a 0.6.x child of a new parent, a new child of a 0.6.0–0.6.5 parent, or a 0.6.x binary beside a new one on a host whose tiers select the v2 world. | Named in the guide; pinned by tests; the alternative (forwarding v2 state through `OCX_PATCHES`) breaks every 0.6.x child. A host that must give both binaries the same patches keeps a v1 world until the 0.6.x binary is gone. |
| R6 | A registry refuses zero-layer manifests or the `+toml` config media type. | zot 2.1.21 and 2.1.23 and `registry:2` 2.8.3 accept both `[E]`; hosted registries (GHCR, ECR, ACR, GAR, Harbor, Artifactory, Quay, Docker Hub) were not pushed to by any run of this change, so acceptance of an empty layer list there is unverified (§ 20.2 P1, plan DP-15). Verified instead: push and pull of zero-layer documents against zot (`test_config_v2.py`, `test_patch_rule_sets.py`) and `registry:2` (`test_config_upgrade.py::test_base_and_rule_source_on_a_second_registry_resolve`, `test_patch_rule_sets_signing.py::test_signed_rule_source_on_a_second_registry_resolves`), the writer unit test `push_document_writes_layers_key_as_empty_array`, and a reader that accepts a document with one empty layer (`fetch_document_empty_descriptor_layer_blob_never_fetched`, `test_zero_layer_and_empty_descriptor_documents_both_read`). Writers keep zero layers; if a registry refuses or rewrites the empty list, the fallback below applies. The reader already accepts the empty-descriptor layer, and the writer switch is the decided fallback (§ 7.1.2), with new digests for documents published after it. Incompatibility with plain GitLab registries is accepted (owner; https://github.com/ocx-sh/ocx/issues/480). |
| R7 | 0.6.0–0.6.3 glob semantics differ from 0.6.4+ for bare-repository rules `[S]`. | Pre-existing (PR 566), unchanged by this design. |
| R8 | A 0.6.x or unguarded publisher (`config push`, `package push --cascade`) pointed at a document tag wraps the document in an index; new hosts on that line then fail with `document_artifact_unexpected`. | The kind guard protects only new publishers. Guide: the document repository is write-protected from legacy pipelines by registry permissions; recovery is a re-push of the document. The reader does not unwrap an index (a single-manifest shape is the contract). |

## 12. Security

### 12.1 Threat table

| Threat (research_patch_system_v2_security.md) | Decision | Status |
|---|---|---|
| Rollback (a tag re-pointed to an older document) | followed, with a warning that names both versions (§ 12.3); a high-water mark was considered and not adopted (§ 6.9) | residual by decision; unchanged from the managed tier today |
| Freeze (a stale document served forever) | no `expires` key: the owner rejected dated behaviour ("logic bomb"); `ocx config update --check` reports drift per layer and `last_refreshed_at` for staleness alerts | residual, documented |
| Base, rule-source or successor registry compromise | every chain document carries the seed's power over the keys it sets (§ 7.2.3); an unverified non-root document cannot add package trust policy or lower verification settings; `ocx config why` marks keys from unverified non-root layers; signing bases plus a document policy narrows it | partly residual by design (an author who extends a base trusts it); documented |
| Delegation used as a grant, including laundering one hop down (an unverified base's policy making its child "verified") | one definition of verified (§ 7.11.3): only an anchored policy covers, on every registry, and a policy is anchored only when its delegator is an anchor or itself verified; an unanchored pass never sets `verified_by` | mitigated; named unit test |
| Verification inputs supplied by the chain | refresh, sync, discovery, offer and import read trust roots, keys, CA roots, `insecure`, requirements and the mirrors used for document and rule-set fetches from the host-local view only | mitigated |
| `signatures = "required"` set after a document was accepted unverified | a layer or pin without a recorded pass is not used where signatures are `required` (§ 7.11.5) | mitigated |
| A policy tightened in another way, or a signer or trust root revoked, after a document was accepted | verification gates what enters (§ 7.11.5): every refresh and sync verifies everything it resolves under the policy in force, and fails with 81 or 65 when the accepted state no longer passes; the accepted state stays until an admin drops it | residual by decision, and the behaviour an operator policy has for installed packages today |
| A half-finished refresh or sync; a file torn by a power loss | one commit point per unit (the pointer rename; the pin rename), immutable files named by their digest, and a hash check on every read (§ 7.9, § 7.12.3) | mitigated |
| SSRF through a registry only a document names | not guarded beyond today's managed tier. A guard was considered and not adopted: a chain document already routes package traffic through `[mirrors]`, so the guard would close part of a door that stays open; and it would refuse a second registry on a private address, the normal corporate case the owner decided is "just a normal case". Plain HTTP and routing for document fetches still come from host-local tiers only (§ 7.9) | residual, documented |
| The moved root's signing requirement lapsing after the move | on every moved host the seed document's policy for the root is applied at each refresh (the stored copy when the seed cannot be fetched) (§ 7.11.2) | mitigated |
| A rule set that stays at its last accepted digest because its source cannot be synced | by decision: a failed sync keeps the last pin; the sync's exit code, its report and `ocx patch why` show the state | residual, documented |
| Side channel: rule outcomes drive companion fetches, so a rule-set author's registry learns installed package identities and facts | accepted; the author is configured by the admin | residual, documented |
| Mix-and-match across rolling tags | each reference is resolved once per refresh, and the resolved closure is recorded in `current.toml` and published by one rename; rule-set pins are separate units by decision (§ 7.9) | mitigated for the chain |
| Arbitrary software via companions (CA, proxy, telemetry endpoints) | companions are literal in rules; signature policy available for rule sets and companions; `strict` posture | mitigated by policy (not required by default, owner decision) |
| Endless data | caps § 13.2; a config blob's declared size is checked before the fetch and its stream is capped; a document manifest is capped while it is read `[S]` | mitigated for blobs and document manifests |
| Slow retrieval | existing client timeouts; a failed refresh keeps the last accepted chain | mitigated |
| Unbounded fan-out (`extends`, sources, successors) | document, visit, byte, source and candidate caps; cycle refusal by repository on the path | mitigated |
| Unbounded host growth | `documents/` is pruned to two generations; one pin per source reference a host was ever given, each a few hundred bytes; a `tag.*` pin keeps its rule set (≤ 1 MiB) and the companions it names until the pin file is deleted, and rule sets only a `digest.*` pin names are collected by `ocx clean` (§ 7.12.4) | bounded by the references an admin configures; documented |
| Key compromise of a signer | scope policies by registry/repository prefix (existing); short-lived Sigstore certificates | as today |
| Self-vouching document | seed rule (§ 7.11.2) | mitigated |
| Scope widening by delegate | delegated document policy is limited to names the document references and adds requirements; coverage only from anchored policies (§ 7.11.3) | mitigated |
| Annotation steering and evasion | annotations decide only *whether* a rule applies; companions never come from annotation text; an unreadable subject is cannot-evaluate, never absent (§ 7.4.1); guide: security rules match on `package:identifier` and avoid publisher-controlled fields in `unless`; publish-time lint | partly residual: a publisher controls its own annotations (can omit the version to evade `when`, or add one to receive a companion's env); documented |
| Facts overridden by a lower-privilege tier | system-tier facts are locked (§ 7.2.2); `config why` shows the tier of each fact; guide: an `unless fact:` security rule relies only on system-tier facts | mitigated |
| Remote script DoS or information leak | per-call tick, heap and stack caps, ≤ 32 scripts per document; no I/O globals; reasons escaped and truncated; reasons never sent to telemetry; recovery commands never compose | allocation residual (§ 7.6) |
| Downgrade to the flat 0.6.x payload | a moved host applies the flat payload only by `--revert`, or as the warned fallback when its chain is not usable, which a refresh never produces for the binary that ran it (§ 7.8.4); a `config.v2` seed whose artifact kind changed to a package is refused ("source kind changed; run `ocx config setup`") | mitigated |
| Seed unverified (trust on first use) | verified when host-local policy covers the seed; otherwise TOFU, shown as "unverified" in `ocx config why` | residual by owner decision (installer identity out of scope) |
| Tag mutation between verify and use | every manifest is fetched with GET and its digest computed from the received bytes, verified, recorded and used; `Docker-Content-Digest` is never consulted | mitigated |
| Digest-pinned settings granted by a movable parent | pinned path from the host-local seed (§ 7.2.2) | mitigated | **[Superseded 2026-12-10: see the closing amendment.]**
| Unverified managed payload adds package trust policies (existing) | unchanged for the root (today's seed power), which on a moved host is the accepted successor; `ocx config upgrade` is the consent point and `--check` shows `verified_by`; a system-locked host policy governs alone | residual, pre-existing |

### 12.2 Attenuation (policy declared by a document)

1. A document's `[[trust.policy]]` entries apply to document verification only for targets the document names directly, and only when the entry's scope matches the target. One exception: on a moved host the seed document (the legacy payload, or the `config.v2` seed on a directly seeded host) counts as naming the current root (§ 7.11.2).
2. They are added to host-local policy; every applicable policy must pass.
3. They count as coverage, on every registry, only when anchored: the declaring document is an anchor or is itself verified (§ 7.11.3). Otherwise they only add a requirement, and passing it never makes the target verified (TUF delegation along a verified path, with no unverified link).
4. A document's `[registries.*] signatures = "required"` raises the requirement for the names it references only; a lower value never lowers a host-local requirement.
5. A document never covers itself.
6. Precedence inside host-local tiers stays `resolve_tiered` (most specific; system-locked alone).
7. For **package** verification, a non-root document's policies count only when it was verified (§ 7.2.3).

### 12.3 Downgrade warning

A refresh that resolves a reference to a manifest whose `org.opencontainers.image.version` annotation is lower than the one the previous pointer recorded for the same reference prints one warning ("`<reference>` moved from 1.4.0 to 1.3.9") and reports `previous_version`. `ocx patch sync` does the same against the pin's `version`. The two versions are compared with the order of § 7.5.2; when either is absent or not a version, nothing is compared. Nothing is refused: an admin who re-points a rolling tag to an older document means it, and `ocx config update VERSION` already names an older version on purpose.

A high-water mark that refuses a lower version was the previous revision's choice and is not adopted (§ 6.9). It blocks every host after an admin's own mistake (a mistyped far-future version needs a reset on each host), it is meaningful only when signatures are verified, which is not the default, and it can be added later without a wire change, because the annotation already sits inside the signed manifest bytes.

### 12.4 Starlark budget

§ 7.6. Hostile-script test set in § 15.6.

### 12.5 `signatures = "required"` for directly addressed artifacts

§ 7.11.3 (owner decision): on a `required` registry a `config.v2` or `patch.v2` artifact must be covered by a trust policy and pass; with no covering policy it is refused. `--no-verify` / `OCX_NO_VERIFY` never apply there. Companions keep package semantics (§ 7.11.4).

### 12.6 Output hygiene

Escape set: every `Cc` character (C0, DEL, C1 `U+0080`–`U+009F`) and the `Cf` characters that hide or reorder text (bidi controls, zero-width characters, BOM) — the set `ocx_config::terminal::escape_for_terminal` already implements, written as `\u{..}`. It applies to annotation keys and values, fact names and values, document-sourced strings in warnings and notices (unknown `requires` keys, unknown-key notices), rule names and reasons, and `ocx config why` values. A reference string printed in a notice is parsed to `OciIdentifier` first and printed in canonical form. Truncation happens after escaping, on a character boundary. Annotation text never reaches a companion name, an env value or a file path.

### 12.7 Verification inputs

§ 7.11.2: refresh, sync, discovery, offer and import read every verification input from the host-local view. `TrustInputs::host_local` is the contract, with a unit test that a chain-provided `[sigstore]` table, key, CA or mirror never reaches it.

## 13. Non-functional requirements

### 13.1 Latency (every command, launcher path included)

Every budget below is a design value. The plan measures it (§ 20.2); within budget nothing more is built, and above it the decided fallback of the last column applies.

| Path | Added work | Budget | Decided fallback |
|---|---|---|---|
| Config load | read `current.toml` and N documents, hash, parse, merge | ≤ 2 ms p95 added for N = 4 × 8 KiB on a Linux CI runner; measured on `ocx env` with chains of 1, 4 and 16 documents. Within: 0.72 / 0.87 ms added CPU p50 / p95 at N = 4 × 8 KiB (3.18 ms p95 at 16 documents) | a derived cache `state/config-chain/composed/<key>.toml` holding the merged managed-tier `Config`, where the key hashes the pointer bytes, the host-local tier files the trust-class filter reads and a composer generation; the load that composed writes it by temporary file and rename, a load reads it only when the key matches, and the refresh prunes it with `documents/`. It is never part of the commit |
| Rule-set read | per source one pin file and one blob, hashed and parsed once per invocation; total ≤ 4 MiB (§ 13.2) | ≤ 3 ms p95 on `launcher exec` and on the per-prompt `ocx self activate --reconcile` path for up to 512 rules across the sources (a typical set holds tens). Over: 3.84 / 4.06 ms added CPU p95 at 2 × 256 rules, 3.95 / 4.16 ms at 4 × 128 and 7.26 / 7.49 ms at the 4 × 256 caps. Amendment A below sets the budget that binds | built: admission writes a stored compiled form (`state/patch-rule-sets/parsed/<algo>-<hex>.bin`, a SHA-256 checksum then a postcard payload of the compiled matcher plans, tagged with the matcher generation and the document digest); compose reads it when both match and parses the TOML otherwise |
| Declarative matching | O(rules × matchers × identities) | ≤ 1 ms p95 for 50 packages × 50 rules. Within: 0.22 ms per run in process without the index and 0.02 ms with it (release build); the process-level row cannot resolve 1 ms, its noise is about 3 ms | built: a per-rule-set field index (no format change) keyed by the literal prefix of each rule's first identifier matcher, used on verdict runs only; a randomised test proves it returns what evaluating every rule returns |
| Starlark matching | compile once per script per invocation; ≤ 100,000 ticks per call | ≤ 5 ms p95 added on `launcher exec` for a 10-rule set with 2 scripts. Within: 4.29 / 4.57 ms added CPU p50 / p95 | a persisted cache `state/patch-match-cache/` keyed by (rule set digest, rule index, matcher index, subject digest, matcher generation = OCX matcher-semantics revision + `starlark` version + `api` + `MatcherLimits`); cannot-evaluate results cached too |
| Annotation read | `manifest.json` read only when a rule set has an `annotation:*` matcher or a script | one file read per package | — |
| Cold start (fresh CI home, first `ocx config update`) | root + N documents + successor candidates + rule sets + referrers + companions | round trips ≤ 2 × (documents + rule sets) + one per referrer list; bytes ≤ caps of § 13.2 | none: measured in the acceptance suite (request count against zot); the guide states the count formula so admins size pull-rate limits |

**Measured (2026-12-05).** The `dist` build (fat LTO, `opt-level = "s"`, SHA-256 `3c1d005f…a7cf2`) of the feature head, on a 12-thread Ryzen 5 3600 at load average 2.7 to 3.3 (every row timed at or below the 3.0 limit at its start), 250 interleaved runs per variant after 3 discarded warm-up rounds, with an A/A control (noise at most 0.15 ms CPU p95). The harness is `test/manual/patch-latency/`; the tables, per-row load and the baseline with the stored form and the index reverted are in `evidence/patch_config_v2/p3_latency.md`. In process (`--release`): reading 512 rules from the stored form takes 1.7 ms against 6.8 ms parsing the TOML, 1,024 rules 3.2 ms against 13.5 ms; matching 50 × 50 takes 218 µs per run and 21 µs with the field index. No Linux CI-runner measurement exists yet.

**Amendment A (2026-12-05): the rule-set read budget.** Measured on the host above, not on a CI runner: added CPU p95 on `launcher exec` and on reconcile is 3.84 / 4.06 ms at 2 × 256 rules, 3.95 / 4.16 ms at 4 × 128 and 7.26 / 7.49 ms at 4 × 256 (the caps). Before the stored form and the index the same harness measured 4.22 / 4.13, 4.54 / 4.47 and 8.84 / 8.18 ms. The remainder stays because the stored form is only 1.7 ms of the 512-rule cost in process; the other 2 ms is spent outside it (pin and blob reads, digest checks, building the demand list) and no sampling profiler is usable on the host to split it. The field index cannot lower it for rules whose first identifier matcher has no literal prefix, and the measured rules have none. The budget it sets: ≤ 5 ms p95 added CPU for up to 512 rules and ≤ 8 ms at the 4 × 256 caps, on `launcher exec` and on reconcile; the 3 ms design value stays the target. A Linux CI-runner measurement must show both limits held: the `Patch Latency` job (`patch-latency` in `.github/workflows/deep-repo.yml`, which builds the `dist` binary and runs the committed harness with these limits and fails above them). A runner that exceeds them amends the numbers from that job's summary, not from this host. Amendment B holds the numbers at a reference machine speed.

**Amendment B (2026-12-05): the budget is held at a reference machine speed.** Two hosted-runner runs of the same binary differed. Run A: base CPU p50 6.41 ms (`launcher`) and 6.96 ms (`reconcile`), added p95 3.32 / 3.52 / 6.26 ms on `launcher` and 3.64 / 3.82 / 6.85 ms on `reconcile` at 2 × 256, 4 × 128 and 4 × 256; every limit held. Run B: base 9.00 and 9.54 ms, added p95 4.29 / 4.46 / 7.99 and 4.13 / 4.51 / 8.19 ms; `reconcile:4x256` failed at 8.19 ms against 8.00 ms. Run B's runner is about 1.4 times slower on the base case with no rule set, and the added cost grew less than the base did. An absolute limit on a machine of unknown speed measures the machine. The stated budget of Amendment A does not change. The gate holds it at the reference speed: the harness takes a reference base per row (`--reference-base ROW=MS`), and when the run's own base CPU p50 for the row is slower than the reference, each limit of the row is scaled by `base p50 / reference`. The factor never drops below 1, so a faster or equal machine is held to the stated numbers. The reference values are `launcher` 6.41 ms and `reconcile` 6.96 ms, the base figures of `verify-deep.yml` run 47491753329, the run in which the limits held on a hosted runner.

Matcher evaluation is synchronous CPU work; called from async code it runs through `spawn_blocking`.

### 13.2 Caps (in code, not configuration)

| Item | Cap |
|---|---|
| Config document | 64 KiB |
| Rule document (scripts inlined) | 1 MiB |
| Script source | 16 KiB |
| Documents in one chain | 64 (no depth limit beyond this; owner: no artificial depth restriction) |
| Total chain bytes | 2 MiB |
| Resolver visits | 4096 |
| Successor entries per document / documents fetched per offer | 8 / 64 |
| Rule sources after the fold | 64 |
| Total bytes of the rule sets one compose reads | 4 MiB (`ocx patch sync` reports a breach; compose refuses with `rule_set_invalid`, 65) |
| Document manifest / annotations per document manifest / referrers examined per document | 64 KiB / 64 / 32 |
| Rules per document / packages per rule / matchers per list / values per matcher / value length / script matchers per document | 256 / 64 / 32 / 256 / 512 B / 32 |
| Script budget per call of `match` | 100,000 ticks, 8 MiB heap, call stack 16 (design values, § 20.2) |
| Facts | 256 keys, value ≤ 1 KiB |
| Annotations per subject | value ≤ 4 KiB; > 256 keys is `subject_incomplete` for scripts (§ 7.4.1) |
| Reason text | 128 B (declarative), 256 B (script) |

### 13.3 Availability

| Situation | Behaviour |
|---|---|
| Refresh: root, base or successor candidate unreachable | the refresh fails (75, or 69 for a certificate refusal `[S]`) and the last accepted chain stays; a first-ever refresh leaves no chain, so the `required` gate decides (78) as today. Every base registry must be reachable: N registries multiply the failure chance, which the guide names |
| Refresh committed, a rule source cannot be synced | the chain is live; the source keeps its last pin or has none; a warning and a report entry. A compose admits a source without a pin when it may fetch and fails closed otherwise (78) |
| Sync: rule source unreachable | the last pin stays; exit 75 or 69 |
| Command offline | no network on a load, ever; a compose needs none once every source is pinned |
| Chain not usable at load | moved host → legacy snapshot with a warning; directly seeded host → no managed tier → `required` gate (§ 7.8.4) |
| Host-local policy edited | takes effect at the next refresh or sync (§ 7.11.5), and an offline host keeps working. The exception is `signatures = "required"` for a registry whose accepted documents have no recorded pass: they are not used until `ocx config update` or `ocx patch sync` verifies them, so an admin signs, lets hosts refresh, and requires last |
| Two configuration contexts on one home (different `OCX_CONFIG` or `--config`) | they share the accepted chain and the pins (§ 7.11.5); a rule source only one context names is pinned by that context's sync or first online compose |
| Mirrored or air-gapped hosts | the mirror must hold every config repository, rule-set repository, companion and their referrers; the `[mirrors]` entry for config and rule-set registries must sit in a host-local tier (§ 7.9); the guide carries the checklist, and `ocx config update --check` reports reachability per layer |

### 13.4 Operability

`ocx config why [KEY]`, `ocx patch why` (incl. `world`, `ignored[]`, `unannotated[]` and `fallback`), `ocx config update --check --format json` (per-layer drift and reachability, successor status, `last_refreshed_at`), `ocx patch sync --format json` (`unsupported_rules[]` per rule set), `ocx config upgrade --check`, `ocx config test`, `ocx patch test --fact`.

## 14. Migration, rollout and rollback

### 14.1 Admin steps

1. Publish with a new `ocx` (or a mirror on the new submodule): platform manifests get the version annotation. Backfill of already published versions: https://github.com/ocx-sh/ocx-mirror/issues/130. A re-push or backfill gives the version tag a new platform manifest digest: re-sign it, or pass `--no-default-annotations` for versions that are already signed or pinned (§ 7.10.4).
2. Translate each v1 descriptor into a rule document (`when` replaces the glob, version matchers replace tag globs; `present` guards an `unless` on an annotation); test with `ocx patch test --base BASE-ID [--fact …] FILE`, which lists unannotated bases; push with `ocx patch push` to a rule-set repository.
3. Write `config.v2` documents: an organisation base, unit layers, one leaf per environment; name rule sets in `patches.sources`; set `requires` if the leaf needs a minimum `ocx` (raise it on leaf lines before bases); `ocx config test`; `ocx config push` into a **separate repository** from the legacy line, write-protected from legacy pipelines (R8). Units that want to stage base changes extend a minor rolling tag (`org:1.4`) or a digest; a ring rollout is one leaf per ring that extends the base by digest, promoted by a push.
4. Optional: `--sign` on pushes; add `[[trust.policy]]` host-local or in the documents that name the signed artifacts. Security rules that use facts in `unless` rely on system-tier facts only. Set `signatures = "required"` for a registry only after its documents are signed and hosts have refreshed: from then on a host does not use a config layer or rule set it has not verified (§ 7.11.5).
5. On each legacy line, push a new version with `[[successor]]` naming that environment's leaf: `ocx config push --legacy` (everything else unchanged). To require the `config.v2` line to be signed, add a `[[trust.policy]]` in the same legacy payload, scoped to the successor's repository and with `kind` on every signer (R4); moved hosts keep applying it to their root at every refresh (§ 7.11.2). The same holds for a `config.v2` seed document that names a successor.
6. While 0.6.x hosts exist: keep the legacy line and the v1 descriptors; do not run a 0.6.x `ocx clean` on a shared home (R1); freeze rule sets only where every binary in the process tree is new (R2); expect a 0.6.x binary beside a new one to keep composing descriptors (R5).
7. CI with `OCX_MANAGED_CONFIG`: set the variable to the `config.v2` leaf (preferred), or add an `ocx config upgrade` step.
8. Mirrored or air-gapped fleets: place every config repository, rule-set repository and companion in the mirror, documents with an OCI tool that copies referrers (`oras cp -r`) or by pushing the file again with `--sign`, packages with `ocx package copy`. Put the `[mirrors]` entry for config and rule-set registries in a host-local tier written at provisioning; a chain document cannot route document fetches (§ 7.9).
9. Retire a legacy line only after its hosts are reseeded to the `config.v2` leaf (`ocx config setup --managed-config <leaf>`, or the provisioning variable). A moved host still reads its seed at every refresh (§ 7.8.4), so a removed legacy repository leaves it with a warning at each refresh and a fallback that no longer updates.

### 14.2 Host steps

Install the new binary (behaves as today) → `ocx config upgrade --check` → `ocx config upgrade` → `ocx config why`, `ocx patch why`.

### 14.3 Rollback

| Rollback | Steps |
|---|---|
| A moved host back to the flat line | `ocx config upgrade --revert` |
| A moved host back to a 0.6.x binary | nothing: the seed still names the legacy line and its snapshot is current |
| A directly seeded host back to 0.6.x | reseed: `ocx config setup --managed-config <legacy ref>` with the 0.6.x binary |
| A broken `config.v2` version (leaf or base) | re-point the rolling tag to the last good version (hosts follow it and print the downgrade warning, § 12.3), or publish a higher version with the last good content. A single host can pin its root with `ocx config update VERSION` |
| A broken rule set | the same on its rolling tag; hosts pick it up at their next sync |
| A host-local trust policy changed | takes effect at the next `ocx config update` and `ocx patch sync`; `signatures = "required"` also stops the use of unverified documents at once, and removing the setting restores it (§ 7.11.5) |
| Stop offering the successor | publish the legacy line without `[[successor]]`; moved hosts stay moved until `--revert` (no forced move) |
| Frozen projects | re-run `ocx patch freeze` with the binary the team uses |

## 15. Test strategy

Tiers: **U** = Rust unit (inline `#[cfg(test)]`, table-driven by hand, no new test crates), **A** = acceptance (`test/tests/`, zot registry, `ocx-previous`, sigstore stack where marked). Chain resolution and matching are primarily U (owner requirement). U tests that need a registry use the stub transport the `ocx_oci` client tests already use (`OciTransport` test implementation); every U test named below is registry-free otherwise. An acceptance test that needs a passing or a failing `requires` gate derives the bound from the version the binary under test reports, never from a literal.

| Group | Tier | Crate::module (U) | Acceptance module (A) | Work package |
|---|---|---|---|---|
| 15.1 chain | U | `ocx_config::chain` | — | WP3 |
| 15.2 cascade, rolling tags | U + A | `ocx_package::publisher::document`, `ocx_oci::client`, `ocx_package_manager::tasks::config_chain` | `test_config_v2.py`, `test_patch_rule_sets.py` | WP1, WP4, WP7, WP12 |
| 15.3 merge, facts, header, trust filter, loader, patch world | U | `ocx_config::{document, loader, chain_state, patch}` | — | WP3 |
| 15.4 successor, gate, upgrade, refresh | U + A | `ocx_package_manager::tasks::config_chain` | `test_config_upgrade.py` | WP7, WP12 |
| 15.5 matching, mode | U + A | `ocx_script::{version_spec, matching}`, `ocx_package_manager::patch::{rule_set, evaluate}` | `test_patch_rule_sets.py` | WP2, WP8, WP12 |
| 15.6 Starlark | U + A | `ocx_script::matcher` | `test_patch_matcher_script.py` | WP2, WP12 |
| 15.7 signing | U + A | `ocx_package_manager::tasks::document_trust` | `test_config_v2_signing.py`, `test_patch_rule_sets_signing.py` | WP6, WP12 |
| 15.8 pins, GC, freeze, export, import | U + A | `ocx_package_manager::{patch::admit, patch::snapshot, tasks::clean}` | `test_patch_v2_gc_freeze.py` | WP8, WP12 |
| 15.9 0.6.x | A | — | `test_compat_v06_config.py` (managed config, successor, seed, annotations), `test_compat_v06_patches.py` (descriptors, snapshots, clean, nested processes) | WP12 |
| 15.10 annotations, publishing | U + A | `ocx_package::publisher`, `ocx_package::info` | `test_package_push_annotations.py` | WP4, WP12 |
| 15.11 waves | A | — | a regression test lands in the module of its group above | WP15 |

### 15.1 Chain resolution (U, `ocx_config::chain`)

| Test | Asserts |
|---|---|
| `chain_linear_three_levels_loads_bases_first` | load order |
| `chain_extends_order_preserved_left_to_right` | order of siblings |
| `chain_owner_example_orders_d_a_b_c_e` | E→[A,B,C], A→D, C→D |
| `chain_diamond_same_digest_loads_once_at_first_position` | dedup and position |
| `chain_diamond_two_tags_same_digest_is_one_source` | identity = digest |
| `chain_diamond_different_digests_refused_naming_both_paths` | refusal content |
| `chain_refusal_names_nearest_common_ancestor_as_fix_site` | fix site |
| `chain_nested_diamonds_conflict_three_levels_below_root` | deep conflict |
| `chain_common_parent_pin_settles_conflict_below_it` | override |
| `chain_pin_applies_three_levels_below_pinning_ancestor` | subtree reach |
| `chain_pin_reaching_one_conflicting_path_still_refused` | owner edge case |
| `chain_two_ancestors_pin_same_repository_outermost_wins` | precedence |
| `chain_sibling_pins_conflict_refused_until_root_names_repository` | sibling pins |
| `chain_pinned_version_loads_its_own_bases_not_replaced_ones` | swapped `extends` |
| `chain_pinned_version_introducing_new_repository_resolves` | NeedFetch then resolve |
| `chain_pin_creating_cycle_refused` | cycle after swap |
| `chain_self_extend_refused` / `chain_cycle_through_other_tag_of_same_repository_refused` | cycles |
| `chain_pinned_source_position_is_first_seen_position` | position |
| `chain_two_tags_one_digest_with_and_without_pin` | owner edge case |
| `chain_digest_pinned_entry_digest_is_overridden_by_ancestor_pin` | an ancestor pin beats an entry's own `@digest` |
| `chain_digest_pinned_entry_without_ancestor_pin_conflicts_with_tag_resolved_sibling` | the converse: entry digest used, conflict refused |
| `chain_shared_base_under_two_pin_environments_refused` | R→[A,C], A→[B,D@1], C→[B,D@2], B→D@3 |
| `chain_pin_above_one_path_with_both_paths_below_it_settles` | inverse of the one-path case |
| `chain_unused_pin_is_ignored_and_reported` | a pin for a repository not in the graph |
| `chain_pin_entry_whose_tag_is_absent_reports_need_fetch_then_absent` | missing tag |
| `chain_unparsable_extends_entry_refused` | `config_document_invalid` |
| `chain_empty_extends_is_a_leaf` | empty list |
| `chain_duplicate_repository_in_one_list_refused` | parse refusal |
| `chain_same_repository_older_version_is_cycle` | `org:2` → `org:1` |
| `chain_root_repository_reappearing_is_cycle` | root on the path |
| `chain_lookup_missing_node_after_digest_reports_need_fetch` | stale lookup |
| `chain_digest_changes_between_fetch_rounds_uses_first_resolution` | a tag moving mid-refresh does not mix |
| `chain_order_independent_of_lookup_insertion_order` | determinism (all permutations of a 5-node fixture) |
| `chain_need_fetch_reports_missing_then_resolves` | fetch loop contract |
| `chain_ladder_of_twenty_diamonds_terminates_under_visit_cap` | memo, termination; memo hits counted |
| `chain_document_cap_and_byte_cap_refused` | caps, bytes from `GraphNode::bytes` |
| `chain_sixty_four_levels_deep_resolves` | no depth limit below the document cap |

### 15.2 Rolling tags and cascade (U unless marked)

U (`ocx_package`): table `document_cascade_matrix`, parametrised over `DocumentKind::{Config, Patch}` (both kinds run every row): release writes parent chain and `latest`; prerelease writes no rolling tags; prerelease with build writes parent prerelease only; blocked by a higher version; variant writes the variant name, not `latest`; `--cascade` with a primary tag that is not a version refused (`version_invalid`); a primary tag that is not a version, without `--cascade`, accepted with no version annotation; `__ocx.` tag refused. `package_cascade_unchanged_with_default_annotations` (package cascade after the `&PublishOptions` refactor).
U (`ocx_oci`, stub transport): `tag_manifest_never_creates_index`, `tag_writer_reports_tags_written_when_a_rolling_tag_fails`, `push_document_writes_layers_key_as_empty_array`.
U (`ocx_package_manager::tasks::config_chain`): `lower_version_followed_with_warning_and_previous_version_reported`, `downgrade_warning_skipped_when_either_version_absent`, `explicit_version_sync_recorded_as_root_version`.
A: `test_config_v2_rolling_tag_moves_and_host_follows`, `test_config_v2_base_tag_moves_without_leaf_push`, `test_config_v2_base_tag_moved_down_is_followed_with_warning`, `test_config_v2_root_pinned_with_update_version`, `test_rule_set_rolling_tag_moves_on_sync`, `test_refresh_seeing_two_tags_of_one_repository_at_different_digests_keeps_previous_chain`.

### 15.3 Merge, facts, sources, header, patch world (U, `ocx_config`)

`chain_merge_nearer_layer_wins_scalar`, `chain_merge_arrays_replace`, `chain_merge_trust_policy_appends`, `facts_host_local_tiers_win_over_config_layers`, `facts_system_tier_locked_against_user_and_config_flag`, `facts_invalid_entries_dropped_with_warning`, `patch_sources_append_one_per_repository_nearer_reference_wins`, `patch_sources_system_tier_repository_locked`, `legacy_payload_ignores_extends_requires_facts_sources_silently`, `local_config_header_keys_ignored_silently_and_listed_by_config_test`, `local_config_facts_and_sources_honoured`, `config_v2_legacy_patches_keys_ignored_at_load`, `header_prepass_reads_requires_when_rest_fails_typed_parse`, `requires_unknown_key_fails_gate`, `requires_absent_passes`, `managed_and_update_sections_stripped_per_document`, `digest_pinned_only_settings_require_pinned_path_from_host_seed`, `tag_addressed_parent_with_digest_pinned_child_is_not_pinned_path`, `override_pinned_path_follows_the_pinning_ancestor`, `pinned_path_true_when_any_determining_path_pinned`, `managed_guards_take_pinned_flag_not_source_digest` (a layer behind a tag with a digest-pinned seed keeps no pinned-only setting), table `trust_class_filter_matrix` (§ 7.2.3 rows × root / verified base / unverified base), `unverified_base_with_more_specific_package_policy_does_not_change_resolve_tiered`, `unverified_base_cannot_lower_signatures`, `unverified_sibling_cannot_undo_verified_base_raise`.

Loader (`ocx_config::loader`, WP3): `loader_moved_host_falls_back_to_legacy_snapshot_on_gate_failure_with_one_warning`, `loader_directly_seeded_gate_unmet_is_82_when_required`, `loader_chain_ignored_when_seed_identity_changes`, `loader_chain_ignored_when_seed_digest_changes`, `loader_unknown_pointer_format_reads_as_no_chain`, `loader_torn_pointer_or_document_never_applies_half_a_chain` (every truncation point of the pointer and of one document), `loader_retries_once_when_a_document_is_missing` (a prune between the pointer read and the document read), `loader_layer_role_follows_verified_by`, `loader_chain_not_usable_when_a_required_layer_has_no_verified_by`, `loader_required_from_invocation_config_refuses_unverified_layer`, `signature_required_from_host_local_view_or_a_naming_document`, `load_succeeds_while_refresh_lock_is_held`, `loader_reads_requires_from_document_header_not_pointer`.

Patch world (`ocx_config::patch`, WP3): table `patch_world_matrix` (every row of § 7.13 over the statements a tier can make: a locked and an unlocked version 1 registry, a rule source, both, and none, for the system, user, `$OCX_HOME`, managed (legacy payload, chain with sources, chain without), `OCX_CONFIG` and `--config` tiers, with and without `OCX_PATCHES`, under a version 2 snapshot, a version 3 snapshot and none), `patch_world_ignored_statements_reported_with_their_tier`, `system_locked_registry_survives_a_chain`, `system_tier_source_locks_the_v2_world`, `env_statement_decides_only_when_no_tier_does`.

### 15.4 Successor, gate, upgrade, refresh

U (`ocx_package_manager::tasks::config_chain`): `successor_first_passing_candidate_offered`, `successor_legacy_package_candidate_skipped`, `successor_unknown_kind_skipped`, `successor_requires_unmet_reported_blocked`, `successor_offer_does_not_follow_a_candidates_own_successor`, `successor_offer_stops_at_sixty_four_documents`, `successor_more_than_eight_entries_truncated_with_warning`, `successor_read_from_fetched_payload_never_from_persisted_snapshot`, `requires_on_base_applies_to_whole_chain`, `gate_admits_prerelease_and_development_build_of_the_bound`, `gate_unparseable_running_version_fails_closed`, table `upgrade_state_matrix` (every row of § 7.8.3), `upgrade_check_reports_candidate_verified_by`, `revert_removes_pointer_first_then_documents_and_keeps_pins`, `legacy_refresh_failure_does_not_fail_chain_refresh`, `moved_root_verified_under_stored_seed_policy_when_seed_fetch_fails`, `directly_seeded_moved_root_verified_under_stored_seed_policy`, `refresh_failure_before_commit_writes_nothing_to_chain_state` (a failure injected after each of steps 1 to 4), `refresh_crash_between_documents_and_pointer_leaves_previous_chain`, `refresh_never_trusts_registry_reported_digest` (stub transport answers a wrong `Docker-Content-Digest`), `refresh_absent_base_exits_79_and_keeps_chain`, `refresh_skips_config_blob_only_when_stored_document_hashes`, `second_refresh_waits_on_lock_and_tick_skips`, `apply_tick_refreshes_a_chain_that_is_not_usable`, `prune_keeps_previous_generation_documents`, `reader_holding_old_pointer_survives_one_refresh`, `document_and_rule_set_fetches_use_host_local_mirror_view`, `check_forms_write_nothing_and_take_no_lock`.
A: `test_update_prints_successor_notice_and_json_status`, `test_update_below_gate_prints_nothing_json_blocked`, `test_upgrade_moves_without_rewriting_seed`, `test_upgrade_check_never_persists`, `test_upgrade_revert_returns_to_flat_line`, `test_upgrade_revert_on_directly_seeded_host_refreshes_seed_chain`, `test_upgrade_env_seed_ci_flow`, `test_config_push_notices_and_deny_notices_flag` (superseded base, changed `requires`), `test_config_push_kind_guard_refuses_legacy_tag`, `test_config_push_legacy_package_refuses_extends`, `test_config_push_platform_flag_only_with_legacy_package`, `test_base_and_rule_source_on_a_second_registry_resolve` (zot and `registry:2` side by side), `test_update_with_unreachable_rule_source_keeps_chain_and_last_pin_and_warns`.

### 15.5 Matching and `mode`

U (`ocx_script::version_spec`): every row of § 7.5.3 as one named case in a table test `version_spec_vectors` (the version edge rows, incl. variant, build, padding, prerelease boundaries, whitespace, the `u32` overflow row and the `requires` rows), plus `natural_order_prerelease_and_build`, `variant_must_match`, `mixed_variant_range_invalid`, `candidate_padding`, `grammar_rejects_unlisted_operators`.
U (`ocx_script::matching`): table `matcher_kind_field_matrix` (each kind × each field: yes, no, absent, cannot-evaluate), `values_string_or_list_equivalent`, `empty_values_invalid`, `digest_only_literal`, `digest_non_sha256_algorithm_compared_bytewise`, `values_over_cap_invalid`, `unicode_and_case_in_annotation_values_compared_bytewise`, `glob_on_identifier_with_registry_port`, `present_and_version_on_package_fields_invalid`, `same_matcher_in_when_and_unless_excludes`, `annotation_value_over_cap_is_subject_incomplete`, `manifest_unavailable_is_subject_incomplete`, `padding_keys_cannot_push_out_referenced_key`, table `reason_escape_set` (C0, DEL, C1, bidi, zero-width, keys and values), `reason_truncated_on_char_boundary_after_escaping`.
U (`ocx_package_manager::patch`): table `rule_outcome_precedence` (all combinations of definite no / definite yes / cannot-evaluate in `when` and `unless`), `rule_outcome_independent_of_matcher_order`, `unknown_keys_scope_to_smallest_unit`, `unknown_mode_string_is_required_with_unknown_parameter`, `api_missing_zero_or_non_integer_invalid`, `api_above_supported_all_rules_cannot_evaluate_with_raw_modes`, table `mode_matrix` (§ 7.4.5) × table `mark_to_slug` (§ 7.4.3, every mark), `several_strict_failures_listed_first_decides_exit`, `strictest_mode_wins_across_rules`, `companion_applied_once_at_last_match_position`, `companion_order_by_source_rule_entry`, `rule_matches_under_any_identity`, `no_patches_skips_v2_except_system_sources`, table `unsynced_source_matrix` (no pin × may fetch / may not; blob missing × may fetch / may not; blob that does not hash), `unsupported_rules_reported_by_sync_and_why`, `sync_companion_fetch_counts_script_as_yes_and_runs_no_script`, `total_rule_set_bytes_over_cap_refused`, `publish_lint_unless_without_present_guard`, `publish_sets_api_and_refuses_lower_declared_api`.
A: `test_rule_matches_locked_install_offline_by_annotation`, `test_package_without_version_annotation_answers_no_with_reason`, `test_patch_why_shows_rule_outcomes_and_reasons` (stable `outcome` and `mark`), `test_patch_why_lists_unannotated_bases`, `test_patch_why_reports_world_and_ignored_statements`, `test_strict_rule_with_unknown_kind_fails_command_82`, `test_required_rule_with_unknown_kind_warns_and_skips_and_sync_reports_it`, `test_patch_world_v1_unchanged_without_sources`, `test_launcher_sees_same_facts_and_identities_as_exec`, `test_recovery_commands_run_while_rule_set_is_broken`.

### 15.6 Starlark (U, `ocx_script::matcher`; A smoke)

The limits are starlark-rust 0.14.2's own (`Evaluator::set_max_tick_count`, `set_max_callstack_size`, `set_max_heap_size` `[S]`). WP2's first commit proves each budget test red against a stub that returns `matched = true`, before the evaluator exists.

`parity_declarative_vectors_through_builtins` (every row of § 7.5.3 and the matcher matrix through `match_*`: identical `Verdict`), `script_and_declared_rule_same_outcome_same_inputs`, `infinite_loop_exhausts_tick_budget`, `budget_is_per_call` (the same subject evaluated alone and after a thousand other subjects gives one `Verdict`), `deep_recursion_exhausts_callstack`, `large_list_exceeds_heap`, `fail_is_cannot_evaluate`, `bool_return_is_script_return`, `unknown_ctx_attribute_is_error`, `load_statement_refused_at_compile`, `print_and_json_absent`, `match_missing_or_wrong_arity_refused`, `source_over_cap_refused`, `script_matchers_over_cap_refused`, `reason_truncated_and_escaped`, `script_with_more_than_256_annotation_keys_is_subject_incomplete`, `ctx_dicts_sorted`, `determinism_under_shuffled_ctx_insertion_order` (every permutation of a 5-key annotation map gives one `Verdict`; a planted unsorted iteration fails it), `parse_version_attributes`, `reference_script_tick_counts_golden`, `script_inlining_refuses_symlink_traversal_and_separators`, `compile_error_never_echoes_source_bytes`. A: `test_patch_script_rule_applies_companion`, `test_patch_push_inlines_script_source`.

### 15.7 Signing (A, key mode and sigstore stack; U for `document_trust::decide`)

U (`ocx_package_manager::tasks::document_trust`): table `document_trust_decision_matrix` (every row of § 7.11.3 × delegated policy absent / from an anchor / from a verified delegator / from an unverified delegator, on `required` and on `if_declared`; the row "`if_declared` × policy only from an unverified delegator × valid signature → accept, unverified" included), `child_signed_under_unverified_delegator_policy_is_unverified_base` (the laundering case: unverified U names V with a policy for the attacker, the attacker signs V; V gets no `verified_by`, its role is `UnverifiedBase`, and its `[[trust.policy]]` never reaches `Config.trust`), `verification_chain_has_no_unverified_link` (three hops: anchor → verified A → unverified B → C; C is unverified unless a host-local policy covers it), `unanchored_policy_still_binds_missing_signature_refused`, `moved_root_covered_by_legacy_payload_policy`, `trust_inputs_host_local_never_sees_chain_sigstore_key_ca_or_mirror`, `no_verify_never_applies_to_required_document`, `refused_rule_set_keeps_previous_pin`, `sync_verifies_an_unchanged_digest_again`.

A (the mode column says which signing mode each test runs; "both" runs key mode and the sigstore stack):

| Test | Mode |
|---|---|
| `test_signed_covered_config_layer_loads` | both |
| `test_signed_covered_rule_set_loads` | both |
| `test_tampered_layer_retagged_without_signature_refused` | both |
| `test_wrong_signer_refused` | both |
| `test_wrong_issuer_refused` | keyless |
| `test_signature_for_old_digest_after_retag_refused` | key |
| `test_unsigned_uncovered_loads_by_default_and_why_shows_unverified` | — |
| `test_unsigned_refused_under_signatures_required_without_policy` | — |
| `test_unsigned_refused_under_signatures_required_with_policy` | key |
| `test_root_declared_policy_verifies_rule_set` | key |
| `test_document_policy_cannot_cover_itself` | key |
| `test_delegated_policy_adds_to_host_local_policy` | key |
| `test_delegated_policy_wrong_signer_refused_though_host_policy_passes` | key |
| `test_unverified_base_policy_cannot_satisfy_required_for_named_document` | key |
| `test_delegated_policy_ignored_for_unnamed_repository` | key |
| `test_legacy_payload_policy_covers_successor` | key |
| `test_child_of_unverified_base_stays_unverified_under_its_policy` | key |
| `test_host_policy_tightened_takes_effect_at_next_update_and_sync` (load and compose are unchanged before; `config update` and `patch sync` then exit 81 and keep the chain and the pin) | key |
| `test_signatures_required_after_acceptance_stops_use_until_update_and_sync` (an unsigned chain and rule set accepted first; `required` set; commands fall back or fail closed; after signing, `config update` and `patch sync` restore them) | key |
| `test_deleting_a_pin_file_drops_the_accepted_rule_set` | key |
| `test_keyless_private_instance_without_trusted_root_refused_on_required` (substitutes the offline cold-cache case: `config update` and `patch sync` are refused offline before verification, so exit 81 for a cold public-instance cache is not reachable offline; the case pins the reachable gap, 78 `sigstore_trusted_root_missing`); the library mapping is pinned by `keyless_document_offline_without_trust_root_cache_exits_81_as_offline_mode`: offline with a cold public-instance cache, `verify_document` refuses with 81 `offline_mode` (the verifier's offline refusal), not `document_signature_required` | keyless |
| `test_moved_root_stays_verified_under_legacy_line_policy` | key |
| `test_directly_seeded_moved_root_stays_verified_under_seed_policy` | key |
| `test_document_signature_found_on_registry_without_referrers_api` (`registry:2`) | key |
| `test_companion_without_index_entry_on_required_registry_refused` (pins § 7.11.4) | key |

### 15.8 Pins, GC, freeze, export, import (A; U for roots and admission)

A: `test_clean_keeps_rule_set_blobs_named_by_pins`, `test_clean_keeps_companions_named_by_rooted_rule_sets`, `test_clean_collects_rule_set_only_an_unnamed_digest_pin_names`, `test_clean_unreadable_pin_retains_all`, `test_clean_leaves_config_chain_state`, `test_compose_restores_missing_rule_set_blob_by_pinned_digest`, `test_compose_offline_with_missing_rule_set_blob_fails_unsynced`, `test_compose_admits_unpinned_source_when_online`, `test_freeze_v1_world_writes_version_2`, `test_freeze_v2_world_without_sources_writes_version_2`, `test_freeze_v2_world_with_sources_writes_version_3_ordered_list`, `test_freeze_two_tags_same_repository_keeps_nearer_only`, `test_frozen_v3_uses_only_pinned_rule_sets_offline`, `test_frozen_v3_missing_system_source_refused`, `test_frozen_v3_missing_rule_set_fetched_and_admitted_online`, `test_export_import_carries_rule_sets_and_referrers`, `test_import_admits_under_receiving_policy`, `test_import_refused_rule_set_is_not_pinned_and_compose_fails_closed`, `test_import_then_offline_compose_applies_v2_patches`.
U: `state_paths_built_from_parsed_digest_and_identifier_only`, `admit_module_is_the_only_pin_writer` (structural, counts write sites with a non-zero floor), `pin_written_after_blobs_and_by_rename` (a crash injected between the two leaves no pin), `pin_written_for_another_reference_reads_as_no_pin`, `pin_without_verified_by_does_not_count_where_signatures_required`, `chain_raised_required_stops_an_unverified_pin`, `refused_rule_set_writes_no_pin`, `sync_attempts_every_source_and_exits_with_first_failure`, `sync_absent_source_exits_79_and_keeps_pin`, `sync_offline_refused_as_today`, `pins_survive_source_leaving_configuration`, `clean_roots_named_companions_without_running_matchers`, `clean_v2_roots_need_no_v1_registry`, `clean_unreadable_rooted_rule_set_retains_all`, `freeze_with_unpinned_named_source_fails_unsynced`, `freeze_records_digest_pins_for_listed_rule_sets`, `snapshot_entry_admitted_by_digest_pin_or_source_tag_pin`, `frozen_rule_set_stays_admitted_after_tag_pin_moves`, `snapshot_v3_needs_admission_not_blob_presence`, `snapshot_v2_written_with_both_keys`, `v2_never_writes_companion_pins_into_descriptor_repositories`.

### 15.9 0.6.x compatibility (A, `ocx-previous`, pinned 0.6.6; `OCX_TEST_PREVIOUS_OCX` points at other tags)

The two modules resolve the previous release through `test/src/previous_release.py` (`resolve()`; `run_previous_in` in `test/src/toolchain_fixtures.py` runs it against a runner's home); there is no pytest fixture of that name. Legs that set `OCX_TEST_NO_PREVIOUS_OCX=1` skip them; the integration step counts those skips against the skip ceiling. A deep-tier matrix leg (a job in `.github/workflows/deep-repo.yml`, which `verify-deep.yml` calls; `verify-deep.yml` itself is template-owned and is not edited) runs `test_previous_seeded_with_config_v2_fails_65_and_writes_no_seed`, `test_previous_refuses_v3_snapshot_65`, `test_previous_applies_legacy_payload_with_successor_and_scoped_trust_policy` and `test_previous_installs_annotated_platform_manifest` at 0.6.0, 0.6.2, 0.6.3, 0.6.5 and 0.6.8, and `test_new_child_of_previous_parent_decides_its_own_patch_world` at 0.6.5 (the last release whose parent writes `OCX_PATCHES`).

`test_previous_applies_legacy_payload_with_successor_and_scoped_trust_policy` (R4), `test_previous_seeded_with_config_v2_fails_65_and_writes_no_seed` (R3), `test_previous_reads_v1_descriptor_beside_patch_v2_repository`, `test_previous_installs_annotated_platform_manifest`, `test_previous_refuses_v3_snapshot_65`, `test_previous_nested_under_new_exec_with_v3_snapshot_fails_65` (R2), `test_previous_nested_under_new_exec_in_v2_world_succeeds` (R5: `ocx env` exits 0, composes no v2 patches), `test_previous_reads_v2_snapshot_written_by_new_binary`, `test_previous_reads_companion_pins_written_by_new_binary`, `test_previous_clean_deletes_rule_set_blob_new_binary_restores_or_reports_unsynced` (R1), `test_previous_clean_deletes_v2_companion_new_binary_reports_missing` (R1), `test_previous_clean_leaves_chain_state_and_pins`, `test_moved_host_previous_binary_uses_flat_line`, `test_previous_follows_line_whose_newest_tag_is_config_v2` (notify and apply postures), `test_previous_update_against_repository_with_legacy_and_v2_tags`, `test_previous_ignores_facts_and_sources_in_shared_local_config`, `test_new_binary_with_only_legacy_config_matches_today` (fold, descriptors, freeze version 2, no new stderr), `test_new_binary_ignores_header_keys_in_legacy_payload`, `test_config_v2_seed_leaves_managed_config_dir_untouched`. U: `glob_match_pr566_forms_table`.

### 15.10 Annotations and publishing (A; U for `default_manifest_annotations`)

`test_push_writes_version_annotation_on_platform_manifest`, `test_push_variant_tag_strips_variant`, `test_push_build_timestamp_reaches_annotation`, `test_push_non_version_tag_writes_no_version_annotation`, `test_push_no_default_annotations_opt_out`, `test_push_annotation_flag_reaches_platform_manifest_and_index`, `test_package_copy_refuses_document`, `test_install_refuses_document_artifact`, `test_patch_push_warns_for_unresolvable_companion`, `test_zero_layer_and_empty_descriptor_documents_both_read` (zot and `registry:2`; the registry check of § 7.1.2), `test_document_manifest_over_cap_refused`; U `publisher_library_path_writes_default_annotation` (mirror path), `default_manifest_annotations_examples` (§ 7.10.4 rows), re-captured golden.

### 15.11 Break-it waves (requirement 14)

After integration, waves of 5–10 Sonnet subagents act as admins, CI pipelines and users against a local zot, each with a persona and a target area (chain graphs, rolling tags and overrides first, per owner). Every finding starts a bug-fix loop: a failing regression test in the tier above, placed in the module the table at the top of § 15 names for its group, then the fix. Waves repeat until a wave finds nothing actionable or the owner's round cap is reached.

## 16. Documentation

### 16.1 Pages

| Page | `doc_type` / `doc_tier` | Change | WP |
|---|---|---|---|
| `guides/manage-config-centrally.mdx` | how-to / integration | rewritten: `config.v2` as the default case; config layers, facts, examples per environment, ring rollout | WP14a |
| `guides/move-to-config-v2.mdx` (new, "Settings and trust" sidebar group) | how-to / integration | the guide for moving from the old system (owner's exception to "no migration prose"): § 14 (step 5 includes the legacy payload's `[[trust.policy]]` for the successor), compatibility rules, residual risks R1–R8, copying documents to a mirror, mirror checklist, hosted-registry table (§ 7.1.2), cold-start request count | WP14a (prose), WP14b (sidebar) |
| `guides/patch-packages.mdx` | how-to / everyday | rewritten for rule sets, `when`/`unless`, `mode`, version lines and ranges, `present` guards, examples | WP14a |
| `guides/configure-ocx.mdx` | how-to / everyday | `[facts]`, `patches.sources`, the system-tier lock | WP14a |
| `guides/pin-signer-identity.mdx`, `guides/verify-installs.mdx` | how-to / everyday | document signing, delegated policy, `signatures = "required"` for documents; a `[[trust.policy]]` in the legacy payload (or `config.v2` seed) scoped to the successor so the next line must be signed (§ 7.11.2) | WP14a |
| `publishing/maintain-patches.mdx` | how-to / integration | rewritten: rule documents, scripts, `ocx patch test`, `ocx patch push`, lints, signing; legacy descriptor section for 0.6.x fleets | WP14a |
| `publishing/build-and-push.mdx` | how-to / everyday | default annotations, opt-out, what a re-push does to digests and signatures | WP14a |
| `reference/config-document.md` (new, generated) | reference | `config.v2` header and new keys | WP10 (renderer), WP13 (generated) |
| `reference/rule-document.md` (new, generated) | reference | rule document fields, kinds, version grammar, vectors | WP10, WP13 |
| `reference/script-host-api.md` | reference | new section "Patch matcher scripts": `ctx`, builtins, budget, determinism (no separate page) | WP14a |
| `explanation/managed-configuration.md`, `explanation/configuration.mdx`, `explanation/patches.mdx` | explanation | config layers, chain resolution, power of a chain document, matching, signing, world selection | WP14a |
| `explanation/signing.mdx` | explanation | documents as signed artifacts, anchors and the one definition of "verified", the seed's policy guarding the moved root, verification as a gate on what enters (a policy edit takes effect at the next refresh or sync; `signatures = "required"` also stops the use of what was never verified), how to drop accepted state, residuals (revocation after acceptance, no expiry) | WP14a |
| `reference/configuration.md`, `reference/environment.md`, `reference/command-line/**`, `reference/exit-codes.md`, `reference/glossary.md` | reference | regenerated, never hand-edited | WP13 |
| `explanation/storage.mdx` | explanation | `state/config-chain/` (the pointer and the documents), `state/patch-rule-sets/pins/`, the refresh lock, what `ocx clean` roots, how to drop a pin | WP14a |

**Generated reference pages.** `reference/config-document.md` and `reference/rule-document.md` are rendered by `//crates/ocx_schema:docs` from the `config.v2` and rule-document JSON schemas, which `ocx_schema` also publishes as `src/public/schemas/config/v2.json` and `patch/v2.json`. `task website:reference:generate` writes them, `task website:reference:check` fails on drift, and no one edits them by hand. The two schemas come from the Rust types (`#[derive(schemars::JsonSchema)]`, frozen in WP0c for the config document and WP0e for the rule document).

**Sidebar and inventory.** Every new page gets a `page()` entry in `astro.config.mjs` (the two reference pages under "Look things up", the guide under "Settings and trust") and a row in `.claude/artifacts/docs_ia.md` section 5, or `tests/cluster-set.test.mjs` fails. Both files are owned by WP14b alone.

**Tested examples.** Every fenced TOML config or rule document in a guide is a doc-script include bound to a test key (DOC-EX-01/02): the bound script runs `ocx config test` or `ocx patch test` on it, so an example that stops validating fails the gate. Command examples follow the `ShellSession` rules.

### 16.2 Glossary (`website/src/data/glossary.json`)

Each entry carries the file's fields: `id`, `term`, `variants`, `definition`, `learnMore`, `category`, and optional `avoid` / `except`, in the shapes the existing entries use (`learnMore` without a leading slash; categories from the existing set).

| `id` / `term` | `variants` | Definition (draft) | `learnMore` | `category` | Notes |
|---|---|---|---|---|---|
| `config-layer` / config layer | config layers | One `config.v2` document in a host's resolved configuration chain. | `explanation/managed-configuration/` | `config` | Always written in full; "layer" stays the OCI sense. |
| `fact` / fact | facts | A named value describing a host, which a patch rule can match (`fact:<name>`). | `guides/configure-ocx/` | `config` | `except`: "in fact", "the fact that". |
| `matcher` / matcher | matchers | One entry of a patch rule's `when` or `unless` list: a field, a kind and values, or a script. | `reference/rule-document/` | `ocx` | `avoid`: "condition" in this sense. |
| `rule-set` / rule set | rule sets | A published `patch.v2` artifact; its content is one rule document of patch rules. | `explanation/patches/` | `ocx` | "rule document" is the spec word for its content and appears only in the reference page. |
| `successor` / successor | successors | The configuration a managed config line offers as its replacement, moved to with `ocx config upgrade`. | `guides/move-to-config-v2/` | `config` | |

Updated entries: managed config (no longer "an ordinary OCX package" only), patch, patch descriptor (now "the 0.6.x-compatible patch format"), patch snapshot (versions 2 and 3), companion package (named by a descriptor or a rule set). Spec fields (`requires`, `extends`, `mode`, `api`, `values`, version line) are described in the reference pages and get no entry (owner decision). `arch-principles.md` Key Concepts and ADR index gain rows for this record.

### 16.3 Names checked for second senses

| Name | Decision |
|---|---|
| `base` | owner: fine, spec word |
| `snapshot` | the host file is `current.toml`, called "the resolved chain file" in docs; never "snapshot" |
| `policy` | not used for `mode` |
| `required` | five settings carry it (`mode`, `[registries] signatures`, `[managed] required`, v1 `[patches] required`, v1 per-rule `required`); today's keys keep their names (owner), so docs always write the key with the value (`` mode = "required" ``, `` signatures = "required" ``), never the bare word |
| `layer` | only as "config layer" in docs; code, state and JSON use `config_layer` / `ConfigLayer`, never bare `layer` |
| `source` | `[managed] source` (the seed), `[[successor]] source`, `patches.sources` (rule sources), index source (`index/{source}/`); docs always qualify: "seed", "rule source", "index source" |
| `matcher` / `condition` | one thing; docs and code say "matcher" (`Matcher`, `evaluate_matcher`) |
| `candidate` | "successor candidate" in full; the bare word keeps its symlink sense (`candidates/`) |
| `mode` | no existing `--mode` flag collides; `mode` is the rule key only |
| `upgrade` | `ocx upgrade` (moves tags in `ocx.toml`) and `ocx config upgrade` (moves the host to a successor) share the verb; the owner chose the name; docs name the group every time |
| `chain` | prose only, not a term |
| `pin` | "rule-set pin" and "companion pin" in full; "pinned path" only in the reference page; `pinned` stays the toolchain key |
| `when` / `unless` | no prior meaning |

## 17. Interface-contract obligations

| Surface | Change | Obligation |
|---|---|---|
| `cli.json` | new commands `config upgrade`, `config why`, `patch push`; new flags (`--legacy`, `--deny-notices`, `--fact`, `--no-default-annotations`); `patch publish` removed (Amendment 2026-12-29) | additive but for `patch publish`, which has a tombstone and a ledger entry; goldens and reference regenerated |
| `ocx config push` | default artifact changes; `-p/--platform` now requires `--legacy` | **semantic break**: ledger entry (`semantic`, subject `config push`), bumped command version, `!` commit subject |
| `ocx patch test` | the file is positional and the base is `--base`, as on `ocx patch push`; `--descriptor` is replaced by `--legacy` (Amendment 2026-12-29) | break: ledger entries and a tombstone for `--descriptor`; goldens regenerated |
| `ocx package push --annotation` | now also on the platform manifest | **semantic break**: ledger entry, bumped command version, `!` subject |
| Reports | new `ConfigUpgradeReport`, `ConfigWhyReport`; additive fields on update, push, test, sync, patch why, freeze (§ 7.14) | `schema_version` 1 for new roots (IC-02, IC-21); additive fields and new enum values need no ledger entry (IC-15), success checks fail closed; `RuleOut.outcome` and `mark` are the stable contract, `reason` is free text excluded from it; goldens |
| Error document | new slugs (§ 9.7) under existing codes | slug registry, `errors.json` baseline, `error.detail` docs; ≥ 3 slugs per code holds; each summary names the next action |
| Env | `OCX_PATCH_SNAPSHOT` doc text names versions 2 and 3 | summary change only (ungated); no new variable |
| Wire/persisted | two artifact types, two document formats, snapshot version 3, the version annotation on platform manifests | changelog via `!` commit subjects; reference pages |
| Host state | `state/config-chain/`, `state/patch-rule-sets/pins/` | not an interface: derived, versioned by `format`, never kept backward compatible (C10) |
| Commands table | rows in `.claude/rules/subsystem-cli-commands.md` | same change series (WP14a) |
| Smoke | no new top-level verb: `config upgrade`, `config why` and `patch push` are sub-commands, and `test/lint/test_smoke_coverage.py` requires a smoke test only per visible top-level verb of `pub enum Command` | no new smoke marker; the new command files need a `command` marker reach in the coverage guard's table, `test/scoped_rows.toml` (`task test:rows:check`), edited by WP12 |
| Suite floor | the acceptance tests of § 15, in the modules its table names | `test/SUITE_FLOOR`, `ACCEPTANCE_MODULE_TARGETS` in `scripts/bazel_gate_proofs.py` and any `HAND_DECLARED_READS` entry are set **once**, by WP12, after its modules land and are counted; the skip ceiling accounts for the `previous_release` opt-out legs |
| Managed gate | `Command::Config(_)` stays exempt; `Command::Patch(_)` stays gated; one new outcome: exit 82 on a directly seeded host whose chain needs a newer `ocx` (§ 7.14) | additive: no chain host exists on a released binary |
| Ledger timing | the ledger rows and version bumps are written by the integration step (WP13); `/hex-finalize` groups each row into the `!` commit that introduces its break (`feat(config)!`, `feat(package)!`), so the compat gate sees row and break in one commit. Until then the step commits of WP4, WP7 and WP9 on the hex-owned branch skip verification (`--no-verify`, allowed by `AGENTS.md` Core Principle 2), and the compat gate is satisfied by the integration gate of WP13 | — |

## 18. Parallel execution

### 18.1 Contract seams (frozen by WP0 and WP0a–WP0f)

| Seam | Artifact |
|---|---|
| `glob_match` in `ocx_util` (moved verbatim in WP0) | § 9.1 |
| Media types and `DocumentKind`, `ArtifactKind`, `FetchedDocument`, `DocumentLimits`, client signatures | § 9.2 |
| `PublishOptions`, `ManifestAnnotations`, `publish_document_cascade` | § 9.3 |
| `ConfigDocument`, `DocumentHeader`, `Requires`, `RequiresGate`, `chain::*`, `ChainState`, `ChainPaths`, `read_chain` and the write functions, `ChainUnusable`, `LayerRole`, `filter_trust_class`, `patch::{PatchWorld, PatchWorldDecision, patch_world}`, the managed guards' `pinned: bool`, `ConfigInputs::requires_gate` | § 9.4 |
| `VersionSpec`, `matching` types and `evaluate_matcher`, `MatcherScript`, `MatcherLimits` | § 9.5 |
| `RuleSet`, `Rule`, `Matcher`, `Mode`, `RuleOutcome`, `ScriptPolicy`, `CompanionDemand`, the `FileStructure` pin path accessors, `PinKey`, `Pin`, `admit_rule_set`, `pin_admitted_digest`, `restore_pinned`, `sync`, the `config_chain` task signatures, `TrustInputs`, `Delegations`, `DocumentTrustDecision` | § 9.6 |
| Error variants and slugs, each with its owning enum and file | § 9.7 |
| Document schemas: Rust types with `JsonSchema` plus golden TOML fixtures (one valid and one per refusal for each document) in `crates/ocx_test_support/data/patch_config_v2/` (served by the existing `//crates/ocx_test_support:data`, which WP0 adds to the test data of `ocx_config` and `ocx_script`), consumed by WP3 and WP8 tests alike | § 7.2, § 7.3 |
| State file schemas (the chain pointer, the pin file, snapshot version 3) and the two commit points (pointer rename, pin rename) | § 7.9, § 7.12.2, § 7.12.3, § 7.12.5 |
| CLI grammar and report shapes | § 7.14 |

### 18.2 Work packages (file-disjoint)

Library stubs in WP0a–WP0f are `unimplemented!()` in a labelled stub commit. Unit tests are written test-first against them (WP1–WP8). Acceptance modules (WP12) are written in parallel, but their red-then-green proof is taken only after WP9: a panic against a stub is red for the wrong reason, so it does not count. WP5 is not used: the previous revision's package for the env `default` operator left this record (§ 19.3).

| WP | Scope (files) | Depends on |
|---|---|---|
| WP0 (serial, first) | `Cargo.toml` and `BUILD.bazel` of `ocx_script` and `ocx_package_manager`; `Cargo.lock`; `MODULE.bazel.lock`; `scripts/crate_map.toml`; `ADR_MAP` in `crates/ocx_test_support/tests/workspace_structure.rs`; every new `mod` line (`lib.rs` of `ocx_oci`, `ocx_util`, `ocx_script`, `ocx_config`, `ocx_package_manager`; `ocx_oci/src/client.rs` (`mod document;`); `ocx_package/src/publisher.rs`; `ocx_package_manager/src/{patch.rs,tasks.rs}`; `ocx_cli/src/{command.rs,api/data.rs}`); the two crate READMEs' "May depend on" rows (§ 10); `glob_match` moved to `ocx_util/src/glob.rs` with its tests and `ocx_package_manager/src/patch/matcher.rs` deleted; `PATCH_MANIFEST_ARTIFACT_TYPE` and `PATCH_DESCRIPTOR_LAYER_MEDIA_TYPE` moved from `ocx_package_manager/src/patch/descriptor.rs` into `ocx_oci/src/media_type.rs`; for both moves, every caller's import (`ocx_package_manager/src/{patch.rs,patch/descriptor.rs,patch/persistence.rs,tasks/patch_test.rs,tasks/patch_publish.rs}`), so the workspace builds after WP0; the golden fixtures directory; and the gate seam, whole in this package because it crosses three crates: `Requires`, `GateRefusal` and the `RequiresGate` trait in `ocx_config/src/document.rs`, the `ConfigInputs::requires_gate` field in `ocx_config/src/loader.rs` with the test literals that build the struct, `OcxRequiresGate` in the new `ocx_package_manager/src/requires_gate.rs` (body `unimplemented!()`; the loader calls the gate only for a stored chain, which no host has before WP3), and the argument at the two sites that build `ConfigInputs` `[S]` (`ocx_cli/src/app/context.rs`, `ocx_cli/src/command/self_group/activate.rs`) | — |
| WP0a | stubs: `ocx_oci/src/media_type.rs` (new constants), `ocx_oci/src/client/document.rs`, `ocx_oci/src/client/error.rs` (`DocumentTooLarge`) | WP0 |
| WP0b | stubs: `ocx_script/src/{version_spec.rs,matching.rs,matcher.rs,matcher/builtins.rs}`; `engine::dialect()` made `pub(crate)` in `ocx_script/src/engine.rs` (private today `[S]`) | WP0 |
| WP0c | stubs: `ocx_config/src/{document.rs,chain.rs,chain_state.rs,trust_filter.rs}`, the patch-world types in `ocx_config/src/patch.rs`, new variants in `ocx_config/src/managed.rs`; `terminal::escape_for_terminal` made `pub` | WP0 |
| WP0d | stubs: `ocx_package/src/publisher/document.rs`, `ocx_package/src/publisher/options.rs` (`PublishOptions`, `ManifestAnnotations`); the `&PublishOptions` parameter on `Publisher::{stage, push, push_cascade, publish_cascade}` in `ocx_package/src/publisher.rs` (threaded, not yet used) with every caller updated in the same package (`ocx_cli/src/command/package_push.rs`, which also gains the `--no-default-annotations` flag, and `ocx_package_manager/src/managed_config/publish.rs`), so the workspace builds after the contract wave | WP0 |
| WP0e | stubs: `ocx_package_manager/src/patch/{rule_set.rs,evaluate.rs,admit.rs,error.rs}`, `tasks/{config_chain.rs,document_trust.rs}`, the `sync` signature in `tasks/patch_sync.rs`, `src/error.rs` variants; `ocx_store/src/file_structure.rs` (the two pin path accessors, implemented here with their test: they are path joins) | WP0 |
| WP0f | stubs: `ocx_cli/src/command/{config.rs,patch.rs}` sub-command variants, the new leaf files with their `Args`, `api/data/*` report types, `ocx_cli/src/exit.rs` `families!` entries | WP0 |
| WP1 | `ocx_oci/src/{media_type.rs,client/document.rs,client/error.rs}` only (the v1 constants already moved in WP0) | WP0a |
| WP2 | `ocx_script/src/{version_spec.rs,matching.rs,matcher.rs,matcher/builtins.rs}` | WP0b |
| WP3 | `ocx_config/src/{document.rs,chain.rs,chain_state.rs,trust_filter.rs,loader.rs,patch.rs,managed.rs,terminal.rs,lib.rs,ecosystem_api_pin.rs}` | WP0c |
| WP4 | `ocx_package/src/publisher.rs`, `ocx_package/src/publisher/**`, `ocx_package/src/cascade.rs` (the platform manifest is staged there and the index annotations pass through it), `ocx_package/src/info.rs` (default annotations, the inline golden `default_publish_manifest_matches_byte_digest_golden` re-captured here) | WP0d, WP1 |
| WP6 | `ocx_package_manager/src/tasks/document_trust.rs` (decide, verify and sign, § 9.6) | WP0e, WP1, WP3 |
| WP7 | `ocx_package_manager/src/tasks/{config_chain.rs,managed_config.rs}`, `ocx_package_manager/src/managed_config.rs` (the module shim), `ocx_package_manager/src/managed_config/publish.rs`, `ocx_package_manager/src/requires_gate.rs` (the gate body) | WP1, WP2, WP3, WP4, WP6 |
| WP8 | `ocx_package_manager/src/patch/{rule_set.rs,evaluate.rs,admit.rs,snapshot.rs,error.rs}`, `tasks/{resolve.rs,patch_discovery.rs,patch_sync.rs,patch_publish.rs,patch_test.rs,clean.rs,export.rs,import.rs,pull.rs}` (`patch_test.rs`: the `--rules` / `--fact` behaviour, after WP0's import-line edit; `pull.rs`: only `check_package_artifact_type`, which names a document `artifact_not_a_package`); `crates/ocx_env/src/vars.rs` (the `OCX_PATCH_SNAPSHOT` doc text names versions 2 and 3). `ocx patch why` and `ocx patch freeze` have no task file: their library behaviour is `tasks/resolve.rs` and `patch/snapshot.rs` here, their command files are WP9's | WP1, WP2, WP3, WP4, WP6 |
| WP9 | `ocx_cli/src/command/{config_upgrade,config_why,patch_push}.rs` bodies; edits to `config_push.rs`, `config_test.rs`, `config_update.rs`, `patch_sync.rs`, `patch_test.rs`, `patch_why.rs`, `patch_freeze.rs`, `package_push.rs`, `package_copy.rs`; `api/data/*` bodies; `exit/*` rung tests; `app/context.rs` (`TrustInputs` wiring, the patch-world decision, the 82 outcome of the required gate); `app/managed_config_check.rs` (the `apply` tick and the successor offer notice) | WP0f; behaviour from WP7, WP8 |
| WP10 | `crates/ocx_schema/src/**` (the two document schemas published, the two reference page renderers), never its goldens | WP0c, WP0e |
| WP11 | `test/src/**` helpers (publish a `config.v2` or `patch.v2` document, sign it, build chains), `test/tests/conftest.py` | WP0 |
| WP12 | the ten acceptance modules: `test_config_v2.py`, `test_config_upgrade.py`, `test_config_v2_signing.py`, `test_patch_rule_sets.py`, `test_patch_rule_sets_signing.py`, `test_patch_matcher_script.py`, `test_patch_v2_gc_freeze.py`, `test_compat_v06_config.py`, `test_compat_v06_patches.py`, `test_package_push_annotations.py`; then, once, `test/SUITE_FLOOR`, `ACCEPTANCE_MODULE_TARGETS`, `HAND_DECLARED_READS`, the skip ceiling, the `command` marker rows in `test/scoped_rows.toml`, and the deep-tier matrix leg in `.github/workflows/deep-repo.yml` | WP11; green after WP9 |
| WP13 (serial, integration) | `crates/ocx_schema/tests/golden/**` (incl. the `cli.json`, `errors.json` and `reports.json` goldens), `crates/ocx_schema/contract/ledger.toml`, command version bumps (never `contract/baseline/**`, which only the release-time `task contract:rotate` writes), `task website:reference:generate` output (incl. `reference/glossary.md` from `glossary.json`); the measurements and registry checks of § 20.2; repository ocx-sh/ocx-mirror: one lockstep branch for the whole series, gated by `task satellite:verify` | WP9, WP10, WP12, WP14a |
| WP14a | docs prose (§ 16.1 rows marked WP14a), `website/src/data/glossary.json`, `AGENTS.md` (migration-guide exception, crate table row for `ocx_script`), `.claude/rules/arch-principles.md`, `.claude/rules/subsystem-cli-commands.md`, `.claude/rules/subsystem-package-manager.md`, `.claude/rules.md` if a rule changes | WP0 (contract); final pass after WP9 |
| WP14b | `website/astro.config.mjs` sidebar, `.claude/artifacts/docs_ia.md` inventory rows, the doc-script includes and test keys that validate every TOML example | WP13, WP14a |
| WP15 | break-it waves | all |

WP7 and WP8 run in parallel. The refresh calls the sync of rule sources through the `sync` signature WP0e froze, after its own commit, so `tasks/config_chain.rs` needs no working admission to be built and unit-tested; the behaviour across the two (a refresh whose rule source cannot be synced) is an acceptance test (§ 15.4).

**Hot files — one owner each:**

| File | Owner |
|---|---|
| `crates/ocx_cli/src/command.rs` | WP0 (mod lines only; no new top-level variant) |
| `crates/ocx_cli/src/command/{config.rs,patch.rs}` | WP0f |
| `crates/ocx_cli/src/app/context.rs`, `command/self_group/activate.rs` | WP0 (the `RequiresGate` argument where `ConfigInputs` is built), then WP9 (`context.rs` behaviour) |
| `crates/ocx_config/src/{document.rs,loader.rs}` | WP0 (the gate seam), then WP0c (`document.rs` stubs), then WP3 |
| `crates/ocx_package_manager/src/requires_gate.rs` | WP0 (stub), then WP7 |
| `crates/ocx_cli/src/app/managed_config_check.rs` | WP9 (`apply` tick, successor offer notice) |
| `Cargo.toml`, `BUILD.bazel`, `Cargo.lock`, `MODULE.bazel.lock`, `scripts/crate_map.toml`, `ADR_MAP` | WP0 |
| each crate's error file | its WP0x stub package (variants), then its implementing WP (bodies); a new variant after the freeze re-opens WP0x as a named serial step |
| `crates/ocx_cli/src/exit.rs` (`families!`) | WP0f; `exit/*` rung tests WP9 |
| `website/src/data/glossary.json` | WP14a |
| `website/astro.config.mjs`, `.claude/artifacts/docs_ia.md` | WP14b |
| `test/SUITE_FLOOR`, `ACCEPTANCE_MODULE_TARGETS`, `HAND_DECLARED_READS`, skip ceiling, `test/scoped_rows.toml` | WP12 |
| `test/src/**`, `test/tests/conftest.py` | WP11 |
| schema goldens, contract ledger and baselines, generated reference pages, the ocx-mirror lockstep branch | WP13 |
| `ocx_package/src/info.rs` inline golden | WP4 |
| `crates/ocx_config/src/ecosystem_api_pin.rs` | WP3 |
| `crates/ocx_env/src/vars.rs` | WP8 |
| `crates/ocx_store/src/file_structure.rs` | WP0e |
| `ocx_package_manager/src/patch/{descriptor.rs,persistence.rs}` (import lines only) | WP0 |
| `tasks/patch_test.rs`, `tasks/patch_publish.rs` | WP0 (import lines), then WP8 (behaviour) |
| `tasks/patch_sync.rs` | WP0e (the `sync` signature), then WP8 (body) |

### 18.3 DAG

Schematic; the edge list below the drawing is authoritative.

```
WP0 ─┬► WP0a ─► WP1 ─► WP4 ◄── WP0d
     ├► WP0b ─► WP2
     ├► WP0c ─► WP3
     ├► WP0d
     ├► WP0e
     ├► WP0f
     ├► WP11 ─► WP12
     └► WP14a (draft)

  WP6  ◄── WP0e, WP1, WP3
  WP7  ◄── WP1, WP2, WP3, WP4, WP6
  WP8  ◄── WP1, WP2, WP3, WP4, WP6
  WP9  ◄── WP0f, WP7, WP8
  WP10 ◄── WP0c, WP0e
  WP14a (final pass) ◄── WP9
  WP13 ◄── WP9, WP10, WP12, WP14a      (also the ocx-mirror lockstep branch)
  WP14b ◄── WP13, WP14a
  WP15 ◄── all
```

Edges exactly as the table: WP0a–WP0f, WP11, WP14a ← WP0; WP1 ← WP0a; WP2 ← WP0b; WP3 ← WP0c; WP4 ← WP0d, WP1; WP6 ← WP0e, WP1, WP3; WP7 ← WP1, WP2, WP3, WP4, WP6; WP8 ← WP1, WP2, WP3, WP4, WP6; WP9 ← WP0f, WP7, WP8; WP10 ← WP0c, WP0e; WP12 ← WP11 (green after WP9); WP13 ← WP9, WP10, WP12, WP14a; WP14b ← WP13, WP14a; WP15 ← all. The graph is acyclic: no package depends on WP13, WP14b or WP15, and neither of WP7 and WP8 depends on the other.

## 19. Traceability and decision ledger

### 19.1 Requirements → sections

| # | Requirement | Sections |
|---|---|---|
| 1 | 0.6.x keep working; a new binary with only old config behaves as today | 7.1.3, 7.2.2, 7.13, 11, 15.9 |
| 2 | `config.v2` own type, config blob TOML, no layers, own rolling tag line | 7.1, 7.10.1 |
| 3 | `extends`: transitive, diamonds, mismatch refused, common-parent override | 7.7, 15.1 |
| 4 | successor; announce; explicit move; `requires` minimum; no forced move | 7.8, 15.4 |
| 5 | rule sets of type `patch.v2`, named as sources; match identifier, platform manifest annotations, facts | 7.3, 7.4.1, 7.13 |
| 6 | matching semantics, version grammar with lines incl. prereleases, yes/no with reason, `mode` | 7.4, 7.5, 15.5 |
| 7 | Starlark matcher in the first version | 7.6, 15.6 |
| 8 | default annotations on the platform manifest with opt-out, in the publisher | 7.10.4, 15.10 |
| 9 | versions, rolling tags, cascade for both types | 7.1.3, 7.10, 15.2 |
| 10 | signature verification supported and tested, not required; `required` registries; any registry | 7.2.3, 7.9, 7.11, 12, 15.7 |
| 11 | GC protection; `OCX_PATCH_SNAPSHOT`, export, import with rule sets | 7.12, 11.4 (R1), 15.8 |
| 12 | docs: new system default, examples, migration guide, glossary, no second sense | 16, 3 (`AGENTS.md` exception) |
| 13 | heavy unit tests for chains, rolling tags, override; edge cases for matching and signing | 15.1–15.7 |
| 14 | break-it waves with regression-test-first fixes | 15.11, 18.2 (WP15) |

### 19.2 Owner decisions (binding) — all honoured

| Owner decision | Where |
|---|---|
| 0.6.x keep working; a binary that cannot use a successor must not see it | 7.8.2, 7.8.4, 11 |
| `config.v2` own type, TOML in config blob, no layers, own rolling tag line | 7.1 |
| Old line names the successor; new binaries ask; minimum OCX version; everything moves at once (`config.v2` names no legacy descriptors) | 7.2.2, 7.8, 7.13 |
| Both types: versions, rolling tags, cascade | 7.1.3 |
| Today's config keys keep their names; no deprecation window | 7.2.2 |
| No forced or dated move | 7.8.3, 14.3 |
| Rule set is not a package; own types in moderation; explicit; GitLab accepted | 7.1 |
| Names say "patch"; `script` / `script_source` | 7.1.1, 7.3 |
| Override always possible, the nearer layer wins; "must not overwrite" is patch content (the env `default` operator), not a layering feature | 7.2.2, 7.4.6: layering has no "must not overwrite". The operator itself is https://github.com/ocx-sh/ocx/issues/690 and is not built by this record (§ 19.3) |
| Diamond OK at one version; mismatch refused; common-parent override in v1 | 7.7 |
| Base successor is the extending author's call; notice at push; any registry | 7.8.5, 7.9 |
| Match resolved platform manifest annotations; identifier = registry + repository | 7.4.1 |
| `package:digest` = platform manifest digest; nothing from an index | 7.4.1 |
| Push writes well-known annotations by default with opt-out | 7.10.4 |
| Version matcher on OCX grammar; line includes prereleases; no schemes, no regex | 7.5 |
| No sub-language; Starlark in v1 | 7.4.2, 7.6 |
| `mode = strict \| required \| optional`, default `required` | 7.4.5 |
| Unknown kind/parameter → no with reason; `mode` decides error | 7.4.3, 7.4.5 |
| AND across includes, any exclude removes, OR only as a value list | 7.4.4 |
| Two outcomes with reasons; missing/unparseable value = no | 7.4.2 |
| Colon form in rules, dotted paths in scripts | 7.3, 7.6 |
| Signatures supported and tested, not required; policy in managed config; referrers not index; installer-borne signer identity out of scope | 7.11 |
| `signatures = "required"` binds directly addressed artifacts: covered by a policy and passing, else refused | 7.11.3 for documents. Companions are packages and keep package semantics, which are stricter there (7.11.4) |
| Export/import are for packages, and the rule sets that patch them travel with them; no config export | 7.12.6 |
| Freeze stays simple; not backward compatible; pins inputs | 7.12.5 |
| base, requires, version keep names; spec fields get no glossary entry | 16.2 |

### 19.3 Owner leans

| Lean | Verdict | Reason |
|---|---|---|
| `ocx config upgrade` moves; `requires` in the config document | confirmed | 7.8 |
| `patch.v2` type; rule document as config blob; inlined scripts; no layers; no reserved location; "config v2" | confirmed | 7.1, 7.3 |
| Layering resolved on the machine; leaf extends bases; once; `ocx config why` | confirmed | 7.7, 7.14 |
| Plain-string kind `literal` | confirmed | 7.4.2 |
| Long form with `match`; `values` string or list; version entries; `package:digest`; `match(ctx)` | confirmed | 7.3, 7.6 |
| Value lists such as `fact:site = [...]` | confirmed | 7.3 |
| Fetched documents in the blob store | **replaced for config documents** (state directory), confirmed for rule sets | a 0.6.x `ocx clean` on a shared home deletes every blob it has no root for `[E]`, which would remove the config documents and leave a required host failing every command; the loader cannot reach `ocx_store` (crate map); config is never frozen or exported, so the content store gives it nothing (§ 6.5) |
| The env `default` operator as the mechanism for "must not overwrite" | **confirmed as the mechanism, not built by this record** | It is not one of the 14 requirements, and it is a feature of env composition with its own open issue (https://github.com/ocx-sh/ocx/issues/690) and its own surface: a new modifier type in package metadata, which every 0.6.x binary refuses `[S]` (`Modifier::Unknown`, refused at metadata validation, read at v0.6.0 and v0.6.8); the launch crate shared with the Windows shim and the direct launcher; and the exec-state record, where a kind a 0.6.6 or later child does not know makes it drop the whole state `[S]`. Nothing in config layering or rule matching depends on it, and a rule set can name a companion that uses it on the day it ships. Until then a companion's constant replaces a machine's value, as today |

### 19.4 Assistant proposals changed

Every assistant proposal the discussion records is adopted as proposed, except these:

| Proposal | Verdict | Reason |
|---|---|---|
| `ocx config push` of a leaf also generates the flat payload; one `ocx config push` writes both lines | replaced by `--legacy` | the two lines carry different content, and a generated flat payload would freeze the chain silently; admins push the legacy line explicitly |
| A moved host rolled back to 0.6.x is seeded again | replaced | the seed is never rewritten, so only a directly seeded host needs a reseed |
| Chains of successors followed in one step | replaced by an ordered candidate list | a host that moved sees its new root's successor at its next refresh; an admin who wants one step lists the newest line first (§ 7.8.2) |
| `offer`/`apply` stages on the pointer | rejected (withdrawn) | owner: no forced or dated move |
| Group kind `any`/`all` | rejected (withdrawn) | sub-language growth |
| Script as a separate file or layer; `script_text`; `x.file`/`x.source` | superseded | owner: inline `script_source` |
| Pure builtins, `glob`, `parse_version`, no regex | extended with `match_*` builtins | parity with the declarative kinds by construction |
| Three-valued outcome; reuse `required` for unknown | superseded | owner: two outcomes and `mode` |
| Descriptors read until a layered config turns them off | replaced | the nearest tier that names a patch source decides the world (§ 7.13) |
| No strength; later wins in layer order | adopted, with one exception | facts take host-local precedence (§ 7.2.2) |
| Notice by default for superseded bases, flag to error | adopted (`--deny-notices`) | it also covers a changed `requires` |
| Documents in the blob store; one TOML chain file written last; fetch only missing digests; merged config not stored | partly adopted | config documents live in the state directory (§ 6.5); manifests are always fetched and hashed, config blobs only when missing (§ 7.9); a merged cache is a measured fallback (§ 13.1) |
| A document never vouches for itself; verified documents declare policy for what they name | adopted and refined | any document may add requirements for the names it references; only an anchor or a verified document supplies coverage (§ 7.11.3), because coverage from an unverified base would be a grant, not a tightening |
| Facts from an environment variable | rejected | issue 224's principle (no ambient derivation); `OCX_CONFIG` and `--config` already serve CI and reach child processes through the exec-state policy |
| Frozen snapshot pins rule sets under a new version | adopted, and version 2 is still written when no rule set is pinned | mixed-binary teams (R2) |

### 19.5 Additions beyond the discussion

The earlier revisions of this record added mechanisms the discussion does not ask for. Each was judged against C10: it stays only when it closes a hole a requirement leaves open.

| Addition | Verdict | Reason |
|---|---|---|
| Verdict records per effective policy digest, the evidence store, offline re-verification, the heal step, a deferred managed gate and a third managed-tier state | **cut**; replaced by verification at the boundary (§ 6.2, § 7.11.5) | they protected against no party the simpler design does not, tied host state to one binary's encoding of policy, and put a repair step on every command's start-up path |
| High-water mark with `--accept-rollback` | **cut**; replaced by a warning (§ 12.3) | it blocks hosts after an admin's own mistake and needs a per-host reset; meaningful only with enforced signatures; addable later without a wire change |
| `ocx config copy`, `ocx patch copy` | **cut** (§ 7.10.3) | an OCI tool copies a document with its referrers; a second push with `--sign` covers the rest |
| The env `default` modifier | **moved out** (§ 19.3) | its own change, with its own 0.6.x hazard |
| SSRF guard on registries only a document names | **cut** (§ 12.1) | it would refuse a second registry on a private address (owner: "just a normal case"), and a chain document already routes package traffic |
| A second lock, a shared mode of the chain lock, lock-order rules | **cut** (§ 7.9) | one pin is one atomic file; a refresh and a sync need no lock between them (§ 7.11.5) |
| Reclamation of unused pins after 30 days; admission records beside pins | **cut** (§ 7.12.3, § 7.12.4) | dated behaviour; the pin is the admission record |
| Tick budgets shared across rule sets and invocations | **cut**; one budget per call (§ 7.6) | a shared budget makes one package's outcome depend on what else is composed |
| A second version order for the `requires` gate | **cut**; one comparison (§ 7.5.2) | two orders for one grammar, to exclude prereleases an admin can exclude by naming the next version |
| `requires` in rule documents | **cut** (§ 7.3.2) | `api` already gates what a rule document needs |
| Notices for sibling conflicts, a changed root signer, a re-push that moves a digest, and a lint for companions on a `required` registry | **cut** | each needs state or a second configuration to compute, and none changes an outcome; `ocx config why` shows shadowing and the guides state the rest |
| `ocx config upgrade --revert` | kept (§ 7.8.3) | a move is recorded only in host state; without the flag the way back is deleting state by hand |
| `subject_incomplete` | kept (§ 7.4.1) | treating an unreadable subject as absent would apply a companion an `unless` should remove |
| Kind guard at push | kept (§ 7.1.3) | a `config.v2` manifest on a tag a 0.6.x host follows fails that host's refresh `[E]` |
| Trust-class filter for unverified non-root layers | kept (§ 7.2.3) | an added package policy can replace a host-local one for its scope |
| The seed's policy applied to the moved root at every refresh | kept (§ 7.11.2) | otherwise "the next line must be signed" holds for the first fetch only |
| `--deny-notices` | kept (§ 7.8.5) | answers the owner's open question on scripted pushes |
| `unsupported_rules[]`, `unannotated[]`, `ignored[]` in reports | kept (§ 7.14) | a rule that is skipped by design must be visible to fleet inventory |

## 20. Resolved questions and plan-time checks

### 20.1 Resolved questions

Questions the discussion left open, or that the reviews raised, and the decision each got. A question whose answer is a whole section of § 7 is not repeated here.

| # | Question | Decision | Reason or evidence |
|---|---|---|---|
| Q1 | Which `mode` values turn cannot-evaluate into an error? | Only `strict` | the default must not break older binaries when a newer kind is published (Kubernetes `failurePolicy` is the precedent) |
| Q2 | Which trust rounds do documents take? | The operator round only | documents are never in an index |
| Q3 | Is a companion in no index refused on a `required` registry today? | Yes; package semantics stay (§ 7.11.4) | `decide_rounds` refuses before the operator round `[S]`; package trust semantics are outside this record |
| Q4 | Is the seed verified? | Only when host-local policy covers it; trust on first use otherwise, shown as unverified | installer-borne signer identity is out of scope (owner) |
| Q5 | Common-parent override: `extends` or a key of its own? | Plain `extends`; `ocx config why` marks pins | naming a source already makes it a base |
| Q6 | Below the gate: silent or a hint? | Silent on stderr; JSON `successor.status = "blocked"` | owner: old binaries must not "see" a successor; fleet inventory still finds stuck hosts |
| Q7 | A superseded base in a scripted push | Notice, exit 0; `--deny-notices` → 81 | the owner was unsure; one flag covers every push notice, and nothing forces a move by another route |
| Q8 | Issue 224 ("every annotation is optional") | Superseded for the version annotation; "no ambient derivation" holds | the value comes from the tag |
| Q9 | Names `include` / `exclude` | `when` / `unless` | the owner read include blocks as any-of twice; the new names carry the AND / any-removes reading |
| Q10 | Name of the rule-set publish command | `ocx patch push` | mirrors `config push` and `package push`; ~~`patch publish` stays the descriptor command for 0.6.x fleets~~ (superseded, Amendment 2026-12-29) |
| Q11 | Name of the new state directory | `state/config-chain/`, `state/patch-rule-sets/` | "snapshot" is taken twice already |
| Q12 | Several rule files in one set | Not in this version | a later publish-time merge needs no wire change |
| Q13 | The flat line going stale between leaf pushes | Not applicable | nothing generates the flat payload; 0.6.x hosts get no base updates by design (guide) |
| Q14 | A new service that an old binary, or an unready machine, cannot use | `requires` for the binary; the successor named only on ready environments' lines for the machine (§ 7.8.6) | both need no new mechanism |
| Q15 | Raw `Version::Ord` for matching? | No; the comparison of § 7.5.2 | `Version::Ord` sorts a rolling parent above its children and prereleases by byte order `[S]` |
| Q16 | Two matching rules with different modes for one companion | The strictest wins; the companion sits at its last matching rule's position | order-independent and fail-closed; nearer wins (owner) |
| Q17 | A single Starlark builtin that allocates without ticking | Accepted as a denial-of-service residual (§ 7.6) | scripts come only from named rule sources; recovery commands never compose; requiring signatures for script rule sets would contradict "not required by default" |
| Q18 | Does a new `ocx exec` pass `OCX_PATCH_SNAPSHOT` to a nested 0.6.x child? | Yes, unchanged | a new child must see the same pins; a version 3 file fails the 0.6.x child loudly (R2) |
| Q19 | Lock file fields | None added | — |
| Q20 | Fact source: an environment variable? | No | issue 224's principle; `OCX_CONFIG` and `--config` serve CI |
| Q21 | `expires` on documents | Not added | owner: "logic bomb and yagni"; `last_refreshed_at` lets inventory alert on staleness |
| Q22 | How does v2 patch state reach a child process? | Through the config tiers; `OCX_PATCHES` stays v1-only (§ 7.13) | a value without a string `registry` breaks a 0.6.x child: 78 when it reads the variable, a dropped exec state when it receives the copy `[S]` |
| Q23 | May a non-root, unverified chain document add package trust policy? | No (§ 7.2.3) | `resolve_tiered` keeps the most specific scope, so an added policy can replace a host-local one |
| Q24 | Which inputs verify documents? | The host-local view only (§ 7.11.2) | otherwise a chain chooses its own trust roots |
| Q25 | Does delegated policy satisfy `required`? | Only when anchored (§ 7.11.3) | coverage is a grant, and a grant needs an unbroken verified path |
| Q26 | What does a policy change do to accepted documents? | Nothing until the next refresh or sync, which fails loudly when they no longer pass; only `signatures = "required"` also stops the use of what has no recorded pass (§ 7.11.5) | packages behave the same: a recorded marker is the only thing checked at use `[S]`; a comparison of whole policies at load ties host state to one binary's encoding of policy |
| Q27 | Can a refresh activate a chain whose rule sources cannot be synced? | Yes (§ 7.9) | the chain and each pin are separate units with their own commit point; a source without a pin fails compose closed |
| Q28 | How does a version 3 snapshot name sources? | An ordered list of `{source, digest}`, one entry per repository | `registry/repository` keys would lose the tag and the order |
| Q29 | Do imported rule sets need verification? | Yes, at import, under the receiving host's policy (§ 7.12.6) | — |
| Q30 | Where do the version spec and the matcher vocabulary live? | `ocx_script` (internal) | no growth of the mirror's lockstep surface |
| Q31 | Does the old line's policy still guard the root after the move? | Yes, on both host kinds (§ 7.11.2) | otherwise the requirement lapses after the first fetch |
| Q32 | Is a lower version at a followed tag refused? | No; followed with a warning (§ 12.3) | § 19.5 |
| Q33 | Is the env `default` operator part of this record? | No (§ 19.3) | its own change, with its own 0.6.x hazard |

### 20.2 Plan-time checks

What this review could not verify. Each check names who runs it and what follows from either result, so no result needs a new decision.

| # | Unverified | Check | When it holds | When it does not |
|---|---|---|---|---|
| P1 | Hosted registries (GHCR, ECR, ACR, GAR, Harbor, Artifactory, Quay, Docker Hub) accept a zero-layer manifest with a `+toml` config media type, the two artifact types, and a signature referrer on it. Only zot 2.1.21 and 2.1.23 and `registry:2` 2.8.3 were run `[E]` | WP13 pushes one document of each kind and one signature to every such registry the project can reach, and records the result in the moving guide's table | nothing changes. Status: not run by any worker; only zot and `registry:2` are verified (tests named in R6) | A registry that refuses zero layers and accepts the empty-descriptor layer: the writer switches to that layer for every push, before the first release (readers accept both, § 7.1.2). A registry that refuses the media types: listed as unsupported for documents, as GitLab is for packages (https://github.com/ocx-sh/ocx/issues/480) |
| P2 | Releases 0.6.0 to 0.6.7 were read, not run; 0.6.8 was run | the deep-tier leg of § 15.9 at 0.6.0, 0.6.2, 0.6.3, 0.6.5 and 0.6.8; the default suite at the pinned `ocx-previous` | nothing changes | A release that fails on a legacy payload carrying `[[successor]]`: the key moves out of the payload into an annotation on the legacy package's manifest, which no 0.6.x reads. A release that cannot install an annotated platform manifest: requirement 8 stands, the publishing guide and the push output name the releases, and a publisher who serves them passes `--no-default-annotations`; § 11.1 is corrected. Any other difference: the row of § 11 it contradicts is corrected and the affected format stays where that release does not read it |
| P3 | The script budget (100,000 ticks, 8 MiB heap, call stack 16) and the latency budgets of § 13.1 are design values | WP2 records the tick counts of the reference scripts (golden); WP13 measures every row of § 13.1 on a Linux CI runner (the `Patch Latency` job gates the rule-set read rows) | the values are frozen with the first release, the script budget as part of `api = 1` | The tick budget is raised until the largest reference script keeps 10× headroom. A latency row above its budget gets the fallback its row names. Status 2026-12-05: the stored form and the field index are built; matching and Starlark are within, the rule-set read carries Amendment A (§ 13.1) |
| P4 | A signature on a document is found on a registry without the Referrers API (the package path reads a fallback tag there) | `test_document_signature_found_on_registry_without_referrers_api` against `registry:2` | nothing changes | the single-manifest subject resolver writes and reads the same fallback tag the package path uses; a defect in WP6, no design change |
| P5 | `lock_scoped` returns within the timeout it is given, so the tick can skip | `second_refresh_waits_on_lock_and_tick_skips` | nothing changes. **Resolved at plan time (2026-12-04):** `lock_scoped(locks_root, scope, guarded_dir, discriminator, timeout)` honours the timeout through `LockedFile::open_exclusive_with_timeout` `[S]` (`crates/ocx_util/src/fs/scoped_lock.rs`); the test stays as the proof | `ocx_util` gains a non-blocking form of the scoped lock in WP0, and the tick uses it |
| P6 | `write_private_file_atomic` renames without `fsync` `[S]`, so a power loss can leave a torn pointer, document or pin | `loader_torn_pointer_or_document_never_applies_half_a_chain`; `pin_written_after_blobs_and_by_rename` | a torn file reads as "no chain" or "no pin" and the next refresh or sync repairs it (§ 7.9) | not applicable: the design does not rely on the sync |
| P7 | Windows: replacing the pointer while a reader has it open, and pruning a document a reader holds | the Windows legs of CI (this review ran on Linux only) | nothing changes | the pointer write already goes through the helper's Windows retry; a prune that cannot remove a file leaves it for a later prune (§ 7.9 step 6) |

## 21. Consequences

**Positive**
- Patches target packages by version and host facts, offline, including locked and digest-installed packages.
- One shared base with per-environment leaves; base changes reach units without their push; conflicts fail loudly with a fix site.
- 0.6.x fleets keep working; hosts move one at a time and can move back.
- Documents can be signed and verified with existing trust policy.
- Host state is small and each unit is published by one rename: the chain by its pointer, a rule set by its pin. A load and a compose never verify, never take a lock and never need the network once the sources are pinned.

**Negative**
- Admins maintain two lines (legacy and `config.v2`) while 0.6.x hosts exist.
- New surface: two artifact types, additions to the `config` and `patch` command groups, chain state, snapshot version 3.
- Platform manifest digests change for new pushes; already published packages need the mirror backfill to become matchable by version.
- A package without a version annotation fails version matchers with an ordinary no (visible in `ocx patch why` and its `unannotated[]` list, and warned by the push-time lint for `unless`); `strict` does not catch an ordinary no (owner decision).
- Every chain document carries the seed's power over the keys it sets; extending a base is trusting its tag owner unless signatures and policy narrow it.
- A tightened policy or a revoked signer does not evict what a host already accepted: the next refresh or sync fails loudly, and an admin drops the accepted state on purpose. Only `signatures = "required"` stops the use of what was never verified, and it does so at once, so an admin signs first and requires last (§ 7.11.5).
- A rolling tag moved to an older document is followed with a warning; nothing remembers the highest version a host saw (§ 12.3).
- The chain and each rule set are separate units, so after a refresh a rule source can lag behind the chain until its sync succeeds.
- A rule source that is no longer named stays pinned: its rule set and the companions it names are kept by `ocx clean` until the pin file is deleted (§ 7.12.4).
- A 0.6.x binary and a new binary on one host can compose different patches (R5).
- "Must not overwrite" for an env value waits for https://github.com/ocx-sh/ocx/issues/690.
- `ocx_package_manager` builds after the Starlark crates.

**Risks**: § 11.4 R1–R8, § 12.1 residual rows, § 20.2.

## 22. Open questions

None.

## 23. Links

- Discussion: `.agents/discussions/patch-system-v2.md`
- [`adr_managed_config_tier.md`](./adr_managed_config_tier.md), [`adr_infrastructure_patches.md`](./adr_infrastructure_patches.md), [`adr_patch_env_resolution_uniformity.md`](./adr_patch_env_resolution_uniformity.md), [`design_launcher_patch_identity.md`](./design_launcher_patch_identity.md), [`adr_oci_referrers_signing_v1.md`](./adr_oci_referrers_signing_v1.md), [`adr_crate_split_workspace.md`](./adr_crate_split_workspace.md), [`adr_ocx_interface_contract.md`](./adr_ocx_interface_contract.md), [`adr_exit_code_taxonomy.md`](./adr_exit_code_taxonomy.md), [`adr_unified_launcher.md`](./adr_unified_launcher.md)
- Research: [`research_patch_system_v2_codebase_recon.md`](./research_patch_system_v2_codebase_recon.md), [`research_patch_system_v2_community.md`](./research_patch_system_v2_community.md), [`research_patch_system_v2_competitive.md`](./research_patch_system_v2_competitive.md), [`research_patch_system_v2_prior_art.md`](./research_patch_system_v2_prior_art.md), [`research_patch_system_v2_repo_archaeology.md`](./research_patch_system_v2_repo_archaeology.md), [`research_patch_system_v2_starlark_matcher.md`](./research_patch_system_v2_starlark_matcher.md), [`research_patch_system_v2_oci_artifacts.md`](./research_patch_system_v2_oci_artifacts.md), [`research_patch_system_v2_layering_versions.md`](./research_patch_system_v2_layering_versions.md), [`research_patch_system_v2_security.md`](./research_patch_system_v2_security.md)
- Issues: https://github.com/ocx-sh/ocx/issues/224, https://github.com/ocx-sh/ocx/issues/690, https://github.com/ocx-sh/ocx/issues/480, https://github.com/ocx-sh/ocx/issues/821, https://github.com/ocx-sh/ocx/issues/822, https://github.com/ocx-sh/ocx-mirror/issues/130
- Image spec manifest guidance: https://github.com/opencontainers/image-spec/blob/main/manifest.md

---

## Appendix A. Review record

**Design panel and re-validation passes (2026-12-04).** Eight review inputs (spec, quality, security, state of the art, 0.6.x compatibility, code claims, tests with docs and work packages, cross-model) and five re-validation passes shaped the first five revisions. Their finding-by-finding dispositions are in the earlier revisions of this file. What they established and this revision keeps: the host-local verification view; one definition of "verified" with anchors and anchored policies; the trust-class filter; the pinned path; snapshot version 3 as an ordered list; `ocx_script` as the home of the matcher vocabulary; stub-first work packages with one owner per hot file.

**Architecture review before planning (2026-12-04).** The record was read whole against the discussion's requirements and decisions. Its code claims were checked by reading the source at the 0.6.x tags (all nine for the managed-config fetch, the snapshot reader and the config parser, v0.6.0 and v0.6.8 for the rest) and at `HEAD` (`[S]`), and by running the released 0.6.8 binary against zot and `registry:2` (`[E]`). A second, independent pass then re-read the code behind every `[S]` statement: none was contradicted, and twelve were narrowed to what the code does. Nothing is deferred: each finding is fixed in the section named.

| Severity | Finding | Change |
|---|---|---|
| Block | The verdict, evidence and heal protocol failed closed on routine states (two binaries on one home, or an upgrade that changes the policy encoding, left every command at 78 until a refresh), needed a repair step with a second context initialisation before the managed gate on every command, and its refresh wrote rule-set pins before the chain pointer: an ordering across two stores, not one commit point | Replaced by verification at the boundary: § 6.2, § 7.9, § 7.11.5, § 7.12. Basis: a package is verified in the pull, the result is recorded, and use only asks whether the record exists `[S]` |
| Block | The patch-world table let a far tier's rule source lose to a nearer registry and the reverse in ways its own reasons contradicted, and it did not say what a new child of a 0.6.0–0.6.5 parent does with the `OCX_PATCHES` that parent writes `[S]` | § 7.13: the nearest tier that makes a patch statement decides; one fold |
| Block | The env `default` modifier let a publisher break 0.6.x hosts: every 0.6.x binary refuses a package whose metadata declares a modifier type it does not know `[S]` | Moved out of this record (§ 19.3) |
| Block | The SSRF guard on registries only a document names refused a second registry on a private address, against the owner's "other registries, it's just a normal case" | Cut (§ 7.9, § 12.1) |
| Block | The `[[trust.policy]]` example had signers without `kind`, which no binary accepts `[E]` `[S]`; a legacy payload carrying one fails every 0.6.x host | § 7.2.1 corrected; § 7.11.2 and R4 state the two rules for a policy in a legacy payload |
| Block | § 11.3 said a local `config.toml` ignores `[facts]` and `patches.sources`; § 7.2.2 honours them | § 7.2.2 and § 11.3 agree: honoured |
| Block | Three behaviour claims were wrong against the code: an unreachable registry exits 75, not 69; `ocx patch sync --offline` is refused, not a no-op; no `locks/patch-state` exists `[S]` | § 7.9, § 7.12.3, § 9.7, § 13.3 |
| Warn | Verification at the boundary alone left a document accepted without a signature in use after `signatures = "required"` was set, for as long as its refresh was refused | § 7.11.5: where signatures are `required`, a layer or pin without a recorded pass is not used. Basis: the marker check of the package path `[S]` |
| Warn | High-water marks blocked hosts after an admin's own mistake and needed a per-host reset flag | Cut; a downgrade warning stays (§ 12.3) |
| Warn | A zero-layer manifest must carry `"layers": []`: zot answers 400 without the key `[E]` | § 7.1.2 |
| Warn | `Version::parse` silently drops a minor or patch beyond `u32` and reads `+` as the build separator `[S]`; the version spec did not say so | § 7.5.1, § 7.5.2, vectors in § 7.5.3 |
| Warn | A second "release order" existed only for the `requires` gate and the high-water mark | One comparison (§ 7.5.2) |
| Warn | Script budgets shared across rule sets and invocations made an outcome depend on what else is composed; "never panics" does not hold for the engine `[S]` | Per-call limits; the residual is stated (§ 7.6) |
| Warn | `ocx clean` needed matchers, facts and script handling to root companions, and today's root walk returns early without a version 1 registry `[S]` | § 7.12.4, § 9.6: clean roots what rooted rule sets name |
| Warn | A document's primary tag had to be a full version, stricter than `ocx package push` `[S]` | Parity (§ 7.1.3) |
| Warn | Copy commands, four notices and a companion lint added surface without changing an outcome | Cut (§ 19.5) |
| Warn | Evidence labels pointed at worker reports that are not files | Replaced by `[E]` and `[S]` (Contents) and by § 20.2 |
| Warn | Work packages: one package served the cut modifier, the refresh waited for admission, and no package owned the loader call sites' new argument | § 18.2: WP5 unused, WP7 and WP8 parallel, WP0f owns the call sites |
| Suggest | § 20 and this appendix carried five rounds of review narration; § 17 fixed a suite-floor count before the tests exist | Condensed; the count is WP12's |

**Plan-time corrections (2026-12-04, `/hex-plan`).** Discovery for the plan read the files the work packages name. Each correction below fixes a hole in this record; none changes a decision.

| Finding | Change |
|---|---|
| `.github/workflows/verify-deep.yml` is template-owned and only calls `deep-repo.yml`; the 0.6.x matrix leg cannot go there | § 15.9 and WP12 name `deep-repo.yml` |
| `Publisher`'s signature change in WP4 would break the build at `package_push.rs` and `managed_config/publish.rs` until WP7 and WP9 land; `publisher.rs` and `cascade.rs` (where the platform manifest is staged) were in no package | WP0d carries the signature and its callers; WP4 owns `publisher.rs` and `cascade.rs` |
| The crate READMEs' "May depend on" rows are a fourth compared site; both `BUILD.bazel` files use `all_crate_deps` and carry no list | § 10, WP0 |
| `crates/ocx_test_support/fixtures/` does not exist and no package wired fixtures into Bazel | § 18.1: `data/patch_config_v2/` under the existing `:data` target, wired by WP0 |
| `contract/baseline/**` is written only by the release-time `task contract:rotate` | WP13 writes goldens and the ledger, never the baseline |
| `ocx_oci/src/client.rs` (mod line), `ocx_package_manager/src/lib.rs` (mod line), `ocx_script/src/engine.rs` (`dialect()` is private) and `ocx_package_manager/src/managed_config.rs` had no owner | WP0, WP0b, WP7 |
| P5 holds by the source | § 20.2 P5 marked resolved |
| There is no `previous_release` pytest fixture | § 15.9 names the module and `run_previous_in` |
| One 0.6.x module would carry about twenty cases across two subsystems | § 15 table: split into `test_compat_v06_config.py` and `test_compat_v06_patches.py`, so they run as two concurrent Bazel targets |

**Execution-time corrections (2026-12-04, `/hex-execute`).** Each fixes a hole found while building; none changes a decision.

| Finding | Change |
|---|---|
| § 7.12.2 `current.toml` stored no record of a pin's replaced digest or of a diamond's other arms, so `ocx config why` (§ 7.14 `pins[]`, `deduplicated[]`) could not be filled from host state | `[[layers]]` gains four additive optional keys written by the refresh: `pin_entry` (the `extends` entry text of the overriding pin), `replaced_digest`, `replaced_in` (the document whose entry the pin replaced) and `also_via` (every non-first path). Readers that predate them ignore them; `format` stays 1 |
| § 9.7 `document_not_found` row | Listed `config upgrade` among the commands that exit 79 for an absent document, while § 7.8.3 and the closing note of § 9.7 made an unreachable or absent successor candidate `unreadable` with exit 0; since 2026-12-13 such a candidate fails the command with the exit code of its cause (79 when absent). found by a user wave scripting against the codes. |
| § 13.2 "referrers examined per document" = 32 | Document signature verification runs through `ocx_sign`, which examines at most 8 signature candidates per subject (`MAX_SIGNATURE_CANDIDATES`); the stricter shared cap applies, and the unused 32 constant was removed (review R, RF-C) |
| § 9.7 slug table | Lacked three slugs the binary carries: `config_push_platform_requires_legacy` (64), `patch_snapshot_malformed` (65) and `document_push_tag_overwrite_refused` (81). Rows added; the table now matches the exit registry for the config, patch and document families. |
| § 13.1 rule-set read and declarative matching budgets (3 ms and 1 ms p95) | The design budgets stand. The stored compiled form and the per-rule-set field index are built; matching is within its budget, and the rule-set read carries Amendment A in § 13.1 |

## Amendment 2026-12-10 — no pinned path

Owner decision. A config layer behind a movable tag has the capabilities of one behind a digest, as does the flat payload. Adopting a source trusts its publisher; signature requirements are a separate setting.

**Superseded.** The "pinned path" of § 7.2.2: the computation (`pinned_path_flags`, the walker's per-edge flag), the persisted `pinned_path` key of `state/config-chain/current.toml` (an old file carrying it still loads: the format is tolerant of unknown keys) and the rule that `trusted_root_json`, `fulcio_url`, `rekor_url`, `rekor_upload = false`, index-signing loosening and consent grants need a pinned path. The managed guards no longer take a `pinned` argument; `guard_managed_index_signing` and `guard_managed_shell_consent` are deleted. The risk row "digest-pinned settings granted by a movable parent" is closed by acceptance, not mitigation.

**Kept.** `seed_digest` and the identity gate against a digest-pinned seed, and the signature gate on what enters accepted state (§ 7.11), which `verified_by` records.

**Accepted residual.** Whoever can move a tag any layer of the chain is reached through can change the Sigstore trust root and endpoints, index routing and signers, and the consent grants of every host that follows the chain.

**Superseded (second owner decision, 2026-12-10).** The trust-class filter of § 7.2.3 and § 9.4: `filter_trust_class`, `LayerRole`, the two drop reasons for an unverified base, the warning and the `ocx config why` entries that reported them. A config document loads whole or not at all; the only reason not to load one is a required signature that fails (§ 7.11.5). Nothing is dropped, narrowed or filtered from a document because it is unsigned or unverified, so an unsigned base keeps its `[[trust.policy]]`. **Kept:** `floor_signatures_to_host_local` (a layer never lowers the host-local `signatures` setting) and the required-signature gate. `dropped_policies` in the `config why` report now lists only keys the host-local floor overrode.

**Superseded (third owner decision, 2026-12-10).** The anchoring of § 7.11.3: `DelegatedPolicy::anchored`, the `Uncovered { unanchored }` decision and the rule that a policy declared by an unverified, non-anchor document never covers. A policy covers a document whatever the signature state of the layer that declared it. A child validly signed under a policy from an unsigned base is recorded `verified_by`; with a missing signature it is refused (81), with an invalid one (65). With no applicable policy and no `required`, the signature is not read and the document is unverified. A `required` setting with no policy still refuses. The laundering route of § 9 (an unverified base naming a second base with an attacker key) is accepted: the base is adopted by a host that trusts its publisher, and what it signs verifies under what it declared.

## Amendment 2026-12-29: legacy writers end at 1.0.0

Owner decision. One command publishes both patch formats, the way `ocx config push` publishes both config formats, and both writers of an older format carry an end date.

```text
0.6     ocx patch publish --descriptor d.json --global
        ocx patch publish --descriptor d.json ocx.sh/cmake
        ocx patch test --descriptor d.json ocx.sh/cmake
0.7.0   ocx patch push --legacy --global d.json
        ocx patch push --legacy --base ocx.sh/cmake d.json
        ocx patch test --legacy --base ocx.sh/cmake d.json
        ocx patch test --base ocx.sh/cmake r.toml
```

**Superseded.** Q10's second half: `patch publish` is removed before the first 0.7 release and answers with a tombstone. Its report root `PatchPublishReport` goes with it; the push reports `PushReport` with `kind = "patch_descriptor"`, and the rule count is no longer reported.

**Added.** `--legacy` on `config push`, `config test`, `patch push` and `patch test` selects the older format of that command. It warns once on stderr, stays visible in help with a `(deprecated)` prefix, and publishes its removal release, 1.0.0, in `cli.json`. Each use is an `EndingFlag` row in `command/deprecated.rs`: it ends with the format it selects, so there is no renamed twin to hide it behind.

**One name.** The flag was `--legacy-package` on the config commands and `--legacy-descriptor` on `patch push` until this amendment; neither was released, so neither has a tombstone or an alias. Those names said how OCX stores the result, which the person typing the flag does not decide. For the same reason no text, slug or argument id of the flag says "package". It takes no value: every command has exactly one older format, and `--legacy=NAME` can be added later without changing plain `--legacy`.

**`patch test` takes the shape of `patch push`.** The file is positional and the base is `--base`. `--rules` was unreleased and is gone; `--descriptor` was released and answers with a tombstone.

**Kept.** The wire format of the version 1 descriptor, its fixed place, and reading it.

**An older format is never signed.** `config push --legacy` and `patch push --legacy` refuse `--sign` and its modifiers. `config push --legacy --sign` used to push unsigned and exit 0.

**Accepted deviation.** `--global` on `patch push` means every base, while the root `--global` selects the global toolchain. One flag name should have one meaning (rule FAM-VOC-02). `patch publish` already spelled it this way in 0.6, and the flag is valid only with `--legacy`, so it ends with it in 1.0.0.

**Rejected.** Two commands with a deprecated `patch publish`: the interface freezes at 0.7.0, and two verbs for one action would have been frozen with it.

## Changelog

| Date | Author | Change |
|---|---|---|
| 2026-12-04 | architect worker (`/hex-architect` xhigh) | Initial draft, Status Proposed |
| 2026-12-04 | architect worker (`/hex-architect` xhigh) | Four revision passes after the design panel and its re-validations (Appendix A, first paragraph) |
| 2026-12-04 | architecture review before planning | Verification moved to the boundary; verdicts, evidence, the heal step, high-water marks, the copy commands, the SSRF guard and the env `default` modifier removed; one patch-world rule; code claims checked against the 0.6.x tags and the released 0.6.8 binary; plan-time checks listed (§ 20.2, Appendix A) |
| 2026-12-04 | `/hex-plan` (xhigh) | Accepted under goal-loop authority; plan-time corrections (Appendix A, last table) |
| 2026-12-07 | owner decision | The `always` matcher kind was added before the first release of rule sets, so it is part of `api = 1`. A missing or empty `when` stays refused. A `never` kind was rejected: an `always` matcher in `unless` switches a rule off, and `ocx patch push` lints it |
| 2026-12-10 | owner decision | Pinned path removed: a floating source has the capabilities of a digest-pinned one (Amendment 2026-12-10) |
| 2026-12-10 | owner decision | Trust-class filter (§ 7.2.3) removed: a document loads whole or not at all (Amendment 2026-12-10, second paragraph of Superseded) |
| 2026-12-10 | owner decision | Policy anchoring (§ 7.11.3) removed: a policy covers a document regardless of the signature state of its declaring layer (Amendment 2026-12-10, third paragraph of Superseded) |
| 2026-12-29 | owner decision | `ocx patch publish` folded into `ocx patch push --legacy`; `ocx patch test` takes the same shape; one `--legacy` flag on all four commands, removed in 1.0.0 (Amendment 2026-12-29) |
