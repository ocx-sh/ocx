# Research: Security model for fetched config documents, delegated trust and rule sets (patch system v2)

## Metadata

**Date:** 2026-12-04
**Domain:** security
**Triggered by:** Second generation of managed config and patches: remote `extends`, rule-set sources, successor pointer, rolling tags, optional signatures
**Expires:** 2027-06-04

## Direct Answer

1. TUF classes: rollback, freeze, endless data, mix-and-match and arbitrary software all apply to rolling-tag config documents; key compromise applies through the signer; slow retrieval is out of scope in TUF itself and is solved by timeouts. Cheapest set of mitigations: per-document size cap, a hard cap on extends depth and on distinct sources, a per-source monotonic `version` (or generation) recorded in the host store, an `expires` field, and digest-pinned closure.
2. Delegation: every comparable system confines the delegate to the delegator's scope (TUF) or has no delegation at all (Notation, policy-controller, Kyverno are flat). Recommend attenuation: a verified document may declare trust policy only for the registries/repositories/packages it names or that sit under the names its own signer is already trusted for; it may never widen, never raise a registry from optional to weaker, never remove a `required`.
3. Seed: trust on first use with an unverified seed is a real residual risk. It bounds to "whoever controls the seed fetch at install time controls the host's config root". Mitigate with digest-pinned seed, explicit host-local signer opt-in, and a loud one-time prompt/record.
4. Annotation-driven selection is safe only if rules can narrow, and the companion is named by the rule author. Never compute a companion from publisher metadata.
5. Starlark: no I/O and termination are language properties, but memory/CPU caps are the host's job. Needs step budget, memory cap, wall clock, input size cap, and opaque reason strings.
6. Downgrade: per-source high-water mark, refuse regression unless an explicit operator override. A flat 0.6.x payload has no version, so treat "no version" as version 0 and refuse once any versioned document has been seen for that source.

## Threat table

| Threat | Applies? | Proposed mitigation | Cost |
|---|---|---|---|
| Rollback (tag re-pointed to older, still validly signed doc) | Yes, high. Signatures carry no freshness; Notation docs advise short-lived certs plus strict expiry for this | Per-source high-water mark of `version` in host store; refuse lower; explicit `--allow-rollback` override | Low: one small state file per source |
| Freeze (stale doc served forever, successor/revocation hidden) | Yes | `expires` timestamp in doc, checked against a fixed fetch-start time (TUF 5.1); stale beyond N refresh failures: warn, then fail closed only for `signatures = required` sources | Low |
| Mix-and-match (doc A from time t1 with rule set B from t2) | Yes, since extends and rule sets are separate rolling tags | Reference extends and rule sets by digest inside a verified parent, or record the resolved digest closure in a lock/snapshot record and apply atomically | Medium: needs a closure record |
| Arbitrary software (companion that injects CA certs / proxy / telemetry endpoint) | Yes, the central risk | Verified-signer requirement scoped per registry; companions named by rule author; env-variable allowlist for what companions may set (see recommendations) | Medium |
| Endless data | Yes | Byte cap per document and per blob (config is small, e.g. 1 MiB); cap on manifest layers (single manifest, one layer); decompression ratio cap | Low |
| Slow retrieval | Yes (TUF leaves it uncovered) | Connect and total timeouts, bounded retries, refresh failure leaves last-good config in place | Low |
| Unbounded fan-out via extends / sources / successor | Yes (analogue of TUF's cap on roles visited, 5.6.7.1) | Max extends depth (e.g. 4), max distinct documents per resolve (e.g. 16), cycle detection by digest, successor chain depth 1 or 2 | Low |
| Key compromise of a signer | Yes | Scope signers by registry/repository prefix (already designed); key/identity rotation via successor from a doc signed by the old identity; short-lived Sigstore certs | Low (design) |
| Self-vouching document | Yes | Rule already set: a document never vouches for itself; keep it, and add: policy in doc D takes effect only after D verified by a signer named in a parent or host-local | Low |
| Scope widening by delegate | Yes | Attenuation (below) | Low |
| Annotation steering | Yes | Narrow-only rules; companion named by rule; no templates from annotations | Low |
| Remote script DoS / info leak | Yes if Starlark predicates ship in documents | Budgeted evaluation; fixed predicate inputs; reason strings are a closed enum or author text, never interpolated input | Medium |
| Downgrade via flat 0.6.x payload | Yes | Version-0 treatment plus high-water mark; v2 hosts never accept flat payload for a source that served v2 | Low |
| Seed unverified (TOFU) | Yes | See Section 3 | Low to medium |
| Tag mutation between verify and use | Yes (cosign signs by digest; tags move; verification does not freeze a tag) | Resolve tag to digest once, verify that digest, store and use the digest only | Low |

## Findings with citations

1. TUF names exactly these attacks (rollback, freeze, mix-and-match, arbitrary installation, endless data, key compromise) in spec 1.5.2. Monotonic versions: "Clients MUST NOT replace a metadata file with a version number less than the one currently trusted" (4.3). Expiry: "Clients MUST NOT trust an expired file" (4.3), checked against a fixed update-start time (5.1). The spec leaves download caps to the application (5.3.3) and caps the number of roles visited (5.6.7.1). Slow retrieval is not covered by the spec. https://theupdateframework.github.io/specification/latest/
2. TUF delegation: a target must be in a trusted path of all roles in the chain (4.5). So a delegatee cannot exceed the delegator, and terminating delegations stop further matching. This is attenuation. Same source.
3. Notation trust policy: one applicable policy per artifact, matched by `registryScopes` exact-match with a single global `*` fallback; the spec does not define tie-break among overlapping non-global scopes, so it is not a "most specific wins" model. `skip` cannot be used with a global scope. Levels strict/permissive/audit/skip. There is no delegation: policy is host-local. https://github.com/notaryproject/specifications/blob/main/specs/trust-store-trust-policy.md . Implication for OCX: if scopes may nest, define the tie-break explicitly (longest prefix wins), because Notation leaves it undefined.
4. Sigstore policy-controller: all matching ClusterImagePolicy objects must pass (AND), authorities inside a policy are OR, unmatched images are rejected by default (`no-match-policy`). Policies are cluster-admin-owned, no delegation. https://docs.sigstore.dev/policy-controller/overview/ . Implication: combine rules by AND when several apply, so a later, more permissive document cannot override a stricter one.
5. Kyverno verifyImages scopes by `imageReferences` globs with `skipImageReferences` exclusions and defaults `mutateDigest` to true to pin by digest. The page does not specify cross-policy combination. https://release-1-18-0.kyverno.io/docs/policy-types/cluster-policy/verify-images/sigstore/ . Implication: digest pinning on resolve is the common practice against tag mutation.
6. Rollback/tag-mutation: signatures bind a digest, not a tag, and "does not prevent the tag from moving one second later". Notary Project's advisory treats rollback via short-lived certs, revocation and strict expiry. https://github.com/advisories/GHSA-57wx-m636-g3g8 , https://www.sysdig.com/blog/toctou-tag-mutability . Neither OCI nor cosign gives a freshness field, so the version/expiry has to live inside the signed document.
7. CEL: designed for untrusted expressions; terminating, with time and space cost "an essential part of the specification", bound O(P x I) for default-cost functions; macros are the only source of exponential behaviour and implementations may limit macro nesting; `matches`, `in`, `contains` scale with product of inputs. https://github.com/google/cel-spec/blob/master/doc/langdef.md . Kubernetes enforces a runtime cost budget on top (known from Kubernetes docs; not re-fetched here).
8. OPA is not a resource-limited sandbox: its performance docs describe measurement (`opa bench`, `--profile`), not enforced limits; memory scales with data and rules, and `http.send` makes evaluation I/O-bound. https://www.openpolicyagent.org/docs/policy-performance . Implication: embedders of a general policy language must add their own caps and forbid nondeterministic builtins.
9. Starlark spec fetch failed (page truncated). Properties used below (deterministic, hermetic, no I/O in the core language, no recursion and no while loops by default in the Java/Go options used by embedders, freezable values) are from prior knowledge of https://github.com/bazelbuild/starlark/blob/master/spec.md and should be re-verified against the `starlark-rust` options OCX embeds. Resource limits are not in the language: the host must add them. The repo already embeds Starlark for `ocx package test --script` (`crates/ocx_script`), so reuse that host and its caps.
10. in-toto layouts: page fetch returned 404; not cited. From prior knowledge a layout is signed by the project owner, expires, and names functionaries per step; sublayouts delegate narrower. Treat as supporting precedent only, unverified here.

## Section answers

### 1. Which TUF classes fit, minimal mitigations

Rolling tags are the "timestamp role" problem without a timestamp role. The doc itself must carry what TUF's metadata carries: monotonic `version`, `expires`, and (for mix-and-match) digests of what it references. Comparable tools: TUF (version + expiry + length caps), Notation (expiry plus revocation, strict level), Go-style sumdb-like designs use a transparency log. For OCX the cheapest equivalent is local state: highest version seen per source, digests of the last resolved closure. Size and depth caps are the endless-data analogue.

### 2. Delegation and attenuation

Rule across precedent: a delegate never widens (TUF path check across the whole chain; flat systems have no delegation at all, so it is moot). Recommendation: confine declared policy to the names the verified document references. Concretely: a verified document's `[trust.policy]` entries apply only to (a) registries/repositories that the document itself names as extends/rule-set/companion sources, AND (b) that are within a scope its own verifying signer was already granted by the delegator. Policy can tighten (add a required signer, set `signatures = "required"`) but never loosen (cannot add an additional trusted signer for a scope the parent already covers, cannot drop `required`). Combine multiple matching policies by AND (policy-controller precedent). Define longest-prefix-wins for nested scopes explicitly.

### 3. Seed and first signer

Precedent: TUF's trusted root is shipped out of band, and the first trust anchor is always an assumption; SSH and Go sumdb are TOFU with a pinned key or log. When the seed is unverified, an attacker who controls the seed URL or the install-time environment controls extends, rule sets and so companions (CA certs, proxies). Residual risk stays: install-time env compromise, mistyped seed registry. Mitigations: seed accepted as digest-pinned reference (`repo@sha256:...`), host-local config naming the signer makes seed verification mandatory, record the seed digest and signer at first use and show it in `ocx config show`; refuse a seed change of signer without explicit action; a successor pointer must be signed by the identity that signed the current document when the source has a signer.

### 4. Annotation steering

Annotations are free text from the package publisher, so a third party can write any annotation on its own package. Risk: a rule `match annotation X -> attach companion C` is steered by whoever publishes the package. Mitigations: (a) rules select only within packages the rule author's scope already names (registry/repository), so a stranger's package outside the scope is never reached; (b) annotation matching is exact or bounded pattern, no capture groups flowing into the companion; (c) companion reference is literal in the rule, resolved by digest or by a pinned tag in a trusted source; (d) a rule can only add companions whose env effects fall inside an allowlist declared at the registry level; (e) matching annotations influences "does it apply", never "what is installed".

### 5. Remote Starlark

Risks: CPU loop, memory blow-up, huge input, reason strings that echo annotation text or env values (info leak to logs/telemetry, or injection into terminal output). Recommended caps: step budget (instruction count, deterministic, not wall clock alone, CEL cost-budget precedent), memory cap, hard wall-clock backstop, size cap on script and on inputs, no `load()` from remote, no clock/random/env/fs/net builtins, read-only frozen inputs, output type fixed (bool plus optional reason from a bounded set or max N bytes, sanitised for control characters, never logged to telemetry). Determinism: same inputs yield the same result, so results are cacheable by (document digest, package digest, facts hash). Prefer a declarative matcher first and Starlark only where needed; the declarative form can be analysed statically, the script cannot.

### 6. Downgrade

Options: (A) per-source high-water mark `version` in host store, refuse lower, override flag; (B) additionally pin by digest in a lock record; (C) expiry. Flat 0.6.x payload: no version field means version 0. Once a source has served a versioned document, a flat payload is a regression and refused. Attacker re-pointing the tag to an older signed doc: caught by (A) when it is on the same host history; a fresh host has no history, so the successor-and-expiry fields bound the window. A fresh install cannot detect rollback: state this as residual risk.

## Recommendation

1. Document schema: required `version` (monotonic integer), optional `expires`, `extends` and rule-set references by digest when the parent is verified, otherwise by tag with the resolved digest recorded.
2. Host store keeps, per source: last verified version, last resolved digest, signer identity. Refuse regression; explicit override only.
3. Hard caps in code, not config: 1 MiB per document, extends depth 4, 16 documents per resolve, successor depth 1, one layer per manifest, cycle detection by digest, total and connect timeouts.
4. Attenuation: verified document's declared policy applies only to names it references and only inside the scope its signer was granted; tighten-only; AND-combine; longest-prefix tie-break documented and tested.
5. Seed: allow digest-pinned seeds, verify when host-local config names a signer, record first-use digest and signer, require explicit action to change signer. Say plainly in docs-adjacent text that an unverified seed is trust on first use.
6. Rule sets: narrow-only selection; companion literal and named by the rule author; annotation text never flows into a companion name, env value or reason string.
7. Env-effect allowlist: companions that alter CA/proxy/telemetry env variables are only attachable from a source with `signatures = "required"` or a host-local opt-in. This is the highest value control because CA and proxy changes are a full traffic-interception primitive.
8. Starlark: reuse `ocx_script` host if its limits fit; add step and memory budget, no remote `load`, bounded sanitised reason strings. Defer Starlark in documents if a declarative matcher covers the use cases.
9. Resolve tag to digest once per refresh, verify that digest, store only the digest. Never re-resolve between verify and use.
10. Treat `signatures = "optional"` as an explicit, visible state in `config show` output, so an unsigned source is not silent.

## Not verified

in-toto layout details and Starlark spec text (fetch failures); Kubernetes CEL cost-budget figures (prior knowledge). No adoption figures used.

## Sources

| Source | Type | Date | Relevance |
|--------|------|------|-----------|
| https://theupdateframework.github.io/specification/latest/ | Spec | fetched 2026-12-04 | Threat classes, version, expiry, delegation, caps |
| https://github.com/notaryproject/specifications/blob/main/specs/trust-store-trust-policy.md | Spec | fetched 2026-12-04 | registryScopes, levels, no delegation |
| https://docs.sigstore.dev/policy-controller/overview/ | Docs | fetched 2026-12-04 | AND across policies, default deny |
| https://release-1-18-0.kyverno.io/docs/policy-types/cluster-policy/verify-images/sigstore/ | Docs | fetched 2026-12-04 | imageReferences, mutateDigest |
| https://github.com/google/cel-spec/blob/master/doc/langdef.md | Spec | fetched 2026-12-04 | Termination, cost model |
| https://www.openpolicyagent.org/docs/policy-performance | Docs | fetched 2026-12-04 | No enforced limits, embedder duty |
| https://github.com/advisories/GHSA-57wx-m636-g3g8 | Advisory | search 2026-12-04 | Notation rollback, expiry, revocation |
| https://www.sysdig.com/blog/toctou-tag-mutability | Blog | search 2026-12-04 | Tag mutation after verify |
| https://www.chainguard.dev/de-DE/unchained/transparently-immutable-tags-using-sigstores-rekor | Blog | search 2026-12-04 | Tag history in transparency log |
