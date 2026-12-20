# Discussion: Vendored environments carry site patches, and a patch freeze pins what decides them

State: handed-off → plan · Updated: 2026-12-20
Participants: the owner and one assistant session; 2026-12-20
Ratified: 2026-12-20 → plan
Settled: 14 settled, 31 tentative, 0 open
Confidence: ratified by the owner in conversation, by a typed yes to eight numbered items; decisions rest on code read in ocx and in rules_ocx at 29f5980 on 2026-12-20 and on five research files of 2026-12-20; nothing was built or run

## Intent

[ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822). `ocx vendor` renders an environment into a directory and composes it without patches (`crates/ocx_package_manager/src/tasks/resolve.rs:600-611`). A site that patches a package gets the patched environment from `ocx exec` and an unpatched one from a vendored directory. Bazel consumes the vendored tree, so its consumers never see the site's patches.

The issue asks for three things: a vendored environment includes the patches that apply and their effect; a switch with a chosen default; and a decision on what `ocx patch freeze` pins so a build that declares the snapshot file gets the same patches on every machine.

Why now, owner on 2026-12-20: a real site needs it. The owner stated on 2026-12-04 (`.agents/discussions/patch-system-v2.md`) that "the patches should go into the vendor package and also impact its environment. This seems to be a gap and actually kind of important".

Use case, owner on 2026-12-20: "In our infrastructure, we have, for example, certificates, but also like license servers and so forth, or like endpoints to specific infrastructure, specific servers written as patches." For a vendored package the patches "should be optional. So maybe opt in to include the patches." Under remote build execution with Bazel "it is actually required in our infrastructure to have these servers set. Otherwise, our tools don't work."

Outcome shape chosen by the owner on 2026-12-20: a plan, through `/hex-plan`.

## Non-goals

- No change to `ocx patch freeze` or to the snapshot format. A freeze pins neither facts nor the applied patches per package.
- No patch evaluation when a vendored launcher runs. A vendored tree has no `ocx`.
- No promise that two machines with different configuration vendor the same patched tree.
- [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803), the `[env]` table of `ocx.toml` in vendored launchers.
- Models for `inspect --closure`, a toolchain render and `prepare_lazy`; they keep describing the declared closure without companions.

## Requirements

- [settled · human] `ocx vendor` can include the site's patches in the vendored tree: the companion content and the effect on each environment.
- [settled · human] Including patches is optional for a vendor run, leaning opt-in.
- [settled · human] Patches are decided once, at vendor time: the companion content and the environment entries are built into the vendored tree, and nothing is evaluated when a vendored launcher runs (owner, 2026-12-20: "at vendoring time, I thought it's just that the patches are built into the vendor package and that's kind of it if you opt in").
- [tentative · human] A developer on a machine with a company managed config gets the site's patches in the tools Bazel vendors, with no extra step: no freeze, no variable, no attribute. Owner, 2026-12-20: "Just imagine you're using OCX with a company managed config, and then you just use it with Bazel and it does not work. Why does it not work? Because the vendor package does not have the required configurations that are automatically on your machine, but not in the vendor package. This is unpredictable for the developer and simply does not work. So just putting more effort to the developer does not fix it."
- [settled · human] The behaviour is documented, with Bazel named as the special case: local use works as expected, and a remote cache shared by clients and CI needs one managed config for all of them. Owner, 2026-12-20: "I feel it should be documented. Like Bazel is here kind of the odd one because this kind of everything works as expected until you use remote build execution and want like clients and CI use the same cache, right? In that case, you just want one managed config."
- [tentative · human] The same repository is built at several sites whose patch values differ (owner, 2026-12-20: "Several sites, same repo"). One committed snapshot cannot serve every site.
- [settled · agent] Without the opt-in a vendor run behaves as today, and `test/tests/test_vendor_parity.py:214` (V-20b) keeps pinning that default.
- [tentative · human] A Bazel build under remote execution must be able to get the patched tree, because the site's tools do not work without the patched endpoints, license servers and certificates.
- [tentative · human] The plan covers the rules_ocx side too, as work on top of the open pull request [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36) (branch `hex/bazel-rbe-rules-ocx`, head 29f5980 on 2026-12-20). Owner, 2026-12-20, typed after the yes at the gate: "we should also plan the ocx rules adoption on top of the existing pr". The pull request was identified as the only open one in rules_ocx; the owner did not name its number.

## Decisions

- [settled · human] The discussion drains to a plan.
- [settled · human] An opted-in vendor run takes patches from the same selector `ocx exec` uses: an active `OCX_PATCH_SNAPSHOT` decides alone, otherwise the machine's config. The clause of that option that rules_ocx accepts only a declared snapshot file is withdrawn: the owner's later statement that the developer must not carry extra effort replaces it (owner picked the option on 2026-12-20). Strongest counter, stated once: a hand-run vendor then differs per machine, the case Spack documents.
- [settled · human] An opted-in vendor run fails, and leaves the directory untouched, when a matched patch cannot be vendored or a rule cannot be evaluated by the binary (owner picked this option on 2026-12-20). Strongest counter, stated once: this is stricter than `ocx exec` in its default mode, so vendor and exec no longer agree on a non-strict rule.
- [settled · human] `ocx patch freeze` and the snapshot format do not change. An opted-in vendor run writes the applied patches per package into the vendor manifest (owner picked this option on 2026-12-20; two of three council seats).
- [tentative · human] Both site models are supported: sites that share rule sets and differ by `[facts]`, and sites with different rule sources. A repository may be open source and cannot carry a company's snapshot (owner, 2026-12-20: "Maybe it's an open source repository… I would consider both").
- [settled · human] No patches unless asked, on the command line and in rules_ocx alike. The opt-in is one switch with three states, proposed by the owner on 2026-12-20 as a fusion of "opt-in in `MODULE.bazel`" and "opt-in from the environment" ("the opt in can come from the environment itself as well… With an additional --no-patches so in MODULE.bazel you may write patches = false as well"). On `ocx vendor`: a flag turns patches on, its `--no-` form turns them off, and an `OCX_*` variable turns them on when neither flag is given. In rules_ocx: the `patches` attribute of `ocx.project` set to `True` passes the flag, `False` passes the `--no-` form, and unset forwards the variable from the environment (`--repo_env` or the machine). The attribute beats the environment. This is the existing `translucent` class of rules_ocx (`ocx/private/repo_utils.bzl:62-65`, `OCX_CONFIG` with the `config` attribute). It replaces DV-8 and the earlier default-on position.
- [settled · agent] The switch is the same on both tiers: `ocx vendor` and `ocx package vendor` on the command line, `ocx.project` and `ocx.package` in rules_ocx, with one variable and one precedence table. Owner question, 2026-12-20: "what about non-project packages, they get the same patches bazel interface?" Both tags already carry `config` and `no_config` as twins (rules_ocx `ocx/extensions.bzl:74-92`, `:134-158`) and share one argument builder (`ocx/private/set_repo.bzl:255-276`). A patch rule matches a package, not project membership.
- [tentative · recon] `ocx.toml` already has a per-package key `no-patches = true` that keeps one package out of patch overlays (`crates/ocx_cli/src/command/status.rs:395`, `crates/ocx_cli/src/command/toolchain_env.rs:225`). An opted-in project vendor run honours it, as `ocx exec` does. The package tier reads no `ocx.toml` (rules_ocx pins `OCX_NO_PROJECT=1`), so it has no per-package exclusion. A run-wide flag spelled `--no-patches` would reuse that word at another scope; this goes to the name list.
- [tentative · agent] The `--no-` form is allowed by ARGS-VAL-04 only because the variable can turn patches on; without the variable it would be a negation added for symmetry.
- [tentative · agent] The owner's no-extra-step requirement is met by the site, not by a default: a site ships one system bazelrc file with the opt-in variable and the address, next to its managed config. Every repository on that machine then gets patched tools, including repositories whose `MODULE.bazel` the site cannot edit. Strongest counter, stated once: a variable exported in one developer's shell changes the tree bytes and the remote cache keys with nothing in the repository showing it; `patches = False` is the pin for a repository that must not vary.
- [tentative · agent] `patches = True` with no managed config address and no patch configuration vendors an unpatched tree and succeeds, as `ocx exec` does with nothing configured. An outside contributor to an open-source repository still builds.
- [settled · human] The managed config address for a Bazel build is environment configuration: it is set in a bazelrc file (`--repo_env=OCX_MANAGED_CONFIG=<reference>`), or in the machine's environment, and not in `MODULE.bazel`. rules_ocx gets no `managed_config` attribute. Owner, 2026-12-20: "it's literally in environment configuration. So this should be kind of in the bazel RC, I guess, and not within the bazel file itself to set the managed config." Different environments (workstation, CI) name different addresses this way.
- [settled · human] rules_ocx never reads the config the machine adopted with `ocx config setup`; the address is supplied to the build (owner, 2026-12-20: "we do not use the machines managed config but have to supply it"). Row R-4 stays as it is. This withdraws the earlier "machine first" fallback.
- [settled · agent] rules_ocx syncs the managed config into its scratch home itself (`ocx config update`) before it vendors. This replaces the rules_ocx statement that the repository rules never run `ocx config update` (rules_ocx `docs/concepts/config-chain.md:61`).
- [tentative · agent] rules_ocx makes Bazel fetch the vendored repository again, on its own, when the opt-in or the address changes. Both are tracked environment values. A moved tag behind an unchanged address is not covered and is an open question.
- [tentative · agent] A vendored tree is an input of every action that uses its tools, so two machines share remote cache entries only when the same patches were applied. Clients and CI that share a cache name one managed config address and one opt-in for Bazel, for example in the repository's checked-in `.bazelrc`. Two vendor manifests can be compared to find a split, because each lists the applied patches.
- [tentative · agent] A patched tree follows the machine that vendored it. Two machines with different configuration produce different trees, and that is accepted.
- [tentative · agent] [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803) is planned apart. The overlay order to keep is: composed environment, then the companion overlay, then `[env]` (`crates/ocx_package_manager/src/tasks/resolve.rs:622-627`).
- [tentative · recon] Rows OQ-31 and DV-8 were written by the architect worker of an unattended goal loop ([5db928650](https://github.com/ocx-sh/ocx/commit/5db928650)); no owner ruling on them exists.
- [tentative · human] Row OQ-31 of `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md` is revisited: a vendored environment can include the patches that apply.

## Assumptions

- [tentative · recon] `[facts]` from config is the only matcher input that varies by machine besides the identity names a package composes under. The code detects no host facts (`crates/ocx_script/src/matching.rs:42-66`).
- [tentative · recon] A vendored launcher record is of kind `direct` and its environment is baked at vendor time, so a patch overlay is written once and needs no evaluation at run time (`crates/ocx_launch/src/launch.rs:36`, `:64-66`).
- [tentative · recon] One vendored tree covers one platform, and `ocx patch freeze` evaluates for the host platform.

- [tentative · recon] Today a managed config does not reach a Bazel vendor run at all. rules_ocx gives every `ocx` run a scratch `OCX_HOME`; the managed snapshot lives in `$OCX_HOME/state/managed-config/` (`crates/ocx_config/src/managed_config/paths.rs:11-50`), so the scratch home holds none. Only the system file, the user file and `OCX_CONFIG` files apply. A required `[managed]` source exits 78, and "The repository rules never run `ocx config setup` or `ocx config update`, because adopting a managed config is an explicit human step" (rules_ocx `docs/concepts/config-chain.md:59-61`). The owner's failing case therefore has two causes: the managed tier is absent, and vendor drops patches.
- [tentative · recon] rules_ocx already watches the system and user config files and every file of an ambient `OCX_CONFIG`, and already forwards `OCX_MANAGED_CONFIG` (rules_ocx `ocx/private/repo_utils.bzl:42-70`, `:580-640`). `OCX_MANAGED_CONFIG` is an OCI reference that overrides `[managed].source` for one invocation and never fetches by itself (`website/src/content/docs/reference/environment.md`, `OCX_MANAGED_CONFIG`).
- [tentative · recon] Flag conventions: a boolean is a value-less switch (ARGS-VAL-01); negation is spelled `--no-<positive>` (ARGS-VAL-03); a `--no-X` needs a `--X`, and a `--no-X` added only for symmetry is named as a fault (ARGS-VAL-04, `.claude/skills/cli-json-reference/value-grammar.md:52-53`). Rule IC-13 derives the variable `OCX_PATCHES` from a flag `--patches`, and `OCX_PATCHES` already exists with another meaning (`crates/ocx_cli/src/app/seam.rs:772`).

- [tentative · human] Owner lean, 2026-12-20, which replaced the default-on and machine-fallback positions (now rewritten under Decisions): no patches unless asked. The Bazel rule opts in as the `ocx` command does, and the managed config is supplied explicitly instead of taken from the machine. "wouldn't it be the cleanest to have like no patches at all? Then you have to opt in with patches, also via the bazel rule. But also now here in the OCX command. But we do not use the machines managed config but have to supply it." The owner dislikes `--repo_env` as the carrier ("Thought like a dedicated flag is better") and asked whether the address belongs in `MODULE.bazel` or always in a bazelrc file; that is open.
- [tentative · recon] A dedicated Bazel flag is not available to a repository rule: user-defined flags are build targets ([configurable attributes](https://bazel.build/docs/configurable-attributes)), and a repository rule runs before targets exist. The inputs a repository rule has are its attributes, watched files and environment variables (`--repo_env`). The second sentence is an inference, not a quoted statement.

## Threads

- Closed 2026-12-20: where patches for a vendor run come from (see Decisions).
- Closed 2026-12-20: what a vendor run does when a patch cannot be applied (see Decisions).
- Closed 2026-12-20 (see the later entry): what a freeze pins, the facts or the outcome per package, or both, and how facts reach a vendor run when one repository builds at several sites. The council landed 2026-12-20: two seats keep the snapshot unchanged, one wants the applied patches recorded per package; all three reject pinning the outcome in the snapshot.
- Closed 2026-12-20: how sites differ. Both occur, so the patch input must be able to come from the machine.
- Closed 2026-12-20: what a freeze pins. Nothing new; the vendor manifest records the applied patches.
- Closed 2026-12-20 by the owner's no-extra-step requirement (the snapshot question that preceded it is withdrawn): how rules_ocx learns which patches to bake. Owner, 2026-12-20: "local and CI will have different configurations maybe… I would tend to declare snapshot file, but then it's difficult." Recon: `ocx/private/repo_utils.bzl:42-70` in rules_ocx classes each `OCX_*` variable as site, translucent or explicit; `OCX_CONFIG` is translucent (machine value forwarded, the `config` attribute overrides, file watched), and `OCX_PATCH_SNAPSHOT` was on that list until rules_ocx [9d802d7](https://github.com/ocx-sh/rules_ocx/commit/9d802d7).
- Closed 2026-12-20: [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803) (`[env]` of `ocx.toml` in vendored launchers) is out of scope here and planned apart.

## Success criteria

- [tentative · agent] With the opt-in and a managed config address supplied to Bazel (attribute or environment for the opt-in, environment for the address), a repository that uses rules_ocx builds under remote execution, and the tool sees the patched variables and companion files.
- [tentative · agent] The same build without the opt-in, or with `patches = False` against an environment that opts in, produces the tree it produces today.
- [tentative · agent] A site that ships one system bazelrc file with the opt-in and the address gets patched tools in a repository that declares nothing about patches.
- [tentative · agent] `ocx vendor` without the opt-in writes the same bytes as today; `test/tests/test_vendor_parity.py:214` stays green unchanged.
- [tentative · agent] An opted-in vendor run whose patch cannot be applied exits with an error and leaves the target directory as it was.
- [tentative · agent] The vendor manifest of an opted-in run names, per package, the patches that were applied.
- [tentative · agent] The rules_ocx page `docs/concepts/config-chain.md` and the OCX pages on vendoring and patches state how the address is set in a bazelrc file, that patches are baked at fetch time, and that a shared remote cache needs one address for clients and CI.
- [tentative · agent] After the opt-in or the address changes, the next Bazel build vendors again without a manual step.

## Research

- `.agents/research/research_vendor_site_patches_codebase_recon.md`, landed 2026-12-20.
- `.agents/research/research_vendor_site_patches_prior_art.md`, landed 2026-12-20.
- `.agents/research/research_vendor_site_patches_archaeology.md`, landed 2026-12-20.
- `.agents/research/research_vendor_site_patches_competitive_community.md`, landed 2026-12-20.
- `.agents/research/research_vendor_site_patches_council.md`, landed 2026-12-20.

## Related

- [ocx-sh/ocx#822](https://github.com/ocx-sh/ocx/issues/822), the issue under discussion.
- [ocx-sh/rules_ocx#36](https://github.com/ocx-sh/rules_ocx/pull/36), open: the rules_ocx pull request the Bazel side of this work is stacked on.
- [ocx-sh/ocx#803](https://github.com/ocx-sh/ocx/issues/803), open: whether vendored launchers apply the `[env]` table of `ocx.toml`.
- `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md`, rows OQ-31 (line 267) and DV-8 (line 299).
- `.claude/artifacts/adr_patch_config_v2.md`, D13 and D14 (snapshot format version 3, one patch world per invocation).
- `.claude/artifacts/plan_vendor_rules_ocx.md`, contracts C-005 and C-006.
- `.agents/discussions/patch-system-v2.md`, the owner's statements of 2026-12-04 that led to the issue.
- `.agents/discussions/vendor-exec-alignment.md`, vendored launchers follow `ocx exec`.

## Open questions

Files and interfaces the work touches: `crates/ocx_package_manager/src/tasks/resolve.rs` (`compose_vendor`, `build_site_patch_set`), `crates/ocx_package_manager/src/tasks/vendor.rs`, `crates/ocx_package_manager/src/composer.rs` (`ComposePaths::vendor`), `crates/ocx_package/src/vendor.rs` (the vendor manifest, an additive field), `crates/ocx_launch/src/launch.rs` (`DirectRecord`), the `ocx vendor` and `ocx package vendor` flags in `crates/ocx_cli/src/command/`, `test/tests/test_vendor_parity.py`, the decision record `.claude/artifacts/adr_vendor_rules_ocx_remote_execution.md` (rows OQ-31, DV-8, R-4) with contracts C-005 and C-006 in `.claude/artifacts/plan_vendor_rules_ocx.md`, the pages `website/src/content/docs/explanation/patches.mdx` and the vendor manifest reference, and in the rules_ocx repository `ocx/private/repo_utils.bzl`, `ocx/private/set_repo.bzl` and `ocx/extensions.bzl`.

- [NEEDS CLARIFICATION: does `ocx config update` work in a scratch home that holds no seed, given only `OCX_MANAGED_CONFIG`, and does Bazel fetch again when the tag behind the address moves?]
  Recommended: test both before the plan fixes the repository rule's steps — the CI guide already pairs the variable with `ocx config update` (`website/src/content/docs/guides/manage-config-centrally.mdx:128`), and a moved tag is network state that Bazel cannot watch, so the rule may need the resolved digest as a recorded fact.
- [NEEDS CLARIFICATION: system and user config files and `OCX_CONFIG` files reach the scratch home today and may hold `[patches]` or rule sets of their own. Does an opted-in Bazel vendor run bake those too, or only what the supplied managed config brings?]
  Recommended: bake them — the rule is "what `ocx exec` would apply under this configuration", rules_ocx already watches those files, and `no_config` already removes them.
- [NEEDS CLARIFICATION: may a patched tree enter a shared remote repository contents cache?]
  Recommended: no, unless the cache key covers what decided the patches — row R-4 lets only trusted lanes write that cache, and a patched tree is specific to a machine's configuration.
- [NEEDS CLARIFICATION: what are the names of the flag pair, the variable and the rules_ocx attribute?]
  Recommended: the plan puts a checked list of candidates to the owner — rule IC-13 derives the variable from the flag, `--patches` gives `OCX_PATCHES`, and that variable already exists with another meaning (`crates/ocx_cli/src/app/seam.rs:772`), so `--patches` and `--no-patches` from the issue cannot be used as written. A flag and a variable are frozen interfaces in the 0.7.x line.
- [NEEDS CLARIFICATION: does `DirectRecord` hold a companion's rows without a record format change, and where does companion content go in the tree?]
  Recommended: read `crates/ocx_launch/src/launch.rs:45-139` and `ComposePaths::vendor` (`crates/ocx_package_manager/src/composer.rs:939`) before the plan fixes a layout — the record is the launcher's wire format, and a companion is outside today's `p/<HEX16>` key set.
- [NEEDS CLARIFICATION: on the CLI, what happens when a vendor run without the opt-in meets a patch the system tier marks required?]
  Recommended: unchanged behaviour, the tree is unpatched — the opt-in is the owner's stated default, and the acceptance test V-20b pins exactly this case.

## Verification

- Acceptance, `ocx vendor` with the opt-in on a home that patches a package: the manifest's environments equal `ocx --format json env --pinned` on the same home, with package paths under the token; the companion's files are in the tree with the bytes, executable bit and link targets of the installed content; a vendored launcher run with no `ocx` on `PATH` shows the patched variable.
- Acceptance, without the opt-in: `test/tests/test_vendor_parity.py::test_matching_patch_rule_leaves_manifest_byte_identical` passes unchanged.
- Acceptance, failure: a matched companion with no build for the tree's platform, and a rule the binary cannot evaluate, each end the run with an error and leave the target directory as it was.
- Acceptance, both patch worlds: one case under a `config.v2` rule set and one under a v1 `[patches]` descriptor.
- rules_ocx end to end, the four states: attribute unset and variable unset gives today's tree; attribute unset and variable set gives the patched tree; `patches = True` gives the patched tree with the variable unset; `patches = False` gives today's tree with the variable set. In the patched cases an action that runs the tool sees the patched variable. Changing the variable or the address makes the next build vendor again.
- Not verifiable here: Windows and macOS hosts, and a real remote execution cluster; those run in CI.
