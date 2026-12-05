# Red-before-green audit A (review R fixes)

Method: revert only the fix logic by hand in the working tree, prove the mutation (`git diff --stat` shows the file
changed and the old line is present), run the narrowest test, restore, re-run green. Tests run with
`CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2 cargo test -p <crate> --lib`. `d`-tests are in the same file as the fix.

| commit | fix | test | mutation proven | result without fix | action |
|---|---|---|---|---|---|
| d036c3fa | merging an already-folded overlay keeps its ordered statements | `patch::tests::merging_an_already_folded_overlay_keeps_its_statements_in_order` | `patch.rs:355 self.statements.extend(other.own_statement())` (1 line changed) | red: `patch.rs:1575` left `(V2, "overlay-base")` right `(V2, "explicit")` | none |
| 957cc863 | write refuses a pointer over the cap | `chain_state::tests::write_pointer_refuses_what_the_reader_would_refuse` | cap block replaced by a comment (`chain_state.rs`, 1+/6-) | red: `chain_state.rs:586` `expect_err("over the cap")` | none |
| 957cc863 | newer-format pointer without end marker reads as no chain | `chain_state::tests::read_chain_unknown_format_without_end_marker_is_no_chain` | `parse_pointer` end-marker check restored before the format check (4+/5-) | red: `chain_state.rs:579` unwrap on `Err(torn)` | none |
| 5869e5d2 | a shared layer reached again by a pinned path passes the pin on (memo hit skipped when newly pinned) | `chain::tests::a_shared_layer_reached_again_by_a_pinned_path_passes_the_pin_to_its_children` | `chain.rs` `if (newly_pinned \|\| true) && let Some(reach) = self.memo_hit(..)` | red: `chain.rs:1512` left `[false,true,false,true,true]` right `[true,true,false,true,true]` | none |
| 5869e5d2 | default-registry entries match their repository (`repository_of`) | `chain::tests::an_entry_on_the_default_registry_is_the_same_repository_however_it_is_written` | old string-split `repository_of` body restored (16+/6-) | red: `chain.rs:1548` (`R's pin replaced A's entry`) | none |
| 0c6d8574 | pinned flag follows the root actually fetched | `tasks::config_chain::tests::pinned_path_follows_the_fetched_root_when_the_seed_is_a_digest_and_the_version_a_tag`, `..::pinned_path_is_true_for_a_digest_version_on_a_tag_seed` | call site passes seed-digest-derived root (`config_chain.rs:638`) | red: `config_chain.rs:1512` and `:1531` (both) | none |
| 0c6d8574 | load counts only documents that name the layer as signature-requirement namers | `loader::tests::loader_requirement_is_raised_only_by_a_document_that_names_the_layer` | namer `.filter(..)` replaced by an always-true filter (6 lines) | red: `loader.rs:9900` (chain refused though only the grandchild is named) | none |
| 0c6d8574 | namer match applies the default registry | `loader::tests::loader_requirement_names_a_layer_through_the_default_registry` | `entry_repository` parses against `"other.invalid"` | red: `loader.rs:9943` `SignatureRequired` expected | none |
| 0c6d8574 | the moved host's seed document names the root layer | (none existed; L4 mutation `if false {` on the seed-namer branch left all 252 `loader::tests::` green) `loader::tests::loader_requirement_is_raised_by_the_moved_hosts_seed_document_for_the_root` | `if index + 1 == layer_count {` -> `if false {` | was green (252/252); new test red: `loader.rs:9971` | added, commit 0918d789 |
| 0c6d8574 | load-refusal parity: refresh refuses any refusal the load would raise (`candidate_refusal`) | `loader::tests::candidate_refusal_reports_every_refusal_the_load_would_raise`, `tasks::config_chain::tests::refresh_refuses_any_chain_the_load_would_refuse_and_keeps_the_previous_one` | `.err()` filtered to `ChainFailure::Mirror` only | red: `loader.rs:9972`; `config_chain.rs:1626` | none |
| 0c6d8574 | blocked successor error carries the gate's typed refusal and layer | was `command::config_upgrade::tests` (asserted only the reference; green under mutation); now `command::config_upgrade::tests::blocked_move_reports_the_refusal_the_gate_gave` | `gate.filter(\|_\| false).unwrap_or_else(..)` | old test green; new test red: `config_upgrade.rs:282` | rewritten d997ddc1 |
| 0c6d8574 | retired-sigstore probe reuses the one raw parse | none (performance only, no observable behaviour change; `retired_trust_sigstore_*` tests unchanged) | n/a | n/a | none |
| 752a5f5c | byte-identical documents served by two repositories are refused | `tasks::config_graph::tests::byte_identical_documents_in_two_repositories_are_refused_not_merged` | `&& held.repository != repository && false` | red: `config_graph.rs:355` `expect_err` | none |
| 752a5f5c | key-by-path or env signers dropped from delegated policies | `tasks::document_trust::tests::delegated_policy_key_by_path_or_env_is_dropped_not_read` | `inline_keys_only` early-returns `Borrowed` (`if true {`) | red: `document_trust.rs:753` (`dropped, not read and not refused`) | none |
| ce92d9c1 | a failing successor candidate charges its fetched documents against the offer budget | `tasks::config_chain::tests::a_failing_candidate_charges_the_documents_it_fetched` (and `the_offer_stops_fetching_candidates_after_its_document_budget`) | `fetched.fetch_add` block in `config_graph.rs` removed | red: `config_chain.rs:1909` and `:1875` | none |
| 2ccd8a7d | `patch sync` lists a failed rule source's reason in its own column | `api::data::patch_sync::tests::failure_reason_has_its_own_column_not_the_version_column` | Version column shows `version.or(reason)` again | red: `patch_sync.rs:211` left `["1.2.0","registry unreachable"]` right `["1.2.0",""]` | none |

Notes
- No acceptance case covers the patch-sync table (grep of `test/tests` for `Rule source` / `Reason`: none); the unit test
  guards the cell data (`rule_set_columns`). The header row and `print_table` call are not asserted by any test.
- In 0c6d8574/ce92d9c1 the offer budget is enforced twice (pre-loop check and in-graph check); each alone is redundant
  for `the_offer_stops_fetching...`, so the mutation removed the charging both depend on.
- Every test is green on HEAD after restore: ocx_config 7/7, ocx_package_manager 8/8, ocx 5/5 (filtered runs; scope is
  the named tests only).
