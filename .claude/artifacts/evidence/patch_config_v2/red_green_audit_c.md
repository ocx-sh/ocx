# Red-before-green audit C (review 2 fix pass, range 6bda4af7..3562e753 and the new fixes)

Method as in audits A and B: the fix hunk is reverted by hand in a pipeline worktree, the mutation is proven
present (`grep -n` of the mutated line, `git diff --stat`), the narrowest test runs red, the file is restored and the
test runs green. Unit runs: `CARGO_INCREMENTAL=0 cargo test -p <crate> --lib <module>::`. Acceptance runs: the binary
rebuilt with the mutation (`--features ocx/__testing`), one pytest node; the suite fixtures isolate `OCX_HOME`.
Every `fix:` commit of the reviewed range has a row (nine commits).

| commit | fix | test | mutation proven (grep line) | result without fix | action |
|---|---|---|---|---|---|
| 57f72739 | the document read hands its cap to the transport | `client::document::tests::fetch_document_manifest_cap_is_handed_to_the_transport_read` and two more document tests | `ocx_oci/src/client.rs:1706` cap replaced by `usize::MAX` | 3 red: `left: [18446744073709551615] right: [16]` | none |
| 3923e340 | the native transport reads a document manifest through the fork's capped pull | `a_manifest_body_at_or_under_the_cap_is_returned_and_one_over_is_refused` (new), `a_hostile_manifest_body_is_refused_without_buffering_past_the_cap` | `native_transport.rs:448` cap `u64::MAX` | both red | at-cap and under-cap case added |
| fork 6ccddf8 | declared-length and streamed-length checks | fork `tests/manifest_capped.rs`: `a_declared_length_over_the_cap_is_refused`, `a_chunked_body_over_the_cap_is_refused_while_it_is_read` | `if false` at fork `client.rs:2641` and `:2650` | both red | fork tests added (uncommitted, fork owner commits) |
| new (fork) | a non-200 body is the registry error, cut at `min(1 MiB, cap)`, never a size refusal | `a_large_not_found_body_is_the_registry_error_not_a_size_refusal` | fork `client.rs:1427` back to `read_body_bounded` | red: "exceeds the 1048576 byte limit" | fixed |
| new (fork) | the first allocation is bounded independently of cap and declared length | `initial_capacity_is_bounded_independently_of_cap_and_length` | `.min(MAX_INITIAL_BODY_CAPACITY)` dropped | red: `left: u64::MAX right: 65536` | fixed |
| new | signature, attestation, simplesigning and SBOM sidecar manifests are read under the referrer cap while streamed (CWE-400) | `an_oversize_sig_sidecar_is_refused_by_a_capped_read`, `pull_referrer_manifest_capped_accepts_honest_and_rejects_oversize` | `ocx_sign/src/verify/pipeline.rs:2025` cap `usize::MAX` | both red | fixed |
| e2f84858 | `package copy` judges an index-served or exported source without asking the source registry first | `test_package_copy.py::test_copy_judges_an_index_served_source_by_the_index_not_by_the_physical_tag` (new), `test_package_copy_from_export.py` | `git show e2f84858 -- package_copy.rs \| git apply -R` (4+/16-), binary rebuilt | new test: exit 65 "not a package"; export test: exit 75 (503 on the source manifest) | test added |
| c20b2b2b | refuse a retired or ambiguous Sigstore table before registry contact, naming the file | `test_sigstore_instances.py` push cases assert the file name | unfixed tree; `check_shape` moved after `ensure_auth` | file name missing from stderr (behaviour fixed in 4fa53312); before-contact mutation: exit 75 instead of 78 | `config push` now names the file |
| 825c4433 | a failed rule source in `patch sync` carries its `detail` slug | `test_patch_rule_sets.py` partial-failure and hostile-name cases | `patch_sync.rs` `detail.filter(\|_\| false)` | `KeyError: 'detail'` in both | none |
| 547324c8 | `patch freeze` requires signatures only for sources a chain document names | `test_patch_v2_gc_freeze.py::test_freeze_requires_a_signature_only_for_the_source_a_chain_document_names` and its refusal case (new) | `patch_freeze.rs` back to `requires_signatures(repository.registry())` | exit 78: "sibling … pin is unverified and signatures are required" | tests added |
| d9e0ed9a | the offer runs the host-load check | `tasks::config_chain::tests::successor_the_load_would_refuse_is_skipped_for_a_later_valid_one` | `config_chain.rs:932` `.filter(\|_\| false)` on the refusal | red: panic at `config_chain.rs:2541` | none |
| d9e0ed9a | a blocked move carries the typed refusal | `command::config_upgrade::tests::blocked_move_reports_the_refusal_the_gate_gave` | `config_upgrade.rs:124` `blocked_error(source, …)` | red | none |
| new (067e3477) | offer and move check the same candidate chain, seed document included | `tasks::config_chain::tests::offer_and_move_agree_when_the_original_seed_no_longer_loads`, `test_config_upgrade.py::test_offer_and_move_agree_when_the_original_seed_no_longer_loads` | `config_chain.rs:932` seed document dropped from the offer | unit: "offered a successor the move cannot write"; acceptance: `assert 'offered' != 'offered'` | fixed |
| f5c7304b | warn once per delegating document about a key signer naming a host resource | `tasks::document_trust::tests::a_delegating_document_naming_host_keys_warns_once_per_document` (through `inline_keys_only`) | `if true \|\| first_report_of(delegator)` | `left: 2, right: 1` | helper-only test replaced |
| 018b5f84 | a chain document's signature requirement reaches only the sources it names at discovery | `tasks::patch_discovery::tests::cached_pin_discovery_requires_signatures_per_source_not_per_registry` | `patch_discovery.rs:1486` `let _ = host;` | red: sibling source `SourceUnsynced` | none |
| new (e4bcd5eb) | an unreadable chain layer that names a rule source refuses discovery (CWE-636) | `a_layer_that_names_a_source_and_cannot_be_re_read_refuses_the_chain` | `patch_discovery.rs:1628` `else { continue }` | red: `unwrap_err` on `Ok` | fixed |
| new (e4bcd5eb) | discovery skips layers that name no source | `a_layer_that_names_no_source_is_not_re_read` | `patch_discovery.rs:1624` `if false &&` | red | fixed |
| new (602d4287) | the pin-writer guard scans every crate but `ocx_store` | `patch::admit::tests::admit_module_is_the_only_pin_writer` | planted `"patch-rule-sets"` write in `ocx_shell/src/lib.rs` | red naming the planted file | fixed |
| new (eaaaff8b) | the field index evaluates the same rules in the same order as a full scan | `patch::evaluate::tests::indexed_evaluation_equals_evaluating_every_rule` (400 seeded cases, both script policies) | prefix lookup `.take(0)` (`evaluate.rs:320`) | red at `seed 2, policy CountAsYes` | fixed |

Notes
- The loader guard of 0c13b102 (no seed document or naming map on a fully verified chain) is unobservable by design;
  its proof is behaviour parity (`ocx_config` 1107 lib tests green) and the latency re-measure in `p3_latency.md`.
- Compat cases added in this pass were driven red on real release binaries: the companion-pin case by a wrapper that
  rewrites pins before the real 0.6.8 runs; the moved-host case by dropping the new binary's `config update`
  (`assert 0 == 1`); the 0.6.0–0.6.3 cache-only case by pointing the 0.6.3 slot at 0.6.5 (`assert 'on' == ''`).
