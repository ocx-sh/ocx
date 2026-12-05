# Research: Prior art for a centrally managed patch/config system (selectors, fallback, fleet variation, precedence, env merging, reproducibility, format evolution)

## Metadata

**Date:** 2026-11-30
**Domain:** packaging
**Triggered by:** Redesign discussion on org-published configuration and "patches" that adjust third-party packages across a fleet, while staying deterministic and reproducible.
**Expires:** 2027-05-30 (re-verify; doc pages tracked "latest"/"stable")

Scope note: findings only. No recommendation, no ranking (per brief). "V" = verified from a primary document fetched in this session; "S" = secondary/blog/search summary; "U" = unverified claim. Sources older than ~18 months (before ~2025-05) flagged `[OLD]`. Most vendor doc pages are undated "latest" and read as current.

## Direct Answer

Not applicable (landscape only). The per-axis findings list FOR / AGAINST for each approach found.

---

## A. Selecting which artifacts a rule applies to

**Kubernetes label selectors** (V) https://kubernetes.io/docs/concepts/overview/working-with-objects/labels/
- Keys on: arbitrary string labels. Operators `in`, `notin`, exists, `!key`; comma = AND; "there is no logical OR". Label values <= 63 chars, restricted charset.
- FOR: tiny closed grammar, trivially evaluable, no version scheme at all.
- AGAINST: `notin` matches objects that lack the key entirely ("all resources with no labels with the `tier` key") - a missing key is a match, which surprises authors writing exclusions. No OR (needs several rules).

**Kubernetes ValidatingAdmissionPolicy / CEL** (V) https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/
- Keys on: any field of the object via CEL; `matchConstraints` (resource rules) plus `matchConditions` (CEL, all must be true). `has()` for field presence, `in` for map keys, `object.?a.b.orValue()` optional syntax (1.29+).
- FOR: expressive; static type-check at definition time reports undefined fields in `status.typeChecking`.
- AGAINST: type check "does not affect the policy behavior in any way" and does not apply to CRDs; no wildcard checking, max 10 matched types. Expressiveness moves the failure to runtime (see axis B).

**Renovate `packageRules`** (V, read from repo docs source) https://github.com/renovatebot/renovate/blob/main/docs/usage/configuration-options.md (sections `packageRules`, `matchCurrentVersion`, `allowedVersions`)
- Keys on: package name (glob, `/regex/`, `!negation`), datasource, manager, current version/range, update type, etc. Matchers inside one rule are ANDed; all rules are evaluated and "later rules may override configuration options from earlier ones". A matcher with positive patterns needs >= 1 positive hit; any negative pattern hit vetoes ("even if a positive match also occurred"). Glob and exact names are case-insensitive.
- Version ranges: "must follow the versioning scheme used by the matched package(s)" (e.g. Gradle `[,7.0)` not SemVer `<7.0`); scheme comes from the manager or datasource default. `matchCurrentVersion` resolves from lock file, then resolved version, then current value; `matchCurrentValue` matches the raw string.
- FOR: explicit regex escape hatch (`/^1\./`, `!/^0\./`) for odd version strings; raw-value matcher exists beside version matcher.
- AGAINST: the scheme dependency means one range string means different things per package; the fetched docs state nothing about what a non-parseable version does in `matchCurrentVersion` (U - behaviour not documented in the pages read). `allowedVersions` and `matchUpdateTypes` cannot share a rule.

**Spack `when=` and version ranges** (V) https://spack.readthedocs.io/en/latest/packaging_guide_creation.html
- Keys on: full spec constraints (version, variants, compiler, deps). `@1.2:1.4` closed range, `@1.2:` open, `@3` matches any 3.x.y, `@=1.0` exact. Ordering: numeric component-wise, strings sort below numbers, `develop/main/master/head/trunk/stable` sort above all numeric, `1.2rc1 < 1.2`. Infinity names are not picked as "latest" unless asked for.
- FOR: one defined total order that also covers non-numeric names; ranges overlap-friendly; `patch()` takes `when=`.
- AGAINST: `@1.0` also matches `1.0.1` (prefix semantics) - authors must know to use `@=`.

**Gradle component metadata rules** (V) https://docs.gradle.org/current/userguide/component_metadata_rules.html
- Keys on: module group+name via `withModule`/`all`; version read in code from `context.details.id.version`. Applied "after a module's metadata is downloaded, but before it's used in dependency resolution". `@CacheableRule` makes results cacheable; "A rule should always be cacheable". Settings-level rules vs project rules conflict only warns (`PREFER_SETTINGS`) or fails (`FAIL_ON_PROJECT_RULES`).
- FOR: version logic is code, so any scheme works; cache contract is explicit.
- AGAINST: no declarative version selector; page does not say what a throwing rule does (U).

**Conan pattern-scoped conf** (V) https://docs.conan.io/2/reference/config_files/global_conf.html
- Keys on: package reference pattern (`zlib/*:conf=value`, `*:`). "The order matters": a specific pattern before `*` is overridden by the later general one. Operators `=`, `+=` (append), `=+` (prepend), `*=` (dict update), `=!` (unset). Precedence: CLI `-c` > profile > global.conf > `conf_info` of tool_requires; `!` suffix lets a recipe override the profile.
- FOR: operators for list/dict composition and unset exist in the grammar itself.
- AGAINST: order-sensitive; docs give no further matching rules beyond examples.

**Nix overlays** (V) https://nixos.org/manual/nixpkgs/stable/#chap-overlays
- Keys on: attribute name only (override `boost` by assigning `boost`). `final`/`prev`; "order of the overlays can be significant"; overlays are applied in list order, directory overlays lexicographically.
- FOR: no selector language to get wrong; composition is a fixed-point function.
- AGAINST: no version/label selection (a name is all you have); `pkgs.extend` recomputes the fixpoint (cost); overlays in NixOS config do not reach `nix-env`.

**Bazel module overrides** (V) https://bazel.build/rules/lib/globals/module#single_version_override
- Keys on: module name; `single_version_override(module_name, version, registry, patches, patch_strip)`; patches must live in the root project, apply in list order. Overrides "only take effect in the root module" - a dependency's own overrides are ignored. Version syntax: relaxed SemVer.
- FOR: authority is structurally limited to the root module; a dependency cannot patch its dependents' graph.
- AGAINST: patch targets are named modules, not selectable by property; patching is by diff, which breaks when upstream changes.

**Homebrew** (V) https://docs.brew.sh/Formula-Cookbook
- Keys on: platform/OS version blocks (`on_macos`, `on_sequoia :or_newer`, `on_system`); `patch` blocks with `:backport`/`:unofficial`; "Always justify a `patch` with a code comment"; "Always use a block instead of a conditional". `version_scheme` exists for when a scheme "fails to recognise a new version as newer".
- FOR: version-scheme escape hatch is a first-class field.
- AGAINST: selectors are inside the package definition (curated, single-owner), not an external fleet rule.

---

## B. Behaviour when a selector cannot be evaluated

**Kubernetes `failurePolicy`** (V) https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/
- "`failurePolicy` defines how mis-configurations and CEL expressions evaluating to error ... are handled. Allowed values are `Ignore` or `Fail`"; default `Fail`. `Ignore`: request proceeds; `Fail`: request rejected.
- `matchConditions` error rule: any condition false -> policy skipped; otherwise error -> `Fail` rejects without evaluating, `Ignore` proceeds and skips the policy. `namespaceObject` is null in match conditions.
- FOR: rule author chooses per policy; documented 3-way semantics.
- AGAINST: `Fail` default means an erroring policy blocks writes; a policy author's mistake becomes an availability event.
- Webhook counterpart (V for default only via secondary): https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/ - page fetch truncated before the failurePolicy section (U for exact text).
- Incidents (S, none primary): a validating webhook with `failurePolicy: Fail` whose pods were down rejected every write including the fix (Kubelings replay of a Jetstack account, unverified against the original): https://labs.iximiuz.com/courses/kubelings-dbd840c8/module-06/incident-webhook-outage ; "validating webhook blocks the ConfigMap that would fix it": https://dev.to/infraforge/when-a-validating-webhook-blocks-the-configmap-that-would-fix-it-4oe9 ; mitigation lists (exclude system namespaces, replicas, tested recovery path): https://oneuptime.com/blog/post/2026-02-09-webhook-failurepolicy-ha/view ; Gatekeeper fail-open vs fail-closed: https://oneuptime.com/blog/post/2026-07-25-gatekeeper-fail-open-fail-closed/view . The same sources disagree on the right default (Fail for security-critical, Ignore for most policy checks).
- FOR Ignore (S): policy bug cannot take the platform down. AGAINST Ignore (S): compliance treats a bypass as an audit event; silent loss of enforcement.

**Label selectors (axis A)**: missing key is not an error, it is a defined result (`notin` true, `in` false). (V) same URL as above. FOR: no error path exists. AGAINST: the "true on missing" result is the wrong default for a deny-list rule.

**Gradle / Bazel / Renovate**: no documented failure policy found in the pages read (U). Bazel `multiple_version_override`: a dependency version above every allowed version "causes an error" (V) https://bazel.build/rules/lib/globals/module#single_version_override - an example of fail-hard on unmatched.

**Kustomize patches** (V) https://kubectl.docs.kubernetes.io/references/kustomize/kustomization/patches/ - target `name`/`namespace` are anchored regexes; the page does not say what happens when a target matches nothing (U).

---

## C. Fleet variation over a shared base

**Puppet Hiera** (S/partial V) https://puppet.com/blog/debugging-hiera-redux ; https://help.puppet.com/core/8/Content/PuppetCore/hiera_merging.htm (page body not retrievable, only "merge behavior and interpolation are important")
- Model: ordered hierarchy keyed on facts; first-found or merged; `puppet lookup --explain` is the debug tool; Puppet advises short hierarchies. Global -> environment -> module layers: every source in the global layer is searched before environment layer (S: Packt https://subscription.packtpub.com/book/cloud-and-networking/9781788831864/4/ch04lvl1sec36/global-environment-and-module-layers).
- FOR: data separated from code; explain tooling exists. AGAINST: debugging is "a pain" (S: https://www.oreilly.com/library/view/troubleshooting-puppet/9781784398651/ch04s03.html `[OLD]`); no source found for a scaling complaint beyond that.

**Ansible variable precedence** (V) https://docs.ansible.com/ansible/latest/playbook_guide/playbooks_variables.html#understanding-variable-precedence
- 22 levels (role defaults lowest, extra vars "always win"). Page advises "define each variable in one place". Dict merge: default `hash_behaviour=replace`; `merge` exists but docs state intent to "eventually deprecate and remove this setting" and recommend the `combine` filter (V) https://docs.ansible.com/ansible/latest/reference_appendices/config.html#default-hash-behaviour
- FOR: one global total order, extra vars as emergency override. AGAINST: 22 levels; the vendor itself steers users to avoid precedence; dict deep-merge discouraged.

**Salt pillar/grains** (V partial) https://docs.saltproject.io/en/latest/topics/pillar/index.html
- Pillar targeted by top file matchers (glob, grains); files "applied in the order they are listed"; lists replaced by default, dicts recursively merged; `pillar_merge_lists` changes list behaviour. The grains page only says "See Is Targeting using Grain Data Secure?" (V https://docs.saltproject.io/en/3006/topics/targeting/grains.html); that FAQ text was not retrieved. Search summary (S): grains "can be set by users that have access to the minion configuration files ... less secure".
- FOR: separates master-held data from minion-reported facts. AGAINST: targeting a policy on a fact the machine itself reports lets the machine select its own policy (S/U on exact wording).

**Kustomize** (V) https://kubectl.docs.kubernetes.io/references/kustomize/kustomization/patches/ - base + ordered patches (strategic merge or JSON6902); JSON6902 always needs a target; regex-anchored names. FOR: overlay is a pure transform of a shared base. AGAINST: strategic merge may need an openapi config for custom resources; no-match behaviour undocumented.

**Helm values layering** (V) https://helm.sh/docs/helm/helm_install/ - right-most `-f` / `--set` wins; a later list assignment replaces the earlier list rather than combining; null handling not described. FOR: trivial rule. AGAINST: lists cannot be extended by a later layer.

**chezmoi templates** (V) https://www.chezmoi.io/user-guide/manage-machine-to-machine-differences/ - Go templates over `.chezmoi.hostname/os/arch`; `.chezmoiignore` is itself a template and is inverted ("chezmoi installs everything by default", use `ne`); a template that renders empty removes the target file; `chezmoi execute-template`, `chezmoi data`, `chezmoi ignored` for debugging. FOR: full conditionals, local dry-run tooling. AGAINST: inverted-ignore logic "can read backwards"; empty render deletes the file.

---

## D. Central policy vs local machine settings

**Chrome / Edge** (V) https://support.google.com/chrome/a/answer/9037717
- Default order: platform, machine cloud, OS-user, cloud-user; top of hierarchy applies. "a mandatory policy still overrides a recommended policy". Order changeable via `CloudPolicyOverridesPlatformPolicy` / `CloudUserPolicyOverridesCloudMachinePolicy`. Merging is opt-in per policy (`PolicyListMultipleSourceMergeList`, `PolicyDictionaryMultipleSourceMergeList`, only for a fixed set); "machine and user policies can not be merged if they do not originate from the same Admin console". The page does not describe how `chrome://policy` displays conflicts (U).
- FOR: two-strength model (mandatory/recommended) lets central pick who may decide; merge limited by provenance. AGAINST: precedence itself is configurable by policy.

**Windows Group Policy** (V, `[OLD]` 2012 archived page) https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-server-2008-R2-and-2008/cc731076(v=ws.10) - "Block Inheritance" stops higher GPOs flowing to a child; "GPO links that are enforced cannot be blocked from the parent container"; blocked containers show a blue exclamation mark in the console. FOR: the strong flag (Enforced) is held by the parent, lower admins cannot defeat it. AGAINST: LSDOU order and `gpresult` reporting were not covered by the page read (U).

**Nix module priorities** (V, read from nixpkgs source) https://raw.githubusercontent.com/NixOS/nixpkgs/master/lib/modules.nix - `mkOptionDefault = mkOverride 1500`, `mkDefault = mkOverride 1000`, plain definition priority 100, `mkForce = mkOverride 50`, `mkVMOverride = mkOverride 10`; lowest number wins. Conflicting equal-priority definitions of a unique option error out: "is defined multiple times" naming files (V) https://nixos.org/manual/nixos/stable/#sec-option-definitions . FOR: conflict is a build-time error with file names; weaker/stronger is expressed by the module author. AGAINST: any module can `mkForce`; strength is decided by whoever writes the definition, not by an authority.

**apt pinning** (V) https://manpages.debian.org/trixie/apt/apt_preferences.5.en.html - priorities: >=1000 allows downgrade, 990-999 installs even outside target release, <0 prevents install, 0 undefined; "The first specific-form record matching an available package version determines the priority"; generic-form takes the maximum. `apt-cache policy` not covered on the page (U). FOR: explicit numeric scale plus a negative "never" value. AGAINST: two matching modes (first-specific vs max-generic) in one file.

**systemd drop-ins** (V) https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html - /etc over /run over /usr/lib; same-name files mask; lexicographic order across names; empty assignment resets list options. FOR: file-name-ordered, vendor/admin split by directory. AGAINST: a "reset" assignment in one drop-in silently discards all earlier ones. `systemd-delta`/`systemctl cat` not covered on the page (U).

**MDM profiles**: not researched (see negative).

---

## E. Merging into environment variables and option strings

**Lmod** (V partial) https://lmod.readthedocs.io/en/latest/050_lua_modulefiles.html - `prepend_path`/`append_path` with optional priority, `remove_path` (both load and unload), `pushenv` saves previous value in a hidden variable so unload restores it; unload removes only what load added. The page does not document duplicate handling, `allow_dup`, reference counting or idempotency (U).

**Spack module environment rules** (V) https://spack.readthedocs.io/en/latest/module_file_support.html - `set`, `prepend_path`, `unset` keyed by spec pattern; `all` block always evaluated first, others top to bottom; trailing `::` on a pattern clears earlier matches; `prefix_inspections` apply only if the subdirectory exists; `LD_LIBRARY_PATH` omitted by default because RPATHs make it unnecessary. FOR: precondition on a filesystem fact (dir exists) is built in. AGAINST: page warns unexpected interactions "are hard to debug".

**Nix `makeWrapper`** (V, from nixpkgs source `make-wrapper.sh`) https://raw.githubusercontent.com/NixOS/nixpkgs/master/pkgs/build-support/setup-hooks/make-wrapper.sh - `--prefix/--suffix ENV SEP VAL`, `--set`, `--set-default` ("only adds VAR if not already set"), `--unset`, `--run`. "A value which is already part of the list will not be added again"; suffix then leaves the list untouched, prefix moves the last matching instance to the front and leaves other duplicates. FOR: idempotent list append, a conditional-on-current-content operator exists (`--set-default`). AGAINST: prefix reorders an existing entry (changes search order), leaves other duplicates.

**systemd** (V) https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html - `Environment=`: later assignment overrides, empty string resets; `EnvironmentFile=` overrides `Environment=`; `PassEnvironment=` is overridden by both; `UnsetEnvironment=` "applied as final step", can undo any source. There is no append operator; a list is of whole `VAR=value` assignments.

**Conda activation** (V partial) https://docs.conda.io/projects/conda/en/stable/dev-guide/deep-dives/activation.html - `activate.d`/`deactivate.d` scripts, stack tracked by `CONDA_SHLVL`/`CONDA_PREFIX_n`, deactivate scripts run first then PATH restored. `env_vars.d`/`CONDA_BACKUP_*` not on this page (U).

**JVM option variables**
- `JDK_JAVA_OPTIONS` (V) https://docs.oracle.com/en/java/javase/21/docs/specs/man/java.html - "prepends its content to the options parsed from the command line"; launcher prints a reminder to stderr; disallows main-class/exit-without-main options; read only by the `java` launcher; supports `@argfiles`.
- `JAVA_TOOL_OPTIONS` (V) https://docs.oracle.com/en/java/javase/21/docs/specs/jvmti.html#tooloptions and https://docs.oracle.com/en/java/javase/23/troubleshoot/environment-variables-and-system-properties.html - split at white space with single/double-quote rules; prepended by `JNI_CreateJavaVM` so launcher-handled options (`-client`/`-server`) cannot be set; "Multiple tools may wish to use this feature, so the variable should not be overwritten, instead, options should be appended"; implementations may disable it when effective and real user/group IDs differ.
- Duplicate/conflicting flags: Oracle pages read state no general "later wins" rule and no cross-variable precedence (V negative). Secondary: command line beats `JDK_JAVA_OPTIONS`, which beats `JAVA_TOOL_OPTIONS`; other JDK tools read only `JAVA_TOOL_OPTIONS` (S: https://www.baeldung.com/java-jdk_java_options-vs-java_tool_options); OpenJ9 states rightmost wins (S: https://eclipse.dev/openj9/docs/cmdline_specifying/). One SO answer claims `_JAVA_OPTIONS` beats the command line (S, conflicting, about a different variable).
- FOR env-var route: the only injection point for embedded/launched-in-script JVMs. AGAINST: no single documented ordering; behaviour differs per tool and per JVM vendor.
- Conditioning on current content: found only `--set-default` (Nix, V), Lmod `pushenv` save/restore (V), Spack `prefix_inspections` dir-exists (V). No incident write-up of content-conditioned change found (U).

---

## F. Reproducibility vs centrally updated policy

- **Nix flakes** (V) https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-flake-lock.html - `nix flake lock` only adds missing entries; `nix flake update` changes existing; `--no-update-lock-file` forbids changes. Page does not state lock contents beyond commit hashes or that configuration modules are pinned (U). FOR: updating is an explicit command. AGAINST: no mechanism for out-of-band urgent push to pinned machines is described.
- **Bazel lockfile** (V) https://bazel.build/external/lockfile - `MODULE.bazel.lock` records `registryFileHashes` and module-extension inputs/outputs; modes `update` (default), `refresh`, `error` ("never changes the lockfile or performs network requests"), `off`; "resolution algorithm is fully deterministic when given the same inputs and all remote inputs are hashed". FOR: registry contents are hash-pinned, `error` mode makes drift a failure. AGAINST: extensions marked `reproducible` "may still perform network requests".
- **mise** (V) https://mise.jdx.dev/dev-tools/mise-lock.html - lock records tool versions, URLs and checksums only; "covers tools, not your application's dependencies"; `mise install --locked` fails instead of resolving; settings/env are not recorded in the lock (inferred from the page). FOR: strict mode exists. AGAINST: config/env policy sits outside the lock.
- **Renovate**: shared preset pinning (`extends` with tag) could not be confirmed from the presets page (U). Renovate resolves `currentVersion` from lock file first (V, axis A URL), i.e. it treats the lock as truth and proposes changes as PRs.
- **Chrome policy / OS config management**: pushed state, no lockfile; page read covers precedence, not version recording (negative).
- **GitHub Actions SHA pinning** (V) https://docs.github.com/en/actions/security-for-github-actions/security-guides/security-hardening-for-github-actions - pinning to a full SHA mitigates backdoor risk; a workflow dependency lockfile "supersedes" SHA pinning where adopted. Adjacent evidence for pin-by-content vs pin-by-name.
- Urgent updates reaching pinned machines (certificate rotation): no documented mechanism found in any source above (negative).

---

## G. Evolving an OCI-stored artifact format without breaking old clients

**OCI image-spec** (V) https://github.com/opencontainers/image-spec/blob/main/manifest.md
- `artifactType` MUST be set when `config.mediaType` is the empty descriptor; implementers fall back to `config.mediaType` for older artifacts. Implementations "MUST NOT error on encountering an `artifactType` that is unknown"; MUST NOT parse content of an unknown `config.mediaType`, treat as opaque. FOR: unknown-type tolerance is normative, so new types are safe to add. AGAINST: tolerance means an old client skips new content silently rather than failing.

**Helm OCI** (V) https://helm.sh/docs/topics/registries/ - config `application/vnd.cncf.helm.config.v1+json`, chart layer `application/vnd.cncf.helm.chart.content.v1.tar+gzip`, optional provenance layer. Version lives in the media type (`v1`). Page not updated for Helm 4. Helm's earlier experimental-OCI history not sourced (U).

**cosign / sigstore** 
- Bundle spec (V) https://github.com/sigstore/cosign/blob/main/specs/BUNDLE_SPEC.md - media type `application/vnd.dev.sigstore.bundle.v0.3+json`; manifest needs `artifactType`; referrers API primary, `404` means no referrers support and client maintains the referrers-tag fallback list. Version is inside the media type string.
- Legacy signatures (V) https://github.com/sigstore/cosign/blob/main/specs/SIGNATURE_SPEC.md - tag `sha256-<digest>.sig`; "multiple signatures works but is racy"; spec does not mention referrers.
- v3 (V) https://blog.sigstore.dev/cosign-3-0-available/ (2025-10-08) - `--new-bundle-format`, `--trusted-root`, `--use-signing-config` default on in v3, opt-out kept ("disable them if you want the old operation"), old functionality to be removed in v4; 2.6.x introduced them opt-in first. Pattern: opt-in release, default flip next major, removal the major after. The post does not address old verifiers.
- FOR: staged flag-flip gives a full major version of dual operation. AGAINST: old verifiers reading new bundles not addressed in the primary post (U).

**ORAS** (V) https://oras.land/docs/concepts/artifact/ - type "may be determined from `artifactType`"; when absent `config.mediaType` is used; "Before version 1.1 ... `config.mediaType` was used"; page says clients/registries "are in the process of implementing v1.1". Referrers fallback not on that page.

**Notation** (V partial) https://github.com/notaryproject/specifications/blob/main/specs/signature-specification.md - `artifactType: application/vnd.cncf.notary.signature`; for registries limited to OCI 1.0, `config.mediaType` must carry it; verifiers "SHOULD be able to list, inspect, and verify either the new or legacy format". Notation 1.0 vs RC tag-schema fallback not on the page (U).

**WASM OCI** (V) https://tag-runtime.cncf.io/wgs/wasm/deliverables/wasm-oci-artifact/ - config `application/vnd.wasm.config.v0+json`, layer `application/wasm`; no `artifactType`; goal "Have fall back if registries don't support artifacts (via config.media type)"; "v0 ... does not imply instability". Older variant in the wild: `...config.v1+json` / `application/vnd.wasm.content.layer.v1+wasm` (S: https://docs.rs/oci-wasm/0.3.0/src/oci_wasm/lib.rs.html and wasm-to-oci) - an example of two incompatible naming schemes coexisting.

**Version-in-field vs new media type (cross-system observation)**: Helm, sigstore, WASM all put the version in the media type string; none of the pages read uses a manifest-level version field. Dual publishing (legacy tag + referrers) is documented only for cosign (BUNDLE_SPEC fallback).

**`org.opencontainers.image.version` population and reliability**
- Definition (V) https://github.com/opencontainers/image-spec/blob/main/annotations.md : "version of the packaged software"; "MAY match a label or tag in the source code repository"; "MAY be Semantic versioning-compatible". No validation rule; values are strings, may be empty. Consumers must not error on unknown keys.
- Prevalence: no study with a percentage found (negative). Related datasets: Lin/Nadi/Khazaei, 3.36M Docker Hub images (S, `[OLD]` 2020) https://pacs.eecs.yorku.ca/pubs/pdf/lin2020docker.pdf - not confirmed to report label usage. Single-publisher example: Fedora sets values like "43" and "rawhide" (S, shows non-numeric values occur). Docker guidance on labels: https://www.docker.com/blog/docker-best-practices-using-tags-and-labels-to-manage-docker-image-sprawl/ (not read).

---

## negative:

- No primary postmortem found for a failurePolicy-caused outage; incident evidence is blog/lab level (S) and one lab replay is unverified against Jetstack's original.
- Renovate docs read do not state behaviour for a non-parseable version in `matchCurrentVersion`; Gradle does not state failure of a throwing rule; Kustomize does not state a no-match target result; Lmod page lacks duplicate/idempotency docs.
- Hiera merge page body, Salt "Is Targeting using Grain Data Secure?" FAQ, k8s webhook failurePolicy section, Nix `mkMerge`/`mkIf` docs, apt-cache policy, `chrome://policy` conflict display, GPO LSDOU/gpresult: not retrieved (page truncated, redirected or off-page).
- No source found that documents how urgent policy updates (cert rotation, endpoint change) reach pinned machines in Nix/Bazel/mise.
- No measured prevalence figure for `org.opencontainers.image.version`.
- Contradiction to note: Oracle docs give no `JAVA_TOOL_OPTIONS`/`JDK_JAVA_OPTIONS` ordering; all ordering claims are blog/SO tests, one of which (`_JAVA_OPTIONS` beats CLI) conflicts with the others for a different variable.
- Old sources: GPO page 2012 `[OLD]`; Hiera book 2016-era `[OLD]`; Lin 2020 `[OLD]`. WebFetch summaries of large pages come from a small model; quotes above were spot-checked only where a raw source (nixpkgs, Renovate repo) was read directly.

## leads:

- MDM profiles (Apple configuration profiles, Intune) precedence and conflict reporting - axis D gap; no source read.
- Kubernetes webhook `failurePolicy` primary section plus real postmortems (e.g. Jetstack/GKE original) - to firm up axis B incidents.
- Salt FAQ "Is Targeting using Grain Data Secure?" - bears directly on selecting rules by machine-reported facts.
- Nix `lib.modules` merge semantics (`mkMerge`, `mkIf`, `mkOrder`, type `merge`) and `nix flake` lock contents - axis C/F depth.
- Renovate shared-preset pinning (`github>org/repo#tag`) and `versioning` docs for non-parseable versions - axes A/F.
- Bazel registry `bazel_registry.json`/patches in BCR (patch drift when upstream changes) - axes A/F.
- Empirical scan of `org.opencontainers.image.version` coverage across a registry sample (Docker Hub/GHCR top images) - decide by data instead of spec text.
- ORAS/oras-go referrers fallback tag schema and Notation 1.0 behaviour on registries without referrers - axis G dual-publish mechanics.
- Windows GPO `gpresult`/RSOP and Chrome `chrome://policy` - how a user is told a local value lost (axis D reporting).
