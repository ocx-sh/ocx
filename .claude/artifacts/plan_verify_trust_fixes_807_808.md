# Plan: Verification and resolution fixes for issues 807 and 808

## Status
- State:   review      <!-- planning → plan-approved → executing → review → done -->
- Tier:    high
- Tier-grammar: 5
- Updated: 2026-12-07
- Next:    /hex-finalize (owner act); M1 lands in ocx-mirror first or in the same series (patch prepared, not landed)
- Finalize: 2026-12-07 — one squashed commit on `hex/plan-verify-trust-fixes-807-808`; the quality ledger is in the pull request body.

## Overview

- Source: the root-cause analysis of [ocx-sh/ocx#807](https://github.com/ocx-sh/ocx/issues/807) and [ocx-sh/ocx#808](https://github.com/ocx-sh/ocx/issues/808), run on 2026-12-06 in the planning session. The owner ruled on the same day: one plan for all nine fixes, and moving exit codes is accepted.
- Scope: small to medium (3–5 days). Reversibility: two-way door for the code; the exit-code moves are interface breaks, announced by the commit subject and recorded in the contract ledger where the compat gate asks.
- Base: `origin/main` at or after `cf55be499`. Branch: `hex/plan-verify-trust-fixes-807-808`.
- Design authority, not re-decided here: [`adr_publisher_trust_distribution.md`](./adr_publisher_trust_distribution.md) rows D-5 and D-13, and [`adr_exit_code_taxonomy.md`](./adr_exit_code_taxonomy.md) lines 54–62 and 106–108.
- Research: none new. The analysis and four discovery passes are the input; their findings are restated below with `file:line`.
- Review: one spec seat and one security seat on 2026-12-06, one fix pass, one re-validation of the fixed blockers and its two corrections applied. Three points are left to the owner (Open questions).

## Objective

`ocx package verify` and `ocx package sbom` judge a signer set the way `ocx package install` does. The publishers committed in the local index count wherever no index source is built, on verify and on install. Five failures report the code and message that name the real cause.

| # | Today | After |
|---|---|---|
| 807.1 | Mixed key and keyless signer set, Sigstore unreachable: verify and sbom exit 78 (81 offline). Install exits 0. | Verify and sbom drop the keyless candidates, check the key candidates, and warn once on stderr. |
| 807.2 | `--offline`: committed `publishers` read as undeclared. Verify exits 64. Install links locally present content of a declared package with no signature check. | Committed `publishers` count offline. Content without a verified marker goes through verification before it is used. |
| 807.3 | Docs write root options after the subcommand; clap rejects them with exit 64. | Docs use the position that parses. A lint keeps it so. |
| 807.4 | A Sigstore trust-root fetch that cannot connect exits 78 `trust_root_load` on verify and 65 `index_signature_invalid` in the catalog check. | Both exit 75 `trust_root_fetch_failed`, and the message names the fetch. |
| 808.1 | Keys-only `index_publishers` against a keyless-signed catalog exits 65. | Exit 77 `index_publisher_mismatch`, with text that claims nothing about the signature. |
| 808.2 | A claims mismatch, or any failure on an entry with no identity rule, reads "certificate OIDC issuer mismatch". | `issuer_mismatch` only when an issuer comparison failed. |
| 808.3 | Verify and sign with a libc the package does not offer: exit 79, no list. | Exit 65 `feature_mismatch` with the offered platforms, as install. A truly absent platform stays 79 and gains the list. |
| 808.4 | The wheel error lists filter-excluded tags as "available" and never names the filter. | The message names the wheel filter when one is in effect. |
| 808.5 | A bare relative `--project ocx.toml` or `OCX_PROJECT=ocx.toml` makes a nested `ocx` print `invalid inherited_scopes.root`. | The explicit project path is absolute from the moment it is resolved. |

## Scope

### In scope
- The nine fixes above, their unit and acceptance tests, the generated goldens and reference pages they move, and the ledger rows the compat gate asks for.
- Two sibling sites of 807.2 found in review: `RefusedSource` answers `Derived` online, and `claimed_shim_names` builds a local index with no namespace set.
- `ocx-mirror`, which links `ocx_sign`, `ocx_index` and `ocx_python`.

### Out of scope
- Making root options `global = true` (Open question 1).
- A `--format json` field or a distinct exit code for a verification that skipped keyless candidates (Open question 3).
- Reclassifying a TUF metadata failure (bad signature, rollback, expiry) or a URL-guard refusal. Both keep exit 78: a retry fixes neither, and 75 would hide tampering behind a retry loop.
- Telling a permanent Sigstore outage (69) from a transient one (75). A refused or timed-out connect is 75 by the taxonomy ADR.
- A mixed key and keyless `index_publishers` list with no trust root for the keyless half (`crates/ocx_sign/src/detached.rs:288`). It stays `Invalid`.
- Narrowing install's fallback trigger. Install strips keyless backends on any trust-root error today (`auto_verify.rs:512-530`); that is unchanged. *Deviation, fix pass 1:* install now strips only when the trust root is unreachable, the same trigger as verify and sbom; a misconfigured root fails closed (78) where it passed before. Keeping or reverting that is an owner call at finalize.
- Root options written after a subcommand in test docstrings and comments under `test/`.
- The doubled error text seen during analysis (`ocx.lock not found at …: ocx.lock not found at …`).

## Technical Approach

### Key decisions

| ID | Decision | Rationale |
|---|---|---|
| K-1 | A Sigstore trust-root fetch that fails **in transport** (connect refused, connection reset, DNS, timeout) exits **75** `TempFail`, new slug `trust_root_fetch_failed`. Every other TUF failure and the URL-guard refusal keep 78. This replaces the 69 named at the planning gate. | Taxonomy ADR lines 106–108: a refused or timed-out connect is transient, so 75. Precedent: `TransparencyLogUnavailable` is 75 (`crates/ocx_sign/src/verify/error.rs:216-225`). Transport is recognised from the error's source chain (`reqwest::Error::is_connect` / `is_timeout`, `std::io::Error`), so no new dependency is needed. |
| K-2 | The catalog check carries a trust-root failure as its own verdict, classified from its source, and not refetchable. | One cause, one code on both paths. A second catalog read cannot produce a trust root; it only spends another 60 s deadline (`trust_root.rs:35`). |
| K-3 | A certificate bundle against a list with no keyless entry is `PublisherMismatch` (77), decided from the bundle shape before any root is chosen. Its text is reworded to claim nothing about genuineness. | The same function already answers 77 for the mirror case with no root (`detached.rs:286`). Every `index_signature` mode treats the two verdicts alike (`catalog_verifier.rs:372-388`), so no lenient branch opens. |
| K-4 | Verify and sbom reuse install's strip rule, moved unchanged: remove keyless backends; refuse when any policy would be left with no backend. The CLI applies it only when the trust root is **unavailable**, never when it is misconfigured. One implementation in `ocx_package_manager`. | ADR D-13: root unavailability "fails that candidate only and the round continues". Moving the rule without changing it keeps install's behaviour byte-for-byte. *Deviation:* install's trigger was narrowed to an unreachable root (see Out of scope). Blocking Sigstore admits no signature that online would refuse: a listed key signature passes in every mode. |
| K-5 | Where no source serves a registry, its source kind comes from configuration: `ChainedIndex::kind_for_registry` falls back to the local index's config-derived answer instead of `Derived`. `RefusedSource` answers `Published`. | The answer already exists (`local_index.rs:720-726`, "reads no source, so it holds offline") and `source_kind_for` uses it (`chained_index.rs:1133-1139`). It fixes verify and closes the install hole in one place. |
| K-6 | Verify and sign report a libc mismatch as **65** `feature_mismatch`, the slug install uses. One decision function in `ocx_oci` serves install, verify and sign. | Same cause, same next action. One slug, one code holds (`exit.rs` `one_slug_carries_one_exit_code`), and `target_not_found` is already shared across two families. |
| K-7 | No new slug for a claims mismatch. It reports `identity_mismatch`. | Every caller treats the two kinds alike (`document_trust.rs:493`, `signer_rounds.rs:249`, `detached.rs:326`); the change is diagnostic only. |
| K-8 | The explicit project path is made absolute where it is resolved (`crates/ocx_config/src/loader.rs:1546`) by joining it onto the working directory. No `.` or `..` is collapsed and no symlink is resolved. | One fix covers every `config_path.parent()` consumer. Collapsing `..` lexically would pick a different `ocx.toml` than the kernel does behind a symlinked directory. |
| K-9 | Root options stay root-only. Docs are corrected and a lint holds the position. | `reference/command-line/index.md:6` states the rule, and `context_options.rs:43` depends on it (`-g` means `--global` before the subcommand, `--group` after). |
| K-10 | The pull request is squashed to one commit whose subject carries `!` and whose body lists each moved code. | Owner preference recorded in `.agents/memory/hex.md` (2026-10-04). |

### Options considered

| Fix | Chosen | Rejected | Why |
|---|---|---|---|
| 807.2 | Config-derived kind in `kind_for_registry` (K-5) | Gate only the two publisher reads on the namespace set | Leaves root reads on the uncatalogued path and gives one registry two kinds. |
| 807.2 | as above | Inert offline sources that answer only `serves_registry` | A source in the chain changes `candidate_sources` and jurisdiction offline. |
| 807.1 | Shared strip rule (K-4) | Copy the fallback into `trust_for_rounds` | Two copies is how the drift arose. |
| 807.4 | Transport failures only to 75 (K-1) | Every `tuf_fetch_failed` to 75 | Tampered TUF metadata and a refused URL would become "retry is safe". |
| 808.3 | 65 with list (K-6) | Keep 79, add the list only | Leaves install and verify disagreeing on the same cause. |

### Error taxonomy

| Situation | Code | Slug | Remediation the message gives |
|---|---|---|---|
| Sigstore trust-root fetch fails in transport or times out (verify, sbom, install, catalog check) | 75 | `trust_root_fetch_failed` (new) | Retry; or pin a root with `--sigstore-trusted-root`. |
| TUF metadata rejected; URL guard refuses the TUF address; other load reasons | 78 / 74 | `trust_root_load` / `trust_root_unreadable` | unchanged |
| Catalog check cannot load a trust root, cause not classified | 1 | `index_trust_root_unavailable` (new, the chain fallback) | Names the source error. |
| Keyless-signed catalog, keys-only list | 77 | `index_publisher_mismatch` | Reworded: the catalog carries a keyless signature and `index_publishers` lists only keys. |
| Certificate matches no entry; no issuer comparison failed | 77 | `identity_mismatch` | unchanged text |
| Requested os and arch exist, features differ (verify, sign) | 65 | `feature_mismatch` | Lists the offered platforms; names `--platform`. |
| Requested platform absent | 79 | `target_not_found` | Now lists the offered platforms. |
| No source serves the registry, declared package, content without verified marker | the verification's own code | unchanged slugs | unchanged text |

### Edge cases
- Mixed set, key candidates fail too: the verification error stands and the warning has been printed. Never exit 0.
- Mixed set, the package carries only a keyless signature: same exit code as the same command against a key-only list.
- Keyless-only round, or a second round whose only policy is keyless-only, with the root unavailable: no fallback, the trust-root error stands.
- Several Sigstore instances: the strip applies to a clone of the rounds for the failing pass only. Later passes see the original rounds. One warning in total.
- `--sigstore-trusted-root` unreadable (74), a refused endpoint URL, or a root that fails to parse (78): no fallback on the CLI.
- No source serves the registry and it is not an index namespace: still `Derived`, publishers `Undeclared`, as today.
- No source serves a published namespace: every `kind_for` consumer takes the published path — root reads with format and catalog cross-check (`local_index.rs:528-545`), tag and repository listing from `c/index.json` (`chained_index.rs:709,741,752`), `physical_reference` (`:301,320`), `:814`.
- Malformed detached bundle: still `Invalid` (65). K-3 applies only to a bundle that parses.
- Entry with no identity rule and a wrong issuer: still `issuer_mismatch`.
- `PlatformNotFound` with an empty index: the list is empty and the message omits it.
- `--project ./ocx.toml`, `--project sub/../ocx.toml`, `--project link/../ocx.toml` and a relative directory: all absolute after K-8, components kept as written.

### Constitution check

Checked against `.claude/rules/arch-principles.md`: no crate edge is added (`scripts/crate_map.toml:60-61,94-114` already allow every use here; `ocx_index` gains no `ocx_sign` edge because C-002 carries a `dyn Error` in its own carrier type), no CLI type enters a library crate, and no hand-rolled parser appears. No deviation.

## Component Contracts

- **C-001** `ocx_sign::verify::error::TrustRootLoadReason::TufFetchFailed { detail: String }` replaces the never-constructed `{ status: u16 }`. `trust_root_load_row` sends `TufFetchFailed` and `TufFetchTimeout` to a new row: `TempFail`, slug `trust_root_fetch_failed`, summary "the Sigstore trust root could not be fetched". Display: `Sigstore trust-root fetch failed: {detail}`, and for the timeout a text that names the Sigstore trust root. `trust_root.rs` constructs `TufFetchFailed` only when the fetch error's source chain holds a `reqwest::Error` with `is_connect()` or `is_timeout()`, or a `std::io::Error`. Any other TUF error and a `resolve_sigstore_url` failure stay `AssetReadFailed` (78). `TrustRootUnreadable` keeps 74.
- **C-002** `ocx_index::CatalogVerdict::TrustRootUnavailable(SourceError)`, where `SourceError` is a new carrier in `crates/ocx_index/src/error.rs` beside `ArcError`: it holds an `Arc<dyn std::error::Error + Send + Sync>` and its `source()` returns the held error itself (a bare `Arc` would hand the walker the inner error's source and skip the error). It is carried through `TrustFailure` to `IndexTrustError::TrustRootUnavailable { #[source] source: SourceError }` with `#[exit(chain, fallback(Failure, slug = "index_trust_root_unavailable", summary = "The index catalog signature could not be checked: no trust root"))]`. Classified end to end, it takes the code and slug of its source: a `VerifyErrorKind::TrustRootLoad(TufFetchFailed)` source gives 75 `trust_root_fetch_failed`. The exit-code walker gains a rung for a bare `ocx_sign::verify::VerifyErrorKind` in the `families!` list of `crates/ocx_cli/src/exit.rs` (today it lists `VerifyError` only), declared `: rung_only`. *Deviation, decided during execution:* a plain rung repeats `VerifyError`'s rows (it delegates to `kind`), which `one_slug_carries_one_exit_code` refuses, and the producer has no `PackageRef` to build a full `VerifyError`; so `families!` in `crates/ocx_exit/src/families.rs` gains a `rung_only` role, the mirror of `rows_only`: a ladder rung whose rows the registry does not repeat. Display: `index catalog signature could not be checked`. *Deviation:* the C-002 text interpolated `{source}` beside `#[source]`, which `quality-rust-errors.md` forbids (the `{err:#}` chain prints the cause twice); the cause reaches the user through the chain. Each `index_signature` mode treats it as it treats `Invalid`, with two differences: it is not refetchable, and under `warn` it writes no high-water mark. `ocx_package_manager/src/index_trust.rs:181-184` produces it instead of `Invalid(error.to_string())`. *Deviation:* `SourceError::source()` returns the held error's own source, and the exit walker reaches the held error through `source_cause`; a plain `source()` walk that starts at the carrier skips the held error.
- **C-003** `ocx_sign::detached::verify_against_roots`: when the bundle's verification material is a certificate and the policy holds no `PolicyBackend::Keyless`, return `PublisherMismatch` before roots are chosen. A bundle that does not parse stays `Invalid`. Every key-bundle path is unchanged. The doc comments at `detached.rs:178` and `catalog_verifier.rs:35`, and the Display and summary of `IndexTrustError::PublisherMismatch` (`trust_error.rs:29-30`), no longer say the signature is genuine; they say the catalog's signer is not on `index_publishers`.
- **C-004** `ocx_sign::verify::identity::matching_policies`: with no entry fully matched, return `IssuerMismatch` iff at least one keyless entry on the instance had identity ok, claims ok and `issuer != entry.issuer`; otherwise `IdentityMismatch`. The doc comment at `identity.rs:86` states this rule.
- **C-005** `ocx_oci::platform::feature_mismatch<T>(requested: &Platform, candidates: &[(T, Platform)]) -> Option<(Vec<String>, Vec<Platform>)>`: `Some((host_features, available))` iff `requested` is specific with non-empty `os_features` and at least one candidate is specific with the same os and arch; `available` holds those candidates, sorted by `Display` and deduplicated. `ocx_index/src/lib.rs:703-720` and `resolve_sign_target` both call it; install's observable behaviour does not change. `ocx_oci::ResolveTargetError` becomes `PlatformNotFound { platform: String, available: Vec<Platform> }` (every candidate platform, same order rule) plus `FeatureMismatch { host_features: Vec<String>, available: Vec<Platform> }`.
- **C-006** `VerifyErrorKind::FeatureMismatch` and `SignErrorKind::FeatureMismatch { host_features: Vec<String>, available: Vec<Platform> }`: `DataError`, slug `feature_mismatch`, Display byte-equal to `PackageErrorKind::FeatureMismatch` (`crates/ocx_package_manager/src/error.rs:539-548`) for the same values. `TargetNotFound { platform: String, available: Vec<Platform> }` in both kinds: Display `no manifest for platform {platform}`, followed by `; available platforms: {a, b}` when `available` is non-empty; code and slug unchanged. Both `map_resolve_target_error` functions map the new shapes one to one; `AmbiguousPlatform` keeps its mapping.
- **C-007** `ocx_package_manager::tasks::signer_rounds::keep_key_backends`, moved from `auto_verify.rs:727` with its semantics unchanged and reachable for a `&mut [Round]`: it removes every keyless backend; it returns `false` and changes nothing when any policy would be left with no backend; it never removes a policy or a round. It is the only implementation. `trust_for_rounds` (`crates/ocx_cli/src/command/package_sign_common.rs:582`) returns a third value, `keyless_skipped: bool`. When trust-root resolution fails with `TrustRootLoad(TufFetchFailed | TufFetchTimeout)`, `TrustRootUnavailable` or `OfflineNoPinnedRekorKey`, it applies `keep_key_backends` to a clone of the rounds for this pass: on `true` it returns the stripped rounds for the pass, the local-or-empty root, `Transparency::VerifyIfRootAvailable` and `keyless_skipped = true`; on `false`, and on every other error, it returns the error. `package_verify.rs` and `package_sbom.rs` print exactly one stderr line per command when any pass skipped: `warning: the Sigstore trust root is unavailable ({error}); keyless signers were not checked`. Nothing is added to stdout or to the report.
- **C-008** `ChainedIndex::kind_for_registry` (`crates/ocx_index/src/chained_index.rs:207-213`): when no source serves the registry, return the local index's config-derived kind (`LocalIndex::source_kind_for_import`, renamed `configured_source_kind`; other callers `chained_index.rs:1138` and the tests at `local_index.rs:5108,5110`). `RefusedSource::source_kind` returns `Published` (`refused_source.rs`; today the trait default `Derived`, `index_impl.rs:203-205`). `declared_publishers` and `committed_publishers` keep their `kind != Published` gate. `claimed_shim_names` (`crates/ocx_package_manager/src/tasks/materialize_lazy.rs:36-39`) uses a local index that carries the namespace set.
- **C-009** `ocx_python::SelectError::NoCompatibleWheel` gains `wheel_priority: Vec<String>`. Display with an empty filter is byte-identical to today. With a non-empty filter it appends `; wheel filter {wheel_priority:?} is in effect and excludes every wheel that matches none of its prefixes`. `available_tags` keeps its content.
- **C-010** `ocx_config::loader::resolve_explicit_project_path` returns an absolute path for the file form and the directory form: the given path joined onto `ocx_env::current_dir` through the crate's existing `exec_state::policy::absolutize` (`policy.rs:38-52`). No component is collapsed and no symlink is resolved.
- **C-011** `test/lint/test_root_option_position.py`: reads the root option names and each command's own flags from `crates/ocx_schema/tests/golden/cli.json`; sweeps fenced blocks and inline code under `website/src/content/docs/` (generated `reference/command-line/**` excluded) and doc comments under `crates/ocx_cli/src/`; fails with `path:line: text` for an `ocx <command…> … <root option>` where the command does not declare that option. It asserts it parsed at least 1000 invocations (about 2300 exist today); the step sets the literal to 80 % of the measured count.

## User-Experience Scenarios

- **S-001** Root lists `publishers = [keyless, key]`; the package is signed with that key; Sigstore is unreachable (`SIGSTORE_UNREACHABLE`, no seeded root). `ocx package verify <pkg>` → exit 0, stderr holds the C-007 warning exactly once, stdout is the usual report and nothing else. Error cases: signed by an unlisted key → exit 77, one warning; the package carries only a keyless signature → non-zero, one warning, and the same exit code as the same command with `publishers = [key]`; an operator `[[trust.policy]]` that is keyless-only is also in force → exit 75, no fallback.
- **S-002** Same as S-001 under `OCX_OFFLINE=1` → exit 0 with the warning.
- **S-003** Same setup as S-001 with a key-signed SBOM attestation. `ocx package sbom <pkg>` → exit 0 with the warning. Error case: the keyless-only operator policy of S-001 → exit 75.
- **S-004** Root lists only a keyless publisher; Sigstore unreachable; no local root. `ocx --format json package verify <pkg>` → exit 75, `error.detail == "trust_root_fetch_failed"`, message names the Sigstore trust-root fetch.
- **S-005** Unit level. `index_signature = enforce`, a keyless `index_publishers` entry, and `trust_roots()` failing with `TrustRootLoad(TufFetchFailed)`: the check returns `TrustRootUnavailable`, and `classify_error` on the resulting error gives 75 and `trust_root_fetch_failed`. Under `warn`: a warning, no high-water mark, no second read.
- **S-006** Unit level. `index_publishers` holds only keys; the catalog bundle carries a certificate; no roots. Judgement is `PublisherMismatch`. Under `warn` it surfaces as `Invalid` does today and writes no high-water mark.
- **S-007** A certificate checked against one claims-only entry whose claims fail and whose issuer matches → `identity_mismatch`. Same entry with a wrong issuer → `issuer_mismatch`. An entry whose identity matches and whose claims fail → `identity_mismatch`.
- **S-008** A package offers `linux/amd64` with glibc only. `ocx --format json package verify -p linux/amd64+libc.musl <pkg>` → exit 65, `feature_mismatch`, the message lists the offered platform. `-p windows/arm64` → exit 79, `target_not_found`, the message lists the offered platforms. The sign side is unit level: `sign/pipeline.rs::map_resolve_target_error` maps both shapes with their lists.
- **S-009** A root with a key publisher is committed in the local index. `OCX_OFFLINE=1 ocx package verify <pkg>` with no identity flag and no policy → exit 0. `ocx --offline package verify <pkg>` → the same. `OCX_OFFLINE=1 ocx index list <pkg>` and `OCX_OFFLINE=1 ocx index catalog` print what the same commands print without the variable. Error case: a registry that is not an index namespace → exit 64 as today.
- **S-010** A declared package is installed with `--no-verify`; its only signature is by an unlisted key. `OCX_OFFLINE=1 ocx exec … -- <tool>` → exit 77, the tool does not run. Companions: the same package signed by the listed key → the offline exec verifies, runs and leaves a verified marker; content installed with verification still runs offline (`test_publisher_trust.py::test_s010` stays green).
- **S-011** A lock translated with wheel filter `["any"]` for a package shipping only `manylinux` wheels → the error text names the filter `["any"]`.
- **S-012** In a project directory: `OCX_PROJECT=ocx.toml ocx exec -- ocx exec -- true` → exit 0, empty stderr. The same for `--project ocx.toml`, `--project ./ocx.toml` and `--project sub/../ocx.toml`. Error case: with no `ocx.lock`, the message shows an absolute path.
- **S-013** Every `ocx` command line in the hand-written docs parses. A planted `ocx env --format json` in a docs page turns C-011 red.
- **S-014** A declared package installed with `--no-verify` and never verified: `ocx env --no-pull` treats it as not installed, online. The same package once verified composes as before.

## Contract wave

Committed once on the feature branch before any pipeline starts. It is types, classification rows, mappers, contract tests and the goldens they move. No behaviour changes: no producer emits a new variant yet.

| File | Change | Covers |
|---|---|---|
| `crates/ocx_sign/src/verify/error.rs` | `TufFetchFailed { detail }`; new row and picker arms; `FeatureMismatch`; `TargetNotFound.available`; doc comments that restate codes | C-001, C-006 |
| `crates/ocx_sign/src/sign/error.rs` | `FeatureMismatch`; `TargetNotFound.available` | C-006 |
| `crates/ocx_oci/src/resolve_target.rs` | Enum shapes of C-005 only. The producer passes `available: Vec::new()` and never returns `FeatureMismatch`. Test constructions at `:188` and `:248` updated. | C-005 |
| `crates/ocx_sign/src/verify/pipeline.rs`, `crates/ocx_sign/src/sign/pipeline.rs` | `map_resolve_target_error` maps the new shapes. A unit test per function for `FeatureMismatch` and for `PlatformNotFound` with a list. Test matches at `verify/pipeline.rs:9057`, `sign/pipeline.rs:713,718` updated. | C-006, S-008 |
| `crates/ocx_index/src/catalog_verifier.rs`, `crates/ocx_index/src/trust_error.rs`, `crates/ocx_index/src/error.rs` | `SourceError`; `CatalogVerdict::TrustRootUnavailable`, the `TrustFailure` and `IndexTrustError` counterparts, the mapping, not refetchable, mode handling. Unit tests: under `warn` the new verdict and `PublisherMismatch` each warn and write no high-water mark; the new verdict triggers no second read. Reworded `PublisherMismatch` doc, Display and summary. | C-002, C-003, S-005, S-006 |
| `crates/ocx_sign/src/detached.rs` | Doc comment at `:178` only | C-003 |
| `crates/ocx_cli/src/exit/ocx_sign.rs` | Contract tests: `TufFetchFailed` and `TufFetchTimeout` → `TempFail` / `trust_root_fetch_failed`; `AssetReadFailed` stays `ConfigError`; `FeatureMismatch` → `DataError` / `feature_mismatch` in both kinds. Rewrite the tests at `:713-745` and `:760-782`; correct the comment citing "ADR §C-S1-2". | C-001, C-006 |
| `crates/ocx_cli/src/exit.rs`, `crates/ocx_exit/src/families.rs` | A `families!` rung for the bare `VerifyErrorKind`, declared `: rung_only` (new role, with its own unit test in `families.rs`) | C-002 |
| `crates/ocx_cli/src/exit/ocx_index.rs` | Contract test: an `IndexTrustError::TrustRootUnavailable` built from a real `VerifyErrorKind::TrustRootLoad(TufFetchFailed)` classifies as 75 `trust_root_fetch_failed`; built from an opaque error it takes the fallback | C-002 |
| `test/BUILD.bazel` | Edit the existing `module_data` row at `:275` to `"tests/test_offline_verify.py": ["tests/test_publisher_trust.py", "tests/test_attest.py"] + _PROJECT_TOOLCHAIN` (shape as `:312`). Do not add a second row: a duplicate key is rejected. | P6 |
| `crates/ocx_schema/tests/golden/errors.json`, `crates/ocx_cli/src/exit/detail_rows.txt`, `crates/ocx_sdkgen/tests/golden/rust/{types.rs,exit.rs}`, `website/src/content/docs/reference/exit-codes.md`, `crates/ocx_schema/contract/ledger.toml`, `crates/ocx_sign/CLAUDE.md` | Regenerated or corrected in the wave, because the snapshot tests go red the moment a slug is added | hub |

Each contract test is shown red before the row or variant it pins exists, then green. The mirror's exhaustive match is on `CatalogJudgement` (`ocx-mirror` `registry_sync/index_check.rs:349-383`), whose variants this plan does not change.

## Parallelization

| Pipeline | Repo | Scope | Expected Files | Wave | Depends on | Marks | Status |
|---|---|---|---|---|---|---|---|
| CW | . | C-001, C-002, C-003 (text), C-005, C-006 (shapes); S-005, S-006 (mode handling), S-008 (sign side); goldens | see Contract wave | 0 | — | | merged |
| P1 | . | C-001, C-002 (producers); S-005 | `crates/ocx_sign/src/verify/trust_root.rs`, `crates/ocx_package_manager/src/index_trust.rs` | 1 | CW | | merged; C-001 unreachable while the embedded TUF root is expired (tough load_root breaks on any N+1 fetch error) |
| P2 | . | C-003 (logic); S-006 | `crates/ocx_sign/src/detached.rs` | 1 | CW | | merged |
| P3 | . | C-004; S-007 | `crates/ocx_sign/src/verify/identity.rs` | 1 | CW | | merged |
| P4 | . | C-005 (function, producer); S-008 | `crates/ocx_oci/src/platform.rs`, `crates/ocx_oci/src/resolve_target.rs` (below the enum), `crates/ocx_index/src/lib.rs`, `test/tests/test_verify.py`, `test/tests/test_install_libc.py` | 1 | CW | | merged |
| P5 | . | C-007; S-001, S-002, S-003, S-004 | `crates/ocx_package_manager/src/tasks/signer_rounds.rs`, `crates/ocx_package_manager/src/tasks/auto_verify.rs`, `crates/ocx_cli/src/command/package_sign_common.rs`, `crates/ocx_cli/src/command/package_verify.rs`, `crates/ocx_cli/src/command/package_sbom.rs`, `test/tests/test_publisher_trust.py` | 2 | P1 | hard | merged; *deviation:* trust_for_rounds returns a PassTrust struct (root, transparency, skipped rounds and reason) instead of a bare bool |
| P6 | . | C-008; S-009, S-010, S-014 | `crates/ocx_index/src/chained_index.rs`, `crates/ocx_index/src/local_index.rs`, `crates/ocx_index/src/refused_source.rs`, `crates/ocx_package_manager/src/tasks/materialize_lazy.rs`, `test/tests/test_offline_verify.py`, `website/src/content/docs/guides/verify-installs.mdx` | 1 | CW | review | merged; step 5 deferred (needs ocx_package_manager/src/lib.rs and the CLI context) |
| P7 | . | C-009; S-011 | `crates/ocx_python/src/select.rs` | 1 | CW | | merged |
| P8 | . | C-010; S-012 | `crates/ocx_config/src/loader.rs`, `crates/ocx_config/src/exec_state/policy.rs`, `test/tests/test_exec_layering.py`, `test/tests/test_project_config.py`, `test/tests/test_clean_project_backlinks.py` | 1 | CW | | merged |
| P9 | . | C-011; S-013 | `website/src/content/docs/{guides/self-hosted-sigstore.mdx,explanation/local-index.mdx,explanation/public-index.mdx,explanation/signing.mdx,reference/vendor-manifest.md,guides/move-to-config-v2.mdx,integration/editors.mdx}`, `crates/ocx_cli/src/api/data/{about.rs,sbom.rs,warmed_paths.rs}`, `crates/ocx_cli/src/command/{which.rs,package.rs,index_catalog.rs}`, `crates/ocx_schema/tests/golden/reports.json`, `test/lint/test_root_option_position.py`; *deviation:* also `website/src/content/docs/troubleshooting/shell.mdx`, `crates/ocx_cli/src/command/self_group/activate.rs` (two offenders the lint found beyond the list) and `crates/ocx_cli/src/command/index.rs` (the `--remote` help text lives there); `website/src/public/schemas/reports/v1.json` is gitignored build output | 1 | CW | | merged |
| P1b | . | C-001 (producer, real path); S-004 | `crates/ocx_sign/src/verify/trust_root.rs`, `crates/ocx_sign/Cargo.toml`, `crates/ocx_sign/BUILD.bazel`, `Cargo.lock` | 1 | P1 | *deviation:* added at execution — tough `load_root` ends the root chain on any fetch error, so an unreachable repository surfaces as an expired embedded root | merged |
| M1 | ocx-mirror | lockstep upgrade for C-001, C-002, C-003 (text), C-005, C-006, C-009 | `external/ocx` (pin), `crates/ocx_mirror_pipeline/src/registry_sync/index_check.rs` (wording), plus whatever `task satellite:verify` names; candidates `src/command/package/pipeline/plan/tests/pylock.rs`, `test/tests/test_mirror_pylock.py`, `crates/ocx_mirror_pipeline/src/registry_sync/resign/tests.rs` | 3 | P1–P9 | | prepared — not landed (no grant for ocx-mirror); one-file wording patch (`index_check.rs`) built and closure-checked by `task satellite:verify` against this branch in a scratch clone; the `external/ocx` pin move to the final feature head is left to the landing |
| I1 | . | hub files, gates, all IDs end to end | `crates/ocx_schema/tests/golden/{cli.json,cli-schema.json}`, `website/src/content/docs/reference/**` (generated), `test/SUITE_FLOOR`, `test/LINT_FLOOR` | 4 | P1–P9, M1 | | done; `task verify:scoped --force` (escalated arm), `task ci:lint`, `lock:check`, `baseline:check`, `secrets`, `workflows:lint`, `website:reference:check`, the touched acceptance modules scoped did not select, and `satellite:verify` all exit 0; `SUITE_FLOOR` 5327 → 5347; full `task verify` left to CI |

```mermaid
graph TD
  subgraph W0[Wave 0]
    CW[CW shapes, contract tests, goldens]
  end
  subgraph W1[Wave 1]
    P1[P1 trust-root fetch]
    P2[P2 detached catalog]
    P3[P3 identity]
    P4[P4 platform target]
    P6[P6 configured kind]
    P7[P7 wheel message]
    P8[P8 project path]
    P9[P9 docs and lint]
  end
  subgraph W2[Wave 2]
    P5[P5 key fallback]
  end
  subgraph W3[Wave 3]
    M1[M1 ocx-mirror]
  end
  subgraph W4[Wave 4]
    I1[I1 hub files and gates]
  end
  CW --> P1 & P2 & P3 & P4 & P6 & P7 & P8 & P9
  P1 --> P5
  P2 & P3 & P4 & P5 & P6 & P7 & P8 & P9 --> M1
  M1 --> I1
```

- Critical path: CW → P1 → P5 → M1 → I1.
- Shippable after wave: 2 — every ocx fix. Wave 3 keeps `ocx-mirror` building against the new shapes; the two land together.
- P5 waits for P1: S-004 and the fallback's trigger both need `TufFetchFailed` produced.
- P6 imports test helpers from `test_publisher_trust.py`, which P5 edits by adding tests only; the helpers P6 names are not changed by P5.
- P2, P3, P7, P8 and P9 use no contract-wave shape. They wait for CW only so that every pipeline starts from one base.
- Hub files belong to no pipeline. The error goldens are regenerated in CW because the snapshot tests demand it. P9 regenerates the two report-schema files its own doc-comment edits move. I1 regenerates the CLI goldens and reference pages and sets both floors.

## Pipeline steps

Each step is a brief for a fresh agent. Read this plan's contracts and the subsystem rule for the crate first (`.claude/rules/subsystem-oci.md`, `subsystem-cli.md`, `subsystem-tests.md`). Run the narrowest test the step touches; no `task verify`. Every regression test is shown red on the pre-change code before the fix; a test that is green before the fix stops the pipeline.

### CW — shapes, contract tests, goldens

1. **Sign and OCI shapes.** Apply the Contract wave rows for `ocx_sign` and `ocx_oci`. Contract tests in `crates/ocx_cli/src/exit/ocx_sign.rs` and the two mapper unit tests first, red, then the rows and variants. Check: `cargo test -p ocx_sign`, `cargo test -p ocx_oci`, `cargo test -p ocx exit::`.
2. **Index verdict.** Apply the rows for `ocx_index` and the `families!` rung, with the carrier and derive form C-002 names (grammar: `crates/ocx_exit_derive/src/spec.rs:245-250`; walker: `crates/ocx_cli/src/exit.rs:~140-170`). Contract test in `exit/ocx_index.rs` and the mode tests in `catalog_verifier.rs` first. If the registry rejects a rung for the bare kind because its rows repeat `VerifyError`'s, stop and report. Check: `cargo test -p ocx_index`, `cargo test -p ocx exit::`.
3. **Goldens.** `cargo run -p ocx_schema -- errors > crates/ocx_schema/tests/golden/errors.json`; hand-edit `crates/ocx_cli/src/exit/detail_rows.txt` to match `rendered_detail_rows()`; `task website:reference:generate`; regenerate the two sdkgen goldens the way `crates/ocx_sdkgen/tests` name it; correct `crates/ocx_sign/CLAUDE.md:43`. Run the compat gate; add the `ledger.toml` rows and the `errors` schema-version bump it asks for, and none it does not. Edit the `test/BUILD.bazel` row at `:275`. Read every diff: only `trust_root_fetch_failed`, `index_trust_root_unavailable`, the two `feature_mismatch` family rows and the reworded `index_publisher_mismatch` summary may appear.

### P1 — trust-root fetch

1. **Producer.** In `trust_root.rs:49-53,97-109`: classify the fetch error by its source chain per C-001. Unit tests, red first: a connect failure through the injected client gives `TufFetchFailed` (rewrite the test at `:525`); an error with no transport cause in its chain stays `AssetReadFailed`; a `resolve_sigstore_url` failure stays `AssetReadFailed`. Check: `cargo test -p ocx_sign trust_root`.
2. **Catalog.** `index_trust.rs:181-184` returns `CatalogVerdict::TrustRootUnavailable`. Unit test for S-005 beside it, asserting the full `classify_error` result. Rewrite the comment at `:158`.

### P2 — detached catalog

1. Unit test in `detached.rs` tests, red: a bundle built from `golden_sign` output with its `verificationMaterial` swapped to the certificate of `test/tests/fixtures/golden/keyless_bundle.json`, judged against a keys-only policy with no roots, yields `PublisherMismatch`. Then implement C-003 with `parse_bundle` (`crates/ocx_sign/src/sign/bundle.rs:273`) and the `Content::{Certificate, PublicKey}` test used at `candidates.rs:252-257`. Keep every test at `:777-887` green. Check: `cargo test -p ocx_sign detached`.

### P3 — identity

1. Three unit tests for S-007, red, using `golden_leaf_der` (`identity.rs:262`) and the claim-carrying certificate builder near `:523`. Then implement C-004 and correct the doc at `:86`. Check: `cargo test -p ocx_sign identity`.

### P4 — platform target

1. **Decision function.** Move `host_os_features` and `candidates_sharing_host_os_arch` (`ocx_index/src/lib.rs:759-803`) into `ocx_oci/src/platform.rs` as `feature_mismatch` (C-005). `ocx_index/src/lib.rs:703-720` calls it; its tests stay green unchanged. Check: `cargo test -p ocx_oci platform`, `cargo test -p ocx_index`.
2. **Producer.** `resolve_sign_target` (`resolve_target.rs:51-61`) fills `available` and returns `FeatureMismatch` per C-005. Unit rows beside `:232-256`: same os and arch with another libc; absent platform with a non-empty list; empty index. Do not edit the enum. Check: `cargo test -p ocx_oci resolve_target`.
3. **Acceptance.** S-008 with the libc-variant fixture of `test/tests/test_install_libc.py` (read its helper near `:299` first). Extend `test_verify.py:222-249` to assert the list in the message.

### P5 — key fallback

1. **Shared rule.** Move `keep_key_backends` to `signer_rounds.rs` as C-007, semantics unchanged; `auto_verify.rs:512-530` calls it. Unit tests move with it; add two: an operator round of [keyless-only policy, key policy] returns `false` and leaves the rounds untouched; a stripped list keeps its round count. Check: `cargo test -p ocx_package_manager auto_verify signer_rounds`.
2. **Acceptance, red.** S-001 with its three error cases, S-002, S-003 with its error case, and S-004 in `test_publisher_trust.py`, built from `publish(…, [keyless(stack), key_a.entry])`, `sign_key`, `attest_key` and `SIGSTORE_UNREACHABLE`, with no `seed_root`. Assert the warning line count and that stdout holds only the report. Show 78 and 81 on the pre-change binary.
3. **CLI.** `trust_for_rounds` per C-007, with the trigger list and the per-pass clone; `package_verify.rs:190-240` and `package_sbom.rs:300-323` carry `keyless_skipped` across passes and print the warning once after the loop. `document_trust.rs:350` is not touched. Check: step 2 green; `test_trust_policy_signers.py` and `test_offline_verify.py` still green.

### P6 — configured kind

1. **Unit, red.** In `chained_index.rs` tests: zero sources, registry in the index namespaces, a committed root from `root_declaring` → `declared_publishers` and `committed_publishers` are `Declared`; registry outside the namespaces → `Undeclared`; a chain whose only serving source is a `RefusedSource` → `Declared`. Replace `declared_publishers_is_none_for_a_derived_source` (`:3180`), which writes no root and proves nothing.
2. **Fix.** C-008: the fallback, the rename at its three sites, and `RefusedSource::source_kind`. Read the grow-root paths (`chained_index.rs:546-578`) first: if a refused source answering `Published` could author a root, stop and report. Check: `cargo test -p ocx_index`.
3. **Acceptance.** S-009, S-010 and S-014 in `test_offline_verify.py`, importing `publish`, `sign_key`, `install` and the key fixtures from `test_publisher_trust.py`; no other test module gains that import. Show S-009 at 64, and S-010 and S-014 using the unverified content, on the pre-change binary. If S-010 yields a code other than 77 after the fix, stop and report it: do not widen the assertion.
4. **Regression sweep.** `task test:parallel --force -- test_publisher_trust.py test_auto_verify.py test_frozen.py test_offline_verify.py test_shell_activation.py test_shell_hook.py test_shell_reconcile.py test_direnv.py test_lazy_direnv.py test_toolchain_env.py test_env.py test_index_signature.py`. A red here is the published-path edge case reaching a command that built no sources before: report it, do not patch tests.
5. **Shim names.** `claimed_shim_names` takes the context's local index instead of building its own. If that needs a file outside this pipeline's set, report it instead of editing.
6. **Docs.** One sentence at `guides/verify-installs.mdx:122`: publishers committed in the local index apply offline.

### P7 — wheel message

1. Unit test, red: with filter `["any"]` the Display holds `wheel filter ["any"]`; with no filter the Display is byte-identical to today. Then implement C-009 in `pick_wheel` (`select.rs:171-214`) and the variant (`:341-358`). Tests at `:584-615` and `:720-748` stay green. Check: `cargo test -p ocx_python select`.

### P8 — project path

1. **Acceptance, red.** S-012 in `test_exec_layering.py` with `run_in` (`test/src/toolchain_fixtures.py:303`): the four spellings, nested `ocx`, assert empty stderr.
2. **Fix.** C-010: make `policy::absolutize` `pub(crate)` and use it in `resolve_explicit_project_path` for both arms. Unit tests in `loader.rs`: a relative file, a relative directory and `link/../ocx.toml` behind a symlinked directory each give the working directory joined with the path as written. Check: step 1 green, `cargo test -p ocx_config`.
3. **Pinned text.** Run `test_project_config.py` and `test_clean_project_backlinks.py`; where a test pins a relative path in a message, update the expectation to the absolute path and name each in the report. A pinned text in any other file is reported, not edited.

### P9 — docs and lint

1. **Lint, red.** Write C-011, modelled on `test/lint/test_doc_command_reference.py` for the fenced-block sweep and `test_deprecated_spellings.py:89-99` for reading `cli.json`. It must be red on today's tree and name the eight website lines and four doc comments listed in Files to modify.
2. **Fix.** Rewrite each offender to the root-first spelling (`ocx --offline package verify …`, `ocx --remote index catalog`, `ocx --format json env`). Reword the `ocx index catalog` help text that says "with `--remote`". Do not edit `reference/command-line/**`. Regenerate `crates/ocx_schema/tests/golden/reports.json` and `website/src/public/schemas/reports/v1.json`; only the reworded descriptions may change. Check: the lint green, `task test:lint:structure`, `cargo test -p ocx_schema`.

### M1 — ocx-mirror

Checkout `/home/mherwig/dev/ocx-sh/ocx-mirror`, own worktree from `origin/main`, branch `hex/plan-verify-trust-fixes-807-808`. Read that repo's `CLAUDE.md` first.

1. Move the `external/ocx` pin to the ocx feature branch head. Run `OCX_MIRROR_DIR=<worktree> task satellite:verify` from the ocx checkout. Fix each compile or test failure it names; expected candidates are message pins for the wheel error and any match on `CatalogVerdict` or `TrustRootLoadReason`. Reword the `PublisherMismatch` arm text in `registry_sync/index_check.rs` to match C-003.

### I1 — hub files and gates

1. Regenerate `cli.json` and `cli-schema.json` (`crates/ocx_schema/tests/golden_schemas.rs:24`) and run `task website:reference:generate`. Read each diff: only the reworded help text may change.
2. Raise `test/SUITE_FLOOR` by the number of acceptance cases added and `test/LINT_FLOOR` by the cases of the new lint module; state both numbers in the report.
3. Run `task verify:scoped --force`, the five lint legs of the PR `lint` job, C-011 over the merged docs tree, `OCX_MIRROR_DIR=… task satellite:verify`, and `task test:parallel --force` over every acceptance module this plan touched. Then `task verify:mark`.
4. Walk S-001 … S-014 against the built binary once, end to end, and record each result.

## Files to modify

Named per pipeline in the Parallelization table. Doc offenders for P9: `guides/self-hosted-sigstore.mdx:390`, `explanation/local-index.mdx:43,186`, `explanation/public-index.mdx:89`, `explanation/signing.mdx:136`, `reference/vendor-manifest.md:36`, `guides/move-to-config-v2.mdx:127`, `integration/editors.mdx:61`; doc comments `api/data/about.rs:13`, `api/data/sbom.rs:112`, `api/data/warmed_paths.rs:124`, `command/which.rs:28`.

## Testing strategy

- Unit, from the contracts: C-001, C-002 and C-006 in the exit contract tests; C-002 mode handling in `catalog_verifier.rs`; C-001 producer in `trust_root.rs`; C-003 in `detached.rs`; C-004 in `identity.rs`; C-005 in `resolve_target.rs` and `platform.rs`; C-006 mappers in both `pipeline.rs`; C-007 in `signer_rounds.rs`; C-008 in `chained_index.rs`; C-009 in `select.rs`; C-010 in `loader.rs`.
- Acceptance, from the scenarios: S-001…S-004 `test_publisher_trust.py`; S-008 `test_verify.py` and `test_install_libc.py`; S-009, S-010 `test_offline_verify.py`; S-012 `test_exec_layering.py`; S-014 `test_offline_verify.py`. S-005, S-006, S-007 and S-011 are unit level: no keyless catalog fixture and no `ocx` command reaches them.
- Lint: S-013 by C-011, shown red on a planted line and green on the fixed tree.
- Windows: no path here is Windows-specific except C-010. CI is the Windows gate; `task cross:build TARGET=x86_64-pc-windows-gnullvm` is the local compile check.

## Rollback

One squashed commit on the pull request (K-10); revert it. The mirror's pin moves back with it. No on-disk format changes, so no state needs repair.

## Risks

| Risk | Mitigation |
|---|---|
| K-5 reaches every command that builds no sources, not only `--offline`: the per-prompt hook, `direnv export`, `ocx env --no-pull`, `add`, `lock`, `update`. Declared content without a verified marker stops counting as installed there, online too. | S-014 pins it; P6 step 4 runs the shell, direnv and env modules; Open question 2 asks the owner to confirm. |
| The published read path now applies where no source is built, and a stale local catalog fails where it passed | P6 step 4; a red stops the pipeline for a ruling instead of a test edit. |
| S-010 refuses content a user installed with `--no-verify` and now runs offline | ADR D-5's stated behaviour, and what the online path already does. Named in the commit body. |
| `RefusedSource` answering `Published` lets a refused source author a root | P6 step 2 reads the grow-root paths first and stops if so. |
| An operator reads exit 77 for a keyless catalog as "widen `index_publishers`" after an attacker swaps in a certificate-shaped bundle | C-003 rewords the text to state only what was checked. The verdict is refused in every mode either way. |
| A script matches on 78 for a Sigstore outage | Breaking change, announced by the commit subject. No semantic ledger row was added: no existing slug moved its code, the 75 slug is new. Finalize confirms the compat gate agrees. |
| `--project` messages change from relative to absolute paths | P8 step 3 finds every pinned text. |
| Seven of nine fixes were not reproduced, only read | Each pipeline shows its regression test red on the pre-change code before fixing. |

## Open questions

- [NEEDS CLARIFICATION: should root options also parse after the subcommand (`global = true` on every root option except `--global`)?] Recommended: no — keep them root-only, fix the docs and add the lint (K-9). The rule is documented, `-g` depends on position, and `global = true` rewrites every command's help and the `cli.json` contract.
- [NEEDS CLARIFICATION: K-5 also changes commands that build no index source while online — the shell hook, `direnv export`, `ocx env --no-pull`, `add`, `lock`, `update`. A declared package installed with `--no-verify`, or installed before its root declared publishers, drops out of those until a pull verifies it. Accept?] Recommended: yes — it is ADR D-5 applied where it was silently skipped, and the next `ocx pull` restores the package if its signature is good. The alternative is to limit K-5 to `ChainMode::Offline`, which leaves the same hole open on the hook path.
- [NEEDS CLARIFICATION: when verify or sbom skip keyless candidates, is a stderr warning enough, or should the report carry a field or the exit code differ?] Recommended: the warning only. The exit code already means "a listed signer verified", which is what install accepts; a report field is interface growth that can be added later without a break.

## Schedule log

- 2026-12-06 — CW, then P1–P9 in wave 1 and P5 in wave 2, each merged `--no-ff` after a file-set check. P1b added at execution: tough `load_root` ends the root chain on any fetch error, so an unreachable TUF repository surfaced as an expired embedded root.
- 2026-12-06 — review (spec, quality, security, docs). Fix pass 1: the R2 fallback triggers. Fix pass 2: the security re-review findings and the spec, quality and docs Warns. The cross-model pass did not run.
- 2026-12-07 — fix pass 3 (gate failures the pipeline gates missed): the workspace-structure parser rejected the `rung_only` role CW added, which also exposed 11 stale `VerifyErrorKind` exclusions; snafu and tough unmapped in the Bazel label map; one buildifier wrap in `test/BUILD.bazel`.
- 2026-12-07 — I1 gates green (see the Parallelization row); M1 prepared in a scratch clone, not landed.
- Deviations: P5 returns a `PassTrust` struct, not a bool; P6 step 5 deferred (`materialize_lazy.rs`), done 2026-12-07; P9 touched three files beyond its list; P1b added.
- 2026-12-07 — outer cycle: fix pass on the triaged leftovers (P6 step 5 `claimed_shim_names` takes the configured local index; the skipped-keyless warning goes through the user interface; borrowed pass rounds; `#[expect]` on `scan_package`). Review at medium: spec seat, security seat, cross-model pass (codex via nox, ran). Fix pass: a DNS failure on the TUF host is a retryable fetch failure; tamper cases pinned to 78; import reads publishers through the configured local index; verify keeps its warning when a later pass errors. Deferred to the owner: the exit code when a key-only pass refuses, a dedicated code for an expired built-in root, keeping install's narrowed trigger.
