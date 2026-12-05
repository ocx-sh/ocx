# Discussion: Patch and managed-config system, second generation

State: handed-off → loop · Updated: 2026-12-04
Participants: the owner and one assistant session; 2026-11-30 to 2026-12-04
Ratified: 2026-12-04 → loop
Confidence: ratified by the owner in conversation; decisions rest on code read between 2026-11-30 and 2026-12-04 and on five research files of 2026-11-30; nothing was built or run against a released 0.6.x binary

## Intent

Owner's statement, 2026-11-30, condensed without change of meaning. The
managed-config and patch system is adopted more widely than planned and its
design was not meant for enterprise use. It must be reworked without breaking
released 0.6.x binaries. What does not work today:

- Matching on tags or digests. Digests cannot be maintained by hand, tags are
  advisory, and a user can always pass a digest instead.
- Patches differ mostly by the version of the package they patch, and that
  version exists only in the tag, where it may be unknown or ambiguous.
- Managed configurations share most content and differ in nuances per
  environment. Today each variation is a full copy.
- Some machines carry specific configuration that a patch must not overwrite.
- The architecture feels cheap: ad-hoc OCI types, no impression of stability.

Owner's starting ideas, recorded as ideas and not as decisions: match on
package annotations with a list of well-known ones (version set by default,
mirror included); specialised matchers such as min/max version, where a parse
error means "did not match"; several matchers per patch, perhaps include then
exclude; general regex or wildcard matchers; user config, managed config or
environment variables as inputs that express fleet nuances to the matching
algorithm; optionality is easy for constants and hard for cases like "is this
flag already in `JDK_JAVA_OPTIONS`".

Stated tension: OCX aims to be deterministic and reproducible, and this feature
pulls against that. The key use cases are certificate updates, telemetry and
other endpoint URLs, and security settings such as allowed and trusted hosts.

Outcome shape chosen by the owner: an ADR, via `/hex-architect`. Changed by the owner on
2026-12-04: a goal loop, whose first step is that ADR.

## Requirements

One criterion per bullet; each is an owner requirement or decision recorded in Decisions and
Threads. A goal loop reads this list as its definition of done.

- Released 0.6.x binaries keep working against today's managed config package and today's patch
  descriptors, and a new binary that meets only those behaves as today.
- The managed config has its own OCI type, `config.v2`: the TOML config document is the config
  blob, no layers, on its own rolling tag line.
- A `config.v2` document can extend other config documents; transitive chains, diamonds that
  resolve to one version, the refusal of a version mismatch and the common-parent override work.
- The old package line can name a successor; a new binary announces it and moves by an explicit
  command; a successor that states a minimum OCX version is loaded only by a binary that meets
  it; there is no forced or dated move.
- Patch rules live in rule sets of their own OCI type (`patch.v2`), named by the config as
  sources; a rule matches the identifier, the annotations of the resolved platform manifest and
  the config's facts, never a tag or an index.
- Matching follows the decided semantics: all includes must hold, any exclude removes the
  package, the version matcher uses OCX's version grammar with version lines that include
  prereleases, a matcher answers yes or no with a reason, and `mode` (`strict`, `required`,
  `optional`) decides what fails a command.
- The Starlark matcher kind ships in the first version.
- `ocx package push` writes the well-known annotations on the platform manifest by default, the
  version above all, with an opt-out, and the default lives where the mirror's library path
  gets it.
- Both new artifact types are published with versions, rolling tags and cascade.
- Signature verification of config artifacts and rule sets is supported and tested, not
  required by default; on a registry with `signatures = "required"` it is required; a base, a
  rule source or a successor may name any registry.
- Documents a host stores are protected from garbage collection, and `OCX_PATCH_SNAPSHOT`,
  `ocx export` and `ocx import` keep working with rule sets.
- User documentation presents the new system as the default case, with user examples and a
  guide for moving from the old system; every new term is in the glossary and no name is used
  in a second sense.
- Chain resolution, rolling tags and the override of a parent's version are tested heavily,
  preferably by unit tests, together with broad edge-case tests for matching and signing.
- Waves of five to ten Sonnet subagents acted as users and tried to break the feature; each
  finding got a regression test first and then the fix.

## Decisions

A consolidated view for the receiving architect. "Owner decision" is a statement the owner made as
settled. "Owner lean" is a preference the owner voiced tentatively; the decision record may adopt
it, and must say so when it departs from it. Assistant proposals are not listed here; they are in
Threads and under Open questions. The quotes and dates are in Threads.

Compatibility and the move

- Owner decision: released 0.6.x binaries keep working; an upgrade path is required. A break is
  either a format break or a content break; a binary that cannot use a successor must not see it.
- Owner decision: the managed config gets its own OCI type, `config.v2`. Its config blob is the
  TOML config document, data inlined, no layers. It lives on its own rolling tag line.
- Owner decision: the old package line keeps a compatible flat config that names the successor.
  New binaries see it and ask to migrate. The successor states a minimum OCX version and is loaded
  only when the binary meets it. Everything moves at once; the assistant reads this as: a
  `config.v2` document names no legacy descriptors.
- Owner decision: both new artifact types use versions, rolling tags and cascade.
- Owner decision: today's config keys keep their names; no deprecation window.
- Owner decision: no forced move and no move by a date.
- Owner lean: `ocx config upgrade` is the command that moves a host; the minimum-version gate
  (`requires`) sits in the config document itself.

OCI model

- Owner decision: a rule set is not a package. Own OCI types where reasonable, in moderation;
  explicit over convention; incompatibility with plain GitLab registries is accepted.
- Owner decision: type names say "patch", not "rules". Script keys are `script` (authored file
  name) and `script_source` (published inline text).
- Owner lean: artifact type `application/vnd.sh.ocx.patch.v2`; the rule document is the config
  blob; scripts and data are inlined at publish, no layers; no reserved patch location in the new
  shape; config type named "config v2".

Layering

- Owner decision: an override is always possible, the nearer layer wins. "Must not overwrite" is
  patch content (the env `default` operator), not a layering feature.
- Owner decision: a diamond is fine while both paths resolve to the same version; a version
  mismatch is refused for now; the common-parent override ships with the first version.
- Owner decision: a base's successor is the extending author's call; the notice appears at
  `ocx config push`. A base, a rule source or a successor may name any registry.
- Owner lean: layering is resolved on the machine; a leaf extends bases; each source loads once;
  an `ocx config why` view explains the result.

Matching

- Owner decision: a rule matches the annotations of the resolved platform manifest, never an
  index and never a tag. An identifier in a rule is registry plus repository only.
- Owner decision: `package:digest` is the digest of the resolved platform manifest. Nothing is
  carried over from an index, neither annotations nor anything else.
- Owner decision: `ocx package push` writes the well-known annotations on the platform manifest
  by default, the version above all, with an opt-out.
- Owner decision: the version matcher uses OCX's own version grammar; no schemes, no regex. A
  version line such as `"17"` means any version of that line, prereleases included.
- Owner decision: no sub-language grows inside the config. The Starlark matcher kind ships in
  the first version.
- Owner decision: `mode = "strict" | "required" | "optional"`, default `required`, replaces the
  `required` switch.
- Owner decision: a matcher kind or parameter the binary does not know yields a no with a
  reason; `mode` decides whether that is an error. Which modes is open (see Open questions).
- Owner decision: all include conditions must hold; any exclude hit removes the package; an OR
  exists only inside one condition as a list of values; an OR across conditions is two rules
  that name the same packages, or a script.
- Owner decision: a matcher has two outcomes, yes or no, each with a reason, for scripts and
  declared conditions alike. A missing or unparseable value is a no with a reason.
- Owner decision: a rule names fields in the colon form (`package:identifier`,
  `annotation:<key>`, `fact:<name>`); a script uses dotted paths.
- Owner lean: the plain-string matcher kind is called `literal`.
- Owner lean: long-form matchers with an explicit `match` key; one key `values` taking a string
  or a list, a list meaning any-of; version conditions such as `values = ["17", ">=21 <25"]`;
  `package:digest` used for pinpoint patches;
  a script entry point `match(ctx)` taking one context value.

Signing

- Owner decision: signature verification of config artifacts and rule sets is supported and
  tested in the first version and not required. The trust policy for them lives in the managed
  config. Verification uses the normal registry interface (referrers), not the hosted index.
- Owner decision: on a registry with `signatures = "required"` the setting applies to these
  artifacts too; with no covering trust policy the artifact is refused.

Host state and other mechanisms

- Owner lean: fetched documents are kept in the blob store. Owner requirement with it: they are
  protected from garbage collection, and `OCX_PATCH_SNAPSHOT`, export and import keep working.
- Owner decision: `ocx export` and `ocx import` are for packages; no config is exported.
- Owner decision: the freeze stays simple; frozen state is not kept backward compatible. A
  freeze pins inputs, not the outcome per package (the second sentence is the assistant's
  reading of the owner's comment).

Names

- Owner decision: base, requires and version keep their names; a spec field is described in the
  spec reference and gets no glossary entry. The glossary is kept current.

Files and interfaces this touches, as read during the discussion: the managed tier
(`crates/ocx_config/src/managed.rs`, `crates/ocx_config/src/managed_config/`,
`crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/patch.rs`); the patch code
(`crates/ocx_package_manager/src/patch/`, and `tasks/patch_discovery.rs`, `tasks/patch_sync.rs`,
`tasks/patch_publish.rs`, `tasks/resolve.rs`, `tasks/clean.rs`, `tasks/export.rs`,
`tasks/import.rs` under `crates/ocx_package_manager/src/`); OCI types and single-manifest fetch
(`crates/ocx_oci/src/media_type.rs`, `crates/ocx_oci/src/client.rs`); publishing and annotations
(`crates/ocx_package/src/info.rs`, the publisher in `crates/ocx_package/src/publisher/`,
`crates/ocx_cli/src/command/package_push.rs`); signing and trust (`crates/ocx_sign/src/sign/pipeline.rs`,
`crates/ocx_sign/src/verify/pipeline.rs`, `crates/ocx_trust/src/lib.rs`,
`crates/ocx_package_manager/src/tasks/signer_rounds.rs`); the Starlark host (`crates/ocx_script/`);
the commands (`crates/ocx_cli/src/command/config_*.rs`, `patch_*.rs`); the version type
(`crates/ocx_package/src/version.rs`); user docs (`website/src/content/docs/guides/manage-config-centrally.mdx`,
`guides/patch-packages.mdx`, `publishing/maintain-patches.mdx`, `reference/configuration.md`,
`reference/environment.md`) and the glossary (`website/src/data/glossary.json`). Wire and
persisted formats touched: two new OCI artifact types, the config document, the rule document,
the host snapshot file, the patch snapshot format version, the platform manifest's annotations,
and the `ocx config` and patch command surface.

## Threads

Open, asked 2026-11-30, not yet answered:

- Silent skip. With "parse error means no match", a certificate or
  trusted-hosts patch does not apply when the version annotation is missing or
  unparseable, and under an exclude matcher the same error applies the patch.
  Which real patches may skip silently and which must never?
- Shape of the nuance. Two real cases of a multiplied-out managed config: is
  the difference a class of machine or a per-machine oddity, and how many
  independent dimensions exist?
- Who owns "do not overwrite": the machine owner or the patch author, and does
  the answer change for a certificate rotation?

Owner input, 2026-11-30 and 2026-12-01, recorded as stated positions and not
as decisions:

- Annotations stay free text under a guideline (for example a version); no
  structure is enforced on published packages. A version matcher simply expects
  a parseable value. The assistant dropped its "typed version field" lean on
  this argument. What happens on an unparseable or missing value is still open
  (first thread above).
- Several patch or config sources may be needed: a large organisation has
  organisation-wide settings and business units with their own. Today there is
  exactly one `[managed] source` and one `[patches] registry` per machine, and
  a payload cannot name a further source because `[managed]` is stripped from
  it and the refresh client ignores payload mirrors
  (`crates/ocx_config/src/managed.rs:17-56`,
  `crates/ocx_config/src/patch.rs:14-45`,
  `crates/ocx_config/src/managed_config/persistence.rs:408-428`,
  `crates/ocx_config/src/loader.rs:36-52`). Open: who names the extra source,
  the machine or the organisation's payload, and how many layers are allowed.
- The owner asked how one shared managed config with per-machine conditions
  would be rolled out. Open: which channel puts the seed on a machine today and
  whether it can also write per-machine values.

- Bootstrap fact from the owner, 2026-12-01: a machine is bootstrapped by the
  OCX installer script at CI time with `OCX_MANAGED_CONFIG`; that is the whole
  seed channel today, one value.
- Owner's idea, 2026-12-01, tentative ("I feel like", and called "kinda complex
  in itself"): each environment publishes its own managed config, which layers
  on named sources, so a managed config would include another managed config.
  Open: whether the base is referenced by tag or digest, whether layering is
  resolved on the machine or flattened at `ocx config push`, and the depth cap.
- Owner's lean, 2026-12-01, a lean and not a decision: resolve the layering on
  the machine, not at publish. Stated reason: it makes a base easier to reuse
  across business units, so the organisation's team enables the units' own
  infrastructure teams. Stated fact: the root certificate changes about once in
  two years, so fast propagation of a certificate is not the driver.
  Assistant's counterpoint, not yet answered: a leaf author writes the same
  `extends` in both shapes, so reuse does not separate them; what resolving on
  the machine adds is that a base change needs no action from any unit, and
  that also means a base change reaches a unit without the unit's review.
  Open: may a unit pin or stage the base, how many levels, and whether 0.6.x
  machines need layering at all or keep a flat payload until they upgrade.
- Owner's position, 2026-12-01: the number of layers is the author's choice and
  is not hard-coded; no artificial restriction. A "why" view over the layers
  (working name `ocx config why`, not collision-checked) "sounds reasonable",
  which is a reaction and not a decision. The assistant dropped its lean to a
  fixed depth: its evidence concerned merge semantics, not a count. It holds
  two things that are not a design limit: a cycle is refused, and the chain is
  bounded in total sources and bytes, because the chain is controlled by
  fetched content (today's payload caps are 64 KiB). Open, following from
  unrestricted depth: the merge order when one base is reached by two paths,
  and whether a base may live in another registry than the seed.
- Owner, 2026-12-03: how several patch sources are applied is not agreed yet.
  The owner finds one global descriptor file "kind of odd, but could be okay",
  guesses that it is replaced by a TOML file that holds the rules, and asks how
  several global rule sets are loaded and how they stack. All of this is a
  question and a guess, not a position.
  Today, checked: one `[patches] registry` per machine; one global descriptor
  at `<registry>/global:__ocx.patch` and one per base package at
  `<registry>/<path>:__ocx.patch`, each a JSON file published with
  `ocx patch publish --descriptor <file> [--global]`
  (`website/src/content/docs/publishing/maintain-patches.mdx:18-131`,
  `crates/ocx_package_manager/src/tasks/patch_discovery.rs:438-486`). The
  global descriptor applies first, then the per-package one; matching rules
  add up and a companion is applied once
  (`crates/ocx_package_manager/src/patch/descriptor.rs:248-262`).
  Two candidate shapes put to the owner, neither chosen: (A) rules live inside
  the layered config, so a patch source is a config layer; (B) a rule set is
  its own package with several rule files, and each config layer may add a
  source to a list. Assistant's proposals, not confirmed: every source
  applies and none replaces another; order is layer order, then file name,
  then rule order; for one variable the later source wins unless the earlier
  one is `enforced`. Open: which shape; who publishes into one source; which
  of two `enforced` values wins; whether per-package descriptors remain;
  JSON or TOML is a secondary point that follows from the shape.
- Owner's idea, 2026-12-03, tentative ("probably, maybe", "kind of my idea"):
  use the old managed config to carry the migration, so that a new OCX version
  moves itself to the new config.
  Checked: today's documented path for an incompatible change is a new tag
  family plus a new seed on every host, by provisioning or
  `ocx config setup --managed-config`
  (`website/src/content/docs/guides/manage-config-centrally.mdx:126-146`). A
  `[managed]` section inside a payload is stripped with a warning, "a remote
  payload can never redirect the tier that fetched it"
  (`crates/ocx_config/src/managed_config/persistence.rs:419-425`), so a
  pointer under `[managed]` would warn on every 0.6.x refresh; a new top-level
  key is ignored silently by 0.6.x.
  Assistant's proposals, not confirmed: the pointer replaces, it does not
  merge (the old flat lines must not override the new layers); a new binary
  follows the pointer at each refresh and never rewrites its seed, so a
  rollback to 0.6.x reads the flat payload again with nothing to undo;
  `ocx config push` of a layered leaf also generates the flat payload for
  0.6.x, so there is one source of truth. Counterpoint put to the owner: the
  pointer and `extends` both end the "payload never redirects" rule.
  Open: where the pointer may point (same repository, same registry,
  anywhere); how today's per-environment copies are laid out (tags of one
  repository or separate repositories); what a new binary does with version 1
  patch descriptors once new rules exist, since a broad old glob kept for
  0.6.x would defeat a narrower new rule if both are read.
- Owner, 2026-12-03, three gaps named in the sketches: when the successor
  pointer applies; whether a list such as `fact.site = ["muc", "ber"]` means
  any of or all of; and whether a matcher with no explicit type key, its kind
  inferred from its properties, is future proof ("or maybe not", a question).
  Assistant's proposals, not confirmed: the pointer applies at a config
  refresh, never inside a running command, and only when the binary reads the
  successor's format, else the binary stays on the flat payload; a successor
  may name its own successor and each binary stops at the newest format it
  reads. A list inside one key means any of, all keys in `include` must hold,
  any hit in `exclude` removes the package. A binary that does not know a
  matcher kind or parameter reports the rule as unknown and never applies it
  more widely; this is the repository's own carve-out from tolerant parsing,
  "dropping an unknown narrowing key widens trust"
  (`.claude/rules/arch-principles.md`, Code Style Conventions, fleet
  forward-compat row). Assistant's answer on the type key: a single-key table
  is a tag as long as a matcher has one parameter; a second parameter (for
  example a version scheme for `8u412-b08`) makes the kind ambiguous, so an
  explicit kind key is the safer spelling. Open: single key or explicit kind
  key; behaviour when the successor cannot be fetched or verified; whether an
  admin can hold the switch back to a minimum OCX version.
- Owner, 2026-12-03: the upgrade path has two parts. One is a new version of
  the config that older OCX versions cannot read. The other is a config that
  is breaking for those who use it although the format is unchanged, "a
  corporate idea", for example a different server with different capabilities
  such as a new cache server that is "not compatible whatsoever". The owner
  asked whether this ties to a major release ("or is it major release?").
  Checked: the seed is an ordinary OCI reference, so the payload already has
  the version algebra of a package, and the guide tells admins to publish an
  incompatible payload under a new tag family
  (`website/src/content/docs/guides/manage-config-centrally.mdx:126-146`).
  Assistant's proposals, not confirmed: both kinds of break ship as a new tag
  family of the config, the config's own major version, independent of OCX
  releases; the pointer carries an optional admin-set `requires` (for example
  a minimum OCX version); the binary checks the format on the successor
  itself; a break tied to a site rather than to the binary is rolled out by
  adding the pointer per environment. For layers the same algebra gives
  staging: a leaf extends `config:1` and compatible base changes flow, a
  breaking base change is `config:2`. Open: for a breaking base change,
  whether each unit moves by changing the tag it extends or the organisation
  may force it with a pointer on the base; for a content break, who decides
  when a machine moves.
- Owner's question, 2026-12-03, a question and not a position: should the
  config upgrade be an explicit command, with CI and other environments only
  printing a warning that an update is available?
  Checked: an explicit command exists, `ocx config update`; the seed's
  `refresh` is `apply`, `notify` or `manual`, default `notify`
  (`crates/ocx_config/src/managed.rs:185`); the background tick runs only on
  an interactive terminal outside CI, so CI converges only through an explicit
  `ocx config update` step in the job
  (`website/src/content/docs/guides/manage-config-centrally.mdx:69`).
  Consequence put to the owner: in CI the explicit command is a pipeline step
  and not a person's consent, so an ordinary update that followed the pointer
  would switch CI the moment the pointer is published.
  Assistant's proposal, not confirmed: two stages set by the admin on the
  pointer. `offer`: a qualifying binary prints a notice at update and a host
  moves only by an explicit new seed, which is today's documented path.
  `apply`: a qualifying binary follows the pointer at its next update without
  rewriting its seed. Counterpoint: a notice alone never finishes a migration;
  the repository's own deprecation window warns and names the removal release
  when the window opens (`AGENTS.md`, batched-window carve-out). Open: whether
  a notice alone is enough; whether a date moves a pointer from `offer` to
  `apply`. Unchecked idea: give the new payload a file name that 0.6.x does
  not look for, so a 0.6.x binary seeded onto it fails instead of misreading.
- Owner, 2026-12-03, on matchers. Lean ("I guess is correct"): the long form,
  where a condition names its kind, for example `match = "version"`. Position:
  no version schemes and no regex for versions, "you ain't gonna need it"; a
  package maintainer is expected to publish a version in OCX's idea of a
  version, that is what the image version annotation should hold and what the
  matchers work on.
  Checked: OCX has one version grammar,
  `[variant-]major[.minor[.patch[-prerelease][_build]]]`
  (`crates/ocx_package/src/version.rs:218-227`); with `--ci-annotations`,
  `ocx package push` writes the tag's version without the variant prefix into
  `org.opencontainers.image.version` and writes nothing when the tag is not a
  version (`crates/ocx_cli/src/command/package_push.rs:118-128`).
  The assistant dropped `scheme`: it was its own example, and the code already
  has a single grammar. Assistant's proposal, not confirmed: write the version
  annotation by default at push when the tag is a version. Still open: what a
  rule does for a package with no version annotation or a version outside the
  grammar (the first thread above); the variant is not in the annotation.
- Owner's lean, 2026-12-03 ("I feel that sounds more reasonable"): an extra
  command, `ocx config upgrade`, carries the move to a successor config;
  `ocx config update` does not.
  Checked, name collision: no `ocx config upgrade` exists
  (`crates/ocx_cli/src/command/config.rs:46-107` has `setup`, `update`,
  `test`, `push`). A root `ocx upgrade` exists and gives the pair a meaning
  already: `ocx update` refreshes within a tag, `ocx upgrade` moves a
  binding's tag within its major, lists a newer major "for information only",
  and crosses with `--major` (`crates/ocx_cli/src/command/upgrade.rs:28-41`).
  Checked, payload reading in 0.6.x: the payload scan skips every archive
  entry that is not `config.toml` ("extras ignored") in v0.6.0, v0.6.3, v0.6.4
  and v0.6.8, and v0.6.8 fails with "managed config package layer contains no
  config.toml" when the file is absent; the decompressed stream is capped near
  64 KiB, so `config.toml` has to come early in the archive (v0.6.8
  `crates/ocx_config/src/managed_config/persistence.rs:320-372`; the cap was
  read at v0.6.8 only).
  Assistant's proposal from these facts, not confirmed: the two kinds of
  break get two mechanisms. A format break needs no switch: one payload at
  today's tag holds `config.toml`, flat and generated by `ocx config push`,
  for 0.6.x, and a second file with the layered config for new binaries (file
  name not chosen). A content break is a new tag family: `ocx config update`
  stays on the seed's line and prints a notice, `ocx config upgrade` moves
  the host; the successor pointer sits in the new file only, so 0.6.x never
  sees it, and may carry an admin-set `requires`. This replaces the
  assistant's earlier `policy = "offer" | "apply"` sketch on a pointer in the
  flat file. Open: whether the admin can force the move and by a date;
  whether the successor is named by a pointer or derived from the tags of the
  same repository; whether `ocx config upgrade` rewrites the local seed and
  what it means in a CI job whose seed comes from `OCX_MANAGED_CONFIG`.
- Owner's idea, 2026-12-03, tentative ("what we could think of", "kind of
  complex, I know"): a Starlark interface for matchers. A rule would run
  custom Starlark over a defined context (the package's annotations and
  similar), which gives any-of, all-of, nested expressions and custom version
  matching without new grammar. The owner calls it "kind of secure".
  Checked: OCX embeds starlark-rust, pinned exactly and confined to
  `crates/ocx_script` by the test `no_starlark_import_outside_firewall`
  (`crates/ocx_script/Cargo.toml:21-28`); it serves
  `ocx package test --script`. `ocx_package_manager`, which owns patch
  matching, has no edge to `ocx_script` in `scripts/crate_map.toml`; the edge
  would be new, with no cycle. The script rule states "The Starlark surface is
  a small but persistent contract: a script written today must keep running
  against future OCX versions" (`.claude/rules/subsystem-script.md`).
  Assistant's position, held: declarative conditions first, with a group kind
  (`any`, `all`) for nested logic; a script kind stays possible later because
  each condition names its kind and an unknown kind degrades to "unknown".
  Reasons given: `ocx patch why` can name the failing condition of a
  declarative rule but only the result of a script; matching runs at every
  environment composition, launchers included
  (`crates/ocx_package/src/launch.rs:14-60`); the context object becomes a
  second published contract; no audit of "which packages does this rule
  touch" without running it; the owner set custom version matching aside as
  not needed in the same session. For the idea: the engine is already
  linked, Starlark has no I/O and is deterministic, so the pure-function
  property holds. From memory, not checked: Kubernetes moved admission policy
  from webhooks to CEL expressions with a cost budget; Bazel keeps `select()`
  conditions declarative. Open: one real rule that declarative kinds cannot
  express.
- Owner's reply on Starlark, 2026-12-03. Position: the fear is that
  declarative matching, under user requests over time, turns into "some kind
  of sub language within our declaration or configuration"; a `select`-like
  form could be adopted but carries that risk. The owner agrees on the
  declarative form and on the status string in `ocx patch why`, notes that a
  script interface could return such a string as well ("not big of a deal"),
  and still agrees that the script route is complex.
  The assistant moved on new argument, and says what changed: its own nested
  group kind (`match = "any"` over conditions) was the first step of exactly
  that sub-language, and a script that returns a reason answers the "why"
  objection. It withdrew the group kind. Assistant's proposal, not confirmed:
  two tiers. The declarative set is closed and flat (exact, glob, version
  range, any of values, key present), with a recorded stop rule: no nesting,
  no new operators. Anything beyond is one Starlark predicate that returns an
  outcome (yes, no, unknown) and a reason. Costs that remain for the script
  tier: evaluation on the launch path, so results need caching on the
  pure-function key; the context object is a published contract; a step
  budget; no audit of a script rule's reach without running it.
  From memory, not checked, for the owner's fear: AWS IAM condition
  operators, Ansible `when:` with Jinja, GitHub Actions expressions; against
  it: Cargo `cfg(all/any/not)` stayed small.
  Open: whether the script kind ships in the first version or is reserved.
- Owner's questions, 2026-12-03: how Starlark files would be shipped, and
  whether scripts have primitives for regex and pattern matching.
  Checked in `crates/ocx_script/src/engine.rs:15-44` and
  `crates/ocx_script/src/ocx_module.rs:299-480`: today's engine runs
  `Dialect::Standard` with `enable_load: false`; the enabled extensions are
  struct, record, enum, namespace, map, filter, partial, debug, print, pprint,
  json and set, with no regex and no glob; the host module offers `ocx.run`,
  `ocx.env`, `ocx.read_file`, `ocx.write_file`, `ocx.exists`, `ocx.mkdir`,
  which are I/O and must not reach a matcher; the limits are a call-stack
  size and a wall-clock timeout.
  Assistant's proposals, not confirmed: a script is a file in the same OCI
  package as the rule that names it by relative path, verified by the package
  digest, with no `load` and no remote fetch; a matcher gets its own pure
  set of builtins (Starlark string methods, a `glob` function that reuses the
  tier-one glob, `ocx.version`, the outcome constructors) and none of today's
  I/O functions; no regex. Raised, not checked: a wall-clock timeout would
  make the outcome depend on machine load, so a matcher needs a deterministic
  step budget, and whether starlark-rust offers one is unknown. An inline
  script in a TOML string is the alternative to a file.
- Owner's concern, 2026-12-03: "With OCX.version, I think we need to be very
  carefully. It's just about determinism"; does an OCX update force a
  re-evaluation of all patches; today the result is "just bound to the package
  information itself". The sketch name `ocx.version(text)` read as "the
  version of OCX"; the assistant renamed the sketch to `parse_version(text)`.
  Checked: no match result is stored today. The persisted state is the
  descriptor blobs (`crates/ocx_package_manager/src/patch/persistence.rs:27-46`)
  and, in a snapshot, companion and descriptor digests
  (`crates/ocx_package_manager/src/patch/snapshot.rs:55-66`); matching runs in
  `build_site_patch_set` at each environment composition
  (`crates/ocx_package_manager/src/tasks/resolve.rs:771`). The binary is
  therefore already an input to the outcome, and matching changed meaning in
  v0.6.4 with identical descriptor bytes
  (https://github.com/ocx-sh/ocx/pull/566).
  Assistant's answer and proposals, not confirmed: the concern is not specific
  to a script function; it holds for every matcher, declarative ones included.
  Keep today's model: no match result is stored as truth, so an update needs
  no migration step; a result cache, needed for scripts, keys on a matcher
  generation of the binary. Matcher meaning (glob, version grammar and
  ordering) is a frozen contract held by test vectors; a change in meaning
  ships as a new rule format; a grammar may only grow so that "unknown"
  becomes a definite outcome. A script context exposes no OCX version, no
  time and no host data. Open: whether "same package and same rules give the
  same patches on every OCX version" is a hard requirement; whether
  `ocx patch freeze` also pins the outcome per package.
- Owner, 2026-12-03, two points. First, a gap: the matchers express no
  compatibility, so the interface may change with the OCX version and nothing
  states what a rule needs. Second, an idea with the owner's own doubt ("or is
  this getting out of hands?"): since a match function exists, the script
  could also state which patch gets adopted, instead of the declaration
  outside it.
  Assistant's proposals, not confirmed. For the gap: a rule file declares the
  generation of the matcher interface it needs (sketch `api = 1`: condition
  kinds, script builtins, context fields); the interface only grows and
  meaning is frozen per generation; a binary that knows only a lower
  generation reports every rule of that file as unknown, with the reason.
  For the idea: the assistant holds that what is applied and how strongly
  stays declared, and a script only answers when. Reasons given: annotations
  are free text set by the publisher of the patched package, so a script that
  builds a companion reference from them lets a third party choose what gets
  installed; a reviewer can no longer read from a rule set what it may
  install; the next step would be a script that computes the environment
  itself. For the idea: one file, and a computed choice such as one companion
  per site. Open: whether a real case needs a computed companion; and the
  first thread again, now with a concrete trigger: a required certificate
  rule that a binary reports as unknown because its interface is too old.
- Starlark thread closed by the owner, 2026-12-03. Asked for a real case that
  needs a computed companion, the owner answered "No, not really. I think it's
  fine enough". On timing the owner is undecided: note the Starlark
  integration "as a follow up ... if we don't need it from the beginning and
  later support it, or we build it right in. I'm not sure." Carried as an open
  question, not decided. The owner then stated that only this thread is
  concluded and the discussion continues on its other points.
- Owner, 2026-12-03, on strength and conflicts. Position: "an override is
  always possible. Sounds fair." And: "I wouldn't go too paranoid here with
  enforced default or whatsoever. Whatever enforced kind of means, to be
  honest."
  The assistant withdrew its two-strength proposal (`default` / `enforced`).
  What changed: with override always possible, `enforced` has no meaning
  between layers, and the competitive lane had already found no tool whose
  central layer a local administrator cannot override. Assistant's proposals
  from this, not confirmed: rules carry no strength; order decides, later
  wins, in the order org, unit, leaf, machine; a patch that should yield to an
  existing value uses the `default` env operator
  (https://github.com/ocx-sh/ocx/issues/690), chosen by the companion's
  author; on an unknown outcome the rule is skipped, shown in
  `ocx patch why`, and never applied, which is the owner's first idea ("parse
  error means did not match") plus visibility, and three-valued evaluation
  removes the earlier exclude case that applied a patch wrongly. Remaining
  risk, named once: a rule with a version condition is skipped on a package
  without a version annotation, and only `ocx patch why` shows it.
  Existing, unchanged by this: a system-scope `[patches]` tier with
  `required = true` locks lower tiers (`crates/ocx_config/src/patch.rs:107-132`).
  Open: how one machine keeps a specific setting (keep-list by variable, or
  skipping a rule by name). The owner did not answer who writes patch rules.
- Owner, 2026-12-03, on "must not overwrite" and on `required`. Position: the
  pain point is about environment variables that are already set on a
  machine; that belongs to the patch's own environment content ("we had that
  with optional already"), not to whether a patch applies, so it is "kind of
  weird to map this on the patches configuration. It's rather the patches
  content." The assistant withdrew the machine keep-list and the skip-by-name
  sketch; the mechanism is the `default` env operator in the companion's
  metadata (https://github.com/ocx-sh/ocx/issues/690).
  The owner also pointed at today's `required` as the thing that addresses
  the skipped-rule risk, and was unsure what it means ("that one matches ...
  not sure what one means").
  Checked: on a rule, `required` is the fail posture when a matched companion
  is unavailable, `true` fails closed and `false` warns and skips, default
  `true`; all matching rules add up, so it says nothing about "one of"
  (`crates/ocx_package_manager/src/patch/descriptor.rs:128-152`,
  `website/src/content/docs/guides/patch-packages.mdx:89-99`). The guide gives
  the reason for failing closed at discovery: "OCX cannot confirm that no
  mandated companion applies".
  Assistant's proposal, not confirmed: reuse `required` for the unknown
  outcome with the same reasoning. A required rule whose match cannot be
  decided fails the command; `required = false` skips with a warning; the
  rule is never applied on unknown. No `on_unknown` key and no strength.
  Counterpoint named: `required` defaults to `true`, so a rule with a version
  condition would fail commands for packages without a version annotation
  until the annotation is written by default at push or the author sets
  `required = false`. Open: whether `required` covers unknown, or unknown is
  always a visible skip.
- Owner, 2026-12-03. On `required` and the unknown outcome: "not sure".
  Carried as an open question, no position. On who writes patch rules, a
  statement of fact: "it's not necessarily the one who writes the config
  layers. They are kind of related and currently the same repository, but
  yeah, it's not necessarily the case."
  Assistant's lean from that fact, not confirmed by the owner: shape B, rule
  sets as their own packages that config layers point to. It serves separate
  owners and a shared repository alike, while shape A serves only the case
  where both have the same owner; script files and the 64 KiB budget of the
  config payload point the same way. Assistant's proposal for the mixed
  state: a new binary keeps reading today's `__ocx.patch` descriptors until
  the layered config turns them off, and 0.6.x never reads that switch, so
  the broad-glob trap is closed by the admin once the rules are moved. Open:
  whether the new format keeps per-package rule sets.
- Owner 2026-12-03: the upgrade path is "not as clean as it should be", and it is unclear how several upgrades are maintained. The split `ocx config update` (floating tag) and `ocx config upgrade` (move to the successor) is "correct". Stated wish: "I don't want like older uncompatible versions to see it." Question put to the assistant: can OCX itself decide whether a successor is compatible, or is that the admin's part?
- Checked 2026-12-03: managed config has no minimum-OCX-version key and no format marker (grep over `crates/ocx_config/src` for min/required/format/schema version: no hit). The patch descriptor rejects an unknown `version` with `PatchError::UnsupportedVersion` (`crates/ocx_package_manager/src/patch/descriptor.rs:169-176`), so a descriptor of a later version is an error on every 0.6 binary, not a skip. `crates/ocx_project` has a `schema_version` with an unknown-version error path (grep hit at `crates/ocx_project/src/registry.rs:358` only; the code was not read).
- Assistant proposal 2026-12-03 (unconfirmed): compatibility is split by who can know it. Format: OCX decides alone. One file per format generation at the same tag, each binary reads the newest file it knows, no key and no command; `ocx config update` is enough. Content: the admin states the need, OCX enforces it. `requires = { ocx = "<range>" }` sits in the successor's own layered config, not on the pointer (the assistant withdraws `requires` on the pointer). A binary that fails it gets no offer from `ocx config update`; `ocx config upgrade --check` names the reason; `ocx config upgrade` walks a chain of successors and stops at the last line the binary passes; a host seeded directly with a line it fails gets an error. 0.6.x sees neither pointer nor gate because both live in the file it skips. Cost: `ocx config update` fetches the successor's payload to read `requires`. Limit: OCX can check its own version only; a need on the machine (credentials, network route) stays a human step. Prior art named from memory, not checked: Cargo `rust-version`, Terraform `required_version`, npm `engines`, Bazel `bazel_compatibility`.
- Open 2026-12-03: what breaks on an old host with the new cache server (the binary or the machine setup); whether a binary below the gate stays silent in `ocx config update` or prints a one-line hint; what "maintain different upgrades" refers to (a chain of breaks, or one line per environment).
- Owner 2026-12-03: `requires` may sit in the config itself ("You can put that in the config itself"). Caveat the owner raised: a binary must then be able to parse that config to see the gate.
- Assistant proposal 2026-12-03 (unconfirmed), answering that caveat: `requires` is a frozen key, read in a raw first step before the typed parse, so a binary reads it without understanding the rest of the file. In-repo precedent: the patch descriptor reads `version` from a raw value first (`crates/ocx_package_manager/src/patch/descriptor.rs:169-176`). The key's name and meaning are then a permanent contract from the first release that reads it. A successor whose file a binary cannot read at all (no file of a generation it knows, or not parseable) counts as no offer, so a format incompatibility needs no `requires`. 0.6.x can never read the key; it is covered by placement only, and whether a 0.6.x host seeded directly with a new line works is the admin's choice of shipping a flat `config.toml` in it. Alternative not chosen yet: an annotation on the package manifest, readable without a payload download or a parse; whether `ocx config push` can set manifest annotations was not checked.
- Owner 2026-12-04 (comment on the overview page, on the script sketch line `glob("*/temurin*", package.repository)`): "should be rather package.identifier?" The sketches now use `package.identifier` in the script and `on = "identifier"` in the flat condition, so both forms read one field name.
- Checked 2026-12-04: today's descriptor matches its glob "over the base identifier's forms": a bare `registry/repository` matches every tag and digest, `registry/repository:<tag-glob>` matches by tag, `registry/repository@<digest-glob>` by digest (`crates/ocx_package_manager/src/patch/descriptor.rs:84-93`). Open: whether `identifier` in the new rules carries tag and digest as today, or only registry and repository.
- Owner 2026-12-04 (comment on the overview page, on the rule sketch): read several `[[rule.include]]` blocks as any-of, which "makes it difficult to match all temurin packages with version 17 or above". This is the second time the relation was unclear to the owner (first: `fact:site` any-of or all-of). The proposal is unchanged: all includes must hold (AND), any exclude hit removes the package, an OR exists only inside one condition as a list of values. The sketch now says so in comments, and the value-list kind is spelled `match = "one-of"` instead of `"any"`. Open: whether the key names `include` and `exclude` carry the AND meaning, or the keys should say it (`when`/`unless`, `all`/`none`); names are sketches, none was checked or chosen.
- Owner 2026-12-04 (comment on the overview page): the identifier a rule matches on carries "no tag and no digest", so it is registry and repository only. Owner lean, phrased as a question: "we may want to expose package.digest in case we have very specific patches?" Assistant proposal attached (unconfirmed): `digest` is a separate field, exact match only (no glob, no prefix), framed as the exception for one known build; tags stay out entirely. Open: which digest the field holds, the image index (the whole release) or the platform manifest (one platform build). This closes the earlier open point on whether `identifier` carries tag and digest.
- Owner 2026-12-04 (comment on the overview page): with an identifier that has no tag and no digest, the example glob should end without `*`. The new-format sketches now read `*/temurin`; a trailing `*` there would only widen the match to sibling repositories such as `temurin-jre`. The "Today" descriptor example keeps `*/temurin*` as written. Note: in today's format a bare `registry/repository` pattern already matches every tag and digest (`crates/ocx_package_manager/src/patch/descriptor.rs:88`), so the trailing star was not needed for tags there either.
- Owner 2026-12-04 (comment on the overview page, questions, not decisions): "should there be a digest matcher? With multiple values? from an array? if all includes are and - how to say or? Should each matcher kinda have a list of values as a anyOf?"
- Assistant position 2026-12-04 (unconfirmed): the owner's list idea is the better sketch. Every kind (exact, glob, version, present) takes `value` or `values`, and a list means any of them; the separate one-of kind goes away, so the closed set shrinks by one and stays flat (no nesting, no new operator). A digest condition is `on = "digest"`, `match = "exact"`, with a list of digests. An OR across different conditions is two rules that name the same packages (today matching rules add up and a companion is applied once), or a script. Not checked: whether OCX's version range grammar already expresses alternatives, which decides whether `version` needs a list at all. Open: the owner has not confirmed the list form, and has not said whether an OR across conditions must exist in the declarative set.
- Owner 2026-12-04 (comment on the overview page): the `default` operator example was "a bad example because this is usually a list" (`JDK_JAVA_OPTIONS`). The sketch now uses a single-valued variable, `HTTPS_PROXY`.
- Owner 2026-12-04 (comment on the overview page, a question): "how to deal with bases that have a successor?"
- Assistant proposal 2026-12-04 (unconfirmed): a successor on a base is addressed to the author of the layer that extends it, never to hosts. That author sees it at `ocx config push` of the extending layer and decides: when nothing breaks for hosts, change `extends` at the same tag and hosts receive it through `ocx config update`; when it is a break for hosts, publish a new line that extends the new base and set a successor on the old line. A host only follows the successor of its own seed. The gate of a config is the strictest `requires` across its whole chain of bases; a chain that fails the gate never replaces the working config on a host. Reason: a host cannot choose its bases, only the extending author can. Not designed yet: a push-time guard for an author who moves `extends` to a base with a stricter `requires` at the same tag. Open: whether the org may force the move. Prior art named from memory, not checked: shared lint configs, CI includes and container base images all leave the bump to the consumer.
- Owner 2026-12-04 (comment on the overview page, "genuinely not sure"): how transitive `extends` and diamonds resolve. Owner position: a diamond is no problem as long as both paths resolve to the same version, so `:latest` and `:1` are fine when latest happens to be the latest 1.x. Owner question: should the overwrite order be like package env composition, a deterministic graph walk? Owner doubt: with E extends [A, B, C], A extends D and C extends D, D loads early through A, B overwrites it, and C cannot bring D's value back.
- Checked 2026-12-04: package env composition walks "for each root, its admitted dependencies first in topological order, then the root itself", and "a dependency reached by two roots contributes once, at its first-seen position" (`website/src/content/docs/reference/env-composition.md:196-198`). The proposed config walk (each source once, bases before the extender) is the same walk.
- Assistant position 2026-12-04 (unconfirmed): keep "once". In the owner's example the order is D, A, B, C, E and B's value stands; C inherits the key and does not restore it. The alternative, each `extends` entry applied as its full effective config (D, A, B, D, C, E), restores D's value there but breaks the usual diamond: leaf extends [unit, site] with both extending org gives org, unit, org, site, leaf, and site re-applies org over everything unit changed. With "once" a config that needs a value states it, and `ocx config why` shows which layer shadowed which. Identity of a source is its resolved digest (assistant's reading of the owner's "same version"). Open: the owner has not accepted that a shared base never wins over an overriding sibling; and what happens when two paths resolve one repository to different digests (refuse, or keep the last good config and warn). Not checked: how `Config::merge` treats arrays, which decides whether re-applying a base would even be harmless; prior art for "each entry in full" (lint config and CI include chains) is from memory.
- Owner 2026-12-04 (comment on the overview page): asks whether ranges exist as an option too; finds the list form on `fact:site` "kinda cool now" (recorded as an owner lean towards value lists); is "not sure what exact is for now", since a list gives any-of and several includes give all-of.
- Checked 2026-12-04: OCX has no version range type or grammar today (no `VersionReq`, `VersionRange` or `VersionConstraint` in `crates/*/src`); `crates/ocx_package/src/version.rs:25` describes versions with rolling parents (`3`, `3.28`). A range such as `>=17` in a rule is therefore new surface, not a reuse of the existing grammar.
- Open 2026-12-04: the range form. Either a string with operators (`>=17 <21`), which is a small grammar to freeze, or plain keys (`min`, `below`) with nothing to parse; whether a rolling parent as a value (`17` meaning any 17.x) covers part of the need was not checked. Open: the name of the plain-string kind. `exact` reads like a count; candidates named, none checked or chosen: `equals`, `is`, `literal`.
- Owner 2026-12-04 (comment on the overview page, on `range = ">=17"`): "which syntaxes would be supported?"
- Checked 2026-12-04: `Version` implements `Ord` and has rolling parents (`parent()`, `is_rolling()`; `crates/ocx_package/src/version.rs:83,169,304`). Today's patch glob dialect: `*` spans any run including `/`, `:` and `@`; `?` is one character; `[set]` and `[!set]` are a class; case-sensitive; `**` is `*` (`crates/ocx_package_manager/src/patch/matcher.rs:4-11`).
- Assistant proposal 2026-12-04 (unconfirmed), three candidate forms for a version condition: (1) plain keys `min` (inclusive) and `below` (exclusive), built on the existing ordering, nothing to parse; (2) version lines, `values = ["17", "21"]`, meaning any 17.x or any 21.x through the rolling-parent notion tags already use; (3) an operator string such as `>=17 <21`, a small grammar to freeze. The assistant leans to (1) plus (2) because neither adds a grammar. Glob keeps today's dialect. Not checked: how variant prefixes and prereleases order against a bound; whether (2) should match through `parent()` or by prefix.
- Owner 2026-12-04 (comment on the overview page): "once sounds good to me" (each source loads once, the package walk); a version mismatch between two paths: "i would refuse for now". Owner idea, phrased as a question: "we could take overwrite in a common parent in? so if a parent declares the same it fixes the order and version - but must be a common root of the conflicting". This settles the earlier doubt about a shared base never winning over a sibling.
- Assistant reading of that idea 2026-12-04 (unconfirmed): with E extends [A, C], A extends D:1 and C extends D:2, the default is a refusal that names both paths. When E names D itself, E's version holds for every path below E. A config that reaches only one of the two paths (A alone) cannot settle it. Cost: A then runs on a D it was not written against, so `ocx config why` must show the replaced version. Open: whether this ships with the first version or later ("refuse for now"), and whether naming D in the parent's `extends` is the override or it needs its own key. The assistant leans to plain `extends`, because the owner's rule is that the nearer layer can always override; an auto-posted reply in the thread leaned to an explicit key, on the ground that a parent listing D for its own reasons would settle a conflict without knowing. Prior art from memory, not checked: Bazel allows a version override only in the root module; Maven mediates by nearest definition.
- Owner 2026-12-04 (comment on the overview page, on the three version forms): "i would say 2 but with range syntax?" Recorded as an owner lean, phrased as a question. Assistant reading (unconfirmed): one `values` list for the version kind; each entry is a version line such as `17` (any 17.x, the rolling-version notion) or a range string such as `>=21 <25`; bounds inside one entry are AND, the list is OR. This replaces the `range`, `min` and `below` sketches. Assistant proposal on top: the operator set is closed at `>=`, `>`, `<=`, `<`, a space means AND, and nothing else is accepted (no `~`, `^`, comma, `||`, wildcard), because the range string is the one place in the declarative set where a grammar exists and the owner's rule is that no sub-language may grow. Not checked: how a bound compares against a variant prefix or a prerelease; whether a bare entry matches through `parent()` or by prefix.
- Owner 2026-12-04 (comment on the overview page, on `on = "identifier"`): "should this be package:identifier and aligned with our starlark syntax?" Recorded as an owner lean, phrased as a question. The sketches now read `on = "package:identifier"` and `on = "package:digest"`, next to `annotation:<key>` and `fact:<name>`; the script reads `package.identifier`. Open: whether rules keep the colon form or mirror the script's dotted paths throughout (`package.identifier`, `package.annotations:<key>`, `facts:<name>`), so that one list of context fields serves conditions and scripts. Neither spelling was checked against existing key grammars.
- Owner 2026-12-04 (comment on the overview page, on `match(package, facts)`): "would it be more reasonable to have some kind of context struct? Otherwise the api would instantly break if we want third param". Recorded as an owner lean. The sketch now reads `def match(ctx)` with `ctx.package` and `ctx.facts`. The assistant agrees: a new input becomes a new field, which fits the additive-only matcher interface (`api = N`); a script that reads a field its binary does not have is gated by `api` before it runs. Prior art from memory, not checked: Bazel rule implementation functions take a single `ctx`.
- Owner 2026-12-04 (comment on the overview page): a base with a successor is the "extending authors call imho", and "the warning on creation from the author sounds good to me". Owner unsure ("Not sure"): "maybe if that push/creation is skripted we want to error? Maybe an opt-out like --allow-x or sth?" This closes the earlier open point on whether the org may force the move: it may not. Carried open: behaviour of a scripted `ocx config push` when a base has a successor. Options: a notice with exit 0 plus a flag that turns it into an error; or an error by default with an opt-out flag. Assistant lean (unconfirmed): notice by default, because an error by default lets the org stop every downstream pipeline by publishing a successor, which is the forced move by another route; and no behaviour switch on terminal detection, so the command acts the same in CI and at a desk. Flag names are not chosen.
- Owner 2026-12-04 (comment on the overview page): the common-parent override ships "with the first version and needs to be tested in depth - common root with arbritrary nested graphs is difficult resolution with a lot of edge cases - preferably that should be unit tests - otherwise this would take far too much time". This closes "now or later". Still open: whether naming the source in the parent's `extends` is the override, or it needs its own key.
- Assistant proposal 2026-12-04 (unconfirmed), following from the test requirement: chain resolution is a pure function. Input: a graph of sources with their resolved digests and `extends` lists. Output: a load order or a refusal that names the conflicting paths. No registry or network inside it, so unit tests are table-driven. Edge cases to cover: nested diamonds; a conflict several levels below the common parent; several common parents naming one source (nearest to the seed wins); a pin in a config that reaches only one conflicting path (still refused); two pins that conflict on sibling paths; a pinned version whose own `extends` differ from the versions it replaces (only the pinned version's bases load; needs a defined order and a termination guarantee); a pin that creates a cycle; two tags with one digest, with and without a pin; the position of the pinned source in the "once" order.
- Owner 2026-12-04 (comment on the overview page, on `value = "*/temurin"`): "would it be more reasonable to always want values? But allow a varaint type of single value or array?" Recorded as an owner lean, phrased as a question. The sketches now use one key, `values`, that takes a single string or a list of strings; the separate `value` key is gone. Assistant proposal on top (unconfirmed): an empty list is refused when the file is read, rather than meaning "never" or "always". Checked 2026-12-04: no string-or-list type exists in `crates/*/src` today (grep for `OneOrMany`, `StringOrVec`, `StringOrList`), so the shape is new for OCX config.
- Owner 2026-12-04 (comment on the overview page, on the version line `"17"`): "just to be clear that is not it must be the current major 17 but just one version of the major 17 releases right?" Recorded as the owner's reading: a version line matches any version of that line, not the single build its rolling tag points to at the moment.
- Checked 2026-12-04: `Version::parent()` walks build, then prerelease, then patch, then minor, then major (`crates/ocx_package/src/version.rs:82-115`), so `17.0.9_9` has `17.0.9`, `17.0` and `17` above it. A prerelease `17.0.9-rc1` also has `17.0.9` above it in that chain, while the cascade convention does not move rolling tags for a prerelease without a build (`.claude/rules/subsystem-package.md`, Cascade Logic). Open: whether a version line in a rule covers prereleases (parent chain says yes, rolling tags say no).
- Owner 2026-12-04: the design record lacks the OCI model. Asked for an easier view of which artifact types exist, what sits in the manifest, the config blob and the layers, and how the artifacts reference each other.
- Checked 2026-12-04, today's OCI shapes: a package is an image manifest with `artifactType` `application/vnd.sh.ocx.package.v1` and a config blob `application/vnd.sh.ocx.package.v1+json` holding the metadata (`crates/ocx_oci/src/media_type.rs:9-10`), with tar layers (`:11-13`). A managed config is such a package whose tar+gzip layer holds `config.toml` (`crates/ocx_config/src/managed_config/persistence.rs:62-76`, "selected image manifest"). The patch descriptor is its own shape: `artifactType` `application/vnd.sh.ocx.patch.v1`, an empty `{}` config blob, one layer `application/vnd.sh.ocx.patch.descriptor.v1+json`, pushed by tag (`crates/ocx_package_manager/src/patch/descriptor.rs:35-39`, `crates/ocx_package_manager/src/tasks/patch_publish.rs:50-75`). No `subject` link appears in `crates/ocx_package_manager/src/patch/`. The ADR index records that managed config moved from a custom artifact shape to config-as-package (`.claude/rules/arch-principles.md`, row `adr_managed_config_tier.md`).
- Checked 2026-12-04, a gap: `ocx package push --annotation` and `--ci-annotations` write "on the published image index", on every tag the push writes (`crates/ocx_cli/src/command/package_push.rs:100-120`). `ocx.lock` holds one digest per platform and nothing else per tool (the repository's own `ocx.lock`, `[tool.platforms]`), so it pins platform manifests and carries no index. A rule on `annotation:<key>` therefore has no data for a tool resolved from a lock. Neither `crates/ocx_package_manager/src/tasks/resolve.rs` nor `crates/ocx_package/src/install_info.rs` reads annotations today.
- Assistant proposal 2026-12-04 (unconfirmed): no new OCI type. A config layer and a rule set (shape B) are ordinary packages; `config.layered.toml`, `rules/*.toml` and `rules/*.star` are files in the tar layer; the companion stays a package with its env in the metadata config blob; the v1 descriptor keeps its own type for 0.6.x. Every reference is a name with a tag written in a file (`[managed] source`, `extends`, `[[successor]]`, `[[patches.source]]`, a rule's `packages`), resolved to a digest on the host at refresh; a rule names its script by file name inside the same package. To close the gap above, `ocx package push` writes the matchable annotations onto the platform manifest as well, so they travel with the digest a lock holds; `package:digest` is then the platform manifest digest, which answers the earlier open point in favour of one platform build. Open: a rule set as a package or as its own OCI type with one layer per file; how a binary tells a config or rule package from a tool package (not checked whether anything marks a managed config package today); what a rule sees for packages published before the manifest carries the annotation (falls to the unknown outcome).
- Owner 2026-12-04 (comment on the artifact map): "i'm not so sure about that." Three points: how the picture is backwards compatible given the `__ocx.patch` descriptor version; why the descriptor is JSON "and not Toml like we publish it"; and, with patch sources configured, "I'm not sure we actually need that predefined Patch repository anymore, right? This ocx.patch." Recorded as an owner lean: the new shape has no reserved patch location.
- Checked 2026-12-04: today's descriptor is authored as JSON and stored as JSON. The guide says "Create a JSON file that follows the patch descriptor schema" and uses `--descriptor ./my-descriptor.json` (`website/src/content/docs/publishing/maintain-patches.mdx:20,52`); the command validates with `PatchDescriptor::from_json_bytes` (`crates/ocx_cli/src/command/patch_publish.rs:18,52`). No TOML authoring path for descriptors was found. The owner's "like we publish it" may refer to tooling outside this repository; not asked yet.
- Assistant proposal 2026-12-04 (unconfirmed), replacing the earlier `descriptors = "off"` switch, which the assistant withdraws: the file a binary reads decides the patch world. A flat config (every 0.6.x host, and a new binary that has no layered config) means descriptors by convention exactly as today, which keeps the requirement that a new binary with only old config behaves as today. A layered config means the named sources only, and no reserved location is read. The legacy descriptor format and location do not change; admins publish it only while 0.6.x hosts exist. This also removes the mixed state where a new binary read a broad legacy glob next to a narrower new rule. Cost: when a layered config appears, all rules for new binaries must exist as sources. Open: whether a layered config may name a legacy descriptor as a source for a step-by-step move. The earlier open point on per-package rule sets is superseded by the owner's lean: sources are named explicitly, and a source may hold several rule files.
- Owner 2026-12-04 (comment on the artifact map, on the package manifest line): "that doesn't sound really meaningful. Why should a rule collection be a package? We're kind of trying to solve this right this time. This sounds just cheap and dumb." Recorded as an owner position: a rule set is not a package.
- Checked 2026-12-04, correcting an earlier claim of the assistant: https://github.com/ocx-sh/ocx/issues/480 (open) records that GitLab's registry validates both `artifactType` and `config.mediaType` against an allowlist and rejects OCX's own `application/vnd.sh.ocx.package.v1` as well. GitLab therefore gives no reason to prefer the package shape; a new OCX type is rejected there exactly as packages are. The reason managed config moved from a custom artifact to a package is stated in `.claude/artifacts/adr_managed_config_tier.md:5-12`: reuse of publish, versioning, cascade and rollback "instead of growing a parallel artifact subsystem", while the feature was unreleased. The overview page's fact line and an auto-posted reply had both named GitLab as the reason; both were wrong.
- Assistant position 2026-12-04, changed by the owner's objection and by the check above (unconfirmed): a rule set gets its own OCI type, as the successor of today's patch descriptor type. One image manifest, no image index (a rule set has no platform); `artifactType` identifies it, so it cannot be installed as a tool and a tool cannot be named as a rule source; a small JSON config blob holds the set's header (the matcher interface `api`), so a binary knows from the manifest and one small blob whether it can read the set; one layer per file with a media type per kind (rule TOML, Starlark script) and the file name in the title annotation, the convention the descriptor layer already uses (`crates/ocx_package_manager/src/tasks/patch_publish.rs:50-63`). A config layer stays a package because every 0.6.x binary reads it as one; a companion is a package by nature (env plus files). All media type names on the page are sketches; none was checked or chosen. What is given up: the package machinery (push, cascade, copy) does not apply, so rule sets need their own publish, copy and versioning path; today's descriptor already has its own publish path. Open: whether rule sets need versions and rolling tags; how a rule set is copied to an offline mirror (not checked what `ocx package copy` accepts); whether `api` stays in each rule file, moves to the config blob, or the publish step derives the blob from the files.
- Owner 2026-12-04 (comment on the artifact map): "I would rather say go with own times [types], don't overdrive it." Own types where they are reasonable, not many. A custom config blob that holds "specific configuration" is welcome. "We already don't have compatibility to plain GitLab. That's it is how it is." Not sure a layer per rule is needed. The config could list all rule files, or they could be found by convention: "I don't like so much by convention more explicitly". Asked the assistant to "come up with something good UX wise and also configure wise". Recorded as owner positions: own OCI types in moderation; GitLab incompatibility accepted; explicit over convention.
- Assistant proposal 2026-12-04 (unconfirmed), answering that request: one rule set is one rule document. The document (`rules.toml`, the author's TOML bytes unchanged) is the typed config blob of the artifact; a script is a layer and exists only when a rule names it; a set without scripts is a manifest and one blob, with no layer and no archive. Three type names in total (artifact, rule document, script); all names on the page are sketches. Nothing is found by convention: a config names its sources in order, a document lists its rules in order, a rule names its script; the publish step takes the document path, not a directory, and adds only the scripts its rules name, so stray files are never part of a set. Order is layer order, then source order inside a layer, then rule order inside a document; file names take no part. The document starts with `api`, read first as a frozen key. A team that wants to split its rules publishes several sets. This differs from an auto-posted reply in the thread, which proposed a `ruleset.toml` table of contents and one archive layer; the single-document form needs neither. Given up: several rule files inside one set. Open: TOML bytes or generated JSON as the stored document; the publish command's name; versions and rolling tags for rule sets; a size cap for the document and for scripts.
- Owner 2026-12-04: the new type should be "specific to kind of patches"; "Rules sounds very generic". Having `rules.toml` as the config blob is "okay ... if that makes sense". Extra layers make sense, but the owner is "not sure how they are then unzipped, extracted, referenced, and so forth". Recorded: patch-specific type naming as an owner position; the rule document as config blob as an owner lean; the layer mechanics as an open explanation the assistant owes.
- Checked 2026-12-04: today's descriptor is fetched with `Client::fetch_single_layer_artifact` (`crates/ocx_oci/src/client.rs:1459`, called from `crates/ocx_package_manager/src/patch/persistence.rs:79-86`), which checks the artifact type, requires exactly one layer of the expected media type under a size cap, and returns the raw layer bytes. No archive is involved. A set with script layers cannot use this helper as it stands. The only OCX media types in the `patch` family today are `application/vnd.sh.ocx.patch.v1` and `application/vnd.sh.ocx.patch.descriptor.v1+json`.
- Assistant proposal 2026-12-04 (unconfirmed), the layer mechanics: a script layer is the script file's bytes as they are, with no archive and no compression, so nothing is unpacked. The manifest lists the layer with its file name in the title annotation, the convention the descriptor layer already uses. A rule's `script = "jdk.star"` is resolved by finding the layer with that title, fetching it by digest, and keeping it in the content-addressed blob store; the name is a lookup key only and never becomes a filesystem path. Publishing accepts a plain file name only and refuses duplicates. All layers are fetched at refresh so matching works offline. A set without scripts has no layer, so this part matters only once Starlark ships; it is additive under `api`. Alternative left open: script text inline in the rule document, with no layer at all (cost: no editor support, harder to test alone). Type names, candidates only: artifact `application/vnd.sh.ocx.patch.v2`, `...patch.rules.v1`, `...patch.ruleset.v1`; document `...patch.rules.v2+toml`; script `...patch.script.v2`. None is chosen.
- Owner 2026-12-04: several rule files in one set "sounds reasonable to me as well", but the owner is not sure whether it overcomplicates ("not sure"). Owner idea: do as managed config does and inline data so no layers are needed, "for example, with the client certificate or with the certificate authority"; the same could be done with Starlark.
- Checked 2026-12-04: `ocx config push` rewrites a value that names something on the operator's machine at publish time: a path-form `extra_ca_certs` is published as `extra_ca_certs_pem`, a path-form `trusted_root` as `trusted_root_json` (`website/src/content/docs/guides/manage-config-centrally.mdx:67`). Inlining at publish is an existing house pattern.
- Assistant position 2026-12-04, changed by that precedent (unconfirmed): on the wire a patch rule set is a manifest and one config blob, the published rule document, with no layers at all. The author keeps a real script file and names it (`script = "jdk.star"`); the publish step writes its text into the document (`script_text`, a sketch name). This removes the assistant's reason for script layers, which was editor support and testing a script alone: the authored file stays a real file. It also drops the script media type, leaving two type names, and the multi-layer fetch path. Several rule files for one set can be handled the same way, the document listing them and the publish step merging them in that order, without a wire change, so that question no longer blocks the format; it stays open because the owner is not sure it is worth it. Cost: the published document is not byte-identical to the authored one, and a single script has no digest of its own.
- Owner 2026-12-04: "patch v2 sounds most reasonable, although it's not the patch, but the patch configuration. But I think that was the same previously as well." Recorded as an owner lean: artifact type `application/vnd.sh.ocx.patch.v2`. The name of the rule document's media type is still a sketch.
- Owner 2026-12-04: "script_text sounds kinda awful". The sketch name is dropped. Candidates for the pair, none chosen: `script.file` and `script.source` (one noun, the form is named, and an author may write the inline form directly for a short script); `script` and `script_starlark` (the house pattern, checked in `crates/ocx_config/src` and `crates/ocx_trust/src`: `extra_ca_certs_pem`, `key_pem`, `trusted_root_json` take the content format as a suffix); `script` and `code` (a second noun). The page shows the first pair and lists the others.
- Owner 2026-12-04: the pair `script.file` and `script.source` "sounds reasonable" (recorded as an owner lean), "but then we should think whether we adopt the pattern to the others as well. maybe deprecate with 0.7 and remove with 0.8?" The second part is an owner idea phrased as a question; open.
- Checked 2026-12-04: today's pairs are scalar keys. `extra_ca_certs: Option<PathBuf>` and `extra_ca_certs_pem: Option<String>` (`crates/ocx_config/src/lib.rs:207,213`); `trusted_root: Option<PathBuf>` and `trusted_root_json: Option<String>` (`crates/ocx_trust/src/instance.rs:171,176`); trust signer `key` and `key_pem` (`crates/ocx_trust/src/lib.rs:397,403`). A table written under a key that an older binary reads as a path is a type error in its typed parse, not an unknown key, so it fails the whole file there. A retired trust table is already guarded by a raw check ahead of the typed parse, because "the parse would drop the table silently, and trust would widen to the public instance" (`crates/ocx_config/src/loader.rs:421-430`). `AGENTS.md` allows one deprecation window per release pair, and the window in flight ends with 0.7.
- Assistant position 2026-12-04 (unconfirmed), on adopting the pattern for the existing pairs: possible under three conditions. New formats (the rule document, the layered config) use `x.file` and `x.source` from their first version, with no window. The flat `config.toml` generated for 0.6.x hosts keeps today's keys and never changes. A locally written `config.toml` gets the window: in 0.7 both spellings are read and the old one warns once; in 0.8 an old trust-bearing key is refused with an error that names the new key, never silently ignored. Open: whether this belongs in this decision record or in a separate change, since it touches trust keys outside the patch system; whether 0.7 is also the release the layered config lands in.
- Owner 2026-12-04, decision: "nvm just call it script and script_source this is just not worth it". The authored key is `script` (a file name), the published key is `script_source` (the inlined text). The idea of adopting a `x.file` / `x.source` pattern for today's config keys (`extra_ca_certs`, `trusted_root`, trust `key`) is dropped by the owner; those keys keep their names, and no deprecation window is opened for them. This supersedes the `script.file` / `script.source` lean recorded above.
- Owner 2026-12-04: the managed config should no longer be a package; that "was also just a cheap adoption", and "The managed config should get its own type now." Owner, in a following message: not sure whether layers should be supported there or just a config blob like the patch artifact; "So I think it's two types" (per artifact, an artifact type and a config blob type). Recorded as an owner position: managed config gets its own OCI type. Layers: owner unsure.
- Checked 2026-12-04, the released readers: `fetch_managed_config` at tags v0.6.0 (`crates/ocx_lib/src/managed_config/persistence.rs`), v0.6.3 and v0.6.8 (`crates/ocx_config/src/managed_config/persistence.rs`) accepts either a flat image manifest or an image index, in which it takes the first entry with no platform or the `any` platform; it then takes the first layer whose media type is tar+gzip and looks for `config.toml` in it. None of the three checks `artifactType` or the config blob's media type. Not checked: v0.6.1, v0.6.2, v0.6.4 to v0.6.7; whether the OCI client of those releases rejects a manifest with an unknown config media type before this code runs; nothing was run against an old binary.
- Assistant position 2026-12-04, changed by that check (unconfirmed): the earlier statement that the config layer must stay a package because of 0.6.x was wrong. A managed config can be its own type at today's tag: one image manifest with no index, an own `artifactType`, and a typed config blob that holds the config document (`extends`, facts, patch sources, `requires`, `[[successor]]`, settings). For as long as 0.6.x hosts exist the manifest also carries exactly one tar+gzip layer with the flat `config.toml`, generated by `ocx config push`; that is a compatibility layer and the only layer the type supports, dropped later. Both new types then share one anatomy: manifest plus a typed config blob holding a TOML document, two type names each. This replaces the two-files-in-one-tar payload (`config.toml` plus `config.layered.toml`), which the assistant withdraws. Costs and open points: the publish path no longer comes from the package machinery, and config publishing uses rolling tags today (`--cascade`, `website/src/content/docs/guides/manage-config-centrally.mdx:64`), so the flat-artifact publish path needs the same tag algebra; the generated flat file is a snapshot of the whole chain at push, so a 0.6.x host sees a base's change only after the leaf is pushed again; copying such an artifact to an offline mirror was not checked. Type names are sketches: `application/vnd.sh.ocx.config.v1` was the name of the unreleased first design (`.claude/artifacts/adr_managed_config_tier.md:5-8`); candidates `...config.v1` and `...config.v2`, none chosen. Alternative not taken: a blob-only config artifact at a new tag next to the old package, which needs a pointer and a move on every host.
- Owner 2026-12-04: the type "would be config v2" (recorded as an owner lean: `application/vnd.sh.ocx.config.v2`). The owner does not see why layers are needed: "I thought for the config itself, we also inline. So the config blob itself would be the toml file". The only layer would be the one the older config version reads; the owner understands that, but it "may not be compatible, or maybe even a different artifact anyway, because we need this upgrade mechanism here. So we'll probably get another major version." Recorded as an owner lean, tentative in wording: the new config type is a separate, blob-only artifact, and hosts reach it through the upgrade mechanism rather than through a compatibility layer.
- Assistant position 2026-12-04 (unconfirmed), following that lean and withdrawing the one-artifact-with-a-legacy-layer shape of the previous entry: today's package line stays exactly as it is and remains what every 0.6.x host reads. The new line is a `config.v2` artifact: one manifest, no index, no layers, the config document as the typed config blob, data inlined. The old line's flat `config.toml` names the new line with `[[successor]]`; a 0.6.x binary skips that as an unknown key (unknown keys are ignored in the `Config` document at v0.6.0 and v0.6.8, checked earlier), a new binary prints a notice at `ocx config update`, and `ocx config upgrade` moves the host. A format break and a content break then use one mechanism. A new binary that has not moved reads the flat package as today. The admin publishes both lines while 0.6.x hosts exist. Strongest remaining counter, stated once: every host and pipeline needs the move once, and a host rolled back to 0.6.x after the move holds a seed 0.6.x cannot read (no tar+gzip layer) and must be seeded again; the one-artifact shape needed neither. A third shape was not put to the owner: one tag pointing at an image index that lists the package first and the `config.v2` manifest second, which would keep one tag and need no move, at the price of depending on the entry order the 0.6.x reader takes. Open: whether one `ocx config push` writes both lines; how a moved host is rolled back.
- Owner 2026-12-04, questions on host storage: the loaded configuration is written "as JSON" today; could it be TOML; how is it saved; are previously loaded digests cached and read "in a content address storage fashion", or does an update load everything again and compose?
- Checked 2026-12-04: a host keeps the managed config under `$OCX_HOME/state/managed-config/` as two files: `config.toml`, the fetched payload bytes, and `snapshot.json`, metadata `{source, tag, digest, fetched_at}` written second as the commit marker (`crates/ocx_config/src/managed_config/paths.rs:12-16`, `crates/ocx_config/src/managed.rs:82-90`, `crates/ocx_config/src/managed_config/persistence.rs:474-490`). So the config content is already stored as TOML; only the metadata is JSON. Patch descriptors are stored differently: their manifest and layer blobs go into the shared content-addressed blob store (`crates/ocx_package_manager/src/patch/persistence.rs:137-160`) and `ocx clean` computes patch roots (`crates/ocx_package_manager/src/tasks/clean.rs:272-280`). The managed-config ADR rejected the blob-store model because "managed config = singleton, wholesale-replaced" (`.claude/artifacts/adr_managed_config_tier.md:152`); with layers it is no longer a singleton.
- Assistant proposal 2026-12-04 (unconfirmed): each config document and each rule document is kept as fetched (TOML bytes) in the blob store under its digest, the model patch descriptors use today. One snapshot file lists the resolved chain in load order (name, tag, digest per config layer, then the rule sets in source order) and is written last as the single commit point, so no reader sees a half-updated chain. The snapshot file is TOML, as the owner suggested, like `ocx.lock`. An update probes each name for its digest, fetches only digests the host lacks, resolves any newly named bases, then writes the snapshot. The merged config is not stored: each command composes it from the listed documents, and `ocx config why` reads the same list. The new state lives in its own directory; today's `state/managed-config/` is left untouched because a 0.6.x binary sharing the same `$OCX_HOME` reads it. Open: whether a merged copy is cached (the cost of composing per command was not measured); the directory and key names; whether the previous snapshot is kept for a rollback.
- Owner 2026-12-04: "if they are stored in a blob store, then we need to protect them in garbage collection." Recorded as an owner requirement on the blob-store option.
- Checked 2026-12-04: `ocx clean` derives patch roots offline with `resolve_site_patch_roots` (`crates/ocx_package_manager/src/tasks/resolve.rs:1271`), which collects descriptor digests and companions from what the host recorded and from a snapshot (`PatchRootScope::RecordedAndSnapshot`), and passes them to `GarbageCollector::build` (`crates/ocx_package_manager/src/tasks/clean.rs:270-280`). An unreadable project lock makes cleanup retain everything (`CollectedRoots::RetainAll`, `clean.rs:233-238, 256-266`).
- Assistant proposal 2026-12-04 (unconfirmed): the host's snapshot file is the root list for stored documents; cleanup keeps every digest it names, and companions stay rooted through rule matching as today. An unreadable snapshot makes cleanup retain everything. A snapshot that names a missing document counts as absent as a whole and is fetched again, so a host never composes part of a chain. Open: the window in which a refresh has fetched a document that no snapshot names yet while a cleanup runs (not checked how today's code closes the same window for descriptors and packages). Alternative left open: keep the documents in the state directory, named by digest, outside the garbage collector, and let the refresh prune them; that needs no roots but is a second small store, and rule documents pinned by a frozen project still need the blob store. The assistant leans to one model, the blob store with the snapshot as root list.
- Owner 2026-12-04: "I feel like blob store should be used" (recorded as an owner lean for the storage of documents). Requirement stated with it: the vendor command, the `OCX_PATCH_SNAPSHOT` mechanism and moving everything to an offline directory (export and import) "needs to work right". The owner assumed vendoring may already cover patches because companions are packages, and was not sure about export and import.
- Checked 2026-12-04: `OCX_PATCH_SNAPSHOT` names the file `ocx patch freeze` writes; while set, commands use only its pinned digests, and a format version the binary cannot read exits 65 (`website/src/content/docs/reference/environment.md:620-632`). The file holds `version`, `companions` and `descriptors`, each a map to a digest (`crates/ocx_package_manager/src/patch/snapshot.rs`, `PatchSnapshot`). Export walks an active snapshot and copies its companions as packages and its descriptors as blobs (`crates/ocx_package_manager/src/tasks/export.rs:325-366`); import does the mirror image (`crates/ocx_package_manager/src/tasks/import.rs:192-240`). `export.rs` does not mention managed config. `ocx vendor` is not in this worktree; on branch `sweep/issues-2026-12` its decision record states that "Patches never reach a vendored environment, whatever `[patches]`, `OCX_PATCHES` or `OCX_PATCH_SNAPSHOT` say", while configuration that only routes bytes and the trust policy apply (`.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`, row OQ-31, at commit dd4809be). So vendoring does not cover patches, by decision; this differs from the owner's assumption.
- Assistant proposal 2026-12-04 (unconfirmed): the frozen snapshot pins rule sets by manifest digest where it pins descriptors today, under a new snapshot format version (an older binary then exits 65 on it, as documented). Export and import extend their snapshot walk to the pinned rule sets, the way descriptors are copied today. `ocx vendor` is unchanged: rule sets stay out, as patches do. Facts are not pinned by a freeze; they come from the machine's own config (unchanged open point: whether a freeze should pin outcomes). Open: whether an export also carries the config chain so an offline machine can refresh its config from the export.
- Owner 2026-12-04, decision on export: "No export import is for packages." Patches travel with an export because they are packages that need to be applied. "there is no config that should be exported at the moment. And if so, that would be like a config export or config import". Exporting the config chain is out of scope for this design; the assistant's question on it is closed.
- Owner 2026-12-04, position on vendor: "the patches should go into the vendor package and also impact its environment. This seems to be a gap and actually kind of important", possibly behind a `--patches` / `--no-patches` argument; important for the Bazel use case, where the exported configuration must be visible to consumers. Timing left open by the owner: "Maybe not now, but in future it should be, or better, even now, or follow up if you're not sure." This reverses row OQ-31 of the vendor decision record on branch `sweep/issues-2026-12` ("Patches never reach a vendored environment"), whose stated reason is that "a vendor is a render and renders do not model companions".
- Assistant position 2026-12-04 (unconfirmed): a follow-up to the vendor decision record, not part of this design, for two reasons: `ocx vendor` is not on this branch, and the change reverses a recorded decision whose reasons need weighing there. What this design must keep true so the follow-up stays possible: the applied patch set is a function of pinned inputs (package identity, rule set digests, facts), and those inputs can be written to a file a build declares. Consequence worth carrying into the follow-up: a vendored tree that includes patches is reproducible only when rule sets, companions and the facts are pinned, so the frozen snapshot would have to carry the facts or the outcome as well; that is the same open point as whether `ocx patch freeze` pins outcomes. Related open issue on the vendor side: https://github.com/ocx-sh/ocx/issues/803 (whether vendored launchers apply the `[env]` table).
- Owner 2026-12-04: "Yes, we can clarify all that in a follow up issue." Vendor carrying patches, and whether a freeze pins the facts or the outcome, move to a follow-up issue and are out of scope for this design. No issue has been filed yet. The owner then asked what is left to clarify; the answer is the open-questions section near the end of this file.
- Owner 2026-12-04, on where a rule reads a version from: "There is no package version"; a version "may be even ambiguous in a content address storage system. The only value of truth would be the digest", and a package installed by digest carries no version, "that's why we moved it to annotations". The annotations belong on the manifest, not on the index. "because patches are not part of the resolution, that does not matter. The packages already have been resolved. And then you pick off that manifest, not of an index of that manifest, the annotations, and only those are the ones matched against." Requirement stated with it: `ocx package push` must "by convention already" set the well-known annotations, "Maybe with an opt out flag", "especially for the version", and the mirror setup needs a backfill, "which is also very important".
- Checked 2026-12-04, differs from the owner's belief ("as far as i know the annotation should be on the on the manifest"): today `--annotation` records "an OCI annotation on the published image index", "Written verbatim onto the index of every tag this push writes", and `--ci-annotations` records `org.opencontainers.image.source`, `.revision`, `.created` and `.version` "on every index this push writes" (`crates/ocx_cli/src/command/package_push.rs:101-120`). Without a flag the help says no annotations are written. So the owner's rule (match the resolved platform manifest's annotations) is a change to `ocx package push`, not today's behaviour. A deeper code check (what the platform manifest carries, what stays on disk, what the mirror writes) is running; its result is recorded when it lands.
- Assistant note 2026-12-04, from the OCI data model, not from OCX code: an annotation is part of the manifest bytes, so adding one to an already published manifest yields a new digest. A backfill for published packages therefore either republishes under new digests or attaches the data beside the manifest. Open, put to the owner.
- Owner 2026-12-04, decision on other registries: "I'm not sure if that is even necessary. So, if it's a different registry, what's the point? It's okay." and "other registries, it's just a normal case." A base, a rule source or a successor may name any registry.
- Owner 2026-12-04, requirement on signing: "The only thing I am a little bit concerned about is how we deal with signing, because now we don't have an index", while the index is already signed; "we need some kind of. Way to have some kind of signatures we allow for the for the patches, the managed config, and so forth. This is something we really need to get in." Signing and verification of the new artifact types is in scope for the first version. A code check of what is signed and verified today is running.
- Owner 2026-12-04, on `required` and the unknown outcome: "I'm not sure because of required, because of the things you mentioned. If you need some kind of tri state, you could name it policy or something." Recorded as an owner lean: one setting with three values may replace the `required` switch; `policy` is the owner's name suggestion, tentative.
- Assistant proposal 2026-12-04 (unconfirmed) for that setting: three ordered steps, because only three of the four combinations make sense. Strictest: an undecidable rule fails the command, an unavailable companion fails the command. Middle, the default, equal to today's `required = true`: an undecidable rule is skipped and shown, an unavailable companion fails the command. Loosest, equal to today's `required = false`: an undecidable rule is skipped and shown, an unavailable companion is warned and skipped. Name candidates, none chosen: key `policy` (owner), `enforcement`, `on_failure`; values `strict` / `required` / `optional`, or `enforce` / `apply` / `best-effort`.
- Owner 2026-12-04, decision on Starlark timing: "Regarding Starlark, I would pull that in now." The Starlark matcher kind ships in the first version. This closes the timing question left open when the Starlark thread was closed.
- Owner 2026-12-04, decision on rolling tags: "Regarding rolling tags, obviously, yes. And we also want to use Cascade here. This is the entire idea." Both new artifact types are versioned and published with rolling tags through cascade.
- Owner 2026-12-04, decision on the move to `config.v2`: "Just introduce config v2. It will be a different rolling tag. And the admin is supposed to publish the older managed config with the successor configuration, which is then known by the newer versions, which then ask to migrate." "So remove everything at once and we kind of publish the an older compatible configuration into the primer, manage config major version with the successor. Though on the successor, we have this required successor required version. That's important that it's only loaded if a minimum version is fulfilled." Recorded: the new type lives on its own rolling tag line; the old package line keeps a compatible flat config that names the successor; the successor states a minimum OCX version and is loaded only when the binary meets it. The assistant reads "remove everything at once" as: `config.v2` carries nothing of the old shape, so it names rule sets only and no legacy descriptor; that reading was not confirmed word for word. Not answered by the owner: whether one `ocx config push` writes both lines, how a moved host is rolled back, whether the admin may force the move.
- Owner 2026-12-04, on how the work is built after the decision record: "We should also use much more sub agents"; "Make sure in the loop we are to define based on the ADR that we increase parallelism"; "we also need some kind of very good documentation and user examples, very good edge case testing here, like a lot of testing"; "implement waves of Sonnet subagents, like five to 10, which kind of imitate users or trying to break or find edge cases. And if they do so, start a small fix loop. That is adding a regression test and then fixing it, like our bug fix workflow, not an entire loop". Recorded under Requirements and Verification. A goal loop follows the decision record; the drain target of this discussion stays the decision record.
- Checked 2026-12-04 by a research worker (Sonnet), annotations: both push flags feed one map that is written onto the image index only (`crates/ocx_cli/src/command/package_push.rs:405`, `crates/ocx_oci/src/client.rs:822-826`); the platform manifest is built with artifact type and config only and carries no annotations (`crates/ocx_package/src/info.rs:25-31`); nothing is written without a flag and there is no opt-out flag. Under `--ci-annotations` the version is the push target's tag parsed as a version, variant prefix stripped (`crates/ocx_cli/src/command/package_push.rs:399-403`, `crates/ocx_shell/src/ci/annotations.rs:36-38`). An installed package keeps its platform manifest at `<package>/manifest.json` (`crates/ocx_package_manager/src/tasks/pull.rs:579-581`); for a digest-pinned install the staged chain is manifest plus config, no index (`crates/ocx_package_manager/src/tasks/resolve.rs:478-499`); a lock pins the platform manifest digest (`crates/ocx_project/src/lock.rs:149`). No code reads manifest or index annotations after resolution. `ocx package copy` does not carry the source index's annotations across (`crates/ocx_package/src/publisher/copy.rs:300-310`). The mirror (`ocx-mirror`, read in its own checkout) writes annotations through the same push code, so on the index only; its `package pipeline patch --metadata-only` re-emits a published version's manifest under a new digest and announces it, and its idempotence check compares the config blob, so a change of annotations alone is skipped (`src/command/package/pipeline/patch.rs:130,413-433`, `docs/reference/cli.md:291-325`). Not checked by the worker: the `ocx` revision the mirror's submodule pins.
- Assistant position 2026-12-04 (unconfirmed), from those facts: writing the annotations on the platform manifest puts them where matching can read them offline, including for locked installs. A backfill republishes under a new digest, which is the route the mirror's `pipeline patch` already takes; its skip check would have to consider annotations. A lock that still pins an old digest keeps a package without annotations, so rules on its version stay undecided until the lock is refreshed; that is the case the three-step setting governs.
- Owner 2026-12-04, side note recorded as a requirement: "we should double check that the glossary is maintained and that we have like a good usage of names that are recognizable and have a solid meaning accross the project". Collisions the assistant can name from code already read in this discussion: "base" is today the package a patch applies to (`patch_bases`, `installed_base_ids` in `crates/ocx_package_manager/src/tasks/clean.rs:229` and `tasks/resolve.rs`) and in this design also a config named by `extends`; "layer" is an OCI layer and here also a config layer; "snapshot" is today both the frozen patch pins (`OCX_PATCH_SNAPSHOT`) and the stored managed config (`snapshot.json`), and here also the proposed host chain file; "policy" is today `[[trust.policy]]` and here the owner's name suggestion for the three-step setting. A worker check of every design term against the project's glossaries is running.
- Checked 2026-12-04 by a research worker (Sonnet), signing. Packages: an install verifies the platform manifest digest, not the index (`crates/ocx_package_manager/src/tasks/pull.rs:324`, `tasks/auto_verify.rs:694`); `package push --sign` "covers the platform manifest ... never the image index" (`crates/ocx_cli/src/command/package_push.rs:165-166`); signatures are OCI referrers on the subject digest, with a fallback tag and the cosign sidecar tag also read (`crates/ocx_sign/src/verify/candidates.rs:102,135`). Trust policy: `[[trust.policy]]` has `scope` (a `registry/repository` prefix or include/exclude lists), `builder` and a non-empty `signers` list (`crates/ocx_trust/src/lib.rs:264-305`); the most specific matching scope governs (`:814`); policies append across the config tiers, and the managed tier may declare them, not system-locked (`crates/ocx_config/src/lib.rs:141`, `crates/ocx_config/src/loader.rs:401`). Managed config: no signature is verified on fetch; the only checks are the layer digest and an optional `tag@digest` pin (`crates/ocx_config/src/managed_config/persistence.rs:236,311`; `ocx_config` has no `ocx_sign` dependency). Patch descriptor: not signature-verified (`crates/ocx_package_manager/src/patch/persistence.rs:66-95`); companions are verified as packages when pulled (`crates/ocx_package_manager/src/tasks/patch_discovery.rs:372,413`), and an already installed companion is not re-verified at compose (`:345`). Index catalogs are signed differently: a detached Sigstore bundle file beside `c/index.json`, not a referrer (`crates/ocx_sign/src/detached.rs:21,61,123`, `crates/ocx_index/src/wire.rs:11,17`). Reuse: `SignPipeline::run` and `VerifyPipeline::run` take a reference plus a caller-supplied subject resolver (`crates/ocx_sign/src/sign/pipeline.rs:40,49`, `crates/ocx_sign/src/verify/pipeline.rs:126,135`); the existing resolvers go through the package index, so a single-manifest artifact needs its own. Not verified by the worker: the `ocx config update` path beyond `update_managed_config`; nothing was built or run.
- Checked 2026-12-04 by the assistant: `[registries."<name>"] signatures` takes `if_declared` (default), `required` or `off`, and an unknown value reads as `required` (`crates/ocx_config/src/lib.rs:257-294`).
- Assistant position 2026-12-04 (unconfirmed), from those facts. The owner's concern that the new types have no index does not apply: a package signature already names the platform manifest digest, so a `config.v2` or `patch.v2` manifest is signed the same way, as a referrer on its digest, and rolling tags do not matter. The real gap is that neither the managed config nor the patch descriptor is verified at all today. Proposal: `ocx config push --sign` and the rule set push with `--sign`; verification before a document is read, with today's `[[trust.policy]]` scoped by registry and repository, no new policy language. Trust order: host-local config names the signer of the seed; a document that passed verification may declare policy for what it names (bases, rule sets, successor), which grants nothing a verified document could not already do by inlining content; a document never vouches for itself. Open, put to the owner: how the first signer reaches a host (named at `ocx config setup`, or taken from the first fetch), and when an unsigned config or rule set is refused (today's per-registry `signatures` setting, or always for the new types). A new binary reading the old package line: that line stays unverified as today unless the owner decides otherwise; the successor it names would then be verified against host-local policy only.
- Checked 2026-12-04 by a research worker (Sonnet), vocabulary. The glossary's source of truth is `website/src/data/glossary.json` (153 terms; `website/src/content/docs/reference/glossary.md` is generated from it); `.claude/rules/arch-principles.md` § Key Concepts holds 19 more for agents. `.claude/rules/docs-style.md:84`: "A word used in a second sense is **reworded**, never explained in place." Defined in the glossary today: patch, patch descriptor, patch snapshot, companion package, managed config, config tier, pin, frozen, layer (OCI sense), descriptor (OCI sense), index, rolling tag, trust policy, track ("One line of tags that cascade together"). Not defined: base, seed, successor, extends, fact, rule, rule set, source, matcher, policy alone, required, version line, update, upgrade, payload, config document. Meanings already in use: "layer" = OCI layer; "base" = `LoadedConfig.base` (the fold without the managed tier, `crates/ocx_config/src/loader.rs:50`) and the package a patch targets; "seed" = the `[managed] source` pointer (`crates/ocx_config/src/managed.rs:4`), the same sense this design uses; "snapshot" = patch snapshot, `ManagedConfigSnapshot`, snapshot build; "policy" = `RefreshPolicy` with values `apply`/`notify`/`manual` (`crates/ocx_config/src/refresh.rs:18`), trust policy, consent policy; "required" = `[managed] required`, `[patches] required`, `signatures = "required"`; "tier" = the config tiers. Commands: `ocx update` re-resolves the lock pins and `ocx upgrade` retags `ocx.toml` bindings and then re-resolves (`crates/ocx_cli/src/command.rs:296,324`); `ocx config update` refreshes the managed snapshot. No earlier domain meaning: successor, extends, fact, rule set, matcher. The worker's pass was a keyword search capped at about two hits per file, not a full audit; the command-line reference pages and `ocx_trust` were not searched term by term.
- Assistant position 2026-12-04 (unconfirmed): six names in this design take a second sense and fall under the project's own reword rule: layer, base, snapshot (the host chain file), policy, requires (beside three `required` keys), version line (the glossary has "track"). Candidates checked for no glossary entry and no hits in the config, patch and command code: `preset`, `chain file`, `resolved chain`, `on_missing`, `on_unknown`, `min_ocx`; with a few unrelated code hits: `fragment`, `enforcement`, `strictness`, `minimum`. Ruled out: `profile` (35 code hits), `overlay` (151), `chain` alone (three glossary terms). The value name `apply` proposed earlier for the three-step setting is withdrawn: it is a `RefreshPolicy` value. `ocx config upgrade` beside `ocx config update` matches the existing `ocx upgrade` / `ocx update` pair. No name is chosen; the list goes to the owner and into the decision record.
- Owner 2026-12-04, decision on signing scope: patch packages are "normally not part of the index, so the website hosted index, but rather just per OCI reference"; "all what we need is some kind of trust policy on the patches level. And the managed config OCI artifacts, and then they use not the index interface but the normal OCI interface". "we need to manage that in the managed config, and we know that there will be one seed with which OCX is installed, which brings that we should support that now, we should test that now, but we should not require it by now." Reason given: requiring it needs more, "like patching the installer with the with the identity", because the initial config is loaded through OCI itself, "And I don't want to widen the topic too much." Recorded: signature verification of config artifacts and rule sets is supported and tested in the first version and not required; the trust policy for them lives in the managed config; verification uses referrers on the manifest digest, not the hosted index; carrying the seed's signer in the installer is out of scope.
- Assistant position 2026-12-04 (unconfirmed), kept from the earlier proposal: a document never vouches for itself, so the seed is verified only when host-local config already names its signer, and otherwise loads unverified as today. Consequence stated once to the owner: while the seed is unverified, verification protects bases and rule sets but not the seed that names their signers. Detail left for the decision record: whether today's per-registry `signatures = "required"` also refuses an unsigned config artifact or rule set from that registry.
- Owner 2026-12-04, question: can a trust policy apply to only a subset of physical addresses; concern about a registry where "some of the packages are part of the HTTP index with a real configuration and some are physical addresses. So we need to make sure that they kind of not conflict."
- Checked 2026-12-04 by the assistant (`crates/ocx_package_manager/src/tasks/signer_rounds.rs:326-380`): verification decides two rounds for a package. The publisher round uses the publishers the index declares for the logical name; the operator round uses `ocx_trust::resolve_tiered` on the target `registry/repository` of the logical name. `[registries."<name>"] signatures` is read per registry: `off` skips the publisher lookup; `required` with no declared publishers refuses the package (`PublishersRequired`); with neither publishers nor a matching policy the package is `Uncovered`. A `[[trust.policy]]` `scope` is a prefix of `registry/repository` or include/exclude lists, most specific wins (worker result above). So a policy can already be limited to a subset of addresses. The conflict the owner fears exists in one place: on a registry with `signatures = "required"` an artifact with no index entry has no declared publishers and is refused by this function. Not checked: whether both rounds must pass when both exist, and whether patch companions on such a registry take this path today.
- Assistant proposal 2026-12-04 (unconfirmed): config artifacts and rule sets are never in an index, so they take the operator-policy round only. On a registry with `signatures = "required"` that reads as: a trust policy must cover the artifact and pass; with the default setting an uncovered artifact loads, per the owner's "not require it by now".
- Owner 2026-12-04, question: is patching the mirror part of this decision record, or does the mirror pick up the richer default annotations automatically with the next OCX release?
- Assistant answer 2026-12-04, from the worker's facts above: the mirror publishes through `ocx_package::Publisher` (library call) and through a subprocess `ocx package push`, so it runs OCX's own publish code. A default that lives in the publisher is picked up for newly mirrored versions when the mirror bumps its OCX submodule; `ocx_package` is an ecosystem crate, and `AGENTS.md` requires the lockstep consumer to be upgraded in the same change series. Today the version annotation is computed in the command-line layer (`crates/ocx_cli/src/command/package_push.rs:399-403`), which the mirror's library path does not pass through, so the default has to move into the publisher (assistant proposal, unconfirmed). Already mirrored versions are not covered by a bump: they need the mirror's `pipeline patch` skip check to consider annotations, and one republish run that gives each version a new digest. Put to the owner: whether that backfill is part of this decision record or an issue in the mirror repository.
- Owner 2026-12-04, decisions on follow-ups: "The backfill should be an issue in the mirror repository, but we need a good way how to do that with the annotations and how they are added." And: "we also need an up an extra issue on having a better way to manage these annotations, maybe a toml file. Which holds these annotations keys line by line, which should be set or something", "Should be a follow up, I guess then." Recorded: two follow-up issues, neither filed yet: (1) in the mirror repository, backfill of annotations for already mirrored versions, including how the annotations are added; (2) a way to manage which annotations a push sets, for example a TOML file listing the keys. In scope of this design stays the contract: `ocx package push` writes the well-known annotations on the platform manifest by default, with an opt-out, and the default lives in the publisher so the mirror gets it for new versions.
- Owner 2026-12-04, decision on the three-step setting: "Three step setting strict required optional is okay." The values are `strict`, `required`, `optional`. On the key: "I think we already have something like policy or what we now call policy in some other flag. Make sure these align. I would call keep it a little bit shorter"; the owner does not like `enforcement` or `strictness` ("I don't like the ones you proposed") and did not pick a key.
- Checked 2026-12-04 by the assistant, how similar settings are keyed today: the key names the thing and the value the stance. `[managed] refresh` takes `apply` / `notify` / `manual`; "policy" there is only the Rust type name `RefreshPolicy` (`crates/ocx_config/src/managed.rs:43`, `crates/ocx_config/src/refresh.rs:18`). `[registries."<name>"] signatures` takes `if_declared` / `required` / `off` (`crates/ocx_config/src/registry.rs:69`). `required` is a boolean key in `[managed]`, `[patches]`, `[records]` and on a descriptor rule (`crates/ocx_config/src/managed.rs:33`, `patch.rs:38`, `records.rs:34`, `crates/ocx_package_manager/src/patch/descriptor.rs:111`). Key candidates with no use as a key or value in the config, patch and trust code or the configuration reference: `mode`, `level`, `requirement`, `need`, `binding`. Another option keeps the key: `required = true | false | "strict"`. Put to the owner; none chosen.
- Owner 2026-12-04, on names: "Not sure what is here conflicting. Like, base is fine. Requires is also fine. Version is also fine", "these are more like very general wordings". On `requires`: "it's just a field of a spec which gets its own description, but it's not like a glossary entry, in my opinion, or should not be." Decision: base, requires and version line keep their names; a spec field is described in the spec reference and gets no glossary entry. The assistant withdraws those collisions: the reword rule in `.claude/rules/docs-style.md:84` binds glossary terms, and none of the three is one. What remains, as an assistant proposal: "layer" is a glossary term in the OCI sense, so docs write "config layer" in full; new terms for the glossary are successor, fact, rule set and matcher.
- Owner 2026-12-04, decision on `signatures = "required"` for directly addressed artifacts: "I think these should be applied to these subpaths as well in that case", and "If it's required, then obviously it is required to have a signature. And if there is no policy, no signature can be verified." On a registry with `signatures = "required"` a config artifact or rule set must be covered by a trust policy and pass; with no covering policy it is refused.
- Owner 2026-12-04: "And file the issues." Filed by the assistant, type Feature each: https://github.com/ocx-sh/ocx-mirror/issues/130 (backfill of annotations for already mirrored versions), https://github.com/ocx-sh/ocx/issues/821 (a file that declares which annotations a push writes), https://github.com/ocx-sh/ocx/issues/822 (vendored environments carry site patches; what a patch freeze pins).
- Checked 2026-12-04 while filing: https://github.com/ocx-sh/ocx/issues/224 (open, "Recommended OCI annotation set for OCX packages") states "Every annotation is optional and stays optional" and that OCX never derives an annotation from the ambient environment inside the client. The owner's requirement that `ocx package push` writes well-known annotations by default changes the first statement; the second still holds when the version comes from the pushed tag and not from the environment. The decision record has to state that it supersedes that line of issue 224.
- Owner 2026-12-04, on the key name: asked "what about mandatory or severity?". Checked by the assistant: neither is used as a config key or value today; `severity` appears in the telemetry payload with `INFO`. Assistant's answer: `mandatory` is a yes-or-no word and repeats or contradicts the values `required` and `optional`; `severity` names how bad a finding is. Owner decision after that: "go for mode as recommended". The setting is `mode = "strict" | "required" | "optional"`, default `required`.
- Owner 2026-12-04, comment on the overview page at the item on field names: "rules keep the colon". Decision: a rule names fields in the colon form (`package:identifier`, `annotation:<key>`, `fact:<name>`); a script keeps dotted paths (`package.identifier`).
- Owner 2026-12-04, comment on the overview page at the open item on which digest `package:digest` is: "single platform build - patches always match against the resolved manifest - no annotation or whatsoever transfer from an index because they are only matches against the resolved manifest". Decision: `package:digest` is the digest of the resolved platform manifest, and a rule sees only what that manifest holds; nothing is carried over from an index.
- Owner 2026-12-04, two comments on the overview page. On the name of the plain-string matcher kind: "literal sounds best imho"; recorded as an owner lean, the kind is `literal` (it replaces the sketch name `exact`). On version lines: "yes a line also covers pre-releases"; decision, a version line such as `"17"` also matches a prerelease such as `17.0.9-rc1`. This reverses the assistant's earlier recommendation. Consequence the assistant stated on the page: a version line is wider than the rolling tag of the same name, which never points at a prerelease (cascade does not move rolling tags for a prerelease without build, checked earlier in `crates/ocx_package/src/version.rs`).
- Owner 2026-12-04, comment on the overview page at the item "Three outcomes: match, no match, unknown": "script has also only yes/no with a reason - thus should be aligned with no(\"$1 is not a valid version\") - examplyar dont take that reason literally". Decision: a matcher has two outcomes, yes or no, each with a reason; a script and a declared condition answer the same way; a missing or unparseable value is a no with a reason. This matches the owner's starting idea in Intent ("a parse error means did not match") and withdraws the assistant's three-outcome proposal, including `unknown(...)` in the script sketch.
- Assistant note 2026-12-04, consequence for `mode` (decided earlier the same day with the first column "rule cannot be decided"): with a bad value now a plain no, `strict` and `required` no longer differ on that case. Assistant proposal (unconfirmed): `strict` fails the command when this binary cannot evaluate the rule at all — a matcher kind or `api` it does not know, or a script that stops with an error or exceeds its limits — while `required` and `optional` skip such a rule and show it. The alternative is two steps again. Strongest counter to the owner's decision, stated once: a rule such as "version >= 17" answers no for a package without a version annotation, so a security patch is skipped without any command failing; it is visible only in the why view. Put to the owner in the comment thread, which stays open.
- Owner 2026-12-04, comment on the overview page at the text "All include conditions must hold (AND). Any hit in exclude removes the package. An OR exists only inside one condition, as a list of values. An OR across conditions is two rules that name the same packages, or a script.": "yes as we discussed". Decision on those semantics. The key names `include` and `exclude` were not part of that yes and stay open as a detail.
- Owner 2026-12-04, comment on the overview page at the item on a binary that does not know a matcher kind: "should be handled like no(\"reason\") match imho - depending on mode resulting in an error". Decision: a matcher kind or parameter the binary does not know yields a no with a reason, and `mode` decides whether that is an error. This answers the reopened question on `strict` in direction: `mode` keeps a case to act on. Still open with the owner: which modes make it an error, only `strict` or `required` as well. Assistant proposals kept (unconfirmed): the no holds for the whole rule, not the single condition, so an unknown kind inside an exclude never widens the rule; and it carries a "cannot evaluate" mark so `mode` can tell it from an ordinary no.
- Owner 2026-12-04, comment on the overview page at the item "Whether the admin can also force the move, and by a date": "sounds like a logic bomb and yagni". Decision: no forced move and no date; dropped, not deferred. The admin announces a successor and each host or pipeline moves with `ocx config upgrade`.
- Owner 2026-12-04, comment on the overview page at the item "Whether ocx patch freeze also pins the outcome per package, so a frozen project gets the same patches from every OCX version": "we should not over-complicate it - imho some frozen state should not be backwards compatible this will get a maintenance hell". Decision: keep the freeze simple; frozen state is not kept backward compatible. The assistant reads this as: `ocx patch freeze` pins inputs only (companions and rule sets by digest), never the outcome per package, and a binary that does not know a snapshot's format version refuses it instead of translating it, which is today's documented behaviour (exit 65, `website/src/content/docs/reference/environment.md:620-632`). A frozen project is then reproducible for a given OCX version, not across versions. https://github.com/ocx-sh/ocx/issues/822 still asks whether a freeze pins the matching inputs or the resulting list; the second half is ruled out by this, and the issue text was not edited.
- Owner 2026-12-04: "That's kind of it. Is now everything answered? I think then we should drain it into a design record markdown, if not already." The assistant answered that one question is carried open (which modes make "cannot evaluate" an error) and put the restate to the owner.
- Owner 2026-12-04, consent to the hand-off and a changed target: "Okay, then let's drain the discussion, but I want to go into a loop thereafter." The discussion drains to a goal loop, not directly to `/hex-architect`; the decision record is the loop's first step.
- Owner 2026-12-04, instructions for that loop, in the owner's words: "there should be relaxed upper number of review execute loops. And also, the last review loop may get another execute loop just fixing the warnings and it should be evaluated if it's converging to not make too many issues. Open rather fix them make at most like five or six but maybe in multiple rounds"; "you should use by far more sub agents this time"; rounds "where multiple sonnet sub agents try to break usage and find new test cases with edge cases to fix", "especially for the entire rolling tags Graph resolution of transitive dependencies, overriding of parent version, and so forth. These need very heavy testing"; "there needs to be a heavy lifting of the documentation. The default case will now be the new patch system, maybe with a smart guide on migrating from the older system." The assistant reads "at most like five or six" as the cap on review and execute rounds, and "Open rather fix them" as: fix findings instead of opening follow-up issues. That reading was shown to the owner in the hand-off report and can be changed in the loop command.
- Owner 2026-12-04, permissions for the loop: "you're obviously allowed to create for every OCXSH repository one feature branch you're allowed to force push to it you're allowed to Run deep verification pipelines and so forth." Recorded as: one feature branch per `ocx-sh` repository, force push to that branch, dispatch of deep verification workflows. Not granted: pushing to a default branch, merging, releasing.
- Owner 2026-12-04, a rule for this run only: "after the design record, make a review round with one fable sub agent with max reasoning on the architecture before going into plan mode and let it refine it. This is now a new special rule." and "And only for this time." This is an exception to the standing rule that Fable never runs as a subagent; it holds for this loop only.
- Note for the loop, 2026-12-04: `AGENTS.md` says a pre-1.0 interface break carries "no migration prose in user docs". The owner asked for a guide on moving from the older system; that request is the owner's exception for this feature.
- Checked 2026-12-01: the `Config` document ignores unknown keys in v0.6.0
  (`crates/ocx_lib/src/config.rs:62`) and v0.6.8
  (`crates/ocx_config/src/lib.rs:72`), as it does today
  (`crates/ocx_config/src/lib.rs:75-83`). A 0.6.x binary whose seed points at a
  leaf with an `extends` key would therefore apply the leaf's own lines only,
  with no error and without the base. A layered leaf cannot share a tag with a
  payload that 0.6.x reads.
- Evidence on layering from the lanes: mise resolves an `include` of an OCI
  source at run time, and its strict mode requires that include pinned to a
  digest (competitive lane, quote second-hand); an operator of about ten
  clusters reports base changes colliding silently with overlays, and a Puppet
  bug shows deep merge failing past three hierarchy levels (community lane);
  Puppet advises short hierarchies and Spack ships `config blame` as the "why"
  view over layered config (prior-art and competitive lanes).

Open, raised by the codebase recon, not yet put to the owner:

- Compatibility route. A released reader ignores unknown descriptor fields and
  hard-errors on a descriptor `version` other than 1
  (`crates/ocx_package_manager/src/patch/descriptor.rs:174-216`). An added
  matcher field would therefore be dropped by 0.6.x, which would then apply the
  patch on the glob alone; a version bump would fail 0.6.x outright.
  The repository's own recorded rule for the managed payload is that a key
  whose meaning changes ships under a new tag family (commit `ae37ddfa` body,
  `website/src/content/docs/guides/manage-config-centrally.mdx:130`). A custom
  `artifactType` is rejected by GitLab's registry
  (https://github.com/ocx-sh/ocx/issues/480), and the managed-config custom
  media type was dropped before release in favour of an ordinary package
  (`.claude/artifacts/adr_managed_config_tier.md:5-13`).
- Compatibility floor. Matching meaning already changed inside the 0.6 line, in
  v0.6.4 (https://github.com/ocx-sh/ocx/pull/566), with identical descriptor
  bytes. Which 0.6.x versions must keep working is not yet stated.
- Signing. The managed payload is unsigned by a recorded deferral
  (`.claude/artifacts/adr_managed_config_tier.md:297`) to two issues that are
  now closed; the archaeology lane found no signature check, without a full
  audit.
- Annotation coverage. The version exists only as the index annotation
  `org.opencontainers.image.version`, written only with `--ci-annotations` or
  `--annotation` (`crates/ocx_cli/src/command/package_push.rs:99-125`); package
  metadata has no version field and nothing reads the annotation at match time.

## Research

- `.agents/research/patch-system-v2-codebase-recon.md` — current managed-config
  and patch implementation, wire formats and unknown-input handling, 0.6.8
  baseline, env operators, determinism, precedence. Landed 2026-11-30.
- `.agents/research/patch-system-v2-prior-art.md` — selector languages,
  behaviour on an unevaluable selector, fleet variation, central versus local
  strength, env merging, reproducibility versus policy updates, OCI format
  evolution. Primary-document scan; gaps listed in its `negative:`. Landed
  2026-11-30.
- `.agents/research/patch-system-v2-competitive.md` — central policy and
  per-package adjustment in mise, Nix, Homebrew, winget, Conda, pip/uv,
  npm/pnpm, Bazel, Spack, Artifactory/Nexus, Docker. Quotes are second-hand
  (summarising fetch); Chocolatey, Scoop and Nexus rows are empty, not "none".
  Landed 2026-11-30.
- `.agents/research/patch-system-v2-repo-archaeology.md` — history of patches
  and managed config: timeline, why the matcher is a glob, replaced approaches,
  how earlier format changes treated older binaries, issue survey. Corrects the
  codebase recon on two points (managed config first shipped in v0.4.2;
  `research_ocx-patches-dist-shim.md` exists under `.agents/research/`). Landed
  2026-11-30.
- `.agents/research/patch-system-v2-community.md` — first-hand operator
  accounts: layered config at scale, targeting on machine-reported facts,
  silent rule misfires, central versus local policy, CA and proxy settings in
  toolchains, version-label reliability, pinned builds under urgent change.
  Many entries are search-summary level and marked so; its `negative:` lists
  the topics with no first-hand account. Landed 2026-11-30.

## Related

- `.claude/artifacts/adr_infrastructure_patches.md`,
  `.claude/artifacts/adr_managed_config_tier.md`,
  `.claude/artifacts/adr_patch_env_resolution_uniformity.md`,
  `.claude/artifacts/design_launcher_patch_identity.md`,
  `.claude/artifacts/plan_patch_lock_advisory_tag.md`,
  `.claude/artifacts/plan_patch_refresh_745.md`
- Overview page of the current design idea, requested by the owner 2026-12-03:
  https://claude.ai/artifact/BNgpoyxye3T9aGzV6tKviH (private). Update it
  whenever a thread here changes: read the page by its link, then publish to
  the same link. It marks each item as owner position, owner lean, proposal or
  open, and it states no decision that this file does not record.
- Open issues: https://github.com/ocx-sh/ocx/issues/690 (a `default` env
  modifier), https://github.com/ocx-sh/ocx/issues/480 (GitLab `artifactType`
  allowlist), https://github.com/ocx-sh/ocx/issues/483,
  https://github.com/ocx-sh/ocx/issues/444,
  https://github.com/ocx-sh/ocx/issues/191,
  https://github.com/ocx-sh/ocx/issues/674,
  https://github.com/ocx-sh/ocx/issues/69

## Open questions

One design-changing question is open with the owner. The entries after it are details; each
carries the assistant's recommendation, which is not an owner decision.

- [NEEDS CLARIFICATION: a rule the binary cannot evaluate (unknown matcher kind, parameter or
  `api`, script error) is a no with a reason, and `mode` decides whether it is an error — in
  which modes?]
  Recommended: only `strict` — with the default `required` failing too, a rule set that uses a
  newer matcher kind would break every older binary the moment it is published.

Details the decision record can settle, each with the assistant's recommendation:

- Config artifacts and rule sets take the trust-policy round only, never the index publisher
  round (assistant proposal; the owner decided what `signatures = "required"` means for them).
- To check in the plan: whether a patch companion that is in no index is refused today on a
  registry with `signatures = "required"` (`crates/ocx_package_manager/src/tasks/signer_rounds.rs:326`).
- The seed is verified only when host-local `[[trust.policy]]` covers it.
- One `ocx config push` writes the old package line and the `config.v2` line.
- A moved host that is rolled back to 0.6.x is seeded again.
- The common-parent override is naming the source in `extends`; no separate key.
- Below the `requires` gate `ocx config update` prints nothing; `ocx config upgrade --check`
  names the reason.
- A superseded base in a scripted `ocx config push` is a notice, with a flag that makes it an
  error.
- Docs write "config layer" in full, because "layer" is a glossary term in the OCI sense. New
  glossary entries in `website/src/data/glossary.json`: successor, fact, rule set, matcher.
  Spec fields such as `requires` are described in the spec reference, not in the glossary.
- The decision record states that default annotations supersede "Every annotation is optional
  and stays optional" in https://github.com/ocx-sh/ocx/issues/224.
- Names not chosen: `include` and `exclude`,
  the rule set publish command, the media types of the two documents, the new state directory,
  the keys of the host snapshot file.
- Several rule files for one set: a later publish-time merge, no wire change.
- To measure or close in the plan: the cost of composing the config on every command, the
  window between a refresh fetching a document and the snapshot naming it while `ocx clean`
  runs, and the flat 0.6.x line going stale between pushes of the leaf.
- Fact still wanted from the owner: with the new cache server, does the old OCX binary fail or
  the machine setup? Only the first can be gated by `requires`.

Out of scope, by owner decision 2026-12-04: exporting the config chain (`ocx export` stays for
packages); renaming today's config keys; a forced or dated move to a successor; requiring signatures on config artifacts and
rule sets, and carrying the seed's signer in the installer; legacy descriptors as a source of a `config.v2`
document; vendor carrying patches and a freeze pinning facts or outcomes (https://github.com/ocx-sh/ocx/issues/822);
the backfill of annotations for already mirrored versions (https://github.com/ocx-sh/ocx-mirror/issues/130); a file that manages which annotations a push sets (https://github.com/ocx-sh/ocx/issues/821).

## Verification

- Owner requirement 2026-12-04: the resolution of `extends` chains, including diamonds and the
  common-parent override, is tested in depth, preferably by unit tests, because the nested-graph
  cases are many and an acceptance-level suite would take too long.
- Proposed by the assistant 2026-12-04, not yet confirmed by the owner: an acceptance test drives a
  released 0.6.x binary (the `ocx-previous` tool of the test group) against a package whose flat
  `config.toml` carries a `[[successor]]` entry, and shows the binary applies the config and
  ignores the entry. A second test shows what the same binary reports when seeded with a
  `config.v2` artifact.
- Owner requirement 2026-12-04: broad edge-case tests; documentation with user examples.
- Owner requirement 2026-12-04: waves of five to ten Sonnet subagents act as users, try to break
  the feature and look for edge cases. Each finding starts a small fix loop in the shape of the
  bug-fix workflow: a failing regression test first, then the fix; not a full planning loop.
- Owner requirement 2026-12-04: signature verification of config artifacts and rule sets is
  tested in the first version, although not required at run time: a signed artifact covered by a
  trust policy loads, a tampered or wrongly signed one is refused, an unsigned one loads under
  the default setting and is refused on a registry with `signatures = "required"`.
- From the owner's decisions 2026-12-04, phrased by the assistant: `ocx package push` writes the
  well-known annotations on the platform manifest by default and omits them with the opt-out; a
  rule matches a package installed from a locked digest with no network; a package without a
  version annotation answers no with a reason in the why view.
- From the owner's decisions 2026-12-04, phrased by the assistant: a Starlark matcher and a
  declared condition give the same yes or no with a reason for the same inputs; a matcher kind
  the binary does not know yields a no with a reason, and `mode` decides whether the command
  fails.
- Owner requirement 2026-12-04: every new term has an entry in `website/src/data/glossary.json`,
  and the docs build links no term in a second sense.
