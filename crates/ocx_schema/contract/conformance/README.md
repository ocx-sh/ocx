# Conformance corpus

Language-neutral cases every SDK backend decodes (SD § 3.14, contract C-030). A case is a directory `<case>/` with two files:

- `instance.json`: one document as `ocx --format json` wrote it to stdout. Captured cases are real output of a built `ocx` (a `--features ocx/__testing` build, so provenance is the placeholder it writes); synthetic cases are a captured or hand-derived instance with deliberate changes (the cases table names each source).
- `expect.json`: what a conforming decoder must produce for that instance.

The files are static. A run decodes the committed bytes; no gate regenerates them. `scripts/capture_conformance.py` recaptures the `captured_*` instances by hand against a `__testing` build: an empty `OCX_HOME`, offline, machine paths rewritten to `/home/conformance/...` and `/work/project`, clock values (`modified_at`, `stamp_written_at`, `generated_at`) set to `2026-01-01T00:00:00Z` and the project key to a fixed value. The script captures every selected case before it replaces any file, fails a run whose exit status differs from `expect.json`, and skips by default the three cases a run cannot reproduce (`captured_error_context_identifier`, `captured_shell_state`, `captured_shell_state_verbose`: their committed instances are edited by hand). The recapture is a reviewed diff; `expect.json` is never written by it. Build provenance (`commit`, `committed_at`) is left as captured. A `--check` that finds work pending exits 88 with the report still printed (`captured_update_check_drift`).

## `expect.json`

| Key | Meaning |
|---|---|
| `root` | The root the instance decodes as: a key of `reports` in `reports.json`, or `ErrorDocument` for the error document. |
| `exit_code` | The process exit status. Harness input: feed it to the decoder together with `instance.json` as stdout. |
| `decode` | `ok`, or `refused` when the decoder must reject the document. |
| `error` | Only with `refused`: `contract_mismatch` (the root's `schema_version` is not the one the SDK was generated for). |
| `outcome` | Only with `ok`. `success`: a report, exit 0. `failed_with_report`: a report on stdout and a non-zero exit (`Outcome::Failed`). `error_document`: an `ErrorDocument`, a typed failure. |
| `unknown` | Only with `ok`. Sorted JSON pointers to the values that must land in an `Unknown` arm: an enum value or union `type` the schema does not register. A union's pointer addresses the whole object. Empty when every value is registered. |
| `fields` | Optional. JSON pointer to the exact value the decoded model must carry there. Used to pin an unregistered enum value kept verbatim and an integer of 2^53−1 kept exact. |
| `absent` | Optional. JSON pointers of optional fields the decoded model must report as unset, never as `null` or a default. |

Unknown properties are ignored by decoding, so a case with one states `decode: ok` and nothing else about them.

## Cases

Captured: `captured_*`. Synthetic mutation cases:

| Case | Derived from | Mutation |
|---|---|---|
| `synthetic_unknown_enum_value` | `captured_config_update_not_configured` | `status` set to an unregistered value |
| `synthetic_unknown_union_tag` | an `ocx self update` that installed | `handoff.type` set to an unregistered tag; the exit is 0 |
| `synthetic_unknown_property` | `captured_about` | extra properties at the root and in `commit` |
| `synthetic_omitted_optional` | `captured_about` | optional fields removed |
| `synthetic_size_max_safe_integer` | `captured_shell_state_verbose` | a `ByteSize` set to 9007199254740991 |
| `synthetic_schema_version_mismatch` | `captured_about` | `schema_version` set to 3 |
| `synthetic_report_then_fail` | `captured_update_unchanged` | a pin change added (`from_pinned_identifier`, `to_pinned_identifier`), `metadata_changed` set, exit 88 (a pending `--check`: work waits, the report is still printed) |
| `synthetic_unknown_error_detail` | `captured_error_lock_stale` | `error.kind` and `error.detail` set to unregistered values |
| `synthetic_error_without_detail` | `captured_error_invalid_command_line` | `error.detail` removed; some failures (an I/O error) carry no discriminant |
| `synthetic_index_list_no_match` | `captured_index_list_unknown_package` | a package the index knows, filtered to no tag: one `items` row with `tags` empty, exit 0 (not captured: an empty `OCX_HOME` offline knows no package) |

## Rule cases

Two directories hold no `expect.json`, so a walk over the decode cases skips them. Each has one `cases.json` whose `description` says how to read it:

- `spawn/`: the environment an SDK passes to the `ocx` it starts.
- `version/`: how a version tag parses, which of two versions is newer, and which rolling tags a push moves. For every tool that reads OCX tags, SDK or not. The results are written by hand, never copied from a run.
