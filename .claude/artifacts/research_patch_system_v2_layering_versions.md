# Research: Config layering, common-ancestor version pins, range grammars, version gates, explain views

## Metadata

**Date:** 2026-12-04
**Domain:** packaging
**Triggered by:** Patch system v2 design: `extends` graph with diamonds, "common-parent override", version-line/range matcher, `requires` gate, explain view. Complements `research_patch_system_v2_prior_art.md` (not repeated here).
**Expires:** 2027-06-04

Legend: V = verified from a primary doc fetched this session; S = from general knowledge / not re-fetched; U = a fetched page did not say. "Inference" marks my reasoning, not a source.

## Direct Answer

1. No surveyed ecosystem lets an intermediate (non-root) dependency override a transitive version. Bazel, Cargo, Go, npm, Yarn: root only (V). The nearest precedent for "an ancestor settles it for its subtree" is Maven inheritance (`dependencyManagement` in a parent, nearest-wins) and npm's nested override keys (scoped by tree position, still root-authored). OCX's common-parent override is novel in who may author it, but it is justified by a different trust shape: the extends graph is an org-controlled hierarchy, not a public dependency tree.
2. The rule can be a pure terminating function with no fixpoint: resolve top-down with a pin environment built only from strict ancestors (see section 2).
3. 17-means-any-17.x-including-prereleases is the outlier; npm/Cargo/PEP 440 all exclude prereleases by default. Keep it, but state it once and test the `<17` / `<17.0` boundary.
4. Version gate: read one frozen key before full parse, hard error, no warn mode.
5. Explain view: Spack `config blame` is the model (file:line per merged value).

---

## 1. Inheritance, diamonds, who may override

| System | Diamond / order | Who may override a transitive version | Conflict report | Source |
|---|---|---|---|---|
| Python C3 MRO | Linearized; monotonic; direct bases keep listed order | n/a | Refusal: inconsistent ordering raises TypeError ("Cannot create a consistent method resolution order") | V docs.python.org/3/howto/mro.html |
| tsconfig `extends` | Base loaded first, inheritor overrides; relative paths resolve against the originating file; circularity not allowed; `files`/`include`/`exclude` replace, not merge | n/a | Circular = error | V typescriptlang.org/tsconfig |
| Renovate presets | Nested presets allowed; `visitedPresets` debug log lists merged presets; page does NOT document order, cycles, duplicates, array merge | n/a | Unresolvable reference = config error in every repo that extends it | V docs.renovatebot.com/config-presets (U on the rest) |
| Bazel bzlmod | MVS: highest version any dependent asks for | Root module only: `single_version_override`, `multiple_version_override` "only take effect in the root module" | yanked version selected = error; `multiple_version_override` naming a version absent from the graph = error; a dependency above every allowed version at its compat level = error | V bazel.build/external/module, bazel.build/rules/lib/globals/module |
| Go | MVS, highest required, deterministic, no lock needed | `replace` and `exclude` honoured only in the main module; `replace` on a version not required has no effect | none (MVS never conflicts) | V go.dev/ref/mod |
| Cargo | Greedy max within range | `[patch]` read only from the workspace root; patches in dependencies ignored; "applies transitively but can only be defined at the top level" | n/a | V doc.rust-lang.org/cargo/reference/overriding-dependencies.html |
| npm | n/a | `overrides` root only; keys nest to any depth (scoped by ancestor, optionally by ancestor version); overriding a direct dependency with a different spec = `EOVERRIDE` error; `$name` copies a direct dependency's spec | EOVERRIDE | V docs.npmjs.com package-json#overrides |
| Yarn | n/a | `resolutions` "can only be set at the root"; elsewhere a warning; keys allow one level of specificity (`parent/child`, version-qualified parent) | warning | V yarnpkg.com/configuration/manifest |
| pnpm | n/a | page fetched does not say (U); per-project overrides work only with per-project lockfiles | n/a | V pnpm.io/settings (partial) |
| Maven | Nearest definition wins; equal depth = first declaration wins | Any ancestor POM via `dependencyManagement`; "management takes precedence over mediation for transitive dependencies"; child POM declaration beats parent's | none (silent nearest-wins) | V maven.apache.org dependency-mechanism |
| Kustomize bases/components, Helm library charts, ESLint extends | not fetched (S): all are ordered "later wins"; none refuses a version mismatch because none identifies a base by version+digest | n/a | n/a | S |

Findings
- Root-only is the near-universal rule because an override in a library would be action at a distance for every consumer. Npm and Yarn still let the root scope an override by ancestor path: this is "who authors" = root, "where it applies" = subtree.
- Two tolerance styles: MVS systems (Bazel, Go) never conflict, they pick the max; Maven silently picks the nearest. Only C3 and OCX's planned rule *refuse* on inconsistency, and C3's refusal is the closest analogue: a stated order that cannot be honoured is an error, not a silent pick.
- C3 property worth borrowing: local precedence (an extender's listed order is kept) and monotonicity (an ordering seen in a base is kept in every extender). Plain first-seen DFS, which OCX env composition uses, gives local precedence but not monotonicity (V for C3 definition; DFS claim is inference).
- Maven is the only precedent where a non-root node settles a version, and it settles by position (nearest) with no refusal. Nobody refuses-then-lets-an-ancestor-fix, so error-text design has no direct precedent.

Recommendation (OCX): keep refusal + common-ancestor pin. Error must name both full paths root-to-leaf and print the copy-pasteable fix ("add `<repo>@<digest>` to the extends of `<nearest common ancestor>`"), since the author of the common ancestor is who can fix it. Say which ancestor is eligible (the nearest common ancestor, plus any above it).

## 2. Algorithm: override at a non-root common ancestor

Precedent (items 1): none authoring-wise; npm nested keys and Yarn `parent/child` are scoped-by-path overrides, root-authored (V).

Pitfalls (inference unless noted)
- An override swaps a digest, so the replacement's own `extends` may differ: edges and repositories appear or vanish. Pins computed before the swap can be stale after it. This is the same issue Bazel sidesteps by ignoring non-root overrides and by requiring `multiple_version_override` versions to already exist in the graph (V).
- Cycles: a replacement digest may extend one of its own ancestors. Cycle check must run on the final graph, not the pre-swap one.
- Order dependence: if conflicts are found in traversal order and pins added as discovered, the result depends on edge order. Avoid by deriving pins from text only.
- Go: `replace` on a module not otherwise required is a no-op (V). Same shape: a pin naming a repository the subtree never reaches should be refused or ignored explicitly, not quietly accepted.

Pure, terminating formulation (inference)
- Recurse top-down. State passed to a node = pin environment `P` (repository -> digest) built from the extends entries of its strict ancestors; where two ancestors pin one repository, the outermost (nearest root) wins. That matches "nearest common parent to the root wins".
- Loading a node under `P`: each extends entry for repository R resolves to `P[R]` if present, else to the entry's own digest. The node's own entries then extend `P` for its children (not for itself or siblings).
- Equivalence to the stated rule: if ancestor A names R and some path inside A's subtree reaches R at a different digest, A's own path A->R conflicts with it, A is a common ancestor naming R, so A pins. If no other path differs, applying A's entry as a pin changes nothing. Pins from a node reaching R on one path are therefore harmless, matching "does not settle it". After substitution, anything still reaching two digests of R with no ancestor naming R is refused with both paths.
- Termination: recursion is structural on the path (P depends only on strict ancestors), memoize on (digest, relevant slice of P), visited-on-stack for cycle refusal, plus a hard cap on distinct nodes and depth as a backstop for pathological published graphs. No fixpoint iteration is needed. If a fixpoint is chosen instead (find conflicts, add pin, reload), pins are only ever added and each is keyed by (repository, ancestor), so it still terminates, but needs the cap because swaps can add repositories; the top-down form is simpler and order-independent.
- Same-digest dedup: key sources by resolved digest (as planned), so a diamond at one digest loads once; a pin to a digest already loaded is free.
- Pin entry must be able to say "this is an override, not a new base", or the author cannot tell the pin from an edge. Cargo/Bazel use a separate section for this (V `[patch]`, `*_override`); a plain extends entry doubling as a pin (as planned) is Maven-like and ambiguous when A wants R as a base AND as a pin. Cheap fix: explain output marks which entries acted as pins.

## 3. Version grammars and prerelease inclusion

| System | Prerelease rule | Operators / quirks | Source |
|---|---|---|---|
| npm semver | A prerelease satisfies a range only if a comparator in the same set has the same [major,minor,patch] and a prerelease tag; `includePrerelease` overrides | `^` ("does not modify the left-most non-zero digit", so `^0.2.3` = `>=0.2.3 <0.3.0`), `~`, `||` for OR | V docs.npmjs.com/cli/v6/using-npm/semver |
| PEP 440 | Prereleases (incl. dev) "implicitly excluded from all version specifiers"; included if already installed, explicitly requested, or the only match | `~=` (needs 2+ segments), `==` with `.*` prefix, `!=`, `===` raw-string escape hatch "heavily discouraged"; order `.devN, aN, bN, rcN, final, .postN`; local `+x` sorts above base | V packaging.python.org version-specifiers |
| Cargo VersionReq | Same-tuple-with-prerelease rule like npm (S, not re-fetched) | bare `1.2` means `^1.2`; many users expect exact (S) | S |
| Maven / Gradle | Qualifiers (`-rc`, `-SNAPSHOT`) sort below release; interval ranges `[1.0,2.0)`; Gradle `1.+`, `strictly`/`prefer`/`reject` (S). Maven's own page recommends against ranges for reproducibility (V dependency-mechanism) | S/V |
| Spack | `@3` matches any 3.x.y (prefix); `@=1.0` exact; `1.2rc1 < 1.2`; `develop/main/...` above numerics | `@1.0` also matches `1.0.1`, a known trap | V (prior-art file) |

Where OCX sits
- "17 = any 17.x including prereleases" is a prefix match like Spack `@3`, but unlike npm/Cargo/PEP 440 it includes prereleases. That is defensible for a line selector (a line is a series, not a floor) but is the opposite default of every range grammar above. Consequence: lines and ranges must be documented as two matchers with two prerelease rules, as planned, not one.
- Regrets to avoid, all visible above: `^`/`~` zero-major special cases (npm); `||` precedence with space-AND is fine but easy to misread; `~=` multi-segment trap; `===` escape hatch invites non-semantic matches; bare version meaning caret (Cargo). OCX's closed set `>= > <= <` + space AND + list OR is the plain subset that none of these regretted. Missing vs Terraform/PEP: `!=` (exclude one bad release). Consider it only if a real case appears (Bazel offers `-X.X.X` for the same need, V).
- Boundary trap (inference): with prerelease < release, `<17` and `<17.0.0` match `17.0.0-rc1`. Decide and test this single case; the PEP 440 reading ("`<V` excludes prereleases of V unless V is itself a prerelease") exists precisely because this surprised people (S on rationale).
- Variants: no surveyed grammar orders across qualifiers except by one total order (Spack's infinity names, PEP 440 local). Safer for OCX: a range compares only within one variant; cross-variant never matches, rather than inventing an order.

## 4. Minimum-tool-version gates

| System | Key | When unmet | Source |
|---|---|---|---|
| Go | `go` directive in go.mod | Since 1.21 mandatory: toolchains "refuse to use modules declaring newer Go versions"; before 1.21 advisory (regret/lesson) | V go.dev/ref/mod |
| Cargo | `rust-version` | Error ("Cargo will report that as an error"); bypass `--ignore-rust-version`; resolver may prefer compatible dependency versions via `resolver.incompatible-rust-versions = fallback` (details in resolver page, not fetched) | V doc.rust-lang.org/cargo/reference/rust-version.html |
| Terraform | `required_version` | "prints an error and exits without taking actions"; also applies to modules; CLI only, not providers | V developer.hashicorp.com/terraform/language/terraform |
| npm | `engines` | Advisory warning unless `engine-strict` | V docs.npmjs.com package-json |
| Bazel | `module(bazel_compatibility=[">=X", "<=Y", "-Z"])` | "does NOT affect dependency resolution", only checks the running version; failure severity not stated on the page (U) | V bazel.build/rules/lib/globals/module |
| pre-commit | `minimum_pre_commit_version`, default `'0'`, at config top level and in hook manifests | page does not say (U) | V pre-commit.com |
| GitHub Actions runner gates | not researched (S: runner enforces minimum for some actions' runtimes) | | S |

Pattern: a tiny frozen key, enforced before the rest is interpreted. Warn-only gates (npm, Go pre-1.21) decay into ignored gates; Go changed to mandatory. Ignore-flag exists in Cargo only.

Recommendation (OCX): `requires` top-level, read by a minimal pre-pass that tolerates unknown fields (otherwise an older ocx dies with a parse error instead of the gate message). Hard error, printing own version, required version, and the document that demanded it (any node in the extends graph can trip it). Gate checks the whole graph before merge. No warn mode, no bypass flag. Keep the key name and grammar frozen forever (the gate cannot itself be versioned). Gate does not influence resolution (Bazel's stance).

## 5. Explain views

| Tool | Shows | Source |
|---|---|---|
| Spack `config blame` | Merged view where every setting is labelled with its origin file and line, or `_builtin` / `command_line`; scopes ordered defaults < system < site < plugin < user < spack < environment < custom < command line; `::` fully replaces lower scopes; lists default to prepend, `+:`/`-:` | V spack.readthedocs.io/en/latest/configuration.html |
| `git config --show-origin` | Per value: scope-and-file origin (S) | S |
| Hiera `lookup --explain` | Hierarchy levels consulted and which supplied or merged the value (S; Puppet doc fetch redirected, not verified) | S/U |
| Renovate | `visitedPresets` in debug log: every merged preset in absolute form | V config-presets page |
| Kustomize, Ansible | Not researched: no per-key provenance in default output that I verified | U |

Recommendation (OCX): follow Spack, with the graph added. `ocx ... config explain` should print (a) the topological load order with digest per source, (b) per key: winning value, source ref + digest, and shadowed values below it, (c) every pin that acted and every diamond deduped, (d) on refusal, both paths. Machine form via `--format json` (interface contract applies). Cost-saving: the resolution function in section 2 can emit this provenance as a by-product, so explain and apply cannot drift.

---

## Sources

- https://docs.python.org/3/howto/mro.html
- https://www.typescriptlang.org/tsconfig/#extends
- https://docs.renovatebot.com/config-presets/
- https://bazel.build/external/module
- https://bazel.build/rules/lib/globals/module
- https://go.dev/ref/mod
- https://doc.rust-lang.org/cargo/reference/overriding-dependencies.html
- https://doc.rust-lang.org/cargo/reference/rust-version.html
- https://docs.npmjs.com/cli/v11/configuring-npm/package-json#overrides
- https://docs.npmjs.com/cli/v6/using-npm/semver
- https://yarnpkg.com/configuration/manifest#resolutions
- https://pnpm.io/settings#overrides
- https://maven.apache.org/guides/introduction/introduction-to-dependency-mechanism.html
- https://packaging.python.org/en/latest/specifications/version-specifiers/
- https://developer.hashicorp.com/terraform/language/terraform
- https://pre-commit.com/#top_level-minimum_pre_commit_version
- https://spack.readthedocs.io/en/latest/configuration.html
